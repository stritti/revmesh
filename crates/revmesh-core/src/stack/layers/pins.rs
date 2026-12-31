//! Turned pins standing out of a part in layers along its axis (roadmap 11.3): the tip narrows as a
//! cone, some with a rounded nose, as on the pins of hinges and snap fits.
//!
//! A pin's section changes inside a layer where nothing else's does, so no layer that runs from one
//! outline into another ([`super::tapers`]) holds it once something is cut in beside it, and where its
//! neck ends would be a level of its own in the middle of a bore. So the pins are taken out of the mesh,
//! the place each stood on closed, and the rest is read as any part. The design joins them to it again,
//! a cylinder and a cone each, the nose a round on its edge.

use std::collections::HashMap;
use std::f64::consts::PI;

use super::sides::{by_edge, extent, is_needle, samples, unit_normal};
use super::{Corner, Layered, SLACK, area, corner_of, distance, max_bow};
use crate::combined::silhouette::P2;
use crate::mesh::{Mesh, Vec3, snap_mm};
use crate::plate::geometry::fit_circle;
use crate::recognize::{SideCut, SideShape};
use crate::rim_core::{RimBlend, RimKind, RimReader};

/// The corners the edge of a pin's nose is picked by.
const EDGE_CORNERS: usize = 16;

/// The heights a pin's foot is looked for at.
const MAX_FEET: usize = 64;

/// The conical tip of a pin round the vertical through `centre`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tip {
    pub centre: P2,
    /// The height and radius of its wide end.
    pub wide: [f64; 2],
    /// Those of its narrow end, without the nose's round.
    pub end: [f64; 2],
    /// The nose's radius, 0 for none.
    pub nose: f64,
}

impl Tip {
    /// Whether it points up.
    fn up(&self) -> bool {
        self.end[0] > self.wide[0]
    }

    fn tall(&self) -> f64 {
        (self.end[0] - self.wide[0]).abs()
    }

    /// How much narrower it becomes per height.
    fn narrowing(&self) -> f64 {
        (self.wide[1] - self.end[1]) / self.tall()
    }

    /// The nose's centre as (depth from the wide end, radius), and the depth it begins at.
    fn round(&self) -> ([f64; 2], f64) {
        let k = self.narrowing();
        let slant = (1.0 + k * k).sqrt();
        let centre = [self.tall() - self.nose, self.end[1] - self.nose * (slant - k)];
        (centre, centre[0] + self.nose * k / slant)
    }

    /// Its radius at the height `h`.
    pub(super) fn radius(&self, h: f64) -> f64 {
        let depth = (h - self.wide[0]).abs();
        if self.nose > 0.0 {
            let (centre, from) = self.round();
            if depth > from {
                let up = (depth - centre[0]).min(self.nose);
                return centre[1] + (self.nose * self.nose - up * up).sqrt();
            }
        }
        (self.wide[1] - self.narrowing() * depth).max(0.0)
    }

    /// How far inside its surface `p` lies.
    fn inside(&self, p: Vec3) -> f64 {
        let r = distance([p[0], p[1]], self.centre);
        let depth = (p[2] - self.wide[0]).abs();
        let (centre, from) = self.round();
        if self.nose > 0.0 && depth > from {
            // The rim of the cap may be a hair inside the round's end.
            return self.nose - (depth - centre[0]).hypot((r - centre[1]).max(0.0));
        }
        self.wide[1] - self.narrowing() * depth - r
    }

    /// The pin that stands on the height `foot`.
    pub(super) fn shape(&self, foot: f64) -> SideShape {
        SideShape::Pin {
            from: [self.centre[0], self.centre[1], foot].map(snap_mm),
            dir: [0.0, 0.0, if self.up() { 1.0 } else { -1.0 }],
            r: snap_mm(self.wide[1]),
            neck: snap_mm((self.wide[0] - foot).abs()),
            top_r: snap_mm(self.end[1]),
            len: snap_mm(self.tall()),
        }
    }

    /// The volume of the cone, and what the nose's round takes of it.
    fn volumes(&self) -> (f64, f64) {
        let (r, s) = (self.wide[1], self.end[1]);
        let cone = PI * self.tall() / 3.0 * (r * r + r * s + s * s);
        if self.nose <= 0.0 {
            return (cone, 0.0);
        }
        // Simpson's rule over the nose.
        const N: usize = 64;
        let from = self.round().1;
        let step = (self.tall() - from) / N as f64;
        let sharp = Self { nose: 0.0, ..*self };
        let gap = |i: usize| {
            let h = self.wide[0] + (from + i as f64 * step) * if self.up() { 1.0 } else { -1.0 };
            PI * (sharp.radius(h).powi(2) - self.radius(h).powi(2))
        };
        let sum: f64 = (0..=N)
            .map(|i| {
                gap(i)
                    * if i == 0 || i == N {
                        1.0
                    } else if i % 2 == 1 {
                        4.0
                    } else {
                        2.0
                    }
            })
            .sum();
        (cone, sum * step / 3.0)
    }
}

/// Whether one end of `facets` is a circle.
pub(super) fn ends_round(facets: &[[Vec3; 3]], tol: f64) -> bool {
    let slack = SLACK * tol;
    let (lo, hi) = extent(facets.iter().flatten().map(|p| p[2]));
    hi - lo > slack && [lo, hi].into_iter().filter_map(|h| end(facets, h, slack)).any(|(_, r)| r > slack)
}

/// The circle the corners of `facets` at the height `h` lie on; one of no radius where they are one point.
fn end(facets: &[[Vec3; 3]], h: f64, slack: f64) -> Option<(P2, f64)> {
    let mut ring: Vec<P2> = facets.iter().flatten().filter(|p| (p[2] - h).abs() <= slack).map(|p| [p[0], p[1]]).collect();
    ring.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    ring.dedup();
    if ring.len() < 6 {
        let first = *ring.first()?;
        return ring.iter().all(|p| distance(*p, first) <= slack).then_some((first, 0.0));
    }
    let (centre, r) = fit_circle(&ring)?;
    ring.iter().all(|p| (distance(*p, centre) - r).abs() <= slack).then_some((centre, r))
}

/// `facets` as a pin's tip, facing away from its axis. `None` where they are anything else.
pub(super) fn tip(facets: &[[Vec3; 3]], tol: f64) -> Option<Tip> {
    let slack = SLACK * tol;
    let (lo, hi) = extent(facets.iter().flatten().map(|p| p[2]));
    let tall = hi - lo;
    if tall <= slack {
        return None;
    }
    // A nose's round is all but level where it ends, so that corners beside its end lie as high: the
    // innermost are the end.
    let innermost = |h: f64, (centre, _): (P2, f64)| {
        let at_end = facets.iter().flatten().filter(|p| (p[2] - h).abs() <= slack);
        (centre, at_end.map(|p| distance([p[0], p[1]], centre)).fold(f64::INFINITY, f64::min))
    };
    let ends = match [end(facets, lo, slack), end(facets, hi, slack)] {
        [Some(a), Some(b)] => [a, b],
        [Some(a), None] => [a, innermost(hi, a)],
        [None, Some(b)] => [innermost(lo, b), b],
        [None, None] => return None,
    };
    let up = ends[0].1 > ends[1].1;
    let ((centre, r), (_, cap)) = if up { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
    let (from, to) = if up { (lo, hi) } else { (hi, lo) };
    // Every corner lies on the cone or inside it, so the widest reading is the cone.
    let narrowing = facets
        .iter()
        .flatten()
        .filter(|p| (p[2] - from).abs() > tall / 4.0)
        .map(|p| (r - distance([p[0], p[1]], centre)) / (p[2] - from).abs())
        .fold(f64::INFINITY, f64::min);
    if !narrowing.is_finite() || narrowing * tall <= slack {
        return None;
    }
    let sharp = r - narrowing * tall;
    let mut tip = Tip { centre, wide: [from, r], end: [to, if sharp <= slack { 0.0 } else { sharp }], nose: 0.0 };
    if sharp - cap > 2.0 * slack {
        // The round that touches the cone and ends level: the one through most corners between the two, or
        // through the cap's rim where there are none.
        let q = (1.0 + narrowing * narrowing).sqrt() - narrowing;
        let through = |p: &Vec3| {
            let (u, v) = ((p[2] - from).abs() - tall, distance([p[0], p[1]], centre) - sharp);
            let b = u + q * v;
            (u < -2.0 * slack && v + narrowing * u < -2.0 * slack)
                .then(|| ((b * b - q * q * (u * u + v * v)).max(0.0).sqrt() - b) / (q * q))
        };
        let mut radii: Vec<f64> = facets.iter().flatten().filter_map(through).collect();
        radii.sort_by(f64::total_cmp);
        tip.nose = radii.get(radii.len() / 2).copied().unwrap_or((sharp - cap) / q);
        if tip.round().1 <= slack {
            return None;
        }
    }
    let bow = |r: f64| slack + max_bow(r.max(0.0)) + if tip.nose > 0.0 { max_bow(tip.nose) } else { 0.0 };
    let mut size = 0.0;
    for t in facets {
        if samples(t).into_iter().any(|p| tip.inside(p) < -slack || tip.inside(p) > bow(tip.radius(p[2]))) {
            return None;
        }
        let m = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        if let Some(n) = unit_normal(t)
            && n[0] * (m[0] - centre[0]) + n[1] * (m[1] - centre[1]) < 0.0
        {
            return None;
        }
        size += area(t);
    }
    // All the way round, not a part of a cone.
    let whole = PI * (r + cap) * tall.hypot(r - cap);
    (size > 0.9 * whole).then_some(tip)
}

/// A pin taken out of a mesh, where it lay there.
pub(super) struct Pin {
    tip: Tip,
    /// The height it stands on.
    foot: f64,
}

/// `mesh` without the pins that end in `tips`, read from its corner `low`, and those pins. `None` where
/// one does not stand on a level face, all the way round.
pub(super) fn without(mesh: &Mesh, low: Vec3, tips: &[Tip], tol: f64) -> Option<(Mesh, Vec<Pin>)> {
    let mut triangles = mesh.triangles.clone();
    let mut pins = Vec::with_capacity(tips.len());
    for tip in tips {
        let on = |[x, y]: P2, z: f64| ([x + low[0], y + low[1]], z + low[2]);
        let ((centre, wide), end) = (on(tip.centre, tip.wide[0]), tip.end[0] + low[2]);
        let tip = Tip { centre, wide: [wide, tip.wide[1]], end: [end, tip.end[1]], nose: tip.nose };
        pins.push(take_out(&mut triangles, tip, tol)?);
    }
    Some((Mesh::new(triangles), pins))
}

/// Takes the pin that ends in `tip` out of `triangles`.
fn take_out(triangles: &mut Vec<[Vec3; 3]>, tip: Tip, tol: f64) -> Option<Pin> {
    let slack = SLACK * tol;
    let up = if tip.up() { 1.0 } else { -1.0 };
    // How far towards the end from where it narrows.
    let depth = |p: &Vec3| (p[2] - tip.wide[0]) * up;
    let off = |p: &Vec3| distance([p[0], p[1]], tip.centre);
    let on_neck = |p: &Vec3| depth(p) <= slack && (off(p) - tip.wide[1]).abs() <= slack;
    let on_tip = |p: &Vec3| depth(p) >= -slack && tip.inside(*p).abs() <= slack + max_bow(tip.wide[1]);
    let on_cap = |p: &Vec3| (depth(p) - tip.tall()).abs() <= slack && off(p) <= tip.end[1] + slack;
    // A level face may only be its end: the one it stands on has corners on its circle too.
    let ends = |t: &[Vec3; 3]| t.iter().all(on_cap);
    let level = |t: &[Vec3; 3]| !is_needle(t, tol) && unit_normal(t).is_none_or(|n| n[2].abs() > 1.0 - 1e-6);
    let its = |t: &[Vec3; 3]| ends(t) || (!level(t) && t.iter().all(|p| on_tip(p) || on_neck(p) || on_cap(p)));
    let at = by_edge(triangles);
    let mut held = vec![false; triangles.len()];
    let mut patch: Vec<usize> = (0..triangles.len()).filter(|&i| ends(&triangles[i])).collect();
    for &i in &patch {
        held[i] = true;
    }
    if patch.is_empty() {
        // One that comes to a point.
        patch.extend((0..triangles.len()).filter(|&i| its(&triangles[i]) && triangles[i].iter().any(on_cap)).take(1));
        held[*patch.first()?] = true;
    }
    let mut k = 0;
    while k < patch.len() {
        let t = triangles[patch[k]];
        k += 1;
        for e in 0..3 {
            for &j in at.get(&super::sides::edge(t[e], t[(e + 1) % 3])).into_iter().flatten() {
                if !held[j] && its(&triangles[j]) {
                    held[j] = true;
                    patch.push(j);
                }
            }
        }
    }
    // As far down its neck as it is a pin all round: below that it may go on as the round end of a lug.
    let mut heights: Vec<f64> = patch.iter().flat_map(|&i| triangles[i]).filter(|p| depth(p) <= slack).map(|p| p[2]).collect();
    heights.sort_by(|a, b| (a * up).total_cmp(&(b * up)));
    heights.dedup_by(|a, b| (*a - *b).abs() <= slack);
    let (foot, own, ring) = heights.into_iter().take(MAX_FEET).find_map(|foot| {
        let above = |i: &&usize| triangles[**i].iter().all(|p| (p[2] - foot) * up >= -slack);
        let own: Vec<usize> = patch.iter().filter(above).copied().collect();
        let ring = open_ring(&own.iter().map(|&i| triangles[i]).collect::<Vec<_>>())?;
        ring.iter().all(|p| (p[2] - foot).abs() <= slack).then_some((foot, own, ring))
    })?;
    let end = own.iter().flat_map(|&i| triangles[i]).map(|p| depth(&p)).fold(0.0, f64::max);
    let mut gone = vec![false; triangles.len()];
    for i in own {
        gone[i] = true;
    }
    let mut gone = gone.into_iter();
    triangles.retain(|_| !gone.next().unwrap_or_default());
    triangles.extend((1..ring.len() - 1).map(|i| [ring[0], ring[i], ring[i + 1]]));
    // The nose's last facets are all but level and may not have counted as its.
    let r = (tip.end[1] - tip.narrowing() * (end - tip.tall())).max(0.0);
    Some(Pin { tip: Tip { end: [tip.wide[0] + end * up, r], ..tip }, foot })
}

/// The corners of the one hole `facets` leave open, as their own edges run round it. `None` where they
/// leave none, or several.
fn open_ring(facets: &[[Vec3; 3]]) -> Option<Vec<Vec3>> {
    let mut next: HashMap<Corner, (Vec3, Vec3)> = HashMap::new();
    let at = by_edge(facets);
    for t in facets {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            if at[&super::sides::edge(a, b)].len() == 1 && next.insert(corner_of(a), (a, b)).is_some() {
                return None;
            }
        }
    }
    let start = *next.keys().min()?;
    let mut ring = Vec::with_capacity(next.len());
    let mut here = start;
    loop {
        let (a, b) = next.remove(&here)?;
        ring.push(a);
        here = corner_of(b);
        if here == start {
            break;
        }
    }
    (next.is_empty() && ring.len() >= 3).then_some(ring)
}

/// Joins `pins` to the layers read without them.
pub(super) fn add(layered: &mut Layered, pins: &[Pin]) {
    let low = layered.offset;
    for Pin { tip, foot } in pins {
        let neck = (tip.wide[0] - foot).abs();
        let foot = if snap_mm(neck) > 0.0 { *foot } else { tip.wide[0] };
        let (cone, round) = tip.volumes();
        let here = Tip {
            centre: [tip.centre[0] - low[0], tip.centre[1] - low[1]],
            wide: [tip.wide[0] - low[2], tip.wide[1]],
            end: [tip.end[0] - low[2], tip.end[1]],
            nose: tip.nose,
        };
        layered.spec.sides.push(SideCut { shape: here.shape(foot - low[2]), volume: -(cone + PI * tip.wide[1] * tip.wide[1] * neck) });
        if tip.nose > 0.0 {
            // Its edge as two half circles.
            let at = |i: usize| {
                let (s, c) = (2.0 * PI * i as f64 / EDGE_CORNERS as f64).sin_cos();
                [tip.centre[0] + tip.end[1] * c, tip.centre[1] + tip.end[1] * s, tip.end[0]]
            };
            let half = EDGE_CORNERS / 2;
            layered.rims.push(RimBlend {
                axis: 2,
                kind: RimKind::Round { radius: snap_mm(tip.nose) },
                concave: false,
                face_up: tip.up(),
                sides: vec![(0..=half).map(at).collect(), (half..=EDGE_CORNERS).map(at).collect()],
                stops_short: false,
                read_by: RimReader::Layers,
                volume: -round,
            });
        }
    }
}

#[cfg(test)]
mod tests;
