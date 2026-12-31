//! The solid fallback: a part no recogniser takes is handed to SolidCraft's own mesh conversion
//! (`mesh_convert` with the `reconstruct` method, which fits planes, cylinders, cones, spheres and
//! tori to the mesh), so the import opens as a solid instead of a mesh body wherever that works.
//!
//! The solid has no sketches and no dimensions: it is its own outcome
//! ([`crate::outcome::OutcomeClass::Solid`]) and never counts as a recognised part.
//!
//! The host's conversion can go wrong without saying so (measured on the corpus: solids that miss
//! the mesh's volume by a third), so nothing is written unchecked. The plugin stages the
//! [`candidate`] in the app's sandbox, runs [`Candidate::commands`] on it and [`check`] judges the replies:
//!
//! - the history evaluates, and gives one closed body;
//! - its volume and its area match the mesh's within the import's 1% rule;
//! - points on the solid (a point on every face; both ends and the middle of every edge) lie on
//!   the mesh, and every facet of the mesh lies on the surface of one of the solid's faces, within
//!   the deviation limit every rebuild is held to ([`crate::check::deviation_limit`]);
//! - no planar face has a boundary that touches itself: SolidCraft reports such a solid as sound,
//!   but cannot triangulate it, so it could neither be exported nor shown.
//!
//! A file of several bodies ([`crate::bodies`]) is checked the same way, body by body: each one the
//! recognisers do not know is converted and held against its own part of the mesh, and the
//! recognised ones beside them must be closed and match in volume and area. Every body passes or
//! the file stays a mesh.
//!
//! The sandbox cannot export the solid's own triangles, so the third point stands in for the
//! two-way sampled distance; `examples/recognition_rate.rs` measures that one as well, and counts
//! a solid only where both agree. Whatever is missing, refused or off keeps the mesh body.

use std::collections::{HashMap, HashSet};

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

/// One body of a [`Candidate`].
#[derive(Debug, Clone, PartialEq)]
struct Part {
    /// Its name in the design.
    name: String,
    /// The mesh it has to match.
    mesh: Mesh,
    /// Whether the host converts it; otherwise the recognisers wrote its history.
    converted: bool,
}

/// A design to check before it is used: the mesh with the conversion added, or for a file of
/// several bodies each body's history or conversion.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The design to stage.
    pub design: Design,
    parts: Vec<Part>,
}

impl Candidate {
    /// The commands whose replies [`check`] reads, in its order, each with its arguments.
    #[must_use]
    pub fn commands(&self) -> Vec<(&'static str, String)> {
        let converted = self.parts.iter().filter(|p| p.converted);
        let whole = ["document.inspect", "inspect.measure"].map(|c| (c, crate::probe::args_for(c, None)));
        let per_body = converted.flat_map(|p| ["model.faces", "model.edges"].map(|c| (c, crate::probe::args_for(c, Some(&p.name)))));
        whole.into_iter().chain(per_body).collect()
    }
}

/// The design to try for an import that stayed a mesh body; `None` when it is not a plain mesh body
/// or the host would refuse the mesh anyway (open, bodies that cannot be told apart, or above
/// [`MAX_SOLID_TRIANGLES`]).
#[must_use]
pub fn candidate(result: &ImportResult, mesh: &Mesh) -> Option<Candidate> {
    if !design_is_mesh_body(&result.design) {
        return None;
    }
    if let Some(split) = &result.split {
        let part = |b: &crate::bodies::Body| Part { name: b.name.clone(), mesh: b.mesh.clone(), converted: !b.recognised };
        return Some(Candidate { design: split.design.clone(), parts: split.bodies.iter().map(part).collect() });
    }
    if mesh.triangles.len() > MAX_SOLID_TRIANGLES || !crate::recognize::topology_ok(mesh) || crate::mesh::components(mesh).len() != 1 {
        return None;
    }
    let name = result.design.features.first()?.body_names.first()?.clone();
    let design = with_conversion(result.design.clone())?;
    Some(Candidate { design, parts: vec![Part { name, mesh: mesh.clone(), converted: true }] })
}

/// A mesh body's `design` with the conversion of that body into a solid added.
pub(crate) fn with_conversion(mut design: Design) -> Option<Design> {
    let body = design.features.first()?.body_names.first()?.clone();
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

/// Judges the host's `replies` to the staged `candidate`'s [`Candidate::commands`] against its
/// meshes; the error says what keeps the mesh (for the log, not the report). The faces, the
/// deviation and the volume error found are the converted bodies' together.
pub fn check(candidate: &Candidate, replies: &[String]) -> Result<SolidCheck, String> {
    let [inspect, measure, listings @ ..] = replies else {
        return Err("the solid could not be measured".into());
    };
    if let SelfCheck::Failed(reason) = SelfCheck::from_inspect_reply(inspect) {
        return Err(reason);
    }
    let measure = parse(measure)?;
    let bodies = list(&measure, "bodies")?;
    if bodies.len() != candidate.parts.len() {
        return Err(format!("{} bodies instead of {}", bodies.len(), candidate.parts.len()));
    }
    let mut listings = listings.as_chunks::<2>().0.iter();
    let mut found = SolidCheck { faces: 0, volume_error: 0.0, deviation: 0.0 };
    let (mut volume, mut mesh_volume) = (0.0, 0.0);
    for part in &candidate.parts {
        let body = match bodies.as_slice() {
            [body] => body,
            _ => bodies.iter().find(|b| b["name"] == part.name.as_str()).ok_or_else(|| format!("no body `{}`", part.name))?,
        };
        let measured = check_totals(&part.mesh, body)?;
        if part.converted {
            let Some([faces, edges]) = listings.next() else {
                return Err("the solid could not be measured".into());
            };
            found.deviation = found.deviation.max(check_surface(&part.mesh, &parse(faces)?, &parse(edges)?, true)?);
            // `model.faces` also lists the pieces a closed surface is split into; this is the count shown.
            found.faces += body["faces"].as_u64().ok_or("no `faces`")?;
            volume += measured;
            mesh_volume += part.mesh.volume();
        }
    }
    found.volume_error = volume_error(volume, mesh_volume);
    Ok(found)
}

fn parse(reply: &str) -> Result<Value, String> {
    serde_json::from_str(reply).map_err(|e| format!("unreadable reply: {e}"))
}

/// Whether the measured `body` is closed and matches `mesh` in volume; its volume.
fn check_volume(mesh: &Mesh, body: &Value) -> Result<f64, String> {
    if body["closed"].as_bool() != Some(true) {
        return Err("the solid is not closed".into());
    }
    let (volume, mesh_volume) = (number(body, "volume_mm3")?, mesh.volume());
    if !volume_matches(volume, mesh_volume) {
        return Err(format!("its volume is {volume:.3} mm³, the mesh's {mesh_volume:.3} mm³"));
    }
    Ok(volume)
}

fn number(body: &Value, key: &str) -> Result<f64, String> {
    body[key].as_f64().ok_or_else(|| format!("no `{key}`"))
}

/// [`check_volume`], and whether the area matches too.
fn check_totals(mesh: &Mesh, body: &Value) -> Result<f64, String> {
    let volume = check_volume(mesh, body)?;
    let mesh_area = crate::check::surface_area(mesh);
    let area = number(body, "area_mm2")?;
    // The same 1% rule: a face folded over or missing changes the area where the volume hides it.
    if !volume_matches(area, mesh_area) {
        return Err(format!("its area is {area:.3} mm², the mesh's {mesh_area:.3} mm²"));
    }
    Ok(volume)
}

/// The most facets [`check_design`] holds against the faces of a design, for the time it takes.
const MAX_CHECKED_TRIANGLES: usize = 200_000;

/// Whether the design SolidCraft built is the part: a design can build without an error and still miss
/// something the mesh has. Judges the replies to `inspect.measure`, `model.faces` and `model.edges` for a
/// recognised design of one solid body as [`check`] judges a converted one. `Ok(None)` where the replies
/// do not say.
pub fn check_design(mesh: &Mesh, measure: &str, faces: &str, edges: &str) -> Result<Option<f64>, String> {
    let (Ok(measure), Ok(faces), Ok(edges)) = (parse(measure), parse(faces), parse(edges)) else { return Ok(None) };
    let (Ok(bodies), Ok(listed), Ok(_)) = (list(&measure, "bodies"), list(&faces, "faces"), list(&edges, "edges")) else {
        return Ok(None);
    };
    let [body] = bodies.as_slice() else { return Ok(None) };
    // On a spline face no point can be placed.
    if mesh.triangles.len() > MAX_CHECKED_TRIANGLES || listed.iter().any(|face| Surface::of(face).is_none()) {
        return Ok(None);
    }
    // Not the area: SolidCraft measures it 2% too large on some solids whose own triangles are right.
    check_volume(mesh, body)?;
    check_surface(mesh, &faces, &edges, false).map(Some)
}

/// A face narrower than this, in mm, is a sliver: less than a printer lays down.
const SLIVER: f64 = 0.05;

/// The names of the faces next to nothing wide: what a cut that ends micrometres beside a wall leaves
/// standing. Nothing is seen of it, so it does not make a recognised design another part.
fn slivers<'a>(faces: &'a [Value], edges: &'a [Value]) -> HashSet<&'a str> {
    let mut longest: HashMap<&str, f64> = HashMap::new();
    for edge in edges {
        let Some(length) = edge["length"].as_f64() else { continue };
        for face in bounded(edge) {
            let l = longest.entry(face).or_default();
            *l = l.max(length);
        }
    }
    let sliver = |face: &&Value| {
        let length = face["name"].as_str().and_then(|name| longest.get(name));
        matches!((face["area"].as_f64(), length), (Some(area), Some(length)) if area < SLIVER * length)
    };
    faces.iter().filter(sliver).filter_map(|face| face["name"].as_str()).collect()
}

/// The names of the faces an `edge` separates: it is called after them, `a|b`, with `~n` appended where
/// they share several.
fn bounded(edge: &Value) -> impl Iterator<Item = &str> {
    edge["name"].as_str().unwrap_or_default().split('|').filter_map(|f| f.split('~').next())
}

/// Holds a body's `faces` and `edges` against `mesh`, both ways; the largest distance. A body the host
/// `converted` from the mesh must have neither slivers nor faces whose boundary touches itself.
fn check_surface(mesh: &Mesh, faces: &Value, edges: &Value, converted: bool) -> Result<f64, String> {
    let limit = deviation_limit(mesh);
    let (faces, edges) = (list(faces, "faces")?, list(edges, "edges")?);
    if faces.is_empty() {
        return Err("no faces listed".into());
    }
    let grid = TriGrid::new(mesh);
    let mut deviation = 0.0_f64;
    let mut on_mesh = |point: Option<Vec3>| -> Result<(), String> {
        let d = grid.distance(mesh, point.ok_or("a face or edge without a point")?);
        deviation = deviation.max(d);
        // Written so that a NaN fails too.
        if d <= limit {
            Ok(())
        } else {
            Err(format!("the solid lies {d:.3} mm off the mesh (limit {limit:.3} mm) at {:.3?}", point.unwrap_or_default()))
        }
    };
    let slivers = if converted { HashSet::new() } else { slivers(faces, edges) };
    for face in faces.iter().filter(|face| !face["name"].as_str().is_some_and(|name| slivers.contains(name))) {
        on_mesh(vec3(&face["point"]))?;
    }
    for edge in edges.iter().filter(|edge| !bounded(edge).any(|face| slivers.contains(face))) {
        for key in ["start", "mid", "end"] {
            on_mesh(vec3(&edge[key]))?;
        }
    }

    if converted && let Some([x, y, z]) = faces.iter().find_map(|face| pinch(face, edges)) {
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
    Ok(deviation)
}

/// The import with its mesh body replaced by the checked solid. What the report said about the
/// refusal stays; the solid is added to it. For a file of several bodies the refusals of the bodies
/// that were not recognised take the place of the whole file's.
#[must_use]
pub fn apply(mut result: ImportResult, candidate: Candidate, check: &SolidCheck, options: &ImportOptions) -> ImportResult {
    let locale = options.locale;
    let body = result.design.features.first().and_then(|f| f.body_names.first().cloned()).unwrap_or_default();
    result.design = candidate.design;
    let converted = result.design.features.iter().filter(|f| matches!(f.kind, FeatureKind::MeshConvert { .. }));
    let features = converted.map(|f| f.name.clone()).collect::<Vec<_>>().join(", ");
    let report = &mut result.report;
    if let Some(split) = result.split.take() {
        report.items.retain(|item| item.code != LossKind::Unrecognized.code());
        report.push(split.note(&body, locale));
        report.items.extend(split.refusals());
        let recognised = split.recognised();
        let solids = split.bodies.len() - recognised;
        report.summary =
            locale.format("report.bodies.solids", &[("count", &split.bodies.len()), ("recognised", &recognised), ("solids", &solids)]);
    } else {
        report.summary = locale.format("report.solid.summary", &[("faces", &check.faces)]);
    }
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
            ("feature", &features),
            ("change", &locale.decimal(&format!("{:+.2}", check.volume_error * 100.0))),
            ("deviation", &locale.decimal(&format!("{:.3}", check.deviation))),
        ],
    ));
    result
}

/// A corner where the boundary of a planar `face` touches itself: more than two ends of its
/// edges meet there. Curved faces are left out, their seams end on the boundary too.
fn pinch(face: &Value, edges: &[Value]) -> Option<Vec3> {
    let name = face["name"].as_str().filter(|_| face["plane_normal"].is_array())?;
    let bounds = |edge: &Value| bounded(edge).any(|face| face == name);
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
        let candidate = candidate(&imported(), &tetra()).expect("candidate");
        check(&candidate, &replies.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn a_kept_mesh_becomes_a_candidate_that_keeps_its_mesh_feature() {
        let result = imported();
        assert!(design_is_mesh_body(&result.design));
        let found = candidate(&result, &tetra()).expect("a closed single body");
        assert_eq!(
            found.commands().iter().map(|c| c.0).collect::<Vec<_>>(),
            ["document.inspect", "inspect.measure", "model.faces", "model.edges"]
        );
        let json: Value = serde_json::from_str(&found.design.to_json()).expect("valid JSON");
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
        assert!(candidate(&result, &mesh).expect("candidate").design.to_json().contains("0.10000000149011612"));
    }

    #[test]
    fn meshes_the_host_would_refuse_are_no_candidates() {
        let result = imported();
        let mut open = tetra();
        open.triangles.pop();
        assert!(candidate(&result, &open).is_none(), "an open mesh");
        let mut two = tetra();
        two.triangles.extend(tetra().triangles.iter().map(|t| t.map(|p| [p[0] + 50.0, p[1], p[2]])));
        assert!(candidate(&result, &two).is_none(), "two bodies nobody took apart");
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

    /// The tetrahedron beside a block the recognisers know, as one file.
    fn mixed() -> (Mesh, ImportResult) {
        let mut mesh = tetra();
        mesh.triangles.extend(crate::synth::prism(&[[50.0, 0.0], [70.0, 0.0], [70.0, 10.0], [50.0, 10.0]], &[], 5.0, [0.0; 3]).triangles);
        let result = import_mesh(&mesh, "mixed.stl", &ImportOptions::default());
        (mesh, result)
    }

    #[test]
    fn a_file_of_several_bodies_is_checked_body_by_body() {
        let (mesh, result) = mixed();
        let candidate = candidate(&result, &mesh).expect("taken apart");
        let commands = candidate.commands();
        assert_eq!(commands.len(), 4, "only the converted body's faces and edges are listed");
        assert!(commands[2].1.contains("Body1") && commands[3].1.contains("Body1"));

        // The host lists the bodies in its own order.
        let mut r = replies();
        r[1]["bodies"][0]["name"] = json!("Body1");
        let block = json!({"name": "Body2", "closed": true, "faces": 6, "volume_mm3": 1000.0, "area_mm2": 700.0});
        r[1]["bodies"].as_array_mut().expect("bodies").insert(0, block);
        let judge = |r: &[Value]| check(&candidate, &r.iter().map(ToString::to_string).collect::<Vec<_>>());
        let found = judge(&r).expect("both match");
        assert_eq!(found.faces, 4, "the converted body's");
        let mut cut = r.clone();
        cut[1]["bodies"][0]["volume_mm3"] = json!(900.0);
        assert!(judge(&cut).expect_err("the recognised body is held against its mesh too").contains("volume"));
        let mut renamed = r.clone();
        renamed[1]["bodies"][0]["name"] = json!("Body3");
        assert_eq!(judge(&renamed), Err("no body `Body2`".into()));
        assert!(judge(&r[..2]).is_err(), "no faces listed");

        let out = apply(result, candidate.clone(), &found, &ImportOptions::default());
        assert_eq!(out.report.summary, "Opened as 2 solids: 1 with dimensions, 1 without");
        let items: Vec<_> = out.report.items.iter().map(|i| (i.code, i.subject.as_str())).collect();
        assert_eq!(items, [("revmesh.bodies", "mixed"), ("revmesh.unrecognized", "Body1"), ("revmesh.solid", "mixed")]);
        assert!(out.report.items[2].message.contains("Body1 ConvertMesh1"));
        assert_eq!(out.report.details.outcome.expect("an outcome").class, OutcomeClass::Solid, "never counted as recognised");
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
        let candidate = candidate(&imported(), &tetra()).expect("candidate");
        assert!(check(&candidate, &["{}".into(), "nonsense".into(), "{}".into(), "{}".into()]).is_err());
    }

    #[test]
    fn a_recognised_design_is_held_against_the_mesh() {
        let ask = |change: &dyn Fn(&mut [Value; 4])| {
            let mut replies = replies();
            change(&mut replies);
            check_design(&tetra(), &replies[1].to_string(), &replies[2].to_string(), &replies[3].to_string())
        };
        assert!(matches!(ask(&|_| ()), Ok(Some(d)) if d < 1e-9));
        // A face 1 mm off, as where a chamfer is missing: volume and area hide it.
        let moved = |r: &mut [Value; 4]| r[2]["faces"][3]["plane_normal"] = json!([1.0, 1.0, 1.3]);
        assert!(ask(&moved).is_err());
        assert!(ask(&|r| r[1]["bodies"][0]["volume_mm3"] = json!(200.0)).is_err());
        // A fin 5 mm high and a micrometre thick is left out, one that can be seen is not.
        let fin = |thick: f64| {
            ask(&|r| {
                let add = |list: &mut Value, item: Value| list.as_array_mut().expect("a list").push(item);
                add(
                    &mut r[2]["faces"],
                    json!({"name": "F3:side:l1", "point": [12.0, 0.0, 0.0], "plane_normal": [0.0, 1.0, 0.0], "area": 5.0 * thick}),
                );
                add(
                    &mut r[3]["edges"],
                    json!({"name": "F2:face:1|F3:side:l1", "length": 5.0, "start": [12.0, 0.0, 0.0], "mid": [12.0, 0.0, 2.5], "end": [12.0, 0.0, 5.0]}),
                );
            })
        };
        assert!(fin(0.001).is_ok());
        assert!(fin(0.1).is_err());
        // No verdict without an answer, on a spline face or for several bodies.
        assert_eq!(ask(&|r| r[2] = json!({"error": "no such body"})), Ok(None));
        assert_eq!(ask(&|r| r[2]["faces"][3]["plane_normal"] = Value::Null), Ok(None));
        assert_eq!(ask(&|r| r[1]["bodies"].as_array_mut().expect("bodies").push(json!({}))), Ok(None));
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
