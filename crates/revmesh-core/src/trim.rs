//! Trimmed intersections of fitted surfaces (RM-016): a plane against a plane, a cylinder or a
//! sphere, with the degenerate and near-degenerate cases explicit — circle, ellipse, line(s),
//! tangent point, or empty. All in world coordinates, on the fitted parameters.

use crate::mesh::{Vec3, cross, dot, length};

/// A trimmed intersection curve.
#[derive(Debug, Clone, PartialEq)]
pub enum Intersection {
    /// No intersection (the plane misses the surface).
    Empty,
    /// A single tangent point (grazing contact).
    Point(Vec3),
    /// A straight line through `point` along unit `dir`.
    Line {
        /// A point on the line.
        point: Vec3,
        /// The line's unit direction.
        dir: Vec3,
    },
    /// Two parallel straight lines (a plane cutting a cylinder along its axis): both through
    /// `point` along `dir`, offset from it by ±`offset`.
    TwoLines {
        /// The midpoint between the two lines.
        point: Vec3,
        /// The lines' unit direction.
        dir: Vec3,
        /// Half the distance between the two lines.
        offset: Vec3,
    },
    /// A circle in the plane.
    Circle {
        /// The circle's centre.
        centre: Vec3,
        /// The plane's unit normal.
        normal: Vec3,
        /// The radius.
        radius: f64,
    },
    /// An ellipse in the plane: semi-axes `a` along `major`, `b` along `minor` (`a >= b`).
    Ellipse {
        /// The ellipse's centre.
        centre: Vec3,
        /// The plane's unit normal.
        normal: Vec3,
        /// The semi-major axis direction (length `a`).
        major: Vec3,
        /// The semi-minor axis direction (length `b`).
        minor: Vec3,
        /// The semi-major length.
        a: f64,
        /// The semi-minor length.
        b: f64,
    },
}

/// The intersection of two planes `(n1, d1)`, `(n2, d2)` with `n·p + d = 0`: their line, or
/// `Empty` when they are parallel (distinct), or `Line` degenerate handling for coincident
/// planes is left to the caller — coincident planes return `Empty` here, they share no boundary.
#[must_use]
pub fn plane_plane(n1: Vec3, d1: f64, n2: Vec3, d2: f64) -> Intersection {
    let raw = cross(n1, n2);
    let len = length(raw);
    if len < 1e-12 {
        return Intersection::Empty; // parallel or coincident: no boundary line
    }
    let dir = raw.map(|c| c / len);
    // Closest point to the origin on the line: solve n1·p = -d1, n2·p = -d2 with p ⊥ (n1 × n2),
    // i.e. p = (d2*n1 - d1*n2) × (n1 × n2) / |n1 × n2|².
    let m = [n1[0] * d2 - n2[0] * d1, n1[1] * d2 - n2[1] * d1, n1[2] * d2 - n2[2] * d1];
    let point = cross(m, raw).map(|c| c / (len * len));
    Intersection::Line { point, dir }
}

/// The intersection of a plane `(n, d)` with a cylinder (axis through `centre` with unit `axis`,
/// `radius`): a circle when the plane is square to the axis, an ellipse when tilted, two lines
/// when parallel to the axis and cutting it, a tangent line when grazing, `Empty` when missing.
/// Near-degenerate (|dot(n, axis)| within `eps` of 1) is treated as the parallel case.
#[must_use]
pub fn plane_cylinder(n: Vec3, d: f64, axis: Vec3, centre: Vec3, radius: f64, eps: f64) -> Intersection {
    let along = dot(n, axis).abs();
    if along <= eps {
        // Plane (nearly) parallel to the axis: distance from the axis line to the plane.
        let dist = (dot(centre, n) + d).abs();
        if dist > radius + eps {
            return Intersection::Empty;
        }
        // Closest axis point to the plane.
        let t = -(dot(centre, n) + d);
        let foot = [centre[0] + n[0] * t, centre[1] + n[1] * t, centre[2] + n[2] * t];
        // The intersection lines run along the cylinder axis; the transverse offset between
        // them is along cross(n, axis), the in-plane direction perpendicular to the axis.
        let dir = axis;
        let side = cross(n, axis);
        let side = side.map(|c| c / length(side));
        if (dist - radius).abs() <= eps {
            return Intersection::Line { point: foot, dir };
        }
        let half = (radius * radius - dist * dist).sqrt();
        let offset = side.map(|c| c * half);
        return Intersection::TwoLines { point: foot, dir, offset };
    }
    // Centre where the axis meets the plane.
    let t = -(dot(centre, n) + d) / dot(axis, n);
    let c = [centre[0] + axis[0] * t, centre[1] + axis[1] * t, centre[2] + axis[2] * t];
    if along >= 1.0 - 1e-9 {
        return Intersection::Circle { centre: c, normal: n, radius };
    }
    // Ellipse: semi-minor r along cross(n, axis) (across the tilt), semi-major r / |cos| along
    // the cylinder axis projected into the plane.
    let minor_dir = cross(n, axis);
    let minor_dir = minor_dir.map(|x| x / length(minor_dir));
    let major_dir = cross(minor_dir, n);
    Intersection::Ellipse { centre: c, normal: n, major: major_dir, minor: minor_dir, a: radius / along, b: radius }
}

/// The intersection of a plane `(n, d)` with a sphere (`centre`, `radius`): a circle, a tangent
/// point when grazing (within `eps`), or `Empty` when missing.
#[must_use]
pub fn plane_sphere(n: Vec3, d: f64, centre: Vec3, radius: f64, eps: f64) -> Intersection {
    let dist = (dot(centre, n) + d).abs();
    if dist > radius + eps {
        return Intersection::Empty;
    }
    let t = -(dot(centre, n) + d);
    let foot = [centre[0] + n[0] * t, centre[1] + n[1] * t, centre[2] + n[2] * t];
    if (dist - radius).abs() <= eps {
        return Intersection::Point(foot);
    }
    let r = (radius * radius - dist * dist).sqrt();
    Intersection::Circle { centre: foot, normal: n, radius: r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_plane_gives_the_line() {
        // z = 0 and x = 0 meet along the Y axis.
        let l = plane_plane([0.0, 0.0, 1.0], 0.0, [1.0, 0.0, 0.0], 0.0);
        let Intersection::Line { point, dir } = l else { panic!("{l:?}") };
        assert!(length(dir).abs() - 1.0 < 1e-12);
        assert!((dir[1].abs() - 1.0).abs() < 1e-12, "{dir:?}");
        assert!(point.iter().all(|c| c.abs() < 1e-9), "{point:?}");
        // Translated planes x = 2 and z = 3 meet at (2, 0, 3) along Y.
        let l = plane_plane([1.0, 0.0, 0.0], -2.0, [0.0, 0.0, 1.0], -3.0);
        let Intersection::Line { point, dir } = l else { panic!("{l:?}") };
        assert!((dir[1].abs() - 1.0).abs() < 1e-12, "{dir:?}");
        assert!((point[0] - 2.0).abs() < 1e-12 && point[1].abs() < 1e-12 && (point[2] - 3.0).abs() < 1e-12, "{point:?}");
        // Parallel planes: empty.
        assert_eq!(plane_plane([0.0, 0.0, 1.0], 0.0, [0.0, 0.0, 1.0], -5.0), Intersection::Empty);
    }

    #[test]
    fn plane_square_to_a_cylinder_is_a_circle() {
        let c = plane_cylinder([0.0, 0.0, 1.0], -5.0, [0.0, 0.0, 1.0], [1.0, 2.0, 0.0], 4.0, 1e-9);
        let Intersection::Circle { centre, radius, .. } = c else { panic!("{c:?}") };
        assert!((radius - 4.0).abs() < 1e-9 && (centre[2] - 5.0).abs() < 1e-9, "{c:?}");
    }

    #[test]
    fn tilted_plane_through_a_cylinder_is_an_ellipse() {
        // Plane normal at 45° to the axis: semi-major = r * sqrt(2).
        let n = [std::f64::consts::FRAC_1_SQRT_2, 0.0, std::f64::consts::FRAC_1_SQRT_2];
        let c = plane_cylinder(n, 0.0, [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 3.0, 1e-9);
        let Intersection::Ellipse { centre, major, minor, a, b, .. } = c else { panic!("{c:?}") };
        assert!((a - 3.0 * std::f64::consts::SQRT_2).abs() < 1e-9 && (b - 3.0).abs() < 1e-9, "{c:?}");
        // The semi-major direction is the cylinder axis projected into the plane.
        assert!((dot(major, [0.0, 0.0, 1.0]).abs() - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12, "{major:?}");
        // Both semi-axis endpoints lie on the cylinder and in the plane.
        for (v, len) in [(major, a), (minor, b)] {
            let p = [centre[0] + v[0] * len, centre[1] + v[1] * len, centre[2] + v[2] * len];
            let radial = (p[0] * p[0] + p[1] * p[1]).sqrt();
            assert!((radial - 3.0).abs() < 1e-9 && dot(n, p).abs() < 1e-9, "{p:?}");
        }
    }

    #[test]
    fn plane_along_a_cylinders_axis_is_two_lines_or_tangent_or_empty() {
        let axis = [0.0, 0.0, 1.0];
        let two = plane_cylinder([1.0, 0.0, 0.0], -2.0, axis, [0.0; 3], 4.0, 1e-9);
        let Intersection::TwoLines { point, dir, offset } = two else { panic!("{two:?}") };
        // The lines run along the cylinder axis, not across it.
        assert!((dir[2] - 1.0).abs() < 1e-12, "{dir:?}");
        assert!((point[0] - 2.0).abs() < 1e-9 && point[1].abs() < 1e-9 && point[2].abs() < 1e-9, "{two:?}");
        let half = (4.0f64 * 4.0 - 2.0 * 2.0).sqrt();
        assert!((length(offset) - half).abs() < 1e-9, "{offset:?}");
        // Both lines stay on the cylinder (radial distance 4) and in the plane x = 2.
        for s in [-1.0, 1.0] {
            let p = [point[0] + s * offset[0], point[1] + s * offset[1], point[2] + s * offset[2]];
            let radial = (p[0] * p[0] + p[1] * p[1]).sqrt();
            assert!((radial - 4.0).abs() < 1e-9 && (p[0] - 2.0).abs() < 1e-9, "{p:?}");
        }
        let tangent = plane_cylinder([1.0, 0.0, 0.0], -4.0, axis, [0.0; 3], 4.0, 1e-9);
        let Intersection::Line { point, dir } = tangent else { panic!("{tangent:?}") };
        assert!((dir[2] - 1.0).abs() < 1e-12 && (point[0] - 4.0).abs() < 1e-9, "{tangent:?}");
        let miss = plane_cylinder([1.0, 0.0, 0.0], -5.0, axis, [0.0; 3], 4.0, 1e-9);
        assert_eq!(miss, Intersection::Empty);
        // Near-degenerate: |n·axis| within eps of 0 (plane nearly parallel to the axis) counts as
        // the parallel case — two lines here.
        let near = plane_cylinder([1.0, 0.0, 1e-13], -2.0, axis, [0.0; 3], 4.0, 1e-9);
        assert!(matches!(near, Intersection::TwoLines { .. }), "{near:?}");
        // Near-square (|n·axis| within 1e-9 of 1) counts as the circle case.
        let near_square = plane_cylinder([1e-13, 0.0, 1.0], -5.0, axis, [0.0; 3], 4.0, 1e-9);
        assert!(matches!(near_square, Intersection::Circle { .. }), "{near_square:?}");
    }

    #[test]
    fn plane_sphere_circle_tangent_empty() {
        let c = plane_sphere([0.0, 0.0, 1.0], -3.0, [0.0; 3], 5.0, 1e-9);
        let Intersection::Circle { radius, .. } = c else { panic!("{c:?}") };
        assert!((radius - 4.0).abs() < 1e-9, "{c:?}");
        let tangent = plane_sphere([0.0, 0.0, 1.0], -5.0, [0.0; 3], 5.0, 1e-9);
        assert!(matches!(tangent, Intersection::Point(p) if (p[2] - 5.0).abs() < 1e-9), "{tangent:?}");
        assert_eq!(plane_sphere([0.0, 0.0, 1.0], -6.0, [0.0; 3], 5.0, 1e-9), Intersection::Empty);
    }
}
