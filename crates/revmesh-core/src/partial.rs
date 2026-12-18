//! Partial recognition (roadmap 8.2): a part the recognisers refuse because of one feature they
//! do not know yet — a hole tapering in a curve that is no straight cone, a round along the top
//! edge — is not kept whole as a mesh. (A straight cone right through is a countersink and is
//! recognised, roadmap 8.4.) The feature is plugged in a copy of the mesh, the plugged
//! part is recognised as usual, and the feature comes back as a cut of its own facets: a
//! `mesh_import` of the plug, turned into a solid (`mesh_convert`) and cut from the recognised
//! body (`combine`).
//!
//! An opening here is a run of wall facets joining one hole loop in the top face (along Z) to one
//! in the bottom face, touching nothing else — or, for a pocket that does not go right through,
//! joining a hole loop in one face to the rim loop of its floor, a horizontal patch inside the
//! part. Its plug is exactly the opening's volume — its walls turned inside out and capped flat at
//! both ends (the two faces, or the face and the floor). A cap is the outer wall run whose top and
//! bottom border loops differ (a round or chamfer along the top edge, the flat mending plate):
//! its plug is the volume between the ideal prism (the bottom loop extruded to the top face's z)
//! and the actual band — the band's facets turned inside out, a vertical strip from the crease
//! loop up to the top face, and the annulus at the top between the crease's loop and the top
//! face's border. Either way the part is still exact: the recognised volume less the plugs' must
//! match the mesh within [`crate::check::MAX_VOLUME_ERROR`]. The cuts are not parametric: they
//! stay where they are in the file when the part's parameters change, and the import report says
//! so.

use std::collections::HashMap;

use crate::geom2d::{P2, cross, signed_area, sub};
use crate::mesh::{Aabb, Mesh, Triangle, Vec3};
use crate::plate::{WELD_GRID_TOL, tolerance};
use crate::recognize::{Recognition, recognize};

/// A loop longer than this is not capped: ear clipping is quadratic, and no hole a recogniser
/// refuses has that many corners on a face.
const MAX_CAP_CORNERS: usize = 4096;

/// At most this many openings are plugged; more is no longer "one feature the recognisers do not
/// know" but a part they do not know.
pub const MAX_PLUGS: usize = 16;

/// A part recognised once its unknown openings were plugged.
#[derive(Debug)]
pub struct Partial {
    /// What the plugged mesh was recognised as (a plate, a profile, a combined part or a stack).
    pub recognition: Recognition,
    /// One closed mesh per plugged opening, the volume to cut from the recognised part.
    pub plugs: Vec<Mesh>,
    /// The mesh with those openings plugged, which [`Partial::recognition`] was found in.
    pub plugged: Mesh,
}

/// Recognises `mesh` with its unknown features plugged: first the cap (a round along the top
/// edge) with only the openings whose walls are not square to the faces (the ones a prism
/// recogniser cannot read), then the cap with every opening, then the openings alone. `None`
/// when the mesh has no such feature, plugging does not make it recognisable, or the result would
/// be slanted (kept as a mesh anyway), and for meshes above `MAX_ROTATED_TRIANGLES`.
#[must_use]
pub fn recognize_partially(mesh: &Mesh) -> Option<Partial> {
    // Each try recognises the whole part once more; above the rotated-axis ceiling that would
    // double an import that already took long.
    if mesh.triangles.len() > crate::recognize::MAX_ROTATED_TRIANGLES || !crate::ablation::on(crate::ablation::Mechanism::Plugs) {
        return None;
    }
    let found = openings(mesh)?;
    let slanted: Vec<usize> = (0..found.openings.len()).filter(|&i| !found.openings[i].square).collect();
    let all: Vec<usize> = (0..found.openings.len()).collect();
    let mut tries: Vec<(bool, Vec<usize>)> = Vec::new();
    if found.cap.is_some() {
        tries.push((true, slanted.clone()));
        tries.push((true, all.clone()));
    }
    tries.push((false, slanted));
    tries.push((false, all));
    for (with_cap, chosen) in tries {
        let n_plugs = chosen.len() + usize::from(with_cap);
        if (chosen.is_empty() && !with_cap) || n_plugs > MAX_PLUGS {
            continue;
        }
        let Some((plugged, plugs)) = found.plug(mesh, &chosen, with_cap) else { continue };
        match recognize(&plugged) {
            Recognition::Unrecognized { .. } | Recognition::Slanted { .. } | Recognition::SlantedCombined { .. } => {}
            recognition => return Some(Partial { recognition, plugs, plugged }),
        }
    }
    None
}

/// One opening: the indices of its wall facets and its border loops (welded vertex ids, in the
/// order the bordering facets run along them). A through-opening borders a hole loop in the top
/// face and one in the bottom face; a pocket (a recess that does not go right through) borders a
/// hole loop in one face and the rim loop of its floor, and its floor facets are dropped when
/// plugging, so the plugged mesh is the solid part.
#[derive(Debug)]
struct Opening {
    walls: Vec<usize>,
    /// The hole loop in the top face, when the opening reaches the top.
    top: Option<Vec<u32>>,
    /// The hole loop in the bottom face, when the opening reaches the bottom.
    bottom: Option<Vec<u32>>,
    /// A pocket's floor: its rim loop and the floor facets (dropped when plugging).
    floor: Option<(Vec<u32>, Vec<usize>)>,
    /// Whether every wall facet stands square to the faces (a prism's hole or cut-out).
    square: bool,
}

/// The openings found in a mesh, with the welded vertices their loops refer to, and the cap (the
/// outer wall run whose top and bottom border loops differ), when there is one.
#[derive(Debug)]
#[allow(clippy::struct_field_names)] // the struct is the openings found in one mesh
struct Openings {
    points: Vec<Vec3>,
    openings: Vec<Opening>,
    cap: Option<Cap>,
    tol: f64,
}

/// A cap feature: the outer wall run whose top and bottom border loops differ — a round or chamfer
/// along the part's top edge (the flat mending plate) — with the crease loop where its vertical
/// wall meets the band above.
#[derive(Debug)]
struct Cap {
    /// The run's facets above the crease (the rounded or chamfered band).
    band: Vec<usize>,
    /// The crease loop (welded vertex ids), as the vertical facets run it.
    crease: Vec<u32>,
    /// The crease's z.
    z: f64,
    /// The run's top border loop (the top face's outer border), at the top face's z.
    top: Vec<u32>,
}

/// Which face of the part along Z a facet lies in. A horizontal facet that is in neither the
/// top nor the bottom face is a `Floor` (a pocket's or step's tread): it borders wall runs but is
/// no wall itself, so a recess's floor does not swallow the run that opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Floor,
    Wall,
}

fn normal(t: &Triangle) -> Vec3 {
    let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
    let l = crate::mesh::length(n);
    if l > 0.0 { n.map(|c| c / l) } else { [0.0; 3] }
}

/// One wall run's border loops: the edges it shares with a top, bottom or floor facet, as that
/// facet runs them, and whether every border edge found its facet (the run is closed).
struct Borders {
    top: HashMap<u32, u32>,
    bottom: HashMap<u32, u32>,
    floor: HashMap<u32, u32>,
    closed: bool,
}

/// The through-openings of `mesh` along Z (see the module docs), or `None` when it has none.
#[allow(clippy::cast_possible_truncation)] // welded vertex ids and facet indices fit in u32
#[allow(clippy::too_many_lines)] // the weld, the side split, the runs and the border loops
fn openings(mesh: &Mesh) -> Option<Openings> {
    let bounds = mesh.bounds()?;
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    let tol = tolerance(scale);
    let grid = tol / WELD_GRID_TOL;
    // Weld the corners on the recognisers' grid, so facets that share a corner share its id.
    let mut index: HashMap<[i64; 3], u32> = HashMap::new();
    let mut points: Vec<Vec3> = Vec::new();
    #[allow(clippy::cast_possible_truncation)] // the part is far fewer grid cells wide than i64
    let mut id = |p: Vec3| -> u32 {
        let key = [0, 1, 2].map(|k| ((p[k] - bounds.min[k]) / grid).round() as i64);
        *index.entry(key).or_insert_with(|| {
            points.push(p);
            (points.len() - 1) as u32
        })
    };
    let tris: Vec<[u32; 3]> = mesh.triangles.iter().map(|t| t.map(&mut id)).collect();
    let side: Vec<Side> = mesh
        .triangles
        .iter()
        .map(|t| {
            let n = normal(t);
            let flat_at = |z: f64| t.iter().all(|p| (p[2] - z).abs() <= tol);
            if n[2] > 1.0 - 1e-9 && flat_at(bounds.max[2]) {
                Side::Top
            } else if n[2] < -1.0 + 1e-9 && flat_at(bounds.min[2]) {
                Side::Bottom
            } else if n[2].abs() > 1.0 - 1e-9 {
                Side::Floor
            } else {
                Side::Wall
            }
        })
        .collect();
    // Each directed edge to its facet; a closed mesh has every edge once each way.
    let mut by_edge: HashMap<(u32, u32), usize> = HashMap::with_capacity(tris.len() * 3);
    for (i, t) in tris.iter().enumerate() {
        if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
            continue;
        }
        for k in 0..3 {
            by_edge.insert((t[k], t[(k + 1) % 3]), i);
        }
    }
    // The wall facets in connected runs, joined across shared edges.
    let mut run_of = vec![usize::MAX; tris.len()];
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for start in 0..tris.len() {
        if side[start] != Side::Wall || run_of[start] != usize::MAX {
            continue;
        }
        let n = runs.len();
        let mut run = vec![start];
        run_of[start] = n;
        let mut k = 0;
        while k < run.len() {
            let t = tris[run[k]];
            for e in 0..3 {
                if let Some(&j) = by_edge.get(&(t[(e + 1) % 3], t[e]))
                    && side[j] == Side::Wall
                    && run_of[j] == usize::MAX
                {
                    run_of[j] = n;
                    run.push(j);
                }
            }
            k += 1;
        }
        runs.push(run);
    }
    let xy = |v: u32| -> P2 { [points[v as usize][0], points[v as usize][1]] };
    // First pass: every run's border loops — the edges it shares with a face's or a floor's
    // facets, as that facet runs them.
    let borders: Vec<Borders> = runs
        .iter()
        .map(|run| {
            let mut b = Borders { top: HashMap::new(), bottom: HashMap::new(), floor: HashMap::new(), closed: true };
            for &i in run {
                let t = tris[i];
                for e in 0..3 {
                    let (a, bb) = (t[e], t[(e + 1) % 3]);
                    match by_edge.get(&(bb, a)).map(|&j| side[j]) {
                        Some(Side::Wall) => {}
                        Some(Side::Top) => b.closed &= b.top.insert(bb, a).is_none(),
                        Some(Side::Bottom) => b.closed &= b.bottom.insert(bb, a).is_none(),
                        Some(Side::Floor) => b.closed &= b.floor.insert(bb, a).is_none(),
                        None => b.closed = false,
                    }
                }
            }
            b
        })
        .collect();
    let mut openings = Vec::new();
    let mut cap = None;
    // Runs already merged into a stepped through-opening across an intermediate shoulder.
    let mut consumed: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for (n, run) in runs.iter().enumerate() {
        if consumed.contains(&n) {
            continue;
        }
        let b = &borders[n];
        if !b.closed {
            continue;
        }
        // A hole in the top face runs clockwise seen from +Z (the face's outer border runs
        // counter-clockwise); the bottom face's facets face -Z, so its hole runs counter-clockwise.
        let area = |l: &[u32]| signed_area(&l.iter().map(|&v| xy(v)).collect::<Vec<_>>());
        let z_of = |l: &[u32]| l.iter().map(|&v| points[v as usize][2]).sum::<f64>() / l.len() as f64;
        let square = run.iter().all(|&i| normal(&mesh.triangles[i])[2].abs() <= 1e-9);
        let top_loop = single_loop(&b.top);
        let bottom_loop = single_loop(&b.bottom);
        if let (Some(t), Some(bot)) = (&top_loop, &bottom_loop) {
            let (ta, ba) = (area(t), area(bot));
            if ta > 0.0 && ba < 0.0 {
                // The part's outer walls: when the two border loops differ, the top edge carries a
                // feature the prism recogniser refuses (a round or chamfer all round) — a cap.
                if !same_loop(t, bot, &xy, tol) {
                    cap = find_cap(run, t, mesh, &tris, &by_edge, &run_of, &points, tol);
                }
                continue;
            }
            if ta < 0.0 && ba > 0.0 {
                // A direct through-run with extra floor borders (a blind lateral alcove) is no
                // simple plug: leave it whole-mesh rather than dropping its walls and leaving the
                // alcove's roof/floor behind in the plug and the plugged mesh.
                if b.floor.is_empty() {
                    openings.push(Opening { walls: run.clone(), top: Some(t.clone()), bottom: Some(bot.clone()), floor: None, square });
                }
            }
            continue;
        }
        // A pocket: a hole loop in one face and the rim loop of a floor inside the part. When the
        // floor is an intermediate shoulder of a stepped through-opening — it borders another
        // wall run that reaches the opposite face — the opening stays connected across the
        // shoulder and is plugged whole (floor: None), not split into two unreachable runs.
        let floor_loop = single_loop(&b.floor);
        if let (Some(t), Some(f)) = (&top_loop, &floor_loop) {
            if area(t) < 0.0 && z_of(f) < bounds.max[2] - tol {
                let facets = floor_component(&side, &by_edge, &tris, f);
                if let Some((walls, bl)) = merge_across_shoulders(
                    n,
                    run,
                    f,
                    &facets,
                    &side,
                    &by_edge,
                    &tris,
                    &borders,
                    &runs,
                    &run_of,
                    &points,
                    &bounds,
                    &mut consumed,
                    true,
                    tol,
                ) {
                    let merged_square = walls.iter().all(|&w| normal(&mesh.triangles[w])[2].abs() <= 1e-9);
                    openings.push(Opening { walls, top: Some(t.clone()), bottom: Some(bl), floor: None, square: merged_square });
                } else if floor_is_exclusive(run, &facets, &by_edge, &tris) {
                    openings.push(Opening {
                        walls: run.clone(),
                        top: Some(t.clone()),
                        bottom: None,
                        floor: Some((f.clone(), facets)),
                        square,
                    });
                }
            }
            continue;
        }
        if let (Some(bot), Some(f)) = (&bottom_loop, &floor_loop)
            && area(bot) > 0.0
            && z_of(f) > bounds.min[2] + tol
        {
            let facets = floor_component(&side, &by_edge, &tris, f);
            if let Some((walls, tl)) = merge_across_shoulders(
                n,
                run,
                f,
                &facets,
                &side,
                &by_edge,
                &tris,
                &borders,
                &runs,
                &run_of,
                &points,
                &bounds,
                &mut consumed,
                false,
                tol,
            ) {
                let merged_square = walls.iter().all(|&w| normal(&mesh.triangles[w])[2].abs() <= 1e-9);
                openings.push(Opening { walls, top: Some(tl), bottom: Some(bot.clone()), floor: None, square: merged_square });
            } else if floor_is_exclusive(run, &facets, &by_edge, &tris) {
                openings.push(Opening {
                    walls: run.clone(),
                    top: None,
                    bottom: Some(bot.clone()),
                    floor: Some((f.clone(), facets)),
                    square,
                });
            }
        }
    }
    if openings.is_empty() && cap.is_none() { None } else { Some(Openings { points, openings, cap, tol }) }
}

/// Merges the wall `run` across its floor `facets` to the opposite face: a stepped through-opening
/// may have several intermediate shoulders, so the adjacent wall run often ends at the next
/// shoulder rather than at the opposite face. Each shoulder must border exactly the two joined
/// runs — a floor with two through-bores would leave the plug and the plugged mesh open — so the
/// traversal follows the one next run until it reaches the opposite face. Returns the opening's
/// wall facets (the runs and every shoulder) and the loop at the opposite face; the merged runs are
/// marked consumed only when the whole chain succeeds.
#[allow(clippy::too_many_arguments)] // one wall run's context: facets, edges, runs, points, bounds
fn merge_across_shoulders(
    start: usize,
    run: &[usize],
    floor_loop: &[u32],
    facets: &[usize],
    side: &[Side],
    by_edge: &HashMap<(u32, u32), usize>,
    tris: &[[u32; 3]],
    borders: &[Borders],
    runs: &[Vec<usize>],
    run_of: &[usize],
    points: &[Vec3],
    bounds: &Aabb,
    consumed: &mut std::collections::HashSet<usize>,
    from_top: bool,
    tol: f64,
) -> Option<(Vec<usize>, Vec<u32>)> {
    let mut walls = run.to_vec();
    walls.extend(facets.iter().copied());
    let mut visited = std::collections::HashSet::new();
    visited.insert(start);
    let mut merged: Vec<usize> = Vec::new();
    let mut floor = facets.to_vec();
    let mut entry = floor_loop.to_vec();
    loop {
        // The wall runs the current shoulder borders, apart from the run just merged across it.
        // Stop at two: a floor with several through-bores is invalid, and dense floors must not
        // pay for collecting every neighbour before rejecting the merge.
        let mut others: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for &fj in &floor {
            let t = tris[fj];
            for e in 0..3 {
                if let Some(&j) = by_edge.get(&(t[(e + 1) % 3], t[e]))
                    && side[j] == Side::Wall
                {
                    let r = run_of[j];
                    if r != usize::MAX && !visited.contains(&r) && borders[r].closed {
                        others.insert(r);
                        if others.len() > 1 {
                            return None;
                        }
                    }
                }
            }
        }
        // Exactly one next run: the shoulder borders exactly the two joined runs.
        if others.len() != 1 {
            return None;
        }
        let &next = others.iter().next()?;
        if consumed.contains(&next) {
            return None;
        }
        let next_borders = &borders[next];
        if from_top {
            if let Some(opposite) = single_loop(&next_borders.bottom) {
                // The terminal run must border only the entry shoulder and the opposite face; a
                // blind lateral alcove would add floor patches the plug cannot carry.
                if !next_borders.top.is_empty() || loops(&next_borders.floor).len() != 1 {
                    return None;
                }
                walls.extend(runs[next].iter().copied());
                merged.push(next);
                for &r in &merged {
                    consumed.insert(r);
                }
                return Some((walls, opposite));
            }
            let next_loop = other_floor_loop(&next_borders.floor, &entry, points, true, tol)?;
            let z = next_loop.iter().map(|&v| points[v as usize][2]).sum::<f64>() / next_loop.len() as f64;
            if z >= bounds.max[2] - tol {
                return None;
            }
            let next_floor = floor_component(side, by_edge, tris, &next_loop);
            entry = next_loop;
            walls.extend(runs[next].iter().copied());
            walls.extend(next_floor.iter().copied());
            visited.insert(next);
            merged.push(next);
            floor = next_floor;
        } else {
            if let Some(opposite) = single_loop(&next_borders.top) {
                // Mirrored check: no extra top loop and no additional floor patches on the terminal run.
                if !next_borders.bottom.is_empty() || loops(&next_borders.floor).len() != 1 {
                    return None;
                }
                walls.extend(runs[next].iter().copied());
                merged.push(next);
                for &r in &merged {
                    consumed.insert(r);
                }
                return Some((walls, opposite));
            }
            let next_loop = other_floor_loop(&next_borders.floor, &entry, points, false, tol)?;
            let z = next_loop.iter().map(|&v| points[v as usize][2]).sum::<f64>() / next_loop.len() as f64;
            if z <= bounds.min[2] + tol {
                return None;
            }
            let next_floor = floor_component(side, by_edge, tris, &next_loop);
            entry = next_loop;
            walls.extend(runs[next].iter().copied());
            walls.extend(next_floor.iter().copied());
            visited.insert(next);
            merged.push(next);
            floor = next_floor;
        }
    }
}

/// Whether the floor patch `facets` is bordered only by the opening's own wall `run` (and by its
/// own facets) — a step or shelf whose tread also borders the outer wall is no plug-able pocket.
fn floor_is_exclusive(run: &[usize], facets: &[usize], by_edge: &HashMap<(u32, u32), usize>, tris: &[[u32; 3]]) -> bool {
    let run_set: std::collections::HashSet<usize> = run.iter().copied().collect();
    let comp: std::collections::HashSet<usize> = facets.iter().copied().collect();
    facets.iter().all(|&f| {
        let t = tris[f];
        (0..3).all(|e| match by_edge.get(&(t[(e + 1) % 3], t[e])) {
            Some(&j) => run_set.contains(&j) || comp.contains(&j),
            None => false,
        })
    })
}

/// The floor facets of the patch whose rim is `rim` (welded vertex ids): the `Side::Floor` facets
/// across the rim's edges, grown across shared edges to the whole patch.
fn floor_component(side: &[Side], by_edge: &HashMap<(u32, u32), usize>, tris: &[[u32; 3]], rim: &[u32]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<usize> = Vec::new();
    for w in 0..rim.len() {
        // The rim edge runs b → a (the wall's border); the floor facet is across it, at (b, a).
        let (a, b) = (rim[w], rim[(w + 1) % rim.len()]);
        if let Some(&j) = by_edge.get(&(a, b)).filter(|&&j| side[j] == Side::Floor)
            && seen.insert(j)
        {
            stack.push(j);
        }
    }
    let mut out = Vec::new();
    while let Some(i) = stack.pop() {
        out.push(i);
        let t = tris[i];
        for e in 0..3 {
            if let Some(&j) = by_edge.get(&(t[(e + 1) % 3], t[e])).filter(|&&j| side[j] == Side::Floor)
                && seen.insert(j)
            {
                stack.push(j);
            }
        }
    }
    out
}

/// Whether the two loops are the same in xy (within `tol`) — a plain prism's outer walls border on
/// one and the same loop at both faces, a capped part's do not.
fn same_loop(a: &[u32], b: &[u32], xy: &impl Fn(u32) -> P2, tol: f64) -> bool {
    a.len() == b.len() && a.iter().all(|&v| b.iter().any(|&w| (xy(v)[0] - xy(w)[0]).abs() <= tol && (xy(v)[1] - xy(w)[1]).abs() <= tol))
}

/// The cap feature of the outer wall `run` (top border loop `top`): the crease loop where its
/// vertical facets meet the non-vertical band above, when there is exactly one such loop at one z
/// and every facet above it is non-vertical. `None` otherwise (a plain prism, a draft, a step —
/// those stay whole-mesh).
#[allow(clippy::too_many_arguments)] // one wall run's context: facets, edges, runs, points
fn find_cap(
    run: &[usize],
    top: &[u32],
    mesh: &Mesh,
    tris: &[[u32; 3]],
    by_edge: &HashMap<(u32, u32), usize>,
    run_of: &[usize],
    points: &[Vec3],
    tol: f64,
) -> Option<Cap> {
    let vertical = |i: usize| normal(&mesh.triangles[i])[2].abs() <= 1e-9;
    let mut crease_map: HashMap<u32, u32> = HashMap::new();
    for &i in run {
        let t = tris[i];
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            if let Some(&j) = by_edge.get(&(b, a))
                && run_of[j] == run_of[i]
                && vertical(i)
                && !vertical(j)
            {
                crease_map.insert(a, b);
            }
        }
    }
    let crease = single_loop(&crease_map)?;
    if crease.len() < 3 {
        return None;
    }
    let z = crease.iter().map(|&v| points[v as usize][2]).sum::<f64>() / crease.len() as f64;
    if !crease.iter().all(|&v| (points[v as usize][2] - z).abs() <= tol) {
        return None;
    }
    let band: Vec<usize> = run.iter().copied().filter(|&i| mesh.triangles[i].iter().any(|p| p[2] > z + tol)).collect();
    if band.is_empty() {
        return None;
    }
    let in_band: std::collections::HashSet<usize> = band.iter().copied().collect();
    if !run.iter().all(|&i| in_band.contains(&i) || vertical(i)) || !band.iter().all(|&i| !vertical(i)) {
        return None;
    }
    Some(Cap { band, crease, z, top: top.to_vec() })
}

/// Every loop the directed edges `next` (from → to) close into (one when they make a single
/// loop, several for a run that borders two floors, one above the other).
fn loops(next: &HashMap<u32, u32>) -> Vec<Vec<u32>> {
    let mut remaining: HashMap<u32, u32> = next.clone();
    let mut out: Vec<Vec<u32>> = Vec::new();
    while let Some((&start, _)) = remaining.iter().min_by_key(|(a, _)| **a) {
        let mut ring = vec![start];
        let mut at = start;
        let mut closed = false;
        while let Some(&n) = remaining.get(&at) {
            remaining.remove(&at);
            at = n;
            if at == start {
                closed = true;
                break;
            }
            if ring.len() > next.len() {
                break;
            }
            ring.push(at);
        }
        if closed {
            out.push(ring);
        } else {
            return Vec::new();
        }
    }
    out
}

/// The one floor loop of a run that lies on the far side of the loop it was entered across — the
/// next shoulder of a stepped through-opening — or `None` when there is no such loop or more than
/// one. A run between two shoulders borders both floor loops; only the one away from the entry
/// continues towards the opposite face.
fn other_floor_loop(next: &HashMap<u32, u32>, entry: &[u32], points: &[Vec3], from_top: bool, tol: f64) -> Option<Vec<u32>> {
    let z = |l: &[u32]| l.iter().map(|&v| points[v as usize][2]).sum::<f64>() / l.len() as f64;
    let entry_z = z(entry);
    let candidates: Vec<Vec<u32>> =
        loops(next).into_iter().filter(|l| if from_top { z(l) < entry_z - tol } else { z(l) > entry_z + tol }).collect();
    (candidates.len() == 1).then(|| candidates.into_iter().next().unwrap_or_default())
}

/// The one loop the directed edges `next` (from → to) close into, or `None` when they make
/// several loops or a vertex is passed twice.
fn single_loop(next: &HashMap<u32, u32>) -> Option<Vec<u32>> {
    let (&start, _) = next.iter().min_by_key(|(a, _)| **a)?;
    let mut out = vec![start];
    let mut at = start;
    loop {
        at = *next.get(&at)?;
        if at == start {
            break;
        }
        if out.len() > next.len() {
            return None;
        }
        out.push(at);
    }
    (out.len() == next.len()).then_some(out)
}

impl Openings {
    /// `mesh` with the openings `chosen` (and the cap, when `with_cap`) plugged, and one closed
    /// plug per feature: an opening's walls turned inside out and capped at both faces, the cap's
    /// band turned inside out with the strip and annulus that close it. `None` when a loop cannot
    /// be capped.
    fn plug(&self, mesh: &Mesh, chosen: &[usize], with_cap: bool) -> Option<(Mesh, Vec<Mesh>)> {
        let mut dropped = vec![false; mesh.triangles.len()];
        let mut caps: Vec<Triangle> = Vec::new();
        let mut plugs = Vec::new();
        for &i in chosen {
            let o = &self.openings[i];
            let mut plug: Vec<Triangle> = o
                .walls
                .iter()
                .map(|&w| {
                    let [a, b, c] = mesh.triangles[w];
                    [a, c, b]
                })
                .collect();
            // The face caps close the plugged mesh's face and cap the plug from that side. The
            // top hole runs clockwise: reversed it is the cap's counter-clockwise outline (normal
            // +Z). The bottom hole runs counter-clockwise: its cap is turned over (-Z).
            if let Some(top) = &o.top {
                let mut top_ring = top.clone();
                top_ring.reverse();
                let cap = self.cap(&top_ring)?;
                caps.extend(cap.iter().copied());
                plug.extend(cap.iter().copied());
            }
            if let Some(bottom) = &o.bottom {
                let cap = self.cap(bottom)?;
                let flipped: Vec<Triangle> = cap.into_iter().map(|[a, b, c]| [a, c, b]).collect();
                caps.extend(flipped.iter().copied());
                plug.extend(flipped.iter().copied());
            }
            // A pocket's floor facets are dropped from the plugged mesh (it is the solid part) and
            // the rim loop caps the plug from inside: facing down for a pocket from the top, up for
            // one from the bottom.
            if let Some((rim, facets)) = &o.floor {
                for &f in facets {
                    dropped[f] = true;
                }
                let xy = |v: u32| -> P2 { [self.points[v as usize][0], self.points[v as usize][1]] };
                let mut ring = rim.clone();
                if signed_area(&ring.iter().map(|&v| xy(v)).collect::<Vec<_>>()) < 0.0 {
                    ring.reverse();
                }
                let cap = self.cap(&ring)?;
                let from_top = o.top.is_some();
                let cap: Vec<Triangle> = if from_top { cap.into_iter().map(|[a, b, c]| [a, c, b]).collect() } else { cap };
                plug.extend(cap);
            }
            for &w in &o.walls {
                dropped[w] = true;
            }
            plugs.push(Mesh::new(plug));
        }
        if with_cap {
            let cap = self.cap.as_ref()?;
            let (plug, cap_caps) = self.plug_cap(mesh, cap)?;
            for &b in &cap.band {
                dropped[b] = true;
            }
            caps.extend(cap_caps);
            plugs.push(Mesh::new(plug));
        }
        let mut triangles: Vec<Triangle> = mesh.triangles.iter().zip(&dropped).filter(|(_, d)| !**d).map(|(t, _)| *t).collect();
        triangles.extend(caps);
        Some((Mesh::new(triangles), plugs))
    }

    /// The cap plug and the caps the plugged mesh needs for it: the volume between the ideal prism
    /// (the bottom loop extruded to the top face's z) and the actual band. The exact strip and
    /// annulus close the plugged mesh's wall and top; the plug's own shell is overshot by
    /// [`CAP_OVERSHOOT`] — the band's bottom ring moved outward, its top ring raised past the top
    /// face, the strip and annulus beyond — so that no plug edge lies on the recognised part's
    /// surface (SolidCraft's boolean refuses a cut tool sharing an edge with the target). Outside
    /// the part the cut result is unchanged; the shear is within the conversion tolerance. `None`
    /// when the annulus cannot be triangulated or the plug is not closed and outward-facing.
    fn plug_cap(&self, mesh: &Mesh, cap: &Cap) -> Option<(Vec<Triangle>, Vec<Triangle>)> {
        let h = self.points[cap.top[0] as usize][2];
        let eps = CAP_OVERSHOOT;
        let tol = self.tol;
        let at = |v: u32| self.points[v as usize];
        let xy_of = |ring: &[u32]| -> Vec<[f64; 2]> { ring.iter().map(|&v| [at(v)[0], at(v)[1]]).collect() };
        let centroid = |ring: &[u32]| {
            let p = xy_of(ring);
            [p.iter().map(|q| q[0]).sum::<f64>() / p.len() as f64, p.iter().map(|q| q[1]).sum::<f64>() / p.len() as f64]
        };
        let crease_xy = xy_of(&cap.crease);
        let top_xy = xy_of(&cap.top);
        let cc = centroid(&cap.crease);
        // The exact strip and annulus, which close the plugged mesh's wall and top.
        let strip = strip_quads(&crease_xy, cap.z, h, cc);
        let ann = annulus(&self.points, &cap.crease, &cap.top, h)?;
        // The crease loop offset outward, for the plug's shell.
        let out_crease: Vec<[f64; 2]> = crease_xy
            .iter()
            .map(|p| {
                let d = [p[0] - cc[0], p[1] - cc[1]];
                let l = d[0].hypot(d[1]).max(1e-12);
                [p[0] + d[0] / l * eps, p[1] + d[1] / l * eps]
            })
            .collect();
        // The plug's band, turned inside out, with its bottom ring offset outward and its top ring
        // raised past the top face.
        let map_v = |p: Vec3| {
            let mut q = p;
            if (p[2] - cap.z).abs() <= tol {
                let d = [p[0] - cc[0], p[1] - cc[1]];
                let l = d[0].hypot(d[1]).max(1e-12);
                q[0] += d[0] / l * eps;
                q[1] += d[1] / l * eps;
            }
            if (p[2] - h).abs() <= tol {
                q[2] = h + eps;
            }
            q
        };
        let mut plug: Vec<Triangle> = cap
            .band
            .iter()
            .map(|&w| {
                let [a, b, c] = mesh.triangles[w];
                let (a, b, c) = (map_v(a), map_v(b), map_v(c));
                [a, c, b]
            })
            .collect();
        // The strip from the offset crease (at cap.z) up to the same loop at the top face plus the
        // overshoot, and the annulus on top of that between the offset crease and the top border.
        plug.extend(strip_quads(&out_crease, cap.z, h + eps, cc));
        let mut pts: Vec<Vec3> = out_crease.iter().map(|p| [p[0], p[1], 0.0]).collect();
        pts.extend(top_xy.iter().map(|p| [p[0], p[1], 0.0]));
        let n = cap.crease.len();
        let outer: Vec<u32> = (0..n as u32).collect();
        let inner: Vec<u32> = (n as u32..(n + cap.top.len()) as u32).collect();
        plug.extend(annulus(&pts, &outer, &inner, h + eps)?);
        let closed = {
            let mut edges: HashMap<([u64; 3], [u64; 3]), i32> = HashMap::new();
            for t in &plug {
                for k in 0..3 {
                    let (a, b) = (t[k].map(f64::to_bits), t[(k + 1) % 3].map(f64::to_bits));
                    *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += if a < b { 1 } else { -1 };
                }
            }
            edges.values().all(|&n| n == 0)
        };
        if !closed {
            return None;
        }
        if Mesh::new(plug.clone()).volume() < 0.0 {
            plug = plug.iter().map(|t| [t[0], t[2], t[1]]).collect();
        }
        Some((plug, strip.into_iter().chain(ann).collect()))
    }

    /// The counter-clockwise ring `ring` (seen from +Z, welded vertex ids) cut into triangles by
    /// ear clipping, each counter-clockwise. Every corner stays a corner of some triangle (a
    /// collinear one is no ear, but the ears next to it take it in), so the cap meets the face
    /// around it edge for edge. Coordinates are taken relative to the ring's own box, and the
    /// collinearity tolerance from its size, so a part far from the origin caps alike.
    #[allow(clippy::many_single_char_names)] // the ear a, b, c and the point p, as in the geometry
    fn cap(&self, ring: &[u32]) -> Option<Vec<Triangle>> {
        if ring.len() < 3 || ring.len() > MAX_CAP_CORNERS {
            return None;
        }
        let p = |v: u32| self.points[v as usize];
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for &v in ring {
            for k in 0..2 {
                lo[k] = lo[k].min(p(v)[k]);
                hi[k] = hi[k].max(p(v)[k]);
            }
        }
        let xy = |v: u32| -> P2 { [p(v)[0] - lo[0], p(v)[1] - lo[1]] };
        let mut left: Vec<u32> = ring.to_vec();
        let mut out = Vec::with_capacity(ring.len());
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let eps = 1e-12 * size * size;
        while left.len() > 3 {
            let n = left.len();
            let mut clipped = false;
            for k in 0..n {
                let (a, b, c) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
                let turn = cross(sub(xy(b), xy(a)), sub(xy(c), xy(b)));
                if turn <= eps {
                    continue; // a reflex or collinear corner is no ear
                }
                let inside = left.iter().any(|&v| v != a && v != b && v != c && in_triangle(xy(v), xy(a), xy(b), xy(c), eps));
                if !inside {
                    out.push([p(a), p(b), p(c)]);
                    left.remove(k);
                    clipped = true;
                    break;
                }
            }
            if !clipped {
                return None;
            }
        }
        let (a, b, c) = (left[0], left[1], left[2]);
        if cross(sub(xy(b), xy(a)), sub(xy(c), xy(b))) > eps {
            out.push([p(a), p(b), p(c)]);
        }
        Some(out)
    }
}

/// Whether `q` lies in the counter-clockwise triangle `a`, `b`, `c` or on its border.
fn in_triangle(q: P2, a: P2, b: P2, c: P2, eps: f64) -> bool {
    cross(sub(b, a), sub(q, a)) >= -eps && cross(sub(c, b), sub(q, b)) >= -eps && cross(sub(a, c), sub(q, c)) >= -eps
}

/// How far the cap plug pokes out past the recognised part's side and top faces: a cut tool whose
/// faces lie exactly on the target's fails SolidCraft's boolean ("another entity is already
/// related"), so the plug's shell is overshot by a hair. Outside the part the cut result — and the
/// deviation report — are unchanged; the plug's volume grows by well under the volume gate's 1%.
const CAP_OVERSHOOT: f64 = 0.001;

/// The vertical strip over the ring `ring` (xy points) from `z0` to `z1`: one quad per edge, each
/// normal pointing away from `centroid`.
fn strip_quads(ring: &[[f64; 2]], z0: f64, z1: f64, centroid: [f64; 2]) -> Vec<Triangle> {
    let n = ring.len();
    let mut out = Vec::with_capacity(2 * n);
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        let mut quad = vec![[[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1]], [[a[0], a[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]]];
        let nrm = crate::mesh::cross(crate::mesh::sub(quad[0][1], quad[0][0]), crate::mesh::sub(quad[0][2], quad[0][0]));
        let mid = [a[0].midpoint(b[0]) - centroid[0], a[1].midpoint(b[1]) - centroid[1]];
        if nrm[0] * mid[0] + nrm[1] * mid[1] < 0.0 {
            quad = quad.iter().map(|t| [t[0], t[2], t[1]]).collect();
        }
        out.extend(quad);
    }
    out
}

/// The planar annulus at height `z` between the outer loop `outer` and the inner loop `inner`
/// (welded vertex ids, both star-shaped about their centroid): triangulated by walking both loops
/// by angle about the centroid and connecting the two chains, each triangle counter-clockwise
/// (normal +Z). `None` when a loop is too short.
#[allow(clippy::many_single_char_names)] // the loops o, i, their sizes n, m, the angle a, the point p
fn annulus(points: &[Vec3], outer: &[u32], inner: &[u32], z: f64) -> Option<Vec<Triangle>> {
    if outer.len() < 3 || inner.is_empty() {
        return None;
    }
    let xy = |v: u32| [points[v as usize][0], points[v as usize][1]];
    let (cx, cy) = (
        outer.iter().map(|&v| xy(v)[0]).sum::<f64>() / outer.len() as f64,
        outer.iter().map(|&v| xy(v)[1]).sum::<f64>() / outer.len() as f64,
    );
    let ang = |v: u32| (xy(v)[1] - cy).atan2(xy(v)[0] - cx);
    let mut o: Vec<u32> = outer.to_vec();
    o.sort_by(|&a, &b| ang(a).partial_cmp(&ang(b)).unwrap_or(std::cmp::Ordering::Equal));
    let mut i: Vec<u32> = inner.to_vec();
    i.sort_by(|&a, &b| ang(a).partial_cmp(&ang(b)).unwrap_or(std::cmp::Ordering::Equal));
    let unwrap = |v: Vec<f64>| {
        let mut out = v;
        for k in 1..out.len() {
            while out[k] < out[k - 1] {
                out[k] += std::f64::consts::TAU;
            }
        }
        out
    };
    let ao = unwrap((0..o.len()).map(|k| ang(o[k])).collect());
    let ai = unwrap((0..i.len()).map(|k| ang(i[k])).collect());
    let p = |v: u32| [points[v as usize][0], points[v as usize][1], z];
    let (n, m) = (o.len(), i.len());
    let mut out = Vec::with_capacity(n + m);
    let (mut oi, mut ii) = (0_usize, 0_usize);
    while oi < n || ii < m {
        let next_o = if oi + 1 < n { ao[oi + 1] } else { ao[0] + std::f64::consts::TAU };
        let next_i = if ii + 1 < m { ai[ii + 1] } else { ai[0] + std::f64::consts::TAU };
        let tri = if oi < n && (ii >= m || next_o <= next_i) {
            oi += 1;
            [p(o[oi - 1]), p(o[oi % n]), p(i[ii % m])]
        } else {
            ii += 1;
            [p(i[ii - 1]), p(i[ii % m]), p(o[oi % n])]
        };
        let area2 = cross(sub([tri[1][0], tri[1][1]], [tri[0][0], tri[0][1]]), sub([tri[2][0], tri[2][1]], [tri[0][0], tri[0][1]]));
        out.push(if area2 >= 0.0 { tri } else { [tri[0], tri[2], tri[1]] });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printables(name: &str) -> Mesh {
        let path = format!("{}/../../plugin/revmesh/tests/printables/{name}.stl", env!("CARGO_MANIFEST_DIR"));
        crate::stl::parse(&std::fs::read(&path).expect("reads")).expect("parses")
    }

    /// Every edge of `mesh` is run once each way: the mesh is closed and consistently oriented.
    fn closed(mesh: &Mesh) -> bool {
        let key = |p: Vec3| p.map(f64::to_bits);
        let mut edges: HashMap<([u64; 3], [u64; 3]), i32> = HashMap::new();
        for t in &mesh.triangles {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += if a < b { 1 } else { -1 };
            }
        }
        edges.values().all(|&n| n == 0)
    }

    /// A non-conical stepped through-hole (an intermediate annular shoulder) is one
    /// through-opening plugged whole, not split into two unreachable runs: the shoulder is
    /// recognised as a shoulder because the wall run across it reaches the opposite face.
    #[test]
    fn a_stepped_through_hole_is_one_opening_across_its_shoulder() {
        let outer = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]];
        let hole = |half: f64| {
            vec![[15.0 - half, 15.0 - half], [15.0 + half, 15.0 - half], [15.0 + half, 15.0 + half], [15.0 - half, 15.0 + half]]
        };
        let strip_cap = |m: &Mesh, z: f64| -> Vec<Triangle> {
            m.triangles.iter().filter(|t| t.iter().all(|p| (p[2] - z).abs() <= 1e-9)).copied().collect()
        };
        let top_band = crate::synth::prism(&outer, &[hole(4.0)], 4.0, [0.0, 0.0, 4.0]);
        let top_cap = strip_cap(&top_band, 4.0);
        let bottom_band = crate::synth::prism(&outer, &[hole(2.0)], 4.0, [0.0, 0.0, 0.0]);
        let bottom_cap = strip_cap(&bottom_band, 4.0);
        let mut tris: Vec<Triangle> = top_band
            .triangles
            .iter()
            .filter(|t| !top_cap.contains(t))
            .chain(bottom_band.triangles.iter().filter(|t| !bottom_cap.contains(t)))
            .copied()
            .collect();
        // the shoulder at z = 4: the square annulus between the 8x8 and the 4x4 hole (normal +Z)
        let (o, i) = (hole(4.0), hole(2.0));
        for k in 0..4 {
            let (o0, o1) = (o[k], o[(k + 1) % 4]);
            let (i0, i1) = (i[k], i[(k + 1) % 4]);
            let at = |p: P2| [p[0], p[1], 4.0];
            tris.push([at(i0), at(o0), at(o1)]);
            tris.push([at(i0), at(o1), at(i1)]);
        }
        let mesh = Mesh::new(tris);
        assert!(closed(&mesh), "the stepped hole's mesh is closed");
        let found = openings(&mesh).expect("openings");
        assert_eq!(found.openings.len(), 1, "one opening across the shoulder: {found:?}");
        let o = &found.openings[0];
        assert!(o.top.is_some() && o.bottom.is_some() && o.floor.is_none(), "a through-opening, not a pocket: {o:?}");
        assert!(o.walls.len() > 8, "the shoulder facets are part of the opening: {}", o.walls.len());
        let (plugged, plugs) = found.plug(&mesh, &[0], false).expect("plugs");
        assert!(closed(&plugged), "the plugged mesh is closed across the shoulder");
        assert_eq!(plugs.len(), 1);
        assert!(closed(&plugs[0]), "the plug is closed across the shoulder");
    }

    /// A three-stage stepped through-hole (two intermediate shoulders) is still one opening: the
    /// adjacent run at the first shoulder ends at the second one, so the merge has to traverse
    /// both shoulders to reach the opposite face.
    #[test]
    fn a_three_stage_stepped_hole_merges_across_both_shoulders() {
        let outer = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]];
        let hole = |half: f64| {
            vec![[15.0 - half, 15.0 - half], [15.0 + half, 15.0 - half], [15.0 + half, 15.0 + half], [15.0 - half, 15.0 + half]]
        };
        let keep = |m: &Mesh, drop: &[f64]| -> Vec<Triangle> {
            m.triangles.iter().filter(|t| !drop.iter().any(|&z| t.iter().all(|p| (p[2] - z).abs() <= 1e-9))).copied().collect()
        };
        let mut tris = keep(&crate::synth::prism(&outer, &[hole(5.0)], 3.0, [0.0, 0.0, 5.0]), &[5.0]);
        tris.extend(keep(&crate::synth::prism(&outer, &[hole(3.0)], 3.0, [0.0, 0.0, 2.0]), &[2.0, 5.0]));
        tris.extend(keep(&crate::synth::prism(&outer, &[hole(1.0)], 2.0, [0.0, 0.0, 0.0]), &[2.0]));
        let shoulder = |tris: &mut Vec<Triangle>, outer: &[P2], inner: &[P2], z: f64| {
            for k in 0..4 {
                let (o0, o1) = (outer[k], outer[(k + 1) % 4]);
                let (i0, i1) = (inner[k], inner[(k + 1) % 4]);
                let at = |p: P2| [p[0], p[1], z];
                tris.push([at(i0), at(o0), at(o1)]);
                tris.push([at(i0), at(o1), at(i1)]);
            }
        };
        shoulder(&mut tris, &hole(5.0), &hole(3.0), 5.0);
        shoulder(&mut tris, &hole(3.0), &hole(1.0), 2.0);
        let mesh = Mesh::new(tris);
        assert!(closed(&mesh), "the three-stage hole's mesh is closed");
        let found = openings(&mesh).expect("one opening across both shoulders");
        assert_eq!(found.openings.len(), 1, "{found:?}");
        let o = &found.openings[0];
        assert!(o.top.is_some() && o.bottom.is_some() && o.floor.is_none(), "a through-opening: {o:?}");
        let (plugged, plugs) = found.plug(&mesh, &[0], false).expect("plugs");
        assert!(closed(&plugged) && plugs.len() == 1 && closed(&plugs[0]), "one closed plug across both shoulders");
    }

    /// A floor with two separate through-bores is no shoulder between exactly two runs: merging
    /// both bore runs would cap only one bottom opening and leave the plug and plugged mesh open.
    #[test]
    fn a_floor_with_two_through_bores_is_not_merged() {
        let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        let square = |cx: f64, cy: f64, half: f64| {
            vec![[cx - half, cy - half], [cx + half, cy - half], [cx + half, cy + half], [cx - half, cy + half]]
        };
        let (mouth, bore1, bore2) = (square(20.0, 20.0, 7.0), square(16.0, 20.0, 2.0), square(24.0, 20.0, 2.0));
        let at = |p: P2, z: f64| [p[0], p[1], z];
        let mut tris: Vec<Triangle> = Vec::new();
        for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&mouth)) {
            tris.push([at(a, 8.0), at(b, 8.0), at(c, 8.0)]);
        }
        for [a, b, c] in crate::synth::triangulate(&outline, &[bore1.clone(), bore2.clone()]) {
            tris.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        for [a, b, c] in crate::synth::triangulate(&mouth, &[bore1.clone(), bore2.clone()]) {
            tris.push([at(a, 4.0), at(b, 4.0), at(c, 4.0)]);
        }
        let wall = |tris: &mut Vec<Triangle>, ring: &[P2], z0: f64, z1: f64| {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                tris.extend([[at(a, z0), at(b, z0), at(b, z1)], [at(a, z0), at(b, z1), at(a, z1)]]);
            }
        };
        let reversed = |ring: &[P2]| ring.iter().rev().copied().collect::<Vec<P2>>();
        wall(&mut tris, &outline, 0.0, 8.0);
        wall(&mut tris, &reversed(&mouth), 4.0, 8.0);
        wall(&mut tris, &reversed(&bore1), 0.0, 4.0);
        wall(&mut tris, &reversed(&bore2), 0.0, 4.0);
        let mesh = Mesh::new(tris);
        assert!(closed(&mesh), "the two-bore floor's mesh is closed");
        let found = openings(&mesh);
        let merged = found.as_ref().map_or(0, |f| f.openings.iter().filter(|o| o.top.is_some() && o.bottom.is_some()).count());
        assert_eq!(merged, 0, "no through-opening is merged across a floor with two bores: {found:?}");
    }

    /// The mending plate's four countersinks taper right through it: each is one opening, plugged
    /// by a closed plug of exactly its volume, and the plugged mesh is a plain plate.
    #[test]
    fn tapered_openings_are_plugged_exactly() {
        let mesh = printables("mending-plate");
        let found = openings(&mesh).expect("openings");
        assert_eq!(found.openings.len(), 4);
        assert!(found.openings.iter().all(|o| !o.square && o.top.as_ref().map(Vec::len) == o.bottom.as_ref().map(Vec::len)));
        let partial = recognize_partially(&mesh).expect("recognised once plugged");
        let Recognition::Plate { plate, .. } = &partial.recognition else { panic!("a plate") };
        assert_eq!((plate.x, plate.y, plate.z, plate.holes.len()), (90.0, 16.0, 3.0, 0));
        assert_eq!(partial.plugs.len(), 4);
        assert!(closed(&partial.plugged), "the plugged mesh is closed");
        for plug in &partial.plugs {
            assert!(closed(plug), "a plug is closed");
            assert!(plug.volume() > 0.0, "a plug faces outwards");
        }
        let plugs: f64 = partial.plugs.iter().map(Mesh::volume).sum();
        assert!((plate.volume() - plugs - mesh.volume()).abs() < 1e-6 * mesh.volume(), "{} - {plugs} vs {}", plate.volume(), mesh.volume());
    }

    /// Far from the origin the caps are the same: the tolerance follows the ring's size, not its
    /// distance from the origin, so no curved corner is taken for a straight one.
    #[test]
    fn plugs_far_from_the_origin_are_the_same() {
        let mesh = printables("mending-plate");
        let far = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0] + 1e6, p[1] + 1e6, p[2]])).collect());
        let near_found = openings(&mesh).expect("openings");
        let far_found = openings(&far).expect("openings far away");
        let all: Vec<usize> = (0..near_found.openings.len()).collect();
        let (_, near_plugs) = near_found.plug(&mesh, &all, false).expect("plugged");
        let (plugged, far_plugs) = far_found.plug(&far, &all, false).expect("plugged far away");
        assert!(closed(&plugged));
        for (n, f) in near_plugs.iter().zip(&far_plugs) {
            assert_eq!(n.triangles.len(), f.triangles.len());
            assert!((n.volume() - f.volume()).abs() < 1e-6 * n.volume(), "{} vs {}", n.volume(), f.volume());
        }
    }

    /// A 60 x 60 x 6 plate with one hole at (30, 30) whose wall tapers in a curve, no straight cone
    /// (its middle ring at z = 3 lies 0.2 mm outside the cone from the Ø12 mouth to the Ø8 bore) —
    /// a tapered opening, still plugged on the partial path (a straight cone through would be a
    /// countersink, roadmap 8.4).
    #[allow(clippy::many_single_char_names)] // n and the corners a, b, c, d, as in the geometry
    fn tapered_hole_plate() -> Mesh {
        let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
        let ring = |r: f64| -> Vec<P2> {
            (0..32usize)
                .map(|i| {
                    let a = 2.0 * std::f64::consts::PI * i as f64 / 32.0;
                    [30.0 + r * a.cos(), 30.0 + r * a.sin()]
                })
                .collect()
        };
        let (mouth, mid, bore) = (ring(6.0), ring(5.2), ring(4.0));
        let at = |p: P2, z: f64| [p[0], p[1], z];
        let mut triangles: Vec<Triangle> = Vec::new();
        for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&mouth)) {
            triangles.push([at(a, 6.0), at(b, 6.0), at(c, 6.0)]);
        }
        for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&bore)) {
            triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        let mut wall = |lower: &[P2], upper: &[P2], lo: f64, hi: f64| {
            let n = lower.len();
            for i in 0..n {
                let (a, b, c, d) = (at(lower[i], lo), at(lower[(i + 1) % n], lo), at(upper[(i + 1) % n], hi), at(upper[i], hi));
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        };
        wall(&outline, &outline, 0.0, 6.0);
        let reversed = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
        wall(&reversed(&bore), &reversed(&mid), 0.0, 3.0);
        wall(&reversed(&mid), &reversed(&mouth), 3.0, 6.0);
        Mesh::new(triangles)
    }

    /// The import writes the partial part as the plate's history and one cut per plug, and the
    /// convert command's `whole_only` keeps the part a mesh as before.
    #[test]
    fn the_import_cuts_each_plug_and_whole_only_keeps_the_mesh() {
        let mesh = tapered_hole_plate();
        let result = crate::import::import_mesh(&mesh, "tapered-hole-plate.stl", &crate::ImportOptions::default());
        assert!(!crate::import::design_is_mesh_body(&result.design));
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let cut = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Unrecognised1").expect("the cut");
        assert_eq!(
            (cut["type"].as_str(), cut["target"].as_str(), cut["operation"].as_str()),
            (Some("combine"), Some("Body1"), Some("cut"))
        );
        assert!(result.report.items.iter().any(|i| i.code == "revmesh.partial"), "{:?}", result.report);
        // The cuts give the mesh's volume back exactly: no smoothing note for the plugs' volume.
        assert!(!result.report.items.iter().any(|i| i.code == "revmesh.smoothed"), "{:?}", result.report);
        let whole = crate::ImportOptions { whole_only: true, ..crate::ImportOptions::default() };
        let kept = crate::import::import_mesh(&mesh, "tapered-hole-plate.stl", &whole);
        assert!(crate::import::design_is_mesh_body(&kept.design));
    }

    /// A 60 x 40 x 6 plate with one drafted pocket at (30, 20): the mouth is 20 x 12 at the top
    /// face (z = 6), the floor 14 x 8 at z = 2, so the walls taper — the `cuts/inside` shape the
    /// combined recogniser refuses. The pocket is one opening with a floor; plugged, the mesh is
    /// the plain plate, and the plug is exactly the pocket's volume.
    #[allow(clippy::many_single_char_names)] // n and the corners a, b, c, d, as in the geometry
    fn drafted_pocket_plate() -> Mesh {
        let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
        let mouth = vec![[20.0, 14.0], [40.0, 14.0], [40.0, 26.0], [20.0, 26.0]];
        let floor = vec![[23.0, 17.0], [37.0, 17.0], [37.0, 23.0], [23.0, 23.0]];
        let at = |p: P2, z: f64| [p[0], p[1], z];
        let mut triangles: Vec<Triangle> = Vec::new();
        for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&mouth)) {
            triangles.push([at(a, 6.0), at(b, 6.0), at(c, 6.0)]);
        }
        for [a, b, c] in crate::synth::triangulate(&outline, &[]) {
            triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        for [a, b, c] in crate::synth::triangulate(floor.as_slice(), &[]) {
            triangles.push([at(a, 2.0), at(b, 2.0), at(c, 2.0)]);
        }
        let mut wall = |lower: &[P2], upper: &[P2], lo: f64, hi: f64| {
            let n = lower.len();
            for i in 0..n {
                let (a, b, c, d) = (at(lower[i], lo), at(lower[(i + 1) % n], lo), at(upper[(i + 1) % n], hi), at(upper[i], hi));
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        };
        wall(&outline, &outline, 0.0, 6.0);
        let reversed = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
        wall(&reversed(&floor), &reversed(&mouth), 2.0, 6.0);
        Mesh::new(triangles)
    }

    #[test]
    fn a_drafted_pocket_is_plugged_exactly() {
        let mesh = drafted_pocket_plate();
        let found = openings(&mesh).expect("the pocket");
        assert_eq!(found.openings.len(), 1, "{found:?}");
        let o = &found.openings[0];
        assert!(!o.square, "the drafted walls are not square");
        assert!(o.top.is_some() && o.bottom.is_none() && o.floor.is_some(), "{o:?}");
        let (plugged, plugs) = found.plug(&mesh, &[0], false).expect("plugged");
        assert!(closed(&plugged), "the plugged mesh is closed");
        assert_eq!(plugs.len(), 1);
        assert!(closed(&plugs[0]) && plugs[0].volume() > 0.0, "the plug is closed and faces outwards");
        let partial = recognize_partially(&mesh).expect("recognised once plugged");
        let Recognition::Plate { plate, .. } = &partial.recognition else { panic!("a plate") };
        assert_eq!((plate.x, plate.y, plate.z), (60.0, 40.0, 6.0));
        let plugs_vol: f64 = partial.plugs.iter().map(Mesh::volume).sum();
        assert!(
            (plate.volume() - plugs_vol - mesh.volume()).abs() < 1e-6 * mesh.volume(),
            "{} - {plugs_vol} vs {}",
            plate.volume(),
            mesh.volume()
        );
    }

    /// A part without openings, and a part the recognisers read anyway, are no partial case.
    #[test]
    fn no_opening_no_partial() {
        assert!(recognize_partially(&crate::mesh::tests::tetrahedron(10.0)).is_none());
        let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
        assert!(openings(&crate::synth::prism(&outline, &[], 6.0, [0.0; 3])).is_none());
        // A square hole is an opening with square walls; the plate is recognised without it.
        let hole = vec![[20.0, 10.0], [40.0, 10.0], [40.0, 30.0], [20.0, 30.0]];
        let plate = crate::synth::prism(&outline, &[hole], 6.0, [0.0; 3]);
        let found = openings(&plate).expect("the hole");
        assert_eq!(found.openings.len(), 1);
        assert!(found.openings[0].square);
        assert!(found.cap.is_none(), "a plain prism has no cap");
    }

    /// A clockwise ring is no ear-clippable cap; a square with a collinear corner is covered by
    /// triangles of its area, none of them empty, the collinear corner kept.
    #[test]
    fn caps_cover_their_ring() {
        let points = vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
        let o = Openings { points, openings: Vec::new(), cap: None, tol: 1e-4 };
        let cap = o.cap(&[0, 1, 2, 3, 4]).expect("capped");
        assert_eq!(cap.len(), 3, "{cap:?}");
        // The collinear corner is a corner of a triangle, so the cap meets its ring edge for edge.
        assert!(cap.iter().any(|t| t.contains(&[5.0, 0.0, 0.0])));
        let area: f64 = cap.iter().map(|t| crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]))[2] / 2.0).sum();
        assert!((area - 100.0).abs() < 1e-9);
        assert!(cap.iter().all(|t| crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]))[2] > 0.0));
        assert!(o.cap(&[4, 3, 2, 1, 0]).is_none());
    }

    /// A top-edge round the recogniser refuses (its radius differs from the corner rounds, so the
    /// corner blend is no sphere octant, roadmap 8.4) still falls back to partial: the outer wall
    /// run's top and bottom border loops differ, so it is a cap. Plugged, the mesh is a plain
    /// plate (with rounded corners in plan and its hole), and the plug is the rounded-off volume
    /// between the ideal prism and the band.
    #[test]
    fn a_refused_top_edge_round_is_plugged_as_a_cap() {
        let spec = crate::recognize::PlateSpec {
            x: 80.0,
            y: 50.0,
            z: 5.0,
            holes: vec![crate::recognize::HoleSpec { x: 40.0, y: 25.0, d: 5.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: vec![2.0; 4],
            edge_fillet_r: None,
            top_edge_fillet: Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [true; 4], chamfer: false }),
            bottom_edge_fillet: None,
        };
        let mesh = crate::synth::plate(&spec, 32, [0.0; 3]);
        assert!(!matches!(recognize(&mesh), Recognition::Plate { .. }), "the recogniser refuses the mismatched round");
        let found = openings(&mesh).expect("features");
        assert_eq!(found.openings.len(), 1, "the hole");
        assert!(found.cap.is_some(), "the outer run is a cap");
        let partial = recognize_partially(&mesh).expect("recognised once capped");
        let Recognition::Plate { plate, .. } = &partial.recognition else { panic!("a plate") };
        assert_eq!((plate.x, plate.y, plate.z, plate.holes.len(), plate.outline_fillet_rs.clone()), (80.0, 50.0, 5.0, 1, vec![2.0; 4]));
        assert_eq!(partial.plugs.len(), 1, "only the cap is plugged; the hole stays parametric");
        assert!(closed(&partial.plugged), "the plugged mesh is closed");
        let plug = &partial.plugs[0];
        assert!(closed(plug) && plug.volume() > 0.0, "a closed plug facing outwards");
        let plugs: f64 = partial.plugs.iter().map(Mesh::volume).sum();
        // The plug tiles the ideal prism with the mesh — up to the overshoot shell (CAP_OVERSHOOT
        // past the part's side and top, a hair of the plug's volume): plugged ≈ mesh + plug.
        assert!(
            (partial.plugged.volume() - mesh.volume() - plugs).abs() < 0.02 * plugs,
            "{} + {plugs} vs {}",
            mesh.volume(),
            partial.plugged.volume()
        );
        // Against the analytic plate the gate is the volume check's own (the mesh's holes and
        // corner rounds are faceted, the plate's are true circles).
        assert!(crate::check::volume_matches(plate.volume() - plugs, mesh.volume()));
    }

    /// The flat mending plate's top-edge round (r = 2 mm, matching the corner rounds) is recognised
    /// whole since roadmap 8.4: the import is a parametric plate with a `FilletTop1`, no cut of the
    /// mesh's own facets.
    #[test]
    fn the_flat_mending_plate_imports_whole_with_its_top_edge_round() {
        let mesh = printables("flat-mending-plate-4x20x60");
        let result = crate::import::import_mesh(&mesh, "flat-mending-plate-4x20x60.stl", &crate::ImportOptions::default());
        assert!(!crate::import::design_is_mesh_body(&result.design));
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let names: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str()).collect();
        assert!(names.contains(&"FilletTop1"), "FilletTop1 in {names:?}");
        assert!(names.iter().any(|n| n.starts_with("HoleRow")), "the holes are parametric: {names:?}");
        assert!(!names.iter().any(|n| n.starts_with("Unrecognised")), "no mesh cut: {names:?}");
        assert!(!result.report.items.iter().any(|i| i.code == "revmesh.partial"), "{:?}", result.report);
    }
}
