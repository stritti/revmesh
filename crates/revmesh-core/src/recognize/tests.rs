use super::spec::{
    ArcSide, BossSpec, CutoutSpec, EllipseSpec, HoleSpec, OutlinePocketSpec, PadSpec, PlateSpec, PocketSpec, ProfileSpec, SlotSpec,
    SplineSide, TopEdgeFillet,
};
use super::{Axis, Recognition, classify, classify_components, combined_progress, recognize, recognize_with, recognize_with_budget};

use crate::design::{Design, dimensioned_sides, fmt_number};
use crate::mesh::Mesh;
use crate::mesh::tests::tetrahedron;
use crate::synth;

#[test]
fn axis_frames_only_allocate_requested_rotations() {
    let mesh = block(2.0, 3.0, 4.0, [0.0; 3]);
    let frames = super::AxisFrames::new(&mesh);

    assert!(std::ptr::eq(frames.get(Axis::Z), &raw const mesh));
    assert!(frames.x.get().is_none() && frames.y.get().is_none());
    let rotated = frames.get(Axis::X);
    assert_eq!(*rotated, Axis::X.rotate_mesh(&mesh));
    assert!(std::ptr::eq(frames.get(Axis::X), rotated));
    assert!(frames.y.get().is_none());
    assert_eq!(*frames.get(Axis::Y), Axis::Y.rotate_mesh(&mesh));
}

/// A straight-sided cut-out from its corners (counter-clockwise).
fn cutout(corners: &[[f64; 2]]) -> CutoutSpec {
    CutoutSpec { corners: corners.to_vec(), arcs: Vec::new(), splines: Vec::new(), fillet_rs: Vec::new(), ellipse: None }
}

/// A closed, outward-facing box from the origin to `(x, y, z)`, offset by `at`.
pub(crate) fn block(x: f64, y: f64, z: f64, at: [f64; 3]) -> Mesh {
    let p = |i: f64, j: f64, k: f64| [at[0] + i * x, at[1] + j * y, at[2] + k * z];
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

#[test]
fn translated_block_has_the_same_volume() {
    let translated = block(100.0, 100.0, 5.0, [1e9; 3]);
    assert!((translated.volume() - 50_000.0).abs() < 1e-6);
}

#[test]
fn recognition_preserves_small_bottom_offset() {
    let mesh = block(1000.0, 100.0, 5.0, [0.0, 0.0, 0.009]);
    let Recognition::Plate { offset, .. } = recognize(&mesh) else {
        panic!("expected plate");
    };
    assert!((offset[2] - 0.009).abs() < 1e-9);
}

#[test]
fn block_volume_is_positive() {
    assert!((block(2.0, 3.0, 4.0, [0.0; 3]).volume() - 24.0).abs() < 1e-9);
}

#[test]
fn recognises_block_on_origin() {
    let found = recognize(&block(60.0, 40.0, 6.0, [0.0; 3]));
    let plate = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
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
    assert_eq!(found, Recognition::Plate { plate, offset: [0.0; 3] });
}

#[test]
fn moves_offset_block_to_the_origin() {
    let plate = PlateSpec {
        x: 1.0,
        y: 1.0,
        z: 1.0,
        holes: vec![],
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
    assert_eq!(recognize(&block(1.0, 1.0, 1.0, [5.0, 0.0, 0.0])), Recognition::Plate { plate, offset: [5.0, 0.0, 0.0] });
}

#[test]
fn describes_plates() {
    let mut spec = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![3.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert_eq!(spec.describe(), "A 70 x 40 x 6 mm plate with 3 mm rounded corners");
    spec.holes = vec![HoleSpec { x: 1.0, y: 1.0, d: 1.0, head: None, blind: None }; 2];
    assert_eq!(spec.describe(), "A 70 x 40 x 6 mm plate with 2 holes and 3 mm rounded corners");
}

/// A slot is a sketch with its angle measured from the linked X axis (along X too, so that
/// any slot can be turned), and a cut through everything. Its middle is a point placed by
/// the position parameters, which may cross the origin.
#[test]
fn slots_become_sketches_and_cuts() {
    let slot = |x: f64, angle: f64| SlotSpec { x, y: 20.0, len: 16.0, w: 5.0, angle };
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![slot(15.0, 0.0), slot(40.0, 30.0)],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [-30.0, 0.0, 0.0]).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Slot1Sketch", "Slot1", "Slot2Sketch", "Slot2"]);
    assert_eq!(features[4]["operation"], "cut");
    assert_eq!(features[4]["extent"]["through_all"], true);
    let constraint = |f: usize, kind: &str| -> Vec<serde_json::Value> {
        features[f]["sketch"]["constraints"].as_array().expect("constraints").iter().filter(|c| c["type"] == kind).cloned().collect()
    };
    assert_eq!(constraint(3, "angle").len(), 1);
    assert_eq!(constraint(5, "angle").len(), 1);
    assert_eq!(features[5]["sketch"]["links"][0]["source"]["name"], "x");
    let model = |name: &serde_json::Value| -> String {
        json["params"].as_array().expect("params").iter().find(|p| &p["name"] == name).expect("param")["expr"]
            .as_str()
            .expect("expr")
            .to_owned()
    };
    // Slot 1 lies at X = -15, slot 2 at X = 10.
    let middle = |f: usize| features[f]["sketch"]["points"][8].clone();
    assert_eq!(middle(3)["exprs"]["x"], "slot_1_x");
    assert_eq!(middle(3)["pos"][0], -15.0);
    assert_eq!(middle(5)["exprs"]["y"], "slot_2_y");
    assert_eq!(constraint(3, "coincident").len(), 1);
    assert_eq!(model(&constraint(5, "angle")[0]["param"]), "slot_2_angle");
    assert!(json["params"].as_array().expect("params").iter().any(|p| p["name"] == "slot_2_angle" && p["expr"] == "30 deg"));
    assert!((spec.volume() - (60.0 * 40.0 - 2.0 * (16.0 * 5.0 + std::f64::consts::PI * 6.25)) * 6.0).abs() < 1e-9);
    assert_eq!(spec.describe(), "A 60 x 40 x 6 mm plate with 2 slots");
}

/// Cut-outs are one sketch and a cut through everything, after the outline's fillet (a
/// cut-out may lie in an inside corner's rounding) and before the holes.
#[test]
fn cut_outs_are_cut_after_the_fillet() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        cutouts: vec![cutout(&[[10.0, 10.0], [20.0, 10.0], [15.0, 20.0]])],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [5.0, 0.0, 0.0]).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "CutoutsSketch", "Cutouts"]);
    let sketch = &features[3]["sketch"];
    // Three sides plus the construction line along the sketch's X axis for the angle.
    assert_eq!(sketch["curves"].as_array().map(Vec::len), Some(4));
    // Points 1 and 2 are the X axis the angle is measured from; the cut-out's corners follow.
    assert_eq!(sketch["points"][3]["pos"], serde_json::json!([15.0, 10.0]));
    assert_eq!((features[4]["operation"].as_str(), &features[4]["extent"]["through_all"]), (Some("cut"), &serde_json::json!(true)));
    assert!((spec.volume() - (60.0 * 40.0 - 50.0) * 6.0).abs() < 1e-9);
    assert_eq!(spec.describe(), "A 60 x 40 x 6 mm plate with 1 cut-out");
    let ell = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None }],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![cutout(&[[15.8, 15.8], [16.2, 15.8], [16.0, 16.2]])],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![5.0; 6],

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&ell.to_design("").to_json()).expect("valid");
    let names: Vec<String> =
        json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str().map(String::from)).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Fillet1", "CutoutsSketch", "Cutouts", "Hole1"]);
}

/// Roadmap 5.1: every side of an outline and of a cut-out carries a `Length` constraint driven by
/// its own model parameter, which a user parameter `outline_<i>_len` / `cutout_<n>_<i>_len` drives
/// — the sketch re-dimensions in SolidCraft side by side, like the rectangle's `base_x`/`base_y`.
#[test]
fn outline_and_cutout_sides_are_dimensioned() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [30.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![cutout(&[[10.0, 10.0], [20.0, 10.0], [15.0, 20.0]])],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| {
        params.iter().find(|p| p["name"] == name).map(|p| (p["expr"].as_str().expect("expr"), p["model"].as_bool().expect("model")))
    };
    // One user parameter per driving side with the side's length. Sides group by line direction:
    // the horizontal sides 1 and 4 (60 and 30 mm) and the vertical sides 2 and 5 (15 and 40 mm)
    // each form a parallel group, so the longest of each (sides 1 and 5) is derived; the slanted
    // diagonal (side 3) drives the angle instead of a length — with the other lengths fixed, the
    // angle determines it, and driving both would over-constrain the sketch.
    let sides: [(usize, f64); 2] = [(1, 15.0), (3, 30.0)];
    for (i, len) in sides {
        let snapped = (len * 1e4).round() / 1e4;
        let (expr, model) = param(&format!("outline_{}_len", i + 1)).expect("user param");
        assert!(!model);
        assert_eq!(expr, format!("{} mm", fmt_number(snapped)));
    }
    assert!(
        param("outline_1_len").is_none() && param("outline_3_len").is_none() && param("outline_5_len").is_none(),
        "the longest side per parallel group and the angle side are derived"
    );
    let sketch = &json["features"][0]["sketch"];
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [1, 3], "one Length per driving side, none on the derived ones");
    // The four axis-aligned sides keep their horizontal/vertical constraints.
    assert_eq!(constraints.iter().filter(|c| c["type"] == "horizontal" || c["type"] == "vertical").count(), 4);
    for c in lengths.iter().enumerate() {
        let (_, i) = c;
        let length = &constraints.iter().find(|c| c["type"] == "length" && c["l"].as_u64() == Some(*i)).expect("length");
        let model = length["param"].as_str().expect("param");
        let (expr, is_model) = param(model).expect("model param");
        assert!(is_model);
        assert_eq!(expr, format!("outline_{}_len", i + 1));
    }
    // The cut-out's sides are dimensioned the same way, as `cutout_1_<i>_len`, except its angle
    // side (side 3, the longest slanted one), which carries `cutout_1_3_angle` instead.
    let cutouts = &json["features"].as_array().expect("features").iter().find(|f| f["name"] == "CutoutsSketch").expect("cutouts sketch");
    let cut_lengths: Vec<&serde_json::Value> =
        cutouts["sketch"]["constraints"].as_array().expect("constraints").iter().filter(|c| c["type"] == "length").collect();
    assert_eq!(cut_lengths.len(), 2);
    for (i, c) in cut_lengths.iter().enumerate() {
        let model = c["param"].as_str().expect("param");
        let (expr, _) = param(model).expect("model param");
        assert_eq!(expr, format!("cutout_1_{}_len", i + 1));
    }
    assert_eq!(param("cutout_1_1_len").map(|(e, _)| e), Some("10 mm"));
    assert!(param("cutout_1_3_len").is_none(), "the angle side's length is derived");
    // The shared cut-out sketch counts its linked axis the same way: l4, p4, p5 past its three
    // corners (codex finding on #72).
    assert_eq!(cutouts["sketch"]["counters"]["l"].as_u64(), Some(4), "the axis line l4 is counted: {cutouts}");
    assert_eq!(cutouts["sketch"]["counters"]["p"].as_u64(), Some(5), "the axis points p4, p5 are counted: {cutouts}");
    // Roadmap 5.1: the longest slanted side carries an `Angle` from the sketch's X axis, driven
    // by its own user parameter `outline_<i>_angle` (side 3 here, the only slanted side).
    let (expr, model) = param("outline_3_angle").expect("user angle param");
    assert!(!model);
    let deg: f64 = expr.strip_suffix(" deg").expect("deg").parse().expect("number");
    let want = (40.0_f64 - 15.0).atan2(30.0 - 60.0).to_degrees().rem_euclid(360.0);
    assert!((deg - want).abs() < 1e-9, "{deg} vs {want}");
    let angles: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "angle").collect();
    assert_eq!(angles.len(), 1, "one Angle per outline, on its longest slanted side");
    // The counters count the linked axis's IDs too (l6, p6, p7), so a later edit allocates fresh
    // IDs (codex finding on #72).
    assert_eq!(sketch["counters"]["l"].as_u64(), Some(6), "the axis line l6 is counted: {sketch}");
    assert_eq!(sketch["counters"]["p"].as_u64(), Some(7), "the axis points p6, p7 are counted: {sketch}");
    assert_eq!(angles[0]["b"].as_u64(), Some(2), "on side 3 (line index 2)");
    let (expr, is_model) = param(angles[0]["param"].as_str().expect("param")).expect("model param");
    assert!(is_model);
    assert_eq!(expr, "outline_3_angle");
    let value = angles[0]["value"].as_f64().expect("value");
    assert!((value - want.to_radians()).abs() < 1e-12, "the constraint's value is in radians");
    // The X axis is linked in as one construction line, as in the slot's sketch.
    let links = sketch["links"].as_array().expect("links");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["kind"], "project");
    assert_eq!(links[0]["source"]["type"], "sketch_axis");
    assert_eq!(links[0]["source"]["name"], "x");
    assert_eq!(sketch["curves"].as_array().expect("curves").iter().filter(|c| c["construction"] == true).count(), 1);
    // The cut-out's triangle gets its angle on its longest slanted side, as `cutout_1_3_angle`.
    let cut_angles: Vec<&serde_json::Value> =
        cutouts["sketch"]["constraints"].as_array().expect("constraints").iter().filter(|c| c["type"] == "angle").collect();
    assert_eq!(cut_angles.len(), 1);
    let (expr, _) = param(cut_angles[0]["param"].as_str().expect("param")).expect("model param");
    assert_eq!(expr, "cutout_1_3_angle");
}

/// In a fully axis-aligned outline the longest horizontal and vertical sides are derived through
/// loop closure, so they get no driving `Length` — driving them too would leave no solution when
/// one parameter changes (the L's `outline_1_len = outline_3_len + outline_5_len`).
#[test]
fn orthogonal_outline_skips_the_dependent_sides() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let has = |name: &str| params.iter().any(|p| p["name"] == name);
    // Sides 0 (60 mm horizontal) and 5 (40 mm vertical) are the longest per direction: derived.
    for i in [1, 2, 3, 4] {
        assert!(has(&format!("outline_{}_len", i + 1)), "outline_{}_len exists", i + 1);
    }
    assert!(!has("outline_1_len") && !has("outline_6_len"));
    let constraints = json["features"][0]["sketch"]["constraints"].as_array().expect("constraints");
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [1, 2, 3, 4], "one Length per driving side, none on the derived ones");
    // All six sides keep their horizontal/vertical constraints.
    assert_eq!(constraints.iter().filter(|c| c["type"] == "horizontal" || c["type"] == "vertical").count(), 6);
    // No side is slanted, so no angle parameter and no Angle constraint.
    assert!(!params.iter().any(|p| p["name"].as_str().is_some_and(|n| n.ends_with("_angle"))));
    assert_eq!(constraints.iter().filter(|c| c["type"] == "angle").count(), 0);
}

/// The longest slanted side of a polygon is the one that carries the `Angle` constraint; an
/// axis-aligned polygon has none. Parallel slanted sides share their angle, so only one of them
/// could drive it anyway.
#[test]
fn dimensioned_angle_picks_the_longest_slanted_side() {
    use crate::design::dimensioned_angle;
    assert_eq!(dimensioned_angle(&[[0.0, 0.0], [60.0, 0.0], [75.0, 30.0], [10.0, 30.0]]), Some(1));
    assert_eq!(dimensioned_angle(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]), None);
    // A triangle's three slanted sides are three directions; the longest drives the angle.
    assert_eq!(dimensioned_angle(&[[0.0, 0.0], [100.0, 0.0], [50.0, 0.1]]), Some(2), "the two long slanted sides tie; the last wins");
}

/// A slanted side pointing below the X axis keeps its own direction in [0, 360) degrees: the
/// `Angle` constraint turns the line as drawn, so collapsing the angle to [0, 180) would mirror
/// the side and change the part.
#[test]
fn slanted_side_below_the_x_axis_keeps_its_direction() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [40.0, 30.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None; 3],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let expr = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr").to_owned());
    // Side 3 ([40, 30] to [0, 0]) is the longest slanted side; its direction is 216.87 deg, not 36.87.
    let deg: f64 = expr("outline_3_angle").expect("angle param").strip_suffix(" deg").expect("deg").parse().expect("number");
    let want = (0.0_f64 - 30.0).atan2(0.0 - 40.0).to_degrees().rem_euclid(360.0);
    assert!((deg - want).abs() < 1e-9, "{deg} vs {want}");
    assert!(deg > 180.0, "the side points below the X axis: {deg}");
}

/// A parallelogram's two horizontal and two parallel slanted sides each form a group, so one
/// side per group is derived and only two of the four lengths drive.
#[test]
fn parallelogram_skips_one_side_per_parallel_group() {
    let corners = vec![[0.0, 0.0], [60.0, 0.0], [70.0, 30.0], [10.0, 30.0]];
    assert_eq!(dimensioned_sides(&corners), [true, true, false, false]);
}

/// With an angle side, a right triangle's legs with their horizontal and vertical constraints
/// already fix the diagonal's direction, so one leg's length is released too (see
/// [`dimensioned_sides_for_angle`]): the longer leg (the base, side 1) is derived through loop
/// closure and only the shorter leg drives — driving both legs plus the angle would
/// over-constrain the sketch. A triangle with a horizontal base but no right angle needs no
/// extra release: its other slanted side's direction stays free.
#[test]
fn dimensioned_sides_for_angle_releases_a_leg_of_a_right_triangle() {
    use crate::design::dimensioned_sides_for_angle;
    assert_eq!(dimensioned_sides_for_angle(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0]], 2), [false, true, false]);
    assert_eq!(dimensioned_sides_for_angle(&[[0.0, 0.0], [60.0, 0.0], [40.0, 30.0]], 2), [true, true, false]);
    // The pentagon of `outline_and_cutout_sides_are_dimensioned` stays as it is.
    assert_eq!(
        dimensioned_sides_for_angle(&[[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [30.0, 40.0], [0.0, 40.0]], 2),
        [false, true, false, true, false]
    );
}

/// A right-triangle outline or cut-out whose diagonal drives the `Angle` gets exactly `2n - 2 = 4`
/// driving constraints for its three free corners — horizontal and vertical on the legs, one
/// `Length` on the shorter leg, the `Angle` on the diagonal; the longer leg's (the base's) length
/// is derived, so bumping `outline_3_angle` by a degree in SolidCraft still has a solution.
#[test]
fn right_triangle_releases_a_leg_length_for_the_angle() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![cutout(&[[10.0, 10.0], [30.0, 10.0], [30.0, 20.0]])],
        arcs: vec![None; 3],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| {
        params.iter().find(|p| p["name"] == name).map(|p| (p["expr"].as_str().expect("expr"), p["model"].as_bool().expect("model")))
    };
    // The outline's base (side 1, 40 mm, the longer leg) and the diagonal (side 3, the angle
    // side) are derived; the vertical leg (side 2) drives.
    assert!(param("outline_1_len").is_none() && param("outline_3_len").is_none(), "the base's and the diagonal's lengths are derived");
    let (expr, model) = param("outline_2_len").expect("user param");
    assert!(!model);
    assert_eq!(expr, "30 mm");
    assert!(param("outline_3_angle").is_some(), "the diagonal carries the angle");
    let sketch = &json["features"][0]["sketch"];
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [1], "one Length, on the vertical leg (line index 1)");
    assert_eq!(constraints.iter().filter(|c| c["type"] == "horizontal" || c["type"] == "vertical").count(), 2);
    let angles: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "angle").collect();
    assert_eq!(angles.len(), 1);
    assert_eq!(angles[0]["b"].as_u64(), Some(2), "the Angle sits on the diagonal (line index 2)");
    // The right-triangle cut-out the same way: its base (side 1, 20 mm) is derived, its vertical
    // leg (side 2) drives, the diagonal carries `cutout_1_3_angle`.
    let cutouts = &json["features"].as_array().expect("features").iter().find(|f| f["name"] == "CutoutsSketch").expect("cutouts sketch");
    assert!(param("cutout_1_1_len").is_none() && param("cutout_1_3_len").is_none());
    assert_eq!(param("cutout_1_2_len").map(|(e, _)| e), Some("10 mm"));
    assert!(param("cutout_1_3_angle").is_some());
    let cut_constraints = cutouts["sketch"]["constraints"].as_array().expect("constraints");
    let cut_lengths: Vec<u64> = cut_constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    // In the cut-outs' shared sketch the X axis is curve 0, so the cut-out's side 2 is curve 2.
    assert_eq!(cut_lengths, [2], "one Length, on the cut-out's vertical leg (side 2)");
    assert_eq!(cut_constraints.iter().filter(|c| c["type"] == "angle").count(), 1);
}

/// A thin profile keeps its slanted lengths' precision (nanometres): a 0.1 mm high triangle's
/// slanted sides stay 50.0001 mm, so the dimensioned sketch does not collapse to zero area.
#[test]
fn thin_triangle_keeps_slanted_length_precision() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [100.0, 0.0], [50.0, 0.1]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let expr = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    assert_eq!(expr("outline_1_len"), Some("100 mm"));
    assert_eq!(expr("outline_2_len"), Some("50.0001 mm"), "the slanted side keeps its precision");
}

/// Roadmap 5.3: a pocket of any outline of straight sides (not just a rectangle) gets its own
/// sketch — every side a `Length` driven by `pocket_<n>_<i>_len` — and a cut from its face down
/// by `pocket_<n>_depth`, numbered after the rectangular pockets.
#[test]
fn outline_pockets_get_their_own_sketch_and_cut() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        arcs: vec![],
        splines: Vec::new(),
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![PocketSpec { x: 10.0, y: 10.0, w: 8.0, l: 8.0, depth: 2.0, bottom: false }],
        outline_pockets: vec![OutlinePocketSpec { corners: vec![[30.0, 10.0], [50.0, 10.0], [40.0, 25.0]], depth: 3.0, bottom: false }],
        bosses: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let expr = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    assert_eq!(expr("pocket_1_w"), Some("8 mm"), "the rectangular pocket is pocket_1");
    assert_eq!(expr("pocket_2_depth"), Some("3 mm"));
    // No parallel sides in a triangle: two sides drive a length; the longest slanted side
    // (side 3) drives the angle instead, its length is derived.
    assert_eq!(expr("pocket_2_1_len"), Some("20 mm"));
    assert_eq!(expr("pocket_2_2_len"), Some("18.027756 mm"));
    assert!(expr("pocket_2_3_len").is_none(), "the angle side's length is derived");
    assert!(expr("pocket_2_3_angle").is_some(), "the longest slanted side carries the angle");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Pocket1", "Pocket2Sketch", "Pocket2"]);
    let sketch = &features[4]["sketch"];
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [0, 1], "one Length per driving side of the triangular mouth");
    assert_eq!(constraints.iter().filter(|c| c["type"] == "angle").count(), 1, "one Angle on the longest slanted side");
    // Roadmap 8.1 review: the mouth's first corner is pinned on the base like a cut-out's, so
    // the pocket follows the base when it is moved or resized.
    let p1 = &sketch["points"][1];
    assert_eq!(p1["fixed"], serde_json::json!(true));
    assert_eq!(p1["exprs"]["x"], serde_json::json!("base_cx"), "centred across X");
    assert_eq!(p1["exprs"]["y"], serde_json::json!("base_cy - base_y / 2 + 10 mm"));
    assert_eq!(p1["pos"], serde_json::json!([30.0, 10.0]), "the drawn position is unchanged");
    let cut = &features[5];
    assert_eq!(cut["type"].as_str(), Some("extrude"));
    assert_eq!(cut["operation"].as_str(), Some("cut"));
    assert_eq!(cut["extent"]["distance"].as_str(), Some("pocket_2_depth"));
    assert_eq!(cut["extent"]["start_offset"].as_str(), Some("extrude_0 + extrude_len - pocket_2_depth"), "cut from the top face down");
}

/// Roadmap 5.2: an arc side of the outline becomes a sketch arc `a<n>` with a `Diameter`
/// constraint driven by its own model parameter, which the user parameter `arc_<i>_d` drives;
/// the arc's centre is a free sketch point (not fixed, placed by no parameter), so the solver
/// keeps it equidistant from the side's corners at the driving diameter; the straight sides
/// stay dimensioned lines (the arc side carries no `Length`).
#[test]
fn outline_arc_sides_become_sketch_arcs() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0, 40.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| {
        params.iter().find(|p| p["name"] == name).map(|p| (p["expr"].as_str().expect("expr"), p["model"].as_bool().expect("model")))
    };
    assert!(param("arc_3_cx").is_none() && param("arc_3_cy").is_none(), "no centre parameters: the centre is derived");
    let (expr, model) = param("arc_3_d").expect("the arc side's diameter user param");
    assert!(!model, "a user param, not a model param");
    assert_eq!(expr, "60 mm");
    let sketch = &json["features"][0]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let arc_curves: Vec<&serde_json::Value> = curves.iter().filter(|c| c["type"] == "arc").collect();
    assert_eq!(arc_curves.len(), 1, "one arc curve; the other three sides stay lines");
    assert_eq!(arc_curves[0]["id"].as_str().expect("id"), "a1");
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diams: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "diameter").collect();
    assert_eq!(diams.len(), 1, "one Diameter constraint, on the arc");
    assert_eq!(diams[0]["value"].as_f64().expect("value"), 60.0);
    let model = diams[0]["param"].as_str().expect("param");
    let (expr, is_model) = param(model).expect("model param");
    assert!(is_model);
    assert_eq!(expr, "arc_3_d");
    // Only the right side (side 2) keeps its Length: the bottom (side 1) is derived — the
    // semicircular arc side is tangent to both vertical sides, so their separation, the bottom's
    // length, is the arc's diameter, and driving both would over-constrain the sketch (the same
    // tie a stadium's straight sides have). The arc side and the left side carry no Length.
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [1]);
    for &l in &lengths {
        assert_eq!(curves[l as usize]["type"], "line", "a Length only on a line side");
    }
    // The arc's centre is a free sketch point at the fitted centre: the solver places it, no
    // parameter does.
    let points = sketch["points"].as_array().expect("points");
    let centre =
        points.iter().find(|p| p["pos"][0].as_f64() == Some(30.0) && p["pos"][1].as_f64() == Some(40.0)).expect("the arc's centre point");
    assert!(!centre["fixed"].as_bool().expect("fixed"), "the centre is free");
    assert!(centre["exprs"].is_null(), "no expressions place the centre");
    // The arc is semicircular and meets the two vertical sides tangentially: both junctions are
    // held with a `Tangent` constraint, like a slot's sides, so a diameter change re-solves.
    let tangents: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "tangent").collect();
    assert_eq!(tangents.len(), 2, "one Tangent per arc-line junction: {tangents:?}");
    // Roadmap 8.1 review: the arc side's chord looks axis-aligned but carries no `outline_3_len`,
    // so the base extents stay plain values that include the arc's bulge (70 mm, not 40 mm) —
    // never an expression on a side parameter that does not exist.
    assert_eq!(param("base_x").map(|(e, _)| e), Some("60 mm"));
    assert_eq!(param("base_y").map(|(e, _)| e), Some("70 mm"));
    assert!(param("outline_3_len").is_none(), "the arc side has no length parameter");
}

/// In a stadium — two arc sides joined by straight sides tangent to both (as long as the
/// centres are apart) — the straight sides do not drive, and the two arcs share one radius via
/// an `Equal` constraint with only the first driving its `Diameter` (codex finding on #68):
/// the tangents force both radii to half the sides' distance, so driving both diameters
/// independently would leave no solution when one `arc_<i>_d` changes. The centres are free
/// points, so the one driving `arc_<i>_d` change moves both arcs together and re-solves.
#[test]
fn stadium_straight_sides_do_not_drive_beside_arc_sides() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 10.0], [40.0, 10.0], [40.0, 30.0], [0.0, 30.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![
            None,
            Some(ArcSide { centre: [40.0, 20.0], r: 10.0, cw: false }),
            None,
            Some(ArcSide { centre: [0.0, 20.0], r: 10.0, cw: false }),
        ],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let names: Vec<&str> =
        params.iter().filter(|p| !p["model"].as_bool().expect("model")).map(|p| p["name"].as_str().expect("name")).collect();
    assert!(!names.iter().any(|n| n.starts_with("outline_") && n.ends_with("_len")), "no outline length drives: {names:?}");
    let arc_diams: Vec<&str> = names.iter().filter(|n| n.starts_with("arc_") && n.ends_with("_d")).copied().collect();
    assert_eq!(arc_diams, ["arc_4_d"], "only the first of the tied arc pair drives: {names:?}");
    assert!(
        !names.iter().any(|n| (n.contains("_cx") || n.contains("_cy")) && !n.starts_with("base_")),
        "no centre parameters but the base's: {names:?}"
    );
    // The base is the outline's true bounding box, the arcs' bulges included: 60 x 20, centred
    // at (20, 20) (roadmap 8.1).
    let base = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr").to_owned());
    assert_eq!(base("base_x").as_deref(), Some("60 mm"));
    assert_eq!(base("base_y").as_deref(), Some("20 mm"));
    assert_eq!(base("base_cx").as_deref(), Some("20 mm"));
    assert_eq!(base("base_cy").as_deref(), Some("20 mm"));
    // Both arc centres are free sketch points, placed by no parameter.
    let points = json["features"][0]["sketch"]["points"].as_array().expect("points");
    for pos in [[40.0, 20.0], [0.0, 20.0]] {
        let centre = points
            .iter()
            .find(|p| p["pos"][0].as_f64() == Some(pos[0]) && p["pos"][1].as_f64() == Some(pos[1]))
            .expect("the arc's centre point");
        assert!(!centre["fixed"].as_bool().expect("fixed"), "the centre is free");
        assert!(centre["exprs"].is_null(), "no expressions place the centre");
    }
    let expr = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr").to_owned());
    assert_eq!(expr("arc_4_d").as_deref(), Some("20 mm"));
    // The two straight sides carry no Length constraint at all.
    let sketch_constraints = json["features"][0]["sketch"]["constraints"].as_array().expect("constraints");
    let lengths = sketch_constraints.iter().filter(|c| c["type"] == "length").count();
    assert_eq!(lengths, 0, "no Length constraint on the stadium's straight sides");
    // Each arc is tangent to both straight sides: four Tangent constraints. The tied arcs share
    // one radius: one `Equal`, and only one `Diameter`, so changing the driving `arc_<i>_d`
    // moves both arcs and the straight sides apart, re-solving to first order.
    let tangents = sketch_constraints.iter().filter(|c| c["type"] == "tangent").count();
    assert_eq!(tangents, 4, "one Tangent per arc-line junction");
    let equals = sketch_constraints.iter().filter(|c| c["type"] == "equal").count();
    assert_eq!(equals, 1, "the two arcs share one radius");
    let diams = sketch_constraints.iter().filter(|c| c["type"] == "diameter").count();
    assert_eq!(diams, 1, "only the first of the tied arc pair drives its Diameter");
}

/// A pad is a box joined to the plate on its top face; a pocket a box cut from the top face
/// down, or from the bottom face up.
#[test]
fn pads_and_pockets_become_boxes() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![PadSpec { x: 15.0, y: 20.0, w: 10.0, l: 8.0, h: 3.0 }],
        pockets: vec![
            PocketSpec { x: 40.0, y: 10.0, w: 12.0, l: 6.0, depth: 2.0, bottom: false },
            PocketSpec { x: 40.0, y: 30.0, w: 12.0, l: 6.0, depth: 1.5, bottom: true },
        ],
        bosses: vec![],
        side_bosses: Vec::new(),
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let f = &json["features"];
    assert_eq!((f[3]["type"].as_str(), f[3]["operation"].as_str()), (Some("box"), Some("join")));
    assert_eq!(f[3]["corner"], serde_json::json!(["pad_1_x - pad_1_w / 2", "pad_1_y - pad_1_l / 2", "base_z0 + base_t"]));
    assert_eq!(f[4]["corner"][2], "base_z0 + base_t - pocket_1_depth");
    assert_eq!(f[5]["corner"][2], "base_z0");
    assert_eq!((f[5]["operation"].as_str(), f[5]["height"].as_str()), (Some("cut"), Some("pocket_2_depth")));
    assert!((spec.volume() - (60.0 * 40.0 * 6.0 + 240.0 - 144.0 - 108.0)).abs() < 1e-9);
    assert_eq!(spec.describe(), "A 60 x 40 x 6 mm plate with 1 pad and 2 pockets");
}

/// A boss is a cylinder joined to the plate, standing on the top face's expression.
#[test]
fn bosses_become_cylinders() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![BossSpec { x: 20.0, y: 15.0, d: 10.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }],
        side_bosses: Vec::new(),
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [5.0, 0.0, 2.0]).to_json()).expect("valid");
    let boss = &json["features"][3];
    assert_eq!(boss["type"], "cylinder");
    assert_eq!(boss["base"], serde_json::json!(["boss_1_x", "boss_1_y", "base_z0 + base_t"]));
    assert_eq!(
        (boss["radius"].as_str(), boss["height"].as_str(), boss["operation"].as_str()),
        (Some("boss_1_d / 2"), Some("boss_1_h"), Some("join"))
    );
    assert!(
        json["params"].as_array().expect("params").iter().any(|p| p["name"] == "boss_1_x" && p["expr"] == "base_cx - base_x / 2 + 20 mm")
    );
    assert!((spec.volume() - (60.0 * 40.0 * 6.0 + std::f64::consts::PI * 25.0 * 4.0)).abs() < 1e-9);
    assert_eq!(spec.describe(), "A 60 x 40 x 6 mm plate with 1 boss");
}

/// The volume SolidCraft measured for the golden design (docs/design-format.md).
#[test]
fn plate_volume_matches_solidcraft() {
    let spec = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 35.0, y: 20.0, d: 8.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![3.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert!((spec.volume() - 16_452.05).abs() < 0.01, "{}", spec.volume());
}

#[test]
fn describes_profiles() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![2.0; 6],

        ellipse: None,
    };
    assert_eq!(spec.describe(), "A 60 x 40 x 5 mm plate with a 6-sided outline, 1 hole and 2 mm rounded corners");
    let names = |d: &Design| -> Vec<String> {
        let json: serde_json::Value = serde_json::from_str(&d.to_json()).expect("valid");
        json["features"][3]["edge_names"].as_array().expect("names").iter().filter_map(|n| n.as_str().map(String::from)).collect()
    };
    let mut no_hole = spec.clone();
    no_hole.holes.clear();
    assert_eq!(names(&no_hole.to_design(""))[..2], ["F2:side:l1|F2:side:l6".to_owned(), "F2:side:l1|F2:side:l2".to_owned()]);
}

/// An L of 60 x 15 plus 15 x 25, minus a hole, with five convex corners and one concave.
#[test]
fn profile_volume_counts_inside_and_outside_corners() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![2.0; 6],

        ellipse: None,
    };
    let corner = (4.0 - std::f64::consts::PI) / 4.0 * 4.0;
    let expected = (60.0 * 15.0 + 15.0 * 25.0 - 5.0 * corner + corner - std::f64::consts::PI * 6.25) * 5.0;
    assert!((spec.volume() - expected).abs() < 1e-9, "{} vs {expected}", spec.volume());
}

/// A hole in the material an inside-corner rounding adds only exists once the fillet is
/// there, so the fillet comes first in the history.
#[test]
fn profile_fillet_comes_before_the_holes() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![HoleSpec { x: 16.0, y: 16.0, d: 0.4, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![5.0; 6],

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let types: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["type"].as_str()).collect();
    assert_eq!(types, ["sketch", "extrude", "move", "fillet", "hole"]);
}

#[test]
fn leaves_tetrahedron_alone() {
    assert!(matches!(recognize(&tetrahedron(10.0)), Recognition::Unrecognized { .. }));
}

/// A box is a prism along all three axes; Z is tried first, so it keeps mesh2cad's `base_*`
/// plate whatever way round it lies.
#[test]
fn box_long_in_x_stays_a_z_plate() {
    let found = recognize(&block(60.0, 10.0, 10.0, [0.0; 3]));
    let Recognition::Plate { plate, offset } = found else { panic!("not a plate: {found:?}") };
    assert_eq!((plate.x, plate.y, plate.z, offset), (60.0, 10.0, 10.0, [0.0; 3]));
}

/// A plate extruded along X (the mesh rotated by `(x, y, z) -> (y, z, x)`) is recognised as an
/// outline on the YZ plane: a profile with axis X, the rectangle's corners as its outline
/// (mesh2cad's extrusion module writes it so, not as a `base_*` plate), the hole's position
/// parameters named after the world axes Y and Z, and the design sketched on `YZ`, extruded
/// along +X and moved where the part is.
#[test]
fn x_extruded_plate_becomes_a_yz_profile() {
    let spec = PlateSpec {
        x: 40.0,
        y: 20.0,
        z: 60.0,
        holes: vec![HoleSpec { x: 10.0, y: 5.0, d: 6.0, head: None, blind: None }],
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

    let mesh = Axis::X.unrotate_mesh(&synth::plate(&spec, 32, [3.0, 7.0, 11.0]));
    let Recognition::Profile { profile, offset, axis } = recognize(&mesh) else { panic!("not recognised: {:?}", recognize(&mesh)) };
    assert_eq!(axis, Axis::X);
    // The profile's corner lies at the part's corner the rotation mapped to the origin's frame.
    assert_eq!(offset, [11.0, 3.0, 7.0]);
    assert_eq!(profile.corners, [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]);
    assert_eq!(profile.z, 60.0);
    assert_eq!(profile.holes, [HoleSpec { x: 10.0, y: 5.0, d: 6.0, head: None, blind: None }]);
    // The mesh's faceted hole differs from the true circle by the smoothing the report notes.
    assert!((profile.volume() - mesh.volume()).abs() / mesh.volume() < 1e-3);

    let json: serde_json::Value = serde_json::from_str(&profile.to_design_on("", offset, axis).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    assert_eq!(features[0]["plane"]["name"], "YZ");
    assert_eq!(features[1]["extent"]["direction"], "positive");
    assert_eq!(features[2]["translate"], serde_json::json!(["extrude_0", "base_cy - base_y / 2", "base_cz - base_z / 2"]));
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("extrude_len"), Some("60 mm"));
    assert_eq!(param("extrude_0"), Some("11 mm"));
    // The bounding box's base across the profile plane; the hole's positions anchor on it
    // (roadmap 8.1): its distance from the nearer side.
    // A rectangular outline's base extents are its driving sides' parameters (roadmap 8.1), so
    // resizing a side resizes the base, the move and the anchored positions with it.
    assert_eq!(param("base_y"), Some("outline_1_len"));
    assert_eq!(param("base_z"), Some("outline_2_len"));
    assert_eq!(param("base_cy"), Some("23 mm"));
    assert_eq!(param("base_cz"), Some("17 mm"));
    assert_eq!(param("hole_1_y"), Some("base_cy - base_y / 2 + 10 mm"));
    assert_eq!(param("hole_1_z"), Some("base_cz - base_z / 2 + 5 mm"));
    assert_eq!(param("hole_1_d"), Some("6 mm"));
    let hole = features.iter().find(|f| f["type"] == "hole").expect("a hole");
    assert_eq!(hole["direction"], serde_json::json!([-1.0, 0.0, 0.0]));
    assert_eq!(hole["at"], serde_json::json!(["extrude_0 + extrude_len", "hole_1_y", "hole_1_z"]));
    assert_eq!(hole["position"], serde_json::json!([71.0, 13.0, 12.0]));
}

/// A stack fixture rotated slightly about Z is still recognised on the world axes as a stack,
/// not as a slanted combination: the slanted-frame attempts run only after the world-axis
/// combined and stack attempts have failed (review finding on #183).
#[test]
fn a_slightly_rotated_stack_fixture_stays_a_world_axis_stack() {
    let steps = crate::stl::parse(include_bytes!("../../../../plugin/revmesh/tests/combined-steps.stl")).expect("parses");
    let rot = rotation([0.0, 0.0, 1.0], 0.2);
    let rotated = Mesh::new(steps.triangles.iter().map(|t| t.map(&rot)).collect());
    let found = recognize(&rotated);
    assert!(matches!(found, Recognition::Stack { .. }), "a rotated stack fixture must stay a world-axis stack: {found:?}");
}

/// A plate with a bottom-edge (or top-edge) round or chamfer lying along X must never become a
/// profile that silently drops the treatment — the treated face is the extrusion's far end only
/// along Z, so the X/Y attempt refuses the conversion (exact-or-nothing, roadmap 8.4; review
/// finding on the non-Z guard). The combined recogniser may still pick the part up with its own
/// edge treatment; what must not happen is a `Profile` without the band.
#[test]
fn an_edge_treatment_on_a_plate_along_x_is_never_dropped_into_a_profile() {
    for bottom in [false, true] {
        let mut spec = PlateSpec {
            x: 80.0,
            y: 50.0,
            z: 5.0,
            holes: vec![],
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
        let t = TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false };
        if bottom {
            spec.bottom_edge_fillet = Some(t);
        } else {
            spec.top_edge_fillet = Some(t);
        }
        let mesh = Axis::X.unrotate_mesh(&synth::plate(&spec, 32, [0.0; 3]));
        let found = recognize(&mesh);
        assert!(
            !matches!(found, Recognition::Profile { .. }),
            "a {}-edge plate along X must not convert to a profile dropping the treatment: {found:?}",
            if bottom { "bottom" } else { "top" }
        );
        if let Recognition::Unrecognized { reason } = &found {
            let needle = if bottom { "bottom edges" } else { "top edges" };
            assert!(reason.to_string().contains(needle), "{reason}");
        }
    }
}

/// A mesh above the rotation limit is not rotated for the X/Y attempts: a rotated attempt
/// holds a second mesh copy plus the face/wall indexes and can exceed the plugin's memory
/// budget, so an X-extruded plate that Z cannot read falls back instead of being recognised
/// along X.
#[test]
fn oversized_mesh_skips_rotated_attempts() {
    let spec = PlateSpec {
        x: 40.0,
        y: 20.0,
        z: 60.0,
        holes: vec![HoleSpec { x: 10.0, y: 5.0, d: 6.0, head: None, blind: None }],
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
    let mesh = Axis::X.unrotate_mesh(&synth::plate(&spec, 32, [3.0, 7.0, 11.0]));
    // Within the limit the rotated attempt runs and finds the YZ profile.
    let Recognition::Profile { axis, .. } = recognize_with(&mesh, usize::MAX, &mut crate::budget::Budget::unlimited()) else {
        panic!("not a profile")
    };
    assert_eq!(axis, Axis::X);
    // Above the limit only Z is tried, so the part is not recognised along X.
    let found = recognize_with(&mesh, 0, &mut crate::budget::Budget::unlimited());
    assert!(!matches!(found, Recognition::Profile { axis: Axis::X, .. }), "rotated attempt ran: {found:?}");
}

/// A profile extruded along Y is sketched on the XZ plane (whose sketch y is -Z), extruded along
/// +Y, and its hole's parameters are named `hole_1_x` and `hole_1_z` in world coordinates.
#[test]
fn y_extruded_profile_uses_the_xz_plane() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 25.0], [0.0, 25.0]],
        z: 50.0,
        holes: vec![HoleSpec { x: 5.0, y: 20.0, d: 4.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![2.0; 6],

        ellipse: None,
    };
    let mesh = Axis::Y.unrotate_mesh(&synth::profile(&spec, 32, [3.0, 7.0, 11.0]));
    let Recognition::Profile { profile, offset, axis } = recognize(&mesh) else { panic!("not recognised: {:?}", recognize(&mesh)) };
    assert_eq!(axis, Axis::Y);
    // The profile's corner lies at the part's (min x, min y, max z).
    assert_eq!(offset, [3.0, 11.0, -7.0]);
    assert_eq!(profile.corners, spec.corners);
    assert_eq!(profile.z, 50.0);
    assert_eq!(profile.holes, spec.holes);
    assert_eq!(profile.outline_fillet_rs, vec![2.0; 6]);

    let json: serde_json::Value = serde_json::from_str(&profile.to_design_on("", offset, axis).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    assert_eq!(features[0]["plane"]["name"], "XZ");
    assert_eq!(features[2]["translate"], serde_json::json!(["base_cx - base_x / 2", "extrude_0", "base_cz + base_z / 2"]));
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("extrude_0"), Some("11 mm"));
    // The base across the XZ plane; along Z the profile coordinate runs against the world axis,
    // so the hole's z is its distance from the low side measured the other way round (roadmap 8.1).
    assert_eq!(param("base_x"), Some("30 mm"));
    assert_eq!(param("base_z"), Some("25 mm"));
    assert_eq!(param("base_cx"), Some("18 mm"));
    assert_eq!(param("base_cz"), Some("-19.5 mm"));
    assert_eq!(param("hole_1_x"), Some("base_cx - base_x / 2 + 5 mm"));
    assert_eq!(param("hole_1_z"), Some("base_cz - base_z / 2 + 5 mm"));
    assert_eq!(param("outline_fillet_r"), Some("2 mm"));
    let hole = features.iter().find(|f| f["type"] == "hole").expect("a hole");
    assert_eq!(hole["direction"], serde_json::json!([0.0, -1.0, 0.0]));
    assert_eq!(hole["at"], serde_json::json!(["hole_1_x", "extrude_0 + extrude_len", "hole_1_z"]));
    assert_eq!(hole["position"], serde_json::json!([8.0, 61.0, -27.0]));
    // The fillet's edge picks are the corners' world points at mid-depth along Y.
    let fillet = features.iter().find(|f| f["type"] == "fillet").expect("a fillet");
    assert_eq!(fillet["edges"][0], serde_json::json!([3.0, 36.0, -7.0]));
    assert_eq!(fillet["edge_names"][0], "F2:side:l1|F2:side:l6");
}

/// Roadmap 6.4: corners rounded with different radii write one fillet feature per radius group
/// (`Fillet<g>` with the parameter `fillet_r_<g>` / `outline_fillet_r_<g>`, the group's corners'
/// edges in corner order); one shared radius keeps the plain `fillet_r` / `outline_fillet_r` and
/// `Fillet1` (see `plate_design_matches_golden_file`).
#[test]
fn mixed_corner_radii_write_one_fillet_per_radius_group() {
    use crate::i18n::Locale;
    let spec = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![2.0, 3.0, 5.0, 4.0],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert_eq!(spec.describe(), "A 70 x 40 x 6 mm plate with rounded corners with radii 2, 3, 5, 4 mm");
    assert_eq!(spec.describe_in(Locale::De), "Eine 70 x 40 x 6 mm Platte mit verrundeten Ecken mit Radien 2, 3, 5, 4 mm");
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("fillet_r"), None);
    for (g, r) in [(1, "2 mm"), (2, "3 mm"), (3, "5 mm"), (4, "4 mm")] {
        assert_eq!(param(&format!("fillet_r_{g}")), Some(r));
    }
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "fillet").collect();
    assert_eq!(fillets.len(), 4);
    assert_eq!(fillets[0]["name"], "Fillet1");
    assert_eq!(fillets[0]["radius"], "fillet_r_1");
    assert_eq!(fillets[0]["edges"], serde_json::json!([[0.0, 0.0, 3.0]]));
    assert_eq!(fillets[0]["edge_names"], serde_json::json!(["F2:side:l1|F2:side:l4"]));
    assert_eq!(fillets[2]["edges"], serde_json::json!([[70.0, 40.0, 3.0]]));
    assert_eq!(fillets[2]["edge_names"], serde_json::json!(["F2:side:l2|F2:side:l3"]));
    assert_eq!(fillets[3]["radius"], "fillet_r_4");

    let ell = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![2.0, 2.0, 3.0, 4.0, 4.0, 5.0],

        ellipse: None,
    };
    assert_eq!(ell.describe(), "A 60 x 40 x 5 mm plate with a 6-sided outline and rounded corners with radii 2, 3, 4, 5 mm");
    let json: serde_json::Value = serde_json::from_str(&ell.to_design("").to_json()).expect("valid");
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "fillet").collect();
    assert_eq!(fillets.len(), 4);
    assert_eq!(fillets[0]["edge_names"], serde_json::json!(["F2:side:l1|F2:side:l6", "F2:side:l1|F2:side:l2"]));
    assert_eq!(fillets[1]["edge_names"], serde_json::json!(["F2:side:l2|F2:side:l3"]));
    assert_eq!(fillets[2]["edge_names"], serde_json::json!(["F2:side:l3|F2:side:l4", "F2:side:l4|F2:side:l5"]));
    assert_eq!(fillets[3]["edge_names"], serde_json::json!(["F2:side:l5|F2:side:l6"]));
    assert_eq!(fillets[3]["radius"], "outline_fillet_r_4");
}

/// Roadmap 8.4: a sharp corner (radius 0) is no fillet group — three rounded of four corners
/// keep the plain `fillet_r` / `Fillet1` with only the rounded corners' edges, and the summary
/// lists no 0 mm radius; two radii among sharp corners write one feature per radius, skipping
/// the sharp corners' edges.
#[test]
fn sharp_corners_get_no_fillet_group() {
    let plate = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![3.0, 3.0, 0.0, 0.0],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert_eq!(plate.describe(), "A 70 x 40 x 6 mm plate with 3 mm rounded corners");
    let json: serde_json::Value = serde_json::from_str(&plate.to_design("").to_json()).expect("valid");
    let params: Vec<&str> = json["params"].as_array().expect("params").iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(params.contains(&"fillet_r"), "{params:?}");
    assert!(!params.iter().any(|p| p.starts_with("fillet_r_")), "{params:?}");
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "fillet").collect();
    assert_eq!(fillets.len(), 1);
    assert_eq!(fillets[0]["name"], "Fillet1");
    assert_eq!(fillets[0]["radius"], "fillet_r");
    assert_eq!(fillets[0]["edges"], serde_json::json!([[0.0, 0.0, 3.0], [70.0, 0.0, 3.0]]));
    assert_eq!(fillets[0]["edge_names"], serde_json::json!(["F2:side:l1|F2:side:l4", "F2:side:l1|F2:side:l2"]));

    let mixed = PlateSpec { outline_fillet_rs: vec![3.0, 0.0, 4.0, 0.0], ..plate.clone() };
    assert_eq!(mixed.describe(), "A 70 x 40 x 6 mm plate with rounded corners with radii 3, 4 mm");
    let json: serde_json::Value = serde_json::from_str(&mixed.to_design("").to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("fillet_r"), None);
    assert_eq!(param("fillet_r_1"), Some("3 mm"));
    assert_eq!(param("fillet_r_2"), Some("4 mm"));
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "fillet").collect();
    assert_eq!(fillets.len(), 2);
    assert_eq!(fillets[0]["edges"], serde_json::json!([[0.0, 0.0, 3.0]]));
    assert_eq!(fillets[0]["edge_names"], serde_json::json!(["F2:side:l1|F2:side:l4"]));
    assert_eq!(fillets[1]["radius"], "fillet_r_2");
    assert_eq!(fillets[1]["edges"], serde_json::json!([[70.0, 40.0, 3.0]]));
    assert_eq!(fillets[1]["edge_names"], serde_json::json!(["F2:side:l2|F2:side:l3"]));

    let ell = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![2.0, 0.0, 3.0, 0.0, 4.0, 0.0],
        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&ell.to_design("").to_json()).expect("valid");
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "fillet").collect();
    assert_eq!(fillets.len(), 3);
    assert_eq!(fillets[0]["radius"], "outline_fillet_r_1");
    assert_eq!(fillets[0]["edge_names"], serde_json::json!(["F2:side:l1|F2:side:l6"]));
    assert_eq!(fillets[1]["edge_names"], serde_json::json!(["F2:side:l2|F2:side:l3"]));
    assert_eq!(fillets[2]["edge_names"], serde_json::json!(["F2:side:l4|F2:side:l5"]));
}

/// Roadmap 8.4: a countersink running right through the plate is a through hole of the bore's
/// diameter with the countersink's kind — `hole_<n>_d`, `hole_<n>_csk_d`, `hole_<n>_csk_angle`.
#[test]
fn a_through_countersink_writes_a_countersink_hole() {
    use super::spec::HoleHead;
    let spec = PlateSpec {
        x: 60.0,
        y: 60.0,
        z: 3.0,
        holes: vec![HoleSpec {
            x: 30.0,
            y: 30.0,
            d: 4.0,
            head: Some(HoleHead::Countersink { d: 10.0, angle: 90.0, bottom: false }),
            blind: None,
        }],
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
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("hole_1_d"), Some("4 mm"));
    assert_eq!(param("hole_1_csk_d"), Some("10 mm"));
    assert_eq!(param("hole_1_csk_angle"), Some("90 deg"));
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1").expect("Hole1");
    assert_eq!(hole["type"], "hole");
    assert_eq!(hole["hole"], serde_json::json!({"type": "countersink", "cs_diameter": "hole_1_csk_d", "cs_angle": "hole_1_csk_angle"}));
    assert_eq!(hole["depth"], serde_json::Value::Null, "a through hole has no depth");
}

/// The design the spike opened in SolidCraft 0.62: a plate with a centred hole and rounded
/// corners. The golden file was opened in SolidCraft and rebuilt without errors or warnings
/// after changing `base_x` and `hole_1_d`.
#[test]
fn plate_design_matches_golden_file() {
    let spec = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 35.0, y: 20.0, d: 8.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![3.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let actual = spec.to_design("plate-with-hole").to_json_pretty();
    let golden = include_str!("../../tests/data/plate-with-hole.json");
    assert_eq!(actual.trim(), golden.trim(), "regenerate with `cargo run -p revmesh-core --example plate_design`");
}

/// Roadmap 6.5: a hole row at an angle that is not a profile axis is written as single holes,
/// because a pattern's direction is not an expression in SolidCraft — there is no
/// `hole_row_N_angle` parameter to drive it. A row along an axis stays a pattern.
#[test]
fn a_slanted_hole_row_is_written_as_single_holes() {
    let plate = |holes: Vec<HoleSpec>| PlateSpec {
        x: 80.0,
        y: 50.0,
        z: 6.0,
        holes,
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
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let slanted: Vec<HoleSpec> = (0..4)
        .map(|i| HoleSpec { x: 15.0 + 12.0 * f64::from(i) * cos, y: 25.0 + 12.0 * f64::from(i) * sin, d: 6.0, head: None, blind: None })
        .collect();
    let json: serde_json::Value = serde_json::from_str(&plate(slanted).to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Hole1", "Hole2", "Hole3", "Hole4"]);
    assert!(features.iter().all(|f| f["type"] != "pattern"), "no pattern feature");
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    assert!(!params.iter().any(|p| p["name"].as_str().is_some_and(|n| n.starts_with("hole_row"))), "no row params");
    for (i, n) in (1..=4).enumerate() {
        assert_eq!(param(&format!("hole_{n}_d")), Some("6 mm"));
        assert_eq!(features[3 + i]["diameter"], format!("hole_{n}_d"));
    }
    assert_eq!(param("hole_1_x"), Some("base_cx - base_x / 2 + 15 mm"));
    assert_eq!(param("hole_2_x"), Some("base_cx - base_x / 2 + 25.392 mm"));
    assert_eq!(param("hole_2_y"), Some("base_cy + base_y / 2 - 19 mm"));
    // A row along X stays a pattern.
    let aligned: Vec<HoleSpec> =
        (0..4).map(|i| HoleSpec { x: 15.0 + 12.0 * f64::from(i), y: 25.0, d: 6.0, head: None, blind: None }).collect();
    let json: serde_json::Value = serde_json::from_str(&plate(aligned).to_design("").to_json()).expect("valid");
    let names: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "HoleRow1", "HoleRow1Pattern"]);
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    assert_eq!(param("hole_row_1_pitch"), Some("12 mm"));
    assert_eq!(param("hole_row_1_n"), Some("4"));
}

/// A box rounded all over (mesh2cad's `edge_fillet_r`) is a plate whose one fillet rounds all
/// twelve edges of the extrude — the four vertical ones and the eight on the top and bottom
/// caps — before the holes are cut, as mesh2cad's `.edges().fillet()` does.
#[test]
fn rounded_box_fillets_all_twelve_edges_before_the_holes() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 30.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: Some(5.0),
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [2.0, 3.0, 1.0]).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let fillet = &features[3];
    assert_eq!(fillet["type"], "fillet");
    assert_eq!(features[4]["type"], "hole", "the hole is cut after the fillet");
    let names: Vec<&str> = fillet["edge_names"].as_array().expect("names").iter().filter_map(|n| n.as_str()).collect();
    assert_eq!(names.len(), 12);
    for name in ["F2:side:l1|F2:side:l4", "F2:side:l1|F2:side:l2", "F2:side:l2|F2:side:l3", "F2:side:l3|F2:side:l4"] {
        assert!(names.contains(&name), "{name}");
    }
    for i in 1..=4 {
        assert!(names.iter().any(|n| *n == format!("F2:side:l{i}|F2:top")), "l{i}|top");
        assert!(names.iter().any(|n| *n == format!("F2:side:l{i}|F2:start")), "l{i}|start");
    }
    assert_eq!(fillet["radius"], "edge_fillet_r");
    let edges = fillet["edges"].as_array().expect("edges");
    assert_eq!(edges[0], serde_json::json!([2.0, 3.0, 16.0]), "a vertical edge, mid-height");
    assert_eq!(edges[4], serde_json::json!([32.0, 3.0, 31.0]), "l1's middle on the top cap");
    assert_eq!(edges[5], serde_json::json!([32.0, 3.0, 1.0]), "l1's middle on the start cap");
    assert!(json["params"].as_array().expect("params").iter().any(|p| p["name"] == "edge_fillet_r" && p["expr"] == "5 mm"));
    let removed =
        4.0 * 25.0 * (1.0 - std::f64::consts::PI / 4.0) * (60.0 + 40.0 + 30.0 - 30.0) + 8.0 * 125.0 * (1.0 - std::f64::consts::PI / 6.0);
    let expected = 60.0 * 40.0 * 30.0 - removed - std::f64::consts::PI * 3.0 * 3.0 * 30.0;
    assert!((spec.volume() - expected).abs() < 1e-9, "{} vs {expected}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm plate with 1 hole and 5 mm rounded edges");
}

/// On a Y extrusion the XZ plane's sketch y is -Z: the slot's middle point and the bolt circle's
/// seed are placed by expressions in world parameters, and the second profile coordinate carries
/// a minus sign there, so a rebuild lands where the numeric picks say. (On X and Z both profile
/// signs are +1 and the expressions keep the plus.)
#[test]
fn y_extrusion_negates_the_second_profile_coordinate_in_expressions() {
    let holes = |cx: f64, cy: f64| {
        (0..4)
            .map(|k| {
                let a = std::f64::consts::FRAC_PI_2 * f64::from(k);
                HoleSpec { x: cx + 12.0 * a.cos(), y: cy + 12.0 * a.sin(), d: 4.0, head: None, blind: None }
            })
            .collect::<Vec<_>>()
    };
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]],
        z: 50.0,
        holes: holes(20.0, 15.0),
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![SlotSpec { x: 10.0, y: 8.0, len: 16.0, w: 5.0, angle: 30.0 }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let at = [3.0, 11.0, -7.0];
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_on("", at, Axis::Y).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    // The slot's middle point: sketch (u, v) = (slot_1_x, -slot_1_z), placed at [13, 15].
    let slot_sketch = features.iter().find(|f| f["name"] == "Slot1Sketch").expect("slot sketch");
    let p6 = &slot_sketch["sketch"]["points"][8];
    assert_eq!(p6["exprs"]["x"], "slot_1_x");
    assert_eq!(p6["exprs"]["y"], "-slot_1_z");
    assert_eq!(p6["pos"], serde_json::json!([13.0, 15.0]));
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("slot_1_x"), Some("base_cx - base_x / 2 + 10 mm"));
    assert_eq!(param("slot_1_z"), Some("base_cz + base_z / 2 - 8 mm"));
    // The bolt circle's seed: world (x, y, z) expressions, the z one with the minus sign.
    let seed = features.iter().find(|f| f["name"] == "HoleCircle1").expect("circle seed");
    assert_eq!(
        seed["at"],
        serde_json::json!([
            "hole_circle_1_cx + hole_circle_1_r * cos(hole_circle_1_angle)",
            "extrude_0 + extrude_len",
            "hole_circle_1_cz - hole_circle_1_r * sin(hole_circle_1_angle)"
        ])
    );
    assert_eq!(seed["position"], serde_json::json!([35.0, 61.0, -22.0]));
    // The bolt circle sits on the base's middle along both profile axes (roadmap 8.1).
    assert_eq!(param("hole_circle_1_cx"), Some("base_cx"));
    assert_eq!(param("hole_circle_1_cz"), Some("base_cz"));

    // On X both profile signs are +1: the same expressions keep the plus.
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_on("", [11.0, 3.0, 7.0], Axis::X).to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let seed = features.iter().find(|f| f["name"] == "HoleCircle1").expect("circle seed");
    assert_eq!(
        seed["at"],
        serde_json::json!([
            "extrude_0 + extrude_len",
            "hole_circle_1_cy + hole_circle_1_r * cos(hole_circle_1_angle)",
            "hole_circle_1_cz + hole_circle_1_r * sin(hole_circle_1_angle)"
        ])
    );
    let slot_sketch = features.iter().find(|f| f["name"] == "Slot1Sketch").expect("slot sketch");
    let p6 = &slot_sketch["sketch"]["points"][8];
    assert_eq!(p6["exprs"]["x"], "slot_1_y");
    assert_eq!(p6["exprs"]["y"], "slot_1_z");
}

/// A drafted boss is a cone narrowing by its angle; a chamfered one a cylinder and a chamfer of
/// its top edge, one distance for 45°, two otherwise (along the top first).
#[test]
fn drafted_and_chamfered_bosses_in_the_design() {
    use super::spec::BossChamfer;
    let boss = |x: f64| BossSpec { x, y: 20.0, d: 10.0, h: 6.0, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    let spec = PlateSpec {
        x: 80.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        bosses: vec![
            BossSpec { draft_deg: Some(5.0), ..boss(15.0) },
            BossSpec { chamfer: Some(BossChamfer { w: 1.0, h: 1.0 }), ..boss(40.0) },
            BossSpec { chamfer: Some(BossChamfer { w: 1.5, h: 0.5 }), ..boss(65.0) },
        ],
        side_bosses: Vec::new(),
        pads: vec![],
        pockets: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let named = |name: &str| features.iter().find(|f| f["name"] == name).expect(name).clone();
    assert_eq!(named("Boss1")["type"], "cone");
    assert_eq!(named("Boss1")["top_radius"], "boss_1_d / 2 - boss_1_h * tan(boss_1_draft_deg)");
    assert_eq!(named("Boss2Chamfer")["distance"], "boss_2_chamfer");
    assert_eq!(
        (named("Boss3Chamfer")["distance"].as_str(), named("Boss3Chamfer")["distance2"].as_str()),
        (Some("boss_3_chamfer_w"), Some("boss_3_chamfer_h"))
    );
    let params: Vec<&str> = json["params"].as_array().expect("params").iter().filter_map(|p| p["name"].as_str()).collect();
    for name in ["boss_1_draft_deg", "boss_2_chamfer", "boss_3_chamfer_h", "boss_3_chamfer_w"] {
        assert!(params.contains(&name), "{name}");
    }
    let r = 5.0_f64;
    let top = r - 6.0 * 5.0_f64.to_radians().tan();
    let cone = std::f64::consts::PI * 6.0 / 3.0 * (r * r + r * top + top * top);
    let cylinder = std::f64::consts::PI * 25.0 * 6.0;
    let cut = |w: f64, h: f64| 2.0 * std::f64::consts::PI * (r - w / 3.0) * w * h / 2.0;
    assert!((spec.volume() - (80.0 * 40.0 * 6.0 + cone + 2.0 * cylinder - cut(1.0, 1.0) - cut(1.5, 0.5))).abs() < 1e-9);
}

/// An arc side bulging past its endpoints' corner box counts towards the reported size: the
/// 60 x 40 rectangle with a radius-30 semicircular top is 60 x 70, and the stadium (corners
/// spanning 40 x 20, arc ends bulging 10 mm past each side) is 60 x 20 (codex finding on #68).
#[test]
fn arc_side_extrema_count_towards_the_reported_size() {
    let bulge = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0, 40.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert_eq!(bulge.size(), [60.0, 70.0], "the semicircle's top at y = 70 bounds the report");
    let stadium = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 10.0], [40.0, 10.0], [40.0, 30.0], [0.0, 30.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![
            None,
            Some(ArcSide { centre: [40.0, 20.0], r: 10.0, cw: false }),
            None,
            Some(ArcSide { centre: [0.0, 20.0], r: 10.0, cw: false }),
        ],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert_eq!(stadium.size(), [60.0, 20.0], "the arc ends' bulges to x = -10 and x = 50 bound the report");
}

/// A 330-degree arc closing onto its own chord is a valid two-corner outline, but its
/// arc-chord junctions are gentle, not tangent: no `Tangent` constraint may be emitted for
/// them (a chord is not tangent to its circle), or the sketch would have no solution (codex
/// finding on #68).
#[test]
fn chord_arc_junctions_get_no_tangent_constraint() {
    use std::f64::consts::PI;
    let r = 30.0;
    let (a, b) = ([r * (PI / 12.0).cos(), r * (PI / 12.0).sin()], [r * (PI / 12.0).cos(), -r * (PI / 12.0).sin()]);
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![a, b],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![Some(ArcSide { centre: [0.0, 0.0], r, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let constraints = json["features"][0]["sketch"]["constraints"].as_array().expect("constraints");
    let tangents = constraints.iter().filter(|c| c["type"] == "tangent").count();
    assert_eq!(tangents, 0, "the chord is not tangent to its arc's circle: no Tangent constraint");
}

/// Roadmap 5.2: a round outline is recognised as a profile of two corners with a semicircular
/// arc side either way, described as a round outline, and written as a sketch of two arc curves
/// about one shared centre point — one `arc_1_d` parameter driving the first arc's `Diameter`
/// (the second arc's radius is tied through the shared centre, so no second parameter and no
/// `Equal` constraint).
#[test]
fn a_round_outline_becomes_two_arcs_about_one_centre() {
    let r = 25.0;
    let centre = [25.0, 25.0];
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[centre[0] + r, centre[1]], [centre[0] - r, centre[1]]],
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![Some(ArcSide { centre, r, cw: false }), Some(ArcSide { centre, r, cw: false })],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert!(spec.is_round());
    assert_eq!(spec.describe(), "A 50 x 50 x 6 mm plate with a round outline");
    let mesh = synth::profile(&spec, 16, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let Recognition::Profile { profile, offset, .. } = recognize(&reread) else { panic!("a round profile") };
    assert_eq!(offset, [0.0; 3]);
    assert!(profile.is_round());
    assert!(profile.describe().contains("a round outline"), "{}", profile.describe());
    let json: serde_json::Value = serde_json::from_str(&profile.to_design("").to_json()).expect("valid");
    let sketch = &json["features"][0]["sketch"];
    let points = sketch["points"].as_array().expect("points");
    assert_eq!(points.len(), 4, "origin, the two corners and the one centre: {points:?}");
    let curves = sketch["curves"].as_array().expect("curves");
    assert_eq!(curves.len(), 2, "two arc curves: {curves:?}");
    assert!(curves.iter().all(|c| c["type"] == "arc"), "{curves:?}");
    let centres: Vec<usize> = curves.iter().map(|c| c["c"].as_u64().expect("centre") as usize).collect();
    assert_eq!(centres[0], centres[1], "both arcs about the shared centre point: {curves:?}");
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diameters: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "diameter").collect();
    assert_eq!(diameters.len(), 1, "one Diameter constraint: {constraints:?}");
    assert!(constraints.iter().all(|c| c["type"] != "equal"), "no redundant Equal: {constraints:?}");
    let params: Vec<&str> = json["params"].as_array().expect("params").iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(params.contains(&"arc_1_d") && params.contains(&"extrude_len"), "{params:?}");
    assert!(!params.contains(&"arc_2_d"), "one diameter parameter drives the circle: {params:?}");
}

/// Concentric arc sides with their own endpoints — a shield: semicircles of radius 5 and 10
/// about one centre, joined by two radial sides — are no full circle: both keep their own
/// `Diameter` parameter (`arc_2_d` and `arc_4_d`) and share only the centre point; an `Equal`
/// between them would wrongly tie their different radii (codex finding on #128).
#[test]
fn concentric_arc_sides_keep_their_own_diameters() {
    let centre = [0.0, 0.0];
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[-10.0, 0.0], [-5.0, 0.0], [5.0, 0.0], [10.0, 0.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, Some(ArcSide { centre, r: 5.0, cw: false }), None, Some(ArcSide { centre, r: 10.0, cw: false })],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert!(!spec.is_round());
    let mesh = synth::profile(&spec, 16, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let Recognition::Profile { profile, .. } = recognize(&reread) else { panic!("the shield is a profile") };
    let arcs = profile.arc_sides();
    let (Some(inner), Some(outer)) = (arcs[1], arcs[3]) else { panic!("two arc sides") };
    assert!(distance_ish(inner.centre, outer.centre) && (inner.r - 5.0).abs() < 1e-3 && (outer.r - 10.0).abs() < 1e-3);
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let sketch = &json["features"][0]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let arc_curves: Vec<&serde_json::Value> = curves.iter().filter(|c| c["type"] == "arc").collect();
    assert_eq!(arc_curves.len(), 2, "{curves:?}");
    assert_eq!(arc_curves[0]["c"], arc_curves[1]["c"], "both arcs share the one centre point: {curves:?}");
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diameters = constraints.iter().filter(|c| c["type"] == "diameter").count();
    assert_eq!(diameters, 2, "each concentric arc drives its own Diameter: {constraints:?}");
    assert!(constraints.iter().all(|c| c["type"] != "equal"), "no Equal ties the different radii: {constraints:?}");
    let params: Vec<&str> = json["params"].as_array().expect("params").iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(params.contains(&"arc_2_d") && params.contains(&"arc_4_d"), "{params:?}");
}

/// Whether two points are equal to a nanometre (the corners compared are the same entries).
fn distance_ish(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-9
}

/// A hole with a rounded bottom rim beneath a step carries a bottom-facing blind depth; it
/// must be drilled from the bottom face, like a bottom counterbore — the Round head's origin
/// must not be dropped (codex finding on #71). The rim fillet sits on the bore's bottom edge.
#[test]
fn a_bottom_rounded_hole_beneath_a_step_is_drilled_from_the_bottom() {
    use super::spec::{Blind, HoleHead};
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec {
            x: 30.0,
            y: 20.0,
            d: 6.0,
            head: Some(HoleHead::Round { r: 1.0, bottom: true }),
            blind: Some(Blind { depth: 3.0, bottom: true }),
        }],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let hole = features.iter().find(|f| f["type"] == "hole").expect("the hole");
    assert_eq!(hole["direction"], serde_json::json!([0.0, 0.0, 1.0]), "drilled from the bottom face, not the top");
    assert_eq!(hole["depth"].as_str().expect("depth"), "hole_1_depth", "blind to the step's level");
    let rim = features.iter().find(|f| f["name"] == "Hole1Rim").expect("the rim fillet");
    assert!(rim["edge_names"][0].as_str().expect("edge").contains(":start"), "the rim is on the bore's bottom edge: {rim}");
}

/// A counterbore opening on a step's level is drilled from that level — the pocket's start face,
/// one `pocket_<n>_depth` below the top — not from the plate's top face (roadmap 5.3).
#[test]
fn a_counterbore_opening_on_a_step_level_is_drilled_from_the_level() {
    use super::spec::{Blind, HoleHead};
    let step = |depth: f64| OutlinePocketSpec { corners: vec![[30.0, 0.0], [60.0, 0.0], [60.0, 40.0], [30.0, 40.0]], depth, bottom: false };
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 6.0,
        holes: vec![HoleSpec {
            x: 45.0,
            y: 20.0,
            d: 6.0,
            head: Some(HoleHead::Counterbore { d: 10.0, depth: 1.0, bottom: false }),
            blind: Some(Blind { depth: 3.0, bottom: true }),
        }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![step(3.0)],
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let hole = features.iter().find(|f| f["type"] == "hole").expect("the hole");
    assert_eq!(
        hole["at"],
        serde_json::json!(["hole_1_x", "hole_1_y", "extrude_0 + extrude_len - pocket_1_depth"]),
        "drilled from the step's level"
    );
    assert_eq!(hole["position"], serde_json::json!([45.0, 20.0, 3.0]));
    assert_eq!(hole["direction"], serde_json::json!([0.0, 0.0, -1.0]));
    assert_eq!(hole["depth"].as_str().expect("depth"), "hole_1_depth", "blind from the level down through the bottom");
    assert_eq!(hole["hole"]["type"], "counterbore");
    assert_eq!(hole["hole"]["cb_diameter"].as_str().expect("d"), "hole_1_cbore_d");
    assert_eq!(hole["hole"]["cb_depth"].as_str().expect("depth"), "hole_1_cbore_depth");
}

/// A headed hole just outside a step's region (within 0.01 mm of its edge, but outside the
/// recognition tolerance of 0.001 mm on a 60 mm part) opens on the plate's top face, not on the
/// step's level: the level match uses the recogniser's own tolerance (codex finding on #85).
#[test]
fn a_headed_hole_beside_a_step_edge_is_drilled_from_the_top_face() {
    use super::spec::HoleHead;
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 6.0,
        holes: vec![HoleSpec {
            x: 29.999,
            y: 20.0,
            d: 6.0,
            head: Some(HoleHead::Counterbore { d: 10.0, depth: 1.0, bottom: false }),
            blind: None,
        }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![OutlinePocketSpec {
            corners: vec![[30.0, 0.0], [60.0, 0.0], [60.0, 40.0], [30.0, 40.0]],
            depth: 3.0,
            bottom: false,
        }],
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let hole = features.iter().find(|f| f["type"] == "hole").expect("the hole");
    assert_eq!(
        hole["at"][2].as_str().expect("face"),
        "extrude_0 + extrude_len",
        "drilled from the top face, the hole lies outside the step's region: {hole}"
    );
    assert_eq!(hole["position"], serde_json::json!([29.999, 20.0, 6.0]));
}

/// A rounded rim on a step's level: the hole is drilled from the level, and the rim's fillet
/// sits on the pocket's start edge, so it is written only after that pocket exists (5.3).
#[test]
fn a_rounded_rim_on_a_step_level_fillets_the_pockets_start_edge() {
    use super::spec::{Blind, HoleHead};
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 6.0,
        holes: vec![HoleSpec {
            x: 45.0,
            y: 20.0,
            d: 6.0,
            head: Some(HoleHead::Round { r: 1.0, bottom: false }),
            blind: Some(Blind { depth: 3.0, bottom: true }),
        }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![OutlinePocketSpec {
            corners: vec![[30.0, 0.0], [60.0, 0.0], [60.0, 40.0], [30.0, 40.0]],
            depth: 3.0,
            bottom: false,
        }],
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(
        names,
        ["Sketch1", "Extrude1", "Move1", "Hole1", "Pocket1Sketch", "Pocket1", "Hole1Rim"],
        "the rim after its pocket: {names:?}"
    );
    let hole = features.iter().find(|f| f["type"] == "hole").expect("the hole");
    assert_eq!(hole["at"][2].as_str().expect("face"), "extrude_0 + extrude_len - pocket_1_depth", "drilled from the step's level");
    let rim = features.iter().find(|f| f["name"] == "Hole1Rim").expect("the rim fillet");
    assert_eq!(rim["edge_names"][0], "F6:start|F4:bore:side:0", "the pocket's start edge and the bore: {rim}");
    assert_eq!(rim["edges"][0], serde_json::json!([48.0, 20.0, 3.0]));
    assert_eq!(rim["radius"].as_str().expect("r"), "hole_1_rim_r");
}

/// Roadmap 5.2, cut-outs: a cut-out with an arc side gets its own sketch `Cutout<n>Sketch` and a
/// cut through everything `Cutout<n>` (not the shared `CutoutsSketch`), the arc side drawn as an
/// `arc` curve whose `Diameter` is driven by `cutout_<n>_arc_<i>_d`, its centre a free sketch
/// point — exactly as an outline's arc side, with `cutout_<n>_<i>_len` on the driving straight
/// sides and `Tangent` at the arc's tangent junctions.
#[test]
fn arc_sided_cut_out_gets_its_own_arc_sketch() {
    // A 20 x 20 square whose top side bulges out as a radius-10 semicircle about [20, 30].
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
            arcs: vec![None, None, Some(ArcSide { centre: [20.0, 30.0], r: 10.0, cw: false }), None],
            splines: Vec::new(),
            fillet_rs: Vec::new(),

            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Cutout1Sketch", "Cutout1"], "one sketch and cut per arc-sided cut-out");
    let sketch = &features[3]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let arc_curves: Vec<&serde_json::Value> = curves.iter().filter(|c| c["type"] == "arc").collect();
    assert_eq!(arc_curves.len(), 1, "the arc side is one arc curve: {curves:?}");
    assert_eq!(arc_curves[0]["id"].as_str().expect("id"), "a1");
    assert_eq!(curves.iter().filter(|c| c["type"] == "line").count(), 3);
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diams: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "diameter").collect();
    assert_eq!(diams.len(), 1, "one Diameter, on the arc");
    assert_eq!(diams[0]["value"].as_f64().expect("value"), 20.0);
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| {
        params.iter().find(|p| p["name"] == name).map(|p| (p["expr"].as_str().expect("expr"), p["model"].as_bool().expect("model")))
    };
    let model = diams[0]["param"].as_str().expect("param");
    let (expr, is_model) = param(model).expect("the diameter's model param");
    assert!(is_model);
    assert_eq!(expr, "cutout_1_arc_3_d");
    let (expr, user) = param("cutout_1_arc_3_d").expect("the arc's user param");
    assert!(!user);
    assert_eq!(expr, "20 mm");
    // The right side (side 2) keeps its Length; the bottom (side 1) is derived: the arc is
    // tangent to both vertical sides, so their separation — the bottom's length — is the arc's
    // diameter, and driving both would leave no solution when one parameter changes (the same
    // tie a stadium's straight sides have). The left side (side 4) is derived through the
    // vertical closure, the arc side drives its Diameter instead of a Length.
    assert!(param("cutout_1_1_len").is_none(), "the side opposite the tangent-tangent arc is derived");
    assert_eq!(param("cutout_1_2_len").map(|(e, _)| e), Some("20 mm"));
    assert!(param("cutout_1_3_len").is_none(), "the arc side carries no Length");
    assert!(param("cutout_1_4_len").is_none(), "the longest vertical side is derived");
    assert!(param("cutout_1_1_angle").is_none(), "an arc-sided cut-out carries no angle, as the outline's");
    let lengths: Vec<u64> = constraints.iter().filter(|c| c["type"] == "length").filter_map(|c| c["l"].as_u64()).collect();
    assert_eq!(lengths, [1]);
    // The semicircle meets both vertical sides tangentially: one Tangent per junction.
    assert_eq!(constraints.iter().filter(|c| c["type"] == "tangent").count(), 2);
    // The arc's centre is a free sketch point at the fitted centre.
    let centre = sketch["points"]
        .as_array()
        .expect("points")
        .iter()
        .find(|p| p["pos"] == serde_json::json!([20.0, 30.0]))
        .expect("the centre point");
    assert!(!centre["fixed"].as_bool().expect("fixed"));
    assert!(centre["exprs"].is_null());
    let cut = &features[4];
    assert_eq!((cut["operation"].as_str(), &cut["extent"]["through_all"]), (Some("cut"), &serde_json::json!(true)));
    // The volume counts the arc's circular segment beyond its chord (a semicircle: theta = pi).
    let segment = 0.5 * 10.0 * 10.0 * (std::f64::consts::PI - std::f64::consts::PI.sin());
    assert!((spec.volume() - (60.0 * 40.0 - (400.0 + segment)) * 5.0).abs() < 1e-9, "{}", spec.volume());
}

/// When one cut-out has an arc side, every cut-out gets its own sketch and cut — the
/// straight-sided one dimensioned as before, just in `Cutout<n>Sketch` instead of the shared
/// `CutoutsSketch`.
#[test]
fn a_straight_cut_out_beside_an_arc_sided_one_gets_its_own_sketch() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![
            cutout(&[[10.0, 10.0], [20.0, 10.0], [15.0, 20.0]]),
            CutoutSpec {
                corners: vec![[30.0, 10.0], [50.0, 10.0], [50.0, 30.0], [30.0, 30.0]],
                arcs: vec![None, None, Some(ArcSide { centre: [40.0, 30.0], r: 10.0, cw: false }), None],
                splines: Vec::new(),
                fillet_rs: Vec::new(),

                ellipse: None,
            },
        ],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Cutout1Sketch", "Cutout1", "Cutout2Sketch", "Cutout2"]);
    assert!(features.iter().all(|f| f["name"] != "CutoutsSketch"), "no shared cut-outs sketch: {names:?}");
    let params = json["params"].as_array().expect("params");
    let has = |name: &str| params.iter().any(|p| p["name"] == name);
    assert!(has("cutout_1_1_len") && has("cutout_1_2_len"), "the triangle's driving sides");
    assert!(has("cutout_1_3_angle"), "the triangle's angle side keeps its angle in its own sketch");
    assert!(has("cutout_2_2_len") && has("cutout_2_arc_3_d"), "the vertical side and the arc's diameter drive");
    assert!(
        !has("cutout_2_1_len") && !has("cutout_2_3_len") && !has("cutout_2_4_len"),
        "the bottom is derived (the arc's diameter), the arc side and the left side carry none"
    );
    let triangle = &features[3]["sketch"];
    assert_eq!(triangle["curves"].as_array().expect("curves").iter().filter(|c| c["type"] == "arc").count(), 0);
    assert_eq!(triangle["constraints"].as_array().expect("constraints").iter().filter(|c| c["type"] == "angle").count(), 1);
    let arc_cutout = &features[5]["sketch"];
    assert_eq!(arc_cutout["curves"].as_array().expect("curves").iter().filter(|c| c["type"] == "arc").count(), 1);
}

/// Roadmap 5.2: a D-shaped cut-out — two corners and the arc closing it — gets its own sketch
/// with one `arc` curve and the chord as a line; the arc's `Diameter` is driven by
/// `cutout_1_arc_2_d` (the chord is not tangent to the arc, so no `Tangent` constraint).
#[test]
fn a_d_shaped_cut_out_becomes_one_arc_and_a_chord() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[38.0, 25.0], [42.0, 25.0]],
            arcs: vec![None, Some(ArcSide { centre: [40.0, 25.0], r: 2.0, cw: false })],
            splines: Vec::new(),
            fillet_rs: Vec::new(),

            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Cutout1Sketch", "Cutout1"], "{names:?}");
    let sketch = &features[3]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    assert_eq!(curves.len(), 2, "one arc and the chord: {curves:?}");
    assert_eq!(curves.iter().filter(|c| c["type"] == "arc").count(), 1);
    assert_eq!(curves.iter().filter(|c| c["type"] == "line").count(), 1);
    let constraints = sketch["constraints"].as_array().expect("constraints");
    assert_eq!(constraints.iter().filter(|c| c["type"] == "diameter").count(), 1, "{constraints:?}");
    assert_eq!(constraints.iter().filter(|c| c["type"] == "tangent").count(), 0, "the chord is not tangent: {constraints:?}");
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "cutout_1_arc_2_d"), "the arc side's diameter drives");
    // The volume counts the semicircle (theta = pi): half a disk of radius 2.
    let segment = 0.5 * 2.0 * 2.0 * std::f64::consts::PI;
    assert!((spec.volume() - (60.0 * 40.0 - segment) * 5.0).abs() < 1e-9, "{}", spec.volume());
}

/// Roadmap 5.2: a concave arc side (a notch) is emitted as an `arc` curve running from the
/// side's far corner back to its near one — the sketch's arcs are counter-clockwise, so the
/// clockwise sweep from corner i to corner i+1 is the counter-clockwise arc between them the
/// other way round. Its `Diameter` drives as usual (`arc_<i>_d`), and the volume subtracts the
/// arc's segment from the chord polygon.
#[test]
fn a_concave_arc_side_is_emitted_with_swapped_endpoints() {
    // A 60 x 40 plate with a radius-5 semicircular notch in its top edge, from [50, 40] to
    // [40, 40] about [45, 40].
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [50.0, 40.0], [40.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, None, Some(ArcSide { centre: [45.0, 40.0], r: 5.0, cw: true }), None, None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let sketch = &json["features"][0]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let arc = curves.iter().find(|c| c["type"] == "arc").expect("one arc curve");
    // Side 3 runs from corner 3 (point p4) to corner 4 (point p5) in the loop; a concave side's
    // curve runs the other way round.
    assert_eq!(arc["a"].as_u64(), Some(5), "{arc}");
    assert_eq!(arc["b"].as_u64(), Some(4), "{arc}");
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diams: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "diameter").collect();
    assert_eq!(diams.len(), 1, "one Diameter, on the arc");
    assert_eq!(diams[0]["value"].as_f64().expect("value"), 10.0);
    let params = json["params"].as_array().expect("params");
    let model = diams[0]["param"].as_str().expect("param");
    let p = params.iter().find(|p| p["name"] == model).expect("the model param");
    assert_eq!(p["expr"].as_str().expect("expr"), "arc_4_d");
    assert!(params.iter().any(|p| p["name"] == "arc_4_d" && p["expr"].as_str() == Some("10 mm")), "the user param");
    // The volume subtracts the semicircular segment (theta = pi) from the chord rectangle.
    let segment = 0.5 * 5.0 * 5.0 * std::f64::consts::PI;
    assert!((spec.volume() - (60.0 * 40.0 - segment) * 5.0).abs() < 1e-9, "{}", spec.volume());
}

/// A concave arc side in a cut-out is emitted swapped the same way, its `Diameter` driven by
/// `cutout_<n>_arc_<i>_d`.
#[test]
fn a_concave_arc_side_in_a_cut_out_is_emitted_swapped() {
    // A 20 x 20 square whose top side is an arc about [20, 40] bulging down into the opening.
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
            arcs: vec![None, None, Some(ArcSide { centre: [20.0, 40.0], r: (200.0_f64).sqrt(), cw: true }), None],
            splines: Vec::new(),
            fillet_rs: Vec::new(),

            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let sketch = &features[3]["sketch"]; // Cutout1Sketch
    let curves = sketch["curves"].as_array().expect("curves");
    let arc = curves.iter().find(|c| c["type"] == "arc").expect("one arc curve");
    // Side 3 runs from p3 to p4 in the loop; the concave side's curve runs from p4 back to p3.
    assert_eq!(arc["a"].as_u64(), Some(4), "{arc}");
    assert_eq!(arc["b"].as_u64(), Some(3), "{arc}");
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let diams: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "diameter").collect();
    assert_eq!(diams.len(), 1);
    let params = json["params"].as_array().expect("params");
    let model = diams[0]["param"].as_str().expect("param");
    let p = params.iter().find(|p| p["name"] == model).expect("the model param");
    assert_eq!(p["expr"].as_str().expect("expr"), "cutout_1_arc_3_d");
    // The volume subtracts the arc's 90 deg segment from the square.
    let theta = std::f64::consts::FRAC_PI_2;
    let r = (200.0_f64).sqrt();
    let segment = 0.5 * r * r * (theta - theta.sin());
    assert!((spec.volume() - (60.0 * 40.0 - (400.0 - segment)) * 5.0).abs() < 1e-9, "{}", spec.volume());
}

/// Roadmap 5.2: a cut-out whose every corner is rounded is cut sharp and then filleted on its
/// vertical edges — `Cutout1Fillet` after `Cutout1`, naming `F5:side:l<i>|F5:side:l<i+1>` per
/// corner, the radius driven by `cutout_1_fillet_r`.
#[test]
fn a_rounded_corner_cut_out_is_cut_sharp_then_filleted() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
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
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Cutout1Sketch", "Cutout1", "Cutout1Fillet"], "{names:?}");
    let fillet = &features[5];
    assert_eq!(fillet["type"], "fillet");
    assert_eq!(fillet["radius"], "cutout_1_fillet_r");
    assert_eq!(
        fillet["edge_names"],
        serde_json::json!(["F5:side:l1|F5:side:l4", "F5:side:l1|F5:side:l2", "F5:side:l2|F5:side:l3", "F5:side:l3|F5:side:l4"])
    );
    assert_eq!(fillet["edges"].as_array().expect("edges").len(), 4, "one pick point per corner edge");
    let params = json["params"].as_array().expect("params");
    let r = params.iter().find(|p| p["name"] == "cutout_1_fillet_r").expect("the fillet radius param");
    assert_eq!(r["expr"], "3 mm");
    // The volume counts the four rounds out of the opening.
    let loss = 3.0_f64 * 3.0 * (1.0 - std::f64::consts::PI / 4.0);
    assert!((spec.volume() - (60.0 * 40.0 - (400.0 - 4.0 * loss)) * 5.0).abs() < 1e-9, "{}", spec.volume());
}

/// Roadmap 3.10: a side boss writes a `cylinder` joined to the plate, its base on the wall's
/// `base_*` expression, its axis the wall's outward normal, its position across the wall as
/// `boss_<n>_*` parameters in world coordinates (numbered after the top bosses).
#[test]
fn side_boss_writes_a_cylinder_on_the_wall() {
    use crate::recognize::{SideBossSpec, Wall};
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![BossSpec { x: 15.0, y: 30.0, d: 8.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }],
        side_bosses: vec![SideBossSpec { wall: Wall::PosX, at: [20.0, 3.0], d: 5.0, h: 5.0 }],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert_eq!(spec.describe(), "A 60 x 40 x 6 mm plate with 2 bosses");
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("boss_2_d"), Some("5 mm"));
    assert_eq!(param("boss_2_h"), Some("5 mm"));
    assert_eq!(param("boss_2_y"), Some("base_cy"));
    assert_eq!(param("boss_2_z"), Some("base_z0 + base_t / 2"));
    let bosses: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cylinder").collect();
    assert_eq!(bosses.len(), 2);
    let side = bosses.iter().find(|f| f["name"] == "Boss2").expect("the side boss");
    assert_eq!(side["base"], serde_json::json!(["base_cx + base_x / 2", "boss_2_y", "boss_2_z"]));
    assert_eq!(side["axis"], serde_json::json!([1.0, 0.0, 0.0]));
    assert_eq!(side["radius"], "boss_2_d / 2");
    assert_eq!(side["height"], "boss_2_h");
    assert_eq!(side["operation"], "join");
    // The top boss keeps the plain cylinder on the top face.
    let top = bosses.iter().find(|f| f["name"] == "Boss1").expect("the top boss");
    assert_eq!(top["axis"], serde_json::json!([0.0, 0.0, 1.0]));
    assert_eq!(top["base"], serde_json::json!(["boss_1_x", "boss_1_y", "base_z0 + base_t"]));
}

/// A proper rotation about `axis` by `angle` (Rodrigues' formula), as a map on points.
fn rotation(axis: [f64; 3], angle: f64) -> impl Fn([f64; 3]) -> [f64; 3] {
    use crate::mesh::{cross, dot};
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let k = [axis[0] / len, axis[1] / len, axis[2] / len];
    let (s, c) = angle.sin_cos();
    move |p: [f64; 3]| {
        let d = dot(p, k);
        let cr = cross(k, p);
        [
            p[0] * c + cr[0] * s + k[0] * d * (1.0 - c),
            p[1] * c + cr[1] * s + k[1] * d * (1.0 - c),
            p[2] * c + cr[2] * s + k[2] * d * (1.0 - c),
        ]
    }
}

/// The mesh with every corner mapped through `f`.
fn mapped(mesh: &Mesh, f: &dyn Fn([f64; 3]) -> [f64; 3]) -> Mesh {
    Mesh::new(mesh.triangles.iter().map(|t| t.map(f)).collect())
}

/// The plate `spec` used by the slanted tests: 60 x 40 x 6 with one round hole.
pub(crate) fn slanted_plate_spec() -> PlateSpec {
    PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    }
}

/// What a part lying askew was read as, laid straight.
fn laid_straight(found: &Recognition) -> &Recognition {
    let Recognition::Turned { inner, .. } = found else { panic!("not askew: {found:?}") };
    inner
}

/// The size, volume and holes of a plate lying askew; its size along the axes it was turned from
/// the least.
fn askew_plate(found: &Recognition) -> ([f64; 3], f64, usize) {
    match laid_straight(found) {
        Recognition::Plate { plate, .. } => ([plate.x, plate.y, plate.z], plate.volume(), plate.holes.len()),
        other => panic!("not a plate: {other:?}"),
    }
}

/// Roadmap 6.1: a plate rotated arbitrarily in the file is read in the frame its own faces are
/// square to, as the plate it is, and the turn back is found with it.
#[test]
fn a_slanted_plate_is_recognised_in_its_own_frame() {
    let spec = slanted_plate_spec();
    let rot = rotation([1.0, 2.0, 3.0], 0.7);
    let found = recognize(&mapped(&synth::plate(&spec, 32, [0.0; 3]), &rot));
    let (size, volume, holes) = askew_plate(&found);
    assert_eq!((size, holes), ([60.0, 40.0, 6.0], 1));
    assert!((volume - spec.volume()).abs() < 1e-3 * spec.volume(), "{volume} vs {}", spec.volume());
    // The plate's own corner, turned, is where the file has it.
    let Recognition::Turned { turn, .. } = &found else { unreachable!() };
    let Recognition::Plate { offset, .. } = laid_straight(&found) else { unreachable!() };
    let corner = turn.apply([offset[0] + 60.0, offset[1] + 40.0, offset[2] + 6.0]);
    assert!(crate::mesh::length(crate::mesh::sub(corner, rot([60.0, 40.0, 6.0]))) < 2e-3, "{corner:?}");
}

/// The same through a single-precision STL round trip, as a file arrives.
#[test]
fn a_slanted_plate_from_a_file_is_recognised() {
    let spec = slanted_plate_spec();
    let mesh = synth::plate(&spec, 32, [0.0; 3]);
    let parsed = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("parses");
    let slanted = mapped(&parsed, &rotation([0.0, 1.0, 0.0], 0.6));
    let found = recognize(&slanted);
    let (size, volume, holes) = askew_plate(&found);
    assert_eq!((size, holes), ([60.0, 40.0, 6.0], 1));
    assert!((volume - spec.volume()).abs() < 1e-2 * spec.volume(), "{volume} vs {}", spec.volume());
}

/// A rotation onto a principal axis is no slanted case: the X/Y/Z attempts read it as before.
#[test]
fn axis_aligned_rotations_are_not_slanted() {
    let mut spec = slanted_plate_spec();
    spec.holes = vec![];
    let mesh = synth::plate(&spec, 32, [0.0; 3]);
    let turned = mapped(&mesh, &rotation([1.0, 0.0, 0.0], std::f64::consts::FRAC_PI_2));
    let found = recognize(&turned);
    assert!(matches!(found, Recognition::Plate { .. } | Recognition::Profile { .. }), "{found:?}");
}

/// A slanted outline that is no rectangle is recognised as a profile in its own frame.
#[test]
fn a_slanted_profile_is_recognised_in_its_own_frame() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![],

        ellipse: None,
    };
    let mesh = synth::profile(&spec, 32, [0.0; 3]);
    let slanted = mapped(&mesh, &rotation([2.0, -1.0, 0.5], 0.6));
    let found = recognize(&slanted);
    let Recognition::Profile { profile, .. } = laid_straight(&found) else { panic!("not a profile: {found:?}") };
    assert_eq!(profile.corners.len(), 6);
    assert!((profile.volume() - spec.volume()).abs() < 1e-3 * spec.volume(), "{} vs {}", profile.volume(), spec.volume());
    // Extruded 100 mm deep instead: the largest faces are then walls, not caps.
    let mut deep = spec.clone();
    deep.z = 100.0;
    let mesh = synth::profile(&deep, 32, [0.0; 3]);
    let slanted = mapped(&mesh, &rotation([2.0, -1.0, 0.5], 0.6));
    let found = recognize(&slanted);
    let Recognition::Profile { profile, .. } = laid_straight(&found) else { panic!("not a profile: {found:?}") };
    assert_eq!(profile.z, 100.0);
    assert!((profile.volume() - deep.volume()).abs() < 1e-3 * deep.volume(), "{} vs {}", profile.volume(), deep.volume());
}

/// Regular outlines have several frames as good as each other: the part is still turned once.
#[test]
fn a_slanted_regular_prism_is_turned_once() {
    for sides in [3_u32, 6, 8] {
        let corners: Vec<[f64; 2]> = (0..sides)
            .map(|i| (std::f64::consts::TAU * f64::from(i) / f64::from(sides) + 0.2).sin_cos())
            .map(|(s, c)| [20.0 + 20.0 * c, 20.0 + 20.0 * s])
            .collect();
        let spec = ProfileSpec {
            edge_fillet_r: None,
            corners,
            z: 12.0,
            holes: vec![],
            slots: vec![],
            pads: vec![],
            pockets: vec![],
            outline_pockets: Vec::new(),
            bosses: vec![],
            cutouts: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            outline_fillet_rs: vec![],
            ellipse: None,
        };
        let found = recognize(&mapped(&synth::profile(&spec, 32, [0.0; 3]), &rotation([2.0, -1.0, 0.5], 0.6)));
        let inner = laid_straight(&found);
        assert!(!matches!(inner, Recognition::Turned { .. }), "{sides} sides: {inner:?}");
        assert!((found.volume() - spec.volume()).abs() < 1e-3 * spec.volume(), "{sides} sides: {} vs {}", found.volume(), spec.volume());
    }
}

/// A plate tilted 1° about Y is beyond the principal axes' positional tolerance, so the X/Y/Z
/// attempts miss it: it lies askew by that degree.
#[test]
fn a_one_degree_tilted_plate_is_slanted() {
    let spec = slanted_plate_spec();
    let mesh = synth::plate(&spec, 32, [0.0; 3]);
    let tilted = mapped(&mesh, &rotation([0.0, 1.0, 0.0], 1.0_f64.to_radians()));
    let found = recognize(&tilted);
    let (size, volume, holes) = askew_plate(&found);
    assert_eq!((size, holes), ([60.0, 40.0, 6.0], 1));
    assert!((volume - spec.volume()).abs() < 1e-2 * spec.volume(), "{volume} vs {}", spec.volume());
}

/// Roadmap 5.2, open point 1: an elliptical outline becomes one `Ellipse` sketch curve about a
/// free centre point through the major-axis end point, dimensioned by `ellipse_a`/`ellipse_b`
/// (its `Length` on the construction centreline and `Radius` on the curve) and `ellipse_angle`
/// (the `Angle` from the linked X axis), each user parameter driving its model parameter.
#[test]
fn an_elliptical_outline_becomes_an_ellipse_curve() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        ellipse: Some(EllipseSpec { centre: [40.0, 25.0], a: 40.0, b: 25.0, angle: 30.0_f64.to_radians() }),
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let param = |name: &str| {
        params.iter().find(|p| p["name"] == name).map(|p| (p["expr"].as_str().expect("expr"), p["model"].as_bool().expect("model")))
    };
    let (expr, model) = param("ellipse_a").expect("the semi-major axis user param");
    assert!(!model && expr == "40 mm", "{expr}");
    let (expr, model) = param("ellipse_b").expect("the semi-minor axis user param");
    assert!(!model && expr == "25 mm", "{expr}");
    let (expr, model) = param("ellipse_angle").expect("the angle user param");
    assert!(!model && expr == "30 deg", "{expr}");
    let sketch = &json["features"][0]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let ellipses: Vec<&serde_json::Value> = curves.iter().filter(|c| c["type"] == "ellipse").collect();
    assert_eq!(ellipses.len(), 1, "one ellipse curve: {curves:?}");
    assert_eq!(ellipses[0]["id"].as_str().expect("id"), "e1");
    assert_eq!(ellipses[0]["c"].as_u64(), Some(1));
    assert_eq!(ellipses[0]["m"].as_u64(), Some(2));
    assert_eq!(ellipses[0]["r"].as_f64(), Some(25.0));
    assert!(!ellipses[0]["construction"].as_bool().expect("construction"));
    assert_eq!(sketch["counters"]["e"].as_u64(), Some(1), "the counters count the ellipse's id");
    let points = sketch["points"].as_array().expect("points");
    assert_eq!(points[1]["pos"][0].as_f64(), Some(40.0), "p1 is the centre");
    let (s, c) = 30.0_f64.to_radians().sin_cos();
    assert!((points[2]["pos"][0].as_f64().expect("x") - (40.0 + 40.0 * c)).abs() < 1e-9, "p2 is the major-axis end");
    assert!((points[2]["pos"][1].as_f64().expect("y") - (25.0 + 40.0 * s)).abs() < 1e-9);
    let constraints = sketch["constraints"].as_array().expect("constraints");
    let radius: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "radius").collect();
    assert_eq!(radius.len(), 1);
    assert_eq!(radius[0]["c"].as_u64(), Some(0), "the Radius sits on the ellipse curve");
    assert_eq!(radius[0]["value"].as_f64(), Some(25.0));
    let model = radius[0]["param"].as_str().expect("param");
    let (expr, is_model) = param(model).expect("model param");
    assert!(is_model && expr == "ellipse_b");
    let length: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "length").collect();
    assert_eq!(length.len(), 1);
    assert_eq!(length[0]["l"].as_u64(), Some(1), "the Length sits on the centreline");
    assert_eq!(length[0]["value"].as_f64(), Some(40.0));
    let model = length[0]["param"].as_str().expect("param");
    let (expr, is_model) = param(model).expect("model param");
    assert!(is_model && expr == "ellipse_a");
    let angle: Vec<&serde_json::Value> = constraints.iter().filter(|c| c["type"] == "angle").collect();
    assert_eq!(angle.len(), 1);
    assert!((angle[0]["value"].as_f64().expect("value") - 30.0_f64.to_radians()).abs() < 1e-12);
    let model = angle[0]["param"].as_str().expect("param");
    let (expr, is_model) = param(model).expect("model param");
    assert!(is_model && expr == "ellipse_angle");
    assert_eq!(sketch["links"][0]["id"].as_str().expect("link"), "j1");
    // The extrusion and the move are the same as a polygon outline's.
    let names: Vec<&str> = json["features"].as_array().expect("features").iter().map(|f| f["name"].as_str().expect("name")).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1"]);
}

/// An elliptical cut-out gets its own `Cutout<n>Sketch` with one `Ellipse` curve, at its world
/// profile coordinates, dimensioned by `cutout_<n>_ellipse_a`/`_b`/`_angle`, and a through-all
/// `Cutout<n>` cut — roadmap 5.2, open point 1.
#[test]
fn an_elliptical_cut_out_gets_its_own_sketch_and_cut() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [0.0, 40.0]],
        arcs: Vec::new(),
        splines: Vec::new(),
        ellipse: None,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: vec![],
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            fillet_rs: Vec::new(),
            ellipse: Some(EllipseSpec { centre: [35.0, 20.0], a: 12.0, b: 6.0, angle: 0.0 }),
        }],
        outline_fillet_rs: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let names: Vec<&str> = json["features"].as_array().expect("features").iter().map(|f| f["name"].as_str().expect("name")).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Cutout1Sketch", "Cutout1"]);
    let params = json["params"].as_array().expect("params");
    let has =
        |name: &str, expr: &str| params.iter().any(|p| p["name"] == name && p["expr"] == expr && !p["model"].as_bool().expect("model"));
    assert!(has("cutout_1_ellipse_a", "12 mm"));
    assert!(has("cutout_1_ellipse_b", "6 mm"));
    assert!(has("cutout_1_ellipse_angle", "0 deg"));
    let sketch = &json["features"][3]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    assert_eq!(curves.iter().filter(|c| c["type"] == "ellipse").count(), 1);
    assert_eq!(sketch["points"][1]["pos"][0].as_f64(), Some(35.0), "the centre in sketch coordinates");
    assert_eq!(sketch["points"][1]["pos"][1].as_f64(), Some(20.0));
    let cut = &json["features"][4];
    assert_eq!(cut["type"].as_str().expect("type"), "extrude");
    assert_eq!(cut["operation"].as_str().expect("operation"), "cut");
    assert_eq!(cut["sketch"].as_u64(), Some(4));
}

/// A plate's positions carry the design intent (roadmap 8.1): a centred hole is written on the
/// base's centre, a corner hole as its distance from the nearer edge, and a centred grid from the
/// centre by half its span, so resizing the base, the pitch or the count keeps them where they
/// were meant to be.
#[test]
fn plate_positions_follow_the_base() {
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let mut holes = vec![hole(40.0, 25.0, 10.0), hole(5.0, 44.0, 3.0)];
    // A 2 x 2 grid of Ø4 holes on 30 x 20, centred on the 80 x 50 plate.
    holes.extend([[25.0, 15.0], [55.0, 15.0], [25.0, 35.0], [55.0, 35.0]].map(|[x, y]| hole(x, y, 4.0)));
    let spec = PlateSpec {
        x: 80.0,
        y: 50.0,
        z: 5.0,
        holes,
        slots: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let design = spec.to_design_at("", [100.0, 0.0, 0.0]);
    let param = |name: &str| design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
    assert_eq!(param("base_cx"), Some("140 mm"));
    assert_eq!(param("hole_1_x"), Some("base_cx"));
    assert_eq!(param("hole_1_y"), Some("base_cy"));
    assert_eq!(param("hole_2_x"), Some("base_cx - base_x / 2 + 5 mm"));
    assert_eq!(param("hole_2_y"), Some("base_cy + base_y / 2 - 6 mm"));
    assert_eq!(param("hole_grid_1_x"), Some("base_cx - hole_grid_1_pitch_x * (hole_grid_1_nx - 1) / 2"));
    assert_eq!(param("hole_grid_1_y"), Some("base_cy - hole_grid_1_pitch_y * (hole_grid_1_ny - 1) / 2"));
    // Every expression names only parameters written before it, as `parameters.add` needs.
    for (i, p) in design.params.iter().enumerate() {
        for word in p.expr.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(char::is_alphabetic)) {
            if word != "mm" && word != "deg" {
                assert!(design.params[..i].iter().any(|q| q.name == word), "{} uses {word} before it is written", p.name);
            }
        }
    }
}

/// An outline's positions carry the design intent too (roadmap 8.1): the bounding box's base
/// across the profile plane (`base_<l>`/`base_c<l>`) and the extrude parameters along the axis
/// anchor them, the move follows the base, and a centred hole, a corner hole and a centred grid
/// are written as on a plate — so resizing or moving the base keeps them where they were meant
/// to be.
#[test]
fn profile_positions_follow_the_base() {
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let mut holes = vec![hole(40.0, 25.0, 10.0), hole(5.0, 44.0, 3.0)];
    // A 2 x 2 grid of Ø4 holes on 30 x 20, centred on the 80 x 50 outline.
    holes.extend([[25.0, 15.0], [55.0, 15.0], [25.0, 35.0], [55.0, 35.0]].map(|[x, y]| hole(x, y, 4.0)));
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]],
        z: 5.0,
        holes,
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),
        ellipse: None,
    };
    let design = spec.to_design_at("", [100.0, 0.0, 0.0]);
    let param = |name: &str| design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
    // The rectangular outline's base extents are its driving sides' parameters (roadmap 8.1).
    assert_eq!(param("base_x"), Some("outline_1_len"));
    assert_eq!(param("base_y"), Some("outline_2_len"));
    assert_eq!(param("base_cx"), Some("140 mm"));
    assert_eq!(param("base_cy"), Some("25 mm"));
    assert_eq!(param("hole_1_x"), Some("base_cx"));
    assert_eq!(param("hole_1_y"), Some("base_cy"));
    assert_eq!(param("hole_2_x"), Some("base_cx - base_x / 2 + 5 mm"));
    assert_eq!(param("hole_2_y"), Some("base_cy + base_y / 2 - 6 mm"));
    assert_eq!(param("hole_grid_1_x"), Some("base_cx - hole_grid_1_pitch_x * (hole_grid_1_nx - 1) / 2"));
    assert_eq!(param("hole_grid_1_y"), Some("base_cy - hole_grid_1_pitch_y * (hole_grid_1_ny - 1) / 2"));
    // The move follows the base across the profile plane and the extrude along the axis.
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let move_ = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "move").expect("a move");
    assert_eq!(move_["translate"], serde_json::json!(["base_cx - base_x / 2", "base_cy - base_y / 2", "extrude_0"]));
    // Every expression names only parameters written before it, as `parameters.add` needs.
    for (i, p) in design.params.iter().enumerate() {
        for word in p.expr.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(char::is_alphabetic)) {
            if word != "mm" && word != "deg" {
                assert!(design.params[..i].iter().any(|q| q.name == word), "{} uses {word} before it is written", p.name);
            }
        }
    }
}

/// A centred pattern on a Y-extruded profile (whose second profile coordinate runs along −Z) is
/// caught by the centring test with the signed span and written from the middle with the
/// matching sign (roadmap 8.1): `base_cz + span / 2`, not `base_cz - span / 2`.
#[test]
fn a_centred_grid_on_a_y_profile_stays_centred() {
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]],
        z: 50.0,
        // A 2 x 2 grid of Ø4 holes on 20 x 20, centred on the 40 x 30 outline.
        holes: vec![hole(10.0, 5.0, 4.0), hole(30.0, 5.0, 4.0), hole(10.0, 25.0, 4.0), hole(30.0, 25.0, 4.0)],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),
        ellipse: None,
    };
    let design = spec.to_design_on("", [3.0, 11.0, -7.0], Axis::Y);
    let param = |name: &str| design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
    assert_eq!(param("base_cx"), Some("23 mm"));
    assert_eq!(param("base_cz"), Some("-22 mm"));
    assert_eq!(param("hole_grid_1_x"), Some("base_cx - hole_grid_1_pitch_x * (hole_grid_1_nx - 1) / 2"));
    assert_eq!(param("hole_grid_1_z"), Some("base_cz + hole_grid_1_pitch_y * (hole_grid_1_ny - 1) / 2"));
}

/// A cut-out's sketch anchor (its first corner, or an ellipse's centre) is a fixed point placed
/// by expressions on the part's base (roadmap 8.1), so the cut-out follows the base when it is
/// resized or moved — along Y with the sketch axis's −Z negated.
#[test]
fn cutouts_anchor_on_the_base() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![cutout(&[[10.0, 10.0], [30.0, 10.0], [30.0, 20.0], [10.0, 20.0]])],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),
        ellipse: None,
    };
    for (axis, at, ex, ey, pos) in [
        (Axis::Z, [100.0, 50.0, 7.0], "base_cx - base_x / 2 + 10 mm", "base_cy - base_y / 2 + 10 mm", serde_json::json!([110.0, 60.0])),
        (Axis::Y, [3.0, 11.0, -7.0], "base_cx - base_x / 2 + 10 mm", "-(base_cz + base_z / 2 - 10 mm)", serde_json::json!([13.0, 17.0])),
    ] {
        let json: serde_json::Value = serde_json::from_str(&spec.to_design_on("", at, axis).to_json()).expect("valid");
        let sketch = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "CutoutsSketch").expect("cutouts sketch");
        let p1 = &sketch["sketch"]["points"][1];
        assert_eq!(p1["fixed"], serde_json::json!(true), "{axis:?}");
        assert_eq!(p1["exprs"]["x"], serde_json::json!(ex), "{axis:?}");
        assert_eq!(p1["exprs"]["y"], serde_json::json!(ey), "{axis:?}");
        // The drawn position is unchanged: the expressions evaluate to it.
        assert_eq!(p1["pos"], pos, "{axis:?}");
    }
}

/// Roadmap 8.1 review: a cut-out's spline interior fit points are anchored on the base like its
/// pinned first corner, so the whole opening translates with the base instead of deforming when
/// the base moves.
#[test]
fn cutout_spline_fit_points_anchor_on_the_base() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 20.0], [10.0, 20.0]],
            arcs: Vec::new(),
            splines: vec![None, None, Some(SplineSide { pts: vec![[30.0, 20.0], [20.0, 26.0], [10.0, 20.0]] }), None],
            fillet_rs: Vec::new(),
            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),
        ellipse: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("valid");
    let params = json["params"].as_array().expect("params");
    let expr = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    // The spline side 3's single interior fit point (20, 26), anchored on the 60x40 base.
    assert_eq!(expr("cutout_1_spline_3_1_x"), Some("base_cx - base_x / 2 + 20 mm"));
    assert_eq!(expr("cutout_1_spline_3_1_y"), Some("base_cy + base_y / 2 - 14 mm"));
    let features = json["features"].as_array().expect("features");
    let sketch = features.iter().find(|f| f["name"] == "Cutout1Sketch").expect("cutout sketch");
    // Points: the origin, the four corners, then the interior fit point.
    let fit = &sketch["sketch"]["points"][5];
    assert_eq!(fit["fixed"], serde_json::json!(true));
    assert_eq!(fit["exprs"]["x"], serde_json::json!("cutout_1_spline_3_1_x"));
    assert_eq!(fit["exprs"]["y"], serde_json::json!("cutout_1_spline_3_1_y"));
    assert_eq!(fit["pos"], serde_json::json!([20.0, 26.0]), "the drawn position is unchanged");
    // The anchor corner stays pinned as before.
    let p1 = &sketch["sketch"]["points"][1];
    assert_eq!(p1["exprs"]["x"], serde_json::json!("base_cx - base_x / 2 + 10 mm"));
    assert_eq!(p1["exprs"]["y"], serde_json::json!("base_cy - base_y / 2 + 10 mm"));
}

/// Roadmap 8.3: `classify` applies the import's own acceptance, so a part whose plugged recognition
/// succeeds but whose plugged volume misses the 1% gate counts as `mesh`, not `partial` — here a
/// 64-facet round prism (r 10, h 4) with a tapered through-opening (r 9 at the bottom, 9.5 at the
/// top, its middle ring 0.2 mm off the straight cone, so no countersink through — roadmap 8.4 —
/// and every other corner of it 0.1 mm further, so no lathe either — roadmap 11.5):
/// plugged it recognises as a disk, but the faceting gap exceeds the gate once the opening is
/// subtracted, so the import keeps the whole part as a mesh.
#[test]
fn classify_counts_partial_only_within_the_volume_gate() {
    let segments = 64;
    let (r, h, r0, r1) = (10.0, 4.0, 9.0, 9.5);
    let ring = |rad: f64, z: f64| -> Vec<crate::mesh::Vec3> {
        (0..segments)
            .map(|i| {
                let a = 2.0 * std::f64::consts::PI * i as f64 / segments as f64;
                [rad * a.cos(), rad * a.sin(), z]
            })
            .collect()
    };
    let (ot, ob, ht, hb, hm) = (ring(r, h), ring(r, 0.0), ring(r1, h), ring(r0, 0.0), ring(f64::midpoint(r0, r1) + 0.2, h / 2.0));
    // Every other corner of the middle ring 0.1 mm further out, so the part is no lathe either.
    let hm: Vec<crate::mesh::Vec3> = hm
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let k = if i % 2 == 0 { 1.0 } else { 1.0 + 0.1 / 9.45 };
            [p[0] * k, p[1] * k, p[2]]
        })
        .collect();
    let mut tris: Vec<crate::mesh::Triangle> = Vec::new();
    let quad =
        |tris: &mut Vec<crate::mesh::Triangle>, a: crate::mesh::Vec3, b: crate::mesh::Vec3, c: crate::mesh::Vec3, d: crate::mesh::Vec3| {
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        };
    for i in 0..segments {
        let j = (i + 1) % segments;
        quad(&mut tris, ob[i], ob[j], ot[j], ot[i]); // outer wall, outward
        quad(&mut tris, hb[j], hb[i], hm[i], hm[j]); // hole wall, lower half, toward the axis
        quad(&mut tris, hm[j], hm[i], ht[i], ht[j]); // hole wall, upper half
        quad(&mut tris, ot[i], ot[j], ht[j], ht[i]); // top annulus, +Z
        quad(&mut tris, ob[j], ob[i], hb[i], hb[j]); // bottom annulus, -Z
    }
    let mesh = Mesh::new(tris);
    assert!(crate::partial::recognize_partially(&mesh).is_some(), "plugged it recognises");
    let (verdict, reason) = classify(&mesh);
    assert_eq!((verdict, reason), ("mesh", Some("reason.hole.tapered")), "the gate rejects it: the import keeps the mesh");
}

/// RM-047: a part only the bounded search assembles classifies as the search's — the corpus
/// measures it like any recognised part (rebuild, edits, runtime), never as a mesh the search
/// quietly took. The classification shares the import's acceptance policy
/// (`search::accepted_assembly`).
#[test]
fn a_search_assembly_classifies_as_the_searches() {
    let part = Mesh::new(
        crate::synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3])
            .triangles
            .iter()
            .chain(crate::synth::prism(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]], &[], 5.0, [30.0, 0.0, 0.0]).triangles.iter())
            .copied()
            .collect(),
    );
    assert_eq!(classify(&part), ("search", None), "two disjoint prisms are the search's");
}

/// Two stacked grid boxes whose combined facet count lands between the recognition and
/// simplification gates (2·(4·500² + 8·500) ≈ 2 M). Two boxes rather than one fine grid because a
/// single plane welding more than `simplify`'s per-plane vertex cap is passed through
/// unsimplified; n = 500 keeps every plane under that cap.
fn between_the_gates_stack() -> Mesh {
    let n = 500;
    let mut tris = crate::simplify::tests::grid_box(n, 60.0, 40.0, 6.0).triangles;
    tris.extend(
        crate::simplify::tests::grid_box(n, 60.0, 40.0, 6.0)
            .triangles
            .into_iter()
            .map(|[a, b, c]| [[a[0], a[1], a[2] + 7.0], [b[0], b[1], b[2] + 7.0], [c[0], c[1], c[2] + 7.0]]),
    );
    Mesh::new(tris)
}

/// Roadmap 8.3 review: `classify` applies the importer's size policy (`import_mesh_owned`): above
/// `MAX_SIMPLIFY_TRIANGLES` the mesh is kept as a mesh without recognising (`revmesh.too_large`),
/// between the two gates it is simplified losslessly first and the simplified mesh classified —
/// here a densely tessellated box, which then classifies as the plate it is.
#[test]
fn classify_applies_the_importers_size_policy() {
    let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let big = Mesh::new(vec![tri; crate::import::MAX_SIMPLIFY_TRIANGLES + 1]);
    assert_eq!(classify(&big), ("mesh", Some("revmesh.too_large")));

    let mid =
        crate::import::MAX_RECOGNITION_TRIANGLES + (crate::import::MAX_SIMPLIFY_TRIANGLES - crate::import::MAX_RECOGNITION_TRIANGLES) / 10;
    let mesh = between_the_gates_stack();
    let n = mesh.triangles.len();
    assert!(n > crate::import::MAX_RECOGNITION_TRIANGLES && n <= crate::import::MAX_SIMPLIFY_TRIANGLES, "{n}");
    assert_eq!(classify(&mesh), ("search", None), "simplified losslessly, then recognised");

    // Between the gates but not simplifiable below the recognition limit (a dense cylinder wall:
    // no coplanar facets to merge): simplified once, still above the limit, kept as a mesh — no
    // retry loop.
    let bands = 60_usize;
    let segments = (mid / (2 * bands)).max(1);
    let radius = 5.0_f64;
    let mut tris = Vec::new();
    for s in 0..segments {
        let (a0, a1) =
            (2.0 * std::f64::consts::PI * s as f64 / segments as f64, 2.0 * std::f64::consts::PI * (s + 1) as f64 / segments as f64);
        for b in 0..bands {
            let (z0, z1) = (b as f64, b as f64 + 1.0);
            let p = |a: f64, z: f64| [radius * a.cos(), radius * a.sin(), z];
            tris.push([p(a0, z0), p(a1, z0), p(a1, z1)]);
            tris.push([p(a0, z0), p(a1, z1), p(a0, z1)]);
        }
    }
    let curved = Mesh::new(tris);
    let n = curved.triangles.len();
    assert!(n > crate::import::MAX_RECOGNITION_TRIANGLES && n <= crate::import::MAX_SIMPLIFY_TRIANGLES, "{n}");
    assert_eq!(classify(&curved), ("mesh", Some("revmesh.too_large")), "simplification cannot get below the limit: kept as a mesh");
}

/// Roadmap 8.3 review: `combined_progress` applies the importer's size ceilings before measuring —
/// above `MAX_SIMPLIFY_TRIANGLES` (or still above `MAX_RECOGNITION_TRIANGLES` after the one
/// lossless simplification) it records the size blocker instead of running the combined
/// recogniser on an input the import never attempts.
#[test]
fn combined_progress_applies_the_importers_size_ceilings() {
    let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let big = Mesh::new(vec![tri; crate::import::MAX_SIMPLIFY_TRIANGLES + 1]);
    let progress = combined_progress(&big);
    assert_eq!(progress.blocker, Some("revmesh.too_large"));
    assert_eq!(progress.stage, 0, "no recognition stage is entered: {progress:?}");

    let dense = between_the_gates_stack();
    let n = dense.triangles.len();
    assert!(n > crate::import::MAX_RECOGNITION_TRIANGLES && n <= crate::import::MAX_SIMPLIFY_TRIANGLES, "{n}");
    // Simplified losslessly below the recognition ceiling, so recognition actually runs: the
    // blocker is the recogniser's refusal, not the size ceiling.
    let progress = combined_progress(&dense);
    assert_ne!(progress.blocker, Some("revmesh.too_large"), "the size ceiling is not hit after simplifying: {progress:?}");
    assert!(progress.stage > 0 || progress.blocker.is_none(), "recognition ran: {progress:?}");
}

/// A plate with a round or 45° chamfer on some top edges (roadmap 8.4) writes `top_fillet_r` /
/// `top_chamfer` and one `FilletTop1` / `ChamferTop1` feature over the carried sides' top edges
/// (`F2:side:l<i>|F2:top`), after the corner fillets.
#[test]
fn plate_design_with_top_edge_round_and_chamfer() {
    let base = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![2.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let round = PlateSpec { top_edge_fillet: Some(TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false }), ..base.clone() };
    let json: serde_json::Value = serde_json::from_str(&round.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Fillet1", "FilletTop1"]);
    let top = &features[4];
    assert_eq!(top["type"], "fillet");
    assert_eq!(top["radius"], "top_fillet_r");
    assert_eq!(
        top["edge_names"].as_array().expect("edges").iter().map(|e| e.as_str().expect("name")).collect::<Vec<_>>(),
        ["F2:side:l1|F2:top", "F2:side:l2|F2:top", "F2:side:l3|F2:top", "F2:side:l4|F2:top"]
    );
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "top_fillet_r" && p["expr"] == "2 mm"));

    let chamfer = PlateSpec { top_edge_fillet: Some(TopEdgeFillet { r: 1.5, edges: [true, false, true, false], chamfer: true }), ..base };
    let json: serde_json::Value = serde_json::from_str(&chamfer.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let top = features.iter().find(|f| f["name"] == "ChamferTop1").expect("ChamferTop1");
    assert_eq!(top["type"], "chamfer");
    assert_eq!(top["distance"], "top_chamfer");
    assert_eq!(top["distance2"], serde_json::Value::Null);
    assert_eq!(
        top["edge_names"].as_array().expect("edges").iter().map(|e| e.as_str().expect("name")).collect::<Vec<_>>(),
        ["F2:side:l1|F2:top", "F2:side:l3|F2:top"]
    );
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "top_chamfer" && p["expr"] == "1.5 mm"));
}

/// A plate with a round or 45° chamfer on some bottom edges (roadmap 8.4) writes
/// `bottom_fillet_r` / `bottom_chamfer` and one `FilletStart1` / `ChamferStart1` feature over the
/// carried sides' bottom edges (`F2:side:l<i>|F2:start`), after the corner fillets.
#[test]
fn plate_design_with_bottom_edge_round_and_chamfer() {
    let base = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![2.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let round = PlateSpec { bottom_edge_fillet: Some(TopEdgeFillet { r: 2.0, edges: [true; 4], chamfer: false }), ..base.clone() };
    let json: serde_json::Value = serde_json::from_str(&round.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, ["Sketch1", "Extrude1", "Move1", "Fillet1", "FilletStart1"]);
    let bottom = &features[4];
    assert_eq!(bottom["type"], "fillet");
    assert_eq!(bottom["radius"], "bottom_fillet_r");
    assert_eq!(
        bottom["edge_names"].as_array().expect("edges").iter().map(|e| e.as_str().expect("name")).collect::<Vec<_>>(),
        ["F2:side:l1|F2:start", "F2:side:l2|F2:start", "F2:side:l3|F2:start", "F2:side:l4|F2:start"]
    );
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "bottom_fillet_r" && p["expr"] == "2 mm"));

    let chamfer =
        PlateSpec { bottom_edge_fillet: Some(TopEdgeFillet { r: 1.5, edges: [true, false, true, false], chamfer: true }), ..base };
    let json: serde_json::Value = serde_json::from_str(&chamfer.to_design("").to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let bottom = features.iter().find(|f| f["name"] == "ChamferStart1").expect("ChamferStart1");
    assert_eq!(bottom["type"], "chamfer");
    assert_eq!(bottom["distance"], "bottom_chamfer");
    assert_eq!(
        bottom["edge_names"].as_array().expect("edges").iter().map(|e| e.as_str().expect("name")).collect::<Vec<_>>(),
        ["F2:side:l1|F2:start", "F2:side:l3|F2:start"]
    );
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "bottom_chamfer" && p["expr"] == "1.5 mm"));
}

/// RM-004: a spent or cancelled budget stops recognition at the next candidate with a safe
/// fallback (the mesh is kept), instead of running into the host's hard limit.
#[test]
fn a_spent_budget_stops_recognition_with_the_budget_reason() {
    let mesh = block(60.0, 40.0, 6.0, [0.0; 3]);
    assert!(matches!(recognize(&mesh), Recognition::Plate { .. }), "the box recognises without a budget");
    let spent = recognize_with_budget(&mesh, &mut crate::budget::Budget::new(0, || false));
    let Recognition::Unrecognized { reason } = spent else { panic!("a spent budget keeps the mesh: {spent:?}") };
    assert_eq!(reason.id(), "reason.budget.exhausted");
    let cancelled = recognize_with_budget(&mesh, &mut crate::budget::Budget::new(crate::budget::MAX_CANDIDATES, || true));
    assert!(matches!(cancelled, Recognition::Unrecognized { .. }), "a cancelled run keeps the mesh: {cancelled:?}");
    // The corpus classifier is not budgeted: it measures what recognition does.
    assert_eq!(classify(&mesh).0, "plate");
}

/// RM-018, linked dimensions: a hole's position is expressed on the base's parameters
/// (`base_cx - base_x / 2 + <offset>`), so resizing the base moves the hole with it.
#[test]
fn a_holes_position_is_linked_to_the_base() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 7.0, y: 9.0, d: 6.0, head: None, blind: None }],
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
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("hole_1_x"), Some("base_cx - base_x / 2 + 7 mm"));
    assert_eq!(param("hole_1_y"), Some("base_cy - base_y / 2 + 9 mm"));
    assert_eq!(param("hole_1_d"), Some("6 mm"));
}

/// RM-018, false-symmetry negative test: a hole near — but not at — the centre keeps its true
/// offset; it is not snapped to `base_cx`/`base_cy`. Same for a nearly-square outline.
#[test]
fn near_symmetric_features_keep_their_true_values() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.1,
        z: 6.0,
        holes: vec![HoleSpec { x: 29.9, y: 20.0, d: 6.0, head: None, blind: None }],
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
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("valid");
    let param = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(param("hole_1_x"), Some("base_cx - base_x / 2 + 29.9 mm"), "not snapped to the centre");
    assert_eq!(param("base_y"), Some("40.1 mm"), "not snapped to a square");
}

/// RM-026: a compound solid (two disjoint boxes) classifies part by part — both plates; a box
/// next to a tetrahedron keeps the tetrahedron's mesh verdict with its reason explicit.
#[test]
fn disconnected_components_are_classified_separately() {
    let b1 = synth::prism(&[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3]);
    let b2 = synth::prism(&[[0.0, 0.0], [8.0, 0.0], [8.0, 8.0], [0.0, 8.0]], &[], 8.0, [100.0; 3]);
    let mut mesh = b1.triangles.clone();
    mesh.extend(b2.triangles.clone());
    let parts = classify_components(&Mesh::new(mesh));
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|(v, r)| *v == "plate" && r.is_none()), "{parts:?}");

    let tetra: Vec<_> = tetrahedron(10.0).triangles.iter().map(|t| t.map(|p| [p[0] + 100.0, p[1] + 100.0, p[2] + 100.0])).collect();
    let mut mixed = b1.triangles.clone();
    mixed.extend(tetra);
    let parts = classify_components(&Mesh::new(mixed));
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().any(|(v, _)| *v == "plate"), "{parts:?}");
    let mesh_part = parts.iter().find(|(v, _)| *v == "mesh").expect("the tetrahedron stays a mesh");
    assert!(mesh_part.1.is_some(), "with its reason explicit: {parts:?}");
}

/// RM-020: the hard validity gate precedes scoring — a stack candidate whose volume does not
/// match the mesh never beats a volume-valid one, whatever the band counts; on equal validity the
/// fewer bands win.
#[test]
fn the_volume_gate_precedes_band_scoring() {
    use super::better_stack;
    use crate::recognize::stack::{Band, StackSpec};
    let band = |h: f64| Band {
        outline: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        cutouts: vec![],
        holes: vec![],
        from: 0.0,
        to: h,
        chamfer: None,
        islands: vec![],
        arcs: vec![],
        top: None,
    };
    let spec = |bands: usize, h: f64| StackSpec {
        size: [10.0, 10.0, h * bands as f64],
        bands: vec![band(h); bands],
        holes: vec![],
        sides: vec![],
    };
    let measured = 10.0 * 10.0 * 5.0; // 500 mm³
    let valid = spec(1, 5.0); // volume 500: matches
    let invalid_fewer = spec(1, 4.0); // volume 400: off the gate, fewer... same bands, wrong volume
    let invalid_more = spec(2, 2.5); // volume 500 but two bands
    assert!(better_stack(&invalid_fewer, &valid, measured), "a volume-valid candidate beats an invalid one");
    assert!(!better_stack(&valid, &invalid_fewer, measured), "an invalid candidate never beats a valid one");
    assert!(better_stack(&invalid_more, &valid, measured), "valid beats valid-but-more-bands? no: valid has fewer bands");
    assert!(!better_stack(&valid, &invalid_more, measured));
    let two = spec(2, 2.5); // volume 500, two bands
    let one = spec(1, 5.0); // volume 500, one band
    assert!(!better_stack(&one, &two, measured), "equal validity: fewer bands already best");
    assert!(better_stack(&two, &one, measured), "equal validity: fewer bands win");
}
