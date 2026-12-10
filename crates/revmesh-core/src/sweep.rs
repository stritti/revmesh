//! Sweep detection (RM-029), first slice: a profile swept along a straight, oblique path, found
//! on the mesh itself. The part has the shape [`crate::loft`] looks for — two plane caps facing
//! down and up a world axis and a ruled side between corresponding section edges — and the two
//! sections are congruent up to one translation that is not along the axis: every corner of the
//! top section is its bottom corner moved by the same path vector. A straight extrusion (path
//! along the axis) is a prism, a scaled or reshaped section is a loft, a twisted one is neither.
//! Detection only: nothing in the report or the design uses it yet; curved paths (more than two
//! sections), writing the sweep feature and the rebuild stay open.

use crate::loft::{axis_of, sections_along};
use crate::mesh::Vec3;
use crate::recognize::Axis;
use crate::surface::{Facet, plane_regions};

/// A detected straight sweep.
#[derive(Debug, Clone, PartialEq)]
pub struct SweepInfo {
    /// The world axis the two section planes are normal to.
    pub axis: Axis,
    /// The corner count of the profile.
    pub corners: usize,
    /// The path: the translation from the bottom section to the top one, in mm.
    pub path: Vec3,
    /// The path's length in mm (it includes the rise along the axis).
    pub path_length: f64,
}

/// Whether `facets` form a profile swept along a straight path that is not the section planes'
/// normal (see the module docs), within `tol` (mm).
#[must_use]
pub fn classify_sweep(facets: &[Facet], tol: f64) -> Option<SweepInfo> {
    let regions = plane_regions(facets, tol);
    for axis in 0..3 {
        let Some(sections) = sections_along(facets, &regions, axis, tol) else { continue };
        let Some(path) = sections.translated(tol) else { continue };
        let lateral = (0..3).filter(|&k| k != axis).map(|k| path[k] * path[k]).sum::<f64>().sqrt();
        if lateral <= tol {
            continue; // the path runs along the axis: a straight extrusion, not a sweep
        }
        return Some(SweepInfo { axis: axis_of(axis), corners: sections.bottom.len(), path, path_length: crate::mesh::length(path) });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loft::tests::{TOL, between, rect};

    #[test]
    fn an_oblique_prism_is_a_straight_sweep() {
        // A 20 x 10 profile moved by (5, 2) while rising 10.
        let sweep = classify_sweep(&between(&rect(20.0, 10.0, 0.0, 0.0), &rect(20.0, 10.0, 5.0, 2.0), 10.0), TOL).expect("a sweep");
        assert_eq!((sweep.axis, sweep.corners), (Axis::Z, 4));
        for (got, want) in sweep.path.iter().zip([5.0, 2.0, 10.0]) {
            assert!((got - want).abs() < 1e-9, "{sweep:?}");
        }
        assert!((sweep.path_length - 129f64.sqrt()).abs() < 1e-9, "{sweep:?}");
    }

    #[test]
    fn the_sweep_is_found_whatever_corner_the_top_ring_starts_at() {
        let mut top = rect(20.0, 10.0, 5.0, 2.0);
        top.rotate_left(2);
        let bottom: Vec<_> = rect(20.0, 10.0, 0.0, 0.0).into_iter().cycle().skip(2).take(4).collect();
        assert!(classify_sweep(&between(&bottom, &top, 10.0), TOL).is_some());
    }

    #[test]
    fn a_prism_a_loft_and_a_twisted_section_are_no_sweep() {
        let r = rect(20.0, 10.0, 0.0, 0.0);
        assert_eq!(classify_sweep(&between(&r, &r, 10.0), TOL), None, "prism: the path is the axis");
        assert_eq!(classify_sweep(&between(&r, &rect(10.0, 5.0, 5.0, 2.5), 10.0), TOL), None, "scaled: a loft");
        let (s, c) = 20f64.to_radians().sin_cos();
        let turned: Vec<_> = rect(20.0, 10.0, -10.0, -5.0).iter().map(|p| [p[0] * c - p[1] * s + 5.0, p[0] * s + p[1] * c]).collect();
        assert_eq!(classify_sweep(&between(&rect(20.0, 10.0, -10.0, -5.0), &turned, 10.0), TOL), None, "twisted");
    }

    #[test]
    fn a_stepped_part_is_no_sweep() {
        // A block on a block: vertical walls and two up-facing caps, no ruled side.
        let stairs =
            crate::synth::stack(&[(rect(20.0, 10.0, 0.0, 0.0), 0.0, 5.0), (rect(10.0, 5.0, 5.0, 2.5), 5.0, 10.0)], &[], 16, [0.0; 3]);
        assert_eq!(classify_sweep(&crate::surface::facets(&stairs), TOL), None);
    }
}
