//! Writes the design fixtures of `revmesh-convert`'s plugin tests: a SolidCraft JSON design whose
//! bodies are the meshes of the given files, written exactly as revmesh's mesh fallback writes
//! them (`mesh_import` features), so a `convert` test case can open the design, select a body and
//! convert it in place.
//!
//! ```sh
//! cargo run -q -p revmesh-core --example mesh_body_design -- plugin/revmesh/tests/block-60x40x6.stl block-60x40x6 \
//!   > plugin/revmesh-convert/tests/mesh-block.json
//! cargo run -q -p revmesh-core --example mesh_body_design -- crates/revmesh-core/tests/data/tetra.stl tetra \
//!   > plugin/revmesh-convert/tests/mesh-tetra.json
//! cargo run -q -p revmesh-core --example mesh_body_design -- plugin/revmesh/tests/plate-holes.stl plate plugin/revmesh/tests/plate-holes.stl plate-copy \
//!   > plugin/revmesh-convert/tests/mesh-two-plates.json
//! cargo run -q -p revmesh-core --example mesh_body_design -- --shared plugin/revmesh/tests/block-60x40x6.stl block-60x40x6 crates/revmesh-core/tests/data/tetra.stl tetra \
//!   > plugin/revmesh-convert/tests/mesh-shared.json
//! ```
//!
//! Usage: `mesh_body_design [--shared] <mesh file> <body name> [<mesh file> <body name> …]`. Without
//! `--shared` each pair is one `mesh_import` feature (one body per feature, as revmesh writes it);
//! with `--shared` all pairs go into one feature (several bodies per feature, as SolidCraft's own
//! multi-body file import writes it). The design JSON goes to stdout.

use revmesh_core::design::{DesignBuilder, FeatureKind, MeshData};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let shared = args.first().is_some_and(|a| a == "--shared");
    if shared {
        args.remove(0);
    }
    if args.len() < 2 || !args.len().is_multiple_of(2) {
        eprintln!("usage: mesh_body_design [--shared] <mesh file> <body name> [<mesh file> <body name> …]");
        std::process::exit(2);
    }
    let mut pairs = Vec::new();
    for chunk in args.chunks(2) {
        let (file, body) = (chunk[0].clone(), chunk[1].clone());
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
        let mesh = revmesh_core::format::parse(&bytes, &file).unwrap_or_else(|e| panic!("{file}: {e}"));
        pairs.push((file, body, mesh));
    }
    let mut b = DesignBuilder::new("");
    if shared {
        let file = pairs[0].0.clone();
        let names: Vec<String> = pairs.iter().map(|p| p.1.clone()).collect();
        let meshes = pairs.into_iter().map(|(_, name, mesh)| MeshData::new(name, mesh)).collect();
        b.feature(names[0].clone(), names, FeatureKind::MeshImport { file, meshes });
    } else {
        for (file, name, mesh) in pairs {
            b.feature(name.clone(), vec![name.clone()], FeatureKind::MeshImport { file, meshes: vec![MeshData::new(name, mesh)] });
        }
    }
    print!("{}", b.build().to_json_pretty());
}
