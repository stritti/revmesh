//! Property tests for the readers of untrusted mesh files (STL, OBJ, PLY): every writer's output
//! reads back as the same mesh, in memory and streamed in chunks of any size, and arbitrary bytes
//! are refused with an error, never a panic. The `fuzz/` targets explore the same readers with
//! coverage guidance; these properties run with every `cargo test`.

use proptest::prelude::*;
use revmesh_core::format::{self, MeshReader};
use revmesh_core::mesh::{Mesh, Triangle};
use revmesh_core::{obj, ply, stl};

/// A coordinate on a quarter-millimetre grid: exact in `f32` and in every writer's text form.
fn coord() -> impl Strategy<Value = f64> {
    (-400i32..=400).prop_map(|q| f64::from(q) / 4.0)
}

fn corner() -> impl Strategy<Value = [f64; 3]> {
    [coord(), coord(), coord()]
}

/// A triangle with three distinct, not collinear corners.
fn triangle() -> impl Strategy<Value = Triangle> {
    [corner(), corner(), corner()].prop_filter("degenerate", |[a, b, c]| {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        n.iter().any(|x| *x != 0.0)
    })
}

fn mesh() -> impl Strategy<Value = Mesh> {
    prop::collection::vec(triangle(), 1..24).prop_map(Mesh::new)
}

/// Reads `bytes` as the file `name`, `chunk` bytes at a time, as the plugin does.
fn streamed(bytes: &[u8], name: &str, chunk: usize) -> Result<Mesh, format::MeshError> {
    let mut reader = MeshReader::new(&bytes[..bytes.len().min(MeshReader::HEAD)], bytes.len() as u64, name)?;
    for part in bytes.chunks(chunk) {
        reader.push(part)?;
    }
    reader.finish()
}

proptest! {
    #[test]
    fn every_writer_round_trips_in_memory_and_streamed(mesh in mesh(), chunk in 1usize..200) {
        let files = [
            ("part.stl", stl::write_binary(&mesh)),
            ("part.obj", obj::write(&mesh)),
            ("part.ply", ply::write_ascii(&mesh)),
            ("part.ply", ply::write_binary(&mesh)),
        ];
        for (name, bytes) in files {
            let whole = format::parse(&bytes, name).expect("a written file reads back");
            prop_assert_eq!(&whole, &mesh, "{} in memory", name);
            prop_assert_eq!(streamed(&bytes, name, chunk).expect("streams"), whole, "{} streamed", name);
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_stream_like_in_memory(
        bytes in prop::collection::vec(any::<u8>(), 0..2048),
        name in prop::sample::select(vec!["part.stl", "part.obj", "part.ply", "part"]),
        chunk in 1usize..300,
    ) {
        let whole = format::parse(&bytes, name);
        let streamed = streamed(&bytes, name, chunk);
        prop_assert_eq!(whole.is_ok(), streamed.is_ok());
        if let (Ok(a), Ok(b)) = (whole, streamed) {
            prop_assert_eq!(format!("{a:?}"), format!("{b:?}"));
        }
    }
}
