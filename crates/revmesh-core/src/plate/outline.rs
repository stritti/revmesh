//! Reading the top face's outline as straight sides with rounded corners, and the area the
//! roundings take.

use super::geometry::{distance, fit_circle_refined, fit_ellipse, line_distance};
use super::spline::fit_spline;
use super::{
    CARRY_LEN_SHARE, CARRY_TURN_SHARE, COLLINEAR_SIN, CURVE_LEN_SPREAD, GENTLE_LEN_SPREAD, MAX_CURVE_TURN, MAX_FACET_TURN, P2,
    PARALLEL_DENOM, SHORT_POLYGONAL_RUN,
};
use crate::reason::Reason;
use crate::recognize::{ArcSide, EllipseSpec, SplineSide};
use std::f64::consts::PI;

/// An outline read as sides: the corners as if they were sharp, one radius per corner (empty
/// when every corner is sharp), the arc each side is (`None` for a straight or spline side),
/// the spline each non-circular curved side is (`None` for a straight or arc side), and the
/// ellipse when the whole loop is one.
pub(crate) struct OutlineShape {
    /// The corners as if every side were straight.
    pub corners: Vec<P2>,
    /// One radius per corner, parallel to `corners`, `0.0` for a sharp corner; empty when every
    /// corner is sharp.
    pub radii: Vec<f64>,
    /// `arcs[i]` is the arc side from corner `i` to corner `i + 1` when that side is a circular
    /// arc, `None` otherwise.
    pub arcs: Vec<Option<ArcSide>>,
    /// `splines[i]` is the spline side from corner `i` to corner `i + 1` when that side is a
    /// curve that is no circular arc, `None` otherwise.
    pub splines: Vec<Option<SplineSide>>,
    /// The ellipse when the whole loop is one; then `corners`, `arcs` and `splines` are empty.
    pub ellipse: Option<EllipseSpec>,
}

/// The widest turn a rounded corner may make: beyond it the sides it joins are close to parallel
/// and their intersection (the sharp corner the fillet rounds) runs off far outside the part, so
/// the rounding is read as an arc side instead.
const MAX_CORNER_TURN: f64 = 150.0 * PI / 180.0;

/// A rounded corner: its first and last facet corner and its radius.
type RoundedCorner = (usize, usize, f64);

/// A curved side: from corner, to corner, centre, radius, and whether it sweeps clockwise.
type CurvedSide = (usize, usize, P2, f64, bool);

/// A spline side: from corner, to corner, and the fitted spline.
type SplineRun = (usize, usize, SplineSide);

/// Reads `outline` (counter-clockwise) as a polygon of sides whose corners are each sharp or
/// rounded with their own radius, where any side may instead be a circular arc (a curved
/// side, convex or concave — a concave one sweeps clockwise round its circle and bulges into
/// the outline). A run all the way round one circle is a round outline, read as two corners
/// opposite each other on the circle with a semicircular arc side between them either way (a
/// full circle is two arc sides: the sketch's curves are lines and arcs); a run all the way
/// round one ellipse is an elliptical outline, read as one `EllipseSpec` with no corners. See
/// [`OutlineShape`] for what comes back.
pub(crate) fn outline_shape(outline: &[P2], tol: f64) -> Result<OutlineShape, Reason> {
    outline_shape_with(outline, tol, false)
}

/// [`outline_shape`] with every rounded corner read as an arc side of its own (from its first to
/// its last facet corner), as it already is next to curved sides: for a profile that is written
/// as one sketch with no fillet feature after it (a lathe's meridian, roadmap 11.5), so `radii`
/// comes back empty.
pub(crate) fn outline_sides(outline: &[P2], tol: f64) -> Result<OutlineShape, Reason> {
    outline_shape_with(outline, tol, true)
}

fn outline_shape_with(outline: &[P2], tol: f64, rounds_as_arcs: bool) -> Result<OutlineShape, Reason> {
    let mut v = merge_collinear(outline);
    let n = v.len();
    if n < 3 {
        return Err(Reason::new("reason.outline.degenerate"));
    }
    // Start right after the longest edge: it is a straight side, so no rounded corner runs across
    // the start of the list.
    let longest = (0..n).max_by(|&a, &b| distance(v[a], v[(a + 1) % n]).total_cmp(&distance(v[b], v[(b + 1) % n]))).unwrap_or(0);
    v.rotate_left((longest + 1) % n);
    let ring = Ring::new(v, tol);
    let mut arcs = ring.rounded_corners();
    // A rounding that turns nearly round (a clip's semicircular end, the inner end of a U) is no
    // corner: its sides meet far outside the part, or not at all when they are parallel, so the
    // sharp corner it would round is numerically meaningless. It is read as an arc side of its
    // own instead (below), which the sketch writes exactly.
    let mut wide: Vec<CurvedSide> = Vec::new();
    arcs.retain(|&(first, last, r)| {
        let (a, b) = (ring.at(first + n - 1), ring.at(first));
        let (c, d) = (ring.at(last), ring.at(last + 1));
        let (u, w) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
        let turn = (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1]);
        if turn.abs() <= MAX_CORNER_TURN {
            return true;
        }
        let run: Vec<P2> = (first..=last).map(|k| ring.at(k)).collect();
        match fit_circle_refined(&run) {
            Some((centre, fitted)) if (fitted - r).abs() <= tol => {
                wide.push((first % n, last % n, centre, r, ring.turn(first + 1) < 0.0));
                false
            }
            _ => true,
        }
    });
    let mut on_arc = vec![false; n];
    for &(first, last, _) in &arcs {
        on_arc[first..=last].iter_mut().for_each(|c| *c = true);
    }
    for &(first, last, _, _, _) in &wide {
        on_arc[first..=last].iter_mut().for_each(|c| *c = true);
    }
    let (mut arc_sides, spline_sides) = match ring.curved_sides(&on_arc)? {
        CurvedSides::Sides { arcs, splines } => (arcs, splines),
        CurvedSides::Whole(shape) => return Ok(shape),
    };
    if !wide.is_empty() {
        arc_sides.extend(wide);
        arc_sides.sort_by_key(|s| s.0);
    }
    if !arcs.is_empty() && (rounds_as_arcs || !arc_sides.is_empty() || !spline_sides.is_empty()) {
        // Rounded corners next to curved sides (a U-shaped clip: rounded inner corners, a
        // semicircular end): each rounded corner becomes an arc side of its own, from its first
        // to its last facet corner, as the combined recogniser reads them. The corner's radius
        // stays the arc's; the sides it joined end at its tangent points.
        let mut sides = arc_sides;
        for &(first, last, r) in &arcs {
            let run: Vec<P2> = (first..=last).map(|k| ring.at(k)).collect();
            let Some((centre, fitted)) = fit_circle_refined(&run) else {
                return Err(Reason::new("reason.outline.rounded_and_arcs"));
            };
            if (fitted - r).abs() > tol {
                return Err(Reason::new("reason.outline.rounded_and_arcs"));
            }
            sides.push((first % n, last % n, centre, r, ring.turn(first + 1) < 0.0));
        }
        sides.sort_by_key(|s| s.0);
        return ring.corners(&[], &sides, &spline_sides);
    }
    ring.corners(&arcs, &arc_sides, &spline_sides)
}

/// What the curved-side scan found: the curved sides of a polygon, or a whole outline that is one
/// circle or one ellipse.
enum CurvedSides {
    Sides { arcs: Vec<CurvedSide>, splines: Vec<SplineRun> },
    Whole(OutlineShape),
}

/// The merged, rotated outline with each corner's turn, read by the scans of [`outline_shape`].
struct Ring {
    v: Vec<P2>,
    n: usize,
    turns: Vec<f64>,
    tol: f64,
}

impl Ring {
    fn new(v: Vec<P2>, tol: f64) -> Self {
        let n = v.len();
        let turns: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
                let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
                (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1])
            })
            .collect();
        Self { v, n, turns, tol }
    }

    /// Corner `i` (wrapping).
    fn at(&self, i: usize) -> P2 {
        self.v[i % self.n]
    }

    /// The length of facet `i`, from corner `i` to the next (wrapping).
    fn len(&self, i: usize) -> f64 {
        distance(self.at(i), self.at(i + 1))
    }

    /// The signed turn at corner `i` (wrapping).
    fn turn(&self, i: usize) -> f64 {
        self.turns[i % self.n]
    }

    /// Whether every corner in `range` lies on the circle `(centre, r)` within the tolerance.
    fn on_circle(&self, range: std::ops::RangeInclusive<usize>, centre: P2, r: f64) -> bool {
        range.map(|k| self.at(k)).all(|p| (distance(p, centre) - r).abs() <= self.tol)
    }

    /// Facet `j` carries on a run of facets that started with facet `first`: about as long, and
    /// turning the same small way as the run's first turn, at corner `first + 1`.
    fn carries_on(&self, first: usize, j: usize) -> bool {
        (self.len(j) - self.len(first)).abs() <= CARRY_LEN_SHARE * self.len(first)
            && self.turn(j).abs() <= MAX_FACET_TURN
            && self.turn(j) * self.turn(first + 1) > 0.0
    }

    /// The rounded corners. A rounded corner is a run of facets of about equal length that each
    /// turn a little the same way, whose corners lie on one circle (fitted to all of them, which
    /// averages out the noise of single-precision files) and which meets the sides on either side
    /// tangentially. It can only start where a side ends, never inside a run, so a long curve is
    /// scanned once.
    fn rounded_corners(&self) -> Vec<RoundedCorner> {
        let n = self.n;
        let mut arcs: Vec<RoundedCorner> = Vec::new();
        let mut i = 0;
        while i + 2 < n {
            if i > 0 && self.carries_on(i - 1, i) && self.turn(i).abs() >= CARRY_TURN_SHARE * self.turn(i + 1).abs() {
                i += 1;
                continue;
            }
            let (found, end, fit) = self.grow_rounded_corner(i);
            if let Some((last, r)) = found {
                arcs.push((i, last, r));
                i = last;
            } else {
                i = self.skip_curve(i, end, &fit);
            }
        }
        arcs
    }

    /// Grows a run from corner `i` facet by facet until it closes as a rounded corner. Returns
    /// the corner's last facet corner and radius when it does, and in any case how far the run
    /// got and its circle fit.
    fn grow_rounded_corner(&self, i: usize) -> (Option<(usize, f64)>, usize, CircleSums) {
        let (v, n, tol) = (&self.v, self.n, self.tol);
        let before = self.at(i + n - 1);
        let mut fit = CircleSums::new(v[i]);
        fit.add(v[i]);
        fit.add(v[i + 1]);
        let mut end = i + 1;
        // Some exporters (SolidCraft among them) start or end an arc with a facet of another
        // length; a facet that turns the same small way and whose far corner keeps the run's
        // first and last corners on one circle carries the run on too.
        let on_fit = |fit: &CircleSums, end: usize| {
            let same_way = self.turn(end).abs() <= MAX_FACET_TURN
                && (end == i + 1 || self.turn(end) * self.turn(i + 1) > 0.0)
                && self.turn(i + 1) != 0.0;
            same_way && {
                let mut with = fit.clone();
                with.add(self.at(end + 1));
                with.circle()
                    .is_some_and(|(centre, r)| [v[i], v[end], self.at(end + 1)].iter().all(|p| (distance(*p, centre) - r).abs() <= tol))
            }
        };
        while end + 1 < n && (self.carries_on(i, end) || on_fit(&fit, end)) {
            end += 1;
            fit.add(v[end]);
            let Some((centre, r)) = fit.circle() else { continue };
            // Each side is held to its own length: a chord of the circle turns from the tangent by
            // half its own angle, a tangent side (however short) by nothing. Measured against a
            // neighbouring facet instead, a shorter facet of the arc itself could pass for a side.
            // The angle alone allows a long side to miss the circle by more than the tolerance:
            // the circle must also touch each side's line, its centre `r` from it.
            let touches = |a: P2, b: P2| (line_distance(centre, a, b) - r).abs() <= tol;
            // A rounded corner's sides meet at the corner and its arc spans less than a
            // semicircle; a longer tangent run (a slot-shaped end, say) is an arc side, left
            // to the gentle-run scan.
            let (ca, cb) = ([v[i][0] - centre[0], v[i][1] - centre[1]], [v[end][0] - centre[0], v[end][1] - centre[1]]);
            let angle = (cb[1].atan2(cb[0]) - ca[1].atan2(ca[0])).rem_euclid(2.0 * PI);
            let span = angle.min(2.0 * PI - angle);
            let after = self.at(end + 1);
            if span < PI - 1e-6
                && intersect(before, v[i], v[end], after).is_some()
                && tangent(before, v[i], centre, self.len(i + n - 1) / (2.0 * r))
                && tangent(after, v[end], centre, self.len(end) / (2.0 * r))
                && touches(before, v[i])
                && touches(v[end], after)
                && self.on_circle(i..=end, centre, r)
            {
                return (Some((end, r)), end, fit);
            }
        }
        (None, end, fit)
    }

    /// Where the rounded-corner scan goes on after a run from `i` to `end` that closed no corner.
    /// A run of three or more facets on one circle that met no tangent side is a curve (or a round
    /// outline), not scanned again from inside it, so a long curve is scanned once however uneven
    /// its facets. An arc can only start inside the run where a side meets the circle
    /// tangentially: the scan goes on at the first such corner, or after the run when it has none.
    fn skip_curve(&self, i: usize, end: usize, fit: &CircleSums) -> usize {
        // A curve's facets are of a size; a long straight side and the first facets of a small
        // round also fit one (huge) circle within the tolerance, and must not be skipped.
        let (short, long) = (i..end).map(|k| self.len(k)).fold((f64::INFINITY, 0.0_f64), |(lo, hi), l| (lo.min(l), hi.max(l)));
        match fit.circle() {
            Some((centre, r)) if end > i + 2 && long <= CURVE_LEN_SPREAD * short && self.on_circle(i..=end, centre, r) => {
                (i + 1..end).find(|&j| tangent(self.v[j - 1], self.v[j], centre, self.len(j - 1) / (2.0 * r))).unwrap_or(end)
            }
            _ => i + 1,
        }
    }

    /// The curved sides. A curved side is a run of at least three gentle facets — none part of a
    /// rounded corner (`on_arc`), the corners at each facet's ends turning a little the same way —
    /// whose corners lie on one circle: an arc side from the run's first corner to its last. A run
    /// all the way round one circle is a round outline (read as two corners and two semicircle arc
    /// sides); a run all the way round one ellipse is an elliptical outline. Any other long
    /// gentle run on no circle is a curve that is no circular arc (a spline, a partial conic): a
    /// spline is fitted through as few of its corners as keep them all within the tolerance.
    fn curved_sides(&self, on_arc: &[bool]) -> Result<CurvedSides, Reason> {
        let n = self.n;
        // Length only decides whether a run carries on: a curve's first facet may follow a much
        // longer straight side.
        // A facet curves when a corner at either of its ends turns gently: a run may start right
        // after a sharp junction and end right before one (an arc joined to a slanted side at more
        // than MAX_CURVE_TURN, or closing onto a reflex corner, still spans all its facets).
        // Whether the run really is one circle is the fit; its lengths carry it on.
        let curving = |j: usize| {
            !on_arc[j % n]
                && !on_arc[(j + 1) % n]
                && (self.turn(j).abs() <= MAX_CURVE_TURN || self.turn((j + 1) % n).abs() <= MAX_CURVE_TURN)
        };
        let carries_curve = |from: usize, to: usize| {
            self.carries_on(from, to)
                || (self.len(to) <= GENTLE_LEN_SPREAD * self.len(from) && self.len(from) <= GENTLE_LEN_SPREAD * self.len(to))
        };
        let mut arc_sides: Vec<CurvedSide> = Vec::new();
        let mut spline_sides: Vec<SplineRun> = Vec::new();
        let mut scanned = 0;
        let mut j = 0;
        while scanned < n {
            if !curving(j) {
                j = (j + 1) % n;
                scanned += 1;
                continue;
            }
            let first = j;
            let mut steps = 1;
            let mut run_dir = 0.0_f64;
            // The run never crosses a sharp corner — two circular sides meeting there are fitted
            // independently (the length-only carry would otherwise join them into one run whose
            // single-circle fit fails) — and never reverses its turn: a zigzag of alternating
            // gentle turns is straight sides, not a circular run, and fitting it would fail and
            // reject a polygon the parent commit returned.
            while steps < n {
                let t = self.turn((first + steps) % n);
                if t.abs() > MAX_CURVE_TURN || !curving((first + steps) % n) || !carries_curve(first + steps - 1, first + steps) {
                    break;
                }
                if t.abs() > 1e-12 {
                    if run_dir == 0.0 {
                        run_dir = t.signum();
                    } else if t.is_sign_positive() != run_dir.is_sign_positive() {
                        break;
                    }
                }
                steps += 1;
            }
            if steps >= 3 {
                let Some((lo, hi, centre, r)) = self.fit_run(first, first + steps) else {
                    // A short gentle run that fits no circle is a polygonal run, not a curve: its
                    // sides stay straight edges instead of refusing the outline. A run all the way
                    // round that fits no circle may still be one ellipse (fitted to all its corners
                    // and accepted only when every one lies on it within the tolerance). Any other
                    // longer run is a non-circular curve and refused.
                    if steps <= SHORT_POLYGONAL_RUN {
                        j = (first + steps) % n;
                        scanned += steps;
                        continue;
                    }
                    if steps == n
                        && let Some(e) = fit_ellipse(&(first..first + steps).map(|k| self.at(k)).collect::<Vec<P2>>(), self.tol)
                    {
                        return Ok(CurvedSides::Whole(OutlineShape {
                            corners: Vec::new(),
                            radii: Vec::new(),
                            arcs: Vec::new(),
                            splines: Vec::new(),
                            ellipse: Some(e),
                        }));
                    }
                    // Any other longer run is a curve that is no circular arc: a spline is fitted
                    // through as few of its corners as keep every one within the tolerance (a
                    // partial conic is such a curve, too); the wall checks keep the run's facets
                    // on it. A run too long to fit stays refused.
                    if steps < n {
                        let run: Vec<P2> = (first..=first + steps).map(|k| self.at(k)).collect();
                        if let Some(pts) = fit_spline(&run, self.tol) {
                            spline_sides.push((first % n, (first + steps) % n, SplineSide { pts }));
                            j = (first + steps) % n;
                            scanned += steps;
                            continue;
                        }
                    }
                    return Err(Reason::new("reason.outline.curved_side"));
                };
                // The signed sweep around the fitted circle: positive for a convex (counter-clockwise)
                // arc side of a counter-clockwise outline, negative for a concave one (a notch). Both
                // are arc sides; a concave one is emitted with its sweep direction (`cw`), and the
                // sketch's counter-clockwise arcs carry it by running from the side's far corner back
                // to its near one (see `polygon_sketch_arcs`).
                let sweep: f64 = (lo..hi)
                    .map(|k| {
                        let (p, q) = (self.at(k), self.at(k + 1));
                        let (u, w) = ([p[0] - centre[0], p[1] - centre[1]], [q[0] - centre[0], q[1] - centre[1]]);
                        (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1])
                    })
                    .sum();
                if sweep >= 2.0 * PI - 1e-6 || hi - lo == n && sweep > 0.0 {
                    return Ok(CurvedSides::Whole(self.round_outline(lo, hi, centre, r)));
                }
                arc_sides.push((lo % n, hi % n, centre, r, sweep < 0.0));
            }
            j = (first + steps) % n;
            scanned += steps;
        }
        Ok(CurvedSides::Sides { arcs: arc_sides, splines: spline_sides })
    }

    /// Fits one circle to the gentle run of corners `lo..=hi`. Adjoining straight sides pass the
    /// gentle test at a gentle junction when they are about as long as the arc's facets, but their
    /// far corners lie off the circle: the run is trimmed to the corners that really lie on it,
    /// fitting again after each trim. Returns the trimmed run and its circle.
    fn fit_run(&self, mut lo: usize, mut hi: usize) -> Option<(usize, usize, P2, f64)> {
        let tol = self.tol;
        loop {
            let w: Vec<P2> = (lo..=hi).map(|k| self.at(k)).collect();
            let (short, long) = (lo..hi).map(|k| self.len(k)).fold((f64::INFINITY, 0.0_f64), |(a, b), l| (a.min(l), b.max(l)));
            let (centre, r) = fit_circle_refined(&w)?;
            if long <= CURVE_LEN_SPREAD * short && w.iter().all(|p| (distance(*p, centre) - r).abs() <= tol) {
                return Some((lo, hi, centre, r));
            }
            // Trim an adjoining straight side: its far corner is a real polygon corner (a sharp
            // turn there) and lies off the circle. A gently turning off-circle end is part of a
            // non-circular curve, not a side: leave the fit failed instead of trimming into it.
            let res = |k: usize| (distance(self.at(k), centre) - r).abs();
            let removable = |k: usize| res(k) > tol && self.turn(k).abs() > MAX_CURVE_TURN;
            if removable(lo) && (!removable(hi) || res(lo) >= res(hi)) {
                lo += 1;
            } else if removable(hi) {
                hi -= 1;
            } else {
                return None;
            }
            if hi - lo < 3 {
                return None;
            }
        }
    }

    /// A run `lo..=hi` all the way round one circle as a round outline: two corners, nearly
    /// opposite on the fitted circle — the run's first corner and the run corner farthest from
    /// it, which the circle's fit already places near its antipode, so one linear scan finds it —
    /// with a semicircular arc side from the first to the second and one back. The sketch's
    /// curves are lines and arcs, so a full circle is written as the two arcs.
    fn round_outline(&self, lo: usize, hi: usize, centre: P2, r: f64) -> OutlineShape {
        let n = self.n;
        let first = self.at(lo);
        let mut best = (lo + 1, 0.0);
        for (k, p) in (lo + 1..=hi).map(|k| (k, self.at(k))) {
            let d = distance(first, p);
            if d > best.1 {
                best = (k, d);
            }
        }
        let (mut a, mut b) = (lo, best.0);
        if (b + n - a) % n > n / 2 {
            std::mem::swap(&mut a, &mut b);
        }
        let arc = ArcSide { centre, r, cw: false };
        OutlineShape {
            corners: vec![self.at(a), self.at(b)],
            radii: Vec::new(),
            arcs: vec![Some(arc), Some(arc)],
            splines: Vec::new(),
            ellipse: None,
        }
    }

    /// The polygon's corners from the rounded corners `arcs` and the curved sides `arc_sides`
    /// and `spline_sides`. A corner strictly inside a curved side's run is not a corner; a
    /// rounded corner becomes the point where its two sides meet; sharp corners stay.
    fn corners(&self, arcs: &[RoundedCorner], arc_sides: &[CurvedSide], spline_sides: &[SplineRun]) -> Result<OutlineShape, Reason> {
        let (v, n) = (&self.v, self.n);
        let inside_curve = |k: usize| {
            arc_sides.iter().any(|&(f, t, _, _, _)| {
                let span = (t + n - f) % n;
                let d = (k + n - f) % n;
                span > 1 && d > 0 && d < span
            }) || spline_sides.iter().any(|&(f, t, _)| {
                let span = (t + n - f) % n;
                let d = (k + n - f) % n;
                span > 1 && d > 0 && d < span
            })
        };
        let mut corners = Vec::new();
        let mut corner_src = Vec::new();
        let mut corner_r = Vec::new();
        let mut k = 0;
        while k < n {
            if inside_curve(k) {
                k += 1;
                continue;
            }
            if let Some(&(first, last, r)) = arcs.iter().find(|a| a.0 == k) {
                let corner = intersect(self.at(first + n - 1), v[first], v[last], self.at(last + 1))
                    .ok_or(Reason::new("reason.outline.round_end"))?;
                corners.push(corner);
                corner_src.push(first);
                corner_r.push(r);
                k = last + 1;
            } else {
                corners.push(v[k]);
                corner_src.push(k);
                corner_r.push(0.0);
                k += 1;
            }
        }
        // Two corners with an arc side between them close a valid outline (a chord and its arc);
        // fewer corners, or two straight sides, are degenerate.
        if corners.len() < 2 || corners.len() == 2 && arc_sides.is_empty() {
            return Err(Reason::new("reason.outline.degenerate"));
        }
        // The fitted circle goes out as it is: snapping the centre and radius independently here
        // would move the wall by more than the tolerance on small parts, and the wall check needs
        // the exact fit. Only the output parameters snap, in `recognition`.
        let arc_of = |src: usize| arc_sides.iter().find(|(f, _, _, _, _)| *f == src).map(|&(_, _, c, r, cw)| ArcSide { centre: c, r, cw });
        let side_arcs: Vec<Option<ArcSide>> = corner_src.iter().map(|&src| arc_of(src)).collect();
        let spline_of = |src: usize| spline_sides.iter().find(|(f, _, _)| *f == src).map(|(_, _, s)| s.clone());
        let side_splines: Vec<Option<SplineSide>> = corner_src.iter().map(|&src| spline_of(src)).collect();
        if arcs.is_empty() {
            return Ok(OutlineShape { corners, radii: Vec::new(), arcs: side_arcs, splines: side_splines, ellipse: None });
        }
        Ok(OutlineShape { corners, radii: corner_r, arcs: side_arcs, splines: side_splines, ellipse: None })
    }
}

/// Running sums for a least-squares circle (Kåsa's algebraic fit) through points added one at a
/// time, around a nearby origin to keep the sums small.
#[derive(Clone)]
pub(super) struct CircleSums {
    pub(super) origin: P2,
    pub(super) n: f64,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) xx: f64,
    pub(super) xy: f64,
    pub(super) yy: f64,
    pub(super) xz: f64,
    pub(super) yz: f64,
    pub(super) z: f64,
}

impl CircleSums {
    pub(super) fn new(origin: P2) -> Self {
        Self { origin, n: 0.0, x: 0.0, y: 0.0, xx: 0.0, xy: 0.0, yy: 0.0, xz: 0.0, yz: 0.0, z: 0.0 }
    }

    pub(super) fn add(&mut self, p: P2) {
        let (x, y) = (p[0] - self.origin[0], p[1] - self.origin[1]);
        let z = x * x + y * y;
        self.n += 1.0;
        self.x += x;
        self.y += y;
        self.xx += x * x;
        self.xy += x * y;
        self.yy += y * y;
        self.xz += x * z;
        self.yz += y * z;
        self.z += z;
    }

    /// The circle x² + y² + D x + E y + F = 0 closest to the points, as centre and radius.
    pub(super) fn circle(&self) -> Option<(P2, f64)> {
        // Around the points' mean the system splits: F follows from D and E.
        let (mx, my) = (self.x / self.n, self.y / self.n);
        let (sxx, sxy, syy) = (self.xx - self.n * mx * mx, self.xy - self.n * mx * my, self.yy - self.n * my * my);
        let (rx, ry) = (self.xz - mx * self.z, self.yz - my * self.z);
        let det = sxx * syy - sxy * sxy;
        if det.abs() <= f64::EPSILON * (sxx * syy).max(f64::MIN_POSITIVE) {
            return None;
        }
        let d = (-rx * syy + ry * sxy) / det;
        let e = (-ry * sxx + rx * sxy) / det;
        let f = -(self.z + d * self.x + e * self.y) / self.n;
        let (cx, cy) = (-d / 2.0, -e / 2.0);
        let r2 = cx * cx + cy * cy - f;
        (r2 > 0.0).then(|| ([self.origin[0] + cx, self.origin[1] + cy], r2.sqrt()))
    }
}

/// Drops facet corners that lie on a straight line between their neighbours.
pub(super) fn merge_collinear(ring: &[P2]) -> Vec<P2> {
    let n = ring.len();
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let sin = (u[0] * w[1] - u[1] * w[0]) / (u[0].hypot(u[1]) * w[0].hypot(w[1]));
            !(sin.abs() <= COLLINEAR_SIN && u[0] * w[0] + u[1] * w[1] > 0.0)
        })
        .map(|i| ring[i])
        .collect()
}

/// Whether the side from `from` to `at` touches the circle around `centre` at `at`. A facet of
/// the circle turns away from the tangent by half its angle, whose sine is `sin_half`; half of
/// that is the allowance, so an arc's own corners are never taken for its ends.
pub(super) fn tangent(from: P2, at: P2, centre: P2, sin_half: f64) -> bool {
    let side = [at[0] - from[0], at[1] - from[1]];
    let radius = [at[0] - centre[0], at[1] - centre[1]];
    let cos = (side[0] * radius[0] + side[1] * radius[1]) / (side[0].hypot(side[1]) * radius[0].hypot(radius[1]));
    cos.abs() <= (0.5 * sin_half).min(0.05)
}

/// Where the line through `a` and `b` meets the line through `c` and `d`.
pub(super) fn intersect(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let (u, w) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = u[0] * w[1] - u[1] * w[0];
    if den.abs() <= PARALLEL_DENOM * u[0].hypot(u[1]) * w[0].hypot(w[1]) {
        return None;
    }
    let t = ((c[0] - a[0]) * w[1] - (c[1] - a[1]) * w[0]) / den;
    Some([a[0] + t * u[0], a[1] + t * u[1]])
}

/// The volume a sharp box `x` by `y` by `z` loses when all twelve edges are rounded with radius
/// `r`: each edge, away from the corners, loses a square minus a quarter circle, and each corner
/// a cube minus a sphere octant (mesh2cad's `_edge_fillet_removed`).
pub(crate) fn edge_fillet_removed(x: f64, y: f64, z: f64, r: f64) -> f64 {
    4.0 * r * r * (1.0 - PI / 4.0) * (x + y + z - 6.0 * r) + 8.0 * r * r * r * (1.0 - PI / 6.0)
}

/// The volume a top-edge round or 45° chamfer of value `v` on the carried `edges` removes from a
/// plate of `size` whose vertical corners are rounded with `corner_rs` (roadmap 8.4). The removed
/// strip at depth `t` below the top has plan width g(t) — `v − √(2vt − t²)` for a round,
/// `v − t` for a 45° chamfer — so per unit edge length the removal is ∫₀^v g(t) dt = `per_unit`,
/// and ∫₀^v g(t)² dt = `i2`. With fewer than four carried edges the corners are sharp and the
/// strips run flush to the corner planes: per-unit area times the carried length. With all four
/// carried, the solid's cross-section at depth `t` is the bottom outline eroded by g(t): with
/// sharp corners that is a sharp rectangle (corner overlap 4·g(t)²), with rounded corners
/// (radius ≥ v) a rounded one (Steiner: `L_b·g(t) − π·g(t)²`, `L_b` the bottom outline's perimeter).
pub(crate) fn top_edge_removed(v: f64, chamfer: bool, edges: [bool; 4], size: [f64; 2], corner_rs: &[f64]) -> f64 {
    let per_unit = if chamfer { v * v / 2.0 } else { v * v * (1.0 - std::f64::consts::FRAC_PI_4) };
    let i2 = if chamfer { v * v * v / 3.0 } else { v * v * v * (5.0 / 3.0 - std::f64::consts::PI / 2.0) };
    let sides = [size[0], size[1], size[0], size[1]];
    if edges.iter().all(|&e| e) {
        if corner_rs.iter().all(|&r| r <= 0.0) {
            per_unit * 2.0 * (size[0] + size[1]) - 4.0 * i2
        } else {
            let rc_sum: f64 = corner_rs.iter().sum();
            let l_b = 2.0 * (size[0] + size[1]) - 2.0 * rc_sum + std::f64::consts::FRAC_PI_2 * rc_sum;
            per_unit * l_b - std::f64::consts::PI * i2
        }
    } else {
        let carried: f64 = (0..4).filter(|&i| edges[i]).map(|i| sides[i]).sum();
        per_unit * carried
    }
}

/// The area the corner `c` of a counter-clockwise outline (coming from `a`, going on to `b`)
/// loses to a rounding of radius `r`; negative for an inside corner, which gains it.
pub(crate) fn fillet_loss(a: P2, c: P2, b: P2, r: f64) -> f64 {
    let (u, w) = ([c[0] - a[0], c[1] - a[1]], [b[0] - c[0], b[1] - c[1]]);
    let turn = (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1]);
    turn.signum() * r * r * ((turn.abs() / 2.0).tan() - turn.abs() / 2.0)
}
