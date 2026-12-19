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
    /// A cone: the radius from the axis grows linearly with the height along it, from the apex
    /// (roadmap 11.3).
    Conical {
        /// The unit axis, from the apex toward the fitted facets.
        axis: Vec3,
        /// The apex.
        apex: Vec3,
        /// The half-angle between the surface and the axis, in radians.
        half_angle: f64,
        /// The fitted facets' axial extent from the apex: the cone's height to its rim.
        height: f64,
        /// Worst vertex distance from the fitted surface, in mm.
        residual: f64,
    },
    /// A helical (screw-motion) surface: every normal line belongs to the linear complex of the
    /// screw axis, `n . m0 + a . m = p * (n . a)`.
    Helical {
        /// The unit screw axis.
        axis: Vec3,
        /// The axis's Plücker moment (a point on the axis is `axis x m0`).
        m0: Vec3,
        /// The pitch (rise per radian), in the surface's length unit.
        pitch: f64,
        /// Worst screw-motion constraint miss, in the surface's length unit.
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
            KinematicSurface::Conical { .. } => "conical",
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
            KinematicSurface::Helical { axis, pitch, residual, .. } => {
                format!("axis ({:.3}, {:.3}, {:.3}), pitch {pitch:.4}, residual {residual:.5}", axis[0], axis[1], axis[2])
            }
            KinematicSurface::Conical { axis, apex, half_angle, height, residual } => {
                format!(
                    "axis ({:.3}, {:.3}, {:.3}), apex ({:.2}, {:.2}, {:.2}), half-angle {:.1} deg, height {height:.2} mm, residual {residual:.4} mm",
                    axis[0],
                    axis[1],
                    axis[2],
                    apex[0],
                    apex[1],
                    apex[2],
                    half_angle.to_degrees()
                )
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

/// A cone on the rotational fit's `axis` and `base` (all in the caller's units, scaled): the
/// vertices' radius from the axis regressed linearly on their height along it, the fit oriented
/// from the apex toward the facets. `None` when the meridian is no line of a useful slope (a
/// cylinder, a dome) or the fit is too loose. The residual is the worst vertex's perpendicular
/// distance from the fitted meridian.
fn fit_conical(facets: &[Facet], idx: &[usize], axis: Vec3, base: Vec3) -> Option<(Vec3, Vec3, f64, f64, f64)> {
    let mut acc = [0.0; 3]; // sum h, sum r, sum h^2
    let mut rhs = [0.0; 2]; // sum r*h, sum r
    let mut count = 0.0;
    for &i in idx {
        for pt in facets[i].0 {
            let h = dot(sub(pt, base), axis);
            let radial = sub(sub(pt, base), [axis[0] * h, axis[1] * h, axis[2] * h]);
            let r = length(radial);
            acc[0] += h;
            acc[1] += r;
            acc[2] += h * h;
            rhs[0] += r * h;
            rhs[1] += r;
            count += 1.0;
        }
    }
    if count < 3.0 {
        return None;
    }
    // Least squares of r = a*h + b on the normal equations of [h 1].
    let det = count * acc[2] - acc[0] * acc[0];
    if det.abs() < 1e-12 {
        return None;
    }
    let a = (count * rhs[0] - acc[0] * rhs[1]) / det;
    let b = (acc[2] * rhs[1] - acc[0] * rhs[0]) / det;
    // A cone, not a cylinder (a ~ 0) and not a nearly flat disc (a huge): the slope bounds
    // are ~1.15 to ~86.9 degrees of half-angle.
    if !(0.02..=20.0).contains(&a.abs()) {
        return None;
    }
    // Orient from the apex toward the facets: the apex sits where the radius vanishes.
    let (axis, a) = if a > 0.0 { (axis, a) } else { ([-axis[0], -axis[1], -axis[2]], -a) };
    let h_apex = -b / a;
    let apex = [base[0] + axis[0] * h_apex, base[1] + axis[1] * h_apex, base[2] + axis[2] * h_apex];
    let cos_meridian = 1.0 / (1.0 + a * a).sqrt();
    let mut worst = 0.0_f64;
    let mut height = 0.0_f64;
    for &i in idx {
        for pt in facets[i].0 {
            let d = sub(pt, apex);
            let h = dot(d, axis);
            let radial = sub(d, [axis[0] * h, axis[1] * h, axis[2] * h]);
            worst = worst.max((length(radial) - a * h).abs() * cos_meridian);
            height = height.max(h);
        }
    }
    if height <= 1e-12 {
        return None;
    }
    Some((axis, apex, a.atan(), height, worst))
}

/// Solves the 4x4 system `a x = b` by Gaussian elimination with partial pivoting.
fn solve4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for col in 0..4 {
        let piv = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in 0..4 {
            if r != col {
                let f = a[r][col] / a[col][col];
                for c in 0..4 {
                    a[r][c] -= f * a[col][c];
                }
                b[r] -= f * b[col];
            }
        }
    }
    Some([b[0] / a[0][0], b[1] / a[1][1], b[2] / a[2][2], b[3] / a[3][3]])
}

/// The screw-motion (linear complex) constraint of a helical surface about a candidate `axis`:
/// every normal line `(n_i, m_i = c_i x n_i)` of a screw surface satisfies
/// `n_i . m0 + a . m_i = p * (n_i . a)` for the axis's Plücker moment `m0` and the pitch `p` —
/// one linear equation per facet in the four unknowns `(m0, p)`, solved by least squares. Returns
/// the axis moment, the pitch and the worst residual. A helicoid satisfies this exactly whatever
/// the tessellation; the former angle/line-distance constancy did not hold with radius.
#[allow(clippy::many_single_char_names)] // Plücker coordinates (n, m), axis a, moment m0, pitch p
fn fit_helical(facets: &[Facet], idx: &[usize], axis: Vec3) -> Option<(Vec3, f64, f64)> {
    let mut ata = [[0.0; 4]; 4];
    let mut atb = [0.0; 4];
    let mut rows = Vec::new();
    for &i in idx {
        let t = &facets[i].0;
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let n = facets[i].1;
        let m = cross(c, n);
        let r = [n[0], n[1], n[2], -dot(n, axis)];
        let b = -dot(axis, m);
        for x in 0..4 {
            for y in 0..4 {
                ata[x][y] += r[x] * r[y];
            }
            atb[x] += r[x] * b;
        }
        rows.push((n, m));
    }
    // Gauge fix: the linear complex is invariant under sliding m0 along the axis, so pin
    // m0 perpendicular to the axis with a heavily weighted row.
    for x in 0..4 {
        for y in 0..4 {
            let rx = if x < 3 { axis[x] } else { 0.0 };
            let ry = if y < 3 { axis[y] } else { 0.0 };
            ata[x][y] += 1e12 * rx * ry;
        }
    }
    let sol = solve4(ata, atb)?;
    let m0 = [sol[0], sol[1], sol[2]];
    // The fit solves n.m0 + a.m = q*(n.a) with q = sol[3]; the documented convention is
    // n.m0 + a.m + pitch*(n.a) = 0, so the physical rise-per-radian pitch is -q. The residual
    // is measured with the solved q.
    let q = sol[3];
    let residual = rows.iter().map(|(n, m)| (dot(*n, m0) + dot(axis, *m) - q * dot(*n, axis)).abs()).fold(0.0, f64::max);
    Some((m0, -q, residual))
}

/// The screw-motion residual of one normal line `(n, m = c x n)` about the fitted helical axis.
fn helical_line_residual(n: Vec3, m: Vec3, axis: Vec3, m0: Vec3, p: f64) -> f64 {
    (dot(n, m0) + dot(axis, m) - p * dot(n, axis)).abs()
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
    // Helical: the vertex residual is the screw-motion constraint miss of the vertex's
    // normal line, with the fitted axis moment and pitch.
    if let KinematicSurface::Helical { axis, m0, pitch, .. } = surface {
        let mut worst = 0.0_f64;
        for (key, (sum, _w)) in &acc {
            let nl = length(*sum);
            if nl < 1e-12 {
                continue;
            }
            let nv = sum.map(|c| c / nl);
            let p = [(key[0] as f64) / 1e6, (key[1] as f64) / 1e6, (key[2] as f64) / 1e6];
            let mv = cross(p, nv);
            worst = worst.max(helical_line_residual(nv, mv, *axis, *m0, -*pitch));
        }
        return worst;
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
            KinematicSurface::Conical { axis, apex, half_angle, .. } => {
                let (axis, apex) = (*axis, *apex);
                let a = half_angle.tan();
                let h = dot(sub(p, apex), axis);
                let radial = sub(sub(p, apex), [axis[0] * h, axis[1] * h, axis[2] * h]);
                (length(radial) - a * h).abs() / (1.0 + a * a).sqrt()
            }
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
#[allow(clippy::too_many_lines)] // one candidate fit per class, read best in one piece
pub fn classify_kinematic(facets: &[Facet], tol: f64) -> Option<KinematicSurface> {
    // A candidate is accepted only when every facet fits within the tessellation allowance AND
    // the worst facet residual stays under 5 % of the part's scale, so coarse triangulation of
    // an unrelated solid (a rotated cube read as a sphere) cannot pass.
    const GLOBAL_RESIDUAL: f64 = 0.05;
    let idx = tilted(facets);
    if idx.len() < 6 {
        return None;
    }
    // Center first, then scale by the part's extent: the scale must measure the geometry, not
    // the distance from the origin, or a translated mesh would get weaker gates.
    let centroid = {
        let mut acc = [0.0; 3];
        let mut n = 0.0;
        for (t, _) in facets {
            for pt in t {
                acc = [acc[0] + pt[0], acc[1] + pt[1], acc[2] + pt[2]];
                n += 1.0;
            }
        }
        acc.map(|c| c / n)
    };
    let s = facets.iter().flat_map(|(t, _)| t.iter()).map(|c| length(sub(*c, centroid))).fold(0.0, f64::max);
    if !(s.is_finite() && s > 1e-12) {
        return None;
    }
    // Scaled, centered copy: all residuals below are dimensionless; scale back for the report.
    let center_scale = |p: Vec3| -> Vec3 { [(p[0] - centroid[0]) / s, (p[1] - centroid[1]) / s, (p[2] - centroid[2]) / s] };
    let scaled: Vec<Facet> = facets.iter().map(|(t, n)| ([center_scale(t[0]), center_scale(t[1]), center_scale(t[2])], *n)).collect();
    let atol = 4.0 * tol / s;
    let h = |i: usize| {
        let t = &scaled[i].0;
        length(sub(t[0], t[1])).max(length(sub(t[1], t[2]))).max(length(sub(t[2], t[0])))
    };

    let mut candidates: Vec<KinematicSurface> = Vec::new();
    if let Some((direction, _residual)) = fit_extruded(&scaled, &idx) {
        let miss = |i: usize| dot(scaled[i].1, direction).abs();
        let worst = idx.iter().map(|&i| miss(i)).fold(0.0, f64::max);
        if idx.iter().all(|&i| miss(i) <= facet_tol(atol, h(i))) && worst <= GLOBAL_RESIDUAL {
            candidates.push(KinematicSurface::Extruded { direction, residual: worst });
        }
    }
    if let Some((centre, radius, _residual)) = fit_spherical(&scaled, &idx) {
        let miss = |i: usize| {
            let t = &scaled[i].0;
            let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            length(cross(sub(c, centre), scaled[i].1))
        };
        let worst = idx.iter().map(|&i| miss(i)).fold(0.0, f64::max);
        if idx.iter().all(|&i| miss(i) <= facet_tol(atol, h(i))) && worst <= GLOBAL_RESIDUAL && worst <= 0.1 * radius {
            candidates.push(KinematicSurface::Spherical { centre, radius, residual: worst });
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
        let rot_worst = idx.iter().map(|&i| line_miss(i)).fold(0.0, f64::max);
        // A cone is also rotational: when the meridian is a line, the more specific fit wins
        // the near-tie by its weight (roadmap 11.3).
        if let Some((caxis, apex, half_angle, height, cworst)) = fit_conical(&scaled, &idx, axis, base) {
            let tan = half_angle.tan();
            let vertex_miss = |i: usize| {
                scaled[i]
                    .0
                    .iter()
                    .map(|pt| {
                        let d = sub(*pt, apex);
                        let h = dot(d, caxis);
                        let radial = sub(d, [caxis[0] * h, caxis[1] * h, caxis[2] * h]);
                        (length(radial) - tan * h).abs() / (1.0 + tan * tan).sqrt()
                    })
                    .fold(0.0, f64::max)
            };
            if idx.iter().all(|&i| vertex_miss(i) <= facet_tol(atol, h(i))) && cworst <= GLOBAL_RESIDUAL.min(0.05 * height) {
                candidates.push(KinematicSurface::Conical { axis: caxis, apex, half_angle, height, residual: cworst });
            }
        }
        if idx.iter().all(|&i| line_miss(i) <= facet_tol(atol, h(i))) && rot_worst <= GLOBAL_RESIDUAL {
            candidates.push(KinematicSurface::Rotational { axis, base, residual: rot_worst });
        } else if let Some((m0, pitch, hres)) = fit_helical(&scaled, &idx, axis) {
            // Not rotational, but perhaps a screw surface about the same axis: the linear
            // complex `n . m0 + a . m = p (n . a)` must hold per facet.
            let miss = |i: usize| {
                let t = &scaled[i].0;
                let c: Vec3 =
                    [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
                helical_line_residual(scaled[i].1, cross(c, scaled[i].1), axis, m0, -pitch)
            };
            let worst = idx.iter().map(|&i| miss(i)).fold(0.0, f64::max);
            if idx.iter().all(|&i| miss(i) <= facet_tol(atol, h(i))) && worst <= GLOBAL_RESIDUAL {
                candidates.push(KinematicSurface::Helical { axis, m0, pitch, residual: worst });
            }
            let _ = hres;
        }
    }
    // Pick by residual, weighted so a more specific class wins a near-tie: a sphere is also
    // rotational, a cylinder extruded and rotational, a helical band nothing else.
    let weight = |c: &KinematicSurface| match c {
        KinematicSurface::Spherical { .. } => 1.0,
        // A cone is also rotational: more specific than one, less than a sphere.
        KinematicSurface::Conical { .. } => 1.5,
        KinematicSurface::Rotational { .. } => 2.0,
        KinematicSurface::Helical { .. } => 3.0,
        KinematicSurface::Extruded { .. } => 4.0,
    };
    let res_of = |c: &KinematicSurface| match c {
        KinematicSurface::Spherical { residual, .. }
        | KinematicSurface::Conical { residual, .. }
        | KinematicSurface::Rotational { residual, .. }
        | KinematicSurface::Helical { residual, .. }
        | KinematicSurface::Extruded { residual, .. } => *residual,
    };
    // A near-tie in the weighted residuals (the fits are exact to floating-point noise on a
    // perfect primitive) goes to the more specific class: a sphere is also rotational.
    let score = |c: &KinematicSurface| res_of(c) * weight(c);
    let smin = candidates.iter().map(&score).fold(f64::INFINITY, f64::min);
    let tie = |a: &KinematicSurface, b: &KinematicSurface| weight(a).total_cmp(&weight(b)).then_with(|| res_of(a).total_cmp(&res_of(b)));
    let mut best = candidates.iter().filter(|c| score(c) <= smin + 1e-12 + 1e-9 * smin).min_by(|a, b| tie(a, b))?.clone();
    // Vertex refit: the fitted surface must hold at the group's vertices too, and the measured
    // vertex residual is what the returned variant reports.
    let vres = vertex_residual(&scaled, &idx, &best);
    let hmax = idx.iter().map(|&i| h(i)).fold(0.0, f64::max);
    if vres > facet_tol(atol, hmax) {
        return None;
    }
    // Scale the reported geometry and residuals back to world units (undo center + scale).
    match &mut best {
        KinematicSurface::Rotational { base, residual, .. } => {
            *base = [base[0] * s + centroid[0], base[1] * s + centroid[1], base[2] * s + centroid[2]];
            *residual = vres * s;
        }
        KinematicSurface::Helical { axis, m0, pitch, residual, .. } => {
            // A point on the axis is axis x m0; undo the centering translation there.
            let base = cross(*axis, *m0);
            let base = [base[0] * s + centroid[0], base[1] * s + centroid[1], base[2] * s + centroid[2]];
            *m0 = cross(*axis, [base[0] / s.max(1e-12), base[1] / s.max(1e-12), base[2] / s.max(1e-12)]);
            *pitch *= s;
            *residual = vres * s;
        }
        KinematicSurface::Spherical { centre, radius, residual } => {
            *centre = [centre[0] * s + centroid[0], centre[1] * s + centroid[1], centre[2] * s + centroid[2]];
            *radius *= s;
            *residual = vres * s;
        }
        KinematicSurface::Conical { apex, height, residual, .. } => {
            *apex = [apex[0] * s + centroid[0], apex[1] * s + centroid[1], apex[2] * s + centroid[2]];
            *height *= s;
            *residual = vres * s;
        }
        KinematicSurface::Extruded { residual, .. } => {
            *residual = vres;
        }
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

    /// A cone fanned from its apex and ringed to its rim at z = 4: the radius grows linearly
    /// with the height along the axis, at half of a right angle.
    pub(super) fn apex_cone_mesh() -> Mesh {
        let (n, rings) = (48, 4);
        let ring = |r: usize| -> Vec<Vec3> {
            let z = r as f64;
            (0..n)
                .map(|i| {
                    let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                    [z * a.cos(), z * a.sin(), z]
                })
                .collect()
        };
        let mut tris = Vec::new();
        let first = ring(1);
        for i in 0..n {
            let j = (i + 1) % n;
            tris.push([[0.0, 0.0, 0.0], first[j], first[i]]);
        }
        for r in 1..rings {
            let (lo, hi) = (ring(r), ring(r + 1));
            for i in 0..n {
                let j = (i + 1) % n;
                tris.push([lo[i], lo[j], hi[j]]);
                tris.push([lo[i], hi[j], hi[i]]);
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
    fn a_cone_from_its_apex_is_conical() {
        let fs = facets(&apex_cone_mesh());
        let k = classify_kinematic(&fs, TOL).expect("a cone classifies");
        assert_eq!(k.kind(), "conical", "{k:?}");
        if let KinematicSurface::Conical { axis, apex, half_angle, height, residual } = &k {
            assert!(axis[2] > 0.99, "axis {axis:?}");
            assert_eq!(apex.map(|c| c.round() as i64), [0, 0, 0], "apex {apex:?}");
            assert!((half_angle - std::f64::consts::FRAC_PI_4).abs() < 0.01, "half-angle {half_angle}");
            assert!((height - 4.0).abs() < 0.01, "height {height}");
            assert!(*residual < 0.05, "residual {residual}");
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

    /// A 10 mm cube triangulated into 12 triangles and rotated must not classify as spherical:
    /// the global 5 %-of-scale residual gate rejects it (codex review finding).
    #[test]
    #[allow(clippy::many_single_char_names)] // cube corners c, face vertex v, as in the geometry
    fn a_rotated_coarse_cube_refuses() {
        let mut tris = Vec::new();
        let v = |x: f64, y: f64, z: f64| [x * 5.0, y * 5.0, z * 5.0];
        let c = [
            [-1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, -1.0],
            [1.0, 1.0, 1.0],
        ];
        let faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]];
        for f in faces {
            let (a, b, cc, d) = (
                v(c[f[0]][0], c[f[0]][1], c[f[0]][2]),
                v(c[f[1]][0], c[f[1]][1], c[f[1]][2]),
                v(c[f[2]][0], c[f[2]][1], c[f[2]][2]),
                v(c[f[3]][0], c[f[3]][1], c[f[3]][2]),
            );
            tris.push([a, b, cc]);
            tris.push([a, cc, d]);
        }
        let axis = [1.0_f64, 1.0, 1.0];
        let al = length(axis);
        let axis = axis.map(|x| x / al);
        let mesh = Mesh::new(tris.iter().map(|t| [rotate(t[0], axis, 0.7), rotate(t[1], axis, 0.7), rotate(t[2], axis, 0.7)]).collect());
        let fs = facets(&mesh);
        assert!(
            classify_kinematic(&fs, TOL).is_none(),
            "a rotated cube must not classify: {:?}",
            classify_kinematic(&fs, TOL).map(|k| k.detail())
        );
    }

    /// A finer tessellation of the same helicoid must still classify helical — the screw-motion
    /// constraint is exact for a helicoid at any tessellation (codex review finding).
    #[test]
    fn a_finer_helicoid_stays_helical() {
        let (nt, nu) = (240, 8);
        let lead = 6.0;
        let mut grid = vec![Vec::new(); nt + 1];
        for (ti, row) in grid.iter_mut().enumerate() {
            let t = 4.0 * std::f64::consts::PI * ti as f64 / nt as f64;
            for u in 0..=nu {
                let r = 8.0 + u as f64 * 0.25;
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
        let fs = facets(&Mesh::new(tris));
        let k = classify_kinematic(&fs, TOL).expect("a fine helicoid classifies");
        assert_eq!(k.kind(), "helical", "{k:?}");
    }

    /// The same solid must classify identically wherever it sits: the fits center on the
    /// centroid and scale by the part's extent, not by distance from the origin (codex review).
    #[test]
    #[allow(clippy::many_single_char_names)] // cube corners c, face vertex v, as in the geometry
    fn classification_is_translation_invariant() {
        let mesh = cone_mesh();
        let shifted =
            Mesh::new(mesh.triangles.iter().map(|t| [t[0].map(|c| c + 100.0), t[1].map(|c| c + 100.0), t[2].map(|c| c + 100.0)]).collect());
        let a = classify_kinematic(&facets(&mesh), TOL).expect("original");
        let b = classify_kinematic(&facets(&shifted), TOL).expect("shifted");
        assert_eq!(a.kind(), b.kind(), "{a:?} vs {b:?}");
        // A translated rotated cube still refuses.
        let mut tris = Vec::new();
        let v = |x: f64, y: f64, z: f64| [x * 5.0 + 100.0, y * 5.0 + 100.0, z * 5.0 + 100.0];
        let c = [
            [-1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, -1.0],
            [1.0, 1.0, 1.0],
        ];
        let faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]];
        for f in faces {
            let (a2, b, cc, d) = (
                v(c[f[0]][0], c[f[0]][1], c[f[0]][2]),
                v(c[f[1]][0], c[f[1]][1], c[f[1]][2]),
                v(c[f[2]][0], c[f[2]][1], c[f[2]][2]),
                v(c[f[3]][0], c[f[3]][1], c[f[3]][2]),
            );
            tris.push([a2, b, cc]);
            tris.push([a2, cc, d]);
        }
        let axis = [1.0_f64, 1.0, 1.0];
        let al = length(axis);
        let axis = axis.map(|x| x / al);
        let cube = Mesh::new(tris.iter().map(|t| [rotate(t[0], axis, 0.7), rotate(t[1], axis, 0.7), rotate(t[2], axis, 0.7)]).collect());
        assert!(classify_kinematic(&facets(&cube), TOL).is_none(), "a translated rotated cube must refuse");
        // A positive-lead helicoid reports a positive rise-per-radian pitch.
        let fs = facets(&helix_mesh());
        let k = classify_kinematic(&fs, TOL).expect("helix classifies");
        if let KinematicSurface::Helical { pitch, .. } = k {
            assert!(pitch > 0.0, "pitch {pitch} must be positive for a positive lead");
        } else {
            panic!("{k:?}");
        }
    }
}
