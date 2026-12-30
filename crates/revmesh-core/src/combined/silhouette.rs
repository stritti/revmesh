//! The silhouette of a set of triangles in the plane: the outline of their union.
//!
//! The triangles' corners are first rounded to a grid a quarter tolerance wide. An edge two
//! triangles share from opposite sides is covered on both and dropped; the rest form closed
//! loops, followed exactly corner by corner, with the winding of the layers they bound. Those
//! loops go to a robust integer 2D Boolean (`i_overlay`, after Martínez–Rueda–Feito's sweep),
//! which returns the union's outlines (counter-clockwise) and openings (clockwise). Rings
//! thinner than a tolerance are noise between nearly coincident layers and left out (roadmap
//! 11.2, RM-036).

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

use std::collections::{HashMap, HashSet};

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::solver::{Precision, Solver};
use i_overlay::float::overlay::OverlayOptions;
use i_overlay::float::simplify::SimplifyShape;

pub(crate) use crate::geom2d::P2;
use crate::geom2d::{cross, distance as dist, dot, signed_area, sub};
use crate::reason::Reason;

/// A point by its coordinates' bits.
type Key = (u64, u64);

/// At most this many boundary edges go into the union (it runs in about a second at this size).
const MAX_EDGES: usize = 1 << 16;

/// At most this many candidate pairs are tested while splitting: the edge limit bounds the
/// work only where the edges spread out; edges crowding into a few cells (stacked levels, a fan
/// of edges round one corner) are bounded by this.
const MAX_PAIRS: usize = 1 << 25;

/// At most this many grid entries are visited while gathering candidate pairs: long edges that
/// share many cells meet the same candidates in each, before the pairs are deduplicated, so
/// the visits are bounded on their own. A visit is one hash insert, so this stays under a
/// second; the corpus's busiest silhouette takes about 8.5 million.
const MAX_VISITS: usize = 1 << 26;

/// At most this many distinct cut parameters while splitting (4 MiB): edges crossing each
/// other by the million (a fan of thin triangles round one centre) stay below the pair bound
/// but would otherwise fill the plugin's memory with their crossings. Every cut becomes one more
/// piece, and the pieces with their dedup table take about 150 bytes each, so this keeps them
/// near 90 MiB with the edge limit's own pieces. Stacked edges repeat the same cuts, so repeats
/// are dropped as the lists grow ([`push_cut`]); a part whose silhouette still needs more
/// refuses as `too_many_edges`.
const MAX_CUTS: usize = 1 << 19;

/// The grid corners are rounded to before the union, in tolerances: nearly coincident layers
/// (a curved wall seen edge-on, stacked within a micrometre) then share their corners, and the
/// Boolean's snapping converges fast instead of chasing sub-tolerance crossings.
const SNAP: f64 = 0.25;
// The Boolean widens its own snapping with every pass until no crossing is left. At its default
// pace stacked layers of 35,000 edges kept it busy for minutes; at `Precision::LOW` they take
// seconds, and the snapping stays far below this grid.

/// At most this many (cell, item) entries in a [`Grid`]: about 30 MiB even when every entry
/// has a cell of its own. The corpus's densest silhouette takes about 150,000.
const MAX_CELLS: usize = 1 << 19;

/// At most this many crossings between boundary edges go into the union: the Boolean's work
/// and memory grow with them (a fan of 500 thin triangles round one centre takes it 5 s; the
/// one real corpus silhouette past two million crossings took 166 MiB). Real silhouettes in the
/// corpus stay under a million: layers overlap along their rims, not all across each other.
const MAX_CROSSINGS: usize = 1 << 20;

/// At most this many edge pairs [`count_crossings`] tests, met cell by cell (a pair sharing
/// cells is met in each). The edge limit bounds the work only where the edges spread out; edges
/// crowding into a few cells (stacked levels, a fan round one corner) are bounded by this. One
/// test is a few multiplications, so the budget costs well under a second.
const MAX_CROSSING_TESTS: usize = 1 << 27;

/// The refusal for a silhouette with more boundary edges than [`MAX_EDGES`].
fn too_many_edges() -> Reason {
    Reason::new("reason.combined.too_many_edges").with("max", MAX_EDGES)
}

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
/// their neighbours dropped: counter-clockwise outlines, clockwise openings. The edges are split
/// and chained first ([`split_loops`]), which keeps the mesh's own corners and runs; where that
/// cannot close the outline (thin layers of nearly coincident facets, or more crossings than
/// it splits), the exact 2D union decides ([`union_loops`]). `Err` when neither can.
pub(super) fn loops(mut tris: Vec<[P2; 3]>, eps: f64) -> Result<Vec<Vec<P2>>, Reason> {
    let fallback = |e: &Reason| {
        matches!(e.id(), "reason.combined.silhouette_open" | "reason.combined.silhouette_self_touching" | "reason.combined.too_many_edges")
    };
    match split_loops(&mut tris, eps) {
        Err(e) if fallback(&e) => union_loops(tris, eps),
        r => r,
    }
}

/// [`loops`] by splitting the triangles' open edges where they cross and chaining the pieces
/// on the union's boundary. `Err` when there are too many edges to split or the pieces do not
/// close.
fn split_loops(tris: &mut Vec<[P2; 3]>, eps: f64) -> Result<Vec<Vec<P2>>, Reason> {
    // Counter-clockwise, the slivers dropped — in place: the union, if it follows, does the same.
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
    let edges = open_edges(tris);
    if edges.len() > MAX_EDGES {
        return Err(too_many_edges());
    }
    let pieces = split(&edges, eps)?;
    // The triangles in a uniform grid, so the inside test checks one cell instead of every
    // triangle. Cells about the mean triangle's size; each triangle is entered only in the cells
    // it covers, so a long thin one (a fan around a dense outline) costs its length, not its box.
    let area: f64 = tris.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0])) / 2.0).sum();
    let mut grid = Grid::new(tris.iter().flatten(), (area / tris.len().max(1) as f64).sqrt(), eps);
    grid.coarsen(|g| g.entries(tris.iter(), eps));
    for (i, t) in tris.iter().enumerate() {
        grid.insert(i, t, eps)?;
    }
    let inside = |p: P2| grid.at(p).iter().any(|&i| in_triangle(&tris[i as usize], p));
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
    Ok(rings.into_iter().map(|r| drop_collinear(&r, eps)).filter(|r| r.len() >= 3).collect())
}

/// The exact 2D union behind [`loops`]: The loops bounding the union of `triangles`, corners closer than `eps` to the line through
/// their neighbours dropped: counter-clockwise outlines, clockwise openings. `Err` when the
/// triangles have more boundary edges than the union takes.
fn union_loops(mut tris: Vec<[P2; 3]>, eps: f64) -> Result<Vec<Vec<P2>>, Reason> {
    // Rounded, then the slivers dropped and every triangle turned counter-clockwise — in place,
    // the caller's list is not needed again.
    // Rounded to a grid (the Boolean's snapping converges on grid points), each grid point
    // remembering the first mesh corner rounded to it: the outline gets the mesh's own
    // coordinates back, which the cuts and walls read too.
    let q = SNAP * eps;
    let cell = |p: P2| ((p[0] / q).round() as i64, (p[1] / q).round() as i64);
    let mut corner: HashMap<(i64, i64), P2> = HashMap::new();
    tris.retain_mut(|t| {
        *t = t.map(|p| {
            let c = cell(p);
            corner.entry(c).or_insert(p);
            [c.0 as f64 * q, c.1 as f64 * q]
        });
        if is_sliver(t, eps) {
            return false;
        }
        if cross(sub(t[1], t[0]), sub(t[2], t[0])) < 0.0 {
            *t = [t[0], t[2], t[1]];
        }
        true
    });
    let contours = boundary_loops(&tris)?;
    count_crossings(&contours, eps)?;
    let mut rings = Vec::new();
    // The Boolean rounds to its own integer grid: corners it kept go back to the mesh's.
    let exact = |p: P2| {
        let (x, y) = cell(p);
        let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
        near.filter_map(|c| corner.get(&c).copied())
            .filter(|&c| dist(c, p) <= q)
            .min_by(|a, b| dist(*a, p).total_cmp(&dist(*b, p)))
            .unwrap_or(p)
    };
    for shape in contours.simplify_shape_custom(FillRule::NonZero, OverlayOptions::default(), Solver::with_precision(Precision::LOW)) {
        for (k, ring) in shape.into_iter().enumerate() {
            let mut ring: Vec<P2> = ring.into_iter().map(exact).collect();
            ring.dedup();
            while ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            // The first contour of a shape is its outline, the rest its openings.
            if (k == 0) != (area2(&ring) > 0.0) {
                ring.reverse();
            }
            rings.push(ring);
        }
    }
    // A ring thinner than a tolerance on average (twice its area under its perimeter times eps)
    // is a crack or a sliver between nearly coincident layers, not an outline or an opening.
    let thick = |r: &Vec<P2>| {
        let perimeter: f64 = (0..r.len()).map(|i| dist(r[i], r[(i + 1) % r.len()])).sum();
        area2(r).abs() >= eps * perimeter
    };
    let rings: Vec<Vec<P2>> =
        rings.into_iter().filter(|r| thick(r)).map(|r| drop_collinear(&r, eps)).filter(|r| r.len() >= 3).map(sharpest_first).collect();
    // As the chained rings: a ring touching itself (pockets meeting at a corner, which the
    // Boolean joins into one contour) is not one outline.
    if rings.iter().any(|r| !simple(r, eps)) {
        return Err(Reason::new("reason.combined.silhouette_self_touching"));
    }
    Ok(rings)
}

/// `ring` turned to start at its sharpest corner: the Boolean starts its rings anywhere, also
/// inside a finely meshed arc, and readers that walk runs of corners from the start would see
/// that arc split in two.
fn sharpest_first(mut ring: Vec<P2>) -> Vec<P2> {
    let n = ring.len();
    let turn = |i: usize| {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let (u, v) = (sub(b, a), sub(c, b));
        cross(u, v).atan2(dot(u, v)).abs()
    };
    let k = (0..n).max_by(|&i, &j| turn(i).total_cmp(&turn(j))).unwrap_or(0);
    ring.rotate_left(k);
    ring
}

/// The closed loops the triangles' boundary edges form: every directed edge no triangle shares
/// from the opposite side, as often as it is left over (stacked layers keep their winding),
/// followed exactly from corner to corner — no tolerance, the corners are the same bits.
/// Corners are numbered once each, so the edge counts are keyed by two `u32`s (on a dense
/// mesh's silhouette that halves the peak memory). `Err` past [`MAX_EDGES`] edges.
fn boundary_loops(tris: &[[P2; 3]]) -> Result<Vec<Vec<P2>>, Reason> {
    let key = |p: P2| -> Key { (p[0].to_bits(), p[1].to_bits()) };
    let mut ids: HashMap<Key, u32> = HashMap::new();
    let mut corners: Vec<P2> = Vec::new();
    let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for t in tris {
        let v = t.map(|p| {
            *ids.entry(key(p)).or_insert_with(|| {
                corners.push(p);
                u32::try_from(corners.len() - 1).expect("fewer than 2^32 corners")
            })
        });
        for i in 0..3 {
            let (a, b) = (v[i], v[(i + 1) % 3]);
            if a == b {
                continue;
            }
            match count.get_mut(&(b, a)) {
                Some(n) if *n > 0 => *n -= 1,
                _ => *count.entry((a, b)).or_insert(0) += 1,
            }
        }
    }
    drop(ids);
    let mut edges: Vec<(u32, u32)> =
        count.into_iter().filter(|(_, n)| *n > 0).flat_map(|(e, n)| std::iter::repeat_n(e, n as usize)).collect();
    if edges.len() > MAX_EDGES {
        return Err(too_many_edges());
    }
    // Sorted, so the loops (and the union's input order) do not depend on hashing.
    edges.sort_unstable();
    let mut out: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(a, b) in edges.iter().rev() {
        out.entry(a).or_default().push(b);
    }
    let mut loops = Vec::new();
    for &(start, _) in &edges {
        while let Some(mut b) = out.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![corners[start as usize]];
            // Every corner has as many edges in as out, so the walk ends back at `start`.
            while b != start {
                ring.push(corners[b as usize]);
                let Some(next) = out.get_mut(&b).and_then(Vec::pop) else { break };
                b = next;
            }
            if ring.len() >= 3 {
                loops.push(ring);
            }
        }
    }
    Ok(loops)
}

/// Counts the proper crossings between the loops' edges (not at shared corners), through a
/// [`Grid`] of cells about the median edge's length. `Err` past [`MAX_CROSSINGS`] crossings or
/// [`MAX_CROSSING_TESTS`] pair tests, before the union spends its work on them.
fn count_crossings(loops: &[Vec<P2>], eps: f64) -> Result<usize, Reason> {
    let edges: Vec<(P2, P2)> = loops.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).collect();
    if edges.is_empty() {
        return Ok(0);
    }
    let mut lengths: Vec<f64> = edges.iter().map(|(a, b)| dist(*a, *b)).collect();
    let median = *lengths.select_nth_unstable_by(edges.len() / 2, f64::total_cmp).1;
    let mut grid = Grid::new(edges.iter().flat_map(|(a, b)| [a, b]), median, eps);
    grid.coarsen(|g| g.entries(edges.iter().map(|(a, b)| [*a, *b]), 0.0));
    for (i, (a, b)) in edges.iter().enumerate() {
        grid.insert(i, &[*a, *b], 0.0)?;
    }
    // Pairs are met cell by cell, a crossing counted only in the cell it lies in: no pair needs
    // remembering, though two long edges share many cells.
    let (mut pairs, mut crossings) = (0usize, 0usize);
    for (&cell, here) in &grid.items {
        pairs += here.len() * here.len().saturating_sub(1) / 2;
        if pairs > MAX_CROSSING_TESTS {
            return Err(too_many_edges());
        }
        for (k, &i) in here.iter().enumerate() {
            let (a, b) = edges[i as usize];
            let r = sub(b, a);
            for &j in &here[k + 1..] {
                let (c, d) = edges[j as usize];
                let s = sub(d, c);
                let den = cross(r, s);
                if den == 0.0 {
                    continue;
                }
                let t = cross(sub(c, a), s) / den;
                let u = cross(sub(c, a), r) / den;
                if t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0 && grid.of(lerp(a, b, t)) == cell {
                    crossings += 1;
                    if crossings > MAX_CROSSINGS {
                        return Err(too_many_edges());
                    }
                }
            }
        }
    }
    Ok(crossings)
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
    // Kept in place, then sized once: collecting a filter grows by doubling.
    order.retain(|e| count.get(e).is_some_and(|n| *n > 0));
    drop(count);
    let mut edges = Vec::with_capacity(order.len());
    edges.extend(order.into_iter().map(|(a, b)| (corners[a as usize], corners[b as usize])));
    edges
}

/// A uniform grid over convex items (segments and triangles), each entered in exactly the cells
/// its `margin`-neighbourhood overlaps, row by row: an item costs about its area plus its length
/// in cells, never its bounding box, so neither a long diagonal edge nor a thin fan triangle
/// spreads over the grid.
struct Grid {
    lo: P2,
    cell: f64,
    items: HashMap<(i64, i64), Vec<u32>>,
    /// How many (cell, item) entries the grid holds.
    entries: usize,
}

impl Grid {
    /// A grid from the lowest of `points`, cells `cell` wide (never below `eps`).
    fn new<'a>(points: impl Iterator<Item = &'a P2>, cell: f64, eps: f64) -> Self {
        let lo = points.fold([f64::INFINITY; 2], |lo, p| [lo[0].min(p[0]), lo[1].min(p[1])]);
        let lo = if lo[0].is_finite() { lo } else { [0.0; 2] };
        Self { lo, cell: if cell.is_finite() { cell.max(eps) } else { eps }, items: HashMap::new(), entries: 0 }
    }

    /// The cell `p` lies in.
    fn of(&self, p: P2) -> (i64, i64) {
        (((p[0] - self.lo[0]) / self.cell).floor() as i64, ((p[1] - self.lo[1]) / self.cell).floor() as i64)
    }

    /// Calls `f` with each cell the convex polygon `poly` (two or three corners) comes within
    /// `margin` of: per row, the polygon's span inside the row widened by `margin`.
    /// Stops early once `f` returns `false`.
    fn cells(&self, poly: &[P2], margin: f64, mut f: impl FnMut((i64, i64)) -> bool) {
        let (y0, y1) = poly.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let r0 = self.of([self.lo[0], y0 - margin]).1;
        let r1 = self.of([self.lo[0], y1 + margin]).1;
        for r in r0..=r1 {
            let lo = self.lo[1] + r as f64 * self.cell - margin;
            let hi = self.lo[1] + (r + 1) as f64 * self.cell + margin;
            let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
            let mut take = |x: f64| {
                x0 = x0.min(x);
                x1 = x1.max(x);
            };
            for (k, &p) in poly.iter().enumerate() {
                if (lo..=hi).contains(&p[1]) {
                    take(p[0]);
                }
                let q = poly[(k + 1) % poly.len()];
                for y in [lo, hi] {
                    if (p[1] - y) * (q[1] - y) < 0.0 {
                        take(lerp(p, q, (y - p[1]) / (q[1] - p[1]))[0]);
                    }
                }
            }
            if x0 > x1 {
                continue;
            }
            for c in self.of([x0 - margin, 0.0]).0..=self.of([x1 + margin, 0.0]).0 {
                if !f((c, r)) {
                    return;
                }
            }
        }
    }

    /// Doubles the cells until the items fit [`MAX_CELLS`] entries, `entries` counting them
    /// at the grid's current cell width: few long, spread-out edges beside many short ones would
    /// otherwise fill millions of cells. Counting allocates nothing; coarser cells only cost
    /// more candidate pairs, which [`MAX_PAIRS`] bounds.
    fn coarsen(&mut self, entries: impl Fn(&Self) -> usize) {
        for _ in 0..64 {
            if entries(self) <= MAX_CELLS {
                break;
            }
            self.cell *= 2.0;
        }
    }

    /// How many entries `items` would take, counted only up to just past [`MAX_CELLS`]: the
    /// count stops there, inside an item too, so a grid far too fine costs no more than the
    /// budget to reject.
    fn entries<Q: AsRef<[P2]>>(&self, items: impl Iterator<Item = Q>, margin: f64) -> usize {
        let mut n = 0;
        for poly in items {
            self.cells(poly.as_ref(), margin, |_| {
                n += 1;
                n <= MAX_CELLS
            });
            if n > MAX_CELLS {
                break;
            }
        }
        n
    }

    /// Enters item `i`, the convex polygon `poly`, in every cell it comes within `margin` of.
    /// `Err` once the grid holds more than [`MAX_CELLS`] entries, so a grid the estimate
    /// misjudged refuses instead of exhausting the plugin's memory.
    fn insert(&mut self, i: usize, poly: &[P2], margin: f64) -> Result<(), Reason> {
        let id = u32::try_from(i).map_err(|_| too_many_edges())?;
        let mut at = Vec::new();
        self.cells(poly, margin, |c| {
            at.push(c);
            true
        });
        self.entries += at.len();
        if self.entries > MAX_CELLS {
            return Err(too_many_edges());
        }
        for c in at {
            self.items.entry(c).or_default().push(id);
        }
        Ok(())
    }

    /// The items entered in cell `c`.
    fn get(&self, c: (i64, i64)) -> &[u32] {
        self.items.get(&c).map_or(&[], Vec::as_slice)
    }

    /// The items entered in the cell `p` lies in.
    fn at(&self, p: P2) -> &[u32] {
        self.get(self.of(p))
    }
}

/// Adds the cut parameter `t` to an edge's `cuts` and returns by how many entries the list grew
/// (negative when a compaction shrank it). Once a
/// list doubles, its exact repeats are dropped: stacked edges cut one another at the same
/// corners over and over, and keeping each repeat fills the memory before anything is sorted.
/// Exact repeats only, so the pieces cut from the list stay the same.
fn push_cut(cuts: &mut Vec<f64>, t: f64) -> isize {
    let before = cuts.len();
    cuts.push(t);
    if cuts.len() >= 64 && cuts.len().is_power_of_two() {
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
    }
    cuts.len().cast_signed() - before.cast_signed()
}

/// The edges cut where they cross or touch each other, pieces shorter than `eps` and repeats
/// dropped. The pairs are found through a [`Grid`] of cells about the median edge's length: two
/// edges can meet only in a cell they share, and a cell holds only the edges passing near it, so
/// the work stays near linear in the edge count even beside a few long edges.
fn split(edges: &[(P2, P2)], eps: f64) -> Result<Vec<(P2, P2)>, Reason> {
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; edges.len()];
    // Cells about the median edge's length (a dense curve's short edges set it, not a few long
    // sides); each edge is entered in the cells within eps of it (so two edges whose ends come
    // within eps still share a cell), not in its whole box: a long diagonal edge stays a strip of
    // cells, and the cells stay small where a dense curve's short edges crowd. Where the long
    // edges would still fill too many cells, the cells grow until they fit (MAX_CELLS).
    let mut lengths: Vec<f64> = edges.iter().map(|(a, b)| dist(*a, *b)).collect();
    let median = if lengths.is_empty() { eps } else { *lengths.select_nth_unstable_by(edges.len() / 2, f64::total_cmp).1 };
    let mut grid = Grid::new(edges.iter().flat_map(|(a, b)| [a, b]), median, eps);
    grid.coarsen(|g| g.entries(edges.iter().map(|(a, b)| [*a, *b]), eps));
    for (i, (a, b)) in edges.iter().enumerate() {
        grid.insert(i, &[*a, *b], eps)?;
    }
    // Deduplicate candidate pairs per edge before accumulating cuts: no global pair set (a dense
    // cell with thousands of short arc edges would retain millions of pairs and exhaust the
    // plugin's memory budget), and no duplicate cut parameters from a pair shared by several
    // cells. Each unordered pair is processed once, from its lower-indexed edge, so the cut
    // vectors grow with the real intersections only.
    let mut pairs = 0usize;
    // Cut parameters kept so far: crossing edges can hold millions before they are sorted.
    let mut found = 0isize;
    let mut visits = 0usize;
    for (i, &(a, b)) in edges.iter().enumerate() {
        let mut candidates: HashSet<usize> = HashSet::new();
        grid.cells(&[a, b], eps, |c| {
            let here = grid.get(c);
            visits += here.len();
            candidates.extend(here.iter().map(|&j| j as usize).filter(|&j| j > i));
            visits <= MAX_VISITS
        });
        if visits > MAX_VISITS {
            return Err(too_many_edges());
        }
        pairs += candidates.len();
        if pairs > MAX_PAIRS {
            return Err(too_many_edges());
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
                    found += push_cut(&mut cuts[k], (dot(sub(p, o), de) / dot(de, de)).clamp(0.0, 1.0));
                }
            }
            let den = cross(r, s);
            if den.abs() > 1e-12 * (dot(r, r) * dot(s, s)).sqrt() {
                let t = cross(sub(c, a), s) / den;
                let u = cross(sub(c, a), r) / den;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    found += push_cut(&mut cuts[i], t);
                    found += push_cut(&mut cuts[j], u);
                }
            }
        }
        if found > MAX_CUTS.cast_signed() {
            return Err(too_many_edges());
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
    Ok(pieces)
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
            if !simple(&ring, eps) {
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

/// Whether no two corners of `ring` lie within `eps` of each other, through a hash grid of
/// `eps` cells: two such corners lie in neighbouring cells, and a simple ring holds at most a
/// few corners per cell, so the check takes linear time however many corners a dense outline
/// has.
fn simple(ring: &[P2], eps: f64) -> bool {
    let cell = |p: P2| ((p[0] / eps).floor() as i64, (p[1] / eps).floor() as i64);
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(ring.len());
    for (i, &p) in ring.iter().enumerate() {
        let (x, y) = cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if cells.get(&(x + dx, y + dy)).is_some_and(|near| near.iter().any(|&j| dist(ring[j], p) <= eps)) {
                    return false;
                }
            }
        }
        cells.entry((x, y)).or_default().push(i);
    }
    true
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
/// it between them — and every corner dropped before stays within `eps` of the side that now
/// spans it, so a densely meshed curve is not straightened corner by corner into a chord far
/// off it (the outline then does not depend on how finely the curve was meshed).
pub(crate) fn drop_collinear(ring: &[P2], eps: f64) -> Vec<P2> {
    /// A side whose dropped corners span a hull of more corners than this keeps its next corner,
    /// so the check stays bounded. Distance to a side is convex, so the dropped corners are kept
    /// as their convex hull only: an exactly straight run of any length is two corners.
    const RUN: usize = 256;
    let n = ring.len();
    // For each corner (the hull of) the corners dropped between its predecessor and it, and the
    // corners before and after it that are left: dropping one then costs the same in a loop of any
    // length.
    let mut gone: Vec<Vec<P2>> = vec![Vec::new(); n];
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let (mut first, mut i, mut left) = (0, 0, n);
    while left > 3 {
        let (before, after) = (prev[i], next[i]);
        let (a, b, c) = (ring[before], ring[i], ring[after]);
        let near = |p: &P2| segment_distance(*p, a, c) <= eps;
        let drop = dot(sub(b, a), sub(c, b)) > 0.0
            && gone[i].len() + gone[after].len() < RUN
            && near(&b)
            && gone[i].iter().chain(&gone[after]).all(near);
        if drop {
            let mut run = std::mem::take(&mut gone[i]);
            run.push(b);
            run.append(&mut gone[after]);
            gone[after] = hull(run);
            (next[before], prev[after]) = (after, before);
            left -= 1;
            // The corner before may be needless now too.
            if i == first {
                first = after;
                i = after;
            } else {
                i = before;
            }
        } else if after == first {
            break;
        } else {
            i = after;
        }
    }
    std::iter::successors((n > 0).then_some(first), |&i| Some(next[i]).filter(|&i| i != first)).map(|i| ring[i]).collect()
}

/// The convex hull of `points` (Andrew's monotone chain), corners on its sides left out: the
/// farthest any of `points` lies from a segment is the farthest one of these lies.
fn hull(mut points: Vec<P2>) -> Vec<P2> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let mut out: Vec<P2> = Vec::with_capacity(points.len() + 1);
    for pass in [false, true] {
        let start = out.len();
        let order: Box<dyn Iterator<Item = &P2>> = if pass { Box::new(points.iter().rev()) } else { Box::new(points.iter()) };
        for &p in order {
            while out.len() >= start + 2 && cross(sub(out[out.len() - 1], out[out.len() - 2]), sub(p, out[out.len() - 2])) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Grid, MAX_EDGES, P2, area2, dot, drop_collinear, hull, loops, segment_distance, simple, split_loops, sub};
    use std::collections::HashSet;

    /// A half disc of radius `r` on a `w` × `h` rectangle (the disc's diameter on the rectangle's
    /// top side, centred), the disc as a fan of `n` long thin triangles round its centre.
    fn d_shape(r: f64, w: f64, h: f64, n: usize) -> Vec<[P2; 3]> {
        let arc = |k: usize| {
            let a = std::f64::consts::PI * k as f64 / n as f64;
            [r * a.cos(), r * a.sin()]
        };
        let mut tris: Vec<[P2; 3]> = (0..n).map(|k| [[0.0, 0.0], arc(k), arc(k + 1)]).collect();
        tris.push([[-w / 2.0, -h], [w / 2.0, -h], [w / 2.0, 0.0]]);
        tris.push([[-w / 2.0, -h], [w / 2.0, 0.0], [-w / 2.0, 0.0]]);
        tris
    }

    /// The most area a half circle of radius `r` loses to chords at most 1e-3 inside it.
    fn eps_area(r: f64) -> f64 {
        1e-3 * std::f64::consts::PI * r
    }

    #[test]
    fn a_dense_round_outline_beside_long_sides_is_one_ring() {
        // More arc edges than the old limit of 4096, next to 100 mm sides: the grid's cells
        // follow the short arc edges, so splitting stays near linear.
        let n = 6000;
        assert!(n > 4096 && n < MAX_EDGES);
        let (r, w, h) = (10.0, 100.0, 5.0);
        let rings = loops(d_shape(r, w, h, n), 1e-3).expect("one ring");
        assert_eq!(rings.len(), 1);
        let area = area2(&rings[0]) / 2.0;
        let exact = std::f64::consts::PI * r * r / 2.0 + w * h;
        // Corners within eps of a side are dropped: the arc's chords then lie up to eps inside
        // it, about two thirds of eps times its length in area.
        assert!((area - exact).abs() < eps_area(r), "{area} vs {exact}");
    }

    #[test]
    fn the_ring_does_not_depend_on_how_finely_the_arc_is_meshed() {
        // Metamorphic: the same part meshed coarse and fine gives the same outline up to the
        // chords' sagitta (RM-036).
        let coarse = loops(d_shape(10.0, 40.0, 5.0, 64), 1e-3).expect("coarse");
        let fine = loops(d_shape(10.0, 40.0, 5.0, 8192), 1e-3).expect("fine");
        assert_eq!((coarse.len(), fine.len()), (1, 1));
        let sagitta = 10.0 * (1.0 - (std::f64::consts::PI / 128.0).cos());
        let (a, b) = (area2(&coarse[0]) / 2.0, area2(&fine[0]) / 2.0);
        assert!(b > a && b - a < sagitta * std::f64::consts::PI * 10.0, "{a} vs {b}");
    }

    #[test]
    fn a_densely_cut_rectangle_keeps_four_corners() {
        // 600 collinear corners per side: far more than one side's check holds, but a straight
        // run's hull is its two ends, so every one of them is dropped.
        let n = 600;
        let mut ring: Vec<P2> = Vec::new();
        for (a, b) in [([0.0, 0.0], [60.0, 0.0]), ([60.0, 0.0], [60.0, 30.0]), ([60.0, 30.0], [0.0, 30.0]), ([0.0, 30.0], [0.0, 0.0])] {
            for k in 0..n {
                let t = f64::from(k) / f64::from(n);
                ring.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            }
        }
        let corners = drop_collinear(&ring, 1e-3);
        assert_eq!(corners.len(), 4, "{corners:?}");
    }

    #[test]
    fn nearly_coincident_layers_give_one_outline() {
        // The same square three times, each a fraction of a tolerance off the last (a wall seen
        // edge-on, stacked by the exporter): one outline, no slivers between the layers.
        let eps = 1e-3;
        let mut tris = Vec::new();
        for k in 0..3 {
            let d = f64::from(k) * 3e-4;
            let (a, b, c, e) = ([d, 0.0], [10.0 + d, 0.0], [10.0 + d, 10.0], [d, 10.0]);
            tris.push([a, b, c]);
            tris.push([a, c, e]);
        }
        let rings = loops(tris, eps).expect("rings");
        assert_eq!(rings.len(), 1, "{rings:?}");
        assert_eq!(rings[0].len(), 4, "{rings:?}");
        assert!((area2(&rings[0]) / 2.0 - 100.0).abs() < 0.01);
    }

    #[test]
    fn an_opening_is_clockwise_inside_its_outline() {
        // A 10 × 10 frame round a 4 × 4 opening, as eight triangles.
        let o = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let h = [[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]];
        let mut tris = Vec::new();
        for k in 0..4 {
            let n = (k + 1) % 4;
            tris.push([o[k], o[n], h[n]]);
            tris.push([o[k], h[n], h[k]]);
        }
        let mut rings = loops(tris, 1e-3).expect("rings");
        rings.sort_by(|a, b| area2(b).total_cmp(&area2(a)));
        assert_eq!(rings.len(), 2);
        assert!((area2(&rings[0]) / 2.0 - 100.0).abs() < 1e-6);
        assert!((area2(&rings[1]) / 2.0 + 16.0).abs() < 1e-6);
    }

    #[test]
    fn more_boundary_edges_than_the_union_takes_refuse() {
        let tris: Vec<[P2; 3]> = (0..22_000)
            .map(|k| {
                let x = f64::from(k);
                [[x, 0.0], [x + 0.5, 0.0], [x, 0.5]]
            })
            .collect();
        assert_eq!(loops(tris, 1e-3).expect_err("refused").id(), "reason.combined.too_many_edges");
    }

    #[test]
    fn a_fan_of_crossing_triangles_refuses_before_the_union_spends_its_work() {
        // 1000 thin triangles turned round one centre cross each other over a million times.
        let tris: Vec<[P2; 3]> = (0..1000)
            .map(|k| {
                let a = std::f64::consts::PI * f64::from(k) / 1000.0;
                let (c, s) = (a.cos(), a.sin());
                let p = |x: f64, y: f64| [c * x - s * y, s * x + c * y];
                [p(-20.0, -0.05), p(20.0, -0.05), p(0.0, 0.05)]
            })
            .collect();
        assert_eq!(loops(tris, 1e-3).expect_err("refused").id(), "reason.combined.too_many_edges");
    }

    #[test]
    fn a_dense_round_outline_is_checked_for_self_touching_in_linear_time() {
        // A disc as a fan of 60,000 triangles: 60,000 boundary corners, which a pairwise
        // check would compare 1.8 billion times.
        let n = 60_000u32;
        let at = |k: u32| {
            let a = 2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n);
            [10.0 * a.cos(), 10.0 * a.sin()]
        };
        let ring: Vec<P2> = (0..n).map(at).collect();
        let start = std::time::Instant::now();
        assert!(simple(&ring, 1e-4));
        assert!(start.elapsed().as_secs() < 5);
        let mut touching = ring.clone();
        touching.push([ring[10][0] + 5e-5, ring[10][1]]);
        assert!(!simple(&touching, 1e-4));
    }

    #[test]
    fn a_fan_of_crossing_edges_refuses_before_its_crossings_fill_memory() {
        // 2500 thin triangles turned round one centre: their 7500 edges cross each other
        // millions of times, below the pair bound.
        let mut tris: Vec<[P2; 3]> = (0..2500)
            .map(|k| {
                let a = std::f64::consts::PI * f64::from(k) / 2500.0;
                let (c, s) = (a.cos(), a.sin());
                let p = |x: f64, y: f64| [c * x - s * y, s * x + c * y];
                [p(-20.0, -0.05), p(20.0, -0.05), p(0.0, 0.05)]
            })
            .collect();
        assert!(split_loops(&mut tris, 1e-3).is_err());
    }

    #[test]
    fn a_grid_far_too_fine_is_rejected_after_counting_only_its_budget() {
        // 1000 thin 100 mm triangles across the rows beside 4000 tiny ones: at the median's
        // cell the long ones would take about 10^8 cells. The count stops just past MAX_CELLS
        // each time the grid doubles, so this ends in a few budget-sized passes.
        let eps = 1e-3;
        let mut tris: Vec<[P2; 3]> = Vec::new();
        for k in 0..1000 {
            let x = f64::from(k) * 0.05;
            tris.push([[x, 0.0], [x + 0.02, 0.0], [x + 0.01, 100.0]]);
        }
        for k in 0..4000 {
            let x = 300.0 + f64::from(k) * 0.01;
            tris.push([[x, 0.0], [x + 0.002, 0.0], [x + 0.002, 0.003]]);
        }
        let grid = Grid::new([[0.0, 0.0], [400.0, 100.0]].iter(), 0.002, eps);
        let n = grid.entries(tris.iter(), eps);
        assert_eq!(n, super::MAX_CELLS + 1);
        let _ = loops(tris, eps);
    }

    #[test]
    fn a_long_diagonal_edge_takes_a_strip_of_cells_not_its_box() {
        let (a, b): (P2, P2) = ([0.0, 0.0], [100.0, 73.0]);
        let grid = Grid::new([a, b].iter(), 1.0, 1e-3);
        let mut cells = HashSet::new();
        grid.cells(&[a, b], 1e-3, |c| {
            cells.insert(c);
            true
        });
        // Every point of the edge lies in one of its cells…
        for k in 0..=1000 {
            let t = f64::from(k) / 1000.0;
            assert!(cells.contains(&grid.of([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])));
        }
        // …and the cells are a strip along it (about its length plus a row each), not the
        // 7300 of its box.
        assert!(cells.len() < 400, "{}", cells.len());
    }

    #[test]
    fn a_thin_triangle_is_found_in_every_cell_it_covers() {
        let t: [P2; 3] = [[0.0, 0.0], [50.0, 20.0], [50.0, 20.5]];
        let mut grid = Grid::new(t.iter(), 0.5, 1e-3);
        grid.insert(0, &t, 1e-3).expect("within budget");
        for k in 1..100 {
            let s = f64::from(k) / 100.0;
            // A point inside, between the two long sides.
            let p = [50.0 * s, 20.25 * s];
            assert_eq!(grid.at(p), &[0], "{p:?}");
        }
        assert!(grid.items.len() < 400, "{}", grid.items.len());
    }

    #[test]
    fn long_edges_sharing_many_cells_refuse_before_their_visits_add_up() {
        // 2000 thin 40 mm strips side by side, plus 6000 tiny separate triangles that keep the
        // median edge short: the grid coarsens until the strips fit, and every long edge then
        // meets a hundred others in each of its cells — few pairs, but many visits.
        let mut tris: Vec<[P2; 3]> = Vec::new();
        for k in 0..2000u32 {
            let y = f64::from(k) * 0.0024;
            let (a, b, c, d) = ([0.0, y], [40.0, y], [40.0, y + 0.0012], [0.0, y + 0.0012]);
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
        for k in 0..6000u32 {
            let (x, y) = (f64::from(k % 100) * 0.5, 10.0 + f64::from(k / 100) * 0.5);
            tris.push([[x, y], [x + 0.01, y], [x, y + 0.01]]);
        }
        // Without the visit budget these strips are accepted (8000 rings), so the refusal is
        // that budget's; a wall-clock bound would not hold in unoptimised coverage builds.
        assert_eq!(split_loops(&mut tris, 1e-3).expect_err("refused").id(), "reason.combined.too_many_edges");
    }

    #[test]
    fn long_spread_edges_beside_tiny_ones_coarsen_the_grid_instead_of_filling_memory() {
        // Mostly 2 µm edges (they set the median) and 200 separate 100 mm sides: at the median's
        // cell those sides alone would take 10^7 cells.
        let eps = 1e-3;
        let mut tris: Vec<[P2; 3]> = Vec::new();
        for k in 0..200 {
            let y = f64::from(k) * 0.5;
            tris.push([[0.0, y], [100.0, y], [100.0, y + 0.01]]);
        }
        for k in 0..1000 {
            let x = 200.0 + f64::from(k) * 0.01;
            tris.push([[x, 0.0], [x + 0.002, 0.0], [x + 0.002, 0.003]]);
        }
        // Either way it returns (rings or a refusal), without a multi-million-cell grid.
        let _ = loops(tris, eps);
    }

    /// Dropping corners by removing them from the list one by one, the plain way to say what
    /// `drop_collinear` does; its time grows with the square of the loop.
    fn drop_one_by_one(ring: &[P2], eps: f64) -> Vec<P2> {
        let mut ring: Vec<(P2, Vec<P2>)> = ring.iter().map(|&p| (p, Vec::new())).collect();
        let mut i = 0;
        while ring.len() > 3 && i < ring.len() {
            let n = ring.len();
            let (a, b, c) = (ring[(i + n - 1) % n].0, ring[i].0, ring[(i + 1) % n].0);
            let gone: Vec<P2> = ring[i].1.iter().chain([&b]).chain(&ring[(i + 1) % n].1).copied().collect();
            if dot(sub(b, a), sub(c, b)) > 0.0 && gone.len() <= 256 && gone.iter().all(|p| segment_distance(*p, a, c) <= eps) {
                ring.remove(i);
                let next = i % ring.len();
                ring[next].1 = hull(gone);
                i = i.saturating_sub(1);
            } else {
                i += 1;
            }
        }
        ring.into_iter().map(|(p, _)| p).collect()
    }

    #[test]
    fn drops_the_same_corners_as_one_by_one() {
        let mut seed = 7_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 16) / 65536.0
        };
        assert_eq!(drop_collinear(&[], 0.1), Vec::<P2>::new());
        for n in 1..400_u32 {
            // Between a circle and a square, a little rough, starting anywhere on it.
            let (turn, square) = (noise(), noise());
            let ring: Vec<P2> = (0..n)
                .map(|k| {
                    let (y, x) = ((f64::from(k) / f64::from(n) + turn) * std::f64::consts::TAU).sin_cos();
                    let r = 10.0 / (1.0 - square + square * x.abs().max(y.abs())) + 0.02 * noise();
                    [r * x, r * y]
                })
                .collect();
            for eps in [1e-3, 0.02, 0.3] {
                assert_eq!(drop_collinear(&ring, eps), drop_one_by_one(&ring, eps), "{n} corners, {eps}");
            }
        }
    }

    #[test]
    fn a_straight_side_of_any_length_is_simplified_in_bounded_time() {
        let mut ring: Vec<P2> = (0..400_000).map(|k| [f64::from(k) / 1024.0, 0.0]).collect();
        ring.extend([[400.0, 0.0], [400.0, 10.0], [0.0, 10.0]]);
        let start = std::time::Instant::now();
        assert_eq!(drop_collinear(&ring, 1e-3), [[0.0, 0.0], [400.0, 0.0], [400.0, 10.0], [0.0, 10.0]]);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
