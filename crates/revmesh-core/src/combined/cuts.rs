//! Straight blind cuts into a combined extrusion: pockets and steps.
//!
//! mesh2cad subtracts straight cut extrusions along the axes from the intersection of outlines,
//! a blind pocket that opens on one face among them (`csg.py`, `cut_<n>`). The facets that do not
//! lie on the outlines' intersection's boundary are grouped into pieces that touch. A piece is a
//! cut along an axis when its facets facing along the axis are its ends (those facing up the
//! axis in one plane, its start; those facing down it in another, its end) and the rest are
//! parallel to the axis (its walls). Its outline is the ends' silhouette; an end without facets
//! is where it opens, through the bounding box's face. A rectangular pocket is a cut along each
//! axis; as mesh2cad, the longest wins, and the first of X, Y and Z when they tie.

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

pub(crate) mod sections;

use sections::{hull_section, mesh_section, mesh_section_less_bands, prism_section, section};

use super::silhouette::{self, P2, area2, segment_distance};
use super::{PARALLEL, SIDE_COS, inside_ring};

use crate::mesh::{Vec3, cross, dot, length, snap_mm, sub};
use crate::reason::Reason;
use crate::recognize::{Axis, Cut};

/// A facet: its corners and its unit normal.
type Facet = ([Vec3; 3], Vec3);

/// How far, in tolerances, an island the outlines hold is grown out of their sides it touches.
const ISLAND_CLEAR: f64 = 10.0;

/// Heights through a cut's span checked beside a wall that stops short of it.
const WALL_SAMPLES: usize = 16;

/// At most this many facets are grouped into cuts (each pair is compared).
const MAX_FACETS: usize = 4096;

/// At most this many slabs one piece is read in (see [`slabs`]).
const MAX_SLABS: usize = 64;

/// At most this many cuts one piece's slabs make (more is no design anyone edits).
const MAX_SLAB_CUTS: usize = 16;

/// At most this many cells one rest piece is split into (see [`split_cells`]); more is no
/// decomposition anyone would read back as a design.
const MAX_CELLS: usize = 16;

/// How far outside a cut's side [`covers`] looks for material the cut leaves standing, in mm (at
/// least ten tolerances): slivers thinner change the volume far below the gate.
const SLIVER: f64 = 0.05;

/// Levels closer than this many tolerances are one (a slab thinner is export noise).
const LEVEL_GAP: f64 = 10.0;

/// How far, in tolerances, a corner of a removal volume's section is moved back to the mesh's
/// nearest corner (where the mesh's wall leaves the outlines' side at a shallow angle, their
/// crossing slides along it).
const CORNER_REACH: f64 = 20.0;

/// How wide, in tolerances, a needle of export noise may be across its length (a tenth of a
/// millimetre at the default tolerance: under what a printer's nozzle or a mill makes).
const NOISE_WIDTH: f64 = 100.0;

/// How many times [`NOISE_WIDTH`] either shorter extent of a needle's box may reach.
const NOISE_SPREAD: f64 = 3.0;

/// The share of the part's volume all noise pieces' boxes together may hold.
const NOISE_SHARE: f64 = 1e-4;

/// What bounds a slab's removal volume, in the slab's frame: the piece's walls (each with its
/// normal across the axis) and the centres of its ends at the slab's bottom or top.
type Bound<'a> = (&'a [([Vec3; 3], P2)], &'a [P2]);

/// A cut's outline with the islands it leaves, in a slab's section.
type Section = (Vec<P2>, Vec<Vec<P2>>);

/// A corner on a grid of the tolerance, to match corners that coincide.
type Cell = (i64, i64);

/// Whether a ring along an axis traces a curved wall standing over `from..to` there.
type Round<'a> = &'a dyn Fn(Axis, &[P2], f64, f64) -> bool;

/// What the cuts are read against: whether the outlines' intersection holds a point (`material`),
/// and whether a ring along an axis traces a curved wall standing over a span there (`round`).
#[derive(Clone)]
pub(super) struct Context<'a> {
    pub(super) material: &'a dyn Fn(Vec3) -> bool,
    pub(super) round: Round<'a>,
    /// Each extrusion's axis and rings (its outline first, arc sides traced).
    pub(super) rings: &'a [(Axis, Vec<Vec<P2>>)],
    /// Every triangle of the part's mesh, for its sections, as read (not moved).
    pub(super) triangles: &'a [[Vec3; 3]],
    /// The mesh's box's lowest corner, which the facets are moved from.
    pub(super) corner: Vec3,
    /// The part's volume.
    pub(super) volume: f64,
    /// The step bands' bounding boxes in the mesh's own frame (roadmap 11.3): a band's region is
    /// void in the sharp core the slab reader sweeps, so the removal a treatment hangs from
    /// reaches the walls; empty when no bands were set aside.
    pub(super) band_boxes: &'a [(Vec3, Vec3)],
    /// Whether the sections take the band boxes off the material (roadmap 11.3): only the
    /// whole-inside reading of a cut-rim treatment needs it — elsewhere the sections see the
    /// mesh's own material, so a step edge's band on the plain path stays put.
    pub(super) bands_off_material: bool,
}

/// What [`find_cuts`] returns: the straight cuts, the curved removal volumes (see
/// [`crate::recognize::CurvedCut`]), and the noise pieces' triangles.
pub(super) type CutsFound = (Vec<Cut>, Vec<crate::recognize::CurvedCut>, Vec<[Vec3; 3]>);

/// The cuts the facets `inside` the outlines' intersection make, in the order of their axes
/// (X, Y, Z), starts and positions, plus any curved removal volumes a piece makes.
/// `Err` when a piece is no straight blind cut, or cuts overlap.
pub(super) fn find_cuts(inside: &[Facet], size: Vec3, tol: f64, cx: &Context) -> Result<CutsFound, Reason> {
    if inside.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    if inside.len() > MAX_FACETS {
        return Err(Reason::new("reason.combined.too_many_inside").with("max", MAX_FACETS));
    }
    let mut curved: Vec<crate::recognize::CurvedCut> = Vec::new();
    // Roadmap 11.3: kept when the whole-inside reading (see [`whole_inside`]) explains the
    // inside with fewer cuts than the pieces' own readings nest.
    let whole_inside = whole_inside(inside, size, tol, cx);
    let (mut cuts, mut rest, mut noise, mut open_runs) = read_pieces(inside, size, tol, cx);
    // The rest as the removal volume in slabs along an axis (roadmap 11.3), less what the cuts
    // found so far take: the fewest cuts, the first axis on a tie.
    // A piece no cut explains that is a needle of export noise (see [`needle_box`]) is left out,
    // as long as all of them together hold under [`NOISE_SHARE`] of the part's volume: cutting or
    // leaving them changes the volume far below the gate, while reading them would refuse it.
    if let Some(found) = whole_inside
        && found.len() < cuts.len()
    {
        cuts = found;
        rest.clear();
        open_runs.clear();
    }
    meet_open_runs(&mut cuts, &open_runs, size, tol);
    let mut held = 0.0;
    let mut unexplained: Vec<Vec<Facet>> = Vec::new();
    let as_world = |facets: &[&Facet]| {
        facets.iter().map(|(t, n)| (t.map(|p| [p[0] + cx.corner[0], p[1] + cx.corner[1], p[2] + cx.corner[2]]), *n)).collect::<Vec<Facet>>()
    };
    for facets in rest {
        // Roadmap 11.3 (#326): a material piece standing inside one of the cuts found so far is
        // absorbed as its island (see [`absorb_boss`]); tried first, before any removal reading.
        if crate::ablation::on(crate::ablation::Mechanism::Bosses) && absorb_boss(&facets, tol, &mut cuts) {
            continue;
        }
        // A piece every facet of which the cuts found so far bound (an end face the exporter's
        // triangulation split into pieces of its own) needs no cut of its own.
        if !cuts.is_empty() && bounds(&facets, &cuts.iter().collect::<Vec<_>>(), size, tol, cx.material) {
            continue;
        }
        let best = [Axis::X, Axis::Y, Axis::Z]
            .into_iter()
            .filter(|_| crate::ablation::on(crate::ablation::Mechanism::Slabs))
            .filter_map(|axis| slabs(&facets, axis, size, tol, cx, &cuts))
            .fold(None, |best: Option<Vec<Cut>>, cut| if best.as_ref().is_none_or(|b| cut.len() < b.len()) { Some(cut) } else { best });
        if let Some(found) = best {
            cuts.extend(found);
            continue;
        }
        // RM-033 (roadmap 11.3): a piece no straight cut or slab explains may be a curved
        // removal volume — a spherical bowl, say. The kinematic classifier fits it; the
        // piece's volume (closed at its rim) is taken out of the spec's volume exactly.
        let piece: Vec<Facet> = facets.iter().map(|f| **f).collect();
        if crate::ablation::on(crate::ablation::Mechanism::CurvedCuts)
            && let Some(k) = crate::kinematic::classify_kinematic(&piece, tol)
            && matches!(k, crate::kinematic::KinematicSurface::Spherical { .. } | crate::kinematic::KinematicSurface::Conical { .. })
            && let Some(vol) = piece_volume(&piece).map(f64::abs)
        {
            curved.push(crate::recognize::CurvedCut { surface: k, volume: vol });
            continue;
        }
        // RM-033 (roadmap 11.3): a mixed piece no slab or curved fit explains is split into cells
        // at its own face levels (see [`split_cells`]), and each cell is read on its own — a
        // straight cut, slabs, or a curved removal volume.
        if crate::ablation::on(crate::ablation::Mechanism::Cells)
            && let Some((found_cuts, found_curved)) = split_explain(&facets, size, tol, cx, &cuts)
        {
            cuts.extend(found_cuts);
            curved.extend(found_curved);
            continue;
        }
        let Some(volume) = needle_box(&facets, tol).or_else(|| slit_sheet(&facets, tol)) else {
            // Roadmap 11.9 (RM-041) measurement: record every piece no reader explains, not
            // only the first, then refuse as before.
            if super::dispatch::recording() {
                unexplained.push(as_world(&facets));
                continue;
            }
            return Err(super::INSIDE);
        };
        held += volume;
        if held > NOISE_SHARE * cx.volume.abs() {
            if super::dispatch::recording() {
                unexplained.push(as_world(&facets));
                continue;
            }
            return Err(super::INSIDE);
        }
        noise.extend(facets.iter().map(|(t, _)| *t));
    }
    if !unexplained.is_empty() {
        super::dispatch::record(unexplained);
        return Err(super::INSIDE);
    }
    merge_same_axis(&mut cuts, tol);
    cuts.sort_by(|a, b| {
        a.axis.index().cmp(&b.axis.index()).then(a.from.total_cmp(&b.from)).then(corner(&a.outline).total_cmp(&corner(&b.outline)))
    });
    // Cuts along one axis must not overlap where their outlines do; cuts along two or three axes
    // may (a window through the part along X crossing one along Y): the volume takes each
    // crossing back by inclusion-exclusion (`CombinedSpec::volume`).
    let boxes: Vec<(Vec3, Vec3)> = cuts.iter().map(world_box).collect();
    let meet = |i: usize, j: usize| (0..3).all(|k| boxes[i].1[k].min(boxes[j].1[k]) - boxes[i].0[k].max(boxes[j].0[k]) > tol);
    for (i, a) in cuts.iter().enumerate() {
        for (j, b) in cuts.iter().enumerate().skip(i + 1) {
            // Boxes on one axis can overlap where the outlines do not (pockets round a hub).
            let apart = a.axis == b.axis && !outlines_overlap(a, b, tol);
            let crossing = a.axis != b.axis;
            if !apart && !crossing && meet(i, j) {
                return Err(Reason::new("reason.combined.cuts_overlap"));
            }
        }
    }
    Ok((cuts, curved, noise))
}

/// The signed volume the piece's surface encloses when closed at its rim: the signed volume of
/// its triangles plus a fan from each rim loop to that loop's centroid. Positive when the
/// facets face out of the enclosed solid (the piece bounds material — a boss, not a removal),
/// negative when they face into it (a removal volume). `None` when the rim does not close into
/// loops (a corner joining other than two rim edges).
fn piece_volume(facets: &[Facet]) -> Option<f64> {
    use crate::mesh::{cross, dot};
    use crate::surface::corner_key;
    use std::collections::HashMap;
    // Every directed edge once per facet, with its direction: an edge whose reverse is also
    // present is interior, the rest are the rim with the surface's own boundary orientation,
    // so the closing fan below winds consistently whatever direction the walk takes.
    type Edge = ([i64; 3], [i64; 3]);
    let mut counts: HashMap<Edge, usize> = HashMap::new();
    let mut directed: HashMap<Edge, Edge> = HashMap::new();
    let mut vol = 0.0;
    for (t, _) in facets {
        vol += dot(t[0], cross(t[1], t[2])) / 6.0;
        for k in 0..3 {
            let (a, b) = (corner_key(t[k]), corner_key(t[(k + 1) % 3]));
            let key = if a <= b { (a, b) } else { (b, a) };
            *counts.entry(key).or_insert(0) += 1;
            directed.entry(key).or_insert((a, b));
        }
    }
    // Walk the rim head to tail: it closes into loops only when every corner has exactly one
    // incoming and one outgoing rim edge. Each loop (a clipped cell has one per split plane) is
    // closed with a fan in its own boundary plane, to that loop's centroid.
    let mut next: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    let mut prev: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    for (key, n) in &counts {
        if n % 2 == 1 {
            let (a, b) = directed[key];
            if next.insert(a, b).is_some() || prev.insert(b, a).is_some() {
                return None;
            }
        }
    }
    if next.is_empty() || next.len() != prev.len() {
        return None;
    }
    let mut visited: std::collections::HashSet<[i64; 3]> = std::collections::HashSet::new();
    let mut walked = 0;
    // The piece's centroid, to orient each closing fan outward (its Newell normal away from it).
    let piece_centroid = {
        let mut acc = [0.0; 3];
        let mut n = 0.0;
        for (t, _) in facets {
            for p in t {
                acc = [acc[0] + p[0], acc[1] + p[1], acc[2] + p[2]];
                n += 1.0;
            }
        }
        acc.map(|c| c / n)
    };
    for &start in next.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut loop_pts: Vec<Vec3> = Vec::new();
        let mut at = start;
        loop {
            visited.insert(at);
            walked += 1;
            loop_pts.push([at[0] as f64 / 1e6, at[1] as f64 / 1e6, at[2] as f64 / 1e6]);
            let to = next[&at];
            if to == start {
                break;
            }
            at = to;
            if loop_pts.len() > next.len() {
                return None;
            }
        }
        let centroid = [
            loop_pts.iter().map(|p| p[0]).sum::<f64>() / loop_pts.len() as f64,
            loop_pts.iter().map(|p| p[1]).sum::<f64>() / loop_pts.len() as f64,
            loop_pts.iter().map(|p| p[2]).sum::<f64>() / loop_pts.len() as f64,
        ];
        // Newell normal of the loop as walked; reverse it when the fan would close inward.
        let mut newell = [0.0; 3];
        for k in 0..loop_pts.len() {
            let (a, b) = (loop_pts[k], loop_pts[(k + 1) % loop_pts.len()]);
            newell[0] += (a[1] - b[1]) * (a[2] + b[2]);
            newell[1] += (a[2] - b[2]) * (a[0] + b[0]);
            newell[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let away = crate::mesh::sub(centroid, piece_centroid);
        if dot(newell, away) < 0.0 {
            loop_pts.reverse();
        }
        for k in 0..loop_pts.len() {
            let (a, b) = (loop_pts[k], loop_pts[(k + 1) % loop_pts.len()]);
            vol += dot(centroid, cross(a, b)) / 6.0;
        }
    }
    if walked != next.len() {
        return None;
    }
    Some(vol)
}

/// Whether the piece is export noise: a needle, across its longest extent narrower than
/// [`NOISE_WIDTH`] tolerances (the geometric mean of its box's two shorter extents), neither of
/// them more than [`NOISE_SPREAD`] times that (a flat strip of wall is no needle) — a whisker of
/// a tenth of a millimetre an exporter left in a wall, a sliver of degenerate facets. Its box's
/// volume with it.
fn needle_box(facets: &[&Facet], tol: f64) -> Option<f64> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (t, _) in facets {
        for p in t {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let mut extent = [0, 1, 2].map(|k| hi[k] - lo[k]);
    extent.sort_by(f64::total_cmp);
    ((extent[0] * extent[1]).sqrt() <= NOISE_WIDTH * tol && extent[1] <= NOISE_SPREAD * NOISE_WIDTH * tol)
        .then(|| extent[0] * extent[1] * extent[2])
}

/// Whether the piece is a slit of no width: facets all across one direction, lying within `tol`
/// of one plane, as much area facing one way as the other (two faces back to back, where an
/// exporter left two touching bodies unmerged). It holds no material to cut; its volume is at
/// most half its area times its thickness.
fn slit_sheet(facets: &[&Facet], tol: f64) -> Option<f64> {
    let (_, d) = facets.first()?;
    let (mut lo, mut hi, mut up, mut down) = (f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0);
    for (t, n) in facets {
        let c = dot(*n, *d);
        if c.abs() < 1.0 - 1e-6 {
            return None;
        }
        for p in t {
            lo = lo.min(dot(*p, *d));
            hi = hi.max(dot(*p, *d));
        }
        let area = length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
        if c > 0.0 { up += area } else { down += area }
    }
    let total = up + down;
    (hi - lo <= tol && up > 0.0 && down > 0.0 && (up - down).abs() <= 0.01 * total).then_some(total / 2.0 * (hi - lo))
}

/// The piece less the folds in its flat faces, and the folds: where a face's boundary runs along a curve, an
/// exporter's fan can fold back over it in slivers facing the other way, lying in the face's
/// plane and covered by it. A plane's facets facing one way are folds when they hold at most
/// [`FOLD_SHARE`] of the area facing the other way and each is a sliver at most
/// [`NOISE_WIDTH`] tolerances high with its centroid on a facet facing the other way: they hold
/// no area of the face's own, while read as ends they would put a ceiling into a floor.
fn drop_folds(facets: Vec<&Facet>, tol: f64) -> (Vec<&Facet>, Vec<&Facet>) {
    // The planes: a normal, an offset along it, the area facing it and against it.
    let mut planes: Vec<(Vec3, f64, f64, f64)> = Vec::new();
    let mut of: Vec<(usize, bool)> = Vec::with_capacity(facets.len());
    for (t, n) in &facets {
        let area = length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
        let found =
            planes.iter().position(|(m, d, _, _)| dot(*n, *m).abs() >= 1.0 - 1e-6 && t.iter().all(|p| (dot(*p, *m) - d).abs() <= tol));
        let i = found.unwrap_or_else(|| {
            planes.push((*n, dot(t[0], *n), 0.0, 0.0));
            planes.len() - 1
        });
        let along = dot(*n, planes[i].0) > 0.0;
        if along {
            planes[i].2 += area;
        } else {
            planes[i].3 += area;
        }
        of.push((i, along));
    }
    let folds: Vec<Option<bool>> = planes
        .iter()
        .map(|&(_, _, along, against)| {
            if against > 0.0 && against <= FOLD_SHARE * along {
                Some(false)
            } else if along > 0.0 && along <= FOLD_SHARE * against {
                Some(true)
            } else {
                None
            }
        })
        .collect();
    let sliver = |t: &[Vec3; 3]| {
        let longest = (0..3).map(|k| length(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f64::max);
        longest > 0.0 && length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / longest <= NOISE_WIDTH * tol
    };
    // Whether the facet's centroid lies on a facet of the same plane facing the other way: a fold
    // lies over the face it folds back on, a ledge beside it does not.
    let covered = |t: &[Vec3; 3], i: usize, along: bool| {
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        facets.iter().zip(&of).any(|((u, n), &(j, other))| {
            j == i && other != along && {
                // Each edge's side of the centroid against the facet's own normal.
                (0..3).all(|k| dot(cross(sub(u[(k + 1) % 3], u[k]), sub(c, u[k])), *n) >= 0.0)
            }
        })
    };
    // A plane's folds go only when every one of them is a sliver lying over the face.
    let mut clean = vec![true; planes.len()];
    for ((t, _), &(i, along)) in facets.iter().zip(&of) {
        if folds[i] == Some(along) && !(sliver(t) && covered(t, i, along)) {
            clean[i] = false;
        }
    }
    let (kept, dropped): (Vec<_>, Vec<_>) =
        facets.into_iter().zip(of).partition(|(_, (i, along))| !(clean[*i] && folds[*i] == Some(*along)));
    (kept.into_iter().map(|(f, _)| f).collect(), dropped.into_iter().map(|(f, _)| f).collect())
}

/// The share of a plane's area facing one way its folds facing the other may hold (see
/// [`drop_folds`]).
const FOLD_SHARE: f64 = 0.01;

/// How much of the cut `b`'s removal area (outline less islands) lies outside `a`'s, in mm².
fn area_outside(b: &Cut, a: &Cut) -> f64 {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let rings = |c: &Cut| -> Vec<Vec<P2>> { std::iter::once(c.outline.clone()).chain(c.islands.iter().cloned()).collect() };
    let left: Vec<Vec<Vec<P2>>> = rings(b).overlay(&rings(a), OverlayRule::Difference, FillRule::EvenOdd);
    left.iter()
        .map(|shape| shape.iter().enumerate().map(|(k, r)| if k == 0 { area2(r).abs() } else { -area2(r).abs() }).sum::<f64>() / 2.0)
        .sum()
}

/// Whether the cut `b`'s removal area lies within `a`'s (up to a skin of `tol` round `b`), and
/// is more than that skin itself (a sliver lies within anything).
fn within_cut(b: &Cut, a: &Cut, tol: f64) -> bool {
    let perimeter: f64 = (0..b.outline.len())
        .map(|i| {
            let (p, q) = (b.outline[i], b.outline[(i + 1) % b.outline.len()]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .sum();
    let area = area2(&b.outline).abs() / 2.0 - b.islands.iter().map(|r| area2(r).abs() / 2.0).sum::<f64>();
    let skin = 2.0 * tol * perimeter;
    area > 2.0 * skin && area_outside(b, a) <= skin
}

/// The cuts along the longest of the axes the piece is a cut along, the first on a tie. Only
/// cuts spanning the whole piece along their axis: a wall running on past the cut's span (out
/// through a face the outlines bound) is some other cut's.
fn best_cut(facets: &[&Facet], size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let bounded = |found: &Vec<Cut>| {
        let b = found[0].axis.index();
        let from = found.iter().map(|c| c.from).fold(f64::INFINITY, f64::min);
        let to = found.iter().map(|c| c.to).fold(f64::NEG_INFINITY, f64::max);
        facets.iter().all(|(t, _)| t.iter().all(|p| p[b] >= from - tol && p[b] <= to + tol))
    };
    [Axis::X, Axis::Y, Axis::Z].into_iter().filter_map(|axis| cut_along(facets, axis, size, tol, cx).filter(bounded)).fold(
        None,
        |best: Option<Vec<Cut>>, cut| {
            if best.as_ref().is_none_or(|b| cut[0].to - cut[0].from > b[0].to - b[0].from + tol) { Some(cut) } else { best }
        },
    )
}

/// Whether the piece is ends alone along `axis`, all facing up it (`Some(true)`) or down it
/// (`Some(false)`): its cut runs on to the box's face it faces away from, as nothing of its own
/// bounds it. Another such piece facing back may (see [`meet_open_runs`]).
fn open_run(facets: &[&Facet], axis: Axis) -> Option<bool> {
    let b = axis.index();
    let up = facets.first().map(|(_, n)| n[b] > 0.0)?;
    facets.iter().all(|(_, n)| n[b].abs() >= 1.0 - PARALLEL && (n[b] > 0.0) == up).then_some(up)
}

/// Two open runs along one axis that face each other (roadmap 11.3): a piece of ends alone facing
/// down the axis runs on to the box's near face, one facing up it to the far face (see
/// [`find_cuts`]). Where their outlines nest and the runs pass each other, they are the two ends
/// of one blind removal volume whose walls another stage took (the curved roof of a horizontal
/// round slot or groove, set aside as a curved wall): each stops at the other's end, and where
/// both outlines are the same, the volume's outline holds both ends' silhouettes (each end is
/// meshed on its own, its rim's corners a little apart from the other's).
fn meet_open_runs(cuts: &mut [Cut], open: &[(usize, Option<bool>)], size: Vec3, tol: f64) {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    // `i` faces down the axis (runs to its near face, its end at `to`), `j` faces up it (runs to
    // the far face, its end at `from`), the runs pass each other and the outlines nest.
    let fits = |i: usize, j: usize| {
        let (x, y) = (&cuts[i], &cuts[j]);
        let b = x.axis.index();
        x.axis == y.axis
            && x.from <= tol
            && y.to >= size[b] - tol
            && y.from < x.to - tol
            && (within_cut(x, y, tol) || within_cut(y, x, tol))
    };
    let downs: Vec<usize> = open.iter().filter(|(_, o)| *o == Some(false)).map(|&(i, _)| i).collect();
    let ups: Vec<usize> = open.iter().filter(|(_, o)| *o == Some(true)).map(|&(j, _)| j).collect();
    // Each end meets only the nearest end facing back (two slots on one axis, one behind the
    // other, are two volumes, whatever order their pieces come in), and only when that end's
    // nearest is this one's level too. Decided on the runs as read, before any is changed.
    let nearest_up = |i: usize| ups.iter().filter(|&&j| fits(i, j)).map(|&j| cuts[j].from).fold(f64::NEG_INFINITY, f64::max);
    let nearest_down = |j: usize| downs.iter().filter(|&&i| fits(i, j)).map(|&i| cuts[i].to).fold(f64::INFINITY, f64::min);
    let pairs: Vec<(usize, usize)> = downs
        .iter()
        .flat_map(|&i| ups.iter().map(move |&j| (i, j)))
        .filter(|&(i, j)| fits(i, j) && (cuts[j].from - nearest_up(i)).abs() <= tol && (cuts[i].to - nearest_down(j)).abs() <= tol)
        .collect();
    for (i, j) in pairs {
        let (x, y) = (&cuts[i], &cuts[j]);
        let (from, to) = (y.from, x.to);
        // Two ends of one volume, each meshed on its own: its outline holds both silhouettes.
        if x.islands.is_empty() && y.islands.is_empty() && within_cut(x, y, tol) && within_cut(y, x, tol) {
            let union: Vec<Vec<Vec<P2>>> = vec![x.outline.clone()].overlay(&vec![y.outline.clone()], OverlayRule::Union, FillRule::EvenOdd);
            if let [shape] = &union[..]
                && let [ring] = &shape[..]
            {
                let mut ring: Vec<P2> = silhouette::drop_collinear(ring.clone(), tol).into_iter().map(|p| p.map(snap_mm)).collect();
                if area2(&ring) < 0.0 {
                    ring.reverse();
                }
                if ring.len() >= 3 {
                    cuts[i].outline.clone_from(&ring);
                    cuts[j].outline = ring;
                }
            }
        }
        cuts[i].from = from;
        cuts[j].to = to;
    }
}

/// Whether two cuts leave the same islands standing (roadmap 11.3): same count, each ring the
/// same, whatever order they were read in. Cuts with different islands are no two readings of
/// one removal volume — one carries a boss the other spans past — so they never merge.
fn same_islands(a: &[Vec<P2>], b: &[Vec<P2>], tol: f64) -> bool {
    let by_corner = |r: &Vec<P2>| corner(r);
    let mut a: Vec<&Vec<P2>> = a.iter().collect();
    let mut b: Vec<&Vec<P2>> = b.iter().collect();
    a.sort_by(|x, y| by_corner(x).total_cmp(&by_corner(y)));
    b.sort_by(|x, y| by_corner(x).total_cmp(&by_corner(y)));
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| same_ring(x, y, tol))
}

/// Cuts along one axis that the pieces read twice or nested (roadmap 11.3): two pieces of one
/// removal volume read as one cut each (a slot's two walls), or a deeper pocket inside a wider
/// one from the same face. Where one cut's area lies within the other's, the union of the two
/// prisms is the wider cut over its span plus the narrower one over the rest of its own: the
/// narrower is dropped when its span lies within the wider's, else trimmed to the part beyond
/// it; two cuts with the same area are one over both spans. Cuts leaving different islands never
/// merge (see [`same_islands`]): a boss standing in one slab of the volume is no part of another.
fn merge_same_axis(cuts: &mut Vec<Cut>, tol: f64) {
    let mut changed = true;
    let mut rounds = 0;
    while changed && rounds < 64 {
        changed = false;
        rounds += 1;
        'pairs: for i in 0..cuts.len() {
            for j in 0..cuts.len() {
                if i == j || cuts[i].axis != cuts[j].axis || !same_islands(&cuts[i].islands, &cuts[j].islands, tol) {
                    continue;
                }
                let (a, b) = (&cuts[i], &cuts[j]);
                // Spans that overlap, `b`'s area within `a`'s.
                if a.to.min(b.to) - a.from.max(b.from) <= tol || !within_cut(b, a, tol) {
                    continue;
                }
                let same = within_cut(a, b, tol);
                if !same && !outlines_overlap(a, b, tol) {
                    continue;
                }
                if same {
                    let (from, to) = (a.from.min(b.from), a.to.max(b.to));
                    cuts[i].from = from;
                    cuts[i].to = to;
                    cuts.remove(j);
                    changed = true;
                    break 'pairs;
                }
                if b.from >= a.from - tol && b.to <= a.to + tol {
                    cuts.remove(j);
                } else if b.from >= a.from - tol {
                    cuts[j].from = a.to;
                } else if b.to <= a.to + tol {
                    cuts[j].to = a.from;
                } else {
                    continue;
                }
                changed = true;
                break 'pairs;
            }
        }
    }
}

/// Whether two cuts' outlines share more than their sides: a corner of one lies inside the other
/// (farther than `tol` from its sides, and out of its islands), or their sides cross.
fn outlines_overlap(a: &Cut, b: &Cut, tol: f64) -> bool {
    let deep = |r: &[P2], p: P2| {
        let k = r.len();
        inside_or_on(r, p, 0.0) && (0..k).all(|i| segment_distance(p, r[i], r[(i + 1) % k]) > tol)
    };
    let within = |c: &Cut, p: P2| deep(&c.outline, p) && !c.islands.iter().any(|i| inside_or_on(i, p, tol));
    let side = |o: P2, p: P2, q: P2| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let cross = |p: P2, q: P2, r: P2, s: P2| {
        let len = |u: P2, v: P2| (v[0] - u[0]).hypot(v[1] - u[1]).max(f64::MIN_POSITIVE);
        let (d1, d2) = (side(p, q, r) / len(p, q), side(p, q, s) / len(p, q));
        let (d3, d4) = (side(r, s, p) / len(r, s), side(r, s, q) / len(r, s));
        d1 * d2 < 0.0 && d1.abs().min(d2.abs()) > tol && d3 * d4 < 0.0 && d3.abs().min(d4.abs()) > tol
    };
    let rings = |c: &Cut| -> Vec<Vec<P2>> { std::iter::once(c.outline.clone()).chain(c.islands.iter().cloned()).collect() };
    let crossing = rings(a).iter().any(|r| {
        rings(b).iter().any(|s| (0..r.len()).any(|i| (0..s.len()).any(|j| cross(r[i], r[(i + 1) % r.len()], s[j], s[(j + 1) % s.len()]))))
    });
    a.outline.iter().any(|&p| within(b, p)) || b.outline.iter().any(|&p| within(a, p)) || crossing
}

/// The cut's lowest corner's coordinates summed, to order cuts on one axis and floor.
fn corner(outline: &[P2]) -> f64 {
    outline.iter().map(|p| p[0] + p[1]).fold(f64::INFINITY, f64::min)
}

/// The cut's bounding box in world coordinates (the part's box's corner at the origin).
fn world_box(cut: &Cut) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
    for (k, &world) in cut.axis.profile_axes().iter().enumerate() {
        let sign = cut.axis.profile_sign(k);
        let values = cut.outline.iter().map(|p| sign * p[k]);
        lo[world] = values.clone().fold(f64::INFINITY, f64::min);
        hi[world] = values.fold(f64::NEG_INFINITY, f64::max);
    }
    (lo[cut.axis.index()], hi[cut.axis.index()]) = (cut.from, cut.to);
    (lo, hi)
}

/// The facets grouped into pieces that touch: sharing a corner, or one's corner on the other's
/// side (an exporter splits a wall where the floor's corners are).
/// The pieces' first pass (see [`read_pieces`]): its cuts, the pieces left for the rest, the
/// folds dropped as noise, and, per cut, whether its piece was ends alone facing up its axis
/// (`Some(true)`: the cut runs on to the box's far face) or down it (`Some(false)`: to its near
/// face).
type PiecesRead<'a> = (Vec<Cut>, Vec<Vec<&'a Facet>>, Vec<[Vec3; 3]>, Vec<(usize, Option<bool>)>);

/// Each piece read on its own: the straight cut that explains it or the piece left for the rest
/// (see [`find_cuts`]), with the folds every piece dropped as noise and its cuts' open runs.
fn read_pieces<'a>(inside: &'a [Facet], size: Vec3, tol: f64, cx: &Context) -> PiecesRead<'a> {
    let mut cuts = Vec::new();
    let mut rest: Vec<Vec<&Facet>> = Vec::new();
    let mut noise: Vec<[Vec3; 3]> = Vec::new();
    let mut open_runs: Vec<(usize, Option<bool>)> = Vec::new();
    for piece in pieces(inside, tol) {
        let (facets, folds) = drop_folds(piece.iter().map(|&i| &inside[i]).collect(), tol);
        noise.extend(folds.iter().map(|(t, _)| *t));
        // Roadmap 11.3 (#326): a piece whose closed signed volume is positive bounds material,
        // not removal (a boss or pad standing in a cut's volume) — no straight cut reads it, so
        // it goes to the rest for [`absorb_boss`] instead of being misread as a removal.
        let best = best_cut(&facets, size, tol, cx);
        if let Some(found) = &best {
            let open = open_run(&facets, found[0].axis);
            open_runs.extend((cuts.len()..cuts.len() + found.len()).map(|i| (i, open)));
        }
        match best {
            Some(found) => cuts.extend(found),
            None => rest.push(facets),
        }
    }
    (cuts, rest, noise, open_runs)
}

/// The whole inside read as slabs with the bands' boxes off the material (roadmap 11.3): the
/// fewest cuts over the axes, `None` when no axis explains it or no band was set aside. The
/// treatment a cut's rim carries splits the inside into pieces that touch only through the band
/// set aside before (a pocket's walls and its floor): each piece read on its own nests the cut
/// (a channel over a floor slab), while the whole inside reads as the one cut the treatment
/// belongs to.
fn whole_inside(inside: &[Facet], size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    if cx.band_boxes.is_empty() {
        return None;
    }
    let all: Vec<&Facet> = inside.iter().collect();
    let mut banded = cx.clone();
    banded.bands_off_material = true;
    [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .filter(|_| crate::ablation::on(crate::ablation::Mechanism::Slabs))
        .filter_map(|axis| slabs(&all, axis, size, tol, &banded, &[]))
        .fold(None, |best: Option<Vec<Cut>>, cut| if best.as_ref().is_none_or(|b| cut.len() < b.len()) { Some(cut) } else { best })
}

/// Roadmap 11.3 (#326): absorb a boss piece into the cut it stands in (see [`boss_island`]):
/// the cut splits along its axis at the piece's ends and the piece's footprint becomes an
/// island of the slab it spans. `false` when the piece is no such boss.
fn absorb_boss(facets: &[&Facet], tol: f64, cuts: &mut Vec<Cut>) -> bool {
    let Some((ci, ring, lo, hi)) = boss_island(facets, tol, cuts) else { return false };
    let c = cuts[ci].clone();
    let mut parts: Vec<Cut> = Vec::new();
    if lo > c.from + tol {
        parts.push(Cut { from: c.from, to: lo, ..c.clone() });
    }
    let mut islands = c.islands.clone();
    islands.push(ring);
    parts.push(Cut { from: lo.max(c.from), to: hi.min(c.to), islands, ..c.clone() });
    if hi < c.to - tol {
        parts.push(Cut { from: hi, to: c.to, ..c.clone() });
    }
    cuts.remove(ci);
    cuts.extend(parts);
    true
}

/// Roadmap 11.3 (#326): a rest piece that bounds material, not removal, standing inside one of
/// the `cuts` found so far. Returns the cut's index, the piece's footprint (its walls' silhouette
/// in the cut's profile coordinates, counter-clockwise) and the piece's span along the cut's
/// axis — `None` when the piece is no such boss: its closed signed volume must be positive (its
/// facets face out of the solid), it must lie within one cut's span and strictly inside its
/// outline (out of its islands), its walls parallel to the cut's axis with one footprint ring,
/// and its ends flat along the axis at the span's levels.
fn boss_island(facets: &[&Facet], tol: f64, cuts: &[Cut]) -> Option<(usize, Vec<P2>, f64, f64)> {
    let piece: Vec<Facet> = facets.iter().map(|f| **f).collect();
    if piece_volume(&piece)? <= 0.0 {
        return None;
    }
    for (ci, c) in cuts.iter().enumerate() {
        let b = c.axis.index();
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut ends: Vec<[P2; 3]> = Vec::new();
        let mut has_wall = false;
        let mut ends_ok = true;
        for (t, n) in &piece {
            for p in t {
                lo = lo.min(p[b]);
                hi = hi.max(p[b]);
            }
            if n[b].abs() >= 1.0 - PARALLEL {
                // An end of the boss: flat along the axis, at the span's level. Its silhouette is
                // the footprint the island carries.
                if !t.iter().all(|p| (p[b] - lo).abs() <= tol || (p[b] - hi).abs() <= tol) {
                    ends_ok = false;
                    break;
                }
                ends.push(t.map(|p| {
                    let q = c.axis.rotate(p);
                    [q[0], q[1]]
                }));
            } else if n[b].abs() < PARALLEL {
                has_wall = true;
            }
        }
        if !ends_ok || ends.is_empty() || !has_wall || hi - lo <= tol || lo < c.from - tol || hi > c.to + tol {
            continue;
        }
        // The footprint must lie strictly inside the cut's outline, out of its islands.
        let deep = |r: &[P2], p: P2| inside_or_on(r, p, 0.0) && (0..r.len()).all(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) > tol);
        let inside_cut = |p: P2| deep(&c.outline, p) && !c.islands.iter().any(|i| inside_or_on(i, p, tol));
        let Ok(rings) = silhouette::loops(ends, tol) else { continue };
        if rings.len() != 1 {
            continue;
        }
        let mut ring = silhouette::drop_collinear(rings.into_iter().next()?, tol);
        if area2(&ring) < 0.0 {
            ring.reverse();
        }
        let perimeter: f64 =
            (0..ring.len()).map(|i| (ring[(i + 1) % ring.len()][0] - ring[i][0]).hypot(ring[(i + 1) % ring.len()][1] - ring[i][1])).sum();
        if ring.len() < 3 || area2(&ring) <= 10.0 * tol * perimeter {
            continue;
        }
        if !ring.iter().all(|&p| inside_cut(p)) {
            continue;
        }
        ring = ring.into_iter().map(|p| p.map(snap_mm)).collect();
        return Some((ci, ring, lo, hi));
    }
    None
}

fn pieces(facets: &[Facet], tol: f64) -> Vec<Vec<usize>> {
    let n = facets.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let near = |p: &Vec3, a: &Vec3, b: &Vec3| {
        let d = crate::mesh::sub(*b, *a);
        let len2 = crate::mesh::dot(d, d);
        let t = if len2 > 0.0 { (crate::mesh::dot(crate::mesh::sub(*p, *a), d) / len2).clamp(0.0, 1.0) } else { 0.0 };
        crate::mesh::length(crate::mesh::sub(*p, [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]])) <= tol
    };
    let touch = |s: &[Vec3; 3], t: &[Vec3; 3]| s.iter().any(|p| (0..3).any(|i| near(p, &t[i], &t[(i + 1) % 3])));
    for i in 0..n {
        for j in i + 1..n {
            if touch(&facets[i].0, &facets[j].0) || touch(&facets[j].0, &facets[i].0) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().collect()
}

/// The root of `i`'s set in the union-find forest `parent`, its path halved on the way.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The piece split into cells by planes at its own face levels along the axis with the most of
/// them (the levels of every corner along the axis, thinned like the slabs'): each facet joins the
/// cell its centroid along the axis falls into, so a wall spanning several cells is read in each.
/// `None` when no axis gives between 2 and [`MAX_CELLS`] cells or fewer than two cells are filled —
/// then the piece is no decomposition worth reading back.
/// The fragments of a split piece, each with its cell, the cells' level spans, and the split axis.
type Split = (usize, Vec<Facet>, Vec<usize>, Vec<(f64, f64)>);

/// The piece split into cells by planes at its own face levels along the axis with the coarsest
/// split (the levels of the end facets' corners along the axis, thinned like the slabs'). Every
/// facet is clipped at the split planes (see [`clip_at_plane`]), so a wall spanning several
/// cells is read in each of them, trimmed to the cell's interval; each fragment joins the cell its
/// centroid falls into. Returns the fragments, each fragment's cell, and the cells' level spans.
/// `None` when no axis gives between 2 and [`MAX_CELLS`] cells or fewer than two cells are filled.
fn split_cells(facets: &[&Facet], tol: f64) -> Option<Split> {
    // The piece's own face planes along the axis: the corners of the facets facing along it.
    let levels_of = |b: usize| {
        let mut lv: Vec<f64> =
            facets.iter().filter(|(_, n)| n[b].abs() >= 1.0 - PARALLEL).flat_map(|(t, _)| t.iter().map(|p| p[b])).collect();
        lv.sort_by(f64::total_cmp);
        lv.dedup_by(|x, y| *x - *y <= LEVEL_GAP * tol);
        lv
    };
    let mut best: Option<(usize, Vec<f64>, usize)> = None;
    for axis in Axis::ALL {
        let lv = levels_of(axis.index());
        let cells = lv.len().saturating_sub(1);
        // The coarsest split wins: the piece's own face planes, not the tessellation's rows.
        if (2..=MAX_CELLS).contains(&cells) && best.as_ref().is_none_or(|&(_, _, n)| cells < n) {
            best = Some((axis.index(), lv, cells));
        }
    }
    let (b, levels, _) = best?;
    // Clip every facet at the split planes; the fragments keep the facet's normal.
    let mut frags: Vec<Facet> = Vec::new();
    for (t, n) in facets {
        let mut side = vec![*t];
        for &level in &levels[1..levels.len() - 1] {
            let mut next = Vec::new();
            for tri in side {
                next.extend(clip_at_plane(tri, b, level));
            }
            side = next;
        }
        frags.extend(side.into_iter().map(|t| (t, *n)));
    }
    let bounds: Vec<(f64, f64)> = levels.windows(2).map(|w| (w[0], w[1])).collect();
    let mut cell_of = Vec::with_capacity(frags.len());
    let mut filled = vec![false; bounds.len()];
    for f in &frags {
        let mid = f.0.iter().map(|p| p[b]).sum::<f64>() / 3.0;
        // A fragment lying in one split plane joins the cell on its normal's side; any other
        // joins the cell whose level span holds its centroid, clamped to the first/last cell.
        let on_plane = levels.iter().position(|&l| f.0.iter().all(|p| (p[b] - l).abs() <= 1e-9));
        let mut k = bounds.len() - 1;
        if let Some(at) = on_plane {
            k = if f.1[b] >= 0.0 { at.min(bounds.len() - 1) } else { at.saturating_sub(1) };
        } else {
            for (w, span) in bounds.iter().enumerate() {
                if mid < span.1 {
                    k = w;
                    break;
                }
            }
        }
        filled[k] = true;
        cell_of.push(k);
    }
    (filled.iter().filter(|&&f| f).count() >= 2).then_some((b, frags, cell_of, bounds))
}

/// Clip the triangle at the plane `p[b] = level`: the part on each side as triangles (a crossing
/// triangle becomes a triangle and a quad, fanned from the polygon's first corner).
fn clip_at_plane(tri: [Vec3; 3], b: usize, level: f64) -> Vec<[Vec3; 3]> {
    let eps = 1e-9;
    let d = [tri[0][b] - level, tri[1][b] - level, tri[2][b] - level];
    // Vertices on the plane join both sides' polygons, so a triangle ending at the plane keeps
    // its boundary vertex in each fragment; a triangle lying wholly in the plane is emitted once.
    let coplanar = d.iter().all(|x| x.abs() <= eps);
    let side = |keep_pos: bool| -> Vec<Vec3> {
        let mut poly = Vec::with_capacity(4);
        for i in 0..3 {
            let (a, da) = (tri[i], d[i]);
            let (c, dc) = (tri[(i + 1) % 3], d[(i + 1) % 3]);
            let keep = |x: f64| if keep_pos { x >= -eps } else { x <= eps };
            if keep(da) {
                poly.push(a);
            }
            if (da > eps && dc < -eps) || (da < -eps && dc > eps) {
                let t = da / (da - dc);
                poly.push([a[0] + t * (c[0] - a[0]), a[1] + t * (c[1] - a[1]), a[2] + t * (c[2] - a[2])]);
            }
        }
        poly
    };
    let mut out = Vec::new();
    let sides = if coplanar { 1 } else { 2 };
    for keep_pos in [true, false].into_iter().take(sides) {
        let poly = side(keep_pos);
        if poly.len() < 3 {
            continue;
        }
        // Fan from the first corner; drop zero-area slivers left on the plane.
        for k in 1..poly.len() - 1 {
            let t = [poly[0], poly[k], poly[k + 1]];
            let area2 = crate::mesh::length(crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0])));
            if area2 > eps {
                out.push(t);
            }
        }
    }
    out
}

/// One cell of a split piece, as cuts along an axis or in slabs (against `known`), or as a curved
/// removal volume (spherical) — `None` when the cell is none of those.
/// A cell's level span along the split axis `b`.
#[derive(Clone, Copy)]
struct Span {
    b: usize,
    lo: f64,
    hi: f64,
}

fn explain_cell(
    cell: &[&Facet],
    known: &[Cut],
    size: Vec3,
    tol: f64,
    cx: &Context,
    span: Span,
) -> Option<(Vec<Cut>, Option<crate::recognize::CurvedCut>)> {
    let Span { b, lo, hi } = span;
    let best_cut = [Axis::X, Axis::Y, Axis::Z].into_iter().filter_map(|axis| cut_along(cell, axis, size, tol, cx)).fold(
        None,
        |best: Option<Vec<Cut>>, cut| {
            if best.as_ref().is_none_or(|b| cut[0].to - cut[0].from > b[0].to - b[0].from + tol) { Some(cut) } else { best }
        },
    );
    if let Some(found) = best_cut {
        return Some((found, None));
    }
    let best_slab = [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .filter(|_| crate::ablation::on(crate::ablation::Mechanism::Slabs))
        .filter_map(|axis| slabs(cell, axis, size, tol, cx, known))
        .fold(None, |best: Option<Vec<Cut>>, cut| if best.as_ref().is_none_or(|b| cut.len() < b.len()) { Some(cut) } else { best });
    if let Some(found) = best_slab {
        return Some((found, None));
    }
    let piece: Vec<Facet> = cell.iter().map(|f| **f).collect();
    if crate::ablation::on(crate::ablation::Mechanism::CurvedCuts)
        && let Some(k @ crate::kinematic::KinematicSurface::Spherical { centre, radius, .. }) =
            crate::kinematic::classify_kinematic(&piece, tol)
        && piece_volume(&piece).is_some()
    {
        // A sphere cut removes the whole ball, so the cell is only explained when the ball lies
        // within the cell's level span, or when the out-of-span part of the ball is proven to
        // remove no additional material (sampled against the part's material predicate): a ball
        // crossing into the neighbouring cell would remove its material too.
        let within = centre[b] - radius >= lo - tol && centre[b] + radius <= hi + tol;
        if within || !ball_span_has_material(centre, radius, b, lo, hi, tol, cx) {
            // The removed volume is the ball's part within the cell's span (the rest is proven
            // to hold no material): an analytic spherical segment, exact under tessellation.
            let vol = spherical_slab_volume(centre, radius, b, lo, hi);
            return Some((Vec::new(), Some(crate::recognize::CurvedCut { surface: k, volume: vol })));
        }
    }
    None
}

/// The volume of the ball `centre`/`radius` within `[lo, hi]` along axis `b`: the closed-form
/// spherical segment between the two planes.
fn spherical_slab_volume(centre: Vec3, radius: f64, b: usize, lo: f64, hi: f64) -> f64 {
    let z0 = (lo - centre[b]).clamp(-radius, radius);
    let z1 = (hi - centre[b]).clamp(-radius, radius);
    if z1 <= z0 {
        return 0.0;
    }
    // V = pi * integral of (r^2 - z^2) dz from z0 to z1
    let f = |z: f64| z * radius * radius - z * z * z / 3.0;
    std::f64::consts::PI * (f(z1) - f(z0))
}

/// Whether the part's material meets the ball's portion outside `[lo, hi]` along axis `b`,
/// sampled on a grid over the ball's bounding box: if any sample is material, the sphere cut
/// would remove it.
fn ball_span_has_material(centre: Vec3, radius: f64, b: usize, lo: f64, hi: f64, tol: f64, cx: &Context) -> bool {
    let step = (2.0 * radius / 12.0).max(tol);
    let n = (2.0 * radius / step).ceil() as i64 + 1;
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let p = [centre[0] - radius + i as f64 * step, centre[1] - radius + j as f64 * step, centre[2] - radius + k as f64 * step];
                if crate::mesh::length(crate::mesh::sub(p, centre)) > radius {
                    continue;
                }
                if (p[b] < lo - tol || p[b] > hi + tol) && (cx.material)(p) {
                    return true;
                }
            }
        }
    }
    false
}

/// A mixed rest piece split into cells at its own face planes (see [`split_cells`]), each cell
/// read on its own — a straight cut, slabs, or a curved removal volume — and all of them
/// accepted: returns the cells' cuts and curved cuts, or `None` when any cell is unexplained or
/// its cuts leave the cell's level span.
fn split_explain(
    facets: &[&Facet],
    size: Vec3,
    tol: f64,
    cx: &Context,
    known_cuts: &[Cut],
) -> Option<(Vec<Cut>, Vec<crate::recognize::CurvedCut>)> {
    let (b, frags, cell_of, bounds) = split_cells(facets, tol)?;
    let mut cells: Vec<Vec<&Facet>> = vec![Vec::new(); bounds.len()];
    for (i, f) in frags.iter().enumerate() {
        cells[cell_of[i]].push(f);
    }
    let mut known = known_cuts.to_vec();
    let mut cell_cuts: Vec<Cut> = Vec::new();
    let mut cell_curved: Vec<crate::recognize::CurvedCut> = Vec::new();
    for (cell, &(lo, hi)) in cells.iter().zip(&bounds) {
        let (found, curved_cut) = explain_cell(cell, &known, size, tol, cx, Span { b, lo, hi })?;
        // The cell's cuts must stay within its level span along the split axis: directly when
        // the cut runs along it, through its outline's world extent when not.
        let in_span = |c: &Cut| {
            if c.axis.index() == b {
                c.from >= lo - tol && c.to <= hi + tol
            } else {
                let (mut a, mut z) = (f64::INFINITY, f64::NEG_INFINITY);
                for p in &c.outline {
                    let x = c.axis.rotate([p[0], p[1], 0.0])[b];
                    a = a.min(x);
                    z = z.max(x);
                }
                a >= lo - tol && z <= hi + tol
            }
        };
        if found.iter().any(|c| !in_span(c)) {
            return None;
        }
        known.extend(found.iter().cloned());
        cell_cuts.extend(found);
        cell_curved.extend(curved_cut);
    }
    Some((cell_cuts, cell_curved))
}

/// The piece as cuts along `axis`, if it is: its facets facing up the axis all in one plane (their
/// start) and those facing down it in another (their end), the others parallel to the axis. The
/// ends' silhouette is one outline, or, where it is not (the floor's parts meet only at corners,
/// as pockets between ribs that taper to a point), the outlines of the ends' parts that share
/// sides, one cut each, all with the same span.
fn cut_along(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    let b = axis.index();
    let (ends, walls): (Vec<&Facet>, Vec<&Facet>) = facets.iter().copied().partition(|(_, n)| n[b].abs() >= 1.0 - PARALLEL);
    if walls.iter().any(|(_, n)| n[b].abs() > PARALLEL) {
        return None;
    }
    if ends.is_empty() {
        let rings: Vec<&[P2]> = cx.rings.iter().filter(|(a, _)| *a == axis).flat_map(|(_, r)| r.iter().map(Vec::as_slice)).collect();
        return open_cut(&walls, axis, size, tol, material, &rings).map(|cut| vec![cut]);
    }
    // A terraced pocket (a counterbore, a ledge round a deeper pocket): its floors face one way
    // in several planes, and nothing faces back (it opens through the box's face). It is cut in
    // slabs from that face down: each from one floor's plane to the next, its outline the floors
    // at that plane and beyond seen along the axis. The slabs touch only face to face, and each
    // outline is the deeper part's whole, so floors of one plane meeting at corners stay one.
    for up in [true, false] {
        let mut levels: Vec<f64> = Vec::new();
        for (t, n) in &ends {
            if (n[b] > 0.0) == up && !levels.iter().any(|l| (l - t[0][b]).abs() <= tol) {
                levels.push(snap_mm(t[0][b]));
            }
        }
        if levels.len() > 1 && ends.iter().all(|(_, n)| (n[b] > 0.0) == up) {
            // From the face the pocket opens through inwards.
            levels.sort_by(|x, y| if up { y.total_cmp(x) } else { x.total_cmp(y) });
            let mut cuts = Vec::new();
            let mut start = if up { size[b] } else { 0.0 };
            for level in levels {
                let beyond: Vec<&Facet> =
                    ends.iter().copied().filter(|(t, _)| if up { t[0][b] <= level + tol } else { t[0][b] >= level - tol }).collect();
                let (from, to) = if up { (level, start) } else { (start, level) };
                cuts.extend(cut_span(&beyond, &walls, axis, from, to, tol, cx)?);
                start = level;
            }
            return covers(&cuts, tol, cx).then_some(cuts);
        }
    }
    // The plane the facets facing one way lie in, or the box's face where there are none.
    let plane = |up: bool, face: f64| -> Option<f64> {
        let mut at = ends.iter().filter(|(_, n)| (n[b] > 0.0) == up).flat_map(|(t, _)| t.iter().map(|p| p[b]));
        let Some(first) = at.next() else { return Some(face) };
        at.all(|v| (v - first).abs() <= tol).then_some(snap_mm(first))
    };
    let (from, to) = (plane(true, 0.0)?, plane(false, size[b])?);
    cut_span(&ends, &walls, axis, from, to, tol, cx).filter(|cuts| covers(cuts, tol, cx))
}

/// Whether the `cuts` read from a piece's floors leave no floor over material uncut: a floor triangulated in long fans across another feature's edge (a recess's floor
/// running on into a face the outlines bound) can give a cut a side that runs across its own
/// floor, leaving a sliver the mesh has not standing beside it. So along each side, a point
/// [`SLIVER`] outside it, half way through the cut, that lies under a face of the mesh at either
/// end of the cut (facing along its axis) must hold
/// nothing by the outlines, or material by the mesh too, or lie in another of the cuts. Such a
/// piece is read in slabs instead, whose outlines are the section of what the outlines hold and
/// the mesh does not. Where the mesh's section does not close, there is nothing to compare with,
/// and the cuts stand.
fn covers(cuts: &[Cut], tol: f64, cx: &Context) -> bool {
    let reach = SLIVER.max(10.0 * tol);
    cuts.iter().all(|c| {
        let h = f64::midpoint(c.from, c.to);
        // The mesh's faces at the cut's ends, facing along its axis: its floors and whatever
        // they run on into.
        let b = c.axis.index();
        let floors: Vec<[P2; 3]> = cx
            .triangles
            .iter()
            .map(|t| t.map(|p| [p[0] - cx.corner[0], p[1] - cx.corner[1], p[2] - cx.corner[2]]))
            .filter(|t| {
                let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
                let len = crate::mesh::length(n);
                len > 0.0 && n[b].abs() / len >= 1.0 - PARALLEL && [c.from, c.to].iter().any(|&l| t.iter().all(|p| (p[b] - l).abs() <= tol))
            })
            .map(|t| {
                t.map(|p| {
                    let r = c.axis.rotate(p);
                    [r[0], r[1]]
                })
            })
            .collect();
        let under_floor = |p: P2| {
            floors.iter().any(|t| {
                let s = |u: P2, v: P2| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
                let d = [s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0])];
                d.iter().all(|&x| x >= 0.0) || d.iter().all(|&x| x <= 0.0)
            })
        };
        let section = std::cell::OnceCell::new();
        let in_mesh = |p: P2| match section.get_or_init(|| mesh_section(cx.triangles, cx.corner, c.axis, h)) {
            Some(rings) => rings.iter().filter(|r| inside_ring(r, p)).count() % 2 == 1,
            None => true,
        };
        let in_cuts = |p: P2| cuts.iter().any(|o| o.axis == c.axis && inside_or_on(&o.outline, p, tol) && o.from <= h && o.to >= h);
        let k = c.outline.len();
        (0..k).all(|i| {
            let (a, b) = (c.outline[i], c.outline[(i + 1) % k]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len <= 2.0 * reach {
                return true;
            }
            // Outwards: the right of a counter-clockwise ring's side.
            let out = [(b[1] - a[1]) / len * reach, -(b[0] - a[0]) / len * reach];
            let steps = (len / reach).ceil().min(256.0);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)] // 2 to 256
            let count = steps as usize;
            (1..count).all(|j| {
                #[allow(clippy::cast_precision_loss)] // at most 256 steps
                let t = j as f64 / steps;
                let p = [a[0] + (b[0] - a[0]) * t + out[0], a[1] + (b[1] - a[1]) * t + out[1]];
                !under_floor(p) || !(cx.material)(c.axis.unrotate([p[0], p[1], h])) || in_cuts(p) || in_mesh(p)
            })
        })
    })
}

/// The cut (or cuts, see [`cut_along`]) along `axis` from `from` to `to` whose outline is the
/// silhouette of the `ends` seen along it, with the `walls` round it.
fn cut_span(ends: &[&Facet], walls: &[&Facet], axis: Axis, from: f64, to: f64, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    if to - from <= tol {
        return None;
    }
    let projected: Vec<[P2; 3]> = ends
        .iter()
        .map(|(t, _)| {
            t.map(|p| {
                let q = axis.rotate(p);
                [q[0], q[1]]
            })
        })
        .collect();
    let rotated: Vec<[Vec3; 3]> = walls.iter().map(|(t, _)| t.map(|p| axis.rotate(p))).collect();
    // Whether the outlines hold material just inside the (counter-clockwise) ring, half way up
    // the cut: a little left of its longest side's middle.
    let held = |r: &[P2]| {
        let k = r.len();
        let Some(i) = (0..k).max_by(|&i, &j| {
            let len = |i: usize| (r[(i + 1) % k][0] - r[i][0]).hypot(r[(i + 1) % k][1] - r[i][1]);
            len(i).total_cmp(&len(j))
        }) else {
            return false;
        };
        let (a, c) = (r[i], r[(i + 1) % k]);
        let len = (c[0] - a[0]).hypot(c[1] - a[1]);
        if len <= 20.0 * tol {
            return false;
        }
        let step = 10.0 * tol / len;
        let p = [f64::midpoint(a[0], c[0]) - (c[1] - a[1]) * step, f64::midpoint(a[1], c[1]) + (c[0] - a[0]) * step];
        material(axis.unrotate([p[0], p[1], f64::midpoint(from, to)]))
    };
    let cut = |rings: Vec<Vec<P2>>| -> Option<Cut> {
        // One outline; openings through its floor (where a hole goes on down from it, as under a
        // nut trap) are another feature's, which the volume then holds.
        let (mut outer, inner): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
        if outer.len() != 1 {
            return None;
        }
        let outline = outer.remove(0);
        // An inner loop with walls along it is an island the cut leaves standing, as is one along
        // a curved wall standing over the cut's span that the outlines hold material in (a hub,
        // whose round wall is no flat wall's). Any other is an opening through the floor.
        let snap = |r: Vec<P2>| -> Vec<P2> { r.into_iter().map(|p| p.map(snap_mm)).collect() };
        let islands: Vec<Vec<P2>> = inner
            .into_iter()
            .map(|mut r| {
                r.reverse();
                r
            })
            .filter_map(|r| {
                if rotated.iter().any(|t| on_ring(&r, t, tol)) {
                    Some(r)
                } else if (cx.round)(axis, &r, from, to) && held(&r) {
                    // Its round wall touches the outlines' sides where they hold it (a hub
                    // inside the square the outlines across leave): SolidCraft cannot imprint
                    // a corner on a face it only touches, so the island stands a hair proud
                    // of them, where they cut it off again.
                    Some(grown(&r, ISLAND_CLEAR * tol))
                } else {
                    None
                }
            })
            .map(snap)
            .collect();
        Some(Cut { axis, outline: snap(outline), from, to, islands })
    };
    if let Some(one) = silhouette::loops(projected.clone(), tol).ok().and_then(cut) {
        return Some(vec![one]);
    }
    // Parts meeting at corners, with the empty wedges between them closed (pockets round a hub
    // between ribs that taper to its wall): one cut, if that reads. A wedge is bridged where the outlines hold no material in it over the cut's span: cutting
    // it takes nothing the mesh has, and makes the pockets one cut, not several meeting at points.
    let empty = |t: &[P2; 3]| {
        let mid = f64::midpoint(from, to);
        [[1.0, 1.0, 1.0], [4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0]].iter().all(|w| {
            let sum = w[0] + w[1] + w[2];
            let p = [0, 1].map(|k| (w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]) / sum);
            !material(axis.unrotate([p[0], p[1], mid]))
        })
    };
    let bridged = bridges(&projected, tol, &empty);
    if !bridged.is_empty() {
        let mut all = projected.clone();
        all.extend(bridged);
        // Only round a hub: elsewhere (a stack's shelves meeting at corners) the parts are read
        // as they are, or the part is left to another recogniser.
        if let Some(one) =
            silhouette::loops(all, tol).ok().and_then(cut).filter(|c| c.islands.iter().any(|r| (cx.round)(axis, r, from, to)))
        {
            return Some(vec![one]);
        }
    }
    let parts = edge_parts(&projected, tol);
    if parts.len() < 2 {
        return None;
    }
    parts.into_iter().map(|part| cut(silhouette::loops(part, tol).ok()?)).collect()
}

/// The piece as slabs along `axis` (roadmap 11.3, a cell decomposition of the removal volume on
/// the piece's own face levels, Sakurai 1995 and Woo 2003): where its facets are ends (facing
/// along the axis) and walls (parallel to it), but no single cut, the removal volume between two
/// adjacent levels (the planes of its ends and where its walls start or stop) is a prism. Its
/// outline is the section half way between the levels of what the outlines' intersection holds
/// and the mesh does not, where the piece's walls bound it ([`slab_rings`]): ends facing either
/// way, overhangs included, and walls meeting other features' faces need no rule of their own.
/// Inner rings are islands it leaves standing; adjacent slabs with the same outlines are one
/// cut. `None` unless the slabs bound every facet of the piece.
fn slabs(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context, known: &[Cut]) -> Option<Vec<Cut>> {
    // Each slab read at its middle first; where that does not bound the piece (the removal
    // volume's section changes within a slab, along a slanted or curved face of another
    // outline), each slab as the union of its sections through it, then runs of slabs as one.
    [SlabRead::Middle, SlabRead::Swept, SlabRead::Merged].into_iter().find_map(|read| slabs_read(facets, axis, size, tol, cx, known, read))
}

/// A piece's own levels along axis `b`: its ends' planes and its walls' corners, and the box's
/// face (`0` or `face`) where a floor (or ceiling) has nothing of the piece beyond it.
fn piece_levels(ends: &[&Facet], walls: &[&Facet], b: usize, face: f64, tol: f64) -> Vec<f64> {
    let mut levels: Vec<f64> = ends.iter().map(|(t, _)| t[0][b]).chain(walls.iter().flat_map(|(t, _)| t.iter().map(|p| p[b]))).collect();
    // A floor with nothing of the piece over it (its walls all lie on the outlines' sides) opens
    // on to the box's face: the removal volume runs on there, as far as the outlines hold it.
    let top = levels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let bottom = levels.iter().copied().fold(f64::INFINITY, f64::min);
    let facing = |level: f64, up: bool| ends.iter().any(|(t, n)| (n[b] > 0.0) == up && (t[0][b] - level).abs() <= LEVEL_GAP * tol);
    if facing(top, true) && !facing(top, false) && walls.iter().all(|(t, _)| t.iter().all(|p| p[b] <= top + LEVEL_GAP * tol)) {
        levels.push(face);
    }
    if facing(bottom, false) && !facing(bottom, true) && walls.iter().all(|(t, _)| t.iter().all(|p| p[b] >= bottom - LEVEL_GAP * tol)) {
        levels.push(0.0);
    }
    levels
}

/// The piece's extent across `axis`, a little grown: its removal volume lies within it.
fn extent(facets: &[&Facet], axis: Axis, tol: f64) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (t, _) in facets {
        for p in t {
            let q = axis.rotate(*p);
            for k in 0..2 {
                lo[k] = lo[k].min(q[k] - ISLAND_CLEAR * tol);
                hi[k] = hi[k].max(q[k] + ISLAND_CLEAR * tol);
            }
        }
    }
    (lo, hi)
}

/// The centres of the ends (see [`slabs_read`]'s marks) bounding the slab between the levels
/// `w`: floors at its bottom, ceilings at its top.
fn ends_at(marks: &[(P2, f64, bool)], w: &[f64], tol: f64) -> Vec<P2> {
    marks
        .iter()
        .filter(|(_, level, up)| if *up { (level - w[0]).abs() <= LEVEL_GAP * tol } else { (level - w[1]).abs() <= LEVEL_GAP * tol })
        .map(|(c, _, _)| *c)
        .collect()
}

/// For each slab between the `levels`, a point inside each of its sections the removal volume
/// of a piece of ends alone runs on through (see [`run_on`]).
#[allow(clippy::too_many_arguments)] // one piece's inputs
fn open_seeds(
    levels: &[f64],
    marks: &[(P2, f64, bool)],
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<Vec<P2>>> {
    let mut shapes: Vec<Vec<(Section, bool)>> = Vec::new();
    for w in levels.windows(2) {
        let floors = ends_at(marks, w, tol);
        shapes.push(slab_shapes((&[], floors.as_slice()), f64::midpoint(w[0], w[1]), axis, size, tol, cx, known, extent)?);
    }
    run_on(&mut shapes, tol);
    Some(shapes.iter().map(|slab| slab.iter().filter(|(_, hit)| *hit).filter_map(|(s, _)| inner_point(s, tol)).collect()).collect())
}

/// The levels a piece of ends alone adds (see [`slabs_read`]): the mesh's faces along `axis` over
/// the piece's `extent` and the sides of the outlines across the axis lying over it, between its
/// own lowest and highest level.
fn open_levels(levels: &mut Vec<f64>, axis: Axis, tol: f64, cx: &Context, (lo, hi): ([f64; 2], [f64; 2])) {
    let b = axis.index();
    let (first, last) = levels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), &l| (a.min(l), c.max(l)));
    for t in cx.triangles {
        let t = t.map(|p| [p[0] - cx.corner[0], p[1] - cx.corner[1], p[2] - cx.corner[2]]);
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        let len = crate::mesh::length(n);
        if len <= 0.0 || n[b].abs() / len < 1.0 - PARALLEL || t[0][b] <= first + LEVEL_GAP * tol || t[0][b] >= last - LEVEL_GAP * tol {
            continue;
        }
        let q = t.map(|p| axis.rotate(p));
        let across = (0..2).all(|k| {
            let (a, c) = q.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p[k]), c.max(p[k])));
            a < hi[k] && c > lo[k]
        });
        if across {
            levels.push(t[0][b]);
        }
    }
    // And where an outline across the axis steps (a silhouette's side, no face of the mesh's
    // over the piece itself): its sides lying across the axis over the piece's extent.
    for (a, rings) in cx.rings.iter().filter(|(a, _)| *a != axis) {
        let c = 3 - a.index() - b;
        let Some(k) = axis.profile_axes().iter().position(|&i| i == c) else { continue };
        let across = |v: f64| {
            let mut p = [0.0; 3];
            p[c] = v;
            axis.rotate(p)[k]
        };
        for r in rings {
            for i in 0..r.len() {
                let (p, q) = (a.unrotate([r[i][0], r[i][1], 0.0]), a.unrotate([r[(i + 1) % r.len()][0], r[(i + 1) % r.len()][1], 0.0]));
                let (x, y) = (across(p[c]), across(q[c]));
                if (p[b] - q[b]).abs() <= tol
                    && p[b] > first + LEVEL_GAP * tol
                    && p[b] < last - LEVEL_GAP * tol
                    && x.min(y) < hi[k]
                    && x.max(y) > lo[k]
                {
                    levels.push(p[b]);
                }
            }
        }
    }
}
/// Marks every section of a slab that overlaps a marked section of the slab next to it, until
/// no more are: the removal volume runs on through them.
fn run_on(shapes: &mut [Vec<(Section, bool)>], tol: f64) {
    let mut grew = true;
    while grew {
        grew = false;
        for i in 0..shapes.len() {
            for j in [i.wrapping_sub(1), i + 1] {
                if j >= shapes.len() {
                    continue;
                }
                for k in 0..shapes[j].len() {
                    if !shapes[j][k].1 && shapes[i].iter().any(|(s, hit)| *hit && sections_meet(s, &shapes[j][k].0, tol)) {
                        shapes[j][k].1 = true;
                        grew = true;
                    }
                }
            }
        }
    }
}

/// How [`slabs`] reads each slab's removal volume.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SlabRead {
    /// Its section half way between its levels.
    Middle,
    /// The union of its sections at [`SWEEP_SAMPLES`] heights through it, where the mesh holds
    /// no material inside that union at any of them (see [`swept_section`]).
    Swept,
    /// As `Swept`, and adjacent slabs joined into one cut while their union still holds none.
    Merged,
}

#[allow(clippy::too_many_arguments)] // one piece's inputs and how to read it
fn slabs_read(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context, known: &[Cut], read: SlabRead) -> Option<Vec<Cut>> {
    let b = axis.index();
    let (ends, walls): (Vec<&Facet>, Vec<&Facet>) = facets.iter().copied().partition(|(_, n)| n[b].abs() >= 1.0 - PARALLEL);
    if walls.iter().any(|(_, n)| n[b].abs() > PARALLEL) || (walls.is_empty() && ends.is_empty()) {
        return None;
    }
    let mut levels = piece_levels(&ends, &walls, b, size[b], tol);
    let (lo, hi) = extent(facets, axis, tol);
    // A piece of ends alone (its walls all lie on the outlines' sides) bounds its removal volume
    // only there: where the volume steps on its way to the box's face, it does so at another
    // face of the mesh's, so the mesh's faces along the axis over the piece's extent are levels
    // too.
    let open = walls.is_empty();
    if open {
        open_levels(&mut levels, axis, tol, cx, (lo, hi));
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|x, y| *x - *y <= LEVEL_GAP * tol);
    if levels.len() < 2 || levels.len() > MAX_SLABS + 1 {
        return None;
    }
    let rotated: Vec<([Vec3; 3], P2)> = walls
        .iter()
        .map(|(t, n)| {
            let m = axis.rotate(*n);
            (t.map(|p| axis.rotate(p)), [m[0], m[1]])
        })
        .collect();
    // Each end's centre across the axis, its level, and whether it faces up the axis (a floor,
    // with the slab above it) or down it (a ceiling, with the slab below).
    let marks: Vec<(P2, f64, bool)> = ends
        .iter()
        .map(|(t, n)| {
            let q = t.map(|p| axis.rotate(p));
            ([0, 1].map(|k| (q[0][k] + q[1][k] + q[2][k]) / 3.0), t[0][b], n[b] > 0.0)
        })
        .collect();
    // For a piece of ends alone, the removal volume runs on from the slabs its ends bound through
    // the slabs beyond, as far as their sections overlap: a point inside each such section marks
    // it as the piece's.
    let seeds = if open { open_seeds(&levels, &marks, axis, size, tol, cx, known, (lo, hi))? } else { vec![Vec::new(); levels.len() - 1] };
    let mut cuts: Vec<Cut> = Vec::new();
    // The cuts of the slab below, to extend where a slab repeats them.
    let mut below: Vec<usize> = Vec::new();
    // The heights the run of slabs joined so far was checked at (`SlabRead::Merged`).
    let mut run: Vec<f64> = Vec::new();
    for (slab, w) in levels.windows(2).enumerate() {
        let (from, to) = (snap_mm(w[0]), snap_mm(w[1]));
        let h = f64::midpoint(w[0], w[1]);
        // The ends bounding this slab (floors at its bottom, ceilings at its top) and the points
        // the removal volume runs on through.
        let mut floors = ends_at(&marks, w, tol);
        floors.extend(&seeds[slab]);
        let bound = (rotated.as_slice(), floors.as_slice());
        let section = if read == SlabRead::Middle {
            slab_rings(bound, h, axis, size, tol, cx, known, (lo, hi))
        } else {
            let heights: Vec<f64> = (0..SWEEP_SAMPLES).map(|k| w[0] + (w[1] - w[0]) * (k as f64 + 0.5) / SWEEP_SAMPLES as f64).collect();
            let section = swept_section(bound, &heights, axis, size, tol, cx, known, (lo, hi), &[]);
            // Joined with the slab below when their union still holds no material at either's
            // heights: one cut over both.
            if read == SlabRead::Merged && below.len() == 1 && section.as_ref().is_some_and(|s| s.len() <= 1) {
                let i = below[0];
                let prior = [(cuts[i].outline.clone(), cuts[i].islands.clone())];
                let all: Vec<f64> = run.iter().chain(&heights).copied().collect();
                if let Some(joined) = swept_section(bound, &heights, axis, size, tol, cx, known, (lo, hi), &prior)
                    .filter(|j| j.len() == 1 && holds_none(&j[0], &all, axis, cx, tol))
                {
                    let (outline, islands) = joined.into_iter().next()?;
                    cuts[i].outline = outline;
                    cuts[i].islands = islands;
                    cuts[i].to = to;
                    run.extend(heights);
                    continue;
                }
            }
            run = heights;
            section
        };
        let section = section?;
        if section.is_empty() {
            below.clear();
            continue;
        }
        let same = below.len() == section.len()
            && below.iter().zip(&section).all(|(&i, (outline, islands))| {
                same_ring(&cuts[i].outline, outline, tol)
                    && cuts[i].islands.len() == islands.len()
                    && cuts[i].islands.iter().zip(islands).all(|(x, y)| same_ring(x, y, tol))
            });
        if same {
            for &i in &below {
                cuts[i].to = to;
            }
            continue;
        }
        below = (cuts.len()..cuts.len() + section.len()).collect();
        cuts.extend(section.into_iter().map(|(outline, islands)| Cut { axis, outline, from, to, islands }));
        if cuts.len() > MAX_SLAB_CUTS {
            return None;
        }
    }
    // Every facet of the piece on the boundary of the slabs (or of the cuts found before): else
    // the section explained something else.
    let all: Vec<&Cut> = cuts.iter().chain(known).collect();
    (!cuts.is_empty() && bounds(facets, &all, size, tol, cx.material)).then_some(cuts)
}

/// Heights through a slab its swept section is read at (see [`SlabRead::Swept`]).
const SWEEP_SAMPLES: usize = 5;

/// A section's rings for `i_overlay`: its outline and its islands, each counter-clockwise (read
/// even-odd).
fn section_rings(section: &Section) -> Vec<Vec<P2>> {
    std::iter::once(section.0.clone()).chain(section.1.iter().cloned()).collect()
}

/// The union of the removal volume's sections at `heights` (and of the `prior` sections), when
/// the mesh holds no material inside it at any of those heights: a slab whose section changes
/// along another outline's slanted face is cut as the union, which takes nothing more there.
/// `None` when a section does not close or the union holds material.
#[allow(clippy::too_many_arguments)] // one slab's inputs
fn swept_section(
    walls: Bound,
    heights: &[f64],
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
    prior: &[Section],
) -> Option<Vec<Section>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let mut union: Vec<Vec<Vec<P2>>> = prior.iter().map(section_rings).collect();
    for &h in heights {
        for section in slab_rings(walls, h, axis, size, tol, cx, known, extent)? {
            let shape = section_rings(&section);
            union = if union.is_empty() { vec![shape] } else { union.overlay(&shape, OverlayRule::Union, FillRule::EvenOdd) };
        }
    }
    let thick = |r: &[P2]| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    };
    let ccw = |r: Vec<P2>| -> Vec<P2> {
        let mut r: Vec<P2> = silhouette::drop_collinear(r, tol).into_iter().map(|p| p.map(snap_mm)).collect();
        if area2(&r) < 0.0 {
            r.reverse();
        }
        r
    };
    let mut out: Vec<Section> = union
        .into_iter()
        .filter_map(|shape| {
            let mut rings = shape.into_iter();
            let outline = ccw(rings.next()?);
            if !thick(&outline) {
                return None;
            }
            Some((outline, rings.filter(|r| thick(r)).map(ccw).filter(|r| r.len() >= 3).collect()))
        })
        .collect();
    if !out.iter().all(|s| holds_none(s, heights, axis, cx, tol)) {
        return None;
    }
    out.sort_by(|x, y| corner(&x.0).total_cmp(&corner(&y.0)));
    Some(out)
}

/// Whether the mesh holds no material inside the section at any of the `heights` along `axis`
/// (their overlap no more than a skin of the tolerance round the section).
fn holds_none(section: &Section, heights: &[f64], axis: Axis, cx: &Context, tol: f64) -> bool {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let rings = section_rings(section);
    let perimeter: f64 = rings
        .iter()
        .map(|r| (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum::<f64>())
        .sum();
    heights.iter().all(|&h| {
        let Some(mesh) = mesh_section_less_bands(cx, axis, h) else { return false };
        let both: Vec<Vec<Vec<P2>>> = rings.overlay(&mesh, OverlayRule::Intersect, FillRule::EvenOdd);
        let area: f64 = both
            .iter()
            .map(|shape| shape.iter().enumerate().map(|(k, r)| if k == 0 { area2(r).abs() } else { -area2(r).abs() }).sum::<f64>() / 2.0)
            .sum();
        area <= 2.0 * tol * perimeter
    })
}

/// Whether every facet lies on the boundary of one of the cuts, on the box's face or on an
/// outline's face (its corners, the middles of its sides and its centre each on one). A facet of
/// the piece may run on out of the removal volume into a face the outlines bound (a recess's floor
/// triangulated in long fans into the face beyond): there the outlines hold nothing just in front
/// of it and material just behind it.
fn bounds(facets: &[&Facet], cuts: &[&Cut], size: Vec3, tol: f64, material: &dyn Fn(Vec3) -> bool) -> bool {
    let on_outline = |p: Vec3, n: Vec3| {
        let at = |s: f64| [0, 1, 2].map(|i| p[i] + s * 2.0 * tol * n[i]);
        !material(at(1.0)) && material(at(-1.0))
    };
    facets.iter().all(|(t, n)| {
        let mid = |a: Vec3, b: Vec3| [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
        let centre = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        [t[0], t[1], t[2], mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0]), centre]
            .iter()
            .all(|p| cuts.iter().any(|c| on_cut(c, &[*p], *n, tol)) || on_box(*p, *n, size, tol) || on_outline(*p, *n))
    })
}

/// Whether the point `p` of a facet facing `n` lies on the box's face it faces.
fn on_box(p: Vec3, n: Vec3, size: Vec3, tol: f64) -> bool {
    (0..3).any(|i| (n[i] <= -1.0 + PARALLEL && p[i].abs() <= tol) || (n[i] >= 1.0 - PARALLEL && (p[i] - size[i]).abs() <= tol))
}

/// Whether two rings trace the same outline: every corner of each within twice `tol` of the
/// other's sides.
fn same_ring(a: &[P2], b: &[P2], tol: f64) -> bool {
    let near = |r: &[P2], p: P2| (0..r.len()).any(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) <= 2.0 * tol);
    a.iter().all(|&p| near(b, p)) && b.iter().all(|&p| near(a, p))
}

/// The removal volume's section at `h` along `axis` (in its frame) the piece's `walls` (in that
/// frame) bound: the outlines' intersection's section within the piece's `extent` less the
/// mesh's and less what the `known` cuts take there, the parts of it a wall's section lies on
/// the boundary of, each an outline with its islands (counter-clockwise), in a stable order.
/// `None` when the mesh's section does not close (an open or non-manifold mesh there).
#[allow(clippy::too_many_arguments)] // one section's inputs
fn slab_shapes(
    (walls, floors): Bound,
    h: f64,
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<(Section, bool)>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let hull = hull_section(cx.rings, axis, h, size);
    let mesh = mesh_section_less_bands(cx, axis, h)?;
    let (lo, hi) = extent;
    let near = vec![vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]]];
    let hull: Vec<Vec<Vec<P2>>> = hull.overlay(&near, OverlayRule::Intersect, FillRule::EvenOdd);
    let mut removed = hull.overlay(&mesh, OverlayRule::Difference, FillRule::EvenOdd);
    for cut in known {
        let rings: Vec<Vec<P2>> = std::iter::once(cut.outline.clone()).chain(cut.islands.iter().cloned()).collect();
        let taken = prism_section(cut.axis, &rings, Some((cut.from, cut.to)), axis, h, size);
        if !taken.is_empty() {
            removed = removed.overlay(&taken, OverlayRule::Difference, FillRule::EvenOdd);
        }
    }
    // Each wall's section, as a point half way along it.
    let marks: Vec<P2> =
        walls.iter().filter_map(|(t, _)| section(t, h).map(|[a, c]| [f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1])])).collect();
    let on = |ring: &[P2], p: P2| (0..ring.len()).any(|i| segment_distance(p, ring[i], ring[(i + 1) % ring.len()]) <= 2.0 * tol);
    let thick = |r: &[P2]| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    };
    // Corners back on the mesh's nearest corner within reach (see [`CORNER_REACH`]).
    let corners: Vec<P2> = mesh.iter().flatten().copied().collect();
    let grid = CORNER_REACH * tol;
    let mut cells: std::collections::HashMap<Cell, Vec<P2>> = std::collections::HashMap::new();
    for &p in &corners {
        cells.entry(((p[0] / grid).floor() as i64, (p[1] / grid).floor() as i64)).or_default().push(p);
    }
    let hull_sides: Vec<(P2, P2)> = hull.iter().flatten().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).collect();
    let restore = |p: P2| -> P2 {
        // Only a corner where the mesh's wall leaves the outlines' side.
        if !hull_sides.iter().any(|&(a, c)| segment_distance(p, a, c) <= tol) {
            return p;
        }
        let (i, j) = ((p[0] / grid).floor() as i64, (p[1] / grid).floor() as i64);
        let d = |q: &P2| (q[0] - p[0]).hypot(q[1] - p[1]);
        (i - 1..=i + 1)
            .flat_map(|x| (j - 1..=j + 1).map(move |y| (x, y)))
            .filter_map(|c| cells.get(&c))
            .flatten()
            .filter(|q| d(q) <= grid)
            .min_by(|a, b| d(a).total_cmp(&d(b)))
            .copied()
            .unwrap_or(p)
    };
    let snap = |r: Vec<P2>| -> Vec<P2> {
        let mut r: Vec<P2> = r.into_iter().map(&restore).collect();
        r.dedup();
        while r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        silhouette::drop_collinear(r, tol).into_iter().map(|p| p.map(snap_mm)).collect()
    };
    let mut out: Vec<(Section, bool)> = Vec::new();
    for shape in removed {
        // A floor or ceiling of the slab inside the outline (out of its islands) is one of its
        // ends: the shape is the removal volume over it.
        let over = |p: P2| inside_ring(&shape[0], p) && !shape[1..].iter().any(|r| inside_ring(r, p));
        let hit = marks.iter().any(|m| shape.iter().any(|r| on(r, *m))) || floors.iter().any(|&p| over(p));
        let mut rings = shape.into_iter();
        let Some(outline) = rings.next() else { continue };
        if !thick(&outline) {
            continue;
        }
        let mut outline = snap(outline);
        if area2(&outline) < 0.0 {
            outline.reverse();
        }
        let islands = rings
            .filter(|r| thick(r))
            .map(|r| {
                let mut r = snap(r);
                if area2(&r) < 0.0 {
                    r.reverse();
                }
                r
            })
            .filter(|r| r.len() >= 3)
            .collect();
        if outline.len() >= 3 {
            out.push(((outline, islands), hit));
        }
    }
    out.sort_by(|x, y| corner(&x.0.0).total_cmp(&corner(&y.0.0)));
    Some(out)
}

/// The removal volume's section a slab's walls or ends bound (see [`slab_shapes`]).
#[allow(clippy::too_many_arguments)] // one section's inputs
fn slab_rings(
    bound: Bound,
    h: f64,
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<Section>> {
    Some(slab_shapes(bound, h, axis, size, tol, cx, known, extent)?.into_iter().filter(|(_, hit)| *hit).map(|(s, _)| s).collect())
}

/// A point inside the section (out of its islands): just inside one of its outline's sides.
fn inner_point(section: &Section, tol: f64) -> Option<P2> {
    let (outline, islands) = section;
    let k = outline.len();
    let mut sides: Vec<usize> = (0..k).collect();
    let len = |i: usize| (outline[(i + 1) % k][0] - outline[i][0]).hypot(outline[(i + 1) % k][1] - outline[i][1]);
    sides.sort_by(|&i, &j| len(j).total_cmp(&len(i)));
    sides.into_iter().take(8).find_map(|i| {
        let (a, c) = (outline[i], outline[(i + 1) % k]);
        let l = len(i);
        if l <= 4.0 * tol {
            return None;
        }
        // Left of a counter-clockwise ring's side is inside.
        let step = 2.0 * tol / l;
        let p = [f64::midpoint(a[0], c[0]) - (c[1] - a[1]) * step, f64::midpoint(a[1], c[1]) + (c[0] - a[0]) * step];
        (inside_ring(outline, p) && !islands.iter().any(|r| inside_ring(r, p))).then_some(p)
    })
}

/// Whether two sections overlap in more than a skin of the tolerance.
fn sections_meet(a: &Section, b: &Section, tol: f64) -> bool {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let both: Vec<Vec<Vec<P2>>> = section_rings(a).overlay(&section_rings(b), OverlayRule::Intersect, FillRule::EvenOdd);
    both.iter().filter_map(|shape| shape.first()).any(|r| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    })
}

/// The walls (all parallel to `axis`, no ends) as a cut whose ends lie on other features' faces
/// or the box's: a corner clipped off part of the height, or a slot through a boss. The cut spans
/// the walls' whole range along the axis; where a wall stops short of it (its edge runs along a
/// slanted or curved face of the outlines, as a slot through a rounded top), the outlines hold
/// no material just inside the wall beyond it (`material`), so cutting on takes nothing. Seen
/// along the axis, the walls trace one closed outline, or one open run (the material on its
/// right) whose ends lie on one of the `rings` of an extrusion along the same axis, closed along
/// it (a slot between a hook's prong and its arm, open where the outline ends), or else on the
/// box's sides, closed along them counter-clockwise round the box.
fn open_cut(walls: &[&Facet], axis: Axis, size: Vec3, tol: f64, material: &dyn Fn(Vec3) -> bool, rings: &[&[P2]]) -> Option<Cut> {
    let b = axis.index();
    let along = walls.iter().flat_map(|(t, _)| t.iter().map(|p| p[b]));
    let from = along.clone().fold(f64::INFINITY, f64::min);
    let to = along.fold(f64::NEG_INFINITY, f64::max);
    if walls.is_empty() || to - from <= tol || !walls.iter().all(|w| short_wall_clear(w, walls, axis, from, to, tol, material)) {
        return None;
    }
    // Each wall's side seen along the axis, the material on its right (the normal on its left).
    let mut sides: Vec<(P2, P2)> = Vec::new();
    for (t, n) in walls {
        let q = t.map(|p| axis.rotate(p));
        let m = axis.rotate(*n);
        let flat: Vec<P2> = q.iter().map(|p| [p[0], p[1]]).collect();
        // The facet's two most distant corners seen along the axis.
        let (mut a, mut c, mut far) = (flat[0], flat[1], -1.0);
        for i in 0..3 {
            for j in i + 1..3 {
                let d = (flat[i][0] - flat[j][0]).hypot(flat[i][1] - flat[j][1]);
                if d > far {
                    (a, c, far) = (flat[i], flat[j], d);
                }
            }
        }
        if far <= tol {
            continue;
        }
        if -(c[1] - a[1]) * m[0] + (c[0] - a[0]) * m[1] < 0.0 {
            std::mem::swap(&mut a, &mut c);
        }
        if !sides.iter().any(|&(p, q)| (p[0] - a[0]).hypot(p[1] - a[1]) <= tol && (q[0] - c[0]).hypot(q[1] - c[1]) <= tol) {
            sides.push((a, c));
        }
    }
    // Every side shorter than the tolerance seen along the axis: no wall to read.
    if sides.is_empty() {
        return None;
    }
    let close = |p: P2, q: P2| (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    // The sides chained end to start into one run.
    let start = (0..sides.len()).find(|&i| !sides.iter().any(|s| close(s.1, sides[i].0))).unwrap_or(0);
    let mut used = vec![false; sides.len()];
    used[start] = true;
    let mut run = vec![sides[start].0, sides[start].1];
    while let Some(k) = (0..sides.len()).find(|&k| !used[k] && close(sides[k].0, run[run.len() - 1])) {
        used[k] = true;
        run.push(sides[k].1);
    }
    if used.iter().any(|u| !u) {
        return None;
    }
    let closed = close(run[0], run[run.len() - 1]);
    let on_ring = if closed { None } else { rings.iter().find_map(|r| along_ring(r, run[run.len() - 1], run[0], tol)) };
    if closed {
        run.pop();
    } else if let Some(back) = on_ring {
        run.extend(back);
    } else {
        // Closed counter-clockwise along the box's sides, from the run's end to its start.
        let corners = [[0.0, 0.0, 0.0], size].map(|p| axis.rotate(p));
        let lo = [corners[0][0].min(corners[1][0]), corners[0][1].min(corners[1][1])];
        let hi = [corners[0][0].max(corners[1][0]), corners[0][1].max(corners[1][1])];
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        let at = |p: P2| -> Option<f64> {
            if (p[1] - lo[1]).abs() <= tol {
                Some(p[0] - lo[0])
            } else if (p[0] - hi[0]).abs() <= tol {
                Some(w + p[1] - lo[1])
            } else if (p[1] - hi[1]).abs() <= tol {
                Some(w + h + hi[0] - p[0])
            } else if (p[0] - lo[0]).abs() <= tol {
                Some(2.0 * w + h + hi[1] - p[1])
            } else {
                None
            }
        };
        let (end, begin) = (at(run[run.len() - 1])?, at(run[0])?);
        let perimeter = 2.0 * (w + h);
        let span = (begin - end).rem_euclid(perimeter);
        let box_corners = [(w, [hi[0], lo[1]]), (w + h, hi), (2.0 * w + h, [lo[0], hi[1]]), (perimeter, lo)];
        let mut passed: Vec<(f64, P2)> = box_corners
            .iter()
            .flat_map(|&(t, p)| [(t - end).rem_euclid(perimeter), (t - end).rem_euclid(perimeter) + perimeter].map(|d| (d, p)))
            .filter(|&(d, _)| d > tol && d < span - tol)
            .collect();
        passed.sort_by(|x, y| x.0.total_cmp(&y.0));
        run.extend(passed.into_iter().map(|(_, p)| p));
    }
    let outline: Vec<P2> = silhouette::drop_collinear(run, tol).into_iter().map(|p| p.map(snap_mm)).collect();
    // At least ten tolerances wide on average: a wall leaning off the axis by a hair (a sheared
    // wall) leaves only a sliver, which is no cut.
    let perimeter: f64 = (0..outline.len())
        .map(|i| (outline[(i + 1) % outline.len()][0] - outline[i][0]).hypot(outline[(i + 1) % outline.len()][1] - outline[i][1]))
        .sum();
    (outline.len() >= 3 && area2(&outline) > 10.0 * tol * perimeter).then(|| Cut {
        axis,
        outline,
        from: snap_mm(from),
        to: snap_mm(to),
        islands: Vec::new(),
    })
}

/// Whether the cut from `from` to `to` along `axis` takes nothing beside the wall `w` that the
/// walls do not bound: at heights through the span, just inside the wall's middle (along its
/// normal, into the cut), either a wall there covers the height or the outlines hold no material.
fn short_wall_clear(w: &Facet, walls: &[&Facet], axis: Axis, from: f64, to: f64, tol: f64, material: &dyn Fn(Vec3) -> bool) -> bool {
    let b = axis.index();
    let (t, n) = w;
    if t.iter().all(|p| (p[b] - from).abs() <= tol || (p[b] - to).abs() <= tol) {
        return true;
    }
    let mid = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let flat = |p: Vec3| {
        let q = axis.rotate(p);
        [q[0], q[1]]
    };
    let m = flat(mid);
    // The walls through the wall's middle seen along the axis, with their spans.
    let spans: Vec<(f64, f64)> = walls
        .iter()
        .filter(|(s, _)| {
            let q = s.map(flat);
            (0..3).any(|i| segment_distance(m, q[i], q[(i + 1) % 3]) <= tol)
        })
        .map(|(s, _)| (s.iter().map(|p| p[b]).fold(f64::INFINITY, f64::min), s.iter().map(|p| p[b]).fold(f64::NEG_INFINITY, f64::max)))
        .collect();
    (0..WALL_SAMPLES).all(|i| {
        let h = from + (to - from) * (i as f64 + 0.5) / WALL_SAMPLES as f64;
        if spans.iter().any(|&(lo, hi)| h >= lo - tol && h <= hi + tol) {
            return true;
        }
        let mut p = mid;
        p[b] = h;
        !material([0, 1, 2].map(|k| p[k] + 10.0 * tol * n[k]))
    })
}

/// The corners of the ring `ring` (counter-clockwise) passed walking it forwards from the point
/// `end` to the point `begin`, both on its sides (within `tol`); `None` when either is off it.
fn along_ring(ring: &[P2], end: P2, begin: P2, tol: f64) -> Option<Vec<P2>> {
    let n = ring.len();
    let place = |p: P2| -> Option<(usize, f64)> {
        (0..n).find_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            (segment_distance(p, a, b) <= tol).then(|| (i, (p[0] - a[0]).hypot(p[1] - a[1])))
        })
    };
    let ((i, s), (j, t)) = (place(end)?, place(begin)?);
    let mut out = Vec::new();
    // On one side, `begin` ahead of `end`: no corner passed.
    if i == j && t >= s {
        return Some(out);
    }
    let mut k = (i + 1) % n;
    for _ in 0..n {
        out.push(ring[k]);
        if k == j {
            return Some(out);
        }
        k = (k + 1) % n;
    }
    None
}

/// The wedges between parts of a floor that meet at a corner (or one part that runs round to meet
/// itself there): where a boundary side runs into such a corner and another runs out of it,
/// turning left, the triangle they span (counter-clockwise), when `empty` holds for it.
fn bridges(tris: &[[P2; 3]], tol: f64, empty: &dyn Fn(&[P2; 3]) -> bool) -> Vec<[P2; 3]> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut sides: std::collections::HashMap<(Cell, Cell), (P2, P2)> = std::collections::HashMap::new();
    for t in tris {
        // Counter-clockwise, as the silhouette takes them.
        let t = if area2(t) >= 0.0 { *t } else { [t[0], t[2], t[1]] };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if sides.remove(&(key(b), key(a))).is_none() {
                sides.insert((key(a), key(b)), (a, b));
            }
        }
    }
    let mut into: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    let mut out_of: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    for &(a, b) in sides.values() {
        into.entry(key(b)).or_default().push(a);
        out_of.entry(key(a)).or_default().push(b);
    }
    let mut wedges = Vec::new();
    for (v, from_all) in &into {
        let Some(to_all) = out_of.get(v).filter(|t| from_all.len() >= 2 && t.len() >= 2) else { continue };
        let v = [v.0 as f64 * tol, v.1 as f64 * tol];
        for &from in from_all {
            for &to in to_all {
                let turn = (from[0] - v[0]) * (to[1] - v[1]) - (from[1] - v[1]) * (to[0] - v[0]);
                if turn > 0.0 && empty(&[v, from, to]) {
                    wedges.push([v, from, to]);
                }
            }
        }
    }
    wedges.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]).then(a[0][1].total_cmp(&b[0][1])).then(a[1][0].total_cmp(&b[1][0])));
    wedges
}

/// The counter-clockwise ring grown outwards by `d`: each corner moved along the bisector of its
/// sides' outward normals, as far as keeps both sides `d` further out.
fn grown(ring: &[P2], d: f64) -> Vec<P2> {
    let k = ring.len();
    let normal = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % k]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(f64::MIN_POSITIVE);
        [(b[1] - a[1]) / len, -(b[0] - a[0]) / len]
    };
    (0..k)
        .map(|i| {
            let (m, n) = (normal((i + k - 1) % k), normal(i));
            let s = [m[0] + n[0], m[1] + n[1]];
            let cos = (s[0] * n[0] + s[1] * n[1]).max(0.1);
            [ring[i][0] + s[0] * d / cos, ring[i][1] + s[1] * d / cos]
        })
        .collect()
}

/// The triangles grouped into parts that share sides (both corners within `tol`, on a grid of
/// that size): parts that meet only at a corner stay apart.
fn edge_parts(tris: &[[P2; 3]], tol: f64) -> Vec<Vec<[P2; 3]>> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    let mut by_side: std::collections::HashMap<(Cell, Cell), usize> = std::collections::HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, c) = (key(t[k]), key(t[(k + 1) % 3]));
            let side = if a <= c { (a, c) } else { (c, a) };
            if let Some(&j) = by_side.get(&side) {
                let (ra, rb) = (root(&mut parent, i), root(&mut parent, j));
                parent[ra] = rb;
            } else {
                by_side.insert(side, i);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<[P2; 3]>> = std::collections::BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(*t);
    }
    groups.into_values().collect()
}

/// Whether every corner of `q` (in an axis's frame) lies on a side of `ring`.
fn on_ring(ring: &[P2], q: &[Vec3; 3], tol: f64) -> bool {
    let k = ring.len();
    q.iter().all(|p| (0..k).any(|i| segment_distance([p[0], p[1]], ring[i], ring[(i + 1) % k]) <= tol))
}

/// Whether the facet's `points` (its normal `n`) lie on the cut's boundary: on an end facing into
/// it, or on a side of its outline facing into it, within its span.
pub(super) fn on_cut(cut: &Cut, points: &[Vec3], n: Vec3, tol: f64) -> bool {
    let m = cut.axis.rotate(n);
    let q: Vec<Vec3> = points.iter().map(|p| cut.axis.rotate(*p)).collect();
    let end = |at: f64| q.iter().all(|p| (p[2] - at).abs() <= tol && inside_or_on(&cut.outline, [p[0], p[1]], tol));
    if m[2] >= 1.0 - PARALLEL {
        return end(cut.from);
    }
    if m[2] <= -1.0 + PARALLEL {
        return end(cut.to);
    }
    if m[2].abs() > PARALLEL || q.iter().any(|p| p[2] < cut.from - tol || p[2] > cut.to + tol) {
        return false;
    }
    // The material lies outside the cut and inside its islands: the facet faces into the cut, to
    // the left of the outline's sides and the right of an island's.
    let on_side = |ring: &[P2], left: f64| {
        let k = ring.len();
        (0..k).any(|i| {
            let (a, c) = (ring[i], ring[(i + 1) % k]);
            let d = [c[0] - a[0], c[1] - a[1]];
            let len = d[0].hypot(d[1]);
            let into = [-left * d[1] / len, left * d[0] / len];
            // Within twice the tolerance: the loop dropped the corners within it of its sides one
            // by one, so a run of them may stray a little further. That turns a short side (a
            // spline's tooth) by up to the angle twice the tolerance makes over its length.
            let cos = SIDE_COS.min((2.0 * tol / len).atan().cos());
            into[0] * m[0] + into[1] * m[1] >= cos && q.iter().all(|p| segment_distance([p[0], p[1]], a, c) <= 2.0 * tol)
        })
    };
    on_side(&cut.outline, 1.0) || cut.islands.iter().any(|r| on_side(r, -1.0))
}

/// Whether `p` lies inside the ring or within `tol` of its sides.
fn inside_or_on(ring: &[P2], p: P2, tol: f64) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if segment_distance(p, a, b) <= tol {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
pub(crate) fn piece_volume_for_test(facets: &[Facet]) -> Option<f64> {
    piece_volume(facets).map(f64::abs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-3;

    /// A rectangular wall facet pair between `a` and `b` (seen along Z) from `z0` to `z1`, facing `n`.
    fn wall(a: P2, b: P2, z0: f64, z1: f64, n: Vec3) -> [Facet; 2] {
        let (p, q, r, s) = ([a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]);
        [([p, q, r], n), ([p, r, s], n)]
    }

    #[test]
    fn walls_alone_clip_a_corner_off_part_of_the_height() {
        // A vertical wall from (2, 0) to (0, 3), facing the box's corner at the origin, from z 2
        // up to the top: the corner is clipped off above z 2.
        let len = 13f64.sqrt();
        let n = [-3.0 / len, -2.0 / len, 0.0];
        let facets = wall([2.0, 0.0], [0.0, 3.0], 2.0, 10.0, n);
        let refs: Vec<&Facet> = facets.iter().collect();
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).expect("a cut");
        assert_eq!((cut.from, cut.to), (2.0, 10.0));
        let mut outline = cut.outline.clone();
        outline.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(outline, vec![[0.0, 0.0], [0.0, 3.0], [2.0, 0.0]]);
        assert!(area2(&cut.outline) > 0.0, "counter-clockwise: {:?}", cut.outline);
    }

    #[test]
    fn a_wall_leaning_by_a_hair_is_no_cut() {
        // Leaning 0.003 over its height: only a sliver, no cut.
        let facets = wall([0.003, 0.0], [0.0, 5.0], 0.0, 10.0, [-1.0, -0.0006, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn a_wall_thinner_than_the_tolerance_seen_along_its_axis_is_no_cut() {
        // 0.0005 wide and 100 tall (Codex review of #268): every side is shorter than the
        // tolerance, so there is nothing to chain, and no panic.
        let facets = wall([5.0, 5.0], [5.0005, 5.0], 0.0, 100.0, [0.0, -1.0, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 100.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn walls_ending_inside_the_part_are_no_open_cut() {
        let facets = wall([5.0, 5.0], [8.0, 9.0], 0.0, 10.0, [0.8, -0.6, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn a_wall_stopping_short_where_the_outlines_hold_nothing_is_cut_on() {
        // The corner clip from (2, 0) to (0, 3), its wall split at its middle: the half at the
        // box's corner side stands from z 2, the other from z 5 (its foot runs along a slope of
        // the outlines). Below z 5 beside that half the outlines hold nothing: the cut runs from
        // z 2 all along. Where they hold material there, it is no cut.
        let len = 13f64.sqrt();
        let n = [-3.0 / len, -2.0 / len, 0.0];
        let mut facets = wall([2.0, 0.0], [1.0, 1.5], 2.0, 10.0, n).to_vec();
        facets.extend(wall([1.0, 1.5], [0.0, 3.0], 5.0, 10.0, n));
        let refs: Vec<&Facet> = facets.iter().collect();
        let slope = |p: Vec3| p[2] >= 5.0 || p[1] < 1.4;
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &slope, &[]).expect("a cut");
        assert_eq!((cut.from, cut.to), (2.0, 10.0));
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn an_open_run_ending_on_an_outline_is_closed_along_it() {
        // A slot into the outline's notch: the walls run from (4, 6) down to (4, 2), across to
        // (6, 2) and up to (6, 6), both ends on the outline's side y = 6 (inside the box), with
        // the material on their right: closed along that side, the slot is the square between.
        let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let mut facets = wall([4.0, 6.0], [4.0, 2.0], 0.0, 10.0, [1.0, 0.0, 0.0]).to_vec();
        facets.extend(wall([4.0, 2.0], [6.0, 2.0], 0.0, 10.0, [0.0, 1.0, 0.0]));
        facets.extend(wall([6.0, 2.0], [6.0, 6.0], 0.0, 10.0, [-1.0, 0.0, 0.0]));
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none(), "its ends are off the box");
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[&outline]).expect("a cut");
        let mut corners = cut.outline.clone();
        corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(corners, vec![[4.0, 2.0], [4.0, 6.0], [6.0, 2.0], [6.0, 6.0]]);
        assert!(area2(&cut.outline) > 0.0);
    }

    #[test]
    fn walking_a_ring_passes_its_corners_between_two_points() {
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        assert_eq!(along_ring(&ring, [6.0, 6.0], [4.0, 6.0], TOL), Some(vec![]));
        assert_eq!(along_ring(&ring, [10.0, 3.0], [4.0, 6.0], TOL), Some(vec![[10.0, 6.0]]));
        assert_eq!(along_ring(&ring, [4.0, 6.0], [6.0, 6.0], TOL), Some(vec![[0.0, 6.0], [0.0, 0.0], [10.0, 0.0], [10.0, 6.0]]));
        assert_eq!(along_ring(&ring, [5.0, 3.0], [4.0, 6.0], TOL), None);
    }

    #[test]
    fn parts_meeting_at_a_corner_stay_apart() {
        let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
        let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
        let c = [[-3.0, -1.0], [-4.0, -4.0], [-1.0, -3.0]];
        assert_eq!(edge_parts(&[a, b], TOL).len(), 2);
        assert_eq!(edge_parts(&[a, b, c], TOL).len(), 2, "c shares a side with a");
    }

    #[test]
    fn the_empty_wedge_between_parts_meeting_at_a_corner_is_bridged() {
        let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
        let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
        let wedges = bridges(&[a, b], TOL, &|_| true);
        assert_eq!(wedges, vec![[[0.0, 0.0], [-1.0, -3.0], [1.0, -3.0]]]);
        assert!(area2(&wedges[0]) > 0.0);
        // Where the outlines hold material in it, it stays open.
        assert_eq!(bridges(&[a, b], TOL, &|_| false), Vec::<[P2; 3]>::new());
        // Parts sharing no corner have no wedge.
        let c = [[5.0, 5.0], [6.0, 5.0], [5.0, 6.0]];
        assert_eq!(bridges(&[a, c], TOL, &|_| true), Vec::<[P2; 3]>::new());
    }

    #[test]
    fn a_ring_grows_out_along_its_sides() {
        let grown = grown(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.1);
        let want = [[-0.1, -0.1], [1.1, -0.1], [1.1, 1.1], [-0.1, 1.1]];
        for (g, w) in grown.iter().zip(want) {
            assert!((g[0] - w[0]).abs() < 1e-12 && (g[1] - w[1]).abs() < 1e-12, "{grown:?}");
        }
    }

    #[test]
    fn a_needle_is_noise_and_a_wall_is_not() {
        // A whisker 0.06 x 0.04 mm across, 0.3 long: noise, with its box's volume.
        let needle = wall([5.0, 5.0], [5.06, 5.04], 0.0, 0.3, [0.55, -0.83, 0.0]);
        let refs: Vec<&Facet> = needle.iter().collect();
        let held = needle_box(&refs, TOL).expect("a needle");
        assert!((held - 0.06 * 0.04 * 0.3).abs() < 1e-9, "{held}");
        // A wall 2 mm wide and 1 tall, however thin across: no needle.
        let wide = wall([5.0, 5.0], [7.0, 5.0], 0.0, 1.0, [0.0, -1.0, 0.0]);
        let refs: Vec<&Facet> = wide.iter().collect();
        assert_eq!(needle_box(&refs, TOL), None);
    }

    #[test]
    fn a_slit_of_no_width_is_noise_and_a_floor_is_not() {
        // Two faces back to back 0.0001 mm apart over 12 x 14 mm (two bodies left unmerged).
        let up = |z: f64| -> Vec<Facet> {
            vec![
                ([[0.0, 0.0, z], [12.0, 0.0, z], [12.0, 14.0, z]], [0.0, 0.0, 1.0]),
                ([[0.0, 0.0, z], [12.0, 14.0, z], [0.0, 14.0, z]], [0.0, 0.0, 1.0]),
            ]
        };
        let down = |z: f64| -> Vec<Facet> {
            vec![
                ([[0.0, 0.0, z], [12.0, 14.0, z], [12.0, 0.0, z]], [0.0, 0.0, -1.0]),
                ([[0.0, 0.0, z], [0.0, 14.0, z], [12.0, 14.0, z]], [0.0, 0.0, -1.0]),
            ]
        };
        let slit: Vec<Facet> = up(7.0).into_iter().chain(down(6.9999)).collect();
        let refs: Vec<&Facet> = slit.iter().collect();
        let held = slit_sheet(&refs, TOL).expect("a slit");
        assert!((held - 12.0 * 14.0 * 0.0001).abs() < 1e-9, "{held}");
        // A floor alone, a slit wider than the tolerance, or a wall standing on it: no slit.
        let floor = up(7.0);
        assert_eq!(slit_sheet(&floor.iter().collect::<Vec<_>>(), TOL), None);
        let wide: Vec<Facet> = up(7.0).into_iter().chain(down(6.0)).collect();
        assert_eq!(slit_sheet(&wide.iter().collect::<Vec<_>>(), TOL), None);
        let mut walled = slit.clone();
        walled.extend(wall([0.0, 0.0], [12.0, 0.0], 6.9999, 8.0, [0.0, -1.0, 0.0]));
        assert_eq!(slit_sheet(&walled.iter().collect::<Vec<_>>(), TOL), None);
    }

    #[test]
    fn folds_in_a_floor_are_left_out_and_a_ceiling_is_not() {
        // A 12 x 14 floor at z 7 with a sliver folded back over its edge (0.02 mm high).
        let up = |z: f64| -> Vec<Facet> {
            vec![
                ([[0.0, 0.0, z], [12.0, 0.0, z], [12.0, 14.0, z]], [0.0, 0.0, 1.0]),
                ([[0.0, 0.0, z], [12.0, 14.0, z], [0.0, 14.0, z]], [0.0, 0.0, 1.0]),
            ]
        };
        let fold: Facet = ([[2.0, 14.0, 7.0], [4.0, 13.98, 7.0], [6.0, 14.0, 7.0]], [0.0, 0.0, -1.0]);
        let mut piece = up(7.0);
        piece.push(fold);
        let (kept, folds) = drop_folds(piece.iter().collect(), TOL);
        assert_eq!((kept.len(), folds.len()), (2, 1));
        assert_eq!(folds[0].0, fold.0);
        // A ceiling of its own area in the same plane is no fold, nor is a wide facet facing
        // down, nor a fold in another plane.
        let ceiling: Facet = ([[2.0, 14.0, 7.0], [4.0, 11.0, 7.0], [6.0, 14.0, 7.0]], [0.0, 0.0, -1.0]);
        let mut wide = up(7.0);
        wide.push(ceiling);
        assert_eq!(drop_folds(wide.iter().collect(), TOL).1.len(), 0);
        // A sliver of a ledge beside the floor, not over it, is no fold either.
        let mut beside = up(7.0);
        beside.push(([[2.0, 14.0, 7.0], [6.0, 14.0, 7.0], [4.0, 14.02, 7.0]], [0.0, 0.0, -1.0]));
        assert_eq!(drop_folds(beside.iter().collect(), TOL).1.len(), 0);
        // Nor is a long sliver tilted out of the floor's plane (its far corner 0.1 mm above).
        let mut tilted = up(7.0);
        tilted.push(([[0.0, 7.0, 7.0], [12.0, 7.0, 7.1], [6.0, 6.98, 7.05]], [0.0, 0.0, -1.0]));
        assert_eq!(drop_folds(tilted.iter().collect(), TOL).1.len(), 0);
        let mut apart = up(7.0);
        apart.push(([[2.0, 14.0, 5.0], [4.0, 13.98, 5.0], [6.0, 14.0, 5.0]], [0.0, 0.0, -1.0]));
        assert_eq!(drop_folds(apart.iter().collect(), TOL).1.len(), 0);
    }

    #[test]
    fn a_prism_across_the_axis_sweeps_strips() {
        // An L outline along X in (y, z): y 0..10 for z 0..2, y 0..3 up to z 8. At z = 5 along
        // Z it holds the strip y 0..3, over x within the span 2..6.
        let l = vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [3.0, 2.0], [3.0, 8.0], [0.0, 8.0]]];
        let strips = prism_section(Axis::X, &l, Some((2.0, 6.0)), Axis::Z, 5.0, [20.0, 20.0, 20.0]);
        assert_eq!(strips, vec![vec![[2.0, 0.0], [6.0, 0.0], [6.0, 3.0], [2.0, 3.0]]]);
        // Along its own axis: its rings within the span, none outside it.
        assert_eq!(prism_section(Axis::Z, &l, Some((0.0, 4.0)), Axis::Z, 2.0, [20.0; 3]), l);
        assert_eq!(prism_section(Axis::Z, &l, Some((0.0, 4.0)), Axis::Z, 5.0, [20.0; 3]), Vec::<Vec<P2>>::new());
    }

    #[test]
    fn a_closed_mesh_sections_into_loops_and_an_open_one_does_not() {
        // A unit cube's six faces, two triangles each.
        let c = |x: f64, y: f64, z: f64| [x, y, z];
        let quads = [
            [c(0.0, 0.0, 0.0), c(1.0, 0.0, 0.0), c(1.0, 0.0, 1.0), c(0.0, 0.0, 1.0)],
            [c(1.0, 0.0, 0.0), c(1.0, 1.0, 0.0), c(1.0, 1.0, 1.0), c(1.0, 0.0, 1.0)],
            [c(1.0, 1.0, 0.0), c(0.0, 1.0, 0.0), c(0.0, 1.0, 1.0), c(1.0, 1.0, 1.0)],
            [c(0.0, 1.0, 0.0), c(0.0, 0.0, 0.0), c(0.0, 0.0, 1.0), c(0.0, 1.0, 1.0)],
            [c(0.0, 0.0, 0.0), c(0.0, 1.0, 0.0), c(1.0, 1.0, 0.0), c(1.0, 0.0, 0.0)],
            [c(0.0, 0.0, 1.0), c(1.0, 0.0, 1.0), c(1.0, 1.0, 1.0), c(0.0, 1.0, 1.0)],
        ];
        let tris: Vec<[Vec3; 3]> = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        let loops = mesh_section(&tris, [0.0; 3], Axis::Z, 0.5).expect("closed");
        assert_eq!(loops.len(), 1);
        assert!((area2(&loops[0]).abs() - 2.0).abs() < 1e-12, "{loops:?}");
        // Without a side face the section is open.
        assert_eq!(mesh_section(&tris[2..], [0.0; 3], Axis::Z, 0.5), None);
    }

    fn z_cut(outline: Vec<P2>, islands: Vec<Vec<P2>>) -> Cut {
        Cut { axis: Axis::Z, outline, from: 2.0, to: 5.0, islands }
    }

    #[test]
    fn outlines_meeting_at_a_corner_or_round_an_island_do_not_overlap() {
        let a = z_cut(vec![[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]], vec![]);
        let b = z_cut(vec![[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]], vec![]);
        assert!(!outlines_overlap(&a, &b, TOL));
        let side = z_cut(vec![[-1.0, -3.0], [1.0, -3.0], [0.0, -5.0]], vec![]);
        assert!(!outlines_overlap(&a, &side, TOL) && !outlines_overlap(&b, &side, TOL), "sharing a side");
        let across = z_cut(vec![[-2.0, -2.0], [2.0, -2.0], [2.0, -1.0], [-2.0, -1.0]], vec![]);
        assert!(outlines_overlap(&a, &across, TOL) && outlines_overlap(&across, &b, TOL));
        // A ring round a hub, and a spline cut into the hub: apart.
        let ring =
            z_cut(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], vec![vec![[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]]]);
        let spline = z_cut(vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]], vec![]);
        assert!(!outlines_overlap(&ring, &spline, TOL) && !outlines_overlap(&spline, &ring, TOL));
        let inside = z_cut(vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]], vec![]);
        assert!(outlines_overlap(&ring, &inside, TOL));
    }

    /// A cut along Z over `from..to` whose outline is the square `lo..hi` on both sides.
    fn square_cut(lo: f64, hi: f64, from: f64, to: f64) -> Cut {
        Cut { axis: Axis::Z, outline: vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]], from, to, islands: vec![] }
    }

    #[test]
    fn a_boss_standing_in_a_pocket_becomes_an_island_of_the_pocket_cut() {
        // Roadmap 11.3 (#326): a deep pocket x 4..16, y 4..16, floor at z 2, open at the top
        // z 20, reads as one Z cut over 2..20. A boss x 8..12, y 8..12 standing in it (its base
        // at z 3 does not weld to the floor, so it is its own piece) bounds material, not
        // removal: the pocket cut splits at the boss's span 3..8 and the boss's footprint is
        // the island of the middle slab.
        let mut inside: Vec<Facet> = Vec::new();
        // The pocket's walls (facing into the void) and its floor (facing up).
        inside.extend(wall([4.0, 4.0], [4.0, 16.0], 2.0, 20.0, [1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 16.0], [16.0, 4.0], 2.0, 20.0, [-1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 4.0], [4.0, 4.0], 2.0, 20.0, [0.0, 1.0, 0.0]));
        inside.extend(wall([4.0, 16.0], [16.0, 16.0], 2.0, 20.0, [0.0, -1.0, 0.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 4.0, 2.0], [16.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 16.0, 2.0], [4.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        // The boss's walls (facing out of the boss) and its top.
        inside.extend(wall([8.0, 12.0], [8.0, 8.0], 3.0, 8.0, [-1.0, 0.0, 0.0]));
        inside.extend(wall([12.0, 8.0], [12.0, 12.0], 3.0, 8.0, [1.0, 0.0, 0.0]));
        inside.extend(wall([8.0, 8.0], [12.0, 8.0], 3.0, 8.0, [0.0, -1.0, 0.0]));
        inside.extend(wall([12.0, 12.0], [8.0, 12.0], 3.0, 8.0, [0.0, 1.0, 0.0]));
        inside.push(([[8.0, 8.0, 8.0], [12.0, 8.0, 8.0], [12.0, 12.0, 8.0]], [0.0, 0.0, 1.0]));
        inside.push(([[8.0, 8.0, 8.0], [12.0, 12.0, 8.0], [8.0, 12.0, 8.0]], [0.0, 0.0, 1.0]));
        let rings = [(Axis::Z, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]])];
        let tris: Vec<[Vec3; 3]> = inside.iter().map(|(t, _)| *t).collect();
        let cx = Context {
            material: &|_| true,
            round: &|_, _, _, _| false,
            rings: &rings,
            triangles: &tris,
            corner: [0.0; 3],
            volume: 5408.0,
            band_boxes: &[],
            bands_off_material: false,
        };
        let (cuts, curved, noise) = find_cuts(&inside, [20.0, 20.0, 20.0], TOL, &cx).expect("cuts");
        assert!(curved.is_empty() && noise.is_empty(), "{curved:?} {noise:?}");
        assert_eq!(cuts.len(), 3, "{cuts:?}");
        for c in &cuts {
            assert_eq!(c.axis, Axis::Z);
            let mut outline = c.outline.clone();
            outline.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            assert_eq!(outline, vec![[4.0, 4.0], [4.0, 16.0], [16.0, 4.0], [16.0, 16.0]]);
        }
        assert_eq!((cuts[0].from, cuts[0].to, cuts[0].islands.len()), (2.0, 3.0, 0), "{cuts:?}");
        assert_eq!((cuts[1].from, cuts[1].to), (3.0, 8.0), "{cuts:?}");
        let mut island = cuts[1].islands[0].clone();
        island.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(island, vec![[8.0, 8.0], [8.0, 12.0], [12.0, 8.0], [12.0, 12.0]], "{cuts:?}");
        assert!(area2(&cuts[1].islands[0]) > 0.0, "island counter-clockwise: {:?}", cuts[1].islands);
        assert_eq!((cuts[2].from, cuts[2].to, cuts[2].islands.len()), (8.0, 20.0, 0), "{cuts:?}");
    }

    #[test]
    fn a_removal_piece_in_a_pocket_is_no_boss() {
        // The same deep pocket with a second, deeper pocket in its floor (a removal piece,
        // negative signed volume): no island, the deeper pocket is its own cut.
        let mut inside: Vec<Facet> = Vec::new();
        inside.extend(wall([4.0, 4.0], [4.0, 16.0], 2.0, 20.0, [1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 16.0], [16.0, 4.0], 2.0, 20.0, [-1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 4.0], [4.0, 4.0], 2.0, 20.0, [0.0, 1.0, 0.0]));
        inside.extend(wall([4.0, 16.0], [16.0, 16.0], 2.0, 20.0, [0.0, -1.0, 0.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 4.0, 2.0], [16.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 16.0, 2.0], [4.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        // A deeper pocket x 8..12, y 8..12, floor at z 0.5 (a separate removal piece, its walls
        // facing into its own void, its floor facing up at z 0.5).
        inside.extend(wall([8.0, 8.0], [8.0, 12.0], 0.5, 2.0, [1.0, 0.0, 0.0]));
        inside.extend(wall([12.0, 12.0], [12.0, 8.0], 0.5, 2.0, [-1.0, 0.0, 0.0]));
        inside.extend(wall([12.0, 8.0], [8.0, 8.0], 0.5, 2.0, [0.0, 1.0, 0.0]));
        inside.extend(wall([8.0, 12.0], [12.0, 12.0], 0.5, 2.0, [0.0, -1.0, 0.0]));
        inside.push(([[8.0, 8.0, 0.5], [12.0, 8.0, 0.5], [12.0, 12.0, 0.5]], [0.0, 0.0, 1.0]));
        inside.push(([[8.0, 8.0, 0.5], [12.0, 12.0, 0.5], [8.0, 12.0, 0.5]], [0.0, 0.0, 1.0]));
        let rings = [(Axis::Z, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]])];
        let tris: Vec<[Vec3; 3]> = inside.iter().map(|(t, _)| *t).collect();
        let cx = Context {
            material: &|_| true,
            round: &|_, _, _, _| false,
            rings: &rings,
            triangles: &tris,
            corner: [0.0; 3],
            volume: 5408.0,
            band_boxes: &[],
            bands_off_material: false,
        };
        let (cuts, _, _) = find_cuts(&inside, [20.0, 20.0, 20.0], TOL, &cx).expect("cuts");
        assert!(cuts.iter().all(|c| c.islands.is_empty()), "{cuts:?}");
        // The deeper pocket is its own cut; the wide pocket around it reads in the slabs beside it.
        assert_eq!(cuts.len(), 3, "{cuts:?}");
    }

    #[test]
    fn one_removal_volume_read_twice_is_one_cut() {
        // A slot's two walls read as one cut each, from either end: one cut over both spans.
        let mut cuts = vec![square_cut(2.0, 8.0, 0.0, 6.0), square_cut(2.0, 8.0, 4.0, 10.0)];
        merge_same_axis(&mut cuts, TOL);
        let [cut] = cuts.as_slice() else { panic!("{cuts:?}") };
        assert_eq!((cut.from, cut.to), (0.0, 10.0));
    }

    #[test]
    fn a_deeper_pocket_inside_a_wider_one_keeps_only_its_own_depth() {
        // A wide shallow pocket and a narrower deeper one inside it from the same face: the
        // narrower is cut only below the wider's floor; one wholly within it is dropped.
        let mut cuts = vec![square_cut(0.0, 10.0, 0.0, 2.0), square_cut(3.0, 7.0, 0.0, 3.0), square_cut(4.0, 6.0, 0.5, 1.5)];
        merge_same_axis(&mut cuts, TOL);
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        assert_eq!((cuts[0].from, cuts[0].to), (0.0, 2.0));
        assert_eq!((cuts[1].from, cuts[1].to), (2.0, 3.0));
        // Cuts that only overlap (neither within the other) stay as they are.
        let mut apart = vec![square_cut(0.0, 5.0, 0.0, 2.0), square_cut(3.0, 8.0, 0.0, 2.0)];
        merge_same_axis(&mut apart, TOL);
        assert_eq!(apart.len(), 2);
    }

    /// A closed mesh: the prism over the plan `poly` (counter-clockwise) from z 0 up to the plane
    /// `z = top(y)`.
    fn under_slope(poly: &[P2], top: impl Fn(f64) -> f64) -> Vec<[Vec3; 3]> {
        let mut out = Vec::new();
        let n = poly.len();
        for k in 1..n - 1 {
            let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
            out.push([[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]);
            out.push([[a[0], a[1], top(a[1])], [b[0], b[1], top(b[1])], [c[0], c[1], top(c[1])]]);
        }
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            let (p0, q0, q1, p1) = ([p[0], p[1], 0.0], [q[0], q[1], 0.0], [q[0], q[1], top(q[1])], [p[0], p[1], top(p[1])]);
            out.push([p0, q0, q1]);
            out.push([p0, q1, p1]);
        }
        out
    }

    #[test]
    fn a_wall_whose_top_follows_a_slope_is_one_cut() {
        // A 20 x 20 ramp (an X outline falling from z 10 at y 0 to z 5 at y 20) with a notch
        // through it along Z: the triangle (20, 0), (20, 20), (10, 20), whose one wall runs up to
        // the slope. Its corners make two slabs, 0..5 and 5..10; read at their middles, the upper
        // one stops where the slope falls below it, a second cut. Joined, the notch is one cut over
        // the whole height, which takes nothing more above the slope.
        let top = |y: f64| 10.0 - y / 4.0;
        let triangles = under_slope(&[[0.0, 0.0], [20.0, 0.0], [10.0, 20.0], [0.0, 20.0]], top);
        let len = 5f64.sqrt();
        let n = [2.0 / len, 1.0 / len, 0.0];
        let wall: Vec<Facet> =
            [[[20.0, 0.0, 0.0], [10.0, 20.0, 0.0], [10.0, 20.0, 5.0]], [[20.0, 0.0, 0.0], [10.0, 20.0, 5.0], [20.0, 0.0, 10.0]]]
                .into_iter()
                .map(|t| (t, n))
                .collect();
        let refs: Vec<&Facet> = wall.iter().collect();
        let rings = [(Axis::X, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 5.0], [0.0, 10.0]]])];
        let cx = Context {
            material: &|_| true,
            round: &|_, _, _, _| false,
            rings: &rings,
            triangles: &triangles,
            corner: [0.0; 3],
            volume: 3000.0,
            band_boxes: &[],
            bands_off_material: false,
        };
        let size = [20.0, 20.0, 10.0];
        let middle = slabs_read(&refs, Axis::Z, size, TOL, &cx, &[], SlabRead::Middle).expect("slabs");
        assert_eq!(middle.len(), 2, "{middle:?}");
        let cuts = slabs_read(&refs, Axis::Z, size, TOL, &cx, &[], SlabRead::Merged).expect("joined");
        let [cut] = cuts.as_slice() else { panic!("{cuts:?}") };
        assert_eq!((cut.from, cut.to), (0.0, 10.0));
        assert!((area2(&cut.outline) / 2.0 - 100.0).abs() < 0.5, "{:?}", cut.outline);
        // The join holds only where the mesh holds no material inside the union: over the whole
        // square (no notch) it holds some at every height.
        let notch: Section = (vec![[20.0, 0.0], [20.0, 20.0], [10.0, 20.0]], vec![]);
        assert!(holds_none(&notch, &[2.5, 7.5], Axis::Z, &cx, TOL));
        let solid = under_slope(&[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], top);
        assert!(!holds_none(&notch, &[7.5], Axis::Z, &Context { triangles: &solid, ..cx }, TOL));
    }
}
