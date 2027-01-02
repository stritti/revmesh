//! Feature recognition: finding the parametric part a mesh was made from.
//!
//! revmesh follows mesh2cad's approach and parameter names, one family of parts at a time.
//! Recognised so far: prisms along a principal axis — an outline of straight sides, optionally
//! with one radius on every corner parallel to the axis, with round holes — and boxes with all
//! twelve edges rounded with one radius (`edge_fillet_r`); see [`crate::plate`].
//! A rectangular outline extruded along Z becomes a [`PlateSpec`], driven by its sizes; any
//! other outline, and any outline extruded along X or Y, a [`ProfileSpec`]. Slots, counterbores
//! and pockets follow; whatever is not recognised stays a mesh.
//!
//! Like mesh2cad, which tries a prism along X, Y and Z, [`recognize`] tries each axis: the mesh
//! is rotated so the axis becomes Z (see [`Axis`]), the Z pipeline runs unchanged, and the result
//! is rotated back. Z is tried first, so an axis-aligned box keeps the `base_*` plate mesh2cad's
//! box vocabulary writes for it. A part lying askew in the file is laid straight first (roadmap
//! 6.1, `turned`), recognised there by the same recognisers as [`Recognition::Turned`], and turned
//! back by the design's last feature.
//!
//! When no prism fits, a part may still be the intersection of outlines extruded along two or
//! three axes (a [`CombinedSpec`], see `crate::combined`), as mesh2cad's boolean of extrusions
//! falls back to.

mod axis;
mod closure;
mod combined;
mod lathe;
mod lathe_holes;
mod order;
mod spec;
mod stack;
#[cfg(test)]
pub(crate) mod tests;
mod to_design;
mod turned;

pub use axis::Axis;
#[cfg(test)]
pub(crate) use combined::simple_ring_for_test as combined_simple_ring_for_test;
pub use combined::{CombinedHole, CombinedSpec, CurvedCut, Cut, CutEdge, Extrusion, StepEdge, TopEdge};
pub(crate) use combined::{CutStyle, chamfer_volume, taper_volume};
pub use lathe::LatheSpec;
pub use lathe_holes::LatheHole;
pub use order::{Place, Reader};
pub(crate) use spec::boss_bored_by;
pub use spec::{
    ArcSide, Blind, BossChamfer, BossSpec, CutoutSpec, EllipseSpec, HoleHead, HoleSpec, OutlinePocketSpec, PadSpec, PlateSpec, PocketSpec,
    ProfileSpec, SideBossSpec, SlotSpec, SplineSide, TopEdgeFillet, Wall,
};
pub use stack::{Band, Chamfer, HoleGeom, SideCut, SideShape, StackSpec};
pub(crate) use to_design::search_design;
pub use turned::Turn;

use std::borrow::Cow;
use std::collections::HashMap;

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::plate::{WELD_GRID_TOL, tolerance};
use crate::reason::Reason;
use crate::stack::layers::{Kept, Layered, Reads, recognize_layers};

/// The per-face surface deviation report for a recognised part (roadmap 5.4): a plate's or a
/// profile's walls measured in the Z frame (another axis's profile is rotated into it), a
/// combined part's per extrusion ("extrude z side 1", "extrude z cut 1 side 2", "extrude z hole
/// 1"), a stack's per band ("band 2 side 1"). Empty for an unrecognised mesh.
pub(crate) fn deviations(mesh: &Mesh, found: &Recognition) -> Vec<(String, f64)> {
    match found {
        Recognition::Plate { plate, .. } => plate_deviations(mesh, plate),
        Recognition::Profile { axis, .. } => crate::plate::face_deviations(&axis.rotate_mesh(mesh)),
        Recognition::Combined { spec, .. } => combined_deviations(mesh, spec),
        Recognition::Stack { spec, axis, .. } => stack_deviations(mesh, spec, *axis),
        Recognition::Turned { inner, turn } => deviations(&turn.undo_mesh(mesh), inner),
        // The rounds' surfaces are no walls of the sharp core; its deviations are not the mesh's.
        Recognition::Blended { .. } | Recognition::Lathe { .. } | Recognition::Unrecognized { .. } => Vec::new(),
    }
}

/// A plate's wall deviations, stripping side bosses first (roadmap 3.10): a side boss's
/// surface is no wall of the plate, and the top bosses' surfaces keep the report from running.
fn plate_deviations(mesh: &Mesh, plate: &PlateSpec) -> Vec<(String, f64)> {
    if let Some((stripped, _)) = (!plate.side_bosses.is_empty()).then(|| crate::plate::strip_side_bosses(mesh)).flatten() {
        crate::plate::face_deviations_spec(&stripped, Some(plate))
    } else {
        crate::plate::face_deviations_spec(mesh, Some(plate))
    }
}

/// A combined part's per-extrusion wall deviations. The frame is the bounding box's corner at
/// the origin, rotated per axis (along Y the profile's second coordinate is −Z). An axis with
/// no outline of its own (one that only a cut or a hole runs along) gets the box's side as the
/// outline, so the cut's and hole's walls are found.
fn combined_deviations(mesh: &Mesh, spec: &CombinedSpec) -> Vec<(String, f64)> {
    let bounds = mesh.bounds().expect("recognised meshes are not empty");
    let in_frame = |axis: Axis| Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| axis.rotate(crate::mesh::sub(p, bounds.min)))).collect());
    let box_side = |axis: Axis| {
        let [u, v] = axis.profile_axes();
        let lo = if axis.profile_sign(1) < 0.0 { -spec.size[v] } else { 0.0 };
        vec![[0.0, lo], [spec.size[u], lo], [spec.size[u], lo + spec.size[v]], [0.0, lo + spec.size[v]]]
    };
    let mut axes: Vec<Axis> = spec.extrusions.iter().map(|e| e.axis).collect();
    for extra in spec.cuts.iter().map(|c| c.axis).chain(spec.holes.iter().map(|h| h.axis)) {
        if !axes.contains(&extra) {
            axes.push(extra);
        }
    }
    let mut out = Vec::new();
    for axis in axes {
        out.extend(combined_axis_deviations(spec, axis, &in_frame, &box_side));
    }
    out
}

/// One axis's wall deviations within a combined part: the extrusion's outline, its cutouts,
/// cuts and holes, all numbered design-wide so the report matches the design's parameters.
fn combined_axis_deviations(
    spec: &CombinedSpec,
    axis: Axis,
    in_frame: &impl Fn(Axis) -> Mesh,
    box_side: &impl Fn(Axis) -> Vec<[f64; 2]>,
) -> Vec<(String, f64)> {
    let extrusion = spec.extrusions.iter().find(|e| e.axis == axis);
    let outline: Vec<[f64; 2]> = extrusion.map_or_else(|| box_side(axis), |e| e.outline.clone());
    // The design numbers `cutout_<n>_*` across all extrusions in spec order.
    let cutout_base: usize = spec.extrusions.iter().take_while(|e| e.axis != axis).map(|e| e.cutouts.len()).sum();
    let cutouts: Vec<CutoutSpec> = extrusion.map_or_else(Vec::new, |e| {
        e.cutouts
            .iter()
            .map(|c| CutoutSpec { corners: c.clone(), arcs: Vec::new(), splines: Vec::new(), fillet_rs: Vec::new(), ellipse: None })
            .collect()
    });
    // The cut's design-wide number travels with it, so the report's `cut <n>` matches
    // the design's `cut_<n>_*` parameters across axes.
    let cuts: Vec<(usize, Vec<[f64; 2]>)> =
        spec.cuts.iter().enumerate().filter(|(_, c)| c.axis == axis).map(|(i, c)| (i, c.outline.clone())).collect();
    let circles: Vec<(usize, [f64; 2], f64)> =
        spec.holes.iter().enumerate().filter(|(_, h)| h.axis == axis).map(|(i, h)| (i, h.centre, h.d / 2.0)).collect();
    let prefix = format!("extrude {}", axis.letter().to_ascii_lowercase());
    crate::plate::walls_deviations(
        &in_frame(axis),
        &outline,
        &[],
        &cutouts,
        &cuts,
        &circles,
        cutout_base,
        (0.0, spec.size[axis.index()]),
        &prefix,
    )
}

/// A stack's per-band wall deviations. The frame is the mesh rotated into the axis's frame,
/// rebased to that frame's lowest corner (as `recognize_stack` does).
fn stack_deviations(mesh: &Mesh, spec: &StackSpec, axis: Axis) -> Vec<(String, f64)> {
    let rotated = axis.rotate_mesh(mesh);
    let min = rotated.bounds().expect("recognised meshes are not empty").min;
    let in_frame = Mesh::new(rotated.triangles.iter().map(|t| t.map(|p| crate::mesh::sub(p, min))).collect());
    let mut out = Vec::new();
    for (k, band) in spec.bands.iter().enumerate() {
        out.extend(band_deviations(&in_frame, spec, band, k));
    }
    out
}

/// One band's wall and chamfer deviations, labelled `band <k> …` and `band <k> chamfer <i>`.
fn band_deviations(in_frame: &Mesh, spec: &StackSpec, band: &stack::Band, k: usize) -> Vec<(String, f64)> {
    let arcs = |j: usize| band.arcs.get(j).cloned().unwrap_or_default();
    let cutouts: Vec<CutoutSpec> = band
        .cutouts
        .iter()
        .enumerate()
        .map(|(j, c)| CutoutSpec {
            corners: c.clone(),
            arcs: arcs(1 + band.islands.len() + j),
            splines: Vec::new(),
            fillet_rs: Vec::new(),
            ellipse: None,
        })
        .collect();
    // The design numbers `cutout_<n>_*` across all bands, from the lowest up.
    let cutout_base: usize = spec.bands.iter().take(k).map(|b| b.cutouts.len()).sum();
    // The band's round holes (roadmap 8.4), labelled with their design-wide `hole_<n>` number,
    // so a hole's bore walls are measured against its circle.
    let circles: Vec<(usize, [f64; 2], f64)> = band
        .holes
        .iter()
        .filter_map(|g| {
            let key = (crate::mesh::snap_mm(g.centre[0]), crate::mesh::snap_mm(g.centre[1]), crate::mesh::snap_mm(2.0 * g.r));
            spec.holes.iter().position(|h| (h.x, h.y, h.d) == key).map(|i| (i, g.centre, g.r))
        })
        .collect();
    let prefix = format!("band {}", k + 1);
    let mut out = crate::plate::walls_deviations(
        in_frame,
        &band.outline,
        &arcs(0),
        &cutouts,
        &[],
        &circles,
        cutout_base,
        (band.from, band.to),
        &prefix,
    );
    // The further outlines of a comb's band, labelled `band <k> outline <n> …` from the second on.
    for (i, island) in band.islands.iter().enumerate() {
        let prefix = format!("{prefix} outline {}", i + 2);
        out.extend(crate::plate::walls_deviations(in_frame, island, &arcs(1 + i), &[], &[], &[], 0, (band.from, band.to), &prefix));
    }
    // Roadmap 3.12: the top band's chamfer faces are measured against their planes,
    // labelled `band <k> chamfer <i>`.
    out.extend(chamfer_deviations(in_frame, band, &prefix));
    out
}

/// The per-face surface deviation of a stack band's chamfer faces (roadmap 3.12), measured
/// against their chamfer planes in the axis's frame and labelled `band <k> chamfer <i>`.
#[allow(clippy::many_single_char_names)] // the facet t, its normal n, the side index i, the deviation d
fn chamfer_deviations(mesh: &Mesh, band: &stack::Band, prefix: &str) -> Vec<(String, f64)> {
    let Some(c) = band.chamfer else { return Vec::new() };
    let m = band.outline.len();
    let tol = crate::plate::tolerance(mesh.bounds().map_or(0.0, |b| b.size().into_iter().fold(0.0, f64::max)));
    let mut worst: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for t in &mesh.triangles {
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        let len = crate::mesh::length(n);
        let nz = if len > 0.0 { (n[2] / len).abs() } else { 1.0 };
        if nz <= 1e-4 || nz >= 1.0 - 1e-4 {
            continue; // a wall or a cap, measured by walls_deviations
        }
        let (i, d) = (0..m)
            .map(|i| {
                let (a, b) = (band.outline[i], band.outline[(i + 1) % m]);
                let (q0, nch) = crate::stack::chamfer_plane(a, b, band.to, c);
                let dev = t.iter().map(|p| crate::mesh::dot(crate::mesh::sub(*p, q0), nch).abs()).fold(0.0, f64::max);
                (i, dev)
            })
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .unwrap_or((0, f64::INFINITY));
        if d <= tol {
            worst.entry(format!("{prefix} chamfer {}", i + 1)).and_modify(|w| *w = w.max(d)).or_insert(d);
        }
    }
    worst.into_iter().collect()
}

/// What recognition found.
#[derive(Debug, Clone, PartialEq)]
pub enum Recognition {
    /// A rectangular plate extruded along Z, possibly with holes and rounded corners. (A
    /// rectangle extruded along X or Y is a [`Recognition::Profile`], as mesh2cad writes it.)
    Plate {
        /// The plate, its corner at the origin.
        plate: PlateSpec,
        /// Where the plate's corner was in the file; the design puts it at the origin.
        offset: Vec3,
    },
    /// An outline of straight sides extruded along `axis`, possibly with holes and rounded
    /// corners.
    Profile {
        /// The profile, its bounding box's corner at the origin, in the axis's profile
        /// coordinates (the sketch coordinates on the axis's plane).
        profile: ProfileSpec,
        /// Where that corner was in the file; the design puts it at the origin.
        offset: Vec3,
        /// The axis the outline is extruded along.
        axis: Axis,
    },
    /// The intersection of outlines extruded along two or three axes.
    Combined {
        /// The part, its bounding box's corner at the origin.
        spec: CombinedSpec,
        /// Where that corner was in the file; the design puts it at the origin.
        offset: Vec3,
    },
    /// Outlines stacked along `axis`, each extruded over its own span, joined.
    Stack {
        /// The stack, in its axis's frame, its bounding box's corner at the origin there.
        spec: StackSpec,
        /// Where that corner is in the file (the design puts it at the origin).
        offset: Vec3,
        /// The axis the outlines are stacked along.
        axis: Axis,
    },
    /// A part lying askew in the file (roadmap 6.1, 9.2): read in the frame its own faces are
    /// square to, by any of the recognisers, and turned back by the design's last feature.
    Turned {
        /// The part laid straight.
        inner: Box<Recognition>,
        /// The turn from there to where it lies in the file.
        turn: Turn,
    },
    /// A part whose constant-radius blends were taken out (roadmap 11.4, RM-034): `inner` is what
    /// the recognisers found in the sharp core ([`crate::sharp_core`]), `rounds` the edge rounds
    /// the design fillets again after it, and `volume` the part's volume with them (the core's
    /// recognised volume less what the fillets take away, plus what they fill in).
    Blended {
        /// The sharp core's recognition (a plate, profile, combined part or stack).
        inner: Box<Recognition>,
        /// The edge rounds to fillet, in file coordinates.
        rounds: Vec<crate::sharp_core::EdgeRound>,
        /// The rounds and chamfers round holes and bosses to fillet or chamfer again
        /// ([`crate::ring_core`]), in file coordinates.
        rings: Vec<crate::ring_core::RingBlend>,
        /// The rounds and chamfers along other rims (a rounded outline, a pocket's mouth or
        /// floor, [`crate::rim_core`]), in file coordinates.
        rims: Vec<crate::rim_core::RimBlend>,
        /// The rounds that show only once the rims are sharp: a rounded outline's upright
        /// corners, whose ends the rims' blends ran round.
        corners: Vec<crate::sharp_core::EdgeRound>,
        /// The equal chamfers that meet in the sharp core's corners ([`crate::bevel_core`]), in file
        /// coordinates.
        bevels: Option<crate::bevel_core::Bevels>,
        /// The part's volume with the rounds.
        volume: f64,
    },
    /// A whole part turned about a world axis (roadmap 11.5): its meridian profile, revolved.
    Lathe {
        /// The profile and the axis.
        spec: LatheSpec,
        /// The point on the axis level with the part's low end, where the design puts it.
        offset: Vec3,
    },
    /// Nothing the recognisers know; the mesh is kept as it is.
    Unrecognized {
        /// Why, in the user's words.
        reason: Reason,
    },
}

/// What the plate pipeline finds in a frame whose extrusion axis is Z: a plate or a profile.
/// Narrower than [`Recognition`] on purpose, so its callers need no arms for kinds it cannot
/// return. The caller turns it into a [`Recognition`] once the frame's axis is known.
#[derive(Debug, Clone, PartialEq)]
pub enum Prism {
    /// A rectangular plate, as [`Recognition::Plate`].
    Plate {
        /// The plate, its corner at the origin.
        plate: PlateSpec,
        /// Where the plate's corner was in the frame.
        offset: Vec3,
    },
    /// An outline extruded along the frame's Z, as [`Recognition::Profile`].
    Profile {
        /// The profile, its bounding box's corner at the origin.
        profile: ProfileSpec,
        /// Where that corner was in the frame.
        offset: Vec3,
    },
}

impl Prism {
    /// Where the prism's corner was in its frame.
    #[must_use]
    pub fn offset(&self) -> Vec3 {
        match self {
            Self::Plate { offset, .. } | Self::Profile { offset, .. } => *offset,
        }
    }

    /// The prism's volume.
    #[must_use]
    pub fn volume(&self) -> f64 {
        match self {
            Self::Plate { plate, .. } => plate.volume(),
            Self::Profile { profile, .. } => profile.volume(),
        }
    }
}

/// A rotated X or Y attempt holds a second copy of the mesh plus the face and wall indexes on
/// top of it while the original is still alive: measured at up to ~400 bytes per triangle peak
/// on a densely banded mesh (a closed cylinder with 128 circumferential segments and 1,300
/// axial bands — 333,056 triangles — peaked at 133 MiB). A user-initiated import runs with the
/// host's effective 4 GiB memory regardless of the declared `memory_mib` (see
/// `research/plugin-limits-relaxation.md`), so 1.5 M triangles peak at ≈ 600 MiB — well inside
/// that budget. Above this many triangles only Z is tried (it needs no copy), so a too-large
/// part along X or Y is imported as a mesh body instead.
pub(crate) const MAX_ROTATED_TRIANGLES: usize = 1_500_000;

/// A supporting line of one or more non-standard edges: a point on it, its canonical unit
/// direction, and the bad segments along it (merged where they overlap or touch). Coverage is
/// checked only inside the segments, so a gap between two of them — a stretch of the line with
/// no edge at all — is fine.
struct Line {
    pa: Vec3,
    u: Vec3,
    segments: Vec<(f64, f64)>,
    grid: f64,
}

/// Sweeps one line: every position inside a bad segment must be covered by exactly one facet in
/// each direction (a T-junction's sub-edges cover it; a fin's double coverage or an open edge's
/// none do not balance). `bucketed` holds every directed edge by its line key.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // points a, b, p, q, as in the geometry
fn sweep_line(line: &Line, bucketed: &[([i64; 6], u32)], directed: &[(u32, u32)], coords: &[Vec3], grid: f64) -> Result<(), Reason> {
    let k = line_key_of(line);
    let (outer_lo, outer_hi) =
        line.segments.iter().copied().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
    // Gather the directed edges on this line: the buckets within one step of the key.
    let mut events: Vec<(f64, i8, i8)> = Vec::new();
    for du in [-1i64, 0, 1] {
        for dv in [-1, 0, 1] {
            for dw in [-1, 0, 1] {
                for dc in [-1i64, 0, 1] {
                    for dd in [-1, 0, 1] {
                        for de in [-1, 0, 1] {
                            let nk = [k[0] + du, k[1] + dv, k[2] + dw, k[3] + dc, k[4] + dd, k[5] + de];
                            let range = bucketed.partition_point(|(bk, _)| *bk < nk)..bucketed.partition_point(|(bk, _)| *bk <= nk);
                            for &(_, ei) in &bucketed[range] {
                                let (a, b) = directed[ei as usize];
                                let (p, q) = (coords[a as usize], coords[b as usize]);
                                let off = |p: Vec3| length(cross(sub(p, line.pa), line.u));
                                if off(p) > grid || off(q) > grid {
                                    continue;
                                }
                                let (s, e) = (dot(sub(p, line.pa), line.u), dot(sub(q, line.pa), line.u));
                                let (lo, hi) = if s <= e { (s, e) } else { (e, s) };
                                if hi < outer_lo - grid || lo > outer_hi + grid {
                                    continue;
                                }
                                if dot(sub(q, p), line.u) > 0.0 {
                                    events.push((lo, 1, 0));
                                    events.push((hi, -1, 0));
                                } else {
                                    events.push((lo, 0, 1));
                                    events.push((hi, 0, -1));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Each bad segment on its own: every stretch inside it must be covered exactly once each
    // way. A gap between two segments has no edge at all, so it is not checked. Both `events`
    // and `segments` are sorted, so one two-pointer sweep over the events covers all segments:
    // the event index only moves forward, O(events + segments) in all.
    let (mut cf, mut cb) = (0i32, 0i32);
    let mut ei = 0usize;
    for &(s_lo, s_hi) in &line.segments {
        // Events before the segment: their stretches lie in earlier segments or gaps, already
        // checked or not to be checked — only their counts carry over.
        while ei < events.len() && events[ei].0 < s_lo {
            cf += i32::from(events[ei].1);
            cb += i32::from(events[ei].2);
            ei += 1;
        }
        let mut prev = s_lo;
        while ei < events.len() && events[ei].0 <= s_hi {
            let pos = events[ei].0;
            if pos > prev && (cf != 1 || cb != 1) {
                return Err(Reason::new("reason.mesh.not_manifold"));
            }
            cf += i32::from(events[ei].1);
            cb += i32::from(events[ei].2);
            prev = pos;
            ei += 1;
        }
        if prev < s_hi && (cf != 1 || cb != 1) {
            return Err(Reason::new("reason.mesh.not_manifold"));
        }
    }
    Ok(())
}

/// The line key of `line` (see [`line_key`]).
fn line_key_of(line: &Line) -> [i64; 6] {
    line_key(line.pa, [line.pa[0] + line.u[0], line.pa[1] + line.u[1], line.pa[2] + line.u[2]], 4.0 * line.grid)
}

/// The canonical unit direction of the edge `pa`→`pb`: normalised, and sign-fixed on its
/// largest-magnitude component, so float noise on the other components (an edge meant to be
/// axis-aligned, perturbed by 1e-8) cannot flip the sign and with it the line key. When two
/// components are nearly equal in magnitude, the ±1 bucket search still finds both signs.
fn unit_dir(pa: Vec3, pb: Vec3) -> Vec3 {
    let ab = sub(pb, pa);
    let len = length(ab);
    let mut u = [ab[0] / len, ab[1] / len, ab[2] / len];
    let i = (0..3).max_by(|&a, &b| u[a].abs().total_cmp(&u[b].abs())).unwrap_or(0);
    if u[i] < 0.0 {
        for c in &mut u {
            *c = -*c;
        }
    }
    u
}

/// A line's key: canonical unit direction (largest-magnitude component positive) and the offset
/// cross(p, u), quantised — collinear edges within the weld grid `grid` land in the same or a
/// neighbouring bucket.
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
fn line_key(pa: Vec3, pb: Vec3, grid: f64) -> [i64; 6] {
    let u = unit_dir(pa, pb);
    let c = cross(pa, u);
    [
        (u[0] * 20.0).round() as i64,
        (u[1] * 20.0).round() as i64,
        (u[2] * 20.0).round() as i64,
        (c[0] / grid).round() as i64,
        (c[1] / grid).round() as i64,
        (c[2] / grid).round() as i64,
    ]
}

/// Topology gate (roadmap 6.6, `ComplexGen`'s closed face loops): every edge of the mesh must be
/// covered by exactly one facet in each direction, so the recognised faces close into loops.
/// Corners are welded on a grid well below the tolerance, as `boundary_loops` does in 2D. An
/// exporter's T-junction (a corner lying on another facet's edge) still counts: the segment is
/// then covered by the sub-edges. Edges that are not the usual one-each-way pair are grouped by
/// their supporting line, and each line is swept once, so the gate costs O(edges log edges), not
/// quadratic on T-junction meshes. Sort-based throughout: no per-triangle index beyond a few
/// vectors, freed before recognition builds its own.
#[allow(clippy::many_single_char_names)] // points a, b, p, the cell indices c, as in the geometry
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss, clippy::cast_lossless)] // the packed keys are bounded: < 2^21 per axis, < 2^31 point ids
fn closed_loops(mesh: &Mesh, tol: f64) -> Result<(), Reason> {
    let Some(bounds) = mesh.bounds() else { return Ok(()) };
    let grid = tol / WELD_GRID_TOL;
    // Each axis' cell index fits in 21 bits: the part is at most 1e5 tolerances wide and the
    // weld grid is 16 tolerances fine, so at most ~1.6e6 cells per axis.
    let key = |p: Vec3| -> u64 {
        let c = |k: usize| (((p[k] - bounds.min[k]) / grid).round() as i64) as u64 & 0x1F_FFFF;
        c(0) << 42 | c(1) << 21 | c(2)
    };
    let mut points: Vec<u64> = mesh.triangles.iter().flatten().map(|p| key(*p)).collect();
    points.sort_unstable();
    points.dedup();
    let id = |p: Vec3| points.partition_point(|&x| x < key(p)) as u32;
    let mut directed: Vec<(u32, u32)> = Vec::with_capacity(mesh.triangles.len() * 3);
    for t in &mesh.triangles {
        let ids = t.map(id);
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[2] == ids[0] {
            continue; // a degenerate facet welds its corners together; it carries no edge
        }
        directed.extend([(ids[0], ids[1]), (ids[1], ids[2]), (ids[2], ids[0])]);
    }
    // Per unordered edge: how many facets run each way (bit 0: lo->hi, bit 1: hi->lo).
    let mut by_edge: Vec<u64> = directed
        .iter()
        .map(|&(a, b)| if a < b { (u64::from(a) << 33) | (u64::from(b) << 1) } else { (u64::from(b) << 33) | (u64::from(a) << 1) | 1 })
        .collect();
    by_edge.sort_unstable();
    let mut bad: Vec<(u32, u32)> = Vec::new();
    let mut i = 0;
    while i < by_edge.len() {
        let edge = by_edge[i] & !1;
        let (mut f, mut r) = (0u64, 0u64);
        while i < by_edge.len() && by_edge[i] & !1 == edge {
            if by_edge[i] & 1 == 0 {
                f += 1;
            } else {
                r += 1;
            }
            i += 1;
        }
        if f != 1 || r != 1 {
            bad.push(((edge >> 33) as u32, (edge >> 1 & 0x7FFF_FFFF) as u32));
        }
    }
    if bad.is_empty() {
        return Ok(());
    }
    // Welded points' coordinates.
    let mut v: Vec<(u64, Vec3)> = mesh.triangles.iter().flatten().map(|&p| (key(p), p)).collect();
    v.sort_unstable_by_key(|(k, _)| *k);
    v.dedup_by_key(|(k, _)| *k);
    let coords: Vec<Vec3> = v.into_iter().map(|(_, p)| p).collect();
    // A line's key: canonical unit direction (see [`unit_dir`]) and the offset cross(p, u),
    // quantised to the weld grid. Collinear edges within the grid land in the same or a
    // neighbouring bucket.
    // Bucket every directed edge by its line key, once.
    let mut bucketed: Vec<([i64; 6], u32)> =
        directed.iter().enumerate().map(|(i, &(a, b))| (line_key(coords[a as usize], coords[b as usize], 4.0 * grid), i as u32)).collect();
    bucketed.sort_unstable_by_key(|(k, _)| *k);
    // Group the bad segments by their line; each line is swept once below.
    let mut lines: Vec<Line> = Vec::new();
    let mut line_at: HashMap<[i64; 6], usize> = HashMap::new();
    for &(a, b) in &bad {
        let (pa, pb) = (coords[a as usize], coords[b as usize]);
        let k = line_key(pa, pb, 4.0 * grid);
        let idx = *line_at.entry(k).or_insert_with(|| {
            lines.push(Line { pa, u: unit_dir(pa, pb), segments: Vec::new(), grid });
            lines.len() - 1
        });
        let line = &mut lines[idx];
        let (s, e) = (dot(sub(pa, line.pa), line.u), dot(sub(pb, line.pa), line.u));
        line.segments.push((s.min(e), s.max(e)));
    }
    // Merge each line's segments where they overlap or touch, so coverage is checked per
    // separate bad stretch, not across the gaps between them.
    for line in &mut lines {
        line.segments.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(line.segments.len());
        for &(lo, hi) in &line.segments {
            if let Some(last) = merged.last_mut()
                && lo <= last.1 + line.grid
            {
                last.1 = last.1.max(hi);
                continue;
            }
            merged.push((lo, hi));
        }
        line.segments = merged;
    }
    for line in &lines {
        sweep_line(line, &bucketed, &directed, &coords, grid)?;
    }
    Ok(())
}

/// Looks for a part the recognisers know in `mesh`: a prism along Z, then along X, then along Y
/// (each but the first on the mesh rotated, see [`Axis`]), then an intersection of extrusions.
#[must_use]
pub fn recognize(mesh: &Mesh) -> Recognition {
    recognize_with_budget(mesh, &mut crate::budget::Budget::unlimited())
}

/// [`recognize`] with a work/cancellation budget (RM-004): each candidate shape spends one unit,
/// and when the budget is spent or the run cancelled the recognition stops with
/// `reason.budget.exhausted` — the mesh is kept, the safe fallback.
pub fn recognize_with_budget(mesh: &Mesh, budget: &mut crate::budget::Budget) -> Recognition {
    recognize_with(mesh, MAX_ROTATED_TRIANGLES, budget)
}

impl Recognition {
    /// The volume of the recognised part, in mm³ — what SolidCraft measures after rebuilding its
    /// design (0 for [`Recognition::Unrecognized`]).
    #[must_use]
    pub fn volume(&self) -> f64 {
        match self {
            Self::Plate { plate, .. } => plate.volume(),
            Self::Profile { profile, .. } => profile.volume(),
            Self::Combined { spec, .. } => spec.volume(),
            Self::Stack { spec, .. } => spec.volume(),
            Self::Turned { inner, .. } => inner.volume(),
            Self::Blended { volume, .. } => *volume,
            Self::Lathe { spec, .. } => spec.volume(),
            Self::Unrecognized { .. } => 0.0,
        }
    }
}

/// What the import makes of `mesh`, for the real-corpus report (roadmap 8.3): the verdict —
/// `"plate"`, `"profile"`, `"combined"`, `"stack"`, `"lathe"`, `"search"`, `"bodies"` (several bodies,
/// each recognised), `"partial"` (recognised once its unknown
/// features are plugged, roadmap 8.2) or `"mesh"`, for a part lying askew what it is laid straight —
/// and the refusal code when the mesh is kept. The importer's own policies apply first, so the
/// report measures actual import outcomes, exactly as `import_mesh_owned` applies them: above
/// [`crate::import::MAX_RECOGNITION_TRIANGLES`] the mesh is simplified losslessly once (up to
/// [`crate::import::MAX_SIMPLIFY_TRIANGLES`]) and the simplified mesh classified — if it still
/// exceeds the limit, it is kept as a mesh (`revmesh.too_large`), above
/// [`crate::import::MAX_SIMPLIFY_TRIANGLES`] it is kept as a mesh straight away; a partial case
/// counts only when the plugs subtract within the volume gate
/// ([`crate::check::volume_matches`]), as `import::partial_result` checks.
#[must_use]
pub fn classify(mesh: &Mesh) -> (&'static str, Option<&'static str>) {
    classify_with(mesh, false)
}

/// The classification of each disconnected component of `mesh` (RM-026): a compound solid is
/// recognised part by part, and the parts that stay meshes carry their refusal reason — the
/// remaining mesh is explicit, not folded into one verdict for the whole file.
#[must_use]
pub fn classify_components(mesh: &Mesh) -> Vec<(&'static str, Option<&'static str>)> {
    crate::mesh::components(mesh).iter().map(|c| classify(c)).collect()
}

/// [`classify`] under an explicit import policy: with `approximate` (the opt-in RM-021 fallback),
/// a late combined refusal that still determined the sharp core reports `"approximate"`; the
/// default import keeps the mesh, so the default classification reports `"mesh"` for it.
#[must_use]
pub fn classify_with(mesh: &Mesh, approximate: bool) -> (&'static str, Option<&'static str>) {
    let simplified;
    let mesh = if mesh.triangles.len() > crate::import::MAX_RECOGNITION_TRIANGLES {
        if mesh.triangles.len() > crate::import::MAX_SIMPLIFY_TRIANGLES {
            return ("mesh", Some("revmesh.too_large"));
        }
        simplified = crate::simplify::simplify_lossless(mesh.clone(), crate::import::MAX_RECOGNITION_TRIANGLES);
        if simplified.triangles.len() > crate::import::MAX_RECOGNITION_TRIANGLES {
            return ("mesh", Some("revmesh.too_large"));
        }
        &simplified
    } else {
        mesh
    };
    let found = match recognize_with_budget(mesh, &mut crate::budget::Budget::plugin()) {
        Recognition::Turned { inner, .. } => *inner,
        found => found,
    };
    match found {
        Recognition::Plate { .. } => ("plate", None),
        Recognition::Profile { .. } => ("profile", None),
        Recognition::Combined { .. } => ("combined", None),
        Recognition::Stack { .. } => ("stack", None),
        Recognition::Lathe { .. } => ("lathe", None),
        Recognition::Blended { inner, .. } => match *inner {
            Recognition::Plate { .. } => ("plate", None),
            Recognition::Profile { .. } => ("profile", None),
            Recognition::Stack { .. } => ("stack", None),
            _ => ("combined", None),
        },
        Recognition::Turned { .. } => unreachable!("a part is turned once"),
        Recognition::Unrecognized { reason } => {
            // RM-047: the staged host rebuild's acceptance policy, shared with the import — a
            // part the search assembles within the whole-model gates on a topologically sound
            // mesh classifies as the search's, so the corpus measures it like any recognised
            // part (rebuild, edits, runtime), never as a mesh the search quietly took.
            if crate::ablation::on(crate::ablation::Mechanism::Search)
                && crate::search::accepted_assembly(mesh, &mut crate::budget::Budget::unlimited()).is_some()
            {
                return ("search", None);
            }
            // RM-026: a mesh of several bodies, every one recognised on its own.
            let options = crate::import::ImportOptions::default();
            if crate::bodies::recognise(mesh, &options, &crate::budget::Budget::unlimited()).is_some_and(|b| b.complete()) {
                return ("bodies", None);
            }
            if let Some(partial) = crate::partial::recognize_partially(mesh) {
                let volume = partial.recognition.volume() - partial.plugs.iter().map(Mesh::volume).sum::<f64>();
                if crate::check::volume_matches(volume, mesh.volume()) {
                    return ("partial", Some(reason.id()));
                }
            }
            // RM-021: under the opt-in approximation policy, a late combined refusal that
            // still determined the sharp core reports "approximate"; the default import keeps
            // the mesh, so the default classification reports "mesh". Only meshes that passed
            // the topology gates qualify, matching what the importer would write.
            if approximate
                && topology_ok(mesh)
                && let Err(refusal) = crate::combined::recognize_combined_graded(mesh)
                && refusal.core.is_some()
                && crate::combined::stage(&refusal.reason) >= crate::combined::stage(&crate::reason::Reason::new("reason.combined.inside"))
            {
                return ("approximate", Some(reason.id()));
            }
            ("mesh", Some(reason.id()))
        }
    }
}

/// From this stage of the combined recogniser on (`combined::STAGES`, "cuts"), its
/// refusal is reported instead of a generic one of the plate recogniser's.
const COMBINED_REPORT_STAGE: usize = 3;

/// The plate recogniser's refusals that only say a part is no plate, not which feature is missing.
const GENERIC_PLATE_REASONS: [&str; 4] =
    ["reason.plate.not_closed", "reason.face.several_outlines", "reason.face.no_top_outline", "reason.face.no_bottom_outline"];

/// How far the combined recogniser got on a part (the real-corpus report, roadmap 8.3): the
/// stage it stopped at (`combined::STAGES`, 0-based), its name, the number of stages,
/// and the refusal; `None` refusal and the last stage + 1 when it recognised the part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedProgress {
    /// 0-based index of the stage reached; `of` when the part was recognised.
    pub stage: usize,
    /// The stage's name ("faces", "planes", …, "recognised").
    pub name: &'static str,
    /// The number of stages.
    pub of: usize,
    /// The refusal's catalog id, `None` when recognised.
    pub blocker: Option<&'static str>,
}

impl CombinedProgress {
    /// The progress of a recognised part.
    #[must_use]
    pub fn recognised() -> Self {
        let of = crate::combined::STAGES.len();
        Self { stage: of, name: "recognised", of, blocker: None }
    }
}

/// The combined recogniser's progress on `mesh` (see [`CombinedProgress`]), on the mesh the
/// import recognises (simplified above the recognition ceiling, as [`classify`] does).
#[must_use]
pub fn combined_progress(mesh: &Mesh) -> CombinedProgress {
    let of = crate::combined::STAGES.len();
    // The importer's size ceilings apply first, exactly as `classify` applies them: above
    // MAX_SIMPLIFY_TRIANGLES the mesh is kept as a mesh straight away, and a mesh that still
    // exceeds MAX_RECOGNITION_TRIANGLES after the one lossless simplification is too — record
    // the size blocker instead of running recognition on an input the import never attempts.
    let size_blocked = || CombinedProgress { stage: 0, name: crate::combined::STAGES[0].name, of, blocker: Some("revmesh.too_large") };
    if mesh.triangles.len() > crate::import::MAX_SIMPLIFY_TRIANGLES {
        return size_blocked();
    }
    let simplified;
    let mesh = if mesh.triangles.len() > crate::import::MAX_RECOGNITION_TRIANGLES {
        simplified = crate::simplify::simplify_lossless(mesh.clone(), crate::import::MAX_RECOGNITION_TRIANGLES);
        if simplified.triangles.len() > crate::import::MAX_RECOGNITION_TRIANGLES {
            return size_blocked();
        }
        &simplified
    } else {
        mesh
    };
    match crate::combined::recognize_combined(mesh) {
        Ok(_) => CombinedProgress::recognised(),
        Err(why) => {
            let stage = crate::combined::stage(&why);
            CombinedProgress { stage, name: crate::combined::STAGES[stage].name, of, blocker: Some(why.id()) }
        }
    }
}

/// The facets the combined recogniser refuses as tilted at its faces stage (roadmap 11.5,
/// RM-035): what is left after its own preprocessing (near-axis facets turned along their axis,
/// needles dropped, bores, chamfers, tapers, curved walls and bands set aside), in the attempt
/// that left the fewest, each with its unit normal. Empty when the part passes the faces stage.
/// A measurement aid for the curved residue (`examples/curved_residue.rs`), not a recogniser.
#[must_use]
pub fn tilted_residue(mesh: &Mesh) -> Vec<crate::surface::Facet> {
    crate::combined::tilted_residue(mesh)
}

pub use crate::combined::dispatch::{CloseError, close_piece};

/// The removal pieces the combined recogniser's cut reader leaves unexplained on `mesh` (roadmap
/// 11.9, RM-041, step 1), each a list of facets with unit normals in the mesh's coordinates, from
/// the attempt that left the fewest; empty when no attempt stopped at `cuts.inside` that way. A
/// measurement aid (`examples/piece_dispatch.rs`): close each with [`close_piece`] and offer it
/// to the readers. Not a recogniser.
#[must_use]
pub fn unexplained_pieces(mesh: &Mesh) -> Vec<Vec<crate::surface::Facet>> {
    crate::combined::dispatch::unexplained_pieces(mesh)
}

/// The principal axes to try for `mesh`, Z first. X and Y only up to `max_rotated_triangles`:
/// each needs a rotated copy of the mesh (see [`MAX_ROTATED_TRIANGLES`]).
/// Whether stack candidate `cand` beats the current `best` (RM-020): the hard validity gate
/// first — a candidate whose volume does not match the mesh never replaces a volume-valid best,
/// and a volume-valid candidate replaces an invalid one whatever the band counts; on equal
/// validity the fewer bands win (the caller's axis order breaks ties).
fn better_stack(best: &crate::recognize::StackSpec, cand: &crate::recognize::StackSpec, measured: f64) -> bool {
    let best_ok = crate::check::volume_matches(best.volume(), measured);
    let cand_ok = crate::check::volume_matches(cand.volume(), measured);
    match (best_ok, cand_ok) {
        (true, false) => false,
        (false, true) => true,
        _ => cand.bands.len() < best.bands.len(),
    }
}

fn axes_to_try(mesh: &Mesh, max_rotated_triangles: usize) -> impl Iterator<Item = Axis> {
    let rotate = mesh.triangles.len() <= max_rotated_triangles;
    Axis::ALL.into_iter().filter(move |&axis| axis == Axis::Z || rotate)
}

/// The principal-axis attempts share each rotated mesh on demand. Z borrows the original.
struct AxisFrames<'mesh> {
    mesh: &'mesh Mesh,
    x: std::cell::OnceCell<Mesh>,
    y: std::cell::OnceCell<Mesh>,
}

impl<'mesh> AxisFrames<'mesh> {
    fn new(mesh: &'mesh Mesh) -> Self {
        Self { mesh, x: std::cell::OnceCell::new(), y: std::cell::OnceCell::new() }
    }

    fn get(&self, axis: Axis) -> &Mesh {
        match axis {
            Axis::Z => self.mesh,
            Axis::X => self.x.get_or_init(|| axis.rotate_mesh(self.mesh)),
            Axis::Y => self.y.get_or_init(|| axis.rotate_mesh(self.mesh)),
        }
    }
}

/// Whether `mesh` passes the topology gates `recognize_with` applies first (roadmap 6.6):
/// finite coordinates and closed face loops. The graded fallback (RM-021) only applies to
/// meshes that passed them — a non-manifold or twisted fake stays a mesh.
#[must_use]
pub fn topology_ok(mesh: &Mesh) -> bool {
    let Some(bounds) = mesh.bounds() else { return false };
    if bounds.min.into_iter().chain(bounds.max).any(|v| v.abs() > f64::from(f32::MAX)) {
        return false;
    }
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    closed_loops(mesh, tolerance(scale)).is_ok()
}

fn recognize_with(mesh: &Mesh, max_rotated_triangles: usize, budget: &mut crate::budget::Budget) -> Recognition {
    recognize_inner(mesh, max_rotated_triangles, budget, true, true)
}

/// [`recognize_with`], with the sharp-core attempt (`blends`) or without it (on a sharp core), and
/// with the part's own frame tried (`turns`) or not (in that frame, and on a sharp core).
#[allow(clippy::too_many_lines)] // the axis and recogniser loop, as before, plus the blend attempt
fn recognize_inner(
    mesh: &Mesh,
    max_rotated_triangles: usize,
    budget: &mut crate::budget::Budget,
    blends: bool,
    turns: bool,
) -> Recognition {
    let turns = turns && mesh.triangles.len() <= max_rotated_triangles;
    // Topology gate (roadmap 6.6, ComplexGen's closed face loops): every edge must belong to
    // exactly two facets, in opposite directions, so the recognised faces close into loops.
    // Refused before any axis is tried; a twisted or non-manifold fake never reaches the
    // volume gate.
    let bounds = mesh.bounds();
    if bounds.is_some_and(|b| b.min.into_iter().chain(b.max).any(|v| v.abs() > f64::from(f32::MAX))) {
        return Recognition::Unrecognized { reason: Reason::new("reason.mesh.coordinates_too_large") };
    }
    let scale = bounds.map_or(0.0, |b| b.size().into_iter().fold(0.0, f64::max));
    // The topology gate keeps the rigid tolerance: welding on a wider grid could merge
    // distinct edges and accept a non-manifold mesh (RM-054 keeps the gate strict).
    if let Err(why) = closed_loops(mesh, tolerance(scale)) {
        // A mesh that is closed but touches itself along an edge (four facets there), or misses a
        // facet or two, can still be read in layers: that reader proves each section by itself.
        if blends
            && budget.spend(1)
            && let Some((mended, _)) = crate::stack::layers::mended(mesh)
        {
            let all = [Reads::Walls, Reads::Cuts, Reads::Rims];
            let frames = AxisFrames::new(&mended);
            let reads: Vec<Reads> = all.into_iter().filter(|r| budget.open(r.reader(), false)).collect();
            if let Some((found, reads)) = recognize_layered(&mended, &frames, max_rotated_triangles, &reads, budget) {
                budget.took(reads.reader());
                return found;
            }
            drop(frames);
            let mut own = budget.turned();
            let reads: Vec<Reads> = all.into_iter().filter(|r| own.open(r.reader(), false)).collect();
            if turns
                && budget.open_turned(false)
                && let Some(turn) = turned::askew(&mended).map(|a| a.turn)
                && let straight = turn.undo_mesh(&mended)
                && let Some((found, reads)) =
                    recognize_layered(&straight, &AxisFrames::new(&straight), max_rotated_triangles, &reads, budget)
                && let Some(found) = found.turned(turn, &mended)
            {
                own.took(reads.reader());
                budget.took_as(&own);
                return found;
            }
        }
        return Recognition::Unrecognized { reason: why };
    }
    let mut reason: Option<Reason> = None;
    let mut frames = AxisFrames::new(mesh);
    // Only the whole part's own reading goes on after the last try's reader, not that of a core.
    let note = |budget: &mut crate::budget::Budget, reader: Reader| {
        if blends {
            budget.took(reader);
        }
    };
    let open = |reader: Reader, askew: bool, budget: &crate::budget::Budget| !blends || budget.open(reader, askew);
    // Chamfers that meet in corners come before every other reader: those write each of them, or its slope,
    // on its own, in an outline, a cut or a feature per face. Only a part with such a corner gets here.
    if blends
        && open(Reader::Bevelled, false, budget)
        && let Some(found) = recognize_bevelled(mesh, max_rotated_triangles, budget, tolerance(scale))
    {
        note(budget, Reader::Bevelled);
        return found;
    }
    let prisms = open(Reader::Prism, false, budget);
    for axis in axes_to_try(mesh, max_rotated_triangles).filter(|_| prisms) {
        if !budget.spend(1) {
            return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
        }
        let source = frames.get(axis);
        match crate::plate::recognize_plate(source, axis == Axis::Z) {
            Ok(Prism::Plate { plate, offset }) => {
                let offset = axis.unrotate(offset).map(crate::mesh::snap_mm);
                if axis == Axis::Z {
                    note(budget, Reader::Prism);
                    return Recognition::Plate { plate, offset };
                }
                if plate.top_edge_fillet.is_some() || plate.bottom_edge_fillet.is_some() {
                    // A top- or bottom-edge round or chamfer has no profile representation (the
                    // treated face is the extrusion's far end only along Z); Z was tried first
                    // and would have found it. Refuse the conversion, so the feature is not
                    // silently filled in (exact-or-nothing recognition). A box rounded all over
                    // is kept: the profile writes it as a fillet of all twelve edges.
                    if reason.is_none() {
                        reason = Some(Reason::new(if plate.top_edge_fillet.is_some() {
                            "reason.plate.top_edge_other_axis"
                        } else {
                            "reason.plate.bottom_edge_other_axis"
                        }));
                    }
                    continue;
                }
                // Along X or Y a rectangle is written as an outline (`extrude_len` and its
                // corners), the way mesh2cad's extrusion module writes it.
                note(budget, Reader::Prism);
                return Recognition::Profile { profile: plate.into_profile(), offset, axis };
            }
            Ok(Prism::Profile { profile, offset }) => {
                note(budget, Reader::Prism);
                return Recognition::Profile { profile, offset: axis.unrotate(offset).map(crate::mesh::snap_mm), axis };
            }
            // The first axis's reason is the one reported: Z reads most naturally, and it is the
            // reason every mesh got before X and Y were tried.
            Err(why) => {
                if reason.is_none() {
                    reason = Some(why);
                }
            }
        }
    }
    // A part lying askew (roadmap 6.1, 9.2) is read in its own frame before the recognisers below
    // try it where it lies, when next to nothing of it is square to the world's axes: they have
    // little to find there.
    let askew = if turns { turned::askew(mesh) } else { None };
    let mostly = askew.as_ref().is_some_and(|a| a.mostly);
    if let Some(askew) = askew.as_ref().filter(|a| a.mostly && budget.open_turned(true)) {
        // The rotated copies are made again if they are still needed after it.
        frames = AxisFrames::new(mesh);
        match recognize_turned(mesh, &askew.turn, max_rotated_triangles, budget) {
            // Why it is refused in its own frame says more than that it lies askew.
            Recognition::Unrecognized { reason: why } => reason = Some(why),
            found => return found,
        }
    }
    // Roadmap 11.5: a whole part turned about a world axis. Tried right after the prisms (which
    // keep a plain disc or ring as the extrusion it is): the lathe costs tens of milliseconds and
    // refuses a part that is no turned part at once, while the recognisers after it (combined,
    // stack, the slanted frames and the blended core, which runs them all again) took seconds on a
    // dense turned part before it was reached — four of 4.4 s on the 27k-facet `lathe-holes`
    // fixture natively, the bulk of its import in the plugin. Measured when it moved here: no part
    // of the real corpora changed, and the few blind lathes the blended core had read as a
    // profile became lathes that rebuild as well.
    if blends && open(Reader::Lathe, mostly, budget) && crate::ablation::on(crate::ablation::Mechanism::Lathe) {
        if !budget.spend(1) {
            return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
        }
        if let Some((spec, offset)) = lathe::recognize_lathe(mesh, tolerance(scale)) {
            note(budget, Reader::Lathe);
            return Recognition::Lathe { spec, offset: offset.map(crate::mesh::snap_mm) };
        }
    }
    // The prisms' reason stays the one reported: a part that is no intersection of extrusions
    // either is most often a prism with something the recognisers do not know yet.
    if !budget.spend(1) {
        return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
    }
    if open(Reader::Combined, mostly, budget) {
        let combined_refusal = match crate::combined::recognize_combined(mesh) {
            Ok((spec, offset)) => {
                note(budget, Reader::Combined);
                return Recognition::Combined { spec, offset };
            }
            Err(why) => why,
        };
        // A part the combined recogniser read as outlines along the axes (it got past the
        // silhouettes) is refused for a concrete missing feature. Where the plate recogniser only
        // says the part is no plate at all (`plate.not_closed`, no or several face outlines), the
        // combined refusal says more, so it is the one reported. Not when the combined recogniser
        // found an outline along one axis only: that part is a prism, and the plate's reason is apt.
        let generic = reason.as_ref().is_none_or(|r| GENERIC_PLATE_REASONS.contains(&r.id()));
        if generic
            && crate::combined::stage(&combined_refusal) >= COMBINED_REPORT_STAGE
            && combined_refusal.id() != "reason.combined.not_two_axes"
        {
            reason = Some(combined_refusal);
        }
    }
    // As mesh2cad, a union of partial extrusions when the intersection misses. A part whose
    // faces all lie square to the axes is a stack along each of them. RM-020: the hard validity
    // gate (the volume check) precedes scoring — a volume-invalid candidate never wins over a
    // valid one; among equal validity the fewest bands win, the first of Z, X and Y on a tie.
    let measured = mesh.volume();
    let mut best: Option<Recognition> = None;
    let stacks = open(Reader::Stack, mostly, budget);
    for axis in axes_to_try(mesh, max_rotated_triangles).filter(|_| stacks) {
        if !budget.spend(1) {
            return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
        }
        let source = frames.get(axis);
        if let Ok((spec, offset)) = crate::stack::recognize_stack(source) {
            let better = match &best {
                Some(Recognition::Stack { spec: b, .. }) => better_stack(b, &spec, measured),
                _ => true,
            };
            if better {
                best = Some(Recognition::Stack { spec, offset: axis.unrotate(offset).map(crate::mesh::snap_mm), axis });
            }
        }
    }
    // A part in layers whose mesh is not exact enough for the stack, or whose bands hold several
    // outlines (roadmap 11.3); the fewest bands win here too.
    if best.is_some() {
        note(budget, Reader::Stack);
    } else if open(Reader::LayerWalls, mostly, budget) {
        if !budget.spend(1) {
            return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
        }
        best = recognize_layered(mesh, &frames, max_rotated_triangles, &[Reads::Walls], budget).map(|(found, _)| found);
        if best.is_some() {
            note(budget, Reader::LayerWalls);
        }
    }
    // No later attempt needs these meshes. Release them before a slanted or blended
    // attempt allocates another mesh and starts its own recognition.
    drop(frames);
    if best.is_none() && blends {
        // The attempts that leave blends in the mesh again come last, so that a part another
        // recogniser takes does not pay for them (and after the lathe, so a turned part does not
        // spend the plugin's candidate budget on them).
        let open = [Reader::Blended, Reader::BlendedRimsLeft, Reader::BlendedRingsLeft].map(|reader| budget.open(reader, mostly));
        if let Some((found, reader)) = recognize_blended_from(mesh, open, max_rotated_triangles, budget, tolerance(scale)) {
            budget.took(reader);
            return found;
        }
    }
    // Layers with something cut in from the side come after the blends: a round or a chamfer is
    // better written as one, and the blends' own cores come through here too. The whole part's own
    // attempt is not charged: the cores before it can spend all of the plugin's candidates, and it
    // runs once at most.
    if best.is_none() && if blends { !budget.cancelled() } else { budget.spend(1) } {
        // The rounds and chamfers left in a core stay unread there: the whole part's own reading has them
        // all in one piece.
        let reads = if blends { &[Reads::Cuts, Reads::Rims][..] } else { &[Reads::Cuts] };
        let reads: Vec<Reads> = reads.iter().copied().filter(|r| open(r.reader(), mostly, budget)).collect();
        if let Some((found, reads)) = recognize_layered(mesh, &AxisFrames::new(mesh), max_rotated_triangles, &reads, budget) {
            note(budget, reads.reader());
            best = Some(found);
        }
    }
    // Partly square to the world's axes, a part turned on the print bed for one: tried where it
    // lies above, and in its own frame last.
    if best.is_none()
        && let Some(askew) = askew.filter(|a| !a.mostly && budget.open_turned(false))
        && let found = recognize_turned(mesh, &askew.turn, max_rotated_triangles, budget)
        && !matches!(found, Recognition::Unrecognized { .. })
    {
        return found;
    }
    best.unwrap_or_else(|| Recognition::Unrecognized { reason: reason.unwrap_or(Reason::new("reason.unknown")) })
}

/// The part laid straight by undoing `turn`, recognised there as any part is. On a budget of its
/// own: it runs once at most, and what was tried where the part lies must not cost it.
fn recognize_turned(mesh: &Mesh, turn: &Turn, max_rotated_triangles: usize, budget: &mut crate::budget::Budget) -> Recognition {
    if budget.cancelled() {
        return Recognition::Unrecognized { reason: Reason::new("reason.budget.exhausted") };
    }
    let mut own = budget.turned();
    match recognize_inner(&turn.undo_mesh(mesh), max_rotated_triangles, &mut own, true, false) {
        refused @ Recognition::Unrecognized { .. } => refused,
        found => match found.turned(turn.clone(), mesh) {
            Some(found) => {
                budget.took_as(&own);
                found
            }
            None => Recognition::Unrecognized { reason: Reason::new("reason.unknown") },
        },
    }
}

/// The part as layers along the axis that needs the fewest of them ([`crate::stack::layers`]), by
/// the first of `reads` that finds any.
fn recognize_layered(
    mesh: &Mesh,
    frames: &AxisFrames,
    max_rotated_triangles: usize,
    reads: &[Reads],
    budget: &crate::budget::Budget,
) -> Option<(Recognition, Reads)> {
    use crate::ablation::{Mechanism, on};
    let switched_on = |reads: Reads| {
        let rims = budget.layer_rims() && on(Mechanism::LayerRims);
        on(Mechanism::Layers) && (reads < Reads::Cuts || on(Mechanism::LayerSides)) && (reads < Reads::Rims || rims)
    };
    let mut best: Option<(Layered, Axis, Reads)> = None;
    let kept: Vec<(Axis, Kept)> = axes_to_try(mesh, max_rotated_triangles).map(|axis| (axis, Kept::default())).collect();
    for &reads in reads.iter().filter(|r| switched_on(**r)) {
        for (axis, kept) in &kept {
            let axis = *axis;
            let Some(found) = recognize_layers(frames.get(axis), reads, kept, budget) else { continue };
            if !rims_fit(&found.rims, axis) {
                continue;
            }
            if best.as_ref().is_none_or(|(b, ..)| found.spec.bands.len() < b.spec.bands.len()) {
                best = Some((found, axis, reads));
            }
        }
        if best.is_some() {
            break;
        }
    }
    let (found, axis, reads) = best?;
    let Layered { spec, offset, rims } = found;
    let stack = Recognition::Stack { spec, offset: axis.unrotate(offset).map(crate::mesh::snap_mm), axis };
    if rims.is_empty() {
        return Some((stack, reads));
    }
    let rims = rims_in_file(rims, axis)?;
    let volume = stack.volume() + rims.iter().map(|r| r.volume).sum::<f64>();
    let found = Recognition::Blended {
        inner: Box::new(stack),
        rounds: Vec::new(),
        rings: Vec::new(),
        rims,
        corners: Vec::new(),
        bevels: None,
        volume,
    };
    Some((found, reads))
}

/// Whether the design can write `rims` along `axis`. A chamfer's distances that differ are written along
/// the face facing up most: only along Z is that the same one all round.
pub(crate) fn rims_fit(rims: &[crate::rim_core::RimBlend], axis: Axis) -> bool {
    use crate::rim_core::RimKind;
    axis == Axis::Z || rims.iter().all(|r| !matches!(r.kind, RimKind::Chamfer { level, upright } if (level - upright).abs() >= 0.01))
}

/// `rims`, read with `axis` turned up, as they lie in the file.
pub(crate) fn rims_in_file(mut rims: Vec<crate::rim_core::RimBlend>, axis: Axis) -> Option<Vec<crate::rim_core::RimBlend>> {
    let up = axis.unrotate([0.0, 0.0, 1.0]);
    for rim in &mut rims {
        rim.axis = up.iter().position(|c| c.abs() > 0.5)?;
        rim.face_up = rim.face_up == (up[rim.axis] > 0.0);
        for p in rim.sides.iter_mut().flatten() {
            *p = axis.unrotate(*p);
        }
    }
    Some(rims)
}

/// Roadmap 11.4 (RM-034): the part with its constant-radius blends taken out — the sharp core
/// ([`crate::sharp_core`]) — recognised as any part is, the rounds filleted again by the design.
/// Tried last, so a part another recogniser takes as it is keeps that result. The core must be
/// a whole recognition, and the part's volume — the core's recognised volume less
/// what the fillets take away (or plus what they fill in) — must match the mesh's within the gate.
///
/// The rounds and chamfers round holes and bosses ([`crate::ring_core`]) are taken out first,
/// then those between planes, then those along the other rims ([`crate::rim_core`]). When the core
/// without them is no whole recognition or misses the volume gate, the part is tried again with
/// the rim blends left in the mesh, and at last with the ring blends too: the recognisers read
/// some of those bands themselves (a hole's rounded or chamfered rim on a plate, a treated
/// outline), and a core the recognisers refuse must not cost a part they read without it.
#[cfg(test)]
pub(crate) fn recognize_blended(
    mesh: &Mesh,
    max_rotated_triangles: usize,
    budget: &mut crate::budget::Budget,
    tol: f64,
) -> Option<Recognition> {
    recognize_blended_from(mesh, [true; 3], max_rotated_triangles, budget, tol).map(|(found, _)| found)
}

/// [`recognize_blended`] with only those of its three readings that are `open`; the reader returned is the
/// last one that would read the part the same way.
fn recognize_blended_from(
    mesh: &Mesh,
    open: [bool; 3],
    max_rotated_triangles: usize,
    budget: &mut crate::budget::Budget,
    tol: f64,
) -> Option<(Recognition, Reader)> {
    use crate::ablation::{Mechanism, on};
    if open == [false; 3] || !budget.spend(1) {
        return None;
    }
    let same = |rings: bool| if rings { Reader::BlendedRimsLeft } else { Reader::BlendedRingsLeft };
    let mut rings_out = !(open[0] || open[1]);
    if !rings_out {
        let rims = budget.ring_blends() && on(Mechanism::RimBlends);
        let ring = if budget.ring_blends() && on(Mechanism::RingBlends) { crate::ring_core::ring_core(mesh, tol, budget) } else { None };
        let (base, rings) = ring.map_or((Cow::Borrowed(mesh), Vec::new()), |ring| (Cow::Owned(ring.mesh), ring.rings));
        // The sharp core comes first with and without rims: read once for both.
        let sharp = sharp_core(&base, tol, budget);
        let start = Base { mesh: &base, rings: &rings, sharp: sharp.as_ref() };
        let mut rims_out = !open[0];
        if open[0] {
            match blended_core(mesh, &start, rims, max_rotated_triangles, budget, tol) {
                Ok(found) => {
                    let with_rims = matches!(&found, Recognition::Blended { rims, .. } if !rims.is_empty());
                    return Some((found, if with_rims { Reader::Blended } else { same(!rings.is_empty()) }));
                }
                Err(refused) => rims_out = refused.rims && budget.spend(1),
            }
        }
        if rims_out && let Ok(found) = blended_core(mesh, &start, false, max_rotated_triangles, budget, tol) {
            return Some((found, same(!rings.is_empty())));
        }
        rings_out = !rings.is_empty() && budget.spend(1);
    }
    if !rings_out {
        return None;
    }
    let sharp = sharp_core(mesh, tol, budget);
    let found = blended_core(mesh, &Base { mesh, rings: &[], sharp: sharp.as_ref() }, false, max_rotated_triangles, budget, tol).ok()?;
    Some((found, Reader::BlendedRingsLeft))
}

/// Roadmap 11.4 (RM-064): the part without its equal chamfers that meet in corners ([`crate::bevel_core`]),
/// recognised as any part is, and those chamfers written as one feature. On a budget of its own: it runs
/// once at most, for the few parts with such corners, and must not cost them a later reader.
fn recognize_bevelled(mesh: &Mesh, max_rotated_triangles: usize, budget: &crate::budget::Budget, tol: f64) -> Option<Recognition> {
    if budget.cancelled() || !crate::ablation::on(crate::ablation::Mechanism::Bevels) {
        return None;
    }
    let core = crate::bevel_core::bevel_core(mesh, tol, budget)?;
    let volume = |found: &Recognition| {
        let volume = found.volume() + mesh.volume() - core.mesh.volume();
        crate::check::volume_matches(volume, mesh.volume()).then_some(volume)
    };
    let mut own = budget.for_body();
    let inner = recognize_inner(&core.mesh, max_rotated_triangles, &mut own, false, false);
    if matches!(inner, Recognition::Plate { .. } | Recognition::Profile { .. } | Recognition::Combined { .. } | Recognition::Stack { .. })
        && let Some(volume) = volume(&inner)
    {
        let (rounds, rings, rims, corners) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        return Some(Recognition::Blended { inner: Box::new(inner), rounds, rings, rims, corners, bevels: Some(core.bevels), volume });
    }
    // Other rounds and chamfers may be left in the core: a countersink, a round of its own.
    let (mut found, _) = recognize_blended_from(&core.mesh, [true; 3], max_rotated_triangles, &mut own, tol)?;
    let whole = volume(&found)?;
    let Recognition::Blended { bevels, volume, .. } = &mut found else { return None };
    (*bevels, *volume) = (Some(core.bevels), whole);
    Some(found)
}

/// [`crate::sharp_core::sharp_core`], unless switched off for a measurement.
fn sharp_core(mesh: &Mesh, tol: f64, budget: &crate::budget::Budget) -> Option<crate::sharp_core::SharpCore> {
    if crate::ablation::on(crate::ablation::Mechanism::SharpCore) { crate::sharp_core::sharp_core(mesh, tol, budget) } else { None }
}

/// Whether a refused [`blended_core`] had taken blends along rims out.
struct Refused {
    rims: bool,
}

/// What [`blended_core`] starts from: a mesh, the ring blends already taken out of it, and its
/// sharp core.
struct Base<'a> {
    mesh: &'a Mesh,
    rings: &'a [crate::ring_core::RingBlend],
    sharp: Option<&'a crate::sharp_core::SharpCore>,
}

/// [`recognize_blended`] on `base` — `mesh` with the ring blends taken out, or `mesh`
/// itself: the plane–plane blends of `base` taken out too, with `with_rims` those along its other
/// rims, the core recognised and the volume of the whole checked against `mesh`'s.
fn blended_core(
    mesh: &Mesh,
    base: &Base,
    with_rims: bool,
    max_rotated_triangles: usize,
    budget: &mut crate::budget::Budget,
    tol: f64,
) -> Result<Recognition, Refused> {
    let rings = base.rings;
    let (core, rounds) = match base.sharp {
        Some(core) if !core.rounds.is_empty() => (Cow::Borrowed(&core.mesh), core.rounds.clone()),
        _ => (Cow::Borrowed(base.mesh), Vec::new()),
    };
    // What is left between faces and walls: rims whose rounded corners join straight sides.
    let rim = if with_rims { crate::rim_core::rim_core(&core, tol, budget) } else { None };
    let (core, rims) = rim.map_or((core, Vec::new()), |rim| (Cow::Owned(rim.mesh), rim.rims));
    let refused = Refused { rims: !rims.is_empty() };
    if rounds.is_empty() && rings.is_empty() && rims.is_empty() {
        return Err(refused);
    }
    // The upright corners the rims ran round are plain edge rounds now.
    let sharp = if rims.is_empty() { None } else { sharp_core(&core, tol, budget) };
    let (core, corners) = sharp.map_or((core, Vec::new()), |sharp| (Cow::Owned(sharp.mesh), sharp.rounds));
    let mut inner = recognize_inner(&core, max_rotated_triangles, budget, false, false);
    let mut rims = rims;
    // The rounded noses of a core's turned pins are rims of the whole as well.
    if let Recognition::Blended { inner: layers, rims: noses, rounds, rings, corners, .. } = &mut inner
        && rounds.is_empty()
        && rings.is_empty()
        && corners.is_empty()
    {
        rims.append(noses);
        inner = std::mem::replace(&mut **layers, Recognition::Unrecognized { reason: Reason::new("reason.unknown") });
    }
    if !matches!(inner, Recognition::Plate { .. } | Recognition::Profile { .. } | Recognition::Combined { .. } | Recognition::Stack { .. })
    {
        return Err(refused);
    }
    // The fillets' and chamfers' volume from their sizes and the whole edges they run along: a
    // wrong radius or a round along part of an edge shows here.
    let edge: f64 = rounds.iter().chain(&corners).map(|r| if r.concave { r.volume() } else { -r.volume() }).sum();
    let ring: f64 = rings.iter().map(|r| if r.concave { r.volume() } else { -r.volume() }).sum();
    let rim: f64 = rims.iter().map(|r| r.volume).sum();
    let volume = inner.volume() + edge + ring + rim;
    if !crate::check::volume_matches(volume, mesh.volume()) {
        return Err(refused);
    }
    Ok(Recognition::Blended { inner: Box::new(inner), rounds, rings: rings.to_vec(), rims, corners, bevels: None, volume })
}
