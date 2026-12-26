use super::super::PARALLEL;
use super::super::silhouette::{self, P2, area2, segment_distance};
use super::{Context, Facet, NOISE_SPREAD, NOISE_WIDTH, cut_along, inside_or_on, slabs, within_cut};
use crate::mesh::{Vec3, cross, dot, length, snap_mm, sub};
use crate::recognize::{Axis, Cut};

/// The signed volume the piece's surface encloses when closed at its rim: the signed volume of
/// its triangles plus a fan from each rim loop to that loop's centroid. Positive when the
/// facets face out of the enclosed solid (the piece bounds material — a boss, not a removal),
/// negative when they face into it (a removal volume). `None` when the rim does not close into
/// loops (a corner joining other than two rim edges).
pub(super) fn piece_volume(facets: &[Facet]) -> Option<f64> {
    use crate::mesh::{cross, dot};
    use crate::surface::corner_key;
    use std::collections::HashMap;
    // Every directed edge once per facet, with its direction: an edge whose reverse is also
    // present is interior, the rest are the rim with the surface's own boundary orientation,
    // so the closing fan below winds consistently whatever direction the walk takes.
    type Edge = ([i64; 3], [i64; 3]);
    let mut counts: HashMap<Edge, usize> = HashMap::new();
    let mut directed: HashMap<Edge, Edge> = HashMap::new();
    let mut vol = 0.0;
    for (t, _) in facets {
        vol += dot(t[0], cross(t[1], t[2])) / 6.0;
        for k in 0..3 {
            let (a, b) = (corner_key(t[k]), corner_key(t[(k + 1) % 3]));
            let key = if a <= b { (a, b) } else { (b, a) };
            *counts.entry(key).or_insert(0) += 1;
            directed.entry(key).or_insert((a, b));
        }
    }
    // Walk the rim head to tail: it closes into loops only when every corner has exactly one
    // incoming and one outgoing rim edge. Each loop (a clipped cell has one per split plane) is
    // closed with a fan in its own boundary plane, to that loop's centroid.
    let mut next: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    let mut prev: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    for (key, n) in &counts {
        if n % 2 == 1 {
            let (a, b) = directed[key];
            if next.insert(a, b).is_some() || prev.insert(b, a).is_some() {
                return None;
            }
        }
    }
    if next.is_empty() || next.len() != prev.len() {
        return None;
    }
    let mut visited: std::collections::HashSet<[i64; 3]> = std::collections::HashSet::new();
    let mut walked = 0;
    // The piece's centroid, to orient each closing fan outward (its Newell normal away from it).
    let piece_centroid = {
        let mut acc = [0.0; 3];
        let mut n = 0.0;
        for (t, _) in facets {
            for p in t {
                acc = [acc[0] + p[0], acc[1] + p[1], acc[2] + p[2]];
                n += 1.0;
            }
        }
        acc.map(|c| c / n)
    };
    for &start in next.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut loop_pts: Vec<Vec3> = Vec::new();
        let mut at = start;
        loop {
            visited.insert(at);
            walked += 1;
            loop_pts.push([at[0] as f64 / 1e6, at[1] as f64 / 1e6, at[2] as f64 / 1e6]);
            let to = next[&at];
            if to == start {
                break;
            }
            at = to;
            if loop_pts.len() > next.len() {
                return None;
            }
        }
        let centroid = [
            loop_pts.iter().map(|p| p[0]).sum::<f64>() / loop_pts.len() as f64,
            loop_pts.iter().map(|p| p[1]).sum::<f64>() / loop_pts.len() as f64,
            loop_pts.iter().map(|p| p[2]).sum::<f64>() / loop_pts.len() as f64,
        ];
        // Newell normal of the loop as walked; reverse it when the fan would close inward.
        let mut newell = [0.0; 3];
        for k in 0..loop_pts.len() {
            let (a, b) = (loop_pts[k], loop_pts[(k + 1) % loop_pts.len()]);
            newell[0] += (a[1] - b[1]) * (a[2] + b[2]);
            newell[1] += (a[2] - b[2]) * (a[0] + b[0]);
            newell[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let away = crate::mesh::sub(centroid, piece_centroid);
        if dot(newell, away) < 0.0 {
            loop_pts.reverse();
        }
        for k in 0..loop_pts.len() {
            let (a, b) = (loop_pts[k], loop_pts[(k + 1) % loop_pts.len()]);
            vol += dot(centroid, cross(a, b)) / 6.0;
        }
    }
    if walked != next.len() {
        return None;
    }
    Some(vol)
}

/// Whether the piece is export noise: a needle, across its longest extent narrower than
/// [`NOISE_WIDTH`] tolerances (the geometric mean of its box's two shorter extents), neither of
/// them more than [`NOISE_SPREAD`] times that (a flat strip of wall is no needle) — a whisker of
/// a tenth of a millimetre an exporter left in a wall, a sliver of degenerate facets. Its box's
/// volume with it.
pub(super) fn needle_box(facets: &[&Facet], tol: f64) -> Option<f64> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (t, _) in facets {
        for p in t {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let mut extent = [0, 1, 2].map(|k| hi[k] - lo[k]);
    extent.sort_by(f64::total_cmp);
    ((extent[0] * extent[1]).sqrt() <= NOISE_WIDTH * tol && extent[1] <= NOISE_SPREAD * NOISE_WIDTH * tol)
        .then(|| extent[0] * extent[1] * extent[2])
}

/// Whether the piece is a slit of no width: facets all across one direction, lying within `tol`
/// of one plane, as much area facing one way as the other (two faces back to back, where an
/// exporter left two touching bodies unmerged). It holds no material to cut; its volume is at
/// most half its area times its thickness.
pub(super) fn slit_sheet(facets: &[&Facet], tol: f64) -> Option<f64> {
    let (_, d) = facets.first()?;
    let (mut lo, mut hi, mut up, mut down) = (f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0);
    for (t, n) in facets {
        let c = dot(*n, *d);
        if c.abs() < 1.0 - 1e-6 {
            return None;
        }
        for p in t {
            lo = lo.min(dot(*p, *d));
            hi = hi.max(dot(*p, *d));
        }
        let area = length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
        if c > 0.0 { up += area } else { down += area }
    }
    let total = up + down;
    (hi - lo <= tol && up > 0.0 && down > 0.0 && (up - down).abs() <= 0.01 * total).then_some(total / 2.0 * (hi - lo))
}

/// The piece less the folds in its flat faces, and the folds: where a face's boundary runs along a curve, an
/// exporter's fan can fold back over it in slivers facing the other way, lying in the face's
/// plane and covered by it. A plane's facets facing one way are folds when they hold at most
/// [`FOLD_SHARE`] of the area facing the other way and each is a sliver at most
/// [`NOISE_WIDTH`] tolerances high with its centroid on a facet facing the other way: they hold
/// no area of the face's own, while read as ends they would put a ceiling into a floor.
pub(super) fn drop_folds(facets: Vec<&Facet>, tol: f64) -> (Vec<&Facet>, Vec<&Facet>) {
    // The planes: a normal, an offset along it, the area facing it and against it.
    let mut planes: Vec<(Vec3, f64, f64, f64)> = Vec::new();
    let mut of: Vec<(usize, bool)> = Vec::with_capacity(facets.len());
    for (t, n) in &facets {
        let area = length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
        let found =
            planes.iter().position(|(m, d, _, _)| dot(*n, *m).abs() >= 1.0 - 1e-6 && t.iter().all(|p| (dot(*p, *m) - d).abs() <= tol));
        let i = found.unwrap_or_else(|| {
            planes.push((*n, dot(t[0], *n), 0.0, 0.0));
            planes.len() - 1
        });
        let along = dot(*n, planes[i].0) > 0.0;
        if along {
            planes[i].2 += area;
        } else {
            planes[i].3 += area;
        }
        of.push((i, along));
    }
    let folds: Vec<Option<bool>> = planes
        .iter()
        .map(|&(_, _, along, against)| {
            if against > 0.0 && against <= FOLD_SHARE * along {
                Some(false)
            } else if along > 0.0 && along <= FOLD_SHARE * against {
                Some(true)
            } else {
                None
            }
        })
        .collect();
    let sliver = |t: &[Vec3; 3]| {
        let longest = (0..3).map(|k| length(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f64::max);
        longest > 0.0 && length(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / longest <= NOISE_WIDTH * tol
    };
    // Whether the facet's centroid lies on a facet of the same plane facing the other way: a fold
    // lies over the face it folds back on, a ledge beside it does not.
    let covered = |t: &[Vec3; 3], i: usize, along: bool| {
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        facets.iter().zip(&of).any(|((u, n), &(j, other))| {
            j == i && other != along && {
                // Each edge's side of the centroid against the facet's own normal.
                (0..3).all(|k| dot(cross(sub(u[(k + 1) % 3], u[k]), sub(c, u[k])), *n) >= 0.0)
            }
        })
    };
    // A plane's folds go only when every one of them is a sliver lying over the face.
    let mut clean = vec![true; planes.len()];
    for ((t, _), &(i, along)) in facets.iter().zip(&of) {
        if folds[i] == Some(along) && !(sliver(t) && covered(t, i, along)) {
            clean[i] = false;
        }
    }
    let (kept, dropped): (Vec<_>, Vec<_>) =
        facets.into_iter().zip(of).partition(|(_, (i, along))| !(clean[*i] && folds[*i] == Some(*along)));
    (kept.into_iter().map(|(f, _)| f).collect(), dropped.into_iter().map(|(f, _)| f).collect())
}

/// The share of a plane's area facing one way its folds facing the other may hold (see
/// [`drop_folds`]).
pub(super) const FOLD_SHARE: f64 = 0.01;

/// The cuts along the longest of the axes the piece is a cut along, the first on a tie. Only
/// cuts spanning the whole piece along their axis: a wall running on past the cut's span (out
/// through a face the outlines bound) is some other cut's.
pub(super) fn best_cut(facets: &[&Facet], size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let bounded = |found: &Vec<Cut>| {
        let b = found[0].axis.index();
        let from = found.iter().map(|c| c.from).fold(f64::INFINITY, f64::min);
        let to = found.iter().map(|c| c.to).fold(f64::NEG_INFINITY, f64::max);
        facets.iter().all(|(t, _)| t.iter().all(|p| p[b] >= from - tol && p[b] <= to + tol))
    };
    [Axis::X, Axis::Y, Axis::Z].into_iter().filter_map(|axis| cut_along(facets, axis, size, tol, cx).filter(bounded)).fold(
        None,
        |best: Option<Vec<Cut>>, cut| {
            if best.as_ref().is_none_or(|b| cut[0].to - cut[0].from > b[0].to - b[0].from + tol) { Some(cut) } else { best }
        },
    )
}

/// Whether the piece is ends alone along `axis`, all facing up it (`Some(true)`) or down it
/// (`Some(false)`): its cut runs on to the box's face it faces away from, as nothing of its own
/// bounds it. Another such piece facing back may (see [`meet_open_runs`]).
pub(super) fn open_run(facets: &[&Facet], axis: Axis) -> Option<bool> {
    let b = axis.index();
    let up = facets.first().map(|(_, n)| n[b] > 0.0)?;
    facets.iter().all(|(_, n)| n[b].abs() >= 1.0 - PARALLEL && (n[b] > 0.0) == up).then_some(up)
}

/// Two open runs along one axis that face each other (roadmap 11.3): a piece of ends alone facing
/// down the axis runs on to the box's near face, one facing up it to the far face (see
/// [`find_cuts`]). Where their outlines nest and the runs pass each other, they are the two ends
/// of one blind removal volume whose walls another stage took (the curved roof of a horizontal
/// round slot or groove, set aside as a curved wall): each stops at the other's end, and where
/// both outlines are the same, the volume's outline holds both ends' silhouettes (each end is
/// meshed on its own, its rim's corners a little apart from the other's).
pub(super) fn meet_open_runs(cuts: &mut [Cut], open: &[(usize, Option<bool>)], size: Vec3, tol: f64) {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    // `i` faces down the axis (runs to its near face, its end at `to`), `j` faces up it (runs to
    // the far face, its end at `from`), the runs pass each other and the outlines nest.
    let fits = |i: usize, j: usize| {
        let (x, y) = (&cuts[i], &cuts[j]);
        let b = x.axis.index();
        x.axis == y.axis
            && x.from <= tol
            && y.to >= size[b] - tol
            && y.from < x.to - tol
            && (within_cut(x, y, tol) || within_cut(y, x, tol))
    };
    let downs: Vec<usize> = open.iter().filter(|(_, o)| *o == Some(false)).map(|&(i, _)| i).collect();
    let ups: Vec<usize> = open.iter().filter(|(_, o)| *o == Some(true)).map(|&(j, _)| j).collect();
    // Each end meets only the nearest end facing back (two slots on one axis, one behind the
    // other, are two volumes, whatever order their pieces come in), and only when that end's
    // nearest is this one's level too. Decided on the runs as read, before any is changed.
    let nearest_up = |i: usize| ups.iter().filter(|&&j| fits(i, j)).map(|&j| cuts[j].from).fold(f64::NEG_INFINITY, f64::max);
    let nearest_down = |j: usize| downs.iter().filter(|&&i| fits(i, j)).map(|&i| cuts[i].to).fold(f64::INFINITY, f64::min);
    let pairs: Vec<(usize, usize)> = downs
        .iter()
        .flat_map(|&i| ups.iter().map(move |&j| (i, j)))
        .filter(|&(i, j)| fits(i, j) && (cuts[j].from - nearest_up(i)).abs() <= tol && (cuts[i].to - nearest_down(j)).abs() <= tol)
        .collect();
    for (i, j) in pairs {
        let (x, y) = (&cuts[i], &cuts[j]);
        let (from, to) = (y.from, x.to);
        // Two ends of one volume, each meshed on its own: its outline holds both silhouettes.
        if x.islands.is_empty() && y.islands.is_empty() && within_cut(x, y, tol) && within_cut(y, x, tol) {
            let union: Vec<Vec<Vec<P2>>> = vec![x.outline.clone()].overlay(&vec![y.outline.clone()], OverlayRule::Union, FillRule::EvenOdd);
            if let [shape] = &union[..]
                && let [ring] = &shape[..]
            {
                let mut ring: Vec<P2> = silhouette::drop_collinear(ring.clone(), tol).into_iter().map(|p| p.map(snap_mm)).collect();
                if area2(&ring) < 0.0 {
                    ring.reverse();
                }
                if ring.len() >= 3 {
                    cuts[i].outline.clone_from(&ring);
                    cuts[j].outline = ring;
                }
            }
        }
        cuts[i].from = from;
        cuts[j].to = to;
    }
}

/// Each piece read on its own: the straight cut that explains it or the piece left for the rest
/// (see [`find_cuts`]), with the folds every piece dropped as noise and its cuts' open runs.
pub(super) fn read_pieces<'a>(inside: &'a [Facet], size: Vec3, tol: f64, cx: &Context) -> PiecesRead<'a> {
    let mut cuts = Vec::new();
    let mut rest: Vec<Vec<&Facet>> = Vec::new();
    let mut noise: Vec<[Vec3; 3]> = Vec::new();
    let mut open_runs: Vec<(usize, Option<bool>)> = Vec::new();
    for piece in pieces(inside, tol) {
        let (facets, folds) = drop_folds(piece.iter().map(|&i| &inside[i]).collect(), tol);
        noise.extend(folds.iter().map(|(t, _)| *t));
        // Roadmap 11.3 (#326): a piece whose closed signed volume is positive bounds material,
        // not removal (a boss or pad standing in a cut's volume) — no straight cut reads it, so
        // it goes to the rest for [`absorb_boss`] instead of being misread as a removal.
        let best = best_cut(&facets, size, tol, cx);
        if let Some(found) = &best {
            let open = open_run(&facets, found[0].axis);
            open_runs.extend((cuts.len()..cuts.len() + found.len()).map(|i| (i, open)));
        }
        match best {
            Some(found) => cuts.extend(found),
            None => rest.push(facets),
        }
    }
    (cuts, rest, noise, open_runs)
}

/// The whole inside read as slabs with the bands' boxes off the material (roadmap 11.3): the
/// fewest cuts over the axes, `None` when no axis explains it or no band was set aside. The
/// treatment a cut's rim carries splits the inside into pieces that touch only through the band
/// set aside before (a pocket's walls and its floor): each piece read on its own nests the cut
/// (a channel over a floor slab), while the whole inside reads as the one cut the treatment
/// belongs to.
pub(super) fn whole_inside(inside: &[Facet], size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    if cx.band_boxes.is_empty() {
        return None;
    }
    let all: Vec<&Facet> = inside.iter().collect();
    let mut banded = cx.clone();
    banded.bands_off_material = true;
    [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .filter(|_| crate::ablation::on(crate::ablation::Mechanism::Slabs))
        .filter_map(|axis| slabs(&all, axis, size, tol, &banded, &[]))
        .fold(None, |best: Option<Vec<Cut>>, cut| if best.as_ref().is_none_or(|b| cut.len() < b.len()) { Some(cut) } else { best })
}

/// Roadmap 11.3 (#326): absorb a boss piece into the cuts it stands in (see [`boss_island`]):
/// every cut holding its footprint and overlapping its span splits at the piece's ends, and
/// the piece's footprint becomes an island of each overlapped slab — so two bosses with
/// overlapping spans in one pocket both land, whatever order their pieces come in. `false`
/// when the piece is no such boss.
pub(super) fn absorb_boss(facets: &[&Facet], tol: f64, cuts: &mut Vec<Cut>) -> bool {
    let Some((axis, ring, lo, hi)) = boss_island(facets, tol, cuts) else { return false };
    let deep = |r: &[P2], p: P2| inside_or_on(r, p, 0.0) && (0..r.len()).all(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) > tol);
    // Apply the footprint to every cut along the boss's axis that holds it and whose span
    // overlaps the boss, splitting each at the boss's ends: a pocket already split by another
    // boss takes this one too, whatever order the pieces came in.
    let mut hit = false;
    let mut out: Vec<Cut> = Vec::new();
    for c in cuts.drain(..) {
        let holds = c.axis == axis
            && c.from < hi - tol
            && c.to > lo + tol
            && ring.iter().all(|&p| deep(&c.outline, p) && !c.islands.iter().any(|i| inside_or_on(i, p, tol)));
        if !holds {
            out.push(c);
            continue;
        }
        hit = true;
        if lo > c.from + tol {
            out.push(Cut { from: c.from, to: lo, ..c.clone() });
        }
        let mut islands = c.islands.clone();
        islands.push(ring.clone());
        out.push(Cut { from: lo.max(c.from), to: hi.min(c.to), islands, ..c.clone() });
        if hi < c.to - tol {
            out.push(Cut { from: hi, to: c.to, ..c.clone() });
        }
    }
    cuts.extend(out);
    hit
}

/// Roadmap 11.3 (#326): a rest piece that bounds material, not removal, standing inside the
/// cuts found so far. Returns the boss's axis (the one it is prismatic along), its footprint
/// (the silhouette of its end facets in the axis's profile coordinates, counter-clockwise) and
/// its span along that axis — `None` when the piece is no such boss: its closed signed volume
/// must be positive (its facets face out of the solid), its walls parallel to one axis with one
/// footprint ring, its ends flat along the axis at the span's final levels, and the footprint
/// strictly inside some cut's outline along that axis (out of its islands) whose span overlaps
/// the boss's.
pub(super) fn boss_island(facets: &[&Facet], tol: f64, cuts: &[Cut]) -> Option<(Axis, Vec<P2>, f64, f64)> {
    let piece: Vec<Facet> = facets.iter().map(|f| **f).collect();
    if piece_volume(&piece)? <= 0.0 {
        return None;
    }
    let deep = |r: &[P2], p: P2| inside_or_on(r, p, 0.0) && (0..r.len()).all(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) > tol);
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let b = axis.index();
        // The complete axial bounds first: an end facet must lie at one of the final levels, not
        // at an intermediate ledge of a stepped boss whose later walls extend the span.
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (t, _) in &piece {
            for p in t {
                lo = lo.min(p[b]);
                hi = hi.max(p[b]);
            }
        }
        let mut ends: Vec<[P2; 3]> = Vec::new();
        let mut has_wall = false;
        let mut ends_ok = true;
        for (t, n) in &piece {
            if n[b].abs() >= 1.0 - PARALLEL {
                // An end of the boss: flat along the axis, at one of the final span's levels. Its
                // silhouette is the footprint the island carries.
                if !t.iter().all(|p| (p[b] - lo).abs() <= tol || (p[b] - hi).abs() <= tol) {
                    ends_ok = false;
                    break;
                }
                ends.push(t.map(|p| {
                    let q = axis.rotate(p);
                    [q[0], q[1]]
                }));
            } else if n[b].abs() < PARALLEL {
                has_wall = true;
            }
        }
        if !ends_ok || ends.is_empty() || !has_wall || hi - lo <= tol {
            continue;
        }
        let Ok(rings) = silhouette::loops(ends, tol) else { continue };
        if rings.len() != 1 {
            continue;
        }
        let mut ring = silhouette::drop_collinear(rings.into_iter().next()?, tol);
        if area2(&ring) < 0.0 {
            ring.reverse();
        }
        let perimeter: f64 =
            (0..ring.len()).map(|i| (ring[(i + 1) % ring.len()][0] - ring[i][0]).hypot(ring[(i + 1) % ring.len()][1] - ring[i][1])).sum();
        if ring.len() < 3 || area2(&ring) <= 10.0 * tol * perimeter {
            continue;
        }
        // The footprint must lie strictly inside some cut's outline along this axis, out of its
        // islands — and that cut's span must overlap the boss's, so the axis chosen is one whose
        // slabs can actually hold the boss (an unrelated cut elsewhere must not claim it).
        let contained = |c: &Cut| {
            c.axis == axis
                && c.from < hi - tol
                && c.to > lo + tol
                && ring.iter().all(|&p| deep(&c.outline, p) && !c.islands.iter().any(|i| inside_or_on(i, p, tol)))
        };
        if !cuts.iter().any(contained) {
            continue;
        }
        ring = ring.into_iter().map(|p| p.map(snap_mm)).collect();
        return Some((axis, ring, lo, hi));
    }
    None
}

pub(super) fn pieces(facets: &[Facet], tol: f64) -> Vec<Vec<usize>> {
    let n = facets.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let near = |p: &Vec3, a: &Vec3, b: &Vec3| {
        let d = crate::mesh::sub(*b, *a);
        let len2 = crate::mesh::dot(d, d);
        let t = if len2 > 0.0 { (crate::mesh::dot(crate::mesh::sub(*p, *a), d) / len2).clamp(0.0, 1.0) } else { 0.0 };
        crate::mesh::length(crate::mesh::sub(*p, [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]])) <= tol
    };
    let touch = |s: &[Vec3; 3], t: &[Vec3; 3]| s.iter().any(|p| (0..3).any(|i| near(p, &t[i], &t[(i + 1) % 3])));
    for i in 0..n {
        for j in i + 1..n {
            if touch(&facets[i].0, &facets[j].0) || touch(&facets[j].0, &facets[i].0) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().collect()
}

/// The root of `i`'s set in the union-find forest `parent`, its path halved on the way.
pub(super) fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The facets grouped into pieces that touch: sharing a corner, or one's corner on the other's
/// side (an exporter splits a wall where the floor's corners are).
/// The pieces' first pass (see [`read_pieces`]): its cuts, the pieces left for the rest, the
/// folds dropped as noise, and, per cut, whether its piece was ends alone facing up its axis
/// (`Some(true)`: the cut runs on to the box's far face) or down it (`Some(false)`: to its near
/// face).
pub(super) type PiecesRead<'a> = (Vec<Cut>, Vec<Vec<&'a Facet>>, Vec<[Vec3; 3]>, Vec<(usize, Option<bool>)>);
