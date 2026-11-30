use crate::plate::P2;
use crate::plate::spline::{fit_spline, poly_distance, polyline_min_radius, polyline_side_area, spline_polyline, spline_polyline_tol};

/// The parabola `y = x^2` sampled along it: a natural cubic spline through the samples passes
/// through each of them and stays within the tolerance of the dense polyline.
#[test]
fn spline_through_samples_passes_through_them() {
    let pts: Vec<P2> = (0..=20)
        .map(|i| {
            let x = f64::from(i) / 2.0 - 5.0;
            [x, x * x]
        })
        .collect();
    let poly = spline_polyline(&pts, 16);
    for p in &pts {
        assert!(poly_distance(*p, &poly) <= 1e-9, "{p:?} off the polyline");
    }
    // The dense-for-tolerance polyline lies within the tolerance of the exact curve too.
    let dense = spline_polyline_tol(&pts, 1e-3);
    for p in &pts {
        assert!(poly_distance(*p, &dense) <= 1e-3, "{p:?} off the dense polyline");
    }
}

/// The greedy fit keeps as few points as hold the tolerance: a parabola is held by its three
/// spread samples within 0.01, and a straight run needs only its endpoints' spread.
#[test]
fn fit_spline_keeps_as_few_points_as_the_tolerance_allows() {
    let pts: Vec<P2> = (0..=40)
        .map(|i| {
            let x = f64::from(i) / 4.0 - 5.0;
            [x, x * x]
        })
        .collect();
    let fit = fit_spline(&pts, 0.01).expect("fits");
    assert!(fit.len() < pts.len(), "fewer fit points than samples: {}", fit.len());
    let poly = spline_polyline_tol(&fit, 0.01);
    assert!(pts.iter().all(|p| poly_distance(*p, &poly) <= 0.01));
    // Fewer than three points fit nothing.
    assert!(fit_spline(&pts[..2], 0.01).is_none());
}

/// A run too rough for one spline of the point cap is refused: a zigzag smoothed just enough to
/// keep its turns one way does not fit within the tolerance.
#[test]
fn a_rough_run_is_refused() {
    let pts: Vec<P2> = (0..140)
        .map(|i| {
            let t = f64::from(i) / 140.0 * 6.0;
            [30.0 + 25.0 * (1.0 - t / 6.0) * t.cos(), 20.0 + 25.0 * (1.0 - t / 6.0) * t.sin() + 0.2 * (f64::from(i) * 11.3).sin()]
        })
        .collect();
    assert!(fit_spline(&pts, 1e-3).is_none(), "the wiggles fit no spline within the tolerance");
}

/// The polyline's min radius of curvature follows the turns: a straight polyline has none, a
/// quarter circle of radius 10 has 10.
#[test]
fn polyline_min_radius_follows_the_turns() {
    let straight: Vec<P2> = (0..=10).map(|i| [f64::from(i), 0.0]).collect();
    assert!(polyline_min_radius(&straight).is_infinite());
    let quarter: Vec<P2> = (0..=16)
        .map(|i| {
            let a = f64::from(i) * (std::f64::consts::PI / 2.0) / 16.0;
            [10.0 * a.cos(), 10.0 * a.sin()]
        })
        .collect();
    let rho = polyline_min_radius(&quarter);
    assert!((rho - 10.0).abs() < 0.5, "rho {rho}");
}

/// The side area between a bulging polyline and its chord is signed: positive bulging out of a
/// counter-clockwise loop's interior, negative bulging in.
#[test]
fn polyline_side_area_is_signed() {
    let bulge: Vec<P2> = (0..=8)
        .map(|i| {
            let x = f64::from(i);
            [x, 2.0 * (1.0 - (x - 4.0) * (x - 4.0) / 16.0) - 1.0]
        })
        .collect();
    // From [0,-1] to [8,-1] bulging up (against the chord): negative for a CCW loop's top side.
    let up = polyline_side_area(&bulge);
    let mut down = bulge.clone();
    for p in &mut down {
        p[1] = -p[1];
    }
    assert!(up < 0.0 && polyline_side_area(&down) > 0.0, "{up}");
    assert!((up + polyline_side_area(&down)).abs() < 1e-12);
    // A straight polyline has no area off its chord.
    let line: Vec<P2> = vec![[0.0, 0.0], [5.0, 0.0]];
    assert_eq!(polyline_side_area(&line), 0.0);
}

/// The final acceptance check covers every vertex of the run, not just a probe: a localized
/// deviation at an index the greedy probe never measures still refuses the fit (review finding
/// on #150). Here 4,097 points lie on one three-point spline except vertex 1,000, pushed off by
/// ten times the tolerance.
#[test]
fn a_localized_deviation_off_the_probe_refuses_the_fit() {
    let tol = 1e-3;
    let base = spline_polyline(&[[0.0, 0.0], [50.0, 10.0], [100.0, 0.0]], 2048);
    assert_eq!(base.len(), 4097);
    assert!(fit_spline(&base, tol).is_some(), "the clean run fits");
    let mut perturbed = base.clone();
    perturbed[1000][1] += 10.0 * tol;
    assert!(fit_spline(&perturbed, tol).is_none(), "vertex 1000 lies 10x tol off, and is not in the greedy probe");
}
