//! The occupancy scorer's budget (roadmap 12.1, RM-045): the largest field the budget allows,
//! sampled on a tessellated plate, with the wall time of the sampling and the score of the field
//! against itself. Measurement only — the scorer is not part of the plugin's import path.
//!
//! `cargo run --release -p revmesh-core --example occupancy-budget`
use revmesh_core::occupancy::{MAX_SAMPLES, SampleField};
use revmesh_core::recognize::{HoleSpec, PlateSpec};
use revmesh_core::synth;

fn main() {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: Vec::new(),
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::plate(&spec, 128, [0.0; 3]);
    println!("{} triangles", mesh.triangles.len());
    let domain = mesh.bounds().expect("bounds");
    // The largest field the budget allows on this domain: cubic cells.
    let grid = [256, 256, 256];
    let started = std::time::Instant::now();
    let field = SampleField::sample(&mesh, domain, grid);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("grid {:?} ({} cells, budget {})", field.grid(), field.grid()[0] * field.grid()[1] * field.grid()[2], MAX_SAMPLES);
    println!("sampling: {ms:.0} ms");
    let started = std::time::Instant::now();
    let other = SampleField::sample(&mesh, domain, grid);
    let score = revmesh_core::occupancy::score(&field, &other);
    println!("second field + score: {:.0} ms, score {score:?}", started.elapsed().as_secs_f64() * 1000.0);
}
