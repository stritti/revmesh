//! Writes the design fixtures of `revmesh-convert`'s plugin tests: a SolidCraft JSON design whose
//! only body is the mesh of the given file, written exactly as revmesh's mesh fallback writes it
//! (a `mesh_import` feature), so a `convert` test case can open the design, select that body and
//! convert it in place.
//!
//! ```sh
//! cargo run -q -p revmesh-core --example mesh_body_design -- plugin/revmesh/tests/block-60x40x6.stl block-60x40x6 \
//!   > plugin/revmesh-convert/tests/mesh-block.json
//! cargo run -q -p revmesh-core --example mesh_body_design -- crates/revmesh-core/tests/data/tetra.stl tetra \
//!   > plugin/revmesh-convert/tests/mesh-tetra.json
//! ```
//!
//! Usage: `mesh_body_design <mesh file> <body name>`; the design JSON goes to stdout.

use revmesh_core::design::{DesignBuilder, FeatureKind, MeshData};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(file), Some(body)) = (args.next(), args.next()) else {
        eprintln!("usage: mesh_body_design <mesh file> <body name>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mesh = revmesh_core::format::parse(&bytes, &file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mut b = DesignBuilder::new("");
    b.feature(body.clone(), vec![body.clone()], FeatureKind::MeshImport { file, meshes: vec![MeshData::new(body, mesh)] });
    print!("{}", b.build().to_json_pretty());
}
