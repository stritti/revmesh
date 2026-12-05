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

/// The placement probe (RM-008): whether a `move` feature can carry a rotation, i.e. whether the
/// host can place a body at an arbitrary pose. Probed by staging a minimal design whose move has a
/// `rotation` field and asking the host to open it.
pub const PLACEMENT_PROBE: &str = "move.rotation";

/// The placement probe's staged design: a minimal plate whose `move` carries a `rotation` field.
/// Built here, in the core, because the plugin crate holds no JSON dependency — it only stages
/// this string and reads the reply.
///
/// # Panics
///
/// Never: a design revmesh writes always serialises.
#[must_use]
pub fn placement_probe_design() -> String {
    use crate::recognize::PlateSpec;
    let spec = PlateSpec {
        x: 10.0,
        y: 10.0,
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
                f.as_object_mut().expect("a feature is an object").insert("rotation".into(), serde_json::json!(["0", "0", "45 deg"]));
            }
        }
    }
    v.to_string()
}

/// The placement probe's outcome from the staged design's `document.inspect` reply, or from the
/// call's error. Unsupported is explicit, with the host's answer as the note.
#[must_use]
pub fn placement_outcome(reply: Result<&str, &str>) -> ProbeOutcome {
    let (supported, note) = match reply {
        Ok(reply) => match serde_json::from_str::<serde_json::Value>(reply) {
            Ok(v) => match v.get("error").and_then(|e| e.as_str()).filter(|e| !e.is_empty()) {
                Some(reason) => (false, reason.to_owned()),
                None => (true, "the host opened a move with a rotation".to_owned()),
            },
            Err(_) => (false, reply.chars().take(160).collect::<String>()),
        },
        Err(error) => (false, error.to_owned()),
    };
    ProbeOutcome { operation: PLACEMENT_PROBE.to_owned(), supported, note }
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
        let placement = ProbeOutcome { operation: PLACEMENT_PROBE.into(), supported: false, note: "move has no rotation".into() };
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
