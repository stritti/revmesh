//! The silhouette of a set of triangles in the plane: the outline of their union.
//!
//! The union's boundary lies on the triangles' edges. An edge two triangles share from opposite
//! sides is covered on both and dropped; the rest are split where they cross or touch, and a piece
//! is kept where the union lies on one side of it only, turned so that the union is on its left.
//! The pieces are then chained into loops: counter-clockwise outlines, clockwise openings.

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

use std::collections::{HashMap, HashSet};

pub(crate) use crate::geom2d::P2;
use crate::geom2d::{cross, distance as dist, dot, signed_area, sub};
use crate::reason::Reason;

/// A point by its coordinates' bits, and a directed edge by its ends'.
type Key = (u64, u64);

/// At most this many edges are split against each other (the grid keeps the work near linear).
const MAX_EDGES: usize = 4096;

/// How many tolerances apart a boundary run may end from the next one's start and still chain
/// on, where nothing lies within one tolerance.
const GAP: f64 = 1.5;

/// Twice the signed area of a loop: positive counter-clockwise.
pub(crate) fn area2(ring: &[P2]) -> f64 {
    2.0 * signed_area(ring)
}

/// How far `p` lies from the segment `a`–`b`.
pub(crate) fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let d = sub(b, a);
    let len2 = dot(d, d);
    let t = if len2 > 0.0 { (dot(sub(p, a), d) / len2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

/// Whether `p` lies in the triangle (counter-clockwise), its edges included.
fn in_triangle(t: &[P2; 3], p: P2) -> bool {
    (0..3).all(|i| cross(sub(t[(i + 1) % 3], t[i]), sub(p, t[i])) >= 0.0)
}

/// The point `t` of the way from `a` to `b`.
fn lerp(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// Whether the triangle `t` is a sliver [`loops`] drops: twice its area no more than `eps²`.
pub(super) fn is_sliver(t: &[P2; 3], eps: f64) -> bool {
    cross(sub(t[1], t[0]), sub(t[2], t[0])).abs() <= eps * eps
}

/// The loops bounding the union of `triangles`, corners closer than `eps` to the line through
/// their neighbours dropped. `Err` when there are too many edges to split.
pub(super) fn loops(mut tris: Vec<[P2; 3]>, eps: f64) -> Result<Vec<Vec<P2>>, Reason> {
    // Counter-clockwise, the slivers dropped — in place, the caller's list is not needed again.
    tris.retain_mut(|t| {
        if is_sliver(t, eps) {
            return false;
        }
        // Clockwise (or not comparable) turns round, as before: only a positive area stays.
        if cross(sub(t[1], t[0]), sub(t[2], t[0])).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            *t = [t[0], t[2], t[1]];
        }
        true
    });
    let edges = open_edges(&tris);
    if edges.len() > MAX_EDGES {
        return Err(Reason::new("reason.combined.too_many_edges").with("max", MAX_EDGES));
    }
    let pieces = split(&edges, eps);
    // The triangles in a uniform grid, so the inside test checks one cell instead of every
    // triangle: a point lies in a triangle only when the triangle's box covers the point's cell.
    let boxes: Vec<[f64; 4]> = tris
        .iter()
        .map(|t| {
            let xs = t.map(|p| p[0]);
            let ys = t.map(|p| p[1]);
            [
                xs.iter().copied().fold(f64::INFINITY, f64::min),
                xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                ys.iter().copied().fold(f64::INFINITY, f64::min),
                ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            ]
        })
        .collect();
    let lo = [boxes.iter().map(|b| b[0]).fold(f64::INFINITY, f64::min), boxes.iter().map(|b| b[2]).fold(f64::INFINITY, f64::min)];
    let cell = boxes.iter().map(|b| (b[1] - b[0]).max(b[3] - b[2])).fold(0.0, f64::max).max(eps);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, b) in boxes.iter().enumerate() {
        for cx in ((b[0] - lo[0]) / cell).floor() as i64..=((b[1] - lo[0]) / cell).floor() as i64 {
            for cy in ((b[2] - lo[1]) / cell).floor() as i64..=((b[3] - lo[1]) / cell).floor() as i64 {
                grid.entry((cx, cy)).or_default().push(i);
            }
        }
    }
    let inside = |p: P2| {
        let cx = ((p[0] - lo[0]) / cell).floor() as i64;
        let cy = ((p[1] - lo[1]) / cell).floor() as i64;
        grid.get(&(cx, cy)).into_iter().flatten().any(|&i| in_triangle(&tris[i], p))
    };
    let mut kept = Vec::new();
    for (a, b) in pieces {
        let len = dist(a, b);
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let m = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let delta = (len / 4.0).min(eps);
        let left = inside([m[0] - d[1] * delta, m[1] + d[0] * delta]);
        let right = inside([m[0] + d[1] * delta, m[1] - d[0] * delta]);
        match (left, right) {
            (true, false) => kept.push((a, b)),
            (false, true) => kept.push((b, a)),
            _ => {}
        }
    }
    let rings = chain(&kept, eps)?;
    Ok(rings.into_iter().map(|r| drop_collinear(r, eps)).filter(|r| r.len() >= 3).collect())
}

/// The triangles' edges no other triangle shares from the opposite side, in the order they first
/// appear. Corners are the same when their coordinates' bits are; each distinct corner is numbered
/// once, so the edge counts are keyed by two `u32`s instead of four `u64`s — on a dense mesh's
/// silhouette (hundreds of thousands of triangles) that halves the peak memory.
fn open_edges(tris: &[[P2; 3]]) -> Vec<(P2, P2)> {
    let key = |p: P2| -> Key { (p[0].to_bits(), p[1].to_bits()) };
    let mut ids: HashMap<Key, u32> = HashMap::new();
    let mut corners: Vec<P2> = Vec::new();
    let mut id = |p: P2| -> u32 {
        *ids.entry(key(p)).or_insert_with(|| {
            corners.push(p);
            u32::try_from(corners.len() - 1).expect("fewer than 2^32 corners")
        })
    };
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    let mut order: Vec<(u32, u32)> = Vec::new();
    for t in tris {
        for i in 0..3 {
            let (ka, kb) = (id(t[i]), id(t[(i + 1) % 3]));
            if let Some(n) = count.get_mut(&(kb, ka)) {
                *n -= 1;
                continue;
            }
            let n = count.entry((ka, kb)).or_insert(0);
            if *n == 0 {
                order.push((ka, kb));
            }
            *n += 1;
        }
    }
    drop(ids);
    order.into_iter().filter(|e| count.get(e).is_some_and(|n| *n > 0)).map(|(a, b)| (corners[a as usize], corners[b as usize])).collect()
}

/// The edges cut where they cross or touch each other, pieces shorter than `eps` and repeats
/// dropped. The pairs are found through a uniform grid (cell size: the longest edge, so an
/// edge's box spans at most two cells per axis and two edges can meet only in a cell they
/// share) — on a dense silhouette that is linear in the edge count instead of quadratic.
fn split(edges: &[(P2, P2)], eps: f64) -> Vec<(P2, P2)> {
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; edges.len()];
    let lo = [
        edges.iter().map(|e| e.0[0].min(e.1[0])).fold(f64::INFINITY, f64::min),
        edges.iter().map(|e| e.0[1].min(e.1[1])).fold(f64::INFINITY, f64::min),
    ];
    let cell = edges.iter().map(|(a, b)| dist(*a, *b)).fold(0.0, f64::max).max(eps);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, &(a, b)) in edges.iter().enumerate() {
        // Expanded by eps, so two edges whose ends come within eps still share a cell.
        let bx = [a[0].min(b[0]) - eps, a[0].max(b[0]) + eps];
        let by = [a[1].min(b[1]) - eps, a[1].max(b[1]) + eps];
        for cx in ((bx[0] - lo[0]) / cell).floor() as i64..=((bx[1] - lo[0]) / cell).floor() as i64 {
            for cy in ((by[0] - lo[1]) / cell).floor() as i64..=((by[1] - lo[1]) / cell).floor() as i64 {
                grid.entry((cx, cy)).or_default().push(i);
            }
        }
    }
    // Deduplicate candidate pairs per edge before accumulating cuts: no global pair set (a dense
    // longest-edge cell with thousands of short arc edges would retain millions of pairs and
    // exhaust the plugin's memory budget), and no duplicate cut parameters from a pair shared by
    // several cells. Each unordered pair is processed once, from its lower-indexed edge, so the
    // cut vectors grow with the real intersections only.
    for (i, &(a, b)) in edges.iter().enumerate() {
        let bx = [a[0].min(b[0]) - eps, a[0].max(b[0]) + eps];
        let by = [a[1].min(b[1]) - eps, a[1].max(b[1]) + eps];
        let mut candidates: HashSet<usize> = HashSet::new();
        for cx in ((bx[0] - lo[0]) / cell).floor() as i64..=((bx[1] - lo[0]) / cell).floor() as i64 {
            for cy in ((by[0] - lo[1]) / cell).floor() as i64..=((by[1] - lo[1]) / cell).floor() as i64 {
                if let Some(v) = grid.get(&(cx, cy)) {
                    for &j in v {
                        if j > i {
                            candidates.insert(j);
                        }
                    }
                }
            }
        }
        let mut candidates: Vec<usize> = candidates.into_iter().collect();
        candidates.sort_unstable();
        for j in candidates {
            let (c, d) = edges[j];
            let (r, s) = (sub(b, a), sub(d, c));
            // Each end of one on the other.
            for (k, p, (o, e)) in [(i, c, (a, b)), (i, d, (a, b)), (j, a, (c, d)), (j, b, (c, d))] {
                if segment_distance(p, o, e) <= eps {
                    let de = sub(e, o);
                    cuts[k].push((dot(sub(p, o), de) / dot(de, de)).clamp(0.0, 1.0));
                }
            }
            let den = cross(r, s);
            if den.abs() > 1e-12 * (dot(r, r) * dot(s, s)).sqrt() {
                let t = cross(sub(c, a), s) / den;
                let u = cross(sub(c, a), r) / den;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    cuts[i].push(t);
                    cuts[j].push(u);
                }
            }
        }
    }
    let mut seen = HashSet::new();
    let mut pieces = Vec::new();
    for ((a, b), mut ts) in edges.iter().zip(cuts) {
        ts.sort_by(f64::total_cmp);
        let at = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        let mut last = at(ts[0]);
        for &t in &ts[1..] {
            let p = at(t);
            if dist(last, p) > eps {
                let q = |p: P2| ((p[0] / eps).round() as i64, (p[1] / eps).round() as i64);
                let k = if q(last) <= q(p) { (q(last), q(p)) } else { (q(p), q(last)) };
                if seen.insert(k) {
                    pieces.push((last, p));
                }
                last = p;
            }
        }
    }
    pieces
}

/// The directed pieces joined end to start into closed loops. The extension search runs through
/// a hash of each piece's quantised start cell (3x3 neighbourhood of a point covers every start
/// within `eps`), so chaining is linear in the piece count instead of quadratic.
pub(crate) fn chain(pieces: &[(P2, P2)], eps: f64) -> Result<Vec<Vec<P2>>, Reason> {
    // Floor cells of size eps: a start within eps of `end` is always in the 3x3 neighbourhood,
    // whatever side of a cell boundary the two points fall on (rounding away from zero would
    // miss exactly the eps-apart case).
    let q = |p: P2| ((p[0] / eps).floor() as i64, (p[1] / eps).floor() as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, &(a, _)) in pieces.iter().enumerate() {
        at.entry(q(a)).or_default().push(i);
    }
    let mut used = vec![false; pieces.len()];
    // An unused piece whose start lies within `reach` of `end`, the nearest, if any.
    let within = |end: P2, used: &[bool], reach: f64| -> Option<usize> {
        let (cx, cy) = q(end);
        #[allow(clippy::cast_possible_truncation)] // a few cells
        let n = (reach / eps).ceil() as i64;
        let mut best: Option<(f64, usize)> = None;
        for dx in -n..=n {
            for dy in -n..=n {
                if let Some(v) = at.get(&(cx + dx, cy + dy)) {
                    for &i in v {
                        let d = dist(pieces[i].0, end);
                        if !used[i] && d <= reach && best.is_none_or(|(b, j)| d.total_cmp(&b).then(i.cmp(&j)).is_lt()) {
                            best = Some((d, i));
                        }
                    }
                }
            }
        }
        best.map(|(_, i)| i)
    };
    // Within `eps`; where nothing is, within half an `eps` more: an exporter's edge facet a hair off the
    // axis doubles a boundary run a tolerance away from itself, and the run that follows it
    // starts just past `eps` from its end.
    let near = |end: P2, used: &[bool]| within(end, used, eps).or_else(|| within(end, used, GAP * eps));
    let mut rings: Vec<Vec<P2>> = Vec::new();
    let mut stuck: Vec<Vec<P2>> = Vec::new();
    // From the back, as the popping loop ran before: which contour chains first decides whether
    // two contours touching at one vertex merge into one (rejected) ring or stay separate.
    for i0 in (0..pieces.len()).rev() {
        if used[i0] {
            continue;
        }
        used[i0] = true;
        let (start, mut end) = pieces[i0];
        let mut ring = vec![start];
        let mut closed = false;
        loop {
            // Close only when nothing left can extend: a short boundary piece whose
            // neighbours match each other within eps must still be chained in, or the
            // ring closes over it and the piece is left orphaned.
            // Only a start within `eps` keeps a closed ring open: the wider reach extends runs
            // that cannot close, never one that can (an opening's corner just past `eps`
            // away would otherwise be chained into it, Codex review of #274).
            if dist(end, start) <= eps && within(end, &used, eps).is_none() {
                closed = true;
                break;
            }
            // Back at the first piece's end, having come round a twin of the first piece (a
            // boundary run doubled a tolerance apart): the twin closes the ring, the first
            // piece's start is left out.
            if ring.len() > 2
                && dist(end, ring[1]) <= eps
                && segment_distance(start, ring[ring.len() - 1], end) <= eps
                && within(end, &used, eps).is_none()
            {
                ring.remove(0);
                closed = true;
                break;
            }
            let Some(k) = near(end, &used) else {
                // Cannot extend and cannot close: collect it and decide at the end, when
                // all real rings are known — a leftover that duplicates a chained span
                // is redundant, not an open silhouette.
                ring.push(end);
                break;
            };
            used[k] = true;
            let (a, b) = pieces[k];
            ring.push(a);
            end = b;
        }
        if closed {
            // Two separate contours touching at one vertex must not be chained into a single
            // self-touching ring: reject it, the outlines stay separate.
            let simple = (0..ring.len()).all(|i| (i + 1..ring.len()).all(|j| dist(ring[i], ring[j]) > eps));
            if !simple {
                return Err(Reason::new("reason.combined.silhouette_self_touching"));
            }
            rings.push(ring);
        } else {
            stuck.push(ring);
        }
    }
    leftovers_open(stuck, &rings, pieces, eps)?;
    Ok(rings)
}

/// At most this many samples per leftover segment: however long a segment is, it is checked
/// along its whole length, just more coarsely — bounding the work well under the host's fuel
/// and deadline limits.
const MAX_COVER_SAMPLES: f64 = 4096.0;

/// Whether every point along `ring`'s segments lies within `tol` of the already chained `rings` —
/// a leftover piece that duplicates a chained span (two nearly identical boundary edges whose
/// quantised dedup cells differ) is redundant, not an open silhouette. Checking only the
/// endpoints would accept a diagonal whose ends sit on the boundary but whose middle lies far
/// from it, so each segment is sampled, at most [`MAX_COVER_SAMPLES`] times. Only the chain's
/// real consecutive segments are checked: a stuck chain is open, and wrapping its last vertex
/// back to the first would test an invented closing chord that was never in the input.
fn covered(ring: &[P2], rings: &[Vec<P2>], tol: f64) -> bool {
    let near_boundary = |p: P2| rings.iter().any(|r| (0..r.len()).any(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) <= tol));
    ring.windows(2).all(|w| {
        let (a, b) = (w[0], w[1]);
        let len = dist(a, b);
        // Sample at half the coverage band. If that needs more than MAX_COVER_SAMPLES samples,
        // coarser sampling could step over a real notch and call an uncovered leftover redundant,
        // so refuse coverage instead of certifying what the budget cannot establish.
        let step = tol / 2.0;
        if len / step > MAX_COVER_SAMPLES {
            return false;
        }
        let mut t = 0.0;
        loop {
            if !near_boundary(lerp(a, b, t)) {
                return false;
            }
            if t >= 1.0 {
                return true;
            }
            t = (t + step / len.max(step)).min(1.0);
        }
    })
}

/// Whether the stuck leftover fragments are really open: merged into chains first (a long open
/// boundary made of short segments must be measured as one chain, not discarded segment by
/// segment, order-independently), then each must be export noise or covered by a chained ring.
/// The silhouette's own scale sets the noise band: a leftover is noise when it is short against
/// the eps grid (100·eps) or against the part (0.2% of its extent) — an f32 export staggers
/// corners by far more than eps on a big part, and the boundary then has hairline gaps no ring
/// closes over. A longer leftover must still be covered by a chained ring within that band; one
/// that is not really is open. The volume gate downstream still refuses a wrongly closed
/// silhouette.
fn leftovers_open(stuck: Vec<Vec<P2>>, rings: &[Vec<P2>], pieces: &[(P2, P2)], eps: f64) -> Result<(), Reason> {
    let mut merged: Vec<Vec<P2>> = Vec::new();
    'outer: for r in stuck {
        for m in &mut merged {
            if dist(*m.last().expect("non-empty"), r[0]) <= eps {
                m.extend_from_slice(&r[1..]);
                continue 'outer;
            }
            if dist(m[0], *r.last().expect("non-empty")) <= eps {
                // r already runs into m's start: prepend it in its original order, dropping
                // the shared endpoint so no backtracking segment is measured.
                let keep = r.len() - 1;
                m.splice(..0, r[..keep].to_vec());
                continue 'outer;
            }
        }
        merged.push(r);
    }
    // The silhouette's own extent comes from all endpoints' bounding box, not from the longest
    // single piece: splitting an edge into many collinear pieces must not shrink the noise band
    // and change the verdict for the same exported boundary.
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for &(a, b) in pieces {
        for p in [a, b] {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let sliver = (100.0 * eps).max(0.002 * extent);
    let cover = (2.0 * eps).max(0.002 * extent);
    for r in &merged {
        let len: f64 = r.windows(2).map(|w| dist(w[0], w[1])).sum();
        if len > sliver && !covered(r, rings, cover) {
            return Err(Reason::new("reason.combined.silhouette_open"));
        }
    }
    Ok(())
}

/// The loop without the corners that lie within `eps` of the line through their neighbours, on
/// it between them.
pub(crate) fn drop_collinear(mut ring: Vec<P2>, eps: f64) -> Vec<P2> {
    let mut i = 0;
    while ring.len() > 3 && i < ring.len() {
        let n = ring.len();
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        if segment_distance(b, a, c) <= eps && dot(sub(b, a), sub(c, b)) > 0.0 {
            ring.remove(i);
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
    ring
}
