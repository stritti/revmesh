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

use std::process::ExitCode;

use revmesh_core::{format, recognize};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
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
    let mut rows: Vec<(String, &'static str, Option<&'static str>, recognize::CombinedProgress)> = Vec::new();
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
        rows.push((name, verdict, reason, progress));
    }
    if json {
        let map: serde_json::Map<String, serde_json::Value> = rows
            .iter()
            .map(|(name, verdict, reason, progress)| {
                (
                    name.clone(),
                    serde_json::json!({ "result": verdict, "reason": reason, "stage": progress.name, "blocker": progress.blocker }),
                )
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
    for (name, verdict, reason, progress) in &rows {
        let result = match reason {
            Some(id) => format!("{verdict} (`{id}`)"),
            None => (*verdict).to_owned(),
        };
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
