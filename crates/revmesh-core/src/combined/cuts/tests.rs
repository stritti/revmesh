use super::super::silhouette::{P2, area2};
use super::merge::{merge_same_axis, outlines_overlap, same_islands};
use super::pieces::{absorb_boss, boss_island, drop_folds};
use super::sections::{mesh_section, prism_section};
use super::slabs::{SlabRead, along_ring, bridges, edge_parts, grown, holds_none, open_cut, slabs_read};
use super::*;
use crate::recognize::{Axis, Cut};

const TOL: f64 = 1e-3;

/// A rectangular wall facet pair between `a` and `b` (seen along Z) from `z0` to `z1`, facing `n`.
fn wall(a: P2, b: P2, z0: f64, z1: f64, n: Vec3) -> [Facet; 2] {
    let (p, q, r, s) = ([a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]);
    [([p, q, r], n), ([p, r, s], n)]
}

#[test]
fn walls_alone_clip_a_corner_off_part_of_the_height() {
    // A vertical wall from (2, 0) to (0, 3), facing the box's corner at the origin, from z 2
    // up to the top: the corner is clipped off above z 2.
    let len = 13f64.sqrt();
    let n = [-3.0 / len, -2.0 / len, 0.0];
    let facets = wall([2.0, 0.0], [0.0, 3.0], 2.0, 10.0, n);
    let refs: Vec<&Facet> = facets.iter().collect();
    let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).expect("a cut");
    assert_eq!((cut.from, cut.to), (2.0, 10.0));
    let mut outline = cut.outline.clone();
    outline.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    assert_eq!(outline, vec![[0.0, 0.0], [0.0, 3.0], [2.0, 0.0]]);
    assert!(area2(&cut.outline) > 0.0, "counter-clockwise: {:?}", cut.outline);
}

#[test]
fn a_wall_leaning_by_a_hair_is_no_cut() {
    // Leaning 0.003 over its height: only a sliver, no cut.
    let facets = wall([0.003, 0.0], [0.0, 5.0], 0.0, 10.0, [-1.0, -0.0006, 0.0]);
    let refs: Vec<&Facet> = facets.iter().collect();
    assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
}

#[test]
fn a_wall_thinner_than_the_tolerance_seen_along_its_axis_is_no_cut() {
    // 0.0005 wide and 100 tall (Codex review of #268): every side is shorter than the
    // tolerance, so there is nothing to chain, and no panic.
    let facets = wall([5.0, 5.0], [5.0005, 5.0], 0.0, 100.0, [0.0, -1.0, 0.0]);
    let refs: Vec<&Facet> = facets.iter().collect();
    assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 100.0], TOL, &|_| true, &[]).is_none());
}

#[test]
fn walls_ending_inside_the_part_are_no_open_cut() {
    let facets = wall([5.0, 5.0], [8.0, 9.0], 0.0, 10.0, [0.8, -0.6, 0.0]);
    let refs: Vec<&Facet> = facets.iter().collect();
    assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
}

#[test]
fn a_wall_stopping_short_where_the_outlines_hold_nothing_is_cut_on() {
    // The corner clip from (2, 0) to (0, 3), its wall split at its middle: the half at the
    // box's corner side stands from z 2, the other from z 5 (its foot runs along a slope of
    // the outlines). Below z 5 beside that half the outlines hold nothing: the cut runs from
    // z 2 all along. Where they hold material there, it is no cut.
    let len = 13f64.sqrt();
    let n = [-3.0 / len, -2.0 / len, 0.0];
    let mut facets = wall([2.0, 0.0], [1.0, 1.5], 2.0, 10.0, n).to_vec();
    facets.extend(wall([1.0, 1.5], [0.0, 3.0], 5.0, 10.0, n));
    let refs: Vec<&Facet> = facets.iter().collect();
    let slope = |p: Vec3| p[2] >= 5.0 || p[1] < 1.4;
    let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &slope, &[]).expect("a cut");
    assert_eq!((cut.from, cut.to), (2.0, 10.0));
    assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none());
}

#[test]
fn an_open_run_ending_on_an_outline_is_closed_along_it() {
    // A slot into the outline's notch: the walls run from (4, 6) down to (4, 2), across to
    // (6, 2) and up to (6, 6), both ends on the outline's side y = 6 (inside the box), with
    // the material on their right: closed along that side, the slot is the square between.
    let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let mut facets = wall([4.0, 6.0], [4.0, 2.0], 0.0, 10.0, [1.0, 0.0, 0.0]).to_vec();
    facets.extend(wall([4.0, 2.0], [6.0, 2.0], 0.0, 10.0, [0.0, 1.0, 0.0]));
    facets.extend(wall([6.0, 2.0], [6.0, 6.0], 0.0, 10.0, [-1.0, 0.0, 0.0]));
    let refs: Vec<&Facet> = facets.iter().collect();
    assert!(open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[]).is_none(), "its ends are off the box");
    let cut = open_cut(&refs, Axis::Z, [20.0, 20.0, 10.0], TOL, &|_| true, &[&outline]).expect("a cut");
    let mut corners = cut.outline.clone();
    corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    assert_eq!(corners, vec![[4.0, 2.0], [4.0, 6.0], [6.0, 2.0], [6.0, 6.0]]);
    assert!(area2(&cut.outline) > 0.0);
}

#[test]
fn walking_a_ring_passes_its_corners_between_two_points() {
    let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    assert_eq!(along_ring(&ring, [6.0, 6.0], [4.0, 6.0], TOL), Some(vec![]));
    assert_eq!(along_ring(&ring, [10.0, 3.0], [4.0, 6.0], TOL), Some(vec![[10.0, 6.0]]));
    assert_eq!(along_ring(&ring, [4.0, 6.0], [6.0, 6.0], TOL), Some(vec![[0.0, 6.0], [0.0, 0.0], [10.0, 0.0], [10.0, 6.0]]));
    assert_eq!(along_ring(&ring, [5.0, 3.0], [4.0, 6.0], TOL), None);
}

#[test]
fn parts_meeting_at_a_corner_stay_apart() {
    let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
    let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
    let c = [[-3.0, -1.0], [-4.0, -4.0], [-1.0, -3.0]];
    assert_eq!(edge_parts(&[a, b], TOL).len(), 2);
    assert_eq!(edge_parts(&[a, b, c], TOL).len(), 2, "c shares a side with a");
}

#[test]
fn the_empty_wedge_between_parts_meeting_at_a_corner_is_bridged() {
    let a = [[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]];
    let b = [[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]];
    let wedges = bridges(&[a, b], TOL, &|_| true);
    assert_eq!(wedges, vec![[[0.0, 0.0], [-1.0, -3.0], [1.0, -3.0]]]);
    assert!(area2(&wedges[0]) > 0.0);
    // Where the outlines hold material in it, it stays open.
    assert_eq!(bridges(&[a, b], TOL, &|_| false), Vec::<[P2; 3]>::new());
    // Parts sharing no corner have no wedge.
    let c = [[5.0, 5.0], [6.0, 5.0], [5.0, 6.0]];
    assert_eq!(bridges(&[a, c], TOL, &|_| true), Vec::<[P2; 3]>::new());
}

#[test]
fn a_ring_grows_out_along_its_sides() {
    let grown = grown(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.1);
    let want = [[-0.1, -0.1], [1.1, -0.1], [1.1, 1.1], [-0.1, 1.1]];
    for (g, w) in grown.iter().zip(want) {
        assert!((g[0] - w[0]).abs() < 1e-12 && (g[1] - w[1]).abs() < 1e-12, "{grown:?}");
    }
}

#[test]
fn a_needle_is_noise_and_a_wall_is_not() {
    // A whisker 0.06 x 0.04 mm across, 0.3 long: noise, with its box's volume.
    let needle = wall([5.0, 5.0], [5.06, 5.04], 0.0, 0.3, [0.55, -0.83, 0.0]);
    let refs: Vec<&Facet> = needle.iter().collect();
    let held = needle_box(&refs, TOL).expect("a needle");
    assert!((held - 0.06 * 0.04 * 0.3).abs() < 1e-9, "{held}");
    // A wall 2 mm wide and 1 tall, however thin across: no needle.
    let wide = wall([5.0, 5.0], [7.0, 5.0], 0.0, 1.0, [0.0, -1.0, 0.0]);
    let refs: Vec<&Facet> = wide.iter().collect();
    assert_eq!(needle_box(&refs, TOL), None);
}

#[test]
fn a_slit_of_no_width_is_noise_and_a_floor_is_not() {
    // Two faces back to back 0.0001 mm apart over 12 x 14 mm (two bodies left unmerged).
    let up = |z: f64| -> Vec<Facet> {
        vec![
            ([[0.0, 0.0, z], [12.0, 0.0, z], [12.0, 14.0, z]], [0.0, 0.0, 1.0]),
            ([[0.0, 0.0, z], [12.0, 14.0, z], [0.0, 14.0, z]], [0.0, 0.0, 1.0]),
        ]
    };
    let down = |z: f64| -> Vec<Facet> {
        vec![
            ([[0.0, 0.0, z], [12.0, 14.0, z], [12.0, 0.0, z]], [0.0, 0.0, -1.0]),
            ([[0.0, 0.0, z], [0.0, 14.0, z], [12.0, 14.0, z]], [0.0, 0.0, -1.0]),
        ]
    };
    let slit: Vec<Facet> = up(7.0).into_iter().chain(down(6.9999)).collect();
    let refs: Vec<&Facet> = slit.iter().collect();
    let held = slit_sheet(&refs, TOL).expect("a slit");
    assert!((held - 12.0 * 14.0 * 0.0001).abs() < 1e-9, "{held}");
    // A floor alone, a slit wider than the tolerance, or a wall standing on it: no slit.
    let floor = up(7.0);
    assert_eq!(slit_sheet(&floor.iter().collect::<Vec<_>>(), TOL), None);
    let wide: Vec<Facet> = up(7.0).into_iter().chain(down(6.0)).collect();
    assert_eq!(slit_sheet(&wide.iter().collect::<Vec<_>>(), TOL), None);
    let mut walled = slit.clone();
    walled.extend(wall([0.0, 0.0], [12.0, 0.0], 6.9999, 8.0, [0.0, -1.0, 0.0]));
    assert_eq!(slit_sheet(&walled.iter().collect::<Vec<_>>(), TOL), None);
}

#[test]
fn folds_in_a_floor_are_left_out_and_a_ceiling_is_not() {
    // A 12 x 14 floor at z 7 with a sliver folded back over its edge (0.02 mm high).
    let up = |z: f64| -> Vec<Facet> {
        vec![
            ([[0.0, 0.0, z], [12.0, 0.0, z], [12.0, 14.0, z]], [0.0, 0.0, 1.0]),
            ([[0.0, 0.0, z], [12.0, 14.0, z], [0.0, 14.0, z]], [0.0, 0.0, 1.0]),
        ]
    };
    let fold: Facet = ([[2.0, 14.0, 7.0], [4.0, 13.98, 7.0], [6.0, 14.0, 7.0]], [0.0, 0.0, -1.0]);
    let mut piece = up(7.0);
    piece.push(fold);
    let (kept, folds) = drop_folds(piece.iter().collect(), TOL);
    assert_eq!((kept.len(), folds.len()), (2, 1));
    assert_eq!(folds[0].0, fold.0);
    // A ceiling of its own area in the same plane is no fold, nor is a wide facet facing
    // down, nor a fold in another plane.
    let ceiling: Facet = ([[2.0, 14.0, 7.0], [4.0, 11.0, 7.0], [6.0, 14.0, 7.0]], [0.0, 0.0, -1.0]);
    let mut wide = up(7.0);
    wide.push(ceiling);
    assert_eq!(drop_folds(wide.iter().collect(), TOL).1.len(), 0);
    // A sliver of a ledge beside the floor, not over it, is no fold either.
    let mut beside = up(7.0);
    beside.push(([[2.0, 14.0, 7.0], [6.0, 14.0, 7.0], [4.0, 14.02, 7.0]], [0.0, 0.0, -1.0]));
    assert_eq!(drop_folds(beside.iter().collect(), TOL).1.len(), 0);
    // Nor is a long sliver tilted out of the floor's plane (its far corner 0.1 mm above).
    let mut tilted = up(7.0);
    tilted.push(([[0.0, 7.0, 7.0], [12.0, 7.0, 7.1], [6.0, 6.98, 7.05]], [0.0, 0.0, -1.0]));
    assert_eq!(drop_folds(tilted.iter().collect(), TOL).1.len(), 0);
    let mut apart = up(7.0);
    apart.push(([[2.0, 14.0, 5.0], [4.0, 13.98, 5.0], [6.0, 14.0, 5.0]], [0.0, 0.0, -1.0]));
    assert_eq!(drop_folds(apart.iter().collect(), TOL).1.len(), 0);
}

#[test]
fn a_prism_across_the_axis_sweeps_strips() {
    // An L outline along X in (y, z): y 0..10 for z 0..2, y 0..3 up to z 8. At z = 5 along
    // Z it holds the strip y 0..3, over x within the span 2..6.
    let l = vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [3.0, 2.0], [3.0, 8.0], [0.0, 8.0]]];
    let strips = prism_section(Axis::X, &l, Some((2.0, 6.0)), Axis::Z, 5.0, [20.0, 20.0, 20.0]);
    assert_eq!(strips, vec![vec![[2.0, 0.0], [6.0, 0.0], [6.0, 3.0], [2.0, 3.0]]]);
    // Along its own axis: its rings within the span, none outside it.
    assert_eq!(prism_section(Axis::Z, &l, Some((0.0, 4.0)), Axis::Z, 2.0, [20.0; 3]), l);
    assert_eq!(prism_section(Axis::Z, &l, Some((0.0, 4.0)), Axis::Z, 5.0, [20.0; 3]), Vec::<Vec<P2>>::new());
}

#[test]
fn a_closed_mesh_sections_into_loops_and_an_open_one_does_not() {
    // A unit cube's six faces, two triangles each.
    let c = |x: f64, y: f64, z: f64| [x, y, z];
    let quads = [
        [c(0.0, 0.0, 0.0), c(1.0, 0.0, 0.0), c(1.0, 0.0, 1.0), c(0.0, 0.0, 1.0)],
        [c(1.0, 0.0, 0.0), c(1.0, 1.0, 0.0), c(1.0, 1.0, 1.0), c(1.0, 0.0, 1.0)],
        [c(1.0, 1.0, 0.0), c(0.0, 1.0, 0.0), c(0.0, 1.0, 1.0), c(1.0, 1.0, 1.0)],
        [c(0.0, 1.0, 0.0), c(0.0, 0.0, 0.0), c(0.0, 0.0, 1.0), c(0.0, 1.0, 1.0)],
        [c(0.0, 0.0, 0.0), c(0.0, 1.0, 0.0), c(1.0, 1.0, 0.0), c(1.0, 0.0, 0.0)],
        [c(0.0, 0.0, 1.0), c(1.0, 0.0, 1.0), c(1.0, 1.0, 1.0), c(0.0, 1.0, 1.0)],
    ];
    let tris: Vec<[Vec3; 3]> = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
    let loops = mesh_section(&tris, [0.0; 3], Axis::Z, 0.5).expect("closed");
    assert_eq!(loops.len(), 1);
    assert!((area2(&loops[0]).abs() - 2.0).abs() < 1e-12, "{loops:?}");
    // Without a side face the section is open.
    assert_eq!(mesh_section(&tris[2..], [0.0; 3], Axis::Z, 0.5), None);
}

fn z_cut(outline: Vec<P2>, islands: Vec<Vec<P2>>) -> Cut {
    Cut { axis: Axis::Z, outline, from: 2.0, to: 5.0, islands }
}

#[test]
fn outlines_meeting_at_a_corner_or_round_an_island_do_not_overlap() {
    let a = z_cut(vec![[0.0, 0.0], [-3.0, -1.0], [-1.0, -3.0]], vec![]);
    let b = z_cut(vec![[0.0, 0.0], [1.0, -3.0], [3.0, -1.0]], vec![]);
    assert!(!outlines_overlap(&a, &b, TOL));
    let side = z_cut(vec![[-1.0, -3.0], [1.0, -3.0], [0.0, -5.0]], vec![]);
    assert!(!outlines_overlap(&a, &side, TOL) && !outlines_overlap(&b, &side, TOL), "sharing a side");
    let across = z_cut(vec![[-2.0, -2.0], [2.0, -2.0], [2.0, -1.0], [-2.0, -1.0]], vec![]);
    assert!(outlines_overlap(&a, &across, TOL) && outlines_overlap(&across, &b, TOL));
    // A ring round a hub, and a spline cut into the hub: apart.
    let ring = z_cut(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], vec![vec![[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]]]);
    let spline = z_cut(vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]], vec![]);
    assert!(!outlines_overlap(&ring, &spline, TOL) && !outlines_overlap(&spline, &ring, TOL));
    let inside = z_cut(vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]], vec![]);
    assert!(outlines_overlap(&ring, &inside, TOL));
}

/// A cut along Z over `from..to` whose outline is the square `lo..hi` on both sides.
fn square_cut(lo: f64, hi: f64, from: f64, to: f64) -> Cut {
    Cut { axis: Axis::Z, outline: vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]], from, to, islands: vec![] }
}

#[test]
fn a_boss_standing_in_a_pocket_becomes_an_island_of_the_pocket_cut() {
    // Roadmap 11.3 (#326): a deep pocket x 4..16, y 4..16, floor at z 2, open at the top
    // z 20, reads as one Z cut over 2..20. A boss x 8..12, y 8..12 standing in it (its base
    // at z 3 does not weld to the floor, so it is its own piece) bounds material, not
    // removal: the pocket cut splits at the boss's span 3..8 and the boss's footprint is
    // the island of the middle slab.
    let mut inside: Vec<Facet> = Vec::new();
    // The pocket's walls (facing into the void) and its floor (facing up).
    inside.extend(wall([4.0, 4.0], [4.0, 16.0], 2.0, 20.0, [1.0, 0.0, 0.0]));
    inside.extend(wall([16.0, 16.0], [16.0, 4.0], 2.0, 20.0, [-1.0, 0.0, 0.0]));
    inside.extend(wall([16.0, 4.0], [4.0, 4.0], 2.0, 20.0, [0.0, 1.0, 0.0]));
    inside.extend(wall([4.0, 16.0], [16.0, 16.0], 2.0, 20.0, [0.0, -1.0, 0.0]));
    inside.push(([[4.0, 4.0, 2.0], [16.0, 4.0, 2.0], [16.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
    inside.push(([[4.0, 4.0, 2.0], [16.0, 16.0, 2.0], [4.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
    // The boss's walls (facing out of the boss) and its top.
    inside.extend(wall([8.0, 12.0], [8.0, 8.0], 3.0, 8.0, [-1.0, 0.0, 0.0]));
    inside.extend(wall([12.0, 8.0], [12.0, 12.0], 3.0, 8.0, [1.0, 0.0, 0.0]));
    inside.extend(wall([8.0, 8.0], [12.0, 8.0], 3.0, 8.0, [0.0, -1.0, 0.0]));
    inside.extend(wall([12.0, 12.0], [8.0, 12.0], 3.0, 8.0, [0.0, 1.0, 0.0]));
    inside.push(([[8.0, 8.0, 8.0], [12.0, 8.0, 8.0], [12.0, 12.0, 8.0]], [0.0, 0.0, 1.0]));
    inside.push(([[8.0, 8.0, 8.0], [12.0, 12.0, 8.0], [8.0, 12.0, 8.0]], [0.0, 0.0, 1.0]));
    let rings = [(Axis::Z, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]])];
    let tris: Vec<[Vec3; 3]> = inside.iter().map(|(t, _)| *t).collect();
    let cx = Context {
        material: &|_| true,
        round: &|_, _, _, _| false,
        rings: &rings,
        triangles: &tris,
        corner: [0.0; 3],
        volume: 5408.0,
        band_boxes: &[],
        bands_off_material: false,
        sections: &SectionCache::default(),
    };
    let (cuts, curved, noise) = find_cuts(&inside, [20.0, 20.0, 20.0], TOL, &cx).expect("cuts");
    assert!(curved.is_empty() && noise.is_empty(), "{curved:?} {noise:?}");
    assert_eq!(cuts.len(), 3, "{cuts:?}");
    for c in &cuts {
        assert_eq!(c.axis, Axis::Z);
        let mut outline = c.outline.clone();
        outline.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(outline, vec![[4.0, 4.0], [4.0, 16.0], [16.0, 4.0], [16.0, 16.0]]);
    }
    assert_eq!((cuts[0].from, cuts[0].to, cuts[0].islands.len()), (2.0, 3.0, 0), "{cuts:?}");
    assert_eq!((cuts[1].from, cuts[1].to), (3.0, 8.0), "{cuts:?}");
    let mut island = cuts[1].islands[0].clone();
    island.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    assert_eq!(island, vec![[8.0, 8.0], [8.0, 12.0], [12.0, 8.0], [12.0, 12.0]], "{cuts:?}");
    assert!(area2(&cuts[1].islands[0]) > 0.0, "island counter-clockwise: {:?}", cuts[1].islands);
    assert_eq!((cuts[2].from, cuts[2].to, cuts[2].islands.len()), (8.0, 20.0, 0), "{cuts:?}");
}

/// A rectangular boss's walls (facing out of it) and top, from x0..x1, y0..y1, z0..z1.
fn boss(x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64, out: &mut Vec<Facet>) {
    out.extend(wall([x0, y1], [x0, y0], z0, z1, [-1.0, 0.0, 0.0]));
    out.extend(wall([x1, y0], [x1, y1], z0, z1, [1.0, 0.0, 0.0]));
    out.extend(wall([x0, y0], [x1, y0], z0, z1, [0.0, -1.0, 0.0]));
    out.extend(wall([x1, y1], [x0, y1], z0, z1, [0.0, 1.0, 0.0]));
    out.push(([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1]], [0.0, 0.0, 1.0]));
    out.push(([[x0, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]));
}

/// One pocket holding two plan-disjoint bosses with overlapping height spans: both are
/// absorbed whatever order their pieces come in — each overlapped slab of the pocket splits
/// and carries the boss's footprint. Pocket x 4..16, y 4..16, floor z 2, top z 20; boss A
/// x 6..9, y 6..9, z 3..8; boss B x 11..14, y 11..14, z 4..10.
#[test]
fn two_bosses_with_overlapping_spans_in_one_pocket_are_both_islands() {
    for swap in [false, true] {
        let mut inside: Vec<Facet> = Vec::new();
        inside.extend(wall([4.0, 4.0], [4.0, 16.0], 2.0, 20.0, [1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 16.0], [16.0, 4.0], 2.0, 20.0, [-1.0, 0.0, 0.0]));
        inside.extend(wall([16.0, 4.0], [4.0, 4.0], 2.0, 20.0, [0.0, 1.0, 0.0]));
        inside.extend(wall([4.0, 16.0], [16.0, 16.0], 2.0, 20.0, [0.0, -1.0, 0.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 4.0, 2.0], [16.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        inside.push(([[4.0, 4.0, 2.0], [16.0, 16.0, 2.0], [4.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
        let (first, second) = if swap {
            ((11.0, 14.0, 11.0, 14.0, 4.0, 10.0), (6.0, 9.0, 6.0, 9.0, 3.0, 8.0))
        } else {
            ((6.0, 9.0, 6.0, 9.0, 3.0, 8.0), (11.0, 14.0, 11.0, 14.0, 4.0, 10.0))
        };
        boss(first.0, first.1, first.2, first.3, first.4, first.5, &mut inside);
        boss(second.0, second.1, second.2, second.3, second.4, second.5, &mut inside);
        let rings = [(Axis::Z, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]])];
        let tris: Vec<[Vec3; 3]> = inside.iter().map(|(t, _)| *t).collect();
        let cx = Context {
            material: &|_| true,
            round: &|_, _, _, _| false,
            rings: &rings,
            triangles: &tris,
            corner: [0.0; 3],
            volume: 5408.0,
            band_boxes: &[],
            bands_off_material: false,
            sections: &SectionCache::default(),
        };
        let (cuts, _, _) = find_cuts(&inside, [20.0, 20.0, 20.0], TOL, &cx).expect("cuts");
        let mut spans: Vec<(f64, f64, usize)> = cuts.iter().map(|c| (c.from, c.to, c.islands.len())).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(spans, vec![(2.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 8.0, 2), (8.0, 10.0, 1), (10.0, 20.0, 0)], "swap={swap}: {cuts:?}");
    }
}

/// Island sets match whatever order the rings were read in, even where two rings share the
/// corner key a sort by it would use: (2,8)..(3,9) and (8,2)..(9,3) both key to 10.
#[test]
fn same_islands_matches_rings_in_any_order_even_with_equal_corner_keys() {
    let a = vec![[2.0, 8.0], [3.0, 8.0], [3.0, 9.0], [2.0, 9.0]];
    let b = vec![[8.0, 2.0], [9.0, 2.0], [9.0, 3.0], [8.0, 3.0]];
    let ab = [a.clone(), b.clone()];
    let ba = [b.clone(), a.clone()];
    assert!(same_islands(&ab, &ba, TOL));
    assert!(same_islands(&ab, &ab, TOL));
    assert!(!same_islands(std::slice::from_ref(&a), std::slice::from_ref(&b), TOL));
    assert!(!same_islands(&ab, std::slice::from_ref(&a), TOL));
}

/// A cut whose outline contains the boss's projection but whose span does not overlap the
/// boss's must not decide the boss's axis: the boss is absorbed along the pocket that actually
/// holds it (here Z), not along the unrelated X cut elsewhere.
#[test]
fn a_boss_is_absorbed_along_the_axis_whose_span_overlaps_it() {
    let mut piece: Vec<Facet> = Vec::new();
    boss(8.0, 12.0, 8.0, 12.0, 3.0, 8.0, &mut piece);
    let refs: Vec<&Facet> = piece.iter().collect();
    // An X cut over 0..2 whose YZ outline [0,20]² contains the boss's X-profile, and the Z
    // pocket over 2..20 that actually holds the boss.
    let x_cut =
        Cut { axis: Axis::X, outline: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], from: 0.0, to: 2.0, islands: vec![] };
    let z_cut =
        Cut { axis: Axis::Z, outline: vec![[4.0, 4.0], [16.0, 4.0], [16.0, 16.0], [4.0, 16.0]], from: 2.0, to: 20.0, islands: vec![] };
    let (axis, _ring, lo, hi) = boss_island(&refs, TOL, &[x_cut.clone(), z_cut.clone()]).expect("a boss");
    assert_eq!((axis, lo, hi), (Axis::Z, 3.0, 8.0));
    let mut cuts = vec![x_cut, z_cut];
    assert!(absorb_boss(&refs, TOL, &mut cuts), "{cuts:?}");
    let spans: Vec<(Axis, f64, f64, usize)> = cuts.iter().map(|c| (c.axis, c.from, c.to, c.islands.len())).collect();
    assert_eq!(spans, vec![(Axis::X, 0.0, 2.0, 0), (Axis::Z, 2.0, 3.0, 0), (Axis::Z, 3.0, 8.0, 1), (Axis::Z, 8.0, 20.0, 0)], "{cuts:?}");
}

/// A flat quad at height `z`, facing `n`.
fn quad(a: P2, b: P2, c: P2, d: P2, z: f64, n: Vec3) -> [Facet; 2] {
    let (p, q, r, s) = ([a[0], a[1], z], [b[0], b[1], z], [c[0], c[1], z], [d[0], d[1], z]);
    [([p, q, r], n), ([p, r, s], n)]
}

/// A stepped boss (footprint [8,12]² over z 3..5, [9,11]² over z 5..8) is no boss, whatever
/// order its facets arrive in: the ledge at the intermediate level z 5 is not an end of the
/// complete span 3..8, so the piece is left to the rest instead of being absorbed with the
/// base's footprint throughout.
#[test]
fn a_stepped_boss_is_no_boss_in_any_facet_order() {
    let lower_walls = [
        wall([8.0, 12.0], [8.0, 8.0], 3.0, 5.0, [-1.0, 0.0, 0.0]),
        wall([12.0, 8.0], [12.0, 12.0], 3.0, 5.0, [1.0, 0.0, 0.0]),
        wall([8.0, 8.0], [12.0, 8.0], 3.0, 5.0, [0.0, -1.0, 0.0]),
        wall([12.0, 12.0], [8.0, 12.0], 3.0, 5.0, [0.0, 1.0, 0.0]),
    ];
    // The ledge at z 5: the exposed ring between the two footprints, facing up.
    let ledge = [
        quad([8.0, 8.0], [12.0, 8.0], [11.0, 9.0], [9.0, 9.0], 5.0, [0.0, 0.0, 1.0]),
        quad([12.0, 8.0], [12.0, 12.0], [11.0, 11.0], [11.0, 9.0], 5.0, [0.0, 0.0, 1.0]),
        quad([12.0, 12.0], [8.0, 12.0], [9.0, 11.0], [11.0, 11.0], 5.0, [0.0, 0.0, 1.0]),
        quad([8.0, 12.0], [8.0, 8.0], [9.0, 9.0], [9.0, 11.0], 5.0, [0.0, 0.0, 1.0]),
    ];
    let upper_walls = [
        wall([9.0, 11.0], [9.0, 9.0], 5.0, 8.0, [-1.0, 0.0, 0.0]),
        wall([11.0, 9.0], [11.0, 11.0], 5.0, 8.0, [1.0, 0.0, 0.0]),
        wall([9.0, 9.0], [11.0, 9.0], 5.0, 8.0, [0.0, -1.0, 0.0]),
        wall([11.0, 11.0], [9.0, 11.0], 5.0, 8.0, [0.0, 1.0, 0.0]),
    ];
    let top = quad([9.0, 9.0], [11.0, 9.0], [11.0, 11.0], [9.0, 11.0], 8.0, [0.0, 0.0, 1.0]);
    let pocket = square_cut(4.0, 16.0, 2.0, 20.0);
    // Ledge before the upper walls (the order that fooled the incremental check), and after.
    for order in 0..2 {
        let mut piece: Vec<Facet> = Vec::new();
        piece.extend(lower_walls.iter().flat_map(|w| w.iter().copied()));
        if order == 0 {
            piece.extend(ledge.iter().flat_map(|w| w.iter().copied()));
            piece.extend(upper_walls.iter().flat_map(|w| w.iter().copied()));
        } else {
            piece.extend(upper_walls.iter().flat_map(|w| w.iter().copied()));
            piece.extend(ledge.iter().flat_map(|w| w.iter().copied()));
        }
        piece.extend(top.iter().copied());
        let refs: Vec<&Facet> = piece.iter().collect();
        assert!(boss_island(&refs, TOL, std::slice::from_ref(&pocket)).is_none(), "order={order}");
    }
}

#[test]
fn a_removal_piece_in_a_pocket_is_no_boss() {
    // The same deep pocket with a second, deeper pocket in its floor (a removal piece,
    // negative signed volume): no island, the deeper pocket is its own cut.
    let mut inside: Vec<Facet> = Vec::new();
    inside.extend(wall([4.0, 4.0], [4.0, 16.0], 2.0, 20.0, [1.0, 0.0, 0.0]));
    inside.extend(wall([16.0, 16.0], [16.0, 4.0], 2.0, 20.0, [-1.0, 0.0, 0.0]));
    inside.extend(wall([16.0, 4.0], [4.0, 4.0], 2.0, 20.0, [0.0, 1.0, 0.0]));
    inside.extend(wall([4.0, 16.0], [16.0, 16.0], 2.0, 20.0, [0.0, -1.0, 0.0]));
    inside.push(([[4.0, 4.0, 2.0], [16.0, 4.0, 2.0], [16.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
    inside.push(([[4.0, 4.0, 2.0], [16.0, 16.0, 2.0], [4.0, 16.0, 2.0]], [0.0, 0.0, 1.0]));
    // A deeper pocket x 8..12, y 8..12, floor at z 0.5 (a separate removal piece, its walls
    // facing into its own void, its floor facing up at z 0.5).
    inside.extend(wall([8.0, 8.0], [8.0, 12.0], 0.5, 2.0, [1.0, 0.0, 0.0]));
    inside.extend(wall([12.0, 12.0], [12.0, 8.0], 0.5, 2.0, [-1.0, 0.0, 0.0]));
    inside.extend(wall([12.0, 8.0], [8.0, 8.0], 0.5, 2.0, [0.0, 1.0, 0.0]));
    inside.extend(wall([8.0, 12.0], [12.0, 12.0], 0.5, 2.0, [0.0, -1.0, 0.0]));
    inside.push(([[8.0, 8.0, 0.5], [12.0, 8.0, 0.5], [12.0, 12.0, 0.5]], [0.0, 0.0, 1.0]));
    inside.push(([[8.0, 8.0, 0.5], [12.0, 12.0, 0.5], [8.0, 12.0, 0.5]], [0.0, 0.0, 1.0]));
    let rings = [(Axis::Z, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]]])];
    let tris: Vec<[Vec3; 3]> = inside.iter().map(|(t, _)| *t).collect();
    let cx = Context {
        material: &|_| true,
        round: &|_, _, _, _| false,
        rings: &rings,
        triangles: &tris,
        corner: [0.0; 3],
        volume: 5408.0,
        band_boxes: &[],
        bands_off_material: false,
        sections: &SectionCache::default(),
    };
    let (cuts, _, _) = find_cuts(&inside, [20.0, 20.0, 20.0], TOL, &cx).expect("cuts");
    assert!(cuts.iter().all(|c| c.islands.is_empty()), "{cuts:?}");
    // The deeper pocket is its own cut; the wide pocket around it reads in the slabs beside it.
    assert_eq!(cuts.len(), 3, "{cuts:?}");
}

fn z_cut_islands(lo: f64, hi: f64, from: f64, to: f64, islands: Vec<Vec<P2>>) -> Cut {
    Cut { axis: Axis::Z, outline: vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]], from, to, islands }
}

/// A containment trim merges cuts with different island sets when no outline crosses the
/// other's islands: the wide cut [0,10]² with island [2,3]² over 0..5 and the island-free
/// [6,8]² over 0..8 leave the wide one's boss standing and trim the narrow one to 5..8.
#[test]
fn a_containment_trim_allows_different_islands_when_no_island_is_crossed() {
    let island = vec![[2.0, 2.0], [3.0, 2.0], [3.0, 3.0], [2.0, 3.0]];
    let mut cuts = vec![z_cut_islands(0.0, 10.0, 0.0, 5.0, vec![island]), z_cut_islands(6.0, 8.0, 0.0, 8.0, vec![])];
    merge_same_axis(&mut cuts, TOL);
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    let wide = cuts.iter().find(|c| (c.from - 0.0).abs() < TOL && (c.to - 5.0).abs() < TOL).expect("wide kept");
    assert_eq!(wide.islands.len(), 1, "{cuts:?}");
    let narrow = cuts.iter().find(|c| c.islands.is_empty()).expect("narrow trimmed");
    assert_eq!((narrow.from, narrow.to), (5.0, 8.0), "{cuts:?}");
}

/// Two same-area readings over different spans with different island sets never merge over both
/// spans — that would erase one cut's boss.
#[test]
fn same_area_cuts_with_different_islands_do_not_span_merge() {
    let island = vec![[2.0, 2.0], [3.0, 2.0], [3.0, 3.0], [2.0, 3.0]];
    let mut cuts = vec![z_cut_islands(0.0, 10.0, 0.0, 5.0, vec![island]), z_cut_islands(0.0, 10.0, 3.0, 8.0, vec![])];
    merge_same_axis(&mut cuts, TOL);
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert_eq!(cuts.iter().map(|c| (c.from, c.to)).collect::<Vec<_>>(), vec![(0.0, 5.0), (3.0, 8.0)]);
}

#[test]
fn one_removal_volume_read_twice_is_one_cut() {
    // A slot's two walls read as one cut each, from either end: one cut over both spans.
    let mut cuts = vec![square_cut(2.0, 8.0, 0.0, 6.0), square_cut(2.0, 8.0, 4.0, 10.0)];
    merge_same_axis(&mut cuts, TOL);
    let [cut] = cuts.as_slice() else { panic!("{cuts:?}") };
    assert_eq!((cut.from, cut.to), (0.0, 10.0));
}

#[test]
fn a_deeper_pocket_inside_a_wider_one_keeps_only_its_own_depth() {
    // A wide shallow pocket and a narrower deeper one inside it from the same face: the
    // narrower is cut only below the wider's floor; one wholly within it is dropped.
    let mut cuts = vec![square_cut(0.0, 10.0, 0.0, 2.0), square_cut(3.0, 7.0, 0.0, 3.0), square_cut(4.0, 6.0, 0.5, 1.5)];
    merge_same_axis(&mut cuts, TOL);
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert_eq!((cuts[0].from, cuts[0].to), (0.0, 2.0));
    assert_eq!((cuts[1].from, cuts[1].to), (2.0, 3.0));
    // Cuts that only overlap (neither within the other) stay as they are.
    let mut apart = vec![square_cut(0.0, 5.0, 0.0, 2.0), square_cut(3.0, 8.0, 0.0, 2.0)];
    merge_same_axis(&mut apart, TOL);
    assert_eq!(apart.len(), 2);
}

/// A closed mesh: the prism over the plan `poly` (counter-clockwise) from z 0 up to the plane
/// `z = top(y)`.
fn under_slope(poly: &[P2], top: impl Fn(f64) -> f64) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    let n = poly.len();
    for k in 1..n - 1 {
        let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
        out.push([[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]);
        out.push([[a[0], a[1], top(a[1])], [b[0], b[1], top(b[1])], [c[0], c[1], top(c[1])]]);
    }
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (p0, q0, q1, p1) = ([p[0], p[1], 0.0], [q[0], q[1], 0.0], [q[0], q[1], top(q[1])], [p[0], p[1], top(p[1])]);
        out.push([p0, q0, q1]);
        out.push([p0, q1, p1]);
    }
    out
}

#[test]
fn a_wall_whose_top_follows_a_slope_is_one_cut() {
    // A 20 x 20 ramp (an X outline falling from z 10 at y 0 to z 5 at y 20) with a notch
    // through it along Z: the triangle (20, 0), (20, 20), (10, 20), whose one wall runs up to
    // the slope. Its corners make two slabs, 0..5 and 5..10; read at their middles, the upper
    // one stops where the slope falls below it, a second cut. Joined, the notch is one cut over
    // the whole height, which takes nothing more above the slope.
    let top = |y: f64| 10.0 - y / 4.0;
    let triangles = under_slope(&[[0.0, 0.0], [20.0, 0.0], [10.0, 20.0], [0.0, 20.0]], top);
    let len = 5f64.sqrt();
    let n = [2.0 / len, 1.0 / len, 0.0];
    let wall: Vec<Facet> =
        [[[20.0, 0.0, 0.0], [10.0, 20.0, 0.0], [10.0, 20.0, 5.0]], [[20.0, 0.0, 0.0], [10.0, 20.0, 5.0], [20.0, 0.0, 10.0]]]
            .into_iter()
            .map(|t| (t, n))
            .collect();
    let refs: Vec<&Facet> = wall.iter().collect();
    let rings = [(Axis::X, vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 5.0], [0.0, 10.0]]])];
    let cx = Context {
        material: &|_| true,
        round: &|_, _, _, _| false,
        rings: &rings,
        triangles: &triangles,
        corner: [0.0; 3],
        volume: 3000.0,
        band_boxes: &[],
        bands_off_material: false,
        sections: &SectionCache::default(),
    };
    let size = [20.0, 20.0, 10.0];
    let middle = slabs_read(&refs, Axis::Z, size, TOL, &cx, &[], SlabRead::Middle).expect("slabs");
    assert_eq!(middle.len(), 2, "{middle:?}");
    let cuts = slabs_read(&refs, Axis::Z, size, TOL, &cx, &[], SlabRead::Merged).expect("joined");
    let [cut] = cuts.as_slice() else { panic!("{cuts:?}") };
    assert_eq!((cut.from, cut.to), (0.0, 10.0));
    assert!((area2(&cut.outline) / 2.0 - 100.0).abs() < 0.5, "{:?}", cut.outline);
    // The join holds only where the mesh holds no material inside the union: over the whole
    // square (no notch) it holds some at every height.
    let notch: Section = (vec![[20.0, 0.0], [20.0, 20.0], [10.0, 20.0]], vec![]);
    assert!(holds_none(&notch, &[2.5, 7.5], Axis::Z, &cx, TOL));
    let solid = under_slope(&[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], top);
    assert!(!holds_none(&notch, &[7.5], Axis::Z, &Context { triangles: &solid, sections: &SectionCache::default(), ..cx }, TOL));
}
