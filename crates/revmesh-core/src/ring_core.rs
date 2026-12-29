//! The sharp core of a part's rotationally symmetric blends (roadmap 11.4, RM-034): a round
//! (a torus band) or a chamfer (a cone band) where a face perpendicular to an axis meets a
//! cylinder around it — a hole's rim, a boss's foot or top edge — is replaced by the face and
//! the cylinder, both extended to the sharp circle they meet in. What is left is the part
//! without those blends, which the plane–plane blend step ([`crate::sharp_core`]) and the
//! recognisers then read as usual; the blends are reported as [`RingBlend`]s so the design can
//! fillet or chamfer the circle again.
//!
//! Around the axis everything is two-dimensional: in a meridian half-plane — distance `ρ` from
//! the axis, height `h` along it — the face is the line `h = h₀`, the cylinder the line `ρ = R`,
//! a round a quarter circle tangent to both and a chamfer a straight segment between them. The
//! band is mapped as the plane–plane step maps a round between two faces (the rolling ball's
//! central projection, Zhu & Menq 2002, Kós–Martin–Várady 2000), only in meridian coordinates:
//! a point maps to where the ray from the circle's centre `C` (a chamfer: the corner `A + B − K`
//! of the parallelogram over its segment `AB` and the sharp corner `K`) through it meets the
//! face or the cylinder. A facet whose corners map onto both is split along the ray through `K`
//! first; the split points map onto the sharp circle itself. Corners the band shares with the
//! face and the cylinder stay put, and every split point is computed from its edge alone, so the
//! core stays closed.
//!
//! Nothing is guessed: every corner of the band must lie on the round's quarter circle or the
//! chamfer's segment within the fit tolerance, the band must border only the face and the
//! cylinder (a closed ring round the axis), and every mapped facet must face the way the face
//! or the cylinder does. Any other band stays as it is.

// The geometry reads as in the papers: axis e, centre c, radii r/R, points p, q, u, v.
#![allow(clippy::many_single_char_names, clippy::too_many_lines)]

use std::collections::{HashMap, HashSet};

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::surface::{Facet, SurfaceRegion, corner_key};

type Key = [i64; 3];

/// A band facet is bounded: a band bigger than this is not mapped.
const MAX_BAND: usize = 200_000;

/// A cylinder's facet tilts at most this much towards its axis (exporters stagger a bore's
/// corners along it, about 3°).
const CYLINDER_PARALLEL: f64 = 0.05;

/// A band facet's normal turns at most this far round the axis (its component across the
/// meridian plane through its centroid): a facet of a surface of revolution has none.
const MERIDIAN_EPS: f64 = 0.25;

/// The largest gap between a ring's corners round the axis (45°): a closed band has none.
const MAX_GAP: f64 = std::f64::consts::FRAC_PI_4;

/// What a ring blend is: a round (a quarter torus) of `radius`, or a chamfer running `radial`
/// along the face (away from the cylinder) and `axial` along the cylinder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RingKind {
    /// A round of this radius.
    Round {
        /// The radius.
        radius: f64,
    },
    /// A chamfer.
    Chamfer {
        /// Its width along the face.
        radial: f64,
        /// Its height along the cylinder.
        axial: f64,
    },
}

/// One rotationally symmetric blend taken out: the sharp circle it rounds or chamfers (centre,
/// axis, radius), the blend itself, and on which side of the circle it lies.
#[derive(Debug, Clone, PartialEq)]
pub struct RingBlend {
    /// The unit axis (a world axis).
    pub axis: Vec3,
    /// The sharp circle's centre.
    pub centre: Vec3,
    /// The sharp circle's radius (the cylinder's).
    pub edge_radius: f64,
    /// The round or chamfer.
    pub kind: RingKind,
    /// Whether the blend fills an inside corner (a boss's foot) instead of cutting an outside
    /// one (a hole's rim, a boss's top edge).
    pub concave: bool,
    /// Whether the blend lies outside the cylinder (a hole's rim, a boss's foot) or inside it.
    pub outward: bool,
    /// The face's outward unit normal (along the axis, either way).
    pub face_normal: Vec3,
    /// A point on the sharp circle — the pick point the fillet or chamfer re-finds it by.
    pub pick: Vec3,
}

impl RingBlend {
    /// The volume the blend takes from the sharp part (convex) or adds to it (concave): its
    /// cross-section between the sharp corner and the blend — `r²(1 − π/4)` for a round,
    /// `a·b/2` for a chamfer — swept round the axis at its centroid's distance (Pappus).
    #[must_use]
    pub fn volume(&self) -> f64 {
        let pi = std::f64::consts::PI;
        let (area, off) = match self.kind {
            // The spandrel's centroid lies (10 − 3π)/(3(4 − π))·r from each leg.
            RingKind::Round { radius } => (radius * radius * (1.0 - pi / 4.0), radius * (10.0 - 3.0 * pi) / (3.0 * (4.0 - pi))),
            RingKind::Chamfer { radial, axial } => (radial * axial / 2.0, radial / 3.0),
        };
        let rho = if self.outward { self.edge_radius + off } else { self.edge_radius - off };
        2.0 * pi * rho * area
    }
}

/// The part with its ring blends replaced by sharp circles, and the blends taken out.
#[derive(Debug, Clone)]
pub struct RingCore {
    /// The closed mesh without the ring blends.
    pub mesh: Mesh,
    /// The ring blends, in a deterministic order (by axis, then as the cylinders were found).
    pub rings: Vec<RingBlend>,
}

fn ekey(a: Key, b: Key) -> (Key, Key) {
    if a <= b { (a, b) } else { (b, a) }
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = length(v);
    (l > 1e-12).then(|| v.map(|c| c / l))
}

/// One band's frame round its axis `k` (a world axis) through `c`: meridian coordinates and
/// the way back.
struct Frame {
    k: usize,
    c: Vec3,
}

impl Frame {
    /// The radial vector of `v` (its offset from the axis, nothing along it).
    fn radial(&self, v: Vec3) -> Vec3 {
        let mut q = sub(v, self.c);
        q[self.k] = 0.0;
        q
    }

    /// `(ρ, h)` of `v`.
    fn meridian(&self, v: Vec3) -> [f64; 2] {
        [length(self.radial(v)), v[self.k]]
    }

    /// The point at `(ρ, h)` in `v`'s meridian half-plane.
    fn at(&self, v: Vec3, m: [f64; 2]) -> Option<Vec3> {
        let w = unit(self.radial(v))?;
        let mut p = [self.c[0] + m[0] * w[0], self.c[1] + m[0] * w[1], self.c[2] + m[0] * w[2]];
        p[self.k] = m[1];
        Some(p)
    }
}

/// Where a band is mapped from, in meridian coordinates: the projection centre `p`, the sharp
/// corner `k` (the face's line `h = k[1]`, the cylinder's `ρ = k[0]`), and which side of the ray
/// from `p` through `k` maps onto the face (`face_side`).
struct Projection {
    p: [f64; 2],
    k: [f64; 2],
    face_side: f64,
}

impl Projection {
    /// Which side of the ray through the sharp corner `m` lies on (positive: the face's).
    fn side(&self, m: [f64; 2]) -> f64 {
        let (a, b) = ([self.k[0] - self.p[0], self.k[1] - self.p[1]], [m[0] - self.p[0], m[1] - self.p[1]]);
        self.face_side * (a[0] * b[1] - a[1] * b[0])
    }

    /// Where `m` maps: the ray from the centre through it, onto the face or the cylinder.
    fn map(&self, m: [f64; 2]) -> Option<[f64; 2]> {
        let u = [m[0] - self.p[0], m[1] - self.p[1]];
        if self.side(m) >= 0.0 {
            let t = (self.k[1] - self.p[1]) / u[1];
            (t.is_finite() && t > 0.0).then(|| [self.p[0] + t * u[0], self.k[1]])
        } else {
            let t = (self.k[0] - self.p[0]) / u[0];
            (t.is_finite() && t > 0.0).then(|| [self.k[0], self.p[1] + t * u[1]])
        }
    }
}

/// The edge table: every edge (by its corners' keys) with the facets along it.
fn edge_table(facets: &[Facet]) -> HashMap<(Key, Key), Vec<usize>> {
    let mut edges: HashMap<(Key, Key), Vec<usize>> = HashMap::new();
    for (i, (t, _)) in facets.iter().enumerate() {
        let k = t.map(corner_key);
        for e in 0..3 {
            edges.entry(ekey(k[e], k[(e + 1) % 3])).or_default().push(i);
        }
    }
    edges
}

/// Whether `new` closes up exactly where `old` did: the same boundary edges, every other edge
/// shared by two facets running opposite ways.
fn closes_like<'a>(new: &[[Vec3; 3]], old: impl Iterator<Item = &'a [Vec3; 3]>) -> bool {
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

/// What the part's tables say about one candidate band.
struct Tables<'a> {
    facets: &'a [Facet],
    edges: &'a HashMap<(Key, Key), Vec<usize>>,
    /// Per facet, the height of the face perpendicular to the axis it lies on, if any.
    face_h: &'a [Option<f64>],
    tol: f64,
}

/// The band `band` round the cylinder (`in_cyl`, axis `k` through `c`, radius `r`) mapped onto
/// its sharp core, with the ring it was, or `None` when it is no round or chamfer between one
/// face and that cylinder.
fn map_band(t: &Tables, band: &[usize], in_cyl: &HashSet<usize>, k: usize, c: Vec3, big_r: f64) -> Option<(RingBlend, Vec<[Vec3; 3]>)> {
    let facets = t.facets;
    let tol = t.tol;
    let fit = 4.0 * tol.max(1e-3);
    let frame = Frame { k, c };
    let in_band: HashSet<usize> = band.iter().copied().collect();
    // The border: every edge leaving the band runs along the cylinder or the face.
    let mut cyl_corners: HashSet<Key> = HashSet::new();
    let mut face_corners: HashSet<Key> = HashSet::new();
    let mut face_hs: Vec<f64> = Vec::new();
    let mut face_normal: Option<Vec3> = None;
    let mut cyl_out: Option<f64> = None;
    for &f in band {
        let tk = facets[f].0.map(corner_key);
        for e in 0..3 {
            let (a, b) = (tk[e], tk[(e + 1) % 3]);
            let along = t.edges.get(&ekey(a, b))?;
            if along.len() != 2 {
                return None;
            }
            for &o in along {
                if in_band.contains(&o) {
                    continue;
                }
                if in_cyl.contains(&o) {
                    cyl_corners.extend([a, b]);
                    let g = facets[o].0[0];
                    cyl_out.get_or_insert_with(|| dot(facets[o].1, frame.radial(g)).signum());
                } else {
                    // Anything but the face across the axis ends the band: it is no ring.
                    let h = t.face_h[o]?;
                    face_corners.extend([a, b]);
                    face_hs.push(h);
                    face_normal.get_or_insert(facets[o].1);
                }
            }
        }
    }
    let (face_normal, cyl_out) = (face_normal?, cyl_out?);
    let h0 = face_hs[0];
    if face_hs.iter().any(|h| (h - h0).abs() > tol) || cyl_corners.is_empty() {
        return None;
    }
    // Every corner in meridian coordinates, measured from the sharp corner K = (R, h0).
    let mut corners: Vec<(Key, Vec3)> = band.iter().flat_map(|&f| facets[f].0.map(|p| (corner_key(p), p))).collect();
    corners.sort_by_key(|x| x.0);
    corners.dedup_by(|x, y| x.0 == y.0);
    let mer: Vec<[f64; 2]> = corners.iter().map(|(_, p)| frame.meridian(*p)).collect();
    let s_rho = mer.iter().map(|m| m[0] - big_r).sum::<f64>().signum();
    let s_h = mer.iter().map(|m| m[1] - h0).sum::<f64>().signum();
    if s_rho == 0.0 || s_h == 0.0 || mer.iter().any(|m| s_rho * (m[0] - big_r) < -fit || s_h * (m[1] - h0) < -fit) {
        return None;
    }
    // The blend's width along the face and height along the cylinder: where its border with
    // each begins. A bore's facets reaching into the band (staggered corners) and the face's
    // beyond the border lie on the cylinder or the face and stay with them.
    let min_of = |set: &HashSet<Key>, f: &dyn Fn([f64; 2]) -> f64| {
        corners.iter().zip(&mer).filter(|(c, _)| set.contains(&c.0)).map(|(_, m)| f(*m)).fold(f64::INFINITY, f64::min)
    };
    let a = min_of(&face_corners, &|m| s_rho * (m[0] - big_r));
    let b = min_of(&cyl_corners, &|m| s_h * (m[1] - h0));
    if !(a > 2.0 * fit && b > 2.0 * fit && a.is_finite() && b.is_finite()) {
        return None;
    }
    for (c, m) in corners.iter().zip(&mer) {
        if (m[1] - h0).abs() <= tol && s_rho * (m[0] - big_r) >= a - fit {
            face_corners.insert(c.0);
        } else if (m[0] - big_r).abs() <= fit && s_h * (m[1] - h0) >= b - fit {
            cyl_corners.insert(c.0);
        }
    }
    if face_corners.iter().any(|c| cyl_corners.contains(c)) {
        return None;
    }
    // The corners in between, which the round or chamfer decides.
    let free: Vec<[f64; 2]> =
        corners.iter().zip(&mer).filter(|(c, _)| !face_corners.contains(&c.0) && !cyl_corners.contains(&c.0)).map(|(_, m)| *m).collect();
    let kk = [big_r, h0];
    let interior = !free.is_empty();
    // A round: a quarter circle tangent to both lines, its corners all on it. A round in one
    // step has no corner between the face and the cylinder and stays the chamfer it looks like.
    let r = f64::midpoint(a, b);
    let centre = [big_r + s_rho * r, h0 + s_h * r];
    let round = interior
        && (a - b).abs() <= fit + 0.01 * r
        && free.iter().all(|m| (length([m[0] - centre[0], m[1] - centre[1], 0.0]) - r).abs() <= fit);
    let (kind, p) = if round {
        (RingKind::Round { radius: r }, centre)
    } else {
        // A chamfer: every corner on the segment from A (on the face) to B (on the cylinder).
        let (pa, pb) = ([big_r + s_rho * a, h0], [big_r, h0 + s_h * b]);
        let d = [pb[0] - pa[0], pb[1] - pa[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if free.iter().any(|m| ((m[0] - pa[0]) * d[1] - (m[1] - pa[1]) * d[0]).abs() / len > fit) {
            return None;
        }
        // Distances that differ are written along the face facing up most: only along Z is
        // that one face for the whole ring.
        let equal = (a - b).abs() <= fit + 0.01 * a.max(b);
        if !equal && k != 2 {
            return None;
        }
        let (radial, axial) = if equal { (f64::midpoint(a, b), f64::midpoint(a, b)) } else { (a, b) };
        (RingKind::Chamfer { radial, axial }, [pa[0] + pb[0] - kk[0], pa[1] + pb[1] - kk[1]])
    };
    // A closed ring round the axis: no gap between its corners' angles wider than MAX_GAP.
    let mut angles: Vec<f64> = corners
        .iter()
        .map(|(_, v)| {
            let q = frame.radial(*v);
            let (u, w) = ((k + 1) % 3, (k + 2) % 3);
            q[w].atan2(q[u])
        })
        .collect();
    angles.sort_by(f64::total_cmp);
    let wrap = angles.first()? + std::f64::consts::TAU - angles.last()?;
    if angles.windows(2).any(|w| w[1] - w[0] > MAX_GAP) || wrap > MAX_GAP {
        return None;
    }
    let face_side = {
        let raw = Projection { p, k: kk, face_side: 1.0 };
        raw.side([big_r + s_rho * a, h0]).signum()
    };
    if face_side == 0.0 {
        return None;
    }
    let proj = Projection { p, k: kk, face_side };
    // Convex when the band's facets face the sharp corner (it lies outside the part), by
    // area: a sliver's normal decides nothing.
    let mut vote = 0.0;
    for &f in band {
        let (t, n) = &facets[f];
        let area = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let g = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let gm = frame.meridian(g);
        let Some(w) = unit(frame.radial(g)) else { continue };
        vote += area * (dot(*n, w) * (kk[0] - gm[0]) + n[k] * (kk[1] - gm[1])).signum();
    }
    let concave = vote < 0.0;
    // Map: fixed corners stay, the rest move; split points are computed per edge.
    // Per corner: where it goes, and on which side of the ray through K (positive: the
    // face's). A corner that maps within the fit tolerance of the sharp circle maps onto it
    // and lies on the ray: splitting next to it would leave slivers along the circle.
    let mut placed: HashMap<Key, (Vec3, f64)> = HashMap::new();
    for (key, v) in &corners {
        let at = if face_corners.contains(key) {
            (*v, 1.0)
        } else if cyl_corners.contains(key) {
            (*v, -1.0)
        } else {
            let m = frame.meridian(*v);
            let to = proj.map(m)?;
            if length([to[0] - kk[0], to[1] - kk[1], 0.0]) <= fit { (frame.at(*v, kk)?, 0.0) } else { (frame.at(*v, to)?, proj.side(m)) }
        };
        placed.insert(*key, at);
    }
    let eps = 1e-9 * (1.0 + big_r + h0.abs());
    let mut out: Vec<[Vec3; 3]> = Vec::with_capacity(band.len() * 2);
    for &f in band {
        let tri = facets[f].0;
        let tk = tri.map(corner_key);
        let sides = tk.map(|key| placed[&key].1);
        let mut face_poly: Vec<Vec3> = Vec::new();
        let mut cyl_poly: Vec<Vec3> = Vec::new();
        for e in 0..3 {
            let (sa, sb) = (sides[e], sides[(e + 1) % 3]);
            let a = placed[&tk[e]].0;
            if sa >= -eps {
                face_poly.push(a);
            }
            if sa <= eps {
                cyl_poly.push(a);
            }
            if (sa > eps && sb < -eps) || (sa < -eps && sb > eps) {
                // Split from the edge's corners in key order, so the facet across the edge
                // splits it at the very same point; the point maps onto the sharp circle.
                let (i, j) = (e, (e + 1) % 3);
                let (lo, hi, slo, shi) = if tk[i] <= tk[j] { (tri[i], tri[j], sa, sb) } else { (tri[j], tri[i], sb, sa) };
                let s = slo / (slo - shi);
                let q = [lo[0] + s * (hi[0] - lo[0]), lo[1] + s * (hi[1] - lo[1]), lo[2] + s * (hi[2] - lo[2])];
                let on = frame.at(q, kk)?;
                face_poly.push(on);
                cyl_poly.push(on);
            }
        }
        for (poly, on_face) in [(face_poly, true), (cyl_poly, false)] {
            for x in 1..poly.len().saturating_sub(1) {
                let tri = [poly[0], poly[x], poly[x + 1]];
                let kt = tri.map(corner_key);
                if kt[0] == kt[1] || kt[1] == kt[2] || kt[0] == kt[2] {
                    continue; // collapsed onto the sharp circle: no area, no edge
                }
                let nm = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
                let area2 = length(nm);
                if area2 > 1e-9 * (1.0 + big_r) * (1.0 + big_r) {
                    // Every mapped facet faces the way its face or cylinder does (no fold).
                    let nm = nm.map(|x| x / area2);
                    let ok = if on_face {
                        dot(nm, face_normal) > 0.9
                    } else {
                        let g = [
                            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
                            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
                            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
                        ];
                        unit(frame.radial(g)).is_some_and(|w| cyl_out * dot(nm, w) > 0.5)
                    };
                    if !ok {
                        return None;
                    }
                }
                out.push(tri);
            }
        }
    }
    let out = even_rim(out, &frame, kk);
    if !closes_like(&out, band.iter().map(|&f| &facets[f].0)) {
        return None;
    }
    let first = corners.first()?.1;
    let pick = frame.at(first, kk)?;
    let mut centre3 = c;
    centre3[k] = h0;
    let mut axis = [0.0; 3];
    axis[k] = 1.0;
    let ring = RingBlend { axis, centre: centre3, edge_radius: big_r, kind, concave, outward: s_rho > 0.0, face_normal, pick };
    Some((ring, out))
}

/// A step round the sharp circle longer than this many times the median step is split.
const RIM_SPLIT: f64 = 1.5;

/// The sharp circle `kk` of a mapped band with its corners spread evenly round it. They come
/// from the band's facets, and an exporter may space those unevenly round the axis (SolidCraft
/// strips a torus in steps up to several times its median): a rim the recognisers would not
/// read as round. Every step much longer than the median is split on the circle into steps
/// about as long as the median, the two facets along it fanned out from their third corner;
/// a split that would turn a facet over is left out.
fn even_rim(out: Vec<[Vec3; 3]>, frame: &Frame, kk: [f64; 2]) -> Vec<[Vec3; 3]> {
    let (u, w) = ((frame.k + 1) % 3, (frame.k + 2) % 3);
    let near = 1e-7 * (1.0 + kk[0] + kk[1].abs());
    let on = |v: Vec3| {
        let m = frame.meridian(v);
        (m[0] - kk[0]).abs() <= near && (m[1] - kk[1]).abs() <= near
    };
    let angle = |v: Vec3| {
        let q = frame.radial(v);
        q[w].atan2(q[u])
    };
    let wrap = |d: f64| (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    // The circle's edges, each with the facets along it (facet, edge index).
    let mut rim: HashMap<(Key, Key), Vec<(usize, usize)>> = HashMap::new();
    for (i, t) in out.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            if on(a) && on(b) {
                rim.entry(ekey(corner_key(a), corner_key(b))).or_default().push((i, e));
            }
        }
    }
    let mut edges: Vec<_> = rim.into_iter().collect();
    edges.sort_by_key(|x| x.0);
    let step = |along: &[(usize, usize)]| {
        let (i, e) = along[0];
        wrap(angle(out[i][(e + 1) % 3]) - angle(out[i][e])).abs()
    };
    let mut steps: Vec<f64> = edges.iter().map(|(_, along)| step(along)).collect();
    if steps.len() < 3 {
        return out;
    }
    steps.sort_by(f64::total_cmp);
    let median = steps[steps.len() / 2];
    if median <= 0.0 {
        return out;
    }
    let point = |theta: f64| {
        let mut p = frame.c;
        p[u] += kk[0] * theta.cos();
        p[w] += kk[0] * theta.sin();
        p[frame.k] = kk[1];
        p
    };
    let normal = |t: &[Vec3; 3]| unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    let mut fans: HashMap<usize, Vec<[Vec3; 3]>> = HashMap::new();
    for (_, along) in &edges {
        let d = step(along);
        if along.len() != 2 || d <= RIM_SPLIT * median || along.iter().any(|(i, _)| fans.contains_key(i)) {
            continue;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = ((d / median).round() as usize).clamp(2, 64);
        // The points from the edge's corners in key order, so both facets get the very same.
        let (i0, e0) = along[0];
        let (a, b) = (out[i0][e0], out[i0][(e0 + 1) % 3]);
        let (lo, hi) = if corner_key(a) <= corner_key(b) { (a, b) } else { (b, a) };
        let (t0, dt) = (angle(lo), wrap(angle(hi) - angle(lo)));
        #[allow(clippy::cast_precision_loss)]
        let pts: Vec<Vec3> = (1..n).map(|j| point(t0 + dt * j as f64 / n as f64)).collect();
        let mut made: Vec<(usize, Vec<[Vec3; 3]>)> = Vec::new();
        for &(i, e) in along {
            let t = out[i];
            let (x, y, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            let mut chain = vec![x];
            if corner_key(x) == corner_key(lo) {
                chain.extend(pts.iter().copied());
            } else {
                chain.extend(pts.iter().rev().copied());
            }
            chain.push(y);
            let fan: Vec<[Vec3; 3]> = chain.windows(2).map(|p| [p[0], p[1], c]).collect();
            let Some(n0) = normal(&t) else { break };
            if !fan.iter().all(|f| normal(f).is_some_and(|nf| dot(nf, n0) > 0.5)) {
                break;
            }
            made.push((i, fan));
        }
        if made.len() == 2 {
            fans.extend(made);
        }
    }
    if fans.is_empty() {
        return out;
    }
    let mut even = Vec::with_capacity(out.len() + fans.values().map(Vec::len).sum::<usize>());
    for (i, t) in out.into_iter().enumerate() {
        match fans.remove(&i) {
            Some(fan) => even.extend(fan),
            None => even.push(t),
        }
    }
    even
}

/// The ring core of `mesh` (see the module docs), or `None` when it has no ring blend to take
/// out or `budget` is cancelled (asked per cylinder). `tol` is the recognisers' fit tolerance.
#[must_use]
pub fn ring_core(mesh: &Mesh, tol: f64, budget: &crate::budget::Budget) -> Option<RingCore> {
    let facets: Vec<Facet> = crate::surface::facets(mesh);
    let n = facets.len();
    let valid: Vec<bool> = facets.iter().map(|(_, nm)| nm.iter().all(|c| c.is_finite())).collect();
    let edges = edge_table(&facets);
    let planes = crate::surface::plane_regions(&facets, tol);
    let mut used = vec![false; n];
    let mut rings: Vec<RingBlend> = Vec::new();
    let mut chunks: Vec<Vec<[Vec3; 3]>> = Vec::new();
    for k in 0..3 {
        let mut e = [0.0; 3];
        e[k] = 1.0;
        // Faces perpendicular to this axis, by facet.
        let mut face_h: Vec<Option<f64>> = vec![None; n];
        for region in &planes {
            if let SurfaceRegion::Plane { normal, offset, facets: fs } = region
                && normal[k].abs() > 1.0 - 1e-9
            {
                for &f in fs {
                    face_h[f] = Some(offset * normal[k].signum());
                }
            }
        }
        let tables = Tables { facets: &facets, edges: &edges, face_h: &face_h, tol };
        for (centre, radius, cyl) in crate::surface::whole_cylinders(&facets, k, CYLINDER_PARALLEL, tol) {
            if budget.cancelled() {
                return None;
            }
            if cyl.len() < 6 || cyl.iter().any(|&f| used[f]) {
                continue;
            }
            let in_cyl: HashSet<usize> = cyl.iter().copied().collect();
            let frame = Frame { k, c: centre };
            // A band facet: not the cylinder's, not on a face across the axis, its normal in
            // the meridian plane through it.
            let candidate = |f: usize, used: &[bool]| {
                if !valid[f] || used[f] || in_cyl.contains(&f) || face_h[f].is_some() {
                    return false;
                }
                let (t, nm) = &facets[f];
                let g = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
                unit(frame.radial(g)).is_some_and(|w| dot(cross(*nm, w), e).abs() <= MERIDIAN_EPS)
            };
            let mut seen: HashSet<usize> = HashSet::new();
            let mut seeds: Vec<usize> = Vec::new();
            for &f in &cyl {
                let tk = facets[f].0.map(corner_key);
                for x in 0..3 {
                    for &o in &edges[&ekey(tk[x], tk[(x + 1) % 3])] {
                        if candidate(o, &used) {
                            seeds.push(o);
                        }
                    }
                }
            }
            seeds.sort_unstable();
            seeds.dedup();
            for s in seeds {
                if seen.contains(&s) || used[s] {
                    continue;
                }
                let mut band = vec![];
                let mut stack = vec![s];
                seen.insert(s);
                let mut too_big = false;
                while let Some(f) = stack.pop() {
                    band.push(f);
                    if band.len() > MAX_BAND {
                        too_big = true;
                        break;
                    }
                    let tk = facets[f].0.map(corner_key);
                    for x in 0..3 {
                        for &o in &edges[&ekey(tk[x], tk[(x + 1) % 3])] {
                            if !seen.contains(&o) && candidate(o, &used) {
                                seen.insert(o);
                                stack.push(o);
                            }
                        }
                    }
                }
                if too_big {
                    continue;
                }
                band.sort_unstable();
                if let Some((ring, chunk)) = map_band(&tables, &band, &in_cyl, k, centre, radius) {
                    for &f in &band {
                        used[f] = true;
                    }
                    rings.push(ring);
                    chunks.push(chunk);
                }
            }
        }
    }
    if rings.is_empty() {
        return None;
    }
    let mut out: Vec<[Vec3; 3]> = facets.iter().enumerate().filter(|(i, _)| !used[*i]).map(|(_, f)| f.0).collect();
    for c in chunks {
        out.extend(c);
    }
    Some(RingCore { mesh: Mesh::new(out), rings })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Mesh {
        let path = format!("{}/../../plugin/revmesh/tests/{name}.stl", env!("CARGO_MANIFEST_DIR"));
        crate::stl::parse(&std::fs::read(path).expect("fixture")).expect("STL")
    }

    fn core_of(mesh: &Mesh) -> RingCore {
        ring_core(mesh, 1e-3, &crate::budget::Budget::unlimited()).expect("ring blends")
    }

    /// The core less the blends' volumes is the mesh's volume, and the core is closed.
    fn assert_consistent(mesh: &Mesh, core: &RingCore) {
        let rings: f64 = core.rings.iter().map(|r| if r.concave { r.volume() } else { -r.volume() }).sum();
        let (want, got) = (mesh.volume(), core.mesh.volume() + rings);
        assert!((want - got).abs() < 1e-4 * want, "{want} vs {got}");
        assert!(closes_like(&core.mesh.triangles, std::iter::empty()), "the core is closed");
    }

    #[test]
    fn rounded_hole_rims_map_to_sharp_rims() {
        let mesh = fixture("hole-rims");
        let core = core_of(&mesh);
        assert_consistent(&mesh, &core);
        let mut radii: Vec<(f64, f64)> = core
            .rings
            .iter()
            .map(|r| match r.kind {
                RingKind::Round { radius } => (r.edge_radius, radius),
                RingKind::Chamfer { .. } => panic!("{r:?}"),
            })
            .collect();
        radii.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(radii.len(), 2);
        assert!((radii[0].0 - 3.0).abs() < 1e-3 && (radii[0].1 - 1.0).abs() < 1e-3, "{radii:?}");
        assert!((radii[1].0 - 4.0).abs() < 1e-3 && (radii[1].1 - 1.5).abs() < 1e-3, "{radii:?}");
        assert!(core.rings.iter().all(|r| !r.concave && r.outward));
        // The bottom rim faces down, the top one up; each pick lies on its sharp circle.
        for r in &core.rings {
            let off = sub(r.pick, r.centre);
            assert!(dot(off, r.axis).abs() < 1e-9 && (length(off) - r.edge_radius).abs() < 1e-6, "{r:?}");
        }
    }

    #[test]
    fn a_rounded_boss_foot_is_a_concave_round() {
        let mesh = fixture("boss-fillet");
        let core = core_of(&mesh);
        assert_consistent(&mesh, &core);
        assert_eq!(core.rings.len(), 1);
        let r = &core.rings[0];
        assert!(r.concave && r.outward && matches!(r.kind, RingKind::Round { radius } if (radius - 2.0).abs() < 1e-3), "{r:?}");
    }

    #[test]
    fn hole_chamfers_and_a_boss_top_chamfer_are_chamfers() {
        let mesh = fixture("combined-chamfers");
        let core = core_of(&mesh);
        assert_consistent(&mesh, &core);
        let mut sizes: Vec<f64> = core
            .rings
            .iter()
            .map(|r| match r.kind {
                RingKind::Chamfer { radial, axial } if (radial - axial).abs() < 1e-6 && !r.concave => radial,
                _ => panic!("{r:?}"),
            })
            .collect();
        sizes.sort_by(f64::total_cmp);
        assert!(
            sizes.len() == 3 && (sizes[0] - 0.5).abs() < 1e-3 && (sizes[1] - 0.8).abs() < 1e-3 && (sizes[2] - 1.0).abs() < 1e-3,
            "{sizes:?}"
        );
        let mesh = fixture("boss-draft-chamfer");
        let core = core_of(&mesh);
        assert_consistent(&mesh, &core);
        assert!(core.rings.len() == 1 && !core.rings[0].outward && !core.rings[0].concave, "{:?}", core.rings);
    }

    #[test]
    fn a_taper_under_a_blind_hole_is_a_concave_chamfer() {
        let mesh = fixture("combined-tapers");
        let core = core_of(&mesh);
        assert_consistent(&mesh, &core);
        assert!(core.rings.iter().any(|r| r.concave && !r.outward && matches!(r.kind, RingKind::Chamfer { .. })), "{:?}", core.rings);
    }

    #[test]
    fn a_part_without_ring_blends_has_no_core() {
        assert!(ring_core(&crate::synth::stepped_l([0.0; 3]), 1e-3, &crate::budget::Budget::unlimited()).is_none());
    }

    #[test]
    fn a_band_off_its_round_stays() {
        // One corner between the face and the bore pushed off the quarter circle by a tenth of
        // a millimetre: that rim is no round, the other one still is.
        let mut mesh = fixture("hole-rims");
        let target = mesh
            .triangles
            .iter()
            .flatten()
            .copied()
            .find(|p| {
                let q = [p[0] - 20.0, p[1] - 20.0];
                let rho = q[0].hypot(q[1]);
                rho > 4.3 && rho < 5.2 && p[2] > 6.7 && p[2] < 7.8
            })
            .expect("a corner on the top rim's round");
        for t in &mut mesh.triangles {
            for v in t.iter_mut() {
                if corner_key(*v) == corner_key(target) {
                    v[2] += 0.1;
                }
            }
        }
        let core = core_of(&mesh);
        assert_eq!(core.rings.len(), 1, "{:?}", core.rings);
        assert!((core.rings[0].edge_radius - 3.0).abs() < 1e-3);
    }

    #[test]
    fn a_cancelled_run_finds_no_core() {
        let mesh = fixture("hole-rims");
        assert!(ring_core(&mesh, 1e-3, &crate::budget::Budget::new(16, || true)).is_none());
    }

    #[test]
    fn ring_volumes_follow_pappus() {
        let ring = |kind, concave, outward| RingBlend {
            axis: [0.0, 0.0, 1.0],
            centre: [0.0; 3],
            edge_radius: 5.0,
            kind,
            concave,
            outward,
            face_normal: [0.0, 0.0, 1.0],
            pick: [5.0, 0.0, 0.0],
        };
        // A 1 x 1 chamfer outside a 5 mm circle: a triangle of area 1/2 at radius 5 + 1/3.
        let v = ring(RingKind::Chamfer { radial: 1.0, axial: 1.0 }, false, true).volume();
        assert!((v - 2.0 * std::f64::consts::PI * (5.0 + 1.0 / 3.0) * 0.5).abs() < 1e-12, "{v}");
        // A round's spandrel, summed numerically over thin rings.
        let r = 2.0;
        let mut numeric = 0.0;
        let steps = 200_000;
        for i in 0..steps {
            let x = (f64::from(i) + 0.5) / f64::from(steps) * r; // distance out from the circle
            let height = r - (r * r - (r - x) * (r - x)).sqrt();
            numeric += 2.0 * std::f64::consts::PI * (5.0 + x) * height * r / f64::from(steps);
        }
        let v = ring(RingKind::Round { radius: r }, true, true).volume();
        assert!((v - numeric).abs() < 1e-6 * numeric, "{v} vs {numeric}");
        let inside = ring(RingKind::Round { radius: r }, false, false).volume();
        assert!(inside < v);
    }

    #[test]
    fn a_part_with_ring_blends_is_recognised_on_its_core() {
        // An L bracket: a rounded and a chamfered hole in the base, a hole through the wall
        // rounded at both ends. The core is a combined part; the design fillets and chamfers the
        // rims again by pick points on their sharp circles.
        let mesh = fixture("ring-blends");
        let mut budget = crate::budget::Budget::unlimited();
        let found = crate::recognize::recognize_blended(&mesh, usize::MAX, &mut budget, 1e-3).expect("blended");
        let crate::recognize::Recognition::Blended { inner, rounds, rings, volume, .. } = &found else { panic!("{found:?}") };
        assert!(matches!(**inner, crate::recognize::Recognition::Combined { .. }), "{inner:?}");
        assert_eq!(rounds.len(), 0);
        assert_eq!(rings.len(), 4);
        assert!(crate::check::volume_matches(*volume, mesh.volume()), "{volume} vs {}", mesh.volume());
        let (design, _, _) = crate::import::recognised_design(&found, crate::i18n::Locale::En);
        let json = design.to_json_pretty();
        for name in ["\"Blend1\"", "\"Blend2\"", "\"BlendChamfer1\"", "blend_r_1", "blend_r_2", "\"blend_chamfer\""] {
            assert!(json.contains(name), "{name} in {json}");
        }
    }

    #[test]
    fn chamfers_of_one_size_share_a_parameter_and_differing_distances_run_up_first() {
        let ring = |radial: f64, axial: f64, up: f64, x: f64| RingBlend {
            axis: [0.0, 0.0, 1.0],
            centre: [x, 0.0, 0.0],
            edge_radius: 3.0,
            kind: RingKind::Chamfer { radial, axial },
            concave: false,
            outward: true,
            face_normal: [0.0, 0.0, up],
            pick: [x + 3.0, 0.0, 0.0],
        };
        let mut design = crate::design::DesignBuilder::new("t").build();
        crate::sharp_core::push_blends(&mut design, &[], &[ring(1.0, 1.0, 1.0, 0.0), ring(1.004, 1.004, -1.0, 10.0)], &[], &[]);
        assert_eq!(design.params.iter().filter(|p| p.name.starts_with("blend_chamfer")).count(), 1);
        let mut design = crate::design::DesignBuilder::new("t").build();
        crate::sharp_core::push_blends(&mut design, &[], &[ring(1.5, 0.5, 1.0, 0.0), ring(1.5, 0.5, -1.0, 10.0)], &[], &[]);
        // Facing up the face's width comes first; facing down the cylinder's height does.
        let value = |name: &str| design.params.iter().find(|p| p.name == name).map(|p| format!("{p:?}"));
        assert!(value("blend_chamfer_1").is_some_and(|v| v.contains("0.5")), "{:?}", design.params);
        assert!(value("blend_chamfer_1_2").is_some_and(|v| v.contains("1.5")), "{:?}", design.params);
        assert!(value("blend_chamfer_2").is_some_and(|v| v.contains("1.5")), "{:?}", design.params);
        assert!(value("blend_chamfer_2_2").is_some_and(|v| v.contains("0.5")), "{:?}", design.params);
    }

    /// `rim-rounds-uneven.stl` (SolidCraft 0.77.0 from `tests/data/rim-rounds-uneven-source.json`,
    /// blind part box-029 of seed 499983750): a 58.1 x 32.3 x 15 box, two vertical edges rounded,
    /// three through holes, two with rounded top rims. SolidCraft spaces the rims' torus strips
    /// unevenly in one sector (a step 3.6 times the median); the ring core spreads its sharp
    /// rims' corners evenly again, so the plate reads the core's holes as round and the rims stay
    /// ring blends.
    #[test]
    fn uneven_band_strips_leave_an_even_sharp_rim() {
        let mesh = fixture("rim-rounds-uneven");
        let core = core_of(&mesh);
        assert_eq!(core.rings.len(), 2);
        assert_consistent(&mesh, &core);
        let found = crate::recognize::recognize(&mesh);
        let crate::recognize::Recognition::Blended { inner, rounds, rings, .. } = &found else { panic!("{found:?}") };
        assert_eq!(rings.len(), 2, "{rings:?}");
        assert_eq!(rounds.len(), 2, "{rounds:?}");
        assert!(matches!(**inner, crate::recognize::Recognition::Plate { .. }), "{inner:?}");
        // SolidCraft measured 27117.988 mm³ for the part it exported.
        assert!(crate::check::volume_matches(found.volume(), 27_117.988), "{}", found.volume());
    }

    /// `ring-blends.stl`: the import says it used ring blends, and with them left in the mesh
    /// (the plugin's retry when the self-check refuses the design) it uses none.
    #[test]
    fn an_import_can_leave_the_ring_blends_in_the_mesh() {
        use crate::import::{ImportOptions, import_mesh};
        let mesh = fixture("ring-blends");
        let with = import_mesh(&mesh, "ring-blends.stl", &ImportOptions::default());
        assert!(with.ring_blends);
        let without = import_mesh(&mesh, "ring-blends.stl", &ImportOptions { leave_ring_blends: true, ..ImportOptions::default() });
        assert!(!without.ring_blends);
    }

    /// `lathe-rim-chamfer.stl` (SolidCraft 0.77.0 from `tests/data/lathe-rim-chamfer-source.json`,
    /// blind part lathe-014 of seed 499983750): an Ø7.2 x 10.6 pin on an Ø39.4 x 5.7 disc along Y,
    /// the disc's outer rim chamfered 0.8. With the chamfer as a ring blend the core was read as a
    /// profile that SolidCraft cannot chamfer 0.8 at the pick point; the lathe, tried before the
    /// blended core, takes the part as the turned part it is, without ring blends.
    #[test]
    fn a_turned_part_with_a_rim_chamfer_is_a_lathe() {
        use crate::import::{ImportOptions, import_mesh};
        let mesh = fixture("lathe-rim-chamfer");
        let found = import_mesh(&mesh, "lathe-rim-chamfer.stl", &ImportOptions::default());
        assert!(!found.ring_blends);
        assert_eq!(found.report.summary, "A Ø 39.4 x 16.3 mm part turned about Y");
    }
}
