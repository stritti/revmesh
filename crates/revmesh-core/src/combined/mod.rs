//! Combined extrusions: parts that are the intersection of outlines extruded along X, Y and Z.
//!
//! mesh2cad falls back to booleans of straight extrusions when no single prism fits (its `csg`
//! module). The first of them is a part whose every face is flat and parallel to at least one of
//! the axes, and that is the intersection of its silhouettes along X, Y and Z, each extruded right
//! across it: the three views of a drawing, as a plate seen from above cut by a ramp seen from
//! the side. revmesh recognises that part, with openings through its outlines and straight
//! blind cuts into it (see [`cuts`]); holes and unions of partial extrusions follow.
//!
//! The silhouette along an axis is the union of the facets facing along it, projected (see
//! [`silhouette`]); an axis whose silhouette is the box's side adds nothing and is left out. The
//! mesh lies inside the intersection by construction, and it is the intersection when every
//! facet lies on the intersection's boundary (on a side of an outline's extrusion, or on the
//! bounding box) and the volumes agree: no face lies inside, so nothing is missing. The facets
//! that do lie inside must be the floors and walls of cuts, which then count as boundary too.
//! Round holes are found as bores first and set aside (see [`holes`]); each must then be a round
//! opening through an outline or a round cut from a face, which becomes the hole.

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

mod cones;
mod curves;
pub(crate) mod cuts;
pub(crate) mod dispatch;
pub(crate) mod edges;
mod holes;
pub(crate) mod silhouette;
mod spheres;
mod steps;
#[cfg(test)]
mod tests;
pub(crate) mod volume;

pub(crate) use silhouette::segment_distance;
use silhouette::{P2, area2};

use crate::mesh::{Mesh, Vec3, cross, dot, length, snap_mm, sub};
use crate::reason::Reason;
use crate::recognize::{ArcSide, Axis, CombinedHole, CombinedSpec, CurvedCut, Extrusion};

/// The fit tolerance, as for plates: STL coordinates have about seven significant digits.
const REL_TOLERANCE: f64 = 1e-5;
const MIN_TOLERANCE: f64 = 1e-3;

/// A facet is parallel to an axis when its unit normal's component along it is at most this.
const PARALLEL: f64 = 1e-4;

/// The cosine of half a degree: a facet normal this close to an axis faces along it
/// (`along_axes`).
const NEAR_AXIS_COS: f64 = 0.999_961_923_064_171_4;

/// At most this many planes, counted roughly (a plane split by rounding may count twice).
const MAX_PLANES: usize = 4096;

/// A facet lies on a side when its normal is within this cosine of the side's outward normal.
const SIDE_COS: f64 = 0.9999;

const TILTED: Reason = Reason::new("reason.combined.tilted");
const INSIDE: Reason = Reason::new("reason.combined.inside");
/// A set-aside band of facets along an edge is no round or 45° chamfer of the sharp part's edges.
const BAND: Reason = Reason::new("reason.combined.edge_band");

/// The combined recogniser's stages in pipeline order, each with the refusal reasons it gives:
/// how far a refused part got. Every attempt (with and without the edge bands set aside) stops at
/// some stage, and the furthest one is the part's real blocker — the attempt that got furthest
/// explains the most of the part. The real-corpus report records it, so a change that moves
/// parts closer to recognition shows even while each still has a blocker left (all-or-nothing
/// recognition would hide it).
/// One stage of the combined recogniser's pipeline: its name and the refusal reasons it gives.
pub(crate) struct Stage {
    pub name: &'static str,
    pub refusal_ids: &'static [&'static str],
}

pub(crate) const STAGES: [Stage; 9] = [
    Stage {
        name: "faces",
        refusal_ids: &["reason.mesh.empty", "reason.combined.tilted", "reason.combined.curved_surface", "reason.combined.revolved_surface"],
    },
    Stage { name: "planes", refusal_ids: &["reason.combined.too_many_planes"] },
    Stage {
        name: "silhouettes",
        refusal_ids: &[
            "reason.combined.too_many_edges",
            "reason.combined.silhouette_open",
            "reason.combined.silhouette_self_touching",
            "reason.combined.silhouette_not_one",
        ],
    },
    Stage { name: "cuts", refusal_ids: &["reason.combined.too_many_inside", "reason.combined.inside", "reason.combined.cuts_overlap"] },
    Stage { name: "extrusions", refusal_ids: &["reason.combined.not_two_axes"] },
    Stage { name: "volume", refusal_ids: &["reason.combined.volume"] },
    Stage { name: "holes_and_arcs", refusal_ids: &["reason.combined.hole", "reason.combined.curved"] },
    Stage {
        name: "edge_bands",
        refusal_ids: &[
            "reason.combined.edge_band",
            "reason.combined.top_edge_unsupported",
            "reason.combined.bottom_edge_unsupported",
            "reason.combined.step_edge_unsupported",
        ],
    },
    Stage { name: "final_volume", refusal_ids: &["reason.combined.coarse_holes"] },
];

/// The index in [`STAGES`] of the stage that refuses with `reason` (0 for an unknown one).
pub(crate) fn stage(reason: &Reason) -> usize {
    STAGES.iter().position(|s| s.refusal_ids.contains(&reason.id())).unwrap_or(0)
}

/// Of two reasons the one from the later stage; on a tie `later` (the later attempt's, as before).
#[cfg(test)]
pub(crate) fn furthest(earlier: Reason, later: Reason) -> Reason {
    if stage(&earlier) > stage(&later) { earlier } else { later }
}

/// The combined extrusion `mesh` is, its bounding box's lowest corner at the origin, and where
/// that corner was. `Err` carries the reason in the user's words.
/// A refusal of the combined pipeline, optionally carrying the sharp core (the extrusions
/// without cuts, holes or edge treatments) the attempt got to before failing at a late stage —
/// the graded fallback's basis (roadmap 10.6, RM-021).
#[derive(Debug, Clone)]
pub(crate) struct Refusal {
    /// Why the part is no combination.
    pub reason: Reason,
    /// The sharp core, when the refusal came after the extrusions were determined.
    pub core: Option<(CombinedSpec, Vec3)>,
}

/// The tilted facets one attempt left at the faces gate.
type Tilted = Vec<([Vec3; 3], Vec3)>;

/// What [`tilted_residue`] has recorded so far.
enum Recording {
    /// No attempt has reached the faces gate yet.
    Nothing,
    /// The fewest tilted facets an attempt left.
    Fewest(Tilted),
}

std::thread_local! {
    /// Diagnostics (roadmap 11.5, RM-035): while [`tilted_residue`] runs, the tilted facets the
    /// faces gate saw, in the attempt that left the fewest (`Some(vec![])` once one passed it).
    static TILTED_RESIDUE: std::cell::RefCell<Option<Recording>> = const { std::cell::RefCell::new(None) };
}

/// The facets the combined recogniser's faces gate refuses as tilted — after the needles are
/// dropped, the near-axis facets turned along their axis and the bores, chamfers, tapers, curved
/// walls and bands set aside — in the attempt that left the fewest, in the mesh's own
/// coordinates. Empty when an attempt passed the gate. A measurement aid (roadmap 11.5): the
/// residue a revolve or sweep writer would have to explain.
pub(crate) fn tilted_residue(mesh: &Mesh) -> Vec<([Vec3; 3], Vec3)> {
    TILTED_RESIDUE.with(|r| *r.borrow_mut() = Some(Recording::Nothing));
    let _ = recognize_combined_graded(mesh);
    match TILTED_RESIDUE.with(|r| r.borrow_mut().take()) {
        Some(Recording::Fewest(tilted)) => tilted,
        _ => Vec::new(),
    }
}

/// Records the tilted facets of one attempt for [`tilted_residue`], keeping the fewest.
fn record_tilted(facets: &[([Vec3; 3], Vec3)], origin: Vec3) {
    TILTED_RESIDUE.with(|r| {
        let mut r = r.borrow_mut();
        let Some(best) = r.as_mut() else { return };
        let tilted: Vec<_> = facets
            .iter()
            .filter(|(_, n)| n.iter().all(|c| c.abs() > PARALLEL))
            .map(|(t, n)| (t.map(|p| [p[0] + origin[0], p[1] + origin[1], p[2] + origin[2]]), *n))
            .collect();
        if !matches!(best, Recording::Fewest(b) if b.len() <= tilted.len()) {
            *best = Recording::Fewest(tilted);
        }
    });
}

pub(crate) fn recognize_combined(mesh: &Mesh) -> Result<(CombinedSpec, Vec3), Reason> {
    recognize_combined_graded(mesh).map_err(|r| r.reason)
}

/// The combined pipeline, but a late-stage refusal carries the sharp core it reached.
pub(crate) fn recognize_combined_graded(mesh: &Mesh) -> Result<(CombinedSpec, Vec3), Box<Refusal>> {
    let bounds = mesh.bounds().ok_or_else(|| Box::new(Refusal { reason: Reason::new("reason.mesh.empty"), core: None }))?;
    let size = bounds.size().map(snap_mm);
    let tol = (size.iter().copied().fold(0.0, f64::max) * REL_TOLERANCE).max(MIN_TOLERANCE);
    // The facets with their unit normals, the box's corner moved to the origin.
    let mut all: Vec<([Vec3; 3], Vec3)> = mesh
        .triangles
        .iter()
        .filter_map(|t| {
            let t = t.map(|p| sub(p, bounds.min));
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = length(n);
            let n = along_axes(&t, n.map(|c| c / len), tol);
            // A needle tilted to every axis is left out: any facing given it would put it on
            // some wall it is not on. A needle facing along an axis stays, with what little
            // it covers (a face fanned into needles keeps its coverage).
            (len > tol * tol && !(n.iter().all(|c| c.abs() > PARALLEL) && needle(&t, tol))).then_some((t, n))
        })
        .collect();
    // Balls cut into the part (roadmap 11.3) are set aside first: the bands, bores and the faces
    // gate below would take their facets, and they become curved cuts of every attempt.
    let mut curved = spheres::take_spheres(&mut all, size, tol);
    // The bores' walls are set aside: an exporter may tilt their facets a little to every axis.
    let (mut bores, mut facets, _) = holes::find_bores(&all, tol);
    // Nothing below reads the full facet list again: free it before the next copies are made, so
    // a mesh at the recognition ceiling holds one full-sized facet list, not two.
    drop(all);
    let (chamfers, cones) = holes::find_chamfers(&mut bores, &mut facets, size, tol);
    let tapers = holes::find_tapers(&bores, &mut facets, size, tol);
    // Cones cut into the part (roadmap 11.3) are set aside here, after the chamfers and tapers
    // (a bore's countersink is one of those, not a cut) and before the bands: the clustering or
    // the faces gate would take their facets, and they become curved cuts of every attempt.
    let cone_asides = cones::take_cones(&mut facets, size, tol);
    curved.cuts.extend(cone_asides.cuts);
    curved.facets.extend(cone_asides.facets);

    // A mid-height step band (roadmap 8.4/9.3) is found before the curved walls are: a step
    // edge's round strip is itself a cylinder along the edge, which `curves` would read as an arc
    // side of an outline. The step bands' facets (strips, corner blends, end caps) are skipped in
    // the wall search used for the step attempts below, and set aside there.
    let pre_clusters = steps::cluster_bands(&facets, size, tol);
    let mut step_bands: Vec<steps::StepBand> = Vec::new();
    let mut in_step = vec![false; facets.len()];
    for cl in pre_clusters {
        if cl.z_lo > tol && cl.z_hi < size[2] - tol {
            let b = steps::StepBand::from_cluster(&facets, cl, tol);
            for &i in &b.indices {
                in_step[i] = true;
            }
            step_bands.push(b);
        }
    }
    // The step attempts first, in their own scope: the step bands set aside, the top/bottom bands
    // (roadmap 8.4) clustered from the remaining facets at the faces, tried first — the bands'
    // extents fed into every silhouette, so the sharp core keeps its full outlines and corners.
    // The skipping wall search and its facet copy live only inside this block: at the 335k-triangle
    // recognition ceiling, holding both full-sized facet paths at once would exceed the plugins'
    // 128 MiB WASM limit. When a band turns out to be no such treatment, the plain path below
    // refuses the part as before.
    let mut step_refusal: Option<Box<Refusal>> = None;
    if !step_bands.is_empty() {
        let mut wall_taken_skip = vec![false; facets.len()];
        let walls_skip = curves::find_curved_walls(&facets, size, tol, Some(&in_step), &mut wall_taken_skip);
        // Sized up front: collecting a filter grows by doubling, up to twice the list's bytes.
        let kept = |i: usize| !in_step[i] && !wall_taken_skip[i];
        let mut facets_skip: Vec<([Vec3; 3], Vec3)> = Vec::with_capacity((0..facets.len()).filter(|&i| kept(i)).count());
        facets_skip.extend(facets.iter().enumerate().filter(|(i, _)| kept(*i)).map(|(_, f)| *f));
        let at = Attempt {
            mesh,
            bores: &bores,
            chamfers: &chamfers,
            cones: &cones,
            tapers: &tapers,
            walls: &walls_skip,
            curved: &curved,
            bounds,
            size,
            tol,
        };
        match try_attempts(&at, &facets_skip, &step_bands, false) {
            Ok(out) => return Ok(out),
            Err(why) => step_refusal = Some(why),
        }
    }
    // The plain path: no step bands (a mid-height cluster may be a curved wall), the walls searched
    // over all facets, the top/bottom bands clustered from the remaining ones, and as the last
    // resort no bands at all.
    let mut wall_taken_full = vec![false; facets.len()];
    let walls_full = curves::find_curved_walls(&facets, size, tol, None, &mut wall_taken_full);
    // The last use of `facets`: the walls' facets are dropped in place rather than copied out.
    let mut facets_full = facets;
    let mut index = 0;
    facets_full.retain(|_| {
        index += 1;
        !wall_taken_full[index - 1]
    });
    drop(wall_taken_full);
    // Drop the full-sized scratch array before enriching the refusal: holding it while
    // `into_tilted_detail` allocates another facet array can exceed the 128 MiB WASM limit.
    let plain = {
        let at = Attempt {
            mesh,
            bores: &bores,
            chamfers: &chamfers,
            cones: &cones,
            tapers: &tapers,
            walls: &walls_full,
            curved: &curved,
            bounds,
            size,
            tol,
        };
        let result = try_attempts(&at, &facets_full, &[], true);
        drop(facets_full);
        result
    };
    match plain {
        Ok(out) => Ok(out),
        Err(why) => Err(match step_refusal {
            Some(s) => furthest_refusal(s, why),
            None => why,
        }
        .into_tilted_detail(mesh, tol)),
    }
}

impl Refusal {
    /// A `reason.combined.tilted` refusal says which general surface the tilted facets form, when
    /// they fit one (roadmap 10.4, RM-017): cylinder of any axis, sphere or cone, with its
    /// parameters. At the pinned design format such a surface cannot be written, so this is a
    /// report improvement, not a conversion — the reason id changes to
    /// `reason.combined.curved_surface`, the stage stays the faces stage.
    fn into_tilted_detail(self, mesh: &Mesh, tol: f64) -> Box<Refusal> {
        if self.reason.id() != TILTED.id() {
            return Box::new(self);
        }
        let facets = crate::surface::facets(mesh);
        // RM-034 (roadmap 11.4): name the tangent constant-radius blend strips and the sharp
        // core they leave, so the refusal says what was set aside, not only what remains.
        let blends = crate::blend::classify_blends(&facets, tol);
        let blend_note = crate::blend::summary(facets.len(), &blends);
        let with_blends = |detail: String| {
            if blends.is_empty() { detail } else { format!("{detail}; blends: {blend_note}") }
        };
        // RM-035 (roadmap 11.5): classify the tilted residue kinematically — rotational, extruded,
        // spherical or helical, with axis and residual — independently of the primitive fits, so
        // a residue the primitive classifiers cannot name (a helix, say) is still reported.
        let kinematic = crate::kinematic::classify_kinematic(&facets, tol);
        let with_kinematic = |detail: String| match &kinematic {
            Some(k) => format!("{detail}; kinematic: {}, {}", k.kind(), k.detail()),
            None => detail,
        };
        // A whole-part primitive (one component covering all tilted facets) wins; otherwise try
        // a whole-part surface of revolution before falling back to a patch-level primitive, so
        // a multi-section lathe is not reported as the sphere one of its bands fits (RM-019).
        if let Some(surface) = crate::surface::classify_curved_whole(&facets, tol) {
            return Box::new(Refusal {
                reason: Reason::new("reason.combined.curved_surface")
                    .with("kind", surface.kind())
                    .with("detail", with_blends(with_kinematic(surface.detail()))),
                core: self.core,
            });
        }
        if let Some(revolved) = crate::surface::classify_revolve(&facets, tol) {
            return Box::new(Refusal {
                reason: Reason::new("reason.combined.revolved_surface")
                    .with("kind", revolved.kind())
                    .with("detail", with_blends(with_kinematic(revolved.detail()))),
                core: self.core,
            });
        }
        if let Some(surface) = crate::surface::classify_curved(&facets, tol) {
            return Box::new(Refusal {
                reason: Reason::new("reason.combined.curved_surface")
                    .with("kind", surface.kind())
                    .with("detail", with_blends(with_kinematic(surface.detail()))),
                core: self.core,
            });
        }
        Box::new(self)
    }
}

/// The refusal of the attempt that got furthest through [`STAGES`], keeping its core when it has one.
fn furthest_refusal(a: Box<Refusal>, b: Box<Refusal>) -> Box<Refusal> {
    if stage(&a.reason) > stage(&b.reason) { a } else { b }
}

/// One combined recognition's shared inputs (the recognition context of #327): the mesh and the
/// features set aside before the band attempts run — the bores, their mouth chamfers, floor
/// tapers, cones, the curved walls and the sphere/cone patches — plus the frame every attempt
/// reads them in. Bundled so `try_attempts`/`recognize_core` take one input, not a dozen.
#[derive(Clone, Copy)]
struct Attempt<'a> {
    mesh: &'a Mesh,
    bores: &'a [holes::Bore],
    chamfers: &'a [[f64; 2]],
    cones: &'a [(Axis, ([Vec3; 3], Vec3))],
    tapers: &'a [f64],
    walls: &'a [curves::CurvedWall],
    curved: &'a spheres::CurvedPatches,
    bounds: crate::mesh::Aabb,
    size: [f64; 3],
    tol: f64,
}

/// The band attempts over `facets`: each top/bottom band combination (roadmap 8.4) set aside, the
/// rest as the sharp core, the silhouettes over all of `all_facets` (a band's curtain fills its
/// silhouette out to the face, as before). With `plain`, the no-band core is tried as well — for
/// the step path that only happens when there are no face bands but step bands to verify. The
/// mid-height `step_bands` (roadmap 8.4/9.3) are passed through to every attempt; when none
/// succeeds, the refusal of the attempt that got furthest ([`STAGES`]) is returned.
fn try_attempts(
    at: &Attempt,
    facets: &[([Vec3; 3], Vec3)],
    step_bands: &[steps::StepBand],
    plain: bool,
) -> Result<(CombinedSpec, Vec3), Box<Refusal>> {
    let Attempt { size, tol, .. } = *at;
    // Only the face bands are clustered here; the mid-height step bands arrive as the parameter
    // (in the step path they were already set aside from `facets`, so they would not re-cluster).
    let clusters = steps::cluster_bands(facets, size, tol);
    let mut top_band: Option<edges::Band> = None;
    let mut bottom_band: Option<edges::Band> = None;
    for cl in clusters {
        if cl.z_hi >= size[2] - tol && size[2] - cl.z_lo > tol {
            top_band = Some(edges::band_from(facets, cl.indices));
        } else if cl.z_lo <= tol && cl.z_hi > tol {
            bottom_band = Some(edges::band_from(facets, cl.indices));
        }
    }
    // Each (top, bottom) band combination is tried with the step bands' bounding boxes fed into
    // the silhouettes first without, then with: a concave band lies outside the sharp core, so
    // its box would add phantom material (a shelf, a wall), while a convex band whose end caps
    // were absorbed into it needs its box to restore the sharp corner.
    let mut attempts: Vec<(Option<&edges::Band>, Option<&edges::Band>, bool)> = Vec::new();
    let combos: Vec<(Option<&edges::Band>, Option<&edges::Band>)> = match (&top_band, &bottom_band) {
        (Some(t), Some(b)) => vec![(Some(t), Some(b)), (Some(t), None), (None, Some(b))],
        (Some(t), None) => vec![(Some(t), None)],
        (None, Some(b)) => vec![(None, Some(b))],
        (None, None) => vec![],
    };
    for (tb, bb) in combos {
        if step_bands.is_empty() {
            attempts.push((tb, bb, false));
        } else {
            attempts.push((tb, bb, false));
            attempts.push((tb, bb, true));
        }
    }
    if plain || (attempts.is_empty() && !step_bands.is_empty()) {
        attempts.push((None, None, false));
        attempts.push((None, None, true));
    }
    let mut refusal: Option<Box<Refusal>> = None;
    for (tb, bb, feed_boxes) in attempts {
        let mut drop = vec![false; facets.len()];
        for b in [tb, bb].into_iter().flatten() {
            for &i in &b.indices {
                drop[i] = true;
            }
        }
        // Without a band set aside the core is all of `facets`: borrowed, not copied.
        let rest: std::borrow::Cow<'_, [([Vec3; 3], Vec3)]> = if drop.iter().any(|d| *d) {
            let mut kept = Vec::with_capacity(drop.iter().filter(|d| !**d).count());
            kept.extend(facets.iter().zip(&drop).filter(|(_, d)| !**d).map(|(f, _)| *f));
            std::borrow::Cow::Owned(kept)
        } else {
            std::borrow::Cow::Borrowed(facets)
        };
        // The step bands' facets are already out of `facets` (the step path passes the filtered
        // copy), so the silhouettes see the sharp core plus the face bands' curtains only; the
        // step bands' bounding boxes are fed in below only when the attempt asks for it.
        match recognize_core(at, facets, &rest, tb, bb, step_bands, feed_boxes) {
            Ok(out) => return Ok(out),
            Err(why) => {
                refusal = Some(match refusal {
                    Some(r) => furthest_refusal(r, why),
                    None => why,
                });
            }
        }
    }
    match recognize_core(at, facets, facets, None, None, step_bands, true) {
        Ok(out) => Ok(out),
        Err(why) => Err(match refusal {
            Some(r) => furthest_refusal(r, why),
            None => why,
        }),
    }
}

/// The combined recognition on `facets` (their corners relative to the box's lowest corner), with
/// the top band `top_band` and the bottom band `bottom_band` set aside when there are any
/// (roadmap 8.4): the TILTED gate, the planes, the boundary and the cuts run on the sharp core's
/// facets, while the silhouettes per axis use all facets — a band facet facing along an axis fills
/// its silhouette up to that face, and facing out of it extends the face's ring out to the
/// crease, so every outline stays the full one. Then the bands are verified against the sharp
/// part's top and bottom edges and carried as its [`TopEdge`] treatments.
#[allow(clippy::too_many_lines)] // one recognition's checks, one result
fn recognize_core(
    at: &Attempt,
    all_facets: &[([Vec3; 3], Vec3)],
    facets: &[([Vec3; 3], Vec3)],
    top_band: Option<&edges::Band>,
    bottom_band: Option<&edges::Band>,
    step_bands: &[steps::StepBand],
    feed_step_boxes: bool,
) -> Result<(CombinedSpec, Vec3), Box<Refusal>> {
    let Attempt { mesh, bores, chamfers, cones, tapers, walls, curved, bounds, size, tol } = *at;
    let no_core = |reason: Reason| Box::new(Refusal { reason, core: None });
    record_tilted(facets, bounds.min);
    if facets.iter().any(|(_, n)| n.iter().all(|c| c.abs() > PARALLEL)) {
        return Err(no_core(TILTED));
    }
    // An outline of straight sides has few planes; a faceted curve has one per facet.
    // Counting stops at the first plane over the limit: a dense mesh has one per facet, and the
    // set of all of them is not needed to refuse it.
    let mut planes: std::collections::HashSet<[i64; 4]> = std::collections::HashSet::new();
    for (t, n) in facets {
        let q = |v: f64, step: f64| (v / step).round() as i64;
        planes.insert([q(n[0], 1e-3), q(n[1], 1e-3), q(n[2], 1e-3), q(dot(*n, t[0]), 16.0 * tol)]);
        if planes.len() > MAX_PLANES {
            return Err(no_core(Reason::new("reason.combined.too_many_planes").with("max", MAX_PLANES)));
        }
    }
    drop(planes);
    let mut extrusions = Vec::new();
    for axis in Axis::ALL {
        // The facets facing along the axis, in its profile coordinates, and each bore across it as
        // the rectangle it covers (its wall's facets, nearly edge on at its sides, would fray the
        // silhouette; along its own axis it covers nothing).
        // Sized up front: on a dense mesh most facets face some axis, and collecting a filter
        // grows by doubling, up to twice the list's bytes.
        let facing = |n: &Vec3| axis.rotate(*n)[2] > PARALLEL;
        // With a band set aside, fill each silhouette out to the sharp edge at that face: the
        // vertical curtain over every band facet's projection, lifted to the face's plane
        // (degenerate where the band runs along the axis; dropped as slivers). The silhouette
        // drops slivers anyway; dropping them here keeps the curtain of a dense band (along Z
        // every one of its triangles is one) out of memory. Counted before `front` is sized, so
        // the list is allocated once at its final length: grown by doubling, a dense band's
        // curtain took up to twice its bytes (the import's peak on a 150k-triangle part).
        let curtains = || {
            [(top_band, size[2]), (bottom_band, 0.0)].into_iter().filter_map(|(b, z)| b.map(|b| (b, z))).flat_map(move |(b, face_z)| {
                let face_r = axis.rotate([0.0, 0.0, face_z]);
                let prof = move |p: Vec3, lift: bool| -> P2 {
                    let r = axis.rotate(p);
                    if lift { [r[0], if axis == Axis::Z { r[1] } else { face_r[1] }] } else { [r[0], r[1]] }
                };
                b.facets.iter().flat_map(move |(t, _)| {
                    let (p0, p1, p2) = (prof(t[0], false), prof(t[1], false), prof(t[2], false));
                    let (q0, q1, q2) = (prof(t[0], true), prof(t[1], true), prof(t[2], true));
                    [(p0, p1, q1, q0), (p1, p2, q2, q1), (p2, p0, q0, q2)].into_iter().flat_map(|(a, b, c, d)| [[a, b, c], [a, c, d]])
                })
            })
        };
        let curtain = |t: &[P2; 3]| !silhouette::is_sliver(t, tol);
        let across_bores = |b: &&holes::Bore| b.axis != axis;
        let across_walls = |w: &&curves::CurvedWall| w.axis != axis;
        let len = all_facets.iter().filter(|(_, n)| facing(n)).count()
            + curved.facets.iter().filter(|(_, n)| facing(n)).count()
            + bores.iter().filter(across_bores).flat_map(|b| b.across(axis)).count()
            + chamfer_front(axis, cones).count()
            + walls.iter().filter(across_walls).flat_map(|w| w.across(axis)).count()
            + curtains().filter(curtain).count()
            + 2 * step_bands.len();
        let mut front: Vec<[P2; 3]> = Vec::with_capacity(len);
        // A ball's facets fill its mouth: the ball is a cut, not an opening of the outline.
        front.extend(all_facets.iter().chain(&curved.facets).filter(|(_, n)| facing(n)).map(|(t, _)| {
            t.map(|p| {
                let q = axis.rotate(p);
                [q[0], q[1]]
            })
        }));
        // Each bore across the axis as the rectangle it covers (its wall's facets, nearly edge on
        // at its sides, would fray the silhouette; along its own axis it covers nothing).
        front.extend(bores.iter().filter(across_bores).flat_map(|b| b.across(axis)));
        front.extend(chamfer_front(axis, cones));
        // A curved wall across the axis is part of the silhouette's boundary; along it, edge on.
        front.extend(walls.iter().filter(across_walls).flat_map(|w| w.across(axis)));
        front.extend(curtains().filter(curtain));
        // A mid-height step band (roadmap 8.4) is not in `all_facets` (the sharp core keeps the
        // step), so feed its bounding box in every silhouette's profile: the box's extremal corner
        // is the sharp step corner, and the outline stays the full one. Only when asked: a
        // concave band lies outside the sharp core, and its box would add phantom material.
        for b in step_bands.iter().filter(|_| feed_step_boxes) {
            let mut lo = [f64::INFINITY; 2];
            let mut hi = [f64::NEG_INFINITY; 2];
            for (t, _) in &b.facets {
                for p in t {
                    let r = axis.rotate(*p);
                    lo[0] = lo[0].min(r[0]);
                    lo[1] = lo[1].min(r[1]);
                    hi[0] = hi[0].max(r[0]);
                    hi[1] = hi[1].max(r[1]);
                }
            }
            if lo[0] < hi[0] && lo[1] < hi[1] {
                front.push([lo, [hi[0], lo[1]], hi]);
                front.push([lo, hi, [lo[0], hi[1]]]);
            }
        }
        // One boundary (counter-clockwise) and the openings through it (clockwise).
        let rings = silhouette::loops(front, tol).map_err(no_core)?;
        let (mut outer, mut openings): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
        if outer.len() != 1 {
            return Err(no_core(Reason::new("reason.combined.silhouette_not_one").with("axis", axis.letter())));
        }
        // A transverse bore's rectangle may cover this axis's own bore mouth (crossing bores,
        // roadmap 3.12): keep the mouth as an opening anyway.
        keep_covered_mouths(axis, bores, size, tol, &mut openings);
        let snap = |ring: Vec<P2>| -> Vec<P2> { ring.into_iter().map(|p| p.map(snap_mm)).collect() };
        let outline = snap(curves::unfrayed_across(walls, axis, outer.remove(0), tol));
        // An opening thinner than ten tolerances (a sliver the staggered corners of a round wall
        // leave between two silhouettes' chords) is none.
        let cutouts: Vec<Vec<P2>> = openings
            .into_iter()
            .filter(|r| {
                let perimeter: f64 =
                    (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
                area2(r).abs() > 10.0 * tol * perimeter
            })
            .map(|mut r| {
                r.reverse();
                snap(r)
            })
            .collect();
        let [u, v] = axis.profile_axes();
        let box_side = size[u] * size[v];
        if cutouts.is_empty() && outline.len() == 4 && (area2(&outline) / 2.0 - box_side).abs() <= tol * (size[u] + size[v]) {
            continue;
        }
        extrusions.push(Extrusion { axis, outline, cutouts, arcs: Vec::new(), cutout_arcs: Vec::new() });
    }
    if extrusions.is_empty() {
        // A box with cuts into it: the box is the outline along Z. Added before the fallback
        // core is captured, so a late refusal's core always carries a solid-producing extrusion.
        extrusions.push(Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [size[0], 0.0], [size[0], size[1]], [0.0, size[1]]],
            cutouts: Vec::new(),
            arcs: Vec::new(),
            cutout_arcs: Vec::new(),
        });
    }
    // What lies inside the outlines' intersection must be cuts into it.
    let base = CombinedSpec {
        size,
        extrusions: extrusions.clone(),
        cuts: Vec::new(),
        curved_cuts: curved.cuts.clone(),
        holes: Vec::new(),
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let inside: Vec<([Vec3; 3], Vec3)> = facets.iter().filter(|(t, n)| !on_boundary(&base, t, *n, tol)).copied().collect();
    let with_core = |reason: Reason| Box::new(Refusal { reason, core: Some((base.clone(), bounds.min.map(snap_mm))) });
    // Whether the outlines' intersection holds `p` (inside every outline, out of its openings).
    let traced: Vec<(Axis, Vec<Vec<P2>>)> = base.extrusions.iter().map(|e| (e.axis, e.rings())).collect();
    let material = |p: Vec3| {
        (0..3).all(|i| p[i] > 0.0 && p[i] < size[i])
            && traced.iter().all(|(axis, rings)| {
                let q = axis.rotate(p);
                inside_ring(&rings[0], [q[0], q[1]]) && !rings[1..].iter().any(|r| inside_ring(r, [q[0], q[1]]))
            })
    };
    // Whether the ring (along `axis`) traces a curved wall standing over `from..to` there.
    let round = |axis: Axis, ring: &[P2], from: f64, to: f64| {
        walls.iter().filter(|w| w.axis == axis).any(|w| {
            let along = w.facets.iter().flat_map(|(t, _)| t.iter().map(|p| p[axis.index()]));
            let (lo, hi) = (along.clone().fold(f64::INFINITY, f64::min), along.fold(f64::NEG_INFINITY, f64::max));
            let off = w.sagitta() + 2.0 * tol;
            lo <= from + tol && hi >= to - tol && ring.iter().all(|p| ((p[0] - w.centre[0]).hypot(p[1] - w.centre[1]) - w.r).abs() <= off)
        })
    };
    // The step bands' bounding boxes in the mesh's own frame: their regions are void in the
    // sharp core the slab reader sweeps (roadmap 11.3), so the removal a pocket's floor treatment
    // hangs from reaches the walls. The bands' facets are in the box's frame; the mesh is not.
    let band_boxes: Vec<(Vec3, Vec3)> = step_bands
        .iter()
        .map(|b| {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for (t, _) in &b.facets {
                for p in t {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
            }
            let c = bounds.min;
            ([lo[0] + c[0], lo[1] + c[1], lo[2] + c[2]], [hi[0] + c[0], hi[1] + c[1], hi[2] + c[2]])
        })
        .collect();
    // The whole mesh (needles too) for its sections, moved to the box's corner as they are read.
    let context = cuts::Context {
        material: &material,
        round: &round,
        rings: &traced,
        triangles: &mesh.triangles,
        corner: bounds.min,
        volume: mesh.volume(),
        band_boxes: &band_boxes,
        bands_off_material: false,
        sections: &cuts::SectionCache::default(),
    };
    let (cuts, found_curved, noise) = cuts::find_cuts(&inside, size, tol, &context).map_err(with_core)?;
    let curved_cuts: Vec<CurvedCut> = curved.cuts.iter().cloned().chain(found_curved).collect();
    if extrusions.len() < 2 && cuts.is_empty() && curved_cuts.is_empty() {
        return Err(no_core(Reason::new("reason.combined.not_two_axes")));
    }
    let mut spec = CombinedSpec {
        size,
        extrusions,
        cuts,
        curved_cuts,
        holes: Vec::new(),
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let bounded = |spec: &CombinedSpec| facets.iter().all(|(t, n)| on_boundary(spec, t, *n, tol) || noise.contains(t));
    if !bounded(&spec) {
        return Err(with_core(INSIDE));
    }
    // A pocket under a band opens on to the face the band hangs off (its rim carries the band):
    // each cut so opened is kept only while every facet still lies on the part's boundary.
    for (b, at_top) in [(top_band, true), (bottom_band, false)] {
        let Some(b) = b else { continue };
        for k in 0..spec.cuts.len() {
            let mut opened = spec.clone();
            if edges::open_pocket(&mut opened.cuts[k], b, size, tol, at_top) && bounded(&opened) {
                spec = opened;
            }
            let mut filled = spec.clone();
            if edges::fill_corner(&mut filled.cuts[k], b, size, tol, at_top) && bounded(&filled) {
                spec = filled;
            }
        }
    }
    let area: f64 = mesh.triangles.iter().map(|t| length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0).sum();
    let measured = mesh.volume();
    // The chamfers on the bores' mouths and the tapers under their floors are no outline's: taken
    // out as true cones. A band's volume is taken out once it is verified, below.
    let has_band = top_band.is_some() || bottom_band.is_some() || !step_bands.is_empty();
    let (found, skip_skin) = (spec.volume() - cones_volume(bores, chamfers, tapers), has_band);
    // Within a skin of the tolerance over the surface, and, for a thin part whose skin is much of
    // it, within the 1% every recognised part's volume keeps. With a band the core's volume is
    // the mesh's plus the band's, so only the 1% gate applies.
    // (A curved wall's chords lie inside its arc by their sagitta, not the tolerance: only the 1%.)
    if !skip_skin && ((walls.is_empty() && (found - measured).abs() > tol * area) || !crate::check::volume_matches(found, measured)) {
        return Err(with_core(
            Reason::new("reason.combined.volume").with("found", format!("{found:.1}")).with("measured", format!("{measured:.1}")),
        ));
    }
    // The holes' true circles hold more than their facets did; a coarsely faceted bore may change
    // the volume past the 1% every recognised part keeps.
    let spec = with_holes(spec, bores, chamfers, tapers, tol).map_err(with_core)?;
    let spec = with_arcs(spec, walls, tol).map_err(with_core)?;
    // The bands (roadmap 8.4) are verified against the sharp part's top and bottom edges now that
    // its Z outline has its arc sides, and carried as the part's edge treatments.
    let mut spec = spec;
    if let Some(b) = top_band {
        spec.top_edge = edges::verify_band(&spec, b, tol, true).map_err(with_core)?;
    }
    if let Some(b) = bottom_band {
        spec.bottom_edge = edges::verify_band(&spec, b, tol, false).map_err(with_core)?;
    }
    // The mid-height step bands (roadmap 8.4) are verified against the sharp part's step edges now.
    if !step_bands.is_empty() {
        let (step_edges, cut_edges) = steps::verify_step_bands(&spec, step_bands, tol).map_err(with_core)?;
        spec.step_edges = step_edges;
        spec.cut_edges = cut_edges;
    }
    if spec.cuts_off_treated_edge(tol) {
        return Err(with_core(BAND));
    }
    // CombinedSpec::volume already takes the edge treatments out, so compare directly.
    let rounded = spec.volume();
    if !crate::check::volume_matches(rounded, measured) {
        return Err(with_core(
            Reason::new("reason.combined.coarse_holes").with("found", format!("{rounded:.1}")).with("measured", format!("{measured:.1}")),
        ));
    }
    Ok((spec, bounds.min.map(snap_mm)))
}

/// The spec with each outline along a curved wall's axis (and a Z outline tracing arcs as
/// chords) read as straight and arc sides (see
/// [`crate::plate::outline_shape`]; a rounded corner becomes an arc side between its tangent
/// points), and every curved wall lying on one of its arc sides.
fn with_arcs(mut spec: CombinedSpec, walls: &[curves::CurvedWall], tol: f64) -> Result<CombinedSpec, Reason> {
    let curved = Reason::new("reason.combined.curved");
    // A curved wall along a cut's outline (a pocket's round side) is the cut's: written as the
    // chords its floor traces, which its staggered corners stray from by at most its sagitta.
    let walls: Vec<&curves::CurvedWall> = walls.iter().filter(|w| !on_cut_chords(&spec, w, tol)).collect();
    for e in &mut spec.extrusions {
        let mine: Vec<&curves::CurvedWall> = walls.iter().copied().filter(|w| w.axis == e.axis).collect();
        if mine.is_empty() {
            // Walls meshed exactly along the axis (no staggered corners) are no curved walls, but
            // the Z outline and its openings may still trace arcs as runs of short chords (a
            // clip's round end, a window's rounded corners): they are read as arc sides where
            // that reading holds. A band runs round them as a torus or cone, which no chord's
            // strip holds, and SolidCraft's booleans meet a chord's edge where a wall of another
            // outline touches the arc (a profile's step tangent to a round end), where they
            // fail; the arc meets it cleanly.
            if e.axis == Axis::Z {
                if let Some((corners, arcs)) = chords_to_arcs(&e.outline, tol) {
                    e.outline = corners;
                    e.arcs = arcs;
                }
                read_cutout_arcs(e, tol);
            }
            continue;
        }
        let (corners, arcs) = read_arcs(&e.outline, tol).ok_or_else(|| curved.clone())?;
        e.outline = corners;
        e.arcs = arcs;
        read_cutout_arcs(e, tol);
        // Every curved wall lies on an arc side of the outline or of an opening.
        let on_ring = |w: &curves::CurvedWall, corners: &[P2], arcs: &[Option<ArcSide>]| {
            let n = corners.len();
            (0..n).any(|i| arcs.get(i).copied().flatten().is_some_and(|arc| w.on_arc(&arc, corners[i], corners[(i + 1) % n], tol)))
        };
        let on_side = |w: &curves::CurvedWall| {
            on_ring(w, &e.outline, &e.arcs) || e.cutouts.iter().zip(&e.cutout_arcs).any(|(corners, arcs)| on_ring(w, corners, arcs))
        };
        if !mine.into_iter().all(on_side) {
            return Err(curved);
        }
    }
    if walls.iter().any(|w| spec.extrusions.iter().all(|e| e.axis != w.axis)) {
        return Err(curved);
    }
    Ok(spec)
}

/// Whether the curved wall `w` is the cuts' along its axis: every corner lies on the outline or
/// an island of one of them (a hub's wall may run past several pockets round it), within that
/// cut's span, at most the wall's sagitta and twice the tolerance off its chords, or on the rest
/// of the part's boundary (where the pockets leave a rib standing against it).
fn on_cut_chords(spec: &CombinedSpec, w: &curves::CurvedWall, tol: f64) -> bool {
    let off = w.sagitta() + 2.0 * tol;
    let near = |ring: &[P2], p: P2| (0..ring.len()).any(|i| segment_distance(p, ring[i], ring[(i + 1) % ring.len()]) <= off);
    let mine: Vec<&crate::recognize::Cut> = spec.cuts.iter().filter(|c| c.axis == w.axis).collect();
    let on_cut = |p: Vec3| {
        let q = w.axis.rotate(p);
        let at = [q[0], q[1]];
        mine.iter().any(|c| q[2] >= c.from - tol && q[2] <= c.to + tol && (near(&c.outline, at) || c.islands.iter().any(|r| near(r, at))))
    };
    // On a side of an outline the wall touches (within the wall's sagitta of it, as the cut's): a
    // rib's end standing against it, which the outline across the rib holds.
    let on_side = |p: Vec3| {
        spec.extrusions.iter().filter(|e| e.axis != w.axis).any(|e| {
            let q = e.axis.rotate(p);
            e.rings().iter().any(|r| near(r, [q[0], q[1]]))
        })
    };
    !mine.is_empty() && w.facets.iter().all(|(t, _)| t.iter().all(|&p| on_cut(p) || on_side(p)))
}

/// The ring `ring` (counter-clockwise) read as straight and arc sides (see
/// [`crate::plate::outline_shape`]; a rounded corner becomes an arc side between its tangent
/// points), its corners snapped and each arc's centre and radius rounded where its corners still
/// lie on the round circle; `None` when the reading needs splines or an ellipse, or two roundings
/// overlap.
fn read_arcs(ring: &[P2], tol: f64) -> Option<(Vec<P2>, Vec<Option<ArcSide>>)> {
    let shape = crate::plate::outline_shape(ring, tol).ok()?;
    if shape.ellipse.is_some() || shape.splines.iter().any(Option::is_some) {
        return None;
    }
    let (corners, mut arcs) = rounded_to_arcs(&shape.corners, &shape.radii, &shape.arcs, tol)?;
    let mut corners: Vec<P2> = corners.into_iter().map(|p| p.map(snap_mm)).collect();
    let n = corners.len();
    // A drawn circle's round values, where the side's corners still lie on it: a single-
    // precision export leaves the fit a few hundred-thousandths off.
    for i in 0..n {
        if let Some(arc) = arcs[i].as_mut() {
            let round = |v: f64| (v * 1000.0).round() / 1000.0;
            let (centre, r) = (arc.centre.map(round), round(arc.r));
            let on = |p: P2| ((p[0] - centre[0]).hypot(p[1] - centre[1]) - r).abs() <= tol;
            if on(corners[i]) && on(corners[(i + 1) % n]) {
                (arc.centre, arc.r) = (centre, r);
            }
        }
    }
    // A circle's two arcs start and end right across from each other: the solver, which holds them
    // at the diameter, moves the centre by a multiple of what the corners lack.
    if let [Some(a), Some(b)] = arcs[..]
        && (a.centre[0] - b.centre[0]).hypot(a.centre[1] - b.centre[1]) <= f64::EPSILON * a.r
        && (a.r - b.r).abs() <= f64::EPSILON * a.r
    {
        let ([x, y], r) = (a.centre, a.r);
        corners = vec![[x - r, y], [x + r, y]];
    }
    Some((corners, arcs))
}

/// Each opening of `e` that traces arcs as runs of chords (a window's rounded corners) read as
/// straight and arc sides, like the outline; an opening no such reading holds for stays as it is.
fn read_cutout_arcs(e: &mut Extrusion, tol: f64) {
    let mut cutout_arcs = Vec::with_capacity(e.cutouts.len());
    for ring in &mut e.cutouts {
        // A loop of arcs only is a bore's shape (left to the holes), not a window's.
        match chords_to_arcs(ring, tol).filter(|(_, arcs)| arcs.iter().any(Option::is_none)) {
            Some((corners, arcs)) => {
                *ring = corners;
                cutout_arcs.push(arcs);
            }
            None => cutout_arcs.push(vec![None; ring.len()]),
        }
    }
    e.cutout_arcs = if cutout_arcs.iter().flatten().any(Option::is_some) { cutout_arcs } else { Vec::new() };
}

/// The outline `outline` read as straight and arc sides when it traces at least one arc as a run
/// of chords (see [`crate::plate::outline_shape`]), its corners snapped; `None` when it traces
/// none, or the reading needs splines or an ellipse, or the roundings overlap.
fn chords_to_arcs(outline: &[P2], tol: f64) -> Option<(Vec<P2>, Vec<Option<ArcSide>>)> {
    if outline.len() < 8 {
        return None;
    }
    let (corners, arcs) = read_arcs(outline, tol)?;
    arcs.iter().any(Option::is_some).then_some((corners, arcs))
}

/// The corners and arc sides of an outline whose corners `radii` rounds (one radius per corner,
/// 0 for a sharp one; empty when every corner is sharp): each rounded corner replaced by its two
/// tangent points and the arc side between them. `None` when two roundings overlap on a side.
fn rounded_to_arcs(corners: &[P2], radii: &[f64], arcs: &[Option<ArcSide>], tol: f64) -> Option<(Vec<P2>, Vec<Option<ArcSide>>)> {
    let n = corners.len();
    let side_arc = |i: usize| arcs.get(i).copied().flatten();
    if radii.iter().all(|&r| r <= 0.0) {
        let arcs = (0..n).map(side_arc).collect();
        return Some((corners.to_vec(), arcs));
    }
    // Where each side's tangent points lie: its start moved in by the rounding at its first
    // corner, its end by the rounding at its last.
    let mut out: Vec<P2> = Vec::new();
    let mut out_arcs: Vec<Option<ArcSide>> = Vec::new();
    let unit = |a: P2, b: P2| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        [d[0] / l, d[1] / l]
    };
    // How far from corner `k` its rounding's tangent points lie along its sides.
    let tangent = |k: usize| {
        let r = radii.get(k).copied().unwrap_or(0.0);
        if r <= 0.0 {
            return 0.0;
        }
        let c = corners[k];
        let (u, w) = (unit(c, corners[(k + n - 1) % n]), unit(c, corners[(k + 1) % n]));
        r / ((u[0] * w[0] + u[1] * w[1]).clamp(-1.0, 1.0).acos() / 2.0).tan()
    };
    for i in 0..n {
        let r = radii.get(i).copied().unwrap_or(0.0);
        let (prev, c, next) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
        if r <= 0.0 {
            out.push(c);
            out_arcs.push(side_arc(i));
            continue;
        }
        // Rounded corners sit between straight sides only.
        if side_arc((i + n - 1) % n).is_some() || side_arc(i).is_some() {
            return None;
        }
        let (u, w) = (unit(c, prev), unit(c, next));
        let half = (u[0] * w[0] + u[1] * w[1]).clamp(-1.0, 1.0).acos() / 2.0;
        let t = r / half.tan();
        // The rounding's tangent points, and those of the roundings at the sides' far ends, must
        // fit on the sides.
        let (back, ahead) = (tangent((i + n - 1) % n), tangent((i + 1) % n));
        if t + back > (c[0] - prev[0]).hypot(c[1] - prev[1]) + tol || t + ahead > (c[0] - next[0]).hypot(c[1] - next[1]) + tol {
            return None;
        }
        let bis = unit([0.0, 0.0], [u[0] + w[0], u[1] + w[1]]);
        let centre = [c[0] + bis[0] * r / half.sin(), c[1] + bis[1] * r / half.sin()];
        let (p, q) = ([c[0] + u[0] * t, c[1] + u[1] * t], [c[0] + w[0] * t, c[1] + w[1] * t]);
        // A left turn (convex corner) sweeps counter-clockwise round the centre.
        let turn = (c[0] - prev[0]) * (next[1] - c[1]) - (c[1] - prev[1]) * (next[0] - c[0]);
        // The side into the corner, now ending at `p`, then the arc from `p` to `q`; the side out
        // of it starts at `q`.
        out.push(p);
        out_arcs.push(Some(ArcSide { centre, r, cw: turn < 0.0 }));
        out.push(q);
        out_arcs.push(side_arc(i));
    }
    // A side the roundings at both its ends use up entirely leaves two coincident corners.
    let m = out.len();
    let keep: Vec<usize> = (0..m).filter(|&k| (out[k][0] - out[(k + 1) % m][0]).hypot(out[k][1] - out[(k + 1) % m][1]) > tol).collect();
    Some((keep.iter().map(|&k| out[k]).collect(), keep.iter().map(|&k| out_arcs[k]).collect()))
}

/// The volume the bores' mouth chamfers and floor tapers take from the part.
fn cones_volume(bores: &[holes::Bore], chamfers: &[[f64; 2]], tapers: &[f64]) -> f64 {
    let chamfered: f64 = bores.iter().zip(chamfers).flat_map(|(b, c)| c.map(|c| crate::recognize::chamfer_volume(b.r, c))).sum();
    chamfered + bores.iter().zip(tapers).map(|(b, &c)| crate::recognize::taper_volume(b.r, c)).sum::<f64>()
}

/// The facets of the chamfers on bore mouths in the faces along `axis` that face along it, in its
/// profile coordinates: each fills the ring between its face's wider opening and the bore's
/// circle, so the silhouette shows the bore's circle there.
fn chamfer_front(axis: Axis, cones: &[(Axis, ([Vec3; 3], Vec3))]) -> impl Iterator<Item = [P2; 3]> + '_ {
    cones.iter().filter(move |(a, (_, n))| *a == axis && axis.rotate(*n)[2] > PARALLEL).map(move |(_, (t, _))| {
        t.map(|p| {
            let q = axis.rotate(p);
            [q[0], q[1]]
        })
    })
}

/// Whether the facet is a needle: its corners within half the tolerance of its longest side. Its
/// normal is set by where rounding moved the corners, so it says nothing about the surface.
fn needle(t: &[Vec3; 3], tol: f64) -> bool {
    let longest = (0..3).map(|i| length(sub(t[(i + 1) % 3], t[i]))).fold(0.0, f64::max);
    length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) <= longest * tol / 2.0
}

/// The unit normal `n` of the facet `t`, its component along an axis dropped where the facet's
/// corners lie within `tol` of a plane along that axis: an exporter writing a curved wall's
/// narrow facets in single precision tilts them a few ten-thousandths to the axis they run along
/// (Prusa's printed parts do), and the facet is then that axis's wall all the same.
fn along_axes(t: &[Vec3; 3], mut n: Vec3, tol: f64) -> Vec3 {
    // A facet whose corners lie within the tolerance of one plane across an axis (their spread
    // along it at most `tol`, half of it either side) is a face across that axis, however its
    // own normal tilts: a near-flat sliver's normal swings with a micrometre of noise.
    for k in 0..3 {
        let (lo, hi) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        if n[k].abs() > 0.5 && hi - lo <= tol {
            let mut e = [0.0; 3];
            e[k] = n[k].signum();
            return e;
        }
    }
    // A facet whose normal lies within half a degree of an axis faces along it, however large
    // it is (roadmap 11.5: export noise and the slight draft of a turned or moulded wall, which
    // the extent rule below leaves tilted on a large facet).
    for k in 0..3 {
        if n[k].abs() >= NEAR_AXIS_COS {
            let mut e = [0.0; 3];
            e[k] = n[k].signum();
            return e;
        }
    }
    let extent = (0..3).map(|i| length(sub(t[(i + 1) % 3], t[i]))).fold(0.0, f64::max);
    let mut changed = false;
    for c in &mut n {
        if c.abs() > PARALLEL && c.abs() * extent <= tol / 2.0 {
            *c = 0.0;
            changed = true;
        }
    }
    if changed {
        let len = length(n);
        if len > 0.0 {
            n = n.map(|c| c / len);
        }
    }
    n
}

/// Keeps each of the axis's own bore mouths as an opening in `openings` when a transverse bore's
/// silhouette rectangle covers it (crossing bores, roadmap 3.12).
fn keep_covered_mouths(axis: Axis, bores: &[holes::Bore], size: [f64; 3], tol: f64, openings: &mut Vec<Vec<P2>>) {
    let a = axis.index();
    let [u, _] = axis.profile_axes();
    // Only a through bore's mouth opens on both end faces; a blind one is a cut instead.
    for b in bores.iter().filter(|b| b.axis == axis && b.lo <= tol && b.hi >= size[a] - tol) {
        // Does a transverse bore's rectangle (its span along its own axis by its diameter
        // across) intersect the mouth's disk — not only contain its centre, as offset crossing
        // bores clip the mouth's edge? Compare in world coordinates: a Y profile's second
        // coordinate is -Z.
        let covered = bores.iter().filter(|t| t.axis != axis).any(|t| {
            let ta = t.axis.index();
            let k = usize::from(u != ta); // profile coordinate k runs along t's axis
            let c = 3 - a - ta;
            let along = axis.profile_world([0.0; 3], k, b.centre[k]);
            let across = axis.profile_world([0.0; 3], 1 - k, b.centre[1 - k]);
            let tc = t.axis.world([0.0; 3], t.centre[0], t.centre[1], 0.0);
            along + b.r >= t.lo - tol && along - b.r <= t.hi + tol && (across - tc[c]).abs() <= b.r + t.r + tol
        });
        if covered && !openings.iter().any(|o| b.matches(o, 2.0 * tol)) {
            // The rectangle may have clipped only part of the mouth: drop the surviving crescent
            // openings (their corners all lie in the mouth's disk) before adding the full ring,
            // or the overlapping cutouts would subtract them twice.
            openings.retain(|o| !o.iter().all(|p| (p[0] - b.centre[0]).hypot(p[1] - b.centre[1]) <= b.r + tol));
            let mut ring = b.mouth.clone();
            ring.reverse(); // an opening winds the other way than the outline
            openings.push(ring);
        }
    }
}

/// The spec with each bore's round opening or round cut made a hole: a true circle, through the
/// part or from the face it opens on.
fn with_holes(
    mut spec: CombinedSpec,
    bores: &[holes::Bore],
    chamfers: &[[f64; 2]],
    tapers: &[f64],
    tol: f64,
) -> Result<CombinedSpec, Reason> {
    let size = spec.size;
    for ((bore, chamfer), &taper) in bores.iter().zip(chamfers).zip(tapers) {
        let (chamfer, taper) = (chamfer.map(snap_mm), snap_mm(taper));
        let a = bore.axis.index();
        // A chamfer whose mouth opens on a face inside the box: the bore ends there.
        let mouth = [
            (chamfer[0] > 0.0 && bore.lo > tol).then(|| snap_mm(bore.lo)),
            (chamfer[1] > 0.0 && bore.hi < size[a] - tol).then(|| snap_mm(bore.hi)),
        ];
        let (centre, d) = (bore.centre.map(snap_mm), snap_mm(2.0 * bore.r));
        // A run of a through hole broken by pockets and slots along it is the one hole.
        if spec.holes.iter().any(|h| {
            h.axis == bore.axis
                && h.through(size)
                && (h.d - d).abs() <= tol
                && (h.centre[0] - centre[0]).hypot(h.centre[1] - centre[1]) <= 2.0 * tol
                && chamfer.iter().all(|&c| c <= 0.0)
                && taper <= 0.0
        }) {
            continue;
        }
        let opening = spec.extrusions.iter_mut().filter(|e| e.axis == bore.axis).find_map(|e| {
            let k = e.cutouts.iter().position(|c| bore.matches(c, 2.0 * tol))?;
            Some(e.cutouts.remove(k))
        });
        let hole = if opening.is_some() {
            CombinedHole { axis: bore.axis, centre, d, from: 0.0, to: size[a], chamfer, taper, mouth }
        } else {
            let k = spec
                .cuts
                .iter()
                .position(|c| c.axis == bore.axis && bore.matches(&c.outline, 2.0 * tol) && (c.from <= tol || c.to >= size[a] - tol));
            match k {
                Some(k) => {
                    let cut = spec.cuts.remove(k);
                    CombinedHole { axis: bore.axis, centre, d, from: cut.from, to: cut.to, chamfer, taper, mouth }
                }
                // One inside a cut along its axis, within its span, is that cut's wall read as a
                // circle (a spline's teeth round their tips): the cut holds it. Not one in an
                // island the cut leaves standing, or whose disc reaches into one: there the
                // material is still there to drill.
                None if spec.cuts.iter().any(|c| {
                    c.axis == bore.axis
                        && bore.lo >= c.from - tol
                        && bore.hi <= c.to + tol
                        && inside_ring(&c.outline, bore.centre)
                        && !c.islands.iter().any(|i| {
                            inside_ring(i, bore.centre) || i.iter().any(|p| (p[0] - bore.centre[0]).hypot(p[1] - bore.centre[1]) < d / 2.0)
                        })
                }) =>
                {
                    continue;
                }
                // A bore that no outline or cut carries: from a face of the box into an opening
                // (a screw hole through a frame's bar into its window), or through an inner wall
                // from one opening into another. Its ends have no floor (a floor would be a
                // cut's end, matched above): it is drilled as far as its wall runs, and the
                // volume gates below check the result. One with a countersink or a taper is left
                // to the cuts it matches.
                None if chamfer.iter().all(|&c| c <= 0.0) && taper <= 0.0 => {
                    CombinedHole { axis: bore.axis, centre, d, from: snap_mm(bore.lo), to: snap_mm(bore.hi), chamfer, taper, mouth }
                }
                None => return Err(Reason::new("reason.combined.hole")),
            }
        };
        spec.holes.push(hole);
    }
    // An outline kept only for a hole through it is the box's side again.
    spec.extrusions.retain(|e| {
        let [u, v] = e.axis.profile_axes();
        let box_side = size[u] * size[v];
        !(e.cutouts.is_empty() && e.outline.len() == 4 && (area2(&e.outline) / 2.0 - box_side).abs() <= tol * (size[u] + size[v]))
    });
    if spec.extrusions.is_empty() {
        let [x, y, _] = size;
        spec.extrusions.push(Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]],
            cutouts: Vec::new(),
            arcs: Vec::new(),
            cutout_arcs: Vec::new(),
        });
    }
    spec.holes.sort_by(|p, q| {
        p.axis.index().cmp(&q.axis.index()).then(p.centre[0].total_cmp(&q.centre[0])).then(p.centre[1].total_cmp(&q.centre[1]))
    });
    Ok(spec)
}

/// Whether `p` lies inside the ring (even-odd).
pub(crate) fn inside_ring(ring: &[P2], p: P2) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

/// Whether the facet `t` (normal `n`) lies on the boundary: each of its corners, the middles of
/// its sides and its centre on the bounding box, on a cut's end or wall, or on a side of an
/// outline, each facing the way the facet does. (One flat face of the part may be several of
/// those, and an exporter's facet may span them.)
fn on_boundary(spec: &CombinedSpec, t: &[Vec3; 3], n: Vec3, tol: f64) -> bool {
    let mid = |a: Vec3, b: Vec3| [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
    let centre = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
    let points = [t[0], t[1], t[2], mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0]), centre];
    // A facet of a curved removal volume lies on its fitted surface: its chords stray inside by
    // their sagitta, at most h²/(8r) for the facet's longest edge h, not by the tolerance.
    let h = [0, 1, 2].map(|k| length(sub(t[k], t[(k + 1) % 3]))).into_iter().fold(0.0, f64::max);
    let on_curved = spec.curved_cuts.iter().any(|c| match &c.surface {
        crate::kinematic::KinematicSurface::Spherical { centre, radius, .. } => {
            points.iter().all(|p| (length(sub(*p, *centre)) - radius).abs() <= tol + h * h / (8.0 * radius))
        }
        _ => false,
    });
    on_curved || points.iter().all(|p| point_on_boundary(spec, *p, n, tol))
}

/// Whether the point `p` of a facet facing `n` lies on the boundary (see [`on_boundary`]).
fn point_on_boundary(spec: &CombinedSpec, p: Vec3, n: Vec3, tol: f64) -> bool {
    let on_box =
        (0..3).any(|i| (n[i] <= -1.0 + PARALLEL && p[i].abs() <= tol) || (n[i] >= 1.0 - PARALLEL && (p[i] - spec.size[i]).abs() <= tol));
    on_box
        || spec.cuts.iter().any(|c| cuts::on_cut(c, &[p], n, tol))
        || spec.extrusions.iter().any(|e| {
            let m = e.axis.rotate(n);
            if m[2].abs() > PARALLEL {
                return false;
            }
            let q = e.axis.rotate(p);
            // Each side with the material on its left: the outline's and the openings' (wound the
            // other way).
            e.rings().iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).any(|(a, b)| {
                let d = [b[0] - a[0], b[1] - a[1]];
                let len = d[0].hypot(d[1]);
                let outward = [d[1] / len, -d[0] / len];
                dot([outward[0], outward[1], 0.0], m) >= SIDE_COS && segment_distance([q[0], q[1]], a, b) <= tol
            })
        })
}
