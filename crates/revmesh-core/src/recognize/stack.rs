//! A stack of outlines, each extruded over its own span along one axis, and its design.

mod level;
mod tapered;

use super::axis::Axis;
use super::combined::arc_loop_sketch;
use super::spec::{ArcSide, HoleSpec};
use super::to_design::{Base, Placement, base_translate, bbox_base, dimensioned_polygon_params, pos_params, world_exprs};
use level::Level;

use crate::Locale;
use crate::design::{
    Design, DesignBuilder, Extent, FeatureKind, HoleKind, Operation, Param, Plane, PlaneFrame, Profiles, Sketch, fmt_number, loops_sketch,
    polygons_sketch_dimensioned,
};
use crate::mesh::{Vec3, snap_mm};

/// A chamfer of the top band's top edges (roadmap 3.12): `w` in from each top edge on the top face
/// and `h` down from the top along the walls — a bevel when small, a roof when the chamfers of
/// opposite edges meet. All top edges carry it, with the same `w` and `h`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chamfer {
    /// In from the top edge on the top face.
    pub w: f64,
    /// Down from the top along the walls.
    pub h: f64,
}

impl Chamfer {
    /// The volume the chamfer takes off a band whose top outline is the convex `outline`, in
    /// mm³: the top slice of height `h` less the inward-offset polygon integrated over it
    /// (Steiner: the offset by `d` has area `A − P d + K d²`, `K = Σ cot(θ/2)` over the interior
    /// angles θ — and `turn` below is the exterior angle, so cot(θ/2) = tan(turn/2)).
    #[allow(clippy::many_single_char_names)] // the corners a, c, b and the side vectors d1, d2
    fn removed(&self, outline: &[[f64; 2]]) -> f64 {
        let n = outline.len();
        let side = |i: usize| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        };
        let perimeter: f64 = (0..n).map(side).sum();
        let corners: f64 = (0..n)
            .map(|i| {
                let (a, c, b) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
                let d1 = [(c[0] - a[0]) / side((i + n - 1) % n), (c[1] - a[1]) / side((i + n - 1) % n)];
                let d2 = [(b[0] - c[0]) / side(i), (b[1] - c[1]) / side(i)];
                let turn = (d1[0] * d2[1] - d1[1] * d2[0]).atan2(d1[0] * d2[0] + d1[1] * d2[1]);
                (turn / 2.0).tan() // tan(turn/2) = cot(θ/2), θ the interior angle
            })
            .sum();
        self.h * (perimeter * self.w / 2.0 - corners * self.w * self.w / 3.0)
    }
}

/// A round opening through a band (roadmap 8.4): its fitted centre and radius, and its meshed
/// ring counter-clockwise, kept for the wall checks.
#[derive(Debug, Clone, PartialEq)]
pub struct HoleGeom {
    /// The fitted centre, in the axis's profile coordinates.
    pub centre: [f64; 2],
    /// The fitted radius.
    pub r: f64,
    /// The ring as meshed, counter-clockwise.
    pub ring: Vec<[f64; 2]>,
}

/// One band of a stack: `outline` (with `cutouts` and round `holes` through it) extruded from
/// `from` to `to` along the stack's axis, its top edges chamfered when it is the top band and has
/// a `chamfer`.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// Its corners, counter-clockwise, in the axis's profile coordinates (see [`Axis::rotate`])
    /// with the part's bounding box's lowest corner (in that frame) at the origin: the sketch
    /// coordinates on the axis's plane.
    pub outline: Vec<[f64; 2]>,
    /// Openings right through the band that are no round holes, each its corners
    /// counter-clockwise.
    pub cutouts: Vec<Vec<[f64; 2]>>,
    /// The round openings through the band (a hole through the whole stack when every band has
    /// it), each its fitted circle and its meshed ring.
    pub holes: Vec<HoleGeom>,
    /// Where it starts along the axis.
    pub from: f64,
    /// Where it ends along the axis.
    pub to: f64,
    /// The chamfer of its top edges, on the top band only (roadmap 3.12: a bevel or a roof).
    pub chamfer: Option<Chamfer>,
    /// Further outlines beside the first over the same span (the teeth of a comb), each its corners
    /// counter-clockwise; an opening may lie in any of them.
    pub islands: Vec<Vec<[f64; 2]>>,
    /// The arc sides of the outline, then of each island, then of each opening: `arcs[j][i]` is
    /// that loop's side from corner `i` to `i + 1` when it is a circular arc. Empty when every
    /// side is straight.
    pub arcs: Vec<Vec<Option<ArcSide>>>,
    /// Where its section runs evenly into another one on the way up (a bevel all round, a drafted
    /// wall), that one at `to`: as many loops, each with its corners in the same order.
    pub top: Option<Box<Band>>,
}

impl Band {
    /// Its loops but the round holes, all counter-clockwise, in the order of `arcs`.
    pub(crate) fn loops(&self) -> impl Iterator<Item = &Vec<[f64; 2]>> {
        std::iter::once(&self.outline).chain(&self.islands).chain(&self.cutouts)
    }

    /// Loop `j` (see [`Self::loops`]) as a polygon, its arc sides traced.
    fn traced(&self, j: usize, corners: &[[f64; 2]]) -> Vec<[f64; 2]> {
        super::combined::traced(corners, self.arcs.get(j).map_or(&[], Vec::as_slice))
    }

    /// The outline and its openings as rings with the material on their left: the outline
    /// counter-clockwise, the openings clockwise.
    #[must_use]
    pub fn rings(&self) -> Vec<Vec<[f64; 2]>> {
        let outlines = 1 + self.islands.len();
        let mut rings: Vec<Vec<[f64; 2]>> = Vec::with_capacity(outlines + self.cutouts.len() + self.holes.len());
        for (j, corners) in self.loops().enumerate() {
            let mut ring = self.traced(j, corners);
            if j >= outlines {
                ring.reverse();
            }
            rings.push(ring);
        }
        rings.extend(self.holes.iter().map(|h| h.ring.iter().rev().copied().collect()));
        rings
    }

    /// The section's area as meshed: the outline less the openings' polygons.
    fn area(&self) -> f64 {
        self.rings().iter().map(|r| ring_area(r)).sum()
    }

    /// The section's area as the design rebuilds it: each hole is the circle it fits, not its
    /// meshed polygon (`rings` already subtracted the polygon, so put it back and take the
    /// circle instead).
    fn area_rebuilt(&self) -> f64 {
        let mut a = self.area();
        for h in &self.holes {
            a += ring_area(&h.ring) - std::f64::consts::PI * h.r * h.r;
        }
        a
    }

    /// The volume the design rebuilds.
    fn volume(&self) -> f64 {
        // The area of a section whose sides move evenly changes with the square of the height.
        let area = self.top.as_ref().map_or_else(
            || self.area_rebuilt(),
            |top| (self.area_rebuilt() + 4.0 * tapered::halfway(self, top).area_rebuilt() + top.area_rebuilt()) / 6.0,
        );
        area * (self.to - self.from)
    }
}

/// Something cut into a stack across its axis or tapering along it (roadmap 11.3), in the stack's
/// frame: its axis Z, its bounding box's lowest corner at the origin.
#[derive(Debug, Clone, PartialEq)]
pub struct SideCut {
    /// What is cut.
    pub shape: SideShape,
    /// The volume it takes out of the bands, in mm³.
    pub volume: f64,
}

/// The shape of a [`SideCut`]. It may run on past the bands into the air.
#[derive(Debug, Clone, PartialEq)]
pub enum SideShape {
    /// A round bore square to the axis.
    Bore {
        /// The middle of its first end.
        from: Vec3,
        /// Its unit direction.
        dir: Vec3,
        /// Its radius.
        r: f64,
        /// Its length.
        len: f64,
    },
    /// A cone along the axis: a countersink or a drill tip.
    Cone {
        /// The middle of its wide end.
        from: Vec3,
        /// The unit direction to its narrow end.
        dir: Vec3,
        /// The radius of its wide end.
        r: f64,
        /// The radius of its narrow end, 0 for a tip.
        top_r: f64,
        /// Its length.
        len: f64,
    },
    /// A turned pin along the axis, joined to the bands and not cut from them: a cylinder, then a cone.
    /// Its volume counts below 0.
    Pin {
        /// The middle of its foot.
        from: Vec3,
        /// The unit direction to its tip.
        dir: Vec3,
        /// The radius of its cylinder and of its cone's wide end.
        r: f64,
        /// The cylinder's length, 0 for none.
        neck: f64,
        /// The radius of its cone's narrow end, 0 for a point.
        top_r: f64,
        /// The cone's length.
        len: f64,
    },
    /// An outline run square to the axis: a window, a slot or a bevel.
    Prism {
        /// The unit direction across the stack's axis it runs in, in the frame's (u, v): one of
        /// the two, or slanted.
        dir: [f64; 2],
        /// The unit direction across that the outline is measured in: the frame's other coordinate, or
        /// for a slanted one a quarter turn on from `dir`.
        side: [f64; 2],
        /// Its corners, counter-clockwise, as (place along `side`, height along the stack's axis).
        outline: Vec<[f64; 2]>,
        /// Per side from corner `i` to `i + 1` its arc, `None` for a straight one.
        arcs: Vec<Option<ArcSide>>,
        /// What is left standing in it, such as the middle of an engraved A: each its corners and arcs,
        /// as the outline's.
        posts: Vec<Loop>,
        /// Where it starts and ends.
        span: [f64; 2],
    },
}

/// The signed area of a ring of corners (counter-clockwise positive).
fn ring_area(r: &[[f64; 2]]) -> f64 {
    (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>() / 2.0
}

/// A union of bands stacked along one axis, the lowest from 0, each the next's foot. A single band
/// is one outline extruded over the part's whole height.
#[derive(Debug, Clone, PartialEq)]
pub struct StackSpec {
    /// The bounding box's size in the axis's frame: across it (u, v) and along it.
    pub size: [f64; 3],
    /// The bands, from the lowest up; two in a row never have the same section.
    pub bands: Vec<Band>,
    /// The round holes running right through the stack (present in every band's section),
    /// sorted by X then Y, in the axis's profile coordinates (roadmap 8.4).
    pub holes: Vec<HoleSpec>,
    /// What is cut into the bands across the axis or tapers along it (roadmap 11.3).
    pub sides: Vec<SideCut>,
}

impl StackSpec {
    /// The volume of the part, in mm³: what SolidCraft measures once it has rebuilt the design.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let bands: f64 = self.bands.iter().map(|b| b.volume() - b.chamfer.map_or(0.0, |c| c.removed(&b.outline))).sum();
        bands - self.sides.iter().map(|s| s.volume).sum::<f64>()
    }

    /// The volume as meshed — each opening its polygon, not its fitted circle — which the
    /// recognition's volume gate compares the mesh's own volume against, so a coarsely
    /// tessellated hole cannot fail the gate (roadmap 8.4).
    pub(crate) fn volume_meshed(&self) -> f64 {
        self.bands.iter().map(|b| b.area() * (b.to - b.from) - b.chamfer.map_or(0.0, |c| c.removed(&b.outline))).sum()
    }

    /// One line describing the part, stacked along `axis`, for the loss report.
    #[must_use]
    pub fn describe(&self, axis: Axis) -> String {
        self.describe_in(Locale::En, axis)
    }

    /// [`Self::describe`] in `locale`'s words.
    #[must_use]
    #[allow(clippy::many_single_char_names)] // the sizes x, y, z, the band count n and the chamfer c
    pub fn describe_in(&self, locale: Locale, axis: Axis) -> String {
        let world = axis.unrotate(self.size).map(f64::abs);
        let [x, y, z] = world.map(|v| locale.decimal(&fmt_number(v)));
        let n = self.bands.len();
        let key = if n == 1 { "summary.stack.one" } else { "summary.stack" };
        let part = locale.format(key, &[("x", &x), ("y", &y), ("z", &z), ("n", &n), ("axis", &axis.letter())]);
        let count = |n: usize, kind: &str| match n {
            0 => None,
            1 => Some(locale.text(&format!("summary.{kind}.one")).to_owned()),
            n => Some(locale.format(&format!("summary.{kind}.other"), &[("n", &n)])),
        };
        let mut parts: Vec<String> = Vec::new();
        if let Some(holes) = count(self.holes.len(), "hole") {
            parts.push(holes);
        }
        let pins = self.sides.iter().filter(|s| matches!(s.shape, SideShape::Pin { .. })).count();
        if let Some(pins) = count(pins, "pin") {
            parts.push(pins);
        }
        if let Some(sides) = count(self.sides.len() - pins, "side_cut") {
            parts.push(sides);
        }
        if let Some(c) = self.bands.last().and_then(|b| b.chamfer) {
            let w = locale.decimal(&fmt_number(c.w));
            let h = locale.decimal(&fmt_number(c.h));
            parts.push(locale.format("summary.chamfer", &[("w", &w), ("h", &h)]));
        }
        let Some((last, rest)) = parts.split_last() else { return part };
        let parts =
            if rest.is_empty() { last.clone() } else { locale.format("summary.list", &[("rest", &rest.join(", ")), ("last", last)]) };
        locale.format("summary.with", &[("plate", &part), ("parts", &parts)])
    }

    /// The stack as a parametric history with its frame's origin at the world point `at`, along
    /// `axis`, as mesh2cad writes a union of extrusions: per band `k` the parameters
    /// `extrude_<a><k>_len` and `extrude_<a><k>_0` (where it starts; a band above the first
    /// starts where the one below ends, so changing a length moves the bands above); the
    /// bounding box's base across the axis as `base_<l>` (the extent along the world axis with
    /// letter `l`) and `base_c<l>` (its middle, so the move follows the base; roadmap 8.1); a
    /// sketch of each band's section on the axis's plane — dimensioned like a plate's outline,
    /// the band's outline by `outline_<k>_<i>_len` and `outline_<k>_<i>_angle`, its openings by
    /// `cutout_<n>_<i>_len`/`_angle` — and an extrusion along the plane's normal from its start,
    /// the first a new body and the next joined to it; then a move to where the part is, and the
    /// top band's top edges chamfered (a bevel or a roof, roadmap 3.12) as `Chamfer1`, driven by
    /// `chamfer` (a 45° one) or `chamfer_w` and `chamfer_h`. A band whose section changes on the way up is
    /// written as `tapered` says. What is cut in from the side comes
    /// before the move, see `side_features`.
    #[must_use]
    pub fn to_design_on(&self, name: &str, at: Vec3, axis: Axis) -> Design {
        let mut b = DesignBuilder::new(name);
        let a = axis.letter().to_ascii_lowercase();
        for (k, band) in self.bands.iter().enumerate() {
            let n = k + 1;
            b.param(Param::user(format!("extrude_{a}{n}_len"), snap_mm(band.to - band.from)));
            if k == 0 {
                b.param(Param::user(format!("extrude_{a}1_0"), snap_mm(at[axis.index()])));
            } else {
                b.param(Param::user_expr(format!("extrude_{a}{n}_0"), format!("extrude_{a}{k}_0 + extrude_{a}{k}_len")));
            }
        }
        // The bounding box's base across the axis, so the move follows it (roadmap 8.1); along
        // the axis the bands' own extrude parameters anchor.
        let spans = (1..=self.bands.len()).map(|k| format!("extrude_{a}{k}_len")).collect::<Vec<_>>().join(" + ");
        let tol = crate::plate::tolerance(self.size.into_iter().fold(0.0, f64::max));
        let base = bbox_base(
            &mut b,
            axis,
            at,
            [0.0, 0.0],
            [self.size[0], self.size[1]],
            [&format!("extrude_{a}1_0 + ({spans}) / 2"), &format!("extrude_{a}1_0"), &format!("extrude_{a}1_0 + {spans}")],
            tol,
            None,
        );
        // The top band's chamfer (roadmap 3.12); a 45° one keeps mesh2cad's single parameter.
        let chamfer = self.bands.last().and_then(|band| band.chamfer);
        let (w_expr, h_expr) = match chamfer {
            Some(c) if (c.w - c.h).abs() < 1e-9 => {
                b.param(Param::user("chamfer", snap_mm(c.w)));
                ("chamfer".to_owned(), "chamfer".to_owned())
            }
            Some(c) => {
                b.param(Param::user("chamfer_w", snap_mm(c.w))).param(Param::user("chamfer_h", snap_mm(c.h)));
                ("chamfer_w".to_owned(), "chamfer_h".to_owned())
            }
            None => (String::new(), String::new()),
        };
        // The openings are numbered across the bands, in design order.
        let mut cutout_n = 0;
        let mut top_extrude = 0;
        for (k, band) in self.bands.iter().enumerate() {
            let n = k + 1;
            if let Some(top) = &band.top {
                tapered::features(&mut b, axis, n, band, top, &mut cutout_n);
                continue;
            }
            let (sketch, outlines) = band_sketch(&mut b, band, n, &mut cutout_n);
            let sketch =
                b.feature(format!("Sketch{n}"), vec![], FeatureKind::Sketch { plane: Plane::Origin { name: axis.plane() }, sketch });
            let extent = Extent::positive(format!("extrude_{a}{n}_len"));
            top_extrude = b.feature(
                format!("Extrude{n}"),
                if k == 0 { vec!["Body1".into()] } else { vec![] },
                FeatureKind::Extrude {
                    sketch,
                    // The outline's loop with its openings as holes (every profile would fill them).
                    profiles: if band.cutouts.is_empty() { Profiles::All } else { Profiles::Curves { loops: outlines } },
                    extent: if k == 0 { extent } else { extent.starting_at(format!("extrude_{a}{n}_0 - extrude_{a}1_0")) },
                    operation: if k == 0 { Operation::NewBody } else { Operation::Join },
                },
            );
        }
        side_features(&mut b, axis, &self.bands, &self.sides);
        let translate = base_translate(axis, at, &format!("extrude_{a}1_0"));
        b.feature("Move1", vec![], FeatureKind::Move { bodies: vec!["Body1".into()], translate, turn: None });
        if let Some(top) = self.bands.last().filter(|band| band.chamfer.is_some()) {
            chamfer_features(&mut b, axis, at, top, top_extrude, &w_expr, &h_expr);
        }
        // The holes through all bands, drilled from the +axis face right through the stack
        // (roadmap 8.4), their positions anchored on the base (roadmap 8.1): `hole_<n>_<l>`,
        // `hole_<n>_d`.
        if !self.holes.is_empty() {
            stack_hole_features(&mut b, axis, at, base, &format!("extrude_{a}1_0 + {spans}"), self.size[2], &self.holes);
        }
        b.build()
    }
}

/// The sketch of band `n`'s section and the curves of each of its outlines, which name the
/// profiles to extrude: the outline first, then its islands, then its openings (numbered on from
/// `cutout_n`). A band with arc sides or islands draws each loop with its arcs, dimensioned like a
/// combined part's outline; any other one is drawn as polygons.
fn band_sketch(b: &mut DesignBuilder, band: &Band, n: usize, cutout_n: &mut usize) -> (Sketch, Vec<Vec<String>>) {
    let outlines = 1 + band.islands.len();
    let mut prefix = |j: usize| {
        if j == 0 {
            format!("outline_{n}")
        } else if j < outlines {
            format!("outline_{n}_island_{j}")
        } else {
            *cutout_n += 1;
            format!("cutout_{cutout_n}")
        }
    };
    if outlines > 1 || band.arcs.iter().flatten().any(Option::is_some) {
        let mut loops = Vec::new();
        for (j, corners) in band.loops().enumerate() {
            let arcs = band.arcs.get(j).cloned().unwrap_or_else(|| vec![None; corners.len()]);
            loops.push(arc_loop_sketch(b, &prefix(j), corners, &arcs));
        }
        let (sketch, mut ids) = loops_sketch(loops);
        ids.truncate(outlines);
        return (sketch, ids);
    }
    let polygons: Vec<Vec<[f64; 2]>> = band.loops().cloned().collect();
    let (lens, angles): (Vec<_>, Vec<_>) =
        polygons.iter().enumerate().map(|(j, poly)| dimensioned_polygon_params(b, &prefix(j), poly)).unzip();
    let outline = (1..=band.outline.len()).map(|i| format!("l{i}")).collect();
    (polygons_sketch_dimensioned(&polygons, &lens, &angles), vec![outline])
}

/// The parameters `<p>_x`, `_y`, `_z` and `_len` of a feature `len` long from `from`, and its base; along the
/// stack's axis it is `level` and the rest of the way.
fn side_end(b: &mut DesignBuilder, axis: Axis, p: &str, from: Vec3, len: f64, level: Option<&Level>) -> [String; 3] {
    for (i, (l, v)) in ["x", "y", "z"].iter().zip(axis.unrotate(from)).enumerate() {
        let name = format!("{p}_{l}");
        b.param(match level {
            Some(level) if i == axis.index() => Param::user_expr(name, level.plus(v)),
            _ => Param::user(name, snap_mm(v)),
        });
    }
    b.param(Param::user(format!("{p}_len"), len));
    ["x", "y", "z"].map(|l| format!("{p}_{l}"))
}

/// How wide a cone ends, as its parameter `<p>_tip_d`, or in a point.
fn tip_radius(b: &mut DesignBuilder, p: &str, top_r: f64) -> String {
    if top_r <= 0.0 {
        return "0".to_owned();
    }
    b.param(Param::user(format!("{p}_tip_d"), snap_mm(2.0 * top_r)));
    format!("{p}_tip_d / 2")
}

/// The cone of the parameters `<p>_d` and `<p>_len`.
fn side_cone(p: &str, base: [String; 3], axis: Vec3, top_radius: String, operation: Operation) -> FeatureKind {
    FeatureKind::Cone { base, axis, radius: format!("{p}_d / 2"), top_radius, height: format!("{p}_len"), operation }
}

/// The cuts across a stack's axis or tapering along it (roadmap 11.3), in the part's own frame as
/// its sketches are: a bore as a cylinder `SideHole<n>` with `side_hole_<n>_d`, `_len` and the middle
/// of its end `_x`, `_y`, `_z`; a countersink as a cone `Sink<n>` with `sink_<n>_d`, `_tip_d`, `_len`
/// and the same; a pin as a cylinder `Pin<n>Neck` and a cone `Pin<n>`, joined, with `pin_<n>_neck` besides;
/// any other as the extrusion `SideCut<n>` of its outline over `side_cut_<n>_len` from
/// `side_cut_<n>_0`. Along the stack's axis each is placed from the [`Level`] it moves with.
fn side_features(b: &mut DesignBuilder, axis: Axis, bands: &[Band], sides: &[SideCut]) {
    let (mut bores, mut cones, mut pins, mut prisms) = (0, 0, 0, 0);
    for side in sides {
        match &side.shape {
            SideShape::Bore { from, dir, r, len } => {
                bores += 1;
                let p = format!("side_hole_{bores}");
                b.param(Param::user(format!("{p}_d"), snap_mm(2.0 * r)));
                // Square to the axis, or nearly: as far as it reaches along it.
                let reach = (from[2], from[2] + dir[2] * len);
                let level = Level::of_cut(axis, bands, reach.0.min(reach.1) - r, reach.0.max(reach.1) + r);
                let base = side_end(b, axis, &p, *from, *len, level.as_ref());
                b.feature(
                    format!("SideHole{bores}"),
                    vec![],
                    FeatureKind::Cylinder {
                        base,
                        axis: axis.unrotate(*dir),
                        radius: format!("{p}_d / 2"),
                        height: format!("{p}_len"),
                        operation: Operation::Cut,
                    },
                );
            }
            SideShape::Cone { from, dir, r, top_r, len } => {
                cones += 1;
                let p = format!("sink_{cones}");
                b.param(Param::user(format!("{p}_d"), snap_mm(2.0 * r)));
                let tip = tip_radius(b, &p, *top_r);
                let end = from[2] + dir[2] * len;
                let level = Level::of_cut(axis, bands, from[2].min(end), from[2].max(end));
                let base = side_end(b, axis, &p, *from, *len, level.as_ref());
                b.feature(format!("Sink{cones}"), vec![], side_cone(&p, base, axis.unrotate(*dir), tip, Operation::Cut));
            }
            SideShape::Pin { from, dir, r, neck, top_r, len } => {
                pins += 1;
                let p = format!("pin_{pins}");
                b.param(Param::user(format!("{p}_d"), snap_mm(2.0 * r)));
                let tip = tip_radius(b, &p, *top_r);
                let mut base = side_end(b, axis, &p, *from, *len, Level::of_foot(axis, bands, from[2]).as_ref());
                let along = axis.unrotate(*dir);
                if *neck > 0.0 {
                    b.param(Param::user(format!("{p}_neck"), snap_mm(*neck)));
                    b.feature(
                        format!("Pin{pins}Neck"),
                        vec![],
                        FeatureKind::Cylinder {
                            base: base.clone(),
                            axis: along,
                            radius: format!("{p}_d / 2"),
                            height: format!("{p}_neck"),
                            operation: Operation::Join,
                        },
                    );
                    // The cone stands on the neck.
                    for (at, d) in base.iter_mut().zip(along).filter(|(_, d)| d.abs() > 0.5) {
                        *at = format!("{at} {} {p}_neck", if d > 0.0 { '+' } else { '-' });
                    }
                }
                b.feature(format!("Pin{pins}"), vec![], side_cone(&p, base, along, tip, Operation::Join));
            }
            SideShape::Prism { .. } => {
                prisms += 1;
                side_prism(b, axis, bands, &side.shape, prisms);
            }
        }
    }
}

/// The `n`th cut with an outline of its own, see [`side_features`].
fn side_prism(b: &mut DesignBuilder, axis: Axis, bands: &[Band], shape: &SideShape, n: usize) {
    let SideShape::Prism { dir, side, outline, arcs, posts, span } = shape else { return };
    let p = format!("side_cut_{n}");
    // Drawn from the level it moves with, on a plane that lies there.
    let (lo, hi) =
        super::combined::traced(outline, arcs).iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let level = Level::of_cut(axis, bands, lo, hi);
    let down = level.as_ref().map_or(0.0, |level| level.at);
    let lowered = |p: [f64; 2]| [p[0], p[1] - down];
    let lowered_loop = |corners: &[[f64; 2]], arcs: &[Option<ArcSide>]| -> Loop {
        let arcs = arcs.iter().map(|a| a.map(|a| ArcSide { centre: lowered(a.centre), ..a })).collect();
        (corners.iter().copied().map(lowered).collect(), arcs)
    };
    let loops: Vec<Loop> =
        std::iter::once(lowered_loop(outline, arcs)).chain(posts.iter().map(|(corners, arcs)| lowered_loop(corners, arcs))).collect();
    let placed = |level: Level, x_dir: Vec3, y_dir: Vec3| {
        let mut origin = ["0", "0", "0"].map(str::to_owned);
        origin[axis.index()] = level.expr;
        Plane::Placed { origin, x_dir, y_dir }
    };
    let (plane, loops, span) = if let Some(along) = dir.iter().position(|d| *d >= 1.0) {
        let (world, loops, span) = on_origin_plane(axis, along, &loops, *span);
        let plane = match level {
            Some(level) => placed(level, world.unrotate([1.0, 0.0, 0.0]), world.unrotate([0.0, 1.0, 0.0])),
            None => Plane::Origin { name: world.plane() },
        };
        (plane, loops, span)
    } else {
        // `side`, the stack's axis and `dir` are a right-handed frame: the sketch has the
        // outline's own coordinates and the cut runs along the plane's normal.
        let (x_dir, y_dir) = (axis.unrotate([side[0], side[1], 0.0]), axis.unrotate([0.0, 0.0, 1.0]));
        let plane = match level {
            Some(level) => placed(level, x_dir, y_dir),
            None => Plane::Custom { plane: PlaneFrame { origin: [0.0; 3], x_dir, y_dir } },
        };
        (plane, loops, *span)
    };
    b.param(Param::user(format!("{p}_len"), snap_mm(span[1] - span[0]))).param(Param::user(format!("{p}_0"), snap_mm(span[0])));
    let mut profiles = Profiles::All;
    let sketch = match &loops[..] {
        [(outline, arcs)] if arcs.iter().all(Option::is_none) => {
            let (lens, angle) = dimensioned_polygon_params(b, &p, outline);
            polygons_sketch_dimensioned(std::slice::from_ref(outline), &[lens], &[angle])
        }
        _ => {
            let name = |k: usize| if k == 0 { p.clone() } else { format!("{p}_post_{k}") };
            let (sketch, mut ids) =
                loops_sketch(loops.iter().enumerate().map(|(k, (corners, arcs))| arc_loop_sketch(b, &name(k), corners, arcs)).collect());
            if loops.len() > 1 {
                // The outline's loop with the posts as holes (every profile would cut them too).
                ids.truncate(1);
                profiles = Profiles::Curves { loops: ids };
            }
            sketch
        }
    };
    let sketch = b.feature(format!("SideCut{n}Sketch"), vec![], FeatureKind::Sketch { plane, sketch });
    b.feature(
        format!("SideCut{n}"),
        vec![],
        FeatureKind::Extrude {
            sketch,
            profiles,
            extent: Extent::positive(format!("{p}_len")).starting_at(format!("{p}_0")),
            operation: Operation::Cut,
        },
    );
}

/// An outline's corners, counter-clockwise, and per side from corner `i` to `i + 1` its arc.
pub(crate) type Loop = (Vec<[f64; 2]>, Vec<Option<ArcSide>>);

/// The loops of a [`SideShape::Prism`] of a stack along `axis` on an origin plane: the world axis they run
/// along, the loops, counter-clockwise, and the span.
fn on_origin_plane(axis: Axis, along: usize, loops: &[Loop], span: [f64; 2]) -> (Axis, Vec<Loop>, [f64; 2]) {
    let mut dir = [0.0; 3];
    dir[along] = 1.0;
    let dir = axis.unrotate(dir);
    let world = Axis::ALL.into_iter().find(|a| dir[a.index()].abs() > 0.5).unwrap_or(Axis::Z);
    let place = |t: f64, p: [f64; 2]| {
        let mut q = [0.0, 0.0, p[1]];
        (q[along], q[1 - along]) = (t, p[0]);
        world.rotate(axis.unrotate(q))
    };
    let flat = |p: [f64; 2]| {
        let q = place(0.0, p);
        [snap_mm(q[0]), snap_mm(q[1])]
    };
    let ends = span.map(|t| place(t, [0.0; 2])[2]);
    let laid = |(corners, arcs): &Loop| {
        let mut corners: Vec<[f64; 2]> = corners.iter().map(|p| flat(*p)).collect();
        let mut arcs: Vec<Option<ArcSide>> = arcs.iter().map(|a| a.map(|a| ArcSide { centre: flat(a.centre), ..a })).collect();
        // Seen from the other side the corners run the other way round; turning them back turns each
        // arc twice.
        if ring_area(&corners) < 0.0 {
            corners.reverse();
            arcs.reverse();
            arcs.rotate_left(1);
        }
        (corners, arcs)
    };
    (world, loops.iter().map(laid).collect(), [ends[0].min(ends[1]), ends[0].max(ends[1])])
}

/// The holes right through the stack (roadmap 8.4) as `Hole<n>` features, drilled from the +axis
/// face right through it — `top` the expression of the stack's top along the axis, `along` its
/// extent along the axis in the recognition frame — their positions anchored on the base
/// (roadmap 8.1): `hole_<n>_<l>`, `hole_<n>_d`. The pick point is `axis.world(at, …, along)`:
/// `world` adds `at` itself, so the frame-relative `along` must not carry it again.
fn stack_hole_features(b: &mut DesignBuilder, axis: Axis, at: Vec3, base: Base, top: &str, along: f64, holes: &[HoleSpec]) {
    let mut down = [0.0; 3];
    down[axis.index()] = -1.0;
    let pl = Placement::on(axis, at, base);
    for (k, h) in holes.iter().enumerate() {
        let p = format!("hole_{}", k + 1);
        b.param(Param::user(format!("{p}_d"), snap_mm(h.d)));
        pos_params(b, &p, &pl, [h.x, h.y]);
        b.feature(
            format!("Hole{}", k + 1),
            vec![],
            FeatureKind::Hole {
                position: axis.world(at, h.x, h.y, along),
                at: world_exprs(&p, axis, top),
                direction: down,
                diameter: format!("{p}_d"),
                depth: None,
                hole: HoleKind::Simple,
            },
        );
    }
}

/// The chamfer features of the top band's top edges (roadmap 3.12): one edge per side of its
/// outline, picked at the side's middle on the top, named after the extrusion's side and top
/// faces. The first distance runs along the face facing up most — the extrusion's top on a Z
/// stack, but a side facing up on an X or Y stack, where the two distances swap.
fn chamfer_features(b: &mut DesignBuilder, axis: Axis, at: Vec3, top: &Band, top_extrude: u32, w_expr: &str, h_expr: &str) {
    let m = top.outline.len();
    let top_up = axis.dir()[2];
    let mut all: (Vec<String>, Vec<Vec3>, Vec<bool>) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..m {
        let (a, b) = (top.outline[i], top.outline[(i + 1) % m]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        let side_up = axis.unrotate([d[1] / len, -d[0] / len, 0.0])[2];
        all.0.push(format!("F{top_extrude}:side:l{}|F{top_extrude}:top", i + 1));
        all.1.push(axis.world(at, f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), top.to));
        all.2.push(side_up > top_up);
    }
    // A symmetric (45°) chamfer needs no swapping: one feature over all edges — splitting them
    // would let the first chamfer consume the top face before the second applies (review finding).
    if w_expr == h_expr {
        b.feature(
            "Chamfer1",
            vec![],
            FeatureKind::Chamfer {
                edge_names: all.0,
                edges: all.1,
                distance: w_expr.to_owned(),
                distance2: None,
                corner: None,
                tangent_chain: None,
            },
        );
        return;
    }
    let mut n = 0;
    for side_first in [false, true] {
        let names: Vec<String> = all.0.iter().zip(&all.2).filter(|&(_, &s)| s == side_first).map(|(n, _)| n.clone()).collect();
        let points: Vec<Vec3> = all.1.iter().zip(&all.2).filter(|&(_, &s)| s == side_first).map(|(p, _)| *p).collect();
        if names.is_empty() {
            continue;
        }
        n += 1;
        let (first, second) = if side_first { (h_expr, w_expr) } else { (w_expr, h_expr) };
        b.feature(
            format!("Chamfer{n}"),
            vec![],
            FeatureKind::Chamfer {
                edge_names: names,
                edges: points,
                distance: first.to_owned(),
                distance2: Some(second.to_owned()),
                corner: None,
                tangent_chain: None,
            },
        );
    }
}
