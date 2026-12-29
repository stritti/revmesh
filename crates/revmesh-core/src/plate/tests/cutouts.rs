use std::f64::consts::PI;

use crate::plate::P2;
use crate::recognize::{ArcSide, CutoutSpec, EllipseSpec, HoleSpec, ProfileSpec, SplineSide};
use crate::synth;

use super::{found_layers, found_profile, plate_reason, plate_with_cutout, spec, stadium};

/// Roadmap 5.2: a D-shaped cut-out (half a circle closed by its diameter) has every corner on a
/// circle but is no round hole — it is a cut-out of two corners with one arc side.
#[test]
fn d_shaped_cut_out_is_a_cut_out_not_a_hole() {
    let outline = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let half: Vec<P2> = (0..=32).map(|i| f64::from(i) * PI / 32.0).map(|a| [40.0 + 2.0 * a.cos(), 25.0 + 2.0 * a.sin()]).collect();
    let mesh = synth::prism(&outline, &[half], 5.0, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    for mesh in [&mesh, &reread] {
        let (plate, _) = found_profile(mesh);
        assert_eq!(plate.holes, []);
        assert_eq!(plate.cutouts.len(), 1);
        let c = &plate.cutouts[0];
        assert_eq!(c.corners, [[38.0, 25.0], [42.0, 25.0]], "the diameter's two ends");
        assert_eq!(c.arcs.len(), 2);
        assert!(c.arcs[0].is_none(), "the chord is a straight side: {:?}", c.arcs);
        let arc = c.arcs[1].expect("the arc side closes the D");
        assert_eq!(arc.centre, [40.0, 25.0]);
        assert!((arc.r - 2.0).abs() < 1e-3, "{}", arc.r);
        assert_eq!(c.fillet_rs, [] as [f64; 0]);
        // Half a disk of radius 2 is cut out: area 2 pi, times the 5 mm thickness.
        let want = (80.0 * 50.0 - 2.0 * PI) * 5.0;
        assert!((plate.volume() - want).abs() / want < 0.01, "{} vs {want}", plate.volume());
    }
    // A shaft's D-hole: a full circle with a flat cutting off a 74° arc — the same cut-out, its
    // arc side spanning 286°.
    let flat = (0.8_f64).acos();
    let mut shaft: Vec<P2> = (0..=27)
        .map(|i| -PI + flat + f64::from(i) * (2.0 * PI - 2.0 * flat) / 27.0)
        .map(|a| [40.0 + 2.5 * a.cos(), 25.0 + 2.5 * a.sin()])
        .collect();
    shaft.rotate_left(14);
    let (plate, _) = found_profile(&synth::prism(&outline, &[shaft], 5.0, [0.0; 3]));
    assert_eq!(plate.holes, []);
    assert_eq!(plate.cutouts.len(), 1);
    let c = &plate.cutouts[0];
    assert_eq!(c.corners.len(), 2, "the flat's two ends: {:?}", c.corners);
    assert_eq!(c.arcs.iter().filter(|a| a.is_some()).count(), 1);
    let arc = c.arcs.iter().flatten().next().expect("one arc side");
    assert!((arc.r - 2.5).abs() < 1e-3, "{}", arc.r);
}

/// A hole of six facets is no round hole but a hexagonal cut-out, rebuilt as it is.
#[test]
fn hexagonal_cut_out_is_not_a_hole() {
    let (plate, _) = found_profile(&synth::plate(&spec(&[(40.0, 25.0, 10.0)], None), 6, [0.0; 3]));
    assert_eq!(plate.holes, []);
    assert_eq!(plate.cutouts.len(), 1);
    assert_eq!(plate.cutouts[0].corners.len(), 6);
    assert_eq!(plate.cutouts[0].corners[0], [37.5, 20.67]);
}

/// A 70 x 40 x 6 plate exported from SolidCraft 0.62 with a 16 x 20 rectangular and a
/// hexagonal cut-out (7 mm to its corners) and an Ø5 hole.
#[test]
fn recognises_polygonal_cut_outs() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/cutouts.stl")).expect("parses");
    let (plate, _) = found_profile(&mesh);
    assert_eq!(plate.corners, [[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [0.0, 40.0]]);
    assert_eq!(plate.cutouts.len(), 2);
    assert_eq!(plate.cutouts[0].corners, [[8.0, 10.0], [24.0, 10.0], [24.0, 30.0], [8.0, 30.0]]);
    assert_eq!(plate.cutouts[1].corners.len(), 6);
    // SolidCraft measured 13,998.356 mm³; the hexagon's corners are rounded to 0.01 mm.
    assert!((plate.volume() - 13_998.356).abs() < 0.05, "{}", plate.volume());
}

/// Cut-outs of straight sides: a rectangle, a triangle, an L-shape, and a slot whose ends
/// are three facets each. A curve of many gentle corners that is no ellipse is no polygon of
/// a plate either; a full ellipse is a cut-out of its own (see `an_elliptical_cut_out_is_recognised`).
#[test]
fn polygonal_cut_outs() {
    let rectangle = vec![[10.0, 10.0], [25.0, 10.0], [25.0, 30.0], [10.0, 30.0]];
    let triangle = vec![[40.0, 10.0], [60.0, 12.0], [48.0, 30.0]];
    let ell = vec![[30.0, 35.0], [50.0, 35.0], [50.0, 40.0], [35.0, 40.0], [35.0, 45.0], [30.0, 45.0]];
    let outline = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let mesh = synth::prism(&outline, &[rectangle.clone(), triangle.clone(), ell.clone()], 6.0, [0.0; 3]);
    let (plate, _) = found_profile(&mesh);
    let corners: Vec<Vec<P2>> = plate.cutouts.iter().map(|c| c.corners.clone()).collect();
    assert_eq!(corners, [rectangle, triangle, ell]);
    assert!(plate.cutouts.iter().all(|c| !c.has_arcs()));
    assert!((plate.volume() - mesh.volume()).abs() < 1e-6);
    let (plate, _) = found_profile(&plate_with_cutout(stadium([40.0, 25.0], 18.0, 7.0, 0.0, 3)));
    assert_eq!(plate.cutouts[0].corners.len(), 8);
    let gentle = super::squircle([40.0, 25.0], 12.0, 6.0, 30);
    let mesh = plate_with_cutout(gentle);
    plate_reason(&mesh);
    // In layers it is the opening it is, side by side.
    assert!((found_layers(&mesh).volume() - mesh.volume()).abs() < 1e-3 * mesh.volume());
}

/// A cut-out loop that is one full ellipse all the way round is recognised as an elliptical
/// cut-out: the fitted centre, semi-axes and angle snap to the output parameters, and the
/// rebuilt volume matches the mesh's (roadmap 5.2, open point 1). A full circle stays a hole's
/// shape, not a cut-out's.
#[test]
fn an_elliptical_cut_out_is_recognised() {
    let ring: Vec<P2> = (0..48)
        .map(|i| 2.0 * PI * f64::from(i) / 48.0)
        .map(|a| {
            let (s, c) = 30.0_f64.to_radians().sin_cos();
            [40.0 + 12.0 * a.cos() * c - 6.0 * a.sin() * s, 25.0 + 12.0 * a.cos() * s + 6.0 * a.sin() * c]
        })
        .collect();
    let mesh = plate_with_cutout(ring.clone());
    let (plate, _) = found_profile(&mesh);
    assert_eq!(plate.cutouts.len(), 1);
    let e = plate.cutouts[0].ellipse.expect("an elliptical cut-out");
    assert!(plate.cutouts[0].corners.is_empty() && !plate.cutouts[0].has_arcs());
    assert!((e.centre[0] - 40.0).abs() < 1e-6 && (e.centre[1] - 25.0).abs() < 1e-6, "{e:?}");
    assert!((e.a - 12.0).abs() < 1e-6 && (e.b - 6.0).abs() < 1e-6, "{e:?}");
    assert!((e.angle - 30.0_f64.to_radians()).abs() < 1e-6, "{e:?}");
    let volume = PI * 12.0 * 6.0;
    assert!((plate.volume() - (80.0 * 50.0 * 6.0 - volume * 6.0)).abs() / mesh.volume() < 1e-3, "{}", plate.volume());
    // A full circle cut-out is still a hole's shape, not a cut-out's: the loop is a hole.
    let circle: Vec<P2> = (0..48).map(|i| 2.0 * PI * f64::from(i) / 48.0).map(|a| [40.0 + 8.0 * a.cos(), 25.0 + 8.0 * a.sin()]).collect();
    let (plate, _) = super::found(&plate_with_cutout(circle));
    assert_eq!(plate.holes, [HoleSpec { x: 40.0, y: 25.0, d: 16.0, head: None, blind: None }]);
    assert!(plate.cutouts.is_empty(), "a full circle is a hole, not a cut-out: {:?}", plate.cutouts);
}

/// `cutout-arc.stl` (generated by the `plate_stl` example): a 70 x 40 x 6 plate with a 16 x 16
/// cut-out whose top side is a radius-8 semicircle. Recognised with the arc side on side 3 and
/// the deviation report measuring it as `cut-out 1, arc side 3`.
#[test]
fn recognises_the_arc_sided_cut_out_fixture() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/cutout-arc.stl")).expect("parses");
    let (plate, _) = found_profile(&mesh);
    assert_eq!(plate.cutouts.len(), 1);
    let c = &plate.cutouts[0];
    assert_eq!(c.corners, [[10.0, 10.0], [26.0, 10.0], [26.0, 26.0], [10.0, 26.0]]);
    let arc = c.arcs[2].expect("the top side is an arc side");
    assert_eq!(arc.centre, [18.0, 26.0]);
    assert!((arc.r - 8.0).abs() < 1e-9, "{}", arc.r);
    assert!((plate.volume() - 14_660.814_211).abs() < 0.01, "{}", plate.volume());
    let deviations = crate::plate::face_deviations(&mesh);
    let arc_side = deviations.iter().find(|(label, _)| label.contains("arc side")).expect("the arc side is reported");
    assert!(arc_side.0.contains("cut-out 1, arc side 3"), "{}", arc_side.0);
    assert!(arc_side.1 < 0.01, "the facets' sagitta, in mm: {}", arc_side.1);
}

/// A cut-out with an arc side — a 20 x 20 square whose top side bulges out as a radius-10
/// semicircle — is recognised as a cut-out with an arc side on its third side, and the rebuilt
/// profile matches the mesh's volume.
#[test]
fn arc_sided_cut_out_is_recognised() {
    let corners: Vec<P2> = vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]];
    let arcs: Vec<Option<ArcSide>> = vec![None, None, Some(ArcSide { centre: [20.0, 30.0], r: 10.0, cw: false }), None];
    let mesh = plate_with_cutout(synth::faceted_polygon(&corners, &arcs, &vec![None; corners.len()], 8));
    let (plate, _) = found_profile(&mesh);
    assert_eq!(plate.cutouts.len(), 1);
    let c: &CutoutSpec = &plate.cutouts[0];
    assert_eq!(c.corners, corners);
    assert!(c.arcs.iter().enumerate().all(|(i, a)| i == 2 || a.is_none()), "only the third side is an arc: {:?}", c.arcs);
    let arc = c.arcs[2].expect("the top side is an arc side");
    assert_eq!(arc.centre, [20.0, 30.0]);
    assert!((arc.r - 10.0).abs() < 1e-9, "the fitted radius, snapped: {}", arc.r);
    assert!((plate.volume() - mesh.volume()).abs() / mesh.volume() < 0.01, "{} vs {}", plate.volume(), mesh.volume());
}

/// Roadmap 5.2: a cut-out whose corners are all rounded is recognised — the corners as if they
/// were sharp, one radius per corner — and its volume counts the rounds out of the opening (a
/// 90° corner of radius 3 keeps r²(tan(45°) − π/4) ≈ 1.9315 mm²).
#[test]
fn rounded_corner_cut_out_is_recognised() {
    let ring = synth::rounded(&[[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]], &[3.0; 4], 32);
    let mesh = plate_with_cutout(ring);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let loss = 3.0_f64 * 3.0 * (1.0 - PI / 4.0);
    let want = (80.0 * 50.0 - (400.0 - 4.0 * loss)) * 6.0;
    for mesh in [&mesh, &reread] {
        let (plate, _) = found_profile(mesh);
        assert_eq!(plate.cutouts.len(), 1);
        let c = &plate.cutouts[0];
        assert_eq!(c.corners, [[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]]);
        assert_eq!(c.fillet_rs, vec![3.0; 4]);
        assert!(!c.has_arcs() && c.has_rounds());
        assert!((plate.volume() - want).abs() / want < 0.005, "{} vs {want}", plate.volume());
    }
}

/// A concave arc side in a cut-out (a notch bowing into the opening) is recognised, as in
/// outlines: a 20 x 20 square whose top side is an arc about [20, 40] (in the material) bulging
/// down into the opening — a clockwise (concave) sweep in the counter-clockwise loop — reads as
/// four corners with `cw` on the arc side, the segment comes out of the opening's area, and the
/// deviation report measures the arc side as `cut-out 1, arc side 3`.
#[test]
fn concave_arc_cut_out_is_recognised() {
    let r = (200.0_f64).sqrt();
    let mut ring: Vec<P2> = vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0]];
    for k in 1..32 {
        let t = -PI / 4.0 - (PI / 2.0) * f64::from(k) / 32.0; // clockwise from -45 deg to -135 deg
        ring.push([20.0 + r * t.cos(), 40.0 + r * t.sin()]);
    }
    ring.push([10.0, 30.0]);
    let mesh = plate_with_cutout(ring);
    let (plate, _) = found_profile(&mesh);
    assert_eq!(plate.cutouts.len(), 1);
    let c = &plate.cutouts[0];
    assert_eq!(c.corners, [[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]]);
    let arc = c.arcs[2].expect("the top side is an arc side");
    assert!(arc.cw, "concave: {arc:?}");
    assert!((arc.r - r).abs() < 1e-3, "{arc:?}");
    assert!((arc.centre[0] - 20.0).abs() < 1e-3 && (arc.centre[1] - 40.0).abs() < 1e-3, "{arc:?}");
    // The opening is the square minus the arc's 90 deg segment; the volume gate checks it too.
    let theta = PI / 2.0;
    let segment = 0.5 * r * r * (theta - theta.sin());
    let want = (80.0 * 50.0 - (400.0 - segment)) * 6.0;
    assert!((plate.volume() - want).abs() / want < 0.01, "{} vs {want}", plate.volume());
    assert!((plate.volume() - mesh.volume()).abs() / mesh.volume() < 0.01, "{} vs {}", plate.volume(), mesh.volume());
    let deviations = crate::plate::face_deviations(&mesh);
    let arc_side = deviations.iter().find(|(label, _)| label.contains("arc side")).expect("the arc side is reported");
    assert!(arc_side.0.contains("cut-out 1, arc side 3"), "{}", arc_side.0);
    assert!(arc_side.1 < 0.01, "the facets' sagitta, in mm: {}", arc_side.1);
}

/// A spec's rounded cut-out synthesises with its rounds (`synth::profile` tessellates it like
/// [`synth::rounded`]), so a spec-to-mesh round trip — through a binary STL's single precision —
/// recognises the same spec back (codex finding on #132).
#[test]
fn a_spec_with_a_rounded_cut_out_round_trips_through_a_mesh() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]],
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
            arcs: Vec::new(),
            splines: Vec::new(),
            fillet_rs: vec![3.0; 4],

            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 32, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (profile, offset) = found_profile(&reread);
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(profile, expected);
}

/// A rounded cut-out is written as a sharp cut plus a fillet, so its sharp corners must lie in
/// the material: here the outline's chamfer at `x + y = 21` cuts the corner `(10, 10)` off
/// (x + y = 20), while the 3 mm round's closest point (x + y = 20 + 3·√2 ≈ 24.2) still fits —
/// the sharp cut would open a notch through the chamfer and the fillet's edge would not exist,
/// so it is no plate (codex finding on #132). A cut-out whose sharp corner lies inside
/// (x + y = 30) is recognised.
#[test]
fn a_rounded_cut_out_whose_sharp_corner_crosses_the_outline_is_no_plate() {
    let outline = vec![[21.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0], [0.0, 21.0]];
    let cutout = |lo: f64| CutoutSpec {
        corners: vec![[lo, lo], [lo + 20.0, lo], [lo + 20.0, lo + 20.0], [lo, lo + 20.0]],
        arcs: Vec::new(),
        splines: Vec::new(),
        fillet_rs: vec![3.0; 4],

        ellipse: None,
    };
    let spec = |c: CutoutSpec| ProfileSpec {
        edge_fillet_r: None,
        corners: outline.clone(),
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![c],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&spec(cutout(10.0)), 32, [0.0; 3]);
    let why = plate_reason(&mesh);
    assert!(why.contains("sharp corner lies outside the material"), "{why}");
    // Read in layers, the rounds are arcs of the opening and need no sharp corner.
    assert_eq!(found_layers(&mesh).bands[0].arcs[1].iter().flatten().count(), 4);
    let (plate, _) = found_profile(&synth::profile(&spec(cutout(15.0)), 32, [0.0; 3]));
    assert_eq!(plate.corners, outline);
    assert_eq!(plate.cutouts[0].corners, [[15.0, 15.0], [35.0, 15.0], [35.0, 35.0], [15.0, 35.0]]);
    assert_eq!(plate.cutouts[0].fillet_rs, vec![3.0; 4]);
}

/// Re-triangulates the cut-out's wall over three consecutive arc facets `a-b-c` with a leaning
/// facet: the wall triangle `a0-b0-c1` (a and b at the bottom, c at the top) has all corners on
/// the round but a plan of real area — within the round's sagitta, which the wall-angle gate
/// allows only when the cut-out's rounds count towards its sagitta allowance (codex finding on
/// #132).
#[allow(clippy::float_cmp)] // the generator puts a wall's corners exactly above each other
fn leaning_cutout_wall(mesh: &crate::mesh::Mesh, ring: &[P2], z: f64) -> crate::mesh::Mesh {
    use crate::mesh::{cross, dot, sub};
    let n = ring.len();
    let len = |a: P2, b: P2| (b[0] - a[0]).hypot(b[1] - a[1]);
    let arc_run = |i: usize| {
        len(ring[(i + n - 1) % n], ring[i]) < 2.0
            && len(ring[i], ring[(i + 1) % n]) < 2.0
            && len(ring[(i + 1) % n], ring[(i + 2) % n]) < 2.0
    };
    let Some(i) = (0..n).find(|&i| arc_run(i)) else { panic!("no arc run in the ring") };
    let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
    // whether the wall triangle has an edge whose plan is the ring edge (u, v): it has a
    // vertical edge (same plan, different height), unlike the caps' triangles
    let on = |t: crate::mesh::Triangle, u: P2, v: P2| {
        let vertical = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].iter().any(|&(x, y)| x[0] == y[0] && x[1] == y[1] && x[2] != y[2]);
        vertical
            && [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].iter().any(|&(x, y)| {
                ((x[0] - u[0]).hypot(x[1] - u[1]) <= 1e-9 && (y[0] - v[0]).hypot(y[1] - v[1]) <= 1e-9)
                    || ((x[0] - v[0]).hypot(x[1] - v[1]) <= 1e-9 && (y[0] - u[0]).hypot(y[1] - u[1]) <= 1e-9)
            })
    };
    let mut out: Vec<crate::mesh::Triangle> = Vec::new();
    let mut ref_normal: Option<crate::mesh::Vec3> = None;
    for t in &mesh.triangles {
        if on(*t, a, b) || on(*t, b, c) {
            // the two wall quads over the arc facets a-b and b-c; their normal is the reference
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            ref_normal.get_or_insert(n);
            continue;
        }
        out.push(*t);
    }
    let ref_normal = ref_normal.expect("wall quads found");
    let at = |p: P2, h: f64| [p[0], p[1], h];
    let bot = [at(a, 0.0), at(b, 0.0), at(c, 0.0)];
    let top = [at(a, z), at(b, z), at(c, z)];
    let mut leaning_tris: Vec<crate::mesh::Triangle> =
        vec![[bot[0], bot[1], top[2]], [bot[1], bot[2], top[2]], [bot[0], top[2], top[1]], [bot[0], top[1], top[0]]];
    for t in &mut leaning_tris {
        let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if dot(normal, ref_normal) < 0.0 {
            t.swap(1, 2);
        }
    }
    out.extend(leaning_tris);
    crate::mesh::Mesh::new(out)
}

/// A concave (L-shaped) cut-out whose corners are all rounded is recognised: its re-entrant
/// sharp corner lies inside its own rounded loop, which is fine — the sharp cut plus the
/// fillet of its vertical edges is still valid there (codex finding on #132).
#[test]
fn a_concave_rounded_cut_out_is_recognised() {
    let corners = [[10.0, 10.0], [50.0, 10.0], [50.0, 20.0], [20.0, 20.0], [20.0, 40.0], [10.0, 40.0]];
    let ring = synth::rounded(&corners, &[2.0; 6], 32);
    let (plate, _) = found_profile(&plate_with_cutout(ring));
    assert_eq!(plate.cutouts.len(), 1);
    assert_eq!(plate.cutouts[0].corners, corners);
    assert_eq!(plate.cutouts[0].fillet_rs, vec![2.0; 6]);
}

/// Roadmap 8.4: a cut-out with only some corners rounded is recognised the same way — one
/// radius per corner, 0 for the sharp ones.
#[test]
fn a_cut_out_with_only_some_corners_rounded_is_recognised() {
    let corners = [[10.0, 10.0], [50.0, 10.0], [50.0, 20.0], [20.0, 20.0], [20.0, 40.0], [10.0, 40.0]];
    let radii = [2.0, 0.0, 3.0, 0.0, 2.0, 0.0];
    let ring = synth::rounded(&corners, &radii, 32);
    let (plate, _) = found_profile(&plate_with_cutout(ring));
    assert_eq!(plate.cutouts.len(), 1);
    assert_eq!(plate.cutouts[0].corners, corners);
    assert_eq!(plate.cutouts[0].fillet_rs, radii);
}

/// A rounded cut-out whose sharp corner lies inside ANOTHER opening is still no plate: the
/// sharp cut would merge with that opening and the fillet's edge would not exist (codex
/// finding on #132 — only the cut-out's own loop is excluded from the check).
#[test]
fn a_rounded_cut_out_whose_sharp_corner_lies_in_another_opening_is_no_plate() {
    let rounded = CutoutSpec {
        corners: vec![[15.0, 15.0], [35.0, 15.0], [35.0, 35.0], [15.0, 35.0]],
        arcs: Vec::new(),
        splines: Vec::new(),
        fillet_rs: vec![3.0; 4],
        ellipse: None,
    };
    let other = CutoutSpec {
        corners: vec![[5.0, 5.0], [15.5, 5.0], [15.5, 15.5], [5.0, 15.5]],
        arcs: vec![None; 4],
        splines: Vec::new(),
        fillet_rs: Vec::new(),
        ellipse: None,
    };
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]],
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![rounded, other],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&spec, 32, [0.0; 3]);
    let why = plate_reason(&mesh);
    assert!(why.contains("sharp corner lies outside the material"), "{why}");
    assert_eq!(found_layers(&mesh).bands[0].cutouts.len(), 2);
}

/// A leaning wall facet over a cut-out's corner round (three ring points at different heights)
/// is recognised: its plan's height is the chord's sagitta, which the wall-angle gate allows
/// because the cut-out's `fillet_rs` count towards the smallest round radius (codex finding on
/// #132).
#[test]
fn a_leaning_wall_facet_over_a_cut_out_round_is_recognised() {
    let ring = synth::rounded(&[[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]], &[3.0; 4], 32);
    let mesh = plate_with_cutout(ring.clone());
    let leaning = leaning_cutout_wall(&mesh, &ring, 6.0);
    let (plate, _) = found_profile(&leaning);
    assert_eq!(plate.cutouts.len(), 1);
    assert_eq!(plate.cutouts[0].fillet_rs, vec![3.0; 4]);
}

/// A near-circular elliptical cut-out (semi-axes 12 x 11.9 mm) stays one through cut-out after a
/// single-precision round trip: it is no round hole (its corners lie 0.05 mm off any circle) and
/// its two faces' rims pair as the same ellipse wall (codex finding on #143).
#[test]
fn a_near_circular_elliptical_cut_out_pairs_through_after_f32() {
    let ring = synth::faceted_ellipse(&EllipseSpec { centre: [40.0, 25.0], a: 12.0, b: 11.9, angle: 0.3 }, 64);
    let mesh = plate_with_cutout(ring);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (plate, _) = found_profile(&reread);
    assert_eq!(plate.cutouts.len(), 1, "one through cut-out, not two pocket mouths: {:?}", plate.outline_pockets);
    assert!(plate.cutouts[0].ellipse.is_some(), "{:?}", plate.cutouts[0]);
    assert!(plate.outline_pockets.is_empty(), "{:?}", plate.outline_pockets);
}

/// Roadmap 5.2: a cut-out with a spline side — a 20 x 20 square whose top side bulges out as an
/// arch — is recognised as a cut-out with a spline side on its third side, and the rebuilt
/// profile matches the mesh's volume.
#[test]
fn spline_sided_cut_out_is_recognised() {
    let corners: Vec<P2> = vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]];
    let arch = SplineSide {
        pts: vec![
            [30.0, 30.0],
            [27.5, 33.5],
            [25.0, 36.0],
            [22.5, 37.5],
            [20.0, 38.0],
            [17.5, 37.5],
            [15.0, 36.0],
            [12.5, 33.5],
            [10.0, 30.0],
        ],
    };
    let splines: Vec<Option<SplineSide>> = vec![None, None, Some(arch), None];
    let mesh = plate_with_cutout(synth::faceted_polygon(&corners, &[None; 4], &splines, 32));
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (plate, _) = found_profile(&reread);
    assert_eq!(plate.cutouts.len(), 1);
    let c: &CutoutSpec = &plate.cutouts[0];
    assert_eq!(c.corners, corners);
    assert!(c.splines.iter().enumerate().all(|(i, s)| i == 2 || s.is_none()), "only the third side is a spline: {:?}", c.splines);
    let spline = c.splines[2].as_ref().expect("the top side is a spline side");
    assert_eq!(spline.pts.first(), Some(&[30.0, 30.0]));
    assert_eq!(spline.pts.last(), Some(&[10.0, 30.0]));
    assert!((plate.volume() - reread.volume()).abs() / reread.volume() < 0.01, "{} vs {}", plate.volume(), reread.volume());
    // The cut-out's own sketch carries the spline, driven by cutout_1_spline_3_<k>_x/_y.
    let design = plate.to_design("cutout");
    let names: Vec<&str> = design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"cutout_1_spline_3_1_x") && names.contains(&"cutout_1_spline_3_1_y"), "{names:?}");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid json");
    let has_spline = json["features"]
        .as_array()
        .expect("features")
        .iter()
        .any(|f| f["type"] == "sketch" && f["sketch"]["curves"].as_array().is_some_and(|cs| cs.iter().any(|c| c["type"] == "spline")));
    assert!(has_spline, "a sketch with a spline curve");
}

/// Review guard: rounding an elliptical cut-out's semiaxes must not open it through an outer
/// wall — an ellipse centred at (9.998, 20) with semiaxes 9.996 and 5 in a 40 × 40 × 5 plate has
/// a valid 0.002 mm wall, so its first semiaxis is not rounded to 10 mm.
#[test]
fn a_rounded_elliptical_cut_out_keeps_its_wall_to_the_outline() {
    use crate::recognize::PlateSpec;
    let expected = PlateSpec {
        x: 40.0,
        y: 40.0,
        z: 5.0,
        holes: vec![],
        slots: vec![],
        bosses: vec![],
        side_bosses: vec![],
        pads: vec![],
        pockets: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![],
            arcs: vec![],
            splines: vec![],
            fillet_rs: vec![],
            ellipse: Some(EllipseSpec { centre: [9.998, 20.0], a: 9.996, b: 5.0, angle: 0.0 }),
        }],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::plate(&expected, 48, [0.0; 3]);
    let (profile, _) = found_profile(&mesh);
    let e = profile.cutouts[0].ellipse.expect("an elliptical cut-out");
    assert!((e.a - 9.996).abs() < 1e-3, "the semiaxis rounds to {}, opening the wall: {e:?}", e.a);
}
