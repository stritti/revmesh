//! The dihedral-angle profile of a mesh (roadmap 9.1): the share of shared edges whose dihedral
//! angle is neither flat (≈0°/180°) nor a right-angle crease (≈90°). A clean CAD export clusters
//! at those discrete values (triangulated quad faces included); a noisy scan or an organic
//! shape scatters continuously. The profile only feeds the import report's `revmesh.noisy` note
//! and later the dual-path preprocessing decision — it never changes a recognition verdict.
//!
//! Deterministic: edges are keyed on the weld grid, buckets are `BTreeMap`s.

use std::collections::BTreeMap;

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};

/// The dihedral-angle profile of a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NoiseProfile {
    /// The share of shared edges that are flat (dihedral ≈ 0° or 180°).
    pub flat_share: f64,
    /// The share of shared edges that are right-angle creases (dihedral ≈ 90°).
    pub crease_share: f64,
    /// The share of shared edges with any other dihedral angle — the noise/organic mass.
    pub scatter_share: f64,
    /// Whether the scatter share passes the noise threshold.
    pub noisy: bool,
}

/// A mesh counts as noisy when more than this share of its shared edges scatter away from flat
/// and right-angle creases …
const NOISY_SCATTER_SHARE: f64 = 0.02;
/// … and they occupy at least this many distinct angle bins. A clean CAD export clusters at a
/// few discrete values (flat, creases, and a tessellated curve's constant step); a scan
/// scatters continuously over many.
const NOISY_SCATTER_BINS: usize = 4;

/// The dihedral angle counts as flat/crease within this many degrees; bins are this wide.
const ANGLE_BAND_DEG: f64 = 5.0;

/// Profiling allocates a facet record and roughly 1.5 edge-map entries per triangle (about
/// 330 bytes per triangle on 64-bit pointers). Above this many triangles the extra allocations
/// could push a near-limit mesh past the 128 MiB sandbox budget on top of the mesh, its fallback
/// clone and the recognition itself, so the informational note is skipped — the safe fallback is
/// unaffected.
pub(crate) const MAX_PROFILE_TRIANGLES: usize = 100_000;

/// The dihedral angle below which [`smooth_normals`] smooths across a shared edge (RM-012): well
/// above the 5° plane-parallel band, so creases (typically 90°) are never smoothed across and
/// thin features keep their raw normals.
pub(crate) const SMOOTH_CREASE_DEG: f64 = 45.0;

/// Whether the profile of `mesh` fits the memory budget (see [`MAX_PROFILE_TRIANGLES`]).
pub(crate) fn within_profile_budget(mesh: &Mesh) -> bool {
    mesh.triangles.len() <= MAX_PROFILE_TRIANGLES
}

/// One facet's unit normal and its corners' weld-grid keys.
struct Facet {
    normal: Vec3,
    a: [i64; 3],
    b: [i64; 3],
    c: [i64; 3],
}

/// The profile of `mesh`: for every edge shared by exactly two facets, the angle between the
/// facets' unit normals (0° coplanar, 90° right-angle crease, 180° folded flat), bucketed into
/// flat / crease / scatter. Edges with a different facet count (boundary, non-manifold) are
/// ignored — the topology gate reports those separately.
pub(crate) fn dihedral_profile(mesh: &Mesh) -> NoiseProfile {
    let Some(bounds) = mesh.bounds() else { return NoiseProfile { flat_share: 0.0, crease_share: 0.0, scatter_share: 0.0, noisy: false } };
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    let grid = crate::plate::tolerance(scale) / crate::plate::WELD_GRID_TOL;
    let key = |p: Vec3| -> [i64; 3] { [0, 1, 2].map(|i| (p[i] / grid).round() as i64) };
    // edge key (sorted endpoint keys) -> (count, accumulated |cos| is not needed; the angle is
    // measured per pair below via the facets' normals)
    let mut facets: Vec<Facet> = Vec::with_capacity(mesh.triangles.len());
    for t in &mesh.triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = length(n);
        if len == 0.0 {
            continue;
        }
        facets.push(Facet { normal: n.map(|c| c / len), a: key(t[0]), b: key(t[1]), c: key(t[2]) });
    }
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = BTreeMap::new();
    for (i, f) in facets.iter().enumerate() {
        for (p, q) in [(f.a, f.b), (f.b, f.c), (f.c, f.a)] {
            let (lo, hi) = if p <= q { (p, q) } else { (q, p) };
            edges.entry((lo, hi)).or_default().push(i);
        }
    }
    let band = ANGLE_BAND_DEG.to_radians();
    let bin = |angle: f64| usize::try_from((angle.to_degrees() / ANGLE_BAND_DEG).round() as i64).unwrap_or(0);
    let (mut flat, mut crease, mut scatter, mut total) = (0usize, 0usize, 0usize, 0usize);
    let mut other_bins: BTreeMap<usize, usize> = BTreeMap::new();
    for pair in edges.values() {
        if pair.len() != 2 {
            continue;
        }
        total += 1;
        let (n0, n1) = (facets[pair[0]].normal, facets[pair[1]].normal);
        let angle = dot(n0, n1).clamp(-1.0, 1.0).acos();
        if angle < band || angle > std::f64::consts::PI - band {
            flat += 1;
        } else if (angle - std::f64::consts::FRAC_PI_2).abs() < band {
            crease += 1;
        } else {
            scatter += 1;
            *other_bins.entry(bin(angle)).or_default() += 1;
        }
    }
    let share = |n: usize| if total == 0 { 0.0 } else { n as f64 / total as f64 };
    let (flat_share, crease_share, scatter_share) = (share(flat), share(crease), share(scatter));
    // Only bins holding a visible share count: tessellation steps are one bin, noise is many.
    let occupied = other_bins.values().filter(|&&n| share(n) >= 0.005).count();
    NoiseProfile { flat_share, crease_share, scatter_share, noisy: scatter_share > NOISY_SCATTER_SHARE && occupied >= NOISY_SCATTER_BINS }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::{HoleSpec, PlateSpec};
    use crate::synth;

    fn plate() -> Mesh {
        synth::plate(
            &PlateSpec {
                x: 60.0,
                y: 40.0,
                z: 6.0,
                holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
                cutouts: vec![],
                pads: vec![],
                pockets: vec![],
                bosses: vec![],
                side_bosses: vec![],
                slots: vec![],
                outline_fillet_rs: vec![],
                edge_fillet_r: None,
                top_edge_fillet: None,
                bottom_edge_fillet: None,
            },
            32,
            [0.0; 3],
        )
    }

    /// A deterministic pseudo-gaussian jitter (Box-Muller on a fixed-seed LCG — the sandbox has
    /// no system randomness, and tests must be reproducible).
    fn jitter(mesh: &Mesh, amp: f64) -> Mesh {
        use std::collections::HashMap;
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        // Jitter each shared vertex once (keyed on its exact bits), so edges stay shared.
        let mut moved: HashMap<[u64; 3], Vec3> = HashMap::new();
        Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        let k = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
                        *moved.entry(k).or_insert_with(|| {
                            let (u1, u2) = (next().max(1e-12), next());
                            let g = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                            [p[0] + amp * g, p[1] + amp * g, p[2] + amp * g]
                        })
                    })
                })
                .collect(),
        )
    }

    #[test]
    fn a_clean_export_is_no_scatter() {
        let p = dihedral_profile(&plate());
        assert!(!p.noisy, "{p:?}"); // the tessellated bore's constant 11.25° step is one bin, not noise
        assert!(p.flat_share > 0.4, "{p:?}");
    }

    #[test]
    fn a_noisy_scan_scatters() {
        let p = dihedral_profile(&jitter(&plate(), 0.05));
        assert!(p.noisy && p.scatter_share > NOISY_SCATTER_SHARE, "{p:?}");
    }

    #[test]
    fn the_profile_budget_bounds_the_mesh_size() {
        let small = Mesh::new(vec![[[0.0; 3]; 3]]);
        assert!(within_profile_budget(&small));
        let mut big = small.clone();
        big.triangles = vec![[[0.0; 3]; 3]; MAX_PROFILE_TRIANGLES + 1];
        assert!(!within_profile_budget(&big));
        big.triangles = vec![[[0.0; 3]; 3]; MAX_PROFILE_TRIANGLES];
        assert!(within_profile_budget(&big));
    }
}

/// The facet normals of `mesh`, each smoothed by the area-weighted mean over itself and the
/// neighbours across shared edges whose dihedral angle is below `crease_deg` (RM-012, local
/// normal smoothing). Edges at or above the crease angle are not smoothed across, so creases —
/// and with them thin features — keep their raw normals.
#[must_use]
#[cfg_attr(not(test), allow(dead_code))] // wired into recognition in the next RM-012 slice
pub(crate) fn smooth_normals(mesh: &Mesh, crease_deg: f64) -> Vec<Vec3> {
    let Some(bounds) = mesh.bounds() else { return Vec::new() };
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    let grid = crate::plate::tolerance(scale) / crate::plate::WELD_GRID_TOL;
    let key = |p: Vec3| -> [i64; 3] { [0, 1, 2].map(|i| (p[i] / grid).round() as i64) };
    let mut normals: Vec<Vec3> = Vec::with_capacity(mesh.triangles.len());
    let mut areas: Vec<f64> = Vec::with_capacity(mesh.triangles.len());
    let mut keys: Vec<[[i64; 3]; 3]> = Vec::with_capacity(mesh.triangles.len());
    for t in &mesh.triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = length(n);
        if len == 0.0 {
            normals.push([0.0; 3]);
            areas.push(0.0);
            keys.push([[0; 3]; 3]);
            continue;
        }
        normals.push(n.map(|c| c / len));
        areas.push(len / 2.0);
        keys.push([key(t[0]), key(t[1]), key(t[2])]);
    }
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        for (p, q) in [(k[0], k[1]), (k[1], k[2]), (k[2], k[0])] {
            let (lo, hi) = if p <= q { (p, q) } else { (q, p) };
            edges.entry((lo, hi)).or_default().push(i);
        }
    }
    let crease = crease_deg.to_radians();
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); normals.len()];
    for pair in edges.values() {
        if pair.len() != 2 {
            continue;
        }
        let (a, b) = (pair[0], pair[1]);
        let angle = dot(normals[a], normals[b]).clamp(-1.0, 1.0).acos();
        if angle < crease {
            neighbours[a].push(b);
            neighbours[b].push(a);
        }
    }
    normals
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut acc = [n[0] * areas[i], n[1] * areas[i], n[2] * areas[i]];
            for &j in &neighbours[i] {
                acc = [acc[0] + normals[j][0] * areas[j], acc[1] + normals[j][1] * areas[j], acc[2] + normals[j][2] * areas[j]];
            }
            let len = length(acc);
            if len == 0.0 { *n } else { acc.map(|c| c / len) }
        })
        .collect()
}

/// A plane `(n, d)` with `n·p + d = 0` fitted robustly to raw points (RM-012, robust fits on raw
/// data): the normal starts as the covariance's smallest eigenvector about the centroid and is
/// refined by two rounds of Huber reweighting (`huber_delta` in mm) on the point-to-plane
/// residuals, so outliers such as scan spikes barely move the fit. `None` below three points.
#[must_use]
#[cfg_attr(not(test), allow(dead_code))] // wired into recognition in the next RM-012 slice
pub(crate) fn robust_plane_fit(points: &[Vec3], huber_delta: f64) -> Option<(Vec3, f64)> {
    if points.len() < 3 {
        return None;
    }
    // One fit: the covariance about `center` (weighted), its smallest eigenvector as the normal,
    // and the offset through `center`. The first round centres on the component-wise median —
    // robust to outliers, so scan spikes do not tilt the initial normal — later rounds on the
    // weighted mean, which the Huber weights have already pulled onto the inliers.
    let fit = |weights: &[f64], center: Vec3| -> (Vec3, f64) {
        let mut cov = [[0.0; 3]; 3];
        for (p, w) in points.iter().zip(weights) {
            for r in 0..3 {
                for s in 0..3 {
                    cov[r][s] += w * (p[r] - center[r]) * (p[s] - center[s]);
                }
            }
        }
        let (eigvals, eigvecs) = crate::surface::jacobi3(cov);
        let k = (0..3).min_by(|&a, &b| eigvals[a].total_cmp(&eigvals[b])).unwrap_or(0);
<<<<<<< HEAD
        let mut n = eigvecs[k];
=======
        // jacobi3 returns the eigenvectors as COLUMNS (vecs[row][col]): extract column k.
        let mut n = [eigvecs[0][k], eigvecs[1][k], eigvecs[2][k]];
>>>>>>> origin/main
        // Deterministic sign: the largest component positive.
        let big = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap_or(0);
        if n[big] < 0.0 {
            n = n.map(|c| -c);
        }
        (n, -dot(n, center))
    };
    let median = |i: usize| {
        let mut col: Vec<f64> = points.iter().map(|p| p[i]).collect();
        col.sort_by(f64::total_cmp);
        col[col.len() / 2]
    };
<<<<<<< HEAD
    let mut weights = vec![1.0; points.len()];
    let mut center: Vec3 = [0, 1, 2].map(median);
    let (mut n, mut d) = fit(&weights, center);
=======
    // Outlier-resistant seed: bounded deterministic consensus. The plain unweighted covariance
    // fit can be dragged to a near-perpendicular plane by far scan spikes, which the Huber
    // refinement then reinforces — so seed from the best of a bounded set of deterministic
    // point triples, scored by the median absolute residual over a strided sample.
    #[allow(clippy::many_single_char_names)] // the indices a b c, the plane n d, as in the geometry
    let seed = {
        let cap = 24.min(points.len());
        let stride = (points.len() / cap).max(1);
        let idx: Vec<usize> = (0..points.len()).step_by(stride).take(cap).collect();
        let score_stride = (points.len() / 128).max(1);
        let mut best: Option<(Vec3, f64, f64)> = None;
        for &a in &idx {
            for &b in &idx {
                if b <= a {
                    continue;
                }
                for &c in &idx {
                    if c <= b {
                        continue;
                    }
                    let cr = cross(sub(points[b], points[a]), sub(points[c], points[a]));
                    let l = length(cr);
                    if l <= 1e-12 {
                        continue;
                    }
                    let mut nn = cr.map(|x| x / l);
                    let big = (0..3).max_by(|&r, &s| nn[r].abs().total_cmp(&nn[s].abs())).unwrap_or(0);
                    if nn[big] < 0.0 {
                        nn = nn.map(|x| -x);
                    }
                    let dd = -dot(nn, points[a]);
                    let mut res: Vec<f64> = (0..points.len()).step_by(score_stride).map(|i| (dot(nn, points[i]) + dd).abs()).collect();
                    res.sort_by(f64::total_cmp);
                    let med = res[res.len() / 2];
                    if best.as_ref().is_none_or(|&(_, _, bm)| med < bm) {
                        best = Some((nn, dd, med));
                    }
                }
            }
        }
        best
    };
    let mut weights = vec![1.0; points.len()];
    let mut center: Vec3 = [0, 1, 2].map(median);
    let (mut n, mut d) = match seed {
        Some((n, d, _)) => (n, d),
        None => fit(&weights, center),
    };
>>>>>>> origin/main
    for _ in 0..4 {
        for (p, w) in points.iter().zip(weights.iter_mut()) {
            let r = dot(n, *p) + d;
            *w = if r.abs() <= huber_delta { 1.0 } else { huber_delta / r.abs() };
        }
        let wsum: f64 = weights.iter().sum();
        center = [0, 1, 2].map(|i| points.iter().zip(&weights).map(|(p, w)| p[i] * w).sum::<f64>() / wsum);
        let (nn, nd) = fit(&weights, center);
        n = nn;
        d = nd;
    }
    Some((n, d))
}

#[cfg(test)]
mod rm012_tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::recognize::tests::block;

    fn jitter(mesh: &Mesh, amp: f64) -> Mesh {
        use std::collections::HashMap;
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut moved: HashMap<[u64; 3], Vec3> = HashMap::new();
        Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        let k = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
                        *moved.entry(k).or_insert_with(|| {
                            let (u1, u2) = (next().max(1e-12), next());
                            let g = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                            [p[0] + amp * g, p[1] + amp * g, p[2] + amp * g]
                        })
                    })
                })
                .collect(),
        )
    }

<<<<<<< HEAD
    fn mean_angle_to_up(mesh: &Mesh, normals: &[Vec3]) -> f64 {
=======
    fn mean_angle_to_up(_mesh: &Mesh, normals: &[Vec3]) -> f64 {
>>>>>>> origin/main
        normals.iter().map(|n| dot(*n, [0.0, 0.0, 1.0]).clamp(-1.0, 1.0).acos()).sum::<f64>() / normals.len().max(1) as f64
    }

    #[test]
    fn smoothing_dampens_noise_on_flat_faces() {
        let b = block(60.0, 40.0, 6.0, [0.0; 3]);
        let noisy = jitter(&b, 0.02);
        let raw: Vec<Vec3> = noisy
            .triangles
            .iter()
            .map(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let len = length(n);
                if len == 0.0 { [0.0; 3] } else { n.map(|c| c / len) }
            })
            .collect();
        let smoothed = smooth_normals(&noisy, 30.0);
        // Among the facets that are top/bottom in the clean box (|n·z| > 0.9 raw), smoothing
        // must bring them nearer to ±Z.
        let up = |n: Vec3| dot(n, [0.0, 0.0, 1.0]).abs();
        let flat: Vec<usize> = (0..raw.len()).filter(|&i| up(raw[i]) > 0.9).collect();
        assert!(flat.len() >= 2, "the box has top/bottom facets");
        let raw_dev: f64 = flat.iter().map(|&i| 1.0 - up(raw[i])).sum::<f64>() / flat.len() as f64;
        let smooth_dev: f64 = flat.iter().map(|&i| 1.0 - up(smoothed[i])).sum::<f64>() / flat.len() as f64;
        assert!(smooth_dev < raw_dev, "smoothing must reduce the deviation from ±Z: raw {raw_dev:.5} smoothed {smooth_dev:.5}");
        let _ = mean_angle_to_up(&noisy, &raw);
    }

    #[test]
    fn smoothing_keeps_crease_normals_raw() {
        // A box's side faces meet the top at 90°: above the crease angle, so their smoothed
        // normals equal the raw ones exactly — thin features are not rounded away.
        let b = block(60.0, 40.0, 6.0, [0.0; 3]);
        let smoothed = smooth_normals(&b, 30.0);
        for (t, s) in b.triangles.iter().zip(&smoothed) {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = length(n);
            if len == 0.0 {
                continue;
            }
            let raw = n.map(|c| c / len);
            assert_eq!(*s, raw, "a 90° crease facet keeps its raw normal");
        }
    }

    #[test]
<<<<<<< HEAD
=======
    #[allow(clippy::many_single_char_names)]
>>>>>>> origin/main
    fn robust_plane_fit_ignores_outliers() {
        let mut pts: Vec<Vec3> = Vec::new();
        for x in 0..7 {
            for y in 0..7 {
<<<<<<< HEAD
                pts.push([x as f64 * 10.0, y as f64 * 10.0, 5.0]);
=======
                pts.push([f64::from(x) * 10.0, f64::from(y) * 10.0, 5.0]);
>>>>>>> origin/main
            }
        }
        // Scan spikes far off the plane.
        for i in 0..5 {
<<<<<<< HEAD
            pts.push([i as f64 * 13.0, 17.0, 50.0]);
=======
            pts.push([f64::from(i) * 13.0, 17.0, 50.0]);
>>>>>>> origin/main
        }
        let (n, d) = robust_plane_fit(&pts, 0.5).expect("enough points");
        assert!((dot(n, [0.0, 0.0, 1.0]).abs() - 1.0).abs() < 1e-3, "normal is ±Z: {n:?}");
        // The fit passes through the inliers (z=5), not through the spikes (z=50): a plain
        // least-squares fit of the same points is tilted by the spikes, the robust one is not.
        let plain = {
            let w = vec![1.0; pts.len()];
            let ws: f64 = w.iter().sum();
            let c: Vec3 = [0, 1, 2].map(|i| pts.iter().zip(&w).map(|(p, w)| p[i] * w).sum::<f64>() / ws);
            let mut cov = [[0.0; 3]; 3];
            for (p, w) in pts.iter().zip(&w) {
                for r in 0..3 {
                    for s in 0..3 {
                        cov[r][s] += w * (p[r] - c[r]) * (p[s] - c[s]);
                    }
                }
            }
            let (vals, vecs) = crate::surface::jacobi3(cov);
            let k = (0..3).min_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap_or(0);
            (vecs[k], -dot(vecs[k], c))
        };
        let res = |(n, d): (Vec3, f64)| pts[..49].iter().map(|p| (dot(n, *p) + d).abs()).fold(0.0, f64::max);
        assert!(res((n, d)) < 0.5, "robust fit hugs the inliers: max residual {}", res((n, d)));
        assert!(
            res((n, d)) < res(plain) / 5.0,
            "robust {res} must beat plain {res_plain} by a factor of 5",
            res = res((n, d)),
            res_plain = res(plain)
        );
        // Deterministic: same input, same fit.
        assert_eq!(robust_plane_fit(&pts, 0.5), Some((n, d)));
        assert_eq!(robust_plane_fit(&pts[..2], 0.5), None);
    }
<<<<<<< HEAD
=======

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn robust_plane_fit_survives_stronger_spikes() {
        // Same 49-point grid as robust_plane_fit_ignores_outliers, but the five spikes sit at
        // z = 100: the initial plane must be seeded by consensus, not by the spike-tilted
        // covariance, so the fit still hugs the inliers.
        let mut pts: Vec<Vec3> = Vec::new();
        for x in 0..7 {
            for y in 0..7 {
                pts.push([f64::from(x) * 10.0, f64::from(y) * 10.0, 5.0]);
            }
        }
        for i in 0..5 {
            pts.push([f64::from(i) * 13.0, 17.0, 100.0]);
        }
        let (n, d) = robust_plane_fit(&pts, 0.5).expect("enough points");
        assert!((dot(n, [0.0, 0.0, 1.0]).abs() - 1.0).abs() < 1e-3, "normal is ±Z: {n:?}");
        let max_res = pts[..49].iter().map(|p| (dot(n, *p) + d).abs()).fold(0.0, f64::max);
        assert!(max_res < 0.5, "max inlier residual {max_res}");
    }

    #[test]
    fn robust_plane_fit_recovers_a_tilted_plane() {
        // A 7x7 grid on z = 2x + 3y + 5: the normal must come from the eigenvector COLUMN, so
        // the fit is (2, 3, -1)/sqrt(14) with small residuals, not a wrong row-based vector.
        let pts: Vec<Vec3> =
            (0..7).flat_map(|x| (0..7).map(move |y| [f64::from(x), f64::from(y), 2.0 * f64::from(x) + 3.0 * f64::from(y) + 5.0])).collect();
        let (n, d) = robust_plane_fit(&pts, 0.5).expect("enough points");
        let expect = [-2.0, -3.0, 1.0].map(|c| c / 14.0_f64.sqrt());
        let align = dot(n, expect).abs();
        assert!((align - 1.0).abs() < 1e-3, "normal {n:?} vs expected {expect:?}");
        let max_res = pts.iter().map(|p| (dot(n, *p) + d).abs()).fold(0.0, f64::max);
        assert!(max_res < 0.5, "max residual {max_res}");
    }
>>>>>>> origin/main
}
