//! Plane geometry shared by the recognisers and the sketch writers: points in a sketch or
//! profile plane as `[x, y]`, and the few operations every 2D step needs. One definition each,
//! so signs and orientation (counter-clockwise is positive everywhere) cannot drift between
//! copies. 3D vectors live in [`crate::mesh`].

/// A point (or vector) in a plane, in mm.
pub type P2 = [f64; 2];

/// `a - b`.
#[must_use]
pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// The z component of the cross product `a × b`: positive when `b` turns counter-clockwise
/// from `a`.
#[must_use]
pub fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The dot product `a · b`.
#[must_use]
pub fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The distance between `a` and `b`.
#[must_use]
pub fn distance(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Twice the signed area of the triangle `a`, `b`, `c`: positive when it turns
/// counter-clockwise (`c` lies left of `a`→`b`).
#[must_use]
pub fn turn(a: P2, b: P2, c: P2) -> f64 {
    cross(sub(b, a), sub(c, a))
}

/// The shoelace area of a closed polygon, positive when counter-clockwise.
#[must_use]
pub fn signed_area(ring: &[P2]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| cross(ring[i], ring[(i + 1) % n])).sum::<f64>() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_is_counter_clockwise_positive() {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        assert!((signed_area(&square) - 4.0).abs() < 1e-12);
        let mut clockwise = square;
        clockwise.reverse();
        assert!((signed_area(&clockwise) + 4.0).abs() < 1e-12);
        assert!(turn([0.0, 0.0], [1.0, 0.0], [1.0, 1.0]) > 0.0, "a left turn");
        assert!(turn([0.0, 0.0], [1.0, 0.0], [1.0, -1.0]) < 0.0, "a right turn");
        assert!((cross([1.0, 0.0], [0.0, 1.0]) - 1.0).abs() < 1e-12);
        assert!((dot([1.0, 2.0], [3.0, 4.0]) - 11.0).abs() < 1e-12);
        assert!((distance([0.0, 0.0], [3.0, 4.0]) - 5.0).abs() < 1e-12);
        assert_eq!(sub([3.0, 4.0], [1.0, 1.0]), [2.0, 3.0]);
    }
}
