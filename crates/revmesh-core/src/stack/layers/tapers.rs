//! Layers whose outline changes on the way up (roadmap 11.3): a bevel running round an outline, a
//! drafted boss, pocket or window, a foot that widens.
//!
//! Such a wall is no cut any one shape across or along the axis makes, so the reader of
//! [`super::sides`] leaves its facets over. Where they begin and end the part has levels no flat
//! facet shows ([`Slope`]), and between two of those the section runs evenly from one outline into
//! another with the same sides ([`Ruled`]): each straight side stays parallel to itself, each arc
//! keeps its angles. That is what a tapered extrusion makes, or a loft where not all sides lean alike.

use std::borrow::Cow;

use super::sides::{by_edge, is_needle, unit_normal};
use super::{MAX_ARC_STEP, SLACK, Shape, arc_sides, distance, whole_circle};
use crate::combined::silhouette::{P2, area2, segment_distance};
use crate::mesh::{Vec3, dot, snap_mm};
use crate::recognize::{ArcSide, Band};

/// The most heights walls left over may bend at.
const MAX_RIMS: usize = 16;

/// Within this, in mm, the halves of a circle are of one: they were fitted apart.
const CIRCLE_NOISE: f64 = 1e-5;

/// The step an arc is traced in (3°).
const TRACE_STEP: f64 = 3.0 * std::f64::consts::PI / 180.0;

/// The heights leaning walls left over begin, bend and end at.
#[derive(Debug, Clone)]
pub(super) struct Slope {
    pub rims: Vec<f64>,
}

impl Slope {
    /// Of facets that hang together; `None` where they are no walls between level rims. Whether the walls
    /// run straight from one to the next is for [`Ruled`] to show.
    pub(super) fn of(facets: &[[Vec3; 3]], tol: f64) -> Option<Self> {
        let slack = SLACK * tol;
        let mut found: Vec<f64> = Vec::new();
        for ((a, b), at) in by_edge(facets) {
            let (a, b) = (a.map(f64::from_bits), b.map(f64::from_bits));
            if (a[2] - b[2]).abs() > slack || distance([a[0], a[1]], [b[0], b[1]]) <= slack {
                continue;
            }
            if let [i, j] = at[..] {
                let turn = unit_normal(&facets[i]).zip(unit_normal(&facets[j])).map_or(0.0, |(n, m)| dot(n, m).clamp(-1.0, 1.0).acos());
                // Across a smaller turn a wall goes on: facets on a drafted corner lie a little askew, and
                // a needle lies any way.
                if turn < MAX_ARC_STEP || [i, j].iter().any(|&i| is_needle(&facets[i], tol)) {
                    continue;
                }
            }
            found.push(f64::midpoint(a[2], b[2]));
        }
        found.sort_by(f64::total_cmp);
        let mut rims: Vec<f64> = Vec::new();
        for h in found {
            if rims.last().is_none_or(|last| h - last > slack) {
                rims.push(h);
            }
        }
        (rims.len() >= 2 && rims.len() <= MAX_RIMS).then_some(Self { rims })
    }

    /// Whether the walls run between the heights `from` and `to`.
    pub(super) fn crosses(&self, from: f64, to: f64) -> bool {
        let middle = f64::midpoint(from, to);
        self.rims[0] < middle && middle < self.rims[self.rims.len() - 1]
    }
}

/// A loop's corners and the arcs of its sides.
type Loop = (Vec<P2>, Vec<Option<ArcSide>>);

/// One side of a loop: its ends and its arc.
type Side = (P2, P2, Option<ArcSide>);

/// A layer's section where it begins and where it ends, corner for corner.
pub(super) struct Ruled {
    /// The loops at either end, the material on their left, arcs traced in as many steps.
    pub rings: [Vec<Vec<P2>>; 2],
    /// Every side at either end, an arc in pieces.
    pub sides: Vec<[Side; 2]>,
}

impl Ruled {
    /// Of the sections `low` and `high`, read `at` above the layer's start and as much below its end,
    /// `tall` apart; `None` where one is not the other with its sides moved.
    pub(super) fn of(low: &[Vec<P2>], high: &[Vec<P2>], at: f64, tall: f64, tol: f64) -> Option<Self> {
        if low.len() != high.len() {
            return None;
        }
        let slack = SLACK * tol;
        let read =
            |rings: &[Vec<P2>]| -> Vec<(bool, Shape)> { rings.iter().map(|r| (area2(r) > 0.0, round(arc_sides(r, tol), slack))).collect() };
        // A loop that stays as it is may be read with a corner more at one end: it is the one read there.
        let same: Vec<Vec<P2>> = high.iter().map(|ring| super::going_on(low, ring.clone(), tol)).collect();
        let (low, mut high) = (read(low), read(&same));
        let mut out = Self { rings: [Vec::new(), Vec::new()], sides: Vec::new() };
        for (solid, shape) in &low {
            let loops = high.iter().enumerate().filter(|(_, h)| h.0 == *solid);
            let (k, shift, _) = loops
                .filter_map(|(k, (_, other))| {
                    let (shift, off) = matched((&shape.corners, &shape.arcs), (&other.corners, &other.arcs), slack)?;
                    Some((k, shift, off))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))?;
            let other = high.swap_remove(k).1;
            let n = shape.corners.len();
            let circle = is_circle(shape) && is_circle(&other);
            // A round opening that widens is a countersink: the opening is as wide as its narrow end,
            // and the rest is a cone cut into it.
            if !solid && circle {
                let narrow = if shape.arcs[0]?.r <= other.arcs[0]?.r { shape } else { &other };
                let sides: Vec<Side> = (0..n).map(|i| (narrow.corners[i], narrow.corners[(i + 1) % n], narrow.arcs[i])).collect();
                out.push(&sides.iter().map(|s| [*s, *s]).collect::<Vec<_>>());
                continue;
            }
            // Where the walls are at the layer's very ends. A circle was read to the micrometre.
            let share = at / (tall - 2.0 * at);
            let on = |a: f64, b: f64| [a - (b - a) * share, b + (b - a) * share].map(|v| if circle { snap_mm(v) } else { v });
            let point = |a: P2, b: P2| {
                let (x, y) = (on(a[0], b[0]), on(a[1], b[1]));
                [[x[0], y[0]], [x[1], y[1]]]
            };
            let corners: Vec<[P2; 2]> = (0..n).map(|i| point(shape.corners[i], other.corners[(i + shift) % n])).collect();
            let sides: Vec<[Side; 2]> = (0..n)
                .map(|i| {
                    let arcs = shape.arcs[i].zip(other.arcs[(i + shift) % n]).map(|(a, b)| {
                        let (centre, r) = (point(a.centre, b.centre), on(a.r, b.r));
                        [0, 1].map(|e| ArcSide { centre: centre[e], r: r[e], cw: a.cw })
                    });
                    [0, 1].map(|e| (corners[i][e], corners[(i + 1) % n][e], arcs.map(|a| a[e])))
                })
                .collect();
            if sides.iter().flatten().any(|s| s.2.is_some_and(|a| a.r <= slack)) {
                return None;
            }
            out.push(&sides);
        }
        Some(out)
    }

    /// Adds a loop, its arcs traced.
    fn push(&mut self, sides: &[[Side; 2]]) {
        let mut rings = [Vec::new(), Vec::new()];
        for side in sides {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a count, never negative
            let steps = side[0].2.map_or(1, |arc| (arc.sweep(side[0].0, side[0].1).abs() / TRACE_STEP).ceil().max(1.0) as usize);
            let at = |e: usize, k: usize| {
                let (a, b, arc) = side[e];
                match arc {
                    Some(arc) if k > 0 && k < steps => {
                        let start = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
                        let (sin, cos) = (start + arc.sweep(a, b) * k as f64 / steps as f64).sin_cos();
                        [arc.centre[0] + arc.r * cos, arc.centre[1] + arc.r * sin]
                    }
                    _ if k == 0 => a,
                    _ => b,
                }
            };
            for k in 0..steps {
                self.sides.push([0, 1].map(|e| (at(e, k), at(e, k + 1), side[e].2)));
                for (e, ring) in rings.iter_mut().enumerate() {
                    ring.push(at(e, k));
                }
            }
        }
        for (all, ring) in self.rings.iter_mut().zip(rings) {
            all.push(ring);
        }
    }
}

/// `shape`, a circle in two arcs written the same way wherever it was meshed from.
fn round(shape: Shape, slack: f64) -> Shape {
    let back = shape.arcs.iter().all(|a| a.is_some_and(|a| a.cw));
    if shape.corners.len() != 2 || !back {
        return whole_circle(shape, slack);
    }
    // An opening runs clockwise: read it the other way round and turn it back.
    let turned = |s: Shape, cw: bool| Shape {
        corners: s.corners.into_iter().rev().collect(),
        arcs: s.arcs.into_iter().map(|a| a.map(|a| ArcSide { cw, ..a })).collect(),
        chords: s.chords,
    };
    turned(whole_circle(turned(shape, false), slack), true)
}

fn is_circle(shape: &Shape) -> bool {
    matches!(shape.arcs[..], [Some(a), Some(b)] if distance(a.centre, b.centre) <= f64::EPSILON * 1e3)
}

/// By how many corners the loop `b` is turned against `a` so that each side of it is that side of `a`
/// moved, and how far its corners are off in all.
fn matched(a: (&[P2], &[Option<ArcSide>]), b: (&[P2], &[Option<ArcSide>]), slack: f64) -> Option<(usize, f64)> {
    let n = a.0.len();
    if b.0.len() != n || a.1.len() != n || b.1.len() != n {
        return None;
    }
    let side = |l: (&[P2], &[Option<ArcSide>]), i: usize| (l.0[i % n], l.0[(i + 1) % n], l.1[i % n]);
    (0..n)
        .filter(|&shift| (0..n).all(|i| moved(side(a, i), side(b, i + shift), slack)))
        .map(|shift| (shift, (0..n).map(|i| distance(a.0[i], b.0[(i + shift) % n])).sum::<f64>()))
        .min_by(|x, y| x.1.total_cmp(&y.1))
}

/// Whether the side `b` is `a` moved along itself or square to itself.
fn moved(a: Side, b: Side, slack: f64) -> bool {
    match (a.2, b.2) {
        (None, None) => {
            let (u, v) = ([a.1[0] - a.0[0], a.1[1] - a.0[1]], [b.1[0] - b.0[0], b.1[1] - b.0[1]]);
            let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
            u[0] * v[0] + u[1] * v[1] > 0.0 && (u[0] * v[1] - u[1] * v[0]).abs() <= slack * lu.max(lv)
        }
        (Some(p), Some(q)) => {
            let from = |s: Side, arc: ArcSide| (s.0[1] - arc.centre[1]).atan2(s.0[0] - arc.centre[0]);
            let r = p.r.min(q.r);
            let start = (from(a, p) - from(b, q)).sin().abs();
            p.cw == q.cw && start * r <= 2.0 * slack && (p.sweep(a.0, a.1) - q.sweep(b.0, b.1)).abs() * r <= 4.0 * slack
        }
        _ => false,
    }
}

/// `low` and `high` with each point `share` of the way from one to the other.
pub(super) fn between<'a>(low: &'a [Vec<P2>], high: Option<&[Vec<P2>]>, share: f64) -> Cow<'a, [Vec<P2>]> {
    let Some(high) = high else { return Cow::Borrowed(low) };
    let on = |a: &P2, b: &P2| [a[0] + share * (b[0] - a[0]), a[1] + share * (b[1] - a[1])];
    Cow::Owned(low.iter().zip(high).map(|(a, b)| a.iter().zip(b).map(|(a, b)| on(a, b)).collect()).collect())
}

/// The side `share` of the way between its two ends.
pub(super) fn side_between([a, b]: [Side; 2], share: f64) -> Side {
    let on = |a: f64, b: f64| a + share * (b - a);
    let point = |a: P2, b: P2| [on(a[0], b[0]), on(a[1], b[1])];
    let arc = a.2.zip(b.2).map(|(a, b)| ArcSide { centre: point(a.centre, b.centre), r: on(a.r, b.r), cw: a.cw });
    (point(a.0, b.0), point(a.1, b.1), arc)
}

/// Puts the band after each of `ruled` (by index, rising), which is its section at the end, on it as its
/// `top`, loop for loop and corner for corner.
pub(super) fn settle(bands: Vec<Band>, ruled: &[usize], slack: f64) -> Option<Vec<Band>> {
    let mut out: Vec<Band> = Vec::with_capacity(bands.len());
    let mut bands = bands.into_iter().enumerate().collect::<Vec<_>>().into_iter();
    while let Some((i, mut band)) = bands.next() {
        if ruled.contains(&i) {
            let (_, top) = bands.next()?;
            let top = in_step(&band, &top, slack)?;
            let tall = band.to - band.from;
            band.top = Some(Box::new(evened(&band, top, tall, bands.as_slice().first().map(|b| &b.1), slack)));
        }
        out.push(band);
    }
    Some(out)
}

/// `top` with each loop all of whose sides moved equally far from those of `band`, but for what the mesh
/// is off, moved exactly so: its draft is then one angle to edit. A loop the band `next` goes on from
/// stays, or a step of micrometres would come between them.
fn evened(band: &Band, mut top: Band, tall: f64, next: Option<&Band>, slack: f64) -> Band {
    let after: Vec<P2> = next.map_or_else(Vec::new, |b| b.loops().flatten().copied().collect());
    let low: Vec<Vec<P2>> = band.loops().cloned().collect();
    for (j, corners) in low.iter().enumerate() {
        let Some(ring) = std::iter::once(&mut top.outline).chain(&mut top.islands).chain(&mut top.cutouts).nth(j) else { break };
        let (Some(arcs), Some(top_arcs)) = (band.arcs.get(j), top.arcs.get_mut(j)) else { break };
        let n = ring.len();
        if after.iter().any(|p| (0..n).any(|i| segment_distance(*p, ring[i], ring[(i + 1) % n]) <= 2.0 * slack)) {
            continue;
        }
        if let Some((corners, arcs)) = moved_evenly((corners, arcs), (ring, top_arcs), tall, slack) {
            (*ring, *top_arcs) = (corners, arcs);
        }
    }
    top
}

/// The loop `low` with every side moved out as far as the sides of `high` are, within `slack` one
/// distance; the one a draft of a tenth of a degree makes, if one does.
fn moved_evenly(low: (&[P2], &[Option<ArcSide>]), high: (&[P2], &[Option<ArcSide>]), tall: f64, slack: f64) -> Option<Loop> {
    let n = low.0.len();
    // The line of side `i`: a corner and the direction out of the loop's left.
    let line = |i: usize| {
        let (a, b) = (low.0[i], low.0[(i + 1) % n]);
        let len = distance(a, b);
        (a, [(b[1] - a[1]) / len, (a[0] - b[0]) / len])
    };
    let mut moves = Vec::with_capacity(2 * n);
    for i in 0..n {
        if let Some((p, q)) = low.1[i].zip(high.1[i]) {
            if distance(p.centre, q.centre) > slack {
                return None;
            }
            moves.push(if p.cw { p.r - q.r } else { q.r - p.r });
        } else {
            let (a, out) = line(i);
            moves.extend([high.0[i], high.0[(i + 1) % n]].map(|p| (p[0] - a[0]) * out[0] + (p[1] - a[1]) * out[1]));
        }
    }
    moves.sort_by(f64::total_cmp);
    let (least, most) = (moves[0], moves[moves.len() - 1]);
    // Nothing that moves by less than it may be off is a draft.
    if most - least > slack || least * most <= 0.0 || least.abs().min(most.abs()) <= slack {
        return None;
    }
    let mean = moves[moves.len() / 2];
    let round = ((mean.atan2(tall).to_degrees() * 10.0).round() / 10.0).to_radians().tan() * tall;
    let by = if (round - mean).abs() <= slack / 2.0 { round } else { mean };
    let arcs: Vec<Option<ArcSide>> = low.1.iter().map(|a| a.map(|a| ArcSide { r: if a.cw { a.r - by } else { a.r + by }, ..a })).collect();
    let corner = |i: usize| {
        let before = (i + n - 1) % n;
        let arc = |k: usize| low.1[k].zip(arcs[k]);
        if let Some((from, to)) = arc(i).or_else(|| arc(before)) {
            return Some([0, 1].map(|k| from.centre[k] + (low.0[i][k] - from.centre[k]) * to.r / from.r));
        }
        let ((_, u), (_, v)) = (line(before), line(i));
        let turn = 1.0 + u[0] * v[0] + u[1] * v[1];
        (turn > 1e-6).then(|| [0, 1].map(|k| low.0[i][k] + by * (u[k] + v[k]) / turn))
    };
    let corners = (0..n).map(corner).collect::<Option<Vec<P2>>>()?;
    arcs.iter().flatten().all(|a| a.r > slack).then_some((corners, arcs))
}

/// Where both loops are circles in two halves, has the halves of `other` begin at the angles those of
/// `shape` do.
fn turn_circle(shape: (&[P2], &[Option<ArcSide>]), other: &mut Loop) {
    let circle = |arcs: &[Option<ArcSide>]| match arcs {
        [Some(a), Some(b)] if distance(a.centre, b.centre) <= CIRCLE_NOISE && (a.r - b.r).abs() <= CIRCLE_NOISE => Some(*a),
        _ => None,
    };
    let Some((a, b)) = circle(shape.1).zip(circle(&other.1)) else { return };
    for (p, q) in shape.0.iter().zip(&mut other.0) {
        *q = [0, 1].map(|k| b.centre[k] + (p[k] - a.centre[k]) * b.r / a.r);
    }
    other.1 = vec![Some(b); 2];
}

/// `top` with its loops and corners in the order of those of `band`.
fn in_step(band: &Band, top: &Band, slack: f64) -> Option<Band> {
    let outlines = 1 + band.islands.len();
    if top.islands.len() != band.islands.len() || top.cutouts.len() != band.cutouts.len() {
        return None;
    }
    let of = |b: &Band| -> Vec<Loop> {
        std::iter::once(&b.outline).chain(&b.islands).chain(&b.cutouts).cloned().zip(b.arcs.iter().cloned()).collect()
    };
    let (low, high) = (of(band), of(top));
    let mut free: Vec<Option<Loop>> = high.into_iter().map(Some).collect();
    let mut found = Vec::with_capacity(low.len());
    for (j, (corners, arcs)) in low.iter().enumerate() {
        let (k, shift, _) = (0..free.len())
            .filter(|&k| (k < outlines) == (j < outlines))
            .filter_map(|k| {
                let other = free[k].as_mut()?;
                turn_circle((corners, arcs), other);
                let (shift, off) = matched((corners, arcs), (&other.0, &other.1), slack)?;
                Some((k, shift, off))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let (mut corners, mut arcs) = free[k].take()?;
        corners.rotate_left(shift);
        arcs.rotate_left(shift);
        found.push((corners, arcs));
    }
    let (mut loops, arcs): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    let cutouts = loops.split_off(outlines);
    let islands = loops.split_off(1);
    Some(Band { outline: loops.pop()?, islands, cutouts, arcs, ..top.clone() })
}

/// How far `p` lies from the nearest of `sides`, straight as meshed, `share` of the way up.
pub(super) fn off_sides(sides: &[[Side; 2]], p: P2, share: f64) -> f64 {
    sides.iter().map(|s| side_between(*s, share)).map(|(a, b, _)| segment_distance(p, a, b)).fold(f64::INFINITY, f64::min)
}
