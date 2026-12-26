use super::super::PARALLEL;
use super::{Context, Facet, LEVEL_GAP, MAX_CELLS, cut_along, piece_volume, slabs};
use crate::mesh::Vec3;
use crate::recognize::{Axis, Cut};

/// The piece split into cells by planes at its own face levels along the axis with the most of
/// them (the levels of every corner along the axis, thinned like the slabs'): each facet joins the
/// cell its centroid along the axis falls into, so a wall spanning several cells is read in each.
/// `None` when no axis gives between 2 and [`MAX_CELLS`] cells or fewer than two cells are filled —
/// then the piece is no decomposition worth reading back.
/// The fragments of a split piece, each with its cell, the cells' level spans, and the split axis.
pub(super) type Split = (usize, Vec<Facet>, Vec<usize>, Vec<(f64, f64)>);

/// The piece split into cells by planes at its own face levels along the axis with the coarsest
/// split (the levels of the end facets' corners along the axis, thinned like the slabs'). Every
/// facet is clipped at the split planes (see [`clip_at_plane`]), so a wall spanning several
/// cells is read in each of them, trimmed to the cell's interval; each fragment joins the cell its
/// centroid falls into. Returns the fragments, each fragment's cell, and the cells' level spans.
/// `None` when no axis gives between 2 and [`MAX_CELLS`] cells or fewer than two cells are filled.
pub(super) fn split_cells(facets: &[&Facet], tol: f64) -> Option<Split> {
    // The piece's own face planes along the axis: the corners of the facets facing along it.
    let levels_of = |b: usize| {
        let mut lv: Vec<f64> =
            facets.iter().filter(|(_, n)| n[b].abs() >= 1.0 - PARALLEL).flat_map(|(t, _)| t.iter().map(|p| p[b])).collect();
        lv.sort_by(f64::total_cmp);
        lv.dedup_by(|x, y| *x - *y <= LEVEL_GAP * tol);
        lv
    };
    let mut best: Option<(usize, Vec<f64>, usize)> = None;
    for axis in Axis::ALL {
        let lv = levels_of(axis.index());
        let cells = lv.len().saturating_sub(1);
        // The coarsest split wins: the piece's own face planes, not the tessellation's rows.
        if (2..=MAX_CELLS).contains(&cells) && best.as_ref().is_none_or(|&(_, _, n)| cells < n) {
            best = Some((axis.index(), lv, cells));
        }
    }
    let (b, levels, _) = best?;
    // Clip every facet at the split planes; the fragments keep the facet's normal.
    let mut frags: Vec<Facet> = Vec::new();
    for (t, n) in facets {
        let mut side = vec![*t];
        for &level in &levels[1..levels.len() - 1] {
            let mut next = Vec::new();
            for tri in side {
                next.extend(clip_at_plane(tri, b, level));
            }
            side = next;
        }
        frags.extend(side.into_iter().map(|t| (t, *n)));
    }
    let bounds: Vec<(f64, f64)> = levels.windows(2).map(|w| (w[0], w[1])).collect();
    let mut cell_of = Vec::with_capacity(frags.len());
    let mut filled = vec![false; bounds.len()];
    for f in &frags {
        let mid = f.0.iter().map(|p| p[b]).sum::<f64>() / 3.0;
        // A fragment lying in one split plane joins the cell on its normal's side; any other
        // joins the cell whose level span holds its centroid, clamped to the first/last cell.
        let on_plane = levels.iter().position(|&l| f.0.iter().all(|p| (p[b] - l).abs() <= 1e-9));
        let mut k = bounds.len() - 1;
        if let Some(at) = on_plane {
            k = if f.1[b] >= 0.0 { at.min(bounds.len() - 1) } else { at.saturating_sub(1) };
        } else {
            for (w, span) in bounds.iter().enumerate() {
                if mid < span.1 {
                    k = w;
                    break;
                }
            }
        }
        filled[k] = true;
        cell_of.push(k);
    }
    (filled.iter().filter(|&&f| f).count() >= 2).then_some((b, frags, cell_of, bounds))
}

/// Clip the triangle at the plane `p[b] = level`: the part on each side as triangles (a crossing
/// triangle becomes a triangle and a quad, fanned from the polygon's first corner).
pub(super) fn clip_at_plane(tri: [Vec3; 3], b: usize, level: f64) -> Vec<[Vec3; 3]> {
    let eps = 1e-9;
    let d = [tri[0][b] - level, tri[1][b] - level, tri[2][b] - level];
    // Vertices on the plane join both sides' polygons, so a triangle ending at the plane keeps
    // its boundary vertex in each fragment; a triangle lying wholly in the plane is emitted once.
    let coplanar = d.iter().all(|x| x.abs() <= eps);
    let side = |keep_pos: bool| -> Vec<Vec3> {
        let mut poly = Vec::with_capacity(4);
        for i in 0..3 {
            let (a, da) = (tri[i], d[i]);
            let (c, dc) = (tri[(i + 1) % 3], d[(i + 1) % 3]);
            let keep = |x: f64| if keep_pos { x >= -eps } else { x <= eps };
            if keep(da) {
                poly.push(a);
            }
            if (da > eps && dc < -eps) || (da < -eps && dc > eps) {
                let t = da / (da - dc);
                poly.push([a[0] + t * (c[0] - a[0]), a[1] + t * (c[1] - a[1]), a[2] + t * (c[2] - a[2])]);
            }
        }
        poly
    };
    let mut out = Vec::new();
    let sides = if coplanar { 1 } else { 2 };
    for keep_pos in [true, false].into_iter().take(sides) {
        let poly = side(keep_pos);
        if poly.len() < 3 {
            continue;
        }
        // Fan from the first corner; drop zero-area slivers left on the plane.
        for k in 1..poly.len() - 1 {
            let t = [poly[0], poly[k], poly[k + 1]];
            let area2 = crate::mesh::length(crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0])));
            if area2 > eps {
                out.push(t);
            }
        }
    }
    out
}

/// One cell of a split piece, as cuts along an axis or in slabs (against `known`), or as a curved
/// removal volume (spherical) — `None` when the cell is none of those.
/// A cell's level span along the split axis `b`.
#[derive(Clone, Copy)]
pub(super) struct Span {
    b: usize,
    lo: f64,
    hi: f64,
}

pub(super) fn explain_cell(
    cell: &[&Facet],
    known: &[Cut],
    size: Vec3,
    tol: f64,
    cx: &Context,
    span: Span,
) -> Option<(Vec<Cut>, Option<crate::recognize::CurvedCut>)> {
    let Span { b, lo, hi } = span;
    let best_cut = [Axis::X, Axis::Y, Axis::Z].into_iter().filter_map(|axis| cut_along(cell, axis, size, tol, cx)).fold(
        None,
        |best: Option<Vec<Cut>>, cut| {
            if best.as_ref().is_none_or(|b| cut[0].to - cut[0].from > b[0].to - b[0].from + tol) { Some(cut) } else { best }
        },
    );
    if let Some(found) = best_cut {
        return Some((found, None));
    }
    let best_slab = [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .filter(|_| crate::ablation::on(crate::ablation::Mechanism::Slabs))
        .filter_map(|axis| slabs(cell, axis, size, tol, cx, known))
        .fold(None, |best: Option<Vec<Cut>>, cut| if best.as_ref().is_none_or(|b| cut.len() < b.len()) { Some(cut) } else { best });
    if let Some(found) = best_slab {
        return Some((found, None));
    }
    let piece: Vec<Facet> = cell.iter().map(|f| **f).collect();
    if crate::ablation::on(crate::ablation::Mechanism::CurvedCuts)
        && let Some(k @ crate::kinematic::KinematicSurface::Spherical { centre, radius, .. }) =
            crate::kinematic::classify_kinematic(&piece, tol)
        && piece_volume(&piece).is_some()
    {
        // A sphere cut removes the whole ball, so the cell is only explained when the ball lies
        // within the cell's level span, or when the out-of-span part of the ball is proven to
        // remove no additional material (sampled against the part's material predicate): a ball
        // crossing into the neighbouring cell would remove its material too.
        let within = centre[b] - radius >= lo - tol && centre[b] + radius <= hi + tol;
        if within || !ball_span_has_material(centre, radius, b, lo, hi, tol, cx) {
            // The removed volume is the ball's part within the cell's span (the rest is proven
            // to hold no material): an analytic spherical segment, exact under tessellation.
            let vol = spherical_slab_volume(centre, radius, b, lo, hi);
            return Some((Vec::new(), Some(crate::recognize::CurvedCut { surface: k, volume: vol })));
        }
    }
    None
}

/// The volume of the ball `centre`/`radius` within `[lo, hi]` along axis `b`: the closed-form
/// spherical segment between the two planes.
pub(super) fn spherical_slab_volume(centre: Vec3, radius: f64, b: usize, lo: f64, hi: f64) -> f64 {
    let z0 = (lo - centre[b]).clamp(-radius, radius);
    let z1 = (hi - centre[b]).clamp(-radius, radius);
    if z1 <= z0 {
        return 0.0;
    }
    // V = pi * integral of (r^2 - z^2) dz from z0 to z1
    let f = |z: f64| z * radius * radius - z * z * z / 3.0;
    std::f64::consts::PI * (f(z1) - f(z0))
}

/// Whether the part's material meets the ball's portion outside `[lo, hi]` along axis `b`,
/// sampled on a grid over the ball's bounding box: if any sample is material, the sphere cut
/// would remove it.
pub(super) fn ball_span_has_material(centre: Vec3, radius: f64, b: usize, lo: f64, hi: f64, tol: f64, cx: &Context) -> bool {
    let step = (2.0 * radius / 12.0).max(tol);
    let n = (2.0 * radius / step).ceil() as i64 + 1;
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let p = [centre[0] - radius + i as f64 * step, centre[1] - radius + j as f64 * step, centre[2] - radius + k as f64 * step];
                if crate::mesh::length(crate::mesh::sub(p, centre)) > radius {
                    continue;
                }
                if (p[b] < lo - tol || p[b] > hi + tol) && (cx.material)(p) {
                    return true;
                }
            }
        }
    }
    false
}

/// A mixed rest piece split into cells at its own face planes (see [`split_cells`]), each cell
/// read on its own — a straight cut, slabs, or a curved removal volume — and all of them
/// accepted: returns the cells' cuts and curved cuts, or `None` when any cell is unexplained or
/// its cuts leave the cell's level span.
pub(super) fn split_explain(
    facets: &[&Facet],
    size: Vec3,
    tol: f64,
    cx: &Context,
    known_cuts: &[Cut],
) -> Option<(Vec<Cut>, Vec<crate::recognize::CurvedCut>)> {
    let (b, frags, cell_of, bounds) = split_cells(facets, tol)?;
    let mut cells: Vec<Vec<&Facet>> = vec![Vec::new(); bounds.len()];
    for (i, f) in frags.iter().enumerate() {
        cells[cell_of[i]].push(f);
    }
    let mut known = known_cuts.to_vec();
    let mut cell_cuts: Vec<Cut> = Vec::new();
    let mut cell_curved: Vec<crate::recognize::CurvedCut> = Vec::new();
    for (cell, &(lo, hi)) in cells.iter().zip(&bounds) {
        let (found, curved_cut) = explain_cell(cell, &known, size, tol, cx, Span { b, lo, hi })?;
        // The cell's cuts must stay within its level span along the split axis: directly when
        // the cut runs along it, through its outline's world extent when not.
        let in_span = |c: &Cut| {
            if c.axis.index() == b {
                c.from >= lo - tol && c.to <= hi + tol
            } else {
                let (mut a, mut z) = (f64::INFINITY, f64::NEG_INFINITY);
                for p in &c.outline {
                    let x = c.axis.rotate([p[0], p[1], 0.0])[b];
                    a = a.min(x);
                    z = z.max(x);
                }
                a >= lo - tol && z <= hi + tol
            }
        };
        if found.iter().any(|c| !in_span(c)) {
            return None;
        }
        known.extend(found.iter().cloned());
        cell_cuts.extend(found);
        cell_curved.extend(curved_cut);
    }
    Some((cell_cuts, cell_curved))
}
