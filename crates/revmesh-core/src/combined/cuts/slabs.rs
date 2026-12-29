use super::super::silhouette::{self, P2, area2, segment_distance};
use super::super::{PARALLEL, SIDE_COS, inside_ring};
use super::sections::{hull_section, mesh_section, mesh_section_less_bands, prism_section, section};
use super::{
    Bound, CORNER_REACH, Cell, Context, Facet, ISLAND_CLEAR, LEVEL_GAP, MAX_SLAB_CUTS, MAX_SLABS, SLIVER, Section, WALL_SAMPLES, corner,
    root,
};
use crate::mesh::{Vec3, snap_mm};
use crate::recognize::{Axis, Cut};

/// The piece as cuts along `axis`, if it is: its facets facing up the axis all in one plane (their
/// start) and those facing down it in another (their end), the others parallel to the axis. The
/// ends' silhouette is one outline, or, where it is not (the floor's parts meet only at corners,
/// as pockets between ribs that taper to a point), the outlines of the ends' parts that share
/// sides, one cut each, all with the same span.
pub(super) fn cut_along(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    let b = axis.index();
    let (ends, walls): (Vec<&Facet>, Vec<&Facet>) = facets.iter().copied().partition(|(_, n)| n[b].abs() >= 1.0 - PARALLEL);
    if walls.iter().any(|(_, n)| n[b].abs() > PARALLEL) {
        return None;
    }
    if ends.is_empty() {
        let rings: Vec<&[P2]> = cx.rings.iter().filter(|(a, _)| *a == axis).flat_map(|(_, r)| r.iter().map(Vec::as_slice)).collect();
        return open_cut(&walls, axis, size, tol, material, &rings).map(|cut| vec![cut]);
    }
    // A terraced pocket (a counterbore, a ledge round a deeper pocket): its floors face one way
    // in several planes, and nothing faces back (it opens through the box's face). It is cut in
    // slabs from that face down: each from one floor's plane to the next, its outline the floors
    // at that plane and beyond seen along the axis. The slabs touch only face to face, and each
    // outline is the deeper part's whole, so floors of one plane meeting at corners stay one.
    for up in [true, false] {
        let mut levels: Vec<f64> = Vec::new();
        for (t, n) in &ends {
            if (n[b] > 0.0) == up && !levels.iter().any(|l| (l - t[0][b]).abs() <= tol) {
                levels.push(snap_mm(t[0][b]));
            }
        }
        if levels.len() > 1 && ends.iter().all(|(_, n)| (n[b] > 0.0) == up) {
            // From the face the pocket opens through inwards.
            levels.sort_by(|x, y| if up { y.total_cmp(x) } else { x.total_cmp(y) });
            let mut cuts = Vec::new();
            let mut start = if up { size[b] } else { 0.0 };
            for level in levels {
                let beyond: Vec<&Facet> =
                    ends.iter().copied().filter(|(t, _)| if up { t[0][b] <= level + tol } else { t[0][b] >= level - tol }).collect();
                let (from, to) = if up { (level, start) } else { (start, level) };
                cuts.extend(cut_span(&beyond, &walls, axis, from, to, tol, cx)?);
                start = level;
            }
            return covers(&cuts, tol, cx).then_some(cuts);
        }
    }
    // The plane the facets facing one way lie in, or the box's face where there are none.
    let plane = |up: bool, face: f64| -> Option<f64> {
        let mut at = ends.iter().filter(|(_, n)| (n[b] > 0.0) == up).flat_map(|(t, _)| t.iter().map(|p| p[b]));
        let Some(first) = at.next() else { return Some(face) };
        at.all(|v| (v - first).abs() <= tol).then_some(snap_mm(first))
    };
    let (from, to) = (plane(true, 0.0)?, plane(false, size[b])?);
    cut_span(&ends, &walls, axis, from, to, tol, cx).filter(|cuts| covers(cuts, tol, cx))
}

/// Whether the `cuts` read from a piece's floors leave no floor over material uncut: a floor triangulated in long fans across another feature's edge (a recess's floor
/// running on into a face the outlines bound) can give a cut a side that runs across its own
/// floor, leaving a sliver the mesh has not standing beside it. So along each side, a point
/// [`SLIVER`] outside it, half way through the cut, that lies under a face of the mesh at either
/// end of the cut (facing along its axis) must hold
/// nothing by the outlines, or material by the mesh too, or lie in another of the cuts. Such a
/// piece is read in slabs instead, whose outlines are the section of what the outlines hold and
/// the mesh does not. Where the mesh's section does not close, there is nothing to compare with,
/// and the cuts stand.
pub(super) fn covers(cuts: &[Cut], tol: f64, cx: &Context) -> bool {
    let reach = SLIVER.max(10.0 * tol);
    cuts.iter().all(|c| {
        let h = f64::midpoint(c.from, c.to);
        // The mesh's faces at the cut's ends, facing along its axis: its floors and whatever
        // they run on into.
        let b = c.axis.index();
        let floors: Vec<[P2; 3]> = cx
            .triangles
            .iter()
            .map(|t| t.map(|p| [p[0] - cx.corner[0], p[1] - cx.corner[1], p[2] - cx.corner[2]]))
            .filter(|t| {
                let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
                let len = crate::mesh::length(n);
                len > 0.0 && n[b].abs() / len >= 1.0 - PARALLEL && [c.from, c.to].iter().any(|&l| t.iter().all(|p| (p[b] - l).abs() <= tol))
            })
            .map(|t| {
                t.map(|p| {
                    let r = c.axis.rotate(p);
                    [r[0], r[1]]
                })
            })
            .collect();
        let under_floor = |p: P2| {
            floors.iter().any(|t| {
                let s = |u: P2, v: P2| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
                let d = [s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0])];
                d.iter().all(|&x| x >= 0.0) || d.iter().all(|&x| x <= 0.0)
            })
        };
        let section = std::cell::OnceCell::new();
        let in_mesh = |p: P2| match section.get_or_init(|| mesh_section(cx.triangles, cx.corner, c.axis, h)) {
            Some(rings) => rings.iter().filter(|r| inside_ring(r, p)).count() % 2 == 1,
            None => true,
        };
        let in_cuts = |p: P2| cuts.iter().any(|o| o.axis == c.axis && inside_or_on(&o.outline, p, tol) && o.from <= h && o.to >= h);
        let k = c.outline.len();
        (0..k).all(|i| {
            let (a, b) = (c.outline[i], c.outline[(i + 1) % k]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len <= 2.0 * reach {
                return true;
            }
            // Outwards: the right of a counter-clockwise ring's side.
            let out = [(b[1] - a[1]) / len * reach, -(b[0] - a[0]) / len * reach];
            let steps = (len / reach).ceil().min(256.0);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)] // 2 to 256
            let count = steps as usize;
            (1..count).all(|j| {
                #[allow(clippy::cast_precision_loss)] // at most 256 steps
                let t = j as f64 / steps;
                let p = [a[0] + (b[0] - a[0]) * t + out[0], a[1] + (b[1] - a[1]) * t + out[1]];
                !under_floor(p) || !(cx.material)(c.axis.unrotate([p[0], p[1], h])) || in_cuts(p) || in_mesh(p)
            })
        })
    })
}

/// The cut (or cuts, see [`cut_along`]) along `axis` from `from` to `to` whose outline is the
/// silhouette of the `ends` seen along it, with the `walls` round it.
pub(super) fn cut_span(ends: &[&Facet], walls: &[&Facet], axis: Axis, from: f64, to: f64, tol: f64, cx: &Context) -> Option<Vec<Cut>> {
    let material = cx.material;
    if to - from <= tol {
        return None;
    }
    let projected: Vec<[P2; 3]> = ends
        .iter()
        .map(|(t, _)| {
            t.map(|p| {
                let q = axis.rotate(p);
                [q[0], q[1]]
            })
        })
        .collect();
    let rotated: Vec<[Vec3; 3]> = walls.iter().map(|(t, _)| t.map(|p| axis.rotate(p))).collect();
    // Whether the outlines hold material just inside the (counter-clockwise) ring, half way up
    // the cut: a little left of its longest side's middle.
    let held = |r: &[P2]| {
        let k = r.len();
        let Some(i) = (0..k).max_by(|&i, &j| {
            let len = |i: usize| (r[(i + 1) % k][0] - r[i][0]).hypot(r[(i + 1) % k][1] - r[i][1]);
            len(i).total_cmp(&len(j))
        }) else {
            return false;
        };
        let (a, c) = (r[i], r[(i + 1) % k]);
        let len = (c[0] - a[0]).hypot(c[1] - a[1]);
        if len <= 20.0 * tol {
            return false;
        }
        let step = 10.0 * tol / len;
        let p = [f64::midpoint(a[0], c[0]) - (c[1] - a[1]) * step, f64::midpoint(a[1], c[1]) + (c[0] - a[0]) * step];
        material(axis.unrotate([p[0], p[1], f64::midpoint(from, to)]))
    };
    let cut = |rings: Vec<Vec<P2>>| -> Option<Cut> {
        // One outline; openings through its floor (where a hole goes on down from it, as under a
        // nut trap) are another feature's, which the volume then holds.
        let (mut outer, inner): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
        if outer.len() != 1 {
            return None;
        }
        let outline = outer.remove(0);
        // An inner loop with walls along it is an island the cut leaves standing, as is one along
        // a curved wall standing over the cut's span that the outlines hold material in (a hub,
        // whose round wall is no flat wall's). Any other is an opening through the floor.
        let snap = |r: Vec<P2>| -> Vec<P2> { r.into_iter().map(|p| p.map(snap_mm)).collect() };
        let islands: Vec<Vec<P2>> = inner
            .into_iter()
            .map(|mut r| {
                r.reverse();
                r
            })
            .filter_map(|r| {
                if rotated.iter().any(|t| on_ring(&r, t, tol)) {
                    Some(r)
                } else if (cx.round)(axis, &r, from, to) && held(&r) {
                    // Its round wall touches the outlines' sides where they hold it (a hub
                    // inside the square the outlines across leave): SolidCraft cannot imprint
                    // a corner on a face it only touches, so the island stands a hair proud
                    // of them, where they cut it off again.
                    Some(grown(&r, ISLAND_CLEAR * tol))
                } else {
                    None
                }
            })
            .map(snap)
            .collect();
        Some(Cut { axis, outline: snap(outline), from, to, islands })
    };
    if let Some(one) = silhouette::loops(projected.clone(), tol).ok().and_then(cut) {
        return Some(vec![one]);
    }
    // Parts meeting at corners, with the empty wedges between them closed (pockets round a hub
    // between ribs that taper to its wall): one cut, if that reads. A wedge is bridged where the outlines hold no material in it over the cut's span: cutting
    // it takes nothing the mesh has, and makes the pockets one cut, not several meeting at points.
    let empty = |t: &[P2; 3]| {
        let mid = f64::midpoint(from, to);
        [[1.0, 1.0, 1.0], [4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0]].iter().all(|w| {
            let sum = w[0] + w[1] + w[2];
            let p = [0, 1].map(|k| (w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]) / sum);
            !material(axis.unrotate([p[0], p[1], mid]))
        })
    };
    let bridged = bridges(&projected, tol, &empty);
    if !bridged.is_empty() {
        let mut all = projected.clone();
        all.extend(bridged);
        // Only round a hub: elsewhere (a stack's shelves meeting at corners) the parts are read
        // as they are, or the part is left to another recogniser.
        if let Some(one) =
            silhouette::loops(all, tol).ok().and_then(cut).filter(|c| c.islands.iter().any(|r| (cx.round)(axis, r, from, to)))
        {
            return Some(vec![one]);
        }
    }
    let parts = edge_parts(&projected, tol);
    if parts.len() < 2 {
        return None;
    }
    parts.into_iter().map(|part| cut(silhouette::loops(part, tol).ok()?)).collect()
}

/// The piece as slabs along `axis` (roadmap 11.3, a cell decomposition of the removal volume on
/// the piece's own face levels, Sakurai 1995 and Woo 2003): where its facets are ends (facing
/// along the axis) and walls (parallel to it), but no single cut, the removal volume between two
/// adjacent levels (the planes of its ends and where its walls start or stop) is a prism. Its
/// outline is the section half way between the levels of what the outlines' intersection holds
/// and the mesh does not, where the piece's walls bound it ([`slab_rings`]): ends facing either
/// way, overhangs included, and walls meeting other features' faces need no rule of their own.
/// Inner rings are islands it leaves standing; adjacent slabs with the same outlines are one
/// cut. `None` unless the slabs bound every facet of the piece.
pub(super) fn slabs(facets: &[&Facet], axis: Axis, size: Vec3, tol: f64, cx: &Context, known: &[Cut]) -> Option<Vec<Cut>> {
    // Each slab read at its middle first; where that does not bound the piece (the removal
    // volume's section changes within a slab, along a slanted or curved face of another
    // outline), each slab as the union of its sections through it, then runs of slabs as one.
    [SlabRead::Middle, SlabRead::Swept, SlabRead::Merged].into_iter().find_map(|read| slabs_read(facets, axis, size, tol, cx, known, read))
}

/// A piece's own levels along axis `b`: its ends' planes and its walls' corners, and the box's
/// face (`0` or `face`) where a floor (or ceiling) has nothing of the piece beyond it.
pub(super) fn piece_levels(ends: &[&Facet], walls: &[&Facet], b: usize, face: f64, tol: f64) -> Vec<f64> {
    let mut levels: Vec<f64> = ends.iter().map(|(t, _)| t[0][b]).chain(walls.iter().flat_map(|(t, _)| t.iter().map(|p| p[b]))).collect();
    // A floor with nothing of the piece over it (its walls all lie on the outlines' sides) opens
    // on to the box's face: the removal volume runs on there, as far as the outlines hold it.
    let top = levels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let bottom = levels.iter().copied().fold(f64::INFINITY, f64::min);
    let facing = |level: f64, up: bool| ends.iter().any(|(t, n)| (n[b] > 0.0) == up && (t[0][b] - level).abs() <= LEVEL_GAP * tol);
    if facing(top, true) && !facing(top, false) && walls.iter().all(|(t, _)| t.iter().all(|p| p[b] <= top + LEVEL_GAP * tol)) {
        levels.push(face);
    }
    if facing(bottom, false) && !facing(bottom, true) && walls.iter().all(|(t, _)| t.iter().all(|p| p[b] >= bottom - LEVEL_GAP * tol)) {
        levels.push(0.0);
    }
    levels
}

/// The piece's extent across `axis`, a little grown: its removal volume lies within it.
pub(super) fn extent(facets: &[&Facet], axis: Axis, tol: f64) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (t, _) in facets {
        for p in t {
            let q = axis.rotate(*p);
            for k in 0..2 {
                lo[k] = lo[k].min(q[k] - ISLAND_CLEAR * tol);
                hi[k] = hi[k].max(q[k] + ISLAND_CLEAR * tol);
            }
        }
    }
    (lo, hi)
}

/// The centres of the ends (see [`slabs_read`]'s marks) bounding the slab between the levels
/// `w`: floors at its bottom, ceilings at its top.
pub(super) fn ends_at(marks: &[(P2, f64, bool)], w: &[f64], tol: f64) -> Vec<P2> {
    marks
        .iter()
        .filter(|(_, level, up)| if *up { (level - w[0]).abs() <= LEVEL_GAP * tol } else { (level - w[1]).abs() <= LEVEL_GAP * tol })
        .map(|(c, _, _)| *c)
        .collect()
}

/// For each slab between the `levels`, a point inside each of its sections the removal volume
/// of a piece of ends alone runs on through (see [`run_on`]).
#[allow(clippy::too_many_arguments)] // one piece's inputs
pub(super) fn open_seeds(
    levels: &[f64],
    marks: &[(P2, f64, bool)],
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<Vec<P2>>> {
    let mut shapes: Vec<Vec<(Section, bool)>> = Vec::new();
    for w in levels.windows(2) {
        let floors = ends_at(marks, w, tol);
        shapes.push(slab_shapes((&[], floors.as_slice()), f64::midpoint(w[0], w[1]), axis, size, tol, cx, known, extent)?);
    }
    run_on(&mut shapes, tol);
    Some(shapes.iter().map(|slab| slab.iter().filter(|(_, hit)| *hit).filter_map(|(s, _)| inner_point(s, tol)).collect()).collect())
}

/// The levels a piece of ends alone adds (see [`slabs_read`]): the mesh's faces along `axis` over
/// the piece's `extent` and the sides of the outlines across the axis lying over it, between its
/// own lowest and highest level.
pub(super) fn open_levels(levels: &mut Vec<f64>, axis: Axis, tol: f64, cx: &Context, (lo, hi): ([f64; 2], [f64; 2])) {
    let b = axis.index();
    let (first, last) = levels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), &l| (a.min(l), c.max(l)));
    for t in cx.triangles {
        let t = t.map(|p| [p[0] - cx.corner[0], p[1] - cx.corner[1], p[2] - cx.corner[2]]);
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        let len = crate::mesh::length(n);
        if len <= 0.0 || n[b].abs() / len < 1.0 - PARALLEL || t[0][b] <= first + LEVEL_GAP * tol || t[0][b] >= last - LEVEL_GAP * tol {
            continue;
        }
        let q = t.map(|p| axis.rotate(p));
        let across = (0..2).all(|k| {
            let (a, c) = q.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p[k]), c.max(p[k])));
            a < hi[k] && c > lo[k]
        });
        if across {
            levels.push(t[0][b]);
        }
    }
    // And where an outline across the axis steps (a silhouette's side, no face of the mesh's
    // over the piece itself): its sides lying across the axis over the piece's extent.
    for (a, rings) in cx.rings.iter().filter(|(a, _)| *a != axis) {
        let c = 3 - a.index() - b;
        let Some(k) = axis.profile_axes().iter().position(|&i| i == c) else { continue };
        let across = |v: f64| {
            let mut p = [0.0; 3];
            p[c] = v;
            axis.rotate(p)[k]
        };
        for r in rings {
            for i in 0..r.len() {
                let (p, q) = (a.unrotate([r[i][0], r[i][1], 0.0]), a.unrotate([r[(i + 1) % r.len()][0], r[(i + 1) % r.len()][1], 0.0]));
                let (x, y) = (across(p[c]), across(q[c]));
                if (p[b] - q[b]).abs() <= tol
                    && p[b] > first + LEVEL_GAP * tol
                    && p[b] < last - LEVEL_GAP * tol
                    && x.min(y) < hi[k]
                    && x.max(y) > lo[k]
                {
                    levels.push(p[b]);
                }
            }
        }
    }
}
/// Marks every section of a slab that overlaps a marked section of the slab next to it, until
/// no more are: the removal volume runs on through them.
pub(super) fn run_on(shapes: &mut [Vec<(Section, bool)>], tol: f64) {
    let mut grew = true;
    while grew {
        grew = false;
        for i in 0..shapes.len() {
            for j in [i.wrapping_sub(1), i + 1] {
                if j >= shapes.len() {
                    continue;
                }
                for k in 0..shapes[j].len() {
                    if !shapes[j][k].1 && shapes[i].iter().any(|(s, hit)| *hit && sections_meet(s, &shapes[j][k].0, tol)) {
                        shapes[j][k].1 = true;
                        grew = true;
                    }
                }
            }
        }
    }
}

/// How [`slabs`] reads each slab's removal volume.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SlabRead {
    /// Its section half way between its levels.
    Middle,
    /// The union of its sections at [`SWEEP_SAMPLES`] heights through it, where the mesh holds
    /// no material inside that union at any of them (see [`swept_section`]).
    Swept,
    /// As `Swept`, and adjacent slabs joined into one cut while their union still holds none.
    Merged,
}

#[allow(clippy::too_many_arguments)] // one piece's inputs and how to read it
pub(super) fn slabs_read(
    facets: &[&Facet],
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    read: SlabRead,
) -> Option<Vec<Cut>> {
    let b = axis.index();
    let (ends, walls): (Vec<&Facet>, Vec<&Facet>) = facets.iter().copied().partition(|(_, n)| n[b].abs() >= 1.0 - PARALLEL);
    if walls.iter().any(|(_, n)| n[b].abs() > PARALLEL) || (walls.is_empty() && ends.is_empty()) {
        return None;
    }
    let mut levels = piece_levels(&ends, &walls, b, size[b], tol);
    let (lo, hi) = extent(facets, axis, tol);
    // A piece of ends alone (its walls all lie on the outlines' sides) bounds its removal volume
    // only there: where the volume steps on its way to the box's face, it does so at another
    // face of the mesh's, so the mesh's faces along the axis over the piece's extent are levels
    // too.
    let open = walls.is_empty();
    if open {
        open_levels(&mut levels, axis, tol, cx, (lo, hi));
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|x, y| *x - *y <= LEVEL_GAP * tol);
    if levels.len() < 2 || levels.len() > MAX_SLABS + 1 {
        return None;
    }
    let rotated: Vec<([Vec3; 3], P2)> = walls
        .iter()
        .map(|(t, n)| {
            let m = axis.rotate(*n);
            (t.map(|p| axis.rotate(p)), [m[0], m[1]])
        })
        .collect();
    // Each end's centre across the axis, its level, and whether it faces up the axis (a floor,
    // with the slab above it) or down it (a ceiling, with the slab below).
    let marks: Vec<(P2, f64, bool)> = ends
        .iter()
        .map(|(t, n)| {
            let q = t.map(|p| axis.rotate(p));
            ([0, 1].map(|k| (q[0][k] + q[1][k] + q[2][k]) / 3.0), t[0][b], n[b] > 0.0)
        })
        .collect();
    // For a piece of ends alone, the removal volume runs on from the slabs its ends bound through
    // the slabs beyond, as far as their sections overlap: a point inside each such section marks
    // it as the piece's.
    let seeds = if open { open_seeds(&levels, &marks, axis, size, tol, cx, known, (lo, hi))? } else { vec![Vec::new(); levels.len() - 1] };
    let mut cuts: Vec<Cut> = Vec::new();
    // The cuts of the slab below, to extend where a slab repeats them.
    let mut below: Vec<usize> = Vec::new();
    // The heights the run of slabs joined so far was checked at (`SlabRead::Merged`).
    let mut run: Vec<f64> = Vec::new();
    for (slab, w) in levels.windows(2).enumerate() {
        let (from, to) = (snap_mm(w[0]), snap_mm(w[1]));
        let h = f64::midpoint(w[0], w[1]);
        // The ends bounding this slab (floors at its bottom, ceilings at its top) and the points
        // the removal volume runs on through.
        let mut floors = ends_at(&marks, w, tol);
        floors.extend(&seeds[slab]);
        let bound = (rotated.as_slice(), floors.as_slice());
        let section = if read == SlabRead::Middle {
            slab_rings(bound, h, axis, size, tol, cx, known, (lo, hi))
        } else {
            let heights: Vec<f64> = (0..SWEEP_SAMPLES).map(|k| w[0] + (w[1] - w[0]) * (k as f64 + 0.5) / SWEEP_SAMPLES as f64).collect();
            let section = swept_section(bound, &heights, axis, size, tol, cx, known, (lo, hi), &[]);
            // Joined with the slab below when their union still holds no material at either's
            // heights: one cut over both.
            if read == SlabRead::Merged && below.len() == 1 && section.as_ref().is_some_and(|s| s.len() <= 1) {
                let i = below[0];
                let prior = [(cuts[i].outline.clone(), cuts[i].islands.clone())];
                let all: Vec<f64> = run.iter().chain(&heights).copied().collect();
                if let Some(joined) = swept_section(bound, &heights, axis, size, tol, cx, known, (lo, hi), &prior)
                    .filter(|j| j.len() == 1 && holds_none(&j[0], &all, axis, cx, tol))
                {
                    let (outline, islands) = joined.into_iter().next()?;
                    cuts[i].outline = outline;
                    cuts[i].islands = islands;
                    cuts[i].to = to;
                    run.extend(heights);
                    continue;
                }
            }
            run = heights;
            section
        };
        let section = section?;
        if section.is_empty() {
            below.clear();
            continue;
        }
        let same = below.len() == section.len()
            && below.iter().zip(&section).all(|(&i, (outline, islands))| {
                same_ring(&cuts[i].outline, outline, tol)
                    && cuts[i].islands.len() == islands.len()
                    && cuts[i].islands.iter().zip(islands).all(|(x, y)| same_ring(x, y, tol))
            });
        if same {
            for &i in &below {
                cuts[i].to = to;
            }
            continue;
        }
        below = (cuts.len()..cuts.len() + section.len()).collect();
        cuts.extend(section.into_iter().map(|(outline, islands)| Cut { axis, outline, from, to, islands }));
        if cuts.len() > MAX_SLAB_CUTS {
            return None;
        }
    }
    // Every facet of the piece on the boundary of the slabs (or of the cuts found before): else
    // the section explained something else.
    let all: Vec<&Cut> = cuts.iter().chain(known).collect();
    (!cuts.is_empty() && bounds(facets, &all, size, tol, cx.material)).then_some(cuts)
}

/// Heights through a slab its swept section is read at (see [`SlabRead::Swept`]).
pub(super) const SWEEP_SAMPLES: usize = 5;

/// A section's rings for `i_overlay`: its outline and its islands, each counter-clockwise (read
/// even-odd).
pub(super) fn section_rings(section: &Section) -> Vec<Vec<P2>> {
    std::iter::once(section.0.clone()).chain(section.1.iter().cloned()).collect()
}

/// The union of the removal volume's sections at `heights` (and of the `prior` sections), when
/// the mesh holds no material inside it at any of those heights: a slab whose section changes
/// along another outline's slanted face is cut as the union, which takes nothing more there.
/// `None` when a section does not close or the union holds material.
#[allow(clippy::too_many_arguments)] // one slab's inputs
pub(super) fn swept_section(
    walls: Bound,
    heights: &[f64],
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
    prior: &[Section],
) -> Option<Vec<Section>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let mut union: Vec<Vec<Vec<P2>>> = prior.iter().map(section_rings).collect();
    for &h in heights {
        for section in slab_rings(walls, h, axis, size, tol, cx, known, extent)? {
            let shape = section_rings(&section);
            union = if union.is_empty() { vec![shape] } else { union.overlay(&shape, OverlayRule::Union, FillRule::EvenOdd) };
        }
    }
    let thick = |r: &[P2]| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    };
    let ccw = |r: Vec<P2>| -> Vec<P2> {
        let mut r: Vec<P2> = silhouette::drop_collinear(&r, tol).into_iter().map(|p| p.map(snap_mm)).collect();
        if area2(&r) < 0.0 {
            r.reverse();
        }
        r
    };
    let mut out: Vec<Section> = union
        .into_iter()
        .filter_map(|shape| {
            let mut rings = shape.into_iter();
            let outline = ccw(rings.next()?);
            if !thick(&outline) {
                return None;
            }
            Some((outline, rings.filter(|r| thick(r)).map(ccw).filter(|r| r.len() >= 3).collect()))
        })
        .collect();
    if !out.iter().all(|s| holds_none(s, heights, axis, cx, tol)) {
        return None;
    }
    out.sort_by(|x, y| corner(&x.0).total_cmp(&corner(&y.0)));
    Some(out)
}

/// Whether the mesh holds no material inside the section at any of the `heights` along `axis`
/// (their overlap no more than a skin of the tolerance round the section).
pub(super) fn holds_none(section: &Section, heights: &[f64], axis: Axis, cx: &Context, tol: f64) -> bool {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let rings = section_rings(section);
    let perimeter: f64 = rings
        .iter()
        .map(|r| (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum::<f64>())
        .sum();
    heights.iter().all(|&h| {
        let Some(mesh) = mesh_section_less_bands(cx, axis, h) else { return false };
        let both: Vec<Vec<Vec<P2>>> = rings.overlay(&*mesh, OverlayRule::Intersect, FillRule::EvenOdd);
        let area: f64 = both
            .iter()
            .map(|shape| shape.iter().enumerate().map(|(k, r)| if k == 0 { area2(r).abs() } else { -area2(r).abs() }).sum::<f64>() / 2.0)
            .sum();
        area <= 2.0 * tol * perimeter
    })
}

/// Whether every facet lies on the boundary of one of the cuts, on the box's face or on an
/// outline's face (its corners, the middles of its sides and its centre each on one). A facet of
/// the piece may run on out of the removal volume into a face the outlines bound (a recess's floor
/// triangulated in long fans into the face beyond): there the outlines hold nothing just in front
/// of it and material just behind it.
pub(super) fn bounds(facets: &[&Facet], cuts: &[&Cut], size: Vec3, tol: f64, material: &dyn Fn(Vec3) -> bool) -> bool {
    let on_outline = |p: Vec3, n: Vec3| {
        let at = |s: f64| [0, 1, 2].map(|i| p[i] + s * 2.0 * tol * n[i]);
        !material(at(1.0)) && material(at(-1.0))
    };
    facets.iter().all(|(t, n)| {
        let mid = |a: Vec3, b: Vec3| [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
        let centre = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        [t[0], t[1], t[2], mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0]), centre]
            .iter()
            .all(|p| cuts.iter().any(|c| on_cut(c, &[*p], *n, tol)) || on_box(*p, *n, size, tol) || on_outline(*p, *n))
    })
}

/// Whether the point `p` of a facet facing `n` lies on the box's face it faces.
pub(super) fn on_box(p: Vec3, n: Vec3, size: Vec3, tol: f64) -> bool {
    (0..3).any(|i| (n[i] <= -1.0 + PARALLEL && p[i].abs() <= tol) || (n[i] >= 1.0 - PARALLEL && (p[i] - size[i]).abs() <= tol))
}

/// Whether two rings trace the same outline: every corner of each within twice `tol` of the
/// other's sides.
pub(super) fn same_ring(a: &[P2], b: &[P2], tol: f64) -> bool {
    let near = |r: &[P2], p: P2| (0..r.len()).any(|i| segment_distance(p, r[i], r[(i + 1) % r.len()]) <= 2.0 * tol);
    a.iter().all(|&p| near(b, p)) && b.iter().all(|&p| near(a, p))
}

/// The removal volume's section at `h` along `axis` (in its frame) the piece's `walls` (in that
/// frame) bound: the outlines' intersection's section within the piece's `extent` less the
/// mesh's and less what the `known` cuts take there, the parts of it a wall's section lies on
/// the boundary of, each an outline with its islands (counter-clockwise), in a stable order.
/// `None` when the mesh's section does not close (an open or non-manifold mesh there).
#[allow(clippy::too_many_arguments)] // one section's inputs
pub(super) fn slab_shapes(
    (walls, floors): Bound,
    h: f64,
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<(Section, bool)>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let hull = hull_section(cx.rings, axis, h, size);
    let mesh = mesh_section_less_bands(cx, axis, h)?;
    let (lo, hi) = extent;
    let near = vec![vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]]];
    let hull: Vec<Vec<Vec<P2>>> = hull.overlay(&near, OverlayRule::Intersect, FillRule::EvenOdd);
    let mut removed = hull.overlay(&*mesh, OverlayRule::Difference, FillRule::EvenOdd);
    for cut in known {
        let rings: Vec<Vec<P2>> = std::iter::once(cut.outline.clone()).chain(cut.islands.iter().cloned()).collect();
        let taken = prism_section(cut.axis, &rings, Some((cut.from, cut.to)), axis, h, size);
        if !taken.is_empty() {
            removed = removed.overlay(&taken, OverlayRule::Difference, FillRule::EvenOdd);
        }
    }
    // Each wall's section, as a point half way along it.
    let marks: Vec<P2> =
        walls.iter().filter_map(|(t, _)| section(t, h).map(|[a, c]| [f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1])])).collect();
    let on = |ring: &[P2], p: P2| (0..ring.len()).any(|i| segment_distance(p, ring[i], ring[(i + 1) % ring.len()]) <= 2.0 * tol);
    let thick = |r: &[P2]| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    };
    // Corners back on the mesh's nearest corner within reach (see [`CORNER_REACH`]).
    let corners: Vec<P2> = mesh.iter().flatten().copied().collect();
    let grid = CORNER_REACH * tol;
    let mut cells: std::collections::HashMap<Cell, Vec<P2>> = std::collections::HashMap::new();
    for &p in &corners {
        cells.entry(((p[0] / grid).floor() as i64, (p[1] / grid).floor() as i64)).or_default().push(p);
    }
    let hull_sides: Vec<(P2, P2)> = hull.iter().flatten().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).collect();
    let restore = |p: P2| -> P2 {
        // Only a corner where the mesh's wall leaves the outlines' side.
        if !hull_sides.iter().any(|&(a, c)| segment_distance(p, a, c) <= tol) {
            return p;
        }
        let (i, j) = ((p[0] / grid).floor() as i64, (p[1] / grid).floor() as i64);
        let d = |q: &P2| (q[0] - p[0]).hypot(q[1] - p[1]);
        (i - 1..=i + 1)
            .flat_map(|x| (j - 1..=j + 1).map(move |y| (x, y)))
            .filter_map(|c| cells.get(&c))
            .flatten()
            .filter(|q| d(q) <= grid)
            .min_by(|a, b| d(a).total_cmp(&d(b)))
            .copied()
            .unwrap_or(p)
    };
    let snap = |r: Vec<P2>| -> Vec<P2> {
        let mut r: Vec<P2> = r.into_iter().map(&restore).collect();
        r.dedup();
        while r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        silhouette::drop_collinear(&r, tol).into_iter().map(|p| p.map(snap_mm)).collect()
    };
    let mut out: Vec<(Section, bool)> = Vec::new();
    for shape in removed {
        // A floor or ceiling of the slab inside the outline (out of its islands) is one of its
        // ends: the shape is the removal volume over it.
        let over = |p: P2| inside_ring(&shape[0], p) && !shape[1..].iter().any(|r| inside_ring(r, p));
        let hit = marks.iter().any(|m| shape.iter().any(|r| on(r, *m))) || floors.iter().any(|&p| over(p));
        let mut rings = shape.into_iter();
        let Some(outline) = rings.next() else { continue };
        if !thick(&outline) {
            continue;
        }
        let mut outline = snap(outline);
        if area2(&outline) < 0.0 {
            outline.reverse();
        }
        let islands = rings
            .filter(|r| thick(r))
            .map(|r| {
                let mut r = snap(r);
                if area2(&r) < 0.0 {
                    r.reverse();
                }
                r
            })
            .filter(|r| r.len() >= 3)
            .collect();
        if outline.len() >= 3 {
            out.push(((outline, islands), hit));
        }
    }
    out.sort_by(|x, y| corner(&x.0.0).total_cmp(&corner(&y.0.0)));
    Some(out)
}

/// The removal volume's section a slab's walls or ends bound (see [`slab_shapes`]).
#[allow(clippy::too_many_arguments)] // one section's inputs
pub(super) fn slab_rings(
    bound: Bound,
    h: f64,
    axis: Axis,
    size: Vec3,
    tol: f64,
    cx: &Context,
    known: &[Cut],
    extent: ([f64; 2], [f64; 2]),
) -> Option<Vec<Section>> {
    Some(slab_shapes(bound, h, axis, size, tol, cx, known, extent)?.into_iter().filter(|(_, hit)| *hit).map(|(s, _)| s).collect())
}

/// A point inside the section (out of its islands): just inside one of its outline's sides.
pub(super) fn inner_point(section: &Section, tol: f64) -> Option<P2> {
    let (outline, islands) = section;
    let k = outline.len();
    let mut sides: Vec<usize> = (0..k).collect();
    let len = |i: usize| (outline[(i + 1) % k][0] - outline[i][0]).hypot(outline[(i + 1) % k][1] - outline[i][1]);
    sides.sort_by(|&i, &j| len(j).total_cmp(&len(i)));
    sides.into_iter().take(8).find_map(|i| {
        let (a, c) = (outline[i], outline[(i + 1) % k]);
        let l = len(i);
        if l <= 4.0 * tol {
            return None;
        }
        // Left of a counter-clockwise ring's side is inside.
        let step = 2.0 * tol / l;
        let p = [f64::midpoint(a[0], c[0]) - (c[1] - a[1]) * step, f64::midpoint(a[1], c[1]) + (c[0] - a[0]) * step];
        (inside_ring(outline, p) && !islands.iter().any(|r| inside_ring(r, p))).then_some(p)
    })
}

/// Whether two sections overlap in more than a skin of the tolerance.
pub(super) fn sections_meet(a: &Section, b: &Section, tol: f64) -> bool {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let both: Vec<Vec<Vec<P2>>> = section_rings(a).overlay(&section_rings(b), OverlayRule::Intersect, FillRule::EvenOdd);
    both.iter().filter_map(|shape| shape.first()).any(|r| {
        let perimeter: f64 = (0..r.len()).map(|i| (r[(i + 1) % r.len()][0] - r[i][0]).hypot(r[(i + 1) % r.len()][1] - r[i][1])).sum();
        r.len() >= 3 && area2(r).abs() > 10.0 * tol * perimeter
    })
}

/// The walls (all parallel to `axis`, no ends) as a cut whose ends lie on other features' faces
/// or the box's: a corner clipped off part of the height, or a slot through a boss. The cut spans
/// the walls' whole range along the axis; where a wall stops short of it (its edge runs along a
/// slanted or curved face of the outlines, as a slot through a rounded top), the outlines hold
/// no material just inside the wall beyond it (`material`), so cutting on takes nothing. Seen
/// along the axis, the walls trace one closed outline, or one open run (the material on its
/// right) whose ends lie on one of the `rings` of an extrusion along the same axis, closed along
/// it (a slot between a hook's prong and its arm, open where the outline ends), or else on the
/// box's sides, closed along them counter-clockwise round the box.
pub(super) fn open_cut(
    walls: &[&Facet],
    axis: Axis,
    size: Vec3,
    tol: f64,
    material: &dyn Fn(Vec3) -> bool,
    rings: &[&[P2]],
) -> Option<Cut> {
    let b = axis.index();
    let along = walls.iter().flat_map(|(t, _)| t.iter().map(|p| p[b]));
    let from = along.clone().fold(f64::INFINITY, f64::min);
    let to = along.fold(f64::NEG_INFINITY, f64::max);
    if walls.is_empty() || to - from <= tol || !walls.iter().all(|w| short_wall_clear(w, walls, axis, from, to, tol, material)) {
        return None;
    }
    // Each wall's side seen along the axis, the material on its right (the normal on its left).
    let mut sides: Vec<(P2, P2)> = Vec::new();
    for (t, n) in walls {
        let q = t.map(|p| axis.rotate(p));
        let m = axis.rotate(*n);
        let flat: Vec<P2> = q.iter().map(|p| [p[0], p[1]]).collect();
        // The facet's two most distant corners seen along the axis.
        let (mut a, mut c, mut far) = (flat[0], flat[1], -1.0);
        for i in 0..3 {
            for j in i + 1..3 {
                let d = (flat[i][0] - flat[j][0]).hypot(flat[i][1] - flat[j][1]);
                if d > far {
                    (a, c, far) = (flat[i], flat[j], d);
                }
            }
        }
        if far <= tol {
            continue;
        }
        if -(c[1] - a[1]) * m[0] + (c[0] - a[0]) * m[1] < 0.0 {
            std::mem::swap(&mut a, &mut c);
        }
        if !sides.iter().any(|&(p, q)| (p[0] - a[0]).hypot(p[1] - a[1]) <= tol && (q[0] - c[0]).hypot(q[1] - c[1]) <= tol) {
            sides.push((a, c));
        }
    }
    // Every side shorter than the tolerance seen along the axis: no wall to read.
    if sides.is_empty() {
        return None;
    }
    let close = |p: P2, q: P2| (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    // The sides chained end to start into one run.
    let start = (0..sides.len()).find(|&i| !sides.iter().any(|s| close(s.1, sides[i].0))).unwrap_or(0);
    let mut used = vec![false; sides.len()];
    used[start] = true;
    let mut run = vec![sides[start].0, sides[start].1];
    while let Some(k) = (0..sides.len()).find(|&k| !used[k] && close(sides[k].0, run[run.len() - 1])) {
        used[k] = true;
        run.push(sides[k].1);
    }
    if used.iter().any(|u| !u) {
        return None;
    }
    let closed = close(run[0], run[run.len() - 1]);
    let on_ring = if closed { None } else { rings.iter().find_map(|r| along_ring(r, run[run.len() - 1], run[0], tol)) };
    if closed {
        run.pop();
    } else if let Some(back) = on_ring {
        run.extend(back);
    } else {
        // Closed counter-clockwise along the box's sides, from the run's end to its start.
        let corners = [[0.0, 0.0, 0.0], size].map(|p| axis.rotate(p));
        let lo = [corners[0][0].min(corners[1][0]), corners[0][1].min(corners[1][1])];
        let hi = [corners[0][0].max(corners[1][0]), corners[0][1].max(corners[1][1])];
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        let at = |p: P2| -> Option<f64> {
            if (p[1] - lo[1]).abs() <= tol {
                Some(p[0] - lo[0])
            } else if (p[0] - hi[0]).abs() <= tol {
                Some(w + p[1] - lo[1])
            } else if (p[1] - hi[1]).abs() <= tol {
                Some(w + h + hi[0] - p[0])
            } else if (p[0] - lo[0]).abs() <= tol {
                Some(2.0 * w + h + hi[1] - p[1])
            } else {
                None
            }
        };
        let (end, begin) = (at(run[run.len() - 1])?, at(run[0])?);
        let perimeter = 2.0 * (w + h);
        let span = (begin - end).rem_euclid(perimeter);
        let box_corners = [(w, [hi[0], lo[1]]), (w + h, hi), (2.0 * w + h, [lo[0], hi[1]]), (perimeter, lo)];
        let mut passed: Vec<(f64, P2)> = box_corners
            .iter()
            .flat_map(|&(t, p)| [(t - end).rem_euclid(perimeter), (t - end).rem_euclid(perimeter) + perimeter].map(|d| (d, p)))
            .filter(|&(d, _)| d > tol && d < span - tol)
            .collect();
        passed.sort_by(|x, y| x.0.total_cmp(&y.0));
        run.extend(passed.into_iter().map(|(_, p)| p));
    }
    let outline: Vec<P2> = silhouette::drop_collinear(&run, tol).into_iter().map(|p| p.map(snap_mm)).collect();
    // At least ten tolerances wide on average: a wall leaning off the axis by a hair (a sheared
    // wall) leaves only a sliver, which is no cut.
    let perimeter: f64 = (0..outline.len())
        .map(|i| (outline[(i + 1) % outline.len()][0] - outline[i][0]).hypot(outline[(i + 1) % outline.len()][1] - outline[i][1]))
        .sum();
    (outline.len() >= 3 && area2(&outline) > 10.0 * tol * perimeter).then(|| Cut {
        axis,
        outline,
        from: snap_mm(from),
        to: snap_mm(to),
        islands: Vec::new(),
    })
}

/// Whether the cut from `from` to `to` along `axis` takes nothing beside the wall `w` that the
/// walls do not bound: at heights through the span, just inside the wall's middle (along its
/// normal, into the cut), either a wall there covers the height or the outlines hold no material.
pub(super) fn short_wall_clear(
    w: &Facet,
    walls: &[&Facet],
    axis: Axis,
    from: f64,
    to: f64,
    tol: f64,
    material: &dyn Fn(Vec3) -> bool,
) -> bool {
    let b = axis.index();
    let (t, n) = w;
    if t.iter().all(|p| (p[b] - from).abs() <= tol || (p[b] - to).abs() <= tol) {
        return true;
    }
    let mid = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let flat = |p: Vec3| {
        let q = axis.rotate(p);
        [q[0], q[1]]
    };
    let m = flat(mid);
    // The walls through the wall's middle seen along the axis, with their spans.
    let spans: Vec<(f64, f64)> = walls
        .iter()
        .filter(|(s, _)| {
            let q = s.map(flat);
            (0..3).any(|i| segment_distance(m, q[i], q[(i + 1) % 3]) <= tol)
        })
        .map(|(s, _)| (s.iter().map(|p| p[b]).fold(f64::INFINITY, f64::min), s.iter().map(|p| p[b]).fold(f64::NEG_INFINITY, f64::max)))
        .collect();
    (0..WALL_SAMPLES).all(|i| {
        let h = from + (to - from) * (i as f64 + 0.5) / WALL_SAMPLES as f64;
        if spans.iter().any(|&(lo, hi)| h >= lo - tol && h <= hi + tol) {
            return true;
        }
        let mut p = mid;
        p[b] = h;
        !material([0, 1, 2].map(|k| p[k] + 10.0 * tol * n[k]))
    })
}

/// The corners of the ring `ring` (counter-clockwise) passed walking it forwards from the point
/// `end` to the point `begin`, both on its sides (within `tol`); `None` when either is off it.
pub(super) fn along_ring(ring: &[P2], end: P2, begin: P2, tol: f64) -> Option<Vec<P2>> {
    let n = ring.len();
    let place = |p: P2| -> Option<(usize, f64)> {
        (0..n).find_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            (segment_distance(p, a, b) <= tol).then(|| (i, (p[0] - a[0]).hypot(p[1] - a[1])))
        })
    };
    let ((i, s), (j, t)) = (place(end)?, place(begin)?);
    let mut out = Vec::new();
    // On one side, `begin` ahead of `end`: no corner passed.
    if i == j && t >= s {
        return Some(out);
    }
    let mut k = (i + 1) % n;
    for _ in 0..n {
        out.push(ring[k]);
        if k == j {
            return Some(out);
        }
        k = (k + 1) % n;
    }
    None
}

/// The wedges between parts of a floor that meet at a corner (or one part that runs round to meet
/// itself there): where a boundary side runs into such a corner and another runs out of it,
/// turning left, the triangle they span (counter-clockwise), when `empty` holds for it.
pub(super) fn bridges(tris: &[[P2; 3]], tol: f64, empty: &dyn Fn(&[P2; 3]) -> bool) -> Vec<[P2; 3]> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut sides: std::collections::HashMap<(Cell, Cell), (P2, P2)> = std::collections::HashMap::new();
    for t in tris {
        // Counter-clockwise, as the silhouette takes them.
        let t = if area2(t) >= 0.0 { *t } else { [t[0], t[2], t[1]] };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if sides.remove(&(key(b), key(a))).is_none() {
                sides.insert((key(a), key(b)), (a, b));
            }
        }
    }
    let mut into: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    let mut out_of: std::collections::BTreeMap<Cell, Vec<P2>> = std::collections::BTreeMap::new();
    for &(a, b) in sides.values() {
        into.entry(key(b)).or_default().push(a);
        out_of.entry(key(a)).or_default().push(b);
    }
    let mut wedges = Vec::new();
    for (v, from_all) in &into {
        let Some(to_all) = out_of.get(v).filter(|t| from_all.len() >= 2 && t.len() >= 2) else { continue };
        let v = [v.0 as f64 * tol, v.1 as f64 * tol];
        for &from in from_all {
            for &to in to_all {
                let turn = (from[0] - v[0]) * (to[1] - v[1]) - (from[1] - v[1]) * (to[0] - v[0]);
                if turn > 0.0 && empty(&[v, from, to]) {
                    wedges.push([v, from, to]);
                }
            }
        }
    }
    wedges.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]).then(a[0][1].total_cmp(&b[0][1])).then(a[1][0].total_cmp(&b[1][0])));
    wedges
}

/// The counter-clockwise ring grown outwards by `d`: each corner moved along the bisector of its
/// sides' outward normals, as far as keeps both sides `d` further out.
pub(super) fn grown(ring: &[P2], d: f64) -> Vec<P2> {
    let k = ring.len();
    let normal = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % k]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(f64::MIN_POSITIVE);
        [(b[1] - a[1]) / len, -(b[0] - a[0]) / len]
    };
    (0..k)
        .map(|i| {
            let (m, n) = (normal((i + k - 1) % k), normal(i));
            let s = [m[0] + n[0], m[1] + n[1]];
            let cos = (s[0] * n[0] + s[1] * n[1]).max(0.1);
            [ring[i][0] + s[0] * d / cos, ring[i][1] + s[1] * d / cos]
        })
        .collect()
}

/// The triangles grouped into parts that share sides (both corners within `tol`, on a grid of
/// that size): parts that meet only at a corner stay apart.
pub(super) fn edge_parts(tris: &[[P2; 3]], tol: f64) -> Vec<Vec<[P2; 3]>> {
    let key = |p: P2| ((p[0] / tol).round() as i64, (p[1] / tol).round() as i64);
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    let mut by_side: std::collections::HashMap<(Cell, Cell), usize> = std::collections::HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, c) = (key(t[k]), key(t[(k + 1) % 3]));
            let side = if a <= c { (a, c) } else { (c, a) };
            if let Some(&j) = by_side.get(&side) {
                let (ra, rb) = (root(&mut parent, i), root(&mut parent, j));
                parent[ra] = rb;
            } else {
                by_side.insert(side, i);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<[P2; 3]>> = std::collections::BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(*t);
    }
    groups.into_values().collect()
}

/// Whether every corner of `q` (in an axis's frame) lies on a side of `ring`.
pub(super) fn on_ring(ring: &[P2], q: &[Vec3; 3], tol: f64) -> bool {
    let k = ring.len();
    q.iter().all(|p| (0..k).any(|i| segment_distance([p[0], p[1]], ring[i], ring[(i + 1) % k]) <= tol))
}

/// Whether the facet's `points` (its normal `n`) lie on the cut's boundary: on an end facing into
/// it, or on a side of its outline facing into it, within its span.
pub(crate) fn on_cut(cut: &Cut, points: &[Vec3], n: Vec3, tol: f64) -> bool {
    let m = cut.axis.rotate(n);
    let q: Vec<Vec3> = points.iter().map(|p| cut.axis.rotate(*p)).collect();
    let end = |at: f64| q.iter().all(|p| (p[2] - at).abs() <= tol && inside_or_on(&cut.outline, [p[0], p[1]], tol));
    if m[2] >= 1.0 - PARALLEL {
        return end(cut.from);
    }
    if m[2] <= -1.0 + PARALLEL {
        return end(cut.to);
    }
    if m[2].abs() > PARALLEL || q.iter().any(|p| p[2] < cut.from - tol || p[2] > cut.to + tol) {
        return false;
    }
    // The material lies outside the cut and inside its islands: the facet faces into the cut, to
    // the left of the outline's sides and the right of an island's.
    let on_side = |ring: &[P2], left: f64| {
        let k = ring.len();
        (0..k).any(|i| {
            let (a, c) = (ring[i], ring[(i + 1) % k]);
            let d = [c[0] - a[0], c[1] - a[1]];
            let len = d[0].hypot(d[1]);
            let into = [-left * d[1] / len, left * d[0] / len];
            // Within twice the tolerance: the loop dropped the corners within it of its sides one
            // by one, so a run of them may stray a little further. That turns a short side (a
            // spline's tooth) by up to the angle twice the tolerance makes over its length.
            let cos = SIDE_COS.min((2.0 * tol / len).atan().cos());
            into[0] * m[0] + into[1] * m[1] >= cos && q.iter().all(|p| segment_distance([p[0], p[1]], a, c) <= 2.0 * tol)
        })
    };
    on_side(&cut.outline, 1.0) || cut.islands.iter().any(|r| on_side(r, -1.0))
}

/// Whether `p` lies inside the ring or within `tol` of its sides.
pub(super) fn inside_or_on(ring: &[P2], p: P2, tol: f64) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if segment_distance(p, a, b) <= tol {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}
