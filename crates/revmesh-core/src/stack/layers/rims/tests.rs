use std::f64::consts::PI;

use super::super::sides::Layer;
use super::super::{Kept, Reads, recognize_layers};
use super::{P2, Rim, take};
use crate::budget::Budget;
use crate::import::{ImportOptions, import_mesh};
use crate::mesh::{Mesh, Vec3};
use crate::recognize::{Axis, rims_fit, rims_in_file};
use crate::rim_core::RimKind;
use crate::synth::triangulate;

const TOL: f64 = 1e-3;

/// How far inside the outline and how high above its foot the corners of a round of radius 1 lie.
fn round() -> Vec<P2> {
    (0..=8).map(|k| (PI / 16.0 * f64::from(k)).sin_cos()).map(|(s, c)| [1.0 - c, s]).collect()
}

fn quad(out: &mut Vec<[Vec3; 3]>, [a, b, c, d]: [Vec3; 4]) {
    out.extend([[a, b, c], [a, c, d]]);
}

fn lid(out: &mut Vec<[Vec3; 3]>, ring: &[P2], h: f64, up: bool) {
    for [a, b, c] in triangulate(ring, &[]) {
        out.push(if up { [a, b, c] } else { [a, c, b] }.map(|p| [p[0], p[1], h]));
    }
}

fn walls(out: &mut Vec<[Vec3; 3]>, low: &[P2], high: &[P2], from: f64, to: f64) {
    for (i, j) in (0..low.len()).map(|i| (i, (i + 1) % low.len())) {
        let at = |p: P2, h: f64| [p[0], p[1], h];
        quad(out, [at(low[i], from), at(low[j], from), at(high[j], to), at(high[i], to)]);
    }
}

/// A plate of 40 x 20 x 8 with a round of radius 1 along its upper edges, and a slot through it from
/// x = 15 to 25 down to z = 5 that takes a piece out of two of them.
fn slotted() -> Mesh {
    let profile = round();
    let mut out = Vec::new();
    let base = [[0.0, 0.0], [15.0, 0.0], [25.0, 0.0], [40.0, 0.0], [40.0, 20.0], [25.0, 20.0], [15.0, 20.0], [0.0, 20.0]];
    lid(&mut out, &base, 0.0, false);
    walls(&mut out, &base, &base, 0.0, 5.0);
    lid(&mut out, &[base[1], base[2], base[5], base[6]], 5.0, true);
    let left = |d: f64| [[d, d], [15.0, d], [15.0, 20.0 - d], [d, 20.0 - d]];
    let right = |d: f64| [[25.0, d], [40.0 - d, d], [40.0 - d, 20.0 - d], [25.0, 20.0 - d]];
    for ring in [&left as &dyn Fn(f64) -> [P2; 4], &right] {
        walls(&mut out, &ring(0.0), &ring(0.0), 5.0, 7.0);
        for w in profile.windows(2) {
            walls(&mut out, &ring(w[0][0]), &ring(w[1][0]), 7.0 + w[0][1], 7.0 + w[1][1]);
        }
        lid(&mut out, &ring(1.0), 8.0, true);
    }
    Mesh::new(out)
}

#[test]
fn reads_a_round_a_slot_has_cut() {
    let mesh = slotted();
    assert!(recognize_layers(&mesh, Reads::Cuts, &Kept::default(), &Budget::unlimited()).is_none(), "cuts alone do not say it");
    let rims = recognize_layers(&mesh, Reads::Rims, &Kept::default(), &Budget::unlimited()).expect("layers with rims").rims;
    assert_eq!(rims.len(), 1);
    let rim = &rims[0];
    assert!(matches!(rim.kind, RimKind::Round { radius } if (radius - 1.0).abs() < TOL), "{:?}", rim.kind);
    // Three sides of each half; the slot's own edges stay sharp, so the tools must not run on.
    assert_eq!(rim.sides.len(), 6);
    assert!(rim.face_up && rim.stops_short);
    assert!(rim.sides.iter().flatten().all(|p| (p[2] - 8.0).abs() < TOL), "{:?}", rim.sides);
    let sharp = 40.0 * 20.0 * 5.0 + 30.0 * 20.0 * 3.0;
    assert!((sharp + rim.volume - mesh.volume()).abs() < 0.1, "{} for {}", sharp + rim.volume, mesh.volume());
}

/// The rims come back in the file's own directions, whichever axis the layers lie along.
#[test]
fn turns_the_rims_back_to_the_file() {
    let flat = slotted();
    for (axis, along) in [(Axis::X, 0), (Axis::Y, 1), (Axis::Z, 2)] {
        let rims = recognize_layers(&flat, Reads::Rims, &Kept::default(), &Budget::unlimited()).expect("layers with rims").rims;
        let rims = rims_in_file(rims, axis).expect("a world axis");
        let level = axis.unrotate([0.0, 0.0, 8.0])[along];
        assert_eq!((rims[0].axis, rims[0].face_up), (along, level > 0.0));
        assert!(rims[0].sides.iter().flatten().all(|p| (p[along] - level).abs() < TOL), "{:?}", rims[0].sides);
    }
}

fn plate() -> [Vec<P2>; 1] {
    [vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]]
}

/// A chamfer of 1 along the plate's front upper edge, from x = 0 to `to`.
fn front(rings: &[Vec<P2>], to: f64) -> (Vec<Rim>, Vec<[Vec3; 3]>) {
    let mut facets = Vec::new();
    quad(&mut facets, [[0.0, 0.0, 4.0], [to, 0.0, 4.0], [to, 1.0, 5.0], [0.0, 1.0, 5.0]]);
    take(&facets, &[Layer { from: 0.0, to: 5.0, rings, top: None }], TOL)
}

#[test]
fn refuses_an_edge_covered_in_part() {
    let rings = plate();
    let layers = [Layer { from: 0.0, to: 5.0, rings: &rings, top: None }];
    let uncut = |_: f64| Vec::new();
    let (all, rest) = front(&rings, 40.0);
    assert_eq!(rest, Vec::<[Vec3; 3]>::new());
    assert_eq!(all[0].written(&layers, &uncut, TOL).expect("a rim").sides, [[[0.0, 0.0, 5.0], [40.0, 0.0, 5.0]]]);
    // Two millimetres left sharp are twice the chamfer's size, and still no whole edge.
    for to in [38.0, 39.5, 3.0] {
        let (most, _) = front(&rings, to);
        assert!(most[0].written(&layers, &uncut, TOL).is_none(), "{to}");
    }
    let (part, _) = front(&rings, 24.0);
    assert!(part[0].written(&layers, &uncut, TOL).is_none(), "the design would run on to the edge's end");
    // Where a cut has taken the rest of the edge there is nothing left to cover.
    let cut = |_: f64| vec![vec![[24.0, -1.0], [41.0, -1.0], [41.0, 21.0], [24.0, 21.0]]];
    let written = part[0].written(&layers, &cut, TOL).expect("a rim");
    assert!((written.sides[0][1][0] - 24.0).abs() < 0.01, "{:?}", written.sides);
}

#[test]
fn leaves_a_slope_that_reaches_no_edge() {
    let rings = plate();
    let mut facets = Vec::new();
    quad(&mut facets, [[5.0, 5.0, 4.0], [35.0, 5.0, 4.0], [35.0, 6.0, 5.0], [5.0, 6.0, 5.0]]);
    let (rims, rest) = take(&facets, &[Layer { from: 0.0, to: 5.0, rings: &rings, top: None }], TOL);
    assert_eq!(rims.len(), 0);
    assert_eq!(rest.len(), 2);
}

/// An interruption much narrower than the edge still parts it: the design picks each piece.
#[test]
fn a_narrow_cut_parts_an_edge() {
    let rings = plate();
    let layers = [Layer { from: 0.0, to: 5.0, rings: &rings, top: None }];
    let mut facets = Vec::new();
    for [from, to] in [[0.0, 19.9], [20.1, 40.0]] {
        quad(&mut facets, [[from, 0.0, 4.0], [to, 0.0, 4.0], [to, 1.0, 5.0], [from, 1.0, 5.0]]);
    }
    let (rims, _) = take(&facets, &layers, TOL);
    let cut = |_: f64| vec![vec![[19.9, -1.0], [20.1, -1.0], [20.1, 21.0], [19.9, 21.0]]];
    let written = rims[0].written(&layers, &cut, TOL).expect("a rim");
    let ends: Vec<[f64; 2]> = written.sides.iter().map(|s| [s[0][0], s[1][0]]).collect();
    assert_eq!(ends.len(), 2, "{ends:?}");
    for (got, want) in ends.iter().flatten().zip([0.0, 19.9, 20.1, 40.0]) {
        assert!((got - want).abs() < 1e-6, "{ends:?}");
    }
}

/// SolidCraft takes a chamfer's first distance from the face that looks up most, which changes along a rim
/// lying sideways.
#[test]
fn a_chamfer_of_two_widths_is_written_along_z_only() {
    let rings = plate();
    let layers = [Layer { from: 0.0, to: 5.0, rings: &rings, top: None }];
    let mut facets = Vec::new();
    quad(&mut facets, [[0.0, 0.0, 4.0], [40.0, 0.0, 4.0], [40.0, 2.0, 5.0], [0.0, 2.0, 5.0]]);
    let (uneven, _) = take(&facets, &layers, TOL);
    let uneven = [uneven[0].written(&layers, &|_| Vec::new(), TOL).expect("a rim")];
    let even = [front(&rings, 40.0).0[0].written(&layers, &|_| Vec::new(), TOL).expect("a rim")];
    assert!(rims_fit(&uneven, Axis::Z) && !rims_fit(&uneven, Axis::X) && !rims_fit(&uneven, Axis::Y));
    assert!(rims_fit(&even, Axis::X));
}

/// Where SolidCraft refuses a design with these rims the plugin tries again without: not the same once more.
#[test]
fn an_import_can_leave_the_rims_in_the_mesh() {
    let bytes = include_bytes!("../../../../../../plugin/revmesh/tests/crossed.stl");
    let mesh = crate::stl::parse(bytes).expect("an STL");
    let with = import_mesh(&mesh, "crossed.stl", &ImportOptions::default());
    assert!(with.ring_blends && with.layer_rims, "the plugin only tries again where this says so");
    let without = import_mesh(
        &mesh,
        "crossed.stl",
        &ImportOptions { leave_ring_blends: true, leave_layer_rims: with.layer_rims, ..ImportOptions::default() },
    );
    assert!(!without.ring_blends);
    assert_ne!(with.design, without.design);
}
