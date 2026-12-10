//! The "Mesh bodies" panel of the `revmesh-convert` package (roadmap 8.7): the open design's
//! mesh bodies in a docked table, so the conversion is offered right where a convertible body
//! is, not only behind a ribbon button whose picker accepts any body.
//!
//! A body counts as a mesh body when the feature that created it is a mesh feature
//! (`document.inspect`'s timeline type `MeshFeature`); a partly recognised import's body is
//! created by an extrusion and is left out, its plugs are consumed by the cuts. A mesh body whose
//! import feature also builds other bodies is listed, but marked as not convertible, with the
//! reason the conversion would give.
//!
//! The panel's rows go to the host as `ui.set-data` cells (`/bodies/<i>/name`, …); [`cells`]
//! builds them, and [`selected_body`] reads the body a "Convert" press acts on from
//! `selection.get`. Everything here is pure and tested natively; the plugin crate only runs the
//! commands and passes the cells on.

use std::collections::HashSet;

use serde_json::Value;

use crate::convert::ConvertError;
use crate::i18n::Locale;

/// The panel's id in `plugin/revmesh-convert/legacy-manifest.json`.
pub const PANEL: &str = "meshes";

/// `document.inspect`'s timeline type of a mesh feature (an imported mesh).
const MESH_FEATURE: &str = "MeshFeature";

/// One row of the panel: a mesh body of the open design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshBody {
    /// The body's name, as `model.mesh` and `select.set` take it.
    pub name: String,
    /// Whether the conversion can replace it: false when its import feature also builds other
    /// bodies (the conversion would delete them too).
    pub convertible: bool,
    /// What the recogniser calls the body (the profile: `plate`, `combined`, …), when a probe
    /// import recognised it (RM-023).
    pub profile: Option<String>,
    /// The refusal reason id when the body stays a mesh (`reason.combined.curved_surface`, …),
    /// so the panel says why, not only that (RM-023).
    pub reason: Option<String>,
}

/// The panel's conversion options (RM-023): both default off, so the approximate fallback
/// (RM-021) and the reorientation (`align`, roadmap 8.5) are explicit user confirmations, never
/// silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PanelOptions {
    /// Convert the graded sharp core as a partial result when exact recognition refuses.
    pub approximate: bool,
    /// Align a slanted part to the axes (explicit reorientation) instead of keeping its pose.
    pub align: bool,
}

/// The open design's mesh bodies, in `document.inspect` order, from its reply with `timeline`
/// and `bodies` (each body with the id of the `feature` that created it). `document.inspect` is
/// a read command, so the panel can refresh from a read entry (a design listener).
///
/// # Errors
///
/// [`ConvertError::BadReply`] when the reply lists no bodies at all.
pub fn mesh_bodies(inspect: &Value) -> Result<Vec<MeshBody>, ConvertError> {
    let mesh_features: HashSet<u64> = inspect
        .pointer("/timeline")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row["type"].as_str() == Some(MESH_FEATURE))
        .filter_map(|row| row["id"].as_u64())
        .collect();
    let bodies = inspect.pointer("/bodies").and_then(Value::as_array).ok_or(ConvertError::BadReply("document.inspect"))?;
    let rows = bodies
        .iter()
        .filter_map(|body| {
            let name = body["name"].as_str()?;
            let feature = body["feature"].as_u64().filter(|id| mesh_features.contains(id))?;
            let shared = bodies.iter().any(|other| other["name"].as_str() != Some(name) && other["feature"].as_u64() == Some(feature));
            Some(MeshBody { name: name.to_owned(), convertible: !shared, profile: None, reason: None })
        })
        .collect();
    Ok(rows)
}

/// The panel's data cells for `ui.set-data` (RM-023): one row per mesh body under `/bodies`
/// (`name`, `convertible`: ready, or why not, plus `profile` and `reason` when a probe import
/// knows them), the summary line in `/info/status`, and the option cells under `/options/`
/// (`approximate`, `align` — explicit confirmations, default off). Values are text; the plugin
/// clears the panel first, so rows of bodies that are gone do not linger.
#[must_use]
pub fn cells(bodies: &[MeshBody], options: PanelOptions, locale: Locale) -> Vec<(String, String)> {
    let mut cells = Vec::with_capacity(4 * bodies.len() + 3);
    let summary = match bodies.len() {
        0 => locale.text("panel.none").to_owned(),
        count => locale.format("panel.some", &[("count", &count)]),
    };
    cells.push(("/info/status".to_owned(), summary));
    for (i, body) in bodies.iter().enumerate() {
        let status = if body.convertible { "panel.ready" } else { "panel.shared" };
        cells.push((format!("/bodies/{i}/name"), body.name.clone()));
        cells.push((format!("/bodies/{i}/convertible"), locale.text(status).to_owned()));
        cells.push((format!("/bodies/{i}/profile"), body.profile.clone().unwrap_or_default()));
        cells.push((format!("/bodies/{i}/reason"), body.reason.clone().unwrap_or_default()));
    }
    cells.push(("/options/approximate".to_owned(), if options.approximate { "true" } else { "false" }.to_owned()));
    cells.push(("/options/align".to_owned(), if options.align { "true" } else { "false" }.to_owned()));
    cells
}

/// The body a "Convert" press acts on: the first whole body in a `selection.get` reply (the row
/// picked in the panel selects it, and so does a click in the viewport).
#[must_use]
pub fn selected_body(selection: &Value) -> Option<String> {
    selection.pointer("/items").and_then(Value::as_array)?.iter().find_map(|item| {
        let kind = item.get("kind").or_else(|| item.get("type")).and_then(Value::as_str);
        (kind == Some("body")).then(|| item["name"].as_str().map(str::to_owned)).flatten()
    })
}

/// The body name a panel row event carries: the table's `row` (its `row_id` is the body name).
#[must_use]
pub fn event_row(event: &Value) -> Option<String> {
    event.get("row").and_then(Value::as_str).filter(|row| !row.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_bodies_made_by_a_mesh_feature_are_listed() {
        let inspect = json!({
            "timeline": [
                {"id": 1, "type": "MeshFeature"},
                {"id": 2, "type": "ExtrudeFeature"},
                {"id": 3, "type": "MeshFeature"},
                {"id": 4, "type": "MeshConvertFeature"},
            ],
            "bodies": [
                {"feature": 1, "name": "Bracket", "visible": true},
                {"feature": 2, "name": "Plate"},
                {"feature": 3, "name": "A"},
                {"feature": 3, "name": "B"},
                {"feature": 4, "name": "Converted"},
                {"name": "No feature"},
            ],
        });
        let rows = mesh_bodies(&inspect).expect("rows");
        let listed: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.convertible)).collect();
        assert_eq!(listed, [("Bracket", true), ("A", false), ("B", false)], "solids are left out, a shared import is marked");
        assert_eq!(mesh_bodies(&json!({"timeline": []})), Err(ConvertError::BadReply("document.inspect")));
        assert_eq!(mesh_bodies(&json!({"bodies": [{"feature": 1, "name": "X"}]})).expect("rows"), [], "no timeline, no mesh feature");
    }

    #[test]
    fn the_cells_list_each_row_and_a_summary() {
        let rows = [
            MeshBody { name: "Bracket".into(), convertible: true, profile: Some("plate".into()), reason: None },
            MeshBody { name: "A".into(), convertible: false, profile: None, reason: Some("reason.combined.shared_import".into()) },
        ];
        let rows_cells = cells(&rows, PanelOptions::default(), Locale::En);
        assert_eq!(rows_cells.len(), 2 * 4 + 3);
        assert_eq!(rows_cells[0].0, "/info/status");
        assert!(rows_cells[0].1.contains('2'), "{}", rows_cells[0].1);
        assert_eq!(rows_cells[1], ("/bodies/0/name".to_owned(), "Bracket".to_owned()));
        assert_eq!(rows_cells[3], ("/bodies/0/profile".to_owned(), "plate".to_owned()));
        assert_eq!(rows_cells[4], ("/bodies/0/reason".to_owned(), String::new()));
        assert_eq!(rows_cells[5], ("/bodies/1/name".to_owned(), "A".to_owned()));
        assert_eq!(rows_cells[8], ("/bodies/1/reason".to_owned(), "reason.combined.shared_import".to_owned()));
        assert_ne!(rows_cells[2].1, rows_cells[6].1, "ready and shared read differently");
        // RM-023: the options are explicit and default off.
        assert_eq!(rows_cells[rows_cells.len() - 2], ("/options/approximate".to_owned(), "false".to_owned()));
        assert_eq!(rows_cells[rows_cells.len() - 1], ("/options/align".to_owned(), "false".to_owned()));
        let on = cells(&rows, PanelOptions { approximate: true, align: true }, Locale::En);
        assert_eq!(on[on.len() - 2].1, "true");
        assert_eq!(on[on.len() - 1].1, "true");
        let none = super::cells(&[], PanelOptions::default(), Locale::De);
        assert_eq!(none.len(), 3);
        assert_eq!(none[0].1, Locale::De.text("panel.none"));
    }

    #[test]
    fn the_selected_body_is_the_first_whole_body() {
        let selection = json!({"count": 3, "items": [
            {"kind": "face", "body": "Plate", "index": 2},
            {"kind": "body", "name": "Bracket"},
            {"kind": "body", "name": "Other"},
        ]});
        assert_eq!(selected_body(&selection).as_deref(), Some("Bracket"));
        assert_eq!(selected_body(&json!({"items": [{"type": "body", "name": "B"}]})).as_deref(), Some("B"));
        assert_eq!(selected_body(&json!({"count": 0, "items": []})), None);
        assert_eq!(selected_body(&json!([])), None);
    }

    #[test]
    fn a_row_event_names_its_body() {
        assert_eq!(
            event_row(&json!({"panel": "meshes", "event": "select", "path": "/bodies", "row": "Bracket"})).as_deref(),
            Some("Bracket")
        );
        assert_eq!(event_row(&json!({"row": null})), None);
        assert_eq!(event_row(&json!({"row": ""})), None);
    }
}
