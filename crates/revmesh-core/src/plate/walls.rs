//! The plate's walls (outline sides, rounded corners, hole bores), indexed on a grid for the
//! corner checks.

use super::geometry::{distance, ellipse_distance, sagitta, segment_distance, segments};
use super::{P2, WALL_CELL_MIN_TOL, WALL_CELLS_ACROSS, WALL_SAMPLE_HALVES, poly_distance, polyline_min_radius, spline_polyline_tol};
use crate::recognize::{ArcSide, CutoutSpec, EllipseSpec, SplineSide};
use std::collections::HashMap;
use std::f64::consts::PI;
/// Whether `p` lies on the round wall standing on `wall`, a loop meshed round the circle about
/// `centre` of radius `radius`: on the circle, or on one of the loop's chords.
pub(super) fn on_wall(p: P2, centre: P2, radius: f64, wall: &[P2], tol: f64) -> bool {
    let r = distance(p, centre);
    (r - radius).abs() <= tol
        || (r < radius && r >= radius - sagitta(wall, radius) - tol && segments(wall).any(|(a, b)| segment_distance(p, a, b) <= tol))
}

/// One piece of a plate's walls, seen from above.
pub(super) enum Wall {
    /// A straight wall, or a facet of the top face's boundary as meshed.
    Segment(P2, P2),
    /// A rounded corner: on the circle about `centre` of radius `r`, no farther from the sharp
    /// `corner` than its tangent points (`t`); the rest of the circle lies farther away.
    Arc { centre: P2, r: f64, corner: P2, t: f64 },
    /// An arc side of the outline: on the circle about `centre` of radius `r`, within the span
    /// from `a` to `b` counter-clockwise (a concave side's span runs the other way round, so its
    /// endpoints are stored swapped).
    ArcSide { centre: P2, r: f64, a: P2, b: P2 },
    /// A spline side of the outline or a cut-out: on the curve, drawn as the dense polyline
    /// `poly`; `rho` is its smallest radius of curvature, which bounds a chord's sagitta like a
    /// circle's radius does.
    Spline { poly: Vec<P2>, rho: f64 },
    /// A hole's bore, as fitted (not as its rounded parameters).
    Circle(P2, f64),
    /// A full ellipse: the outline itself, or a cut-out loop that is one ellipse all the way
    /// round.
    Ellipse(EllipseSpec),
}

/// Per corner of a counter-clockwise loop: how far the corner's rounding of radius `radii[i]`
/// (0 when the corner is sharp) reaches along the sides from the corner — to the arc's tangent
/// points — and the rounding arc's centre (inside the turn, `r` from both sides).
fn corner_rounds(corners: &[P2], radii: &[f64]) -> Vec<(f64, P2)> {
    let n = corners.len();
    let unit = |p: P2, q: P2| {
        let len = distance(p, q);
        [(q[0] - p[0]) / len, (q[1] - p[1]) / len]
    };
    (0..n)
        .map(|i| {
            let r = radii.get(i).copied().unwrap_or(0.0);
            let (a, c, b) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let (d1, d2) = (unit(a, c), unit(c, b));
            let turn = (d1[0] * d2[1] - d1[1] * d2[0]).atan2(d1[0] * d2[0] + d1[1] * d2[1]);
            let t = r * (turn.abs() / 2.0).tan();
            let start = [c[0] - d1[0] * t, c[1] - d1[1] * t];
            let inward = r * turn.signum();
            (t, [start[0] - d1[1] * inward, start[1] + d1[0] * inward])
        })
        .collect()
}

/// Whether `p` lies within the counter-clockwise span from `a` to `b` about `centre`, with
/// `slack` radians of allowance at the ends.
fn in_arc_span(p: P2, centre: P2, a: P2, b: P2, slack: f64) -> bool {
    let angle = |q: P2| (q[1] - centre[1]).atan2(q[0] - centre[0]);
    let (aa, bb, ap) = (angle(a), angle(b), angle(p));
    let theta = (bb - aa).rem_euclid(2.0 * PI);
    let d = (ap - aa).rem_euclid(2.0 * PI);
    d <= theta + slack || d >= 2.0 * PI - slack
}

/// The walls of a recognised plate, indexed on a grid so that checking a corner against them
/// costs the same however many corners and holes the plate has.
pub(super) struct Walls {
    pub(super) pieces: Vec<Wall>,
    /// Each piece's name for the import report's per-face deviation ("side 3", "hole 1", ...).
    pub(super) labels: Vec<String>,
    pub(super) cells: HashMap<(i64, i64), Vec<usize>>,
    pub(super) cell: f64,
    pub(super) tol: f64,
}

impl Walls {
    /// The walls of the outline `corners` (rounded per corner with `radii`, parallel to
    /// `corners`; empty or all zero for sharp corners), of the holes' `circles` (each
    /// carrying its hole's index in the design's sorted holes, where the design numbers them
    /// `hole_<n>`) and, as meshed, of the top face's boundary `loops` (a facet's chord of an arc
    /// is no wall of the true part, but its corners and its subdivisions lie on it).
    /// `arcs` are further bounded round walls: the slot each end belongs to (its index in the
    /// design's sorted `slots`, where the design numbers them `slot_<n>`), the end's centre,
    /// radius, the corner it rounds and how far from that corner it reaches.
    /// `arc_sides` are the outline's curved sides, as fitted; their endpoint chords are not
    /// indexed as straight walls. `ellipse` is the outline when it is one full ellipse (then
    /// `corners` is empty), indexed as the ellipse itself. `cutouts` are the ideal cut-outs
    /// (their corners and arc sides, or their ellipse) and `slot_sides` the slots' straight sides
    /// (the slot's index, one side's start and end), so their walls are indexed too.
    /// `cuts` are blind cuts' outlines (a combined part's, each counter-clockwise), each with its
    /// cut's number in the design (`cut_<n>`), so their walls are indexed under that number too.
    /// `cutout_base` is how many cut-outs the design numbers before `cutouts` (a combined or
    /// stacked part numbers `cutout_<n>_*` across all its extrusions or bands), so the
    /// `cut-out <n>` labels match the editable parameters.
    #[allow(clippy::too_many_arguments)] // the wall kinds of one part, each labelled
    #[allow(clippy::too_many_lines)] // one piece pushed per wall kind, each with its label
    pub(super) fn new(
        corners: &[P2],
        radii: &[f64],
        circles: &[(usize, P2, f64)],
        arcs: &[(usize, P2, f64, P2, f64)],
        arc_sides: &[Option<ArcSide>],
        spline_sides: &[Option<SplineSide>],
        ellipse: Option<EllipseSpec>,
        loops: &[Vec<P2>],
        cutouts: &[CutoutSpec],
        slot_sides: &[(usize, P2, P2)],
        cuts: &[(usize, Vec<P2>)],
        cutout_base: usize,
        size: f64,
        tol: f64,
    ) -> Self {
        let n = corners.len();
        let unit = |p: P2, q: P2| {
            let len = distance(p, q);
            [(q[0] - p[0]) / len, (q[1] - p[1]) / len]
        };
        // Per corner: how far its arc's tangent points lie from it along the sides (0 when
        // sharp), and the arc's centre (inside the turn, `r` from both sides).
        let rounds = corner_rounds(corners, radii);
        let mut walls = Vec::new();
        let mut labels = Vec::new();
        for i in 0..n {
            let (c, b) = (corners[i], corners[(i + 1) % n]);
            // A curved side's endpoint chord is no straight wall: it cuts across the part's
            // interior, and a wall tapering to it must fail the checks. The side's meshed
            // facets still enter through `loops`.
            if arc_sides.get(i).is_none_or(Option::is_none) && spline_sides.get(i).is_none_or(Option::is_none) {
                let d = unit(c, b);
                // The side's straight part, between the tangent points of its two corners' arcs.
                let (t0, t1) = (rounds[i].0, rounds[(i + 1) % n].0);
                walls.push(Wall::Segment([c[0] + d[0] * t0, c[1] + d[1] * t0], [b[0] - d[0] * t1, b[1] - d[1] * t1]));
                labels.push(format!("side {}", i + 1));
            }
            let ri = radii.get(i).copied().unwrap_or(0.0);
            if ri > 0.0 {
                walls.push(Wall::Arc { centre: rounds[i].1, r: ri, corner: c, t: rounds[i].0 });
                labels.push(format!("corner {} round", i + 1));
            }
        }
        // Each circle is labelled with its hole's number in the design (`hole_<n>`), carried
        // from the sorted hole specifications.
        for &(own, c, r) in circles {
            walls.push(Wall::Circle(c, r));
            labels.push(format!("hole {}", own + 1));
        }
        // Each arc is labelled with the slot that owns it (the design's `slot_<n>`), its two
        // ends counted within that slot.
        let mut ends: HashMap<usize, usize> = HashMap::new();
        for &(slot, centre, r, corner, t) in arcs {
            walls.push(Wall::Arc { centre, r, corner, t });
            let end = ends.entry(slot).or_insert(0);
            *end += 1;
            labels.push(format!("slot {} end {}", slot + 1, *end));
        }
        // Each arc side of the outline is a wall itself, labelled `arc side <i>`. A concave side
        // sweeps clockwise from corner i to corner i+1; the span is read counter-clockwise, so
        // its endpoints go in swapped.
        for (i, side) in arc_sides.iter().enumerate() {
            if let Some(arc) = side {
                let (a, b) = if arc.cw { (corners[(i + 1) % n], corners[i]) } else { (corners[i], corners[(i + 1) % n]) };
                walls.push(Wall::ArcSide { centre: arc.centre, r: arc.r, a, b });
                labels.push(format!("arc side {}", i + 1));
            }
        }
        // Each spline side of the outline is a wall itself, its curve drawn as a polyline,
        // labelled `spline side <i>`.
        for (i, side) in spline_sides.iter().enumerate() {
            if let Some(spline) = side {
                // Dense enough to lie within the tolerance of the exact curve, so the wall
                // checks measure against the curve itself.
                let poly = spline_polyline_tol(&spline.pts, tol);
                let rho = polyline_min_radius(&poly);
                walls.push(Wall::Spline { poly, rho });
                labels.push(format!("spline side {}", i + 1));
            }
        }
        // The outline itself when it is one full ellipse (its `corners` are empty then).
        if let Some(e) = ellipse {
            walls.push(Wall::Ellipse(e));
            labels.push("ellipse outline".to_owned());
        }
        for (m, ring) in loops.iter().enumerate() {
            let what = if m == 0 { "outline as meshed" } else { "cut-out" };
            for i in 0..ring.len() {
                walls.push(Wall::Segment(ring[i], ring[(i + 1) % ring.len()]));
                labels.push(if m == 0 { format!("outline as meshed, facet {}", i + 1) } else { format!("{what} {}, side {}", m, i + 1) });
            }
        }
        // The ideal cut-out walls, labelled by the cut-out's number and side. An arc side's
        // endpoint chord is no straight wall (it cuts across the opening), so an arc side is
        // indexed as the arc it is; its meshed facets enter through `loops`. A straight side is
        // trimmed to between its corners' rounds' tangent points, and each rounded corner is a
        // wall arc, as for the outline.
        for (m, cutout) in cutouts.iter().enumerate() {
            let num = m + 1 + cutout_base;
            // A cut-out that is one full ellipse: the ellipse itself is its wall.
            if let Some(e) = cutout.ellipse {
                walls.push(Wall::Ellipse(e));
                labels.push(format!("cut-out {num}"));
                continue;
            }
            let ring = &cutout.corners;
            let m_len = ring.len();
            let arc_sides = cutout.arc_sides();
            let spline_sides = cutout.spline_sides();
            let rounds = corner_rounds(ring, &cutout.fillet_rs);
            for i in 0..m_len {
                if let Some(arc) = arc_sides.get(i).copied().flatten() {
                    let (a, b) = if arc.cw { (ring[(i + 1) % m_len], ring[i]) } else { (ring[i], ring[(i + 1) % m_len]) };
                    walls.push(Wall::ArcSide { centre: arc.centre, r: arc.r, a, b });
                    labels.push(format!("cut-out {num}, arc side {}", i + 1));
                } else if let Some(spline) = spline_sides.get(i).and_then(Clone::clone) {
                    let poly = spline_polyline_tol(&spline.pts, tol);
                    let rho = polyline_min_radius(&poly);
                    walls.push(Wall::Spline { poly, rho });
                    labels.push(format!("cut-out {num}, spline side {}", i + 1));
                } else {
                    let d = unit(ring[i], ring[(i + 1) % m_len]);
                    let (t0, t1) = (rounds[i].0, rounds[(i + 1) % m_len].0);
                    let (c, b) = (ring[i], ring[(i + 1) % m_len]);
                    walls.push(Wall::Segment([c[0] + d[0] * t0, c[1] + d[1] * t0], [b[0] - d[0] * t1, b[1] - d[1] * t1]));
                    labels.push(format!("cut-out {num}, side {}", i + 1));
                }
                if cutout.fillet_rs.get(i).copied().unwrap_or(0.0) > 0.0 {
                    walls.push(Wall::Arc { centre: rounds[i].1, r: cutout.fillet_rs[i], corner: ring[i], t: rounds[i].0 });
                    labels.push(format!("cut-out {num}, corner {} round", i + 1));
                }
            }
        }
        // Each blind cut's outline sides, labelled with the cut's number in the design
        // (`cut_<n>`), carried by the caller so the numbering stays design-wide across axes.
        for &(m, ref ring) in cuts {
            for i in 0..ring.len() {
                walls.push(Wall::Segment(ring[i], ring[(i + 1) % ring.len()]));
                labels.push(format!("cut {} side {}", m + 1, i + 1));
            }
        }
        // Each slot's two straight sides, labelled with the slot's number in the design
        // (`slot_<n>`), the sides counted within it.
        let mut sides: HashMap<usize, usize> = HashMap::new();
        for &(slot, a, b) in slot_sides {
            walls.push(Wall::Segment(a, b));
            let s = sides.entry(slot).or_insert(0);
            *s += 1;
            labels.push(format!("slot {} side {}", slot + 1, *s));
        }
        // About 256 cells across the plate, never finer than a few tolerances.
        let cell = (size / WALL_CELLS_ACROSS).max(WALL_CELL_MIN_TOL * tol);
        // Each wall goes into the cells along it, not into every cell of its bounding box (a long
        // diagonal side or a large circle would fill thousands): points on it half a cell apart,
        // each with the cells around it, cover every cell within a tolerance of it.
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (k, wall) in walls.iter().enumerate() {
            #[allow(clippy::cast_sign_loss)] // counts of half cells along a wall, never negative
            let samples: Vec<P2> = match *wall {
                Wall::Segment(a, b) => {
                    let steps = (distance(a, b) / (WALL_SAMPLE_HALVES * cell)).ceil().max(1.0) as usize;
                    (0..=steps).map(|s| s as f64 / steps as f64).map(|t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]).collect()
                }
                Wall::Arc { centre, r, .. } | Wall::Circle(centre, r) => {
                    let steps = ((2.0 * PI * r) / (WALL_SAMPLE_HALVES * cell)).ceil().max(8.0) as usize;
                    (0..steps)
                        .map(|s| 2.0 * PI * s as f64 / steps as f64)
                        .map(|a| [centre[0] + r * a.cos(), centre[1] + r * a.sin()])
                        .collect()
                }
                Wall::ArcSide { centre, r, a, b } => {
                    let aa = (a[1] - centre[1]).atan2(a[0] - centre[0]);
                    let theta = ((b[1] - centre[1]).atan2(b[0] - centre[0]) - aa).rem_euclid(2.0 * PI);
                    let steps = ((theta * r) / (WALL_SAMPLE_HALVES * cell)).ceil().max(8.0) as usize;
                    (0..=steps)
                        .map(|s| aa + theta * s as f64 / steps as f64)
                        .map(|ang| [centre[0] + r * ang.cos(), centre[1] + r * ang.sin()])
                        .collect()
                }
                Wall::Ellipse(e) => {
                    let (s, c) = e.angle.sin_cos();
                    let (u, v) = ([c, s], [-s, c]);
                    let steps = ((2.0 * PI * e.a.max(e.b)) / (WALL_SAMPLE_HALVES * cell)).ceil().max(8.0) as usize;
                    (0..steps)
                        .map(|i| {
                            let t = 2.0 * PI * i as f64 / steps as f64;
                            [
                                e.centre[0] + e.a * t.cos() * u[0] + e.b * t.sin() * v[0],
                                e.centre[1] + e.a * t.cos() * u[1] + e.b * t.sin() * v[1],
                            ]
                        })
                        .collect()
                }
                Wall::Spline { ref poly, .. } => {
                    // The curve is already sampled densely; resample it to about the cell
                    // spacing so the cells along it cover every cell within a tolerance of it.
                    let total: f64 = poly.windows(2).map(|w| distance(w[0], w[1])).sum();
                    let steps = (total / (WALL_SAMPLE_HALVES * cell)).ceil().max(1.0) as usize;
                    resample(poly, total / steps as f64)
                }
            };
            for p in samples {
                let (x, y) = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
                for key in
                    [(x - 1, y - 1), (x, y - 1), (x + 1, y - 1), (x - 1, y), (x, y), (x + 1, y), (x - 1, y + 1), (x, y + 1), (x + 1, y + 1)]
                {
                    let list = cells.entry(key).or_default();
                    if list.last() != Some(&k) {
                        list.push(k);
                    }
                }
            }
        }
        Self { pieces: walls, labels, cells, cell, tol }
    }

    /// Whether the straight edge from `a` to `b` (both on the walls, relative to the plate's
    /// corner) follows a wall: its middle lies on a side or the meshed boundary, or within its
    /// own sagitta of a circle (a chord of a round wall bows inward by `len² / 8r`).
    pub(super) fn holds_chord(&self, a: P2, b: P2) -> bool {
        let p = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let half2 = distance(a, b).powi(2) / 4.0;
        let tol = self.tol;
        // The middle of a chord lies `r - sqrt(r² - (len/2)²)` inside its circle, maybe cells away
        // from it; the walls are looked up at the chord's ends, which lie on them.
        let on_circle = |centre: P2, r: f64| r * r > half2 && (distance(p, centre) - (r * r - half2).sqrt()).abs() <= tol;
        let follows = |k: usize| match self.pieces[k] {
            Wall::Segment(s, e) => segment_distance(p, s, e) <= tol,
            Wall::Arc { centre, r, corner, t } => on_circle(centre, r) && distance(p, corner) <= t + tol,
            Wall::ArcSide { centre, r, a, b } => on_circle(centre, r) && in_arc_span(p, centre, a, b, tol / r),
            Wall::Circle(centre, r) => on_circle(centre, r),
            // A chord of an ellipse bows inward by at most the sagitta of the same chord on the
            // circle of its smallest radius of curvature (at the major axis's ends).
            Wall::Ellipse(e) => {
                let rho = e.min_curvature_radius();
                rho * rho > half2 && ellipse_distance(&e, p) <= rho - (rho * rho - half2).sqrt() + tol
            }
            // A chord of a spline bows inward by at most the sagitta of the same chord on the
            // circle of its smallest radius of curvature.
            Wall::Spline { ref poly, rho } => {
                let d = poly_distance(p, poly);
                d <= tol || (rho * rho > half2 && d <= rho - (rho * rho - half2).sqrt() + tol)
            }
        };
        [a, b, p].iter().any(|q| {
            let key = ((q[0] / self.cell).floor() as i64, (q[1] / self.cell).floor() as i64);
            self.cells.get(&key).is_some_and(|candidates| candidates.iter().any(|&k| follows(k)))
        })
    }

    /// Whether all points are on one bore and fit within a single possible facet span.
    pub(super) fn bore_facet(&self, points: &[P2]) -> bool {
        let Some(a) = points.first() else { return false };
        let key = ((a[0] / self.cell).floor() as i64, (a[1] / self.cell).floor() as i64);
        self.cells.get(&key).is_some_and(|candidates| {
            candidates.iter().any(|&k| {
                let Wall::Circle(_, r) = self.pieces[k] else { return false };
                let max_span = 2.0 * r * (super::MAX_HOLE_STEP / 2.0).sin() + self.tol;
                points
                    .iter()
                    .enumerate()
                    .all(|(i, &p)| self.holds_piece(k, p) && points[i + 1..].iter().all(|&q| distance(p, q) <= max_span))
            })
        })
    }

    /// How far `p` lies from the nearest wall piece, with that piece's index — for the import
    /// report's per-face deviation (a facet chord of a round wall bows inward by its sagitta).
    /// The walls are looked up in the cells around `p` and around each of `near` (a chord's
    /// middle through its ends, which lie on the walls, as `holds_chord` does); a sample no
    /// neighbouring cell knows is measured against every wall, so none is silently dropped.
    pub(super) fn deviation(&self, p: P2, near: &[P2]) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        let lookup = |q: P2, best: &mut Option<(f64, usize)>| {
            let key = ((q[0] / self.cell).floor() as i64, (q[1] / self.cell).floor() as i64);
            for dx in [-1, 0, 1] {
                for dy in [-1, 0, 1] {
                    if let Some(candidates) = self.cells.get(&(key.0 + dx, key.1 + dy)) {
                        for &k in candidates {
                            self.measure(p, k, best);
                        }
                    }
                }
            }
        };
        lookup(p, &mut best);
        for &q in near {
            lookup(q, &mut best);
        }
        if best.is_none() {
            for k in 0..self.pieces.len() {
                self.measure(p, k, &mut best);
            }
        }
        best
    }

    /// The distance from `p` to wall piece `k`, kept when it is the nearest so far.
    fn measure(&self, p: P2, k: usize, best: &mut Option<(f64, usize)>) {
        let d = match self.pieces[k] {
            Wall::Segment(a, b) => segment_distance(p, a, b),
            Wall::Arc { centre, r, corner, t } => {
                if distance(p, corner) <= t + self.tol {
                    (distance(p, centre) - r).abs()
                } else {
                    f64::INFINITY
                }
            }
            Wall::ArcSide { centre, r, a, b } => {
                if in_arc_span(p, centre, a, b, self.tol / r) {
                    (distance(p, centre) - r).abs()
                } else {
                    f64::INFINITY
                }
            }
            Wall::Circle(centre, r) => (distance(p, centre) - r).abs(),
            Wall::Ellipse(e) => ellipse_distance(&e, p),
            Wall::Spline { ref poly, .. } => poly_distance(p, poly),
        };
        if d < best.map_or(f64::INFINITY, |(b, _)| b) {
            *best = Some((d, k));
        }
    }

    /// Whether `p` (relative to the plate's corner) lies on one of the walls.
    pub(super) fn holds(&self, p: P2) -> bool {
        let key = ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64);
        self.cells.get(&key).is_some_and(|candidates| candidates.iter().any(|&k| self.holds_piece(k, p)))
    }

    /// Whether point `p` lies on wall piece `k`, within the tolerance.
    fn holds_piece(&self, k: usize, p: P2) -> bool {
        let tol = self.tol;
        match self.pieces[k] {
            Wall::Segment(a, b) => segment_distance(p, a, b) <= tol,
            Wall::Arc { centre, r, corner, t } => (distance(p, centre) - r).abs() <= tol && distance(p, corner) <= t + tol,
            Wall::ArcSide { centre, r, a, b } => (distance(p, centre) - r).abs() <= tol && in_arc_span(p, centre, a, b, tol / r),
            Wall::Circle(centre, r) => (distance(p, centre) - r).abs() <= tol,
            Wall::Ellipse(e) => ellipse_distance(&e, p) <= tol,
            Wall::Spline { ref poly, .. } => poly_distance(p, poly) <= tol,
        }
    }

    /// The deviation of a chord's middle from the wall that owns the chord: among the walls
    /// holding both ends `a` and `b`, the nearest to `middle`. A neighbouring wall that happens
    /// to lie nearer the middle (a hole beside a rounded corner, say) must not take the chord
    /// over. Falls back to the plain lookup when no wall holds both ends.
    pub(super) fn deviation_chord(&self, a: P2, b: P2, middle: P2) -> Option<(f64, usize)> {
        // Candidate owners come from the endpoints' grid cells, as in `holds_chord`, not from a
        // scan of every piece (a perforated plate would make reporting quadratic in its holes).
        let mut candidates: Vec<usize> = Vec::new();
        for &q in &[a, b] {
            let key = ((q[0] / self.cell).floor() as i64, (q[1] / self.cell).floor() as i64);
            for dx in [-1, 0, 1] {
                for dy in [-1, 0, 1] {
                    if let Some(list) = self.cells.get(&(key.0 + dx, key.1 + dy)) {
                        for &k in list {
                            if !candidates.contains(&k) {
                                candidates.push(k);
                            }
                        }
                    }
                }
            }
        }
        let mut best: Option<(f64, usize)> = None;
        for k in candidates {
            if !self.holds_piece(k, a) || !self.holds_piece(k, b) {
                continue;
            }
            let d = self.chord_deviation(k, a, b, middle);
            if d < best.map_or(f64::INFINITY, |(bd, _)| bd) {
                best = Some((d, k));
            }
        }
        best.or_else(|| self.deviation(middle, &[a, b]))
    }

    /// The deviation of a chord's middle from the wall piece `k` owning its ends: within the
    /// arc's span from `a` to `b` (the short way, whichever direction the chord's endpoint order
    /// gives), not merely within the corner's reach, so a corner round's chord measures against
    /// its own arc.
    fn chord_deviation(&self, k: usize, a: P2, b: P2, middle: P2) -> f64 {
        match self.pieces[k] {
            Wall::Segment(x, y) => segment_distance(middle, x, y),
            Wall::Arc { centre, r, .. } => {
                let ang = |p: P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
                let span = (ang(b) - ang(a)).rem_euclid(2.0 * PI);
                let at = (ang(middle) - ang(a)).rem_euclid(2.0 * PI);
                let slack = self.tol / r;
                let in_span = if span <= PI { at <= span + slack } else { at + slack >= span };
                if in_span { (distance(middle, centre) - r).abs() } else { f64::INFINITY }
            }
            Wall::ArcSide { centre, r, a, b } => {
                if in_arc_span(middle, centre, a, b, self.tol / r) {
                    (distance(middle, centre) - r).abs()
                } else {
                    f64::INFINITY
                }
            }
            Wall::Circle(centre, r) => (distance(middle, centre) - r).abs(),
            Wall::Ellipse(e) => ellipse_distance(&e, middle),
            Wall::Spline { ref poly, .. } => poly_distance(middle, poly),
        }
    }
}

/// The polyline `poly` resampled to about `spacing` between samples, endpoints kept: samples are
/// interpolated along long segments, not only taken at the polyline's own vertices, so every
/// grid cell within a spacing of the curve has a sample in it.
pub(super) fn resample(poly: &[P2], spacing: f64) -> Vec<P2> {
    if poly.len() < 2 || spacing <= 0.0 {
        return poly.to_vec();
    }
    let mut out = vec![poly[0]];
    // The arc length from the last emitted sample to the current segment's start.
    let mut acc = 0.0;
    for w in poly.windows(2) {
        let seg = distance(w[0], w[1]);
        if seg <= 0.0 {
            continue;
        }
        let mut d = spacing - acc;
        while d <= seg {
            let t = d / seg;
            out.push([w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]);
            d += spacing;
        }
        // `d` already carries the previous remainder through `spacing - acc`, so the new
        // remainder is just the part of the segment past the last emitted sample.
        acc = seg - (d - spacing);
    }
    if out.last() != poly.last() {
        out.push(poly[poly.len() - 1]);
    }
    out
}
