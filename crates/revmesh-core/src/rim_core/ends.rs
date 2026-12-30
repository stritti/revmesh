//! Where a band ends on a wall that goes on beyond it: folding the band flat closes the notch it
//! left, and with it covers a piece of that wall. The piece is carved out of the wall's facets. And
//! whether the sharp edge goes on where the band ends.

use std::collections::{HashMap, HashSet};

use crate::geom2d::{P2, cross as cross2, dot as dot2, sub as sub2};
use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::sharp_core::{Face, untangle};
use crate::surface::corner_key;

use super::{Key, RimBlend, SMOOTH, STRAIGHT, circle};

/// A piece of a wall that is covered now, facing against the wall, and the wall's normal.
pub(super) type Covered = ([Vec3; 3], Vec3);

/// Two facets whose normals' cosine is at least this may lie in one plane.
const LEVEL: f64 = 0.99999;

/// At most this many rounds of [`seamed`], each halving what is left of an edge's corners.
const MAX_ROUNDS: usize = 12;

/// `tris` with the pieces `covered` taken out of the facets in their planes. `None` where a plane's
/// facets make no region without them.
pub(super) fn carved(mut tris: Vec<[Vec3; 3]>, mut covered: Vec<Covered>, tol: f64) -> Option<Vec<[Vec3; 3]>> {
    while let Some((first, normal)) = covered.pop() {
        let face = Face { normal, offset: dot(first[0], normal) };
        let level = |t: &[Vec3; 3]| t.iter().all(|p| (dot(*p, normal) - face.offset).abs() <= tol);
        let mut region = vec![first];
        covered.retain(|(t, n)| {
            let here = dot(*n, normal) >= LEVEL && level(t);
            if here {
                region.push(*t);
            }
            !here
        });
        tris.retain(|t| {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let here = level(t) && dot(n, normal) >= LEVEL * length(n);
            if here {
                region.push(*t);
            }
            !here
        });
        // How much of the wall is covered says nothing here: a low wall may be so nearly whole.
        tris.extend(untangle(region, &[face], &[0], &|_| vec![0], f64::INFINITY)?);
    }
    Some(tris)
}

/// `tris` with every open edge split at the corners of other open edges lying on it, within `tol`:
/// two walls carved each on its own have their common edge cut in different places.
pub(super) fn seamed(mut tris: Vec<[Vec3; 3]>, tol: f64) -> Vec<[Vec3; 3]> {
    for _ in 0..MAX_ROUNDS {
        let mut balance: HashMap<(Key, Key), i32> = HashMap::with_capacity(tris.len() * 3);
        for t in &tris {
            let k = t.map(corner_key);
            for e in 0..3 {
                *balance.entry((k[e], k[(e + 1) % 3])).or_default() += 1;
                *balance.entry((k[(e + 1) % 3], k[e])).or_default() -= 1;
            }
        }
        let open: HashSet<(Key, Key)> = balance.into_iter().filter(|(e, n)| *n > 0 && e.0 != e.1).map(|(e, _)| e).collect();
        if open.is_empty() {
            break;
        }
        let ends: HashSet<Key> = open.iter().flat_map(|e| [e.0, e.1]).collect();
        let mut corners: Vec<(Key, Vec3)> = tris.iter().flatten().map(|p| (corner_key(*p), *p)).filter(|c| ends.contains(&c.0)).collect();
        corners.sort_unstable_by_key(|c| c.0);
        corners.dedup_by_key(|c| c.0);
        let count = tris.len();
        let mut next = Vec::with_capacity(count);
        for t in tris {
            let k = t.map(corner_key);
            // The corner nearest the middle of one of its open edges.
            let split = (0..3).filter(|&e| open.contains(&(k[e], k[(e + 1) % 3]))).find_map(|e| {
                let (a, along) = (t[e], sub(t[(e + 1) % 3], t[e]));
                let len = length(along);
                let share = |p: Vec3| dot(sub(p, a), along) / (len * len);
                let on = corners.iter().filter(|(key, p)| {
                    !k.contains(key) && (0.0..=1.0).contains(&share(*p)) && length(cross(sub(*p, a), along)) <= tol * len
                });
                on.min_by(|p, q| (share(p.1) - 0.5).abs().total_cmp(&(share(q.1) - 0.5).abs())).map(|p| (e, p.1))
            });
            if let Some((e, p)) = split {
                let (a, b, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
                next.extend([[a, p, c], [p, b, c]]);
            } else {
                next.push(t);
            }
        }
        tris = next;
        if tris.len() == count {
            break;
        }
    }
    tris
}

/// Looks at how the sharp edge goes on in `mesh`, the sharp part, beyond the ends of `rim`: says in
/// `rim` whether it does without a corner, and returns whether it is the very same edge there, a line
/// or a circle going on, which no treatment covers in part.
pub(super) fn settle(rim: &mut RimBlend, mesh: &Mesh, tol: f64) -> bool {
    let k = rim.axis;
    let plan = |p: Vec3| -> P2 { [p[(k + 1) % 3], p[(k + 2) % 3]] };
    // Each end with the side's corners from there on; a corner two sides share is no end.
    let tips = rim.sides.iter().flat_map(|s| [s[0], s[s.len() - 1]]).map(corner_key);
    let mut count: HashMap<Key, usize> = HashMap::new();
    tips.for_each(|key| *count.entry(key).or_default() += 1);
    let from_ends: HashMap<Key, Vec<Vec3>> = rim
        .sides
        .iter()
        .flat_map(|s| [s.clone(), s.iter().rev().copied().collect()])
        .filter(|s| count[&corner_key(s[0])] == 1)
        .map(|s| (corner_key(s[0]), s))
        .collect();
    if from_ends.is_empty() {
        return false;
    }
    // The face's border at those ends, but where its walls stand on the other side of it than the rim's.
    let Some(h) = rim.sides.first().map(|s| s[0][k]) else { return false };
    let below = rim.face_up != rim.concave;
    let level = |t: &[Vec3; 3]| t.iter().all(|p| (p[k] - h).abs() <= tol);
    let mut border: HashSet<(Key, Key)> = HashSet::new();
    let mut places: HashMap<Key, Vec3> = HashMap::new();
    for t in mesh.triangles.iter().filter(|t| !level(t) && t.iter().any(|p| from_ends.contains_key(&corner_key(*p)))) {
        for e in 0..3 {
            let (a, b, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            if (a[k] - h).abs() <= tol && (b[k] - h).abs() <= tol && (c[k] < h) == below {
                border.extend([(corner_key(a), corner_key(b)), (corner_key(b), corner_key(a))]);
                places.extend([(corner_key(a), a), (corner_key(b), b)]);
            }
        }
    }
    let mut midway = false;
    for (end, next) in border {
        let Some(side) = from_ends.get(&end) else { continue };
        if next == corner_key(side[1]) {
            continue;
        }
        let (p, q) = (plan(side[0]), plan(places[&next]));
        let (u, v) = (sub2(p, plan(side[1])), sub2(q, p));
        let lengths = u[0].hypot(u[1]) * v[0].hypot(v[1]);
        if dot2(u, v) < SMOOTH * lengths {
            continue;
        }
        rim.stops_short = true;
        midway |= if side.len() == 2 {
            cross2(u, v).abs() <= STRAIGHT * lengths
        } else {
            circle(p, plan(side[side.len() / 2]), plan(side[side.len() - 1]))
                .is_some_and(|(o, r)| ((q[0] - o[0]).hypot(q[1] - o[1]) - r).abs() <= tol)
        };
    }
    midway
}
