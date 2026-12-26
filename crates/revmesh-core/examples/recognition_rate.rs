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
//!
//! `--rebuild` also measures the parametric surface share (roadmap 11.10, RM-042): `area` is the
//! part's surface in mm² and `surface_share` the share of it the written design reproduces
//! parametrically (`check::surface_share` of the rebuild; for a `"partial"` part, of the
//! parametric body alone, without the plugs cut from the mesh) — counted only where the rebuild is
//! `"ok"`, so a share never comes at the cost of fidelity, and 0 for every other part. Where the
//! opt-in RM-021 sharp core exists for a part kept as a mesh, `core_share` is the share that core
//! would reproduce (not counted: the default import does not write it; `null` where it does not
//! rebuild).
//!
//! `--off slabs,lathe,…` switches recognition mechanisms off for a leave-one-out ablation run
//! (`revmesh_core::ablation`; measurement only, the plugin has no such option). `--measure` adds
//! the non-deterministic and the slower measurements that never go into `corpus/results.json`:
//! `ms` and `peak_mib` (time and peak heap of the recognition, per part), and with `--rebuild` the
//! fidelity of the rebuild (`volume_error_pct`, `source_to_rebuilt`, `rebuilt_to_source`,
//! `limit`). `--param-edits` (with `--rebuild`) adds `param_edits` (`[ok, of]`: of the design's
//! first [`MAX_PARAM_EDITS`] plain millimetre user parameters, how many rebuild without a feature
//! error after one is raised by 1 mm, RM-024) — one SolidCraft run per parameter, so it is the
//! slowest measurement.
//! Flags go before the directory, in any order.

use std::process::{Command, ExitCode};
use std::time::Instant;

use peak_alloc::PeakAlloc;
use revmesh_core::{ImportOptions, ablation, check, format, import, import_mesh, mesh::Mesh, recognize, stl};

#[global_allocator]
static ALLOC: PeakAlloc = PeakAlloc;

/// What `--rebuild` found for one part.
#[derive(Default)]
struct Rebuilt {
    /// "ok", "failed" or "deviates"; `None` for a part kept as a mesh.
    verdict: Option<&'static str>,
    /// The counted parametric surface share (0 unless the rebuild is "ok").
    share: f64,
    /// The share the RM-021 sharp core would reproduce, for a part kept as a mesh.
    core_share: Option<f64>,
    /// The fidelity of the rebuild, when it built.
    fidelity: Option<check::RebuildCheck>,
    /// `[ok, of]` parameter edits that rebuild (`--measure`).
    param_edits: Option<[usize; 2]>,
}

/// One part: its file, the recogniser's verdict and reason, how far the combined recogniser got,
/// its surface area, what `--rebuild` found, and time (ms) and peak heap (MiB) of the recognition.
struct Row {
    name: String,
    verdict: &'static str,
    reason: Option<&'static str>,
    progress: recognize::CombinedProgress,
    area: f64,
    rebuilt: Rebuilt,
    ms: f64,
    peak_mib: f64,
}

/// Writes `design_json`, rebuilds it with `solidcraft-cli run` and reads the rebuilt mesh back;
/// `None` (after a note on stderr) when SolidCraft cannot build it.
fn run_design(cli: &str, design_json: &str, name: &str, tag: &str) -> Option<(Mesh, std::path::PathBuf)> {
    // One directory per process: ablation runs measure several configurations at once.
    let dir = std::env::temp_dir().join(format!("revmesh-corpus-rebuild-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (design, out) = (dir.join(format!("{name}{tag}.json")), dir.join(format!("{name}{tag}-rebuilt.stl")));
    let _ = std::fs::remove_file(&out);
    std::fs::write(&design, design_json).expect("design written");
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
        eprintln!("{name}{tag}: SolidCraft cannot rebuild the design: {}", String::from_utf8_lossy(&run.stderr).trim());
        return None;
    }
    let rebuilt = stl::parse(&std::fs::read(&out).expect("rebuilt STL")).unwrap_or_else(|e| panic!("{name}: rebuilt STL: {e}"));
    Some((rebuilt, design))
}

/// At most this many parameters are edited per part (`--param-edits`).
const MAX_PARAM_EDITS: usize = 4;

/// RM-024: of the design's first [`MAX_PARAM_EDITS`] plain millimetre user parameters, how many rebuild without a feature
/// error after one is raised by 1 mm (`solidcraft-cli eval` with a `parameters.change` script).
fn param_edits(cli: &str, design: &revmesh_core::design::Design, design_path: &std::path::Path) -> [usize; 2] {
    let mut ok = 0;
    let mut of = 0;
    let plain = design.params.iter().filter(|p| !p.model).filter_map(|p| Some((p, p.expr.strip_suffix(" mm")?.parse::<f64>().ok()?)));
    for (p, value) in plain.take(MAX_PARAM_EDITS) {
        of += 1;
        let script = serde_json::json!({ "commands": [{ "command": "parameters.change",
            "params": { "changes": { p.name.clone(): format!("{} mm", value + 1.0) } } }] });
        let script_path = design_path.with_extension("change.json");
        let reply_path = design_path.with_extension("change.eval.json");
        std::fs::write(&script_path, script.to_string()).expect("script written");
        let Ok(out) = Command::new(cli)
            .arg("eval")
            .arg(&script_path)
            .arg("--in")
            .arg(design_path)
            .arg("--json-out")
            .arg(&reply_path)
            .arg("--quiet")
            .output()
        else {
            continue;
        };
        let reply: serde_json::Value =
            std::fs::read_to_string(&reply_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let failed = reply.get("error").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty())
            || reply
                .get("timeline")
                .and_then(|t| t.as_array())
                .is_some_and(|features| features.iter().any(|f| f.get("error").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty())));
        if out.status.success() && !failed {
            ok += 1;
        }
    }
    [ok, of]
}

/// Imports `bytes` as the plugin does, rebuilds the design with `solidcraft-cli run` and compares
/// the rebuild with `source`; measures the surface share (see the module docs).
fn rebuild(cli: &str, bytes: &[u8], name: &str, source: &Mesh, verdict: &str, edits: bool) -> Rebuilt {
    let mut imported = import(bytes, name, &ImportOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut built = run_design(cli, &imported.design.to_json_pretty(), name, "");
    // The plugin's rebuild fallback: a design with ring blends the app cannot build is imported
    // again with them left in the mesh, and kept when that one builds.
    if built.is_none() && imported.ring_blends {
        let again = import(bytes, name, &ImportOptions { leave_ring_blends: true, ..ImportOptions::default() })
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        if !revmesh_core::import::design_is_mesh_body(&again.design)
            && let Some(found) = run_design(cli, &again.design.to_json_pretty(), name, "-no-rings")
        {
            eprintln!("{name}: rebuilt without its ring blends");
            imported = again;
            built = Some(found);
        }
    }
    let Some((rebuilt, design_path)) = built else {
        return Rebuilt { verdict: Some("failed"), ..Rebuilt::default() };
    };
    let c = check::check_rebuild(source, &rebuilt);
    let ok = c.ok();
    if !ok {
        eprintln!(
            "{name}: the rebuild deviates: volume {:+.3}%, {:.3} mm (limit {:.3} mm)",
            c.volume_error_pct, c.max_deviation, c.deviation_limit
        );
    }
    let share = if !ok {
        0.0
    } else if verdict == "partial" {
        // The parametric body alone: the plugged mesh's recognition, without the plugs.
        revmesh_core::partial::recognize_partially(source)
            .map(|p| import_mesh(&p.plugged, name, &ImportOptions::default()))
            .and_then(|parametric| run_design(cli, &parametric.design.to_json_pretty(), name, "-parametric"))
            .map_or(0.0, |(body, _)| check::surface_share(source, &body))
    } else {
        check::surface_share(source, &rebuilt)
    };
    let param_edits = (edits && ok).then(|| param_edits(cli, &imported.design, &design_path));
    Rebuilt { verdict: Some(if ok { "ok" } else { "deviates" }), share, core_share: None, fidelity: Some(c), param_edits }
}

/// The share of `source` the opt-in RM-021 sharp core reproduces, when the import with
/// `approximate` writes one and SolidCraft builds it.
fn core_share(cli: &str, bytes: &[u8], name: &str, source: &Mesh) -> Option<f64> {
    let options = ImportOptions { approximate: true, ..ImportOptions::default() };
    let imported = import(bytes, name, &options).ok()?;
    let (body, _) = run_design(cli, &imported.design.to_json_pretty(), name, "-core")?;
    Some(check::surface_share(source, &body))
}

/// `x` rounded to `digits` decimals, for the JSON report.
fn round(x: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (x * f).round() / f
}

/// The outcome contract's view of one rebuild (roadmap 12.4, RM-048): the attempt the verdict
/// stands for, decided on the host evidence the corpus measures — the actual rebuild, the
/// two-way fidelity gates, the parameter edits and the parametric surface share.
fn outcome(verdict: &str, rebuilt: &Rebuilt) -> revmesh_core::outcome::Outcome {
    use revmesh_core::outcome::{Attempt, HostRebuild, OutcomeEvidence};
    let attempt = match verdict {
        "partial" => Attempt::Hybrid,
        "approximate" => Attempt::Approximate,
        "mesh" | "slanted" => Attempt::Mesh,
        _ => Attempt::Full,
    };
    let host_rebuild = match rebuilt.verdict {
        Some("ok") => Some(HostRebuild::Rebuilt),
        Some("deviates") => Some(HostRebuild::Deviates),
        Some("failed") => Some(HostRebuild::Failed),
        _ => None,
    };
    let evidence = OutcomeEvidence {
        host_rebuild,
        whole_model_gates: rebuilt.fidelity.as_ref().map(check::RebuildCheck::ok),
        parameter_edits: rebuilt.param_edits.map(|[ok, of]| of > 0 && ok == of),
        duplicate_material: (attempt == Attempt::Hybrid).then_some(false),
        parametric_surface_share: (rebuilt.verdict == Some("ok")).then_some(rebuilt.share),
        ..OutcomeEvidence::default()
    };
    revmesh_core::outcome::Outcome::new(attempt, &evidence)
}

/// One part's JSON record (see the module docs for the keys).
fn json_row(r: &Row, rebuilt: bool, measure: bool) -> serde_json::Value {
    let mut row = serde_json::json!({ "result": r.verdict, "reason": r.reason, "stage": r.progress.name, "blocker": r.progress.blocker });
    if rebuilt {
        let outcome = outcome(r.verdict, &r.rebuilt);
        row["rebuild"] = serde_json::json!(r.rebuilt.verdict);
        row["outcome"] = serde_json::json!(outcome.class.counting());
        row["area"] = serde_json::json!(round(r.area, 1));
        row["surface_share"] = serde_json::json!(round(r.rebuilt.share, 3));
        if let Some(core) = r.rebuilt.core_share {
            row["core_share"] = serde_json::json!(round(core, 3));
        }
    }
    if measure {
        row["ms"] = serde_json::json!(round(r.ms, 1));
        row["peak_mib"] = serde_json::json!(round(r.peak_mib, 1));
        if let Some(c) = r.rebuilt.fidelity {
            row["volume_error_pct"] = serde_json::json!(round(c.volume_error_pct, 4));
            row["source_to_rebuilt"] = serde_json::json!(round(c.source_to_rebuilt, 4));
            row["rebuilt_to_source"] = serde_json::json!(round(c.rebuilt_to_source, 4));
            row["limit"] = serde_json::json!(round(c.deviation_limit, 4));
        }
    }
    if let Some(edits) = r.rebuilt.param_edits {
        row["param_edits"] = serde_json::json!(edits);
    }
    row
}

/// Measures one part (see the module docs).
fn measure_part(path: &std::path::Path, cli: Option<&str>, edits: bool) -> Row {
    let name = path.file_name().expect("file name").to_string_lossy().into_owned();
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mesh = format::parse(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
    ALLOC.reset_peak_usage();
    let base = ALLOC.current_usage_as_mb();
    let started = Instant::now();
    let (verdict, reason) = recognize::classify(&mesh);
    // Time and peak of the recognition alone, as the import runs it: the combined progress below
    // is a report aid that runs the combined recogniser even on a part the import refuses before
    // it (a non-manifold mesh), and its peak is no import's.
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let peak_mib = f64::from(ALLOC.peak_usage_as_mb() - base);
    // A part another recogniser took is recognised, whatever the combined one makes of it.
    let progress = if reason.is_none() && verdict != "slanted" {
        recognize::CombinedProgress::recognised()
    } else {
        recognize::combined_progress(&mesh)
    };
    let rebuilt = match cli {
        Some(cli) if !matches!(verdict, "mesh" | "slanted" | "approximate") => rebuild(cli, &bytes, &name, &mesh, verdict, edits),
        Some(cli) if verdict == "mesh" && recognize::classify_with(&mesh, true).0 == "approximate" => {
            Rebuilt { core_share: core_share(cli, &bytes, &name, &mesh), ..Rebuilt::default() }
        }
        _ => Rebuilt::default(),
    };
    Row { name, verdict, reason, progress, area: check::surface_area(&mesh), rebuilt, ms, peak_mib }
}

fn main() -> ExitCode {
    let mut cli: Option<String> = None;
    let mut json = false;
    let mut measure = false;
    let mut edits = false;
    let mut dir: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--rebuild" => {
                cli = Some(std::env::var("SOLIDCRAFT_CLI").expect("--rebuild needs SOLIDCRAFT_CLI, the path of solidcraft-cli"));
            }
            "--json" => json = true,
            "--measure" => measure = true,
            "--param-edits" => edits = true,
            "--off" => {
                let list = args.next().expect("--off needs a list of mechanisms");
                match ablation::parse_list(&list) {
                    Ok(off) => ablation::switch_off(&off),
                    Err(bad) => {
                        let known = ablation::Mechanism::ALL.map(ablation::Mechanism::name).join(", ");
                        eprintln!("--off: no mechanism `{bad}` (known: {known})");
                        return ExitCode::FAILURE;
                    }
                }
            }
            _ => dir = Some(arg),
        }
    }
    let dir = dir.unwrap_or_else(|| "plugin/revmesh/tests/printables".to_owned());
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
        rows.push(measure_part(path, cli.as_deref(), edits));
    }
    if json {
        let map: serde_json::Map<String, serde_json::Value> =
            rows.iter().map(|r| (r.name.clone(), json_row(r, cli.is_some(), measure))).collect();
        println!("{}", serde_json::to_string_pretty(&map).expect("serialises"));
        return ExitCode::SUCCESS;
    }
    println!("| file | result | combined stage |");
    println!("|---|---|---|");
    let mut counts: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let mut reasons: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let mut stages: std::collections::BTreeMap<usize, (&'static str, usize)> = std::collections::BTreeMap::new();
    for Row { name, verdict, reason, progress, rebuilt, .. } in &rows {
        let rebuilt = rebuilt.verdict;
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
    let parametric: usize =
        ["plate", "profile", "combined", "stack", "lathe", "search", "partial"].iter().map(|k| counts.get(k).copied().unwrap_or(0)).sum();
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
