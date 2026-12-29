use std::f64::consts::PI;

use crate::mesh::{Mesh, Vec3, cross, sub};
use crate::plate::P2;
use crate::plate::geometry::distance;
use crate::recognize::{Blind, HoleHead, HoleSpec, PlateSpec, SideShape};
use crate::synth;

use super::{found, found_layers, plate_reason, reason};

/// A 200 x 200 x 5 mm plate with a 2 mm blind hole 2.5 mm deep, its floor a fan of the rim's
/// corners: every corner between the faces lies on the hole's circle, and the floor is a floor.
#[test]
fn fanned_blind_floors_are_floors() {
    let (z, floor) = (5.0, 2.5);
    let outline = [[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0]];
    let ring = synth::rings(&[HoleSpec { x: 100.0, y: 100.0, d: 2.0, head: None, blind: None }], 16).remove(0);
    let lift = |p: P2, h: f64| [p[0], p[1], h];
    let mut t: Vec<crate::mesh::Triangle> = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&ring)) {
        t.push([lift(a, z), lift(b, z), lift(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, &[]) {
        t.push([lift(a, 0.0), lift(c, 0.0), lift(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.push([lift(a, 0.0), lift(b, 0.0), lift(b, z)]);
        t.push([lift(a, 0.0), lift(b, z), lift(a, z)]);
    }
    let m = ring.len();
    for i in 0..m {
        // The bore, seen from inside the hole, runs clockwise round the rim.
        let (a, b) = (ring[(i + 1) % m], ring[i]);
        t.push([lift(a, floor), lift(b, floor), lift(b, z)]);
        t.push([lift(a, floor), lift(b, z), lift(a, z)]);
    }
    for i in 1..m - 1 {
        t.push([lift(ring[0], floor), lift(ring[i], floor), lift(ring[i + 1], floor)]);
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0);
    let (plate, _) = found(&mesh);
    assert_eq!(plate.holes[0].blind, Some(Blind { depth: 2.5, bottom: false }));
    // Its floor's fan is no through hole's wall.
    assert!((plate.volume() - mesh.volume()).abs() / mesh.volume() < 1e-5);
}

/// A large 8-sided bore whose bottom rim is turned half a step against its top rim: the
/// wall's bottom edges are chords whose middles lie 3 mm inside the circle, cells away from
/// it, and still follow the wall.
#[test]
fn chords_of_independently_meshed_rims_follow_the_bore() {
    let (s, z, r) = (400.0, 5.0, 40.0);
    let outline = [[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]];
    let ring = |phase: f64| -> Vec<P2> {
        (0..8).map(|i| (f64::from(i) + phase) * PI / 4.0).map(|a| [200.0 + r * a.cos(), 200.0 + r * a.sin()]).collect()
    };
    let (top_ring, bottom_ring) = (ring(0.0), ring(0.5));
    let lift = |p: P2, h: f64| [p[0], p[1], h];
    let mut t: Vec<crate::mesh::Triangle> = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&top_ring)) {
        t.push([lift(a, z), lift(b, z), lift(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&bottom_ring)) {
        t.push([lift(a, 0.0), lift(c, 0.0), lift(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.push([lift(a, 0.0), lift(b, 0.0), lift(b, z)]);
        t.push([lift(a, 0.0), lift(b, z), lift(a, z)]);
    }
    for i in 0..8 {
        let (t0, t1, b0) = (top_ring[i], top_ring[(i + 1) % 8], bottom_ring[i]);
        let b_prev = bottom_ring[(i + 7) % 8];
        t.push([lift(t0, z), lift(b0, 0.0), lift(t1, z)]);
        t.push([lift(t0, z), lift(b_prev, 0.0), lift(b0, 0.0)]);
    }
    // Hole walls face the hole's axis, the others away from the plate's middle.
    for tri in &mut t {
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let centre = [
            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
        ];
        let in_bore = tri.iter().all(|p| ((p[0] - 200.0).hypot(p[1] - 200.0) - r).abs() < 1e-6);
        let away = if in_bore { [200.0 - centre[0], 200.0 - centre[1], 0.0] } else { sub(centre, [200.0, 200.0, z / 2.0]) };
        if (in_bore || n[2].abs() < 0.5) && crate::mesh::dot(n, away) < 0.0 {
            tri.swap(1, 2);
        }
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0);
    let walls = {
        let (plate, _) = found(&mesh);
        plate.holes
    };
    assert_eq!(walls.len(), 1);
}

/// A 60 x 40 x 8 plate exported from SolidCraft 0.62 with blind holes from the top (Ø6 x 4,
/// Ø3 x 6) and the bottom (Ø8 x 2.5) and an Ø5 hole through.
#[test]
fn recognises_blind_holes() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/blind-holes.stl")).expect("parses");
    let (plate, _) = found(&mesh);
    let blind = |depth: f64, bottom: bool| Some(Blind { depth, bottom });
    let holes: Vec<(f64, f64, f64, Option<Blind>)> = plate.holes.iter().map(|h| (h.x, h.y, h.d, h.blind)).collect();
    assert_eq!(
        holes,
        [
            (15.0, 20.0, 6.0, blind(4.0, false)),
            (30.0, 20.0, 5.0, None),
            (45.0, 20.0, 8.0, blind(2.5, true)),
            (45.0, 32.0, 3.0, blind(6.0, false))
        ]
    );
    // SolidCraft measured 18,761.748 mm³ for the part it exported.
    assert!((plate.volume() - 18_761.748).abs() < 0.001, "{}", plate.volume());
}

/// A blind hole's floor turned 0.5 mm off level is no floor.
#[test]
fn a_tilted_blind_floor_is_refused() {
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/blind-holes.stl")).expect("parses");
    // Lower the floor corners of the Ø6 hole (at 15, 20; floor 4 mm down) on one side.
    for t in &mut mesh.triangles {
        for p in t.iter_mut() {
            if (p[2] - 4.0).abs() < 1e-4 && p[0] > 15.0 && (p[0] - 15.0).hypot(p[1] - 20.0) < 3.1 {
                p[2] -= 0.5;
            }
        }
    }
    reason(&mesh);
}

/// A closed 60 x 40 x 8 plate with an Ø6 blind hole of `n` corners at (15, 20) from the top,
/// its wall `depth` deep and its end a flat floor or, with `tip`, a cone that far deeper.
fn blind_plate(depth: f64, tip: f64, n: usize) -> Mesh {
    let ring = synth::rings(&[HoleSpec { x: 15.0, y: 20.0, d: 6.0, head: None, blind: None }], n).remove(0);
    let (z, floor) = (8.0, 8.0 - depth);
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let at = |p: P2, h: f64| [p[0], p[1], h];
    let mut triangles = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&ring)) {
        triangles.push([at(a, z), at(b, z), at(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, &[]) {
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    if tip > 0.0 {
        let apex = [15.0, 20.0, floor - tip];
        for i in 0..n {
            triangles.push([at(ring[i], floor), at(ring[(i + 1) % n], floor), apex]);
        }
    } else {
        for [a, b, c] in synth::triangulate(&ring, &[]) {
            triangles.push([at(a, floor), at(b, floor), at(c, floor)]);
        }
    }
    let mut wall = |ring: &[P2], lo: f64, hi: f64| {
        let m = ring.len();
        for i in 0..m {
            let (a, b) = (ring[i], ring[(i + 1) % m]);
            triangles.extend([[at(a, lo), at(b, lo), at(b, hi)], [at(a, lo), at(b, hi), at(a, hi)]]);
        }
    };
    wall(&outline, 0.0, z);
    wall(&ring.iter().rev().copied().collect::<Vec<P2>>(), floor, z);
    Mesh::new(triangles)
}

/// A blind hole of a synthetic mesh, flat-bottomed; one with a drill point is no hole of a plate, but
/// an opening of a layer with a cone below it.
#[test]
fn blind_holes_need_flat_floors() {
    let (plate, _) = found(&blind_plate(4.0, 0.0, 32));
    assert_eq!(plate.holes, [HoleSpec { x: 15.0, y: 20.0, d: 6.0, head: None, blind: Some(Blind { depth: 4.0, bottom: false }) }]);
    let pointed = blind_plate(4.0, 1.8, 32);
    let why = plate_reason(&pointed);
    assert!(why.contains("not a flat plate") || why.contains("flat floor"), "{why}");
    let layers = found_layers(&pointed);
    assert_eq!(layers.bands.iter().map(|b| (b.from, b.to)).collect::<Vec<_>>(), [(0.0, 4.0), (4.0, 8.0)]);
    let SideShape::Cone { from, r, top_r, len, .. } = layers.sides[0].shape else { panic!("{:?}", layers.sides) };
    assert_eq!((layers.sides.len(), from, r, top_r, len), (1, [15.0, 20.0, 4.0], 3.0, 0.0, 1.8));
}

/// A 60 x 40 x 8 plate exported from SolidCraft 0.62 with a counterbore and a countersink on
/// the top face and a counterbore on the bottom face.
#[test]
fn recognises_counterbores_and_countersinks() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/stepped-holes.stl")).expect("parses");
    let (plate, _) = found(&mesh);
    let heads: Vec<(f64, f64, f64, Option<HoleHead>)> = plate.holes.iter().map(|h| (h.x, h.y, h.d, h.head)).collect();
    assert_eq!(
        heads,
        [
            (15.0, 20.0, 5.5, Some(HoleHead::Counterbore { d: 10.0, depth: 3.0, bottom: false })),
            (30.0, 32.0, 4.0, Some(HoleHead::Counterbore { d: 8.0, depth: 2.5, bottom: true })),
            (45.0, 20.0, 6.0, Some(HoleHead::Countersink { d: 12.0, angle: 90.0, bottom: false })),
        ]
    );
    // SolidCraft measured 18,311.518 mm³ for the part it exported.
    assert!((plate.volume() - 18_311.518).abs() < 0.001, "{}", plate.volume());
}

/// A counterbore's floor turned 0.5 mm off level is no floor.
#[test]
fn a_tilted_counterbore_floor_is_refused() {
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/stepped-holes.stl")).expect("parses");
    // Lift the floor corners of the top counterbore (at 15, 20; floor 3 mm down) on one side.
    for t in &mut mesh.triangles {
        for p in t.iter_mut() {
            if (p[2] - 5.0).abs() < 1e-4 && p[0] > 15.0 && (p[0] - 15.0).hypot(p[1] - 20.0) < 5.1 {
                p[2] += 0.5;
            }
        }
    }
    reason(&mesh);
}

/// A 1 mm web left in the counterbored bore (between Z = 2 and Z = 3, two blind holes meeting
/// it from both faces) is no through hole, although every corner of its two disks lies on the
/// bore's circle. Its volume is below the 1 % the volume check would notice.
#[test]
fn a_web_across_a_counterbored_bore_is_refused() {
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/stepped-holes.stl")).expect("parses");
    let centre = [15.0, 20.0];
    let mut rim: Vec<P2> = Vec::new();
    for p in mesh.triangles.iter().flatten() {
        let q = [p[0], p[1]];
        if (distance(q, centre) - 2.75).abs() < 1e-3 && !rim.iter().any(|r| distance(*r, q) < 1e-6) {
            rim.push(q);
        }
    }
    rim.sort_by(|a, b| (a[1] - centre[1]).atan2(a[0] - centre[0]).total_cmp(&(b[1] - centre[1]).atan2(b[0] - centre[0])));
    assert!(rim.len() > 8, "{}", rim.len());
    for i in 1..rim.len() - 1 {
        let (a, b, c) = (rim[0], rim[i], rim[i + 1]);
        mesh.triangles.push([[a[0], a[1], 3.0], [b[0], b[1], 3.0], [c[0], c[1], 3.0]]);
        mesh.triangles.push([[a[0], a[1], 2.0], [c[0], c[1], 2.0], [b[0], b[1], 2.0]]);
    }
    reason(&mesh);
}

/// A closed 60 x 60 x 8 plate with one hole at (30, 30): an Ø`bore` bore and an
/// Ø`head` x `depth` counterbore from the top, each a polygon of `n` corners. With `split`,
/// the first facet pair of the bore's and of the counterbore's wall is split where the two
/// meet, as an exporter refining a mesh would: the new corner lies on the chord. `twist` turns
/// the bore's upper rim (at the floor) by that angle about the hole's axis.
fn counterbored(bore: f64, head: f64, depth: f64, n: usize, split: bool, twist: f64) -> Mesh {
    let ring = |d: f64| synth::rings(&[HoleSpec { x: 30.0, y: 30.0, d, head: None, blind: None }], n).remove(0);
    let (bore_ring, head_ring) = (ring(bore), ring(head));
    let (sin, cos) = twist.sin_cos();
    let turned: Vec<P2> = bore_ring
        .iter()
        .map(|p| [30.0 + (p[0] - 30.0) * cos - (p[1] - 30.0) * sin, 30.0 + (p[0] - 30.0) * sin + (p[1] - 30.0) * cos])
        .collect();
    let (z, floor) = (8.0, 8.0 - depth);
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
    let at = |p: P2, h: f64| [p[0], p[1], h];
    let mut triangles = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&head_ring)) {
        triangles.push([at(a, z), at(b, z), at(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&bore_ring)) {
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for [a, b, c] in synth::triangulate(&head_ring, std::slice::from_ref(&turned)) {
        triangles.push([at(a, floor), at(b, floor), at(c, floor)]);
    }
    // A wall from `lower` up to `upper`, two loops of corners that match one for one.
    let mut wall = |lower: &[P2], upper: &[P2], lo: f64, hi: f64, split: bool| {
        let n = lower.len();
        for i in 0..n {
            let (a, b, c, d) = (at(lower[i], lo), at(lower[(i + 1) % n], lo), at(upper[(i + 1) % n], hi), at(upper[i], hi));
            if split && i == 0 {
                let m = [f64::midpoint(a[0], c[0]), f64::midpoint(a[1], c[1]), f64::midpoint(lo, hi)];
                triangles.extend([[a, b, m], [m, b, c], [a, m, d], [m, c, d]]);
            } else {
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
    };
    wall(&outline, &outline, 0.0, z, false);
    let reversed = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
    wall(&reversed(&bore_ring), &reversed(&turned), 0.0, floor, split);
    wall(&reversed(&head_ring), &reversed(&head_ring), floor, z, split);
    Mesh::new(triangles)
}

fn counterbore_of(mesh: &Mesh) -> Option<HoleHead> {
    let (plate, _) = found(mesh);
    assert_eq!(plate.holes.len(), 1);
    plate.holes[0].head
}

/// The floor of a counterbore only 0.1 mm wider than its 16-cornered bore reaches inside the
/// bore's circle, between the corners of its loop.
#[test]
fn narrow_counterbores_over_coarse_bores() {
    assert_eq!(
        counterbore_of(&counterbored(10.0, 10.2, 3.0, 16, false, 0.0)),
        Some(HoleHead::Counterbore { d: 10.2, depth: 3.0, bottom: false })
    );
}

/// Corners an exporter adds within the facets of a counterbored hole's walls lie on the walls'
/// chords, not on their circles, as with a plain hole.
#[test]
fn subdivided_walls_of_counterbored_holes() {
    let expected = Some(HoleHead::Counterbore { d: 11.0, depth: 3.0, bottom: false });
    assert_eq!(counterbore_of(&counterbored(10.0, 11.0, 3.0, 16, false, 0.0)), expected);
    let split = counterbored(10.0, 11.0, 3.0, 16, true, 0.0);
    assert!((split.volume() - counterbored(10.0, 11.0, 3.0, 16, false, 0.0).volume()).abs() < 1e-9);
    assert_eq!(counterbore_of(&split), expected);
}

/// A counterbored bore whose upper rim is turned 60° against its lower one before the wall
/// joins them narrows in the middle: its facets cut across the bore, although every corner
/// lies on the bore's circle. Turned half a step it is still a bore, as exporters mesh it.
#[test]
fn a_twisted_counterbored_bore_is_refused() {
    let why = reason(&counterbored(5.5, 10.0, 3.0, 32, false, 60_f64.to_radians()));
    assert!(why.contains("not vertical"), "{why}");
    let half_step = Some(HoleHead::Counterbore { d: 10.0, depth: 3.0, bottom: false });
    assert_eq!(counterbore_of(&counterbored(5.5, 10.0, 3.0, 32, false, PI / 32.0)), half_step);
}

/// A closed 60 x 60 x 8 plate with an Ø5.5 bore at (30, 30) under an Ø10 90° countersink, each
/// loop of `n` corners, the bore (both its rims) turned by `twist` against the mouth.
fn countersunk(n: usize, twist: f64) -> Mesh {
    let ring = |d: f64, turn: f64| -> Vec<P2> {
        (0..n).map(|i| 2.0 * PI * i as f64 / n as f64 + turn).map(|a| [30.0 + d / 2.0 * a.cos(), 30.0 + d / 2.0 * a.sin()]).collect()
    };
    let (bore, mouth) = (ring(5.5, twist), ring(10.0, 0.0));
    let (z, cone) = (8.0, 8.0 - 2.25);
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
    let at = |p: P2, h: f64| [p[0], p[1], h];
    let mut triangles = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&mouth)) {
        triangles.push([at(a, z), at(b, z), at(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&bore)) {
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    let mut wall = |lower: &[P2], upper: &[P2], lo: f64, hi: f64| {
        let m = lower.len();
        for i in 0..m {
            let (a, b, c, d) = (at(lower[i], lo), at(lower[(i + 1) % m], lo), at(upper[(i + 1) % m], hi), at(upper[i], hi));
            triangles.extend([[a, b, c], [a, c, d]]);
        }
    };
    wall(&outline, &outline, 0.0, z);
    let reversed = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
    wall(&reversed(&bore), &reversed(&bore), 0.0, cone);
    wall(&reversed(&bore), &reversed(&mouth), cone, z);
    Mesh::new(triangles)
}

/// A countersink's cone joining a mouth and a bore turned a quarter turn apart narrows the
/// hole: its facets cut inside the cone, although their corners lie on it.
#[test]
fn a_twisted_countersink_is_refused() {
    let head = Some(HoleHead::Countersink { d: 10.0, angle: 90.0, bottom: false });
    assert_eq!(counterbore_of(&countersunk(32, 0.0)), head);
    assert_eq!(counterbore_of(&countersunk(32, PI / 32.0)), head);
    reason(&countersunk(32, PI / 2.0));
}

/// A facet of a countersink's cone split into three at its centroid leaves a corner on the
/// facet, inside the cone.
#[test]
fn split_countersink_facets() {
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/stepped-holes.stl")).expect("parses");
    let on_cone = |t: &[Vec3; 3]| {
        t.iter().all(|p| (2.9..6.1).contains(&(p[0] - 45.0).hypot(p[1] - 20.0)) && p[2] > 4.9) && t.iter().any(|p| (p[2] - 8.0).abs() > 0.1)
    };
    let k = mesh.triangles.iter().position(|t| on_cone(t) && t.iter().any(|p| (p[2] - 8.0).abs() < 1e-4)).expect("a cone facet");
    let [a, b, c] = mesh.triangles.swap_remove(k);
    let m = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
    mesh.triangles.extend([[a, b, m], [b, c, m], [c, a, m]]);
    assert_eq!(found(&mesh).0.holes.len(), 3);
}

/// A rim edge of a hole's bottom loop split in the middle (both facets on it) leaves a corner
/// on the edge, inside the circle: the rim stays round.
#[test]
#[allow(clippy::float_cmp)] // the edge corners are the generator output, bit for bit
fn split_hole_rims_stay_round() {
    let expected = PlateSpec {
        x: 60.0,
        y: 60.0,
        z: 8.0,
        holes: vec![HoleSpec { x: 30.0, y: 30.0, d: 10.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mut mesh = synth::plate(&expected, 16, [0.0; 3]);
    let ring = synth::rings(&expected.holes, 16).remove(0);
    let (p, q) = ([ring[0][0], ring[0][1], 0.0], [ring[1][0], ring[1][1], 0.0]);
    let m = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1]), 0.0];
    let mut split = 0;
    mesh.triangles = mesh
        .triangles
        .iter()
        .flat_map(|t| {
            // The facet's corners from the edge's start round to the edge's end, if it has it.
            (0..3).find(|&k| (t[k] == p && t[(k + 1) % 3] == q) || (t[k] == q && t[(k + 1) % 3] == p)).map_or_else(
                || vec![*t],
                |k| {
                    split += 1;
                    let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                    vec![[a, m, c], [m, b, c]]
                },
            )
        })
        .collect();
    assert_eq!(split, 2);
    assert_eq!(found(&mesh).0, expected);
}

/// A 70 x 40 x 8 plate exported from SolidCraft 0.62 with an Ø8 hole whose top rim is rounded
/// with 1.5 mm and an Ø6 hole whose bottom rim is rounded with 1 mm.
#[test]
fn recognises_rounded_hole_rims() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/hole-rims.stl")).expect("parses");
    let (plate, _) = super::found(&mesh);
    let heads: Vec<(f64, Option<crate::recognize::HoleHead>)> = plate.holes.iter().map(|h| (h.d, h.head)).collect();
    assert_eq!(
        heads,
        [
            (8.0, Some(crate::recognize::HoleHead::Round { r: 1.5, bottom: false })),
            (6.0, Some(crate::recognize::HoleHead::Round { r: 1.0, bottom: true })),
        ]
    );
    // SolidCraft measured 21,754.183 mm³ for the part it exported.
    assert!((plate.volume() - 21_754.183).abs() < 0.001, "{}", plate.volume());
}

/// A rounded rim whose corners between the face and the bore are pushed out 0.05 mm lies on
/// neither a quarter circle nor a cone.
#[test]
fn a_bulging_hole_rim_is_refused() {
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/hole-rims.stl")).expect("parses");
    for t in &mut mesh.triangles {
        for p in t.iter_mut() {
            let (dx, dy) = (p[0] - 20.0, p[1] - 20.0);
            let rho = dx.hypot(dy);
            if p[2] > 6.6 && p[2] < 7.9 && rho > 4.05 && rho < 5.45 {
                p[0] = 20.0 + dx * (rho + 0.05) / rho;
                p[1] = 20.0 + dy * (rho + 0.05) / rho;
            }
        }
    }
    super::reason(&mesh);
}

/// A closed 60 x 60 x 8 plate with an Ø20 bore at (30, 30) whose top rim is rounded with
/// `f`, the bore `n` facets round and the round `bands` facets along.
fn rounded_rim_plate(f: f64, n: usize, bands: u32) -> crate::mesh::Mesh {
    use std::f64::consts::PI;
    let profile: Vec<(f64, f64)> =
        (0..=bands).map(|k| f64::from(k) * PI / f64::from(2 * bands)).map(|a| (10.0 + f - f * a.sin(), 8.0 - f + f * a.cos())).collect();
    rim_plate(&profile, n)
}

/// A closed 60 x 60 x 8 plate with an Ø20 bore at (30, 30) whose top rim follows `profile`
/// ((radius, height) from the face down to the bore), the bore `n` facets round.
fn rim_plate(profile: &[(f64, f64)], n: usize) -> crate::mesh::Mesh {
    use std::f64::consts::PI;
    let (z, r) = (8.0, 10.0);
    let ring = |rho: f64| -> Vec<[f64; 2]> {
        (0..n).map(|i| 2.0 * PI * i as f64 / n as f64).map(|a| [30.0 + rho * a.cos(), 30.0 + rho * a.sin()]).collect()
    };
    let f = profile[0].0 - r;
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
    let at = |p: [f64; 2], h: f64| [p[0], p[1], h];
    let mut t = Vec::new();
    let mouth = ring(r + f);
    for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&mouth)) {
        t.push([at(a, z), at(b, z), at(c, z)]);
    }
    let bore = ring(r);
    for [a, b, c] in crate::synth::triangulate(&outline, std::slice::from_ref(&bore)) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.extend([[at(a, 0.0), at(b, 0.0), at(b, z)], [at(a, 0.0), at(b, z), at(a, z)]]);
    }
    // The hole's wall from the bottom up the bore and over the round to the face, each band
    // between two rings (seen from inside the hole they run clockwise).
    let mut levels = vec![(r, 0.0)];
    levels.extend(profile.iter().rev().copied());
    for w in levels.windows(2) {
        let ((r0, z0), (r1, z1)) = (w[0], w[1]);
        let (lo, hi) = (ring(r0), ring(r1));
        for i in 0..n {
            let j = (i + 1) % n;
            t.extend([[at(lo[j], z0), at(lo[i], z0), at(hi[i], z1)], [at(lo[j], z0), at(hi[i], z1), at(hi[j], z1)]]);
        }
    }
    crate::mesh::Mesh::new(t)
}

/// A rounded rim of only 16 facets round the hole and eight along the round: its facets' middles
/// lie inside the bore's circle by the loop's sagitta.
#[test]
fn coarse_rounded_hole_rims() {
    let (plate, _) = super::found(&rounded_rim_plate(1.0, 16, 8));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.0, bottom: false }));
}

/// A rounded rim of 64 bands along the round, its last rings within the tolerance of the bore;
/// and a facet of the fixture's round split into three at its centroid.
#[test]
fn fine_and_split_rounded_hole_rims() {
    let (plate, _) = super::found(&rounded_rim_plate(1.0, 128, 64));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.0, bottom: false }));
    let mut mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/hole-rims.stl")).expect("parses");
    // A facet of the top rim's round, its corners between the face (Z = 8) and the bore.
    let k = mesh
        .triangles
        .iter()
        .position(|t| t.iter().all(|p| p[2] > 6.5 - 1e-6 && p[2] < 8.0 - 1e-6 && (p[0] - 20.0).hypot(p[1] - 20.0) > 4.0 + 1e-3))
        .expect("a facet of the round");
    let [a, b, c] = mesh.triangles.swap_remove(k);
    let m = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
    mesh.triangles.extend([[a, b, m], [b, c, m], [c, a, m]]);
    let (plate, _) = super::found(&mesh);
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.5, bottom: false }));
}

/// A 90° countersink meshed in two bands is a countersink, not a wider round.
#[test]
fn two_band_countersinks_are_no_rounds() {
    let (plate, _) = super::found(&rim_plate(&[(11.0, 8.0), (10.5, 7.5), (10.0, 7.0)], 32));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Countersink { d: 22.0, angle: 90.0, bottom: false }));
}

/// A 130° countersink meshed in two bands meets the bore higher up than a round its corners
/// fit would: it stays a countersink, however finely the bore is meshed.
#[test]
fn flat_two_band_countersinks_are_no_rounds() {
    let profile = [(11.0, 8.0), (10.233_955_56, 7.642_787_61), (10.0, 7.533_692_34)];
    for n in [12, 32] {
        let (plate, _) = super::found(&rim_plate(&profile, n));
        assert!(
            !matches!(plate.holes.first().and_then(|h| h.head.as_ref()), Some(crate::recognize::HoleHead::Round { .. })),
            "{n} segments: {:?}",
            plate.holes.first().map(|h| &h.head)
        );
    }
    let (plate, _) = super::found(&rim_plate(&profile, 12));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Countersink { d: 22.0, angle: 130.0, bottom: false }));
}

/// A closed 60 x 60 x `z` plate with one hole at (30, 30) whose wall is a straight cone from the
/// Ø`mouth` ring on one face to the Ø`bore` ring on the other — a countersink running right
/// through the plate when the cone's depth `mouth/2 - bore/2` equals `z` (90° at Ø10 over Ø4 on
/// a 3 mm plate). The cone is meshed in `bands` rings of 64 corners, the rings beyond the mouth's
/// turned by `twist` and the intermediate rings pushed `bulge` mm out of the cone. With `bottom`
/// the mouth is on the bottom face.
fn cone_through(mouth: f64, bore: f64, z: f64, bands: usize, twist: f64, bulge: f64, bottom: bool) -> Mesh {
    let n: usize = 64;
    let ring = |r: f64, turn: f64| -> Vec<P2> {
        (0..n).map(|i| 2.0 * PI * i as f64 / n as f64 + turn).map(|a| [30.0 + r * a.cos(), 30.0 + r * a.sin()]).collect()
    };
    let (head_r, bore_r) = (mouth / 2.0, bore / 2.0);
    // The cone's rings from the mouth's face (depth 0) to the far face (depth z).
    let rings: Vec<Vec<P2>> = (0..=bands)
        .map(|k| {
            let d = z * k as f64 / bands as f64;
            let r = head_r - (head_r - bore_r) * d / z + if k == 0 || k == bands { 0.0 } else { bulge };
            ring(r, if k == 0 { 0.0 } else { twist })
        })
        .collect();
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 60.0], [0.0, 60.0]];
    let at = |p: P2, h: f64| [p[0], p[1], h];
    let mut triangles: Vec<crate::mesh::Triangle> = Vec::new();
    let (top_ring, bottom_ring) = (rings[0].clone(), rings[bands].clone());
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&top_ring)) {
        triangles.push([at(a, z), at(b, z), at(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&bottom_ring)) {
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    let mut wall = |lower: &[P2], upper: &[P2], lo: f64, hi: f64| {
        let m = lower.len();
        for i in 0..m {
            let (a, b, c, d) = (at(lower[i], lo), at(lower[(i + 1) % m], lo), at(upper[(i + 1) % m], hi), at(upper[i], hi));
            triangles.extend([[a, b, c], [a, c, d]]);
        }
    };
    wall(&outline, &outline, 0.0, z);
    let reversed = |r: &[P2]| r.iter().rev().copied().collect::<Vec<P2>>();
    for k in 0..bands {
        let (lo, hi) = (z * (bands - k - 1) as f64 / bands as f64, z * (bands - k) as f64 / bands as f64);
        wall(&reversed(&rings[k + 1]), &reversed(&rings[k]), lo, hi);
    }
    let mesh = Mesh::new(triangles);
    if bottom {
        // Mirror in z (and the winding with it), so the mouth opens on the bottom face.
        return Mesh::new(
            mesh.triangles
                .into_iter()
                .map(|t| {
                    let f = |p: Vec3| [p[0], p[1], z - p[2]];
                    [f(t[0]), f(t[2]), f(t[1])]
                })
                .collect(),
        );
    }
    mesh
}

/// Roadmap 8.4: a countersink whose cone runs right through the plate — 90° from the Ø10 mouth
/// on the top face to the Ø4 bore on the bottom face of a 3 mm plate — is recognised as a
/// countersunk through hole, meshed in one band or in more.
#[test]
fn a_countersink_running_through_the_plate_is_recognised() {
    let head = Some(HoleHead::Countersink { d: 10.0, angle: 90.0, bottom: false });
    for bands in [1, 2, 4] {
        let mesh = cone_through(10.0, 4.0, 3.0, bands, 0.0, 0.0, false);
        let (plate, _) = found(&mesh);
        assert_eq!(plate.holes.len(), 1, "{bands} bands");
        assert_eq!((plate.holes[0].d, plate.holes[0].head), (4.0, head), "{bands} bands");
        assert!((plate.volume() - mesh.volume()).abs() / mesh.volume() < 1e-2, "{bands} bands: {} vs {}", plate.volume(), mesh.volume());
    }
    // The mouth on the bottom face: a countersink drilled up from there.
    let (plate, _) = found(&cone_through(10.0, 4.0, 3.0, 1, 0.0, 0.0, true));
    assert_eq!(plate.holes[0].head, Some(HoleHead::Countersink { d: 10.0, angle: 90.0, bottom: true }));
}

/// A cone through the plate whose rings are turned a quarter turn apart cuts inside the cone,
/// and a wall that tapers in a curve, no straight cone (its middle ring 0.2 mm off the cone):
/// both stay unrecognised — the latter as a tapered hole.
#[test]
fn a_turned_or_curved_through_taper_is_refused() {
    reason(&cone_through(10.0, 4.0, 3.0, 1, PI / 2.0, 0.0, false));
    let why = reason(&cone_through(10.0, 4.0, 3.0, 2, 0.0, 0.2, false));
    assert!(why.contains("tapered"), "{why}");
}

/// A rim whose exporter pushed one corner half a millimetre off the circle (the tolerance is
/// 0.0008 mm): the direct fit fails, the fixed-seed RANSAC fit reads the other eleven facets
/// as the round hole (roadmap 6.2).
#[test]
fn a_rim_with_one_corner_off_the_circle_is_a_round_hole() {
    let outline = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let mut ring: Vec<P2> = (0..12).map(|i| 2.0 * PI * f64::from(i) / 12.0).map(|a| [40.0 + 5.0 * a.cos(), 25.0 + 5.0 * a.sin()]).collect();
    ring[3][0] += 0.5;
    let (plate, _) = found(&synth::prism(&outline, &[ring], 5.0, [0.0; 3]));
    assert_eq!(plate.holes, [HoleSpec { x: 40.0, y: 25.0, d: 10.0, head: None, blind: None }]);
    assert_eq!(plate.cutouts, []);
}

/// A twelve-corner loop whose corners alternate between radii 5 and 6 mm (a six-lobed shape):
/// the RANSAC fit must not discard half the corners for one circle — the strict majority and
/// the sagitta bound on the excluded corners refuse it, and it is an opening of twelve corners, not
/// a round hole (roadmap 6.2).
#[test]
fn a_lobed_cut_out_is_not_a_round_hole() {
    let outline = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let ring: Vec<P2> = (0..12)
        .map(|i| {
            let a = 2.0 * PI * f64::from(i) / 12.0;
            let r = if i % 2 == 0 { 5.0 } else { 6.0 };
            [40.0 + r * a.cos(), 25.0 + r * a.sin()]
        })
        .collect();
    let mesh = synth::prism(&outline, &[ring], 5.0, [0.0; 3]);
    assert!(plate_reason(&mesh).contains("not round"));
    let layers = found_layers(&mesh);
    assert_eq!((layers.holes.len(), layers.bands[0].cutouts[0].len()), (0, 12));
}

/// A rounded rim banded unevenly (12°, 33°, 58° along the quarter circle, every gap under 50°):
/// the torus fit in the (radial, depth) profile plane reads its radius exactly (roadmap 6.3).
#[test]
fn unevenly_banded_rounded_hole_rims() {
    let f = 1.5;
    let profile: Vec<(f64, f64)> = std::iter::once((10.0 + f, 8.0))
        .chain([12.0_f64, 33.0, 58.0].iter().map(|deg| {
            let a = deg.to_radians();
            (10.0 + f - f * a.sin(), 8.0 - f + f * a.cos())
        }))
        .chain(std::iter::once((10.0, 8.0 - f)))
        .collect();
    let (plate, _) = super::found(&rim_plate(&profile, 32));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.5, bottom: false }));
}

/// A rounded rim in only two 45° bands (the coarsest allowed step): its between-corners are
/// coincident in the profile plane, so the radius falls back to the per-corner quarter-circle
/// formula and is still exact (roadmap 6.3).
#[test]
fn two_band_rounded_hole_rims() {
    let profile = [(11.0, 8.0), (10.292_893_218_813_452, 7.707_106_781_186_548), (10.0, 7.0)];
    let (plate, _) = super::found(&rim_plate(&profile, 32));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.0, bottom: false }));
}

/// A rounded rim in three 30° bands: only two distinct interior locations in the profile
/// plane, so the torus fit gives up and the per-corner quarter-circle fallback recovers the
/// radius exactly (roadmap 6.3).
#[test]
fn three_band_rounded_hole_rims() {
    let f = 1.5;
    let profile: Vec<(f64, f64)> = [0.0, 30.0_f64, 60.0, 90.0]
        .iter()
        .map(|deg| {
            let a = deg.to_radians();
            (10.0 + f - f * a.sin(), 8.0 - f + f * a.cos())
        })
        .collect();
    let (plate, _) = super::found(&rim_plate(&profile, 32));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.5, bottom: false }));
}

/// A rounded rim whose interior bands cluster at 40°–41°, with the coordinates rounded to
/// binary-STL f32 precision, leaves the unconstrained torus fit ill-conditioned: refused on
/// angular support, and the per-corner fallback recovers the radius exactly (roadmap 6.3).
#[test]
fn clustered_band_rounded_hole_rims() {
    let f = 1.5;
    let round = |v: f64| -> f64 { (v as f32).into() };
    let profile: Vec<(f64, f64)> = [0.0, 40.0_f64, 40.5, 41.0, 90.0]
        .iter()
        .map(|deg| {
            let a = deg.to_radians();
            (round(10.0 + f - f * a.sin()), round(8.0 - f + f * a.cos()))
        })
        .collect();
    let (plate, _) = super::found(&rim_plate(&profile, 32));
    assert_eq!(plate.holes[0].head, Some(crate::recognize::HoleHead::Round { r: 1.5, bottom: false }));
}
