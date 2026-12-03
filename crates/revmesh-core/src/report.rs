//! The loss report: what an import could not carry over, in the shape SolidCraft shows.

use std::fmt::Display;

use serde::Serialize;

use crate::i18n::Locale;

/// The report an importer returns to SolidCraft.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LossReport {
    /// One line on what was imported.
    pub summary: String,
    /// Each thing that was not carried over as it was.
    pub items: Vec<LossItem>,
}

impl LossReport {
    /// A report with this summary and nothing lost.
    #[must_use]
    pub fn new(summary: impl Into<String>) -> Self {
        Self { summary: summary.into(), items: Vec::new() }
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
    /// Recognised, but slanted in the file; the mesh is kept.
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
}

impl LossKind {
    /// Every kind, for the catalog tests.
    pub const ALL: [Self; 12] = [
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
        }
    }

    /// How bad this kind of loss is: `Degraded` where the mesh is kept (all of it, or the openings
    /// of a partly recognised part), else `Info`.
    #[must_use]
    pub fn severity(self) -> Severity {
        match self {
            Self::Unrecognized | Self::Slanted | Self::SelfCheck | Self::TooLarge | Self::Partial => Severity::Degraded,
            Self::Smoothed | Self::Deviation | Self::Units | Self::Simplified | Self::UpdateAvailable | Self::Aligned | Self::Noisy => {
                Severity::Info
            }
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
}
