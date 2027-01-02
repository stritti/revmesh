//! `cargo xtask <task>`: build automation that needs more than `cargo build`.
//!
//! - `component`: builds the plugin crate `revmesh-plugin` for
//!   `wasm32-unknown-unknown` and wraps the module as a component into its package folder
//!   (`plugin/revmesh/revmesh.wasm` — what `wasm-tools component new` does).
//! - `dist`: builds every package once per language and zips each (without its tests), ready for
//!   Preferences › Plugins › Install plugin…: `target/dist/<id>-<version>.zip` in English (the
//!   default) and `target/dist/<id>-<version>-<locale>.zip` for every other locale (German:
//!   `-de`). Each has `plugin.json` localized from `crates/revmesh-core/locales/<locale>.json` and
//!   a component built with `REVMESH_LOCALE=<locale>` and `REVMESH_LATEST_VERSION` (the newest
//!   published release, betas included, for the import-time update check), as SolidCraft shows a
//!   plugin's texts as
//!   its package gives them and tells the plugin nothing about the app's language.
//! - `plugin-test`: `component`, then runs `solidcraft-cli plugin test --require-cases` on each
//!   package. The CLI is taken from `$SOLIDCRAFT_CLI`, else from `PATH`, else from the default
//!   Windows install (`C:\Program Files\SolidCraft`, also found from WSL).
//! - `check`: imports every `plugin/revmesh/tests/*.{stl,obj,ply}`, and checks the rebuild against the
//!   source mesh through SolidCraft (`solidcraft-cli eval` for feature errors and volume,
//!   `run --out` to export the rebuilt part), measuring the volume error and the surface
//!   deviation with mesh2cad's gate; then pins the transaction safety on the pinned host
//!   (RM-022): a failed write leaves nothing written and one `edit.undo` restores a deleted
//!   feature. Takes the CLI as `plugin-test` does.
//! - `design-format [--from solidcraft/<N>]`: fails while revmesh writes another design format than
//!   the pinned SolidCraft saves (`plugin-test` runs this gate first); with `--from`, proves a
//!   format bump rebuilds every fixture the same (see `design_format`).
//! - `fixtures [--check]`: generates the external-reference fixture track (RM-051, roadmap
//!   12.7) into `target/reference-fixtures/` and the committed manifest
//!   `research/reference-fixtures.json` (generated, never edited); `--check` fails while the
//!   manifest is stale. `scripts/reference-bench.py` runs a tool over the track.
//! - `skills`: checks that the agent skills mirrors (`.github/skills/`, `.claude/skills/`,
//!   `.vibe/skills/`) are byte-for-byte copies of the canonical `.agents/skills/`; `skills --sync`
//!   rewrites the mirrors from it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use revmesh_core::Locale;

mod design_format;
mod fixtures;

/// One shippable package: its component crate and its package folder under `plugin/`.
struct Package {
    crate_name: &'static str,
    dir: &'static str,
}

/// The packages `cargo xtask dist` builds and `plugin-test` runs: the `revmesh` importer. The
/// `revmesh-convert` command (issue #70) is deactivated: SolidCraft converts mesh bodies natively.
const PACKAGES: &[Package] = &[Package { crate_name: "revmesh-plugin", dir: "plugin/revmesh" }];
const TARGET: &str = "wasm32-unknown-unknown";

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let root = workspace_root();
    let result = match task.as_str() {
        "component" => component(&root, Locale::En).map(|paths| paths.iter().for_each(|path| println!("component: {}", path.display()))),
        "dist" => dist(&root).map(|paths| paths.iter().for_each(|path| println!("package: {}", path.display()))),
        "plugin-test" => component(&root, Locale::En).and_then(|_| plugin_test(&root)),
        "check" => check(&root),
        "design-format" => design_format_task(&root),
        "skills" => skills(&root, std::env::args().nth(2).as_deref() == Some("--sync")),
        "fixtures" => fixtures::fixtures_task(&root, std::env::args().nth(2).as_deref() == Some("--check")),
        _ => {
            eprintln!(
                "usage: cargo xtask <component|dist|plugin-test|check|design-format [--from solidcraft/<N>]|fixtures [--check]|skills [--sync]>"
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask {task}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives in the workspace root").to_path_buf()
}

/// Builds every package's module for `locale` in one cargo build and wraps each as a component
/// in its package folder. The build gets `REVMESH_LATEST_VERSION` (the newest release, for the
/// import-time update check the plugin runs; its sandbox has no network) alongside
/// `REVMESH_LOCALE`, and `CARGO_ENCODED_RUSTFLAGS` (unit-separator delimited, so paths with
/// whitespace stay one argument) remaps the cargo home and the workspace root so no
/// build-machine path (user name, folder) lands in the component's panic locations.
fn component(root: &Path, locale: Locale) -> Result<Vec<PathBuf>, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut args: Vec<&str> = vec!["build", "--release", "--locked", "--target", TARGET];
    for package in PACKAGES {
        args.push("-p");
        args.push(package.crate_name);
    }
    let mut rustflags: Vec<String> = match std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        Ok(encoded) => encoded.split('\x1f').filter(|flag| !flag.is_empty()).map(str::to_owned).collect(),
        Err(_) => std::env::var("RUSTFLAGS").unwrap_or_default().split_whitespace().map(str::to_owned).collect(),
    };
    let cargo_home = std::env::var("CARGO_HOME").unwrap_or_else(|_| format!("{}/.cargo", std::env::var("HOME").unwrap_or_default()));
    for (path, remapped) in [(cargo_home, "/cargo"), (root.to_string_lossy().into_owned(), "/src")] {
        if !path.is_empty() {
            rustflags.push(format!("--remap-path-prefix={path}={remapped}"));
        }
    }
    let status = Command::new(cargo)
        .current_dir(root)
        .env("REVMESH_LOCALE", locale.code())
        .env("REVMESH_LATEST_VERSION", latest_release(root))
        .env("CARGO_ENCODED_RUSTFLAGS", rustflags.join("\x1f"))
        .args(&args)
        .status()
        .map_err(|e| format!("running cargo: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build --target {TARGET} failed"));
    }
    let mut components = Vec::new();
    for package in PACKAGES {
        let module_path = root.join("target").join(TARGET).join("release").join(format!("{}.wasm", package.crate_name.replace('-', "_")));
        let module = fs::read(&module_path).map_err(|e| format!("{}: {e}", module_path.display()))?;
        let component = wit_component::ComponentEncoder::default()
            .module(&module)
            .and_then(|encoder| encoder.validate(true).encode())
            .map_err(|e| format!("wrapping {} as a component: {e:#}", module_path.display()))?;
        let out = root.join(package.dir).join(module_file(root, package)?);
        fs::write(&out, component).map_err(|e| format!("{}: {e}", out.display()))?;
        components.push(out);
    }
    Ok(components)
}

/// Builds and zips every package once per locale (English last, so each package folder is left
/// holding the default component), leaving out tests and hidden files.
fn dist(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut zips = Vec::new();
    for locale in Locale::ALL.into_iter().rev() {
        component(root, locale)?;
        for package in PACKAGES {
            zips.push(zip_package(root, package, locale)?);
        }
    }
    zips.reverse();
    Ok(zips)
}

/// Zips the package's `plugin.json`, localized to `locale`, its component and its images (the
/// files under `icons/` that the manifest's `x-solidcraft-icon` annotations name, shown in
/// SolidCraft's Plugins menu), leaving out tests and hidden files.
fn zip_package(root: &Path, package: &Package, locale: Locale) -> Result<PathBuf, String> {
    let mut manifest = manifest(root, package)?;
    let id = manifest["id"].as_str().ok_or("plugin.json has no id")?.to_owned();
    let version = manifest["version"].as_str().ok_or("plugin.json has no version")?.to_owned();
    let module = module_file(root, package)?;
    revmesh_core::i18n::localize_manifest(&mut manifest, locale);
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(|e| format!("plugin.json: {e}"))?;
    let dist = root.join("target").join("dist");
    fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    let suffix = if locale == Locale::En { String::new() } else { format!("-{}", locale.code()) };
    let out = dist.join(format!("{id}-{version}{suffix}.zip"));
    let file = fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let component = fs::read(root.join(package.dir).join(&module)).map_err(|e| format!("{module}: {e}"))?;
    let mut files: Vec<(String, Vec<u8>)> = vec![("plugin.json".to_owned(), manifest), (module, component)];
    let icons = root.join(package.dir).join("icons");
    if icons.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&icons)
            .map_err(|e| format!("{}: {e}", icons.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .collect();
        entries.sort();
        for path in entries {
            let name =
                path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| format!("{}: no file name", path.display()))?;
            let name = format!("icons/{name}");
            files.push((name.clone(), fs::read(&path).map_err(|e| format!("{name}: {e}"))?));
        }
    }
    for (name, bytes) in &files {
        zip.start_file(name, options).map_err(|e| format!("zip: {e}"))?;
        zip.write_all(bytes).map_err(|e| format!("zip: {e}"))?;
    }
    zip.finish().map_err(|e| format!("zip: {e}"))?;
    Ok(out)
}

/// Runs SolidCraft's own plugin test runner on every package folder.
fn plugin_test(root: &Path) -> Result<(), String> {
    note_update(root);
    let cli = cli_path();
    design_format::gate(&cli, &root.join("target").join("design-format"))?;
    for package in PACKAGES {
        let dir = package.dir.rsplit('/').next().unwrap_or(package.dir);
        let status = Command::new(&cli)
            .current_dir(root.join("plugin"))
            .args(["plugin", "test", "--require-cases", dir])
            .status()
            .map_err(|e| format!("running {cli} (set SOLIDCRAFT_CLI to its path): {e}"))?;
        if !status.success() {
            return Err(format!("solidcraft-cli plugin test {dir} failed"));
        }
    }
    Ok(())
}

/// `cargo xtask design-format [--from solidcraft/<N>]`: the format gate, and with `--from` the
/// rebuild equivalence of a format bump.
fn design_format_task(root: &Path) -> Result<(), String> {
    let cli = cli_path();
    let out = root.join("target").join("design-format");
    let args: Vec<String> = std::env::args().skip(2).collect();
    match args.as_slice() {
        [] => design_format::gate(&cli, &out),
        [flag, from] if flag == "--from" => {
            design_format::equivalence(root, &cli, from, &out)?;
            design_format::gate(&cli, &out)
        }
        _ => Err("usage: cargo xtask design-format [--from solidcraft/<N>]".into()),
    }
}

/// `solidcraft-cli` from `$SOLIDCRAFT_CLI`, else from `PATH`, else from SolidCraft's default
/// Windows install (seen natively or from WSL).
fn cli_path() -> String {
    std::env::var("SOLIDCRAFT_CLI").unwrap_or_else(|_| default_cli())
}

/// `solidcraft-cli` from `PATH`, else from SolidCraft's default Windows install (seen natively
/// or from WSL).
fn default_cli() -> String {
    let on_path = Command::new("solidcraft-cli").arg("--version").output().is_ok_and(|o| o.status.success());
    let installed = ["C:\\Program Files\\SolidCraft\\solidcraft-cli.exe", "/mnt/c/Program Files/SolidCraft/solidcraft-cli.exe"];
    if on_path {
        return "solidcraft-cli".into();
    }
    installed.iter().find_map(|p| Path::new(p).is_file().then(|| (*p).to_owned())).unwrap_or_else(|| "solidcraft-cli".into())
}

/// Rebuilds the design at `design_path` in SolidCraft after setting `param` to `value + 1 unit`
/// (`unit` `"mm"` or `"deg"`). `Ok(false)` when the rebuild reports a feature error.
/// Rebuilds `design_path` after changing `param` to `value + 1 unit` (roadmap 10.2, RM-024).
/// `Ok(false)` when the rebuild reports a feature error — the exit code, or a feature's `error`
/// in the reply (a dependent dimension that broke is caught here, not only by the exit code).
fn eval_after_param_change(cli: &str, param: &str, value: f64, unit: &str, design_path: &Path, script_path: &Path) -> Result<bool, String> {
    let mut changes = serde_json::Map::new();
    changes.insert(param.to_string(), serde_json::json!(format!("{} {}", value + 1.0, unit)));
    let script = serde_json::json!({ "commands": [{ "command": "parameters.change", "params": { "changes": changes } }] });
    fs::write(script_path, script.to_string()).map_err(|e| format!("{}: {e}", script_path.display()))?;
    let eval_out = script_path.with_extension("eval.json");
    let out = Command::new(cli)
        .args([
            "eval",
            &script_path.to_string_lossy(),
            "--in",
            &design_path.to_string_lossy(),
            "--json-out",
            &eval_out.to_string_lossy(),
            "--quiet",
        ])
        .output()
        .map_err(|e| format!("running {cli} eval: {e}"))?;
    if !out.status.success() {
        return Ok(false);
    }
    let reply: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&eval_out).map_err(|e| format!("{}: {e}", eval_out.display()))?)
            .map_err(|e| format!("{}: {e}", eval_out.display()))?;
    let failed = reply.get("error").and_then(|e| e.as_str()).as_ref().is_some_and(|e| !e.is_empty())
        || reply
            .get("timeline")
            .and_then(|t| t.as_array())
            .is_some_and(|features| features.iter().any(|f| f.get("error").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty())));
    Ok(!failed)
}

/// The user parameters that drive sketch sides — plain `"<n> mm"` values named `outline_*`,
/// `cutout_*`, `pocket_*`, `arc_*` or `ellipse_*` (a side's length, a cut-out's, a pocket's, an
/// arc side's diameter, an ellipse's semi-axis); if there are none, the first driving
/// extrude/box length (`base_*`/`extrude_*`).
fn driving_lengths(params: &[revmesh_core::design::Param]) -> Vec<(String, f64)> {
    let plain = |p: &revmesh_core::design::Param| -> Option<(String, f64)> {
        if p.model {
            return None;
        }
        let value: f64 = p.expr.strip_suffix(" mm")?.parse().ok()?;
        Some((p.name.clone(), value))
    };
    let sides: Vec<(String, f64)> = params
        .iter()
        .filter_map(plain)
        .filter(|(name, _)| ["outline_", "cutout_", "pocket_", "arc_", "ellipse_"].iter().any(|p| name.starts_with(p)))
        .collect();
    if !sides.is_empty() {
        return sides;
    }
    params.iter().filter_map(plain).find(|(name, _)| name.starts_with("base_") || name.starts_with("extrude_")).into_iter().collect()
}

/// The user parameters that drive sketch angles — plain `"<n> deg"` values named `outline_*`,
/// `cutout_*` or `ellipse_*` and ending in `_angle` (the longest slanted side's angle from the
/// sketch's X axis, an elliptical outline's or cut-out's major axis's angle).
fn driving_angles(params: &[revmesh_core::design::Param]) -> Vec<(String, f64)> {
    params
        .iter()
        .filter_map(|p| {
            if p.model {
                return None;
            }
            let value: f64 = p.expr.strip_suffix(" deg")?.parse().ok()?;
            if (p.name.starts_with("outline_") || p.name.starts_with("cutout_") || p.name.starts_with("ellipse_"))
                && p.name.ends_with("_angle")
            {
                Some((p.name.clone(), value))
            } else {
                None
            }
        })
        .collect()
}

/// RM-024: rebuilds the imported design after each driving parameter is bumped by 1 (mm/deg) and
/// fails when the rebuild reports a feature error — a dependent dimension or position that broke
/// under the edit (an over-constrained sketch) is caught here, not only when the user edits in
/// SolidCraft. The relationships themselves (holes and patterns anchored on the base) are pinned
/// by the native expression tests.
fn check_param_rebuilds(
    cli: &str,
    imported: &revmesh_core::ImportResult,
    name: &str,
    stem: &str,
    design_path: &Path,
    out: &Path,
) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    for (param, value, unit) in driving_lengths(&imported.design.params)
        .into_iter()
        .map(|(p, v)| (p, v, "mm"))
        .chain(driving_angles(&imported.design.params).into_iter().map(|(p, v)| (p, v, "deg")))
    {
        let script_path = out.join(format!("{stem}-change.json"));
        if !eval_after_param_change(cli, &param, value, unit, design_path, &script_path)? {
            failures.push(format!("{name}: rebuild after changing {param} reported a feature error"));
            println!("FAIL {name}: eval after changing {param} failed");
        }
    }
    Ok(failures)
}

/// RM-024: after bumping the first driving parameter by 1 (mm/deg) and rebuilding on the pinned
/// host, the edited geometry must still honour the parametric relationships — the rebuilt STL is
/// re-recognised and every hole's position and diameter is compared with the edited design's
/// resolved parameter values (`hole_<i>_y`/`hole_<i>_z`/`hole_<i>_d`). Plates without holes are
/// skipped; the relationship expressions themselves are pinned by the native expression tests.
fn check_edited_relationships(
    cli: &str,
    source: &revmesh_core::mesh::Mesh,
    imported: &revmesh_core::ImportResult,
    name: &str,
    stem: &str,
    design_path: &Path,
    out: &Path,
) -> Result<Vec<String>, String> {
    use revmesh_core::recognize::Recognition;
    let mut failures: Vec<String> = Vec::new();
    let Recognition::Plate { plate, .. } = revmesh_core::recognize::recognize(source) else { return Ok(failures) };
    if plate.holes.is_empty() {
        return Ok(failures);
    }
    // Pattern-generated holes (hole_grid_*/hole_row_*/hole_circle_* params) are pinned by the
    // native expression tests; here only the plain hole_<i>_* relationships are asserted.
    if imported
        .design
        .params
        .iter()
        .any(|p| p.name.starts_with("hole_grid_") || p.name.starts_with("hole_row_") || p.name.starts_with("hole_circle_"))
    {
        return Ok(failures);
    }
    let Some((param, value)) = driving_lengths(&imported.design.params).into_iter().next() else { return Ok(failures) };

    // Bump the driving parameter, save the edited design, rebuild and export it on the host.
    let edited_path = out.join(format!("{stem}-edited.json"));
    let mut changes = serde_json::Map::new();
    changes.insert(param.clone(), serde_json::json!(format!("{} mm", value + 1.0)));
    let script = serde_json::json!({ "commands": [{ "command": "parameters.change", "params": { "changes": changes } }] });
    let run = run_script(cli, &script, &out.join(format!("{stem}-edit.script.json")), design_path, &edited_path)?;
    if !run.status.success() {
        failures.push(format!("{name}: run after changing {param} failed: {}", String::from_utf8_lossy(&run.stderr).trim()));
        return Ok(failures);
    }
    let edited_stl = out.join(format!("{stem}-edited.stl"));
    let export = Command::new(cli)
        .args(["run", "--in", &edited_path.to_string_lossy(), "--out", &edited_stl.to_string_lossy(), "--quiet"])
        .output()
        .map_err(|e| format!("running {cli} run: {e}"))?;
    if !export.status.success() {
        failures.push(format!("{name}: exporting the edited design failed: {}", String::from_utf8_lossy(&export.stderr).trim()));
        return Ok(failures);
    }
    let edited_mesh = revmesh_core::stl::parse(&fs::read(&edited_stl).map_err(|e| format!("{}: {e}", edited_stl.display()))?)
        .map_err(|e| format!("{}: {e}", edited_stl.display()))?;
    let Recognition::Plate { plate: edited_plate, offset } = revmesh_core::recognize::recognize(&edited_mesh) else {
        failures.push(format!("{name}: the edited rebuild no longer recognises as a plate"));
        return Ok(failures);
    };
    // The design puts the plate's corner at the origin; the recognised mesh keeps the file's
    // frame, so the hole centres move into the design frame by the recognised offset.
    let to_design_frame = |x: f64, y: f64| (x + offset[0], y + offset[1]);

    // The edited design's resolved parameter values are the relationships the geometry must show.
    let edited_eval = eval_json(cli, &edited_path, &out.join(format!("{stem}-edited.eval.json")))?;
    let mut values: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for p in edited_eval["params"].as_array().map_or(&[][..], Vec::as_slice) {
        if let (Some(n), Some(v)) = (p["name"].as_str(), p["value"].as_f64()) {
            values.insert(n.to_owned(), v);
        }
    }
    let tol = 0.2;
    // Z-extruded plates name the hole centres `hole_<i>_x`/`hole_<i>_y`, plates extruded along
    // X or Y `hole_<i>_y`/`hole_<i>_z`; the diameter is `hole_<i>_d` in both.
    let expected: Vec<(f64, f64, f64)> = (1..=plate.holes.len())
        .filter_map(|i| {
            let d = values.get(&format!("hole_{i}_d")).copied()?;
            let (a, b) = match (values.get(&format!("hole_{i}_x")), values.get(&format!("hole_{i}_y"))) {
                (Some(&a), Some(&b)) => (a, b),
                _ => (values.get(&format!("hole_{i}_y")).copied()?, values.get(&format!("hole_{i}_z")).copied()?),
            };
            Some((a, b, d))
        })
        .collect();
    if expected.len() != plate.holes.len() {
        failures.push(format!("{name}: edited design has no hole_<i> position/diameter params for every hole"));
        return Ok(failures);
    }
    if edited_plate.holes.len() != expected.len() {
        failures.push(format!("{name}: edited rebuild has {} holes, expected {}", edited_plate.holes.len(), expected.len()));
        return Ok(failures);
    }
    let actual: Vec<(f64, f64, f64)> = edited_plate
        .holes
        .iter()
        .map(|h| {
            let (hx, hy) = to_design_frame(h.x, h.y);
            (hx, hy, h.d)
        })
        .collect();
    if !holes_assignable(&expected, &actual, tol) {
        failures
            .push(format!("{name}: the edited rebuild's holes do not match the design's hole_<i>_* values one-to-one after {param} +1 mm"));
    }
    if failures.is_empty() {
        println!("ok   {name}: edited rebuild after {param} +1 mm keeps all {} hole relationship(s)", expected.len());
    } else {
        for f in &failures {
            println!("FAIL {f}");
        }
    }
    Ok(failures)
}

/// Whether a rebuilt hole at `(hx, hy)` with diameter `hd` matches the expected centre `(ex, ey)`
/// and diameter `ed` within `tol`. A plate is a Z extrusion, so the hole coordinates are defined
/// in order: a transposed position (ex, ey) vs (ey, ex) must not match.
fn hole_matches(hx: f64, hy: f64, hd: f64, ex: f64, ey: f64, ed: f64, tol: f64) -> bool {
    (hx - ex).abs() <= tol && (hy - ey).abs() <= tol && (hd - ed).abs() <= tol
}

/// Whether every expected hole matches a distinct rebuilt hole (a one-to-one assignment within
/// `tol`): with equal counts, two expectations must not both match the same rebuilt hole while
/// another rebuilt hole goes unchecked.
fn holes_assignable(expected: &[(f64, f64, f64)], actual: &[(f64, f64, f64)], tol: f64) -> bool {
    fn assign(e: usize, used: &mut [bool], expected: &[(f64, f64, f64)], actual: &[(f64, f64, f64)], tol: f64) -> bool {
        if e == expected.len() {
            return true;
        }
        for a in 0..used.len() {
            if used[a] {
                continue;
            }
            let (ax, ay, ad) = actual[a];
            let (ex, ey, ed) = expected[e];
            if hole_matches(ax, ay, ad, ex, ey, ed, tol) {
                used[a] = true;
                if assign(e + 1, used, expected, actual, tol) {
                    return true;
                }
                used[a] = false;
            }
        }
        false
    }
    if expected.len() != actual.len() {
        return false;
    }
    let mut used = vec![false; actual.len()];
    assign(0, &mut used, expected, actual, tol)
}

/// Runs `solidcraft-cli run <script> --in <design> --save <out>` and returns the output.
fn run_script(
    cli: &str,
    script: &serde_json::Value,
    script_path: &Path,
    in_path: &Path,
    save: &Path,
) -> Result<std::process::Output, String> {
    fs::write(script_path, script.to_string()).map_err(|e| format!("{}: {e}", script_path.display()))?;
    Command::new(cli)
        .args(["run", &script_path.to_string_lossy(), "--in", &in_path.to_string_lossy(), "--save", &save.to_string_lossy(), "--quiet"])
        .output()
        .map_err(|e| format!("running {cli} run: {e}"))
}

/// Runs `solidcraft-cli eval <design> --json-out` and parses the reply.
fn eval_json(cli: &str, design_path: &Path, out_path: &Path) -> Result<serde_json::Value, String> {
    let eval = Command::new(cli)
        .args(["eval", &design_path.to_string_lossy(), "--json-out", &out_path.to_string_lossy(), "--quiet"])
        .output()
        .map_err(|e| format!("running {cli} eval: {e}"))?;
    if !eval.status.success() {
        return Err(format!("eval of {} failed: {}", design_path.display(), String::from_utf8_lossy(&eval.stderr).trim()));
    }
    serde_json::from_str(&fs::read_to_string(out_path).map_err(|e| format!("{}: {e}", out_path.display()))?)
        .map_err(|e| format!("{}: {e}", out_path.display()))
}

/// RM-022: pinned-host transaction-safety tests on a mesh-only fixture — a failed write leaves
/// nothing written and the input untouched (restoration), a `timeline.delete` really removes the
/// feature, and a single `edit.undo` after it restores the feature (the conversion's delete step
/// is one undo step, as the plan's atomic shape pins in core).
fn check_transaction_safety(cli: &str, tests: &Path, out: &Path) -> Result<Vec<String>, String> {
    let mut failures: Vec<String> = Vec::new();
    let mut meshes: Vec<PathBuf> = fs::read_dir(tests)
        .map_err(|e| format!("{}: {e}", tests.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| matches!(e.to_str(), Some("stl" | "obj" | "ply"))))
        .collect();
    meshes.sort();
    let mut base: Option<(String, revmesh_core::ImportResult)> = None;
    for mesh_file in &meshes {
        let name = mesh_file.file_name().map_or_else(|| "part".into(), |n| n.to_string_lossy().into_owned());
        let bytes = fs::read(mesh_file).map_err(|e| format!("{}: {e}", mesh_file.display()))?;
        let Ok(imported) = revmesh_core::import(&bytes, &name, &revmesh_core::ImportOptions::default()) else { continue };
        if imported.design.features.len() == 1
            && matches!(imported.design.features[0].kind, revmesh_core::design::FeatureKind::MeshImport { .. })
        {
            base = Some((name, imported));
            break;
        }
    }
    let Some((name, imported)) = base else {
        return Err("no mesh-only fixture found for the transaction-safety tests".into());
    };
    let base_path = out.join("txn-base.json");
    fs::write(&base_path, imported.design.to_json_pretty()).map_err(|e| format!("{}: {e}", base_path.display()))?;
    let feature = imported.design.features[0].name.clone();

    // A failed write (timeline.delete of an unknown feature) writes nothing: no --save file,
    // and the input design is untouched.
    let failed_save = out.join("txn-failed.json");
    let _ = fs::remove_file(&failed_save);
    let failed_script = out.join("txn-failed.script.json");
    let script = serde_json::json!({"commands":[{"command":"timeline.delete","params":{"features":["NoSuchFeature"]}}]});
    let run = run_script(cli, &script, &failed_script, &base_path, &failed_save)?;
    if run.status.success() || failed_save.exists() {
        failures.push(format!("{name}: a failed timeline.delete must fail the run and write nothing"));
        println!("FAIL {name}: failed write was not rolled back");
    }

    // A successful delete removes the feature…
    let deleted_save = out.join("txn-deleted.json");
    let script = serde_json::json!({"commands":[{"command":"timeline.delete","params":{"features":[feature]}}]});
    let run = run_script(cli, &script, &out.join("txn-deleted.script.json"), &base_path, &deleted_save)?;
    let base_eval = eval_json(cli, &base_path, &out.join("txn-base.eval.json"))?;
    let base_features = base_eval["timeline"].as_array().map_or(0, Vec::len);
    if run.status.success() {
        let deleted_eval = eval_json(cli, &deleted_save, &out.join("txn-deleted.eval.json"))?;
        let deleted_features = deleted_eval["timeline"].as_array().map_or(0, Vec::len);
        if deleted_features != base_features.saturating_sub(1) {
            failures.push(format!("{name}: timeline.delete left {deleted_features} of {base_features} features"));
        }
    } else {
        failures.push(format!("{name}: timeline.delete of the mesh import failed: {}", String::from_utf8_lossy(&run.stderr).trim()));
    }

    // …and one edit.undo after it restores the feature and the volume.
    let undone_save = out.join("txn-undone.json");
    let script = serde_json::json!({"commands":[
        {"command":"timeline.delete","params":{"features":[imported.design.features[0].name.clone()]}},
        {"command":"edit.undo"}
    ]});
    let run = run_script(cli, &script, &out.join("txn-undone.script.json"), &base_path, &undone_save)?;
    if run.status.success() {
        let undone_eval = eval_json(cli, &undone_save, &out.join("txn-undone.eval.json"))?;
        let undone_features = undone_eval["timeline"].as_array().map_or(0, Vec::len);
        // Both volumes must be present and finite before comparing: a missing volume would
        // fall back to NaN, whose comparison is false, silently satisfying the check.
        let base_volume = base_eval["total"]["volume_mm3"].as_f64();
        let undone_volume = undone_eval["total"]["volume_mm3"].as_f64();
        let volume_restored = match (base_volume, undone_volume) {
            (Some(b), Some(u)) if b.is_finite() && u.is_finite() => (b - u).abs() <= 1e-6 * b.abs().max(1.0),
            _ => false,
        };
        if undone_features != base_features || !volume_restored {
            failures.push(format!("{name}: one edit.undo did not restore the deleted feature ({undone_features} of {base_features}, volume {undone_volume:?} vs {base_volume:?})"));
            println!("FAIL {name}: undo left {undone_features}/{base_features} features");
        } else {
            println!(
                "ok   {name}: failed write rolled back, one edit.undo restored the deleted feature ({undone_features}/{base_features}, volume {undone_volume:.3?} mm3)"
            );
        }
    } else {
        failures.push(format!("{name}: edit.undo after timeline.delete failed: {}", String::from_utf8_lossy(&run.stderr).trim()));
        println!("FAIL {name}: edit.undo exited {}", run.status.code().unwrap_or(-1));
    }
    Ok(failures)
}

/// Checks every plugin test fixture's rebuild against the source mesh, the way mesh2cad checks
/// the scripts it writes:
///
/// 1. the STL is imported in-process ([`revmesh_core::import`]) and the design written to
///    `target/check/<name>.json`;
/// 2. `solidcraft-cli eval` rebuilds the design in SolidCraft: a feature that fails fails the
///    check, and the measured volume goes into the report;
/// 3. `solidcraft-cli run --in <design> --out <rebuilt.stl>` exports the rebuilt part;
/// 4. [`revmesh_core::check::check_rebuild`] measures the volume error and the surface deviation
///    (Hausdorff) between the source STL and the rebuilt STL, and applies mesh2cad's gate.
///
/// Fixtures that do not import (the error cases of `plugin test`) are skipped.
fn check(root: &Path) -> Result<(), String> {
    note_update(root);
    let cli = cli_path();
    let tests = root.join(PACKAGES[0].dir).join("tests");
    let out = root.join("target").join("check");
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut meshes: Vec<PathBuf> = fs::read_dir(&tests)
        .map_err(|e| format!("{}: {e}", tests.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| matches!(e.to_str(), Some("stl" | "obj" | "ply"))))
        .collect();
    meshes.sort();
    if meshes.is_empty() {
        return Err(format!("no mesh fixtures in {}", tests.display()));
    }
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0;
    for mesh_file in &meshes {
        let name = mesh_file.file_name().map_or_else(|| "part".into(), |n| n.to_string_lossy().into_owned());
        let stem = mesh_file.file_stem().map_or_else(|| "part".into(), |n| n.to_string_lossy().into_owned());
        let bytes = fs::read(mesh_file).map_err(|e| format!("{}: {e}", mesh_file.display()))?;
        let source = match revmesh_core::format::parse(&bytes, &name) {
            Ok(mesh) => mesh,
            Err(e) => {
                println!("skip {name}: not a mesh ({e})");
                continue;
            }
        };
        let Ok(mut imported) = revmesh_core::import(&bytes, &name, &revmesh_core::ImportOptions::default()) else {
            println!("skip {name}: the import itself fails (an error case of plugin test)");
            continue;
        };
        checked += 1;
        let design_path = out.join(format!("{stem}.json"));
        fs::write(&design_path, imported.design.to_json_pretty()).map_err(|e| format!("{}: {e}", design_path.display()))?;

        // Rebuild in SolidCraft: eval fails (exit 1) when a timeline feature has an error.
        let eval_path = out.join(format!("{stem}-eval.json"));
        let eval = eval_with_next_readers(&cli, &bytes, &source, &name, &design_path, &eval_path, &mut imported)?;
        if !eval.status.success() {
            failures.push(format!("{name}: solidcraft-cli eval failed: {}", String::from_utf8_lossy(&eval.stderr).trim()));
            println!("FAIL {name}: solidcraft-cli eval exited {}", eval.status.code().unwrap_or(-1));
            continue;
        }
        let eval: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&eval_path).map_err(|e| format!("{}: {e}", eval_path.display()))?)
                .map_err(|e| format!("{}: {e}", eval_path.display()))?;
        let eval_volume = eval["total"]["volume_mm3"].as_f64().unwrap_or(f64::NAN);

        failures.extend(check_param_rebuilds(&cli, &imported, &name, &stem, &design_path, &out)?);
        failures.extend(check_edited_relationships(&cli, &source, &imported, &name, &stem, &design_path, &out)?);

        // Export the rebuilt part and compare it with the source mesh.
        let rebuilt_path = out.join(format!("{stem}-rebuilt.stl"));
        let export = Command::new(&cli)
            .args(["run", "--in", &design_path.to_string_lossy(), "--out", &rebuilt_path.to_string_lossy(), "--quiet"])
            .output()
            .map_err(|e| format!("running {cli} run: {e}"))?;
        if !export.status.success() {
            failures.push(format!("{name}: solidcraft-cli run --out failed: {}", String::from_utf8_lossy(&export.stderr).trim()));
            println!("FAIL {name}: solidcraft-cli run exited {}", export.status.code().unwrap_or(-1));
            continue;
        }
        let rebuilt = revmesh_core::stl::parse(&fs::read(&rebuilt_path).map_err(|e| format!("{}: {e}", rebuilt_path.display()))?)
            .map_err(|e| format!("{}: {e}", rebuilt_path.display()))?;
        let check = revmesh_core::check::check_rebuild(&source, &rebuilt);
        if check.ok() {
            println!(
                "ok   {name}: volume error {:+.3}%, deviation {:.4} mm both ways ({:.4}/{:.4}, limit {:.3} mm), SolidCraft measured {eval_volume:.3} mm3",
                check.volume_error_pct, check.max_deviation, check.source_to_rebuilt, check.rebuilt_to_source, check.deviation_limit
            );
        } else {
            failures.push(format!(
                "{name}: volume error {:+.3}%, deviation {:.4} mm both ways ({:.4}/{:.4}) over the limit {:.3} mm",
                check.volume_error_pct, check.max_deviation, check.source_to_rebuilt, check.rebuilt_to_source, check.deviation_limit
            ));
            println!(
                "FAIL {name}: volume error {:+.3}%, deviation {:.4} mm both ways ({:.4}/{:.4}, limit {:.3} mm), SolidCraft measured {eval_volume:.3} mm3",
                check.volume_error_pct, check.max_deviation, check.source_to_rebuilt, check.rebuilt_to_source, check.deviation_limit
            );
        }
    }
    if checked == 0 {
        return Err("no fixture imported".into());
    }
    failures.extend(check_transaction_safety(&cli, &tests, &out)?);
    if failures.is_empty() {
        println!("all {checked} rebuilds within mesh2cad's gate (volume error <= 1%, deviation <= max(4 * 0.1% of the diagonal, 0.1 mm))");
        Ok(())
    } else {
        Err(format!("{} of {checked} rebuilds failed:\n  {}", failures.len(), failures.join("\n  ")))
    }
}

/// Rebuilds `design_path` with `solidcraft-cli eval` (exit 1 when a timeline feature fails). As
/// the plugin does, a design the app cannot build, or builds as another part than `source`, leaves the part
/// to the next reader, whose design is written over `design_path` and evaluated in its place.
fn eval_with_next_readers(
    cli: &str,
    bytes: &[u8],
    source: &revmesh_core::mesh::Mesh,
    name: &str,
    design_path: &Path,
    eval_path: &Path,
    imported: &mut revmesh_core::ImportResult,
) -> Result<std::process::Output, String> {
    let run_eval = || {
        Command::new(cli)
            .args(["eval", &design_path.to_string_lossy(), "--json-out", &eval_path.to_string_lossy(), "--quiet"])
            .output()
            .map_err(|e| format!("running {cli} eval (set SOLIDCRAFT_CLI to its path): {e}"))
    };
    let mut eval = run_eval()?;
    let mut options = revmesh_core::ImportOptions::default();
    for _ in 1..revmesh_core::import::MAX_STAGED_CANDIDATES {
        let why = if eval.status.success() {
            match design_off(cli, imported, &options, design_path, source)? {
                Some(off) => format!("is not the part ({off})"),
                None => break,
            }
        } else {
            "does not rebuild".into()
        };
        let Some(next) = imported.next_try(&options, eval.status.success()) else { break };
        let Ok(again) = revmesh_core::import(bytes, name, &next) else { break };
        if revmesh_core::import::design_is_mesh_body(&again.design) {
            break;
        }
        println!("note {name}: the design {why}; checked with the next one, as the plugin does");
        fs::write(design_path, again.design.to_json_pretty()).map_err(|e| format!("{}: {e}", design_path.display()))?;
        (*imported, options) = (again, next);
        eval = run_eval()?;
    }
    Ok(eval)
}

/// Why the plugin finds the design at `design_path`, which SolidCraft builds, not to be the part `source`
/// ([`revmesh_core::solid::check_design`]); `None` when it is, or the plugin cannot tell.
fn design_off(
    cli: &str,
    imported: &revmesh_core::ImportResult,
    options: &revmesh_core::ImportOptions,
    design_path: &Path,
    source: &revmesh_core::mesh::Mesh,
) -> Result<Option<String>, String> {
    if !imported.claims_the_mesh(options) {
        return Ok(None);
    }
    let body = revmesh_core::probe::first_body_name(imported.design.to_json().as_bytes());
    let mut commands = Vec::new();
    for command in ["inspect.measure", "model.faces", "model.edges"] {
        let args = revmesh_core::probe::args_for(command, body.as_deref());
        let params: serde_json::Value = serde_json::from_str(&args).map_err(|e| format!("{command}: {e}"))?;
        commands.push(serde_json::json!({ "command": command, "params": params }));
    }
    let (script, replies) = (design_path.with_extension("check.json"), design_path.with_extension("check.replies.json"));
    let _ = fs::remove_file(&replies);
    fs::write(&script, serde_json::json!({ "commands": commands }).to_string()).map_err(|e| format!("{}: {e}", script.display()))?;
    Command::new(cli)
        .arg("run")
        .arg(&script)
        .arg("--in")
        .arg(design_path)
        .args(["--results", "--quiet", "--json-out"])
        .arg(&replies)
        .output()
        .map_err(|e| format!("running {cli} run: {e}"))?;
    let text = fs::read_to_string(&replies).map_err(|e| format!("{}: {e}", replies.display()))?;
    let read: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", replies.display()))?;
    let list = read.as_array().or_else(|| read["results"].as_array()).map(Vec::as_slice);
    let Some([measure, faces, edges]) = list else {
        return Err(format!("{}: three replies expected", replies.display()));
    };
    Ok(revmesh_core::solid::check_design(source, &measure.to_string(), &faces.to_string(), &edges.to_string()).err())
}

/// Prints a note when a newer revmesh release than this tree is out. The import flows this xtask
/// drives (`plugin-test`, `check`) run the locally built component, whose sandbox cannot ask for
/// newer releases itself — here, where the network exists, the fresh check happens.
fn note_update(root: &Path) {
    let current = manifest(root, &PACKAGES[0]).ok().and_then(|m| m["version"].as_str().map(str::to_owned)).unwrap_or_default();
    let latest = latest_release(root);
    if let (Some(current), Some(latest)) = (revmesh_core::version::Version::parse(&current), revmesh_core::version::Version::parse(&latest))
        && latest > current
    {
        println!("note: revmesh {latest} is out, this tree is {current}; the imports below run with {current}");
    }
}

/// The newest published revmesh release's version, for `REVMESH_LATEST_VERSION`: the newest tag
/// among the GitHub releases — drafts excluded, pre-releases included, since revmesh releases
/// betas and `/releases/latest` skips those — when `gh` can ask for it, else the package's own
/// version, which makes the baked-in update check find nothing newer (offline or `gh`-less
/// builds still package fine).
fn latest_release(root: &Path) -> String {
    static LATEST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LATEST
        .get_or_init(|| {
            let fallback = || manifest(root, &PACKAGES[0]).ok().and_then(|m| m["version"].as_str().map(str::to_owned)).unwrap_or_default();
            let output = Command::new("gh")
                .args([
                    "api",
                    &format!("repos/{}/releases?per_page=100", repository(root)),
                    "--jq",
                    ".[] | select(.draft | not) | .tag_name",
                ])
                .output();
            output
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .and_then(|tags| {
                    tags.lines().filter_map(|tag| revmesh_core::version::Version::parse(tag.trim())).max().map(|v| v.to_string())
                })
                .unwrap_or_else(fallback)
        })
        .clone()
}

/// The `owner/repo` the workspace's `repository` in the root `Cargo.toml` names.
fn repository(root: &Path) -> String {
    let fallback = "stritti/revmesh".to_owned();
    let Ok(toml) = fs::read_to_string(root.join("Cargo.toml")) else { return fallback };
    toml.lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("repository = ")
                .and_then(|value| value.trim_matches('"').strip_prefix("https://github.com/"))
                .map(str::to_owned)
        })
        .unwrap_or(fallback)
}

fn manifest(root: &Path, package: &Package) -> Result<serde_json::Value, String> {
    let path = root.join(package.dir).join("plugin.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn module_file(root: &Path, package: &Package) -> Result<String, String> {
    manifest(root, package)?["runtime"]["module"]
        .as_str()
        .filter(|m| Path::new(m).extension().is_some_and(|e| e == "wasm") && !m.contains(['/', '\\']))
        .map(String::from)
        .ok_or_else(|| "plugin.json names no runtime.module".into())
}

/// The canonical agent skills folder, and the mirrors other agents scan (see `AGENTS.md`).
const SKILLS: &str = ".agents/skills";
const SKILL_MIRRORS: &[&str] = &[".github/skills", ".claude/skills", ".vibe/skills"];

/// Checks every skills mirror against the canonical folder, or with `sync` rewrites the mirrors
/// that drifted from it.
fn skills(root: &Path, sync: bool) -> Result<(), String> {
    let canonical = file_tree(&root.join(SKILLS))?;
    let mut drifted = Vec::new();
    for mirror in SKILL_MIRRORS {
        let dir = root.join(mirror);
        let diffs = tree_diff(&canonical, &file_tree(&dir)?);
        if diffs.is_empty() {
            continue;
        }
        if sync {
            write_tree(&dir, &canonical)?;
            println!("synced {mirror} ({} files differed)", diffs.len());
        } else {
            drifted.extend(diffs.iter().map(|d| format!("{mirror}/{d}")));
        }
    }
    if drifted.is_empty() {
        return Ok(());
    }
    Err(format!("skills mirrors differ from {SKILLS} (run `cargo xtask skills --sync`): {}", drifted.join(", ")))
}

/// Every file under `dir` by its `/`-separated path relative to `dir`, with its bytes. A missing
/// folder is an empty tree.
fn file_tree(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if path.is_dir() {
                walk(&path, &rel, out)?;
            } else {
                out.insert(rel, fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    if dir.is_dir() {
        walk(dir, "", &mut out)?;
    }
    Ok(out)
}

/// The relative paths whose content differs between `want` and `have`, missing or extra on
/// either side included, in path order.
fn tree_diff(want: &BTreeMap<String, Vec<u8>>, have: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let mut paths: Vec<&String> = want.keys().chain(have.keys()).collect();
    paths.sort();
    paths.dedup();
    paths.into_iter().filter(|p| want.get(*p) != have.get(*p)).cloned().collect()
}

/// Replaces `dir` with exactly the files of `tree`.
fn write_tree(dir: &Path, tree: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    for (rel, bytes) in tree {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
