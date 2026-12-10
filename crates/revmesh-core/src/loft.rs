//! Loft detection (RM-028), first slice: a two-section loft along a world axis, found on the
//! mesh itself. The part has exactly two plane caps facing down and up the axis (the sections),
//! each bounded by one ring with the same corner count, and every other facet is part of the
//! ruled surface between corresponding section edges — a side triangle spans one edge of one
//! section and a corresponding corner of the other, so there is no intermediate section, step or
//! feature. Corners correspond by the cyclic shift that best matches their directions from the
//! section's centroid; the loft is refused when the top section is turned against the bottom one
//! (twist) or when the sections are congruent up to a translation (a prism, or a straight sweep —
//! RM-029). Detection only: nothing in the report or the design uses it yet; writing a loft
//! feature and the fidelity and edit tests stay open.

use std::collections::HashMap;

use crate::geom2d::{P2, signed_area};
use crate::mesh::Vec3;
use crate::recognize::Axis;
use crate::surface::{Facet, SurfaceRegion, corner_key, plane_regions};

/// A normal counts as axis-aligned when its axis component is within this of ±1.
const AXIS_ALIGNED: f64 = 1.0 - 1e-3;

/// The largest mean turn of the top section against the bottom one still counted as no twist.
const MAX_TWIST_DEG: f64 = 0.5;

/// A detected loft.
#[derive(Debug, Clone, PartialEq)]
pub struct LoftInfo {
    /// The world axis the sections are stacked along.
    pub axis: Axis,
    /// The number of sections (two in this slice).
    pub sections: usize,
    /// The corner count of each section.
    pub corners: usize,
    /// The distance between the sections along the axis, in mm.
    pub height: f64,
    /// `sqrt(top area / bottom area)`: 1.0 when the sections have the same size.
    pub scale: f64,
}

/// Two parallel plane sections of a part and the ruled side between them: `top[i]` is the
/// corner corresponding to `bottom[i]`; both rings run counter-clockwise seen from the axis's
/// positive side.
#[derive(Debug, Clone)]
pub(crate) struct TwoSections {
    /// The world axis index (0 = x, 1 = y, 2 = z).
    pub axis: usize,
    /// The lower section's corners.
    pub bottom: Vec<Vec3>,
    /// The upper section's corners, in correspondence with `bottom`.
    pub top: Vec<Vec3>,
}

impl TwoSections {
    /// A corner's coordinates across the axis, in a frame right-handed with it.
    pub(crate) fn across(&self, p: Vec3) -> P2 {
        [p[(self.axis + 1) % 3], p[(self.axis + 2) % 3]]
    }

    /// Whether the sections are congruent up to one translation: every corner pair offset by the
    /// first pair's offset within `tol`.
    pub(crate) fn translated(&self, tol: f64) -> Option<Vec3> {
        let d = crate::mesh::sub(self.top[0], self.bottom[0]);
        let same = self.bottom.iter().zip(&self.top).all(|(b, t)| {
            let e = crate::mesh::sub(*t, *b);
            (0..3).all(|k| (e[k] - d[k]).abs() <= tol)
        });
        same.then_some(d)
    }
}

/// The world axis of an axis index.
pub(crate) fn axis_of(axis: usize) -> Axis {
    match axis {
        0 => Axis::X,
        1 => Axis::Y,
        _ => Axis::Z,
    }
}

/// The boundary ring of `cap` (facet indices), counter-clockwise seen from the axis's positive
/// side; `None` unless the boundary is one closed loop.
fn ring(facets: &[Facet], cap: &[usize], axis: usize) -> Option<Vec<Vec3>> {
    let mut directed: HashMap<([i64; 3], [i64; 3]), (Vec3, Vec3)> = HashMap::new();
    for &f in cap {
        let tri = facets[f].0;
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            directed.insert((corner_key(a), corner_key(b)), (a, b));
        }
    }
    // Boundary edges: those whose reverse is not in the cap.
    let mut next: HashMap<[i64; 3], ([i64; 3], Vec3)> = HashMap::new();
    for (&(ka, kb), &(a, _)) in &directed {
        if !directed.contains_key(&(kb, ka)) && next.insert(ka, (kb, a)).is_some() {
            return None; // a corner the boundary passes twice: no simple ring
        }
    }
    // Walk from the smallest key, so the ring's start never depends on hash-map order.
    let start = *next.keys().min()?;
    let mut out = Vec::with_capacity(next.len());
    let mut at = start;
    loop {
        let &(to, p) = next.get(&at)?;
        out.push(p);
        at = to;
        if at == start {
            break;
        }
        if out.len() > next.len() {
            return None;
        }
    }
    if out.len() != next.len() || out.len() < 3 {
        return None; // more than one loop: a section with a hole or two sections on one plane
    }
    let flat: Vec<P2> = out.iter().map(|p| [p[(axis + 1) % 3], p[(axis + 2) % 3]]).collect();
    if signed_area(&flat) < 0.0 {
        out.reverse();
    }
    Some(out)
}

/// The cyclic shift `k` (top corner `i + k` for bottom corner `i`) whose corner directions from
/// the centroids match best, each section scaled to unit mean radius; the smallest `k` on ties.
fn best_shift(bottom: &[P2], top: &[P2]) -> usize {
    let unit = |ring: &[P2]| -> Vec<P2> {
        let n = ring.len() as f64;
        let c = [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n];
        let r = ring.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1])).sum::<f64>() / n;
        ring.iter().map(|p| [(p[0] - c[0]) / r, (p[1] - c[1]) / r]).collect()
    };
    let (b, t) = (unit(bottom), unit(top));
    let n = b.len();
    let cost = |k: usize| (0..n).map(|i| (b[i][0] - t[(i + k) % n][0]).powi(2) + (b[i][1] - t[(i + k) % n][1]).powi(2)).sum::<f64>();
    (0..n).min_by(|&x, &y| cost(x).total_cmp(&cost(y)).then(x.cmp(&y))).unwrap_or(0)
}

/// The two sections along `axis`, when the part is exactly two caps facing down and up the axis
/// and a ruled side between corresponding section edges (see the module docs).
pub(crate) fn sections_along(facets: &[Facet], regions: &[SurfaceRegion], axis: usize, tol: f64) -> Option<TwoSections> {
    let (mut down, mut up) = (Vec::new(), Vec::new());
    for r in regions {
        let SurfaceRegion::Plane { normal, .. } = r else { continue };
        if normal[axis] <= -AXIS_ALIGNED {
            down.push(r.facets());
        } else if normal[axis] >= AXIS_ALIGNED {
            up.push(r.facets());
        }
    }
    let ([bottom_cap], [top_cap]) = (down.as_slice(), up.as_slice()) else { return None };
    let bottom = ring(facets, bottom_cap, axis)?;
    let mut top = ring(facets, top_cap, axis)?;
    let n = bottom.len();
    if top.len() != n || top[0][axis] - bottom[0][axis] <= tol {
        return None;
    }
    let flat = |ring: &[Vec3]| -> Vec<P2> { ring.iter().map(|p| [p[(axis + 1) % 3], p[(axis + 2) % 3]]).collect() };
    let k = best_shift(&flat(&bottom), &flat(&top));
    top.rotate_left(k);
    // Every side facet spans one section edge and a corresponding corner of the other section.
    let mut index: HashMap<[i64; 3], (bool, usize)> = HashMap::new();
    for (i, p) in bottom.iter().enumerate() {
        index.insert(corner_key(*p), (false, i));
    }
    for (i, p) in top.iter().enumerate() {
        index.insert(corner_key(*p), (true, i));
    }
    let in_cap: std::collections::HashSet<usize> = bottom_cap.iter().chain(top_cap.iter()).copied().collect();
    let mut per_edge = vec![[0usize; 2]; n];
    for (f, (tri, _)) in facets.iter().enumerate() {
        if in_cap.contains(&f) {
            continue;
        }
        let mut lo: Vec<usize> = Vec::new();
        let mut hi: Vec<usize> = Vec::new();
        for p in tri {
            let &(upper, i) = index.get(&corner_key(*p))?; // a side corner off both sections
            if upper { hi.push(i) } else { lo.push(i) }
        }
        let (pair, single, upper) = match (lo.len(), hi.len()) {
            (2, 1) => (lo, hi[0], false),
            (1, 2) => (hi, lo[0], true),
            _ => return None,
        };
        // The edge `i -> i + 1` the pair forms, and the opposite corner must be `i` or `i + 1`.
        let i = if (pair[0] + 1) % n == pair[1] {
            pair[0]
        } else if (pair[1] + 1) % n == pair[0] {
            pair[1]
        } else {
            return None;
        };
        if single != i && single != (i + 1) % n {
            return None;
        }
        per_edge[i][usize::from(upper)] += 1;
    }
    if per_edge.iter().any(|c| *c != [1, 1]) {
        return None; // each side quad: one triangle on the bottom edge, one on the top edge
    }
    Some(TwoSections { axis, bottom, top })
}

/// The mean turn, in degrees, of the top corners' directions from their centroid against the
/// corresponding bottom corners' directions.
fn twist_deg(sections: &TwoSections) -> f64 {
    let flat = |ring: &[Vec3]| -> Vec<P2> { ring.iter().map(|p| sections.across(*p)).collect() };
    let (lower, upper) = (flat(&sections.bottom), flat(&sections.top));
    let count = lower.len() as f64;
    let centre = |r: &[P2]| [r.iter().map(|p| p[0]).sum::<f64>() / count, r.iter().map(|p| p[1]).sum::<f64>() / count];
    let (lower_c, upper_c) = (centre(&lower), centre(&upper));
    let sum: f64 = lower
        .iter()
        .zip(&upper)
        .map(|(p, q)| {
            let (u, v) = ([p[0] - lower_c[0], p[1] - lower_c[1]], [q[0] - upper_c[0], q[1] - upper_c[1]]);
            (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
        })
        .sum();
    (sum / count).to_degrees()
}

/// Whether `facets` form a two-section loft along a world axis (see the module docs), within
/// `tol` (mm). A twisted loft, a prism and a straight sweep are no loft.
#[must_use]
pub fn classify_loft(facets: &[Facet], tol: f64) -> Option<LoftInfo> {
    let regions = plane_regions(facets, tol);
    for axis in 0..3 {
        let Some(s) = sections_along(facets, &regions, axis, tol) else { continue };
        if s.translated(tol).is_some() {
            continue; // congruent sections: a prism or a straight sweep, not a loft
        }
        if twist_deg(&s).abs() > MAX_TWIST_DEG {
            return None; // the top section is turned: a twisted loft is refused in this slice
        }
        let flat = |ring: &[Vec3]| -> Vec<P2> { ring.iter().map(|p| s.across(*p)).collect() };
        let (ab, at) = (signed_area(&flat(&s.bottom)), signed_area(&flat(&s.top)));
        return Some(LoftInfo {
            axis: axis_of(axis),
            sections: 2,
            corners: s.bottom.len(),
            height: s.top[0][axis] - s.bottom[0][axis],
            scale: (at / ab).sqrt(),
        });
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::surface::facets;

    pub(crate) const TOL: f64 = 0.01;

    /// A closed solid between the ring `bottom` at z = 0 and the ring `top` at z = `h` (both
    /// counter-clockwise, corner `i` joined to corner `i`): fan caps and two triangles per side.
    pub(crate) fn between(bottom: &[P2], top: &[P2], h: f64) -> Vec<Facet> {
        let n = bottom.len();
        let b = |i: usize| [bottom[i % n][0], bottom[i % n][1], 0.0];
        let t = |i: usize| [top[i % n][0], top[i % n][1], h];
        let mut tris = Vec::new();
        for i in 1..n - 1 {
            tris.push([b(0), b(i + 1), b(i)]);
            tris.push([t(0), t(i), t(i + 1)]);
        }
        for i in 0..n {
            tris.push([b(i), b(i + 1), t(i + 1)]);
            tris.push([b(i), t(i + 1), t(i)]);
        }
        facets(&Mesh::new(tris))
    }

    pub(crate) fn rect(w: f64, l: f64, dx: f64, dy: f64) -> Vec<P2> {
        vec![[dx, dy], [dx + w, dy], [dx + w, dy + l], [dx, dy + l]]
    }

    #[test]
    fn a_tapered_block_is_a_loft() {
        // 40 x 30 at the bottom to 20 x 15 centred on top, 20 high.
        let loft = classify_loft(&between(&rect(40.0, 30.0, 0.0, 0.0), &rect(20.0, 15.0, 10.0, 7.5), 20.0), TOL).expect("a loft");
        assert_eq!((loft.axis, loft.sections, loft.corners), (Axis::Z, 2, 4));
        assert!((loft.height - 20.0).abs() < 1e-9 && (loft.scale - 0.5).abs() < 1e-9, "{loft:?}");
    }

    #[test]
    fn a_rectangle_to_square_loft_is_found_whatever_corner_the_top_ring_starts_at() {
        let mut top = rect(20.0, 20.0, 10.0, 5.0);
        let facets = between(&rect(40.0, 30.0, 0.0, 0.0), &top, 15.0);
        assert!(classify_loft(&facets, TOL).is_some());
        // The same solid with the top ring stored from another corner.
        top.rotate_left(1);
        let shifted: Vec<P2> = rect(40.0, 30.0, 0.0, 0.0).into_iter().cycle().skip(1).take(4).collect();
        assert!(classify_loft(&between(&shifted, &top, 15.0), TOL).is_some());
    }

    #[test]
    fn a_frustum_of_a_faceted_circle_is_a_loft() {
        let circle =
            |r: f64| (0..24).map(|i| f64::from(i) * std::f64::consts::TAU / 24.0).map(|a| [r * a.cos(), r * a.sin()]).collect::<Vec<P2>>();
        let loft = classify_loft(&between(&circle(10.0), &circle(6.0), 12.0), TOL).expect("a cone frustum is a loft");
        assert_eq!(loft.corners, 24);
        assert!((loft.scale - 0.6).abs() < 1e-9, "{loft:?}");
    }

    #[test]
    fn a_prism_and_an_oblique_prism_are_no_loft() {
        let r = rect(20.0, 10.0, 0.0, 0.0);
        assert_eq!(classify_loft(&between(&r, &r, 10.0), TOL), None, "prism");
        assert_eq!(classify_loft(&between(&r, &rect(20.0, 10.0, 5.0, 2.0), 10.0), TOL), None, "straight sweep");
    }

    #[test]
    fn a_twisted_section_is_no_loft() {
        // A 20 mm square turned by 30° on top, corners joined in order.
        let (s, c) = 30f64.to_radians().sin_cos();
        let top: Vec<P2> = rect(20.0, 20.0, -10.0, -10.0).iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c]).collect();
        assert_eq!(classify_loft(&between(&rect(20.0, 20.0, -10.0, -10.0), &top, 10.0), TOL), None);
    }

    #[test]
    fn a_stepped_part_and_a_changing_corner_count_are_no_loft() {
        let cake =
            crate::synth::stack(&[(rect(40.0, 30.0, 0.0, 0.0), 0.0, 10.0), (rect(20.0, 15.0, 10.0, 7.5), 10.0, 20.0)], &[], 16, [0.0; 3]);
        assert_eq!(classify_loft(&facets(&cake), TOL), None, "two up-facing caps: a step, not a loft");
        let tri = [[0.0, 0.0], [20.0, 0.0], [10.0, 15.0]];
        let mut mesh = between(&rect(20.0, 20.0, 0.0, 0.0), &rect(20.0, 20.0, 0.0, 0.0), 10.0);
        mesh.truncate(2); // a bottom cap only
        mesh.extend(between(&tri, &tri, 10.0));
        assert_eq!(classify_loft(&mesh, TOL), None, "no consistent pair of sections");
    }
}
