use std::f64::consts::PI;

use super::{Along, FrameCut, clipped, completed, in_a_row, simple, size_of, taken};
use crate::budget::Budget;
use crate::combined::silhouette::P2;
use crate::design::{FeatureKind, Param, Plane};
use crate::mesh::{Mesh, Vec3};
use crate::recognize::{Axis, SideShape, StackSpec};
use crate::stack::layers::{Kept, Reads, recognize_layers};
use crate::synth::{prism, triangulate};

fn circle(centre: P2, r: f64, n: usize) -> Vec<P2> {
    (0..n)
        .map(|i| {
            let (s, c) = (2.0 * PI * i as f64 / n as f64).sin_cos();
            [centre[0] + r * c, centre[1] + r * s]
        })
        .collect()
}

fn rectangle(lo: P2, hi: P2) -> Vec<P2> {
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

/// `outline` and the openings in it, as (Y, Z), run along X for 12 mm: in layers along Z, whatever
/// is round or slanted in it is cut from the side.
fn along_x(outline: &[P2], openings: &[Vec<P2>]) -> Mesh {
    let flat = prism(outline, openings, 12.0, [0.0; 3]);
    Mesh::new(flat.triangles.iter().map(|t| t.map(|p| [p[2], p[0], p[1]])).collect())
}

fn read(mesh: &Mesh) -> Option<StackSpec> {
    recognize_layers(mesh, Reads::Cuts, &Kept::default(), &Budget::unlimited()).map(|l| l.spec)
}

fn spans(spec: &StackSpec) -> Vec<[f64; 2]> {
    spec.bands.iter().map(|b| [b.from, b.to]).collect()
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} for {b}");
}

/// A base with a rib on it, the rib with a bore through it and a bevelled edge.
fn ribbed() -> Mesh {
    let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [30.0, 5.0], [30.0, 21.0], [26.0, 25.0], [10.0, 25.0], [10.0, 5.0], [0.0, 5.0]];
    along_x(&outline, &[circle([18.0, 14.0], 3.0, 48)])
}

#[test]
fn reads_a_bore_and_a_bevel_across_the_layers() {
    let mesh = ribbed();
    assert!(recognize_layers(&mesh, Reads::Walls, &Kept::default(), &Budget::unlimited()).is_none(), "no plain layers");
    let spec = read(&mesh).expect("layers with cuts");
    assert_eq!(spans(&spec), [[0.0, 5.0], [5.0, 25.0]]);
    assert_eq!(spec.sides.len(), 2);
    let bore = spec.sides.iter().find_map(|s| match &s.shape {
        SideShape::Bore { from, dir, r, len } => Some((*from, *dir, *r, *len)),
        _ => None,
    });
    // It runs on into the air on both sides.
    assert_eq!(bore, Some(([-1.0, 18.0, 14.0], [1.0, 0.0, 0.0], 3.0, 14.0)));
    let bevel = spec.sides.iter().find(|s| matches!(s.shape, SideShape::Prism { .. })).expect("a bevel");
    let SideShape::Prism { dir, outline, span, .. } = &bevel.shape else { unreachable!() };
    assert_eq!((*dir, *span), ([1.0, 0.0], [-1.0, 13.0]));
    assert!(outline.contains(&[30.0, 21.0]) && outline.contains(&[26.0, 25.0]), "{outline:?}");
    close(bevel.volume, 12.0 * 8.0, 0.1);
    close(spec.volume(), 12.0 * (200.0 + 400.0 - 8.0 - 9.0 * PI), 2.0);
}

/// Where a brace ends in the wall it holds there is no flat face to show it.
#[test]
fn finds_the_level_a_brace_ends_at() {
    let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [30.0, 5.0], [20.0, 15.0], [20.0, 25.0], [10.0, 25.0], [10.0, 5.0], [0.0, 5.0]];
    let spec = read(&along_x(&outline, &[])).expect("layers");
    assert_eq!(spans(&spec), [[0.0, 5.0], [5.0, 15.0], [15.0, 25.0]]);
    assert_eq!(spec.sides.len(), 1);
    close(spec.volume(), 12.0 * (200.0 + 200.0 + 50.0), 0.1);
}

/// Two cuts that are deepest at different heights: no single height shows the layer whole.
#[test]
fn puts_a_layer_together_from_several_heights() {
    let left = [[0.0, 0.0], [8.0, 0.0], [8.0, 20.0], [4.0, 20.0], [0.0, 10.0]];
    let right = [[8.0, 0.0], [32.0, 0.0], [40.0, 10.0], [40.0, 20.0], [30.0, 20.0], [30.0, 16.0], [8.0, 16.0]];
    // One outline: bevelled at the upper left and at the lower right, a step in the middle.
    let outline = [left[0], right[1], right[2], right[3], right[4], right[5], right[6], left[2], left[3], left[4]];
    let spec = read(&along_x(&outline, &[])).expect("layers");
    assert_eq!(spans(&spec), [[0.0, 16.0], [16.0, 20.0]]);
    assert_eq!(spec.bands[0].outline.iter().map(|p| p[1]).fold(0.0, f64::max), 40.0);
    let area = 20.0 * 40.0 - 4.0 * 22.0 - 4.0 * 10.0 / 2.0 - 8.0 * 10.0 / 2.0;
    close(spec.volume(), 12.0 * area, 0.5);
}

/// A plate with a round opening from `low` to `high` wide, and its walls as `n` facets.
fn sunk(low: f64, high: f64, cone: [f64; 2], n: usize) -> Mesh {
    let outer = rectangle([0.0, 0.0], [30.0, 20.0]);
    let (narrow, wide) = (circle([12.0, 9.0], low, n), circle([12.0, 9.0], high, n));
    let mut out = Vec::new();
    for [a, b, c] in triangulate(&outer, std::slice::from_ref(&narrow)) {
        out.push([a, c, b].map(|p| [p[0], p[1], 0.0]));
    }
    for t in triangulate(&outer, std::slice::from_ref(&wide)) {
        out.push(t.map(|p| [p[0], p[1], cone[1]]));
    }
    let mut wall = |lower: &[P2], z: f64, upper: &[P2], to: f64, inward: bool| {
        for i in 0..lower.len() {
            let j = (i + 1) % lower.len();
            let (a, b) = ([lower[i][0], lower[i][1], z], [lower[j][0], lower[j][1], z]);
            let (c, d) = ([upper[j][0], upper[j][1], to], [upper[i][0], upper[i][1], to]);
            for t in [[a, b, c], [a, c, d]] {
                out.push(if inward { [t[0], t[2], t[1]] } else { t });
            }
        }
    };
    wall(&outer, 0.0, &outer, cone[1], false);
    wall(&narrow, 0.0, &narrow, cone[0], true);
    wall(&narrow, cone[0], &wide, cone[1], true);
    Mesh::new(out)
}

#[test]
fn reads_a_countersink() {
    let mesh = sunk(2.0, 4.0, [6.0, 8.0], 64);
    let spec = read(&mesh).expect("a sunk hole");
    assert_eq!((spans(&spec), spec.holes.len(), spec.sides.len()), (vec![[0.0, 8.0]], 1, 1));
    let SideShape::Cone { from, dir, r, top_r, len } = spec.sides[0].shape else { panic!("{:?}", spec.sides) };
    // Past the plate's face, and into the bore: 45° on either side.
    assert_eq!((dir, r + 0.0, from), ([0.0, 0.0, -1.0], 5.0, [12.0, 9.0, 9.0]));
    close(r - top_r, len, 1e-9);
    assert!(top_r > 0.0 && top_r < 2.0, "{top_r}");
    let cone = PI * 2.0 / 3.0 * (4.0 + 8.0 + 16.0);
    close(spec.volume(), 4800.0 - PI * 4.0 * 6.0 - cone, 1.0);
    // Upside down the narrow end is above.
    let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0], -p[1], -p[2]])).collect());
    let spec = read(&turned).expect("a sunk hole");
    assert!(matches!(spec.sides[0].shape, SideShape::Cone { dir: [0.0, 0.0, 1.0], .. }), "{:?}", spec.sides);
}

/// A cone standing out of the layers is no cut into them, but a pin without a neck.
#[test]
fn a_tapered_post_is_a_pin() {
    let base = rectangle([0.0, 0.0], [30.0, 20.0]);
    let (foot, top) = (circle([12.0, 9.0], 5.0, 48), circle([12.0, 9.0], 3.0, 48));
    let mut out: Vec<[Vec3; 3]> = prism(&base, &[], 4.0, [0.0; 3]).triangles;
    out.retain(|t| !t.iter().all(|p| p[2] > 3.0));
    out.extend(triangulate(&base, std::slice::from_ref(&foot)).into_iter().map(|t| t.map(|p| [p[0], p[1], 4.0])));
    out.extend(triangulate(&top, &[]).into_iter().map(|t| t.map(|p| [p[0], p[1], 12.0])));
    for i in 0..foot.len() {
        let j = (i + 1) % foot.len();
        let at = |p: P2, z: f64| [p[0], p[1], z];
        out.push([at(foot[i], 4.0), at(foot[j], 4.0), at(top[j], 12.0)]);
        out.push([at(foot[i], 4.0), at(top[j], 12.0), at(top[i], 12.0)]);
    }
    let spec = read(&Mesh::new(out)).expect("a plate and a post");
    assert_eq!((spans(&spec), spec.sides.len()), (vec![[0.0, 4.0]], 1));
    let cone = SideShape::Pin { from: [12.0, 9.0, 4.0], dir: [0.0, 0.0, 1.0], r: 5.0, neck: 0.0, top_r: 3.0, len: 8.0 };
    assert_eq!(spec.sides[0].shape, cone);
}

/// A roof round all over leaves no layer to cut from.
#[test]
fn refuses_a_round_roof() {
    let mut outline = vec![[0.0, 0.0], [20.0, 0.0]];
    outline.extend(circle([10.0, 5.0], 10.0, 64).into_iter().take(33));
    assert!(read(&along_x(&outline, &[])).is_none());
}

/// A snap ridge along a wall: half a cylinder that stands out of it.
#[test]
fn reads_a_ridge_along_a_wall_as_the_cuts_above_and_below_it() {
    let mut outline = vec![[0.0, 0.0], [20.0, 0.0]];
    outline.extend(circle([20.0, 6.0], 1.0, 32).into_iter().cycle().skip(24).take(17));
    outline.extend([[20.0, 15.0], [0.0, 15.0]]);
    let mesh = along_x(&outline, &[]);
    let spec = read(&mesh).expect("layers and two cuts");
    assert_eq!(spans(&spec), [[0.0, 5.0], [5.0, 7.0], [7.0, 15.0]]);
    assert_eq!(spec.sides.len(), 2, "{:?}", spec.sides);
    close(spec.volume(), mesh.volume(), 1.0);
}

/// Two walls of a recess and its floor, its other sides levels: it runs square to the floor.
#[test]
fn reads_a_recess_of_upright_faces_only() {
    let quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| [[a, b, c], [a, c, d]];
    let facets: Vec<[[f64; 3]; 3]> = [
        quad([10.0, 2.0, 0.0], [10.0, 8.0, 0.0], [10.0, 8.0, 4.0], [10.0, 2.0, 4.0]),
        quad([10.0, 2.0, 0.0], [10.0, 2.0, 4.0], [12.0, 2.0, 4.0], [12.0, 2.0, 0.0]),
        quad([10.0, 8.0, 0.0], [12.0, 8.0, 0.0], [12.0, 8.0, 4.0], [10.0, 8.0, 4.0]),
    ]
    .concat();
    let Some((super::FrameCut::Prism { along, ring, span, .. }, _)) = super::prism(&facets, &[], 1e-3) else { panic!("no cut") };
    assert_eq!((along.dir, ring.len(), span), ([1.0, 0.0], 4, [10.0, 12.0]));
    close(super::area2(&ring) / 2.0, 24.0, 1e-9);
}

/// The value of `expr`, sums and differences of millimetres and `params`, those in `set` with another value.
fn value_of(expr: &str, params: &[Param], set: &[(&str, f64)]) -> f64 {
    let mut sign = 1.0;
    let mut sum = 0.0;
    for word in expr.split(' ') {
        match word {
            "+" => sign = 1.0,
            "-" => sign = -1.0,
            "mm" => {}
            _ => {
                sum += sign
                    * word.parse().unwrap_or_else(|_| {
                        let param = params.iter().find(|p| p.name == word).unwrap_or_else(|| panic!("{word} in {params:?}"));
                        set.iter().find(|s| s.0 == word).map_or_else(|| value_of(&param.expr, params, set), |s| s.1)
                    });
            }
        }
    }
    sum
}

/// The design cuts the same place whichever way the part stands.
#[test]
fn writes_the_cuts_where_they_are_along_each_axis() {
    let mesh = ribbed();
    for axis in Axis::ALL {
        let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| axis.unrotate(p))).collect());
        let spec = read(&Mesh::new(turned.triangles.iter().map(|t| t.map(|p| axis.rotate(p))).collect())).expect("layers");
        let design = spec.to_design_on("", [0.0; 3], axis);
        let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("json");
        let value = |name: &str| value_of(name, &design.params, &[]);
        let from = axis.unrotate([-1.0, 18.0, 14.0]);
        assert_eq!(["x", "y", "z"].map(|l| value(&format!("side_hole_1_{l}"))), from, "{axis:?}");
        assert_eq!((value("side_hole_1_d"), value("side_hole_1_len")), (6.0, 14.0));
        // The bevel's sketch, back in the frame, has the bevel's corners.
        let features = json["features"].as_array().expect("features");
        let sketch = features.iter().find(|f| f["name"] == "SideCut1Sketch").expect("the bevel's sketch");
        let across = axis.unrotate([1.0, 0.0, 0.0]);
        let plane = Axis::ALL.into_iter().find(|a| across[a.index()].abs() > 0.5).expect("an axis");
        // The level it is drawn from, the top of the part, which the bevel is open to.
        let level = value(sketch["plane"]["origin"][axis.index()].as_str().expect("a level"));
        close(level, 25.0, 1e-9);
        let corners: Vec<Vec3> = sketch["sketch"]["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(|p| [0, 1].map(|k| p["pos"][k].as_f64().expect("a coordinate")))
            .map(|p| axis.rotate(plane.unrotate([p[0], p[1], 0.0])))
            .map(|p| [p[0], p[1], p[2] + level])
            .collect();
        for wanted in [[30.0, 21.0], [26.0, 25.0]] {
            assert!(corners.iter().any(|c| (c[1] - wanted[0]).hypot(c[2] - wanted[1]) < 1e-6), "{axis:?}: {corners:?}");
        }
        assert!(features.iter().any(|f| f["name"] == "SideHole1" && f["type"] == "cylinder"));
        // It starts where the part's side is, a millimetre out.
        let ends = [-1.0, 13.0].map(|t: f64| axis.unrotate([t, 0.0, 0.0])[plane.index()]);
        close(value("side_cut_1_0"), ends[0].min(ends[1]), 1e-9);
        close(value("side_cut_1_len"), 14.0, 1e-9);
    }
}

/// A cut keeps its place in its layer when a layer gets another length: a bore the one to the end it is
/// nearer to, a bevel the one to the top it is open to.
#[test]
fn the_cuts_follow_their_layer() {
    for axis in Axis::ALL {
        let design = read(&ribbed()).expect("layers").to_design_on("", [0.0; 3], axis);
        let a = axis.letter().to_ascii_lowercase();
        let (lower, upper) = (format!("extrude_{a}1_len"), format!("extrude_{a}2_len"));
        let bore = format!("side_hole_1_{a}");
        let top = design
            .features
            .iter()
            .find_map(|f| match &f.kind {
                FeatureKind::Sketch { plane: Plane::Placed { origin, .. }, .. } => Some(origin[axis.index()].clone()),
                _ => None,
            })
            .expect("the bevel's plane");
        let at = |set: &[(&str, f64)]| [&bore, &top].map(|e| value_of(e, &design.params, set));
        assert_eq!(at(&[]), [14.0, 25.0]);
        assert_eq!(at(&[(&lower, 8.0)]), [17.0, 28.0]);
        assert_eq!(at(&[(&upper, 30.0)]), [14.0, 35.0]);
    }
}

/// The ribbed part turned about the axis, its corners rounded as an STL file holds them.
fn slanted(degrees: f64) -> Mesh {
    let (s, c) = degrees.to_radians().sin_cos();
    let turn = |p: Vec3| [p[0] * c - p[1] * s + 20.0, p[0] * s + p[1] * c, p[2]].map(|v| f64::from(v as f32));
    Mesh::new(ribbed().triangles.iter().map(|t| t.map(turn)).collect())
}

/// A cut may run in any direction across the layers, not only along X and Y.
#[test]
fn reads_a_bevel_running_at_an_angle() {
    let spec = read(&slanted(25.0)).expect("layers with cuts");
    assert_eq!(spans(&spec), [[0.0, 5.0], [5.0, 25.0]]);
    let (dir, side, outline) = spec
        .sides
        .iter()
        .find_map(|s| match &s.shape {
            SideShape::Prism { dir, side, outline, .. } => Some((*dir, *side, outline)),
            _ => None,
        })
        .expect("a bevel");
    close((dir[1] / dir[0]).atan().to_degrees(), 25.0, 1e-3);
    close(spec.volume(), 12.0 * (200.0 + 400.0 - 8.0 - 9.0 * PI), 2.0);
    // Walls of both layers lie in one plane, and the cut's walls in theirs, to the last digit.
    let across = |p: &P2, d: P2| p[0] * d[0] + p[1] * d[1];
    for (d, of_the_cut) in [(dir, false), (side, true)] {
        let mut places: Vec<f64> = spec.bands.iter().flat_map(|b| b.outline.iter().map(|p| across(p, d))).collect();
        if of_the_cut {
            places.extend(outline.iter().map(|p| p[0]));
        }
        places.sort_by(f64::total_cmp);
        assert!(places.windows(2).all(|w| w[1] - w[0] < 1e-12 || w[1] - w[0] > 0.1), "{places:?}");
    }
    // It is drawn on a plane of its own.
    let json: serde_json::Value = serde_json::from_str(&spec.to_design_on("", [0.0; 3], Axis::Z).to_json()).expect("json");
    let features = json["features"].as_array().expect("features");
    let sketch = features.iter().find(|f| f["name"] == "SideCut1Sketch").expect("the bevel's sketch");
    assert_eq!(sketch["plane"]["type"], "placed", "{}", sketch["plane"]);
    assert_eq!(sketch["plane"]["y_dir"], serde_json::json!([0.0, 0.0, 1.0]));
    for (k, v) in [side[0], side[1], 0.0].into_iter().enumerate() {
        close(sketch["plane"]["x_dir"][k].as_f64().expect("a number"), v, 1e-12);
    }
}

/// An export may leave a level a few micrometres higher on one side: no cut, and no refusal.
#[test]
fn a_step_of_micrometres_in_a_level_is_no_cut() {
    let step = 0.004;
    let outline = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 5.0],
        [30.0, 5.0],
        [30.0, 21.0],
        [26.0, 25.0],
        [10.0, 25.0],
        [10.0, 5.0 + step],
        [0.0, 5.0 + step],
    ];
    let spec = read(&along_x(&outline, &[circle([18.0, 14.0], 3.0, 48)])).expect("layers with cuts");
    assert_eq!((spec.bands.len(), spec.sides.len()), (2, 2));
}

/// The summary names the cuts.
#[test]
fn reports_the_cuts() {
    let spec = read(&ribbed()).expect("layers");
    let one = StackSpec { sides: spec.sides[..1].to_vec(), ..spec.clone() };
    assert!(spec.describe(Axis::Z).contains('2') && spec.describe(Axis::Z) != one.describe(Axis::Z), "{}", spec.describe(Axis::Z));
}

#[test]
fn stops_when_cancelled() {
    assert!(recognize_layers(&ribbed(), Reads::Cuts, &Kept::default(), &Budget::new(100, || true)).is_none());
}

#[test]
fn takes_the_shared_volume_of_two_cuts_once() {
    let ring = [rectangle([0.0, 0.0], [20.0, 20.0])];
    let layers = [super::Layer { from: 0.0, to: 10.0, rings: &ring, top: None }];
    let box_along = |along: usize| FrameCut::Prism {
        along: Along::axis(along),
        ring: rectangle([8.0, 3.0], [12.0, 7.0]),
        posts: Vec::new(),
        span: [-5.0, 25.0],
    };
    let (a, b) = (box_along(0), box_along(1));
    close(taken(&[&a], &layers), 4.0 * 4.0 * 20.0, 1e-6);
    close(taken(&[&a, &b], &layers), 64.0, 1e-6);
    // Outside the layer there is nothing to take.
    assert_eq!(taken(&[&FrameCut::Cone { centre: [5.0, 5.0], low: [11.0, 0.0], high: [14.0, 3.0] }], &layers), 0.0);
    close(taken(&[&FrameCut::Cone { centre: [5.0, 5.0], low: [2.0, 0.0], high: [5.0, 3.0] }], &layers), 9.0 * PI, 0.05);
}

#[test]
fn completes_a_section_with_what_another_height_has() {
    let square = |x: f64, w: f64| rectangle([x, 0.0], [x + w, 10.0]);
    let whole = vec![square(0.0, 10.0), square(20.0, 10.0)];
    let area = |rings: &[Vec<P2>], other: &[Vec<P2>]| size_of(&completed(rings.to_vec(), other, 0.001).expect("rings"));
    // Nothing more, a hair more, a wider reading, a third outline, a bridge, an overlap.
    close(area(&whole, &[square(0.0, 9.0)]), 200.0, 1e-9);
    close(area(&whole, &[square(0.0, 10.02)]), 200.0, 1e-9);
    close(area(&whole, &[square(0.0, 12.0)]), 220.0, 1e-9);
    close(area(&whole, &[square(40.0, 5.0)]), 250.0, 1e-9);
    close(area(&whole, &[square(0.0, 30.0)]), 300.0, 1e-9);
    close(area(&whole, &[square(-5.0, 10.0), square(20.0, 5.0)]), 250.0, 1e-6);
    // A strip that trails hairs along both walls.
    let long = [rectangle([0.0, 0.0], [40.0, 6.4])];
    close(area(&long, &[rectangle([-0.4, -0.002], [40.0, 6.402])]), 40.4 * 6.4, 0.2);
    // An opening filled at the other height.
    let mut hole = circle([5.0, 5.0], 2.0, 24);
    hole.reverse();
    close(area(&[square(0.0, 10.0), hole], &[square(0.0, 10.0)]), 100.0, 1e-9);
}

#[test]
fn puts_the_sides_of_a_profile_in_a_row() {
    let up = [0.0, 1.0];
    // Two sides given in any order and direction, the open space above them.
    let row = in_a_row(&[([5.0, 0.0], [9.0, 0.0], up), ([5.0, 0.0], [0.0, 0.0], up)], 0.01);
    assert_eq!(row, Some((vec![[0.0, 0.0], [5.0, 0.0], [9.0, 0.0]], false)));
    // Two separate lines are no profile.
    assert_eq!(in_a_row(&[([0.0, 0.0], [1.0, 0.0], up), ([5.0, 0.0], [9.0, 0.0], up)], 0.01), None);
    assert!(simple(&rectangle([0.0, 0.0], [1.0, 1.0])));
    assert!(!simple(&[[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]]));
    close(size_of(&[clipped(&rectangle([0.0, 0.0], [4.0, 4.0]), &rectangle([2.0, 2.0], [6.0, 6.0]))]), 4.0, 1e-12);
}

/// A plate with a blind recess, its corners rounded, read along X: only the recess' floor holds the
/// four corners together.
#[test]
fn reads_the_rounded_corners_of_a_recess_one_by_one() {
    let corners = [([26.0, 16.0], 0.0), ([14.0, 16.0], 0.25), ([14.0, 14.0], 0.5), ([26.0, 14.0], 0.75)];
    let recess: Vec<P2> = corners
        .iter()
        .flat_map(|(c, turn)| {
            (0..=12).map(move |i| 2.0 * PI * (turn + 0.25 * f64::from(i) / 12.0)).map(|a| [c[0] + 4.0 * a.cos(), c[1] + 4.0 * a.sin()])
        })
        .collect();
    let outer = rectangle([0.0, 0.0], [40.0, 30.0]);
    let mut flat = Vec::new();
    for [a, b, c] in triangulate(&outer, &[]) {
        flat.push([a, c, b].map(|p| [p[0], p[1], 0.0]));
    }
    flat.extend(triangulate(&outer, std::slice::from_ref(&recess)).into_iter().map(|t| t.map(|p| [p[0], p[1], 6.0])));
    flat.extend(triangulate(&recess, &[]).into_iter().map(|t| t.map(|p| [p[0], p[1], 3.0])));
    for (ring, low) in [(&outer, 0.0), (&recess, 3.0)] {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let (a, b) = if low > 0.0 { (b, a) } else { (a, b) };
            flat.extend([
                [[a[0], a[1], low], [b[0], b[1], low], [b[0], b[1], 6.0]],
                [[a[0], a[1], low], [b[0], b[1], 6.0], [a[0], a[1], 6.0]],
            ]);
        }
    }
    let mesh = Mesh::new(flat.iter().map(|t| t.map(|p| [p[1], p[2], p[0]])).collect());
    let spec = read(&mesh).expect("layers with a recess");
    assert_eq!(spans(&spec), [[0.0, 10.0], [10.0, 14.0], [14.0, 26.0], [26.0, 30.0], [30.0, 40.0]]);
    let round = |s: &crate::recognize::SideCut| matches!(&s.shape, SideShape::Prism { arcs, .. } if arcs.iter().flatten().any(|a| (a.r - 4.0).abs() < 2e-3));
    assert_eq!((spec.sides.len(), spec.sides.iter().filter(|s| round(s)).count()), (4, 4), "{:?}", spec.sides);
    close(spec.volume(), 7200.0 - 3.0 * (20.0 * 10.0 - (4.0 - PI) * 16.0), 1.0);
}

/// A step 12 mm wide with `letter` cut 1 mm into the end at x = 12, around the `post` in it.
fn engraved(letter: &[P2], post: &[P2]) -> Mesh {
    let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [30.0, 30.0], [30.0, 25.0], [0.0, 25.0]];
    let mut out = along_x(&outline, &[circle([35.0, 12.0], 2.0, 48)]).triangles;
    out.retain(|t| t.iter().any(|p| (p[0] - 12.0).abs() > 1e-9));
    let posts: Vec<Vec<P2>> = if post.is_empty() { Vec::new() } else { vec![post.to_vec()] };
    let mut cap = |ring: &[P2], holes: &[Vec<P2>], x: f64| out.extend(triangulate(ring, holes).iter().map(|t| t.map(|p| [x, p[0], p[1]])));
    cap(&outline, &[circle([35.0, 12.0], 2.0, 48), letter.to_vec()], 12.0);
    cap(letter, &posts, 11.0);
    if !post.is_empty() {
        cap(post, &[], 12.0);
    }
    // The letter's own walls face into it, the post's out of it.
    for (ring, facing) in [(letter, true), (post, false)] {
        for i in 0..ring.len() {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            let (p, q) = if facing { (p, q) } else { (q, p) };
            let at = |p: P2, x: f64| [x, p[0], p[1]];
            out.extend([[at(p, 11.0), at(p, 12.0), at(q, 12.0)], [at(p, 11.0), at(q, 12.0), at(q, 11.0)]]);
        }
    }
    Mesh::new(out)
}

const A: [P2; 8] = [[5.0, 5.0], [8.0, 5.0], [9.0, 9.0], [15.0, 9.0], [16.0, 5.0], [19.0, 5.0], [14.0, 20.0], [10.0, 20.0]];
const IN_A: [P2; 3] = [[10.0, 12.0], [14.0, 12.0], [12.0, 17.0]];

#[test]
fn reads_an_engraved_letter_with_what_it_encloses() {
    let mesh = engraved(&A, &IN_A);
    let volume = mesh.volume();
    let spec = read(&mesh).expect("layers with a letter");
    let letters: Vec<_> = spec
        .sides
        .iter()
        .filter_map(|s| match &s.shape {
            SideShape::Prism { outline, posts, span, .. } => {
                Some((outline.len(), posts.iter().map(|p| p.0.len()).collect::<Vec<_>>(), *span))
            }
            _ => None,
        })
        .collect();
    assert_eq!(letters.len(), 1);
    assert_eq!((letters[0].0, &letters[0].1[..]), (8, &[3][..]), "{letters:?}");
    close(letters[0].2[0], 11.0, 1e-9);
    close(spec.volume(), volume, volume * 1e-3);

    // The post is not cut: only the letter's own loop is.
    let design = spec.to_design_on("letter", [0.0; 3], Axis::Z);
    let cut =
        design.features.iter().find(|f| f.name.starts_with("SideCut") && matches!(f.kind, FeatureKind::Extrude { .. })).expect("a cut");
    let FeatureKind::Extrude { profiles: crate::design::Profiles::Curves { loops }, .. } = &cut.kind else { panic!("{:?}", cut.kind) };
    assert_eq!(loops.iter().map(Vec::len).collect::<Vec<_>>(), [8]);
}

#[test]
fn closes_a_ring_across_a_missing_level_side() {
    // A square without its floor, and a post in it: the open space is on the left of each side.
    let piece = |a: P2, b: P2| (a, b, [a[1] - b[1], b[0] - a[0]]);
    let square = [piece([10.0, 0.0], [10.0, 10.0]), piece([10.0, 10.0], [0.0, 10.0]), piece([0.0, 10.0], [0.0, 0.0])];
    let post = [piece([4.0, 4.0], [5.0, 6.0]), piece([5.0, 6.0], [6.0, 4.0]), piece([6.0, 4.0], [4.0, 4.0])];
    let rings = super::rings_of(&[square.as_slice(), &post].concat(), 1e-3).expect("two rings");
    let mut sizes: Vec<(usize, f64)> = rings.iter().map(|r| (r.len(), super::area2(r) / 2.0)).collect();
    sizes.sort_by_key(|s| s.0);
    assert_eq!(sizes, [(3, -2.0), (4, 100.0)]);
    // A side that stands is not made up.
    assert_eq!(super::rings_of(&square[..2], 1e-3), None);
}
