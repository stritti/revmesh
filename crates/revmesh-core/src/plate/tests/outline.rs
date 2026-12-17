use std::f64::consts::PI;

use crate::plate::P2;
use crate::plate::geometry::distance;
use crate::recognize::{ArcSide, HoleSpec, PlateSpec, ProfileSpec, SplineSide, recognize};
use crate::synth;

use super::{banded, ell, found, found_profile, spec};

#[test]
fn recognises_finely_faceted_corners() {
    let expected = spec(&[(40.0, 25.0, 10.0)], Some(0.5));
    assert_eq!(found(&synth::plate(&expected, 720, [0.0; 3])).0, expected);
}

/// Single-precision coordinates (binary STL) put noise on finely faceted corners that a
/// circle through three neighbouring corners magnifies; the whole arc must be fitted.
#[test]
fn recognises_fine_corners_from_single_precision_files() {
    for (r, segments) in [(2.0, 128), (2.0, 256), (0.5, 128), (5.0, 720)] {
        let expected = spec(&[(40.0, 25.0, 10.0)], Some(r));
        let mesh = synth::plate(&expected, segments, [0.0; 3]);
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        assert_eq!(found(&reread).0, expected, "radius {r}, {segments} segments");
        let l = ell(Some(r));
        let mesh = synth::profile(&l, segments, [12.5, 7.0, 0.0]);
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        assert_eq!(found_profile(&reread).0, l, "L, radius {r}, {segments} segments");
    }
}

#[test]
fn recognises_an_l_shaped_outline_with_inside_and_outside_corners() {
    for r in [None, Some(2.0)] {
        let expected = ell(r);
        let (profile, offset) = found_profile(&synth::profile(&expected, 32, [0.0; 3]));
        assert_eq!(profile, expected, "radius {r:?}");
        assert_eq!(offset, [0.0; 3]);
    }
}

#[test]
fn recognises_an_offset_l_from_a_single_precision_file() {
    let expected = ell(Some(3.0));
    let mesh = synth::profile(&expected, 48, [100.0, -20.0, 0.0]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (profile, offset) = found_profile(&reread);
    assert_eq!(profile, expected);
    assert_eq!(offset, [100.0, -20.0, 0.0]);
}

#[test]
fn recognises_slanted_sides() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [50.0, 0.0], [60.0, 20.0], [25.0, 35.0], [0.0, 20.0]],
        z: 4.0,
        holes: vec![HoleSpec { x: 25.0, y: 15.0, d: 8.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: vec![3.0; 5],

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 64, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found_profile(&reread).0, expected);
}

/// Roadmap 6.4: every rounded corner keeps its own radius — here 2, 3, 5 and 4 mm on a
/// 70 x 40 x 6 mm plate, counter-clockwise from the origin corner.
#[test]
fn recognises_a_plate_with_different_corner_radii() {
    let expected = PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 35.0, y: 20.0, d: 8.0, head: None, blind: None }],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![2.0, 3.0, 5.0, 4.0],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = synth::plate(&expected, 48, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found(&reread).0, expected);
}

/// An L with a different radius on its corners (two pairs sharing one), the inside corner
/// included.
#[test]
fn recognises_an_l_with_different_corner_radii() {
    let mut expected = ell(None);
    expected.outline_fillet_rs = vec![2.0, 2.0, 3.0, 4.0, 4.0, 5.0];
    let mesh = synth::profile(&expected, 48, [12.5, 7.0, 0.0]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found_profile(&reread).0, expected);
}

/// Roadmap 8.4: only some corners rounded (three of four) is recognised, with one radius per
/// corner — 0 for the sharp one.
#[test]
fn recognises_a_plate_with_only_some_corners_rounded() {
    let mut mixed = spec(&[(40.0, 25.0, 10.0)], Some(3.0));
    mixed.outline_fillet_rs = vec![3.0, 3.0, 3.0, 0.0];
    let mesh = synth::plate(&mixed, 48, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found(&reread).0, mixed);
}

/// Roadmap 8.4: the same on any outline — an L with sharp corners among rounded ones, the
/// inside corner included.
#[test]
fn recognises_a_profile_with_only_some_corners_rounded() {
    let mut mixed = ell(None);
    mixed.outline_fillet_rs = vec![2.0, 0.0, 3.0, 4.0, 0.0, 5.0];
    let mesh = synth::profile(&mixed, 48, [12.5, 7.0, 0.0]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    assert_eq!(found_profile(&reread).0, mixed);
}

/// Roadmap 5.2: a side of the outline that is a circular arc is recognised as an arc side —
/// here the top of a 60 x 40 mm plate bulging out as a semicircle of radius 30 about its middle.
#[test]
fn recognises_an_arc_side_in_the_outline() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0, 40.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    for segments in [4, 32] {
        let mesh = synth::profile(&expected, segments, [0.0; 3]);
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        let (profile, offset) = found_profile(&reread);
        assert_eq!(profile, expected, "{segments} segments");
        assert_eq!(offset, [0.0; 3]);
    }
}

/// A stadium outline — two straight sides and a semicircle arc side at each end — is
/// recognised as a profile of four corners with two arc sides (the profile sits in its
/// bounding box's frame, so the left bulge to x = -10 puts the origin at [-10, 10, 0]).
#[test]
fn recognises_a_stadium_outline_as_two_arc_sides() {
    let shape = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 10.0], [40.0, 10.0], [40.0, 30.0], [0.0, 30.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![
            None,
            Some(ArcSide { centre: [40.0, 20.0], r: 10.0, cw: false }),
            None,
            Some(ArcSide { centre: [0.0, 20.0], r: 10.0, cw: false }),
        ],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&shape, 16, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (profile, offset) = found_profile(&reread);
    assert_eq!(offset, [-10.0, 10.0, 0.0]);
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[10.0, 0.0], [50.0, 0.0], [50.0, 20.0], [10.0, 20.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![
            None,
            Some(ArcSide { centre: [50.0, 10.0], r: 10.0, cw: false }),
            None,
            Some(ArcSide { centre: [10.0, 10.0], r: 10.0, cw: false }),
        ],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert_eq!(profile, expected);
}

#[test]
fn chamfered_corners_make_an_eight_sided_outline() {
    // One facet per quarter circle is a 45° chamfer: an exact eight-sided outline.
    let (profile, _) = found_profile(&synth::plate(&spec(&[], Some(5.0)), 4, [0.0; 3]));
    let corners = vec![[5.0, 0.0], [75.0, 0.0], [80.0, 5.0], [80.0, 45.0], [75.0, 50.0], [5.0, 50.0], [0.0, 45.0], [0.0, 5.0]];
    assert_eq!(
        profile,
        ProfileSpec {
            edge_fillet_r: None,
            corners,
            z: 5.0,
            holes: vec![],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            outline_pockets: Vec::new(),
            bosses: vec![],
            slots: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            outline_fillet_rs: Vec::new(),
            ellipse: None,
        }
    );
}

/// Roadmap 5.2: a round outline is recognised as a full circle — two corners on it with a
/// semicircular arc side between them either way — not refused as a mesh, also from a
/// single-precision file.
#[test]
fn round_outline_is_a_circle_of_two_arc_sides() {
    let circle: Vec<P2> = (0..64).map(|i| f64::from(i) * PI / 32.0).map(|a| [30.0 + 30.0 * a.cos(), 30.0 + 30.0 * a.sin()]).collect();
    let mesh = synth::prism(&circle, &[], 5.0, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    for mesh in [&mesh, &reread] {
        let (profile, offset) = found_profile(mesh);
        assert_eq!(offset, [0.0; 3]);
        assert!((profile.z - 5.0).abs() < 1e-12);
        assert_eq!(profile.corners.len(), 2, "two corners: {:?}", profile.corners);
        let arcs = profile.arc_sides();
        assert_eq!(arcs.len(), 2);
        let (Some(a), Some(b)) = (arcs[0], arcs[1]) else { panic!("two arc sides") };
        assert!(distance(a.centre, [30.0, 30.0]) < 5e-3, "the fitted centre snaps: {a:?}");
        assert!((a.r - 30.0).abs() < 5e-3 && distance(b.centre, a.centre) < 1e-9 && (b.r - a.r).abs() < 1e-12, "one circle: {a:?} {b:?}");
        for c in &profile.corners {
            assert!((distance(*c, a.centre) - a.r).abs() < 5e-3, "a corner on the circle: {c:?}");
        }
        assert!(profile.is_round());
        let volume = PI * 30.0 * 30.0 * 5.0;
        assert!((profile.volume() - volume).abs() / volume < 0.01, "volume {} vs {volume}", profile.volume());
    }
}

/// Roadmap 5.2, open point 1: an outline that is one full ellipse is recognised as an elliptical
/// outline — one `EllipseSpec`, no corners — not refused as a mesh, also from a single-precision
/// file, rotated or not. The output parameters snap to 1 µm / 0.01° and the rebuilt volume
/// matches the mesh's.
#[test]
fn an_elliptical_outline_is_recognised() {
    let on = |e: &[f64; 5], t: f64| {
        let (s, c) = e[4].sin_cos();
        [e[0] + e[2] * t.cos() * c - e[3] * t.sin() * s, e[1] + e[2] * t.cos() * s + e[3] * t.sin() * c]
    };
    for e in [[40.0, 30.0, 30.0, 18.0, 0.0], [40.0, 30.0, 30.0, 18.0, 25.0_f64.to_radians()]] {
        let ring: Vec<P2> = (0..64).map(|i| on(&e, 2.0 * PI * f64::from(i) / 64.0)).collect();
        let mesh = synth::prism(&ring, &[], 5.0, [0.0; 3]);
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        // The spec is relative to the mesh's lowest corner (the ellipse's bounding box's).
        for mesh in [&mesh, &reread] {
            let (profile, offset) = found_profile(mesh);
            assert_eq!(offset[2], 0.0, "{offset:?}");
            assert!(profile.corners.is_empty() && profile.arc_sides().is_empty(), "no corners: {profile:?}");
            let got = profile.ellipse.expect("an elliptical outline");
            assert!((got.centre[0] + offset[0] - e[0]).abs() < 5e-3 && (got.centre[1] + offset[1] - e[1]).abs() < 5e-3, "{got:?}");
            assert!((got.a - e[2]).abs() < 5e-3 && (got.b - e[3]).abs() < 5e-3, "{got:?}");
            let d = (got.angle - e[4]).rem_euclid(PI);
            assert!(d.min(PI - d) < 1e-4, "{got:?}");
            let volume = PI * e[2] * e[3] * 5.0;
            assert!((profile.volume() - volume).abs() / volume < 0.01, "volume {} vs {volume}", profile.volume());
            assert!(profile.size()[0] <= 2.0 * e[2] + 1e-9 && profile.size()[1] <= 2.0 * e[2] + 1e-9);
        }
    }
    // A full loop that is no ellipse (a squircle) is no plate outline. (The combined recogniser
    // may still read its 64 corners as a polygon.)
    let squircle = super::squircle([40.0, 25.0], 30.0, 18.0, 64);
    let refusal = crate::plate::recognize_plate(&synth::prism(&squircle, &[], 5.0, [0.0; 3]), true).expect_err("no plate");
    assert!(refusal.to_string().contains("no spline side"), "{refusal}");
}

/// An outline that is one long curve which is neither a circular arc nor a full ellipse (a
/// squircle here) is read quickly however finely it is faceted: its gentle runs fit no circle,
/// so they are fitted as spline sides (roadmap 5.2, open point 1) — a whole loop in one run that
/// is no ellipse still stays a mesh. The time bound is coarse on purpose: it guards against the
/// old corner-by-corner rescan (minutes for thousands of facets), not against a slow or
/// instrumented runner.
#[test]
fn long_curves_are_read_quickly() {
    let started = std::time::Instant::now();
    for corners in [2_000, 8_000] {
        let squircle = super::squircle([50.0, 25.0], 50.0, 25.0, corners);
        let (profile, _) = found_profile(&synth::prism(&squircle, &[], 5.0, [0.0; 3]));
        assert!(profile.splines.iter().any(Option::is_some), "{corners} corners: {profile:?}");
    }
    // A coarse squircle is one run all the way round and no ellipse: no plate outline.
    let squircle = super::squircle([40.0, 25.0], 30.0, 18.0, 64);
    let refusal = crate::plate::recognize_plate(&synth::prism(&squircle, &[], 5.0, [0.0; 3]), true).expect_err("no plate");
    assert!(refusal.to_string().contains("no spline side"), "{refusal}");
    assert!(started.elapsed().as_secs_f64() < 90.0, "took {:?}", started.elapsed());
}

/// Arcs that stop 0.045 radians short of their sides meet them at a kink too small for the
/// angle check next to long sides, and their circles miss the sides by about 0.02 mm, so they
/// are no fillets — but as arc sides with sharp corners between them they are recognised.
#[test]
fn arcs_short_of_their_sides_are_no_fillets() {
    let (x, y, r, gap, facets) = (80.0, 50.0, 20.0, 0.045, 128);
    let centres = [[x - r, r, -PI / 2.0], [x - r, y - r, 0.0], [r, y - r, PI / 2.0], [r, r, PI]];
    let mut outline = Vec::new();
    for [cx, cy, start] in centres {
        for k in 0..=facets {
            let a = start + gap + (PI / 2.0 - 2.0 * gap) * f64::from(k) / f64::from(facets);
            outline.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    let mesh = synth::prism(&outline, &[], 5.0, [0.0; 3]);
    let (profile, _) = found_profile(&mesh);
    // Not fillets (no corner radius), but arc sides with sharp corners between them.
    assert_eq!(profile.outline_fillet_rs, [] as [f64; 0]);
    assert_eq!(profile.corners.len(), 8);
    let arcs: Vec<ArcSide> = profile.arc_sides().iter().flatten().copied().collect();
    assert_eq!(arcs.len(), 4);
    assert!(arcs.iter().all(|a| (a.r - r).abs() < 0.001), "{arcs:?}");
}

/// Small rounds of many facets next to long sides, in single precision.
#[test]
fn small_fine_rounds() {
    let expected = PlateSpec {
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
        outline_fillet_rs: vec![0.5; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let mesh = crate::stl::parse(&crate::stl::write_binary(&synth::plate(&expected, 96, [0.0; 3]))).expect("round trip");
    assert_eq!(found(&mesh).0, expected);
}

/// A cog of 2,000 sharp corners with walls in bands is checked in one pass over its corners.
/// The time bound is coarse on purpose: it guards against a corner-by-corner rescan, not
/// against a slow or instrumented runner.
#[test]
fn many_cornered_banded_outlines_are_quick() {
    let n = 2000;
    let cog: Vec<P2> = (0..n)
        .map(|i| {
            let a = 2.0 * PI * f64::from(i) / f64::from(n);
            let r = if i % 2 == 0 { 40.0 } else { 38.0 };
            [50.0 + r * a.cos(), 50.0 + r * a.sin()]
        })
        .collect();
    let mesh = banded(&synth::prism(&cog, &[], 5.0, [0.0; 3]), 0.0, [50.0, 50.0]);
    let started = std::time::Instant::now();
    let _ = recognize(&mesh);
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
}

/// Extra corners in the middle of the outline's facets (top and bottom alike) change nothing.
#[test]
fn subdivided_outline_facets() {
    let expected = PlateSpec {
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
        outline_fillet_rs: vec![3.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    let outline = synth::rounded(&[[0.0, 0.0], [80.0, 0.0], [80.0, 50.0], [0.0, 50.0]], &[3.0; 4], 32);
    let mut split = Vec::new();
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        if distance(a, b) > 0.0 {
            split.push(a);
            split.push([f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])]);
        }
    }
    assert_eq!(found(&synth::prism(&split, &[], 5.0, [0.0; 3])).0, expected);
}

/// A round outline of 4,000 facets alternating 1 : 3 in length is scanned once, not from every
/// corner (which took seconds), and recognised as a circle. The time bound is coarse on
/// purpose: it guards against that rescan, not against a slow or instrumented runner.
#[test]
fn uneven_round_outlines_are_recognised_quickly() {
    let steps: Vec<f64> = (0..4000).map(|i| if i % 2 == 0 { 1.0 } else { 3.0 }).collect();
    let total: f64 = steps.iter().sum();
    let mut angle = 0.0_f64;
    let circle: Vec<P2> = steps
        .iter()
        .map(|s| {
            let p = [20.0 + 20.0 * angle.cos(), 20.0 + 20.0 * angle.sin()];
            angle += 2.0 * PI * s / total;
            p
        })
        .collect();
    let started = std::time::Instant::now();
    let (profile, _) = found_profile(&synth::prism(&circle, &[], 5.0, [0.0; 3]));
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
    assert_eq!(profile.corners.len(), 2, "two corners: {:?}", profile.corners);
    let arcs = profile.arc_sides();
    assert_eq!(arcs.len(), 2);
    let (Some(a), Some(b)) = (arcs[0], arcs[1]) else { panic!("two arc sides") };
    assert!(distance(a.centre, [20.0, 20.0]) < 1e-3 && (a.r - 20.0).abs() < 1e-2, "the fitted circle: {a:?}");
    assert!(distance(b.centre, a.centre) < 1e-9 && (b.r - a.r).abs() < 1e-12, "one circle: {b:?}");
}

/// Corners rounded almost all the way along the short sides leave short straight sides
/// between the arcs, whose far corners lie within the tolerance of the circle.
#[test]
fn short_sides_between_large_rounds() {
    let expected = PlateSpec {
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
        outline_fillet_rs: vec![24.95; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    };
    assert_eq!(found(&synth::plate(&expected, 32, [0.0; 3])).0, expected);
}

/// An arc side joined to a slanted side at a turn greater than the curve limit still spans all
/// its facets: the semicircular top here meets its right side at about 37 degrees, and the
/// outline keeps its four corners (codex finding on #68).
#[test]
fn arc_run_starts_after_a_sharp_junction() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [90.0, 40.0], [30.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [60.0, 40.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 16, [0.0; 3]);
    let (profile, _) = found_profile(&mesh);
    assert_eq!(profile, expected);
}

/// Two circular sides meeting at a sharp corner are fitted independently: the length-only
/// carry must not join their runs into one, whose single-circle fit fails (codex finding on
/// #68 — a straight base under radius-25 arcs centred at [-15, 0] and [15, 0] meeting at
/// [0, 20], 32 facets each, was refused as "not a circular arc").
#[test]
fn arc_sides_meeting_at_a_sharp_corner_are_fitted_independently() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [20.0, 0.0], [10.0, 20.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![
            None,
            Some(ArcSide { centre: [-5.0, 0.0], r: 25.0, cw: false }),
            Some(ArcSide { centre: [25.0, 0.0], r: 25.0, cw: false }),
        ],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 32, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    let (profile, offset) = found_profile(&reread);
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(profile, expected);
}

/// A chord and its quarter-circle arc close a valid two-corner outline (a quarter pie). The
/// chord's ends touch the bounding box's lowest corner, so the profile sits in a frame at
/// [20, 20, 0].
#[test]
fn chord_and_arc_close_a_two_corner_outline() {
    let (cx, cy, r) = (20.0, 20.0, 20.0);
    let shape = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[cx + r, cy], [cx, cy + r]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![Some(ArcSide { centre: [cx, cy], r, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&shape, 16, [0.0; 3]);
    let (profile, offset) = found_profile(&mesh);
    assert_eq!(offset, [cx, cy, 0.0]);
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[r, 0.0], [0.0, r]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![Some(ArcSide { centre: [0.0, 0.0], r, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    assert_eq!(profile, expected);
    assert!((profile.volume() - mesh.volume()).abs() / mesh.volume() < 0.01, "{} vs {}", profile.volume(), mesh.volume());
}

/// A banded arc wall (its facets split at mid-height, corners between the faces on the fitted
/// circle) passes the wall checks through the arc side's fitted circle.
#[test]
fn banded_arc_walls_pass_the_wall_checks() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0, 40.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = banded(&synth::profile(&spec, 8, [0.0; 3]), 0.0, [30.0, 20.0]);
    let (profile, _) = found_profile(&mesh);
    assert_eq!(profile, spec);
}

/// Snapping can shave an arc's radius below half the distance of its snapped endpoints, which
/// would leave the sketch's Diameter constraint unsolvable; the radius is kept large enough.
#[test]
fn arc_radius_covers_its_snapped_chord() {
    let spec = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0008, 0.0], [60.0008, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0004, 40.0], r: 30.0004, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&spec, 32, [0.0; 3]);
    let (profile, _) = found_profile(&mesh);
    let arc = profile.arc_sides()[2].expect("arc side");
    let chord = distance(profile.corners[2], profile.corners[3]);
    assert!(2.0 * arc.r >= chord - 1e-9, "diameter {} < chord {chord}", 2.0 * arc.r);
}

/// A concave arc side (a notch) sweeps clockwise around its circle and is recognised as an arc
/// side with `cw` set: a 100 x 100 plate with a radius-1 semicircular notch in its top edge reads
/// as six corners with the arc side between the notch's two ends, and the rebuilt volume matches
/// the mesh's (the segment comes out of the chord polygon's area).
#[test]
fn a_concave_arc_side_is_recognised() {
    let (cx, cy, r) = (50.0, 100.0, 1.0);
    let seg = 32;
    let mut outline: Vec<P2> = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [cx + r, cy]];
    for k in 1..seg {
        let t = -PI * f64::from(k) / f64::from(seg); // clockwise from angle 0 to -pi: the notch dips down
        outline.push([cx + r * t.cos(), cy + r * t.sin()]);
    }
    outline.push([cx - r, cy]);
    outline.push([0.0, 100.0]);
    let mesh = synth::prism(&outline, &[], 4.0, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    for mesh in [&mesh, &reread] {
        let (profile, offset) = found_profile(mesh);
        assert_eq!(offset, [0.0; 3]);
        assert_eq!(profile.corners.len(), 6, "the notch's two ends stay corners: {:?}", profile.corners);
        let arcs: Vec<ArcSide> = profile.arc_sides().iter().flatten().copied().collect();
        assert_eq!(arcs.len(), 1, "one arc side: {:?}", profile.arc_sides());
        let arc = arcs[0];
        assert!(arc.cw, "concave: {arc:?}");
        assert!((arc.r - r).abs() < 1e-3, "{arc:?}");
        assert!((arc.centre[0] - cx).abs() < 1e-3 && (arc.centre[1] - cy).abs() < 1e-3, "{arc:?}");
        assert!((profile.volume() - mesh.volume()).abs() / mesh.volume() < 0.01, "{} vs {}", profile.volume(), mesh.volume());
    }
}

/// A spec with a concave arc side synthesises with the notch faceted clockwise, so a
/// spec-to-mesh round trip — through a binary STL's single precision — recognises the same spec
/// back.
#[test]
fn a_spec_with_a_concave_arc_side_round_trips_through_a_mesh() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [51.0, 100.0], [49.0, 100.0], [0.0, 100.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, None, Some(ArcSide { centre: [50.0, 100.0], r: 1.0, cw: true }), None, None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 32, [0.0; 3]);
    let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
    for mesh in [&mesh, &reread] {
        let (profile, offset) = found_profile(mesh);
        assert_eq!(offset, [0.0; 3]);
        assert_eq!(profile, expected);
    }
}

/// Straight sides about as long as the arc's facets adjoin a gentle junction and would be carried
/// into the run; their far corners lie off the circle, so the run is trimmed to the arc before the
/// fit (a 60 x 5 base under a radius-30 semicircle in 32 facets is an arc-sided outline, not
/// "not a circular arc").
#[test]
fn adjoining_short_straight_sides_are_trimmed_from_the_arc_fit() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 5.0], [0.0, 5.0]],
        z: 4.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: vec![None, None, Some(ArcSide { centre: [30.0, 5.0], r: 30.0, cw: false }), None],
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let mesh = synth::profile(&expected, 16, [0.0; 3]);
    let (profile, offset) = found_profile(&mesh);
    assert_eq!(offset, [0.0; 3]);
    assert_eq!(profile, expected);
}

/// The wall checks need the arc side's exact fitted circle: snapping centre and radius
/// independently would move the wall by more than the tolerance on a small part. Only the output
/// parameters snap.
#[test]
fn arc_sides_keep_the_exact_fit_and_only_the_params_snap() {
    use super::super::outline::{OutlineShape, outline_shape};
    let (cx, cy, r) = (5.00049, 5.00049, 5.00049);
    let seg = 32;
    let a = [cx + r, cy];
    let b = [cx - r, cy];
    let mut outline: Vec<P2> = vec![[b[0], 0.0], [a[0], 0.0], a];
    for k in 1..seg {
        let t = PI * f64::from(k) / f64::from(seg);
        outline.push([cx + r * t.cos(), cy + r * t.sin()]);
    }
    outline.push(b);
    let OutlineShape { arcs: side_arcs, ellipse, .. } = outline_shape(&outline, 0.001).expect("an arc side");
    assert!(ellipse.is_none());
    let arc = side_arcs.iter().flatten().next().expect("one arc side");
    assert!(distance(arc.centre, [cx, cy]) < 1e-9 && (arc.r - r).abs() < 1e-9, "the exact fit: {arc:?}");
    assert!(arc.centre[0] - 5.0 > 1e-4, "the fitted centre goes out unsnapped: {arc:?}");
    let mesh = synth::prism(&outline, &[], 4.0, [0.0; 3]);
    let (profile, offset) = found_profile(&mesh);
    assert_eq!(offset, [0.0; 3]);
    let arcs: Vec<ArcSide> = profile.arc_sides().iter().flatten().copied().collect();
    // The centre snaps to 1 um (positions keep the exact fit for the wall checks), the radius to
    // the coarsest round step (5.00049 is 0.5 um from 5) and covers half the snapped chord.
    assert_eq!(arcs, vec![ArcSide { centre: [5.0, 5.0], r: 5.0005, cw: false }], "the params snap");
}

/// A run all the way round one circle reads as a round outline: the run's two farthest corners
/// (opposite each other on the circle) with a semicircular arc side between them either way, and
/// no rounded corners.
#[test]
fn a_round_outline_reads_as_two_corners_and_two_semicircles() {
    use super::super::outline::{OutlineShape, outline_shape};
    let seg = 48;
    let outline: Vec<P2> = (0..seg)
        .map(|i| {
            let t = 2.0 * PI * f64::from(i) / f64::from(seg);
            [12.0 + 8.0 * t.cos(), 12.0 + 8.0 * t.sin()]
        })
        .collect();
    let OutlineShape { corners, radii: fillet, arcs: side_arcs, ellipse, .. } = outline_shape(&outline, 0.001).expect("a round outline");
    assert!(ellipse.is_none());
    assert_eq!(corners.len(), 2, "{corners:?}");
    assert!(fillet.is_empty(), "{fillet:?}");
    assert_eq!(side_arcs.len(), 2);
    let (Some(a), Some(b)) = (side_arcs[0], side_arcs[1]) else { panic!("two arc sides") };
    assert!(distance(a.centre, [12.0, 12.0]) < 1e-9 && (a.r - 8.0).abs() < 1e-9, "the fitted circle: {a:?}");
    assert!(distance(b.centre, a.centre) < 1e-12 && (a.r - b.r).abs() < 1e-12, "both semicircles of one circle: {b:?}");
    assert!((distance(corners[0], corners[1]) - 16.0).abs() < 1e-9, "opposite corners: {corners:?}");
}

/// A zigzag of straight sides whose corners alternate between gentle left and right turns
/// stays a polygon: the alternating turns must not be carried into one circular-run candidate,
/// whose failed circle fit would reject the outline as "not a circular arc" (codex finding on
/// #68).
#[test]
fn a_straight_zigzag_stays_a_polygon() {
    use super::super::outline::{OutlineShape, outline_shape};
    let outline: Vec<P2> =
        vec![[0.0, 0.0], [60.0, 0.0], [60.0, 20.0], [50.0, 22.0], [40.0, 20.0], [30.0, 22.0], [20.0, 20.0], [10.0, 22.0], [0.0, 20.0]];
    let OutlineShape { corners, radii: fillet, arcs: side_arcs, .. } = outline_shape(&outline, 0.001).expect("the zigzag stays a polygon");
    assert_eq!(corners.len(), 9, "all nine corners stay: {corners:?}");
    assert!(fillet.is_empty() && side_arcs.iter().all(Option::is_none), "no arc side, no corner round");
}

/// A short run of consistently gently turning edges that fits no circle is a polygonal run, not
/// a curve: its sides stay straight edges instead of refusing the outline (codex finding on #68;
/// longer non-circular curves still refuse, see `long_curves_are_refused_quickly`).
#[test]
fn a_short_gently_turning_run_stays_a_polygon() {
    use super::super::outline::{OutlineShape, outline_shape};
    let outline: Vec<P2> = vec![[0.0, 0.0], [60.0, 0.0], [60.0, 20.0], [50.0, 25.0], [40.0, 28.0], [30.0, 29.0], [0.0, 20.0]];
    let OutlineShape { corners, radii: fillet, arcs: side_arcs, .. } =
        outline_shape(&outline, 0.001).expect("the short run stays a polygon");
    assert_eq!(corners.len(), 7, "all seven corners stay: {corners:?}");
    assert!(fillet.is_empty() && side_arcs.iter().all(Option::is_none), "no arc side, no corner round");
}

/// Roadmap 5.2: a side that is no circular arc and no full ellipse is recognised as a spline
/// side — a natural cubic spline through as few of the run's corners as keep them all within
/// the tolerance. Here a parabolic arch (a 60 x 30 plate whose top side bulges to y = 44) is read as
/// four corners with one spline side, also from a single-precision file; the fitted spline
/// holds every facet corner of the synthesised arch within the tolerance.
#[test]
fn a_spline_side_in_the_outline_is_recognised() {
    let arch = SplineSide {
        pts: vec![
            [60.0, 30.0],
            [52.5, 36.125],
            [45.0, 40.5],
            [37.5, 43.125],
            [30.0, 44.0],
            [22.5, 43.125],
            [15.0, 40.5],
            [7.5, 36.125],
            [0.0, 30.0],
        ],
    };
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 30.0], [0.0, 30.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: vec![None, None, Some(arch), None],
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    for segments in [32, 128] {
        let mesh = synth::profile(&expected, segments, [0.0; 3]);
        let reread = crate::stl::parse(&crate::stl::write_binary(&mesh)).expect("round trip");
        let (profile, offset) = found_profile(&reread);
        assert_eq!(offset, [0.0; 3], "{segments} segments");
        assert_eq!(profile.corners, expected.corners, "{segments} segments");
        assert_eq!(profile.z, expected.z);
        let splines = profile.spline_sides();
        assert!(
            splines.iter().enumerate().all(|(i, s)| i == 2 || s.is_none()),
            "one spline side, on the top: {splines:?}, {segments} segments"
        );
        let side = splines[2].as_ref().expect("the top side is a spline side");
        assert_eq!(side.pts.first(), Some(&[60.0, 30.0]));
        assert_eq!(side.pts.last(), Some(&[0.0, 30.0]));
        assert!(side.pts.len() >= 3, "the fit points: {:?}", side.pts);
        // The fitted spline holds every corner of the synthesised arch within the tolerance.
        let tol = crate::plate::tolerance(105.0);
        let arch_pts = synth::faceted_polygon(&expected.corners, &[], &expected.splines, segments);
        let poly = crate::plate::spline_polyline_tol(&side.pts, tol);
        // The arch's own facet corners (the polygon's other corners are the straight sides').
        for p in &arch_pts[3..arch_pts.len() - 1] {
            let d = crate::plate::poly_distance(*p, &poly);
            assert!(d <= tol, "fit point {p:?} lies {d} off the arch ({segments} segments)");
        }
    }
}

/// The spline side is written as one `spline` sketch curve through its fit points: the side's
/// two corners, and each interior fit point a fixed sketch point placed by its
/// `spline_<i>_<k>_x`/`_y` user parameters, so the curve re-dimensions in SolidCraft like the
/// sides do (roadmap 5.2).
#[test]
fn a_spline_side_is_written_as_a_driven_spline_curve() {
    let expected = ProfileSpec {
        edge_fillet_r: None,
        outline_pockets: vec![],
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 30.0], [0.0, 30.0]],
        z: 5.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        cutouts: vec![],
        arcs: Vec::new(),
        splines: vec![None, None, Some(SplineSide { pts: vec![[60.0, 30.0], [30.0, 45.0], [0.0, 30.0]] }), None],
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    };
    let design = expected.to_design("spline-plate");
    let names: Vec<&str> = design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"spline_3_1_x") && names.contains(&"spline_3_1_y"), "{names:?}");
    let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid json");
    let sketch = &json["features"][0]["sketch"];
    let curves = sketch["curves"].as_array().expect("curves");
    let spline = curves.iter().find(|c| c["type"] == "spline").expect("one spline curve");
    let pts = spline["pts"].as_array().expect("fit point indices");
    assert_eq!(pts.len(), 3, "the two corners and the one interior fit point");
    // The interior fit point is fixed and placed by the two parameters.
    let interior = &sketch["points"][pts[1].as_u64().expect("an index") as usize];
    assert_eq!(interior["fixed"], true);
    assert_eq!(interior["exprs"]["x"], "spline_3_1_x");
    assert_eq!(interior["exprs"]["y"], "spline_3_1_y");
    // The side's endpoints are the sketch's corner points.
    assert_eq!(sketch["points"][pts[0].as_u64().expect("an index") as usize]["pos"], serde_json::json!([60.0, 30.0]));
    assert_eq!(sketch["points"][pts[2].as_u64().expect("an index") as usize]["pos"], serde_json::json!([0.0, 30.0]));
}

/// Rounded corners next to an arc side (a clip's U: a semicircular end, the other end's corners
/// rounded) are no longer refused: each rounded corner becomes an arc side of its own, as the
/// combined recogniser reads them, and the outline's area stays exact.
#[test]
fn rounded_corners_beside_an_arc_side_become_arc_sides() {
    let arc = |c: P2, r: f64, from: f64, to: f64, n: usize| -> Vec<P2> {
        (0..n).map(|i| from + (to - from) * i as f64 / n as f64).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect::<Vec<P2>>()
    };
    let mut outline: Vec<P2> = vec![[10.0, 0.0]];
    outline.extend(arc([37.0, 3.0], 3.0, -PI / 2.0, 0.0, 12));
    outline.extend(arc([37.0, 17.0], 3.0, 0.0, PI / 2.0, 12));
    outline.extend(arc([10.0, 10.0], 10.0, PI / 2.0, 1.5 * PI, 32));
    let mesh = synth::prism(&outline, &[], 5.0, [0.0; 3]);
    let (profile, _) = found_profile(&mesh);
    let arcs: Vec<ArcSide> = profile.arc_sides().iter().flatten().copied().collect();
    assert_eq!(arcs.len(), 3, "the semicircle and two corner arcs: {arcs:?}");
    assert!(arcs.iter().any(|a| (a.r - 10.0).abs() < 1e-2) && arcs.iter().filter(|a| (a.r - 3.0).abs() < 1e-2).count() == 2);
    assert!(profile.outline_fillet_rs.iter().all(|&r| r == 0.0), "no corner rounds left: {:?}", profile.outline_fillet_rs);
    assert!(crate::check::volume_matches(profile.volume(), mesh.volume()), "{} vs {}", profile.volume(), mesh.volume());
}

/// A rounding that turns more than 150 degrees (a tapered clip's round end: its two sides are
/// almost parallel, so they meet far outside the part) is read as an arc side, not as a corner
/// round: the sharp corner it would round lies kilometres away or nowhere, and the outline's
/// volume ran off by orders of magnitude (the trash-bag clip of the Printables corpus).
#[test]
fn nearly_round_ends_become_arc_sides() {
    for delta_deg in [0.0_f64, 5.5] {
        let (c, r, delta) = ([40.0, 5.0], 5.0, delta_deg.to_radians());
        let end = 0.5 * PI + delta;
        let mut outline: Vec<P2> = vec![[0.0, 0.0]];
        outline
            .extend((0..=24).map(|i| -0.5 * PI + (end + 0.5 * PI) * f64::from(i) / 24.0).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]));
        let t = outline[outline.len() - 1];
        outline.push([0.0, t[1] - t[0] * delta.tan()]);
        let mesh = synth::prism(&outline, &[], 4.0, [0.0; 3]);
        let (profile, _) = found_profile(&mesh);
        let arcs: Vec<ArcSide> = profile.arc_sides().iter().flatten().copied().collect();
        assert_eq!(arcs.len(), 1, "taper {delta_deg}°: the round end is one arc side: {arcs:?}");
        assert!((arcs[0].r - 5.0).abs() < 1e-2, "{arcs:?}");
        assert!(profile.corners.iter().all(|p| p[0].abs() <= 45.0 && p[1].abs() <= 15.0), "no runaway corner: {:?}", profile.corners);
        assert!(crate::check::volume_matches(profile.volume(), mesh.volume()), "{} vs {}", profile.volume(), mesh.volume());
    }
}
