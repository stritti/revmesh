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
//! For a part kept as a mesh (or whose rebuild fails) `--rebuild` also tries the plugin's solid
//! fallback (`revmesh_core::solid`): the candidate is evaluated by `solidcraft-cli`, judged by the
//! plugin's own check and then, as the plugin cannot, exported and compared with the mesh both
//! ways. Where both agree the part's `outcome` is `"solid"` and `solid_faces` its number of faces.
//! A solid only the plugin's check accepts is named on stderr: it is a hole in that check.
//!
//! `--off slabs,lathe,…` switches recognition mechanisms off for a leave-one-out ablation run
//! (`revmesh_core::ablation`; measurement only, the plugin has no such option). `--measure` adds
//! the non-deterministic and the slower measurements that never go into `corpus/results.json`:
//! `ms` and `peak_mib` (time and peak heap of the recognition, per part), and with `--rebuild` the
//! fidelity of the rebuild (`volume_error_pct`, `source_to_rebuilt`, `rebuilt_to_source`,
//! `limit`), and always RM-059's `exact_deviation`: `vertices`, `max` and `rms` of the source's
//! vertices against the rebuilt solids' exact faces, and `back`, the largest distance from those faces
//! back to the source (it includes how far the source's own facets cut across a curve), beside the
//! sampled distances, which stay the gate. `--measure` adds `places` for a design of one solid: where
//! the two differ by more than [`PLACE_TOLERANCE`], worst first, and which of them has the material.
//! `warnings`, where there are any, names the features SolidCraft builds with a warning.
//! `--param-edits` (with `--rebuild`) adds `param_edits` (`[ok, of]`: of the design's
//! first [`MAX_PARAM_EDITS`] plain millimetre user parameters, how many rebuild without a feature
//! error after one is raised by 1 mm, RM-024) — one SolidCraft run per parameter, so it is the
//! slowest measurement. The edges of fillets and chamfers are named first, as the plugin names them
//! before it writes the design: a point alone does not follow an edge a parameter moves.
//! Flags go before the directory, in any order.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use peak_alloc::PeakAlloc;
use revmesh_core::import::SelfCheck;
use revmesh_core::{ImportOptions, ablation, check, format, import, import_mesh, mesh::Mesh, recognize, recognize::Reader, solid, stl};

#[global_allocator]
static ALLOC: PeakAlloc = PeakAlloc;

/// The slower measurements of `--rebuild` that were asked for.
#[derive(Clone, Copy)]
struct Flags {
    /// `--param-edits`
    edits: bool,
    /// `--measure`
    measure: bool,
}

/// What `--rebuild` found for one part.
#[derive(Default)]
struct Rebuilt {
    /// "ok", "failed" or "deviates"; `None` for a part kept as a mesh.
    verdict: Option<&'static str>,
    /// The verdict of the later reader whose design took the place of the first one.
    read_as: Option<&'static str>,
    /// The counted parametric surface share (0 unless the rebuild is "ok").
    share: f64,
    /// The share the RM-021 sharp core would reproduce, for a part kept as a mesh.
    core_share: Option<f64>,
    /// The fidelity of the rebuild, when it built.
    fidelity: Option<check::RebuildCheck>,
    /// The faces of the solid the plugin falls back to, for a part that stays a mesh.
    solid_faces: Option<u64>,
    /// `[ok, of]` parameter edits that rebuild (`--measure`).
    param_edits: Option<[usize; 2]>,
    /// RM-059: the distances to the rebuilt solids' exact faces ([`exact_deviation`]), beside the
    /// sampled ones, which stay the gate. `None` when they could not be measured.
    exact: Option<serde_json::Value>,
    /// The features of the rebuilt design SolidCraft warns about ([`warned_features`]).
    warnings: Vec<String>,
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
fn run_design(cli: &str, design_json: &str, name: &str, tag: &str) -> Option<(Mesh, PathBuf)> {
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

/// Two surfaces closer than this (mm) are no place of [`exact_deviation`].
const PLACE_TOLERANCE: f64 = 0.05;

/// At most this many places are reported per part.
const MAX_PLACES: usize = 10;

/// About how many points `inspect.compare` samples per body: a second per part where its default of
/// millions takes ten, for largest distances within a few hundredths of a millimetre of it. The next
/// number is tried where the worst point found does not lie on the solid ([`back_to_source`]).
const COMPARE_POINTS: [u32; 3] = [200_000, 100_000, 50_000];

/// A point this close to a solid's surface (mm) lies on it.
const ON_SURFACE: f64 = 0.001;

/// RM-059: how far source and rebuild lie apart, measured on the rebuilt solids' exact faces and so
/// without the export tessellation's error, in mm to 0.1 µm so that the numbers are the same on every
/// machine. `vertices` measured, `max` and `rms` are the source's vertices against the faces
/// (`pointcloud.deviation`, SolidCraft 0.74.0+); `back` is the other direction ([`back_to_source`]),
/// which alone shows a face the rebuild has and the source lacks. The commands measure mesh bodies
/// only, so the source goes into the design as one (`file.insert_mesh`); with several solids each
/// vertex counts with the nearest. A failure is written to stderr and never fails the run.
fn exact_deviation(cli: &str, design_path: &Path, source: &Path, name: &str, places: bool) -> Option<serde_json::Value> {
    let (bodies, copy) = solids_and_source(cli, design_path, source)
        .map_err(|why| eprintln!("{name}: the exact deviation could not be measured: {why}"))
        .ok()?;
    let mut exact = exact_distances(cli, design_path, &bodies, &copy)
        .map_err(|why| eprintln!("{name}: the exact deviation could not be measured: {why}"))
        .ok()?;
    match back_to_source(cli, design_path, &bodies, &copy) {
        Ok((back, found)) => {
            exact["back"] = serde_json::json!(round(back, 4));
            if places {
                exact["places"] = found;
            }
        }
        Err(why) => eprintln!("{name}: the exact deviation back to the source could not be measured: {why}"),
    }
    Some(exact)
}

/// Runs `solidcraft-cli` on the design and reads the JSON it writes to `reply`.
fn cli_reply(cli: &str, design_path: &Path, args: &[&std::ffi::OsStr], reply: &Path) -> Result<serde_json::Value, String> {
    let _ = std::fs::remove_file(reply);
    let out = Command::new(cli)
        .args(args)
        .arg("--in")
        .arg(design_path)
        .arg("--quiet")
        .arg("--json-out")
        .arg(reply)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    serde_json::from_slice(&std::fs::read(reply).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// The design's features that SolidCraft builds with a warning, as sketch constraints that conflict: the
/// rebuild can be right and an edit still fail. The names are recorded, as the wording is SolidCraft's
/// and changes with its releases; the wording goes to stderr. A failure never fails the run.
fn warned_features(cli: &str, design_path: &Path, name: &str) -> Vec<String> {
    let model = match cli_reply(cli, design_path, &["eval".as_ref()], &design_path.with_extension("warnings.reply.json")) {
        Ok(model) => model,
        Err(why) => {
            eprintln!("{name}: the design's warnings could not be read: {why}");
            return vec![];
        }
    };
    let mut warned = Vec::new();
    for feature in model["timeline"].as_array().into_iter().flatten() {
        if let (Some(at), Some(warning)) = (feature["name"].as_str(), feature["warning"].as_str().filter(|w| !w.is_empty())) {
            eprintln!("{name}: SolidCraft warns about {at}: {warning}");
            warned.push(at.to_owned());
        }
    }
    warned
}

/// The names of the design's solids, and a copy of `source` to insert beside them: a mesh body is
/// called as its file, so the copy's name must be no solid's.
fn solids_and_source(cli: &str, design_path: &Path, source: &Path) -> Result<(Vec<String>, PathBuf), String> {
    let model = cli_reply(cli, design_path, &["eval".as_ref()], &design_path.with_extension("deviation.reply.json"))?;
    let bodies = model["bodies"].as_array().ok_or("no bodies in the reply")?;
    let names = bodies.iter().filter_map(|b| b["name"].as_str()).map(str::to_owned).collect();
    let extension = source.extension().ok_or("the source has no extension")?;
    let copy = design_path.with_file_name("revmesh-source").with_extension(extension);
    std::fs::copy(source, &copy).map_err(|e| e.to_string())?;
    Ok((names, copy))
}

/// Inserts the source `copy` into the design, runs `command` once per solid and returns the replies.
fn against_source(
    cli: &str,
    design_path: &Path,
    copy: &Path,
    command: &str,
    params: impl Iterator<Item = serde_json::Value>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut commands = vec![serde_json::json!({ "command": "file.insert_mesh", "params": { "path": copy } })];
    commands.extend(params.map(|p| serde_json::json!({ "command": command, "params": p })));
    let script = design_path.with_extension("deviation.json");
    std::fs::write(&script, serde_json::json!({ "commands": commands }).to_string()).map_err(|e| e.to_string())?;
    let reply = design_path.with_extension("deviation.reply.json");
    let replies = cli_reply(cli, design_path, &["run".as_ref(), script.as_os_str(), "--results".as_ref()], &reply)?;
    Ok(replies.as_array().ok_or("no results in the reply")?.iter().skip(1).cloned().collect())
}

/// The source's vertices against the solids' exact faces ([`exact_deviation`]).
fn exact_distances(cli: &str, design_path: &Path, bodies: &[String], copy: &Path) -> Result<serde_json::Value, String> {
    let params = bodies
        .iter()
        .map(|body| serde_json::json!({ "body": body, "mesh": "revmesh-source", "signed": false, "per_point": true, "worst": 0 }));
    let replies = against_source(cli, design_path, copy, "pointcloud.deviation", params)?;
    let mut nearest: Vec<Option<f64>> = Vec::new();
    for distances in replies.iter().filter_map(|r| r["distances"].as_array()) {
        nearest.resize(distances.len(), None);
        for (near, distance) in nearest.iter_mut().zip(distances) {
            *near = [*near, distance.as_f64()].into_iter().flatten().reduce(f64::min);
        }
    }
    let measured: Vec<f64> = nearest.into_iter().flatten().collect();
    if measured.is_empty() {
        return Err("no vertex was measured".to_owned());
    }
    let rms = (measured.iter().map(|d| d * d).sum::<f64>() / measured.len() as f64).sqrt();
    Ok(
        serde_json::json!({ "vertices": measured.len(), "max": round(measured.iter().copied().fold(0.0, f64::max), 4), "rms": round(rms, 4) }),
    )
}

/// The largest distance from the solids' exact faces back to the source's triangles
/// (`inspect.compare`, on exact faces since SolidCraft 0.78.0), and for a design of one solid the places
/// where the two differ: with several, the source of one solid is no fault of another.
///
/// SolidCraft 0.79.0 can sample a plane face beyond its edges, inside the solid, and report that
/// point as the worst: 2.5 mm on a part that is right. So the worst point of every solid has to lie on
/// the solid (`inspect.distance_to_body`), or fewer points are sampled.
fn back_to_source(cli: &str, design_path: &Path, bodies: &[String], copy: &Path) -> Result<(f64, serde_json::Value), String> {
    let mut back: Option<f64> = None;
    let mut places = serde_json::json!([]);
    for body in bodies {
        let mut found = Err("no sample was taken".to_owned());
        for points in COMPARE_POINTS {
            found = compare(cli, design_path, body, copy, points);
            if found.is_ok() {
                break;
            }
        }
        let (distance, of_body) = found?;
        back = Some(back.map_or(distance, |b| b.max(distance)));
        if bodies.len() == 1 {
            places = of_body;
        }
    }
    Ok((back.ok_or("no solid was measured")?, places))
}

/// One `inspect.compare` of `body` with the source: the largest distance back to the source, and the
/// places where the two differ. An error when the worst point is not on the solid.
fn compare(cli: &str, design_path: &Path, body: &str, copy: &Path, points: u32) -> Result<(f64, serde_json::Value), String> {
    let params = serde_json::json!({ "a": "revmesh-source", "b": body, "tolerance": PLACE_TOLERANCE, "max_points": points, "measure_regions": false });
    let replies = against_source(cli, design_path, copy, "inspect.compare", std::iter::once(params))?;
    let reply = replies.first().ok_or("no reply")?;
    let largest = |way: &str| reply["deviation"][way]["max_mm"].as_f64().ok_or("no distance in the reply");
    let (back, there) = (largest("b_to_a")?, largest("a_to_b")?);
    let mut regions: Vec<(f64, &serde_json::Value)> = reply["regions"]
        .as_array()
        .ok_or("no regions in the reply")?
        .iter()
        .filter_map(|r| Some((r["max_deviation_mm"].as_f64()?, r)))
        .collect();
    regions.sort_by(|a, b| b.0.total_cmp(&a.0));
    regions.truncate(MAX_PLACES);

    let mut asked = vec![&reply["deviation"]["b_to_a"]["at"]];
    asked.extend(regions.iter().map(|(_, r)| &r["at"]));
    let params = serde_json::json!({ "body": body, "points": asked });
    let replies = against_source(cli, design_path, copy, "inspect.distance_to_body", std::iter::once(params))?;
    let on: Vec<bool> = replies
        .first()
        .and_then(|r| r["results"].as_array())
        .ok_or("no distances to the solid")?
        .iter()
        .map(|r| r["distance_mm"].as_f64().is_some_and(|d| d.abs() <= ON_SURFACE))
        .collect();
    if on.len() != asked.len() {
        return Err("a distance to the solid is missing".to_owned());
    }
    if back > ON_SURFACE && !on[0] {
        return Err(format!("SolidCraft's worst point, {back:.4} mm off, does not lie on the solid"));
    }
    // A place no farther off than the source's own worst point may have been found on the source.
    let places: Vec<_> = regions
        .iter()
        .zip(&on[1..])
        .filter(|((distance, _), on)| **on || *distance <= there + ON_SURFACE)
        .map(|((distance, region), _)| {
            let at: Vec<f64> =
                region["at"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_f64).map(|x| round(x, 2)).collect();
            let material = if region["side"] == "only_in_a" { "source" } else { "rebuild" };
            serde_json::json!({ "distance": round(*distance, 4), "at": at, "material": material })
        })
        .collect();
    Ok((back, serde_json::json!(places)))
}

/// `design` with the edges its fillets and chamfers pick by points named, as the plugin writes it
/// (`revmesh_core::edge_names`), at a path of its own. `None` when there is nothing to name, the edges
/// cannot be listed, or SolidCraft cannot build the named design: the plugin keeps the points then.
fn with_named_edges(cli: &str, design: &revmesh_core::design::Design, design_path: &Path) -> Option<PathBuf> {
    let core_path = design_path.with_extension("core.json");
    let mut named = design.clone();
    let count = revmesh_core::edge_names::name_in_stages(&mut named, |core, bodies| {
        std::fs::write(&core_path, core.to_json()).expect("design written");
        let list = |body: &String| {
            let args = serde_json::json!({ "body": body }).to_string();
            let out = Command::new(cli).arg("exec").arg("--in").arg(&core_path).args(["model.edges", &args]).output().ok()?;
            out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
        };
        bodies.iter().filter_map(list).collect()
    });
    if count == 0 {
        return None;
    }
    let path = design_path.with_extension("named.json");
    std::fs::write(&path, named.to_json()).expect("design written");
    let out = Command::new(cli).arg("eval").arg("--in").arg(&path).arg("--quiet").output().ok()?;
    out.status.success().then_some(path)
}

/// RM-024: of the design's first [`MAX_PARAM_EDITS`] plain millimetre user parameters, how many rebuild without a feature
/// error after one is raised by 1 mm (`solidcraft-cli eval` with a `parameters.change` script).
fn param_edits(cli: &str, design: &revmesh_core::design::Design, design_path: &Path) -> [usize; 2] {
    let named = with_named_edges(cli, design, design_path);
    let design_path = named.as_deref().unwrap_or(design_path);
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
fn rebuild(cli: &str, bytes: &[u8], name: &str, source_path: &Path, source: &Mesh, verdict: &str, flags: Flags) -> Rebuilt {
    let mut imported = import(bytes, name, &ImportOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    // As the plugin does it: a design SolidCraft cannot build, or that is not the part, leaves the part to
    // the next reader, and the first one that passes is kept.
    let mut built = run_design(cli, &imported.design.to_json_pretty(), name, "");
    let mut off = built.as_ref().map(|(_, path)| design_off(cli, &imported.design, path, source));
    let mut next = imported.next_try(&ImportOptions::default(), built.is_some());
    let mut read_as = None;
    if let Some(Some(why)) = &off {
        eprintln!("{name}: read by {:?}: {why}", imported.read_by);
    }
    for k in 1..import::MAX_STAGED_CANDIDATES {
        if off == Some(None) {
            break;
        }
        let Some(options) = next.take() else { break };
        let again = import(bytes, name, &options).unwrap_or_else(|e| panic!("{name}: {e}"));
        if import::design_is_mesh_body(&again.design) {
            break;
        }
        let tag = format!("-try{k}");
        let found = run_design(cli, &again.design.to_json_pretty(), name, &tag);
        next = again.next_try(&options, found.is_some());
        let Some(found) = found else { continue };
        let wrong = design_off(cli, &again.design, &found.1, source);
        eprintln!("{name}{tag}: read by {:?}: {}", again.read_by, wrong.as_deref().unwrap_or("fits"));
        if wrong.is_none() {
            read_as = match again.read_by.map(|place| place.reader) {
                _ if import::design_has_mesh_body(&again.design) => Some("partial"),
                Some(Reader::Lathe) => Some("lathe"),
                Some(Reader::Stack | Reader::LayerWalls | Reader::LayerCuts | Reader::LayerRims) => Some("stack"),
                Some(Reader::Bevelled | Reader::Combined | Reader::Blended | Reader::BlendedRimsLeft | Reader::BlendedRingsLeft) => {
                    Some("combined")
                }
                _ => None,
            };
            (imported, built, off) = (again, Some(found), Some(None));
        }
    }
    let verdict = read_as.unwrap_or(verdict);
    let Some((rebuilt, design_path)) = built else {
        return Rebuilt { verdict: Some("failed"), ..Rebuilt::default() };
    };
    let c = check::check_rebuild(source, &rebuilt);
    // The plugin keeps the mesh when its own check says the design is not the part.
    let ok = match &off {
        Some(Some(why)) => {
            eprintln!("{name}: the design is not the part: {why}");
            false
        }
        _ => c.ok(),
    };
    if ok != c.ok() {
        eprintln!("{name}: DESIGN CHECK MISS: refused, but the rebuild is within {:.3} mm", c.max_deviation);
    } else if !ok && off == Some(None) {
        eprintln!("{name}: DESIGN CHECK MISS: accepted");
    }
    if !c.ok() {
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
    let param_edits = (flags.edits && ok).then(|| param_edits(cli, &imported.design, &design_path));
    // RM-059: beside the sampled distances, for a design that is solids alone.
    let exact = if import::design_has_mesh_body(&imported.design) {
        None
    } else {
        exact_deviation(cli, &design_path, source_path, name, flags.measure)
    };
    let warnings = warned_features(cli, &design_path, name);
    Rebuilt {
        verdict: Some(match &off {
            Some(Some(_)) => "failed",
            _ if ok => "ok",
            _ => "deviates",
        }),
        read_as,
        share,
        core_share: None,
        solid_faces: None,
        fidelity: Some(c),
        param_edits,
        exact,
        warnings,
    }
}

/// Why the plugin finds the design at `path`, which SolidCraft built, not to be the part `source`; `None`
/// when it is, or the plugin cannot tell.
fn design_off(cli: &str, design: &revmesh_core::design::Design, path: &Path, source: &Mesh) -> Option<String> {
    if import::design_has_mesh_body(design) {
        return None;
    }
    let body = revmesh_core::probe::first_body_name(design.to_json().as_bytes());
    let commands = ["inspect.measure", "model.faces", "model.edges"].map(|c| {
        let args = revmesh_core::probe::args_for(c, body.as_deref());
        serde_json::json!({ "command": c, "params": serde_json::from_str::<serde_json::Value>(&args).expect("arguments") })
    });
    let (script, replies) = (path.with_extension("check.json"), path.with_extension("check.replies.json"));
    let _ = std::fs::remove_file(&replies);
    std::fs::write(&script, serde_json::json!({ "commands": commands }).to_string()).expect("script written");
    Command::new(cli)
        .arg("run")
        .arg(&script)
        .arg("--in")
        .arg(path)
        .args(["--results", "--quiet", "--json-out"])
        .arg(&replies)
        .output()
        .unwrap_or_else(|e| panic!("{cli}: {e}"));
    let read: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&replies).ok()?).ok()?;
    let [measure, faces, edges] = read.as_array().or_else(|| read["results"].as_array())?.as_slice() else { return None };
    // The app's limit on one reply in the plugin's sandbox: a call over it fails there.
    if [measure, faces, edges].iter().any(|r| r.to_string().len() > 1 << 20) {
        return None;
    }
    solid::check_design(source, &measure.to_string(), &faces.to_string(), &edges.to_string()).err()
}

/// The share of `source` the opt-in RM-021 sharp core reproduces, when the import with
/// `approximate` writes one and SolidCraft builds it.
fn core_share(cli: &str, bytes: &[u8], name: &str, source: &Mesh) -> Option<f64> {
    let options = ImportOptions { approximate: true, ..ImportOptions::default() };
    let imported = import(bytes, name, &options).ok()?;
    let (body, _) = run_design(cli, &imported.design.to_json_pretty(), name, "-core")?;
    Some(check::surface_share(source, &body))
}

/// The number of faces of the solid the plugin falls back to for a part kept as a mesh, when its
/// check accepts one and the exported solid also passes the two-way rebuild check.
fn solid_faces(cli: &str, path: &Path) -> Option<u64> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let bytes = std::fs::read(path).ok()?;
    let mesh = format::parse(&bytes, &name).ok()?;
    let options = ImportOptions::default();
    let mut result = import(&bytes, &name, &options).ok()?;
    if !import::design_is_mesh_body(&result.design) {
        // The caller found that SolidCraft cannot rebuild it: the plugin's mesh fallback.
        result = import::apply_self_check(result, &mesh, &name, &options, None, &SelfCheck::Failed("rebuild failed".into()));
    }
    let candidate = solid::candidate(&result, &mesh)?;
    let dir = std::env::temp_dir().join(format!("revmesh-corpus-solid-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = |end: &str| dir.join(format!("{name}{end}"));
    std::fs::write(file(".json"), candidate.design.to_json()).expect("design written");
    let commands: Vec<_> = candidate
        .commands()
        .into_iter()
        .map(|(c, args)| {
            let args: serde_json::Value = serde_json::from_str(&args).expect("arguments");
            serde_json::json!({ "command": c, "params": args })
        })
        .collect();
    std::fs::write(file(".script.json"), serde_json::json!({ "commands": commands }).to_string()).expect("script written");
    let run = |args: &[&std::ffi::OsStr]| Command::new(cli).arg("run").args(args).output().unwrap_or_else(|e| panic!("{cli}: {e}"));
    let (design, script, replies) = (file(".json"), file(".script.json"), file(".replies.json"));
    let out = run(&[
        script.as_os_str(),
        "--in".as_ref(),
        design.as_os_str(),
        "--results".as_ref(),
        "--allow-errors".as_ref(),
        "--json-out".as_ref(),
        replies.as_os_str(),
    ]);
    let read = std::fs::read_to_string(&replies).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let Some(replies) = read.as_ref().and_then(|v| v.as_array().or_else(|| v["results"].as_array())) else {
        eprintln!("{name}: no solid: {}", String::from_utf8_lossy(&out.stderr).trim());
        return None;
    };
    let replies: Vec<String> = replies.iter().map(ToString::to_string).collect();
    // The app's limit on one reply in the plugin's sandbox: a call over it fails there.
    if replies.iter().any(|r| r.len() > 1 << 20) {
        eprintln!("{name}: no solid: a reply is over the sandbox's limit");
        return None;
    }
    let found = match solid::check(&candidate, &replies) {
        Ok(found) => found,
        Err(reason) => {
            eprintln!("{name}: no solid: {reason}");
            return None;
        }
    };
    let stl_path = file(".stl");
    let out = run(&["--in".as_ref(), design.as_os_str(), "--out".as_ref(), stl_path.as_os_str(), "--quiet".as_ref()]);
    if !out.status.success() {
        eprintln!("{name}: SOLID CHECK MISS: accepted, but it cannot be exported: {}", String::from_utf8_lossy(&out.stderr).trim());
        return None;
    }
    let c = check::check_rebuild(&mesh, &stl::parse(&std::fs::read(&stl_path).ok()?).ok()?);
    if !c.ok() {
        eprintln!(
            "{name}: SOLID CHECK MISS: accepted, but volume {:.3}%, {:.3} mm (limit {:.3} mm)",
            c.volume_error_pct, c.max_deviation, c.deviation_limit
        );
        return None;
    }
    eprintln!("{name}: solid, {} faces, {:.3} mm (exported {:.3} mm)", found.faces, found.deviation, c.max_deviation);
    Some(found.faces)
}

/// [`solid_faces`] for every part that stays a mesh, a few at a time: SolidCraft fits a mesh's
/// surfaces for up to a minute.
fn measure_solids(cli: &str, files: &[PathBuf], rows: &mut [Row]) {
    let open: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].verdict == "mesh" || rows[i].rebuilt.verdict == Some("failed")).collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let found: Vec<(usize, Option<u64>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    while let Some(&i) = open.get(next.fetch_add(1, Ordering::Relaxed)) {
                        found.push((i, solid_faces(cli, &files[i])));
                    }
                    found
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("worker")).collect()
    });
    for (i, faces) in found {
        rows[i].rebuilt.solid_faces = faces;
    }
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
    if rebuilt.solid_faces.is_some() {
        let evidence =
            OutcomeEvidence { host_rebuild: Some(HostRebuild::Rebuilt), whole_model_gates: Some(true), ..OutcomeEvidence::default() };
        return revmesh_core::outcome::Outcome::new(Attempt::Solid, &evidence);
    }
    let attempt = match verdict {
        "partial" => Attempt::Hybrid,
        "approximate" => Attempt::Approximate,
        "mesh" => Attempt::Mesh,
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
        if let Some(faces) = r.rebuilt.solid_faces {
            row["solid_faces"] = serde_json::json!(faces);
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
    // RM-059: exact deviation is emitted whenever a rebuild happened, independent of --measure,
    // so `corpus.py results` (which passes --rebuild without --measure) still records it.
    if let Some(exact) = &r.rebuilt.exact {
        row["exact_deviation"] = exact.clone();
    }
    if !r.rebuilt.warnings.is_empty() {
        row["warnings"] = serde_json::json!(r.rebuilt.warnings);
    }
    if let Some(edits) = r.rebuilt.param_edits {
        row["param_edits"] = serde_json::json!(edits);
    }
    row
}

/// Measures one part (see the module docs).
fn measure_part(path: &Path, cli: Option<&str>, flags: Flags) -> Row {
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
    let progress = if reason.is_none() { recognize::CombinedProgress::recognised() } else { recognize::combined_progress(&mesh) };
    let rebuilt = match cli {
        Some(cli) if !matches!(verdict, "mesh" | "approximate") => rebuild(cli, &bytes, &name, path, &mesh, verdict, flags),
        Some(cli) if verdict == "mesh" && recognize::classify_with(&mesh, true).0 == "approximate" => {
            Rebuilt { core_share: core_share(cli, &bytes, &name, &mesh), ..Rebuilt::default() }
        }
        _ => Rebuilt::default(),
    };
    let verdict = rebuilt.read_as.unwrap_or(verdict);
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
        rows.push(measure_part(path, cli.as_deref(), Flags { edits, measure }));
    }
    if let Some(cli) = &cli {
        measure_solids(cli, &files, &mut rows);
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
    let parametric: usize = ["plate", "profile", "combined", "stack", "lathe", "search", "bodies", "partial"]
        .iter()
        .map(|k| counts.get(k).copied().unwrap_or(0))
        .sum();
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
