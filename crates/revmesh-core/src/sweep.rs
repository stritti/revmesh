//! Sweep detection (RM-029): a sweep is a profile carried along a path — on a recognised stack that
//! means consecutive sections are congruent up to one translation (the path step): same corner
//! count and winding, corresponding corners shifted by the same vector within tolerance, no scale
//! and no twist. A section that scales is a loft (RM-028), one that twists is neither. The path's
//! continuity is the constant step; the rebuild stays open (no sweep feature at the pinned format).

use crate::geom2d::{signed_area, sub};
use crate::recognize::StackSpec;

/// A detected sweep: the section count and the path's total length (sum of the centroid steps).
#[derive(Debug, Clone, PartialEq)]
pub struct SweepInfo {
    /// The number of sections (bands) along the path.
    pub sections: usize,
    /// The path's length in mm: the sum of the centroid steps between consecutive sections.
    pub path_length: f64,
}

/// Whether `spec`'s bands form a sweep (RM-029): at least two bands, every outline with the same
/// corner count and winding, and each consecutive pair congruent up to one translation — every
/// corresponding corner pair shifted by the same vector within `tol`. A constant outline with no
/// shift is a prism, not a sweep.
#[must_use]
pub fn classify_sweep(spec: &StackSpec, tol: f64) -> Option<SweepInfo> {
    if spec.bands.len() < 2 {
        return None;
    }
    let n = spec.bands[0].outline.len();
    if n < 3 || spec.bands.iter().any(|b| b.outline.len() != n) {
        return None;
    }
    let winding = signed_area(&spec.bands[0].outline).is_sign_positive();
    if spec.bands.iter().any(|b| signed_area(&b.outline).is_sign_positive() != winding) {
        return None;
    }
    let mut path_length = 0.0;
    for i in 1..spec.bands.len() {
        let (prev, cur) = (&spec.bands[i - 1].outline, &spec.bands[i].outline);
        // The path step: the shift of the first corner pair; every other pair must agree.
        let step = sub(cur[0], prev[0]);
        if prev.iter().zip(cur).any(|(a, b)| sub(*b, *a).iter().zip(step).any(|(d, s)| (d - s).abs() > tol)) {
            return None; // not congruent up to one translation: scaled, twisted or reshaped
        }
        path_length += step[0].hypot(step[1]);
    }
    if path_length <= tol {
        return None; // no path: a straight prism, not a sweep
    }
    Some(SweepInfo { sections: spec.bands.len(), path_length })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::{Band, StackSpec};

    fn band(outline: Vec<[f64; 2]>, from: f64, to: f64) -> Band {
        Band { outline, cutouts: vec![], holes: vec![], from, to, chamfer: None }
    }

    fn spec(bands: Vec<Band>) -> StackSpec {
        let size = [40.0, 30.0, bands.last().map(|b| b.to).unwrap_or(0.0)];
        StackSpec { size, bands, holes: vec![] }
    }

    fn rect(w: f64, h: f64, dx: f64, dy: f64) -> Vec<[f64; 2]> {
        vec![[dx, dy], [dx + w, dy], [dx + w, dy + h], [dx, dy + h]]
    }

    /// A swept bar: three congruent 20x10 sections shifted by (5, 2) each — path length 3·√29.
    #[test]
    fn a_shifted_congruent_stack_is_a_sweep() {
        let s = spec(vec![
            band(rect(20.0, 10.0, 0.0, 0.0), 0.0, 5.0),
            band(rect(20.0, 10.0, 5.0, 2.0), 5.0, 10.0),
            band(rect(20.0, 10.0, 10.0, 4.0), 10.0, 15.0),
        ]);
        let sweep = classify_sweep(&s, 1e-9).expect("congruent shifted sections are a sweep");
        assert_eq!(sweep.sections, 3);
        assert!((sweep.path_length - 2.0 * (29.0f64).sqrt()).abs() < 1e-9, "path {}", sweep.path_length);
    }

    /// A scaled section is a loft, not a sweep; a twisted one is neither; an unshifted stack is
    /// a prism, not a sweep.
    #[test]
    fn scaled_twisted_or_straight_stacks_are_no_sweep() {
        let scaled = spec(vec![band(rect(20.0, 10.0, 0.0, 0.0), 0.0, 5.0), band(rect(10.0, 5.0, 5.0, 2.5), 5.0, 10.0)]);
        assert_eq!(classify_sweep(&scaled, 1e-9), None, "scaled: a loft");
        let twisted = spec(vec![
            band(rect(20.0, 10.0, 0.0, 0.0), 0.0, 5.0),
            band(vec![[5.0, 2.0], [25.0, 4.0], [23.0, 12.0], [3.0, 10.0]], 5.0, 10.0),
        ]);
        assert_eq!(classify_sweep(&twisted, 1e-9), None, "twisted");
        let straight = spec(vec![band(rect(20.0, 10.0, 0.0, 0.0), 0.0, 5.0), band(rect(20.0, 10.0, 0.0, 0.0), 5.0, 10.0)]);
        assert_eq!(classify_sweep(&straight, 1e-9), None, "no path: a prism");
    }
}
