//! The surface IR (roadmap 10.4, RM-009): the mesh's facets grouped into bounded surface
//! regions — planes and cylinders — each region referencing exactly the facets it covers, so a
//! consumer can set a region aside or fit it without touching the rest. The legacy recognition
//! path is preserved: nothing here is required by it yet, the IR is built on demand.

use std::collections::HashSet;

use crate::geom2d::P2;
use crate::mesh::{Vec3, cross, dot, length, sub};

/// One facet: its corners and its unit normal.
pub type Facet = ([Vec3; 3], Vec3);

/// The facets of `mesh`: each triangle with its unit normal (indices match `mesh.triangles`).
#[must_use]
pub fn facets(mesh: &crate::mesh::Mesh) -> Vec<Facet> {
    mesh.triangles
        .iter()
        .map(|tri| {
            let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
            let len = length(normal);
            (*tri, normal.map(|coord| coord / len))
        })
        .collect()
}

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

/// One region's adjacency (RM-015): the regions it shares a boundary with and how many boundary
/// corners the shared boundary has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionAdjacency {
    /// The region's index into [`SurfaceIr::regions`].
    pub region: usize,
    /// The neighbouring regions (sorted indices), sharing at least one boundary edge.
    pub neighbours: Vec<usize>,
    /// Corners on the boundary edges shared with each neighbour, in the same order as `neighbours`.
    pub boundary_corners: Vec<usize>,
}

/// The adjacency of a surface IR: per-region neighbours over shared boundary corners, and the
/// region components connected through them (disconnected components explicit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceAdjacency {
    /// Per-region adjacency, in region order.
    pub regions: Vec<RegionAdjacency>,
    /// The connected components of regions, each sorted; a multi-body or disconnected-surface
    /// mesh has more than one.
    pub components: Vec<Vec<usize>>,
}

/// The adjacency of `ir`: two regions are neighbours when facets of one share a quantised boundary
/// edge with facets of the other — regions that only meet at a corner are not adjacent. The
/// oriented boundary between neighbours is that shared edge set. Components union regions across
/// shared boundaries (union-find, deterministic order).
#[must_use]
pub fn adjacency(ir: &SurfaceIr, facets: &[Facet]) -> SurfaceAdjacency {
    use std::collections::{BTreeSet, HashMap};
    // edge (ordered corner-key pair) -> the regions whose facets have that edge
    let mut at: HashMap<([i64; 3], [i64; 3]), Vec<usize>> = HashMap::new();
    for (ri, region) in ir.regions.iter().enumerate() {
        for &f in region.facets() {
            let pts = &facets[f].0;
            for e in 0..3 {
                let (p, q) = (corner_key(pts[e]), corner_key(pts[(e + 1) % 3]));
                let key = if p <= q { (p, q) } else { (q, p) };
                let entry = at.entry(key).or_default();
                if !entry.contains(&ri) {
                    entry.push(ri);
                }
            }
        }
    }
    let mut regions: Vec<RegionAdjacency> = ir
        .regions
        .iter()
        .enumerate()
        .map(|(ri, _)| RegionAdjacency { region: ri, neighbours: Vec::new(), boundary_corners: Vec::new() })
        .collect();
    // edge -> (region, region) pairs sharing it; per pair, the corners on the shared edges
    let mut pair_corners: HashMap<(usize, usize), BTreeSet<[i64; 3]>> = HashMap::new();
    for (key, ids) in &at {
        for a in 0..ids.len() {
            for b in (a + 1)..ids.len() {
                let (x, y) = if ids[a] < ids[b] { (ids[a], ids[b]) } else { (ids[b], ids[a]) };
                let corners = pair_corners.entry((x, y)).or_default();
                corners.insert(key.0);
                corners.insert(key.1);
            }
        }
    }
    for (&(x, y), corners) in &pair_corners {
        let n = corners.len();
        regions[x].neighbours.push(y);
        regions[x].boundary_corners.push(n);
        regions[y].neighbours.push(x);
        regions[y].boundary_corners.push(n);
    }
    for r in &mut regions {
        let mut order: Vec<usize> = (0..r.neighbours.len()).collect();
        order.sort_by_key(|&i| r.neighbours[i]);
        r.neighbours = order.iter().map(|&i| r.neighbours[i]).collect();
        r.boundary_corners = order.iter().map(|&i| r.boundary_corners[i]).collect();
    }
    // components over the region graph
    let mut parent: Vec<usize> = (0..ir.regions.len()).collect();
    for r in &regions {
        for &n in &r.neighbours {
            let (ra, rb) = (find(&mut parent, r.region), find(&mut parent, n));
            if ra != rb {
                parent[ra] = rb;
            }
        }
    }
    let mut by_root: HashMap<usize, Vec<usize>> = HashMap::new();
    for ri in 0..ir.regions.len() {
        by_root.entry(find(&mut parent, ri)).or_default().push(ri);
    }
    let mut components: Vec<Vec<usize>> = by_root.into_values().collect();
    for c in &mut components {
        c.sort_unstable();
    }
    components.sort_by_key(|c| c[0]);
    SurfaceAdjacency { regions, components }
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

/// The whole cylinders along world axis `axis_idx`: each connected group of facets whose
/// normal is perpendicular to it (`|n[axis]|` at most `parallel`) that one cylinder fits as a
/// whole, with that cylinder — [`cylinder_regions`]' single-fit path only, so a group mixing
/// arcs and straight walls costs one fit instead of a bounded growth search.
pub(crate) fn whole_cylinders(facets: &[Facet], axis_idx: usize, parallel: f64, tol: f64) -> Vec<(Vec3, f64, Vec<usize>)> {
    let candidates: Vec<usize> = (0..facets.len()).filter(|&idx| facets[idx].1[axis_idx].abs() <= parallel).collect();
    let mut found = Vec::new();
    for mut group in connected_groups(facets, &candidates) {
        group.sort_unstable();
        if let Some((centre, radius)) = fit_cylinder(facets, &group, axis_idx, tol) {
            found.push((centre, radius, group));
            continue;
        }
        // A wall with a few facets of something else on it (a blend's facets nearly parallel
        // to the axis where it runs into the wall): the rough cylinder through all, the facets
        // on it, and those fitted exactly — twice, as the rough fit tightens.
        let (u, v) = ((axis_idx + 1) % 3, (axis_idx + 2) % 3);
        let mut kept = group;
        for _ in 0..2 {
            let Some((centre, radius)) = fit_cylinder(facets, &kept, axis_idx, f64::MAX) else { break };
            let off = |pt: &Vec3| ((pt[u] - centre[u]).hypot(pt[v] - centre[v]) - radius).abs();
            let worst = kept.iter().flat_map(|&i| facets[i].0.iter().map(off)).fold(0.0, f64::max);
            let cut = (worst / 4.0).max(tol);
            kept.retain(|&i| facets[i].0.iter().all(|pt| off(pt) <= cut));
            if kept.len() < 6 {
                break;
            }
        }
        if kept.len() >= 6
            && let Some((centre, radius)) = fit_cylinder(facets, &kept, axis_idx, tol)
        {
            found.push((centre, radius, kept));
        }
    }
    found
}

/// The bounded surface IR: planes first, then cylinders along the three coordinate axes.
#[must_use]
pub fn segment(facets: &[Facet], tol: f64) -> SurfaceIr {
    let mut regions = plane_regions(facets, tol);
    regions.extend(cylinder_regions(facets, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 0.01, tol));
    SurfaceIr { regions }
}

/// The quantised corner key of a point.
pub(crate) fn corner_key(pt: Vec3) -> [i64; 3] {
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
    let mut seen: HashSet<usize> = HashSet::new();
    let mut out: Vec<usize> = Vec::new();
    for pt in &facets[idx].0 {
        if let Some(ids) = at.get(&corner_key(*pt)) {
            for &id in ids {
                if id != idx && seen.insert(id) {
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
/// Union-find root with path compression, for the corner-incidence components.
fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

/// The corner-connected components of `members`. When `min_normal_dot` is set, facets whose
/// normals disagree beyond it — a sharp surface boundary, e.g. a planar cap meeting a curved
/// wall at 90° — are not unioned across the shared corner, so each side stays its own component.
pub(crate) fn corner_groups(facets: &[Facet], members: &[usize], min_normal_dot: Option<f64>) -> Vec<Vec<usize>> {
    // Union-find over the corner incidences: each corner's list is walked once, so a high-valence
    // fan corner (thousands of facets through one apex) costs linear incidence work, not a
    // per-facet neighbour scan. The parent array is sized to the component's own members, not the
    // whole facet slice: per-bucket calls must not each initialize one entry per mesh facet.
    let at = corner_incidence(facets, members);
    let local: std::collections::HashMap<usize, usize> = members.iter().enumerate().map(|(li, &idx)| (idx, li)).collect();
    let mut parent: Vec<usize> = (0..members.len()).collect();
    for ids in at.values() {
        // Anchor representatives per corner: a facet joins the first anchor whose normal agrees
        // with its own, so a sharp neighbour cannot hide a smooth one behind the same corner.
        let mut anchors: Vec<usize> = Vec::new();
        for &idx in ids {
            match anchors.iter().find(|&&a| min_normal_dot.is_none_or(|m| dot(facets[a].1, facets[idx].1) > m)) {
                Some(&a) => {
                    let (ra, rb) = (find(&mut parent, local[&a]), find(&mut parent, local[&idx]));
                    if ra != rb {
                        parent[ra] = rb;
                    }
                }
                None => anchors.push(idx),
            }
        }
    }
    let mut by_root: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for (li, &idx) in members.iter().enumerate() {
        let root = find(&mut parent, li);
        by_root.entry(root).or_default().push(idx);
    }
    let mut groups: Vec<Vec<usize>> = by_root.into_values().collect();
    for group in &mut groups {
        group.sort_unstable();
    }
    groups.sort_by_key(|g| g[0]);
    groups
}

fn connected_groups(facets: &[Facet], members: &[usize]) -> Vec<Vec<usize>> {
    corner_groups(facets, members, None)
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

/// A surface of revolution found among the tilted facets (RM-019): every facet's normal line
/// meets one axis, so the part is a profile revolved about it (a shaft, a knob). At the pinned
/// design format there is no revolve feature, so like [`CurvedSurface`] it is reported, not
/// converted.
#[derive(Debug, Clone, PartialEq)]
pub struct RevolvedSurface {
    /// The unit axis of revolution.
    pub axis: Vec3,
    /// A point on the axis.
    pub base: Vec3,
}

impl RevolvedSurface {
    /// The reason argument `kind`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        "revolve"
    }

    /// The reason argument `detail`: the axis as a direction.
    #[must_use]
    pub fn detail(&self) -> String {
        format!("axis ({:.3}, {:.3}, {:.3})", self.axis[0], self.axis[1], self.axis[2])
    }
}

/// Cyclic Jacobi eigenvalue decomposition of a small symmetric matrix; returns (eigenvalues,
/// eigenvectors as columns).
#[allow(clippy::many_single_char_names)] // the matrix a, its size n, indices r/c/k
#[allow(clippy::needless_range_loop)] // indexed by the elimination column
pub(crate) fn jacobi_n(mut a: Vec<Vec<f64>>) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a.len();
    let mut v: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect()).collect();
    for _ in 0..100 {
        let mut big = 0.0;
        let (mut p, mut q) = (0, 1);
        for r in 0..n {
            for c in (r + 1)..n {
                if a[r][c].abs() > big {
                    big = a[r][c].abs();
                    p = r;
                    q = c;
                }
            }
        }
        if big < 1e-15 {
            break;
        }
        let theta = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
        let (cs, sn) = (theta.cos(), theta.sin());
        for k in 0..n {
            let (akp, akq) = (a[k][p], a[k][q]);
            a[k][p] = cs * akp - sn * akq;
            a[k][q] = sn * akp + cs * akq;
        }
        for k in 0..n {
            let (apk, aqk) = (a[p][k], a[q][k]);
            a[p][k] = cs * apk - sn * aqk;
            a[q][k] = sn * apk + cs * aqk;
        }
        for k in 0..n {
            let (vkp, vkq) = (v[k][p], v[k][q]);
            v[k][p] = cs * vkp - sn * vkq;
            v[k][q] = sn * vkp + cs * vkq;
        }
    }
    ((0..n).map(|i| a[i][i]).collect(), v)
}

/// Whether `facets` form a surface of revolution about one axis (RM-019). Every facet's normal
/// line meets the axis, so the axis is the line intersecting all normal lines — fitted in Plücker
/// coordinates: a line `(a, m = b × a)` intersects the normal line `(n_i, m_i = c_i × n_i)` iff
/// `a·m_i + n_i·m = 0`, so the axis is the smallest eigenvector of the 6×6 scatter matrix of
/// `(n_i, m_i)`. Then every facet's normal line must meet the fitted axis within `atol` — checked
/// per facet, not assumed. A cylinder or cone passes too; callers try the more specific fits first.
#[must_use]
#[allow(clippy::many_single_char_names)] // Plücker coordinates (n, m) and the axis (a, m), as in the geometry
pub fn classify_revolve(facets: &[Facet], tol: f64) -> Option<RevolvedSurface> {
    if facets.len() < 6 {
        return None;
    }
    // Normalize coordinates by the part's extent so the scatter's dimensionless normals and its
    // coordinate-dependent moments weigh equally whatever the part's size; the tolerance and
    // the triangulation allowance scale back to world units below.
    let s = facets.iter().flat_map(|(t, _)| t.iter()).map(|c| length(*c)).fold(0.0, f64::max);
    if !(s.is_finite() && s > 1e-12) {
        return None;
    }
    let scaled: Vec<Facet> = facets.iter().map(|(t, n)| ([t[0].map(|c| c / s), t[1].map(|c| c / s), t[2].map(|c| c / s)], *n)).collect();
    let facets = &scaled[..];
    let atol = 4.0 * tol / s;
    let mut m = vec![vec![0.0; 6]; 6];
    for (t, n) in facets {
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let mi = cross(c, *n);
        let l: [f64; 6] = [n[0], n[1], n[2], mi[0], mi[1], mi[2]];
        for r in 0..6 {
            for c2 in 0..6 {
                m[r][c2] += l[r] * l[c2];
            }
        }
    }
    let (vals, vecs) = jacobi_n(m);
    let k = (0..6).min_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap_or(0);
    // The scatter rows are (n_i, m_i) and the axis (a, m) satisfies n_i·m + m_i·a = 0, so the
    // smallest eigenvector decodes as (moment, axis) — moment in the first three components.
    let raw: Vec3 = [vecs[3][k], vecs[4][k], vecs[5][k]];
    let len = length(raw);
    if len < 1e-9 {
        return None;
    }
    let axis = raw.map(|c| c / len);
    let mv: Vec3 = [vecs[0][k], vecs[1][k], vecs[2][k]].map(|c| c / len);
    let base_point = cross(axis, mv);
    for (t, n) in facets {
        let c: Vec3 = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let cr = cross(axis, *n);
        let denom = length(cr);
        if denom < 1e-9 {
            continue; // normal parallel to the axis (a flat cap): no constraint
        }
        let dist = dot(sub(c, base_point), cr).abs() / denom;
        // A triangulated revolve's facet normal line misses the true axis by an amount that
        // grows with the panel's angular width, so allow 6 % of the facet's longest edge on
        // top of the strict tolerance (verified in normalized units: a 64-segment lathe has
        // miss/h ≈ 0.03–0.04, boxes ≈ 0.08–0.14, so 0.06 separates them at tol = 0.001).
        let h = length(sub(t[0], t[1])).max(length(sub(t[1], t[2]))).max(length(sub(t[2], t[0])));
        if dist > atol + 0.06 * h {
            return None;
        }
    }
    Some(RevolvedSurface { axis, base: base_point.map(|c| c * s) })
}

/// A general curved surface found among the tilted facets — facets whose normal is tilted to
/// every coordinate axis, which no axis-aligned extrusion's side can be (roadmap 10.4, RM-017).
/// At the pinned design format such a surface cannot be written, so it is reported, not
/// converted: the refusal reason says what the surface is.
#[derive(Debug, Clone, PartialEq)]
pub enum CurvedSurface {
    /// A cylinder of any axis.
    Cylinder {
        /// The unit axis.
        axis: Vec3,
        /// A point on the axis.
        centre: Vec3,
        /// The radius.
        radius: f64,
    },
    /// A cone.
    Cone {
        /// The unit axis.
        axis: Vec3,
        /// The apex.
        apex: Vec3,
        /// The half-angle in degrees.
        half_angle_deg: f64,
    },
    /// A sphere.
    Sphere {
        /// The centre.
        centre: Vec3,
        /// The radius.
        radius: f64,
    },
    /// A torus.
    Torus {
        /// The unit axis through the centre.
        axis: Vec3,
        /// The centre (on the axis, in the torus's centre plane).
        centre: Vec3,
        /// The major radius (centre to tube centre).
        major: f64,
        /// The minor radius (tube radius).
        minor: f64,
    },
}

impl CurvedSurface {
    /// The surface's kind, for the refusal reason's `{kind}` placeholder.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            CurvedSurface::Cylinder { .. } => "cylinder",
            CurvedSurface::Cone { .. } => "cone",
            CurvedSurface::Sphere { .. } => "sphere",
            CurvedSurface::Torus { .. } => "torus",
        }
    }

    /// The surface's parameters, for the refusal reason's `{detail}` placeholder.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            CurvedSurface::Cylinder { axis, radius, .. } => {
                format!("radius {:.2} mm, axis ({:.2}, {:.2}, {:.2})", radius, axis[0], axis[1], axis[2])
            }
            CurvedSurface::Cone { axis, half_angle_deg, .. } => {
                format!("half-angle {:.1}°, axis ({:.2}, {:.2}, {:.2})", half_angle_deg, axis[0], axis[1], axis[2])
            }
            CurvedSurface::Sphere { radius, .. } => format!("radius {radius:.2} mm"),
            CurvedSurface::Torus { major, minor, axis, .. } => {
                format!("major {major:.2} mm, minor {minor:.2} mm, axis ({:.2}, {:.2}, {:.2})", axis[0], axis[1], axis[2])
            }
        }
    }
}

/// Facets whose normals are near-perpendicular meet at a sharp 90° edge — a planar cap on a
/// curved wall — and must not merge into one component that fits no single surface.
pub(crate) const SHARP_EDGE_NORMAL_DOT: f64 = 1e-6;

/// Classifies the tilted facets of `facets` (those whose normal is tilted to every axis beyond
/// `1e-4`): the largest corner-connected group of them, fitted as a cylinder of any axis, a
/// sphere or a cone, in that order. Groups split at sharp normal boundaries, so a tilted
/// planar cap sharing corners with a curved wall does not drag the wall's component into a fit
/// it cannot satisfy. `None` when the group fits none (a doubly curved or blended surface).
/// `tol` is the recognisers' tolerance; the fits get a few times that as slack.
#[must_use]
pub fn classify_curved(facets: &[Facet], tol: f64) -> Option<CurvedSurface> {
    let tilted: Vec<usize> = (0..facets.len()).filter(|&i| facets[i].1.iter().all(|c| c.abs() > 1e-4)).collect();
    if tilted.is_empty() {
        return None;
    }
    let mut groups = corner_groups(facets, &tilted, Some(SHARP_EDGE_NORMAL_DOT));
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    // The largest group first, but every group: a part's tilted residue is often several patches
    // (a groove here, a blend there), and the first that fits a general surface is the report.
    groups.iter().find_map(|g| classify_group(facets, g, tol, true))
}

/// Like [`classify_curved`], but only fits when one component covers every tilted facet — a
/// whole-part primitive. A patch-level fit (one band of a multi-section lathe, say) returns
/// `None` here, so callers can try a whole-part surface of revolution before settling for the
/// patch's primitive. The RM-056 split fallback is disabled: a band-level primitive must not
/// count as whole-part coverage.
#[must_use]
pub fn classify_curved_whole(facets: &[Facet], tol: f64) -> Option<CurvedSurface> {
    let tilted: Vec<usize> = (0..facets.len()).filter(|&i| facets[i].1.iter().all(|c| c.abs() > 1e-4)).collect();
    if tilted.is_empty() {
        return None;
    }
    let mut groups = corner_groups(facets, &tilted, Some(SHARP_EDGE_NORMAL_DOT));
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    for g in &groups {
        if let Some(surface) = classify_group(facets, g, tol, false) {
            return (g.len() == tilted.len()).then_some(surface);
        }
    }
    None
}

/// Whether a fit's residuals are robustly on it (RM-014): the median within `atol` and at most
/// 10 % of the samples beyond `3 * atol`, so a few bad facets neither fail a good surface nor
/// get absorbed by it. Ill-conditioned fits (a near-zero determinant, a huge radius) are
/// rejected by the callers' own gates.
fn robust_on(residuals: &[f64], atol: f64) -> bool {
    if residuals.is_empty() {
        return false;
    }
    let mut sorted = residuals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let outliers = sorted.iter().filter(|&&r| r > 3.0 * atol).count();
    median <= atol && outliers * 10 <= residuals.len()
}

/// Splits a group of coaxial facets by their normal-to-axis angle (RM-056): facets whose normal
/// is perpendicular to the axis (angle ≈ 90°) are cylinder walls, those at a constant other angle
/// are cone walls. Returns the bands as `(normal_angle_deg, facet_indices)` sorted by angle,
/// so a bore with a countersink splits into its cylinder and cone parts. Only bands with at
/// least 3 facets are returned.
#[must_use]
pub(crate) fn split_by_normal_angle(facets: &[Facet], group: &[usize], axis: Vec3) -> Vec<(f64, Vec<usize>)> {
    const ANGLE_BIN_DEG: f64 = 2.0;
    let mut bins: Vec<(f64, Vec<usize>)> = Vec::new();
    for &i in group {
        let n = facets[i].1;
        // Angle between the normal and the plane perpendicular to the axis:
        // sin(angle_from_perp) = |n · axis|, so angle_from_perp = asin(|n·axis|).
        // A cylinder wall has n ⊥ axis → |n·axis| ≈ 0 → angle ~0°.
        // A cone wall has |n·axis| = sin(half_angle) → angle = half_angle.
        let s = dot(n, axis).abs().min(1.0);
        let angle_deg = s.asin().to_degrees();
        let bin = (angle_deg / ANGLE_BIN_DEG).round() * ANGLE_BIN_DEG;
        match bins.iter_mut().find(|(b, _)| (b - bin).abs() < ANGLE_BIN_DEG) {
            Some((b, members)) => {
                *b = (*b * members.len() as f64 + bin) / (members.len() + 1) as f64;
                members.push(i);
            }
            None => bins.push((bin, vec![i])),
        }
    }
    bins.retain(|(_, m)| m.len() >= 3);
    bins.sort_by(|a, b| a.0.total_cmp(&b.0));
    bins
}

/// Fits one tilted component as a cylinder, sphere or cone.
#[allow(clippy::many_single_char_names)] // the axis, basis u v, centre c, radius r, slope a, as in the geometry
#[allow(clippy::too_many_lines)] // cylinder, sphere and cone fits with their basis recomputation
pub(crate) fn classify_group(facets: &[Facet], group: &[usize], tol: f64, allow_split: bool) -> Option<CurvedSurface> {
    let atol = 4.0 * tol;
    let pts: Vec<Vec3> = group.iter().flat_map(|&i| facets[i].0.iter().copied()).collect();
    let nrms: Vec<Vec3> = group.iter().map(|&i| facets[i].1).collect();
    // The normals' covariance: a cylinder's and a cone's normals are all perpendicular to (resp.
    // at one constant angle to) the axis, so the axis is the smallest-eigenvalue eigenvector.
    // Area-weight the normals: a nonuniform tessellation must not let dense patches dominate the
    // axis estimate (each facet counts by its area, not by its count).
    let weights: Vec<f64> = group
        .iter()
        .map(|&i| {
            let t = &facets[i].0;
            length(cross(sub(t[1], t[0]), sub(t[2], t[0])))
        })
        .collect();
    let mut m = [[0.0; 3]; 3];
    for (n, w) in nrms.iter().zip(&weights) {
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] += w * n[r] * n[c];
            }
        }
    }
    let (vals, vecs) = jacobi3(m);
    let k = (0..3).min_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap_or(0);
    let axis: Vec3 = [vecs[0][k], vecs[1][k], vecs[2][k]];
    // An orthonormal basis across the axis.
    let e = [1.0, 0.0, 0.0];
    let e = if axis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { e };
    let cu = crate::mesh::cross(axis, e);
    let cl = crate::mesh::length(cu);
    let u = cu.map(|c| c / cl);
    let v = crate::mesh::cross(axis, u);
    let proj = |p: Vec3| -> (f64, P2) { (crate::mesh::dot(p, axis), [crate::mesh::dot(p, u), crate::mesh::dot(p, v)]) };
    let qs: Vec<P2> = pts.iter().map(|p| proj(*p).1).collect();
    // Fit the circle in coordinates centred at the samples' mean: world placement must not enter
    // the cylinder's radius or centre, only the reported centre's reconstruction.
    let qm = [qs.iter().map(|q| q[0]).sum::<f64>() / qs.len() as f64, qs.iter().map(|q| q[1]).sum::<f64>() / qs.len() as f64];
    let qsc: Vec<P2> = qs.iter().map(|q| [q[0] - qm[0], q[1] - qm[1]]).collect();
    // Cylinder: all corners on one circle across the axis, all normals perpendicular to it.
    let wsum: f64 = weights.iter().sum();
    #[allow(clippy::collapsible_if)]
    if vals[k] / wsum < 0.01 {
        if let Some((c2, r)) = fit_circle2(&qsc) {
            let res: Vec<f64> = qsc.iter().map(|q| ((q[0] - c2[0]).hypot(q[1] - c2[1]) - r).abs()).collect();
            let on = robust_on(&res, atol);
            let chord_min = group
                .iter()
                .flat_map(|&i| {
                    let tri: Vec<P2> = facets[i].0.iter().map(|p| proj(*p).1).collect();
                    (0..3).map(move |e2| {
                        dist_point_segment(
                            c2,
                            [tri[e2][0] - qm[0], tri[e2][1] - qm[1]],
                            [tri[(e2 + 1) % 3][0] - qm[0], tri[(e2 + 1) % 3][1] - qm[1]],
                        )
                    })
                })
                .fold(f64::INFINITY, f64::min);
            if on && chord_min >= r - (atol + 0.15 * r) {
                let mean_s: f64 = pts.iter().map(|p| crate::mesh::dot(*p, axis)).sum::<f64>() / pts.len() as f64;
                let c2 = [c2[0] + qm[0], c2[1] + qm[1]];
                let centre = [
                    mean_s * axis[0] + c2[0] * u[0] + c2[1] * v[0],
                    mean_s * axis[1] + c2[0] * u[1] + c2[1] * v[1],
                    mean_s * axis[2] + c2[0] * u[2] + c2[1] * v[2],
                ];
                return Some(CurvedSurface::Cylinder { axis, centre, radius: r });
            }
        }
    }
    // Sphere: all corners on one sphere, all normals radial (dot(n, p − c) = ±r).
    if let Some((c, r)) = fit_sphere(&pts) {
        let res: Vec<f64> = pts.iter().map(|p| (crate::mesh::length(crate::mesh::sub(*p, c)) - r).abs()).collect();
        let on = robust_on(&res, atol);

        let radial = nrms.iter().zip(group.iter()).all(|(n, &i)| {
            let sign = crate::mesh::dot(*n, crate::mesh::sub(facets[i].0[0], c)).signum();
            facets[i].0.iter().all(|p| (crate::mesh::dot(*n, crate::mesh::sub(*p, c)) - sign * r).abs() <= atol + 0.06 * r)
        });
        if on && radial {
            return Some(CurvedSurface::Sphere { centre: c, radius: r });
        }
    }
    // Cone: estimate the axis from the *centered* normals. For a cone of half-angle α the
    // uncentered second-moment matrix has axial eigenvalue sin²α and transverse cos²α/2, so past
    // ≈35.3° its smallest eigenvector is perpendicular to the axis; the centered covariance of the
    // normals stays minimal along the axis for any α.
    {
        let mean_n: Vec3 = [
            nrms.iter().map(|n| n[0]).sum::<f64>() / nrms.len() as f64,
            nrms.iter().map(|n| n[1]).sum::<f64>() / nrms.len() as f64,
            nrms.iter().map(|n| n[2]).sum::<f64>() / nrms.len() as f64,
        ];
        let mut mc = [[0.0; 3]; 3];
        for n in &nrms {
            let d = [n[0] - mean_n[0], n[1] - mean_n[1], n[2] - mean_n[2]];
            for r in 0..3 {
                for c in 0..3 {
                    mc[r][c] += d[r] * d[c];
                }
            }
        }
        let (cvals, cvecs) = jacobi3(mc);
        let ck = (0..3).min_by(|&a, &b| cvals[a].total_cmp(&cvals[b])).unwrap_or(0);
        let axis: Vec3 = [cvecs[0][ck], cvecs[1][ck], cvecs[2][ck]];
        let e = [1.0, 0.0, 0.0];
        let e = if axis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { e };
        let cu = crate::mesh::cross(axis, e);
        let cl = crate::mesh::length(cu);
        let u = cu.map(|c| c / cl);
        let v = crate::mesh::cross(axis, u);
        let proj = |p: Vec3| -> (f64, P2) { (crate::mesh::dot(p, axis), [crate::mesh::dot(p, u), crate::mesh::dot(p, v)]) };
        let qs: Vec<P2> = pts.iter().map(|p| proj(*p).1).collect();
        let ss: Vec<f64> = pts.iter().map(|p| crate::mesh::dot(*p, axis)).collect();
        // A partial sweep's samples lie on concentric arcs of different radii, not one circle:
        // estimate the transverse centre from the projected normal lines, and fall back to the
        // plain circle fit when they are all parallel (a planar patch).
        let cen_q: Vec<P2> = group
            .iter()
            .map(|&i| {
                let q0 = proj(facets[i].0[0]).1;
                let q1 = proj(facets[i].0[1]).1;
                let q2 = proj(facets[i].0[2]).1;
                [(q0[0] + q1[0] + q2[0]) / 3.0, (q0[1] + q1[1] + q2[1]) / 3.0]
            })
            .collect();
        let cen_n: Vec<P2> = group.iter().map(|&i| [crate::mesh::dot(facets[i].1, u), crate::mesh::dot(facets[i].1, v)]).collect();
        let c2 = fit_cone_center(&qs, &ss, &cen_q, &cen_n).or_else(|| fit_circle2(&qs).map(|(c, _)| c)).unwrap_or([0.0, 0.0]);
        let rhos: Vec<f64> = qs.iter().map(|q| (q[0] - c2[0]).hypot(q[1] - c2[1])).collect();
        // Least squares ρ = a·s + b.
        let n = pts.len() as f64;
        let s_s: f64 = ss.iter().sum();
        let s_ss: f64 = ss.iter().map(|s| s * s).sum();
        let s_r: f64 = ss.iter().zip(&rhos).map(|(s, r)| s * r).sum();
        let r_sum: f64 = rhos.iter().sum();
        let den = n * s_ss - s_s * s_s;
        if den.abs() > 1e-12 {
            let a = (n * s_r - s_s * r_sum) / den;
            let b = (r_sum - a * s_s) / n;
            let on = ss.iter().zip(&rhos).all(|(s, r)| (a * s + b - r).abs() <= atol + 0.05 * r.max(1.0));
            // A planar pyramid face passes the corner fit but its interior lies inside the fitted
            // circle; check each facet's centroid radius too, like the cylinder's sagitta check.
            let centroid_ok = group.iter().all(|&i| {
                let tri: Vec<P2> = facets[i].0.iter().map(|p| proj(*p).1).collect();
                let cen = [(tri[0][0] + tri[1][0] + tri[2][0]) / 3.0, (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0];
                let s = facets[i].0.iter().map(|p| crate::mesh::dot(*p, axis)).sum::<f64>() / 3.0;
                let rho = (cen[0] - c2[0]).hypot(cen[1] - c2[1]);
                (a * s + b - rho).abs() <= atol + 0.05 * rho.max(1.0)
            });
            let k_mean = nrms.iter().map(|n| crate::mesh::dot(*n, axis)).sum::<f64>() / nrms.len() as f64;
            let const_angle = nrms.iter().all(|n| (crate::mesh::dot(*n, axis) - k_mean).abs() <= 0.05) && k_mean.abs() > 0.05;
            if on && centroid_ok && const_angle && a.abs() > 0.02 {
                let s0 = -b / a;
                let mean_s: f64 = s_s / n;
                let base = [
                    mean_s * axis[0] + c2[0] * u[0] + c2[1] * v[0],
                    mean_s * axis[1] + c2[0] * u[1] + c2[1] * v[1],
                    mean_s * axis[2] + c2[0] * u[2] + c2[1] * v[2],
                ];
                // The apex sits at the fitted axial coordinate s0, not at mean_s - s0.
                let apex = [base[0] + axis[0] * (s0 - mean_s), base[1] + axis[1] * (s0 - mean_s), base[2] + axis[2] * (s0 - mean_s)];
                return Some(CurvedSurface::Cone { axis, apex, half_angle_deg: a.abs().atan().to_degrees() });
            }
        }
    }
    fit_torus(facets, group, &pts, &vals, &vecs, atol)
        .or_else(|| allow_split.then(|| classify_group_split(facets, group, axis, tol)).flatten())
}

/// RM-056: when a group fits no single surface, split it by normal-to-axis angle and try each
/// band as a cylinder or cone. A bore with a countersink (cylinder + cone sharing an axis) fails
/// all three whole-group fits but each band fits its own kind. Only cylinder and cone are
/// tried per band — a torus band is not a coaxial split result.
fn classify_group_split(facets: &[Facet], group: &[usize], axis: Vec3, tol: f64) -> Option<CurvedSurface> {
    let bands = split_by_normal_angle(facets, group, axis);
    if bands.len() < 2 {
        return None;
    }
    for (_, members) in &bands {
        if members.len() < 3 {
            continue;
        }
        if let Some(surface) = classify_group(facets, members, tol, false)
            && matches!(surface, CurvedSurface::Cylinder { .. } | CurvedSurface::Cone { .. })
        {
            return Some(surface);
        }
    }
    None
}

/// Fits the component as a torus: the axis is the largest-eigenvalue eigenvector of the normal
/// covariance (a tube's normals sit at every angle to it, unlike a cylinder's or cone's), and in
/// (s, q) — along the axis and away from it — the corners must lie on one circle of radius
/// `minor` centred at (0, `major`).
#[allow(clippy::many_single_char_names)] // the axis, basis u v, centre c, radii R r, as in the geometry
fn fit_torus(facets: &[Facet], group: &[usize], pts: &[Vec3], vals: &[f64; 3], vecs: &[[f64; 3]; 3], atol: f64) -> Option<CurvedSurface> {
    // Torus: a tube circling the axis has normals at every angle to it in the axis direction
    // (n·axis = sin θ), so the axis is the LARGEST-eigenvalue eigenvector here, not the smallest.
    // In (s, q) — along that axis and away from it — the corners then lie on a circle of radius
    // `minor` centred at (0, `major`): (q − R)² + s² = r². The cone's linear fit fails on the
    // curved (s, q) relation, so this runs last.
    {
        let k_max = (0..3).max_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap_or(0);
        let taxis: Vec3 = [vecs[0][k_max], vecs[1][k_max], vecs[2][k_max]];
        let te = if taxis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let tcu = crate::mesh::cross(taxis, te);
        let tcl = crate::mesh::length(tcu);
        let tu = tcu.map(|c| c / tcl);
        let tv = crate::mesh::cross(taxis, tu);
        let tproj = |p: Vec3| -> (f64, P2) { (crate::mesh::dot(p, taxis), [crate::mesh::dot(p, tu), crate::mesh::dot(p, tv)]) };
        let tqs: Vec<P2> = pts.iter().map(|p| tproj(*p).1).collect();
        // A partial torus projects to an annular sector, not one circle, so a circle fit of the
        // projected corners biases the axis point. A torus's surface normal is radial in the
        // projection across the axis, so the projected normal line at each facet centroid passes
        // through the axis point: intersect those lines instead, with the circle fit as fallback.
        let cen_q: Vec<P2> = group
            .iter()
            .map(|&i| {
                let q0 = tproj(facets[i].0[0]).1;
                let q1 = tproj(facets[i].0[1]).1;
                let q2 = tproj(facets[i].0[2]).1;
                [(q0[0] + q1[0] + q2[0]) / 3.0, (q0[1] + q1[1] + q2[1]) / 3.0]
            })
            .collect();
        let cen_n: Vec<P2> = group.iter().map(|&i| [crate::mesh::dot(facets[i].1, tu), crate::mesh::dot(facets[i].1, tv)]).collect();
        let c2 = axis_point_from_normals(&cen_q, &cen_n).or_else(|| fit_circle2(&tqs).map(|(c, _)| c)).unwrap_or([0.0, 0.0]);
        let sq: Vec<P2> = pts
            .iter()
            .map(|p| {
                let (s, q) = tproj(*p);
                [s, (q[0] - c2[0]).hypot(q[1] - c2[1])]
            })
            .collect();
        // Center (s, q) before the circle fit: s carries the world placement along the axis.
        let sqm = [sq.iter().map(|w| w[0]).sum::<f64>() / sq.len() as f64, sq.iter().map(|w| w[1]).sum::<f64>() / sq.len() as f64];
        let sqc: Vec<P2> = sq.iter().map(|w| [w[0] - sqm[0], w[1] - sqm[1]]).collect();
        if let Some(([s0c, majorc], minor)) = fit_circle2(&sqc) {
            let s0 = s0c + sqm[0];
            let major = majorc + sqm[1];
            let on = sqc.iter().all(|w| ((w[0] - s0c).hypot(w[1] - majorc) - minor).abs() <= atol + 0.05 * minor);
            // The facets must hug the tube circle in 3D, like the cylinder's sagitta check:
            // every edge midpoint and facet centroid's distance from the tube circle (measured
            // in the point's meridian plane) may not exceed the sagitta allowance on EITHER
            // side — on the torus's inner side a polygonal chord's midpoint moves away from the
            // tube centre (positive deviation), on the outer side toward it (negative). A ring
            // with a square tube cross-section or a coarsely polygonal major sweep has its
            // corners on the tube circle but its flat walls depart far beyond, and is no torus.
            let dev = |p: Vec3| -> f64 {
                let (s, q) = tproj(p);
                ((q[0] - c2[0]).hypot(q[1] - c2[1]) - major).hypot(s - s0) - minor
            };
            let support_ok = group.iter().all(|&i| {
                let tri = facets[i].0;
                let mid = |a: usize, b: usize| -> Vec3 {
                    [tri[a][0].midpoint(tri[b][0]), tri[a][1].midpoint(tri[b][1]), tri[a][2].midpoint(tri[b][2])]
                };
                let cen = [
                    (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
                    (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
                    (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
                ];
                [(0_usize, 1_usize), (1, 2), (2, 0)].iter().all(|&(a, b)| dev(mid(a, b)).abs() <= atol + 0.15 * minor)
                    && dev(cen).abs() <= atol + 0.15 * minor
            });
            // A real torus: the tube circle does not swallow the axis (minor < major) and its
            // centre sits in the torus's centre plane (s0 ≈ 0).
            if on && support_ok && minor < major {
                // s0 is the torus centre's axial coordinate (a translation along the axis), not a
                // fitting error: reconstruct the centre at s0.
                let centre = [
                    s0 * taxis[0] + c2[0] * tu[0] + c2[1] * tv[0],
                    s0 * taxis[1] + c2[0] * tu[1] + c2[1] * tv[1],
                    s0 * taxis[2] + c2[0] * tu[2] + c2[1] * tv[2],
                ];
                return Some(CurvedSurface::Torus { axis: taxis, centre, major, minor });
            }
        }
    }
    None
}

/// The point where the 2D lines through `qs` with directions `ns` meet, by least squares: for a
/// surface of revolution (cone, torus) the surface normal projected across the axis is radial,
/// so each projected normal line passes through the axis point. `None` when the lines are all
/// parallel (a planar patch). Used where a circle fit of the projected corners would bias the
/// axis point toward the sampled arc (partial sweeps, annular sectors).
fn axis_point_from_normals(qs: &[P2], ns: &[P2]) -> Option<P2> {
    // Minimise Σ dist²(c, line through q with direction m): A c = b with A = Σ (I − m mᵀ).
    let mut a = [[0.0; 2]; 2];
    let mut b = [0.0; 2];
    for (&q, &m) in qs.iter().zip(ns) {
        let ml = (m[0] * m[0] + m[1] * m[1]).sqrt();
        if ml <= 0.0 {
            continue;
        }
        let m = [m[0] / ml, m[1] / ml];
        let proj = [[1.0 - m[0] * m[0], -m[0] * m[1]], [-m[0] * m[1], 1.0 - m[1] * m[1]]];
        for r in 0..2 {
            b[r] += proj[r][0] * q[0] + proj[r][1] * q[1];
            for c in 0..2 {
                a[r][c] += proj[r][c];
            }
        }
    }
    let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    if det.abs() < 1e-12 {
        return None;
    }
    Some([(b[0] * a[1][1] - b[1] * a[0][1]) / det, (a[0][0] * b[1] - a[1][0] * b[0]) / det])
}

/// The algebraic circle fit of 2D `pts` (Kåsa): centre and radius, `None` when singular.
#[allow(clippy::many_single_char_names)] // the normalized coordinate c and the sums sx, sy, as in the fit
fn fit_circle2(pts: &[P2]) -> Option<(P2, f64)> {
    // Centre and normalize the samples first, as fit_cylinder does: raw coordinates far from the
    // world origin lose the cancellation-prone low bits and reject otherwise exact circles.
    let n = pts.len() as f64;
    let mx: f64 = pts.iter().map(|p| p[0]).sum::<f64>() / n;
    let my: f64 = pts.iter().map(|p| p[1]).sum::<f64>() / n;
    let scale = pts.iter().map(|p| (p[0] - mx).hypot(p[1] - my)).fold(0.0_f64, f64::max);
    if scale <= 0.0 {
        return None;
    }
    let c = |p: P2| [(p[0] - mx) / scale, (p[1] - my) / scale];
    let sx: f64 = pts.iter().map(|p| c(*p)[0]).sum();
    let sy: f64 = pts.iter().map(|p| c(*p)[1]).sum();
    let sxx: f64 = pts.iter().map(|p| c(*p)[0] * c(*p)[0]).sum();
    let syy: f64 = pts.iter().map(|p| c(*p)[1] * c(*p)[1]).sum();
    let sxy: f64 = pts.iter().map(|p| c(*p)[0] * c(*p)[1]).sum();
    let sz: f64 = pts.iter().map(|p| c(*p)[0] * c(*p)[0] + c(*p)[1] * c(*p)[1]).sum();
    let sxz: f64 = pts.iter().map(|p| c(*p)[0] * (c(*p)[0] * c(*p)[0] + c(*p)[1] * c(*p)[1])).sum();
    let syz: f64 = pts.iter().map(|p| c(*p)[1] * (c(*p)[0] * c(*p)[0] + c(*p)[1] * c(*p)[1])).sum();
    let sys = [[sxx, sxy, sx, -sxz], [sxy, syy, sy, -syz], [sx, sy, n, -sz]];
    let ([d, e], f) = solve3(sys)?;
    let r2 = (d * d + e * e) / 4.0 - f;
    (r2 > 0.0).then(|| ([mx + scale * (-d / 2.0), my + scale * (-e / 2.0)], scale * r2.sqrt()))
}

/// The algebraic sphere fit of 3D `pts` (Kåsa in 3D): centre and radius, `None` when singular.
#[allow(clippy::needless_range_loop, clippy::many_single_char_names)] // indexed by the coordinate k, the axis a, as in the fit
pub(crate) fn fit_sphere(pts: &[Vec3]) -> Option<(Vec3, f64)> {
    // Minimise Σ(|p|² − 2c·p − e)² with e = r² − |c|²: a 4x4 normal-equation system.
    let n = pts.len() as f64;
    let mut a = [[0.0; 5]; 4];
    let mut rhs = [0.0; 4];
    let coord = |p: Vec3, k: usize| p[k];
    for k in 0..3 {
        for col in 0..3 {
            a[k][col] = 4.0 * pts.iter().map(|p| coord(*p, k) * coord(*p, col)).sum::<f64>();
        }
        a[k][3] = 2.0 * pts.iter().map(|p| coord(*p, k)).sum::<f64>();
        a[3][k] = a[k][3];
        rhs[k] = 2.0 * pts.iter().map(|p| coord(*p, k) * crate::mesh::dot(*p, *p)).sum::<f64>();
    }
    a[3][3] = n;
    rhs[3] = pts.iter().map(|p| crate::mesh::dot(*p, *p)).sum::<f64>();
    let sol = solve4(a, rhs)?;
    let r2 = sol[0] * sol[0] + sol[1] * sol[1] + sol[2] * sol[2] + sol[3];
    (r2 > 0.0).then(|| ([sol[0], sol[1], sol[2]], r2.sqrt()))
}

/// Solves a 4x4 system by Gaussian elimination with partial pivoting; `None` when singular.
#[allow(clippy::needless_range_loop)] // indexed by the elimination column
fn solve4(mut a: [[f64; 5]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for col in 0..4 {
        let piv = (col..4).max_by(|&r, &s| a[r][col].abs().total_cmp(&a[s][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in (col + 1)..4 {
            let f = a[r][col] / a[col][col];
            for c in col..5 {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 4];
    for r in (0..4).rev() {
        let mut s = b[r];
        for c in (r + 1)..4 {
            s -= a[r][c] * x[c];
        }
        x[r] = s / a[r][r];
    }
    Some(x)
}

/// The transverse centre of a cone's axis in the projection across the axis. A cone's surface
/// normal at a point lies in the meridian plane and meets the axis, so the projected normal line
/// at each facet centroid passes near the axis point `c`; the least squares over those lines
/// (a 2x2 system) gives a starting estimate, which Gauss-Newton steps then refine by minimising
/// the radial-line residuals `ρᵢ − (a·sᵢ + b)` of the corner samples. A partial sweep's samples
/// lie on concentric arcs of different radii, where a plain circle fit biases the centre toward
/// the sampled arc and the radial regression rejects an otherwise exact cone. `qs`/`ss` are the
/// corner samples (projected, axial coordinate), `cen_q`/`cen_n` the facet centroids and normals
/// projected across the axis.
#[allow(clippy::many_single_char_names)] // the centre c, the samples q, s, the slope a, as in the fit
fn fit_cone_center(qs: &[P2], ss: &[f64], cen_q: &[P2], cen_n: &[P2]) -> Option<P2> {
    // Start from the projected normal lines (singular when they are all parallel — a planar
    // patch, not a cone's wall).
    let mut c = axis_point_from_normals(cen_q, cen_n)?;
    // Refine on the corner samples: refit ρ = a·s + b for the current centre, then one
    // Gauss-Newton step on c for the residuals ρᵢ − (a·sᵢ + b). Fixed iteration count, so the
    // fit stays deterministic.
    let n = qs.len() as f64;
    for _ in 0..8 {
        let rhos: Vec<f64> = qs.iter().map(|q| (q[0] - c[0]).hypot(q[1] - c[1])).collect();
        let s_s: f64 = ss.iter().sum();
        let s_ss: f64 = ss.iter().map(|s| s * s).sum();
        let s_r: f64 = ss.iter().zip(&rhos).map(|(s, r)| s * r).sum();
        let r_sum: f64 = rhos.iter().sum();
        let den = n * s_ss - s_s * s_s;
        if den.abs() <= 1e-12 {
            break;
        }
        let slope = (n * s_r - s_s * r_sum) / den;
        let intercept = (r_sum - slope * s_s) / n;
        let mut jtj = [[0.0; 2]; 2];
        let mut jtr = [0.0; 2];
        for ((q, &s), &rho) in qs.iter().zip(ss).zip(&rhos) {
            if rho <= 1e-12 {
                continue;
            }
            let ux = (q[0] - c[0]) / rho;
            let uy = (q[1] - c[1]) / rho;
            let r = rho - (slope * s + intercept);
            jtj[0][0] += ux * ux;
            jtj[0][1] += ux * uy;
            jtj[1][1] += uy * uy;
            jtr[0] += ux * r;
            jtr[1] += uy * r;
        }
        jtj[1][0] = jtj[0][1];
        let det = jtj[0][0] * jtj[1][1] - jtj[0][1] * jtj[1][0];
        if det.abs() <= 1e-12 {
            break;
        }
        let dx = (jtj[1][1] * jtr[0] - jtj[0][1] * jtr[1]) / det;
        let dy = (jtj[0][0] * jtr[1] - jtj[1][0] * jtr[0]) / det;
        c = [c[0] + dx, c[1] + dy];
        if dx.hypot(dy) < 1e-12 {
            break;
        }
    }
    Some(c)
}

/// The eigen decomposition of a symmetric 3x3 matrix by Jacobi rotations: the eigenvalues and
/// the eigenvectors as columns (`vecs[row][col]`).
#[allow(clippy::many_single_char_names, clippy::needless_range_loop)] // the indices p, q, r, c, k, as in the rotation
pub(crate) fn jacobi3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let (mut p, mut q, mut big) = (0, 1, 0.0f64);
        for r in 0..3 {
            for c in (r + 1)..3 {
                if a[r][c].abs() > big {
                    big = a[r][c].abs();
                    p = r;
                    q = c;
                }
            }
        }
        if big < 1e-14 {
            break;
        }
        let (app, aqq, apq) = (a[p][p], a[q][q], a[p][q]);
        let theta = 0.5 * (2.0 * apq).atan2(aqq - app);
        let (s, c) = (theta.sin(), theta.cos());
        // A ← JᵀAJ, the 2x2 block zeroed explicitly, the other rows/columns from the old values.
        for k in 0..3 {
            if k != p && k != q {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
                a[p][k] = a[k][p];
                a[q][k] = a[k][q];
            }
        }
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
        a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;
        for k in 0..3 {
            let (vkp, vkq) = (v[k][p], v[k][q]);
            v[k][p] = c * vkp - s * vkq;
            v[k][q] = s * vkp + c * vkq;
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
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

    /// RM-056: a cylinder band (normals ⊥ axis, angle ~0°) and a cone band (normals at the
    /// half-angle to the axis) split into two distinct angle bins.
    #[test]
    fn split_by_normal_angle_separates_cylinder_and_cone() {
        let axis = [0.0, 0.0, 1.0];
        // Cylinder facets: normals in the XY plane (⊥ Z axis).
        let cyl_facets: Vec<Facet> = (0..8)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * f64::from(i) / 8.0;
                let n = [a.cos(), a.sin(), 0.0];
                let p = |r: f64, z: f64| [r * a.cos(), r * a.sin(), z];
                ([p(5.0, 0.0), p(5.0, 1.0), p(5.0, 0.0)], n)
            })
            .collect();
        // Cone facets: normals at 45° to the axis (half-angle 45° → sin = cos = √2/2).
        let half = std::f64::consts::FRAC_PI_4;
        let cone_facets: Vec<Facet> = (0..8)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * f64::from(i) / 8.0;
                let s = half.sin();
                let n = [s * a.cos(), s * a.sin(), half.cos()];
                let p = |r: f64, z: f64| [r * a.cos(), r * a.sin(), z];
                ([p(3.0, 2.0), p(3.0, 3.0), p(3.0, 2.0)], n)
            })
            .collect();
        let mut all: Vec<Facet> = cyl_facets;
        all.extend(cone_facets);
        let group: Vec<usize> = (0..all.len()).collect();
        let bands = split_by_normal_angle(&all, &group, axis);
        assert_eq!(bands.len(), 2, "cylinder and cone split into 2 bands: {bands:?}");
        assert!(bands[0].0 < 5.0, "cylinder band angle ~0°: {}", bands[0].0);
        assert!((bands[1].0 - 45.0).abs() < 5.0, "cone band angle ~45deg: {}", bands[1].0);
        assert_eq!(bands[0].1.len(), 8);
        assert_eq!(bands[1].1.len(), 8);
    }

    /// RM-056: a pure cylinder group stays one band.
    #[test]
    fn split_by_normal_angle_keeps_pure_cylinder_as_one_band() {
        let axis = [0.0, 0.0, 1.0];
        let facets: Vec<Facet> = (0..12)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * f64::from(i) / 12.0;
                ([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [a.cos(), a.sin(), 0.0])
            })
            .collect();
        let group: Vec<usize> = (0..facets.len()).collect();
        let bands = split_by_normal_angle(&facets, &group, axis);
        assert_eq!(bands.len(), 1, "one band for a pure cylinder");
        assert!(bands[0].0 < 5.0);
    }

    /// RM-015: a plate with a bore has plane regions (top, bottom, sides) and one cylinder
    /// region (the bore wall); the bore is adjacent to the top and bottom, the sides to both, and
    /// all regions form one component.
    #[test]
    fn adjacency_of_a_plate_with_a_bore() {
        let spec = crate::recognize::PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![crate::recognize::HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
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
        };
        let mesh = synth::plate(&spec, 32, [0.0; 3]);
        let facets = facets(&mesh);
        let ir = segment(&facets, 0.01);
        let adj = adjacency(&ir, &facets);
        assert_eq!(adj.regions.len(), ir.regions.len());
        assert_eq!(adj.components.len(), 1, "one connected surface: {:?}", adj.components);
        let cyl = ir.regions.iter().position(|r| matches!(r, SurfaceRegion::Cylinder { .. })).expect("a bore cylinder region");
        assert!(adj.regions[cyl].neighbours.len() >= 2, "the bore touches top and bottom: {:?}", adj.regions[cyl].neighbours);
        // Every adjacency is symmetric.
        for r in &adj.regions {
            for &n in &r.neighbours {
                assert!(adj.regions[n].neighbours.contains(&r.region), "symmetric at {} <-> {}", r.region, n);
            }
        }
    }

    /// RM-015: two disconnected blocks give two region components.
    #[test]
    fn adjacency_marks_disconnected_components() {
        let b1 = crate::recognize::tests::block(10.0, 10.0, 10.0, [0.0; 3]);
        let b2 = crate::recognize::tests::block(10.0, 10.0, 10.0, [100.0; 3]);
        let mut mesh = b1.triangles.clone();
        mesh.extend(b2.triangles.clone());
        let facets = facets(&Mesh::new(mesh));
        let ir = segment(&facets, 0.01);
        let adj = adjacency(&ir, &facets);
        assert_eq!(adj.components.len(), 2, "two disconnected components: {:?}", adj.components);
        assert!(adj.regions.iter().all(|r| !r.neighbours.is_empty()));
    }

    /// RM-015: regions that only meet at a corner are not neighbours — on an octahedron with one
    /// plane region per face, each face shares boundary edges with exactly three others, not six.
    #[test]
    fn adjacency_uses_shared_boundary_edges_not_corners() {
        let v: [Vec3; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
        let tris = [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [0, 3, 5], [3, 1, 5], [1, 2, 5], [2, 0, 5]];
        let mesh = Mesh::new(tris.iter().map(|f| [v[f[0]], v[f[1]], v[f[2]]]).collect());
        let facets = facets(&mesh);
        let ir = segment(&facets, 0.01);
        let adj = adjacency(&ir, &facets);
        assert_eq!(adj.regions.len(), 8, "one plane region per face, got {}", adj.regions.len());
        for r in &adj.regions {
            assert_eq!(r.neighbours.len(), 3, "face {} has exactly three edge-neighbours: {:?}", r.region, r.neighbours);
        }
        assert_eq!(adj.components.len(), 1, "the octahedron surface is one component");
    }

    #[test]
    fn a_box_is_six_bounded_plane_regions() {
        let mesh = synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]], &[], 5.0, [0.0; 3]);
        let ir = segment(&facets(&mesh), 0.01);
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
        let facets = facets(&mesh);
        let ir = segment(&facets, 0.01);
        let cylinders: Vec<_> = ir.regions.iter().filter(|r| matches!(r, SurfaceRegion::Cylinder { .. })).collect();
        assert_eq!(cylinders.len(), 1, "{ir:?}");
        let SurfaceRegion::Cylinder { radius, facets: cyl_facets, .. } = &cylinders[0] else { unreachable!() };
        assert!((*radius - 5.0).abs() < 0.05, "radius {radius}");
        assert!(!cyl_facets.is_empty() && cyl_facets.iter().all(|&idx| idx < facets.len()), "bounded facet reference");
    }

    /// A faceted tube along the diagonal axis (1,1,0)/√2: its wall facets tilted to every axis
    /// classify as one cylinder of that axis and the tube's radius (RM-017).
    #[allow(clippy::many_single_char_names)]
    /// A lathe about the Z axis: the profile (radius, height) revolved — a knob/shaft shape.
    fn lathe(profile: &[(f64, f64)], nseg: usize) -> Vec<Facet> {
        let mut facets = Vec::new();
        for i in 0..profile.len() - 1 {
            let (r0, z0) = profile[i];
            let (r1, z1) = profile[i + 1];
            for j in 0..nseg {
                let th0 = 2.0 * std::f64::consts::PI * j as f64 / nseg as f64;
                let th1 = 2.0 * std::f64::consts::PI * (j + 1) as f64 / nseg as f64;
                let p = |r: f64, z: f64, th: f64| [r * th.cos(), r * th.sin(), z];
                let (a, b, c, d) = (p(r0, z0, th0), p(r0, z0, th1), p(r1, z1, th1), p(r1, z1, th0));
                for t in [[a, b, c], [a, c, d]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        facets
    }

    /// RM-019: a knob (a lathe about Z with varying radius) classifies as a revolve; a box does not.
    #[test]
    fn a_lathe_is_a_revolve_and_a_box_is_not() {
        let knob = lathe(&[(5.0, 0.0), (8.0, 3.0), (8.0, 6.0), (4.0, 9.0), (4.0, 12.0)], 64);
        // Production tolerance for a part this size is ~0.001 mm, not a loosened test value.
        let surface = classify_revolve(&knob, 0.001).expect("a lathe is a revolve at production tolerance");
        assert!((surface.axis[2].abs() - 1.0).abs() < 1e-2, "axis is Z: {:?}", surface.axis);
        // The same lathe translated off the origin revolves about the translated axis.
        let shifted: Vec<Facet> =
            knob.iter().map(|(t, n)| ([t[0].map(|c| c + 10.0), t[1].map(|c| c + 10.0), t[2].map(|c| c + 10.0)], *n)).collect();
        let surface = classify_revolve(&shifted, 0.001).expect("a translated lathe is still a revolve");
        assert!((surface.axis[2].abs() - 1.0).abs() < 1e-2, "axis is still Z: {:?}", surface.axis);
        assert!((surface.base[0] - 10.0).abs() < 0.1, "base point moved with the lathe: {:?}", surface.base);
        // Uniformly scaled by five, still a revolve at the same world tolerance.
        let big: Vec<Facet> =
            knob.iter().map(|(t, n)| ([t[0].map(|c| c * 5.0), t[1].map(|c| c * 5.0), t[2].map(|c| c * 5.0)], *n)).collect();
        let surface = classify_revolve(&big, 0.001).expect("a 5x scaled lathe is still a revolve");
        assert!((surface.axis[2].abs() - 1.0).abs() < 1e-2, "axis is still Z: {:?}", surface.axis);
        // A tall box is not a revolve even at production tolerance.
        let tall = crate::recognize::tests::block(20.0, 10.0, 20.0, [0.0; 3]);
        let tall_facets: Vec<Facet> = tall
            .triangles
            .iter()
            .map(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                (*t, n.map(|c| c / l))
            })
            .collect();
        assert_eq!(classify_revolve(&tall_facets, 0.001), None, "a 20x10x20 box is not a revolve");
        // The knob's bands split at the profile kinks, so no single primitive covers the whole
        // part, but the whole part is a revolve.
        assert!(classify_curved_whole(&knob, 0.001).is_none(), "no whole-part primitive for a multi-band lathe");
        assert!(classify_curved(&knob, 0.001).is_some(), "a band still fits a patch-level primitive");
        // A plain box: side normals are axis-aligned, the criterion fails (normals of opposite
        // walls are parallel to each other, not all meeting one axis).
        let b = crate::recognize::tests::block(20.0, 10.0, 5.0, [0.0; 3]);
        let box_facets: Vec<Facet> = b
            .triangles
            .iter()
            .map(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                (*t, n.map(|c| c / l))
            })
            .collect();
        assert_eq!(classify_revolve(&box_facets, 0.01), None);
    }

    #[allow(clippy::many_single_char_names)]
    fn diagonal_tube(radius: f64, half_len: f64) -> Vec<Facet> {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let ring = |t: f64, th: f64| -> Vec3 {
            let p = [radius * th.cos(), radius * th.sin()];
            [
                t * axis[0] + p[0] * e1[0] + p[1] * e2[0],
                t * axis[1] + p[0] * e1[1] + p[1] * e2[1],
                t * axis[2] + p[0] * e1[2] + p[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let nseg = 24;
        for i in 0..nseg {
            let th0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nseg);
            let th1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nseg);
            let (a, b, c, d) = (ring(-half_len, th0), ring(-half_len, th1), ring(half_len, th1), ring(half_len, th0));
            for t in [[a, b, c], [a, c, d]] {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                facets.push((t, n.map(|x| x / l)));
            }
        }
        facets
    }

    /// RM-014: a few outlier facets (one corner each pushed off the surface, so they stay
    /// corner-connected to the wall) neither fail the cylinder nor get absorbed — the median
    /// residual stays on, the outlier share under the cap.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn outlier_facets_do_not_break_a_cylinder() {
        let mut facets = diagonal_tube(5.0, 10.0);
        for f in facets.iter_mut().take(4) {
            f.0[0] = [f.0[0][0] + 0.5, f.0[0][1] - 0.4, f.0[0][2] + 0.3];
        }
        // The perturbed facets share their other corners with the wall, so all facets form one
        // component and the fit really sees the outliers (a strict all-inliers gate would fail).
        let tilted: Vec<usize> = (0..facets.len()).filter(|&i| facets[i].1.iter().all(|c| c.abs() > 1e-4)).collect();
        let groups = corner_groups(&facets, &tilted, Some(SHARP_EDGE_NORMAL_DOT));
        assert_eq!(groups.len(), 1, "one component, outliers included: {groups:?}");
        assert_eq!(groups[0].len(), facets.len(), "the tested component contains the outliers");
        let surface = classify_curved(&facets, 0.01).expect("a cylinder despite 4 of 48 outlier corners");
        let CurvedSurface::Cylinder { radius, .. } = &surface else { panic!("{surface:?}") };
        assert!((*radius - 5.0).abs() < 0.2, "radius {radius}");
    }

    /// RM-014: an ill-conditioned patch — collinear corners, no transverse spread — classifies
    /// as nothing, not as a huge-radius cylinder or sphere.
    #[test]
    fn a_collinear_patch_is_ill_conditioned_and_rejected() {
        let mut facets = Vec::new();
        for i in 0..8 {
            let x = f64::from(i);
            let t: [Vec3; 3] = [[x, 0.0, 1.0], [x + 1.0, 0.0, 1.0], [x + 1.0, 0.0, -1.0]];
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let l = length(n);
            facets.push((t, n.map(|c| c / l)));
        }
        assert_eq!(classify_curved(&facets, 0.01), None, "collinear points fit no curved surface");
    }

    #[test]
    fn a_diagonal_cylinder_is_classified() {
        let facets = diagonal_tube(5.0, 10.0);
        let surface = classify_curved(&facets, 0.01).expect("a cylinder");
        let CurvedSurface::Cylinder { axis, radius, .. } = &surface else { panic!("{surface:?}") };
        assert!((*radius - 5.0).abs() < 0.1, "radius {radius}");
        assert!((axis[0].abs() - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.05, "axis {axis:?}");
        assert!(axis[2].abs() < 0.05, "axis {axis:?}");
    }

    /// The 2D circle fit is origin-independent: the same circle translated far in the plane fits
    /// to the translated centre and the same radius (centered, normalized normal equations).
    #[test]
    fn fit_circle2_is_translation_invariant() {
        let base: Vec<P2> = (0..24)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * f64::from(i) / 24.0;
                [5.0 * a.cos(), 5.0 * a.sin()]
            })
            .collect();
        for offset in [[0.0, 0.0], [2000.0, -2000.0]] {
            let pts: Vec<P2> = base.iter().map(|p| [p[0] + offset[0], p[1] + offset[1]]).collect();
            let (c, r) = fit_circle2(&pts).expect("fits");
            assert!((r - 5.0).abs() < 1e-9, "radius {r} at {offset:?}");
            assert!((c[0] - offset[0]).abs() < 1e-9 && (c[1] - offset[1]).abs() < 1e-9, "centre {c:?} at {offset:?}");
        }
    }

    /// A tube whose axis is at 30° in the XY plane (not the symmetric 45° case) must still
    /// classify as a cylinder: the Jacobi rotation has to zero the off-diagonal for arbitrary
    /// orientations, not only when the diagonal entries coincide.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_cylinder_at_an_arbitrary_xy_angle_is_classified() {
        let ang = 30.0f64.to_radians();
        let (axis, e1): (Vec3, Vec3) = ([ang.cos(), ang.sin(), 0.0], [-ang.sin(), ang.cos(), 0.0]);
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let ring = |t: f64, th: f64| -> Vec3 {
            let p = [5.0 * th.cos(), 5.0 * th.sin()];
            [
                t * axis[0] + p[0] * e1[0] + p[1] * e2[0],
                t * axis[1] + p[0] * e1[1] + p[1] * e2[1],
                t * axis[2] + p[0] * e1[2] + p[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        for i in 0..24 {
            let (th0, th1) = (2.0 * std::f64::consts::PI * f64::from(i) / 24.0, 2.0 * std::f64::consts::PI * f64::from(i + 1) / 24.0);
            let (a, b, c, d) = (ring(-10.0, th0), ring(-10.0, th1), ring(10.0, th1), ring(10.0, th0));
            for t in [[a, b, c], [a, c, d]] {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                facets.push((t, n.map(|x| x / l)));
            }
        }
        let surface = classify_curved(&facets, 0.01).expect("a cylinder at 30°");
        let CurvedSurface::Cylinder { axis, radius, .. } = &surface else { panic!("{surface:?}") };
        assert!((*radius - 5.0).abs() < 0.1, "radius {radius}");
        assert!((axis[0].abs() - ang.cos()).abs() < 0.05 && (axis[1].abs() - ang.sin()).abs() < 0.05, "axis {axis:?}");
    }

    /// A lat-long sphere patch: classified as a sphere of its radius.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_sphere_is_classified() {
        let r = 8.0;
        let mut facets = Vec::new();
        let (nlat, nlon) = (8, 16);
        let pt = |la: f64, lo: f64| [r * la.cos() * lo.cos(), r * la.cos() * lo.sin(), r * la.sin()];
        for i in 0..nlat {
            for j in 0..nlon {
                let (la0, la1) =
                    (std::f64::consts::PI * f64::from(i) / f64::from(nlat), std::f64::consts::PI * f64::from(i + 1) / f64::from(nlat));
                let (lo0, lo1) = (
                    2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nlon),
                    2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nlon),
                );
                for t in [[pt(la0, lo0), pt(la0, lo1), pt(la1, lo1)], [pt(la0, lo0), pt(la1, lo1), pt(la1, lo0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        for dx in [0.0, 10.0] {
            let shifted: Vec<Facet> =
                facets.iter().map(|(t, n)| ([t[0].map(|c| c + dx), t[1].map(|c| c + dx), t[2].map(|c| c + dx)], *n)).collect();
            let surface = classify_curved(&shifted, 0.01).expect("a sphere, also translated");
            let CurvedSurface::Sphere { radius, .. } = &surface else { panic!("{surface:?}") };
            assert!((*radius - r).abs() < 0.2, "radius {radius} at dx={dx}");
        }
    }

    /// A cone along the diagonal axis: classified as a cone with its half-angle.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_cone_is_classified() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let half = 30.0f64.to_radians();
        let ring = |t: f64, th: f64| -> Vec3 {
            let rad = 2.0 + t * half.tan();
            let p = [rad * th.cos(), rad * th.sin()];
            [
                t * axis[0] + p[0] * e1[0] + p[1] * e2[0],
                t * axis[1] + p[0] * e1[1] + p[1] * e2[1],
                t * axis[2] + p[0] * e1[2] + p[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let nseg = 24;
        for i in 0..nseg {
            let th0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nseg);
            let th1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nseg);
            let (a, b, c, d) = (ring(0.0, th0), ring(0.0, th1), ring(10.0, th1), ring(10.0, th0));
            for t in [[a, b, c], [a, c, d]] {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                facets.push((t, n.map(|x| x / l)));
            }
        }
        let surface = classify_curved(&facets, 0.05).expect("a cone");
        let CurvedSurface::Cone { axis, apex, half_angle_deg, .. } = &surface else { panic!("{surface:?}") };
        assert!((*half_angle_deg - 30.0).abs() < 3.0, "half-angle {half_angle_deg}");
        // ρ = 2 + s·tan30°, so the apex is at s0 = -2/tan30° along the axis.
        let s0 = -2.0 / 30.0f64.to_radians().tan();
        assert!((crate::mesh::dot(*apex, *axis) - s0).abs() < 0.2, "apex axial coordinate {}", crate::mesh::dot(*apex, *axis));
    }

    /// A wide cone (60° half-angle) still classifies: the axis comes from the centered normals,
    /// whose smallest eigenvector stays along the axis past the ≈35.3° switch of the uncentered
    /// second-moment matrix.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_wide_cone_is_classified() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let half = 60.0f64.to_radians();
        let ring = |t: f64, th: f64| -> Vec3 {
            let rad = 2.0 + t * half.tan();
            let p = [rad * th.cos(), rad * th.sin()];
            [
                t * axis[0] + p[0] * e1[0] + p[1] * e2[0],
                t * axis[1] + p[0] * e1[1] + p[1] * e2[1],
                t * axis[2] + p[0] * e1[2] + p[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        for i in 0..24 {
            let (th0, th1) = (2.0 * std::f64::consts::PI * f64::from(i) / 24.0, 2.0 * std::f64::consts::PI * f64::from(i + 1) / 24.0);
            let (a, b, c, d) = (ring(0.0, th0), ring(0.0, th1), ring(10.0, th1), ring(10.0, th0));
            for t in [[a, b, c], [a, c, d]] {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                facets.push((t, n.map(|x| x / l)));
            }
        }
        let surface = classify_curved(&facets, 0.05).expect("a 60° cone");
        let CurvedSurface::Cone { half_angle_deg, .. } = &surface else { panic!("{surface:?}") };
        assert!((*half_angle_deg - 60.0).abs() < 5.0, "half-angle {half_angle_deg}");
    }

    /// A trimmed cone sweep (270°, 180°, 90°) still classifies as a cone: the transverse centre
    /// is fitted jointly with the changing radius, so the concentric arcs of a partial sweep do
    /// not bias the centre toward the sampled arc and reject the otherwise exact cone.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_partial_sweep_cone_is_classified() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let half = 30.0f64.to_radians();
        let ring = |t: f64, th: f64| -> Vec3 {
            let rad = 2.0 + t * half.tan();
            let p = [rad * th.cos(), rad * th.sin()];
            [
                t * axis[0] + p[0] * e1[0] + p[1] * e2[0],
                t * axis[1] + p[0] * e1[1] + p[1] * e2[1],
                t * axis[2] + p[0] * e1[2] + p[1] * e2[2],
            ]
        };
        for deg in [270_u32, 180, 90] {
            let sweep_deg = f64::from(deg);
            let sweep = sweep_deg.to_radians();
            let nseg = (deg / 15) as usize;
            let mut facets = Vec::new();
            for i in 0..nseg {
                let th0 = sweep * i as f64 / nseg as f64;
                let th1 = sweep * (i + 1) as f64 / nseg as f64;
                let (a, b, c, d) = (ring(0.0, th0), ring(0.0, th1), ring(10.0, th1), ring(10.0, th0));
                for t in [[a, b, c], [a, c, d]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
            let surface = classify_curved(&facets, 0.001).unwrap_or_else(|| panic!("a {sweep_deg}° cone sweep"));
            let CurvedSurface::Cone { half_angle_deg, .. } = &surface else { panic!("{surface:?}") };
            assert!((*half_angle_deg - 30.0).abs() < 3.0, "half-angle {half_angle_deg} at {sweep_deg}°");
        }
    }

    /// A closed cylinder at a general orientation — axis (1,1,1)/√3 with triangulated caps —
    /// still classifies as a cylinder: the caps pass the tilted-normal filter and share corners
    /// with the wall, but the sharp 90° cap/wall boundary splits the components before fitting.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_closed_tilted_cylinder_is_classified() {
        let third = 1.0 / 3.0_f64.sqrt();
        let axis: Vec3 = [third, third, third];
        let cu = cross(axis, [1.0, 0.0, 0.0]);
        let cl = length(cu);
        let u = cu.map(|c| c / cl);
        let v = cross(axis, u);
        let ring = |t: f64, th: f64| -> Vec3 {
            let p = [5.0 * th.cos(), 5.0 * th.sin()];
            [t * axis[0] + p[0] * u[0] + p[1] * v[0], t * axis[1] + p[0] * u[1] + p[1] * v[1], t * axis[2] + p[0] * u[2] + p[1] * v[2]]
        };
        let mut facets = Vec::new();
        let mut push = |t: [Vec3; 3]| {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let l = length(n);
            facets.push((t, n.map(|x| x / l)));
        };
        let nseg = 24;
        for i in 0..nseg {
            let th0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nseg);
            let th1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nseg);
            let (a, b, c, d) = (ring(-10.0, th0), ring(-10.0, th1), ring(10.0, th1), ring(10.0, th0));
            push([a, b, c]);
            push([a, c, d]);
        }
        for t in [-10.0, 10.0] {
            let centre = [t * axis[0], t * axis[1], t * axis[2]];
            for i in 0..nseg {
                let th0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nseg);
                let th1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nseg);
                push([centre, ring(t, th0), ring(t, th1)]);
            }
        }
        let surface = classify_curved(&facets, 0.001).expect("a cylinder despite its tilted caps");
        let CurvedSurface::Cylinder { axis: fit_axis, radius, .. } = &surface else { panic!("{surface:?}") };
        assert!((*radius - 5.0).abs() < 0.1, "radius {radius}");
        assert!(dot(*fit_axis, axis).abs() > 0.99, "axis {fit_axis:?}");
    }

    /// A mesh of many singleton plane buckets segments into one region each: the per-bucket
    /// connectivity works on member-local indices, so it costs the bucket's own size, not the
    /// whole mesh (linear per bucket instead of quadratic over many buckets).
    #[test]
    fn many_singleton_plane_buckets_stay_separate_regions() {
        let mut facets = Vec::new();
        for i in 0..5000 {
            let th = 0.01 * f64::from(i);
            let e1: Vec3 = [-th.sin(), th.cos(), 0.0];
            let e2: Vec3 = [0.0, 0.0, 1.0];
            let p0: Vec3 = [1000.0 * f64::from(i), 0.0, 0.0];
            let tri = [
                p0,
                [p0[0] + 0.5 * e1[0], p0[1] + 0.5 * e1[1], p0[2] + 0.5 * e1[2]],
                [p0[0] + 0.5 * e2[0], p0[1] + 0.5 * e2[1], p0[2] + 0.5 * e2[2]],
            ];
            let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
            let l = length(n);
            facets.push((tri, n.map(|x| x / l)));
        }
        let regions = plane_regions(&facets, 0.01);
        assert_eq!(regions.len(), facets.len(), "each singleton bucket is its own region");
    }

    /// A torus segment along the diagonal axis: classified as a torus with its major and minor
    /// radii (RM-017).
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_torus_is_classified() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let (major, minor) = (12.0, 3.0);
        let pt = |t: f64, th: f64| -> Vec3 {
            let q = major + minor * th.cos();
            let s = minor * th.sin();
            let radial = [q * t.cos(), q * t.sin()];
            [
                s * axis[0] + radial[0] * e1[0] + radial[1] * e2[0],
                s * axis[1] + radial[0] * e1[1] + radial[1] * e2[1],
                s * axis[2] + radial[0] * e1[2] + radial[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let (nt, nth) = (16, 24);
        for i in 0..nt {
            for j in 0..nth {
                let t0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nt);
                let t1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nt);
                let th0 = 2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nth);
                let th1 = 2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nth);
                for t in [[pt(t0, th0), pt(t0, th1), pt(t1, th1)], [pt(t0, th0), pt(t1, th1), pt(t1, th0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        for shift in [0.0, 1.0] {
            let shifted: Vec<Facet> = facets
                .iter()
                .map(|(t, n)| {
                    let add = |p: Vec3| [p[0] + shift * axis[0], p[1] + shift * axis[1], p[2] + shift * axis[2]];
                    ([add(t[0]), add(t[1]), add(t[2])], *n)
                })
                .collect();
            let surface = classify_curved(&shifted, 0.05).expect("a torus, also translated along its axis");
            let CurvedSurface::Torus { major: got_major, minor: got_minor, .. } = &surface else { panic!("{surface:?}") };
            assert!((*got_major - major).abs() < 0.3, "major {got_major} at {shift}");
            assert!((*got_minor - minor).abs() < 0.2, "minor {got_minor} at {shift}");
        }
    }

    /// A torus segment covering only part of its major circumference (180° of it) still
    /// classifies: the projected corners form an annular sector, so the axis point comes from the
    /// projected normal lines, not from a circle fit of the sector.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_partial_torus_is_classified() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let (major, minor) = (12.0, 3.0);
        let pt = |t: f64, th: f64| -> Vec3 {
            let q = major + minor * th.cos();
            let s = minor * th.sin();
            let radial = [q * t.cos(), q * t.sin()];
            [
                s * axis[0] + radial[0] * e1[0] + radial[1] * e2[0],
                s * axis[1] + radial[0] * e1[1] + radial[1] * e2[1],
                s * axis[2] + radial[0] * e1[2] + radial[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let (nt, nth) = (64, 24);
        let sweep = std::f64::consts::PI;
        for i in 0..nt {
            for j in 0..nth {
                let t0 = sweep * f64::from(i) / f64::from(nt);
                let t1 = sweep * f64::from(i + 1) / f64::from(nt);
                let th0 = 2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nth);
                let th1 = 2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nth);
                for t in [[pt(t0, th0), pt(t0, th1), pt(t1, th1)], [pt(t0, th0), pt(t1, th1), pt(t1, th0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        let surface = classify_curved(&facets, 0.05).expect("a partial torus");
        let CurvedSurface::Torus { major: got_major, minor: got_minor, .. } = &surface else { panic!("{surface:?}") };
        assert!((*got_major - major).abs() < 0.3, "major {got_major}");
        assert!((*got_minor - minor).abs() < 0.2, "minor {got_minor}");
    }

    /// A ring with a square tube cross-section is no torus: its corners lie on the tube circle,
    /// but the flat walls cut far deeper than the sagitta allowance, so the support check rejects
    /// it instead of reporting a torus.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_square_tube_ring_is_no_torus() {
        let tilt = 0.001_f64;
        let axis: Vec3 = [
            (1.0 - tilt * tilt).sqrt() * std::f64::consts::FRAC_1_SQRT_2,
            (1.0 - tilt * tilt).sqrt() * std::f64::consts::FRAC_1_SQRT_2,
            tilt,
        ];
        let ce = cross(axis, [0.0, 0.0, 1.0]);
        let el = length(ce);
        let e1 = ce.map(|c| c / el);
        let e2 = cross(axis, e1);
        let (major, minor) = (12.0, 3.0);
        let pt = |t: f64, th: f64| -> Vec3 {
            let q = major + minor * th.cos();
            let s = minor * th.sin();
            let radial = [q * t.cos(), q * t.sin()];
            [
                s * axis[0] + radial[0] * e1[0] + radial[1] * e2[0],
                s * axis[1] + radial[0] * e1[1] + radial[1] * e2[1],
                s * axis[2] + radial[0] * e1[2] + radial[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let (nt, nth) = (64, 4);
        for i in 0..nt {
            for j in 0..nth {
                let t0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nt);
                let t1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nt);
                let th0 = std::f64::consts::FRAC_PI_4 + 2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nth);
                let th1 = std::f64::consts::FRAC_PI_4 + 2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nth);
                for t in [[pt(t0, th0), pt(t0, th1), pt(t1, th1)], [pt(t0, th0), pt(t1, th1), pt(t1, th0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        let surface = classify_curved(&facets, 0.05);
        assert!(!matches!(surface, Some(CurvedSurface::Torus { .. })), "a square tube ring is no torus: {surface:?}");
    }

    /// A ring with a coarsely polygonal major circumference (4 major-angle subdivisions) is no
    /// torus either: its outer circumferential edge midpoints deviate from the tube circle far
    /// beyond the sagitta allowance, which the 3D support check rejects.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_coarse_major_sweep_ring_is_no_torus() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let (major, minor) = (12.0, 3.0);
        let pt = |t: f64, th: f64| -> Vec3 {
            let q = major + minor * th.cos();
            let s = minor * th.sin();
            let radial = [q * t.cos(), q * t.sin()];
            [
                s * axis[0] + radial[0] * e1[0] + radial[1] * e2[0],
                s * axis[1] + radial[0] * e1[1] + radial[1] * e2[1],
                s * axis[2] + radial[0] * e1[2] + radial[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let (nt, nth) = (4, 24);
        for i in 0..nt {
            for j in 0..nth {
                let t0 = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(nt);
                let t1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / f64::from(nt);
                let th0 = 2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nth);
                let th1 = 2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nth);
                for t in [[pt(t0, th0), pt(t0, th1), pt(t1, th1)], [pt(t0, th0), pt(t1, th1), pt(t1, th0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        let surface = classify_curved(&facets, 0.05);
        assert!(surface.is_none(), "a coarse major sweep ring is no torus: {surface:?}");
    }

    /// An inner-side patch of a coarsely polygonal ring is no torus either: on the torus's
    /// inner side a circumferential chord's midpoint moves away from the tube centre (positive
    /// deviation), so the support check must bound the absolute deviation on both sides.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn an_inner_coarse_patch_is_no_torus() {
        let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
        let e2: Vec3 = [0.0, 0.0, 1.0];
        let (major, minor) = (12.0, 3.0);
        let pt = |t: f64, th: f64| -> Vec3 {
            let q = major + minor * th.cos();
            let s = minor * th.sin();
            let radial = [q * t.cos(), q * t.sin()];
            [
                s * axis[0] + radial[0] * e1[0] + radial[1] * e2[0],
                s * axis[1] + radial[0] * e1[1] + radial[1] * e2[1],
                s * axis[2] + radial[0] * e1[2] + radial[1] * e2[2],
            ]
        };
        let mut facets = Vec::new();
        let (nt, nth) = (4, 24);
        let base = std::f64::consts::PI - 1.5;
        let sweep = 3.0;
        for i in 0..nt {
            for j in 0..nth {
                let t0 = base + sweep * f64::from(i) / f64::from(nt);
                let t1 = base + sweep * f64::from(i + 1) / f64::from(nt);
                let th0 = 2.0 * std::f64::consts::PI * f64::from(j) / f64::from(nth);
                let th1 = 2.0 * std::f64::consts::PI * f64::from(j + 1) / f64::from(nth);
                for t in [[pt(t0, th0), pt(t0, th1), pt(t1, th1)], [pt(t0, th0), pt(t1, th1), pt(t1, th0)]] {
                    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let l = length(n);
                    facets.push((t, n.map(|x| x / l)));
                }
            }
        }
        let surface = classify_curved(&facets, 0.05);
        assert!(!matches!(surface, Some(CurvedSurface::Torus { .. })), "an inner coarse patch is no torus: {surface:?}");
    }

    #[test]
    fn a_plain_box_has_no_cylinder_regions() {
        // The four side faces of a box have their corners on one circle, but their chords cut
        // far deeper than a real cylindrical wall's sagitta, so no cylinder may be reported.
        let mesh = synth::prism(&[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]], &[], 8.0, [0.0; 3]);
        let ir = segment(&facets(&mesh), 0.01);
        assert!(ir.regions.iter().all(|r| matches!(r, SurfaceRegion::Plane { .. })), "{ir:?}");
    }

    #[test]
    fn disjoint_coplanar_faces_are_separate_regions() {
        // two boxes side by side: their top faces are coplanar but share no corner
        let mkbox = |dx: f64| synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [dx, 0.0, 0.0]);
        let mut mesh = mkbox(0.0);
        mesh.triangles.extend(mkbox(20.0).triangles);
        let ir = segment(&facets(&mesh), 0.01);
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
            let ir = segment(&facets(m), 0.001);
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
        let facets = facets(&Mesh::new(vec![t1, t2]));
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
        let ir = segment(&facets(&mesh), 0.001);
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
            let ir = segment(&facets(&mesh), 0.001);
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
        let facets = facets(&mesh);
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
        let facets = facets(&mesh);
        let first = cylinder_regions(&facets, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
        for _ in 0..8 {
            let again = cylinder_regions(&facets, &[[0.0, 0.0, 1.0]], 0.01, 0.001);
            assert_eq!(first, again, "identical input must give identical regions");
        }
    }
}
