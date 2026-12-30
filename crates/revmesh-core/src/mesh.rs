//! Triangle meshes and the measurements recognition is built on.

/// A point or vector in model space, in millimetres.
pub type Vec3 = [f64; 3];

/// One triangle, its corners in counter-clockwise order seen from outside.
pub type Triangle = [Vec3; 3];

/// An axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    /// The smallest corner.
    pub min: Vec3,
    /// The largest corner.
    pub max: Vec3,
}

impl Aabb {
    /// The box's size along each axis.
    #[must_use]
    pub fn size(&self) -> Vec3 {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
}

/// A triangle soup, as STL stores it: every triangle carries its own corners.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// The triangles.
    pub triangles: Vec<Triangle>,
}

impl Mesh {
    /// A mesh of these triangles.
    #[must_use]
    pub fn new(triangles: Vec<Triangle>) -> Self {
        Self { triangles }
    }

    /// The bounding box, or `None` for an empty mesh.
    #[must_use]
    pub fn bounds(&self) -> Option<Aabb> {
        let mut corners = self.triangles.iter().flatten();
        let first = *corners.next()?;
        let mut aabb = Aabb { min: first, max: first };
        for p in corners {
            for ((min, max), value) in aabb.min.iter_mut().zip(aabb.max.iter_mut()).zip(p) {
                *min = min.min(*value);
                *max = max.max(*value);
            }
        }
        Some(aabb)
    }

    /// The enclosed volume in mm³ (divergence theorem). Exact for a closed, consistently oriented
    /// mesh; meaningless otherwise.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let Some([origin, ..]) = self.triangles.first() else { return 0.0 };
        self.triangles.iter().map(|[a, b, c]| dot(sub(*a, *origin), cross(sub(*b, *origin), sub(*c, *origin)))).sum::<f64>() / 6.0
    }

    /// Multiplies every coordinate by `factor` in place (an inch STL read as millimetres).
    pub fn scale_in_place(&mut self, factor: f64) {
        for triangle in &mut self.triangles {
            for point in triangle {
                for value in point {
                    *value *= factor;
                }
            }
        }
    }
}

/// `a - b`.
#[must_use]
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The dot product.
#[must_use]
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The cross product.
#[must_use]
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The Euclidean length.
#[must_use]
pub fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// Rounding steps per millimetre: recognised sizes are rounded to micrometres, because STL stores
/// single-precision floats, so a 35 mm hole position comes back as 35.0000019…, which nobody wants
/// in the parameter panel.
const SNAP_PER_MM: f64 = 1000.0;

/// A coordinate rounded to micrometres, as recognised sizes are: a sum of an offset and a size
/// must not show float noise in the parameter panel. Negative zero becomes `0.0`.
#[must_use]
pub fn snap_mm(value: f64) -> f64 {
    let snapped = (value * SNAP_PER_MM).round() / SNAP_PER_MM;
    if snapped == 0.0 { 0.0 } else { snapped }
}

/// A sketch dimension rounded to 0.1 µm: coarse enough to hide single-precision STL noise
/// (35.0000019 becomes 35), fine enough to keep thin profiles valid (a 0.1 mm high triangle's
/// slanted sides stay 50.0001 mm, not 50, which would collapse the triangle). Negative zero
/// becomes `0.0`.
#[must_use]
pub fn snap_dim(value: f64) -> f64 {
    let snapped = (value * 1e4).round() / 1e4;
    if snapped == 0.0 { 0.0 } else { snapped }
}

/// The length of a sketch's straight side from `a` to `b`, as its driving dimension writes it. A
/// side along X or Y between corners on whole micrometres takes [`snap_dim`]. A slanted side's length is a root (a 2.5 mm chamfer's is
/// 3.535533…), not a number anybody drew, and it places the corner it ends in: rounded to 0.1 µm
/// it moves that corner off the same corner drawn by another sketch of the design, and from
/// 0.78.0 on SolidCraft refuses to join or cut bodies that miss each other by such a hair. So it
/// keeps nanometres, and so does a side along X or Y that ends where it meets a slanted one.
#[must_use]
pub fn side_len(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    let len = dx.hypot(dy);
    // Off a whole micrometre by no more than single precision leaves.
    let whole = |v: f64| (v - snap_mm(v)).abs() <= v.abs().max(1.0) * f64::from(f32::EPSILON);
    let square = (dx.abs() < 1e-9 && whole(a[1]) && whole(b[1])) || (dy.abs() < 1e-9 && whole(a[0]) && whole(b[0]));
    if square { snap_dim(len) } else { (len * 1e6).round() / 1e6 }
}

/// The step sizes a recognised value snaps to, coarsest first. A CAD part's sizes are round
/// numbers (10, 5, 1, 0.5, 0.25, … — the finer steps also keep inch sizes like 6.35 and 3.175
/// exact), while an STL's single-precision floats land a few micrometres off them. Ported from
/// stl-rebuild-solidcraft's `profile::STEPS`.
pub const SNAP_STEPS: [f64; 11] = [10.0, 5.0, 1.0, 0.5, 0.25, 0.1, 0.05, 0.01, 0.005, 0.001, 0.0005];

/// How far a recognised value may move to snap to a round step: 0.005 mm — stl-rebuild's
/// `clamp(0.1 × tolerance, 0.0001, 0.005)` at its 0.05 mm default tolerance, and well inside
/// mesh2cad's minimum deviation limit of 0.1 mm, so a snapped value still passes the check.
pub const SNAP_MOVE_TOL: f64 = 0.005;

/// A recognised size or position rounded to the coarsest of [`SNAP_STEPS`] that moves it by no
/// more than [`SNAP_MOVE_TOL`] and no more than a fifth of the step — a value halfway between
/// two steps (3.175 between 3.17 and 3.18) belongs to a finer one. When no step fits, the value
/// falls back to [`snap_mm`], so float noise never reaches the parameter panel. Negative zero
/// becomes `0.0`.
#[must_use]
pub fn snap_round(value: f64) -> f64 {
    for &step in &SNAP_STEPS {
        let snapped = (value / step).round() * step;
        // Never snap a non-zero value to zero: a 0.004 mm feature is thin but valid.
        if (snapped - value).abs() <= SNAP_MOVE_TOL.min(0.2 * step) && (snapped != 0.0 || value == 0.0) {
            return (snapped * 1e9).round() / 1e9 + 0.0;
        }
    }
    snap_mm(value)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A closed tetrahedron with legs of length `s` along the axes, outward-facing.
    #[allow(clippy::many_single_char_names)]
    pub(crate) fn tetrahedron(s: f64) -> Mesh {
        let o = [0.0, 0.0, 0.0];
        let x = [s, 0.0, 0.0];
        let y = [0.0, s, 0.0];
        let z = [0.0, 0.0, s];
        Mesh::new(vec![[o, y, x], [o, x, z], [o, z, y], [x, y, z]])
    }

    #[test]
    fn tetrahedron_volume_and_bounds() {
        let mesh = tetrahedron(10.0);
        assert!((mesh.volume() - 1000.0 / 6.0).abs() < 1e-9);
        let bounds = mesh.bounds().expect("non-empty");
        assert_eq!(bounds.size(), [10.0, 10.0, 10.0]);
    }

    #[test]
    fn empty_mesh_has_no_bounds() {
        assert!(Mesh::default().bounds().is_none());
        assert!(Mesh::default().volume().abs() < f64::EPSILON);
    }

    #[test]
    fn a_slanted_side_keeps_its_length_to_the_nanometre() {
        // Rounded to 3.5355, the 2.5 mm chamfer's far corner is 24 nm off its place.
        assert_eq!(side_len([0.0, 2.5], [2.5, 0.0]), 3.535_534);
        assert_eq!(side_len([0.0, 0.0], [35.000_001_9, 0.0]), 35.0);
        assert_eq!(side_len([1.0, 2.0], [1.0, 12.000_001]), 10.0);
        // Where a slanted wall ends it, a side along X places that corner just as exactly.
        assert_eq!(side_len([89.903_081_6, 1.0], [94.284, 1.0]), 4.380_918);
    }

    #[test]
    fn snap_round_takes_the_coarsest_fitting_step() {
        assert_eq!(snap_round(35.000_001_9), 35.0);
        assert_eq!(snap_round(10.004), 10.0);
        assert_eq!(snap_round(6.35), 6.35);
        // Halfway between 3.17 and 3.18 belongs to the finer 0.005 step, not 0.01.
        assert_eq!(snap_round(3.175), 3.175);
        // A measured 5.5 mm hole whose facets read 5.4975 snaps to the design value.
        assert_eq!(snap_round(5.4975), 5.5);
        // A value more than the move allowance from any step keeps its micrometre snap.
        assert_eq!(snap_round(10.13), 10.13);
        // A small positive size never snaps to zero: 0.002 skips the zero candidate of the
        // 0.005 step and keeps its micrometre snap, 0.004 rounds up to 0.005.
        assert_eq!(snap_round(0.002), 0.002);
        assert_eq!(snap_round(0.004), 0.005);
        assert_eq!(snap_round(-0.002), -0.002);
        assert_eq!(snap_round(0.0), 0.0);
        assert_eq!(snap_round(-0.0), 0.0);
        assert_eq!(snap_round(-2.4999), -2.5);
    }
}

#[cfg(test)]
mod snap_tests {
    use super::snap_round;

    /// A positive size never snaps to zero: 0.004 mm is thin but valid, and the first iteration
    /// must not accept 0 as the nearest multiple of 10.
    #[test]
    fn snap_round_never_snaps_a_positive_size_to_zero() {
        assert_ne!(snap_round(0.004), 0.0);
        assert!((snap_round(0.004) - 0.005).abs() < 1e-9, "the finer snap keeps the feature: {}", snap_round(0.004));
        assert_eq!(snap_round(0.0), 0.0);
        assert_eq!(snap_round(40.004), 40.0);
    }
}

/// What is wrong with a mesh's geometry and connectivity (RM-010), counted per kind so a report
/// can say how much of a file is unusable and why. Vertices are compared after [`snap_mm`], the
/// same micrometre rounding recognition uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeshDiagnostics {
    /// Corners that are not finite numbers (`nan`/`inf`).
    pub non_finite_corners: usize,
    /// Triangles with two equal corners or zero area.
    pub degenerate_triangles: usize,
    /// Triangles whose three snapped corners already appeared as an earlier triangle.
    pub duplicate_triangles: usize,
    /// Edges exactly one triangle uses: the mesh is open there (a boundary).
    pub boundary_edges: usize,
    /// Edges more than two triangles use: the mesh is non-manifold there.
    pub non_manifold_edges: usize,
    /// Groups of triangles connected through shared edges.
    pub disconnected_components: usize,
}

/// A snapped corner as a hashable key: the rounded micrometre count, so sub-millimetre
/// coordinates keep their precision instead of truncating to whole millimetres.
fn vertex_key(p: Vec3) -> [i64; 3] {
    [
        (snap_mm(p[0]) * SNAP_PER_MM).round() as i64,
        (snap_mm(p[1]) * SNAP_PER_MM).round() as i64,
        (snap_mm(p[2]) * SNAP_PER_MM).round() as i64,
    ]
}

/// The mesh's disconnected components as meshes of their own (RM-026): triangles edge-connected
/// through shared quantised vertices are one component; the result is sorted by each component's
/// first triangle index, so it is deterministic. A connected mesh yields one component (itself).
#[must_use]
pub fn components(mesh: &Mesh) -> Vec<Mesh> {
    use std::collections::HashMap;
    let mut edge_use: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    let mut parent: Vec<usize> = (0..mesh.triangles.len()).collect();
    let find = |parent: &mut Vec<usize>, mut x: usize| {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    };
    for (i, tri) in mesh.triangles.iter().enumerate() {
        if !tri.iter().all(|p| p.iter().all(|v| v.is_finite())) {
            continue;
        }
        let corners: [Vec3; 3] = *tri;
        for e in 0..3 {
            let (a, b) = (vertex_key(corners[e]), vertex_key(corners[(e + 1) % 3]));
            if a == b {
                continue;
            }
            let edge = if a <= b { (a, b) } else { (b, a) };
            match edge_use.get(&edge) {
                Some(&first) => {
                    let (x, y) = (find(&mut parent, first), find(&mut parent, i));
                    if x != y {
                        parent[x] = y;
                    }
                }
                None => {
                    edge_use.insert(edge, i);
                }
            }
        }
    }
    let mut by_root: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..mesh.triangles.len() {
        by_root.entry(find(&mut parent, i)).or_default().push(i);
    }
    let mut comps: Vec<(usize, Mesh)> = by_root
        .into_values()
        .filter_map(|ids| {
            let first = *ids.first()?;
            Some((first, Mesh::new(ids.into_iter().map(|i| mesh.triangles[i]).collect())))
        })
        .collect();
    comps.sort_by_key(|(first, _)| *first);
    comps.into_iter().map(|(_, mesh)| mesh).collect()
}

/// Diagnoses a mesh's geometry and connectivity: non-finite corners, degenerate and duplicate
/// triangles, boundary and non-manifold edges, and disconnected components (RM-010). A clean,
/// closed, consistently oriented single-component mesh diagnoses all-zero.
#[must_use]
pub fn diagnose(mesh: &Mesh) -> MeshDiagnostics {
    use std::collections::HashMap;
    let mut diag = MeshDiagnostics::default();
    let mut edge_use: HashMap<([i64; 3], [i64; 3]), (usize, usize)> = HashMap::new();
    let mut tri_keys: HashMap<[[i64; 3]; 3], usize> = HashMap::new();
    let mut parent: Vec<usize> = (0..mesh.triangles.len()).collect();
    let find = |parent: &mut Vec<usize>, mut x: usize| {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    };
    for (i, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let corners = [a, b, c];
        let mut finite = true;
        for p in corners {
            if p.iter().any(|v| !v.is_finite()) {
                diag.non_finite_corners += 1;
                finite = false;
            }
        }
        // A triangle with a non-finite corner stays out of the topology maps: NaN would cast to
        // integer zero and collide with valid zero-valued vertices, falsely closing edges.
        if !finite {
            continue;
        }
        if length(cross(sub(b, a), sub(c, a))) == 0.0 {
            diag.degenerate_triangles += 1;
        }
        let mut key = [vertex_key(a), vertex_key(b), vertex_key(c)];
        key.sort_unstable();
        if tri_keys.insert(key, i).is_some() {
            diag.duplicate_triangles += 1;
        }
        // Count each distinct nonzero undirected edge once per triangle: a triangle with
        // repeated corners (degenerate) would otherwise count the same edge twice or add a
        // zero-length edge, inflating the topology diagnostics.
        let mut edges: Vec<([i64; 3], [i64; 3])> = Vec::new();
        for e in 0..3 {
            let (first, second) = (vertex_key(corners[e]), vertex_key(corners[(e + 1) % 3]));
            if first == second {
                continue;
            }
            let edge = if first <= second { (first, second) } else { (second, first) };
            if !edges.contains(&edge) {
                edges.push(edge);
            }
        }
        for &edge in &edges {
            let entry = edge_use.entry(edge).or_insert((0, i));
            entry.0 += 1;
            // Union every incident triangle from the second on with the stored representative:
            // three or more triangles on one edge are all edge-connected.
            if entry.0 >= 2 {
                let (x, y) = (find(&mut parent, i), find(&mut parent, entry.1));
                if x != y {
                    parent[x] = y;
                }
            }
        }
    }
    for (n, _) in edge_use.values() {
        match *n {
            1 => diag.boundary_edges += 1,
            2 => {}
            _ => diag.non_manifold_edges += 1,
        }
    }
    let mut roots = std::collections::HashSet::new();
    for (i, tri) in mesh.triangles.iter().enumerate() {
        // Only finite triangles take part in the component count.
        if tri.iter().all(|p| p.iter().all(|v| v.is_finite())) {
            roots.insert(find(&mut parent, i));
        }
    }
    diag.disconnected_components = roots.len();
    diag
}

#[cfg(test)]
mod diagnose_tests {
    use super::{Mesh, components, diagnose};

    /// A closed tetrahedron: the clean case, everything zero.
    fn tetra() -> Mesh {
        let (a, b, c, d) = ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]);
        Mesh::new(vec![[a, b, c], [a, c, d], [a, d, b], [b, d, c]])
    }

    #[test]
    fn a_clean_closed_mesh_diagnoses_all_zero() {
        let d = diagnose(&tetra());
        assert_eq!(d.non_finite_corners, 0);
        assert_eq!(d.degenerate_triangles, 0);
        assert_eq!(d.duplicate_triangles, 0);
        assert_eq!(d.boundary_edges, 0);
        assert_eq!(d.non_manifold_edges, 0);
        assert_eq!(d.disconnected_components, 1);
    }

    #[test]
    fn non_finite_and_degenerate_corners_are_counted() {
        let mut m = tetra();
        m.triangles.push([[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0], [1.0, 1.0, 0.0]]);
        m.triangles.push([[0.0, 0.0, 0.0], [5.0, 5.0, 5.0], [5.0, 5.0, 5.0]]);
        let d = diagnose(&m);
        assert_eq!(d.non_finite_corners, 1);
        assert_eq!(d.degenerate_triangles, 1);
    }

    #[test]
    fn a_duplicate_triangle_is_counted_once() {
        let mut m = tetra();
        m.triangles.push(m.triangles[0]);
        let d = diagnose(&m);
        assert_eq!(d.duplicate_triangles, 1);
    }

    #[test]
    fn a_single_triangle_has_three_boundary_edges() {
        let d = diagnose(&Mesh::new(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]));
        assert_eq!(d.boundary_edges, 3);
        assert_eq!(d.disconnected_components, 1);
    }

    #[test]
    fn three_triangles_on_one_edge_are_non_manifold() {
        let (a, b) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let m = Mesh::new(vec![[a, b, [0.0, 1.0, 0.0]], [a, b, [0.0, 0.0, 1.0]], [a, b, [0.0, -1.0, 0.0]]]);
        let d = diagnose(&m);
        assert_eq!(d.non_manifold_edges, 1);
        assert_eq!(d.boundary_edges, 6);
        // All three triangles share the edge, so they are one component.
        assert_eq!(d.disconnected_components, 1);
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_clean_sub_millimetre_tetrahedron_diagnoses_all_zero() {
        // 0.5 mm legs: vertex keys must keep the micrometre precision, not truncate to 0 mm.
        let (a, b, c, d) = ([0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.5]);
        let m = Mesh::new(vec![[a, b, c], [a, c, d], [a, d, b], [b, d, c]]);
        let d = diagnose(&m);
        assert_eq!(d.duplicate_triangles, 0, "{d:?}");
        assert_eq!(d.non_manifold_edges, 0, "{d:?}");
        assert_eq!(d.disconnected_components, 1, "{d:?}");
        assert_eq!(d.boundary_edges, 0, "{d:?}");
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn a_degenerate_triangle_does_not_inflate_edge_counts() {
        // [a, b, b] repeats the undirected edge (a, b) in its edge loop; it must count once.
        let (a, b, c) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let m = Mesh::new(vec![[a, b, c], [a, b, b]]);
        let d = diagnose(&m);
        assert_eq!(d.degenerate_triangles, 1, "{d:?}");
        assert_eq!(d.non_manifold_edges, 0, "{d:?}");
        assert_eq!(d.boundary_edges, 2, "{d:?}");
        assert_eq!(d.disconnected_components, 1, "{d:?}");
    }

    #[test]
    fn a_nan_triangle_stays_out_of_the_topology() {
        // NaN would cast to key zero and collide with the valid triangle's (0,0,0) corner,
        // falsely reporting a duplicate and closing its boundary edges.
        let valid = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let broken = [[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let d = diagnose(&Mesh::new(vec![valid, broken]));
        assert_eq!(d.non_finite_corners, 1, "{d:?}");
        assert_eq!(d.duplicate_triangles, 0, "{d:?}");
        assert_eq!(d.boundary_edges, 3, "{d:?}");
        assert_eq!(d.disconnected_components, 1, "{d:?}");
    }

    #[test]
    fn disconnected_components_are_counted() {
        let mut m = tetra();
        m.triangles.push([[100.0, 100.0, 100.0], [101.0, 100.0, 100.0], [100.0, 101.0, 100.0]]);
        let d = diagnose(&m);
        assert_eq!(d.disconnected_components, 2);
    }

    #[test]
    fn components_are_sorted_by_first_triangle_index_even_when_corners_tie() {
        // Two triangles sharing only one corner: their vertex-key sort keys tie, so ordering must
        // come from the original triangle index, not the geometry.
        let shared = [0.0, 0.0, 0.0];
        let t0 = [shared, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let t1 = [shared, [0.0, 0.0, 1.0], [-1.0, -1.0, 0.0]];
        let mesh = Mesh::new(vec![t0, t1]);
        for _ in 0..100 {
            let comps = components(&mesh);
            assert_eq!(comps.len(), 2);
            assert_eq!(comps[0].triangles, vec![t0], "index 0 sorts first despite the tied corner");
            assert_eq!(comps[1].triangles, vec![t1]);
        }
    }
}
