//! # revmesh-convert
//!
//! The command side of revmesh (issue #70): a WebAssembly component in the `command-plugin`
//! world of `craft:plugin@0.2.0` (vendored in `crates/revmesh-plugin/wit/plugin.wit`, from
//! SolidCraft 0.52.0 — shared with the importer crate, so the two never drift apart). One entry,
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
//! The plan of what to write is computed in [`revmesh_core::convert`], natively tested; this
//! crate only moves JSON between SolidCraft and the core. The host hands a plugin a body's mesh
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

wit_bindgen::generate!({ path: "../revmesh-plugin/wit", world: "command-plugin" });

use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use craft::plugin::{commands, control, log};
use exports::craft::plugin::entry::Guest;
use revmesh_core::convert::{self, ExistingDoc};
use revmesh_core::import::{self, ImportOptions};
use revmesh_core::mesh::Mesh;
use revmesh_core::{Locale, import_mesh};
use serde_json::{Value, json};

struct Convert;

impl Guest for Convert {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        if entry != "convert" {
            return Err(PluginError::Unsupported(format!("no entry `{entry}`")));
        }
        let locale = built_locale();
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        let body = selected_body(&params, locale)?;
        control::progress(0.05, locale.text("progress.converting"));
        // The open document's state: highest feature id and the parameter names (the new
        // features number past the existing ones; a clashing parameter refuses the conversion).
        let inspect = run("document.inspect", &json!({"timeline": true, "bodies": "names"}))?;
        let max_feature_id = inspect
            .pointer("/timeline")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(|r| r["id"].as_u64()).max().unwrap_or(0))
            .unwrap_or(0) as u32;
        let param_names: Vec<String> = inspect
            .pointer("/params")
            .and_then(Value::as_array)
            .map(|ps| ps.iter().filter_map(|p| p["name"].as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        // The feature that created the mesh body (the first in its list); it is deleted once the
        // parametric history is in, which also frees the body's name for the rebuilt body. When
        // that feature also builds other bodies (one mesh_import, several meshes), deleting it
        // would remove them too, so the conversion is refused in plan_convert.
        let all_bodies = run("model.body_features", &json!({}))?;
        let bodies = all_bodies.pointer("/bodies").and_then(Value::as_array);
        let own = bodies.and_then(|bs| bs.iter().find(|b| b["body"].as_str() == Some(body.as_str())));
        let import_feature = own
            .and_then(|b| b.pointer("/features/0/id"))
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid("body", locale.text("convert.body.required")))?;
        let import_feature_shared = bodies.is_some_and(|bs| {
            bs.iter().any(|b| {
                b["body"].as_str() != Some(body.as_str())
                    && b.pointer("/features")
                        .and_then(Value::as_array)
                        .is_some_and(|fs| fs.iter().any(|f| f["id"].as_u64() == Some(import_feature)))
            })
        });
        control::progress(0.15, locale.text("progress.converting"));
        let reply = run("model.mesh", &json!({"body": body})).map_err(|e| mesh_read_failed(e, locale))?;
        let mesh = mesh_from_reply(&reply, &body)?;
        control::progress(0.3, locale.text("progress.recognising"));
        let options = ImportOptions { locale, ..ImportOptions::default() };
        let result = import_mesh(&mesh, &body, &options);
        if import::design_has_mesh_body(&result.design) {
            // Nothing recognised (or over the recognition ceiling): the body stays, the report
            // says why — no host call changed the design.
            log::log(log::Level::Info, &result.report.summary);
            return Ok(result.report.to_json());
        }
        let plan = convert::plan_convert(
            &result.design,
            &ExistingDoc { max_feature_id, param_names, body: body.clone(), import_feature, import_feature_shared },
        )
        .map_err(|e| PluginError::Unsupported(e.message(locale)))?;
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
        let volume = measured
            .pointer("/bodies/0/volume_mm3")
            .and_then(Value::as_f64)
            .or_else(|| measured.pointer("/total/volume_mm3").and_then(Value::as_f64));
        if let Some(volume) = volume {
            convert::volume_gate(volume, mesh.volume()).map_err(|e| PluginError::Unsupported(e.message(locale)))?;
        }
        control::progress(1.0, locale.text("progress.done"));
        Ok(result.report.to_json())
    }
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

/// Rebuilds the mesh from `model.mesh`'s reply: shared `positions` and `triangles` indices,
/// component-local millimetres.
fn mesh_from_reply(reply: &Value, body: &str) -> Result<Mesh, PluginError> {
    let positions = reply.get("positions").and_then(Value::as_array).ok_or_else(|| invalid("body", format!("no positions for {body}")))?;
    let triangles = reply.get("triangles").and_then(Value::as_array).ok_or_else(|| invalid("body", format!("no triangles for {body}")))?;
    let point = |i: u64| -> Option<[f64; 3]> {
        let p = positions.get(usize::try_from(i).ok()?)?;
        Some([p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?])
    };
    let mut out = Vec::with_capacity(triangles.len());
    for t in triangles {
        let Some(idx) = t.as_array().filter(|t| t.len() == 3) else {
            return Err(invalid("body", format!("a triangle of {body} is not three indices")));
        };
        let (Some(a), Some(b), Some(c)) = (idx[0].as_u64(), idx[1].as_u64(), idx[2].as_u64()) else {
            return Err(invalid("body", format!("a triangle of {body} is not three indices")));
        };
        let (Some(pa), Some(pb), Some(pc)) = (point(a), point(b), point(c)) else {
            return Err(invalid("body", format!("a triangle of {body} names a missing corner")));
        };
        out.push([pa, pb, pc]);
    }
    Ok(Mesh::new(out))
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
