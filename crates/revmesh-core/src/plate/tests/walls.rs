use crate::mesh::{Mesh, cross, sub};
use crate::plate::P2;
use crate::plate::geometry::distance;
use crate::plate::walls::{Walls, resample};
use crate::recognize::{ArcSide, Axis, HoleSpec, PlateSpec, Recognition, recognize};
use crate::synth;

use super::{banded, found, found_layers, plate_reason, reason, spec};

#[test]
fn recognises_walls_meshed_in_bands() {
    let expected = spec(&[(20.0, 25.0, 8.0), (60.0, 25.0, 6.0)], Some(4.0));
    let mesh = banded(&synth::plate(&expected, 32, [0.0; 3]), 0.0, [40.0, 25.0]);
    assert_eq!(found(&mesh).0, expected);
}

#[test]
fn a_dent_in_a_banded_wall_is_no_plate() {
    let mesh = banded(&synth::plate(&spec(&[(20.0, 25.0, 8.0)], None), 32, [0.0; 3]), 0.5, [40.0, 25.0]);
    let why = reason(&mesh);
    assert!(why.contains("not a flat plate") || why.contains("faces differ"), "{why}");
}

/// A banded wall corner moved out to where the sharp corner would be is no wall: straight
/// sides end at their arcs' tangent points.
#[test]
#[allow(clippy::float_cmp)] // the same corner, as the generator wrote it into every facet
fn a_corner_out_of_its_arc_is_no_wall() {
    let spec = PlateSpec {
        x: 80.0,
        y: 50.0,
        z: 5.0,
        holes: vec![],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![1.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mut mesh = banded(&synth::plate(&spec, 32, [0.0; 3]), 0.0, [40.0, 25.0]);
    // The band corner nearest the bottom-left arc's middle goes to the sharp corner (0, 0).
    let arc_middle = [1.0 - std::f64::consts::FRAC_1_SQRT_2, 1.0 - std::f64::consts::FRAC_1_SQRT_2, 2.5];
    let nearest = mesh
        .triangles
        .iter()
        .flatten()
        .copied()
        .filter(|p| (p[2] - 2.5).abs() < 1e-9)
        .min_by(|p, q| {
            distance([p[0], p[1]], [arc_middle[0], arc_middle[1]]).total_cmp(&distance([q[0], q[1]], [arc_middle[0], arc_middle[1]]))
        })
        .expect("band corners");
    for t in &mut mesh.triangles {
        for p in t.iter_mut() {
            if *p == nearest {
                *p = [0.0, 0.0, 2.5];
            }
        }
    }
    let why = reason(&mesh);
    assert!(why.contains("not a flat plate") || why.contains("faces differ"), "{why}");
}

/// A solid between a top face (`outline` with `holes`) and a bottom face made of the same
/// corners moved by `shift`, walls joining them corner to corner: a sheared prism.
#[allow(clippy::float_cmp)] // corners compared as the generator wrote them
fn sheared(outline: &[P2], holes: &[Vec<P2>], z: f64, shift_outline: P2, shift_holes: P2) -> Mesh {
    let at = |p: P2, s: P2, h: f64| [p[0] + s[0], p[1] + s[1], h];
    let mut t: Vec<crate::mesh::Triangle> = Vec::new();
    for [a, b, c] in synth::triangulate(outline, holes) {
        t.push([at(a, [0.0; 2], z), at(b, [0.0; 2], z), at(c, [0.0; 2], z)]);
    }
    // The bottom face: the same triangulation, its outline and holes moved apart.
    let moved = |p: P2| {
        if holes.iter().flatten().any(|q| *q == p) { shift_holes } else { shift_outline }
    };
    for [a, b, c] in synth::triangulate(outline, holes) {
        t.push([at(a, moved(a), 0.0), at(c, moved(c), 0.0), at(b, moved(b), 0.0)]);
    }
    let reversed: Vec<Vec<P2>> = holes.iter().map(|r| r.iter().rev().copied().collect()).collect();
    for (ring, s) in std::iter::once((outline, shift_outline)).chain(reversed.iter().map(|r| (r.as_slice(), shift_holes))) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            t.push([at(a, s, 0.0), at(b, s, 0.0), at(b, [0.0; 2], z)]);
            t.push([at(a, s, 0.0), at(b, [0.0; 2], z), at(a, [0.0; 2], z)]);
        }
    }
    Mesh::new(t)
}

/// Shearing keeps the faces' areas and the volume of a prism, so only the walls tell. A hole
/// slanted by the shear goes through no face straight, and stays a mesh. A block sheared in X
/// over Z is still a straight prism along Y (its XZ cross-section does not change), so it is
/// recognised along Y with the parallelogram as its outline.
#[test]
#[allow(clippy::float_cmp)] // corners compared as the generator wrote them
fn sheared_walls_are_not_vertical() {
    let outline = [[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]];
    let ring = synth::rings(&[HoleSpec { x: 40.0, y: 25.0, d: 8.0, head: None, blind: None }], 32);
    let leaning_hole = sheared(&outline, &ring, 5.0, [0.0; 2], [0.5, 0.0]);
    let why = plate_reason(&leaning_hole);
    assert!(why.contains("not vertical") || why.contains("straight through"), "{why}");
    // In layers along Y it is a cut running at an angle.
    let layers = found_layers(&leaning_hole);
    assert_eq!((layers.bands.len(), layers.sides.len()), (1, 1));
    assert!((layers.volume() - leaning_hole.volume()).abs() < 2.0, "{} for {}", layers.volume(), leaning_hole.volume());
    let leaning_block = sheared(&outline, &[], 5.0, [0.5, 0.0], [0.0; 2]);
    let Recognition::Profile { profile, offset, axis } = recognize(&leaning_block) else {
        panic!("not recognised: {:?}", recognize(&leaning_block))
    };
    assert_eq!(axis, Axis::Y);
    assert_eq!(profile.corners, [[0.0, 0.0], [80.0, 0.0], [80.5, 5.0], [0.5, 5.0]]);
    assert_eq!(profile.z, 50.0);
    assert_eq!(offset, [0.0, 0.0, 5.0]);
}

/// A banded wall whose bottom band is shifted: the band corners lie on the wall, the bottom
/// ones do not.
#[test]
#[allow(clippy::float_cmp)] // corners compared as the generator wrote them
fn a_shifted_bottom_band_is_not_vertical() {
    let spec = PlateSpec {
        x: 80.0,
        y: 50.0,
        z: 5.0,
        holes: vec![],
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
    let mut mesh = banded(&synth::plate(&spec, 32, [0.0; 3]), 0.0, [40.0, 25.0]);
    // Shift the whole bottom 0.5 mm along X: the mesh stays closed, the faces keep their
    // areas and the volume stays that of a prism, so only the walls' bottom corners tell.
    for t in &mut mesh.triangles {
        for p in t.iter_mut() {
            if p[2] == 0.0 {
                p[0] += 0.5;
            }
        }
    }
    let why = reason(&mesh);
    assert!(why.contains("not vertical"), "{why}");
}

/// A diamond's long diagonal sides go into the cells along them only, not into every cell
/// of their bounding boxes (about 256 x 256 here).
#[test]
fn diagonal_walls_fill_few_cells() {
    let diamond = [[50.0, 0.0], [100.0, 50.0], [50.0, 100.0], [0.0, 50.0]];
    let walls = Walls::new(&diamond, &[], &[], &[], &[], &[], None, &[], &[], &[], &[], 0, 100.0, 1e-3);
    assert!(walls.cells.len() < 10_000, "{} cells", walls.cells.len());
    assert!(walls.holds([75.0, 25.0]) && walls.holds([25.0, 75.0]));
    assert!(!walls.holds([50.0, 50.0]) && !walls.holds([75.0, 26.0]));
}

/// An arc side's endpoint chord is no straight wall (codex finding on #68): with it indexed, a
/// wall tapering to the chord would pass the checks; without it only the arc's circle and the
/// meshed facets hold.
#[test]
fn an_arc_sides_chord_is_no_wall() {
    let corners = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let arcs = [None, None, Some(ArcSide { centre: [30.0, 40.0], r: 30.0, cw: false }), None];
    let walls = Walls::new(&corners, &[], &[], &[], &arcs, &[], None, &[], &[], &[], &[], 0, 100.0, 1e-3);
    assert!(walls.holds([30.0, 70.0]), "on the arc");
    assert!(walls.holds([30.0, 0.0]), "on a straight side");
    assert!(!walls.holds([30.0, 40.0]), "the chord's middle (the circle's centre) lies inside");
    assert!(!walls.holds_chord(corners[2], corners[3]), "the arc side's chord");
    // The same side without an arc on it is a straight wall.
    let walls = Walls::new(&corners, &[], &[], &[], &[None; 4], &[], None, &[], &[], &[], &[], 0, 100.0, 1e-3);
    assert!(walls.holds([30.0, 40.0]) && walls.holds_chord(corners[2], corners[3]));
}

/// A 200 x 200 x 5 plate whose bottom corner is clipped from (1, 0, 0) to (0, 1, 0), a slanted
/// facet joining them to (0, 0, 5): its corners all lie on the sides, its bottom edge does not.
#[test]
fn a_facet_across_a_corner_is_no_wall() {
    let (s, z) = (200.0, 5.0);
    let mut t: Vec<crate::mesh::Triangle> = vec![
        // Top and bottom.
        [[0.0, 0.0, z], [s, 0.0, z], [s, s, z]],
        [[0.0, 0.0, z], [s, s, z], [0.0, s, z]],
        [[1.0, 0.0, 0.0], [s, 0.0, 0.0], [s, s, 0.0]],
        [[1.0, 0.0, 0.0], [s, s, 0.0], [0.0, s, 0.0]],
        [[1.0, 0.0, 0.0], [0.0, s, 0.0], [0.0, 1.0, 0.0]],
        // Walls, the clipped corner among them.
        [[1.0, 0.0, 0.0], [s, 0.0, 0.0], [s, 0.0, z]],
        [[1.0, 0.0, 0.0], [s, 0.0, z], [0.0, 0.0, z]],
        [[s, 0.0, 0.0], [s, s, 0.0], [s, s, z]],
        [[s, 0.0, 0.0], [s, s, z], [s, 0.0, z]],
        [[s, s, 0.0], [0.0, s, 0.0], [0.0, s, z]],
        [[s, s, 0.0], [0.0, s, z], [s, s, z]],
        [[0.0, s, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, z]],
        [[0.0, s, 0.0], [0.0, 0.0, z], [0.0, s, z]],
        [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, z]],
    ];
    // Turn every facet to face away from the middle (the solid is convex).
    let middle = [s / 2.0, s / 2.0, z / 2.0];
    for tri in &mut t {
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let centre = [
            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
        ];
        if crate::mesh::dot(n, sub(centre, middle)) < 0.0 {
            tri.swap(1, 2);
        }
    }
    let mesh = Mesh::new(t);
    assert!(mesh.volume() > 0.0);
    let why = plate_reason(&mesh);
    assert!(why.contains("not vertical"), "{why}");
    // In layers the corner is cut off at an angle.
    let layers = found_layers(&mesh);
    assert_eq!((layers.bands.len(), layers.sides.len()), (1, 1));
    assert!((layers.volume() - mesh.volume()).abs() < 1e-3, "{} for {}", layers.volume(), mesh.volume());
}

/// A shallow spline's tolerance-based polyline has few points over a long side; the wall grid's
/// samples must be interpolated along its segments, so every cell near the curve gets a spline
/// candidate and `holds` finds the spline mid-side (review finding on #150).
#[test]
fn spline_wall_grid_interpolates_shallow_curves() {
    let spline = crate::recognize::SplineSide { pts: vec![[0.0, 0.0], [50.0, 0.02], [100.0, 0.0]] };
    let poly = crate::plate::spline_polyline(&spline.pts, 8);
    let cell = 100.0 / 256.0;
    let samples = resample(&poly, 2.0 * cell);
    assert!(samples.len() > poly.len(), "interpolated: {} samples from {} points", samples.len(), poly.len());
    for w in samples.windows(2) {
        let gap = distance(w[0], w[1]);
        assert!(gap <= 2.0 * cell + 1e-9, "gap {gap} beyond the spacing");
    }
    // A Walls over a plate whose bottom side is that spline holds a point on the curve mid-side.
    let corners: Vec<P2> = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 10.0], [0.0, 10.0]];
    let splines = vec![Some(spline), None, None, None];
    let walls = Walls::new(&corners, &[], &[], &[], &[], &splines, None, &[], &[], &[], &[], 0, 100.0, 1e-3);
    let dense = crate::plate::spline_polyline_tol(&splines[0].as_ref().expect("a spline").pts, 1e-3);
    for p in [dense[dense.len() / 4], dense[dense.len() / 2], dense[3 * dense.len() / 4]] {
        assert!(walls.holds(p), "the spline is indexed at {p:?}");
    }
}

/// The carried remainder in `resample` is not double-counted: resampling a dense straight
/// polyline at a spacing larger than the segments emits only points inside the input range
/// (review finding on #150).
#[test]
fn resample_carry_is_not_double_counted() {
    let dense: Vec<P2> = (0..=10).map(|i| [f64::from(i) / 10.0, 0.0]).collect();
    let samples = resample(&dense, 1.0);
    assert_eq!(samples.len(), 2, "just the endpoints: {samples:?}");
    assert!(samples.iter().all(|p| (0.0..=1.0).contains(&p[0])), "no extrapolated points: {samples:?}");
    // At a spacing within the polyline, samples stay inside and gap-bounded.
    let samples = resample(&dense, 0.3);
    assert!(samples.iter().all(|p| (0.0..=1.0).contains(&p[0])), "no extrapolated points: {samples:?}");
    for w in samples.windows(2) {
        assert!(distance(w[0], w[1]) <= 0.3 + 1e-9, "gap {}", distance(w[0], w[1]));
    }
}
