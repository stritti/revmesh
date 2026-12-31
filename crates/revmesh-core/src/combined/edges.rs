//! A round or 45° chamfer on some of a combined part's top edges (the Z outline's sides at
//! `z = size[2]`, roadmap 8.4) or its bottom edges (`z = 0`): the band of facets between the face
//! and a crease at constant `z` away from it, hanging off some of those sides. The band's facets
//! face out of the part but are not flat, so they are set aside before the silhouettes are built
//! (like the bores' walls); the sharp core is recognised as usual — with the walls' border loop
//! fed into every silhouette, so each outline is the full one — and the band is then verified
//! against the recognised part's edges there: every band facet must lie on the quarter cylinder
//! (a round) or the 45° plane (a chamfer) of one carried edge, or on the sphere octant where two
//! carried edges meet at a vertical corner rounded with the same radius.

use crate::geom2d::{P2, distance, dot, sub};
use crate::mesh::Vec3;
use crate::reason::Reason;
use crate::recognize::{ArcSide, Axis, CombinedSpec, Extrusion, TopEdge};

use super::BAND;

/// A detected band at the top (`z = size[2]`) or bottom (`z = 0`): the set-aside facets.
pub(crate) struct Band {
    /// The band's facets with their normals.
    pub facets: Vec<([Vec3; 3], Vec3)>,
    /// The band facets' indices in the facet list they were found in.
    pub indices: Vec<usize>,
}

/// The band of the candidate facets `indices` in `facets`: the set-aside facets at one level (the
/// caller clusters and classifies them — at the top or bottom face for `edges`, at a mid-height
/// step for `steps`).
pub(crate) fn band_from(facets: &[([Vec3; 3], Vec3)], indices: Vec<usize>) -> Band {
    Band { facets: indices.iter().map(|&i| facets[i]).collect(), indices }
}

/// What a band facet hangs off: side `i` of the Z outline, or a corner (a blend).
enum Off {
    Side,
    Corner,
}

/// The side frame of the Z outline: start corner, length, outward unit normal (the outline runs
/// counter-clockwise, so the interior lies to the left), and the arc when the side is one.
fn side_frame(e: &Extrusion, i: usize) -> (P2, f64, P2, Option<ArcSide>) {
    let n = e.outline.len();
    let (a, b) = (e.outline[i], e.outline[(i + 1) % n]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    let outward = if len > 0.0 { [d[1] / len, -d[0] / len] } else { [0.0, 0.0] };
    (a, len, outward, e.arcs.get(i).copied().flatten())
}

/// The distance from `q` to the side from `a` to `b` (an arc side's circle within its sweep, else
/// its endpoints).
fn side_distance(q: P2, a: P2, b: P2, arc: Option<ArcSide>) -> f64 {
    if let Some(arc) = arc {
        let dc = distance(q, arc.centre);
        let ang_q = (q[1] - arc.centre[1]).atan2(q[0] - arc.centre[0]);
        let ang_a = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
        let sweep = arc.sweep(a, b);
        let mut t = ang_q - ang_a;
        while sweep >= 0.0 && t < -1e-9 {
            t += std::f64::consts::TAU;
        }
        while sweep < 0.0 && t > 1e-9 {
            t -= std::f64::consts::TAU;
        }
        // Within the sweep: from 0 up to it counter-clockwise, down to it (negative) clockwise.
        let within = if sweep >= 0.0 { t >= -1e-9 && t <= sweep + 1e-9 } else { t <= 1e-9 && t >= sweep - 1e-9 };
        if within { (dc - arc.r).abs() } else { distance(q, a).min(distance(q, b)) }
    } else {
        let ab = [b[0] - a[0], b[1] - a[1]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if len2 > 0.0 { dot(sub(q, a), ab) / len2 } else { 0.0 };
        distance(q, [a[0] + ab[0] * t.clamp(0.0, 1.0), a[1] + ab[1] * t.clamp(0.0, 1.0)])
    }
}

/// Whether `q` lies within the sweep of the arc side from `a` to `b` (seen from its centre).
fn within_sweep(q: P2, a: P2, b: P2, arc: ArcSide, tol: f64) -> bool {
    let ang = |p: P2| (p[1] - arc.centre[1]).atan2(p[0] - arc.centre[0]);
    let sweep = arc.sweep(a, b);
    let t = (ang(q) - ang(a)).rem_euclid(std::f64::consts::TAU);
    // The tolerance as an angle at the point's own distance from the axis.
    let slack = 2.0 * tol / distance(q, arc.centre).max(tol);
    if sweep >= 0.0 {
        t <= sweep + slack || t >= std::f64::consts::TAU - slack
    } else {
        // Clockwise: from 0 down to the (negative) sweep, a hair before the start included.
        t <= slack || t - std::f64::consts::TAU >= sweep - slack
    }
}

/// What the plan point `q` hangs off: the nearest side, or the nearer corner when that is closer.
fn off_of(e: &Extrusion, q: P2) -> Off {
    let n = e.outline.len();
    let mut best_side: Option<(usize, f64)> = None;
    for i in 0..n {
        let (a, _, _, arc) = side_frame(e, i);
        let b = e.outline[(i + 1) % n];
        let d = side_distance(q, a, b, arc);
        if best_side.is_none_or(|(_, bd)| d < bd) {
            best_side = Some((i, d));
        }
    }
    let mut best_corner: Option<(usize, f64)> = None;
    for (c, &corner) in e.outline.iter().enumerate() {
        let d = distance(q, corner);
        if best_corner.is_none_or(|(_, bd)| d < bd) {
            best_corner = Some((c, d));
        }
    }
    match (best_side, best_corner) {
        (Some((_, sd)), Some((_, cd))) if cd < sd => Off::Corner,
        (Some(_), _) => Off::Side,
        (None, _) => Off::Corner,
    }
}

/// How deep the band `band` at the top face (`at_top`) or the bottom face of a part `size`
/// reaches from it: the deepest of its facets' corners nearest the face (the crease is that far
/// from the face along every carried edge).
fn band_depth(band: &Band, size: Vec3, at_top: bool) -> f64 {
    let extremum = |t: &[Vec3; 3]| {
        t.iter().map(|p| p[2]).fold(if at_top { f64::INFINITY } else { f64::NEG_INFINITY }, if at_top { f64::min } else { f64::max })
    };
    if at_top {
        size[2] - band.facets.iter().map(|(t, _)| extremum(t)).fold(f64::INFINITY, f64::min)
    } else {
        band.facets.iter().map(|(t, _)| extremum(t)).fold(f64::NEG_INFINITY, f64::max)
    }
}

/// The cut `cut` read off the sharp core below a band at the top face (`at_top`) or the bottom
/// face, opened on to that face: with the band set aside, a pocket's walls stop at the band's
/// crease, so its cut does too, though the pocket opens on the face (its rim carries the band).
/// A cut ending at the crease within `tol`, with band facets over its rim, runs on to the face:
/// a Z cut is lengthened, a box-shaped cut along X or Y becomes the same box along Z. Whether it
/// did.
pub(crate) fn open_pocket(cut: &mut crate::recognize::Cut, band: &Band, size: Vec3, tol: f64, at_top: bool) -> bool {
    let r = band_depth(band, size, at_top);
    if r <= tol {
        return false;
    }
    let (face, crease) = if at_top { (size[2], size[2] - r) } else { (0.0, r) };
    // The cut's box in the part's frame.
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &cut.outline {
        for s in [cut.from, cut.to] {
            let w = cut.axis.unrotate([p[0], p[1], s]);
            for k in 0..3 {
                lo[k] = lo[k].min(w[k]);
                hi[k] = hi[k].max(w[k]);
            }
        }
    }
    let end = if at_top { hi[2] } else { lo[2] };
    // Band facets over the rim: within twice the band's depth of the cut's plan box.
    let reach = 2.0 * r + tol;
    let over = band.facets.iter().any(|(t, _)| {
        let q = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        (0..2).all(|k| q[k] >= lo[k] - reach && q[k] <= hi[k] + reach)
    });
    if (end - crease).abs() > tol || !over {
        return false;
    }
    if cut.axis == Axis::Z {
        if at_top {
            cut.to = face;
        } else {
            cut.from = face;
        }
        return true;
    }
    // A box along X or Y: its outline a rectangle with sides along the profile's axes.
    let n = cut.outline.len();
    let boxed = n == 4
        && cut.islands.is_empty()
        && (0..n).all(|i| {
            let (a, b) = (cut.outline[i], cut.outline[(i + 1) % n]);
            (a[0] - b[0]).abs() <= tol || (a[1] - b[1]).abs() <= tol
        });
    if !boxed {
        return false;
    }
    let (from, to) = if at_top { (lo[2], face) } else { (face, hi[2]) };
    *cut = crate::recognize::Cut {
        axis: Axis::Z,
        outline: vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]],
        from,
        to,
        islands: Vec::new(),
    };
    true
}

/// The cut `cut` along X or Y with the corner filled in that a chamfer band at the top face (`at_top`) or
/// the bottom face takes off its outline: a recess that opens on the chamfered edge was read against the
/// chamfer beside it. Left out, the corner would be cut off once more by the chamfer and the two faces meet
/// with nothing between them. Whether there was one.
pub(crate) fn fill_corner(cut: &mut crate::recognize::Cut, band: &Band, size: Vec3, tol: f64, at_top: bool) -> bool {
    let r = band_depth(band, size, at_top);
    if r <= tol || cut.axis == Axis::Z {
        return false;
    }
    let (axis, face) = (cut.axis, if at_top { size[2] } else { 0.0 });
    let across = usize::from(axis == Axis::X);
    let own = |p: P2| axis.unrotate([p[0], p[1], 0.0]);
    let n = cut.outline.len();
    let corner = (0..n).find_map(|i| {
        let (a, b) = (own(cut.outline[i]), own(cut.outline[(i + 1) % n]));
        let (on_face, on_wall) = if (a[2] - face).abs() <= tol { (a, b) } else { (b, a) };
        let wall = [0.0, size[across]].into_iter().find(|w| (on_wall[across] - w).abs() <= tol)?;
        let chamfered = (on_face[2] - face).abs() <= tol && ((on_wall[2] - face).abs() - r).abs() <= tol;
        let leg = (on_face[across] - wall).abs();
        (n > 4 && chamfered && leg > tol && leg <= r / 5f64.to_radians().tan()).then(|| {
            let mut c = [0.0; 3];
            (c[across], c[2]) = (wall, face);
            let c = axis.rotate(c);
            (i, [c[0], c[1]])
        })
    });
    let Some((i, corner)) = corner else { return false };
    cut.outline[i] = corner;
    cut.outline.remove((i + 1) % n);
    true
}

/// The band `band` at the top face (`at_top`) or the bottom face verified against the recognised
/// sharp `spec` (its Z outline with arc sides), the part's bounding box's corner at the origin:
/// the treatment it carries, or `Err` when the band is no round or 45° chamfer on some of those
/// edges (the part is refused as before).
pub(crate) fn verify_band(spec: &CombinedSpec, band: &Band, tol: f64, at_top: bool) -> Result<Option<TopEdge>, Reason> {
    let z_ext = spec.extrusions.iter().find(|e| e.axis == Axis::Z).ok_or(BAND)?;
    // The face the band hangs off.
    let edge_z = if at_top { spec.size[2] } else { 0.0 };
    // One value for every carried edge: the band's crease is `r` away from the face.
    let r = band_depth(band, spec.size, at_top);
    if r <= tol {
        return Err(BAND);
    }
    // The Z cuts opening on the face (a pocket, a slot from the top): their rims carry the band
    // as an opening's does.
    let pockets: Vec<usize> = (0..spec.cuts.len())
        .filter(|&k| {
            let c = &spec.cuts[k];
            c.axis == Axis::Z && (if at_top { (c.to - edge_z).abs() } else { (c.from - edge_z).abs() }) <= tol
        })
        .collect();
    if z_ext.cutouts.is_empty() && pockets.is_empty() {
        return verify_ring(spec, z_ext, &band.facets, r, Treatment::Unset, tol, at_top);
    }
    // With openings in the Z outline (a window), each band facet hangs off the ring it lies
    // nearest — the outline or an opening's rim, seen with the material on its left — and each
    // ring's facets are verified against that ring's edges, at the band's one depth and (for a
    // chamfer) one angle.
    // Each pocket's rim and the islands standing in it (rising to the face, as they run right
    // across the cut's span): the cut's index and the loop's (0 the rim, then its islands).
    let loops: Vec<(usize, usize)> = pockets.iter().flat_map(|&k| (0..=spec.cuts[k].islands.len()).map(move |l| (k, l))).collect();
    let rings: Vec<Extrusion> = std::iter::once(z_ext.clone())
        .chain((0..z_ext.cutouts.len()).map(|k| material_ring(z_ext, k)))
        .chain(loops.iter().map(|&(k, l)| cut_ring(&spec.cuts[k], l)))
        .collect();
    let windows = 1 + z_ext.cutouts.len();
    let mut parts: Vec<Vec<([Vec3; 3], Vec3)>> = vec![Vec::new(); rings.len()];
    let s = if at_top { 1.0 } else { -1.0 };
    for f in &band.facets {
        // The facet's deepest corner lies nearest the crease, so on (or nearest) the ring whose
        // edge the strip treats; its centroid can lie nearer another ring across a thin wall.
        let deep = f.0.iter().copied().fold(f.0[0], |d, p| if s * (p[2] - d[2]) < 0.0 { p } else { d });
        let q = [(f.0[0][0] + f.0[1][0] + f.0[2][0]) / 3.0, (f.0[0][1] + f.0[1][1] + f.0[2][1]) / 3.0];
        let near = |e: &Extrusion, q: P2| {
            let n = e.outline.len();
            (0..n)
                .map(|i| side_distance(q, e.outline[i], e.outline[(i + 1) % n], e.arcs.get(i).copied().flatten()))
                .fold(f64::INFINITY, f64::min)
        };
        let key = |e: &Extrusion| {
            let d = near(e, [deep[0], deep[1]]);
            // Within the tolerance a tie: the centroid decides.
            ((d / tol).round(), near(e, q))
        };
        let k = (0..rings.len())
            .min_by(|&a, &b| {
                let (x, y) = (key(&rings[a]), key(&rings[b]));
                x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1))
            })
            .unwrap_or(0);
        parts[k].push(*f);
    }
    let mut settled = Treatment::Unset;
    let mut outline_carried = Vec::new();
    let mut cutout_carried = Vec::with_capacity(z_ext.cutouts.len());
    let mut cut_carried = Vec::new();
    let mut cut_away = 0.0;
    for (k, (ring, facets)) in rings.iter().zip(&parts).enumerate() {
        let t = if facets.is_empty() { None } else { verify_ring(spec, ring, facets, r, settled, tol, at_top)? };
        cut_away += t.as_ref().map_or(0.0, |t| t.cut_away);
        let carried = t.as_ref().map_or_else(|| vec![false; ring.outline.len()], |t| t.carried.clone());
        if let Some(t) = t.as_ref().filter(|t| t.carried.iter().any(|&c| c)) {
            settled = t.chamfer.map_or(Treatment::Round, Treatment::Chamfer);
        }
        if k == 0 {
            outline_carried = carried;
        } else {
            // The opening's (or pocket's) rim was read reversed: its side `j` is the material
            // ring's side `m - 2 - j` (mod m), see `material_ring`.
            let m = carried.len();
            let rim: Vec<bool> = (0..m).map(|j| carried[(2 * m - 2 - j) % m]).collect();
            if k < windows {
                cutout_carried.push(rim);
            } else if carried.iter().any(|&c| c) {
                // A pocket's rim was read reversed too; an island as it is (the material in it,
                // on the left of its counter-clockwise corners).
                let (cut, l) = loops[k - windows];
                cut_carried.push((cut, l, if l == 0 { rim } else { carried }));
            }
        }
    }
    let chamfer = match settled {
        Treatment::Unset => return Err(BAND),
        Treatment::Round => None,
        Treatment::Chamfer(angle) => Some(angle),
    };
    Ok(Some(TopEdge { r: crate::mesh::snap_mm(r), chamfer, carried: outline_carried, cutout_carried, cut_carried, cut_away }))
}

/// The angle from the face most of the band's chamfer strips beside straight sides lie at, by
/// facet area (to a tenth of a degree): one facet's own slope can mislead (a mitre's facet, a
/// coarse one), so the common angle is the one the strips agree on. `None` when no facet lies on
/// a straight side's chamfer plane (a round, or only arc strips).
fn strip_angle(z_ext: &Extrusion, facets: &[([Vec3; 3], Vec3)], r: f64, edge_z: f64, s: f64, tol: f64) -> Option<f64> {
    let n = z_ext.outline.len();
    // Per bucket: the facets' area, the sum of their angles, their count.
    let mut votes: std::collections::BTreeMap<i64, (f64, f64, usize)> = std::collections::BTreeMap::new();
    for (t, nrm) in facets {
        for i in 0..n {
            let (a, len, outward, arc) = side_frame(z_ext, i);
            if arc.is_some() || len <= tol {
                continue;
            }
            let u = [(z_ext.outline[(i + 1) % n][0] - a[0]) / len, (z_ext.outline[(i + 1) % n][1] - a[1]) / len];
            let m = nrm[0] * outward[0] + nrm[1] * outward[1];
            let angle = m.atan2(s * nrm[2]).to_degrees();
            if m <= 0.5 || !(5.0..85.0).contains(&angle) {
                continue;
            }
            let beside = t.iter().all(|p| {
                let (o, d) = (dot(sub([p[0], p[1]], a), outward), dot(sub([p[0], p[1]], a), u));
                o >= -r / 5f64.to_radians().tan() - tol && o <= tol && d >= -r - tol && d <= len + r + tol
            });
            let tan = angle.to_radians().tan();
            if beside && t.iter().all(|p| (tan * dot(sub([p[0], p[1]], a), outward) + s * (p[2] - edge_z) + r).abs() <= tol) {
                let area = crate::mesh::length(crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]))) / 2.0;
                // The vote's bucket (a tenth of a degree) with its area, its angle kept unrounded.
                #[allow(clippy::cast_possible_truncation)] // an angle in tenths of a degree, below 850
                let bucket = (angle * 10.0).round() as i64;
                let entry = votes.entry(bucket).or_insert((0.0, 0.0, 0));
                *entry = (entry.0 + area, entry.1 + angle, entry.2 + 1);
                break;
            }
        }
    }
    // The bucket whose own and neighbouring buckets hold the most area wins (linear in the
    // facets: the votes are summed per bucket first).
    let around = |b: i64| (b - 1..=b + 1).filter_map(|k| votes.get(&k));
    let mut best: Option<(i64, f64)> = None;
    for &b in votes.keys() {
        let area: f64 = around(b).map(|v| v.0).sum();
        if best.is_none_or(|(_, a)| area > a) {
            best = Some((b, area));
        }
    }
    // The angle itself from the agreeing facets' mean of their own angles, not the bucket.
    best.map(|(b, _)| {
        let (sum, count) = around(b).fold((0.0, 0_usize), |(s, c), v| (s + v.1, c + v.2));
        let mean = sum / count as f64;
        if (mean - 45.0).abs() < 0.05 { 45.0 } else { mean }
    })
}

/// Whether the point `p` (the part's frame) lies inside one of the spec's cuts.
fn in_cut(spec: &CombinedSpec, p: Vec3) -> bool {
    spec.cuts.iter().any(|c| {
        let q = c.axis.rotate(p);
        let inside = |ring: &[P2]| {
            let n = ring.len();
            let mut inside = false;
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                    inside = !inside;
                }
            }
            inside
        };
        q[2] >= c.from && q[2] <= c.to && inside(&c.outline) && !c.islands.iter().any(|i| inside(i))
    })
}

/// Whether the whole segment from `p` to `q` lies in the spec's cuts: each piece of it
/// ([`cut_pieces`]) and its ends.
fn all_in_cut(spec: &CombinedSpec, p: Vec3, q: Vec3) -> bool {
    in_cut(spec, p) && in_cut(spec, q) && cut_pieces(spec, p, q).iter().all(|piece| piece.2)
}

/// The segment from `p` to `q` split where it crosses a cut's ring or the planes its span ends at, as
/// shares of its length, and whether the cuts hold the piece: tested at its middle, as they hold a piece
/// all along or not at all.
pub(crate) fn cut_pieces(spec: &CombinedSpec, p: Vec3, q: Vec3) -> Vec<(f64, f64, bool)> {
    let at = |t: f64| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t];
    let mut ts = vec![0.0, 1.0];
    for c in &spec.cuts {
        let (a, b) = (c.axis.rotate(p), c.axis.rotate(q));
        for level in [c.from, c.to] {
            if (b[2] - a[2]).abs() > 1e-15 {
                ts.push((level - a[2]) / (b[2] - a[2]));
            }
        }
        let (e0, e1) = ([a[0], a[1]], [b[0], b[1]]);
        let d = sub(e1, e0);
        for ring in std::iter::once(&c.outline).chain(&c.islands) {
            for (&r0, &r1) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let e = sub(r1, r0);
                let den = d[0] * e[1] - d[1] * e[0];
                if den.abs() < 1e-15 {
                    continue;
                }
                let g = sub(r0, e0);
                let (t, v) = ((g[0] * e[1] - g[1] * e[0]) / den, (g[0] * d[1] - g[1] * d[0]) / den);
                if (0.0..=1.0).contains(&v) {
                    ts.push(t);
                }
            }
        }
    }
    let mut ts: Vec<f64> = ts.into_iter().filter(|t| (0.0..=1.0).contains(t)).collect();
    ts.sort_by(f64::total_cmp);
    let pieces = ts.windows(2).filter(|w| w[1] - w[0] >= 1e-12);
    pieces.map(|w| (w[0], w[1], in_cut(spec, at(f64::midpoint(w[0], w[1]))))).collect()
}

/// Opening `k` of the Z outline `e` as a ring with the material on its left (reversed: the
/// opening runs counter-clockwise round its void), its arc sides reversed with it, as an outline
/// of its own (the band check's and the volume's view of a window's rim).
pub(crate) fn material_ring(e: &Extrusion, k: usize) -> Extrusion {
    let corners = &e.cutouts[k];
    let m = corners.len();
    let arcs = e.cutout_arcs.get(k);
    // Side j of the reversed ring runs from the opening's corner m-1-j back to m-2-j: the
    // opening's side m-2-j (mod m), reversed.
    let outline: Vec<P2> = corners.iter().rev().copied().collect();
    let side_arcs: Vec<Option<ArcSide>> = (0..m)
        .map(|j| {
            let orig = (2 * m - 2 - j) % m;
            arcs.and_then(|a| a.get(orig).copied().flatten()).map(|a| ArcSide { cw: !a.cw, ..a })
        })
        .collect();
    Extrusion { axis: Axis::Z, outline, cutouts: Vec::new(), arcs: side_arcs, cutout_arcs: Vec::new() }
}

/// A Z cut's loop `l` read as a ring with the material on its left: its rim (`l` 0) reversed, as
/// [`material_ring`] reads an opening's (side `j` is the cut's side `m - 2 - j`, mod m), an
/// island (`l` from 1) as it is.
pub(crate) fn cut_ring(cut: &crate::recognize::Cut, l: usize) -> Extrusion {
    let outline: Vec<P2> = if l == 0 { cut.outline.iter().rev().copied().collect() } else { cut.islands[l - 1].clone() };
    Extrusion { axis: Axis::Z, arcs: vec![None; outline.len()], outline, cutouts: Vec::new(), cutout_arcs: Vec::new() }
}

/// What another ring of the same band already settled: nothing yet, a round, or a chamfer at
/// its angle.
#[derive(Clone, Copy)]
enum Treatment {
    Unset,
    Round,
    Chamfer(f64),
}

/// The band's facets `facets` verified against the sides of `z_ext` (the Z outline, or an
/// opening's rim read as one), `r` deep, with the treatment `common` another ring already set.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)] // one verification's checks, one result
fn verify_ring(
    spec: &CombinedSpec,
    z_ext: &Extrusion,
    facets: &[([Vec3; 3], Vec3)],
    r: f64,
    common: Treatment,
    tol: f64,
    at_top: bool,
) -> Result<Option<TopEdge>, Reason> {
    let unsupported =
        || Reason::new(if at_top { "reason.combined.top_edge_unsupported" } else { "reason.combined.bottom_edge_unsupported" });
    // The facets beside straight sides first: a chamfer's common angle is taken from the first
    // strip found, and a plane gives it exactly where a coarse cone facet's own slope does not.
    let mut facets = facets.to_vec();
    let beside_arc = |f: &([Vec3; 3], Vec3)| {
        let q = [(f.0[0][0] + f.0[1][0] + f.0[2][0]) / 3.0, (f.0[0][1] + f.0[1][1] + f.0[2][1]) / 3.0];
        let m = z_ext.outline.len();
        (0..m)
            .map(|i| (side_distance(q, z_ext.outline[i], z_ext.outline[(i + 1) % m], z_ext.arcs.get(i).copied().flatten()), i))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .is_some_and(|(_, i)| z_ext.arcs.get(i).copied().flatten().is_some())
    };
    facets.sort_by_key(beside_arc);
    let band = Band { facets, indices: Vec::new() };
    let size = spec.size;
    // The face the band hangs off, and the sign of the depth away from it (+1 down from the top).
    let edge_z = if at_top { size[2] } else { 0.0 };
    let s = if at_top { 1.0 } else { -1.0 };
    let n = z_ext.outline.len();
    // Which sides carry the band, and whether every band facet is a round or every one a chamfer
    // (all at one angle, measured from the face).
    let mut carried = vec![false; n];
    let mut any = false;
    let mut any_round = false;
    let set = match common {
        Treatment::Chamfer(angle) => Some(angle),
        Treatment::Round | Treatment::Unset => None,
    };
    let mut chamfer_angle: Option<f64> = set.or_else(|| strip_angle(z_ext, &band.facets, r, edge_z, s, tol));
    // Every facet verified as a chamfer strip, re-checked against the retained common angle below.
    let mut chamfer_facets: Vec<(usize, usize)> = Vec::new();
    // The arc sides whose own strip (a torus or cone, not a corner blend) carries the band.
    let mut arc_strips = vec![false; n];
    for (fi, (t, nrm)) in band.facets.iter().enumerate() {
        if t.iter().any(|p| s * (p[2] - edge_z) < -r - tol) {
            return Err(BAND); // beyond the crease: no band at this face
        }
        let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
        let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
        // The facet may lie beside any side (with a wide band the nearest side is not always
        // the treating one): it is a strip facet of side `i` when it lies within the band's
        // width of the side's line and along it, and on that side's quarter cylinder (a round)
        // or chamfer plane (a chamfer).
        let mut facet_round = false;
        let mut facet_chamfer = false;
        for i in 0..n {
            let (a, len, outward, arc) = side_frame(z_ext, i);
            if let Some(arc) = arc {
                // A convex arc side wider than the band (a clip's round end): its strip is the
                // same chamfer swept round the arc's axis — a cone — so the facet's offset from
                // the side is its plan distance from the arc's circle.
                // A rounded corner of the band's own radius is a blend, checked below.
                // A concave one (a window's rounded corner, seen from the material) is the
                // same cone turned inside out: the offset runs in towards its centre, and the
                // cone only widens, so its radius may be smaller than the band's.
                let b = z_ext.outline[(i + 1) % n];
                if (!arc.cw && arc.r <= r + tol)
                    || !plan.iter().all(|&p| side_distance(p, a, b, Some(arc)) <= r / 5f64.to_radians().tan() + tol)
                {
                    continue;
                }
                let off_of_p =
                    |p: &Vec3| if arc.cw { arc.r - distance([p[0], p[1]], arc.centre) } else { distance([p[0], p[1]], arc.centre) - arc.r };
                let within = plan.iter().all(|&p| within_sweep(p, a, b, arc, tol));
                if !within || !t.iter().all(|p| off_of_p(p) <= tol) {
                    continue;
                }
                // A chamfer only: a round's strip round an arc (a torus) is not verified on any
                // real part yet, so such a band stays refused. The facet's angle from the face is
                // its depth over its plan offset, and its corners must lie on the cone at the
                // band's one common angle (the first one found).
                let deep = t.iter().max_by(|p, q| off_of_p(p).total_cmp(&off_of_p(q))).copied().unwrap_or(t[0]);
                let shallow = t.iter().min_by(|p, q| off_of_p(p).total_cmp(&off_of_p(q))).copied().unwrap_or(t[0]);
                let du = off_of_p(&deep) - off_of_p(&shallow);
                if du.abs() <= tol {
                    continue;
                }
                let angle = chamfer_angle.unwrap_or_else(|| ((s * (shallow[2] - deep[2])) / du).atan().to_degrees());
                let tan = angle.to_radians().tan();
                if (5.0..85.0).contains(&angle) && t.iter().all(|p| (tan * off_of_p(p) + s * (p[2] - edge_z) + r).abs() <= tol) {
                    if chamfer_angle.is_none() {
                        chamfer_angle = Some(angle);
                    }
                    facet_chamfer = true;
                    carried[i] = true;
                    arc_strips[i] = true;
                }
                continue;
            }
            if len <= tol {
                continue;
            }
            let b = z_ext.outline[(i + 1) % n];
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let along: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), u)).collect();
            let off: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), outward)).collect();
            // A chamfer's strip is one plane through the band's two tangent points at the
            // facet's own angle φ from the face (roadmap 8.4: any angle, not only 45°): with `u`
            // the plan offset along the outward normal and `W` the signed depth from the face,
            // the plane is u·tan φ + W = -r (`r` the band's depth; at 45° the leg equals the
            // depth and this is u + W = -r). A round's facet can share the normal, but its
            // corners lie on the cylinder, not in that plane.
            let m = nrm[0] * outward[0] + nrm[1] * outward[1];
            // The strip plane's angle from the face (horizontal): the normal is that angle's
            // complement, so atan2 of the horizontal over the vertical part. A real chamfer's
            // plane is well off the vertical (a round's facets near the top tangent have
            // near-horizontal normals, i.e. plane angles near 90°); the supported range is
            // 5°–85°, and its horizontal leg is r / tan φ — larger than the depth `r` below 45°.
            let angle = m.atan2(s * nrm[2]).to_degrees();
            let beside = off.iter().all(|&o| o >= -r - tol && o <= tol) && along.iter().all(|&d| d >= -r - tol && d <= len + r + tol);
            if !beside {
                continue;
            }
            // A facet off the band's common angle (the strip agreed on by most of its facets)
            // may be a short side's strip pinched to a triangle where its neighbours' strips
            // meet; any other is checked as a strip of its own below (and refused there).
            let off_common = chamfer_angle.is_some_and(|c| (c - angle).abs() > 0.5);
            if off_common && m > 0.5 {
                // That pinched strip: its corners on the side's crease (the line `r` deep) or on
                // the face within the strip's plan width; the side is carried (the strips of
                // its neighbours meet over it).
                let leg = r / chamfer_angle.unwrap_or(45.0).to_radians().tan();
                let crease = |p: &Vec3| (p[2] - (edge_z - s * r)).abs() <= tol && dot(sub([p[0], p[1]], a), outward).abs() <= tol;
                // ...and its corners on the face where a neighbour's strip ends: on the line
                // `leg` in from the side before or after it.
                let on_neighbour = |q: P2| {
                    [(i + n - 1) % n, (i + 1) % n].iter().any(|&j| {
                        let (aj, lj, oj, arc_j) = side_frame(z_ext, j);
                        arc_j.is_none() && lj > tol && (dot(sub(q, aj), oj) + leg).abs() <= tol
                    })
                };
                let face = |p: &Vec3| {
                    let o = dot(sub([p[0], p[1]], a), outward);
                    (p[2] - edge_z).abs() <= tol && o >= -leg - tol && o <= tol && on_neighbour([p[0], p[1]])
                };
                if t.iter().all(|p| crease(p) || face(p)) && t.iter().any(crease) && t.iter().any(face) {
                    facet_chamfer = true;
                    carried[i] = true;
                    continue;
                }
            }
            if m > 0.5 && (5.0..85.0).contains(&angle) {
                let tan = angle.to_radians().tan();
                let on_plane = t.iter().all(|p| (tan * dot(sub([p[0], p[1]], a), outward) + s * (p[2] - edge_z) + r).abs() <= tol);
                if on_plane {
                    if chamfer_angle.is_none() {
                        chamfer_angle = Some(angle);
                    }
                    facet_chamfer = true;
                    carried[i] = true;
                    chamfer_facets.push((i, fi));
                    // A verified chamfer plane is not also a round: a chamfer's corners lie on
                    // the tangent boundaries, which also satisfy the cylinder test below.
                    continue;
                }
            }
            // The radial distance to the quarter cylinder's axis, in the plane across the edge.
            // A band whose strips agree on a chamfer angle holds no round.
            let on_round = chamfer_angle.is_none()
                && t.iter().all(|p| {
                    let across = dot(sub([p[0], p[1]], a), outward) + r;
                    let dz = p[2] - (edge_z - s * r);
                    ((across * across + dz * dz).sqrt() - r).abs() <= tol
                });
            if on_round {
                facet_round = true;
                carried[i] = true;
            }
        }
        if facet_round {
            any = true;
            any_round = true;
        }
        if facet_chamfer {
            any = true;
        }
        if !facet_round && !facet_chamfer && !matches!(off_of(z_ext, q), Off::Corner) {
            return Err(BAND); // no side's strip, not a corner blend
        }
    }
    if !any {
        return Err(BAND);
    }
    if any_round && chamfer_angle.is_some() {
        return Err(unsupported()); // one band, both a round and a chamfer
    }
    let chamfer = chamfer_angle;
    // Every chamfer strip must lie on the one retained common angle's plane, within the
    // geometric tolerance: strips at angles differing by less than a degree are not accepted,
    // only the first angle is emitted for every carried edge.
    if let Some(common) = chamfer {
        let tan = common.to_radians().tan();
        for &(i, fi) in &chamfer_facets {
            let (a, _, outward, _) = side_frame(z_ext, i);
            let (t, _) = &band.facets[fi];
            let on_common = t.iter().all(|p| (tan * dot(sub([p[0], p[1]], a), outward) + s * (p[2] - edge_z) + r).abs() <= tol);
            if !on_common {
                return Err(unsupported());
            }
        }
    }
    // With arc sides in the outline a rounded corner is one arc side between two straight ones
    // (`with_arcs`), not an arc at every corner. Carried straight sides meeting at a sharp corner
    // mitre there; a rounded corner beside a carried side needs every straight side carried, and
    // then every arc side is a corner blend and must have radius `r` (the sphere octant),
    // verified below.
    let straight = |i: usize| z_ext.arcs.get(i).is_none_or(Option::is_none);
    let all = n > 0 && (0..n).filter(|&i| straight(i)).all(|i| carried[i]);
    // An arc side with a strip of its own is carried like a straight side, and only all round:
    // the strip's ends would otherwise need a cap the volume does not account for.
    if arc_strips.iter().any(|&a| a) && !(all && (0..n).all(|i| straight(i) || carried[i])) {
        return Err(unsupported());
    }
    let arcs: Vec<usize> = (0..n).filter(|&i| !straight(i) && !arc_strips[i]).collect();
    if !all {
        if arcs.iter().any(|&i| carried[(i + 1) % n] || carried[(i + n - 1) % n]) {
            return Err(unsupported());
        }
    } else if arcs.iter().any(|&i| !z_ext.arcs[i].is_some_and(|a| (a.r - r).abs() <= tol)) {
        return Err(unsupported());
    }
    // The corner blends: where every straight side is carried and an arc side of radius `r` is a
    // rounded corner, the band facets in the blend's exterior quadrant (beyond both adjacent
    // straight sides' lines) must lie on the sphere octant about the arc's centre, `r` away from
    // the face.
    if all {
        for &i in &arcs {
            let Some(arc) = z_ext.arcs.get(i).copied().flatten() else { continue };
            let (_, _, oa, _) = side_frame(z_ext, (i + n - 1) % n);
            let (_, _, ob, _) = side_frame(z_ext, (i + 1) % n);
            let centre3 = [arc.centre[0], arc.centre[1], edge_z - s * r];
            for (t, _) in &band.facets {
                let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
                let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
                if distance(q, arc.centre) > r + tol {
                    continue;
                }
                let d = sub(q, arc.centre);
                if dot(d, oa) < -tol || dot(d, ob) < -tol {
                    continue; // a straight strip's facet inside the disk, short of the quadrant
                }
                for p in t {
                    let dd = [p[0] - centre3[0], p[1] - centre3[1], p[2] - centre3[2]];
                    if (dd[0] * dd[0] + dd[1] * dd[1] + dd[2] * dd[2]).sqrt() - r > tol {
                        return Err(unsupported());
                    }
                }
            }
        }
    }
    // In the all-carried case the rounded corners' top edges (their arc sides) carry the
    // treatment too; they are the sphere octant blends verified above.
    if all {
        for &i in &arcs {
            carried[i] = true;
        }
    }
    // The strip's plan width: the round's radius, or the chamfer's horizontal leg `r / tan φ`
    // (wider than the depth `r` below 45°).
    let leg = chamfer.map_or(r, |deg| r / deg.to_radians().tan());
    // No opening in the top face may come within the strip's width of a carried straight edge
    // (the strip would cut it).
    for i in 0..n {
        if !carried[i] || !straight(i) {
            continue;
        }
        let (a, _, _, arc) = side_frame(z_ext, i);
        let b = z_ext.outline[(i + 1) % n];
        let near = |p: P2, margin: f64| side_distance(p, a, b, arc) < leg + margin - tol;
        for ring in &z_ext.cutouts {
            if ring.iter().any(|&p| near(p, 0.0)) {
                return Err(unsupported());
            }
        }
        for h in spec.holes.iter().filter(|h| h.axis == Axis::Z && h.through(size)) {
            if near(h.centre, h.d / 2.0) {
                return Err(unsupported());
            }
        }
    }
    // Full coverage: every carried straight side is treated along its length, within the corner
    // zones.
    let mut cut_away = 0.0;
    for i in 0..n {
        if !carried[i] || !straight(i) {
            continue;
        }
        let (a, len, _, _) = side_frame(z_ext, i);
        let b = z_ext.outline[(i + 1) % n];
        let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let outward = [u[1], -u[0]];
        let mut reach = 0.0_f64;
        let mut intervals: Vec<(f64, f64)> = Vec::new();
        for (t, _) in &band.facets {
            let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
            let along: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), u)).collect();
            let off: Vec<f64> = plan.iter().map(|&p| dot(sub(p, a), outward)).collect();
            // The facet lies beside the side when it is within the strip's plan width inwards
            // from the side's line (the band spans from the full outline in to the face's edge).
            if off.iter().all(|&o| o >= -leg - tol && o <= tol) && along.iter().all(|&d| d >= -leg - tol && d <= len + leg + tol) {
                intervals
                    .push((along.iter().copied().fold(f64::INFINITY, f64::min), along.iter().copied().fold(f64::NEG_INFINITY, f64::max)));
            }
        }
        intervals.sort_by(|x, y| x.0.total_cmp(&y.0));
        // Where a cut opening on this face takes the edge away (a notch under a bar), there is
        // no edge to treat: such a gap in the strip is covered too.
        let gone = |from: f64, to: f64| {
            // Just under the strip, all the way from its crease to its inner edge on the face:
            // the cut takes the strip itself, edge and all, there — along the whole gap, not at
            // samples (two cuts may leave a web between them). A cut whose outline follows the
            // strip (its own chamfer) still holds every line.
            (0..=4).all(|j| {
                let f = f64::from(j) / 4.0;
                let (o, w) = (leg * f + 4.0 * tol, r * (1.0 - f) + 4.0 * tol);
                let at = |d: f64| [a[0] + u[0] * d - outward[0] * o, a[1] + u[1] * d - outward[1] * o, edge_z - s * w];
                all_in_cut(spec, at(from), at(to))
            })
        };
        // The length of the side a cut takes the edge away from where the cut's own outline holds
        // the strip's wedge (a notch read from its floor): the cut removes the wedge there
        // already, so the treatment's volume leaves it out. A cut whose outline leaves the wedge
        // standing (read from its chamfered end walls) leaves it to the treatment.
        let gap = |from: f64, to: f64| {
            let (from, to) = (from.clamp(0.0, len), to.clamp(0.0, len));
            let d = f64::midpoint(from, to);
            let p = [a[0] + u[0] * d - outward[0] * leg / 3.0, a[1] + u[1] * d - outward[1] * leg / 3.0, edge_z - s * r / 3.0];
            if to > from && in_cut(spec, p) { to - from } else { 0.0 }
        };
        for &(lo, hi) in &intervals {
            if lo <= reach + tol {
                reach = reach.max(hi);
            } else if gone(reach.max(0.0) + leg, lo.min(len) - leg) {
                cut_away += gap(reach, lo);
                reach = reach.max(hi);
            }
        }
        if reach < len - leg - tol {
            if !gone(reach.max(0.0) + leg, len - leg) {
                return Err(unsupported());
            }
            cut_away += gap(reach, len);
        }
    }
    if matches!((common, chamfer), (Treatment::Round, Some(_)) | (Treatment::Chamfer(_), None)) {
        return Err(unsupported()); // a round on one ring, a chamfer on another
    }
    Ok(Some(TopEdge { r: crate::mesh::snap_mm(r), chamfer, carried, cutout_carried: Vec::new(), cut_carried: Vec::new(), cut_away }))
}

/// The cross-section of a treatment's strip along a straight edge, the volume it removes per unit
/// length: a chamfer at angle φ from the face removes ½·leg·depth, with `v` the band's depth and
/// the horizontal leg v / tan φ, so v² / (2 tan φ); a round of radius `v` removes v²·(1 − π/4).
pub(crate) fn strip_section(v: f64, chamfer: Option<f64>) -> f64 {
    match chamfer {
        Some(deg) => v * v / 2.0 / deg.to_radians().tan(),
        None => v * v * (1.0 - std::f64::consts::FRAC_PI_4),
    }
}

/// The volume a round or 45° chamfer of value `v` on the carried sides of the Z outline at the
/// top or bottom face removes from the sharp part (roadmap 8.4): per unit side length ∫₀^v g(t) dt — `per_unit` —
/// with `g` the strip's plan width at depth `t` (`v − √(2vt − t²)` for a round, `v − t` for a
/// 45° chamfer), and ∫₀^v g(t)² dt — `i2`. With only some sides carried (never two sharing a
/// corner, all corners sharp) the strips run flush into the corner planes. With every side
/// carried the cross-section at depth `t` is the outline eroded by `g(t)`: sharp corners mitre
/// (overlap `g(t)²·tan(turn/2)` per corner, the turn signed), corners rounded with radius `v`
/// blend as sphere octants (Steiner: `π·g(t)²` all round).
pub(crate) fn edge_removed(v: f64, chamfer: Option<f64>, outline: &Extrusion, carried: &[bool]) -> f64 {
    let cot = chamfer.map(|deg| deg.to_radians().tan().recip());
    let per_unit = strip_section(v, chamfer);
    // i2 = ∫₀^v g(t)² dt with the chamfer's plan width g(t) = (v − t)·cot φ, so v³·cot²φ / 3.
    let i2 = match cot {
        Some(c) => v * v * v / 3.0 * c * c,
        None => v * v * v * (5.0 / 3.0 - std::f64::consts::PI / 2.0),
    };
    let n = outline.outline.len();
    let side_len = |i: usize| -> f64 {
        let (a, b) = (outline.outline[i], outline.outline[(i + 1) % n]);
        match outline.arcs.get(i).copied().flatten() {
            Some(arc) => arc.r * arc.sweep(a, b).abs(),
            None => distance(a, b),
        }
    };
    let perimeter: f64 = (0..n).map(side_len).sum();
    let kappa_at = |i: usize| {
        // The corner at the start of side `i`: half its signed turn's tangent (a mitre).
        let (prev, here, next) = (outline.outline[(i + n - 1) % n], outline.outline[i], outline.outline[(i + 1) % n]);
        let (u, w) = (sub(here, prev), sub(next, here));
        ((crate::geom2d::cross(u, w)).atan2(crate::geom2d::dot(u, w)) / 2.0).tan()
    };
    if !carried.iter().all(|&c| c) {
        // Some sides: each carried strip runs flush into the uncarried sides' walls, and where two
        // carried straight sides meet they mitre (a sharp corner of the outline).
        let straight = |i: usize| outline.arcs.get(i).is_none_or(Option::is_none);
        let mitres: f64 =
            (0..n).filter(|&i| carried[i] && carried[(i + n - 1) % n] && straight(i) && straight((i + n - 1) % n)).map(kappa_at).sum();
        return per_unit * (0..n).filter(|&i| carried[i]).map(side_len).sum::<f64>() - i2 * mitres;
    }
    // With every side carried the cross-section at depth `t` is the outline eroded by `g(t)`:
    // A(⊖g) = A − g·L + g²·Σκ, with κ = tan(turn/2) at a sharp corner (mitre) and κ = sweep/2
    // at a rounded one (sphere octant; a full turn of rounded corners sums to π, as Steiner's).
    // A side's direction where it leaves (`end` false) or reaches (`end` true) a corner: an arc's
    // tangent there, not its chord, so a corner where an arc meets a side tangentially turns by 0.
    let arc_of = |i: usize| outline.arcs.get(i).copied().flatten();
    let heading = |i: usize, end: bool| {
        let (a, b) = (outline.outline[i], outline.outline[(i + 1) % n]);
        match arc_of(i) {
            Some(arc) => {
                let rad = sub(if end { b } else { a }, arc.centre);
                if arc.cw { [rad[1], -rad[0]] } else { [-rad[1], rad[0]] }
            }
            None => sub(b, a),
        }
    };
    let kappa: f64 = (0..n)
        .map(|i| {
            let (a, b) = (outline.outline[i], outline.outline[(i + 1) % n]);
            // The corner at the start of side `i` (a mitre, none where tangent), and the arc's
            // own sweep.
            let (u, w) = (heading((i + n - 1) % n, true), heading(i, false));
            let corner = ((crate::geom2d::cross(u, w)).atan2(crate::geom2d::dot(u, w)) / 2.0).tan();
            corner + arc_of(i).map_or(0.0, |arc| arc.sweep(a, b) / 2.0)
        })
        .sum();
    per_unit * perimeter - i2 * kappa
}
