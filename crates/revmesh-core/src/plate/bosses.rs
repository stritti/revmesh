//! What stands on the top face: round bosses and rectangular pads, stripped off so the plate
//! below can be recognised.

use super::geometry::{boundary_loops, sagitta, signed_area};
use super::holes::{axis_rectangle, drop_collinear, round_hole};
use super::{CHORD_FACET_SPAN, P2, tolerance};
use crate::mesh::{Mesh, Vec3, cross, length, snap_mm, snap_round, sub};
use crate::reason::Reason;
use crate::recognize::{SideBossSpec, Wall};

use super::holes::Footprint;
/// A round boss as found, in the file's coordinates: its axis, radius, the height of its top,
/// its footprint loop in the plate's top face as meshed, and that loop without the corners an
/// exporter may have added on its facets (the chords its wall follows).
pub(super) struct FoundBoss {
    pub(super) foot: Footprint,
    pub(super) top: f64,
    /// The radius of the round at its foot, 0 without one, and the cylinder's radius above it
    /// (the footprint's, by the round's radius less where the round's first, nearly flat
    /// facets lie in the top face).
    pub(super) fillet: f64,
    pub(super) wall_r: f64,
    pub(super) footprint: Vec<P2>,
    pub(super) ring: Vec<P2>,
    /// What its wall is, once checked.
    pub(super) shape: Shape,
}

/// A round boss's wall: straight up from its footprint, rounded into the face at its foot,
/// tapering to a narrower top, or chamfered at its top edge (`w` in, `h` down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    Straight,
    Fillet,
    Draft,
    Chamfer { w: f64, h: f64 },
}

pub(super) const NO_BOSS: Reason = Reason::new("reason.boss.unknown");

/// The plate under round bosses: the mesh without what stands on its top face, that face closed
/// over each boss's footprint, the bosses, and the face's height the stripping ran at. The top
/// face is a flat face facing up, below the highest; each such face is tried, the largest first
/// (a boss's top may be larger than what is left of the plate's). `Ok(None)`: nothing stands on
/// round footprints in any of them.
pub(super) fn strip_bosses(mesh: &Mesh) -> Result<Option<(Mesh, Vec<FoundBoss>, f64)>, Reason> {
    let Some(bounds) = mesh.bounds() else { return Ok(None) };
    let size = bounds.size();
    let tol = tolerance(size[0].max(size[1]).max(size[2]));
    let mut levels: Vec<(f64, f64)> = Vec::new();
    for t in &mesh.triangles {
        let (len, nz) = facing(t);
        if let (true, Some(z)) = (nz > 0.5, level(t, tol)) {
            match levels.iter_mut().find(|(at, _)| (at - z).abs() <= tol) {
                Some((_, area)) => *area += len / 2.0,
                None => levels.push((z, len / 2.0)),
            }
        }
    }
    levels.retain(|(z, _)| *z < bounds.max[2] - tol);
    levels.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut refused = None;
    for (top_z, _) in levels {
        match strip_bosses_at(mesh, top_z, tol) {
            Ok(Some((plate, found, at))) => return Ok(Some((plate, found, at))),
            Ok(None) => {}
            Err(why) => refused = refused.or(Some(why)),
        }
    }
    refused.map_or(Ok(None), Err)
}

/// What stands on a side wall: the mesh with every side wall's straight round bosses stripped
/// (each wall closed over their footprints), and the bosses in the original frame. One wall
/// direction at a time is rotated to face up and stripped there ([`strip_bosses`]); only straight
/// round bosses count — a pad or a shaped boss on a side wall is not recognised yet, and that
/// wall is left alone then. `None` when no side wall has a boss.
pub(crate) fn strip_side_bosses(mesh: &Mesh) -> Option<(Mesh, Vec<SideBossSpec>)> {
    mesh.bounds()?;
    // Each wall's rotation to face up (+Z) and its inverse, as proper rotations (the mesh's
    // winding survives them).
    #[allow(clippy::type_complexity)] // wall, rotation, inverse rotation
    let walls: [(Wall, fn(Vec3) -> Vec3, fn(Vec3) -> Vec3); 4] = [
        (Wall::PosX, |p| [-p[2], p[1], p[0]], |p| [p[2], p[1], -p[0]]),
        (Wall::NegX, |p| [p[2], p[1], -p[0]], |p| [-p[2], p[1], p[0]]),
        (Wall::PosY, |p| [p[0], -p[2], p[1]], |p| [p[0], p[2], -p[1]]),
        (Wall::NegY, |p| [p[0], p[2], -p[1]], |p| [p[0], -p[2], p[1]]),
    ];
    // Borrowed until a wall actually has bosses stripped: a part without side bosses (most
    // parts) then never copies the mesh here, and the per-wall rotations are the only copies.
    let mut current = std::borrow::Cow::Borrowed(mesh);
    let mut out = Vec::new();
    for (wall, rot, unrot) in walls {
        let rotated = Mesh::new(current.triangles.iter().map(|t| t.map(rot)).collect());
        let Some((stripped, found, wall_at)) = strip_bosses(&rotated).ok().flatten() else { continue };
        if found.is_empty() || found.iter().any(|b| !matches!(b.foot, Footprint::Round { .. }) || b.shape != Shape::Straight) {
            continue;
        }
        // The output parameters snap, as the top bosses' do — but two bosses on the same wall must
        // stay separated: two Ø1.996 mm bosses 1.999 mm apart have a valid 0.003 mm gap, which
        // rounding both diameters to Ø2 removes.
        let fitted: Vec<f64> = found
            .iter()
            .map(|b| match b.foot {
                Footprint::Round { r, .. } => 2.0 * r,
                _ => 0.0,
            })
            .collect();
        let mut ds: Vec<f64> = fitted.iter().map(|&d| snap_round(d)).collect();
        let ats: Vec<[f64; 2]> = found
            .iter()
            .map(|b| match b.foot {
                Footprint::Round { centre, .. } => {
                    let p = unrot([centre[0], centre[1], wall_at]);
                    match wall {
                        Wall::PosX | Wall::NegX => [snap_mm(p[1]), snap_mm(p[2])],
                        Wall::PosY | Wall::NegY => [snap_mm(p[0]), snap_mm(p[2])],
                    }
                }
                _ => [0.0; 2],
            })
            .collect();
        for i in 0..found.len() {
            for j in (i + 1)..found.len() {
                let gap = (ats[i][0] - ats[j][0]).hypot(ats[i][1] - ats[j][1]);
                if gap < ds[i] / 2.0 + ds[j] / 2.0 {
                    ds[i] = fitted[i];
                    ds[j] = fitted[j];
                }
            }
        }
        for (k, b) in found.iter().enumerate() {
            if !matches!(b.foot, Footprint::Round { .. }) {
                continue;
            }
            out.push(SideBossSpec { wall, at: ats[k], d: ds[k], h: snap_round(b.top - wall_at) });
        }
        current = std::borrow::Cow::Owned(Mesh::new(stripped.triangles.iter().map(|t| t.map(unrot)).collect()));
    }
    // `out` non-empty means at least one wall was stripped, so `current` is already owned and
    // `into_owned` does not copy.
    (!out.is_empty()).then(|| (current.into_owned(), out))
}

/// More flat faces facing up at different heights than this, and a part is not looked at for
/// bores through bosses (each level is one pass over its facets).
const MAX_BORE_LEVELS: usize = 64;

/// A round hole right through the part that comes out of a flat face facing up — a boss's top,
/// or the plate's own top face: its circle and the height of the face it comes out of.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bore {
    pub(super) centre: P2,
    pub(super) r: f64,
    pub(super) top: f64,
}

/// The mesh with its round bores plugged, and the bores: each a round hole in the bottom face
/// whose wall runs straight up (within the facets' sagitta) to a round hole of the same circle
/// in a flat face facing up, its facets nothing but that wall. The wall's facets are dropped and
/// both holes closed by a fan from the centre over their corners as meshed, so the faces' loops
/// are joined edge for edge. `None` when the mesh has no such bore.
pub(super) fn plug_bores(mesh: &Mesh) -> Option<(Mesh, Vec<Bore>)> {
    let bounds = mesh.bounds()?;
    let size = bounds.size();
    let tol = tolerance(size[0].max(size[1]).max(size[2]));
    let (lo, flat) = (bounds.min[2], |p: &Vec3| [p[0], p[1]]);
    // The round holes in a face: its facets seen from above, counter-clockwise.
    let round_holes = |facets: &[[P2; 3]]| -> Vec<(Vec<P2>, P2, f64)> {
        boundary_loops(facets, tol)
            .map(|loops| {
                loops
                    .into_iter()
                    .filter(|l| signed_area(l) < 0.0)
                    .filter_map(|l| round_hole(&l, tol).ok().map(|(_, (c, r))| (l, c, r)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let at_level = |t: &crate::mesh::Triangle, z: f64| t.iter().all(|p| (p[2] - z).abs() <= tol);
    let bottom: Vec<[P2; 3]> =
        mesh.triangles.iter().filter(|t| facing(t).1 < -0.5 && at_level(t, lo)).map(|t| [flat(&t[0]), flat(&t[2]), flat(&t[1])]).collect();
    let mut below = round_holes(&bottom);
    if below.is_empty() {
        return None;
    }
    // The flat faces facing up, by height, in one pass over the mesh.
    let mut levels: Vec<(f64, Vec<[P2; 3]>)> = Vec::new();
    for t in &mesh.triangles {
        if facing(t).1 > 0.5
            && let Some(z) = level(t, tol)
            && z > lo + tol
        {
            let facet = t.map(|p| flat(&p));
            if let Some(k) = levels.iter().position(|(at, _)| (at - z).abs() <= tol) {
                levels[k].1.push(facet);
            } else if levels.len() < MAX_BORE_LEVELS {
                levels.push((z, vec![facet]));
            } else {
                // A part with this many levels is no plate with bosses.
                return None;
            }
        }
    }
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut dropped = vec![false; mesh.triangles.len()];
    let mut caps: Vec<crate::mesh::Triangle> = Vec::new();
    let mut bores = Vec::new();
    for (z, top) in levels {
        for (upper, centre, r) in round_holes(&top) {
            let Some(k) = below.iter().position(|(_, c, rb)| super::geometry::distance(*c, centre) <= tol && (rb - r).abs() <= tol) else {
                continue;
            };
            let (lower, _, _) = below.swap_remove(k);
            let ring = drop_collinear(&upper, tol);
            let on = |p: &Vec3| p[2] >= lo - tol && p[2] <= z + tol && super::walls::on_wall(flat(p), centre, r, &ring, tol);
            let wall: Vec<usize> = (0..mesh.triangles.len())
                .filter(|&i| !dropped[i] && facing(&mesh.triangles[i]).1.abs() < 0.5 && mesh.triangles[i].iter().all(on))
                .collect();
            if !tube_between(mesh, &wall, z, lo, upper.len() + lower.len(), tol) {
                continue;
            }
            for &i in &wall {
                dropped[i] = true;
            }
            // The top's hole runs clockwise: its fan, seen from above, the other way (facing up);
            // the bottom's runs clockwise seen from above too, and its fan faces down.
            let fan = |ring: &[P2], z: f64, up: bool, caps: &mut Vec<crate::mesh::Triangle>| {
                let n = ring.len();
                for i in 0..n {
                    let (p, q) = (ring[i], ring[(i + 1) % n]);
                    let (p, q) = ([p[0], p[1], z], [q[0], q[1], z]);
                    caps.push(if up { [[centre[0], centre[1], z], q, p] } else { [[centre[0], centre[1], z], p, q] });
                }
            };
            fan(&upper, z, true, &mut caps);
            fan(&lower, lo, false, &mut caps);
            bores.push(Bore { centre, r, top: z });
        }
    }
    if bores.is_empty() {
        return None;
    }
    let mut triangles: Vec<crate::mesh::Triangle> = mesh.triangles.iter().zip(&dropped).filter(|(_, d)| !**d).map(|(t, _)| *t).collect();
    triangles.extend(caps);
    Some((Mesh::new(triangles), bores))
}

/// Whether the facets `wall` of `mesh` form a tube open at both ends: every edge they do not
/// share among themselves runs along the level `top` or the bottom at `bottom`, `edges` of them.
fn tube_between(mesh: &Mesh, wall: &[usize], top: f64, bottom: f64, edges: usize, tol: f64) -> bool {
    use std::collections::HashMap;
    let grid = tol / super::WELD_GRID_TOL;
    #[allow(clippy::cast_possible_truncation)] // a part is far fewer grid cells wide than i64
    let key = |p: Vec3| p.map(|c| (c / grid).round() as i64);
    let mut open: HashMap<([i64; 3], [i64; 3]), (Vec3, Vec3)> = HashMap::new();
    for &i in wall {
        let t = mesh.triangles[i];
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            if open.remove(&(key(q), key(p))).is_none() {
                open.insert((key(p), key(q)), (p, q));
            }
        }
    }
    let along = |p: Vec3, q: Vec3, z: f64| (p[2] - z).abs() <= tol && (q[2] - z).abs() <= tol;
    !wall.is_empty() && open.len() == edges && open.values().all(|&(p, q)| along(p, q, top) || along(p, q, bottom))
}

/// A facet's area (twice it) and how far its normal points up.
pub(super) fn facing(t: &crate::mesh::Triangle) -> (f64, f64) {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let len = length(n);
    (len, if len > 0.0 { n[2] / len } else { 0.0 })
}

/// The height of a facet that lies flat, within `tol`.
pub(super) fn level(t: &crate::mesh::Triangle, tol: f64) -> Option<f64> {
    let (lo, hi) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
    (hi - lo <= tol).then_some(f64::midpoint(lo, hi))
}

/// Whether the facet `t` lies on the filleted round boss `b` standing on the top face at
/// `top_z`: every corner and every edge's middle on its cylinder (above the round), its round (a
/// quarter circle's outside swept about the axis) or its flat top, the middles within their own
/// chord's sagitta.
fn filleted_boss_holds(b: &FoundBoss, t: &crate::mesh::Triangle, top_z: f64, tol: f64) -> bool {
    let Footprint::Round { centre, r: foot } = b.foot else { return false };
    let (f, r) = (b.fillet, b.wall_r);
    // An edge on the wall or the round turns no further round the axis than two of the
    // footprint's facets: a longer one cuts through the wall (the top's may cross it).
    let turn = |p: P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let step = super::geometry::segments(&b.ring)
        .map(|(p, q)| ((turn(q) - turn(p) + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI).abs())
        .fold(0.0, f64::max);
    let off = |p: Vec3, slack: f64| {
        let rho = super::geometry::distance([p[0], p[1]], centre);
        let z = p[2];
        let wall = if z >= top_z + f - slack && z <= b.top + slack { (rho - r).abs() } else { f64::INFINITY };
        let round =
            if rho >= r - slack && z <= top_z + f + slack { ((rho - (r + f)).hypot(z - (top_z + f)) - f).abs() } else { f64::INFINITY };
        let lid = if rho <= r + slack { (z - b.top).abs() } else { f64::INFINITY };
        wall.min(round).min(lid) <= slack
    };
    // A corner an exporter adds within a wall facet lies on one of the wall's chords round the
    // axis (the footprint's loop, drawn at the cylinder's radius), not on the circle.
    let wall_loop = cylinder_loop(b, centre, foot, r);
    let on_wall_chord =
        |p: &Vec3| p[2] >= top_z + f - tol && p[2] <= b.top + tol && super::walls::on_wall([p[0], p[1]], centre, r, &wall_loop, tol);
    // A corner an exporter adds within a facet of the round lies on that facet: off the round by
    // no more than the facets of the coarsest round allowed (50° along it, the footprint's
    // facets round the axis) come off it, and never at a cone's distance.
    let on_round_facet = |p: &Vec3| {
        let rho = super::geometry::distance([p[0], p[1]], centre);
        let off_round = ((rho - (r + f)).hypot(p[2] - (top_z + f)) - f).abs();
        let bound = f * (1.0 - (super::MAX_HOLE_STEP / 2.0).cos()) + rho * (1.0 - (step / 2.0).cos());
        p[2] >= top_z - tol && p[2] <= top_z + f + tol && rho >= r - tol && rho <= r + f + tol && off_round <= bound + tol
    };
    let corners = t.iter().all(|p| off(*p, tol) || on_wall_chord(p) || on_round_facet(p));
    // An edge along the round (both ends no higher than its top) bows like a chord of its
    // quarter circle, and spans no more of it than a round hole's facet may of its circle (a
    // quarter in one step is a chamfer); any other edge bows like a chord of the cylinder round
    // the axis (a straight edge up the wall not at all).
    let middles = (0..3).all(|i| {
        let (p, q) = (t[i], t[(i + 1) % 3]);
        // No edge runs from the round past its top: there the wall would be a cone.
        let (low, high) = (p[2].min(q[2]), p[2].max(q[2]));
        if low < top_z + f - tol && high > top_z + f + tol {
            return false;
        }
        let across = (p[0] - q[0]).hypot(p[1] - q[1]);
        let on_lid = (p[2] - b.top).abs() <= tol && (q[2] - b.top).abs() <= tol;
        let around = ((turn([q[0], q[1]]) - turn([p[0], p[1]]) + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI)
            - std::f64::consts::PI)
            .abs();
        if around > 2.0 * step + 1e-9 && !on_lid {
            return false;
        }
        let on_round = p[2].max(q[2]) <= top_z + f + tol;
        let (radial, rise) =
            (super::geometry::distance([p[0], p[1]], centre) - super::geometry::distance([q[0], q[1]], centre), p[2] - q[2]);
        let along = radial.hypot(rise);
        // How far the middle of a chord `c` long lies inside a circle of radius `radius`.
        let sagitta = |c: f64, radius: f64| radius - (radius * radius - (c * c / 4.0).min(radius * radius)).sqrt();
        let bow = if on_round {
            if along > 2.0 * f * (super::MAX_HOLE_STEP / 2.0).sin() + tol {
                return false;
            }
            sagitta(along, f) + sagitta(across, r)
        } else {
            sagitta(across, r)
        };
        let middle = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1]), f64::midpoint(p[2], q[2])];
        off(middle, tol + bow) || on_wall_chord(&middle) || on_round_facet(&middle)
    });
    corners && middles
}

/// The footprint's loop (as meshed, without the corners an exporter added along it) drawn at the
/// radius `r` of the cylinder above a round of foot radius `foot`: the chords the cylinder's
/// facets run along.
fn cylinder_loop(b: &FoundBoss, centre: P2, foot: f64, r: f64) -> Vec<P2> {
    b.ring.iter().map(|q| [centre[0] + (q[0] - centre[0]) * r / foot, centre[1] + (q[1] - centre[1]) * r / foot]).collect()
}

/// Whether the facets `top` (facing up, seen from above) of the boss `b` cover its top: one
/// loop round them, every corner of it on the top's rim. A filleted boss's rim is its cylinder's
/// (the footprint's loop drawn at that radius); any other's its footprint.
fn top_covers(b: &FoundBoss, top: &[[P2; 3]], tol: f64) -> bool {
    match b.foot {
        Footprint::Round { centre, r: foot } if b.wall_r < foot - tol => {
            let r = b.wall_r;
            let rim = cylinder_loop(b, centre, foot, r);
            let Ok(loops) = boundary_loops(top, tol) else { return false };
            // One loop, going once all the way round the axis along the rim: every corner on it,
            // and no edge turning further than two of the footprint's facets (a chord across
            // the top would).
            let turn = |p: P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
            let wrap = |a: f64| (a + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI;
            let step = super::geometry::segments(&b.ring).map(|(p, q)| wrap(turn(q) - turn(p)).abs()).fold(0.0, f64::max);
            let [boundary] = loops.as_slice() else { return false };
            let turns: Vec<f64> = super::geometry::segments(boundary).map(|(p, q)| wrap(turn(q) - turn(p))).collect();
            boundary.iter().all(|q| super::walls::on_wall(*q, centre, r, &rim, tol))
                && turns.iter().all(|t| t.abs() <= 2.0 * step + 1e-9)
                && (turns.iter().sum::<f64>().abs() - 2.0 * std::f64::consts::PI).abs() <= 1e-6
        }
        _ => {
            let area: f64 = top.iter().map(|t| signed_area(t)).sum();
            if (area - b.foot.area(&b.ring)).abs() <= 1e-3 * area.max(tol) {
                return true;
            }
            // A round top meshed coarser than its footprint (a blend step took the round at its
            // foot off): each polygon short of the circle by no more than its own chords allow.
            let Footprint::Round { r, .. } = b.foot else { return false };
            let Ok(loops) = boundary_loops(top, tol) else { return false };
            let [rim] = loops.as_slice() else { return false };
            let short = |poly: &[P2], a: f64| {
                let full = std::f64::consts::PI * r * r;
                let gap = 2.0 * std::f64::consts::PI * r * sagitta(poly, r) + 2.0 * std::f64::consts::PI * r * tol;
                a <= full + 2.0 * std::f64::consts::PI * r * tol && a >= full - gap
            };
            short(rim, signed_area(rim).abs())
                && short(&b.ring, b.foot.area(&b.ring))
                && (signed_area(rim).abs() - area).abs() <= 1e-6 * area.max(tol)
        }
    }
}

/// The round at a boss's foot, if it has one, and the cylinder's radius above it, for the boss
/// standing on `foot` with its top at `top`, `upper` the facets above the plate's top face at
/// `top_z`. The cylinder's radius is that of the circle fitted to the top's rim (its facets'
/// boundary loop, without corners an exporter added along its facets); a footprint wider than that has a round, fitted as a torus about the
/// axis (6.3) — a circle in the (radial, height) profile plane through the band's corners.
/// (The footprint itself may be
/// smaller than the round's: its first, nearly flat facets may lie within the tolerance of the
/// top face.)
fn round_foot(upper: &[&crate::mesh::Triangle], foot: &Footprint, top: f64, top_z: f64, tol: f64) -> (f64, f64) {
    let Footprint::Round { centre, r } = *foot else { return (0.0, 0.0) };
    let flat = |p: &Vec3| [p[0], p[1]];
    let on = |p: &Vec3| foot.contains(flat(p), tol);
    let lid: Vec<[P2; 3]> = upper
        .iter()
        .filter(|t| t.iter().all(|p| on(p) && (p[2] - top).abs() <= tol) && facing(t).1 > 0.5)
        .map(|t| t.map(|p| flat(&p)))
        .collect();
    let rim = boundary_loops(&lid, tol)
        .ok()
        .and_then(|loops| loops.into_iter().max_by(|a, b| signed_area(a).abs().total_cmp(&signed_area(b).abs())))
        .and_then(|l| super::geometry::fit_circle(&drop_collinear(&l, tol)))
        .map_or(r, |(_, rim)| rim);
    if r - rim <= tol {
        return (0.0, r);
    }
    let profile: Vec<P2> = upper
        .iter()
        .flat_map(|t| t.iter())
        .filter(|p| on(p) && p[2] > top_z + tol && p[2] < top - tol)
        .map(|p| [super::geometry::distance(flat(p), centre) - rim, p[2] - top_z])
        .filter(|[a, _]| *a > tol)
        .collect();
    // A foot round is tangent to the cylinder (a = 0) and to the plate's top face (h = 0), so the
    // fitted centre must be (f, f) within the tolerance (the fit runs on the on-circle corners, so
    // a real round lands there to within f32 rounding); a non-tangent fit is no foot round, and
    // the per-corner formula below decides as before 6.3.
    let f = match super::geometry::fit_torus(&profile, tol) {
        Some((c, f)) if (c[0] - f).abs() <= tol && (c[1] - f).abs() <= tol => f,
        None if profile.is_empty() => r - rim,
        // Fewer than three corners, or no circle through them: each corner alone gives the
        // radius, `a` out from the cylinder and `h` up on the quarter circle.
        _ => profile.iter().map(|[a, h]| a + h + (2.0 * a * h).sqrt()).sum::<f64>() / profile.len() as f64,
    };
    (f, rim)
}

/// [`strip_bosses`] with the top face at `top_z`: a boss's footprint is a round loop in that
/// face, its wall stands straight on that loop (within the facets' sagitta), and its top is one
/// flat face. Returns the face's height the stripping ran at alongside.
pub(super) fn strip_bosses_at(mesh: &Mesh, top_z: f64, tol: f64) -> Result<Option<(Mesh, Vec<FoundBoss>, f64)>, Reason> {
    let flat = |p: &Vec3| [p[0], p[1]];
    // The face's own height: the one most of its area lies at (a round's first, nearly flat
    // facets may lie within the tolerance of it, a little higher).
    let mut heights: Vec<(f64, f64)> = Vec::new();
    for t in &mesh.triangles {
        let (len, nz) = facing(t);
        if nz > 0.5 && level(t, tol).is_some_and(|z| (z - top_z).abs() <= tol) {
            for p in t {
                match heights.iter_mut().find(|(z, _)| (z - p[2]).abs() <= tol * 1e-3) {
                    Some((_, area)) => *area += len,
                    None => heights.push((p[2], len)),
                }
            }
        }
    }
    let top_z = heights.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(top_z, |(z, _)| *z);
    let top: Vec<[P2; 3]> = mesh
        .triangles
        .iter()
        .filter(|t| facing(t).1 > 0.5 && t.iter().all(|p| (p[2] - top_z).abs() <= tol))
        .map(|t| t.map(|p| flat(&p)))
        .collect();
    let Ok(loops) = boundary_loops(&top, tol) else { return Ok(None) };
    let above = |p: &Vec3| p[2] > top_z + tol;
    let upper: Vec<&crate::mesh::Triangle> = mesh.triangles.iter().filter(|t| t.iter().any(above)).collect();
    let mut bosses = Vec::new();
    for ring in loops.iter().filter(|l| signed_area(l) < 0.0) {
        let foot = match round_hole(ring, tol) {
            Ok((_, (centre, r))) => Footprint::Round { centre, r },
            Err(_) => match axis_rectangle(ring, tol) {
                Some((lo, hi)) => Footprint::Rect { lo, hi },
                None => continue,
            },
        };
        let on = |p: &Vec3| foot.contains(flat(p), tol);
        if let Some(top) = upper.iter().flat_map(|t| t.iter()).filter(|p| on(p)).map(|p| p[2]).reduce(f64::max) {
            // Its walls follow the loop's chords as meshed, before any exporter split them.
            // A round foot: the top's rim lies closer to the axis than the footprint, by the
            // round's radius.
            let (fillet, wall_r) = round_foot(&upper, &foot, top, top_z, tol);
            let shape = Shape::Straight;
            bosses.push(FoundBoss { foot, top, fillet, wall_r, footprint: ring.clone(), ring: drop_collinear(ring, tol), shape });
        }
    }
    if bosses.is_empty() {
        return Ok(None);
    }
    // Everything above the top face belongs to one boss: a facet of its wall, every corner and
    // every edge's middle on the wall (an edge two facets long at most), or of its flat top.
    let mut groups: Vec<Vec<&crate::mesh::Triangle>> = vec![Vec::new(); bosses.len()];
    for t in &upper {
        let k = bosses.iter().position(|b| t.iter().all(|p| b.foot.contains(flat(p), tol))).ok_or(NO_BOSS)?;
        groups[k].push(t);
    }
    let mut tops: Vec<Vec<[P2; 3]>> = vec![Vec::new(); bosses.len()];
    for (k, group) in groups.iter().enumerate() {
        if let Footprint::Round { r, .. } = bosses[k].foot
            && bosses[k].wall_r < r - tol
        {
            // A top narrower than the footprint: a round at the foot, a draft or a chamfer of
            // the top edge, whichever every facet lies on.
            bosses[k].shape = narrowed_shape(&bosses[k], group, top_z, tol).ok_or(NO_BOSS)?;
            tops[k] = group.iter().filter(|t| t.iter().all(|p| (p[2] - bosses[k].top).abs() <= tol)).map(|t| t.map(|p| flat(&p))).collect();
            continue;
        }
        for t in group {
            straight_boss_facet(&bosses[k], t, &mut tops[k], top_z, tol)?;
        }
    }
    for (b, top) in bosses.iter().zip(&tops) {
        let covers = top_covers(b, top, tol);
        let round = if b.shape == Shape::Fillet { b.fillet } else { 0.0 };
        if b.top - top_z <= tol + round || !covers {
            return Err(NO_BOSS);
        }
    }
    // What lies within the tolerance of the face lies on it.
    let mut triangles: Vec<crate::mesh::Triangle> = mesh
        .triangles
        .iter()
        .filter(|t| t.iter().all(|p| p[2] <= top_z + tol))
        .map(|t| t.map(|p| if (p[2] - top_z).abs() <= tol { [p[0], p[1], top_z] } else { p }))
        .collect();
    // Each footprint is closed by a fan from its centre over its corners as meshed, so that the
    // top face's loop is joined edge for edge.
    for b in &bosses {
        let middle = b.foot.middle();
        let (c, n) = ([middle[0], middle[1], top_z], b.footprint.len());
        for i in 0..n {
            // The footprint runs clockwise (a hole in the top face): its fan, seen from above,
            // runs the other way.
            let (p, q) = (b.footprint[(i + 1) % n], b.footprint[i]);
            triangles.push([c, [p[0], p[1], top_z], [q[0], q[1], top_z]]);
        }
    }
    Ok(Some((Mesh::new(triangles), bosses, top_z)))
}

/// The facet `t` of a straight boss or pad `b`: a piece of its flat top (put in `top`) or of its
/// wall, every corner and every edge's middle on the wall.
fn straight_boss_facet(b: &FoundBoss, t: &crate::mesh::Triangle, top: &mut Vec<[P2; 3]>, top_z: f64, tol: f64) -> Result<(), Reason> {
    let flat = |p: &Vec3| [p[0], p[1]];
    {
        let (_, nz) = facing(t);
        if nz > 0.5 {
            if t.iter().any(|p| (p[2] - b.top).abs() > tol) {
                return Err(NO_BOSS);
            }
            top.push(t.map(|p| flat(&p)));
        } else if nz < -0.5 {
            return Err(NO_BOSS);
        } else {
            let between = |p: &Vec3| p[2] >= top_z - tol && p[2] <= b.top + tol;
            let corner_on = |p: &Vec3| b.foot.on_wall(flat(p), &b.ring, tol) && between(p);
            let middle = |i: usize| {
                let (p, q) = (t[i], t[(i + 1) % 3]);
                [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1]), f64::midpoint(p[2], q[2])]
            };
            // An edge's middle bows in by the footprint's sagitta, or by the edge's own as a chord
            // of the circle (a wall meshed coarser than the footprint, whose round a blend step
            // took off): a level edge, or one spanning no more of the circle than the facet's
            // level edge does (a twisted wall's edges span more).
            let span = |i: usize| super::geometry::distance(flat(&t[i]), flat(&t[(i + 1) % 3]));
            let level = (0..3).filter(|&i| (t[i][2] - t[(i + 1) % 3][2]).abs() <= tol).map(span).fold(0.0, f64::max);
            let own = |i: usize| match b.foot {
                Footprint::Round { r, .. } if span(i) <= level + tol && span(i) <= r => r - (r * r - span(i) * span(i) / 4.0).sqrt(),
                _ => 0.0,
            };
            let middle_on = |i: usize| {
                let p = middle(i);
                between(&p) && b.foot.near_wall(flat(&p), (CHORD_FACET_SPAN * b.foot.sagitta(&b.ring)).max(own(i)), tol)
            };
            if !t.iter().all(corner_on) || !(0..3).all(middle_on) {
                return Err(NO_BOSS);
            }
        }
    }
    Ok(())
}

/// The shape of a round boss `b` whose top is narrower than its footprint, `facets` everything
/// of it above the top face at `top_z`: a round at its foot, a draft (a cone from the footprint
/// to the top's rim) or a chamfer of its top edge (straight up the footprint's cylinder, then in
/// to the rim), the first that every facet lies on.
fn narrowed_shape(b: &FoundBoss, facets: &[&crate::mesh::Triangle], top_z: f64, tol: f64) -> Option<Shape> {
    let Footprint::Round { centre, r: foot } = b.foot else { return None };
    if b.fillet > 0.0 && b.fillet < b.top - top_z && facets.iter().all(|t| filleted_boss_holds(b, t, top_z, tol)) {
        return Some(Shape::Fillet);
    }
    let draft = [(foot, top_z), (b.wall_r, b.top)];
    if facets.iter().all(|t| profiled_boss_holds(b, t, &draft, tol)) {
        return Some(Shape::Draft);
    }
    // A chamfer starts where the cylinder's highest corner below the top lies.
    let start = facets
        .iter()
        .flat_map(|t| t.iter())
        .filter(|p| p[2] < b.top - tol && super::geometry::distance([p[0], p[1]], centre) >= foot - tol)
        .map(|p| p[2])
        .fold(f64::NEG_INFINITY, f64::max);
    if start > top_z + tol {
        let chamfer = [(foot, top_z), (foot, start), (b.wall_r, b.top)];
        if facets.iter().all(|t| profiled_boss_holds(b, t, &chamfer, tol)) {
            return Some(Shape::Chamfer { w: foot - b.wall_r, h: b.top - start });
        }
    }
    None
}

/// Whether the facet `t` lies on the round boss `b` whose wall is the surface of revolution of
/// `profile`, a line of (radius, height) pieces from the footprint up to the top's rim, or on
/// its flat top: every corner and every edge's middle on the wall's facets round the axis (the
/// footprint's loop drawn at the radius there) or on the top, no edge across a corner of the
/// profile or turning further round the axis than two of the footprint's facets.
fn profiled_boss_holds(b: &FoundBoss, t: &crate::mesh::Triangle, profile: &[(f64, f64)], tol: f64) -> bool {
    let Footprint::Round { centre, r: foot } = b.foot else { return false };
    let radius_at = |z: f64| {
        profile.windows(2).find_map(|w| {
            let ((r0, z0), (r1, z1)) = (w[0], w[1]);
            (z1 - z0 > tol && z >= z0 - tol && z <= z1 + tol).then(|| r0 + (r1 - r0) * ((z - z0) / (z1 - z0)).clamp(0.0, 1.0))
        })
    };
    let rim = profile[profile.len() - 1].0;
    // A point on the top, or on the wall round the axis: on its circle or on one of its chords
    // (the footprint's loop drawn at the radius there), or (an edge's middle) within `bow`
    // inside the circle, its own chord's sagitta.
    let on = |p: &Vec3, bow: f64| {
        let rho = super::geometry::distance([p[0], p[1]], centre);
        let lid = (p[2] - b.top).abs() <= tol && rho <= rim + tol;
        lid || radius_at(p[2]).is_some_and(|w| {
            (rho <= w + tol && rho >= w - bow - tol)
                || super::walls::on_wall([p[0], p[1]], centre, w, &cylinder_loop(b, centre, foot, w), tol)
        })
    };
    let turn = |p: P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let wrap = |a: f64| (a + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI;
    let step = super::geometry::segments(&b.ring).map(|(p, q)| wrap(turn(q) - turn(p)).abs()).fold(0.0, f64::max);
    let corners = &profile[1..profile.len() - 1];
    t.iter().all(|p| on(p, 0.0))
        && (0..3).all(|i| {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            let (low, high) = (p[2].min(q[2]), p[2].max(q[2]));
            let on_lid = (p[2] - b.top).abs() <= tol && (q[2] - b.top).abs() <= tol;
            let crosses = corners.iter().any(|&(_, z)| low < z - tol && high > z + tol);
            let around = wrap(turn([q[0], q[1]]) - turn([p[0], p[1]])).abs();
            let middle = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1]), f64::midpoint(p[2], q[2])];
            let across = (p[0] - q[0]).hypot(p[1] - q[1]);
            let bow = radius_at(middle[2]).map_or(0.0, |w| w - (w * w - (across * across / 4.0).min(w * w)).sqrt());
            !crosses && (on_lid || around <= 2.0 * step + 1e-9) && on(&middle, bow)
        })
}
