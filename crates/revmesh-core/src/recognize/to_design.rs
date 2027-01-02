use std::collections::HashMap;

use super::axis::Axis;
use super::closure::release_conflicts;
use super::spec::{
    ArcSide, BossChamfer, BossSpec, CutoutSpec, EllipseSpec, HoleHead, HoleSpec, OutlinePocketSpec, PadSpec, PlateSpec, PocketSpec,
    ProfileSpec, SideBossSpec, SlotSpec, SplineSide, Wall, boss_bored_by,
};

use crate::design::{
    Design, DesignBuilder, EllipseDimensions, Extent, FeatureKind, HoleKind, Operation, Param, PatternKind, Plane, PointExprs,
    PolygonAngle, Profiles, Sketch, SlotDimensions, dimensioned_angle, dimensioned_sides, dimensioned_sides_for_angle, ellipse_sketch,
    fmt_number, line_arc_tangent, polygon_sketch_arcs, polygon_sketch_dimensioned, polygons_sketch_dimensioned, rectangle_sketch,
    slot_sketch,
};
use crate::mesh::{Vec3, side_len, snap_dim, snap_mm};
use crate::patterns::{HoleGroup, group_holes_with_members, row_is_axis_aligned};

/// The expressions for a point's world coordinates: along the extrusion axis the face's
/// expression, along the profile axes the parameters named after their world axis letters.
pub(crate) fn world_exprs(prefix: &str, axis: Axis, face: &str) -> [String; 3] {
    let mut out = [const { String::new() }; 3];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = match axis.profile_axes().iter().position(|&a| a == i) {
            Some(k) => format!("{prefix}_{}", axis.profile_letter(k)),
            None => String::from(face),
        };
    }
    out
}

/// Where a part's position parameters are written: its extrusion axis, the lowest corner of its
/// bounding box in the file, and — where the part has base parameters — the base the positions
/// are anchored on (roadmap 8.1).
#[derive(Clone)]
pub(crate) struct Placement {
    axis: Axis,
    at: Vec3,
    /// The part's base: per world axis the anchor expressions, and across the part's two
    /// profile axes the base's extents and the recognition tolerance; `None` for a part without
    /// base parameters, whose positions stay world values.
    base: Option<Base>,
}

impl Placement {
    /// A part whose positions anchor on `base` (roadmap 8.1).
    pub(crate) fn on(axis: Axis, at: Vec3, base: Base) -> Self {
        Self { axis, at, base: Some(base) }
    }
}

/// One extent of a part's base as expressions: its middle, its low and its high side, so a
/// position on it can follow the base when the base is resized (roadmap 8.1).
#[derive(Clone)]
pub(crate) struct Anchor {
    /// The middle's expression.
    pub middle: String,
    /// The low side's expression.
    pub low: String,
    /// The high side's expression.
    pub high: String,
}

/// A part's base that positions anchor on (roadmap 8.1): per world axis the anchor, and across
/// the part's two profile axes the base's extents `size` and the recognition tolerance.
#[derive(Clone)]
pub(crate) struct Base {
    /// Per world axis.
    pub anchors: [Anchor; 3],
    /// Per profile coordinate: where the base's low side sits in the profile frame (`hi = lo +
    /// size`), and the extent.
    pub lo: [f64; 2],
    /// Per profile coordinate.
    pub size: [f64; 2],
    /// The recognition tolerance (see `plate::tolerance`).
    pub tol: f64,
}

/// The plate's anchors along X, Y and Z: `base_cx`/`base_cy` with `base_x`/`base_y` across,
/// `base_z0` with `base_t` up.
pub(crate) fn plate_anchors() -> [Anchor; 3] {
    [
        Anchor { middle: "base_cx".into(), low: "base_cx - base_x / 2".into(), high: "base_cx + base_x / 2".into() },
        Anchor { middle: "base_cy".into(), low: "base_cy - base_y / 2".into(), high: "base_cy + base_y / 2".into() },
        Anchor { middle: "base_z0 + base_t / 2".into(), low: "base_z0".into(), high: "base_z0 + base_t".into() },
    ]
}

/// Writes the base parameters of a part's bounding box across its two profile axes —
/// `base_<l>` (the extent along the world axis with letter `l`) and `base_c<l>` (its middle in
/// world coordinates, for a part whose bounding box's lowest corner is at `at`, its profile
/// spanning `lo`..`hi`) — and returns the [`Base`] to anchor positions on, with `along` the
/// anchor expressions along the extrusion axis (the extrude parameters an outline or a stack
/// already writes; roadmap 8.1). `derive[i]`, when given, is the user parameter driving the
/// outline's side along profile axis `i`, so `base_<l>` is written as an expression on it and
/// resizing that side resizes the base (and the move and the anchored positions with it), as on
/// a plate.
#[allow(clippy::too_many_arguments)] // one part of one base's frame
pub(crate) fn bbox_base(
    b: &mut DesignBuilder,
    axis: Axis,
    at: Vec3,
    lo: [f64; 2],
    hi: [f64; 2],
    along: [&str; 3],
    tol: f64,
    derive: Option<&[String; 2]>,
) -> Base {
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    let mut anchors: [Anchor; 3] = std::array::from_fn(|w| {
        let l = "xyz".as_bytes()[w] as char;
        Anchor { middle: format!("base_c{l}"), low: format!("base_c{l} - base_{l} / 2"), high: format!("base_c{l} + base_{l} / 2") }
    });
    anchors[axis.index()] = Anchor { middle: along[0].into(), low: along[1].into(), high: along[2].into() };
    for (i, &w) in axis.profile_axes().iter().enumerate() {
        let l = "xyz".as_bytes()[w] as char;
        match derive.and_then(|d| d.get(i)) {
            Some(param) => b.param(Param::user_expr(format!("base_{l}"), param.clone())),
            None => b.param(Param::user(format!("base_{l}"), snap_mm(size[i]))),
        };
    }
    for (i, &w) in axis.profile_axes().iter().enumerate() {
        let l = "xyz".as_bytes()[w] as char;
        b.param(Param::user(format!("base_c{l}"), snap_mm(at[w] + axis.profile_sign(i) * (lo[i] + hi[i]) / 2.0)));
    }
    Base { anchors, lo, size, tol }
}

/// The design intent behind a position `v` (from the low side) on an extent `size` long, as an
/// expression on the extent's anchor (roadmap 8.1): the middle when it sits there within `tol`,
/// otherwise its distance from the nearer side — so a centred hole stays centred and a corner
/// hole keeps its edge distance when the base is resized.
pub(crate) fn anchored(anchor: &Anchor, v: f64, size: f64, tol: f64) -> String {
    if (v - size / 2.0).abs() <= tol {
        return anchor.middle.clone();
    }
    let (edge, sign, d) = if v < size / 2.0 { (&anchor.low, '+', snap_mm(v)) } else { (&anchor.high, '-', snap_mm(size - v)) };
    if d.abs() <= tol { edge.clone() } else { format!("{edge} {sign} {} mm", fmt_number(d)) }
}

/// The profile coordinate `i` with value `v`, measured from the base's low side: where the
/// profile axis runs against the world axis (the XZ plane's sketch y is −Z), the world low side
/// is the profile coordinate's high side.
fn from_low(pl: &Placement, i: usize, v: f64) -> f64 {
    match &pl.base {
        Some(base) if pl.axis.profile_sign(i) < 0.0 => base.lo[i] + base.size[i] - v,
        Some(base) => v - base.lo[i],
        None => v,
    }
}

/// A position parameter named `name` for profile coordinate `i` with value `v`: anchored on the
/// part's base where it has one (see [`anchored`]), else its world coordinate.
fn pos_param(name: String, pl: &Placement, i: usize, v: f64) -> Param {
    match &pl.base {
        Some(base) => {
            Param::user_expr(name, anchored(&base.anchors[pl.axis.profile_axes()[i]], from_low(pl, i, v), base.size[i], base.tol))
        }
        None => Param::user(name, snap_mm(pl.axis.profile_world(pl.at, i, v))),
    }
}

/// The first-hole position parameter of a pattern spanning `span` (its expression and its length
/// from the first to the last hole, along profile coordinate `i`): when the pattern sits centred on
/// the part's base, its first hole is written half the span before the middle, so the pattern
/// stays centred when the base, the pitch or the count changes (roadmap 8.1); otherwise as
/// [`pos_param`].
fn pattern_pos_param(name: String, pl: &Placement, i: usize, v: f64, span: Option<(String, f64)>) -> Param {
    if let (Some(base), Some((expr, len))) = (&pl.base, span) {
        // The span runs along the profile axis; measured from the world low side it carries the
        // profile axis's sign (the XZ plane's sketch y is −Z), so a centred pattern is caught and
        // written with the sign on both sides of the middle.
        let s = pl.axis.profile_sign(i);
        let span = s * len;
        if (from_low(pl, i, v) + span / 2.0 - base.size[i] / 2.0).abs() <= base.tol {
            let sign = if s < 0.0 { "+" } else { "-" };
            return Param::user_expr(name, format!("{} {sign} {expr} / 2", base.anchors[pl.axis.profile_axes()[i]].middle));
        }
    }
    pos_param(name, pl, i, v)
}

/// The two position parameters of a point `(u, v)` in the profile plane, named after their world
/// axis letters (mesh2cad's `hole_<n>_y`, `hole_<n>_z` on an X extrusion), in world coordinates
/// for a part whose bounding box's lowest corner is at `at`, or anchored on the part's base.
pub(crate) fn pos_params(b: &mut DesignBuilder, name: &str, pl: &Placement, p: [f64; 2]) {
    for (i, value) in p.iter().enumerate() {
        b.param(pos_param(format!("{name}_{}", pl.axis.profile_letter(i)), pl, i, *value));
    }
}

/// An outline's true bounding box in its profile coordinates: the corners, every spline side's
/// fit points, every arc side's sweep (each axis extreme that lies on the sweep), or the whole
/// ellipse's — the recognition frame puts this box's lowest corner at the origin, so the base
/// parameters and the move follow it, arc bulges included.
#[allow(clippy::many_single_char_names)] // the angles a0, a1, e and the arc's centre c, radius r
fn outline_bounds(
    corners: &[[f64; 2]],
    arcs: &[Option<ArcSide>],
    splines: &[Option<SplineSide>],
    ellipse: Option<&EllipseSpec>,
) -> ([f64; 2], [f64; 2]) {
    if let Some(e) = ellipse {
        let s = e.size();
        return ([e.centre[0] - s[0] / 2.0, e.centre[1] - s[1] / 2.0], [e.centre[0] + s[0] / 2.0, e.centre[1] + s[1] / 2.0]);
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut take = |p: [f64; 2]| {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    };
    for c in corners {
        take(*c);
    }
    let n = corners.len();
    for (i, arc) in arcs.iter().enumerate() {
        let Some(a) = arc else { continue };
        let (p, q) = (corners[i], corners[(i + 1) % n]);
        // The sweep from p to q: counter-clockwise, or clockwise for a concave (cw) side.
        let a0 = (p[1] - a.centre[1]).atan2(p[0] - a.centre[0]);
        let mut a1 = (q[1] - a.centre[1]).atan2(q[0] - a.centre[0]);
        if a.cw {
            if a1 > a0 {
                a1 -= std::f64::consts::TAU;
            }
        } else if a1 < a0 {
            a1 += std::f64::consts::TAU;
        }
        for e in [0.0, std::f64::consts::FRAC_PI_2, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2] {
            for ee in [e, e + std::f64::consts::TAU, e - std::f64::consts::TAU] {
                let in_sweep = if a.cw { ee >= a1 && ee <= a0 } else { ee >= a0 && ee <= a1 };
                if in_sweep {
                    take([a.centre[0] + a.r * ee.cos(), a.centre[1] + a.r * ee.sin()]);
                }
            }
        }
    }
    for s in splines.iter().flatten() {
        for p in &s.pts {
            take(*p);
        }
    }
    (lo, hi)
}

/// If `corners` is an axis-aligned rectangle whose driving sides (`dim`) run along the two
/// profile axes, the user parameters driving those sides, per profile coordinate — the base
/// extents are written as expressions on them, so resizing a side resizes the base with the
/// outline (roadmap 8.1), as on a plate. `None` for any other outline.
fn rectangle_base_derivations(corners: &[[f64; 2]], dim: &[bool]) -> Option<[String; 2]> {
    let n = corners.len();
    if n != 4 || (0..n).any(|i| !crate::design::axis_aligned(corners, i)) {
        return None;
    }
    let mut out = [None, None];
    for i in 0..n {
        if !dim.get(i).copied().unwrap_or(false) {
            continue;
        }
        let (a, c) = (corners[i], corners[(i + 1) % n]);
        let along = usize::from((a[1] - c[1]).abs() >= 1e-9);
        out[along] = Some(format!("outline_{}_len", i + 1));
    }
    Some([out[0].take()?, out[1].take()?])
}

/// An outline's bounding box and the base written for it:
/// `base_<l>`/`base_c<l>` across the profile plane with the extrude parameters along the axis as
/// anchors there (roadmap 8.1). For a rectangular outline the base extents are expressions on
/// the driving sides' parameters (`dim`). Returns the [`Base`] the positions anchor on and the
/// outline's scale for the tolerance.
fn outline_base(b: &mut DesignBuilder, axis: Axis, at: Vec3, spec: &ProfileSpec, dim: Option<&[bool]>) -> (Base, f64) {
    let (lo, hi) = outline_bounds(&spec.corners, spec.arc_sides(), spec.spline_sides(), spec.ellipse.as_ref());
    let scale = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(spec.z);
    // Only a genuinely straight-sided rectangle derives its base extents from driving sides —
    // an arc or spline side's chord may look axis-aligned but carries no `outline_<i>_len`.
    let straight_only = spec.arc_sides().iter().all(Option::is_none) && spec.spline_sides().iter().all(Option::is_none);
    let derive =
        if spec.ellipse.is_none() && straight_only { dim.and_then(|dim| rectangle_base_derivations(&spec.corners, dim)) } else { None };
    let base = bbox_base(
        b,
        axis,
        at,
        lo,
        hi,
        ["extrude_0 + extrude_len / 2", "extrude_0", "extrude_0 + extrude_len"],
        crate::plate::tolerance(scale),
        derive.as_ref(),
    );
    (base, scale)
}

/// The `move` feature's translation that takes the sketched body to a part anchored on its base
/// (roadmap 8.1): across the base's middle less half its extent, along the extrusion axis the
/// `along` expression (the extrude start an outline or a stack already writes).
pub(crate) fn base_translate(axis: Axis, at: Vec3, along: &str) -> [String; 3] {
    let mut out = axis.translate(at);
    along.clone_into(&mut out[axis.index()]);
    for (i, &w) in axis.profile_axes().iter().enumerate() {
        let l = "xyz".as_bytes()[w] as char;
        // Where the profile axis runs against the world axis (the XZ plane's sketch y is −Z),
        // the frame's origin sits at the base's high side, so the move is its high side there.
        let sign = if axis.profile_sign(i) < 0.0 { "+" } else { "-" };
        out[w] = format!("base_c{l} {sign} base_{l} / 2");
    }
    out
}

/// The corner radii `radii` grouped by equal value, each group's radius with its corners' indices,
/// in the order the groups first occur; a sharp corner (radius 0) is no group and stays sharp.
/// A fillet feature takes one radius, so the design writes one feature per group; a single group
/// keeps the plain parameter name (`fillet_r` / `outline_fillet_r`) and feature name `Fillet1`,
/// so designs with one radius stay as they were.
#[allow(clippy::float_cmp)] // exact equality is intended: the radii are snapped output values
fn radius_groups(radii: &[f64]) -> Vec<(f64, Vec<usize>)> {
    let mut groups: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, &r) in radii.iter().enumerate() {
        if r <= 0.0 {
            continue;
        }
        if let Some(g) = groups.iter_mut().find(|(gr, _)| *gr == r) {
            g.1.push(i);
        } else {
            groups.push((r, vec![i]));
        }
    }
    groups
}

impl PlateSpec {
    /// The plate as a parametric history, its corner at the origin; see [`PlateSpec::to_design_at`].
    #[must_use]
    pub fn to_design(&self, name: &str) -> Design {
        self.to_design_at(name, [0.0; 3])
    }

    /// The plate as a parametric history with its lowest corner at `at`, as mesh2cad writes it:
    /// parameters `base_x`, `base_y`, `base_t`, the centre `base_cx`, `base_cy` and the bottom
    /// `base_z0`, `hole_<n>_x/_y/_d` (positions anchored on the base's centre or nearer edge, see
    /// roadmap 8.1) and `fillet_r` (or `fillet_r_<g>` per
    /// radius group when the corners are rounded with different radii), plus `top_fillet_r` (or
    /// `top_chamfer`) when some top edges are rounded (or 45° chamfered, roadmap 8.4); a sketch
    /// and an extrusion at the origin, a move to where the plate is, a hole per hole, a fillet of
    /// the four vertical corners (one `Fillet<g>` per radius group) and a fillet or chamfer of
    /// the carried top edges. A plate is always a Z extrusion.
    #[must_use]
    #[allow(clippy::too_many_lines)] // the timeline in the order SolidCraft builds it, read best in one piece
    pub fn to_design_at(&self, name: &str, at: Vec3) -> Design {
        let axis = Axis::Z;
        let mut b = DesignBuilder::new(name);
        b.param(Param::user("base_x", self.x)).param(Param::user("base_y", self.y)).param(Param::user("base_t", self.z));
        b.param(Param::user("base_cx", snap_mm(at[0] + self.x / 2.0)))
            .param(Param::user("base_cy", snap_mm(at[1] + self.y / 2.0)))
            .param(Param::user("base_z0", snap_mm(at[2])));
        let tol = crate::plate::tolerance(self.x.max(self.y).max(self.z));
        let pl = Placement { axis, at, base: Some(Base { anchors: plate_anchors(), lo: [0.0, 0.0], size: [self.x, self.y], tol }) };
        hole_params(&mut b, &self.holes, &self.bosses, &pl);
        slot_params(&mut b, &self.slots, &pl);
        boss_params(&mut b, &self.bosses, &pl);
        side_boss_params(&mut b, &self.side_bosses, [self.x, self.y, self.z], &pl, self.bosses.len());
        block_params(&mut b, &self.pads, &self.pockets, &pl);
        let fillet_groups = radius_groups(&self.outline_fillet_rs);
        if fillet_groups.len() == 1 {
            b.param(Param::user("fillet_r", fillet_groups[0].0));
        } else {
            for (g, (r, _)) in fillet_groups.iter().enumerate() {
                b.param(Param::user(format!("fillet_r_{}", g + 1), *r));
            }
        }
        if let Some(r) = self.edge_fillet_r {
            b.param(Param::user("edge_fillet_r", r));
        }
        b.param(Param::model("d1", "base_x")).param(Param::model("d2", "base_y"));

        let sketch = b.feature(
            "Sketch1",
            vec![],
            FeatureKind::Sketch { plane: Plane::Origin { name: "XY" }, sketch: rectangle_sketch(self.x, self.y) },
        );
        let extrude = b.feature(
            "Extrude1",
            vec!["Body1".into()],
            FeatureKind::Extrude { sketch, profiles: Profiles::All, extent: Extent::positive("base_t"), operation: Operation::NewBody },
        );
        b.feature(
            "Move1",
            vec![],
            FeatureKind::Move {
                bodies: vec!["Body1".into()],
                translate: ["base_cx - base_x / 2".into(), "base_cy - base_y / 2".into(), "base_z0".into()],
                turn: None,
            },
        );
        if self.edge_fillet_r.is_some() {
            // All twelve edges of the box, as mesh2cad's `.edges().fillet(edge_fillet_r)` does;
            // the holes are cut after the fillet. The extrude's caps are `top` (at the far end)
            // and `start` (on the sketch plane); the sides are l1 bottom, l2 right, l3 top, l4
            // left (see `rectangle_sketch`).
            let mid = at[2] + self.z / 2.0;
            let (x0, y0, x1, y1) = (at[0], at[1], at[0] + self.x, at[1] + self.y);
            let side = |a: usize, b: usize| format!("F{extrude}:side:l{a}|F{extrude}:side:l{b}");
            let mut edge_names = vec![side(1, 4), side(1, 2), side(2, 3), side(3, 4)];
            let mut edges = vec![[x0, y0, mid], [x1, y0, mid], [x1, y1, mid], [x0, y1, mid]];
            let mids = [[f64::midpoint(x0, x1), y0], [x1, f64::midpoint(y0, y1)], [f64::midpoint(x0, x1), y1], [x0, f64::midpoint(y0, y1)]];
            for (k, m) in mids.iter().enumerate() {
                let i = k + 1;
                edge_names.push(format!("F{extrude}:side:l{i}|F{extrude}:top"));
                edges.push([m[0], m[1], at[2] + self.z]);
                edge_names.push(format!("F{extrude}:side:l{i}|F{extrude}:start"));
                edges.push([m[0], m[1], at[2]]);
            }
            b.feature("Fillet1", vec![], FeatureKind::Fillet { edge_names, edges, radius: "edge_fillet_r".into(), tangent_chain: None });
        }
        cutout_features(&mut b, &self.cutouts, at, axis, self.z, &pl);
        // A hole coming out of a boss's top is drilled from there, so the bosses stand first.
        let bored = self.holes.iter().any(|h| boss_bored_by(h, &self.bosses).is_some());
        if bored {
            boss_features(&mut b, &self.bosses, at, self.z, axis, "base_z0 + base_t", "base_z0", extrude);
        }
        let mut pending_rims = Vec::new();
        hole_features(
            &mut b,
            &self.holes,
            at,
            axis,
            "base_z0 + base_t",
            "base_z0",
            self.z,
            extrude,
            &[],
            0,
            crate::plate::tolerance(self.x.max(self.y).max(self.z)),
            &self.bosses,
            &mut pending_rims,
        );
        slot_features(&mut b, &self.slots, at, axis);
        if !bored {
            boss_features(&mut b, &self.bosses, at, self.z, axis, "base_z0 + base_t", "base_z0", extrude);
        }
        side_boss_features(&mut b, &self.side_bosses, self.bosses.len());
        block_features(&mut b, &self.pads, &self.pockets, &[], at, axis, "base_z0 + base_t", "base_z0", &mut pending_rims, &pl);
        if !fillet_groups.is_empty() {
            let mid = at[2] + self.z / 2.0;
            let plate_corners = [[at[0], at[1]], [at[0] + self.x, at[1]], [at[0] + self.x, at[1] + self.y], [at[0], at[1] + self.y]];
            // Corner i joins line l<i> (ending there) and line l<i+1> (starting there), l1..l4
            // 1-based (see `rectangle_sketch`).
            let corner_side = |i: usize| {
                let (a, b) = (if i == 0 { 4 } else { i }, i + 1);
                format!("F{extrude}:side:l{}|F{extrude}:side:l{}", a.min(b), a.max(b))
            };
            for (g, (_, idxs)) in fillet_groups.iter().enumerate() {
                let (name, radius) = if fillet_groups.len() == 1 {
                    ("Fillet1".to_owned(), "fillet_r".to_owned())
                } else {
                    (format!("Fillet{}", g + 1), format!("fillet_r_{}", g + 1))
                };
                let edge_names = idxs.iter().map(|&i| corner_side(i)).collect();
                let edges = idxs.iter().map(|&i| [plate_corners[i][0], plate_corners[i][1], mid]).collect();
                b.feature(name, vec![], FeatureKind::Fillet { edge_names, edges, radius, tangent_chain: None });
            }
        }
        if let Some(t) = &self.top_edge_fillet {
            // A round or 45° chamfer on some of the four top edges (roadmap 8.4), after the
            // holes and the corner fillets: the edge from box corner `i` to `i + 1` is side
            // l<i+1> meeting the top cap (see `rectangle_sketch`).
            let (param, feature) = if t.chamfer { ("top_chamfer", "ChamferTop1") } else { ("top_fillet_r", "FilletTop1") };
            b.param(Param::user(param, t.r));
            let mids = [
                [f64::midpoint(at[0], at[0] + self.x), at[1]],
                [at[0] + self.x, f64::midpoint(at[1], at[1] + self.y)],
                [f64::midpoint(at[0], at[0] + self.x), at[1] + self.y],
                [at[0], f64::midpoint(at[1], at[1] + self.y)],
            ];
            let top = at[2] + self.z;
            let edge_names: Vec<String> =
                (0..4).filter(|&i| t.edges[i]).map(|i| format!("F{extrude}:side:l{}|F{extrude}:top", i + 1)).collect();
            let edges: Vec<Vec3> = (0..4).filter(|&i| t.edges[i]).map(|i| [mids[i][0], mids[i][1], top]).collect();
            if t.chamfer {
                b.feature(
                    feature,
                    vec![],
                    FeatureKind::Chamfer { edge_names, edges, distance: param.into(), distance2: None, corner: None, tangent_chain: None },
                );
            } else {
                b.feature(feature, vec![], FeatureKind::Fillet { edge_names, edges, radius: param.into(), tangent_chain: None });
            }
        }
        if let Some(t) = &self.bottom_edge_fillet {
            // A round or 45° chamfer on some of the four bottom edges (roadmap 8.4), in the same
            // place in the tree: the edge from box corner `i` to `i + 1` is side l<i+1> meeting
            // the start cap.
            let (param, feature) = if t.chamfer { ("bottom_chamfer", "ChamferStart1") } else { ("bottom_fillet_r", "FilletStart1") };
            b.param(Param::user(param, t.r));
            let mids = [
                [f64::midpoint(at[0], at[0] + self.x), at[1]],
                [at[0] + self.x, f64::midpoint(at[1], at[1] + self.y)],
                [f64::midpoint(at[0], at[0] + self.x), at[1] + self.y],
                [at[0], f64::midpoint(at[1], at[1] + self.y)],
            ];
            let bottom = at[2];
            let edge_names: Vec<String> =
                (0..4).filter(|&i| t.edges[i]).map(|i| format!("F{extrude}:side:l{}|F{extrude}:start", i + 1)).collect();
            let edges: Vec<Vec3> = (0..4).filter(|&i| t.edges[i]).map(|i| [mids[i][0], mids[i][1], bottom]).collect();
            if t.chamfer {
                b.feature(
                    feature,
                    vec![],
                    FeatureKind::Chamfer { edge_names, edges, distance: param.into(), distance2: None, corner: None, tangent_chain: None },
                );
            } else {
                b.feature(feature, vec![], FeatureKind::Fillet { edge_names, edges, radius: param.into(), tangent_chain: None });
            }
        }
        b.build()
    }
}

impl ProfileSpec {
    /// The profile as a parametric history, its bounding box's corner at the origin; see
    /// [`ProfileSpec::to_design_at`].
    #[must_use]
    pub fn to_design(&self, name: &str) -> Design {
        self.to_design_at(name, [0.0; 3])
    }

    /// The profile as a parametric history with its bounding box's lowest corner at `at`,
    /// extruded along Z; see [`ProfileSpec::to_design_on`].
    #[must_use]
    pub fn to_design_at(&self, name: &str, at: Vec3) -> Design {
        self.to_design_on(name, at, Axis::Z)
    }

    /// The profile as a parametric history with its bounding box's lowest corner at `at`,
    /// extruded along `axis`, as mesh2cad writes an extruded outline: parameters `extrude_len`
    /// (the thickness), `extrude_0` (where it starts along the axis), `outline_<i>_len` per
    /// straight side, `outline_<i>_angle` on the longest slanted side, `arc_<i>_d` per arc side
    /// (its centre a free sketch point the solver places equidistant from the side's two
    /// corners), or — when the whole outline is one ellipse — one `Ellipse` curve dimensioned
    /// by `ellipse_a`/`ellipse_b` (the semi-axes) and `ellipse_angle` (the major axis from X);
    /// `hole_<n>_<a>/_<b>/_d` for the profile plane's world axis letters and
    /// `outline_fillet_r` (or `outline_fillet_r_<g>` per radius group when the corners are rounded
    /// with different radii);
    /// a sketch of the outline on the axis's plane (see [`Axis::plane`]), every side dimensioned
    /// by its own parameter (a line side's `Length`, an arc side's `Diameter`), an extrusion along
    /// the plane's normal, a move to where the part is,
    /// a fillet of every corner edge parallel to the axis (one `Fillet<g>` per radius group) and a
    /// hole per hole. The fillet comes
    /// before the holes: an inside corner's rounding adds material, and a hole may lie in it.
    #[must_use]
    #[allow(clippy::too_many_lines)] // the timeline in the order SolidCraft builds it, read best in one piece
    pub fn to_design_on(&self, name: &str, at: Vec3, axis: Axis) -> Design {
        let mut b = DesignBuilder::new(name);
        let top = "extrude_0 + extrude_len";
        b.param(Param::user("extrude_len", self.z)).param(Param::user("extrude_0", snap_mm(at[axis.index()])));
        let arcs = self.arc_sides();
        let splines = self.spline_sides();
        let has_arcs = arcs.iter().any(Option::is_some);
        let has_splines = splines.iter().any(Option::is_some);
        let has_curved = has_arcs || has_splines;
        // The outline's driving sides' parameters come first: a rectangular outline's base
        // extents are expressions on them (see `outline_base`), so they must be written before
        // the base (roadmap 8.1). An elliptical outline has no sides to dimension.
        let (dim, arc_equals, outline_lens, outline_angle, arc_params, spline_params) = if self.ellipse.is_some() {
            (Vec::new(), Vec::new(), Vec::new(), None, Vec::new(), Vec::new())
        } else {
            let (dim, arc_equals) =
                if has_curved { arc_polygon_dim(&self.corners, arcs, splines) } else { (polygon_dim(&self.corners), Vec::new()) };
            let lens = side_len_params(&mut b, "outline", &self.corners, arcs, splines, &dim);
            let angle = if has_curved { None } else { side_angle_param(&mut b, "outline", &self.corners) };
            let arc_params = if has_curved { arc_side_params(&mut b, "arc", arcs, &dim) } else { Vec::new() };
            let spline_params = if has_curved { spline_side_params(&mut b, "spline", splines) } else { Vec::new() };
            (dim, arc_equals, lens, angle, arc_params, spline_params)
        };
        // The outline's bounding box as the base the positions are anchored on (roadmap 8.1).
        let (base, scale) = outline_base(&mut b, axis, at, self, if self.ellipse.is_some() { None } else { Some(dim.as_slice()) });
        let pl = Placement::on(axis, at, base);
        hole_params(&mut b, &self.holes, &self.bosses, &pl);
        slot_params(&mut b, &self.slots, &pl);
        boss_params(&mut b, &self.bosses, &pl);
        block_params(&mut b, &self.pads, &self.pockets, &pl);
        let fillet_groups = radius_groups(&self.outline_fillet_rs);
        if let Some(r) = self.edge_fillet_r {
            b.param(Param::user("edge_fillet_r", r));
        }
        if fillet_groups.len() == 1 {
            b.param(Param::user("outline_fillet_r", fillet_groups[0].0));
        } else {
            for (g, (r, _)) in fillet_groups.iter().enumerate() {
                b.param(Param::user(format!("outline_fillet_r_{}", g + 1), *r));
            }
        }
        let sketch_geom = if let Some(e) = self.ellipse {
            // The whole outline is one ellipse: one `Ellipse` curve, dimensioned by the
            // semi-axes and the major axis's angle (see `ellipse_sketch`). The angle is mod π
            // (the ellipse has no direction), so it goes out as [0, 180) degrees.
            let angle = e.angle.rem_euclid(std::f64::consts::PI);
            let dims = ellipse_params(&mut b, "ellipse", e.a, e.b, angle);
            ellipse_sketch(e.centre, e.a, e.b, angle, &dims)
        } else if has_curved {
            polygon_sketch_arcs(&self.corners, arcs, splines, &outline_lens, &arc_params, &spline_params, &arc_equals)
        } else {
            polygon_sketch_dimensioned(&self.corners, &outline_lens, outline_angle.as_ref())
        };
        let sketch = b.feature("Sketch1", vec![], FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch: sketch_geom });
        let extrude = b.feature(
            "Extrude1",
            vec!["Body1".into()],
            FeatureKind::Extrude {
                sketch,
                profiles: Profiles::All,
                extent: Extent::positive("extrude_len"),
                operation: Operation::NewBody,
            },
        );
        b.feature(
            "Move1",
            vec![],
            FeatureKind::Move { bodies: vec!["Body1".into()], translate: base_translate(axis, at, "extrude_0"), turn: None },
        );
        if self.edge_fillet_r.is_some() && self.corners.len() == 4 {
            // A box rounded all over along X or Y: all twelve edges, as the Z plate's
            // `edge_fillet_r` (see `PlateSpec::to_design_at`) — the four along the axis between
            // the sides l1..l4 (side l<i> runs from corner i-1 to corner i), and each side's edge
            // at the extrusion's far cap (`top`) and on the sketch plane (`start`).
            let (corners, len) = (&self.corners, self.z);
            let side = |a: usize, b: usize| format!("F{extrude}:side:l{a}|F{extrude}:side:l{b}");
            let mut edge_names = vec![side(1, 4), side(1, 2), side(2, 3), side(3, 4)];
            let mut edges: Vec<Vec3> = corners.iter().map(|p| axis.world(at, p[0], p[1], len / 2.0)).collect();
            for i in 1..=4 {
                let (from, to) = (corners[i - 1], corners[i % 4]);
                let mid = [f64::midpoint(from[0], to[0]), f64::midpoint(from[1], to[1])];
                edge_names.push(format!("F{extrude}:side:l{i}|F{extrude}:top"));
                edges.push(axis.world(at, mid[0], mid[1], len));
                edge_names.push(format!("F{extrude}:side:l{i}|F{extrude}:start"));
                edges.push(axis.world(at, mid[0], mid[1], 0.0));
            }
            b.feature(
                "EdgeFillet1",
                vec![],
                FeatureKind::Fillet { edge_names, edges, radius: "edge_fillet_r".into(), tangent_chain: None },
            );
        }
        if !fillet_groups.is_empty() {
            let n = self.corners.len();
            for (g, (_, idxs)) in fillet_groups.iter().enumerate() {
                let (name, radius) = if fillet_groups.len() == 1 {
                    ("Fillet1".to_owned(), "outline_fillet_r".to_owned())
                } else {
                    (format!("Fillet{}", g + 1), format!("outline_fillet_r_{}", g + 1))
                };
                // Corner i joins line l<i> (ending there) and line l<i+1> (starting there).
                let edge_names = idxs
                    .iter()
                    .map(|&i| {
                        let (a, b) = (if i == 0 { n } else { i }, i + 1);
                        let (a, b) = (a.min(b), a.max(b));
                        format!("F{extrude}:side:l{a}|F{extrude}:side:l{b}")
                    })
                    .collect();
                let edges = idxs.iter().map(|&i| axis.world(at, self.corners[i][0], self.corners[i][1], self.z / 2.0)).collect();
                b.feature(name, vec![], FeatureKind::Fillet { edge_names, edges, radius, tangent_chain: None });
            }
        }
        cutout_features(&mut b, &self.cutouts, at, axis, self.z, &pl);
        // A hole coming out of a boss's top is drilled from there, so the bosses stand first.
        let bored = self.holes.iter().any(|h| boss_bored_by(h, &self.bosses).is_some());
        if bored {
            boss_features(&mut b, &self.bosses, at, self.z, axis, top, "extrude_0", extrude);
        }
        let mut pending_rims = Vec::new();
        hole_features(
            &mut b,
            &self.holes,
            at,
            axis,
            top,
            "extrude_0",
            self.z,
            extrude,
            &self.outline_pockets,
            self.pockets.len(),
            crate::plate::tolerance(scale),
            &self.bosses,
            &mut pending_rims,
        );
        slot_features(&mut b, &self.slots, at, axis);
        if !bored {
            boss_features(&mut b, &self.bosses, at, self.z, axis, top, "extrude_0", extrude);
        }
        block_features(&mut b, &self.pads, &self.pockets, &self.outline_pockets, at, axis, top, "extrude_0", &mut pending_rims, &pl);
        b.build()
    }
}

/// One user parameter `<p>_a` and `<p>_b` (the ellipse's semi-axes, mm) and `<p>_angle` (its
/// major axis's angle from the sketch's X axis, in degrees, `angle` in radians, already in
/// [0, π)) for an ellipse, plus the model parameters driving its sketch's `Length`, `Radius` and
/// `Angle` constraints — `p` is `ellipse` for an outline, `cutout_<n>_ellipse` for a cut-out —
/// so the ellipse re-dimensions in SolidCraft side by side like a rectangle's.
fn ellipse_params(b: &mut DesignBuilder, p: &str, a: f64, b_: f64, angle: f64) -> EllipseDimensions {
    b.param(Param::user(format!("{p}_a"), a));
    let ma = b.next_model_param_name();
    b.param(Param::model(&ma, format!("{p}_a")));
    b.param(Param::user(format!("{p}_b"), b_));
    let mb = b.next_model_param_name();
    b.param(Param::model(&mb, format!("{p}_b")));
    // A hundredth of a degree, as a countersink's angle: the radians round trip is not exact.
    b.param(Param::angle(format!("{p}_angle"), (angle.to_degrees() * 100.0).round() / 100.0));
    let mang = b.next_model_param_name();
    b.param(Param::model_angle(&mang, format!("{p}_angle")));
    EllipseDimensions { a: ma, b: mb, angle: mang }
}

/// One user parameter `<prefix>_<i>_angle` for the polygon's longest slanted side (see
/// [`dimensioned_angle`]) and a model parameter driving its `Angle` constraint in the sketch, so
/// a slanted polygon re-angles in SolidCraft too. `None` when no side is slanted.
pub(crate) fn side_angle_param(b: &mut DesignBuilder, prefix: &str, corners: &[[f64; 2]]) -> Option<PolygonAngle> {
    let side = dimensioned_angle(corners)?;
    let (a, c) = (corners[side], corners[(side + 1) % corners.len()]);
    // The side's own direction, as drawn: the angle from the X axis in [0, 360) degrees (the
    // `Angle` constraint turns line `b` as drawn, so collapsing to [0, 180) would mirror a
    // side pointing below the X axis).
    let degrees = (c[1] - a[1]).atan2(c[0] - a[0]).to_degrees().rem_euclid(360.0);
    let user = format!("{prefix}_{}_angle", side + 1);
    b.param(Param::angle(&user, degrees));
    let model = b.next_model_param_name();
    b.param(Param::model_angle(&model, &user));
    Some(PolygonAngle { side, degrees, param: model })
}

/// Which sides of `corners` drive their `Length`: [`dimensioned_sides`], or
/// [`dimensioned_sides_for_angle`] when the polygon has an angle side (see
/// [`dimensioned_angle`]).
pub(crate) fn polygon_dim(corners: &[[f64; 2]]) -> Vec<bool> {
    match dimensioned_angle(corners) {
        Some(angle) => dimensioned_sides_for_angle(corners, angle),
        None => dimensioned_sides(corners),
    }
}

/// A straight-sided polygon's sketch parameters, as `<prefix>_<i>_len` per driving side and
/// `<prefix>_<i>_angle` on its longest slanted side: the `Length` and `Angle` model parameters
/// for [`polygon_sketch_dimensioned`]/[`polygons_sketch_dimensioned`], so the polygon
/// re-dimensions in SolidCraft side by side like a plate's outline.
pub(crate) fn dimensioned_polygon_params(
    b: &mut DesignBuilder,
    prefix: &str,
    corners: &[[f64; 2]],
) -> (Vec<Option<String>>, Option<PolygonAngle>) {
    let dim = polygon_dim(corners);
    let lens = side_len_params(b, prefix, corners, &vec![None; corners.len()], &vec![None; corners.len()], &dim);
    let angle = side_angle_param(b, prefix, corners);
    (lens, angle)
}

/// Which sides of a polygon with arc sides `arcs` drive, and which arc side pairs share one
/// radius: an arc side's curve closes the loop differently from its chord, so it always drives
/// (its `Diameter`), even where its chord would be the derived side of a parallel group. A
/// straight side between two arc sides whose length equals the centres' separation ties the two
/// radii together (their endpoints' offsets from the centres are equal), so alongside both
/// driving diameters it must not drive: changing one driving diameter alone would leave no
/// solution — let the side adjust instead. When the side is also tangent to both arcs at its
/// ends (a stadium's straight sides are), the tangents force both radii to half the sides'
/// distance, so the two arcs share one radius: an `Equal` constraint ties them and only the
/// first drives its `Diameter`, exactly as a slot's two ends do. And an arc side tangent to both
/// its neighbouring straight sides, which run parallel, spans them at its diameter: in a
/// four-sided loop the opposite side connects their far ends square to them and so has that same
/// length, so alongside the arc's driving `Diameter` it must not drive (a semicircular top on a
/// rectangle — the two tangents force the neighbouring sides' separation to the diameter, and
/// changing one parameter alone would leave no solution). Whatever still drives more than the loop
/// leaves open is let go by [`release_conflicts`].
#[allow(clippy::many_single_char_names)] // points a..f, directions u, v, w, as in the geometry
pub(crate) fn arc_polygon_dim(
    corners: &[[f64; 2]],
    arcs: &[Option<ArcSide>],
    splines: &[Option<SplineSide>],
) -> (Vec<bool>, Vec<(usize, usize)>) {
    let mut dim = dimensioned_sides(corners);
    for (i, arc) in arcs.iter().enumerate() {
        if arc.is_some() {
            dim[i] = true;
        }
    }
    let n = corners.len();
    let mut arc_equals: Vec<(usize, usize)> = Vec::new();
    for i in 0..n {
        if !dim[i] || arcs.get(i).is_some_and(Option::is_some) {
            continue;
        }
        let (Some(prev), Some(next)) = (arcs.get((i + n - 1) % n).copied().flatten(), arcs.get((i + 1) % n).copied().flatten()) else {
            continue;
        };
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let len = (a[0] - b[0]).hypot(a[1] - b[1]);
        let dc = (prev.centre[0] - next.centre[0]).hypot(prev.centre[1] - next.centre[1]);
        let cross = (b[0] - a[0]) * (next.centre[1] - prev.centre[1]) - (b[1] - a[1]) * (next.centre[0] - prev.centre[0]);
        if cross.abs() <= 1e-9 * len * dc && (len - dc).abs() <= 1e-6 * len.max(1.0) {
            dim[i] = false;
            let (prev_side, next_side) = ((i + n - 1) % n, (i + 1) % n);
            let known = arc_equals.iter().any(|&(x, y)| (x, y) == (prev_side, next_side) || (x, y) == (next_side, prev_side));
            if !known && line_arc_tangent(b, a, prev.centre, prev.r) && line_arc_tangent(a, b, next.centre, next.r) {
                arc_equals.push((prev_side, next_side));
                dim[next_side] = false;
            }
        }
    }
    // The tangent-tangent arc of the doc comment: release the opposite side of a four-sided loop.
    for j in 0..n {
        let Some(arc) = arcs.get(j).copied().flatten() else { continue };
        if !dim[j] {
            continue;
        }
        let (prev, next) = ((j + n - 1) % n, (j + 1) % n);
        if arcs.get(prev).is_some_and(Option::is_some) || arcs.get(next).is_some_and(Option::is_some) {
            continue;
        }
        let (a, b) = (corners[prev], corners[j]);
        let (c, d) = (corners[next], corners[(j + 2) % n]);
        if !line_arc_tangent(a, b, arc.centre, arc.r) || !line_arc_tangent(d, c, arc.centre, arc.r) {
            continue;
        }
        let (u, w) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
        let (lu, lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
        if (u[0] * w[1] - u[1] * w[0]).abs() > 1e-9 * lu * lw {
            continue; // the neighbouring sides are not parallel
        }
        let opp = (j + 2) % n;
        if arcs.get(opp).is_some_and(Option::is_some) || (opp + 1) % n != prev {
            continue; // no single opposite side connects their far ends (the loop is not four-sided)
        }
        let (e, f) = (corners[opp], corners[(opp + 1) % n]);
        let v = [f[0] - e[0], f[1] - e[1]];
        if (v[0] * u[0] + v[1] * u[1]).abs() > 1e-9 * v[0].hypot(v[1]) * lu {
            continue; // the opposite side is not square to them, so its length is not the diameter
        }
        dim[opp] = false;
    }
    one_diameter_per_circle(corners, arcs, &mut dim, &mut arc_equals);
    release_conflicts(corners, arcs, splines, &arc_equals, &mut dim);
    (dim, arc_equals)
}

/// Arc sides that share their centre and an endpoint are pieces of one circle (a full circle's two
/// semicircles, the two halves of an arc of more than a half circle): the sketch's shared points tie
/// their radii, so one of them drives its `Diameter`. Two driving diameters would contradict each
/// other as soon as one is changed. The same holds across the ties `equals` that tangents make, and a
/// tie between circles that are tied already is dropped. Concentric arcs with their own endpoints keep
/// their own diameters.
fn one_diameter_per_circle(corners: &[[f64; 2]], arcs: &[Option<ArcSide>], dim: &mut [bool], equals: &mut Vec<(usize, usize)>) {
    let n = arcs.len();
    let mut circle: Vec<usize> = (0..n).collect();
    let mut tie = |i: usize, j: usize| {
        let (to, from) = (circle[i], circle[j]);
        circle.iter_mut().filter(|c| **c == from).for_each(|c| *c = to);
        to != from
    };
    for i in 0..n {
        for j in i + 1..n {
            if same_circle(corners, arcs, i, j) {
                tie(i, j);
            }
        }
    }
    equals.retain(|&(i, j)| tie(i, j));
    for of in 0..n {
        let sides: Vec<usize> = (0..n).filter(|&i| circle[i] == of && arcs[i].is_some()).collect();
        let Some(&first) = sides.first() else { continue };
        let drives = sides.iter().copied().find(|&i| dim[i]).unwrap_or(first);
        for i in sides {
            dim[i] = i == drives;
        }
    }
}

/// Whether the arc sides `i` and `j` have the same centre and meet in a corner.
fn same_circle(corners: &[[f64; 2]], arcs: &[Option<ArcSide>], i: usize, j: usize) -> bool {
    let near = |p: [f64; 2], q: [f64; 2], tol: f64| (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    let (Some(a), Some(b)) = (arcs[i], arcs[j]) else { return false };
    let ends = |k: usize| [corners[k], corners[(k + 1) % corners.len()]];
    near(a.centre, b.centre, 1e-9 * a.r.max(b.r).max(1.0)) && ends(i).iter().any(|p| ends(j).iter().any(|q| near(*p, *q, 1e-9)))
}

/// One user parameter `<prefix>_<i>_len` per driving straight side of `corners` and a model
/// parameter driving its `Length` constraint in the sketch, so the polygon re-dimensions in
/// SolidCraft side by side, like the rectangle's `base_x`/`base_y`. `arcs` and `splines` mark the
/// curved sides (they drive their `Diameter` or their fit points instead, see
/// [`arc_side_params`]/[`spline_side_params`]); `dim` says which straight
/// sides drive — [`polygon_dim`], adjusted for the arc ties in [`ProfileSpec::to_design_on`].
/// Returns the model parameters' names, `None` for a side that does not drive.
pub(crate) fn side_len_params(
    b: &mut DesignBuilder,
    prefix: &str,
    corners: &[[f64; 2]],
    arcs: &[Option<ArcSide>],
    splines: &[Option<SplineSide>],
    dim: &[bool],
) -> Vec<Option<String>> {
    let n = corners.len();
    (0..n)
        .map(|i| {
            if !dim[i] || arcs.get(i).is_some_and(Option::is_some) || splines.get(i).is_some_and(Option::is_some) {
                return None;
            }
            let (a, c) = (corners[i], corners[(i + 1) % n]);
            let len = side_len(a, c);
            let user = format!("{prefix}_{}_len", i + 1);
            b.param(Param::user(&user, len));
            let model = b.next_model_param_name();
            b.param(Param::model(&model, &user));
            Some(model)
        })
        .collect()
}

/// The parameters of a spline side: one user parameter pair `<prefix>_<i>_<k>_x` and
/// `<prefix>_<i>_<k>_y` per interior fit point `k` (the outline's prefix is `spline`, a cut-out's
/// `cutout_<n>_spline`), each placing the sketch point the `spline` curve passes through (see
/// [`polygon_sketch_arcs`]). Returns the parameter names per side, `None` for a side that is no
/// spline.
pub(crate) fn spline_side_params(
    b: &mut DesignBuilder,
    prefix: &str,
    splines: &[Option<SplineSide>],
) -> Vec<Option<Vec<(String, String)>>> {
    splines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let spline = s.as_ref()?;
            let interior = &spline.pts[1..spline.pts.len().saturating_sub(1)];
            let mut params = Vec::with_capacity(interior.len());
            for (k, p) in interior.iter().enumerate() {
                let user_x = format!("{prefix}_{}_{}_x", i + 1, k + 1);
                let user_y = format!("{prefix}_{}_{}_y", i + 1, k + 1);
                b.param(Param::user(&user_x, snap_mm(p[0])));
                b.param(Param::user(&user_y, snap_mm(p[1])));
                params.push((user_x, user_y));
            }
            Some(params)
        })
        .collect()
}

/// Like [`spline_side_params`], but for a cut-out's spline sides drawn after the move, in world
/// sketch coordinates: each interior fit point's x/y parameter is anchored on the part's base
/// (roadmap 8.1), so the spline translates with the cut-out's pinned corner instead of deforming
/// when the base moves. `splines` are in the profile frame.
fn spline_side_params_anchored(
    b: &mut DesignBuilder,
    prefix: &str,
    splines: &[Option<SplineSide>],
    pl: &Placement,
    axis: Axis,
) -> Vec<Option<Vec<(String, String)>>> {
    splines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let spline = s.as_ref()?;
            let interior = &spline.pts[1..spline.pts.len().saturating_sub(1)];
            let mut params = Vec::with_capacity(interior.len());
            for (k, q) in interior.iter().enumerate() {
                let user_x = format!("{prefix}_{}_{}_x", i + 1, k + 1);
                let user_y = format!("{prefix}_{}_{}_y", i + 1, k + 1);
                if let Some(exprs) = cutout_anchor_exprs(pl, axis, *q) {
                    b.param(Param::user_expr(&user_x, exprs[0].clone()));
                    b.param(Param::user_expr(&user_y, exprs[1].clone()));
                } else {
                    let p = axis.sketch_point(pl.at, *q).map(snap_mm);
                    b.param(Param::user(&user_x, p[0]));
                    b.param(Param::user(&user_y, p[1]));
                }
                params.push((user_x, user_y));
            }
            Some(params)
        })
        .collect()
}

/// The parameters of an arc side: when the side drives, a user parameter `<prefix>_<i>_d` (the
/// outline's prefix is `arc`, a cut-out's `cutout_<n>_arc`) plus the model parameter driving the
/// arc's `Diameter` constraint. The arc's centre is not placed by a parameter: it is a free
/// sketch point the solver keeps equidistant from the side's two corners at the driving
/// diameter (see [`polygon_sketch_arcs`]), so changing one `<prefix>_<i>_d` leaves the sketch
/// solvable.
pub(crate) fn arc_side_params(b: &mut DesignBuilder, prefix: &str, arcs: &[Option<ArcSide>], dim: &[bool]) -> Vec<Option<String>> {
    let n = arcs.len();
    (0..n)
        .map(|i| {
            let arc = arcs.get(i).copied().flatten()?;
            if dim[i] {
                let user = format!("{prefix}_{}_d", i + 1);
                b.param(Param::user(&user, snap_dim(2.0 * arc.r)));
                let model = b.next_model_param_name();
                b.param(Param::model(&model, &user));
                Some(model)
            } else {
                None
            }
        })
        .collect()
}

/// The slots' parameters, as mesh2cad names them: `slot_<n>_len` (between the end centres),
/// `_w`, the middle's two profile-plane coordinates (in world coordinates, named after their
/// world axis letters) and `_angle` (of the long axis from the profile's first axis).
fn slot_params(b: &mut DesignBuilder, slots: &[SlotSpec], pl: &Placement) {
    for (i, s) in slots.iter().enumerate() {
        let p = format!("slot_{}", i + 1);
        b.param(Param::user(format!("{p}_len"), s.len)).param(Param::user(format!("{p}_w"), s.w));
        pos_params(b, &p, pl, [s.x, s.y]);
        b.param(Param::angle(format!("{p}_angle"), s.angle));
    }
}

/// The expression placing a slot's middle in sketch coordinates on the axis's plane: the
/// parameter named after the profile coordinate's world axis, negated where the plane's sketch
/// axis runs against the world axis (the XZ plane's sketch y is -Z).
fn sketch_pos_expr(p: &str, axis: Axis, i: usize) -> String {
    let name = format!("{p}_{}", axis.profile_letter(i));
    if axis.profile_sign(i) < 0.0 { format!("-{name}") } else { name }
}

/// A sketch of each slot on the profile plane, at its world profile coordinates for a part whose
/// corner is at `at`, and a cut through everything both ways from it. The sketch's dimensions are
/// model parameters driven by the slot's user parameters.
fn slot_features(b: &mut DesignBuilder, slots: &[SlotSpec], at: Vec3, axis: Axis) {
    for (i, s) in slots.iter().enumerate() {
        let p = format!("slot_{}", i + 1);
        let mut model = |expr: String, angle: bool| {
            let name = b.next_model_param_name();
            b.param(if angle { Param::model_angle(&name, expr) } else { Param::model(&name, expr) });
            name
        };
        let centre = axis.sketch_point(at, [s.x, s.y]).map(snap_mm);
        let dims = SlotDimensions {
            len: model(format!("{p}_len"), false),
            w: model(format!("{p}_w"), false),
            x: sketch_pos_expr(&p, axis, 0),
            y: sketch_pos_expr(&p, axis, 1),
            angle: Some(model(format!("{p}_angle"), true)),
        };
        let n = i + 1;
        let sketch = b.feature(
            format!("Slot{n}Sketch"),
            vec![],
            FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch: slot_sketch(centre, s.len, s.w, s.angle, &dims) },
        );
        b.feature(
            format!("Slot{n}"),
            vec![],
            FeatureKind::Extrude { sketch, profiles: Profiles::All, extent: Extent::through_all(), operation: Operation::Cut },
        );
    }
}

/// The cut-outs as one sketch on the profile plane (at their world profile coordinates for a part
/// whose corner is at `at`, `z` thick along the axis) and a cut through everything both ways from
/// it. It comes after the outline's fillet: a cut-out may lie in the material an inside corner's
/// rounding adds. When every cut-out is straight-sided with sharp corners they share that one
/// sketch; as soon as one cut-out has an arc side, rounded corners or is one full ellipse, each
/// cut-out gets its own
/// `Cutout<n>Sketch` and `Cutout<n>` cut, the arc-sided ones drawn as [`polygon_sketch_arcs`] with
/// an arc side's `Diameter` driven by `cutout_<n>_arc_<i>_d`, an elliptical one drawn as
/// [`ellipse_sketch`] with `cutout_<n>_ellipse_a`/`_b`/`_angle`, and a cut-out whose every corner
/// is
/// rounded drawn sharp and then filleted on its vertical edges (one `Cutout<n>Fillet<g>` per
/// radius group, after the cut whose edges it rounds), radius `cutout_<n>_fillet_r` (or
/// `cutout_<n>_fillet_r_<g>` per group), like the outline's corners.
/// The expressions placing a cut-out's anchor point (its first corner, or an elliptical one's
/// centre) in sketch coordinates, anchored on the part's base where it has one (roadmap 8.1) —
/// the cut-out then follows the base when it is resized or moved, like the holes do. `None` for
/// a part without base parameters.
fn cutout_anchor_exprs(pl: &Placement, axis: Axis, q: [f64; 2]) -> Option<[String; 2]> {
    let base = pl.base.as_ref()?;
    let mut out = [String::new(), String::new()];
    for i in 0..2 {
        let w = axis.profile_axes()[i];
        let world = anchored(&base.anchors[w], from_low(pl, i, q[i]), base.size[i], base.tol);
        // The sketch axis runs against the world axis where the profile sign is −1 (the XZ
        // plane's sketch y is −Z).
        out[i] = if axis.profile_sign(i) < 0.0 { format!("-({world})") } else { world };
    }
    Some(out)
}

/// Pins the sketch point `idx` with the expressions that place it, so its polygon follows the
/// base (roadmap 8.1).
fn pin_point(sketch: &mut Sketch, idx: usize, exprs: &[String; 2]) {
    let p = &mut sketch.points[idx];
    p.fixed = true;
    p.exprs = Some(PointExprs { x: exprs[0].clone(), y: exprs[1].clone() });
}

fn cutout_features(b: &mut DesignBuilder, cutouts: &[CutoutSpec], at: Vec3, axis: Axis, z: f64, pl: &Placement) {
    if cutouts.is_empty() {
        return;
    }
    if !cutouts.iter().any(|c| c.has_arcs() || c.has_splines() || c.has_rounds() || c.ellipse.is_some()) {
        let sketched: Vec<Vec<[f64; 2]>> =
            cutouts.iter().map(|c| c.corners.iter().map(|p| axis.sketch_point(at, *p).map(snap_mm)).collect()).collect();
        let lens: Vec<Vec<Option<String>>> = sketched
            .iter()
            .enumerate()
            .map(|(k, poly)| {
                side_len_params(b, &format!("cutout_{}", k + 1), poly, &vec![None; poly.len()], &vec![None; poly.len()], &polygon_dim(poly))
            })
            .collect();
        let angles: Vec<Option<PolygonAngle>> =
            sketched.iter().enumerate().map(|(k, poly)| side_angle_param(b, &format!("cutout_{}", k + 1), poly)).collect();
        let mut geom = polygons_sketch_dimensioned(&sketched, &lens, &angles);
        // Pin each cut-out's first corner on the base (roadmap 8.1); the shared X axis line, when
        // any polygon angles, sits after the origin and before the polygons' points.
        let first = 1 + usize::from(angles.iter().any(Option::is_some)) * 2;
        let mut idx = first;
        for c in cutouts {
            if let Some(exprs) = cutout_anchor_exprs(pl, axis, c.corners[0]) {
                pin_point(&mut geom, idx, &exprs);
            }
            idx += c.corners.len();
        }
        let sketch = b.feature("CutoutsSketch", vec![], FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch: geom });
        b.feature(
            "Cutouts",
            vec![],
            FeatureKind::Extrude { sketch, profiles: Profiles::All, extent: Extent::through_all(), operation: Operation::Cut },
        );
        return;
    }
    for (k, c) in cutouts.iter().enumerate() {
        let p = format!("cutout_{}", k + 1);
        let poly: Vec<[f64; 2]> = c.corners.iter().map(|q| axis.sketch_point(at, *q).map(snap_mm)).collect();
        let anchor = if let Some(e) = &c.ellipse { Some(e.centre) } else { c.corners.first().copied() };
        let mut sketch_geom = if let Some(e) = &c.ellipse {
            // A cut-out that is one full ellipse: drawn at its world profile coordinates, the
            // centre and the major-axis end mapped into sketch coordinates, so the angle is
            // read off them (a reflection in the map negates it, as it should).
            let centre = axis.sketch_point(at, e.centre).map(snap_mm);
            let end = axis.sketch_point(at, e.major_end()).map(snap_mm);
            let angle = (end[1] - centre[1]).atan2(end[0] - centre[0]).rem_euclid(std::f64::consts::PI);
            let dims = ellipse_params(b, &format!("{p}_ellipse"), e.a, e.b, angle);
            ellipse_sketch(centre, e.a, e.b, angle, &dims)
        } else if c.has_arcs() || c.has_splines() {
            let arcs: Vec<Option<ArcSide>> = c
                .arc_sides()
                .iter()
                .map(|a| a.map(|a| ArcSide { centre: axis.sketch_point(at, a.centre).map(snap_mm), r: a.r, cw: a.cw }))
                .collect();
            let splines: Vec<Option<SplineSide>> = c
                .spline_sides()
                .iter()
                .map(|s| s.as_ref().map(|s| SplineSide { pts: s.pts.iter().map(|q| axis.sketch_point(at, *q).map(snap_mm)).collect() }))
                .collect();
            let (dim, arc_equals) = arc_polygon_dim(&poly, &arcs, &splines);
            let lens = side_len_params(b, &p, &poly, &arcs, &splines, &dim);
            let arc_params = arc_side_params(b, &format!("{p}_arc"), &arcs, &dim);
            let spline_params = spline_side_params_anchored(b, &format!("{p}_spline"), c.spline_sides(), pl, axis);
            polygon_sketch_arcs(&poly, &arcs, &splines, &lens, &arc_params, &spline_params, &arc_equals)
        } else {
            let lens = side_len_params(b, &p, &poly, &vec![None; poly.len()], &vec![None; poly.len()], &polygon_dim(&poly));
            let angle = side_angle_param(b, &p, &poly);
            polygon_sketch_dimensioned(&poly, &lens, angle.as_ref())
        };
        // Pin the anchor point (the first corner, or an ellipse's centre — point p1 after the
        // origin) on the base (roadmap 8.1).
        if let Some(exprs) = anchor.and_then(|q| cutout_anchor_exprs(pl, axis, q)) {
            pin_point(&mut sketch_geom, 1, &exprs);
        }
        let sketch = b.feature(
            format!("Cutout{}Sketch", k + 1),
            vec![],
            FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch: sketch_geom },
        );
        let cut = b.feature(
            format!("Cutout{}", k + 1),
            vec![],
            FeatureKind::Extrude { sketch, profiles: Profiles::All, extent: Extent::through_all(), operation: Operation::Cut },
        );
        cutout_fillet_features(b, &p, k + 1, c, cut, at, axis, z);
    }
}

/// A cut-out whose every corner is rounded: a fillet of its vertical edges, one feature per
/// radius group, after the `Cutout<n>` cut whose edges it rounds (corner i joins line `l<i>`
/// ending there and `l<i+1>` starting there, as for the outline's corners), radius
/// `cutout_<n>_fillet_r` (or `cutout_<n>_fillet_r_<g>` per group).
#[allow(clippy::too_many_arguments)] // one part of one cut-out's features
#[allow(clippy::many_single_char_names)] // line numbers a, b, as in the outline's fillet
fn cutout_fillet_features(b: &mut DesignBuilder, p: &str, n: usize, c: &CutoutSpec, cut: u32, at: Vec3, axis: Axis, z: f64) {
    let fillet_groups = radius_groups(&c.fillet_rs);
    if fillet_groups.is_empty() {
        return;
    }
    if fillet_groups.len() == 1 {
        b.param(Param::user(format!("{p}_fillet_r"), fillet_groups[0].0));
    } else {
        for (g, (r, _)) in fillet_groups.iter().enumerate() {
            b.param(Param::user(format!("{p}_fillet_r_{}", g + 1), *r));
        }
    }
    let m = c.corners.len();
    for (g, (_, idxs)) in fillet_groups.iter().enumerate() {
        let (name, radius) = if fillet_groups.len() == 1 {
            (format!("Cutout{n}Fillet"), format!("{p}_fillet_r"))
        } else {
            (format!("Cutout{n}Fillet{}", g + 1), format!("{p}_fillet_r_{}", g + 1))
        };
        let edge_names = idxs
            .iter()
            .map(|&i| {
                let (a, b) = (if i == 0 { m } else { i }, i + 1);
                let (a, b) = (a.min(b), a.max(b));
                format!("F{cut}:side:l{a}|F{cut}:side:l{b}")
            })
            .collect();
        let edges = idxs.iter().map(|&i| axis.world(at, c.corners[i][0], c.corners[i][1], z / 2.0)).collect();
        b.feature(name, vec![], FeatureKind::Fillet { edge_names, edges, radius, tangent_chain: None });
    }
}

/// The bosses' parameters, as mesh2cad names them: `boss_<n>_d`, `_h` (above the face the boss
/// stands on), `_fillet` (the round at its foot, if it has one) and the centre's two
/// profile-plane coordinates (in world coordinates).
fn boss_params(b: &mut DesignBuilder, bosses: &[BossSpec], pl: &Placement) {
    for (i, s) in bosses.iter().enumerate() {
        let p = format!("boss_{}", i + 1);
        b.param(Param::user(format!("{p}_d"), s.d)).param(Param::user(format!("{p}_h"), s.h));
        if let Some(f) = s.fillet {
            b.param(Param::user(format!("{p}_fillet"), f));
        }
        pos_params(b, &p, pl, [s.x, s.y]);
        if let Some(draft) = s.draft_deg {
            b.param(Param::angle(format!("{p}_draft_deg"), draft));
        } else if let Some(BossChamfer { w, h }) = s.chamfer {
            // A 45° chamfer is one parameter, as mesh2cad writes it.
            if (w - h).abs() < 1e-9 {
                b.param(Param::user(format!("{p}_chamfer"), w));
            } else {
                b.param(Param::user(format!("{p}_chamfer_h"), h)).param(Param::user(format!("{p}_chamfer_w"), w));
            }
        }
    }
}

/// A cylinder joined to the part per boss, standing on the face at height `top` (its
/// expression) along the axis, and a fillet of its foot where it has one: the edge between the
/// extrusion `extrude`'s top face and the cylinder's side, picked at the boss's +X side on a
/// part `z` thick whose corner is at `at`.
#[allow(clippy::too_many_arguments)] // the part's frame, its two faces and the extrusion
fn boss_features(b: &mut DesignBuilder, bosses: &[BossSpec], at: Vec3, z: f64, axis: Axis, top: &str, bottom: &str, extrude: u32) {
    for (i, s) in bosses.iter().enumerate() {
        let p = format!("boss_{}", i + 1);
        // A bottom boss stands on the extrusion's start face and points against the axis; its
        // free end lies `h` below it.
        let (face, dir, foot_w, end_w, foot_face) = if s.bottom {
            {
                // Built component-wise, so no -0.0.
                let mut down = [0.0; 3];
                down[axis.index()] = -1.0;
                (bottom, down, 0.0, -s.h, "start")
            }
        } else {
            (top, axis.dir(), z, z + s.h, "top")
        };
        let kind = if s.draft_deg.is_some() {
            FeatureKind::Cone {
                base: world_exprs(&p, axis, face),
                axis: dir,
                radius: format!("{p}_d / 2"),
                top_radius: format!("{p}_d / 2 - {p}_h * tan({p}_draft_deg)"),
                height: format!("{p}_h"),
                operation: Operation::Join,
            }
        } else {
            FeatureKind::Cylinder {
                base: world_exprs(&p, axis, face),
                axis: dir,
                radius: format!("{p}_d / 2"),
                height: format!("{p}_h"),
                operation: Operation::Join,
            }
        };
        let cylinder = b.feature(format!("Boss{}", i + 1), vec![], kind);
        if let Some(BossChamfer { w, h }) = s.chamfer {
            // SolidCraft measures the first distance along the face that faces up most: a top
            // boss's free end (in from the side), a bottom boss's side (down from its end).
            let (distance, distance2) = if (w - h).abs() < 1e-9 {
                (format!("{p}_chamfer"), None)
            } else if s.bottom {
                (format!("{p}_chamfer_h"), Some(format!("{p}_chamfer_w")))
            } else {
                (format!("{p}_chamfer_w"), Some(format!("{p}_chamfer_h")))
            };
            b.feature(
                format!("Boss{}Chamfer", i + 1),
                vec![],
                FeatureKind::Chamfer {
                    edge_names: vec![format!("F{cylinder}:side|F{cylinder}:top")],
                    edges: vec![axis.world(at, s.x + s.d / 2.0, s.y, end_w)],
                    distance,
                    distance2,
                    corner: None,
                    tangent_chain: None,
                },
            );
        }
        if s.fillet.is_some() {
            b.feature(
                format!("Boss{}Fillet", i + 1),
                vec![],
                FeatureKind::Fillet {
                    edge_names: vec![format!("F{extrude}:{foot_face}|F{cylinder}:side")],
                    edges: vec![axis.world(at, s.x + s.d / 2.0, s.y, foot_w)],
                    radius: format!("{p}_fillet"),
                    tangent_chain: None,
                },
            );
        }
    }
}

/// The side bosses' parameters, numbered after the top bosses: `boss_<n>_d`, `boss_<n>_h` and the
/// axis's two world coordinates across the wall (`boss_<n>_y`/`_z` on an X wall, `boss_<n>_x`/`_z`
/// on a Y wall), anchored on the plate's base (see [`anchored`]); `size` is the plate's extent.
fn side_boss_params(b: &mut DesignBuilder, bosses: &[SideBossSpec], size: [f64; 3], pl: &Placement, base: usize) {
    let tol = pl.base.as_ref().map_or(0.0, |base| base.tol);
    let anchors = plate_anchors();
    for (i, s) in bosses.iter().enumerate() {
        let p = format!("boss_{}", base + i + 1);
        b.param(Param::user(format!("{p}_d"), s.d)).param(Param::user(format!("{p}_h"), s.h));
        // Across the wall and up it, each anchored on the base (roadmap 8.1).
        let horiz = match s.wall {
            Wall::PosX | Wall::NegX => 1,
            Wall::PosY | Wall::NegY => 0,
        };
        let letter = ["x", "y"][horiz];
        b.param(Param::user_expr(format!("{p}_{letter}"), anchored(&anchors[horiz], s.at[0], size[horiz], tol)));
        b.param(Param::user_expr(format!("{p}_z"), anchored(&anchors[2], s.at[1], size[2], tol)));
    }
}

/// One `cylinder` joined per side boss (roadmap 3.10): its base on the wall's expression, its
/// axis the wall's outward normal, so it protrudes from the wall. A plate is always a Z
/// extrusion, so the walls' expressions are the `base_*` parameters'.
fn side_boss_features(b: &mut DesignBuilder, bosses: &[SideBossSpec], base: usize) {
    for (i, s) in bosses.iter().enumerate() {
        let n = base + i + 1;
        let p = format!("boss_{n}");
        let (axis, wall) = match s.wall {
            Wall::PosX => ([1.0, 0.0, 0.0], "base_cx + base_x / 2"),
            Wall::NegX => ([-1.0, 0.0, 0.0], "base_cx - base_x / 2"),
            Wall::PosY => ([0.0, 1.0, 0.0], "base_cy + base_y / 2"),
            Wall::NegY => ([0.0, -1.0, 0.0], "base_cy - base_y / 2"),
        };
        let base3 = match s.wall {
            Wall::PosX | Wall::NegX => [wall.to_owned(), format!("{p}_y"), format!("{p}_z")],
            Wall::PosY | Wall::NegY => [format!("{p}_x"), wall.to_owned(), format!("{p}_z")],
        };
        b.feature(
            format!("Boss{n}"),
            vec![],
            FeatureKind::Cylinder { base: base3, axis, radius: format!("{p}_d / 2"), height: format!("{p}_h"), operation: Operation::Join },
        );
    }
}

/// The pads' and the pockets' parameters: `pad_<n>_w` (along the profile's first axis), `_l`
/// (along its second), `_h` and the middle's two profile-plane coordinates, as mesh2cad names
/// a pad, and `pocket_<n>_w`, `_l`, `_depth`, and the middle's alike (in world coordinates for a
/// part whose corner is at `at`).
fn block_params(b: &mut DesignBuilder, pads: &[PadSpec], pockets: &[PocketSpec], pl: &Placement) {
    for (i, s) in pads.iter().enumerate() {
        let p = format!("pad_{}", i + 1);
        b.param(Param::user(format!("{p}_w"), s.w)).param(Param::user(format!("{p}_l"), s.l)).param(Param::user(format!("{p}_h"), s.h));
        pos_params(b, &p, pl, [s.x, s.y]);
    }
    for (i, s) in pockets.iter().enumerate() {
        let p = format!("pocket_{}", i + 1);
        b.param(Param::user(format!("{p}_w"), s.w))
            .param(Param::user(format!("{p}_l"), s.l))
            .param(Param::user(format!("{p}_depth"), s.depth));
        pos_params(b, &p, pl, [s.x, s.y]);
    }
}

/// A box joined to the part per pad, standing on the face at `top`, and a box cut out of it per
/// pocket, from `top` or from `bottom`; a pocket of any other outline of straight sides gets
/// its own sketch and cut instead. The box's corner and extents are in world axes: along
/// the extrusion axis the pad's height or the pocket's depth, along the profile axes its width
/// and length.
#[allow(clippy::too_many_arguments)] // the two block kinds, their frame and faces
fn block_features(
    b: &mut DesignBuilder,
    pads: &[PadSpec],
    pockets: &[PocketSpec],
    outline_pockets: &[OutlinePocketSpec],
    at: Vec3,
    axis: Axis,
    top: &str,
    bottom: &str,
    pending_rims: &mut Vec<PendingRim>,
    pl: &Placement,
) {
    let box_at = |p: &str, along: &str, extent: &str| -> ([String; 3], [String; 3]) {
        let mut corner = [const { String::new() }; 3];
        let mut size = [const { String::new() }; 3];
        for i in 0..3 {
            match axis.profile_axes().iter().position(|&a| a == i) {
                Some(0) => {
                    corner[i] = format!("{p}_{} - {p}_w / 2", axis.profile_letter(0));
                    size[i] = format!("{p}_w");
                }
                Some(1) => {
                    corner[i] = format!("{p}_{} - {p}_l / 2", axis.profile_letter(1));
                    size[i] = format!("{p}_l");
                }
                _ => {
                    corner[i] = String::from(along);
                    size[i] = String::from(extent);
                }
            }
        }
        (corner, size)
    };
    for i in 1..=pads.len() {
        let p = format!("pad_{i}");
        let (corner, size) = box_at(&p, top, &format!("{p}_h"));
        b.feature(
            format!("Pad{i}"),
            vec![],
            FeatureKind::Box {
                corner,
                length: size[0].clone(),
                width: size[1].clone(),
                height: size[2].clone(),
                operation: Operation::Join,
            },
        );
    }
    for (i, s) in pockets.iter().enumerate() {
        let p = format!("pocket_{}", i + 1);
        let along = if s.bottom { bottom.to_owned() } else { format!("{top} - {p}_depth") };
        let (corner, size) = box_at(&p, &along, &format!("{p}_depth"));
        b.feature(
            format!("Pocket{}", i + 1),
            vec![],
            FeatureKind::Box {
                corner,
                length: size[0].clone(),
                width: size[1].clone(),
                height: size[2].clone(),
                operation: Operation::Cut,
            },
        );
    }
    // A pocket of any other outline of straight sides gets its own sketch, every side
    // dimensioned by `pocket_<n>_<i>_len` (numbered after the rectangular pockets), the longest
    // slanted side angled by `pocket_<n>_<i>_angle`, and a cut from its face down by
    // `pocket_<n>_depth`.
    for (i, s) in outline_pockets.iter().enumerate() {
        let n = pockets.len() + i + 1;
        let p = format!("pocket_{n}");
        b.param(Param::user(format!("{p}_depth"), s.depth));
        let poly: Vec<[f64; 2]> = s.corners.iter().map(|c| axis.sketch_point(at, *c).map(snap_mm)).collect();
        let lens = side_len_params(b, &p, &poly, &vec![None; poly.len()], &vec![None; poly.len()], &polygon_dim(&poly));
        let angle = side_angle_param(b, &p, &poly);
        let mut geom = polygon_sketch_dimensioned(&poly, &lens, angle.as_ref());
        // Pin the mouth's first corner on the base (roadmap 8.1), like a cut-out's.
        if let Some(exprs) = cutout_anchor_exprs(pl, axis, s.corners[0]) {
            pin_point(&mut geom, 1, &exprs);
        }
        let sketch = b.feature(
            format!("Pocket{n}Sketch"),
            vec![],
            FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch: geom },
        );
        let start = if s.bottom { bottom.to_owned() } else { format!("{top} - {p}_depth") };
        let pocket = b.feature(
            format!("Pocket{n}"),
            vec![],
            FeatureKind::Extrude {
                sketch,
                profiles: Profiles::All,
                extent: Extent::positive(format!("{p}_depth")).starting_at(start),
                operation: Operation::Cut,
            },
        );
        // The rounded rims of holes opening on this pocket's level: their edge lies on the
        // pocket's start face, `F<Pocket n>:start`, which exists only now.
        for rim in pending_rims.iter().filter(|r| r.pocket == i) {
            b.feature(
                rim.name.clone(),
                vec![],
                FeatureKind::Fillet {
                    edge_names: vec![format!("F{pocket}:start|F{}:bore:side:0", rim.hole)],
                    edges: vec![axis.world(at, rim.x + rim.d / 2.0, rim.y, rim.w)],
                    radius: rim.radius.clone(),
                    tangent_chain: None,
                },
            );
        }
        pending_rims.retain(|r| r.pocket != i);
    }
}

/// The holes, grouped into patterns (see [`crate::patterns`]), each with the parameter prefix
/// mesh2cad gives it: `hole_<n>`, `hole_row_<n>`, `hole_grid_<n>` or `hole_circle_<n>`, numbered
/// per kind. A row that is not axis-aligned comes out as its single holes instead: a pattern's
/// direction is not an expression in SolidCraft (roadmap 6.5).
///
/// A hole coming out of a boss's top (see [`BossSpec::bores`]) stays a single hole, numbered
/// after the others: it is drilled from that boss's top, which a pattern's copies do not share.
fn hole_groups(holes: &[HoleSpec], bosses: &[BossSpec]) -> Vec<(String, HoleGroup)> {
    let mut counts: HashMap<&'static str, usize> = HashMap::new();
    let mut named = Vec::new();
    let (bored, holes): (Vec<HoleSpec>, Vec<HoleSpec>) = holes.iter().cloned().partition(|h| boss_bored_by(h, bosses).is_some());
    let holes = holes.as_slice();
    let singles = bored.into_iter().map(|h| (HoleGroup::Single(h), Vec::new()));
    for (group, members) in group_holes_with_members(holes).into_iter().chain(singles) {
        if let HoleGroup::Row { angle, .. } = &group
            && !row_is_axis_aligned(*angle)
        {
            for &i in &members {
                let n = counts.entry("hole").or_insert(0);
                *n += 1;
                named.push((format!("hole_{n}"), HoleGroup::Single(holes[i].clone())));
            }
            continue;
        }
        let prefix = match &group {
            HoleGroup::Single(_) => "hole",
            HoleGroup::Row { .. } => "hole_row",
            HoleGroup::Grid { .. } => "hole_grid",
            HoleGroup::Circle { .. } => "hole_circle",
        };
        let n = counts.entry(prefix).or_insert(0);
        *n += 1;
        named.push((format!("{prefix}_{n}"), group));
    }
    named
}

/// The holes' parameters, positions in world coordinates for a part whose corner is at `at`,
/// named after the profile plane's world axis letters.
#[allow(clippy::many_single_char_names)] // x, y, d, r as in the parameter names
fn hole_params(b: &mut DesignBuilder, holes: &[HoleSpec], bosses: &[BossSpec], pl: &Placement) {
    for (p, group) in hole_groups(holes, bosses) {
        match group {
            HoleGroup::Single(h) => {
                match boss_bored_by(&h, bosses) {
                    // A hole on a boss's axis follows the boss when it moves (design intent,
                    // roadmap 8.1).
                    Some(k) if (h.x - bosses[k].x).abs() < 1e-9 && (h.y - bosses[k].y).abs() < 1e-9 => {
                        for i in 0..2 {
                            let l = pl.axis.profile_letter(i);
                            b.param(Param::user_expr(format!("{p}_{l}"), format!("boss_{}_{l}", k + 1)));
                        }
                    }
                    _ => pos_params(b, &p, pl, [h.x, h.y]),
                }
                b.param(Param::user(format!("{p}_d"), h.d));
                if let Some(blind) = h.blind {
                    b.param(Param::user(format!("{p}_depth"), blind.depth));
                }
                match h.head {
                    None => {}
                    Some(HoleHead::Counterbore { d, depth, .. }) => {
                        b.param(Param::user(format!("{p}_cbore_d"), d)).param(Param::user(format!("{p}_cbore_depth"), depth));
                    }
                    Some(HoleHead::Countersink { d, angle, .. }) => {
                        b.param(Param::user(format!("{p}_csk_d"), d)).param(Param::angle(format!("{p}_csk_angle"), angle));
                    }
                    // mesh2cad's names: the top rim's `_rim_r`, the bottom's `_bot_rim_r`.
                    Some(HoleHead::Round { r, bottom }) => {
                        b.param(Param::user(format!("{p}_{}rim_r", if bottom { "bot_" } else { "" }), r));
                    }
                }
            }
            HoleGroup::Row { n, pitch, d, x, y, angle } => {
                b.param(Param::count(format!("{p}_n"), n))
                    .param(Param::user(format!("{p}_pitch"), pitch))
                    .param(Param::user(format!("{p}_d"), d));
                // A row along +X or +Y spans its pitches along that axis.
                let along = if angle.abs() <= 45.0 {
                    Some(0)
                } else if angle > 0.0 {
                    Some(1)
                } else {
                    None
                };
                #[allow(clippy::cast_precision_loss)] // a hole count
                let len = pitch * (n - 1) as f64;
                for (i, value) in [x, y].into_iter().enumerate() {
                    let span = (along == Some(i)).then(|| (format!("{p}_pitch * ({p}_n - 1)"), len));
                    b.param(pattern_pos_param(format!("{p}_{}", pl.axis.profile_letter(i)), pl, i, value, span));
                }
            }
            HoleGroup::Grid { nx, ny, pitch_x, pitch_y, d, x, y } => {
                b.param(Param::count(format!("{p}_nx"), nx))
                    .param(Param::count(format!("{p}_ny"), ny))
                    .param(Param::user(format!("{p}_pitch_x"), pitch_x))
                    .param(Param::user(format!("{p}_pitch_y"), pitch_y))
                    .param(Param::user(format!("{p}_d"), d));
                #[allow(clippy::cast_precision_loss)] // hole counts
                let spans = [
                    (format!("{p}_pitch_x * ({p}_nx - 1)"), pitch_x * (nx - 1) as f64),
                    (format!("{p}_pitch_y * ({p}_ny - 1)"), pitch_y * (ny - 1) as f64),
                ];
                for (i, (value, span)) in [x, y].into_iter().zip(spans).enumerate() {
                    b.param(pattern_pos_param(format!("{p}_{}", pl.axis.profile_letter(i)), pl, i, value, Some(span)));
                }
            }
            HoleGroup::Circle { n, d, r, cx, cy, angle } => {
                b.param(Param::count(format!("{p}_n"), n)).param(Param::user(format!("{p}_d"), d)).param(Param::user(format!("{p}_r"), r));
                for (i, c) in [cx, cy].iter().enumerate() {
                    b.param(pos_param(format!("{p}_c{}", pl.axis.profile_letter(i)), pl, i, *c));
                }
                b.param(Param::angle(format!("{p}_angle"), angle));
            }
        }
    }
}

/// The part the holes are drilled into: where its corner is in the file, the extrusion axis, the
/// two faces' expressions, the thickness and the drilling direction from the +axis face.
struct HoleCtx<'a> {
    at: Vec3,
    axis: Axis,
    top: &'a str,
    bottom: &'a str,
    z: f64,
    down: Vec3,
    /// The extrusion whose faces (`top`, `start`) the holes open on.
    extrude: u32,
    /// The pockets of any outline, for holes opening on a step's level; `rect_pockets` is the
    /// number of rectangular pockets before them, so a level's parameter is
    /// `pocket_<rect_pockets + i + 1>_depth` (as `block_features` numbers them).
    outline_pockets: &'a [OutlinePocketSpec],
    rect_pockets: usize,
    /// The recognition tolerance (see `plate::tolerance`), so a hole is matched to a step's
    /// region exactly as the recogniser matched it.
    tol: f64,
    /// The bosses on the `top` face, `boss_<n>` in order: a hole coming out of one's top is
    /// drilled from there.
    bosses: &'a [BossSpec],
}

/// A rounded rim on a step's level, to be written once the pocket that makes the level exists:
/// the rim's fillet edge is named after that pocket's start face (`F<Pocket n>:start`).
struct PendingRim {
    /// The rim feature's name, `Hole<n>Rim`.
    name: String,
    /// The hole feature's id.
    hole: u32,
    /// The hole's centre and diameter, and the level's depth along the axis (relative to `at`).
    x: f64,
    y: f64,
    d: f64,
    w: f64,
    /// The rim radius's expression, `hole_<n>_rim_r`.
    radius: String,
    /// The index in the outline pockets the level belongs to.
    pocket: usize,
}

/// A through hole per hole, or per pattern a hole and a pattern feature that repeats it, drilled
/// from the face at depth `z` along the axis (the `top` expression); a hole with a counterbore or
/// countersink on the other face (at depth 0, the `bottom` expression) is drilled from there
/// along the axis. A headed hole opening on a step's level is drilled from that level instead.
#[allow(clippy::too_many_arguments)] // the part's frame, its faces, the extrusion and the pockets
fn hole_features(
    b: &mut DesignBuilder,
    holes: &[HoleSpec],
    at: Vec3,
    axis: Axis,
    top: &str,
    bottom: &str,
    z: f64,
    extrude: u32,
    outline_pockets: &[OutlinePocketSpec],
    rect_pockets: usize,
    tol: f64,
    bosses: &[BossSpec],
    pending_rims: &mut Vec<PendingRim>,
) {
    // Drilled from the +axis face: against the axis. (Built component-wise, so no -0.0.)
    let down = {
        let mut d = [0.0; 3];
        d[axis.index()] = -1.0;
        d
    };
    let ctx = HoleCtx { at, axis, top, bottom, z, down, extrude, outline_pockets, rect_pockets, tol, bosses };
    let mut counts = [0, 0, 0, 0]; // singles, rows, grids, circles
    for (p, group) in hole_groups(holes, bosses) {
        match group {
            HoleGroup::Single(h) => {
                counts[0] += 1;
                single_hole(b, &ctx, &p, &h, counts[0], pending_rims);
            }
            group => pattern_hole(b, &ctx, &p, &group, &mut counts),
        }
    }
}

/// One hole in no pattern: drilled from the face its counterbore, countersink or blind floor is
/// on, or from the +axis face into the part. A headed hole whose mouth lies in a step's region
/// opens on the step's level, so it is drilled from there: the level's face expression, one
/// `pocket_<n>_depth` below the top.
#[allow(clippy::many_single_char_names)] // x, y, d, r as in the parameter names
fn single_hole(b: &mut DesignBuilder, ctx: &HoleCtx, p: &str, h: &HoleSpec, n: usize, pending: &mut Vec<PendingRim>) {
    let (kind, from_bottom) = match h.head {
        None => (HoleKind::Simple, h.blind.is_some_and(|b| b.bottom)),
        Some(HoleHead::Counterbore { bottom, .. }) => {
            (HoleKind::Counterbore { cb_diameter: format!("{p}_cbore_d"), cb_depth: format!("{p}_cbore_depth") }, bottom)
        }
        Some(HoleHead::Countersink { bottom, .. }) => {
            (HoleKind::Countersink { cs_diameter: format!("{p}_csk_d"), cs_angle: format!("{p}_csk_angle") }, bottom)
        }
        // A rounded rim: a plain hole drilled from the face the rim is on, and a fillet of its
        // edge on that face below — so a bottom-rimmed hole beneath a step drills from the
        // bottom, as deep as the level lies above it, not from the top.
        Some(HoleHead::Round { bottom, .. }) => (HoleKind::Simple, bottom),
    };
    // A head opening on a step's level (the pocket's floor faces up like a top face): drill from
    // the level, not from the plate's top face above the pocket.
    let level =
        ctx.outline_pockets.iter().enumerate().find(|(_, pk)| !pk.bottom && pk.contains([h.x, h.y], ctx.tol)).map(|(i, pk)| (i, pk.depth));
    let on_level = h.head.is_some_and(|head| !head.bottom()) && level.is_some();
    let level_face = level.map(|(i, _)| format!("{} - pocket_{}_depth", ctx.top, ctx.rect_pockets + i + 1));
    let bored = boss_bored_by(h, ctx.bosses);
    let (face_w, face, direction) = if let Some(k) = bored {
        // Out of a boss's top (mesh2cad's `through_boss`): drilled from there through the boss
        // and the plate, so the bore follows the boss's height.
        // A bottom boss's hole is drilled from the top face, through the plate and the boss.
        if ctx.bosses[k].bottom {
            (ctx.z, ctx.top.to_owned(), ctx.down)
        } else {
            (ctx.z + ctx.bosses[k].h, format!("{} + boss_{}_h", ctx.top, k + 1), ctx.down)
        }
    } else if on_level {
        let (_, depth) = level.expect("a level for a headed hole on it");
        (ctx.z - depth, level_face.clone().expect("a face for the level"), ctx.down)
    } else if from_bottom {
        (0.0, ctx.bottom.to_owned(), ctx.axis.dir())
    } else {
        (ctx.z, ctx.top.to_owned(), ctx.down)
    };
    let hole = b.feature(
        format!("Hole{n}"),
        vec![],
        FeatureKind::Hole {
            position: ctx.axis.world(ctx.at, h.x, h.y, face_w),
            at: world_exprs(p, ctx.axis, &face),
            direction,
            diameter: format!("{p}_d"),
            depth: h.blind.map(|_| format!("{p}_depth")),
            hole: kind,
        },
    );
    if let Some(HoleHead::Round { bottom, .. }) = h.head {
        if on_level {
            // The rim's edge lies on the pocket's start face, which `block_features` creates
            // after the holes: leave the fillet to it.
            let (i, depth) = level.expect("a level for a headed hole on it");
            pending.push(PendingRim {
                name: format!("Hole{n}Rim"),
                hole,
                x: h.x,
                y: h.y,
                d: h.d,
                w: ctx.z - depth,
                radius: format!("{p}_rim_r"),
                pocket: i,
            });
            return;
        }
        // The edge between the face and the hole's bore, as SolidCraft names it.
        let (face, w, radius) = if bottom { ("start", 0.0, format!("{p}_bot_rim_r")) } else { ("top", ctx.z, format!("{p}_rim_r")) };
        b.feature(
            format!("Hole{n}Rim"),
            vec![],
            FeatureKind::Fillet {
                edge_names: vec![format!("F{}:{face}|F{hole}:bore:side:0", ctx.extrude)],
                edges: vec![ctx.axis.world(ctx.at, h.x + h.d / 2.0, h.y, w)],
                radius,
                tangent_chain: None,
            },
        );
    }
}

/// A pattern's seed hole: drilled from the +axis face at depth `z`.
fn seed_hole(b: &mut DesignBuilder, ctx: &HoleCtx, name: String, profile: [f64; 2], p: &str) -> u32 {
    b.feature(
        name,
        vec![],
        FeatureKind::Hole {
            position: ctx.axis.world(ctx.at, profile[0], profile[1], ctx.z),
            at: world_exprs(p, ctx.axis, ctx.top),
            direction: ctx.down,
            diameter: format!("{p}_d"),
            depth: None,
            hole: HoleKind::Simple,
        },
    )
}

/// One hole and a pattern feature per pattern: a row, a grid or a bolt circle, all in the profile
/// plane, so the pattern's directions and axis are the frame's vectors rotated back to world.
#[allow(clippy::many_single_char_names)] // x, y, d, r as in the parameter names
fn pattern_hole(b: &mut DesignBuilder, ctx: &HoleCtx, p: &str, group: &HoleGroup, counts: &mut [usize; 4]) {
    let axis = ctx.axis;
    match group {
        HoleGroup::Single(_) => unreachable!("a single hole has no pattern"),
        HoleGroup::Row { x: hx, y: hy, angle, .. } => {
            counts[1] += 1;
            let n = counts[1];
            let seed = seed_hole(b, ctx, format!("HoleRow{n}"), [*hx, *hy], p);
            let (sin, cos) = angle.to_radians().sin_cos();
            let pattern = PatternKind::Rectangular {
                dir1: axis.unrotate([cos, sin, 0.0]),
                count1: format!("{p}_n"),
                spacing1: format!("{p}_pitch"),
                dir2: None,
                count2: None,
                spacing2: None,
            };
            b.feature(format!("HoleRow{n}Pattern"), vec![], FeatureKind::Pattern { features: vec![seed], pattern });
        }
        HoleGroup::Grid { x: hx, y: hy, .. } => {
            counts[2] += 1;
            let n = counts[2];
            let seed = seed_hole(b, ctx, format!("HoleGrid{n}"), [*hx, *hy], p);
            let pattern = PatternKind::Rectangular {
                dir1: axis.unrotate([1.0, 0.0, 0.0]),
                count1: format!("{p}_nx"),
                spacing1: format!("{p}_pitch_x"),
                dir2: Some(axis.unrotate([0.0, 1.0, 0.0])),
                count2: Some(format!("{p}_ny")),
                spacing2: Some(format!("{p}_pitch_y")),
            };
            b.feature(format!("HoleGrid{n}Pattern"), vec![], FeatureKind::Pattern { features: vec![seed], pattern });
        }
        HoleGroup::Circle { r, cx, cy, angle, .. } => {
            counts[3] += 1;
            let n = counts[3];
            let (sin, cos) = angle.to_radians().sin_cos();
            let profile = [cx + r * cos, cy + r * sin]; // Copy fields of &HoleGroup
            let mut at_exprs = [const { String::new() }; 3];
            for (i, slot) in at_exprs.iter_mut().enumerate() {
                *slot = match axis.profile_axes().iter().position(|&a| a == i) {
                    Some(k) => {
                        // The centre's parameter is a world coordinate; the radius's offset is
                        // in profile coordinates, so it carries the profile sign (the second
                        // profile coordinate maps to -Z on a Y extrusion).
                        let trig = if k == 0 { ("cos", "+") } else { ("sin", if axis.profile_sign(k) < 0.0 { "-" } else { "+" }) };
                        format!("{p}_c{} {} {p}_r * {}({p}_angle)", axis.profile_letter(k), trig.1, trig.0)
                    }
                    _ => String::from(ctx.top),
                };
            }
            let seed = b.feature(
                format!("HoleCircle{n}"),
                vec![],
                FeatureKind::Hole {
                    position: axis.world(ctx.at, profile[0], profile[1], ctx.z),
                    at: at_exprs,
                    direction: ctx.down,
                    diameter: format!("{p}_d"),
                    depth: None,
                    hole: HoleKind::Simple,
                },
            );
            let mut origin = [const { String::new() }; 3];
            for (i, slot) in origin.iter_mut().enumerate() {
                *slot = match axis.profile_axes().iter().position(|&a| a == i) {
                    Some(k) => format!("{p}_c{}", axis.profile_letter(k)),
                    _ => "0".into(),
                };
            }
            let pattern = PatternKind::Circular { origin, axis: axis.dir(), count: format!("{p}_n"), angle: "360 deg".into() };
            b.feature(format!("HoleCircle{n}Pattern"), vec![], FeatureKind::Pattern { features: vec![seed], pattern });
        }
    }
}

/// The bounded search's accepted assembly as one parametric history (RM-047's staged host
/// rebuild): per proposal a sketch of its outline and holes on the axis's origin plane — every
/// loop dimensioned side by side like a plate's outline, so each side re-dimensions in
/// SolidCraft — and an extrusion over the proposal's interval, `extrude_<n>_len` from
/// `extrude_<n>_0` along the plane's normal; the first proposal makes a new body, each further
/// one joins it — the greedy accepts only disjoint solids, so no join ever fuses coincident
/// faces. The section reader's chord intersections are nanometre-exact on the side between two
/// corners, so they collapse and the sketch holds the profile's own corners. `None` when
/// nothing was accepted, or a loop carries no shape of its own (fewer than three corners).
pub(crate) fn search_design(search: &crate::search::SearchResult, name: &str) -> Option<Design> {
    if search.accepted.is_empty() {
        return None;
    }
    let mut b = DesignBuilder::new(name);
    for (n, proposal) in search.accepted.iter().enumerate() {
        let k = n + 1;
        let outline = crate::revolve::collapse_collinear(&proposal.outline);
        let holes: Vec<Vec<[f64; 2]>> =
            proposal.holes.iter().map(|hole| crate::revolve::collapse_collinear(hole)).filter(|hole| hole.len() >= 3).collect();
        if outline.len() < 3 {
            return None;
        }
        b.param(Param::user(format!("extrude_{k}_len"), snap_mm(proposal.to - proposal.from)));
        b.param(Param::user(format!("extrude_{k}_0"), snap_mm(proposal.from)));
        let mut lens = Vec::with_capacity(holes.len() + 1);
        let mut angles = Vec::with_capacity(holes.len() + 1);
        let (side_lens, angle) = dimensioned_polygon_params(&mut b, &format!("outline_{k}"), &outline);
        lens.push(side_lens);
        angles.push(angle);
        for (m, hole) in holes.iter().enumerate() {
            let (side_lens, angle) = dimensioned_polygon_params(&mut b, &format!("hole_{k}_{}", m + 1), hole);
            lens.push(side_lens);
            angles.push(angle);
        }
        // The sketch's curves number their ids across the polygons in order, the outline first,
        // so its loop is `l1..l<outline len>` — the profile the extrusion takes, the loops
        // inside it its holes.
        let outline_loop: Vec<String> = (1..=outline.len()).map(|i| format!("l{i}")).collect();
        let has_holes = !holes.is_empty();
        let polygons = [vec![outline.clone()], holes].concat();
        let sketch = polygons_sketch_dimensioned(&polygons, &lens, &angles);
        let sketch =
            b.feature(format!("Sketch{k}"), vec![], FeatureKind::Sketch { plane: Plane::Origin { name: proposal.axis.plane() }, sketch });
        b.feature(
            format!("Extrude{k}"),
            if n == 0 { vec!["Body1".into()] } else { vec![] },
            FeatureKind::Extrude {
                sketch,
                profiles: if has_holes { Profiles::Curves { loops: vec![outline_loop] } } else { Profiles::All },
                extent: Extent::positive(format!("extrude_{k}_len")).starting_at(format!("extrude_{k}_0")),
                operation: if n == 0 { Operation::NewBody } else { Operation::Join },
            },
        );
    }
    Some(b.build())
}

#[cfg(test)]
mod diameter_tests {
    use super::arc_polygon_dim;
    use crate::recognize::ArcSide;

    fn arc(centre: [f64; 2], r: f64) -> ArcSide {
        ArcSide { centre, r, cw: false }
    }

    #[test]
    fn the_halves_of_an_arc_have_one_diameter() {
        // A knuckle at a plate's end: more than a half circle, in two halves.
        let corners = [[0.0, 3.0], [90.0, 3.0], [96.0, 3.0], [93.0, 6.0], [0.0, 6.0]];
        let circle = Some(arc([93.0, 3.0], 3.0));
        let (dim, equals) = arc_polygon_dim(&corners, &[None, circle, circle, None, None], &[]);
        assert_eq!((&dim[1..3], equals.len()), (&[true, false][..], 0));
        // Concentric arcs that do not meet keep a diameter each.
        let corners = [[5.0, 0.0], [0.0, 5.0], [0.0, 3.0], [3.0, 0.0]];
        let (dim, equals) = arc_polygon_dim(&corners, &[Some(arc([0.0; 2], 5.0)), None, Some(arc([0.0; 2], 3.0)), None], &[]);
        assert!(dim[0] && dim[2] && equals.is_empty(), "{dim:?} {equals:?}");
    }

    #[test]
    fn a_stadium_with_split_ends_has_one_diameter() {
        let corners = [[0.0, 0.0], [20.0, 0.0], [23.0, 3.0], [20.0, 6.0], [0.0, 6.0], [-3.0, 3.0]];
        let (right, left) = (Some(arc([20.0, 3.0], 3.0)), Some(arc([0.0, 3.0], 3.0)));
        let (dim, equals) = arc_polygon_dim(&corners, &[None, right, right, None, left, left], &[]);
        assert_eq!([1, 2, 4, 5].iter().filter(|&&i| dim[i]).count(), 1, "{dim:?}");
        assert_eq!(equals.len(), 1, "one tie between the two ends: {equals:?}");
    }
}
