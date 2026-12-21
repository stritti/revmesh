//! Weighted occupancy and signed residual scorer (roadmap 12.1, RM-045): compare a target mesh
//! and a candidate solid on a shared sample domain, as the [feature
//! search](https://stritti.github.io/revmesh/guide/feature-search) defines it — without building a
//! closed residual mesh, and without letting the two error directions cancel as they can in a
//! signed volume difference.
//!
//! Both meshes are sampled on the same axis-aligned grid of cells, every cell carrying the same
//! weight (its volume). Each cell's occupancy is decided by a deterministic parity ray cast
//! through the mesh — first along +X, and when that ray grazes an edge or a triangle lying in it
//! along +Y, then +Z; a cell no axis can decide is [`Occupancy::Unknown`]. Parity is only trusted
//! through a closed connected component: a ray that crosses a triangle of a component with an
//! open edge (an edge no second triangle shares) cannot enclose anything reliably, and the cell
//! it would decide is [`Occupancy::Unknown`], not invented material — a ray that crosses nothing
//! is empty everywhere it runs. The score reports the unknown share.
//!
//! The score is the weighted intersection over union and the two signed residual errors,
//! computed only over cells both meshes could classify:
//!
//! - `IoU(T,C) = Σ wᵢ·[Tᵢ ∧ Cᵢ] / Σ wᵢ·[Tᵢ ∨ Cᵢ]`
//! - `E₊ = Σ wᵢ·[Tᵢ ∧ ¬Cᵢ] / Σ wᵢ·[Tᵢ]` (missing material, `M⁺ = T ∖ C`)
//! - `E₋ = Σ wᵢ·[Cᵢ ∧ ¬Tᵢ] / Σ wᵢ·[Tᵢ]` (excess material, `M⁻ = C ∖ T`)
//!
//! A zero denominator is `None` — unknown, never a perfect score. The scorer ranks hypotheses; it
//! never accepts one: the outcome contract (roadmap 12.4) and the fidelity gates decide that.
//! A fixed grid alone cannot see features thinner than its cells — the thin-wall fixtures pin
//! that limit — and refining around thin walls and small holes is the search's work (roadmap
//! 12.2/12.3), not the scorer's.

use std::collections::HashMap;

use crate::mesh::{Aabb, Mesh, Triangle, Vec3};

/// The largest field this scorer samples: the budget's hard bound (RM-004). A larger request is
/// scaled down to (near-)cubic cells of the same domain.
pub const MAX_SAMPLES: usize = 1 << 21;

/// The most cells along one axis, whatever the domain's proportions.
pub const MAX_SAMPLES_PER_AXIS: usize = 256;

/// A projected triangle area below this is a sliver lying in the ray's direction: not a crossing
/// a parity count can trust (in mm², as the meshes are in millimetres).
const SLIVER_AREA: f64 = 1e-12;

/// A barycentric coordinate (a share of the triangle) or a crossing distance (in mm) within this
/// band of an edge or of the sample point marks a hit too close to trust: the axis is skipped,
/// never counted either way.
const GRAZE: f64 = 1e-9;

/// The most triangle registrations the column index holds before it is dropped for full-mesh
/// scans: a triangle lands in every y-z bucket its extent overlaps, so broad faces expand the
/// index beyond the field's own cell budget. The fallback costs time (every cell scans every
/// triangle), never memory.
const MAX_BUCKET_ENTRIES: usize = 1 << 22;

/// A cell's occupancy: solid material, empty space, or not decidable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occupancy {
    /// The point is inside the mesh: an odd number of crossings up the ray.
    Solid,
    /// The point is outside the mesh: an even number of crossings.
    Empty,
    /// The point could not be classified: every axis's ray was degenerate, or crossed a triangle
    /// of a component that does not close. Never scored as material or its absence.
    Unknown,
}

/// One mesh's occupancy on a shared sample domain: the domain, the grid, and one label per cell
/// in row-major order (`x` fastest, then `y`, then `z`).
#[derive(Debug, Clone, PartialEq)]
pub struct SampleField {
    /// The sampled box, in millimetres.
    domain: Aabb,
    /// The cells along each axis; their product is at most [`MAX_SAMPLES`].
    grid: [usize; 3],
    /// One label per cell.
    labels: Vec<Occupancy>,
}

impl SampleField {
    /// Samples `mesh` on `grid` cells over `domain`, deciding each cell by parity ray casts (see
    /// the module docs). The grid is capped at [`MAX_SAMPLES_PER_AXIS`] per axis and scaled down
    /// to [`MAX_SAMPLES`] cells overall, so the cost stays bounded for any input.
    #[must_use]
    pub fn sample(mesh: &Mesh, domain: Aabb, grid: [usize; 3]) -> Self {
        let grid = capped_grid(grid);
        let size = domain.size();
        let cell = [size[0] / grid[0] as f64, size[1] / grid[1] as f64, size[2] / grid[2] as f64];
        let uncertain = uncertain_components(mesh);
        let index = ColumnIndex::new(mesh, &domain, cell, grid);
        let mut labels = Vec::with_capacity(grid[0] * grid[1] * grid[2]);
        for iz in 0..grid[2] {
            for iy in 0..grid[1] {
                for ix in 0..grid[0] {
                    let centre = [
                        domain.min[0] + (ix as f64 + 0.5) * cell[0],
                        domain.min[1] + (iy as f64 + 0.5) * cell[1],
                        domain.min[2] + (iz as f64 + 0.5) * cell[2],
                    ];
                    let column = index.as_ref().map(|index| index.column_indices(iy, iz));
                    labels.push(cell_label(mesh, column, centre, &uncertain));
                }
            }
        }
        Self { domain, grid, labels }
    }

    /// The sampled domain.
    #[must_use]
    pub fn domain(&self) -> &Aabb {
        &self.domain
    }

    /// The grid: the cells along each axis.
    #[must_use]
    pub fn grid(&self) -> [usize; 3] {
        self.grid
    }

    /// One cell's label, in row-major order.
    #[must_use]
    pub fn label(&self, x: usize, y: usize, z: usize) -> Occupancy {
        self.labels[(z * self.grid[1] + y) * self.grid[0] + x]
    }

    /// Whether the two fields sample the same domain on the same grid, so [`score`] can compare
    /// them cell by cell.
    #[must_use]
    pub fn comparable(&self, other: &Self) -> bool {
        self.domain == other.domain && self.grid == other.grid
    }

    /// The union of this field and `other`, a field on the same domain and grid: a cell is
    /// solid where either field is solid, unknown where either is unknown, empty only where
    /// both are empty. Assembling solids by concatenating their meshes welds shared boundary
    /// edges to an incidence of four, which [`SampleField::sample`] distrusts as an unclosed
    /// component — unioning the occupancies of independently closed solids keeps the assembly
    /// scorable.
    ///
    /// # Panics
    ///
    /// Panics when the fields are not comparable: the caller samples them on one domain and
    /// grid.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        assert!(self.comparable(other), "fields must share domain and grid");
        let labels = self
            .labels
            .iter()
            .zip(&other.labels)
            .map(|(a, b)| match (a, b) {
                (Occupancy::Solid, _) | (_, Occupancy::Solid) => Occupancy::Solid,
                (Occupancy::Unknown, _) | (_, Occupancy::Unknown) => Occupancy::Unknown,
                _ => Occupancy::Empty,
            })
            .collect();
        Self { domain: self.domain, grid: self.grid, labels }
    }
}

/// The weighted comparison of a target and a candidate on a shared sample domain (see the module
/// docs for the definitions). Every share is a weight fraction, `0..=1`; a metric whose
/// denominator is zero is `None`, unknown — never a perfect score. The `unknown_share` is the
/// fraction of the field's weight that could not be compared: a cell unknown in either mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResidualScore {
    /// The weighted intersection over union of the two occupancies.
    pub iou: Option<f64>,
    /// Missing material: the weight of cells the target fills and the candidate does not, as a
    /// fraction of the target's weight (`E₊`).
    pub missing: Option<f64>,
    /// Excess material: the weight of cells the candidate fills and the target does not, as a
    /// fraction of the target's weight (`E₋`).
    pub excess: Option<f64>,
    /// The weight share of cells unknown in either mesh, excluded from every other metric.
    pub unknown_share: f64,
}

/// Scores `candidate` against `target` (see the module docs). `None` when the two fields are not
/// on the same domain and grid, or the domain is flat (a zero-length axis gives every cell zero
/// weight): there is nothing honest to compare then.
#[must_use]
pub fn score(target: &SampleField, candidate: &SampleField) -> Option<ResidualScore> {
    if !target.comparable(candidate) || !target.domain.size().iter().all(|&s| s > 0.0) {
        return None;
    }
    let size = target.domain.size();
    let weight = size[0] / target.grid[0] as f64 * size[1] / target.grid[1] as f64 * size[2] / target.grid[2] as f64;
    let mut target_weight = 0.0;
    let mut intersection = 0.0;
    let mut union = 0.0;
    let mut missing = 0.0;
    let mut excess = 0.0;
    let mut unknown = 0.0;
    for (t, c) in target.labels.iter().zip(&candidate.labels) {
        let (Some(t), Some(c)) = (decided(*t), decided(*c)) else {
            unknown += weight;
            continue;
        };
        if t {
            target_weight += weight;
        }
        if t && c {
            intersection += weight;
        }
        if t || c {
            union += weight;
        }
        if t && !c {
            missing += weight;
        }
        if c && !t {
            excess += weight;
        }
    }
    let total = weight * target.labels.len() as f64;
    Some(ResidualScore {
        iou: positive(union).map(|union| intersection / union),
        missing: positive(target_weight).map(|target| missing / target),
        excess: positive(target_weight).map(|target| excess / target),
        unknown_share: unknown / total,
    })
}

/// `Some(true)` for solid, `Some(false)` for empty, `None` for unknown.
fn decided(occupancy: Occupancy) -> Option<bool> {
    match occupancy {
        Occupancy::Solid => Some(true),
        Occupancy::Empty => Some(false),
        Occupancy::Unknown => None,
    }
}

/// `Some(v)` when `v` is a usable denominator (positive), `None` when the metric is unknown.
fn positive(v: f64) -> Option<f64> {
    (v > 0.0).then_some(v)
}

/// The grid capped to the budget: at most [`MAX_SAMPLES_PER_AXIS`] per axis, and scaled down to
/// (near-)cubic cells when the product exceeds [`MAX_SAMPLES`].
fn capped_grid(grid: [usize; 3]) -> [usize; 3] {
    let grid = grid.map(|n| n.clamp(1, MAX_SAMPLES_PER_AXIS));
    let cells = (grid[0] * grid[1] * grid[2]) as f64;
    if cells <= MAX_SAMPLES as f64 {
        return grid;
    }
    let factor = (MAX_SAMPLES as f64 / cells).cbrt();
    grid.map(|n| {
        // The floor of a positive product, clamped to at least one cell: a sign loss is
        // impossible, and the clamp keeps the truncation honest.
        #[allow(clippy::cast_sign_loss)]
        let scaled = (n as f64 * factor).floor().max(1.0) as u64;
        usize::try_from(scaled).unwrap_or(1)
    })
}

/// The triangles bucketed by the y-z column cells they can cross, so an X-ray column gathers its
/// candidates once instead of scanning the whole mesh per point.
struct ColumnIndex {
    /// The triangles whose y-z bounding box overlaps each column cell, keyed by `(iy, iz)`.
    buckets: HashMap<(usize, usize), Vec<usize>>,
}

impl ColumnIndex {
    /// Buckets `mesh`'s triangles by every y-z column cell their y-z bounding box overlaps;
    /// `None` when the registrations would exceed [`MAX_BUCKET_ENTRIES`] (broad faces along X
    /// expand the index past the field's own budget) — the caller then scans the whole mesh per
    /// cell, which costs time, never memory.
    fn new(mesh: &Mesh, domain: &Aabb, cell: Vec3, grid: [usize; 3]) -> Option<Self> {
        let mut buckets: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        let mut entries = 0usize;
        let span = |min: f64, max: f64, axis: usize, cells: usize| {
            let cell = cell[axis].max(1e-12);
            let lo = (((min - domain.min[axis]) / cell).floor() as isize).max(0).cast_unsigned();
            let hi = (((max - domain.min[axis]) / cell).floor() as isize).clamp(0, cells.cast_signed() - 1).cast_unsigned();
            lo..=hi
        };
        for (index, triangle) in mesh.triangles.iter().enumerate() {
            let mut min = [f64::INFINITY; 2];
            let mut max = [f64::NEG_INFINITY; 2];
            for point in triangle {
                for (axis, value) in [(1, point[1]), (2, point[2])] {
                    min[axis - 1] = min[axis - 1].min(value);
                    max[axis - 1] = max[axis - 1].max(value);
                }
            }
            for iy in span(min[0], max[0], 1, grid[1]) {
                for iz in span(min[1], max[1], 2, grid[2]) {
                    entries += 1;
                    if entries > MAX_BUCKET_ENTRIES {
                        return None;
                    }
                    buckets.entry((iy, iz)).or_default().push(index);
                }
            }
        }
        Some(Self { buckets })
    }

    /// The triangles that can cross the X-ray through the column cell `(iy, iz)`, by mesh index.
    fn column_indices(&self, iy: usize, iz: usize) -> &[usize] {
        self.buckets.get(&(iy, iz)).map_or(&[][..], |indices| indices)
    }
}

/// One cell's occupancy: a parity count up the first axis whose ray crosses no triangle of an
/// open component and grazes nothing; [`Occupancy::Unknown`] when no axis decides. The +X pass
/// uses the column's bucketed triangle indices when the index exists (a column with no triangles
/// is decided empty at once — the ray crosses nothing); without an index every axis scans the
/// whole mesh, and a degenerate axis retries along the next one.
fn cell_label(mesh: &Mesh, x_column: Option<&[usize]>, centre: Vec3, uncertain: &[bool]) -> Occupancy {
    for axis in 0..3 {
        if axis == 0
            && let Some(column) = x_column
            && column.is_empty()
        {
            return Occupancy::Empty;
        }
        let candidates: Box<dyn Iterator<Item = usize> + '_> = match (axis, x_column) {
            (0, Some(column)) => Box::new(column.iter().copied()),
            _ => Box::new(0..mesh.triangles.len()),
        };
        let mut crossings = 0;
        let mut degenerate = false;
        let mut uncertain_crossing = false;
        for index in candidates {
            match cross_line(&mesh.triangles[index], centre, axis) {
                Hit::Miss => {}
                Hit::Graze => degenerate = true,
                Hit::Cross(crossing) => {
                    if crossing.abs() <= GRAZE {
                        degenerate = true;
                    } else {
                        // The line crosses the triangle; the parity counts the crossings above
                        // the point (a closed component crosses as many below). A crossing of a
                        // component that does not close makes the cell unknown whichever side it
                        // is on: parity through an open boundary invents material.
                        if crossing > 0.0 {
                            crossings += 1;
                        }
                        if uncertain[index] {
                            uncertain_crossing = true;
                        }
                    }
                }
            }
        }
        if uncertain_crossing {
            return Occupancy::Unknown;
        }
        if !degenerate {
            return if crossings % 2 == 1 { Occupancy::Solid } else { Occupancy::Empty };
        }
    }
    Occupancy::Unknown
}

/// What one triangle does to the line through `point` along `axis`.
enum Hit {
    /// The line misses the triangle's projection.
    Miss,
    /// The line grazes the triangle (an edge, a vertex, a sliver lying in the ray's direction, or
    /// the point on the triangle's plane): not counted, the axis is skipped.
    Graze,
    /// The line crosses the triangle; the signed crossing distance along the axis, in mm.
    Cross(f64),
}

/// Whether the line through `point` along `axis` crosses `triangle`, by the triangle's projection
/// onto the plane perpendicular to the axis (the crossing's barycentric coordinates decide;
/// anything within [`GRAZE`] of an edge is a graze, never a counted crossing).
#[allow(clippy::many_single_char_names)] // the projected corner coordinates u, v, q and the weights w, as in the geometry
fn cross_line(triangle: &Triangle, point: Vec3, axis: usize) -> Hit {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let q = [[triangle[0][u], triangle[0][v]], [triangle[1][u], triangle[1][v]], [triangle[2][u], triangle[2][v]]];
    let area = turn(q[0], q[1], q[2]);
    if area.abs() < SLIVER_AREA {
        // A sliver lying in the ray's direction: the line can only run inside it, which no
        // parity count trusts. It grazes when the point lies in the sliver's extent.
        let inside_extent = (0..2).all(|i| {
            let (lo, hi) = (q.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min), q.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max));
            point[[u, v][i]] >= lo && point[[u, v][i]] <= hi
        });
        return if inside_extent { Hit::Graze } else { Hit::Miss };
    }
    let w = [turn(q[1], q[2], [point[u], point[v]]), turn(q[2], q[0], [point[u], point[v]]), turn(q[0], q[1], [point[u], point[v]])];
    let w = [w[0] / area, w[1] / area, w[2] / area];
    // The barycentric coordinates of the point in the projected triangle; all above the graze
    // band is a crossing, all above its negative is a graze, anything else a miss.
    let inside = w[0] >= GRAZE && w[1] >= GRAZE && w[2] >= GRAZE;
    let grazing = w[0] >= -GRAZE && w[1] >= -GRAZE && w[2] >= -GRAZE;
    if inside {
        let t =
            w[0] * (triangle[0][axis] - point[axis]) + w[1] * (triangle[1][axis] - point[axis]) + w[2] * (triangle[2][axis] - point[axis]);
        Hit::Cross(t)
    } else if grazing {
        Hit::Graze
    } else {
        Hit::Miss
    }
}

/// Twice the signed area of the triangle `(a, b, c)` in 2D.
fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether each triangle belongs to a connected component that does not close: an edge no
/// second triangle shares leaves the component open, and a parity ray through an open component
/// invents material, so every crossing of an open component makes the cell it would decide
/// [`Occupancy::Unknown`]. Triangles are joined by their shared edges; vertices are matched by
/// their exact bit patterns (`-0.0` canonicalised to `0.0`): these meshes are tessellated solids
/// whose shared corners repeat exactly, and a welded-tolerance pass would blur thin features
/// instead.
fn uncertain_components(mesh: &Mesh) -> Vec<bool> {
    let mut edges: HashMap<[u64; 6], Vec<usize>> = HashMap::new();
    for (index, triangle) in mesh.triangles.iter().enumerate() {
        for (a, b) in [(triangle[0], triangle[1]), (triangle[1], triangle[2]), (triangle[2], triangle[0])] {
            edges.entry(edge(a, b)).or_default().push(index);
        }
    }
    let mut parent: Vec<usize> = (0..mesh.triangles.len()).collect();
    for triangles in edges.values() {
        for pair in triangles.windows(2) {
            let (a, b) = (find(&mut parent, pair[0]), find(&mut parent, pair[1]));
            if a != b {
                parent[a] = b;
            }
        }
    }
    // A component is closed only when every one of its edges is shared by exactly two of its
    // triangles; more than two (a non-manifold fan) is as little a boundary as one.
    let mut closed = vec![true; mesh.triangles.len()];
    for triangles in edges.values() {
        if triangles.len() != 2 {
            for &triangle in triangles {
                closed[find(&mut parent, triangle)] = false;
            }
        }
    }
    (0..mesh.triangles.len()).map(|triangle| !closed[find(&mut parent, triangle)]).collect()
}

/// The union-find root of `triangle` in `parent`, halving every path it walks.
fn find(parent: &mut [usize], mut triangle: usize) -> usize {
    while parent[triangle] != triangle {
        parent[triangle] = parent[parent[triangle]];
        triangle = parent[triangle];
    }
    triangle
}

/// One edge as a sortable key: the two vertices in ascending order, `-0.0` canonicalised to
/// `0.0` so a shared corner never gets two keys for the same place.
fn edge(a: Vec3, b: Vec3) -> [u64; 6] {
    let canonical = |mut p: Vec3| {
        for value in &mut p {
            if *value == 0.0 {
                *value = 0.0;
            }
        }
        p
    };
    let (lo, hi) = if a < b { (canonical(a), canonical(b)) } else { (canonical(b), canonical(a)) };
    let bits = |p: Vec3| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
    let (lo, hi) = (bits(lo), bits(hi));
    [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::volume_matches;
    use crate::mesh::Mesh;
    use crate::recognize::{HoleSpec, PlateSpec};
    use crate::synth;

    /// A closed axis-aligned block `x`×`y`×`z` with its corner at `at`, as the check tests build
    /// one: twelve triangles, every edge shared by two faces.
    fn block(x: f64, y: f64, z: f64, at: [f64; 3]) -> Mesh {
        let p = |i: f64, j: f64, k: f64| [at[0] + i * x, at[1] + j * y, at[2] + k * z];
        let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
        let faces = [
            quad(p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)),
            quad(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)),
            quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)),
            quad(p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)),
            quad(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)),
            quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)),
        ];
        Mesh::new(faces.concat())
    }

    /// A plate spec with one through hole `d` at `(x, y)`, as the RM-003 negative builds it.
    fn plate_with_hole(x: f64) -> PlateSpec {
        PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: Vec::new(),
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        }
    }

    /// The smallest box holding both meshes, grown by asymmetric slivers on each side: the
    /// shared sample domain. The slivers keep the cells' centres from ever coinciding across
    /// axes, so a centre never lies on a face diagonal of a tessellated solid — which would be a
    /// legitimate `Unknown` (all three axes graze), but not what these tests measure.
    fn domain(a: &Mesh, b: &Mesh) -> Aabb {
        let bounds = |m: &Mesh| m.bounds().expect("a mesh has bounds");
        let (a, b) = (bounds(a), bounds(b));
        Aabb {
            min: [a.min[0].min(b.min[0]) - 0.3, a.min[1].min(b.min[1]) - 0.7, a.min[2].min(b.min[2]) - 1.1],
            max: [a.max[0].max(b.max[0]) + 0.2, a.max[1].max(b.max[1]) + 0.4, a.max[2].max(b.max[2]) + 0.6],
        }
    }

    /// Both meshes sampled on the same domain and grid.
    fn fields(target: &Mesh, candidate: &Mesh, grid: [usize; 3]) -> (SampleField, SampleField) {
        let domain = domain(target, candidate);
        (SampleField::sample(target, domain, grid), SampleField::sample(candidate, domain, grid))
    }

    #[test]
    fn an_empty_mesh_is_empty_everywhere_and_scores_unknown_not_perfect() {
        let empty = Mesh::default();
        let solid = block(10.0, 10.0, 10.0, [0.0; 3]);
        let domain = Aabb { min: [-0.3, -0.7, -1.1], max: [10.2, 10.4, 9.6] };
        let target = SampleField::sample(&empty, domain, [8, 8, 8]);
        let candidate = SampleField::sample(&solid, domain, [8, 8, 8]);
        let score = score(&target, &candidate).expect("the same domain and grid");
        // The target holds no material: the residual errors are unknown (a zero denominator),
        // never a perfect zero, and the union is the candidate alone.
        assert_eq!(score.missing, None);
        assert_eq!(score.excess, None);
        assert_eq!(score.iou, Some(0.0));
        assert_eq!(score.unknown_share, 0.0, "a closed box decides every cell");
    }

    #[test]
    fn identical_meshes_score_perfectly() {
        let part = block(10.0, 10.0, 10.0, [0.0; 3]);
        let (target, candidate) = fields(&part, &part, [8, 8, 8]);
        let score = score(&target, &candidate).expect("the same domain and grid");
        assert_eq!(score.iou, Some(1.0));
        assert_eq!(score.missing, Some(0.0));
        assert_eq!(score.excess, Some(0.0));
        assert_eq!(score.unknown_share, 0.0);
        // The sampled solid is the block up to the boundary cells' quantisation (a cell layer,
        // about 5% of a 10 mm cube — the field's resolution, not a fidelity claim).
        let sampled = candidate_volume(&target);
        assert!((sampled - part.volume()).abs() / part.volume() < 0.1, "sampled {sampled} vs {}", part.volume());
    }

    /// The scorer's own volume of the sampled solid, as a sanity check: the solid cells' weight.
    fn candidate_volume(field: &SampleField) -> f64 {
        let size = field.domain().size();
        let weight = size[0] / field.grid()[0] as f64 * size[1] / field.grid()[1] as f64 * size[2] / field.grid()[2] as f64;
        field.labels.iter().filter(|l| **l == Occupancy::Solid).count() as f64 * weight
    }

    #[test]
    fn the_labels_follow_the_solid() {
        let part = block(10.0, 10.0, 10.0, [0.0; 3]);
        let domain = domain(&part, &part);
        let field = SampleField::sample(&part, domain, [12, 12, 12]);
        let centre = |x: usize, y: usize, z: usize| {
            let cell = (domain.max[0] - domain.min[0]) / 12.0;
            [
                (domain.min[0] + (x as f64 + 0.5) * cell),
                (domain.min[1] + (y as f64 + 0.5) * cell),
                (domain.min[2] + (z as f64 + 0.5) * cell),
            ]
        };
        // Cells centred inside the block are solid; ones centred in the grown slivers are empty.
        let (mut inside, mut outside) = (None, None);
        'cells: for x in 0..12 {
            for y in 0..12 {
                for z in 0..12 {
                    let [cx, cy, cz] = centre(x, y, z);
                    let cell = field.label(x, y, z);
                    let within = (0.5..=9.5).contains(&cx) && (0.5..=9.5).contains(&cy) && (0.5..=9.5).contains(&cz);
                    let beyond = [cx, cy, cz].iter().any(|c| !(0.0..=10.0).contains(c));
                    assert!(within || !beyond || cell != Occupancy::Solid, "a cell outside the block is {cell:?}");
                    assert!(!within || cell == Occupancy::Solid || cell == Occupancy::Unknown, "a cell inside the block is {cell:?}");
                    if within && cell == Occupancy::Solid {
                        inside.get_or_insert((x, y, z));
                    }
                    if beyond && cell == Occupancy::Empty {
                        outside.get_or_insert((x, y, z));
                    }
                    if inside.is_some() && outside.is_some() {
                        break 'cells;
                    }
                }
            }
        }
        assert!(inside.is_some(), "some cell is solid");
        assert!(outside.is_some(), "some cell is empty");
    }

    /// RM-045's adversarial negative: a hole moved sideways keeps the volume exactly — the
    /// volume gate passes it — but the two residual errors cannot cancel each other as the signed
    /// volume difference does. Both directions see the wrong hole.
    #[test]
    fn an_equal_volume_wrong_hole_cannot_cancel() {
        let target = synth::plate(&plate_with_hole(30.0), 16, [0.0; 3]);
        let wrong = synth::plate(&plate_with_hole(40.0), 16, [0.0; 3]);
        assert!(volume_matches(wrong.volume(), target.volume()), "a moved through hole keeps the volume");
        let (target, candidate) = fields(&target, &wrong, [64, 48, 8]);
        let score = score(&target, &candidate).expect("the same domain and grid");
        // Missing and excess are both significant: the hole's old position is missing material,
        // its new position is excess, and neither nets out.
        assert!(score.missing.expect("the plate has material") > 0.01, "missing: {score:?}");
        assert!(score.excess.expect("the plate has material") > 0.01, "excess: {score:?}");
        assert!(score.iou.expect("there is material") < 0.99, "iou: {score:?}");
        assert_eq!(score.unknown_share, 0.0, "a closed plate decides every cell");
    }

    /// A slit thicker than the cells is missing material the scorer sees — the thin-wall positive.
    #[test]
    fn a_thin_wall_is_detected_when_thicker_than_the_cells() {
        let target = block(20.0, 20.0, 20.0, [0.0; 3]);
        // The candidate misses the 0.6 mm slab between z = 9.7 and z = 10.3.
        let candidate = Mesh::new(
            block(20.0, 20.0, 9.7, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(20.0, 20.0, 9.7, [0.0, 0.0, 10.3]).triangles.iter())
                .copied()
                .collect(),
        );
        let (target, candidate) = fields(&target, &candidate, [40, 40, 40]);
        let score = score(&target, &candidate).expect("the same domain and grid");
        let missing = score.missing.expect("the block has material");
        assert!(missing > 0.01, "the 0.6 mm slab is missing material: {score:?}");
        assert_eq!(score.excess, Some(0.0));
        // The share follows the geometry up to the grid's quantisation: the domain grown by
        // the test's slivers makes one 0.5425 mm z-row fall inside the 0.6 mm slit, so the
        // missing share is that row's share of the 20.6 mm domain, about 2.7%.
        assert!((missing - 0.027).abs() < 0.01, "the share follows the geometry: {score:?}");
    }

    /// A feature thinner than the cells falls between the samples: the score cannot see it. That
    /// is the fixed grid's limit, pinned here — refining around thin walls is the search's work
    /// (roadmap 12.2/12.3), not the scorer's.
    #[test]
    fn a_sub_cell_thin_wall_aliases_away() {
        let target = block(20.0, 20.0, 20.0, [0.0; 3]);
        // The 0.2 mm slit between z = 9.75 and z = 9.95: no cell centre of the grown domain
        // falls inside it (the nearest sit at 9.48 and 10.02), so the samples cannot see it.
        let candidate = Mesh::new(
            block(20.0, 20.0, 9.75, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(20.0, 20.0, 10.05, [0.0, 0.0, 9.95]).triangles.iter())
                .copied()
                .collect(),
        );
        let (target, candidate) = fields(&target, &candidate, [40, 40, 40]);
        let score = score(&target, &candidate).expect("the same domain and grid");
        assert_eq!(score.missing, Some(0.0), "a 0.2 mm slit between the cell centres is not sampled");
        assert_eq!(score.iou, Some(1.0));
    }

    /// An open mesh does not enclose its boundary: the cells whose rays cross a triangle at an
    /// open edge are unknown, and the score reports their share instead of inventing material.
    #[test]
    fn an_open_mesh_leaves_its_boundary_unknown() {
        let mut open = block(10.0, 10.0, 10.0, [0.0; 3]);
        // Drop the top face: the two triangles with z = 10 everywhere.
        open.triangles.retain(|t| t.iter().any(|p| p[2] < 10.0));
        let shared = domain(&open, &block(10.0, 10.0, 10.0, [0.0; 3]));
        let field = SampleField::sample(&open, shared, [10, 10, 10]);
        let unknown = field.labels.iter().filter(|l| **l == Occupancy::Unknown).count();
        assert!(unknown > 0, "the open rim's columns are unknown");
        // A closed box of the same size leaves nothing unknown.
        let closed = SampleField::sample(&block(10.0, 10.0, 10.0, [0.0; 3]), shared, [10, 10, 10]);
        assert_eq!(closed.labels.iter().filter(|l| **l == Occupancy::Unknown).count(), 0);
        // Scoring the open mesh against the closed one reports the unknown share honestly.
        let score = score(&closed, &field).expect("the same domain and grid");
        assert!(score.unknown_share > 0.0, "{score:?}");
    }

    #[test]
    fn the_budget_caps_the_grid() {
        let part = block(10.0, 10.0, 10.0, [0.0; 3]);
        let field = SampleField::sample(&part, part.bounds().expect("bounds"), [4096, 4096, 4096]);
        let grid = field.grid();
        assert_eq!(grid, [128, 128, 128], "the axis cap then the volume cap halve every axis");
        assert!(grid[0] * grid[1] * grid[2] <= MAX_SAMPLES);
        // A domain flat in one axis still caps the same way: the budget is about cells, not
        // extents.
        let flat = SampleField::sample(&part, Aabb { min: [0.0; 3], max: [100.0, 100.0, 0.0] }, [512, 512, 512]);
        assert!(flat.grid().iter().all(|&n| (1..=MAX_SAMPLES_PER_AXIS).contains(&n)));
        assert!(flat.grid()[0] * flat.grid()[1] * flat.grid()[2] <= MAX_SAMPLES);
    }

    #[test]
    fn fields_on_different_domains_or_grids_are_not_compared() {
        let part = block(10.0, 10.0, 10.0, [0.0; 3]);
        let a = SampleField::sample(&part, part.bounds().expect("bounds"), [8, 8, 8]);
        let b = SampleField::sample(&part, part.bounds().expect("bounds"), [9, 8, 8]);
        let c = SampleField::sample(&part, Aabb { min: [0.0; 3], max: [11.0, 10.0, 10.0] }, [8, 8, 8]);
        assert!(score(&a, &b).is_none(), "another grid is not the same sample locations");
        assert!(score(&a, &c).is_none(), "another domain is not the same sample locations");
        assert!(!a.comparable(&b) && !a.comparable(&c) && a.comparable(&a));
    }

    /// A ray through an open component cannot be trusted anywhere it crosses the component:
    /// the review's case — a point outside a box that misses one face must not come back solid
    /// from the parity of the faces it does cross.
    #[test]
    fn an_open_component_invents_no_material_outside_the_part() {
        let mut open = block(10.0, 10.0, 10.0, [0.0; 3]);
        // Drop the x = 0 face: the remaining shell is one component with an open rim.
        open.triangles.retain(|t| t.iter().any(|p| p[0] > 0.0));
        let shared = domain(&open, &open);
        let field = SampleField::sample(&open, shared, [12, 12, 12]);
        // No cell centred outside the block is solid, whatever its rays cross.
        let size = shared.size();
        let cell = [size[0] / 12.0, size[1] / 12.0, size[2] / 12.0];
        for iz in 0..12 {
            for iy in 0..12 {
                for ix in 0..12 {
                    let centre = [
                        shared.min[0] + (ix as f64 + 0.5) * cell[0],
                        shared.min[1] + (iy as f64 + 0.5) * cell[1],
                        shared.min[2] + (iz as f64 + 0.5) * cell[2],
                    ];
                    let outside = centre.iter().any(|&c| c < 0.0 || c > 10.0);
                    if outside {
                        assert_ne!(field.label(ix, iy, iz), Occupancy::Solid, "an outside cell at {centre:?} is solid");
                    }
                }
            }
        }
        // The closed box still classifies the same domain fully.
        let closed = SampleField::sample(&block(10.0, 10.0, 10.0, [0.0; 3]), shared, [12, 12, 12]);
        assert!(closed.labels.contains(&Occupancy::Solid));
        assert_eq!(closed.labels.iter().filter(|l| **l == Occupancy::Unknown).count(), 0);
    }

    /// A `-0.0` where a shared corner holds `0.0` is the same place: the edge keys canonicalise
    /// the sign, so a closed mesh never opens by its coordinate encoding.
    #[test]
    fn signed_zeros_do_not_open_a_closed_mesh() {
        assert_eq!(edge([0.0, 1.0, 2.0], [3.0, -0.0, 5.0]), edge([-0.0, 1.0, 2.0], [3.0, 0.0, 5.0]));
        let closed = block(10.0, 10.0, 10.0, [0.0; 3]);
        let mut reencoded = closed.clone();
        // Negate every zero of one triangle: numerically the same mesh, differently encoded.
        for point in &mut reencoded.triangles[0] {
            for value in point {
                if *value == 0.0 {
                    *value = -0.0;
                }
            }
        }
        let shared = domain(&closed, &closed);
        let first = SampleField::sample(&closed, shared, [12, 12, 12]);
        let second = SampleField::sample(&reencoded, shared, [12, 12, 12]);
        assert_eq!(first, second, "the sign of a zero does not change the field");
        assert_eq!(first.labels.iter().filter(|l| **l == Occupancy::Unknown).count(), 0);
    }

    /// A mesh of many broad faces along X expands the column index past its entry budget; the
    /// scorer then falls back to full scans — slower, but the labels stay right and the memory
    /// stays bounded.
    #[test]
    fn a_column_index_past_its_budget_falls_back_to_full_scans() {
        let mut slabs = Mesh::default();
        for slab in 0..30 {
            slabs.triangles.extend(block(10.0, 10.0, 2.0, [f64::from(slab) * 12.0, 0.0, 0.0]).triangles);
        }
        let domain = slabs.bounds().expect("bounds");
        // A fine grid whose y-z part spans every bucket: each slab's triangles land in all of
        // them, past the entry budget.
        let field = SampleField::sample(&slabs, domain, [180, 256, 256]);
        assert!(field.grid()[0] * field.grid()[1] * field.grid()[2] <= MAX_SAMPLES);
        // The slabs' interiors are solid, the gaps between them empty.
        let (mut solid, mut empty) = (0, 0);
        for label in &field.labels {
            match label {
                Occupancy::Solid => solid += 1,
                Occupancy::Empty => empty += 1,
                Occupancy::Unknown => {}
            }
        }
        assert!(solid > 0 && empty > 0, "the fallback scans still classify: {solid} solid, {empty} empty");
    }

    /// A domain flat along an axis gives every cell zero weight: the score is explicitly
    /// unavailable (`None`), never a NaN share.
    #[test]
    fn a_zero_volume_domain_is_not_scored() {
        let part = block(10.0, 10.0, 10.0, [0.0; 3]);
        let flat = Aabb { min: [0.0; 3], max: [100.0, 100.0, 0.0] };
        let first = SampleField::sample(&part, flat, [4, 4, 4]);
        let second = SampleField::sample(&part, flat, [4, 4, 4]);
        assert!(first.comparable(&second));
        assert!(score(&first, &second).is_none(), "a flat domain has no weight to compare");
    }

    #[test]
    fn the_score_is_deterministic() {
        let target = synth::plate(&plate_with_hole(30.0), 16, [0.0; 3]);
        let candidate = synth::plate(&plate_with_hole(40.0), 16, [0.0; 3]);
        let first = score(&fields(&target, &candidate, [32, 24, 6]).0, &fields(&target, &candidate, [32, 24, 6]).1);
        let second = score(&fields(&target, &candidate, [32, 24, 6]).0, &fields(&target, &candidate, [32, 24, 6]).1);
        assert_eq!(first, second);
    }

    /// Two disjoint closed blocks on a shared domain: the union's solid cells are exactly the
    /// cells either field fills, and the union scores against the touching target the
    /// concatenated mesh — with its four-triangle edges — could not.
    #[test]
    fn the_union_of_disjoint_fields_is_either_fields_solid_cells() {
        let base = block(10.0, 10.0, 5.0, [0.0, 0.0, 0.0]);
        let top = block(5.0, 10.0, 5.0, [0.0, 0.0, 5.0]);
        let domain = Aabb { min: [0.0; 3], max: [10.0, 10.0, 10.0] };
        let first = SampleField::sample(&base, domain, [8, 8, 8]);
        let second = SampleField::sample(&top, domain, [8, 8, 8]);
        let union = first.union(&second);
        assert_eq!(union.domain(), &domain);
        for (x, y, z) in (0..8).flat_map(|x| (0..8).map(move |y| (x, y))).flat_map(|(x, y)| (0..8).map(move |z| (x, y, z))) {
            let expected = match (first.label(x, y, z), second.label(x, y, z)) {
                (Occupancy::Solid, _) | (_, Occupancy::Solid) => Occupancy::Solid,
                (Occupancy::Unknown, _) | (_, Occupancy::Unknown) => Occupancy::Unknown,
                _ => Occupancy::Empty,
            };
            assert_eq!(union.label(x, y, z), expected, "cell {x}/{y}/{z}");
        }
        assert!(union.label(1, 1, 1) == Occupancy::Solid && union.label(7, 1, 6) == Occupancy::Empty);
    }
}
