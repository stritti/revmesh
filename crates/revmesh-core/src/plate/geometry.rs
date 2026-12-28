//! 2D geometry on the plate's top face: distances, areas, boundary loops, circle fits and
//! ellipse fits.

use std::collections::{BTreeMap, HashMap};

use super::{P2, WELD_GRID_TOL};
use crate::reason::Reason;
use crate::recognize::EllipseSpec;
/// The distance from `p` to the line through `a` and `b`.
pub(super) fn line_distance(p: P2, a: P2, b: P2) -> f64 {
    let (u, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    (u[0] * w[1] - u[1] * w[0]).abs() / u[0].hypot(u[1])
}

/// The closed loop's sides, from each corner to the next.
pub(super) fn segments(l: &[P2]) -> impl Iterator<Item = (P2, P2)> + '_ {
    l.iter().enumerate().map(|(i, a)| (*a, l[(i + 1) % l.len()]))
}

/// How far the longest side of `l`, a loop meshed round a circle of radius `r`, comes inside
/// that circle.
pub(super) fn sagitta(l: &[P2], r: f64) -> f64 {
    let longest = segments(l).map(|(a, b)| distance(a, b)).fold(0.0, f64::max).min(2.0 * r);
    r - (r * r - longest * longest / 4.0).sqrt()
}

/// The distance from `p` to the segment from `a` to `b`.
pub(super) fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let (u, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let len2 = u[0] * u[0] + u[1] * u[1];
    let t = if len2 == 0.0 { 0.0 } else { ((w[0] * u[0] + w[1] * u[1]) / len2).clamp(0.0, 1.0) };
    distance(p, [a[0] + t * u[0], a[1] + t * u[1]])
}

/// The closed boundary loops of a set of counter-clockwise triangles: outlines run
/// counter-clockwise, holes clockwise.
pub(super) fn boundary_loops(triangles: &[[P2; 3]], tol: f64) -> Result<Vec<Vec<P2>>, Reason> {
    // Corners that are the same point in the file can differ in the last bit after the offset
    // was subtracted, so they are welded on a grid well below the tolerance.
    let grid = tol / WELD_GRID_TOL;
    let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
    let mut points: Vec<P2> = Vec::new();
    let mut id = |p: P2| {
        let key = ((p[0] / grid).round() as i64, (p[1] / grid).round() as i64);
        *ids.entry(key).or_insert_with(|| {
            points.push(p);
            points.len() - 1
        })
    };
    let mut edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for t in triangles {
        let [a, b, c] = t.map(&mut id);
        if a == b || b == c || c == a {
            continue;
        }
        for edge in [(a, b), (b, c), (c, a)] {
            *edges.entry(edge).or_default() += 1;
        }
    }
    let mut next: BTreeMap<usize, usize> = BTreeMap::new();
    for (&(a, b), &count) in &edges {
        if count > 1 {
            return Err(Reason::new("reason.face.overlaps"));
        }
        if !edges.contains_key(&(b, a)) && next.insert(a, b).is_some() {
            return Err(Reason::new("reason.face.touches"));
        }
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut current = start;
        let mut ring = Vec::new();
        while let Some(to) = next.remove(&current) {
            ring.push(points[current]);
            current = to;
        }
        if current != start || ring.len() < 3 {
            return Err(Reason::new("reason.face.open_edge"));
        }
        loops.push(ring);
    }
    Ok(loops)
}

pub(super) use crate::geom2d::{distance, signed_area};

/// A fixed-seed PRNG (SplitMix64): every sampling algorithm (RANSAC) in the plugin runs on
/// `wasm32-unknown-unknown` with no system randomness, so results must be reproducible bit for
/// bit — the seed is fixed.
pub(crate) struct Rng(u64);

impl Rng {
    /// The fixed seed's generator.
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next pseudo-random `u64`.
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A pseudo-random index below `n`.
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// The circle through three points, `None` when they are (nearly) collinear.
fn circle_from_3(a: P2, b: P2, c: P2) -> Option<(P2, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() <= f64::EPSILON {
        return None;
    }
    let a2 = a[0] * a[0] + a[1] * a[1];
    let b2 = b[0] * b[0] + b[1] * b[1];
    let c2 = c[0] * c[0] + c[1] * c[1];
    let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = distance([ux, uy], a);
    (r.is_finite() && r > 0.0).then_some(([ux, uy], r))
}

/// The torus about a known axis, fitted to profile points `(radial, axial)`: about the axis a
/// torus is a circle in the profile plane — roadmap 6.3, a round at a hole's rim or a boss's
/// foot. The band's corners lie on it; a corner an exporter added within a facet lies inside it.
/// So the fit runs on the distinct sample locations (the samples repeat around the axis) as a
/// fixed-seed RANSAC circle (`ransac_circle`, as a rim loop's in 6.2) refined by the algebraic
/// fit on its inliers, and every profile point must then lie on the result within one coarsest
/// facet's sagitta. Returns centre (major radius, height of the centre circle) and radius (the
/// round's); `None` when fewer than three distinct locations lie on one circle or span too
/// narrow an arc.
pub(crate) fn fit_torus(profile: &[P2], tol: f64) -> Option<(P2, f64)> {
    let mut distinct: Vec<P2> = Vec::with_capacity(profile.len());
    for p in profile {
        if distinct.iter().all(|q| distance(*q, *p) > tol) {
            distinct.push(*p);
        }
    }
    if distinct.len() < 3 {
        return None;
    }
    let (_, _, inliers) = ransac_circle(&distinct, tol)?;
    if inliers.len() < 3 {
        return None;
    }
    let on: Vec<P2> = inliers.iter().map(|&i| distinct[i]).collect();
    let (c, f) = fit_circle(&on)?;
    // Angular support: locations clustered in a narrow arc leave the unconstrained fit
    // ill-conditioned (binary-STL f32 rounding then swings the radius), so they must span at
    // least MIN_TORUS_ARC about the centre; otherwise the caller falls back to the per-corner
    // formula, which uses the round's known tangency.
    let mut angles: Vec<f64> = on.iter().map(|p| (p[1] - c[1]).atan2(p[0] - c[0])).collect();
    angles.sort_by(f64::total_cmp);
    let mut max_gap = angles.first().map_or(0.0, |a| a + 2.0 * std::f64::consts::PI - angles[angles.len() - 1]);
    for w in angles.windows(2) {
        max_gap = max_gap.max(w[1] - w[0]);
    }
    if 2.0 * std::f64::consts::PI - max_gap < MIN_TORUS_ARC {
        return None;
    }
    let bound = f * (1.0 - (super::MAX_HOLE_STEP / 2.0).cos()) + tol;
    (f > tol && profile.iter().all(|p| ((p[0] - c[0]).hypot(p[1] - c[1]) - f).abs() <= bound)).then_some((c, f))
}

/// Least arc about the fitted centre the on-circle profile locations must span for the torus fit
/// to be well conditioned (45°): a quarter round's bands spread over up to 90°, a cluster in a
/// narrow arc does not.
const MIN_TORUS_ARC: f64 = std::f64::consts::PI / 4.0;

/// A circle fitted by fixed-seed RANSAC (Schnabel, Wahl, Klein 2007): 3-point minimal samples,
/// inliers within `tol`, the best sample by inlier count and then by residual sum, with the
/// iteration count adapted to the inlier ratio seen so far (`N = ln(1 - p) / ln(1 - w^3)`,
/// confidence `p = 0.99`); refined by the algebraic fit on its inliers. Returns the circle and
/// the inliers' indices, or `None` when no sample has three inliers.
pub(crate) fn ransac_circle(points: &[P2], tol: f64) -> Option<(P2, f64, Vec<usize>)> {
    let n = points.len();
    if n < 3 {
        return None;
    }
    let mut rng = Rng::new(0x5EED_C1EC_1E00);
    let mut best: Option<(usize, f64, P2, f64, Vec<usize>)> = None;
    let mut w = 0.5_f64; // the inlier ratio estimate, adapted as samples come in
    let mut iter = 0_usize;
    loop {
        let n_max = ((1.0 - 0.99_f64).ln() / (1.0 - w * w * w).ln()).ceil().clamp(3.0, 512.0);
        if iter as f64 >= n_max {
            break;
        }
        iter += 1;
        let (i, j, k) = (rng.below(n), rng.below(n), rng.below(n));
        if i == j || j == k || i == k {
            continue;
        }
        let Some((centre, r)) = circle_from_3(points[i], points[j], points[k]) else { continue };
        // One pass counts the inliers and sums their squared residuals in index order, as
        // collecting them first did, so the choice is bit for bit the same; the indices are only
        // collected for a sample that wins. Most points of a large group are far off a sample's
        // circle: the squared-distance band rejects them without the costly `hypot`.
        let band = Band::new(r, tol);
        let (mut count, mut residual) = (0_usize, 0.0_f64);
        for &p in points {
            if band.surely_outside(p, centre) {
                continue;
            }
            let d = distance(p, centre) - r;
            if d.abs() <= tol {
                count += 1;
                residual += d.powi(2);
            }
        }
        if count >= 3 && best.as_ref().is_none_or(|(c, res, _, _, _)| count > *c || (count == *c && residual < *res)) {
            let inliers: Vec<usize> =
                (0..n).filter(|&i| !band.surely_outside(points[i], centre) && (distance(points[i], centre) - r).abs() <= tol).collect();
            best = Some((count, residual, centre, r, inliers));
            w = count as f64 / n as f64;
        }
    }
    let (_, _, centre, r, inliers) = best?;
    let pts: Vec<P2> = inliers.iter().map(|&i| points[i]).collect();
    let (centre, r) = fit_circle(&pts).unwrap_or((centre, r));
    Some((centre, r, inliers))
}

/// The annulus `|distance - r| <= tol` round a circle, as squared radii with a relative margin far
/// above the rounding of `dx² + dy²` against `hypot`: a point outside it is surely no inlier, a
/// point inside needs the exact test.
struct Band {
    lo2: f64,
    hi2: f64,
}

impl Band {
    /// Relative slack on the squared bounds: rounding differs by a few ulps (≈ 1e-16), this is
    /// ten million times more.
    const SLACK: f64 = 1e-9;

    fn new(r: f64, tol: f64) -> Self {
        let lo = r - tol;
        let hi = r + tol;
        let lo2 = if lo > 0.0 { lo * lo * (1.0 - Self::SLACK) } else { 0.0 };
        Self { lo2, hi2: hi * hi * (1.0 + Self::SLACK) }
    }

    /// Whether `p` is certainly farther than `tol` from the circle round `centre`. A non-finite
    /// squared distance never counts as outside, so the exact test decides it.
    fn surely_outside(&self, p: P2, centre: P2) -> bool {
        let (dx, dy) = (p[0] - centre[0], p[1] - centre[1]);
        let d2 = dx * dx + dy * dy;
        d2.is_finite() && (d2 < self.lo2 || d2 > self.hi2)
    }
}

/// The approximate distance from `p` to the ellipse `e`: the algebraic residual over the
/// gradient's length, exact to first order — the same measure the fit minimises.
pub(crate) fn ellipse_distance(e: &EllipseSpec, p: P2) -> f64 {
    let (s, c) = e.angle.sin_cos();
    let (dx, dy) = (p[0] - e.centre[0], p[1] - e.centre[1]);
    let (x, y) = (dx * c + dy * s, -dx * s + dy * c);
    let r = (x / e.a).powi(2) + (y / e.b).powi(2) - 1.0;
    let gx = 2.0 * x * c / (e.a * e.a) - 2.0 * y * s / (e.b * e.b);
    let gy = 2.0 * x * s / (e.a * e.a) + 2.0 * y * c / (e.b * e.b);
    r.abs() / gx.hypot(gy)
}

/// The ellipse fitted to `points` (a loop all the way round one): the centroid and the
/// covariance's eigenvectors as the start (for a loop uniform along the curve the eigenvalues
/// are about the squared semi-axes over two), then Gauss-Newton on the algebraic residual
/// `(x'/a)² + (y'/b)² − 1` in the ellipse's frame, over the five parameters (centre, semi-axes,
/// angle), with a small damping on the normal equations. `Some` when every point lies within
/// `tol` of the result, with `a >= b` and `angle` in (−π/2, π/2].
#[allow(clippy::many_single_char_names)] // the ellipse parameters and the residual math
#[allow(clippy::needless_range_loop)] // the 5 by 5 normal equations, accumulated row by row
pub(crate) fn fit_ellipse(points: &[P2], tol: f64) -> Option<EllipseSpec> {
    let n = points.len();
    if n < 6 {
        return None;
    }
    let mean = [points.iter().map(|p| p[0]).sum::<f64>() / n as f64, points.iter().map(|p| p[1]).sum::<f64>() / n as f64];
    // The covariance's eigenvalues: the squared semi-axes over about two.
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in points {
        let (u, v) = (p[0] - mean[0], p[1] - mean[1]);
        sxx += u * u;
        sxy += u * v;
        syy += v * v;
    }
    let (sxx, sxy, syy) = (sxx / n as f64, sxy / n as f64, syy / n as f64);
    let tr = sxx + syy;
    let disc = (tr * tr / 4.0 - (sxx * syy - sxy * sxy)).max(0.0).sqrt();
    let (l1, l2) = (tr / 2.0 + disc, tr / 2.0 - disc);
    if l2 <= 1e-12 * l1.max(f64::MIN_POSITIVE) {
        return None; // collinear
    }
    let (a, b) = ((2.0 * l1).sqrt(), (2.0 * l2).sqrt());
    // The eigenvector of the larger eigenvalue. Both forms [sxy, l1 - sxx] and [l1 - syy, sxy]
    // solve the eigenproblem, but one is degenerate when sxy is (near) zero — for a vertical
    // ellipse syy > sxx and [l1 - syy, sxy] is zero, for a horizontal one [sxy, l1 - sxx] is —
    // so take the one with the larger magnitude (the two diagonal terms multiply to sxy², so
    // exactly one of them is large when sxy is small).
    let v = if (l1 - sxx).abs() >= (l1 - syy).abs() { [sxy, l1 - sxx] } else { [l1 - syy, sxy] };
    let angle = v[1].atan2(v[0]);
    // Gauss-Newton over [cx, cy, a, b, angle].
    let mut p = [mean[0], mean[1], a, b, angle];
    for _ in 0..50 {
        let (cx, cy, a, b, th) = (p[0], p[1], p[2], p[3], p[4]);
        if !(a > 1e-9 && b > 1e-9) {
            return None;
        }
        let (s, c) = th.sin_cos();
        let mut jtj = [[0.0_f64; 5]; 5];
        let mut jtr = [0.0_f64; 5];
        for q in points {
            let (dx, dy) = (q[0] - cx, q[1] - cy);
            let (x, y) = (dx * c + dy * s, -dx * s + dy * c);
            let r = x * x / (a * a) + y * y / (b * b) - 1.0;
            let row = [
                -2.0 * x * c / (a * a) + 2.0 * y * s / (b * b),
                -2.0 * x * s / (a * a) - 2.0 * y * c / (b * b),
                -2.0 * x * x / (a * a * a),
                -2.0 * y * y / (b * b * b),
                2.0 * x * y * (1.0 / (a * a) - 1.0 / (b * b)),
            ];
            for i in 0..5 {
                jtr[i] += row[i] * r;
                for j in 0..5 {
                    jtj[i][j] += row[i] * row[j];
                }
            }
        }
        // Levenberg damping, scaled to the normal equations' diagonal (the angle's row is
        // degenerate for a near-circle, where the residual carries no angle information).
        for i in 0..5 {
            jtj[i][i] += 1e-9 * jtj[i][i].max(1.0);
        }
        let delta = solve5(&jtj, &jtr)?;
        for i in 0..5 {
            p[i] -= delta[i];
        }
        if delta.iter().map(|d| d.abs()).fold(0.0, f64::max) < 1e-12 {
            break;
        }
    }
    let (a, b, mut angle) = (p[2], p[3], p[4]);
    let (a, b, flip) = if a >= b { (a, b, 0.0) } else { (b, a, std::f64::consts::FRAC_PI_2) };
    angle = (angle + flip).rem_euclid(std::f64::consts::PI);
    if angle > std::f64::consts::FRAC_PI_2 {
        angle -= std::f64::consts::PI;
    }
    let e = EllipseSpec { centre: [p[0], p[1]], a, b, angle };
    points.iter().all(|q| ellipse_distance(&e, *q) <= tol).then_some(e)
}

/// Whether two fitted ellipses are the same wall within `tol`: centres, semi-axes and every
/// sampled point of `a` within `tol` of `b`. The angle is compared through the sampled points,
/// not directly: for a near-circle the fitted angle is ill-conditioned (single-precision rims
/// of the two faces can shift it a lot) while the wall barely moves, so an angle-times-radius
/// bound would reject matching rims.
pub(crate) fn same_ellipse(a: &EllipseSpec, b: &EllipseSpec, tol: f64) -> bool {
    distance(a.centre, b.centre) <= tol
        && (a.a - b.a).abs() <= tol
        && (a.b - b.b).abs() <= tol
        && (0..32).all(|i| {
            let t = 2.0 * std::f64::consts::PI * f64::from(i) / 32.0;
            ellipse_distance(b, a.point(t)) <= tol
        })
}

/// Solves the 5 by 5 system `a x = b` by Gaussian elimination with partial pivoting.
fn solve5(a: &[[f64; 5]; 5], b: &[f64; 5]) -> Option<[f64; 5]> {
    let mut m = *a;
    let mut y = *b;
    for col in 0..5 {
        let piv = (col..5).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[piv][col].abs() <= f64::EPSILON * 1e-3 {
            return None;
        }
        m.swap(col, piv);
        y.swap(col, piv);
        for row in (col + 1)..5 {
            let f = m[row][col] / m[col][col];
            for k in col..5 {
                m[row][k] -= f * m[col][k];
            }
            y[row] -= f * y[col];
        }
    }
    let mut x = [0.0_f64; 5];
    for row in (0..5).rev() {
        let mut s = y[row];
        for k in (row + 1)..5 {
            s -= m[row][k] * x[k];
        }
        x[row] = s / m[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The least-squares circle through `points` (Kåsa's algebraic fit), as centre and radius.
#[allow(clippy::many_single_char_names)] // the textbook symbols
pub(crate) fn fit_circle(points: &[P2]) -> Option<(P2, f64)> {
    let n = points.len() as f64;
    let mean = [points.iter().map(|p| p[0]).sum::<f64>() / n, points.iter().map(|p| p[1]).sum::<f64>() / n];
    // In coordinates around the mean, solve for x² + y² + D x + E y + F = 0.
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
    // Around the mean Σu = Σv = 0, so F = -Σz / n and D, E follow from a 2 by 2 system.
    let det = sxx * syy - sxy * sxy;
    if det.abs() <= f64::EPSILON * (sxx * syy).max(f64::MIN_POSITIVE) {
        return None;
    }
    let d = (-sxz * syy + syz * sxy) / det;
    let e = (-syz * sxx + sxz * sxy) / det;
    let (u, v) = (-d / 2.0, -e / 2.0);
    let r2 = u * u + v * v + sz / n;
    (r2 > 0.0).then(|| ([mean[0] + u, mean[1] + v], r2.sqrt()))
}

/// The least-squares circle through `points`, refined by Huber-IRLS geometric fitting
/// (roadmap 11.11, RM-053): Kåsa's algebraic fit as the start, then a robust geometric
/// refinement that corrects partial-arc bias and clustered outliers. The refined result
/// lowers the Huber cost, but its maximum residual can be larger than the algebraic fit's
/// (the callers gate on the max residual, not the Huber cost), so when the refined fit's
/// max residual exceeds the algebraic one's, the algebraic result is returned instead.
/// Falls back to the plain algebraic result when the refinement diverges.
pub(crate) fn fit_circle_refined(points: &[P2]) -> Option<(P2, f64)> {
    let init = fit_circle(points)?;
    let refined = crate::robust_fit::huber_irls_circle(points, init, 30);
    match refined {
        Some((rc, rr)) => {
            let max_res = |c: P2, r: f64| points.iter().map(|p| (distance(*p, c) - r).abs()).fold(0.0_f64, f64::max);
            let (ic, ir) = init;
            if max_res(rc, rr) <= max_res(ic, ir) { Some((rc, rr)) } else { Some(init) }
        }
        None => Some(init),
    }
}

#[cfg(test)]
mod band_tests {
    use super::{Band, Rng, distance};

    /// The squared-distance prefilter only ever skips points the exact test refuses too, also
    /// right at the edges of the annulus, so the RANSAC consensus is the same as without it.
    #[test]
    fn the_band_never_skips_an_inlier() {
        let mut rng = Rng::new(7);
        for _ in 0..200 {
            let centre = [rng.below(2000) as f64 / 7.0 - 100.0, rng.below(2000) as f64 / 11.0 - 90.0];
            let r = 0.5 + rng.below(1000) as f64 / 13.0;
            let tol = 1e-3 * (1 + rng.below(50)) as f64;
            let band = Band::new(r, tol);
            for k in 0..500 {
                let a = k as f64 * 0.0137;
                // Radii on, just inside and just outside both edges of the annulus.
                let d = r + tol * [0.0, 0.999_999, 1.0, 1.000_001, -0.999_999, -1.0, -1.000_001, 3.0, -3.0][k % 9];
                let p = [centre[0] + d * a.cos(), centre[1] + d * a.sin()];
                if (distance(p, centre) - r).abs() <= tol {
                    assert!(!band.surely_outside(p, centre), "inlier skipped: r {r}, tol {tol}, d {d}");
                }
            }
        }
    }
}
