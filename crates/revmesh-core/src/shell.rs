//! Shell detection (RM-027): a hollow part is an outer boundary whose inner cavity's walls are
//! the outer walls offset by one constant thickness. Detection works on the plane regions of the
//! surface IR: opposing region pairs (normal `n` and `-n`) along each axis give the wall
//! thickness; a shell is when every pair agrees on one thickness within tolerance and the inner
//! regions form a closed cavity. Openings are the inner regions' boundary corners that no other
//! inner region shares — where the cavity meets the outside. Report-side only at the pinned
//! design format (no shell feature); the validated rebuild stays open.

use std::collections::HashMap;

use crate::mesh::Vec3;
use crate::surface::{Facet, SurfaceRegion, plane_regions};

/// A detected shell: one constant wall thickness and the openings' boundary corner count.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellInfo {
    /// The wall thickness in mm.
    pub thickness: f64,
    /// Boundary corners of the inner cavity that touch the outside (the openings).
    pub opening_corners: usize,
}

/// The quantised corner key of a point (same grid as `surface`'s incidences).
fn corner_key(p: Vec3) -> [i64; 3] {
    [((p[0] * 1e6).round()) as i64, ((p[1] * 1e6).round()) as i64, ((p[2] * 1e6).round()) as i64]
}

/// Whether the plane regions of `facets` form a shell: for each axis direction with regions on
/// both sides, the thickness is the offset difference; all pairs must agree within `tol` and
/// there must be at least one inner (cavity) region. Returns the shell with its opening corners.
///
/// # Panics
///
/// Never panics on finite input; a plane region's normal always has one dominant axis here.
#[must_use]
pub fn classify_shell(facets: &[Facet], tol: f64) -> Option<ShellInfo> {
    let regions = plane_regions(facets, tol);
    // Group plane regions by axis-aligned normal direction (quantised to 1e-3 like plane_regions).
    // dir -> (coordinate along the axis, region idx): the offset is dot(n, p), so the physical
    // coordinate is offset / n_axis — that puts both facing walls on one axis scale.
    let mut by_dir: HashMap<[i64; 3], Vec<(f64, usize)>> = HashMap::new();
    for (i, r) in regions.iter().enumerate() {
        let SurfaceRegion::Plane { normal, offset, .. } = r else { continue };
        let sgn = |v: f64| {
            if v > 0.5 {
                1i64
            } else if v < -0.5 {
                -1
            } else {
                0
            }
        };
        let key = [sgn(normal[0]), sgn(normal[1]), sgn(normal[2])];
        let axis = key.iter().position(|&c| c != 0).expect("axis-aligned");
        let coord = offset / key[axis] as f64;
        by_dir.entry(key).or_default().push((coord, i));
    }
    let mut thickness: Option<f64> = None;
    let mut inner: Vec<usize> = Vec::new();
    // Per axis (absolute direction): all wall offsets from both facing directions, sorted. A
    // shell pairs them up as (outer, inner) on each side: (o0, i0) and (i1, o1) with equal gaps.
    let mut by_axis: HashMap<[i64; 3], Vec<(f64, usize)>> = HashMap::new();
    for (dir, planes) in &by_dir {
        if dir.iter().map(|c| c.abs()).sum::<i64>() != 1 {
            continue; // only axis-aligned walls form the shell's thickness pairs
        }
        let axis = [dir[0].abs(), dir[1].abs(), dir[2].abs()];
        by_axis.entry(axis).or_default().extend(planes.iter().copied());
    }
    for walls in by_axis.values() {
        let mut walls = walls.clone();
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        if walls.len() < 4 {
            continue;
        }
        let (o0, i0) = (walls[0], walls[1]);
        let (i1, o1) = (walls[walls.len() - 2], walls[walls.len() - 1]);
        let t0 = i0.0 - o0.0;
        let t1 = o1.0 - i1.0;
        if t0 <= tol || (t0 - t1).abs() > tol {
            continue; // one side only, or the two sides disagree: no consistent shell here
        }
        match thickness {
            Some(prev) if (prev - t0).abs() > tol => return None, // offset inconsistency: no shell
            None => thickness = Some(t0),
            _ => {}
        }
        inner.push(i0.1);
        inner.push(i1.1);
    }
    let t = thickness?;
    // Openings: corners of the inner regions no other inner region shares.
    let mut at: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for &ri in &inner {
        if let SurfaceRegion::Plane { facets: fs, .. } = &regions[ri] {
            for &f in fs {
                for p in &facets[f].0 {
                    let e = at.entry(corner_key(*p)).or_default();
                    if !e.contains(&ri) {
                        e.push(ri);
                    }
                }
            }
        }
    }
    let opening_corners = at.values().filter(|rs| rs.len() == 1).count();
    Some(ShellInfo { thickness: t, opening_corners })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Mesh, cross, length, sub};

    fn facets_of(mesh: &Mesh) -> Vec<Facet> {
        mesh.triangles
            .iter()
            .map(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let l = length(n);
                (*t, n.map(|c| c / l))
            })
            .collect()
    }

    /// A hollow box: outer box 40x30x20, inner cavity 36x26x16 (wall 2 mm), closed (inner box
    /// inverted normals). Built by hand: 12 outer + 12 inner triangles.
    fn hollow_box() -> Mesh {
        let outer = crate::synth::prism(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], &[], 20.0, [0.0; 3]);
        let inner = crate::synth::prism(&[[0.0, 0.0], [36.0, 0.0], [36.0, 26.0], [0.0, 26.0]], &[], 16.0, [2.0, 2.0, 2.0]);
        let mut tris = outer.triangles;
        // Invert the inner box's triangles so its normals point into the cavity.
        tris.extend(inner.triangles.iter().map(|t| [t[0], t[2], t[1]]));
        Mesh::new(tris)
    }

    #[test]
    fn a_hollow_box_is_a_shell_with_consistent_thickness() {
        let facets = facets_of(&hollow_box());
        let shell = classify_shell(&facets, 0.05).expect("a hollow box is a shell");
        assert!((shell.thickness - 2.0).abs() < 0.05, "thickness {}", shell.thickness);
    }

    #[test]
    fn a_solid_box_is_no_shell() {
        let solid = crate::synth::prism(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], &[], 20.0, [0.0; 3]);
        assert_eq!(classify_shell(&facets_of(&solid), 0.05), None);
    }

    #[test]
    fn inconsistent_wall_thickness_is_no_shell() {
        // Outer 40x30x20, inner cavity 36x26x18 (wall 2 in x/y, 1 in z): no consistent offset.
        let outer = crate::synth::prism(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], &[], 20.0, [0.0; 3]);
        let inner = crate::synth::prism(&[[0.0, 0.0], [36.0, 0.0], [36.0, 26.0], [0.0, 26.0]], &[], 18.0, [2.0, 2.0, 1.0]);
        let mut tris = outer.triangles;
        tris.extend(inner.triangles.iter().map(|t| [t[0], t[2], t[1]]));
        assert_eq!(classify_shell(&facets_of(&Mesh::new(tris)), 0.05), None);
    }
}
