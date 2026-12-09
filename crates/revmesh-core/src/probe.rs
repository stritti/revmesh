//! Host capability probes (roadmap 10.3, RM-007): which operations the pinned host actually
//! supports, measured and recorded explicitly — an unsupported operation is an explicit
//! `supported: false` entry with the host's answer, never an assumption. The pinned interface
//! itself is tied down by `baseline.json`'s `vendored_wit_sha256` and the `solidcraft-version`
//! workflow; these probes cover the operations the importer runs at runtime, each on a tiny
//! staged design so the probe measures the host, not the part.

use serde::{Deserialize, Serialize};

/// The schema version of a serialised probe report (the version hook of `revmesh.report/1` and
/// `revmesh.plan/1`).
pub const PROBE_SCHEMA: &str = "revmesh.probe/1";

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
    v.get("features")?.get(0)?.get("body_names")?.get(0)?.as_str().map(str::to_owned)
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

/// The probe plate's side in mm; turned by [`PLACEMENT_ANGLE_DEG`] its footprint grows to
/// `side * sqrt(2)` along X.
const PLACEMENT_SIDE: f64 = 10.0;

/// The turn the probe asks for, in degrees.
const PLACEMENT_ANGLE_DEG: f64 = 45.0;

/// The placement probe's staged design: a minimal plate whose `move` also turns it by
/// [`PLACEMENT_ANGLE_DEG`] about Z, through the host's `rotate_axis` and `angle` fields. Built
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
    let (supported, note) = match reply {
        Ok(reply) => match serde_json::from_str::<serde_json::Value>(reply) {
            Ok(v) => match v.get("error").and_then(|e| e.as_str()).filter(|e| !e.is_empty()) {
                Some(reason) => (false, reason.to_owned()),
                None => match footprint_x(&v) {
                    Some(width) => {
                        let turned = PLACEMENT_SIDE * (PLACEMENT_ANGLE_DEG.to_radians().cos() + PLACEMENT_ANGLE_DEG.to_radians().sin());
                        if (width - turned).abs() < 1e-3 {
                            (true, format!("the host turned the probe plate: {width:.3} mm wide along X"))
                        } else {
                            (false, format!("the host ignored the turn: {width:.3} mm wide along X, {turned:.3} mm expected"))
                        }
                    }
                    None => (false, "the measurement holds no body's bounding box".to_owned()),
                },
            },
            Err(_) => (false, reply.chars().take(160).collect::<String>()),
        },
        Err(error) => (false, error.to_owned()),
    };
    ProbeOutcome { operation: PLACEMENT_PROBE.to_owned(), supported, note }
}

/// The first measured body's width along X, from an `inspect.measure` reply's
/// `bodies[0].bbox.{min,max}`.
fn footprint_x(reply: &serde_json::Value) -> Option<f64> {
    let bbox = reply.get("bodies")?.get(0)?.get("bbox")?;
    Some(bbox.get("max")?.get(0)?.as_f64()? - bbox.get("min")?.get(0)?.as_f64()?)
}

/// One probed operation's outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeOutcome {
    /// The operation, e.g. an `evaluate.run` command name.
    pub operation: String,
    /// Whether the host ran it on the staged design; `false` is explicit, with `note`.
    pub supported: bool,
    /// The host's answer: a short reply summary, or the error for an unsupported operation.
    pub note: String,
}

impl ProbeOutcome {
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
            Some(error) => Self { operation: operation.to_owned(), supported: false, note: format!("command error: {error}") },
            None => Self { operation: operation.to_owned(), supported: true, note: reply.chars().take(160).collect() },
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
        self.probes.iter().all(|p| p.supported) && self.placement.supported
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_report_is_versioned_and_round_trips() {
        let placement = ProbeOutcome { operation: PLACEMENT_PROBE.into(), supported: false, note: "the host ignored the turn".into() };
        let report = ProbeReport::new(
            vec![
                ProbeOutcome { operation: "document.inspect".into(), supported: true, note: "ok".into() },
                ProbeOutcome { operation: "timeline.roll_to".into(), supported: false, note: "unknown command".into() },
            ],
            placement.clone(),
        );
        let json: serde_json::Value = serde_json::to_value(&report).expect("serialises");
        assert_eq!(json["schema"], PROBE_SCHEMA);
        assert_eq!(json["probes"][1]["supported"], false, "unsupported is explicit, not absent");
        assert_eq!(json["placement"]["operation"], PLACEMENT_PROBE);
        assert_eq!(json["placement"]["supported"], false);
        let back: ProbeReport = serde_json::from_value(json).expect("parses back");
        assert_eq!(back, report);
        assert!(!report.all_supported());
        let all = ProbeReport::new(
            vec![ProbeOutcome { operation: "document.inspect".into(), supported: true, note: String::new() }],
            ProbeOutcome { operation: PLACEMENT_PROBE.into(), supported: true, note: String::new() },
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
        assert!(!p.supported, "{p:?}");
        assert!(p.note.contains("unknown command"), "{p:?}");
        let placement = ProbeOutcome { operation: PLACEMENT_PROBE.into(), supported: true, note: String::new() };
        assert!(!ProbeReport::new(vec![p], placement).all_supported());
    }

    #[test]
    fn a_successful_reply_is_supported() {
        let p = ProbeOutcome::from_reply("document.inspect", r#"{"timeline": []}"#);
        assert!(p.supported, "{p:?}");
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
        assert!(turned.supported, "{turned:?}");
        assert_eq!(turned.operation, PLACEMENT_PROBE);
        let ignored = placement_outcome(Ok(&measured(0.0, 10.0)));
        assert!(!ignored.supported, "{ignored:?}");
        assert!(ignored.note.contains("ignored the turn"), "{ignored:?}");
    }

    #[test]
    fn errors_and_replies_without_a_body_are_unsupported() {
        assert!(!placement_outcome(Ok(r#"{"error": "unknown field"}"#)).supported);
        assert!(!placement_outcome(Ok(r#"{"bodies": []}"#)).supported);
        assert!(!placement_outcome(Ok("not json")).supported);
        let failed = placement_outcome(Err("staging failed"));
        assert!(!failed.supported);
        assert_eq!(failed.note, "staging failed");
    }
}
