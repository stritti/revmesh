//! Would an existing reader take the pieces `cuts.inside` leaves (roadmap 11.9, RM-041, step 1)?
//! Measurement only: nothing is written and no recogniser changes.
//!
//! ```sh
//! cargo run -q --release -p revmesh-core --example piece_dispatch -- [--json] FILE_OR_DIR...
//! ```
//!
//! For every part the combined recogniser stops at `cuts.inside` (`reason.combined.inside`), the
//! removal pieces its cut reader leaves unexplained (`recognize::unexplained_pieces`) are each
//! closed into the removal volume they bound (`recognize::close_piece`: facets turned, every rim
//! loop capped flat in its plane) and offered alone to the whole recogniser
//! (`recognize::classify`: plates, profiles, combined parts, stacks, blends, lathes). Per piece:
//! its facets and share of the part's surface, whether it closes (or why not: `rim_open`,
//! `rim_not_planar`, `cap_failed`), its volume, and what the recogniser makes of it — a verdict
//! other than `mesh` means a reader takes it as a solid that could be cut from the hull. Per part:
//! The open piece's kinematic class is reported too (`kinematic::classify_kinematic`:
//! rotational, extruded, spherical, helical), what a cut reader about a slanted or rotation axis
//! would need even where the piece cannot be closed. Per part:
//! whether every piece is taken (a part the dispatch loop of step 2 could flip, if the cut
//! itself rebuilds).

use revmesh_core::{check, format, kinematic, mesh::Mesh, recognize};

/// One piece's result.
struct Piece {
    facets: usize,
    area_pct: f64,
    closed: Result<f64, &'static str>,
    verdict: Option<&'static str>,
    reason: Option<&'static str>,
    /// The open piece's kinematic class (`kinematic::classify_kinematic`): what a cut reader
    /// along a slanted axis or about an axis of rotation would need.
    kinematic: Option<&'static str>,
}

fn pieces_of(mesh: &Mesh) -> Vec<Piece> {
    let size = mesh.bounds().map_or(1.0, |b| b.size().into_iter().fold(0.0, f64::max));
    // The combined recogniser's tolerance (REL_TOLERANCE 1e-4 of the largest side, at least 1e-3).
    let tol = (size * 1e-4).max(1e-3);
    let area = check::surface_area(mesh).max(1e-12);
    recognize::unexplained_pieces(mesh)
        .iter()
        .map(|piece| {
            let piece_area = check::surface_area(&Mesh::new(piece.iter().map(|(t, _)| *t).collect()));
            let closed = recognize::close_piece(piece, mesh, tol);
            let (verdict, reason) = match &closed {
                Ok(solid) => {
                    let (v, r) = recognize::classify(solid);
                    (Some(v), r)
                }
                Err(_) => (None, None),
            };
            Piece {
                facets: piece.len(),
                area_pct: 100.0 * piece_area / area,
                closed: closed.map(|m| m.volume()).map_err(recognize::CloseError::name),
                verdict,
                reason,
                kinematic: kinematic::classify_kinematic(piece, tol).map(|k| k.kind()),
            }
        })
        .collect()
}

fn taken(p: &Piece) -> bool {
    p.verdict.is_some_and(|v| !matches!(v, "mesh" | "approximate"))
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.first().is_some_and(|a| a == "--json");
    if json {
        args.remove(0);
    }
    let mut files = Vec::new();
    for a in &args {
        let p = std::path::PathBuf::from(a);
        if p.is_dir() {
            let mut v: Vec<_> = std::fs::read_dir(&p)
                .expect("dir")
                .map(|e| e.expect("entry").path())
                .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("stl" | "obj" | "ply")))
                .collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    let mut out = serde_json::Map::new();
    let (mut parts, mut flip, mut total, mut took) = (0, 0, 0, 0);
    let mut verdicts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut kinds: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    for path in &files {
        let name = path.file_name().expect("name").to_string_lossy().into_owned();
        let bytes = std::fs::read(path).expect("read");
        let mesh = format::parse(&bytes, &name).expect("parse");
        let progress = recognize::combined_progress(&mesh);
        if progress.blocker != Some("reason.combined.inside") {
            continue;
        }
        let (verdict, _) = recognize::classify(&mesh);
        if verdict != "mesh" {
            continue;
        }
        let pieces = pieces_of(&mesh);
        parts += 1;
        total += pieces.len();
        took += pieces.iter().filter(|p| taken(p)).count();
        let all = !pieces.is_empty() && pieces.iter().all(taken);
        flip += usize::from(all);
        for p in &pieces {
            let key = match (&p.closed, p.verdict) {
                (Err(e), _) => (*e).to_owned(),
                (Ok(_), Some(v)) => v.to_owned(),
                (Ok(_), None) => "none".to_owned(),
            };
            *verdicts.entry(key).or_default() += 1;
            *kinds.entry(p.kinematic.unwrap_or("none")).or_default() += 1;
        }
        if json {
            let list: Vec<_> = pieces
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "facets": p.facets,
                        "area_pct": (p.area_pct * 10.0).round() / 10.0,
                        "closed": p.closed.is_ok(),
                        "close_error": p.closed.err(),
                        "volume": p.closed.ok().map(|v| (v * 100.0).round() / 100.0),
                        "verdict": p.verdict,
                        "reason": p.reason,
                        "kinematic": p.kinematic,
                    })
                })
                .collect();
            out.insert(name, serde_json::json!({ "pieces": list, "all_taken": all }));
        } else {
            let desc: Vec<String> = pieces
                .iter()
                .map(|p| {
                    let k = p.kinematic.map(|k| format!(" [{k}]")).unwrap_or_default();
                    match (&p.closed, p.verdict) {
                        (Err(e), _) => format!("{} f, {:.1}% → {e}{k}", p.facets, p.area_pct),
                        (Ok(_), Some(v)) => {
                            format!(
                                "{} f, {:.1}% → {v}{}{k}",
                                p.facets,
                                p.area_pct,
                                p.reason.map(|r| format!(" ({r})")).unwrap_or_default()
                            )
                        }
                        (Ok(_), None) => format!("{} f{k}", p.facets),
                    }
                })
                .collect();
            println!("{name}: {} piece(s){}: {}", pieces.len(), if all { ", ALL TAKEN" } else { "" }, desc.join("; "));
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&out).expect("json"));
    } else {
        println!();
        println!("{parts} parts at cuts.inside: {total} unexplained pieces, {took} taken by a reader; {flip} parts with every piece taken");
        println!("pieces by outcome: {verdicts:?}");
        println!("pieces by kinematic class of the open surface: {kinds:?}");
    }
}
