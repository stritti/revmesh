//! Converting a mesh body that is already in the open design (issue #70): the `revmesh-convert`
//! package (world `command-plugin`) reads the selected body's mesh with `model.mesh`, recognises
//! it with the same pipeline as a file import, and writes the result back into the open design.
//!
//! This module adapts a recognised [`Design`] to the document's current state, so the plugin can
//! replay it with `parameters.add`, `timeline.add` and `timeline.delete` as the run's one undo
//! step: feature ids are renumbered past the existing ones (a `timeline.add` keeps an id and
//! refuses one another feature has), every reference to them is rewritten — an extrusion's
//! `sketch`, a pattern's `features`, the `F<id>:…` topological names in fillet and chamfer
//! `edge_names` — and the rebuilt body takes the converted body's name, so the mesh body's
//! import feature can be deleted and the parametric body stands where the mesh stood.
//!
//! Solid-modifying features (extrusions other than the `new_body` one, holes, cylinders, cones,
//! boxes, patterns) also carry `participants: [body]`: without it a cut works on every body of
//! the component, so in a multi-body design it would modify the siblings too. And when the
//! mesh body's import feature also builds other bodies (one `mesh_import`, several meshes), the
//! conversion is refused — deleting that feature would remove them as well.
//!
//! [`volume_gate`] is the acceptance decision (the import's own volume gate), so the plugin
//! crate only reads the measurement and reports the error.
//!
//! Everything here is pure and tested natively; the plugin crate only runs the commands.

use serde_json::{Value, json};

use crate::design::{Design, FeatureKind, Param};
use crate::i18n::Locale;
use crate::mesh::Mesh;

/// The open document's state the plan adapts to, read by the plugin through `document.inspect`
/// and `model.body_features`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExistingDoc {
    /// The highest feature id in the open design; the new features number past it.
    pub max_feature_id: u32,
    /// The names of the document's parameters, for the clash check.
    pub param_names: Vec<String>,
    /// The selected mesh body's name; the rebuilt body takes it over.
    pub body: String,
    /// The id of the feature that created the mesh body (its import feature).
    pub import_feature: u64,
    /// Whether that import feature also builds other bodies (one `mesh_import`, several
    /// meshes): deleting it would remove them too, so the conversion is refused.
    pub import_feature_shared: bool,
}

/// One `timeline.add` step: the feature as the design file holds it, with its ids renumbered and
/// its references rewritten, plus the model parameters its sketch dimensions use (the step's
/// `params`, as `timeline.add` takes them: `name`, `expression`, `unit`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertStep {
    /// The feature object.
    pub feature: Value,
    /// The model parameters this step brings.
    pub params: Vec<Value>,
}

/// The write-back plan for a recognised design: delete the mesh body's import feature, add the
/// user parameters, then each feature in order.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertPlan {
    /// The features to delete first (the mesh body's import), freeing its name.
    pub delete_features: Vec<u64>,
    /// The user parameters to add with `parameters.add`, in the design's order.
    pub user_params: Vec<Param>,
    /// The features to add with `timeline.add`, in the design's order.
    pub steps: Vec<ConvertStep>,
    /// The rebuilt body's name (the converted body's).
    pub new_body: String,
}

/// Why a design cannot be written back into the open document.
#[derive(Debug, Clone, PartialEq)]
pub enum ConvertError {
    /// A user parameter of the design already exists in the open document.
    ParamClash(String),
    /// The mesh body's import feature also builds other bodies; deleting it would remove them.
    SharedImport,
    /// The rebuilt body's volume differs from the mesh body's by more than the gate allows, in
    /// percent.
    VolumeMismatch(f64),
    /// `inspect.measure` gave no volume for the rebuilt body, so the volume gate cannot decide;
    /// the conversion is refused rather than accepted unchecked.
    VolumeUnmeasured,
    /// `model.body_features` lists no feature for the selected body.
    BodyNotFound,
    /// A command's reply lacks what the conversion needs or holds something invalid; the
    /// command's name.
    BadReply(&'static str),
}

impl ConvertError {
    /// The error in the user's words.
    #[must_use]
    pub fn message(&self, locale: Locale) -> String {
        match self {
            Self::ParamClash(name) => locale.format("convert.param_clash", &[("name", name)]),
            Self::SharedImport => locale.text("convert.import_shared").to_owned(),
            Self::VolumeMismatch(percent) => {
                let percent = locale.decimal(&format!("{percent:+.2}"));
                locale.format("convert.volume_mismatch", &[("percent", &percent)])
            }
            Self::VolumeUnmeasured => locale.text("convert.volume_unmeasured").to_owned(),
            Self::BodyNotFound => locale.text("convert.body_not_found").to_owned(),
            Self::BadReply(command) => locale.format("convert.bad_reply", &[("command", command)]),
        }
    }
}

/// The acceptance gate for a converted body — the import's own gate: the rebuilt body's volume
/// must match the mesh body's within [`crate::check::MAX_VOLUME_ERROR`], else the conversion is
/// refused and the host discards the whole transaction, leaving the design as it was. A missing
/// measurement (`None`, see [`rebuilt_volume`]) is refused too: exact or nothing.
pub fn volume_gate(rebuilt_mm3: Option<f64>, mesh_mm3: f64) -> Result<(), ConvertError> {
    let rebuilt_mm3 = rebuilt_mm3.ok_or(ConvertError::VolumeUnmeasured)?;
    if crate::check::volume_matches(rebuilt_mm3, mesh_mm3) {
        Ok(())
    } else {
        Err(ConvertError::VolumeMismatch(crate::check::volume_error(rebuilt_mm3, mesh_mm3) * 100.0))
    }
}

/// The rebuilt body's volume from an `inspect.measure` reply: the first body's `volume_mm3`, or
/// the total's when the reply lists no bodies.
#[must_use]
pub fn rebuilt_volume(measured: &Value) -> Option<f64> {
    measured
        .pointer("/bodies/0/volume_mm3")
        .and_then(Value::as_f64)
        .or_else(|| measured.pointer("/total/volume_mm3").and_then(Value::as_f64))
}

impl ExistingDoc {
    /// The open document's state from the replies of `document.inspect` (`timeline` ids and
    /// `params` names) and `model.body_features` (which features build which body), for the
    /// selected mesh `body`. The body's import feature is the first in its list; it is shared
    /// when another body lists it too.
    pub fn from_replies(inspect: &Value, body_features: &Value, body: &str) -> Result<Self, ConvertError> {
        let max_feature_id = inspect
            .pointer("/timeline")
            .and_then(Value::as_array)
            .and_then(|rows| rows.iter().filter_map(|r| r["id"].as_u64()).max())
            .unwrap_or(0);
        let max_feature_id = u32::try_from(max_feature_id).map_err(|_| ConvertError::BadReply("document.inspect"))?;
        let param_names = inspect
            .pointer("/params")
            .and_then(Value::as_array)
            .map(|ps| ps.iter().filter_map(|p| p["name"].as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let bodies = body_features.pointer("/bodies").and_then(Value::as_array).ok_or(ConvertError::BadReply("model.body_features"))?;
        let import_feature = bodies
            .iter()
            .find(|b| b["body"].as_str() == Some(body))
            .and_then(|b| b.pointer("/features/0/id"))
            .and_then(Value::as_u64)
            .ok_or(ConvertError::BodyNotFound)?;
        let import_feature_shared = bodies.iter().any(|b| {
            b["body"].as_str() != Some(body)
                && b.pointer("/features")
                    .and_then(Value::as_array)
                    .is_some_and(|fs| fs.iter().any(|f| f["id"].as_u64() == Some(import_feature)))
        });
        Ok(Self { max_feature_id, param_names, body: body.to_owned(), import_feature, import_feature_shared })
    }
}

/// The body's mesh from a `model.mesh` reply: shared `positions` (`[x, y, z]`, component-local
/// millimetres) and `triangles` (three indices into `positions` each).
pub fn mesh_from_model_reply(reply: &Value) -> Result<Mesh, ConvertError> {
    const BAD: ConvertError = ConvertError::BadReply("model.mesh");
    let positions = reply.get("positions").and_then(Value::as_array).ok_or(BAD)?;
    let triangles = reply.get("triangles").and_then(Value::as_array).ok_or(BAD)?;
    let point = |index: &Value| -> Option<[f64; 3]> {
        let p = positions.get(usize::try_from(index.as_u64()?).ok()?)?.as_array().filter(|p| p.len() == 3)?;
        Some([p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?])
    };
    let mut out = Vec::with_capacity(triangles.len());
    for t in triangles {
        let idx = t.as_array().filter(|t| t.len() == 3).ok_or(BAD)?;
        let (Some(a), Some(b), Some(c)) = (point(&idx[0]), point(&idx[1]), point(&idx[2])) else { return Err(BAD) };
        out.push([a, b, c]);
    }
    Ok(Mesh::new(out))
}

/// Adapts `design` (a recognised import result) to the open document `doc`. The design's own
/// body names (one body, `Body1`, in every design revmesh writes) become `doc.body`.
///
/// # Panics
///
/// If a feature cannot be serialised to JSON, which the designs revmesh writes never are.
pub fn plan_convert(design: &Design, doc: &ExistingDoc) -> Result<ConvertPlan, ConvertError> {
    if doc.import_feature_shared {
        return Err(ConvertError::SharedImport);
    }
    for p in &design.params {
        if !p.model && doc.param_names.iter().any(|n| n == &p.name) {
            return Err(ConvertError::ParamClash(p.name.clone()));
        }
    }
    let base = doc.max_feature_id;
    let map_id = |id: u32| base + id;
    let mut brought: Vec<String> = Vec::new();
    let mut steps = Vec::new();
    for feature in &design.features {
        let mut v = serde_json::to_value(feature).expect("a feature always serialises");
        // A sketch step brings the model parameters its dimensions use.
        let constraints = v.pointer("/sketch/constraints").and_then(Value::as_array).cloned();
        let obj = v.as_object_mut().expect("a feature serialises to an object");
        obj.insert("id".into(), json!(map_id(feature.id)));
        // Scope solid-modifying features to the converted body: without `participants` a cut
        // (a through-all extrusion, a hole, a cylinder) works on every body of the component and
        // would modify siblings in a multi-body design too.
        if feature.kind.modifies_existing_solid() {
            obj.insert("participants".into(), json!([doc.body]));
        }
        if let FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } = &feature.kind {
            obj.insert("sketch".into(), json!(map_id(*sketch)));
        }
        if let Some(sections) = obj.get_mut("sections").and_then(Value::as_array_mut) {
            for section in sections {
                if let Some(id) = section.get("sketch").and_then(Value::as_u64).and_then(|id| u32::try_from(id).ok()) {
                    section["sketch"] = json!(map_id(id));
                }
            }
        }
        if let FeatureKind::Pattern { features, .. } = &feature.kind {
            obj.insert("features".into(), json!(features.iter().map(|&f| map_id(f)).collect::<Vec<_>>()));
        }
        if let Some(names) = obj.get_mut("edge_names").and_then(Value::as_array_mut) {
            for name in names.iter_mut() {
                if let Value::String(s) = name {
                    *s = remap_edge_name(s, &map_id);
                }
            }
        }
        // The rebuilt body takes the converted body's name: body_names of the feature that makes
        // it, and the bodies a move names.
        for key in ["body_names", "bodies"] {
            if let Some(names) = obj.get_mut(key).and_then(Value::as_array_mut) {
                for name in names.iter_mut() {
                    if let Value::String(s) = name {
                        s.clone_from(&doc.body);
                    }
                }
            }
        }
        let mut params = Vec::new();
        if let Some(constraints) = &constraints {
            for c in constraints.iter().filter_map(|c| c.get("param")).filter_map(Value::as_str) {
                // (each dimension's parameter, brought once)
                if !brought.iter().any(|b| b == c)
                    && let Some(p) = design.params.iter().find(|p| p.model && p.name == c)
                {
                    brought.push(p.name.clone());
                    params.push(command_param(p));
                }
            }
        }
        steps.push(ConvertStep { feature: v, params });
    }
    // A model parameter no sketch names (none in a design revmesh writes) still travels with the
    // first step, so no parameter is lost.
    for p in design.params.iter().filter(|p| p.model) {
        if !brought.contains(&p.name) {
            brought.push(p.name.clone());
            if let Some(first) = steps.first_mut() {
                first.params.push(command_param(p));
            }
        }
    }
    Ok(ConvertPlan {
        delete_features: vec![doc.import_feature],
        user_params: design.params.iter().filter(|p| !p.model).cloned().collect(),
        steps,
        new_body: doc.body.clone(),
    })
}

/// A parameter as a command takes it (`parameters.add`, a `timeline.add` step's `params`):
/// `name`, `expression`, `unit` — the design file's `expr`/`model` keys renamed/dropped.
///
/// # Panics
///
/// If the param cannot be serialised to JSON, which the params revmesh writes never are.
#[must_use]
pub fn command_param(p: &Param) -> Value {
    let mut v = serde_json::to_value(p).expect("a param always serialises");
    let obj = v.as_object_mut().expect("a param serialises to an object");
    let expr = obj.remove("expr").unwrap_or(Value::Null);
    obj.insert("expression".into(), expr);
    obj.remove("model");
    if obj.get("unit").and_then(Value::as_str) == Some("") {
        obj.remove("unit");
    }
    v
}

/// Rewrites the `F<id>:…` feature ids in a topological edge name (`F2:side:l1|F2:top`), leaving
/// anything else as it is.
pub(crate) fn remap_edge_name(name: &str, map_id: &impl Fn(u32) -> u32) -> String {
    name.split('|')
        .map(|part| {
            let Some(rest) = part.strip_prefix('F') else { return part.to_owned() };
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() || !rest[digits.len()..].starts_with(':') {
                return part.to_owned();
            }
            match digits.parse::<u32>() {
                Ok(id) => format!("F{}:{}", map_id(id), &rest[digits.len() + 1..]),
                Err(_) => part.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::{HoleSpec, PlateSpec};
    use crate::{ImportOptions, import_mesh, synth};

    fn plate_design() -> Design {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 5.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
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
        import_mesh(&synth::plate(&spec, 16, [0.0; 3]), "block.stl", &ImportOptions::default()).design
    }

    fn doc() -> ExistingDoc {
        ExistingDoc {
            max_feature_id: 10,
            param_names: vec!["width".into()],
            body: "Block".into(),
            import_feature: 3,
            import_feature_shared: false,
        }
    }

    #[test]
    fn the_plan_renumbers_ids_and_rewrites_references() {
        let design = plate_design();
        let plan = plan_convert(&design, &doc()).expect("a plan");
        assert_eq!(plan.delete_features, vec![3]);
        assert_eq!(plan.new_body, "Block");
        // Features number past the document's highest id (10): the design's 1..n become 11..
        let ids: Vec<u64> = plan.steps.iter().map(|s| s.feature["id"].as_u64().expect("id")).collect();
        let base = 10 + 1;
        assert_eq!(ids, (base..base + plan.steps.len() as u64).collect::<Vec<_>>(), "{ids:?}");
        // Solid-modifying features carry participants scoped to the converted body; the body-making
        // extrude does not.
        let hole = plan.steps.iter().find(|s| s.feature["type"] == "hole").expect("a hole");
        assert_eq!(hole.feature["participants"], json!(["Block"]));
        let extrude = plan.steps.iter().find(|s| s.feature["type"] == "extrude").expect("an extrude");
        assert_eq!(extrude.feature["operation"], json!("new_body"));
        assert!(extrude.feature.get("participants").is_none(), "the new_body extrude creates the body, it is not scoped");
        let sketch_id = plan.steps.iter().find(|s| s.feature["type"] == "sketch").expect("a sketch").feature["id"].as_u64().expect("id");
        assert_eq!(extrude.feature["sketch"].as_u64(), Some(sketch_id));
        // The fillet's edge names carry the renumbered extrude id.
        let fillet = plan.steps.iter().find(|s| s.feature["type"] == "fillet").expect("a fillet");
        let extrude_id = extrude.feature["id"].as_u64().expect("id");
        let names: Vec<&str> = fillet.feature["edge_names"].as_array().expect("names").iter().filter_map(Value::as_str).collect();
        assert!(names.iter().all(|n| n.contains(&format!("F{extrude_id}:"))), "{names:?}");
        // The body names are the converted body's.
        assert_eq!(extrude.feature["body_names"], json!(["Block"]));
        let mv = plan.steps.iter().find(|s| s.feature["type"] == "move").expect("a move");
        assert_eq!(mv.feature["bodies"], json!(["Block"]));
        // The sketch step brings the model parameters its dimensions use.
        let sketch = plan.steps.iter().find(|s| s.feature["type"] == "sketch").expect("a sketch");
        let constraint_params: Vec<&str> = sketch
            .feature
            .pointer("/sketch/constraints")
            .and_then(Value::as_array)
            .expect("constraints")
            .iter()
            .filter_map(|c| c["param"].as_str())
            .collect();
        let brought: Vec<&str> = sketch.params.iter().filter_map(|p| p["name"].as_str()).collect();
        for name in &constraint_params {
            assert!(brought.contains(name), "{name} not brought by the sketch step: {brought:?}");
        }
        // Every model parameter is brought exactly once across the steps.
        let all: Vec<&str> = plan.steps.iter().flat_map(|s| s.params.iter().filter_map(|p| p["name"].as_str())).collect();
        let models: Vec<&str> = design.params.iter().filter(|p| p.model).map(|p| p.name.as_str()).collect();
        assert_eq!(all.len(), models.len(), "{all:?} vs {models:?}");
        // The user parameters go out as parameters.add steps, renamed to `expression`.
        assert!(!plan.user_params.is_empty(), "the plate design has user parameters");
        assert!(plan.user_params.iter().all(|p| !p.model));
        let command = command_param(&plan.user_params[0]);
        assert!(command.get("expr").is_none() && command.get("model").is_none());
        assert!(command.get("expression").is_some() && command.get("name").is_some());
    }

    #[test]
    fn a_loft_follows_its_renumbered_sketches() {
        use crate::design::{DesignBuilder, LoftSection, Operation, Plane, Profiles, polygon_sketch};
        let mut b = DesignBuilder::new("loft");
        let sections = ["A", "B"].map(|name| LoftSection {
            sketch: b.feature(
                name,
                vec![],
                FeatureKind::Sketch { plane: Plane::Origin { name: "XY" }, sketch: polygon_sketch(&[[0.0, 0.0], [9.0, 0.0], [0.0, 9.0]]) },
            ),
            profiles: Profiles::All,
        });
        b.feature("Loft", vec!["Body1".into()], FeatureKind::Loft { sections: sections.to_vec(), operation: Operation::NewBody });
        let plan = plan_convert(&b.build(), &doc()).expect("a plan");
        let loft = plan.steps.iter().find(|s| s.feature["type"] == "loft").expect("a loft");
        let sketches: Vec<u64> =
            plan.steps.iter().filter(|s| s.feature["type"] == "sketch").filter_map(|s| s.feature["id"].as_u64()).collect();
        let used: Vec<u64> = loft.feature["sections"].as_array().expect("sections").iter().filter_map(|s| s["sketch"].as_u64()).collect();
        assert_eq!(used, sketches);
    }

    #[test]
    fn a_clashing_parameter_refuses_the_plan() {
        let design = plate_design();
        let mut doc = doc();
        doc.param_names.push(design.params.iter().find(|p| !p.model).expect("a user param").name.clone());
        let err = plan_convert(&design, &doc).expect_err("a clash");
        assert!(matches!(err, ConvertError::ParamClash(_)));
        assert!(!err.message(Locale::En).is_empty(), "the clash has a message");
    }

    #[test]
    fn a_shared_import_feature_refuses_the_plan() {
        let design = plate_design();
        let mut doc = doc();
        doc.import_feature_shared = true;
        let err = plan_convert(&design, &doc).expect_err("a shared import");
        assert!(matches!(err, ConvertError::SharedImport));
        assert!(!err.message(Locale::En).is_empty(), "the refusal has a message");
        assert!(!err.message(Locale::De).is_empty(), "the refusal has a German message");
    }

    #[test]
    fn the_volume_gate_allows_one_percent_and_refuses_more() {
        assert!(volume_gate(Some(100.0), 100.0).is_ok());
        assert!(volume_gate(Some(100.9), 100.0).is_ok(), "0.9% is within the 1% gate");
        assert!(volume_gate(Some(99.2), 100.0).is_ok(), "-0.8% is within the gate");
        let err = volume_gate(Some(101.5), 100.0).expect_err("1.5% is over the gate");
        let ConvertError::VolumeMismatch(percent) = err else { panic!("a volume mismatch: {err:?}") };
        assert!((percent - 1.5).abs() < 1e-9, "{percent}");
        let message = err.message(Locale::En);
        assert!(message.contains('1') && message.contains('%'), "{message}");
        assert!(volume_gate(Some(98.9), 100.0).is_err(), "-1.1% is over the gate too");
        assert!(volume_gate(Some(f64::NAN), 100.0).is_err(), "a NaN volume is no match");
    }

    #[test]
    fn a_missing_volume_refuses_the_conversion() {
        assert_eq!(volume_gate(None, 100.0), Err(ConvertError::VolumeUnmeasured));
        assert!(!ConvertError::VolumeUnmeasured.message(Locale::De).is_empty(), "the refusal has a German message");
        assert_eq!(rebuilt_volume(&json!({"bodies": [{"volume_mm3": 12.5}]})), Some(12.5));
        assert_eq!(rebuilt_volume(&json!({"bodies": [], "total": {"volume_mm3": 7.0}})), Some(7.0));
        assert_eq!(rebuilt_volume(&json!({"bodies": [{"area_mm2": 3.0}]})), None);
        assert_eq!(rebuilt_volume(&json!({})), None);
    }

    #[test]
    fn the_document_state_is_read_from_the_replies() {
        let inspect = json!({"timeline": [{"id": 4}, {"id": 9}, {"name": "no id"}], "params": [{"name": "width"}, {"name": "depth"}]});
        let features = json!({"bodies": [
            {"body": "Block", "features": [{"id": 3}, {"id": 9}]},
            {"body": "Other", "features": [{"id": 4}]},
        ]});
        let doc = ExistingDoc::from_replies(&inspect, &features, "Block").expect("a doc");
        assert_eq!(doc.max_feature_id, 9);
        assert_eq!(doc.param_names, vec!["width".to_owned(), "depth".to_owned()]);
        assert_eq!(doc.import_feature, 3);
        assert!(!doc.import_feature_shared);
        // An empty document starts at id 0 and has no parameters.
        let empty = ExistingDoc::from_replies(&json!({}), &features, "Other").expect("a doc");
        assert_eq!((empty.max_feature_id, empty.param_names.len(), empty.import_feature), (0, 0, 4));
    }

    #[test]
    fn a_shared_missing_or_unreadable_import_feature_is_detected() {
        let shared = json!({"bodies": [
            {"body": "A", "features": [{"id": 2}]},
            {"body": "B", "features": [{"id": 2}, {"id": 5}]},
        ]});
        assert!(ExistingDoc::from_replies(&json!({}), &shared, "A").expect("a doc").import_feature_shared);
        assert_eq!(ExistingDoc::from_replies(&json!({}), &shared, "C"), Err(ConvertError::BodyNotFound));
        assert_eq!(ExistingDoc::from_replies(&json!({}), &json!({}), "A"), Err(ConvertError::BadReply("model.body_features")));
        let huge = json!({"timeline": [{"id": u64::from(u32::MAX) + 1}]});
        assert_eq!(ExistingDoc::from_replies(&huge, &shared, "A"), Err(ConvertError::BadReply("document.inspect")));
        assert!(ConvertError::BadReply("model.mesh").message(Locale::En).contains("model.mesh"));
        assert!(!ConvertError::BodyNotFound.message(Locale::De).is_empty(), "the refusal has a German message");
    }

    #[test]
    fn the_mesh_is_rebuilt_from_the_model_mesh_reply() {
        let reply = json!({"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]], "triangles": [[0, 2, 1], [0, 1, 3]]});
        let mesh = mesh_from_model_reply(&reply).expect("a mesh");
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(mesh.triangles[1], [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let bad = ConvertError::BadReply("model.mesh");
        for reply in [
            json!({"triangles": [[0, 1, 2]]}),
            json!({"positions": [[0, 0, 0]]}),
            json!({"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "triangles": [[0, 1]]}),
            json!({"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "triangles": [[0, 1, 3]]}),
            json!({"positions": [[0, 0, 0], [1, 0], [0, 1, 0]], "triangles": [[0, 1, 2]]}),
            json!({"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "triangles": [[0, -1, 2]]}),
        ] {
            assert_eq!(mesh_from_model_reply(&reply), Err(bad.clone()), "{reply}");
        }
    }

    #[test]
    fn only_features_on_existing_material_are_scoped() {
        use crate::design::Operation;
        let boxed = |operation| FeatureKind::Box {
            corner: ["0".into(), "0".into(), "0".into()],
            length: "1".into(),
            width: "1".into(),
            height: "1".into(),
            operation,
        };
        assert!(!boxed(Operation::NewBody).modifies_existing_solid(), "a new body is not scoped");
        for operation in [Operation::Cut, Operation::Join, Operation::Intersect] {
            assert!(boxed(operation).modifies_existing_solid(), "{operation:?}");
        }
        let moved = FeatureKind::Move { bodies: vec!["Body1".into()], translate: ["1".into(), "0".into(), "0".into()], turn: None };
        assert!(!moved.modifies_existing_solid(), "a move names its bodies itself");
        let fillet = FeatureKind::Fillet { edge_names: vec![], edges: vec![], radius: "1".into(), tangent_chain: None };
        assert!(!fillet.modifies_existing_solid(), "a fillet names its edges itself");
    }

    #[test]
    fn edge_names_are_remapped_part_wise() {
        let map = |id: u32| id + 100;
        assert_eq!(remap_edge_name("F2:side:l1|F2:top", &map), "F102:side:l1|F102:top");
        assert_eq!(remap_edge_name("F6:start|F4:bore:side:0", &map), "F106:start|F104:bore:side:0");
        assert_eq!(remap_edge_name("some other name", &map), "some other name");
        assert_eq!(remap_edge_name("F2:side:l3", &map), "F102:side:l3");
    }

    /// RM-022, the transaction shape of a conversion: the plan is pure and all-or-nothing — one
    /// delete of the import feature, then the adds in dependency order (the body-making extrude
    /// before every solid-modifying feature that references it) — so the plugin's single
    /// `plugin.run` transaction is one undo step, and a refusal changes nothing.
    #[test]
    fn the_plan_is_one_undo_step_in_dependency_order() {
        let design = plate_design();
        let doc = doc();
        let plan = plan_convert(&design, &doc).expect("a plan");
        // One undo step: exactly the mesh body's import feature is deleted, nothing else.
        assert_eq!(plan.delete_features, vec![doc.import_feature]);
        assert_eq!(plan.new_body, doc.body, "the rebuilt body takes the converted body's name");
        // Dependency order: the new_body extrude precedes every step that modifies or references
        // existing material, and no step references a feature id above the plan's own.
        let new_body_pos = plan
            .steps
            .iter()
            .position(|s| s.feature["type"] == "extrude" && s.feature["operation"] == "new_body")
            .expect("a new_body extrude");
        let last_modifying = plan
            .steps
            .iter()
            .rposition(|s| s.feature.get("participants").is_some() || s.feature["type"] == "fillet")
            .expect("modifying steps");
        assert!(new_body_pos < last_modifying, "the body is made before it is modified: {new_body_pos} vs {last_modifying}");
        let max_id = plan.steps.iter().map(|s| s.feature["id"].as_u64().expect("id")).max().expect("ids");
        for step in &plan.steps {
            for key in ["sketch", "features"] {
                if let Some(v) = step.feature.get(key) {
                    let ids = match v {
                        Value::Number(n) => vec![n.as_u64().expect("id")],
                        Value::Array(a) => a.iter().map(|n| n.as_u64().expect("id")).collect(),
                        _ => vec![],
                    };
                    assert!(ids.iter().all(|&id| id <= max_id), "{key} references only the plan's own ids");
                }
            }
        }
        // Refusals produce no steps and no delete: nothing is half-written.
        let mut shared = doc.clone();
        shared.import_feature_shared = true;
        assert!(plan_convert(&design, &shared).is_err_and(|_| true), "a shared import refuses");
        let mut clashing = doc.clone();
        clashing.param_names.push(design.params.iter().find(|p| !p.model).expect("a user param").name.clone());
        assert!(plan_convert(&design, &clashing).is_err_and(|_| true), "a param clash refuses");
    }

    /// RM-022, non-selected bodies: every solid-modifying step is scoped to exactly the
    /// selected body, so a multi-body design's siblings are never touched.
    #[test]
    fn only_the_selected_body_is_a_participant() {
        let design = plate_design();
        let mut doc = doc();
        doc.body = "Plate".into();
        let plan = plan_convert(&design, &doc).expect("a plan");
        let scoped: Vec<&Value> = plan.steps.iter().filter_map(|s| s.feature.get("participants")).collect();
        assert!(!scoped.is_empty(), "the plate design has scoped steps");
        assert!(scoped.iter().all(|p| *p == &json!(["Plate"])), "every participants list is exactly the selected body: {scoped:?}");
        for step in &plan.steps {
            for key in ["body_names", "bodies"] {
                if let Some(names) = step.feature.get(key).and_then(Value::as_array) {
                    assert!(names.iter().all(|n| n == "Plate"), "{key} names only the selected body: {names:?}");
                }
            }
        }
    }
}
