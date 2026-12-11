//! Curved sides of a combined extrusion's outline: walls along an axis that are part of a
//! cylinder, as a rounded end or an arc side of the outline seen along that axis.
//!
//! A CAD exporter meshes a curved wall with corners staggered along it (SolidCraft's standard
//! export does), as it meshes a bore's, so its facets are tilted a little to every axis and their
//! midpoints lie inside the circle by the chord's sagitta: no straight outline side holds them.
//! They are found as bores are (see [`super::holes`]) — facets nearly parallel to an axis, grouped
//! by shared corners, whose corners lie on one circle round it — but need not go right round
//! (a wall of the outline is an arc, not a ring), and they may face the circle's centre (a
//! concave side) or away from it (a convex one). A group may mix the curved wall with the flat
//! sides it meets, so its circle is found by consensus (a fixed-seed RANSAC, as a crossed bore's).
//! The walls are set aside; once the outlines are read, each must lie on an arc side of the
//! outline along its axis.

use super::holes::groups;
use super::silhouette::P2;

use crate::mesh::Vec3;
use crate::recognize::{ArcSide, Axis};

/// A facet: its corners and its unit normal.
type Facet = ([Vec3; 3], Vec3);

/// A curved wall's facet is this nearly parallel to its axis (as a bore's, about 3°), and tilted
/// to it by more than an exactly axis-parallel facet: a chord of a coarse arc, exactly along the
/// axis, is a straight outline side and stays one.
const WALL_PARALLEL: f64 = 0.05;
const EXACT: f64 = 1e-4;

/// A facet joins a found wall only this nearly parallel to its axis (30°), all its corners on the
/// wall's circle.
const WALL_ALONG: f64 = 0.5;

/// A wall's circle is held by at least this many corners at different angles round it: any four
/// corners of a rectangle lie on a circle, five of a flat face's no longer do.
const MIN_CORNERS: usize = 5;

/// A wall's facet faces straight to or from its circle's centre, as seen along the axis: its
/// normal within about 25° of the radius through its middle.
const RADIAL: f64 = 0.9;

/// A curved wall along `axis`: part of the cylinder of radius `r` round `centre` (in the axis's
/// profile coordinates), and its facets.
#[derive(Debug, Clone)]
pub(super) struct CurvedWall {
    pub(super) axis: Axis,
    pub(super) centre: P2,
    pub(super) r: f64,
    pub(super) facets: Vec<Facet>,
}

impl CurvedWall {
    /// The wall's facets facing along `axis` (another axis), in its profile coordinates: the wall
    /// seen from the side.
    pub(super) fn across(&self, axis: Axis) -> Vec<[P2; 3]> {
        self.facets
            .iter()
            .filter(|(_, n)| axis.rotate(*n)[2] > super::PARALLEL)
            .map(|(t, _)| {
                t.map(|p| {
                    let q = axis.rotate(p);
                    [q[0], q[1]]
                })
            })
            .collect()
    }

    /// The largest sagitta of the wall's chords round its axis: how far its staggered corners,
    /// seen from the side where the cylinder turns edge on, may fray the silhouette.
    pub(super) fn sagitta(&self) -> f64 {
        self.facets
            .iter()
            .flat_map(|(t, _)| {
                let q = t.map(|p| self.axis.rotate(p));
                (0..3).map(move |i| (q[(i + 1) % 3][0] - q[i][0]).hypot(q[(i + 1) % 3][1] - q[i][1]))
            })
            .map(|l| l * l / (8.0 * self.r))
            .fold(0.0, f64::max)
    }

    /// Whether the wall lies on the arc side `arc` from corner `a` to corner `b`: the same circle,
    /// and every corner of its facets within the side's sweep.
    pub(super) fn on_arc(&self, arc: &ArcSide, a: P2, b: P2, tol: f64) -> bool {
        if (arc.centre[0] - self.centre[0]).hypot(arc.centre[1] - self.centre[1]) > 2.0 * tol || (arc.r - self.r).abs() > 2.0 * tol {
            return false;
        }
        let sweep = arc.sweep(a, b);
        let start = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
        let slack = tol / arc.r;
        self.facets.iter().flat_map(|(t, _)| t.iter()).all(|&p| {
            let q = self.axis.rotate(p);
            let at = (q[1] - arc.centre[1]).atan2(q[0] - arc.centre[0]);
            // The corner's angle from the side's start, the way the side sweeps.
            let from = (sweep.signum() * (at - start)).rem_euclid(std::f64::consts::TAU);
            let from = if from > std::f64::consts::TAU - slack { 0.0 } else { from };
            from <= sweep.abs() + slack
        })
    }
}

/// The curved walls among `facets` (taken out of it), along each axis.
pub(super) fn find_curved_walls(facets: &[Facet], size: [f64; 3], tol: f64, skip: Option<&[bool]>, taken: &mut [bool]) -> Vec<CurvedWall> {
    let mut walls = Vec::new();
    let longest = size.into_iter().fold(0.0, f64::max);
    for axis in Axis::ALL {
        let a = axis.index();
        let tilted = |n: Vec3| n[a].abs() > EXACT && n[a].abs() <= WALL_PARALLEL;
        let candidates: Vec<usize> = (0..facets.len()).filter(|&i| !skip.is_some_and(|s| s[i]) && tilted(facets[i].1)).collect();
        let mut taken_axis = vec![false; facets.len()];
        for group in groups(facets, &candidates) {
            let mut left = group;
            while let Some((wall, members)) = one_wall(facets, &left, axis, longest, tol) {
                for &i in &members {
                    taken_axis[i] = true;
                }
                left.retain(|i| !members.contains(i));
                walls.push(wall);
            }
        }
        // Facets more tilted than the candidates, or exactly along the axis, whose corners all lie
        // on a found wall's circle belong to it too (as a bore's narrow facets do).
        for (i, (t, n)) in facets.iter().enumerate() {
            if skip.is_some_and(|s| s[i]) || taken_axis[i] || n[a].abs() > WALL_ALONG {
                continue;
            }
            if let Some(w) = walls.iter_mut().filter(|w| w.axis == axis).find(|w| t.iter().all(|&p| on_circle(axis, w.centre, w.r, p, tol)))
            {
                w.facets.push(facets[i]);
                taken_axis[i] = true;
            }
        }
        for i in 0..facets.len() {
            taken[i] |= taken_axis[i];
        }
        for w in walls.iter_mut().filter(|w| w.axis == axis) {
            w.facets.sort_by(|p, q| p.0[0][0].total_cmp(&q.0[0][0]));
        }
    }
    walls
}

/// Whether the point `p` lies on the cylinder of radius `r` round `centre` along `axis`.
fn on_circle(axis: Axis, centre: P2, r: f64, p: Vec3, tol: f64) -> bool {
    let q = axis.rotate(p);
    ((q[0] - centre[0]).hypot(q[1] - centre[1]) - r).abs() <= tol
}

/// Whether the facet faces to or from `centre` round `axis`, as a cylinder's wall does.
fn radial(axis: Axis, centre: P2, (t, n): Facet) -> bool {
    let q = t.map(|p| axis.rotate(p));
    let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0 - centre[0], (q[0][1] + q[1][1] + q[2][1]) / 3.0 - centre[1]];
    let n = axis.rotate(n);
    let (lm, ln) = (mid[0].hypot(mid[1]), n[0].hypot(n[1]));
    lm > 0.0 && ln > 0.0 && (mid[0] * n[0] + mid[1] * n[1]).abs() >= RADIAL * lm * ln
}

/// One curved wall among the facets `group`, by circle consensus, and its members.
fn one_wall(facets: &[Facet], group: &[usize], axis: Axis, longest: f64, tol: f64) -> Option<(CurvedWall, Vec<usize>)> {
    let flat: Vec<P2> = group.iter().flat_map(|&i| facets[i].0).map(|p| axis.rotate(p)).map(|q| [q[0], q[1]]).collect();
    if flat.len() < MIN_CORNERS {
        return None;
    }
    let (centre, r, _) = crate::plate::ransac_circle(&flat, tol)?;
    // A circle much larger than the part is a nearly straight run of corners, no curved side.
    if r > longest {
        return None;
    }
    let members: Vec<usize> = group
        .iter()
        .copied()
        .filter(|&i| facets[i].0.iter().all(|&p| on_circle(axis, centre, r, p, tol)) && radial(axis, centre, facets[i]))
        .collect();
    let mut angles: Vec<f64> =
        members.iter().flat_map(|&i| facets[i].0).map(|p| axis.rotate(p)).map(|q| (q[1] - centre[1]).atan2(q[0] - centre[0])).collect();
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|x, y| (*x - *y).abs() * r <= tol);
    if angles.len() < MIN_CORNERS {
        return None;
    }
    Some((CurvedWall { axis, centre, r, facets: members.iter().map(|&i| facets[i]).collect() }, members))
}

/// The silhouette `ring` along `axis` without the fray of the curved walls across it, where they
/// turn edge on.
pub(super) fn unfrayed_across(walls: &[CurvedWall], axis: Axis, ring: Vec<P2>, tol: f64) -> Vec<P2> {
    let fray = walls.iter().filter(|w| w.axis != axis).map(CurvedWall::sagitta).fold(0.0, f64::max);
    if fray > 0.0 { squared(unfrayed(&ring, fray + tol), fray + tol) } else { ring }
}

/// `ring` (counter-clockwise) with each side that leans off an axis by at most `fray` set
/// along it, at its outer end's coordinate: a cylinder seen from the side, its corners
/// staggered, leans its edge-on side by up to its sagitta, where the true wall stands straight
/// at its outermost corner.
fn squared(mut ring: Vec<P2>, fray: f64) -> Vec<P2> {
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let d = [b[0] - a[0], b[1] - a[1]];
        for k in 0..2 {
            // Side `k` runs along the other coordinate: across it, it leans by d[k].
            let along = d[1 - k];
            if d[k] != 0.0 && d[k].abs() <= fray && along.abs() > 10.0 * fray {
                // Outwards is the right of the side: +k when it runs up the other axis (k = 0)
                // or down it (k = 1).
                let out = if (along > 0.0) == (k == 0) { a[k].max(b[k]) } else { a[k].min(b[k]) };
                ring[i][k] = out;
                ring[(i + 1) % n][k] = out;
            }
        }
    }
    ring
}

/// `ring` (closed) without the corners a run of chords frays it by: the fewest corners keeping
/// every dropped one within `fray` of the ring that is left (Douglas–Peucker, from the two
/// corners farthest apart).
pub(super) fn unfrayed(ring: &[P2], fray: f64) -> Vec<P2> {
    let n = ring.len();
    if n < 4 || fray <= 0.0 {
        return ring.to_vec();
    }
    let d = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
    let first = 0;
    let second = (1..n).max_by(|&a, &b| d(ring[first], ring[a]).total_cmp(&d(ring[first], ring[b]))).unwrap_or(n / 2);
    let mut keep = vec![false; n];
    keep[first] = true;
    keep[second] = true;
    let chain = |from: usize, to: usize| -> Vec<usize> {
        let mut v = vec![from];
        let mut i = from;
        while i != to {
            i = (i + 1) % n;
            v.push(i);
        }
        v
    };
    for c in [chain(first, second), chain(second, first)] {
        let mut stack = vec![(0, c.len() - 1)];
        while let Some((lo, hi)) = stack.pop() {
            if hi <= lo + 1 {
                continue;
            }
            let (a, b) = (ring[c[lo]], ring[c[hi]]);
            let (k, dist) = (lo + 1..hi)
                .map(|k| (k, super::silhouette::segment_distance(ring[c[k]], a, b)))
                .max_by(|x, y| x.1.total_cmp(&y.1))
                .unwrap_or((lo, 0.0));
            if dist > fray {
                keep[c[k]] = true;
                stack.push((lo, k));
                stack.push((k, hi));
            }
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| ring[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::squared;

    #[test]
    fn a_side_leaning_by_the_fray_stands_straight_at_its_outer_corner() {
        // A hub of radius 3.5 seen from the side: its left side leans from x 6.728 at the plate's
        // top (y -1.85) to 6.7 at the hub's (y -4.85); it stands at 6.7. Its right side leans
        // the other way and stands at 13.7.
        let ring = vec![[13.7, -4.85], [13.693, -1.85], [20.4, -1.85], [20.4, 0.0], [0.0, 0.0], [0.0, -1.85], [6.728, -1.85], [6.7, -4.85]];
        let want = vec![[13.7, -4.85], [13.7, -1.85], [20.4, -1.85], [20.4, 0.0], [0.0, 0.0], [0.0, -1.85], [6.7, -1.85], [6.7, -4.85]];
        assert_eq!(squared(ring.clone(), 0.03), want);
        // Leaning further than the fray: a slope, kept.
        assert_eq!(squared(ring.clone(), 0.001), ring);
    }
}
