//! `cargo xtask design-format`: keeps the design format revmesh writes
//! ([`revmesh_core::design::FORMAT`]) at the format the pinned SolidCraft saves itself.
//!
//! - The gate ([`gate`], also run first by `plugin-test`): asks `solidcraft-cli` which format it
//!   saves (an empty design saved with `exec --save`) and fails while revmesh writes another one.
//!   An older format still opens, but SolidCraft then runs its upgrade steps on every import, and
//!   those add legacy markers (`least_face_piece_order`, a hole's `mirror_outward`, …) that pin the
//!   imported history to an older build's behaviour.
//! - `--from solidcraft/<N>` ([`equivalence`]): before bumping `FORMAT`, proves the bump is only a
//!   label. Every mesh fixture (`plugin/revmesh/tests`, `examples`) is imported natively, with the
//!   default options and with `align` + `approximate`, and the design is rebuilt in SolidCraft
//!   once labelled `<N>` (upgraded by the host) and once labelled `FORMAT` (read as written): the
//!   bodies must match by name, faces, edges, volume and area.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use revmesh_core::design::FORMAT;

/// The format the SolidCraft at `cli` saves: it saves an empty design to `out` and reads its
/// `format`.
pub(crate) fn host_format(cli: &str, out: &Path) -> Result<String, String> {
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let empty = out.join("host-format.json");
    let run = Command::new(cli)
        .args(["exec", "--save", &empty.to_string_lossy(), "document.inspect", "{}"])
        .output()
        .map_err(|e| format!("running {cli} (set SOLIDCRAFT_CLI to its path): {e}"))?;
    if !run.status.success() {
        return Err(format!("{cli} exec --save failed: {}", String::from_utf8_lossy(&run.stderr).trim()));
    }
    let text = fs::read_to_string(&empty).map_err(|e| format!("{}: {e}", empty.display()))?;
    saved_format(&text).ok_or_else(|| format!("{}: no `format` in the saved design", empty.display()))
}

/// The `format` of a saved design's JSON.
pub(crate) fn saved_format(design_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(design_json).ok()?;
    v.get("format")?.as_str().map(str::to_owned)
}

/// `Ok` when revmesh writes `host`, the format the pinned SolidCraft saves; otherwise the error
/// that says how to upgrade.
pub(crate) fn compare(host: &str) -> Result<(), String> {
    if host == FORMAT {
        return Ok(());
    }
    Err(format!(
        "revmesh writes `{FORMAT}` but the pinned SolidCraft saves `{host}`: upgrade the design format \
         (prove it with `cargo xtask design-format --from {FORMAT}` after bumping FORMAT in \
         crates/revmesh-core/src/design/mod.rs to `{host}`, regenerate the golden designs, see \
         docs/design-format.md \"Upgrading the format\")"
    ))
}

/// The gate: fails while revmesh writes another format than the pinned SolidCraft saves.
pub(crate) fn gate(cli: &str, out: &Path) -> Result<(), String> {
    let host = host_format(cli, out)?;
    compare(&host)?;
    println!("design format: revmesh writes {FORMAT}, the format SolidCraft saves");
    Ok(())
}

/// One rebuilt body as the comparison sees it: name, faces, edges, volume and area (mm³, mm²).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BodySignature {
    pub(crate) name: String,
    pub(crate) faces: u64,
    pub(crate) edges: u64,
    pub(crate) volume: f64,
    pub(crate) area: f64,
}

/// The bodies of a `solidcraft-cli eval` reply, sorted by name.
pub(crate) fn signatures(eval: &serde_json::Value) -> Vec<BodySignature> {
    let mut bodies: Vec<BodySignature> = eval
        .get("bodies")
        .and_then(serde_json::Value::as_array)
        .map(|bodies| {
            bodies
                .iter()
                .map(|b| BodySignature {
                    name: b.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                    faces: b.get("faces").and_then(serde_json::Value::as_u64).unwrap_or_default(),
                    edges: b.get("edges").and_then(serde_json::Value::as_u64).unwrap_or_default(),
                    volume: b.get("volume_mm3").and_then(serde_json::Value::as_f64).unwrap_or_default(),
                    area: b.get("area_mm2").and_then(serde_json::Value::as_f64).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    bodies.sort_by(|a, b| a.name.cmp(&b.name));
    bodies
}

/// What differs between the bodies rebuilt from the old (`from`) and the new label: empty when
/// they match (volume and area to 1e-6 relative, the rest exactly).
pub(crate) fn differences(from: &[BodySignature], new: &[BodySignature]) -> Vec<String> {
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0);
    if from.len() != new.len() {
        return vec![format!("{} bodies, {} after the bump", from.len(), new.len())];
    }
    from.iter()
        .zip(new)
        .filter(|(a, b)| {
            a.name != b.name || a.faces != b.faces || a.edges != b.edges || !close(a.volume, b.volume) || !close(a.area, b.area)
        })
        .map(|(a, b)| format!("{a:?} became {b:?}"))
        .collect()
}

/// Every mesh fixture the equivalence imports: `plugin/revmesh/tests` and `examples`.
pub(crate) fn fixtures(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut meshes = Vec::new();
    for dir in [root.join("plugin/revmesh/tests"), root.join("examples")] {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            if path.extension().is_some_and(|e| matches!(e.to_str(), Some("stl" | "obj" | "ply"))) {
                meshes.push(path);
            }
        }
    }
    meshes.sort();
    Ok(meshes)
}

/// Rebuilds `design` labelled `format`: `Ok(Ok(bodies))`, `Ok(Err(eval error))` when SolidCraft
/// fails the rebuild, and `Err` when the design cannot even be written (never counted as a match).
fn rebuild(cli: &str, design: &serde_json::Value, format: &str, path: &Path) -> Result<Result<Vec<BodySignature>, String>, String> {
    let mut labelled = design.clone();
    labelled["format"] = serde_json::Value::from(format);
    fs::write(path, labelled.to_string()).map_err(|e| format!("{}: {e}", path.display()))?;
    let out = path.with_extension("eval.json");
    Ok(super::eval_json(cli, path, &out).map(|eval| signatures(&eval)))
}

/// `--from <old>`: every fixture's design rebuilds the same labelled `old` and labelled
/// [`FORMAT`].
pub(crate) fn equivalence(root: &Path, cli: &str, from: &str, out: &Path) -> Result<(), String> {
    if from == FORMAT {
        return Err(format!("--from {from} is the format revmesh writes already: name the old format"));
    }
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut failures = Vec::new();
    let (mut compared, mut failing_both) = (0, 0);
    for mesh in fixtures(root)? {
        let name = mesh.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let bytes = fs::read(&mesh).map_err(|e| format!("{}: {e}", mesh.display()))?;
        let aligned = revmesh_core::ImportOptions { align: true, approximate: true, ..revmesh_core::ImportOptions::default() };
        for (tag, options) in [("default", revmesh_core::ImportOptions::default()), ("align", aligned)] {
            let Ok(imported) = revmesh_core::import(&bytes, &name, &options) else { continue };
            let design: serde_json::Value = serde_json::from_str(&imported.design.to_json()).map_err(|e| format!("{name}: {e}"))?;
            let old = rebuild(cli, &design, from, &out.join("from.json"))?;
            let new = rebuild(cli, &design, FORMAT, &out.join("new.json"))?;
            match (old, new) {
                (Ok(old), Ok(new)) => {
                    compared += 1;
                    failures.extend(differences(&old, &new).into_iter().map(|d| format!("{name} ({tag}): {d}")));
                }
                // fails either way: not the bump's doing (plugin-test covers it), and not a match
                (Err(_), Err(_)) => failing_both += 1,
                (old, new) => failures.push(format!("{name} ({tag}): {from} {:?}, {FORMAT} {:?}", old.err(), new.err())),
            }
        }
    }
    if compared == 0 {
        return Err(format!("no fixture design rebuilt in SolidCraft ({failing_both} failed with both labels): nothing was compared"));
    }
    if failures.is_empty() {
        println!(
            "design format: {compared} fixture designs rebuild the same as {from} and as {FORMAT} ({failing_both} fail to rebuild with both labels)"
        );
        Ok(())
    } else {
        Err(format!("{} of {compared} designs rebuild differently:\n{}", failures.len(), failures.join("\n")))
    }
}
