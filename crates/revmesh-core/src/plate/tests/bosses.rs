use std::f64::consts::PI;

use crate::mesh::Mesh;
use crate::plate::P2;
use crate::recognize::{BossChamfer, BossSpec, PadSpec, Recognition};
use crate::synth;

use super::{circle, found, reason};

/// A 70 x 40 x 6 plate exported from SolidCraft 0.62 with an Ø10 x 5 and an Ø8 x 3 boss on
/// its top face and an Ø5 hole.
#[test]
fn recognises_bosses() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/bosses.stl")).expect("parses");
    let (plate, _) = found(&mesh);
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    assert_eq!(plate.bosses, [boss(20.0, 20.0, 10.0, 5.0), boss(50.0, 25.0, 8.0, 3.0)]);
    assert_eq!((plate.z, plate.holes.len()), (6.0, 1));
    // SolidCraft measured 17,225.686 mm³ for the part it exported.
    assert!((plate.volume() - 17_225.686).abs() < 0.001, "{}", plate.volume());
}

/// A 60 x 40 x 6 plate with a solid standing on its top face over the loop `foot` (`n`
/// corners): `walls` gives each corner of the foot its place on the solid's top, at height
/// `h` above the plate.
fn standing(foot: &[P2], top: &dyn Fn(P2) -> P2, h: f64) -> Mesh {
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let at = |p: P2, z: f64| [p[0], p[1], z];
    let mut t = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, &[foot.to_vec()]) {
        t.push([at(a, 6.0), at(b, 6.0), at(c, 6.0)]);
    }
    for [a, b, c] in synth::triangulate(&outline, &[]) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.extend([[at(a, 0.0), at(b, 0.0), at(b, 6.0)], [at(a, 0.0), at(b, 6.0), at(a, 6.0)]]);
    }
    let roof: Vec<P2> = foot.iter().map(|p| top(*p)).collect();
    for [a, b, c] in synth::triangulate(&roof, &[]) {
        t.push([at(a, 6.0 + h), at(b, 6.0 + h), at(c, 6.0 + h)]);
    }
    let n = foot.len();
    for i in 0..n {
        let (a, b) = (foot[i], foot[(i + 1) % n]);
        let (c, d) = (roof[(i + 1) % n], roof[i]);
        t.extend([[at(a, 6.0), at(b, 6.0), at(c, 6.0 + h)], [at(a, 6.0), at(c, 6.0 + h), at(d, 6.0 + h)]]);
    }
    Mesh::new(t)
}

/// A straight round boss of a synthetic mesh; a drafted one, a twisted one and a block that
/// is no rectangle along X and Y are refused (a square block along them is a pad).
#[test]
fn bosses_must_be_straight_and_round() {
    let foot = circle([20.0, 20.0], 5.0, 32);
    let (plate, _) = found(&standing(&foot, &|p| p, 4.0));
    assert_eq!(plate.bosses, [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }]);
    let draft = |p: P2| [20.0 + (p[0] - 20.0) * 0.9, 20.0 + (p[1] - 20.0) * 0.9];
    let (sin, cos) = (PI / 4.0).sin_cos();
    let twist = |p: P2| [20.0 + (p[0] - 20.0) * cos - (p[1] - 20.0) * sin, 20.0 + (p[0] - 20.0) * sin + (p[1] - 20.0) * cos];
    let block = [[15.0, 15.0], [25.0, 15.0], [25.0, 25.0], [15.0, 25.0]];
    let (plate, _) = found(&standing(&block, &|p| p, 4.0));
    assert_eq!(plate.pads, [PadSpec { x: 20.0, y: 20.0, w: 10.0, l: 10.0, h: 4.0 }]);
    let diamond = [[20.0, 14.0], [26.0, 20.0], [20.0, 26.0], [14.0, 20.0]];
    let pad_draft = |p: P2| [20.0 + (p[0] - 20.0) * 0.9, 20.0 + (p[1] - 20.0) * 0.9];
    // A boss narrowing straight up to a top of 0.9 times its radius is drafted, by
    // atan(0.5 / 4) = 7.13°.
    assert_eq!(found(&standing(&foot, &draft, 4.0)).0.bosses[0].draft_deg, Some(7.13));
    reason(&standing(&foot, &twist, 4.0));
    // A diamond standing on the plate is no plate's pad; it is a stack of the plate and the
    // diamond.
    let diamond = standing(&diamond, &|p| p, 4.0);
    assert!(crate::plate::recognize_plate(&diamond, true).is_err());
    let found = crate::recognize::recognize(&diamond);
    let crate::recognize::Recognition::Stack { spec, .. } = found else { panic!("not a stack: {found:?}") };
    assert_eq!(spec.bands.len(), 2);
    // A square pad narrowing straight up is no plate's pad; it is the intersection of two
    // trapezoids extruded along X and Y, a combined extrusion.
    let tapered = standing(&block, &pad_draft, 4.0);
    assert!(crate::plate::recognize_plate(&tapered, true).is_err());
    assert!(matches!(crate::recognize::recognize(&tapered), crate::recognize::Recognition::Combined { .. }));
}

/// A boss whose top is larger than what is left of the plate's top face.
#[test]
fn bosses_larger_than_the_plate_face() {
    let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
    let foot = circle([20.0, 20.0], 17.0, 48);
    let mut mesh = standing(&foot, &|p| p, 4.0);
    // `standing` makes a 60 x 40 plate: cut it to 40 x 40 by rebuilding with that outline.
    let at = |p: P2, z: f64| [p[0], p[1], z];
    let mut t: Vec<crate::mesh::Triangle> = mesh.triangles.iter().filter(|t| t.iter().any(|p| p[2] > 6.0 + 1e-9)).copied().collect();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&foot)) {
        t.push([at(a, 6.0), at(b, 6.0), at(c, 6.0)]);
    }
    for [a, b, c] in synth::triangulate(&outline, &[]) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.extend([[at(a, 0.0), at(b, 0.0), at(b, 6.0)], [at(a, 0.0), at(b, 6.0), at(a, 6.0)]]);
    }
    mesh = Mesh::new(t);
    let (plate, _) = found(&mesh);
    assert_eq!(plate.bosses, [BossSpec { x: 20.0, y: 20.0, d: 34.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }]);
}

#[test]
fn split_boss_footprints() {
    let foot = circle([20.0, 20.0], 5.0, 32);
    let n = foot.len();
    let split: Vec<P2> = (0..n)
        .flat_map(|i| [foot[i], [f64::midpoint(foot[i][0], foot[(i + 1) % n][0]), f64::midpoint(foot[i][1], foot[(i + 1) % n][1])]])
        .collect();
    let (plate, _) = found(&standing(&split, &|p| p, 4.0));
    assert_eq!(plate.bosses, [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }]);
}

/// A 70 x 40 x 6 plate exported from SolidCraft 0.62 with an Ø10 x 8 boss whose foot is rounded
/// with 2 mm, an Ø8 x 5 boss and an Ø4 hole.
#[test]
fn recognises_rounded_boss_feet() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/boss-fillet.stl")).expect("parses");
    let (plate, _) = found(&mesh);
    let boss = |x: f64, y: f64, d: f64, h: f64, fillet: Option<f64>| BossSpec {
        x,
        y,
        d,
        h,
        fillet,
        draft_deg: None,
        chamfer: None,
        bottom: false,
    };
    assert_eq!(plate.bosses, [boss(20.0, 20.0, 10.0, 8.0, Some(2.0)), boss(50.0, 22.0, 8.0, 5.0, None)]);
    // SolidCraft measured 17,633.625 mm³ for the part it exported.
    assert!((plate.volume() - 17_633.625).abs() < 0.001, "{}", plate.volume());
}

/// A 60 x 40 x 6 plate with a boss at (20, 20) of `n` facets round, its wall a stack of
/// `rings` (radius, height above the plate) from the footprint up, and a flat top.
fn layered_boss(rings: &[(f64, f64)], n: usize) -> Mesh {
    let outline = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let at = |p: P2, z: f64| [p[0], p[1], z];
    let ring = |r: f64| circle([20.0, 20.0], r, n);
    let foot = ring(rings[0].0);
    let mut t = Vec::new();
    for [a, b, c] in synth::triangulate(&outline, std::slice::from_ref(&foot)) {
        t.push([at(a, 6.0), at(b, 6.0), at(c, 6.0)]);
    }
    for [a, b, c] in synth::triangulate(&outline, &[]) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    for i in 0..4 {
        let (a, b) = (outline[i], outline[(i + 1) % 4]);
        t.extend([[at(a, 0.0), at(b, 0.0), at(b, 6.0)], [at(a, 0.0), at(b, 6.0), at(a, 6.0)]]);
    }
    for pair in rings.windows(2) {
        let ((r0, z0), (r1, z1)) = (pair[0], pair[1]);
        let (lo, hi) = (ring(r0), ring(r1));
        for i in 0..n {
            let j = (i + 1) % n;
            t.extend([
                [at(lo[i], 6.0 + z0), at(lo[j], 6.0 + z0), at(hi[j], 6.0 + z1)],
                [at(lo[i], 6.0 + z0), at(hi[j], 6.0 + z1), at(hi[i], 6.0 + z1)],
            ]);
        }
    }
    let (r, z) = rings[rings.len() - 1];
    for [a, b, c] in synth::triangulate(&ring(r), &[]) {
        t.push([at(a, 6.0 + z), at(b, 6.0 + z), at(c, 6.0 + z)]);
    }
    Mesh::new(t)
}

/// A boss of 48 facets with a 2 mm round at its foot, the round in 6 bands, is recognised; one
/// with a 2 mm 45° chamfer there instead is no round: the plate reader refuses it, and only the
/// ring-blend core takes it, as a chamfered foot.
#[test]
fn rounded_feet_and_chamfered_feet() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let (plate, _) = found(&layered_boss(&rings, 48));
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
    chamfered_foot(&layered_boss(&[(r + f, 0.0), (r, f), (r, 8.0)], 48), f);
}

/// `mesh` is recognised only through its ring-blend core, with a concave chamfer of `size`
/// (and no round) at the boss's foot.
fn chamfered_foot(mesh: &Mesh, size: f64) {
    let Recognition::Blended { rings, rounds, .. } = crate::recognize::recognize(mesh) else { panic!("no blended part") };
    assert_eq!(rounds.len(), 0);
    assert!(
        matches!(rings[..], [crate::ring_core::RingBlend { kind: crate::ring_core::RingKind::Chamfer { radial, axial }, concave: true, .. }]
            if (radial - size).abs() < 1e-6 && (axial - size).abs() < 1e-6),
        "{rings:?}"
    );
}

/// A round at the foot of an Ø20 boss in two bands of 45° each, the coarsest allowed: the middle
/// of each band's edge lies its exact sagitta inside the round.
#[test]
fn rounded_feet_in_two_bands() {
    let (r, f) = (10.0, 2.0);
    let mut rings: Vec<(f64, f64)> = [0.0, PI / 4.0, PI / 2.0].iter().map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let (plate, _) = found(&layered_boss(&rings, 48));
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 20.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
}

/// A rounded boss of only 16 facets round, its top a polygon well inside the circle; a cone
/// from the footprint straight up to a smaller top is no round; and a cylinder wall facet split
/// at its diagonal's middle (the new corner inside the circle) still is the wall.
#[test]
fn rounded_feet_coarse_coned_and_split() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let (plate, _) = found(&layered_boss(&rings, 16));
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
    // A cone from the footprint straight up to a smaller top is a drafted boss, no round.
    let (plate, _) = found(&layered_boss(&[(6.0, 0.0), (2.0, 4.1)], 48));
    assert_eq!((plate.bosses[0].draft_deg, plate.bosses[0].fillet), (Some(44.29), None));
    // A 45° chamfer in four bands, on a coarse boss of 8 facets round, is no 1 mm round.
    chamfered_foot(&layered_boss(&[(6.0, 0.0), (5.75, 0.25), (5.5, 0.5), (5.25, 0.75), (5.0, 1.0), (5.0, 8.0)], 8), 1.0);
    let mut split = layered_boss(&rings, 48);
    // The wall's first facet above the round: corners at Z = 6 + 2 and 6 + 8 on the cylinder.
    let k = split
        .triangles
        .iter()
        .position(|t| t.iter().all(|p| p[2] >= 8.0 - 1e-9) && t.iter().any(|p| p[2] < 14.0 - 1e-9) && t.iter().any(|p| p[2] > 14.0 - 1e-9))
        .expect("a wall facet");
    let [a, b, c] = split.triangles.swap_remove(k);
    // Split the edge whose ends differ most (the diagonal) at its middle.
    let pairs = [(a, b, c), (b, c, a), (c, a, b)];
    let (p, q, o) = pairs
        .into_iter()
        .max_by(|x, y| crate::mesh::length(crate::mesh::sub(x.0, x.1)).total_cmp(&crate::mesh::length(crate::mesh::sub(y.0, y.1))))
        .expect("edges");
    let m = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1]), f64::midpoint(p[2], q[2])];
    split.triangles.extend([[p, m, o], [m, q, o]]);
    let (plate, _) = found(&split);
    assert_eq!(plate.bosses[0].fillet, Some(2.0));
}

/// A rounded boss whose top is a fan from its middle, each facet split by a corner at 98% of
/// the way to its rim edge's middle: corners inside the top near its rim are no rim.
#[test]
fn rounded_boss_tops_with_corners_near_the_rim() {
    let (r, f, n) = (5.0, 2.0, 48);
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let mut mesh = layered_boss(&rings, n);
    let top = 14.0;
    mesh.triangles.retain(|t| !t.iter().all(|p| (p[2] - top).abs() < 1e-9));
    let rim = circle([20.0, 20.0], r, n);
    let c = [20.0, 20.0, top];
    for i in 0..n {
        let (a, b) = (rim[i], rim[(i + 1) % n]);
        let q = [20.0 + 0.98 * (f64::midpoint(a[0], b[0]) - 20.0), 20.0 + 0.98 * (f64::midpoint(a[1], b[1]) - 20.0), top];
        let (a, b) = ([a[0], a[1], top], [b[0], b[1], top]);
        mesh.triangles.extend([[c, a, q], [a, b, q], [b, c, q]]);
    }
    let (plate, _) = found(&mesh);
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
}

/// A round of 60 bands on an Ø10 boss: its first band rises less than the tolerance and lies in
/// the top face, so the footprint is smaller than the round's; the round's radius comes from its
/// corners. A boss whose cylinder is turned 45° above its round is no boss.
#[test]
fn finely_banded_rounds_and_twisted_walls() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = (0..=60).map(|k| f64::from(k) * PI / 120.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let (plate, _) = found(&layered_boss(&rings, 48));
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let mesh = layered_boss(&rings, 48);
    // Turn the top ring (and the top) by 45° about the boss's axis.
    let (sin, cos) = (PI / 4.0).sin_cos();
    let turned = Mesh::new(
        mesh.triangles
            .iter()
            .map(|t| {
                t.map(|p| {
                    if p[2] > 14.0 - 1e-9 {
                        let (x, y) = (p[0] - 20.0, p[1] - 20.0);
                        [20.0 + x * cos - y * sin, 20.0 + x * sin + y * cos, p[2]]
                    } else {
                        p
                    }
                })
            })
            .collect(),
    );
    reason(&turned);
}

/// A round of six bands on a boss of 192 facets round (its edges along the round travel further
/// out than one facet is wide), and the same round of 30 bands moved 10 m along X and rounded
/// to single precision, as a binary STL stores it.
#[test]
fn rounded_feet_fine_round_and_far_away() {
    let (r, f) = (5.0, 2.0);
    let rings = |bands: u32| -> Vec<(f64, f64)> {
        let mut rings: Vec<(f64, f64)> =
            (0..=bands).map(|k| f64::from(k) * PI / f64::from(2 * bands)).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
        rings.push((r, 8.0));
        rings
    };
    let expected = [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }];
    assert_eq!(found(&layered_boss(&rings(6), 192)).0.bosses, expected);
    let mesh = layered_boss(&rings(30), 48);
    #[allow(clippy::cast_possible_truncation)] // single precision, as a binary STL stores it
    let far = Mesh::new(
        mesh.triangles
            .iter()
            .map(|t| t.map(|p| [f64::from((p[0] + 10_000.0) as f32), f64::from(p[1] as f32), f64::from(p[2] as f32)]))
            .collect(),
    );
    assert_eq!(found(&far).0.bosses, expected);
}

/// A 0.1 mm round of 30 bands, its first bands within the tolerance of the plate's face; and a
/// rounded boss whose top lacks half its facets, which is no top.
#[test]
fn rounded_feet_tiny_round_and_open_top() {
    let (r, f) = (5.0, 0.1);
    let mut rings: Vec<(f64, f64)> = (0..=30).map(|k| f64::from(k) * PI / 60.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    assert_eq!(
        found(&layered_boss(&rings, 48)).0.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(0.1), draft_deg: None, chamfer: None, bottom: false }]
    );
    let f = 2.0;
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let mut mesh = layered_boss(&rings, 48);
    let mut kept = 0;
    mesh.triangles.retain(|t| {
        if t.iter().all(|p| (p[2] - 14.0).abs() < 1e-9) {
            kept += 1;
            kept <= 23
        } else {
            true
        }
    });
    reason(&mesh);
}

/// A facet of a round split into three at its centroid: the new corner lies on the facet, a
/// little off the round, and the boss is the same.
#[test]
fn split_round_facets() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = (0..=6).map(|k| f64::from(k) * PI / 12.0).map(|a| (r + f - f * a.sin(), f - f * a.cos())).collect();
    rings.push((r, 8.0));
    let mut mesh = layered_boss(&rings, 48);
    // A facet of the band between 30° and 45° along the round.
    let (lo, hi) = (6.0 + rings[2].1, 6.0 + rings[3].1);
    let k = mesh
        .triangles
        .iter()
        .position(|t| t.iter().all(|p| p[2] >= lo - 1e-9 && p[2] <= hi + 1e-9) && t.iter().any(|p| p[2] < hi - 1e-9))
        .expect("a facet of the band");
    let [a, b, c] = mesh.triangles.swap_remove(k);
    let m = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
    mesh.triangles.extend([[a, b, m], [b, c, m], [c, a, m]]);
    assert_eq!(
        found(&mesh).0.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
}

/// A 70 x 40 x 6 plate exported from SolidCraft 0.62 with an Ø12 x 8 boss drafted by 5°, an
/// Ø10 x 6 boss whose top edge is chamfered by 1 mm, and an Ø4 hole.
#[test]
fn recognises_drafted_and_chamfered_bosses() {
    let mesh = crate::stl::parse(include_bytes!("../../../../../plugin/revmesh/tests/boss-draft-chamfer.stl")).expect("parses");
    let (plate, _) = found(&mesh);
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    assert_eq!(
        plate.bosses,
        [
            BossSpec { draft_deg: Some(5.0), ..boss(20.0, 20.0, 12.0, 8.0) },
            BossSpec { chamfer: Some(BossChamfer { w: 1.0, h: 1.0 }), ..boss(50.0, 22.0, 10.0, 6.0) },
        ]
    );
    // SolidCraft measured 17,984.519 mm³ for the part it exported.
    assert!((plate.volume() - 17_984.519).abs() < 0.001, "{}", plate.volume());
}

/// Chamfers of a synthetic boss's top edge, 45° and not, are found; a wall that bends twice on
/// its way up is neither a draft nor a chamfer.
#[test]
fn chamfered_boss_tops() {
    let chamfer = |rings: &[(f64, f64)]| found(&layered_boss(rings, 48)).0.bosses[0].chamfer;
    assert_eq!(chamfer(&[(5.0, 0.0), (5.0, 7.0), (4.0, 8.0)]), Some(BossChamfer { w: 1.0, h: 1.0 }));
    assert_eq!(chamfer(&[(5.0, 0.0), (5.0, 7.5), (3.5, 8.0)]), Some(BossChamfer { w: 1.5, h: 0.5 }));
    reason(&layered_boss(&[(5.0, 0.0), (5.0, 6.0), (4.6, 7.0), (4.0, 8.0)], 48));
}

/// A boss whose foot is faceted into only six corners is a hexagonal block, not a round one:
/// the RANSAC fit keeps the original 50° gate on the ring's own edges, so no corner is dropped
/// and the foot never becomes a round boss (roadmap 6.2) — a hexagon in a face's loop stays a
/// cut-out too. The block comes over as a stack's hexagonal band instead.
#[test]
fn a_six_faceted_boss_foot_is_not_round() {
    let foot = circle([20.0, 20.0], 5.0, 6);
    match crate::recognize::recognize(&standing(&foot, &|p| p, 4.0)) {
        Recognition::Stack { spec, .. } => assert_eq!(spec.bands[1].outline.len(), 6),
        other => panic!("expected a stack of the plate and a hexagonal band, got {other:?}"),
    }
}

/// A 2 mm round at a boss's foot banded unevenly (15°, 40°, 65° along the quarter circle):
/// the torus fit in the (radial, height) profile plane reads its radius exactly (roadmap 6.3).
#[test]
fn unevenly_banded_rounded_feet() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = [0.0, 15.0_f64, 40.0, 65.0, 90.0]
        .iter()
        .map(|deg| {
            let a = deg.to_radians();
            (r + f - f * a.sin(), f - f * a.cos())
        })
        .collect();
    rings.push((r, 8.0));
    let (plate, _) = found(&layered_boss(&rings, 48));
    assert_eq!(
        plate.bosses,
        [BossSpec { x: 20.0, y: 20.0, d: 10.0, h: 8.0, fillet: Some(2.0), draft_deg: None, chamfer: None, bottom: false }]
    );
}

/// A foot round whose interior rings are shifted 0.05 mm inward still fits a circle, but its
/// centre is off (f, f) — not tangent to the cylinder and the plate's face — so the fitted
/// radius is refused and the boss stays a mesh (roadmap 6.3).
#[test]
fn a_non_tangent_foot_round_is_no_fillet() {
    let (r, f) = (5.0, 2.0);
    let mut rings: Vec<(f64, f64)> = [0.0, 15.0_f64, 30.0, 45.0, 60.0, 75.0, 90.0]
        .iter()
        .map(|deg| {
            let a = deg.to_radians();
            let (rr, h) = (r + f - f * a.sin(), f - f * a.cos());
            if *deg > 0.0 && *deg < 90.0 { (rr - 0.05, h) } else { (rr, h) }
        })
        .collect();
    rings.push((r, 8.0));
    assert!(reason(&layered_boss(&rings, 48)).contains("neither a straight round boss"));
}

/// Roadmap 3.10: a round boss on a side wall is recognised on the Z plate — here with a through
/// hole, so the X/Y attempts cannot read the boss as a top boss of the rotated part — on each of
/// the four walls.
#[test]
fn recognises_side_bosses_on_all_four_walls() {
    use crate::recognize::{HoleSpec, PlateSpec, SideBossSpec, Wall};
    for wall in [Wall::PosX, Wall::NegX, Wall::PosY, Wall::NegY] {
        let at = match wall {
            Wall::PosX | Wall::NegX => [20.0, 3.0],
            Wall::PosY | Wall::NegY => [30.0, 3.0],
        };
        let expected = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![SideBossSpec { wall, at, d: 5.0, h: 5.0 }],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&expected, 32, [0.0; 3]);
        assert!(
            (mesh.volume() - expected.volume()).abs() < 1e-3 * expected.volume(),
            "{wall:?}: synth {} vs spec {}",
            mesh.volume(),
            expected.volume()
        );
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        assert_eq!(found(&reread).0, expected, "{wall:?}");
    }
}

/// A side boss together with a top boss: the side one is stripped first, the top one on the
/// recursion, and the volume gate covers both.
#[test]
fn recognises_a_side_boss_next_to_a_top_boss() {
    use crate::recognize::{PlateSpec, SideBossSpec, Wall};
    let expected = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![BossSpec { x: 15.0, y: 30.0, d: 8.0, h: 4.0, fillet: None, draft_deg: None, chamfer: None, bottom: false }],
        side_bosses: vec![SideBossSpec { wall: Wall::PosY, at: [40.0, 3.0], d: 5.0, h: 6.0 }],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::plate(&expected, 32, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found(&reread).0, expected);
}

/// A rectangular block on a side wall is no round boss: no side boss is stripped from it.
#[test]
fn a_block_on_a_side_wall_is_no_side_boss() {
    use crate::recognize::{PlateSpec, recognize};
    let mut mesh = synth::plate(
        &PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        },
        32,
        [0.0; 3],
    );
    // A 10 x 4 block on the +X wall, x from 60 to 65, y 15..25, z 1..5: the wall pierced by its
    // footprint, the block's walls and cap added.
    mesh.triangles.retain(|t| !t.iter().all(|p| (p[0] - 60.0).abs() < 1e-9));
    let wall: Vec<P2> = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 6.0], [0.0, 6.0]];
    let foot: Vec<P2> = vec![[15.0, 1.0], [25.0, 1.0], [25.0, 5.0], [15.0, 5.0]];
    for [a, b, c] in synth::triangulate(&wall, std::slice::from_ref(&foot)) {
        mesh.triangles.push([[60.0, a[0], a[1]], [60.0, b[0], b[1]], [60.0, c[0], c[1]]]);
    }
    let at = |p: P2, w: f64| [w, p[0], p[1]];
    for i in 0..4 {
        let (a, b) = (foot[i], foot[(i + 1) % 4]);
        mesh.triangles.push([at(a, 60.0), at(b, 65.0), at(a, 65.0)]);
        mesh.triangles.push([at(a, 60.0), at(b, 60.0), at(b, 65.0)]);
    }
    for [a, b, c] in synth::triangulate(&foot, &[]) {
        mesh.triangles.push([at(a, 65.0), at(b, 65.0), at(c, 65.0)]);
    }
    let found = recognize(&mesh);
    let plate_with_side_boss = matches!(&found, Recognition::Plate { plate, .. } if !plate.side_bosses.is_empty());
    assert!(!plate_with_side_boss, "{found:?}");
}

/// A plate translated away from the origin keeps its side boss relative to its own corner, like
/// a top boss's position: the writer adds the recognition offset again when writing the design.
#[test]
fn a_translated_plates_side_boss_is_relative_to_its_corner() {
    use crate::recognize::{HoleSpec, PlateSpec, SideBossSpec, Wall};
    let expected = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: vec![SideBossSpec { wall: Wall::PosX, at: [20.0, 3.0], d: 5.0, h: 5.0 }],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let offset = [100.0, -20.0, 5.0];
    let mesh = synth::plate(&expected, 32, offset);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (plate, found_offset) = found(&reread);
    assert_eq!(plate, expected);
    assert_eq!(found_offset, offset);
}

/// A stepped side boss — a narrow tip on a wide base on one wall — is refused: only one of the
/// two cylinders could be written on the wall, so the part is no plate with a side boss.
#[test]
fn a_stepped_side_boss_is_refused() {
    use crate::recognize::{HoleSpec, PlateSpec, recognize};
    let mut mesh = synth::plate(
        &PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        },
        32,
        [0.0; 3],
    );
    // On the +X wall (x = 60, local u = y, v = z): a Ø5 cylinder out to x = 62 about (20, 3),
    // with a Ø3 cylinder on it out to x = 64 — the wall pierced by the base's footprint, the
    // base's cap by the tip's.
    mesh.triangles.retain(|t| !t.iter().all(|p| (p[0] - 60.0).abs() < 1e-9));
    let wall: Vec<P2> = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 6.0], [0.0, 6.0]];
    let base_foot = circle([20.0, 3.0], 2.5, 32);
    let tip_foot = circle([20.0, 3.0], 1.5, 32);
    let at = |p: P2, w: f64| [60.0 + w, p[0], p[1]];
    for [a, b, c] in synth::triangulate(&wall, std::slice::from_ref(&base_foot)) {
        mesh.triangles.push([at(a, 0.0), at(b, 0.0), at(c, 0.0)]);
    }
    let mut cylinder = |foot: &[P2], w0: f64, w1: f64, cap_hole: Option<&[P2]>| {
        let n = foot.len();
        for i in 0..n {
            let (a, c) = (foot[i], foot[(i + 1) % n]);
            mesh.triangles.push([at(a, w0), at(c, w1), at(a, w1)]);
            mesh.triangles.push([at(a, w0), at(c, w0), at(c, w1)]);
        }
        let holes = cap_hole.map_or_else(Vec::new, |h| vec![h.to_vec()]);
        for [a, b, c] in synth::triangulate(foot, &holes) {
            mesh.triangles.push([at(a, w1), at(b, w1), at(c, w1)]);
        }
    };
    cylinder(&base_foot, 0.0, 2.0, Some(&tip_foot));
    cylinder(&tip_foot, 2.0, 4.0, None);
    let found = recognize(&mesh);
    let plate_with_side_boss = matches!(&found, Recognition::Plate { plate, .. } if !plate.side_bosses.is_empty());
    assert!(!plate_with_side_boss, "{found:?}");
}

/// A plate with a hole coming out of a boss's top (mesh2cad's `through_boss`): the bore runs
/// from the bottom face up through the boss. Recognised with the hole a plain through hole
/// (`hole_<n>_d`) inside the boss, its bore the boss's height longer; a hole beside it stays a
/// plain hole. Off-centre bores, several bored bosses and a hole in a boss next to an unbored
/// one all come back as they were made.
#[test]
fn recognises_holes_through_bosses() {
    use crate::recognize::HoleSpec;
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let cases = [
        (vec![boss(15.0, 20.0, 12.0, 8.0)], vec![hole(15.0, 20.0, 5.0)]),
        (vec![boss(15.0, 20.0, 12.0, 8.0)], vec![hole(15.0, 20.0, 5.0), hole(45.0, 20.0, 4.0)]),
        (vec![boss(15.0, 20.0, 12.0, 8.0)], vec![hole(16.5, 20.0, 4.0)]),
        (vec![boss(15.0, 12.0, 12.0, 8.0), boss(45.0, 28.0, 10.0, 5.0)], vec![hole(15.0, 12.0, 5.0), hole(45.0, 28.0, 4.0)]),
        (vec![boss(15.0, 12.0, 12.0, 8.0), boss(45.0, 28.0, 10.0, 5.0)], vec![hole(15.0, 12.0, 5.0)]),
    ];
    for (bosses, holes) in cases {
        let expected = crate::recognize::PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes,
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses,
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&expected, 32, [3.0, -2.0, 1.0]);
        assert!((expected.volume() - mesh.volume()).abs() < 1e-3 * mesh.volume(), "{} vs {}", expected.volume(), mesh.volume());
        let (plate, offset) = found(&mesh);
        assert_eq!(offset, [3.0, -2.0, 1.0]);
        assert_eq!((plate.bosses, plate.holes), (expected.bosses, expected.holes));
    }
}

/// The design of a hole through a boss: the bosses stand first, the hole is drilled from the
/// boss's top (`… + boss_1_h`) through boss and plate, and a hole on the boss's axis follows the
/// boss (`hole_<n>_x = boss_1_x`); an off-axis hole keeps its own position, and a plain hole
/// beside the bosses is drilled from the plate's top face as before.
#[test]
fn designs_holes_through_bosses() {
    use crate::recognize::{HoleSpec, PlateSpec};
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![hole(15.0, 20.0, 5.0), hole(41.0, 28.0, 4.0), hole(50.0, 10.0, 4.0)],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![boss(15.0, 20.0, 12.0, 8.0), boss(40.0, 28.0, 10.0, 5.0)],
        side_bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let design = spec.to_design("boss-hole");
    let param = |name: &str| design.params.iter().find(|p| p.name == name).map(|p| p.expr.clone());
    // Numbered: the plain hole first, then the bored ones.
    assert_eq!(param("hole_1_d").as_deref(), Some("4 mm"));
    assert_eq!((param("hole_2_x").as_deref(), param("hole_2_y").as_deref()), (Some("boss_1_x"), Some("boss_1_y")));
    assert!(param("hole_3_x").is_some_and(|e| !e.contains("boss")), "{:?}", param("hole_3_x"));
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid json");
    let features = json["features"].as_array().expect("features");
    let index = |name: &str| features.iter().position(|f| f["name"] == name).unwrap_or_else(|| panic!("no {name}"));
    assert!(index("Boss1") < index("Hole2") && index("Boss2") < index("Hole3"), "bosses before the holes through them");
    let drilled_from = |name: &str| features[index(name)].to_string();
    assert!(drilled_from("Hole2").contains("base_z0 + base_t + boss_1_h"), "{}", drilled_from("Hole2"));
    assert!(drilled_from("Hole3").contains("base_z0 + base_t + boss_2_h"), "{}", drilled_from("Hole3"));
    assert!(!drilled_from("Hole1").contains("boss_"), "{}", drilled_from("Hole1"));
    // The volume counts the bores through the bosses.
    let mesh = synth::plate(&spec, 64, [0.0; 3]);
    assert!((spec.volume() - mesh.volume()).abs() < 1e-3 * mesh.volume(), "{} vs {}", spec.volume(), mesh.volume());
}

/// Round bosses on the bottom face, protruding down (mesh2cad's `boss_N_side = -1`): alone,
/// beside top bosses, and with a hole running through one from its free end up through the
/// plate. They come back as bosses with `bottom` set, numbered after the top bosses.
#[test]
fn recognises_bottom_bosses() {
    use crate::recognize::{HoleSpec, PlateSpec};
    let boss = |x: f64, y: f64, d: f64, h: f64, bottom: bool| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom };
    let hole = |x: f64, y: f64, d: f64| HoleSpec { x, y, d, head: None, blind: None };
    let cases = [
        (vec![boss(15.0, 20.0, 12.0, 8.0, true)], vec![]),
        (vec![boss(15.0, 20.0, 12.0, 8.0, true), boss(45.0, 25.0, 10.0, 4.0, true)], vec![hole(30.0, 10.0, 4.0)]),
        (vec![boss(45.0, 25.0, 10.0, 5.0, false), boss(15.0, 20.0, 12.0, 8.0, true)], vec![]),
        (vec![boss(15.0, 20.0, 12.0, 8.0, true)], vec![hole(15.0, 20.0, 5.0)]),
    ];
    for (bosses, holes) in cases {
        let expected = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes,
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses,
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&expected, 32, [3.0, -2.0, 1.0]);
        assert!((expected.volume() - mesh.volume()).abs() < 1e-3 * mesh.volume(), "{} vs {}", expected.volume(), mesh.volume());
        let (plate, offset) = found(&mesh);
        // The plate's own corner, not the bosses' lowest point.
        assert_eq!(offset, [3.0, -2.0, 1.0]);
        assert_eq!((plate.bosses, plate.holes), (expected.bosses, expected.holes));
    }
}

/// SolidCraft's exports of drafted, chamfered and filleted bosses turned upside down (a half
/// turn about X): the same bosses, now on the bottom face, mirrored across the plate's middle in
/// Y, with the same volume.
#[test]
fn recognises_shaped_bottom_bosses() {
    let turned = |bytes: &[u8]| {
        let mesh = crate::stl::parse(bytes).expect("parses");
        Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0], -p[1], -p[2]])).collect())
    };
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: true };
    let (plate, _) = found(&turned(include_bytes!("../../../../../plugin/revmesh/tests/boss-draft-chamfer.stl")));
    assert_eq!(
        plate.bosses,
        [
            BossSpec { draft_deg: Some(5.0), ..boss(20.0, 20.0, 12.0, 8.0) },
            BossSpec { chamfer: Some(BossChamfer { w: 1.0, h: 1.0 }), ..boss(50.0, 18.0, 10.0, 6.0) },
        ]
    );
    assert!((plate.volume() - 17_984.519).abs() < 0.001, "{}", plate.volume());
    let (plate, _) = found(&turned(include_bytes!("../../../../../plugin/revmesh/tests/boss-fillet.stl")));
    assert_eq!(plate.bosses, [BossSpec { fillet: Some(2.0), ..boss(20.0, 20.0, 10.0, 8.0) }, boss(50.0, 18.0, 8.0, 5.0)]);
    assert!((plate.volume() - 17_633.625).abs() < 0.001, "{}", plate.volume());
}

/// The design of bottom bosses: each stands on the extrusion's start face (`base_z0`) and points
/// down; a hole through one is drilled from the top face, after the bosses; an asymmetric
/// chamfer of a bottom boss's free end gives its distances in SolidCraft's order (along the side
/// first), and a foot round is the edge on the start face.
#[test]
fn designs_bottom_bosses() {
    use crate::recognize::{HoleSpec, PlateSpec};
    let boss = |x: f64, d: f64, bottom: bool| BossSpec { x, y: 20.0, d, h: 6.0, fillet: None, draft_deg: None, chamfer: None, bottom };
    let spec = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 15.0, y: 20.0, d: 5.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![
            boss(15.0, 12.0, true),
            BossSpec { chamfer: Some(BossChamfer { w: 1.5, h: 0.5 }), ..boss(35.0, 10.0, true) },
            BossSpec { fillet: Some(2.0), ..boss(55.0, 8.0, true) },
        ],
        side_bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let json: serde_json::Value = serde_json::from_str(&spec.to_design("bottom").to_json()).expect("valid json");
    let features = json["features"].as_array().expect("features");
    let feature = |name: &str| features.iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("no {name}")).to_string();
    let index = |name: &str| features.iter().position(|f| f["name"] == name).expect("a feature");
    assert!(feature("Boss1").contains("\"base_z0\"") && feature("Boss1").contains("-1"), "{}", feature("Boss1"));
    assert!(index("Boss1") < index("Hole1"), "the boss stands before the hole through it");
    assert!(feature("Hole1").contains("base_z0 + base_t") && !feature("Hole1").contains("boss_1_h"), "{}", feature("Hole1"));
    let chamfer = feature("Boss2Chamfer");
    assert!(chamfer.find("boss_2_chamfer_h") < chamfer.find("boss_2_chamfer_w"), "{chamfer}");
    assert!(feature("Boss3Fillet").contains(":start|"), "{}", feature("Boss3Fillet"));
}

/// A stepped boss on the bottom face (a narrow cylinder standing on the free end of a wider
/// one) is not two bottom bosses: each would be written from the bottom face, the tip inside the
/// wider one. The part is not recognised as a plate.
#[test]
fn refuses_stepped_bottom_bosses() {
    use crate::recognize::PlateSpec;
    let boss = |d: f64, h: f64| BossSpec { x: 20.0, y: 20.0, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: true };
    let plate = |bosses| PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses,
        side_bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    // The wide boss alone, then a narrow tip below its free end: the tip's footprint is a hole in
    // the wide boss's end, its wall from there down.
    let mut mesh = synth::plate(&plate(vec![boss(16.0, 4.0)]), 32, [0.0; 3]);
    let end: Vec<P2> = circle([20.0, 20.0], 8.0, 32);
    let tip: Vec<P2> = circle([20.0, 20.0], 3.0, 32);
    mesh.triangles.retain(|t| !t.iter().all(|p| (p[2] + 4.0).abs() < 1e-9));
    for [a, b, c] in synth::triangulate(&end, std::slice::from_ref(&tip)) {
        mesh.triangles.push([[a[0], a[1], -4.0], [c[0], c[1], -4.0], [b[0], b[1], -4.0]]);
    }
    for i in 0..tip.len() {
        let (a, b) = (tip[i], tip[(i + 1) % tip.len()]);
        mesh.triangles.push([[a[0], a[1], -7.0], [b[0], b[1], -7.0], [b[0], b[1], -4.0]]);
        mesh.triangles.push([[a[0], a[1], -7.0], [b[0], b[1], -4.0], [a[0], a[1], -4.0]]);
    }
    for [a, b, c] in synth::triangulate(&tip, &[]) {
        mesh.triangles.push([[a[0], a[1], -7.0], [c[0], c[1], -7.0], [b[0], b[1], -7.0]]);
    }
    assert!(!matches!(crate::recognize::recognize(&mesh), Recognition::Plate { .. }), "{:?}", crate::recognize::recognize(&mesh));
}

/// Review guard: rounding side bosses' diameters must not join two separate protrusions — two
/// Ø1.996 mm bosses on the same wall 1.999 mm apart have a valid 0.003 mm gap, so their diameters
/// are not both rounded to Ø2.
#[test]
fn rounded_side_bosses_keep_their_gap() {
    use crate::recognize::{HoleSpec, PlateSpec, SideBossSpec, Wall};
    let expected = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: vec![
            SideBossSpec { wall: Wall::PosY, at: [20.0, 3.0], d: 1.996, h: 5.0 },
            SideBossSpec { wall: Wall::PosY, at: [21.999, 3.0], d: 1.996, h: 5.0 },
        ],
        slots: vec![],
        outline_fillet_rs: vec![],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::plate(&expected, 32, [0.0; 3]);
    let found = crate::recognize::recognize(&mesh);
    let crate::recognize::Recognition::Plate { plate, .. } = found else { panic!("not a plate: {found:?}") };
    assert_eq!(plate.side_bosses.len(), 2, "{:?}", plate.side_bosses);
    for b in &plate.side_bosses {
        assert!((b.d - 1.996).abs() < 1e-3, "the boss diameter rounds to {}, joining the bosses", b.d);
    }
}

#[test]
fn a_boss_meshed_coarser_than_its_rounded_footprint_is_read() {
    // `boss-rounds.stl` (SolidCraft 0.74.0): a 30 x 20 x 4 plate, its top edges rounded, with a
    // 10 mm boss 6 high, its top edge rounded. Once the blend steps took the rounds off, the
    // boss's footprint and top rim are the round's fine corners and its wall is the cylinder's
    // coarser facets: their middles bow in by their own chords, the top's polygon falls short of
    // the circle by its own.
    let path = format!("{}/../../plugin/revmesh/tests/boss-rounds.stl", env!("CARGO_MANIFEST_DIR"));
    let mesh = crate::stl::parse(&std::fs::read(path).expect("fixture")).expect("STL");
    let mut budget = crate::budget::Budget::unlimited();
    let found = crate::recognize::recognize_blended(&mesh, usize::MAX, &mut budget, 1e-3).expect("blended");
    let crate::recognize::Recognition::Blended { inner, rounds, rings, volume, .. } = &found else { panic!("{found:?}") };
    let crate::recognize::Recognition::Plate { plate, .. } = &**inner else { panic!("{inner:?}") };
    assert_eq!(plate.bosses.len(), 1, "{:?}", plate.bosses);
    assert!((plate.bosses[0].d - 10.0).abs() < 1e-3 && (plate.bosses[0].h - 6.0).abs() < 1e-3, "{:?}", plate.bosses);
    assert_eq!((rounds.len(), rings.len()), (4, 1));
    assert!(crate::check::volume_matches(*volume, mesh.volume()), "{volume} vs {}", mesh.volume());
}
