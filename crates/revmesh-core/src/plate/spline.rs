//! A smooth curve that is no circular arc: a natural cubic spline through a run of outline
//! corners (roadmap 5.2's spline sides), fitted through as few of them as keep every corner
//! within the tolerance — like SolidCraft's fit-spline tool, so the sketch written from it is
//! one `spline` curve through the same points. The curve is parameterised by cumulative chord
//! length with natural ends, the same interpolation a fit spline uses.

use super::P2;
use super::geometry::{distance, segment_distance};

/// Samples per spline span when the curve is drawn as a polyline.
pub(crate) const SPAN_SAMPLES: usize = 16;

/// The cumulative chord length at each of `pts` (its spline parameter).
fn params(pts: &[P2]) -> Vec<f64> {
    let mut t = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        t[i] = t[i - 1] + distance(pts[i - 1], pts[i]);
    }
    t
}

/// The natural cubic spline through `pts`: the second derivatives of x and y at the points, from
/// the tridiagonal system with natural ends (`M_0 = M_{n-1} = 0`), solved by the Thomas
/// algorithm. `None` for fewer than two points.
fn second_derivs(pts: &[P2]) -> Option<(Vec<f64>, Vec<f64>)> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let t = params(pts);
    if t[n - 1] <= 0.0 {
        return None;
    }
    let solve = |f: &[f64]| -> Vec<f64> {
        let mut m = vec![0.0; n];
        if n == 2 {
            return m;
        }
        // Forward sweep of the Thomas algorithm on h_{i-1} M_{i-1} + 2(h_{i-1}+h_i) M_i +
        // h_i M_{i+1} = 6 ((f_{i+1}-f_i)/h_i - (f_i-f_{i-1})/h_{i-1}).
        let mut cp = vec![0.0; n];
        let mut dp = vec![0.0; n];
        for i in 1..n - 1 {
            let (h0, h1) = (t[i] - t[i - 1], t[i + 1] - t[i]);
            let a = h0;
            let b = 2.0 * (h0 + h1);
            let c = h1;
            let d = 6.0 * ((f[i + 1] - f[i]) / h1 - (f[i] - f[i - 1]) / h0);
            let den = b - a * cp[i - 1];
            cp[i] = c / den;
            dp[i] = (d - a * dp[i - 1]) / den;
        }
        for i in (1..n - 1).rev() {
            m[i] = dp[i] - cp[i] * m[i + 1];
        }
        m
    };
    let mx = solve(&pts.iter().map(|p| p[0]).collect::<Vec<_>>());
    let my = solve(&pts.iter().map(|p| p[1]).collect::<Vec<_>>());
    Some((mx, my))
}

/// The spline through the points at parameters `t` at parameter `at` in `[0, t_last]`.
fn eval(xs: &[f64], ys: &[f64], mx: &[f64], my: &[f64], t: &[f64], at: f64) -> P2 {
    let n = t.len();
    let i = (1..n).find(|&i| at <= t[i]).unwrap_or(n - 1);
    let (h, ta, tb) = (t[i] - t[i - 1], at - t[i - 1], t[i] - at);
    let f = |p: &[f64], m: &[f64]| {
        let (a, b) = (p[i - 1], p[i]);
        let (ma, mb) = (m[i - 1], m[i]);
        a * tb / h + b * ta / h + ((tb * tb * tb / h - h * tb) * ma + (ta * ta * ta / h - h * ta) * mb) / 6.0
    };
    [f(xs, mx), f(ys, my)]
}

/// The spline through `pts` as a polyline, `per_span` samples per span, endpoints included.
pub(crate) fn spline_polyline(pts: &[P2], per_span: usize) -> Vec<P2> {
    let Some((mx, my)) = second_derivs(pts) else { return pts.to_vec() };
    let t = params(pts);
    let xs: Vec<f64> = pts.iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p[1]).collect();
    let n = pts.len();
    let mut out = Vec::with_capacity((n - 1) * per_span + 1);
    for i in 0..n - 1 {
        for s in 0..per_span {
            out.push(eval(&xs, &ys, &mx, &my, &t, t[i] + (t[i + 1] - t[i]) * s as f64 / per_span as f64));
        }
    }
    out.push(pts[n - 1]);
    out
}

/// The distance from `p` to the polyline `poly`.
pub(crate) fn poly_distance(p: P2, poly: &[P2]) -> f64 {
    poly.windows(2).map(|w| segment_distance(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
}

/// The spline through `pts` as a polyline dense enough to lie within `tol` of the exact curve:
/// a chord's sagitta on a circle of radius `rho` is `chord²/(8 rho)`, so the samples per span
/// follow from the span's chord and the curve's smallest radius of curvature (estimated on a
/// coarse sampling). Capped so the polyline stays a sane size; past the cap the curve is too
/// tight for the tolerance and the checks that use this refuse it.
#[allow(clippy::cast_sign_loss)] // per_span is a count of samples, never negative
pub(crate) fn spline_polyline_tol(pts: &[P2], tol: f64) -> Vec<P2> {
    let coarse = spline_polyline(pts, 8);
    let rho = polyline_min_radius(&coarse).max(tol);
    // The chord length whose sagitta on a circle of radius `rho` is tol/4.
    let h = (2.0 * rho * (tol / 4.0)).sqrt().max(tol);
    let spans = pts.len().saturating_sub(1).max(1);
    let mut per_span = 8_usize;
    for w in pts.windows(2) {
        per_span = per_span.max((distance(w[0], w[1]) / h).ceil() as usize);
    }
    per_span = per_span.min((8_192 / spans).max(8));
    spline_polyline(pts, per_span)
}

/// Most fit points a spline side gets.
const MAX_FIT_POINTS: usize = 128;

/// How many of a long run's corners the greedy fit measures per round: a fine mesh's run has
/// thousands of corners, and measuring them all every round would be quadratic; an evenly
/// spaced probe of this many stands in for them while the points are chosen, and the final
/// spline is checked against a probe of the whole run once.
const PROBE: usize = 128;

/// How many of a very long run's corners the final check measures.
const FINAL_PROBE: usize = 2048;

/// An evenly spaced probe of `n` indices with both endpoints, at most `cap` of them.
fn probe_of(n: usize, cap: usize) -> Vec<usize> {
    if n <= cap {
        return (0..n).collect();
    }
    let step = n.div_ceil(cap - 1);
    let mut v: Vec<usize> = (0..n).step_by(step).collect();
    if v.last() != Some(&(n - 1)) {
        v.push(n - 1);
    }
    v
}

/// Fits a spline through as few of `pts` — in order along the curve — as keep every given one
/// within `tol` of the spline: start from three spread points and add, each round, the point
/// farthest from the spline, until the tolerance is met (as SolidCraft's fit-spline tool does,
/// so the written sketch's `spline` curve goes through the same points). Returns the chosen
/// points, endpoints included. `None` when fewer than three points or the run is too rough for
/// one spline of at most [`MAX_FIT_POINTS`] points.
pub(crate) fn fit_spline(pts: &[P2], tol: f64) -> Option<Vec<P2>> {
    let n = pts.len();
    if n < 3 {
        return None;
    }
    let probe = probe_of(n, PROBE);
    let mut chosen: Vec<usize> = vec![0, n / 2, n - 1];
    loop {
        let sel: Vec<P2> = chosen.iter().map(|&i| pts[i]).collect();
        let poly = spline_polyline_tol(&sel, tol);
        let dev = probe.iter().map(|&i| poly_distance(pts[i], &poly)).fold(0.0_f64, f64::max);
        if dev <= tol {
            // The probe is met: check the spline against a probe of the whole run once.
            if probe_of(n, FINAL_PROBE).iter().all(|&i| poly_distance(pts[i], &poly) <= tol) {
                return Some(sel);
            }
            return None;
        }
        // Add the farthest corner that is not a fit point yet.
        let worst = probe
            .iter()
            .filter(|i| !chosen.contains(i))
            .map(|&i| (i, poly_distance(pts[i], &poly)))
            .fold((0_usize, -1.0_f64), |(wi, wd), (i, d)| if d > wd { (i, d) } else { (wi, wd) });
        if chosen.len() >= MAX_FIT_POINTS || worst.1 < 0.0 {
            // Past the cap the run is too rough for one spline side and stays a mesh.
            return None;
        }
        chosen.push(worst.0);
        chosen.sort_unstable();
    }
}

/// The smallest radius of curvature of the polyline `poly`, from the turn at each interior
/// corner (`rho = |seg| / |turn|` for a gentle turn), which bounds a chord's sagitta the way a
/// circle's radius does. Infinite for a straight polyline.
pub(crate) fn polyline_min_radius(poly: &[P2]) -> f64 {
    let mut rho = f64::INFINITY;
    for w in poly.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        let seg = distance(a, b).min(distance(b, c));
        if turn.abs() > 1e-12 {
            rho = rho.min(seg / turn.abs());
        }
    }
    rho
}

/// The signed area between the polyline `poly` (from its first to its last point) and the
/// straight chord between them: what replacing a side's chord by the curve adds to the loop's
/// signed area.
pub(crate) fn polyline_side_area(poly: &[P2]) -> f64 {
    let mut area = 0.0;
    for w in poly.windows(2) {
        area += w[0][0] * w[1][1] - w[0][1] * w[1][0];
    }
    let (a, b) = (poly[0], poly[poly.len() - 1]);
    0.5 * (area - (a[0] * b[1] - a[1] * b[0]))
}
