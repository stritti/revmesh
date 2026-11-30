//! Partial recognition (roadmap 8.2): a part the recognisers refuse because of one opening they
//! do not know yet — a tapered hole, a countersink running right through — is not kept whole as a
//! mesh. The opening is plugged in a copy of the mesh, the plugged part is recognised as usual,
//! and the opening comes back as a cut of its own facets: a `mesh_import` of the plug, turned into
//! a solid (`mesh_convert`) and cut from the recognised body (`combine`).
//!
//! An opening here is a run of wall facets joining one hole loop in the top face (along Z) to one
//! in the bottom face, touching nothing else. The plug is exactly the opening's volume — its walls
//! turned inside out and capped flat at both faces — so the part is still exact: the recognised
//! volume less the plugs' must match the mesh within [`crate::check::MAX_VOLUME_ERROR`]. The cuts
//! are not parametric: they stay where they are in the file when the part's parameters change,
//! and the import report says so.

use std::collections::HashMap;

use crate::geom2d::{P2, cross, signed_area, sub};
use crate::mesh::{Mesh, Triangle, Vec3};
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

/// Recognises `mesh` with its unknown openings plugged: first only the openings whose walls are
/// not square to the faces (the ones a prism recogniser cannot read), then every opening. `None`
/// when the mesh has no opening, plugging does not make it recognisable, or the result would be
/// slanted (kept as a mesh anyway), and for meshes above `MAX_ROTATED_TRIANGLES`.
#[must_use]
pub fn recognize_partially(mesh: &Mesh) -> Option<Partial> {
    // Each try recognises the whole part once more; above the rotated-axis ceiling that would
    // double an import that already took long.
    if mesh.triangles.len() > crate::recognize::MAX_ROTATED_TRIANGLES {
        return None;
    }
    let found = openings(mesh)?;
    let slanted: Vec<usize> = (0..found.openings.len()).filter(|&i| !found.openings[i].square).collect();
    let all: Vec<usize> = (0..found.openings.len()).collect();
    for chosen in [slanted, all] {
        if chosen.is_empty() || chosen.len() > MAX_PLUGS {
            continue;
        }
        let Some((plugged, plugs)) = found.plug(mesh, &chosen) else { continue };
        match recognize(&plugged) {
            Recognition::Unrecognized { .. } | Recognition::Slanted { .. } => {}
            recognition => return Some(Partial { recognition, plugs, plugged }),
        }
    }
    None
}

/// One opening: the indices of its wall facets and its two loops (welded vertex ids, in the order
/// the top and bottom faces' own facets run along them).
#[derive(Debug)]
struct Opening {
    walls: Vec<usize>,
    top: Vec<u32>,
    bottom: Vec<u32>,
    /// Whether every wall facet stands square to the faces (a prism's hole or cut-out).
    square: bool,
}

/// The openings found in a mesh, with the welded vertices their loops refer to.
#[derive(Debug)]
struct Openings {
    points: Vec<Vec3>,
    openings: Vec<Opening>,
}

/// Which face of the part along Z a facet lies in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Wall,
}

fn normal(t: &Triangle) -> Vec3 {
    let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
    let l = crate::mesh::length(n);
    if l > 0.0 { n.map(|c| c / l) } else { [0.0; 3] }
}

/// The through-openings of `mesh` along Z (see the module docs), or `None` when it has none.
#[allow(clippy::cast_possible_truncation)] // welded vertex ids and facet indices fit in u32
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
    let mut openings = Vec::new();
    for run in runs {
        // The run's border: each of its edges whose other facet is a face's, as that facet runs it.
        let mut top: HashMap<u32, u32> = HashMap::new();
        let mut bottom: HashMap<u32, u32> = HashMap::new();
        let mut closed = true;
        for &i in &run {
            let t = tris[i];
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                match by_edge.get(&(b, a)).map(|&j| side[j]) {
                    Some(Side::Wall) => {}
                    Some(Side::Top) => closed &= top.insert(b, a).is_none(),
                    Some(Side::Bottom) => closed &= bottom.insert(b, a).is_none(),
                    None => closed = false,
                }
            }
        }
        if !closed {
            continue;
        }
        let (Some(top), Some(bottom)) = (single_loop(&top), single_loop(&bottom)) else { continue };
        // A hole in the top face runs clockwise seen from +Z (the face's outer border runs
        // counter-clockwise); the bottom face's facets face -Z, so its hole runs counter-clockwise.
        let area = |l: &[u32]| signed_area(&l.iter().map(|&v| xy(v)).collect::<Vec<_>>());
        if area(&top) >= 0.0 || area(&bottom) <= 0.0 {
            continue; // the part's outer walls, not an opening
        }
        let square = run.iter().all(|&i| normal(&mesh.triangles[i])[2].abs() <= 1e-9);
        openings.push(Opening { walls: run, top, bottom, square });
    }
    if openings.is_empty() { None } else { Some(Openings { points, openings }) }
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
    /// `mesh` with the openings `chosen` plugged, and one closed plug per opening: its walls
    /// turned inside out and capped at both faces. `None` when a loop cannot be capped.
    fn plug(&self, mesh: &Mesh, chosen: &[usize]) -> Option<(Mesh, Vec<Mesh>)> {
        let mut dropped = vec![false; mesh.triangles.len()];
        let mut caps: Vec<Triangle> = Vec::new();
        let mut plugs = Vec::new();
        for &i in chosen {
            let o = &self.openings[i];
            // The top hole runs clockwise: reversed it is the cap's counter-clockwise outline
            // (normal +Z). The bottom hole runs counter-clockwise: its cap is turned over (-Z).
            let mut top_ring = o.top.clone();
            top_ring.reverse();
            let top = self.cap(&top_ring)?;
            let bottom: Vec<Triangle> = self.cap(&o.bottom)?.into_iter().map(|[a, b, c]| [a, c, b]).collect();
            let mut plug: Vec<Triangle> = o
                .walls
                .iter()
                .map(|&w| {
                    let [a, b, c] = mesh.triangles[w];
                    [a, c, b]
                })
                .collect();
            plug.extend(top.iter().copied());
            plug.extend(bottom.iter().copied());
            for &w in &o.walls {
                dropped[w] = true;
            }
            caps.extend(top);
            caps.extend(bottom);
            plugs.push(Mesh::new(plug));
        }
        let mut triangles: Vec<Triangle> = mesh.triangles.iter().zip(&dropped).filter(|(_, d)| !**d).map(|(t, _)| *t).collect();
        triangles.extend(caps);
        Some((Mesh::new(triangles), plugs))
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

    /// The mending plate's four countersinks taper right through it: each is one opening, plugged
    /// by a closed plug of exactly its volume, and the plugged mesh is a plain plate.
    #[test]
    fn tapered_openings_are_plugged_exactly() {
        let mesh = printables("mending-plate");
        let found = openings(&mesh).expect("openings");
        assert_eq!(found.openings.len(), 4);
        assert!(found.openings.iter().all(|o| !o.square && o.top.len() == o.bottom.len()));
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
        let (_, near_plugs) = near_found.plug(&mesh, &all).expect("plugged");
        let (plugged, far_plugs) = far_found.plug(&far, &all).expect("plugged far away");
        assert!(closed(&plugged));
        for (n, f) in near_plugs.iter().zip(&far_plugs) {
            assert_eq!(n.triangles.len(), f.triangles.len());
            assert!((n.volume() - f.volume()).abs() < 1e-6 * n.volume(), "{} vs {}", n.volume(), f.volume());
        }
    }

    /// The import writes the partial part as the plate's history and one cut per plug, and the
    /// convert command's `whole_only` keeps the part a mesh as before.
    #[test]
    fn the_import_cuts_each_plug_and_whole_only_keeps_the_mesh() {
        let mesh = printables("mending-plate");
        let result = crate::import::import_mesh(&mesh, "mending-plate.stl", &crate::ImportOptions::default());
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
        let kept = crate::import::import_mesh(&mesh, "mending-plate.stl", &whole);
        assert!(crate::import::design_is_mesh_body(&kept.design));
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
    }

    /// A clockwise ring is no ear-clippable cap; a square with a collinear corner is covered by
    /// triangles of its area, none of them empty, the collinear corner kept.
    #[test]
    fn caps_cover_their_ring() {
        let points = vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
        let o = Openings { points, openings: Vec::new() };
        let cap = o.cap(&[0, 1, 2, 3, 4]).expect("capped");
        assert_eq!(cap.len(), 3, "{cap:?}");
        // The collinear corner is a corner of a triangle, so the cap meets its ring edge for edge.
        assert!(cap.iter().any(|t| t.contains(&[5.0, 0.0, 0.0])));
        let area: f64 = cap.iter().map(|t| crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]))[2] / 2.0).sum();
        assert!((area - 100.0).abs() < 1e-9);
        assert!(cap.iter().all(|t| crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]))[2] > 0.0));
        assert!(o.cap(&[4, 3, 2, 1, 0]).is_none());
    }
}
