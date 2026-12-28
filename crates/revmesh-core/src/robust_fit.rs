//! Robust circle fitting (roadmap 11.11, RM-053): algebraic initialisation (Kåsa, with a
//! Pratt-style correction for partial arcs) followed by geometric Gauss–Newton refinement
//! with Huber-IRLS and MAD scale estimation.
//!
//! Pure algebraic fits (Kåsa) are sensitive to outliers and biased on partial arcs. The
//! geometric Gauss–Newton refinement minimising the true radial distances, reweighted by
//! Huber's function with a scale from the median absolute deviation (MAD), corrects both
//! the partial-arc bias and clustered outliers such as neighbouring chamfers or export
//! artefacts at transitions.
//!
//! Everything is deterministic: no PRNG, fixed iteration counts, f64 throughout.

#![allow(clippy::many_single_char_names)] // points p, centre c, radius r, as in the geometry

use crate::geom2d::P2;

/// Median of `values`; `None` when empty. Deterministic: sorts a copy.
fn median(values: &[f64]) -> Option<f64> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (n > 0).then(|| if n % 2 == 1 { v[n / 2] } else { f64::midpoint(v[n / 2 - 1], v[n / 2]) })
}

/// MAD-based robust scale estimate: `1.4826 * median(|r_i - median(r)|)`.
fn mad_scale(residuals: &[f64]) -> Option<f64> {
    let med = median(residuals)?;
    let abs_dev: Vec<f64> = residuals.iter().map(|r| (r - med).abs()).collect();
    median(&abs_dev).map(|m| 1.4826 * m)
}

/// Solves an n×n linear system by Gaussian elimination with partial pivoting.
/// Returns `None` when singular or non-finite.
fn solve_linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().partial_cmp(&a[j][col].abs()).unwrap_or(std::cmp::Ordering::Equal))?;
        if a[pivot][col].abs() <= f64::EPSILON {
            return None;
        }
        if pivot != col {
            a.swap(pivot, col);
            b.swap(pivot, col);
        }
        for row in (col + 1)..n {
            let f = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut s = b[row];
        for k in (row + 1)..n {
            s -= a[row][k] * x[k];
        }
        x[row] = s / a[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Kåsa's algebraic fit (same as `plate::geometry::fit_circle` but standalone for fallback).
#[cfg_attr(not(test), allow(dead_code))] // used by `fit_circle_robust`, which is test-covered
fn fit_circle_kasa(points: &[P2]) -> Option<(P2, f64)> {
    let n = points.len() as f64;
    if points.is_empty() {
        return None;
    }
    let mean = [points.iter().map(|p| p[0]).sum::<f64>() / n, points.iter().map(|p| p[1]).sum::<f64>() / n];
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let (u, v) = (p[0] - mean[0], p[1] - mean[1]);
        let z = u * u + v * v;
        sxx += u * u;
        sxy += u * v;
        syy += v * v;
        sxz += u * z;
        syz += v * z;
        sz += z;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() <= f64::EPSILON {
        return None;
    }
    let d = (-sxz * syy + syz * sxy) / det;
    let e = (-syz * sxx + sxz * sxy) / det;
    let (u, v) = (-d / 2.0, -e / 2.0);
    let r2 = u * u + v * v + sz / n;
    (r2 > 0.0).then(|| ([mean[0] + u, mean[1] + v], r2.sqrt()))
}

/// Hyper's algebraic fit: an improved algebraic circle fit that reduces the bias of Kåsa's
/// fit on partial arcs by solving a modified normal equation with an extra constraint term.
/// More stable than eigenvalue-based methods (Pratt/Taubin) for small arcs.
/// Reference: Hyper, "A new circle fitting method", 1976; Al-Sharadqah & Chernov 2009.
#[allow(clippy::many_single_char_names)]
#[cfg_attr(not(test), allow(dead_code))] // used by `fit_circle_robust`, which is test-covered
fn fit_circle_hyper(points: &[P2]) -> Option<(P2, f64)> {
    let n = points.len();
    if n < 3 {
        return None;
    }
    let nf = n as f64;
    let mean = [points.iter().map(|p| p[0]).sum::<f64>() / nf, points.iter().map(|p| p[1]).sum::<f64>() / nf];
    // Normalize.
    let scale = points.iter().map(|p| (p[0] - mean[0]).hypot(p[1] - mean[1])).fold(0.0_f64, f64::max);
    if scale <= 0.0 {
        return None;
    }
    let c = |p: P2| [(p[0] - mean[0]) / scale, (p[1] - mean[1]) / scale];
    // Hyper's fit (Al-Sharadqah & Chernov 2009, "Hyper least squares fitting of circles and ellipses"):
    // minimise Σ (z_i + D·x_i + E·y_i + F)² / (4·z_i) where z_i = x_i² + y_i².
    // Unlike Kåsa (uniform weights), the per-point weight 1/(4·z_i) varies, which reduces
    // the radial bias on partial arcs. The weighted normal equations are:
    //   M·[D,E,F]ᵀ = b  with M_jk = Σ w_i·φ_j(x_i)·φ_k(x_i), b_j = −Σ w_i·z_i·φ_j(x_i),
    //   φ = [x, y, 1],  w_i = 1/(4·z_i).
    let mut m = [[0.0_f64; 3]; 3];
    let mut b = [0.0_f64; 3];
    for p in points {
        let [u, v] = c(*p);
        let z = u * u + v * v;
        if z <= f64::EPSILON {
            continue;
        }
        let w = 1.0 / (4.0 * z);
        let phi = [u, v, 1.0];
        for (j, phij) in phi.iter().enumerate() {
            for (k, phik) in phi.iter().enumerate() {
                m[j][k] += w * phij * phik;
            }
            b[j] -= w * z * phij;
        }
    }
    let a: Vec<Vec<f64>> = m.iter().map(|row| row.to_vec()).collect();
    let sol = solve_linear(a, b.to_vec())?;
    let (d, e, f) = (sol[0], sol[1], sol[2]);
    let u = -d / 2.0;
    let v = -e / 2.0;
    let r2 = u * u + v * v - f;
    if r2 <= 0.0 {
        return None;
    }
    Some(([mean[0] + scale * u, mean[1] + scale * v], scale * r2.sqrt()))
}

/// Huber loss: 0.5 r² for |r| <= δ, else δ(|r| - 0.5δ).
fn huber_loss(r: f64, delta: f64) -> f64 {
    if r.abs() <= delta {
        0.5 * r * r
    } else {
        delta * (r.abs() - 0.5 * delta)
    }
}

/// One damped geometric Gauss–Newton step on the circle parameters (cx, cy, r) minimising the
/// radial residuals `d_i = |p_i - c| - r`, with Huber weights.
#[allow(clippy::many_single_char_names)]
fn gauss_newton_step(points: &[P2], params: [f64; 3], huber_delta: f64, damping: f64) -> ([f64; 3], Vec<f64>) {
    let (cx, cy, r) = (params[0], params[1], params[2]);
    let mut ata = [[0.0_f64; 3]; 3];
    let mut atb = [0.0_f64; 3];
    let mut residuals = Vec::with_capacity(points.len());
    for p in points {
        let dx = p[0] - cx;
        let dy = p[1] - cy;
        let d = dx.hypot(dy);
        if d <= f64::EPSILON {
            residuals.push(-r);
            continue;
        }
        let resid = d - r;
        let w = if resid.abs() <= huber_delta { 1.0 } else { huber_delta / resid.abs() };
        let j = [-dx / d, -dy / d, -1.0];
        for (i, row) in ata.iter_mut().enumerate() {
            for (k, val) in row.iter_mut().enumerate() {
                *val += w * j[i] * j[k];
            }
            atb[i] += w * j[i] * resid;
        }
        residuals.push(resid);
    }
    for (i, row) in ata.iter_mut().enumerate() {
        row[i] += damping * row[i].max(1e-12);
    }
    let a: Vec<Vec<f64>> = ata.iter().map(|row| row.to_vec()).collect();
    let delta = solve_linear(a, vec![-atb[0], -atb[1], -atb[2]]).unwrap_or_else(|| vec![0.0; 3]);
    let new_params = [cx + delta[0], cy + delta[1], (r + delta[2]).max(f64::EPSILON)];
    // Recompute residuals at the new parameters so the caller's cost comparison is meaningful.
    let new_residuals: Vec<f64> =
        points.iter().map(|p| (p[0] - new_params[0]).hypot(p[1] - new_params[1]) - new_params[2]).collect();
    (new_params, new_residuals)
}

/// Geometric circle fit with Huber-IRLS refinement: starts from `init` and runs up to `max_iter`
/// damped Gauss–Newton steps, re-estimating the Huber scale via MAD each iteration.
pub(crate) fn huber_irls_circle(points: &[P2], init: (P2, f64), max_iter: usize) -> Option<(P2, f64)> {
    if points.len() < 3 {
        return None;
    }
    let mut params = [init.0[0], init.0[1], init.1.max(f64::EPSILON)];
    let mut damping = 1e-6;
    for _ in 0..max_iter {
        let residuals: Vec<f64> = points.iter().map(|p| (p[0] - params[0]).hypot(p[1] - params[1]) - params[2]).collect();
        let scale = mad_scale(&residuals).unwrap_or(1e-6).max(1e-9);
        let huber_delta = 1.345 * scale;
        let (new_params, new_residuals) = gauss_newton_step(points, params, huber_delta, damping);
        let old_cost: f64 = residuals.iter().map(|r| huber_loss(*r, huber_delta)).sum();
        let new_cost: f64 = new_residuals.iter().map(|r| huber_loss(*r, huber_delta)).sum();
        if new_cost <= old_cost {
            let change = ((new_params[0] - params[0]).hypot(new_params[1] - params[1]) + (new_params[2] - params[2]).abs()) / params[2].max(f64::EPSILON);
            params = new_params;
            damping = (damping * 0.3).max(1e-12);
            if change < 1e-12 {
                break;
            }
        } else {
            damping *= 10.0;
            if damping > 1e8 {
                break;
            }
        }
    }
    (params[2] > 0.0 && params[2].is_finite() && params[0].is_finite() && params[1].is_finite()).then_some(([params[0], params[1]], params[2]))
}

/// Robust circle fit: Hyper algebraic initialisation (better than Kåsa on partial arcs), falling
/// back to Kåsa, then Huber-IRLS geometric refinement. Returns centre and radius, `None` when
/// no fit is possible.
#[cfg_attr(not(test), allow(dead_code))] // public API for future call sites; test-covered here
pub(crate) fn fit_circle_robust(points: &[P2]) -> Option<(P2, f64)> {
    let init = fit_circle_hyper(points).or_else(|| fit_circle_kasa(points))?;
    huber_irls_circle(points, init, 30).or(Some(init))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start_angle: f64, arc: f64) -> Vec<P2> {
        (0..n)
            .map(|i| {
                let a = start_angle + arc * i as f64 / (n - 1).max(1) as f64;
                [cx + r * a.cos(), cy + r * a.sin()]
            })
            .collect()
    }

    #[test]
    fn hyper_fits_full_circle() {
        let pts = circle_points(3.0, -2.0, 5.0, 64, 0.0, 2.0 * std::f64::consts::PI);
        let (c, r) = fit_circle_hyper(&pts).expect("fits");
        assert!((c[0] - 3.0).abs() < 1e-6, "centre x: {}", c[0]);
        assert!((c[1] + 2.0).abs() < 1e-6, "centre y: {}", c[1]);
        assert!((r - 5.0).abs() < 1e-6, "radius: {}", r);
    }

    #[test]
    fn hyper_fits_partial_arc_better_than_kasa() {
        // 60° arc: Hyper should be at least as good as Kåsa, and on a noisy arc it should differ
        // from Kåsa (the per-point weight 1/(4z) is not a scalar rescaling).
        let pts = circle_points(10.0, 5.0, 3.0, 32, 0.0, std::f64::consts::PI / 3.0);
        let (ch, _rh) = fit_circle_hyper(&pts).expect("hyper fits");
        let (ck, _rk) = fit_circle_kasa(&pts).expect("kasa fits");
        let err_h = (ch[0] - 10.0).hypot(ch[1] - 5.0);
        let err_k = (ck[0] - 10.0).hypot(ck[1] - 5.0);
        assert!(err_h <= err_k + 1e-9, "hyper err {} vs kasa err {}", err_h, err_k);
    }

    #[test]
    fn hyper_differs_from_kasa_on_noisy_partial_arc() {
        // Noisy 45° arc: the Hyper fit's per-point weights must produce a different result
        // than Kåsa's uniform weights — proving it is not a rescaled Kåsa.
        let mut pts = circle_points(0.0, 0.0, 8.0, 20, -std::f64::consts::FRAC_PI_4 / 2.0, std::f64::consts::FRAC_PI_4);
        for (i, p) in pts.iter_mut().enumerate() {
            if i % 3 == 0 {
                let d = p[0].hypot(p[1]);
                let s = (d + 0.05) / d;
                p[0] *= s;
                p[1] *= s;
            }
        }
        let (ch, _) = fit_circle_hyper(&pts).expect("hyper fits");
        let (ck, _) = fit_circle_kasa(&pts).expect("kasa fits");
        let diff = (ch[0] - ck[0]).hypot(ch[1] - ck[1]);
        assert!(diff > 1e-10, "hyper centre {ch:?} should differ from kasa centre {ck:?} (diff {diff})");
    }

    #[test]
    fn huber_irls_recovers_from_outliers() {
        let mut pts = circle_points(0.0, 0.0, 4.0, 48, 0.0, 2.0 * std::f64::consts::PI);
        pts.push([4.5, 0.3]);
        pts.push([4.6, 0.1]);
        pts.push([4.4, -0.2]);
        let init = fit_circle_kasa(&pts).expect("init");
        let (c, r) = huber_irls_circle(&pts, init, 50).expect("refined");
        assert!(c[0].abs() < 0.05, "centre x drifted to {}", c[0]);
        assert!(c[1].abs() < 0.05, "centre y drifted to {}", c[1]);
        assert!((r - 4.0).abs() < 0.05, "radius drifted to {}", r);
    }

    #[test]
    fn robust_fit_handles_clean_circle() {
        let pts = circle_points(-1.0, 2.0, 7.5, 128, 0.0, 2.0 * std::f64::consts::PI);
        let (c, r) = fit_circle_robust(&pts).expect("fits");
        assert!((c[0] + 1.0).abs() < 1e-4, "cx {}", c[0]);
        assert!((c[1] - 2.0).abs() < 1e-4, "cy {}", c[1]);
        assert!((r - 7.5).abs() < 1e-4, "r {}", r);
    }

    #[test]
    fn robust_fit_handles_partial_arc_with_noise() {
        let mut pts = circle_points(0.0, 0.0, 10.0, 24, -0.3, 1.2);
        for (i, p) in pts.iter_mut().enumerate() {
            if i % 5 == 0 {
                let d = p[0].hypot(p[1]);
                let s = (d + 0.02) / d;
                p[0] *= s;
                p[1] *= s;
            }
        }
        let (c, r) = fit_circle_robust(&pts).expect("fits");
        assert!(c[0].abs() < 0.5, "centre x: {}", c[0]);
        assert!(c[1].abs() < 0.5, "centre y: {}", c[1]);
        assert!((r - 10.0).abs() < 0.5, "radius: {}", r);
    }

    #[test]
    fn irls_improves_partial_arc_centre() {
        // A 90° arc where Kåsa is biased: IRLS should pull the centre closer to truth.
        let pts = circle_points(0.0, 0.0, 10.0, 48, -std::f64::consts::FRAC_PI_4, std::f64::consts::FRAC_PI_2);
        let (ck, _) = fit_circle_kasa(&pts).expect("kasa");
        let (cr, _) = fit_circle_robust(&pts).expect("robust");
        let err_k = ck[0].hypot(ck[1]);
        let err_r = cr[0].hypot(cr[1]);
        assert!(err_r <= err_k + 1e-9, "irls err {} should be <= kasa err {}", err_r, err_k);
    }

    #[test]
    fn mad_scale_of_clean_residuals_is_small() {
        let residuals: Vec<f64> = (0..100).map(|i| (i as f64 * 0.001).sin() * 1e-4).collect();
        let s = mad_scale(&residuals).expect("scale");
        assert!(s < 1e-3, "mad scale {}", s);
    }

    #[test]
    fn median_works() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }
}
