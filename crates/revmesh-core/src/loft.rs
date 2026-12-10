//! Loft detection (RM-028): a loft is a stack whose sections are bounded outlines that morph into
//! each other by scaling and translation only — no twist (a section's corner k stays the same
//! corner) and no change of topology (every section has the same corner count). Detection works
//! on a recognised stack's bands, comparing consecutive outlines corner by corner around their
//! centroid. Report-side at the pinned design format (no loft feature); the fidelity/edit tests
//! and the rebuild stay open.

use crate::geom2d::{signed_area, sub};
use crate::recognize::StackSpec;

/// A detected loft: the section count and the overall scale range between the first and last
/// section (1.0 for a prism).
#[derive(Debug, Clone, PartialEq)]
pub struct LoftInfo {
    /// The number of bounded sections (bands) of the loft.
    pub sections: usize,
    /// `last / first` section's mean corner distance from its centroid.
    pub scale: f64,
}

/// The centroid of a ring.
fn centroid(ring: &[[f64; 2]]) -> [f64; 2] {
    let n = ring.len() as f64;
    [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n]
}

/// The corners' polar angles around the centroid, starting at the corner nearest the +x axis, so
/// the comparison is rotation-of-the-ring invariant but twist-sensitive: a twisted section's
/// angles shift.
fn angles(ring: &[[f64; 2]]) -> Vec<f64> {
    let c = centroid(ring);
    let mut a: Vec<f64> = ring.iter().map(|p| (p[1] - c[1]).atan2(p[0] - c[0])).collect();
    let start = a.iter().enumerate().min_by(|(_, x), (_, y)| x.total_cmp(y)).map_or(0, |(i, _)| i);
    a.rotate_left(start);
    a
}

/// The mean distance of the corners from the centroid.
fn mean_radius(ring: &[[f64; 2]]) -> f64 {
    let c = centroid(ring);
    ring.iter().map(|p| sub(*p, c)[0].hypot(sub(*p, c)[1])).sum::<f64>() / ring.len() as f64
}

/// Whether `spec`'s bands form a loft (RM-028): at least two bands, every outline with the same
/// corner count and the same winding, and consecutive outlines related by a rotation-free
/// similarity — equal corner angles within `tol` and one uniform scale. A twisted or
/// topology-changing section refuses.
#[must_use]
pub fn classify_loft(spec: &StackSpec, tol: f64) -> Option<LoftInfo> {
    if spec.bands.len() < 2 {
        return None;
    }
    let n = spec.bands[0].outline.len();
    if n < 3 || spec.bands.iter().any(|b| b.outline.len() != n) {
        return None; // bounded sections, same topology
    }
    let winding = signed_area(&spec.bands[0].outline).is_sign_positive();
    if spec.bands.iter().any(|b| signed_area(&b.outline).is_sign_positive() != winding) {
        return None;
    }
    let mut first_r = 0.0;
    let mut last_r = 0.0;
    for (i, band) in spec.bands.iter().enumerate() {
        let r = mean_radius(&band.outline);
        if i == 0 {
            first_r = r;
        }
        last_r = r;
        if i > 0 {
            let prev = &spec.bands[i - 1].outline;
            let (pa, pb) = (angles(prev), angles(&band.outline));
            let pr = mean_radius(prev);
            if pa.iter().zip(&pb).any(|(x, y)| (x - y).abs() > tol) {
                return None; // twisted section: the corner angles shift
            }
            if pr > 0.0 && (r / pr - 1.0).abs() > 0.5 {
                return None; // not a bounded morph
            }
        }
    }
    if first_r <= 0.0 {
        return None;
    }
    Some(LoftInfo { sections: spec.bands.len(), scale: last_r / first_r })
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

    /// A tapered box: 40x30 at the bottom, 20x15 at the top — a two-section loft, scale 0.5.
    #[test]
    fn a_tapered_box_is_a_loft() {
        let s = spec(vec![
            band(vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], 0.0, 10.0),
            band(vec![[10.0, 7.5], [30.0, 7.5], [30.0, 22.5], [10.0, 22.5]], 10.0, 20.0),
        ]);
        let loft = classify_loft(&s, 1e-6).expect("a tapered box is a loft");
        assert_eq!(loft.sections, 2);
        assert!((loft.scale - 0.5).abs() < 1e-9, "scale {}", loft.scale);
    }

    /// A stepped part (different topologies) is no loft; a twisted section is no loft either.
    #[test]
    fn a_stepped_or_twisted_part_is_no_loft() {
        let stepped = spec(vec![
            band(vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], 0.0, 10.0),
            band(vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [20.0, 30.0], [20.0, 15.0], [0.0, 15.0]], 10.0, 20.0),
        ]);
        assert_eq!(classify_loft(&stepped, 1e-6), None, "topology change");
        let twisted = spec(vec![
            band(vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], 0.0, 10.0),
            band(vec![[10.0, 7.5], [30.0, 10.0], [27.5, 22.5], [7.5, 20.0]], 10.0, 20.0), // rotated corners
        ]);
        assert_eq!(classify_loft(&twisted, 1e-6), None, "twist");
        let prism = spec(vec![band(vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], 0.0, 20.0)]);
        assert_eq!(classify_loft(&prism, 1e-6), None, "one section is a prism, not a loft");
    }
}
