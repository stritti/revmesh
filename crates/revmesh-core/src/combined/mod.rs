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

mod cuts;
mod holes;
pub(crate) mod silhouette;
#[cfg(test)]
mod tests;
pub(crate) mod volume;

use silhouette::{P2, area2, segment_distance};

use crate::mesh::{Mesh, Vec3, cross, dot, length, snap_mm, sub};
use crate::reason::Reason;
use crate::recognize::{Axis, CombinedHole, CombinedSpec, Extrusion};

/// The fit tolerance, as for plates: STL coordinates have about seven significant digits.
const REL_TOLERANCE: f64 = 1e-5;
const MIN_TOLERANCE: f64 = 1e-3;

/// A facet is parallel to an axis when its unit normal's component along it is at most this.
const PARALLEL: f64 = 1e-4;

/// At most this many planes, counted roughly (a plane split by rounding may count twice).
const MAX_PLANES: usize = 256;

/// A facet lies on a side when its normal is within this cosine of the side's outward normal.
const SIDE_COS: f64 = 0.9999;

const TILTED: Reason = Reason::new("reason.combined.tilted");
const INSIDE: Reason = Reason::new("reason.combined.inside");

/// The combined extrusion `mesh` is, its bounding box's lowest corner at the origin, and where
/// that corner was. `Err` carries the reason in the user's words.
pub(crate) fn recognize_combined(mesh: &Mesh) -> Result<(CombinedSpec, Vec3), Reason> {
    let bounds = mesh.bounds().ok_or(Reason::new("reason.mesh.empty"))?;
    let size = bounds.size().map(snap_mm);
    let tol = (size.iter().copied().fold(0.0, f64::max) * REL_TOLERANCE).max(MIN_TOLERANCE);
    // The facets with their unit normals, the box's corner moved to the origin.
    let all: Vec<([Vec3; 3], Vec3)> = mesh
        .triangles
        .iter()
        .filter_map(|t| {
            let t = t.map(|p| sub(p, bounds.min));
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = length(n);
            (len > tol * tol).then(|| (t, n.map(|c| c / len)))
        })
        .collect();
    // The bores' walls are set aside: an exporter may tilt their facets a little to every axis.
    let (mut bores, mut facets, _) = holes::find_bores(&all, tol);
    let (chamfers, cones) = holes::find_chamfers(&mut bores, &mut facets, size, tol);
    if facets.iter().any(|(_, n)| n.iter().all(|c| c.abs() > PARALLEL)) {
        return Err(TILTED);
    }
    // An outline of straight sides has few planes; a faceted curve has one per facet.
    let planes: std::collections::HashSet<[i64; 4]> = facets
        .iter()
        .map(|(t, n)| {
            let q = |v: f64, step: f64| (v / step).round() as i64;
            [q(n[0], 1e-3), q(n[1], 1e-3), q(n[2], 1e-3), q(dot(*n, t[0]), 16.0 * tol)]
        })
        .collect();
    if planes.len() > MAX_PLANES {
        return Err(Reason::new("reason.combined.too_many_planes").with("max", MAX_PLANES));
    }
    let mut extrusions = Vec::new();
    for axis in Axis::ALL {
        // The facets facing along the axis, in its profile coordinates, and each bore across it as
        // the rectangle it covers (its wall's facets, nearly edge on at its sides, would fray the
        // silhouette; along its own axis it covers nothing).
        let mut front: Vec<[P2; 3]> = facets
            .iter()
            .filter(|(_, n)| axis.rotate(*n)[2] > PARALLEL)
            .map(|(t, _)| {
                t.map(|p| {
                    let q = axis.rotate(p);
                    [q[0], q[1]]
                })
            })
            .collect();
        front.extend(bores.iter().filter(|b| b.axis != axis).flat_map(|b| b.across(axis)));
        front.extend(chamfer_front(axis, &cones));
        // One boundary (counter-clockwise) and the openings through it (clockwise).
        let rings = silhouette::loops(&front, tol)?;
        let (mut outer, mut openings): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
        if outer.len() != 1 {
            return Err(Reason::new("reason.combined.silhouette_not_one").with("axis", axis.letter()));
        }
        // A transverse bore's rectangle may cover this axis's own bore mouth (crossing bores,
        // roadmap 3.12): keep the mouth as an opening anyway.
        keep_covered_mouths(axis, &bores, size, tol, &mut openings);
        let outline = outer.remove(0);
        let snap = |ring: Vec<P2>| -> Vec<P2> { ring.into_iter().map(|p| p.map(snap_mm)).collect() };
        let outline = snap(outline);
        let cutouts: Vec<Vec<P2>> = openings
            .into_iter()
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
        extrusions.push(Extrusion { axis, outline, cutouts });
    }
    // What lies inside the outlines' intersection must be cuts into it.
    let base = CombinedSpec { size, extrusions: extrusions.clone(), cuts: Vec::new(), holes: Vec::new() };
    let inside: Vec<([Vec3; 3], Vec3)> = facets.iter().filter(|(t, n)| !on_boundary(&base, t, *n, tol)).copied().collect();
    let cuts = cuts::find_cuts(&inside, size, tol)?;
    if extrusions.len() < 2 && cuts.is_empty() {
        return Err(Reason::new("reason.combined.not_two_axes"));
    }
    if extrusions.is_empty() {
        // A box with cuts into it: the box is the outline along Z.
        extrusions.push(Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [size[0], 0.0], [size[0], size[1]], [0.0, size[1]]],
            cutouts: Vec::new(),
        });
    }
    let spec = CombinedSpec { size, extrusions, cuts, holes: Vec::new() };
    if !facets.iter().all(|(t, n)| on_boundary(&spec, t, *n, tol)) {
        return Err(INSIDE);
    }
    let area: f64 = mesh.triangles.iter().map(|t| length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0).sum();
    // The chamfers on the bores' mouths are no outline's: taken out as true cones.
    let chamfered: f64 = bores.iter().zip(&chamfers).flat_map(|(b, c)| c.map(|c| crate::recognize::chamfer_volume(b.r, c))).sum();
    let (found, measured) = (spec.volume() - chamfered, mesh.volume());
    // Within a skin of the tolerance over the surface, and, for a thin part whose skin is much of
    // it, within the 1% every recognised part's volume keeps.
    if (found - measured).abs() > tol * area || !crate::check::volume_matches(found, measured) {
        return Err(Reason::new("reason.combined.volume").with("found", format!("{found:.1}")).with("measured", format!("{measured:.1}")));
    }
    // The holes' true circles hold more than their facets did; a coarsely faceted bore may change
    // the volume past the 1% every recognised part keeps.
    let spec = with_holes(spec, &bores, &chamfers, tol)?;
    let rounded = spec.volume();
    if !crate::check::volume_matches(rounded, measured) {
        return Err(Reason::new("reason.combined.coarse_holes")
            .with("found", format!("{rounded:.1}"))
            .with("measured", format!("{measured:.1}")));
    }
    Ok((spec, bounds.min.map(snap_mm)))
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
fn with_holes(mut spec: CombinedSpec, bores: &[holes::Bore], chamfers: &[[f64; 2]], tol: f64) -> Result<CombinedSpec, Reason> {
    let size = spec.size;
    for (bore, chamfer) in bores.iter().zip(chamfers) {
        let chamfer = chamfer.map(snap_mm);
        let a = bore.axis.index();
        let (centre, d) = (bore.centre.map(snap_mm), snap_mm(2.0 * bore.r));
        let opening = spec.extrusions.iter_mut().filter(|e| e.axis == bore.axis).find_map(|e| {
            let k = e.cutouts.iter().position(|c| bore.matches(c, 2.0 * tol))?;
            Some(e.cutouts.remove(k))
        });
        let hole = if opening.is_some() {
            CombinedHole { axis: bore.axis, centre, d, from: 0.0, to: size[a], chamfer }
        } else {
            let k = spec
                .cuts
                .iter()
                .position(|c| c.axis == bore.axis && bore.matches(&c.outline, 2.0 * tol) && (c.from <= tol || c.to >= size[a] - tol))
                .ok_or(Reason::new("reason.combined.hole"))?;
            let cut = spec.cuts.remove(k);
            CombinedHole { axis: bore.axis, centre, d, from: cut.from, to: cut.to, chamfer }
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
        spec.extrusions.push(Extrusion { axis: Axis::Z, outline: vec![[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]], cutouts: Vec::new() });
    }
    spec.holes.sort_by(|p, q| {
        p.axis.index().cmp(&q.axis.index()).then(p.centre[0].total_cmp(&q.centre[0])).then(p.centre[1].total_cmp(&q.centre[1]))
    });
    Ok(spec)
}

/// Whether the facet `t` (normal `n`) lies on the boundary: each of its corners, the middles of
/// its sides and its centre on the bounding box, on a cut's end or wall, or on a side of an
/// outline, each facing the way the facet does. (One flat face of the part may be several of
/// those, and an exporter's facet may span them.)
fn on_boundary(spec: &CombinedSpec, t: &[Vec3; 3], n: Vec3, tol: f64) -> bool {
    let mid = |a: Vec3, b: Vec3| [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
    let centre = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
    let points = [t[0], t[1], t[2], mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0]), centre];
    points.iter().all(|p| point_on_boundary(spec, *p, n, tol))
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
