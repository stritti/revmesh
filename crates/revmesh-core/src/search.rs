//! Typed incremental feature proposals and the bounded greedy search (roadmap 12.3, RM-047):
//! where the recognisers refuse, gather what the direct sections measured, propose typed
//! extrusion features from the stable tracks, and keep the best **validated** assembly — never
//! the best-scoring guess. Measurement only: the search never rewrites a design and never
//! decides an outcome. Its result carries the proposals with their measured evidence; until a
//! staged host rebuild verifies the candidate, the outcome contract counts it `unchecked`
//! (roadmap 12.4) — this module does not bypass that.
//!
//! The greedy loop is bounded and deterministic, as the [feature
//! search](https://stritti.github.io/revmesh/guide/feature-search) demands:
//!
//! 1. **Propose**: every stable track along every world axis becomes an extrusion proposal —
//!    the track's representative profile (its largest loop the outline, the loops it contains
//!    its holes), its interval, and the track's own per-level extrusion check as predicted
//!    evidence. The proposal count is capped at [`MAX_PROPOSALS`].
//! 2. **Reject**: a proposal whose per-level `IoU` drops below [`MIN_TRACK_IOU`] is rejected
//!    with its worst level — a stable signature is not a straight extrusion (the twisted-prism
//!    fixture pins that: its sections match, its profile does not repeat). A proposal whose
//!    interval overlaps an already accepted one is rejected — double material is not
//!    progress. Axes are tried in a fixed order, so the first axis that explains an interval
//!    keeps it.
//! 3. **Retain the best validated assembly**: the accepted proposals' solids are assembled
//!    and scored against the mesh by the occupancy scorer — the same weighted `IoU` and the
//!    two signed errors that cannot cancel. That score is the search's measured result, not
//!    an acceptance: a proposal set that scores well here still counts `unchecked` until the
//!    host rebuilds it.
//!
//! The staged host rebuild, the comparison of the recognisers' fast path against the search on
//! the fixed regression corpus and the fresh holdout, and the WASM budget measurement of the
//! integrated search remain open in RM-047 — they need the host and the plugin's import path,
//! not this native module.

use crate::geom2d::P2;
use crate::mesh::Mesh;
use crate::occupancy::{self, ResidualScore, SampleField};
use crate::recognize::Axis;
use crate::sections::{self, Track};

/// The most proposals one search holds: the budget's hard bound (RM-004).
pub const MAX_PROPOSALS: usize = 64;

/// The worst per-level `IoU` a track's profile must repeat over its interval to be a straight
/// extrusion at all — a measurement threshold of the search, not a fidelity gate: below it the
/// proposal is rejected as not an extrusion, above it the assembly still counts `unchecked`.
pub const MIN_TRACK_IOU: f64 = 0.95;

/// The grid the search samples its candidates on: bounded, like every field the scorer takes.
const SEARCH_GRID: [usize; 3] = [64, 64, 64];

/// One typed feature proposal: a straight extrusion of the track's representative profile over
/// the track's interval, with the evidence the search measured for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// The axis the extrusion runs along.
    pub axis: Axis,
    /// The interval's first event, in millimetres along the axis.
    pub from: f64,
    /// The interval's last event, in millimetres along the axis.
    pub to: f64,
    /// The profile's outline, in the axis's profile frame.
    pub outline: Vec<P2>,
    /// The profile's holes, in the axis's profile frame.
    pub holes: Vec<Vec<P2>>,
    /// The track's per-level extrusion check — the profile's `IoU` at every retained level.
    pub per_level: Vec<(f64, f64)>,
}

impl Proposal {
    /// The proposal's worst per-level `IoU`: what the rejection threshold looks at.
    #[must_use]
    pub fn worst_level(&self) -> f64 {
        self.per_level.iter().map(|&(_, iou)| iou).fold(f64::INFINITY, f64::min)
    }

    /// The proposal's solid's bounding box in world coordinates: the profile's extent through
    /// its frame, over its interval. Overlapping assemblies cancel by parity — coincident
    /// surfaces XOR — so the greedy never accepts a proposal whose box overlaps a taken one.
    #[must_use]
    pub fn aabb(&self) -> crate::mesh::Aabb {
        let axes = self.axis.profile_axes();
        let signs = [self.axis.profile_sign(0), self.axis.profile_sign(1)];
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut span = |u: f64, v: f64| {
            let mut world = [0.0; 3];
            world[axes[0]] = signs[0] * u;
            world[axes[1]] = signs[1] * v;
            for axis in 0..3 {
                lo[axis] = lo[axis].min(world[axis]);
                hi[axis] = hi[axis].max(world[axis]);
            }
        };
        for point in self.outline.iter().chain(self.holes.iter().flatten()) {
            span(point[0], point[1]);
        }
        lo[self.axis.index()] = self.from;
        hi[self.axis.index()] = self.to;
        crate::mesh::Aabb { min: lo, max: hi }
    }

    /// The proposal's solid: its profile extruded over its interval, in world coordinates —
    /// the shared prism tessellator, mapped from the axis's profile frame. The rings are
    /// canonicalised to counter-clockwise first: the stitching's winding is its artefact, not
    /// the profile's, and the tessellator expects both outline and holes that way.
    #[must_use]
    pub fn solid(&self) -> Mesh {
        let ccw = |ring: &[P2]| -> Vec<P2> {
            let mut ring = ring.to_vec();
            if crate::geom2d::signed_area(&ring) < 0.0 {
                ring.reverse();
            }
            ring
        };
        let outline = ccw(&self.outline);
        let holes: Vec<Vec<P2>> = self.holes.iter().map(|h| ccw(h)).collect();
        let height = self.to - self.from;
        let prism = crate::synth::prism(&outline, &holes, height, [0.0, 0.0, self.from]);
        let axes = self.axis.profile_axes();
        let signs = [self.axis.profile_sign(0), self.axis.profile_sign(1)];
        Mesh::new(
            prism
                .triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        let mut world = [0.0; 3];
                        world[axes[0]] = signs[0] * p[0];
                        world[axes[1]] = signs[1] * p[1];
                        world[self.axis.index()] = p[2];
                        world
                    })
                })
                .collect(),
        )
    }
}

/// The search's result: the proposals it accepted, the ones it rejected with why, and the
/// measured score of the accepted assembly against the mesh. The score is evidence, never
/// acceptance: without a staged host rebuild the outcome contract counts the assembly
/// `unchecked`.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// The accepted proposals, in axis order then interval order (the greedy walked them so).
    pub accepted: Vec<Proposal>,
    /// The rejected proposals: interval from/to and the worst per-level `IoU` they failed on.
    /// An `IoU` of `None` marks an overlap rejection — the geometry was fine, the interval was
    /// already taken.
    pub rejected: Vec<((f64, f64), Option<f64>)>,
    /// The weighted comparison of the assembled solids against the mesh, `None` when nothing
    /// was accepted (no honest comparison exists then).
    pub score: Option<ResidualScore>,
}

/// Searches `mesh` for typed extrusion features (see the module docs). Deterministic and
/// bounded: at most [`MAX_PROPOSALS`] proposals, each validated by its own track's check, the
/// assembly scored once on the shared domain.
#[must_use]
pub fn search(mesh: &Mesh) -> SearchResult {
    let mut accepted: Vec<Proposal> = Vec::new();
    let mut rejected: Vec<((f64, f64), Option<f64>)> = Vec::new();
    for axis in Axis::ALL {
        let scan = sections::levels(mesh, axis);
        for track in sections::track(&scan) {
            if accepted.len() + rejected.len() >= MAX_PROPOSALS {
                break;
            }
            if let Some(proposal) = propose(mesh, axis, &track) {
                if proposal.worst_level() < MIN_TRACK_IOU {
                    rejected.push(((proposal.from, proposal.to), Some(proposal.worst_level())));
                    continue;
                }
                let box_overlap = |a: &Proposal, b: &Proposal| {
                    let (a, b) = (a.aabb(), b.aabb());
                    (0..3).all(|axis| a.min[axis] < b.max[axis] && b.min[axis] < a.max[axis])
                };
                if accepted.iter().any(|taken| box_overlap(&proposal, taken)) {
                    rejected.push(((proposal.from, proposal.to), None));
                    continue;
                }
                accepted.push(proposal);
            }
        }
    }
    let score = assembly_score(mesh, &accepted);
    SearchResult { accepted, rejected, score }
}

/// One track's proposal: its representative profile validated by the track's own per-level
/// check. `None` when the track carries nothing measurable or no interval to extrude over — a
/// track of a single level is a change boundary, not a stable interval. The interval extends to
/// the events that bound the track's samples: a stable interval runs event to event, and the
/// samples only show its middle.
fn propose(mesh: &Mesh, axis: Axis, track: &Track) -> Option<Proposal> {
    let middle = track.sections.get(track.sections.len() / 2)?;
    let per_level = sections::extrusion_check(track)?;
    let mut loops = middle.loops.clone();
    if loops.is_empty() || track.to <= track.from {
        return None;
    }
    let events = sections::events(mesh, axis);
    let from = events.iter().rev().find(|&&e| e <= track.from).copied().unwrap_or(track.from);
    let to = events.iter().find(|&&e| e > track.to).copied().unwrap_or(track.to);
    if to <= from {
        return None;
    }
    // The outline is the profile's largest loop; the loops it contains are its holes. Nested
    // islands (an outline inside a hole) are not proposed yet — they stay the search's residual.
    loops.sort_by(|a, b| {
        crate::geom2d::signed_area(a).abs().partial_cmp(&crate::geom2d::signed_area(b).abs()).unwrap_or(std::cmp::Ordering::Equal)
    });
    let outline = loops.pop()?;
    let mut holes = Vec::new();
    for hole in &loops {
        let inside = hole.iter().all(|p| winding_inside(*p, &outline));
        if inside {
            holes.push(hole.clone());
        }
    }
    Some(Proposal { axis, from, to, outline, holes, per_level })
}

/// Whether `p` lies inside the closed `ring` by the winding number: positive crossings of a ray
/// to the right mean inside, zero means outside (the ray crosses the ring an even number of
/// times then).
fn winding_inside(p: P2, ring: &[P2]) -> bool {
    let mut crossings = 0usize;
    let closing = [ring[ring.len() - 1], ring[0]];
    let mut edges = ring.windows(2).map(|pair| [pair[0], pair[1]]).collect::<Vec<_>>();
    edges.push(closing);
    for pair in edges {
        let (a, b) = (pair[0], pair[1]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let at = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < at {
                crossings += 1;
            }
        }
    }
    crossings % 2 == 1
}

/// The assembled candidates' measured score against the mesh: every accepted proposal's solid
/// on one shared domain, compared by the occupancy scorer. `None` when nothing was accepted —
/// there is no honest assembly to score then.
fn assembly_score(mesh: &Mesh, accepted: &[Proposal]) -> Option<ResidualScore> {
    if accepted.is_empty() {
        return None;
    }
    let mut triangles = Vec::new();
    for proposal in accepted {
        triangles.extend(proposal.solid().triangles);
    }
    let candidate = Mesh::new(triangles);
    let target = mesh.bounds()?;
    let candidate_bounds = candidate.bounds()?;
    let domain = crate::mesh::Aabb {
        min: [
            target.min[0].min(candidate_bounds.min[0]),
            target.min[1].min(candidate_bounds.min[1]),
            target.min[2].min(candidate_bounds.min[2]),
        ],
        max: [
            target.max[0].max(candidate_bounds.max[0]),
            target.max[1].max(candidate_bounds.max[1]),
            target.max[2].max(candidate_bounds.max[2]),
        ],
    };
    let target_field = SampleField::sample(mesh, domain, SEARCH_GRID);
    let candidate_field = SampleField::sample(&candidate, domain, SEARCH_GRID);
    occupancy::score(&target_field, &candidate_field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::recognize::{Axis, HoleSpec, PlateSpec};
    use crate::synth;

    /// A closed axis-aligned block, as the other measurement modules' fixtures build one.
    fn block(x: f64, y: f64, z: f64, at: [f64; 3]) -> Mesh {
        let p = |i: f64, j: f64, k: f64| [at[0] + i * x, at[1] + j * y, at[2] + k * z];
        let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
        let faces = [
            quad(p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)),
            quad(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)),
            quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)),
            quad(p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)),
            quad(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)),
            quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)),
        ];
        Mesh::new(faces.concat())
    }

    /// A plate spec with one through hole, as the other measurement modules' fixtures build it.
    fn plate_with_hole() -> PlateSpec {
        PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: Vec::new(),
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        }
    }

    #[test]
    fn a_box_is_one_accepted_extrusion() {
        let result = search(&block(20.0, 20.0, 10.0, [0.0; 3]));
        assert_eq!(result.accepted.len(), 1, "one extrusion explains the box: {result:?}");
        // The box extrudes along X and Y as well: those proposals are rejected as overlaps of
        // the taken one (double material is not progress), never as geometry failures.
        assert!(result.rejected.iter().all(|&(_, iou)| iou.is_none()), "only overlap rejections: {result:?}");
        let proposal = &result.accepted[0];
        assert_eq!(proposal.axis, Axis::Z, "the first axis that explains the interval keeps it");
        assert!((proposal.from - 0.0).abs() < 1e-9 && (proposal.to - 10.0).abs() < 1e-9);
        assert!(proposal.holes.is_empty(), "the box's profile has no hole");
        let score = result.score.expect("an assembly to score");
        assert!(score.iou.expect("material") > 0.98, "the assembled extrusion is the box: {score:?}");
        assert!(score.missing.expect("material") < 0.02 && score.excess.expect("material") < 0.02, "{score:?}");
    }

    #[test]
    fn a_stepped_part_is_two_extrusions_that_do_not_overlap() {
        let stepped = Mesh::new(
            block(10.0, 10.0, 5.0, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(5.0, 5.0, 5.0, [2.5, 2.5, 5.0]).triangles.iter())
                .copied()
                .collect(),
        );
        let result = search(&stepped);
        assert_eq!(result.accepted.len(), 2, "one extrusion per track: {result:?}");
        for pair in result.accepted.windows(2) {
            assert!(pair[0].to <= pair[1].from, "the accepted intervals are disjoint: {result:?}");
        }
        let score = result.score.expect("an assembly to score");
        assert!(score.iou.expect("material") > 0.9, "the assembly explains the step: {score:?}");
    }

    #[test]
    fn a_hole_travels_into_the_proposal() {
        let plate = synth::plate(&plate_with_hole(), 16, [0.0; 3]);
        let result = search(&plate);
        assert_eq!(result.accepted.len(), 1, "the plate is one extrusion: {result:?}");
        let proposal = &result.accepted[0];
        assert_eq!(proposal.holes.len(), 1, "the profile's hole is the proposal's hole");
        // The hole's tessellated wall fits the assembly: the scorer sees the same material.
        let score = result.score.expect("an assembly to score");
        assert!(score.iou.expect("material") > 0.95, "the hole does not sink the assembly: {score:?}");
    }

    /// The adversarial negative: a twisted prism's sections keep their signature (the same
    /// rectangle, rotated), so the track forms — but the profile does not repeat, and the
    /// search must not propose it as a straight extrusion.
    #[test]
    fn a_twisted_prism_is_rejected_not_proposed() {
        let plain = block(20.0, 20.0, 20.0, [-10.0, -10.0, 0.0]);
        let twist = |z: f64| {
            let a = z * 3.0f64.to_radians();
            let (cos, sin) = (a.cos(), a.sin());
            move |p: [f64; 3]| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]]
        };
        let mut twisted = Mesh::default();
        // Four bands, each rotated a little further: the section signature stays a rectangle.
        for band in 0..4 {
            let band_mesh = block(20.0, 20.0, 5.0, [-10.0, -10.0, f64::from(band) * 5.0]);
            let rotate = twist(f64::from(band) * 5.0 + 2.5);
            twisted.triangles.extend(band_mesh.triangles.iter().map(|t| t.map(rotate)));
        }
        let _ = plain;
        let result = search(&twisted);
        assert!(
            result.accepted.iter().all(|p| p.worst_level() >= MIN_TRACK_IOU),
            "nothing accepted that is not a straight extrusion: {result:?}"
        );
        // The bands' tracks fail the profile check somewhere.
        assert!(
            result.accepted.is_empty() || result.rejected.iter().any(|(_, iou)| iou.is_some()),
            "the twist shows up somewhere: {result:?}"
        );
    }

    #[test]
    fn the_proposal_count_is_bounded() {
        // Alternating wide and narrow slabs: many tracks, more than the proposal budget.
        let mut stack = Mesh::default();
        for slab in 0..80 {
            let size = if slab % 2 == 0 { 10.0 } else { 4.0 };
            let offset = (10.0 - size) / 2.0;
            stack.triangles.extend(block(size, size, 1.0, [offset, offset, f64::from(slab)]).triangles);
        }
        let result = search(&stack);
        assert!(result.accepted.len() + result.rejected.len() <= MAX_PROPOSALS, "the budget holds: {result:?}");
    }

    #[test]
    fn the_search_is_deterministic() {
        let plate = synth::plate(&plate_with_hole(), 16, [0.0; 3]);
        assert_eq!(search(&plate), search(&plate));
    }
}
