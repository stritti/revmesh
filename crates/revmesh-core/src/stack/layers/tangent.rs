//! Arcs that run into straight sides, made exactly tangent to them.
//!
//! An arc read from its corners alone runs through the first and the last one. On an exported
//! rounding these are not where the straight sides end: noise and corners cut out of a facet's
//! diagonal move them along the side by a tenth of a millimetre and more, and the radius with them
//! (5.05 mm in place of 5 mm). Held tangent in the sketch, such an arc makes SolidCraft move the
//! walls. So the arc is read from the sides it runs into: tangent to both, only its radius is left
//! to fit, and the sides end where it starts.

use super::distance;
use crate::combined::silhouette::P2;
use crate::mesh::snap_mm;
use crate::recognize::ArcSide;

/// How far a side may turn from an arc's own direction at their corner to be meant tangent (as a
/// sine).
const NEARLY: f64 = 0.1;
/// Below this sine of the angle between them two sides are parallel, the arc a half circle.
const ALONGSIDE: f64 = 2e-3;
/// Below this sine two sides running on in one direction leave the radius open.
const SHALLOW: f64 = 0.05;
/// Steps the fit takes; it converges within a few.
const FIT_STEPS: usize = 12;

/// Makes each arc between two nearly tangent straight sides exactly tangent, where the corners it
/// was read from (`runs`, one per side) stay on it. Returns whether any arc changed.
pub(super) fn settle(corners: &mut [P2], arcs: &mut [Option<ArcSide>], runs: &[Vec<P2>], tol: f64) -> bool {
    let n = corners.len();
    if n < 3 {
        return false;
    }
    let (mut ends, mut settled) = (corners.to_vec(), arcs.to_vec());
    let mut any = false;
    for i in 0..n {
        let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
        let Some(arc) = arcs[i].filter(|_| arcs[prev].is_none() && arcs[next].is_none()) else { continue };
        let sides = [(corners[prev], corners[i]), (corners[next], corners[(i + 2) % n])];
        if let Some((side, from, to)) = tangent_arc(sides, arc, &runs[i], tol) {
            (settled[i], ends[i], ends[next]) = (Some(side), from.map(snap_mm), to.map(snap_mm));
            any = true;
        }
    }
    // Two arcs must leave the side between them its direction.
    let kept = (0..n).filter(|&i| arcs[i].is_none()).all(|i| {
        let j = (i + 1) % n;
        let (was, is) = (minus(corners[j], corners[i]), minus(ends[j], ends[i]));
        dot(was, is) > tol * was[0].hypot(was[1])
    });
    if !any || !kept {
        return false;
    }
    corners.copy_from_slice(&ends);
    arcs.copy_from_slice(&settled);
    true
}

/// The arc tangent to both `sides` (the one into `arc`, the one out of it) that the corners `run`
/// lie on, with its two ends.
fn tangent_arc(sides: [(P2, P2); 2], arc: ArcSide, run: &[P2], tol: f64) -> Option<(ArcSide, P2, P2)> {
    let turn = if arc.cw { -1.0 } else { 1.0 };
    let [d1, d2] = sides.map(|(a, b)| {
        let (d, l) = (minus(b, a), distance(a, b));
        [d[0] / l, d[1] / l]
    });
    let (a, b) = (sides[0].1, sides[1].0);
    let nearly = |d: P2, corner: P2| dot(d, minus(arc.centre, corner)).abs() <= NEARLY * arc.r;
    if !nearly(d1, a) || !nearly(d2, b) {
        return None;
    }
    // From each side to the centre.
    let [n1, n2] = [d1, d2].map(|d| [-d[1] * turn, d[0] * turn]);
    let sine = (d1[0] * d2[1] - d1[1] * d2[0]) * turn;
    let inner = &run[1..run.len() - 1];
    let half_circle = dot(d1, d2) < 0.0 && sine.abs() <= ALONGSIDE;
    let (centre, r) = if half_circle {
        // The sides' distance sets the radius; the centre slides between them.
        let r = dot(minus(b, a), n1) / 2.0;
        let start = plus(plus(a, n1, r), d1, dot(minus(arc.centre, a), d1));
        let slide = fit(0.0, inner, |s| (plus(start, d1, s), r), |_| (d1, 0.0))?;
        (plus(start, d1, slide), r)
    } else {
        // Where a side runs on or bends back past the half circle, the two leave no corner to round.
        if sine.abs() <= SHALLOW && dot(d1, d2) > 0.0 {
            return None;
        }
        // The corner the sides would meet in; the centre moves from it in proportion to the radius.
        let along = dot(minus(b, a), n2) / dot(d1, n2);
        let corner = plus(a, d1, along);
        let scale = 1.0 + dot(n1, n2);
        let away = [(n1[0] + n2[0]) / scale, (n1[1] + n2[1]) / scale];
        let circle = |r: f64| (plus(corner, away, r), r);
        let r = fit(arc.r, inner, circle, |_| (away, 1.0))?;
        // The drawn radius, where the corners do not tell the two apart.
        let off = |r: f64| worst(inner, circle(r));
        let round = [10.0, 100.0, 1000.0].map(|k| (r * k).round() / k);
        let r = round.into_iter().find(|&round| round > 0.0 && off(round) <= off(r) + tol).unwrap_or(r);
        circle(r)
    };
    if !(r.is_finite() && r > tol && centre.iter().all(|c| c.is_finite())) {
        return None;
    }
    let (from, to) = (plus(centre, n1, -r), plus(centre, n2, -r));
    // Each corner lies on the arc, or on a side where it now starts later than the run did.
    let slack = super::SLACK * tol;
    let on = run.iter().enumerate().all(|(i, &p)| {
        let (before, after) = (dot(minus(p, from), d1), dot(minus(p, to), d2));
        let step = distance(p, run[i.saturating_sub(1)]).max(distance(p, run[(i + 1).min(run.len() - 1)]));
        let room = (step * step / (2.0 * r)).min(slack);
        let off = (distance(p, centre) - r).abs();
        off <= slack + room
            || (before <= 0.0 && dot(minus(p, from), n1).abs() <= slack)
            || (after >= 0.0 && dot(minus(p, to), n2).abs() <= slack)
    });
    on.then_some((ArcSide { centre, r, cw: arc.cw }, from, to))
}

/// The parameter from `start` on whose circle (`circle`: centre and radius) lies nearest to
/// `points`; `slope` is how centre and radius change with it.
fn fit(start: f64, points: &[P2], circle: impl Fn(f64) -> (P2, f64), slope: impl Fn(f64) -> (P2, f64)) -> Option<f64> {
    let mut at = start;
    for _ in 0..FIT_STEPS {
        let ((centre, r), (moved, grown)) = (circle(at), slope(at));
        let (mut top, mut bottom) = (0.0, 0.0);
        for &p in points {
            let (d, l) = (minus(centre, p), distance(centre, p));
            if l <= 0.0 {
                return None;
            }
            let change = dot(d, moved) / l - grown;
            top += (l - r) * change;
            bottom += change * change;
        }
        if bottom <= f64::EPSILON {
            return None;
        }
        at -= top / bottom;
    }
    at.is_finite().then_some(at)
}

/// The farthest of `points` from the circle.
fn worst(points: &[P2], (centre, r): (P2, f64)) -> f64 {
    points.iter().map(|&p| (distance(p, centre) - r).abs()).fold(0.0, f64::max)
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn plus(p: P2, d: P2, by: f64) -> P2 {
    [p[0] + d[0] * by, p[1] + d[1] * by]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc_points(centre: P2, r: f64, from: f64, to: f64, steps: u32) -> Vec<P2> {
        (0..=steps)
            .map(|k| (from + (to - from) * f64::from(k) / f64::from(steps)).to_radians())
            .map(|t| [centre[0] + r * t.cos(), centre[1] + r * t.sin()])
            .collect()
    }

    #[test]
    fn a_rounding_read_past_its_ends_gets_its_drawn_radius_and_the_walls_stay() {
        // A 40 x 30 corner rounded with 5 mm; the arc was read from corners 0.1 mm along the sides.
        let mut run = arc_points([35.0, 25.0], 5.0, 0.0, 90.0, 12);
        run[0] = [40.0, 24.9];
        run[12] = [34.9, 30.0];
        let mut corners = vec![[0.0, 0.0], [40.0, 0.0], run[0], run[12], [0.0, 30.0]];
        let mut arcs = vec![None; 5];
        arcs[2] = Some(ArcSide { centre: [34.93, 24.93], r: 5.07, cw: false });
        let straight = |a: usize, b: usize| vec![corners[a], corners[b]];
        let runs = vec![straight(0, 1), straight(1, 2), run, straight(3, 4), straight(4, 0)];
        assert!(settle(&mut corners, &mut arcs, &runs, 1e-3));
        let arc = arcs[2].expect("still an arc");
        assert!((arc.r - 5.0).abs() < 1e-9 && distance(arc.centre, [35.0, 25.0]) < 1e-9, "{arc:?}");
        assert_eq!(corners, [[0.0, 0.0], [40.0, 0.0], [40.0, 25.0], [35.0, 30.0], [0.0, 30.0]]);
    }

    #[test]
    fn a_half_circle_takes_its_radius_from_the_sides_distance() {
        let run = arc_points([20.0, 3.0], 3.0, -90.0, 90.0, 16);
        let mut corners = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 6.0], [0.0, 6.0]];
        let mut arcs = vec![None, Some(ArcSide { centre: [19.98, 3.0], r: 3.01, cw: false }), None, None];
        let runs = vec![vec![corners[0], corners[1]], run, vec![corners[2], corners[3]], vec![corners[3], corners[0]]];
        assert!(settle(&mut corners, &mut arcs, &runs, 1e-3));
        let arc = arcs[1].expect("still an arc");
        assert!((arc.r - 3.0).abs() < 1e-9 && distance(arc.centre, [20.0, 3.0]) < 1e-6, "{arc:?}");
    }

    #[test]
    fn an_arc_meeting_its_sides_at_an_angle_stays_as_read() {
        // A flat bow over a wall: 30 degrees off both sides.
        let run = arc_points([10.0, 0.0], 10.0, 60.0, 120.0, 12);
        let mut corners = vec![[15.0, 0.0], run[0], run[12], [5.0, 0.0]];
        let mut arcs = vec![None, Some(ArcSide { centre: [10.0, 0.0], r: 10.0, cw: false }), None, None];
        let runs = vec![vec![corners[0], corners[1]], run, vec![corners[2], corners[3]], vec![corners[3], corners[0]]];
        let before = corners.clone();
        assert!(!settle(&mut corners, &mut arcs, &runs, 1e-3));
        assert_eq!(corners, before);
    }
}
