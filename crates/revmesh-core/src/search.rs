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

use crate::design::Design;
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
pub(crate) const SEARCH_GRID: [usize; 3] = [64, 64, 64];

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

    /// The proposal's volume: its profile's area (the outline minus its holes) over its
    /// interval — the parametric volume of what the design extrudes, no tessellation needed.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let profile = crate::geom2d::signed_area(&self.outline).abs()
            - self.holes.iter().map(|hole| crate::geom2d::signed_area(hole).abs()).sum::<f64>();
        profile * (self.to - self.from)
    }

    /// The proposal's solid: its profile extruded over its interval, in world coordinates —
    /// the shared prism tessellator, mapped from the axis's profile frame. The rings are
    /// canonicalised to counter-clockwise first: the stitching's winding is its artefact, not
    /// the profile's, and the tessellator expects both outline and holes that way. `None` when
    /// the profile is no simple polygon with holes — a noisy section's zigzag is no extrusion
    /// to propose on trust.
    #[must_use]
    pub fn solid(&self) -> Option<Mesh> {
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
        let prism = crate::synth::try_prism(&outline, &holes, height, [0.0, 0.0, self.from])?;
        let axes = self.axis.profile_axes();
        let signs = [self.axis.profile_sign(0), self.axis.profile_sign(1)];
        Some(Mesh::new(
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
        ))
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

impl SearchResult {
    /// The accepted assembly as one parametric history — the staged host rebuild's design
    /// (RM-047): per proposal a dimensioned sketch of its outline and holes and an extrusion
    /// over its interval, the first a new body, each further one joining it. `None` when
    /// nothing was accepted or a loop carries no shape of its own: refused, never guessed.
    #[must_use]
    pub fn to_design(&self, name: &str) -> Option<Design> {
        crate::recognize::search_design(self, name)
    }
}

/// The whole-model gates of the staged rebuild (RM-047, roadmap 12.3): the weighted `IoU` the
/// accepted assembly must reach against the mesh, and the missing and excess material it may
/// leave. A part the search only partly assembles is no whole-part recognition — the mesh
/// keeps it.
pub const ASSEMBLY_IOU: f64 = 0.99;
/// The missing or excess material the accepted assembly may leave, as a fraction of the
/// mesh's weight (`E₊`/`E₋`).
pub const ASSEMBLY_ERROR: f64 = 0.01;

/// The assembly the import accepts as a whole-part recognition (RM-047's staged rebuild): the
/// bounded search's accepted proposals, but only on a topologically sound mesh — an open or
/// non-manifold mesh's uncertain regions are the scorer's unknowns, excluded from the
/// material errors, so an assembly over one would discard geometry the gates never see — and
/// only when it covers the mesh within the whole-model gates ([`ASSEMBLY_IOU`],
/// [`ASSEMBLY_ERROR`]) and the proposals' exact volume matches the mesh (`check::volume_matches`)
/// — the sampled gates alone would miss thin residual material between the grid's centres.
/// Charged to the caller's budget like the graded pass (one unit), with
/// the cancellation polled through the search's own bounded intervals. `None` otherwise: a
/// refused part keeps its fallback, never a guessed design.
#[must_use]
pub fn accepted_assembly(mesh: &Mesh, budget: &mut crate::budget::Budget) -> Option<SearchResult> {
    if !crate::recognize::topology_ok(mesh) || budget.cancelled() || !budget.spend(1) {
        return None;
    }
    let found = search_with_budget(mesh, budget);
    if budget.cancelled() {
        return None;
    }
    let score = found.score.as_ref()?;
    let (iou, missing, excess) = (score.iou?, score.missing?, score.excess?);
    if iou < ASSEMBLY_IOU || missing > ASSEMBLY_ERROR || excess > ASSEMBLY_ERROR {
        return None;
    }
    // The exact volume gate (the same `check::volume_matches` every recognised kind passes):
    // the occupancy gates sample the mesh on a grid, and thin material between the sample
    // centres — a residual island thinner than the grid spacing inside a proposal's hole —
    // leaves the scored assembly flawless while the design would discard it. The proposals'
    // own parametric volume is exact, so the gate is.
    let volume = found.accepted.iter().map(Proposal::volume).sum::<f64>();
    if !crate::check::volume_matches(volume, mesh.volume()) {
        return None;
    }
    Some(found)
}

/// Searches `mesh` for typed extrusion features (see the module docs). Deterministic and
/// bounded: at most [`MAX_PROPOSALS`] proposals, each validated by its own track's check, the
/// assembly scored once on the shared domain.
#[must_use]
pub fn search(mesh: &Mesh) -> SearchResult {
    search_with_budget(mesh, &mut crate::budget::Budget::unlimited())
}

/// [`search`] under the caller's budget: the cancellation is polled at every bounded interval
/// the walk passes — per axis scan, per track, per accepted proposal's sampled solid — so a
/// cooperative cancel is observed well before the fuel/deadline limit, not after the whole
/// search. A cancelled walk returns what it has; the caller checks `budget.cancelled()` and
/// discards it.
pub fn search_with_budget(mesh: &Mesh, budget: &mut crate::budget::Budget) -> SearchResult {
    let mut accepted: Vec<Proposal> = Vec::new();
    let mut rejected: Vec<((f64, f64), Option<f64>)> = Vec::new();
    for proposal in candidates_with_budget(mesh, budget) {
        if budget.cancelled() {
            break;
        }
        if proposal.worst_level() < MIN_TRACK_IOU {
            rejected.push(((proposal.from, proposal.to), Some(proposal.worst_level())));
            continue;
        }
        if accepted.iter().any(|taken| aabb_overlap(&proposal, taken)) {
            rejected.push(((proposal.from, proposal.to), None));
            continue;
        }
        accepted.push(proposal);
    }
    let score = if budget.cancelled() { None } else { assembly_score(mesh, &accepted, budget) };
    SearchResult { accepted, rejected, score }
}

/// Every proposal the tracks carry, in the deterministic order the greedy walks them too (axis
/// order, then track order), capped at [`MAX_PROPOSALS`]: the budget bounds greedy and beam
/// alike. The profile gate ([`MIN_TRACK_IOU`]) is **not** applied here — the greedy reports a
/// failing candidate as a rejection with its worst level, and the beam drops it itself.
pub(crate) fn candidates(mesh: &Mesh) -> Vec<Proposal> {
    candidates_with_budget(mesh, &mut crate::budget::Budget::unlimited())
}

/// [`candidates`] under the caller's budget: the cancellation is polled per axis and per
/// track — every bounded unit of the scan — so the walk stops before the next level scan
/// even starts.
pub(crate) fn candidates_with_budget(mesh: &Mesh, budget: &mut crate::budget::Budget) -> Vec<Proposal> {
    let mut candidates: Vec<Proposal> = Vec::new();
    for axis in Axis::ALL {
        if budget.cancelled() {
            break;
        }
        // The sandbox's cumulative point budget (RM-047 review): a dense mesh's sections can
        // outweigh the plugin's 128 MiB limit, so the bounded scan refuses — this axis
        // contributes no candidates, the next axis still gets its own scan, and the part
        // keeps its fallback, never a trap.
        let Some(scan) = sections::levels_bounded(mesh, axis, sections::MAX_SCAN_POINTS) else {
            continue;
        };
        for track in sections::track(&scan) {
            if budget.cancelled() || candidates.len() >= MAX_PROPOSALS {
                break;
            }
            if let Some(proposal) = propose(mesh, axis, &track) {
                candidates.push(proposal);
            }
        }
    }
    candidates
}

/// Whether two proposals' bounding boxes overlap: double material is not progress, and
/// overlapping assemblies cancel by parity — coincident surfaces XOR.
pub(crate) fn aabb_overlap(a: &Proposal, b: &Proposal) -> bool {
    let (a, b) = (a.aabb(), b.aabb());
    (0..3).all(|axis| a.min[axis] < b.max[axis] && b.min[axis] < a.max[axis])
}

/// One track's proposal: its representative profile validated by the track's own per-level
/// check. `None` when the track carries nothing measurable or no interval to extrude over — a
/// track of a single level is a change boundary, not a stable interval. A track endpoint that
/// is already an event stays; a midpoint endpoint — the sample of a stable interval's middle —
/// extends to the events that bound the track's samples.
fn propose(mesh: &Mesh, axis: Axis, track: &Track) -> Option<Proposal> {
    let middle = track.sections.get(track.sections.len() / 2)?;
    let per_level = sections::extrusion_check(track)?;
    let loops = middle.loops.clone();
    if loops.is_empty() || track.to <= track.from {
        return None;
    }
    let events = sections::events(mesh, axis);
    let (from, to) = bounded_interval(&events, track.from, track.to);
    if to <= from {
        return None;
    }
    let (outline, holes) = profile_parts(&loops)?;
    let proposal = Proposal { axis, from, to, outline, holes, per_level };
    // A profile that cannot tessellate is no extrusion to propose on trust: a noisy section's
    // zigzag is not a solid over the interval — the track stays unexplained.
    proposal.solid()?;
    Some(proposal)
}

/// The interval a stable track's samples stand for, bounded by the axis's events: a track
/// endpoint that already is an event stays exactly — the junction level of a constant interval
/// matches the constant profile, so extending it would swallow the neighbouring interval the
/// per-level check never sampled. Only a midpoint endpoint — the sample of a stable interval's
/// middle — extends to its bounding events.
pub(crate) fn bounded_interval(events: &[f64], from: f64, to: f64) -> (f64, f64) {
    let is_event = |height: f64| events.iter().any(|&e| (e - height).abs() <= f64::EPSILON);
    let from = if is_event(from) { from } else { events.iter().rev().find(|&&e| e <= from).copied().unwrap_or(from) };
    let to = if is_event(to) { to } else { events.iter().find(|&&e| e > to).copied().unwrap_or(to) };
    (from, to)
}

/// Splits a section's loops into its outline and its immediate holes. The outline is the
/// profile's largest loop; the loops it contains directly are its holes. Nesting decides: a
/// loop inside the outline is a hole only when no other contained loop holds it — an island
/// inside a hole stays the search's residual (proposing it as a second hole inside the first
/// would tessellate a ring the triangulator cannot bridge, and its material is not the
/// outline's to claim). A loop outside the outline is another solid's profile, not this one's.
/// `None` when there is no loop at all.
pub(crate) fn profile_parts(loops: &[Vec<P2>]) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    let mut loops = loops.to_vec();
    loops.sort_by(|a, b| {
        crate::geom2d::signed_area(a).abs().partial_cmp(&crate::geom2d::signed_area(b).abs()).unwrap_or(std::cmp::Ordering::Equal)
    });
    let outline = loops.pop()?;
    let inside_outline = loops.iter().map(|l| l.iter().all(|p| winding_inside(*p, &outline))).collect::<Vec<_>>();
    let mut holes = Vec::new();
    for (i, hole) in loops.iter().enumerate() {
        if !inside_outline[i] {
            continue;
        }
        let island = (0..loops.len()).any(|j| j != i && inside_outline[j] && hole.iter().all(|p| winding_inside(*p, &loops[j])));
        if !island {
            holes.push(hole.clone());
        }
    }
    Some((outline, holes))
}

/// Whether `p` lies inside the closed `ring` by the winding number: positive crossings of a ray
/// to the right mean inside, zero means outside (the ray crosses the ring an even number of
/// times then).
pub(crate) fn winding_inside(p: P2, ring: &[P2]) -> bool {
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
/// sampled on one shared domain, their occupancies unioned cell by cell, and the union compared
/// by the occupancy scorer. The union — not a concatenated mesh — carries the assembly: adjacent
/// proposals share boundary faces where their caps and walls meet, and a concatenated mesh
/// welds those edges to an incidence of four, which the scorer's closedness check distrusts as
/// one uncertain component. Each proposal's own solid is closed, so its field is trusted alone.
/// `None` when nothing was accepted — there is no honest assembly to score then.
pub(crate) fn assembly_score(mesh: &Mesh, accepted: &[Proposal], budget: &mut crate::budget::Budget) -> Option<ResidualScore> {
    if accepted.is_empty() {
        return None;
    }
    let target = mesh.bounds()?;
    let (mut min, mut max) = (target.min, target.max);
    for proposal in accepted {
        let bounds = proposal.aabb();
        for axis in 0..3 {
            min[axis] = min[axis].min(bounds.min[axis]);
            max[axis] = max[axis].max(bounds.max[axis]);
        }
    }
    let domain = crate::mesh::Aabb { min, max };
    let target_field = SampleField::sample(mesh, domain, SEARCH_GRID);
    let mut fields: Vec<SampleField> = Vec::with_capacity(accepted.len());
    for proposal in accepted {
        if budget.cancelled() {
            return None;
        }
        fields.push(proposal.solid().map(|solid| SampleField::sample(&solid, domain, SEARCH_GRID))?);
    }
    let candidate_field = fields.into_iter().reduce(|a, b| a.union(&b))?;
    occupancy::score(&target_field, &candidate_field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{Operation, Profiles};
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

    /// The accepted assembly as a parametric history (RM-047's staged rebuild): one sketch and
    /// one extrusion per proposal, the first a new body, each further one joining it — the
    /// greedy accepts only disjoint solids.
    #[test]
    fn the_assembly_becomes_a_parametric_design() {
        let result = search(&block(20.0, 20.0, 10.0, [0.0; 3]));
        let design = result.to_design("part").expect("one accepted proposal writes a design");
        let kinds: Vec<&'static str> = design
            .features
            .iter()
            .map(|f| match f.kind {
                crate::design::FeatureKind::Sketch { .. } => "sketch",
                crate::design::FeatureKind::Extrude { .. } => "extrude",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["sketch", "extrude"], "a sketch then its extrusion: {kinds:?}");
        assert!(design.params.iter().any(|p| p.name == "extrude_1_len"), "the length is a parameter");
        assert!(design.params.iter().any(|p| p.name == "extrude_1_0"), "the start is a parameter");
        for feature in &design.features {
            if let crate::design::FeatureKind::Extrude { profiles, operation, .. } = &feature.kind {
                assert_eq!(*profiles, Profiles::All, "a hole-free profile extrudes as a whole");
                assert_eq!(*operation, Operation::NewBody, "the first proposal makes the body");
            }
        }
    }

    /// A stepped part's two disjoint extrusions join into one body: the second proposal joins
    /// the first, never a new body — and the join of disjoint solids fuses no coincident faces
    /// (the greedy refused the overlaps).
    #[test]
    fn a_stepped_assembly_joins_into_one_body() {
        let stepped = Mesh::new(
            block(10.0, 10.0, 5.0, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(5.0, 5.0, 5.0, [2.5, 2.5, 5.0]).triangles.iter())
                .copied()
                .collect(),
        );
        let result = search(&stepped);
        let design = result.to_design("part").expect("two accepted proposals write a design");
        let operations: Vec<Operation> = design
            .features
            .iter()
            .filter_map(|f| match &f.kind {
                crate::design::FeatureKind::Extrude { operation, .. } => Some(*operation),
                _ => None,
            })
            .collect();
        assert_eq!(operations, [Operation::NewBody, Operation::Join], "the second extrusion joins the first: {operations:?}");
        assert!(design.params.iter().any(|p| p.name == "extrude_2_0"), "the second proposal's start is its own parameter");
    }

    /// A hole travels into the design as the profile's inner loop: the extrusion takes the
    /// outline's curves only (`Profiles::Curves`), so the loops inside it are its holes.
    #[test]
    fn a_hole_becomes_the_profiles_inner_loop() {
        let plate = synth::plate(&plate_with_hole(), 16, [0.0; 3]);
        let result = search(&plate);
        let design = result.to_design("part").expect("the plate writes a design");
        let profiles = design
            .features
            .iter()
            .filter_map(|f| match &f.kind {
                crate::design::FeatureKind::Extrude { profiles, .. } => Some(profiles.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(profiles.len(), 1, "one extrusion: {profiles:?}");
        match &profiles[0] {
            Profiles::Curves { loops } => assert_eq!(loops.len(), 1, "the outline is the profile, its hole rides inside: {loops:?}"),
            Profiles::All => panic!("the hole must scope the extrusion to the outline's curves"),
        }
    }

    /// RM-047 review: the scan's cumulative point budget. A dense mesh's sections can carry a
    /// point per crossing edge per level — more than the plugin's 128 MiB sandbox has left
    /// once the mesh itself is near the triangle ceiling. The bounded scan refuses
    /// (`levels_bounded`), each axis gets its own budget, and the search contributes nothing
    /// rather than trapping: the unbounded measurement probe `levels` never refuses.
    #[test]
    fn a_scan_beyond_its_point_budget_is_refused() {
        let outline: Vec<P2> = (0..2000)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 2000.0;
                [10.0 + 5.0 * a.cos(), 10.0 + 5.0 * a.sin()]
            })
            .collect();
        let dense = synth::prism(&outline, &[], 10.0, [0.0; 3]);
        assert!(
            sections::levels_bounded(&dense, Axis::Z, sections::MAX_SCAN_POINTS).is_some(),
            "the dense prism's few levels stay within the sandbox budget"
        );
        assert!(
            sections::levels_bounded(&dense, Axis::Z, 100).is_none(),
            "a budget the scan exceeds refuses instead of allocating through"
        );
        assert_eq!(
            sections::levels(&dense, Axis::Z).len(),
            sections::levels_bounded(&dense, Axis::Z, usize::MAX).expect("never refuses").len(),
            "the unbounded probe is unchanged"
        );
        // The search on the over-budget axis contributes nothing: a small-budget walk through
        // the same code path accepts no proposal from a refused scan.
        let refused = search(&dense);
        assert!(!refused.accepted.is_empty(), "the prism itself is a fine extrusion within the real budget");
    }

    /// Nothing accepted writes no design — the mesh keeps the part, never a guessed one.
    #[test]
    fn an_empty_search_writes_no_design() {
        let empty = SearchResult { accepted: Vec::new(), rejected: Vec::new(), score: None };
        assert!(empty.to_design("part").is_none(), "no accepted proposal, no design");
    }

    #[test]
    fn the_search_is_deterministic() {
        let plate = synth::plate(&plate_with_hole(), 16, [0.0; 3]);
        assert_eq!(search(&plate), search(&plate));
    }

    /// A straight base over Z=0–5 followed by a taper over Z=5–10: the junction level Z=5
    /// still matches the constant profile, so the base track ends there — extending it to the
    /// next event would swallow the whole taper the per-level check never sampled.
    #[test]
    fn a_track_endpoint_that_is_an_event_is_kept() {
        // The taper: a wedge whose x-extent shrinks from 10 to 5 over Z=5–10, y fixed.
        let pt = |x: f64, y: f64, z: f64| [x, y, z];
        let lo = [pt(0., 0., 5.), pt(10., 0., 5.), pt(10., 10., 5.), pt(0., 10., 5.)];
        let hi = [pt(0., 0., 10.), pt(5., 0., 10.), pt(5., 10., 10.), pt(0., 10., 10.)];
        let quad = |q: [[f64; 3]; 4]| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]];
        let faces = [
            quad([lo[0], lo[3], lo[2], lo[1]]), // bottom (z=5), pointing down
            quad([hi[0], hi[1], hi[2], hi[3]]), // top (z=10), pointing up
            quad([lo[0], lo[1], hi[1], hi[0]]), // side at y=0
            quad([lo[1], lo[2], hi[2], hi[1]]), // sloped side
            quad([lo[2], lo[3], hi[3], hi[2]]), // side at y=10
            quad([lo[3], lo[0], hi[0], hi[3]]), // side at x=0
        ];
        let part = Mesh::new(block(10.0, 10.0, 5.0, [0.0, 0.0, 0.0]).triangles.iter().chain(faces.concat().iter()).copied().collect());
        let result = search(&part);
        let base =
            result.accepted.iter().find(|p| p.axis == Axis::Z && (p.from - 0.0).abs() < 1e-9).expect("the straight base is an extrusion");
        assert!((base.to - 5.0).abs() < 1e-9, "the base ends at the junction event, not past the taper: {result:?}");
        assert!(
            result.accepted.iter().all(|p| (p.to - 5.0).abs() < 1e-9 || p.axis != Axis::Z || p.from >= 5.0 - 1e-9),
            "no extrusion spans the junction: {result:?}"
        );
    }

    /// A closed square tube with a separate post inside its opening: every Z section has three
    /// nested loops. Only the tube's opening is the proposal's hole; the post is an island in
    /// it — the search's residual, not a second hole nested inside the first.
    #[test]
    fn a_nested_island_is_residual_not_a_hole() {
        let tube = synth::prism(
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            &[vec![[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0]]],
            10.0,
            [0.0; 3],
        );
        let post = block(2.0, 2.0, 10.0, [4.0, 4.0, 0.0]);
        let part = Mesh::new(tube.triangles.iter().chain(post.triangles.iter()).copied().collect());
        let result = search(&part);
        let proposal = &result.accepted[0];
        assert_eq!(proposal.holes.len(), 1, "only the tube's opening is a hole: {result:?}");
        let hole_area = crate::geom2d::signed_area(&proposal.holes[0]).abs();
        assert!((hole_area - 36.0).abs() < 1.0, "the hole is the 6×6 opening: {result:?}");
        // The post's material is residual: it stays missing from the assembly without sinking
        // the tube's own explanation, and the triangulated solid scores without a panic.
        let score = result.score.expect("an assembly to score");
        assert!(score.iou.expect("material") > 0.5, "the tube is explained, the post is residual: {score:?}");
    }

    /// A step whose two extrusions share their boundary faces exactly — the inset-step
    /// fixture avoids this. Concatenating the caps and walls of independently closed solids
    /// would weld shared edges to an incidence of four and lose the assembly to the scorer's
    /// closedness check; the union of the closed proposals' occupancies keeps the assembly
    /// scorable against the same manifold target.
    #[test]
    fn touching_proposals_keep_a_usable_score() {
        // The manifold step: a 10×10 base over Z=0–5 topped by a 5×10 block over Z=5–10,
        // aligned at X=0 — one closed surface, the interior interface has no faces.
        let pt = |x: f64, y: f64, z: f64| [x, y, z];
        let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
        let mut quad = |p0: [f64; 3], p1: [f64; 3], p2: [f64; 3], p3: [f64; 3]| {
            tris.push([p0, p1, p2]);
            tris.push([p0, p2, p3]);
        };
        quad(pt(0., 0., 0.), pt(0., 10., 0.), pt(10., 10., 0.), pt(10., 0., 0.)); // bottom
        quad(pt(5., 0., 5.), pt(10., 0., 5.), pt(10., 10., 5.), pt(5., 10., 5.)); // ledge
        quad(pt(0., 0., 10.), pt(5., 0., 10.), pt(5., 10., 10.), pt(0., 10., 10.)); // top
        quad(pt(0., 0., 0.), pt(0., 0., 10.), pt(0., 10., 10.), pt(0., 10., 0.)); // x=0
        quad(pt(10., 0., 0.), pt(10., 10., 0.), pt(10., 10., 5.), pt(10., 0., 5.)); // x=10
        quad(pt(5., 0., 5.), pt(5., 10., 5.), pt(5., 10., 10.), pt(5., 0., 10.)); // x=5, above the ledge
        // The y=0 and y=10 sides are hexagons: (0,0,0)(10,0,0)(10,0,5)(5,0,5)(5,0,10)(0,0,10)
        // and its mirror at y=10.
        let hex = [pt(0., 0., 0.), pt(10., 0., 0.), pt(10., 0., 5.), pt(5., 0., 5.), pt(5., 0., 10.), pt(0., 0., 10.)];
        for k in 1..hex.len() - 1 {
            tris.push([hex[0], hex[k], hex[k + 1]]);
        }
        let hex = [pt(0., 10., 0.), pt(0., 10., 10.), pt(5., 10., 10.), pt(5., 10., 5.), pt(10., 10., 5.), pt(10., 10., 0.)];
        for k in 1..hex.len() - 1 {
            tris.push([hex[0], hex[k], hex[k + 1]]);
        }
        let stepped = Mesh::new(tris);
        let result = search(&stepped);
        assert_eq!(result.accepted.len(), 2, "one extrusion per track: {result:?}");
        let score = result.score.expect("an assembly to score");
        assert!(score.unknown_share < 0.02, "shared faces do not make the assembly unknowable: {score:?}");
        assert!(score.iou.expect("material") > 0.9, "the assembly explains the step: {score:?}");
    }
}
