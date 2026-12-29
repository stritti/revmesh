//! Straight round holes through a lathe (roadmap 11.5, issue #290): a turned part — a flange, a
//! hub, a pulley — drilled with holes that are no part of the turn: bolt holes on a pitch circle
//! along the axis, a cross hole through the hub at any angle about it. The holes are set aside,
//! the rest is read as a lathe ([`super::lathe`]) and each hole is cut again as a cylinder.
//!
//! A hole is a smooth patch of the mesh (facets meeting at under [`SMOOTH_COS`]) that holds facets
//! the turn cannot explain — their normal leans out of the plane through the axis — and that fits
//! one cylinder of any axis, every corner on it, every normal pointing into it (a hole, not a
//! pin). The patches on one line with one radius are one hole, cut from the first corner to the
//! last along it. A hole must run through: its rims lie on the turned surfaces, which the lathe's
//! vertex check verifies; a blind hole's floor lies off them and is refused there. The meridian
//! cut is turned to an angle no hole's facets reach, so the profile is read where the part is
//! whole; the turned volume less what the holes take out must match the mesh's.

#![allow(clippy::many_single_char_names)] // facets f, normals n, corners p, as in the geometry

use std::f64::consts::PI;

use crate::geom2d::P2;
use crate::mesh::{Vec3, cross, dot, length, sub};
use crate::surface::{CurvedSurface, Facet};

/// Facets meeting at a smaller angle than this (35°) are one smooth patch: a hole's wall is one
/// patch, its rims (where it meets a face or a turned wall nearly square) part it from the rest.
const SMOOTH_COS: f64 = 0.819_152_044_288_991_8;

/// How far a turned surface's facet normal may lean out of the plane through the axis and its
/// centroid: half the widest facet span ([`super::lathe`]'s 31°), plus slack. A hole's wall leans
/// further on most of its facets.
const MERIDIONAL_SIN: f64 = 0.32;

/// The angles tried for the meridian cut when a hole through the axis leaves no free gap.
const ANGLE_STEPS: usize = 72;

/// The floor of the strict band every corner of a hole's wall must lie in (single-precision
/// exports), as the lathe's own vertex tolerance.
const STRICT_FLOOR: f64 = 0.005;

/// The fewest facets a patch must hold to propose a hole's cylinder.
const MIN_PATCH: usize = 6;

/// Equal-area rings and spokes of the sample grid across a hole, and the steps along it before
/// the boundary crossings are bisected, for the volume the holes take out.
const VOLUME_RINGS: usize = 8;
const VOLUME_SPOKES: usize = 32;

/// The most rings across a hole (a wide hole in a part of short sides).
const MAX_VOLUME_RINGS: usize = 64;
const VOLUME_STEPS: usize = 128;

/// The most steps along one line of a hole (a very thin wall in a very long hole).
const MAX_VOLUME_STEPS: usize = 8192;

/// The holes found and, per facet, whether it lies on one's wall.
pub(crate) type FoundHoles = (Vec<LatheHole>, Vec<bool>);

/// A straight round hole through a lathe, in the lathe's own frame: `x`, `y` across the axis from
/// it, `z` along it from the part's low end (the profile's `h`).
#[derive(Debug, Clone, PartialEq)]
pub struct LatheHole {
    /// The centre of the cylinder's first end.
    pub origin: Vec3,
    /// The unit direction from the first end to the second.
    pub dir: Vec3,
    /// The radius.
    pub radius: f64,
    /// The length from end to end.
    pub length: f64,
}

impl LatheHole {
    /// Whether the point (lathe frame) lies inside the hole's cylinder.
    fn contains(&self, p: Vec3) -> bool {
        let d = sub(p, self.origin);
        let s = dot(d, self.dir);
        if s < 0.0 || s > self.length {
            return false;
        }
        let off = [d[0] - s * self.dir[0], d[1] - s * self.dir[1], d[2] - s * self.dir[2]];
        dot(off, off) <= self.radius * self.radius
    }
}

/// The point-in-profile test in `(r, h)` (even–odd rule) on the faceted profile `poly`.
pub(crate) fn in_profile(poly: &[P2], q: P2) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

/// Whether the facet lies on the wall of the hole about the line (`centre`, unit `axis`) of
/// `radius`: every corner on the cylinder, the normal square to the axis and pointing into it.
pub(crate) fn on_wall(f: &Facet, centre: Vec3, axis: Vec3, radius: f64, atol: f64) -> bool {
    let off = |p: Vec3| {
        let d = sub(p, centre);
        let s = dot(d, axis);
        [d[0] - s * axis[0], d[1] - s * axis[1], d[2] - s * axis[2]]
    };
    let (t, n) = f;
    let band = atol.max(0.02 * radius);
    if !t.iter().all(|p| (length(off(*p)) - radius).abs() <= band) || dot(*n, axis).abs() > 0.2 {
        return false;
    }
    let c = off([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0));
    let l = length(c);
    l > 0.0 && dot(*n, c) / l < -0.8
}

/// An orthonormal pair across the unit direction `d`.
fn basis(d: Vec3) -> (Vec3, Vec3) {
    let e = if d[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = cross(d, e);
    let l = length(u);
    let u = u.map(|c| c / l);
    (u, cross(d, u))
}

/// The volume the holes take out of the part turned from `poly` (`(r, h)` about the frame's `z`
/// axis): over an equal-area grid across each hole, the length of each line along it that lies in
/// the turned part and in no earlier hole, its ends bisected to the boundary. `min_side` is the
/// profile's shortest side: the steps along a line stay under half of it.
pub(crate) fn holes_volume(poly: &[P2], holes: &[LatheHole], min_side: f64) -> f64 {
    let mut total = 0.0;
    for (i, hole) in holes.iter().enumerate() {
        let (u, v) = basis(hole.dir);
        let material = |p: Vec3| in_profile(poly, [p[0].hypot(p[1]), p[2]]) && !holes[..i].iter().any(|h| h.contains(p));
        // Steps of at most half the profile's shortest side, so a thin wall the line crosses
        // between two steps is not missed (both ends outside it).
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a bounded step count
        let steps = ((hole.length / (min_side / 2.0)).ceil() as usize).clamp(VOLUME_STEPS, MAX_VOLUME_STEPS);
        let step = hole.length / steps as f64;
        let mut sum = 0.0;
        // Rings finer than an eighth of the profile's shortest side across a wide hole, so a
        // boundary of the turned part across the hole (a bore it cuts into) is resolved.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a bounded ring count
        let rings = ((8.0 * hole.radius / min_side).ceil() as usize).clamp(VOLUME_RINGS, MAX_VOLUME_RINGS);
        let spokes = rings * VOLUME_SPOKES / VOLUME_RINGS;
        for ring in 0..rings {
            let rho = hole.radius * ((ring as f64 + 0.5) / rings as f64).sqrt();
            for spoke in 0..spokes {
                let phi = 2.0 * PI * (spoke as f64 + 0.5) / spokes as f64;
                let base = [0, 1, 2].map(|k| hole.origin[k] + rho * (phi.cos() * u[k] + phi.sin() * v[k]));
                let at = |s: f64| [0, 1, 2].map(|k| base[k] + s * hole.dir[k]);
                // Step along the line; where the material test flips between two steps, bisect.
                let mut prev = material(at(0.0));
                let mut enter = if prev { Some(0.0) } else { None };
                for k in 1..=steps {
                    let s = k as f64 * step;
                    let now = material(at(s));
                    if now != prev {
                        let (mut lo, mut hi) = (s - step, s);
                        for _ in 0..30 {
                            let mid = f64::midpoint(lo, hi);
                            if material(at(mid)) == prev { lo = mid } else { hi = mid }
                        }
                        let edge = f64::midpoint(lo, hi);
                        if now {
                            enter = Some(edge);
                        } else if let Some(e) = enter.take() {
                            sum += edge - e;
                        }
                    }
                    prev = now;
                }
                if let Some(e) = enter {
                    sum += hole.length - e;
                }
            }
        }
        total += sum * PI * hole.radius * hole.radius / (rings * spokes) as f64;
    }
    total
}

/// The holes through the lathe about the frame `to_local` maps into (lathe frame: axis along `z`
/// through the origin), and which facets they hold. `Ok(None)` when no facet leans out of the
/// turn; `Err(())` when some do but are no straight round through-hole patch.
#[allow(clippy::result_unit_err)] // "no holes" and "not a lathe with holes" are both answers
pub(crate) fn find_holes(facets: &[Facet], tol: f64) -> Result<Option<FoundHoles>, ()> {
    let atol = 4.0 * tol;
    let leaning: Vec<bool> = facets
        .iter()
        .map(|(t, n)| {
            let c = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let r = c[0].hypot(c[1]);
            // The tangent about the axis at the centroid.
            r > atol && (n[0] * -c[1] + n[1] * c[0]).abs() / r > MERIDIONAL_SIN
        })
        .collect();
    if !leaning.iter().any(|l| *l) {
        return Ok(None);
    }
    // The leaning facets in smooth patches (a hole's wall leans on both sides of its line; the
    // strips along its top and bottom, square to the axis, do not, and part them), each fitted.
    let lean: Vec<usize> = (0..facets.len()).filter(|&i| leaning[i]).collect();
    let patches = crate::surface::corner_groups(facets, &lean, Some(SMOOTH_COS));
    // (point on the axis, unit axis, radius) per patch.
    let mut cylinders: Vec<(Vec3, Vec3, f64)> = Vec::new();
    // A patch too small to fit, or one that fits no cylinder, may still lie on the wall of a hole
    // another patch found (a lone facet near the axis, between strips): every leaning facet must
    // end up on some hole's wall (below).
    for patch in patches.into_iter().filter(|p| p.len() >= MIN_PATCH) {
        if let Some(CurvedSurface::Cylinder { axis, centre, radius }) = crate::surface::classify_group(facets, &patch, tol, false)
            && radius > atol
            && patch.iter().all(|&i| on_wall(&facets[i], centre, axis, radius, atol))
        {
            cylinders.push((centre, axis, radius));
        }
    }
    // The patches on one line with one radius are one hole: every facet on its wall belongs to
    // it, leaning or not.
    let mut holes: Vec<(Vec3, Vec3, f64, Vec<usize>)> = Vec::new();
    for (centre, axis, radius) in cylinders {
        let same = holes.iter().any(|(c, a, r, _)| {
            let d = sub(centre, *c);
            let s = dot(d, *a);
            let off = length([d[0] - s * a[0], d[1] - s * a[1], d[2] - s * a[2]]);
            dot(axis, *a).abs() >= 1.0 - 1e-4 && off <= atol.max(0.02 * radius) && (radius - *r).abs() <= atol.max(0.02 * radius)
        });
        if !same {
            holes.push((centre, axis, radius, Vec::new()));
        }
    }
    let mut mask = vec![false; facets.len()];
    for (centre, axis, radius, members) in &mut holes {
        for (i, f) in facets.iter().enumerate() {
            if !mask[i] && on_wall(f, *centre, *axis, *radius, atol) {
                mask[i] = true;
                members.push(i);
            }
        }
    }
    if lean.iter().any(|&i| !mask[i]) {
        return Err(());
    }
    // The wall gathered in the loose band is fitted again as a whole, and every corner on it
    // must lie on that cylinder within the recognition's vertex tolerance: a dent in a hole's
    // wall is no hole.
    let strict = atol.max(STRICT_FLOOR);
    for (centre, axis, radius, members) in &mut holes {
        let Some(CurvedSurface::Cylinder { axis: a, centre: c, radius: r }) = crate::surface::classify_group(facets, members, tol, false)
        else {
            return Err(());
        };
        let off = |p: Vec3| {
            let d = sub(p, c);
            let t = dot(d, a);
            length([d[0] - t * a[0], d[1] - t * a[1], d[2] - t * a[2]])
        };
        if !members.iter().all(|&i| facets[i].0.iter().all(|p| (off(*p) - r).abs() <= strict)) {
            return Err(());
        }
        (*centre, *axis, *radius) = (c, a, r);
    }
    // Each run of wall along the line is its own hole: walls on one line with a gap between
    // them (two drilled flanges round an undrilled one) are joined later only where the gap
    // holds no turned material ([`join_through_air`]).
    let mut found = Vec::new();
    for (centre, axis, radius, patch) in holes {
        let mut spans: Vec<(f64, f64)> = patch
            .iter()
            .map(|&i| {
                let ss = facets[i].0.map(|p| dot(sub(p, centre), axis));
                (ss.iter().fold(f64::INFINITY, |m, s| m.min(*s)), ss.iter().fold(f64::NEG_INFINITY, |m, s| m.max(*s)))
            })
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs: Vec<(f64, f64)> = Vec::new();
        for (lo, hi) in spans {
            match runs.last_mut() {
                Some(run) if lo <= run.1 + atol => run.1 = run.1.max(hi),
                _ => runs.push((lo, hi)),
            }
        }
        for (lo, hi) in runs {
            let origin = [0, 1, 2].map(|k| centre[k] + lo * axis[k]);
            found.push(LatheHole { origin, dir: axis, radius, length: hi - lo });
        }
    }
    Ok(Some((found, mask)))
}

/// Joins the holes on one line whose gap holds no turned material of `poly` (a cross hole's two
/// walls either side of a bore) into one cut; where material lies between them (an undrilled
/// flange), they stay two.
pub(crate) fn join_through_air(holes: &mut Vec<LatheHole>, poly: &[P2]) {
    let mut k = 0;
    while k < holes.len() {
        let a = holes[k].clone();
        let partner = (k + 1..holes.len()).find(|&j| {
            let b = &holes[j];
            let d = sub(b.origin, a.origin);
            let s = dot(d, a.dir);
            let off = length([d[0] - s * a.dir[0], d[1] - s * a.dir[1], d[2] - s * a.dir[2]]);
            let tol = 0.02 * a.radius;
            dot(a.dir, b.dir).abs() >= 1.0 - 1e-4 && off <= tol && (a.radius - b.radius).abs() <= tol
        });
        let Some(j) = partner else {
            k += 1;
            continue;
        };
        let b = holes[j].clone();
        // Both along `a`'s direction: `a` from 0 to its length, `b` from s0 to s1.
        let sb = dot(sub(b.origin, a.origin), a.dir);
        let (s0, s1) = if dot(a.dir, b.dir) > 0.0 { (sb, sb + b.length) } else { (sb - b.length, sb) };
        let (lo, hi) = (s0.min(0.0), s1.max(a.length));
        let (gap_lo, gap_hi) = if s0 > a.length { (a.length, s0) } else { (s1, 0.0) };
        let (u, v) = basis(a.dir);
        let free = gap_hi <= gap_lo
            || (1..16).all(|q| {
                let s = gap_lo + (gap_hi - gap_lo) * f64::from(q) / 16.0;
                std::iter::once((0.0, 0.0)).chain((0..16).flat_map(|t| [0.5, 1.0].map(|f| (f, f64::from(t) * PI / 8.0)))).all(|(f, phi)| {
                    let rho = f * a.radius;
                    let p = [0, 1, 2].map(|i| a.origin[i] + s * a.dir[i] + rho * (phi.cos() * u[i] + phi.sin() * v[i]));
                    !in_profile(poly, [p[0].hypot(p[1]), p[2]])
                })
            });
        if free {
            holes[k] = LatheHole { origin: [0, 1, 2].map(|i| a.origin[i] + lo * a.dir[i]), length: hi - lo, ..a };
            holes.remove(j);
        } else {
            k += 1;
        }
    }
}

/// Each hole run on past both its ends by a little (a quarter of its radius, at most 0.5 mm), so
/// the cut leaves no skin where a rim is curved — but only as far as no turned material of the
/// profile `poly` lies there: past an end that faces another turned section across a narrow gap,
/// the run-on is halved until it reaches none, or dropped.
pub(crate) fn add_margins(holes: &mut [LatheHole], poly: &[P2]) {
    for hole in holes.iter_mut() {
        let (u, v) = basis(hole.dir);
        let full = (hole.radius / 4.0).min(0.5);
        let free = |from: f64, sign: f64, margin: f64| {
            (1..=4).all(|k| {
                let s = from + sign * margin * f64::from(k) / 4.0;
                std::iter::once((0.0, 0.0)).chain((0..16).flat_map(|j| [0.5, 1.0].map(|f| (f, f64::from(j) * PI / 8.0)))).all(|(f, phi)| {
                    let rho = f * hole.radius;
                    let p = [0, 1, 2].map(|i| hole.origin[i] + s * hole.dir[i] + rho * (phi.cos() * u[i] + phi.sin() * v[i]));
                    !in_profile(poly, [p[0].hypot(p[1]), p[2]])
                })
            })
        };
        let pick = |from: f64, sign: f64| [full, full / 2.0, full / 4.0].into_iter().find(|m| free(from, sign, *m)).unwrap_or(0.0);
        let (lo, hi) = (pick(0.0, -1.0), pick(hole.length, 1.0));
        hole.origin = [0, 1, 2].map(|i| hole.origin[i] - lo * hole.dir[i]);
        hole.length += lo + hi;
    }
}

/// The arcs about the axis the facets in `mask` (lathe frame) cover, each `[start, end)` within
/// `[0, 2π)`; `None` when one reaches the axis or spans more than half a turn.
fn covered_arcs(facets: &[Facet], mask: &[bool], vtol: f64) -> Option<Vec<(f64, f64)>> {
    let mut cover: Vec<(f64, f64)> = Vec::new();
    for (f, _) in facets.iter().zip(mask).filter(|(_, m)| **m) {
        let mut angles: Vec<f64> = f.0.iter().filter(|p| p[0].hypot(p[1]) > vtol).map(|p| p[1].atan2(p[0])).collect();
        if angles.len() < f.0.len() {
            return None; // a hole facet on the axis: every plane through it meets the hole
        }
        angles.sort_by(f64::total_cmp);
        // The smallest arc holding the corners: start after the widest gap between them.
        let n = angles.len();
        let (mut start, mut gap) = (angles[0], 2.0 * PI - (angles[n - 1] - angles[0]));
        for k in 1..n {
            if angles[k] - angles[k - 1] > gap {
                (start, gap) = (angles[k], angles[k] - angles[k - 1]);
            }
        }
        if gap < PI {
            return None; // a facet spanning more than half a turn
        }
        let (s, w) = (start.rem_euclid(2.0 * PI), 2.0 * PI - gap);
        if s + w > 2.0 * PI {
            cover.push((s, 2.0 * PI));
            cover.push((0.0, s + w - 2.0 * PI));
        } else {
            cover.push((s, s + w));
        }
    }
    cover.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(cover)
}

/// The middle of the widest gap between the covered arcs; `None` when they leave none.
fn widest_gap(cover: &[(f64, f64)]) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None; // (width, middle)
    let mut end = 0.0_f64;
    for (s, e) in cover {
        if *s > end && best.is_none_or(|(w, _)| s - end > w) {
            best = Some((s - end, f64::midpoint(end, *s)));
        }
        end = end.max(*e);
    }
    // The gap from the last arc's end round to the first's start.
    let wrap = cover.first().map_or(2.0 * PI, |f| f.0 + 2.0 * PI - end);
    if wrap > 0.0 && best.is_none_or(|(w, _)| wrap > w) {
        best = Some((wrap, end + wrap / 2.0));
    }
    best.filter(|(w, _)| *w > 1e-3).map(|(_, m)| m)
}

/// Whether the hole's line passes through the axis (within its radius) across it.
fn crosses_axis(hole: &LatheHole) -> bool {
    let n = [hole.dir[1], -hole.dir[0]]; // dir × z, across the axis
    let l = n[0].hypot(n[1]);
    l > 1e-6 && (hole.origin[0] * n[0] + hole.origin[1] * n[1]).abs() / l < hole.radius
}

/// The angles about the axis to cut the meridian at, best first (lathe frame): the middle of
/// the widest gap between the holes' facets, where a plane through the axis meets none of
/// them. When a hole through the axis leaves no such gap, the angles every other hole leaves
/// free, those square to the holes through the axis first: there such a hole meets the plane
/// only round the axis, an island in the profile.
pub(crate) fn plane_angles(facets: &[Facet], mask: &[bool], holes: &[LatheHole], tol: f64, vtol: f64) -> Vec<f64> {
    if let Some(angle) = covered_arcs(facets, mask, vtol).and_then(|c| widest_gap(&c)) {
        return vec![angle];
    }
    let atol = 4.0 * tol;
    let through: Vec<&LatheHole> = holes.iter().filter(|h| crosses_axis(h)).collect();
    if through.is_empty() {
        return Vec::new();
    }
    let others: Vec<bool> =
        facets.iter().zip(mask).map(|(f, m)| *m && !through.iter().any(|h| on_wall(f, h.origin, h.dir, h.radius, atol))).collect();
    let Some(cover) = covered_arcs(facets, &others, vtol) else { return Vec::new() };
    let mut angles: Vec<(f64, f64)> = (0..ANGLE_STEPS)
        .map(|k| 2.0 * PI * k as f64 / ANGLE_STEPS as f64 + 0.0123)
        .filter(|a| !cover.iter().any(|(s, e)| (s..e).contains(&a)))
        .map(|a| {
            let square = through.iter().map(|h| (a - h.dir[1].atan2(h.dir[0])).sin().abs()).fold(1.0, f64::min);
            (square, a)
        })
        .collect();
    angles.sort_by(|x, y| y.0.total_cmp(&x.0));
    angles.into_iter().map(|(_, a)| a).take(4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square profile `[r0, r1] x [0, h]` as a polygon in `(r, h)`.
    fn ring(r0: f64, r1: f64, h: f64) -> Vec<P2> {
        vec![[r0, 0.0], [r1, 0.0], [r1, h], [r0, h]]
    }

    #[test]
    fn an_axial_hole_through_a_disc_takes_its_cylinder() {
        let hole = LatheHole { origin: [6.0, 0.0, -0.5], dir: [0.0, 0.0, 1.0], radius: 1.0, length: 4.0 };
        let v = holes_volume(&ring(0.0, 10.0, 3.0), &[hole], 3.0);
        assert!((v - PI * 3.0).abs() < 1e-3 * PI * 3.0, "{v}");
    }

    #[test]
    fn a_cross_hole_takes_only_the_wall_and_crossing_holes_count_once() {
        // Through a tube of walls 4..8, along X at mid-height: two wall pieces of about 4 long.
        let hole = LatheHole { origin: [-9.0, 0.0, 5.0], dir: [1.0, 0.0, 0.0], radius: 0.5, length: 18.0 };
        let v = holes_volume(&ring(4.0, 8.0, 10.0), std::slice::from_ref(&hole), 4.0);
        let approx = 2.0 * PI * 0.25 * 4.0;
        assert!((v - approx).abs() < 0.02 * approx, "{v} vs {approx}");
        // The same hole twice takes nothing more.
        let twice = holes_volume(&ring(4.0, 8.0, 10.0), &[hole.clone(), hole], 4.0);
        assert!((twice - v).abs() < 1e-9, "{twice} vs {v}");
    }

    #[test]
    fn a_thin_wall_between_two_steps_is_not_missed() {
        // A tube of 1 mm walls, 200 across, a radius-4 cross hole through both walls: about
        // 2 x 16π mm³, though the walls are far thinner than length / 128.
        let hole = LatheHole { origin: [-100.5, 0.0, 5.0], dir: [1.0, 0.0, 0.0], radius: 4.0, length: 201.0 };
        let v = holes_volume(&ring(99.0, 100.0, 10.0), &[hole], 1.0);
        let approx = 2.0 * PI * 16.0;
        assert!((v - approx).abs() < 0.03 * approx, "{v} vs {approx}");
    }

    #[test]
    fn the_run_on_stops_short_of_other_material() {
        // Two flanges, z 0..2 and 2.1..4, joined by a thin hub: a radius-1 axial hole through the
        // lower one runs on below freely, above by no more than the 0.1 mm gap.
        let poly = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [3.0, 2.0], [3.0, 2.1], [10.0, 2.1], [10.0, 4.0], [0.0, 4.0]];
        let mut holes = [LatheHole { origin: [6.0, 0.0, 0.0], dir: [0.0, 0.0, 1.0], radius: 1.0, length: 2.0 }];
        add_margins(&mut holes, &poly);
        let (lo, hi) = (holes[0].origin[2], holes[0].origin[2] + holes[0].length);
        assert!((lo + 0.25).abs() < 1e-9, "{lo}");
        assert!(hi > 2.0 && hi <= 2.1, "{hi}");
    }

    #[test]
    fn a_wide_axial_hole_into_a_bore_is_measured_closely() {
        // A tube 10..13.1 x 10 high cut by a radius-9 axial cylinder centred at (4, 0): the part
        // keeps 1769.402 mm³ (analytic).
        let poly = ring(10.0, 13.1, 10.0);
        let turned = PI * (13.1 * 13.1 - 100.0) * 10.0;
        let hole = LatheHole { origin: [4.0, 0.0, -0.5], dir: [0.0, 0.0, 1.0], radius: 9.0, length: 11.0 };
        let left = turned - holes_volume(&poly, &[hole], 3.1);
        assert!((left - 1769.402).abs() < 0.003 * 1769.402, "{left}");
    }

    #[test]
    fn holes_on_one_line_join_only_through_air() {
        // Flanges z 0..2, 3..5, 6..8 (radius 10) on a radius-3 hub; walls of a radius-1 axial
        // hole at x = 6 through the first and last flange only stay two holes.
        let poly = vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 2.0],
            [3.0, 2.0],
            [3.0, 3.0],
            [10.0, 3.0],
            [10.0, 5.0],
            [3.0, 5.0],
            [3.0, 6.0],
            [10.0, 6.0],
            [10.0, 8.0],
            [0.0, 8.0],
        ];
        let wall = |z0: f64| LatheHole { origin: [6.0, 0.0, z0], dir: [0.0, 0.0, 1.0], radius: 1.0, length: 2.0 };
        let mut holes = vec![wall(0.0), wall(6.0)];
        join_through_air(&mut holes, &poly);
        assert_eq!(holes.len(), 2);
        // Through all three flanges, the gaps between them air at x = 6: one hole.
        let mut holes = vec![wall(0.0), wall(3.0), wall(6.0)];
        join_through_air(&mut holes, &poly);
        assert_eq!(holes.len(), 1);
        // A cross hole's two walls either side of a bore: one hole.
        let tube = ring(4.0, 8.0, 10.0);
        let mut holes = vec![
            LatheHole { origin: [-8.0, 0.0, 5.0], dir: [1.0, 0.0, 0.0], radius: 0.5, length: 4.0 },
            LatheHole { origin: [4.0, 0.0, 5.0], dir: [1.0, 0.0, 0.0], radius: 0.5, length: 4.0 },
        ];
        join_through_air(&mut holes, &tube);
        assert_eq!(holes.len(), 1);
        assert!((holes[0].length - 16.0).abs() < 1e-9 && (holes[0].origin[0] + 8.0).abs() < 1e-9, "{:?}", holes[0]);
    }

    #[test]
    fn plane_angles_avoid_hole_facets_and_cross_holes() {
        // One facet of a hole at angles about 0..0.2 rad: the widest gap's middle is opposite.
        let f: Facet = ([[5.0, 0.0, 0.0], [5.0, 1.0, 0.0], [5.0, 0.5, 1.0]], [-1.0, 0.0, 0.0]);
        let a = plane_angles(&[f], &[true], &[], 1e-3, 5e-3);
        assert_eq!(a.len(), 1);
        assert!((a[0] - (PI + 0.1)).abs() < 0.1, "{a:?}");
        // A facet on the axis leaves no gap and, with no hole through the axis, no angle.
        let on_axis: Facet = ([[0.0, 0.0, 0.0], [5.0, 1.0, 0.0], [5.0, 0.5, 1.0]], [-1.0, 0.0, 0.0]);
        assert_eq!(plane_angles(&[on_axis], &[true], &[], 1e-3, 5e-3), Vec::<f64>::new());
        // A hole through the axis along X: the angles tried first are square to it.
        let pin = LatheHole { origin: [-9.0, 0.0, 5.0], dir: [1.0, 0.0, 0.0], radius: 1.0, length: 18.0 };
        assert!(crosses_axis(&pin));
        let on_pin: Facet = ([[0.0, 0.0, 6.0], [1.0, 0.0, 6.0], [0.5, 0.5, 5.866]], [0.0, -0.26, -0.97]);
        let a = plane_angles(&[on_pin], &[true], &[pin], 1e-3, 5e-3);
        assert!(!a.is_empty() && (a[0].sin().abs() - 1.0).abs() < 0.05, "{a:?}");
    }
}
