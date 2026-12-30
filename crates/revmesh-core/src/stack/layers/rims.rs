//! Rounds and chamfers along the edges at a layer's end (roadmap 11.4), read by distance.
//!
//! [`crate::rim_core`] takes such bands out of the mesh by its edges, and gives up where a band runs
//! into a round wall, over a step or across a cut. Here the layers are known already, so a facet
//! needs no neighbours: how deep each of its corners lies below the layer's end and how far inside
//! the outline says whether it lies on a round or a chamfer of that edge, and of which size. The
//! facets of one size at one level are a rim. It must cover every free piece of an edge it touches,
//! from end to end, and the design treats those pieces after the layers and the cuts are built.

use super::sides::{Layer, is_needle, unit_normal};
use super::{MAX_ARC_STEP, MAX_BOW, P2, SLACK, arc_sides, area, area2, distance, segment_distance, turn};
use crate::mesh::{Vec3, sub};
use crate::recognize::ArcSide;
use crate::rim_core::{RimBlend, RimKind, RimReader};

/// At most this many rims of different level, kind or size.
const MAX_RIMS: usize = 32;

/// The cosine of the most a facet may face away from the side it is held against (26°).
const FACING: f64 = 0.9;

/// A facet whose normal's level part is less than this says little about the side it belongs to: it may
/// lie by any.
const NEARLY_LEVEL: f64 = 0.1;

/// How many times as far from a side's end as from its wall a rim may go on beyond it.
const MITRE: f64 = 6.0;

/// How far off its profile a corner may lie, as a share of the size, besides the slack.
const OFF_PROFILE: f64 = 0.01;

/// How far inside an edge, as a share of the size, its treatment is looked for.
const BESIDE_EDGE: f64 = 0.1;

/// The most of an edge, as a share of the size, that may lie sharp in the mesh and yet be treated.
const SHARP: f64 = 0.25;

/// Pieces a stretch without facets is looked at in for how much of it is material.
const PIECES: usize = 64;

/// The facets of one round or chamfer along the edges at one layer's end.
pub(super) struct Rim {
    /// The layer, and whether its end looks up (its far end) or down.
    layer: usize,
    up: bool,
    kind: RimKind,
    facets: Vec<[Vec3; 3]>,
}

/// A corner of a facet by an edge: how far inside the outline and how far below the level it lies,
/// and how much the outline's chords may have shortened the first.
#[derive(Clone, Copy)]
struct Place {
    inside: f64,
    below: f64,
    unsure: f64,
}

/// An outline's side at a layer's end, as its corners in order.
type Side = Vec<P2>;

/// A chord of an outline, with the arc it is of.
struct Chord {
    ends: [P2; 2],
    arc: Option<ArcSide>,
    /// The arc's sagitta over it.
    bow: f64,
    /// Whether the material goes on round a sharp corner beyond its first and its second end.
    open: [bool; 2],
}

impl Chord {
    /// The chords of `ring`.
    fn of(ring: &[P2], tol: f64) -> Vec<Self> {
        let mut chords = arc_sides(ring, tol).chords;
        let n = chords.len();
        // The last chord of an arc cut off short may have been read as a straight side.
        for i in 0..n {
            let beside = [chords[(i + n - 1) % n].2, chords[(i + 1) % n].2];
            let on = |arc: &ArcSide| [chords[i].0, chords[i].1].iter().all(|p| (distance(*p, arc.centre) - arc.r).abs() <= SLACK * tol);
            if chords[i].2.is_none() {
                chords[i].2 = beside.into_iter().flatten().find(on);
            }
        }
        // At any corner but one sharper than square there is material beyond the walls' ends.
        let square = std::f64::consts::FRAC_PI_2;
        let on = |i: usize| turn(&[chords[(i + n - 1) % n].0, chords[i].0, chords[i].1], 1);
        let turns: Vec<bool> = (0..n).map(on).map(|t| t < -MAX_ARC_STEP || t > MAX_ARC_STEP && t < square).collect();
        let bow = |a, b, arc: ArcSide| distance(a, b).powi(2) / (8.0 * arc.r);
        let chord = |(i, (a, b, arc)): (usize, (P2, P2, Option<ArcSide>))| Self {
            ends: [a, b],
            arc,
            bow: arc.map_or(0.0, |arc| bow(a, b, arc)),
            open: [turns[i], turns[(i + 1) % n]],
        };
        chords.into_iter().enumerate().map(chord).collect()
    }

    /// The cosine of the angle between the way out of the material here and that of `normal`.
    fn facing(&self, normal: Vec3) -> f64 {
        let [a, b] = self.ends;
        ((b[1] - a[1]) * normal[0] - (b[0] - a[0]) * normal[1]) / (distance(a, b) * normal[0].hypot(normal[1]))
    }

    /// How far `q` lies from the chord's side. Round a corner the material goes on beyond, two rims
    /// meet in a mitre, and the distance is that from the wall going on.
    fn off(&self, q: P2) -> f64 {
        self.beside(q).0
    }

    /// [`Self::off`], and whether `q` lies beside the side, not past an end of it.
    fn beside(&self, q: P2) -> (f64, bool) {
        let [a, b] = self.ends;
        let off = segment_distance(q, a, b);
        let along = [b[0] - a[0], b[1] - a[1]];
        let len = distance(a, b);
        let at = ((q[0] - a[0]) * along[0] + (q[1] - a[1]) * along[1]) / (len * len);
        if !(at < 0.0 && self.open[0] || at > 1.0 && self.open[1]) {
            return (off, (0.0..=1.0).contains(&at));
        }
        let wall = if let Some(arc) = self.arc {
            (distance(q, arc.centre) - arc.r).abs()
        } else {
            ((q[0] - a[0]) * along[1] - (q[1] - a[1]) * along[0]).abs() / len
        };
        if off <= MITRE * wall { (wall, true) } else { (off, false) }
    }
}

/// A layer's end with its outline's chords.
struct End {
    layer: usize,
    up: bool,
    level: f64,
    chords: Vec<Chord>,
}

impl End {
    fn of(layer: usize, up: bool, layers: &[Layer], tol: f64) -> Self {
        let at = &layers[layer];
        let chords = at.rings.iter().flat_map(|r| Chord::of(r, tol)).collect();
        Self { layer, up, level: if up { at.to } else { at.from }, chords }
    }

    fn below(&self, p: Vec3) -> f64 {
        if self.up { self.level - p[2] } else { p[2] - self.level }
    }

    /// Whether every corner of the facet `t` lies on a rim of `kind` along some side it faces, beside
    /// that side or nearest to it: by a corner of the outline the nearest one may not be its own.
    fn holds(&self, kind: RimKind, (t, normal): &([Vec3; 3], Vec3), slack: f64) -> bool {
        // Most facets lie too deep: no need to look at the sides.
        let deepest = upright(kind) * (1.0 + OFF_PROFILE) + slack;
        if t.iter().any(|p| !(-slack..=deepest).contains(&self.below(*p))) {
            return false;
        }
        let level = normal[0].hypot(normal[1]) <= NEARLY_LEVEL;
        let faced: Vec<&Chord> = self.chords.iter().filter(|c| level || c.facing(*normal) >= FACING).collect();
        t.iter().all(|p| {
            let below = self.below(*p);
            let offs: Vec<(f64, bool, f64)> = faced
                .iter()
                .map(|chord| {
                    let (off, beside) = chord.beside([p[0], p[1]]);
                    (off, beside, chord.bow)
                })
                .collect();
            let least = offs.iter().map(|o| o.0).fold(f64::INFINITY, f64::min);
            offs.iter()
                .filter(|(off, beside, _)| *beside || *off <= least + slack)
                .any(|&(inside, _, unsure)| on(kind, &[Place { inside, below, unsure }], slack))
        })
    }

    /// Where the corners of `t` lie, `None` where one of them lies beyond the level.
    fn places(&self, t: &[Vec3; 3], normal: Vec3, slack: f64) -> Option<[Place; 3]> {
        let mut out = [Place { inside: f64::INFINITY, below: 0.0, unsure: 0.0 }; 3];
        for (place, p) in out.iter_mut().zip(t) {
            place.below = self.below(*p);
            if place.below < -slack {
                return None;
            }
        }
        for chord in self.chords.iter().filter(|c| c.facing(normal) >= FACING) {
            for (place, p) in out.iter_mut().zip(t) {
                let q = [p[0], p[1]];
                let off = chord.off(q);
                if off < place.inside {
                    (place.inside, place.unsure) = (off, chord.bow);
                }
            }
        }
        Some(out)
    }
}

/// The largest size `t` may be read with.
fn sizes(places: &[Place; 3], normal: Vec3, slack: f64) -> [Option<RimKind>; 2] {
    // On a round of radius r, (r - inside)² + (r - below)² = r².
    let deep = |p: &Place| p.inside.min(p.below);
    let round = places.iter().max_by(|a, b| deep(a).total_cmp(&deep(b))).filter(|p| deep(p) > slack).map(|p| {
        let radius = p.inside + p.below + (2.0 * p.inside * p.below).sqrt();
        RimKind::Round { radius }
    });
    // On a chamfer the plane's distance is the same at every corner.
    let (flat, rise) = (normal[0].hypot(normal[1]), normal[2].abs());
    let off = places.iter().map(|p| p.inside * flat + p.below * rise).sum::<f64>() / 3.0;
    let chamfer =
        (flat > NEARLY_LEVEL && rise > NEARLY_LEVEL && off > slack).then_some(RimKind::Chamfer { level: off / flat, upright: off / rise });
    [round, chamfer]
}

/// How tall a rim of `kind` is.
fn upright(kind: RimKind) -> f64 {
    match kind {
        RimKind::Round { radius } => radius,
        RimKind::Chamfer { upright, .. } => upright,
    }
}

/// How wide a rim of `kind` is.
fn level(kind: RimKind) -> f64 {
    match kind {
        RimKind::Round { radius } => radius,
        RimKind::Chamfer { level, .. } => level,
    }
}

/// Whether every one of `places` lies on a rim of `kind`.
fn on(kind: RimKind, places: &[Place], slack: f64) -> bool {
    let fit = slack + OFF_PROFILE * upright(kind).min(level(kind));
    places.iter().all(|p| {
        let off = match kind {
            RimKind::Round { radius: r } => {
                if p.inside > r + fit + p.unsure || p.below > r + fit {
                    return false;
                }
                ((r - p.inside).max(0.0).hypot(r - p.below) - r).abs()
            }
            RimKind::Chamfer { level, upright } => {
                if p.inside > level + fit + p.unsure || p.below > upright + fit {
                    return false;
                }
                (p.inside * upright + p.below * level - level * upright).abs() / level.hypot(upright)
            }
        };
        off <= fit + p.unsure
    })
}

/// `kind` with the size its outermost corners say: they lie on the wall and in the level, where the
/// mesh is exact, while the others may be off by an arc's chords.
fn exact<'a>(kind: RimKind, places: impl Iterator<Item = &'a [Place; 3]>, slack: f64) -> RimKind {
    let (tall, wide) = places.flatten().fold((0.0_f64, 0.0_f64), |(tall, wide), p| (tall.max(p.below), wide.max(p.inside)));
    let near = |a: f64, b: f64| (a - b).abs() <= slack + OFF_PROFILE * a.max(b);
    match kind {
        RimKind::Round { radius } if near(radius, tall) => RimKind::Round { radius: tall },
        RimKind::Chamfer { level, upright } if near(upright, tall) => {
            let level = if near(level, tall) {
                tall
            } else if near(level, wide) {
                wide
            } else {
                level
            };
            RimKind::Chamfer { level, upright: tall }
        }
        _ => kind,
    }
}

/// Whether the facets at `places` run from the wall to the level, but for those so close to either
/// that they were taken for it.
fn whole<'a>(kind: RimKind, places: impl Iterator<Item = &'a [Place; 3]>, slack: f64) -> bool {
    let fit = slack + OFF_PROFILE * upright(kind).min(level(kind));
    let (mut wall, mut end) = (false, false);
    for p in places.flatten() {
        wall |= p.inside <= fit + MAX_BOW;
        end |= p.below <= fit + MAX_BOW;
    }
    wall && end
}

fn same(a: RimKind, b: RimKind, slack: f64) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= slack + OFF_PROFILE * x.max(y);
    matches!(a, RimKind::Round { .. }) == matches!(b, RimKind::Round { .. }) && near(upright(a), upright(b)) && near(level(a), level(b))
}

/// A facet with its normal, and where its corners lie by each of the ends.
struct Placed {
    facet: [Vec3; 3],
    normal: Vec3,
    by: Vec<Option<[Place; 3]>>,
}

/// The rims among `facets`, by how much of them each explains, and the facets that lie on none.
pub(super) fn take(facets: &[[Vec3; 3]], layers: &[Layer], tol: f64) -> (Vec<Rim>, Vec<[Vec3; 3]>) {
    let slack = SLACK * tol;
    let mut rims = Vec::new();
    let mut rest = Vec::new();
    for up in [true, false] {
        let own: Vec<([Vec3; 3], Vec3)> = facets
            .iter()
            .filter(|t| !is_needle(t, tol))
            .filter_map(|t| Some((*t, unit_normal(t)?)))
            .filter(|(_, n)| (n[2] > 0.0) == up)
            .collect();
        if own.is_empty() {
            continue;
        }
        let (low, high) = super::extent(own.iter().flat_map(|(t, _)| t.map(|p| p[2])));
        let ends: Vec<End> = (0..layers.len())
            .filter(|&k| layers[k].top.is_none())
            .filter(|&k| (low - slack..high + slack).contains(&if up { layers[k].to } else { layers[k].from }))
            .map(|k| End::of(k, up, layers, tol))
            .collect();
        let (mut nearly, leaning): (Vec<_>, Vec<_>) = own.into_iter().partition(|(_, n)| n[0].hypot(n[1]) <= NEARLY_LEVEL);
        let by = |facet, normal| ends.iter().map(|e| e.places(&facet, normal, slack)).collect();
        let mut left: Vec<Placed> = leaning.into_iter().map(|(facet, normal)| Placed { facet, normal, by: by(facet, normal) }).collect();
        let mut refused: Vec<(usize, RimKind)> = Vec::new();
        let mut votes = votes(&left, slack);
        while rims.len() + refused.len() < MAX_RIMS {
            votes.retain(|v| !refused.iter().any(|r| r.0 == v.0 && same(r.1, v.1, slack)));
            let Some(&(k, first, _)) = votes.iter().max_by(|a, b| a.2.total_cmp(&b.2)) else { break };
            let kind = settled(first, left.iter().filter_map(|l| Some((area(&l.facet), l.by[k].as_ref()?, l.normal))), slack);
            let lies = |l: &Placed| l.by[k].is_some_and(|p| on(kind, &p, slack)) || ends[k].holds(kind, &(l.facet, l.normal), slack);
            let its: Vec<bool> = left.iter().map(lies).collect();
            let picked = left.iter().zip(&its).filter(|(_, its)| **its);
            if !whole(kind, picked.filter_map(|(l, _)| l.by[k].as_ref()), slack) {
                refused.push((k, first));
                continue;
            }
            let mut its = its.into_iter();
            let (with, without): (Vec<_>, Vec<_>) = left.into_iter().partition(|_| its.next() == Some(true));
            left = without;
            let kind = exact(kind, with.iter().filter_map(|l| l.by[k].as_ref()), slack);
            let (level, others): (Vec<_>, Vec<_>) = nearly.into_iter().partition(|t| ends[k].holds(kind, t, slack));
            nearly = others;
            let facets = with.into_iter().map(|l| l.facet).chain(level.into_iter().map(|l| l.0)).collect();
            rims.push(Rim { layer: ends[k].layer, up, kind, facets });
            votes = self::votes(&left, slack);
        }
        rest.extend(nearly.into_iter().map(|l| l.0));
        rest.extend(left.into_iter().map(|l| l.facet));
    }
    (rims, rest)
}

/// The ends and sizes `left` may lie on, each with the area that does.
fn votes(left: &[Placed], slack: f64) -> Vec<(usize, RimKind, f64)> {
    let mut votes: Vec<(usize, RimKind, f64)> = Vec::new();
    for Placed { facet, normal, by } in left {
        for (k, places) in by.iter().enumerate().filter_map(|(k, p)| Some((k, p.as_ref()?))) {
            for kind in sizes(places, *normal, slack).into_iter().flatten().filter(|kind| on(*kind, places, slack)) {
                match votes.iter_mut().find(|v| v.0 == k && same(v.1, kind, slack)) {
                    Some(vote) => vote.2 += area(facet),
                    None => votes.push((k, kind, area(facet))),
                }
            }
        }
    }
    votes
}

/// `first`, its size the mean over the facets that agree with it, by their area.
fn settled<'a>(first: RimKind, facets: impl Iterator<Item = (f64, &'a [Place; 3], Vec3)>, slack: f64) -> RimKind {
    let (mut sum, mut wide, mut tall) = (0.0, 0.0, 0.0);
    for (size, places, normal) in facets {
        for kind in sizes(places, normal, slack).into_iter().flatten().filter(|kind| same(first, *kind, slack) && on(*kind, places, slack))
        {
            sum += size;
            wide += size * level(kind);
            tall += size * upright(kind);
        }
    }
    if sum <= 0.0 {
        return first;
    }
    match first {
        RimKind::Round { .. } => RimKind::Round { radius: wide / sum },
        RimKind::Chamfer { .. } => RimKind::Chamfer { level: wide / sum, upright: tall / sum },
    }
}

impl Rim {
    /// Joins the rims of several patches that are one.
    pub(super) fn joined(rims: Vec<Self>, slack: f64) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for rim in rims {
            match out.iter_mut().find(|r| r.layer == rim.layer && r.up == rim.up && same(r.kind, rim.kind, slack)) {
                Some(r) => r.facets.extend(rim.facets),
                None => out.push(rim),
            }
        }
        out
    }

    /// Takes those of `walls`, facets that lean a little on a wall, that belong to it.
    pub(super) fn claim(&mut self, walls: &[[Vec3; 3]], layers: &[Layer], tol: f64) {
        let slack = SLACK * tol;
        let end = End::of(self.layer, self.up, layers, tol);
        let ours = |t: &[Vec3; 3]| {
            unit_normal(t).is_some_and(|n| {
                (n[2] > 0.0) == self.up
                    && t.iter().all(|p| end.below(*p) <= upright(self.kind) + slack)
                    && end.holds(self.kind, &(*t, n), slack)
            })
        };
        let more: Vec<[Vec3; 3]> = walls.iter().copied().filter(ours).collect();
        // Then they are the ones that reach down to where the wall begins.
        let tall = more.iter().flatten().map(|p| end.below(*p)).fold(upright(self.kind), f64::max);
        self.kind = match self.kind {
            RimKind::Round { .. } => RimKind::Round { radius: tall },
            RimKind::Chamfer { level, upright } => RimKind::Chamfer { level: level * tall / upright, upright: tall },
        };
        self.facets.extend(more);
    }

    fn level(&self, layers: &[Layer]) -> f64 {
        if self.up { layers[self.layer].to } else { layers[self.layer].from }
    }

    /// What it takes out of the layers.
    pub(super) fn volume(&self, layers: &[Layer]) -> f64 {
        let level = self.level(layers);
        self.facets.iter().map(|t| across(t) * (level - (t[0][2] + t[1][2] + t[2][2]) / 3.0).abs()).sum()
    }

    /// The area it takes out of the section at the height `h`: where its surface lies on the other
    /// side of `h` than the level does.
    pub(super) fn section(&self, h: f64, layers: &[Layer]) -> f64 {
        let level = self.level(layers);
        if (h > level) == self.up {
            return 0.0;
        }
        let sign = if self.up { 1.0 } else { -1.0 };
        self.facets.iter().map(|t| part_below(t, sign, h)).sum()
    }

    /// The rim as the design writes it, with the pieces of the edges it runs along: `None` where it
    /// covers one of them in part, or reaches no edge. `cuts` gives the cuts' sections
    /// at a height: they have taken the edge there.
    pub(super) fn written(&self, layers: &[Layer], cuts: &dyn Fn(f64) -> Vec<Vec<P2>>, tol: f64) -> Option<RimBlend> {
        let slack = SLACK * tol;
        let height = self.level(layers);
        let beside = if self.up { self.layer.checked_add(1) } else { self.layer.checked_sub(1) }.and_then(|k| layers.get(k));
        let next: &[Vec<P2>] = beside.map_or(&[], |l| if self.up { l.rings } else { l.top.unwrap_or(l.rings) });
        let taken = cuts(if self.up { height - 2.0 * slack } else { height + 2.0 * slack });
        // An edge is there where the next layer has nothing on it.
        let free = |p: P2, out: P2| {
            let at = [p[0] - 2.0 * slack * out[0], p[1] - 2.0 * slack * out[1]];
            next.iter().filter(|r| super::sides::holds(r, at)).count() % 2 == 0 && !taken.iter().any(|r| super::sides::holds(r, at))
        };
        let own = layers[self.layer].rings;
        let there =
            |p: P2| own.iter().filter(|r| super::sides::holds(r, p)).count() % 2 == 1 && !taken.iter().any(|r| super::sides::holds(r, p));
        let (mut covered, mut bare) = (Vec::new(), Vec::new());
        for ring in layers[self.layer].rings {
            for side in sides_of(ring, tol) {
                let mut spans = self.spans(&side, slack);
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (from, to) in free_parts(&side, &[next, &taken], 2.0 * slack, 4.0 * slack, &free) {
                    let mut reach = from;
                    let mut held = 0.0;
                    for &(a, b) in &spans {
                        let (a, b) = (a.max(reach), b.min(to));
                        if b > a {
                            held += b - a;
                            reach = b;
                        }
                    }
                    let len = to - from;
                    if len <= slack {
                        continue;
                    }
                    let size = level(self.kind);
                    let piece = between(&side, from, to);
                    if held > 0.5 * len && self.sharp(&piece, &there) <= SHARP * size + slack {
                        covered.push(piece);
                    } else if held <= size + slack {
                        bare.push(piece);
                    } else {
                        return None;
                    }
                }
            }
        }
        if covered.is_empty() {
            return None;
        }
        let tips = |s: &Side| [s[0], s[s.len() - 1]];
        let stops_short = covered.iter().flat_map(tips).any(|p| bare.iter().flat_map(tips).any(|q| distance(p, q) <= slack));
        Some(RimBlend {
            axis: 2,
            kind: self.kind,
            concave: false,
            face_up: self.up,
            sides: covered.into_iter().map(|s| s.into_iter().map(|p| [p[0], p[1], height]).collect()).collect(),
            stops_short,
            read_by: RimReader::Layers,
            volume: -self.volume(layers),
        })
    }

    /// How much of `piece`, an edge the design would treat, its facets leave sharp: looked at a little
    /// inside the edge, where a treated one has its facets all along and `there` holds in the material.
    fn sharp(&self, piece: &Side, there: &dyn Fn(P2) -> bool) -> f64 {
        let inset = BESIDE_EDGE * level(self.kind);
        let mut open = 0.0;
        for w in piece.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = distance(a, b);
            if len <= 0.0 {
                continue;
            }
            let along = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let from = [a[0] - inset * along[1], a[1] + inset * along[0]];
            let mut held: Vec<(f64, f64)> = self.facets.iter().filter_map(|t| within(t, from, along, len)).collect();
            held.sort_by(|a, b| a.0.total_cmp(&b.0));
            held.push((len, len));
            let mut reach = 0.0;
            for (start, end) in held {
                if start > reach {
                    let step = (start - reach) / PIECES as f64;
                    let at = |k: usize| reach + (k as f64 + 0.5) * step;
                    let bare = (0..PIECES).filter(|&k| there([from[0] + at(k) * along[0], from[1] + at(k) * along[1]])).count();
                    open += bare as f64 * step;
                }
                reach = f64::max(reach, end);
            }
        }
        open
    }

    /// The parts of `side`, by the way along it, its facets lie beside.
    fn spans(&self, side: &Side, slack: f64) -> Vec<(f64, f64)> {
        let widest = level(self.kind) * (1.0 + OFF_PROFILE) + slack;
        let whole = way(side);
        let closed = distance(side[0], side[side.len() - 1]) <= slack;
        let mut out = Vec::new();
        for t in &self.facets {
            let Some(n) = unit_normal(t) else { continue };
            let flat = n[0].hypot(n[1]);
            let middle = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let Some((at, off, out_of)) = nearest(side, middle) else { continue };
            if off > widest
                || at <= 0.0 && !closed
                || at >= whole && !closed
                || flat <= NEARLY_LEVEL
                || (out_of[0] * n[0] + out_of[1] * n[1]) < FACING * flat
            {
                continue;
            }
            let ways = t.map(|p| nearest(side, [p[0], p[1]]).map_or(at, |near| near.0));
            let (low, high) = super::extent(ways);
            if closed && high - low > whole / 2.0 {
                // Across the place a circle begins and ends at.
                let (before, after): (Vec<f64>, Vec<f64>) = ways.iter().partition(|w| **w > whole / 2.0);
                out.push((super::extent(before).0, whole));
                out.push((0.0, super::extent(after).1));
            } else {
                out.push((low, high));
            }
        }
        out
    }
}

/// The part of the line from `from` the way `len` `along` that `t` covers seen along Z.
fn within(t: &[Vec3; 3], from: P2, along: P2, len: f64) -> Option<(f64, f64)> {
    let [a, b, c] = t.map(|p| [p[0], p[1]]);
    let turned = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let (mut low, mut high) = (0.0_f64, len);
    for (p, q) in [(a, b), (b, c), (c, a)] {
        let side = [(q[0] - p[0]) * turned.signum(), (q[1] - p[1]) * turned.signum()];
        // Inside where `off + s * rise` is not negative.
        let off = side[0] * (from[1] - p[1]) - side[1] * (from[0] - p[0]);
        let rise = side[0] * along[1] - side[1] * along[0];
        if rise > 0.0 {
            low = low.max(-off / rise);
        } else if rise < 0.0 {
            high = high.min(-off / rise);
        } else if off < 0.0 {
            return None;
        }
    }
    (low < high).then_some((low, high))
}

/// The area `t` covers seen along Z.
fn across(t: &[Vec3; 3]) -> f64 {
    let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
    (u[0] * v[1] - u[1] * v[0]).abs() / 2.0
}

/// The area the part of `t` below `h` covers seen along Z, above it with `sign` -1.
fn part_below(t: &[Vec3; 3], sign: f64, h: f64) -> f64 {
    let mut kept: Vec<P2> = Vec::with_capacity(4);
    for k in 0..3 {
        let (p, q) = (t[k], t[(k + 1) % 3]);
        let (s, u) = (sign * (h - p[2]), sign * (h - q[2]));
        if s >= 0.0 {
            kept.push([p[0], p[1]]);
        }
        if s > 0.0 && u < 0.0 || s < 0.0 && u > 0.0 {
            let x = s / (s - u);
            kept.push([p[0] + x * (q[0] - p[0]), p[1] + x * (q[1] - p[1])]);
        }
    }
    if kept.len() < 3 { 0.0 } else { area2(&kept).abs() / 2.0 }
}

/// The sides of `ring` as the design has them, each as the corners of its chords; a circle is one.
fn sides_of(ring: &[P2], tol: f64) -> Vec<Side> {
    let shape = arc_sides(ring, tol);
    let n = shape.chords.len();
    let closed = |from: usize| -> Side { (0..=n).map(|k| shape.chords[(from + k) % n].0).collect() };
    let first = shape.arcs.first().copied().flatten();
    let slack = SLACK * tol;
    if let Some(first) = first
        && shape.arcs.iter().all(|a| a.is_some_and(|a| distance(a.centre, first.centre) <= slack && (a.r - first.r).abs() <= slack))
    {
        return vec![closed(0)];
    }
    let mut starts: Vec<usize> = shape
        .corners
        .iter()
        .filter_map(|c| (0..n).min_by(|&i, &j| distance(shape.chords[i].0, *c).total_cmp(&distance(shape.chords[j].0, *c))))
        .collect();
    starts.sort_unstable();
    starts.dedup();
    (0..starts.len())
        .map(|k| {
            let (from, to) = (starts[k], starts.get(k + 1).copied().unwrap_or(starts[0] + n));
            (from..=to).map(|i| shape.chords[i % n].0).collect()
        })
        .collect()
}

/// How long `side` is.
fn way(side: &Side) -> f64 {
    side.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// The place on `side` nearest to `p`: the way along to it, how far off it is, and the direction
/// out of the material there.
fn nearest(side: &Side, p: P2) -> Option<(f64, f64, P2)> {
    let mut best: Option<(f64, f64, P2)> = None;
    let mut before = 0.0;
    for w in side.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = distance(a, b);
        if len > 0.0 {
            let off = segment_distance(p, a, b);
            if best.is_none_or(|(_, least, _)| off < least) {
                let t = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / len;
                best = Some((before + t.clamp(0.0, len), off, [(b[1] - a[1]) / len, (a[0] - b[0]) / len]));
            }
        }
        before += len;
    }
    best
}

/// The point the way `at` along `side`, and the direction out of the material there.
fn point(side: &Side, at: f64) -> (P2, P2) {
    let mut left = at;
    let mut last = (side[0], [0.0, 0.0]);
    for w in side.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = distance(a, b);
        if len <= 0.0 {
            continue;
        }
        let x = (left / len).min(1.0);
        last = ([a[0] + x * (b[0] - a[0]), a[1] + x * (b[1] - a[1])], [(b[1] - a[1]) / len, (a[0] - b[0]) / len]);
        if left <= len {
            break;
        }
        left -= len;
    }
    last
}

/// The parts of `side` at which `free` holds, by the way along it. It can only change where the line
/// `inset` inside the side crosses one of `borders`; parts no longer than `least` are not told apart.
fn free_parts(side: &Side, borders: &[&[Vec<P2>]], inset: f64, least: f64, free: &dyn Fn(P2, P2) -> bool) -> Vec<(f64, f64)> {
    let mut places = vec![0.0];
    let mut before = 0.0;
    for w in side.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = distance(a, b);
        if len <= 0.0 {
            continue;
        }
        let along = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let from = [a[0] - inset * along[1], a[1] + inset * along[0]];
        // How far along the line and to its left a corner lies.
        let at = |p: P2| {
            let d = [p[0] - from[0], p[1] - from[1]];
            (d[0] * along[0] + d[1] * along[1], d[1] * along[0] - d[0] * along[1])
        };
        for ring in borders.iter().copied().flatten() {
            for (i, p) in ring.iter().enumerate() {
                let ((x, y), (u, v)) = (at(*p), at(ring[(i + 1) % ring.len()]));
                if (y > 0.0) != (v > 0.0) {
                    let cross = x + (u - x) * y / (y - v);
                    if cross > 0.0 && cross < len {
                        places.push(before + cross);
                    }
                }
            }
        }
        before += len;
        places.push(before);
    }
    places.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in places.windows(2).filter(|w| w[1] > w[0]) {
        let (p, way_out) = point(side, f64::midpoint(w[0], w[1]));
        if !free(p, way_out) {
            continue;
        }
        match out.last_mut() {
            Some(part) if w[0] - part.1 <= least => part.1 = w[1],
            _ => out.push((w[0], w[1])),
        }
    }
    out.retain(|part| part.1 - part.0 > least);
    out
}

/// The part of `side` from the way `from` to `to`.
fn between(side: &Side, from: f64, to: f64) -> Side {
    let mut out = vec![point(side, from).0];
    let mut before = 0.0;
    for w in side.windows(2) {
        before += distance(w[0], w[1]);
        if before > from && before < to {
            out.push(w[1]);
        }
    }
    let last = point(side, to).0;
    if out.last().is_some_and(|p| distance(*p, last) <= 1e-9) {
        out.pop();
    }
    out.push(last);
    out
}

#[cfg(test)]
mod tests;
