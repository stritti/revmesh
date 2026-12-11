//! Round holes in a combined extrusion: through holes and blind holes along X, Y or Z.
//!
//! mesh2cad writes them as `hole_<n>_d` and the hole's two coordinates across its axis, a blind
//! one with `hole_<n>_depth` (`csg.py`). Exporters mesh a bore's wall with corners staggered
//! along it (SolidCraft's standard export does), so its facets are tilted a little to every axis.
//! The bores are found first: facets nearly parallel to an axis, grouped by shared corners, whose
//! corners all lie on one circle round the axis, facing its centre, and going right round it.
//! They are set aside; the rest of the part shows each bore as a round opening through an outline
//! (a through hole) or a round cut from a face (a blind hole), which then becomes the hole.
//!
//! Roadmap 3.12: two bores may cross inside the part. The crossing leaves a gap in each bore's
//! wall (where the other's cylinder runs through it), and the two walls share corners along
//! their intersection curve, so their facets may land in one group. Such a group is split by
//! circle consensus, and a bore is accepted with a gap when the gap's arc lies inside another
//! bore's cylinder — the bores cross there.

#![allow(clippy::many_single_char_names)] // points a, b, c, p, q, as in the geometry

use std::collections::HashMap;

use super::silhouette::P2;

use crate::mesh::Vec3;
use crate::recognize::Axis;

/// A facet: its corners and its unit normal.
type Facet = ([Vec3; 3], Vec3);

/// A bore's facet is this nearly parallel to its axis: its normal's component along it (about 3°).
const BORE_PARALLEL: f64 = 0.05;

/// A facet joins a found bore's wall only this nearly parallel to its axis (30°): a narrow facet
/// where the corners are staggered tilts more than the candidates, never across the axis.
const WALL_ALONG: f64 = 0.5;

/// A bore has at least this many corners round it.
const MIN_CORNERS: usize = 8;

/// Its corners leave no gap round the axis wider than this (as a plate's holes, 45°).
const MAX_GAP: f64 = std::f64::consts::FRAC_PI_4;

/// A bore: a round hole's wall, its circle in the axis's profile coordinates, from `lo` to `hi`
/// along the axis.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Bore {
    pub(super) axis: Axis,
    pub(super) centre: P2,
    pub(super) r: f64,
    pub(super) lo: f64,
    pub(super) hi: f64,
    /// The mouth ring on the +axis face, in the axis's profile coordinates, counter-clockwise.
    pub(super) mouth: Vec<P2>,
    /// How far inside its circle a corner of the wall may lie (0 for an exact wall): where an
    /// exporter cut the faceted cylinder with another faceted surface, the corners along the
    /// intersection lie on the cylinder's chords, up to the chords' sagitta inside the circle.
    pub(super) slack: f64,
    /// The faceted wall's polygon corners round the circle, by angle (empty for an exact wall):
    /// a corner inside the circle lies on the chord between two of them.
    pub(super) polygon: Vec<P2>,
}

impl Bore {
    /// The rectangle the bore covers seen along `axis` (another axis), as two counter-clockwise
    /// triangles in that axis's profile coordinates: its span along its own axis by its circle's
    /// diameter.
    pub(super) fn across(&self, axis: Axis) -> [[P2; 3]; 2] {
        let a = self.axis.index();
        let centre = self.axis.world([0.0; 3], self.centre[0], self.centre[1], 0.0);
        // The third axis, square to both.
        let c = 3 - a - axis.index();
        let corner = |along: f64, side: f64| {
            let mut p = centre;
            p[a] = along;
            p[c] = centre[c] + side * self.r;
            let q = axis.rotate(p);
            [q[0], q[1]]
        };
        let [p, q, r, s] = [corner(self.lo, -1.0), corner(self.hi, -1.0), corner(self.hi, 1.0), corner(self.lo, 1.0)];
        let ccw = |t: [P2; 3]| {
            let area = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
            if area < 0.0 { [t[0], t[2], t[1]] } else { t }
        };
        [ccw([p, q, r]), ccw([p, r, s])]
    }

    /// Whether the point (part coordinates) lies on the bore's wall: on its cylinder, within its
    /// span.
    fn holds(&self, p: Vec3, tol: f64) -> bool {
        let q = self.axis.rotate(p);
        let off = (q[0] - self.centre[0]).hypot(q[1] - self.centre[1]) - self.r;
        let along = q[2] >= self.lo - self.slack - tol && q[2] <= self.hi + self.slack + tol;
        along && (off.abs() <= tol || off < 0.0 && on_chord(&self.polygon, self.centre, [q[0], q[1]], tol))
    }

    /// Whether every corner of `ring` lies on the bore's circle.
    pub(super) fn matches(&self, ring: &[P2], tol: f64) -> bool {
        ring.len() >= MIN_CORNERS && ring.iter().all(|p| ((p[0] - self.centre[0]).hypot(p[1] - self.centre[1]) - self.r).abs() <= tol)
    }

    /// Whether the world point `p` lies strictly inside the bore's cylinder, within its span:
    /// where another bore crosses this one, its wall's gap lies inside the other's cylinder.
    fn inside(&self, p: Vec3, tol: f64) -> bool {
        let q = self.axis.rotate(p);
        (q[0] - self.centre[0]).hypot(q[1] - self.centre[1]) < self.r - tol && q[2] > self.lo + tol && q[2] < self.hi - tol
    }
}

/// The bores among `facets`, the facets left over, and the bores' walls with each one's axis.
pub(super) fn find_bores(facets: &[Facet], tol: f64) -> (Vec<Bore>, Vec<Facet>, Vec<(Axis, Facet)>) {
    let mut taken: Vec<Option<Axis>> = vec![None; facets.len()];
    let mut bores = Vec::new();
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let a = axis.index();
        // Nearly parallel to the axis (flat sides too: they fit no circle).
        let candidates: Vec<usize> = (0..facets.len()).filter(|&i| taken[i].is_none() && facets[i].1[a].abs() <= BORE_PARALLEL).collect();
        for group in groups(facets, &candidates) {
            if let Some(bore) = bore(facets, &group, axis, tol) {
                for &i in &group {
                    taken[i] = Some(axis);
                }
                bores.push(bore);
            }
        }
    }
    // Roadmap 3.12: bores that cross each other have a gap in their wall, and their facets may
    // share a group (they meet along the intersection curve). Split such groups by circle
    // consensus and take a bore whose gaps all lie inside another bore's cylinder.
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        loop {
            let a = axis.index();
            let candidates: Vec<usize> =
                (0..facets.len()).filter(|&i| taken[i].is_none() && facets[i].1[a].abs() <= BORE_PARALLEL).collect();
            if candidates.is_empty() {
                break;
            }
            let mut progress = false;
            for group in groups(facets, &candidates) {
                if let Some((bore, members)) = crossed_bore(facets, &group, axis, tol, &bores) {
                    for &i in &members {
                        taken[i] = Some(axis);
                    }
                    bores.push(bore);
                    progress = true;
                    break; // re-group what is left of the candidates
                }
            }
            if !progress {
                break;
            }
        }
    }
    // A facet tilted more than the candidates (a narrow one where the corners are staggered) is
    // the bore's too when all its corners lie on the bore's cylinder and it runs along the axis
    // (a blind hole's floor made of the rim's corners only lies on the cylinder too, across it).
    for (i, (t, n)) in facets.iter().enumerate() {
        if taken[i].is_none() {
            taken[i] = bores.iter().find(|b| n[b.axis.index()].abs() <= WALL_ALONG && t.iter().all(|p| b.holds(*p, tol))).map(|b| b.axis);
        }
    }
    // Sized up front: collecting a filter grows by doubling, up to twice the facets' bytes.
    let mut rest = Vec::with_capacity(taken.iter().filter(|t| t.is_none()).count());
    rest.extend(facets.iter().zip(&taken).filter(|(_, t)| t.is_none()).map(|(f, _)| *f));
    let walls = facets.iter().zip(&taken).filter_map(|(f, t)| t.map(|axis| (axis, *f))).collect();
    (bores, rest, walls)
}

/// A 45° chamfer on a bore's mouth where it opens on one of the box's faces (mesh2cad's
/// `hole_<n>_chamfer`, `csg.py` `_attach_chamfer`): a cone from the bore's circle out to a circle
/// as much wider as it is deep. Prusa's printed parts carry one on the bed side of most holes.
/// Each found cone's facets are taken from `rest` and returned with their bore's axis; the bore
/// is extended to the face, and the chamfers' depths, at its low and its high end (0 for none),
/// are returned per bore.
pub(super) fn find_chamfers(bores: &mut [Bore], rest: &mut Vec<Facet>, size: [f64; 3], tol: f64) -> (Vec<[f64; 2]>, Vec<(Axis, Facet)>) {
    let mut chamfers = vec![[0.0; 2]; bores.len()];
    let mut cones = Vec::new();
    for (k, b) in bores.iter_mut().enumerate() {
        let a = b.axis.index();
        // Both ends' mouths on the box's faces first, then mouths inside the part: an inner mouth
        // needs the other end to open on the box, which that end's own chamfer may bring it to.
        for (inner_pass, (end, sign)) in [false, true].into_iter().flat_map(|p| [(p, (0, -1.0)), (p, (1, 1.0))]) {
            if chamfers[k][end] > 0.0 {
                continue;
            }
            // The box's face the mouth may open on, and the wall's end.
            let (box_face, wall0) = if end == 0 { (0.0, b.lo) } else { (size[a], b.hi) };
            if (box_face - wall0).abs() <= tol {
                continue;
            }
            // A faceted wall cut by a faceted cone (`Bore::slack`) ends on staggered corners, each
            // up to the two surfaces' sagittas inside them: the cone is as wide at the face as it
            // was for a smooth one, so its depth is read there.
            let slack = |c: f64| b.slack * (2.0 + c / b.r);
            // Every corner on the cone, the facet facing its axis and out of the face.
            let members = |wall: f64, c: f64, over: f64| -> Vec<usize> {
                let s = slack(c);
                let on_cone = |q: Vec3| {
                    let beyond = sign * (q[2] - wall);
                    let dev = (q[0] - b.centre[0]).hypot(q[1] - b.centre[1]) - b.r - beyond;
                    // Only along the seam may a corner lie inside the cone (on the bore's chords); the
                    // rest are the cone polygon's own corners, on it.
                    let inside = if over > 0.0 || beyond <= s + tol { s } else { 0.0 };
                    beyond >= -s - tol && beyond <= c + s + tol && dev <= over + 2.0 * tol && dev >= -inside - 2.0 * tol
                };
                (0..rest.len())
                    .filter(|&i| {
                        let (t, n) = rest[i];
                        let m = b.axis.rotate(n);
                        let q = t.map(|p| b.axis.rotate(p));
                        let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
                        sign * m[2] > 0.5
                            && m[0] * (b.centre[0] - mid[0]) + m[1] * (b.centre[1] - mid[1]) > 0.0
                            && q.iter().all(|&p| on_cone(p))
                    })
                    .collect()
            };
            // The mouth opens on the box's face, or on a face inside the part (a countersink in a
            // plate below a taller part's top): where the cone from the wall ends, if a face across
            // the axis meets it there all round, and the bore's other end opens on the box.
            let faces = if inner_pass {
                let Some(inner) = inner_mouth(b, rest, &members, wall0, (box_face - wall0).abs(), sign, slack, size, tol) else { continue };
                vec![inner]
            } else {
                vec![box_face]
            };
            let mut accepted = None;
            for face in faces {
                let mut wall = wall0;
                let mut c = (face - wall).abs();
                // A faceted wall's lowest corner lies up to the slack short of the true end: first look
                // that much beyond the cone too.
                let mut found = members(wall, c, 2.0 * slack(c));
                if b.slack > 0.0 {
                    let wide = found
                        .iter()
                        .flat_map(|&i| rest[i].0)
                        .map(|p| b.axis.rotate(p))
                        .filter(|q| (q[2] - face).abs() <= tol)
                        .map(|q| (q[0] - b.centre[0]).hypot(q[1] - b.centre[1]))
                        .fold(0.0, f64::max);
                    if wide - b.r <= tol {
                        continue;
                    }
                    c = wide - b.r;
                    wall = face - sign * c;
                    found = members(wall, c, 0.0);
                }
                let corners: Vec<Vec3> = found.iter().flat_map(|&i| rest[i].0).map(|p| b.axis.rotate(p)).collect();
                // Right round at the wall and at the face.
                let round = |at: f64, within: f64| {
                    let ring: Vec<Vec3> = corners.iter().copied().filter(|q| (q[2] - at).abs() <= within).collect();
                    ring.len() >= MIN_CORNERS && coverage_gaps(&ring, b.centre, MAX_GAP).is_empty()
                };
                if round(wall, slack(c) + tol) && round(face, tol) {
                    accepted = Some((face, c, found));
                    break;
                }
            }
            let Some((face, c, members)) = accepted else { continue };
            chamfers[k][end] = c;
            if end == 0 {
                b.lo = face;
            } else {
                b.hi = face;
            }
            let mut taken = vec![false; rest.len()];
            for &i in &members {
                taken[i] = true;
                cones.push((b.axis, rest[i]));
            }
            let mut i = 0;
            rest.retain(|_| {
                i += 1;
                !taken[i - 1]
            });
        }
    }
    (chamfers, cones)
}

/// The level of a chamfer's mouth inside the part, `sign` beyond the bore's wall end `wall` (the box's
/// face lies `to_box` beyond it): where the 45° cone round the bore (`members`, read as far as the
/// box) ends, if a face across the axis, facing out of the mouth, meets the cone's outer ring there,
/// and the bore's other end opens on the box's face (the hole is then written from there).
#[allow(clippy::too_many_arguments)] // the bore, its cone's facets and the reading's frame
fn inner_mouth(
    b: &Bore,
    rest: &[Facet],
    members: &dyn Fn(f64, f64, f64) -> Vec<usize>,
    wall: f64,
    to_box: f64,
    sign: f64,
    slack: impl Fn(f64) -> f64,
    size: [f64; 3],
    tol: f64,
) -> Option<f64> {
    let a = b.axis.index();
    let other = if sign < 0.0 { b.hi } else { b.lo };
    let other_face = if sign < 0.0 { size[a] } else { 0.0 };
    if (other - other_face).abs() > tol {
        return None;
    }
    let deep = members(wall, to_box, 2.0 * slack(to_box));
    let reach = deep.iter().flat_map(|&i| rest[i].0).map(|p| sign * (b.axis.rotate(p)[2] - wall)).fold(0.0, f64::max);
    if reach <= tol || reach >= to_box - tol {
        return None;
    }
    let face = wall + sign * reach;
    // The face's corners on the cone's outer circle, round it.
    let outer = b.r + reach;
    let ring: Vec<Vec3> = rest
        .iter()
        .filter(|(_, n)| sign * b.axis.rotate(*n)[2] > 1.0 - 1e-6)
        .flat_map(|(t, _)| t.iter().map(|p| b.axis.rotate(*p)))
        .filter(|q| {
            (q[2] - face).abs() <= tol && ((q[0] - b.centre[0]).hypot(q[1] - b.centre[1]) - outer).abs() <= 2.0 * tol + slack(reach)
        })
        .collect();
    (ring.len() >= MIN_CORNERS && coverage_gaps(&ring, b.centre, MAX_GAP).is_empty()).then_some(face)
}

/// A 45° taper under a blind bore's floor (mesh2cad's `chamfer_in`, `csg.py` `_attach_chamfer`): a
/// cone from the bore's circle in to a circle as much narrower as it is deep, and a flat floor
/// there. Prusa's printed parts carry one in the recess of a nut trap. Each found taper's cone and
/// floor are taken from `rest`, and the bore's floor is put back where its wall ends (a fan of its
/// corners there), so the blind cut is found as for a plain blind hole; the taper's depth is
/// returned per bore (0 for none).
pub(super) fn find_tapers(bores: &[Bore], rest: &mut Vec<Facet>, size: [f64; 3], tol: f64) -> Vec<f64> {
    let mut tapers = vec![0.0; bores.len()];
    for (k, b) in bores.iter().enumerate() {
        let a = b.axis.index();
        // A blind end: the wall stops short of the face, and deeper lies the `sign` way.
        for (wall, sign) in [(b.lo, -1.0), (b.hi, 1.0)] {
            if wall <= tol || wall >= size[a] - tol {
                continue;
            }
            let local = |i: usize| -> ([Vec3; 3], Vec3) { (rest[i].0.map(|p| b.axis.rotate(p)), b.axis.rotate(rest[i].1)) };
            let rho = |q: Vec3| (q[0] - b.centre[0]).hypot(q[1] - b.centre[1]);
            // Every corner on the cone narrowing from the wall, the facet facing back up the bore
            // and in to its axis.
            let on_cone = |q: Vec3| {
                let beyond = sign * (q[2] - wall);
                beyond >= -tol && beyond <= b.r - tol && (rho(q) - b.r + beyond).abs() <= 2.0 * tol
            };
            let members: Vec<usize> = (0..rest.len())
                .filter(|&i| {
                    let (q, m) = local(i);
                    let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
                    -sign * m[2] > 0.5
                        && m[0] * (b.centre[0] - mid[0]) + m[1] * (b.centre[1] - mid[1]) > 0.0
                        && q.iter().all(|&p| on_cone(p))
                })
                .collect();
            let corners: Vec<Vec3> = members.iter().flat_map(|&i| local(i).0).collect();
            let c = corners.iter().map(|q| sign * (q[2] - wall)).fold(0.0, f64::max);
            if c <= tol {
                continue;
            }
            let bottom = wall + sign * c;
            let ring = |at: f64| -> Vec<Vec3> { corners.iter().copied().filter(|q| (q[2] - at).abs() <= tol).collect() };
            let round = |r: &[Vec3]| r.len() >= MIN_CORNERS && coverage_gaps(r, b.centre, MAX_GAP).is_empty();
            let top = ring(wall);
            if !round(&top) || !round(&ring(bottom)) {
                continue;
            }
            // The flat floor within the narrower circle, facing back up the bore.
            let floor: Vec<usize> = (0..rest.len())
                .filter(|&i| {
                    let (q, m) = local(i);
                    -sign * m[2] >= 1.0 - super::PARALLEL && q.iter().all(|&p| (p[2] - bottom).abs() <= tol && rho(p) <= b.r - c + tol)
                })
                .collect();
            let floor_area: f64 = floor.iter().map(|&i| area(&rest[i].0)).sum();
            // As large as the polygon of the cone's corners round it.
            let disc = polygon_area(b.centre, &ring(bottom));
            if (floor_area - disc).abs() > tol * std::f64::consts::TAU * b.r {
                continue;
            }
            tapers[k] = c;
            let mut taken = vec![false; rest.len()];
            for &i in members.iter().chain(&floor) {
                taken[i] = true;
            }
            let mut i = 0;
            rest.retain(|_| {
                i += 1;
                !taken[i - 1]
            });
            rest.extend(fan(b, &top, wall, -sign));
        }
    }
    tapers
}

/// The disc of bore `b` at `at` along its axis, facing `facing` (±1) along it: a fan of the
/// corners `ring` (in the axis's frame) about its centre, as facets of the mesh.
fn fan(b: &Bore, ring: &[Vec3], at: f64, facing: f64) -> Vec<Facet> {
    let mut angles: Vec<f64> = ring.iter().map(|q| (q[1] - b.centre[1]).atan2(q[0] - b.centre[0])).collect();
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|x, y| (*x - *y).abs() <= 1e-9);
    let point = |t: f64| [b.centre[0] + b.r * t.cos(), b.centre[1] + b.r * t.sin(), at];
    let centre = [b.centre[0], b.centre[1], at];
    let n = b.axis.unrotate([0.0, 0.0, facing]);
    (0..angles.len())
        .map(|i| {
            let (p, q) = (point(angles[i]), point(angles[(i + 1) % angles.len()]));
            // Counter-clockwise seen from where it faces.
            let t = if facing > 0.0 { [centre, p, q] } else { [centre, q, p] };
            (t.map(|v| b.axis.unrotate(v)), n)
        })
        .collect()
}

/// The area of the polygon of the corners `ring` (in an axis's frame) taken round `centre`.
fn polygon_area(centre: P2, ring: &[Vec3]) -> f64 {
    let mut angles: Vec<(f64, P2)> = ring.iter().map(|q| ((q[1] - centre[1]).atan2(q[0] - centre[0]), [q[0], q[1]])).collect();
    angles.sort_by(|x, y| x.0.total_cmp(&y.0));
    let n = angles.len();
    (0..n).map(|i| angles[i].1[0] * angles[(i + 1) % n].1[1] - angles[(i + 1) % n].1[0] * angles[i].1[1]).sum::<f64>().abs() / 2.0
}

/// The area of the facet `t`.
fn area(t: &[Vec3; 3]) -> f64 {
    let (u, v) = ([0, 1, 2].map(|i| t[1][i] - t[0][i]), [0, 1, 2].map(|i| t[2][i] - t[0][i]));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0
}

/// The facets `among` grouped by the corners they share.
pub(super) fn groups(facets: &[Facet], among: &[usize]) -> Vec<Vec<usize>> {
    let key = |p: &Vec3| p.map(f64::to_bits);
    let mut parent: Vec<usize> = (0..among.len()).collect();
    let mut owner: HashMap<[u64; 3], usize> = HashMap::new();
    for (k, &i) in among.iter().enumerate() {
        for p in &facets[i].0 {
            match owner.get(&key(p)) {
                Some(&j) => {
                    let (a, b) = (root(&mut parent, k), root(&mut parent, j));
                    parent[a] = b;
                }
                None => {
                    owner.insert(key(p), k);
                }
            }
        }
    }
    let mut out: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for (k, &i) in among.iter().enumerate() {
        let r = root(&mut parent, k);
        out.entry(r).or_default().push(i);
    }
    out.into_values().collect()
}

/// The root of `i`'s set in the union-find forest `parent`, its path halved on the way.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The group as a bore along `axis`, if it is one.
fn bore(facets: &[Facet], group: &[usize], axis: Axis, tol: f64) -> Option<Bore> {
    let corners: Vec<Vec3> = group.iter().flat_map(|&i| facets[i].0).map(|p| axis.rotate(p)).collect();
    let mut flat: Vec<P2> = corners.iter().map(|q| [q[0], q[1]]).collect();
    if flat.len() < MIN_CORNERS {
        return None;
    }
    let (centre, r, slack, polygon) = faceted_circle(&mut flat, tol)?;
    drop(flat);
    // Facing the centre: a hole, not a boss.
    for &i in group {
        let (t, n) = facets[i];
        let m = axis.rotate(n);
        let q = t.map(|p| axis.rotate(p));
        let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
        if m[0] * (centre[0] - mid[0]) + m[1] * (centre[1] - mid[1]) <= 0.0 {
            return None;
        }
    }
    // Right round the axis, and so are its ends, each square to it: seen across the axis the bore
    // then covers a rectangle (a hole ending in a slanted face stays an opening of its facets).
    let round = |at: Option<f64>| {
        let mut angles: Vec<f64> = corners
            .iter()
            .filter(|q| at.is_none_or(|w| (q[2] - w).abs() <= 2.0 * slack + tol))
            .map(|q| (q[1] - centre[1]).atan2(q[0] - centre[0]))
            .collect();
        angles.sort_by(f64::total_cmp);
        let (Some(first), Some(last)) = (angles.first(), angles.last()) else { return false };
        let wrap = first + std::f64::consts::TAU - last;
        angles.windows(2).map(|w| w[1] - w[0]).chain([wrap]).all(|gap| gap <= MAX_GAP)
    };
    let lo = corners.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    let hi = corners.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
    let mouth = mouth_ring(&corners, centre, hi, tol);
    (round(None) && round(Some(lo)) && round(Some(hi))).then_some(Bore { axis, centre, r, lo, hi, mouth, slack, polygon })
}

/// The circle `flat` lies on, and how far inside it a corner may lie (0 when all lie on it).
///
/// An exporter that cuts one faceted surface with another (a CSG modeller, or an STL tool's
/// boolean) leaves the corners along the intersection on the cylinder's chords, not on its
/// circle: the polygon's own corners lie on the circle, the others inside it, each on the chord
/// between the two polygon corners on either side of it. Then the circle is the one through the
/// outermost corners, the slack is the widest chord's sagitta, and the polygon its corners by
/// angle.
///
/// `flat` is scratch: the corners are deduplicated in place (a corner is shared by several
/// facets and repeated along the axis), so a dense bore at the recognition ceiling allocates
/// nothing more than the few polygon corners.
fn faceted_circle(flat: &mut Vec<P2>, tol: f64) -> Option<(P2, f64, f64, Vec<P2>)> {
    let (centre, r) = crate::plate::fit_circle(flat)?;
    let off = |c: P2, p: &P2| (p[0] - c[0]).hypot(p[1] - c[1]);
    if flat.iter().all(|p| (off(centre, p) - r).abs() <= tol) {
        return Some((centre, r, 0.0, Vec::new()));
    }
    flat.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    flat.dedup();
    let far = flat.iter().map(|p| off(centre, p)).fold(0.0, f64::max);
    let outer: Vec<P2> = flat.iter().copied().filter(|p| off(centre, p) >= far - 4.0 * tol).collect();
    if outer.len() < MIN_CORNERS {
        return None;
    }
    let (centre, r) = crate::plate::fit_circle(&outer)?;
    if outer.iter().any(|p| (off(centre, p) - r).abs() > tol) {
        return None;
    }
    // The polygon's corners round the circle, no gap wider than a bore's.
    let angle = |p: &P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let mut poly: Vec<(f64, P2)> = outer.into_iter().map(|p| (angle(&p), p)).collect();
    poly.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    poly.dedup_by(|a, b| (a.0 - b.0).abs() <= 1e-9);
    let n = poly.len();
    if n < MIN_CORNERS {
        return None;
    }
    let gap = |i: usize| if i + 1 < n { poly[i + 1].0 - poly[i].0 } else { poly[0].0 + std::f64::consts::TAU - poly[i].0 };
    let widest = (0..n).map(gap).fold(0.0, f64::max);
    if widest > MAX_GAP {
        return None;
    }
    let polygon: Vec<P2> = poly.into_iter().map(|(_, p)| p).collect();
    // Every other corner on the chord between its two neighbours on the polygon.
    if flat.iter().any(|p| (off(centre, p) - r).abs() > tol && !on_chord(&polygon, centre, *p, tol)) {
        return None;
    }
    Some((centre, r, r * (1.0 - (widest / 2.0).cos()), polygon))
}

/// Whether `p` lies on the chord between its two neighbours round `centre` on `polygon` (its
/// corners by angle).
fn on_chord(polygon: &[P2], centre: P2, p: P2, tol: f64) -> bool {
    let n = polygon.len();
    if n < 2 {
        return false;
    }
    let angle = |q: &P2| (q[1] - centre[1]).atan2(q[0] - centre[0]);
    let a = angle(&p);
    let i = polygon.partition_point(|q| angle(q) <= a);
    let (u, v) = (polygon[(i + n - 1) % n], polygon[i % n]);
    let (dx, dy) = (v[0] - u[0], v[1] - u[1]);
    let len = dx.hypot(dy);
    len > tol && ((p[0] - u[0]) * dy - (p[1] - u[1]) * dx).abs() / len <= tol
}

/// The corners at height `w` (within `tol`), as a ring round `centre`, counter-clockwise.
fn mouth_ring(corners: &[Vec3], centre: P2, w: f64, tol: f64) -> Vec<P2> {
    let mut ring: Vec<(f64, P2)> =
        corners.iter().filter(|q| (q[2] - w).abs() <= tol).map(|q| ((q[1] - centre[1]).atan2(q[0] - centre[0]), [q[0], q[1]])).collect();
    ring.sort_by(|a, b| a.0.total_cmp(&b.0));
    ring.dedup_by(|a, b| (a.0 - b.0).abs() <= 1e-9);
    ring.into_iter().map(|(_, p)| p).collect()
}

/// The angles about `centre` that `corners` (already in the axis's profile frame) leave
/// uncovered, each as its `(start, end)` arc in radians, only those wider than `min`.
fn coverage_gaps(corners: &[Vec3], centre: P2, min: f64) -> Vec<(f64, f64)> {
    let mut angles: Vec<f64> = corners.iter().map(|q| (q[1] - centre[1]).atan2(q[0] - centre[0])).collect();
    angles.sort_by(f64::total_cmp);
    let n = angles.len();
    (0..n)
        .filter_map(|i| {
            let (a, b) = (angles[i], angles[(i + 1) % n]);
            let gap = if i + 1 < n { b - a } else { b + std::f64::consts::TAU - a };
            (gap > min).then_some((a, a + gap))
        })
        .collect()
}

/// Whether the arc of the cylinder about `centre` of radius `r` along `axis`, from angle `a0` to
/// `a1` at heights within `[lo, hi]`, lies inside another bore's cylinder: the bores cross there.
#[allow(clippy::too_many_arguments)] // the arc's circle, span and angles, and the other bores
fn gap_covered(axis: Axis, centre: P2, r: f64, lo: f64, hi: f64, a0: f64, a1: f64, others: &[Bore], tol: f64) -> bool {
    // Interior samples across the gap's arc and the bore's span: the wall is missing at every
    // height there, so each sample must lie strictly inside another bore of a different axis.
    (1..=3).all(|i| {
        let ang = a0 + (a1 - a0) * (f64::from(i) - 0.5) / 3.0;
        (1..=3).all(|j| {
            let w = lo + (hi - lo) * (f64::from(j) - 0.5) / 3.0;
            let p = axis.unrotate([centre[0] + r * ang.cos(), centre[1] + r * ang.sin(), w]);
            others.iter().any(|b| b.axis != axis && b.inside(p, tol))
        })
    })
}

/// The group as a bore another bore crosses (roadmap 3.12), if it is one: its facets' corners lie
/// on one circle round `axis` and face its centre, its ends go all the way round (the mouths stay
/// complete rings), and every gap wider than [`MAX_GAP`] in its wall lies inside another bore's
/// cylinder. Returns the bore and the group's facets that belong to it — the group may mix axes,
/// as crossing bores share corners along their intersection curve, so the circle consensus
/// (a fixed-seed RANSAC, as a rim loop's in roadmap 6.2) picks the facets of one bore out of it.
fn crossed_bore(facets: &[Facet], group: &[usize], axis: Axis, tol: f64, others: &[Bore]) -> Option<(Bore, Vec<usize>)> {
    let corners: Vec<Vec3> = group.iter().flat_map(|&i| facets[i].0).map(|p| axis.rotate(p)).collect();
    let flat: Vec<P2> = corners.iter().map(|q| [q[0], q[1]]).collect();
    if flat.len() < MIN_CORNERS {
        return None;
    }
    let (centre, r, _) = crate::plate::ransac_circle(&flat, tol)?;
    let on_circle = |p: Vec3| {
        let q = axis.rotate(p);
        ((q[0] - centre[0]).hypot(q[1] - centre[1]) - r).abs() <= tol
    };
    let members: Vec<usize> = group.iter().copied().filter(|&i| facets[i].0.iter().all(|&p| on_circle(p))).collect();
    let mcorners: Vec<Vec3> = members.iter().flat_map(|&i| facets[i].0).map(|p| axis.rotate(p)).collect();
    if mcorners.len() < MIN_CORNERS {
        return None;
    }
    // Facing the centre: a hole, not a boss (as `bore`).
    for &i in &members {
        let (t, n) = facets[i];
        let m = axis.rotate(n);
        let q = t.map(|p| axis.rotate(p));
        let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
        if m[0] * (centre[0] - mid[0]) + m[1] * (centre[1] - mid[1]) <= 0.0 {
            return None;
        }
    }
    let lo = mcorners.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    let hi = mcorners.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
    // The ends are square to the axis and go right round: a crossed bore's mouths stay complete.
    let ends_round = |at: f64| {
        let cs: Vec<Vec3> = mcorners.iter().copied().filter(|q| (q[2] - at).abs() <= tol).collect();
        coverage_gaps(&cs, centre, MAX_GAP).is_empty()
    };
    if !ends_round(lo) || !ends_round(hi) {
        return None;
    }
    let mouth = mouth_ring(&mcorners, centre, hi, tol);
    // Every gap in the wall lies inside another bore's cylinder: the bores cross there.
    for (a0, a1) in coverage_gaps(&mcorners, centre, MAX_GAP) {
        if !gap_covered(axis, centre, r, lo, hi, a0, a1, others, tol) {
            return None;
        }
    }
    Some((Bore { axis, centre, r, lo, hi, mouth, slack: 0.0, polygon: Vec::new() }, members))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A faceted bore's wall holds a corner on one of its polygon's chords, but not one dented in
    /// from the chord by more than the tolerance, though that still lies within the slack.
    #[test]
    fn a_faceted_wall_holds_its_chords_only() {
        let (r, n, tol) = (3.0, 32_u32, 1e-3);
        let polygon: Vec<P2> = (0..n)
            .map(|i| f64::from(i) * std::f64::consts::TAU / f64::from(n) - std::f64::consts::PI + 0.01)
            .map(|a| [r * a.cos(), r * a.sin()])
            .collect();
        let half = std::f64::consts::PI / f64::from(n);
        let bore =
            Bore { axis: Axis::Z, centre: [0.0, 0.0], r, lo: 0.0, hi: 10.0, mouth: Vec::new(), slack: r * (1.0 - half.cos()), polygon };
        let mid = |rho: f64| {
            let a = -std::f64::consts::PI + 0.01 + half;
            [rho * a.cos(), rho * a.sin(), 5.0]
        };
        assert!(bore.holds(mid(r * half.cos()), tol), "on the chord");
        assert!(!bore.holds(mid(r * half.cos() - 2.0 * tol), tol), "dented in from the chord");
        assert!(bore.holds([r, 0.0, 5.0], tol), "on the circle");
    }

    /// A blind bore 32 facets round, its floor a fan of the rim's corners only: the floor lies on
    /// the bore's cylinder too, but across its axis, and is no part of its wall.
    #[test]
    fn a_floor_of_rim_corners_is_no_wall() {
        use std::f64::consts::TAU;
        let rim = |i: usize, z: f64| -> Vec3 {
            let t = i as f64 * TAU / 32.0;
            [10.0 + 3.0 * t.cos(), 10.0 + 3.0 * t.sin(), z]
        };
        let facet = |t: [Vec3; 3]| -> Facet {
            let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
            let len = crate::mesh::length(n);
            (t, n.map(|c| c / len))
        };
        let mut facets = Vec::new();
        for i in 0..32 {
            let j = (i + 1) % 32;
            // Facing the axis: wound so that the normal points inwards.
            facets.push(facet([rim(i, 2.0), rim(i, 10.0), rim(j, 2.0)]));
            facets.push(facet([rim(j, 2.0), rim(i, 10.0), rim(j, 10.0)]));
        }
        for i in 1..31 {
            facets.push(facet([rim(0, 2.0), rim(i, 2.0), rim(i + 1, 2.0)]));
        }
        let (bores, rest, walls) = find_bores(&facets, 1e-3);
        assert_eq!(walls.len(), 64);
        assert_eq!(bores.len(), 1, "{bores:?}");
        assert_eq!((bores[0].lo, bores[0].hi), (2.0, 10.0));
        assert_eq!(rest.len(), 30);
        assert!(rest.iter().all(|(_, n)| n[2].abs() > 0.99));
    }

    /// One facet with its corners and its unit normal.
    fn facet(t: [Vec3; 3]) -> Facet {
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        let len = crate::mesh::length(n);
        (t, n.map(|c| c / len))
    }

    /// A bore's wall strip: the ring of `n` angles about the axis, at the stations `xs`, wound so
    /// that the normals point inwards (toward the axis). `ring` gives the corner at angle `i` and
    /// station `x`; the corners at `patch` are replaced by exact literals, so two bores can share
    /// them bit for bit along their intersection curve.
    fn wall(ring: impl Fn(usize, f64) -> Vec3, n: usize, xs: &[f64], patch: &[(usize, f64, Vec3)]) -> Vec<Facet> {
        let at = |i: usize, x: f64| {
            patch.iter().find(|(k, sx, _)| *k == i && (*sx - x).abs() < 1e-12).map_or_else(|| ring(i, x), |(_, _, p)| *p)
        };
        let mut out = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            for w in xs.windows(2) {
                let (x0, x1) = (w[0], w[1]);
                out.push(facet([at(i, x0), at(i, x1), at(j, x0)]));
                out.push(facet([at(j, x0), at(i, x1), at(j, x1)]));
            }
        }
        out
    }

    /// Roadmap 3.12: two bores crossing inside the part — along X at (y, z) = (15, 10), r 3, and
    /// along Z at (x, y) = (20, 15), r 3. Their walls share the corners (20, 18, 10) and
    /// (20, 12, 10) along their intersection curve, so one group holds both; both are found.
    #[test]
    fn crossing_bores_are_found() {
        use std::f64::consts::TAU;
        let ring_x = |i: usize, x: f64| {
            let t = i as f64 * TAU / 16.0;
            [x, 15.0 + 3.0 * t.cos(), 10.0 + 3.0 * t.sin()]
        };
        let ring_z = |i: usize, z: f64| {
            let t = i as f64 * TAU / 16.0;
            [20.0 + 3.0 * t.cos(), 15.0 + 3.0 * t.sin(), z]
        };
        let mut facets = wall(ring_x, 16, &[0.0, 20.0, 40.0], &[(8, 20.0, [20.0, 12.0, 10.0])]);
        facets.extend(wall(ring_z, 16, &[0.0, 10.0, 20.0], &[(4, 10.0, [20.0, 18.0, 10.0]), (12, 10.0, [20.0, 12.0, 10.0])]));
        let (bores, _, _) = find_bores(&facets, 1e-3);
        let mut found: Vec<(Axis, [f64; 2], f64, f64, f64)> = bores.iter().map(|b| (b.axis, b.centre, b.r, b.lo, b.hi)).collect();
        found.sort_by_key(|(a, ..)| a.index());
        let want = [(Axis::X, [15.0, 10.0], 3.0, 0.0, 40.0), (Axis::Z, [20.0, 15.0], 3.0, 0.0, 20.0)];
        assert_eq!(found.len(), 2, "{bores:?}");
        for ((axis, centre, r, lo, hi), (wa, wc, wr, wlo, whi)) in found.iter().zip(want) {
            assert_eq!(axis, &wa);
            assert!((centre[0] - wc[0]).abs() < 1e-9 && (centre[1] - wc[1]).abs() < 1e-9 && (r - wr).abs() < 1e-9, "{bores:?}");
            assert_eq!((*lo, *hi), (wlo, whi));
        }
    }

    /// A wall that stops short of going round its axis (a bore breaking out of a face) is no bore,
    /// crossed or not: its mouth is no complete ring, so even the gap-tolerant pass refuses it.
    #[test]
    fn a_partial_wall_is_no_bore() {
        use std::f64::consts::TAU;
        let ring = |i: usize, z: f64| {
            let t = i as f64 * TAU / 8.0;
            [10.0 + 3.0 * t.cos(), 10.0 + 3.0 * t.sin(), z]
        };
        // Eight segments of 45 degrees, but only the first half of the ring is meshed: the
        // mouths leave a 180 degree gap, past MAX_GAP.
        let mut full = wall(ring, 16, &[0.0, 10.0], &[]);
        full.truncate(16); // the first 8 segments = half the ring
        let (bores, _, _) = find_bores(&full, 1e-3);
        assert!(bores.is_empty(), "{bores:?}");
    }

    /// A complete ring leaves no gap, not even across the angle wraparound; a missing corner
    /// leaves its real gap (review finding on the wraparound computation).
    #[test]
    fn coverage_gaps_reports_only_real_gaps() {
        use std::f64::consts::TAU;
        let centre = [0.0, 0.0];
        let ring: Vec<Vec3> = (0..16).map(|i| f64::from(i) * TAU / 16.0).map(|a| [3.0 * a.cos(), 3.0 * a.sin(), 0.0]).collect();
        assert!(coverage_gaps(&ring, centre, MAX_GAP).is_empty(), "a complete ring has no gap");
        let mut broken = ring;
        broken.remove(2); // the corner at 45 degrees
        broken.remove(1); // and at 22.5: a 67.5 degree gap from 0 to 67.5
        let gaps = coverage_gaps(&broken, centre, MAX_GAP);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!((gaps[0].1 - gaps[0].0 - 3.0 * std::f64::consts::FRAC_PI_8).abs() < 1e-9, "{gaps:?}");
    }
}
