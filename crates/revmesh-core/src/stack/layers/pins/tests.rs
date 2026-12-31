use std::f64::consts::PI;

use super::Tip;
use crate::budget::Budget;
use crate::combined::silhouette::P2;
use crate::mesh::{Mesh, Vec3};
use crate::recognize::{Axis, SideShape};
use crate::rim_core::RimKind;
use crate::stack::layers::{Kept, Layered, Reads, recognize_layers};
use crate::synth::{prism, triangulate};

/// Where the part's lowest corner lies in the file.
const CORNER: Vec3 = [-7.0, 3.0, 50.0];

fn circle(centre: P2, r: f64) -> Vec<P2> {
    let at = |i: usize| (2.0 * PI * i as f64 / 64.0).sin_cos();
    (0..64).map(at).map(|(s, c)| [centre[0] + r * c, centre[1] + r * s]).collect()
}

/// A lug 12 x 20 x 10 mm beside a wall 20 mm high with a bore through it at 13 mm, and on the lug, round
/// (6, 9), a pin turned to `profile`: (radius, height over the lug) from its foot to its end.
fn leaf(profile: &[P2]) -> Mesh {
    let outline = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [20.0, 20.0], [20.0, 10.0], [0.0, 10.0]];
    let flat = prism(&outline, &[circle([25.0, 13.0], 1.5)], 12.0, [0.0; 3]);
    let mut out: Vec<[Vec3; 3]> = flat.triangles.iter().map(|t| t.map(|p| [p[2], p[0], p[1]])).collect();
    out.retain(|t| t.iter().any(|p| (p[2] - 10.0).abs() > 1e-9));
    let ring = |r: f64| circle([6.0, 9.0], r);
    for t in triangulate(&[[0.0, 0.0], [12.0, 0.0], [12.0, 20.0], [0.0, 20.0]], &[ring(profile[0][0])]) {
        out.push(t.map(|p| [p[0], p[1], 10.0]));
    }
    for w in profile.windows(2) {
        let (low, high) = (ring(w[0][0]), ring(w[1][0]));
        for i in 0..64 {
            let j = (i + 1) % 64;
            let at = |p: P2, h: f64| [p[0], p[1], 10.0 + h];
            let (a, b, c, d) = (at(low[i], w[0][1]), at(low[j], w[0][1]), at(high[j], w[1][1]), at(high[i], w[1][1]));
            out.extend([[a, b, c], [a, c, d]]);
        }
    }
    let [r, h] = profile[profile.len() - 1];
    for t in triangulate(&ring(r), &[]) {
        out.push(t.map(|p| [p[0], p[1], 10.0 + h]));
    }
    Mesh::new(out.iter().map(|t| t.map(|p| [0, 1, 2].map(|k| p[k] + CORNER[k]))).collect())
}

fn read(mesh: &Mesh) -> Option<Layered> {
    recognize_layers(mesh, Reads::Cuts, &Kept::default(), &Budget::unlimited())
}

fn pins(found: &Layered) -> Vec<SideShape> {
    found.spec.sides.iter().map(|s| s.shape.clone()).filter(|s| matches!(s, SideShape::Pin { .. })).collect()
}

const PIN: SideShape = SideShape::Pin { from: [6.0, 9.0, 10.0], dir: [0.0, 0.0, 1.0], r: 3.0, neck: 1.0, top_r: 1.5, len: 2.0 };

#[test]
fn reads_a_pin_with_a_conical_tip_beside_a_bore() {
    let mesh = leaf(&[[3.0, 0.0], [3.0, 1.0], [1.5, 3.0]]);
    let found = read(&mesh).expect("a leaf with a pin");
    assert_eq!((pins(&found), found.offset, found.rims.len()), (vec![PIN], CORNER, 0));
    assert_eq!(found.spec.sides.len(), 2, "the pin and the bore: {:?}", found.spec.sides);
    let heights: Vec<[f64; 2]> = found.spec.bands.iter().map(|b| [b.from, b.to]).collect();
    assert_eq!(heights, [[0.0, 10.0], [10.0, 20.0]], "no layer ends at the pin");
    assert!(found.spec.bands[1].islands.is_empty(), "the pin is no part of the layers");
    assert!((found.spec.volume() / mesh.volume() - 1.0).abs() < 2e-3);
}

/// A cone turned so coarsely that its true circles hold more than 1% above the mesh's volume stays unread: the
/// rest alone matches, the whole part does not.
#[test]
fn a_pin_too_coarse_for_the_whole_part_is_refused() {
    let on_plate = |corners: usize| {
        let ring = |r: f64| -> Vec<P2> {
            let at = |i: usize| (2.0 * PI * i as f64 / corners as f64).sin_cos();
            (0..corners).map(at).map(|(s, c)| [15.0 + r * c, 10.0 + r * s]).collect()
        };
        let (plate, foot, end) = ([[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]], ring(5.0), ring(3.0));
        let mut out = prism(&plate, &[], 0.1, [0.0; 3]).triangles;
        out.retain(|t| t.iter().any(|p| p[2] < 0.05));
        let level = |out: &mut Vec<[Vec3; 3]>, faces: Vec<[P2; 3]>, h: f64| out.extend(faces.iter().map(|t| t.map(|p| [p[0], p[1], h])));
        level(&mut out, triangulate(&plate, std::slice::from_ref(&foot)), 0.1);
        level(&mut out, triangulate(&end, &[]), 8.1);
        for i in 0..corners {
            let j = (i + 1) % corners;
            let at = |p: P2, h: f64| [p[0], p[1], h];
            let (a, b, c, d) = (at(foot[i], 0.1), at(foot[j], 0.1), at(end[j], 8.1), at(end[i], 8.1));
            out.extend([[a, b, c], [a, c, d]]);
        }
        Mesh::new(out)
    };
    let fine = on_plate(64);
    let found = read(&fine).expect("a plate with a pin");
    assert_eq!(pins(&found).len(), 1);
    assert!(crate::check::volume_matches(found.spec.volume(), fine.volume()));
    assert!(read(&on_plate(16)).is_none_or(|l| pins(&l).is_empty()), "its cone holds 2% more than its facets");
}

/// A pin follows the layer it stands on, up or down, whatever length that gets.
#[test]
fn a_pin_stands_on_its_layer() {
    let mesh = leaf(&[[3.0, 0.0], [3.0, 1.0], [1.5, 3.0]]);
    let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0], -p[1], -p[2]])).collect());
    for (mesh, level) in [(mesh, "extrude_z1_len"), (turned, "extrude_z2_0 - extrude_z1_0")] {
        let design = read(&mesh).expect("a leaf with a pin").spec.to_design_on("part", [0.0; 3], Axis::Z);
        let foot = design.params.iter().find(|p| p.name == "pin_1_z").expect("its foot");
        assert_eq!(foot.expr, level);
    }
}

#[test]
fn reads_one_pointing_down() {
    let mesh = leaf(&[[3.0, 0.0], [3.0, 1.0], [1.5, 3.0]]);
    let turned = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0], -p[1], -p[2]])).collect());
    let found = read(&turned).expect("a leaf with a pin");
    let [SideShape::Pin { from, dir, neck, .. }] = pins(&found)[..] else { panic!("{:?}", found.spec.sides) };
    assert_eq!((from, dir[2], neck), ([6.0, 21.0, 10.0], -1.0, 1.0));
}

#[test]
fn a_rounded_nose_is_a_round_on_the_pins_edge_where_the_part_lies() {
    let tip = Tip { centre: [6.0, 9.0], wide: [1.0, 3.0], end: [3.0, 1.5], nose: 0.5 };
    // The round touches the cone and ends level.
    let (centre, from) = tip.round();
    let mut profile = vec![[3.0, 0.0], [3.0, 1.0]];
    let lean = (from - centre[0]).atan2(tip.radius(1.0 + from) - centre[1]);
    for i in 0..=12 {
        let (s, c) = (lean + (PI / 2.0 - lean) * f64::from(i) / 12.0).sin_cos();
        profile.push([centre[1] + 0.5 * c, 1.0 + centre[0] + 0.5 * s]);
    }
    let mesh = leaf(&profile);
    let found = read(&mesh).expect("a leaf with a pin");
    assert_eq!(pins(&found), [PIN]);
    let [nose] = &found.rims[..] else { panic!("{:?}", found.rims) };
    let RimKind::Round { radius } = nose.kind else { panic!("{nose:?}") };
    assert!((radius - 0.5).abs() < 0.01 && nose.face_up && !nose.concave, "{nose:?}");
    for p in nose.sides.iter().flatten() {
        assert!((p[2] - 63.0).abs() < 1e-3 && ((p[0] + 1.0).hypot(p[1] - 12.0) - 1.5).abs() < 1e-3, "{p:?}");
    }
    let volume = found.spec.volume() + nose.volume;
    assert!((volume / mesh.volume() - 1.0).abs() < 2e-3);
    // The second try after a failed one leaves the layers' rounds out, this one with them; a sharp tip stays.
    let mut budget = Budget::unlimited();
    budget.leave_layer_rims();
    let again = |mesh: &Mesh| recognize_layers(mesh, Reads::Cuts, &Kept::default(), &budget);
    assert!(again(&mesh).is_none_or(|l| l.rims.is_empty() && pins(&l).is_empty()));
    assert_eq!(again(&leaf(&[[3.0, 0.0], [3.0, 1.0], [1.5, 3.0]])).map(|l| pins(&l)), Some(vec![PIN]));
}

#[test]
fn a_barrel_is_no_pin() {
    let profile: Vec<P2> = std::iter::once([3.0, 0.0])
        .chain((0..=10).map(|i| f64::from(i) / 10.0).map(|s| [3.0 - 1.5 * s + 0.4 * (PI * s).sin(), 1.0 + 2.0 * s]))
        .collect();
    assert!(read(&leaf(&profile)).is_none());
}

#[test]
fn the_nose_ends_level_where_the_cone_would() {
    let tip = Tip { centre: [0.0; 2], wide: [5.0, 3.0], end: [2.0, 1.0], nose: 0.4 };
    let sharp = Tip { nose: 0.0, ..tip };
    let (centre, from) = tip.round();
    assert!((tip.radius(5.0 - from) - sharp.radius(5.0 - from)).abs() < 1e-9, "it leaves the cone without a step");
    assert!((tip.radius(2.0) - centre[1]).abs() < 1e-6 && centre[1] < 1.0);
    let (cone, round) = tip.volumes();
    assert!((cone - PI * (9.0 + 3.0 + 1.0)).abs() < 1e-9);
    assert!(round > 0.0 && round < 0.2, "{round}");
}
