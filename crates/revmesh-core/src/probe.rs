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

/// The placement probe (RM-008): whether a `move` feature can carry a rotation, i.e. whether the
/// host can place a body at an arbitrary pose. Probed by staging a minimal design whose move has
/// the pinned host's real `axis`/`angle` fields and asking the host to open it.
pub const PLACEMENT_PROBE: &str = "move.rotation";

/// The placement probe's staged design: a minimal plate whose `move` carries the pinned host's
/// rotation fields — SolidCraft saves a transform as a Move feature's translation, axis/angle and
/// origin, so the probe rotates about Z with `axis`/`angle` rather than an Euler-style property.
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
                let f = f.as_object_mut().expect("a feature is an object");
                f.insert("axis".into(), serde_json::json!(["0", "0", "1"]));
                f.insert("angle".into(), serde_json::json!("45 deg"));
                f.insert("origin".into(), serde_json::json!(["0", "0", "0"]));
            }
        }
    }
    v.to_string()
}

/// The placement probe's outcome from the staged design's `document.inspect` reply, or from the
/// call's error. A failed command is a top-level `error`, and a timeline feature that failed to
/// evaluate — the rotated `move` itself, i.e. the host cannot carry the rotation — carries its own
/// `error` without a top-level one (the same reply shape as
/// [`crate::import::SelfCheck::from_inspect_reply`]); either failure means unsupported,
/// explicitly, with the host's answer as the note. A rebuilt timeline without errors is the pose
/// verification: the move with `axis`/`angle` actually evaluated.
#[must_use]
pub fn placement_outcome(reply: Result<&str, &str>) -> ProbeOutcome {
    let (supported, note) =
        match reply {
            Ok(reply) => match serde_json::from_str::<serde_json::Value>(reply) {
                Ok(v) => {
                    if let Some(reason) = v.get("error").and_then(|e| e.as_str()).filter(|e| !e.is_empty()) {
                        (false, reason.to_owned())
                    } else if let Some(feature) = v.get("timeline").and_then(|t| t.as_array()).and_then(|features| {
                        features.iter().find(|f| f.get("error").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty()))
                    }) {
                        let name = feature.get("name").and_then(|n| n.as_str()).unwrap_or("?");
                        let reason = feature.get("error").and_then(|e| e.as_str()).unwrap_or("failed");
                        (false, format!("feature `{name}`: {reason}"))
                    } else {
                        (true, "the host opened a move with a rotation".to_owned())
                    }
                }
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

impl ProbeOutcome {
    /// One evaluate command's outcome from its reply. The pinned WIT documents that command
    /// failures arrive as successful calls whose reply is a JSON `{"error": "..."}` object, not
    /// as call errors — an error reply is an unsupported operation, not a supported one.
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

    #[test]
    fn a_command_error_reply_is_unsupported_not_supported() {
        let outcome = ProbeOutcome::from_reply("inspect.measure", r#"{"error": "unknown command"}"#);
        assert!(!outcome.supported);
        assert!(outcome.note.contains("unknown command"));
        assert_eq!(outcome.operation, "inspect.measure");
        let outcome = ProbeOutcome::from_reply("document.inspect", r#"{"timeline": []}"#);
        assert!(outcome.supported);
    }

    #[test]
    fn a_failed_timeline_feature_fails_the_placement_probe() {
        let reply = r#"{"timeline": [{"id": 1, "name": "Move1", "type": "Move", "error": "cannot rotate a mesh body"}]}"#;
        let outcome = placement_outcome(Ok(reply));
        assert!(!outcome.supported, "a failed move must not certify rotation support");
        assert_eq!(outcome.note, "feature `Move1`: cannot rotate a mesh body");
        let ok = placement_outcome(Ok(r#"{"timeline": [{"id": 1, "name": "Move1", "type": "Move", "error": null}]}"#));
        assert!(ok.supported);
        let failed = placement_outcome(Ok(r#"{"error": "cannot open"}"#));
        assert!(!failed.supported);
    }
}
