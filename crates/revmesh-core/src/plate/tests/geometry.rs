use std::f64::consts::PI;

use crate::plate::P2;
use crate::plate::geometry::{fit_circle, fit_torus, ransac_circle};

#[test]
fn fits_a_circle_exactly() {
    let ring: Vec<P2> = (0..12).map(|i| f64::from(i) * PI / 6.0).map(|a| [3.0 + 2.0 * a.cos(), -1.0 + 2.0 * a.sin()]).collect();
    let ([x, y], r) = fit_circle(&ring).expect("a circle");
    assert!((x - 3.0).abs() < 1e-12 && (y + 1.0).abs() < 1e-12 && (r - 2.0).abs() < 1e-12);
}

/// A fixed-seed RANSAC fit finds the circle through a rim's corners and drops the one an
/// exporter pushed off it, with the same answer on every run (roadmap 6.2).
#[test]
fn ransac_fits_a_circle_drops_outliers_and_is_deterministic() {
    let mut points: Vec<P2> = (0..16).map(|i| f64::from(i) * PI / 8.0).map(|a| [3.0 + 2.0 * a.cos(), -1.0 + 2.0 * a.sin()]).collect();
    points.push([5.5, -1.0]);
    let (c1, r1, in1) = ransac_circle(&points, 1e-3).expect("a circle");
    let (c2, r2, in2) = ransac_circle(&points, 1e-3).expect("a circle");
    assert_eq!(in1, in2);
    assert!((c1[0] - c2[0]).abs() < 1e-12 && (c1[1] - c2[1]).abs() < 1e-12 && (r1 - r2).abs() < 1e-12);
    assert_eq!(in1.len(), 16);
    assert!(!in1.contains(&16));
    assert!((c1[0] - 3.0).abs() < 1e-9 && (c1[1] + 1.0).abs() < 1e-9 && (r1 - 2.0).abs() < 1e-9);
}

/// Collinear points have no circle through them, so the RANSAC fit gives up.
#[test]
fn ransac_finds_no_circle_in_collinear_points() {
    let points: Vec<P2> = (0..6).map(|i| [f64::from(i), 2.0 * f64::from(i)]).collect();
    assert!(ransac_circle(&points, 1e-3).is_none());
}

/// The torus about a known axis is a circle in the (radial, axial) profile plane (roadmap 6.3):
/// the fit recovers a quarter round's centre and radius exactly, and gives up on coincident or
/// collinear profile points.
#[test]
fn fits_a_torus_profile_exactly() {
    let f = 1.5;
    let profile: Vec<P2> = [0.0, 0.3, 0.9, 1.2, PI / 2.0].iter().map(|a| [11.0 - f * a.sin(), f - f * a.cos()]).collect();
    let ([hr, d], r) = fit_torus(&profile, 1e-3).expect("a torus");
    assert!((hr - 11.0).abs() < 1e-9 && (d - f).abs() < 1e-9 && (r - f).abs() < 1e-9);
    // Coincident points fit no circle (the algebraic system is singular, and a garbage fit is
    // refused by the on-circle check).
    assert!(fit_torus(&[[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]], 1e-3).is_none());
    // Collinear points neither.
    assert!(fit_torus(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]], 1e-3).is_none());
    // A corner an exporter added within a facet lies inside the torus: the fit ignores it and
    // the result is still exact.
    let mut noisy = profile.clone();
    let mid = [f64::midpoint(profile[1][0], profile[2][0]), f64::midpoint(profile[1][1], profile[2][1])];
    noisy.push(mid);
    let ([hr, d], r) = fit_torus(&noisy, 1e-3).expect("a torus through the on-circle corners");
    assert!((hr - 11.0).abs() < 1e-9 && (d - f).abs() < 1e-9 && (r - f).abs() < 1e-9);
    // Only two distinct interior band locations (a round in three 30° bands): no circle, so
    // the caller falls back to the per-corner formula.
    let two = [[10.5, 0.134], [10.5, 0.134], [10.134, 0.5], [10.134, 0.5]];
    assert!(fit_torus(&two, 1e-3).is_none());
    // On-circle locations clustered in a narrow arc leave the unconstrained fit ill-conditioned:
    // refused on angular support, so the caller falls back to the per-corner formula.
    let narrow: Vec<P2> = [40.0_f64, 40.5, 41.0]
        .iter()
        .map(|deg| {
            let a = deg.to_radians();
            [11.0 - f * a.sin(), f - f * a.cos()]
        })
        .collect();
    assert!(fit_torus(&narrow, 1e-3).is_none());
}

/// The ellipse through a full loop's corners is fitted exactly (centre, semi-axes, angle),
/// axis-aligned or rotated, and the result passes the on-ellipse tolerance check.
#[test]
fn fits_an_ellipse_exactly() {
    use crate::plate::geometry::{ellipse_distance, fit_ellipse};
    use crate::recognize::EllipseSpec;
    let on = |e: &EllipseSpec, t: f64| {
        let (s, c) = e.angle.sin_cos();
        [e.centre[0] + e.a * t.cos() * c - e.b * t.sin() * s, e.centre[1] + e.a * t.cos() * s + e.b * t.sin() * c]
    };
    for (centre, a, b, angle) in [
        ([10.0, 20.0], 40.0, 25.0, 0.0),
        ([10.0, 20.0], 40.0, 25.0, 30.0_f64.to_radians()),
        ([40.0, 30.0], 20.0, 10.0, PI / 2.0), // vertical: the covariance's off-diagonal is zero
        ([-5.0, 3.0], 12.5, 12.5, 0.7),       // a circle: any angle, a == b
    ] {
        let ring: Vec<P2> = (0..64).map(|i| on(&EllipseSpec { centre, a, b, angle }, 2.0 * PI * f64::from(i) / 64.0)).collect();
        let e = fit_ellipse(&ring, 1e-6).expect("an ellipse");
        assert!((e.centre[0] - centre[0]).abs() < 1e-6 && (e.centre[1] - centre[1]).abs() < 1e-6, "{e:?}");
        assert!((e.a - a).abs() < 1e-6 && (e.b - b).abs() < 1e-6, "{e:?}");
        if (a - b).abs() > 1e-9 {
            let d = (e.angle - angle).rem_euclid(PI);
            assert!(d.min(PI - d) < 1e-6, "{e:?}");
        }
        assert!(ring.iter().all(|p| ellipse_distance(&e, *p) <= 1e-6));
    }
}

/// The fit recovers an ellipse from noisy loop points within the tolerance, and refuses a loop
/// that is no ellipse (one corner pushed off), and collinear points.
#[test]
fn fit_ellipse_handles_noise_and_refuses_non_ellipses() {
    use crate::plate::geometry::fit_ellipse;
    use crate::recognize::EllipseSpec;
    let e = EllipseSpec { centre: [0.0, 0.0], a: 30.0, b: 10.0, angle: 20.0_f64.to_radians() };
    let (s, c) = e.angle.sin_cos();
    let on = |t: f64| [e.a * t.cos() * c - e.b * t.sin() * s, e.a * t.cos() * s + e.b * t.sin() * c];
    let ring: Vec<P2> = (0..48)
        .map(|i| 2.0 * PI * f64::from(i) / 48.0)
        .map(|t| {
            let p = on(t);
            [p[0] + 1e-4 * t.sin(), p[1] + 1e-4 * t.cos()]
        })
        .collect();
    let f = fit_ellipse(&ring, 1e-3).expect("an ellipse through the noisy loop");
    assert!((f.a - 30.0).abs() < 1e-2 && (f.b - 10.0).abs() < 1e-2, "{f:?}");
    let mut off = ring.clone();
    off[7] = [off[7][0] + 0.5, off[7][1]];
    assert!(fit_ellipse(&off, 1e-3).is_none(), "a loop with a corner off the ellipse is no ellipse");
    let line: Vec<P2> = (0..10).map(|i| [f64::from(i), 0.0]).collect();
    assert!(fit_ellipse(&line, 1e-3).is_none());
    assert!(fit_ellipse(&ring[..5], 1e-3).is_none(), "fewer than six points fit no ellipse");
}

/// Two fitted ellipses are the same wall when their centres, semi-axes and every sampled point
/// agree within the tolerance. The angle is compared through the sampled points, not directly:
/// a near-circle's fitted angle is ill-conditioned (two single-precision rims of the same
/// ellipse can differ in it while the wall barely moves — codex finding on #143), so an
/// angle-times-radius bound would reject matching rims, while a genuinely turned ellipse's wall
/// really moves and is refused.
#[test]
fn same_ellipse_compares_walls_not_angles() {
    use crate::plate::geometry::same_ellipse;
    use crate::recognize::EllipseSpec;
    let near_circle = EllipseSpec { centre: [40.0, 25.0], a: 40.0, b: 39.99, angle: 0.3 };
    assert!(same_ellipse(&near_circle, &near_circle, 1e-3));
    // Angle differs by 1.4e-4 rad: times a = 40 that is 5.6e-3, over the tolerance, but the wall
    // moves by only about (a^2 - b^2) / (2a) * d ~ 1.4e-6 mm, so the rims match.
    let turned = EllipseSpec { angle: 0.3 + 1.4e-4, ..near_circle };
    assert!(same_ellipse(&near_circle, &turned, 1e-3), "the near-circle's walls coincide");
    // A real centre or semi-axis difference is refused.
    assert!(!same_ellipse(&near_circle, &EllipseSpec { centre: [40.0, 25.002], ..near_circle }, 1e-3));
    assert!(!same_ellipse(&near_circle, &EllipseSpec { a: 40.002, ..near_circle }, 1e-3));
    // A skinny ellipse turned by 0.01 rad moves its wall by ~0.15 mm: refused.
    let skinny = EllipseSpec { centre: [0.0, 0.0], a: 40.0, b: 20.0, angle: 0.0 };
    assert!(!same_ellipse(&skinny, &EllipseSpec { angle: 0.01, ..skinny }, 1e-3));
}
