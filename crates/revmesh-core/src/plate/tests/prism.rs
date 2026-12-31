use std::f64::consts::PI;

use crate::mesh::{Mesh, cross, sub};
use crate::recognize::{Axis, HoleSpec, PlateSpec, Recognition, recognize};
use crate::rim_core::RimKind;
use crate::synth;

use super::{P2, banded, ell, found, found_layers, plate_reason, reason, spec, stadium};

#[test]
fn recognises_holes_and_rounded_corners() {
    let expected = spec(&[(10.0, 10.0, 5.0), (40.0, 25.0, 12.0), (70.0, 38.5, 6.6)], Some(4.0));
    let (plate, offset) = found(&synth::plate(&expected, 32, [0.0; 3]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [0.0; 3]);
}

#[test]
fn recognises_sharp_corners_and_coarse_holes() {
    let expected = spec(&[(20.0, 25.0, 8.0), (60.0, 25.0, 8.0)], None);
    assert_eq!(found(&synth::plate(&expected, 12, [0.0; 3])).0, expected);
}

#[test]
fn survives_single_precision_files() {
    let expected = spec(&[(12.5, 30.0, 3.4), (55.0, 20.0, 9.0)], Some(2.5));
    let mesh = synth::plate(&expected, 48, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found(&reread).0, expected);
}

#[test]
fn moves_an_offset_plate_to_the_origin() {
    let expected = spec(&[(40.0, 25.0, 10.0)], Some(5.0));
    let (plate, offset) = found(&synth::plate(&expected, 32, [-40.0, -25.0, 3.0]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [-40.0, -25.0, 3.0]);
}

/// Far from the origin single precision leaves hole corners about 0.2 µm off their circle;
/// rounding the hole's numbers must not add to that when the walls are checked.
#[test]
fn plates_far_from_the_origin() {
    let expected = spec(&[(20.0, 25.0, 8.0), (60.0, 25.0, 5.0)], Some(3.0));
    let mesh = synth::plate(&expected, 48, [4000.0, 4000.0, 0.0]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (plate, offset) = found(&reread);
    assert_eq!(offset, [4000.0, 4000.0, 0.0]);
    assert_eq!(plate.holes.len(), 2);
}

/// An L-bracket exported from SolidCraft 0.62 (`file.export_stl`, standard quality): walls in
/// bands, top and bottom faces meshed apart, arcs and rims of uneven facets.
#[test]
fn recognises_solidcraft_exports() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/solidcraft-l-bracket.stl")).expect("parses");
    let Recognition::Profile { profile, offset, .. } = recognize(&mesh) else { panic!("not recognised: {:?}", recognize(&mesh)) };
    assert_eq!(offset, [20.0, 10.0, 0.0]);
    assert_eq!(profile.corners, [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]]);
    assert_eq!(
        profile.holes,
        [HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None }, HoleSpec { x: 45.0, y: 7.5, d: 6.0, head: None, blind: None }]
    );
    assert_eq!((profile.z, profile.outline_fillet_rs), (5.0, vec![2.0; 6]));
}

/// A plate standing along Y (turned by `(x, y, z) -> (x, z, -y)`) is recognised as an outline
/// extruded along Y, as mesh2cad's extrusion module recognises it; seen along Z it is a strip
/// with a hole through its side, no prism over its top face.
#[test]
fn standing_plate_is_recognised_along_y() {
    let mesh = synth::plate(&spec(&[(40.0, 25.0, 10.0)], None), 32, [0.0; 3]);
    let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0], p[2], -p[1]])).collect());
    let Recognition::Profile { profile, offset, axis } = recognize(&turned) else { panic!("not recognised: {:?}", recognize(&turned)) };
    assert_eq!(axis, Axis::Y);
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(profile.corners, [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]]);
    assert_eq!(profile.z, 5.0);
    assert_eq!(profile.holes, [HoleSpec { x: 40.0, y: 25.0, d: 10.0, head: None, blind: None }]);
}

#[test]
fn a_missing_facet_is_filled_and_reported() {
    let mut mesh = synth::plate(&spec(&[(40.0, 25.0, 10.0)], Some(3.0)), 32, [0.0; 3]);
    mesh.triangles.remove(0);
    plate_reason(&mesh);
    let spec = found_layers(&mesh);
    assert_eq!((spec.bands.len(), spec.holes.len()), (1, 1));
    let result = crate::import_mesh(&mesh, "gap", &crate::ImportOptions::default());
    assert!(result.report.items.iter().any(|i| i.code == "revmesh.mended" && i.message.contains("filled in: 1")));
    // The same part lying askew in the file, leaning about X and then about Y.
    let (sin, cos) = 0.4_f64.sin_cos();
    let lean = |p: [f64; 3]| {
        let (y, z) = (p[1] * cos - p[2] * sin, p[1] * sin + p[2] * cos);
        [p[0] * cos + z * sin, y, z * cos - p[0] * sin]
    };
    let leaning = Mesh::new(mesh.triangles.iter().map(|t| t.map(lean)).collect());
    assert!(matches!(recognize(&leaning), Recognition::Turned { .. }));
    let result = crate::import_mesh(&leaning, "gap", &crate::ImportOptions::default());
    assert!(result.report.items.iter().any(|i| i.code == "revmesh.mended" && i.message.contains("filled in: 1")));
}

/// A box with all twelve edges rounded with one radius (mesh2cad's `edge_fillet_r`): the top
/// and bottom faces are the inner rectangle, and the rim is round, so the plate is the full box
/// with `edge_fillet_r`.
#[test]
fn rounded_box_is_recognised_with_all_edges_filleted() {
    let expected = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 30.0,
        holes: vec![],
        slots: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        pads: vec![],
        pockets: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: Some(5.0),
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let (plate, offset) = found(&synth::rounded_box(60.0, 40.0, 30.0, 5.0, 32, [0.0; 3]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [0.0; 3]);
}

#[test]
fn rounded_box_survives_single_precision_files() {
    let mesh = synth::rounded_box(60.0, 40.0, 30.0, 5.0, 48, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (plate, _) = found(&reread);
    assert_eq!((plate.x, plate.y, plate.z, plate.edge_fillet_r), (60.0, 40.0, 30.0, Some(5.0)));
}

#[test]
fn rounded_box_moves_an_offset_to_the_origin() {
    let (plate, offset) = found(&synth::rounded_box(60.0, 40.0, 30.0, 4.0, 32, [10.0, 20.0, 3.0]));
    assert_eq!((plate.x, plate.y, plate.z, plate.edge_fillet_r), (60.0, 40.0, 30.0, Some(4.0)));
    assert_eq!(offset, [10.0, 20.0, 3.0]);
}

/// A box with all twelve edges rounded and through openings along Z clear of the rounds,
/// tessellated the way an exporter does it: the caps are the inner rectangle with the openings'
/// loops, the rim as in [`synth::rounded_box`], the openings' walls vertical. Each opening is a
/// counter-clockwise loop (a hole's circle, a cut-out's polygon).
fn rounded_box_with_openings(x: f64, y: f64, z: f64, r: f64, openings: &[Vec<P2>], segments: usize) -> Mesh {
    let n = segments.max(1);
    let corners = [[r, r], [x - r, r], [x - r, y - r], [r, y - r]];
    let mut ring: Vec<P2> = Vec::with_capacity(4 * n);
    for i in 0..4 {
        let (p, q) = (corners[i], corners[(i + 1) % 4]);
        for j in 0..n {
            let t = j as f64 / n as f64;
            ring.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
        }
    }
    let mut mesh = synth::rounded_box(x, y, z, r, segments, [0.0; 3]);
    // The top and bottom caps come first in rounded_box's triangles; replace them with holed ones.
    mesh.triangles.drain(..2 * (4 * n - 2));
    for [a, b, c] in synth::triangulate(&ring, openings) {
        mesh.triangles.push([[a[0], a[1], z], [b[0], b[1], z], [c[0], c[1], z]]);
        mesh.triangles.push([[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]);
    }
    // Each opening's wall, wound as prism() winds a hole's.
    for opening in openings {
        let rev: Vec<P2> = opening.iter().rev().copied().collect();
        for i in 0..rev.len() {
            let (a, b) = (rev[i], rev[(i + 1) % rev.len()]);
            mesh.triangles.push([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], z]]);
            mesh.triangles.push([[a[0], a[1], 0.0], [b[0], b[1], z], [a[0], a[1], z]]);
        }
    }
    mesh
}

/// A round opening's loop: `segments` corners on the circle about `(x, y)` of diameter `d`.
fn circle_loop(x: f64, y: f64, d: f64, segments: usize) -> Vec<P2> {
    (0..segments).map(|i| 2.0 * PI * i as f64 / segments as f64).map(|a| [x + d / 2.0 * a.cos(), y + d / 2.0 * a.sin()]).collect()
}

/// A rounded box with a through hole clear of the rounds is the box with `edge_fillet_r` and the
/// hole, as mesh2cad's `_edge_fillet_with_holes` recognises it.
#[test]
fn rounded_box_with_a_hole_is_recognised() {
    let expected = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 30.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 8.0, head: None, blind: None }],
        slots: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        pads: vec![],
        pockets: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: Some(5.0),
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let (plate, offset) = found(&rounded_box_with_openings(60.0, 40.0, 30.0, 5.0, &[circle_loop(30.0, 20.0, 8.0, 32)], 32));
    assert_eq!(plate, expected);
    assert_eq!(offset, [0.0; 3]);
}

/// A finely tessellated rounded box still reads its rim radius exactly: the near-tangent rim
/// facets that leak into the top cap bulge the outline out by their arcs' radius, which the
/// detection adds back.
#[test]
fn finely_tessellated_rounded_box_is_recognised() {
    let (plate, _) = found(&synth::rounded_box(60.0, 40.0, 30.0, 5.0, 128, [0.0; 3]));
    assert_eq!((plate.x, plate.y, plate.z, plate.outline_fillet_rs, plate.edge_fillet_r), (60.0, 40.0, 30.0, Vec::<f64>::new(), Some(5.0)));
    let (plate, _) = found(&synth::rounded_box(60.0, 40.0, 30.0, 5.0, 256, [0.0; 3]));
    assert_eq!(plate.edge_fillet_r, Some(5.0));
}

/// A dent whose corner projects onto the inner rectangle must not pass as a rim wall: the inset
/// outline's segments are no walls of the rounded box.
#[test]
fn dent_projecting_onto_the_inner_outline_is_not_recognised() {
    let mut mesh = synth::rounded_box(60.0, 40.0, 30.0, 1.0, 16, [0.0; 3]);
    let t = mesh.triangles.iter_mut().find(|t| t.iter().all(|p| p[0] == 0.0)).expect("a flat side face");
    t[0] = [1.0, 1.0, 15.0];
    reason(&mesh);
}

/// A rounded box with a polygonal cut-out is no plate: the profile branch has no `edge_fillet_r`, so
/// the rim must not be silently dropped. The layers have it, with the rounds as fillets.
#[test]
fn a_rounded_box_with_a_cutout_keeps_its_rounds() {
    let cutout = vec![[250.0, 150.0], [350.0, 150.0], [300.0, 250.0]];
    let mesh = rounded_box_with_openings(600.0, 400.0, 30.0, 0.5, std::slice::from_ref(&cutout), 32);
    plate_reason(&mesh);
    let Recognition::Blended { rims, .. } = recognize(&mesh) else { panic!("no rounds") };
    assert_eq!(rims.len(), 2);
    for rim in rims {
        assert!(matches!(rim.kind, RimKind::Round { radius } if (radius - 0.5).abs() < 0.005), "{:?}", rim.kind);
    }
}

/// A dent in the rounded rim is no rounded box: the corner between the faces lies off the
/// surface at distance `r` from the inner box.
#[test]
fn rounded_box_with_a_dent_is_not_recognised() {
    let mut mesh = synth::rounded_box(60.0, 40.0, 30.0, 5.0, 16, [0.0; 3]);
    let t = mesh.triangles.iter_mut().find(|t| t.iter().all(|p| p[2] > 1.0 && p[2] < 29.0)).expect("a wall facet between the faces");
    let inward = [30.0 - t[0][0], 20.0 - t[0][1]];
    let len = inward[0].hypot(inward[1]);
    t[0][0] += inward[0] / len * 0.2;
    t[0][1] += inward[1] / len * 0.2;
    reason(&mesh);
}

#[test]
fn synthetic_volumes_match_the_specs() {
    let s = spec(&[(40.0, 25.0, 10.0)], Some(5.0));
    let mesh = synth::plate(&s, 128, [0.0; 3]);
    assert!((mesh.volume() - s.volume()).abs() / s.volume() < 1e-3);
    let l = ell(Some(2.0));
    let mesh = synth::profile(&l, 128, [0.0; 3]);
    assert!((mesh.volume() - l.volume()).abs() / l.volume() < 1e-3);
    let b = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 30.0,
        holes: vec![],
        slots: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        pads: vec![],
        pockets: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: Some(5.0),
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::rounded_box(60.0, 40.0, 30.0, 5.0, 128, [0.0; 3]);
    assert!((mesh.volume() - b.volume()).abs() / b.volume() < 1e-3, "{} vs {}", mesh.volume(), b.volume());
}

#[test]
#[allow(clippy::float_cmp)] // the generator puts every top corner at exactly the same height
fn synthetic_top_faces_are_not_folded() {
    let plate = synth::plate(&spec(&[(10.0, 10.0, 5.0), (40.0, 25.0, 12.0), (70.0, 38.5, 6.6)], Some(4.0)), 32, [0.0; 3]);
    let profile = synth::profile(&ell(Some(2.0)), 32, [0.0; 3]);
    for mesh in [plate, profile] {
        for [a, b, c] in &mesh.triangles {
            let n = cross(sub(*b, *a), sub(*c, *a));
            if a[2] == b[2] && b[2] == c[2] {
                assert!(n[2].abs() > 1e-9, "degenerate cap triangle");
                assert_eq!(n[2] > 0.0, a[2] > 0.0, "cap triangle facing the wrong way");
            }
        }
    }
}

/// The per-face deviation report measures a coarse hole's chord middles, which lie several grid
/// cells inside the circle: a centred radius-16 hole in a 100 x 100 plate, faceted into eight,
/// has its chord middles about 1.218 mm inside its circle.
#[test]
fn deviation_of_a_coarse_hole_is_its_sagitta() {
    let s = PlateSpec {
        x: 100.0,
        y: 100.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 50.0, y: 50.0, d: 32.0, head: None, blind: None }],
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
    let deviations = crate::plate::face_deviations(&synth::plate(&s, 8, [0.0; 3]));
    let sagitta = 16.0 * (1.0 - (PI / 8.0).cos());
    let hole = deviations.iter().find(|(label, _)| label == "hole 1").unwrap_or_else(|| panic!("no hole 1 in {deviations:?}"));
    assert!((hole.1 - sagitta).abs() < 0.05, "hole 1 lies {} mm from its circle, its chord's sagitta is {sagitta} mm", hole.1);
}

/// The deviation report does not depend on where in the file the part lies: `split_faces` keeps
/// its points relative to the mesh's lowest corner, and the wall index is in the same frame.
#[test]
fn deviation_report_ignores_where_the_part_lies() {
    let s = spec(&[(30.0, 20.0, 10.0)], None);
    let at_origin = banded(&synth::plate(&s, 24, [0.0; 3]), 0.2, [40.0, 25.0]);
    let moved = banded(&synth::plate(&s, 24, [4000.0, 4000.0, 100.0]), 0.2, [4040.0, 4025.0]);
    let here = crate::plate::face_deviations(&at_origin);
    let there = crate::plate::face_deviations(&moved);
    // Same labels, same deviations (to single precision's rounding at the far offset).
    assert_eq!(here.len(), there.len());
    for ((label, d), (_, other)) in here.iter().zip(&there) {
        assert!((d - other).abs() < 1e-9, "{label}: {d} vs {other}");
    }
    // The banded walls' middle corners bulge 0.2 mm inward, and the report says so.
    let hole = here.iter().find(|(label, _)| label == "hole 1").expect("the hole is measured");
    assert!(hole.1 > 0.1, "hole 1: {}", hole.1);
}

/// A box rounded all over is measured against its rounded envelope: one "rounded surface" label
/// with the farthest its tessellated surface lies from it (a facet's sagitta, roadmap 5.4).
#[test]
fn deviation_of_a_rounded_box_measures_its_rounded_surface() {
    let mesh = synth::rounded_box(60.0, 40.0, 30.0, 5.0, 16, [0.0; 3]);
    let deviations = crate::plate::face_deviations(&mesh);
    let surface = deviations.iter().find(|(l, _)| l == "rounded surface").unwrap_or_else(|| panic!("no rounded surface in {deviations:?}"));
    // The facets bow inward by about the rim radius's sagitta on their chords (r=5, 16 segments
    // per quarter circle: 5*(1-cos(pi/64)) = 0.006 mm; the corner octants' diagonals measure twice
    // that). Only real mesh points are measured, not XY-of-an-end with Z-of-the-middle.
    assert!(surface.1 > 0.005 && surface.1 < 0.05, "rounded surface: {surface:?}");
    assert_eq!(deviations.len(), 1, "one label for the whole rounded surface: {deviations:?}");
}

/// Each slot's two end arcs are labelled with the slot's number in the design (`slot_<n>`), the
/// two ends counted within it — and each end's deviation is its own slot's sagitta.
#[test]
fn deviation_labels_slot_ends_with_their_slot() {
    let mesh = synth::prism(
        &[[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]],
        &[stadium([25.0, 15.0], 20.0, 6.0, 0.0, 8), stadium([55.0, 35.0], 16.0, 10.0, 90.0, 8)],
        6.0,
        [0.0; 3],
    );
    let deviations = crate::plate::face_deviations(&mesh);
    let labels: Vec<&str> = deviations.iter().map(|(label, _)| label.as_str()).collect();
    for expected in ["slot 1 end 1", "slot 1 end 2", "slot 2 end 1", "slot 2 end 2"] {
        assert!(labels.contains(&expected), "{expected} in {labels:?}");
    }
    assert!(!labels.iter().any(|l| l.starts_with("slot 3") || l.starts_with("slot 4")), "{labels:?}");
    // Slot 1 (at y = 15) is 6 mm wide, slot 2 (at y = 35) 10 mm; each end is a half circle of
    // eight facets, and its chords bow inward by their sagitta. The straight sides are indexed
    // too (codex finding on #74) and measure zero.
    let sagitta = |w: f64| w / 2.0 * (1.0 - (PI / 16.0).cos());
    for (label, d) in &deviations {
        if label.contains(" side ") {
            assert!(*d < 1e-9, "{label}: {d}");
        } else if label.starts_with("slot 1") {
            assert!((d - sagitta(6.0)).abs() < 0.05, "{label}: {d}");
        } else if label.starts_with("slot 2") {
            assert!((d - sagitta(10.0)).abs() < 0.05, "{label}: {d}");
        }
    }
}

/// A through hole to the right of a blind hole is the design's `hole_2`, not `hole_1`: each
/// circle's wall label carries its hole's index in the sorted hole specifications (codex
/// finding on #74).
#[test]
fn deviation_labels_a_through_hole_with_its_design_number() {
    let (z, floor) = (6.0, 3.0);
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let through_ring = synth::rings(&[HoleSpec { x: 45.0, y: 20.0, d: 8.0, head: None, blind: None }], 16).remove(0);
    let blind_ring = synth::rings(&[HoleSpec { x: 15.0, y: 20.0, d: 6.0, head: None, blind: None }], 16).remove(0);
    let lift = |p: P2, h: f64| [p[0], p[1], h];
    let mut t: Vec<crate::mesh::Triangle> = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, &[through_ring.clone(), blind_ring.clone()]) {
        t.push([lift(a, z), lift(b, z), lift(c, z)]);
    }
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&through_ring)) {
        t.push([lift(a, 0.0), lift(c, 0.0), lift(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.push([lift(a, 0.0), lift(b, 0.0), lift(b, z)]);
        t.push([lift(a, 0.0), lift(b, z), lift(a, z)]);
    }
    let wall = |ring: &[P2], lo: f64, hi: f64, t: &mut Vec<crate::mesh::Triangle>| {
        let m = ring.len();
        for i in 0..m {
            let (a, b) = (ring[(i + 1) % m], ring[i]);
            t.push([lift(a, lo), lift(b, lo), lift(b, hi)]);
            t.push([lift(a, lo), lift(b, hi), lift(a, hi)]);
        }
    };
    wall(&through_ring, 0.0, z, &mut t);
    wall(&blind_ring, floor, z, &mut t);
    let m = blind_ring.len();
    for i in 1..m - 1 {
        t.push([lift(blind_ring[0], floor), lift(blind_ring[i], floor), lift(blind_ring[i + 1], floor)]);
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let deviations = crate::plate::face_deviations(&mesh);
    let labels: Vec<&str> = deviations.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.contains(&"hole 2"), "the through hole is the design's hole 2: {labels:?}");
    assert!(!labels.contains(&"hole 1"), "no through hole mislabelled hole 1: {labels:?}");
}

/// A polygonal cut-out's straight walls are indexed in the deviation report, so its samples are
/// attributed to `cut-out 1, side i` with their real (here zero) deviation, not to distant
/// outline sides (codex finding on #74).
#[test]
fn deviation_of_a_polygonal_cutout_is_measured_on_its_own_walls() {
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let cut = vec![[20.0, 10.0], [40.0, 10.0], [40.0, 30.0], [20.0, 30.0]];
    let mesh = synth::prism(&outline, &[cut], 6.0, [0.0; 3]);
    let deviations = crate::plate::face_deviations(&mesh);
    let labels: Vec<&str> = deviations.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("cut-out 1, side")), "the cut-out's walls are indexed: {labels:?}");
    for (l, d) in &deviations {
        if l.starts_with("cut-out") {
            assert!(*d < 1e-6, "{l}: {d}");
        }
    }
}

/// A blind hole's floor and bore samples have no indexed surface: they are excluded from the
/// deviation report instead of being attributed to distant outer walls (codex finding on #74).
#[test]
fn deviation_of_a_blind_holes_floor_is_not_attributed_to_outer_walls() {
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
        let (a, b) = (ring[(i + 1) % m], ring[i]);
        t.push([lift(a, floor), lift(b, floor), lift(b, z)]);
        t.push([lift(a, floor), lift(b, z), lift(a, z)]);
    }
    for i in 1..m - 1 {
        t.push([lift(ring[0], floor), lift(ring[i], floor), lift(ring[i + 1], floor)]);
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let deviations = crate::plate::face_deviations(&mesh);
    for (label, d) in &deviations {
        if label.starts_with("side") {
            assert!(*d < 0.01, "the blind hole's samples must not inflate {label}: {d}");
        }
    }
}

/// A chord's middle is measured against the wall owning its ends: a hole beside a rounded
/// corner must not steal the corner's chord (codex finding on #74). A 100 x 100 plate with R16
/// corners and a D13.4 hole at (10, 10), eight segments per circle: the corner's chords bow
/// 1.218 mm, the hole's 0.510 mm.
#[test]
fn deviation_of_a_chord_stays_with_its_owning_wall() {
    let s = PlateSpec {
        x: 100.0,
        y: 100.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 10.0, y: 10.0, d: 13.4, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![16.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let deviations = crate::plate::face_deviations(&synth::plate(&s, 8, [0.0; 3]));
    let corner = deviations.iter().find(|(l, _)| l.contains("round")).unwrap_or_else(|| panic!("no corner round in {deviations:?}"));
    let want_corner = 16.0 * (1.0 - (PI / 8.0).cos());
    assert!((corner.1 - want_corner).abs() < 0.05, "the corner keeps its chord's sagitta {want_corner}: {corner:?}");
    let hole = deviations.iter().find(|(l, _)| l == "hole 1").unwrap_or_else(|| panic!("no hole 1 in {deviations:?}"));
    let want_hole = 6.7 * (1.0 - (PI / 8.0).cos());
    assert!((hole.1 - want_hole).abs() < 0.05, "the hole measures its own sagitta {want_hole}, not the corner's: {hole:?}");
}

/// A bore whose top rim is tessellated more coarsely than its bottom rim has its largest
/// deviation on the top chords, which `split_faces` skips (both endpoints on the top face); the
/// report samples the top boundary loops' chords too (codex finding on #74). A centred radius-1
/// bore in a 100 x 100 x 6 plate: eight top vertices, sixteen bottom ones — the 45-degree top
/// chords bow 0.0761 mm, the 22.5-degree wall edges only 0.0192 mm.
#[test]
fn deviation_samples_the_top_rims_coarse_chords() {
    let (z, r) = (6.0, 1.0);
    let outline = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
    let bottom_ring: Vec<P2> = (0..16).map(|i| 2.0 * PI * f64::from(i) / 16.0).map(|a| [50.0 + r * a.cos(), 50.0 + r * a.sin()]).collect();
    let top_ring: Vec<P2> = (0..8).map(|j| bottom_ring[2 * j]).collect();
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
    // The bore's wall from the 16-gon at the bottom to the 8-gon at the top: each top edge spans
    // two bottom edges.
    for j in 0..8 {
        let (p0, p1, p2) = (bottom_ring[2 * j], bottom_ring[2 * j + 1], bottom_ring[2 * (j + 1) % 16]);
        t.push([lift(p2, 0.0), lift(p1, 0.0), lift(p2, z)]);
        t.push([lift(p2, 0.0), lift(p2, z), lift(p0, z)]);
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let deviations = crate::plate::face_deviations(&mesh);
    let hole = deviations.iter().find(|(l, _)| l == "hole 1").unwrap_or_else(|| panic!("no hole 1 in {deviations:?}"));
    let want = r * (1.0 - (PI / 8.0).cos());
    assert!((hole.1 - want).abs() < 0.01, "hole 1 measures the coarse top chords' sagitta {want}: {hole:?}");
}

/// A box rounded all over with a through hole: the rounded surface is measured against the
/// envelope and the hole against its own circle, so neither is attributed to the other ~30 mm
/// away (codex finding on #74; roadmap 5.4).
#[test]
fn deviation_of_a_rounded_box_with_a_hole_separates_surface_and_hole() {
    let mesh = rounded_box_with_openings(60.0, 40.0, 30.0, 5.0, &[circle_loop(30.0, 20.0, 8.0, 32)], 32);
    let deviations = crate::plate::face_deviations(&mesh);
    let hole = deviations.iter().find(|(l, _)| l == "hole 1").unwrap_or_else(|| panic!("no hole 1 in {deviations:?}"));
    // The 32-gon's chords bow inward by their sagitta.
    let want = 4.0 * (1.0 - (PI / 32.0).cos());
    assert!((hole.1 - want).abs() < 0.01, "hole 1 measures its chords' sagitta {want}: {hole:?}");
    let surface = deviations.iter().find(|(l, _)| l == "rounded surface").unwrap_or_else(|| panic!("no rounded surface in {deviations:?}"));
    assert!(surface.1 < 0.1, "the rounded surface is not inflated by the hole: {surface:?}");
}

/// A box rounded all over with a through slot: the slot's end arcs and straight sides are
/// indexed as its own walls (`slot 1 end 1`, `slot 1 side 1`), and its samples are not measured
/// against the rounded envelope (codex finding on #86).
#[test]
fn deviation_of_a_rounded_box_with_a_slot_labels_the_slot() {
    let slot = stadium([30.0, 20.0], 20.0, 6.0, 0.0, 8);
    let mesh = rounded_box_with_openings(60.0, 40.0, 30.0, 5.0, std::slice::from_ref(&slot), 32);
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let deviations = crate::plate::face_deviations(&mesh);
    let labels: Vec<&str> = deviations.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("slot 1 end")), "{labels:?}");
    assert!(labels.iter().any(|l| l.starts_with("slot 1 side")), "{labels:?}");
    let surface = deviations.iter().find(|(l, _)| l == "rounded surface").unwrap_or_else(|| panic!("no rounded surface in {deviations:?}"));
    assert!(surface.1 < 0.1, "the slot's walls are not attributed to the envelope: {surface:?}");
}

/// A step down from the top face is registered before measuring: the step's internal wall chords
/// (here the wall at x = 30) are excluded, not attributed to an outer side 20 mm away (codex
/// finding on #74).
#[test]
fn deviation_of_a_stepped_plates_internal_wall_is_excluded() {
    let deviations = crate::plate::face_deviations(&super::blocks::stepped_plate(None));
    for (label, d) in &deviations {
        if label.starts_with("side") {
            assert!(*d < 0.01, "the step's internal wall must not inflate {label}: {d}");
        }
    }
}

/// A blind hole drilled from the bottom face: its mouth's bottom-rim points are excluded like the
/// other sample kinds, not attributed to outer sides ~99 mm away (codex finding on #74). Same
/// mesh as the top blind hole above, mirrored through z.
#[test]
fn deviation_of_a_bottom_blind_holes_mouth_is_not_attributed_to_outer_walls() {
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
        let (a, b) = (ring[(i + 1) % m], ring[i]);
        t.push([lift(a, floor), lift(b, floor), lift(b, z)]);
        t.push([lift(a, floor), lift(b, z), lift(a, z)]);
    }
    for i in 1..m - 1 {
        t.push([lift(ring[0], floor), lift(ring[i], floor), lift(ring[i + 1], floor)]);
    }
    // Mirror the top blind hole through z (reversing each triangle to keep the winding): the
    // mouth moves to the bottom face.
    let mesh = Mesh::new(
        t.into_iter()
            .map(|[a, b, c]| {
                let m = |p: [f64; 3]| [p[0], p[1], z - p[2]];
                [m(c), m(b), m(a)]
            })
            .collect(),
    );
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let deviations = crate::plate::face_deviations(&mesh);
    for (label, d) in &deviations {
        if label.starts_with("side") {
            assert!(*d < 0.01, "the bottom blind hole's mouth must not inflate {label}: {d}");
        }
    }
}

/// A clockwise chord (its endpoints sorted lexicographically) still measures against its owning
/// arc: with the hole at (10, 90) the hole reports its own 0.510 mm sagitta, not 0.965 mm, and
/// the corner keeps 1.218 mm (codex finding on #74).
#[test]
fn deviation_of_a_clockwise_chord_stays_with_its_own_wall() {
    let s = PlateSpec {
        x: 100.0,
        y: 100.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 10.0, y: 90.0, d: 13.4, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![16.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let deviations = crate::plate::face_deviations(&synth::plate(&s, 8, [0.0; 3]));
    let hole = deviations.iter().find(|(l, _)| l == "hole 1").unwrap_or_else(|| panic!("no hole 1 in {deviations:?}"));
    let want_hole = 6.7 * (1.0 - (PI / 8.0).cos());
    assert!((hole.1 - want_hole).abs() < 0.05, "the hole measures its own sagitta {want_hole}, clockwise chord or not: {hole:?}");
    let corner = deviations.iter().find(|(l, _)| l.contains("round")).unwrap_or_else(|| panic!("no corner round in {deviations:?}"));
    let want_corner = 16.0 * (1.0 - (PI / 8.0).cos());
    assert!((corner.1 - want_corner).abs() < 0.05, "the corner keeps its chord's sagitta {want_corner}: {corner:?}");
}

/// A closed box, as `check.rs`'s tests build one.
fn block(x: f64, y: f64, z: f64) -> Mesh {
    let p = |i: f64, j: f64, k: f64| [i * x, j * y, k * z];
    let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
    let faces = [
        quad(p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)),
        quad(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)),
        quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)),
        quad(p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)),
        quad(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)),
        quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)),
    ];
    Mesh::new(faces.into_iter().flatten().collect())
}

/// Topology gate (roadmap 6.6): a gap leaves an edge with only one facet, refused before any
/// axis is tried. Here a corner is missing: closed across the gap, the faces no longer meet at it.
#[test]
fn an_open_edge_is_refused_as_not_closed() {
    let mut mesh = block(30.0, 20.0, 5.0);
    mesh.triangles.retain(|t| !t.contains(&[0.0, 0.0, 0.0]));
    let why = reason(&mesh);
    assert!(why.contains("not a closed surface"), "{why}");
}

/// A fin on a shared edge makes it non-manifold (three facets): refused the same way.
#[test]
fn a_non_manifold_edge_is_refused() {
    let mut mesh = block(30.0, 20.0, 5.0);
    mesh.triangles.push([[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [-1.0, -1.0, 2.5]]);
    let why = reason(&mesh);
    assert!(why.contains("not a closed surface"), "{why}");
}

/// Two boxes touching only along one edge make it non-manifold (four facets on it): no plate and
/// no stack of two, but one layer with two outlines, which SolidCraft builds.
#[test]
fn two_boxes_touching_on_an_edge_are_two_outlines_of_a_layer() {
    let mut mesh = block(10.0, 10.0, 5.0);
    let second = block(10.0, 10.0, 5.0);
    mesh.triangles.extend(second.triangles.iter().map(|t| t.map(|p| [p[0] + 10.0, p[1] + 10.0, p[2]])));
    let spec = found_layers(&mesh);
    assert_eq!((spec.bands.len(), spec.bands[0].islands.len()), (1, 1));
    assert!((spec.volume() - 1000.0).abs() < 1e-9);
}

/// An exporter's T-junction (a corner lying on another facet's edge) is still watertight: the
/// segment is covered by the sub-edges' lengths, so the box is recognised.
#[test]
fn a_t_junction_is_still_a_closed_surface() {
    let mut mesh = block(30.0, 20.0, 5.0);
    let wall = [[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 20.0, 5.0]];
    let i = mesh.triangles.iter().position(|t| *t == wall).expect("the wall facet");
    let m = [0.0, 10.0, 2.5]; // the middle of the facet's diagonal edge
    mesh.triangles[i] = [[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], m];
    mesh.triangles.push([[0.0, 0.0, 5.0], [0.0, 20.0, 5.0], m]);
    let (plate, _) = found(&mesh);
    assert_eq!((plate.x, plate.y, plate.z), (30.0, 20.0, 5.0));
}

/// A box `x`×`y`×`z` whose top edge number `edge` (0: front y=0, 1: right, 2: back, 3: left,
/// counter-clockwise) is split at `fractions` into sub-edges on the top face only — the wall
/// under the edge keeps the whole edge, an exporter's T-junction. Each sub-point is jittered by
/// `jitter` perpendicular to the edge in the top plane (float noise below the weld grid).
fn block_split_top_edge(x: f64, y: f64, z: f64, edge: usize, fractions: &[f64], jitter: f64) -> Mesh {
    let q = [[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]];
    let (a, b) = (q[edge], q[(edge + 1) % 4]);
    let (c, d) = (q[(edge + 2) % 4], q[(edge + 3) % 4]);
    let at = |p: [f64; 2]| [p[0], p[1], z];
    let dir = [b[0] - a[0], b[1] - a[1]];
    let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
    let perp = [-dir[1] / len, dir[0] / len];
    let mut mesh = block(x, y, z);
    let top = [[0.0, 0.0, z], [x, 0.0, z], [x, y, z], [0.0, y, z]];
    mesh.triangles.retain(|t| *t != [top[0], top[1], top[2]] && *t != [top[0], top[2], top[3]]);
    let (ta, tb, tc, td) = (at(a), at(b), at(c), at(d));
    let mut pts = vec![ta];
    for (k, f) in fractions.iter().enumerate() {
        let j = if k % 2 == 0 { jitter } else { -jitter };
        pts.push([a[0] + f * dir[0] + j * perp[0], a[1] + f * dir[1] + j * perp[1], z]);
    }
    pts.push(tb);
    for w in pts.windows(2) {
        mesh.triangles.push([td, w[0], w[1]]);
    }
    mesh.triangles.push([td, tb, tc]);
    mesh
}

/// Two disjoint boxes whose front top edges (y=0, z=5) are T-junctioned: on that line the bad
/// segments are [0,10] and [20,30] with a gap between them (no edge at all in (10,20)). The gap
/// must not make the sweep refuse the part — coverage is checked per segment, not across the
/// merged span (codex finding on #101).
#[test]
fn collinear_bad_segments_with_a_gap_stay_closed() {
    let mut mesh = block_split_top_edge(10.0, 20.0, 5.0, 0, &[0.25, 0.5, 0.75], 0.0);
    let second = block_split_top_edge(10.0, 20.0, 5.0, 0, &[0.25, 0.5, 0.75], 0.0);
    mesh.triangles.extend(second.triangles.iter().map(|t| t.map(|p| [p[0] + 20.0, p[1], p[2]])));
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    if let Recognition::Unrecognized { reason } = recognize(&mesh) {
        assert!(!reason.to_string().contains("not a closed surface"), "refused as not closed: {reason}");
    }
}

/// Many disjoint bad segments on one line (a row of T-junctioned boxes along y=0): the sweep
/// must stay linear in the events, not rescan all of them per segment (codex nit on #101).
#[test]
fn many_bad_segments_on_one_line_stay_linear() {
    let mut mesh = Mesh::new(Vec::new());
    for i in 0..50 {
        let part = block_split_top_edge(10.0, 20.0, 5.0, 0, &[0.25, 0.5, 0.75], 0.0);
        mesh.triangles.extend(part.triangles.iter().map(|t| t.map(|p| [p[0] + 20.0 * f64::from(i), p[1], p[2]])));
    }
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    if let Recognition::Unrecognized { reason } = recognize(&mesh) {
        assert!(!reason.to_string().contains("not a closed surface"), "refused as not closed: {reason}");
    }
}

/// Sub-grid float noise (±1e-7 in x) on the fan vertices of a T-junctioned top left edge must
/// not flip the edge's canonical direction and with it the line key: the sign is fixed on the
/// largest-magnitude component now (codex finding on #101).
#[test]
fn sub_grid_noise_cannot_flip_a_line_key() {
    let mesh = block_split_top_edge(10.0, 10.0, 5.0, 3, &[0.25, 0.5, 0.75], 1e-7);
    assert!(mesh.volume() > 0.0, "mesh wound inside out");
    let (plate, _) = found(&mesh);
    assert_eq!((plate.x, plate.y, plate.z), (10.0, 10.0, 5.0));
}

/// A bottom corner moved a hair inward keeps the faces' areas within 0.01 %, but the wall
/// facets at the corner lean: they no longer meet the face at 90° (roadmap 6.6).
#[test]
fn a_sheared_wall_is_refused_as_not_vertical() {
    let mut mesh = synth::plate(&spec(&[], None), 24, [0.0; 3]);
    for t in &mut mesh.triangles {
        for p in t {
            if *p == [0.0, 0.0, 0.0] {
                *p = [0.003, 0.0, 0.0];
            }
        }
    }
    let why = plate_reason(&mesh);
    assert!(why.contains("not vertical"), "{why}");
    // Three micrometres are an exporter's rounding to the reader of layers.
    assert_eq!(found_layers(&mesh).bands.len(), 1);
}

/// A 2 mm round on all four top edges of a sharp-cornered plate (roadmap 8.4).
#[test]
fn recognises_a_round_on_all_four_top_edges() {
    let mut expected = spec(&[(40.0, 25.0, 8.0)], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    let (plate, offset) = found(&synth::plate(&expected, 32, [0.0; 3]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [0.0; 3]);
}

/// A 1.5 mm round on two opposite top edges only: the strips run flush into the sharp corner
/// planes (roadmap 8.4).
#[test]
fn recognises_a_round_on_two_opposite_top_edges() {
    let mut expected = spec(&[(40.0, 25.0, 8.0)], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.5, edges: [true, false, true, false], chamfer: false });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A 45° chamfer on two opposite top edges (roadmap 8.4).
#[test]
fn recognises_a_chamfer_on_some_top_edges() {
    let mut expected = spec(&[], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [false, true, false, true], chamfer: true });
    assert_eq!(found(&synth::plate(&expected, 24, [0.0; 3])).0, expected);
}

/// A 45° chamfer on all four top edges of a sharp-cornered plate (roadmap 8.4).
#[test]
fn recognises_a_chamfer_on_all_four_top_edges() {
    let mut expected = spec(&[], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: true });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A 2 mm round on all four bottom edges of a sharp-cornered plate (roadmap 8.4).
#[test]
fn recognises_a_round_on_all_four_bottom_edges() {
    let mut expected = spec(&[(40.0, 25.0, 8.0)], None);
    expected.bottom_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    let (plate, offset) = found(&synth::plate(&expected, 32, [0.0; 3]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [0.0; 3]);
}

/// A 1.5 mm round on two opposite bottom edges only: the strips run flush into the sharp corner
/// planes (roadmap 8.4).
#[test]
fn recognises_a_round_on_two_opposite_bottom_edges() {
    let mut expected = spec(&[(40.0, 25.0, 8.0)], None);
    expected.bottom_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.5, edges: [true, false, true, false], chamfer: false });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A 45° chamfer on two opposite bottom edges (roadmap 8.4).
#[test]
fn recognises_a_chamfer_on_some_bottom_edges() {
    let mut expected = spec(&[], None);
    expected.bottom_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [false, true, false, true], chamfer: true });
    assert_eq!(found(&synth::plate(&expected, 24, [0.0; 3])).0, expected);
}

/// A 2 mm round on all four bottom edges of a plate whose vertical corners are rounded with the
/// same radius: the corner blends are sphere octants (roadmap 8.4).
#[test]
fn recognises_a_round_on_all_four_bottom_edges_with_rounded_corners() {
    let mut expected = spec(&[], Some(2.0));
    expected.bottom_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A bottom-edge round on a plate offset from the origin keeps its place in the file.
#[test]
fn a_bottom_edge_round_keeps_where_the_part_is() {
    let mut expected = spec(&[], None);
    expected.bottom_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    let (plate, offset) = found(&synth::plate(&expected, 32, [10.0, -5.0, 3.0]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [10.0, -5.0, 3.0]);
}

/// A coarsely tessellated 3 mm round on all four top edges of a thin plate (80×50×5, 32
/// segments): the chord deficit is systematic (about 0.14%) but within the final 1% rebuild
/// gate, and `check_walls` checks every strip facet against the cylinder within its sagitta,
/// so the plate still recognises (review finding).
#[test]
fn recognises_a_coarsely_tessellated_top_round() {
    let mut expected = spec(&[], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 3.0, edges: [true; 4], chamfer: false });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A 2 mm round on all four top edges of a plate whose corners are rounded with the same radius:
/// the corners blend as sphere octants (roadmap 8.4).
#[test]
fn recognises_top_rounds_with_matching_corner_rounds() {
    let mut expected = spec(&[(40.0, 25.0, 6.0)], Some(2.0));
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// A round on all four top edges whose radius differs from the corner rounds is refused with
/// the dedicated top-edge reason, not a generic one: the corner blend is no sphere octant
/// (roadmap 8.4, review finding).
#[test]
fn refuses_top_rounds_with_mismatched_corner_rounds() {
    let mut s = spec(&[], Some(2.0));
    s.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [true; 4], chamfer: false });
    let mesh = synth::plate(&s, 32, [0.0; 3]);
    match recognize(&mesh) {
        Recognition::Plate { .. } => panic!("recognised a top round with mismatched corner rounds"),
        Recognition::Unrecognized { reason } => assert!(reason.to_string().contains("top edges"), "{reason}"),
        _ => {}
    }
}

/// A top-edge round on a plate far above the origin: the classification must measure in one Z
/// frame, not mix absolute and relative heights (review finding).
#[test]
fn recognises_top_rounds_on_an_offset_plate() {
    let mut expected = spec(&[(40.0, 25.0, 8.0)], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    let (plate, offset) = found(&synth::plate(&expected, 32, [10.0, 20.0, 50.0]));
    assert_eq!(plate, expected);
    assert_eq!(offset, [10.0, 20.0, 50.0]);
}

/// A top chamfer's deviation report must label the carried edges as chamfers and measure them
/// against the 45° plane anchored at the lowered outer edge, not against the round's cylinder
/// (review finding).
#[test]
fn chamfer_top_edges_are_labelled_and_measured_as_chamfers() {
    let mut expected = spec(&[], None);
    expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [false, true, false, true], chamfer: true });
    let mesh = synth::plate(&expected, 24, [0.0; 3]);
    let found = recognize(&mesh);
    let dev = crate::recognize::deviations(&mesh, &found);
    let top: Vec<_> = dev.iter().filter(|(l, _)| l.starts_with("top edge")).collect();
    assert_eq!(top.len(), 2, "{dev:?}");
    for (label, d) in top {
        assert!(label.contains("chamfer"), "{label}");
        assert!(*d < 0.05, "{label}: {d}");
    }
    // No spurious errors anywhere, including the uncarried end walls near the corners (their
    // samples must be measured against the wall, not the chamfer).
    assert!(dev.iter().all(|(_, d)| *d < 0.05), "{dev:?}");
}

/// A plate with a top-edge round lying along X must not be converted to a profile (which would
/// silently fill the rounds in): the conversion is refused, exact-or-nothing (review finding).
#[test]
fn a_top_rounded_plate_along_x_is_not_converted_to_a_profile() {
    let mut s = spec(&[], None);
    s.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false });
    let mesh = Axis::X.unrotate_mesh(&synth::plate(&s, 24, [0.0; 3]));
    match recognize(&mesh) {
        // The conversion to a profile would fill the rounds in silently.
        Recognition::Profile { .. } => panic!("a top-rounded plate along X was converted to a profile, filling the rounds in"),
        Recognition::Unrecognized { reason } => assert!(reason.to_string().contains("top edges"), "{reason}"),
        // Another gated reading (a combined part) is fine: it has its own volume check.
        _ => {}
    }
}

/// A top-edge round on a plate with a polygonal cut-out must not take the profile branch (which
/// would silently drop the treatment and pass the volume gate on a small cut-out): refused,
/// exact-or-nothing (review finding).
#[test]
fn a_top_fillet_plate_with_a_cutout_is_refused() {
    let mut s = spec(&[], None);
    s.cutouts = vec![crate::recognize::CutoutSpec {
        corners: vec![[35.0, 20.0], [45.0, 20.0], [45.0, 30.0], [35.0, 30.0]],
        arcs: Vec::new(),
        splines: Vec::new(),
        fillet_rs: Vec::new(),
        ellipse: None,
    }];
    s.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 1.0, edges: [true; 4], chamfer: false });
    let mesh = synth::plate(&s, 24, [0.0; 3]);
    match recognize(&mesh) {
        Recognition::Profile { .. } => panic!("a top-rounded plate with a cut-out became a profile, filling the round in"),
        Recognition::Unrecognized { reason } => assert!(reason.to_string().contains("top edges"), "{reason}"),
        _ => {}
    }
}

/// Finely tessellated facets of an uncarried edge's vertical end wall can lie inside a carried
/// edge's strip footprint near the corner; `top_fillet_kind` must skip them, or their horizontal
/// normals and off-cylinder corners would fail the classification (review finding).
#[test]
fn top_fillet_kind_ignores_uncarried_end_wall_facets() {
    use super::super::prism::{TopFillet, edge_fillet_kind};
    let corners = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let f = TopFillet { v: 1.0, edges: [true, false, true, false], chamfer: false };
    let tol = crate::plate::tolerance(80.0);
    // Two strip facets on carried edge 0 (the bottom) at different arc angles, so neither the
    // 45° plane nor a single plane fits: their corners on the quarter cylinder (axis y = 1,
    // z = 4, radius 1).
    let strip = [[10.0, 0.0, 4.0], [20.0, 0.0, 4.0], [15.0, 1.0, 5.0]];
    let strip2 = [[30.0, 0.0, 4.0], [40.0, 0.0, 4.0], [35.0, 0.293, 4.707]];
    // A rogue facet of the uncarried left end wall (plan on x = 0) above the band's bottom:
    // inside edge 0's strip footprint, but on the vertical wall, not the round.
    let end_wall = [[0.0, 0.2, 4.05], [0.0, 0.3, 4.05], [0.0, 0.2, 4.15]];
    let mesh = Mesh::new(vec![strip, strip2, end_wall]);
    assert_eq!(
        edge_fillet_kind(&mesh, [0.0; 3], 5.0, 5.0, true, &corners, &[], &f, tol),
        Ok(false),
        "the end-wall facet must not spoil the round"
    );
}

/// `top_fillet_fit` takes the top outline as the bottom's eroded rectangle: extra collinear
/// points are fine, but a notch that happens to inset whole sides is refused with the dedicated
/// top-edge reason instead of passing the bounding boxes (review finding).
#[test]
fn top_fillet_fit_requires_the_eroded_rectangle() {
    use super::super::prism::top_fillet_fit;
    let tol = crate::plate::tolerance(80.0);
    let bottom = vec![[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    // The eroded rectangle, with an extra collinear point on the bottom side.
    let top = vec![[2.0, 2.0], [40.0, 2.0], [78.0, 2.0], [78.0, 48.0], [2.0, 48.0]];
    assert_eq!(top_fillet_fit(&top, &bottom, tol).ok().flatten(), Some((2.0, [true; 4])), "an eroded rectangle with collinear points fits");
    // A notch on the top side: the boxes inset by 2 on that side, but the outline is no eroded
    // rectangle.
    let notched = vec![[0.0, 2.0], [30.0, 2.0], [30.0, 8.0], [50.0, 8.0], [50.0, 2.0], [80.0, 2.0], [80.0, 50.0], [0.0, 50.0]];
    let why = top_fillet_fit(&notched, &bottom, tol).expect_err("a notch is no eroded rectangle");
    assert!(why.to_string().contains("top edges"), "{why}");
}

/// At a sharp corner with all four top edges rounded, the neighbouring strips' footprints
/// overlap: a refined facet of the right edge's cylinder near the corner lies in the bottom
/// edge's footprint too, but beyond the mitre, so it belongs to the right edge and must not be
/// measured against the bottom edge's cylinder (review finding).
#[test]
fn top_fillet_kind_assigns_corner_facets_to_their_own_edge() {
    use super::super::prism::{TopFillet, edge_fillet_kind};
    let corners = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let f = TopFillet { v: 1.0, edges: [true; 4], chamfer: false };
    let tol = crate::plate::tolerance(80.0);
    // Strip facets on the bottom (y axis 1, z 4) and right (x axis 79, z 4) cylinders.
    let bottom = [[10.0, 0.0, 4.0], [20.0, 0.0, 4.0], [15.0, 1.0, 5.0]];
    let bottom2 = [[30.0, 0.0, 4.0], [40.0, 0.0, 4.0], [35.0, 0.293, 4.707]];
    // A small facet on the right edge's cylinder close to the corner (80, 0): inside the bottom
    // edge's footprint, its corners 0.18 mm off the bottom cylinder.
    let x = |z: f64| 79.0 + (1.0 - (z - 4.0) * (z - 4.0)).sqrt();
    let right = [[x(4.05), 0.2, 4.05], [x(4.05), 0.3, 4.05], [x(4.15), 0.2, 4.15]];
    let mesh = Mesh::new(vec![bottom, bottom2, right]);
    assert_eq!(
        edge_fillet_kind(&mesh, [0.0; 3], 5.0, 5.0, true, &corners, &[], &f, tol),
        Ok(false),
        "the right edge's facet is no bottom-strip facet"
    );
}

/// With the vertical corners rounded like the top edges, the corner blend's disk also covers part
/// of the flat top face: a refined top-face facet there is no blend facet (review finding).
#[test]
fn top_fillet_kind_skips_top_face_facets_in_the_blend_disk() {
    use super::super::prism::{TopFillet, edge_fillet_kind};
    let corners = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let f = TopFillet { v: 2.0, edges: [true; 4], chamfer: false };
    let tol = crate::plate::tolerance(80.0);
    let bottom = [[10.0, 0.0, 3.0], [20.0, 0.0, 3.0], [15.0, 2.0, 5.0]];
    let bottom2 = [[30.0, 0.0, 3.0], [40.0, 0.0, 3.0], [35.0, 0.586, 4.414]];
    // The bottom face, so the facet below sits on the top face of a closed height range.
    let floor = [[0.0, 0.0, 0.0], [80.0, 50.0, 0.0], [80.0, 0.0, 0.0]];
    let top_face = [[2.5, 2.5, 5.0], [2.6, 2.5, 5.0], [2.5, 2.6, 5.0]];
    let mesh = Mesh::new(vec![bottom, bottom2, floor, top_face]);
    assert_eq!(
        edge_fillet_kind(&mesh, [0.0; 3], 5.0, 5.0, true, &corners, &[2.0; 4], &f, tol),
        Ok(false),
        "the top face is no blend surface"
    );
}

/// A whole plate whose corner strips are refined: every all-four round still recognised.
#[test]
fn recognises_finely_tessellated_top_rounds() {
    for (r, corner, seg) in [(1.0, None, 96), (2.0, Some(2.0), 96), (1.0, None, 128)] {
        let mut expected = spec(&[], corner);
        expected.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r, edges: [true; 4], chamfer: false });
        assert_eq!(found(&synth::plate(&expected, seg, [0.0; 3])).0, expected, "r={r} corner={corner:?} seg={seg}");
    }
}

/// With the vertical corners rounded like the top edges, the corner's blend disk also covers the
/// straight strips short of the corner quadrant: a refined facet of the bottom edge's cylinder
/// there (x > 2) is no sphere facet (review finding).
#[test]
fn top_fillet_kind_restricts_the_blend_to_the_corner_quadrant() {
    use super::super::prism::{TopFillet, edge_fillet_kind};
    let corners = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let f = TopFillet { v: 2.0, edges: [true; 4], chamfer: false };
    let tol = crate::plate::tolerance(80.0);
    let bottom = [[10.0, 0.0, 3.0], [20.0, 0.0, 3.0], [15.0, 2.0, 5.0]];
    let bottom2 = [[30.0, 0.0, 3.0], [40.0, 0.0, 3.0], [35.0, 0.586, 4.414]];
    // On the bottom cylinder (axis y = 2, z = 3, radius 2), inside the disk about (2, 2).
    let y = |z: f64| 2.0 - (4.0 - (z - 3.0) * (z - 3.0)).sqrt();
    let near_corner = [[2.5, y(3.8), 3.8], [2.6, y(3.8), 3.8], [2.5, y(3.9), 3.9]];
    let mesh = Mesh::new(vec![bottom, bottom2, near_corner]);
    assert_eq!(
        edge_fillet_kind(&mesh, [0.0; 3], 5.0, 5.0, true, &corners, &[2.0; 4], &f, tol),
        Ok(false),
        "a strip facet short of the corner quadrant"
    );
}

/// A bevel that is no 45° chamfer (1 mm in, 0.5 mm down) along one top edge, meshed as two long
/// triangles: the round's vertex check must not take the facet's 80 mm length as sagitta slack
/// and call it a 1 mm round (review finding).
#[test]
fn a_non_45_degree_bevel_is_no_top_round() {
    // The profile across the plate (Y, Z), extruded 80 mm along X: a prism along Z, its axes
    // turned (x, y, z) -> (z, x, y).
    let profile = [[0.0, 0.0], [50.0, 0.0], [50.0, 5.0], [1.0, 5.0], [0.0, 4.5]];
    let along_z = synth::prism(&profile, &[], 80.0, [0.0; 3]);
    let mesh = Mesh::new(along_z.triangles.iter().map(|t| t.map(|p| [p[2], p[0], p[1]])).collect());
    if let Recognition::Plate { plate, .. } = recognize(&mesh) {
        assert!(plate.top_edge_fillet.is_none(), "a 1 x 0.5 mm bevel recognised as {:?}", plate.top_edge_fillet);
    }
}

/// A plate with 2 mm rounds on all four top edges, its vertical corners sharp (`rc` 0) or
/// rounded with `rc`, its band sampled every `deg` degrees around the round: the rings nearest
/// the top lie within the tolerance of the top face and are sorted into it.
fn angle_sampled_round_plate(deg: f64, rc: f64) -> Mesh {
    let (x, y, h, v) = (80.0, 50.0, 5.0, 2.0);
    // The outline eroded by `g`: a rectangle whose corners are arcs of radius `rc - g` about the
    // corner fillets' centres (12 points per arc), or sharp.
    let ring = |g: f64| -> Vec<P2> {
        let centres = [[rc, rc], [x - rc, rc], [x - rc, y - rc], [rc, y - rc]];
        let mut out = Vec::new();
        for (c, centre) in centres.iter().enumerate() {
            if rc > 0.0 {
                let r = (rc - g).max(0.0);
                for k in 0..=12 {
                    let a = (c as f64 - 2.0) * PI / 2.0 + PI / 2.0 * f64::from(k) / 12.0;
                    out.push([centre[0] + r * a.cos(), centre[1] + r * a.sin()]);
                }
            } else {
                let s = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]][c];
                out.push([centre[0] + s[0] * g, centre[1] + s[1] * g]);
            }
        }
        out
    };
    let bottom = ring(0.0);
    let n_pts = bottom.len();
    let mut triangles: Vec<[[f64; 3]; 3]> =
        synth::triangulate(&bottom, &[]).into_iter().map(|[a, b, c]| [[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]).collect();
    let ring_quads = |tris: &mut Vec<[[f64; 3]; 3]>, a: &[P2], za: f64, b: &[P2], zb: f64| {
        for i in 0..n_pts {
            let (p, q, r, s) = (a[i], a[(i + 1) % n_pts], b[i], b[(i + 1) % n_pts]);
            tris.push([[p[0], p[1], za], [q[0], q[1], za], [r[0], r[1], zb]]);
            tris.push([[q[0], q[1], za], [s[0], s[1], zb], [r[0], r[1], zb]]);
        }
    };
    ring_quads(&mut triangles, &bottom, 0.0, &bottom, h - v);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a whole number of degrees
    let n = (90.0 / deg).round() as usize;
    let (mut prev, mut prev_z) = (bottom, h - v);
    for k in 1..=n {
        let a = (k as f64 * deg).to_radians();
        let (g, z) = (v - v * a.cos(), h - v + v * a.sin());
        let next = ring(g);
        ring_quads(&mut triangles, &prev, prev_z, &next, z);
        (prev, prev_z) = (next, z);
    }
    // The top face, fanned from its centre over the last ring (a collapsed arc's coincident
    // points give no facet).
    let mid = [x / 2.0, y / 2.0];
    for i in 0..n_pts {
        let (a, b) = (prev[i], prev[(i + 1) % n_pts]);
        if (a[0] - b[0]).abs() > 1e-9 || (a[1] - b[1]).abs() > 1e-9 {
            triangles.push([[mid[0], mid[1], h], [a[0], a[1], h], [b[0], b[1], h]]);
        }
    }
    Mesh::new(triangles)
}

/// Finely sampled rounds (1° steps): the near-tangent ring 0.0003 mm below the top joins the top
/// face, so the top outline's inset is 1.965 mm, not the 2 mm radius; the radius must come from
/// the curved surface, or finer export resolution would refuse the plate (review finding).
#[test]
fn recognises_finely_sampled_top_rounds_with_near_tangent_top_facets() {
    for (deg, rc) in [(1.0, 0.0), (5.0, 0.0), (15.0, 0.0), (1.0, 2.0), (15.0, 2.0)] {
        let mesh = angle_sampled_round_plate(deg, rc);
        let Recognition::Plate { plate, .. } = recognize(&mesh) else { panic!("{deg}° rc {rc}: {}", reason(&mesh)) };
        assert_eq!(
            plate.top_edge_fillet,
            Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false }),
            "{deg}° rc {rc}"
        );
    }
}

/// A round on one top edge only, the uncarried end walls refined: an end-wall vertex inside the
/// strip's footprint (here `(0, 0.6, 4.4)`, `a = d = 0.6`) must not be taken for the radius fit's
/// best round vertex (review finding).
#[test]
fn the_round_radius_ignores_uncarried_end_wall_vertices() {
    let mut s = spec(&[], None);
    s.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true, false, false, false], chamfer: false });
    let mut mesh = synth::plate(&s, 32, [0.0; 3]);
    // Split the left end wall's facets at an extra vertex on that wall, inside the strip's
    // footprint: the wall stays the same, refined.
    let extra = [0.0, 0.6, 4.4];
    let count = mesh.triangles.len();
    let mut refined = Vec::new();
    for t in mesh.triangles {
        let on_left = t.iter().all(|p| p[0].abs() < 1e-9);
        let contains = on_left && {
            // `extra` inside the facet's (y, z) triangle.
            let [a, b, c] = t.map(|p| [p[1], p[2]]);
            let q = [extra[1], extra[2]];
            let side = |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (q[1] - u[1]) - (v[1] - u[1]) * (q[0] - u[0]);
            let (s1, s2, s3) = (side(a, b), side(b, c), side(c, a));
            (s1 > 1e-9 && s2 > 1e-9 && s3 > 1e-9) || (s1 < -1e-9 && s2 < -1e-9 && s3 < -1e-9)
        };
        if contains {
            refined.push([t[0], t[1], extra]);
            refined.push([t[1], t[2], extra]);
            refined.push([t[2], t[0], extra]);
        } else {
            refined.push(t);
        }
    }
    assert!(refined.len() == count + 2, "the extra vertex lies in one end-wall facet");
    mesh = Mesh::new(refined);
    assert_eq!(found(&mesh).0, s);
}

/// A 45° chamfer on all four top edges of a plate whose corners are rounded: the corners are
/// cones, not the sphere octants of a round, and SolidCraft's chamfer of the straight edges is
/// not checked for them, so the plate recogniser refuses it with the top-edge reason instead of
/// passing it through a sphere test (review finding). Read by the rim the edges are one chamfer.
#[test]
fn a_chamfer_with_rounded_corners_is_no_plate() {
    let mut s = spec(&[], Some(2.0));
    s.top_edge_fillet = Some(crate::recognize::TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: true });
    let mesh = synth::plate(&s, 32, [0.0; 3]);
    let why = plate_reason(&mesh);
    assert!(why.contains("top edges"), "{why}");
    let Recognition::Blended { rims, .. } = recognize(&mesh) else { panic!("no chamfer") };
    assert_eq!(rims.len(), 1);
    assert!(matches!(rims[0].kind, RimKind::Chamfer { level, upright } if (level - 2.0).abs() < 1e-3 && (upright - 2.0).abs() < 1e-3));
}

/// The radius fit takes a corner-blend sample only inside the corner's quadrant: a straight
/// cylinder vertex just beyond the tangent line (`x = 2.2` at a corner rounded with 2 mm) is the
/// strip's, and fitted to the sphere it would give 2.034 mm (review finding).
#[test]
fn the_round_radius_takes_blend_samples_only_in_the_corner_quadrant() {
    use super::super::prism::{TopFillet, round_radius};
    let corners = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let f = TopFillet { v: 2.0, edges: [true; 4], chamfer: false };
    let tol = crate::plate::tolerance(80.0);
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let (a, z) = (2.0 - 2.0 * s, 3.0 + 2.0 * s);
    // The strip's only sampled vertex at 45° lies near the corner, just beyond its tangent line.
    let between = [[2.2, a, z]];
    let r = round_radius(&f, &between, &corners, &[2.0; 4], 5.0, true, tol);
    assert!((r - 2.0).abs() < 1e-9, "{r}");
}

/// Review guard (snap to round steps): rounding a hole must compare the openings' heads too —
/// two Ø2 bores with Ø5.996 counterbores 5.999 mm apart have a valid 0.003 mm wall between the
/// recesses, which rounding both heads to Ø6 would remove.
#[test]
fn rounded_counterbore_heads_keep_their_separating_wall() {
    use super::super::prism::snap_hole_diameters;
    use crate::recognize::HoleHead;
    let head = || Some(HoleHead::Counterbore { d: 5.996, depth: 2.0, bottom: false });
    let mut holes = vec![
        HoleSpec { x: 0.0, y: 0.0, d: 1.996, head: head(), blind: None },
        HoleSpec { x: 5.999, y: 0.0, d: 1.996, head: head(), blind: None },
    ];
    snap_hole_diameters(&mut holes, 5.0, 1e-3);
    for h in &holes {
        let Some(HoleHead::Counterbore { d, .. }) = &h.head else { panic!("head lost") };
        assert!((d - 5.996).abs() < 1e-9, "the head rounds to {d}, erasing the wall");
    }
}

/// Review guard: a rounded pocket next to a rounded hole must not merge the two cavities — the
/// 19.996 mm wide pocket at (20, 20) beside the Ø1.996 mm hole at (30.999, 20) keeps its 0.003 mm
/// wall, so the pocket's width is not rounded to 20 mm.
#[test]
fn a_rounded_pocket_keeps_its_wall_to_a_rounded_hole() {
    use super::super::prism::{snap_cross_clearance, snap_hole_diameters, snap_pocket_sizes};
    use crate::recognize::{HoleSpec, PocketSpec};
    let mut pockets = vec![PocketSpec { x: 20.0, y: 20.0, w: 19.996, l: 10.0, depth: 2.0, bottom: false }];
    let mut holes = vec![HoleSpec { x: 30.999, y: 20.0, d: 1.996, head: None, blind: None }];
    let mut slots = Vec::new();
    snap_hole_diameters(&mut holes, 5.0, 1e-3);
    let exact_hole_d = vec![1.996];
    let exact_slot: Vec<(f64, f64)> = Vec::new();
    let exact_pocket = vec![(pockets[0].w, pockets[0].l)];
    snap_pocket_sizes(&mut pockets, 60.0, 40.0);
    snap_cross_clearance(&mut holes, &exact_hole_d, &mut slots, &exact_slot, &mut pockets, &exact_pocket);
    assert!((pockets[0].w - 19.996).abs() < 1e-9, "the pocket rounds to {} wide, merging with the hole", pockets[0].w);
}

/// Review guard: two adjacent slots' rounded widths must not remove their separating wall.
#[test]
fn rounded_slots_keep_their_separating_wall() {
    use super::super::prism::snap_slot_sizes;
    use crate::recognize::SlotSpec;
    let mut slots = vec![
        SlotSpec { x: 20.0, y: 20.0, len: 8.0, w: 1.996, angle: 0.0 },
        SlotSpec { x: 20.0, y: 21.999, len: 8.0, w: 1.996, angle: 0.0 },
    ];
    snap_slot_sizes(&mut slots, 60.0, 40.0);
    for s in &slots {
        assert!((s.w - 1.996).abs() < 1e-9, "the slot rounds to {} wide, merging with its neighbour", s.w);
    }
}

/// Review guard: the all-edge fillet radius is revalidated against the rounded extents — a
/// 40 × 40 × 3.994 mm box with radius 1.996 mm does not become 3.995 mm thick with radius 2 mm
/// (the fillets would overlap); the fitted dimensions are kept.
#[test]
fn a_rounded_box_keeps_feasible_dimensions_when_rounding_the_extents() {
    let mesh = synth::rounded_box(40.0, 40.0, 3.994, 1.996, 24, [0.0; 3]);
    let (plate, _) = found(&mesh);
    assert!((plate.z - 3.994).abs() < 1e-3, "the thickness rounds to {}", plate.z);
    let r = plate.edge_fillet_r.expect("an edge fillet");
    assert!(2.0 * r < plate.z.min(plate.x).min(plate.y), "an infeasible fillet r={r} on {} x {} x {}", plate.x, plate.y, plate.z);
}

/// Review guard: adjacent outline fillets are revalidated against the rounded side lengths — a
/// 40 × 3.994 × 5 mm plate with four 1.996 mm corner fillets must not be emitted as 3.995 mm wide
/// with four 2 mm fillets (they would overlap); the fitted dimensions are kept.
#[test]
fn rounded_outline_fillets_do_not_overlap_on_a_rounded_side() {
    let mut expected = spec(&[], None);
    expected.x = 40.0;
    expected.y = 3.994;
    expected.outline_fillet_rs = vec![1.996; 4];
    let (plate, _) = found(&synth::plate(&expected, 32, [0.0; 3]));
    assert!((plate.y - 3.994).abs() < 1e-3, "the width rounds to {}", plate.y);
    for &r in &plate.outline_fillet_rs {
        let side = plate.y.min(plate.x);
        assert!(2.0 * r <= side + 1e-3, "an infeasible fillet r={r} on a {side} mm side");
    }
}

/// Review guard: rounding a step depth and the bottom-drilled bore depth under it must not seal
/// the passage — a 3.003 mm bore under a 2.004 mm step in a 5.007 mm plate stays connected, so
/// neither depth is rounded (2 mm + 3 mm would leave a 0.007 mm membrane).
#[test]
fn rounded_step_floor_bore_keeps_its_passage() {
    use super::super::prism::snap_blind_depths;
    use crate::recognize::{Blind, HoleSpec, OutlinePocketSpec};
    let mut holes = vec![HoleSpec { x: 20.0, y: 20.0, d: 2.0, head: None, blind: Some(Blind { depth: 3.003, bottom: true }) }];
    let mut pockets = Vec::new();
    let mut outline_pockets =
        vec![OutlinePocketSpec { corners: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]], depth: 2.004, bottom: false }];
    snap_blind_depths(&mut holes, &mut pockets, &mut outline_pockets, 5.007, 1e-3);
    assert!((holes[0].blind.expect("still blind").depth - 3.003).abs() < 1e-9, "the bore depth rounds, sealing the passage");
    assert!((outline_pockets[0].depth - 2.004).abs() < 1e-9, "the step depth rounds, sealing the passage");
}

/// Review guard: a carried top-edge round is revalidated against the rounded extents — a
/// 40 × 3.994 × 5 mm plate with radius-1.996 mm rounds on the two opposite long top edges must
/// not be emitted as 3.995 mm wide with two 2 mm rounds (they would overlap).
#[test]
fn a_rounded_top_edge_round_keeps_feasible_extents() {
    use crate::recognize::TopEdgeFillet;
    let mut expected = spec(&[], None);
    expected.x = 40.0;
    expected.y = 3.994;
    expected.top_edge_fillet = Some(TopEdgeFillet { r: 1.996, edges: [true, false, true, false], chamfer: false });
    let (plate, _) = found(&synth::plate(&expected, 32, [0.0; 3]));
    let t = plate.top_edge_fillet.expect("a top-edge round");
    assert!(
        2.0 * t.r < plate.y.min(plate.x).min(plate.z) + 1e-3,
        "an infeasible round r={} on {} x {} x {}",
        t.r,
        plate.x,
        plate.y,
        plate.z
    );
}

/// A box rounded all over whose holes run along Y (a printed bar lying on its side, as the
/// modular enclosure's corpus part): Z finds no plate, Y does, and the profile keeps the rounding
/// as `edge_fillet_r` — written as a fillet of all twelve edges — instead of refusing the part.
#[test]
fn rounded_box_along_y_is_a_profile_with_every_edge_rounded() {
    let along_z = synth::rounded_box_with_holes(12.0, 50.0, 6.0, 0.5, &[(6.0, 10.0, 3.0), (6.0, 40.0, 3.0)], 8, 32);
    let mesh = Mesh { triangles: along_z.triangles.iter().map(|t| t.map(|p| Axis::Y.unrotate(p))).collect() };
    let Recognition::Profile { profile, axis, .. } = recognize(&mesh) else { panic!("a profile along Y: {:?}", reason(&mesh)) };
    assert_eq!(axis, Axis::Y);
    assert_eq!(profile.edge_fillet_r, Some(0.5));
    assert_eq!(profile.holes.len(), 2);
    assert!(crate::check::volume_matches(profile.volume(), mesh.volume()), "{} vs {}", profile.volume(), mesh.volume());
    let design = serde_json::to_string(&profile.to_design_on("bar", [0.0; 3], axis)).expect("serialises");
    assert!(design.contains("\"edge_fillet_r\""), "the rounding is a parameter");
    assert!(design.contains("EdgeFillet1"), "the twelve edges are filleted");
    assert_eq!(design.matches("|F2:top").count() + design.matches("|F2:start").count(), 8, "four edges at each cap");
}
