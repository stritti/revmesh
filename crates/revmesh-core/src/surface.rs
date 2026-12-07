//! The surface IR (roadmap 10.4, RM-009): the mesh's facets grouped into bounded surface
//! regions — planes and cylinders — each region referencing exactly the facets it covers, so a
//! consumer can set a region aside or fit it without touching the rest. The legacy recognition
//! path is preserved: nothing here is required by it yet, the IR is built on demand.

use std::collections::HashSet;

use crate::geom2d::P2;
use crate::mesh::{Vec3, cross, dot, length, sub};

/// One facet: its corners and its unit normal.
pub type Facet = ([Vec3; 3], Vec3);

/// A bounded surface region: the kind, its parameters, and the facets it covers (indices into
/// the facet slice the IR was built from).
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceRegion {
    /// A plane region.
    Plane {
        /// The unit normal of the plane.
        normal: Vec3,
        /// `dot(normal, p)` for the plane's points.
        offset: f64,
        /// The facets lying on the plane.
        facets: Vec<usize>,
    },
    /// A cylinder region.
    Cylinder {
        /// The unit axis of the cylinder.
        axis: Vec3,
        /// A point on the axis (the group's mean along it).
        centre: Vec3,
        /// The fitted radius.
        radius: f64,
        /// The facets lying on the cylinder.
        facets: Vec<usize>,
    },
}

impl SurfaceRegion {
    /// The facets this region covers — its bounded reference into the source facet slice.
    #[must_use]
    pub fn facets(&self) -> &[usize] {
        match self {
            SurfaceRegion::Plane { facets, .. } | SurfaceRegion::Cylinder { facets, .. } => facets,
        }
    }
}

/// The surface IR of a facet slice: the bounded regions, planes first (in first-seen order),
/// then cylinders.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceIr {
    /// The bounded surface regions of the mesh.
    pub regions: Vec<SurfaceRegion>,
}

/// Groups `facets` into bounded plane regions: facets on one quantised plane (normal to 1e-3,
/// offset to `16 * tol`) that share a corner. Each group is one region; the quantisation matches
/// the combined pipeline's plane counting, so a coplanar face is one region even when its
/// facets carry export noise below the grid.
#[must_use]
pub fn plane_regions(facets: &[Facet], tol: f64) -> Vec<SurfaceRegion> {
    let quantise = |value: f64, step: f64| (value / step).round() as i64;
    let mut groups: Vec<(Vec3, f64, Vec<usize>)> = Vec::new();
    let mut index: std::collections::HashMap<[i64; 4], usize> = std::collections::HashMap::new();
    for (idx, (tri, normal)) in facets.iter().enumerate() {
        let key =
            [quantise(normal[0], 1e-3), quantise(normal[1], 1e-3), quantise(normal[2], 1e-3), quantise(dot(*normal, tri[0]), 16.0 * tol)];
        let entry = index.entry(key).or_insert_with(|| {
            groups.push((*normal, dot(*normal, tri[0]), Vec::new()));
            groups.len() - 1
        });
        groups[*entry].2.push(idx);
    }
    // Split groups whose members do not share a corner (two disjoint coplanar faces), and fit
    // each connected component's own plane: facets that landed in one quantisation bucket can
    // still sit at different offsets within the grid, and a region must describe its own facets.
    let mut regions = Vec::new();
    for (_, _, members) in groups {
        for component in connected_groups(facets, &members) {
            let mut wsum = 0.0;
            let mut nsum = [0.0; 3];
            let mut csum = [0.0; 3];
            for &idx in &component {
                let (tri, normal) = &facets[idx];
                let w = length(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
                wsum += w;
                for k in 0..3 {
                    nsum[k] += w * normal[k];
                    csum[k] += w * (tri[0][k] + tri[1][k] + tri[2][k]) / 3.0;
                }
            }
            if wsum <= 0.0 {
                continue;
            }
            let normal = [nsum[0] / wsum, nsum[1] / wsum, nsum[2] / wsum];
            let len = length(normal);
            if len <= 0.0 {
                continue;
            }
            let normal = [normal[0] / len, normal[1] / len, normal[2] / len];
            // The offset is measured with the normalized fitted normal over the component's
            // area-weighted centroid: mixing unnormalized normals into the offset would displace
            // the plane far from its facets on large coordinates.
            let centroid = [csum[0] / wsum, csum[1] / wsum, csum[2] / wsum];
            let offset = dot(normal, centroid);
            // Quantisation alone is no geometric validation: every supporting corner must lie
            // on the fitted plane within tol, or the component is no one plane (a folded patch).
            let fits = component.iter().flat_map(|&idx| facets[idx].0.iter()).all(|pt| (dot(normal, *pt) - offset).abs() <= tol);
            if !fits {
                continue;
            }
            regions.push(SurfaceRegion::Plane { normal, offset, facets: component });
        }
    }
    regions
}

/// The maximum number of trial fits spent growing cylinder regions per connected component
/// when the whole-component fit fails (bounded work on dense inputs).
const MAX_CYLINDER_GROWTH_FITS: usize = 4096;

/// Groups `facets` into bounded cylinder regions along the given axes: facets whose normal is
/// perpendicular to an axis (`|n[axis]|` below `parallel`) that share corners and lie on one
/// fitted cylinder. Each connected group with a consistent (centre, radius) is one region.
///
/// # Panics
///
/// Panics when an entry of `axes` is not a unit axis along a coordinate direction.
#[must_use]
pub fn cylinder_regions(facets: &[Facet], axes: &[Vec3], parallel: f64, tol: f64) -> Vec<SurfaceRegion> {
    let mut regions = Vec::new();
    for &axis in axes {
        let axis_idx = axis.iter().position(|&coord| coord.abs() > 0.999).expect("a unit axis");
        let candidates: Vec<usize> = (0..facets.len()).filter(|&idx| facets[idx].1[axis_idx].abs() <= parallel).collect();
        for mut group in connected_groups(facets, &candidates) {
            // Deterministic seed order: identical input must spend the trial-fit budget the same
            // way every run (hash-map iteration order must not leak into the geometry).
            group.sort_unstable();
            // The common case first: one exact cylinder fits the whole component in a single
            // O(n) fit. Only when that fails (a perimeter mixing arcs and straight walls) do we
            // grow fit-consistent subsets from each seed — under a bounded number of trial fits,
            // so dense inputs cannot monopolize the run.
            if let Some((centre, radius)) = fit_cylinder(facets, &group, axis_idx, tol) {
                regions.push(SurfaceRegion::Cylinder { axis, centre, radius, facets: group });
                continue;
            }
            let at = corner_incidence(facets, &group);
            let mut claimed: HashSet<usize> = HashSet::new();
            let mut fits_left = MAX_CYLINDER_GROWTH_FITS;
            for &seed in &group {
                if claimed.contains(&seed) {
                    continue;
                }
                let mut members = vec![seed];
                let mut member_set: HashSet<usize> = HashSet::from([seed]);
                let mut queue = vec![seed];
                while let Some(cur) = queue.pop() {
                    for nb in neighbours(&at, facets, cur) {
                        if claimed.contains(&nb) || member_set.contains(&nb) {
                            continue;
                        }
                        if fits_left == 0 {
                            break;
                        }
                        fits_left -= 1;
                        let mut trial = members.clone();
                        trial.push(nb);
                        if fit_cylinder(facets, &trial, axis_idx, tol).is_some() {
                            members.push(nb);
                            member_set.insert(nb);
                            queue.push(nb);
                        }
                    }
                }
                if let Some((centre, radius)) = fit_cylinder(facets, &members, axis_idx, tol) {
                    claimed.extend(members.iter().copied());
                    regions.push(SurfaceRegion::Cylinder { axis, centre, radius, facets: members });
                }
            }
        }
    }
    regions
}

/// The bounded surface IR: planes first, then cylinders along the three coordinate axes.
#[must_use]
pub fn segment(facets: &[Facet], tol: f64) -> SurfaceIr {
    let mut regions = plane_regions(facets, tol);
    regions.extend(cylinder_regions(facets, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 0.01, tol));
    SurfaceIr { regions }
}

/// The quantised corner key of a point.
fn corner_key(pt: Vec3) -> [i64; 3] {
    [((pt[0] * 1e6).round()) as i64, ((pt[1] * 1e6).round()) as i64, ((pt[2] * 1e6).round()) as i64]
}

/// The corner-to-facet incidences of `members`: every facet at a corner, not only the first-seen
/// one, so a planar facet that growth rejects cannot hide the cylinder facet sharing the corner
/// behind it. The lists are sorted, so traversal never depends on hash-map order. The incidences
/// are kept as corner → facets (linear storage); no facet → facet clique is materialised, which a
/// high-valence fan corner (thousands of facets through one centre) would otherwise blow up.
fn corner_incidence(facets: &[Facet], members: &[usize]) -> std::collections::HashMap<[i64; 3], Vec<usize>> {
    let mut at: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for &idx in members {
        for pt in &facets[idx].0 {
            at.entry(corner_key(*pt)).or_default().push(idx);
        }
    }
    for ids in at.values_mut() {
        ids.sort_unstable();
        ids.dedup();
    }
    at
}

/// The facets sharing a corner with `idx`, in sorted order (deduplicated across its three
/// corners). Traversed straight from the corner incidences, without building all pairs.
fn neighbours(at: &std::collections::HashMap<[i64; 3], Vec<usize>>, facets: &[Facet], idx: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for pt in &facets[idx].0 {
        if let Some(ids) = at.get(&corner_key(*pt)) {
            for &id in ids {
                if id != idx && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    out.sort_unstable();
    out
}

/// The connected components of `members`: facets sharing a corner key. Each component is sorted,
/// so the regions built from it do not depend on traversal order.
fn connected_groups(facets: &[Facet], members: &[usize]) -> Vec<Vec<usize>> {
    let at = corner_incidence(facets, members);
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    for &idx in members {
        if seen.contains(&idx) {
            continue;
        }
        let mut group = Vec::new();
        let mut stack = vec![idx];
        seen.insert(idx);
        while let Some(next) = stack.pop() {
            group.push(next);
            for neighbour in neighbours(&at, facets, next) {
                if seen.insert(neighbour) {
                    stack.push(neighbour);
                }
            }
        }
        group.sort_unstable();
        groups.push(group);
    }
    groups
}

/// The (centre, radius) of the cylinder along axis index `axis_idx` through the group, if every
/// facet's corners lie on it within `tol` and its planes hug the shell; `centre` is on the axis
/// at the group's mean along it.
fn fit_cylinder(facets: &[Facet], group: &[usize], axis_idx: usize, tol: f64) -> Option<(Vec3, f64)> {
    let u = (axis_idx + 1) % 3;
    let v = (axis_idx + 2) % 3;
    let pts: Vec<P2> = group.iter().flat_map(|&idx| facets[idx].0.iter().map(|pt| [pt[u], pt[v]])).collect();
    // Kåsa algebraic circle fit: minimise Σ(x² + y² + D·x + E·y + F)², solved as
    // [sxx sxy sx; sxy syy sy; sx sy n] [D E F] = [−sxz −syz −sz], then
    // centre = (−D/2, −E/2) and r² = (D² + E²)/4 − F.
    // Centre the samples at their mean first: the uncentred normal equations lose the
    // cancellation-prone low bits on walls far from the origin (e.g. translated by 1000 mm),
    // which would reject otherwise exact cylinders.
    let count = pts.len() as f64;
    let mx: f64 = pts.iter().map(|pt| pt[0]).sum::<f64>() / count;
    let my: f64 = pts.iter().map(|pt| pt[1]).sum::<f64>() / count;
    // Normalize to unit scale: the determinant cutoff is absolute, so a small angular span
    // (fine tessellation) would otherwise read as singular even for an exact cylinder.
    let scale = pts.iter().map(|pt| (pt[0] - mx).hypot(pt[1] - my)).fold(0.0_f64, f64::max);
    if scale <= 0.0 {
        return None;
    }
    let cx = |pt: P2| [(pt[0] - mx) / scale, (pt[1] - my) / scale];
    let sxx: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[0] * c[0]
        })
        .sum();
    let syy: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[1] * c[1]
        })
        .sum();
    let sxy: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[0] * c[1]
        })
        .sum();
    let sx: f64 = pts.iter().map(|pt| cx(*pt)[0]).sum();
    let sy: f64 = pts.iter().map(|pt| cx(*pt)[1]).sum();
    let sz: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[0] * c[0] + c[1] * c[1]
        })
        .sum();
    let sxz: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[0] * (c[0] * c[0] + c[1] * c[1])
        })
        .sum();
    let syz: f64 = pts
        .iter()
        .map(|pt| {
            let c = cx(*pt);
            c[1] * (c[0] * c[0] + c[1] * c[1])
        })
        .sum();
    let sys = [[sxx, sxy, sx, -sxz], [sxy, syy, sy, -syz], [sx, sy, count, -sz]];
    let ([coef_d, coef_e], coef_f) = solve3(sys)?;
    let centre2d = [mx + scale * (-coef_d / 2.0), my + scale * (-coef_e / 2.0)];
    let radius2 = scale * scale * ((coef_d * coef_d + coef_e * coef_e) / 4.0 - coef_f);
    if radius2 <= 0.0 {
        return None;
    }
    let radius = radius2.sqrt();
    let on = pts.iter().all(|pt| ((pt[0] - centre2d[0]).hypot(pt[1] - centre2d[1]) - radius).abs() <= tol);
    if !on {
        return None;
    }
    // The facet planes must hug the shell: a true cylindrical wall's chords stay within the
    // sagitta of a reasonably faceted circle (≥ 6 segments), while e.g. the four side faces of
    // a box — whose corners also lie on one circle — cut far deeper and are rejected.
    let chord_min = group
        .iter()
        .flat_map(|&idx| {
            let tri: Vec<P2> = facets[idx].0.iter().map(|pt| [pt[u], pt[v]]).collect();
            (0..3).map(move |edge| dist_point_segment(centre2d, tri[edge], tri[(edge + 1) % 3]))
        })
        .fold(f64::INFINITY, f64::min);
    if chord_min < radius - (tol + 0.15 * radius) {
        return None;
    }
    let mut centre = [0.0; 3];
    centre[u] = centre2d[0];
    centre[v] = centre2d[1];
    centre[axis_idx] = group.iter().flat_map(|&idx| facets[idx].0.iter().map(|pt| pt[axis_idx])).sum::<f64>() / (group.len() as f64 * 3.0);
    Some((centre, radius))
}

/// The distance from `pt` to the segment `a`–`b` in 2D.
fn dist_point_segment(pt: P2, a: P2, b: P2) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [pt[0] - a[0], pt[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 <= 0.0 { 0.0 } else { (ap[0] * ab[0] + ap[1] * ab[1]) / len2 };
    let t = t.clamp(0.0, 1.0);
    (ap[0] - t * ab[0]).hypot(ap[1] - t * ab[1])
}

/// Solves a 3x3 system by Cramer's rule; `None` when singular.
fn solve3(sys: [[f64; 4]; 3]) -> Option<([f64; 2], f64)> {
    let det = |mat: [[f64; 3]; 3]| {
        mat[0][0] * (mat[1][1] * mat[2][2] - mat[1][2] * mat[2][1]) - mat[0][1] * (mat[1][0] * mat[2][2] - mat[1][2] * mat[2][0])
            + mat[0][2] * (mat[1][0] * mat[2][1] - mat[1][1] * mat[2][0])
    };
    let base = [[sys[0][0], sys[0][1], sys[0][2]], [sys[1][0], sys[1][1], sys[1][2]], [sys[2][0], sys[2][1], sys[2][2]]];
    let det_base = det(base);
    if det_base.abs() < 1e-12 {
        return None;
    }
    let mut col_x = base;
    let mut col_y = base;
    let mut col_z = base;
    for row in 0..3 {
        col_x[row][0] = sys[row][3];
        col_y[row][1] = sys[row][3];
        col_z[row][2] = sys[row][3];
    }
    Some(([det(col_x) / det_base, det(col_y) / det_base], det(col_z) / det_base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Mesh, cross, length, sub};
    use crate::synth;

    fn circle(cx: f64, cy: f64, radius: f64) -> Vec<P2> {
        (0..24)
            .map(|idx| {
                let angle = 2.0 * std::f64::consts::PI * f64::from(idx) / 24.0;
                [cx + radius * angle.cos(), cy + radius * angle.sin()]
            })
            .collect()
    }

    fn facets_of(mesh: &Mesh) -> Vec<Facet> {
        mesh.triangles
            .iter()
            .map(|tri| {
                let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
                let len = length(normal);
                (*tri, normal.map(|coord| coord / len))
            })
            .collect()
    }

    #[test]
    fn a_box_is_six_bounded_plane_regions() {
        let mesh = synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]], &[], 5.0, [0.0; 3]);
        let ir = segment(&facets_of(&mesh), 0.01);
        let planes: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Plane { .. })).collect();
        assert_eq!(planes.len(), 6, "{ir:?}");
        let total: usize = planes.iter().map(|r| r.facets().len()).sum();
        assert_eq!(total, mesh.triangles.len(), "every facet is in exactly one plane region");
    }

    #[test]
    fn a_cylindrical_bore_is_one_bounded_cylinder_region() {
        let mesh = synth::prism(
            &[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]],
            &[synth::faceted_polygon(&circle(15.0, 15.0, 5.0), &[], &[], 24)],
            8.0,
            [0.0; 3],
        );
        let facets = facets_of(&mesh);
        let ir = segment(&facets, 0.01);
        let cylinders: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).collect();
        assert_eq!(cylinders.len(), 1, "{ir:?}");
        let SurfaceRegion::Cylinder { radius, facets: cyl_facets, .. } = &cylinders[0] else { unreachable!() };
        assert!((*radius - 5.0).abs() < 0.05, "radius {radius}");
        assert!(!cyl_facets.is_empty() && cyl_facets.iter().all(|&idx| idx < facets.len()), "bounded facet reference");
    }

    #[test]
    fn a_plain_box_has_no_cylinder_regions() {
        // The four side faces of a box have their corners on one circle, but their chords cut
        // far deeper than a real cylindrical wall's sagitta, so no cylinder may be reported.
        let mesh = synth::prism(&[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]], &[], 8.0, [0.0; 3]);
        let ir = segment(&facets_of(&mesh), 0.01);
        assert!(ir.regions.iter().all(|r| matches!(r, SurfaceRegion::Plane { .. })), "{ir:?}");
    }

    #[test]
    fn disjoint_coplanar_faces_are_separate_regions() {
        // two boxes side by side: their top faces are coplanar but share no corner
        let mkbox = |dx: f64| synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [dx, 0.0, 0.0]);
        let mut mesh = mkbox(0.0);
        mesh.triangles.extend(mkbox(20.0).triangles);
        let ir = segment(&facets_of(&mesh), 0.01);
        let tops: Vec<_> =
            ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Plane { normal, .. } if (normal[2] - 1.0).abs() < 1e-3)).collect();
        assert_eq!(tops.len(), 2, "two disjoint coplanar tops: {ir:?}");
    }
    /// A cylinder translated far from the origin is still fitted: the circle fit centres its
    /// samples first, so world placement does not cancel away the exact wall.
    #[test]
    fn a_cylinder_translated_from_the_origin_is_still_fitted() {
        let mesh = synth::prism(
            &[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]],
            &[synth::faceted_polygon(&circle(15.0, 15.0, 5.0), &[], &[], 24)],
            8.0,
            [0.0; 3],
        );
        let shifted = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0] + 1000.0, p[1] + 1000.0, p[2]])).collect());
        for m in [&mesh, &shifted] {
            let ir = segment(&facets_of(m), 0.001);
            let cylinders: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).collect();
            assert_eq!(cylinders.len(), 1, "one cylinder even translated: {ir:?}");
            let SurfaceRegion::Cylinder { radius, .. } = &cylinders[0] else { unreachable!() };
            assert!((*radius - 5.0).abs() < 0.05, "radius {radius}");
        }
    }

    /// Facets in one quantisation bucket but at different offsets form separate components,
    /// and each region reports its own plane: two disjoint horizontal triangles at z = 1.0 and
    /// z = 1.02 (tol 0.01) must not share the first one's offset.
    #[test]
    fn each_connected_component_reports_its_own_plane_offset() {
        let t1 = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]];
        let t2 = [[5.0, 5.0, 1.02], [6.0, 5.0, 1.02], [5.0, 6.0, 1.02]];
        let facets = vec![(t1, [0.0, 0.0, 1.0]), (t2, [0.0, 0.0, 1.0])];
        let regions = plane_regions(&facets, 0.01);
        assert_eq!(regions.len(), 2, "{regions:?}");
        let offsets: Vec<f64> = regions
            .iter()
            .map(|r| match r {
                SurfaceRegion::Plane { offset, .. } => *offset,
                SurfaceRegion::Cylinder { .. } => unreachable!(),
            })
            .collect();
        assert!(offsets.iter().any(|o| (o - 1.0).abs() <= 0.01), "{offsets:?}");
        assert!(offsets.iter().any(|o| (o - 1.02).abs() <= 0.01), "each component's own offset: {offsets:?}");
    }
    /// A noisy patch far from the origin reports the plane through its own centroid: normals
    /// within one quantisation bucket are averaged and normalized, and the offset is measured
    /// with that normalized normal — not mixed with the raw normals.
    #[test]
    fn a_translated_noisy_patch_reports_its_own_plane() {
        let z = 1_000_000.0;
        let tilt = 0.0004_f64;
        let nz = (1.0 - tilt * tilt).sqrt();
        // two equal-area triangles sharing an edge at z, tilted by ±0.0004 about the shared edge
        let t1 = [[0.0, 0.0, z], [10.0, 0.0, z], [0.0, 10.0, z - tilt]];
        let t2 = [[10.0, 0.0, z], [10.0, 10.0, z - tilt], [0.0, 10.0, z - tilt]];
        let facets = vec![(t1, [tilt, 0.0, nz]), (t2, [-tilt, 0.0, nz])];
        let regions = plane_regions(&facets, 0.001);
        assert_eq!(regions.len(), 1, "{regions:?}");
        let SurfaceRegion::Plane { normal, offset, .. } = &regions[0] else { unreachable!() };
        assert!((normal[2] - 1.0).abs() < 1e-3, "normal {normal:?}");
        assert!((offset - z).abs() < 0.01, "offset {offset} near {z}"); // 999999.92 would be wrong
    }
    /// A folded patch is no one plane: connected facets in one quantisation bucket whose
    /// supporting corners exceed the fitted plane by more than tol are rejected, not reported
    /// as a plane (quantisation is no geometric validation).
    #[test]
    fn a_folded_patch_beyond_tolerance_is_no_plane_region() {
        let t1 = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 100.0, -0.04]];
        let t2 = [[100.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, -100.0, -0.04]];
        let facets = facets_of(&Mesh::new(vec![t1, t2]));
        let regions = plane_regions(&facets, 0.001);
        assert!(regions.is_empty(), "a folded patch is not one plane: {regions:?}");
    }

    /// A D-shaped extrusion (semicircular arc closed by a straight wall) still yields its
    /// cylinder region: the arc's facets and the straight wall are one connected component,
    /// but the fit-consistent partition keeps the arc's support.
    #[test]
    fn an_arc_wall_in_a_mixed_perimeter_keeps_its_cylinder_region() {
        use crate::recognize::ArcSide;
        let arc = ArcSide { centre: [0.0, 0.0], r: 5.0, cw: false };
        let outline = synth::faceted_polygon(&[[-5.0, 0.0], [5.0, 0.0]], &[Some(arc), None], &[], 12);
        let mesh = synth::prism(&outline, &[], 8.0, [0.0; 3]);
        let ir = segment(&facets_of(&mesh), 0.001);
        let cylinders: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).collect();
        assert_eq!(cylinders.len(), 1, "the arc wall is one cylinder despite the straight wall: {ir:?}");
        let SurfaceRegion::Cylinder { radius, .. } = &cylinders[0] else { unreachable!() };
        assert!((*radius - 5.0).abs() < 0.05, "radius {radius}");
    }
    /// A finely tessellated cylindrical wall (4096 segments) is still fitted: the circle fit
    /// normalizes its samples to unit scale, so the small angular span of the seed patches does
    /// not read as a singular system.
    #[test]
    fn a_finely_tessellated_cylinder_is_still_fitted() {
        let fine = |segments: usize| -> Vec<P2> {
            (0..segments)
                .map(|idx| {
                    let angle = 2.0 * std::f64::consts::PI * idx as f64 / segments as f64;
                    [15.0 + 5.0 * angle.cos(), 15.0 + 5.0 * angle.sin()]
                })
                .collect()
        };
        for segments in [24, 2000, 4096] {
            let mesh = synth::prism(&[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]], &[fine(segments)], 8.0, [0.0; 3]);
            let ir = segment(&facets_of(&mesh), 0.001);
            let cylinders: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).collect();
            assert_eq!(cylinders.len(), 1, "one cylinder at {segments} segments: {ir:?}");
            let SurfaceRegion::Cylinder { radius, .. } = &cylinders[0] else { unreachable!() };
            assert!((*radius - 5.0).abs() < 0.05, "radius {radius} at {segments} segments");
        }
    }
    /// Corner connectivity keeps every facet sharing a corner, not just the first-seen one:
    /// rotating the facet list must not change the cylinder's membership (a rejected planar
    /// neighbour must not hide the curved facet behind the same corner).
    #[test]
    fn cylinder_growth_survives_facet_rotation() {
        use crate::recognize::ArcSide;
        let arc = ArcSide { centre: [0.0, 0.0], r: 5.0, cw: false };
        let outline = synth::faceted_polygon(&[[-5.0, 0.0], [5.0, 0.0]], &[Some(arc), None], &[], 12);
        let mesh = synth::prism(&outline, &[], 8.0, [0.0; 3]);
        let facets = facets_of(&mesh);
        let base = cylinder_regions(&facets, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
        let covered = |regions: &[SurfaceRegion]| -> usize {
            regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).map(|r| r.facets().len()).sum()
        };
        let base_count = covered(&base);
        assert!(base_count > 0, "{base:?}");
        for rot in [1, 23] {
            let mut rotated = facets.clone();
            rotated.rotate_left(rot);
            let regions = cylinder_regions(&rotated, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
            assert_eq!(covered(&regions), base_count, "rotation by {rot} must not change membership");
        }
    }

    /// Identical input gives identical cylinder support on every run: the growth traversal reads
    /// only sorted corner incidences and sorted neighbour lists, never hash-map order.
    #[test]
    fn cylinder_growth_is_deterministic_on_identical_input() {
        use crate::recognize::ArcSide;
        let arc = ArcSide { centre: [0.0, 0.0], r: 5.0, cw: false };
        let outline = synth::faceted_polygon(&[[-5.0, 0.0], [5.0, 0.0]], &[Some(arc), None], &[], 64);
        let mesh = synth::prism(&outline, &[], 8.0, [0.0; 3]);
        let facets = facets_of(&mesh);
        let first = cylinder_regions(&facets, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
        for _ in 0..8 {
            let again = cylinder_regions(&facets, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
            assert_eq!(first, again, "identical input must give identical regions");
        }
    }
}
