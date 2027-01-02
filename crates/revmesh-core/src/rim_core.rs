//! The sharp core of a part's rim blends (roadmap 11.4, RM-034): a round or a chamfer where a
//! face across a world axis meets walls standing along it — the edge of an outline, the mouth of
//! a window or pocket, a pocket's floor, a boss's foot — is replaced by the face and the walls,
//! both extended to the sharp rim they meet in. The rim may be any run of straight and round
//! sides: [`crate::sharp_core`] takes blends between planes, [`crate::ring_core`] those round one
//! circle, and what neither explains alone (a rounded corner's torus between two cylinder
//! strips) is one band here.
//!
//! The band is described by its *crease*, the border it shares with the walls, all at one height.
//! Swept along the crease the cross-section never changes, so a band point `w` away from the
//! face's height lies at a plan distance `d` from the crease that depends on `w` alone: on a
//! quarter circle, `(r − d)² + (r − w)² = r²`, for a round and on a straight line for a chamfer
//! (Zhu & Menq 2002, Kós–Martin–Várady 2000, for a ball rolling along an arbitrary edge). The
//! check therefore needs no surface types: a cylinder, a torus, a ball's octant and a cone all
//! pass the same test, each corner on its own.
//!
//! The band is then folded flat into the face: its corners go to the crease's, lifted to the
//! face's height, while the border with the face stays where it is, and every border edge that
//! moved is joined to where it was by a wall patch. A map of corners keeps a closed mesh closed,
//! so nothing is stitched or triangulated. A band ending on a wall it does not run along (one
//! treated edge of a box) leaves a notch in that wall, which the same patches fill. Where that wall
//! goes on beyond the rim (a step's edge running into a higher block), the patches face against it:
//! they cover a piece of it, which is carved out of the wall instead (`ends`).
//!
//! Nothing is guessed: a band with one corner off its profile, bordering anything but one face
//! and walls, or folding over when flattened stays as it is.

// The geometry reads as in the module docs: points a, b, p, q, distances d, w, radius r.
#![allow(clippy::many_single_char_names)]

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::geom2d::{P2, cross as cross2, dot as dot2, sub as sub2};
use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::surface::{Facet, corner_key};

mod ends;

type Key = [i64; 3];

/// A band with more facets than this is not mapped.
const MAX_BAND: usize = 200_000;

/// At most this many corner-to-crease distances per band (the search is exhaustive).
const MAX_DISTANCES: usize = 60_000_000;

/// A facet whose normal's component along the axis is at most this stands along it (a wall).
const WALL: f64 = 1e-3;

/// A round wall's facets may tilt this far (exporters stagger its corners along the axis, about
/// 3°). So may the last strip of a finely meshed round, so a facet tilted less than this is the
/// wall's or the band's by where the crease lies.
const STEEP: f64 = 0.05;

/// At most this many heights are tried for a band's crease.
const MAX_CREASES: usize = 6;

/// A band whose face is less than this part of its own width across runs out to a point.
const TIP: f64 = 0.1;

/// Two crease edges turning less than this (the cosine of 35°) may be chords of one round side.
const SMOOTH: f64 = 0.82;

/// Two crease edges turning less than this (the sine) are one straight side.
const STRAIGHT: f64 = 1e-3;

/// What a rim blend is: a round of `radius`, or a chamfer `level` wide along the face and
/// `upright` high along the walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RimKind {
    /// A round of this radius.
    Round {
        /// The radius.
        radius: f64,
    },
    /// A chamfer.
    Chamfer {
        /// Its width along the face.
        level: f64,
        /// Its height along the walls.
        upright: f64,
    },
}

/// What read a [`RimBlend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RimReader {
    /// This module, by the mesh's edges.
    Edges,
    /// `crate::stack::layers`, at the end of a layer.
    Layers,
}

/// One rim blend taken out.
#[derive(Debug, Clone, PartialEq)]
pub struct RimBlend {
    /// The world axis the face lies across (0, 1 or 2 for X, Y or Z).
    pub axis: usize,
    /// The round or chamfer.
    pub kind: RimKind,
    /// Whether the blend fills an inside corner (a pocket's floor) instead of cutting an outside
    /// one.
    pub concave: bool,
    /// Whether the face looks up along the axis.
    pub face_up: bool,
    /// The sharp rim's sides, each as its corners in order: two for a straight side, the
    /// chords' for a round one.
    pub sides: Vec<Vec<Vec3>>,
    /// Whether the rim goes on beyond an end of the blend without a corner, sharp there: the blend
    /// must not follow it.
    pub stops_short: bool,
    /// What read it.
    pub read_by: RimReader,
    /// What the blend adds to the sharp part (negative where it cuts), as meshed.
    pub volume: f64,
}

impl RimBlend {
    /// One pick point per side of the sharp rim: a straight side's middle, a round side's middle
    /// on its arc.
    #[must_use]
    pub fn picks(&self) -> Vec<Vec3> {
        self.sides.iter().filter_map(|s| side_middle(s)).collect()
    }
}

/// The part with its rim blends replaced by sharp rims, and the blends taken out.
#[derive(Debug, Clone)]
pub struct RimCore {
    /// The closed mesh without the rim blends.
    pub mesh: Mesh,
    /// The rim blends, in a deterministic order (by axis, then as the bands were found).
    pub rims: Vec<RimBlend>,
}

/// The middle of the side through `pts`: of a chain of chords the arc's own middle, which the
/// middle corner is for an even number of chords and which lies the sagitta off the middle chord
/// for an odd one.
fn side_middle(pts: &[Vec3]) -> Option<Vec3> {
    let mid = |a: Vec3, b: Vec3| [0, 1, 2].map(|k| f64::midpoint(a[k], b[k]));
    let n = pts.len();
    if n < 2 {
        return None;
    }
    if n % 2 == 1 {
        return Some(pts[n / 2]);
    }
    let (a, b) = (pts[n / 2 - 1], pts[n / 2]);
    let m = mid(a, b);
    if n == 2 {
        return Some(m);
    }
    // The circle through the middle chord and the corner before it.
    let c = pts[n / 2 - 2];
    let (u, v) = (sub(a, c), sub(b, c));
    let nrm = cross(u, v);
    let nn = dot(nrm, nrm);
    if nn <= 0.0 {
        return Some(m);
    }
    let (x, y) = (cross(nrm, u), cross(v, nrm));
    let centre = [0, 1, 2].map(|k| c[k] + (dot(v, v) * x[k] + dot(u, u) * y[k]) / (2.0 * nn));
    let (r, off) = (length(sub(a, centre)), sub(m, centre));
    let l = length(off);
    Some(if l > 1e-9 { [0, 1, 2].map(|k| centre[k] + off[k] * r / l) } else { m })
}

/// What a facet is to bands across the axis `k`.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// Level: part of a face across the axis.
    Face,
    /// Standing along the axis.
    Wall,
    /// Standing nearly along the axis: a round wall's staggered facet, or a round's last strip.
    Steep,
    /// Neither: part of a band, or of a surface that is none.
    Slanted,
}

/// The signed volume under `tris` (six times it, from the origin `o`).
fn volume6<'a>(tris: impl Iterator<Item = &'a [Vec3; 3]>, o: Vec3) -> f64 {
    tris.map(|t| dot(sub(t[0], o), cross(sub(t[1], o), sub(t[2], o)))).sum()
}

/// One crease edge in plan, as the band's facet runs along it (the band on its left where the
/// face looks up).
struct Segment {
    a: P2,
    b: P2,
    from: Key,
    to: Key,
    /// How far the true crease may lie off this chord.
    sagitta: f64,
}

/// The plan offsets of one corner from the crease.
struct Offset {
    /// The distance to the nearest edge.
    d: f64,
    /// How wide the band is there: `d`, but where a facet cuts a corner off as far as from the sides beside it.
    wide: f64,
    /// The distance a mitre gives where two edges meet at a corner away from the band.
    mitre: f64,
    /// How far the crease itself may lie off the edge.
    slack: f64,
    /// The crease corner nearest along the edge.
    corner: Key,
    /// Which side of the edge the corner lies on.
    side: f64,
    /// Whether the nearest point is a sharp corner of the crease, which the blend goes round.
    round_corner: bool,
}

/// The crease's edges with their sagittas, from its directed edges.
fn segments(edges: &[(Key, Key)], plan: &HashMap<Key, P2>) -> Vec<Segment> {
    let next: HashMap<Key, Key> = edges.iter().copied().collect();
    let prev: HashMap<Key, Key> = edges.iter().map(|&(a, b)| (b, a)).collect();
    let turn = |a: P2, b: P2, c: P2| {
        let (u, v) = (sub2(b, a), sub2(c, b));
        cross2(u, v).atan2(dot2(u, v)).abs()
    };
    edges
        .iter()
        .map(|&(from, to)| {
            let (a, b) = (plan[&from], plan[&to]);
            // A chord of a round side turns the same at both ends; a straight side beside a
            // corner turns at one end at most a little.
            let t0 = prev.get(&from).map_or(0.0, |p| turn(plan[p], a, b));
            let t1 = next.get(&to).map_or(0.0, |q| turn(a, b, plan[q]));
            let t = if t0.max(t1) < SMOOTH.acos() { t0.max(t1) } else { 0.0 };
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            Segment { a, b, from, to, sagitta: len / 2.0 * (t / 4.0).tan() }
        })
        .collect()
}

/// Where `q` lies off the crease. With `cut`, an edge of the crease may be that of a facet cutting a corner
/// off, over which the chamfers beside it go on up to the face.
fn offset(q: P2, segs: &[Segment], by_from: &HashMap<Key, usize>, by_to: &HashMap<Key, usize>, cut: bool) -> Option<Offset> {
    let line = |s: &Segment| {
        let u = sub2(s.b, s.a);
        let l = u[0].hypot(u[1]).max(1e-12);
        cross2(u, sub2(q, s.a)) / l
    };
    let mut best: Option<(f64, usize, f64)> = None;
    for (i, s) in segs.iter().enumerate() {
        let u = sub2(s.b, s.a);
        let t = (dot2(sub2(q, s.a), u) / dot2(u, u).max(1e-24)).clamp(0.0, 1.0);
        let d = (q[0] - s.a[0] - t * u[0]).hypot(q[1] - s.a[1] - t * u[1]);
        if best.is_none_or(|(bd, _, _)| d < bd) {
            best = Some((d, i, t));
        }
    }
    let (d, i, t) = best?;
    let s = &segs[i];
    // Beyond a corner of the crease the nearest point is the corner itself: a ball rolls round
    // it, a mitre runs to where the two edges' offset lines meet.
    let neighbour = if t <= 0.0 {
        by_to.get(&s.from)
    } else if t >= 1.0 {
        by_from.get(&s.to)
    } else {
        None
    };
    let own = line(s);
    let (mitre, side) = neighbour.map_or((d, own), |&j| {
        let other = line(&segs[j]);
        (own.abs().max(other.abs()), if own.abs() > other.abs() { own } else { other })
    });
    // Where the crease ends a wall cuts the band at any angle: the band goes on along the last edge.
    let ended = (t <= 0.0 && !by_to.contains_key(&s.from)) || (t >= 1.0 && !by_from.contains_key(&s.to));
    let (d, mitre) = if ended { (own.abs(), own.abs()) } else { (d, mitre) };
    let beside = match (by_to.get(&s.from), by_from.get(&s.to)) {
        (Some(&before), Some(&after)) if cut && neighbour.is_none() => Some((line(&segs[before]).abs(), line(&segs[after]).abs())),
        _ => None,
    };
    // Where the facet's top corner lies, the chamfers on both sides are as wide.
    let wide = beside.filter(|(before, after)| *before > d && (before - after).abs() < 1e-2 * before).map_or(d, |(before, _)| before);
    let mitre = beside.map_or(mitre, |(before, after)| before.min(after));
    let slack = neighbour.map_or(s.sagitta, |&j| s.sagitta.max(segs[j].sagitta));
    let round_corner = neighbour.is_some_and(|&j| {
        let (u, v) = (sub2(s.b, s.a), sub2(segs[j].b, segs[j].a));
        dot2(u, v) < SMOOTH * u[0].hypot(u[1]) * v[0].hypot(v[1])
    });
    Some(Offset { round_corner, d, wide, mitre, slack, corner: if t < 0.5 { s.from } else { s.to }, side })
}

/// The width of a chamfer `upright` high whose border with the face lies `measured` off the
/// crease's chords: beside a chord of a round side that is up to the chord's sagitta short. A
/// width within that of the height is the height (most chamfers are even), else the distance to
/// the nearest crease corner tells, where it lies within the sagitta too.
fn chamfer_width(offsets: &[(Key, f64, Offset)], plan: &HashMap<Key, P2>, measured: f64, upright: f64, tol: f64) -> f64 {
    let smooth = || offsets.iter().filter(|x| x.1 <= tol && !x.2.round_corner);
    let bow = smooth().map(|x| x.2.slack).fold(tol, f64::max);
    if (measured - upright).abs() <= bow {
        return upright;
    }
    let across = smooth().map(|(key, _, o)| {
        let q = sub2(plan[key], plan[&o.corner]);
        q[0].hypot(q[1])
    });
    across.min_by(f64::total_cmp).filter(|d| (measured..=measured + bow).contains(d)).unwrap_or(measured)
}

/// The circle through three points in plan, as its centre and radius; `None` on a line.
fn circle(a: P2, b: P2, c: P2) -> Option<(P2, f64)> {
    let (u, v) = (sub2(b, a), sub2(c, a));
    let den = 2.0 * cross2(u, v);
    let (uu, vv) = (dot2(u, u), dot2(v, v));
    if den.abs() <= 1e-9 * uu.max(vv) {
        return None;
    }
    let o = [(v[1] * uu - u[1] * vv) / den, (u[0] * vv - v[0] * uu) / den];
    Some(([a[0] + o[0], a[1] + o[1]], o[0].hypot(o[1])))
}

/// How many edges from `pts[i]` on are chords of one circle, at least three (four corners), each
/// turning less than the smooth limit and every corner within `fit` of it; `None` when there is
/// no such run.
fn arc_run(pts: &[P2], i: usize, fit: f64) -> Option<usize> {
    let smooth = |k: usize| {
        let (u, v) = (sub2(pts[k], pts[k - 1]), sub2(pts[k + 1], pts[k]));
        dot2(u, v) >= SMOOTH * u[0].hypot(u[1]) * v[0].hypot(v[1])
    };
    let on = |last: usize| {
        circle(pts[i], pts[i.midpoint(last)], pts[last])
            .is_some_and(|(o, r)| (i..=last).all(|k| ((pts[k][0] - o[0]).hypot(pts[k][1] - o[1]) - r).abs() <= fit))
    };
    let mut last = i + 3;
    if last >= pts.len() || !smooth(i + 1) || !smooth(i + 2) || !on(last) {
        return None;
    }
    while last + 1 < pts.len() && smooth(last) && on(last + 1) {
        last += 1;
    }
    Some(last - i)
}

/// The crease's directed edges chained into the rim's sides, each corner where `at` puts it:
/// collinear edges joined into one straight side, chords of one circle into one round side.
fn rim_sides(edges: &[(Key, Key)], at: &HashMap<Key, Vec3>, k: usize, fit: f64) -> Vec<Vec<Vec3>> {
    let next: BTreeMap<Key, Key> = edges.iter().copied().collect();
    let ends: HashSet<Key> = edges.iter().map(|e| e.1).collect();
    let mut left: HashSet<Key> = next.keys().copied().collect();
    // Open chains from their first corner, then the closed ones.
    let starts: Vec<Key> = next.keys().filter(|a| !ends.contains(*a)).chain(next.keys()).copied().collect();
    let plan = |p: Vec3| -> P2 { [p[(k + 1) % 3], p[(k + 2) % 3]] };
    let mut sides = Vec::new();
    for s in starts {
        let mut chain = vec![at[&s]];
        let mut key = s;
        while left.remove(&key) {
            key = next[&key];
            chain.push(at[&key]);
        }
        if chain.len() < 2 {
            continue;
        }
        if key == s {
            // A closed chain starts at its longest edge, which begins no run of chords midway.
            let m = chain.len() - 1;
            let long =
                (0..m).max_by(|&a, &b| length(sub(chain[a + 1], chain[a])).total_cmp(&length(sub(chain[b + 1], chain[b])))).unwrap_or(0);
            chain.pop();
            // Back to where that straight side starts, so it is not cut in two.
            let edge = |i: usize| sub2(plan(chain[(i + 1) % m]), plan(chain[i % m]));
            let mut first = long;
            for _ in 1..m {
                let (u, v) = (edge(first + m - 1), edge(first));
                if dot2(u, v) <= 0.0 || cross2(u, v).abs() > STRAIGHT * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
                    break;
                }
                first = (first + m - 1) % m;
            }
            chain.rotate_left(first);
            chain.push(chain[0]);
        }
        let pts: Vec<P2> = chain.iter().map(|p| plan(*p)).collect();
        let mut i = 0;
        while i + 1 < chain.len() {
            let last = if let Some(n) = arc_run(&pts, i, fit) {
                sides.push(chain[i..=i + n].to_vec());
                i + n
            } else {
                // One straight side: on while the corners stay on its line.
                let mut last = i + 1;
                while last + 1 < pts.len() {
                    let (u, v) = (sub2(pts[last], pts[i]), sub2(pts[last + 1], pts[last]));
                    let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
                    if dot2(u, v) <= 0.0 || cross2(u, v).abs() > STRAIGHT * lu * lv {
                        break;
                    }
                    last += 1;
                }
                sides.push(vec![chain[i], chain[last]]);
                last
            };
            i = last;
        }
    }
    sides
}

/// One mapped band: the blend, the facets replacing it and the pieces of the walls it ends on that
/// they cover.
struct Mapped {
    rim: RimBlend,
    flat: Vec<[Vec3; 3]>,
    covered: Vec<ends::Covered>,
}

/// The facets of a mesh with who lies along each edge, and what each is to the axis `k`.
struct Tables<'a> {
    facets: &'a [Facet],
    /// Per directed edge (from, to) the facet running along it that way.
    along: &'a HashMap<(Key, Key), usize>,
    roles: &'a [Role],
    k: usize,
    tol: f64,
    /// Whether a facet may cut the corner off where two sides of a rim meet ([`crate::bevel_core`]).
    cut_corners: bool,
}

impl Tables<'_> {
    /// The heights of facet `f` along the axis, lowest and highest.
    fn span(&self, f: usize) -> (f64, f64) {
        self.facets[f].0.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[self.k]), hi.max(p[self.k])))
    }

    /// `core` with the steep facets that join it and lie between the heights `h` and `c`.
    fn grown(&self, core: &[usize], h: f64, c: f64) -> Vec<usize> {
        let eps = self.tol / 20.0;
        let (lo, hi) = (h.min(c) - eps, h.max(c) + eps);
        let mut seen: HashSet<usize> = core.iter().copied().collect();
        let mut band = core.to_vec();
        let mut i = 0;
        while i < band.len() {
            let tk = self.facets[band[i]].0.map(corner_key);
            for e in 0..3 {
                if let Some(&o) = self.along.get(&(tk[(e + 1) % 3], tk[e]))
                    && self.roles[o] == Role::Steep
                    && !seen.contains(&o)
                    && {
                        let (a, b) = self.span(o);
                        a >= lo && b <= hi
                    }
                {
                    seen.insert(o);
                    band.push(o);
                }
            }
            i += 1;
        }
        band
    }

    /// The band the slanted facets `core` are the clear part of, mapped flat: its face at one end
    /// of them, its crease at the other or a last steep strip beyond, at a height where the mesh
    /// has level edges all along.
    fn read(&self, core: &[usize]) -> Option<(Vec<usize>, Mapped)> {
        let (lo, hi) = core.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &f| {
            let (a, b) = self.span(f);
            (lo.min(a), hi.max(b))
        });
        // The band meets level faces at its face's height only: a free-form surface touching
        // others is no band, seen before its tables are built for every height.
        let mut met = (f64::INFINITY, f64::NEG_INFINITY);
        for &f in core {
            let tri = self.facets[f].0;
            let tk = tri.map(corner_key);
            for i in 0..3 {
                let j = (i + 1) % 3;
                if self.roles[*self.along.get(&(tk[j], tk[i]))?] == Role::Face {
                    let (a, b) = (tri[i][self.k], tri[j][self.k]);
                    met = (met.0.min(a).min(b), met.1.max(a).max(b));
                }
            }
        }
        for (h, e) in [(hi, lo), (lo, hi)] {
            if met.0 < h - self.tol || met.1 > h + self.tol {
                continue;
            }
            // The steep strip of a round of radius r is at most `STEEP`·r high.
            let far = h + (e - h) * (1.0 + 2.0 * STEEP);
            let mut levels: BTreeMap<i64, (usize, f64)> = BTreeMap::new();
            for f in self.grown(core, h, far) {
                let tri = self.facets[f].0;
                for i in 0..3 {
                    let (a, b) = (tri[i][self.k], tri[(i + 1) % 3][self.k]);
                    if (a - b).abs() <= self.tol / 20.0 && (a - h).abs() >= (e - h).abs() - self.tol {
                        #[allow(clippy::cast_possible_truncation)] // a height in tenths of the tolerance
                        let bucket = (a / self.tol * 10.0).round() as i64;
                        levels.entry(bucket).or_insert((0, a)).0 += 1;
                    }
                }
            }
            let mut levels: Vec<(usize, f64)> = levels.into_values().collect();
            levels.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.total_cmp(&y.1)));
            for (_, c) in levels.into_iter().take(MAX_CREASES) {
                let band = self.grown(core, h, c);
                if let Some(mapped) = map_band(self, &band, h, c) {
                    return Some((band, mapped));
                }
            }
        }
        None
    }
}

/// How wide the band may be at the face by its corners there: the middle distance from the crease,
/// first of all corners, then of those that lie beside an edge. Round an inside corner of the rim a
/// mitred band is wider, and on a short rim most corners may be such.
fn widths(beside: &[(Key, f64, Offset)]) -> [Option<f64>; 2] {
    let middle = |mut d: Vec<f64>| {
        d.sort_by(f64::total_cmp);
        d.get(d.len() / 2).copied()
    };
    let level = beside.iter().filter(|x| !x.2.round_corner).map(|x| x.2.wide).collect();
    [middle(beside.iter().map(|x| x.2.wide).collect()), middle(level)]
}

/// The facets `band` between the face at the height `h` and a crease at `c` mapped flat, or `None` when they are no rim blend.
#[allow(clippy::too_many_lines)] // one band's checks, one result
fn map_band(t: &Tables, band: &[usize], h: f64, c: f64) -> Option<Mapped> {
    let (k, tol) = (t.k, t.tol);
    let fit = 4.0 * tol.max(1e-3);
    let in_band: HashSet<usize> = band.iter().copied().collect();
    let mut at: HashMap<Key, Vec3> = HashMap::new();
    let mut up = 0.0;
    for &f in band {
        let (tri, n) = &t.facets[f];
        up += n[k] * length(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
        for p in tri {
            at.insert(corner_key(*p), *p);
        }
    }
    let r = (h - c).abs();
    if r <= 4.0 * fit {
        return None;
    }
    // The border: along a face, or along a wall.
    let mut faces: Vec<(Key, Key, usize)> = Vec::new();
    let mut walls: Vec<(Key, Key, usize)> = Vec::new();
    for &f in band {
        let tk = t.facets[f].0.map(corner_key);
        for e in 0..3 {
            let (a, b) = (tk[e], tk[(e + 1) % 3]);
            let o = *t.along.get(&(b, a))?;
            if in_band.contains(&o) {
                continue;
            }
            match t.roles[o] {
                Role::Face => faces.push((a, b, o)),
                Role::Wall | Role::Steep => walls.push((a, b, o)),
                Role::Slanted => return None,
            }
        }
    }
    // The crease lies level at one end of the band, the border with the face at the other.
    let level = |a: &Key, b: &Key, h: f64| (at[a][k] - h).abs() <= tol && (at[b][k] - h).abs() <= tol;
    if faces.iter().any(|(a, b, _)| !level(a, b, h)) {
        return None;
    }
    let crease: Vec<(Key, Key)> = walls.iter().filter(|(a, b, _)| level(a, b, c)).map(|&(a, b, _)| (a, b)).collect();
    if faces.is_empty() || crease.is_empty() || crease.iter().map(|e| e.0).collect::<HashSet<_>>().len() != crease.len() {
        return None;
    }
    let plan_of = |p: Vec3| -> P2 { [p[(k + 1) % 3], p[(k + 2) % 3]] };
    let plan: HashMap<Key, P2> = at.iter().map(|(key, p)| (*key, plan_of(*p))).collect();
    let segs = segments(&crease, &plan);
    if segs.len().saturating_mul(at.len()) > MAX_DISTANCES {
        return None;
    }
    let by_from: HashMap<Key, usize> = segs.iter().enumerate().map(|(i, s)| (s.from, i)).collect();
    let by_to: HashMap<Key, usize> = segs.iter().enumerate().map(|(i, s)| (s.to, i)).collect();
    let on_crease: HashSet<Key> = crease.iter().flat_map(|&(a, b)| [a, b]).collect();
    // Every corner on the band's own side of the crease: left of it seen from the side the
    // band's facets face. Measuring a corner takes a look at every crease edge: a surface that is
    // no band is given up at the first corner that shows it.
    let up = up.signum();
    let measure = |key: Key, w: f64| {
        let o = offset(plan[&key], &segs, &by_from, &by_to, t.cut_corners)?;
        (o.side * up >= -fit - o.slack).then_some((key, w, o))
    };
    let away: Vec<(Key, f64)> = at.iter().filter(|(key, _)| !on_crease.contains(*key)).map(|(key, p)| (*key, (p[k] - h).abs())).collect();
    let (beside, between): (Vec<_>, Vec<_>) = away.into_iter().partition(|x| x.1 <= tol);
    let mut offsets: Vec<(Key, f64, Offset)> = beside.into_iter().map(|(key, w)| measure(key, w)).collect::<Option<_>>()?;
    // How wide the band is at the face, and the profile every corner lies on.
    let straight = |wide: f64, d: f64, w: f64| ((d - wide) * r + w * wide).abs() / wide.hypot(r);
    let round = |d: f64, w: f64| ((r - d).hypot(r - w) - r).abs();
    let on = |g: &dyn Fn(f64, f64) -> f64, (_, w, o): &(Key, f64, Offset)| g(o.d, *w).min(g(o.mitre, *w)) <= fit + o.slack;
    let wide = widths(&offsets).into_iter().flatten().find(|&wide| {
        wide > 2.0 * fit
            && (offsets.iter().all(|x| on(&|d, w| straight(wide, d, w), x))
                || (wide - r).abs() <= fit + 0.01 * r && offsets.iter().all(|x| on(&round, x)))
    })?;
    let straight = |d: f64, w: f64| straight(wide, d, w);
    let mut chamfer = offsets.iter().all(|x| on(&straight, x));
    let mut fillet = (wide - r).abs() <= fit + 0.01 * r && offsets.iter().all(|x| on(&round, x));
    for (key, w) in between {
        if !chamfer && !fillet {
            return None;
        }
        let x = measure(key, w)?;
        chamfer = chamfer && on(&straight, &x);
        fillet = fillet && on(&round, &x);
        offsets.push(x);
    }
    offsets.sort_by_key(|x| x.0);
    let kind = if chamfer {
        let level = chamfer_width(&offsets, &plan, wide, r, tol);
        // Distances that differ are written along the face facing up most: only along Z is that
        // the same one all round the rim.
        let even = (level - r).abs() <= fit + 0.01 * level.max(r);
        if k != 2 && !even {
            return None;
        }
        RimKind::Chamfer { level: if k == 2 { level } else { r }, upright: r }
    } else if fillet {
        RimKind::Round { radius: r }
    } else {
        return None;
    };
    // A cone running out to (nearly) a point is a drill's tip, no treatment of a face's edge.
    let reach = |i: usize| {
        let along = faces.iter().flat_map(|e| [plan[&e.0][i], plan[&e.1][i]]);
        along.clone().fold(f64::NEG_INFINITY, f64::max) - along.fold(f64::INFINITY, f64::min)
    };
    if reach(0).hypot(reach(1)) < TIP * wide {
        return None;
    }
    // Between its corners too the band follows the profile: edges joining corners far apart
    // along a round rim (a twisted cone's) cut inside it. A chord across the profile's own
    // quarter circle lies its sagitta off, one running to the next corner of the rim that one's.
    let follows = |a: Vec3, b: Vec3| -> Option<bool> {
        let m = [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
        let (pa, pb) =
            (offset(plan_of(a), &segs, &by_from, &by_to, t.cut_corners)?, offset(plan_of(b), &segs, &by_from, &by_to, t.cut_corners)?);
        let o = offset(plan_of(m), &segs, &by_from, &by_to, t.cut_corners)?;
        let w = (m[k] - h).abs();
        // Round a sharp corner of the rim the band is a ball's octant or a cone about the corner.
        let whole = length(sub(a, b)).powi(2);
        let (across, chord) = match kind {
            RimKind::Round { radius } => {
                let meridian = if o.round_corner { whole } else { (pa.d - pb.d).powi(2) + (a[k] - b[k]).powi(2) };
                (round(o.d, w).min(round(o.mitre, w)), meridian / (8.0 * radius))
            }
            RimKind::Chamfer { .. } => {
                (straight(o.d, w).min(straight(o.mitre, w)), if o.round_corner { whole / (8.0 * o.d.max(fit)) } else { 0.0 })
            }
        };
        Some(across <= fit + chord + 4.0 * o.slack.max(pa.slack).max(pb.slack))
    };
    for &f in band {
        let tri = t.facets[f].0;
        for e in 0..3 {
            let (a, b) = (tri[e], tri[(e + 1) % 3]);
            if corner_key(a) < corner_key(b) && !follows(a, b)? {
                return None;
            }
        }
    }
    // Where every corner goes: the crease up to the face's height, the border with the face
    // stays, the rest to the crease corner nearest to it. Along an end wall the band's end goes
    // straight up in that wall.
    let lifted = |key: &Key| {
        let mut p = at[key];
        p[k] = h;
        p
    };
    let on_face: HashSet<Key> = faces.iter().flat_map(|&(a, b, _)| [a, b]).collect();
    let on_wall: HashSet<Key> = walls.iter().flat_map(|&(a, b, _)| [a, b]).collect();
    let mut to: HashMap<Key, Vec3> = on_crease.iter().map(|key| (*key, lifted(key))).collect();
    for (key, _, o) in &offsets {
        let ended = if on_wall.contains(key) { lifted(key) } else { lifted(&o.corner) };
        to.insert(*key, if on_face.contains(key) { at[key] } else { ended });
    }
    let scale = 1e-9 * (1.0 + r) * (1.0 + r);
    let normal = |tri: &[Vec3; 3]| cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let distinct = |tri: &[Vec3; 3]| {
        let q = tri.map(corner_key);
        q[0] != q[1] && q[1] != q[2] && q[0] != q[2]
    };
    let mut out: Vec<[Vec3; 3]> = Vec::with_capacity(band.len());
    let mut folded = 0.0;
    let mut flat = 0.0;
    for &f in band {
        let tri = t.facets[f].0.map(|p| to[&corner_key(p)]);
        if !distinct(&tri) {
            continue;
        }
        let a = up * normal(&tri)[k] / 2.0;
        if a < 0.0 {
            folded -= a;
        }
        flat += a;
        out.push(tri);
    }
    if folded > 0.0 {
        // Flattened corners between the two borders may land in a different order than they had:
        // the region between the borders is triangulated afresh, unless the borders cross.
        let normal = [0, 1, 2].map(|i| if i == k { up } else { 0.0 });
        let face = crate::sharp_core::Face { normal, offset: up * h };
        let fresh = crate::sharp_core::untangle(out.clone(), &[face], &[0], &|_| vec![0], crate::sharp_core::MAX_FOLD)?;
        let area: f64 = fresh.iter().map(|t| length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0).sum();
        if (area - flat).abs() <= 1e-3 * flat + scale && crate::sharp_core::closes_like(&fresh, out.iter()) {
            out = fresh;
        } else if folded > 1e-3 * flat.max(0.0) + scale {
            return None;
        }
    }
    // The border edges that moved, joined to where they were by patches in their wall. A patch
    // facing against its wall covers a piece of it.
    let mut covered: Vec<ends::Covered> = Vec::new();
    for (a, b, o) in walls {
        let (pa, pb, qa, qb) = (at[&a], at[&b], to[&a], to[&b]);
        for tri in [[pa, pb, qb], [pa, qb, qa]] {
            if !distinct(&tri) {
                continue;
            }
            let n = normal(&tri);
            let l = length(n);
            let along = dot(n, t.facets[o].1);
            if l > scale && along < -0.99 * l {
                covered.push((tri, t.facets[o].1));
                continue;
            }
            if l > scale && along < 0.99 * l {
                return None;
            }
            out.push(tri);
        }
    }
    let o = at[&crease[0].0];
    let volume = (volume6(band.iter().map(|&f| &t.facets[f].0), o) - volume6(out.iter().chain(covered.iter().map(|c| &c.0)), o)) / 6.0;
    let above: HashMap<Key, Vec3> = on_crease.iter().map(|key| (*key, lifted(key))).collect();
    let sides = rim_sides(&crease, &above, k, tol);
    // A plain strip of a round along one straight edge, cut square where it ends in a wall (an upright
    // corner's), is left to [`crate::sharp_core`], which takes no chamfers.
    if let (RimKind::Round { .. }, [side]) = (kind, &sides[..])
        && let [a, b] = side[..]
    {
        let along = sub(b, a);
        let square = |(_, n): &ends::Covered| dot(*n, along).abs() >= (1.0 - 1e-6) * length(along);
        if faces.len() == 1 && covered.is_empty() || !covered.is_empty() && covered.iter().all(square) {
            return None;
        }
    }
    // A face looking up over walls below it ends in an outside corner.
    let concave = (h > c) != (up > 0.0);
    if (volume > 0.0) != concave {
        return None;
    }
    Some(Mapped {
        rim: RimBlend { axis: k, kind, concave, face_up: up > 0.0, sides, stops_short: false, read_by: RimReader::Edges, volume },
        flat: out,
        covered,
    })
}

/// The bands across the axis `k` taken out of `mesh`, with the blends they were; `None` when
/// there are none.
fn along_axis(mesh: &Mesh, k: usize, tol: f64, cut_corners: bool, budget: &crate::budget::Budget) -> Option<(Mesh, Vec<RimBlend>)> {
    // A freely meshed corner's leaning facets would join the bands above and below it.
    let straight = crate::round_walls::straighten(mesh, k, tol);
    let facets = crate::surface::facets(straight.as_ref().unwrap_or(mesh));
    let roles: Vec<Role> = facets
        .iter()
        .map(|(tri, n)| {
            let (lo, hi) = tri.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
            if hi - lo <= tol / 20.0 {
                Role::Face
            } else if n[k].is_nan() || n[k].abs() <= WALL {
                Role::Wall
            } else if n[k].abs() <= STEEP {
                Role::Steep
            } else {
                Role::Slanted
            }
        })
        .collect();
    if !roles.contains(&Role::Slanted) {
        return None;
    }
    let mut along: HashMap<(Key, Key), usize> = HashMap::with_capacity(facets.len() * 3);
    for (i, (tri, _)) in facets.iter().enumerate() {
        let tk = tri.map(corner_key);
        for e in 0..3 {
            along.insert((tk[e], tk[(e + 1) % 3]), i);
        }
    }
    let tables = Tables { facets: &facets, along: &along, roles: &roles, k, tol, cut_corners };
    let mut seen = vec![false; facets.len()];
    let mut found: Vec<(Vec<usize>, Mapped)> = Vec::new();
    for s in 0..facets.len() {
        if seen[s] || roles[s] != Role::Slanted {
            continue;
        }
        if budget.cancelled() {
            return None;
        }
        seen[s] = true;
        let mut band = vec![s];
        let mut i = 0;
        while i < band.len() {
            let tk = facets[band[i]].0.map(corner_key);
            for e in 0..3 {
                if let Some(&o) = along.get(&(tk[(e + 1) % 3], tk[e]))
                    && !seen[o]
                    && roles[o] == Role::Slanted
                {
                    seen[o] = true;
                    band.push(o);
                }
            }
            i += 1;
        }
        if band.len() <= MAX_BAND
            && let Some(mapped) = tables.read(&band)
        {
            found.push(mapped);
        }
    }
    let mut core = without(&facets, &found, tol);
    if core.is_none() {
        // The walls some bands end on cannot be carved: those bands stay.
        found.retain(|(_, mapped)| mapped.covered.is_empty());
        core = without(&facets, &found, tol);
    }
    // A band that stops midway along an edge of the sharp part is no treatment of that edge.
    let (mesh, mut rims) = core?;
    let midway: Vec<bool> = rims.iter_mut().map(|rim| ends::settle(rim, &mesh, tol)).collect();
    if !midway.contains(&true) {
        return Some((mesh, rims));
    }
    let mut midway = midway.into_iter();
    found.retain(|_| midway.next() == Some(false));
    let (mesh, mut rims) = without(&facets, &found, tol)?;
    (!rims.iter_mut().any(|rim| ends::settle(rim, &mesh, tol))).then_some((mesh, rims))
}

/// The mesh of `facets` with the bands `found` folded flat, and the blends they were. `None` when
/// there are none or the walls they end on do not close again.
fn without(facets: &[Facet], found: &[(Vec<usize>, Mapped)], tol: f64) -> Option<(Mesh, Vec<RimBlend>)> {
    if found.is_empty() {
        return None;
    }
    let used: HashSet<usize> = found.iter().flat_map(|(band, _)| band.iter().copied()).collect();
    let mut out: Vec<[Vec3; 3]> = facets.iter().enumerate().filter(|(i, _)| !used.contains(i)).map(|(_, f)| f.0).collect();
    out.extend(found.iter().flat_map(|(_, mapped)| &mapped.flat));
    let covered: Vec<ends::Covered> = found.iter().flat_map(|(_, mapped)| mapped.covered.iter().copied()).collect();
    if !covered.is_empty() {
        out = ends::seamed(ends::carved(out, covered, tol)?, tol);
        if !crate::sharp_core::closes_like(&out, facets.iter().map(|f| &f.0)) {
            return None;
        }
    }
    Some((Mesh::new(out), found.iter().map(|(_, mapped)| mapped.rim.clone()).collect()))
}

/// The rim core of `mesh` (see the module docs), or `None` when it has no rim blend to take out
/// or `budget` is cancelled. `tol` is the recognisers' fit tolerance.
#[must_use]
pub fn rim_core(mesh: &Mesh, tol: f64, budget: &crate::budget::Budget) -> Option<RimCore> {
    // Z first: most parts are drawn standing on their face.
    rim_core_across(mesh, &[2, 0, 1], tol, false, budget)
}

/// [`rim_core`] with the blends round faces across `axes` only. With `cut_corners` also round corners of a
/// rim that a facet between three chamfers cuts off: for [`crate::bevel_core`], which writes them so.
pub(crate) fn rim_core_across(mesh: &Mesh, axes: &[usize], tol: f64, cut_corners: bool, budget: &crate::budget::Budget) -> Option<RimCore> {
    let mut core: Option<Mesh> = None;
    let mut rims = Vec::new();
    for &k in axes {
        if let Some((m, found)) = along_axis(core.as_ref().unwrap_or(mesh), k, tol, cut_corners, budget) {
            core = Some(m);
            rims.extend(found);
        }
    }
    let mut core = core?;
    for k in [2, 0, 1] {
        if let Some(m) = crate::round_walls::straighten(&core, k, tol) {
            core = m;
        }
    }
    let triangles = crate::sharp_core::split_slivers(core.triangles, 1e-6);
    Some(RimCore { mesh: Mesh::new(triangles), rims })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;
    use crate::recognize::Recognition;
    use std::f64::consts::PI;

    /// How far a treatment `depth` high reaches in from the rim at each of its levels, from the
    /// wall up to the face: `(height below the face, reach)`.
    type Steps = Vec<(f64, f64)>;

    fn round_steps(r: f64, n: usize) -> Steps {
        (0..=n).map(|i| PI / 2.0 * i as f64 / n as f64).map(|a| (r - r * a.sin(), r - r * a.cos())).collect()
    }

    /// A rectangle's outline from `lo` to `hi` with corners of radius `r` (none for 0) in `n`
    /// chords, moved `d` inwards: counter-clockwise, the same number of corners for every `d < r`.
    fn outline(lo: P2, hi: P2, r: f64, n: usize, d: f64) -> Vec<P2> {
        let centres = [[hi[0] - r, lo[1] + r], [hi[0] - r, hi[1] - r], [lo[0] + r, hi[1] - r], [lo[0] + r, lo[1] + r]];
        let steps = if r > 0.0 { n } else { 0 };
        let corner = |(q, c): (usize, &P2)| {
            let c = *c;
            (0..=steps)
                .map(|i| {
                    if steps == 0 {
                        // A mitre: the corner moves in along the diagonal.
                        let (x, y) = [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)][q];
                        return [c[0] + x * d, c[1] + y * d];
                    }
                    let a = PI / 2.0 * (q as f64 - 1.0 + i as f64 / steps as f64);
                    [c[0] + (r - d) * a.cos(), c[1] + (r - d) * a.sin()]
                })
                .collect::<Vec<P2>>()
        };
        centres.iter().enumerate().flat_map(corner).collect()
    }

    fn at(p: P2, z: f64) -> Vec3 {
        [p[0], p[1], z]
    }

    /// The wall between two rings of matching corners, `lower` under `upper` (counter-clockwise
    /// rings face out).
    fn band(out: &mut Vec<[Vec3; 3]>, lower: (&[P2], f64), upper: (&[P2], f64)) {
        let n = lower.0.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = (at(lower.0[i], lower.1), at(lower.0[j], lower.1));
            let (c, d) = (at(upper.0[j], upper.1), at(upper.0[i], upper.1));
            out.extend([[a, b, c], [a, c, d]]);
        }
    }

    /// A 40 x 30 x 10 block with corners of radius 4, its top rim treated by `steps`.
    fn block(steps: &Steps) -> Mesh {
        let ring = |d: f64| outline([0.0, 0.0], [40.0, 30.0], 4.0, 8, d);
        let mut out = Vec::new();
        let foot = ring(0.0);
        for [a, b, c] in crate::synth::triangulate(&foot, &[]) {
            out.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        let mut below = (foot, 0.0);
        for (drop, reach) in steps {
            let next = (ring(*reach), 10.0 - drop);
            band(&mut out, (&below.0, below.1), (&next.0, next.1));
            below = next;
        }
        for t in crate::synth::triangulate(&below.0, &[]) {
            out.push(t.map(|p| at(p, 10.0)));
        }
        Mesh::new(out)
    }

    /// A sharp 40 x 30 x 10 block with a 24 x 14 pocket 6 deep, corners of radius `r`: its floor
    /// rounded by `steps`.
    fn pocketed(r: f64, steps: &Steps) -> Mesh {
        let ring = |d: f64| outline([8.0, 8.0], [32.0, 22.0], r, 8, d);
        let block = outline([0.0, 0.0], [40.0, 30.0], 0.0, 0, 0.0);
        let mut out = Vec::new();
        for [a, b, c] in crate::synth::triangulate(&block, &[]) {
            out.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        band(&mut out, (&block, 0.0), (&block, 10.0));
        let mouth = ring(0.0);
        let turned = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
        for t in crate::synth::triangulate(&block, std::slice::from_ref(&mouth)) {
            out.push(t.map(|p| at(p, 10.0)));
        }
        let mut above = (turned(&mouth), 10.0);
        for (rise, reach) in steps {
            let next = (turned(&ring(*reach)), 4.0 + rise);
            band(&mut out, (&next.0, next.1), (&above.0, above.1));
            above = next;
        }
        for t in crate::synth::triangulate(&turned(&above.0), &[]) {
            out.push(t.map(|p| at(p, 4.0)));
        }
        Mesh::new(out)
    }

    /// Flat faces, each given by its corners counter-clockwise seen from outside.
    fn solid(faces: &[Vec<Vec3>]) -> Mesh {
        let mut out = Vec::new();
        for face in faces {
            let n = (1..face.len() - 1).map(|i| cross(sub(face[i], face[0]), sub(face[i + 1], face[0])));
            let n = n.fold([0.0; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
            let k = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).expect("three axes");
            let flat: Vec<P2> = face.iter().map(|p| [p[(k + 1) % 3], p[(k + 2) % 3]]).collect();
            let lift =
                |q: P2| *face.iter().zip(&flat).find(|(_, f)| dot2(sub2(**f, q), sub2(**f, q)) < 1e-18).expect("a corner of the face").0;
            let mut ring = flat.clone();
            if n[k] < 0.0 {
                ring.reverse();
            }
            for t in crate::synth::triangulate(&ring, &[]) {
                let [a, b, c] = t.map(lift);
                out.push(if n[k] < 0.0 { [a, c, b] } else { [a, b, c] });
            }
        }
        Mesh::new(out)
    }

    /// A 40 x 30 x 10 step with a block 10 higher from x = 25 (at the front) or `back` (at the back) on, and a
    /// chamfer of `c` along the step's front edge that ends on that block.
    fn ledge(back: f64, c: f64) -> Mesh {
        // Where the block's side stands at the depth y.
        let side = |y: f64| 25.0 + (back - 25.0) * y / 30.0;
        let (low, high) = ([side(0.0), 0.0, 10.0 - c], [side(c), c, 10.0]);
        solid(&[
            vec![[0.0, 0.0, 0.0], [0.0, 30.0, 0.0], [40.0, 30.0, 0.0], [40.0, 0.0, 0.0]],
            vec![[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 0.0, 20.0], [25.0, 0.0, 20.0], low, [0.0, 0.0, 10.0 - c]],
            vec![[0.0, 0.0, 10.0 - c], low, high, [0.0, c, 10.0]],
            vec![[0.0, c, 10.0], high, [back, 30.0, 10.0], [0.0, 30.0, 10.0]],
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 10.0 - c], [0.0, c, 10.0], [0.0, 30.0, 10.0], [0.0, 30.0, 0.0]],
            vec![[25.0, 0.0, 20.0], [back, 30.0, 20.0], [back, 30.0, 10.0], high, low],
            vec![[25.0, 0.0, 20.0], [40.0, 0.0, 20.0], [40.0, 30.0, 20.0], [back, 30.0, 20.0]],
            vec![[40.0, 0.0, 0.0], [40.0, 30.0, 0.0], [40.0, 30.0, 20.0], [40.0, 0.0, 20.0]],
            vec![[0.0, 30.0, 0.0], [0.0, 30.0, 10.0], [back, 30.0, 10.0], [back, 30.0, 20.0], [40.0, 30.0, 20.0], [40.0, 30.0, 0.0]],
        ])
    }

    #[test]
    fn a_chamfer_ending_on_a_higher_block_is_taken_out_of_its_wall() {
        // The block square to the edge, leaning away from it and leaning over it.
        for back in [25.0, 33.0, 18.0] {
            let core = core_of(&ledge(back, 2.0)).expect("a chamfer along one edge");
            let [rim] = &core.rims[..] else { panic!("{:?}", core.rims) };
            assert_eq!(rim.kind, RimKind::Chamfer { level: 2.0, upright: 2.0 }, "{back}");
            assert!(!rim.stops_short && rim.sides.len() == 1, "{rim:?}");
            let sharp = 40.0 * 30.0 * 10.0 + 10.0 * 30.0 * f64::midpoint(15.0, 40.0 - back);
            assert!((core.mesh.volume() - sharp).abs() < 1e-6, "{back}: {}", core.mesh.volume());
        }
    }

    #[test]
    fn a_chamfer_ending_on_a_slanted_block_is_recognised() {
        let mesh = crate::stl::parse(include_bytes!("../../../plugin/revmesh/tests/ledge.stl")).expect("parses");
        let found = crate::recognize::recognize(&mesh);
        let Recognition::Blended { rims, volume, .. } = &found else { panic!("{found:?}") };
        let [rim] = &rims[..] else { panic!("{rims:?}") };
        // Along the front and round the corner to the left, sharp where the block stands.
        assert!(matches!(rim.kind, RimKind::Chamfer { level, .. } if (level - 0.8).abs() < 1e-3), "{rim:?}");
        assert_eq!((rim.sides.len(), rim.stops_short), (2, false), "{rim:?}");
        assert!((volume - mesh.volume()).abs() < 1e-3 * mesh.volume(), "{volume}");
    }

    #[test]
    fn an_edge_a_cut_took_away_is_not_treated() {
        // Read as an outline and cuts, the chamfer along the front is cut out already: the design
        // must not chamfer the edge that is gone.
        let mesh = crate::stl::parse(include_bytes!("../tests/data/ledge-cuts.stl")).expect("parses");
        let found = crate::recognize::recognize(&mesh);
        let Recognition::Combined { spec, .. } = &found else { panic!("{found:?}") };
        assert!(spec.top_edge.is_none() && spec.bottom_edge.is_none(), "{spec:?}");
    }

    #[test]
    fn a_chamfer_stopping_midway_along_an_edge_stays() {
        // A dent in a block's upper edge: the chamfer of the whole edge would cut away more.
        let dent = solid(&[
            vec![[0.0, 0.0, 0.0], [0.0, 30.0, 0.0], [40.0, 30.0, 0.0], [40.0, 0.0, 0.0]],
            vec![[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 0.0, 10.0], [25.0, 0.0, 10.0], [25.0, 0.0, 8.0], [0.0, 0.0, 8.0]],
            vec![[0.0, 0.0, 8.0], [25.0, 0.0, 8.0], [25.0, 2.0, 10.0], [0.0, 2.0, 10.0]],
            vec![[25.0, 0.0, 8.0], [25.0, 0.0, 10.0], [25.0, 2.0, 10.0]],
            vec![[0.0, 2.0, 10.0], [25.0, 2.0, 10.0], [25.0, 0.0, 10.0], [40.0, 0.0, 10.0], [40.0, 30.0, 10.0], [0.0, 30.0, 10.0]],
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 8.0], [0.0, 2.0, 10.0], [0.0, 30.0, 10.0], [0.0, 30.0, 0.0]],
            vec![[40.0, 0.0, 0.0], [40.0, 30.0, 0.0], [40.0, 30.0, 10.0], [40.0, 0.0, 10.0]],
            vec![[0.0, 30.0, 0.0], [0.0, 30.0, 10.0], [40.0, 30.0, 10.0], [40.0, 30.0, 0.0]],
        ]);
        assert!(core_of(&dent).is_none(), "no edge of the sharp block is chamfered");
    }

    fn closed(mesh: &Mesh) -> bool {
        crate::sharp_core::closes_like(&mesh.triangles, std::iter::empty())
    }

    fn core_of(mesh: &Mesh) -> Option<RimCore> {
        assert!(closed(mesh), "the test part is closed");
        let core = rim_core(mesh, 1e-3, &Budget::unlimited())?;
        assert!(closed(&core.mesh), "the core is closed");
        // What the blends add is what the core lacks.
        let added: f64 = core.rims.iter().map(|r| r.volume).sum();
        assert!((core.mesh.volume() + added - mesh.volume()).abs() < 1e-6 * mesh.volume(), "{} + {added}", core.mesh.volume());
        Some(core)
    }

    /// The rim blends along Z and the radii of the others: with the rim sharp, the upright
    /// corners are blends seen from the sides.
    fn by_axis(rims: &[RimBlend]) -> (Vec<&RimBlend>, Vec<f64>) {
        let radius = |r: &RimBlend| if let RimKind::Round { radius } = r.kind { (radius * 1e3).round() / 1e3 } else { 0.0 };
        (rims.iter().filter(|r| r.axis == 2).collect(), rims.iter().filter(|r| r.axis != 2).map(radius).collect())
    }

    #[test]
    fn a_rounded_outline_with_a_rounded_rim_maps_to_its_sharp_rim() {
        let core = core_of(&block(&round_steps(2.0, 6))).expect("a rim blend");
        let (along_z, uprights) = by_axis(&core.rims);
        let [rim] = along_z[..] else { panic!("{:?}", core.rims) };
        assert_eq!(uprights, [4.0; 4]);
        assert!(matches!(rim.kind, RimKind::Round { radius } if (radius - 2.0).abs() < 1e-6), "{rim:?}");
        assert_eq!((rim.axis, rim.face_up, rim.concave), (2, true, false));
        assert!((core.mesh.volume() - 12_000.0).abs() < 1e-6, "{}", core.mesh.volume());
        // Four straight sides and four corners, each picked on the sharp rim.
        let picks = rim.picks();
        assert_eq!(picks.len(), 8);
        for p in &picks {
            assert!((p[2] - 10.0).abs() < 1e-9, "{p:?}");
            let q = [p[0].min(40.0 - p[0]), p[1].min(30.0 - p[1])];
            let off = if q[0] < 4.0 && q[1] < 4.0 { (4.0 - q[0]).hypot(4.0 - q[1]) - 4.0 } else { q[0].min(q[1]) };
            assert!(off.abs() < 1e-6, "{p:?} is off the rim by {off}");
        }
    }

    #[test]
    fn a_chamfered_rim_keeps_its_two_sizes() {
        let core = core_of(&block(&vec![(1.5, 0.0), (0.0, 1.0)])).expect("a rim blend");
        let (along_z, uprights) = by_axis(&core.rims);
        let [rim] = along_z[..] else { panic!("{:?}", core.rims) };
        assert_eq!(uprights, [4.0; 4]);
        let RimKind::Chamfer { level, upright } = rim.kind else { panic!("{rim:?}") };
        assert!((level - 1.0).abs() < 1e-6 && (upright - 1.5).abs() < 1e-6, "{rim:?}");
        assert!((core.mesh.volume() - 12_000.0).abs() < 1e-6);
    }

    /// A chamfer's first distance runs along whichever face looks up most: across X or Y that
    /// changes from side to side round the rim, so two sizes there are no one feature.
    #[test]
    fn a_sideways_rim_is_chamfered_evenly_or_not_at_all() {
        let chamfers = |steps: Steps, turns: usize| -> Vec<(usize, f64, f64)> {
            let turned = |p: Vec3| [0, 1, 2].map(|i| p[(i + turns) % 3]);
            let mesh = Mesh::new(block(&steps).triangles.into_iter().map(|t| t.map(turned)).collect());
            let rims = core_of(&mesh).map_or(Vec::new(), |core| core.rims);
            let size = |r: &RimBlend| if let RimKind::Chamfer { level, upright } = r.kind { Some((r.axis, level, upright)) } else { None };
            rims.iter().filter_map(size).collect()
        };
        for (turns, axis) in [(1, 1), (2, 0)] {
            assert_eq!(chamfers(vec![(1.5, 0.0), (0.0, 1.0)], turns), []);
            let even = chamfers(vec![(1.5, 0.0), (0.0, 1.5)], turns);
            assert!(matches!(even[..], [(k, a, b)] if k == axis && (a - 1.5).abs() < 1e-6 && (b - 1.5).abs() < 1e-6), "{even:?}");
        }
    }

    #[test]
    fn a_pockets_rounded_floor_is_an_inside_corner() {
        for r in [3.0, 0.0] {
            let core = core_of(&pocketed(r, &round_steps(1.5, 6))).expect("a rim blend");
            let (along_z, uprights) = by_axis(&core.rims);
            let [rim] = along_z[..] else { panic!("{:?}", core.rims) };
            assert_eq!(uprights, [0.0; 0]);
            assert!(rim.concave && rim.face_up && rim.volume > 0.0, "{rim:?}");
            assert_eq!(rim.picks().len(), if r > 0.0 { 8 } else { 4 });
            let pocket = crate::geom2d::signed_area(&outline([8.0, 8.0], [32.0, 22.0], r, 8, 0.0));
            assert!((core.mesh.volume() - (12_000.0 - 6.0 * pocket)).abs() < 1e-6, "{}", core.mesh.volume());
        }
    }

    #[test]
    fn a_rim_off_its_profile_stays() {
        // One level of the round pushed 0.1 mm out.
        let mut steps = round_steps(2.0, 6);
        steps[3].1 -= 0.1;
        assert!(core_of(&block(&steps)).is_none());
        // A part without any blend.
        assert!(core_of(&block(&vec![(0.0, 0.0)])).is_none());
    }

    #[test]
    fn a_cancelled_run_takes_nothing_out() {
        assert!(rim_core(&block(&round_steps(2.0, 6)), 1e-3, &Budget::new(1, || true)).is_none());
    }

    /// `rim-blends.stl` (SolidCraft 0.80.0 from `tests/data/rim-blends-source.json`, blind part
    /// rim-002 of seed 14): a 107.9 x 26.1 x 10.7 block with upright corners of 1.6 and three
    /// pockets, two with rounded corners, chamfered at two mouths and all three floors. Its corner
    /// walls are meshed freely and unevenly.
    #[test]
    fn chamfered_pockets_with_rounded_corners_are_recognised() {
        let mesh = crate::stl::parse(include_bytes!("../../../plugin/revmesh/tests/rim-blends.stl")).expect("parses");
        let found = crate::recognize::recognize(&mesh);
        let Recognition::Blended { inner, rounds, rings, rims, corners, bevels: None, volume } = &found else { panic!("{found:?}") };
        let Recognition::Plate { plate, .. } = &**inner else { panic!("{inner:?}") };
        assert_eq!(plate.pockets.len(), 3, "{plate:?}");
        assert_eq!((rounds.len() + corners.len(), rings.len(), rims.len()), (12, 0, 5), "{rounds:?} {corners:?} {rims:?}");
        assert_eq!(rims.iter().filter(|r| r.concave).count(), 3);
        let mut sizes: Vec<f64> =
            rims.iter().map(|r| if let RimKind::Chamfer { level, .. } = r.kind { (level * 100.0).round() / 100.0 } else { 0.0 }).collect();
        sizes.sort_by(f64::total_cmp);
        assert_eq!(sizes, [0.4, 0.9, 1.1, 1.2, 1.9]);
        assert!(crate::check::volume_matches(*volume, mesh.volume()));
    }
}
