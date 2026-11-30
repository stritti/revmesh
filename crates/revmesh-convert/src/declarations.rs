//! `ui-provider.describe`: the docked panel declared in `plugin.json` (`runtime.ui`), as the WIT
//! records the host compares with the manifest. The declarations are read from the very
//! manifest this package ships, localized the way `cargo xtask dist` localizes it, so the
//! component and its `plugin.json` cannot disagree in any language.

use crate::craft::plugin::ui::{
    ButtonSpec, Column, Declarations, DockZone, Field, FieldKind, FormSpec, Layout, Node, PanelSpec, SelectionMode, TableSpec, Widget,
};
use revmesh_core::Locale;
use revmesh_core::i18n::localize_manifest;
use serde_json::Value;

const MANIFEST: &str = include_str!("../../../plugin/revmesh-convert/plugin.json");

/// The panel declarations of the shipped manifest, in `locale`.
pub(crate) fn describe(locale: Locale) -> Declarations {
    let mut manifest: Value = serde_json::from_str(MANIFEST).expect("plugin.json is JSON");
    localize_manifest(&mut manifest, locale);
    let ui = &manifest["runtime"]["ui"];
    Declarations {
        ui_version: u32::try_from(ui["ui_version"].as_u64().unwrap_or(1)).unwrap_or(1),
        panels: list(&ui["panels"]).map(panel).collect(),
        workspaces: Vec::new(),
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn optional(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn panel(panel: &Value) -> PanelSpec {
    let layout = &panel["layout"];
    PanelSpec {
        id: text(&panel["id"]),
        title: text(&panel["title"]),
        zones: list(&panel["zones"])
            .filter_map(|zone| match zone.as_str()? {
                "left" => Some(DockZone::Left),
                "right" => Some(DockZone::Right),
                "bottom" => Some(DockZone::Bottom),
                _ => None,
            })
            .collect(),
        layout: Layout {
            root: u32::try_from(layout["root"].as_u64().unwrap_or(0)).unwrap_or(0),
            nodes: list(&layout["nodes"]).map(|node| Node { widget: widget(&node["widget"]) }).collect(),
        },
    }
}

/// The widgets this package's panel uses; any other kind would show the host's placeholder, and
/// `plugin check` refuses the mismatch with the manifest, so a new kind is added here first.
fn widget(widget: &Value) -> Widget {
    let Some((kind, spec)) = widget.as_object().and_then(|w| w.iter().next()) else {
        return Widget::EmptyState(String::new());
    };
    match kind.as_str() {
        "group" => Widget::Group(list(spec).filter_map(Value::as_u64).filter_map(|i| u32::try_from(i).ok()).collect()),
        "toolbar" => Widget::Toolbar(list(spec).map(button).collect()),
        "button" => Widget::Button(button(spec)),
        "form" => Widget::Form(FormSpec { bind: text(&spec["bind"]), fields: list(&spec["fields"]).map(field).collect() }),
        "table" => Widget::Table(TableSpec {
            bind: text(&spec["bind"]),
            row_id: text(&spec["row_id"]),
            columns: list(&spec["columns"])
                .map(|c| Column { key: text(&c["key"]), label: text(&c["label"]), unit: optional(&c["unit"]) })
                .collect(),
            select: match spec["select"].as_str() {
                Some("single") => SelectionMode::Single,
                Some("multi") => SelectionMode::Multi,
                _ => SelectionMode::None,
            },
            on_select: optional(&spec["on_select"]),
            on_edit: optional(&spec["on_edit"]),
        }),
        "text" => Widget::Text(text(spec)),
        "progress" => Widget::Progress(text(spec)),
        _ => Widget::EmptyState(text(spec)),
    }
}

fn button(spec: &Value) -> ButtonSpec {
    ButtonSpec { label: text(&spec["label"]), icon: optional(&spec["icon"]), entry: text(&spec["entry"]) }
}

fn field(spec: &Value) -> Field {
    Field {
        key: text(&spec["key"]),
        label: text(&spec["label"]),
        kind: match spec["kind"].as_str() {
            Some("number") => FieldKind::Number,
            Some("length") => FieldKind::Length,
            Some("angle") => FieldKind::Angle,
            Some("toggle") => FieldKind::Toggle,
            Some("choice") => FieldKind::Choice,
            Some("selection") => FieldKind::Selection,
            _ => FieldKind::Text,
        },
        choices: list(&spec["choices"]).map(text).collect(),
        on_change: optional(&spec["on_change"]),
    }
}
