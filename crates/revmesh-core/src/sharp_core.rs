//! The sharp core of a blended part (roadmap 11.4 step 2, RM-034): every constant-radius
//! rolling-ball blend between planar faces — an edge round (a cylinder strip tangent to two
//! faces, convex or concave) or a corner ball (a sphere patch tangent to three) — is replaced by
//! the faces it rounds, extended to the sharp edge or corner they meet in. What is left is a
//! closed mesh of the part without its rounds, which the existing recognisers read as usual; the
//! rounds are reported as [`EdgeRound`]s so the design can fillet them again.
//!
//! The mapping is the rolling ball's central projection (Zhu & Menq 2002, Kós–Martin–Várady
//! 2000): the ball's centre `c` lies at the blend radius `r` from every face it touches, and a
//! blend point `v` maps to where the ray from `c` through `v` first meets one of those faces,
//! `c + r·u / max(u·mᵢ)` with `u` the ray's direction and `mᵢ` each face's normal turned away
//! from `c`. A facet whose corners map onto different faces is split along the faces' bisector
//! through `c` first — those points map onto the sharp edge itself — so every output facet lies
//! on one face. Corners on the blend's boundary are shared with the faces and stay put; corners
//! and split points are mapped once and shared, so the core stays closed.
//!
//! Nothing is guessed: a blend's facets must fit the ball's surface within the fit tolerance at
//! every corner, a corner ball must have the radius of the edge rounds meeting in it, and a
//! connected blend region any facet of which fits no ball between its bordering faces is left as
//! it is (the recognisers then refuse the part as before).

// The geometry reads as in the papers: faces' normals n/m, ball centre c, radius r, points u, v.
#![allow(clippy::many_single_char_names, clippy::too_many_lines, clippy::type_complexity)]

use std::collections::{HashMap, HashSet};

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::surface::{Facet, SurfaceRegion, corner_key};

/// A region at least this many times as wide as its narrowest smooth neighbour is a face.
const FACE_WIDTH_RATIO: f64 = 3.0;

/// A blend region bordered by more faces than this is not searched (bounded work).
const MAX_BORDER_FACES: usize = 48;

/// The most ball fits the face search may try over the whole part — per blend facet, every pair
/// and triple of the region's bordering faces. A part needing more keeps its blends (bounded work
/// in the sandbox, well inside the host's fuel and deadline).
const MAX_FITS: usize = 40_000_000;

/// How many blend facets are fitted between two looks at the cancellation callback.
const CANCEL_EVERY: usize = 512;

/// A facet normal lies in the span of its faces' normals when its distance from that span is at
/// most this.
const SPAN_EPS: f64 = 0.02;

/// A fold is a small part of its face: with facets covering more than this many times the area they
/// add up to, the image lies over itself. (Real folds measured: up to 1.06.)
pub(crate) const MAX_FOLD: f64 = 1.5;

/// A facet whose normal's share of a face's is this close to one lies on the face (0.8°).
const FLAT: f64 = 1e-4;

/// A mitre facet's normal may lie this far outside its three faces' cone (it spans the seam).
const MITRE_EPS: f64 = 0.15;

/// A region's notches have at most this many patch edges (their loops are traced depth first).
const MAX_NOTCH_EDGES: usize = 20_000;

/// The depth-first search for one notch loop takes at most this many steps.
const MAX_NOTCH_STEPS: usize = 200_000;

/// One edge round taken out of the part: the sharp edge it rounded (from `from` to `to`, on the
/// two faces' intersection line), its radius, and whether it is concave (a fillet into a corner)
/// or convex (a rounded outside edge).
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeRound {
    /// The radius.
    pub radius: f64,
    /// Whether the round fills an inside corner.
    pub concave: bool,
    /// One end of the sharp edge.
    pub from: Vec3,
    /// The other end of the sharp edge.
    pub to: Vec3,
    /// The angle the surface turns through across the round (between the two faces' normals),
    /// in radians: a right-angled edge turns `π/2`.
    pub turn: f64,
}

impl EdgeRound {
    /// The middle of the sharp edge — the pick point a fillet re-finds the edge by.
    #[must_use]
    pub fn midpoint(&self) -> Vec3 {
        [f64::midpoint(self.from[0], self.to[0]), f64::midpoint(self.from[1], self.to[1]), f64::midpoint(self.from[2], self.to[2])]
    }

    /// The volume the round takes from the sharp edge (convex) or adds into it (concave): its
    /// cross-section between the sharp corner and the arc, `r²·(tan(φ/2) − φ/2)` for a turn `φ`,
    /// times the edge's length (ends and corners aside).
    #[must_use]
    pub fn volume(&self) -> f64 {
        let half = self.turn / 2.0;
        self.radius * self.radius * (half.tan() - half) * length(sub(self.to, self.from))
    }
}

/// The part with its blends replaced by sharp edges and corners, and the rounds taken out.
#[derive(Debug, Clone)]
pub struct SharpCore {
    /// The closed sharp-cornered mesh.
    pub mesh: Mesh,
    /// The edge rounds taken out, in a deterministic order.
    pub rounds: Vec<EdgeRound>,
    /// How many corner balls were taken out (they come back with the rounds meeting in them).
    pub corners: usize,
}

/// A face bordering a blend region: its unit outward normal and `dot(normal, p)` for its points.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    pub(crate) normal: Vec3,
    pub(crate) offset: f64,
}

/// One blend piece: the faces its ball touches (two for an edge round, three for a corner), the
/// signed radius (positive convex, negative concave) and its facets.
#[derive(Debug, Clone)]
struct Piece {
    comp: usize,
    mitre: bool,
    faces: Vec<usize>,
    r: f64,
    facets: Vec<usize>,
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = length(v);
    (l > 1e-12).then(|| v.map(|c| c / l))
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Vec3, s: f64) -> Vec3 {
    a.map(|c| c * s)
}

/// Solves the 2x2 or 3x3 system `dot(nᵢ, x) = bᵢ` for the point nearest `near` (2 planes: the
/// line's point nearest `near`; 3 planes: the point).
fn centre_point(normals: &[Vec3], rhs: &[f64], near: Vec3) -> Option<Vec3> {
    match normals.len() {
        2 => {
            // x = near + a·n0 + b·n1 with the two plane equations: a 2x2 Gram system.
            let (n0, n1) = (normals[0], normals[1]);
            let g = dot(n0, n1);
            let det = 1.0 - g * g;
            if det.abs() < 1e-9 {
                return None;
            }
            let e0 = rhs[0] - dot(n0, near);
            let e1 = rhs[1] - dot(n1, near);
            let a = (e0 - g * e1) / det;
            let b = (e1 - g * e0) / det;
            Some(add(near, add(scale(n0, a), scale(n1, b))))
        }
        3 => {
            let (a, b, c) = (normals[0], normals[1], normals[2]);
            let det = dot(a, cross(b, c));
            if det.abs() < 1e-9 {
                return None;
            }
            let x = add(add(scale(cross(b, c), rhs[0]), scale(cross(c, a), rhs[1])), scale(cross(a, b), rhs[2]));
            Some(scale(x, 1.0 / det))
        }
        _ => None,
    }
}

/// The ball centre a point `v` of the piece is rolled from: on the centre line (two faces) or
/// the centre point (three), at the signed radius `r` inside every face.
fn ball_centre(faces: &[Face], ids: &[usize], r: f64, v: Vec3) -> Option<Vec3> {
    let normals: Vec<Vec3> = ids.iter().map(|&i| faces[i].normal).collect();
    let rhs: Vec<f64> = ids.iter().map(|&i| faces[i].offset - r).collect();
    centre_point(&normals, &rhs, v)
}

/// The face the ray from `c` through `v` meets first, and where.
fn project(faces: &[Face], ids: &[usize], r: f64, c: Vec3, v: Vec3) -> Option<Vec3> {
    let u = unit(sub(v, c))?;
    let s = r.signum();
    let best = ids.iter().map(|&i| dot(u, scale(faces[i].normal, s))).fold(f64::NEG_INFINITY, f64::max);
    if best <= 1e-6 {
        return None;
    }
    Some(add(c, scale(u, r.abs() / best)))
}

/// The worst distance of `pts` from the piece's ball surface at radius `r`.
fn ball_residual(faces: &[Face], ids: &[usize], r: f64, pts: &[Vec3]) -> f64 {
    let mut worst = 0.0_f64;
    for &p in pts {
        let Some(c) = ball_centre(faces, ids, r, p) else { return f64::INFINITY };
        worst = worst.max((length(sub(p, c)) - r.abs()).abs());
    }
    worst
}

/// How well facet normal `n` lies in the cone of the faces' normals `ids`: the coefficients of
/// `n` in that basis must all be at least `-SPAN_EPS` and the residual at most `SPAN_EPS`. Of a
/// pair, `n` may be neither face's own normal (within `flat`).
fn in_cone(faces: &[Face], ids: &[usize], n: Vec3, flat: f64) -> bool {
    match ids.len() {
        2 => {
            let (a, b) = (faces[ids[0]].normal, faces[ids[1]].normal);
            let Some(axis) = unit(cross(a, b)) else { return false };
            if dot(n, axis).abs() > SPAN_EPS {
                return false;
            }
            // n = α a + β b in the plane: solve the Gram system.
            let g = dot(a, b);
            let det = 1.0 - g * g;
            let (na, nb) = (dot(n, a), dot(n, b));
            let alpha = (na - g * nb) / det;
            let beta = (nb - g * na) / det;
            alpha > -SPAN_EPS && beta > -SPAN_EPS && alpha < 1.0 - flat && beta < 1.0 - flat
        }
        3 => {
            let (a, b, c) = (faces[ids[0]].normal, faces[ids[1]].normal, faces[ids[2]].normal);
            let det = dot(a, cross(b, c));
            if det.abs() < 1e-6 {
                return false;
            }
            let alpha = dot(n, cross(b, c)) / det;
            let beta = dot(n, cross(c, a)) / det;
            let gamma = dot(n, cross(a, b)) / det;
            alpha > -SPAN_EPS && beta > -SPAN_EPS && gamma > -SPAN_EPS
        }
        _ => false,
    }
}

/// The signed radius of the round between faces `a` and `b` through the corner of `t` farthest
/// from both: with the depths `d`, `e` below the faces and `g` the cosine between their normals,
/// the ball touching both passes through the corner at `r = (d + e + sqrt(2 d e (1 + g))) / (1 - g)`.
fn pair_radius(a: &Face, b: &Face, t: &[Vec3; 3]) -> Option<f64> {
    let depths = t.map(|v| (a.offset - dot(a.normal, v), b.offset - dot(b.normal, v)));
    let (d, e) = depths.into_iter().max_by(|x, y| x.0.abs().min(x.1.abs()).total_cmp(&y.0.abs().min(y.1.abs())))?;
    let g = dot(a.normal, b.normal);
    let sum = d + e;
    let root = (2.0 * d * e * (1.0 + g)).max(0.0).sqrt();
    (g < 1.0 - 1e-6).then(|| sum.signum() * (sum.abs() + root) / (1.0 - g))
}

/// The best signature (two faces, else three) for one facet, with its signed radius, or `None`:
/// the faces whose normals' cone holds the facet's normal and whose ball (the radius pooled over
/// the faces, robust where the facet is nearly tangent to one of them) fits its corners best.
fn signature(faces: &[Face], border: &[usize], t: &[Vec3; 3], n: Vec3, tol: f64) -> Option<(Vec<usize>, f64, bool)> {
    let g = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
    let fit = 4.0 * tol.max(1e-3);
    let mut best: Option<(Vec<usize>, f64, f64)> = None;
    let consider_r = |ids: Vec<usize>, given: Option<f64>, best: &mut Option<(Vec<usize>, f64, f64)>| {
        if !in_cone(faces, &ids, n, FLAT) {
            return;
        }
        let num: f64 = ids.iter().map(|&i| faces[i].offset - dot(faces[i].normal, g)).sum();
        let den: f64 = ids.iter().map(|&i| 1.0 - dot(n, faces[i].normal)).sum();
        if den <= 1e-9 && given.is_none() {
            return;
        }
        let r = given.unwrap_or(num / den);
        if r.abs() <= 2.0 * tol {
            return;
        }
        let res = ball_residual(faces, &ids, r, t);
        // A pair's radius pooled from a facet's centroid is rough; a corner ball must fit.
        if res > fit + if ids.len() == 2 { 0.1 * r.abs() } else { 0.0 } {
            return;
        }
        if best.as_ref().is_none_or(|b| res < b.2) {
            *best = Some((ids, r, res));
        }
    };
    let consider = |ids: Vec<usize>, best: &mut Option<(Vec<usize>, f64, f64)>| consider_r(ids, None, best);
    for (x, &i) in border.iter().enumerate() {
        for &j in &border[x + 1..] {
            consider(vec![i, j], &mut best);
        }
    }
    if let Some((pair, pr0, _)) = best.clone() {
        // The pooled radius is rough (a facet's centroid lies inside the surface by its sagitta):
        // the pair's own best radius for this facet's corners decides against a corner ball.
        let (pr, res) = refine_radius(faces, &pair, pr0, t);
        best = Some((pair.clone(), pr, res));
        // A corner ball's facet near a round fits that round's cylinder almost as well: a ball
        // over the pair's faces and one more wins when it fits better.
        let mut ball = best.clone();
        for &k in border {
            if !pair.contains(&k) {
                let mut ids = vec![pair[0], pair[1], k];
                ids.sort_unstable();
                if in_cone(faces, &ids, n, FLAT) {
                    let (r3, res3) = refine_radius(faces, &ids, pr, t);
                    if res3 <= fit && ball.as_ref().is_none_or(|b| res3 < b.2) {
                        ball = Some((ids, r3, res3));
                    }
                }
            }
        }
        if let Some(b) = ball
            && b.2 < 0.5 * res
        {
            best = Some(b);
        }
    }
    if best.as_ref().is_none_or(|b| b.2 > fit) {
        for (x, &i) in border.iter().enumerate() {
            for (y, &j) in border.iter().enumerate().skip(x + 1) {
                for &k in &border[y + 1..] {
                    consider(vec![i, j, k], &mut best);
                }
            }
        }
    }
    if let Some((ids, r, _)) = best {
        return Some((ids, r, false));
    }
    // A long facet of a round may carry a normal off the round's cross-section (an exporter's
    // sliver): its corners still lie on the round's cylinder, which decides.
    let mut loose: Option<(Vec<usize>, f64, f64)> = None;
    for (x, &i) in border.iter().enumerate() {
        for &j in &border[x + 1..] {
            let ids = vec![i, j];
            let (a, b) = (faces[i].normal, faces[j].normal);
            let Some(axis) = unit(cross(a, b)) else { continue };
            let m = sub(n, scale(axis, dot(n, axis)));
            let Some(m) = unit(m) else { continue };
            if dot(n, axis).abs() > MITRE_EPS || !in_cone(faces, &ids, m, FLAT / 100.0) {
                continue;
            }
            let num: f64 = ids.iter().map(|&f| faces[f].offset - dot(faces[f].normal, g)).sum();
            let den: f64 = ids.iter().map(|&f| 1.0 - dot(m, faces[f].normal)).sum();
            // The strip beside a face lies so close to it that its middle tells no radius; its
            // corner farthest out does.
            let far = pair_radius(&faces[i], &faces[j], t);
            for r0 in [(den > 1e-9).then_some(num / den), far].into_iter().flatten() {
                let (r, res) = refine_radius(faces, &ids, r0, t);
                if res <= fit && r.abs() > 2.0 * tol && loose.as_ref().is_none_or(|l| res < l.2) {
                    loose = Some((ids.clone(), r, res));
                }
            }
        }
    }
    if let Some((ids, r, _)) = loose {
        return Some((ids, r, false));
    }
    // A mitre: where two rounds meet at a corner whose third edge stays sharp, the rounds cut
    // each other along a seam and the facets there fit no one ball. Such a facet's normal lies
    // (loosely) in the cone of three faces it is near; its radius is the rounds' (set later).
    let mut mitre: Option<(Vec<usize>, f64)> = None;
    for (x, &i) in border.iter().enumerate() {
        for (y, &j) in border.iter().enumerate().skip(x + 1) {
            for &k in &border[y + 1..] {
                let ids = [i, j, k];
                let (a, b, c) = (faces[i].normal, faces[j].normal, faces[k].normal);
                let det = dot(a, cross(b, c));
                if det.abs() < 0.1 {
                    continue;
                }
                let co = [dot(n, cross(b, c)) / det, dot(n, cross(c, a)) / det, dot(n, cross(a, b)) / det];
                if co.iter().any(|&w| w < -MITRE_EPS) {
                    continue;
                }
                let far: f64 = ids.iter().map(|&f| (dot(faces[f].normal, g) - faces[f].offset).abs()).sum();
                if mitre.as_ref().is_none_or(|m| far < m.1) {
                    mitre = Some((ids.to_vec(), far));
                }
            }
        }
    }
    mitre.map(|(ids, _)| (ids, 0.0, true))
}

/// The radius minimising the worst corner residual of the piece, searched around `r0`.
fn refine_radius(faces: &[Face], ids: &[usize], r0: f64, pts: &[Vec3]) -> (f64, f64) {
    let (mut lo, mut hi) = (r0 * 0.7, r0 * 1.3);
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    let f = |r: f64| ball_residual(faces, ids, r, pts);
    let phi = 0.618_033_988_75;
    let (mut a, mut b) = (hi - phi * (hi - lo), lo + phi * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..60 {
        if fa < fb {
            hi = b;
            b = a;
            fb = fa;
            a = hi - phi * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            a = b;
            fa = fb;
            b = lo + phi * (hi - lo);
            fb = f(b);
        }
    }
    let r = f64::midpoint(lo, hi);
    (r, f(r))
}

type Key = [i64; 3];

fn ekey(a: Key, b: Key) -> (Key, Key) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Where a clipped polygon's point lies on its source triangle: a corner, a point on edge `k`
/// (from corner `k` to `k + 1`), or inside.
#[derive(Clone, Copy, PartialEq, Debug)]
enum On {
    Corner(usize),
    Edge(usize),
    Inside,
}

/// The triangle edge two polygon points both lie on, if any.
fn shared_edge(x: On, y: On) -> Option<usize> {
    match (x, y) {
        (On::Corner(i), On::Corner(j)) if (i + 1) % 3 == j => Some(i),
        (On::Corner(i), On::Corner(j)) if (j + 1) % 3 == i => Some(j),
        (On::Corner(i), On::Edge(e)) | (On::Edge(e), On::Corner(i)) if i == e || i == (e + 1) % 3 => Some(e),
        (On::Edge(e), On::Edge(f)) if e == f => Some(e),
        _ => None,
    }
}

/// The ball centre of a piece in a canonical position (the centre line's point nearest the
/// origin), so every facet of the piece clips along the very same bisector planes.
fn canonical_centre(planes: &[Face], p: &Piece) -> Option<Vec3> {
    ball_centre(planes, &p.faces, p.r, [0.0; 3])
}

/// How far a corner of a part `size` large may lie off its surface for coming in single precision.
fn single(size: f64) -> f64 {
    2.0 * f64::from(f32::EPSILON) * (1.0 + size)
}

/// Triangle `t` clipped to each of piece `p`'s faces' regions (the bisectors through the ball
/// centre): per face, the polygon of the triangle's part that maps onto it. `None` when the
/// region's boundary would split an edge the region shares with a face (both corners fixed). A
/// corner within `eps` of a bisector lies on it: splitting beside it would leave a hair-thin facet.
fn clip_facet(t: &[Vec3; 3], p: &Piece, planes: &[Face], fixed: &HashSet<Key>, eps: f64) -> Option<Vec<(usize, Vec<(Vec3, On)>)>> {
    let c0 = canonical_centre(planes, p)?;
    let s = p.r.signum();
    let tk = t.map(corner_key);
    let mut polys = Vec::new();
    for &face in &p.faces {
        let mut poly: Vec<(Vec3, On)> = t.iter().enumerate().map(|(k, &v)| (v, On::Corner(k))).collect();
        for &other in &p.faces {
            if other == face {
                continue;
            }
            let h = sub(scale(planes[face].normal, s), scale(planes[other].normal, s));
            let side = |x: Vec3| dot(h, sub(x, c0));
            let mut next: Vec<(Vec3, On)> = Vec::new();
            for k in 0..poly.len() {
                let (a, oa) = poly[k];
                let (b, ob) = poly[(k + 1) % poly.len()];
                let (sa, sb) = (side(a), side(b));
                // A point on the bisector (within rounding) belongs to both sides and splits
                // nothing: a crossing needs one side clearly on each side.
                if sa >= -eps {
                    next.push((a, oa));
                }
                if (sa > eps && sb < -eps) || (sa < -eps && sb > eps) {
                    if let Some(e) = shared_edge(oa, ob) {
                        let (ka, kb) = (tk[e], tk[(e + 1) % 3]);
                        if fixed.contains(&ka) && fixed.contains(&kb) {
                            return None; // the region's boundary edge is the face's too
                        }
                        // Computed from the edge's own corners in a fixed order: the facet across
                        // the edge splits it at the very same point.
                        let (lo, hi) = if ka <= kb { (t[e], t[(e + 1) % 3]) } else { (t[(e + 1) % 3], t[e]) };
                        let (slo, shi) = (side(lo), side(hi));
                        next.push((add(lo, scale(sub(hi, lo), slo / (slo - shi))), On::Edge(e)));
                    } else {
                        next.push((add(a, scale(sub(b, a), sa / (sa - sb))), On::Inside));
                    }
                }
            }
            poly = next;
            if poly.len() < 3 {
                break;
            }
        }
        if poly.len() >= 3 {
            polys.push((face, poly));
        }
    }
    Some(polys)
}

/// The mapped triangles of one blend region (`list`, its facets) and the corner map, or `None`
/// when a point cannot be mapped. Each corner is mapped once, by the piece among its facets that
/// touches the most faces (a corner ball or mitre over a round); each split point once, by the
/// first facet that reaches it. Every split point on a triangle edge is inserted into both
/// facets along that edge, so the regions meet without T-junctions.
#[allow(clippy::too_many_arguments)] // one region against the whole part's tables
fn map_region(
    facets: &[Facet],
    list: &[usize],
    pieces: &[Piece],
    piece_of: &[Option<usize>],
    planes: &[Face],
    fixed: &HashSet<Key>,
    tol: f64,
    size: f64,
) -> Option<(Vec<[Vec3; 3]>, HashMap<Key, Vec3>)> {
    // The piece each corner is mapped by.
    let mut corner_piece: HashMap<Key, usize> = HashMap::new();
    for &i in list {
        let Some(pi) = piece_of[i] else { continue };
        for v in &facets[i].0 {
            let k = corner_key(*v);
            let e = corner_piece.entry(k).or_insert(pi);
            if pieces[pi].faces.len() > pieces[*e].faces.len() {
                *e = pi;
            }
        }
    }
    let project_by = |pi: usize, v: Vec3| -> Option<Vec3> {
        let p = &pieces[pi];
        let c = ball_centre(planes, &p.faces, p.r, v)?;
        project(planes, &p.faces, p.r, c, v)
    };
    // Pass 1: the clipped polygons and every split point per triangle edge.
    let mut clipped: Vec<(usize, Vec<(usize, Vec<(Vec3, On)>)>)> = Vec::with_capacity(list.len());
    let mut edge_splits: HashMap<(Key, Key), Vec<Vec3>> = HashMap::new();
    for &i in list {
        let pi = piece_of[i]?;
        let t = &facets[i].0;
        let polys = clip_facet(t, &pieces[pi], planes, fixed, single(size))?;
        let tk = t.map(corner_key);
        for (_, poly) in &polys {
            for (x, on) in poly {
                if let On::Edge(e) = on {
                    let list = edge_splits.entry(ekey(tk[*e], tk[(*e + 1) % 3])).or_default();
                    if !list.iter().any(|q| corner_key(*q) == corner_key(*x)) {
                        list.push(*x);
                    }
                }
            }
        }
        clipped.push((i, polys));
    }
    // Pass 2: insert the split points along each polygon edge on a triangle edge, map, fan.
    let mut vmap: HashMap<Key, Vec3> = HashMap::new();
    let mut chunk: Vec<[Vec3; 3]> = Vec::with_capacity(list.len() * 2);
    for (i, polys) in clipped {
        let t = &facets[i].0;
        let tk = t.map(corner_key);
        let pi = piece_of[i]?;
        for (_, poly) in polys {
            let mut full: Vec<(Vec3, On)> = Vec::with_capacity(poly.len() + 2);
            for k in 0..poly.len() {
                let (a, oa) = poly[k];
                let (b, ob) = poly[(k + 1) % poly.len()];
                full.push((a, oa));
                if let Some(e) = shared_edge(oa, ob)
                    && let Some(splits) = edge_splits.get(&ekey(tk[e], tk[(e + 1) % 3]))
                {
                    let d = sub(b, a);
                    let len2 = dot(d, d);
                    if len2 <= 0.0 {
                        continue;
                    }
                    let mut between: Vec<(f64, Vec3)> = splits
                        .iter()
                        .map(|q| (dot(sub(*q, a), d) / len2, *q))
                        .filter(|(u, q)| *u > 0.0 && *u < 1.0 && corner_key(*q) != corner_key(a) && corner_key(*q) != corner_key(b))
                        .collect();
                    between.sort_by(|x, y| x.0.total_cmp(&y.0));
                    full.extend(between.into_iter().map(|(_, q)| (q, On::Edge(e))));
                }
            }
            let mut mapped: Vec<Vec3> = Vec::with_capacity(full.len());
            for (x, on) in &full {
                let k = corner_key(*x);
                let m = if fixed.contains(&k) {
                    *x
                } else if let Some(m) = vmap.get(&k) {
                    *m
                } else {
                    let by = if matches!(on, On::Corner(_)) { corner_piece.get(&k).copied().unwrap_or(pi) } else { pi };
                    let m = project_by(by, *x)?;
                    vmap.insert(k, m);
                    m
                };
                mapped.push(m);
            }
            for k in 1..mapped.len().saturating_sub(1) {
                chunk.push([mapped[0], mapped[k], mapped[k + 1]]);
            }
        }
    }
    // A facet whose corners were mapped by different pieces (across a mitre seam, where two
    // rounds cut each other) can land on faces that share no plane: fold it along the faces'
    // sharp edges so every output facet lies on one face.
    let mut comp_planes: Vec<usize> = list.iter().filter_map(|&i| piece_of[i]).flat_map(|pi| pieces[pi].faces.iter().copied()).collect();
    comp_planes.sort_unstable();
    comp_planes.dedup();
    let ptol = 1e-6 * (1.0 + size) + 1e-3 * tol;
    let on = |q: Vec3| -> Vec<usize> {
        comp_planes.iter().copied().filter(|&f| (dot(planes[f].normal, q) - planes[f].offset).abs() <= ptol).collect()
    };
    // Snap every mapped point exactly onto the faces it lies on (a face, a sharp edge, a corner):
    // rounding must not leave a hair-thin facet that turns over.
    let snap_tol = 1e-4 * (1.0 + size) + 0.1 * tol;
    let snap = |q: Vec3| -> Vec3 {
        let near: Vec<usize> =
            comp_planes.iter().copied().filter(|&f| (dot(planes[f].normal, q) - planes[f].offset).abs() <= snap_tol).collect();
        let pick = |ids: &[usize]| -> Option<Vec3> {
            let ns: Vec<Vec3> = ids.iter().map(|&f| planes[f].normal).collect();
            let ds: Vec<f64> = ids.iter().map(|&f| planes[f].offset).collect();
            centre_point(&ns, &ds, q)
        };
        for a in 0..near.len() {
            for b in a + 1..near.len() {
                for c in b + 1..near.len() {
                    if let Some(x) = pick(&[near[a], near[b], near[c]])
                        && length(sub(x, q)) <= 2.0 * snap_tol
                    {
                        return x;
                    }
                }
            }
        }
        for a in 0..near.len() {
            for b in a + 1..near.len() {
                if let Some(x) = pick(&[near[a], near[b]]) {
                    return x;
                }
            }
        }
        if let Some(&f) = near.first() {
            return sub(q, scale(planes[f].normal, dot(planes[f].normal, q) - planes[f].offset));
        }
        q
    };
    let chunk: Vec<[Vec3; 3]> = chunk.iter().map(|t| t.map(|q| if fixed.contains(&corner_key(q)) { q } else { snap(q) })).collect();
    let mut repaired: Vec<[Vec3; 3]> = Vec::with_capacity(chunk.len());
    for tri in chunk {
        let sets: Vec<Vec<usize>> = tri.iter().map(|&q| on(q)).collect();
        let common = sets[0].iter().any(|f| sets[1].contains(f) && sets[2].contains(f));
        let area = length(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
        if common || area <= 1e-12 {
            repaired.push(tri);
            continue;
        }
        if sets.iter().any(Vec::is_empty) {
            return None;
        }
        let mut poly: Vec<Vec3> = Vec::with_capacity(6);
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            poly.push(a);
            let (sa, sb) = (&sets[k], &sets[(k + 1) % 3]);
            if sa.iter().any(|f| sb.contains(f)) {
                continue;
            }
            let (pa, pb) = (planes[sa[0]], planes[sb[0]]);
            let mid = scale(add(a, b), 0.5);
            poly.push(centre_point(&[pa.normal, pb.normal], &[pa.offset, pb.offset], mid)?);
        }
        let flat = |x: Vec3, y: Vec3, z: Vec3| on(x).iter().any(|f| on(y).contains(f) && on(z).contains(f));
        let fan_ok = |f: Vec3| {
            (0..poly.len()).all(|m| {
                let (a, b) = (poly[m], poly[(m + 1) % poly.len()]);
                corner_key(a) == corner_key(f) || corner_key(b) == corner_key(f) || flat(f, a, b)
            })
        };
        let mut fan_at = poly.iter().copied().find(|&f| fan_ok(f));
        if fan_at.is_none() {
            let mut used: Vec<usize> = sets.iter().flatten().copied().collect();
            used.sort_unstable();
            used.dedup();
            'triples: for a in 0..used.len() {
                for b in a + 1..used.len() {
                    for c in b + 1..used.len() {
                        let ids = [used[a], used[b], used[c]];
                        let n3: Vec<Vec3> = ids.iter().map(|&f| planes[f].normal).collect();
                        let d3: Vec<f64> = ids.iter().map(|&f| planes[f].offset).collect();
                        fan_at = centre_point(&n3, &d3, tri[0]).filter(|&c| fan_ok(c));
                        if fan_at.is_some() {
                            break 'triples;
                        }
                    }
                }
            }
        }
        let f = fan_at?;
        for m in 0..poly.len() {
            let (a, b) = (poly[m], poly[(m + 1) % poly.len()]);
            if corner_key(a) != corner_key(f) && corner_key(b) != corner_key(f) {
                repaired.push([f, a, b]);
            }
        }
    }
    let chunk = untangle(repaired, planes, &comp_planes, &on, MAX_FOLD)?;
    Some((chunk, vmap))
}

/// Undoes folds: where two rounds meet at an inside corner of a face's outline, their images on
/// the face overlap and some mapped facets turn over. Per face holding a turned facet, the facets
/// on it are read as one region in the face's plane — the points covered with a positive winding —
/// and triangulated afresh, every corner the facets had on its outline kept. `None` where that
/// region cannot be triangulated or its facets cover more than `max_fold` times its area.
pub(crate) fn untangle(
    chunk: Vec<[Vec3; 3]>,
    planes: &[Face],
    comp_planes: &[usize],
    on: &dyn Fn(Vec3) -> Vec<usize>,
    max_fold: f64,
) -> Option<Vec<[Vec3; 3]>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::float::simplify::SimplifyShape;
    let face_of = |t: &[Vec3; 3]| -> Option<usize> {
        let a = on(t[0]);
        let (b, c) = (on(t[1]), on(t[2]));
        a.into_iter().find(|f| b.contains(f) && c.contains(f))
    };
    let turned = |t: &[Vec3; 3], f: usize| dot(cross(sub(t[1], t[0]), sub(t[2], t[0])), planes[f].normal) < 0.0;
    let mut folded: Vec<usize> =
        comp_planes.iter().copied().filter(|&f| chunk.iter().any(|t| face_of(t) == Some(f) && turned(t, f))).collect();
    folded.sort_unstable();
    if folded.is_empty() {
        return Some(chunk);
    }
    let mut out: Vec<[Vec3; 3]> = Vec::with_capacity(chunk.len());
    let mut on_face: HashMap<usize, Vec<[Vec3; 3]>> = HashMap::new();
    for t in chunk {
        match face_of(&t).filter(|f| folded.binary_search(f).is_ok()) {
            Some(f) => on_face.entry(f).or_default().push(t),
            None => out.push(t),
        }
    }
    for f in folded {
        let tris = on_face.remove(&f).unwrap_or_default();
        let n = planes[f].normal;
        let doubled = |t: &[Vec3; 3]| cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let (net, gross) = tris.iter().map(doubled).fold((0.0, 0.0), |(net, gross), c| (net + dot(c, n), gross + length(c)));
        if gross > max_fold * net {
            return None;
        }
        let helper = if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = unit(cross(helper, n))?;
        let v = cross(n, u);
        let to2 = |p: Vec3| [dot(p, u), dot(p, v)];
        let to3 = |q: [f64; 2]| add(add(scale(u, q[0]), scale(v, q[1])), scale(n, planes[f].offset));
        // The corners the facets had: the new rings go back to them, and keep them along their sides.
        let mut corners: Vec<(Key, [f64; 2], Vec3)> = Vec::new();
        for t in &tris {
            for p in t {
                let k = corner_key(*p);
                if !corners.iter().any(|c| c.0 == k) {
                    corners.push((k, to2(*p), *p));
                }
            }
        }
        let span = corners.iter().map(|c| c.1[0].abs().max(c.1[1].abs())).fold(1.0, f64::max);
        let q = 1e-7 * span;
        let contours: Vec<Vec<[f64; 2]>> = tris
            .iter()
            .filter(|t| length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) > 1e-12)
            .map(|t| t.iter().map(|p| to2(*p)).collect())
            .collect();
        let d2 = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let shapes = contours.simplify_shape(FillRule::Positive);
        // A region has no more sides than its facets had: the overlay makes splinters without end
        // of some facets lying across each other, which would take ages to mesh.
        if shapes.iter().flatten().map(Vec::len).sum::<usize>() > 3 * tris.len() {
            return None;
        }
        for shape in shapes {
            let mut rings: Vec<Vec<[f64; 2]>> = Vec::new();
            for ring in shape {
                let ring: Vec<[f64; 2]> = ring
                    .into_iter()
                    .map(|p| {
                        corners
                            .iter()
                            .filter(|c| d2(c.1, p) <= 10.0 * q)
                            .min_by(|a, b| d2(a.1, p).total_cmp(&d2(b.1, p)))
                            .map_or(p, |c| c.1)
                    })
                    .collect();
                let mut full: Vec<[f64; 2]> = Vec::with_capacity(ring.len());
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    full.push(a);
                    let len = d2(a, b);
                    if len <= q {
                        continue;
                    }
                    let mut mid: Vec<(f64, [f64; 2])> = corners
                        .iter()
                        .filter_map(|c| {
                            let s = ((c.1[0] - a[0]) * (b[0] - a[0]) + (c.1[1] - a[1]) * (b[1] - a[1])) / (len * len);
                            let off = ((b[0] - a[0]) * (c.1[1] - a[1]) - (b[1] - a[1]) * (c.1[0] - a[0])).abs() / len;
                            (s * len > q && (1.0 - s) * len > q && off <= q).then_some((s, c.1))
                        })
                        .collect();
                    mid.sort_by(|x, y| x.0.total_cmp(&y.0));
                    full.extend(mid.into_iter().map(|m| m.1));
                }
                full.dedup();
                while full.len() > 1 && full.first() == full.last() {
                    full.pop();
                }
                if full.len() >= 3 {
                    rings.push(full);
                }
            }
            let area2 =
                |r: &[[f64; 2]]| (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>();
            let Some((outline, holes)) = rings.split_first() else { continue };
            let mut outline = outline.clone();
            if area2(&outline) < 0.0 {
                outline.reverse();
            }
            let holes: Vec<Vec<[f64; 2]>> =
                holes.iter().map(|h| if area2(h) < 0.0 { h.iter().rev().copied().collect() } else { h.clone() }).collect();
            let lift = |p: [f64; 2]| {
                corners
                    .iter()
                    .find(|c| c.1[0].to_bits() == p[0].to_bits() && c.1[1].to_bits() == p[1].to_bits())
                    .map_or_else(|| to3(p), |c| c.2)
            };
            for [a, b, c] in crate::synth::try_triangulate(&outline, &holes)? {
                out.push([lift(a), lift(b), lift(c)]);
            }
        }
    }
    Some(out)
}

/// Fills the notches a round leaves where it runs out on an end face: the facets' boundary,
/// compared with the region's old one, leaves loops (the end face's old outline, the round's
/// image on the sharp edge) each lying on one face. Each is triangulated on its face, facing out.
/// `None` where a loop lies on no face or turns inward.
fn fill_notches<'a>(
    mut chunk: Vec<[Vec3; 3]>,
    old: impl Iterator<Item = &'a [Vec3; 3]>,
    planes: &[Face],
    faces_at: &dyn Fn(Key) -> Vec<usize>,
    tol: f64,
    cancelled: &mut Vec<usize>,
) -> Option<Vec<[Vec3; 3]>> {
    let mut balance: HashMap<(Key, Key), i32> = HashMap::new();
    let mut at: HashMap<Key, Vec3> = HashMap::new();
    let mut tally = |tri: &[Vec3; 3], w: i32| {
        for e in 0..3 {
            let (a, b) = (tri[e], tri[(e + 1) % 3]);
            let (ka, kb) = (corner_key(a), corner_key(b));
            if ka != kb {
                at.insert(ka, a);
                at.insert(kb, b);
                *balance.entry((ka, kb)).or_default() += w;
                *balance.entry((kb, ka)).or_default() -= w;
            }
        }
    };
    for t in &chunk {
        tally(t, 1);
    }
    for t in old {
        tally(t, -1);
    }
    // The patch's edges: where the new facets run a→b more often than the old ones did, the patch
    // runs b→a (as often as they do).
    let mut need: Vec<(Key, Key, i32)> = balance.iter().filter(|(_, w)| **w > 0).map(|((a, b), w)| (*b, *a, *w)).collect();
    need.sort_unstable();
    if need.is_empty() {
        return Some(chunk);
    }
    let mut next: HashMap<Key, Vec<Key>> = HashMap::new();
    for &(a, b, w) in &need {
        let list = next.entry(a).or_default();
        list.extend(std::iter::repeat_n(b, usize::try_from(w).ok()?));
    }
    if next.values().map(Vec::len).sum::<usize>() > MAX_NOTCH_EDGES {
        return None;
    }
    // The faces a notch can lie on: those beside its corners.
    let mut near_all: Vec<usize> = need.iter().flat_map(|(a, b, _)| [faces_at(*a), faces_at(*b)]).flatten().collect();
    near_all.sort_unstable();
    near_all.dedup();
    let on_faces = |p: Vec3| -> Vec<usize> {
        near_all.iter().copied().filter(|&f| (dot(planes[f].normal, p) - planes[f].offset).abs() <= tol).collect()
    };
    // Ablation (roadmap 11.10): without the pinched-notch tracing, a loop through a corner twice
    // is refused, as before it was built.
    if !crate::ablation::on(crate::ablation::Mechanism::PinchedNotches) && next.values().any(|v| v.len() > 1) {
        return None;
    }
    let mut rings: Vec<Vec<Key>> = Vec::new();
    while let Some(start) = next.iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| *k).min() {
        // Where notches meet in a corner (two notches in two faces pinched at a point of their
        // sharp edge), the loops pass through it twice: each loop is traced on one face, so at
        // such a corner it takes the way on along the faces it has run on so far.
        let ring = trace_notch(start, &mut next, &at, &on_faces)?;
        rings.push(ring);
    }
    for ring in rings {
        let pts: Vec<Vec3> = ring.iter().map(|k| at[k]).collect();
        // A ring of no width along a sharp edge (points two pieces mapped a rounding apart, or a
        // split point next to a corner it nearly hits): closed with facets of no area.
        let (lo, hi) = pts.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, h), p| {
            ([l[0].min(p[0]), l[1].min(p[1]), l[2].min(p[2])], [h[0].max(p[0]), h[1].max(p[1]), h[2].max(p[2])])
        });
        let far = pts.iter().copied().max_by(|a, b| length(sub(*a, pts[0])).total_cmp(&length(sub(*b, pts[0])))).unwrap_or(pts[0]);
        let axis = unit(sub(far, pts[0]));
        let thin = axis.is_none_or(|d| pts.iter().all(|p| length(cross(sub(*p, pts[0]), d)) <= 1e-3 * tol));
        if length(sub(hi, lo)) <= tol || thin {
            chunk.extend((1..pts.len() - 1).map(|i| [pts[0], pts[i], pts[i + 1]]));
            continue;
        }
        // The face the notch is cut in: one the facets outside the region along it lie on.
        let mut near: Vec<usize> = ring.iter().flat_map(|k| faces_at(*k)).collect();
        near.sort_unstable();
        near.dedup();
        let face = near.iter().map(|&f| &planes[f]).find(|f| pts.iter().all(|p| (dot(f.normal, *p) - f.offset).abs() <= tol))?;
        let n = face.normal;
        let helper = if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = unit(cross(helper, n))?;
        let v = cross(n, u);
        let flat: Vec<[f64; 2]> = pts.iter().map(|p| [dot(*p, u), dot(*p, v)]).collect();
        let area2: f64 =
            (0..flat.len()).map(|i| flat[i][0] * flat[(i + 1) % flat.len()][1] - flat[(i + 1) % flat.len()][0] * flat[i][1]).sum();
        let back =
            |q: [f64; 2]| flat.iter().position(|f| f[0].to_bits() == q[0].to_bits() && f[1].to_bits() == q[1].to_bits()).map(|i| pts[i]);
        let lift = |q: [f64; 2]| back(q).unwrap_or_else(|| add(add(scale(u, q[0]), scale(v, q[1])), scale(n, face.offset)));
        if area2 > 0.0 {
            for [a, b, c] in fill_ring(&flat)? {
                chunk.push([lift(a), lift(b), lift(c)]);
            }
        } else {
            // A notch the round's end cut into a face the core fills (the round ran into a wall):
            // the patch takes the notch's facets away again (see `untangle`).
            let rev: Vec<[f64; 2]> = flat.iter().rev().copied().collect();
            for [a, b, c] in fill_ring(&rev)? {
                chunk.push([lift(a), lift(c), lift(b)]);
            }
            let f = near.iter().copied().find(|&f| std::ptr::eq(&raw const planes[f], face))?;
            if !cancelled.contains(&f) {
                cancelled.push(f);
            }
        }
    }
    Some(chunk)
}

/// One notch loop from `start` along the patch edges `next` (used up as it goes): where a corner
/// has more than one way on (notches in two faces pinched there), a way that keeps every corner
/// so far on one face, closing the loop as soon as it can (searched depth first, undone where it
/// leads nowhere); a corner with one way on goes on whatever the faces (a loop of no width is
/// closed later). `None` when no way closes within [`MAX_NOTCH_STEPS`].
fn trace_notch(
    start: Key,
    next: &mut HashMap<Key, Vec<Key>>,
    at: &HashMap<Key, Vec3>,
    on_faces: &dyn Fn(Vec3) -> Vec<usize>,
) -> Option<Vec<Key>> {
    // Per corner of the path: the ways on still to try (each with the faces the path keeps).
    let mut path: Vec<Key> = vec![start];
    let mut faces: Vec<Vec<usize>> = vec![at.get(&start).map(|p| on_faces(*p)).unwrap_or_default()];
    let mut taken: Vec<Option<Key>> = vec![None];
    let mut todo: Vec<Vec<(Key, Vec<usize>)>> = Vec::new();
    let options = |k: Key, fs: &[usize], next: &HashMap<Key, Vec<Key>>| -> Vec<(Key, Vec<usize>)> {
        let mut outs: Vec<Key> = next.get(&k).cloned().unwrap_or_default();
        outs.sort_unstable();
        outs.dedup();
        let many = outs.len() > 1;
        let mut tries: Vec<(Key, Vec<usize>)> = outs
            .into_iter()
            .map(|q| {
                let here = at.get(&q).map(|p| on_faces(*p)).unwrap_or_default();
                (q, fs.iter().copied().filter(|f| here.contains(f)).collect::<Vec<usize>>())
            })
            .filter(|(_, f)| !many || !f.is_empty())
            .collect();
        // Closing first, then the others in key order; tried from the back.
        tries.sort_by_key(|(q, _)| (*q != start, *q));
        tries.reverse();
        tries
    };
    todo.push(options(start, &faces[0], next));
    let mut steps = 0usize;
    let unuse = |next: &mut HashMap<Key, Vec<Key>>, from: Key, to: Key| next.entry(from).or_default().push(to);
    loop {
        steps += 1;
        if steps > MAX_NOTCH_STEPS {
            return None;
        }
        let depth = todo.len() - 1;
        let k = path[depth];
        // Give back the edge the last try at this corner took.
        if let Some(q) = taken[depth].take() {
            unuse(next, k, q);
        }
        let Some((q, f)) = todo[depth].pop() else {
            // Nothing left here: step back.
            todo.pop();
            path.pop();
            faces.pop();
            taken.pop();
            if todo.is_empty() {
                return None;
            }
            continue;
        };
        let list = next.get_mut(&k)?;
        let i = list.iter().position(|x| *x == q)?;
        list.swap_remove(i);
        taken[depth] = Some(q);
        if q == start {
            if path.len() >= 3 {
                return Some(path);
            }
            continue;
        }
        if path.contains(&q) {
            continue;
        }
        let tries = options(q, &f, next);
        path.push(q);
        faces.push(f);
        taken.push(None);
        todo.push(tries);
    }
}

/// Triangulates a counter-clockwise ring that may run straight through some of its corners (a
/// notch's sides along sharp edges): the ring without those corners is ear-clipped, and each
/// triangle with such corners on its sides is fanned from its centroid, so every corner of the
/// ring stays a corner of the facets (no T-junction with the facets beside the notch).
fn fill_ring(ring: &[[f64; 2]]) -> Option<Vec<[[f64; 2]; 3]>> {
    let n = ring.len();
    let cross2 = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let straight = |i: usize| {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let l2 = (c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2);
        cross2(a, b, c).abs() <= 1e-12 * l2.max(1e-300) && (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]) > 0.0
    };
    let removed: Vec<[f64; 2]> = (0..n).filter(|&i| straight(i)).map(|i| ring[i]).collect();
    let kept: Vec<[f64; 2]> = (0..n).filter(|&i| !straight(i)).map(|i| ring[i]).collect();
    let mut out = Vec::new();
    for t in crate::synth::try_triangulate(&kept, &[])? {
        let mut poly: Vec<[f64; 2]> = Vec::with_capacity(3);
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            poly.push(a);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let mut on: Vec<(f64, [f64; 2])> = removed
                .iter()
                .filter(|q| cross2(a, b, **q).abs() <= 1e-12 * l2.max(1e-300))
                .map(|q| (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2, *q))
                .filter(|(s, _)| *s > 0.0 && *s < 1.0)
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            poly.extend(on.into_iter().map(|x| x.1));
        }
        if poly.len() == 3 {
            out.push(t);
        } else {
            let c = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0];
            out.extend((0..poly.len()).map(|i| [c, poly[i], poly[(i + 1) % poly.len()]]));
        }
    }
    Some(out)
}

/// Whether `new` closes up exactly where `old` did: the same boundary edges, every other edge
/// shared by two facets running opposite ways.
pub(crate) fn closes_like<'a>(new: &[[Vec3; 3]], old: impl Iterator<Item = &'a [Vec3; 3]>) -> bool {
    let mut balance: HashMap<(Key, Key), i32> = HashMap::new();
    let mut tally = |tri: &[Vec3; 3], w: i32| {
        let k = tri.map(corner_key);
        for e in 0..3 {
            let (a, b) = (k[e], k[(e + 1) % 3]);
            if a != b {
                *balance.entry(ekey(a, b)).or_default() += if a < b { w } else { -w };
            }
        }
    };
    for tri in new {
        tally(tri, 1);
    }
    for tri in old {
        tally(tri, -1);
    }
    balance.values().all(|v| *v == 0)
}

/// The sharp core of `mesh` (see the module docs), or `None` when it has no blend to take out,
/// the face search would take more than `MAX_FITS` ball fits, or `budget` is cancelled (asked
/// every `CANCEL_EVERY` blend facets and per blend region). `tol` is the recognisers' fit
/// tolerance.
#[must_use]
pub fn sharp_core(mesh: &Mesh, tol: f64, budget: &crate::budget::Budget) -> Option<SharpCore> {
    let facets: Vec<Facet> = crate::surface::facets(mesh);
    let n = facets.len();
    // Tolerances for points on faces scale with the part, not with where it lies.
    let size = mesh.bounds().map_or(1.0, |b| length(b.size()));
    let valid: Vec<bool> = facets.iter().map(|(_, nm)| nm.iter().all(|c| c.is_finite())).collect();
    // Edge adjacency by quantised corner keys.
    let mut edges: HashMap<(Key, Key), Vec<usize>> = HashMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        let k = t.map(corner_key);
        for e in 0..3 {
            edges.entry(ekey(k[e], k[(e + 1) % 3])).or_default().push(i);
        }
    }
    // Plane regions, then faces.
    let regions = crate::surface::plane_regions(&facets, tol);
    let mut region_of: Vec<Option<usize>> = vec![None; n];
    let mut planes: Vec<Face> = Vec::new();
    for r in &regions {
        if let SurfaceRegion::Plane { normal, offset, facets: fs } = r {
            for &f in fs {
                region_of[f] = Some(planes.len());
            }
            planes.push(Face { normal: *normal, offset: *offset });
        }
    }
    let mut smooth_nb: Vec<Vec<usize>> = vec![Vec::new(); planes.len()];
    for fs in edges.values() {
        if let [a, b] = fs[..] {
            if !(valid[a] && valid[b]) {
                continue;
            }
            // Faces meeting at a sharp edge (cosine below about 50°) are no strips of one blend.
            if dot(facets[a].1, facets[b].1) >= 0.64
                && let (Some(ra), Some(rb)) = (region_of[a], region_of[b])
                && ra != rb
            {
                if !smooth_nb[ra].contains(&rb) {
                    smooth_nb[ra].push(rb);
                }
                if !smooth_nb[rb].contains(&ra) {
                    smooth_nb[rb].push(ra);
                }
            }
        }
    }
    // A region's width: its area over its extent (a strip's chord, most of a face's side), twice
    // that for a single facet, a strip running out to a point.
    let mut count = vec![0_usize; planes.len()];
    let mut area = vec![0.0; planes.len()];
    let mut lo = vec![[f64::INFINITY; 3]; planes.len()];
    let mut hi = vec![[f64::NEG_INFINITY; 3]; planes.len()];
    for (i, (t, _)) in facets.iter().enumerate() {
        if let Some(r) = region_of[i] {
            count[r] += 1;
            area[r] += length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
            for p in t {
                for k in 0..3 {
                    lo[r][k] = lo[r][k].min(p[k]);
                    hi[r][k] = hi[r][k].max(p[k]);
                }
            }
        }
    }
    let width: Vec<f64> =
        (0..planes.len()).map(|r| if count[r] == 1 { 2.0 } else { 1.0 } * area[r] / length(sub(hi[r], lo[r])).max(1e-12)).collect();
    // A face: a region with no smooth neighbour, or clearly wider than its widest one (a face
    // between blend strips); a region as narrow as the strips beside it is one of them. A sharp
    // edge proves nothing: two rounds meet in a sharp mitre where they turn a corner.
    let members: Vec<&[usize]> = regions.iter().filter(|r| matches!(r, SurfaceRegion::Plane { .. })).map(SurfaceRegion::facets).collect();
    let corners = |r: usize| members[r].iter().flat_map(|&f| facets[f].0);
    // A wide strip of an unevenly meshed round is no face either: it goes on round the circle of
    // a strip beside it and that one's other neighbours, where a face runs off along a tangent.
    let goes_on = |r: usize| {
        smooth_nb[r].iter().any(|&o| {
            let Some(axis) = unit(cross(planes[r].normal, planes[o].normal)) else { return false };
            // Strips running out to a point lean a little; along a world axis theirs is that one.
            let world = [0, 1, 2].map(|k| if axis[k].abs() > 0.99 { 1.0 } else { 0.0 });
            let axis = if dot(world, world) < 0.5 { axis } else { world };
            let Some(u) = unit(sub(planes[o].normal, scale(axis, dot(planes[o].normal, axis)))) else { return false };
            let v = cross(axis, u);
            let plan = |p: Vec3| [dot(p, u), dot(p, v)];
            let beside: Vec<_> = smooth_nb[o].iter().filter(|&&q| q != r).chain([&o]).flat_map(|&q| corners(q)).map(plan).collect();
            crate::round_walls::fit_circle(&beside).is_some_and(|(c, radius)| {
                let on = |p: [f64; 2]| ((p[0] - c[0]).hypot(p[1] - c[1]) - radius).abs() <= tol;
                smooth_nb[o].len() > 1 && radius < size && corners(r).map(plan).all(on) && beside.into_iter().all(on)
            })
        })
    };
    let face_region: Vec<bool> = (0..planes.len())
        .map(|r| {
            let widest = smooth_nb[r].iter().map(|&o| width[o]).fold(0.0, f64::max);
            smooth_nb[r].is_empty() || (width[r] > FACE_WIDTH_RATIO * widest && !goes_on(r))
        })
        .collect();
    let is_face = |i: usize| region_of[i].is_some_and(|r| face_region[r]);
    // Blend regions: edge-connected components of non-face facets.
    let mut comp = vec![usize::MAX; n];
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for s in 0..n {
        if comp[s] != usize::MAX || is_face(s) || !valid[s] {
            continue;
        }
        let id = comps.len();
        let mut stack = vec![s];
        comp[s] = id;
        let mut members = Vec::new();
        while let Some(f) = stack.pop() {
            members.push(f);
            let k = facets[f].0.map(corner_key);
            for e in 0..3 {
                for &o in &edges[&ekey(k[e], k[(e + 1) % 3])] {
                    if comp[o] == usize::MAX && !is_face(o) && valid[o] {
                        comp[o] = id;
                        stack.push(o);
                    }
                }
            }
        }
        members.sort_unstable();
        comps.push(members);
    }
    if comps.is_empty() {
        return None;
    }
    // Each region's pieces.
    let mut pieces: Vec<Piece> = Vec::new();
    let mut fits = 0usize;
    let mut fitted = 0usize;
    for (ci, members) in comps.iter().enumerate() {
        let mut border: Vec<usize> = Vec::new();
        for &f in members {
            let k = facets[f].0.map(corner_key);
            for e in 0..3 {
                for &o in &edges[&ekey(k[e], k[(e + 1) % 3])] {
                    if is_face(o) {
                        let r = region_of[o].unwrap_or(0);
                        if !border.contains(&r) {
                            border.push(r);
                        }
                    }
                }
            }
        }
        border.sort_unstable();
        if border.len() < 2 || border.len() > MAX_BORDER_FACES {
            continue;
        }
        let b = border.len();
        fits = fits.saturating_add(members.len().saturating_mul(b * (b - 1) / 2 + b * (b - 1) * b.saturating_sub(2) / 6));
        if fits > MAX_FITS {
            return None;
        }
        let mut sig: HashMap<(Vec<usize>, bool), Vec<(usize, f64)>> = HashMap::new();
        let mut ok = true;
        for &f in members {
            fitted += 1;
            if fitted.is_multiple_of(CANCEL_EVERY) && budget.cancelled() {
                return None;
            }
            let (t, nm) = &facets[f];
            let Some((ids, r, mitre)) = signature(&planes, &border, t, *nm, tol) else {
                ok = false;
                break;
            };
            sig.entry((ids, mitre)).or_default().push((f, r));
        }
        if !ok {
            continue;
        }
        let mut local: Vec<Piece> = Vec::new();
        let mut keys: Vec<(Vec<usize>, bool)> = sig.keys().cloned().collect();
        keys.sort();
        for key in keys {
            let list = &sig[&key];
            let (ids, mitre) = key;
            let facets_of = list.iter().map(|x| x.0).collect();
            if mitre {
                local.push(Piece { comp: ci, mitre, faces: ids, r: 0.0, facets: facets_of });
                continue;
            }
            let mut rs: Vec<f64> = list.iter().map(|x| x.1).collect();
            rs.sort_by(f64::total_cmp);
            let r0 = rs[rs.len() / 2];
            let pts: Vec<Vec3> = list.iter().flat_map(|&(f, _)| facets[f].0).collect();
            let (r, res) = refine_radius(&planes, &ids, r0, &pts);
            let fit = 4.0 * tol.max(1e-3);
            // Facets off this round's cylinder by more than the fit tolerance at its median radius
            // are a corner ball's or a mitre's (they fit the cylinder only roughly) — unless all lie
            // on the refined one: single facets of a coarse round read its radius short.
            let tight = tol.max(1e-6);
            let rough = ids.len() == 2 && res > tight && list.iter().any(|&(f, _)| ball_residual(&planes, &ids, r0, &facets[f].0) > tight);
            if (res > fit || rough) && ids.len() == 2 {
                // Facets that only fit this round's cylinder roughly (a corner ball's next to
                // it): the round's radius from the rest, and those facets onto the corner ball
                // over the round's faces and one more — or onto a mitre there.
                let (inl, outl): (Vec<(usize, f64)>, Vec<(usize, f64)>) =
                    list.iter().copied().partition(|&(f, _)| ball_residual(&planes, &ids, r0, &facets[f].0) <= tight);
                if 2 * inl.len() < list.len() {
                    ok = false;
                    break;
                }
                let pts: Vec<Vec3> = inl.iter().flat_map(|&(f, _)| facets[f].0).collect();
                let (r, res) = refine_radius(&planes, &ids, r0, &pts);
                if res > fit {
                    ok = false;
                    break;
                }
                local.push(Piece { comp: ci, mitre: false, faces: ids.clone(), r, facets: inl.iter().map(|x| x.0).collect() });
                for (f, _) in outl {
                    let t = &facets[f].0;
                    let g = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
                    let mut best: Option<(Vec<usize>, f64, bool)> = None;
                    for &k in &border {
                        if ids.contains(&k) {
                            continue;
                        }
                        let mut tri = vec![ids[0], ids[1], k];
                        tri.sort_unstable();
                        let res3 = ball_residual(&planes, &tri, r, t);
                        let far: f64 = tri.iter().map(|&q| (dot(planes[q].normal, g) - planes[q].offset).abs()).sum();
                        let (score, ball) = if res3 <= fit { (res3, true) } else { (fit + far, false) };
                        if best.as_ref().is_none_or(|b| score < b.1) {
                            best = Some((tri, score, ball));
                        }
                    }
                    let Some((tri, _, ball)) = best else {
                        ok = false;
                        break;
                    };
                    local.push(Piece { comp: ci, mitre: !ball, faces: tri, r, facets: vec![f] });
                }
                if !ok {
                    break;
                }
                continue;
            }
            if res > fit {
                if ids.len() == 3 {
                    // No corner ball after all: a mitre seam's facets.
                    local.push(Piece { comp: ci, mitre: true, faces: ids, r: 0.0, facets: facets_of });
                    continue;
                }
                ok = false;
                break;
            }
            local.push(Piece { comp: ci, mitre, faces: ids, r, facets: facets_of });
        }
        if !ok {
            continue;
        }
        // A "mitre" only one round meets is that round's end running into a face (a facet there
        // reaching the face it ends on): it goes back to the round.
        let mut k = 0;
        while k < local.len() {
            let p = &local[k];
            let rounds: Vec<usize> =
                (0..local.len()).filter(|&j| local[j].faces.len() == 2 && local[j].faces.iter().all(|i| p.faces.contains(i))).collect();
            if p.mitre && p.faces.len() == 3 && rounds.len() == 1 {
                // Only facets on that round's cylinder go back to it (a bulge there stays).
                let fit = 4.0 * tol.max(1e-3);
                let round = &local[rounds[0]];
                if !p.facets.iter().all(|&f| ball_residual(&planes, &round.faces, round.r, &facets[f].0) <= fit) {
                    ok = false;
                    break;
                }
                let moved = local.remove(k);
                let to = if rounds[0] > k { rounds[0] - 1 } else { rounds[0] };
                local[to].facets.extend(moved.facets);
                local[to].facets.sort_unstable();
            } else {
                k += 1;
            }
        }
        // A corner ball has the radius of the rounds meeting in it.
        let edge_r: Vec<(Vec<usize>, f64)> = local.iter().filter(|p| p.faces.len() == 2).map(|p| (p.faces.clone(), p.r)).collect();
        for p in local.iter_mut().filter(|p| p.faces.len() == 3) {
            let meeting: Vec<f64> = edge_r.iter().filter(|(ids, _)| ids.iter().all(|i| p.faces.contains(i))).map(|x| x.1).collect();
            // A mitre takes its radius from the (at least two) rounds meeting in it.
            if !p.mitre && meeting.iter().any(|m| (m - p.r).abs() > 4.0 * tol.max(1e-3) + 0.01 * p.r.abs()) {
                p.mitre = true; // a ball of another radius than the rounds: a seam, no corner ball
            }
            let r = if p.mitre { meeting.first().copied().unwrap_or(0.0) } else { p.r };
            if (p.mitre && meeting.len() < 2) || meeting.iter().any(|m| (m - r).abs() > 4.0 * tol.max(1e-3) + 0.01 * r.abs()) {
                ok = false;
            }
            if let Some(&m) = meeting.first() {
                p.r = m;
            }
            // A mitre is where its rounds cut each other, or a corner ball of their radius whose
            // facets fit no ball alone: every corner of its facets lies on one of the meeting
            // rounds' cylinders or on that ball (a bulge there is neither).
            let fit = 4.0 * tol.max(1e-3);
            let on_round = |v: Vec3| {
                edge_r
                    .iter()
                    .filter(|(ids, _)| ids.iter().all(|i| p.faces.contains(i)))
                    .any(|(ids, r)| ball_residual(&planes, ids, *r, &[v]) <= fit)
                    || ball_residual(&planes, &p.faces, p.r, &[v]) <= fit
            };
            if p.mitre && !p.facets.iter().flat_map(|&f| facets[f].0).all(on_round) {
                ok = false;
            }
        }
        if ok {
            pieces.extend(local);
        }
    }
    if pieces.is_empty() {
        return None;
    }
    // Map.
    let mut piece_of: Vec<Option<usize>> = vec![None; n];
    for (pi, p) in pieces.iter().enumerate() {
        for &f in &p.facets {
            piece_of[f] = Some(pi);
        }
    }
    // A corner touching any facet outside the blend region being mapped stays put (it is on a
    // face, or on another region): the regions are mapped one by one and must not move what
    // another region (or a face) also holds.
    let mut owner: HashMap<Key, usize> = HashMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        if !valid[i] {
            continue; // a degenerate facet follows its corners (see below)
        }
        let c = piece_of[i].map_or(usize::MAX, |pi| pieces[pi].comp);
        for p in t {
            let k = corner_key(*p);
            match owner.get(&k) {
                None => {
                    owner.insert(k, c);
                }
                Some(&o) if o != c => {
                    owner.insert(k, usize::MAX);
                }
                _ => {}
            }
        }
    }
    // A corner a blend region shares with the rest stays put, unless the round runs out on a
    // face it is not tangent to (an end face cutting the round square): there its corners move
    // with the round onto the sharp edge, and the notch they leave in the end face is filled.
    let mut touch: HashMap<Key, (Vec<usize>, Vec<Option<usize>>)> = HashMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        if !valid[i] {
            continue;
        }
        for p in t {
            let e = touch.entry(corner_key(*p)).or_default();
            match piece_of[i] {
                Some(pi) if !e.0.contains(&pi) => e.0.push(pi),
                None if !e.1.contains(&region_of[i]) => e.1.push(region_of[i]),
                _ => {}
            }
        }
    }
    let mut corner_at: HashMap<Key, Vec3> = HashMap::new();
    for (t, _) in &facets {
        for p in t {
            corner_at.entry(corner_key(*p)).or_insert(*p);
        }
    }
    let hair = tol.min(single(size));
    let runs_out = |k: &Key| -> bool {
        let Some((ps, outside)) = touch.get(k) else { return false };
        let Some(&first) = ps.first() else { return false };
        let p = corner_at[k];
        // Off the round's own faces; on a finely meshed round the first corner may lie closer to
        // one than the tolerance, though never within single precision.
        let off = |f: usize| (dot(planes[f].normal, p) - planes[f].offset).abs() > hair;
        matches!(outside[..], [Some(e)] if face_region[e])
            && ps.iter().all(|&pi| pieces[pi].comp == pieces[first].comp && !pieces[pi].mitre && pieces[pi].faces.iter().all(|&f| off(f)))
    };
    let faces_at = |k: Key| -> Vec<usize> { touch.get(&k).map(|t| t.1.iter().flatten().copied().collect()).unwrap_or_default() };
    let fixed: HashSet<Key> = owner.iter().filter(|(k, c)| **c == usize::MAX && !runs_out(k)).map(|(k, _)| *k).collect();
    let mut mapped_all: HashMap<Key, Vec3> = HashMap::new();
    let mut out: Vec<[Vec3; 3]> = Vec::with_capacity(n + n / 4);
    // Degenerate facets (no normal) follow their corners wherever those were mapped.
    let mut degenerate: Vec<usize> = Vec::new();
    let mut by_comp: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        if let Some(pi) = piece_of[i] {
            by_comp.entry(pieces[pi].comp).or_default().push(i);
        } else {
            if !valid[i] {
                degenerate.push(out.len());
            }
            out.push(*t);
        }
    }
    let mut accepted = vec![false; comps.len()];
    let mut cancelled: Vec<usize> = Vec::new();
    for (&ci, list) in &by_comp {
        if budget.cancelled() {
            return None;
        }
        let old = || list.iter().map(|&i| &facets[i].0);
        let mapped = map_region(&facets, list, &pieces, &piece_of, &planes, &fixed, tol, size)
            .and_then(|(chunk, vmap)| Some((fill_notches(chunk, old(), &planes, &faces_at, tol, &mut cancelled)?, vmap)))
            .filter(|(chunk, _)| closes_like(chunk, old()));
        if let Some((chunk, vmap)) = mapped {
            out.extend(chunk);
            mapped_all.extend(vmap);
            accepted[ci] = true;
        } else {
            out.extend(old().copied());
        }
    }
    if !accepted.iter().any(|a| *a) {
        return None;
    }
    pieces.retain(|p| accepted[p.comp]);
    for d in degenerate {
        for p in &mut out[d] {
            if let Some(m) = mapped_all.get(&corner_key(*p)) {
                *p = *m;
            }
        }
    }
    if !cancelled.is_empty() {
        cancelled.sort_unstable();
        let ptol = 1e-6 * (1.0 + size) + 1e-3 * tol;
        let on = |q: Vec3| -> Vec<usize> {
            cancelled.iter().copied().filter(|&f| (dot(planes[f].normal, q) - planes[f].offset).abs() <= ptol).collect()
        };
        out = untangle(out, &planes, &cancelled, &on, MAX_FOLD)?;
    }
    // The rounds: per two-face piece, the sharp edge it rounds — the core's edges on the faces'
    // intersection line. A fillet rounds a whole edge, so the round must run along all of it:
    // nothing of it may be left sharp (a round over part of an edge is no fillet).
    let line_tol = 1e-6 * (1.0 + size) + 1e-3 * tol;
    let mut rounds = Vec::new();
    for p in pieces.iter().filter(|p| p.faces.len() == 2) {
        let (a, b) = (planes[p.faces[0]], planes[p.faces[1]]);
        let dir = unit(cross(a.normal, b.normal))?;
        let first = facets[*p.facets.first()?].0[0];
        let on = centre_point(&[a.normal, b.normal], &[a.offset, b.offset], first)?;
        let along = |q: Vec3| dot(sub(q, on), dir);
        let on_line = |q: Vec3| (dot(a.normal, q) - a.offset).abs() <= line_tol && (dot(b.normal, q) - b.offset).abs() <= line_tol;
        let mut edge: Vec<(f64, f64)> = Vec::new();
        for t in &out {
            for e in 0..3 {
                let (x, y) = (t[e], t[(e + 1) % 3]);
                if on_line(x) && on_line(y) {
                    let (s, u) = (along(x), along(y));
                    edge.push((s.min(u), s.max(u)));
                }
            }
        }
        let mut spans: Vec<(f64, f64)> = p
            .facets
            .iter()
            .map(|&f| {
                let ts = facets[f].0.map(along);
                (ts.iter().copied().fold(f64::INFINITY, f64::min), ts.iter().copied().fold(f64::NEG_INFINITY, f64::max))
            })
            .collect();
        let lo = edge.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
        let hi = edge.iter().map(|e| e.1).fold(f64::NEG_INFINITY, f64::max);
        if !covers(&mut edge, lo, hi, tol, tol) || !covers(&mut spans, lo, hi, p.r.abs() + tol, tol) {
            return None;
        }
        let turn = dot(a.normal, b.normal).clamp(-1.0, 1.0).acos();
        rounds.push(EdgeRound { radius: p.r.abs(), concave: p.r < 0.0, from: add(on, scale(dir, lo)), to: add(on, scale(dir, hi)), turn });
    }
    let mut triples: Vec<&Vec<usize>> = pieces.iter().filter(|p| p.faces.len() == 3).map(|p| &p.faces).collect();
    triples.sort();
    triples.dedup();
    let corners = triples.len();
    let out = split_slivers(out, 1e-3 * tol + 1e-9 * size);
    Some(SharpCore { mesh: Mesh::new(out), rounds, corners })
}

/// `tris` without facets of no area: one with two corners the same goes (its two other edges run
/// both ways and cancel), and one whose corners lie on a line (within `height`; zero-width notches
/// close with them) goes into the facet across its longest edge, split at its middle corner.
/// What is left closes up exactly as `tris` did, without the slivers recognisers stumble on
/// (a sliver's normal is noise). A sliver with no facet across its longest edge stays.
pub(crate) fn split_slivers(mut tris: Vec<[Vec3; 3]>, height: f64) -> Vec<[Vec3; 3]> {
    let key3 = |t: &[Vec3; 3]| t.map(corner_key);
    tris.retain(|t| {
        let k = key3(t);
        k[0] != k[1] && k[1] != k[2] && k[0] != k[2]
    });
    // A facet and its reverse cancel (two zero-width notches closed over one another).
    let canon = |k: [Key; 3]| {
        let i = (0..3).min_by_key(|&i| k[i]).unwrap_or(0);
        [k[i], k[(i + 1) % 3], k[(i + 2) % 3]]
    };
    let mut count: HashMap<[Key; 3], Vec<usize>> = HashMap::new();
    for (f, t) in tris.iter().enumerate() {
        count.entry(canon(key3(t))).or_default().push(f);
    }
    let mut gone = vec![false; tris.len()];
    let mut ids: Vec<&[Key; 3]> = count.keys().collect();
    ids.sort_unstable();
    for c in ids {
        let rev = canon([c[0], c[2], c[1]]);
        if let (Some(a), Some(b)) = (count.get(c), count.get(&rev)) {
            for (&x, &y) in a.iter().zip(b) {
                gone[x] = true;
                gone[y] = true;
            }
        }
    }
    if gone.iter().any(|g| *g) {
        tris = tris.into_iter().zip(gone).filter(|(_, g)| !*g).map(|(t, _)| t).collect();
    }
    // The sliver's longest edge, as its two corners in the facet's order, and its middle corner.
    // Only a middle corner clear of both ends: a corner next to one is a short edge, not a
    // T-junction, and splitting there would only make more slivers.
    let sliver = |t: &[Vec3; 3]| -> Option<(usize, usize)> {
        let (i, len) = (0..3).map(|i| (i, length(sub(t[(i + 1) % 3], t[i])))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        let (p, q, m) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
        let h = length(cross(sub(q, p), sub(m, p))) / len.max(1e-300);
        (h <= height && length(sub(m, p)) > 2.0 * height && length(sub(m, q)) > 2.0 * height).then_some((i, (i + 2) % 3))
    };
    let mut alive = vec![true; tris.len()];
    let mut by_edge: HashMap<(Key, Key), Vec<usize>> = HashMap::new();
    for (f, t) in tris.iter().enumerate() {
        let k = key3(t);
        for e in 0..3 {
            by_edge.entry((k[e], k[(e + 1) % 3])).or_default().push(f);
        }
    }
    let mut queue: Vec<usize> = (0..tris.len()).filter(|&f| sliver(&tris[f]).is_some()).collect();
    let limit = 4 * tris.len() + 16;
    let mut steps = 0usize;
    // A sliver whose neighbour is not there yet (another sliver's split makes it) is tried again
    // in the next pass, as long as a pass takes some sliver out.
    let mut left = usize::MAX;
    loop {
        let Some(d) = queue.pop() else {
            let again: Vec<usize> = (0..tris.len()).filter(|&f| alive[f] && sliver(&tris[f]).is_some()).collect();
            if again.is_empty() || again.len() >= left {
                break;
            }
            left = again.len();
            queue = again;
            continue;
        };
        steps += 1;
        if steps > limit {
            break;
        }
        if !alive[d] {
            continue;
        }
        let t = tris[d];
        let Some((i, m)) = sliver(&t) else { continue };
        let (p, q, mid) = (t[i], t[(i + 1) % 3], t[m]);
        let (kp, kq) = (corner_key(p), corner_key(q));
        // The facet across p→q runs q→p; a sliver there waits (split, it would only make more).
        let Some(&n) = by_edge.get(&(kq, kp)).and_then(|l| l.iter().find(|&&f| alive[f] && f != d && sliver(&tris[f]).is_none())) else {
            continue;
        };
        let nt = tris[n];
        let nk = key3(&nt);
        let Some(j) = (0..3).find(|&j| nk[j] == kq && nk[(j + 1) % 3] == kp) else { continue };
        let r = nt[(j + 2) % 3];
        alive[d] = false;
        alive[n] = false;
        for part in [[nt[j], mid, r], [mid, nt[(j + 1) % 3], r]] {
            let f = tris.len();
            tris.push(part);
            alive.push(true);
            let k = key3(&part);
            for e in 0..3 {
                by_edge.entry((k[e], k[(e + 1) % 3])).or_default().push(f);
            }
        }
    }
    tris.into_iter().zip(alive).filter(|(_, a)| *a).map(|(t, _)| t).collect()
}

/// Whether the intervals cover `lo ..= hi` with no gap wider than `gap`, leaving at most `slack`
/// uncovered at either end (where a round runs into a corner ball or a mitre).
fn covers(spans: &mut [(f64, f64)], lo: f64, hi: f64, slack: f64, gap: f64) -> bool {
    if spans.is_empty() || lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) {
        return false;
    }
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    if spans[0].0 > lo + slack {
        return false;
    }
    let mut reach = spans[0].1;
    for s in &spans[1..] {
        if s.0 > reach + gap {
            return false;
        }
        reach = reach.max(s.1);
    }
    reach >= hi - slack
}

/// The fillets and chamfers of one stage of blends: per radius, and per pair of distances (the
/// first along the face facing up most), the edges' pick points.
#[derive(Default)]
struct BlendStage {
    fillets: Vec<(f64, Vec<Vec3>)>,
    chamfers: Vec<((f64, f64), Vec<Vec3>)>,
    /// Whether a rim of the stage goes on sharp where its blend stops, so the picks name every edge.
    stops_short: bool,
}

impl BlendStage {
    /// Rounds whose radii agree within a hundredth of a millimetre share a fillet.
    fn fillet(&mut self, radius: f64, picks: impl IntoIterator<Item = Vec3>) {
        let radius = crate::mesh::snap_round(radius);
        let picks = picks.into_iter().map(|p| p.map(crate::mesh::snap_mm));
        match self.fillets.iter_mut().find(|(g, _)| (g - radius).abs() < 0.01) {
            Some((_, pts)) => pts.extend(picks),
            None => self.fillets.push((radius, picks.collect())),
        }
    }

    /// Chamfers whose distances agree within a hundredth of a millimetre share a chamfer.
    fn chamfer(&mut self, first: f64, second: f64, picks: impl IntoIterator<Item = Vec3>) {
        let size = (crate::mesh::snap_round(first), crate::mesh::snap_round(second));
        let picks = picks.into_iter().map(|p| p.map(crate::mesh::snap_mm));
        match self.chamfers.iter_mut().find(|(g, _)| (g.0 - size.0).abs() < 0.01 && (g.1 - size.1).abs() < 0.01) {
            Some((_, pts)) => pts.extend(picks),
            None => self.chamfers.push((size, picks.collect())),
        }
    }
}

/// Appends the fillets of `rounds` and the fillets and chamfers of `rings` and `rims` to a
/// recognised sharp core's `design` (roadmap 11.4): one `Blend<g>` fillet per radius (rounds
/// whose radii agree within a hundredth of a millimetre share it, whether along a straight edge
/// or round a hole or boss), driven by the user parameter `blend_r` (or `blend_r_<g>` per
/// radius), each edge picked at the middle of the sharp edge it rounds or on the sharp circle;
/// then one `BlendChamfer<g>` chamfer per size, driven by `blend_chamfer` (or
/// `blend_chamfer_<g>`, with `blend_chamfer_<g>_2` for the second distance when the two differ —
/// the first runs along the face facing up most). The blends go back in the reverse order they
/// were taken out, a stage at a time: `corners` lie on the sharp core itself (a block's upright
/// corners), the `rims` run round edges those already rounded, the rest was found first. The
/// core's writers name no blend edges: the plugin names them from the host's edge list
/// afterwards ([`crate::edge_names`]), else `SolidCraft` re-finds each edge by its pick point.
pub fn push_blends(
    design: &mut crate::design::Design,
    rounds: &[EdgeRound],
    rings: &[crate::ring_core::RingBlend],
    rims: &[crate::rim_core::RimBlend],
    corners: &[EdgeRound],
) {
    use crate::{rim_core::RimKind, ring_core::RingKind};
    let mut upright = BlendStage::default();
    for r in corners {
        upright.fillet(r.radius, [r.midpoint()]);
    }
    let mut stages = vec![upright];
    for chunk in rims.chunk_by(|a, b| a.axis == b.axis).rev() {
        let mut stage = BlendStage::default();
        for rim in chunk {
            stage.stops_short |= rim.stops_short;
            match rim.kind {
                RimKind::Round { radius } => stage.fillet(radius, rim.picks()),
                RimKind::Chamfer { level, upright } => {
                    // As a ring's: the first distance runs along the face when that faces up.
                    let up = rim.axis == 2 && rim.face_up;
                    let (first, second) = if up { (level, upright) } else { (upright, level) };
                    stage.chamfer(first, second, rim.picks());
                }
            }
        }
        stages.push(stage);
    }
    let mut stage = BlendStage::default();
    for r in rounds {
        stage.fillet(r.radius, [r.midpoint()]);
    }
    for ring in rings {
        match ring.kind {
            RingKind::Round { radius } => stage.fillet(radius, [ring.pick]),
            RingKind::Chamfer { radial, axial } => {
                // The first distance runs along the face facing up most: the face when it faces
                // up, else the cylinder (its normals are level along Z).
                let (first, second) = if ring.face_normal[2] > 0.0 { (radial, axial) } else { (axial, radial) };
                stage.chamfer(first, second, [ring.pick]);
            }
        }
    }
    stages.push(stage);
    let fillets: usize = stages.iter().map(|s| s.fillets.len()).sum();
    let chamfers: usize = stages.iter().map(|s| s.chamfers.len()).sum();
    let (mut f, mut c) = (0, 0);
    for mut stage in stages {
        let tangent_chain = stage.stops_short.then_some(false);
        stage.fillets.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (radius, edges) in stage.fillets {
            f += 1;
            let param = if fillets == 1 { "blend_r".to_owned() } else { format!("blend_r_{f}") };
            design.params.push(crate::design::Param::user(param.clone(), radius));
            let kind = crate::design::FeatureKind::Fillet { edge_names: vec![], edges, radius: param, tangent_chain };
            design.push_feature(format!("Blend{f}"), vec![], kind);
        }
        stage.chamfers.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
        for ((first, second), edges) in stage.chamfers {
            c += 1;
            let param = if chamfers == 1 { "blend_chamfer".to_owned() } else { format!("blend_chamfer_{c}") };
            design.params.push(crate::design::Param::user(param.clone(), first));
            let distance2 = ((first - second).abs() >= 0.01).then(|| {
                let p2 = format!("{param}_2");
                design.params.push(crate::design::Param::user(p2.clone(), second));
                p2
            });
            let kind =
                crate::design::FeatureKind::Chamfer { edge_names: vec![], edges, distance: param, distance2, corner: None, tangent_chain };
            design.push_feature(format!("BlendChamfer{c}"), vec![], kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    #[test]
    fn a_box_rounded_all_over_maps_to_the_sharp_box() {
        let mesh = synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]);
        let core = sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).expect("blends found");
        let mut open: HashMap<((i64, i64, i64), (i64, i64, i64)), i32> = HashMap::new();
        let k = |p: Vec3| ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64, (p[2] * 1e6).round() as i64);
        for t in &core.mesh.triangles {
            for e in 0..3 {
                let (a, b) = (k(t[e]), k(t[(e + 1) % 3]));
                if a == b {
                    continue;
                }
                *open.entry(if a < b { (a, b) } else { (b, a) }).or_default() += if a < b { 1 } else { -1 };
            }
        }
        let bad: Vec<_> = open.iter().filter(|(_, v)| **v != 0).collect();
        assert!(bad.is_empty(), "{} open edges, e.g. {:?}", bad.len(), bad.iter().take(4).collect::<Vec<_>>());
        for t in &core.mesh.triangles {
            for p in t {
                assert!(p.iter().zip([20.0, 16.0, 6.0]).all(|(c, m)| *c > -1e-6 && *c < m + 1e-6), "{p:?}");
            }
        }
        let b = core.mesh.bounds().expect("bounds");
        let size = b.size();
        assert!((size[0] - 20.0).abs() < 1e-6 && (size[1] - 16.0).abs() < 1e-6 && (size[2] - 6.0).abs() < 1e-6, "{size:?}");
        assert!((core.mesh.volume() - 20.0 * 16.0 * 6.0).abs() < 1e-3, "volume {}", core.mesh.volume());
        assert_eq!(core.rounds.len(), 12, "{:?}", core.rounds);
        assert!(core.rounds.iter().all(|r| (r.radius - 2.0).abs() < 1e-3 && !r.concave), "{:?}", core.rounds);
        assert_eq!(core.corners, 8);
    }

    /// Three facets over a 10 x 10 face, their inner corner `x` beyond the side at 0 (folded over
    /// for `x > 0`): a small fold is undone, a surface lying over itself is given up.
    #[test]
    fn a_small_fold_is_undone_and_a_large_one_given_up() {
        let folded = |x: f64| {
            let [a, b, c, d] = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
            let e = [-x, 5.0, 0.0];
            let face = Face { normal: [0.0, 0.0, 1.0], offset: 0.0 };
            untangle(vec![[a, b, e], [b, c, e], [c, d, e], [d, a, e]], &[face], &[0], &|_| vec![0], MAX_FOLD)
        };
        let area = |tris: Vec<[Vec3; 3]>| tris.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] / 2.0).sum::<f64>();
        assert!((area(folded(-5.0).expect("no fold")) - 100.0).abs() < 1e-6);
        assert!((area(folded(0.5).expect("a small fold")) - 100.0).abs() < 1e-6);
        assert!(folded(20.0).is_none());
    }

    #[test]
    fn a_round_over_part_of_an_edge_is_no_fillet() {
        // The step edge is rounded over two stretches with a sharp gap between: a fillet would
        // round all of it, so no core comes back.
        let mesh = synth::stepped_l_step_edge_gap(2.0, 8, [0.0; 3]);
        assert!(sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).is_none());
    }

    #[test]
    fn a_part_without_blends_has_no_core() {
        let mesh = synth::stepped_l([0.0; 3]);
        assert!(sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).is_none());
    }

    #[test]
    fn a_rounded_step_edge_maps_to_the_sharp_step() {
        let mesh = synth::stepped_l_step_edge(2.0, false, 8, [0.0; 3]);
        let sharp = synth::stepped_l([0.0; 3]);
        let core = sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).expect("the step round");
        assert!((core.mesh.volume() - sharp.volume()).abs() < 1e-3, "{} vs {}", core.mesh.volume(), sharp.volume());
        assert!(!core.rounds.is_empty() && core.rounds.iter().all(|r| (r.radius - 2.0).abs() < 1e-3), "{:?}", core.rounds);
    }

    #[test]
    fn rounds_of_one_radius_share_one_fillet_parameter() {
        let round = |radius: f64, x: f64| EdgeRound {
            radius,
            concave: false,
            from: [x, 0.0, 0.0],
            to: [x, 10.0, 0.0],
            turn: std::f64::consts::FRAC_PI_2,
        };
        let mut design = crate::design::DesignBuilder::new("t").build();
        push_blends(&mut design, &[round(2.0, 0.0), round(2.004, 5.0)], &[], &[], &[]);
        assert_eq!(design.params.iter().filter(|p| p.name == "blend_r").count(), 1);
        let mut design = crate::design::DesignBuilder::new("t").build();
        push_blends(&mut design, &[round(2.0, 0.0), round(3.0, 5.0)], &[], &[], &[]);
        assert!(design.params.iter().any(|p| p.name == "blend_r_1") && design.params.iter().any(|p| p.name == "blend_r_2"));
    }

    #[test]
    fn a_rim_stopping_short_is_not_followed_round_the_corner() {
        let rim = |stops_short: bool| crate::rim_core::RimBlend {
            axis: 2,
            kind: crate::rim_core::RimKind::Round { radius: 1.0 },
            concave: false,
            face_up: true,
            sides: vec![vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0]]],
            stops_short,
            read_by: crate::rim_core::RimReader::Edges,
            volume: -1.0,
        };
        for (stops_short, chain) in [(false, None), (true, Some(false))] {
            let mut design = crate::design::DesignBuilder::new("t").build();
            push_blends(&mut design, &[], &[], &[rim(stops_short)], &[]);
            let kind = &design.features[0].kind;
            assert!(matches!(kind, crate::design::FeatureKind::Fillet { tangent_chain, .. } if *tangent_chain == chain), "{kind:?}");
        }
    }

    #[test]
    fn covers_needs_the_whole_interval() {
        assert!(covers(&mut [(0.0, 4.0), (3.9, 10.0)], 0.0, 10.0, 0.0, 0.01));
        assert!(!covers(&mut [(0.0, 4.0), (5.0, 10.0)], 0.0, 10.0, 0.0, 0.01));
        assert!(!covers(&mut [(1.0, 10.0)], 0.0, 10.0, 0.5, 0.01));
        assert!(covers(&mut [(1.0, 10.0)], 0.0, 10.0, 1.0, 0.01));
        assert!(!covers(&mut [], 0.0, 10.0, 1.0, 0.01));
    }

    #[test]
    fn a_blended_part_writes_its_rounds_as_one_fillet() {
        // The rounded box through the blend path alone (the plate recogniser takes it as it is):
        // the sharp box as a plate, its twelve rounds one fillet of radius 2.
        let mesh = synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]);
        let mut budget = crate::budget::Budget::unlimited();
        let found = crate::recognize::recognize_blended(&mesh, usize::MAX, &mut budget, 1e-3).expect("blended");
        let crate::recognize::Recognition::Blended { inner, rounds, volume, .. } = &found else { panic!("{found:?}") };
        assert!(matches!(**inner, crate::recognize::Recognition::Plate { .. }), "{inner:?}");
        assert_eq!(rounds.len(), 12);
        assert!(crate::check::volume_matches(*volume, mesh.volume()), "{volume} vs {}", mesh.volume());
        let (design, _, _) = crate::import::recognised_design(&found, crate::i18n::Locale::En);
        let json = design.to_json_pretty();
        assert!(json.contains("\"Blend1\"") && json.contains("blend_r"), "{json}");
    }
}

#[cfg(test)]
mod notch_tests {
    use super::*;

    fn fixture(name: &str) -> Mesh {
        let path = format!("{}/../../plugin/revmesh/tests/{name}.stl", env!("CARGO_MANIFEST_DIR"));
        crate::stl::parse(&std::fs::read(path).expect("fixture")).expect("STL")
    }

    fn open_edges(tris: &[[Vec3; 3]]) -> usize {
        let mut balance: HashMap<(Key, Key), i32> = HashMap::new();
        for t in tris {
            let k = t.map(corner_key);
            for e in 0..3 {
                let (a, b) = (k[e], k[(e + 1) % 3]);
                if a != b {
                    *balance.entry(ekey(a, b)).or_default() += if a < b { 1 } else { -1 };
                }
            }
        }
        balance.values().filter(|v| **v != 0).count()
    }

    #[test]
    fn notches_pinched_at_a_sharp_corner_fill_on_their_own_faces() {
        // A 34 x 21 x 13 block (SolidCraft 0.80.0) with two top and two bottom edges rounded and
        // every vertical edge sharp: where the two top rounds meet in a mitre, their notches in
        // the two end faces touch at the corner, so the patch's loops pass through it twice.
        let mesh = fixture("pinched-notches");
        let core = sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).expect("the rounds");
        assert_eq!(core.rounds.len(), 4, "{:?}", core.rounds);
        assert!(core.rounds.iter().all(|r| (r.radius - 0.75).abs() < 1e-3 && !r.concave), "{:?}", core.rounds);
        assert_eq!(open_edges(&core.mesh.triangles), 0);
        assert!((core.mesh.volume() - 34.0 * 21.0 * 13.0).abs() < 1e-3, "volume {}", core.mesh.volume());
        // No facet of no area is left for the recognisers to stumble on.
        let mut budget = crate::budget::Budget::unlimited();
        let found = crate::recognize::recognize_blended(&mesh, usize::MAX, &mut budget, 1e-3).expect("blended");
        let crate::recognize::Recognition::Blended { inner, rounds, .. } = &found else { panic!("{found:?}") };
        assert!(matches!(**inner, crate::recognize::Recognition::Plate { .. }), "{inner:?}");
        assert_eq!(rounds.len(), 4);
    }

    #[test]
    fn a_pinch_with_no_way_on_one_face_finds_no_loop() {
        // Two loops through one corner, a square in z = 0 and one in x = 0: from the shared
        // corner each loop keeps to its own face.
        let p = |x: f64, y: f64, z: f64| [x, y, z];
        let pts = [
            p(0.0, 0.0, 0.0),
            p(1.0, 0.0, 0.0),
            p(1.0, 1.0, 0.0),
            p(0.0, 1.0, 0.0),
            p(0.0, 0.0, 1.0),
            p(0.0, -1.0, 1.0),
            p(0.0, -1.0, 0.0),
        ];
        let at: HashMap<Key, Vec3> = pts.iter().map(|q| (corner_key(*q), *q)).collect();
        let k = |i: usize| corner_key(pts[i]);
        let mut next: HashMap<Key, Vec<Key>> = HashMap::new();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (0, 4), (4, 5), (5, 6), (6, 0)] {
            next.entry(k(a)).or_default().push(k(b));
        }
        let planes = [Face { normal: [0.0, 0.0, 1.0], offset: 0.0 }, Face { normal: [1.0, 0.0, 0.0], offset: 0.0 }];
        let on = |q: Vec3| -> Vec<usize> { (0..2).filter(|&f| (dot(planes[f].normal, q) - planes[f].offset).abs() <= 1e-9).collect() };
        let mut loops = Vec::new();
        while let Some(start) = next.iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| *k).min() {
            loops.push(trace_notch(start, &mut next, &at, &on).expect("a loop"));
        }
        assert_eq!(loops.len(), 2);
        for l in &loops {
            assert_eq!(l.len(), 4);
            let faces: Vec<usize> = (0..2).filter(|&f| l.iter().all(|q| on(at[q]).contains(&f))).collect();
            assert_eq!(faces.len(), 1, "{l:?}");
        }
        // A loop leaving its face at a pinch with no way back closes nowhere.
        let mut next: HashMap<Key, Vec<Key>> = HashMap::new();
        for (a, b) in [(0, 1), (1, 2), (0, 4), (4, 5)] {
            next.entry(k(a)).or_default().push(k(b));
        }
        assert!(trace_notch(k(0), &mut next, &at, &on).is_none());
    }

    #[test]
    fn slivers_go_into_their_neighbours() {
        // A unit cube whose front bottom edge carries a midpoint on one side only, closed by a
        // facet of no area; and a sliver closed over its own reverse.
        let c = |x: f64, y: f64, z: f64| [x, y, z];
        let v = [
            c(0.0, 0.0, 0.0),
            c(1.0, 0.0, 0.0),
            c(1.0, 1.0, 0.0),
            c(0.0, 1.0, 0.0),
            c(0.0, 0.0, 1.0),
            c(1.0, 0.0, 1.0),
            c(1.0, 1.0, 1.0),
            c(0.0, 1.0, 1.0),
        ];
        let m = c(0.5, 0.0, 0.0);
        let mut tris = vec![
            // bottom (z = 0, facing down), still along 0→1 unsplit
            [v[0], v[2], v[1]],
            [v[0], v[3], v[2]],
            // front (y = 0, facing -y), split at m
            [v[0], m, v[4]],
            [m, v[1], v[5]],
            [m, v[5], v[4]],
            [v[0], v[1], m], // the sliver closing the T-junction
            // the rest
            [v[1], v[2], v[6]],
            [v[1], v[6], v[5]],
            [v[2], v[3], v[7]],
            [v[2], v[7], v[6]],
            [v[3], v[0], v[4]],
            [v[3], v[4], v[7]],
            [v[4], v[5], v[6]],
            [v[4], v[6], v[7]],
        ];
        assert_eq!(open_edges(&tris), 0);
        let volume = |t: &[[Vec3; 3]]| Mesh::new(t.to_vec()).volume();
        let before = volume(&tris);
        tris.push([v[2], v[6], c(1.0, 1.0, 0.5)]);
        tris.push([v[2], c(1.0, 1.0, 0.5), v[6]]);
        let out = split_slivers(tris, 1e-9);
        assert_eq!(open_edges(&out), 0);
        assert!((volume(&out) - before).abs() < 1e-12 && (before - 1.0).abs() < 1e-12);
        assert_eq!(out.len(), 14, "the sliver and the reversed pair go, the bottom facet splits in two");
        assert!(out.iter().all(|t| length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) > 1e-12));
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn a_cancelled_run_finds_no_core() {
        let mesh = crate::synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]);
        assert!(sharp_core(&mesh, 1e-3, &crate::budget::Budget::new(16, || true)).is_none());
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    #[test]
    fn a_far_moved_part_keeps_its_core() {
        let near = crate::synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]);
        let far = crate::synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [100_000.0; 3]);
        let unlimited = crate::budget::Budget::unlimited();
        let (a, b) = (sharp_core(&near, 1e-3, &unlimited).expect("near"), sharp_core(&far, 1e-3, &unlimited).expect("far"));
        assert_eq!(a.rounds.len(), b.rounds.len());
        assert!((a.mesh.volume() - b.mesh.volume()).abs() < 1e-2, "{} vs {}", a.mesh.volume(), b.mesh.volume());
    }

    #[test]
    fn a_bulged_corner_is_no_mitre() {
        // One corner ball pushed out by a tenth of a millimetre: neither a ball of the rounds'
        // radius nor their mitre, so the blends stay.
        let mut mesh = crate::synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]);
        let c = [18.0, 14.0, 4.0];
        for t in &mut mesh.triangles {
            for v in t.iter_mut() {
                let d = sub(*v, c);
                if d.iter().all(|x| *x > 1e-9) {
                    *v = add(c, scale(d, 2.1 / length(d)));
                }
            }
        }
        assert!(sharp_core(&mesh, 1e-3, &crate::budget::Budget::unlimited()).is_none());
    }
}
