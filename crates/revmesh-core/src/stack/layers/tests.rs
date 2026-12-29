use std::f64::consts::PI;

use super::{arc_sides, mended, recognize_layers, section};
use crate::budget::Budget;
use crate::combined::silhouette::{P2, area2};
use crate::mesh::{Mesh, Vec3};
use crate::recognize::{ArcSide, Axis, Recognition, StackSpec, recognize};
use crate::synth::triangulate;

/// A circle's or arc's corners, `n` steps from `from` over `turn`, the last one left out.
fn arc(centre: P2, r: f64, from: f64, turn: f64, n: usize) -> Vec<P2> {
    (0..n)
        .map(|i| {
            let a = from + turn * i as f64 / n as f64;
            [centre[0] + r * a.cos(), centre[1] + r * a.sin()]
        })
        .collect()
}

fn rectangle(lo: P2, hi: P2) -> Vec<P2> {
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

/// A tooth `thick` across X with one round end.
fn round_ended(lo: P2, thick: f64, run: f64, n: usize) -> Vec<P2> {
    let mut ring = vec![lo, [lo[0] + thick, lo[1]]];
    ring.extend(arc([lo[0] + thick / 2.0, lo[1] + run], thick / 2.0, 0.0, PI, n));
    ring.push([lo[0], lo[1] + run]);
    ring
}

/// The walls of `ring` from `from` to `to`, a row of corners halfway up when `row` moves them.
fn walls(out: &mut Vec<[Vec3; 3]>, ring: &[P2], from: f64, to: f64, row: Option<&dyn Fn(usize, P2) -> P2>) {
    let n = ring.len();
    let mut quad = |a: P2, b: P2, c: P2, d: P2, lo: f64, hi: f64| {
        out.push([[a[0], a[1], lo], [b[0], b[1], lo], [c[0], c[1], hi]]);
        out.push([[a[0], a[1], lo], [c[0], c[1], hi], [d[0], d[1], hi]]);
    };
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        match row {
            None => quad(a, b, b, a, from, to),
            Some(moved) => {
                let (p, q) = (moved(i, a), moved((i + 1) % n, b));
                let middle = f64::midpoint(from, to);
                quad(a, b, q, p, from, middle);
                quad(p, q, b, a, middle, to);
            }
        }
    }
}

/// A 60 x 20 x 5 base with `teeth` standing on it, each its ring and its height.
fn rack(teeth: &[(Vec<P2>, f64)], row: Option<&dyn Fn(usize, P2) -> P2>) -> Mesh {
    let base = rectangle([0.0, 0.0], [60.0, 20.0]);
    let mut out = Vec::new();
    for [a, b, c] in triangulate(&base, &[]) {
        out.push([a, c, b].map(|p| [p[0], p[1], 0.0]));
    }
    let feet: Vec<Vec<P2>> = teeth.iter().map(|(ring, _)| ring.clone()).collect();
    for t in triangulate(&base, &feet) {
        out.push(t.map(|p| [p[0], p[1], 5.0]));
    }
    walls(&mut out, &base, 0.0, 5.0, None);
    for (ring, height) in teeth {
        walls(&mut out, ring, 5.0, 5.0 + height, row);
        for t in triangulate(ring, &[]) {
            out.push(t.map(|p| [p[0], p[1], 5.0 + height]));
        }
    }
    Mesh::new(out)
}

/// A square tooth, one with a round end and a round post, of two heights.
fn teeth() -> Vec<(Vec<P2>, f64)> {
    vec![
        (rectangle([4.0, 2.0], [9.0, 17.0]), 10.0),
        (round_ended([22.0, 3.0], 6.0, 10.0, 16), 10.0),
        (arc([48.0, 10.0], 4.0, 0.0, 2.0 * PI, 48), 6.0),
    ]
}

fn layers(mesh: &Mesh) -> StackSpec {
    recognize_layers(mesh, false, &Budget::unlimited()).expect("layers").0
}

fn arcs(spec: &StackSpec) -> Vec<Vec<usize>> {
    spec.bands.iter().map(|b| b.arcs.iter().map(|a| a.iter().flatten().count()).collect()).collect()
}

#[test]
fn reads_a_rack_as_layers_of_several_outlines() {
    let mesh = rack(&teeth(), None);
    let (spec, offset) = recognize_layers(&mesh, false, &Budget::unlimited()).expect("layers");
    assert_eq!((spec.size, offset), ([60.0, 20.0, 15.0], [0.0; 3]));
    let spans: Vec<(f64, f64, usize)> = spec.bands.iter().map(|b| (b.from, b.to, b.islands.len())).collect();
    assert_eq!(spans, [(0.0, 5.0, 0), (5.0, 11.0, 2), (11.0, 15.0, 1)]);
    // The round end is one arc, the post two half circles.
    let mut round = arcs(&spec);
    for band in &mut round {
        band.sort_unstable();
    }
    assert_eq!(round, [vec![0], vec![0, 1, 2], vec![0, 1]]);
    let exact = 6000.0 + 750.0 + 10.0 * (60.0 + PI * 4.5) + 6.0 * PI * 16.0;
    assert!((spec.volume() - exact).abs() < 1e-3 * exact, "{} for {exact}", spec.volume());
}

/// Exporters add rows of corners to curved walls, on chords of the rims and rounded: the facets
/// between them lean by any angle, by micrometres.
#[test]
fn reads_walls_with_rows_of_corners_a_hair_off() {
    let row = |i: usize, p: P2| [p[0] + 0.002 * (i as f64 * 2.4).sin(), p[1] + 0.002 * (i as f64 * 1.7).cos()];
    let (clean, noisy) = (layers(&rack(&teeth(), None)), layers(&rack(&teeth(), Some(&row))));
    let spans = |s: &StackSpec| s.bands.iter().map(|b| (b.from, b.to, b.islands.len())).collect::<Vec<_>>();
    assert_eq!(spans(&clean), spans(&noisy));
    assert_eq!(arcs(&clean), arcs(&noisy));
    // The tooth that goes on above the post's top is the very same outline there.
    let above = [&noisy.bands[2].outline, &noisy.bands[2].islands[0]];
    assert!(above.iter().all(|o| *o == &noisy.bands[1].outline || noisy.bands[1].islands.contains(o)));
    assert!((clean.volume() - noisy.volume()).abs() < 0.5, "{} {}", clean.volume(), noisy.volume());
}

#[test]
fn refuses_a_wall_that_leans() {
    let row = |_: usize, p: P2| [p[0] + 0.02, p[1]];
    assert!(recognize_layers(&rack(&teeth(), Some(&row)), false, &Budget::unlimited()).is_none());
}

#[test]
fn leaves_files_of_several_bodies_alone() {
    let mut mesh = rack(&teeth(), None);
    let more = mesh.triangles.iter().map(|t| t.map(|p| [p[0] + 100.0, p[1], p[2]])).collect::<Vec<_>>();
    mesh.triangles.extend(more);
    assert!(recognize_layers(&Mesh::new(mesh.triangles), false, &Budget::unlimited()).is_none());
}

/// Through the whole recogniser, along another axis: the design has a sketch per band with a
/// closed loop for each tooth, and the report measures every one of them.
#[test]
fn writes_and_measures_every_outline_of_a_band() {
    let mesh = rack(&teeth(), None);
    let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[2] + 1.0, p[0], p[1]])).collect());
    let found = recognize(&turned);
    let Recognition::Stack { spec, offset, axis } = &found else { panic!("not a stack: {found:?}") };
    assert_eq!((*axis, *offset, spec.bands.len()), (Axis::X, [1.0, 0.0, 0.0], 3));
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_on("", *offset, *axis).to_json()).expect("json");
    let features = json["features"].as_array().expect("features");
    let curves = features[2]["sketch"]["curves"].as_array().expect("curves");
    // Three sketches with their extrusions, and the move to where the part lies.
    let round = curves.iter().filter(|c| c["type"] == "arc").count();
    assert_eq!((features.len(), curves.len(), round), (7, 4 + 4 + 2, 3));
    let deviations = crate::recognize::deviations(&turned, &found);
    for outline in ["band 2 ", "band 2 outline 2 ", "band 2 outline 3 "] {
        assert!(deviations.iter().any(|(label, d)| label.starts_with(outline) && *d < 0.02), "{outline}: {deviations:?}");
    }
}

#[test]
fn reads_arcs_only_from_short_even_sides() {
    let count = |ring: &[P2]| {
        let shape = arc_sides(ring, 0.001);
        (shape.corners.len(), shape.arcs.iter().flatten().count())
    };
    // A circle closes with two arcs, wherever its corners start.
    assert_eq!(count(&arc([5.0, 5.0], 4.0, 0.3, 2.0 * PI, 33)), (2, 2));
    // An octagon is one, and a square with a long side ending on a circle through its corners too.
    assert_eq!(count(&arc([0.0, 0.0], 4.0, 0.0, 2.0 * PI, 8)), (8, 0));
    // Three quarters of a circle are written as two arcs.
    let mut pie = arc([0.0, 0.0], 4.0, 0.0, 1.5 * PI, 24);
    pie.extend([[0.0, -4.0], [0.0, 0.0]]);
    assert_eq!(count(&pie), (4, 2));
    // A long side ends where a finely meshed arc begins, though the arc's first side hardly turns.
    let fine = arc_sides(&round_ended([0.0, 0.0], 6.0, 400.0, 90), 0.001);
    assert_eq!((fine.corners.len(), fine.arcs.iter().flatten().count()), (4, 1));
    assert!(fine.corners.contains(&[6.0, 400.0]) && fine.corners.contains(&[0.0, 400.0]));
    // A round end keeps its straight sides.
    assert_eq!(count(&round_ended([0.0, 0.0], 6.0, 10.0, 16)), (4, 1));
    // Corners a hair off a straight side are none.
    assert_eq!(count(&[[0.0, 0.0], [3.0, 0.002], [7.0, -0.002], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]]), (4, 0));
}

#[test]
fn mends_small_holes_and_facets_back_to_back() {
    let whole = rack(&teeth(), None);
    assert!(matches!(mended(&whole), Some((std::borrow::Cow::Borrowed(_), 0))));
    let mut broken = whole.triangles.clone();
    broken.remove(20);
    let sheet = [[1.0, 1.0, 5.0], [2.0, 1.0, 5.0], [2.0, 1.0, 9.0]];
    broken.extend([sheet, [sheet[0], sheet[2], sheet[1]]]);
    // The sheet stands on nothing: its rim cancels, the hole is filled.
    let broken = Mesh::new(broken);
    let (fixed, filled) = mended(&broken).expect("mended");
    assert_eq!((fixed.triangles.len(), filled), (whole.triangles.len(), 1));
    assert!((fixed.volume() - whole.volume()).abs() < 1e-9);
    // A whole wall missing is no small hole.
    let open: Vec<_> = whole.triangles.iter().filter(|t| t.iter().any(|p| p[2] < 14.0)).copied().collect();
    assert!(open.len() < whole.triangles.len() && mended(&Mesh::new(open)).is_none());
}

/// An opening through every layer is a hole of the part, one in a single layer an opening of it.
#[test]
fn tells_holes_from_openings() {
    let base = rectangle([0.0, 0.0], [40.0, 20.0]);
    let (bore, pocket) = (arc([10.0, 10.0], 3.0, 0.0, 2.0 * PI, 32), arc([28.0, 10.0], 5.0, 0.0, 2.0 * PI, 32));
    let mut out = Vec::new();
    for [a, b, c] in triangulate(&base, std::slice::from_ref(&bore)) {
        out.push([a, c, b].map(|p| [p[0], p[1], 0.0]));
    }
    for t in triangulate(&pocket, &[]) {
        out.push(t.map(|p| [p[0], p[1], 4.0]));
    }
    for t in triangulate(&base, &[bore.clone(), pocket.clone()]) {
        out.push(t.map(|p| [p[0], p[1], 10.0]));
    }
    let inward = |ring: &[P2]| ring.iter().rev().copied().collect::<Vec<_>>();
    walls(&mut out, &base, 0.0, 10.0, None);
    walls(&mut out, &inward(&bore), 0.0, 10.0, None);
    walls(&mut out, &inward(&pocket), 4.0, 10.0, None);
    let spec = layers(&Mesh::new(out));
    assert_eq!((spec.bands.len(), spec.holes.len()), (2, 1));
    assert_eq!(spec.bands.iter().map(|b| b.cutouts.len()).collect::<Vec<_>>(), [0, 1]);
    assert!(area2(&spec.bands[1].cutouts[0]).abs() < 1e-9, "two half circles between two corners");
    let exact = 8000.0 - PI * 90.0 - PI * 150.0;
    assert!((spec.volume() - exact).abs() < 2e-3 * exact, "{} for {exact}", spec.volume());
}

/// A straight side meshed into thousands of corners a hair off it stays one side, and is read in
/// about the square of their count: from each of them on, only a bounded run is searched for an arc.
#[test]
fn reads_long_noisy_sides_in_bounded_time() {
    let n = 4000;
    let mut ring: Vec<P2> = (0..n).map(|i| [100.0 * f64::from(i) / f64::from(n), if i % 2 == 0 { 0.0 } else { 0.002 }]).collect();
    ring.extend([[100.0, 0.0], [100.0, 10.0], [0.0, 10.0]]);
    let start = std::time::Instant::now();
    assert_eq!(arc_sides(&ring, 0.001).corners.len(), 4);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn stops_when_cancelled() {
    assert!(recognize_layers(&rack(&teeth(), None), false, &Budget::new(100, || true)).is_none());
}

/// Tracing a section takes work in proportion to its sides, however many loops they make: a
/// checkerboard of boxes that touch along their upright edges, far more than a part in layers has.
#[test]
fn traces_thousands_of_loops_in_bounded_time() {
    let mut out = Vec::new();
    for i in 0..160 {
        for j in (i % 2..200).step_by(2) {
            let lo = [f64::from(i), f64::from(j)];
            walls(&mut out, &rectangle(lo, [lo[0] + 1.0, lo[1] + 1.0]), 0.0, 1.0, None);
        }
    }
    let start = std::time::Instant::now();
    let loops = section(&Mesh::new(out), [0.0; 3], 0.4).expect("closed loops");
    assert_eq!((loops.len(), loops.iter().map(Vec::len).max()), (16_000, Some(8)));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// Two quarter arcs with a tenth of a millimetre straight between them (a Skadis hook): the arcs keep
/// their radius instead of taking the short side in.
#[test]
fn an_arc_leaves_the_short_straight_side_next_to_it() {
    let quarter = |centre: P2, from: f64| {
        (0..=20)
            .map(move |k| (from + 4.5 * f64::from(k)).to_radians())
            .map(move |t| [centre[0] + 2.45 * t.cos(), centre[1] + 2.45 * t.sin()])
    };
    let ring: Vec<P2> =
        [[0.0, 0.0]].into_iter().chain(quarter([17.55, 2.45], -90.0)).chain(quarter([17.55, 2.55], 0.0)).chain([[0.0, 5.0]]).collect();
    let shape = arc_sides(&ring, 2.5e-4);
    let arcs: Vec<ArcSide> = shape.arcs.iter().flatten().copied().collect();
    assert_eq!(arcs.len(), 2);
    assert!(arcs.iter().all(|a| (a.r - 2.45).abs() < 1e-3), "{arcs:?}");
}
