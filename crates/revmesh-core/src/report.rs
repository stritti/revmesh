//! The loss report: what an import could not carry over, in the shape SolidCraft shows.

use std::fmt::Display;

use serde::{Deserialize, Serialize};

use crate::i18n::Locale;

/// The schema version of the report's `details` (the host's own free-form field, shown under
/// "From the importer"): bump it when the details' shape changes, so a reader can tell which
/// shape it reads (roadmap 10.2, RM-002).
pub const REPORT_SCHEMA: &str = "revmesh.report/2";

/// The machine-readable measurements of an import, inside the report's `details`. A metric that
/// was not measured serialises as an explicit `null`, never silently absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReportMetrics {
    /// The rebuilt design's volume against the source mesh's, as a fraction; `null` when the
    /// part was not rebuilt.
    pub volume_error: Option<f64>,
    /// The largest per-face surface deviation between mesh and recognised faces, in mm; `null`
    /// when no face was measured.
    pub surface_deviation_mm: Option<f64>,
}

/// The report's `details`: the importer's own JSON, versioned by `schema` and round-trippable
/// (serialise, parse back, equal).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportDetails {
    /// Always [`REPORT_SCHEMA`].
    pub schema: String,
    /// The measured metrics, unknown ones explicit `null`.
    pub metrics: ReportMetrics,
    /// The host capability probes (roadmap 10.3, RM-007), when they ran; explicit `null` when not.
    pub probes: Option<crate::probe::ProbeReport>,
    /// The verified result contract (roadmap 12.4, RM-048), when the outcome is known; explicit
    /// `null` when not (the schema notes it: bump [`REPORT_SCHEMA`]).
    pub outcome: Option<crate::outcome::Outcome>,
}

impl Default for ReportDetails {
    fn default() -> Self {
        Self { schema: REPORT_SCHEMA.to_owned(), metrics: ReportMetrics::default(), probes: None, outcome: None }
    }
}

/// The report an importer returns to SolidCraft.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LossReport {
    /// One line on what was imported.
    pub summary: String,
    /// Each thing that was not carried over as it was.
    pub items: Vec<LossItem>,
    /// The importer's own machine-readable JSON (the host shows it under "From the importer").
    pub details: ReportDetails,
}

impl LossReport {
    /// A report with this summary and nothing lost.
    #[must_use]
    pub fn new(summary: impl Into<String>) -> Self {
        Self { summary: summary.into(), items: Vec::new(), details: ReportDetails::default() }
    }

    /// Adds an item.
    pub fn push(&mut self, item: LossItem) -> &mut Self {
        self.items.push(item);
        self
    }

    /// The report as the JSON the importer interface returns.
    ///
    /// # Panics
    ///
    /// Never: every field serialises.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a report always serialises")
    }
}

/// How bad a loss is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Worth knowing, nothing is missing.
    Info,
    /// Carried over in a lesser form.
    Degraded,
}

/// One thing that was not carried over as it was.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LossItem {
    /// How bad it is.
    pub severity: Severity,
    /// The kind of loss in the user's words; SolidCraft shows one line per title.
    pub title: String,
    /// What it concerns.
    pub subject: String,
    /// The details.
    pub message: String,
    /// A stable code for this kind of loss.
    pub code: &'static str,
}

/// The kinds of loss revmesh reports. Each kind fixes its stable code (`revmesh.<kind>`), its
/// severity and its catalog texts (`report.<kind>.title` and `.message`), so the three cannot
/// drift apart; [`LossItem::new`] builds the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossKind {
    /// Holes and rounded corners rebuilt as true circles changed the volume a little.
    Smoothed,
    /// The per-face surface deviation between the mesh and the recognised faces.
    Deviation,
    /// Nothing was recognised; the mesh is kept.
    Unrecognized,
    /// Lies slanted in the file: written straight and turned back by the last feature.
    Slanted,
    /// Recognised as slanted and written aligned to the axes (the import's `align` option,
    /// roadmap 8.5): the part is re-oriented, its corner moved where it was.
    Aligned,
    /// An inch file was converted to millimetres.
    Units,
    /// The recognised design failed the app's rebuild check; the mesh is kept.
    SelfCheck,
    /// Too many triangles to recognise; the mesh is kept.
    TooLarge,
    /// Coplanar facets were merged losslessly before recognition.
    Simplified,
    /// A newer revmesh release is out.
    UpdateAvailable,
    /// Recognised with openings the recognisers do not know cut from the mesh's own facets.
    Partial,
    /// The mesh's dihedral angles scatter continuously — a noisy scan or organic shape, not a
    /// clean CAD export (roadmap 9.1 profile; informational, never changes the verdict).
    Noisy,
    /// The combined recogniser determined the sharp core but refused late (roadmap 10.6, RM-021):
    /// an approximate parametric core is written instead of the mesh.
    Approximate,
    /// Nothing was recognised, but SolidCraft's own conversion turned the kept mesh into a solid that
    /// matches it ([`crate::solid`]): a solid without sketches or dimensions.
    Solid,
    /// The file holds several separate bodies, each imported on its own ([`crate::bodies`]).
    Bodies,
    /// The mesh misses a few facets; the recognised part closes these small holes.
    Mended,
}

impl LossKind {
    /// Every kind, for the catalog tests.
    pub const ALL: [Self; 16] = [
        Self::Smoothed,
        Self::Deviation,
        Self::Unrecognized,
        Self::Slanted,
        Self::Aligned,
        Self::Units,
        Self::SelfCheck,
        Self::TooLarge,
        Self::Simplified,
        Self::UpdateAvailable,
        Self::Partial,
        Self::Noisy,
        Self::Approximate,
        Self::Solid,
        Self::Bodies,
        Self::Mended,
    ];

    /// The stable code SolidCraft sees (`revmesh.<kind>`).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Smoothed => "revmesh.smoothed",
            Self::Deviation => "revmesh.deviation",
            Self::Unrecognized => "revmesh.unrecognized",
            Self::Slanted => "revmesh.slanted",
            Self::Aligned => "revmesh.aligned",
            Self::Units => "revmesh.units",
            Self::SelfCheck => "revmesh.selfcheck",
            Self::TooLarge => "revmesh.too_large",
            Self::Simplified => "revmesh.simplified",
            Self::UpdateAvailable => "revmesh.update_available",
            Self::Partial => "revmesh.partial",
            Self::Noisy => "revmesh.noisy",
            Self::Approximate => "revmesh.approximate",
            Self::Solid => "revmesh.solid",
            Self::Bodies => "revmesh.bodies",
            Self::Mended => "revmesh.mended",
        }
    }

    /// How bad this kind of loss is: `Degraded` where the mesh is kept (all of it, or the openings
    /// of a partly recognised part), else `Info`.
    #[must_use]
    pub fn severity(self) -> Severity {
        match self {
            Self::Unrecognized | Self::SelfCheck | Self::TooLarge | Self::Partial | Self::Approximate => Severity::Degraded,
            Self::Smoothed
            | Self::Deviation
            | Self::Units
            | Self::Simplified
            | Self::UpdateAvailable
            | Self::Slanted
            | Self::Aligned
            | Self::Noisy
            | Self::Solid
            | Self::Bodies
            | Self::Mended => Severity::Info,
        }
    }

    /// The catalog prefix of its texts (`<prefix>.title`, `<prefix>.message`).
    fn catalog(self) -> &'static str {
        match self {
            Self::Smoothed => "report.smoothed",
            Self::Deviation => "report.deviation",
            Self::Unrecognized => "report.unrecognized",
            Self::Slanted => "report.slanted",
            Self::Aligned => "report.aligned",
            Self::Units => "report.units",
            Self::SelfCheck => "report.selfcheck",
            Self::TooLarge => "report.too_large",
            Self::Simplified => "report.simplified",
            Self::UpdateAvailable => "report.update",
            Self::Partial => "report.partial",
            Self::Noisy => "report.noisy",
            Self::Approximate => "report.approximate",
            Self::Solid => "report.solid",
            Self::Bodies => "report.bodies",
            Self::Mended => "report.mended",
        }
    }
}

impl LossItem {
    /// An item of `kind` about `subject`, its title and message in `locale`'s words, the
    /// message's `{name}` placeholders filled from `args`.
    #[must_use]
    pub fn new(kind: LossKind, subject: impl Into<String>, locale: Locale, args: &[(&str, &dyn Display)]) -> Self {
        let prefix = kind.catalog();
        Self {
            severity: kind.severity(),
            title: locale.text(&format!("{prefix}.title")).to_owned(),
            subject: subject.into(),
            message: locale.format(&format!("{prefix}.message"), args),
            code: kind.code(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loss_kind_has_its_catalog_texts() {
        for kind in LossKind::ALL {
            for locale in Locale::ALL {
                let item = LossItem::new(kind, "part", locale, &[]);
                // A missing message falls back to its id, so an id back means it is missing.
                assert!(!item.title.starts_with("report."), "{kind:?}: no title in {}", locale.code());
                assert!(!item.message.starts_with("report."), "{kind:?}: no message in {}", locale.code());
                assert!(item.code.starts_with("revmesh."), "{kind:?}");
            }
        }
        let item = LossItem::new(LossKind::TooLarge, "Body", Locale::En, &[("triangles", &5), ("max", &3)]);
        assert_eq!((item.severity, item.code, item.subject.as_str()), (Severity::Degraded, "revmesh.too_large", "Body"));
        assert!(item.message.contains('5') && item.message.contains('3'), "{}", item.message);
    }

    #[test]
    fn report_serialises_to_the_interface_json() {
        let mut report = LossReport::new("imported as a mesh body");
        report.push(LossItem {
            severity: Severity::Degraded,
            title: "The outline was kept as a mesh".into(),
            subject: "the outline".into(),
            message: "no single radius fits every corner".into(),
            code: "outline_fillet",
        });
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
        assert_eq!(json["summary"], "imported as a mesh body");
        assert_eq!(json["items"].as_array().expect("items").len(), 1);
        assert_eq!(json["items"][0]["severity"], "degraded");
        assert_eq!(json["items"][0]["title"], "The outline was kept as a mesh");
        assert_eq!(json["items"][0]["code"], "outline_fillet");
    }

    #[test]
    fn an_empty_report_carries_nothing_lost() {
        let report = LossReport::default();
        assert_eq!(report, LossReport::new(""));
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
        assert_eq!(json["items"], serde_json::json!([]));
        assert_eq!(serde_json::to_string(&Severity::Info).expect("serialises"), "\"info\"");
    }

    #[test]
    fn the_details_are_versioned_and_round_trip() {
        let mut report = LossReport::new("recognised");
        report.details.metrics.volume_error = Some(0.0042);
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
        assert_eq!(json["details"]["schema"], REPORT_SCHEMA);
        assert_eq!(json["details"]["metrics"]["volume_error"], 0.0042);
        // An unmeasured metric is an explicit null, not a missing key.
        assert!(json["details"]["metrics"].get("surface_deviation_mm").is_some());
        assert_eq!(json["details"]["metrics"]["surface_deviation_mm"], serde_json::Value::Null);
        // Probes that did not run are an explicit null, not a missing key.
        assert_eq!(json["details"]["probes"], serde_json::Value::Null);
        // An outcome that was not classified is an explicit null, not a missing key.
        assert_eq!(json["details"]["outcome"], serde_json::Value::Null);
        let back: ReportDetails = serde_json::from_str(&json["details"].to_string()).expect("details parse back");
        assert_eq!(back, report.details);
        assert_eq!(back.schema, REPORT_SCHEMA);
    }

    #[test]
    fn a_classified_outcome_round_trips_through_the_details() {
        use crate::outcome::{Attempt, HostRebuild, Outcome, OutcomeEvidence};
        let mut report = LossReport::new("recognised");
        report.details.outcome = Some(Outcome::new(
            Attempt::Full,
            &OutcomeEvidence {
                host_rebuild: Some(HostRebuild::Rebuilt),
                whole_model_gates: Some(true),
                parameter_edits: Some(true),
                ..OutcomeEvidence::default()
            },
        ));
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).expect("valid JSON");
        assert_eq!(json["details"]["outcome"]["class"], "full_parametric");
        assert_eq!(json["details"]["outcome"]["schema"], crate::outcome::OUTCOME_SCHEMA);
        let back: ReportDetails = serde_json::from_str(&json["details"].to_string()).expect("details parse back");
        assert_eq!(back, report.details);
        assert_eq!(back.outcome.expect("an outcome").class.counting(), "full");
    }

    #[test]
    fn the_loss_codes_are_stable() {
        // A code is the machine-readable contract with SolidCraft and scripts: changing one must
        // fail this test, never slip through.
        let codes: Vec<&str> = LossKind::ALL.iter().map(|kind| kind.code()).collect();
        assert_eq!(
            codes,
            [
                "revmesh.smoothed",
                "revmesh.deviation",
                "revmesh.unrecognized",
                "revmesh.slanted",
                "revmesh.aligned",
                "revmesh.units",
                "revmesh.selfcheck",
                "revmesh.too_large",
                "revmesh.simplified",
                "revmesh.update_available",
                "revmesh.partial",
                "revmesh.noisy",
                "revmesh.approximate",
                "revmesh.solid",
                "revmesh.bodies",
                "revmesh.mended",
            ]
        );
    }
}
