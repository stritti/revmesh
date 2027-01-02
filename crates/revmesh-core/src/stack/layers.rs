//! A part built up in layers along one axis (roadmap 11.3): between each two levels its section
//! stays the same, whatever that section is — several islands side by side, openings, curved sides.
//!
//! [`super::recognize_stack`] reads the clean case: every facet exactly square to the axis or along
//! it, one outline per band. Real exports miss it for reasons that have nothing to do with the
//! part's shape: a curved wall meshed with rows of corners between its ends has them on chords, a
//! few micrometres off the rim, which tilts its narrow facets by any angle; and a comb or a rack
//! has several outlines at one height. So this reader measures distances instead of angles. The
//! levels are the heights of the flat facets, each band's section is cut out of the mesh as it is,
//! and the mesh is that stack when every facet either lies flat in a level or has all its corners
//! and its middle on the walls of the bands it runs through, within [`SLACK`] tolerances. Facets on
//! a curved wall lie inside its curve, never outside, by no more than an exporter's chord tolerance
//! ([`MAX_BOW`]); its rims, where the curve is read, are what the exporter keeps exact. In a closed
//! mesh that leaves no other shape: no wall leans, so no section changes inside a band.
//!
//! A run of short sides on one circle is written as an arc, so a rounded corner stays one curve to
//! edit and not a dozen lines.

#![allow(clippy::many_single_char_names)] // points a, b, p, the radius r, as in the geometry

mod clipped;
mod pins;
mod rims;
mod shared;
mod sides;
mod tangent;
mod tapers;

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use super::{MIN_TOLERANCE, REL_TOLERANCE, through_holes};
use crate::budget::Budget;
use crate::combined::silhouette::{P2, area2, drop_collinear, segment_distance};
use crate::mesh::{Mesh, Vec3, cross, length, snap_mm, sub};
use crate::plate::geometry::fit_circle;
use crate::recognize::{ArcSide, Band, HoleGeom, HoleSpec, StackSpec};
use crate::rim_core::RimBlend;

/// How far, in tolerances, a facet may lie from the walls or levels it belongs to: the corners an
/// exporter adds inside a curved wall lie on chords of its rim, up to four tolerances off it on
/// the parts measured (research/layers-2026-12-28.md); a real feature is far larger.
const SLACK: f64 = 5.0;

/// How far, in millimetres, a curved wall's facets may lie inside its curve: the coarsest chord
/// tolerance CAD exporters commonly use. SolidCraft's own exports have corners 0.05 mm inside.
const MAX_BOW: f64 = 0.1;

/// At most this many facets: each band's section is cut from all of them.
const MAX_FACETS: usize = 200_000;

/// At most this many levels.
const MAX_LEVELS: usize = 64;

/// At most this many sides in all sections together: every one becomes a curve of a sketch.
const MAX_SIDES: usize = 1500;

/// At most this many loops in one section.
const MAX_LOOPS: usize = 256;

/// An arc has at least this many facets: fewer corners lie on a circle by chance.
const MIN_ARC_SIDES: usize = 3;

/// The most one facet of an arc turns, in radians (24°): a regular polygon up to fifteen
/// sides is a polygon.
const MAX_ARC_STEP: f64 = 24.0 * std::f64::consts::PI / 180.0;

/// The most sides an arc may begin with that are as good as straight together: a run of more is a
/// straight side with corners a hair off it, and is not searched on from each of them.
const MAX_STRAIGHT_START: usize = 64;

/// The most corners looked at to find one loop's arcs; what is left then is read as straight sides.
const MAX_ARC_WORK: usize = 4_000_000;

/// The most corners of one loop: growing its sides takes the square of them.
const MAX_CORNERS: usize = 4096;

/// How many corners on, at most, an arc is tried again that did not fit.
const MAX_ARC_MISSES: usize = 6;

/// The most an arc's longest side turns, compared to its next longest: exporters space an arc's
/// corners unevenly, up to about twice another.
const MAX_STEP_RATIO: f64 = 2.5;

/// Two loops may differ by this share of their area and be one: a round one meshed with other
/// corners. Their corners are compared one by one besides.
const SAME_AREA: f64 = 0.02;

/// The most one arc turns: half a circle and half a coarse side. A longer one is written as two, so
/// the centre of each lies well conditioned.
const MAX_ARC_TURN: f64 = std::f64::consts::PI + MAX_ARC_STEP / 2.0;

/// The layers `mesh` is built of along Z, its bounding box's lowest corner at the origin, and
/// where that corner was; `None` when it is no such part. With `sides`, what is cut into the layers
/// across their axis or tapers along it (cross bores, windows, bevels, countersinks) is set aside
/// and written as cuts of its own ([`sides`]). Walls that are none of those but lean between two level
/// rims make it read once more, with layers there that run from one outline into another ([`tapers`]).
///
/// `kept` holds the sections from a reading of the same mesh with cuts to the next, which begins with them.
pub(crate) fn recognize_layers(mesh: &Mesh, reads: Reads, kept: &Kept, budget: &Budget) -> Option<Layered> {
    let own = Kept::default();
    let kept = if reads == Reads::Walls { &own } else { kept };
    let ground = kept.0.get_or_init(|| Ground::of(mesh, reads, &[], budget)).as_ref()?;
    let mut unread = Unread::default();
    let found = read_layers(mesh, reads, ground, false, &mut unread, budget);
    if found.is_some() {
        return found;
    }
    let on = crate::ablation::on;
    // Turned pins go first: a cone is one feature, a layer that narrows cuts the part in pieces.
    if !unread.tips.is_empty() && on(crate::ablation::Mechanism::LayerPins) {
        let found = pins::without(mesh, ground.low, &unread.tips, ground.tol).and_then(|(rest, pins)| {
            let mut layered = recognize_layers(&rest, reads, &Kept::default(), budget)?;
            pins::add(&mut layered, &pins);
            // The rest was held against the mesh without the pins: the true circles of coarse ones may hold too
            // much more than their facets.
            // A rounded nose is a round along a layer's edge like any other, and left out with them.
            let rims = budget.layer_rims() && on(crate::ablation::Mechanism::LayerRims);
            (layered.holds(mesh.volume()) && (rims || layered.rims.is_empty())).then_some(layered)
        });
        if found.is_some() {
            return found;
        }
    }
    let tapered = |slopes: &[tapers::Slope], apart_too: bool| {
        if slopes.is_empty() || !on(crate::ablation::Mechanism::LayerTapers) {
            return None;
        }
        read_layers(mesh, reads, &Ground::of(mesh, reads, slopes, budget)?, apart_too, &mut Unread::default(), budget)
    };
    // A wall that leans all round is a layer that narrows, not four cuts; so cuts are taken apart last.
    tapered(&unread.slopes, false).or_else(|| {
        if !unread.cuts || !on(crate::ablation::Mechanism::LayerCutsApart) {
            return None;
        }
        let mut still = Unread::default();
        read_layers(mesh, reads, ground, true, &mut still, budget).or_else(|| tapered(&still.slopes, true))
    })
}

/// What [`read_layers`] could not read.
#[derive(Default)]
struct Unread {
    /// The cuts as a whole.
    cuts: bool,
    /// The leaning walls between level rims, if it was only those.
    slopes: Vec<tapers::Slope>,
    /// The tips of turned pins ([`pins`]).
    tips: Vec<pins::Tip>,
}

/// What the readings of one mesh with cuts begin with ([`Ground`]).
#[derive(Default)]
pub(crate) struct Kept(std::cell::OnceCell<Option<Ground>>);

/// What is read of a part besides upright walls.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(crate) enum Reads {
    /// Nothing.
    Walls,
    /// What is cut into the layers.
    Cuts,
    /// Those and the rounds and chamfers along the layers' edges ([`rims`]): the layers are the part
    /// without them.
    Rims,
}

impl Reads {
    /// Its place among the readers of a whole part.
    pub(crate) fn reader(self) -> crate::recognize::Reader {
        use crate::recognize::Reader;
        match self {
            Self::Walls => Reader::LayerWalls,
            Self::Cuts => Reader::LayerCuts,
            Self::Rims => Reader::LayerRims,
        }
    }
}

/// A part read in layers along Z.
pub(crate) struct Layered {
    /// The layers and cuts, the lowest corner of their bounding box at the origin.
    pub spec: StackSpec,
    /// Where that corner was in the mesh.
    pub offset: Vec3,
    /// The rounds and chamfers along the layers' edges, in the mesh's coordinates.
    pub rims: Vec<RimBlend>,
}

impl Layered {
    /// Whether the design's volume is that of the mesh, `measured`.
    fn holds(&self, measured: f64) -> bool {
        let rounded: f64 = self.rims.iter().map(|r| r.volume).sum();
        crate::check::volume_matches(self.spec.volume() + rounded, measured)
    }
}

/// A layer as read from the mesh.
struct Section {
    from: f64,
    to: f64,
    /// Its loops where it begins, the material on their left.
    rings: Vec<Vec<P2>>,
    /// The same loops where it ends, point for point, if they are others there.
    top: Option<Vec<Vec<P2>>>,
    grid: SideGrid,
}

impl Section {
    /// How far up in it the height `h` lies, 0 to 1.
    fn share(&self, h: f64) -> f64 {
        if self.top.is_some() { ((h - self.from) / (self.to - self.from)).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn holds(&self, h: f64, slack: f64) -> bool {
        h >= self.from - slack && h <= self.to + slack
    }

    /// The volume between its loops.
    fn volume(&self) -> f64 {
        let area = |share: f64| tapers::between(&self.rings, self.top.as_deref(), share).iter().map(|r| area2(r) / 2.0).sum::<f64>();
        (self.to - self.from) * if self.top.is_some() { (area(0.0) + 4.0 * area(0.5) + area(1.0)) / 6.0 } else { area(0.0) }
    }

    fn layer(&self) -> sides::Layer<'_> {
        sides::Layer { from: self.from, to: self.to, rings: &self.rings, top: self.top.as_deref() }
    }
}

/// The part's layers between `levels`: one section each, or two where one of `slopes` crosses it. With
/// `leaning`, what is cut into them from the side is left out of their sections.
fn sections_of(
    mesh: &Mesh,
    corner: Vec3,
    levels: &[f64],
    slopes: &[tapers::Slope],
    leaning: Option<&sides::Leaning>,
    tol: f64,
    budget: &Budget,
) -> Option<Vec<Section>> {
    let mut sections: Vec<Section> = Vec::new();
    let mut count = 0;
    for w in levels.windows(2) {
        if budget.cancelled() {
            return None;
        }
        if slopes.iter().any(|s| s.crosses(w[0], w[1])) {
            let at = sides::AT_LEVEL.min((w[1] - w[0]) / 16.0);
            let [low, high] = [w[0] + at, w[1] - at].map(|h| band_loops(mesh, corner, h, tol));
            let ruled = tapers::Ruled::of(&low?, &high?, at, w[1] - w[0], tol)?;
            let grid = SideGrid::of(ruled.sides, tol);
            let [rings, top] = ruled.rings;
            count += 2 * loop_sides(&rings, tol);
            if count > MAX_SIDES {
                return None;
            }
            sections.push(Section { from: w[0], to: w[1], rings, top: Some(top), grid });
            continue;
        }
        let rings = match leaning {
            Some(leaning) => sides::whole_section(mesh, corner, [w[0], w[1]], leaning, tol)?,
            None => band_section(mesh, corner, w[0], w[1], tol)?,
        };
        match sections.last_mut() {
            Some(s) if s.top.is_none() && same_section(&s.rings, &s.grid, &rings, tol) => s.to = w[1],
            last => {
                // An outline that goes on from the band below stays that very outline: read twice, it
                // would be off by a hair and leave a step of micrometres between the bands.
                let below = last.map_or(&[][..], |s| s.top.as_deref().unwrap_or(&s.rings));
                let rings: Vec<Vec<P2>> = rings.into_iter().map(|ring| going_on(below, ring, tol)).collect();
                count += loop_sides(&rings, tol);
                if count > MAX_SIDES {
                    return None;
                }
                let grid = SideGrid::new(&rings, tol);
                sections.push(Section { from: w[0], to: w[1], rings, top: None, grid });
            }
        }
    }
    Some(sections)
}

/// A mesh's sections, and what else reading its walls takes.
struct Ground {
    low: Vec3,
    size: Vec3,
    tol: f64,
    walls: Vec<[Vec3; 3]>,
    leaning: sides::Leaning,
    sections: Vec<Section>,
}

impl Ground {
    /// With the walls `slopes` between layers of their own.
    fn of(mesh: &Mesh, reads: Reads, slopes: &[tapers::Slope], budget: &Budget) -> Option<Self> {
        let with_sides = reads >= Reads::Cuts;
        let bounds = mesh.bounds()?;
        if mesh.triangles.len() > MAX_FACETS || !in_one_piece(mesh) {
            return None;
        }
        let size = bounds.size().map(snap_mm);
        let tol = (size.iter().copied().fold(0.0, f64::max) * REL_TOLERANCE).max(MIN_TOLERANCE);
        let slack = SLACK * tol;
        if with_sides && mesh.triangles.len() > sides::MAX_FACETS {
            return None;
        }
        // The nearly flat facets at the crown of a cross bore are no level.
        let making = with_sides.then(|| sides::level_facets(mesh, slack));
        let (levels, walls) = split(mesh, bounds.min, size[2], slack, making.as_deref())?;
        let leaning = if with_sides { sides::Leaning::of(&walls, slack) } else { sides::Leaning::default() };
        let mut levels = if with_sides { sides::with_hidden(mesh, bounds.min, &levels, &leaning, tol) } else { levels };
        for h in slopes.iter().flat_map(|s| &s.rims) {
            if !levels.iter().any(|level| (level - h).abs() <= slack) {
                levels.push(snap_mm(*h));
            }
        }
        levels.sort_by(f64::total_cmp);
        if levels.len() > MAX_LEVELS {
            return None;
        }

        let sections = sections_of(mesh, bounds.min, &levels, slopes, with_sides.then_some(&leaning), tol, budget)?;
        Some(Self { low: bounds.min, size, tol, walls, leaning, sections })
    }
}

/// [`recognize_layers`] from the sections in `ground`, with `apart_too` also where several cuts run into
/// one another; what it cannot read is left in `unread`.
fn read_layers(mesh: &Mesh, reads: Reads, ground: &Ground, apart_too: bool, unread: &mut Unread, budget: &Budget) -> Option<Layered> {
    let (with_sides, with_rims) = (reads >= Reads::Cuts, reads == Reads::Rims);
    let Ground { low, size, tol, walls, leaning, sections } = ground;
    let (low, size, tol) = (*low, *size, *tol);
    let slack = SLACK * tol;
    // How far `p` lies inside the curve of the wall it is on; `None` where it is on no wall.
    let depth = |p: Vec3| {
        sections.iter().filter(|s| s.holds(p[2], slack)).filter_map(|s| s.grid.depth([p[0], p[1]], s.share(p[2]))).min_by(f64::total_cmp)
    };
    // What the facets leave out of the curved walls, at most.
    let mut bows = Vec::new();
    let mut aside = Vec::new();
    // The first facets of a round hardly leave the wall it begins at.
    let mut leaning_walls = Vec::new();
    let mut bow = |t: &[Vec3; 3], deep: f64| bows.push(sides::Bow { span: sides::heights_of(t), volume: deep * area(t) });
    let upright = |t: &[Vec3; 3]| sides::unit_normal(t).is_some_and(|n| n[2].abs() <= sides::MIN_LEAN);
    for t in walls {
        let middle = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        let deepest = t.iter().try_fold(0.0_f64, |deepest, p| Some(deepest.max(depth(*p)?)));
        // A slope's middle may happen to lie on the edge of a layer: its sides tell it from a wall.
        let deepest = deepest.filter(|_| {
            !with_sides || sides::samples(t)[3..6].iter().all(|p| depth(*p).is_some() || off_walls(sections, *p, slack) <= MAX_BOW)
        });
        match (deepest, depth(middle)) {
            (Some(corners), Some(middle)) => {
                bow(t, corners.max(middle));
                if !upright(t) {
                    leaning_walls.push(*t);
                }
            }
            // A chord of a round wall too short to be read as an arc.
            (Some(_), None) if with_sides && off_walls(sections, middle, slack) <= MAX_BOW => {
                bow(t, MAX_BOW);
                if !upright(t) {
                    leaning_walls.push(*t);
                }
            }
            // Its corners lie on the arc at other places than the section's.
            _ if with_rims && upright(t) && sides::samples(t).iter().all(|p| off_walls(sections, *p, slack) <= MAX_BOW) => {
                bow(t, MAX_BOW);
            }
            _ if with_sides => aside.push(*t),
            _ => return None,
        }
    }
    // The polygons as meshed must hold the mesh's volume within what the slack and the chords leave
    // over its surface; the written design (arcs and circles for them) within the usual gate.
    let meshed: f64 = sections.iter().map(Section::volume).sum();
    let surface: f64 = mesh.triangles.iter().map(area).sum();
    let measured = mesh.volume();
    let bowed: f64 = bows.iter().map(|b| b.volume).sum();
    let mut rims = Vec::new();
    let mut cut = if with_sides {
        let layers: Vec<sides::Layer> = sections.iter().map(Section::layer).collect();
        let around = with_rims.then_some(&leaning_walls[..]);
        let Some(cut) = sides::read(&aside, around, &layers, apart_too, &mut unread.slopes, tol, budget) else {
            unread.cuts = true;
            unread.tips = sides::tips(&aside, &leaning_walls, tol);
            return None;
        };
        if !cut.agree(mesh, low, &layers, leaning, &bows, tol) {
            return None;
        }
        rims = cut.blends(&layers, tol)?;
        cut
    } else {
        sides::Sides::default()
    };
    if (meshed - cut.volume - measured).abs() > slack * surface + bowed + cut.bowed {
        return None;
    }
    let mut bands: Vec<Band> = Vec::with_capacity(sections.len());
    // Until all corners are settled, a layer's section at its end is a band of its own after it.
    let mut ruled = Vec::new();
    for Section { from, to, rings, top, .. } in sections {
        let (from, to, mut rings, top) = (*from, *to, rings.clone(), top.clone());
        if top.is_none() {
            cut.free_sides(&mut rings, from, to, slack);
        }
        let next = band(from, to, rings, bands.last(), tol);
        bands.push(next);
        if let Some(top) = top {
            ruled.push(bands.len() - 1);
            let next = band(to, to, top, bands.last(), tol);
            bands.push(next);
        }
    }
    let (holes, centres) = settle_openings(&mut bands, tol);
    let mut sides = cut.written(&centres, tol);
    let known = sides::align(&mut bands, &mut sides, slack);
    shared::walls(&mut bands, known, slack);
    shared::halves(&mut bands, slack);
    let bands = tapers::settle(bands, &ruled, slack)?;
    let spec = StackSpec { size, bands, holes, sides };
    for p in rims.iter_mut().flat_map(|rim| rim.sides.iter_mut().flatten()) {
        *p = [0, 1, 2].map(|k| p[k] + low[k]);
    }
    Some(Layered { spec, offset: low.map(snap_mm), rims }).filter(|found| found.holds(measured))
}

/// Reads the openings of `bands`: the holes through all of them, and the centres of all round ones.
fn settle_openings(bands: &mut [Band], tol: f64) -> (Vec<HoleSpec>, Vec<P2>) {
    // A round opening in every band is a hole through the part; in only some it stays an opening
    // of its bands, with its two half circles.
    let holes = through_holes(bands);
    for b in bands.iter_mut() {
        for k in 0..b.cutouts.len() {
            let shape = whole_circle(arc_sides(&b.cutouts[k], tol), SLACK * tol);
            b.cutouts[k] = shape.corners;
            b.arcs.push(shape.arcs);
        }
    }
    let openings = bands.iter().flat_map(|b| b.cutouts.iter().zip(b.arcs.iter().skip(1 + b.islands.len())));
    let round = openings.filter(|(corners, _)| corners.len() == 2).filter_map(|(_, arcs)| arcs[0].map(|a| a.centre));
    let centres = round.chain(holes.iter().map(|h| [h.x, h.y])).collect();
    (holes, centres)
}

/// How far `p` lies from the nearest wall of the bands at its height.
fn off_walls(sections: &[Section], p: Vec3, slack: f64) -> f64 {
    let q = [p[0], p[1]];
    let off = |s: &Section| {
        if s.top.is_some() {
            return tapers::off_sides(&s.grid.sides, q, s.share(p[2]));
        }
        let sides = s.rings.iter().flat_map(|r| (0..r.len()).map(|i| segment_distance(q, r[i], r[(i + 1) % r.len()])));
        sides.fold(f64::INFINITY, f64::min)
    };
    sections.iter().filter(|s| s.holds(p[2], slack)).map(off).fold(f64::INFINITY, f64::min)
}

/// Whether every facet hangs together with every other by shared corners. Several bodies are
/// several parts ([`crate::bodies`]), not islands of one.
fn in_one_piece(mesh: &Mesh) -> bool {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut ids: HashMap<Corner, usize> = HashMap::new();
    let mut up: Vec<usize> = Vec::new();
    let mut pieces = 0_usize;
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|p| {
            let next = up.len();
            let id = *ids.entry(corner_of(p)).or_insert(next);
            if id == next {
                up.push(next);
                pieces += 1;
            }
            id
        });
        for (i, j) in [(a, b), (b, c)] {
            let (i, j) = (root(&mut up, i), root(&mut up, j));
            if i != j {
                up[i] = j;
                pieces -= 1;
            }
        }
    }
    pieces == 1
}

/// A corner's exact coordinates, to compare and sort by.
type Corner = [u64; 3];

/// The most boundary edges [`mended`] closes, and the most one hole of them may have.
const MAX_OPEN_EDGES: usize = 64;
const MAX_HOLE_EDGES: usize = 8;

/// `mesh` where it is closed — each edge runs as often one way as the other — or can be closed by
/// taking out pairs of facets lying back to back and filling holes of a few edges, as some exports
/// leave them where they turned a facet over; `None` otherwise. Unlike the topology gate this
/// takes a part that touches itself along an edge. With it, how many facets were filled in. A filled facet proves nothing by itself: the
/// reader checks it like any other.
pub(crate) fn mended(mesh: &Mesh) -> Option<(Cow<'_, Mesh>, usize)> {
    if mesh.triangles.is_empty() || mesh.triangles.len() > MAX_FACETS {
        return None;
    }
    let open = open_edges(&mesh.triangles)?;
    if open.is_empty() {
        return Some((Cow::Borrowed(mesh), 0));
    }
    let mut triangles = without_back_to_back(&mesh.triangles);
    let kept = triangles.len();
    // The edges a hole's missing facets had: against the open ones.
    let mut missing = open_edges(&triangles)?;
    while let Some((from, mut at)) = missing.pop() {
        let mut hole = vec![from, at];
        while at != from {
            let k = missing.iter().position(|e| e.0 == at)?;
            at = missing.swap_remove(k).1;
            if at != from {
                hole.push(at);
            }
            if hole.len() > MAX_HOLE_EDGES {
                return None;
            }
        }
        let point = |c: Corner| c.map(f64::from_bits);
        for w in hole[1..].windows(2) {
            triangles.push([point(hole[0]), point(w[0]), point(w[1])]);
        }
    }
    let filled = triangles.len() - kept;
    Some((Cow::Owned(Mesh::new(triangles)), filled))
}

/// `p` as a [`Corner`]; `+ 0.0` makes a negative zero a positive one.
fn corner_of(p: Vec3) -> Corner {
    p.map(|c| (c + 0.0).to_bits())
}

/// The edges facets are missing along, directed as the missing facets run them; `None` when they
/// are more than [`MAX_OPEN_EDGES`].
fn open_edges(triangles: &[[Vec3; 3]]) -> Option<Vec<(Corner, Corner)>> {
    let mut edges: Vec<(Corner, Corner, i32)> = Vec::with_capacity(3 * triangles.len());
    for t in triangles {
        for i in 0..3 {
            let (a, b) = (corner_of(t[i]), corner_of(t[(i + 1) % 3]));
            match a.cmp(&b) {
                Ordering::Less => edges.push((a, b, 1)),
                Ordering::Greater => edges.push((b, a, -1)),
                Ordering::Equal => {}
            }
        }
    }
    edges.sort_unstable();
    let mut open = Vec::new();
    for same in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (a, b, _) = same[0];
        let net: i32 = same.iter().map(|e| e.2).sum();
        for _ in 0..net.unsigned_abs() {
            open.push(if net > 0 { (b, a) } else { (a, b) });
        }
        if open.len() > MAX_OPEN_EDGES {
            return None;
        }
    }
    Some(open)
}

/// `triangles` without the pairs of facets with the same corners facing opposite ways.
fn without_back_to_back(triangles: &[[Vec3; 3]]) -> Vec<[Vec3; 3]> {
    // Each facet by its sorted corners, and whether sorting them turned it over.
    let mut order: Vec<([Corner; 3], bool, usize)> = triangles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let c = t.map(corner_of);
            let mut sorted = c;
            sorted.sort_unstable();
            let turned = !(0..3).any(|k| [c[k], c[(k + 1) % 3], c[(k + 2) % 3]] == sorted);
            (sorted, turned, i)
        })
        .collect();
    order.sort_unstable();
    let mut keep = vec![true; triangles.len()];
    for same in order.chunk_by(|a, b| a.0 == b.0) {
        let split = same.partition_point(|f| !f.1);
        for (a, b) in same[..split].iter().zip(&same[split..]) {
            keep[a.2] = false;
            keep[b.2] = false;
        }
    }
    triangles.iter().zip(keep).filter_map(|(t, keep)| keep.then_some(*t)).collect()
}

/// The levels of the flat facets, from 0 to `height`, and every other facet, corners relative
/// to `corner`. `None` where there are too many levels or none at the part's ends. With `making`, only
/// the facets marked there make levels; the other flat ones lie in one of those or belong to a wall.
fn split(mesh: &Mesh, corner: Vec3, height: f64, slack: f64, making: Option<&[bool]>) -> Option<(Vec<f64>, Vec<[Vec3; 3]>)> {
    let mut flat: Vec<(f64, f64)> = Vec::new();
    let mut walls = Vec::new();
    let mut nearly = Vec::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        let t = t.map(|p| sub(p, corner));
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = length(n);
        let (lo, hi) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
        if len > 0.0 && n[2].abs() > 0.5 * len && hi - lo <= slack {
            if making.is_none_or(|making| making[i]) {
                flat.push((f64::midpoint(lo, hi), len));
            } else {
                nearly.push(t);
            }
        } else {
            walls.push(t);
        }
    }
    flat.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Heights within the slack are one level, at the height most of its area has.
    let mut levels: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < flat.len() {
        let end = i + flat[i..].partition_point(|f| f.0 - flat[i].0 <= slack);
        levels.push(flat[i..end].iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0);
        if levels.len() > MAX_LEVELS {
            return None;
        }
        i = end;
    }
    walls.extend(nearly.into_iter().filter(|t| !levels.iter().any(|level| t.iter().all(|p| (p[2] - level).abs() <= slack))));
    let (first, last) = (*levels.first()?, *levels.last()?);
    if levels.len() < 2 || first > slack || last < height - slack {
        return None;
    }
    let n = levels.len();
    levels[0] = 0.0;
    levels[n - 1] = height;
    Some((levels.into_iter().map(snap_mm).collect(), walls))
}

/// The section between the levels `from` and `to`: its rings with the material on their left,
/// read next to either level, where the rim's own corners are, or in the middle; the reading with
/// the fewest sides counts.
fn band_section(mesh: &Mesh, corner: Vec3, from: f64, to: f64, tol: f64) -> Option<Vec<Vec<P2>>> {
    let near = tol.min((to - from) / 8.0);
    let mut best: Option<(usize, Vec<Vec<P2>>)> = None;
    // An odd share of the height, so the middle misses a row of corners halfway up.
    for h in [from + near, to - near, from + (to - from) * 0.487] {
        let Some(rings) = band_loops(mesh, corner, h, tol) else { continue };
        let sides = loop_sides(&rings, tol);
        if best.as_ref().is_none_or(|(n, _)| sides < *n) {
            best = Some((sides, rings));
        }
    }
    best.map(|(_, rings)| rings)
}

/// The section at the height `h` as clean rings.
fn band_loops(mesh: &Mesh, corner: Vec3, h: f64, tol: f64) -> Option<Vec<Vec<P2>>> {
    section(mesh, corner, h).and_then(|loops| cleaned(loops, tol))
}

/// How many sides `rings` have with their arcs read.
fn loop_sides(rings: &[Vec<P2>], tol: f64) -> usize {
    rings.iter().map(|r| arc_sides(r, tol).corners.len()).sum()
}

/// Where `mesh` crosses the height `h`, corners relative to `corner`: closed loops with the material
/// on their left. Walls lying back to back cancel out, and where loops touch at a corner each keeps
/// to its own material. `None` where a loop does not close.
fn section(mesh: &Mesh, corner: Vec3, h: f64) -> Option<Vec<Vec<P2>>> {
    // Both facets at an edge cross it at the same point to the last bit.
    let crossing = |p: Vec3, q: Vec3| {
        let (p, q) = if corner_of(p) <= corner_of(q) { (p, q) } else { (q, p) };
        let s = (h - p[2]) / (q[2] - p[2]);
        [p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]
    };
    let key = |p: P2| p.map(|c| (c + 0.0).to_bits());
    let mut pieces: Vec<([u64; 2], [u64; 2])> = Vec::new();
    for t in &mesh.triangles {
        let t = t.map(|p| sub(p, corner));
        // Up over one edge and down over another; seen from above, the material of a facet
        // running counter-clockwise lies to the left of the way from the second to the first.
        let (mut up, mut down) = (None, None);
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            match (p[2] > h, q[2] > h) {
                (false, true) => up = Some(crossing(p, q)),
                (true, false) => down = Some(crossing(p, q)),
                _ => {}
            }
        }
        if let (Some(up), Some(down)) = (up, down)
            && key(up) != key(down)
        {
            pieces.push((key(down), key(up)));
        }
    }
    pieces.sort_unstable();
    let mut out: BTreeMap<[u64; 2], Vec<P2>> = BTreeMap::new();
    for same in pieces.chunk_by(|a, b| a == b) {
        let (a, b) = same[0];
        let back = pieces.partition_point(|p| *p <= (b, a)) - pieces.partition_point(|p| *p < (b, a));
        for _ in back..same.len() {
            out.entry(a).or_default().push(b.map(f64::from_bits));
        }
    }
    let mut loops = Vec::new();
    // Each corner in turn starts the loops still left there, so the work grows with the sides only.
    let starts: Vec<[u64; 2]> = out.keys().copied().collect();
    let mut starts = starts.into_iter().peekable();
    while let Some(&start) = starts.peek() {
        let Some(mut at) = out.get_mut(&start)?.pop() else {
            starts.next();
            continue;
        };
        let mut ring = vec![start.map(f64::from_bits)];
        while key(at) != start {
            let from = ring[ring.len() - 1];
            ring.push(at);
            let ends = out.get_mut(&key(at))?;
            // The sharpest turn to the left stays with the same material.
            let k = (0..ends.len()).max_by(|&i, &j| angle(from, at, ends[i]).total_cmp(&angle(from, at, ends[j])))?;
            at = ends.swap_remove(k);
        }
        loops.push(ring);
    }
    Some(loops)
}

/// `loops` without their needless corners and without the loops too small to be more than noise.
fn cleaned(loops: Vec<Vec<P2>>, tol: f64) -> Option<Vec<Vec<P2>>> {
    let mut rings: Vec<Vec<P2>> = Vec::with_capacity(loops.len());
    for mut ring in loops {
        // Next to a level the facets of one corner cross it a hair apart.
        ring.dedup_by(|a, b| distance(*a, *b) <= tol / 2.0);
        while ring.len() > 1 && distance(ring[0], ring[ring.len() - 1]) <= tol / 2.0 {
            ring.pop();
        }
        let around: f64 = (0..ring.len()).map(|i| distance(ring[i], ring[(i + 1) % ring.len()])).sum();
        let ring = drop_collinear(&ring, tol / 2.0);
        if ring.len() > MAX_CORNERS {
            return None;
        }
        if ring.len() >= 3 && area2(&ring).abs() > tol * around {
            rings.push(ring);
        }
    }
    (!rings.is_empty() && rings.len() <= MAX_LOOPS).then_some(rings)
}

/// The outline of `below` that `ring` is, or `ring` when it is none of them.
fn going_on(below: &[Vec<P2>], ring: Vec<P2>, tol: f64) -> Vec<P2> {
    let extent = |ring: &[P2]| {
        ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |e, p| {
            [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])]
        })
    };
    let here = extent(&ring);
    let ring = [ring];
    let same = below.iter().find(|b| {
        // Only the outline at the same place is worth the closer look.
        let near = extent(b).iter().zip(&here).all(|(p, q)| (p - q).abs() <= MAX_BOW + SLACK * tol);
        let b = std::slice::from_ref(*b);
        near && same_section(b, &SideGrid::new(b, tol), &ring, tol)
    });
    let [ring] = ring;
    same.cloned().unwrap_or(ring)
}

/// Whether the section `b` is `a` (whose sides are `grid`) again: as many loops, and each one's
/// corners on the other's sides.
fn same_section(a: &[Vec<P2>], grid: &SideGrid, b: &[Vec<P2>], tol: f64) -> bool {
    let sizes = |r: &[Vec<P2>]| {
        let mut sizes: Vec<f64> = r.iter().map(|r| area2(r) / 2.0).collect();
        sizes.sort_by(f64::total_cmp);
        sizes
    };
    let (sizes_a, sizes_b) = (sizes(a), sizes(b));
    // Loops of one section never cross, so the same corners in as many loops of about the same
    // size are the same loops.
    a.len() == b.len()
        && sizes_a.iter().zip(&sizes_b).all(|(a, b)| (a - b).abs() <= SAME_AREA * a.abs().max(b.abs()))
        && b.iter().flatten().all(|p| grid.depth(*p, 0.0).is_some())
        && {
            let grid = SideGrid::new(b, tol);
            a.iter().flatten().all(|p| grid.depth(*p, 0.0).is_some())
        }
}

/// The area of the facet `t`.
fn area(t: &[Vec3; 3]) -> f64 {
    length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0
}

/// The band from `from` to `to` with the section `rings`: its largest outline first, the others
/// its islands, the round openings its holes. The other openings stay as meshed: their arcs
/// are read once the holes through the whole part are known.
fn band(from: f64, to: f64, rings: Vec<Vec<P2>>, below: Option<&Band>, tol: f64) -> Band {
    let (mut outer, openings): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
    outer.sort_by(|a, b| area2(b).total_cmp(&area2(a)));
    let mut outlines = Vec::with_capacity(outer.len());
    let mut arcs = Vec::with_capacity(outer.len());
    for ring in &outer {
        let shape = whole_circle(arc_sides(ring, tol), SLACK * tol);
        let under = below.into_iter().flat_map(|b| {
            std::iter::once(&b.outline).chain(&b.islands).zip(&b.arcs).map(|(corners, arcs)| (corners.as_slice(), arcs.as_slice()))
        });
        let (corners, sides) =
            shared::going_on(under, ring, &shape.corners, &shape.arcs, SLACK * tol).unwrap_or((shape.corners, shape.arcs));
        outlines.push(corners);
        arcs.push(sides);
    }
    let mut holes = Vec::new();
    let mut cutouts = Vec::new();
    for mut ring in openings {
        ring.reverse();
        match crate::plate::round_opening(&ring, tol) {
            Some((centre, r)) => holes.push(HoleGeom { centre, r, ring }),
            None => cutouts.push(ring),
        }
    }
    let outline = if outlines.is_empty() { Vec::new() } else { outlines.remove(0) };
    Band { outline, cutouts, holes, from, to, chamfer: None, islands: outlines, arcs, top: None }
}

/// A loop with each run of short sides on one circle as one arc side.
struct Shape {
    /// The corners left, rounded to micrometres.
    corners: Vec<P2>,
    /// Per side from corner `i` to `i + 1` its arc, `None` for a straight one.
    arcs: Vec<Option<ArcSide>>,
    /// The meshed ring's sides, each with the arc it is a chord of.
    chords: Vec<(P2, P2, Option<ArcSide>)>,
}

/// A loop's corners and, per side from corner `i` to `i + 1`, its arc; `None` for a straight one.
pub(crate) type ArcLoop = (Vec<P2>, Vec<Option<ArcSide>>);

/// The corners and sides of `ring` (counter-clockwise) with each run of short sides on one circle as an arc
/// side; `None` when it has none. A regular polygon of up to fifteen sides has none.
pub(crate) fn arc_loop(ring: &[P2], tol: f64) -> Option<ArcLoop> {
    if ring.len() < MIN_ARC_SIDES + 1 || ring.len() > MAX_CORNERS {
        return None;
    }
    let Shape { mut corners, mut arcs, chords } = whole_circle(arc_sides(ring, tol), SLACK * tol);
    // The roundest circle every corner in `on` lies on: a drawn one's own values, read from corners
    // rounded to micrometres, are a little off, the more the less of it there is.
    let roundest = |centre: P2, r: f64, on: &[P2]| {
        [1e2, 1e3].into_iter().find_map(|steps| {
            let round = |v: f64| (v * steps).round() / steps;
            let (c, r) = (centre.map(round), round(r));
            on.iter().all(|&p| (distance(p, c) - r).abs() <= tol).then_some((c, r))
        })
    };
    if let [Some(a), Some(b)] = arcs[..]
        && a == b
    {
        if let Some((c, r)) = fit_circle(ring).and_then(|(c, r)| roundest(c, r, ring)) {
            corners = vec![[c[0] - r, c[1]], [c[0] + r, c[1]]].into_iter().map(|p: P2| p.map(snap_mm)).collect();
            arcs = vec![Some(ArcSide { centre: c, r, cw: false }); 2];
        }
        return Some((corners, arcs));
    }
    let n = corners.len();
    for (i, side) in arcs.iter_mut().enumerate() {
        let Some(arc) = side else { continue };
        let mut on = vec![corners[i], corners[(i + 1) % n]];
        on.extend(chords.iter().filter(|c| c.2 == Some(*arc)).flat_map(|c| [c.0, c.1]));
        if let Some((centre, r)) = roundest(arc.centre, arc.r, &on) {
            (arc.centre, arc.r) = (centre, r);
        }
    }
    if arcs.iter().all(Option::is_none) {
        return None;
    }
    meet_arcs(&mut corners, &arcs, tol);
    Some((corners, arcs))
}

/// Puts each corner between an arc and a straight side where the two meet: read apart they miss it by up to
/// the tolerance, and SolidCraft's solver would pull the corners two cuts share to two places.
/// A side along an axis keeps its line; a corner that had to go far stays.
pub(crate) fn meet_arcs(corners: &mut [P2], arcs: &[Option<ArcSide>], tol: f64) {
    let n = corners.len();
    for i in 0..n {
        let before = (i + n - 1) % n;
        let (arc, far) = match (arcs[before], arcs[i]) {
            (Some(arc), None) => (arc, corners[(i + 1) % n]),
            (None, Some(arc)) => (arc, corners[before]),
            _ => continue,
        };
        let (p, c) = (corners[i], arc.centre);
        let level = (0..2).find(|&k| (p[k] - far[k]).abs() <= 1e-9);
        let met = if let Some(k) = level {
            let across = p[k] - c[k];
            let along = (arc.r * arc.r - across * across).max(0.0).sqrt().copysign(p[1 - k] - c[1 - k]);
            let mut met = p;
            met[1 - k] = c[1 - k] + along;
            met
        } else {
            let by = arc.r / distance(p, c);
            [0, 1].map(|k| c[k] + (p[k] - c[k]) * by)
        };
        if distance(met, p) <= SLACK * tol {
            corners[i] = met;
        }
    }
}

/// Reads `ring`'s arcs. An exact mesh is read within the tolerance, or an arc would take in the
/// short straight side next to it and change its radius for that; where that breaks arcs up,
/// their corners lie off by noise and the wider slack reads them.
fn arc_sides(ring: &[P2], tol: f64) -> Shape {
    let seen = ring;
    let ring = &clipped::restore(ring, tol)[..];
    let mut shape = arc_sides_near(ring, tol);
    // The mesh has the clipped corners. The sides come round the ring in its order.
    let n = ring.len();
    if ring != seen
        && let Some(start) = shape.chords.first().and_then(|(a, ..)| ring.iter().position(|q| distance(*q, *a) <= 0.0))
    {
        for (k, (a, b, _)) in shape.chords.iter_mut().enumerate() {
            (*a, *b) = (seen[(start + k) % n], seen[(start + k + 1) % n]);
        }
    }
    shape
}

/// [`arc_sides`] of a ring whose arcs reach their ends.
fn arc_sides_near(ring: &[P2], tol: f64) -> Shape {
    let wide = arc_sides_within(ring, tol, SLACK * tol);
    let arcs = |shape: &Shape| shape.arcs.iter().flatten().count();
    if arcs(&wide) == 0 {
        return wide;
    }
    let close = arc_sides_within(ring, tol, tol);
    // The same arcs, with at most one straight side more next to each.
    if arcs(&close) == arcs(&wide) && close.corners.len() <= wide.corners.len() + arcs(&wide) { close } else { wide }
}

/// Reads `ring`'s arcs with its corners off them by at most `slack`. They run through their first
/// and last corner, so the loop stays closed.
fn arc_sides_within(ring: &[P2], tol: f64, slack: f64) -> Shape {
    let n = ring.len();
    // Start where no arc runs through: at the sharpest corner, on a smooth ring at its first.
    let start = (0..n)
        .filter(|&i| turn(ring, i).abs() > MAX_ARC_STEP)
        .max_by(|&i, &j| turn(ring, i).abs().total_cmp(&turn(ring, j).abs()).then(j.cmp(&i)))
        .unwrap_or_else(|| longest_side_end(ring));
    let at = |i: usize| ring[(start + i) % n];
    let work = std::cell::Cell::new(0);
    // The arc from corner `i` on that takes the most sides, and the corner it ends at.
    let longest = |i: usize| {
        let (mut best, mut misses) = (None, 0);
        for j in i + MIN_ARC_SIDES..=n {
            work.set(work.get() + j - i);
            if work.get() > MAX_ARC_WORK {
                break;
            }
            let run: Vec<P2> = (i..=j).map(at).collect();
            // The first few sides of a finely meshed arc are nearly straight yet: it may grow clear.
            if run.iter().all(|p| segment_distance(*p, run[0], at(j)) <= slack) {
                if j - i >= MAX_STRAIGHT_START {
                    break;
                }
                continue;
            }
            match arc_through(&run, slack) {
                Some(found) => {
                    misses = 0;
                    if found.even {
                        best = Some((found, j));
                    }
                }
                // Among a few short sides a corner a hair off still turns the circle's centre far.
                None if misses < MAX_ARC_MISSES => misses += 1,
                None => break,
            }
        }
        best
    };
    let mut corners = Vec::new();
    let mut arcs = Vec::new();
    let mut chords = Vec::with_capacity(n);
    // Per side the corners of `ring`, counted from `start`, it runs between.
    let mut runs = Vec::new();
    let mut i = 0;
    while i < n {
        corners.push(at(i).map(snap_mm));
        let (mut arc, mut end) = longest(i).map_or((None, i + 1), |(arc, end)| (Some(arc), end));
        if let Some(whole) = arc.as_ref().filter(|a| a.turn > MAX_ARC_TURN) {
            let middle = i + whole.middle;
            let half = |from: usize, to: usize| arc_through(&(from..=to).map(at).collect::<Vec<_>>(), slack);
            if let (Some(first), Some(second)) = (half(i, middle), half(middle, end)) {
                corners.push(at(middle).map(snap_mm));
                arcs.extend([Some(first.side), Some(second.side)]);
                runs.extend([(i, middle), (middle, end)]);
                chords.extend((i..middle).map(|k| (at(k), at(k + 1), Some(first.side))));
                chords.extend((middle..end).map(|k| (at(k), at(k + 1), Some(second.side))));
                i = end;
                continue;
            }
            (arc, end) = (None, i + 1);
        }
        let arc = arc.map(|a| a.side);
        // A straight wall with corners a hair off it, as exporters leave them, is one side; it ends
        // where an arc begins, even when the arc's first side is still as good as straight.
        while arc.is_none()
            && end < n
            && longest(end).is_none()
            && (i + 1..=end).all(|k| segment_distance(at(k), at(i), at(end + 1)) <= slack)
        {
            end += 1;
        }
        arcs.push(arc);
        runs.push((i, end));
        chords.extend((i..end).map(|k| (at(k), at(k + 1), arc)));
        i = end;
    }
    let read: Vec<Vec<P2>> = runs.iter().map(|&(from, to)| (from..=to).map(at).collect()).collect();
    let settled = tangent::settle(&mut corners, &mut arcs, &read, tol);
    if tangent::join(&mut corners, &mut arcs, SLACK * tol) || settled {
        // The run's sides are chords of the arc as it is written.
        for (&(from, to), arc) in runs.iter().zip(&arcs) {
            for chord in &mut chords[from..to] {
                chord.2 = *arc;
            }
        }
    }
    // A loop of one arc and one side is a segment; a lone arc is none.
    if corners.len() < 2 || (corners.len() == 2 && arcs.iter().flatten().count() == 0) {
        corners = ring.iter().map(|p| p.map(snap_mm)).collect();
        arcs = vec![None; n];
        for chord in &mut chords {
            chord.2 = None;
        }
    }
    Shape { corners, arcs, chords }
}

/// `shape`, where it is a circle in two arcs, with both round the very same centre: read each from its
/// own corners the centres are a fraction of a micrometre apart, and a cone cut round one of
/// them would meet two cylinders in place of one.
fn whole_circle(shape: Shape, slack: f64) -> Shape {
    let [Some(a), Some(b)] = shape.arcs[..] else { return shape };
    if a.cw || b.cw || distance(a.centre, b.centre) > slack || (a.r - b.r).abs() > slack {
        return shape;
    }
    let centre = [0, 1].map(|k| snap_mm(f64::midpoint(a.centre[k], b.centre[k])));
    let r = snap_mm(f64::midpoint(a.r, b.r));
    let side = Some(ArcSide { centre, r, cw: false });
    Shape { corners: vec![[centre[0] - r, centre[1]], [centre[0] + r, centre[1]]], arcs: vec![side, side], chords: shape.chords }
}

/// Where the ring's longest side ends.
fn longest_side_end(ring: &[P2]) -> usize {
    let n = ring.len();
    let side = |i: usize| distance(ring[i], ring[(i + 1) % n]);
    (0..n).max_by(|&i, &j| side(i).total_cmp(&side(j)).then(j.cmp(&i))).map_or(0, |i| (i + 1) % n)
}

/// How far the ring turns at corner `i`.
fn turn(ring: &[P2], i: usize) -> f64 {
    let n = ring.len();
    angle(ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n])
}

/// The turn from `a`→`b` to `b`→`c`.
fn angle(a: P2, b: P2, c: P2) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// An arc read from a run of corners.
struct ArcRun {
    side: ArcSide,
    /// Whether it has no single long side: that is a straight side whose ends happen to lie on
    /// the circle.
    even: bool,
    /// How far it turns, unsigned.
    turn: f64,
    /// The index of the corner nearest to half that turn.
    middle: usize,
}

/// The arc through the first and last corner of `run` that all of them lie on. A corner may lie off it by `slack`, and by as much again where the sides next to it leave
/// room: a section cuts the facets' diagonals too, inside the curve.
fn arc_through(run: &[P2], slack: f64) -> Option<ArcRun> {
    let (a, b) = (run[0], run[run.len() - 1]);
    let chord = distance(a, b);
    let (centre, r) = if chord <= slack {
        // All the way round.
        fit_circle(&run[1..])?
    } else {
        let m = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let (along, across) = ([(b[0] - a[0]) / chord, (b[1] - a[1]) / chord], [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord]);
        let h = chord / 2.0;
        // A point (x, y) off the chord's middle lies on the circle centred at height c when
        // x² + y² − h² = 2 c y: least squares for c.
        let (mut top, mut bottom) = (0.0, 0.0);
        for p in &run[1..run.len() - 1] {
            let d = [p[0] - m[0], p[1] - m[1]];
            let (x, y) = (d[0] * along[0] + d[1] * along[1], d[0] * across[0] + d[1] * across[1]);
            top += y * (x * x + y * y - h * h);
            bottom += 2.0 * y * y;
        }
        if bottom <= MIN_TOLERANCE * MIN_TOLERANCE {
            return None;
        }
        let c = top / bottom;
        ([m[0] + c * across[0], m[1] + c * across[1]], c.hypot(h))
    };
    let mut cw = None;
    let mut steps = Vec::with_capacity(run.len());
    for w in run.windows(2) {
        let (p, q) = ([w[0][0] - centre[0], w[0][1] - centre[1]], [w[1][0] - centre[0], w[1][1] - centre[1]]);
        let step = (p[0] * q[1] - p[1] * q[0]).atan2(p[0] * q[0] + p[1] * q[1]);
        if *cw.get_or_insert(step < 0.0) != (step < 0.0) || step.abs() > MAX_ARC_STEP {
            return None;
        }
        steps.push(step.abs());
    }
    let last = steps.len() - 1;
    let on = run.iter().enumerate().all(|(i, p)| {
        let facet = steps[i.saturating_sub(1)] + steps[i.min(last)];
        let room = (r * (1.0 - (facet / 2.0).cos())).min(slack);
        (distance(*p, centre) - r).abs() <= slack + room
    });
    let turn: f64 = steps.iter().sum();
    let mut turned = 0.0;
    let middle = steps
        .iter()
        .take_while(|step| {
            turned += **step;
            turned - **step / 2.0 <= turn / 2.0
        })
        .count();
    steps.sort_by(f64::total_cmp);
    let even = steps[last] <= MAX_STEP_RATIO * steps[last - 1];
    on.then_some(ArcRun { side: ArcSide { centre, r, cw: cw? }, even, turn, middle })
}

fn distance(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The sides of a section in square cells, to ask for a point's nearest ones only.
struct SideGrid {
    lo: P2,
    cell: f64,
    columns: usize,
    rows: usize,
    /// Each side at the layer's start and end.
    sides: Vec<[(P2, P2, Option<ArcSide>); 2]>,
    /// Per cell the sides that reach it, by index.
    cells: Vec<Vec<usize>>,
    reach: f64,
}

impl SideGrid {
    fn new(rings: &[Vec<P2>], tol: f64) -> Self {
        Self::of(rings.iter().flat_map(|r| arc_sides(r, tol).chords).map(|side| [side, side]).collect(), tol)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // cell counts, bounded below
    fn of(sides: Vec<[(P2, P2, Option<ArcSide>); 2]>, tol: f64) -> Self {
        let reach = SLACK * tol;
        // A curved side's box holds the facets inside it too.
        let spans: Vec<(P2, P2)> = sides
            .iter()
            .map(|[(a, b, arc), (c, d, other)]| {
                let more = reach + arc.iter().chain(other).map(|arc| max_bow(arc.r)).fold(0.0, f64::max);
                let of = |k: usize| extent([a[k], b[k], c[k], d[k]]);
                let (x, y) = (of(0), of(1));
                ([x.0 - more, y.0 - more], [x.1 + more, y.1 + more])
            })
            .collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for (from, to) in &spans {
            for k in 0..2 {
                lo[k] = lo[k].min(from[k]);
                hi[k] = hi[k].max(to[k]);
            }
        }
        let across = (0..2).map(|k| hi[k] - lo[k]).fold(0.0, f64::max).max(reach);
        let cell = across / (sides.len() as f64).sqrt().ceil().clamp(1.0, 128.0);
        let count = |k: usize| (((hi[k] - lo[k]) / cell).ceil() as usize).max(1);
        let (columns, rows) = (count(0), count(1));
        let mut grid = Self { lo, cell, columns, rows, sides, cells: vec![Vec::new(); columns * rows], reach };
        for (side, (from, to)) in spans.into_iter().enumerate() {
            let (from, to) = (grid.column_row(from), grid.column_row(to));
            for row in from.1..=to.1 {
                for column in from.0..=to.0 {
                    grid.cells[row * columns + column].push(side);
                }
            }
        }
        grid
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to the grid
    fn column_row(&self, p: P2) -> (usize, usize) {
        let index = |k: usize, count: usize| (((p[k] - self.lo[k]) / self.cell).max(0.0) as usize).min(count - 1);
        (index(0, self.columns), index(1, self.rows))
    }

    /// How far `p`, `share` of the way up the layer, lies inside the curve of the side it is on: 0 within reach of the side's chord or
    /// arc, at most [`MAX_BOW`] and what an arc's coarsest side leaves; `None` on no side.
    fn depth(&self, p: P2, share: f64) -> Option<f64> {
        let (column, row) = self.column_row(p);
        let mut found: Option<f64> = None;
        for &side in &self.cells[row * self.columns + column] {
            let side = self.sides[side];
            let (a, b, arc) = if share > 0.0 { tapers::side_between(side, share) } else { side[0] };
            if segment_distance(p, a, b) <= self.reach {
                return Some(0.0);
            }
            // An arc's own corners may lie twice the reach off it (see `arc_through`).
            let Some(arc) = arc else { continue };
            let from = |q: P2| [q[0] - arc.centre[0], q[1] - arc.centre[1]];
            let (u, v, w) = (from(a), from(b), from(p));
            let turn = if arc.cw { -1.0 } else { 1.0 };
            let margin = -self.reach * arc.r;
            let beside = (u[0] * w[1] - u[1] * w[0]) * turn >= margin && (w[0] * v[1] - w[1] * v[0]) * turn >= margin;
            let inside = arc.r - w[0].hypot(w[1]);
            if beside && inside >= -2.0 * self.reach && inside <= self.reach + max_bow(arc.r) {
                let depth = inside.max(0.0);
                found = Some(found.map_or(depth, |f| f.min(depth)));
            }
        }
        found
    }
}

fn extent(values: impl IntoIterator<Item = f64>) -> (f64, f64) {
    values.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// The deepest a facet of an arc of radius `r` may lie inside it.
fn max_bow(r: f64) -> f64 {
    MAX_BOW.min(r * (1.0 - (MAX_ARC_STEP / 2.0).cos()))
}

#[cfg(test)]
mod tests;
