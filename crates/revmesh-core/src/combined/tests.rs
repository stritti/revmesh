use super::recognize_combined;

use crate::mesh::Mesh;
use crate::reason::Reason;
use crate::recognize::{Axis, CombinedSpec, Recognition, recognize};
use crate::stl;

fn fixture(bytes: &[u8]) -> Mesh {
    stl::parse(bytes).expect("parses")
}

fn combined() -> Mesh {
    fixture(include_bytes!("../../../../plugin/revmesh/tests/combined.stl"))
}

fn combined_3() -> Mesh {
    fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-3.stl"))
}

const L: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
const RAMP: [[f64; 2]; 5] = [[0.0, 0.0], [40.0, 0.0], [40.0, 10.0], [15.0, 30.0], [0.0, 30.0]];

/// The outline's corners from its lowest-then-leftmost one on, so loops compare whatever corner
/// they start at.
fn from_lowest(outline: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let k = (0..outline.len())
        .min_by(|&a, &b| outline[a][1].total_cmp(&outline[b][1]).then(outline[a][0].total_cmp(&outline[b][0])))
        .expect("corners");
    outline[k..].iter().chain(&outline[..k]).copied().collect()
}

/// SolidCraft's L-shaped plate under a ramp: the plate seen from above, the ramp from the side.
#[test]
fn recognises_a_plate_under_a_ramp() {
    let found = recognize(&combined());
    let Recognition::Combined { spec, offset } = found else { panic!("not combined: {found:?}") };
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(spec.size, [60.0, 40.0, 30.0]);
    assert_eq!(spec.extrusions.iter().map(|e| e.axis).collect::<Vec<_>>(), [Axis::Z, Axis::X]);
    assert_eq!(from_lowest(spec.outline(Axis::Z).expect("plan")), L);
    assert_eq!(from_lowest(spec.outline(Axis::X).expect("side")), RAMP);
    assert!((spec.volume() - 37_000.0).abs() < 1e-6, "{}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm part of outlines extruded along X and Z");
}

/// With a chamfered front seen along Y as well: three outlines (the front's second coordinate is
/// −Z on the XZ plane).
#[test]
fn recognises_three_outlines() {
    let (spec, _) = recognize_combined(&combined_3()).expect("combined");
    assert_eq!(spec.extrusions.len(), 3);
    assert_eq!(from_lowest(spec.outline(Axis::Y).expect("front")), [[0.0, -30.0], [48.0, -30.0], [60.0, -20.0], [60.0, 0.0], [0.0, 0.0]]);
    assert!((spec.volume() - 36_100.0).abs() < 1e-6, "{}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm part of outlines extruded along X, Y and Z");
}

/// Where the part is in the file is kept.
#[test]
fn keeps_where_the_part_is() {
    let moved = Mesh::new(combined().triangles.iter().map(|t| t.map(|p| [p[0] + 5.0, p[1] - 3.0, p[2] + 12.5])).collect());
    let (spec, offset) = recognize_combined(&moved).expect("combined");
    assert_eq!(offset, [5.0, -3.0, 12.5]);
    assert_eq!(spec.extrusions.len(), 2);
}

/// A part so thin that rounding its sizes to micrometres changes its volume by more than 1% is
/// refused, though the change lies within the tolerance over its surface. (With the silhouette
/// chaining that tolerates redundant duplicate pieces, this part now gets past the silhouettes
/// and refuses at the edge bands instead — still refused, never recognised.)
#[test]
fn a_thin_part_keeps_its_volume() {
    let thin = Mesh::new(combined().triangles.iter().map(|t| t.map(|p| [p[0] * 0.0104 / 60.0, p[1], p[2]])).collect());
    let why = recognize_combined(&thin).expect_err("refused");
    assert!(why.to_string().contains("no round or 45") || why.to_string().contains("the outlines' intersection"), "{why}");
}

/// A 10 x 6 x 5 pocket in the top leaves the silhouettes as they were. It is a cut along each
/// axis (closed at both ends along X and Y, open through the top along Z); as mesh2cad, the
/// longest wins: along X from 5 to 15, its outline the pocket's side in (y, z) up to the top.
#[test]
fn recognises_a_pocket_as_a_cut() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-pocket.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let [cut] = spec.cuts.as_slice() else { panic!("{:?}", spec.cuts) };
    assert_eq!((cut.axis, cut.from, cut.to), (Axis::X, 5.0, 15.0));
    assert_eq!(from_lowest(&cut.outline), [[5.0, 25.0], [11.0, 25.0], [11.0, 30.0], [5.0, 30.0]]);
    assert!((spec.volume() - 36_700.0).abs() < 1e-6, "{}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm part of outlines extruded along X and Z with 1 pocket");
    // Its sketch on YZ, cut from its start: cut_1_0 in the file, less where the part starts.
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [2.0, 0.0, 0.0]).to_json()).expect("json");
    let cut = &json["features"][5];
    assert_eq!((cut["type"].as_str(), cut["operation"].as_str()), (Some("extrude"), Some("cut")));
    assert_eq!(json["features"][4]["plane"]["name"], "YZ");
    assert_eq!(cut["extent"]["distance"], "cut_1_len");
    assert_eq!(cut["extent"]["start_offset"], "cut_1_0 - extrude_x_0");
    let value = |name: &str| json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
    // The cut's start anchors on the part's outline along X (roadmap 8.1): 5 mm in from its low
    // side, not the world value 7 mm.
    assert_eq!(value("cut_1_0"), Some("extrude_x_0 + 5 mm".into()));
    assert_eq!(value("cut_1_len"), Some("10 mm".into()));
    // The cut's outline is dimensioned too, as `cut_1_<i>_len` (its 5 and 6 mm sides).
    assert_eq!(value("cut_1_1_len"), Some("5 mm".into()));
    assert_eq!(value("cut_1_2_len"), Some("6 mm".into()));
}

/// A cut along an axis without an outline starts at the base's low side there: the part's
/// bounding box writes `base_<a>`/`base_c<a>` along that axis, and the cut opens on the face, so
/// its start is the base's low side expression (roadmap 8.1).
#[test]
fn a_cut_along_a_plain_axis_starts_at_the_bases_low_side() {
    let block = crate::recognize::tests::block(20.0, 10.0, 10.0, [0.0; 3]);
    let base = CombinedSpec {
        size: [20.0, 10.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![crate::recognize::Cut {
            axis: Axis::Y,
            outline: vec![[2.0, -10.0], [6.0, -10.0], [6.0, -6.0], [2.0, -6.0]],
            from: 0.0,
            to: 3.0,
            islands: vec![],
        }],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    assert!((base.volume() - (block.volume() - 4.0 * 4.0 * 3.0)).abs() < 1e-9, "{}", base.volume());
    for y in [0.0, -4.5, 7.0] {
        let json: serde_json::Value = serde_json::from_str(&base.to_design_at("", [0.0, y, 0.0]).to_json()).expect("json");
        let value = |name: &str| json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
        assert_eq!(value("base_y"), Some("10 mm".into()));
        assert_eq!(value("base_cy"), Some(serde_json::json!(format!("{} mm", y + 5.0))));
        assert_eq!(value("cut_1_0"), Some("base_cy - base_y / 2".into()));
        // The start stays driven by `cut_1_0` less the move's start, even where they are equal now.
        assert_eq!(json["features"][3]["extent"]["start_offset"], "cut_1_0 - (base_cy - base_y / 2)");
        assert_eq!(json["features"].as_array().expect("features").last().expect("move")["translate"][1], "base_cy - base_y / 2");
    }
}

/// Three square windows through a 30 mm cube, along X, Y and Z, all crossing at its middle: the
/// volume takes each window out, each pair's crossing back and the cube all three share out
/// again (roadmap 11.3).
#[test]
fn three_cuts_crossing_in_one_place() {
    use crate::recognize::Cut;
    let square = |axis: Axis, sign: f64| Cut {
        axis,
        outline: [[10.0, 10.0], [20.0, 10.0], [20.0, 20.0], [10.0, 20.0]].map(|p| [p[0], sign * p[1]]).to_vec(),
        from: 0.0,
        to: 30.0,
        islands: vec![],
    };
    let mut y = square(Axis::Y, -1.0);
    y.outline.reverse();
    let spec = CombinedSpec {
        size: [30.0, 30.0, 30.0],
        extrusions: vec![],
        curved_cuts: Vec::new(),
        cuts: vec![square(Axis::X, 1.0), y, square(Axis::Z, 1.0)],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    // 27 000 less three windows of 3 000, plus three crossings of 1 000, less the middle 1 000.
    assert!((spec.volume() - 20_000.0).abs() < 1e-6, "{}", spec.volume());
}

/// SolidCraft's plate under a ramp with a box cut into its end along X and a triangular notch cut
/// into its front along Y (opening towards −Y: the cut runs from the face to its floor).
#[test]
fn recognises_cuts_along_x_and_y() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-cuts.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let spans: Vec<(Axis, f64, f64, usize)> = spec.cuts.iter().map(|c| (c.axis, c.from, c.to, c.outline.len())).collect();
    assert_eq!(spans, [(Axis::X, 45.0, 60.0, 4), (Axis::Y, 0.0, 8.0, 3)]);
    assert!((spec.volume() - 35_800.0).abs() < 1e-6, "{}", spec.volume());
}

/// A pocket whose floor slopes along X is a cut along Y (its floor is parallel to Y), its outline
/// following the slope; one whose floor is warped has faces tilted to every axis.
#[test]
fn sloped_and_warped_pocket_floors() {
    let pocket = || fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-pocket.stl"));
    let mut sloped = pocket();
    for p in sloped.triangles.iter_mut().flatten() {
        if (p[2] - 25.0).abs() < 1e-4 && p[0] > 14.0 {
            p[2] -= 0.5;
        }
    }
    let (spec, _) = recognize_combined(&sloped).expect("combined");
    let [cut] = spec.cuts.as_slice() else { panic!("{:?}", spec.cuts) };
    assert_eq!((cut.axis, cut.from, cut.to), (Axis::Y, 5.0, 11.0));
    assert!((spec.volume() - sloped.volume()).abs() < 1e-3, "{} vs {}", spec.volume(), sloped.volume());
    let mut warped = pocket();
    let mut moved = false;
    for p in warped.triangles.iter_mut().flatten() {
        if (p[2] - 25.0).abs() < 1e-4 && p[0] > 14.0 && p[1] > 10.0 {
            p[2] -= 0.5;
            moved = true;
        }
    }
    assert!(moved);
    assert!(recognize_combined(&warped).is_err());
}

/// A box is bounded by its sides only, and a single extrusion is a prism (found before).
#[test]
fn boxes_and_prisms_are_no_combination() {
    let block = crate::recognize::tests::block(10.0, 20.0, 5.0, [0.0; 3]);
    assert!(recognize_combined(&block).is_err());
    assert!(matches!(recognize(&block), Recognition::Plate { .. }));
}

/// A facet tilted to every axis is no side of an extrusion along one. The attempt without bands
/// stops at the tilted faces; the one that sets them aside as a top band gets further, to the
/// lone base outline, and that furthest refusal is the one returned.
#[test]
fn tilted_faces_are_refused() {
    let tetra = crate::mesh::tests::tetrahedron(10.0);
    assert_eq!(recognize_combined(&tetra), Err(Reason::new("reason.combined.not_two_axes")));
}

/// A part whose tilted surface is a cylinder of a diagonal axis is refused with the surface
/// named (roadmap 10.4, RM-017): `reason.combined.curved_surface` with the kind and parameters,
/// at the pinned format a report improvement, not a conversion.
#[test]
fn a_tilted_cylinder_is_reported_as_a_curved_surface() {
    // A tube along the diagonal axis (1,1,0)/√2: every wall facet is tilted to every axis.
    let axis: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 0.0];
    let e1: Vec3 = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0];
    let e2: Vec3 = [0.0, 0.0, 1.0];
    let mut triangles = Vec::new();
    let ring = |t: f64, th: f64, r: f64| -> Vec3 {
        let p = [r * th.cos(), r * th.sin()];
        [t * axis[0] + p[0] * e1[0] + p[1] * e2[0], t * axis[1] + p[0] * e1[1] + p[1] * e2[1], t * axis[2] + p[0] * e1[2] + p[1] * e2[2]]
    };
    for i in 0..24 {
        let th0 = 2.0 * std::f64::consts::PI * f64::from(i) / 24.0;
        let th1 = 2.0 * std::f64::consts::PI * f64::from(i + 1) / 24.0;
        let (a, b, c, d) = (ring(-10.0, th0, 5.0), ring(-10.0, th1, 5.0), ring(10.0, th1, 5.0), ring(10.0, th0, 5.0));
        triangles.extend([[a, b, c], [a, c, d]]);
    }
    let mesh = crate::mesh::Mesh::new(triangles);
    // The enrichment applies when the tilted faces are the furthest refusal (the corpus parts);
    // here the tube's other attempts get further, so drive the enrichment directly.
    let refusal = Box::new(super::Refusal { reason: super::TILTED, core: None });
    let enriched = refusal.into_tilted_detail(&mesh, 0.01);
    assert_eq!(enriched.reason.id(), "reason.combined.curved_surface", "{:?}", enriched.reason);
    let msg = enriched.reason.message(crate::i18n::Locale::En);
    assert!(msg.contains("cylinder"), "{msg}");
    assert!(msg.contains("5.00"), "{msg}");
    // A non-tilted refusal is passed through unchanged.
    let other = Box::new(super::Refusal { reason: super::INSIDE, core: None });
    assert_eq!(other.into_tilted_detail(&mesh, 0.01).reason.id(), "reason.combined.inside");
}

/// Of the attempts' refusals the one from the later stage is kept; on a tie the later attempt's.
#[test]
fn the_furthest_refusal_is_kept() {
    let (tilted, inside) = (super::TILTED, super::INSIDE);
    assert_eq!(super::furthest(inside.clone(), tilted.clone()), inside);
    assert_eq!(super::furthest(tilted.clone(), inside.clone()), inside);
    let silhouette = Reason::new("reason.combined.silhouette_open");
    assert_eq!(super::furthest(Reason::new("reason.combined.too_many_edges"), silhouette.clone()), silhouette);
    assert!(super::stage(&super::BAND) > super::stage(&inside));
    assert_eq!(super::stage(&Reason::new("reason.combined.coarse_holes")), super::STAGES.len() - 1);
}

/// Every refusal the combined recogniser gives belongs to one of its stages.
#[test]
fn every_combined_refusal_has_a_stage() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/combined");
    let staged: Vec<&str> = super::STAGES.iter().flat_map(|s| s.refusal_ids.iter().copied()).collect();
    let mut directories = vec![dir];
    while let Some(dir) = directories.pop() {
        for entry in std::fs::read_dir(dir).expect("reads") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source file reads");
                for part in text.split("Reason::new(\"").skip(1) {
                    let id = part.split_once('"').expect("closed").0;
                    if id.starts_with("reason.combined.") {
                        assert!(staged.contains(&id), "{id} in {} has no stage in combined::STAGES", path.display());
                    }
                }
            }
        }
    }
}

/// A prism with an opening is one outline with a cut-out, no combination (the prisms find it).
#[test]
fn a_prism_with_an_opening_is_no_combination() {
    let ring = crate::synth::prism(&L, &[vec![[5.0, 5.0], [10.0, 5.0], [10.0, 10.0], [5.0, 10.0]]], 30.0, [0.0; 3]);
    let why = recognize_combined(&ring).expect_err("refused");
    assert!(why.to_string().contains("two axes"), "{why}");
    assert!(matches!(recognize(&ring), Recognition::Profile { .. }));
}

/// SolidCraft's plate under a ramp with a window through it along Y and one along X: each is an
/// opening in that axis's outline (the box's side along Y), and where they cross both take it.
#[test]
fn recognises_windows_through_the_outlines() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-windows.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    assert_eq!(spec.extrusions.iter().map(|e| e.axis).collect::<Vec<_>>(), [Axis::Z, Axis::X, Axis::Y]);
    let cutouts =
        |axis: Axis| spec.extrusions.iter().find(|e| e.axis == axis).map(|e| e.cutouts.iter().map(|c| from_lowest(c)).collect::<Vec<_>>());
    assert_eq!(cutouts(Axis::Z), Some(vec![]));
    assert_eq!(cutouts(Axis::X), Some(vec![vec![[5.0, 2.0], [9.0, 2.0], [9.0, 6.0], [5.0, 6.0]]]));
    // Along Y the sketch's second coordinate is −Z.
    assert_eq!(cutouts(Axis::Y), Some(vec![vec![[30.0, -8.0], [40.0, -8.0], [40.0, -3.0], [30.0, -3.0]]]));
    assert_eq!(spec.outline(Axis::Y).map(<[[f64; 2]]>::len), Some(4));
    assert!((spec.volume() - 35_410.0).abs() < 1e-6, "{}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm part of outlines extruded along X, Y and Z with 2 cut-outs");
    // Each opening is drawn in its outline's sketch (the X outline's slanted side links the
    // sketch's X axis in as one construction line on top of its 5 + 4 curves).
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let lines = |k: usize| json["features"][k]["sketch"]["curves"].as_array().expect("curves").len();
    assert_eq!([lines(0), lines(2), lines(4)], [6, 5 + 4 + 1, 4 + 4]);
    // ... and its extrusion takes the outline's loop (the openings its holes), not every region.
    assert_eq!(json["features"][1]["profiles"], serde_json::json!({"type": "all"}));
    assert_eq!(json["features"][3]["profiles"], serde_json::json!({"type": "curves", "loops": [["l1", "l2", "l3", "l4", "l5"]]}));
    // The outlines' and openings' sides are dimensioned, as `outline_<a>_<i>_len` and
    // `cutout_<n>_<i>_len`.
    let names: Vec<&str> = json["params"].as_array().expect("params").iter().map(|p| p["name"].as_str().expect("name")).collect();
    assert!(names.iter().any(|n| n.starts_with("outline_x_") && n.ends_with("_len")), "{names:?}");
    assert!(names.contains(&"cutout_1_1_len") && names.contains(&"cutout_2_1_len"), "the openings are dimensioned too: {names:?}");
}

/// The design: one sketch and extrusion per outline, the first a new body and the next
/// intersecting it, and a move to the part's place, driven by mesh2cad's names.
#[test]
fn writes_an_intersection_of_extrusions() {
    let Recognition::Combined { spec, .. } = recognize(&combined()) else { panic!("not combined") };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [1.0, 2.0, 3.0]).to_json()).expect("json");
    let names: Vec<&str> = json["params"].as_array().expect("params").iter().map(|p| p["name"].as_str().expect("name")).collect();
    // mesh2cad's names for the extrusions come first; the outlines' driving sides follow, as
    // `outline_z_<i>_len` for the plate seen from above and `outline_x_<i>_len` for the ramp,
    // its slanted side carrying `outline_x_<i>_angle`.
    assert_eq!(&names[..4], ["extrude_z_len", "extrude_z_0", "extrude_x_len", "extrude_x_0"]);
    assert!(names.iter().any(|n| n.starts_with("outline_z_") && n.ends_with("_len")), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("outline_x_") && n.ends_with("_len")), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("outline_x_") && n.ends_with("_angle")), "{names:?}");
    let features = json["features"].as_array().expect("features");
    let constraints = |k: usize| features[k]["sketch"]["constraints"].as_array().expect("constraints");
    assert!(constraints(0).iter().filter(|c| c["type"] == "length").count() >= 2, "the Z outline's driving sides carry Lengths");
    assert_eq!(constraints(2).iter().filter(|c| c["type"] == "angle").count(), 1, "the ramp's slanted side carries the Angle");
    let kinds: Vec<(&str, &str)> =
        features.iter().map(|f| (f["type"].as_str().expect("type"), f["operation"].as_str().unwrap_or(""))).collect();
    assert_eq!(kinds, [("sketch", ""), ("extrude", "new_body"), ("sketch", ""), ("extrude", "intersect"), ("move", "")]);
    assert_eq!(features[0]["plane"]["name"], "XY");
    assert_eq!(features[2]["plane"]["name"], "YZ");
    assert_eq!(features[3]["extent"]["distance"], "extrude_x_len");
    // Along Y (no outline of its own) the base's `base_cy - base_y / 2` places the part (roadmap 8.1).
    assert_eq!(features[4]["translate"], serde_json::json!(["extrude_x_0", "base_cy - base_y / 2", "extrude_z_0"]));
    let value = |name: &str| {
        json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"))
    };
    assert_eq!(value("base_y"), Some("40 mm"));
    assert_eq!(value("base_cy"), Some("22 mm"));
}

/// The spec's volume follows the outlines it holds.
#[test]
fn volume_of_a_spec() {
    let spec = CombinedSpec {
        size: [60.0, 40.0, 30.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::X,
            outline: RAMP.to_vec(),
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    assert!((spec.volume() - 950.0 * 60.0).abs() < 1e-6);
}

/// SolidCraft's plate under a ramp with a Ø6 hole through it along Z, a Ø4 one along X and a
/// Ø4 blind hole 10 deep into its front along Y: SolidCraft meshes the bores' walls with staggered
/// corners, tilted a little to every axis.
#[test]
fn recognises_round_holes() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-holes.stl"));
    let (spec, offset) = recognize_combined(&mesh).expect("combined");
    assert_eq!(offset, [0.0; 3]);
    let holes: Vec<(Axis, [f64; 2], f64, f64, f64)> = spec.holes.iter().map(|h| (h.axis, h.centre, h.d, h.from, h.to)).collect();
    assert_eq!(
        holes,
        [(Axis::X, [12.0, 15.0], 4.0, 0.0, 60.0), (Axis::Y, [10.0, -8.0], 4.0, 0.0, 10.0), (Axis::Z, [50.0, 5.0], 6.0, 0.0, 30.0)]
    );
    // The outlines are the plate's and the ramp's again, their openings now holes.
    assert_eq!(spec.extrusions.iter().map(|e| (e.axis, e.cutouts.len())).collect::<Vec<_>>(), [(Axis::Z, 0), (Axis::X, 0)]);
    assert_eq!(spec.cuts.len(), 0);
    // 37 000 less π 3² 30, π 2² 60 and π 2² 10, as SolidCraft measures it.
    assert!((spec.volume() - 35_272.124_040_525_61).abs() < 1e-3, "{}", spec.volume());
    assert_eq!(spec.describe(), "A 60 x 40 x 30 mm part of outlines extruded along X and Z with 3 holes");
    // Cylinders cut out of the part in its own frame, driven by mesh2cad's names.
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [1.0, 2.0, 3.0]).to_json()).expect("json");
    let features = json["features"].as_array().expect("features");
    let cylinders: Vec<&serde_json::Value> = features.iter().filter(|f| f["type"] == "cylinder").collect();
    assert_eq!(cylinders.len(), 3);
    // The holes' positions anchor on the part's base (roadmap 8.1): along Y the box's
    // `base_cy`/`base_y`, along X and Z the outlines' `extrude_*_0`/`_len`.
    assert_eq!(cylinders[0]["base"], serde_json::json!(["-1", "hole_1_y - (base_cy - base_y / 2)", "hole_1_z - extrude_z_0"]));
    assert_eq!(cylinders[0]["height"], "extrude_x_len + 2");
    assert_eq!(cylinders[1]["base"], serde_json::json!(["hole_2_x - extrude_x_0", "-1", "hole_2_z - extrude_z_0"]));
    assert_eq!(cylinders[1]["axis"], serde_json::json!([0.0, 1.0, 0.0]));
    assert_eq!(cylinders[1]["height"], "hole_2_depth + 1");
    assert_eq!(cylinders[2]["radius"], "hole_3_d / 2");
    assert!(cylinders.iter().all(|c| c["operation"] == "cut"));
    let value = |name: &str| json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
    assert_eq!(value("hole_1_y"), Some("base_cy - base_y / 2 + 12 mm".into()));
    assert_eq!(value("hole_1_z"), Some("extrude_z_0 + extrude_z_len / 2".into()));
    assert_eq!(value("hole_2_depth"), Some("10 mm".into()));
    assert_eq!(value("hole_2_x"), Some("extrude_x_0 + 10 mm".into()));
    assert_eq!(value("hole_2_z"), Some("extrude_z_0 + 8 mm".into()));
    assert_eq!(value("hole_3_x"), Some("extrude_x_0 + extrude_x_len - 10 mm".into()));
    assert_eq!(features.last().expect("move")["type"], "move");
}

/// A blind hole opening on the far face along its axis is drilled from that face, against it.
#[test]
fn blind_holes_from_the_far_face() {
    let spec = CombinedSpec {
        size: [20.0, 10.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![crate::recognize::CombinedHole {
            axis: Axis::Z,
            centre: [5.0, 5.0],
            d: 2.0,
            from: 6.0,
            to: 10.0,
            chamfer: [0.0; 2],
            taper: 0.0,
            mouth: [None; 2],
        }],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    // 2000 less π 1² 4, exactly: the part is as deep all over the hole.
    assert!((spec.volume() - (2000.0 - std::f64::consts::PI * 4.0)).abs() < 1e-9, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "cylinder").expect("hole").clone();
    assert_eq!(hole["base"][2], "extrude_z_len + 1");
    assert_eq!(hole["axis"], serde_json::json!([0.0, 0.0, -1.0]));
}

/// A 20 x 20 ramp, 20 high at X = 0 and 10 at X = 20, with a radius-9 bore through it along Z of
/// `sides` facets.
fn ramp_with_bore(sides: u32) -> Mesh {
    use std::f64::consts::TAU;
    let square = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let bore: Vec<[f64; 2]> =
        (0..sides).map(|i| f64::from(i) * TAU / f64::from(sides)).map(|t| [10.0 + 9.0 * t.cos(), 10.0 + 9.0 * t.sin()]).collect();
    let mut mesh = crate::synth::prism(&square, &[bore], 20.0, [0.0; 3]);
    for p in mesh.triangles.iter_mut().flatten() {
        if p[2] > 0.0 {
            p[2] = 20.0 - p[0] / 2.0;
        }
    }
    mesh
}

/// A bore ending in the ramp's slope is no round hole yet (seen across it, it covers no
/// rectangle): it stays the opening its facets make, exactly.
#[test]
fn a_bore_into_a_slope_stays_an_opening() {
    let mesh = ramp_with_bore(12);
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    assert_eq!(spec.holes.len(), 0);
    assert_eq!(spec.outline(Axis::Z).map(<[[f64; 2]]>::len), Some(4));
    assert_eq!(spec.extrusions.iter().map(|e| e.cutouts.iter().map(Vec::len).sum::<usize>()).sum::<usize>(), 12);
    // (Its corners rounded to micrometres, as every outline's are.)
    assert!((spec.volume() - mesh.volume()).abs() < 0.2, "{} vs {}", spec.volume(), mesh.volume());
}

/// Roadmap 3.12: two round holes crossing inside a combined part. The volume takes the crossing
/// once (two equal cylinders of radius r at right angles cross in a lens of 16 r^3 / 3), and the
/// design cuts one cylinder per hole.
#[test]
fn crossing_holes_take_the_crossing_once() {
    use crate::recognize::{CombinedHole, Extrusion};
    let spec = CombinedSpec {
        size: [40.0, 30.0, 20.0],
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![
            CombinedHole {
                axis: Axis::X,
                centre: [15.0, 10.0],
                d: 8.0,
                from: 0.0,
                to: 40.0,
                chamfer: [0.0; 2],
                taper: 0.0,
                mouth: [None; 2],
            },
            CombinedHole {
                axis: Axis::Z,
                centre: [20.0, 15.0],
                d: 8.0,
                from: 0.0,
                to: 20.0,
                chamfer: [0.0; 2],
                taper: 0.0,
                mouth: [None; 2],
            },
        ],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let pi = std::f64::consts::PI;
    let want = 40.0 * 30.0 * 20.0 - pi * 16.0 * 40.0 - pi * 16.0 * 20.0 + 16.0 * 4.0f64.powi(3) / 3.0;
    assert!((spec.volume() - want).abs() < 1e-6, "{} vs {want}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let cylinders: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cylinder").collect();
    assert_eq!(cylinders.len(), 2);
    assert!(cylinders.iter().all(|c| c["operation"] == "cut"));
    let names: Vec<&str> = json["params"].as_array().expect("params").iter().map(|p| p["name"].as_str().expect("name")).collect();
    assert!(names.contains(&"hole_1_d") && names.contains(&"hole_2_d"), "{names:?}");
}

/// A closed 40 x 30 x 20 box with two radius-3 bores crossing at its middle: one along X at
/// (y, z) = (15, 10), one along Z at (x, y) = (20, 15). Each wall is trimmed where the other
/// bore's cylinder runs through it, and the two walls share the intersection curve's corners
/// bit for bit, so the mesh closes.
fn box_with_crossing_bores() -> Mesh {
    use std::f64::consts::TAU;
    const N: usize = 16;
    let r = 3.0;
    let sn: Vec<f64> = (0..N).map(|i| (i as f64 * TAU / N as f64).sin()).collect();
    let cs: Vec<f64> = (0..N).map(|i| (i as f64 * TAU / N as f64).cos()).collect();
    let ring_x = |i: usize, x: f64| [x, 15.0 + r * cs[i], 10.0 + r * sn[i]];
    let ring_z = |j: usize, z: f64| [20.0 + r * cs[j], 15.0 + r * sn[j], z];
    // The X wall's gap at angle i is |x - 20| < r*|sin|; its boundary corners lie on the Z
    // wall's gap boundary (|z - 10| < r*|cos| at angle j). Patch the Z wall with those corners,
    // computed from the X table, so both walls share them bit for bit.
    let mut z_patch: Vec<(usize, f64, [f64; 3])> = Vec::new();
    for (i, &s) in sn.iter().enumerate() {
        if s.abs() < 1e-12 {
            continue;
        }
        for x in [20.0 + r * s.abs(), 20.0 - r * s.abs()] {
            let c = [x, 15.0 + r * cs[i], 10.0 + r * s];
            for j in 0..N {
                for s in [1.0, -1.0] {
                    let z = 10.0 + s * r * cs[j].abs();
                    let b = [20.0 + r * cs[j], 15.0 + r * sn[j], z];
                    if (0..3).all(|k| (b[k] - c[k]).abs() < 1e-9) {
                        z_patch.push((j, z, c));
                    }
                }
            }
        }
    }
    let mut t: Vec<[[f64; 3]; 3]> = Vec::new();
    // The six faces: the X bore opens on the x faces, the Z bore on the z faces, the y faces are solid.
    let yz = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]];
    let xz = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]];
    let xy = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]];
    let mouth_x: Vec<[f64; 2]> = (0..N).map(|i| [15.0 + r * cs[i], 10.0 + r * sn[i]]).collect();
    let mouth_z: Vec<[f64; 2]> = (0..N).map(|j| [20.0 + r * cs[j], 15.0 + r * sn[j]]).collect();
    for [a, b, c] in crate::synth::triangulate(&yz, &[mouth_x]) {
        t.push([[0.0, a[0], a[1]], [0.0, c[0], c[1]], [0.0, b[0], b[1]]]); // x = 0, normal -x
        t.push([[40.0, a[0], a[1]], [40.0, b[0], b[1]], [40.0, c[0], c[1]]]); // x = 40, normal +x
    }
    for [a, b, c] in crate::synth::triangulate(&xz, &[]) {
        t.push([[a[0], 0.0, a[1]], [b[0], 0.0, b[1]], [c[0], 0.0, c[1]]]); // y = 0, normal -y
        t.push([[a[0], 30.0, a[1]], [c[0], 30.0, c[1]], [b[0], 30.0, b[1]]]); // y = 30, normal +y
    }
    for [a, b, c] in crate::synth::triangulate(&xy, &[mouth_z]) {
        t.push([[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]); // z = 0, normal -z
        t.push([[a[0], a[1], 20.0], [b[0], b[1], 20.0], [c[0], c[1], 20.0]]); // z = 20, normal +z
    }
    // The X bore's wall, trimmed where the Z bore's cylinder runs through it: each strip between
    // angles i and i+1 ends at its own two gap stations, so the gap's boundary edge from the
    // corner at i to the corner at i+1 is shared with the Z wall's strip.
    for i in 0..N {
        let j = (i + 1) % N;
        let (gi, gj) = (r * sn[i].abs(), r * sn[j].abs());
        let (a, b) = (ring_x(i, 0.0), ring_x(j, 0.0));
        let (d, c) = (ring_x(i, 20.0 - gi), ring_x(j, 20.0 - gj));
        t.push([b, a, d]);
        t.push([b, d, c]);
        let (a2, b2) = (ring_x(i, 20.0 + gi), ring_x(j, 20.0 + gj));
        let (d2, c2) = (ring_x(i, 40.0), ring_x(j, 40.0));
        t.push([b2, a2, d2]);
        t.push([b2, d2, c2]);
    }
    // The Z bore's wall, trimmed where the X bore's cylinder runs through it, its gap's boundary
    // corners taken from the X wall's table.
    let at_z = |jj: usize, z: f64| {
        z_patch.iter().find(|(kk, sz, _)| *kk == jj && (*sz - z).abs() < 1e-12).map_or_else(|| ring_z(jj, z), |(_, _, p)| *p)
    };
    for j in 0..N {
        let k = (j + 1) % N;
        let (hj, hk) = (r * cs[j].abs(), r * cs[k].abs());
        let (a, b) = (at_z(j, 0.0), at_z(k, 0.0));
        let (d, c) = (at_z(j, 10.0 - hj), at_z(k, 10.0 - hk));
        t.push([b, a, d]);
        t.push([b, d, c]);
        let (a2, b2) = (at_z(j, 10.0 + hj), at_z(k, 10.0 + hk));
        let (d2, c2) = (at_z(j, 20.0), at_z(k, 20.0));
        t.push([b2, a2, d2]);
        t.push([b2, d2, c2]);
    }
    let mut mesh = Mesh::new(t);
    if mesh.volume() < 0.0 {
        for tr in &mut mesh.triangles {
            tr.swap(1, 2);
        }
    }
    mesh
}

/// Roadmap 3.12, end to end: a closed mesh of two crossing through-bores in a box is recognised
/// through `recognize_combined` — a transverse bore's silhouette rectangle must not swallow the
/// other bore's mouth (review finding).
#[test]
fn crossing_holes_in_a_closed_mesh_are_recognised() {
    let mesh = box_with_crossing_bores();
    assert!(mesh.volume() > 0.0, "{}", mesh.volume());
    // The fixture is a closed solid: the full pipeline's topology gate passes and reaches the
    // combined recogniser (review finding on the wall trimming).
    let found = recognize(&mesh);
    assert!(matches!(found, Recognition::Combined { .. }), "{found:?}");
    let (spec, offset) = recognize_combined(&mesh).expect("combined");
    assert_eq!(offset, [0.0; 3]);
    let holes: Vec<(Axis, [f64; 2], f64, f64, f64)> = spec.holes.iter().map(|h| (h.axis, h.centre, h.d, h.from, h.to)).collect();
    assert_eq!(holes, [(Axis::X, [15.0, 10.0], 6.0, 0.0, 40.0), (Axis::Z, [20.0, 15.0], 6.0, 0.0, 20.0)]);
    // Both bore mouths became holes, so the one outline left is the box's side again.
    assert_eq!(spec.extrusions.iter().map(|e| e.axis).collect::<Vec<_>>(), [Axis::Z]);
    // 24000 less both bores plus the lens (16 r^3 / 3) exactly once.
    let pi = std::f64::consts::PI;
    let want = 40.0 * 30.0 * 20.0 - pi * 9.0 * 40.0 - pi * 9.0 * 20.0 + 16.0 * 27.0 / 3.0;
    assert!((spec.volume() - want).abs() < 1e-6, "{} vs {want}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let cylinders: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cylinder").collect();
    assert_eq!(cylinders.len(), 2);
    assert!(cylinders.iter().all(|c| c["operation"] == "cut"));
    // The same box with x and y swapped: the bores then run along Y and Z, and the Y bore's
    // profile centre is (x, -z) — the covered mouth must still be found (review finding).
    let swapped = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[1], p[0], p[2]])).collect());
    let swapped = if swapped.volume() < 0.0 { Mesh::new(swapped.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect()) } else { swapped };
    let (spec2, _) = recognize_combined(&swapped).expect("combined");
    let holes2: Vec<(Axis, [f64; 2], f64)> = spec2.holes.iter().map(|h| (h.axis, h.centre, h.d)).collect();
    assert_eq!(holes2, [(Axis::Y, [15.0, -10.0], 6.0), (Axis::Z, [15.0, 20.0], 6.0)], "{holes2:?}");
}

/// A transverse bore's silhouette rectangle may cover a through bore's own mouth: the mouth is
/// restored as an opening with the bore's measured ring — but only for through bores, and the
/// coverage check runs in world coordinates, since a Y profile's second coordinate is -Z
/// (review findings on roadmap 3.12).
#[test]
fn covered_mouths_are_restored_for_through_bores_only() {
    use super::holes::Bore;
    use std::f64::consts::TAU;
    let ring = |cx: f64, cy: f64, r: f64| -> Vec<[f64; 2]> {
        (0..16).map(|i| f64::from(i) * TAU / 16.0).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
    };
    let size = [40.0, 30.0, 20.0];
    let tol = 1e-3;
    // A Z through-bore at (x, y) = (20, 15) and an X through-bore whose rectangle seen along Z
    // (its span along X by its diameter in Y) covers the Z mouth's centre.
    let z_bore = Bore {
        axis: Axis::Z,
        centre: [20.0, 15.0],
        r: 3.0,
        lo: 0.0,
        hi: 20.0,
        mouth: ring(20.0, 15.0, 3.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let x_bore = Bore {
        axis: Axis::X,
        centre: [15.0, 10.0],
        r: 3.0,
        lo: 0.0,
        hi: 40.0,
        mouth: ring(15.0, 10.0, 3.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let mut openings = Vec::new();
    super::keep_covered_mouths(Axis::Z, &[z_bore.clone(), x_bore.clone()], size, tol, &mut openings);
    assert_eq!(openings.len(), 1);
    assert!(z_bore.matches(&openings[0], 2.0 * tol));
    assert_eq!(openings[0].len(), 16, "the measured mouth ring, not invented corners");
    // A blind Z bore from the top (lo > 0) is no through bore: its mouth is not restored.
    let blind = Bore {
        axis: Axis::Z,
        centre: [20.0, 15.0],
        r: 3.0,
        lo: 15.0,
        hi: 20.0,
        mouth: ring(20.0, 15.0, 3.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let mut openings = Vec::new();
    super::keep_covered_mouths(Axis::Z, &[blind, x_bore], size, tol, &mut openings);
    assert_eq!(openings, Vec::<Vec<[f64; 2]>>::new());
    // A Y bore's profile centre is (x, -z): at world (x, z) = (20, 10) its mouth is covered by a
    // Z through-bore's rectangle, and the check must see that in world coordinates.
    let y_bore = Bore {
        axis: Axis::Y,
        centre: [20.0, -10.0],
        r: 3.0,
        lo: 0.0,
        hi: 30.0,
        mouth: ring(20.0, -10.0, 3.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let mut openings = Vec::new();
    super::keep_covered_mouths(Axis::Y, &[y_bore.clone(), z_bore.clone()], size, tol, &mut openings);
    assert_eq!(openings.len(), 1, "the Y bore's mouth at world z = 10 is covered");
    assert!(y_bore.matches(&openings[0], 2.0 * tol));
    // Unequal radii: the transverse rectangle clips only part of the larger mouth, leaving
    // crescent openings that do not match the bore — they are replaced by the full ring, not
    // appended (review finding).
    let small_x = Bore {
        axis: Axis::X,
        centre: [15.0, 5.0],
        r: 1.0,
        lo: 0.0,
        hi: 40.0,
        mouth: ring(15.0, 5.0, 1.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let crescent: Vec<[f64; 2]> = vec![[20.0, 12.0], [23.0, 15.0], [20.0, 18.0]];
    let mut openings = vec![crescent];
    super::keep_covered_mouths(Axis::Z, &[z_bore.clone(), small_x], size, tol, &mut openings);
    assert_eq!(openings.len(), 1, "the crescent is replaced, not appended");
    assert!(z_bore.matches(&openings[0], 2.0 * tol));
    // Offset crossing bores: the rectangle clips the mouth's edge without containing its
    // centre (r=1 X bore at (y, z) = (18, 10) vs. the r=3 Z mouth at (20, 15)) — disk/rectangle
    // intersection, not centre containment (review finding).
    let offset_x = Bore {
        axis: Axis::X,
        centre: [18.0, 10.0],
        r: 1.0,
        lo: 0.0,
        hi: 40.0,
        mouth: ring(18.0, 10.0, 1.0),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let mut openings = Vec::new();
    super::keep_covered_mouths(Axis::Z, &[z_bore.clone(), offset_x], size, tol, &mut openings);
    assert_eq!(openings.len(), 1, "an edge-clipped mouth is restored too");
    assert!(z_bore.matches(&openings[0], 2.0 * tol));
}

/// A closed 20 x 20 x 10 box with a radius-9 blind hole of `sides` facets drilled 9 deep into its
/// top: walls from the floor at Z = 1 up to the top.
fn box_with_blind_bore(sides: u32) -> Mesh {
    use std::f64::consts::TAU;
    let square = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let bore: Vec<[f64; 2]> =
        (0..sides).map(|i| f64::from(i) * TAU / f64::from(sides)).map(|t| [10.0 + 9.0 * t.cos(), 10.0 + 9.0 * t.sin()]).collect();
    let at = |p: [f64; 2], z: f64| [p[0], p[1], z];
    let mut t = Vec::new();
    for [a, b, c] in crate::synth::triangulate(&square, std::slice::from_ref(&bore)) {
        t.push([at(a, 10.0), at(b, 10.0), at(c, 10.0)]);
    }
    for [a, b, c] in crate::synth::triangulate(&square, &[]) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (square[i], square[(i + 1) % 4]);
        t.extend([[at(a, 0.0), at(b, 0.0), at(b, 10.0)], [at(a, 0.0), at(b, 10.0), at(a, 10.0)]]);
    }
    for [a, b, c] in crate::synth::triangulate(&bore, &[]) {
        t.push([at(a, 1.0), at(b, 1.0), at(c, 1.0)]);
    }
    let n = bore.len();
    for i in 0..n {
        let (p, q) = (bore[(i + 1) % n], bore[i]);
        t.extend([[at(p, 1.0), at(q, 1.0), at(q, 10.0)], [at(p, 1.0), at(q, 10.0), at(p, 10.0)]]);
    }
    Mesh::new(t)
}

/// A coarsely faceted bore holds less than its true circle: with 12 sides 5.7% less, past the 1%
/// a recognised part keeps; with 64 sides the hole is recognised.
#[test]
fn coarse_bores_keep_the_mesh() {
    let coarse = box_with_blind_bore(12);
    assert!(coarse.volume() > 0.0);
    let why = recognize_combined(&coarse).expect_err("refused");
    assert!(why.to_string().contains("too coarsely faceted"), "{why}");
    let (spec, _) = recognize_combined(&box_with_blind_bore(64)).expect("combined");
    let holes: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.centre, h.d, h.from, h.to)).collect();
    assert_eq!(holes, [(Axis::Z, [10.0, 10.0], 18.0, 1.0, 10.0)]);
}

/// Roadmap 5.4: a combined part's walls are measured per extrusion, labelled `extrude <a> side
/// <i>`, its blind cuts' `extrude <a> cut <n> side <i>`, its holes' `extrude <a> hole <n>` — in
/// each extrusion's own axis frame.
#[test]
fn deviations_are_reported_per_extrusion() {
    let mesh = combined();
    let found = recognize(&mesh);
    let devs = crate::recognize::deviations(&mesh, &found);
    let labels: Vec<&str> = devs.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("extrude z side")), "{labels:?}");
    assert!(labels.iter().any(|l| l.starts_with("extrude x side")), "{labels:?}");
    for (l, d) in &devs {
        assert!(*d < 0.01, "{l}: {d}");
    }

    // A box cut along X and a triangular notch along Y are reported as cut walls.
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-cuts.stl"));
    let found = recognize(&mesh);
    let devs = crate::recognize::deviations(&mesh, &found);
    let labels: Vec<&str> = devs.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("extrude x cut 1 side")), "{labels:?}");
    assert!(labels.iter().any(|l| l.starts_with("extrude y cut 2 side")), "the Y cut is cut 2 design-wide: {labels:?}");

    // Openings are numbered design-wide across axes (`cutout_<n>_*`), so the report's
    // `cut-out <n>` labels match the editable parameters: the Y opening is cut-out 2 here.
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-windows.stl"));
    let found = recognize(&mesh);
    let devs = crate::recognize::deviations(&mesh, &found);
    let labels: Vec<&str> = devs.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("extrude x cut-out 1, side")), "{labels:?}");
    assert!(labels.iter().any(|l| l.starts_with("extrude y cut-out 2, side")), "{labels:?}");

    // The staggered, slightly tilted bore corners of combined-holes.stl are measured against
    // their circles: the holes' labels carry a real deviation, not zero.
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-holes.stl"));
    let found = recognize(&mesh);
    let devs = crate::recognize::deviations(&mesh, &found);
    let labels: Vec<&str> = devs.iter().map(|(l, _)| l.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("extrude z hole")), "{labels:?}");
    let hole = devs.iter().find(|(l, _)| l.starts_with("extrude z hole")).expect("a z hole");
    assert!(hole.1 > 0.0 && hole.1 < 0.1, "the bore's tilt: {hole:?}");
}

/// In the per-extrusion deviation report only vertical facets' edges are sampled, so a blind
/// bore's floor fan (horizontal, its diagonals with both ends on the bore's circle) is not
/// measured against the bore (codex finding on #86).
#[test]
fn blind_bores_floor_fan_is_not_measured_against_the_bore() {
    let mesh = box_with_blind_bore(64);
    let outline = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let circles = vec![(0usize, [10.0, 10.0], 9.0)];
    let devs = crate::plate::walls_deviations(&mesh, &outline, &[], &[], &[], &circles, 0, (0.0, 10.0), "extrude z");
    let hole = devs.iter().find(|(l, _)| l.contains("hole 1")).unwrap_or_else(|| panic!("the bore is measured: {devs:?}"));
    // The 64-gon's wall chords bow inward by their sagitta; the floor's diagonals (~8.5 mm) must
    // not appear.
    let sagitta = 9.0 * (1.0 - (std::f64::consts::PI / 64.0).cos());
    assert!(hole.1 < 0.05, "the bore measures its wall chords' sagitta {sagitta}, not the floor's diagonals: {hole:?}");
}

/// Roadmap 8.1: a combined part's holes and cuts anchor on its base — the outlines' extrude
/// parameters along their axes, the bounding box's `base_<a>`/`base_c<a>` along the rest — and
/// the move follows them, so a centred hole stays centred and a cut opening on a face starts at
/// that face.
#[test]
fn positions_follow_the_base() {
    use crate::recognize::{CombinedHole, Cut, Extrusion};
    let spec = CombinedSpec {
        size: [60.0, 40.0, 30.0],
        extrusions: vec![
            Extrusion {
                axis: Axis::Z,
                outline: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
                cutouts: vec![],
                arcs: vec![],
                cutout_arcs: Vec::new(),
            },
            Extrusion {
                axis: Axis::X,
                outline: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 40.0], [0.0, 40.0]],
                cutouts: vec![],
                arcs: vec![],
                cutout_arcs: Vec::new(),
            },
        ],
        curved_cuts: Vec::new(),
        cuts: vec![Cut {
            axis: Axis::Y,
            outline: vec![[10.0, -20.0], [30.0, -20.0], [30.0, -10.0], [10.0, -10.0]],
            from: 0.0,
            to: 8.0,
            islands: vec![],
        }],
        holes: vec![CombinedHole {
            axis: Axis::Z,
            centre: [30.0, 20.0],
            d: 6.0,
            from: 0.0,
            to: 30.0,
            chamfer: [0.0; 2],
            taper: 0.0,
            mouth: [None; 2],
        }],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [1.0, 2.0, 3.0]).to_json()).expect("json");
    let params = json["params"].as_array().expect("params");
    let value = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    // Y has no outline of its own: the bounding box's base is written along it.
    assert_eq!(value("base_y"), Some("40 mm"));
    assert_eq!(value("base_cy"), Some("22 mm"));
    // The through hole sits on the base's middle along both axes it crosses.
    assert_eq!(value("hole_1_x"), Some("extrude_x_0 + extrude_x_len / 2"));
    assert_eq!(value("hole_1_y"), Some("base_cy"));
    // The cut opens on the box's front face along Y: its start is the base's low side, and stays
    // driven by `cut_1_0` less the move's start.
    assert_eq!(value("cut_1_0"), Some("base_cy - base_y / 2"));
    let cut =
        json["features"].as_array().expect("features").iter().find(|f| f["type"] == "extrude" && f["operation"] == "cut").expect("a cut");
    assert_eq!(cut["extent"]["start_offset"], "cut_1_0 - (base_cy - base_y / 2)");
    let move_ = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "move").expect("a move");
    assert_eq!(move_["translate"], serde_json::json!(["extrude_x_0", "base_cy - base_y / 2", "extrude_z_0"]));
    // Every expression names only parameters written before it, as `parameters.add` needs.
    for (i, p) in params.iter().enumerate() {
        for word in p["expr"]
            .as_str()
            .expect("expr")
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| w.starts_with(char::is_alphabetic))
        {
            if word != "mm" && word != "deg" {
                assert!(params[..i].iter().any(|q| q["name"] == word), "{} uses {word} before it is written", p["name"]);
            }
        }
    }
}

/// A 30 x 20 x 10 box with a radius-3 bore along Z at (8, 10), a 45° chamfer `cz` deep on its
/// mouth in the bottom face, and a radius-1.5 bore along X at y = 4, z = 5, a 45° chamfer `cx`
/// deep on its mouth in the +X face: each bore of `sides` facets.
fn box_with_chamfered_bores(sides: u32, cz: f64, cx: f64) -> Mesh {
    use std::f64::consts::TAU;
    let ring = |c: [f64; 2], r: f64| -> Vec<[f64; 2]> {
        (0..sides).map(|i| f64::from(i) * TAU / f64::from(sides)).map(|t| [c[0] + r * t.cos(), c[1] + r * t.sin()]).collect()
    };
    let (zc, xc) = ([8.0, 10.0], [4.0, 5.0]);
    let mut t: Vec<[crate::mesh::Vec3; 3]> = Vec::new();
    // A face from 2D triangles, flipped where its 2D frame faces inward.
    let mut face = |tris: Vec<[[f64; 2]; 3]>, at: &dyn Fn([f64; 2]) -> crate::mesh::Vec3, flip: bool| {
        for [a, b, c] in tris {
            t.push(if flip { [at(a), at(c), at(b)] } else { [at(a), at(b), at(c)] });
        }
    };
    let xy = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]];
    let yz = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let tri = crate::synth::triangulate;
    face(tri(&xy, &[ring(zc, 3.0)]), &|p| [p[0], p[1], 10.0], false);
    face(tri(&xy, &[ring(zc, 3.0 + cz)]), &|p| [p[0], p[1], 0.0], true);
    face(tri(&yz, &[ring(xc, 1.5)]), &|p| [0.0, p[0], p[1]], true);
    face(tri(&yz, &[ring(xc, 1.5 + cx)]), &|p| [30.0, p[0], p[1]], false);
    // The faces along Y: y = 0 (outward -Y) and y = 20.
    let xz = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]];
    face(tri(&xz, &[]), &|p| [p[0], 0.0, p[1]], false);
    face(tri(&xz, &[]), &|p| [p[0], 20.0, p[1]], true);
    // The walls: each band from ring `lo` at `a` to ring `hi` at `b` along the bore's axis, facing it.
    let mut band = |lo: &[[f64; 2]], hi: &[[f64; 2]], a: f64, b: f64, at: &dyn Fn([f64; 2], f64) -> crate::mesh::Vec3| {
        let n = lo.len();
        for i in 0..n {
            let j = (i + 1) % n;
            t.push([at(lo[j], a), at(lo[i], a), at(hi[i], b)]);
            t.push([at(lo[j], a), at(hi[i], b), at(hi[j], b)]);
        }
    };
    let along_z = |p: [f64; 2], z: f64| [p[0], p[1], z];
    band(&ring(zc, 3.0 + cz), &ring(zc, 3.0), 0.0, cz, &along_z);
    band(&ring(zc, 3.0), &ring(zc, 3.0), cz, 10.0, &along_z);
    // Along X the ring is in (y, z), counter-clockwise seen from +X as from +Z.
    let along_x = |p: [f64; 2], x: f64| [x, p[0], p[1]];
    band(&ring(xc, 1.5), &ring(xc, 1.5), 0.0, 30.0 - cx, &along_x);
    band(&ring(xc, 1.5), &ring(xc, 1.5 + cx), 30.0 - cx, 30.0, &along_x);
    Mesh::new(t)
}

/// mesh2cad's `hole_<n>_chamfer`: a 45° chamfer on a hole's mouth, where it opens on the box's
/// face, is a cone cut from that face — at the low end (the bed side, as on Prusa's printed parts)
/// and at the high end.
#[test]
fn chamfered_hole_mouths() {
    let mesh = box_with_chamfered_bores(64, 1.0, 0.5);
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let holes: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.centre, h.d, h.from, h.to, h.chamfer)).collect();
    assert_eq!(holes, [(Axis::X, [4.0, 5.0], 3.0, 0.0, 30.0, [0.0, 0.5]), (Axis::Z, [8.0, 10.0], 6.0, 0.0, 10.0, [1.0, 0.0])]);
    // 6000 less the bores and the cones round their mouths, true circles.
    let pi = std::f64::consts::PI;
    let expected = 6000.0 - pi * 9.0 * 10.0 - pi * 2.25 * 30.0 - pi * (3.0 + 1.0 / 3.0) - pi * 0.25 * (1.5 + 0.5 / 3.0);
    assert!((spec.volume() - expected).abs() < 1e-6, "{} vs {expected}", spec.volume());
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let cones: Vec<&serde_json::Value> = json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cone").collect();
    assert_eq!(cones.len(), 2);
    // From 1 mm outside the +X face, inward, 1 mm wider there.
    // (A box: along X the bounding box's length.)
    assert_eq!(cones[0]["base"][0], "base_x + 1");
    assert_eq!(cones[0]["axis"], serde_json::json!([-1.0, 0.0, 0.0]));
    assert_eq!(cones[0]["radius"], "hole_1_d / 2 + hole_1_chamfer + 1");
    assert_eq!(cones[0]["top_radius"], "hole_1_d / 2");
    assert_eq!(cones[0]["height"], "hole_1_chamfer + 1");
    assert_eq!(cones[1]["base"][2], "-1");
    assert_eq!(cones[1]["axis"], serde_json::json!([0.0, 0.0, 1.0]));
    assert!(cones.iter().all(|c| c["operation"] == "cut"));
    let value = |name: &str| json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
    assert_eq!(value("hole_1_chamfer"), Some("0.5 mm".into()));
    assert_eq!(value("hole_2_chamfer"), Some("1 mm".into()));
}

/// A cone round a bore that does not reach the box's face is no chamfer of it: the part stays
/// refused for its tilted faces.
#[test]
fn a_chamfer_short_of_the_face_is_refused() {
    let mut mesh = box_with_chamfered_bores(64, 1.0, 0.5);
    // Lift the bottom face's ring and the cone off the face: the bottom is no longer flat there.
    for p in mesh.triangles.iter_mut().flatten() {
        if p[2] == 0.0 && (p[0] - 8.0).hypot(p[1] - 10.0) <= 4.0 + 1e-9 {
            p[2] = 0.2;
        }
    }
    assert!(recognize_combined(&mesh).is_err());
}

/// A 30 x 20 x 10 box with a radius-3 bore along Z at (8, 10) and a 45° countersink `cz` deep on
/// its mouth in the bottom face, as a CSG modeller exports it: the cone's polygon is turned half a
/// side against the bore's, and the two meet along a staggered ring, each corner on the other
/// surface's chord (inside its circle), not on both circles.
fn box_with_csg_countersink(sides: u32, cz: f64) -> Mesh {
    use std::f64::consts::{PI, TAU};
    let n = sides as usize;
    let half = PI / f64::from(sides);
    let (c, r) = ([8.0, 10.0], 3.0);
    let at = |a: f64, rho: f64, z: f64| -> crate::mesh::Vec3 { [c[0] + rho * a.cos(), c[1] + rho * a.sin(), z] };
    let angle = |i: usize| f64::from(u32::try_from(i % n).expect("side")) * TAU / f64::from(sides);
    let ring = |rho: f64, phase: f64| -> Vec<[f64; 2]> {
        (0..n).map(|i| angle(i) + phase).map(|a| [c[0] + rho * a.cos(), c[1] + rho * a.sin()]).collect()
    };
    let mut t: Vec<[crate::mesh::Vec3; 3]> = Vec::new();
    let tri = crate::synth::triangulate;
    let xy = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]];
    for [a, b, d] in tri(&xy, &[ring(r, 0.0)]) {
        t.push([[a[0], a[1], 10.0], [b[0], b[1], 10.0], [d[0], d[1], 10.0]]);
    }
    for [a, b, d] in tri(&xy, &[ring(r + cz, half)]) {
        t.push([[a[0], a[1], 0.0], [d[0], d[1], 0.0], [b[0], b[1], 0.0]]);
    }
    let sides_of = |q: [[f64; 2]; 4], at: &dyn Fn([f64; 2]) -> crate::mesh::Vec3, flip: bool, t: &mut Vec<[crate::mesh::Vec3; 3]>| {
        for [a, b, d] in tri(&q, &[]) {
            t.push(if flip { [at(a), at(d), at(b)] } else { [at(a), at(b), at(d)] });
        }
    };
    let xz = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]];
    let yz = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    sides_of(xz, &|p| [p[0], 0.0, p[1]], false, &mut t);
    sides_of(xz, &|p| [p[0], 20.0, p[1]], true, &mut t);
    sides_of(yz, &|p| [0.0, p[0], p[1]], true, &mut t);
    sides_of(yz, &|p| [30.0, p[0], p[1]], false, &mut t);
    // Where the surfaces meet: `v` on the bore's corners (on the cone's chord), `m` on the cone's
    // corners (on the bore's chord).
    let v = |i: usize| at(angle(i), r, r + cz - r / half.cos());
    let m = |i: usize| at(angle(i) + half, r * half.cos(), r + cz - r * half.cos());
    let top = |i: usize| at(angle(i), r, 10.0);
    let cone = |i: usize| at(angle(i) + half, r + cz, 0.0);
    for i in 0..n {
        let j = i + 1;
        // The bore's side from corner i to i + 1, facing its axis.
        t.push([m(i), v(i), top(i)]);
        t.push([v(j), m(i), top(i)]);
        t.push([v(j), top(i), top(j)]);
        // The cone's side from corner i - 1 to i (round the bore's corner i).
        let k = i + n - 1;
        t.push([cone(i), cone(k), m(k)]);
        t.push([cone(i), m(k), v(i)]);
        t.push([cone(i), v(i), m(i)]);
    }
    Mesh::new(t)
}

/// A countersink as a CSG modeller exports it (see [`box_with_csg_countersink`]): the bore and its
/// 45° cone are found though their corners along the seam lie on the other's chords.
#[test]
fn a_csg_countersink_is_a_chamfered_hole() {
    let (bores, chamfers, rest) = countersink_parts(&box_with_csg_countersink(32, 1.5));
    assert_eq!(bores.len(), 1);
    assert_eq!(
        (bores[0].axis, bores[0].centre.map(|v| (v * 1e6).round() / 1e6), (bores[0].r * 1e6).round() / 1e6),
        (Axis::Z, [8.0, 10.0], 3.0)
    );
    assert!(bores[0].slack > 0.0);
    // The bore runs to the face now, the cone 1.5 deep under it.
    assert!(bores[0].lo.abs() < 1e-9 && (bores[0].hi - 10.0).abs() < 1e-9, "{:?}", bores[0]);
    assert!((chamfers[0][0] - 1.5).abs() < 1e-9 && chamfers[0][1] == 0.0, "{chamfers:?}");
    // Nothing tilted is left.
    assert!(rest.iter().all(|(_, n)| n.iter().any(|c| c.abs() <= super::PARALLEL)));
}

/// A facet: its corners and its unit normal.
type Facet = ([crate::mesh::Vec3; 3], crate::mesh::Vec3);

/// The bores and chamfers found in `mesh`, and the facets left.
fn countersink_parts(mesh: &Mesh) -> (Vec<super::holes::Bore>, Vec<[f64; 2]>, Vec<Facet>) {
    let facets: Vec<_> = mesh
        .triangles
        .iter()
        .map(|t| {
            let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
            let len = crate::mesh::length(n);
            (*t, n.map(|c| c / len))
        })
        .collect();
    let (mut bores, mut rest, _) = super::holes::find_bores(&facets, 1e-3);
    let (chamfers, _) = super::holes::find_chamfers(&mut bores, &mut rest, [30.0, 20.0, 10.0], 1e-3);
    (bores, chamfers, rest)
}

/// A seam corner off the chords (by more than the tolerance) is no faceted intersection: its
/// facets are left tilted, so the part stays refused.
#[test]
fn a_seam_off_the_chords_is_refused() {
    let mut mesh = box_with_csg_countersink(32, 1.5);
    // Push one seam corner on the bore's chord out across it.
    let seam =
        mesh.triangles.iter().flatten().find(|p| p[2] > 1.4 && p[2] < 1.6 && ((p[0] - 8.0).hypot(p[1] - 10.0) - 3.0).abs() > 1e-3).copied();
    let seam = seam.expect("a seam corner");
    for p in mesh.triangles.iter_mut().flatten() {
        if p.iter().zip(&seam).all(|(a, b)| (a - b).abs() < 1e-12) {
            p[0] += 0.05 * (seam[0] - 8.0);
            p[1] += 0.05 * (seam[1] - 10.0);
        }
    }
    let (_, _, rest) = countersink_parts(&mesh);
    assert!(rest.iter().any(|(_, n)| n.iter().all(|c| c.abs() > super::PARALLEL)), "the moved seam is taken");
}

/// A corner of the countersink's mouth moved inward off the cone (by 20 tolerances) is neither on
/// the cone nor on the seam: its facets are left tilted, so the part stays refused.
#[test]
fn a_mouth_corner_off_the_cone_is_refused() {
    let mut mesh = box_with_csg_countersink(32, 1.5);
    let mouth = mesh.triangles.iter().flatten().find(|p| p[2] == 0.0 && ((p[0] - 8.0).hypot(p[1] - 10.0) - 4.5).abs() < 1e-9).copied();
    let mouth = mouth.expect("a mouth corner");
    let k = 1.0 - 0.02 / 4.5;
    for p in mesh.triangles.iter_mut().flatten() {
        if p.iter().zip(&mouth).all(|(a, b)| (a - b).abs() < 1e-12) {
            p[0] = 8.0 + k * (mouth[0] - 8.0);
            p[1] = 10.0 + k * (mouth[1] - 10.0);
        }
    }
    let (_, _, rest) = countersink_parts(&mesh);
    assert!(rest.iter().any(|(_, n)| n.iter().all(|c| c.abs() > super::PARALLEL)), "the moved mouth corner is taken");
}

/// A needle facet (its corners within half the tolerance of a line) has no direction of its own:
/// one on the box's front face, its middle corner a rounding off it and so tilted to every axis,
/// does not refuse the part.
#[test]
fn a_needle_facet_does_not_tilt_the_part() {
    let mut mesh = box_with_chamfered_bores(64, 1.0, 0.5);
    mesh.triangles.push([[10.0, 0.0, 4.0], [10.500_085, -0.000_38, 4.499_915], [11.0, 0.0, 5.0]]);
    let got = recognize_combined(&mesh);
    assert!(got.is_ok(), "{:?}", got.err());
}

/// A 30 x 20 x 8 L along Y: a 2 mm plate from x = 0 to 20 and a block from x = 20 to 30, with a
/// radius-3 bore along Z through the plate at (`cx`, 10), a 45° countersink `cz` deep on its mouth
/// in the plate's top (inside the part's box) and a 45° chamfer `cb` deep on its mouth in the
/// bottom face (each ring of `sides` facets); `flip` mirrors the part along Z (the plate at the top,
/// the countersink in its underside).
fn plate_with_inner_countersink(sides: u32, cx: f64, cz: f64, cb: f64, flip: bool) -> Mesh {
    use std::f64::consts::TAU;
    let ring = |r: f64| -> Vec<[f64; 2]> {
        (0..sides).map(|i| f64::from(i) * TAU / f64::from(sides)).map(|t| [cx + r * t.cos(), 10.0 + r * t.sin()]).collect()
    };
    let mut t: Vec<[crate::mesh::Vec3; 3]> = Vec::new();
    let mut face = |tris: Vec<[[f64; 2]; 3]>, at: &dyn Fn([f64; 2]) -> crate::mesh::Vec3, flip: bool| {
        for [a, b, c] in tris {
            t.push(if flip { [at(a), at(c), at(b)] } else { [at(a), at(b), at(c)] });
        }
    };
    let tri = crate::synth::triangulate;
    let (r, plate) = (3.0, 2.0);
    face(tri(&[[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]], &[ring(r + cb)]), &|p| [p[0], p[1], 0.0], true);
    face(tri(&[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], &[ring(r + cz)]), &|p| [p[0], p[1], plate], false);
    face(tri(&[[20.0, 0.0], [30.0, 0.0], [30.0, 20.0], [20.0, 20.0]], &[]), &|p| [p[0], p[1], 8.0], false);
    // Across X: x = 0 (outward -X), the step at x = 20 (facing -X) and x = 30, in (y, z).
    face(tri(&[[0.0, 0.0], [20.0, 0.0], [20.0, plate], [0.0, plate]], &[]), &|p| [0.0, p[0], p[1]], true);
    face(tri(&[[0.0, plate], [20.0, plate], [20.0, 8.0], [0.0, 8.0]], &[]), &|p| [20.0, p[0], p[1]], true);
    face(tri(&[[0.0, 0.0], [20.0, 0.0], [20.0, 8.0], [0.0, 8.0]], &[]), &|p| [30.0, p[0], p[1]], false);
    // Across Y: the L in (x, z), at y = 0 (outward -Y) and y = 20.
    let l = [[0.0, 0.0], [30.0, 0.0], [30.0, 8.0], [20.0, 8.0], [20.0, plate], [0.0, plate]];
    face(tri(&l, &[]), &|p| [p[0], 0.0, p[1]], false);
    face(tri(&l, &[]), &|p| [p[0], 20.0, p[1]], true);
    // The bore's wall and the cones, each band from ring `lo` at `a` up to ring `hi` at `b`.
    let mut band = |lo: &[[f64; 2]], hi: &[[f64; 2]], a: f64, b: f64| {
        let n = lo.len();
        for i in 0..n {
            let j = (i + 1) % n;
            t.push([[lo[j][0], lo[j][1], a], [lo[i][0], lo[i][1], a], [hi[i][0], hi[i][1], b]]);
            t.push([[lo[j][0], lo[j][1], a], [hi[i][0], hi[i][1], b], [hi[j][0], hi[j][1], b]]);
        }
    };
    if cb > 0.0 {
        band(&ring(r + cb), &ring(r), 0.0, cb);
    }
    band(&ring(r), &ring(r), cb, plate - cz);
    band(&ring(r), &ring(r + cz), plate - cz, plate);
    if flip {
        for f in &mut t {
            for p in f.iter_mut() {
                p[2] = 8.0 - p[2];
            }
            f.swap(1, 2);
        }
    }
    Mesh::new(t)
}

/// A countersink whose mouth opens on a face inside the part's box (a plate's top below a taller
/// block): the cone is found where it ends, and written from that face.
#[test]
fn a_countersink_on_an_inner_face() {
    let mesh = plate_with_inner_countersink(64, 8.0, 0.8, 0.0, false);
    assert!(mesh.volume() > 0.0);
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let holes: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.d, h.from, h.to, h.chamfer)).collect();
    assert_eq!(holes, [(Axis::Z, 6.0, 0.0, 8.0, [0.0, 0.8])]);
    // Its mouth opens on the plate's top, 2 mm up.
    assert_eq!(spec.holes[0].mouth, [None, Some(2.0)]);
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let cones: Vec<&serde_json::Value> = json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cone").collect();
    assert_eq!(cones.len(), 1);
    // From 1 mm above the plate's top (all empty there), down into the hole.
    assert_eq!(cones[0]["base"][2], "hole_1_mouth + 1");
    assert_eq!(cones[0]["height"], "hole_1_chamfer + 1");
    assert_eq!(cones[0]["axis"], serde_json::json!([0.0, 0.0, -1.0]));
}

/// A countersink next to the taller block: its cone runs on above the mouth only as far as it
/// clears the block (a quarter millimetre misses it, half a millimetre would not).
#[test]
fn an_inner_countersink_beside_a_wall_runs_on_only_through_empty_space() {
    // The mouth's edge 0.4 mm from the block: 1 mm on the cone is 1 mm wider, ½ mm is ½ mm wider.
    let mesh = plate_with_inner_countersink(64, 20.0 - 3.8 - 0.4, 0.8, 0.0, false);
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    assert_eq!(spec.holes[0].mouth, [None, Some(2.0)]);
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let cone = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "cone").expect("cone").clone();
    assert_eq!(cone["base"][2], "hole_1_mouth + 0.25");
    assert_eq!(cone["radius"], "hole_1_d / 2 + hole_1_chamfer + 0.25");
}

/// A countersink in a plate's underside (the plate at the top of the part) with a chamfer on the
/// bore's mouth in the top face: the inner mouth is read once the top chamfer brings the bore's
/// other end to the box, whichever end comes first.
#[test]
fn an_inner_countersink_at_the_low_end_with_a_chamfer_on_the_box() {
    let mesh = plate_with_inner_countersink(64, 8.0, 0.8, 0.5, true);
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let holes: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.chamfer, h.mouth)).collect();
    assert_eq!(holes, [(Axis::Z, [0.8, 0.5], [Some(6.0), None])]);
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// The chamfers on SolidCraft's own export of a combined part (see docs/design-format.md): the
/// holes of `combined-holes.stl`, chamfered 0.5, 0.8 and 1 mm where they open on the box.
#[test]
fn chamfers_on_solidcrafts_export() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-chamfers.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let chamfers: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.chamfer)).collect();
    assert_eq!(chamfers, [(Axis::X, [0.5, 0.0]), (Axis::Y, [0.8, 0.0]), (Axis::Z, [1.0, 0.0])]);
    // As SolidCraft measures the source design.
    assert!((spec.volume() - 35_255.392_965).abs() < 1e-5, "{}", spec.volume());
}

/// SolidCraft's export of a stadium (60 x 20, round ends of radius 10) extruded along Z, cut by a
/// ramp seen along Y (see docs/design-format.md): the round ends are curved walls, meshed with
/// staggered corners, and become arc sides of the Z outline.
#[test]
fn curved_sides_on_solidcrafts_export() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-arcs.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    assert_eq!(spec.extrusions.iter().map(|e| e.axis).collect::<Vec<_>>(), [Axis::Z, Axis::Y]);
    let z = &spec.extrusions[0];
    let arcs: Vec<_> = z.arcs.iter().flatten().collect();
    assert_eq!(arcs.len(), 2, "{:?}", z.arcs);
    for arc in &arcs {
        assert_eq!(arc.r, 10.0);
        assert!(!arc.cw, "the round ends are convex");
    }
    let mut centres: Vec<[f64; 2]> = arcs.iter().map(|a| a.centre).collect();
    centres.sort_by(|p, q| p[0].total_cmp(&q[0]));
    assert_eq!(centres, [[10.0, 10.0], [50.0, 10.0]]);
    assert_eq!(from_lowest(&z.outline), [[10.0, 0.0], [50.0, 0.0], [50.0, 20.0], [10.0, 20.0]]);
    // As SolidCraft measures the source design.
    assert!((spec.volume() - 26_235.250_137).abs() < 1e-2, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let params = json["params"].as_array().expect("params");
    let value = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr"));
    assert_eq!(value("outline_z_arc_1_d"), Some("20 mm"));
    let sketch = &json["features"][0]["sketch"];
    assert_eq!(sketch["curves"].as_array().expect("curves").iter().filter(|c| c["type"] == "arc").count(), 2);
}

/// A curved wall that lies on no arc side of its axis's outline keeps the mesh.
#[test]
fn a_curved_wall_off_the_outline_is_refused() {
    use super::curves::CurvedWall;
    use crate::recognize::Extrusion;
    let spec = CombinedSpec {
        size: [60.0, 40.0, 30.0],
        extrusions: vec![Extrusion { axis: Axis::X, outline: RAMP.to_vec(), cutouts: vec![], arcs: vec![], cutout_arcs: Vec::new() }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let wall = |axis| CurvedWall { axis, centre: [10.0, 10.0], r: 5.0, facets: vec![] };
    // Along an axis without an outline.
    let err = super::with_arcs(spec.clone(), &[wall(Axis::Z)], 0.01).expect_err("refused");
    assert_eq!(err.id(), "reason.combined.curved");
    // Along the ramp's axis, whose outline has straight sides only.
    let err = super::with_arcs(spec, &[wall(Axis::X)], 0.01).expect_err("refused");
    assert_eq!(err.id(), "reason.combined.curved");
}

/// A rounded corner becomes its two tangent points and the arc side between them.
#[test]
fn rounded_corners_become_arc_sides() {
    let square = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let (corners, arcs) = super::rounded_to_arcs(&square, &[0.0, 2.0, 0.0, 0.0], &[None; 4], 0.01).expect("fits");
    let expected = [[0.0, 0.0], [18.0, 0.0], [20.0, 2.0], [20.0, 10.0], [0.0, 10.0]];
    assert_eq!(corners.len(), expected.len());
    assert!(corners.iter().zip(expected).all(|(p, q)| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9), "{corners:?}");
    let arc = arcs[1].expect("the rounding");
    assert!((arc.centre[0] - 18.0).abs() < 1e-9 && (arc.centre[1] - 2.0).abs() < 1e-9 && (arc.r - 2.0).abs() < 1e-9, "{arc:?}");
    assert!(!arc.cw);
    assert_eq!(arcs.iter().filter(|a| a.is_some()).count(), 1);
    // Roundings that overlap on a side do not fit.
    assert!(super::rounded_to_arcs(&square, &[0.0, 6.0, 6.0, 0.0], &[None; 4], 0.01).is_none());
}

/// The silhouette's fray along a curved wall's tangent extreme is dropped, real corners kept.
#[test]
fn unfrays_a_ragged_side() {
    let ring = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.004], [30.0, -0.003], [40.0, 0.0], [40.0, 10.0], [0.0, 10.0]];
    assert_eq!(super::curves::unfrayed(&ring, 0.01), [[0.0, 0.0], [40.0, 0.0], [40.0, 10.0], [0.0, 10.0]]);
    assert_eq!(super::curves::unfrayed(&ring, 0.0), ring);
}

/// SolidCraft's export of `combined-chamfers.stl`'s part with a 1 mm 45° taper under the floor of
/// its blind Y hole (mesh2cad's `chamfer_in`, see docs/design-format.md).
#[test]
fn tapers_under_blind_floors_on_solidcrafts_export() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-tapers.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let tapers: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.chamfer, h.taper)).collect();
    assert_eq!(tapers, [(Axis::X, [0.5, 0.0], 0.0), (Axis::Y, [0.8, 0.0], 1.0), (Axis::Z, [1.0, 0.0], 0.0)]);
    // As SolidCraft measures the source design.
    assert!((spec.volume() - 35_248.062_582).abs() < 1e-5, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let taper = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole2Taper").expect("the taper");
    assert_eq!(taper["base"][1], "hole_2_depth");
    assert_eq!(taper["top_radius"], "hole_2_d / 2 - hole_2_chamfer_in");
}

/// A taper under a blind hole opening on the high face starts `hole_<n>_depth` below it and
/// points back down the axis.
#[test]
fn a_taper_from_the_high_face_points_down() {
    use crate::recognize::{CombinedHole, Extrusion};
    let spec = CombinedSpec {
        size: [30.0, 20.0, 10.0],
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![CombinedHole {
            axis: Axis::Z,
            centre: [8.0, 10.0],
            d: 6.0,
            from: 4.0,
            to: 10.0,
            chamfer: [0.0; 2],
            taper: 1.0,
            mouth: [None; 2],
        }],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let whole = 30.0 * 20.0 * 10.0;
    let hole = std::f64::consts::PI * 9.0 * 6.0;
    let taper = std::f64::consts::PI / 3.0 * (9.0 + 6.0 + 4.0);
    assert!((spec.volume() - (whole - hole - taper)).abs() < 1e-2, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let taper = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1Taper").expect("the taper");
    assert_eq!(taper["base"][2], "extrude_z_len - hole_1_depth");
    assert_eq!(taper["axis"], serde_json::json!([0.0, 0.0, -1.0]));
}

/// SolidCraft's export of a part with a hexagonal nut trap from z = 6 up over a Z hole, a ring
/// engraved 0.8 deep in its bottom face around an island, and a slot across an X hole (see
/// docs/design-format.md).
#[test]
fn nut_traps_islands_and_broken_holes_on_solidcrafts_export() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-traps.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    // The X hole broken by the slot is one hole right through the part.
    let holes: Vec<_> = spec.holes.iter().map(|h| (h.axis, h.d, h.through(spec.size))).collect();
    assert_eq!(holes, [(Axis::X, 3.0, true), (Axis::Z, 3.0, true)]);
    let cuts: Vec<_> = spec.cuts.iter().map(|c| (c.axis, c.from, c.to, c.outline.len(), c.islands.len())).collect();
    assert_eq!(cuts, [(Axis::Z, 0.0, 0.8, 4, 1), (Axis::Z, 6.0, 20.0, 6, 0)]);
    assert_eq!(from_lowest(&spec.cuts[0].islands[0]), [[30.0, 6.0], [34.0, 6.0], [34.0, 10.0], [30.0, 10.0]]);
    // As SolidCraft measures the source design.
    assert!((spec.volume() - 20_051.163_470).abs() < 1e-2, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let params = json["params"].as_array().expect("params");
    assert!(params.iter().any(|p| p["name"] == "cut_1_island_1_1_len"), "the island is dimensioned");
    let cut = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1").expect("the engraving");
    assert_eq!(cut["profiles"]["loops"][0].as_array().expect("loop").len(), 4, "the outline's loop is the profile");
}

/// A cut's volume leaves its islands and the openings right through the part inside it, which
/// the part has lost already.
#[test]
fn volume_of_a_cut_with_an_island_over_a_through_hole() {
    use crate::recognize::{CombinedHole, Cut, Extrusion};
    let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![Extrusion { axis: Axis::Z, outline: square(0.0, 20.0), cutouts: vec![], arcs: vec![], cutout_arcs: Vec::new() }],
        curved_cuts: Vec::new(),
        cuts: vec![Cut { axis: Axis::Z, outline: square(2.0, 18.0), from: 8.0, to: 10.0, islands: vec![square(4.0, 6.0)] }],
        holes: vec![CombinedHole {
            axis: Axis::Z,
            centre: [12.0, 12.0],
            d: 2.0,
            from: 0.0,
            to: 10.0,
            chamfer: [0.0; 2],
            taper: 0.0,
            mouth: [None; 2],
        }],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let hole = std::f64::consts::PI * 10.0;
    let cut = (256.0 - 4.0) * 2.0 - std::f64::consts::PI * 2.0;
    assert!((spec.volume() - (4000.0 - hole - cut)).abs() < 1e-2, "{}", spec.volume());
}

/// A through hole in an island the cut leaves standing is no part of the cut.
#[test]
fn a_through_hole_in_an_island_is_not_taken_twice() {
    use crate::recognize::{CombinedHole, Cut, Extrusion};
    let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![Extrusion { axis: Axis::Z, outline: square(0.0, 20.0), cutouts: vec![], arcs: vec![], cutout_arcs: Vec::new() }],
        curved_cuts: Vec::new(),
        cuts: vec![Cut { axis: Axis::Z, outline: square(2.0, 18.0), from: 8.0, to: 10.0, islands: vec![square(8.0, 12.0)] }],
        holes: vec![CombinedHole {
            axis: Axis::Z,
            centre: [10.0, 10.0],
            d: 2.0,
            from: 0.0,
            to: 10.0,
            chamfer: [0.0; 2],
            taper: 0.0,
            mouth: [None; 2],
        }],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let hole = std::f64::consts::PI * 10.0;
    let cut = (256.0 - 16.0) * 2.0;
    assert!((spec.volume() - (4000.0 - hole - cut)).abs() < 1e-2, "{}", spec.volume());
}

// ---- Top-edge rounds and 45° chamfers on combined parts (roadmap 8.4) ----

use crate::geom2d::P2;
use crate::mesh::{Vec3, cross, sub};

/// The L plan, split at x = 30: the high half (x ≤ 30, top at z = 30) and the low half.
const L_PLAN: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
const HIGH: [[f64; 2]; 6] = [[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
const LOW: [[f64; 2]; 4] = [[30.0, 0.0], [60.0, 0.0], [60.0, 15.0], [30.0, 15.0]];

/// A quad as two triangles facing `outward` (the desired unit normal's direction).
fn quad(out: &mut Vec<[Vec3; 3]>, a: Vec3, b: Vec3, c: Vec3, d: Vec3, outward: Vec3) {
    let n = cross(sub(b, a), sub(c, a));
    let (t1, t2) = if crate::mesh::dot(n, outward) >= 0.0 { ([a, b, c], [a, c, d]) } else { ([a, c, b], [a, d, c]) };
    out.push(t1);
    out.push(t2);
}

/// A wall over the plan edge `p`→`q` from `z0` to `z1`, facing outward from the plan.
fn wall(out: &mut Vec<[Vec3; 3]>, p: P2, q: P2, z0: f64, z1: f64) {
    let at = |x: f64, y: f64, z: f64| [x, y, z];
    let outward = [q[1] - p[1], -(q[0] - p[0]), 0.0];
    quad(out, at(p[0], p[1], z0), at(q[0], q[1], z0), at(q[0], q[1], z1), at(p[0], p[1], z1), outward);
}

/// A flat face of the plan polygon `poly` at `z`, facing up (`up`) or down.
fn face(out: &mut Vec<[Vec3; 3]>, poly: &[P2], z: f64, up: bool) {
    let at = |p: P2| [p[0], p[1], z];
    for [a, b, c] in crate::synth::triangulate(poly, &[]) {
        let t = [at(a), at(b), at(c)];
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        out.push(if (n[2] > 0.0) == up { t } else { [t[0], t[2], t[1]] });
    }
}

/// A vertical wall whose plan is the polygon `profile` in (y, z) at `x`, facing `dir` (±X).
/// `fan` triangulates by a fan from the first corner (for convex profiles; the ear clipping in
/// `synth::triangulate` needs strictly convex corners and chokes on collinear chamfer points).
fn x_wall(out: &mut Vec<[Vec3; 3]>, x: f64, profile: &[P2], dir: f64, fan: bool) {
    let at = |p: P2| [x, p[0], p[1]];
    let tris: Vec<[P2; 3]> = if fan {
        (1..profile.len() - 1).map(|i| [profile[0], profile[i], profile[i + 1]]).collect()
    } else {
        crate::synth::triangulate(profile, &[])
    };
    for [a, b, c] in tris {
        let t = [at(a), at(b), at(c)];
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        out.push(if (n[0] > 0.0) == (dir > 0.0) { t } else { [t[0], t[2], t[1]] });
    }
}

/// The combined test part: the L plan, high (z = 30) for x <= 30, low (z = 10) for x > 30 — so
/// neither axis gives a prism — with a round of radius `r` (or a 45° chamfer when `chamfer`) on
/// the top edge along y = 40 over the arm (x in [0, 20], a full side of the Z outline).
fn stepped_l_top_edge(r: f64, chamfer: bool, segments: usize) -> Mesh {
    stepped_l_top_edge_impl(r, chamfer.then_some(45.0), segments)
}

/// The same with a chamfer at `angle` degrees from the face (roadmap 8.4's general angles);
/// `None` is a round.
fn stepped_l_top_edge_impl(r: f64, angle: Option<f64>, segments: usize) -> Mesh {
    let mut t: Vec<[Vec3; 3]> = Vec::new();
    let top = 30.0;
    let depth = match angle {
        Some(a) => r * a.to_radians().tan(),
        None => r,
    };
    // The band's profile in (y, z) at the treated edge y = 40: from the top tangent (40 - r, top)
    // to the wall tangent (40, top - depth) — a quarter circle (round) or the chamfer's line.
    let band = |i: usize| -> P2 {
        if let Some(a) = angle {
            let f = i as f64 / segments as f64;
            [40.0 - r + r * f, top - r * a.to_radians().tan() * f]
        } else {
            let th = std::f64::consts::FRAC_PI_2 * i as f64 / segments as f64;
            [40.0 - r + r * th.sin(), top - r + r * th.cos()]
        }
    };
    // The arm's cross-section in (y, z) at any x in [0, 20]: the rectangle up to the top, with the
    // band's corner — the band profile from the top tangent to the wall tangent.
    let mut section: Vec<P2> = vec![[0.0, 0.0], [40.0, 0.0]];
    section.extend((0..=segments).rev().map(band));
    section.push([0.0, top]);
    // Bottom, low top, high top (inset by r along y = 40).
    face(&mut t, &L_PLAN, 0.0, false);
    face(&mut t, &LOW, 10.0, true);
    let high_top: Vec<P2> = HIGH.iter().map(|&[x, y]| [x, if (y - 40.0).abs() < 1e-9 { 40.0 - r } else { y }]).collect();
    face(&mut t, &high_top, top, true);
    // The end face at x = 0 (the arm's cross-section) and the wall at x = 20 (y in [15, 40]),
    // both with the band's corner; the step wall at x = 30 is a plain rectangle.
    x_wall(&mut t, 0.0, &section, -1.0, angle.is_some());
    let mut arm_side: Vec<P2> = vec![[15.0, 0.0], [40.0, 0.0]];
    arm_side.extend((0..=segments).rev().map(band));
    arm_side.push([15.0, top]);
    x_wall(&mut t, 20.0, &arm_side, 1.0, angle.is_some());
    let step: Vec<P2> = vec![[0.0, 10.0], [15.0, 10.0], [15.0, top], [0.0, top]];
    x_wall(&mut t, 30.0, &step, 1.0, true);
    // The outer walls, split where the height changes; the treated edge y = 40, x in [0, 20] is
    // the band, below it a plain wall.
    wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, top - depth); // under the band
    wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, top);
    wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, 10.0);
    wall(&mut t, [60.0, 0.0], [60.0, 15.0], 0.0, 10.0);
    wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, 10.0);
    wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, top);
    // (the x = 20 wall y in [15, 40] is the arm_side face above, with the band's corner)
    // The band's surface over y = 40, x in [0, 20], along the band profile.
    for i in 0..segments {
        let (p0, p1) = (band(i), band(i + 1));
        let centre = [40.0 - r, top - r];
        let mid = [f64::midpoint(p0[0], p1[0]), f64::midpoint(p0[1], p1[1])];
        let outward = [0.0, mid[0] - centre[0], mid[1] - centre[1]];
        quad(&mut t, [0.0, p0[0], p0[1]], [0.0, p1[0], p1[1]], [20.0, p1[0], p1[1]], [20.0, p0[0], p0[1]], outward);
    }
    Mesh::new(t)
}

/// The treated top edge is the side of the Z outline along y = 40 from [0, 40] to [20, 40].
fn treated_side(spec: &CombinedSpec) -> usize {
    let z = spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline");
    let n = z.outline.len();
    (0..n)
        .find(|&i| {
            let (a, b) = (z.outline[i], z.outline[(i + 1) % n]);
            let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
            (mid[1] - 40.0).abs() < 1e-6 && mid[0] > 1.0 && mid[0] < 19.0
        })
        .expect("the treated side")
}

#[test]
fn recognises_a_top_edge_round_on_a_combined_part() {
    let mesh = stepped_l_top_edge(3.0, false, 16);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, offset } = found else { panic!("not combined: {found:?}") };
    assert_eq!(offset, [0.0; 3]);
    let t = spec.top_edge.as_ref().expect("a top-edge round");
    assert!(t.chamfer.is_none() && (t.r - 3.0).abs() < 1e-6, "{t:?}");
    assert_eq!(t.carried.iter().filter(|&&c| c).count(), 1);
    assert!(t.carried[treated_side(&spec)]);
    // The volume gate passed inside recognize; the treatment's volume is the strips'.
    let sharp = crate::combined::edges::edge_removed(
        3.0,
        None,
        spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline"),
        &t.carried,
    );
    assert!(
        sharp > 0.0 && (spec.volume() + sharp - mesh.volume()).abs() < 0.01 * mesh.volume(),
        "{} + {sharp} vs {}",
        spec.volume(),
        mesh.volume()
    );
    assert!(spec.describe().contains("3 mm round on one top edge"), "{}", spec.describe());
}

#[test]
fn recognises_a_top_edge_chamfer_on_a_combined_part() {
    let mesh = stepped_l_top_edge(2.5, true, 2);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge chamfer");
    assert!(t.chamfer.is_some() && (t.r - 2.5).abs() < 1e-6, "{t:?}");
    assert!(t.carried[treated_side(&spec)]);
    assert!(spec.describe().contains("2.5 mm chamfer on one top edge"), "{}", spec.describe());
}

/// The stepped L with a 45° chamfer of `c` on the arm's top edge along y = 40, interrupted by a
/// notch x in [5, 15], y in [37, 40], z in [20, 30] cut down from the top through that edge.
fn stepped_l_notched_chamfer(c: f64) -> Mesh {
    let mut t: Vec<[Vec3; 3]> = Vec::new();
    let top = 30.0;
    let (nx0, nx1, ny, nz) = (5.0, 15.0, 37.0, 20.0);
    let section: Vec<P2> = vec![[0.0, 0.0], [40.0, 0.0], [40.0, top - c], [40.0 - c, top], [0.0, top]];
    face(&mut t, &L_PLAN, 0.0, false);
    face(&mut t, &LOW, 10.0, true);
    let high_top: Vec<P2> = vec![
        [0.0, 0.0],
        [30.0, 0.0],
        [30.0, 15.0],
        [20.0, 15.0],
        [20.0, 40.0 - c],
        [nx1, 40.0 - c],
        [nx1, ny],
        [nx0, ny],
        [nx0, 40.0 - c],
        [0.0, 40.0 - c],
    ];
    face(&mut t, &high_top, top, true);
    x_wall(&mut t, 0.0, &section, -1.0, true);
    let arm_side: Vec<P2> = vec![[15.0, 0.0], [40.0, 0.0], [40.0, top - c], [40.0 - c, top], [15.0, top]];
    x_wall(&mut t, 20.0, &arm_side, 1.0, true);
    x_wall(&mut t, 30.0, &[[0.0, 10.0], [15.0, 10.0], [15.0, top], [0.0, top]], 1.0, true);
    // The wall along y = 40: below the notch over the arm's length, under the chamfer beside it.
    wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, nz);
    wall(&mut t, [20.0, 40.0], [nx1, 40.0], nz, top - c);
    wall(&mut t, [nx0, 40.0], [0.0, 40.0], nz, top - c);
    wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, top);
    wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, 10.0);
    wall(&mut t, [60.0, 0.0], [60.0, 15.0], 0.0, 10.0);
    wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, 10.0);
    wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, top);
    // The chamfer's two pieces either side of the notch.
    for (x0, x1) in [(0.0, nx0), (nx1, 20.0)] {
        quad(&mut t, [x0, 40.0 - c, top], [x0, 40.0, top - c], [x1, 40.0, top - c], [x1, 40.0 - c, top], [0.0, 1.0, 1.0]);
    }
    // The notch: its floor, its back wall and its two ends (the chamfered section's corner).
    face(&mut t, &[[nx0, ny], [nx1, ny], [nx1, 40.0], [nx0, 40.0]], nz, true);
    wall(&mut t, [nx1, ny], [nx0, ny], nz, top);
    let end: Vec<P2> = vec![[ny, nz], [40.0, nz], [40.0, top - c], [40.0 - c, top], [ny, top]];
    x_wall(&mut t, nx0, &end, 1.0, true);
    x_wall(&mut t, nx1, &end, -1.0, true);
    Mesh::new(t)
}

/// A chamfer a notch interrupts (Codex review of #265): where the notch's cut removes the
/// chamfer's wedge itself (its outline read from its floor, a rectangle), the treatment's volume
/// leaves the notch's width out. An outline read from the chamfered end walls lacks the wedge's corner and
/// gets it back, so the design chamfers the two pieces the notch leaves.
#[test]
fn a_chamfer_a_notch_interrupts_counts_its_wedge_once() {
    let mesh = stepped_l_notched_chamfer(2.5);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge chamfer");
    assert!(t.chamfer.is_some() && (t.r - 2.5).abs() < 1e-6, "{t:?}");
    assert!((t.cut_away - 10.0).abs() < 1e-6, "{t:?}");
    assert!((spec.volume() - mesh.volume()).abs() < 1e-3, "{} vs {}", spec.volume(), mesh.volume());
    // The same notch as a cut down from the top: its rectangle takes the wedge too.
    let h = 0.5_f64.sqrt();
    let band = super::edges::Band {
        facets: mesh
            .triangles
            .iter()
            .filter(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                (n[1] / crate::mesh::length(n) - h).abs() < 1e-6
            })
            .map(|t| (*t, [0.0, h, h]))
            .collect(),
        indices: Vec::new(),
    };
    assert_eq!(band.facets.len(), 4);
    let mut down = spec.clone();
    down.top_edge = None;
    down.cuts = vec![crate::recognize::Cut {
        axis: Axis::Z,
        outline: vec![[5.0, 37.0], [15.0, 37.0], [15.0, 40.0], [5.0, 40.0]],
        from: 20.0,
        to: 30.0,
        islands: Vec::new(),
    }];
    down.top_edge = super::edges::verify_band(&down, &band, 0.001, true).expect("the chamfer either side of the notch");
    let t = down.top_edge.as_ref().expect("a top-edge chamfer");
    assert!((t.cut_away - 10.0).abs() < 1e-6, "{t:?}");
    assert!((down.volume() - mesh.volume()).abs() < 1e-3, "{} vs {}", down.volume(), mesh.volume());
}

/// A cut past the crease that leaves the edge above it standing is no gap in the strip
/// (Codex review of #265): the edge there is untreated, so the band is refused.
#[test]
fn a_cut_below_the_crease_does_not_excuse_a_gap() {
    let mesh = stepped_l_notched_chamfer(2.5);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let h = 0.5_f64.sqrt();
    let band = super::edges::Band {
        facets: mesh
            .triangles
            .iter()
            .filter(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                (n[1] / crate::mesh::length(n) - h).abs() < 1e-6
            })
            .map(|t| (*t, [0.0, h, h]))
            .collect(),
        indices: Vec::new(),
    };
    let mut below = spec.clone();
    below.top_edge = None;
    below.cuts = vec![crate::recognize::Cut {
        axis: Axis::Z,
        outline: vec![[5.0, 37.0], [15.0, 37.0], [15.0, 40.0], [5.0, 40.0]],
        from: 20.0,
        to: 29.0,
        islands: Vec::new(),
    }];
    assert!(super::edges::verify_band(&below, &band, 0.001, true).is_err());
    // Nor one from the face down behind the strip, short of the edge.
    below.cuts[0].outline = vec![[5.0, 35.0], [15.0, 35.0], [15.0, 37.499], [5.0, 37.499]];
    below.cuts[0].to = 30.0;
    assert!(super::edges::verify_band(&below, &band, 0.001, true).is_err());
    // Nor two cuts that take the edge either side of a thin web between them (a web between
    // samples once passed): the gap is checked all along.
    let notch = |x0: f64, x1: f64| crate::recognize::Cut {
        axis: Axis::Z,
        outline: vec![[x0, 37.0], [x1, 37.0], [x1, 40.0], [x0, 40.0]],
        from: 20.0,
        to: 30.0,
        islands: Vec::new(),
    };
    below.cuts = vec![notch(5.0, 10.3), notch(10.5, 15.0)];
    assert!(super::edges::verify_band(&below, &band, 0.001, true).is_err());
}

/// The corner-overlap integral squares the cotangent (roadmap 8.4 review): with every side of a
/// 20 x 20 outline chamfered at 60° to a depth of 8 mm, g(t) = (v − t)·cot 60° and
/// ∫g²dt = v³cot²/3 — the removed volume is ≈ 1250.45 mm³, not ≈ 1083.88 (one factor of cot).
#[test]
fn the_chamfer_corner_overlap_squares_the_cotangent() {
    use crate::recognize::Extrusion;
    let square = Extrusion {
        axis: Axis::Z,
        outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
        cutouts: vec![],
        arcs: vec![],
        cutout_arcs: Vec::new(),
    };
    let all = vec![true; 4];
    let removed = crate::combined::edges::edge_removed(8.0, Some(60.0), &square, &all);
    assert!((removed - 1250.45).abs() < 0.1, "removed {removed}");
}

/// Every chamfer strip is verified against the one retained common angle (roadmap 8.4 review):
/// two opposite strips at 60° and 60.9° — within the old fixed one-degree slack — are
/// refused, because only one angle is emitted for every carried edge.
#[test]
fn chamfer_strips_at_differing_angles_are_refused() {
    use crate::recognize::Extrusion;
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: vec![],
        cut_edges: vec![],
    };
    let r = 2.0;
    let strip = |side_y: f64, outward_y: f64, deg: f64| -> ([Vec3; 3], Vec3) {
        let leg = r / deg.to_radians().tan();
        let p = |x: f64, off: f64, z: f64| [x, side_y + outward_y * off, z];
        let t = [p(0.0, 0.0, 10.0 - r), p(0.0, -leg, 10.0), p(20.0, -leg, 10.0)];
        let n = [0.0, outward_y * deg.to_radians().sin(), deg.to_radians().cos()];
        (t, n)
    };
    let band = super::edges::Band { facets: vec![strip(20.0, 1.0, 60.0), strip(0.0, -1.0, 60.9)], indices: vec![0, 1] };
    let why = super::edges::verify_band(&spec, &band, 0.001, true).expect_err("60.9° is not on the 60° plane");
    assert!(why.id().contains("top_edge_unsupported"), "{why:?}");
    let band = super::edges::Band { facets: vec![strip(20.0, 1.0, 60.0), strip(0.0, -1.0, 60.0)], indices: vec![0, 1] };
    let t = super::edges::verify_band(&spec, &band, 0.001, true).expect("one common angle").expect("a chamfer");
    assert!((t.chamfer.expect("chamfer") - 60.0).abs() < 0.5, "{t:?}");
    // An angle off the tenth-degree vote grid keeps its own value (Codex review of #265): the
    // vote's bucket picks the strips, their own angles give the plane.
    let band = super::edges::Band { facets: vec![strip(20.0, 1.0, 60.04), strip(0.0, -1.0, 60.04)], indices: vec![0, 1] };
    let t = super::edges::verify_band(&spec, &band, 0.001, true).expect("one common angle").expect("a chamfer");
    assert!((t.chamfer.expect("chamfer") - 60.04).abs() < 1e-9, "{t:?}");
}

/// A non-45° chamfer on a bottom edge swaps the legs (roadmap 8.4 review): SolidCraft measures
/// `distance` along the face facing up most — at a bottom edge the vertical side — so
/// `distance` is the depth and `distance2` the horizontal leg.
#[test]
fn a_bottom_edge_chamfer_at_a_general_angle_swaps_the_distances() {
    let top_mesh = stepped_l_top_edge_impl(2.5, Some(60.0), 1);
    let mesh = Mesh::new(top_mesh.triangles.iter().map(|t| [t[2], t[1], t[0]].map(|p| [p[0], p[1], 30.0 - p[2]])).collect());
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.bottom_edge.as_ref().expect("a bottom-edge chamfer");
    let angle = t.chamfer.expect("a chamfer, not a round");
    assert!((angle - 60.0).abs() < 2.0, "angle {angle}");
    let depth = 2.5 * (60.0_f64).to_radians().tan();
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let chamfer = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "chamfer").expect("a chamfer feature");
    let num = |name: &str| {
        json["params"]
            .as_array()
            .expect("params")
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("param {name}"))
            .get("expr")
            .and_then(|e| e.as_str())
            .expect("expr")
            .strip_suffix(" mm")
            .expect("mm")
            .parse::<f64>()
            .expect("number")
    };
    let d = num(chamfer["distance"].as_str().expect("name"));
    let d2 = num(chamfer["distance2"].as_str().expect("name"));
    assert!((d - depth).abs() < 0.01 && (d2 - 2.5).abs() < 0.01, "bottom chamfer: distance {d} (depth), distance2 {d2} (leg)");
}

/// A chamfer at an angle other than 45° (roadmap 8.4): recognised with its angle, and written
/// with the side-face leg as `distance2`.
#[test]
fn recognises_a_chamfer_at_a_general_angle() {
    let mesh = stepped_l_top_edge_impl(2.5, Some(60.0), 1);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge chamfer");
    let angle = t.chamfer.expect("a chamfer, not a round");
    assert!((angle - 60.0).abs() < 1.0, "angle {angle}");
    // `r` is the band's depth; the horizontal leg is r / tan(60°) = 2.5.
    let depth = 2.5 * (60.0_f64).to_radians().tan();
    assert!((t.r - depth).abs() < 1e-3, "{t:?}");
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let chamfer = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "chamfer").expect("a chamfer feature");
    assert!(chamfer["distance2"].is_string(), "distance2 set for a non-45° chamfer: {chamfer}");
    // distance/distance2 name parameters; their exprs are the legs: top-face leg (2.5) and
    // side-face depth (4.33).
    let param_expr = |name: &str| {
        json["params"]
            .as_array()
            .expect("params")
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("param {name}"))
            .get("expr")
            .and_then(|e| e.as_str())
            .expect("expr")
    };
    let num = |name: &str| param_expr(name).strip_suffix(" mm").expect("mm").parse::<f64>().expect("number");
    let d = num(chamfer["distance"].as_str().expect("name"));
    let d2 = num(chamfer["distance2"].as_str().expect("name"));
    assert!((d - 2.5).abs() < 0.01 && (d2 - depth).abs() < 0.01, "distance {d}, distance2 {d2}");
}

#[test]
fn writes_the_top_edge_treatment_as_a_fillet_or_chamfer_feature() {
    let mesh = stepped_l_top_edge(3.0, false, 16);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"FilletTop1"), "{names:?}");
    assert!(
        design.params.iter().any(|p| p.name == "top_fillet_r" && !p.model),
        "top_fillet_r in {:?}",
        design.params.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    let mesh = stepped_l_top_edge(2.5, true, 2);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let names: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"ChamferTop1"), "{names:?}");
}

#[test]
fn a_top_band_that_is_no_round_or_chamfer_is_refused() {
    // Two treated edges with different radii: one band, two values — no single round or chamfer.
    let mut mesh = stepped_l_top_edge(3.0, false, 16);
    // A second, deeper band along the x = 0 top edge (y ∈ [0, 40] at x = 0, z = 30): move its
    // facets down is hard; instead build a part whose band is an ellipse-ish arc: scale the
    // band's z by 1.5 so it is on no quarter cylinder and no 45° plane.
    mesh = Mesh::new(
        mesh.triangles
            .iter()
            .map(|t| {
                t.map(|p| {
                    if p[1] > 40.0 - 3.0 - 1e-9 && p[2] > 27.0 - 1e-9 && p[0] < 20.0 { [p[0], p[1], 27.0 + (p[2] - 27.0) * 1.5] } else { p }
                })
            })
            .collect(),
    );
    let found = recognize(&mesh);
    assert!(matches!(found, Recognition::Unrecognized { .. }), "{found:?}");
}

/// The treatment's volume is subtracted exactly once in the volume gate: a band that removes
/// more than 1% of the part still recognises (a double subtraction would fail the gate).
#[test]
fn a_large_top_edge_round_passes_the_volume_gate() {
    let mesh = stepped_l_top_edge(10.0, false, 16);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge round");
    assert!((t.r - 10.0).abs() < 1e-6, "{t:?}");
    let z_ext = spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline");
    let removed = crate::combined::edges::edge_removed(t.r, t.chamfer, z_ext, &t.carried);
    assert!(removed > 0.01 * mesh.volume(), "the treatment is over the 1% gate: {removed} vs {}", mesh.volume());
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// A treated top edge parallel to Y (not only to X) is recognised: the same part rotated 90°
/// about Z.
#[test]
fn a_top_edge_round_on_a_y_parallel_edge_is_recognised() {
    let mesh = stepped_l_top_edge(3.0, false, 16);
    let rot = |p: Vec3| [-p[1], p[0], p[2]];
    let rotated = Mesh::new(mesh.triangles.iter().map(|t| t.map(rot)).collect());
    let found = recognize(&rotated);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge round");
    assert!(t.chamfer.is_none() && (t.r - 3.0).abs() < 1e-6, "{t:?}");
    assert_eq!(t.carried.iter().filter(|&&c| c).count(), 1);
    assert!(crate::check::volume_matches(spec.volume(), rotated.volume()));
}

/// A round tessellated so that one facet's normal is exactly 45° — the chamfer plane's normal —
/// is still a round: the chamfer check also requires the facet's corners in the 45° plane, which
/// a cylinder facet's corners are not.
#[test]
fn a_round_with_a_45_degree_facet_normal_is_not_mistaken_for_a_chamfer() {
    // 15 equal segments over the quarter circle: the middle facet's normal is exactly 45°.
    let mesh = stepped_l_top_edge(3.0, false, 15);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge round");
    assert!(t.chamfer.is_none() && (t.r - 3.0).abs() < 1e-6, "{t:?}");
}

/// A 45° chamfer strip tessellated as a single quad: all its corners lie on the tangent
/// boundaries, which also satisfy the round's cylinder check — the verified chamfer plane must
/// win, or the mixed-treatment gate rejects the valid chamfer.
#[test]
fn a_single_quad_chamfer_is_not_mistaken_for_round_and_chamfer() {
    let mesh = stepped_l_top_edge(2.5, true, 1);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.top_edge.as_ref().expect("a top-edge chamfer");
    assert!(t.chamfer.is_some() && (t.r - 2.5).abs() < 1e-6, "{t:?}");
}

/// The combined test part with a round of radius `r` (or a 45° chamfer when `chamfer`) on the
/// bottom edge along y = 40 over the arm (x in [0, 20], a full side of the Z outline) — the top
/// edge's mirror about z = 0.
fn stepped_l_bottom_edge(r: f64, chamfer: bool, segments: usize) -> Mesh {
    let mut t: Vec<[Vec3; 3]> = Vec::new();
    let top = 30.0;
    // The band's profile in (y, z) at the treated edge y = 40: from the bottom tangent (40 - r, 0)
    // to the wall tangent (40, r) — a quarter circle (round) or the 45° line (chamfer).
    let band = |i: usize| -> P2 {
        if chamfer {
            let f = i as f64 / segments as f64;
            [40.0 - r + r * f, r * f]
        } else {
            let th = std::f64::consts::FRAC_PI_2 * i as f64 / segments as f64;
            [40.0 - r + r * th.sin(), r - r * th.cos()]
        }
    };
    // The arm's cross-section in (y, z) at any x in [0, 20]: the bottom up to the band's bottom
    // tangent, along the band to the wall tangent, then the rectangle to the top.
    let mut section: Vec<P2> = vec![[0.0, 0.0]];
    section.extend((0..=segments).map(band));
    section.push([40.0, top]);
    section.push([0.0, top]);
    // Bottom face (inset by r along y = 40), low top, high top (full).
    let bottom: Vec<P2> = L_PLAN.iter().map(|&[x, y]| [x, if (y - 40.0).abs() < 1e-9 { 40.0 - r } else { y }]).collect();
    face(&mut t, &bottom, 0.0, false);
    face(&mut t, &LOW, 10.0, true);
    face(&mut t, &HIGH, top, true);
    // The end face at x = 0 (the arm's cross-section) and the wall at x = 20 (y in [15, 40]),
    // both with the band's corner; the step wall at x = 30 is a plain rectangle.
    x_wall(&mut t, 0.0, &section, -1.0, chamfer);
    let mut arm_side: Vec<P2> = vec![[15.0, 0.0]];
    arm_side.extend((0..=segments).map(band));
    arm_side.push([40.0, top]);
    arm_side.push([15.0, top]);
    x_wall(&mut t, 20.0, &arm_side, 1.0, chamfer);
    let step: Vec<P2> = vec![[0.0, 10.0], [15.0, 10.0], [15.0, top], [0.0, top]];
    x_wall(&mut t, 30.0, &step, 1.0, true);
    // The outer walls, split where the height changes; the treated edge y = 40, x in [0, 20] is
    // the band, above it a plain wall.
    wall(&mut t, [20.0, 40.0], [0.0, 40.0], r, top); // above the band
    wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, top);
    wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, 10.0);
    wall(&mut t, [60.0, 0.0], [60.0, 15.0], 0.0, 10.0);
    wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, 10.0);
    wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, top);
    // The band's surface over y = 40, x in [0, 20], along the band profile (facing down-ish).
    for i in 0..segments {
        let (p0, p1) = (band(i), band(i + 1));
        let centre = [40.0 - r, r];
        let mid = [f64::midpoint(p0[0], p1[0]), f64::midpoint(p0[1], p1[1])];
        let outward = [0.0, mid[0] - centre[0], mid[1] - centre[1]];
        quad(&mut t, [0.0, p0[0], p0[1]], [0.0, p1[0], p1[1]], [20.0, p1[0], p1[1]], [20.0, p0[0], p0[1]], outward);
    }
    Mesh::new(t)
}

#[test]
fn recognises_a_bottom_edge_round_on_a_combined_part() {
    let mesh = stepped_l_bottom_edge(3.0, false, 16);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, offset } = found else { panic!("not combined: {found:?}") };
    assert_eq!(offset, [0.0; 3]);
    assert!(spec.top_edge.is_none(), "no top band: {:?}", spec.top_edge);
    let t = spec.bottom_edge.as_ref().expect("a bottom-edge round");
    assert!(t.chamfer.is_none() && (t.r - 3.0).abs() < 1e-6, "{t:?}");
    assert_eq!(t.carried.iter().filter(|&&c| c).count(), 1);
    assert!(t.carried[treated_side(&spec)]);
    // The volume gate passed inside recognize; the treatment's volume is the strips'.
    let sharp = crate::combined::edges::edge_removed(
        3.0,
        None,
        spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline"),
        &t.carried,
    );
    assert!(
        sharp > 0.0 && (spec.volume() + sharp - mesh.volume()).abs() < 0.01 * mesh.volume(),
        "{} + {sharp} vs {}",
        spec.volume(),
        mesh.volume()
    );
    assert!(spec.describe().contains("3 mm round on one bottom edge"), "{}", spec.describe());
}

#[test]
fn recognises_a_bottom_edge_chamfer_on_a_combined_part() {
    let mesh = stepped_l_bottom_edge(2.5, true, 2);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.bottom_edge.as_ref().expect("a bottom-edge chamfer");
    assert!(t.chamfer.is_some() && (t.r - 2.5).abs() < 1e-6, "{t:?}");
    assert!(t.carried[treated_side(&spec)]);
    assert!(spec.describe().contains("2.5 mm chamfer on one bottom edge"), "{}", spec.describe());
}

#[test]
fn writes_the_bottom_edge_treatment_as_a_fillet_or_chamfer_feature() {
    let mesh = stepped_l_bottom_edge(3.0, false, 16);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let features = json["features"].as_array().expect("features");
    let names: Vec<&str> = features.iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"FilletStart1"), "{names:?}");
    let fillet = features.iter().find(|f| f["name"] == "FilletStart1").expect("the fillet");
    let edge_names: Vec<&str> = fillet["edge_names"].as_array().expect("edge_names").iter().filter_map(|e| e.as_str()).collect();
    assert!(edge_names.len() == 1 && edge_names[0].ends_with(":start"), "{edge_names:?}");
    assert!(
        design.params.iter().any(|p| p.name == "bottom_fillet_r" && !p.model),
        "bottom_fillet_r in {:?}",
        design.params.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    let mesh = stepped_l_bottom_edge(2.5, true, 2);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let design = spec.to_design("part");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid");
    let names: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"ChamferStart1"), "{names:?}");
}

#[test]
fn a_bottom_band_that_is_no_round_or_chamfer_is_refused() {
    // The band's z scaled up from the crease: on no quarter cylinder and no 45° plane.
    let mesh = stepped_l_bottom_edge(3.0, false, 16);
    let mesh = Mesh::new(
        mesh.triangles
            .iter()
            .map(|t| t.map(|p| if p[1] > 40.0 - 3.0 - 1e-9 && p[2] < 3.0 - 1e-9 && p[0] < 20.0 { [p[0], p[1], (p[2]) * 1.5] } else { p }))
            .collect(),
    );
    let found = recognize(&mesh);
    assert!(matches!(found, Recognition::Unrecognized { .. }), "{found:?}");
}

/// The treatment's volume is subtracted exactly once in the volume gate: a bottom band that
/// removes more than 1% of the part still recognises (a double subtraction would fail the gate).
#[test]
fn a_large_bottom_edge_round_passes_the_volume_gate() {
    let mesh = stepped_l_bottom_edge(10.0, false, 16);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.bottom_edge.as_ref().expect("a bottom-edge round");
    assert!((t.r - 10.0).abs() < 1e-6, "{t:?}");
    let z_ext = spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline");
    let removed = crate::combined::edges::edge_removed(t.r, t.chamfer, z_ext, &t.carried);
    assert!(removed > 0.01 * mesh.volume(), "the treatment is over the 1% gate: {removed} vs {}", mesh.volume());
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// A 45° bottom chamfer strip tessellated as a single quad: its corners lie on the tangent
/// boundaries, which also satisfy the round's cylinder check — the verified chamfer plane must
/// win, or the mixed-treatment gate rejects the valid chamfer.
#[test]
fn a_single_quad_bottom_chamfer_is_not_mistaken_for_round_and_chamfer() {
    let mesh = stepped_l_bottom_edge(2.5, true, 1);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    let t = spec.bottom_edge.as_ref().expect("a bottom-edge chamfer");
    assert!(t.chamfer.is_some() && (t.r - 2.5).abs() < 1e-6, "{t:?}");
}

/// Roadmap 8.4: a round on a combined part's mid-height step edge is recognised and carried as a
/// [`StepEdge`] (the stepped L's step at y = 15, z = 10, x from 30 to 60).
#[test]
fn recognises_a_step_edge_round_on_a_combined_part() {
    let mesh = crate::synth::stepped_l_step_edge(3.0, false, 16, [0.0; 3]);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, offset } = found else { panic!("not combined: {found:?}") };
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(spec.step_edges.len(), 1, "{:?}", spec.step_edges);
    let s = &spec.step_edges[0];
    assert_eq!(s.axis, Axis::X, "{s:?}");
    assert!((s.z - 10.0).abs() < 1e-6 && (s.at - 15.0).abs() < 1e-6, "{s:?}");
    assert!((s.from - 30.0).abs() < 1e-6 && (s.to - 60.0).abs() < 1e-6, "{s:?}");
    assert!(!s.chamfer && !s.concave && (s.r - 3.0).abs() < 1e-6, "{s:?}");
    // The recognition's volume gate passed; the treatment's strip is the round's.
    let strip = s.r * s.r * (1.0 - std::f64::consts::FRAC_PI_4) * (s.to - s.from);
    assert!((spec.volume() + strip - mesh.volume()).abs() < 0.01 * mesh.volume(), "{} + {strip} vs {}", spec.volume(), mesh.volume());
    assert!(spec.describe().contains("step edge rounded r3 mm"), "{}", spec.describe());
}

/// Roadmap 8.4: a 45° chamfer on a mid-height step edge, same part.
#[test]
fn recognises_a_step_edge_chamfer_on_a_combined_part() {
    let mesh = crate::synth::stepped_l_step_edge(2.5, true, 2, [0.0; 3]);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    assert_eq!(spec.step_edges.len(), 1, "{:?}", spec.step_edges);
    let s = &spec.step_edges[0];
    assert!(s.chamfer && !s.concave && (s.r - 2.5).abs() < 1e-6, "{s:?}");
    let strip = s.r * s.r / 2.0 * (s.to - s.from);
    assert!((spec.volume() + strip - mesh.volume()).abs() < 0.01 * mesh.volume(), "{} + {strip} vs {}", spec.volume(), mesh.volume());
    assert!(spec.describe().contains("step edge chamfered r2.5 mm"), "{}", spec.describe());
}

/// Roadmap 8.4: the step edge's treatment is written as a fillet of the edge where the wall's side
/// face meets the floor's side face, driven by a `step_<n>_fillet_r` parameter.
#[test]
fn writes_a_step_edge_round_as_a_fillet_feature() {
    let mesh = crate::synth::stepped_l_step_edge(3.0, false, 16, [0.0; 3]);
    let Recognition::Combined { spec, .. } = recognize(&mesh) else { panic!("not combined") };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let names: Vec<&str> = json["params"].as_array().expect("params").iter().map(|p| p["name"].as_str().expect("name")).collect();
    assert!(names.contains(&"step_1_fillet_r"), "{names:?}");
    let fillets: Vec<&serde_json::Value> =
        json["features"].as_array().expect("features").iter().filter(|f| f["name"].as_str() == Some("Fillet1")).collect();
    assert_eq!(fillets.len(), 1, "{}", json["features"]);
    let edge = fillets[0]["edge_names"][0].as_str().expect("edge name");
    assert!(edge.contains("|F") && edge.contains(":side:"), "{edge}");
    assert_eq!(fillets[0]["radius"], serde_json::json!("step_1_fillet_r"), "{}", fillets[0]);
}

/// Roadmap 8.4 guard: a step-edge band that is slanted with the part (no step edge on the world
/// axes) is not read as a world-axis step treatment — the part is refused by the combined
/// recogniser as before (a slanted combined part is the 9.2 path's business).
#[test]
fn a_slanted_step_edge_is_not_a_world_axis_step_treatment() {
    let mesh = crate::synth::stepped_l_step_edge(3.0, false, 16, [0.0; 3]);
    let rot = |p: [f64; 3]| -> [f64; 3] {
        let (s, c) = 0.3_f64.sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    };
    let slanted = crate::mesh::Mesh::new(mesh.triangles.iter().map(|t| t.map(&rot)).collect());
    assert!(crate::combined::recognize_combined(&slanted).is_err(), "the slanted band is no world-axis step edge");
}

/// A sharp stepped-L spec (the L plan along Z, the stepped profile along Y), for step-band tests.
fn stepped_l_spec() -> CombinedSpec {
    use crate::recognize::Extrusion;
    let z = Extrusion { axis: Axis::Z, outline: L.to_vec(), cutouts: Vec::new(), arcs: vec![None; L.len()], cutout_arcs: Vec::new() };
    let y = Extrusion {
        axis: Axis::Y,
        outline: vec![[0.0, 0.0], [60.0, 0.0], [60.0, -10.0], [30.0, -10.0], [30.0, -30.0], [0.0, -30.0]],
        cutouts: Vec::new(),
        arcs: vec![None; 6],
        cutout_arcs: Vec::new(),
    };
    CombinedSpec {
        size: [60.0, 40.0, 30.0],
        extrusions: vec![z, y],
        curved_cuts: Vec::new(),
        cuts: Vec::new(),
        holes: Vec::new(),
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    }
}

/// A quarter-cylinder band of radius `r` on the concave step edge x = 30, z = 10 of the stepped L,
/// spanning y from `y0` to `y1` (`segments` facets across the round), as [`super::steps::StepBand`].
fn concave_step_band(r: f64, y0: f64, y1: f64, segments: usize) -> super::steps::StepBand {
    let (cx, cz) = (30.0 + r, 10.0 + r);
    let mut facets = Vec::new();
    for k in 0..segments {
        let t0 = std::f64::consts::PI + std::f64::consts::FRAC_PI_2 * k as f64 / segments as f64;
        let t1 = std::f64::consts::PI + std::f64::consts::FRAC_PI_2 * (k + 1) as f64 / segments as f64;
        let p = |t: f64, y: f64| [cx + r * t.cos(), y, cz + r * t.sin()];
        let (a, b, c, d) = (p(t0, y0), p(t0, y1), p(t1, y1), p(t1, y0));
        let mx = f64::midpoint(a[0], c[0]);
        let mz = f64::midpoint(a[2], c[2]);
        let n = crate::mesh::sub([cx, 0.0, cz], [mx, 0.0, mz]);
        let n = [n[0] / r, 0.0, n[2] / r];
        facets.push(([a, b, c], n));
        facets.push(([a, c, d], n));
    }
    super::steps::StepBand { facets, indices: Vec::new(), z_lo: 10.0, z_hi: 10.0 + r }
}

/// Roadmap 8.4 guard: a candidate wall is clipped to the combined solid's actual edge — the
/// x = 30 wall spans the box's full Y in plan, but the Z outline ends the step edge at y = 15, so
/// a band covering exactly that edge is verified (not refused as a partial treatment).
#[test]
fn a_step_band_covering_the_actual_edge_is_not_refused_as_partial() {
    let spec = stepped_l_spec();
    let band = concave_step_band(3.0, 0.0, 15.0, 8);
    let (edges, cut_edges) = super::steps::verify_step_bands(&spec, &[band], 1e-3).expect("the band verifies");
    assert!(cut_edges.is_empty(), "{cut_edges:?}");
    assert_eq!(edges.len(), 1, "{edges:?}");
    let s = &edges[0];
    assert_eq!(s.axis, Axis::Y, "{s:?}");
    assert!((s.z - 10.0).abs() < 1e-6 && (s.at - 30.0).abs() < 1e-6, "{s:?}");
    assert!((s.from - 0.0).abs() < 1e-6 && (s.to - 15.0).abs() < 1e-6, "{s:?}");
    assert!(s.concave && !s.chamfer && (s.r - 3.0).abs() < 1e-6, "{s:?}");
}

/// Roadmap 8.4 guard: an unrelated shelf at the band's upper level must not veto the correct
/// lower-level hypothesis — the band is verified against the level it actually belongs to.
#[test]
fn a_failing_upper_level_hypothesis_falls_through_to_the_lower_one() {
    use crate::recognize::Extrusion;
    let mut spec = stepped_l_spec();
    // An X extrusion whose profile puts an unrelated floor at z = 13 over y in [0, 10].
    spec.extrusions.push(Extrusion {
        axis: Axis::X,
        outline: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [10.0, 30.0], [10.0, 13.0], [0.0, 13.0]],
        cutouts: Vec::new(),
        arcs: vec![None; 6],
        cutout_arcs: Vec::new(),
    });
    let band = concave_step_band(3.0, 0.0, 15.0, 8);
    assert_eq!(band.z_hi, 13.0);
    let (edges, cut_edges) = super::steps::verify_step_bands(&spec, &[band], 1e-3).expect("the lower level verifies");
    assert!(cut_edges.is_empty(), "{cut_edges:?}");
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert!((edges[0].z - 10.0).abs() < 1e-6 && edges[0].concave, "{:?}", edges[0]);
}

/// Review guard: a candidate wall must reach the band's level — with two vertical sides at the
/// same plan coordinate but different heights (here x = 30, z = 0..10 and z = 20..30), a band
/// at z = 20 takes the upper side, not the lower one.
#[test]
fn a_candidate_wall_must_reach_the_bands_level() {
    use crate::recognize::Extrusion;
    let z = Extrusion { axis: Axis::Z, outline: L.to_vec(), cutouts: Vec::new(), arcs: vec![None; L.len()], cutout_arcs: Vec::new() };
    // The Y profile (x, -z): two vertical sides at x = 30, one z = 0..10, one z = 20..30, with a
    // floor at z = 20 over x = 30..60.
    let y = Extrusion {
        axis: Axis::Y,
        outline: vec![[0.0, 0.0], [30.0, 0.0], [30.0, -10.0], [60.0, -10.0], [60.0, -20.0], [30.0, -20.0], [30.0, -30.0], [0.0, -30.0]],
        cutouts: Vec::new(),
        arcs: vec![None; 8],
        cutout_arcs: Vec::new(),
    };
    let spec = CombinedSpec {
        size: [60.0, 40.0, 30.0],
        extrusions: vec![z, y],
        curved_cuts: Vec::new(),
        cuts: Vec::new(),
        holes: Vec::new(),
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let cands = super::steps::candidates_at(&spec, 20.0, 1e-3);
    assert!(cands.iter().any(|c| (c.at - 30.0).abs() <= 1e-9 && c.wall == (1, 5)), "the upper side carries the edge: {cands:?}");
    assert!(cands.iter().all(|c| c.wall != (1, 1)), "the lower side does not reach z = 20: {cands:?}");
}

/// A step edge rounded over two disjoint portions with an untreated gap between them must not be
/// emitted as one whole-edge fillet (which would round the gap too): the band is refused.
#[test]
fn a_step_edge_with_an_internal_gap_is_refused() {
    let mesh = crate::synth::stepped_l_step_edge_gap(3.0, 8, [0.0; 3]);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = &found else { panic!("not combined: {found:?}") };
    // The two treated portions may surface as two separate cuts, but no step-edge treatment may
    // span the untreated gap (the emitted fillet would round it too).
    for s in &spec.step_edges {
        assert!(s.to <= 40.0 + 1e-6 || s.from >= 50.0 - 1e-6, "a treatment spans the gap: {s:?}");
    }
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// Roadmap 9.3 guard: a band whose facets lie on no step edge, strip, cap or corner blend (here
/// the corner fixture slanted with the part) is refused as before.
#[test]
fn a_slanted_step_corner_is_refused() {
    let mesh = crate::synth::stepped_l_step_corner(3.0, 8, [0.0; 3]);
    let rot = |p: [f64; 3]| -> [f64; 3] {
        let (s, c) = 0.3_f64.sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    };
    let slanted = crate::mesh::Mesh::new(mesh.triangles.iter().map(|t| t.map(&rot)).collect());
    assert!(crate::combined::recognize_combined(&slanted).is_err());
}

/// Roadmap 9.3: the sphere-octant corner blend's volume (the corner cube minus the octant) is
/// included in the spec's volume, once per corner — a large blend must not fail the 1% gate
/// (the strip-only sum was off by r^3 (1 - pi/6) at r = 9 mm, about 1.08%).
#[test]
fn a_step_edge_corner_blend_counts_in_the_volume() {
    let mesh = crate::synth::stepped_l_step_corner(9.0, 32, [0.0; 3]);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?}") };
    assert_eq!(spec.step_edges.len(), 2, "{:?}", spec.step_edges);
    assert!(spec.step_edges.iter().any(|s| s.blends.iter().any(|&b| b)), "a blend is recorded: {:?}", spec.step_edges);
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

#[cfg(test)]
mod chain_tests {
    use super::super::silhouette::chain;

    /// A ring whose one side is split into two pieces that both match the gap within eps:
    /// the short piece must be chained in, not left orphaned (corpus shelf-bracket, roadmap 8.3).
    #[test]
    fn a_short_piece_on_the_ring_is_chained_not_orphaned() {
        let eps = 0.01;
        let ring = vec![([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0, 10.0]), ([10.0, 10.0], [0.0, 10.0]), ([0.0, 10.0], [0.0, 0.0])];
        // the bottom side split at 5.0 with a tiny extra sliver whose endpoints fall
        // within eps of the neighbours' ends
        let mut pieces = vec![
            ([0.0, 0.0], [4.999, 0.0]),
            ([5.001, 0.0], [10.0, 0.0]),
            ([10.0, 0.0], [10.0, 10.0]),
            ([10.0, 10.0], [0.0, 10.0]),
            ([0.0, 10.0], [0.0, 0.0]),
        ];
        let rings = chain(&pieces, eps).expect("closes");
        assert_eq!(rings.len(), 1);
        assert!(rings[0].len() >= 4, "the sliver is in the ring: {:?}", rings[0]);
        // an actually open ring still refuses
        pieces.pop();
        assert!(chain(&pieces, eps).is_err());
        let _ = ring;
    }

    /// Endpoints exactly eps apart on opposite sides of a cell boundary must still chain: floor
    /// cells of size eps put -eps/2 and +eps/2 in neighbouring cells, so the 3x3 search finds the
    /// piece (rounding away from zero would put them two cells apart and report the ring open).
    #[test]
    fn endpoints_eps_apart_across_a_cell_boundary_chain() {
        let eps = 0.01;
        let pieces = vec![
            ([-5.0, 0.0], [-eps / 2.0, 0.0]),
            ([eps / 2.0, 0.0], [5.0, 0.0]),
            ([5.0, 0.0], [5.0, 5.0]),
            ([5.0, 5.0], [-5.0, 5.0]),
            ([-5.0, 5.0], [-5.0, 0.0]),
        ];
        let rings = chain(&pieces, eps).expect("the eps-wide gap is within tolerance");
        assert_eq!(rings.len(), 1, "{rings:?}");
    }

    /// A boundary run doubled a hair past the tolerance (an exporter's edge facet a hair off the
    /// axis, corpus blum jig): the run that follows starts just past `eps` from the twin's end and
    /// is chained on; a gap of many `eps` still leaves the ring open.
    #[test]
    fn a_run_doubled_just_past_the_tolerance_chains_on() {
        let eps = 0.001;
        let mut pieces = vec![
            ([0.0, 0.0], [10.0, 0.0]),
            ([10.0, 0.0], [10.0, 5.0]),
            ([10.0, 5.0], [6.0, 4.9988]),
            ([6.0, 5.0], [0.0, 5.0]),
            ([0.0, 5.0], [0.0, 0.0]),
        ];
        let rings = chain(&pieces, eps).expect("closes across the 1.2 eps step");
        assert_eq!(rings.len(), 1, "{rings:?}");
        pieces[2].1 = [6.0, 4.98];
        assert!(chain(&pieces, eps).is_err(), "a 20 eps gap is open");
    }

    /// A ring whose first piece has a twin overlapping it (two boundary pieces from nearly the
    /// same start to the same end): coming round through the twin, the ring closes at the first
    /// piece's end.
    #[test]
    fn a_ring_closes_through_a_twin_of_its_first_piece() {
        let eps = 0.001;
        let pieces = vec![
            ([0.0, 0.0], [4.0, 0.0]),
            ([4.0, 0.0], [10.0, 0.0]),
            ([10.0, 0.0], [10.0, 5.0]),
            ([10.0, 5.0], [0.0, 5.0]),
            ([0.0, 5.0], [0.0, 0.0]),
            // The twin, chained first (from the back): it starts on its sibling, half a
            // millimetre along it.
            ([0.5, 0.0], [4.0, 0.0]),
        ];
        let rings = chain(&pieces, eps).expect("closes");
        assert_eq!(rings.len(), 1, "{rings:?}");
    }

    /// A closed ring is closed although an opening's corner lies just past `eps` from its start
    /// (within the wider reach that extends open runs): both rings come back (Codex review of
    /// #274).
    #[test]
    fn a_closed_ring_is_not_chained_into_an_opening_just_past_the_tolerance() {
        let eps = 0.001;
        let c = 0.00085;
        let pieces = vec![
            ([0.0, 0.0], [1.0, 0.0]),
            ([1.0, 0.0], [1.0, 1.0]),
            ([1.0, 1.0], [0.0, 1.0]),
            ([0.0, 1.0], [0.0, 0.0]),
            // The opening, clockwise.
            ([c, c], [c, 0.5]),
            ([c, 0.5], [0.5, 0.5]),
            ([0.5, 0.5], [0.5, c]),
            ([0.5, c], [c, c]),
        ];
        let rings = chain(&pieces, eps).expect("both close");
        assert_eq!(rings.len(), 2, "{rings:?}");
    }

    /// Two separate closed contours touching at one vertex must not be chained into a single
    /// self-touching ring: the merged ring is rejected, the outlines stay separate.
    #[test]
    fn contours_touching_at_a_vertex_are_not_merged() {
        let eps = 0.01;
        let square_a = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        let square_b = vec![([1.0, 1.0], [2.0, 1.0]), ([2.0, 1.0], [2.0, 2.0]), ([2.0, 2.0], [1.0, 2.0]), ([1.0, 2.0], [1.0, 1.0])];
        let mut pieces = square_a;
        pieces.extend(square_b);
        let why = chain(&pieces, eps).expect_err("a ring visiting [1,1] twice is not simple");
        assert_eq!(why.id(), "reason.combined.silhouette_self_touching");
    }

    /// A leftover whose endpoints lie on a chained ring but whose middle does not (a diagonal
    /// across a square) is not redundant: it must refuse, not be silently discarded.
    #[test]
    fn a_leftover_is_covered_along_its_whole_segment_not_only_at_its_ends() {
        let eps = 0.01;
        let square = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        // the chain closes over the square, leaving the diagonal stuck
        let mut pieces = square.clone();
        pieces.push(([0.0, 0.0], [1.0, 1.0]));
        let why = chain(&pieces, eps).expect_err("the diagonal's midpoint is far from the boundary");
        assert_eq!(why.id(), "reason.combined.silhouette_open");
        // a piece that really duplicates a chained span is still accepted as redundant (its
        // ends sit mid-side, so chaining never picks it up and it stays a leftover)
        let mut pieces = square;
        pieces.push(([0.2, 0.005], [0.8, 0.005]));
        let rings = chain(&pieces, eps).expect("a duplicate of the bottom side is redundant");
        assert_eq!(rings.len(), 1);
    }

    /// On a big part, export noise staggers corners by far more than eps: a hairline gap in the
    /// boundary (here 0.15 on a 100-wide square, i.e. 0.15% of the extent) is noise, not an
    /// open silhouette — the duplicate piece is accepted as redundant. A genuinely open boundary
    /// (the diagonal test above) is still refused: the volume gate downstream checks the result.
    #[test]
    fn a_hairline_gap_relative_to_the_parts_scale_is_noise_not_open() {
        let eps = 0.001;
        let square =
            vec![([0.0, 0.0], [100.0, 0.0]), ([100.0, 0.0], [100.0, 100.0]), ([100.0, 100.0], [0.0, 100.0]), ([0.0, 100.0], [0.0, 0.0])];
        // a duplicate of the bottom side, offset by 0.15 (0.15% of the 100-wide extent): within
        // the noise band, so redundant
        let mut pieces = square.clone();
        pieces.push(([20.0, 0.15], [80.0, 0.15]));
        let rings = chain(&pieces, eps).expect("a hairline duplicate is noise, not open");
        assert_eq!(rings.len(), 1);
        // a leftover 0.5 off the bottom side (0.5% of the extent) is beyond the noise band and not
        // covered by the ring: really open
        let mut pieces = square;
        pieces.push(([20.0, 0.5], [80.0, 0.5]));
        let why = chain(&pieces, eps).expect_err("0.5% off the boundary is beyond the noise band");
        assert_eq!(why.id(), "reason.combined.silhouette_open");
    }

    /// A stuck chain is open: only its real consecutive segments are coverage-checked, never an
    /// invented chord from its last vertex back to its first — two redundant pieces chained
    /// together along adjacent sides are accepted regardless of their input order.
    #[test]
    fn an_open_leftover_chain_is_checked_segment_by_segment_without_a_closing_chord() {
        let eps = 0.01;
        let square = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        // both leftovers duplicate chained spans (bottom side, right side), but the chord from
        // the chain's end back to its start would cross the square's middle
        let bottom = ([0.2, 0.015], [0.985, 0.015]);
        let right = ([0.985, 0.015], [0.985, 0.8]);
        for leftovers in [vec![right, bottom], vec![bottom, right]] {
            let mut pieces = square.clone();
            pieces.extend(leftovers);
            let rings = chain(&pieces, eps).expect("both leftovers duplicate chained spans");
            assert_eq!(rings.len(), 1);
        }
    }
    /// A leftover chain is measured over its real segments only, without an invented closing
    /// chord: a 0.75 mm sliver beside a valid square (75·eps, under the 100·eps cutoff) is
    /// dropped, not counted twice and refused as open.
    #[test]
    fn a_sliver_leftover_below_the_cutoff_is_dropped_not_counted_twice() {
        let eps = 0.01;
        let square = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        let mut pieces = square;
        pieces.push(([0.2, 0.005], [0.95, 0.005])); // 0.75 mm, beside the bottom side
        let rings = chain(&pieces, eps).expect("a 75·eps leftover is a sliver, dropped");
        assert_eq!(rings.len(), 1);
    }
    /// Connected leftover fragments are merged before the sliver cutoff, so a 5 mm open
    /// boundary made of ten 0.5 mm segments is refused in either input order — not silently
    /// discarded segment by segment.
    #[test]
    fn connected_leftovers_are_merged_before_the_cutoff() {
        let eps = 0.01;
        let square = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        let forward: Vec<([f64; 2], [f64; 2])> = (0..10)
            .map(|k| {
                let k = f64::from(k);
                ([50.0 + 0.5 * k, 50.0], [50.5 + 0.5 * k, 50.0])
            })
            .collect();
        for leftovers in [forward.clone(), {
            let mut v = forward;
            v.reverse();
            v
        }] {
            let mut pieces = square.clone();
            pieces.extend(leftovers);
            let why = chain(&pieces, eps).expect_err("a 5 mm opening is open in either order");
            assert_eq!(why.id(), "reason.combined.silhouette_open");
        }
    }

    /// A sliver split into sub-cutoff segments is still one sliver: prepending keeps the
    /// original direction (no backtracking segment), so [50,50]→[50.375,50]→[50.75,50]
    /// measures 0.75 mm and is dropped, like the same sliver as one segment.
    #[test]
    fn a_subdivided_sliver_keeps_its_direction_and_length() {
        let eps = 0.01;
        let square = vec![([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [1.0, 1.0]), ([1.0, 1.0], [0.0, 1.0]), ([0.0, 1.0], [0.0, 0.0])];
        let mut pieces = square.clone();
        pieces.push(([50.0, 50.0], [50.375, 50.0]));
        pieces.push(([50.375, 50.0], [50.75, 50.0]));
        let rings = chain(&pieces, eps).expect("a 0.75 mm sliver in two segments is still a sliver");
        assert_eq!(rings.len(), 1);
    }

    /// The noise band comes from the silhouette's bounding box, not the longest piece: splitting
    /// the same 100-wide square into 100 collinear pieces per side must not change the verdict for
    /// a duplicate boundary 0.15 above the bottom side.
    #[test]
    fn the_noise_scale_is_subdivision_invariant() {
        let eps = 0.001;
        let square =
            vec![([0.0, 0.0], [100.0, 0.0]), ([100.0, 0.0], [100.0, 100.0]), ([100.0, 100.0], [0.0, 100.0]), ([0.0, 100.0], [0.0, 0.0])];
        let duplicate = ([0.0, 0.15], [100.0, 0.15]);
        let subdivide = |pieces: &[([f64; 2], [f64; 2])], n: usize| -> Vec<([f64; 2], [f64; 2])> {
            let l = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let mut out = Vec::new();
            for &(a, b) in pieces {
                for k in 0..n {
                    let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
                    out.push((l(a, b, t0), l(a, b, t1)));
                }
            }
            out
        };
        for pieces in [square.clone(), subdivide(&square, 100)] {
            let mut with_duplicate = pieces;
            with_duplicate.push(duplicate);
            let rings = chain(&with_duplicate, eps).expect("the bbox-relative band covers the duplicate in both tessellations");
            assert_eq!(rings.len(), 1);
        }
    }

    /// A long leftover is not called redundant by coarse samples stepping over a real notch: the
    /// 100x100 ring has a 10-deep bottom notch, and the leftover near y=0 runs across it, so its
    /// midpoint is far outside the coverage band and the silhouette must refuse as open.
    #[test]
    fn long_leftover_coverage_is_not_skipped_over_a_notch() {
        let eps = 0.001;
        let ring = vec![
            ([0.0, 0.0], [49.0, 0.0]),
            ([49.0, 0.0], [49.0, -10.0]),
            ([49.0, -10.0], [51.0, -10.0]),
            ([51.0, -10.0], [51.0, 0.0]),
            ([51.0, 0.0], [100.0, 0.0]),
            ([100.0, 0.0], [100.0, 100.0]),
            ([100.0, 100.0], [0.0, 100.0]),
            ([0.0, 100.0], [0.0, 0.0]),
        ];
        let mut pieces = ring;
        pieces.push(([0.2, 0.0015], [99.8, 0.0015]));
        let why = chain(&pieces, eps).expect_err("the leftover crosses an uncovered notch");
        assert_eq!(why.id(), "reason.combined.silhouette_open");
    }
}

#[cfg(test)]
mod sliver_tests {
    use super::super::silhouette::chain;

    /// A leftover piece shorter than 100·eps is export noise and dropped; a longer open one
    /// still refuses (corpus ikea-lack-enclosure vs the 90-degree bracket, roadmap 8.3).
    #[test]
    fn a_sliver_leftover_is_dropped_but_a_real_gap_refuses() {
        let eps = 0.01;
        let ring = vec![([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0, 10.0]), ([10.0, 10.0], [0.0, 10.0]), ([0.0, 10.0], [0.0, 0.0])];
        // a 0.05 mm sliver far from nowhere (not covered, but < 100·eps = 1.0)
        let with_sliver = [ring.clone(), vec![([50.0, 50.0], [50.05, 50.0])]].concat();
        let rings = chain(&with_sliver, eps).expect("the sliver is dropped");
        assert_eq!(rings.len(), 1);
        // a real 5 mm gap refuses
        let with_gap = [ring.clone(), vec![([50.0, 50.0], [55.0, 50.0])]].concat();
        assert!(chain(&with_gap, eps).is_err());
    }
}

#[cfg(test)]
mod graded_tests {
    use super::*;

    /// RM-021: a refusal at a late stage (here an unverifiable top band, `edge_bands`) carries
    /// the sharp core the attempt reached — the graded fallback's basis.
    #[test]
    fn a_late_refusal_carries_the_sharp_core() {
        let mut mesh = stepped_l_top_edge(3.0, false, 16);
        mesh = Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        if p[1] > 40.0 - 3.0 - 1e-9 && p[2] > 27.0 - 1e-9 && p[0] < 20.0 {
                            [p[0], p[1], 27.0 + (p[2] - 27.0) * 1.5]
                        } else {
                            p
                        }
                    })
                })
                .collect(),
        );
        let refusal = crate::combined::recognize_combined_graded(&mesh).expect_err("the band is no round or chamfer");
        assert!(crate::combined::stage(&refusal.reason) >= 3, "{}", refusal.reason.id());
        let (core, _) = refusal.core.expect("the sharp core was reached");
        assert!(!core.extrusions.is_empty(), "the core has extrusions");
        assert!(core.cuts.is_empty() && core.holes.is_empty() && core.top_edge.is_none(), "the core carries no cuts, holes or band");
    }

    /// RM-021: the import falls back to the sharp core as an explicit partial result when the
    /// plain recognition fails late — a parametric design with a `revmesh.partial` note, never
    /// an overlapping mesh-plus-solid.
    #[test]
    fn the_import_falls_back_to_the_sharp_core_as_an_explicit_partial() {
        let mut mesh = stepped_l_top_edge(3.0, false, 16);
        mesh = Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        if p[1] > 40.0 - 3.0 - 1e-9 && p[2] > 27.0 - 1e-9 && p[0] < 20.0 {
                            [p[0], p[1], 27.0 + (p[2] - 27.0) * 1.5]
                        } else {
                            p
                        }
                    })
                })
                .collect(),
        );
        // Default options keep the mesh: substituting approximate geometry is an explicit
        // opt-in (the recognition skill's strict-CAD rule), not a silent default.
        let strict = crate::import::import_mesh(&mesh, "part.stl", &crate::ImportOptions::default());
        assert!(
            strict.report.items.iter().any(|i| i.code == "revmesh.unrecognized"),
            "default keeps the mesh: {:?}",
            strict.report.items.iter().map(|i| i.code.to_string()).collect::<Vec<_>>()
        );
        let opts = crate::ImportOptions { approximate: true, ..crate::ImportOptions::default() };
        let result = crate::import::import_mesh(&mesh, "part.stl", &opts);
        assert!(result.design.features.len() > 1, "a parametric core, not a lone mesh body: {}", result.design.features.len());
        assert!(
            result.report.items.iter().any(|i| i.code == "revmesh.approximate"),
            "an explicit approximate-core note: {:?}",
            result.report.items.iter().map(|i| i.code.to_string()).collect::<Vec<_>>()
        );
        assert!(!result.claims_the_mesh(&opts), "a core that leaves features out is not held against the mesh");
    }
}

/// A stadium bar (`w` wide, `l` long, `h` thick, round ends of radius `w / 2` faceted with
/// `segments` chords each, walls exactly vertical) with a 45° chamfer of `c` along its top and
/// bottom edges all round, and a shallow pocket in its top face — the hidden hinge of the
/// Printables corpus.
fn chamfered_stadium(w: f64, l: f64, h: f64, c: f64, segments: usize) -> Mesh {
    use std::f64::consts::PI;
    let rad = w / 2.0;
    // The outline as (point, outward unit normal), counter-clockwise: the bottom end round
    // y = rad, then the top end round y = l - rad.
    let mut ring: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for (cy, from) in [(rad, PI), (l - rad, 0.0)] {
        for k in 0..=segments {
            let a = from + PI * k as f64 / segments as f64;
            let n = [a.cos(), a.sin()];
            ring.push(([rad + rad * n[0], cy + rad * n[1]], n));
        }
    }
    // The layers from the bottom face up to the top face: (inset, height).
    let layers = [(c, 0.0), (0.0, c), (0.0, h - c), (c, h)];
    let at = |i: usize, (inset, z): (f64, f64)| -> [f64; 3] {
        let (p, n) = ring[i];
        [p[0] - inset * n[0], p[1] - inset * n[1], z]
    };
    let m = ring.len();
    let mut triangles = Vec::new();
    for w2 in layers.windows(2) {
        for i in 0..m {
            let j = (i + 1) % m;
            let (a, b, c2, d) = (at(i, w2[0]), at(j, w2[0]), at(j, w2[1]), at(i, w2[1]));
            triangles.push([a, b, c2]);
            triangles.push([a, c2, d]);
        }
    }
    let cap = |layer: (f64, f64)| -> Vec<[f64; 2]> { (0..m).map(|i| at(i, layer)).map(|p| [p[0], p[1]]).collect() };
    let pocket: Vec<[f64; 2]> = vec![[2.0, l / 2.0 - 2.5], [w - 2.0, l / 2.0 - 2.5], [w - 2.0, l / 2.0 + 2.5], [2.0, l / 2.0 + 2.5]];
    let floor = h - 0.5;
    for i in 0..4 {
        let (p, q) = (pocket[i], pocket[(i + 1) % 4]);
        let (a, b, c2, d) = ([p[0], p[1], floor], [q[0], q[1], floor], [q[0], q[1], h], [p[0], p[1], h]);
        triangles.push([a, c2, b]);
        triangles.push([a, d, c2]);
    }
    triangles.push([pocket[0], pocket[1], pocket[2]].map(|p| [p[0], p[1], floor]));
    triangles.push([pocket[0], pocket[2], pocket[3]].map(|p| [p[0], p[1], floor]));
    for t in crate::synth::triangulate(&cap(layers[3]), &[pocket]) {
        triangles.push(t.map(|p| [p[0], p[1], h]));
    }
    for t in crate::synth::triangulate(&cap(layers[0]), &[]) {
        triangles.push([t[0], t[2], t[1]].map(|p| [p[0], p[1], 0.0]));
    }
    Mesh::new(triangles)
}

/// A top and bottom edge chamfer that runs round a stadium's ends: the ends' walls are meshed
/// exactly vertical, so they are no curved walls, but with a band to verify the Z outline reads
/// them as arc sides, and the band's strip round each (a cone) is carried like a straight side's.
#[test]
fn edge_chamfers_run_round_arc_sides() {
    let mesh = chamfered_stadium(9.0, 57.0, 2.0, 0.4, 60);
    assert!(crate::mesh::components(&mesh).len() == 1 && mesh.volume() > 0.0);
    let found = recognize(&mesh);
    let Recognition::Combined { spec, .. } = found else { panic!("not combined: {found:?} / {:?}", recognize_combined(&mesh).err()) };
    let z = spec.extrusions.iter().find(|e| e.axis == Axis::Z).expect("a Z outline");
    assert_eq!(z.outline.len(), 4, "two straight sides and two arc sides: {:?}", z.outline);
    assert_eq!(z.arcs.iter().flatten().count(), 2, "{:?}", z.arcs);
    for t in [spec.top_edge.as_ref().expect("a top edge"), spec.bottom_edge.as_ref().expect("a bottom edge")] {
        assert!(t.chamfer.is_some_and(|a| (a - 45.0).abs() < 0.1) && (t.r - 0.4).abs() < 1e-6, "{t:?}");
        assert!(t.carried.iter().all(|&c| c), "every side carried: {t:?}");
    }
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
    // The design names the arc sides' edges too.
    let json = spec.to_design("hinge").to_json_pretty();
    assert!(json.contains(":side:a1|F") && json.contains(":side:a2|F"), "arc edges chamfered");
}

/// The points of the sketch `name` in the design JSON `json`, the origin left out.
fn sketch_points(json: &serde_json::Value, name: &str) -> Vec<[f64; 2]> {
    let sketch = json["features"].as_array().expect("features").iter().find(|f| f["name"] == name).expect("the sketch");
    sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["id"] != "origin" && p.get("link").is_none())
        .map(|p| [p["pos"][0].as_f64().expect("x"), p["pos"][1].as_f64().expect("y")])
        .collect()
}

/// A cut's side in the part's own wall (a slot opening on the side) is written pushed 1 mm out
/// as a tab, so SolidCraft's boolean meets no coincident walls (nylock-mod-spacer-tool failed
/// to rebuild, or kept a sliver, without it); a tab that would reach into the outline beside it
/// (a notch narrower than the tab) is left out.
#[test]
fn cut_sides_in_the_part_wall_are_pushed_out() {
    use crate::recognize::{Cut, Extrusion};
    let slot = Cut { axis: Axis::Z, outline: vec![[0.0, 5.0], [8.0, 5.0], [8.0, 15.0], [0.0, 15.0]], from: 8.0, to: 10.0, islands: vec![] };
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![slot],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let volume = spec.volume();
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let points = sketch_points(&json, "Cut1Sketch");
    // The side on x = 0 runs from (0, 15) to (0, 5): it goes out to x = -1 and back.
    assert_eq!(points, vec![[0.0, 5.0], [8.0, 5.0], [8.0, 15.0], [0.0, 15.0], [-1.0, 15.0], [-1.0, 5.0]]);
    // The spec (and its volume) keep the cut as recognised: only the sketch carries the tab.
    assert!((spec.volume() - volume).abs() < 1e-9 && (volume - (4000.0 - 8.0 * 10.0 * 2.0)).abs() < 1e-6, "{volume}");

    // A notch 0.5 mm wide beside the side: the tab would cross its far wall, so the side stays.
    let notched = CombinedSpec {
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [10.5, 20.0], [10.5, 5.0], [10.0, 5.0], [10.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![Cut {
            axis: Axis::Z,
            outline: vec![[5.0, 10.0], [10.0, 10.0], [10.0, 15.0], [5.0, 15.0]],
            from: 8.0,
            to: 10.0,
            islands: vec![],
        }],
        ..spec
    };
    let json: serde_json::Value = serde_json::from_str(&notched.to_design_at("", [0.0; 3]).to_json()).expect("json");
    assert_eq!(sketch_points(&json, "Cut1Sketch"), vec![[5.0, 10.0], [10.0, 10.0], [10.0, 15.0], [5.0, 15.0]]);
    // The same notch with the cut's side as long as the notch: its far wall only meets the tab's
    // ends, and the tab is still left out.
    let flush = CombinedSpec {
        curved_cuts: Vec::new(),
        cuts: vec![Cut {
            axis: Axis::Z,
            outline: vec![[5.0, 5.0], [10.0, 5.0], [10.0, 20.0], [5.0, 20.0]],
            from: 8.0,
            to: 10.0,
            islands: vec![],
        }],
        ..notched
    };
    let json: serde_json::Value = serde_json::from_str(&flush.to_design_at("", [0.0; 3]).to_json()).expect("json");
    let points = sketch_points(&json, "Cut1Sketch");
    assert!(points.iter().all(|p| p[0] <= 10.0), "no tab across the notch: {points:?}");
}

/// A 40 x 40 x 10 block with a window through it along Z: the window's corners `corners`
/// (counter-clockwise) and its sides' arcs `arcs` (empty: all straight).
fn windowed(corners: Vec<[f64; 2]>, arcs: Vec<Option<crate::recognize::ArcSide>>) -> CombinedSpec {
    use crate::recognize::Extrusion;
    CombinedSpec {
        size: [40.0, 40.0, 10.0],
        extrusions: vec![Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]],
            cutouts: vec![corners],
            arcs: vec![],
            cutout_arcs: if arcs.is_empty() { Vec::new() } else { vec![arcs] },
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    }
}

/// A window with rounded corners is sketched with its arcs after the outline, the lines and arcs
/// numbered on per kind across the loops, and only the outline's loop is the profile; the volume
/// keeps the rounded corners' material.
#[test]
fn a_window_with_rounded_corners_is_sketched_with_its_arcs() {
    use crate::recognize::ArcSide;
    let r = 3.0;
    let (lo, hi) = (10.0, 30.0);
    // Counter-clockwise round the window: a straight side, then the corner's arc.
    let corners = vec![[lo + r, lo], [hi - r, lo], [hi, lo + r], [hi, hi - r], [hi - r, hi], [lo + r, hi], [lo, hi - r], [lo, lo + r]];
    let arc = |cx: f64, cy: f64| Some(ArcSide { centre: [cx, cy], r, cw: false });
    let arcs = vec![None, arc(hi - r, lo + r), None, arc(hi - r, hi - r), None, arc(lo + r, hi - r), None, arc(lo + r, lo + r)];
    let spec = windowed(corners, arcs);
    let window = 400.0 - (4.0 - std::f64::consts::PI) * r * r;
    assert!((spec.volume() - (1600.0 - window) * 10.0).abs() < 1e-3, "{}", spec.volume());
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let features = json["features"].as_array().expect("features");
    let sketch = features.iter().find(|f| f["name"] == "Sketch1").expect("the outline's sketch");
    let ids: Vec<&str> = sketch["sketch"]["curves"].as_array().expect("curves").iter().map(|c| c["id"].as_str().expect("id")).collect();
    assert_eq!(ids, ["l1", "l2", "l3", "l4", "l5", "a1", "l6", "a2", "l7", "a3", "l8", "a4"]);
    let extrude = features.iter().find(|f| f["name"] == "Extrude1").expect("the outline's extrude");
    assert_eq!(extrude["profiles"]["loops"], serde_json::json!([["l1", "l2", "l3", "l4"]]));
}

/// A chamfer all round a window's rim removes the window's growth by the chamfer, a frustum: read
/// with the material on its left (clockwise round the void) the rim's corners turn the other
/// way, so their mitres add instead of taking away. Two carried sides of the outline meeting at
/// a sharp corner mitre there too.
#[test]
fn a_chamfered_window_rim_takes_its_frustum() {
    use crate::recognize::TopEdge;
    let mut spec = windowed(vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]], Vec::new());
    let sharp = spec.volume();
    let rim = TopEdge {
        r: 1.0,
        chamfer: Some(45.0),
        carried: vec![false; 4],
        cutout_carried: vec![vec![true; 4]],
        cut_carried: Vec::new(),
        cut_away: 0.0,
    };
    spec.top_edge = Some(rim.clone());
    // The 20 x 20 window grows to 22 x 22 over the 1 mm chamfer: (400 + 484 + 440) / 3 − 400.
    let frustum = (400.0 + 484.0 + 440.0) / 3.0 - 400.0;
    assert!((sharp - spec.volume() - frustum).abs() < 1e-9, "{}", sharp - spec.volume());
    // Two adjacent outline sides: two 0.5 mm² strips 40 mm long, less their mitre's v³ / 3.
    spec.top_edge = Some(TopEdge {
        r: 1.0,
        chamfer: Some(45.0),
        carried: vec![true, true, false, false],
        cutout_carried: Vec::new(),
        cut_carried: Vec::new(),
        cut_away: 0.0,
    });
    assert!((sharp - spec.volume() - (40.0 - 1.0 / 3.0)).abs() < 1e-9, "{}", sharp - spec.volume());
    // The design chamfers the window's rim edges, numbered after the outline's lines.
    spec.top_edge = Some(rim);
    let json = spec.to_design("").to_json();
    for l in ["l5", "l6", "l7", "l8"] {
        assert!(json.contains(&format!(":side:{l}|F")), "{l} chamfered: {json}");
    }
}

/// A chamfer round a pocket's rim at the top takes the same frustum as a window's does, and
/// goes out as its own feature picking the pocket's rim edges (the host names them).
#[test]
fn a_chamfered_pocket_rim_takes_its_frustum() {
    use crate::recognize::{Cut, TopEdge};
    let mut spec = windowed(Vec::new(), Vec::new());
    spec.extrusions[0].cutouts.clear();
    let square = |lo: f64, hi: f64| vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
    spec.cuts = vec![Cut { axis: Axis::Z, outline: square(10.0, 30.0), from: 6.0, to: 10.0, islands: Vec::new() }];
    let sharp = spec.volume();
    spec.top_edge = Some(TopEdge {
        r: 1.0,
        chamfer: Some(45.0),
        carried: vec![false; 4],
        cutout_carried: Vec::new(),
        cut_carried: vec![(0, 0, vec![true; 4])],
        cut_away: 0.0,
    });
    let frustum = (400.0 + 484.0 + 440.0) / 3.0 - 400.0;
    assert!((sharp - spec.volume() - frustum).abs() < 1e-9, "{}", sharp - spec.volume());
    let json = spec.to_design("").to_json();
    assert!(json.contains("ChamferTopPockets"), "{json}");
    assert!(!json.contains("\"ChamferTop1\""), "no outline edge carried: {json}");
}

/// A recess that takes most of a chamfered edge away (`shelf-bracket` of the corpus): its outline was read
/// without the corner the chamfer takes off beside it. The cut takes the corner too, or the chamfer would cut
/// it off again and leave a face with nothing behind it, and the design picks the edge where it is left.
#[test]
fn a_recess_under_a_chamfered_edge_takes_its_corner() {
    use crate::recognize::{Cut, TopEdge};
    let mut spec = windowed(Vec::new(), Vec::new());
    spec.extrusions[0].cutouts.clear();
    let along = |y: f64, z: f64| {
        let q = Axis::X.rotate([0.0, y, z]);
        [q[0], q[1]]
    };
    let outline = vec![along(30.0, 0.0), along(39.0, 0.0), along(40.0, 1.0), along(40.0, 5.0), along(30.0, 5.0)];
    let mut cut = Cut { axis: Axis::X, outline, from: 0.0, to: 30.0, islands: Vec::new() };
    let strip = [[30.0, 39.0, 0.0], [40.0, 39.0, 0.0], [40.0, 40.0, 1.0]];
    let band = super::edges::Band { facets: vec![(strip, [0.0, 0.5_f64.sqrt(), -0.5_f64.sqrt()])], indices: Vec::new() };
    let whole = cut.clone();
    assert!(!super::edges::fill_corner(&mut cut, &band, spec.size, 1e-3, true), "no chamfer at the top");
    assert_eq!(cut, whole);
    assert!(super::edges::fill_corner(&mut cut, &band, spec.size, 1e-3, false));
    assert_eq!(cut.outline, [along(30.0, 0.0), along(40.0, 0.0), along(40.0, 5.0), along(30.0, 5.0)]);
    assert!(!super::edges::fill_corner(&mut cut, &band, spec.size, 1e-3, false), "once is enough");
    spec.cuts = vec![cut];
    let outline = &spec.extrusions[0].outline;
    let carried = (0..4).map(|i| outline[i][1] > 39.0 && outline[(i + 1) % 4][1] > 39.0).collect();
    let edge = TopEdge { r: 1.0, chamfer: Some(45.0), carried, cutout_carried: Vec::new(), cut_carried: Vec::new(), cut_away: 30.0 };
    spec.bottom_edge = Some(edge);
    assert!(!spec.cuts_off_treated_edge(1e-3));
    let design = spec.to_design("");
    let picks = design.features.iter().find_map(|f| match &f.kind {
        crate::design::FeatureKind::Chamfer { edges, .. } => Some(edges.clone()),
        _ => None,
    });
    assert_eq!(picks, Some(vec![[35.0, 40.0, 0.0]]));
    // A piece on either side of the cut: both are picked, without the name they share.
    (spec.cuts[0].from, spec.cuts[0].to) = (10.0, 30.0);
    assert!(!spec.cuts_off_treated_edge(1e-3));
    let design = spec.to_design("");
    let both = design.features.iter().any(|f| {
        matches!(&f.kind, crate::design::FeatureKind::Chamfer { edges, edge_names, .. }
            if edge_names.is_empty() && edges.len() == 2 && edges.contains(&[5.0, 40.0, 0.0]) && edges.contains(&[35.0, 40.0, 0.0]))
    });
    assert!(both, "{}", design.to_json());
    // Nothing is left of the edge.
    (spec.cuts[0].from, spec.cuts[0].to) = (0.0, 40.0);
    assert!(spec.cuts_off_treated_edge(1e-3));
}

/// The band of a `c` deep 45° chamfer round the rim of a window at the face `top`, its corners
/// `corners` counter-clockwise and its sides' arcs `arcs`: a plane strip along each straight side
/// and a cone of four segments round each rounded corner.
fn rim_band(corners: &[[f64; 2]], arcs: &[Option<crate::recognize::ArcSide>], c: f64, top: f64) -> super::edges::Band {
    let h = 0.5_f64.sqrt();
    let mut facets: Vec<([Vec3; 3], Vec3)> = Vec::new();
    let n = corners.len();
    for i in 0..n {
        let (p, q) = (corners[i], corners[(i + 1) % n]);
        if let Some(a) = arcs[i] {
            // The corner's cone: from the rim (radius r, depth c) out to the face (radius r + c).
            let angle = |v: [f64; 2]| (v[1] - a.centre[1]).atan2(v[0] - a.centre[0]);
            let (t0, mut t1) = (angle(p), angle(q));
            if t1 < t0 {
                t1 += std::f64::consts::TAU;
            }
            let at = |th: f64, rad: f64, z: f64| [a.centre[0] + rad * th.cos(), a.centre[1] + rad * th.sin(), z];
            for k in 0..4 {
                let (u, w) = (t0 + (t1 - t0) * f64::from(k) / 4.0, t0 + (t1 - t0) * f64::from(k + 1) / 4.0);
                let m = f64::midpoint(u, w);
                let nrm = [-m.cos() * h, -m.sin() * h, h];
                facets.push(([at(u, a.r, top - c), at(w, a.r, top - c), at(w, a.r + c, top)], nrm));
                facets.push(([at(u, a.r, top - c), at(w, a.r + c, top), at(u, a.r + c, top)], nrm));
            }
        } else {
            // A straight strip, out into the material on the window loop's right.
            let len = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
            let o = [(q[1] - p[1]) / len, -(q[0] - p[0]) / len];
            let nrm = [-o[0] * h, -o[1] * h, h];
            let (p0, q0) = ([p[0], p[1], top - c], [q[0], q[1], top - c]);
            let (p1, q1) = ([p[0] + c * o[0], p[1] + c * o[1], top], [q[0] + c * o[0], q[1] + c * o[1], top]);
            facets.push(([p0, q0, q1], nrm));
            facets.push(([p0, q1, p1], nrm));
        }
    }
    super::edges::Band { facets, indices: Vec::new() }
}

/// A window whose corner radii are smaller than its rim chamfer's depth (Codex review of #265):
/// the chamfer widens the window, so its concave corner cones grow and never collapse; every rim
/// side is carried and the removed volume is the window's growth, ∫ A(g) − A(0) dg with the
/// rounded square A(g) = (20 + 2g)² − (4 − π)(1 + g)².
#[test]
fn a_window_rim_chamfer_deeper_than_its_corner_radii_is_read() {
    use crate::recognize::ArcSide;
    let (r, c) = (1.0, 2.0);
    let (lo, hi) = (10.0, 30.0);
    let corners = vec![[lo + r, lo], [hi - r, lo], [hi, lo + r], [hi, hi - r], [hi - r, hi], [lo + r, hi], [lo, hi - r], [lo, lo + r]];
    let arc = |cx: f64, cy: f64| Some(ArcSide { centre: [cx, cy], r, cw: false });
    let arcs = vec![None, arc(hi - r, lo + r), None, arc(hi - r, hi - r), None, arc(lo + r, hi - r), None, arc(lo + r, lo + r)];
    let mut spec = windowed(corners.clone(), arcs.clone());
    let sharp = spec.volume();
    let band = rim_band(&corners, &arcs, c, 10.0);
    let t = super::edges::verify_band(&spec, &band, 0.001, true).expect("a rim chamfer").expect("carried");
    assert_eq!(t.cutout_carried, vec![vec![true; 8]], "{t:?}");
    assert!((t.chamfer.expect("a chamfer") - 45.0).abs() < 1e-9 && (t.r - c).abs() < 1e-9, "{t:?}");
    spec.top_edge = Some(t);
    let area = |g: f64| (20.0 + 2.0 * g).powi(2) - (4.0 - std::f64::consts::PI) * (r + g).powi(2);
    // Simpson's rule, exact for the quadratic.
    let grown = c / 6.0 * (0.0 + 4.0 * (area(c / 2.0) - area(0.0)) + (area(c) - area(0.0)));
    assert!((sharp - spec.volume() - grown).abs() < 1e-6, "{} vs {grown}", sharp - spec.volume());
}

/// A rounded window in a narrow frame (Codex review of #265): the band facets are shared out by
/// their distance to the rim read clockwise round the void, so a corner cone's facet goes to the
/// window's rim, not to the outer outline that is nearly as far as the arc's ends.
#[test]
fn a_rim_cone_in_a_narrow_frame_goes_to_the_window() {
    use crate::recognize::ArcSide;
    let (r, c) = (10.0, 1.0);
    let (lo, hi) = (3.0, 37.0);
    let corners = vec![[lo + r, lo], [hi - r, lo], [hi, lo + r], [hi, hi - r], [hi - r, hi], [lo + r, hi], [lo, hi - r], [lo, lo + r]];
    let arc = |cx: f64, cy: f64| Some(ArcSide { centre: [cx, cy], r, cw: false });
    let arcs = vec![None, arc(hi - r, lo + r), None, arc(hi - r, hi - r), None, arc(lo + r, hi - r), None, arc(lo + r, lo + r)];
    let spec = windowed(corners.clone(), arcs.clone());
    let band = rim_band(&corners, &arcs, c, 10.0);
    let t = super::edges::verify_band(&spec, &band, 0.001, true).expect("a rim chamfer").expect("carried");
    assert_eq!(t.cutout_carried, vec![vec![true; 8]], "{t:?}");
    assert!(t.carried.iter().all(|&c| !c), "{t:?}");
}

/// A chamfer on an outer edge beside a window across a thin wall (Codex review of #265): the
/// strip's facets go to the edge their deepest corner lies on, though a centroid lies nearer the
/// window; the window's rim stays sharp.
#[test]
fn an_outer_chamfer_beside_a_thin_walled_window_stays_on_the_outline() {
    let spec = windowed(vec![[1.2, 10.0], [20.0, 10.0], [20.0, 30.0], [1.2, 30.0]], Vec::new());
    let h = 0.5_f64.sqrt();
    let (p0, q0, p1, q1) = ([0.0, 40.0, 9.0], [0.0, 0.0, 9.0], [1.0, 40.0, 10.0], [1.0, 0.0, 10.0]);
    let band = super::edges::Band { facets: vec![([p0, q0, q1], [-h, 0.0, h]), ([p0, q1, p1], [-h, 0.0, h])], indices: Vec::new() };
    let t = super::edges::verify_band(&spec, &band, 0.001, true).expect("an outer chamfer").expect("carried");
    assert_eq!(t.carried, vec![false, false, false, true], "{t:?}");
    assert!(t.cutout_carried.iter().flatten().all(|&c| !c), "{t:?}");
}

/// A bore ending beside a rounded outline corner (Codex review of #265): the material between
/// the arc and its chord stops the run-on, so the cylinder runs on only into the opening.
#[test]
fn a_bore_run_on_respects_a_rounded_outline_corner() {
    use crate::recognize::{ArcSide, CombinedHole};
    let mut spec = windowed(vec![[35.0, 30.0], [35.2, 30.0], [35.2, 38.0], [35.0, 38.0]], Vec::new());
    let z = &mut spec.extrusions[0];
    z.outline = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [30.0, 40.0], [0.0, 40.0]];
    z.arcs = vec![None, None, Some(ArcSide { centre: [30.0, 30.0], r: 10.0, cw: false }), None, None];
    spec.holes.push(CombinedHole {
        axis: Axis::X,
        centre: [36.0, 5.0],
        d: 0.4,
        from: 20.0,
        to: 35.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1").expect("the bore").clone();
    let both: f64 = hole["height"].as_str().expect("height").strip_prefix("hole_1_depth + ").map_or(0.0, |v| v.parse().expect("mm"));
    assert!(both <= 0.1 + 1e-9, "{hole}");
}

/// A thin wall between two openings past a bore's end stops its run-on (Codex review of #265),
/// however thin: the run-on is bounded by the first wall the bore's lines cross, not by samples.
#[test]
fn a_bore_run_on_stops_at_a_thin_wall_between_openings() {
    use crate::recognize::CombinedHole;
    let mut spec = windowed(vec![[20.0, 5.0], [20.255, 5.0], [20.255, 35.0], [20.0, 35.0]], Vec::new());
    spec.extrusions[0].cutouts.push(vec![[20.295, 5.0], [22.0, 5.0], [22.0, 35.0], [20.295, 35.0]]);
    spec.holes.push(CombinedHole {
        axis: Axis::X,
        centre: [20.0, 5.0],
        d: 4.0,
        from: 10.0,
        to: 20.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1").expect("the bore").clone();
    let both: f64 = hole["height"].as_str().expect("height").strip_prefix("hole_1_depth + ").map_or(0.0, |v| v.parse().expect("mm"));
    assert!((both - 0.1275).abs() <= 0.001, "{hole}");
}

/// A bore through an inner wall, from one opening into another, is drilled from where its wall
/// starts, half a millimetre on into both openings (a cylinder ending in the opening's wall
/// would leave a skin over it).
#[test]
fn a_bore_through_an_inner_wall_runs_into_both_openings() {
    use crate::recognize::CombinedHole;
    let mut spec = windowed(vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]], Vec::new());
    spec.holes.push(CombinedHole {
        axis: Axis::Y,
        centre: [5.0, -5.0],
        d: 4.0,
        from: 0.0,
        to: 10.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    spec.holes.push(CombinedHole {
        axis: Axis::Y,
        centre: [20.0, -5.0],
        d: 4.0,
        from: 30.0,
        to: 35.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole2").expect("the inner bore").clone();
    // Into the window at y = 30 half a millimetre; its far end lies in the wall, not run past.
    assert_eq!(hole["base"][1], "hole_2_from - 0.5");
    assert_eq!(hole["height"], "hole_2_depth + 0.5");
    let params = json["params"].as_array().expect("params");
    let value = |name: &str| params.iter().find(|p| p["name"] == name).map(|p| p["expr"].as_str().expect("expr").to_owned());
    assert_eq!(value("hole_2_from").as_deref(), Some("30 mm"));
    assert_eq!(value("hole_2_depth").as_deref(), Some("5 mm"));
}

/// A bore between two openings narrower than half a millimetre (Codex review of #265) runs on
/// into each by half its width only, never into the wall beyond.
#[test]
fn a_bore_runs_on_no_further_than_the_opening_it_ends_in() {
    use crate::recognize::CombinedHole;
    let mut spec = windowed(vec![[9.8, 5.0], [10.0, 5.0], [10.0, 35.0], [9.8, 35.0]], Vec::new());
    spec.extrusions[0].cutouts.push(vec![[20.0, 5.0], [20.2, 5.0], [20.2, 35.0], [20.0, 35.0]]);
    spec.holes.push(CombinedHole {
        axis: Axis::X,
        centre: [20.0, 5.0],
        d: 4.0,
        from: 10.0,
        to: 20.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1").expect("the bore").clone();
    let lo: f64 = hole["base"][0].as_str().expect("base").strip_prefix("hole_1_from - ").expect("run on").parse().expect("mm");
    let both: f64 = hole["height"].as_str().expect("height").strip_prefix("hole_1_depth + ").expect("run on").parse().expect("mm");
    assert!(lo > 0.0 && lo <= 0.1 && both - lo > 0.0 && both - lo <= 0.1, "{hole}");
}

/// A wall that juts into the bore's disc between the nine lines once sampled (Codex review of
/// #265) still bounds the run-on: the whole swept disc is checked, so the cylinder stops short
/// of the step at x = 20.1 instead of cutting a recess into it.
#[test]
fn a_bore_run_on_stops_at_a_wall_between_its_rim_lines() {
    use crate::recognize::CombinedHole;
    let window = vec![[20.0, 5.0], [22.0, 5.0], [22.0, 20.6], [20.1, 20.6], [20.1, 20.8], [22.0, 20.8], [22.0, 35.0], [20.0, 35.0]];
    let mut spec = windowed(window, Vec::new());
    spec.holes.push(CombinedHole {
        axis: Axis::X,
        centre: [20.0, 5.0],
        d: 4.0,
        from: 10.0,
        to: 20.0,
        chamfer: [0.0; 2],
        taper: 0.0,
        mouth: [None; 2],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let hole = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Hole1").expect("the bore").clone();
    let both: f64 = hole["height"].as_str().expect("height").strip_prefix("hole_1_depth + ").map_or(0.0, |v| v.parse().expect("mm"));
    assert!(both <= 0.05 + 1e-9, "{hole}");
}

/// A bore inside a pocket along its axis is the pocket's own wall read as a circle and is left
/// to the cut, but not one in an island the pocket leaves standing (Codex review of #268): that
/// material is still there to drill.
#[test]
fn a_bore_in_a_pockets_island_is_still_drilled() {
    let bore = super::holes::Bore {
        axis: Axis::Z,
        centre: [20.0, 20.0],
        r: 1.0,
        lo: 5.0,
        hi: 10.0,
        mouth: Vec::new(),
        slack: 0.0,
        polygon: Vec::new(),
    };
    let mut spec = windowed(vec![], Vec::new());
    spec.extrusions[0].cutouts.clear();
    let pocket = |islands: Vec<Vec<[f64; 2]>>| crate::recognize::Cut {
        axis: Axis::Z,
        outline: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
        from: 5.0,
        to: 10.0,
        islands,
    };
    spec.cuts = vec![pocket(Vec::new())];
    let open = super::with_holes(spec.clone(), std::slice::from_ref(&bore), &[[0.0; 2]], &[0.0], 0.001).expect("a spec");
    assert!(open.holes.is_empty(), "{:?}", open.holes);
    spec.cuts = vec![pocket(vec![vec![[17.0, 17.0], [23.0, 17.0], [23.0, 23.0], [17.0, 23.0]]])];
    let held = super::with_holes(spec, &[bore], &[[0.0; 2]], &[0.0], 0.001).expect("a spec");
    assert_eq!(held.holes.len(), 1, "{:?}", held.holes);
}

/// A closed mesh of unit cubes: cell (i, j, k) spans [i, i + 1] x [j, j + 1] x [k, k + 1] where
/// `filled` holds, within the `n` cells along each axis; each face between a filled cell and an
/// empty one (or the outside) is two triangles facing out of the filled cell.
fn voxels(n: [i32; 3], filled: &dyn Fn(i32, i32, i32) -> bool) -> Mesh {
    let full = |c: [i32; 3]| (0..3).all(|a| c[a] >= 0 && c[a] < n[a]) && filled(c[0], c[1], c[2]);
    let mut out: Vec<[Vec3; 3]> = Vec::new();
    for i in 0..n[0] {
        for j in 0..n[1] {
            for k in 0..n[2] {
                if !full([i, j, k]) {
                    continue;
                }
                for a in 0..3 {
                    for s in [-1, 1] {
                        let mut c = [i, j, k];
                        c[a] += s;
                        if full(c) {
                            continue;
                        }
                        // The face's plane across axis `a`, and its two other axes.
                        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
                        let at = |du: i32, dv: i32| {
                            let mut p = [f64::from(i), f64::from(j), f64::from(k)];
                            p[a] += if s > 0 { 1.0 } else { 0.0 };
                            p[u] += f64::from(du);
                            p[v] += f64::from(dv);
                            p
                        };
                        let mut outward = [0.0; 3];
                        outward[a] = f64::from(s);
                        quad(&mut out, at(0, 0), at(1, 0), at(1, 1), at(0, 1), outward);
                    }
                }
            }
        }
    }
    Mesh::new(out)
}

/// A block with a terraced pocket from its top (a counterbore: 12 x 12 mm and 3 deep, then
/// 6 x 6 mm on down to z = 4): one cut per floor, in slabs from the top, the deeper one's outline
/// its own floor, the upper one's both floors together.
#[test]
fn a_terraced_pocket_is_cut_in_slabs() {
    let mesh = voxels([20, 20, 10], &|i, j, k| {
        let wide = (4..16).contains(&i) && (4..16).contains(&j);
        let narrow = (7..13).contains(&i) && (7..13).contains(&j);
        !(wide && k >= 7 || narrow && k >= 4)
    });
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let cuts: Vec<(Axis, f64, f64, Vec<[f64; 2]>)> =
        spec.cuts.iter().map(|c| (c.axis, c.from, c.to, from_lowest(&silhouette_corners(&c.outline)))).collect();
    assert_eq!(
        cuts,
        [
            (Axis::Z, 4.0, 7.0, vec![[7.0, 7.0], [13.0, 7.0], [13.0, 13.0], [7.0, 13.0]]),
            (Axis::Z, 7.0, 10.0, vec![[4.0, 4.0], [16.0, 4.0], [16.0, 16.0], [4.0, 16.0]]),
        ]
    );
    assert!((spec.volume() - (4000.0 - 12.0 * 12.0 * 3.0 - 6.0 * 6.0 * 3.0)).abs() < 1e-6, "{}", spec.volume());
}

/// A block with an undercut pocket from its top (roadmap 11.3): a 4 x 4 mm neck from the top
/// down to z = 7, a 10 x 10 mm chamber under it (its ceiling faces down) down to z = 4, and a
/// 2 x 2 mm well on down to z = 2. Its floors face up in two planes and its ceiling down, so it
/// is no single cut along any axis; in slabs along Z between those levels it is three.
#[test]
fn an_undercut_pocket_is_cut_in_slabs() {
    let mesh = voxels([20, 20, 10], &|i, j, k| {
        let neck = (8..12).contains(&i) && (8..12).contains(&j) && k >= 7;
        let chamber = (5..15).contains(&i) && (5..15).contains(&j) && (4..7).contains(&k);
        let well = (9..11).contains(&i) && (9..11).contains(&j) && (2..4).contains(&k);
        !(neck || chamber || well)
    });
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let cuts: Vec<(Axis, f64, f64, Vec<[f64; 2]>)> =
        spec.cuts.iter().map(|c| (c.axis, c.from, c.to, from_lowest(&silhouette_corners(&c.outline)))).collect();
    assert_eq!(
        cuts,
        [
            (Axis::Z, 2.0, 4.0, vec![[9.0, 9.0], [11.0, 9.0], [11.0, 11.0], [9.0, 11.0]]),
            (Axis::Z, 4.0, 7.0, vec![[5.0, 5.0], [15.0, 5.0], [15.0, 15.0], [5.0, 15.0]]),
            (Axis::Z, 7.0, 10.0, vec![[8.0, 8.0], [12.0, 8.0], [12.0, 12.0], [8.0, 12.0]]),
        ]
    );
    assert!((spec.volume() - (4000.0 - 48.0 - 300.0 - 8.0)).abs() < 1e-6, "{}", spec.volume());
}

/// The ring's corners without those on a straight run (the voxels' unit steps along a side).
fn silhouette_corners(ring: &[[f64; 2]]) -> Vec<[f64; 2]> {
    crate::combined::silhouette::drop_collinear(ring, 1e-6)
}

/// Cuts along two axes may cross: a blind slot along X and one along Y meeting in the part
/// take their crossing out once.
#[test]
fn crossing_cuts_take_their_crossing_once() {
    let cut = |axis: Axis, outline: Vec<[f64; 2]>| crate::recognize::Cut { axis, outline, from: 0.0, to: 15.0, islands: vec![] };
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        // Along X in (y, z), along Y in (x, −z).
        curved_cuts: Vec::new(),
        cuts: vec![
            cut(Axis::X, vec![[8.0, 3.0], [12.0, 3.0], [12.0, 7.0], [8.0, 7.0]]),
            cut(Axis::Y, vec![[8.0, -7.0], [12.0, -7.0], [12.0, -3.0], [8.0, -3.0]]),
        ],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    assert!((spec.volume() - (4000.0 - 2.0 * 15.0 * 16.0 + 4.0 * 4.0 * 4.0)).abs() < 1e-6, "{}", spec.volume());
}

/// A cut's corner on the part's box (a triangular recess whose tip is the box's corner) is
/// pushed out along both its sides: SolidCraft's boolean cannot imprint a cut's corner on the
/// part's own edge (new-enclosure-of-flashforge-ad5x's recesses failed to rebuild without it).
#[test]
fn a_cuts_corner_on_the_box_is_pushed_out_along_its_sides() {
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        // Along Y in (x, −z): its tip at x = 20, z = 10, the box's corner.
        curved_cuts: Vec::new(),
        cuts: vec![crate::recognize::Cut {
            axis: Axis::Y,
            outline: vec![[20.0, -10.0], [16.0, -2.0], [12.0, -2.0]],
            from: 0.0,
            to: 3.0,
            islands: vec![],
        }],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let sketch =
        json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the cut's sketch").clone();
    let corners: Vec<[f64; 2]> = sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["fixed"] != true)
        .map(|p| [p["pos"][0].as_f64().expect("x"), p["pos"][1].as_f64().expect("y")])
        .collect();
    assert!(!corners.contains(&[20.0, -10.0]), "{corners:?}");
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let along = |d: [f64; 2]| corners.iter().any(|p| (p[0] - (20.0 + d[0])).abs() < 1e-3 && (p[1] - (-10.0 + d[1])).abs() < 1e-3);
    assert!(along([s, -s]) && along([1.0 / 5f64.sqrt(), -2.0 / 5f64.sqrt()]), "{corners:?}");
    // The spec keeps the cut as recognised.
    assert_eq!(spec.cuts[0].outline.len(), 3);
}

/// A recess through a tab that another outline cuts off (a tab standing proud of the front only
/// over part of the height, as on a printer enclosure's panel): the cut's corner on the tab's side
/// and its sides along the tab's side and top lie in the part's own faces, which SolidCraft's
/// boolean cannot imprint. They are pushed out where the tab holds nothing, so no corner of the
/// written cut lies on the tab's boundary, and the spec keeps the cut as recognised.
#[test]
fn a_cut_on_a_tabs_edge_is_pushed_off_the_tab() {
    let spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![
            // Seen along Z: the body from y = 2 and the tab x 5..15 in front of it.
            crate::recognize::Extrusion {
                axis: Axis::Z,
                outline: vec![[0.0, 2.0], [5.0, 2.0], [5.0, 0.0], [15.0, 0.0], [15.0, 2.0], [20.0, 2.0], [20.0, 20.0], [0.0, 20.0]],
                cutouts: vec![],
                arcs: vec![],
                cutout_arcs: Vec::new(),
            },
            // Seen along X (y, z): the tab only from z = 3 to 7.
            crate::recognize::Extrusion {
                axis: Axis::X,
                outline: vec![[2.0, 0.0], [20.0, 0.0], [20.0, 10.0], [2.0, 10.0], [2.0, 7.0], [0.0, 7.0], [0.0, 3.0], [2.0, 3.0]],
                cutouts: vec![],
                arcs: vec![],
                cutout_arcs: Vec::new(),
            },
        ],
        curved_cuts: Vec::new(),
        // Along Y in (x, −z), through the tab: a corner of it off, one side on its side x = 5,
        // one on its top z = 7.
        cuts: vec![crate::recognize::Cut {
            axis: Axis::Y,
            outline: vec![[5.0, -4.0], [5.0, -7.0], [8.0, -7.0]],
            from: 0.0,
            to: 2.0,
            islands: vec![],
        }],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let sketch =
        json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the cut's sketch").clone();
    let corners: Vec<[f64; 2]> = sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["fixed"] != true)
        .map(|p| [p["pos"][0].as_f64().expect("x"), p["pos"][1].as_f64().expect("y")])
        .filter(|p| p[0].abs() < 50.0)
        .collect();
    // On the tab's boundary: its side x = 5 or its top z = 7 (v = −7), within its extent.
    let on_tab = |p: &[f64; 2]| {
        ((p[0] - 5.0).abs() < 1e-6 && (-7.0..=-3.0).contains(&p[1])) || ((p[1] + 7.0).abs() < 1e-6 && (5.0..=15.0).contains(&p[0]))
    };
    assert!(!corners.iter().any(on_tab), "{corners:?}");
    assert_eq!(spec.cuts[0].outline.len(), 3);
}

/// The written outline of the first cut, its free corners in order.
fn written_cut(spec: &CombinedSpec) -> Vec<[f64; 2]> {
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let sketch =
        json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the cut's sketch").clone();
    sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["fixed"] != true)
        .map(|p| [p["pos"][0].as_f64().expect("x"), p["pos"][1].as_f64().expect("y")])
        .collect()
}

/// A part of a Z box and a Y outline holding material from x = 5 on (`notch`: from x = 4 over
/// z 1..2), with one Z cut through it.
fn beside_a_wall(cut: Vec<[f64; 2]>, notch: bool) -> CombinedSpec {
    // In (x, −z), counter-clockwise.
    let mut y_outline = vec![[5.0, -10.0], [20.0, -10.0], [20.0, 0.0], [5.0, 0.0]];
    if notch {
        y_outline = vec![[5.0, -10.0], [20.0, -10.0], [20.0, 0.0], [5.0, 0.0], [5.0, -1.0], [4.0, -1.0], [4.0, -2.0], [5.0, -2.0]];
    }
    CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![
            crate::recognize::Extrusion {
                axis: Axis::Z,
                outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
                cutouts: vec![],
                arcs: vec![],
                cutout_arcs: Vec::new(),
            },
            crate::recognize::Extrusion { axis: Axis::Y, outline: y_outline, cutouts: vec![], arcs: vec![], cutout_arcs: Vec::new() },
        ],
        curved_cuts: Vec::new(),
        cuts: vec![crate::recognize::Cut { axis: Axis::Z, outline: cut, from: 0.0, to: 10.0, islands: vec![] }],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    }
}

/// Corners and sides pushed off the part each on their own must not leave the written cut a
/// ring that crosses itself (Codex review of #300): then the cut stays as recognised.
#[test]
fn a_cut_pushed_off_the_part_stays_a_simple_ring() {
    let spec = beside_a_wall(vec![[7.0, 6.0], [7.0, 8.0], [5.0, 7.0], [5.0, 6.0], [6.0, 5.0]], false);
    let ring = written_cut(&spec);
    assert!(crate::recognize::combined_simple_ring_for_test(&ring, &spec.cuts[0].outline), "{ring:?}");
}

/// Material that another outline holds over only part of a cut's depth (a wall stepping out over
/// z 1..2) keeps the cut from growing into it (Codex review of #300).
#[test]
fn a_cut_does_not_grow_into_material_over_part_of_its_depth() {
    let spec = beside_a_wall(vec![[5.0, 4.0], [8.0, 4.0], [5.0, 7.0]], true);
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    assert!(!inside([4.5, 5.5]), "{ring:?}");
}

/// A narrow spike of material between the samples of a region added to the cut (the outline
/// reaching out to x = 4.5 over y 5.55..5.65 beside the cut's side on x = 5) keeps the cut from
/// growing over it (Codex review of #300).
#[test]
fn a_cut_does_not_grow_over_a_narrow_spike_of_material() {
    let mut spec = beside_a_wall(vec![[5.0, 4.0], [8.0, 4.0], [5.0, 7.0]], false);
    spec.extrusions = vec![crate::recognize::Extrusion {
        axis: Axis::Z,
        outline: vec![[5.0, 0.0], [20.0, 0.0], [20.0, 20.0], [5.0, 20.0], [5.0, 5.65], [4.5, 5.65], [4.5, 5.55], [5.0, 5.55]],
        cutouts: vec![],
        arcs: vec![],
        cutout_arcs: Vec::new(),
    }];
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    assert!(!inside([4.75, 5.6]), "{ring:?}");
}

/// A spike reaching exactly to the added region's far side has its corners on the region's
/// boundary and its sides crossing it only at those corners (Codex review of #300): the cut
/// must still not grow over it.
#[test]
fn a_cut_does_not_grow_over_a_spike_ending_on_the_regions_side() {
    let mut spec = beside_a_wall(vec![[5.0, 4.0], [8.0, 4.0], [5.0, 7.0]], false);
    spec.extrusions = vec![crate::recognize::Extrusion {
        axis: Axis::Z,
        outline: vec![[5.0, 0.0], [20.0, 0.0], [20.0, 20.0], [5.0, 20.0], [5.0, 5.65], [4.0, 5.65], [4.0, 5.55], [5.0, 5.55]],
        cutouts: vec![],
        arcs: vec![],
        cutout_arcs: Vec::new(),
    }];
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    assert!(!inside([4.75, 5.6]), "{ring:?}");
}

/// A thin band of another outline crossing only the tip of the region a corner push adds falls
/// between probes spread over the whole region's extent (Codex review of #300): the cut must not
/// grow over it.
#[test]
fn a_cut_does_not_grow_over_a_band_crossing_the_added_tip() {
    let mut spec = beside_a_wall(vec![[5.0, 5.6], [8.0, 4.0], [5.3, 15.0]], false);
    spec.extrusions[1].outline =
        vec![[4.125, -10.0], [20.0, -10.0], [20.0, 0.0], [5.0, 0.0], [5.0, -9.0], [4.15, -9.0], [4.15, 0.0], [4.125, 0.0]];
    spec.cuts[0].to = 8.0;
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    // (4.14, 6.04) at z = 4 is the band's.
    assert!(!inside([4.14, 6.04]), "{ring:?}");
}

/// Two thin bands of outlines across the cut, one along each profile coordinate, hold material
/// only where they cross, a small square no probe along either band's lines need meet (Codex
/// review of #300): the cut must not grow over it.
#[test]
fn a_cut_does_not_grow_over_where_two_thin_bands_cross() {
    let mut spec = beside_a_wall(vec![[5.0, 5.6], [8.0, 4.0], [5.3, 15.0]], false);
    spec.extrusions[1].outline =
        vec![[4.296, -10.0], [20.0, -10.0], [20.0, 0.0], [5.0, 0.0], [5.0, -9.0], [4.306, -9.0], [4.306, 0.0], [4.296, 0.0]];
    spec.extrusions.push(crate::recognize::Extrusion {
        axis: Axis::X,
        outline: vec![[0.0, 0.0], [5.61, 0.0], [5.61, 9.0], [5.762, 9.0], [5.762, 0.0], [5.772, 0.0], [5.772, 10.0], [0.0, 10.0]],
        cutouts: vec![],
        arcs: vec![],
        cutout_arcs: Vec::new(),
    });
    spec.cuts[0].to = 8.0;
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    // (4.301, 5.767) at z = 4 is where the bands cross.
    assert!(!inside([4.301, 5.767]), "{ring:?}");
}

/// Two adjacent corners each pushed on their own can together take in material neither of their
/// own regions holds (a post between them, where the side's tab is rightly refused, Codex
/// review of #300): the whole area the pushes add must be clear.
#[test]
fn a_cut_does_not_grow_over_material_between_two_pushed_corners() {
    let mut spec = beside_a_wall(vec![[5.0, 5.0], [8.0, 5.0], [8.0, 8.0], [5.0, 8.0]], false);
    spec.extrusions = vec![crate::recognize::Extrusion {
        axis: Axis::Z,
        outline: vec![
            [0.0, 2.0],
            [7.0, 2.0],
            [7.0, 3.0],
            [6.6, 3.0],
            [6.6, 4.15],
            [6.4, 4.15],
            [6.4, 3.0],
            [1.0, 3.0],
            [1.0, 5.0],
            [20.0, 5.0],
            [20.0, 20.0],
            [0.0, 20.0],
        ],
        cutouts: vec![],
        arcs: vec![],
        cutout_arcs: Vec::new(),
    }];
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    // (6.5, 4.1) is the post's.
    assert!(!inside([6.5, 4.1]), "{ring:?}");
}

/// A thin slanted rib of another outline passes between any depth samples (Codex review of
/// #300): the cut must not grow over what that outline holds anywhere through its depth.
#[test]
fn a_cut_does_not_grow_over_a_slanted_rib() {
    let mut spec = beside_a_wall(vec![[5.0, 4.0], [8.0, 4.0], [5.0, 7.0]], false);
    spec.extrusions[1].outline =
        vec![[0.0, -20.0], [20.0, -20.0], [20.0, 0.0], [5.0, 0.0], [5.0, -19.99], [3.405, 0.0], [3.4, 0.0], [4.92, -19.0], [0.0, -19.0]];
    spec.size = [20.0, 20.0, 20.0];
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    // (4.1, 5.6) at z = 8.75 is the rib's.
    assert!(!inside([4.1, 5.6]), "{ring:?}");
}

/// A slanted rib whose band through a shallow cut's depth lies between the samples and away
/// from the outline's corners (Codex review of #300): the band's ends bound the added region too.
#[test]
fn a_cut_does_not_grow_over_a_rib_band_between_samples() {
    let mut spec = beside_a_wall(vec![[5.0, 4.0], [8.0, 4.0], [5.0, 7.0]], false);
    spec.size = [20.0, 20.0, 200.0];
    spec.extrusions[0].outline = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    spec.extrusions[1].outline =
        vec![[5.0, -200.0], [20.0, -200.0], [20.0, 0.0], [5.0, 0.0], [5.0, -97.8], [0.11, 0.0], [0.10, 0.0], [5.0, -98.0]];
    spec.cuts[0].from = 80.0;
    spec.cuts[0].to = 81.0;
    let ring = written_cut(&spec);
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                c = !c;
            }
        }
        c
    };
    // (4.13, 5.6) at z = 80.5 is the rib's.
    assert!(!inside([4.13, 5.6]), "{ring:?}");
}

/// Along an axis without an outline the box's side is the part's boundary: a cut's side along
/// it is pushed out as a tab, as one along an outline is.
#[test]
fn a_cuts_side_on_the_box_without_an_outline_is_tabbed() {
    let mut spec = CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    // Along Y in (x, −z): a recess 4 wide at the part's high X side, from z 3 to 7.
    spec.cuts.push(crate::recognize::Cut {
        axis: Axis::Y,
        outline: vec![[16.0, -7.0], [20.0, -7.0], [20.0, -3.0], [16.0, -3.0]],
        from: 0.0,
        to: 3.0,
        islands: vec![],
    });
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let sketch =
        json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the cut's sketch").clone();
    let xs: Vec<f64> = sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["fixed"] != true)
        .map(|p| p["pos"][0].as_f64().expect("x"))
        .collect();
    assert!(xs.contains(&21.0), "{xs:?}");
}

/// A blind hole crossing a cut along another axis takes the crossing out once, as a cut there
/// would (Codex review of #275): the round blind cut becomes a hole after the cuts are read.
#[test]
fn a_blind_hole_crossing_a_cut_takes_the_crossing_once() {
    use crate::recognize::CombinedHole;
    let hole =
        CombinedHole { axis: Axis::X, centre: [10.0, 5.0], d: 4.0, from: 0.0, to: 15.0, chamfer: [0.0; 2], taper: 0.0, mouth: [None; 2] };
    let pocket = crate::recognize::Cut {
        axis: Axis::Y,
        outline: vec![[8.0, -7.0], [12.0, -7.0], [12.0, -3.0], [8.0, -3.0]],
        from: 0.0,
        to: 15.0,
        islands: vec![],
    };
    let spec = |cuts: Vec<crate::recognize::Cut>, holes: Vec<CombinedHole>| CombinedSpec {
        size: [20.0, 20.0, 10.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        cuts,
        curved_cuts: Vec::new(),
        holes,
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    // The hole (Ø4 round y 10, z 5, x 0 to 15) lies within the pocket's section (x 8 to 12, z 3
    // to 7) where they cross: 4 of its 15 mm are in the pocket (the crossing takes the hole as
    // traced chords, within a millionth of its circle).
    let whole = spec(vec![], vec![]).volume();
    let p = whole - spec(vec![pocket.clone()], vec![]).volume();
    let h = whole - spec(vec![], vec![hole.clone()]).volume();
    let both = spec(vec![pocket], vec![hole]).volume();
    assert!((both - (whole - p - h + h * 4.0 / 15.0)).abs() < 1e-3, "{both}");
}

/// An acute cut tip on the box whose two pushed corners snap to one point keeps its corner: no
/// zero-length side is written (Codex review of #275).
#[test]
fn an_acute_tip_on_the_box_is_not_pushed_into_one_point() {
    let spec = CombinedSpec {
        size: [120.0, 20.0, 20.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [120.0, 0.0], [120.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        curved_cuts: Vec::new(),
        cuts: vec![crate::recognize::Cut {
            axis: Axis::Y,
            outline: vec![[0.0, -10.0], [100.0, -9.99], [100.0, -9.98]],
            from: 0.0,
            to: 3.0,
            islands: vec![],
        }],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("").to_json()).expect("json");
    let sketch =
        json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the cut's sketch").clone();
    let corners: Vec<[f64; 2]> = sketch["sketch"]["points"]
        .as_array()
        .expect("points")
        .iter()
        .filter(|p| p["fixed"] != true)
        .map(|p| [p["pos"][0].as_f64().expect("x"), p["pos"][1].as_f64().expect("y")])
        .collect();
    let k = corners.len();
    let apart = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) > 1e-9;
    assert!((0..k).all(|i| apart(corners[i], corners[(i + 1) % k])), "{corners:?}");
}

/// A spherical bowl a straight cut cannot make is read as a curved cut (roadmap 11.3, RM-033):
/// a hemisphere cap of radius 5 mm as the only inside piece, its fitted surface spherical with
/// the piece's volume (closed at its rim) taken out exactly.
#[test]
fn a_spherical_bowl_piece_becomes_a_curved_cut() {
    use crate::mesh::Vec3;
    // A hemisphere cap, radius 5, centred at the origin, as a lat-long grid (nu around, nv from
    // the pole to the equator); each facet's normal points from the centre out.
    let (nu, nv, r) = (64_usize, 24_usize, 5.0);
    let pt = |i: usize, j: usize| {
        let phi = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
        let theta = std::f64::consts::FRAC_PI_2 * j as f64 / nv as f64;
        [r * theta.sin() * phi.cos(), r * theta.sin() * phi.sin(), r * theta.cos()]
    };
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for i in 0..nu {
        tris.push([pt(0, 0), pt(i, 1), pt(i + 1, 1)]);
        for j in 1..nv {
            let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    let facets: Vec<([Vec3; 3], Vec3)> = tris
        .iter()
        .map(|t| {
            let c = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            (*t, [c[0] / len, c[1] / len, c[2] / len])
        })
        .collect();
    let cx = super::cuts::Context {
        material: &|_| true,
        round: &|_, _, _, _| false,
        rings: &[],
        triangles: &tris,
        corner: [0.0; 3],
        volume: 1000.0,
        band_boxes: &[],
        bands_off_material: false,
        sections: &super::cuts::SectionCache::default(),
    };
    let (cuts, curved, noise) = super::cuts::find_cuts(&facets, [20.0, 20.0, 20.0], 1e-3, &cx).expect("finds");
    assert_eq!(cuts, Vec::<crate::recognize::Cut>::new());
    assert_eq!(noise, Vec::<[Vec3; 3]>::new());
    assert_eq!(curved.len(), 1, "{curved:?}");
    let crate::kinematic::KinematicSurface::Spherical { centre, radius, .. } = &curved[0].surface else {
        panic!("not spherical: {:?}", curved[0].surface);
    };
    assert!((radius - 5.0).abs() < 0.2, "radius {radius}");
    assert!((0..3).all(|k| centre[k].abs() < 0.2), "centre {centre:?}");
    // The hemisphere's volume 2/3 pi r^3 = 261.8 mm³, within the tessellation's 3 mm³.
    let want = 2.0 / 3.0 * std::f64::consts::PI * 125.0;
    assert!((curved[0].volume - want).abs() < 3.0, "volume {}", curved[0].volume);
}

/// A curved removal volume passes the acceptance checks a straight cut passes (roadmap 11.3,
/// RM-033): its facets lie on the fitted sphere, so `on_boundary` accepts them, the volume gate
/// takes the piece's volume out exactly, and the design writes a sphere cut with the host's
/// `center` field, the centre in the part's own frame also where the part sits elsewhere in the
/// file.
#[test]
fn a_curved_cut_passes_boundary_volume_and_design() {
    use crate::kinematic::KinematicSurface;
    let r = 5.0;
    let centre = [10.0, 10.0, 20.0];
    let bowl = 2.0 / 3.0 * std::f64::consts::PI * r * r * r;
    let spec = CombinedSpec {
        size: [20.0, 20.0, 20.0],
        extrusions: vec![crate::recognize::Extrusion {
            axis: Axis::Z,
            outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            cutouts: vec![],
            arcs: vec![],
            cutout_arcs: Vec::new(),
        }],
        cuts: Vec::new(),
        curved_cuts: vec![crate::recognize::CurvedCut {
            surface: KinematicSurface::Spherical { centre, radius: r, residual: 0.01 },
            volume: bowl,
        }],
        holes: Vec::new(),
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    };
    // A bowl cap facet (from the hemisphere the detection test builds) lies on the sphere: the
    // final boundary validation accepts it. Its normal faces into the cavity.
    let (nu, nv) = (48_usize, 12_usize);
    let pt = |i: usize, j: usize| {
        let phi = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
        let theta = std::f64::consts::FRAC_PI_2 * j as f64 / nv as f64;
        [centre[0] + r * theta.sin() * phi.cos(), centre[1] + r * theta.sin() * phi.sin(), centre[2] - r * theta.cos()]
    };
    let tol = 0.02;
    for i in 0..nu {
        for [a, b, c] in [[pt(0, 0), pt(i + 1, 1), pt(i, 1)], [pt(i, 12), pt(i + 1, 13), pt(i + 1, 12)]] {
            let n = {
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let cr = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
                [cr[0] / len, cr[1] / len, cr[2] / len]
            };
            assert!(super::on_boundary(&spec, &[a, b, c], n, tol), "cap facet ({i}) on the boundary");
        }
    }
    // The volume gate takes the bowl out exactly.
    assert!((spec.volume() - (8000.0 - bowl)).abs() < 1e-6, "spec volume {}", spec.volume());
    // The design writes a sphere cut with the host's `center` field, its centre local.
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("part").to_json()).expect("json");
    let value = |name: &str| json["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
    let sphere = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "sphere").expect("a sphere cut").clone();
    assert_eq!(sphere["center"], serde_json::json!(["ccut_1_x", "ccut_1_y", "ccut_1_z"]));
    assert_eq!(sphere["operation"], "cut");
    assert_eq!(value("ccut_1_x"), Some("10 mm".into()));
    assert_eq!(value("ccut_1_y"), Some("10 mm".into()));
    assert_eq!(value("ccut_1_z"), Some("20 mm".into()));
    // Where the part sits in the file moves only the move, not the sphere cut's local centre.
    let json2: serde_json::Value = serde_json::from_str(&spec.to_design_at("part", [5.0, -3.0, 12.5]).to_json()).expect("json");
    let value2 = |name: &str| json2["params"].as_array().expect("params").iter().find(|p| p["name"] == name).map(|p| p["expr"].clone());
    assert_eq!(value2("ccut_1_x"), Some("10 mm".into()));
    assert_eq!(value2("ccut_1_z"), Some("20 mm".into()));
}

/// `piece_volume` closes each rim loop in its own plane: a spherical band of the unit sphere
/// between z = -0.5 and z = 0.5 has volume pi*h/6*(3a^2 + 3b^2 + h^2) with a = b = sqrt(3)/2,
/// h = 1 — not the double cone a common apex would give.
#[test]
fn piece_volume_of_a_spherical_band_closes_each_rim_in_its_plane() {
    use crate::mesh::Vec3;
    let nu = 64_usize;
    let nv = 32_usize;
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for j in 0..nv {
        let z0 = -0.5 + j as f64 / nv as f64;
        let z1 = -0.5 + (j + 1) as f64 / nv as f64;
        let (r0, r1) = ((1.0 - z0 * z0).sqrt(), (1.0 - z1 * z1).sqrt());
        for i in 0..nu {
            let pt = |i: usize, r: f64, z: f64| {
                let phi = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
                [r * phi.cos(), r * phi.sin(), z]
            };
            let (a, b, c, d) = (pt(i, r0, z0), pt(i + 1, r0, z0), pt(i + 1, r1, z1), pt(i, r1, z1));
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    let facets: Vec<([Vec3; 3], Vec3)> = tris.iter().map(|t| (*t, [0.0, 0.0, 1.0])).collect();
    let vol = super::cuts::piece_volume_for_test(&facets).expect("band closes into two loops");
    let want = std::f64::consts::PI * 1.0 / 6.0 * (3.0 * 0.75 + 3.0 * 0.75 + 1.0);
    assert!((vol - want).abs() < 0.02, "band volume {vol} want {want}");
}
/// A mixed rest piece that no single fit explains is split into cells at its own face planes
/// (roadmap 11.3, RM-033), and each cell is read on its own: a lower hemisphere cap (r = 5 at
/// (10,10,10)) and an upper one (r = 2 at (12.5,10,10), excentric, so no single sphere fits
/// both), joined in their shared equator plane z = 10 by a flat strip, with tangent disks at the
/// poles. One piece, no single spherical fit, splits into two cells, each a spherical curved cut
/// whose ball lies within the cell's level span. The facets go through the same normal
/// processing as the pipeline (`surface::facets` + `along_axes`), not fabricated axis normals.
#[test]
fn a_mixed_piece_splits_into_cells_each_a_curved_cut() {
    use crate::mesh::Vec3;
    let (nu, nv) = (48_usize, 18_usize);
    let cap = |centre: Vec3, r: f64, up: bool| -> Vec<[Vec3; 3]> {
        let pt = |i: usize, j: usize| {
            let phi = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
            let theta = std::f64::consts::FRAC_PI_2 * j as f64 / nv as f64;
            let z = if up { centre[2] + r * theta.cos() } else { centre[2] - r * theta.cos() };
            [centre[0] + r * theta.sin() * phi.cos(), centre[1] + r * theta.sin() * phi.sin(), z]
        };
        let mut tris: Vec<[Vec3; 3]> = Vec::new();
        for i in 0..nu {
            tris.push(if up { [pt(0, 0), pt(i, 1), pt(i + 1, 1)] } else { [pt(0, 0), pt(i + 1, 1), pt(i, 1)] });
            for j in 1..nv {
                let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
                if up {
                    tris.push([a, b, c]);
                    tris.push([a, c, d]);
                } else {
                    tris.push([a, c, b]);
                    tris.push([a, d, c]);
                }
            }
        }
        tris
    };
    let mut tris = cap([10.0, 10.0, 10.0], 5.0, false);
    tris.extend(cap([12.5, 10.0, 10.0], 2.0, true));
    let ring = |cx: f64, r_ring: f64| -> Vec<[f64; 2]> {
        (0..nu)
            .map(|i| {
                let phi = 2.0 * std::f64::consts::PI * i as f64 / nu as f64;
                [cx + r_ring * phi.cos(), 10.0 + r_ring * phi.sin()]
            })
            .collect()
    };
    // The flat strip in the shared equator plane z = 10, touching the lower rim circle (r = 5
    // around (10,10)) at (15,10) and the upper one (r = 2 around (12.5,10)) at (14.5,10), and
    // tangent disks at the poles (z = 5 and z = 12): real face planes, so the piece has
    // end-facet levels there after the production normal processing.
    let strip = [[14.5, 9.5], [15.0, 9.5], [15.0, 10.5], [14.5, 10.5]];
    for w in 0..4 {
        let [a, b] = [strip[w], strip[(w + 1) % 4]];
        tris.push([[a[0], a[1], 10.0], [b[0], b[1], 10.0], [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]) + 0.25, 10.0]]);
    }
    for [a, b, c] in crate::synth::triangulate(&ring(10.0, 7.0), &[]) {
        tris.push([[a[0], a[1], 5.0], [c[0], c[1], 5.0], [b[0], b[1], 5.0]]);
    }
    for [a, b, c] in crate::synth::triangulate(&ring(12.5, 4.0), &[]) {
        tris.push([[a[0], a[1], 12.0], [b[0], b[1], 12.0], [c[0], c[1], 12.0]]);
    }
    // The production facet pipeline: cross-product normals, then `along_axes` at the part's
    // tolerance (20 mm part -> 0.02 mm).
    let tol = 0.02;
    let mesh = Mesh::new(tris);
    let facets: Vec<([Vec3; 3], Vec3)> =
        crate::surface::facets(&mesh).into_iter().map(|(t, n)| (t, super::along_axes(&t, n, tol))).collect();
    // The part is the 20 mm box minus the two spherical cavities, so a ball cut that leaves
    // its cell removes no material.
    let material = |p: Vec3| {
        (0.0..=20.0).contains(&p[0])
            && (0.0..=20.0).contains(&p[1])
            && (0.0..=12.0).contains(&p[2])
            && crate::mesh::length(crate::mesh::sub(p, [10.0, 10.0, 10.0])) >= 5.0
            && crate::mesh::length(crate::mesh::sub(p, [12.5, 10.0, 10.0])) >= 2.0
    };
    let cx = super::cuts::Context {
        material: &material,
        round: &|_, _, _, _| false,
        rings: &[],
        triangles: &mesh.triangles,
        corner: [0.0; 3],
        volume: 8000.0,
        band_boxes: &[],
        bands_off_material: false,
        sections: &super::cuts::SectionCache::default(),
    };
    let found = super::cuts::find_cuts(&facets, [20.0, 20.0, 20.0], tol, &cx);
    let (cuts, curved, noise) = match found {
        Ok(v) => v,
        Err(e) => panic!("finds: {e:?}"),
    };
    assert_eq!(cuts, Vec::<crate::recognize::Cut>::new());
    assert_eq!(noise, Vec::<[Vec3; 3]>::new());
    assert_eq!(curved.len(), 2, "{curved:?}");
    // Each cell's fitted sphere: radius 5 (lower cap, z = 5..10) and 2 (upper cap, z = 10..12),
    // each ball within its cell's span, so each cell's volume is its hemisphere.
    let mut got: Vec<(f64, f64)> = curved
        .iter()
        .map(|c| match &c.surface {
            crate::kinematic::KinematicSurface::Spherical { radius, .. } => (*radius, c.volume),
            other => panic!("not spherical: {other:?}"),
        })
        .collect();
    got.sort_by(|a, b| a.0.total_cmp(&b.0));
    let want = [2.0 / 3.0 * std::f64::consts::PI * 8.0, 2.0 / 3.0 * std::f64::consts::PI * 125.0];
    assert!((got[0].0 - 2.0).abs() < 0.2 && (got[1].0 - 5.0).abs() < 0.2, "radii {:?}", got.iter().map(|g| g.0).collect::<Vec<_>>());
    assert!((got[0].1 - want[0]).abs() < 8.0 && (got[1].1 - want[1]).abs() < 8.0, "volumes {got:?}");
}

/// Blocks with boxes taken out of them where a piece of the removal volume is no single cut
/// (roadmap 11.3): its floors or ceilings alone are inside (their walls lie on the outlines'
/// sides), or a cut along one axis would leave its walls running on past the cut's span. Found
/// by random voxel parts; each is cut exactly, SolidCraft rebuilds them.
#[test]
fn removal_volumes_bounded_by_outline_sides_are_cut() {
    type Removed = [([i32; 3], [i32; 3])];
    let parts: [&Removed; 3] = [
        &[([6, 5, 4], [12, 9, 8]), ([6, 4, 0], [7, 12, 6]), ([6, 1, 6], [10, 2, 8])],
        &[([1, 7, 5], [12, 10, 8]), ([10, 2, 5], [12, 7, 6]), ([9, 0, 2], [11, 12, 8]), ([2, 7, 6], [7, 12, 7])],
        &[([7, 1, 3], [12, 12, 7]), ([8, 0, 6], [11, 5, 7]), ([8, 4, 3], [10, 11, 8])],
    ];
    for removed in parts {
        let mesh = voxels([12, 12, 8], &|i, j, k| {
            !removed.iter().any(|(lo, hi)| (lo[0]..hi[0]).contains(&i) && (lo[1]..hi[1]).contains(&j) && (lo[2]..hi[2]).contains(&k))
        });
        let (spec, _) = recognize_combined(&mesh).unwrap_or_else(|r| panic!("{removed:?}: {r:?}"));
        assert!((spec.volume() - mesh.volume()).abs() < 1e-6, "{removed:?}: {} vs {}", spec.volume(), mesh.volume());
    }
}

/// A 10 mm cube with a pyramid on a diamond base standing out of its +X side over its whole
/// height (apex 3 mm out): four slanted faces, each tilted to every axis, that no band takes.
fn diamond_bump_box() -> Mesh {
    let (lo, hi) = (0.0, 10.0);
    let mut triangles: Vec<[Vec3; 3]> = Vec::new();
    let quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| [[a, b, c], [a, c, d]];
    triangles.extend(quad([lo, lo, lo], [lo, hi, lo], [hi, hi, lo], [hi, lo, lo]));
    triangles.extend(quad([lo, lo, hi], [hi, lo, hi], [hi, hi, hi], [lo, hi, hi]));
    triangles.extend(quad([lo, lo, lo], [hi, lo, lo], [hi, lo, hi], [lo, lo, hi]));
    triangles.extend(quad([lo, hi, lo], [lo, hi, hi], [hi, hi, hi], [hi, hi, lo]));
    triangles.extend(quad([lo, lo, lo], [lo, lo, hi], [lo, hi, hi], [lo, hi, lo]));
    // The +X side: the square around the diamond's hole, then the pyramid.
    let on = |y: f64, z: f64| -> Vec3 { [hi, y, z] };
    let (a, b, c, d) = (on(0.0, 0.0), on(10.0, 0.0), on(10.0, 10.0), on(0.0, 10.0));
    let (s, e, n, w) = (on(5.0, 0.0), on(8.0, 5.0), on(5.0, 10.0), on(2.0, 5.0));
    let apex = [13.0, 5.0, 5.0];
    triangles.extend([[s, b, e], [b, c, e], [c, n, e], [n, d, w], [d, a, w], [a, s, w]]);
    triangles.extend([[s, e, apex], [e, n, apex], [n, w, apex], [w, s, apex]]);
    // Face every triangle away from the centre (the part is star-shaped about it).
    let centre = [5.0, 5.0, 5.0];
    for t in &mut triangles {
        let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let mid = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        if crate::mesh::dot(normal, sub(mid, centre)) < 0.0 {
            t.swap(1, 2);
        }
    }
    Mesh::new(triangles)
}

/// The faces gate's residue (roadmap 11.5, RM-035): the gate's tilted facets, in the mesh's own
/// coordinates, from the attempt that left the fewest — so nothing when an attempt passed the
/// gate (the bump's band attempts set its slanted faces aside), and nothing for a plain box.
#[test]
fn the_tilted_residue_is_what_the_faces_gate_refuses() {
    let bump = diamond_bump_box();
    assert!((bump.volume() - (1000.0 + 30.0 * 3.0 / 3.0)).abs() < 1e-9, "{}", bump.volume());
    let refusal = recognize_combined(&bump).expect_err("a slanted bump is not read");
    assert!(super::stage(&refusal) > 0, "{refusal:?}");
    assert_eq!(super::tilted_residue(&bump), vec![]);
    assert_eq!(super::tilted_residue(&crate::recognize::tests::block(10.0, 10.0, 10.0, [0.0; 3])), vec![]);
    assert_eq!(crate::recognize::tilted_residue(&bump), vec![]);
    // The recorder keeps the attempt with the fewest tilted facets, moved back by the origin.
    let tilted = |x: f64| -> ([Vec3; 3], Vec3) { ([[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]], [0.6, 0.64, 0.48]) };
    let square = ([[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [0.0, 0.0, 1.0]);
    super::TILTED_RESIDUE.with(|r| *r.borrow_mut() = Some(super::Recording::Nothing));
    super::record_tilted(&[tilted(1.0), tilted(2.0), square], [10.0, 0.0, 0.0]);
    super::record_tilted(&[tilted(3.0), square], [10.0, 0.0, 0.0]);
    super::record_tilted(&[tilted(4.0), tilted(5.0)], [10.0, 0.0, 0.0]);
    let kept = super::TILTED_RESIDUE.with(|r| r.borrow_mut().take());
    assert!(matches!(&kept, Some(super::Recording::Fewest(t)) if *t == vec![tilted(13.0)]), "{}", kept.is_some());
    // Outside the measurement nothing is recorded.
    super::record_tilted(&[tilted(1.0)], [0.0; 3]);
    let _ = recognize_combined(&bump);
    assert!(super::TILTED_RESIDUE.with(|r| r.borrow().is_none()));
}

/// SolidCraft's export of `round-slots-source.json` (roadmap 11.3, curved roofs): a 50 x 30 x 14
/// block with an R5 round slot along X from x = 8 to 34 breaking out of the bottom (its curved
/// roof) and an R4 groove along Y from y = 6 to 24 breaking out of the top, both blind. The round
/// walls are set aside as curved walls; each slot's two flat ends, each a piece of ends alone,
/// run towards each other and meet as one blind cut.
#[test]
fn blind_round_slots_meet_at_their_ends() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/round-slots.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let cuts: Vec<_> = spec.cuts.iter().map(|c| (c.axis, c.from, c.to)).collect();
    assert_eq!(cuts, [(Axis::X, 8.0, 34.0), (Axis::Y, 6.0, 24.0)]);
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// Two R5 round slots along X one behind the other (x = 8 to 18 and 24 to 34, both breaking out
/// of the bottom of a 44 x 24 x 12 block, SolidCraft 0.80.0 from
/// `tests/data/round-slots-coaxial-source.json`): each end meets only the nearest end facing
/// back, so the bridge between them stays, in whatever order the facets come.
#[test]
fn coaxial_round_slots_stay_two_in_any_facet_order() {
    let mesh = fixture(include_bytes!("../../tests/data/round-slots-coaxial.stl"));
    let n = mesh.triangles.len();
    for k in 0..3 {
        let mut triangles = mesh.triangles.clone();
        match k {
            1 => triangles.reverse(),
            2 => triangles.rotate_left(n / 3),
            _ => {}
        }
        let (spec, _) = recognize_combined(&Mesh::new(triangles)).expect("combined");
        let cuts: Vec<_> = spec.cuts.iter().map(|c| (c.axis, c.from, c.to)).collect();
        assert_eq!(cuts, [(Axis::X, 8.0, 18.0), (Axis::X, 24.0, 34.0)]);
    }
}

/// SolidCraft's export of `tests/data/dimples-source.json` (roadmap 11.3, spherical cuts): a
/// 40 x 30 x 12 block with an R4 dimple 2 deep in its top, an R3 dimple 1.5 deep in the floor of a
/// 16 x 18 x 4 pocket and an R3 ball centred on the vertical edge at x = 40, y = 0. Each ball's
/// facets are set aside before the bands and bores and read as a sphere cut, its removed volume
/// exact from its own facets.
#[test]
fn dimples_become_sphere_cuts() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/dimples.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    let mut balls: Vec<[f64; 4]> = spec
        .curved_cuts
        .iter()
        .map(|c| match c.surface {
            crate::kinematic::KinematicSurface::Spherical { centre, radius, .. } => {
                [centre[0], centre[1], centre[2], radius].map(crate::mesh::snap_mm)
            }
            _ => panic!("not a sphere: {:?}", c.surface),
        })
        .collect();
    balls.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(balls, [[9.0, 9.0, 14.0, 4.0], [28.0, 15.0, 9.5, 3.0], [40.0, 0.0, 6.0, 3.0]]);
    assert_eq!(spec.cuts.len(), 1, "the pocket");
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
    // Each cut's volume is its ball's part inside the block: a cap 2 deep of R4, a cap 1.5 deep of
    // R3 and a quarter of an R3 ball.
    let cap = |r: f64, h: f64| std::f64::consts::PI * h * h * (3.0 * r - h) / 3.0;
    let mut volumes: Vec<f64> = spec.curved_cuts.iter().map(|c| c.volume).collect();
    volumes.sort_by(f64::total_cmp);
    let expected = [cap(3.0, 1.5), std::f64::consts::PI * 9.0, cap(4.0, 2.0)];
    for (v, e) in volumes.iter().zip(expected) {
        assert!((v - e).abs() < 0.02 * e, "{v} vs {e}");
    }
}

/// Roadmap 11.3 (see `research/cuts-inside-2026-12-19.md`): a conical recess in the floor of
/// a pocket — a 60 x 60 x 20 block with a 40 x 40 x 12 pocket, whose floor at z = 8 carries a
/// cone 3 deep down to its apex at (30, 30, 5), opening through an R5 rim. The cone's facets
/// are set aside with the balls' and read as a cone cut, its removed volume exact from the
/// patch alone.
#[test]
fn a_conical_recess_in_a_pocket_floor_becomes_a_cone_cut() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/cone-recess-pocket.stl"));
    let (spec, _) = recognize_combined(&mesh).expect("combined");
    assert_eq!(spec.curved_cuts.len(), 1, "{:?}", spec.curved_cuts);
    match &spec.curved_cuts[0].surface {
        crate::kinematic::KinematicSurface::Conical { axis, apex, half_angle, height, .. } => {
            assert!(axis[2] > 0.999, "axis {axis:?}");
            assert_eq!(apex.map(crate::mesh::snap_mm), [30.0, 30.0, 5.0]);
            assert!((half_angle - (5.0_f64 / 3.0).atan()).abs() < 1e-3, "half-angle {half_angle}");
            assert_eq!(crate::mesh::snap_mm(*height), 3.0);
        }
        other => panic!("not a cone: {other:?}"),
    }
    // The cone from its apex to the rim plane: a third of the disc's area times its height.
    assert!((spec.curved_cuts[0].volume - 25.0 * std::f64::consts::PI).abs() < 0.02, "{}", spec.curved_cuts[0].volume);
    assert_eq!(spec.cuts.len(), 1, "the pocket");
    assert!(crate::check::volume_matches(spec.volume(), mesh.volume()), "{} vs {}", spec.volume(), mesh.volume());
}

/// The recess's cone is set aside with all its facets, and nothing else is.
#[test]
fn take_cones_sets_aside_the_recess() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/cone-recess-pocket.stl"));
    let mut facets: Vec<([crate::mesh::Vec3; 3], crate::mesh::Vec3)> = crate::surface::facets(&mesh);
    let n = facets.len();
    let found = super::cones::take_cones(&mut facets, [60.0, 60.0, 20.0], 0.01);
    assert_eq!(found.cuts.len(), 1);
    assert_eq!(facets.len() + found.facets.len(), n);
}

/// A cone standing on the part (a spike), not cut into it, is no removal: it fits the conical
/// classifier, but its facets face away from the axis, so none is taken.
#[test]
fn a_convex_cone_is_no_cone_cut() {
    use crate::mesh::{Vec3, cross, dot, length, sub};
    let seg = 24;
    let apex = [5.0, 5.0, 9.0];
    let ring = |i: usize| -> Vec3 {
        let u = i as f64 / seg as f64 * std::f64::consts::TAU;
        [5.0 + u.cos(), 5.0 + u.sin(), 4.0]
    };
    let mut facets = Vec::new();
    for i in 0..seg {
        let t = [apex, ring(i + 1), ring(i)];
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let n = n.map(|c| c / length(n));
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        // Away from the axis: the spike's own facing.
        let n = if dot(n, sub(c, [5.0, 5.0, c[2]])) < 0.0 { n.map(|c| -c) } else { n };
        facets.push((t, n));
    }
    let n = facets.len();
    let found = super::cones::take_cones(&mut facets, [10.0, 10.0, 10.0], 0.01);
    assert_eq!(found.cuts.len(), 0);
    assert_eq!(facets.len(), n);
}

/// Each of the fixture's three balls is set aside with all its facets, and nothing else is.
#[test]
fn take_spheres_sets_aside_each_ball() {
    let mesh = fixture(include_bytes!("../../../../plugin/revmesh/tests/dimples.stl"));
    let mut facets: Vec<([crate::mesh::Vec3; 3], crate::mesh::Vec3)> = crate::surface::facets(&mesh);
    let n = facets.len();
    let size = [40.0, 30.0, 12.0];
    let found = super::spheres::take_spheres(&mut facets, size, 0.01);
    assert_eq!(found.cuts.len(), 3);
    assert_eq!(facets.len() + found.facets.len(), n);
}

/// A ball joined on top of a block (a dome) bends the other way: no removal, nothing set aside.
#[test]
fn a_dome_is_no_sphere_cut() {
    use crate::mesh::Vec3;
    let (r, nu, nv) = (5.0, 24, 8);
    let at = |i: usize, j: usize| -> Vec3 {
        let (u, v) = (i as f64 / nu as f64 * std::f64::consts::TAU, j as f64 / nv as f64 * std::f64::consts::FRAC_PI_2);
        [10.0 + r * v.sin() * u.cos(), 10.0 + r * v.sin() * u.sin(), 4.0 + r * v.cos()]
    };
    let mut facets = Vec::new();
    for i in 0..nu {
        for j in 0..nv {
            for t in [[at(i, j), at(i, j + 1), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i + 1, j)]] {
                let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
                let len = crate::mesh::length(n);
                if len > 1e-12 {
                    // Outward from the dome's centre: convex.
                    let n = n.map(|c| c / len);
                    let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                    let out = crate::mesh::dot(n, crate::mesh::sub(c, [10.0, 10.0, 4.0])) > 0.0;
                    facets.push((t, if out { n } else { n.map(|c| -c) }));
                }
            }
        }
    }
    let n = facets.len();
    let found = super::spheres::take_spheres(&mut facets, [20.0, 20.0, 9.0], 0.01);
    assert_eq!(found.cuts.len(), 0);
    assert_eq!(facets.len(), n);
}

/// A recess in a top face, fanned from its apex to one rim ring (`cone`) or tessellated in rings
/// over a hemisphere: only the hemisphere is a sphere cut, though the cone's corners all lie on
/// one sphere too.
#[test]
fn a_cone_fan_is_no_sphere_cut() {
    use crate::mesh::{Vec3, cross, dot, length, sub};
    let (seg, c0) = (16usize, [5.0, 5.0, 10.0]);
    let ring = |r: f64, z: f64, i: usize| -> Vec3 {
        let u = i as f64 / seg as f64 * std::f64::consts::TAU;
        [c0[0] + r * u.cos(), c0[1] + r * u.sin(), z]
    };
    let facet = |t: [Vec3; 3], inside: bool| {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let mut n = n.map(|c| c / length(n));
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        // Recess facets face the ball's centre; the top face faces up.
        if inside == (dot(n, sub(c0, c)) < 0.0) {
            n = n.map(|c| -c);
        }
        (t, n)
    };
    let top = || -> Vec<_> {
        (0..seg)
            .flat_map(|i| {
                let (a, b, c, d) = (ring(1.0, 10.0, i), ring(1.0, 10.0, i + 1), ring(3.0, 10.0, i), ring(3.0, 10.0, i + 1));
                [([a, c, d], [0.0, 0.0, 1.0]), ([a, d, b], [0.0, 0.0, 1.0])]
            })
            .collect()
    };
    let mut cone = top();
    cone.extend((0..seg).map(|i| facet([[5.0, 5.0, 9.0], ring(1.0, 10.0, i), ring(1.0, 10.0, i + 1)], true)));
    assert_eq!(super::spheres::take_spheres(&mut cone, [10.0, 10.0, 10.0], 0.01).cuts.len(), 0);

    let rings = 6;
    let at = |i: usize, j: usize| -> Vec3 {
        let v = j as f64 / rings as f64 * std::f64::consts::FRAC_PI_2;
        if j == 0 {
            return [c0[0], c0[1], c0[2] - 1.0];
        }
        let u = i as f64 / seg as f64 * std::f64::consts::TAU;
        [c0[0] + v.sin() * u.cos(), c0[1] + v.sin() * u.sin(), c0[2] - v.cos()]
    };
    let mut bowl = top();
    for i in 0..seg {
        bowl.push(facet([at(i, 0), at(i, 1), at(i + 1, 1)], true));
        for j in 1..rings {
            bowl.push(facet([at(i, j), at(i, j + 1), at(i + 1, j + 1)], true));
            bowl.push(facet([at(i, j), at(i + 1, j + 1), at(i + 1, j)], true));
        }
    }
    assert_eq!(super::spheres::take_spheres(&mut bowl, [10.0, 10.0, 10.0], 0.01).cuts.len(), 1);
}

/// Roadmap 11.3 (see `research/cuts-inside-2026-12-19.md`): the same treatment on a cut's
/// *ceiling* rim — the fixtures are the pocket-floor ones mirrored (z -> 20 - z), the cavity
/// now opening on the bottom face with its treated rim at z = 12 — carries too, with no
/// change to the mechanism: the hypotheses run both ways round the band, the round's centres
/// and the volume terms are signed per side.
#[test]
fn a_treatment_on_a_cavity_ceiling_rim_is_carried() {
    let chamfer = fixture(include_bytes!("../../../../plugin/revmesh/tests/cavity-ceiling-chamfer.stl"));
    let (spec, _) = recognize_combined(&chamfer).expect("the chamfered ceiling rim is carried");
    assert_eq!(spec.cut_edges.len(), 1);
    let e = &spec.cut_edges[0];
    assert!((e.r - 2.0).abs() < 1e-6 && e.chamfer, "{e:?}");
    let round = fixture(include_bytes!("../../../../plugin/revmesh/tests/cavity-ceiling-round.stl"));
    let (spec, _) = recognize_combined(&round).expect("the rounded ceiling rim is carried");
    assert_eq!(spec.cut_edges.len(), 1);
    let e = &spec.cut_edges[0];
    assert!((e.r - 2.0).abs() < 1e-6 && !e.chamfer && (e.z - 12.0).abs() < 1e-6, "{e:?}");
    assert!(e.concave, "the cavity's ceiling treatment fills the rim's corner");
    assert!(crate::check::volume_matches(spec.volume(), round.volume()), "{} vs {}", spec.volume(), round.volume());
}

/// Roadmap 11.3 (see `research/cuts-inside-2026-12-19.md`): a round or a 45° chamfer along the
/// rim where a pocket's floor meets its walls is carried as one treatment of the cut's rim
/// (`CombinedSpec::cut_edges`), written as one fillet or chamfer of the rim's edges. Both
/// fixtures are watertight synthetic plates (60 x 60 x 20, a 40 x 40 pocket with a 2 mm
/// treatment at its floor): the walls and the floor, touching only through the treatment set
/// aside, read as the one cut the rim belongs to, not a channel over a floor slab.
#[test]
fn a_treatment_on_a_pocket_floor_rim_is_carried() {
    let chamfer = fixture(include_bytes!("../../../../plugin/revmesh/tests/pocket-floor-chamfer.stl"));
    let (spec, _) = recognize_combined(&chamfer).expect("the chamfered rim is carried");
    assert_eq!(spec.cut_edges.len(), 1);
    let e = &spec.cut_edges[0];
    assert!((e.r - 2.0).abs() < 1e-6 && e.chamfer, "{e:?}");
    let round = fixture(include_bytes!("../../../../plugin/revmesh/tests/pocket-floor-round.stl"));
    let (spec, _) = recognize_combined(&round).expect("the rounded rim is carried");
    assert_eq!(spec.cut_edges.len(), 1);
    let e = &spec.cut_edges[0];
    assert!((e.r - 2.0).abs() < 1e-6 && !e.chamfer, "{e:?}");
    assert!(e.concave, "the pocket's floor treatment fills the rim's corner");
}

/// A 60 x 40 x 12 block, outlined along `along`, with one cut into it.
fn block_with(along: Axis, outline: Vec<P2>, cut: crate::recognize::Cut) -> CombinedSpec {
    CombinedSpec {
        size: [60.0, 40.0, 12.0],
        extrusions: vec![crate::recognize::Extrusion { axis: along, outline, cutouts: vec![], arcs: vec![], cutout_arcs: vec![] }],
        curved_cuts: Vec::new(),
        cuts: vec![cut],
        holes: vec![],
        top_edge: None,
        bottom_edge: None,
        step_edges: Vec::new(),
        cut_edges: Vec::new(),
    }
}

/// `n` chords of the circle round `c`, from `from` on over `turn` degrees, both ends included.
fn chords(c: P2, r: f64, from: f64, turn: f64, n: u32) -> Vec<P2> {
    (0..=n)
        .map(|k| {
            let t = (from + turn * f64::from(k) / f64::from(n)).to_radians();
            [c[0] + r * t.cos(), c[1] + r * t.sin()].map(crate::mesh::snap_mm)
        })
        .collect()
}

/// A slot's ring round `c`: its ends `len` apart, meshed in chords, its long axis `angle` from X.
fn slot_ring(c: P2, len: f64, r: f64, angle: f64) -> Vec<P2> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let end = |s: f64| [c[0] + s * len / 2.0 * cos, c[1] + s * len / 2.0 * sin];
    [chords(end(1.0), r, angle - 90.0, 180.0, 24), chords(end(-1.0), r, angle + 90.0, 180.0, 24)].concat()
}

fn rect(w: f64, h: f64) -> Vec<P2> {
    vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
}

/// The design's JSON with the part's corner at `at`, and its parameters' expressions.
fn written(spec: &CombinedSpec, at: Vec3) -> (serde_json::Value, std::collections::HashMap<String, String>) {
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_at("", at).to_json()).expect("json");
    let text = |v: &serde_json::Value| v.as_str().expect("text").to_owned();
    let params = json["params"].as_array().expect("params").iter().map(|p| (text(&p["name"]), text(&p["expr"]))).collect();
    (json, params)
}

/// How many curves of each type the sketch `name` has, construction lines left out: lines, arcs.
fn curve_counts(json: &serde_json::Value, name: &str) -> (usize, usize) {
    let sketch = json["features"].as_array().expect("features").iter().find(|f| f["name"] == name).expect("the sketch");
    let curves = sketch["sketch"]["curves"].as_array().expect("curves");
    let count = |t: &str| curves.iter().filter(|c| c["type"] == t && c["construction"] != true).count();
    (count("line"), count("arc"))
}

#[test]
fn a_cut_with_two_round_ends_is_a_slot() {
    use crate::recognize::Cut;
    // From above, and from the front, where the sketch's second axis runs down: both placed in the file.
    let top = Cut { axis: Axis::Z, outline: slot_ring([22.0, 15.0], 16.0, 3.0, 30.0), from: 8.0, to: 12.0, islands: vec![] };
    let spec = block_with(Axis::Z, rect(60.0, 40.0), top);
    let (json, params) = written(&spec, [5.0, 0.0, 0.0]);
    assert_eq!(curve_counts(&json, "Cut1Sketch"), (2, 2));
    let value = |name: &str| params.get(name).map(String::as_str);
    assert_eq!(
        ["cut_1_slot_len", "cut_1_slot_w", "cut_1_slot_angle", "cut_1_len"].map(value),
        [Some("16 mm"), Some("6 mm"), Some("30 deg"), Some("4 mm")]
    );
    assert!(!params.contains_key("cut_1_1_len"), "{params:?}");
    // It hangs from the face it opens on, so its length is its depth,
    assert_eq!(value("cut_1_0"), Some("extrude_z_0 + extrude_z_len - cut_1_len"));
    // unless another cut goes on from its floor.
    let mut spec = spec;
    spec.cuts.push(Cut { from: 5.0, to: 8.0, ..spec.cuts[0].clone() });
    assert_eq!(written(&spec, [0.0; 3]).1["cut_1_0"], "extrude_z_0 + extrude_z_len - 4 mm");

    let front = Cut { axis: Axis::Y, outline: slot_ring([22.0, -7.0], 10.0, 2.0, 0.0), from: 0.0, to: 5.0, islands: vec![] };
    let spec = block_with(Axis::Z, rect(60.0, 40.0), front);
    let (json, params) = written(&spec, [0.0; 3]);
    let value = |name: &str| params.get(name).map(String::as_str);
    assert_eq!(value("cut_1_slot_len"), Some("10 mm"));
    assert_eq!(value("cut_1_slot_z"), Some("extrude_z_0 + extrude_z_len - 5 mm"), "7 mm above the bottom");
    let sketch = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1Sketch").expect("the sketch");
    let middle = sketch["sketch"]["points"].as_array().expect("points").iter().find(|p| p["id"] == "p6").expect("the middle");
    assert_eq!(middle["pos"], serde_json::json!([22.0, -7.0]));
    assert_eq!(middle["exprs"]["y"], "-(cut_1_slot_z - extrude_z_0)");
}

#[test]
fn round_runs_in_a_cut_are_arcs() {
    use crate::recognize::Cut;
    // Two ends of different size: arcs with a diameter each, no slot.
    let ring = [chords([35.0, 20.0], 5.0, -90.0, 180.0, 24), chords([20.0, 20.0], 3.0, 90.0, 180.0, 24)].concat();
    let cut = |outline: Vec<P2>, islands: Vec<Vec<P2>>| Cut { axis: Axis::Z, outline, from: 8.0, to: 12.0, islands };
    let spec = block_with(Axis::Z, rect(60.0, 40.0), cut(ring, vec![]));
    let volume = spec.volume();
    let (json, params) = written(&spec, [0.0; 3]);
    assert_eq!(curve_counts(&json, "Cut1Sketch"), (2, 2));
    let mut round: Vec<&str> = params.iter().filter(|(k, _)| k.starts_with("cut_1_arc_")).map(|(_, v)| v.as_str()).collect();
    round.sort_unstable();
    assert_eq!(round, ["10 mm", "6 mm"]);
    assert!((spec.volume() - volume).abs() < 1e-12, "what was recognised stays on the mesh's chords");

    // A groove round a post: two circles, the post the profile's hole.
    let circle = |r: f64| chords([30.0, 20.0], r, 0.0, 360.0, 48)[..48].to_vec();
    let (json, params) = written(&block_with(Axis::Z, rect(60.0, 40.0), cut(circle(9.0), vec![circle(4.0)])), [0.0; 3]);
    assert_eq!(curve_counts(&json, "Cut1Sketch"), (0, 4));
    let has = |v: &str| params.iter().any(|(k, e)| k.starts_with("cut_1_") && k.ends_with("_d") && e == v);
    assert!(has("18 mm") && has("8 mm"), "{params:?}");
    let groove = json["features"].as_array().expect("features").iter().find(|f| f["name"] == "Cut1").expect("the cut");
    assert_eq!(groove["profiles"]["loops"], serde_json::json!([["a1", "a2"]]));
}

#[test]
fn polygons_and_jagged_cuts_stay_straight() {
    use crate::recognize::Cut;
    let hexagon = chords([30.0, 20.0], 8.0, 0.0, 360.0, 6)[..6].to_vec();
    let twelve = chords([30.0, 20.0], 8.0, 0.0, 360.0, 12)[..12].to_vec();
    let saw =
        vec![[10.0, 10.0], [50.0, 10.0], [50.0, 20.0], [42.0, 26.0], [40.0, 20.0], [31.0, 27.0], [30.0, 20.0], [21.0, 24.0], [10.0, 20.0]];
    for ring in [hexagon, twelve, saw] {
        let n = ring.len();
        let cut = Cut { axis: Axis::Z, outline: ring, from: 8.0, to: 12.0, islands: vec![] };
        let (json, params) = written(&block_with(Axis::Z, rect(60.0, 40.0), cut), [0.0; 3]);
        assert_eq!(curve_counts(&json, "Cut1Sketch"), (n, 0));
        assert!(!params.keys().any(|k| k.contains("_arc_") || k.contains("slot")), "{params:?}");
    }
}

#[test]
fn a_cut_with_a_treated_rim_keeps_its_chords() {
    use crate::recognize::{Cut, CutEdge, TopEdge};
    let cut = Cut { axis: Axis::Z, outline: slot_ring([30.0, 20.0], 16.0, 3.0, 0.0), from: 8.0, to: 12.0, islands: vec![] };
    let mut spec = block_with(Axis::Z, rect(60.0, 40.0), cut);
    spec.cut_edges = vec![CutEdge { cut: 0, z: 8.0, r: 0.5, chamfer: false, concave: true }];
    assert_eq!(curve_counts(&written(&spec, [0.0; 3]).0, "Cut1Sketch"), (50, 0));
    // So does one the band on the part's face runs round too.
    spec.cut_edges.clear();
    spec.top_edge = Some(TopEdge {
        r: 0.5,
        chamfer: None,
        carried: vec![false; 4],
        cutout_carried: vec![],
        cut_carried: vec![(0, 0, vec![true; 50])],
        cut_away: 0.0,
    });
    assert_eq!(curve_counts(&written(&spec, [0.0; 3]).0, "Cut1Sketch"), (50, 0));
}

#[test]
fn an_outline_meshed_along_its_axis_gets_its_arcs() {
    use crate::recognize::{Cut, TopEdge};
    // The profile seen along X: a 40 x 12 box with a round top corner of 6 mm.
    let mut outline = vec![[0.0, 0.0], [40.0, 0.0]];
    outline.extend(chords([34.0, 6.0], 6.0, 0.0, 90.0, 16));
    outline.push([0.0, 12.0]);
    let pocket = Cut { axis: Axis::X, outline: vec![[5.0, 2.0], [9.0, 2.0], [9.0, 6.0], [5.0, 6.0]], from: 0.0, to: 5.0, islands: vec![] };
    let mut spec = block_with(Axis::X, outline, pocket);
    let (json, params) = written(&spec, [0.0; 3]);
    assert_eq!(curve_counts(&json, "Sketch1"), (4, 1));
    assert!(params.iter().any(|(k, v)| k.starts_with("outline_x_arc_") && v == "12 mm"), "{params:?}");
    // Its sides are named by the edges a treatment rounds: those keep them.
    spec.top_edge = Some(TopEdge { r: 0.5, chamfer: None, carried: vec![], cutout_carried: vec![], cut_carried: vec![], cut_away: 0.0 });
    assert_eq!(curve_counts(&written(&spec, [0.0; 3]).0, "Sketch1"), (20, 0));
}

/// A cut on the circle of one of the part's own arcs has that circle; along the arc itself it goes
/// straight across a hollow, and keeps its chords along a rim.
#[test]
fn a_cut_along_the_parts_arc_does_not_lie_in_it() {
    use crate::recognize::{ArcSide, Cut};
    // The block's right end is a hollow of 20 mm radius, 20 mm to either side of its middle.
    let hollow = ArcSide { centre: [60.0, 20.0], r: 20.0, cw: true };
    // A cut up to it, its ring read counter-clockwise: the far side runs down the hollow's wall.
    let mut up_to = vec![[30.0, 10.0]];
    up_to.extend(chords([60.0, 20.0], 20.0, 210.0, -60.0, 16));
    up_to.push([30.0, 30.0]);
    let cut = Cut { axis: Axis::Z, outline: up_to.clone(), from: 8.0, to: 12.0, islands: vec![] };
    let mut spec = block_with(Axis::Z, vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]], cut);
    spec.extrusions[0].arcs = vec![None, Some(hollow), None, None];
    let (corners, arcs) = spec.cut_arcs(Axis::Z, &up_to).expect("read");
    assert_eq!((corners.len(), arcs.iter().flatten().count()), (4, 0), "{corners:?}");
    // Seen along another axis the part's arc says nothing.
    let (_, arcs) = spec.cut_arcs(Axis::X, &up_to).expect("read");
    assert_eq!(arcs.iter().flatten().count(), 1);

    // On the circle but away from the arc: the part's own circle, read from three short sides.
    let mut away = chords([60.0, 20.0], 20.003, 300.0, 12.0, 3);
    away.push([66.0, 12.0]);
    let (_, arcs) = spec.cut_arcs(Axis::Z, &away).expect("read");
    let circles: Vec<_> = arcs.into_iter().flatten().collect();
    assert_eq!(circles, [ArcSide { cw: false, ..hollow }]);

    // A rim: no way round it.
    let mut rim = chords([40.0, 20.0], 20.0, -30.0, 60.0, 16);
    rim.extend([[45.0, 30.0], [45.0, 10.0]]);
    spec.extrusions[0].outline = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
    spec.extrusions[0].arcs = vec![None, Some(ArcSide { centre: [40.0, 20.0], r: 20.0, cw: false }), None, None];
    let (corners, arcs) = spec.cut_arcs(Axis::Z, &rim).expect("read");
    assert_eq!((corners.len(), arcs.iter().flatten().count()), (rim.len(), 0));
    assert!(rim.iter().all(|p| corners.contains(p)), "{corners:?}");

    // A cut round a disc the part ends in: its wall runs on into the disc's rim, on the one circle.
    spec.extrusions[0].outline = vec![[0.0, 15.0], [40.0, 15.0], [40.0, 25.0], [0.0, 25.0]];
    let disc = [48.0, 20.0];
    spec.extrusions[0].arcs = vec![None, Some(ArcSide { centre: disc, r: 89.0_f64.sqrt(), cw: false }), None, None];
    let open = (5.0_f64 / 8.0).atan().to_degrees();
    let mut round = vec![[10.0, 15.0]];
    round.extend(chords(disc, 89.0_f64.sqrt(), 180.0 + open, -2.0 * open, 8));
    round.push([10.0, 25.0]);
    let (corners, arcs) = spec.cut_arcs(Axis::Z, &round).expect("read");
    assert_eq!(corners.len(), 4, "{corners:?}");
    let circles: Vec<_> = arcs.into_iter().flatten().collect();
    assert_eq!(circles, [ArcSide { centre: disc, r: 89.0_f64.sqrt(), cw: true }]);
}

/// A design with arcs SolidCraft cannot build is written again with the mesh's own sides before the
/// next reader gets the part.
#[test]
fn a_part_with_arcs_is_tried_again_with_its_chords() {
    use crate::import::{ImportOptions, import_mesh};
    use crate::recognize::{Cut, CutStyle};
    let cut = Cut { axis: Axis::Z, outline: slot_ring([22.0, 15.0], 16.0, 3.0, 30.0), from: 8.0, to: 12.0, islands: vec![] };
    let spec = block_with(Axis::Z, rect(60.0, 40.0), cut);
    assert!(spec.reads_arcs());
    let json = |style| serde_json::from_str::<serde_json::Value>(&spec.design_at("", [0.0; 3], style).to_json()).expect("json");
    let straight = json(CutStyle { arcs: false, ..CutStyle::default() });
    assert_eq!(curve_counts(&json(CutStyle::default()), "Cut1Sketch"), (2, 2));
    assert_eq!(curve_counts(&straight, "Cut1Sketch"), (50, 0));
    // Under the finished part's fillets and chamfers the floor stays where it is.
    let start = |design: &serde_json::Value| {
        let params = design["params"].as_array().expect("params").clone();
        params.iter().find(|p| p["name"] == "cut_1_0").expect("a start")["expr"].as_str().expect("expr").to_owned()
    };
    assert!(start(&straight).ends_with(" - cut_1_len"));
    assert_eq!(start(&json(CutStyle { hang: false, ..CutStyle::default() })), "extrude_z_0 + extrude_z_len - 4 mm");

    let options = ImportOptions::default();
    let mut result = import_mesh(&fixture(include_bytes!("../../../../plugin/revmesh/tests/combined-pocket.stl")), "part.stl", &options);
    let place = result.read_by.expect("read by a reader");
    result.cut_arcs = true;
    let straight = result.next_try(&options, true).expect("once more");
    assert!(straight.straight_cuts && straight.read_after.is_none());
    // Without arcs the next reader is up, free to write its own.
    result.cut_arcs = false;
    let next = result.next_try(&straight, true).expect("the next reader");
    assert!(!next.straight_cuts);
    assert_eq!(next.read_after, Some(place));
}
