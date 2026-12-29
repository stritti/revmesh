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

mod cells;
mod merge;
mod pieces;
pub(crate) mod sections;
mod slabs;
#[cfg(test)]
mod tests;

use cells::split_explain;
use merge::{corner, merge_same_axis, outlines_overlap, within_cut, world_box};
use pieces::{absorb_boss, meet_open_runs, needle_box, piece_volume, read_pieces, root, slit_sheet, whole_inside};
pub(super) use sections::SectionCache;
pub(super) use slabs::on_cut;
use slabs::{bounds, cut_along, inside_or_on, same_ring, slabs};

use super::silhouette::{P2, area2};
use crate::mesh::Vec3;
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
    /// The sections of `triangles` read so far.
    pub(super) sections: &'a SectionCache,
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

#[cfg(test)]
pub(crate) fn piece_volume_for_test(facets: &[Facet]) -> Option<f64> {
    piece_volume(facets).map(f64::abs)
}
