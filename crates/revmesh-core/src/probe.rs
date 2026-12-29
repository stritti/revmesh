//! Host capability probes (roadmap 10.3, RM-007): which operations the pinned host actually
//! supports, measured and recorded explicitly — an unsupported operation is an explicit
//! `supported: false` entry with the host's answer, never an assumption. The pinned interface
//! itself is tied down by `baseline.json`'s `vendored_wit_sha256` and the `solidcraft-version`
//! workflow; these probes cover the operations the importer runs at runtime, each on a tiny
//! staged design so the probe measures the host, not the part.

use serde::{Deserialize, Serialize};

/// The schema version of a serialised probe report (the version hook of `revmesh.report/1` and
/// `revmesh.plan/1`). `/2` adds the tri-state [`ProbeState`] and the RM-040 feature probes.
pub const PROBE_SCHEMA: &str = "revmesh.probe/2";

/// The read-only commands the pinned WIT (`evaluate@0.2`) allows on a staged design, probed in
/// this order. `document.inspect` doubles as the import's sandbox self-check verdict.
pub const EVALUATE_COMMANDS: [&str; 5] = ["document.inspect", "inspect.measure", "model.edges", "model.faces", "timeline.roll_to"];

/// The arguments for one probed command: the body-scoped topology commands `model.edges` and
/// `model.faces` need the staged design's body by name (`{"body": "..."}`), the others take none.
#[must_use]
pub fn args_for(command: &str, body: Option<&str>) -> String {
    match (command, body) {
        ("model.edges" | "model.faces", Some(b)) => {
            let name = serde_json::to_string(b).unwrap_or_else(|_| "\"?\"".to_owned());
            format!("{{\"body\": {name}}}")
        }
        _ => "{}".to_owned(),
    }
}

/// The first body name in a serialised design's JSON (the first feature's `body_names`), for the
/// topology probes' `body` argument.
#[must_use]
pub fn first_body_name(design_json: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(design_json).ok()?;
    // A sketch-based design starts with a bodyless Sketch1 and creates Body1 in the extrusion,
    // so search all features for the first one that names a body rather than assuming features[0].
    v.get("features")?.as_array()?.iter().find_map(|f| f.get("body_names")?.get(0)?.as_str().map(str::to_owned))
}

/// The placement probe (RM-008): whether a `move` feature can turn a body, i.e. whether the host
/// can place a body at an arbitrary pose. Probed by staging a minimal design whose move turns a
/// 10 x 10 mm plate by 45° about Z and measuring the result: the host's own fields are
/// `rotate_axis` (a direction) and `angle` (an expression) on `move` (design format 84). Opening
/// the design is not enough — a field the host does not read is kept and ignored, so only the
/// measured footprint tells whether the body actually turned.
pub const PLACEMENT_PROBE: &str = "move.rotate_axis";

/// The command whose reply [`placement_outcome`] reads: it measures the staged probe design.
pub const PLACEMENT_COMMAND: &str = "inspect.measure";

/// The probe plate's side in mm; turned by 45° its footprint grows to
/// `side * sqrt(2)` along X.
const PLACEMENT_SIDE: f64 = 10.0;

/// The turn the probe asks for, in degrees.
const PLACEMENT_ANGLE_DEG: f64 = 45.0;

/// The placement probe's staged design: a minimal plate whose `move` also turns it by
/// 45° about Z, through the host's `rotate_axis` and `angle` fields. Built
/// here, in the core, because the plugin crate holds no JSON dependency — it only stages this
/// string and reads the reply.
///
/// # Panics
///
/// Never: a design revmesh writes always serialises.
#[must_use]
pub fn placement_probe_design() -> String {
    use crate::recognize::PlateSpec;
    let spec = PlateSpec {
        x: PLACEMENT_SIDE,
        y: PLACEMENT_SIDE,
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
    let mesh = crate::synth::plate(&spec, 8, [0.0; 3]);
    let design = crate::import::import_mesh(&mesh, "probe.stl", &crate::ImportOptions::default()).design;
    let mut v: serde_json::Value = serde_json::from_str(&design.to_json()).expect("a design always serialises");
    if let Some(features) = v.get_mut("features").and_then(|f| f.as_array_mut()) {
        for f in features.iter_mut() {
            if f.get("type").and_then(|t| t.as_str()) == Some("move") {
                let o = f.as_object_mut().expect("a feature is an object");
                o.insert("rotate_axis".into(), serde_json::json!([0.0, 0.0, 1.0]));
                o.insert("angle".into(), serde_json::json!(format!("{PLACEMENT_ANGLE_DEG} deg")));
            }
        }
    }
    v.to_string()
}

/// The placement probe's outcome from the [`PLACEMENT_COMMAND`] reply on the staged design, or
/// from the call's error. Supported only when the measured body's footprint along X is the turned
/// plate's (`side * sqrt(2)`), not the plate's own side: unsupported is explicit, with the host's
/// answer as the note.
#[must_use]
pub fn placement_outcome(reply: Result<&str, &str>) -> ProbeOutcome {
    let (state, note) = match reply {
        Ok(reply) => match serde_json::from_str::<serde_json::Value>(reply) {
            Ok(v) => match v.get("error").and_then(|e| e.as_str()).filter(|e| !e.is_empty()) {
                Some(reason) => (ProbeState::Unsupported, reason.to_owned()),
                None => match footprint_x(&v) {
                    Some(width) => {
                        let turned = PLACEMENT_SIDE * (PLACEMENT_ANGLE_DEG.to_radians().cos() + PLACEMENT_ANGLE_DEG.to_radians().sin());
                        if (width - turned).abs() < 1e-3 {
                            (ProbeState::Supported, format!("the host turned the probe plate: {width:.3} mm wide along X"))
                        } else {
                            (
                                ProbeState::Unsupported,
                                format!("the host ignored the turn: {width:.3} mm wide along X, {turned:.3} mm expected"),
                            )
                        }
                    }
                    None => (ProbeState::Unsupported, "the measurement holds no body's bounding box".to_owned()),
                },
            },
            Err(_) => (ProbeState::Unsupported, reply.chars().take(160).collect::<String>()),
        },
        Err(error) => (ProbeState::Unsupported, error.to_owned()),
    };
    ProbeOutcome { operation: PLACEMENT_PROBE.to_owned(), state, note }
}

/// The first measured body's width along X, from an `inspect.measure` reply's
/// `bodies[0].bbox.{min,max}`.
fn footprint_x(reply: &serde_json::Value) -> Option<f64> {
    let bbox = reply.get("bodies")?.get(0)?.get("bbox")?;
    Some(bbox.get("max")?.get(0)?.as_f64()? - bbox.get("min")?.get(0)?.as_f64()?)
}

/// The write features RM-040 (roadmap 11.1) probes on the pinned host, in this order. Each is
/// staged as a minimal design carrying the feature ([`feature_probe_design`]) and opened with
/// `document.inspect`, which evaluates the design's history: a host that cannot build the
/// feature answers, and the answer is recorded.
pub const FEATURE_PROBES: [&str; 8] = [
    "feature.revolve",
    "feature.extrude_taper",
    "feature.draft",
    "feature.mirror",
    "feature.sphere",
    "feature.torus",
    "feature.shell",
    "feature.placed_sketch",
];

/// The command the feature probes run on their staged design: `document.inspect` opens the design
/// on the first run and evaluates its history, so one run measures whether the host can build
/// the probed feature at all.
pub const FEATURE_PROBE_COMMAND: &str = "document.inspect";

/// The base design every feature probe extends: a plain 20 x 20 x 2 mm plate (sketch 1, extrude
/// 2, body `Body1`), built by the same writer the import uses, so the probe measures the host's
/// support for the added feature, not the base.
fn base_probe_design() -> serde_json::Value {
    use crate::recognize::PlateSpec;
    let spec = PlateSpec {
        x: 20.0,
        y: 20.0,
        z: 2.0,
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
    serde_json::from_str(&spec.to_design("probe").to_json()).expect("a design always serialises")
}

/// Appends a feature to a probe design, assigning the next id.
fn push_feature(design: &mut serde_json::Value, feature: serde_json::Value) {
    let next_id = design["next_id"].as_u64().expect("next_id is a number") as usize;
    let mut feature = feature;
    feature["id"] = serde_json::json!(next_id);
    design["features"].as_array_mut().expect("features is an array").push(feature);
    design["next_id"] = serde_json::json!(next_id + 1);
}

/// The staged design for one [`FEATURE_PROBES`] operation: the base plate plus (or with) the
/// probed feature. `None` for an unknown operation.
///
/// # Panics
///
/// Never: a design revmesh writes always serialises.
#[must_use]
pub fn feature_probe_design(operation: &str) -> Option<String> {
    let mut v = base_probe_design();
    match operation {
        // The plate's sketch is a 20 x 20 rectangle whose left edge lies on the world Y axis;
        // revolving it about that axis is a plain solid of revolution.
        "feature.revolve" => push_feature(
            &mut v,
            serde_json::json!({"name": "Revolve1", "type": "revolve", "sketch": 1, "profiles": {"type": "all"},
                "axis": {"type": "world", "axis": "Y"}, "angle": "360 deg", "operation": "new_body"}),
        ),
        // The plate's own extrude with a taper angle on its extent.
        "feature.extrude_taper" => {
            let extent = &mut v["features"][1]["extent"];
            extent.as_object_mut().expect("extent is an object").insert("taper".into(), serde_json::json!("5 deg"));
        }
        "feature.draft" => push_feature(
            &mut v,
            serde_json::json!({"name": "Draft1", "type": "draft", "faces": [[10.0, 0.0, 1.0]], "angle": "2 deg",
                "neutral": {"type": "origin", "name": "XY"}, "pull": [0.0, 0.0, 1.0]}),
        ),
        "feature.mirror" => push_feature(
            &mut v,
            serde_json::json!({"name": "Mirror1", "type": "mirror", "features": [2], "plane": {"type": "origin", "name": "XZ"}}),
        ),
        "feature.sphere" => push_feature(
            &mut v,
            serde_json::json!({"name": "Sphere1", "type": "sphere", "center": [30.0, 10.0, 1.0], "radius": "5 mm", "operation": "join"}),
        ),
        "feature.torus" => push_feature(
            &mut v,
            serde_json::json!({"name": "Torus1", "type": "torus", "center": [30.0, 10.0, 0.0], "major": "10 mm", "minor": "3 mm", "operation": "join"}),
        ),
        // The plate's top face, picked by a point on it.
        "feature.shell" => push_feature(
            &mut v,
            serde_json::json!({"name": "Shell1", "type": "shell", "body": "Body1", "faces": [[10.0, 10.0, 2.0]], "thickness": "1 mm"}),
        ),
        // The plate's sketch again, on a plane offset 5 mm from the origin XY.
        "feature.placed_sketch" => {
            let mut sketch = v["features"][0].clone();
            sketch["name"] = serde_json::json!("Sketch2");
            sketch["plane"] = serde_json::json!({"type": "offset", "base": {"type": "origin", "name": "XY"}, "distance": "5 mm"});
            push_feature(&mut v, sketch);
        }
        _ => return None,
    }
    Some(v.to_string())
}

/// A feature probe's outcome from staging and running [`FEATURE_PROBE_COMMAND`] on its design:
/// `unknown` when the design could not be staged at all (the probe never reached the host),
/// `unsupported` when the host answered with an error — a design it cannot open fails the call,
/// and a feature that fails to rebuild is a successful reply with the failure in
/// `timeline[*].error` — and `supported` only when the staged design opened and every timeline
/// feature evaluated. The reply is read with the same parser as the import's sandbox self-check
/// ([`crate::import::SelfCheck::from_inspect_reply`]), so a failed feature rebuild is never
/// recorded as support.
#[must_use]
pub fn feature_outcome(operation: &str, staged: bool, reply: Result<&str, &str>) -> ProbeOutcome {
    if !staged {
        return ProbeOutcome {
            operation: operation.to_owned(),
            state: ProbeState::Unknown,
            note: "the probe design could not be staged".to_owned(),
        };
    }
    match reply {
        Ok(reply) => match crate::import::SelfCheck::from_inspect_reply(reply) {
            crate::import::SelfCheck::Passed => {
                ProbeOutcome { operation: operation.to_owned(), state: ProbeState::Supported, note: reply.chars().take(160).collect() }
            }
            crate::import::SelfCheck::Failed(reason) => {
                ProbeOutcome { operation: operation.to_owned(), state: ProbeState::Unsupported, note: reason }
            }
            crate::import::SelfCheck::Unavailable => ProbeOutcome {
                operation: operation.to_owned(),
                state: ProbeState::Unknown,
                note: "the inspect reply could not be read".to_owned(),
            },
        },
        Err(error) => {
            ProbeOutcome { operation: operation.to_owned(), state: ProbeState::Unsupported, note: error.chars().take(160).collect() }
        }
    }
}

/// A probe's verdict (RM-040): the host answered `supported` or `unsupported`; `unknown` is the
/// probe's own failure (the staged design could not be staged at all), never a host answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeState {
    /// The host ran the probed operation on the staged design.
    Supported,
    /// The host answered that it cannot; `note` carries its answer.
    Unsupported,
    /// The probe itself failed before reaching the host (staging failed).
    Unknown,
}

/// One probed operation's outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeOutcome {
    /// The operation, e.g. an `evaluate.run` command name or a `feature.*` probe.
    pub operation: String,
    /// The verdict; `unsupported` and `unknown` are explicit, with `note`.
    pub state: ProbeState,
    /// The host's answer: a short reply summary, or the error for an unsupported operation.
    pub note: String,
}

impl ProbeOutcome {
    /// Whether the host ran the probed operation.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        self.state == ProbeState::Supported
    }

    /// A probe's outcome from an `evaluate.run` reply: a command-level failure arrives as a JSON
    /// reply with a top-level `error` (per the vendored contract), not as a call error, and must
    /// be recorded as unsupported — the reply alone does not mean the operation worked.
    #[must_use]
    pub fn from_reply(operation: &str, reply: &str) -> Self {
        let command_error = serde_json::from_str::<serde_json::Value>(reply)
            .ok()
            .and_then(|v| v.get("error").and_then(serde_json::Value::as_str).map(str::to_owned))
            .filter(|e| !e.is_empty());
        match command_error {
            Some(error) => {
                Self { operation: operation.to_owned(), state: ProbeState::Unsupported, note: format!("command error: {error}") }
            }
            None => Self { operation: operation.to_owned(), state: ProbeState::Supported, note: reply.chars().take(160).collect() },
        }
    }
}

/// The probe report, carried in the import report's `details.probes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeReport {
    /// Always [`PROBE_SCHEMA`].
    pub schema: String,
    /// One outcome per probed operation, in [`EVALUATE_COMMANDS`] order.
    pub probes: Vec<ProbeOutcome>,
    /// The placement probe (RM-008): whether the host places bodies at arbitrary poses.
    pub placement: ProbeOutcome,
}

impl ProbeReport {
    /// A report from the raw outcomes of [`EVALUATE_COMMANDS`] and the placement probe.
    #[must_use]
    pub fn new(probes: Vec<ProbeOutcome>, placement: ProbeOutcome) -> Self {
        Self { schema: PROBE_SCHEMA.to_owned(), probes, placement }
    }

    /// Whether every probed operation is supported.
    #[must_use]
    pub fn all_supported(&self) -> bool {
        self.probes.iter().all(ProbeOutcome::is_supported) && self.placement.is_supported()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_report_is_versioned_and_round_trips() {
        let placement =
            ProbeOutcome { operation: PLACEMENT_PROBE.into(), state: ProbeState::Unsupported, note: "the host ignored the turn".into() };
        let report = ProbeReport::new(
            vec![
                ProbeOutcome { operation: "document.inspect".into(), state: ProbeState::Supported, note: "ok".into() },
                ProbeOutcome { operation: "timeline.roll_to".into(), state: ProbeState::Unsupported, note: "unknown command".into() },
            ],
            placement.clone(),
        );
        let json: serde_json::Value = serde_json::to_value(&report).expect("serialises");
        assert_eq!(json["schema"], PROBE_SCHEMA);
        assert_eq!(json["probes"][1]["state"], "unsupported", "unsupported is explicit, not absent");
        assert_eq!(json["placement"]["operation"], PLACEMENT_PROBE);
        assert_eq!(json["placement"]["state"], "unsupported");
        let back: ProbeReport = serde_json::from_value(json).expect("parses back");
        assert_eq!(back, report);
        assert!(!report.all_supported());
        let all = ProbeReport::new(
            vec![ProbeOutcome { operation: "document.inspect".into(), state: ProbeState::Supported, note: String::new() }],
            ProbeOutcome { operation: PLACEMENT_PROBE.into(), state: ProbeState::Supported, note: String::new() },
        );
        assert!(all.all_supported());
    }

    #[test]
    fn every_evaluate_command_is_probed() {
        assert_eq!(EVALUATE_COMMANDS.len(), 5);
        assert!(EVALUATE_COMMANDS.contains(&"document.inspect"));
    }
}

#[cfg(test)]
mod from_reply_tests {
    use super::*;

    /// A reply with a top-level `error` is a command-level failure: the operation is recorded
    /// unsupported, not supported.
    #[test]
    fn a_command_level_error_reply_is_not_supported() {
        let p = ProbeOutcome::from_reply("model.faces", r#"{"error": "unknown command"}"#);
        assert_eq!(p.state, ProbeState::Unsupported, "{p:?}");
        assert!(p.note.contains("unknown command"), "{p:?}");
        let placement = ProbeOutcome { operation: PLACEMENT_PROBE.into(), state: ProbeState::Supported, note: String::new() };
        assert!(!ProbeReport::new(vec![p], placement).all_supported());
    }

    #[test]
    fn a_successful_reply_is_supported() {
        let p = ProbeOutcome::from_reply("document.inspect", r#"{"timeline": []}"#);
        assert_eq!(p.state, ProbeState::Supported, "{p:?}");
    }
}

#[cfg(test)]
mod args_tests {
    use super::*;

    #[test]
    fn topology_probes_take_the_body_name() {
        assert_eq!(args_for("model.faces", Some("bracket")), "{\"body\": \"bracket\"}");
        assert_eq!(args_for("model.edges", Some("a\"b")), "{\"body\": \"a\\\"b\"}");
        assert_eq!(args_for("model.faces", None), "{}");
        assert_eq!(args_for("document.inspect", Some("bracket")), "{}");
    }

    #[test]
    fn the_first_body_name_comes_from_the_design_json() {
        let json = br#"{"features": [{"id": 1, "name": "Extrude1", "body_names": ["bracket"]}]}"#;
        assert_eq!(first_body_name(json).as_deref(), Some("bracket"));
        assert_eq!(first_body_name(br#"{"features": []}"#), None);
        assert_eq!(first_body_name(b"not json"), None);
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    fn measured(min_x: f64, max_x: f64) -> String {
        serde_json::json!({"bodies": [{"name": "Body1", "bbox": {"min": [min_x, 0.0, 0.0], "max": [max_x, 14.142_135_623_730_951, 1.0]}}]})
            .to_string()
    }

    /// The probe design asks for the turn with the host's own fields (format 84), not with a
    /// field the host would keep and ignore.
    #[test]
    fn the_probe_turns_its_move_with_the_hosts_fields() {
        let v: serde_json::Value = serde_json::from_str(&placement_probe_design()).expect("json");
        assert_eq!(v["format"], crate::design::FORMAT);
        let moves: Vec<_> = v["features"].as_array().expect("features").iter().filter(|f| f["type"] == "move").collect();
        assert_eq!(moves.len(), 1, "{v}");
        assert_eq!(moves[0]["rotate_axis"], serde_json::json!([0.0, 0.0, 1.0]));
        assert_eq!(moves[0]["angle"], "45 deg");
        assert!(moves[0].get("rotation").is_none(), "`rotation` is not a host field");
    }

    /// Supported only when the measured body really turned: 10 mm x sqrt(2) wide along X.
    #[test]
    fn a_turned_footprint_is_supported_and_an_unturned_one_is_not() {
        let turned = placement_outcome(Ok(&measured(-7.071_067_811_865_475, 7.071_067_811_865_475)));
        assert!(turned.is_supported(), "{turned:?}");
        assert_eq!(turned.operation, PLACEMENT_PROBE);
        let ignored = placement_outcome(Ok(&measured(0.0, 10.0)));
        assert_eq!(ignored.state, ProbeState::Unsupported, "{ignored:?}");
        assert!(ignored.note.contains("ignored the turn"), "{ignored:?}");
    }

    #[test]
    fn errors_and_replies_without_a_body_are_unsupported() {
        assert_eq!(placement_outcome(Ok(r#"{"error": "unknown field"}"#)).state, ProbeState::Unsupported);
        assert_eq!(placement_outcome(Ok(r#"{"bodies": []}"#)).state, ProbeState::Unsupported);
        assert_eq!(placement_outcome(Ok("not json")).state, ProbeState::Unsupported);
        let failed = placement_outcome(Err("staging failed"));
        assert_eq!(failed.state, ProbeState::Unsupported);
        assert_eq!(failed.note, "staging failed");
    }
}

#[cfg(test)]
mod feature_probe_tests {
    use super::*;

    /// Every RM-040 feature probe stages a design in the pinned format that carries its feature.
    #[test]
    fn every_feature_probe_design_carries_its_feature() {
        for operation in FEATURE_PROBES {
            let json = feature_probe_design(operation).unwrap_or_else(|| panic!("no design for {operation}"));
            let v: serde_json::Value = serde_json::from_str(&json).expect("json");
            assert_eq!(v["format"], crate::design::FORMAT, "{operation}");
            let features = v["features"].as_array().expect("features");
            let types: Vec<&str> = features.iter().filter_map(|f| f["type"].as_str()).collect();
            let expected = match operation {
                "feature.revolve" => "revolve",
                "feature.extrude_taper" => {
                    let extrude = features.iter().find(|f| f["type"] == "extrude").expect("the base plate extrudes");
                    assert_eq!(extrude["extent"]["taper"], "5 deg", "{operation}");
                    "extrude"
                }
                "feature.draft" => "draft",
                "feature.mirror" => "mirror",
                "feature.sphere" => "sphere",
                "feature.torus" => "torus",
                "feature.shell" => "shell",
                "feature.placed_sketch" => {
                    let sketch = features.iter().find(|f| f["name"] == "Sketch2").expect("the placed sketch");
                    assert_eq!(sketch["plane"]["type"], "offset", "{operation}");
                    "sketch"
                }
                _ => unreachable!(),
            };
            assert!(types.contains(&expected), "{operation}: {types:?}");
            assert!(v["next_id"].as_u64().expect("next_id") as usize > features.len() - 1, "{operation}");
        }
        assert_eq!(feature_probe_design("feature.nope"), None);
    }

    #[test]
    fn feature_outcomes_are_supported_unsupported_or_unknown() {
        let ok = feature_outcome("feature.sphere", true, Ok(r#"{"timeline": []}"#));
        assert_eq!(ok.state, ProbeState::Supported, "{ok:?}");
        let command_error = feature_outcome("feature.torus", true, Ok(r#"{"error": "unknown feature"}"#));
        assert_eq!(command_error.state, ProbeState::Unsupported, "{command_error:?}");
        assert!(command_error.note.contains("unknown feature"), "{command_error:?}");
        let call_error = feature_outcome("feature.shell", true, Err("the app can't open the design"));
        assert_eq!(call_error.state, ProbeState::Unsupported, "{call_error:?}");
        let not_staged = feature_outcome("feature.revolve", false, Err("staging failed"));
        assert_eq!(not_staged.state, ProbeState::Unknown, "{not_staged:?}");
    }

    /// A successful `document.inspect` reply whose timeline carries a feature error is a failed
    /// rebuild, not host support: unsupported, with the feature's name and reason kept.
    #[test]
    fn a_timeline_feature_error_is_unsupported_with_its_reason() {
        let reply = r#"{"timeline": [{"name": "Extrude1", "error": null}, {"name": "Shell1", "error": "cannot shell a mesh face"}]}"#;
        let outcome = feature_outcome("feature.shell", true, Ok(reply));
        assert_eq!(outcome.state, ProbeState::Unsupported, "{outcome:?}");
        assert!(outcome.note.contains("Shell1"), "{outcome:?}");
        assert!(outcome.note.contains("cannot shell a mesh face"), "{outcome:?}");
        let fine = feature_outcome("feature.sphere", true, Ok(r#"{"timeline": [{"name": "Extrude1", "error": null}]}"#));
        assert_eq!(fine.state, ProbeState::Supported, "{fine:?}");
    }
}
