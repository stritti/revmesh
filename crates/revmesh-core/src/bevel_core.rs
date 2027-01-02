//! The sharp core of a part whose edges are chamfered into its corners (roadmap 11.4, RM-064): where three
//! or more equal chamfers meet, every chamfer of that size is replaced by the faces beside it, extended to
//! the sharp edge they meet in. [`crate::rim_core`] takes the chamfers round one face at a time and needs
//! walls standing along an axis beside them; round a corner each chamfer ends on another one instead, and
//! the part is left as a block with a slanted cut along every edge.
//!
//! A chamfer is a flat strip between two flat faces whose normal halves the angle between theirs, its two
//! long sides as far from the edge the faces meet in: the distance. Each corner of a strip is moved to where
//! the faces it belongs to meet, those it lies on and those beside the strips it lies on. Two faces meet in
//! the sharp edge, three in the sharp corner. The strips and the small facets closing the corners fall flat
//! that way, and the faces grow in their own planes. A map of corners keeps a closed mesh closed.
//!
//! CAD programs close such a corner in one of two ways ([`BevelCorner`]): the chamfers run on until they
//! meet in a point, or a small facet cuts the corner off.
//!
//! Along a rounded wall a chamfer is a band of cone facets, no flat strip. There [`crate::rim_core`] takes
//! the chamfers round the faces first, all of one distance, and those left standing between the walls
//! follow, which are flat and run from face to face by then.
//!
//! Nothing is guessed: with a corner its faces do not meet in, a facet turned over, or corners of both kinds
//! the mesh stays as it is, and the design is held against the mesh like any other.

// The geometry reads as in the module docs: normals n, points p, q, distance d.
#![allow(clippy::many_single_char_names)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::rim_core::RimKind;
use crate::surface::{Facet, corner_key, facets};

type Key = [i64; 3];

/// Facets whose normals agree this closely (the cosine, 0.08°) across a shared edge are one face.
const FLAT: f64 = 1.0 - 1e-6;

/// The faces beside a chamfer turn by at least this much (the cosine of 20°) and at most by its negative.
const TURN: f64 = 0.94;

/// A chamfer's normal halves the angle between its faces within this (the cosine of 0.5°).
const HALF: f64 = 1.0 - 4e-5;

/// Chamfers belong together when their distances agree within this (mm), or within a 200th.
const SAME: f64 = 0.01;

/// A mesh with more facets than this is not searched: chamfers are few and large.
const MAX_FACETS: usize = 200_000;

/// At most this many distances are tried, the most frequent first.
const MAX_SIZES: usize = 4;

/// How the chamfers of one size close the corners they meet in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BevelCorner {
    /// They run on until they meet in a point.
    Mitre,
    /// A small facet cuts the corner off.
    Facet,
}

/// The chamfers taken out, all of one distance.
#[derive(Debug, Clone, PartialEq)]
pub struct Bevels {
    /// The distance from the sharp edge along both faces.
    pub distance: f64,
    /// How they close the corners.
    pub corner: BevelCorner,
    /// A point on each sharp edge to pick it by.
    pub picks: Vec<Vec3>,
    /// Whether an edge goes on beyond its chamfer without a corner: the chamfer must not follow it.
    pub stops_short: bool,
}

impl Bevels {
    /// Appends the chamfers to the sharp core's `design`, as one feature with one distance.
    pub fn push(&self, design: &mut crate::design::Design) {
        let param = "edge_chamfer";
        design.params.push(crate::design::Param::user(param, crate::mesh::snap_round(self.distance)));
        let kind = crate::design::FeatureKind::Chamfer {
            edge_names: vec![],
            edges: self.picks.iter().map(|p| p.map(crate::mesh::snap_mm)).collect(),
            distance: param.into(),
            corner: (self.corner == BevelCorner::Facet).then_some("chamfer"),
            distance2: None,
            tangent_chain: self.stops_short.then_some(false),
        };
        design.push_feature("EdgeChamfer".to_owned(), vec![], kind);
    }
}

/// The part without its chamfers, and the chamfers taken out.
#[derive(Debug, Clone)]
pub struct BevelCore {
    /// The closed mesh with sharp edges.
    pub mesh: Mesh,
    /// The chamfers.
    pub bevels: Bevels,
}

/// A flat face of the mesh: its plane and the faces across its border, each with the longest edge shared.
struct Flat {
    normal: Vec3,
    offset: f64,
    beside: BTreeMap<usize, Vec3>,
    corners: BTreeSet<Key>,
}

/// A strip that may be a chamfer: the faces beside it and its distance.
#[derive(Clone, Copy)]
struct Strip {
    faces: [usize; 2],
    distance: f64,
}

/// The mesh's corners and faces.
struct Shape {
    facets: Vec<Facet>,
    /// The face of each facet.
    face: Vec<usize>,
    flats: Vec<Flat>,
    at: HashMap<Key, Vec3>,
    /// The faces at each corner.
    around: HashMap<Key, BTreeSet<usize>>,
}

impl Shape {
    fn new(mesh: &Mesh) -> Option<Self> {
        let facets = facets(mesh);
        if facets.len() > MAX_FACETS || facets.iter().any(|f| !f.1[0].is_finite()) {
            return None;
        }
        let keys: Vec<[Key; 3]> = facets.iter().map(|f| f.0.map(corner_key)).collect();
        let mut sides: HashMap<(Key, Key), usize> = HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            for e in 0..3 {
                // Each edge once each way: a closed surface without touching edges.
                if sides.insert((k[e], k[(e + 1) % 3]), i).is_some() {
                    return None;
                }
            }
        }
        let across = |i: usize, e: usize| sides.get(&(keys[i][(e + 1) % 3], keys[i][e])).copied();
        let mut face = vec![usize::MAX; facets.len()];
        let mut flats = Vec::new();
        for first in 0..facets.len() {
            if face[first] != usize::MAX {
                continue;
            }
            let id = flats.len();
            let (mut open, mut members) = (vec![first], Vec::new());
            face[first] = id;
            while let Some(i) = open.pop() {
                members.push(i);
                for e in 0..3 {
                    let j = across(i, e)?;
                    if face[j] == usize::MAX && dot(facets[j].1, facets[first].1) > FLAT {
                        face[j] = id;
                        open.push(j);
                    }
                }
            }
            let sum = members.iter().fold([0.0; 3], |s: Vec3, &i| {
                let t = &facets[i].0;
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                [s[0] + n[0], s[1] + n[1], s[2] + n[2]]
            });
            let normal = sum.map(|c| c / length(sum));
            let corners: BTreeSet<Key> = members.iter().flat_map(|&i| keys[i]).collect();
            let points = members.iter().flat_map(|&i| facets[i].0);
            let offset = points.map(|p| dot(normal, p)).sum::<f64>() / (3 * members.len()) as f64;
            flats.push(Flat { normal, offset, beside: BTreeMap::new(), corners });
        }
        for i in 0..facets.len() {
            for e in 0..3 {
                let j = across(i, e)?;
                if face[i] != face[j] {
                    let side = sub(facets[i].0[(e + 1) % 3], facets[i].0[e]);
                    let longest = flats[face[i]].beside.entry(face[j]).or_insert(side);
                    if length(side) > length(*longest) {
                        *longest = side;
                    }
                }
            }
        }
        let at = facets.iter().zip(&keys).flat_map(|(f, k)| k.iter().copied().zip(f.0)).collect();
        let mut around: HashMap<Key, BTreeSet<usize>> = HashMap::new();
        for (k, &f) in keys.iter().zip(&face) {
            for corner in k {
                around.entry(*corner).or_default().insert(f);
            }
        }
        Some(Self { facets, face, flats, at, around })
    }

    /// The ways to read face `id` as a chamfer between two of the faces beside it, the longest first. A short
    /// one between two others can be read along them as well, across its ends.
    fn strips(&self, id: usize) -> Vec<Strip> {
        let flat = &self.flats[id];
        let mut found: Vec<(f64, Strip)> = Vec::new();
        let beside: Vec<(usize, Vec3)> = flat.beside.iter().map(|(&f, &side)| (f, side)).collect();
        for (k, &(a, side_a)) in beside.iter().enumerate() {
            for &(b, side_b) in &beside[k + 1..] {
                let (n, m) = (self.flats[a].normal, self.flats[b].normal);
                let turn = dot(n, m);
                let sum = [n[0] + m[0], n[1] + m[1], n[2] + m[2]];
                if turn.abs() > TURN || dot(sum, flat.normal) < HALF * length(sum) {
                    continue;
                }
                let line = cross(n, m);
                let along = |side: Vec3| length(cross(line, side)) <= 1e-2 * length(line) * length(side);
                if !along(side_a) || !along(side_b) {
                    continue;
                }
                // Along face `a`, square to the edge: from the sharp edge to the strip's side on it.
                let depth = self.sharp_depth(id, a, b);
                let across = length(line);
                let distance = depth.abs() / across;
                if distance > 1e-3 {
                    found.push((length(side_a).min(length(side_b)), Strip { faces: [a, b], distance }));
                }
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.into_iter().map(|(_, strip)| strip).collect()
    }

    /// How far the side strip `id` shares with face `a` lies below face `b`'s plane.
    fn sharp_depth(&self, id: usize, a: usize, b: usize) -> f64 {
        let (flat, on, other) = (&self.flats[id], &self.flats[a], &self.flats[b]);
        let shared: Vec<f64> = flat.corners.intersection(&on.corners).map(|k| other.offset - dot(other.normal, self.at[k])).collect();
        shared.iter().sum::<f64>() / shared.len().max(1) as f64
    }
}

/// The point the planes `ids` of `flats` meet in, or for two planes the point of their line nearest `p`.
/// `None` when they meet in no one point within `tol`.
fn meet(flats: &[Flat], ids: &[usize], p: Vec3, tol: f64) -> Option<Vec3> {
    // The planes that fix a direction the ones before leave open, turned furthest first.
    let mut chosen: Vec<usize> = Vec::new();
    while chosen.len() < 3 {
        let left = |id: usize| {
            let n = flats[id].normal;
            match chosen[..] {
                [] => 1.0,
                [a] => length(cross(flats[a].normal, n)),
                [a, b, ..] => {
                    let line = cross(flats[a].normal, flats[b].normal);
                    dot(line, n).abs() / length(line)
                }
            }
        };
        let Some(next) = ids.iter().copied().filter(|&id| left(id) > 0.05).max_by(|&a, &b| left(a).total_cmp(&left(b)).then(b.cmp(&a)))
        else {
            break;
        };
        chosen.push(next);
    }
    let off = |id: usize, p: Vec3| flats[id].offset - dot(flats[id].normal, p);
    let add = |p: Vec3, v: Vec3, s: f64| [p[0] + s * v[0], p[1] + s * v[1], p[2] + s * v[2]];
    let point = match chosen[..] {
        [a] => add(p, flats[a].normal, off(a, p)),
        [a, b] => {
            let (n, m) = (flats[a].normal, flats[b].normal);
            let c = dot(n, m);
            let (s, t) = ((off(a, p) - c * off(b, p)) / (1.0 - c * c), (off(b, p) - c * off(a, p)) / (1.0 - c * c));
            add(add(p, n, s), m, t)
        }
        [a, b, c] => {
            let (n, m, l) = (flats[a].normal, flats[b].normal, flats[c].normal);
            let (x, y, z) = (cross(m, l), cross(l, n), cross(n, m));
            let det = dot(n, x);
            let (s, t, u) = (flats[a].offset / det, flats[b].offset / det, flats[c].offset / det);
            add(add(x.map(|v| v * s), y, t), z, u)
        }
        _ => return None,
    };
    ids.iter().all(|&id| off(id, point).abs() <= tol).then_some(point)
}

/// The sharp core of `mesh` (see the module docs), or `None` when no corner of it is closed by chamfers.
/// `tol` is the recognisers' fit tolerance.
#[must_use]
pub fn bevel_core(mesh: &Mesh, tol: f64, budget: &crate::budget::Budget) -> Option<BevelCore> {
    let shape = Shape::new(mesh)?;
    let strips: Vec<Vec<Strip>> = (0..shape.flats.len()).map(|id| shape.strips(id)).collect();
    let mut distances: Vec<f64> = strips.iter().flatten().map(|s| s.distance).collect();
    distances.sort_by(f64::total_cmp);
    distances.dedup_by(|d, last| same(*last, *d));
    let mut sizes: Vec<BTreeMap<usize, Strip>> =
        distances.into_iter().map(|d| of_size(&strips, d)).filter(|strips| strips.len() >= 3).collect();
    // The part's own chamfers are its most frequent ones.
    sizes.sort_by_key(|strips| std::cmp::Reverse(strips.len()));
    sizes.truncate(MAX_SIZES);
    sizes
        .iter()
        .find_map(|strips| all_flat(&shape, strips, tol))
        .or_else(|| [2, 0, 1].into_iter().find_map(|k| round_faces(mesh, k, tol, budget)))
}

fn same(d: f64, e: f64) -> bool {
    (d - e).abs() <= SAME.max(d / 200.0)
}

/// The faces that read as chamfers of distance `d`.
fn of_size(strips: &[Vec<Strip>], d: f64) -> BTreeMap<usize, Strip> {
    strips.iter().enumerate().filter_map(|(id, s)| s.iter().find(|s| same(d, s.distance)).map(|s| (id, *s))).collect()
}

/// The core when every chamfer is flat: `strips` and the facets closing their corners.
fn all_flat(shape: &Shape, strips: &BTreeMap<usize, Strip>, tol: f64) -> Option<BevelCore> {
    // A facet closing a corner borders chamfers only, and none of them runs along it.
    let bases: BTreeSet<usize> = strips.values().flat_map(|s| s.faces).collect();
    let caps: BTreeSet<usize> = (0..shape.flats.len())
        .filter(|id| !strips.contains_key(id) && !bases.contains(id))
        .filter(|&id| shape.flats[id].beside.len() >= 3 && shape.flats[id].beside.keys().all(|f| strips.contains_key(f)))
        .collect();
    let points = shape.around.values().any(|around| around.iter().filter(|f| strips.contains_key(f)).count() >= 3);
    let corner = match (points, !caps.is_empty()) {
        (true, false) => BevelCorner::Mitre,
        (false, true) => BevelCorner::Facet,
        _ => return None,
    };
    let Folded { mesh, edges, .. } = fold(shape, strips, &caps, tol)?;
    let distance = strips.values().map(|s| s.distance).sum::<f64>() / strips.len() as f64;
    let picks = edges.iter().map(|&(p, q)| middle(p, q)).collect();
    Some(BevelCore { mesh, bevels: Bevels { distance, corner, picks, stops_short: false } })
}

/// The core when chamfers run along rounded walls: those round the faces across the axis `k` taken out by
/// [`crate::rim_core`], then the flat ones between the walls.
fn round_faces(mesh: &Mesh, k: usize, tol: f64, budget: &crate::budget::Budget) -> Option<BevelCore> {
    let rim = crate::rim_core::rim_core_across(mesh, &[k], tol, true, budget)?;
    let mut distances = Vec::with_capacity(rim.rims.len());
    for r in &rim.rims {
        let RimKind::Chamfer { level, upright } = r.kind else { return None };
        distances.extend([level, upright]);
    }
    let distance = distances.iter().sum::<f64>() / distances.len() as f64;
    if !distances.iter().all(|&d| same(distance, d)) {
        return None;
    }
    let shape = Shape::new(&rim.mesh)?;
    let all: Vec<Vec<Strip>> = (0..shape.flats.len()).map(|id| shape.strips(id)).collect();
    let strips = of_size(&all, distance);
    let Folded { mesh: core, moved, edges } = fold(&shape, &strips, &BTreeSet::new(), tol)?;
    // The rims' sides along the strips are gone, those beside them reach the sharp corner.
    let to = |p: &Vec3| moved.get(&corner_key(*p)).copied().unwrap_or(*p);
    let mut rims = rim.rims;
    let mut ends: HashMap<Key, usize> = HashMap::new();
    for side in rims.iter_mut().flat_map(|r| &mut r.sides) {
        for p in side.iter_mut() {
            *p = to(p);
        }
        side.dedup_by_key(|p| corner_key(*p));
        if let [first, .., last] = side[..] {
            for end in [first, last] {
                *ends.entry(corner_key(end)).or_default() += 1;
            }
        }
    }
    // Three chamfers meet where a strip's edge ends between two sides of a rim.
    let corners: Vec<(Vec3, usize)> = edges
        .iter()
        .zip(strips.keys())
        .flat_map(|(&(p, q), &id)| [(p, id), (q, id)])
        .filter(|(p, _)| ends.get(&corner_key(*p)).is_some_and(|&n| n >= 2))
        .collect();
    if corners.is_empty() {
        return None;
    }
    // Where chamfers meet in a point, it lies below all three faces; the corners of a facet lie on one each.
    let rim_face = |p: Vec3| rims.iter().find(|r| r.sides.iter().flatten().any(|q| corner_key(*q) == corner_key(p)));
    let vertices: Vec<Vec3> = mesh.triangles.iter().flatten().copied().collect();
    let met = corners.iter().filter(|(p, id)| {
        let Some(rim) = rim_face(*p) else { return false };
        vertices.iter().any(|v| {
            let off = sub(*v, *p);
            length(off) < 2.0 * distance
                && off[rim.axis].abs() > 0.1 * distance
                && strips[id].faces.iter().all(|&f| dot(off, shape.flats[f].normal).abs() > 0.1 * distance)
        })
    });
    let corner = match met.count() {
        0 => BevelCorner::Facet,
        n if n == corners.len() => BevelCorner::Mitre,
        _ => return None,
    };
    let stops_short = rims.iter().any(|r| r.stops_short);
    let picks = edges.iter().map(|&(p, q)| middle(p, q)).chain(rims.iter().flat_map(crate::rim_core::RimBlend::picks)).collect();
    Some(BevelCore { mesh: core, bevels: Bevels { distance, corner, picks, stops_short } })
}

fn middle(p: Vec3, q: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| f64::midpoint(p[k], q[k]))
}

/// A mesh with chamfers folded into the sharp edges.
struct Folded {
    mesh: Mesh,
    /// Where the chamfers' corners went.
    moved: HashMap<Key, Vec3>,
    /// The sharp edge of each chamfer, from one end to the other.
    edges: Vec<(Vec3, Vec3)>,
}

/// The mesh of `shape` without the chamfers `strips` and the facets `caps` that close their corners.
fn fold(shape: &Shape, strips: &BTreeMap<usize, Strip>, caps: &BTreeSet<usize>, tol: f64) -> Option<Folded> {
    if strips.is_empty() || strips.values().flat_map(|s| s.faces).any(|id| strips.contains_key(&id)) {
        return None;
    }
    // Where each corner of a chamfer goes, the same point for the same faces.
    let mut meets: HashMap<Vec<usize>, Vec3> = HashMap::new();
    let mut moved: HashMap<Key, Vec3> = HashMap::new();
    for (&key, around) in &shape.around {
        let on: Vec<&Strip> = around.iter().filter_map(|f| strips.get(f)).collect();
        if on.is_empty() {
            continue;
        }
        let faces = around.iter().copied().filter(|f| !strips.contains_key(f) && !caps.contains(f));
        let ids: Vec<usize> = faces.chain(on.iter().flat_map(|s| s.faces)).collect::<BTreeSet<_>>().into_iter().collect();
        let p = shape.at[&key];
        let to = if let Some(to) = meets.get(&ids) {
            *to
        } else {
            let to = meet(&shape.flats, &ids, p, tol)?;
            // Two faces meet in a line: each corner has its own place on it.
            let n = shape.flats[ids[0]].normal;
            let line = ids[1..].iter().map(|&f| cross(n, shape.flats[f].normal)).find(|l| length(*l) > 1e-3);
            if line.is_some_and(|l| ids.iter().any(|&f| dot(l, shape.flats[f].normal).abs() > 0.05 * length(l))) {
                meets.insert(ids, to);
            }
            to
        };
        moved.insert(key, to);
    }
    let to = |p: Vec3| moved.get(&corner_key(p)).copied().unwrap_or(p);
    let mut out = Vec::with_capacity(shape.facets.len());
    for (i, (tri, normal)) in shape.facets.iter().enumerate() {
        let new = tri.map(to);
        let n = cross(sub(new[1], new[0]), sub(new[2], new[0]));
        let flat = strips.contains_key(&shape.face[i]) || caps.contains(&shape.face[i]);
        // A face only grows: none of its facets may turn over.
        if !flat && dot(n, *normal) < -tol * tol {
            return None;
        }
        out.push(new);
    }
    let mesh = Mesh::new(crate::sharp_core::split_slivers(out, 1e-3 * tol));
    if !crate::sharp_core::closes_like(&mesh.triangles, std::iter::empty()) {
        return None;
    }
    let mut edges = Vec::with_capacity(strips.len());
    for (&id, strip) in strips {
        let [a, b] = strip.faces.map(|f| shape.flats[f].normal);
        let line = cross(a, b);
        let ends = |k: &Key| (dot(line, moved[k]), moved[k]);
        let (mut lo, mut hi) = ((f64::INFINITY, [0.0; 3]), (f64::NEG_INFINITY, [0.0; 3]));
        for end in shape.flats[id].corners.iter().map(ends) {
            lo = if end.0 < lo.0 { end } else { lo };
            hi = if end.0 > hi.0 { end } else { hi };
        }
        edges.push((lo.1, hi.1));
    }
    Some(Folded { mesh, moved, edges })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;
    use crate::geom2d::P2;
    use crate::recognize::Recognition;

    /// A corner of a convex outline, running counter-clockwise: where its sides meet, and its round.
    type Corner = (P2, Option<f64>);

    /// A prism `height` high, with chamfers of `d` along every edge. A rounded corner has no upright edge; its
    /// face's border has fewer chords than its wall, as CAD programs mesh a cone.
    fn bevelled(corners: &[Corner], height: f64, d: f64, style: BevelCorner) -> Mesh {
        let unit = |a: P2, b: P2| {
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        let n = corners.len();
        let mut tris: Vec<[Vec3; 3]> = Vec::new();
        let mut inner: Vec<P2> = Vec::new();
        let mut outer: Vec<P2> = Vec::new();
        // Of the band round the top face: corners as (plan, height above its lower border).
        let mut band: Vec<[(P2, f64); 3]> = Vec::new();
        let mut ends: Vec<[P2; 4]> = Vec::new();
        for (i, &(p, round)) in corners.iter().enumerate() {
            let (u, v) = (unit(corners[(i + n - 1) % n].0, p), unit(p, corners[(i + 1) % n].0));
            let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            let (arc_out, arc_in): (Vec<P2>, Vec<P2>) = if let Some(r) = round {
                let t = r * (turn / 2.0).tan();
                let centre = [p[0] - t * u[0] - r * u[1], p[1] - t * u[1] + r * u[0]];
                let first = (-u[0]).atan2(u[1]);
                let arc = |r: f64, chords: u32| {
                    (0..=chords)
                        .map(|k| first + turn * f64::from(k) / f64::from(chords))
                        .map(|a| [centre[0] + r * a.cos(), centre[1] + r * a.sin()])
                        .collect::<Vec<P2>>()
                };
                (arc(r, 10), arc(r - d, 9))
            } else {
                let w = d * (turn / 2.0).tan();
                let q = [p[0] - w * u[0] - d * u[1], p[1] - w * u[1] + d * u[0]];
                (vec![[p[0] - d * u[0], p[1] - d * u[1]], [p[0] + d * v[0], p[1] + d * v[1]]], vec![q])
            };
            if round.is_some() {
                let (mut a, mut b) = (0, 0);
                while a + 1 < arc_out.len() || b + 1 < arc_in.len() {
                    if b * (arc_out.len() - 1) >= a * (arc_in.len() - 1) && a + 1 < arc_out.len() {
                        band.push([(arc_in[b], d), (arc_out[a], 0.0), (arc_out[a + 1], 0.0)]);
                        a += 1;
                    } else {
                        band.push([(arc_in[b], d), (arc_out[a], 0.0), (arc_in[b + 1], d)]);
                        b += 1;
                    }
                }
            } else {
                let (q, a, b) = ((arc_in[0], d), (arc_out[0], 0.0), (arc_out[1], 0.0));
                if style == BevelCorner::Facet {
                    band.push([q, a, b]);
                } else {
                    // The planes of the chamfers under the face and of the upright one.
                    let s = [u[0] - v[0], u[1] - v[1]].map(|c| c / (2.0 * (turn / 2.0).sin()));
                    let flat = |normal: Vec3, through: Vec3| Flat {
                        normal,
                        offset: dot(normal, through),
                        beside: BTreeMap::new(),
                        corners: BTreeSet::new(),
                    };
                    let half = std::f64::consts::FRAC_1_SQRT_2;
                    let planes = [
                        flat([half * u[1], -half * u[0], half], [q.0[0], q.0[1], d]),
                        flat([half * v[1], -half * v[0], half], [q.0[0], q.0[1], d]),
                        flat([s[0], s[1], 0.0], [a.0[0], a.0[1], 0.0]),
                    ];
                    let m = meet(&planes, &[0, 1, 2], [0.0; 3], 1e-9).expect("a corner");
                    let m = ([m[0], m[1]], m[2]);
                    band.extend([[q, a, m], [a, b, m], [b, q, m]]);
                }
            }
            ends.push([arc_out[0], arc_in[0], arc_out[arc_out.len() - 1], arc_in[arc_in.len() - 1]]);
            outer.extend(arc_out);
            inner.extend(arc_in);
        }
        for i in 0..n {
            let ([_, _, a, q], [b, r, _, _]) = (ends[i], ends[(i + 1) % n]);
            band.extend([[(q, d), (a, 0.0), (b, 0.0)], [(q, d), (b, 0.0), (r, d)]]);
        }
        for t in band {
            tris.push(t.map(|(p, up)| [p[0], p[1], height - d + up]));
            tris.push([t[0], t[2], t[1]].map(|(p, up)| [p[0], p[1], d - up]));
        }
        for i in 1..inner.len() - 1 {
            let (a, b, c) = (inner[0], inner[i], inner[i + 1]);
            tris.push([a, b, c].map(|p| [p[0], p[1], height]));
            tris.push([a, c, b].map(|p| [p[0], p[1], 0.0]));
        }
        for i in 0..outer.len() {
            let (a, b) = (outer[i], outer[(i + 1) % outer.len()]);
            let at = |p: P2, z: f64| [p[0], p[1], z];
            tris.push([at(a, d), at(b, d), at(b, height - d)]);
            tris.push([at(a, d), at(b, height - d), at(a, height - d)]);
        }
        assert!(crate::sharp_core::closes_like(&tris, std::iter::empty()));
        Mesh::new(tris)
    }

    const BOX: [Corner; 4] = [([0.0, 0.0], None), ([30.0, 0.0], None), ([30.0, 20.0], None), ([0.0, 20.0], None)];
    /// Corners turning by 90°, by less and by more.
    const SLANTED: [Corner; 4] = [([0.0, 0.0], None), ([40.0, 0.0], None), ([28.0, 20.0], None), ([0.0, 20.0], None)];
    const ROUNDED: [Corner; 4] = [([0.0, 0.0], None), ([30.0, 0.0], Some(6.0)), ([30.0, 20.0], None), ([0.0, 20.0], None)];

    fn core(mesh: &Mesh) -> Option<BevelCore> {
        bevel_core(mesh, 1e-3, &Budget::unlimited())
    }

    #[test]
    fn chamfers_meeting_in_corners_of_either_kind_come_out_whole() {
        for (corners, volume) in [(&BOX, 30.0 * 20.0 * 10.0), (&SLANTED, 34.0 * 20.0 * 10.0)] {
            for style in [BevelCorner::Mitre, BevelCorner::Facet] {
                let found = core(&bevelled(corners, 10.0, 1.5, style)).unwrap_or_else(|| panic!("{style:?} {volume}"));
                assert_eq!(found.bevels.corner, style);
                assert!((found.bevels.distance - 1.5).abs() < 1e-9);
                assert_eq!(found.bevels.picks.len(), 12);
                assert!((found.mesh.volume() - volume).abs() < 1e-6, "{style:?}: {}", found.mesh.volume());
                let whole = |p: &Vec3| found.bevels.picks.iter().any(|q| length(sub(*p, *q)) < 1e-6);
                assert!(whole(&[0.0, 0.0, 5.0]) && whole(&[0.0, 10.0, 0.0]) && whole(&[0.0, 10.0, 10.0]));
            }
        }
    }

    #[test]
    fn chamfers_round_a_rounded_wall_come_out_with_the_flat_ones() {
        for style in [BevelCorner::Mitre, BevelCorner::Facet] {
            let found = core(&bevelled(&ROUNDED, 10.0, 1.5, style)).unwrap_or_else(|| panic!("{style:?}"));
            assert_eq!(found.bevels.corner, style);
            // Three upright edges, and round each face four straight sides and the round one.
            assert_eq!(found.bevels.picks.len(), 3 + 2 * 5);
            let sharp = bevelled(&ROUNDED, 10.0, 1e-3, style).volume();
            assert!((found.mesh.volume() - sharp).abs() < 0.1, "{style:?}: {} {sharp}", found.mesh.volume());
        }
    }

    #[test]
    fn a_part_without_a_chamfered_corner_stays_as_it_is() {
        let sharp = crate::synth::prism(&BOX.map(|c| c.0), &[], 10.0, [0.0; 3]);
        assert!(core(&sharp).is_none());
        // Chamfers standing between two sharp faces: an outline with its corners cut.
        let cut = [[2.0, 0.0], [28.0, 0.0], [30.0, 2.0], [30.0, 18.0], [28.0, 20.0], [2.0, 20.0], [0.0, 18.0], [0.0, 2.0]];
        assert!(core(&crate::synth::prism(&cut, &[], 10.0, [0.0; 3])).is_none());
        // Chamfers of two sizes meet in no common corner.
        let mut two = bevelled(&BOX, 10.0, 1.5, BevelCorner::Facet);
        for p in two.triangles.iter_mut().flatten().filter(|p| p[2] > 5.0 && p[2] < 9.0) {
            p[2] -= 1.0;
        }
        assert!(core(&Mesh::new(two.triangles)).is_none());
    }

    #[test]
    fn the_design_has_one_chamfer_along_all_edges() {
        for (style, written) in [(BevelCorner::Mitre, None), (BevelCorner::Facet, Some("chamfer"))] {
            let found = crate::recognize::recognize(&bevelled(&SLANTED, 10.0, 1.5, style));
            let Recognition::Blended { inner, bevels: Some(bevels), .. } = &found else { panic!("{found:?}") };
            assert!(matches!(**inner, Recognition::Profile { .. }), "{inner:?}");
            let mut design = crate::design::DesignBuilder::new("part").build();
            bevels.push(&mut design);
            let crate::design::FeatureKind::Chamfer { edges, corner, distance2: None, .. } = &design.features[0].kind else { panic!() };
            assert_eq!((edges.len(), *corner), (12, written));
            assert_eq!(design.params.len(), 1);
            let json = serde_json::to_value(&design.features[0]).expect("JSON");
            assert_eq!(json.get("corner").and_then(|c| c.as_str()), written);
        }
    }
}
