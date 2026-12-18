//! Concave spherical patches set aside before the bands, bores and silhouettes (roadmap 11.3,
//! RM-033): a ball cut into the part — a dimple in a face, in a pocket's floor, across an edge —
//! leaves facets that the top/step band clustering, the bore search or the faces gate would
//! otherwise take, so its spherical cut never reached the cuts stage. Each patch found here is
//! taken out of the facet list and carried as a [`CurvedCut`] with its exact removed volume.
//!
//! A patch is accepted only when it is a sphere throughout (the kinematic fit, then every facet's
//! corners, side middles and centre within the tolerance plus the facet's sagitta of the fitted
//! sphere), concave (every facet faces the centre: a removal, not a dome) and its rim lies on at
//! most one plane per world axis (the faces the ball was cut into), so the removed volume follows
//! exactly from the patch alone. Anything else stays with the readers as before.

use std::collections::HashMap;

use crate::kinematic::KinematicSurface;
use crate::mesh::{Vec3, cross, dot, length, sub};
use crate::recognize::CurvedCut;

use super::PARALLEL;

type Facet = ([Vec3; 3], Vec3);

/// The fewest facets a patch must have: a coarser cap is no sphere to fit.
const MIN_FACETS: usize = 8;

/// The least the facets' normals must turn across a patch (1 − cos, about 8°).
const MIN_SPREAD: f64 = 0.01;

/// The balls set aside: their curved cuts and the facets they were read from (the silhouettes
/// still see those facets, so a ball's mouth is no opening through the part).
#[derive(Debug, Default)]
pub(super) struct Spheres {
    /// One curved cut per ball.
    pub(super) cuts: Vec<CurvedCut>,
    /// The balls' facets, taken out of the facet list.
    pub(super) facets: Vec<Facet>,
}

/// The concave spherical patches of `facets` (corners relative to the box's lowest corner), taken
/// out of `facets` in place, each as a curved cut.
pub(super) fn take_spheres(facets: &mut Vec<Facet>, size: Vec3, tol: f64) -> Spheres {
    if !crate::ablation::on(crate::ablation::Mechanism::CurvedCuts) {
        return Spheres::default();
    }
    let key = |p: Vec3| p.map(|c| (c / (tol * 0.01)).round() as i64);
    // Facets by corner, for the components and the growth.
    let mut by_corner: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        for p in t {
            by_corner.entry(key(*p)).or_default().push(i);
        }
    }
    let along_axis = |n: Vec3| n.iter().any(|c| c.abs() >= 1.0 - PARALLEL);
    let mut seen = vec![false; facets.len()];
    let mut taken = vec![false; facets.len()];
    let mut found = Vec::new();
    for start in 0..facets.len() {
        if seen[start] || along_axis(facets[start].1) {
            continue;
        }
        // One component of facets facing along no axis, joined at shared corners.
        let mut component = vec![start];
        seen[start] = true;
        let mut k = 0;
        while k < component.len() {
            let i = component[k];
            k += 1;
            for p in facets[i].0 {
                for &j in &by_corner[&key(p)] {
                    if !seen[j] && !along_axis(facets[j].1) {
                        seen[j] = true;
                        component.push(j);
                    }
                }
            }
        }
        if component.len() < MIN_FACETS {
            continue;
        }
        let piece: Vec<Facet> = component.iter().map(|&i| facets[i]).collect();
        // A sphere bends both ways: the facets' normals must spread by more than a few degrees
        // (a slanted flat face's corners may still lie on some sphere). The sphere itself is
        // fitted to the corners, which pins it far closer than the normals would, and every facet
        // is checked against it below.
        let spread = piece.iter().map(|(_, n)| 1.0 - dot(*n, piece[0].1)).fold(0.0, f64::max);
        if spread < MIN_SPREAD {
            continue;
        }
        let Some((centre, radius)) = fit_sphere(&piece) else { continue };
        let residual = piece.iter().flat_map(|(t, _)| t.iter()).map(|p| (length(sub(*p, centre)) - radius).abs()).fold(0.0, f64::max);
        if !(radius > tol && radius < size.iter().copied().fold(0.0, f64::max)) {
            continue;
        }
        let on_sphere = |t: &[Vec3; 3]| on_sphere(t, centre, radius, tol);
        let concave = |(t, n): &Facet| {
            let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            dot(*n, sub(centre, c)) > 0.0
        };
        if !piece.iter().all(|f| on_sphere(&f.0) && concave(f)) {
            continue;
        }
        // Grow over the facets facing along an axis that lie on the sphere too (a cap's pole).
        let mut patch = component;
        let mut k = 0;
        let mut in_patch = vec![false; facets.len()];
        for &i in &patch {
            in_patch[i] = true;
        }
        while k < patch.len() {
            let i = patch[k];
            k += 1;
            for p in facets[i].0 {
                for &j in &by_corner[&key(p)] {
                    if !in_patch[j]
                        && !taken[j]
                        && on_sphere(&facets[j].0)
                        && concave(&facets[j])
                        && at_pole(&facets[j].0, facets[j].1, centre, radius, tol)
                    {
                        in_patch[j] = true;
                        patch.push(j);
                    }
                }
            }
        }
        let Some(volume) = removed_volume(facets, &patch, &by_corner, &in_patch, key, tol) else { continue };
        if volume <= 0.0 {
            continue;
        }
        for &i in &patch {
            taken[i] = true;
            seen[i] = true;
        }
        found.push(CurvedCut { surface: KinematicSurface::Spherical { centre, radius, residual }, volume });
    }
    let mut patches = Vec::new();
    if !found.is_empty() {
        patches = facets.iter().zip(&taken).filter(|(_, t)| **t).map(|(f, _)| *f).collect();
        let mut i = 0;
        facets.retain(|_| {
            i += 1;
            !taken[i - 1]
        });
    }
    Spheres { cuts: found, facets: patches }
}

/// Whether the facet is a chord facet of the sphere: its corners on it within the tolerance and
/// its centre inside by no more than a chord triangle's depth (h²/(2r) for its longest side h).
fn on_sphere(t: &[Vec3; 3], centre: Vec3, radius: f64, tol: f64) -> bool {
    let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
    let h = [0, 1, 2].map(|k| length(sub(t[k], t[(k + 1) % 3]))).into_iter().fold(0.0, f64::max);
    let depth = radius - length(sub(c, centre));
    t.iter().all(|p| (length(sub(*p, centre)) - radius).abs() <= tol) && depth >= -tol && depth <= h * h / (2.0 * radius) + tol
}

/// Whether a facet facing along axis `a` is the sphere's pole facet: its level within a chord
/// facet's depth of the pole on the side it faces (a flat face's facet whose corners all lie on
/// the rim is not).
fn at_pole(t: &[Vec3; 3], n: Vec3, centre: Vec3, radius: f64, tol: f64) -> bool {
    let Some(a) = (0..3).find(|&a| n[a].abs() >= 1.0 - PARALLEL) else { return true };
    let h = [0, 1, 2].map(|k| length(sub(t[k], t[(k + 1) % 3]))).into_iter().fold(0.0, f64::max);
    // The solid's normal faces the centre: the pole lies the other way.
    let pole = centre[a] - n[a].signum() * radius;
    (t[0][a] - pole).abs() <= h * h / (2.0 * radius) + tol
}

/// The volume the ball removes, from the patch alone: the removed region is bounded by the patch
/// and by the faces the ball was cut into, which the rim lies on. With the origin `o` on every one
/// of those planes (at most one per world axis), their parts of the divergence integral vanish, so
/// the volume is the patch's own cone volumes from `o`, sign flipped (the patch faces into the
/// removed region). `None` when the rim lies on anything but such planes.
fn removed_volume(
    facets: &[Facet],
    patch: &[usize],
    by_corner: &HashMap<[i64; 3], Vec<usize>>,
    in_patch: &[bool],
    key: impl Fn(Vec3) -> [i64; 3],
    tol: f64,
) -> Option<f64> {
    // The rim: corners of patch sides that only one patch facet uses.
    let mut sides: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    for &i in patch {
        let t = facets[i].0;
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            *sides.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
        }
    }
    let mut rim: Vec<Vec3> = Vec::new();
    for &i in patch {
        let t = facets[i].0;
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            if sides[&if a < b { (a, b) } else { (b, a) }] == 1 {
                rim.push(t[k]);
            }
        }
    }
    if rim.is_empty() {
        return None;
    }
    // The planes the rim lies on: those of the non-patch facets facing along an axis at each rim
    // corner. Every rim corner must lie on one, and each axis may have one plane only.
    let mut plane: [Option<f64>; 3] = [None; 3];
    for p in &rim {
        let mut on_any = false;
        for &j in &by_corner[&key(*p)] {
            if in_patch[j] {
                continue;
            }
            let n = facets[j].1;
            let Some(axis) = (0..3).find(|&a| n[a].abs() >= 1.0 - PARALLEL) else { continue };
            let level = facets[j].0[0][axis];
            if (p[axis] - level).abs() > tol {
                continue;
            }
            match plane[axis] {
                Some(l) if (l - level).abs() > tol => return None,
                _ => plane[axis] = Some(level),
            }
            on_any = true;
        }
        if !on_any {
            return None;
        }
    }
    let mut o = facets[patch[0]].0[0];
    for (axis, level) in plane.iter().enumerate() {
        if let Some(l) = level {
            o[axis] = *l;
        }
    }
    let solid: f64 = patch
        .iter()
        .map(|&i| {
            let t = facets[i].0;
            let (a, b, c) = (sub(t[0], o), sub(t[1], o), sub(t[2], o));
            // Wound as the facet's normal says (an exporter's winding may disagree with it).
            let v = dot(a, cross(b, c)) / 6.0;
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            if dot(n, facets[i].1) >= 0.0 { v } else { -v }
        })
        .sum();
    Some(-solid)
}

/// The least-squares sphere through the facets' corners (the algebraic fit
/// |p|² + d·p + e = 0, solved by its 4×4 normal equations), as centre and radius.
fn fit_sphere(facets: &[Facet]) -> Option<(Vec3, f64)> {
    let n = facets.len() as f64 * 3.0;
    // Centred on the corners' mean, so the normal equations stay well conditioned.
    let mut mean = [0.0; 3];
    for (t, _) in facets {
        for p in t {
            for k in 0..3 {
                mean[k] += p[k] / n;
            }
        }
    }
    let mut a = [[0.0f64; 5]; 4];
    for (t, _) in facets {
        for p in t {
            let q = sub(*p, mean);
            let row = [q[0], q[1], q[2], 1.0];
            let rhs = -(q[0] * q[0] + q[1] * q[1] + q[2] * q[2]);
            for i in 0..4 {
                for j in 0..4 {
                    a[i][j] += row[i] * row[j];
                }
                a[i][4] += row[i] * rhs;
            }
        }
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..4 {
        let pivot = (c..4).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs()))?;
        a.swap(c, pivot);
        if a[c][c].abs() < 1e-12 {
            return None;
        }
        for r in 0..4 {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..5 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    let x: [f64; 4] = [0, 1, 2, 3].map(|i| a[i][4] / a[i][i]);
    let centre = [mean[0] - x[0] / 2.0, mean[1] - x[1] / 2.0, mean[2] - x[2] / 2.0];
    let r2 = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]) / 4.0 - x[3];
    (r2 > 0.0).then(|| (centre, r2.sqrt()))
}
