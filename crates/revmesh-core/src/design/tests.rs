use super::{
    DesignBuilder, Extent, FORMAT, FeatureKind, MeshData, Operation, Plane, Profiles, fmt_number, polygon_sketch_arcs, rectangle_sketch,
};
use crate::design::line_arc_tangent;
use crate::design::sketch::{Constraint, SketchCurve};
use crate::mesh::Mesh;
use crate::recognize::{ArcSide, SplineSide};

#[test]
fn numbers_drop_trailing_zero() {
    assert_eq!(fmt_number(60.0), "60");
    assert_eq!(fmt_number(2.5), "2.5");
}

/// Roadmap 7.3: a mesh coordinate that survives a single-precision round trip is written as one
/// (the precision STL stores it in, so the design stays small), anything finer keeps its full
/// double-precision value, so parts far from the origin lose nothing in the mesh fallback.
#[test]
fn mesh_coordinates_keep_double_precision_beyond_f32() {
    let stl_precision = f64::from(0.1_f32); // 0.10000000149011612 as a double
    let mesh = Mesh::new(vec![[[stl_precision, 0.0, 0.0], [1_000_000.001, 0.0, 0.0], [0.5, 0.0, 0.0]]]);
    let json = serde_json::to_string(&MeshData::new("Body1", mesh)).expect("serializes");
    assert!(json.contains(r#""positions":[0.1,0.0,0.0,1000000.001,0.0,0.0,0.5,0.0,0.0]"#), "{json}");
}

/// A mesh body shares its corners: each distinct corner (bit for bit) is written once, numbered by
/// first use, and the triangles index them — the same triangles, a third of the size.
#[test]
#[allow(clippy::many_single_char_names)] // the tetrahedron's corners, as in the geometry
fn mesh_bodies_share_their_corners() {
    let (o, x, y, z) = ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]);
    let mesh = Mesh::new(vec![[o, y, x], [o, x, z], [o, z, y], [x, y, z]]);
    assert_eq!(super::shared_vertices(&mesh), [0, 1, 2, 0, 2, 3, 0, 3, 1, 2, 1, 3]);
    let json: serde_json::Value = serde_json::to_value(MeshData::new("Body1", mesh.clone())).expect("serializes");
    assert_eq!(json["positions"], serde_json::json!([0.0, 0.0, 0.0, 0.0, 10.0, 0.0, 10.0, 0.0, 0.0, 0.0, 0.0, 10.0]));
    // Read back, the indexed vertices are the mesh's triangles, corner for corner.
    let positions: Vec<f64> = json["positions"].as_array().expect("array").iter().map(|v| v.as_f64().expect("number")).collect();
    let corners: Vec<[f64; 3]> = json["triangles"]
        .as_array()
        .expect("array")
        .iter()
        .map(|i| {
            let i = usize::try_from(i.as_u64().expect("index")).expect("fits");
            [positions[3 * i], positions[3 * i + 1], positions[3 * i + 2]]
        })
        .collect();
    assert_eq!(corners, mesh.triangles.iter().flatten().copied().collect::<Vec<_>>());
}

/// Sharing is lossless: `-0.0` and `0.0` (different bits) stay different vertices, and an empty
/// mesh has none.
#[test]
fn shared_corners_are_bit_for_bit() {
    let mesh = Mesh::new(vec![[[0.0, 0.0, 0.0], [-0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
    assert_eq!(super::shared_vertices(&mesh), [0, 1, 2, 2, 0, 3]);
    assert_eq!(super::shared_vertices(&Mesh::default()), Vec::<u32>::new());
    let json = serde_json::to_string(&MeshData::new("Body1", Mesh::default())).expect("serializes");
    assert!(json.contains(r#""positions":[],"triangles":[]"#), "{json}");
}

#[test]
fn builder_numbers_features_and_reserves_bodies() {
    let mut b = DesignBuilder::new("t");
    let first =
        b.feature("Sketch1", vec![], FeatureKind::Sketch { plane: Plane::Origin { name: "XY" }, sketch: rectangle_sketch(1.0, 1.0) });
    let second = b.feature(
        "Extrude1",
        vec!["Body1".into()],
        FeatureKind::Extrude { sketch: first, profiles: Profiles::All, extent: Extent::positive("1"), operation: Operation::NewBody },
    );
    let design = b.build();
    assert_eq!((first, second, design.next_id), (1, 2, 3));
    assert_eq!(design.reserved_body_names, ["Body1"]);
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid JSON");
    assert_eq!(json["format"], FORMAT);
    assert_eq!(json["features"][1]["type"], "extrude");
    assert_eq!(json["features"][1]["profiles"]["type"], "all");
    assert!(json["features"][0].get("body_names").is_none());
}

/// A spline side neighbouring an arc side gets no `Tangent` constraint from the arc's chord
/// test: the spline's endpoint chord may touch the arc's circle, but that is not tangency of the
/// curves (review finding on #150). A genuinely straight tangent side still gets one.
#[test]
fn a_spline_neighbour_gets_no_false_tangent_to_an_arc() {
    let corners: Vec<[f64; 2]> = vec![[0.0, 0.0], [10.0, 0.0], [5.0, 5.0]];
    let arc = ArcSide { centre: [10.0, 5.0], r: 5.0, cw: false };
    let spline = SplineSide { pts: vec![[0.0, 0.0], [5.0, -2.0], [10.0, 0.0]] };
    let tangents_of = |sketch: &super::sketch::Sketch| -> Vec<(usize, usize)> {
        sketch
            .constraints
            .iter()
            .filter_map(|c| match c {
                Constraint::Tangent { a, b, .. } => Some((*a, *b)),
                _ => None,
            })
            .collect()
    };
    // Side 0 a spline, side 1 the arc: the spline's chord [0,0]-[10,0] touches the arc's circle,
    // but no Tangent may involve the spline's curve (index 0).
    let arcs = vec![None, Some(arc), None];
    let splines = vec![Some(spline.clone()), None, None];
    let sketch = polygon_sketch_arcs(&corners, &arcs, &splines, &[None, None, None], &[None, None, None], &[None, None, None], &[]);
    assert!(matches!(sketch.curves[0], SketchCurve::Spline { .. }), "side 0 is the spline");
    let tangents = tangents_of(&sketch);
    assert!(tangents.iter().all(|&(a, b)| a != 0 && b != 0), "no tangent on the spline: {tangents:?}");
    // Control: the same side as a straight line is truly tangent and does get the constraint.
    let sketch =
        polygon_sketch_arcs(&corners, &arcs, &[None, None, None], &[None, None, None], &[None, None, None], &[None, None, None], &[]);
    let tangents = tangents_of(&sketch);
    assert!(tangents.iter().any(|&(a, b)| a == 0 || b == 0), "the straight side is tangent: {tangents:?}");
}

/// SolidCraft moves the walls until a `Tangent` holds: a side whose arc has its centre 0.1 mm off the
/// perpendicular is not tangent, although its line passes the centre at the radius to a micrometre.
#[test]
fn a_nearly_tangent_side_is_not_held_tangent() {
    assert!(line_arc_tangent([0.0, 0.0], [20.0, 0.0], [20.0, 5.0], 5.0));
    let centre = [19.9, 5.0_f64];
    assert!(!line_arc_tangent([0.0, 0.0], [20.0, 0.0], centre, 5.0_f64.hypot(0.1)));
}

#[test]
fn blends_parted_have_one_edge_each_and_share_the_size() {
    let mut b = DesignBuilder::new("part");
    let edges = vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]];
    let kind = |edges: &[[f64; 3]], names: &[&str]| FeatureKind::Chamfer {
        edge_names: names.iter().map(|&n| n.to_owned()).collect(),
        edges: edges.to_vec(),
        distance: "c".into(),
        distance2: Some("c_2".into()),
        corner: None,
        tangent_chain: None,
    };
    b.feature("Chamfer1", vec![], kind(&edges, &["a", "b"]));
    b.feature("Chamfer2", vec![], kind(&edges[..1], &[]));
    let mut design = b.build();
    assert!(design.has_joint_blends());
    design.part_blends();
    assert!(!design.has_joint_blends());
    let names: Vec<&str> = design.features.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Chamfer1_1", "Chamfer1_2", "Chamfer2"]);
    for (k, name) in ["a", "b"].into_iter().enumerate() {
        let FeatureKind::Chamfer { edge_names, edges: picked, distance, distance2, tangent_chain, .. } = &design.features[k].kind else {
            panic!()
        };
        assert_eq!((edge_names.as_slice(), picked.as_slice()), ([name.to_owned()].as_slice(), &edges[k..=k]));
        assert_eq!((distance.as_str(), distance2.as_deref(), *tangent_chain), ("c", Some("c_2"), Some(false)));
    }
    let mut ids: Vec<u32> = design.features.iter().map(|f| f.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}
