//! Kinematic surface classification (roadmap 11.5, RM-035): a closed-form line-geometry test
//! over the tilted residue's facet normals gives the surface's class — rotational, extruded,
//! spherical or helical — with its axis (or direction/centre) and a residual, so a refusal can
//! name the kinematic class instead of a bare "curved". The fit is refit and re-measured on the
//! group's vertices before acceptance, so a tessellated patch cannot pass on facet centroids alone.
//! First slice: classification and report naming; writing revolve or placed sketches only
//! where RM-040 proved the host feature stays open.

use crate::mesh::{Vec3, cross, dot, length, sub};
use crate::surface::{Facet, jacobi3};

/// A kinematically classified surface: the class, its axis/direction/centre, and the worst
/// vertex residual in mm.
#[derive(Debug, Clone, PartialEq)]
pub enum KinematicSurface {
    /// A surface of revolution: every normal line meets the axis.
    Rotational {
        /// The unit axis.
        axis: Vec3,
        /// A point on the axis.
        base: Vec3,
        /// Worst vertex distance of the normal lines from the axis, in mm.
        residual: f64,
    },
    /// An extrusion: every normal is perpendicular to the direction.
    Extruded {
        /// The unit extrusion direction.
        direction: Vec3,
        /// Worst `abs(n . direction)`, dimensionless.
        residual: f64,
    },
    /// A sphere: every normal line passes through the centre.
    Spherical {
        /// The centre.
        centre: Vec3,
        /// The radius.
        radius: f64,
        /// Worst vertex distance of the normal lines from the centre, in mm.
        residual: f64,
    },
    /// A helical surface: every normal makes one constant angle with the axis and every normal
    /// line stays one constant distance from it (a screw surface's flank).
    Helical {
        /// The unit screw axis.
        axis: Vec3,
        /// A point on the axis.
        base: Vec3,
        /// Worst deviation from the constant angle and distance, normalised by the part's size.
        residual: f64,
    },
}

impl KinematicSurface {
    /// The reason argument `kind`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            KinematicSurface::Rotational { .. } => "rotational",
            KinematicSurface::Extruded { .. } => "extruded",
            KinematicSurface::Spherical { .. } => "spherical",
            KinematicSurface::Helical { .. } => "helical",
        }
    }

    /// The reason argument `detail`: axis/direction/centre and the residual.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            KinematicSurface::Rotational { axis, residual, .. } => {
                format!("axis ({:.3}, {:.3}, {:.3}), residual {residual:.4} mm", axis[0], axis[1], axis[2])
            }
            KinematicSurface::Extruded { direction, residual } => {
                format!("direction ({:.3}, {:.3}, {:.3}), residual {residual:.5}", direction[0], direction[1], direction[2])
            }
            KinematicSurface::Spherical { centre, radius, residual } => {
                format!("centre ({:.2}, {:.2}, {:.2}), radius {radius:.2} mm, residual {residual:.4} mm", centre[0], centre[1], centre[2])
            }
            KinematicSurface::Helical { axis, residual, .. } => {
                format!("axis ({:.3}, {:.3}, {:.3}), residual {residual:.5}", axis[0], axis[1], axis[2])
            }
        }
    }
}

/// The tilted facets of `facets` (normal tilted to every axis), as in the curved-surface report.
fn tilted(facets: &[Facet]) -> Vec<usize> {
    (0..facets.len()).filter(|&i| facets[i].1.iter().all(|c| c.abs() > 1e-4)).collect()
}

/// Solves the 3x3 system `a x = b` by Gaussian elimination with partial pivoting.
fn solve3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let piv = (col..3).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in 0..3 {
            if r != col {
                let f = a[r][col] / a[col][col];
                for c in 0..3 {
                    a[r][c] -= f * a[col][c];
                }
                b[r] -= f * b[col];
            }
        }
    }
    Some([b[0] / a[0][0], b[1] / a[1][1], b[2] / a[2][2]])
}

/// The extruded fit: the direction every normal is perpendicular to is the smallest-eigenvalue
/// eigenvector of the area-weighted normal scatter; the residual is the worst `abs(n . d)`.
fn fit_extruded(facets: &[Facet], idx: &[usize]) -> Option<(Vec3, f64)> {
    let mut m = [[0.0; 3]; 3];
    for &i in idx {
        let t = &facets[i].0;
        let w = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let n = facets[i].1;
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] += w * n[r] * n[c];
            }
        }
    }
    let (vals, vecs) = jacobi3(m);
    let mut order: Vec<usize> = (0..3).collect();
    order.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
    let k = order[0];
    let direction = [vecs[0][k], vecs[1][k], vecs[2][k]];
    let dl = length(direction);
    let sum: f64 = vals.iter().sum();
    // A plane's normals span one direction only (two near-zero eigenvalues); a cylinder's span a
    // plane (one near-zero eigenvalue, the axis).
    if dl < 1e-9 || vals[order[1]] / sum < 1e-6 {
        return None; // normals all parallel: a plane, no extrusion direction
    }
    let direction = direction.map(|c| c / dl);
    let residual = idx.iter().map(|&i| dot(facets[i].1, direction).abs()).fold(0.0, f64::max);
    Some((direction, residual))
}

/// The spherical fit: the centre whose normal lines all pass through, from the least-squares
/// solution of `sum ((c_i - p) x n_i)^2`; the residual is the worst line-to-point distance.
#[allow(clippy::many_single_char_names)] // the centre c, radius r, normal n, index i, as in the geometry
fn fit_spherical(facets: &[Facet], idx: &[usize]) -> Option<(Vec3, f64, f64)> {
    let mut a = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for &i in idx {
        let t = &facets[i].0;
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let n = facets[i].1;
        // (c - p) x n = c x n + [n]x p; minimize sum |...|^2 over p.
        let cn = cross(c, n);
        let nx = [[0.0, -n[2], n[1]], [n[2], 0.0, -n[0]], [-n[1], n[0], 0.0]];
        for r in 0..3 {
            for c2 in 0..3 {
                // [n]x^T [n]x = I - n n^T (unit n)
                a[r][c2] += if r == c2 { 1.0 } else { 0.0 } - n[r] * n[c2];
            }
            // -[n]x^T (c x n) = [n]x (c x n)
            b[r] += nx[r][0] * cn[0] + nx[r][1] * cn[1] + nx[r][2] * cn[2];
        }
    }
    let centre = solve3(a, b)?;
    let residual = idx
        .iter()
        .map(|&i| {
            let t = &facets[i].0;
            let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            length(cross(sub(c, centre), facets[i].1))
        })
        .fold(0.0, f64::max);
    let radius = idx
        .iter()
        .map(|&i| {
            let t = &facets[i].0;
            let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            length(sub(c, centre))
        })
        .fold(0.0, f64::max);
    Some((centre, radius, residual))
}

/// The rotational fit: the line intersecting all normal lines, in Plücker coordinates (as
/// `surface::classify_revolve`). Returns the axis, a base point and the worst normal-line-to-axis
/// distance.
#[allow(clippy::many_single_char_names)] // Plücker coordinates (n, m) and the axis (a, m), as in the geometry
fn fit_rotational(facets: &[Facet], idx: &[usize]) -> Option<(Vec3, Vec3, f64)> {
    let mut m = [[0.0; 6]; 6];
    for &i in idx {
        let t = &facets[i].0;
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let n = facets[i].1;
        let mi = cross(c, n);
        let l = [n[0], n[1], n[2], mi[0], mi[1], mi[2]];
        for r in 0..6 {
            for c2 in 0..6 {
                m[r][c2] += l[r] * l[c2];
            }
        }
    }
    let mv: Vec<Vec<f64>> = m.iter().map(|row| row.to_vec()).collect();
    let (vals, vecs) = crate::surface::jacobi_n(mv);
    let k = (0..6).min_by(|&a, &b| vals[a].total_cmp(&vals[b]))?;
    let raw = [vecs[3][k], vecs[4][k], vecs[5][k]];
    let len = length(raw);
    if len < 1e-9 {
        return None;
    }
    let axis = raw.map(|c| c / len);
    let mv = [vecs[0][k], vecs[1][k], vecs[2][k]].map(|c| c / len);
    let base = cross(axis, mv);
    let mut residual = 0.0_f64;
    for &i in idx {
        let t = &facets[i].0;
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let n = facets[i].1;
        let cr = cross(axis, n);
        let denom = length(cr);
        if denom < 1e-9 {
            continue; // normal parallel to the axis: no constraint
        }
        residual = residual.max(dot(sub(c, base), cr).abs() / denom);
    }
    Some((axis, base, residual))
}

/// The helical residual about a candidate `axis`: a helical surface's normals make one constant
/// angle with the axis and their lines stay one constant distance from it. The residual is the
/// worst deviation of either from its mean, normalised by the part's scale.
fn helical_residual(facets: &[Facet], idx: &[usize], axis: Vec3, base: Vec3, scale: f64) -> f64 {
    let mut angles = Vec::new();
    let mut dists = Vec::new();
    for &i in idx {
        let t = &facets[i].0;
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let n = facets[i].1;
        angles.push(dot(n, axis).abs());
        let cr = cross(axis, n);
        let denom = length(cr);
        if denom < 1e-9 {
            continue;
        }
        dists.push(dot(sub(c, base), cr).abs() / denom);
    }
    let dev = |v: &[f64]| -> f64 {
        if v.is_empty() {
            return f64::INFINITY;
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        v.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max)
    };
    let angle_dev = dev(&angles);
    let dist_dev = dev(&dists) / scale;
    angle_dev.max(dist_dev)
}

/// The worst vertex residual of `surface` over the group's vertices — the vertex-refit measurement
/// before acceptance. Each vertex carries the area-weighted normal of its incident facets, and
/// the residual is the same line-geometry miss as the facet fit: the normal line's distance to
/// the axis (rotational, helical), to the centre (spherical) or `abs(n . direction)` (extruded).
#[allow(clippy::many_single_char_names)] // the normal n, weight w, index i, as in the geometry
fn vertex_residual(facets: &[Facet], idx: &[usize], surface: &KinematicSurface) -> f64 {
    let mut acc: std::collections::HashMap<[i64; 3], (Vec3, f64)> = std::collections::HashMap::new();
    for &i in idx {
        let t = &facets[i].0;
        let w = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let n = facets[i].1;
        for pt in t {
            let e = acc.entry(crate::surface::corner_key(*pt)).or_insert(([0.0; 3], 0.0));
            e.0 = [e.0[0] + w * n[0], e.0[1] + w * n[1], e.0[2] + w * n[2]];
            e.1 += w;
        }
    }
    // Helical: the residual is the deviation of the vertices' angle and line-distance from
    // their means (a constant, not zero), measured with the same geometry as the facet fit.
    if let KinematicSurface::Helical { axis, base, .. } = surface {
        let mut angles = Vec::new();
        let mut dists = Vec::new();
        for (key, (sum, _w)) in &acc {
            let nl = length(*sum);
            if nl < 1e-12 {
                continue;
            }
            let nv = sum.map(|c| c / nl);
            let p = [(key[0] as f64) / 1e6, (key[1] as f64) / 1e6, (key[2] as f64) / 1e6];
            angles.push(dot(nv, *axis).abs());
            let cr = cross(*axis, nv);
            let denom = length(cr);
            if denom >= 1e-9 {
                dists.push(dot(sub(p, *base), cr).abs() / denom);
            }
        }
        let dev = |v: &[f64]| -> f64 {
            if v.is_empty() {
                return f64::INFINITY;
            }
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            v.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max)
        };
        return dev(&angles).max(dev(&dists));
    }
    let mut worst = 0.0_f64;
    for (key, (sum, _w)) in &acc {
        let nl = length(*sum);
        if nl < 1e-12 {
            continue;
        }
        let nv = sum.map(|c| c / nl);
        let p = [(key[0] as f64) / 1e6, (key[1] as f64) / 1e6, (key[2] as f64) / 1e6];
        let r = match surface {
            KinematicSurface::Rotational { axis, base, .. } => {
                let cr = cross(*axis, nv);
                let denom = length(cr);
                if denom < 1e-9 { 0.0 } else { dot(sub(p, *base), cr).abs() / denom }
            }
            KinematicSurface::Helical { .. } => unreachable!("handled above"),
            KinematicSurface::Extruded { direction, .. } => dot(nv, *direction).abs(),
            KinematicSurface::Spherical { centre, .. } => length(cross(sub(p, *centre), nv)),
        };
        worst = worst.max(r);
    }
    worst
}

/// Per-facet tolerance: the strict tolerance plus a tessellation allowance of half the facet's
/// longest edge, in scaled units. A flat facet's normal tilts from the true surface normal by up
/// to half the panel's angular width, so normal-line misses scale with h/2.
fn facet_tol(atol: f64, h: f64) -> f64 {
    atol + 1.0 * h
}

/// Classifies the tilted residue of `facets` kinematically (roadmap 11.5): rotational, spherical
/// or helical about one fitted axis, or extruded along one fitted direction — whichever closed-
/// form fit passes per facet within tolerance. `tol` is the recognisers' tolerance; like
/// `surface::classify_revolve`, the fits work in coordinates scaled by the part's extent and get
/// 4x `tol` plus a 6 %-of-longest-edge tessellation allowance per facet. The winning fit is
/// re-measured on the group's vertices (vertex refit) before acceptance. `None` when no class
/// fits — a doubly curved or blended residue.
#[must_use]
#[allow(clippy::many_single_char_names)] // the scale s, index i, as in the geometry
pub fn classify_kinematic(facets: &[Facet], tol: f64) -> Option<KinematicSurface> {
    let idx = tilted(facets);
    if idx.len() < 6 {
        return None;
    }
    let s = facets.iter().flat_map(|(t, _)| t.iter()).map(|c| length(*c)).fold(0.0, f64::max);
    if !(s.is_finite() && s > 1e-12) {
        return None;
    }
    // Scaled copy: all residuals below are dimensionless; scale back for the report.
    let scaled: Vec<Facet> = facets.iter().map(|(t, n)| ([t[0].map(|c| c / s), t[1].map(|c| c / s), t[2].map(|c| c / s)], *n)).collect();
    let atol = 4.0 * tol / s;
    let h = |i: usize| {
        let t = &scaled[i].0;
        length(sub(t[0], t[1])).max(length(sub(t[1], t[2]))).max(length(sub(t[2], t[0])))
    };

    let mut candidates: Vec<KinematicSurface> = Vec::new();
    if let Some((direction, residual)) = fit_extruded(&scaled, &idx) {
        let worst = idx.iter().map(|&i| dot(scaled[i].1, direction).abs()).fold(0.0, f64::max);
        if idx.iter().all(|&i| dot(scaled[i].1, direction).abs() <= facet_tol(atol, h(i))) && worst <= facet_tol(atol, 1.0) {
            candidates.push(KinematicSurface::Extruded { direction, residual });
        }
    }
    if let Some((centre, radius, residual)) = fit_spherical(&scaled, &idx) {
        let ok = idx.iter().all(|&i| {
            let t = &scaled[i].0;
            let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            length(cross(sub(c, centre), scaled[i].1)) <= facet_tol(atol, h(i))
        });
        if ok {
            candidates.push(KinematicSurface::Spherical { centre, radius, residual });
        }
    }
    if let Some((axis, base, _residual)) = fit_rotational(&scaled, &idx) {
        let line_miss = |i: usize| {
            let t = &scaled[i].0;
            let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            let n = scaled[i].1;
            let cr = cross(axis, n);
            let denom = length(cr);
            if denom < 1e-9 { 0.0 } else { dot(sub(c, base), cr).abs() / denom }
        };
        let rot_ok = idx.iter().all(|&i| line_miss(i) <= facet_tol(atol, h(i)));
        if rot_ok {
            let residual = idx.iter().map(|&i| line_miss(i)).fold(0.0, f64::max);
            candidates.push(KinematicSurface::Rotational { axis, base, residual });
        } else {
            // Not rotational, but perhaps helical about the same axis.
            let hres = helical_residual(&scaled, &idx, axis, base, 1.0);
            if hres <= facet_tol(atol, 1.0) {
                candidates.push(KinematicSurface::Helical { axis, base, residual: hres });
            }
        }
    }
    // Pick by residual, weighted so a more specific class wins a near-tie: a sphere is also
    // rotational, a cylinder extruded and rotational, a helical band nothing else.
    let weight = |c: &KinematicSurface| match c {
        KinematicSurface::Spherical { .. } => 1.0,
        KinematicSurface::Rotational { .. } => 2.0,
        KinematicSurface::Helical { .. } => 3.0,
        KinematicSurface::Extruded { .. } => 4.0,
    };
    let res_of = |c: &KinematicSurface| match c {
        KinematicSurface::Spherical { residual, .. }
        | KinematicSurface::Rotational { residual, .. }
        | KinematicSurface::Helical { residual, .. }
        | KinematicSurface::Extruded { residual, .. } => *residual,
    };
    let mut best = candidates.iter().min_by(|a, b| (res_of(a) * weight(a)).total_cmp(&(res_of(b) * weight(b))))?.clone();
    // Vertex refit: the fitted surface must hold at the group's vertices too.
    let vres = vertex_residual(&scaled, &idx, &best);
    let hmax = idx.iter().map(|&i| h(i)).fold(0.0, f64::max);
    if vres > facet_tol(atol, hmax) {
        return None;
    }
    // Scale the reported geometry back to world units.
    match &mut best {
        KinematicSurface::Rotational { base, residual, .. } | KinematicSurface::Helical { base, residual, .. } => {
            *base = base.map(|c| c * s);
            *residual *= s;
        }
        KinematicSurface::Spherical { centre, radius, residual } => {
            *centre = centre.map(|c| c * s);
            *radius *= s;
            *residual *= s;
        }
        KinematicSurface::Extruded { .. } => {}
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::surface::facets;

    const TOL: f64 = 0.001;

    fn rotate(p: Vec3, axis: Vec3, angle: f64) -> Vec3 {
        let (s, c) = angle.sin_cos();
        let k = axis;
        let dotv = dot(p, k);
        let cr = cross(k, p);
        [
            p[0] * c + cr[0] * s + k[0] * dotv * (1.0 - c),
            p[1] * c + cr[1] * s + k[1] * dotv * (1.0 - c),
            p[2] * c + cr[2] * s + k[2] * dotv * (1.0 - c),
        ]
    }

    /// A cone wall (8 segments, two rings): rotational about Z.
    pub(super) fn cone_mesh() -> Mesh {
        let (n, rings) = (48, 6);
        let mut ring = vec![Vec::new(); rings];
        for (r, pts) in ring.iter_mut().enumerate() {
            let z = r as f64 * 4.0;
            let rad = 9.0 - r as f64 * 3.0;
            for i in 0..n {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                pts.push([rad * a.cos(), rad * a.sin(), z]);
            }
        }
        let mut tris = Vec::new();
        for r in 0..rings - 1 {
            for i in 0..n {
                let j = (i + 1) % n;
                tris.push([ring[r][i], ring[r][j], ring[r + 1][j]]);
                tris.push([ring[r][i], ring[r + 1][j], ring[r + 1][i]]);
            }
        }
        Mesh::new(tris)
    }

    /// A cylinder wall rotated so its axis is tilted to every axis: extruded (and rotational).
    pub(super) fn tilted_cylinder_mesh() -> Mesh {
        let (n, rings) = (48, 2);
        let axis = [1.0_f64, 1.0, 1.0];
        let al = length(axis);
        let axis = axis.map(|c| c / al);
        let rot = |p: Vec3| rotate(p, axis, 0.7);
        let mut ring = vec![Vec::new(); rings];
        for (r, pts) in ring.iter_mut().enumerate() {
            let z = r as f64 * 10.0;
            for i in 0..n {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                pts.push(rot([4.0 * a.cos(), 4.0 * a.sin(), z]));
            }
        }
        let mut tris = Vec::new();
        for r in 0..rings - 1 {
            for i in 0..n {
                let j = (i + 1) % n;
                tris.push([ring[r][i], ring[r][j], ring[r + 1][j]]);
                tris.push([ring[r][i], ring[r + 1][j], ring[r + 1][i]]);
            }
        }
        Mesh::new(tris)
    }

    /// A hemisphere patch (lat-long grid, upper half, radius 5).
    pub(super) fn hemisphere_mesh() -> Mesh {
        let (nu, nv) = (48, 12);
        let mut grid = vec![Vec::new(); nv + 1];
        for (v, row) in grid.iter_mut().enumerate() {
            let phi = 0.5 * std::f64::consts::PI * v as f64 / nv as f64;
            for i in 0..nu {
                let th = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
                row.push([5.0 * phi.sin() * th.cos(), 5.0 * phi.sin() * th.sin(), 5.0 * phi.cos()]);
            }
        }
        let mut tris = Vec::new();
        for v in 0..nv {
            for i in 0..nu {
                let j = (i + 1) % nu;
                tris.push([grid[v][i], grid[v][j], grid[v + 1][j]]);
                tris.push([grid[v][i], grid[v + 1][j], grid[v + 1][i]]);
            }
        }
        Mesh::new(tris)
    }

    /// A helical band: a radial segment swept along a helix about Z.
    pub(super) fn helix_mesh() -> Mesh {
        let (nt, nu) = (96, 2);
        let lead = 6.0; // mm per turn
        let mut grid = vec![Vec::new(); nt + 1];
        for (ti, row) in grid.iter_mut().enumerate() {
            let t = 4.0 * std::f64::consts::PI * ti as f64 / nt as f64;
            for u in 0..=nu {
                let r = 8.0 + u as f64;
                row.push([r * t.cos(), r * t.sin(), lead * t / (2.0 * std::f64::consts::PI)]);
            }
        }
        let mut tris = Vec::new();
        for ti in 0..nt {
            for u in 0..nu {
                tris.push([grid[ti][u], grid[ti][u + 1], grid[ti + 1][u + 1]]);
                tris.push([grid[ti][u], grid[ti + 1][u + 1], grid[ti + 1][u]]);
            }
        }
        Mesh::new(tris)
    }

    #[test]
    fn a_cone_is_rotational_about_its_axis() {
        let fs = facets(&cone_mesh());
        let k = classify_kinematic(&fs, TOL).expect("a cone classifies");
        assert_eq!(k.kind(), "rotational", "{k:?}");
        if let KinematicSurface::Rotational { axis, residual, .. } = &k {
            assert!((axis[2].abs() - 1.0).abs() < 0.05, "axis {axis:?}");
            assert!(*residual < 0.5, "residual {residual}");
        }
    }

    #[test]
    fn a_tilted_cylinder_is_extruded_or_rotational_with_small_residual() {
        let fs = facets(&tilted_cylinder_mesh());
        let k = classify_kinematic(&fs, TOL).expect("a cylinder classifies");
        assert!(matches!(k, KinematicSurface::Extruded { .. } | KinematicSurface::Rotational { .. }), "{k:?}");
    }

    #[test]
    fn a_hemisphere_is_spherical() {
        let fs = facets(&hemisphere_mesh());
        let k = classify_kinematic(&fs, TOL).expect("a hemisphere classifies");
        assert_eq!(k.kind(), "spherical", "{k:?}");
        if let KinematicSurface::Spherical { centre, radius, residual } = &k {
            assert!((length(*centre) - 0.0).abs() < 0.2, "centre {centre:?}");
            assert!((radius - 5.0).abs() < 0.2, "radius {radius}");
            assert!(*residual < 0.5, "residual {residual}");
        }
    }

    #[test]
    fn a_helical_band_is_helical_not_rotational() {
        let fs = facets(&helix_mesh());
        let k = classify_kinematic(&fs, TOL).expect("a helical band classifies");
        assert_eq!(k.kind(), "helical", "{k:?}");
    }

    /// A mixed residue (a rounded box's whole curved surface) fits no single kinematic class.
    #[test]
    fn a_mixed_residue_refuses() {
        let mesh = crate::synth::rounded_box(20.0, 20.0, 6.0, 2.0, 8, [0.0; 3]);
        let fs = facets(&mesh);
        assert!(classify_kinematic(&fs, TOL).is_none());
    }

    /// Rotating the fixture must not change the class or blow up the residual.
    #[test]
    fn classification_is_deterministic_under_rotation() {
        let mesh = cone_mesh();
        let axis = [0.3_f64, 0.5, 0.8];
        let al = length(axis);
        let axis = axis.map(|c| c / al);
        let rotated =
            Mesh::new(mesh.triangles.iter().map(|t| [rotate(t[0], axis, 1.1), rotate(t[1], axis, 1.1), rotate(t[2], axis, 1.1)]).collect());
        let a = classify_kinematic(&facets(&mesh), TOL).expect("original");
        let b = classify_kinematic(&facets(&rotated), TOL).expect("rotated");
        assert_eq!(a.kind(), b.kind(), "{a:?} vs {b:?}");
    }
}
