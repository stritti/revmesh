//! Round walls meshed afresh from their border (roadmap 11.4).
//!
//! An exporter may mesh a rounded corner's wall freely, with corners all over it: each lies on
//! the cylinder, but a small facet between three of them tilts to the axis, and the outline has
//! other corners at every height. Such a wall is replaced by one strip between its two ends:
//! only the corners on its border stay, joined in the order they come round the axis. The
//! border is untouched, so a closed mesh stays closed.

// The geometry reads as in the docs: points p, q, a centre o, a radius r, the axis k.
#![allow(clippy::many_single_char_names)]

use std::collections::{HashMap, HashSet};

use crate::geom2d::P2;
use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::surface::{Facet, corner_key};

type Key = [i64; 3];

/// A facet tilted more than this to the axis (its normal's component along it) makes its wall
/// worth meshing afresh.
const TILTED: f64 = 1e-3;

/// A wall's facets are tilted less than this.
const LEANING: f64 = 0.5;

/// A round wall turns at least this far (radians); less is a strip of some other surface that a
/// large enough circle happens to fit.
const MIN_TURN: f64 = 0.2;

/// The circle nearest to `pts` (Kåsa's fit about their mean), as its centre and radius.
pub(crate) fn fit_circle(pts: &[P2]) -> Option<(P2, f64)> {
    #[allow(clippy::cast_precision_loss)] // a count of corners
    let n = pts.len() as f64;
    let mean = [0, 1].map(|i| pts.iter().map(|p| p[i]).sum::<f64>() / n);
    let (mut uu, mut uv, mut vv, mut uw, mut vw, mut w) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (u, v) = (p[0] - mean[0], p[1] - mean[1]);
        let q = u * u + v * v;
        uu += u * u;
        uv += u * v;
        vv += v * v;
        uw += u * q;
        vw += v * q;
        w += q;
    }
    let det = uu * vv - uv * uv;
    if det <= 1e-12 * (uu + vv) * (uu + vv) {
        return None;
    }
    let (cu, cv) = ((uw * vv - vw * uv) / (2.0 * det), (vw * uu - uw * uv) / (2.0 * det));
    Some(([mean[0] + cu, mean[1] + cv], (cu * cu + cv * cv + w / n).sqrt()))
}

/// The facets of `mesh` with who lies along each edge.
struct Tables {
    facets: Vec<Facet>,
    along: HashMap<(Key, Key), usize>,
    k: usize,
    tol: f64,
}

impl Tables {
    fn plan(&self, p: Vec3) -> P2 {
        [p[(self.k + 1) % 3], p[(self.k + 2) % 3]]
    }

    fn neighbours(&self, f: usize) -> impl Iterator<Item = usize> + '_ {
        let tk = self.facets[f].0.map(corner_key);
        (0..3).filter_map(move |e| self.along.get(&(tk[(e + 1) % 3], tk[e])).copied())
    }

    /// How far facet `f`'s corners lie off the circle about `o`, at most.
    fn off(&self, f: usize, o: P2, r: f64) -> f64 {
        let away = |p: &Vec3| {
            let q = self.plan(*p);
            ((q[0] - o[0]).hypot(q[1] - o[1]) - r).abs()
        };
        self.facets[f].0.iter().map(away).fold(0.0, f64::max)
    }

    /// The wall round `seed`: the facets joined to it with every corner on its cylinder, with the
    /// cylinder's centre in plan.
    fn wall(&self, seed: usize) -> Option<(Vec<usize>, P2)> {
        let mut near = vec![seed];
        for _ in 0..3 {
            let more: Vec<usize> = near.iter().flat_map(|&f| self.neighbours(f)).collect();
            near.extend(more);
            near.sort_unstable();
            near.dedup();
        }
        near.retain(|&f| self.facets[f].1[self.k].abs() < LEANING);
        // The seed's surroundings may reach past the cylinder's ends (a blend, a flat wall): only
        // the facets among other steep ones start the fit, which is repeated on what it finds.
        near.retain(|&f| f == seed || self.neighbours(f).all(|o| self.facets[o].1[self.k].abs() < LEANING));
        let mut members = near;
        let mut found: Option<(Vec<usize>, P2)> = None;
        for _ in 0..3 {
            let pts: Vec<P2> = members.iter().flat_map(|&f| self.facets[f].0).map(|p| self.plan(p)).collect();
            let (o, r) = fit_circle(&pts)?;
            let on = |f: usize| self.facets[f].1[self.k].abs() < LEANING && self.off(f, o, r) <= self.tol;
            if !on(seed) {
                return None;
            }
            let mut wall = vec![seed];
            let mut taken: HashSet<usize> = wall.iter().copied().collect();
            let mut i = 0;
            while i < wall.len() {
                for g in self.neighbours(wall[i]) {
                    if on(g) && taken.insert(g) {
                        wall.push(g);
                    }
                }
                i += 1;
            }
            let same = found.as_ref().is_some_and(|(w, _)| w.len() == wall.len());
            members.clone_from(&wall);
            found = Some((wall, o));
            if same {
                break;
            }
        }
        found
    }

    /// The strip replacing `wall` about the centre `o`; `None` when its border is not one loop
    /// running once along each end, or the strip would tilt more than the wall does.
    fn strip(&self, wall: &[usize], o: P2) -> Option<Vec<[Vec3; 3]>> {
        let k = self.k;
        let members: HashSet<usize> = wall.iter().copied().collect();
        let mut next: HashMap<Key, (Key, Vec3)> = HashMap::new();
        for &f in wall {
            let tri = self.facets[f].0;
            let tk = tri.map(corner_key);
            for e in 0..3 {
                let (a, b) = (tk[e], tk[(e + 1) % 3]);
                if !members.contains(self.along.get(&(b, a))?) && next.insert(a, (b, tri[(e + 1) % 3])).is_some() {
                    return None;
                }
            }
        }
        let start = *next.keys().min()?;
        let mut ring: Vec<Vec3> = Vec::with_capacity(next.len());
        let mut key = start;
        while let Some((b, p)) = next.remove(&key) {
            ring.push(p);
            key = b;
        }
        if !next.is_empty() || key != start || ring.len() < 4 {
            return None;
        }
        // Angles from the wall's middle direction, so none wraps round.
        let away = |p: Vec3| {
            let q = self.plan(p);
            [q[0] - o[0], q[1] - o[1]]
        };
        let mid = ring.iter().map(|p| away(*p)).fold([0.0, 0.0], |s, q| [s[0] + q[0], s[1] + q[1]]);
        let radius = away(ring[0])[0].hypot(away(ring[0])[1]);
        let angle = |p: Vec3| {
            let q = away(p);
            (mid[0] * q[1] - mid[1] * q[0]).atan2(mid[0] * q[0] + mid[1] * q[1])
        };
        let angles: Vec<f64> = ring.iter().map(|p| angle(*p)).collect();
        let (lo, hi) = angles.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), a| (l.min(*a), h.max(*a)));
        let slack = self.tol / radius;
        if hi - lo > 1.9 * std::f64::consts::PI || hi - lo < MIN_TURN.max(4.0 * slack) {
            return None;
        }
        // From one end of the wall forward to the other and back: two chains, each with the
        // end's own corners at its beginning.
        let n = ring.len();
        let at_lo = |i: usize| angles[i % n] <= lo + slack;
        let first = (0..n).find(|&i| at_lo(i) && !at_lo(i + 1))?;
        let turn = (1..n).find(|j| angles[(first + j) % n] >= hi - slack)?;
        let there: Vec<usize> = (0..=turn).map(|j| (first + j) % n).collect();
        let back: Vec<usize> = (0..=n - turn).map(|j| (first + n - j) % n).collect();
        let steady = |c: &[usize]| c.windows(2).all(|w| angles[w[1]] >= angles[w[0]] - slack);
        if !steady(&there) || !steady(&back) {
            return None;
        }
        // Zipped in the order of the angles. The corners up the wall's two ends all lie on the
        // chain back: joined to the other chain's corner beside that end, not to its own end,
        // with which they are in line.
        let inner = angles[there[1]];
        let late = if back.len() > 1 && angles[back[back.len() - 2]] >= hi - slack { hi + 2.0 * slack } else { angles[there[turn]] };
        let forward_at = |i: usize| if i == turn { late } else { angles[there[i]] };
        let back_at = |j: usize| if angles[back[j]] <= lo + slack { inner } else { angles[back[j]] };
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::with_capacity(n);
        while i + 1 < there.len() || j + 1 < back.len() {
            let forward = j + 1 >= back.len() || (i + 1 < there.len() && forward_at(i + 1) - slack / 4.0 <= back_at(j + 1));
            let (a, b) = (ring[there[i]], ring[back[j]]);
            let tri = if forward {
                i += 1;
                [a, ring[there[i]], b]
            } else {
                j += 1;
                [a, ring[back[j]], b]
            };
            let q = tri.map(corner_key);
            if q[0] != q[1] && q[1] != q[2] && q[0] != q[2] {
                out.push(tri);
            }
        }
        // Facing as the wall did, and standing straighter.
        let tilt = |n: Vec3| n[k].abs() / length(n).max(1e-300);
        let outward = |p: Vec3, n: Vec3| {
            let q = away(p);
            q[0] * n[(k + 1) % 3] + q[1] * n[(k + 2) % 3]
        };
        let side = outward(self.facets[wall[0]].0[0], self.facets[wall[0]].1).signum();
        let worst = wall.iter().map(|&f| tilt(self.facets[f].1)).fold(0.0, f64::max);
        let good = out.iter().all(|t| {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            dot(n, n) > 0.0 && outward(t[0], n) * side > 0.0 && tilt(n) < worst
        });
        good.then_some(out)
    }
}

/// `mesh` with its freely meshed round walls along the axis `k` meshed afresh, or `None` when it
/// has none. `tol` is the recognisers' fit tolerance.
pub(crate) fn straighten(mesh: &Mesh, k: usize, tol: f64) -> Option<Mesh> {
    let facets = crate::surface::facets(mesh);
    let mut along = HashMap::with_capacity(facets.len() * 3);
    for (i, (tri, _)) in facets.iter().enumerate() {
        let tk = tri.map(corner_key);
        for e in 0..3 {
            along.insert((tk[e], tk[(e + 1) % 3]), i);
        }
    }
    let t = Tables { facets, along, k, tol };
    let mut seen = vec![false; t.facets.len()];
    let mut gone = vec![false; t.facets.len()];
    let mut added = Vec::new();
    for s in 0..t.facets.len() {
        let tilt = t.facets[s].1[k].abs();
        if seen[s] || tilt.is_nan() || tilt <= TILTED || tilt >= LEANING {
            continue;
        }
        seen[s] = true;
        let Some((wall, o)) = t.wall(s) else { continue };
        for &f in &wall {
            seen[f] = true;
        }
        if let Some(strip) = t.strip(&wall, o) {
            for &f in &wall {
                gone[f] = true;
            }
            added.extend(strip);
        }
    }
    if added.is_empty() {
        return None;
    }
    let mut out: Vec<[Vec3; 3]> = t.facets.iter().zip(&gone).filter(|(_, g)| !**g).map(|(f, _)| f.0).collect();
    out.extend(added);
    Some(Mesh::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// A closed quarter disc of radius 5, 10 high, whose round wall is meshed freely: its two ends
    /// in `n` chords, and a row of corners in between turned half a chord and wavy in height.
    fn quarter(n: usize, wavy: bool) -> Mesh {
        let on = |a: f64, z: f64| [5.0 * a.cos(), 5.0 * a.sin(), z];
        let step = PI / 2.0 / n as f64;
        let ring = |z: f64| (0..=n).map(|i| on(step * i as f64, z)).collect::<Vec<Vec3>>();
        let (foot, top) = (ring(0.0), ring(10.0));
        let mut out = Vec::new();
        for i in 0..n {
            out.push([[0.0, 0.0, 0.0], foot[i + 1], foot[i]]);
            out.push([[0.0, 0.0, 10.0], top[i], top[i + 1]]);
        }
        let row = |i: usize| on(step * (i as f64 + 0.5), if wavy && i % 2 == 0 { 0.4 } else { 0.6 });
        for i in 0..n {
            let m = row(i);
            out.push([foot[i], foot[i + 1], m]);
            out.push([top[i + 1], top[i], m]);
            if i + 1 < n {
                out.extend([[m, foot[i + 1], row(i + 1)], [m, row(i + 1), top[i + 1]]]);
            }
        }
        // The wall's two ends run straight up, the flat sides close onto them.
        out.extend([[foot[0], row(0), top[0]], [foot[n], top[n], row(n - 1)]]);
        let (o, p) = ([0.0; 3], [0.0, 0.0, 10.0]);
        out.extend([[o, foot[0], top[0]], [o, top[0], p], [o, p, top[n]], [o, top[n], foot[n]]]);
        Mesh::new(out)
    }

    fn closed(mesh: &Mesh) -> bool {
        crate::sharp_core::closes_like(&mesh.triangles, std::iter::empty())
    }

    #[test]
    fn a_freely_meshed_round_wall_becomes_one_strip() {
        let mesh = quarter(8, true);
        assert!(closed(&mesh));
        let straight = straighten(&mesh, 2, 1e-3).expect("a wall to straighten");
        assert!(closed(&straight));
        let tilt = |m: &Mesh| {
            let level = |n: Vec3| n[2].abs() > 0.99;
            crate::surface::facets(m).iter().filter(|f| !level(f.1)).map(|f| f.1[2].abs()).fold(0.0, f64::max)
        };
        assert!(tilt(&mesh) > 0.05, "{}", tilt(&mesh));
        assert!(tilt(&straight) < 1e-9, "{}", tilt(&straight));
        let area = 0.5 * 25.0 * (PI / 16.0).sin() * 8.0;
        assert!((straight.volume() - 10.0 * area).abs() < 1e-9, "{}", straight.volume());
    }

    #[test]
    fn a_wall_off_its_cylinder_stays() {
        let mut mesh = quarter(8, true);
        // One corner of the row pushed 0.2 mm in: the wall is no cylinder there.
        let key = corner_key(mesh.triangles.iter().flatten().copied().find(|p| (p[2] - 0.4).abs() < 1e-9).expect("a row corner"));
        for p in mesh.triangles.iter_mut().flatten().filter(|p| corner_key(**p) == key) {
            p[0] *= 0.96;
            p[1] *= 0.96;
        }
        assert!(closed(&mesh));
        assert!(straighten(&mesh, 2, 1e-3).is_none_or(|m| closed(&m) && m.triangles.iter().flatten().any(|p| (p[2] - 0.4).abs() < 1e-9)));
        // Upright walls alone need nothing.
        assert!(straighten(&crate::synth::prism(&[[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]], &[], 2.0, [0.0; 3]), 2, 1e-3).is_none());
    }
}
