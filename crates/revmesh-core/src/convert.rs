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
        }
    }
}

/// The acceptance gate for a converted body — the import's own gate: the rebuilt body's volume
/// must match the mesh body's within [`crate::plate::MAX_VOLUME_ERROR`], else the conversion is
/// refused and the host discards the whole transaction, leaving the design as it was.
pub fn volume_gate(rebuilt_mm3: f64, mesh_mm3: f64) -> Result<(), ConvertError> {
    let percent = (rebuilt_mm3 / mesh_mm3 - 1.0) * 100.0;
    if percent.abs() > crate::plate::MAX_VOLUME_ERROR * 100.0 { Err(ConvertError::VolumeMismatch(percent)) } else { Ok(()) }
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
        let new_body = obj.get("operation").and_then(Value::as_str) == Some("new_body");
        if matches!(obj.get("type").and_then(Value::as_str), Some("extrude" | "hole" | "cylinder" | "cone" | "box" | "pattern"))
            && !new_body
        {
            obj.insert("participants".into(), json!([doc.body]));
        }
        if let FeatureKind::Extrude { sketch, .. } = &feature.kind {
            obj.insert("sketch".into(), json!(map_id(*sketch)));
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
                if !brought.contains(&c.to_owned())
                    && let Some(p) = design.params.iter().find(|p| p.model && p.name == c)
                {
                    brought.push(p.name.clone());
                    params.push(step_param(p));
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
                first.params.push(step_param(p));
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

/// One step parameter, as [`command_param`].
fn step_param(p: &Param) -> Value {
    command_param(p)
}

/// Rewrites the `F<id>:…` feature ids in a topological edge name (`F2:side:l1|F2:top`), leaving
/// anything else as it is.
fn remap_edge_name(name: &str, map_id: &impl Fn(u32) -> u32) -> String {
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
        assert!(volume_gate(100.0, 100.0).is_ok());
        assert!(volume_gate(100.9, 100.0).is_ok(), "0.9% is within the 1% gate");
        assert!(volume_gate(99.2, 100.0).is_ok(), "-0.8% is within the gate");
        let err = volume_gate(101.5, 100.0).expect_err("1.5% is over the gate");
        let ConvertError::VolumeMismatch(percent) = err else { panic!("a volume mismatch: {err:?}") };
        assert!((percent - 1.5).abs() < 1e-9, "{percent}");
        let message = err.message(Locale::En);
        assert!(message.contains('1') && message.contains('%'), "{message}");
        assert!(volume_gate(98.9, 100.0).is_err(), "-1.1% is over the gate too");
    }

    #[test]
    fn edge_names_are_remapped_part_wise() {
        let map = |id: u32| id + 100;
        assert_eq!(remap_edge_name("F2:side:l1|F2:top", &map), "F102:side:l1|F102:top");
        assert_eq!(remap_edge_name("F6:start|F4:bore:side:0", &map), "F106:start|F104:bore:side:0");
        assert_eq!(remap_edge_name("some other name", &map), "some other name");
        assert_eq!(remap_edge_name("F2:side:l3", &map), "F102:side:l3");
    }
}
