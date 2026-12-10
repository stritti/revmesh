//! Shell detection (RM-027): a hollow part is an outer boundary whose cavity walls are the outer
//! walls offset inwards by one constant thickness. Detection works on the axis-aligned plane
//! regions of the surface IR. Per axis the walls are sorted along it; a side of the axis is
//! *closed* when its outermost wall faces outwards and the next wall faces back into the cavity
//! (and is not the opposite outer wall) — the gap between them is a wall thickness. A shell needs
//! closed sides on at least two axes and every closed side within `tol` of one thickness; any
//! disagreeing side refuses. Openings are the cavity regions' edges that border a non-cavity
//! region — where the cavity meets the outside. Detection only: nothing in the report or the
//! design uses it yet, and the validated rebuild stays open.

use std::collections::{BTreeMap, BTreeSet};

use crate::surface::{Facet, SurfaceRegion, corner_key, plane_regions};

/// A normal counts as axis-aligned when its axis component is within this of ±1 (the plane
/// regions' normal grid is 1e-3, so a tilted wall never qualifies).
const AXIS_ALIGNED: f64 = 1.0 - 1e-3;

/// A detected shell: one constant wall thickness and the openings' boundary corner count.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellInfo {
    /// The wall thickness in mm (the mean of all closed sides' gaps).
    pub thickness: f64,
    /// Distinct corners on the cavity edges that border the outside (0 for a closed cavity).
    pub opening_corners: usize,
}

/// One axis-aligned wall: its coordinate along the axis, the side its normal faces (-1 or +1)
/// and its region index.
#[derive(Debug, Clone, Copy)]
struct Wall {
    coord: f64,
    facing: i8,
    region: usize,
}

/// The axis-aligned walls of `regions`, grouped per axis (0 = x, 1 = y, 2 = z) and sorted along
/// it (ties by facing, then region — deterministic).
fn walls_per_axis(regions: &[SurfaceRegion]) -> [Vec<Wall>; 3] {
    let mut per_axis: [Vec<Wall>; 3] = Default::default();
    for (region, r) in regions.iter().enumerate() {
        let SurfaceRegion::Plane { normal, offset, .. } = r else { continue };
        let Some(axis) = (0..3).find(|&a| normal[a].abs() >= AXIS_ALIGNED) else { continue };
        let facing: i8 = if normal[axis] > 0.0 { 1 } else { -1 };
        // offset = dot(n, p) = facing * coordinate for an axis-aligned normal.
        per_axis[axis].push(Wall { coord: offset * f64::from(facing), facing, region });
    }
    for walls in &mut per_axis {
        walls.sort_by(|a, b| a.coord.total_cmp(&b.coord).then(a.facing.cmp(&b.facing)).then(a.region.cmp(&b.region)));
    }
    per_axis
}

/// The closed sides of one axis as `(gap, cavity wall region)`: low side when the first wall
/// faces down the axis and the second faces up, high side mirrored; the cavity wall must not be
/// the opposite outer wall.
fn closed_sides(walls: &[Wall]) -> Vec<(f64, usize)> {
    let n = walls.len();
    let mut sides = Vec::new();
    if n < 3 {
        return sides;
    }
    let (o0, i0) = (walls[0], walls[1]);
    if o0.facing < 0 && i0.facing > 0 {
        sides.push((i0.coord - o0.coord, i0.region));
    }
    let (i1, o1) = (walls[n - 2], walls[n - 1]);
    if o1.facing > 0 && i1.facing < 0 {
        sides.push((o1.coord - i1.coord, i1.region));
    }
    sides
}

/// Distinct corners on the edges of `cavity` regions whose neighbouring facet across the edge
/// lies in no cavity region.
fn opening_corners(facets: &[Facet], regions: &[SurfaceRegion], cavity: &BTreeSet<usize>) -> usize {
    let mut region_of: Vec<Option<usize>> = vec![None; facets.len()];
    for (ri, r) in regions.iter().enumerate() {
        for &f in r.facets() {
            region_of[f] = Some(ri);
        }
    }
    let in_cavity = |f: usize| region_of[f].is_some_and(|r| cavity.contains(&r));
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = BTreeMap::new();
    for (f, (tri, _)) in facets.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (corner_key(tri[k]), corner_key(tri[(k + 1) % 3]));
            edges.entry(if a <= b { (a, b) } else { (b, a) }).or_default().push(f);
        }
    }
    let mut corners: BTreeSet<[i64; 3]> = BTreeSet::new();
    for ((a, b), fs) in &edges {
        if fs.iter().any(|&f| in_cavity(f)) && fs.iter().any(|&f| !in_cavity(f)) {
            corners.insert(*a);
            corners.insert(*b);
        }
    }
    corners.len()
}

/// Whether the plane regions of `facets` form a shell of one constant wall thickness (within
/// `tol`), with the corners of its openings. `None` when fewer than two axes have a closed side
/// or when any closed side disagrees with the others.
#[must_use]
pub fn classify_shell(facets: &[Facet], tol: f64) -> Option<ShellInfo> {
    let regions = plane_regions(facets, tol);
    let axes = walls_per_axis(&regions);
    let mut gaps: Vec<f64> = Vec::new();
    let mut cavity: BTreeSet<usize> = BTreeSet::new();
    let mut closed_axes = 0;
    for walls in &axes {
        let sides = closed_sides(walls);
        if !sides.is_empty() {
            closed_axes += 1;
        }
        for (gap, region) in sides {
            gaps.push(gap);
            cavity.insert(region);
        }
    }
    if closed_axes < 2 {
        return None;
    }
    let (lo, hi) = gaps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &g| (lo.min(g), hi.max(g)));
    if lo <= tol || hi - lo > tol {
        return None; // a zero-thickness side, or the offsets disagree: no constant-thickness shell
    }
    #[allow(clippy::cast_precision_loss)] // at most six sides
    let thickness = gaps.iter().sum::<f64>() / gaps.len() as f64;
    Some(ShellInfo { thickness, opening_corners: opening_corners(facets, &regions, &cavity) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Mesh, Vec3};
    use crate::surface::facets;
    use crate::synth::prism;

    const TOL: f64 = 0.05;

    fn rect(w: f64, h: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    /// The outer box 40x30x20 with a closed cavity of `size` at `at` (inverted normals).
    fn box_with_cavity(size: Vec3, at: Vec3) -> Vec<Facet> {
        let outer = prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3]);
        let inner = prism(&rect(size[0], size[1]), &[], size[2], at);
        let mut tris = outer.triangles;
        tris.extend(inner.triangles.iter().map(|t| [t[0], t[2], t[1]]));
        facets(&Mesh::new(tris))
    }

    /// A tray: floor 2 mm, walls 2 mm, open at the top — a 2 mm plate whose top keeps only the
    /// cavity floor, under a ring whose bottom (inside the solid) is dropped: one closed solid.
    fn open_tray() -> Vec<Facet> {
        let at_z2 = |t: &[Vec3; 3]| t.iter().all(|p| (p[2] - 2.0).abs() < 1e-9);
        let inner = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let plate = prism(&rect(40.0, 30.0), &[], 2.0, [0.0; 3]);
        let floor = prism(&inner, &[], 2.0, [0.0; 3]);
        let ring = prism(&rect(40.0, 30.0), std::slice::from_ref(&inner), 18.0, [0.0, 0.0, 2.0]);
        let mut tris: Vec<_> = plate.triangles.into_iter().filter(|t| !at_z2(t)).collect();
        tris.extend(floor.triangles.into_iter().filter(|t| at_z2(t)));
        tris.extend(ring.triangles.into_iter().filter(|t| !at_z2(t)));
        facets(&Mesh::new(tris))
    }

    #[test]
    fn a_hollow_box_is_a_closed_shell() {
        let shell = classify_shell(&box_with_cavity([36.0, 26.0, 16.0], [2.0; 3]), TOL).expect("a hollow box is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 0, "a closed cavity has no opening");
    }

    #[test]
    fn a_solid_box_is_no_shell() {
        assert_eq!(classify_shell(&facets(&prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3])), TOL), None);
    }

    #[test]
    fn inconsistent_wall_thickness_is_no_shell() {
        // Wall 2 in x/y, 1 in z: no consistent offset.
        assert_eq!(classify_shell(&box_with_cavity([36.0, 26.0, 18.0], [2.0, 2.0, 1.0]), TOL), None);
    }

    #[test]
    fn an_open_tube_is_a_shell_with_its_openings() {
        // 40x30 tube, wall 2, open at both ends: x and y closed, z open; 4 + 4 rim corners.
        let hole = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let shell = classify_shell(&facets(&prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3])), TOL).expect("a tube is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 8, "both rims are openings");
    }

    #[test]
    fn an_open_tray_is_a_shell_open_at_the_top() {
        let shell = classify_shell(&open_tray(), TOL).expect("a tray is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 4, "only the top rim is an opening");
    }

    #[test]
    fn a_block_with_a_deep_slot_is_no_shell() {
        // Slot walls 10 thick in x, but the slot floor leaves 25 in y: offsets disagree.
        let u = [[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [20.0, 30.0], [20.0, 25.0], [10.0, 25.0], [10.0, 30.0], [0.0, 30.0]];
        assert_eq!(classify_shell(&facets(&prism(&u, &[], 20.0, [0.0; 3])), TOL), None);
    }

    #[test]
    fn walls_on_one_axis_only_are_no_shell() {
        // An H-profile slab: the x walls pair up, but no other axis has a closed side.
        let h = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 14.0],
            [28.0, 14.0],
            [28.0, 0.0],
            [30.0, 0.0],
            [30.0, 30.0],
            [28.0, 30.0],
            [28.0, 16.0],
            [2.0, 16.0],
            [2.0, 30.0],
            [0.0, 30.0],
        ];
        assert_eq!(classify_shell(&facets(&prism(&h, &[], 20.0, [0.0; 3])), TOL), None);
    }

    #[test]
    fn a_tilted_wall_is_not_an_axis_wall() {
        // A trapezoid prism: the tilted side (normal ~(0.93, 0.37, 0)) must not pair as an x wall.
        let regions = plane_regions(&facets(&prism(&[[0.0, 0.0], [40.0, 0.0], [28.0, 30.0], [0.0, 30.0]], &[], 10.0, [0.0; 3])), TOL);
        let axes = walls_per_axis(&regions);
        assert_eq!(axes[0].len(), 1, "only the x = 0 wall: {:?}", axes[0]);
    }
}
