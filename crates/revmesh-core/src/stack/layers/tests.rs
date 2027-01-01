use std::f64::consts::PI;

use super::{Kept, Layered, Reads, arc_sides, distance, mended, recognize_layers, section};
use crate::budget::Budget;
use crate::combined::silhouette::{P2, area2};
use crate::design::{DesignBuilder, FeatureKind, Plane};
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
    recognize_layers(mesh, Reads::Walls, &Kept::default(), &Budget::unlimited()).expect("layers").spec
}

fn arcs(spec: &StackSpec) -> Vec<Vec<usize>> {
    spec.bands.iter().map(|b| b.arcs.iter().map(|a| a.iter().flatten().count()).collect()).collect()
}

#[test]
fn reads_a_rack_as_layers_of_several_outlines() {
    let mesh = rack(&teeth(), None);
    let Layered { spec, offset, .. } = recognize_layers(&mesh, Reads::Walls, &Kept::default(), &Budget::unlimited()).expect("layers");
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
    assert!(recognize_layers(&rack(&teeth(), Some(&row)), Reads::Walls, &Kept::default(), &Budget::unlimited()).is_none());
}

#[test]
fn leaves_files_of_several_bodies_alone() {
    let mut mesh = rack(&teeth(), None);
    let more = mesh.triangles.iter().map(|t| t.map(|p| [p[0] + 100.0, p[1], p[2]])).collect::<Vec<_>>();
    mesh.triangles.extend(more);
    assert!(recognize_layers(&Mesh::new(mesh.triangles), Reads::Walls, &Kept::default(), &Budget::unlimited()).is_none());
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
    assert!(recognize_layers(&rack(&teeth(), None), Reads::Walls, &Kept::default(), &Budget::new(100, || true)).is_none());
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

/// A rectangle about `middle` with corners rounded by `r`, `n` steps each; sharp where `r` is 0.
fn rounded(middle: P2, size: P2, r: f64, n: usize) -> Vec<P2> {
    let (x, y) = (size[0] / 2.0 - r, size[1] / 2.0 - r);
    let corners = [[x, y], [-x, y], [-x, -y], [x, -y]].map(|c| [middle[0] + c[0], middle[1] + c[1]]);
    if r == 0.0 {
        return corners.to_vec();
    }
    let turned = corners.iter().enumerate();
    turned
        .flat_map(|(k, c)| {
            let from = PI / 2.0 * k as f64;
            let mut corner = arc(*c, r, from, PI / 2.0, n);
            corner.push([c[0] + r * (from + PI / 2.0).cos(), c[1] + r * (from + PI / 2.0).sin()]);
            corner
        })
        .collect()
}

/// Walls between the rings `low` and `high`, corner for corner; the material inside them, or outside
/// with `opening`.
fn leaning_walls(out: &mut Vec<[Vec3; 3]>, low: &[P2], high: &[P2], [from, to]: [f64; 2], opening: bool) {
    let n = low.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = ([low[i][0], low[i][1], from], [low[j][0], low[j][1], from]);
        let (c, d) = ([high[j][0], high[j][1], to], [high[i][0], high[i][1], to]);
        out.extend([[a, b, c], [a, c, d]].map(|[p, q, r]| if opening { [p, r, q] } else { [p, q, r] }));
    }
}

/// Outlines with an opening each, `[outline, opening]` at every height, walls between them.
fn through(sections: &[([Vec<P2>; 2], f64)]) -> Mesh {
    let mut out = Vec::new();
    for pair in sections.windows(2) {
        let ((low, from), (high, to)) = (&pair[0], &pair[1]);
        leaning_walls(&mut out, &low[0], &high[0], [*from, *to], false);
        leaning_walls(&mut out, &low[1], &high[1], [*from, *to], true);
    }
    for (([outline, opening], h), up) in [(&sections[0], false), (&sections[sections.len() - 1], true)] {
        for [a, b, c] in triangulate(outline, std::slice::from_ref(opening)) {
            out.push(if up { [a, b, c] } else { [a, c, b] }.map(|p| [p[0], p[1], *h]));
        }
    }
    Mesh::new(out)
}

fn with_sides(mesh: &Mesh) -> Option<StackSpec> {
    recognize_layers(mesh, Reads::Cuts, &Kept::default(), &Budget::unlimited()).map(|l| l.spec)
}

const MIDDLE: P2 = [20.0, 15.0];

/// A plate with a bevel round its outline and a window that widens in the same layer.
fn bevelled_plate(high: Vec<P2>) -> Mesh {
    let window = |w: f64| rounded(MIDDLE, [w, w], 0.0, 1);
    let plate = |r: Vec<P2>, w: f64| [r, window(w)];
    let low = rounded(MIDDLE, [40.0, 30.0], 5.0, 12);
    through(&[(plate(low.clone(), 8.0), 0.0), (plate(low, 8.0), 5.0), (plate(high, 12.0), 7.0)])
}

fn names(spec: &StackSpec) -> (Vec<String>, String) {
    let design = spec.to_design_on("part", [0.0; 3], Axis::Z);
    (design.features.iter().map(|f| f.name.clone()).collect(), design.to_json())
}

#[test]
fn reads_a_bevel_all_round_as_a_drafted_layer() {
    let mesh = bevelled_plate(rounded(MIDDLE, [36.0, 26.0], 3.0, 12));
    let spec = with_sides(&mesh).expect("layers");
    let bands: Vec<(f64, f64, bool)> = spec.bands.iter().map(|b| (b.from, b.to, b.top.is_some())).collect();
    assert_eq!(bands, [(0.0, 5.0, false), (5.0, 7.0, true)]);
    let top = spec.bands[1].top.as_ref().expect("another section at its end");
    assert_eq!((top.outline.len(), top.cutouts[0].len()), (8, 4), "arcs stay arcs");
    assert!((spec.volume() - mesh.volume()).abs() < 2e-3 * mesh.volume(), "{} for {}", spec.volume(), mesh.volume());

    // Both change evenly: an extrusion with a draft each, 45° in and 45° out.
    let (names, json) = names(&spec);
    assert!(["Extrude2", "Cutout2"].iter().all(|n| names.iter().any(|m| m == n)), "{names:?}");
    assert!(json.contains("extrude_z2_taper") && json.contains("cutout_2_taper"), "{json}");
    assert!(!json.contains("loft"));
}

#[test]
fn writes_a_bevel_of_two_widths_as_a_loft() {
    // 2 mm in along X, 1 mm along Y: sharp corners, or the arcs would be no circles.
    let window = || rounded(MIDDLE, [8.0, 8.0], 0.0, 1);
    let outline = |w: f64, d: f64| [rounded(MIDDLE, [w, d], 0.0, 1), window()];
    let mesh = through(&[(outline(40.0, 30.0), 0.0), (outline(40.0, 30.0), 5.0), (outline(36.0, 28.0), 7.0)]);
    let spec = with_sides(&mesh).expect("layers");
    assert!((spec.volume() - mesh.volume()).abs() < 1e-6 * mesh.volume(), "{} for {}", spec.volume(), mesh.volume());
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        let json = spec.to_design_on("part", [0.0; 3], axis).to_json();
        assert!(json.contains("\"loft\"") && json.contains("\"placed\"") && json.contains("outline_2_top"), "{json}");
    }
}

#[test]
fn drafted_posts_taper() {
    let base = rectangle([0.0, 0.0], [60.0, 20.0]);
    let posts = [
        (rounded([15.0, 10.0], [12.0, 10.0], 0.0, 1), rounded([15.0, 10.0], [10.0, 8.0], 0.0, 1)),
        (rounded([45.0, 10.0], [16.0, 12.0], 5.0, 12), rounded([45.0, 10.0], [12.0, 8.0], 3.0, 12)),
    ];
    let mut out: Vec<[Vec3; 3]> = triangulate(&base, &[]).into_iter().map(|[a, b, c]| [a, c, b].map(|p| [p[0], p[1], 0.0])).collect();
    let feet: Vec<Vec<P2>> = posts.iter().map(|p| p.0.clone()).collect();
    out.extend(triangulate(&base, &feet).into_iter().map(|t| t.map(|p| [p[0], p[1], 5.0])));
    walls(&mut out, &base, 0.0, 5.0, None);
    for (low, high) in &posts {
        leaning_walls(&mut out, low, high, [5.0, 11.0], false);
        out.extend(triangulate(high, &[]).into_iter().map(|t| t.map(|p| [p[0], p[1], 11.0])));
    }
    let mesh = Mesh::new(out);
    let spec = with_sides(&mesh).expect("layers");
    let top = spec.bands[1].top.as_ref().expect("both posts lean");
    let mut radii: Vec<f64> = spec.bands[1].arcs.iter().chain(&top.arcs).flatten().flatten().map(|a| a.r).collect();
    radii.sort_by(f64::total_cmp);
    let read = [[3.0; 4], [5.0; 4]].concat();
    assert!(radii.len() == 8 && radii.iter().zip(read).all(|(a, b)| (a - b).abs() < 1e-3), "{radii:?}");
    let (names, json) = names(&spec);
    assert!(names.iter().any(|n| n == "Extrude2Island1"), "{names:?}");
    assert!(json.contains("extrude_z2_taper") && json.contains("island_2_1_taper"), "{json}");
}

/// In a file of several bodies a loft follows its own sketches and parameters.
#[test]
fn a_loft_in_a_second_body_names_its_own_sketches() {
    let outline = |w: f64, d: f64| [rounded(MIDDLE, [w, d], 0.0, 1), rounded(MIDDLE, [8.0, 8.0], 0.0, 1)];
    let mesh = through(&[(outline(40.0, 30.0), 0.0), (outline(40.0, 30.0), 5.0), (outline(36.0, 28.0), 7.0)]);
    let one = with_sides(&mesh).expect("layers").to_design_on("part", [0.0; 3], Axis::Z);
    let mut both = DesignBuilder::new("").build();
    both.append(one.clone(), "Body1");
    both.append(one.clone(), "Body2");
    let second = &both.features[one.features.len()..];
    let mut lofts = 0;
    for f in second {
        if let FeatureKind::Loft { sections, .. } = &f.kind {
            lofts += 1;
            for section in sections {
                let sketch = second.iter().find(|s| s.id == section.sketch).expect("its own sketch");
                let FeatureKind::Sketch { plane: Plane::Placed { origin, .. }, .. } = &sketch.kind else { panic!("{sketch:?}") };
                assert!(origin[2].contains("body2_"), "{origin:?}");
            }
        }
    }
    assert_eq!(lofts, 1);
}

/// Rounded to micrometres, the sides of a drafted outline seem to move by different amounts: they are
/// still one draft of 3°.
#[test]
fn a_draft_off_by_micrometres_is_one_round_angle() {
    let by = 10.0 * 3.0_f64.to_radians().tan();
    let micron = |r: Vec<P2>| r.into_iter().map(|p| p.map(|c| (c * 1e3).round() / 1e3)).collect::<Vec<P2>>();
    let window = || rounded(MIDDLE, [4.0, 4.0], 0.0, 1);
    let low = micron(rounded(MIDDLE, [36.0, 26.0], 4.0, 12));
    let high = micron(rounded(MIDDLE, [36.0 - 2.0 * by, 26.0 - 2.0 * by], 4.0 - by, 12));
    let mesh = through(&[([low, window()], 0.0), ([high, window()], 10.0)]);
    let design = with_sides(&mesh).expect("a layer").to_design_on("part", [0.0; 3], Axis::Z);
    let taper = design.params.iter().find(|p| p.name == "extrude_z1_taper").expect("a draft");
    assert_eq!(taper.expr, "-3 deg");
    assert!(!design.to_json().contains("\"loft\""));
}

/// Sides that turn on the way up are no walls ruled between two like outlines.
#[test]
fn refuses_a_layer_that_twists() {
    let low = rounded(MIDDLE, [36.0, 26.0], 0.0, 1);
    let twisted = low.iter().map(|p| {
        let (sin, cos) = 0.2_f64.sin_cos();
        let q = [p[0] - MIDDLE[0], p[1] - MIDDLE[1]];
        [MIDDLE[0] + 0.7 * (q[0] * cos - q[1] * sin), MIDDLE[1] + 0.7 * (q[0] * sin + q[1] * cos)]
    });
    let window = || rounded(MIDDLE, [4.0, 4.0], 0.0, 1);
    let mesh = through(&[([low.clone(), window()], 0.0), ([twisted.collect(), window()], 7.0)]);
    assert!(with_sides(&mesh).is_none());
}

/// Where a bevelled layer's opening stays the same, both ends have the very same corners.
#[test]
fn an_opening_that_stays_the_same_is_read_once() {
    let bore = || arc(MIDDLE, 4.0, 0.0, 2.0 * PI, 48);
    let low = rounded(MIDDLE, [40.0, 30.0], 5.0, 12);
    let high = rounded(MIDDLE, [36.0, 26.0], 3.0, 12);
    let mesh = through(&[([low.clone(), bore()], 0.0), ([low, bore()], 5.0), ([high, bore()], 7.0)]);
    let spec = with_sides(&mesh).expect("layers");
    let sum = spec.volume();
    assert!((sum - mesh.volume()).abs() < 0.01 * sum);
    assert_eq!(spec.holes.len(), 1, "one hole through both layers: {:?}", spec.holes);
}

#[test]
fn a_round_layer_is_one_circle_wherever_its_facets_start() {
    // Starting 7/64 of a facet off, no corner lies where the two halves meet.
    let disc = |r: f64| -> Vec<P2> {
        (0..64).map(|i| (2.0 * PI * (f64::from(i) + 7.0 / 64.0) / 64.0).sin_cos()).map(|(s, c)| [11.0 + r * c, 11.0 + r * s]).collect()
    };
    let mesh = crate::synth::stack(&[(rectangle([0.0, 0.0], [22.0, 22.0]), 0.0, 3.0), (disc(9.0), 3.0, 8.0)], &[], 16, [0.0; 3]);
    let band = layers(&mesh).bands.pop().expect("the round layer");
    let [Some(a), Some(b)] = band.arcs[0][..] else { panic!("{:?}", band.arcs) };
    assert_eq!((a.centre, a.r), (b.centre, b.r));
    assert_eq!(band.outline.iter().map(|p| distance(*p, a.centre)).collect::<Vec<_>>(), [a.r, a.r]);
}
