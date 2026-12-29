//! # revmesh-convert
//!
//! The command side of revmesh (issue #70): a WebAssembly component in the `panel-plugin`
//! world (`command-plugin` plus a docked panel) of `craft:plugin@0.2.0` (vendored in `crates/revmesh-plugin/wit/plugin.wit`, from
//! SolidCraft 0.62.0 — shared with the importer crate, so the two never drift apart). One entry,
//! `convert`, takes a selected mesh body, reads its mesh with `model.mesh`, recognises it with
//! [`revmesh_core`] exactly as a file import does, and writes the result back into the open
//! design: the import feature is deleted (`timeline.delete`), the user parameters are added
//! (`parameters.add`), each recognised feature is appended (`timeline.add`), and the rebuilt
//! body's volume is checked against the mesh's (`inspect.measure`) — one `plugin.run`
//! transaction, one undo step, and any failure discards it whole, leaving the design as it was.
//! Replayed cuts and holes carry `participants` so sibling bodies of a multi-body design are not
//! modified, and a mesh body whose import feature also builds other bodies is refused rather
//! than deleted with them.
//!
//! The docked **Mesh bodies** panel (roadmap 8.7) offers the conversion where the mesh bodies
//! are: `mesh-bodies` (ribbon) and `refresh` (also a `design.changed` listener) list the open
//! design's mesh bodies in it, picking a row runs `select` (the body is selected in the model),
//! and its Convert button runs `convert-selected` on the selected body. Which bodies count and the
//! panel's cells are decided in [`revmesh_core::panel`]; `declarations` hands the host the panel
//! read from the archived `legacy-manifest.json`.
//!
//! The plan of what to write, the reading of every command reply (`document.inspect`,
//! `model.body_features`, `model.mesh`, `inspect.measure`) and the volume gate live in
//! [`revmesh_core::convert`], natively tested; this crate only runs the commands and moves JSON
//! between SolidCraft and the core. The host hands a plugin a body's mesh
//! up to 16,384 triangles (`model.mesh`'s transfer budget), so larger bodies are refused with
//! the host's reason and stay meshes — same policy as the importer's recognition ceiling.
//!
//! Build it for `wasm32-unknown-unknown` (SolidCraft links no WASI) and wrap the module as a
//! component; `cargo xtask dist` does both and packages it beside `revmesh`.
//!
//! On any other target the crate is empty: the bindings export symbols a native linker refuses,
//! and everything worth testing natively lives in `revmesh-core`. Lint it with
//! `cargo clippy -p revmesh-convert --target wasm32-unknown-unknown`.

#![cfg(target_arch = "wasm32")]
#![allow(unsafe_code, missing_docs, unreachable_pub, clippy::pedantic)] // generated bindings

wit_bindgen::generate!({ path: "../revmesh-plugin/wit", world: "panel-plugin" });

use craft::plugin::types::{CommandFailure, Datum, FieldFailure, PluginError, Value as UiValue};
use craft::plugin::ui::{self as host_ui, Declarations};
use craft::plugin::{commands, control, log};
use exports::craft::plugin::entry::Guest;
use exports::craft::plugin::ui_provider::{Guest as UiGuest, UiEvent};
use revmesh_core::convert::{self, ConvertError, ExistingDoc};
use revmesh_core::import::{self, ImportOptions};
use revmesh_core::panel::{self, PANEL};
use revmesh_core::{Locale, import_mesh};
use serde_json::{Value, json};

mod declarations;

struct Convert;

impl Guest for Convert {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let locale = built_locale();
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "convert" => convert_body(&selected_body(&params, locale)?, locale),
            "convert-selected" => {
                let selection = run("selection.get", &json!({"detail": false}))?;
                let body = panel::selected_body(&selection).ok_or_else(|| invalid("body", locale.text("convert.selection.none")))?;
                let report = convert_body(&body, locale)?;
                refresh_panel(locale)?;
                Ok(report)
            }
            "mesh-bodies" => {
                let count = refresh_panel(locale)?;
                host_ui::show_panel(PANEL, true)?;
                Ok(json!({"bodies": count}).to_string())
            }
            "refresh" => Ok(json!({"bodies": refresh_panel(locale)?}).to_string()),
            "select" => {
                // A picked row selects its body in the model, so a "Convert" press (or any other
                // tool) acts on it, and the user sees which body it is.
                if let Some(body) = panel::event_row(&params) {
                    run("select.set", &json!({"items": [{"type": "body", "name": body}]}))?;
                }
                Ok("{}".to_owned())
            }
            _ => Err(PluginError::Unsupported(format!("no entry `{entry}`"))),
        }
    }
}

impl UiGuest for Convert {
    fn describe() -> Declarations {
        declarations::describe(built_locale())
    }

    /// The host runs the entry a panel event names, with the event as its params; that entry does
    /// the work, so the typed copy needs nothing more.
    fn on_event(_event: UiEvent) -> Result<(), PluginError> {
        Ok(())
    }

    fn on_enter(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }

    fn on_exit(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
}

/// Lists the open design's mesh bodies in the panel (replacing what it showed) and returns how
/// many there are.
fn refresh_panel(locale: Locale) -> Result<usize, PluginError> {
    let inspect = run("document.inspect", &json!({"timeline": "summary", "bodies": true}))?;
    let bodies = panel::mesh_bodies(&inspect).map_err(|e| PluginError::Unsupported(e.message(locale)))?;
    let cells = panel::cells(&bodies, panel::PanelOptions::default(), locale)
        .into_iter()
        .map(|(path, text)| Datum { path, value: UiValue::Text(text) })
        .collect::<Vec<_>>();
    host_ui::clear_data(PANEL)?;
    host_ui::set_data(PANEL, &cells)?;
    Ok(bodies.len())
}

/// Converts the mesh body `body` in place (one transaction: any failure discards it whole) and
/// returns the loss report as JSON.
fn convert_body(body: &str, locale: Locale) -> Result<String, PluginError> {
    control::progress(0.05, locale.text("progress.converting"));
    // The open document's state: highest feature id and the parameter names (the new
    // features number past the existing ones; a clashing parameter refuses the conversion).
    let inspect = run("document.inspect", &json!({"timeline": true, "bodies": "names"}))?;
    // The feature that created the mesh body (the first in its list) is deleted once the
    // parametric history is in, which also frees the body's name for the rebuilt body. When
    // that feature also builds other bodies (one mesh_import, several meshes), deleting it
    // would remove them too, so the conversion is refused in plan_convert.
    let body_features = run("model.body_features", &json!({}))?;
    let existing = ExistingDoc::from_replies(&inspect, &body_features, body).map_err(|e| match e {
        ConvertError::BodyNotFound => invalid("body", e.message(locale)),
        other => PluginError::Unsupported(other.message(locale)),
    })?;
    control::progress(0.15, locale.text("progress.converting"));
    let reply = run("model.mesh", &json!({"body": body})).map_err(|e| mesh_read_failed(e, locale))?;
    let mesh = convert::mesh_from_model_reply(&reply).map_err(|e| invalid("body", e.message(locale)))?;
    control::progress(0.3, locale.text("progress.recognising"));
    let options = ImportOptions { locale, whole_only: true, ..ImportOptions::default() };
    let result = import_mesh(&mesh, body, &options);
    if import::design_has_mesh_body(&result.design) {
        // Nothing recognised (or over the recognition ceiling): the body stays, the report
        // says why — no host call changed the design.
        log::log(log::Level::Info, import::log_text(&result.report.summary));
        return Ok(result.report.to_json());
    }
    let plan = convert::plan_convert(&result.design, &existing).map_err(|e| PluginError::Unsupported(e.message(locale)))?;
    control::progress(0.45, locale.text("progress.writing"));
    run("timeline.delete", &json!({"features": plan.delete_features}))?;
    for p in &plan.user_params {
        run("parameters.add", &convert::command_param(p))?;
    }
    for step in &plan.steps {
        if control::cancelled() {
            return Err(PluginError::Cancelled);
        }
        let reply = run("timeline.add", &json!({"feature": step.feature, "params": step.params}))?;
        if let Some(reason) = reply.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
            let name = step.feature.get("name").and_then(Value::as_str).unwrap_or("?").to_owned();
            return Err(PluginError::CommandFailed(CommandFailure {
                command: "timeline.add".into(),
                reason: locale.format("convert.feature_failed", &[("name", &name), ("reason", &reason.to_string())]),
            }));
        }
    }
    // The volume gate the importer applies too (decided in the core, `convert::volume_gate`):
    // the rebuilt body must match the mesh's volume within 1%, else the run fails and the host
    // discards the whole transaction.
    let measured = run("inspect.measure", &json!({"bodies": [plan.new_body]}))?;
    // No volume in the reply is a refusal too (exact or nothing), never an unchecked accept.
    convert::volume_gate(convert::rebuilt_volume(&measured), mesh.volume()).map_err(|e| PluginError::Unsupported(e.message(locale)))?;
    control::progress(1.0, locale.text("progress.done"));
    Ok(result.report.to_json())
}

/// Runs one app command listed in the manifest and parses its JSON reply.
fn run(command: &str, args: &Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &serde_json::to_string(args).expect("JSON always serialises"))?;
    serde_json::from_str(&reply).map_err(|e| PluginError::Trap(format!("parsing {command}'s reply: {e}")))
}

/// The selected body's name from the entry's `body` selection field.
fn selected_body(params: &Value, locale: Locale) -> Result<String, PluginError> {
    let items = params.get("body").and_then(Value::as_array).ok_or_else(|| invalid("body", locale.text("convert.body.required")))?;
    let Some(first) = items.first() else {
        return Err(invalid("body", locale.text("convert.body.required")));
    };
    if first.get("type").and_then(Value::as_str) != Some("body") {
        return Err(invalid("body", locale.text("convert.body.not_a_body")));
    }
    first.get("name").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| invalid("body", locale.text("convert.body.required")))
}

/// A failed `model.mesh` is a deliberate refusal shown to the user, not a broken input: the body
/// may be over the host's transfer budget or not a mesh body at all.
fn mesh_read_failed(error: PluginError, locale: Locale) -> PluginError {
    match error {
        PluginError::CommandFailed(failure) => {
            PluginError::Unsupported(locale.format("convert.body_read_failed", &[("reason", &failure.reason)]))
        }
        other => other,
    }
}

/// The language this component was built for: `REVMESH_LOCALE` at compile time (`cargo xtask
/// dist` sets it per package), English when unset.
fn built_locale() -> Locale {
    option_env!("REVMESH_LOCALE").and_then(Locale::from_code).unwrap_or_default()
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

export!(Convert);
