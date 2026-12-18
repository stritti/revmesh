//! Roadmap 11.9 (RM-041), step 1 — measurement only: the removal pieces `cuts.inside` leaves
//! unexplained, each closed into a solid of its own so that every existing reader can be offered
//! it alone. Nothing here changes what the recognisers accept.
//!
//! A piece is the part of the mesh's surface that lies inside the outlines' intersection and no
//! cut reader explains: the wall of a removal volume, open where it meets the hull. Closing it
//! at its rim — each rim loop capped flat in its own plane — gives the removal volume as a mesh,
//! facing out of the removed material.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::geom2d::P2;
use crate::mesh::{Mesh, Vec3, cross, dot, length};
use crate::surface::{Facet, corner_key};

/// The unexplained pieces of one attempt.
type Pieces = Vec<Vec<Facet>>;

/// A plane: unit normal and offset along it.
type Plane = (Vec3, f64);

/// What [`unexplained_pieces`] has recorded so far.
enum Recording {
    /// No attempt has left unexplained pieces yet.
    Nothing,
    /// The pieces of the attempt that left the fewest.
    Fewest(Pieces),
}

std::thread_local! {
    /// While [`unexplained_pieces`] runs, what it has recorded (`None` outside a measurement).
    static PIECES: RefCell<Option<Recording>> = const { RefCell::new(None) };
}

/// Whether a measurement is recording (the cut reader then gathers every unexplained piece
/// instead of refusing at the first).
pub(crate) fn recording() -> bool {
    PIECES.with(|p| p.borrow().is_some())
}

/// Records one attempt's unexplained pieces, keeping the attempt with the fewest pieces (then the
/// fewest facets).
pub(crate) fn record(pieces: Pieces) {
    PIECES.with(|p| {
        let mut p = p.borrow_mut();
        let Some(best) = p.as_mut() else { return };
        let size = |x: &Pieces| (x.len(), x.iter().map(Vec::len).sum::<usize>());
        if !matches!(best, Recording::Fewest(b) if size(b) <= size(&pieces)) {
            *best = Recording::Fewest(pieces);
        }
    });
}

/// The removal pieces the combined recogniser's cut reader leaves unexplained on `mesh`, in the
/// mesh's coordinates, from the attempt that left the fewest; empty when no attempt reached the
/// cuts stage with such pieces. A measurement aid (roadmap 11.9), not a recogniser.
pub(crate) fn unexplained_pieces(mesh: &Mesh) -> Vec<Vec<Facet>> {
    PIECES.with(|p| *p.borrow_mut() = Some(Recording::Nothing));
    let _ = super::recognize_combined_graded(mesh);
    match PIECES.with(|p| p.borrow_mut().take()) {
        Some(Recording::Fewest(pieces)) => pieces,
        _ => Vec::new(),
    }
}

/// At most this many T-junction splits of one piece's rim.
const MAX_SPLITS: usize = 4096;

/// Why a piece could not be closed into a solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseError {
    /// Its rim does not run in loops (a corner joins more or fewer than two rim edges, as where
    /// an exporter splits a wall at another facet's corner).
    RimOpen,
    /// A rim loop does not lie in one plane, and the part's faces beside it are no set of planes
    /// that meet in corners (the removal volume meets the hull on curved or faceted faces): flat
    /// caps would not be its boundary, only the hull minus the part — a 3D boolean — would.
    RimNotPlanar,
    /// A cap could not be triangulated (its loop crosses itself in its plane).
    CapFailed,
}

impl CloseError {
    /// A short name for the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            CloseError::RimOpen => "rim_open",
            CloseError::RimNotPlanar => "rim_not_planar",
            CloseError::CapFailed => "cap_failed",
        }
    }
}

/// The piece closed into the removal volume it bounds: its facets turned to face out of the
/// removed material, each rim loop capped flat in its plane (loops in one plane capped together,
/// an inner loop as a hole of the one round it). A loop that meets the hull on several faces is
/// capped on each: every rim edge takes the plane of the facet of `mesh` (the whole part) beside
/// it outside the piece, the loop is split into runs on one plane each, and each plane's cap is
/// its runs in loop order, joined along the hull's edges — through the corner where three planes
/// meet when the loop passes two other faces in between. `tol` is how far a rim corner may lie
/// off its plane.
///
/// # Errors
/// Why the piece cannot be closed (see [`CloseError`]).
pub fn close_piece(piece: &[Facet], mesh: &Mesh, tol: f64) -> Result<Mesh, CloseError> {
    // The piece's own facets face out of the part, into the removed material: turned round, they
    // face out of the removal volume.
    let mut tris: Vec<[Vec3; 3]> = piece.iter().map(|(t, _)| [t[0], t[2], t[1]]).collect();
    let loops = rim_loops(&tris, tol)?;
    let mut polygons: Vec<Vec<Vec3>> = Vec::new();
    let mut around: Option<Around> = None;
    for ring in loops {
        if ring_plane(&ring).is_some_and(|(n, d)| ring.iter().all(|p| (dot(n, *p) - d).abs() <= tol)) {
            polygons.push(ring);
            continue;
        }
        let around = around.get_or_insert_with(|| Around::new(mesh, piece));
        polygons.extend(split_on_planes(&ring, around, tol)?);
    }
    cap(&mut tris, polygons, tol)?;
    let mesh = Mesh::new(tris);
    // Whatever the walk, the removal volume faces out: a negative volume means it was built
    // inside out.
    if mesh.volume() < 0.0 {
        return Ok(Mesh::new(mesh.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect()));
    }
    Ok(mesh)
}

/// A ring's plane: its Newell normal through its centroid; `None` for a ring of no area.
fn ring_plane(ring: &[Vec3]) -> Option<Plane> {
    let mut n = [0.0; 3];
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let len = length(n);
    (len > 0.0).then(|| {
        let n = n.map(|c| c / len);
        let c = ring.iter().fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]).map(|v| v / ring.len() as f64);
        (n, dot(n, c))
    })
}

/// The piece's rim loops, as a cap walks them (each rim edge the other way round from the piece's
/// turned facets); empty for a piece without a rim.
fn rim_loops(tris: &[[Vec3; 3]], tol: f64) -> Result<Vec<Vec<Vec3>>, CloseError> {
    // Rim edges: directed edges of the turned facets whose reverse is absent.
    let mut count: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    let mut at: HashMap<[i64; 3], Vec3> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (corner_key(t[k]), corner_key(t[(k + 1) % 3]));
            if a == b {
                continue;
            }
            at.insert(a, t[k]);
            *count.entry((a, b)).or_default() += 1;
            *count.entry((b, a)).or_default() -= 1;
        }
    }
    // A cap runs each rim edge the other way round: a→b in the facets, b→a in the cap. Where an
    // exporter split a wall at another facet's corner (a T-junction), a rim edge is split at the
    // rim corners lying on it, so the two sides cancel.
    let mut rim: HashMap<([i64; 3], [i64; 3]), i32> = count.into_iter().filter(|(_, n)| *n > 0).map(|((a, b), n)| ((b, a), n)).collect();
    let on_segment = |c: Vec3, a: Vec3, b: Vec3| {
        let d = crate::mesh::sub(b, a);
        let len2 = dot(d, d);
        if len2 <= 0.0 {
            return false;
        }
        let t = dot(crate::mesh::sub(c, a), d) / len2;
        let foot = [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]];
        t > 1e-9 && t < 1.0 - 1e-9 && length(crate::mesh::sub(c, foot)) <= tol
    };
    for _ in 0..MAX_SPLITS {
        let corners: Vec<[i64; 3]> = {
            let mut v: Vec<[i64; 3]> = rim.keys().flat_map(|(a, b)| [*a, *b]).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut edges: Vec<([i64; 3], [i64; 3])> = rim.keys().copied().collect();
        edges.sort_unstable();
        let split = edges
            .iter()
            .find_map(|&(a, b)| corners.iter().find(|&&c| c != a && c != b && on_segment(at[&c], at[&a], at[&b])).map(|&c| (a, b, c)));
        let Some((a, b, c)) = split else { break };
        let n = rim.remove(&(a, b)).unwrap_or(0);
        for e in [(a, c), (c, b)] {
            // An edge that meets its reverse cancels.
            let back = (e.1, e.0);
            match rim.get_mut(&back) {
                Some(m) if *m > n => *m -= n,
                Some(m) if *m == n => {
                    rim.remove(&back);
                }
                Some(m) => {
                    let left = n - *m;
                    rim.remove(&back);
                    *rim.entry(e).or_default() += left;
                }
                None => *rim.entry(e).or_default() += n,
            }
        }
    }
    let mut next: HashMap<[i64; 3], Vec<[i64; 3]>> = HashMap::new();
    let mut ins: HashMap<[i64; 3], i32> = HashMap::new();
    for (&(a, b), &n) in &rim {
        for _ in 0..n {
            next.entry(a).or_default().push(b);
        }
        *ins.entry(b).or_default() += n;
    }
    if next.is_empty() {
        return Ok(Vec::new());
    }
    // Every corner must be left as often as it is reached; a corner the rim passes twice (two
    // loops pinched at a point) is fine.
    if next.iter().any(|(k, v)| ins.get(k).copied().unwrap_or(0) != i32::try_from(v.len()).unwrap_or(-1))
        || ins.keys().any(|k| !next.contains_key(k))
    {
        return Err(CloseError::RimOpen);
    }
    for v in next.values_mut() {
        v.sort_unstable();
    }
    let mut loops: Vec<Vec<Vec3>> = Vec::new();
    while let Some(start) = next.iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| *k).min() {
        let mut ring = Vec::new();
        let mut k = start;
        loop {
            ring.push(at[&k]);
            k = next.get_mut(&k).and_then(Vec::pop).ok_or(CloseError::RimOpen)?;
            if k == start {
                break;
            }
            if ring.len() > rim.len() + 1 {
                return Err(CloseError::RimOpen);
            }
        }
        loops.push(ring);
    }
    Ok(loops)
}

/// Caps the flat `polygons` (loops in one plane together, an inner loop as a hole of the one round
/// it), adding the cap facets to `tris`.
fn cap(tris: &mut Vec<[Vec3; 3]>, polygons: Vec<Vec<Vec3>>, tol: f64) -> Result<(), CloseError> {
    let mut groups: Vec<(Plane, Vec<Vec<Vec3>>)> = Vec::new();
    for ring in polygons {
        let (n, d) = ring_plane(&ring).ok_or(CloseError::RimNotPlanar)?;
        if ring.iter().any(|p| (dot(n, *p) - d).abs() > tol) {
            return Err(CloseError::RimNotPlanar);
        }
        // Same plane, either orientation of the loop (a hole runs the other way round).
        match groups.iter_mut().find(|((m, e), _)| (dot(*m, n).abs() > 1.0 - 1e-6) && (dot(*m, ring[0]) - e).abs() <= tol) {
            Some((_, rings)) => rings.push(ring),
            None => groups.push(((n, d), vec![ring])),
        }
    }
    for ((n, _), rings) in groups {
        let helper = if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = cross(helper, n);
        let u = u.map(|c| c / length(u));
        let v = cross(n, u);
        let flat: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| [dot(*p, u), dot(*p, v)]).collect()).collect();
        let area = |r: &[P2]| crate::geom2d::signed_area(r);
        // Outlines first (largest first), each inner ring a hole of the outline round it.
        let mut order: Vec<usize> = (0..flat.len()).collect();
        order.sort_by(|&a, &b| area(&flat[b]).abs().total_cmp(&area(&flat[a]).abs()));
        let mut outers: Vec<(usize, Vec<usize>)> = Vec::new();
        for i in order {
            let inside = outers.iter_mut().find(|(o, _)| point_in(&flat[*o], flat[i][0]));
            match inside {
                Some((_, holes)) => holes.push(i),
                None => outers.push((i, Vec::new())),
            }
        }
        let lookup: HashMap<(u64, u64), Vec3> =
            rings.iter().zip(&flat).flat_map(|(r, f)| r.iter().zip(f).map(|(p, q)| ((q[0].to_bits(), q[1].to_bits()), *p))).collect();
        for (o, holes) in outers {
            // Counter-clockwise outline, counter-clockwise holes (`try_triangulate` reverses them).
            let ccw = |r: &[P2]| if area(r) < 0.0 { r.iter().rev().copied().collect() } else { r.to_vec() };
            let outline = ccw(&flat[o]);
            let hole_rings: Vec<Vec<P2>> = holes.iter().map(|&h| ccw(&flat[h])).collect();
            let cap = crate::synth::try_triangulate(&outline, &hole_rings).ok_or(CloseError::CapFailed)?;
            // The cap's facets run the rim edges the other way round from the piece: the outline
            // as walked (`next`) gives the orientation to keep.
            let walked_ccw = area(&flat[o]) > 0.0;
            for [a, b, c] in cap {
                let p = |q: P2| lookup.get(&(q[0].to_bits(), q[1].to_bits())).copied().ok_or(CloseError::CapFailed);
                let t = [p(a)?, p(b)?, p(c)?];
                tris.push(if walked_ccw { t } else { [t[0], t[2], t[1]] });
            }
        }
    }
    Ok(())
}

/// The facets of the part outside the piece, by corner, for the planes beside its rim.
struct Around {
    /// Each facet outside the piece: its plane (unit normal, offset).
    planes: Vec<(Vec3, f64)>,
    /// The facets at each corner.
    at: HashMap<[i64; 3], Vec<usize>>,
}

impl Around {
    fn new(mesh: &Mesh, piece: &[Facet]) -> Self {
        let key = |t: &[Vec3; 3]| {
            let mut k = t.map(corner_key);
            k.sort_unstable();
            k
        };
        let inside: std::collections::HashSet<[[i64; 3]; 3]> = piece.iter().map(|(t, _)| key(t)).collect();
        let mut planes = Vec::new();
        let mut at: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for t in &mesh.triangles {
            if inside.contains(&key(t)) {
                continue;
            }
            let n = cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
            let len = length(n);
            if len <= 0.0 {
                continue;
            }
            let n = n.map(|c| c / len);
            for p in t {
                at.entry(corner_key(*p)).or_default().push(planes.len());
            }
            planes.push((n, dot(n, t[0])));
        }
        Self { planes, at }
    }

    /// The plane of the part's surface beside the rim edge `a`→`b`: the one plane, among the
    /// facets outside the piece at either corner, holding both; `None` where none or several do
    /// (an edge along the hull's own edge lies on two).
    fn beside(&self, a: Vec3, b: Vec3, tol: f64) -> Option<(Vec3, f64)> {
        let mut found: Option<(Vec3, f64)> = None;
        for &i in [corner_key(a), corner_key(b)].iter().filter_map(|k| self.at.get(k)).flatten() {
            let (n, d) = self.planes[i];
            if (dot(n, a) - d).abs() > tol || (dot(n, b) - d).abs() > tol {
                continue;
            }
            match found {
                Some(f) if same_plane(f, (n, d), tol) => {}
                Some(_) => return None,
                None => found = Some((n, d)),
            }
        }
        found
    }
}

/// Whether two planes (unit normal, offset) are one, facing either way.
fn same_plane(a: (Vec3, f64), b: (Vec3, f64), tol: f64) -> bool {
    let c = dot(a.0, b.0);
    c.abs() > 1.0 - 1e-6 && (a.1 - c.signum() * b.1).abs() <= tol
}

/// The point the three planes meet in; `None` where they do not meet in one.
fn meet(p: (Vec3, f64), q: (Vec3, f64), r: (Vec3, f64)) -> Option<Vec3> {
    let det = dot(p.0, cross(q.0, r.0));
    if det.abs() < 1e-9 {
        return None;
    }
    let s = [cross(q.0, r.0), cross(r.0, p.0), cross(p.0, q.0)];
    Some([0, 1, 2].map(|k| (p.1 * s[0][k] + q.1 * s[1][k] + r.1 * s[2][k]) / det))
}

/// A rim loop that meets the hull on several planes, split into one flat polygon per plane
/// (see [`close_piece`]).
fn split_on_planes(ring: &[Vec3], around: &Around, tol: f64) -> Result<Vec<Vec<Vec3>>, CloseError> {
    let n = ring.len();
    // The plane beside each rim edge k (ring[k] → ring[k + 1]); an ambiguous one takes its
    // neighbour's.
    let mut planes: Vec<Option<(Vec3, f64)>> = (0..n).map(|k| around.beside(ring[k], ring[(k + 1) % n], tol)).collect();
    if planes.iter().all(Option::is_none) {
        return Err(CloseError::RimNotPlanar);
    }
    for _ in 0..n {
        let before = planes.clone();
        for k in 0..n {
            if planes[k].is_none() {
                planes[k] = before[(k + n - 1) % n].or(before[(k + 1) % n]);
            }
        }
        if planes.iter().all(Option::is_some) {
            break;
        }
    }
    let mut ids: Vec<(Vec3, f64)> = Vec::new();
    let id: Vec<usize> = planes
        .iter()
        .map(|p| {
            let p = p.expect("filled from its neighbours");
            ids.iter().position(|q| same_plane(*q, p, tol)).unwrap_or_else(|| {
                ids.push(p);
                ids.len() - 1
            })
        })
        .collect();
    // Runs of edges on one plane, starting where the plane changes.
    let Some(first) = (0..n).find(|&k| id[k] != id[(k + n - 1) % n]) else {
        return Err(CloseError::RimNotPlanar);
    };
    let mut runs: Vec<(usize, Vec<Vec3>)> = Vec::new();
    for step in 0..n {
        let k = (first + step) % n;
        match runs.last_mut() {
            Some((p, pts)) if *p == id[k] => pts.push(ring[(k + 1) % n]),
            _ => runs.push((id[k], vec![ring[k], ring[(k + 1) % n]])),
        }
    }
    // Each plane's polygon: its runs in loop order; between two of them, through the corners
    // the loop's planes in between make with it.
    let mut out = Vec::new();
    for (plane, _) in ids.iter().enumerate() {
        let mine: Vec<usize> = (0..runs.len()).filter(|&r| runs[r].0 == plane).collect();
        let mut poly: Vec<Vec3> = Vec::new();
        for (j, &r) in mine.iter().enumerate() {
            poly.extend(runs[r].1.iter().copied());
            let next = mine[(j + 1) % mine.len()];
            let mut between: Vec<usize> = Vec::new();
            let mut q = (r + 1) % runs.len();
            while q != next {
                between.push(runs[q].0);
                q = (q + 1) % runs.len();
            }
            for w in between.windows(2) {
                poly.push(meet(ids[plane], ids[w[0]], ids[w[1]]).ok_or(CloseError::RimNotPlanar)?);
            }
        }
        // Consecutive duplicates (a run ends where the next starts) dropped.
        poly.dedup_by(|a, b| length(crate::mesh::sub(*a, *b)) <= 1e-9);
        while poly.len() > 1 && length(crate::mesh::sub(poly[0], *poly.last().expect("non-empty"))) <= 1e-9 {
            poly.pop();
        }
        if poly.len() >= 3 {
            out.push(poly);
        }
    }
    Ok(out)
}

/// Whether `p` lies inside the ring (even–odd rule).
fn point_in(ring: &[P2], p: P2) -> bool {
    let mut inside = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::sub;

    /// The 12 outward-facing facets of the box `lo`..`hi`.
    fn cuboid(lo: Vec3, hi: Vec3) -> Vec<[Vec3; 3]> {
        let c = |i: usize| {
            [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]
        };
        // Each face as four corners, counter-clockwise seen from outside.
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        faces.iter().flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]]).collect()
    }

    /// The four walls and the floor of a 4 x 3 x 2 pocket from the top of a block at z = 10, as
    /// the part's facets (facing out of the part, into the pocket).
    fn pocket() -> Vec<Facet> {
        cuboid([1.0, 1.0, 8.0], [5.0, 4.0, 10.0])
            .into_iter()
            .filter(|t| t.iter().any(|p| p[2] < 10.0 - 1e-9))
            .map(|t| {
                let m = [t[0], t[2], t[1]];
                let n = cross(sub(m[1], m[0]), sub(m[2], m[0]));
                let l = length(n);
                (m, n.map(|c| c / l))
            })
            .collect()
    }

    #[test]
    fn a_pocket_closes_into_its_removal_volume() {
        let closed = close_piece(&pocket(), &Mesh::default(), 1e-3).expect("the pocket's rim is one flat loop");
        assert!((closed.volume() - 24.0).abs() < 1e-9, "{}", closed.volume());
        assert!(crate::recognize::topology_ok(&closed), "a closed solid");
        assert!(matches!(crate::recognize::classify(&closed).0, "plate" | "profile" | "combined"));
    }

    /// A notch at a block's top front edge: its rim runs on the top face and on the front face,
    /// so it is capped on both, the two caps meeting along the block's edge.
    #[test]
    fn a_notch_on_an_edge_is_capped_on_both_faces() {
        let piece: Vec<Facet> = cuboid([3.0, 0.0, 8.0], [6.0, 2.0, 10.0])
            .into_iter()
            .filter(|t| !t.iter().all(|p| (p[2] - 10.0).abs() < 1e-9) && !t.iter().all(|p| p[1].abs() < 1e-9))
            .map(|t| {
                let m = [t[0], t[2], t[1]];
                let n = cross(sub(m[1], m[0]), sub(m[2], m[0]));
                let l = length(n);
                (m, n.map(|c| c / l))
            })
            .collect();
        // The block's top and front faces round the notch (only the facets at its rim matter).
        let around = Mesh::new(vec![
            [[3.0, 2.0, 10.0], [6.0, 2.0, 10.0], [6.0, 5.0, 10.0]],
            [[3.0, 0.0, 10.0], [3.0, 2.0, 10.0], [0.0, 1.0, 10.0]],
            [[6.0, 0.0, 10.0], [9.0, 1.0, 10.0], [6.0, 2.0, 10.0]],
            [[3.0, 0.0, 8.0], [6.0, 0.0, 8.0], [5.0, 0.0, 5.0]],
            [[3.0, 0.0, 10.0], [3.0, 0.0, 8.0], [1.0, 0.0, 9.0]],
            [[6.0, 0.0, 8.0], [6.0, 0.0, 10.0], [8.0, 0.0, 9.0]],
        ]);
        assert_eq!(close_piece(&piece, &Mesh::default(), 1e-3).err(), Some(CloseError::RimNotPlanar), "no faces to cap on");
        let closed = close_piece(&piece, &around, 1e-3).expect("capped on the top and the front face");
        assert!((closed.volume() - 12.0).abs() < 1e-9, "{}", closed.volume());
        assert!(crate::recognize::topology_ok(&closed));
        // Three faces meeting in a corner: a notch at the block's top front left corner.
        let corner: Vec<Facet> = cuboid([0.0, 0.0, 8.0], [3.0, 2.0, 10.0])
            .into_iter()
            .filter(|t| {
                !t.iter().all(|p| (p[2] - 10.0).abs() < 1e-9)
                    && !t.iter().all(|p| p[1].abs() < 1e-9)
                    && !t.iter().all(|p| p[0].abs() < 1e-9)
            })
            .map(|t| {
                let m = [t[0], t[2], t[1]];
                let n = cross(sub(m[1], m[0]), sub(m[2], m[0]));
                let l = length(n);
                (m, n.map(|c| c / l))
            })
            .collect();
        let around = Mesh::new(vec![
            [[0.0, 2.0, 10.0], [3.0, 2.0, 10.0], [1.0, 5.0, 10.0]],
            [[3.0, 0.0, 10.0], [5.0, 1.0, 10.0], [3.0, 2.0, 10.0]],
            [[0.0, 0.0, 8.0], [3.0, 0.0, 8.0], [1.0, 0.0, 5.0]],
            [[3.0, 0.0, 8.0], [3.0, 0.0, 10.0], [5.0, 0.0, 9.0]],
            [[0.0, 2.0, 8.0], [0.0, 0.0, 8.0], [0.0, 1.0, 5.0]],
            [[0.0, 2.0, 10.0], [0.0, 2.0, 8.0], [0.0, 5.0, 9.0]],
        ]);
        let closed = close_piece(&corner, &around, 1e-3).expect("capped on three faces through their corner");
        assert!((closed.volume() - 12.0).abs() < 1e-9, "{}", closed.volume());
        assert!(crate::recognize::topology_ok(&closed));
    }

    #[test]
    fn an_open_or_bent_rim_is_reported() {
        let mut piece = pocket();
        // Without one wall the rim passes the floor's corners twice: still loops, but bent.
        piece.retain(|(t, _)| !t.iter().all(|p| (p[0] - 1.0).abs() < 1e-9));
        assert_eq!(close_piece(&piece, &Mesh::default(), 1e-3).err(), Some(CloseError::RimNotPlanar));
        assert_eq!(CloseError::RimOpen.name(), "rim_open");
        assert_eq!(CloseError::CapFailed.name(), "cap_failed");
    }
}
