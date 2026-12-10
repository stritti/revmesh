//! A round or 45° chamfer on some of a combined part's top edges (the Z outline's sides at
//! `z = size[2]`, roadmap 8.4) or its bottom edges (`z = 0`): the band of facets between the face
//! and a crease at constant `z` away from it, hanging off some of those sides. The band's facets
//! face out of the part but are not flat, so they are set aside before the silhouettes are built
//! (like the bores' walls); the sharp core is recognised as usual — with the walls' border loop
//! fed into every silhouette, so each outline is the full one — and the band is then verified
//! against the recognised part's edges there: every band facet must lie on the quarter cylinder
//! (a round) or the 45° plane (a chamfer) of one carried edge, or on the sphere octant where two
//! carried edges meet at a vertical corner rounded with the same radius.

use crate::geom2d::{P2, distance, dot, sub};
use crate::mesh::Vec3;
use crate::reason::Reason;
use crate::recognize::{ArcSide, Axis, CombinedSpec, Extrusion, TopEdge};

use super::BAND;

/// A detected band at the top (`z = size[2]`) or bottom (`z = 0`): the set-aside facets.
pub(crate) struct Band {
    /// The band's facets with their normals.
    pub facets: Vec<([Vec3; 3], Vec3)>,
    /// The band facets' indices in the facet list they were found in.
    pub indices: Vec<usize>,
}

/// The band of the candidate facets `indices` in `facets`: the set-aside facets at one level (the
/// caller clusters and classifies them — at the top or bottom face for `edges`, at a mid-height
/// step for `steps`).
pub(crate) fn band_from(facets: &[([Vec3; 3], Vec3)], indices: Vec<usize>) -> Band {
    Band { facets: indices.iter().map(|&i| facets[i]).collect(), indices }
}

/// What a band facet hangs off: side `i` of the Z outline, or a corner (a blend).
enum Off {
    Side,
    Corner,
}

/// The side frame of the Z outline: start corner, length, outward unit normal (the outline runs
/// counter-clockwise, so the interior lies to the left), and the arc when the side is one.
fn side_frame(e: &Extrusion, i: usize) -> (P2, f64, P2, Option<ArcSide>) {
    let n = e.outline.len();
    let (a, b) = (e.outline[i], e.outline[(i + 1) % n]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    let outward = if len > 0.0 { [d[1] / len, -d[0] / len] } else { [0.0, 0.0] };
    (a, len, outward, e.arcs.get(i).copied().flatten())
}

/// The distance from `q` to the side from `a` to `b` (an arc side's circle within its sweep, else
/// its endpoints).
fn side_distance(q: P2, a: P2, b: P2, arc: Option<ArcSide>) -> f64 {
    if let Some(arc) = arc {
        let dc = distance(q, arc.centre);
        let ang_q = (q[1] - arc.centre[1]).atan2(q[0] - arc.centre[0]);
        let ang_a = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
        let sweep = arc.sweep(a, b);
        let mut t = ang_q - ang_a;
        while sweep >= 0.0 && t < -1e-9 {
            t += std::f64::consts::TAU;
        }
        while sweep < 0.0 && t > 1e-9 {
            t -= std::f64::consts::TAU;
        }
        if t >= -1e-9 && t <= sweep.abs() + 1e-9 { (dc - arc.r).abs() } else { dc.min(distance(q, a)).min(distance(q, b)) }
    } else {
        let ab = [b[0] - a[0], b[1] - a[1]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if len2 > 0.0 { dot(sub(q, a), ab) / len2 } else { 0.0 };
        distance(q, [a[0] + ab[0] * t.clamp(0.0, 1.0), a[1] + ab[1] * t.clamp(0.0, 1.0)])
    }
}

/// Whether `q` lies within the sweep of the arc side from `a` to `b` (seen from its centre).
fn within_sweep(q: P2, a: P2, b: P2, arc: ArcSide, tol: f64) -> bool {
    let ang = |p: P2| (p[1] - arc.centre[1]).atan2(p[0] - arc.centre[0]);
    let sweep = arc.sweep(a, b);
    let t = (ang(q) - ang(a)).rem_euclid(std::f64::consts::TAU);
    let t = if sweep < 0.0 && t > 1e-9 { t - std::f64::consts::TAU } else { t };
    // The tolerance as an angle at the point's own distance from the axis.
    let slack = 2.0 * tol / distance(q, arc.centre).max(tol);
    if sweep >= 0.0 { t <= sweep + slack || t >= std::f64::consts::TAU - slack } else { t >= sweep - slack }
}

/// What the plan point `q` hangs off: the nearest side, or the nearer corner when that is closer.
fn off_of(e: &Extrusion, q: P2) -> Off {
    let n = e.outline.len();
    let mut best_side: Option<(usize, f64)> = None;
    for i in 0..n {
        let (a, _, _, arc) = side_frame(e, i);
        let b = e.outline[(i + 1) % n];
        let d = side_distance(q, a, b, arc);
        if best_side.is_none_or(|(_, bd)| d < bd) {
            best_side = Some((i, d));
        }
    }
    let mut best_corner: Option<(usize, f64)> = None;
    for (c, &corner) in e.outline.iter().enumerate() {
        let d = distance(q, corner);
        if best_corner.is_none_or(|(_, bd)| d < bd) {
            best_corner = Some((c, d));
        }
    }
    match (best_side, best_corner) {
        (Some((_, sd)), Some((_, cd))) if cd < sd => Off::Corner,
        (Some(_), _) => Off::Side,
        (None, _) => Off::Corner,
    }
}

/// The band `band` at the top face (`at_top`) or the bottom face verified against the recognised
/// sharp `spec` (its Z outline with arc sides), the part's bounding box's corner at the origin:
/// the treatment it carries, or `Err` when the band is no round or 45° chamfer on some of those
/// edges (the part is refused as before).
#[allow(clippy::too_many_lines)] // one verification's checks, one result
pub(crate) fn verify_band(spec: &CombinedSpec, band: &Band, tol: f64, at_top: bool) -> Result<Option<TopEdge>, Reason> {
    let unsupported =
        || Reason::new(if at_top { "reason.combined.top_edge_unsupported" } else { "reason.combined.bottom_edge_unsupported" });
    let z_ext = spec.extrusions.iter().find(|e| e.axis == Axis::Z).ok_or(BAND)?;
    let size = spec.size;
    // The face the band hangs off, and the sign of the depth away from it (+1 down from the top).
    let edge_z = if at_top { size[2] } else { 0.0 };
    let s = if at_top { 1.0 } else { -1.0 };
    let n = z_ext.outline.len();
    // One value for every carried edge: the band's crease is `r` away from the face.
    let extremum = |t: &[Vec3; 3]| {
        t.iter().map(|p| p[2]).fold(if at_top { f64::INFINITY } else { f64::NEG_INFINITY }, if at_top { f64::min } else { f64::max })
    };
    let r = if at_top {
        edge_z - band.facets.iter().map(|(t, _)| extremum(t)).fold(f64::INFINITY, f64::min)
    } else {
        band.facets.iter().map(|(t, _)| extremum(t)).fold(f64::NEG_INFINITY, f64::max) - edge_z
    };
    if r <= tol {
        return Err(BAND);
    }
    // Which sides carry the band, and whether every band facet is a round or every one a chamfer
    // (all at one angle, measured from the face).
    let mut carried = vec![false; n];
    let mut any = false;
    let mut any_round = false;
    let mut chamfer_angle: Option<f64> = None;
    // Every facet verified as a chamfer strip, re-checked against the retained common angle below.
    let mut chamfer_facets: Vec<(usize, usize)> = Vec::new();
    // The arc sides whose own strip (a torus or cone, not a corner blend) carries the band.
    let mut arc_strips = vec![false; n];
    for (fi, (t, nrm)) in band.facets.iter().enumerate() {
        if t.iter().any(|p| s * (p[2] - edge_z) < -r - tol) {
            return Err(BAND); // beyond the crease: no band at this face
        }
        let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
        let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
        // The facet may lie beside any side (with a wide band the nearest side is not always
        // the treating one): it is a strip facet of side `i` when it lies within the band's
        // width of the side's line and along it, and on that side's quarter cylinder (a round)
        // or chamfer plane (a chamfer).
        let mut facet_round = false;
        let mut facet_chamfer = false;
        for i in 0..n {
            let (a, len, outward, arc) = side_frame(z_ext, i);
            if let Some(arc) = arc {
                // A convex arc side wider than the band (a clip's round end): its strip is the
                // same chamfer swept round the arc's axis — a cone — so the facet's offset from
                // the side is its plan distance from the arc's circle.
                // A rounded corner of the band's own radius is a blend, checked below.
                let b = z_ext.outline[(i + 1) % n];
                if arc.cw
                    || arc.r <= r + tol
                    || !plan.iter().all(|&p| side_distance(p, a, b, Some(arc)) <= r / 5f64.to_radians().tan() + tol)
                {
                    continue;
                }
                let off_of_p = |p: &Vec3| distance([p[0], p[1]], arc.centre) - arc.r;
                let within = plan.iter().all(|&p| within_sweep(p, a, b, arc, tol));
                if !within || !t.iter().all(|p| off_of_p(p) <= tol) {
                    continue;
                }
                // A chamfer only: a round's strip round an arc (a torus) is not verified on any
                // real part yet, so such a band stays refused. The facet's angle from the face is
                // its depth over its plan offset, and its corners must lie on the cone at the
                // band's one common angle (the first one found).
                let deep = t.iter().max_by(|p, q| off_of_p(p).total_cmp(&off_of_p(q))).copied().unwrap_or(t[0]);
                let shallow = t.iter().min_by(|p, q| off_of_p(p).total_cmp(&off_of_p(q))).copied().unwrap_or(t[0]);
                let du = off_of_p(&deep) - off_of_p(&shallow);
                if du.abs() <= tol {
                    continue;
                }
                let angle = chamfer_angle.unwrap_or_else(|| ((s * (shallow[2] - deep[2])) / du).atan().to_degrees());
                let tan = angle.to_radians().tan();
                if (5.0..85.0).contains(&angle) && t.iter().all(|p| (tan * off_of_p(p) + s * (p[2] - edge_z) + r).abs() <= tol) {
                    if chamfer_angle.is_none() {
                        chamfer_angle = Some(angle);
                    }
                    facet_chamfer = true;
                    carried[i] = true;
                    arc_strips[i] = true;
                }
                continue;
            }
            if len <= tol {
                continue;
            }
            let b = z_ext.outline[(i + 1) % n];
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let along: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), u)).collect();
            let off: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), outward)).collect();
            // A chamfer's strip is one plane through the band's two tangent points at the
            // facet's own angle φ from the face (roadmap 8.4: any angle, not only 45°): with `u`
            // the plan offset along the outward normal and `W` the signed depth from the face,
            // the plane is u·tan φ + W = -r (`r` the band's depth; at 45° the leg equals the
            // depth and this is u + W = -r). A round's facet can share the normal, but its
            // corners lie on the cylinder, not in that plane.
            let m = nrm[0] * outward[0] + nrm[1] * outward[1];
            // The strip plane's angle from the face (horizontal): the normal is that angle's
            // complement, so atan2 of the horizontal over the vertical part. A real chamfer's
            // plane is well off the vertical (a round's facets near the top tangent have
            // near-horizontal normals, i.e. plane angles near 90°); the supported range is
            // 5°–85°, and its horizontal leg is r / tan φ — larger than the depth `r` below 45°.
            let angle = m.atan2(s * nrm[2]).to_degrees();
            let beside = off.iter().all(|&o| o >= -r - tol && o <= tol) && along.iter().all(|&d| d >= -r - tol && d <= len + r + tol);
            if !beside {
                continue;
            }
            if m > 0.5 && (5.0..85.0).contains(&angle) {
                let tan = angle.to_radians().tan();
                let on_plane = t.iter().all(|p| (tan * dot(sub([p[0], p[1]], a), outward) + s * (p[2] - edge_z) + r).abs() <= tol);
                if on_plane {
                    if chamfer_angle.is_none() {
                        chamfer_angle = Some(angle);
                    }
                    facet_chamfer = true;
                    carried[i] = true;
                    chamfer_facets.push((i, fi));
                    // A verified chamfer plane is not also a round: a chamfer's corners lie on
                    // the tangent boundaries, which also satisfy the cylinder test below.
                    continue;
                }
            }
            // The radial distance to the quarter cylinder's axis, in the plane across the edge.
            let on_round = t.iter().all(|p| {
                let across = dot(sub([p[0], p[1]], a), outward) + r;
                let dz = p[2] - (edge_z - s * r);
                ((across * across + dz * dz).sqrt() - r).abs() <= tol
            });
            if on_round {
                facet_round = true;
                carried[i] = true;
            }
        }
        if facet_round {
            any = true;
            any_round = true;
        }
        if facet_chamfer {
            any = true;
        }
        if !facet_round && !facet_chamfer && !matches!(off_of(z_ext, q), Off::Corner) {
            return Err(BAND); // no side's strip, not a corner blend
        }
    }
    if !any {
        return Err(BAND);
    }
    if any_round && chamfer_angle.is_some() {
        return Err(unsupported()); // one band, both a round and a chamfer
    }
    let chamfer = chamfer_angle;
    // Every chamfer strip must lie on the one retained common angle's plane, within the
    // geometric tolerance: strips at angles differing by less than a degree are not accepted,
    // only the first angle is emitted for every carried edge.
    if let Some(common) = chamfer {
        let tan = common.to_radians().tan();
        for &(i, fi) in &chamfer_facets {
            let (a, _, outward, _) = side_frame(z_ext, i);
            let (t, _) = &band.facets[fi];
            let on_common = t.iter().all(|p| (tan * dot(sub([p[0], p[1]], a), outward) + s * (p[2] - edge_z) + r).abs() <= tol);
            if !on_common {
                return Err(unsupported());
            }
        }
    }
    // With arc sides in the outline a rounded corner is one arc side between two straight ones
    // (`with_arcs`), not an arc at every corner. Carried straight sides never share a corner
    // unless every straight side is carried; then every arc side is a corner blend and must have
    // radius `r` (the sphere octant), verified below.
    let straight = |i: usize| z_ext.arcs.get(i).is_none_or(Option::is_none);
    let all = n > 0 && (0..n).filter(|&i| straight(i)).all(|i| carried[i]);
    // An arc side with a strip of its own is carried like a straight side, and only all round:
    // the strip's ends would otherwise need a cap the volume does not account for.
    if arc_strips.iter().any(|&a| a) && !(all && (0..n).all(|i| straight(i) || carried[i])) {
        return Err(unsupported());
    }
    let arcs: Vec<usize> = (0..n).filter(|&i| !straight(i) && !arc_strips[i]).collect();
    if !all {
        if arcs.iter().any(|&i| carried[(i + 1) % n] || carried[(i + n - 1) % n]) {
            return Err(unsupported());
        }
        for i in 0..n {
            if straight(i) && carried[i] && carried[(i + 1) % n] {
                return Err(unsupported());
            }
        }
    } else if arcs.iter().any(|&i| !z_ext.arcs[i].is_some_and(|a| (a.r - r).abs() <= tol)) {
        return Err(unsupported());
    }
    // The corner blends: where every straight side is carried and an arc side of radius `r` is a
    // rounded corner, the band facets in the blend's exterior quadrant (beyond both adjacent
    // straight sides' lines) must lie on the sphere octant about the arc's centre, `r` away from
    // the face.
    if all {
        for &i in &arcs {
            let Some(arc) = z_ext.arcs.get(i).copied().flatten() else { continue };
            let (_, _, oa, _) = side_frame(z_ext, (i + n - 1) % n);
            let (_, _, ob, _) = side_frame(z_ext, (i + 1) % n);
            let centre3 = [arc.centre[0], arc.centre[1], edge_z - s * r];
            for (t, _) in &band.facets {
                let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
                let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
                if distance(q, arc.centre) > r + tol {
                    continue;
                }
                let d = sub(q, arc.centre);
                if dot(d, oa) < -tol || dot(d, ob) < -tol {
                    continue; // a straight strip's facet inside the disk, short of the quadrant
                }
                for p in t {
                    let dd = [p[0] - centre3[0], p[1] - centre3[1], p[2] - centre3[2]];
                    if (dd[0] * dd[0] + dd[1] * dd[1] + dd[2] * dd[2]).sqrt() - r > tol {
                        return Err(unsupported());
                    }
                }
            }
        }
    }
    // In the all-carried case the rounded corners' top edges (their arc sides) carry the
    // treatment too; they are the sphere octant blends verified above.
    if all {
        for &i in &arcs {
            carried[i] = true;
        }
    }
    // The strip's plan width: the round's radius, or the chamfer's horizontal leg `r / tan φ`
    // (wider than the depth `r` below 45°).
    let leg = chamfer.map_or(r, |deg| r / deg.to_radians().tan());
    // No opening in the top face may come within the strip's width of a carried straight edge
    // (the strip would cut it).
    for i in 0..n {
        if !carried[i] || !straight(i) {
            continue;
        }
        let (a, _, _, arc) = side_frame(z_ext, i);
        let b = z_ext.outline[(i + 1) % n];
        let near = |p: P2, margin: f64| side_distance(p, a, b, arc) < leg + margin - tol;
        for ring in &z_ext.cutouts {
            if ring.iter().any(|&p| near(p, 0.0)) {
                return Err(unsupported());
            }
        }
        for h in spec.holes.iter().filter(|h| h.axis == Axis::Z && h.through(size)) {
            if near(h.centre, h.d / 2.0) {
                return Err(unsupported());
            }
        }
    }
    // Full coverage: every carried straight side is treated along its length, within the corner
    // zones.
    for i in 0..n {
        if !carried[i] || !straight(i) {
            continue;
        }
        let (a, len, _, _) = side_frame(z_ext, i);
        let b = z_ext.outline[(i + 1) % n];
        let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let outward = [u[1], -u[0]];
        let mut reach = 0.0_f64;
        let mut intervals: Vec<(f64, f64)> = Vec::new();
        for (t, _) in &band.facets {
            let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
            let along: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), u)).collect();
            let off: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), outward)).collect();
            // The facet lies beside the side when it is within the strip's plan width inwards
            // from the side's line (the band spans from the full outline in to the face's edge).
            if off.iter().all(|&o| o >= -leg - tol && o <= tol) && along.iter().all(|&d| d >= -leg - tol && d <= len + leg + tol) {
                intervals
                    .push((along.iter().copied().fold(f64::INFINITY, f64::min), along.iter().copied().fold(f64::NEG_INFINITY, f64::max)));
            }
        }
        intervals.sort_by(|x, y| x.0.total_cmp(&y.0));
        for &(lo, hi) in &intervals {
            if lo <= reach + tol {
                reach = reach.max(hi);
            }
        }
        if reach < len - leg - tol {
            return Err(unsupported());
        }
    }
    Ok(Some(TopEdge { r: crate::mesh::snap_mm(r), chamfer, carried }))
}

/// The volume a round or 45° chamfer of value `v` on the carried sides of the Z outline at the
/// top or bottom face removes from the sharp part (roadmap 8.4): per unit side length ∫₀^v g(t) dt — `per_unit` —
/// with `g` the strip's plan width at depth `t` (`v − √(2vt − t²)` for a round, `v − t` for a
/// 45° chamfer), and ∫₀^v g(t)² dt — `i2`. With only some sides carried (never two sharing a
/// corner, all corners sharp) the strips run flush into the corner planes. With every side
/// carried the cross-section at depth `t` is the outline eroded by `g(t)`: sharp corners mitre
/// (overlap `g(t)²·tan(turn/2)` per corner, the turn signed), corners rounded with radius `v`
/// blend as sphere octants (Steiner: `π·g(t)²` all round).
pub(crate) fn edge_removed(v: f64, chamfer: Option<f64>, outline: &Extrusion, carried: &[bool]) -> f64 {
    // A chamfer at angle φ from the face removes ½·leg·depth per unit length; `v` is the band's
    // depth, the horizontal leg is v / tan φ, so the cross-section is v² / (2 tan φ).
    let cot = chamfer.map(|deg| deg.to_radians().tan().recip());
    let per_unit = match cot {
        Some(c) => v * v / 2.0 * c,
        None => v * v * (1.0 - std::f64::consts::FRAC_PI_4),
    };
    // i2 = ∫₀^v g(t)² dt with the chamfer's plan width g(t) = (v − t)·cot φ, so v³·cot²φ / 3.
    let i2 = match cot {
        Some(c) => v * v * v / 3.0 * c * c,
        None => v * v * v * (5.0 / 3.0 - std::f64::consts::PI / 2.0),
    };
    let n = outline.outline.len();
    let side_len = |i: usize| -> f64 {
        let (a, b) = (outline.outline[i], outline.outline[(i + 1) % n]);
        match outline.arcs.get(i).copied().flatten() {
            Some(arc) => arc.r * arc.sweep(a, b).abs(),
            None => distance(a, b),
        }
    };
    let perimeter: f64 = (0..n).map(side_len).sum();
    if !carried.iter().all(|&c| c) {
        return per_unit * (0..n).filter(|&i| carried[i]).map(side_len).sum::<f64>();
    }
    // With every side carried the cross-section at depth `t` is the outline eroded by `g(t)`:
    // A(⊖g) = A − g·L + g²·Σκ, with κ = tan(turn/2) at a sharp corner (mitre) and κ = sweep/2
    // at a rounded one (sphere octant; a full turn of rounded corners sums to π, as Steiner's).
    let kappa: f64 = (0..n)
        .map(|i| {
            let (a, b) = (outline.outline[i], outline.outline[(i + 1) % n]);
            if let Some(arc) = outline.arcs.get(i).copied().flatten() {
                arc.sweep(a, b).abs() / 2.0
            } else {
                let prev = outline.outline[(i + n - 1) % n];
                let (u, w) = (sub(outline.outline[i], prev), sub(b, outline.outline[i]));
                ((crate::geom2d::cross(u, w)).atan2(crate::geom2d::dot(u, w)) / 2.0).tan()
            }
        })
        .sum();
    per_unit * perimeter - i2 * kappa
}
