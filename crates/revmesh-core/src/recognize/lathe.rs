//! Whole-part lathes (roadmap 11.5, RM-035): a part that is one profile turned a full turn about
//! a world axis — a plug, a knob, a spacer, a saucer — written as one sketch of its meridian
//! profile and one `revolve`.
//!
//! The recogniser makes no assumption about the profile. It reads it from the mesh and then
//! checks the whole mesh against it:
//!
//! 1. **Axis.** Each world axis is tried; the part's cross-section must be about as wide as it is
//!    deep, and the axis's position is fitted to the vertices (Gauss–Newton on the vertex rings:
//!    every vertex at one height and one radius lies on one circle about the axis).
//! 2. **No facet spans much of a turn.** Every facet that is not flat across the axis spans at most
//!    [`MAX_SPAN`] about it. A prism whose corners happen to lie on a circle (a square bar, a
//!    hexagon) fails here; its sides each span a quarter or a sixth of the turn.
//! 3. **Meridian.** The mesh is cut by a plane through the axis. Each cut point lies on a mesh
//!    edge; it is placed in the meridian half-plane at the edge's own (radius, height) blend, so a
//!    ring edge gives the ring's exact radius, not the shorter chord a plane cut of a faceted
//!    surface would. The loop on one side of the axis (closed along the axis where the part is
//!    solid there) orders the profile.
//! 4. **Sides.** The mesh's own vertices, which lie on the surface, are placed along that loop
//!    and resampled evenly between its sharp corners ([`exact_meridian`]), read as straight, arc
//!    and spline sides (`plate::outline_sides`) and refitted to the vertices ([`refine`]): lines
//!    square to the axes where they nearly are, a round between two lines tangent to both, every
//!    corner where its sides meet.
//! 5. **Every vertex and edge lies on the sides** within the fit tolerance ([`fit_tol`]): a
//!    flat, a slot, a pin or a hole off the axis has vertices off them; a round prism's side edges
//!    run off them between its caps.
//! 6. **Volume.** The profile turned by Pappus' rule must match the mesh's volume within the one
//!    volume gate.
//!
//! Tried right after the prisms, so a part they take (a cylinder is an extruded circle, too)
//! keeps its result, and before the slower recognisers, which a turned part would otherwise pay
//! seconds for (`recognize_inner`).

#![allow(clippy::many_single_char_names)] // points a, b, c, radii r, heights h, as in the geometry

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;

use super::axis::Axis;
use super::lathe_holes::{LatheHole, add_margins, find_holes, holes_volume, join_through_air, plane_angles};
use super::spec::{ArcSide, SplineSide};
use super::to_design::{arc_polygon_dim, arc_side_params, dimensioned_polygon_params, side_len_params, spline_side_params};
use crate::design::{
    Design, DesignBuilder, FeatureKind, Operation, Param, Plane, Profiles, RevolveAxis, fmt_number, polygon_sketch_arcs,
    polygon_sketch_dimensioned,
};
use crate::geom2d::P2;
use crate::i18n::Locale;
use crate::mesh::{Mesh, Vec3, snap_dim, snap_mm};

/// The widest turn about the axis one facet of a turned surface may span: a lathe's facets are
/// narrow panels. A square bar's sides span 90°, a hexagon's 60°; a 12-gon's 30° pass here and
/// fail the volume gate (4.5 % short of the circle).
const MAX_SPAN: f64 = 31.0 * PI / 180.0;

/// The cosine of the steepest slope (10°) at which a facet still counts as lying across the
/// axis for the span test.
const GENTLE_COS: f64 = 0.984_807_753_012_208;

/// How far the two widths of the cross-section may differ, as a share of the radius: a faceted
/// circle's widths differ by up to its sagitta (0.5 % at 32 facets), plus [`vertex_tol`].
const ROUND_SHARE: f64 = 0.02;

/// How finely arc sides are faceted (per quarter turn) for the volume: far below the gate.
const VOLUME_SEGMENTS: usize = 256;

/// How finely arc sides are faceted for the volume the holes take out (a small share of the part).
const HOLE_VOLUME_SEGMENTS: usize = 32;

/// A part turned about a world axis: the meridian profile, counter-clockwise in `(r, h)` — the
/// distance from the axis and the height along it from the part's low end — with arc and spline
/// sides, as an outline's.
#[derive(Debug, Clone, PartialEq)]
pub struct LatheSpec {
    /// The world axis the profile turns about.
    pub axis: Axis,
    /// The profile's corners in `(r, h)`, counter-clockwise, `r >= 0`, the lowest `h` 0.
    pub corners: Vec<P2>,
    /// `arcs[i]` is the arc side from corner `i` to corner `i + 1`; empty when every side is
    /// straight.
    pub arcs: Vec<Option<ArcSide>>,
    /// `splines[i]` is the spline side from corner `i` to corner `i + 1`; empty when none is.
    pub splines: Vec<Option<SplineSide>>,
    /// Straight round holes through the turned part that are no part of the turn (bolt holes,
    /// cross holes; issue #290), in the lathe's frame; empty for a plain lathe.
    pub holes: Vec<LatheHole>,
}

impl LatheSpec {
    /// The arc sides, parallel to `corners`; empty when every side is straight.
    #[must_use]
    pub fn arc_sides(&self) -> &[Option<ArcSide>] {
        if self.arcs.len() == self.corners.len() { &self.arcs } else { &[] }
    }

    /// The spline sides, parallel to `corners`; empty when none is a spline.
    #[must_use]
    pub fn spline_sides(&self) -> &[Option<SplineSide>] {
        if self.splines.len() == self.corners.len() { &self.splines } else { &[] }
    }

    /// The profile as a dense polygon (arcs and splines faceted finely).
    fn polygon(&self) -> Vec<P2> {
        crate::synth::faceted_polygon(&self.corners, self.arc_sides(), self.spline_sides(), VOLUME_SEGMENTS)
    }

    /// The turned volume in mm³ (Pappus: `2π ∬ r dA` over the profile).
    #[must_use]
    pub fn volume(&self) -> f64 {
        let poly = self.polygon();
        let turned = turned_volume(&poly);
        if self.holes.is_empty() {
            return turned;
        }
        let coarse = crate::synth::faceted_polygon(&self.corners, self.arc_sides(), self.spline_sides(), HOLE_VOLUME_SEGMENTS);
        let n = self.corners.len();
        let min_side = (0..n).map(|i| crate::geom2d::distance(self.corners[i], self.corners[(i + 1) % n])).fold(f64::INFINITY, f64::min);
        turned - holes_volume(&coarse, &self.holes, min_side)
    }

    /// The largest diameter and the length along the axis.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        let poly = self.polygon();
        let r = poly.iter().map(|p| p[0]).fold(0.0, f64::max);
        let h = poly.iter().map(|p| p[1]).fold(0.0, f64::max);
        (2.0 * r, h)
    }

    /// The import summary: "A Ø d x h mm part turned about Z", "… with 5 holes".
    #[must_use]
    pub fn describe_in(&self, locale: Locale) -> String {
        let (d, h) = self.size();
        let [d, h] = [d, h].map(|v| locale.decimal(&fmt_number(snap_mm(v))));
        let part = locale.format("summary.lathe", &[("d", &d), ("h", &h), ("axis", &self.axis.letter())]);
        let holes = match self.holes.len() {
            0 => return part,
            1 => locale.text("summary.hole.one").to_owned(),
            n => locale.format("summary.hole.other", &[("n", &n)]),
        };
        locale.format("summary.with", &[("plate", &part), ("parts", &holes)])
    }

    /// The profile point `(r, h)` in the sketch's coordinates on the plane the sketch lies on
    /// ([`Self::plane`]), with the axis on the world axis through the origin: an orientation-
    /// preserving map, so the counter-clockwise profile stays counter-clockwise.
    fn sketch_point(&self, p: P2) -> P2 {
        match self.axis {
            // XZ: sketch (x, y) is world (X, -Z); the profile lies at X = -r, Z = h.
            Axis::Z => [-p[0], -p[1]],
            // XY: world (X, Y); along X the profile lies at X = h, Y = -r.
            Axis::X => [p[1], -p[0]],
            // XY: the profile lies at X = r, Y = h.
            Axis::Y => p,
        }
    }

    /// The origin plane holding the axis that the sketch lies on.
    fn plane(&self) -> &'static str {
        match self.axis {
            Axis::Z => "XZ",
            Axis::X | Axis::Y => "XY",
        }
    }

    /// The lathe as a parametric history with its axis through the world point `at` (the point
    /// on the axis level with the part's low end): user parameters `profile_<i>_len` per driving
    /// straight side and `arc_<i>_d` per arc side, as an extruded outline's (see
    /// `ProfileSpec::to_design_on`), and `revolve_0` (where the part starts along the axis);
    /// a sketch of the profile on the origin plane holding the axis, one `revolve` of it a full
    /// turn about the world axis, and a move to where the part is.
    #[must_use]
    pub fn to_design_at(&self, name: &str, at: Vec3) -> Design {
        let mut b = DesignBuilder::new(name);
        let a = self.axis.index();
        b.param(Param::user("revolve_0", snap_mm(at[a])));
        let corners: Vec<P2> = self.corners.iter().map(|p| self.sketch_point(*p).map(snap_dim)).collect();
        let arcs: Vec<Option<ArcSide>> =
            self.arc_sides().iter().map(|arc| arc.map(|arc| ArcSide { centre: self.sketch_point(arc.centre), ..arc })).collect();
        let splines: Vec<Option<SplineSide>> = self
            .spline_sides()
            .iter()
            .map(|s| s.as_ref().map(|s| SplineSide { pts: s.pts.iter().map(|p| self.sketch_point(*p)).collect() }))
            .collect();
        let has_curved = arcs.iter().any(Option::is_some) || splines.iter().any(Option::is_some);
        let sketch = if has_curved {
            let (dim, arc_equals) = arc_polygon_dim(&corners, &arcs, &splines);
            let lens = side_len_params(&mut b, "profile", &corners, &arcs, &splines, &dim);
            let arc_params = arc_side_params(&mut b, "arc", &arcs, &dim);
            let spline_params = spline_side_params(&mut b, "spline", &splines);
            polygon_sketch_arcs(&corners, &arcs, &splines, &lens, &arc_params, &spline_params, &arc_equals)
        } else {
            // The lengths with the angle they assume: a taper keeps its slope when a length changes.
            let (lens, angle) = dimensioned_polygon_params(&mut b, "profile", &corners);
            polygon_sketch_dimensioned(&corners, &lens, angle.as_ref())
        };
        // The profile is held on the axis, so an edit of its dimensions cannot move it off or
        // across: a solid profile's corner on the axis at its low end is pinned to the sketch
        // origin (its side along the axis stays straight up the axis), a bored profile's low
        // inner corner is dimensioned from the axis by `revolve_r` (the bore's radius).
        let mut sketch = sketch;
        if let Some(i) = corners.iter().position(|p| p[0].abs() <= 1e-9 && p[1].abs() <= 1e-9) {
            sketch.pin_to_origin(i + 1);
        } else if let Some(i) = (0..self.corners.len())
            .filter(|&i| self.corners[i][1].abs() <= 1e-9)
            .min_by(|&i, &j| self.corners[i][0].total_cmp(&self.corners[j][0]))
        {
            let r = snap_dim(self.corners[i][0]);
            b.param(Param::user("revolve_r", r));
            let model = b.next_model_param_name();
            b.param(Param::model(&model, "revolve_r"));
            sketch.dimension_from_origin(i + 1, self.axis == Axis::X, r, model);
        }
        let sketch = b.feature("Sketch1", vec![], FeatureKind::Sketch { plane: Plane::Origin { name: self.plane() }, sketch });
        let axis = match self.axis {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        };
        b.feature(
            "Revolve1",
            vec!["Body1".into()],
            FeatureKind::Revolve {
                sketch,
                profiles: Profiles::All,
                axis: RevolveAxis::World { axis },
                angle: "360 deg".into(),
                operation: Operation::NewBody,
            },
        );
        let mut translate = at.map(|c| fmt_number(snap_mm(c)));
        translate[a] = "revolve_0".into();
        b.feature("Move1", vec![], FeatureKind::Move { bodies: vec!["Body1".into()], translate, turn: None });
        // The holes, cut as cylinders in place: the lathe frame's x, y, z are the world's
        // u, v (across the axis, from it) and a (along it, from the low end).
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        let world = |p: Vec3| {
            let mut w = at;
            w[u] += p[0];
            w[v] += p[1];
            w[a] += p[2];
            w
        };
        for (k, hole) in self.holes.iter().enumerate() {
            let n = k + 1;
            b.param(Param::user(format!("hole_{n}_d"), snap_dim(2.0 * hole.radius)));
            b.param(Param::user(format!("hole_{n}_len"), snap_mm(hole.length)));
            // Across the axis in place; along it from `revolve_0`, so the holes move with the
            // part when its placement is edited.
            let mut base = world(hole.origin).map(|c| fmt_number(snap_mm(c)));
            let z = snap_mm(hole.origin[2]);
            base[a] = if z < 0.0 { format!("revolve_0 - {}", fmt_number(-z)) } else { format!("revolve_0 + {}", fmt_number(z)) };
            let mut dir = [0.0; 3];
            dir[u] = hole.dir[0];
            dir[v] = hole.dir[1];
            dir[a] = hole.dir[2];
            b.feature(
                format!("Hole{n}"),
                vec![],
                FeatureKind::Cylinder {
                    base,
                    axis: dir.map(|c| if c.abs() < 1e-12 { 0.0 } else { c }),
                    radius: format!("hole_{n}_d / 2"),
                    height: format!("hole_{n}_len"),
                    operation: Operation::Cut,
                },
            );
        }
        b.build()
    }
}

/// `2π ∬ r dA` over the counter-clockwise polygon `poly` in `(r, h)`.
fn turned_volume(poly: &[P2]) -> f64 {
    let n = poly.len();
    let mut sum = 0.0;
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        sum += (p[0] * q[1] - q[0] * p[1]) * (p[0] + q[0]);
    }
    2.0 * PI * sum / 6.0
}

/// How far a vertex may lie off the profile: the recognition tolerance, with a floor for
/// single-precision exports.
fn vertex_tol(tol: f64) -> f64 {
    (4.0 * tol).max(0.005)
}

/// How far the profile's sides may stray from the meridian's points, and the vertices from the
/// sides: a plane cut of a faceted curved surface runs along chords, up to the exporter's chord
/// tolerance (SolidCraft's standard quality: 2e-4 of the body's size) inside the surface.
fn fit_tol(tol: f64, scale: f64) -> f64 {
    vertex_tol(tol).max(CHORD_SHARE * scale)
}

/// The chord tolerance allowed, as a share of the part's size.
const CHORD_SHARE: f64 = 5e-4;

/// The mesh's corners, each once (bit-equal coordinates are one corner), and each facet's three
/// corner indices.
fn indexed(mesh: &Mesh) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let mut at: HashMap<[u64; 3], u32> = HashMap::with_capacity(mesh.triangles.len());
    let mut points: Vec<Vec3> = Vec::new();
    let tris = mesh
        .triangles
        .iter()
        .map(|t| {
            t.map(|p| {
                *at.entry(p.map(f64::to_bits)).or_insert_with(|| {
                    points.push(p);
                    u32::try_from(points.len() - 1).unwrap_or(u32::MAX)
                })
            })
        })
        .collect();
    (points, tris)
}

/// A world axis frame: the axis index `a`, the two across it `u` and `v`, and the axis's position
/// `(cu, cv)` across it.
#[derive(Debug, Clone, Copy)]
struct Frame {
    a: usize,
    u: usize,
    v: usize,
    c: P2,
}

impl Frame {
    fn new(axis: Axis, c: P2) -> Self {
        let a = axis.index();
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        Self { a, u, v, c }
    }

    /// The point's offset from the axis across it.
    fn across(&self, p: Vec3) -> P2 {
        [p[self.u] - self.c[0], p[self.v] - self.c[1]]
    }

    /// The point's distance from the axis and height along it.
    fn rh(&self, p: Vec3) -> P2 {
        let d = self.across(p);
        [d[0].hypot(d[1]), p[self.a]]
    }
}

/// The axis's position across `axis`, fitted to the vertices: starting from the middle of the
/// bounding box, Gauss–Newton steps make every group of vertices at one height and about one
/// radius as round as can be about it. `None` when the fit runs off.
fn fit_centre(points: &[Vec3], axis: Axis, start: P2, radius: f64, vtol: f64) -> Option<P2> {
    let mut frame = Frame::new(axis, start);
    for step in 0..6 {
        // Groups of vertices: one height, one radius bucket. The bucket narrows as the centre
        // settles, so two close rings at one height part again.
        let rq = (ROUND_SHARE * radius / f64::from(1u32 << (2 * step).min(16))).max(vtol);
        let mut groups: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
        for (i, p) in points.iter().enumerate() {
            let [r, h] = frame.rh(*p);
            if r <= vtol {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)] // bucket indices of a bounded part
            let key = ((h / vtol).round() as i64, (r / rq).round() as i64);
            groups.entry(key).or_default().push(i);
        }
        // Normal equations of r_i - mean_g(r) over the centre: J_i = -(unit radial), centred
        // per group (the group's own radius is eliminated).
        let (mut jtj, mut jtr) = ([[0.0; 2]; 2], [0.0; 2]);
        for members in groups.values().filter(|m| m.len() >= 3) {
            let rows: Vec<(P2, f64)> = members
                .iter()
                .map(|&i| {
                    let d = frame.across(points[i]);
                    let r = d[0].hypot(d[1]);
                    ([-d[0] / r, -d[1] / r], r)
                })
                .collect();
            let k = rows.len() as f64;
            let mj = rows.iter().fold([0.0, 0.0], |s, (j, _)| [s[0] + j[0] / k, s[1] + j[1] / k]);
            let mr = rows.iter().map(|(_, r)| r / k).sum::<f64>();
            for (j, r) in &rows {
                let (j, e) = ([j[0] - mj[0], j[1] - mj[1]], r - mr);
                for x in 0..2 {
                    for y in 0..2 {
                        jtj[x][y] += j[x] * j[y];
                    }
                    jtr[x] += j[x] * e;
                }
            }
        }
        let det = jtj[0][0] * jtj[1][1] - jtj[0][1] * jtj[1][0];
        if det.abs() < 1e-12 {
            return (step > 0).then_some(frame.c);
        }
        let dc = [-(jtj[1][1] * jtr[0] - jtj[0][1] * jtr[1]) / det, -(jtj[0][0] * jtr[1] - jtj[1][0] * jtr[0]) / det];
        if !(dc[0].is_finite() && dc[1].is_finite()) || dc[0].hypot(dc[1]) > ROUND_SHARE * radius + vtol {
            return None;
        }
        frame.c = [frame.c[0] + dc[0], frame.c[1] + dc[1]];
        if dc[0].hypot(dc[1]) < 1e-9 * radius.max(1.0) {
            break;
        }
    }
    Some(frame.c)
}

/// The angular span of a facet about the axis: the smallest arc holding its corners that lie off
/// the axis. 0 when fewer than two do.
fn span(across: [P2; 3], vtol: f64) -> f64 {
    let mut angles: Vec<f64> = across.iter().filter(|d| d[0].hypot(d[1]) > vtol).map(|d| d[1].atan2(d[0])).collect();
    if angles.len() < 2 {
        return 0.0;
    }
    angles.sort_by(f64::total_cmp);
    let mut gap = 2.0 * PI - (angles[angles.len() - 1] - angles[0]);
    for w in angles.windows(2) {
        gap = gap.max(w[1] - w[0]);
    }
    2.0 * PI - gap
}

/// The meridian profile: the loops a plane through the axis cuts from the mesh, in signed
/// `(ρ, h)` (ρ the distance from the axis, negative on the far side), each cut point at its mesh
/// edge's own `(r, h)` blend. `dir` is the plane's direction across the axis.
fn meridian_loops(points: &[Vec3], tris: &[[u32; 3]], frame: &Frame, dir: P2) -> Option<Vec<Vec<P2>>> {
    // Signed distance from the plane (normal: axis x dir, across the axis), side along `dir`,
    // radius and height of every corner.
    let normal = [-dir[1], dir[0]];
    let d: Vec<f64> = points.iter().map(|p| crate::geom2d::dot(frame.across(*p), normal)).collect();
    let s: Vec<f64> = points.iter().map(|p| crate::geom2d::dot(frame.across(*p), dir)).collect();
    let rh: Vec<P2> = points.iter().map(|p| frame.rh(*p)).collect();
    let side = |i: u32| d[i as usize] >= 0.0;
    let mut cut: HashMap<(u32, u32), P2> = HashMap::new();
    let mut next: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
    let mut crossing = |i: u32, j: u32| -> (u32, u32) {
        let (lo, hi) = (i.min(j), i.max(j));
        cut.entry((lo, hi)).or_insert_with(|| {
            let (a, b) = (lo as usize, hi as usize);
            let t = d[a] / (d[a] - d[b]);
            let lerp = |x: f64, y: f64| x + t * (y - x);
            let r = lerp(rh[a][0], rh[b][0]);
            let rho = if lerp(s[a], s[b]) >= 0.0 { r } else { -r };
            [rho, lerp(rh[a][1], rh[b][1])]
        });
        (lo, hi)
    };
    for t in tris {
        if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
            continue;
        }
        let ends: Vec<(u32, u32)> =
            (0..3).filter(|&k| side(t[k]) != side(t[(k + 1) % 3])).map(|k| crossing(t[k], t[(k + 1) % 3])).collect();
        if let [p, q] = ends[..] {
            next.entry(p).or_default().push(q);
            next.entry(q).or_default().push(p);
        }
    }
    // A corner on the plane (a pole on the axis lies on every plane through it) ends the cut
    // through the facets on each side of it at one point: open ends in one place are joined.
    let mut ends: Vec<(u32, u32)> = next.iter().filter(|(_, n)| n.len() == 1).map(|(k, _)| *k).collect();
    ends.sort_unstable();
    let mut joined = vec![false; ends.len()];
    for i in 0..ends.len() {
        if joined[i] {
            continue;
        }
        let near = (i + 1..ends.len()).find(|&j| !joined[j] && crate::geom2d::distance(cut[&ends[i]], cut[&ends[j]]) <= 1e-9);
        if let Some(j) = near {
            joined[i] = true;
            joined[j] = true;
            next.entry(ends[i]).or_default().push(ends[j]);
            next.entry(ends[j]).or_default().push(ends[i]);
        }
    }
    if next.values().any(|n| n.len() != 2) {
        return None;
    }
    let mut seen: HashMap<(u32, u32), bool> = HashMap::with_capacity(next.len());
    let mut keys: Vec<(u32, u32)> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut loops = Vec::new();
    for start in keys {
        if seen.contains_key(&start) {
            continue;
        }
        let mut ring = Vec::new();
        let (mut prev, mut at) = (start, start);
        loop {
            seen.insert(at, true);
            ring.push(cut[&at]);
            let n = &next[&at];
            let step = if n[0] == prev && n[1] != prev { n[1] } else { n[0] };
            prev = at;
            at = step;
            if at == start {
                break;
            }
            if seen.contains_key(&at) {
                return None;
            }
        }
        loops.push(ring);
    }
    Some(loops)
}

/// The part of `ring` with `ρ >= 0`, closed along the axis, when the ring crosses the axis exactly
/// twice. `None` otherwise.
fn clip_to_axis(ring: &[P2]) -> Option<Vec<P2>> {
    let n = ring.len();
    let mut out = Vec::with_capacity(n + 2);
    let mut crossings = 0;
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        if p[0] >= 0.0 {
            out.push(p);
        }
        if (p[0] >= 0.0) != (q[0] >= 0.0) {
            let t = p[0] / (p[0] - q[0]);
            out.push([0.0, p[1] + t * (q[1] - p[1])]);
            crossings += 1;
        }
    }
    (crossings == 2).then_some(out)
}

/// The profile half-polygon from the meridian loops: the one loop on the near side of the axis
/// (a part with a bore) or the one loop across it, clipped to the near side; with `islands`, the
/// largest such loop, every other lying inside it.
fn profile(loops: Vec<Vec<P2>>, vtol: f64, islands: bool) -> Option<Vec<P2>> {
    let mut near: Vec<Vec<P2>> = Vec::new();
    for ring in loops {
        let lo = ring.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let hi = ring.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        if hi <= vtol {
            continue; // the mirror image on the far side
        }
        near.push(if lo >= -vtol { ring.into_iter().map(|p| [p[0].max(0.0), p[1]]).collect() } else { clip_to_axis(&ring)? });
    }
    if islands && near.len() > 1 {
        // A part with holes (issue #290): the cut through a hole round the axis is an island in
        // the profile, which the hole cuts again. The outer loop is the profile; every other loop
        // must lie inside it (the volume gate checks that the holes explain them).
        near.sort_by(|a, b| crate::geom2d::signed_area(b).abs().total_cmp(&crate::geom2d::signed_area(a).abs()));
        let outer = near[0].clone();
        let inside = |p: P2| super::lathe_holes::in_profile(&outer, p);
        if !near[1..].iter().all(|ring| ring.iter().all(|p| inside(*p) || segment_distance(*p, [0.0, p[1]], [0.0, p[1]]) <= vtol)) {
            return None;
        }
        near.truncate(1);
    }
    let [mut poly] = <[Vec<P2>; 1]>::try_from(near).ok()?;
    // Corners one on the other (a cut through a corner) and counter-clockwise.
    poly.dedup_by(|a, b| crate::geom2d::distance(*a, *b) <= 1e-9);
    while poly.len() > 1 && crate::geom2d::distance(poly[0], poly[poly.len() - 1]) <= 1e-9 {
        poly.pop();
    }
    if poly.len() < 3 {
        return None;
    }
    if crate::geom2d::signed_area(&poly) < 0.0 {
        poly.reverse();
    }
    Some(poly)
}

/// Whether every point of `pts` lies within `vtol` of the closed polygon `poly`. Segments are
/// binned by height so each point is checked against its neighbourhood only.
fn all_on(pts: &[P2], poly: &[P2], vtol: f64) -> bool {
    let n = poly.len();
    let lo = poly.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - vtol;
    let hi = poly.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + vtol;
    let bins = 512usize;
    let width = ((hi - lo) / bins as f64).max(1e-12);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to the bin range
    let bin = |h: f64| (((h - lo) / width).floor().max(0.0) as usize).min(bins - 1);
    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); bins];
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        for cell in &mut grid[bin(p[1].min(q[1]) - vtol)..=bin(p[1].max(q[1]) + vtol)] {
            cell.push(i);
        }
    }
    pts.iter().all(|p| {
        if p[1] < lo || p[1] > hi {
            return false;
        }
        grid[bin(p[1])].iter().any(|&i| segment_distance(*p, poly[i], poly[(i + 1) % n]) <= vtol)
    })
}

/// The part's size over this is the step the meridian is resampled at (see [`exact_meridian`]).
const RESAMPLE_STEPS: f64 = 200.0;

/// The smallest turn of a sharp corner of the meridian: a curve's resampled facets turn far less.
const CORNER_TURN: f64 = 20.0 * PI / 180.0;

/// The point at arc length `s` along the open polyline `run` (its cumulative lengths `len`).
fn at_length(run: &[P2], len: &[f64], s: f64) -> P2 {
    let k = len.partition_point(|&l| l < s).clamp(1, run.len() - 1);
    let (a, b) = (run[k - 1], run[k]);
    let t = if len[k] > len[k - 1] { (s - len[k - 1]) / (len[k] - len[k - 1]) } else { 0.0 };
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// The meridian through the mesh's own vertices, evenly resampled. The plane cut `poly` runs along
/// chords where a curved surface is meshed unevenly (SolidCraft's shaped meshes, say), which no
/// circle fits; the vertices lie on the surface. Each vertex `(r, h)` in `rh` within `ftol` of the
/// cut is placed by its arc length along it, so the dense run of exact points follows the profile;
/// the run is cut at its sharp corners (a turn of [`CORNER_TURN`] or more across a `step` on either
/// side) and each piece resampled at about `step`, so a curve's facets are of one length again, as
/// `plate::outline_sides` reads arcs. `None` when too few vertices lie on the cut.
fn exact_meridian(poly: &[P2], rh: &[P2], ftol: f64, step: f64) -> Option<(Vec<P2>, Vec<P2>)> {
    let n = poly.len();
    let mut cum = vec![0.0; n + 1];
    for i in 0..n {
        cum[i + 1] = cum[i] + crate::geom2d::distance(poly[i], poly[(i + 1) % n]);
    }
    let total = cum[n];
    // Every vertex by its arc length along the cut (binned by height, as in `all_on`), and the
    // cut's own points on the axis (a solid cap's centre need not be a vertex).
    let lo = poly.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - ftol;
    let hi = poly.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + ftol;
    let bins = 512usize;
    let width = ((hi - lo) / bins as f64).max(1e-12);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to the bin range
    let bin = |h: f64| (((h - lo) / width).floor().max(0.0) as usize).min(bins - 1);
    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); bins];
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        for cell in &mut grid[bin(p[1].min(q[1]) - ftol)..=bin(p[1].max(q[1]) + ftol)] {
            cell.push(i);
        }
    }
    let mut placed: Vec<(f64, P2)> = poly.iter().enumerate().filter(|(_, p)| p[0] <= ftol).map(|(i, p)| (cum[i], *p)).collect();
    for p in rh {
        if p[1] < lo || p[1] > hi {
            continue;
        }
        let best =
            grid[bin(p[1])].iter().map(|&i| (i, segment_distance(*p, poly[i], poly[(i + 1) % n]))).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, d)) = best
            && d <= ftol
        {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let ab = crate::geom2d::sub(b, a);
            let l2 = crate::geom2d::dot(ab, ab);
            let t = if l2 > 0.0 { (crate::geom2d::dot(crate::geom2d::sub(*p, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            placed.push((cum[i] + t * l2.sqrt(), *p));
        }
    }
    if placed.len() < 3 {
        return None;
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One point per spot: the ring vertices repeat every point many times.
    let mut dense: Vec<P2> = Vec::with_capacity(placed.len());
    for (_, p) in placed {
        if dense.last().is_none_or(|q: &P2| crate::geom2d::distance(*q, p) > ftol / 4.0) {
            dense.push(p);
        }
    }
    while dense.len() > 3 && crate::geom2d::distance(dense[0], dense[dense.len() - 1]) <= ftol / 4.0 {
        dense.pop();
    }
    if dense.len() < 3 || total <= 0.0 {
        return None;
    }
    let out = resample(&dense, ftol, step)?;
    Some((out, dense))
}

/// The closed run of exact points `dense` cut at its sharp corners (a turn of [`CORNER_TURN`] or
/// more across a `step` on either side, the largest turn of a cluster) and each piece between two
/// corners resampled at about `step` (a straight piece as its two ends). `None` without a corner.
fn resample(dense: &[P2], ftol: f64, step: f64) -> Option<Vec<P2>> {
    let m = dense.len();
    // Sharp corners: where the direction to the points a step back and a step ahead turns.
    let reach = |i: usize, forward: bool| -> P2 {
        let mut k = i;
        for _ in 0..m {
            k = if forward { (k + 1) % m } else { (k + m - 1) % m };
            if crate::geom2d::distance(dense[k], dense[i]) >= step || k == i {
                break;
            }
        }
        dense[k]
    };
    let turn_at = |i: usize| {
        let (a, b, c) = (reach(i, false), dense[i], reach(i, true));
        let (u, w) = (crate::geom2d::sub(b, a), crate::geom2d::sub(c, b));
        crate::geom2d::cross(u, w).atan2(crate::geom2d::dot(u, w)).abs()
    };
    let turns: Vec<f64> = (0..m).map(turn_at).collect();
    // Each sharp corner once: the point of largest turn among its neighbours within a step.
    let corner: Vec<bool> = (0..m)
        .map(|i| {
            turns[i] >= CORNER_TURN && {
                let mut best = true;
                for forward in [false, true] {
                    let mut k = i;
                    for _ in 0..m {
                        k = if forward { (k + 1) % m } else { (k + m - 1) % m };
                        if k == i || crate::geom2d::distance(dense[k], dense[i]) >= step {
                            break;
                        }
                        if turns[k] > turns[i] || (turns[k] >= turns[i] && k < i) {
                            best = false;
                        }
                    }
                }
                best
            }
        })
        .collect();
    let corners: Vec<usize> = (0..m).filter(|&i| corner[i]).collect();
    if corners.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for (j, &start) in corners.iter().enumerate() {
        let end = corners[(j + 1) % corners.len()];
        let mut run = vec![dense[start]];
        let mut k = start;
        loop {
            k = (k + 1) % m;
            run.push(dense[k]);
            if k == end {
                break;
            }
        }
        let mut len = vec![0.0; run.len()];
        for i in 1..run.len() {
            len[i] = len[i - 1] + crate::geom2d::distance(run[i - 1], run[i]);
        }
        let l = len[run.len() - 1];
        let straight = run.iter().all(|p| segment_distance(*p, run[0], run[run.len() - 1]) <= ftol);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a small positive count
        let pieces = if straight { 1 } else { ((l / step).round() as usize).clamp(3, 4096) };
        out.push(run[0]);
        for p in 1..pieces {
            out.push(at_length(&run, &len, l * p as f64 / pieces as f64));
        }
    }
    Some(out)
}

/// One side of the profile as fitted to the exact points: a line through `p` along the unit `d`,
/// or a circle.
#[derive(Debug, Clone, Copy)]
enum Side {
    Line { p: P2, d: P2 },
    Circle { c: P2, r: f64 },
}

/// The sides refitted to the exact meridian points `dense` and their corners recomputed where
/// the sides meet. The resampled run places each corner at its nearest sample, up to half a step
/// off; refitted, a line keeps its direction (snapped square to the axes within
/// [`SQUARE_SIN`]), a fillet between two lines touches both, and each corner is where its two
/// sides meet (a tangent point where they touch). Unchanged when a side has too few points, or
/// when a corner would move by more than `step` (and eight times `ftol`).
fn refine(corners: &mut [P2], arcs: &mut [Option<ArcSide>], dense: &[P2], ftol: f64, step: f64) {
    let n = corners.len();
    if arcs.len() != n {
        return;
    }
    let near_ends = |p: P2, a: P2, b: P2| {
        let margin = (crate::geom2d::distance(a, b) / 4.0).max(ftol);
        crate::geom2d::distance(p, a) < margin || crate::geom2d::distance(p, b) < margin
    };
    let mut sides: Vec<Side> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let side = if let Some(arc) = arcs[i] {
            let on: Vec<P2> = dense
                .iter()
                .copied()
                .filter(|p| ((crate::geom2d::distance(*p, arc.centre) - arc.r).abs() <= 2.0 * ftol) && !near_ends(*p, a, b))
                .filter(|p| {
                    // Within the arc's sweep from a.
                    let sweep = arc.sweep(a, b);
                    let part = arc.sweep(a, *p);
                    if sweep >= 0.0 { part >= 0.0 && part <= sweep } else { part <= 0.0 && part >= sweep }
                })
                .collect();
            match (on.len() >= 3).then(|| crate::plate::fit_circle(&on)).flatten() {
                Some((c, r)) if (r - arc.r).abs() <= 4.0 * ftol => Side::Circle { c, r },
                _ => Side::Circle { c: arc.centre, r: arc.r },
            }
        } else {
            let on: Vec<P2> = dense.iter().copied().filter(|p| segment_distance(*p, a, b) <= 2.0 * ftol && !near_ends(*p, a, b)).collect();
            let mut d = crate::geom2d::sub(b, a);
            let mut p = a;
            if on.len() >= 2 {
                // Total least squares: the mean and the principal direction.
                let k = on.len() as f64;
                let m = on.iter().fold([0.0, 0.0], |s, q| [s[0] + q[0] / k, s[1] + q[1] / k]);
                let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
                for q in &on {
                    let (x, y) = (q[0] - m[0], q[1] - m[1]);
                    sxx += x * x;
                    sxy += x * y;
                    syy += y * y;
                }
                let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
                let fitted = [angle.cos(), angle.sin()];
                d = if crate::geom2d::dot(fitted, d) < 0.0 { [-fitted[0], -fitted[1]] } else { fitted };
                p = m;
            }
            let len = d[0].hypot(d[1]);
            let mut d = [d[0] / len, d[1] / len];
            // Square to the axes when it nearly is: a cap or a cylinder.
            for k in 0..2 {
                if d[k].abs() <= SQUARE_SIN {
                    d[k] = 0.0;
                    d[1 - k] = d[1 - k].signum();
                    // Through the mean of the side's points, square.
                    p[1 - k] = if on.is_empty() {
                        f64::midpoint(a[1 - k], b[1 - k])
                    } else {
                        on.iter().map(|q| q[1 - k]).sum::<f64>() / on.len() as f64
                    };
                }
            }
            // A side on the axis stays on it.
            if a[0].abs() <= ftol && b[0].abs() <= ftol {
                p[0] = 0.0;
                d = [0.0, d[1].signum()];
            }
            Side::Line { p, d }
        };
        sides.push(side);
    }
    // A round between two lines touches both: its centre is where the lines, moved in by its
    // radius, cross.
    for i in 0..n {
        let (Side::Circle { c, r }, Side::Line { p: p0, d: d0 }, Side::Line { p: p1, d: d1 }) =
            (sides[i], sides[(i + n - 1) % n], sides[(i + 1) % n])
        else {
            continue;
        };
        let off = |p: P2, d: P2| {
            let normal = [-d[1], d[0]];
            let dist = crate::geom2d::dot(crate::geom2d::sub(c, p), normal);
            ((dist.abs() - r).abs() <= 2.0 * ftol).then(|| [p[0] + normal[0] * dist.signum() * r, p[1] + normal[1] * dist.signum() * r])
        };
        if let (Some(q0), Some(q1)) = (off(p0, d0), off(p1, d1))
            && let Some(centre) = line_cross(q0, d0, q1, d1)
            && crate::geom2d::distance(centre, c) <= 4.0 * ftol
        {
            sides[i] = Side::Circle { c: centre, r };
        }
    }
    let mut moved = corners.to_vec();
    for i in 0..n {
        let (before, after) = (sides[(i + n - 1) % n], sides[i]);
        if let Some(q) = meet(before, after, corners[i], ftol) {
            moved[i] = q;
        }
    }
    // A resampled corner may lie up to half a step off its true place.
    if moved.iter().zip(corners.iter()).all(|(m, c)| crate::geom2d::distance(*m, *c) <= (8.0 * ftol).max(step)) {
        corners.copy_from_slice(&moved);
        for (arc, side) in arcs.iter_mut().zip(&sides) {
            if let (Some(arc), Side::Circle { c, r }) = (arc, side) {
                arc.centre = *c;
                arc.r = *r;
            }
        }
    }
}

/// Joins straight sides that run on along one line: an arc that bulges no more than `ftol`, or
/// whose mesh vertices `rh` lie closer to its chord than to it, is straight, and a corner between two straight sides within `ftol` of the line through its
/// neighbours is dropped (resampled noise along a long wall). Spline sides stay.
fn merge_straight(corners: &mut Vec<P2>, arcs: &mut Vec<Option<ArcSide>>, splines: &mut Vec<Option<SplineSide>>, rh: &[P2], ftol: f64) {
    if arcs.len() != corners.len() {
        *arcs = vec![None; corners.len()];
    }
    if splines.len() != corners.len() {
        *splines = vec![None; corners.len()];
    }
    // An arc that bulges no more than `ftol` off its chord (a wall's noise read as a huge
    // circle) is straight.
    let n = corners.len();
    for i in 0..n {
        if let Some(arc) = arcs[i] {
            let half = crate::geom2d::distance(corners[i], corners[(i + 1) % n]) / 2.0;
            // Measured on the short way round: a huge circle's sweep direction is noise too.
            let sagitta = arc.r - (arc.r * arc.r - half * half).max(0.0).sqrt();
            if arc.r >= 2.0 * half
                && (sagitta <= ftol || chord_fits_better(arc, corners[i], corners[(i + 1) % n], rh, sagitta + 2.0 * ftol))
            {
                arcs[i] = None;
            }
        }
    }
    let mut i = 0;
    while corners.len() > 3 && i < corners.len() {
        let n = corners.len();
        let prev = (i + n - 1) % n;
        let straight = |k: usize| arcs[k].is_none() && splines[k].is_none();
        if straight(prev) && straight(i) && segment_distance(corners[i], corners[prev], corners[(i + 1) % n]) <= ftol {
            corners.remove(i);
            arcs.remove(i);
            splines.remove(i);
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
}

/// A direction this close to square to an axis (the sine of the angle) is square to it.
const SQUARE_SIN: f64 = 1e-3;

/// Where the lines `p0 + t d0` and `p1 + s d1` cross; `None` when they run parallel.
fn line_cross(p0: P2, d0: P2, p1: P2, d1: P2) -> Option<P2> {
    let den = crate::geom2d::cross(d0, d1);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = crate::geom2d::cross(crate::geom2d::sub(p1, p0), d1) / den;
    Some([p0[0] + t * d0[0], p0[1] + t * d0[1]])
}

/// Where two sides meet near `near`: a line crossing, a line's tangent point on a circle it
/// touches (else the crossing nearest `near`), two circles' tangent or crossing point.
fn meet(a: Side, b: Side, near: P2, ftol: f64) -> Option<P2> {
    match (a, b) {
        (Side::Line { p: p0, d: d0 }, Side::Line { p: p1, d: d1 }) => line_cross(p0, d0, p1, d1),
        (Side::Line { p, d }, Side::Circle { c, r }) | (Side::Circle { c, r }, Side::Line { p, d }) => {
            let t = crate::geom2d::dot(crate::geom2d::sub(c, p), d);
            let foot = [p[0] + t * d[0], p[1] + t * d[1]];
            let dist = crate::geom2d::distance(foot, c);
            if (dist - r).abs() <= 2.0 * ftol {
                return Some(foot);
            }
            if dist > r {
                return None;
            }
            let h = (r * r - dist * dist).sqrt();
            let (x, y) = ([foot[0] + h * d[0], foot[1] + h * d[1]], [foot[0] - h * d[0], foot[1] - h * d[1]]);
            Some(if crate::geom2d::distance(x, near) <= crate::geom2d::distance(y, near) { x } else { y })
        }
        (Side::Circle { c: c0, r: r0 }, Side::Circle { c: c1, r: r1 }) => {
            let dc = crate::geom2d::distance(c0, c1);
            if dc < 1e-12 {
                return None;
            }
            let u = [(c1[0] - c0[0]) / dc, (c1[1] - c0[1]) / dc];
            if (dc - (r0 + r1)).abs() <= 2.0 * ftol || (dc - (r0 - r1).abs()).abs() <= 2.0 * ftol {
                // Tangent: the point on the line of centres.
                let s = if (dc - (r0 + r1)).abs() <= 2.0 * ftol || r0 >= r1 { r0 } else { -r0 };
                return Some([c0[0] + s * u[0], c0[1] + s * u[1]]);
            }
            let a = (r0 * r0 - r1 * r1 + dc * dc) / (2.0 * dc);
            let h2 = r0 * r0 - a * a;
            if h2 < 0.0 {
                return None;
            }
            let (m, h) = ([c0[0] + a * u[0], c0[1] + a * u[1]], h2.sqrt());
            let (x, y) = ([m[0] - h * u[1], m[1] + h * u[0]], [m[0] + h * u[1], m[1] - h * u[0]]);
            Some(if crate::geom2d::distance(x, near) <= crate::geom2d::distance(y, near) { x } else { y })
        }
    }
}

/// The distance from `p` to the segment `a`–`b`.
/// Whether the points in `dense` along the side from `a` to `b` (within `near` of its chord,
/// between its ends) lie at least as close to the chord as to `arc`: a nearly straight side whose
/// circle fit bulged the wrong way.
fn chord_fits_better(arc: ArcSide, a: P2, b: P2, dense: &[P2], near: f64) -> bool {
    let ab = crate::geom2d::sub(b, a);
    let len2 = crate::geom2d::dot(ab, ab);
    if len2 <= 0.0 {
        return false;
    }
    let (mut line, mut circle, mut count) = (0.0_f64, 0.0_f64, 0);
    for &p in dense {
        let t = crate::geom2d::dot(crate::geom2d::sub(p, a), ab) / len2;
        let off = segment_distance(p, a, b);
        if (0.0..=1.0).contains(&t) && off <= near {
            line = line.max(off);
            circle = circle.max((crate::geom2d::distance(p, arc.centre) - arc.r).abs());
            count += 1;
        }
    }
    count > 0 && line <= circle
}

fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let (ab, ap) = (crate::geom2d::sub(b, a), crate::geom2d::sub(p, a));
    let len2 = crate::geom2d::dot(ab, ab);
    let t = if len2 > 0.0 { (crate::geom2d::dot(ap, ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    crate::geom2d::distance(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}

/// A whole-part lathe about one of the world axes, and the point on its axis level with its low
/// end (where the design puts the profile's `h = 0`). `None` when the mesh is no lathe.
pub(crate) fn recognize_lathe(mesh: &Mesh, tol: f64) -> Option<(LatheSpec, Vec3)> {
    let bounds = mesh.bounds()?;
    let size = bounds.size();
    let vtol = vertex_tol(tol);
    let (points, tris) = indexed(mesh);
    let measured = mesh.volume();
    for axis in Axis::ALL {
        let frame0 = Frame::new(axis, [0.0; 2]);
        let (wu, wv) = (size[frame0.u], size[frame0.v]);
        let radius = wu.max(wv) / 2.0;
        if radius <= vtol || (wu - wv).abs() > ROUND_SHARE * radius + vtol {
            continue;
        }
        let mid = [f64::midpoint(bounds.min[frame0.u], bounds.max[frame0.u]), f64::midpoint(bounds.min[frame0.v], bounds.max[frame0.v])];
        let Some(c) = fit_centre(&points, axis, mid, radius, vtol) else { continue };
        if let Some(found) = lathe_about(&points, &tris, Frame::new(axis, c), axis, measured, tol, size.into_iter().fold(0.0, f64::max)) {
            return Some(found);
        }
    }
    None
}

/// The lathe about the axis `frame` places, checked against the whole mesh.
fn lathe_about(
    points: &[Vec3],
    tris: &[[u32; 3]],
    frame: Frame,
    axis: Axis,
    measured: f64,
    tol: f64,
    scale: f64,
) -> Option<(LatheSpec, Vec3)> {
    let vtol = vertex_tol(tol);
    // 1b. Straight round holes through the part that are no part of the turn (issue #290), in
    // the lathe's frame: x, y across the axis from it, z along it.
    let local = |p: Vec3| [p[frame.u] - frame.c[0], p[frame.v] - frame.c[1], p[frame.a]];
    let local_facets: Vec<crate::surface::Facet> = tris
        .iter()
        .map(|t| {
            let p = t.map(|i| local(points[i as usize]));
            let n = crate::mesh::cross(crate::mesh::sub(p[1], p[0]), crate::mesh::sub(p[2], p[0]));
            let len = crate::mesh::length(n);
            let sign = if measured < 0.0 { -1.0 } else { 1.0 };
            (p, if len > 0.0 { n.map(|c| sign * c / len) } else { [0.0; 3] })
        })
        .collect();
    let found = if crate::ablation::on(crate::ablation::Mechanism::LatheHoles) { find_holes(&local_facets, tol) } else { Ok(None) };
    let (mut holes, hole_facet) = match found {
        Ok(Some((holes, mask))) => (holes, mask),
        Ok(None) => (Vec::new(), vec![false; tris.len()]),
        Err(()) => return None,
    };
    // 2. No facet standing along the axis spans much of a turn.
    for (t, _) in tris.iter().zip(&hole_facet).filter(|(_, hole)| !**hole) {
        let p = t.map(|i| points[i as usize]);
        let hs = p.map(|q| q[frame.a]);
        // A facet across the axis — flat, or sloping gently, as a shallow cone or dome — may span
        // any turn; a prism's sides, which the test is for, stand along the axis.
        let flat = hs.iter().fold(f64::NEG_INFINITY, |m, h| m.max(*h)) - hs.iter().fold(f64::INFINITY, |m, h| m.min(*h)) <= vtol || {
            let n = crate::mesh::cross(crate::mesh::sub(p[1], p[0]), crate::mesh::sub(p[2], p[0]));
            let len = crate::mesh::length(n);
            len > 0.0 && n[frame.a].abs() / len >= GENTLE_COS
        };
        if !flat && span(p.map(|q| frame.across(q)), vtol) > MAX_SPAN {
            return None;
        }
    }
    // 3. The meridian: the plane through the axis and the vertex farthest from it, turned a
    // little so no corner lies on it.
    // With holes, the plane goes where no hole's facet is, so it cuts the part where it is
    // whole. A hole through the axis of a solid part meets every such plane: the plane square
    // to it meets it only round the axis, an island in the profile (see [`profile`]).
    let angles: Vec<f64> = if holes.is_empty() {
        let far = points.iter().map(|p| frame.across(*p)).max_by(|x, y| x[0].hypot(x[1]).total_cmp(&y[0].hypot(y[1])))?;
        vec![far[1].atan2(far[0]) + 0.0123]
    } else {
        plane_angles(&local_facets, &hole_facet, &holes, tol, vtol)
    };
    let poly = angles.iter().find_map(|angle| {
        let loops = meridian_loops(points, tris, &frame, [angle.cos(), angle.sin()])?;
        profile(loops, vtol, !holes.is_empty())
    })?;
    // 4. The profile's sides, read from the mesh's own vertices along the cut and refitted.
    let h0 = poly.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let ftol = fit_tol(tol, scale);
    // The vertices of the turned surfaces: a hole's wall may hold vertices of its own between
    // its rims (checked on its cylinder by `find_holes`), which lie off the profile.
    let mut turned_vertex = vec![holes.is_empty(); points.len()];
    for (t, _) in tris.iter().zip(&hole_facet).filter(|(_, hole)| !**hole) {
        for &i in t {
            turned_vertex[i as usize] = true;
        }
    }
    let rh_all: Vec<P2> = points.iter().map(|p| frame.rh(*p)).collect();
    let rh_turned: Vec<P2> = rh_all.iter().zip(&turned_vertex).filter(|(_, t)| **t).map(|(p, _)| *p).collect();
    let (exact, dense) = exact_meridian(&poly, &rh_turned, ftol, scale / RESAMPLE_STEPS)?;
    let shifted: Vec<P2> = exact.iter().map(|p| [p[0], p[1] - h0]).collect();
    let dense: Vec<P2> = dense.iter().map(|p| [p[0], p[1] - h0]).collect();
    let shape = crate::plate::outline_sides(&shifted, ftol).ok()?;
    if shape.ellipse.is_some() || shape.corners.len() < 3 {
        return None;
    }
    let (mut corners, mut arcs, mut splines) = (shape.corners, shape.arcs, shape.splines);
    // 5. Every vertex lies on the sides (within the fit's tolerance twice: once for the sides'
    // fit, once for a gentle curve read as a line), and 6. the turned volume is the mesh's.
    // The edges' midpoints in the meridian too: a prism's side edge joins two corners on the
    // caps' lines, but runs off the profile between them.
    let mut rh: Vec<P2> = rh_turned.iter().map(|[r, h]| [*r, h - h0]).collect();
    // A hole's facets run through the part between its rims, on its cylinder.
    for (t, _) in tris.iter().zip(&hole_facet).filter(|(_, hole)| !**hole) {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            if a < b {
                rh.push([f64::midpoint(rh_all[a][0], rh_all[b][0]), f64::midpoint(rh_all[a][1], rh_all[b][1]) - h0]);
            }
        }
    }
    merge_straight(&mut corners, &mut arcs, &mut splines, &rh, ftol);
    for hole in &mut holes {
        hole.origin[2] -= h0;
    }
    let mut rough = LatheSpec { axis, corners, arcs, splines, holes };
    let poly = rough.polygon();
    join_through_air(&mut rough.holes, &poly);
    add_margins(&mut rough.holes, &poly);
    // The refitted sides first; where a refit side runs off the mesh (a short side's circle fit
    // through near-collinear samples), the resampled sides as they are.
    let mut refined = rough.clone();
    if refined.splines.iter().all(Option::is_none) {
        refine(&mut refined.corners, &mut refined.arcs, &dense, ftol, scale / RESAMPLE_STEPS);
    }
    let fits = |spec: &LatheSpec| {
        all_on(&rh, &spec.polygon(), 2.0 * ftol)
            && spec.corners.iter().all(|p| p[0] >= -vtol)
            && crate::check::volume_matches(spec.volume(), measured)
    };
    let spec = [refined, rough].into_iter().find(|spec| fits(spec))?;
    let mut at = [0.0; 3];
    at[frame.a] = h0;
    at[frame.u] = frame.c[0];
    at[frame.v] = frame.c[1];
    Some((spec, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The profile `(r, h)` turned about Z in `segments` steps, moved by `offset`; `staggered`
    /// turns every other ring by half a step, as some exporters mesh them.
    pub(crate) fn turned(profile: &[P2], segments: usize, offset: Vec3, staggered: bool) -> Mesh {
        let n = profile.len();
        let mut triangles = Vec::new();
        let at = |p: P2, k: usize, ring: usize| {
            let half = if staggered && ring % 2 == 1 { 0.5 } else { 0.0 };
            let phi = 2.0 * PI * (k as f64 + half) / segments as f64;
            [offset[0] + p[0] * phi.cos(), offset[1] + p[0] * phi.sin(), offset[2] + p[1]]
        };
        for i in 0..n {
            let (p, q) = (profile[i], profile[(i + 1) % n]);
            for k in 0..segments {
                let (a, b) = (at(p, k, i), at(p, k + 1, i));
                let (c, d) = (at(q, k, i + 1), at(q, k + 1, i + 1));
                if p[0] > 0.0 {
                    triangles.push([a, b, d]);
                }
                if q[0] > 0.0 {
                    triangles.push([a, d, c]);
                }
            }
        }
        let mut mesh = Mesh::new(triangles);
        if mesh.volume() < 0.0 {
            for t in &mut mesh.triangles {
                t.swap(1, 2);
            }
        }
        mesh
    }

    #[test]
    fn a_stepped_plug_is_one_revolve() {
        // A plug: a 20 mm flange, a 12 mm shank with a 45° chamfer, solid on the axis.
        let prof = [[0.0, 0.0], [10.0, 0.0], [10.0, 3.0], [6.0, 3.0], [6.0, 14.0], [5.0, 15.0], [0.0, 15.0]];
        let mesh = turned(&prof, 64, [7.0, -3.0, 2.0], false);
        let (spec, at) = recognize_lathe(&mesh, 1e-3).expect("a plug is a lathe");
        assert_eq!(spec.axis, Axis::Z);
        assert!((at[0] - 7.0).abs() < 1e-6 && (at[1] + 3.0).abs() < 1e-6 && (at[2] - 2.0).abs() < 1e-6, "{at:?}");
        assert_eq!(spec.corners.len(), 7, "{:?}", spec.corners);
        assert!(crate::check::volume_matches(spec.volume(), mesh.volume()));
    }

    #[test]
    fn a_square_bar_and_a_hexagon_are_no_lathes() {
        let bar = turned(&[[0.0, 0.0], [10.0, 0.0], [10.0, 30.0], [0.0, 30.0]], 4, [0.0; 3], false);
        assert!(recognize_lathe(&bar, 1e-3).is_none());
        let hex = turned(&[[0.0, 0.0], [10.0, 0.0], [10.0, 30.0], [0.0, 30.0]], 6, [0.0; 3], false);
        assert!(recognize_lathe(&hex, 1e-3).is_none());
        // A 12-gon passes the span test but is 4.5 % short of the circle.
        let twelve = turned(&[[0.0, 0.0], [10.0, 0.0], [10.0, 30.0], [0.0, 30.0]], 12, [0.0; 3], false);
        assert!(recognize_lathe(&twelve, 1e-3).is_none());
    }

    #[test]
    fn a_ring_with_a_round_and_staggered_rings_is_a_lathe() {
        // A spacer: bore 8, outside 20, 10 high, the top outer edge rounded with r 2.
        let mut prof = vec![[4.0, 0.0], [10.0, 0.0], [10.0, 8.0]];
        for k in 1..8 {
            let t = f64::from(k) * PI / 2.0 / 8.0;
            prof.push([8.0 + 2.0 * t.cos(), 8.0 + 2.0 * t.sin()]);
        }
        prof.extend([[8.0, 10.0], [4.0, 10.0]]);
        let mesh = turned(&prof, 96, [0.0, 0.0, -5.0], true);
        let (spec, _) = recognize_lathe(&mesh, 1e-3).expect("a rounded spacer is a lathe");
        assert_eq!(spec.arc_sides().iter().filter(|a| a.is_some()).count(), 1, "{spec:?}");
        assert!(crate::check::volume_matches(spec.volume(), mesh.volume()));
        // Along X it is found about X.
        let along_x = Axis::X.unrotate_mesh(&mesh);
        let (spec, _) = recognize_lathe(&along_x, 1e-3).expect("about X too");
        assert_eq!(spec.axis, Axis::X);
    }

    #[test]
    fn a_lathe_with_a_flat_or_a_cross_hole_is_no_lathe() {
        let prof = [[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]];
        let mut mesh = turned(&prof, 64, [0.0; 3], false);
        // A flat: every corner beyond x = 9 pushed back to it (the facets stay closed).
        for t in &mut mesh.triangles {
            for p in t.iter_mut() {
                p[0] = p[0].min(9.0);
            }
        }
        assert!(recognize_lathe(&mesh, 1e-3).is_none());
    }

    /// `lathe-holes.stl` (SolidCraft 0.80.0 from `tests/data/lathe-holes-source.json`): an Ø30 x 3
    /// flange, an Ø16 hub 9 high with an Ø9 bore and a 0.8 chamfer, four Ø3.4 bolt holes on a
    /// 23 mm circle and an Ø3 cross hole through the hub at 45° (issue #290).
    fn lathe_holes_mesh() -> Mesh {
        let path = format!("{}/../../plugin/revmesh/tests/lathe-holes.stl", env!("CARGO_MANIFEST_DIR"));
        crate::stl::parse(&std::fs::read(path).expect("fixture")).expect("STL")
    }

    #[test]
    fn a_flange_with_bolt_and_cross_holes_is_a_lathe_with_holes() {
        let mesh = lathe_holes_mesh();
        let (spec, at) = recognize_lathe(&mesh, crate::plate::tolerance(30.0)).expect("a drilled flange");
        assert_eq!(spec.axis, Axis::Z);
        assert!(at[0].abs() < 1e-3 && at[1].abs() < 1e-3 && at[2].abs() < 1e-3, "{at:?}");
        assert_eq!(spec.holes.len(), 5, "{:?}", spec.holes);
        let axial = spec.holes.iter().filter(|h| h.dir[2].abs() > 0.999).count();
        assert_eq!(axial, 4);
        let cross = spec.holes.iter().find(|h| h.dir[2].abs() < 1e-3).expect("the cross hole");
        assert!((cross.radius - 1.5).abs() < 0.01 && (cross.dir[0].abs() - cross.dir[1].abs()).abs() < 1e-3, "{cross:?}");
        // SolidCraft measured 2992.349 mm³ for the part it exported.
        assert!(crate::check::volume_matches(spec.volume(), 2992.349), "{}", spec.volume());
        let found = crate::recognize::recognize(&mesh);
        let (design, summary, _) = crate::import::recognised_design(&found, Locale::En);
        assert_eq!(summary, "A Ø 30 x 12 mm part turned about Z with 5 holes");
        let json = design.to_json();
        assert_eq!(json.matches(r#""type":"cylinder""#).count(), 5, "{json}");
        assert!(json.contains("hole_5_d") && json.contains("hole_5_len"), "{json}");
        // Along the axis the holes follow the part's placement.
        assert_eq!(json.matches(r#""revolve_0 "#).count(), 5, "{json}");
        let (_, de, _) = crate::import::recognised_design(&found, Locale::De);
        assert_eq!(de, "Ein Ø 30 x 12 mm Drehteil um Z mit 5 Bohrungen");
    }

    #[test]
    fn a_turned_part_with_a_bump_is_no_lathe_with_holes() {
        // A ring whose wall carries a ridge across it, off the turn: its leaning facets fit no
        // hole (a convex patch), so the part stays no lathe.
        let prof = [[4.0, 0.0], [10.0, 0.0], [10.0, 2.5], [10.0, 5.0], [10.0, 7.5], [10.0, 10.0], [4.0, 10.0]];
        let mut mesh = turned(&prof, 64, [0.0; 3], false);
        for t in &mut mesh.triangles {
            for p in t.iter_mut() {
                let r = p[0].hypot(p[1]);
                if r > 9.0 && p[0] > 0.0 && p[1].abs() < 1.0 && p[2] > 2.0 && p[2] < 8.0 {
                    p[0] *= 1.1;
                }
            }
        }
        assert!(recognize_lathe(&mesh, 1e-3).is_none());
    }

    #[test]
    fn a_solid_lathe_is_found_whichever_way_it_is_turned() {
        // Its poles lie on every plane through the axis: the cut must join there.
        let solid = [[0.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [0.0, 12.0]];
        let mesh = turned(&solid, 72, [0.0; 3], false);
        for k in 0..60 {
            let (s, c) = (f64::from(k) * 0.0371).sin_cos();
            let mut m = mesh.clone();
            for p in m.triangles.iter_mut().flatten() {
                *p = [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]];
            }
            assert!(recognize_lathe(&m, 1e-3).is_some(), "turned by step {k}");
        }
    }

    #[test]
    fn a_taper_keeps_its_angle() {
        let prof = [[0.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [0.0, 12.0]];
        let (spec, at) = recognize_lathe(&turned(&prof, 72, [0.0; 3], false), 1e-3).expect("a lathe");
        let json = serde_json::to_value(spec.to_design_at("Part", at)).expect("json");
        let constraints = json.pointer("/features/0/sketch/constraints").and_then(serde_json::Value::as_array).expect("constraints");
        assert!(constraints.iter().any(|c| c["type"] == "angle"), "{constraints:?}");
    }

    #[test]
    fn the_profile_is_held_on_the_axis() {
        let solid = [[0.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [0.0, 12.0]];
        let bored = [[2.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [2.0, 12.0]];
        for (prof, pinned) in [(solid, true), (bored, false)] {
            let mesh = turned(&prof, 72, [0.0; 3], false);
            let Some((spec, at)) = recognize_lathe(&mesh, 1e-3) else { panic!("a lathe") };
            let design = spec.to_design_at("Part", at);
            let json = serde_json::to_value(&design).expect("json");
            let constraints = json.pointer("/features/0/sketch/constraints").and_then(serde_json::Value::as_array).expect("constraints");
            let to_origin = constraints.iter().any(|c| c["type"] == "coincident" && c["p"] == 0);
            assert_eq!(to_origin, pinned, "{prof:?}");
            // A bored profile is held at its bore's radius instead.
            let bore = constraints.iter().find(|c| c["type"] == "distance_x" && c["p"] == 0);
            assert_eq!(bore.is_some(), !pinned, "{prof:?}");
            if let Some(bore) = bore {
                assert!((bore["value"].as_f64().expect("value") - 2.0).abs() < 1e-9, "{bore}");
                assert!(design.params.iter().any(|p| p.name == "revolve_r"));
            }
        }
    }

    #[test]
    fn a_conversion_renumbers_the_revolve_sketch() {
        let prof = [[2.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [2.0, 12.0]];
        let mesh = turned(&prof, 72, [0.0; 3], false);
        let design = crate::import::import_mesh(&mesh, "plug.stl", &crate::import::ImportOptions::default()).design;
        let doc = crate::convert::ExistingDoc {
            max_feature_id: 10,
            param_names: Vec::new(),
            body: "Plug".into(),
            import_feature: 3,
            import_feature_shared: false,
        };
        let plan = crate::convert::plan_convert(&design, &doc).expect("a plan");
        let id_of = |kind: &str| plan.steps.iter().find(|s| s.feature["type"] == kind).map(|s| s.feature.clone()).expect(kind);
        let (sketch, revolve) = (id_of("sketch"), id_of("revolve"));
        assert!(sketch["id"].as_u64().expect("id") > 10);
        assert_eq!(revolve["sketch"], sketch["id"]);
    }

    #[test]
    fn the_import_writes_a_lathe_about_any_axis() {
        let prof = [[2.0, 0.0], [9.0, 0.0], [9.0, 4.0], [5.0, 10.0], [5.0, 12.0], [2.0, 12.0]];
        let mesh = turned(&prof, 72, [0.0; 3], false);
        for axis in Axis::ALL {
            let mesh = axis.unrotate_mesh(&mesh);
            let found = crate::recognize::recognize(&mesh);
            let crate::recognize::Recognition::Lathe { spec, .. } = &found else { panic!("{found:?}") };
            assert_eq!(spec.axis, axis);
            assert_eq!(crate::recognize::classify(&mesh).0, "lathe");
            let (design, summary, volume) = crate::import::recognised_design(&found, Locale::En);
            assert!(crate::check::volume_matches(volume, mesh.volume()));
            assert_eq!(summary, format!("A Ø 18 x 12 mm part turned about {}", axis.letter()));
            let json = design.to_json();
            assert!(json.contains(&format!(r#""axis":{{"type":"world","axis":"{}"}}"#, axis.letter())), "{json}");
            assert!(json.contains("profile_2_len") && json.contains("revolve_0"), "{json}");
        }
        let (spec, _) = recognize_lathe(&mesh, 1e-3).expect("a lathe");
        assert!(spec.describe_in(Locale::De).starts_with("Ein Ø 18 x 12 mm Drehteil um Z"), "{}", spec.describe_in(Locale::De));
    }

    #[test]
    fn a_nearly_round_prism_is_no_lathe() {
        // A 64-corner prism whose corners wobble 0.3 mm in and out: its caps' lines hold every
        // corner, its side edges stand off the profile.
        let ring: Vec<P2> = (0..64)
            .map(|i| {
                let a = 2.0 * PI * f64::from(i) / 64.0;
                let r = 20.0 + 0.3 * (4.0 * a).cos();
                [r * a.cos(), r * a.sin()]
            })
            .collect();
        let mesh = crate::synth::prism(&ring, &[], 10.0, [0.0; 3]);
        assert!(recognize_lathe(&mesh, 1e-3).is_none());
    }

    #[test]
    fn the_design_revolves_the_profile_about_the_axis() {
        let prof = [[0.0, 0.0], [10.0, 0.0], [10.0, 3.0], [6.0, 3.0], [6.0, 15.0], [0.0, 15.0]];
        let mesh = turned(&prof, 64, [7.0, -3.0, 2.0], false);
        let (spec, at) = recognize_lathe(&mesh, 1e-3).expect("a lathe");
        let json = spec.to_design_at("t", at).to_json();
        assert!(json.contains(r#""type":"revolve""#) && json.contains(r#""axis":{"type":"world","axis":"Z"}"#), "{json}");
        assert!(json.contains(r#""translate":["7","-3","revolve_0"]"#), "{json}");
    }
}
