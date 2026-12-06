//! Time and peak heap of each import stage on large meshes, the way the plugin runs them: the
//! file parsed in 1 MiB chunks (`MeshReader`), the owned import (`import_mesh_owned`, with the
//! lossless simplification, recognition and the noise profile), and the design serialised into a
//! sink. Peak heap is measured with a counting allocator per stage, on top of what the previous
//! stages still hold, so it is the number the plugin's 128 MiB budget sees.
//!
//! ```sh
//! cargo run -q --release -p revmesh-core --example large_mesh_bench -- [--synth] [FILE...]
//! ```
//!
//! `--synth` adds generated meshes: a fine sphere (a scan-like body nothing is recognised on), a
//! rounded box (dense rounds, recognisable up to the gate) and a plate with many finely
//! faceted holes, each as binary and as ASCII STL.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use revmesh_core::format::MeshReader;
use revmesh_core::import::{self, ImportOptions};
use revmesh_core::mesh::{Mesh, Triangle, Vec3};
use revmesh_core::{stl, synth};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
// SAFETY: forwards to the system allocator and only counts bytes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, forwarded unchanged.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: as above.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                let now = CURRENT.fetch_add(new_size - layout.size(), Ordering::Relaxed) + new_size - layout.size();
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

const MIB: f64 = 1024.0 * 1024.0;

/// Runs `f`, returning its result, the seconds it took and the peak heap during it in MiB
/// (excluding the file bytes, which the plugin never holds whole).
fn stage<T>(base: usize, f: impl FnOnce() -> T) -> (T, f64, f64) {
    PEAK.store(CURRENT.load(Ordering::Relaxed), Ordering::Relaxed);
    let start = Instant::now();
    let out = f();
    let secs = start.elapsed().as_secs_f64();
    (out, secs, PEAK.load(Ordering::Relaxed).saturating_sub(base) as f64 / MIB)
}

struct Sink(u64);
impl std::io::Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn bench(name: &str, bytes: &[u8]) {
    // The file's bytes are excluded: the plugin streams them 1 MiB at a time.
    let base = CURRENT.load(Ordering::Relaxed);
    let (mesh, t_read, m_read) = stage(base, || {
        let mut reader = MeshReader::new_with_size_limit(&bytes[..bytes.len().min(1 << 20)], bytes.len() as u64, u64::MAX, name)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        for chunk in bytes.chunks(1 << 20) {
            reader.push(chunk).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        reader.finish().unwrap_or_else(|e| panic!("{name}: {e}"))
    });
    let n = mesh.triangles.len();
    if std::env::var_os("STAGES").is_some() && n <= import::MAX_RECOGNITION_TRIANGLES {
        let mut b = revmesh_core::budget::Budget::unlimited();
        let (_, t, m) = stage(base, || revmesh_core::recognize::recognize_with_budget(&mesh, &mut b));
        eprintln!("  {name}: recognize {t:.2} s / {m:.0} MiB");
        let (_, t, m) = stage(base, || revmesh_core::partial::recognize_partially(&mesh).is_some());
        eprintln!("  {name}: partial {t:.2} s / {m:.0} MiB");
    }
    let options = ImportOptions::default();
    let (owned, t_import, m_import) = stage(base, || import::import_mesh_owned(mesh, name, &options));
    let (written, t_write, m_write) = stage(base, || {
        let mut sink = Sink(0);
        owned.result.design.write_json(&mut sink).expect("sink never fails");
        sink.0
    });
    // `DUMP=<dir>` writes each design and report, to check that a change leaves results alone.
    if let Some(dir) = std::env::var_os("DUMP") {
        let mut out = owned.result.design.to_json();
        out.push('\n');
        out.push_str(&owned.result.report.to_json());
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.json")), out).expect("dump");
    }
    let kind = if import::design_is_mesh_body(&owned.result.design) { "mesh" } else { "parametric" };
    println!(
        "| {name} | {:.1} | {n} | {kind} | {t_read:.2} s / {m_read:.0} MiB | {t_import:.2} s / {m_import:.0} MiB | {t_write:.2} s / {m_write:.0} MiB | {:.1} |",
        bytes.len() as f64 / MIB,
        written as f64 / MIB,
    );
}

/// A UV sphere of radius `r` with `rings` × `segs` quads, about `2 × rings × segs` triangles.
#[allow(clippy::many_single_char_names)] // the quad corners a, b, c, d and the triangles t, as in the geometry
fn sphere(r: f64, rings: usize, segs: usize) -> Mesh {
    use std::f64::consts::PI;
    let p = |i: usize, j: usize| -> Vec3 {
        let th = PI * i as f64 / rings as f64;
        let ph = 2.0 * PI * j as f64 / segs as f64;
        [r * th.sin() * ph.cos(), r * th.sin() * ph.sin(), r * th.cos()]
    };
    let mut t: Vec<Triangle> = Vec::with_capacity(2 * rings * segs);
    for i in 0..rings {
        for j in 0..segs {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            if i > 0 {
                t.push([a, b, d]);
            }
            if i + 1 < rings {
                t.push([b, c, d]);
            }
        }
    }
    Mesh::new(t)
}

fn ascii(mesh: &Mesh) -> Vec<u8> {
    use std::fmt::Write;
    let mut s = String::from("solid bench\n");
    for tri in &mesh.triangles {
        s.push_str(" facet normal 0 0 0\n  outer loop\n");
        for v in tri {
            let _ = writeln!(s, "   vertex {:e} {:e} {:e}", v[0] as f32, v[1] as f32, v[2] as f32);
        }
        s.push_str("  endloop\n endfacet\n");
    }
    s.push_str("endsolid bench\n");
    s.into_bytes()
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let synthetic = args.first().is_some_and(|a| a == "--synth");
    if synthetic {
        args.remove(0);
    }
    println!("| file | MiB | triangles | result | read | import | write | design MiB |");
    println!("|---|---:|---:|---|---|---|---|---:|");
    for path in &args {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let name = std::path::Path::new(path).file_name().expect("file name").to_string_lossy().into_owned();
        bench(&name, &bytes);
    }
    if synthetic {
        let holes: Vec<(f64, f64, f64)> =
            (0..6).flat_map(|i| (0..4).map(move |j| (20.0 + 25.0 * f64::from(i), 20.0 + 20.0 * f64::from(j), 8.0))).collect();
        // Generated one at a time, so only the mesh being measured is held.
        let meshes: [(&str, &dyn Fn() -> Mesh); 9] = [
            ("sphere-60k.stl", &|| sphere(30.0, 150, 200)),
            ("sphere-300k.stl", &|| sphere(30.0, 300, 500)),
            ("sphere-1m.stl", &|| sphere(30.0, 600, 840)),
            ("sphere-1.2m.stl", &|| sphere(30.0, 600, 1000)),
            ("sphere-1.3m.stl", &|| sphere(30.0, 690, 960)),
            ("rounded-box-330k.stl", &|| synth::rounded_box(80.0, 60.0, 30.0, 6.0, 90, [0.0; 3])),
            ("rounded-box-480k.stl", &|| synth::rounded_box(80.0, 60.0, 30.0, 6.0, 110, [0.0; 3])),
            ("plate-24-holes-100k.stl", &|| synth::rounded_box_with_holes(170.0, 100.0, 6.0, 2.0, &holes, 4, 1024)),
            ("sphere-300k-ascii.stl", &|| sphere(30.0, 300, 500)),
        ];
        let only = std::env::var("ONLY").unwrap_or_default();
        for (name, make) in meshes.iter().filter(|(name, _)| name.contains(&only)) {
            let mesh = make();
            let bytes = if name.contains("ascii") { ascii(&mesh) } else { stl::write_binary(&mesh) };
            drop(mesh);
            // `WRITE_STL=<dir>` keeps the generated file, e.g. to import it in SolidCraft.
            if let Some(dir) = std::env::var_os("WRITE_STL") {
                std::fs::write(std::path::Path::new(&dir).join(name), &bytes).expect("write");
            }
            bench(name, &bytes);
        }
    }
}
