//! The recognition rate on a corpus of real mesh files (roadmap 8.3): imports every mesh file in
//! a directory (default `plugin/revmesh/tests/printables`) the way the plugin would and prints one
//! line per file with what recognition made of it, then the totals and a breakdown of the refusal
//! reasons. Run in CI as the `recognition rate` job, so the rate is tracked as the corpus grows:
//!
//! ```sh
//! cargo run -q -p revmesh-core --example recognition_rate -- plugin/revmesh/tests/printables
//! ```
//!
//! With `--json` before the directory it prints
//! `{"<file>": {"result": …, "reason": …, "stage": …, "blocker": …}}` instead, which
//! `scripts/corpus.py results` collects into `corpus/results.json` for the docs' compatibility
//! page. `stage` is how far the combined recogniser got ("faces", "planes", "silhouettes",
//! "cuts", …, "recognised"; see `recognize::combined_progress`) and `blocker` the refusal that
//! stopped it there: a change that moves a part past a stage shows, even while the part still has
//! a blocker left.
//!
//! With `--rebuild` (before `--json`, needs `SOLIDCRAFT_CLI`) every part a recogniser took is also
//! imported as the plugin would, its design rebuilt by `solidcraft-cli run` and the rebuild
//! compared with the mesh (`check::check_rebuild`, the gate of `cargo xtask check`): `rebuild` is
//! `"ok"`, `"failed"` (SolidCraft cannot build the design — the plugin's self-check falls back to
//! the mesh body) or `"deviates"` (it builds, but off the mesh), and `null` for a part kept as a
//! mesh. Only a part whose rebuild is `"ok"` counts as recognised (`scripts/corpus.py`).

use std::process::{Command, ExitCode};

use revmesh_core::{ImportOptions, check, format, import, mesh::Mesh, recognize, stl};

/// One part: its file, the recogniser's verdict and reason, how far the combined recogniser got,
/// and SolidCraft's rebuild (with `--rebuild`).
type Row = (String, &'static str, Option<&'static str>, recognize::CombinedProgress, Option<&'static str>);

/// Imports `bytes` as the plugin does, rebuilds the design with `solidcraft-cli run` and compares
/// the rebuild with `source`: "ok", "failed" or "deviates".
fn rebuild(cli: &str, bytes: &[u8], name: &str, source: &Mesh) -> &'static str {
    let dir = std::env::temp_dir().join("revmesh-corpus-rebuild");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (design, out) = (dir.join(format!("{name}.json")), dir.join(format!("{name}-rebuilt.stl")));
    let _ = std::fs::remove_file(&out);
    let imported = import(bytes, name, &ImportOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    std::fs::write(&design, imported.design.to_json_pretty()).expect("design written");
    let run = Command::new(cli)
        .arg("run")
        .arg("--in")
        .arg(&design)
        .arg("--out")
        .arg(&out)
        .arg("--quiet")
        .output()
        .unwrap_or_else(|e| panic!("{cli}: {e}"));
    if !run.status.success() {
        eprintln!("{name}: SolidCraft cannot rebuild the design: {}", String::from_utf8_lossy(&run.stderr).trim());
        return "failed";
    }
    let rebuilt = stl::parse(&std::fs::read(&out).expect("rebuilt STL")).unwrap_or_else(|e| panic!("{name}: rebuilt STL: {e}"));
    let c = check::check_rebuild(source, &rebuilt);
    if c.ok() {
        "ok"
    } else {
        eprintln!(
            "{name}: the rebuild deviates: volume {:+.3}%, {:.3} mm (limit {:.3} mm)",
            c.volume_error_pct, c.max_deviation, c.deviation_limit
        );
        "deviates"
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let cli = if args.first().is_some_and(|a| a == "--rebuild") {
        args.remove(0);
        Some(std::env::var("SOLIDCRAFT_CLI").expect("--rebuild needs SOLIDCRAFT_CLI, the path of solidcraft-cli"))
    } else {
        None
    };
    let json = args.first().is_some_and(|a| a == "--json");
    if json {
        args.remove(0);
    }
    let dir = args.into_iter().next().unwrap_or_else(|| "plugin/revmesh/tests/printables".to_owned());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("stl" | "obj" | "ply")))
        .collect();
    files.sort();
    if files.is_empty() {
        eprintln!("{dir}: no mesh files");
        return ExitCode::FAILURE;
    }
    let mut rows: Vec<Row> = Vec::new();
    for path in &files {
        let name = path.file_name().expect("file name").to_string_lossy().into_owned();
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mesh = format::parse(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (verdict, reason) = recognize::classify(&mesh);
        // A part another recogniser took is recognised, whatever the combined one makes of it.
        let progress = if reason.is_none() && verdict != "slanted" {
            recognize::CombinedProgress::recognised()
        } else {
            recognize::combined_progress(&mesh)
        };
        let rebuilt = match &cli {
            Some(cli) if !matches!(verdict, "mesh" | "slanted" | "approximate") => Some(rebuild(cli, &bytes, &name, &mesh)),
            _ => None,
        };
        rows.push((name, verdict, reason, progress, rebuilt));
    }
    if json {
        let map: serde_json::Map<String, serde_json::Value> = rows
            .iter()
            .map(|(name, verdict, reason, progress, rebuilt)| {
                let mut row =
                    serde_json::json!({ "result": verdict, "reason": reason, "stage": progress.name, "blocker": progress.blocker });
                if cli.is_some() {
                    row["rebuild"] = serde_json::json!(rebuilt);
                }
                (name.clone(), row)
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&map).expect("serialises"));
        return ExitCode::SUCCESS;
    }
    println!("| file | result | combined stage |");
    println!("|---|---|---|");
    let mut counts: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let mut reasons: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let mut stages: std::collections::BTreeMap<usize, (&'static str, usize)> = std::collections::BTreeMap::new();
    for (name, verdict, reason, progress, rebuilt) in &rows {
        let mut result = match reason {
            Some(id) => format!("{verdict} (`{id}`)"),
            None => (*verdict).to_owned(),
        };
        if let Some(rebuilt) = rebuilt.filter(|r| *r != "ok") {
            result = format!("{result}, rebuild {rebuilt}");
        }
        let stage = match progress.blocker {
            Some(id) => format!("{}/{} {} (`{id}`)", progress.stage, progress.of, progress.name),
            None => progress.name.to_owned(),
        };
        println!("| {name} | {result} | {stage} |");
        stages.entry(progress.stage).or_insert((progress.name, 0)).1 += 1;
        *counts.entry(verdict).or_default() += 1;
        if let Some(id) = reason {
            *reasons.entry(id).or_default() += 1;
        }
    }
    let total = rows.len();
    let parametric = counts.get("plate").copied().unwrap_or(0)
        + counts.get("profile").copied().unwrap_or(0)
        + counts.get("combined").copied().unwrap_or(0)
        + counts.get("stack").copied().unwrap_or(0)
        + counts.get("lathe").copied().unwrap_or(0)
        + counts.get("partial").copied().unwrap_or(0);
    let full = parametric - counts.get("partial").copied().unwrap_or(0);
    println!();
    println!(
        "**{total} files: {full} fully recognised, {} partial, {} kept as mesh — {:.0}% parametric, {:.0}% fully**",
        counts.get("partial").copied().unwrap_or(0),
        total - parametric,
        100.0 * parametric as f64 / total as f64,
        100.0 * full as f64 / total as f64
    );
    if !reasons.is_empty() {
        let breakdown = reasons.iter().map(|(id, n)| format!("`{id}` × {n}")).collect::<Vec<_>>().join(", ");
        println!("refusal reasons (partial or mesh): {breakdown}");
    }
    let ladder = stages.values().map(|(name, n)| format!("{name} × {n}")).collect::<Vec<_>>().join(", ");
    println!("furthest combined stage: {ladder}");
    ExitCode::SUCCESS
}
