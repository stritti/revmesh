//! Blend suppression (roadmap 11.4, RM-034): constant-radius blend strips — cylinder, sphere
//! or torus patches tangent to the surfaces on both sides — found by curvature and adjacency,
//! so a rounded edge can be set aside and the sharp core recognised by the existing readers,
//! then written back as a fillet/chamfer chain. A strip whose radius is not constant (a cone
//! fit) is not a blend and is never suppressed; a strip with a sharp (non-tangent) boundary is
//! not one either. First slice: detection and the sharp core, reported; writing the fillet
//! chains stays open.

use std::collections::HashSet;

use crate::mesh::{Vec3, cross, dot, length, sub};
use crate::surface::{CurvedSurface, Facet, classify_group, corner_key};

/// A boundary is tangent when the blend's ideal normal there and the neighbour facet's normal
/// agree within about 11.5° (`cos⁻¹ 0.98`). That is above the tessellation slack of a coarse
/// strip (a corner junction measured at a facet corner misses by up to half a segment angle)
/// and well below any real sharp transition (a 30° chamfer boundary is at `cos 30° ≈ 0.87`).
const TANGENT_DOT: f64 = 0.98;

/// One detected blend strip: a constant-radius curved patch, the facets it covers, and the
/// distinct surface directions it is tangent to on its boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct Blend {
    /// The fitted constant-radius surface of the strip (cylinder, sphere or torus; never a cone).
    pub surface: CurvedSurface,
    /// The strip's facets (indices into the source facet slice), sorted.
    pub facets: Vec<usize>,
    /// The distinct neighbour surface normals the strip's boundary is tangent to, in
    /// first-seen order. A suppressible blend has at least two — the surfaces on both sides.
    pub tangent_neighbours: Vec<Vec3>,
}

/// The ideal (smooth) normal of a fitted surface at point `p`: where the surface is tangent to
/// whatever meets it there, this is the neighbour's normal too. Comparing against this instead of
/// the boundary facet's own normal makes the tangency test independent of the tessellation's
/// angular width.
fn surface_normal(surface: &CurvedSurface, p: Vec3) -> Vec3 {
    match surface {
        CurvedSurface::Cylinder { axis, centre, .. } => {
            let q = sub(p, *centre);
            let along = dot(q, *axis);
            let n = sub(q, axis.map(|c| c * along));
            let len = length(n);
            if len < 1e-12 { *axis } else { n.map(|c| c / len) }
        }
        CurvedSurface::Sphere { centre, .. } => {
            let n = sub(p, *centre);
            let len = length(n);
            if len < 1e-12 { [1.0, 0.0, 0.0] } else { n.map(|c| c / len) }
        }
        CurvedSurface::Torus { axis, centre, major, .. } => {
            let q = sub(p, *centre);
            let h = dot(q, *axis);
            let radial = sub(q, axis.map(|c| c * h));
            let rl = length(radial);
            if rl < 1e-12 {
                return *axis;
            }
            let n = sub(q, radial.map(|c| c / rl * *major));
            let len = length(n);
            if len < 1e-12 { *axis } else { n.map(|c| c / len) }
        }
        CurvedSurface::Cone { .. } => [0.0; 3],
    }
}

/// The distinct neighbour directions of `members`' boundary that are tangent to the fitted
/// `surface`, and whether every boundary neighbour is tangent. Tangency is measured with the
/// surface's ideal normal at the shared corner against the neighbour facet's normal, so a coarse
/// tessellation cannot turn a smooth transition into a sharp one. Neighbour normals are
/// clustered by `TANGENT_DOT`.
fn boundary(
    facets: &[Facet],
    at: &std::collections::HashMap<[i64; 3], Vec<usize>>,
    members: &[usize],
    surface: &CurvedSurface,
) -> (Vec<Vec3>, bool) {
    let in_group: HashSet<usize> = members.iter().copied().collect();
    let mut tangent: Vec<Vec3> = Vec::new();
    let mut all_tangent = true;
    let mut seen: HashSet<usize> = HashSet::new();
    for &idx in members {
        for pt in &facets[idx].0 {
            for &other in at.get(&corner_key(*pt)).into_iter().flatten() {
                if in_group.contains(&other) || !seen.insert(other) {
                    continue;
                }
                let n = facets[other].1;
                // Orient the ideal normal like the candidate facet: on a concave blend (an
                // internal cavity's rounded edge) the outward mesh normal points toward the
                // fitted centre, opposite to the radial normal.
                let mut ideal = surface_normal(surface, *pt);
                if dot(ideal, facets[idx].1) < 0.0 {
                    ideal = ideal.map(|c| -c);
                }
                if dot(ideal, n) >= TANGENT_DOT {
                    if !tangent.iter().any(|t| dot(*t, n) >= TANGENT_DOT) {
                        tangent.push(n);
                    }
                } else {
                    all_tangent = false;
                }
            }
        }
    }
    (tangent, all_tangent)
}

/// The worst point-to-surface distance of `surface` over `pts` — the fit's residual, which
/// decides between two fits of one group (an octant patch fits a cylinder locally; the sphere
/// fits it better and wins).
fn residual(surface: &CurvedSurface, pts: &[Vec3]) -> f64 {
    let point_res = |p: Vec3| match surface {
        CurvedSurface::Cylinder { axis, centre, radius } => {
            let q = sub(p, *centre);
            let radial = sub(q, axis.map(|c| c * dot(q, *axis)));
            (length(radial) - *radius).abs()
        }
        CurvedSurface::Sphere { centre, radius } => (length(sub(p, *centre)) - *radius).abs(),
        CurvedSurface::Torus { axis, centre, major, minor } => {
            let q = sub(p, *centre);
            let h = dot(q, *axis);
            let radial = sub(q, axis.map(|c| c * h));
            let rl = length(radial);
            ((rl - *major).hypot(h) - *minor).abs()
        }
        CurvedSurface::Cone { .. } => f64::INFINITY,
    };
    pts.iter().map(|&p| point_res(p)).fold(0.0, f64::max)
}

/// The facet indices registered at corner `pt`, or an empty slice.
fn at_get(at: &std::collections::HashMap<[i64; 3], Vec<usize>>, pt: Vec3) -> &[usize] {
    at.get(&corner_key(pt)).map_or(&[], Vec::as_slice)
}

/// The area-weighted normal-scatter axis (smallest eigenvector) of `group`.
fn scatter_axis(facets: &[Facet], group: &[usize]) -> Option<Vec3> {
    let mut m = [[0.0; 3]; 3];
    for &i in group {
        let t = &facets[i].0;
        let w = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let n = facets[i].1;
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] += w * n[r] * n[c];
            }
        }
    }
    let (vals, vecs) = crate::surface::jacobi3(m);
    let k = (0..3).min_by(|&a, &b| vals[a].total_cmp(&vals[b]))?;
    let axis = [vecs[0][k], vecs[1][k], vecs[2][k]];
    let al = length(axis);
    (al > 1e-9).then_some(axis.map(|c| c / al))
}

/// A cylinder fit of `group` about `axis`: project the points onto the plane perpendicular to
/// the axis, fit a circle there algebraically, return (centre, radius, worst point residual).
#[allow(clippy::many_single_char_names)] // the axis u/v basis, circle centre (cx, cy), radius r, as in the geometry
fn fit_cylinder_about(facets: &[Facet], group: &[usize], axis: Vec3) -> Option<(Vec3, f64, f64)> {
    let e = if axis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = cross(axis, e);
    let ul = length(u);
    if ul < 1e-12 {
        return None;
    }
    let u = u.map(|c| c / ul);
    let v = cross(axis, u);
    let mut pts2: Vec<(f64, f64)> = Vec::new();
    let mut base = [0.0; 3];
    for (k, &i) in group.iter().enumerate() {
        for pt in &facets[i].0 {
            if k == 0 {
                base = *pt;
            }
            let q = sub(*pt, base);
            pts2.push((dot(q, u), dot(q, v)));
        }
    }
    // algebraic circle fit
    let n = pts2.len() as f64;
    let sx: f64 = pts2.iter().map(|p| p.0).sum();
    let sy: f64 = pts2.iter().map(|p| p.1).sum();
    let sxx: f64 = pts2.iter().map(|p| p.0 * p.0).sum();
    let syy: f64 = pts2.iter().map(|p| p.1 * p.1).sum();
    let sxy: f64 = pts2.iter().map(|p| p.0 * p.1).sum();
    let sxz: f64 = pts2.iter().map(|p| p.0 * (p.0 * p.0 + p.1 * p.1)).sum();
    let syz: f64 = pts2.iter().map(|p| p.1 * (p.0 * p.0 + p.1 * p.1)).sum();
    let sz: f64 = pts2.iter().map(|p| p.0 * p.0 + p.1 * p.1).sum();
    let a = [[2.0 * sxx, 2.0 * sxy, sx], [2.0 * sxy, 2.0 * syy, sy], [sx, sy, n]];
    let b = [sxz, syz, sz];
    // solve 3x3 by elimination
    let mut m = a;
    let mut bb = b;
    for col in 0..3 {
        let piv = (col..3).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[piv][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, piv);
        bb.swap(col, piv);
        for r in 0..3 {
            if r != col {
                let f = m[r][col] / m[col][col];
                for c in 0..3 {
                    m[r][c] -= f * m[col][c];
                }
                bb[r] -= f * bb[col];
            }
        }
    }
    let cx = bb[0] / m[0][0];
    let cy = bb[1] / m[1][1];
    let r = (bb[2] / m[2][2] + cx * cx + cy * cy).sqrt();
    let centre = [base[0] + u[0] * cx + v[0] * cy, base[1] + u[1] * cx + v[1] * cy, base[2] + u[2] * cx + v[2] * cy];
    let res = pts2.iter().map(|p| ((p.0 - cx).hypot(p.1 - cy) - r).abs()).fold(0.0, f64::max);
    Some((centre, r, res))
}

/// Fit-consistent curved patches: grown from each unvisited curved seed over corner-connected
/// curved neighbours whose normal stays perpendicular to the patch's running axis (within
/// about 1.2°), so tangent transitions to other surfaces break the patch. Deterministic: seeds
/// and neighbours in index order.
fn grow_patches(facets: &[Facet], at: &std::collections::HashMap<[i64; 3], Vec<usize>>, curved: &[usize]) -> Vec<Vec<usize>> {
    let in_curved: HashSet<usize> = curved.iter().copied().collect();
    let mut visited: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for &seed in curved {
        if visited.contains(&seed) {
            continue;
        }
        let mut group = vec![seed];
        visited.insert(seed);
        let mut frontier = vec![seed];
        while let Some(idx) = frontier.pop() {
            for pt in &facets[idx].0 {
                for &other in at.get(&corner_key(*pt)).into_iter().flatten() {
                    if visited.contains(&other) || !in_curved.contains(&other) {
                        continue;
                    }
                    // The patch's axis from at least three facets; until then accept any curved
                    // neighbour sharing the corner.
                    if group.len() >= 3
                        && let Some(axis) = scatter_axis(facets, &group)
                    {
                        if dot(facets[other].1, axis).abs() > 0.02 {
                            continue;
                        }
                        // And the patch must stay fittable: a plane's boundary facet shares
                        // the corner and is perpendicular to the axis, but breaks the circle fit.
                        let mut trial = group.clone();
                        trial.push(other);
                        if let Some((_c, _r, res)) = fit_cylinder_about(facets, &trial, axis)
                            && res > 4.0 * 0.001
                        {
                            continue;
                        }
                    }
                    visited.insert(other);
                    group.push(other);
                    frontier.push(other);
                }
            }
        }
        group.sort_unstable();
        out.push(group);
    }
    out
}

/// The constant-radius blend strips among `facets` (roadmap 11.4): curved groups that fit a
/// cylinder, sphere or torus within `tol` — a cone fit means a variable radius and is not a
/// blend — whose every boundary neighbour is tangent to the strip and which touch at least two
/// distinct neighbour surfaces. Candidates come from the surface IR's cylinder regions (an
/// axis-aligned edge strip's normals have a zero component, so it is not "tilted") and from the
/// corner-connected groups of the tilted residue (general-axis surfaces and sphere/torus
/// patches). The fit is verified over every point of the group, not a robust fraction, and
/// between two fits the smaller residual wins, so a sphere-octant corner is not read as a
/// cylinder strip. Sorted by descending facet count, then first facet, so the result is
/// deterministic.
#[must_use]
pub fn classify_blends(facets: &[Facet], tol: f64) -> Vec<Blend> {
    // Bound the diagnostic work: the largest candidate groups first, at most this many.
    const MAX_CANDIDATES: usize = 64;
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let ir = crate::surface::segment(facets, tol);
    for region in &ir.regions {
        if let crate::surface::SurfaceRegion::Cylinder { facets: fs, .. } = region {
            groups.push(fs.clone());
        }
    }
    let mut at: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (idx, f) in facets.iter().enumerate() {
        for pt in &f.0 {
            at.entry(corner_key(*pt)).or_default().push(idx);
        }
    }
    // Curved facets are those whose normal changes across a shared corner (a planar region's
    // interior normals are all parallel) — an axis-independent partition, so a rotated part's
    // planar faces stay out. Tangent transitions merge neighbouring patches into groups that
    // fit no single primitive, so patches are grown fit-consistently: a candidate joins only
    // while its normal stays perpendicular to the patch's running normal-scatter axis.
    let curved: Vec<usize> = (0..facets.len())
        .filter(|&i| facets[i].0.iter().any(|pt| at_get(&at, *pt).iter().any(|&j| j != i && dot(facets[i].1, facets[j].1) < 0.9999)))
        .collect();
    groups.extend(grow_patches(facets, &at, &curved));
    let extent_lo =
        facets.iter().flat_map(|(t, _)| t.iter()).fold([f64::INFINITY; 3], |lo, p| [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])]);
    let extent_hi =
        facets.iter().flat_map(|(t, _)| t.iter()).fold([f64::NEG_INFINITY; 3], |hi, p| [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])]);
    let diagonal = length(sub(extent_hi, extent_lo));
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    groups.truncate(MAX_CANDIDATES);
    let mut seen_first: HashSet<usize> = HashSet::new();
    let mut blends = Vec::new();
    for g in groups {
        if g.len() < 3 || !seen_first.insert(*g.first().unwrap_or(&usize::MAX)) {
            continue;
        }
        let Some(mut surface) = classify_group(facets, &g, tol, false) else { continue };
        if matches!(surface, CurvedSurface::Cone { .. }) {
            continue; // variable radius: not a constant-radius blend
        }
        let pts: Vec<Vec3> = g.iter().flat_map(|&i| facets[i].0.iter().copied()).collect();
        if let Some((centre, radius)) = crate::surface::fit_sphere(&pts) {
            let sphere = CurvedSurface::Sphere { centre, radius };
            if residual(&sphere, &pts) < residual(&surface, &pts) {
                surface = sphere;
            }
        }
        if residual(&surface, &pts) > 2.0 * tol {
            continue; // the fit does not cover the whole group
        }
        if surface_radius(&surface) > diagonal {
            continue; // a near-plane patch read as a huge cylinder is not a blend
        }
        let (tangent, all_tangent) = boundary(facets, &at, &g, &surface);
        if all_tangent && tangent.len() >= 2 {
            blends.push(Blend { surface, facets: g, tangent_neighbours: tangent });
        }
    }
    blends.sort_by(|a, b| b.facets.len().cmp(&a.facets.len()).then(a.facets.first().cmp(&b.facets.first())));
    blends
}

/// The surface's radius (cone: `f64::INFINITY`, it is never a blend).
fn surface_radius(surface: &CurvedSurface) -> f64 {
    match surface {
        CurvedSurface::Cylinder { radius, .. } | CurvedSurface::Sphere { radius, .. } => *radius,
        CurvedSurface::Torus { minor, .. } => *minor,
        CurvedSurface::Cone { .. } => f64::INFINITY,
    }
}

/// The sharp core: every facet index not covered by any blend — the part with the blends
/// suppressed, as far as facet membership goes.
#[must_use]
pub fn sharp_core(facet_count: usize, blends: &[Blend]) -> Vec<usize> {
    let mut removed = vec![false; facet_count];
    for b in blends {
        for &f in &b.facets {
            removed[f] = true;
        }
    }
    (0..facet_count).filter(|&i| !removed[i]).collect()
}

impl Blend {
    /// The strip's radius: the cylinder's or sphere's radius, the torus's minor radius.
    #[must_use]
    pub fn radius(&self) -> f64 {
        match &self.surface {
            CurvedSurface::Cylinder { radius, .. } | CurvedSurface::Sphere { radius, .. } => *radius,
            CurvedSurface::Torus { minor, .. } => *minor,
            CurvedSurface::Cone { .. } => f64::NAN,
        }
    }
}

/// A one-line summary of `blends` for a refusal reason's detail: how many strips of each kind
/// and radius, all tangent to both neighbours, and the sharp core's facet count.
#[must_use]
pub fn summary(facet_count: usize, blends: &[Blend]) -> String {
    if blends.is_empty() {
        return "no tangent constant-radius blends".to_owned();
    }
    let mut kinds: Vec<String> = Vec::new();
    for b in blends {
        let line = format!("{} r={:.2}", b.surface.kind(), b.radius());
        if !kinds.contains(&line) {
            kinds.push(line);
        }
    }
    format!(
        "{} blend strip(s) tangent to both neighbours ({}); sharp core {} of {} facets",
        blends.len(),
        kinds.join(", "),
        sharp_core(facet_count, blends).len(),
        facet_count
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::facets;
    use crate::synth;

    const TOL: f64 = 0.001;

    /// A box rounded on all twelve edges: each edge is a constant-radius cylinder strip tangent
    /// to the two faces it joins, so blend detection must find the strips and leave the planar
    /// faces as the sharp core.
    #[test]
    fn a_rounded_box_yields_tangent_cylinder_strips_and_a_planar_core() {
        let mesh = synth::rounded_box(20.0, 20.0, 6.0, 2.0, 8, [0.0; 3]);
        let fs = facets(&mesh);
        let blends = classify_blends(&fs, TOL);
        let edge_strips = blends.iter().filter(|b| (b.radius() - 2.0).abs() < 0.2).count();
        assert!(edge_strips >= 4, "a rounded box has at least four edge strips: {edge_strips}");
        for b in &blends {
            // Edge strips are cylinder quarters, corner patches sphere octants.
            assert!(matches!(b.surface, CurvedSurface::Cylinder { .. } | CurvedSurface::Sphere { .. }), "{:?}", b.surface);
            assert!(b.tangent_neighbours.len() >= 2, "tangent to both sides: {:?}", b.tangent_neighbours);
        }
        let core = sharp_core(fs.len(), &blends);
        assert!(core.len() < fs.len());
        // The planar faces survive whole in the core.
        let planar = fs.iter().filter(|f| f.1.iter().any(|c| c.abs() > 0.999)).count();
        assert!(core.len() >= planar, "core {} < planar {}", core.len(), planar);
    }

    /// A plain prism has no tilted facets, hence no blends.
    #[test]
    fn a_plain_box_has_no_blends() {
        let mesh = synth::prism(&[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]], &[], 6.0, [0.0; 3]);
        let fs = facets(&mesh);
        assert!(classify_blends(&fs, TOL).is_empty(), "a plain box has no blends");
        assert_eq!(sharp_core(fs.len(), &[]).len(), fs.len());
    }

    /// A cone's wall is tilted but its radius is not constant: the cone fit must not become a
    /// blend, so nothing is suppressed.
    #[test]
    fn a_cone_is_not_a_blend() {
        // A simple 8-segment cone: apex ring and base ring.
        let mut tris = Vec::new();
        let (n, rings) = (8, 2);
        let mut ring_pts = vec![Vec::new(); rings];
        for (r, ring) in ring_pts.iter_mut().enumerate() {
            let z = r as f64 * 5.0;
            let rad = 8.0 - r as f64 * 4.0;
            for i in 0..n {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                ring.push([rad * a.cos(), rad * a.sin(), z]);
            }
        }
        for i in 0..n {
            let j = (i + 1) % n;
            tris.push([ring_pts[0][i], ring_pts[0][j], ring_pts[1][j]]);
            tris.push([ring_pts[0][i], ring_pts[1][j], ring_pts[1][i]]);
        }
        let mesh = crate::mesh::Mesh::new(tris);
        let fs = facets(&mesh);
        let blends = classify_blends(&fs, TOL);
        assert!(blends.is_empty(), "a cone must not be suppressed as a blend: {blends:?}");
    }

    /// Detection is deterministic and the summary names the strips and the core.
    #[test]
    fn detection_is_deterministic_and_summarised() {
        let mesh = synth::rounded_box(20.0, 20.0, 6.0, 2.0, 8, [0.0; 3]);
        let fs = facets(&mesh);
        let a = classify_blends(&fs, TOL);
        let b = classify_blends(&fs, TOL);
        assert_eq!(a, b);
        let s = summary(fs.len(), &a);
        assert!(s.contains("blend strip"), "{s}");
        assert!(s.contains("sharp core"), "{s}");
    }

    fn rotate(p: [f64; 3], axis: [f64; 3], angle: f64) -> [f64; 3] {
        use crate::mesh::{cross, dot, length};
        let al = length(axis);
        let k = axis.map(|c| c / al);
        let (si, co) = angle.sin_cos();
        let d = dot(p, k);
        let cr = cross(k, p);
        [
            p[0] * co + cr[0] * si + k[0] * d * (1.0 - co),
            p[1] * co + cr[1] * si + k[1] * d * (1.0 - co),
            p[2] * co + cr[2] * si + k[2] * d * (1.0 - co),
        ]
    }

    /// A rotated rounded box keeps its blend strips: the curved partition must not depend on
    /// world-axis normal components (codex review finding).
    #[test]
    fn a_rotated_rounded_box_keeps_its_strips() {
        let mesh = synth::rounded_box(20.0, 20.0, 6.0, 2.0, 8, [0.0; 3]);
        let rotated = crate::mesh::Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| [rotate(t[0], [1.0, 0.0, 0.0], 0.1), rotate(t[1], [1.0, 0.0, 0.0], 0.1), rotate(t[2], [1.0, 0.0, 0.0], 0.1)])
                .map(|t| [rotate(t[0], [0.0, 1.0, 0.0], 0.07), rotate(t[1], [0.0, 1.0, 0.0], 0.07), rotate(t[2], [0.0, 1.0, 0.0], 0.07)])
                .collect(),
        );
        let fs = facets(&rotated);
        let blends = classify_blends(&fs, TOL);
        let strips = blends.iter().filter(|b| (b.radius() - 2.0).abs() < 0.3).count();
        assert!(strips >= 4, "rotated box keeps its edge strips: {strips} of {}", blends.len());
    }

    /// A reversed-winding rounded box (a cavity's rounded edges, normals pointing inward) still
    /// detects its blends: the ideal normal is oriented like the candidate facet (codex review).
    #[test]
    fn a_reversed_winding_cavity_keeps_its_blends() {
        let mesh = synth::rounded_box(20.0, 20.0, 6.0, 2.0, 8, [0.0; 3]);
        let flipped = crate::mesh::Mesh::new(mesh.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect());
        let fs = facets(&flipped);
        let blends = classify_blends(&fs, TOL);
        let strips = blends.iter().filter(|b| (b.radius() - 2.0).abs() < 0.3).count();
        assert!(strips >= 4, "cavity keeps its blends: {strips} of {}", blends.len());
    }
}
