//! Arcs cut off in the middle of a facet, put back onto their circle.
//!
//! A program that cuts a meshed round body with a plane, as OpenSCAD does, leaves the last facet
//! short: its new corner lies on the chord and so inside the circle, by up to the facet's whole bow.
//! An arc read through that corner gets another centre and radius (46.02 mm in place of 48 mm), or
//! falls apart into two arcs and a splinter of a side. So the corner moves along the straight side
//! it ends, to where that meets the circle the arc's other corners lie on.

use super::{MAX_ARC_STEP, MAX_BOW, SLACK, angle, distance};
use crate::combined::silhouette::P2;
use crate::round_walls::fit_circle;

/// The corners, next to the clipped one, the circle is read from.
const FROM: usize = 4;
/// The corners it may take in at most.
const UP_TO: usize = 24;
/// The least these must turn in all, or their circle is a guess.
const MIN_TURN: f64 = 2.0 * MAX_ARC_STEP / 3.0;
/// Below this sine the straight side runs too nearly along the circle to end it anywhere.
const SHALLOW: f64 = 0.1;

/// `ring` with every clipped corner where the straight side it ends meets the arc's circle.
pub(super) fn restore(ring: &[P2], tol: f64) -> Vec<P2> {
    let n = ring.len();
    if n < FROM + 2 {
        return ring.to_vec();
    }
    let of = |i: usize| [1, n - 1].into_iter().find_map(|step| on_circle(ring, i, step, tol));
    ring.iter().enumerate().map(|(i, p)| of(i).unwrap_or(*p)).collect()
}

/// Where corner `i` belongs when the arc that starts there, `step` by `step` round the ring, was clipped.
fn on_circle(ring: &[P2], i: usize, step: usize, tol: f64) -> Option<P2> {
    let n = ring.len();
    let at = |k: usize| ring[(i + k * step) % n];
    let (p, before) = (ring[i], ring[(i + n - step) % n]);
    let (centre, r, facet) = circle_after(&at, UP_TO.min(n - 2), tol)?;
    // Inside by what the facet's chord leaves there, which is more than an exact corner is off.
    let inside = r - distance(p, centre);
    let short = distance(p, at(1));
    let bow = short * (facet - short).max(0.0) / (2.0 * r);
    if inside <= tol || inside > (bow + tol).min(MAX_BOW) {
        return None;
    }
    // Along the side before it, which is not the arc's own.
    let along = [p[0] - before[0], p[1] - before[1]];
    let long = along[0].hypot(along[1]);
    let d = along.map(|x| x / long);
    let from = [p[0] - centre[0], p[1] - centre[1]];
    if long <= SLACK * tol || (d[0] * from[0] + d[1] * from[1]).abs() <= SHALLOW * r {
        return None;
    }
    // |from + t d| = r, the root nearer to the corner.
    let b = d[0] * from[0] + d[1] * from[1];
    let root = (b * b + r * r - from[0] * from[0] - from[1] * from[1]).sqrt();
    let t = if b > 0.0 { root - b } else { -root - b };
    (t.abs() <= MAX_BOW).then(|| [p[0] + t * d[0], p[1] + t * d[1]])
}

/// The circle the corners from 1 on lie on, as many as do up to `most`, with the longest of their sides.
fn circle_after(at: &impl Fn(usize) -> P2, most: usize, tol: f64) -> Option<(P2, f64, f64)> {
    let mut found = None;
    let mut run = Vec::with_capacity(most);
    let (mut turned, mut longest) = (0.0, 0.0_f64);
    for k in 1..=most {
        run.push(at(k));
        if k >= 2 {
            longest = longest.max(distance(at(k - 1), at(k)));
        }
        if k >= 3 {
            let step = angle(at(k - 2), at(k - 1), at(k));
            if step.abs() > MAX_ARC_STEP {
                break;
            }
            turned += step;
        }
        if k < FROM {
            continue;
        }
        let Some((centre, r)) = fit_circle(&run) else { continue };
        if run.iter().any(|p| (distance(*p, centre) - r).abs() > tol) {
            break;
        }
        if turned.abs() >= MIN_TURN {
            found = Some((centre, r, longest));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc of `r` in 96 facets, cut off at y = ±`half` in the middle of a facet.
    fn cut_disc(r: f64, half: f64) -> Vec<P2> {
        let at = |i: usize| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / 96.0).sin_cos();
            [r * c, r * s]
        };
        let mut ring = Vec::new();
        for i in 0..96 {
            let (a, b) = (at(i), at(i + 1));
            if a[1].abs() <= half {
                ring.push(a);
            }
            if (a[1].abs() > half) != (b[1].abs() > half) {
                let y = half.copysign(a[1]);
                ring.push([a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]), y]);
            }
        }
        ring
    }

    #[test]
    fn a_disc_cut_off_by_two_planes_gets_its_corners_back_on_the_circle() {
        let ring = cut_disc(48.0, 21.0);
        let restored = restore(&ring, 1e-3);
        let moved: Vec<(P2, P2)> = ring.iter().copied().zip(restored).filter(|(a, b)| distance(*a, *b) > 0.0).collect();
        assert_eq!(moved.len(), 4);
        for (was, is) in moved {
            assert!(48.0 - distance(was, [0.0; 2]) > 5e-3, "{was:?}");
            assert!((distance(is, [0.0; 2]) - 48.0).abs() < 1e-6 && (is[1].abs() - 21.0).abs() < 1e-9, "{is:?}");
        }
    }

    #[test]
    fn a_cut_disc_is_two_arcs_of_one_circle() {
        let shape = super::super::arc_sides(&cut_disc(48.0, 21.0), 1e-3);
        let arcs: Vec<_> = shape.arcs.iter().flatten().collect();
        assert_eq!((shape.corners.len(), arcs.len()), (4, 2), "{:?}", shape.corners);
        assert!(arcs.iter().all(|a| (a.r - 48.0).abs() < 2e-3 && distance(a.centre, [0.0; 2]) < 3e-3), "{arcs:?}");
        // The sides are still those of the mesh.
        assert!(shape.chords.iter().all(|(a, ..)| cut_disc(48.0, 21.0).contains(a)));
    }

    #[test]
    fn a_rounded_corner_stays_as_it_is() {
        // Its arcs start on the straight sides, where no facet was cut.
        let mut ring = vec![[0.0, 0.0], [40.0, 0.0]];
        ring.extend((0..=12).map(|i| (f64::from(i) * 7.5_f64).to_radians().sin_cos()).map(|(s, c)| [35.0 + 5.0 * c, 25.0 + 5.0 * s]));
        ring.push([0.0, 30.0]);
        assert_eq!(restore(&ring, 1e-3), ring);
    }
}
