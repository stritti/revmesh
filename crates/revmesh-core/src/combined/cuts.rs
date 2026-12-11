//! Straight blind cuts into a combined extrusion: pockets and steps.
//!
//! mesh2cad subtracts straight cut extrusions along the axes from the intersection of outlines,
//! a blind pocket that opens on one face among them (`csg.py`, `cut_<n>`). The facets that do not
//! lie on the outlines' intersection's boundary are grouped into pieces that touch. A piece is a
//! cut along an axis when its facets facing along the axis are its ends (those facing up the
//! axis in one plane, its start; those facing down it in another, its end) and the rest are
//! parallel to the axis (its walls). Its outline is the ends' silhouette; an end without facets
//! is where it opens, through the bounding box's face. A rectangular pocket is a cut along each
//! axis; as mesh2cad, the longest wins, and the first of X, Y and Z when they tie.

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

use super::silhouette::{self, P2, area2, segment_distance};
use super::{PARALLEL, SIDE_COS};

use crate::mesh::{Vec3, snap_mm};
use crate::reason::Reason;
use crate::recognize::{Axis, Cut};

/// A facet: its corners and its unit normal.
type Facet = ([Vec3; 3], Vec3);

/// How far, in tolerances, an island the outlines hold is grown out of their sides it touches.
const ISLAND_CLEAR: f64 = 10.0;

/// Heights through a cut's span checked beside a wall that stops short of it.
const WALL_SAMPLES: usize = 16;

/// At most this many facets are grouped into cuts (each pair is compared).
const MAX_FACETS: usize = 4096;

/// A corner on a grid of the tolerance, to match corners that coincide.
type Cell = (i64, i64);

/// Whether a ring along an axis traces a curved wall standing over `from..to` there.
type Round<'a> = &'a dyn Fn(Axis, &[P2], f64, f64) -> bool;

/// What the cuts are read against: whether the outlines' intersection holds a point (`material`),
/// and whether a ring along an axis traces a curved wall standing over a span there (`round`).
pub(super) struct Context<'a> {
    pub(super) material: &'a dyn Fn(Vec3) -> bool,
    pub(super) round: Round<'a>,
    /// Each extrusion's axis and rings (its outline first, arc sides traced).
    pub(super) rings: &'a [(Axis, Vec<Vec<P2>>)],
}

/// The cuts the facets `inside` the outlines' intersection make, in the order of their axes
/// (X, Y, Z), starts and positions. `Err` when a piece is no straight blind cut, or cuts overlap.
pub(super) fn find_cuts(inside: &[Facet], size: Vec3, tol: f64, cx: &Context) -> Result<Vec<Cut>, Reason> {
    if inside.is_empty() {
        return Ok(Vec::new());
    }
    if inside.len() > MAX_FACETS {
        return Err(Reason::new("reason.combined.too_many_inside").with("max", MAX_FACETS));
    }
    let mut cuts = Vec::new();
    for piece in pieces(inside, tol) {
        let facets: Vec<&Facet> = piece.iter().map(|&i| &inside[i]).collect();
        // The longest of the axes the piece is a cut along, the first on a tie.
        let best = [Axis::X, Axis::Y, Axis::Z].into_iter().filter_map(|axis| cut_along(&facets, axis, size, tol, cx)).fold(
            None,
            |best: Option<Vec<Cut>>, cut| {
                if best.as_ref().is_none_or(|b| cut[0].to - cut[0].from > b[0].to - b[0].from + tol) { Some(cut) } else { best }
            },
        );
        cuts.extend(best.ok_or(super::INSIDE)?);
    }
    cuts.sort_by(|a, b| {
        a.axis.index().cmp(&b.axis.index()).then(a.from.total_cmp(&b.from)).then(corner(&a.outline).total_cmp(&corner(&b.outline)))
    });
    // Cuts along one axis must not overlap where their outlines do; cuts along two axes may (a
    // window through the part along X crossing one along Y), as long as no three do, so the
    // volume takes each crossing back once.
    let boxes: Vec<(Vec3, Vec3)> = cuts.iter().map(world_box).collect();
    let meet = |i: usize, j: usize| (0..3).all(|k| boxes[i].1[k].min(boxes[j].1[k]) - boxes[i].0[k].max(boxes[j].0[k]) > tol);
    for (i, a) in cuts.iter().enumerate() {
        for (j, b) in cuts.iter().enumerate().skip(i + 1) {
            // Boxes on one axis can overlap where the outlines do not (pockets round a hub).
            let apart = a.axis == b.axis && !outlines_overlap(a, b, tol);
            let crossing = a.axis != b.axis && !(0..cuts.len()).any(|k| k != i && k != j && meet(i, k) && meet(j, k));
            if !apart && !crossing && meet(i, j) {
                return Err(Reason::new("reason.combined.cuts_overlap"));
            }
        }
    }
    Ok(cuts)
}

/// Whether two cuts' outlines share more than their sides: a corner of one lies inside the other
/// (farther than `tol` from its sides, and out of its islands), or their sides cross.
fn outlines_overlap(a: &Cut, b: &Cut, tol: f64) -> bool {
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
fn corner(outline: &[P2]) -> f64 {
    outline.iter().map(|p| p[0] + p[1]).fold(f64::INFINITY, f64::min)
}

/// The cut's bounding box in world coordinates (the part's box's corner at the origin).
fn world_box(cut: &Cut) -> (Vec3, Vec3) {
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

/// The facets grouped into pieces that touch: sharing a corner, or one's corner on the other's
/// side (an exporter splits a wall where the floor's corners are).
fn pieces(facets: &[Facet], tol: f64) -> Vec<Vec<usize>> {
    let n = facets.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let near = |p: &Vec3, a: &Vec3, b: &Vec3| {
        let d = crate::mesh::sub(*b, *a);
        let len2 = crate::mesh::dot(d, d);
        let t = if len2 > 0.0 { (crate::mesh::dot(crate::mesh::sub(*p, *a), d) / len2).clamp(0.0, 1.0) } else { 0.0 };
        crate::mesh::length(crate::mesh::sub(*p, [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]])) <= tol
    };
    let touch = |s: &[Vec3; 3], t: &[Vec3; 3]| s.iter().any(|p| (0..3).any(|i| near(p, &t[i], &t[(i + 1) % 3])));
    for i in 0..n {
        for j in i + 1..n {
            if touch(&facets[i].0, &facets[j].0) || touch(&facets[j].0, &facets[i].0) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().collect()
}

/// The root of `i`'s set in the union-find forest `parent`, its path halved on the way.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The piece as cuts along `axis`, if it is: its facets facing up the axis all in one plane (their
/// start) and those facing down it in another (their end), the others parallel to the axis. The
/// ends' silhouette is one outline, or, where it is not (the floor's parts meet only at corners,
/// as pockets between ribs that taper to a point), the outlines of the ends' parts that share
/// sides, one cut each, all with the same span.
fn cut_along(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    let b = axis.index();
    let (ends, walls): (Vec<&Facet>, Vec<&Facet>) = facets.iter().copied().partition(|(_, n)| n[b].abs() >= 1.0 - PARALLEL);
    if walls.iter().any(|(_, n)| n[b].abs() > PARALLEL) {
        return None;
    }
    if ends.is_empty() {
        let rings: Vec<&[P2]> = cx.rings.iter().filter(|(a, _)| *a == axis).flat_map(|(_, r)| r.iter().map(Vec::as_slice)).collect();
        return open_cut(&walls, axis, size, tol, material, &rings).map(|cut| vec![cut]);
    }
    // A terraced pocket (a counterbore, a ledge round a deeper pocket): its floors face one way
    // in several planes, and nothing faces back (it opens through the box's face). It is cut in
    // slabs from that face down: each from one floor's plane to the next, its outline the floors
    // at that plane and beyond seen along the axis. The slabs touch only face to face, and each
    // outline is the deeper part's whole, so floors of one plane meeting at corners stay one.
    for up in [true, false] {
        let mut levels: Vec<f64> = Vec::new();
        for (t, n) in &ends {
            if (n[b] > 0.0) == up && !levels.iter().any(|l| (l - t[0][b]).abs() <= tol) {
                levels.push(snap_mm(t[0][b]));
            }
        }
        if levels.len() > 1 && ends.iter().all(|(_, n)| (n[b] > 0.0) == up) {
            // From the face the pocket opens through inwards.
            levels.sort_by(|x, y| if up { y.total_cmp(x) } else { x.total_cmp(y) });
            let mut cuts = Vec::new();
            let mut start = if up { size[b] } else { 0.0 };
            for level in levels {
                let beyond: Vec<&Facet> =
                    ends.iter().copied().filter(|(t, _)| if up { t[0][b] <= level + tol } else { t[0][b] >= level - tol }).collect();
                let (from, to) = if up { (level, start) } else { (start, level) };
                cuts.extend(cut_span(&beyond, &walls, axis, from, to, tol, cx)?);
                start = level;
            }
            return Some(cuts);
        }
    }
    // The plane the facets facing one way lie in, or the box's face where there are none.
    let plane = |up: bool, face: f64| -> Option<f64> {
        let mut at = ends.iter().filter(|(_, n)| (n[b] > 0.0) == up).flat_map(|(t, _)| t.iter().map(|p| p[b]));
        let Some(first) = at.next() else { return Some(face) };
        at.all(|v| (v - first).abs() <= tol).then_some(snap_mm(first))
    };
    let (from, to) = (plane(true, 0.0)?, plane(false, size[b])?);
    cut_span(&ends, &walls, axis, from, to, tol, cx)
}

/// The cut (or cuts, see [`cut_along`]) along `axis` from `from` to `to` whose outline is the
/// silhouette of the `ends` seen along it, with the `walls` round it.
fn cut_span(ends: &[&Facet], walls: &[&Facet], axis: Axis, from: f64, to: f64, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    if to - from <= tol {
        return None;
    }
    let projected: Vec<[P2; 3]> = ends
        .iter()
        .map(|(t, _)| {
            t.map(|p| {
                let q = axis.rotate(p);
                [q[0], q[1]]
            })
        })
        .collect();
    let rotated: Vec<[Vec3; 3]> = walls.iter().map(|(t, _)| t.map(|p| axis.rotate(p))).collect();
    // Whether the outlines hold material just inside the (counter-clockwise) ring, half way up
    // the cut: a little left of its longest side's middle.
    let held = |r: &[P2]| {
        let k = r.len();
        let Some(i) = (0..k).max_by(|&i, &j| {
            let len = |i: usize| (r[(i + 1) % k][0] - r[i][0]).hypot(r[(i + 1) % k][1] - r[i][1]);
            len(i).total_cmp(&len(j))
        }) else {
            return false;
        };
        let (a, c) = (r[i], r[(i + 1) % k]);
        let len = (c[0] - a[0]).hypot(c[1] - a[1]);
        if len <= 20.0 * tol {
            return false;
        }
        let step = 10.0 * tol / len;
        let p = [f64::midpoint(a[0], c[0]) - (c[1] - a[1]) * step, f64::midpoint(a[1], c[1]) + (c[0] - a[0]) * step];
        material(axis.unrotate([p[0], p[1], f64::midpoint(from, to)]))
    };
    let cut = |rings: Vec<Vec<P2>>| -> Option<Cut> {
        // One outline; openings through its floor (where a hole goes on down from it, as under a
        // nut trap) are another feature's, which the volume then holds.
        let (mut outer, inner): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
        if outer.len() != 1 {
            return None;
        }
        let outline = outer.remove(0);
        // An inner loop with walls along it is an island the cut leaves standing, as is one along
        // a curved wall standing over the cut's span that the outlines hold material in (a hub,
        // whose round wall is no flat wall's). Any other is an opening through the floor.
        let snap = |r: Vec<P2>| -> Vec<P2> { r.into_iter().map(|p| p.map(snap_mm)).collect() };
        let islands: Vec<Vec<P2>> = inner
            .into_iter()
            .map(|mut r| {
                r.reverse();
                r
            })
            .filter_map(|r| {
                if rotated.iter().any(|t| on_ring(&r, t, tol)) {
                    Some(r)
                } else if (cx.round)(axis, &r, from, to) && held(&r) {
                    // Its round wall touches the outlines' sides where they hold it (a hub
                    // inside the square the outlines across leave): SolidCraft cannot imprint
                    // a corner on a face it only touches, so the island stands a hair proud
                    // of them, where they cut it off again.
                    Some(grown(&r, ISLAND_CLEAR * tol))
                } else {
                    None
                }
            })
            .map(snap)
            .collect();
        Some(Cut { axis, outline: snap(outline), from, to, islands })
    };
    if let Some(one) = silhouette::loops(projected.clone(), tol).ok().and_then(&cut) {
        return Some(vec![one]);
    }
    // Parts meeting at corners, with the empty wedges between them closed (pockets round a hub
    // between ribs that taper to its wall): one cut, if that reads. A wedge is bridged where the outlines hold no material in it over the cut's span: cutting
    // it takes nothing the mesh has, and makes the pockets one cut, not several meeting at points.
    let empty = |t: &[P2; 3]| {
        let mid = f64::midpoint(from, to);
        [[1.0, 1.0, 1.0], [4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0]].iter().all(|w| {
            let sum = w[0] + w[1] + w[2];
            let p = [0, 1].map(|k| (w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]) / sum);
            !material(axis.unrotate([p[0], p[1], mid]))
        })
    };
    let bridged = bridges(&projected, tol, &empty);
    if !bridged.is_empty() {
        let mut all = projected.clone();
        all.extend(bridged);
        // Only round a hub: elsewhere (a stack's shelves meeting at corners) the parts are read
        // as they are, or the part is left to another recogniser.
        if let Some(one) =
            silhouette::loops(all, tol).ok().and_then(&cut).filter(|c| c.islands.iter().any(|r| (cx.round)(axis, r, from, to)))
        {
            return Some(vec![one]);
        }
    }
    let parts = edge_parts(&projected, tol);
    if parts.len() < 2 {
        return None;
    }
    parts.into_iter().map(|part| cut(silhouette::loops(part, tol).ok()?)).collect()
}

/// The walls (all parallel to `axis`, no ends) as a cut whose ends lie on other features' faces
/// or the box's: a corner clipped off part of the height, or a slot through a boss. The cut spans
/// the walls' whole range along the axis; where a wall stops short of it (its edge runs along a
/// slanted or curved face of the outlines, as a slot through a rounded top), the outlines hold
/// no material just inside the wall beyond it (`material`), so cutting on takes nothing. Seen
/// along the axis, the walls trace one closed outline, or one open run (the material on its
/// right) whose ends lie on one of the `rings` of an extrusion along the same axis, closed along
/// it (a slot between a hook's prong and its arm, open where the outline ends), or else on the
/// box's sides, closed along them counter-clockwise round the box.
fn open_cut(walls: &[&Facet], axis: Axis, size: Vec3, tol: f64, material: &dyn Fn(Vec3) -> bool, rings: &[&[P2]]) -> Option<Cut> {
    let b = axis.index();
    let along = walls.iter().flat_map(|(t, _)| t.iter().map(|p| p[b]));
    let from = along.clone().fold(f64::INFINITY, f64::min);
    let to = along.fold(f64::NEG_INFINITY, f64::max);
    if walls.is_empty() || to - from <= tol || !walls.iter().all(|w| short_wall_clear(w, walls, axis, from, to, tol, material)) {
        return None;
    }
    // Each wall's side seen along the axis, the material on its right (the normal on its left).
    let mut sides: Vec<(P2, P2)> = Vec::new();
    for (t, n) in walls {
        let q = t.map(|p| axis.rotate(p));
        let m = axis.rotate(*n);
        let flat: Vec<P2> = q.iter().map(|p| [p[0], p[1]]).collect();
        // The facet's two most distant corners seen along the axis.
        let (mut a, mut c, mut far) = (flat[0], flat[1], -1.0);
        for i in 0..3 {
            for j in i + 1..3 {
                let d = (flat[i][0] - flat[j][0]).hypot(flat[i][1] - flat[j][1]);
                if d > far {
                    (a, c, far) = (flat[i], flat[j], d);
                }
            }
        }
        if far <= tol {
            continue;
        }
        if -(c[1] - a[1]) * m[0] + (c[0] - a[0]) * m[1] < 0.0 {
            std::mem::swap(&mut a, &mut c);
        }
        if !sides.iter().any(|&(p, q)| (p[0] - a[0]).hypot(p[1] - a[1]) <= tol && (q[0] - c[0]).hypot(q[1] - c[1]) <= tol) {
            sides.push((a, c));
        }
    }
    // Every side shorter than the tolerance seen along the axis: no wall to read.
    if sides.is_empty() {
        return None;
    }
    let close = |p: P2, q: P2| (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    // The sides chained end to start into one run.
    let start = (0..sides.len()).find(|&i| !sides.iter().any(|s| close(s.1, sides[i].0))).unwrap_or(0);
    let mut used = vec![false; sides.len()];
    used[start] = true;
    let mut run = vec![sides[start].0, sides[start].1];
    while let Some(k) = (0..sides.len()).find(|&k| !used[k] && close(sides[k].0, run[run.len() - 1])) {
        used[k] = true;
        run.push(sides[k].1);
    }
    if used.iter().any(|u| !u) {
        return None;
    }
    let closed = close(run[0], run[run.len() - 1]);
    let on_ring = if closed { None } else { rings.iter().find_map(|r| along_ring(r, run[run.len() - 1], run[0], tol)) };
    if closed {
        run.pop();
    } else if let Some(back) = on_ring {
        run.extend(back);
    } else {
        // Closed counter-clockwise along the box's sides, from the run's end to its start.
        let corners = [[0.0, 0.0, 0.0], size].map(|p| axis.rotate(p));
        let lo = [corners[0][0].min(corners[1][0]), corners[0][1].min(corners[1][1])];
        let hi = [corners[0][0].max(corners[1][0]), corners[0][1].max(corners[1][1])];
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        let at = |p: P2| -> Option<f64> {
            if (p[1] - lo[1]).abs() <= tol {
                Some(p[0] - lo[0])
            } else if (p[0] - hi[0]).abs() <= tol {
                Some(w + p[1] - lo[1])
            } else if (p[1] - hi[1]).abs() <= tol {
                Some(w + h + hi[0] - p[0])
            } else if (p[0] - lo[0]).abs() <= tol {
                Some(2.0 * w + h + hi[1] - p[1])
            } else {
                None
            }
        };
        let (end, begin) = (at(run[run.len() - 1])?, at(run[0])?);
        let perimeter = 2.0 * (w + h);
        let span = (begin - end).rem_euclid(perimeter);
        let box_corners = [(w, [hi[0], lo[1]]), (w + h, hi), (2.0 * w + h, [lo[0], hi[1]]), (perimeter, lo)];
        let mut passed: Vec<(f64, P2)> = box_corners
            .iter()
            .flat_map(|&(t, p)| [(t - end).rem_euclid(perimeter), (t - end).rem_euclid(perimeter) + perimeter].map(|d| (d, p)))
            .filter(|&(d, _)| d > tol && d < span - tol)
            .collect();
        passed.sort_by(|x, y| x.0.total_cmp(&y.0));
        run.extend(passed.into_iter().map(|(_, p)| p));
    }
    let outline: Vec<P2> = silhouette::drop_collinear(run, tol).into_iter().map(|p| p.map(snap_mm)).collect();
    // At least ten tolerances wide on average: a wall leaning off the axis by a hair (a sheared
    // wall) leaves only a sliver, which is no cut.
    let perimeter: f64 = (0..outline.len())
        .map(|i| (outline[(i + 1) % outline.len()][0] - outline[i][0]).hypot(outline[(i + 1) % outline.len()][1] - outline[i][1]))
        .sum();
    (outline.len() >= 3 && area2(&outline) > 10.0 * tol * perimeter).then(|| Cut {
        axis,
        outline,
        from: snap_mm(from),
        to: snap_mm(to),
        islands: Vec::new(),
    })
}

/// Whether the cut from `from` to `to` along `axis` takes nothing beside the wall `w` that the
/// walls do not bound: at heights through the span, just inside the wall's middle (along its
/// normal, into the cut), either a wall there covers the height or the outlines hold no material.
fn short_wall_clear(w: &Facet, walls: &[&Facet], axis: Axis, from: f64, to: f64, tol: f64, material: &dyn Fn(Vec3) -> bool) -> bool {
    let b = axis.index();
    let (t, n) = w;
    if t.iter().all(|p| (p[b] - from).abs() <= tol || (p[b] - to).abs() <= tol) {
        return true;
    }
    let mid = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let flat = |p: Vec3| {
        let q = axis.rotate(p);
        [q[0], q[1]]
    };
    let m = flat(mid);
    // The walls through the wall's middle seen along the axis, with their spans.
    let spans: Vec<(f64, f64)> = walls
        .iter()
        .filter(|(s, _)| {
            let q = s.map(flat);
            (0..3).any(|i| segment_distance(m, q[i], q[(i + 1) % 3]) <= tol)
        })
        .map(|(s, _)| (s.iter().map(|p| p[b]).fold(f64::INFINITY, f64::min), s.iter().map(|p| p[b]).fold(f64::NEG_INFINITY, f64::max)))
        .collect();
    (0..WALL_SAMPLES).all(|i| {
        let h = from + (to - from) * (i as f64 + 0.5) / WALL_SAMPLES as f64;
        if spans.iter().any(|&(lo, hi)| h >= lo - tol && h <= hi + tol) {
            return true;
        }
        let mut p = mid;
        p[b] = h;
        !material([0, 1, 2].map(|k| p[k] + 10.0 * tol * n[k]))
    })
}

/// The corners of the ring `ring` (counter-clockwise) passed walking it forwards from the point
/// `end` to the point `begin`, both on its sides (within `tol`); `None` when either is off it.
fn along_ring(ring: &[P2], end: P2, begin: P2, tol: f64) -> Option<Vec<P2>> {
    let n = ring.len();
    let place = |p: P2| -> Option<(usize, f64)> {
        (0..n).find_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            (segment_distance(p, a, b) <= tol).then(|| (i, (p[0] - a[0]).hypot(p[1] - a[1])))
        })
    };
    let ((i, s), (j, t)) = (place(end)?, place(begin)?);
    let mut out = Vec::new();
    // On one side, `begin` ahead of `end`: no corner passed.
    if i == j && t >= s {
        return Some(out);
    }
    let mut k = (i + 1) % n;
    for _ in 0..n {
        out.push(ring[k]);
        if k == j {
            return Some(out);
        }
        k = (k + 1) % n;
    }
    None
}

/// The wedges between parts of a floor that meet at a corner (or one part that runs round to meet
/// itself there): where a boundary side runs into such a corner and another runs out of it,
/// turning left, the triangle they span (counter-clockwise), when `empty` holds for it.
fn bridges(tris: &[[P2; 3]], tol: f64, empty: &dyn Fn(&[P2; 3]) -> bool) -> Vec<[P2; 3]> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut sides: std::collections::HashMap<(Cell, Cell), (P2, P2)> = std::collections::HashMap::new();
    for t in tris {
        // Counter-clockwise, as the silhouette takes them.
        let t = if area2(t) >= 0.0 { *t } else { [t[0], t[2], t[1]] };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if sides.remove(&(key(b), key(a))).is_none() {
                sides.insert((key(a), key(b)), (a, b));
            }
        }
    }
    let mut into: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    let mut out_of: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    for &(a, b) in sides.values() {
        into.entry(key(b)).or_default().push(a);
        out_of.entry(key(a)).or_default().push(b);
    }
    let mut wedges = Vec::new();
    for (v, from_all) in &into {
        let Some(to_all) = out_of.get(v).filter(|t| from_all.len() >= 2 && t.len() >= 2) else { continue };
        let v = [v.0 as f64 * tol, v.1 as f64 * tol];
        for &from in from_all {
            for &to in to_all {
                let turn = (from[0] - v[0]) * (to[1] - v[1]) - (from[1] - v[1]) * (to[0] - v[0]);
                if turn > 0.0 && empty(&[v, from, to]) {
                    wedges.push([v, from, to]);
                }
            }
        }
    }
    wedges.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]).then(a[0][1].total_cmp(&b[0][1])).then(a[1][0].total_cmp(&b[1][0])));
    wedges
}

/// The counter-clockwise ring grown outwards by `d`: each corner moved along the bisector of its
/// sides' outward normals, as far as keeps both sides `d` further out.
fn grown(ring: &[P2], d: f64) -> Vec<P2> {
    let k = ring.len();
    let normal = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % k]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(f64::MIN_POSITIVE);
        [(b[1] - a[1]) / len, -(b[0] - a[0]) / len]
    };
    (0..k)
        .map(|i| {
            let (m, n) = (normal((i + k - 1) % k), normal(i));
            let s = [m[0] + n[0], m[1] + n[1]];
            let cos = (s[0] * n[0] + s[1] * n[1]).max(0.1);
            [ring[i][0] + s[0] * d / cos, ring[i][1] + s[1] * d / cos]
        })
        .collect()
}

/// The triangles grouped into parts that share sides (both corners within `tol`, on a grid of
/// that size): parts that meet only at a corner stay apart.
fn edge_parts(tris: &[[P2; 3]], tol: f64) -> Vec<Vec<[P2; 3]>> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    let mut by_side: std::collections::HashMap<(Cell, Cell), usize> = std::collections::HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, c) = (key(t[k]), key(t[(k + 1) % 3]));
            let side = if a <= c { (a, c) } else { (c, a) };
            if let Some(&j) = by_side.get(&side) {
                let (ra, rb) = (root(&mut parent, i), root(&mut parent, j));
                parent[ra] = rb;
            } else {
                by_side.insert(side, i);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<[P2; 3]>> = std::collections::BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(*t);
    }
    groups.into_values().collect()
}

/// Whether every corner of `q` (in an axis's frame) lies on a side of `ring`.
fn on_ring(ring: &[P2], q: &[Vec3; 3], tol: f64) -> bool {
    let k = ring.len();
    q.iter().all(|p| (0..k).any(|i| segment_distance([p[0], p[1]], ring[i], ring[(i + 1) % k]) <= tol))
}

/// Whether the facet's `points` (its normal `n`) lie on the cut's boundary: on an end facing into
/// it, or on a side of its outline facing into it, within its span.
pub(super) fn on_cut(cut: &Cut, points: &[Vec3], n: Vec3, tol: f64) -> bool {
    let m = cut.axis.rotate(n);
    let q: Vec<Vec3> = points.iter().map(|p| cut.axis.rotate(*p)).collect();
    let end = |at: f64| q.iter().all(|p| (p[2] - at).abs() <= tol && inside_or_on(&cut.outline, [p[0], p[1]], tol));
    if m[2] >= 1.0 - PARALLEL {
        return end(cut.from);
    }
    if m[2] <= -1.0 + PARALLEL {
        return end(cut.to);
    }
    if m[2].abs() > PARALLEL || q.iter().any(|p| p[2] < cut.from - tol || p[2] > cut.to + tol) {
        return false;
    }
    // The material lies outside the cut and inside its islands: the facet faces into the cut, to
    // the left of the outline's sides and the right of an island's.
    let on_side = |ring: &[P2], left: f64| {
        let k = ring.len();
        (0..k).any(|i| {
            let (a, c) = (ring[i], ring[(i + 1) % k]);
            let d = [c[0] - a[0], c[1] - a[1]];
            let len = d[0].hypot(d[1]);
            let into = [-left * d[1] / len, left * d[0] / len];
            // Within twice the tolerance: the loop dropped the corners within it of its sides one
            // by one, so a run of them may stray a little further. That turns a short side (a
            // spline's tooth) by up to the angle twice the tolerance makes over its length.
            let cos = SIDE_COS.min((2.0 * tol / len).atan().cos());
            into[0] * m[0] + into[1] * m[1] >= cos && q.iter().all(|p| segment_distance([p[0], p[1]], a, c) <= 2.0 * tol)
        })
    };
    on_side(&cut.outline, 1.0) || cut.islands.iter().any(|r| on_side(r, -1.0))
}

/// Whether `p` lies inside the ring or within `tol` of its sides.
fn inside_or_on(ring: &[P2], p: P2, tol: f64) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if segment_distance(p, a, b) <= tol {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-3;

    /// A rectangular wall facet pair between `a` and `b` (seen along Z) from `z0` to `z1`, facing `n`.
    fn wall(a: P2, b: P2, z0: f64, z1: f64, n: Vec3) -> [Facet; 2] {
        let (p, q, r, s) = ([a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]);
        [([p, q, r], n), ([p, r, s], n)]
    }

    #[test]
    fn walls_alone_clip_a_corner_off_part_of_the_height() {
        // A vertical wall from (2, 0) to (0, 3), facing the box's corner at the origin, from z 2
        // up to the top: the corner is clipped off above z 2.
        let len = 13f64.sqrt();
        let n = [-3.0 / len, -2.0 / len, 0.0];
        let facets = wall([2.0, 0.0], [0.0, 3.0], 2.0, 10.0, n);
        let refs: Vec<&Facet> = facets.iter().collect();
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).expect("a cut");
        assert_eq!((cut.from, cut.to), (2.0, 10.0));
        let mut outline = cut.outline.clone();
        outline.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(outline, vec![[0.0, 0.0], [0.0, 3.0], [2.0, 0.0]]);
        assert!(area2(&cut.outline) > 0.0, "counter-clockwise: {:?}", cut.outline);
    }

    #[test]
    fn a_wall_leaning_by_a_hair_is_no_cut() {
        // Leaning 0.003 over its height: only a sliver, no cut.
        let facets = wall([0.003, 0.0], [0.0, 5.0], 0.0, 10.0, [-1.0, -0.0006, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn a_wall_thinner_than_the_tolerance_seen_along_its_axis_is_no_cut() {
        // 0.0005 wide and 100 tall (Codex review of #268): every side is shorter than the
        // tolerance, so there is nothing to chain, and no panic.
        let facets = wall([5.0, 5.0], [5.0005, 5.0], 0.0, 100.0, [0.0, -1.0, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 100.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn walls_ending_inside_the_part_are_no_open_cut() {
        let facets = wall([5.0, 5.0], [8.0, 9.0], 0.0, 10.0, [0.8, -0.6, 0.0]);
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn a_wall_stopping_short_where_the_outlines_hold_nothing_is_cut_on() {
        // The corner clip from (2, 0) to (0, 3), its wall split at its middle: the half at the
        // box's corner side stands from z 2, the other from z 5 (its foot runs along a slope of
        // the outlines). Below z 5 beside that half the outlines hold nothing: the cut runs from
        // z 2 all along. Where they hold material there, it is no cut.
        let len = 13f64.sqrt();
        let n = [-3.0 / len, -2.0 / len, 0.0];
        let mut facets = wall([2.0, 0.0], [1.0, 1.5], 2.0, 10.0, n).to_vec();
        facets.extend(wall([1.0, 1.5], [0.0, 3.0], 5.0, 10.0, n));
        let refs: Vec<&Facet> = facets.iter().collect();
        let slope = |p: Vec3| p[2] >= 5.0 || p[1] < 1.4;
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &slope, &[]).expect("a cut");
        assert_eq!((cut.from, cut.to), (2.0, 10.0));
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
    }

    #[test]
    fn an_open_run_ending_on_an_outline_is_closed_along_it() {
        // A slot into the outline's notch: the walls run from (4, 6) down to (4, 2), across to
        // (6, 2) and up to (6, 6), both ends on the outline's side y = 6 (inside the box), with
        // the material on their right: closed along that side, the slot is the square between.
        let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let mut facets = wall([4.0, 6.0], [4.0, 2.0], 0.0, 10.0, [1.0, 0.0, 0.0]).to_vec();
        facets.extend(wall([4.0, 2.0], [6.0, 2.0], 0.0, 10.0, [0.0, 1.0, 0.0]));
        facets.extend(wall([6.0, 2.0], [6.0, 6.0], 0.0, 10.0, [-1.0, 0.0, 0.0]));
        let refs: Vec<&Facet> = facets.iter().collect();
        assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none(), "its ends are off the box");
        let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[&outline]).expect("a cut");
        let mut corners = cut.outline.clone();
        corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(corners, vec![[4.0, 2.0], [4.0, 6.0], [6.0, 2.0], [6.0, 6.0]]);
        assert!(area2(&cut.outline) > 0.0);
    }

    #[test]
    fn walking_a_ring_passes_its_corners_between_two_points() {
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        assert_eq!(along_ring(&ring, [6.0, 6.0], [4.0, 6.0], TOL), Some(vec![]));
        assert_eq!(along_ring(&ring, [10.0, 3.0], [4.0, 6.0], TOL), Some(vec![[10.0, 6.0]]));
        assert_eq!(along_ring(&ring, [4.0, 6.0], [6.0, 6.0], TOL), Some(vec![[0.0, 6.0], [0.0, 0.0], [10.0, 0.0], [10.0, 6.0]]));
        assert_eq!(along_ring(&ring, [5.0, 3.0], [4.0, 6.0], TOL), None);
    }

    #[test]
    fn parts_meeting_at_a_corner_stay_apart() {
        let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
        let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
        let c = [[-3.0, -1.0], [-4.0, -4.0], [-1.0, -3.0]];
        assert_eq!(edge_parts(&[a, b], TOL).len(), 2);
        assert_eq!(edge_parts(&[a, b, c], TOL).len(), 2, "c shares a side with a");
    }

    #[test]
    fn the_empty_wedge_between_parts_meeting_at_a_corner_is_bridged() {
        let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
        let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
        let wedges = bridges(&[a, b], TOL, &|_| true);
        assert_eq!(wedges, vec![[[0.0, 0.0], [-1.0, -3.0], [1.0, -3.0]]]);
        assert!(area2(&wedges[0]) > 0.0);
        // Where the outlines hold material in it, it stays open.
        assert_eq!(bridges(&[a, b], TOL, &|_| false), Vec::<[P2; 3]>::new());
        // Parts sharing no corner have no wedge.
        let c = [[5.0, 5.0], [6.0, 5.0], [5.0, 6.0]];
        assert_eq!(bridges(&[a, c], TOL, &|_| true), Vec::<[P2; 3]>::new());
    }

    #[test]
    fn a_ring_grows_out_along_its_sides() {
        let grown = grown(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.1);
        let want = [[-0.1, -0.1], [1.1, -0.1], [1.1, 1.1], [-0.1, 1.1]];
        for (g, w) in grown.iter().zip(want) {
            assert!((g[0] - w[0]).abs() < 1e-12 && (g[1] - w[1]).abs() < 1e-12, "{grown:?}");
        }
    }

    fn z_cut(outline: Vec<P2>, islands: Vec<Vec<P2>>) -> Cut {
        Cut { axis: Axis::Z, outline, from: 2.0, to: 5.0, islands }
    }

    #[test]
    fn outlines_meeting_at_a_corner_or_round_an_island_do_not_overlap() {
        let a = z_cut(vec![[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]], vec![]);
        let b = z_cut(vec![[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]], vec![]);
        assert!(!outlines_overlap(&a, &b, TOL));
        let side = z_cut(vec![[-1.0, -3.0], [1.0, -3.0], [0.0, -5.0]], vec![]);
        assert!(!outlines_overlap(&a, &side, TOL) && !outlines_overlap(&b, &side, TOL), "sharing a side");
        let across = z_cut(vec![[-2.0, -2.0], [2.0, -2.0], [2.0, -1.0], [-2.0, -1.0]], vec![]);
        assert!(outlines_overlap(&a, &across, TOL) && outlines_overlap(&across, &b, TOL));
        // A ring round a hub, and a spline cut into the hub: apart.
        let ring =
            z_cut(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], vec![vec![[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]]]);
        let spline = z_cut(vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]], vec![]);
        assert!(!outlines_overlap(&ring, &spline, TOL) && !outlines_overlap(&spline, &ring, TOL));
        let inside = z_cut(vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]], vec![]);
        assert!(outlines_overlap(&ring, &inside, TOL));
    }
}
