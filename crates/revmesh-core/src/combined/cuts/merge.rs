use super::super::silhouette::{P2, area2, segment_distance};
use super::{inside_or_on, same_ring};
use crate::mesh::Vec3;
use crate::recognize::Cut;

/// How much of the cut `b`'s removal area (outline less islands) lies outside `a`'s, in mm².
pub(super) fn area_outside(b: &Cut, a: &Cut) -> f64 {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let rings = |c: &Cut| -> Vec<Vec<P2>> { std::iter::once(c.outline.clone()).chain(c.islands.iter().cloned()).collect() };
    let left: Vec<Vec<Vec<P2>>> = rings(b).overlay(&rings(a), OverlayRule::Difference, FillRule::EvenOdd);
    left.iter()
        .map(|shape| shape.iter().enumerate().map(|(k, r)| if k == 0 { area2(r).abs() } else { -area2(r).abs() }).sum::<f64>() / 2.0)
        .sum()
}

/// Whether the cut `b`'s removal area lies within `a`'s (up to a skin of `tol` round `b`), and
/// is more than that skin itself (a sliver lies within anything).
pub(super) fn within_cut(b: &Cut, a: &Cut, tol: f64) -> bool {
    let perimeter: f64 = (0..b.outline.len())
        .map(|i| {
            let (p, q) = (b.outline[i], b.outline[(i + 1) % b.outline.len()]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .sum();
    let area = area2(&b.outline).abs() / 2.0 - b.islands.iter().map(|r| area2(r).abs() / 2.0).sum::<f64>();
    let skin = 2.0 * tol * perimeter;
    area > 2.0 * skin && area_outside(b, a) <= skin
}

/// Whether two cuts leave the same islands standing (roadmap 11.3): same count, each ring the
/// same, whatever order they were read in. Cuts with different islands are no two readings of
/// one removal volume — one carries a boss the other spans past — so they never merge.
pub(super) fn same_islands(a: &[Vec<P2>], b: &[Vec<P2>], tol: f64) -> bool {
    if a.len() != b.len() {
        return false;
    }
    // Order-independent ring matching: sort by a corner key is not a canonical order (two rings
    // can share it), so each ring of `a` takes any not-yet-taken equal ring of `b`.
    let mut taken = vec![false; b.len()];
    'outer: for x in a {
        for (j, y) in b.iter().enumerate() {
            if !taken[j] && same_ring(x, y, tol) {
                taken[j] = true;
                continue 'outer;
            }
        }
        return false;
    }
    true
}

/// Whether one cut's outline crosses another's islands (a containment merge between them would
/// erase the boss): an island's ring is a corner inside the other's outline, out of its islands,
/// or sides crossing — the same test as [`outlines_overlap`], with the island as the outline.
pub(super) fn islands_cross(a: &Cut, b: &Cut, tol: f64) -> bool {
    let ring_as_cut = |r: &[P2], c: &Cut| Cut { axis: c.axis, outline: r.to_vec(), from: c.from, to: c.to, islands: Vec::new() };
    a.islands.iter().any(|r| outlines_overlap(&ring_as_cut(r, a), b, tol))
        || b.islands.iter().any(|r| outlines_overlap(&ring_as_cut(r, b), a, tol))
}

/// Cuts along one axis that the pieces read twice or nested (roadmap 11.3): two pieces of one
/// removal volume read as one cut each (a slot's two walls), or a deeper pocket inside a wider
/// one from the same face. Where one cut's area lies within the other's, the union of the two
/// prisms is the wider cut over its span plus the narrower one over the rest of its own: the
/// narrower is dropped when its span lies within the wider's, else trimmed to the part beyond
/// it; two cuts with the same area are one over both spans. Two readings of one volume merge
/// over both spans only when their island sets are the same (see [`same_islands`]) — merging
/// spans would erase one cut's boss. A containment trim keeps both cuts' islands on their own
/// spans and is allowed with different island sets, as long as neither outline crosses the
/// other's islands (see [`islands_cross`]).
pub(super) fn merge_same_axis(cuts: &mut Vec<Cut>, tol: f64) {
    let mut changed = true;
    let mut rounds = 0;
    while changed && rounds < 64 {
        changed = false;
        rounds += 1;
        'pairs: for i in 0..cuts.len() {
            for j in 0..cuts.len() {
                if i == j || cuts[i].axis != cuts[j].axis {
                    continue;
                }
                let (a, b) = (&cuts[i], &cuts[j]);
                // Spans that overlap, `b`'s area within `a`'s.
                if a.to.min(b.to) - a.from.max(b.from) <= tol || !within_cut(b, a, tol) {
                    continue;
                }
                let same = within_cut(a, b, tol);
                if !same && !outlines_overlap(a, b, tol) {
                    continue;
                }
                // A span merge keeps only one island set; a containment trim keeps both. Neither
                // may erase a boss: different island sets are fine for a trim only when no
                // outline crosses the other's islands.
                if same && !same_islands(&a.islands, &b.islands, tol) {
                    continue;
                }
                if !same && islands_cross(a, b, tol) {
                    continue;
                }
                if same {
                    let (from, to) = (a.from.min(b.from), a.to.max(b.to));
                    cuts[i].from = from;
                    cuts[i].to = to;
                    cuts.remove(j);
                    changed = true;
                    break 'pairs;
                }
                if b.from >= a.from - tol && b.to <= a.to + tol {
                    cuts.remove(j);
                } else if b.from >= a.from - tol {
                    cuts[j].from = a.to;
                } else if b.to <= a.to + tol {
                    cuts[j].to = a.from;
                } else {
                    continue;
                }
                changed = true;
                break 'pairs;
            }
        }
    }
}

/// Whether two cuts' outlines share more than their sides: a corner of one lies inside the other
/// (farther than `tol` from its sides, and out of its islands), or their sides cross.
pub(super) fn outlines_overlap(a: &Cut, b: &Cut, tol: f64) -> bool {
    let deep = |r: &[P2], p: P2| {
        let k = r.len();
        inside_or_on(r, p, 0.0) && (0..k).all(|i| segment_distance(p, r[i], r[(i + 1) % k]) > tol)
    };
    let within = |c: &Cut, p: P2| deep(&c.outline, p) && !c.islands.iter().any(|i| inside_or_on(i, p, tol));
    let side = |o: P2, p: P2, q: P2| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let cross = |p: P2, q: P2, r: P2, s: P2| {
        let len = |u: P2, v: P2| (v[0] - u[0]).hypot(v[1] - u[1]).max(f64::MIN_POSITIVE);
        let (d1, d2) = (side(p, q, r) / len(p, q), side(p, q, s) / len(p, q));
        let (d3, d4) = (side(r, s, p) / len(r, s), side(r, s, q) / len(r, s));
        d1 * d2 < 0.0 && d1.abs().min(d2.abs()) > tol && d3 * d4 < 0.0 && d3.abs().min(d4.abs()) > tol
    };
    let rings = |c: &Cut| -> Vec<Vec<P2>> { std::iter::once(c.outline.clone()).chain(c.islands.iter().cloned()).collect() };
    let crossing = rings(a).iter().any(|r| {
        rings(b).iter().any(|s| (0..r.len()).any(|i| (0..s.len()).any(|j| cross(r[i], r[(i + 1) % r.len()], s[j], s[(j + 1) % s.len()]))))
    });
    a.outline.iter().any(|&p| within(b, p)) || b.outline.iter().any(|&p| within(a, p)) || crossing
}

/// The cut's lowest corner's coordinates summed, to order cuts on one axis and floor.
pub(super) fn corner(outline: &[P2]) -> f64 {
    outline.iter().map(|p| p[0] + p[1]).fold(f64::INFINITY, f64::min)
}

/// The cut's bounding box in world coordinates (the part's box's corner at the origin).
pub(super) fn world_box(cut: &Cut) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
    for (k, &world) in cut.axis.profile_axes().iter().enumerate() {
        let sign = cut.axis.profile_sign(k);
        let values = cut.outline.iter().map(|p| sign * p[k]);
        lo[world] = values.clone().fold(f64::INFINITY, f64::min);
        hi[world] = values.fold(f64::NEG_INFINITY, f64::max);
    }
    (lo[cut.axis.index()], hi[cut.axis.index()]) = (cut.from, cut.to);
    (lo, hi)
}
