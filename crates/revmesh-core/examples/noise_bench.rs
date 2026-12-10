//! The noise benchmark track (roadmap 9.5, RM-025): recognition on the vendored fixtures with
//! deterministic noise added — pinned levels (0 / 0.05 / 0.2 mm) × pinned seeds — so a recogniser
//! change shows how robust it is, not only how accurate on clean files. Prints JSON:
//!
//! ```sh
//! cargo run -q -p revmesh-core --example noise_bench -- plugin/revmesh/tests
//! ```
//!
//! `scripts/bench.py` runs this with the pinned levels and seeds, records the input checksums and
//! rewrites `bench/noise.json` (or fails with `--check` when it is stale). The noise is a
//! pseudo-gaussian jitter (Box-Muller on a fixed-seed LCG — the sandbox has no system randomness)
//! applied once per shared vertex, keyed on its exact bits, so edges stay shared and runs are
//! reproducible.

use std::collections::HashMap;
use std::process::ExitCode;

use revmesh_core::mesh::{Mesh, Vec3};
use revmesh_core::{format, recognize};

/// The pinned noise levels in mm (roadmap 9.5: 0 / 0.05 / 0.2).
pub const LEVELS: [f64; 3] = [0.0, 0.05, 0.2];
/// The pinned seeds, one run each per level.
pub const SEEDS: [u64; 3] = [0x5EED_0001, 0x5EED_0002, 0x5EED_0003];

/// Deterministic pseudo-gaussian jitter of amplitude `amp` mm, seeded per vertex.
fn jitter(mesh: &Mesh, amp: f64, seed: u64) -> Mesh {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut moved: HashMap<[u64; 3], Vec3> = HashMap::new();
    Mesh::new(
        mesh.triangles
            .iter()
            .map(|t| {
                t.map(|p| {
                    let k = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
                    *moved.entry(k).or_insert_with(|| {
                        let (u1, u2) = (next().max(1e-12), next());
                        let g = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                        [p[0] + amp * g, p[1] + amp * g, p[2] + amp * g]
                    })
                })
            })
            .collect(),
    )
}

fn main() -> ExitCode {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "plugin/revmesh/tests".to_owned());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("stl"))
        .collect();
    files.sort();
    if files.is_empty() {
        eprintln!("{dir}: no STL files");
        return ExitCode::FAILURE;
    }
    let mut out = serde_json::Map::new();
    out.insert("levels".into(), serde_json::json!(LEVELS));
    out.insert("seeds".into(), serde_json::json!(SEEDS));
    let mut parts = serde_json::Map::new();
    for path in &files {
        let name = path.file_name().expect("file name").to_string_lossy().into_owned();
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        // The fixture dir holds deliberate error cases: record them as unparseable, skip them.
        let Ok(mesh) = format::parse(&bytes, &name) else {
            parts.insert(name, serde_json::json!({ "result": "unparseable" }));
            continue;
        };
        let mut runs = serde_json::Map::new();
        for &level in &LEVELS {
            let mut per_level = serde_json::Map::new();
            for &seed in &SEEDS {
                let noisy = jitter(&mesh, level, seed);
                let (verdict, reason) = recognize::classify(&noisy);
                per_level.insert(seed.to_string(), serde_json::json!({ "result": verdict, "reason": reason }));
            }
            runs.insert(level.to_string(), serde_json::Value::Object(per_level));
        }
        parts.insert(name, serde_json::Value::Object(runs));
    }
    out.insert("parts".into(), serde_json::Value::Object(parts));
    println!("{}", serde_json::to_string_pretty(&serde_json::Value::Object(out)).expect("serialises"));
    ExitCode::SUCCESS
}
