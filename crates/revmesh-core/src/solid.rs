//! The solid fallback: a part no recogniser takes is handed to SolidCraft's own mesh conversion
//! (`mesh_convert` with the `reconstruct` method, which fits planes, cylinders, cones, spheres and
//! tori to the mesh), so the import opens as a solid instead of a mesh body wherever that works.
//!
//! The solid has no sketches and no dimensions: it is its own outcome
//! ([`crate::outcome::OutcomeClass::Solid`]) and never counts as a recognised part.
//!
//! The host's conversion can go wrong without saying so (measured on the corpus: solids that miss
//! the mesh's volume by a third), so nothing is written unchecked. The plugin stages the
//! [`candidate`] in the app's sandbox, runs [`COMMANDS`] on it and [`check`] judges the replies:
//!
//! - the history evaluates, and gives one closed body;
//! - its volume and its area match the mesh's within the import's 1% rule;
//! - points on the solid (a point on every face; both ends and the middle of every edge) lie on
//!   the mesh, and every facet of the mesh lies on the surface of one of the solid's faces, within
//!   the deviation limit every rebuild is held to ([`crate::check::deviation_limit`]);
//! - no planar face has a boundary that touches itself: SolidCraft reports such a solid as sound,
//!   but cannot triangulate it, so it could neither be exported nor shown.
//!
//! The sandbox cannot export the solid's own triangles, so the third point stands in for the
//! two-way sampled distance; `examples/recognition_rate.rs` measures that one as well, and counts
//! a solid only where both agree. Whatever is missing, refused or off keeps the mesh body.

use serde_json::Value;

use crate::check::{TriGrid, deviation_limit, volume_error, volume_matches};
use crate::design::{ConvertMethod, Design, FeatureKind};
use crate::import::{ImportOptions, ImportResult, SelfCheck, design_is_mesh_body};
use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};
use crate::outcome::{Attempt, HostRebuild, Outcome, OutcomeEvidence};
use crate::report::{LossItem, LossKind};

/// Above this many triangles the conversion is not tried. The import waits for it, it cannot be
/// cancelled while it runs, and on the corpus no part above this size converted: they failed or
/// ran for more than a minute.
pub const MAX_SOLID_TRIANGLES: usize = 10_000;

/// The commands whose replies [`check`] reads, in its order.
pub const COMMANDS: [&str; 4] = ["document.inspect", "inspect.measure", "model.faces", "model.edges"];

/// How far a fitted face may lie from the mesh's vertices: SolidCraft's default.
const TOLERANCE: &str = "0.05 mm";

/// Corners of a face's boundary closer than this, in mm, are the same corner.
const SAME_CORNER: f64 = 1e-3;

/// The name of the converting feature in the timeline.
const FEATURE: &str = "ConvertMesh1";

/// What [`check`] measured on a solid it accepted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolidCheck {
    /// The solid's number of faces.
    pub faces: u64,
    /// Its volume against the mesh's, as a signed fraction.
    pub volume_error: f64,
    /// The largest distance found between a point on one and the surface of the other, in mm.
    pub deviation: f64,
}

/// The mesh body's design with the conversion added, to be checked before it is used; `None` when
/// the import is not a plain mesh body or the host would refuse the mesh anyway (open, several
/// bodies, or above [`MAX_SOLID_TRIANGLES`]).
#[must_use]
pub fn candidate(result: &ImportResult, mesh: &Mesh) -> Option<Design> {
    if !design_is_mesh_body(&result.design)
        || mesh.triangles.len() > MAX_SOLID_TRIANGLES
        || !crate::recognize::topology_ok(mesh)
        || crate::mesh::components(mesh).len() != 1
    {
        return None;
    }
    let body = result.design.features.first()?.body_names.first()?.clone();
    let mut design = result.design.clone();
    for feature in &mut design.features {
        if let FeatureKind::MeshImport { meshes, .. } = &mut feature.kind {
            for m in meshes.iter_mut() {
                m.exact = true;
            }
        }
    }
    design.push_feature(
        FEATURE,
        vec![],
        FeatureKind::MeshConvert { body, tolerance: TOLERANCE.into(), method: ConvertMethod::Reconstruct },
    );
    Some(design)
}

/// Judges the host's `replies` to [`COMMANDS`] on the staged [`candidate`] against `mesh`; the
/// error says what keeps the mesh (for the log, not the report).
pub fn check(mesh: &Mesh, replies: &[String]) -> Result<SolidCheck, String> {
    let [inspect, measure, faces, edges] = replies else {
        return Err("the solid could not be measured".into());
    };
    if let SelfCheck::Failed(reason) = SelfCheck::from_inspect_reply(inspect) {
        return Err(reason);
    }
    let parse = |reply: &str| serde_json::from_str::<Value>(reply).map_err(|e| format!("unreadable reply: {e}"));
    let (measure, faces, edges) = (parse(measure)?, parse(faces)?, parse(edges)?);

    let bodies = list(&measure, "bodies")?;
    let [body] = bodies.as_slice() else {
        return Err(format!("{} bodies instead of one", bodies.len()));
    };
    if body["closed"].as_bool() != Some(true) {
        return Err("the solid is not closed".into());
    }
    let number = |key: &str| body[key].as_f64().ok_or_else(|| format!("no `{key}`"));
    let volume = number("volume_mm3")?;
    let (mesh_volume, mesh_area) = (mesh.volume(), crate::check::surface_area(mesh));
    if !volume_matches(volume, mesh_volume) {
        return Err(format!("its volume is {volume:.3} mm³, the mesh's {mesh_volume:.3} mm³"));
    }
    let area = number("area_mm2")?;
    // The same 1% rule: a face folded over or missing changes the area where the volume hides it.
    if !volume_matches(area, mesh_area) {
        return Err(format!("its area is {area:.3} mm², the mesh's {mesh_area:.3} mm²"));
    }

    // `model.faces` also lists the pieces a closed surface is split into; this is the count shown.
    let count = body["faces"].as_u64().ok_or("no `faces`")?;
    let limit = deviation_limit(mesh);
    let (faces, edges) = (list(&faces, "faces")?, list(&edges, "edges")?);
    if faces.is_empty() {
        return Err("no faces listed".into());
    }
    let grid = TriGrid::new(mesh);
    let mut deviation = 0.0_f64;
    let mut on_mesh = |point: Option<Vec3>| -> Result<(), String> {
        let d = grid.distance(mesh, point.ok_or("a face or edge without a point")?);
        deviation = deviation.max(d);
        // Written so that a NaN fails too.
        if d <= limit { Ok(()) } else { Err(format!("the solid lies {d:.3} mm off the mesh (limit {limit:.3} mm)")) }
    };
    for face in faces {
        on_mesh(vec3(&face["point"]))?;
    }
    for edge in edges {
        for key in ["start", "mid", "end"] {
            on_mesh(vec3(&edge[key]))?;
        }
    }

    if let Some([x, y, z]) = faces.iter().find_map(|face| pinch(face, edges)) {
        return Err(format!("a face's boundary touches itself at {x:.3}, {y:.3}, {z:.3}"));
    }

    let surfaces: Vec<Surface> = faces.iter().filter_map(Surface::of).collect();
    for t in &mesh.triangles {
        let centre = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        // The conversion fits each facet to one face, so all of the facet must lie on that one.
        let points = [t[0], t[1], t[2], centre];
        let on = |s: &Surface| points.iter().map(|&p| s.distance(p)).fold(0.0, f64::max);
        let d = surfaces.iter().map(on).fold(f64::INFINITY, f64::min);
        if d > limit {
            return Err(format!("a facet of the mesh lies {d:.3} mm off every face of the solid (limit {limit:.3} mm)"));
        }
        deviation = deviation.max(d);
    }
    Ok(SolidCheck { faces: count, volume_error: volume_error(volume, mesh_volume), deviation })
}

/// The import with its mesh body replaced by the checked solid. What the report said about the
/// refusal stays; the solid is added to it.
#[must_use]
pub fn apply(mut result: ImportResult, design: Design, check: &SolidCheck, options: &ImportOptions) -> ImportResult {
    let locale = options.locale;
    let body = result.design.features.first().and_then(|f| f.body_names.first().cloned()).unwrap_or_default();
    result.design = design;
    let report = &mut result.report;
    report.summary = locale.format("report.solid.summary", &[("faces", &check.faces)]);
    report.details.metrics.volume_error = Some(check.volume_error);
    report.details.metrics.surface_deviation_mm = Some(check.deviation);
    report.details.outcome = Some(Outcome::new(
        Attempt::Solid,
        &OutcomeEvidence {
            host_rebuild: Some(HostRebuild::Rebuilt),
            whole_model_gates: Some(true),
            source_preserved: Some(true),
            ..OutcomeEvidence::default()
        },
    ));
    report.push(LossItem::new(
        LossKind::Solid,
        body,
        locale,
        &[
            ("feature", &FEATURE),
            ("change", &locale.decimal(&format!("{:+.2}", check.volume_error * 100.0))),
            ("deviation", &locale.decimal(&format!("{:.3}", check.deviation))),
        ],
    ));
    result
}

/// A corner where the boundary of a planar `face` touches itself: more than two ends of its
/// edges meet there. An edge is named after the two faces it separates (`a|b`, with `~n` appended
/// where they share several). Curved faces are left out, their seams end on the boundary too.
fn pinch(face: &Value, edges: &[Value]) -> Option<Vec3> {
    let name = face["name"].as_str().filter(|_| face["plane_normal"].is_array())?;
    let bounds = |edge: &Value| {
        let faces = edge["name"].as_str().unwrap_or_default();
        faces.split('|').any(|f| f.split('~').next() == Some(name))
    };
    let ends: Vec<Vec3> = edges.iter().filter(|e| bounds(e)).flat_map(|e| [vec3(&e["start"]), vec3(&e["end"])]).flatten().collect();
    ends.iter().copied().find(|&p| ends.iter().filter(|&&q| length(sub(p, q)) < SAME_CORNER).count() > 2)
}

/// The surface a face of the solid lies on, unbounded.
enum Surface {
    Plane { point: Vec3, normal: Vec3 },
    Cylinder { origin: Vec3, axis: Vec3, radius: f64 },
    Cone { apex: Vec3, axis: Vec3, half_angle: f64 },
    Sphere { centre: Vec3, radius: f64 },
    Torus { centre: Vec3, axis: Vec3, major: f64, minor: f64 },
}

impl Surface {
    /// The surface of one face in a `model.faces` reply; `None` for a kind without an analytic
    /// form (a spline), on which no mesh point can be placed.
    fn of(face: &Value) -> Option<Self> {
        let given = |key: &str| face.get(key).filter(|v| v.is_object());
        if let Some(normal) = vec3(&face["plane_normal"]) {
            return Some(Self::Plane { point: vec3(&face["point"])?, normal: unit(normal)? });
        }
        if let Some(c) = given("cylinder") {
            return Some(Self::Cylinder { origin: vec3(&c["origin"])?, axis: unit(vec3(&c["axis"])?)?, radius: c["radius"].as_f64()? });
        }
        if let Some(c) = given("cone") {
            let half_angle = c["half_angle_deg"].as_f64()?.to_radians();
            return Some(Self::Cone { apex: vec3(&c["apex"])?, axis: unit(vec3(&c["axis"])?)?, half_angle });
        }
        if let Some(s) = given("sphere") {
            return Some(Self::Sphere { centre: vec3(&s["center"])?, radius: s["radius"].as_f64()? });
        }
        let t = given("torus")?;
        Some(Self::Torus {
            centre: vec3(&t["center"])?,
            axis: unit(vec3(&t["axis"])?)?,
            major: t["major"].as_f64()?,
            minor: t["minor"].as_f64()?,
        })
    }

    fn distance(&self, p: Vec3) -> f64 {
        // Along and away from an axis through `from`.
        let polar = |from: Vec3, axis: Vec3| {
            let v = sub(p, from);
            (dot(v, axis), length(cross(v, axis)))
        };
        match *self {
            Self::Plane { point, normal } => dot(sub(p, point), normal).abs(),
            Self::Cylinder { origin, axis, radius } => (polar(origin, axis).1 - radius).abs(),
            Self::Cone { apex, axis, half_angle } => {
                let (along, away) = polar(apex, axis);
                (away * half_angle.cos() - along.abs() * half_angle.sin()).abs()
            }
            Self::Sphere { centre, radius } => (length(sub(p, centre)) - radius).abs(),
            Self::Torus { centre, axis, major, minor } => {
                let (along, away) = polar(centre, axis);
                ((away - major).hypot(along) - minor).abs()
            }
        }
    }
}

/// The array under `key` in a reply; a command that failed has an `error` instead.
fn list<'a>(reply: &'a Value, key: &str) -> Result<&'a Vec<Value>, String> {
    reply[key].as_array().ok_or_else(|| reply["error"].as_str().map_or_else(|| format!("no `{key}` in the reply"), str::to_owned))
}

fn vec3(v: &Value) -> Option<Vec3> {
    match v.as_array()?.as_slice() {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = length(v);
    (l > 1e-12).then(|| v.map(|c| c / l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{design_has_mesh_body, import_mesh};
    use crate::outcome::OutcomeClass;
    use serde_json::json;

    const S: f64 = 10.0;

    /// A part the recognisers refuse: a tetrahedron with three legs of 10 mm.
    fn tetra() -> Mesh {
        crate::mesh::tests::tetrahedron(S)
    }

    fn imported() -> ImportResult {
        import_mesh(&tetra(), "tetra.stl", &ImportOptions::default())
    }

    /// The host's replies for the tetrahedron as a solid with four planar faces.
    fn replies() -> [Value; 4] {
        let corners = [[0.0; 3], [S, 0.0, 0.0], [0.0, S, 0.0], [0.0, 0.0, S]];
        let mut edges = Vec::new();
        for i in 0..4 {
            for j in i + 1..4 {
                let mid: Vec3 = std::array::from_fn(|k| f64::midpoint(corners[i][k], corners[j][k]));
                // Face `3 - k` is the one opposite corner `k`.
                let sides: Vec<_> = (0..4).filter(|&k| k != i && k != j).map(|k| format!("F2:face:{}", 3 - k)).collect();
                edges.push(json!({"name": sides.join("|"), "start": corners[i], "mid": mid, "end": corners[j]}));
            }
        }
        let faces = json!([
            {"name": "F2:face:0", "point": [1.0, 1.0, 0.0], "plane_normal": [0.0, 0.0, -1.0]},
            {"name": "F2:face:1", "point": [1.0, 0.0, 1.0], "plane_normal": [0.0, -1.0, 0.0]},
            {"name": "F2:face:2", "point": [0.0, 1.0, 1.0], "plane_normal": [-1.0, 0.0, 0.0]},
            {"name": "F2:face:3", "point": [S / 3.0, S / 3.0, S / 3.0], "plane_normal": [1.0, 1.0, 1.0]},
        ]);
        let area = 1.5 * S * S + 3f64.sqrt() / 2.0 * S * S;
        [
            json!({"timeline": [{"name": FEATURE, "error": null}]}),
            json!({"bodies": [{"closed": true, "faces": 4, "volume_mm3": S * S * S / 6.0, "area_mm2": area}]}),
            json!({ "faces": faces }),
            json!({ "edges": edges }),
        ]
    }

    fn judge(replies: &[Value]) -> Result<SolidCheck, String> {
        check(&tetra(), &replies.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn a_kept_mesh_becomes_a_candidate_that_keeps_its_mesh_feature() {
        let result = imported();
        assert!(design_is_mesh_body(&result.design));
        let design = candidate(&result, &tetra()).expect("a closed single body");
        let json: Value = serde_json::from_str(&design.to_json()).expect("valid JSON");
        assert_eq!(json["features"][0]["type"], "mesh_import");
        assert_eq!(json["features"][1]["type"], "mesh_convert");
        assert_eq!(json["features"][1]["method"], "reconstruct");
        assert_eq!(json["features"][1]["body"], "tetra");
        // 0.1 as STL's single-precision number, written as the double it reads as.
        let mut mesh = tetra();
        for p in mesh.triangles.iter_mut().flatten() {
            p[0] += f64::from(0.1_f32);
        }
        let result = import_mesh(&mesh, "tetra.stl", &ImportOptions::default());
        assert!(!result.design.to_json().contains("0.10000000149011612"));
        assert!(candidate(&result, &mesh).expect("candidate").to_json().contains("0.10000000149011612"));
    }

    #[test]
    fn meshes_the_host_would_refuse_are_no_candidates() {
        let result = imported();
        let mut open = tetra();
        open.triangles.pop();
        assert!(candidate(&result, &open).is_none(), "an open mesh");
        let mut two = tetra();
        two.triangles.extend(tetra().triangles.iter().map(|t| t.map(|p| [p[0] + 50.0, p[1], p[2]])));
        assert!(candidate(&result, &two).is_none(), "two bodies");
        let many = Mesh::new(vec![tetra().triangles[0]; MAX_SOLID_TRIANGLES + 1]);
        assert!(candidate(&result, &many).is_none(), "too many triangles");
        let plate = crate::synth::prism(&[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3]);
        let recognised = import_mesh(&plate, "plate.stl", &ImportOptions::default());
        assert!(candidate(&recognised, &plate).is_none(), "a recognised part keeps its history");
    }

    #[test]
    fn a_matching_solid_is_accepted_and_reported_as_its_own_outcome() {
        let found = judge(&replies()).expect("the same tetrahedron");
        assert_eq!(found.faces, 4);
        assert!(found.volume_error.abs() < 1e-9 && found.deviation < 1e-9, "{found:?}");

        let result = imported();
        let design = candidate(&result, &tetra()).expect("candidate");
        let out = apply(result, design, &found, &ImportOptions::default());
        assert!(design_has_mesh_body(&out.design) && !design_is_mesh_body(&out.design));
        assert_eq!(out.report.summary, "Opened as a solid without parameters (4 faces)");
        let codes: Vec<_> = out.report.items.iter().map(|i| i.code).collect();
        assert_eq!(codes, ["revmesh.unrecognized", "revmesh.solid"], "why it was not recognised stays");
        let outcome = out.report.details.outcome.expect("an outcome");
        assert_eq!(outcome.class, OutcomeClass::Solid);
        assert_eq!(out.report.details.metrics.volume_error, Some(found.volume_error));
    }

    #[test]
    fn a_solid_that_misses_the_mesh_is_refused() {
        let broken = |reply: usize, pointer: &str, value: Value| {
            let mut r = replies();
            *r[reply].pointer_mut(pointer).expect("path") = value;
            judge(&r).expect_err("refused")
        };
        assert!(broken(0, "/timeline/0/error", json!("faces do not close")).contains("faces do not close"));
        assert!(broken(1, "/bodies/0/closed", json!(false)).contains("not closed"));
        assert!(broken(1, "/bodies/0/volume_mm3", json!(100.0)).contains("volume"));
        assert!(broken(1, "/bodies/0/volume_mm3", Value::Null).contains("volume_mm3"));
        assert!(broken(1, "/bodies/0/area_mm2", json!(300.0)).contains("area"));
        assert!(broken(1, "/bodies", json!([])).contains("0 bodies"));
        // The totals match, but the surface is elsewhere.
        assert!(broken(2, "/faces/0/point", json!([1.0, 1.0, -1.0])).contains("off the mesh"));
        assert!(broken(2, "/faces/0/point", Value::Null).contains("without a point"));
        assert!(broken(2, "/faces", json!([])).contains("no faces"));
        assert!(broken(3, "/edges/0/mid", json!([5.0, -2.0, 0.0])).contains("off the mesh"));
        assert!(broken(2, "/faces/3/plane_normal", json!([1.0, 1.0, 0.0])).contains("off every face"));
        // A spline has no form to compare the mesh with.
        assert!(broken(2, "/faces/3/plane_normal", Value::Null).contains("off every face"));
    }

    #[test]
    fn a_face_whose_boundary_touches_itself_is_refused() {
        // A triangular hole in the base that touches the outline at the corner (10, 0, 0).
        let hole = [[S, 0.0, 0.0], [5.0, 2.0, 0.0], [5.0, 1.0, 0.0]];
        let pinched = |on: &str| {
            let mut r = replies();
            for i in 0..3 {
                let (a, b): (Vec3, Vec3) = (hole[i], hole[(i + 1) % 3]);
                let mid: Vec3 = std::array::from_fn(|k| f64::midpoint(a[k], b[k]));
                r[3]["edges"].as_array_mut().expect("edges").push(json!({"name": on, "start": a, "mid": mid, "end": b}));
            }
            judge(&r)
        };
        assert_eq!(pinched("F2:face:0|F2:face:9~2"), Err("a face's boundary touches itself at 10.000, 0.000, 0.000".into()));
        assert!(pinched("F2:face:8|F2:face:9").is_ok(), "edges of other faces");
    }

    #[test]
    fn missing_or_failed_replies_are_refused() {
        assert!(judge(&replies()[..3]).is_err());
        let mut r = replies();
        r[3] = json!({"error": "no such body"});
        assert_eq!(judge(&r), Err("no such body".into()));
        r[3] = json!({});
        assert!(judge(&r).is_err());
        assert!(check(&tetra(), &["{}".into(), "nonsense".into(), "{}".into(), "{}".into()]).is_err());
    }

    #[test]
    fn distances_to_the_hosts_surfaces() {
        let near = |face: Value, p: Vec3, d: f64| {
            let s = Surface::of(&face).expect("a surface");
            assert!((s.distance(p) - d).abs() < 1e-12, "{face}: {}", s.distance(p));
        };
        near(json!({"plane_normal": [0.0, 0.0, 2.0], "point": [0.0, 0.0, 1.0]}), [5.0, 5.0, 4.0], 3.0);
        near(json!({"cylinder": {"origin": [1.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0], "radius": 2.0}}), [6.0, 0.0, 9.0], 3.0);
        near(json!({"sphere": {"center": [0.0, 0.0, 1.0], "radius": 2.0}}), [0.0, 0.0, 6.0], 3.0);
        near(json!({"torus": {"center": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0], "major": 5.0, "minor": 1.0}}), [5.0, 0.0, 3.0], 2.0);
        let cone = json!({"cone": {"apex": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0], "half_angle_deg": 45.0}});
        near(cone.clone(), [2.0, 0.0, 2.0], 0.0);
        near(cone, [0.0, 0.0, 2.0], 2f64.sqrt());
        assert!(Surface::of(&json!({"surface_type": "spline", "plane_normal": null})).is_none());
        assert!(
            Surface::of(&json!({"cylinder": {"origin": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 0.0], "radius": 1.0}})).is_none(),
            "no axis"
        );
    }
}
