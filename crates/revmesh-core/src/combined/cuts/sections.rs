//! Cross-sections of mesh facets and extruded outlines used by the cut reader.

#![allow(clippy::many_single_char_names)] // coordinates and endpoints, as in the geometry

use std::rc::Rc;

use super::{Axis, Context, P2, Vec3, area2};

/// Where the triangle `t` (in an axis's frame) crosses the plane at `h` along it: the two points
/// on its sides, corners at or below `h` counted below.
pub(crate) fn section(t: &[Vec3; 3], h: f64) -> Option<[P2; 2]> {
    let mut cross: Vec<P2> = Vec::with_capacity(2);
    for i in 0..3 {
        let (p, q) = edge(t[i], t[(i + 1) % 3]);
        if (p[2] > h) != (q[2] > h) {
            cross.push(crossing(p, q, h));
        }
    }
    let [a, c] = cross[..] else { return None };
    Some([a, c])
}

/// An edge's ends in a fixed order, so both triangles sharing it compute its crossing alike.
fn edge(p: Vec3, q: Vec3) -> (Vec3, Vec3) {
    if (p[0], p[1], p[2]) <= (q[0], q[1], q[2]) { (p, q) } else { (q, p) }
}

/// Where the edge from `p` to `q` crosses the plane at `h` (third coordinate).
fn crossing(p: Vec3, q: Vec3, h: f64) -> P2 {
    let s = (h - p[2]) / (q[2] - p[2]);
    [p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]
}

/// The sections read so far, by axis and height. The slab reader asks for the same few hundred
/// heights again for every piece, slab and reading: on parts with a dozen finely meshed bores
/// sixty thousand times, nearly all of its time.
#[derive(Default)]
pub(crate) struct SectionCache {
    #[allow(clippy::type_complexity)] // a section or none, by where it was read
    read: std::cell::RefCell<std::collections::HashMap<(usize, u64, bool), Option<Rc<Vec<Vec<P2>>>>>>,
    points: std::cell::Cell<usize>,
}

/// The most section corners kept (16 bytes each); sections past them are read anew each time.
const MAX_KEPT_POINTS: usize = 500_000;

/// [`section_less_bands`], kept for the next time it is asked for.
pub(super) fn mesh_section_less_bands(cx: &Context, axis: Axis, h: f64) -> Option<Rc<Vec<Vec<P2>>>> {
    let key = (axis.index(), h.to_bits(), cx.bands_off_material);
    if let Some(known) = cx.sections.read.borrow().get(&key) {
        return known.clone();
    }
    let found = section_less_bands(cx, axis, h).map(Rc::new);
    let points = cx.sections.points.get() + found.as_ref().map_or(0, |rings| rings.iter().map(Vec::len).sum());
    if points <= MAX_KEPT_POINTS {
        cx.sections.points.set(points);
        cx.sections.read.borrow_mut().insert(key, found.clone());
    }
    found
}

/// The mesh's material section at `h`, less the step bands' bounding boxes (roadmap 11.3):
/// where the section plane meets a box, its rectangle comes off the material, so a treatment's
/// own region does not stop the removal reading the wall it hangs from.
fn section_less_bands(cx: &Context, axis: Axis, h: f64) -> Option<Vec<Vec<P2>>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let mut mesh = mesh_section(cx.triangles, cx.corner, axis, h)?;
    if cx.band_boxes.is_empty() || !cx.bands_off_material {
        return Some(mesh);
    }
    for &(lo, hi) in cx.band_boxes {
        let rot: Vec<Vec3> = [
            [lo[0], lo[1], lo[2]],
            [hi[0], lo[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [lo[0], hi[1], lo[2]],
            [lo[0], lo[1], hi[2]],
            [hi[0], lo[1], hi[2]],
            [hi[0], hi[1], hi[2]],
            [lo[0], hi[1], hi[2]],
        ]
        .iter()
        .map(|&p| axis.rotate([p[0] - cx.corner[0], p[1] - cx.corner[1], p[2] - cx.corner[2]]))
        .collect();
        let (w_lo, w_hi) = rot.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p[2]), c.max(p[2])));
        if h < w_lo || h > w_hi {
            continue;
        }
        let (u_lo, u_hi) = rot.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p[0]), c.max(p[0])));
        let (v_lo, v_hi) = rot.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p[1]), c.max(p[1])));
        let rect: Vec<Vec<P2>> = vec![vec![[u_lo, v_lo], [u_hi, v_lo], [u_hi, v_hi], [u_lo, v_hi]]];
        mesh = mesh.overlay(&rect, OverlayRule::Difference, FillRule::EvenOdd).into_iter().flatten().collect();
    }
    Some(mesh)
}

/// The mesh's section at `h` along `axis` (in its frame), its `triangles` moved by `-corner` as
/// they are read (no copy of the mesh): the loops their sections chain into. `None` when a point
/// of it is not shared by exactly two triangles (the mesh is open there).
pub(crate) fn mesh_section(triangles: &[[Vec3; 3]], corner: Vec3, axis: Axis, h: f64) -> Option<Vec<Vec<P2>>> {
    let key = |p: P2| (p[0].to_bits(), p[1].to_bits());
    let mut next: std::collections::HashMap<(u64, u64), Vec<P2>> = std::collections::HashMap::new();
    for t in triangles {
        let t = t.map(|p| axis.rotate([p[0] - corner[0], p[1] - corner[1], p[2] - corner[2]]));
        if let Some([a, c]) = section(&t, h) {
            if key(a) == key(c) {
                continue;
            }
            next.entry(key(a)).or_default().push(c);
            next.entry(key(c)).or_default().push(a);
        }
    }
    if next.values().any(|v| v.len() != 2) {
        return None;
    }
    let mut seen: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
    let mut loops = Vec::new();
    let mut starts: Vec<(u64, u64)> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        if !seen.insert(start) {
            continue;
        }
        let first = [f64::from_bits(start.0), f64::from_bits(start.1)];
        let mut ring = vec![first];
        let (mut prev, mut at) = (start, key(next[&start][0]));
        while at != start {
            if !seen.insert(at) {
                return None;
            }
            ring.push([f64::from_bits(at.0), f64::from_bits(at.1)]);
            let n = &next[&at];
            let step = if key(n[0]) == prev { key(n[1]) } else { key(n[0]) };
            (prev, at) = (at, step);
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    Some(loops)
}

/// The section at `h` along `axis` (in its frame) of the intersection of the extrusions
/// `rings` (each its axis and rings) within the box `size`. Boundaries counter-clockwise,
/// openings clockwise.
pub(super) fn hull_section(rings: &[(Axis, Vec<Vec<P2>>)], axis: Axis, h: f64, size: Vec3) -> Vec<Vec<P2>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let world = axis.profile_axes();
    let bounds = |k: usize| {
        let (x, y): (f64, f64) = (0.0, axis.profile_sign(k) * size[world[k]]);
        (x.min(y), x.max(y))
    };
    let (r0, r1) = (bounds(0), bounds(1));
    let mut shapes: Vec<Vec<Vec<P2>>> = vec![vec![vec![[r0.0, r1.0], [r0.1, r1.0], [r0.1, r1.1], [r0.0, r1.1]]]];
    for (a, rs) in rings {
        let clip = prism_section(*a, rs, None, axis, h, size);
        if clip.is_empty() {
            return Vec::new();
        }
        shapes = shapes.overlay(&clip, OverlayRule::Intersect, FillRule::EvenOdd);
    }
    let mut out = Vec::new();
    for shape in shapes {
        for (k, mut ring) in shape.into_iter().enumerate() {
            ring.dedup();
            if ring.len() < 3 {
                continue;
            }
            if (k == 0) != (area2(&ring) > 0.0) {
                ring.reverse();
            }
            out.push(ring);
        }
    }
    out
}

/// The section at `h` along `axis` (in its frame) of a prism along `a` whose profile is `rings`
/// (even-odd), over `span` along `a` (`None`: through the box `size`, and a little past it):
/// its rings when `a` is the axis (none outside the span), else the rectangles its profile's
/// intervals at `h` sweep over the span. Even-odd rings, none when the plane misses it.
pub(super) fn prism_section(a: Axis, rings: &[Vec<P2>], span: Option<(f64, f64)>, axis: Axis, h: f64, size: Vec3) -> Vec<Vec<P2>> {
    let b = axis.index();
    if a == axis {
        return match span {
            Some((from, to)) if h <= from || h >= to => Vec::new(),
            _ => rings.to_vec(),
        };
    }
    let world = axis.profile_axes();
    // The extent along the axis's frame coordinate `k`, over the span where `k` runs along `a`.
    let range = |k: usize| {
        let sign = axis.profile_sign(k);
        let (lo, hi) = match span {
            Some(s) if world[k] == a.index() => s,
            _ => (-1.0, size[world[k]] + 1.0),
        };
        ((sign * lo).min(sign * hi), (sign * lo).max(sign * hi))
    };
    let (r0, r1) = (range(0), range(1));
    let rect = |x0: f64, x1: f64, y0: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let pa = a.profile_axes();
    let Some(kb) = (0..2).find(|&k| pa[k] == b) else { return Vec::new() };
    let kc = 1 - kb;
    let at = a.profile_sign(kb) * h;
    let mut cross: Vec<f64> = Vec::new();
    for r in rings {
        for i in 0..r.len() {
            let (p, q) = (r[i], r[(i + 1) % r.len()]);
            if (p[kb] > at) != (q[kb] > at) {
                cross.push(p[kc] + (at - p[kb]) / (q[kb] - p[kb]) * (q[kc] - p[kc]));
            }
        }
    }
    cross.sort_by(f64::total_cmp);
    let Some(j) = (0..2).find(|&k| world[k] == pa[kc]) else { return Vec::new() };
    let sign = a.profile_sign(kc) * axis.profile_sign(j);
    cross
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| {
            let (lo, hi) = ((sign * w[0]).min(sign * w[1]), (sign * w[0]).max(sign * w[1]));
            if j == 0 { rect(lo, hi, r1.0, r1.1) } else { rect(r0.0, r0.1, lo, hi) }
        })
        .collect()
}
