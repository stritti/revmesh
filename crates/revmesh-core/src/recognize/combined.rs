//! A part that is the intersection of outlines extruded along X, Y and Z, and its design.

use super::axis::Axis;
use super::spec::ArcSide;
use super::to_design::{
    Anchor, Base, Placement, anchored, arc_polygon_dim, arc_side_params, dimensioned_polygon_params, pos_params, side_len_params,
};

use crate::Locale;
use crate::design::{
    Design, DesignBuilder, Extent, FeatureKind, Operation, Param, Plane, Profiles, Sketch, SlotDimensions, fmt_number, loops_sketch,
    polygon_sketch_arcs, polygons_sketch_dimensioned, slot_sketch,
};
use crate::mesh::{Vec3, snap_dim, snap_mm};
use crate::stack::layers::{ArcLoop, arc_loop, meet_arcs};

/// An outline extruded right across the part along `axis`.
#[derive(Debug, Clone, PartialEq)]
pub struct Extrusion {
    /// The axis it is extruded along.
    pub axis: Axis,
    /// Its corners, counter-clockwise, in the axis's profile coordinates (see [`Axis::rotate`])
    /// with the part's bounding box's lowest corner at the origin: the sketch coordinates on the
    /// axis's plane ([`Axis::plane`]). Along Y the second coordinate is −Z.
    pub outline: Vec<[f64; 2]>,
    /// Openings of straight sides right through it, each its corners counter-clockwise, in the
    /// same coordinates.
    pub cutouts: Vec<Vec<[f64; 2]>>,
    /// `arcs[i]` is the outline's side from corner `i` to corner `i + 1` when it is a circular arc
    /// (a rounded end, an arc side, a rounded corner), `None` when it is straight; empty when
    /// every side is straight.
    pub arcs: Vec<Option<ArcSide>>,
    /// `cutout_arcs[k][i]` is the side of opening `k` from its corner `i` to `i + 1` when that
    /// is a circular arc (a window's rounded corner), as `arcs` is the outline's; empty when
    /// every opening's sides are straight.
    pub cutout_arcs: Vec<Vec<Option<ArcSide>>>,
}

/// Corners per full turn an arc side is taken with for the volume: fine enough that the chords
/// lose under a millionth of the arc's sector.
const ARC_CORNERS: f64 = 4096.0;

impl Extrusion {
    /// The outline as a polygon: its corners, each arc side traced by chords of 4096 per full
    /// turn, which lose under a millionth of the arc's sector.
    #[must_use]
    pub fn traced_outline(&self) -> Vec<[f64; 2]> {
        traced(&self.outline, &self.arcs)
    }

    /// Opening `k` as a polygon, counter-clockwise, its arc sides traced as the outline's are.
    #[must_use]
    pub fn traced_cutout(&self, k: usize) -> Vec<[f64; 2]> {
        traced(&self.cutouts[k], self.cutout_arcs.get(k).map_or(&[], Vec::as_slice))
    }

    /// The outline and its openings as rings with the material on their left: the outline
    /// counter-clockwise, the openings clockwise.
    #[must_use]
    pub fn rings(&self) -> Vec<Vec<[f64; 2]>> {
        let mut rings = vec![self.traced_outline()];
        rings.extend((0..self.cutouts.len()).map(|k| self.traced_cutout(k).into_iter().rev().collect()));
        rings
    }
}

/// The ring through `corners` with each arc side `arcs[i]` traced by chords of 4096 per full
/// turn.
pub(super) fn traced(corners: &[[f64; 2]], arcs: &[Option<ArcSide>]) -> Vec<[f64; 2]> {
    if arcs.iter().all(Option::is_none) {
        return corners.to_vec();
    }
    let n = corners.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        out.push(a);
        if let Some(arc) = arcs.get(i).copied().flatten() {
            let sweep = arc.sweep(a, b);
            let start = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a corner count, never negative
            let steps = ((sweep.abs() / std::f64::consts::TAU * ARC_CORNERS).ceil() as usize).max(1);
            for k in 1..steps {
                let t = start + sweep * k as f64 / steps as f64;
                out.push([arc.centre[0] + arc.r * t.cos(), arc.centre[1] + arc.r * t.sin()]);
            }
        }
    }
    out
}

/// A straight blind cut: `outline` extruded along `axis` from `from` to `to` (along the axis, the
/// part's bounding box's lowest corner at the origin), taken out of the part. An end at the box's
/// face (0, or the box's size) is where it opens.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// The axis it is extruded along.
    pub axis: Axis,
    /// Its corners, counter-clockwise, in the axis's profile coordinates, as an
    /// [`Extrusion`]'s.
    pub outline: Vec<[f64; 2]>,
    /// Where it starts along the axis.
    pub from: f64,
    /// Where it ends along the axis.
    pub to: f64,
    /// Islands it leaves standing (a letter's counter in engraved text): their corners,
    /// counter-clockwise, each right across its span.
    pub islands: Vec<Vec<[f64; 2]>>,
}

/// A point on each edge of the rim `cut` has at the height `z`: a Z-cut's outline is the loop's plan; a
/// cut along X or Y is sliced at the level, its rim running round each range's rectangle.
fn rim_picks(cut: &Cut, z: f64) -> Vec<Vec3> {
    if cut.axis == Axis::Z {
        let ends = cut.outline.iter().zip(cut.outline.iter().cycle().skip(1));
        return ends.map(|(a, c)| [f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1]), z]).collect();
    }
    let mid_span = f64::midpoint(cut.from, cut.to);
    let round = |&(lo, hi): &(f64, f64)| {
        let mid_range = f64::midpoint(lo, hi);
        match cut.axis {
            Axis::X => [[mid_span, lo, z], [mid_span, hi, z], [cut.from, mid_range, z], [cut.to, mid_range, z]],
            _ => [[lo, mid_span, z], [hi, mid_span, z], [mid_range, cut.from, z], [mid_range, cut.to, z]],
        }
    };
    cut.rim_ranges(z, 1e-6).iter().flat_map(round).collect()
}

impl Cut {
    /// Whether the cut takes the material at `p` and all round it.
    fn holds(&self, p: Vec3, tol: f64) -> bool {
        let q = self.axis.rotate(p);
        let at = [q[0], q[1]];
        let within = |ring: &[[f64; 2]]| crate::combined::inside_ring(ring, at);
        let clear =
            |ring: &[[f64; 2]]| (0..ring.len()).all(|i| crate::combined::segment_distance(at, ring[i], ring[(i + 1) % ring.len()]) > tol);
        q[2] > self.from + tol
            && q[2] < self.to - tol
            && within(&self.outline)
            && clear(&self.outline)
            && self.islands.iter().all(|ring| !within(ring) && clear(ring))
    }

    /// The ranges across its profile a cut along X or Y spans at the world height `h` (roadmap
    /// 11.3): the outline's own side at that height where it has one (the rim its floor or
    /// ceiling leaves), else the slice through its walls, merged where they touch. Empty at
    /// heights the cut does not span. A Z-cut's outline is the plan of its walls, read in
    /// place instead.
    #[must_use]
    pub fn rim_ranges(&self, h: f64, tol: f64) -> Vec<(f64, f64)> {
        let v0 = h * self.axis.profile_sign(1);
        let ring = &self.outline;
        let mut spans: Vec<(f64, f64)> = Vec::new();
        let mut crossings: Vec<f64> = Vec::new();
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let (da, db) = (a[1] - v0, b[1] - v0);
            if da.abs() <= tol && db.abs() <= tol {
                spans.push((a[0].min(b[0]), a[0].max(b[0])));
            } else if (da > tol) != (db > tol) {
                let t = da / (da - db);
                crossings.push(a[0] + t * (b[0] - a[0]));
            }
        }
        if spans.is_empty() && crossings.len().is_multiple_of(2) {
            crossings.sort_by(f64::total_cmp);
            spans.extend(crossings.chunks(2).map(|c| (c[0], c[1])));
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
        for (lo, hi) in spans {
            if let Some(last) = merged.last_mut()
                && lo <= last.1 + tol
            {
                last.1 = last.1.max(hi);
                continue;
            }
            merged.push((lo, hi));
        }
        merged
    }

    /// The outline and its islands as rings with the cut on their left.
    fn rings(&self) -> Vec<Vec<[f64; 2]>> {
        let mut rings = vec![self.outline.clone()];
        rings.extend(self.islands.iter().map(|c| c.iter().rev().copied().collect()));
        rings
    }
}

/// What the cuts' crossings give back by inclusion-exclusion: what each pair along two axes takes
/// out together, less what each triple along the three axes whose boxes meet does. Cuts along
/// one axis never share material (see `find_cuts`), so no other pair or triple holds any.
fn crossings(all: &[&Cut], size: [f64; 3], taken: &dyn Fn(&[&Cut]) -> f64) -> f64 {
    let pairs: f64 = all
        .iter()
        .enumerate()
        .flat_map(|(i, &a)| all[i + 1..].iter().filter(move |b| b.axis != a.axis).map(move |&b| taken(&[a, b])))
        .sum();
    let boxes: Vec<([f64; 3], [f64; 3])> = all.iter().map(|c| cut_box(c, size)).collect();
    let meet = |i: usize, j: usize| (0..3).all(|k| boxes[i].1[k].min(boxes[j].1[k]) > boxes[i].0[k].max(boxes[j].0[k]));
    let mut sum = 0.0;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            if all[j].axis == all[i].axis || !meet(i, j) {
                continue;
            }
            for k in j + 1..all.len() {
                if all[k].axis != all[i].axis && all[k].axis != all[j].axis && meet(i, k) && meet(j, k) {
                    sum += taken(&[all[i], all[j], all[k]]);
                }
            }
        }
    }
    pairs - sum
}

/// The cut's box in the part's frame: its outline's extent across its axis, its span along it.
fn cut_box(c: &Cut, size: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([0.0; 3], size);
    for (k, &world) in c.axis.profile_axes().iter().enumerate() {
        let values = c.outline.iter().map(|p| c.axis.profile_sign(k) * p[k]);
        lo[world] = values.clone().fold(f64::INFINITY, f64::min);
        hi[world] = values.fold(f64::NEG_INFINITY, f64::max);
    }
    (lo[c.axis.index()], hi[c.axis.index()]) = (c.from, c.to);
    (lo, hi)
}

/// A round hole along `axis`: a circle of diameter `d` round `centre` (in the axis's profile
/// coordinates, as an [`Extrusion`]'s outline), from `from` to `to` along the axis. A through hole
/// runs from 0 to the box's size; a blind one opens on one of the box's faces.
#[derive(Debug, Clone, PartialEq)]
pub struct CombinedHole {
    /// The axis it is drilled along.
    pub axis: Axis,
    /// Its centre across the axis.
    pub centre: [f64; 2],
    /// Its diameter.
    pub d: f64,
    /// Where it starts along the axis.
    pub from: f64,
    /// Where it ends along the axis.
    pub to: f64,
    /// The depth of a 45° chamfer on its mouth at its low and at its high end along the axis, where
    /// it opens on the box's face (mesh2cad's `hole_<n>_chamfer`); 0 for none.
    pub chamfer: [f64; 2],
    /// The depth of a 45° taper under a blind hole's floor, narrowing it to a flat floor
    /// `taper` less in radius (mesh2cad's `chamfer_in`); 0 for none.
    pub taper: f64,
    /// Where a chamfer's mouth opens on a face inside the box (a countersink in a plate below a
    /// taller part's top), at the low and the high end along the axis; `None` on the box's face.
    pub mouth: [Option<f64>; 2],
}

/// In an outline sketched with arc sides the curves are numbered per kind: straight lines l1..
/// and arcs a1.. (`polygon_sketch_arcs`), so side `i`'s curve id is not always `l<i+1>`.
fn side_curve(arcs: &[Option<ArcSide>], i: usize) -> String {
    let mut n_lines = 0;
    let mut n_arcs = 0;
    for j in 0..=i {
        if arcs.get(j).is_some_and(Option::is_some) {
            n_arcs += 1;
        } else {
            n_lines += 1;
        }
    }
    if arcs.get(i).is_some_and(Option::is_some) { format!("a{n_arcs}") } else { format!("l{n_lines}") }
}

/// The sketch curve ids of the extrusion's loops, the outline's first and then each opening's,
/// per side: lines `l<n>` and arcs `a<n>` numbered per kind across the loops in drawing order, as
/// the outline's sketch draws them.
fn loop_curve_ids(e: &Extrusion) -> Vec<Vec<String>> {
    let (mut lines, mut arcs) = (0, 0);
    let rings = std::iter::once((&e.outline, e.arcs.as_slice()))
        .chain(e.cutouts.iter().enumerate().map(|(k, c)| (c, e.cutout_arcs.get(k).map_or(&[][..], Vec::as_slice))));
    rings
        .map(|(corners, side_arcs)| {
            (0..corners.len())
                .map(|i| {
                    if side_arcs.get(i).is_some_and(Option::is_some) {
                        arcs += 1;
                        format!("a{arcs}")
                    } else {
                        lines += 1;
                        format!("l{lines}")
                    }
                })
                .collect()
        })
        .collect()
}

/// The volume a 45° chamfer `c` deep takes from the mouth of a round hole of radius `r`: the cone
/// from radius `r + c` down to `r`, less the hole's own cylinder there.
pub(crate) fn chamfer_volume(r: f64, c: f64) -> f64 {
    std::f64::consts::PI * c * c * (r + c / 3.0)
}

/// The volume a 45° taper `c` deep takes under the floor of a blind round hole of radius `r`: the
/// cone from radius `r` in to `r - c`.
pub(crate) fn taper_volume(r: f64, c: f64) -> f64 {
    std::f64::consts::PI * c / 3.0 * (r * r + r * (r - c) + (r - c) * (r - c))
}

/// How far along the unit direction `v` a band of half-width `w` round the line through the
/// origin first meets the segment `p`–`q` ahead of the origin (more than `tol` on): the least
/// distance along `v` of the segment's part within the band. `None` when that part lies wholly
/// behind (or at) the origin or the segment misses the band.
fn band_entry(p: [f64; 2], q: [f64; 2], v: [f64; 2], w: f64, tol: f64) -> Option<f64> {
    let along = |x: [f64; 2]| x[0] * v[0] + x[1] * v[1];
    let across = |x: [f64; 2]| x[1] * v[0] - x[0] * v[1];
    let (sp, sq, up, uq) = (along(p), along(q), across(p), across(q));
    // The part of the segment, as fractions from p to q, with |across| <= w.
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let du = uq - up;
    if du.abs() < 1e-15 {
        if up.abs() > w {
            return None;
        }
    } else {
        let (ta, tb) = ((-w - up) / du, (w - up) / du);
        t0 = t0.max(ta.min(tb));
        t1 = t1.min(ta.max(tb));
        if t0 > t1 {
            return None;
        }
    }
    let (s0, s1) = (sp + t0 * (sq - sp), sp + t1 * (sq - sp));
    (s0.max(s1) > tol).then(|| s0.min(s1).max(tol * (1.0 + 1e-9)))
}

/// Where the material across a cut can change: the rings along its axis, and the lines (profile
/// coordinate, value) through the corners of the rings across it.
type MaterialBreaks = (Vec<Vec<[f64; 2]>>, Vec<(usize, f64)>);

/// An extrusion's axis, its outline and its openings, their arc sides traced.
type TracedRings = (Axis, Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>);

/// Whether `p` lies inside the ring (even-odd).
fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

/// How near a cut's original corner two of its written sides may cross (see [`simple_ring`]), in
/// mm: the pushed corners are snapped to the micrometre, and a neighbouring corner moved on along
/// its side tilts a side through the pinch by a few hundredths.
const PINCH: f64 = CUT_TAB / 10.0;

/// How far a cut's side that runs along its outline's boundary is pushed out (see [`tabbed`]), in mm.
const CUT_TAB: f64 = 1.0;

/// The cut's outline `cut` with every side that runs along a straight side of the outline `e`
/// extruded along the same axis pushed out by [`CUT_TAB`]: the side `a → b` becomes
/// `a → a' → b' → b`, a tab outside the part, where nothing is left to cut. A cut whose wall lies
/// in the part's own wall leaves SolidCraft's boolean two coincident faces, which it either
/// refuses or keeps as a sliver; with the tab the cut's wall runs outside the part. A tab that
/// would reach back into the outline (a notch beside the side) is left out, and that side stays.
#[allow(clippy::many_single_char_names)] // a, b, p, q, d, u as in the geometry
fn tabbed(cut: &[[f64; 2]], e: &Extrusion, tol: f64) -> Vec<[f64; 2]> {
    let ring = e.traced_outline();
    let n = e.outline.len();
    let on_side = |a: [f64; 2], b: [f64; 2]| {
        (0..n).any(|j| {
            if e.arcs.get(j).copied().flatten().is_some() {
                return false;
            }
            let (p, q) = (e.outline[j], e.outline[(j + 1) % n]);
            let d = [q[0] - p[0], q[1] - p[1]];
            let len = d[0].hypot(d[1]);
            if len <= tol {
                return false;
            }
            let u = [d[0] / len, d[1] / len];
            // Both ends on the side (across it within `tol`, along it inside it), running the
            // same way: the cut lies on the part's side of it.
            let along = |x: [f64; 2]| (x[0] - p[0]) * u[0] + (x[1] - p[1]) * u[1];
            let across = |x: [f64; 2]| ((x[1] - p[1]) * u[0] - (x[0] - p[0]) * u[1]).abs();
            let same_way = (b[0] - a[0]) * u[0] + (b[1] - a[1]) * u[1] > tol;
            same_way && [a, b].iter().all(|&x| across(x) <= tol && along(x) >= -tol && along(x) <= len + tol)
        })
    };
    let mut out = Vec::with_capacity(cut.len());
    let m = cut.len();
    for i in 0..m {
        let (a, b) = (cut[i], cut[(i + 1) % m]);
        out.push(a);
        if !on_side(a, b) {
            continue;
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        // Outwards: the right of a counter-clockwise ring's side.
        let w = [d[1] / len * CUT_TAB, -d[0] / len * CUT_TAB];
        let (a2, b2) = ([a[0] + w[0], a[1] + w[1]].map(snap_mm), [b[0] + w[0], b[1] + w[1]].map(snap_mm));
        if tab_clear(&ring, a, b, a2, tol) {
            out.push(a2);
            out.push(b2);
        }
    }
    pushed_off_arcs(out, e, &ring, tol)
}

/// The point [`CUT_TAB`] from `v` on the far side of `v → to`, seen from `x`: half a right angle past it.
fn turned_away(v: [f64; 2], x: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    let unit = |p: [f64; 2]| {
        let (d, e) = (p[0] - v[0], p[1] - v[1]);
        let len = d.hypot(e).max(f64::MIN_POSITIVE);
        [d / len, e / len]
    };
    let (u, w) = (unit(to), unit(x));
    let side = if u[0] * w[1] - u[1] * w[0] > 0.0 { 1.0 } else { -1.0 };
    let half = std::f64::consts::FRAC_1_SQRT_2 * CUT_TAB;
    [v[0] + (u[0] + side * u[1]) * half, v[1] + (u[1] - side * u[0]) * half]
}

/// The cut's outline `cut` with every corner on the part's boundary whose two sides both run on
/// out of the part beyond it pushed out along them by [`CUT_TAB`]: the corner `v` between `a`
/// and `b` becomes `v' → v''` on the sides' lines extended. `on` tells whether a corner lies on
/// the part's boundary, `empty` whether a point (profile coordinates) holds no material all
/// through the cut's depth: the box's side, or a wall of another outline where the material ends
/// within the cut's depth (a recess through a tab whose tip touches the tab's side). The wedge
/// added lies where nothing is left to cut; SolidCraft's boolean cannot imprint a cut's corner
/// that lies on the part's own edge or face.
#[allow(clippy::many_single_char_names)] // a, b, v as in the geometry
fn pushed_off_corners(
    cut: &[[f64; 2]],
    on: impl Fn([f64; 2]) -> bool,
    empty: impl Fn([f64; 2]) -> bool,
    region: impl Fn(&[[f64; 2]]) -> bool,
    tol: f64,
) -> Vec<[f64; 2]> {
    let m = cut.len();
    let mut out = Vec::with_capacity(m + 4);
    for i in 0..m {
        let (a, v, b) = (cut[(i + m - 1) % m], cut[i], cut[(i + 1) % m]);
        let away = |from: [f64; 2]| {
            let d = [v[0] - from[0], v[1] - from[1]];
            let len = d[0].hypot(d[1]);
            (len > tol).then(|| [v[0] + d[0] / len * CUT_TAB, v[1] + d[1] / len * CUT_TAB])
        };
        // Whether the triangle `v, x, y` holds no material: sampled on a grid of quarters, short
        // of `v` itself and of whichever of `v → x` and `v → y` are the cut's own sides.
        let clear_both = |x: [f64; 2], y: [f64; 2], own_x: bool, own_y: bool| {
            (0..=4).all(|i| {
                (0..=4 - i).all(|j| {
                    let (s, t) = (f64::from(i) / 4.0, f64::from(j) / 4.0);
                    (i == 0 && (j == 0 || own_y))
                        || (j == 0 && own_x)
                        || empty([v[0] + (x[0] - v[0]) * s + (y[0] - v[0]) * t, v[1] + (x[1] - v[1]) * s + (y[1] - v[1]) * t])
                })
            }) && region(&[v, x, y])
        };
        let clear = |x: [f64; 2], y: [f64; 2], own_side: bool| clear_both(x, y, false, own_side);
        // The moved corner `x`, on the side from `from` run on past `v`, snapped to the grid.
        // Snapping takes it off that side's line, which would then pass `v`, on the part's edge,
        // a hair's breadth away, which SolidCraft 0.80's boolean cannot close (the nylock spacer
        // tool): `v` stays then. Bending the side by that hair there leaves a fin between it and a wall it
        // meets at a flat angle, where the wall is rounded a hair further out, so from `v` it turns well
        // away from the wall, beyond the other corner `to`, if nothing is there.
        let onto_grid = |x: [f64; 2], from: [f64; 2], to: [f64; 2]| {
            let y = x.map(snap_mm);
            let off =
                ((v[0] - from[0]) * (y[1] - from[1]) - (v[1] - from[1]) * (y[0] - from[0])).abs() / (y[0] - from[0]).hypot(y[1] - from[1]);
            if off <= 1e-9 {
                return vec![y];
            }
            let turned = turned_away(v, x, to).map(snap_mm);
            vec![v, if clear(turned, to, true) { turned } else { y }]
        };
        // A corner the sides run straight through is none.
        let (va, vb) = ([v[0] - a[0], v[1] - a[1]], [b[0] - v[0], b[1] - v[1]]);
        let straight = (va[0] * vb[1] - va[1] * vb[0]).abs() <= 1e-9 * va[0].hypot(va[1]) * vb[0].hypot(vb[1]);
        if straight || !on(v) {
            out.push(v);
            continue;
        }
        match (away(a), away(b)) {
            // Both sides run on out of the part: the wedge `v, p, q`. Two pushed corners closer
            // than the tolerance (an acute tip) would be one point: the corner stays where it is
            // (Codex review of #275).
            (Some(p), Some(q)) if (p[0] - q[0]).hypot(p[1] - q[1]) > tol && clear(p, q, false) => {
                out.push(p.map(snap_mm));
                out.push(q.map(snap_mm));
            }
            // Only the side from `b` runs on out of the part (the other one runs back into
            // it): `v` moves on along it, and `a` reaches it across the triangle `v, q, a`.
            (_, Some(q)) if clear(q, a, true) => out.extend(onto_grid(q, b, a).into_iter().rev()),
            // The same with the sides swapped.
            (Some(p), _) if clear(p, b, true) => out.extend(onto_grid(p, a, b)),
            // A corner turning back into the cut (its sides running on along the part's faces,
            // as round a tab's corner): the notch `a, v, b` holds nothing, so the cut takes it
            // and the corner goes.
            _ if va[0] * vb[1] - va[1] * vb[0] < 0.0 && clear_both(a, b, true, true) => {}
            _ => out.push(v),
        }
    }
    out
}

/// Whether `poly` holds nothing (`empty`) about the `lines` where the material across the cut
/// may change, `(coordinate, value)`: probed just either side of each line where it runs inside,
/// and inside every cell of the lines' grid that `poly` overlaps.
fn lines_clear(poly: &[[f64; 2]], lines: &[(usize, f64)], tol: f64, empty: &dyn Fn([f64; 2]) -> bool) -> bool {
    let (lo, hi) = (0..2).fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(mut lo, mut hi), i| {
        for p in poly {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
        (lo, hi)
    });
    // Probed along the stretches where each line runs inside the region, so a short
    // stretch near a tip is probed too (Codex review of #300).
    lines.iter().all(|&(i, c)| {
        if c <= lo[i] + tol || c >= hi[i] - tol {
            return true;
        }
        [c - tol / 2.0, c + tol / 2.0].iter().all(|&w| {
            line_spans(poly, i, w).iter().all(|&(s0, s1)| {
                (1..16).all(|j| {
                    let mut p = [0.0; 2];
                    p[i] = w;
                    p[1 - i] = s0 + (s1 - s0) * f64::from(j) / 16.0;
                    empty(p)
                })
            })
        })
    }) && {
        // Seen along the cut's axis the outlines across it hold material in rectangles
        // between these lines (where two thin bands cross, no probe along either line
        // need meet it, Codex review of #300): every cell of the lines' grid that the
        // region overlaps is probed inside the overlap.
        let grid = |i: usize| {
            let mut at: Vec<f64> = lines.iter().filter(|l| l.0 == i && l.1 > lo[i] && l.1 < hi[i]).map(|l| l.1).collect();
            at.extend([lo[i], hi[i]]);
            at.sort_by(f64::total_cmp);
            at.dedup_by(|b, a| *b - *a <= tol / 4.0);
            at
        };
        let (xs, ys) = (grid(0), grid(1));
        xs.windows(2).all(|x| {
            ys.windows(2).all(|y| {
                let piece = clip_to_rect(poly, [x[0], y[0]], [x[1], y[1]]);
                if piece.len() < 3 {
                    return true;
                }
                let k = piece.len() as f64;
                let mid = piece.iter().fold([0.0; 2], |m, q| [m[0] + q[0] / k, m[1] + q[1] / k]);
                empty(mid) && piece.iter().all(|q| empty([f64::midpoint(mid[0], q[0]), f64::midpoint(mid[1], q[1])]))
            })
        })
    }
}

/// `poly` clipped to the rectangle `lo`..`hi` (Sutherland–Hodgman): the corners of the part of
/// it inside, empty or degenerate when they hardly overlap.
fn clip_to_rect(poly: &[[f64; 2]], lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
    let mut out = poly.to_vec();
    for (axis, bound, keep_below) in [(0, lo[0], false), (0, hi[0], true), (1, lo[1], false), (1, hi[1], true)] {
        let kept = |p: [f64; 2]| if keep_below { p[axis] <= bound } else { p[axis] >= bound };
        let input = std::mem::take(&mut out);
        let n = input.len();
        for j in 0..n {
            let (from, to) = (input[j], input[(j + 1) % n]);
            if kept(from) != kept(to) {
                let t = (bound - from[axis]) / (to[axis] - from[axis]);
                out.push([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t]);
            }
            if kept(to) {
                out.push(to);
            }
        }
    }
    let area: f64 = (0..out.len())
        .map(|j| {
            let (a, b) = (out[j], out[(j + 1) % out.len()]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.0;
    if area.abs() <= 1e-12 { Vec::new() } else { out }
}

/// The stretches where the line `p[i] = w` runs inside `poly`, as ranges of the other coordinate.
#[allow(clippy::many_single_char_names)] // a, b, i, k, n, o, w as in the geometry
fn line_spans(poly: &[[f64; 2]], i: usize, w: f64) -> Vec<(f64, f64)> {
    let o = 1 - i;
    let n = poly.len();
    let mut at: Vec<f64> = (0..n)
        .filter_map(|k| {
            let (a, b) = (poly[k], poly[(k + 1) % n]);
            ((a[i] > w) != (b[i] > w)).then(|| a[o] + (w - a[i]) * (b[o] - a[o]) / (b[i] - a[i]))
        })
        .collect();
    at.sort_by(f64::total_cmp);
    at.as_chunks::<2>().0.iter().map(|&[s0, s1]| (s0, s1)).collect()
}

/// Whether the segment `p`–`q` runs through the inside of `poly`, off its boundary (farther than
/// `tol` from every side): split where it meets the boundary, some piece's midpoint lies inside.
#[allow(clippy::many_single_char_names)] // p, q, d, e, t, u as in the geometry
fn enters_region(p: [f64; 2], q: [f64; 2], poly: &[[f64; 2]], tol: f64) -> bool {
    let n = poly.len();
    let d = [q[0] - p[0], q[1] - p[1]];
    let mut ts = vec![0.0, 1.0];
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() <= f64::EPSILON * (d[0].hypot(d[1]) * e[0].hypot(e[1])).max(1.0) {
            continue;
        }
        let w = [a[0] - p[0], a[1] - p[1]];
        let t = (w[0] * e[1] - w[1] * e[0]) / den;
        let u = (w[0] * d[1] - w[1] * d[0]) / den;
        if (0.0..=1.0).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
            ts.push(t);
        }
    }
    ts.sort_by(f64::total_cmp);
    ts.windows(2).any(|w| {
        let t = f64::midpoint(w[0], w[1]);
        let x = [p[0] + d[0] * t, p[1] + d[1] * t];
        inside(poly, x) && (0..n).all(|i| crate::combined::silhouette::segment_distance(x, poly[i], poly[(i + 1) % n]) > tol)
    })
}

/// [`simple_ring`] for the combined recogniser's tests.
#[cfg(test)]
#[must_use]
pub(crate) fn simple_ring_for_test(ring: &[[f64; 2]], pinches: &[[f64; 2]]) -> bool {
    simple_ring(ring, pinches, 1e-6)
}

/// Whether the ring is simple but for `pinches`: no two of its sides meet anywhere but at their
/// shared corner, except where two cross within `tol` of one of the `pinches`. A corner pushed
/// out along both its sides (see [`pushed_off_corners`]) leaves the sides crossing at the corner
/// itself, a wedge pinched on at its tip, which SolidCraft builds; anything else crossing is a
/// broken profile.
#[allow(clippy::many_single_char_names)] // a, b, c, d, p, q as in the geometry
fn simple_ring(ring: &[[f64; 2]], pinches: &[[f64; 2]], tol: f64) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let at_pinch = |p: [f64; 2]| pinches.iter().any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) <= tol);
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    // Where the sides `a → b` and `c → d` meet, if they do (a touch counts, at the touching end).
    let meet = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| -> Option<[f64; 2]> {
        let (d1, d2, d3, d4) = (cross(c, d, a), cross(c, d, b), cross(a, b, c), cross(a, b, d));
        let within = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
            r[0] >= p[0].min(q[0]) && r[0] <= p[0].max(q[0]) && r[1] >= p[1].min(q[1]) && r[1] <= p[1].max(q[1])
        };
        if (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0) && d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && d4 != 0.0 {
            let t = d1 / (d1 - d2);
            return Some([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
        [(d1, c, d, a), (d2, c, d, b), (d3, a, b, c), (d4, a, b, d)]
            .into_iter()
            .find(|&(x, p, q, r)| x == 0.0 && within(p, q, r))
            .map(|x| x.3)
    };
    let folds = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], e: [f64; 2]| {
        // The sides `a → b` and `c → d` share a corner; `e` the far end of the second: whether
        // the second runs back along the first.
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
        cross(a, b, e).abs() <= 1e-12 * (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-300) && u[0] * v[0] + u[1] * v[1] < 0.0
    };
    (0..n).all(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        (i + 1..n).all(|j| {
            let (c, d) = (ring[j], ring[(j + 1) % n]);
            if j == i + 1 {
                return !folds(a, b, c, d, d);
            }
            if (j + 1) % n == i {
                return !folds(c, d, a, b, b);
            }
            meet(a, b, c, d).is_none_or(at_pinch)
        })
    })
}

/// The cut's outline `cut` with every run of two or more corners on one arc side of the
/// outline `e` (the chords of a round rim or hollow the cut runs along) pushed out of the part radially by
/// [`CUT_TAB`]: the run `a … b` becomes `a → a' … b' → b`, or, when every corner lies on a rim,
/// the ring pushed out whole. SolidCraft's boolean cannot imprint chords whose corners lie on
/// the part's arc (a vertex gap it cannot certify), and a corner rounded a hair
/// into the part leaves a fin standing there; pushed out, the cut's wall runs outside the
/// part. A run whose pushed corners would land in the outline (`ring`, traced) stays.
fn pushed_off_arcs(cut: Vec<[f64; 2]>, e: &Extrusion, ring: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    let mut out = pushed_runs(cut, e, ring, tol);
    // Two corners pushed onto one point (a chord shorter than the snap) are one.
    out.dedup_by(|b, a| (a[0] - b[0]).hypot(a[1] - b[1]) <= tol);
    while out.len() > 3 && out.first().zip(out.last()).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) <= tol) {
        out.pop();
    }
    out
}

/// Where the segment `p → q` meets the segment `a → b`, as the fraction of the way from `p` to
/// `q`; `None` when they are parallel or miss.
#[allow(clippy::many_single_char_names)] // the segments' ends and the solution, as in the formula
fn segment_cut(p: [f64; 2], q: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let (d, e) = ([q[0] - p[0], q[1] - p[1]], [b[0] - a[0], b[1] - a[1]]);
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 1e-15 {
        return None;
    }
    let f = [a[0] - p[0], a[1] - p[1]];
    let (t, u) = ((f[0] * e[1] - f[1] * e[0]) / den, (f[0] * d[1] - f[1] * d[0]) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// [`pushed_off_arcs`] before its coincident corners are merged.
#[allow(clippy::many_single_char_names)] // the cut's corners as in the geometry
fn pushed_runs(cut: Vec<[f64; 2]>, e: &Extrusion, ring: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    let arcs: Vec<ArcSide> = e.arcs.iter().copied().flatten().collect();
    let m = cut.len();
    if arcs.is_empty() || m < 3 {
        return cut;
    }
    let on = |p: [f64; 2]| arcs.iter().position(|a| ((p[0] - a.centre[0]).hypot(p[1] - a.centre[1]) - a.r).abs() <= tol);
    let at: Vec<Option<usize>> = cut.iter().map(|&p| on(p)).collect();
    let push = |p: [f64; 2], a: &ArcSide| {
        let (dx, dy) = (p[0] - a.centre[0], p[1] - a.centre[1]);
        // Out of a hollow is towards its centre.
        let by = if a.cw { -CUT_TAB.min(a.r / 2.0) } else { CUT_TAB } / dx.hypot(dy);
        [p[0] + dx * by, p[1] + dy * by].map(snap_mm)
    };
    // The tab a run adds, `run` on the arc pushed out to `pushed`, must take nothing but the
    // sliver between the arc and its chords: every pushed corner outside the outline, no side of
    // the outline across the tab's outer chain or its radial ends (past where they leave the
    // arc), and no corner of the outline in the tab but the arc's own.
    let clear = |run: &[[f64; 2]], pushed: &[[f64; 2]], a: &ArcSide, closed: bool| {
        let on_arc = |p: [f64; 2]| ((p[0] - a.centre[0]).hypot(p[1] - a.centre[1]) - a.r).abs() <= tol;
        let n = ring.len();
        let edges = || (0..n).map(|i| (ring[i], ring[(i + 1) % n]));
        let crosses = |p: [f64; 2], q: [f64; 2]| edges().any(|(r0, r1)| segment_cut(p, q, r0, r1).is_some());
        // A hollow is traced by chords, which lie in it: the tab's radial ends pass the one they start under.
        let own = |r0: [f64; 2], r1: [f64; 2], t: f64| a.cw && t < 0.01 && on_arc(r0) && on_arc(r1);
        let leaves =
            |p: [f64; 2], q: [f64; 2]| !edges().any(|(r0, r1)| segment_cut(p, q, r0, r1).is_some_and(|t| t > 1e-6 && !own(r0, r1, t)));
        let k = pushed.len();
        let chain = if closed { k } else { k - 1 };
        let mut tab: Vec<[f64; 2]> = run.to_vec();
        tab.extend(pushed.iter().rev());
        pushed.iter().all(|&p| !inside(ring, p))
            && (0..chain).all(|i| !crosses(pushed[i], pushed[(i + 1) % k]))
            && (closed || (leaves(run[0], pushed[0]) && leaves(run[k - 1], pushed[k - 1])))
            && (closed || ring.iter().all(|&p| on_arc(p) || !inside(&tab, p)))
    };
    if at.iter().all(|k| k.is_some() && *k == at[0]) {
        let a = &arcs[at[0].unwrap_or(0)];
        // Only a cut round a round rim is pushed out whole: one whose corners lie on part of the
        // rim has a closing wall across the inside, which must stay where it is.
        if a.cw || !inside(&cut, a.centre) {
            return cut;
        }
        let out: Vec<[f64; 2]> = cut.iter().map(|&p| push(p, a)).collect();
        return if clear(&cut, &out, a, true) { out } else { cut };
    }
    // Start just after a corner that is not on an arc (or ends a run), so no run wraps round.
    let Some(start) = (0..m).find(|&i| at[i].is_none() || at[(i + 1) % m] != at[i]) else { return cut };
    let mut out = Vec::with_capacity(m);
    let mut changed = false;
    let mut i = 0;
    while i < m {
        let k = (start + 1 + i) % m;
        let mut len = 1;
        while at[k].is_some() && i + len < m && at[(k + len) % m] == at[k] {
            len += 1;
        }
        let run: Vec<[f64; 2]> = (0..len).map(|j| cut[(k + j) % m]).collect();
        if len >= 2 {
            let a = &arcs[at[k].unwrap_or(0)];
            let pushed: Vec<[f64; 2]> = run.iter().map(|&p| push(p, a)).collect();
            if clear(&run, &pushed, a, false) {
                out.push(run[0]);
                out.extend(pushed);
                out.push(run[len - 1]);
                changed = true;
                i += len;
                continue;
            }
        }
        out.extend(run);
        i += len;
    }
    // Unchanged, it starts where it did.
    if changed { out } else { cut }
}

/// Whether the tab `a → a2 → b2 → b` stays clear of the outline `ring`: no side of the ring
/// reaches into it, its boundary included, further out than `tol` from `a → b` (where the ring
/// runs along it). A side that only touches the tab's ends counts too: the tab is left out rather
/// than risk cutting material beside it.
#[allow(clippy::many_single_char_names)] // a, b, d, u, p, q as in the geometry
fn tab_clear(ring: &[[f64; 2]], a: [f64; 2], b: [f64; 2], a2: [f64; 2], tol: f64) -> bool {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    let u = [d[0] / len, d[1] / len];
    let out = [u[1], -u[0]];
    let depth = (a2[0] - a[0]) * out[0] + (a2[1] - a[1]) * out[1];
    // In the tab's own frame: `s` along `a → b`, `t` outwards from it.
    let frame = |x: [f64; 2]| {
        let v = [x[0] - a[0], x[1] - a[1]];
        [v[0] * u[0] + v[1] * u[1], v[0] * out[0] + v[1] * out[1]]
    };
    // Liang–Barsky: whether the side `p → q` keeps any piece in the closed box
    // 0 ≤ s ≤ len, tol < t ≤ depth.
    let reaches = |p: [f64; 2], q: [f64; 2]| {
        let (p, q) = (frame(p), frame(q));
        let dv = [q[0] - p[0], q[1] - p[1]];
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for (k, min, max) in [(0, 0.0, len), (1, tol, depth)] {
            if dv[k].abs() < 1e-15 {
                if p[k] < min || p[k] > max {
                    return false;
                }
                continue;
            }
            let (t1, t2) = ((min - p[k]) / dv[k], (max - p[k]) / dv[k]);
            lo = lo.max(t1.min(t2));
            hi = hi.min(t1.max(t2));
        }
        // A strict overlap past `t = tol`: a side ending exactly on that line runs along `a → b`.
        lo <= hi && {
            let mid = f64::midpoint(lo, hi);
            p[1] + dv[1] * mid > tol || p[1] + dv[1] * hi > tol
        }
    };
    let k = ring.len();
    !(0..k).any(|i| reaches(ring[i], ring[(i + 1) % k]))
}

/// Corners of the polygon a circle's volume is taken with: as large as the circle, so where the
/// part is as deep all over the hole the volume is exact.
const CIRCLE_CORNERS: u32 = 256;

impl CombinedHole {
    /// Whether it runs right through the part along its axis.
    #[must_use]
    pub fn through(&self, size: [f64; 3]) -> bool {
        self.from <= 0.0 && self.to >= size[self.axis.index()]
    }

    /// Its circle as a counter-clockwise polygon of the circle's area.
    fn ring(&self) -> Vec<[f64; 2]> {
        let n = f64::from(CIRCLE_CORNERS);
        let step = std::f64::consts::TAU / n;
        let r = self.d / 2.0 * (step / step.sin()).sqrt();
        (0..CIRCLE_CORNERS).map(|i| f64::from(i) * step).map(|t| [self.centre[0] + r * t.cos(), self.centre[1] + r * t.sin()]).collect()
    }
}

/// A round or a 45° chamfer on some of a combined part's edges at the top (`z = size[2]`) or the
/// bottom (`z = 0`) — the Z outline's sides there (roadmap 8.4): `r` is the radius (or the
/// chamfer's leg), the same on every carried side; `carried[i]` tells whether the side from
/// corner `i` to corner `i + 1` carries it. Carried sides never share a corner unless every side
/// is carried; then the corners are either all sharp (mitres) or all rounded with radius `r`
/// (sphere octant blends).
#[derive(Debug, Clone, PartialEq)]
pub struct TopEdge {
    /// The radius (a round) or the horizontal leg (a chamfer).
    pub r: f64,
    /// A chamfer's angle from the face in degrees (`Some`), else a round (`None`, roadmap 8.4).
    pub chamfer: Option<f64>,
    /// Per side of the Z outline, from corner `i` to corner `i + 1`.
    pub carried: Vec<bool>,
    /// Per opening of the Z outline, per side (from its corner `i` to `i + 1`): the window's rim
    /// edges the band runs round too; empty when no opening's edge is carried.
    pub cutout_carried: Vec<Vec<bool>>,
    /// The loops of Z cuts opening on the face the band runs round too (a chamfered pocket, the
    /// islands standing in it): the cut's index in [`CombinedSpec::cuts`], the loop's (0 its
    /// outline, from 1 its islands) and, per side of the loop (from corner `i` to `i + 1`),
    /// whether it carries the band; empty when no cut's loop is carried.
    pub cut_carried: Vec<(usize, usize, Vec<bool>)>,
    /// The length of carried edges a cut opening on the face takes away (a notch under the
    /// edge): the cut removes the strip's wedge there, so the treatment's volume leaves it out.
    pub cut_away: f64,
}

/// The intersection of two or three outlines (or one, with cuts or holes), each extruded along its
/// own axis across the part's bounding box, less straight blind cuts and round holes; an axis whose
/// outline would be the box's side has none.
#[derive(Debug, Clone, PartialEq)]
pub struct CombinedSpec {
    /// The bounding box's size along X, Y and Z.
    pub size: [f64; 3],
    /// The outlines, at most one per axis, in the order Z, X, Y.
    pub extrusions: Vec<Extrusion>,
    /// The cuts, none overlapping another.
    pub cuts: Vec<Cut>,
    /// Curved removal volumes the straight cuts cannot make — a spherical bowl, say (roadmap
    /// 11.3, RM-033): its fitted surface and the volume it takes out.
    pub curved_cuts: Vec<CurvedCut>,
    /// The round holes, by axis and position.
    pub holes: Vec<CombinedHole>,
    /// A round or 45° chamfer on some of the top edges (the Z outline's sides at the top),
    /// if any (roadmap 8.4).
    pub top_edge: Option<TopEdge>,
    /// A round or 45° chamfer on some of the bottom edges (the Z outline's sides at `z = 0`),
    /// if any (roadmap 8.4).
    pub bottom_edge: Option<TopEdge>,
    /// Rounds or 45° chamfers on mid-height step edges (horizontal edges of the sharp part at
    /// 0 < z < size\[2]), if any (roadmap 8.4).
    pub step_edges: Vec<StepEdge>,
    /// Treatments on the cuts' floor (or ceiling) rims, if any (roadmap 11.3).
    pub cut_edges: Vec<CutEdge>,
}

/// A curved removal volume: the fitted surface (spherical for now) and the piece's volume, so
/// the volume gate can take it out exactly.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvedCut {
    /// The fitted kinematic surface.
    pub surface: crate::kinematic::KinematicSurface,
    /// The volume the removal takes out, in mm³.
    pub volume: f64,
}

/// A round or 45° chamfer on a mid-height step edge of a combined part (roadmap 8.4): a horizontal
/// edge of the sharp part at level `z` (0 < z < size\[2]) running along `axis` (X or Y) at the plan
/// coordinate `at` (y for an X edge, x for a Y edge), from `from` to `to` along the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct StepEdge {
    /// The edge's direction: X or Y.
    pub axis: Axis,
    /// The step's level along Z.
    pub z: f64,
    /// The constant plan coordinate: y for an X edge, x for a Y edge.
    pub at: f64,
    /// Where the treatment starts and ends along the edge.
    pub from: f64,
    /// Where the treatment ends along the edge.
    pub to: f64,
    /// The radius (a round) or the leg (a 45° chamfer).
    pub r: f64,
    /// Whether it is a 45° chamfer (else a round).
    pub chamfer: bool,
    /// Whether the corner is concave: a round there adds material to the sharp part (a chamfer
    /// never is concave).
    pub concave: bool,
    /// The wall's side face: the extrusion's index in [`CombinedSpec::extrusions`] and the
    /// outline's side, naming the edge as `F<wall>:side:l<i>|F<floor>:side:l<j>` in the design.
    pub wall: (usize, usize),
    /// The floor's side face, as `wall`.
    pub floor: (usize, usize),
    /// Whether a sphere-octant corner blend continues the round past each end (the `from` end,
    /// the `to` end) where the edge turns a plan corner (roadmap 9.3); only rounds blend.
    pub blends: [bool; 2],
}

/// A round or 45° chamfer along the whole rim where a cut's floor (or its ceiling, a bridge
/// over the cut) meets its walls (roadmap 11.3, the 8.4 remainder): carried as one fillet or
/// chamfer of the rim's edges, picked by its sides' midpoints.
#[derive(Debug, Clone, PartialEq)]
pub struct CutEdge {
    /// The cut whose wall carries the treatment.
    pub cut: usize,
    /// The treated edge's level along Z (its floor's rim, or a step the wall meets).
    pub z: f64,
    /// The radius (a round) or the leg (a 45° chamfer).
    pub r: f64,
    /// Whether it is a 45° chamfer (else a round).
    pub chamfer: bool,
    /// Whether the corner is concave: the treatment there adds material to the sharp part.
    pub concave: bool,
}

/// How a part's cuts are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CutStyle {
    /// Runs of short sides on one circle as arcs and slots (roadmap 5.5), not as the sides they are.
    pub arcs: bool,
    /// A cut open on the far face only hangs from that face, so that its length is its depth. Not under
    /// fillets and chamfers of the finished part: one on an edge the cut makes with another wall loses it
    /// when the floor moves with the face.
    pub hang: bool,
}

impl Default for CutStyle {
    fn default() -> Self {
        Self { arcs: true, hang: true }
    }
}

impl CombinedSpec {
    /// The outline along `axis`, if the part has one.
    #[must_use]
    pub fn outline(&self, axis: Axis) -> Option<&[[f64; 2]]> {
        self.extrusions.iter().find(|e| e.axis == axis).map(|e| e.outline.as_slice())
    }

    /// What a top or bottom edge treatment `t` (roadmap 8.4) takes out of the sharp part: its
    /// strips and corner blends along the Z outline, round the windows' rims and round the
    /// pockets' rims and islands, less the wedges the cuts already took under the edge.
    fn edge_volume(&self, t: Option<&TopEdge>) -> f64 {
        t.zip(self.extrusions.iter().find(|e| e.axis == Axis::Z)).map_or(0.0, |(t, z)| {
            let rims: f64 = t
                .cutout_carried
                .iter()
                .enumerate()
                .filter(|(_, c)| c.iter().any(|&c| c))
                .map(|(k, c)| {
                    // The rim read with the material on its left, its sides reversed.
                    let ring = crate::combined::edges::material_ring(z, k);
                    let m = c.len();
                    let rev: Vec<bool> = (0..m).map(|i| c[(2 * m - 2 - i) % m]).collect();
                    crate::combined::edges::edge_removed(t.r, t.chamfer, &ring, &rev)
                })
                .sum();
            let pockets: f64 = t
                .cut_carried
                .iter()
                .filter_map(|(k, l, c)| self.cuts.get(*k).map(|cut| (cut, *l, c)))
                .map(|(cut, l, c)| {
                    // The loop with the material on its left, a rim's sides reversed.
                    let ring = crate::combined::edges::cut_ring(cut, l);
                    let m = c.len();
                    let sides: Vec<bool> = if l == 0 { (0..m).map(|i| c[(2 * m - 2 - i) % m]).collect() } else { c.clone() };
                    crate::combined::edges::edge_removed(t.r, t.chamfer, &ring, &sides)
                })
                .sum();
            crate::combined::edges::edge_removed(t.r, t.chamfer, z, &t.carried) + rims + pockets
                - crate::combined::edges::strip_section(t.r, t.chamfer) * t.cut_away
        })
    }

    /// The volume of the part, in mm³: what SolidCraft measures once it has rebuilt the design.
    #[must_use]
    pub fn volume(&self) -> f64 {
        // Blind holes are taken out as cuts are; through holes are openings in their axis's
        // outline (where holes along two axes cross, the intersection takes the crossing once).
        let blind: Vec<Cut> = self
            .holes
            .iter()
            .filter(|h| !h.through(self.size))
            .map(|h| Cut { axis: h.axis, outline: h.ring(), from: h.from, to: h.to, islands: Vec::new() })
            .collect();
        // The outline along `axis` and the openings right through the part there.
        let through = |axis: Axis| {
            let mut rings = self.extrusions.iter().find(|e| e.axis == axis).map(Extrusion::rings);
            for h in self.holes.iter().filter(|h| h.axis == axis && h.through(self.size)) {
                let rings = rings.get_or_insert_with(|| vec![self.box_side(axis)]);
                rings.push(h.ring().into_iter().rev().collect());
            }
            rings
        };
        let outlines = |cuts: &[&Cut]| {
            let rings = |axis: Axis| match cuts.iter().find(|c| c.axis == axis) {
                // Along the cut's axis its own outline (it lies within the part's there), less the
                // openings right through the part inside it (not in an island it leaves), which
                // the part has lost already.
                Some(c) => {
                    let mut rings = c.rings();
                    if let Some(part) = through(axis) {
                        rings.extend(
                            part.into_iter()
                                .skip(1)
                                .filter(|r| r.iter().all(|&p| inside(&c.outline, p) && !c.islands.iter().any(|i| inside(i, p)))),
                        );
                    }
                    Some(rings)
                }
                _ => through(axis),
            };
            // Along Y the profile's second coordinate is −Z; the volume takes the outline in (x, z).
            let front: Option<Vec<Vec<[f64; 2]>>> =
                rings(Axis::Y).map(|rs| rs.iter().map(|r| r.iter().map(|p| [p[0], -p[1]]).collect()).collect());
            (rings(Axis::Z), rings(Axis::X), front)
        };
        let (z, x, y) = outlines(&[]);
        let whole = crate::combined::volume::intersection_volume(self.size, z.as_deref(), x.as_deref(), y.as_deref());
        // What the cuts take out of the part together (each along its own axis, over its span).
        let taken = |cuts: &[&Cut]| {
            let (z, x, y) = outlines(cuts);
            let (mut lo, mut hi) = ([0.0; 3], self.size);
            for c in cuts {
                (lo[c.axis.index()], hi[c.axis.index()]) = (c.from, c.to);
            }
            crate::combined::volume::intersection_volume_in(lo, hi, z.as_deref(), x.as_deref(), y.as_deref())
        };
        let cuts: f64 = self.cuts.iter().chain(&blind).map(|c| taken(&[c])).sum();
        // Cuts along two axes may cross: the crossing was taken out twice; three along the three
        // axes meeting in one place were given back once too often (inclusion-exclusion).
        // Blind holes count: a round blind cut becomes one after the cuts are read (Codex review
        // of #275).
        let all: Vec<&Cut> = self.cuts.iter().chain(&blind).collect();
        let crossings = crossings(&all, self.size, &taken);
        let chamfers: f64 = self.holes.iter().flat_map(|h| h.chamfer.map(|c| chamfer_volume(h.d / 2.0, c))).sum();
        let tapers: f64 = self.holes.iter().map(|h| taper_volume(h.d / 2.0, h.taper)).sum();
        // Rounds or 45° chamfers on some top or bottom edges (roadmap 8.4) remove their strips and
        // corner blends from the sharp part.
        let edge = |t: &Option<TopEdge>| self.edge_volume(t.as_ref());
        // A treatment on a mid-height step edge (roadmap 8.4) removes its strip from the sharp
        // part at a convex corner, and a round adds its fillet at a concave one. Where a round
        // turns a plan corner, the sphere-octant blend removes (convex) or adds (concave) the
        // corner cube minus the octant, r^3 (1 - pi/6) — counted once per corner, though two
        // treated edges may share it.
        let mut corners: Vec<[f64; 3]> = Vec::new();
        let mut blends = 0.0;
        for s in &self.step_edges {
            if s.chamfer {
                continue; // a chamfer's corner is a mitre, no blend
            }
            for (k, &b) in s.blends.iter().enumerate() {
                if !b {
                    continue;
                }
                let along = if k == 0 { s.from } else { s.to };
                let corner = if s.axis == Axis::X { [along, s.at, s.z] } else { [s.at, along, s.z] };
                if corners.iter().any(|c| (0..3).all(|i| (c[i] - corner[i]).abs() <= 1e-6)) {
                    continue;
                }
                corners.push(corner);
                let v = s.r * s.r * s.r * (1.0 - std::f64::consts::FRAC_PI_6);
                blends += if s.concave { v } else { -v };
            }
        }
        let steps: f64 = self
            .step_edges
            .iter()
            .map(|s| {
                let per_unit = if s.chamfer { s.r * s.r / 2.0 } else { s.r * s.r * (1.0 - std::f64::consts::FRAC_PI_4) };
                if s.concave && !s.chamfer { per_unit * (s.to - s.from) } else { -per_unit * (s.to - s.from) }
            })
            .sum();
        let curved: f64 = self.curved_cuts.iter().map(|c| c.volume).sum();
        whole - cuts + crossings - chamfers - tapers - edge(&self.top_edge) - edge(&self.bottom_edge) + steps + blends - curved
            + self.cut_rim_volume()
    }

    /// The volume the treatments on the cuts' rims carry (roadmap 11.3): per unit of the rim
    /// loop's length the chamfer's triangle or the round's square-less-quarter-disc, plus per
    /// rim corner the round's cube-less-octant (a chamfer's legs mitre, their overlap counted
    /// twice by the length) — signed by which side of the rim the material lies on.
    fn cut_rim_volume(&self) -> f64 {
        self.cut_edges
            .iter()
            .map(|e| {
                let Some(cut) = self.cuts.get(e.cut) else { return 0.0 };
                let (len, loop_corners) = match cut.axis {
                    Axis::Z => (
                        (0..cut.outline.len())
                            .map(|i| {
                                (cut.outline[i][0] - cut.outline[(i + 1) % cut.outline.len()][0])
                                    .hypot(cut.outline[i][1] - cut.outline[(i + 1) % cut.outline.len()][1])
                            })
                            .sum::<f64>(),
                        cut.outline.len() as f64,
                    ),
                    Axis::X | Axis::Y => cut
                        .rim_ranges(e.z, 1e-6)
                        .iter()
                        .fold((0.0, 0.0), |(l, c), &(lo, hi)| (l + 2.0 * ((cut.to - cut.from) + (hi - lo)), c + 4.0)),
                };
                let per_unit = if e.chamfer { e.r * e.r / 2.0 } else { e.r * e.r * (1.0 - std::f64::consts::FRAC_PI_4) };
                // Per rim corner: a round's sphere octant fills it; a chamfer's two legs mitre
                // there, their overlap counted twice by the length.
                let per_corner = if e.chamfer { -e.r * e.r * e.r / 3.0 } else { e.r * e.r * e.r * (1.0 - std::f64::consts::FRAC_PI_6) };
                let mag = per_unit * len + per_corner * loop_corners;
                if e.concave { mag } else { -mag }
            })
            .sum()
    }

    /// The box's side across `axis`, counter-clockwise in its profile coordinates.
    fn box_side(&self, axis: Axis) -> Vec<[f64; 2]> {
        let [u, v] = axis.profile_axes();
        let (w, h) = (self.size[u], self.size[v]);
        // Along Y the second coordinate is −Z: the side lies below 0.
        let low = if axis.profile_sign(1) < 0.0 { -h } else { 0.0 };
        vec![[0.0, low], [w, low], [w, low + h], [0.0, low + h]]
    }

    /// One line describing the part, for the loss report.
    #[must_use]
    pub fn describe(&self) -> String {
        self.describe_in(Locale::En)
    }

    /// [`Self::describe`] in `locale`'s words.
    #[must_use]
    #[allow(clippy::many_single_char_names)] // x, y, z, n, r as in the geometry
    pub fn describe_in(&self, locale: Locale) -> String {
        let [x, y, z] = self.size.map(|v| locale.decimal(&fmt_number(v)));
        let mut axes: Vec<String> = self.extrusions.iter().map(|e| e.axis.letter().to_string()).collect();
        axes.sort();
        let last = axes.pop().unwrap_or_default();
        let axes = if axes.is_empty() { last } else { locale.format("summary.list", &[("rest", &axes.join(", ")), ("last", &last)]) };
        let part = locale.format("summary.combined", &[("x", &x), ("y", &y), ("z", &z), ("axes", &axes)]);
        let count = |n: usize, kind: &str| match n {
            0 => None,
            1 => Some(locale.text(&format!("summary.{kind}.one")).to_owned()),
            n => Some(locale.format(&format!("summary.{kind}.other"), &[("n", &n)])),
        };
        let mut parts: Vec<String> = [
            count(self.holes.len(), "hole"),
            count(self.extrusions.iter().map(|e| e.cutouts.len()).sum(), "cutout"),
            count(self.cuts.len(), "pocket"),
        ]
        .into_iter()
        .flatten()
        .collect();
        for (t, face) in [(&self.top_edge, "top"), (&self.bottom_edge, "bottom")] {
            let Some(t) = t else { continue };
            // Every treated edge: the outline's, the windows' rims' and the pockets' loops'.
            let n = t
                .carried
                .iter()
                .chain(t.cutout_carried.iter().flatten())
                .chain(t.cut_carried.iter().flat_map(|(_, _, c)| c))
                .filter(|&&c| c)
                .count();
            let kind = if t.chamfer.is_some() { format!("{face}_chamfer") } else { format!("{face}_round") };
            let r = locale.decimal(&fmt_number(t.r));
            parts.push(if n == 1 {
                locale.format(&format!("summary.{kind}.one"), &[("r", &r)])
            } else {
                locale.format(&format!("summary.{kind}.other"), &[("r", &r), ("n", &n.to_string())])
            });
        }
        for chamfer in [false, true] {
            let edges: Vec<&StepEdge> = self.step_edges.iter().filter(|s| s.chamfer == chamfer).collect();
            if edges.is_empty() {
                continue;
            }
            let kind = if chamfer { "step_chamfer" } else { "step_round" };
            let mut rs: Vec<String> = Vec::new();
            for s in &edges {
                let r = locale.decimal(&fmt_number(s.r));
                if !rs.contains(&r) {
                    rs.push(r);
                }
            }
            let r = rs.join(", ");
            let n = edges.len();
            parts.push(if n == 1 {
                locale.format(&format!("summary.{kind}.one"), &[("r", &r)])
            } else {
                locale.format(&format!("summary.{kind}.other"), &[("r", &r), ("n", &n.to_string())])
            });
        }
        let Some((last, rest)) = parts.split_last() else { return part };
        let parts =
            if rest.is_empty() { last.clone() } else { locale.format("summary.list", &[("rest", &rest.join(", ")), ("last", last)]) };
        locale.format("summary.with", &[("plate", &part), ("parts", &parts)])
    }

    /// The part as a parametric history, its bounding box's corner at the origin; see
    /// [`CombinedSpec::to_design_at`].
    #[must_use]
    pub fn to_design(&self, name: &str) -> Design {
        self.to_design_at(name, [0.0; 3])
    }

    /// The recognition tolerance (see `plate::tolerance`).
    fn tol(&self) -> f64 {
        crate::plate::tolerance(self.size.into_iter().fold(0.0, f64::max))
    }

    /// The part's anchors per world axis (roadmap 8.1): along an axis with an outline of its own
    /// the `extrude_<a>_0`/`extrude_<a>_len` parameters, along a box-only axis the
    /// `base_<a>`/`base_c<a>` parameters written for it.
    fn anchors(&self) -> [Anchor; 3] {
        std::array::from_fn(|w| {
            let axis = [Axis::X, Axis::Y, Axis::Z][w];
            let a = axis.letter().to_ascii_lowercase();
            if self.outline(axis).is_some() {
                Anchor {
                    middle: format!("extrude_{a}_0 + extrude_{a}_len / 2"),
                    low: format!("extrude_{a}_0"),
                    high: format!("extrude_{a}_0 + extrude_{a}_len"),
                }
            } else {
                Anchor { middle: format!("base_c{a}"), low: format!("base_c{a} - base_{a} / 2"), high: format!("base_c{a} + base_{a} / 2") }
            }
        })
    }

    /// The part as a parametric history with its bounding box's lowest corner at `at`, as
    /// mesh2cad writes an intersection of extrusions: parameters `extrude_<a>_len` (the length
    /// along axis `a`) and `extrude_<a>_0` (where it starts) for each outline; along an axis
    /// without an outline the bounding box's base as `base_<a>` and `base_c<a>` (its middle), so
    /// positions there anchor on parameters too (roadmap 8.1); per outline a
    /// sketch on the axis's plane — dimensioned like a plate's outline, the outline's sides by
    /// `outline_<a>_<i>_len` and `outline_<a>_<i>_angle`, its openings by `cutout_<n>_<i>_len`
    /// and `cutout_<n>_<i>_angle` — and an extrusion along its normal, the first a new body and
    /// each further one intersecting it; and a move to where the part is (its start along each
    /// outline's axis is that outline's `extrude_<a>_0`, along a box-only axis the base's).
    #[must_use]
    pub fn to_design_at(&self, name: &str, at: Vec3) -> Design {
        self.design_at(name, at, CutStyle::default())
    }

    /// [`Self::to_design_at`] with runs of short sides on one circle as `arcs` and slots, or as the
    /// sides they are: what is written when SolidCraft cannot build the arcs.
    pub(crate) fn design_at(&self, name: &str, at: Vec3, style: CutStyle) -> Design {
        if style.arcs { self.with_arc_outlines().write_design(name, at, style) } else { self.write_design(name, at, style) }
    }

    /// Whether the design may have arcs read from the short sides of a cut or an outline.
    pub(crate) fn reads_arcs(&self) -> bool {
        let tol = self.tol();
        self.with_arc_outlines() != *self || self.cuts.iter().any(|c| c.rings().iter().any(|ring| arc_loop(ring, tol).is_some()))
    }

    /// The part with the outlines and openings that trace arcs as runs of short sides read as arc
    /// sides (roadmap 5.5): only for the design, so what was recognised, its volume and its
    /// checks stay on the mesh's own chords. A part with treated edges stays as it is: they name
    /// the outlines' sides.
    fn with_arc_outlines(&self) -> Self {
        let mut spec = self.clone();
        if self.top_edge.is_some() || self.bottom_edge.is_some() || !self.step_edges.is_empty() {
            return spec;
        }
        let tol = self.tol();
        for e in &mut spec.extrusions {
            if e.arcs.iter().all(Option::is_none)
                && let Some((corners, arcs)) = arc_loop(&e.outline, tol)
            {
                (e.outline, e.arcs) = (corners, arcs);
            }
            let mut read: Vec<_> = (0..e.cutouts.len()).map(|k| e.cutout_arcs.get(k).cloned().unwrap_or_default()).collect();
            for (ring, sides) in e.cutouts.iter_mut().zip(&mut read) {
                if sides.iter().all(Option::is_none)
                    && let Some((corners, arcs)) = arc_loop(ring, tol)
                {
                    (*ring, *sides) = (corners, arcs);
                }
                sides.resize(ring.len(), None);
            }
            if read.iter().flatten().any(Option::is_some) {
                e.cutout_arcs = read;
            }
        }
        spec
    }

    /// The design of the part as its outlines are (see [`Self::to_design_at`]).
    fn write_design(&self, name: &str, at: Vec3, style: CutStyle) -> Design {
        let mut b = DesignBuilder::new(name);
        for e in &self.extrusions {
            let (a, i) = (e.axis.letter().to_ascii_lowercase(), e.axis.index());
            b.param(Param::user(format!("extrude_{a}_len"), self.size[i])).param(Param::user(format!("extrude_{a}_0"), snap_mm(at[i])));
        }
        // The bounding box's base along the axes without an outline of their own (roadmap 8.1).
        for axis in Axis::ALL {
            if self.outline(axis).is_none() {
                let (a, i) = (axis.letter().to_ascii_lowercase(), axis.index());
                b.param(Param::user(format!("base_{a}"), self.size[i]))
                    .param(Param::user(format!("base_c{a}"), snap_mm(at[i] + self.size[i] / 2.0)));
            }
        }
        // The openings are numbered across the outlines, in design order.
        let mut cutout_n = 0;
        let mut z_extrude_id = 0;
        let mut extrude_ids: Vec<u32> = Vec::new();
        for (k, e) in self.extrusions.iter().enumerate() {
            let a = e.axis.letter().to_ascii_lowercase();
            // The outline's sketch, dimensioned like a plate's: the outline's driving sides by
            // `outline_<a>_<i>_len` and its longest slanted side by `outline_<a>_<i>_angle`, the
            // openings' by `cutout_<n>_<i>_len`/`_angle`. The openings follow the outline, its
            // lines l1..l<n> first.
            let has_arcs = e.arcs.iter().any(Option::is_some) || e.cutout_arcs.iter().flatten().any(Option::is_some);
            let mut outline_loop: Option<Vec<String>> = None;
            let sketch = if has_arcs {
                // Arc sides in the outline or an opening (a window's rounded corners): each loop
                // drawn with its arcs, the openings after the outline.
                let mut loops = vec![arc_outline_sketch(&mut b, a, e)];
                for k in 0..e.cutouts.len() {
                    cutout_n += 1;
                    let arcs = e.cutout_arcs.get(k).cloned().unwrap_or_else(|| vec![None; e.cutouts[k].len()]);
                    loops.push(arc_loop_sketch(&mut b, &format!("cutout_{cutout_n}"), &e.cutouts[k], &arcs));
                }
                let (sketch, ids) = loops_sketch(loops);
                outline_loop = ids.into_iter().next();
                sketch
            } else {
                let polygons = [vec![e.outline.clone()], e.cutouts.clone()].concat();
                let mut lens = Vec::with_capacity(polygons.len());
                let mut angles = Vec::with_capacity(polygons.len());
                for (i, poly) in polygons.iter().enumerate() {
                    let prefix = if i == 0 {
                        format!("outline_{a}")
                    } else {
                        cutout_n += 1;
                        format!("cutout_{cutout_n}")
                    };
                    let (l, angle) = dimensioned_polygon_params(&mut b, &prefix, poly);
                    lens.push(l);
                    angles.push(angle);
                }
                polygons_sketch_dimensioned(&polygons, &lens, &angles)
            };
            let sketch = b.feature(
                format!("Sketch{}", k + 1),
                vec![],
                FeatureKind::Sketch { plane: Plane::Origin { name: e.axis.plane() }, sketch },
            );
            let extrude = b.feature(
                format!("Extrude{}", k + 1),
                if k == 0 { vec!["Body1".into()] } else { vec![] },
                FeatureKind::Extrude {
                    sketch,
                    // Every profile would fill the openings too: the outline's loop is the profile,
                    // and the loops inside it are its holes.
                    profiles: if e.cutouts.is_empty() {
                        Profiles::All
                    } else {
                        Profiles::Curves {
                            loops: vec![outline_loop.unwrap_or_else(|| (1..=e.outline.len()).map(|i| format!("l{i}")).collect())],
                        }
                    },
                    extent: Extent::positive(format!("extrude_{a}_len")),
                    operation: if k == 0 { Operation::NewBody } else { Operation::Intersect },
                },
            );
            if e.axis == Axis::Z {
                z_extrude_id = extrude;
            }
            extrude_ids.push(extrude);
        }
        self.cut_features(&mut b, at, style);
        self.curved_cut_features(&mut b);
        self.hole_features(&mut b, at);
        self.edge_feature(&mut b, z_extrude_id, true);
        self.edge_feature(&mut b, z_extrude_id, false);
        self.step_feature(&mut b, &extrude_ids);
        self.cut_edge_feature(&mut b);
        let translate = [Axis::X, Axis::Y, Axis::Z].map(|axis| self.origin(axis));
        b.feature("Move1", vec![], FeatureKind::Move { bodies: vec!["Body1".into()], translate, turn: None });
        b.build()
    }

    /// Where the design picks side `i` of the Z outline `e` at the level `z` for a treatment: the middle of
    /// each piece the cuts leave of it, none where they take it all away.
    fn treated_picks(&self, outline: &Extrusion, i: usize, z: f64) -> Vec<Vec3> {
        let (a, c) = (outline.outline[i], outline.outline[(i + 1) % outline.outline.len()]);
        let middle = [f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1]), z];
        if outline.arcs.get(i).copied().flatten().is_some() {
            return vec![middle];
        }
        let at = |t: f64| [a[0] + (c[0] - a[0]) * t, a[1] + (c[1] - a[1]) * t, z];
        // Just inside the part: a cut may end at its faces.
        let inside = |p: Vec3| [0, 1, 2].map(|k| p[k].clamp(1e-3, (self.size[k] - 1e-3).max(1e-3)));
        let mut free: Vec<(f64, f64)> = Vec::new();
        for (from, to, cut) in crate::combined::edges::cut_pieces(self, inside(at(0.0)), inside(at(1.0))) {
            match free.last_mut() {
                _ if cut => {}
                Some(last) if from - last.1 < 1e-9 => last.1 = to,
                _ => free.push((from, to)),
            }
        }
        let length = (c[0] - a[0]).hypot(c[1] - a[1]);
        free.retain(|(from, to)| (to - from) * length > 1e-2);
        match free.as_slice() {
            [(from, to)] if (*from..=*to).contains(&0.5) => vec![middle],
            _ => free.iter().map(|(from, to)| at(f64::midpoint(*from, *to)).map(crate::mesh::snap_mm)).collect(),
        }
    }

    /// Whether a cut takes away an edge a treatment runs along, where the design would pick it: the band was read as cuts already, and the edge is not there to treat.
    #[must_use]
    pub fn cuts_off_treated_edge(&self, tol: f64) -> bool {
        let mut picks: Vec<Vec3> = Vec::new();
        if let Some(e) = self.extrusions.iter().find(|e| e.axis == Axis::Z) {
            for (edge, z) in [(&self.top_edge, self.size[2]), (&self.bottom_edge, 0.0)] {
                let carried = edge.iter().flat_map(|t| t.carried.iter().enumerate()).filter(|(_, c)| **c);
                for (i, _) in carried {
                    let left = self.treated_picks(e, i, z);
                    if left.is_empty() {
                        return true;
                    }
                    picks.extend(left);
                }
            }
        }
        picks.extend(self.cut_edges.iter().filter_map(|e| Some(rim_picks(self.cuts.get(e.cut)?, e.z))).flatten());
        // A cut opens on the box's faces: a pick there is looked at just below them.
        let below = |p: &Vec3| [0, 1, 2].map(|k| p[k].clamp(4.0 * tol, (self.size[k] - 4.0 * tol).max(4.0 * tol)));
        picks.iter().map(below).any(|p| self.cuts.iter().any(|cut| cut.holds(p, tol)))
    }

    /// A round or 45° chamfer along a cut's floor (or ceiling) rim (roadmap 11.3), after the
    /// step edges: one fillet or chamfer of the rim's edges, picked by the midpoints of the
    /// rim loop's sides — the host re-finds each edge by its pick point (the blends' way, no
    /// edge names), so the whole treated loop is selected whatever the sketch split it into.
    fn cut_edge_feature(&self, b: &mut DesignBuilder) {
        for (n, e) in self.cut_edges.iter().enumerate() {
            let Some(cut) = self.cuts.get(e.cut) else { continue };
            let edges = rim_picks(cut, e.z);
            if edges.is_empty() {
                continue;
            }
            let (param, feature) = if e.chamfer {
                (format!("pocket_{}_chamfer", n + 1), format!("PocketChamfer{}", n + 1))
            } else {
                (format!("pocket_{}_fillet_r", n + 1), format!("PocketFillet{}", n + 1))
            };
            b.param(Param::user(&param, e.r));
            if e.chamfer {
                b.feature(
                    feature,
                    vec![],
                    FeatureKind::Chamfer {
                        edge_names: vec![],
                        edges,
                        distance: param.clone(),
                        distance2: None,
                        corner: None,
                        tangent_chain: None,
                    },
                );
            } else {
                b.feature(feature, vec![], FeatureKind::Fillet { edge_names: vec![], edges, radius: param.clone(), tangent_chain: None });
            }
        }
    }

    /// A round or 45° chamfer on a mid-height step edge (roadmap 8.4) as a fillet or chamfer of
    /// that edge, after the top/bottom edge treatments: the edge is where the wall's side face
    /// meets the step floor's side face, named `F<wall>:side:l<i>|F<floor>:side:l<j>`.
    fn step_feature(&self, b: &mut DesignBuilder, extrude_ids: &[u32]) {
        for (n, s) in self.step_edges.iter().enumerate() {
            let (wall_ext, wall_side) = s.wall;
            let (floor_ext, floor_side) = s.floor;
            let Some(&wall_id) = extrude_ids.get(wall_ext) else { continue };
            let Some(&floor_id) = extrude_ids.get(floor_ext) else { continue };
            let wall_e = &self.extrusions[wall_ext];
            let floor_e = &self.extrusions[floor_ext];
            let name = format!(
                "F{}:side:{}|F{}:side:{}",
                wall_id,
                side_curve(&wall_e.arcs, wall_side),
                floor_id,
                side_curve(&floor_e.arcs, floor_side)
            );
            let mid = f64::midpoint(s.from, s.to);
            // Before `Move1`, in the part's own frame.
            let p = if s.axis == Axis::X { [mid, s.at, s.z] } else { [s.at, mid, s.z] };
            let (param, feature) = if s.chamfer {
                (format!("step_{}_chamfer", n + 1), format!("Chamfer{}", n + 1))
            } else {
                (format!("step_{}_fillet_r", n + 1), format!("Fillet{}", n + 1))
            };
            b.param(Param::user(&param, s.r));
            if s.chamfer {
                b.feature(
                    feature,
                    vec![],
                    FeatureKind::Chamfer {
                        edge_names: vec![name],
                        edges: vec![p],
                        distance: param.clone(),
                        distance2: None,
                        corner: None,
                        tangent_chain: None,
                    },
                );
            } else {
                b.feature(
                    feature,
                    vec![],
                    FeatureKind::Fillet { edge_names: vec![name], edges: vec![p], radius: param, tangent_chain: None },
                );
            }
        }
    }

    /// A round or 45° chamfer on some of the top edges (`at_top`) or bottom edges (roadmap 8.4)
    /// as a fillet or chamfer of the Z extrusion's edges there, after the holes: a side of its
    /// sketch meets its top cap (`…|F<id>:top`) or its start cap (`…|F<id>:start`), as for a
    /// plate's (`PlateSpec`'s `top_edge_fillet`). One parameter drives every carried edge.
    #[allow(clippy::many_single_char_names)] // t, b, n, i as in the geometry
    fn edge_feature(&self, b: &mut DesignBuilder, extrude: u32, at_top: bool) {
        let t = if at_top { &self.top_edge } else { &self.bottom_edge };
        let Some(t) = t else { return };
        let Some(z_ext) = self.extrusions.iter().find(|e| e.axis == Axis::Z) else { return };
        let face = if at_top { "top" } else { "bottom" };
        let (param, feature) = if t.chamfer.is_some() {
            (format!("{face}_chamfer"), if at_top { "ChamferTop1" } else { "ChamferStart1" })
        } else {
            (format!("{face}_fillet_r"), if at_top { "FilletTop1" } else { "FilletStart1" })
        };
        b.param(Param::user(&param, t.r));
        // `t.r` is the band's depth (the chamfer's leg along the side face); the leg along the
        // top face is r / tan φ. A chamfer not at 45° has two different legs, so the second goes
        // out as `distance2`.
        let leg_param = t.chamfer.and_then(|deg| (deg - 45.0).abs().gt(&1e-6).then(|| (format!("{face}_chamfer_leg"), deg)));
        if let Some((lp, deg)) = &leg_param {
            b.param(Param::user(lp, crate::mesh::snap_mm(t.r / deg.to_radians().tan())));
        }
        // The treatments come before `Move1`, so their pick points are in the part's own frame.
        let edge_z = if at_top { self.size[2] } else { 0.0 };
        let cap = if at_top { "top" } else { "start" };
        // In an outline sketched with arc sides the curves are numbered per kind: straight lines
        // l1.. and arcs a1.. (`polygon_sketch_arcs`), so side `i`'s curve id is not always `l<i+1>`.
        let side_curve = |i: usize| side_curve(&z_ext.arcs, i);
        let mut edge_names: Vec<String> = Vec::new();
        let mut edges: Vec<Vec3> = Vec::new();
        for (i, _) in t.carried.iter().enumerate().filter(|(_, c)| **c) {
            edge_names.push(format!("F{extrude}:side:{}|F{extrude}:{cap}", side_curve(i)));
            edges.extend(self.treated_picks(z_ext, i, edge_z));
        }
        // Pieces of one side share its name, so they go out by their points alone and the importer asks the
        // host for their names (`edge_names`).
        let in_pieces = edges.len() != edge_names.len();
        // The openings' rims the band runs round (a chamfered window): their sides follow the
        // outline's in the sketch, numbered on per kind.
        let ids = loop_curve_ids(z_ext);
        for (k, carried) in t.cutout_carried.iter().enumerate() {
            let ring = &z_ext.cutouts[k];
            let m = ring.len();
            for (i, _) in carried.iter().enumerate().filter(|(_, c)| **c) {
                let (a, c) = (ring[i], ring[(i + 1) % m]);
                edge_names.push(format!("F{extrude}:side:{}|F{extrude}:{cap}", ids[k + 1][i]));
                edges.push([f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1]), edge_z]);
            }
        }
        if in_pieces {
            edge_names.clear();
        }
        // The pockets' rims and their islands' edges the band runs round: these edges are the
        // cuts' and the face's, named by the host from their pick points (`edge_names`), so
        // they go out as a second feature of the same size.
        let mut pocket_edges: Vec<Vec3> = Vec::new();
        for (k, l, carried) in &t.cut_carried {
            let Some(cut) = self.cuts.get(*k) else { continue };
            let ring = if *l == 0 { &cut.outline } else { &cut.islands[*l - 1] };
            let m = ring.len();
            for (i, _) in carried.iter().enumerate().filter(|(_, c)| **c) {
                let (a, c) = (ring[i], ring[(i + 1) % m]);
                pocket_edges.push([f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1]), edge_z]);
            }
        }
        // SolidCraft measures a chamfer's `distance` along the face facing up most: at a top edge
        // that is the top cap (the horizontal leg), at a bottom edge the vertical side (the
        // depth), so the two legs swap on the bottom (as the bottom-boss emission does).
        let (distance, distance2) = if at_top {
            (leg_param.as_ref().map_or_else(|| param.clone(), |(lp, _)| lp.clone()), leg_param.as_ref().map(|_| param.clone()))
        } else {
            (param.clone(), leg_param.as_ref().map(|(lp, _)| lp.clone()))
        };
        let kind = |edge_names: Vec<String>, edges: Vec<Vec3>| {
            if t.chamfer.is_some() {
                FeatureKind::Chamfer {
                    edge_names,
                    edges,
                    distance: distance.clone(),
                    distance2: distance2.clone(),
                    corner: None,
                    tangent_chain: None,
                }
            } else {
                FeatureKind::Fillet { edge_names, edges, radius: param.clone(), tangent_chain: None }
            }
        };
        if !edges.is_empty() {
            b.feature(feature, vec![], kind(edge_names, edges));
        }
        if !pocket_edges.is_empty() {
            b.feature(format!("{}Pockets", feature.trim_end_matches('1')), vec![], kind(Vec::new(), pocket_edges));
        }
    }

    /// Where the part starts along `axis` (the move's translation): its outline's
    /// `extrude_<a>_0`, or the base's low side `base_c<a> - base_<a> / 2` where it has no outline
    /// (roadmap 8.1).
    fn origin(&self, axis: Axis) -> String {
        let a = axis.letter().to_ascii_lowercase();
        if self.outline(axis).is_some() { format!("extrude_{a}_0") } else { format!("base_c{a} - base_{a} / 2") }
    }

    /// The cuts before the move, in the part's own frame: each starts at its floor (or at the
    /// box's face) along its plane's normal, `cut_<n>_0` less where the part starts (the move's
    /// translation, so the cut sits at its place in the file).
    fn cut_features(&self, b: &mut DesignBuilder, at: Vec3, style: CutStyle) {
        let anchors = self.anchors();
        let traced = self.traced();
        for (k, c) in self.cuts.iter().enumerate() {
            let (n, i) = (k + 1, c.axis.index());
            // Where the cut starts along its axis, anchored on the part's base where it opens on
            // a face (roadmap 8.1); the extent is relative to the move's start, as before.
            // One that opens on the far face only hangs from it, so its length is its depth; not one
            // that another carries on below, which it would leave behind.
            let (far, tol) = (self.size[i], self.tol());
            let carried_on = self.cuts.iter().any(|o| o.axis == c.axis && (o.to - c.from).abs() <= tol);
            let start_expr = if style.hang && c.from > tol && c.to >= far - tol && !carried_on {
                format!("{} - cut_{n}_len", anchored(&anchors[i], far, far, tol))
            } else {
                anchored(&anchors[i], c.from, far, tol)
            };
            b.param(Param::user(format!("cut_{n}_len"), snap_mm(c.to - c.from))).param(Param::user_expr(format!("cut_{n}_0"), start_expr));
            // The cut's outline dimensioned by `cut_<n>_<i>_len` / `cut_<n>_<i>_angle`.
            // Its islands' by `cut_<n>_island_<k>_<i>_len` / `_angle`, after the outline's lines.
            // Along an axis without an outline, the box's side is the part's boundary there: a
            // side along it is pushed out as one along an outline is.
            let side = || Extrusion {
                axis: c.axis,
                outline: self.box_side(c.axis),
                cutouts: Vec::new(),
                arcs: Vec::new(),
                cutout_arcs: Vec::new(),
            };
            let outline = self
                .extrusions
                .iter()
                .find(|e| e.axis == c.axis)
                .map_or_else(|| tabbed(&c.outline, &side(), self.tol()), |e| tabbed(&c.outline, e, self.tol()));
            let outline = self.pushed_off_part(k, &outline, &traced);
            let (sketch, profile) = self.cut_sketch(b, k, &outline, at, style.arcs);
            let sketch =
                b.feature(format!("Cut{n}Sketch"), vec![], FeatureKind::Sketch { plane: Plane::Origin { name: c.axis.plane() }, sketch });
            b.feature(
                format!("Cut{n}"),
                vec![],
                FeatureKind::Extrude {
                    sketch,
                    // The outline's loop is the profile, the islands its holes.
                    profiles: if c.islands.is_empty() { Profiles::All } else { Profiles::Curves { loops: vec![profile] } },
                    // The start stays driven by `cut_<n>_0` less the move's start, even where the
                    // two are equal now: after an edit they need not stay equal.
                    extent: Extent::positive(format!("cut_{n}_len")).starting_at(less(format!("cut_{n}_0"), &self.origin(c.axis))),
                    operation: Operation::Cut,
                },
            );
        }
    }

    /// The sketch of the `k`-th cut with its written outline `outline`, and the ids of the
    /// outline's curves. Runs of short sides on one circle are arcs dimensioned by their diameter,
    /// `cut_<n>_arc_<i>_d`, and a cut with two round ends is a slot (roadmap 5.5), unless `arcs` is off. A cut whose rim
    /// is treated keeps its chords: the treatment picks the rim's edges by them.
    fn cut_sketch(&self, b: &mut DesignBuilder, k: usize, outline: &[[f64; 2]], at: Vec3, arcs: bool) -> (Sketch, Vec<String>) {
        let (c, n, tol) = (&self.cuts[k], k + 1, self.tol());
        let prefix = |i: usize| if i == 0 { format!("cut_{n}") } else { format!("cut_{n}_island_{i}") };
        let polygons = [vec![outline.to_vec()], c.islands.clone()].concat();
        let straight = !arcs
            || self.cut_edges.iter().any(|e| e.cut == k)
            || [&self.top_edge, &self.bottom_edge].into_iter().flatten().any(|e| e.cut_carried.iter().any(|(cut, ..)| *cut == k));
        let read: Vec<_> = polygons.iter().map(|ring| if straight { None } else { self.cut_arcs(c.axis, ring) }).collect();
        if read.iter().all(Option::is_none) {
            let (mut lens, mut angles) = (Vec::new(), Vec::new());
            for (i, ring) in polygons.iter().enumerate() {
                let (len, angle) = dimensioned_polygon_params(b, &prefix(i), ring);
                lens.push(len);
                angles.push(angle);
            }
            let ids = (1..=outline.len()).map(|i| format!("l{i}")).collect();
            return (polygons_sketch_dimensioned(&polygons, &lens, &angles), ids);
        }
        if let [Some((corners, arcs))] = &read[..]
            && let Some(slot) = Slot::of(corners, arcs, tol)
        {
            return (self.slot_cut_sketch(b, c.axis, n, &slot, at), Vec::new());
        }
        let loops = polygons
            .into_iter()
            .zip(read)
            .enumerate()
            .map(|(i, (ring, arcs))| {
                let (corners, arcs) = arcs.unwrap_or_else(|| {
                    let straight = vec![None; ring.len()];
                    (ring, straight)
                });
                arc_loop_sketch(b, &prefix(i), &corners, &arcs)
            })
            .collect();
        let (sketch, ids) = loops_sketch(loops);
        (sketch, ids.into_iter().next().unwrap_or_default())
    }

    /// A cut's ring along `axis` with its arcs (see [`arc_loop`]). An arc on the circle of one of the
    /// part's own takes that circle: read from fewer corners, its own is some micrometres off. Where
    /// it runs along that very arc nothing is left to cut beyond a hollow, so the side goes straight
    /// across it: SolidCraft fails where two round walls lie in each other. Along a rim there is no
    /// such way round: there the side stays the chords it is meshed in.
    pub(crate) fn cut_arcs(&self, axis: Axis, ring: &[[f64; 2]]) -> Option<ArcLoop> {
        let off = ARC_FIT * self.tol();
        let (mut corners, arcs) = arc_loop(ring, self.tol())?;
        let along: Vec<&Extrusion> = self.extrusions.iter().filter(|e| e.axis == axis).collect();
        // The part's arcs with their ends, and whether the material lies round them.
        let mut own = Vec::new();
        for e in &along {
            let loops =
                std::iter::once((&e.outline, &e.arcs, false)).chain(e.cutouts.iter().zip(&e.cutout_arcs).map(|(r, a)| (r, a, true)));
            for (ends, sides, opening) in loops {
                own.extend(sides.iter().enumerate().filter_map(|(i, s)| {
                    let arc = (*s)?;
                    Some((arc, [ends[i], ends[(i + 1) % ends.len()]], arc.cw != opening))
                }));
            }
        }
        let rings: Vec<Vec<[f64; 2]>> = along.iter().flat_map(|e| e.rings()).collect();
        let apart = |o: &ArcSide, p: [f64; 2]| ((p[0] - o.centre[0]).hypot(p[1] - o.centre[1]) - o.r).abs();
        let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) <= off;
        let n = corners.len();
        let (mut out, mut sides) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            out.push(a);
            sides.push(arcs[i]);
            let Some(arc) = arcs[i] else { continue };
            let middle = arc.at(a, b, 0.5);
            let same: Vec<_> = own.iter().filter(|(o, ..)| [a, b, middle].iter().all(|&p| apart(o, p) <= off)).collect();
            let Some((first, ..)) = same.first() else { continue };
            let side = ArcSide { cw: arc.cw, ..*first };
            sides[out.len() - 1] = Some(side);
            let along = same.iter().find(|(o, [p, q], _)| {
                let round = ArcSide { cw: false, ..*o };
                let (from, to) = if o.cw { (*q, *p) } else { (*p, *q) };
                round.sweep(from, middle) < round.sweep(from, to)
            });
            // The piece between the arc and its chord holds nothing of the part.
            let clear = || {
                let piece = traced(&[a, b], &[Some(side), None]);
                rings.iter().flatten().all(|&p| apart(first, p) <= off || !inside(&piece, p))
            };
            if along.is_some_and(|(.., hollow)| *hollow && arc.cw && clear()) {
                sides[out.len() - 1] = None;
            } else if along.is_some() {
                let from = ring.iter().position(|&p| near(p, a))?;
                let to = ring.iter().position(|&p| near(p, b))?;
                let chords: Vec<[f64; 2]> = (1..ring.len()).map(|k| ring[(from + k) % ring.len()]).take_while(|&p| !near(p, b)).collect();
                // Its ends are the mesh's again too.
                let last = out.len() - 1;
                (out[last], corners[(i + 1) % n]) = (ring[from], ring[to]);
                if i + 1 == n {
                    out[0] = ring[to];
                }
                sides[out.len() - 1] = None;
                sides.resize(out.len() + chords.len(), None);
                out.extend(chords);
            }
        }
        meet_arcs(&mut out, &sides, self.tol());
        Some((out, sides))
    }

    /// The sketch of cut `n` along `axis` as a slot: `cut_<n>_slot_len` between the end centres,
    /// `_slot_w`, `_slot_angle` and the middle's place in the file, as a hole's. Its depth is
    /// the cut's own `cut_<n>_len`.
    fn slot_cut_sketch(&self, b: &mut DesignBuilder, axis: Axis, n: usize, slot: &Slot, at: Vec3) -> Sketch {
        let p = format!("cut_{n}_slot");
        b.param(Param::user(format!("{p}_len"), slot.len)).param(Param::user(format!("{p}_w"), slot.w));
        pos_params(b, &p, &self.placement(axis, at), slot.centre);
        b.param(Param::angle(format!("{p}_angle"), slot.angle));
        let mut model = |name: String, angle: bool| {
            let id = b.next_model_param_name();
            b.param(if angle { Param::model_angle(&id, name) } else { Param::model(&id, name) });
            id
        };
        // The sketch lies in the part's own frame, before the move.
        let place = |i: usize| {
            let along = [Axis::X, Axis::Y, Axis::Z][axis.profile_axes()[i]];
            let value = less(format!("{p}_{}", axis.profile_letter(i)), &self.origin(along));
            if axis.profile_sign(i) < 0.0 { format!("-({value})") } else { value }
        };
        let dims = SlotDimensions {
            len: model(format!("{p}_len"), false),
            w: model(format!("{p}_w"), false),
            x: place(0),
            y: place(1),
            angle: Some(model(format!("{p}_angle"), true)),
        };
        slot_sketch(slot.centre, slot.len, slot.w, slot.angle, &dims)
    }

    /// Where a feature across `axis` is placed: anchored on the part's base (roadmap 8.1), the
    /// part's lowest corner at `at` in the file.
    fn placement(&self, axis: Axis, at: Vec3) -> Placement {
        let across = axis.profile_axes();
        // Along Y the profile's second coordinate is −Z, so the frame's origin sits at the
        // base's high side there: the low side is at −size.
        let lo = [0, 1].map(|i| if axis.profile_sign(i) < 0.0 { -self.size[across[i]] } else { 0.0 });
        Placement::on(axis, at, Base { anchors: self.anchors(), lo, size: [self.size[across[0]], self.size[across[1]]], tol: self.tol() })
    }

    /// The curved removal volumes as sphere cuts (roadmap 11.3, RM-033), parameters
    /// `ccut_<n>_x/_y/_z` (the centre in the part's own frame, like the cuts') and `ccut_<n>_r`.
    fn curved_cut_features(&self, b: &mut DesignBuilder) {
        for (k, c) in self.curved_cuts.iter().enumerate() {
            let n = k + 1;
            let p = format!("ccut_{n}");
            match &c.surface {
                crate::kinematic::KinematicSurface::Spherical { centre, radius, .. } => {
                    b.param(Param::user(format!("{p}_x"), snap_mm(centre[0])))
                        .param(Param::user(format!("{p}_y"), snap_mm(centre[1])))
                        .param(Param::user(format!("{p}_z"), snap_mm(centre[2])))
                        .param(Param::user(format!("{p}_r"), snap_mm(*radius)));
                    b.feature(
                        format!("CurvedCut{n}"),
                        vec!["Body1".into()],
                        FeatureKind::Sphere {
                            centre: [format!("{p}_x"), format!("{p}_y"), format!("{p}_z")],
                            radius: format!("{p}_r"),
                            operation: Operation::Cut,
                        },
                    );
                }
                // A cone (roadmap 11.3): from its rim, the wide circle in the face the cone was
                // cut into, down to its apex (a degenerate circle of radius 0), cut out of the
                // body — as a hole's chamfer is written, the base the wide end.
                crate::kinematic::KinematicSurface::Conical { axis, apex, half_angle, height, .. } => {
                    let rim_r = half_angle.tan() * height;
                    let rim = [apex[0] + axis[0] * height, apex[1] + axis[1] * height, apex[2] + axis[2] * height];
                    b.param(Param::user(format!("{p}_x"), snap_mm(rim[0])))
                        .param(Param::user(format!("{p}_y"), snap_mm(rim[1])))
                        .param(Param::user(format!("{p}_z"), snap_mm(rim[2])))
                        .param(Param::user(format!("{p}_h"), snap_mm(*height)))
                        .param(Param::user(format!("{p}_r"), snap_mm(rim_r)));
                    b.feature(
                        format!("CurvedCut{n}"),
                        vec!["Body1".into()],
                        FeatureKind::Cone {
                            base: [format!("{p}_x"), format!("{p}_y"), format!("{p}_z")],
                            axis: axis.map(|c| -c),
                            radius: format!("{p}_r"),
                            top_radius: "0".into(),
                            height: format!("{p}_h"),
                            operation: Operation::Cut,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    /// The holes as cylinders cut out of the part, also in its own frame: a through hole from 1 mm
    /// before the part to 1 mm after it, a blind one from 1 mm outside the face it opens on.
    fn hole_features(&self, b: &mut DesignBuilder, at: Vec3) {
        for (k, h) in self.holes.iter().enumerate() {
            let (n, a) = (k + 1, h.axis.index());
            b.param(Param::user(format!("hole_{n}_d"), h.d));
            // The hole's two coordinates across its axis, anchored on the part's base (roadmap 8.1).
            let axes = h.axis.profile_axes();
            pos_params(b, &format!("hole_{n}"), &self.placement(h.axis, at), h.centre);
            let mut base = [String::new(), String::new(), String::new()];
            for (i, &w) in axes.iter().enumerate() {
                base[w] = less(format!("hole_{n}_{}", h.axis.profile_letter(i)), &self.origin([Axis::X, Axis::Y, Axis::Z][w]));
            }
            let length = if self.outline(h.axis).is_some() {
                format!("extrude_{}_len", h.axis.letter().to_ascii_lowercase())
            } else {
                format!("base_{}", h.axis.letter().to_ascii_lowercase())
            };
            let mut dir = h.axis.dir();
            let height = if h.through(self.size) {
                base[a] = "-1".into();
                format!("{length} + 2")
            } else {
                b.param(Param::user(format!("hole_{n}_depth"), snap_mm(h.to - h.from)));
                let tol = self.tol();
                if h.from <= tol {
                    base[a] = "-1".into();
                    format!("hole_{n}_depth + 1")
                } else if h.to >= self.size[a] - tol {
                    base[a] = format!("{length} + 1");
                    dir = dir.map(|c| -c);
                    format!("hole_{n}_depth + 1")
                } else {
                    // A bore inside the part, from one opening into another (or into a pocket):
                    // it starts `hole_<n>_from` along its axis and runs its depth, on into the
                    // openings at both ends as a through hole runs past the box (a cylinder
                    // ending in the opening's wall leaves a skin over it) — by half the empty
                    // space there, at most half a millimetre, never into the wall beyond.
                    b.param(Param::user(format!("hole_{n}_from"), snap_mm(h.from)));
                    let (lo, hi) = (self.overrun(h, false), self.overrun(h, true));
                    base[a] = if lo > 0.0 { format!("hole_{n}_from - {lo}") } else { format!("hole_{n}_from") };
                    if lo + hi > 0.0 { format!("hole_{n}_depth + {}", snap_mm(lo + hi)) } else { format!("hole_{n}_depth") }
                }
            };
            let across = base.clone();
            b.feature(
                format!("Hole{n}"),
                vec![],
                FeatureKind::Cylinder { base, axis: dir, radius: format!("hole_{n}_d / 2"), height, operation: Operation::Cut },
            );
            self.chamfer_features(b, n, h, &across, &length);
            if h.taper > 0.0 {
                taper_feature(b, n, h, &across, &length);
            }
        }
    }

    /// Every extrusion's outline and openings with their arc sides traced (see [`Self::material_at`]).
    fn traced(&self) -> Vec<TracedRings> {
        self.extrusions
            .iter()
            .map(|e| (e.axis, e.traced_outline(), (0..e.cutouts.len()).map(|k| e.traced_cutout(k)).collect::<Vec<_>>()))
            .collect()
    }

    /// The `k`-th cut's outline `cut` (profile coordinates, after [`tabbed`]) with its corners
    /// on the part's boundary pushed out where nothing is left to cut (see [`pushed_off_corners`]):
    /// a corner on the box's side, or one where the other cuts aside, the part's material in the
    /// cut's depth ends (some of the points round it hold material, some none). A point counts
    /// as empty when no depth through the cut, just inside its ends, holds material, and it lies
    /// out of the cut itself.
    #[allow(clippy::many_single_char_names)] // a, b, c, d, k, m, u, v as in the geometry
    fn pushed_off_part(&self, k: usize, cut: &[[f64; 2]], traced: &[TracedRings]) -> Vec<[f64; 2]> {
        let c = &self.cuts[k];
        let tol = self.tol();
        let side = self.box_side(c.axis);
        let lo = [side.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), side.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)];
        let hi = [side.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max), side.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)];
        let out_of = |p: [f64; 2]| (0..2).any(|i| p[i] < lo[i] - tol || p[i] > hi[i] + tol);
        let on_box = |p: [f64; 2]| !out_of(p) && (0..2).any(|i| (p[i] - lo[i]).abs() <= tol || (p[i] - hi[i]).abs() <= tol);
        let depths = self.cut_depths(k);
        let held = |p: [f64; 2]| depths.iter().any(|&w| self.material_but(traced, c.axis.unrotate([p[0], p[1], w]), k));
        // Whether a point may hold material at any depth through the cut, as an upper bound
        // that no sampling can miss: inside every outline along the cut's axis and out of its
        // openings, and, for each outline across it, within what that outline holds anywhere
        // through the cut's depth seen along the cut's axis (Codex review of #300: a thin
        // slanted rib passes between any depth samples). The other cuts are left out, so the
        // bound only ever says held where the part may be empty.
        let bands = self.across_bands(k);
        let may_hold = |p: [f64; 2]| {
            traced
                .iter()
                .filter(|(axis, ..)| *axis == c.axis)
                .all(|(_, outline, cutouts)| inside(outline, p) && !cutouts.iter().any(|r| inside(r, p)))
                && bands.iter().all(|(free, spans)| spans.iter().any(|&(lo, hi)| p[*free] >= lo - tol && p[*free] <= hi + tol))
        };
        // On the box's side a point counts as held, as the box alone treated it before.
        let empty = |p: [f64; 2]| out_of(p) || (!on_box(p) && !inside(&c.outline, p) && !held(p) && !may_hold(p));
        // Eight points two tolerances round the corner: some held, some empty.
        let on_wall = |v: [f64; 2]| {
            let round: Vec<bool> = (0..8)
                .map(|i| {
                    let t = std::f64::consts::FRAC_PI_4 * f64::from(i);
                    held([v[0] + 2.0 * tol * t.cos(), v[1] + 2.0 * tol * t.sin()])
                })
                .collect();
            round.iter().any(|&h| h) && !round.iter().all(|&h| h)
        };
        // Sampling a region added to the cut can step over a narrow piece of material (a spike
        // of an outline between two samples): a region counts as clear only when, beyond the
        // samples, no corner of a ring along the cut's axis lies inside it, and on both sides of
        // every line where a ring across the axis turns (a corner of another outline seen along
        // the cut's axis) it holds nothing either (Codex review of #300).
        let (rings, mut lines) = self.material_breaks(k);
        // The ends of what each outline across the cut holds through its depth are lines too: a
        // band narrower than the samples' spacing lies between two of them (Codex review of #300).
        lines.extend(bands.iter().flat_map(|(free, spans)| spans.iter().flat_map(move |&(lo, hi)| [(*free, lo), (*free, hi)])));
        let corners: Vec<[f64; 2]> = rings.iter().flatten().copied().collect();
        let region_of = |poly: &[[f64; 2]]| {
            let n = poly.len();
            let near_side =
                |p: [f64; 2]| (0..n).any(|i| crate::combined::silhouette::segment_distance(p, poly[i], poly[(i + 1) % n]) <= tol);
            if corners.iter().any(|&p| inside(poly, p) && !near_side(p)) {
                return false;
            }
            // A ring's side running through the region (a spike whose corners lie outside it or
            // on its boundary, Codex review of #300): split each side where it meets the region's
            // boundary, and no piece's midpoint may lie inside, off the boundary.
            if rings.iter().any(|ring| {
                let m = ring.len();
                (0..m).any(|j| enters_region(ring[j], ring[(j + 1) % m], poly, tol))
            }) {
                return false;
            }
            lines_clear(poly, &lines, tol, &empty)
        };
        // Every region found clear, so that what the moves together add beyond them is checked
        // too (Codex review of #300).
        let passed = std::cell::RefCell::new(Vec::<Vec<[f64; 2]>>::new());
        let region = |poly: &[[f64; 2]]| {
            let ok = region_of(poly);
            if ok {
                passed.borrow_mut().push(poly.to_vec());
            }
            ok
        };
        // A side whose wall would lie in a face of the part's (the material ends right at it, as
        // where a recess's side runs along a tab's edge that another outline cuts off) gets a
        // tab outside, as [`tabbed`] gives one along the cut's own outline: just inside it the
        // part holds material, just outside it nothing, and the whole tab is empty.
        let m = cut.len();
        let mut sides = Vec::with_capacity(m);
        for i in 0..m {
            let (a, b) = (cut[i], cut[(i + 1) % m]);
            sides.push(a);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]);
            if len <= 4.0 * tol {
                continue;
            }
            let u = [d[1] / len, -d[0] / len];
            let at = |s: f64, off: f64| [a[0] + d[0] * s + u[0] * off, a[1] + d[1] * s + u[1] * off];
            let lies_in_face = (1..8).all(|j| {
                let s = f64::from(j) / 8.0;
                held(at(s, -2.0 * tol)) && empty(at(s, 2.0 * tol))
            });
            let clear = (0..=8).all(|j| (1..=4).all(|k| empty(at(f64::from(j) / 8.0, CUT_TAB * f64::from(k) / 4.0))));
            if lies_in_face && clear && region(&[a, b, at(1.0, CUT_TAB), at(0.0, CUT_TAB)]) {
                sides.push(at(0.0, CUT_TAB).map(snap_mm));
                sides.push(at(1.0, CUT_TAB).map(snap_mm));
            }
        }
        let out = pushed_off_corners(&sides, |v| on_box(v) || on_wall(v), empty, region, tol);
        // Each corner and side is moved on its own: where two moves meet (a short side between
        // two pushed corners) the ring may cross itself, or the moves together take in what no
        // region found clear held (Codex review of #300). Then the cut stays as it came. Slivers
        // narrower than the tolerance (snapping to the grid) are no added area.
        let rest = {
            use i_overlay::core::fill_rule::FillRule;
            use i_overlay::core::overlay_rule::OverlayRule;
            use i_overlay::float::single::SingleFloatOverlay;
            let mut covered = vec![cut.to_vec()];
            covered.extend(passed.borrow().iter().cloned());
            vec![out.clone()].overlay(&covered, OverlayRule::Difference, FillRule::NonZero)
        };
        let clear = rest.iter().flatten().all(|piece| {
            let n = piece.len();
            let area = (0..n).map(|j| piece[j][0] * piece[(j + 1) % n][1] - piece[(j + 1) % n][0] * piece[j][1]).sum::<f64>().abs() / 2.0;
            let length = (0..n).map(|j| (piece[(j + 1) % n][0] - piece[j][0]).hypot(piece[(j + 1) % n][1] - piece[j][1])).sum::<f64>();
            area <= tol * length || region_of(piece)
        });
        if clear && simple_ring(&out, cut, PINCH) { out } else { cut.to_vec() }
    }

    /// For each outline across the `k`-th cut, the profile coordinate of the cut's that it does
    /// not run along and the spans of it the outline holds at some depth through the cut (just
    /// inside its ends), seen along the cut's axis: the outline clipped to the cut's depth, each
    /// piece's extent. Openings are left out (an upper bound).
    fn across_bands(&self, k: usize) -> Vec<(usize, Vec<(f64, f64)>)> {
        use i_overlay::core::fill_rule::FillRule;
        use i_overlay::core::overlay_rule::OverlayRule;
        use i_overlay::float::single::SingleFloatOverlay;
        let c = &self.cuts[k];
        let tol = self.tol();
        let b = c.axis.index();
        let (w0, w1) = if c.to - c.from > tol { (c.from + tol / 2.0, c.to - tol / 2.0) } else { (c.from, c.to) };
        let mut out = Vec::new();
        for e in self.extrusions.iter().filter(|e| e.axis != c.axis) {
            let along = c.axis.rotate(e.axis.unrotate([0.0, 0.0, 1.0]));
            let Some(free) = (0..2).find(|&i| along[i].abs() < 0.5) else { continue };
            // The outline in (the cut's free coordinate, depth).
            let ring: Vec<[f64; 2]> = e
                .traced_outline()
                .iter()
                .map(|p| {
                    let world = e.axis.unrotate([p[0], p[1], 0.0]);
                    [c.axis.rotate(world)[free], world[b]]
                })
                .collect();
            let (lo, hi) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
            let strip = vec![vec![[lo - 1.0, w0], [hi + 1.0, w0], [hi + 1.0, w1], [lo - 1.0, w1]]];
            let pieces: Vec<Vec<Vec<[f64; 2]>>> = vec![ring].overlay(&strip, OverlayRule::Intersect, FillRule::EvenOdd);
            let spans: Vec<(f64, f64)> = pieces
                .iter()
                .filter_map(|shape| shape.first())
                .map(|r| r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0]))))
                .collect();
            out.push((free, spans));
        }
        out
    }

    /// Where the material across the `k`-th cut can change, in its profile coordinates: the
    /// rings along its axis (the outlines' and openings' along it, the other cuts'
    /// along it with their islands), and, as `(coordinate, value)`, the lines through the corners
    /// of the rings across it (another outline's corner seen along the cut's axis is a line).
    fn material_breaks(&self, k: usize) -> MaterialBreaks {
        let c = &self.cuts[k];
        let mut corners: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut lines: Vec<(usize, f64)> = Vec::new();
        let mut across = |axis: Axis, ring: &[[f64; 2]]| {
            // The profile coordinate (of the cut's) that runs along `axis` carries no line.
            let along = c.axis.rotate(axis.unrotate([0.0, 0.0, 1.0]));
            let Some(free) = (0..2).find(|&i| along[i].abs() < 0.5) else { return };
            for p in ring {
                let q = c.axis.rotate(axis.unrotate([p[0], p[1], 0.0]));
                lines.push((free, q[free]));
            }
        };
        for e in &self.extrusions {
            let rings: Vec<Vec<[f64; 2]>> =
                std::iter::once(e.traced_outline()).chain((0..e.cutouts.len()).map(|i| e.traced_cutout(i))).collect();
            for ring in &rings {
                if e.axis == c.axis {
                    corners.push(ring.clone());
                } else {
                    across(e.axis, ring);
                }
            }
        }
        for (_, o) in self.cuts.iter().enumerate().filter(|(i, _)| *i != k) {
            for ring in std::iter::once(&o.outline).chain(&o.islands) {
                if o.axis == c.axis {
                    corners.push(ring.clone());
                } else {
                    across(o.axis, ring);
                }
            }
        }
        lines.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
        lines.dedup_by(|x, y| x.0 == y.0 && (x.1 - y.1).abs() <= 1e-9);
        (corners, lines)
    }

    /// The depths through the `k`-th cut at which [`Self::pushed_off_part`] asks whether the part
    /// holds material: just inside each end of every stretch between the levels where the
    /// material across the cut can change (the cut's ends, the box's faces, the other outlines'
    /// and openings' corners, the other cuts' ends and corners, along the cut's axis), and eight
    /// more across each stretch for sides slanting through it (Codex review of #300).
    fn cut_depths(&self, k: usize) -> Vec<f64> {
        let c = &self.cuts[k];
        let tol = self.tol();
        let b = c.axis.index();
        let (from, to) = (c.from, c.to);
        if to - from <= tol {
            return vec![f64::midpoint(from, to)];
        }
        let mut levels = vec![from, to, 0.0, self.size[b]];
        for e in self.extrusions.iter().filter(|e| e.axis != c.axis) {
            let rings = std::iter::once(e.traced_outline()).chain((0..e.cutouts.len()).map(|i| e.traced_cutout(i)));
            for ring in rings {
                levels.extend(ring.iter().map(|p| e.axis.unrotate([p[0], p[1], 0.0])[b]));
            }
        }
        for (_, o) in self.cuts.iter().enumerate().filter(|(i, _)| *i != k) {
            if o.axis == c.axis {
                levels.extend([o.from, o.to]);
            } else {
                levels.extend(o.outline.iter().chain(o.islands.iter().flatten()).map(|p| o.axis.unrotate([p[0], p[1], 0.0])[b]));
            }
        }
        levels.retain(|&l| l >= from && l <= to);
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|x, y| *x - *y <= tol);
        let mut depths = Vec::new();
        for w in levels.windows(2) {
            let (lo, hi) = (w[0] + tol / 2.0, w[1] - tol / 2.0);
            if hi <= lo {
                depths.push(f64::midpoint(w[0], w[1]));
                continue;
            }
            depths.extend((0..=9).map(|j| lo + (hi - lo) * f64::from(j) / 9.0));
        }
        depths
    }

    /// Whether the point `p` (the part's frame) lies in the part's material as the spec
    /// describes it: inside every extrusion's outline and out of its openings (`traced`: each
    /// extrusion's outline and openings with their arc sides traced), and in no cut.
    fn material_at(&self, traced: &[TracedRings], p: Vec3) -> bool {
        self.material_but(traced, p, usize::MAX)
    }

    /// [`Self::material_at`] with the cut numbered `skip` (from 0) left out.
    fn material_but(&self, traced: &[TracedRings], p: Vec3, skip: usize) -> bool {
        (0..3).all(|i| p[i] > 0.0 && p[i] < self.size[i])
            && traced.iter().all(|(axis, outline, cutouts)| {
                let q = axis.rotate(p);
                inside(outline, [q[0], q[1]]) && !cutouts.iter().any(|c| inside(c, [q[0], q[1]]))
            })
            && !self.cuts.iter().enumerate().any(|(k, c)| {
                let q = c.axis.rotate(p);
                k != skip
                    && q[2] >= c.from
                    && q[2] <= c.to
                    && inside(&c.outline, [q[0], q[1]])
                    && !c.islands.iter().any(|i| inside(i, [q[0], q[1]]))
            })
    }

    /// How far a bore inside the part is written on past its end (`hi`: its far end) into the
    /// opening there: half the empty space before the first wall, at most half a millimetre. The
    /// run-on sweeps the bore's whole disc: in each other axis's plane that sweep projects to a
    /// band as wide as the bore, and the first point of any ring side (an extrusion's outline or
    /// opening, a cut's outline or island) inside the band bounds it, as do the box and the
    /// floors of cuts along the bore's own axis. With no side in the swept band its material is
    /// the same all along, so nine points across the disc tell whether it is empty.
    #[allow(clippy::many_single_char_names)] // the hole, its radius, the offset, the run-on
    fn overrun(&self, h: &CombinedHole, hi: bool) -> f64 {
        let traced: Vec<TracedRings> = self
            .extrusions
            .iter()
            .map(|e| (e.axis, e.traced_outline(), (0..e.cutouts.len()).map(|k| e.traced_cutout(k)).collect::<Vec<_>>()))
            .collect();
        let tol = self.tol();
        let (start, sign) = if hi { (h.to, 1.0) } else { (h.from, -1.0) };
        let at = |o: [f64; 2], d: f64| h.axis.unrotate([h.centre[0] + o[0], h.centre[1] + o[1], start + sign * d]);
        let a = h.axis.index();
        let mut first = 1.0_f64;
        let mut cross = |d: f64| {
            if d > tol && d < first {
                first = d;
            }
        };
        cross(sign * (0.0 - start));
        cross(sign * (self.size[a] - start));
        let band = |axis: Axis, rings: Vec<&Vec<[f64; 2]>>, cross: &mut dyn FnMut(f64)| {
            if axis == h.axis {
                return;
            }
            let (q0, q1) = (axis.rotate(at([0.0; 2], 0.0)), axis.rotate(at([0.0; 2], 1.0)));
            let v = [q1[0] - q0[0], q1[1] - q0[1]];
            if (v[0] * v[0] + v[1] * v[1] - 1.0).abs() > 1e-6 {
                return; // the bore's axis is not in this plane
            }
            for ring in rings {
                for (&p, &q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    if let Some(d) = band_entry([p[0] - q0[0], p[1] - q0[1]], [q[0] - q0[0], q[1] - q0[1]], v, h.d / 2.0 + tol, tol) {
                        cross(d);
                    }
                }
            }
        };
        for (axis, outline, cutouts) in &traced {
            band(*axis, std::iter::once(outline).chain(cutouts).collect(), &mut cross);
        }
        for c in &self.cuts {
            if c.axis == h.axis {
                cross(sign * (c.from - start));
                cross(sign * (c.to - start));
            } else {
                band(c.axis, std::iter::once(&c.outline).chain(&c.islands).collect(), &mut cross);
            }
        }
        let r = h.d / 2.0 * 0.99;
        let solid = (0..9).any(|k| {
            let th = std::f64::consts::FRAC_PI_4 * f64::from(k);
            let o = if k == 0 { [0.0, 0.0] } else { [r * th.cos(), r * th.sin()] };
            self.material_at(&traced, at(o, first / 2.0))
        });
        if solid { 0.0 } else { snap_mm(first / 2.0) }
    }

    /// How far a chamfer's cone may run on beyond a mouth inside the part at `at` (end `end`, `c`
    /// deep) through empty space: the largest of 1, ½, ¼ and ⅒ mm over which the widening cone
    /// meets no material, else ⅒ mm.
    fn mouth_overrun(&self, h: &CombinedHole, end: usize, at: f64, c: f64) -> f64 {
        let traced: Vec<TracedRings> = self
            .extrusions
            .iter()
            .map(|e| (e.axis, e.traced_outline(), (0..e.cutouts.len()).map(|k| e.traced_cutout(k)).collect::<Vec<_>>()))
            .collect();
        let sign = if end == 0 { -1.0 } else { 1.0 };
        let clear = |over: f64| {
            (1..=4).all(|i| {
                let d = over * f64::from(i) / 4.0;
                let rho = h.d / 2.0 + c + d;
                (0..24).all(|k| {
                    let th = std::f64::consts::TAU * f64::from(k) / 24.0;
                    [0.0, 0.5, 0.9, 1.0].iter().all(|f| {
                        let p = h.axis.unrotate([h.centre[0] + f * rho * th.cos(), h.centre[1] + f * rho * th.sin(), at + sign * d]);
                        !self.material_at(&traced, p)
                    })
                })
            })
        };
        [1.0, 0.5, 0.25].into_iter().find(|&o| clear(o)).unwrap_or(0.1)
    }

    /// A hole's chamfers as cones cut from the face its mouth opens on (mesh2cad's
    /// `hole_<n>_chamfer`): from 1 mm outside the face, where the 45° cone is 1 mm wider, in to the
    /// hole's circle `hole_<n>_chamfer` deep. Both ends one parameter when they are alike,
    /// `hole_<n>_chamfer_lo` and `_hi` otherwise.
    fn chamfer_features(&self, b: &mut DesignBuilder, n: usize, h: &CombinedHole, across: &[String; 3], length: &str) {
        let a = h.axis.index();
        let [lo, hi] = h.chamfer;
        let one = lo <= 0.0 || hi <= 0.0 || (lo - hi).abs() <= self.tol();
        for (end, c) in h.chamfer.into_iter().enumerate() {
            if c <= 0.0 {
                continue;
            }
            let name = if one { format!("hole_{n}_chamfer") } else { format!("hole_{n}_chamfer_{}", ["lo", "hi"][end]) };
            if !one || end == 0 || lo <= 0.0 {
                b.param(Param::user(name.clone(), c));
            }
            let mut base = across.clone();
            let mut dir = h.axis.dir();
            // The mouth opens on the box's face, or on a face inside the part (a countersink in a
            // plate below a taller part's top), where the hole drilled from the other face ends.
            // The cone starts outside the mouth so it leaves no skin on the face: 1 mm beyond the
            // box's face, and beyond a face inside the part only as far as the space there is
            // empty (a taller feature beside the mouth keeps its material).
            let (over, at) = match h.mouth[end] {
                Some(at) => (self.mouth_overrun(h, end, at, c), Some(at)),
                None => (1.0, None),
            };
            let outside = if end == 0 { format!("- {over}") } else { format!("+ {over}") };
            base[a] = match at {
                Some(at) => {
                    let at_name = if one && h.mouth[1 - end].is_none() {
                        format!("hole_{n}_mouth")
                    } else {
                        format!("hole_{n}_mouth_{}", ["lo", "hi"][end])
                    };
                    b.param(Param::user(at_name.clone(), at));
                    format!("{at_name} {outside}")
                }
                None if end == 0 => "-1".into(),
                None => format!("{length} + 1"),
            };
            if end == 1 {
                dir = dir.map(|v| -v);
            }
            b.feature(
                format!("Hole{n}Chamfer{}", if lo > 0.0 && hi > 0.0 { ["Lo", "Hi"][end] } else { "" }),
                vec![],
                FeatureKind::Cone {
                    base,
                    axis: dir,
                    radius: format!("hole_{n}_d / 2 + {name} + {over}"),
                    top_radius: format!("hole_{n}_d / 2"),
                    height: format!("{name} + {over}"),
                    operation: Operation::Cut,
                },
            );
        }
    }
}

/// A blind hole's taper as a cone cut under its floor (mesh2cad's `chamfer_in`): from the hole's
/// circle where its wall ends, `hole_<n>_depth` in from the face it opens on, in to
/// `hole_<n>_chamfer_in` less in radius, as deep.
fn taper_feature(b: &mut DesignBuilder, n: usize, h: &CombinedHole, across: &[String; 3], length: &str) {
    let a = h.axis.index();
    b.param(Param::user(format!("hole_{n}_chamfer_in"), h.taper));
    let mut base = across.clone();
    let mut dir = h.axis.dir();
    if h.from <= 0.0 {
        base[a] = format!("hole_{n}_depth");
    } else {
        base[a] = format!("{length} - hole_{n}_depth");
        dir = dir.map(|v| -v);
    }
    b.feature(
        format!("Hole{n}Taper"),
        vec![],
        FeatureKind::Cone {
            base,
            axis: dir,
            radius: format!("hole_{n}_d / 2"),
            top_radius: format!("hole_{n}_d / 2 - hole_{n}_chamfer_in"),
            height: format!("hole_{n}_chamfer_in"),
            operation: Operation::Cut,
        },
    );
}

/// How far, in tolerances, an arc's corners may lie off it, as the arc reader takes them.
const ARC_FIT: f64 = 5.0;

/// Two parallel sides and two half circles between them.
struct Slot {
    centre: [f64; 2],
    /// Between the end centres.
    len: f64,
    w: f64,
    /// The long axis from the profile's first axis, in degrees from 0 to under 180.
    angle: f64,
}

impl Slot {
    /// The loop as a slot: with round values where every corner lies within `tol` of that slot, else
    /// as read, within [`ARC_FIT`] of them.
    fn of(corners: &[[f64; 2]], arcs: &[Option<ArcSide>], tol: f64) -> Option<Self> {
        let (first, a, b) = match *arcs {
            [Some(a), None, Some(b), None] => (0, a, b),
            [None, Some(a), None, Some(b)] => (1, a, b),
            _ => return None,
        };
        let d = [a.centre[0] - b.centre[0], a.centre[1] - b.centre[1]];
        let len = d[0].hypot(d[1]);
        if a.cw || b.cw || (a.r - b.r).abs() > ARC_FIT * tol || len <= ARC_FIT * tol {
            return None;
        }
        // The corners from the end at `a` on, along its turn.
        let ends = [0, 1, 2, 3].map(|i| corners[(first + i) % 4]);
        let read = |step: f64, turn: f64, off: f64| {
            let round = |v: f64| (v / step).round() * step;
            let angle = ((d[1].atan2(d[0]).to_degrees() / turn).round() * turn).rem_euclid(180.0);
            let slot = Self {
                centre: [0, 1].map(|k| snap_mm(round(f64::midpoint(a.centre[k], b.centre[k])))),
                len: snap_mm(round(len)),
                w: snap_dim(round(a.r + b.r)),
                angle: (angle * 1e4).round() / 1e4,
            };
            slot.meets(d, &ends, off).then_some(slot)
        };
        read(1e-2, 1e-1, tol).or_else(|| read(1e-3, 1e-2, tol)).or_else(|| read(1e-6, 1e-4, ARC_FIT * tol))
    }

    /// Whether the slot's corners, from the end `d` points to, lie within `off` of `ends`.
    fn meets(&self, d: [f64; 2], ends: &[[f64; 2]; 4], off: f64) -> bool {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let ahead = if d[0] * cos + d[1] * sin > 0.0 { 0.5 } else { -0.5 };
        let (half, r) = (ahead * self.len, ahead * self.w);
        [(half, -r), (half, r), (-half, r), (-half, -r)]
            .iter()
            .zip(ends)
            .all(|((s, t), p)| (p[0] - (self.centre[0] + s * cos - t * sin)).hypot(p[1] - (self.centre[1] + s * sin + t * cos)) <= off)
    }
}

/// An outline with arc sides (and no openings) as a plate's curved outline is sketched: each
/// straight driving side by `outline_<a>_<i>_len`, each arc side by its diameter
/// `outline_<a>_arc_<i>_d`, its centre a free point (see [`polygon_sketch_arcs`]).
fn arc_outline_sketch(b: &mut DesignBuilder, a: char, e: &Extrusion) -> Sketch {
    let arcs = if e.arcs.is_empty() { vec![None; e.outline.len()] } else { e.arcs.clone() };
    arc_loop_sketch(b, &format!("outline_{a}"), &e.outline, &arcs)
}

/// A loop of straight and arc sides, dimensioned by `<prefix>_<i>_len` and `<prefix>_arc_<i>_d`.
pub(super) fn arc_loop_sketch(b: &mut DesignBuilder, prefix: &str, corners: &[[f64; 2]], arcs: &[Option<ArcSide>]) -> Sketch {
    let (dim, arc_equals) = arc_polygon_dim(corners, arcs, &[]);
    let lens = side_len_params(b, prefix, corners, arcs, &[], &dim);
    let arc_params = arc_side_params(b, &format!("{prefix}_arc"), arcs, &dim);
    polygon_sketch_arcs(corners, arcs, &[], &lens, &arc_params, &[], &arc_equals)
}

/// `value` less `origin` (an expression or a number), written without `- 0` or `- -3`,
/// parenthesised where the origin is a compound expression.
fn less(value: String, origin: &str) -> String {
    match origin {
        "0" => value,
        o if o.starts_with('-') => format!("{value} + {}", &o[1..]),
        o if o.chars().any(|c| c == '+' || c == '-' || c == '*' || c == '/' || c.is_whitespace()) => format!("{value} - ({o})"),
        o => format!("{value} - {o}"),
    }
}

#[cfg(test)]
mod arc_tab_tests {
    use super::*;

    /// A disc of radius 10 round (10, 10) as two half arcs.
    fn disc() -> Extrusion {
        let arc = Some(ArcSide { centre: [10.0, 10.0], r: 10.0, cw: false });
        Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 10.0], [20.0, 10.0]],
            cutouts: Vec::new(),
            arcs: vec![arc, arc],
            cutout_arcs: Vec::new(),
        }
    }

    fn on_circle(deg: f64, r: f64) -> [f64; 2] {
        let t = deg.to_radians();
        [10.0 + r * t.cos(), 10.0 + r * t.sin()]
    }

    #[test]
    fn a_cut_running_round_the_rim_is_pushed_out_of_it() {
        let e = disc();
        let ring = e.traced_outline();
        // All round the rim: pushed out whole.
        let rim: Vec<[f64; 2]> = (0..12).map(|k| on_circle(f64::from(k) * 30.0, 10.0)).collect();
        let out = pushed_off_arcs(rim, &e, &ring, 1e-3);
        assert_eq!(out.len(), 12);
        assert!(out.iter().all(|p| ((p[0] - 10.0).hypot(p[1] - 10.0) - 11.0).abs() < 2e-3), "{out:?}");
        // A pocket whose outer side runs along part of the rim: that run pushed out, its ends kept.
        let pocket = vec![on_circle(0.0, 5.0), on_circle(0.0, 10.0), on_circle(30.0, 10.0), on_circle(60.0, 10.0), on_circle(60.0, 5.0)];
        let out = pushed_off_arcs(pocket.clone(), &e, &ring, 1e-3);
        assert_eq!(out.len(), 7, "{out:?}");
        // The same ring from another corner: the run's ends, then its three corners pushed out.
        let k = out
            .iter()
            .position(|&p| (p[0] - pocket[0][0]).abs() < 1e-12 && (p[1] - pocket[0][1]).abs() < 1e-12)
            .expect("first corner kept");
        let ring_from: Vec<[f64; 2]> = (0..7).map(|i| out[(k + i) % 7]).collect();
        assert_eq!((ring_from[0], ring_from[1], ring_from[5], ring_from[6]), (pocket[0], pocket[1], pocket[3], pocket[4]));
        assert!(ring_from[2..5].iter().all(|p| ((p[0] - 10.0).hypot(p[1] - 10.0) - 11.0).abs() < 2e-3), "{out:?}");
        // A spike of the outline out past the run's pushed chords (another arm beside the rim,
        // Codex review of #268): its corners stay outside the push, but the tab would cut it, so
        // the run is left on the arc.
        let mut spiked: Vec<[f64; 2]> = (0..72).filter(|&k| k != 3).map(|k| on_circle(f64::from(k) * 5.0, 10.0)).collect();
        spiked.splice(3..3, [on_circle(14.9, 10.0), on_circle(14.9, 12.0), on_circle(15.1, 12.0), on_circle(15.1, 10.0)]);
        assert_eq!(pushed_off_arcs(pocket.clone(), &e, &spiked, 1e-3), pocket);
        // A segment of the rim, its closing wall across the disc (Codex review of #268): not
        // pushed out whole, which would move the pocket out of the part.
        let segment = vec![on_circle(0.0, 10.0), on_circle(10.0, 10.0), on_circle(20.0, 10.0)];
        assert_eq!(pushed_off_arcs(segment.clone(), &e, &ring, 1e-3), segment);
        // Off the rim: unchanged.
        let inner = vec![on_circle(0.0, 5.0), on_circle(90.0, 5.0), on_circle(180.0, 5.0)];
        assert_eq!(pushed_off_arcs(inner.clone(), &e, &ring, 1e-3), inner);
    }

    /// A cut along a hollow (a bore's or an inside corner's wall): its corners on the wall are pushed towards
    /// the hollow's centre, so that none of them, rounded into the part, leaves a fin standing.
    #[test]
    fn a_cut_running_along_a_hollow_is_pushed_into_it() {
        let hollow = Some(ArcSide { centre: [0.0, 0.0], r: 10.0, cw: true });
        let e = Extrusion {
            axis: Axis::Z,
            outline: vec![[10.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0], [0.0, 10.0]],
            cutouts: Vec::new(),
            arcs: vec![None, None, None, None, hollow],
            cutout_arcs: Vec::new(),
        };
        let at = |deg: f64, r: f64| [r * deg.to_radians().cos(), r * deg.to_radians().sin()];
        let cut = vec![at(30.0, 15.0), at(60.0, 15.0), at(60.0, 10.0), at(45.0, 10.0), at(30.0, 10.0)];
        let out = pushed_off_arcs(cut.clone(), &e, &e.traced_outline(), 1e-3);
        assert_eq!(out.len(), 7, "{out:?}");
        assert!(!out.contains(&cut[3]), "the corner between the run's ends leaves the wall: {out:?}");
        assert_eq!(out.iter().filter(|p| (p[0].hypot(p[1]) - 9.0).abs() < 2e-3).count(), 3, "{out:?}");
    }

    /// A side that meets the part's wall at a flat angle, run on past it off the grid: from the corner it
    /// turns well away from the wall instead of along it.
    #[test]
    fn a_corner_on_a_wall_turns_well_away_from_it() {
        // The part fills y < 10; the cut comes from its left, slanting up to the wall, and a tab stands on it.
        let (far, v, tab) = ([0.0, 9.6], [10.0, 10.0], [10.0, 11.0]);
        let cut = [far, [0.0, 0.0], [20.0, 0.0], [20.0, 11.0], tab, v];
        let empty = |p: [f64; 2]| p[1] > 10.0;
        let out = pushed_off_corners(&cut, |p| (p[0] - v[0]).hypot(p[1] - v[1]) < 1e-9, empty, |_| true, 1e-3);
        assert_eq!(out.len(), 7, "{out:?}");
        assert_eq!(&out[4..], &[tab, [9.293, 10.707], v], "{out:?}");
    }
}
