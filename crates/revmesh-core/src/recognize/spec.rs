use crate::design::fmt_number;
use crate::i18n::Locale;

/// A rectangular plate from the origin, extruded up, with vertical through holes.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateSpec {
    /// Size along X.
    pub x: f64,
    /// Size along Y.
    pub y: f64,
    /// Thickness along Z.
    pub z: f64,
    /// Through holes.
    pub holes: Vec<HoleSpec>,
    /// Straight through slots.
    pub slots: Vec<SlotSpec>,
    /// Round bosses standing on the top face.
    pub bosses: Vec<BossSpec>,
    /// Round bosses standing on a side wall, protruding along that wall's outward normal
    /// (roadmap 3.10).
    pub side_bosses: Vec<SideBossSpec>,
    /// Rectangular blocks standing on the top face.
    pub pads: Vec<PadSpec>,
    /// Rectangular blind pockets in the top or the bottom face.
    pub pockets: Vec<PocketSpec>,
    /// Openings through the plate, each a polygon of straight sides or of straight and arc
    /// sides.
    pub cutouts: Vec<CutoutSpec>,
    /// One radius per vertical corner edge, parallel to the corners `[0, 0]`, `[x, 0]`,
    /// `[x, y]`, `[0, y]`, `0.0` for a sharp corner; empty when every corner is sharp.
    pub outline_fillet_rs: Vec<f64>,
    /// The radius of all twelve edges (the four vertical corner edges and the eight on the top
    /// and bottom faces), if the box is rounded all over; mesh2cad's `edge_fillet_r`. Never set
    /// together with `outline_fillet_rs`.
    pub edge_fillet_r: Option<f64>,
    /// A round or a 45° chamfer on some of the four top edges, if any (roadmap 8.4). Never set
    /// together with `edge_fillet_r`.
    pub top_edge_fillet: Option<TopEdgeFillet>,
    /// A round or a 45° chamfer on some of the four bottom edges, if any (roadmap 8.4). Never set
    /// together with `edge_fillet_r` or `top_edge_fillet` (the two faces' outlines would not
    /// contain one another).
    pub bottom_edge_fillet: Option<TopEdgeFillet>,
}

/// A round (fillet) or a 45° chamfer on some of a rectangular plate's four top edges (roadmap
/// 8.4): `r` is the radius (or the chamfer's leg), the same on every carried edge; `edges[i]`
/// tells whether the edge from corner `i` to corner `i + 1` (in the corners' order `[0, 0]`,
/// `[x, 0]`, `[x, y]`, `[0, y]`) carries it. Carried edges never share a corner, and a corner
/// beside a carried edge has its vertical round of the same radius (or none; a chamfer only
/// sharp corners), so a round's corner blend is a sphere octant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopEdgeFillet {
    /// The radius (a round) or the leg (a 45° chamfer).
    pub r: f64,
    /// Per edge, from corner `i` to corner `i + 1`.
    pub edges: [bool; 4],
    /// Whether it is a 45° chamfer (else a round).
    pub chamfer: bool,
}

/// A rectangular block standing on the top face, its sides along X and Y: `w` along X, `l`
/// along Y and `h` high, about its middle `(x, y)`.
#[derive(Debug, Clone, PartialEq)]
pub struct PadSpec {
    /// Middle X.
    pub x: f64,
    /// Middle Y.
    pub y: f64,
    /// Size along X.
    pub w: f64,
    /// Size along Y.
    pub l: f64,
    /// Height above the top face.
    pub h: f64,
}

/// A rectangular blind pocket with a flat floor, its sides along X and Y: `w` along X, `l`
/// along Y and `depth` deep from the face it opens on, about its middle `(x, y)`.
#[derive(Debug, Clone, PartialEq)]
pub struct PocketSpec {
    /// Middle X.
    pub x: f64,
    /// Middle Y.
    pub y: f64,
    /// Size along X.
    pub w: f64,
    /// Size along Y.
    pub l: f64,
    /// Depth from the face.
    pub depth: f64,
    /// Whether it opens on the bottom face (else on the top).
    pub bottom: bool,
}

/// A blind pocket whose mouth is any polygon of straight sides (not just an axis-aligned
/// rectangle), cut from the top or the bottom face down to a flat floor.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlinePocketSpec {
    /// The mouth's corners, counter-clockwise from the lowest, the leftmost of those.
    pub corners: Vec<[f64; 2]>,
    /// Depth from the face.
    pub depth: f64,
    /// Whether it opens on the bottom face (else on the top).
    pub bottom: bool,
}

impl OutlinePocketSpec {
    /// Whether `p` lies inside the mouth's polygon, or within `tol` of its edge.
    #[must_use]
    #[allow(clippy::many_single_char_names)] // p, n and the edge vectors, as in the geometry
    pub fn contains(&self, p: [f64; 2], tol: f64) -> bool {
        let ring = &self.corners;
        let n = ring.len();
        let on_edge = ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let len2 = u[0] * u[0] + u[1] * u[1];
            let t = if len2 <= 0.0 { 0.0 } else { ((u[0] * v[0] + u[1] * v[1]) / len2).clamp(0.0, 1.0) };
            ((v[0] - t * u[0]).powi(2) + (v[1] - t * u[1]).powi(2)).sqrt() <= tol
        });
        if on_edge {
            return true;
        }
        // Even-odd ray casting along +X.
        let mut inside = false;
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    }
}

/// A round boss standing on the top face, or on the bottom face protruding down: a cylinder `d`
/// wide and `h` high about `(x, y)`.
#[derive(Debug, Clone, PartialEq)]
pub struct BossSpec {
    /// Centre X.
    pub x: f64,
    /// Centre Y.
    pub y: f64,
    /// Diameter.
    pub d: f64,
    /// Height above the top face.
    pub h: f64,
    /// The radius of the round where the boss meets the top face, if it has one.
    pub fillet: Option<f64>,
    /// The taper of a drafted boss (a cone narrowing upwards), degrees from the axis: `d` is
    /// then its diameter at the top face.
    pub draft_deg: Option<f64>,
    /// A chamfer of the boss's top edge: `w` in from the side, `h` down from the top.
    pub chamfer: Option<BossChamfer>,
    /// Whether it stands on the bottom face, protruding down (mesh2cad's `boss_N_side = -1`);
    /// else on the top face. Its "top" is then its free end, below the part.
    pub bottom: bool,
}

/// A side wall of a plate standing along Z (the frame the part is recognised in): the wall a
/// [`SideBossSpec`] protrudes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wall {
    /// The wall at `x = size X`, protruding along +X.
    PosX,
    /// The wall at `x = 0`, protruding along −X.
    NegX,
    /// The wall at `y = size Y`, protruding along +Y.
    PosY,
    /// The wall at `y = 0`, protruding along −Y.
    NegY,
}

/// A round boss standing on a side wall: a cylinder `d` wide and `h` out along the wall's
/// outward normal, its axis through `at` — the two frame coordinates across the wall
/// (`[y, z]` on an X wall, `[x, z]` on a Y wall), the part's corner at the origin.
#[derive(Debug, Clone, PartialEq)]
pub struct SideBossSpec {
    /// The wall it stands on.
    pub wall: Wall,
    /// The axis's two coordinates across the wall, as above.
    pub at: [f64; 2],
    /// Diameter.
    pub d: f64,
    /// How far it protrudes from the wall.
    pub h: f64,
}

impl SideBossSpec {
    /// The volume of the boss, in mm³: the whole cylinder lies outside the wall.
    #[must_use]
    pub fn volume(&self) -> f64 {
        std::f64::consts::PI * (self.d / 2.0).powi(2) * self.h
    }
}

/// A chamfer of a boss's top edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BossChamfer {
    /// How far in from the side it reaches on the top.
    pub w: f64,
    /// How far down from the top it reaches on the side.
    pub h: f64,
}

impl BossSpec {
    /// The boss's volume, in mm³, with the material its foot's round adds: the ring a quarter
    /// circle's outside sweeps round the cylinder (Pappus: the square of side `f` beside the
    /// wall, less the quarter disk, about the axis).
    #[must_use]
    pub fn volume(&self) -> f64 {
        use std::f64::consts::PI;
        let r = self.d / 2.0;
        let ring = self.fillet.map_or(0.0, |f| 2.0 * PI * (f * f * (r + f / 2.0) - PI * f * f / 4.0 * (r + f) + f.powi(3) / 3.0));
        if let Some(draft) = self.draft_deg {
            // A frustum from the full radius at the face to the top's.
            let top = r - self.h * draft.to_radians().tan();
            return PI * self.h / 3.0 * (r * r + r * top + top * top) + ring;
        }
        // A chamfer takes off the triangle `w` x `h` swept about the axis at its centroid.
        let chamfer = self.chamfer.map_or(0.0, |c| 2.0 * PI * (r - c.w / 3.0) * c.w * c.h / 2.0);
        PI * r * r * self.h + ring - chamfer
    }

    /// The radius of the boss's flat top: narrower than its foot by a draft's taper or a top
    /// chamfer's width.
    #[must_use]
    pub fn top_radius(&self) -> f64 {
        let r = self.d / 2.0;
        if let Some(draft) = self.draft_deg { r - self.h * draft.to_radians().tan() } else { r - self.chamfer.map_or(0.0, |c| c.w) }
    }

    /// Whether the hole `h` comes out of this boss's top (mesh2cad's `through_boss`): a plain
    /// hole right through the part whose circle lies inside the boss's top. Its bore then runs
    /// on through the boss, `h` higher than through the plate alone.
    #[must_use]
    pub fn bores(&self, h: &HoleSpec) -> bool {
        h.head.is_none() && h.blind.is_none() && (h.x - self.x).hypot(h.y - self.y) + h.d / 2.0 < self.top_radius() - BORE_WALL_MIN
    }
}

/// The thinnest wall a bored boss keeps round its hole, in mm: a hole that reaches the boss's
/// side is no hole through the boss.
const BORE_WALL_MIN: f64 = 1e-3;

/// The index of the boss in `bosses` that the hole `h` comes out of (see [`BossSpec::bores`]).
#[must_use]
pub(crate) fn boss_bored_by(h: &HoleSpec, bosses: &[BossSpec]) -> Option<usize> {
    bosses.iter().position(|b| b.bores(h))
}

/// The material the holes take out of the bosses they come out of, in mm³: each such bore
/// runs on through its boss's height.
#[must_use]
pub(crate) fn bored_volume(holes: &[HoleSpec], bosses: &[BossSpec]) -> f64 {
    holes.iter().filter_map(|h| boss_bored_by(h, bosses).map(|i| std::f64::consts::PI * h.d * h.d / 4.0 * bosses[i].h)).sum()
}

/// A straight obround (stadium) slot through the plate along Z: two round ends `w` wide whose
/// centres are `len` apart, about the middle `(x, y)`, its long axis `angle` degrees from X
/// (0 up to but not including 180).
#[derive(Debug, Clone, PartialEq)]
pub struct SlotSpec {
    /// Middle X.
    pub x: f64,
    /// Middle Y.
    pub y: f64,
    /// Between the end centres.
    pub len: f64,
    /// Width, the ends' diameter.
    pub w: f64,
    /// The long axis from X, degrees.
    pub angle: f64,
}

impl SlotSpec {
    /// The slot's area seen from above, in mm².
    #[must_use]
    pub fn area(&self) -> f64 {
        self.len * self.w + std::f64::consts::PI * self.w * self.w / 4.0
    }
}

/// A vertical hole, through the plate or blind.
#[derive(Debug, Clone, PartialEq)]
pub struct HoleSpec {
    /// Centre X.
    pub x: f64,
    /// Centre Y.
    pub y: f64,
    /// Diameter (of the bore, below a counterbore or countersink).
    pub d: f64,
    /// A counterbore or countersink at one end, if it has one.
    pub head: Option<HoleHead>,
    /// Where a blind hole stops; `None` for a hole through the plate.
    pub blind: Option<Blind>,
}

/// A blind hole's end: a flat floor `depth` below the face it is drilled from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blind {
    /// Depth from the face.
    pub depth: f64,
    /// Whether it is drilled from the bottom face (else from the top).
    pub bottom: bool,
}

/// The wider mouth of a hole, at the top or the bottom face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HoleHead {
    /// A flat-bottomed recess: `d` wide and `depth` deep from the face it opens on.
    Counterbore {
        /// Diameter.
        d: f64,
        /// Depth from the face.
        depth: f64,
        /// Whether it opens on the bottom face (else on the top).
        bottom: bool,
    },
    /// A cone: `d` wide at the face it opens on, narrowing at `angle` (degrees, the cone's full
    /// angle) down to the bore.
    Countersink {
        /// Diameter at the face.
        d: f64,
        /// The cone's full angle, degrees.
        angle: f64,
        /// Whether it opens on the bottom face (else on the top).
        bottom: bool,
    },
    /// A round of radius `r` where the bore meets the face: the mouth is `2 r` wider.
    Round {
        /// The round's radius.
        r: f64,
        /// Whether it is on the bottom face's rim (else on the top's).
        bottom: bool,
    },
}

impl HoleHead {
    /// Whether it opens on the bottom face (else on the top's).
    #[must_use]
    pub fn bottom(&self) -> bool {
        match self {
            Self::Counterbore { bottom, .. } | Self::Countersink { bottom, .. } | Self::Round { bottom, .. } => *bottom,
        }
    }
}

impl HoleSpec {
    /// The material the hole removes from a plate `z` thick, in mm³.
    #[must_use]
    pub fn volume(&self, z: f64) -> f64 {
        let area = |d: f64| std::f64::consts::PI * d * d / 4.0;
        let bore = area(self.d) * self.blind.map_or(z, |b| b.depth);
        match self.head {
            None => bore,
            Some(HoleHead::Counterbore { d, depth, .. }) => bore + (area(d) - area(self.d)) * depth,
            // The round takes off the corner between the bore and the face: the square of side
            // `r` beside the bore less the quarter disk, swept about the axis (Pappus).
            Some(HoleHead::Round { r, .. }) => {
                use std::f64::consts::PI;
                let b = self.d / 2.0;
                bore + 2.0 * PI * (r * r * (b + r / 2.0) - PI * r * r / 4.0 * (b + r) + r.powi(3) / 3.0)
            }
            Some(HoleHead::Countersink { d, angle, .. }) => {
                // The frustum from the face down to where the cone meets the bore, less the bore
                // it overlaps.
                let (big, small) = (d / 2.0, self.d / 2.0);
                let h = (big - small) / (angle.to_radians() / 2.0).tan();
                bore + std::f64::consts::PI * h / 3.0 * (big * big + big * small + small * small) - area(self.d) * h
            }
        }
    }
}

impl PlateSpec {
    /// The same plate as an outline: `extrude_len` thick with its four corners as the outline,
    /// the way mesh2cad's extrusion module writes a rectangle extruded along X or Y (its box
    /// vocabulary is a Z extrusion's).
    #[must_use]
    pub fn into_profile(self) -> ProfileSpec {
        ProfileSpec {
            corners: vec![[0.0, 0.0], [self.x, 0.0], [self.x, self.y], [0.0, self.y]],
            z: self.z,
            holes: self.holes,
            slots: self.slots,
            bosses: self.bosses,
            pads: self.pads,
            pockets: self.pockets,
            outline_pockets: Vec::new(),
            cutouts: self.cutouts,
            outline_fillet_rs: self.outline_fillet_rs,
            // A box rounded all over along X or Y keeps its rounding (written as a fillet of all
            // twelve edges). Side bosses only attach in the Z frame, so they are always empty here.
            edge_fillet_r: self.edge_fillet_r,
            arcs: Vec::new(),
            splines: Vec::new(),

            ellipse: None,
        }
    }

    /// One line describing the plate, for the loss report.
    #[must_use]
    pub fn describe(&self) -> String {
        self.describe_in(Locale::En)
    }

    /// [`Self::describe`] in `locale`'s words.
    #[must_use]
    pub fn describe_in(&self, locale: Locale) -> String {
        describe(
            locale,
            [self.x, self.y, self.z],
            false,
            None,
            [
                self.holes.len(),
                self.slots.len(),
                self.bosses.len() + self.side_bosses.len(),
                self.cutouts.len(),
                self.pads.len(),
                self.pockets.len(),
            ],
            &self.outline_fillet_rs,
            self.edge_fillet_r,
            self.top_edge_fillet,
            self.bottom_edge_fillet,
            false,
        )
    }

    /// The volume of the plate this spec describes, in mm³: what SolidCraft measures once it has
    /// rebuilt the design.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let mut base = if let Some(r) = self.edge_fillet_r {
            self.x * self.y * self.z - crate::plate::edge_fillet_removed(self.x, self.y, self.z, r)
        } else {
            // Each rounded corner loses its own `fillet_loss` (a 90° corner's square minus its
            // quarter circle), in the corners' order `[0,0]`, `[x,0]`, `[x,y]`, `[0,y]`.
            let corners = [[0.0, 0.0], [self.x, 0.0], [self.x, self.y], [0.0, self.y]];
            let loss: f64 = self
                .outline_fillet_rs
                .iter()
                .enumerate()
                .map(|(i, &r)| {
                    let (a, c, b) = (corners[(i + 3) % 4], corners[i], corners[(i + 1) % 4]);
                    crate::plate::fillet_loss(a, c, b, r)
                })
                .sum();
            (self.x * self.y - loss) * self.z
        };
        // A round or 45° chamfer on some top edges (roadmap 8.4) removes the quarter-cylinder or
        // triangular strip over each carried edge's length; with all four edges carried the
        // level-set integral also removes the corner sphere octants (rounded corners).
        if let Some(t) = self.top_edge_fillet {
            base -= crate::plate::top_edge_removed(t.r, t.chamfer, t.edges, [self.x, self.y], &self.outline_fillet_rs);
        }
        if let Some(t) = self.bottom_edge_fillet {
            base -= crate::plate::top_edge_removed(t.r, t.chamfer, t.edges, [self.x, self.y], &self.outline_fillet_rs);
        }
        let holes: f64 = self.holes.iter().map(|h| h.volume(self.z)).sum::<f64>() + bored_volume(&self.holes, &self.bosses);
        let slots: f64 = self.slots.iter().map(SlotSpec::area).sum();
        let bosses: f64 =
            self.bosses.iter().map(BossSpec::volume).sum::<f64>() + self.side_bosses.iter().map(SideBossSpec::volume).sum::<f64>();
        let cutouts: f64 = self.cutouts.iter().map(CutoutSpec::area).sum();
        base - (slots + cutouts) * self.z - holes + bosses + blocks(&self.pads, &self.pockets)
    }
}

/// An arc side of an outline or a cut-out: the side from corner `i` to corner `i + 1` (wrapping
/// round) is the arc of the circle about `centre` with radius `r`. The loop runs
/// counter-clockwise, so a convex side (`cw` false) sweeps counter-clockwise and bulges away
/// from the polygon's interior; a concave side (`cw` true, a notch) sweeps clockwise and bulges
/// into it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcSide {
    /// The arc's centre.
    pub centre: [f64; 2],
    /// The arc's radius.
    pub r: f64,
    /// Whether the arc sweeps clockwise from corner `i` to corner `i + 1` (a concave side).
    pub cw: bool,
}

impl ArcSide {
    /// The signed sweep of the arc from `a` to `b` about the centre, in radians: positive
    /// (counter-clockwise) for a convex side, negative (clockwise) for a concave one.
    #[must_use]
    pub fn sweep(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
        let angle = |p: [f64; 2]| (p[1] - self.centre[1]).atan2(p[0] - self.centre[0]);
        let ccw = (angle(b) - angle(a)).rem_euclid(2.0 * std::f64::consts::PI);
        if self.cw { ccw - 2.0 * std::f64::consts::PI } else { ccw }
    }

    /// The point `share` of the way from `a` to `b` along the arc.
    #[must_use]
    pub fn at(&self, a: [f64; 2], b: [f64; 2], share: f64) -> [f64; 2] {
        let t = (a[1] - self.centre[1]).atan2(a[0] - self.centre[0]) + share * self.sweep(a, b);
        [self.centre[0] + self.r * t.cos(), self.centre[1] + self.r * t.sin()]
    }
}

/// A spline side of an outline or a cut-out: the side from corner `i` to corner `i + 1`
/// (wrapping round) is the natural cubic spline through the fit points `pts` — the side's two
/// corners first and last, the curved run's corners in between as fitted — written as one
/// `spline` sketch curve through the same points (roadmap 5.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SplineSide {
    /// The fit points, from corner `i` to corner `i + 1`, both endpoints included.
    pub pts: Vec<[f64; 2]>,
}

impl SplineSide {
    /// The side as a dense polyline, for the wall checks, the area and the deviation report.
    #[must_use]
    pub fn polyline(&self) -> Vec<[f64; 2]> {
        crate::plate::spline_polyline(&self.pts, crate::plate::SPAN_SAMPLES)
    }

    /// The side's smallest radius of curvature, which bounds a chord's sagitta like a circle's
    /// radius does.
    #[must_use]
    pub fn min_radius(&self) -> f64 {
        crate::plate::polyline_min_radius(&self.polyline())
    }
}

/// A full ellipse: an outline or a cut-out loop that is one ellipse all the way round, written as
/// one `Ellipse` sketch curve. `a` and `b` are the semi-axes (`a >= b`), `angle` the major axis's
/// direction from the sketch's X axis in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseSpec {
    /// The centre.
    pub centre: [f64; 2],
    /// The semi-major axis.
    pub a: f64,
    /// The semi-minor axis.
    pub b: f64,
    /// The major axis's angle from the sketch's X axis, radians.
    pub angle: f64,
}

impl EllipseSpec {
    /// The area the ellipse encloses.
    #[must_use]
    pub fn area(&self) -> f64 {
        std::f64::consts::PI * self.a * self.b
    }

    /// The ellipse's bounding box's size along X and Y.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        let (aa, bb) = (self.a * self.a, self.b * self.b);
        [2.0 * (aa * c * c + bb * s * s).sqrt(), 2.0 * (aa * s * s + bb * c * c).sqrt()]
    }

    /// The point at the end of the major axis, `a` from the centre along `angle`.
    #[must_use]
    pub fn major_end(&self) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        [self.centre[0] + self.a * c, self.centre[1] + self.a * s]
    }

    /// The point at parameter `t` (radians) on the ellipse: `a cos t` along the major axis,
    /// `b sin t` along the minor one, from the centre.
    #[must_use]
    pub fn point(&self, t: f64) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        [self.centre[0] + self.a * t.cos() * c - self.b * t.sin() * s, self.centre[1] + self.a * t.cos() * s + self.b * t.sin() * c]
    }

    /// The ellipse's smallest radius of curvature (at the major axis's ends), which bounds a
    /// chord's sagitta like a circle's radius does.
    #[must_use]
    pub fn min_curvature_radius(&self) -> f64 {
        self.b * self.b / self.a
    }
}

/// An opening through the plate: a polygon of straight sides, or of straight and arc or spline
/// sides, or with every corner rounded, its corners counter-clockwise from the lowest, the
/// leftmost of those.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutSpec {
    /// The corners as if every side were straight.
    pub corners: Vec<[f64; 2]>,
    /// `arcs[i]` is the arc side from corner `i` to corner `i + 1` when that side is curved,
    /// `None` when it is a straight line. Empty when every side is straight.
    pub arcs: Vec<Option<ArcSide>>,
    /// `splines[i]` is the spline side from corner `i` to corner `i + 1` when that side is a
    /// curve that is no circular arc, `None` when it is straight or an arc. Empty when no side
    /// is a spline. A side is an arc or a spline, never both.
    pub splines: Vec<Option<SplineSide>>,
    /// One radius per corner, parallel to `corners`, `0.0` for a sharp corner, when any corner is
    /// rounded; empty when every corner is sharp. Arc or spline sides and rounded corners do not
    /// mix in one cut-out.
    pub fillet_rs: Vec<f64>,
    /// The whole loop is one ellipse, when `Some`; then `corners`, `arcs` and `splines` are
    /// empty.
    pub ellipse: Option<EllipseSpec>,
}

impl CutoutSpec {
    /// The arc sides, parallel to `corners` (`arcs[i]` from corner `i` to corner `i + 1`); an
    /// empty slice when every side is straight.
    #[must_use]
    pub fn arc_sides(&self) -> &[Option<ArcSide>] {
        if self.arcs.len() == self.corners.len() { &self.arcs } else { &[] }
    }

    /// The spline sides, parallel to `corners` (`splines[i]` from corner `i` to corner `i + 1`);
    /// an empty slice when no side is a spline.
    #[must_use]
    pub fn spline_sides(&self) -> &[Option<SplineSide>] {
        if self.splines.len() == self.corners.len() { &self.splines } else { &[] }
    }

    /// Whether any side is an arc side.
    #[must_use]
    pub fn has_arcs(&self) -> bool {
        self.arc_sides().iter().any(Option::is_some)
    }

    /// Whether any side is a spline side.
    #[must_use]
    pub fn has_splines(&self) -> bool {
        self.spline_sides().iter().any(Option::is_some)
    }

    /// Whether every corner is rounded.
    #[must_use]
    pub fn has_rounds(&self) -> bool {
        self.fillet_rs.len() == self.corners.len() && self.fillet_rs.iter().any(|&r| r > 0.0)
    }

    /// The area the opening takes out of a face: the polygon with its arc and spline sides,
    /// less what the rounded corners keep (an inside corner gains it back).
    #[must_use]
    #[allow(clippy::many_single_char_names)] // n and the corners a, c, b, as in the geometry
    pub fn area(&self) -> f64 {
        if let Some(e) = &self.ellipse {
            return e.area();
        }
        let n = self.corners.len();
        let mut area = polygon_area_sides(&self.corners, self.arc_sides(), self.spline_sides()).abs();
        for (i, &r) in self.fillet_rs.iter().enumerate() {
            if r > 0.0 {
                let (a, c, b) = (self.corners[(i + n - 1) % n], self.corners[i], self.corners[(i + 1) % n]);
                area -= crate::plate::fillet_loss(a, c, b, r);
            }
        }
        area
    }
}

/// A plate whose outline is any polygon of straight sides (counter-clockwise, in the first
/// quadrant), extruded up from the XY plane, with vertical through holes.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSpec {
    /// The outline's corners as if they were sharp, counter-clockwise.
    pub corners: Vec<[f64; 2]>,
    /// `arcs[i]` is the arc side from corner `i` to corner `i + 1` when that side is curved,
    /// `None` when it is a straight line. Empty when every side is straight.
    pub arcs: Vec<Option<ArcSide>>,
    /// `splines[i]` is the spline side from corner `i` to corner `i + 1` when that side is a
    /// curve that is no circular arc, `None` when it is straight or an arc. Empty when no side
    /// is a spline. A side is an arc or a spline, never both.
    pub splines: Vec<Option<SplineSide>>,
    /// The whole outline is one ellipse, when `Some`; then `corners`, `arcs` and `splines` are
    /// empty.
    pub ellipse: Option<EllipseSpec>,
    /// Thickness along Z.
    pub z: f64,
    /// Through holes.
    pub holes: Vec<HoleSpec>,
    /// Straight through slots.
    pub slots: Vec<SlotSpec>,
    /// Round bosses standing on the top face.
    pub bosses: Vec<BossSpec>,
    /// Rectangular blocks standing on the top face.
    pub pads: Vec<PadSpec>,
    /// Rectangular blind pockets in the top or the bottom face.
    pub pockets: Vec<PocketSpec>,
    /// Blind pockets of any outline of straight sides in the top or the bottom face.
    pub outline_pockets: Vec<OutlinePocketSpec>,
    /// Openings through the plate, each a polygon of straight sides or of straight and arc
    /// sides.
    pub cutouts: Vec<CutoutSpec>,
    /// One radius per vertical corner edge, parallel to `corners`, inside and outside corners
    /// alike, `0.0` for a sharp corner; empty when every corner is sharp.
    pub outline_fillet_rs: Vec<f64>,
    /// The radius every edge is rounded with when the outline is a rectangle rounded all over (a
    /// box along X or Y; mesh2cad's `edge_fillet_r`), `None` otherwise. Set only with a
    /// four-corner outline and no corner rounds.
    pub edge_fillet_r: Option<f64>,
}

impl ProfileSpec {
    /// The arc sides, parallel to `corners` (`arcs[i]` from corner `i` to corner `i + 1`); an
    /// empty slice when every side is straight.
    #[must_use]
    pub fn arc_sides(&self) -> &[Option<ArcSide>] {
        if self.arcs.len() == self.corners.len() { &self.arcs } else { &[] }
    }

    /// The spline sides, parallel to `corners` (`splines[i]` from corner `i` to corner `i + 1`);
    /// an empty slice when no side is a spline.
    #[must_use]
    pub fn spline_sides(&self) -> &[Option<SplineSide>] {
        if self.splines.len() == self.corners.len() { &self.splines } else { &[] }
    }

    /// Whether the outline is a full circle: every side an arc about one and the same centre
    /// (recognised as two corners with a semicircle between them either way).
    #[must_use]
    pub fn is_round(&self) -> bool {
        let arcs = self.arc_sides();
        arcs.len() == self.corners.len()
            && self.corners.len() >= 2
            && arcs.windows(2).all(|w| match (w[0], w[1]) {
                (Some(a), Some(b)) => (a.centre[0] - b.centre[0]).hypot(a.centre[1] - b.centre[1]) <= 1e-9 * a.r.max(b.r).max(1.0),
                _ => false,
            })
    }

    /// One line describing the plate, for the loss report.
    #[must_use]
    pub fn describe(&self) -> String {
        self.describe_in(Locale::En)
    }

    /// [`Self::describe`] in `locale`'s words.
    #[must_use]
    pub fn describe_in(&self, locale: Locale) -> String {
        let size = self.size();
        describe(
            locale,
            [size[0], size[1], self.z],
            self.is_round(),
            self.ellipse.is_none().then_some(self.corners.len()),
            [
                self.holes.len(),
                self.slots.len(),
                self.bosses.len(),
                self.cutouts.len(),
                self.pads.len(),
                self.pockets.len() + self.outline_pockets.len(),
            ],
            &self.outline_fillet_rs,
            self.edge_fillet_r,
            None,
            None,
            self.ellipse.is_some(),
        )
    }

    /// The size of the outline's bounding box along X and Y, arc sides' bulges included: an arc
    /// can reach past its endpoints' box, and the reported dimensions must cover it.
    #[must_use]
    #[allow(clippy::many_single_char_names)] // n and the corners a, b, as in the geometry
    pub fn size(&self) -> [f64; 2] {
        use std::f64::consts::PI;
        if let Some(e) = &self.ellipse {
            return e.size();
        }
        let n = self.corners.len();
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        let mut take = |p: [f64; 2]| {
            for (axis, c) in p.iter().enumerate() {
                min[axis] = min[axis].min(*c);
                max[axis] = max[axis].max(*c);
            }
        };
        for c in &self.corners {
            take(*c);
        }
        // An arc side's circle extrema that lie within its sweep from one corner to the next
        // (either way round) bound the outline too, and a spline side's curve does.
        for (i, arc) in self.arc_sides().iter().enumerate() {
            let Some(arc) = arc else { continue };
            let (a, b) = (self.corners[i], self.corners[(i + 1) % n]);
            let angle = |p: [f64; 2]| (p[1] - arc.centre[1]).atan2(p[0] - arc.centre[0]);
            let (from, sweep) = (angle(a), arc.sweep(a, b));
            for k in 0..4 {
                let t = f64::from(k) * PI / 2.0;
                let d = if sweep >= 0.0 { (t - from).rem_euclid(2.0 * PI) } else { (from - t).rem_euclid(2.0 * PI) };
                if d <= sweep.abs() {
                    take([arc.centre[0] + arc.r * t.cos(), arc.centre[1] + arc.r * t.sin()]);
                }
            }
        }
        for spline in self.spline_sides().iter().flatten() {
            for p in spline.polyline() {
                take(p);
            }
        }
        [max[0] - min[0], max[1] - min[1]]
    }

    /// The volume of the plate this spec describes, in mm³.
    #[must_use]
    #[allow(clippy::many_single_char_names)] // n and the corners a, c, b, as in the geometry
    pub fn volume(&self) -> f64 {
        let n = self.corners.len();
        let mut area =
            if let Some(e) = &self.ellipse { e.area() } else { polygon_area_sides(&self.corners, self.arc_sides(), self.spline_sides()) };
        for i in 0..n {
            let r = self.outline_fillet_rs.get(i).copied().unwrap_or(0.0);
            if r > 0.0 {
                let (a, c, b) = (self.corners[(i + n - 1) % n], self.corners[i], self.corners[(i + 1) % n]);
                area -= crate::plate::fillet_loss(a, c, b, r);
            }
        }
        let holes: f64 = self.holes.iter().map(|h| h.volume(self.z)).sum::<f64>() + bored_volume(&self.holes, &self.bosses);
        let slots: f64 = self.slots.iter().map(SlotSpec::area).sum();
        let bosses: f64 = self.bosses.iter().map(BossSpec::volume).sum();
        let cutouts: f64 = self.cutouts.iter().map(CutoutSpec::area).sum();
        let outline_pockets: f64 = self.outline_pockets.iter().map(|p| polygon_area(&p.corners) * p.depth).sum();
        // A box rounded all over: what its twelve rounded edges and eight corners take off.
        let rounded = self.edge_fillet_r.map_or(0.0, |r| {
            let [x, y] = self.size();
            crate::plate::edge_fillet_removed(x, y, self.z, r)
        });
        (area - slots - cutouts) * self.z - rounded - holes - outline_pockets + bosses + blocks(&self.pads, &self.pockets)
    }
}

/// "A 70 x 40 x 6 mm plate with a 6-sided outline, 2 holes and 3 mm rounded corners".
/// The area a polygon encloses, either way round.
fn polygon_area(corners: &[[f64; 2]]) -> f64 {
    crate::geom2d::signed_area(corners).abs()
}

/// The signed area a closed polygon of `corners` (counter-clockwise: positive) with arc sides
/// `arcs` and spline sides `splines` encloses: the chord polygon's plus each curved side's
/// segment between chord and curve, signed by the sweep — added for a convex side, subtracted
/// for a concave one.
fn polygon_area_sides(corners: &[[f64; 2]], arcs: &[Option<ArcSide>], splines: &[Option<SplineSide>]) -> f64 {
    let n = corners.len();
    let mut area = crate::geom2d::signed_area(corners);
    for (i, arc) in arcs.iter().enumerate() {
        let Some(arc) = arc else { continue };
        let theta = arc.sweep(corners[i], corners[(i + 1) % n]);
        area += 0.5 * arc.r * arc.r * (theta - theta.sin());
    }
    for spline in splines.iter().flatten() {
        area += crate::plate::polyline_side_area(&spline.polyline());
    }
    area
}

/// The volume pads add and pockets take away, in mm³.
fn blocks(pads: &[PadSpec], pockets: &[PocketSpec]) -> f64 {
    pads.iter().map(|p| p.w * p.l * p.h).sum::<f64>() - pockets.iter().map(|p| p.w * p.l * p.depth).sum::<f64>()
}

/// `counts` are the holes, the slots, the bosses, the cut-outs, the pads and the pockets. A
/// `round` outline (a full circle) is described as such, not as an `n`-sided one.
#[allow(clippy::too_many_arguments)] // one summary's inputs, one describe
fn describe(
    locale: Locale,
    size: [f64; 3],
    round: bool,
    sides: Option<usize>,
    counts: [usize; 6],
    fillet_rs: &[f64],
    edge_r: Option<f64>,
    top_edge: Option<TopEdgeFillet>,
    bottom_edge: Option<TopEdgeFillet>,
    ellipse: bool,
) -> String {
    let number = |v: f64| locale.decimal(&fmt_number(v));
    let [x, y, z] = size.map(number);
    let mut parts = Vec::new();
    if round {
        parts.push(locale.text("summary.round_outline").to_owned());
    } else if ellipse {
        parts.push(locale.text("summary.ellipse_outline").to_owned());
    } else if let Some(n) = sides {
        parts.push(locale.format("summary.outline", &[("n", &n)]));
    }
    for (n, kind) in counts.into_iter().zip(["hole", "slot", "boss", "cutout", "pad", "pocket"]) {
        match n {
            0 => {}
            1 => parts.push(locale.text(&format!("summary.{kind}.one")).to_owned()),
            n => parts.push(locale.format(&format!("summary.{kind}.other"), &[("n", &n)])),
        }
    }
    // One radius reads as before ("3 mm rounded corners"); different radii list them.
    let mut distinct: Vec<f64> = Vec::new();
    for &r in fillet_rs {
        if r > 0.0 && !distinct.contains(&r) {
            distinct.push(r);
        }
    }
    match distinct.len() {
        0 => {}
        1 => parts.push(locale.format("summary.rounded_corners", &[("r", &number(distinct[0]))])),
        _ => {
            let rs = distinct.iter().map(|&r| number(r)).collect::<Vec<_>>().join(", ");
            parts.push(locale.format("summary.rounded_corners_rs", &[("rs", &rs)]));
        }
    }
    if let Some(r) = edge_r {
        parts.push(locale.format("summary.rounded_edges", &[("r", &number(r))]));
    }
    for (t, face) in [(top_edge, "top"), (bottom_edge, "bottom")] {
        if let Some(t) = t {
            let n = t.edges.iter().filter(|&&e| e).count();
            let kind = if t.chamfer { format!("{face}_chamfer") } else { format!("{face}_round") };
            parts.push(if n == 1 {
                locale.format(&format!("summary.{kind}.one"), &[("r", &number(t.r))])
            } else {
                locale.format(&format!("summary.{kind}.other"), &[("r", &number(t.r)), ("n", &n.to_string())])
            });
        }
    }
    let plate = locale.format("summary.plate", &[("x", &x), ("y", &y), ("z", &z)]);
    let Some((last, rest)) = parts.split_last() else {
        return plate;
    };
    let parts = if rest.is_empty() { last.clone() } else { locale.format("summary.list", &[("rest", &rest.join(", ")), ("last", last)]) };
    locale.format("summary.with", &[("plate", &plate), ("parts", &parts)])
}
