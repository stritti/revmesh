//! Shared checks for the fuzz targets.

use revmesh_core::format::{self, MeshReader};
use revmesh_core::mesh::Mesh;

/// Parses `data` as the file `name` twice, once in memory and once streamed in chunks the way
/// the plugin reads it from the host, and requires both to agree: the same mesh, bit for bit, or
/// both an error (the details may differ, e.g. an error that quotes a header line only sees the
/// part of the line read so far). The first byte picks the chunk size (1 to 256 bytes), the
/// rest is the file. Neither path may panic.
pub fn parse_whole_and_streamed(data: &[u8], name: &str) {
    let Some((&chunk, bytes)) = data.split_first() else { return };
    let chunk = usize::from(chunk) + 1;
    let whole = format::parse(bytes, name);
    let streamed = streamed(bytes, name, chunk);
    match (&whole, &streamed) {
        (Ok(a), Ok(b)) => assert!(same_bits(a, b), "whole and streamed parse differ"),
        (Err(_), Err(_)) => {}
        _ => panic!("whole parse {whole:?} but streamed parse {streamed:?}"),
    }
}

fn streamed(bytes: &[u8], name: &str, chunk: usize) -> Result<Mesh, format::MeshError> {
    let head = &bytes[..bytes.len().min(MeshReader::HEAD)];
    let mut reader = MeshReader::new(head, bytes.len() as u64, name)?;
    for part in bytes.chunks(chunk) {
        reader.push(part)?;
    }
    reader.finish()
}

/// Equal meshes, comparing coordinates bit for bit so a `NaN` corner equals itself.
fn same_bits(a: &Mesh, b: &Mesh) -> bool {
    a.triangles.len() == b.triangles.len()
        && a.triangles
            .iter()
            .zip(&b.triangles)
            .all(|(s, t)| s.iter().flatten().map(|c| c.to_bits()).eq(t.iter().flatten().map(|c| c.to_bits())))
}
