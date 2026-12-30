//! Writes the STL fixtures of SolidCraft's plugin tests, tessellated as a CAD exporter would,
//! and prints the volume SolidCraft should measure after rebuilding each:
//!
//! - `plate` (default): `plugin/revmesh/tests/plate-holes.stl`, a 70 x 40 x 6 mm plate with
//!   three through holes and 3 mm rounded corners;
//! - `bracket`: `plugin/revmesh/tests/l-bracket.stl`, an L-shaped plate with two holes and
//!   2 mm rounded inside and outside corners, placed away from the origin;
//! - `inside-hole`: `plugin/revmesh/tests/l-inside-hole.stl`, an L with 5 mm rounded corners
//!   and a 0.4 mm hole in the material the inside corner's rounding adds;
//! - `patterns`: `plugin/revmesh/tests/plate-patterns.stl`, a plate with a hole grid, a hole
//!   row and a bolt circle;
//! - `x-plate`: `plugin/revmesh/tests/x-plate.stl`, a 40 x 20 outline extruded 60 mm along X
//!   with a through hole along X, placed away from the origin (a part standing upright);
//! - `rounded-box`: `plugin/revmesh/tests/rounded-box.stl`, a 60 x 40 x 30 mm box with all
//!   twelve edges rounded with 5 mm (mesh2cad's `edge_fillet_r`);
//! - `rounded-bar-y`: `plugin/revmesh/tests/rounded-bar-y.stl`, a 12 x 6 mm bar 50 mm long
//!   along Y with all twelve edges rounded with 0.5 mm and two Ø3 holes along Y — a printed bar
//!   lying on its side (the modular enclosure of the Printables corpus), a profile along Y;
//! - `stadium`: `plugin/revmesh/tests/stadium.stl`, a 40 x 20 rectangle with a radius-10
//!   semicircle arc side at each end;
//! - `cutout-arc`: `plugin/revmesh/tests/cutout-arc.stl`, a 70 x 40 x 6 mm plate with a
//!   16 x 16 cut-out whose top side is a radius-8 semicircle arc side;
//! - `ellipse`: `plugin/revmesh/tests/ellipse.stl`, a plate whose outline is one ellipse of
//!   semi-axes 40 x 25 mm turned 20°, 6 mm thick;
//! - `ellipse-cutout`: `plugin/revmesh/tests/ellipse-cutout.stl`, a 70 x 40 x 6 mm plate with a
//!   24 x 12 mm elliptical cut-out at its centre;
//! - `mixed-radii`: `plugin/revmesh/tests/mixed-radii.stl`, a 70 x 40 x 6 mm plate with one
//!   through hole and its four corners rounded with different radii (2, 3, 5 and 4 mm,
//!   counter-clockwise from the origin corner);
//! - `mixed-corners`: `plugin/revmesh/tests/mixed-corners.stl`, a 70 x 40 x 6 mm plate with one
//!   through hole and only two of its corners rounded (3 mm), the other two sharp;
//! - `side-boss`: `plugin/revmesh/tests/side-boss.stl`, a 60 x 40 x 6 mm plate with a 6 mm
//!   through hole and a Ø5 x 5 mm round boss on its +X side wall.
//! - `boss-hole`: `plugin/revmesh/tests/boss-hole.stl`, a 60 x 40 x 6 mm plate with an Ø5 hole
//!   running right through an Ø12 x 8 mm boss, a second boss without one and an Ø4 hole.
//! - `stack-hole`: `plugin/revmesh/tests/stack-hole.stl`, a 60 x 40 base 10 high, an L on it
//!   10 high and a diamond 8 high on top (no intersection of outlines fits it), with an Ø5
//!   hole at (20, 14) right through all three bands;
//! - `boss-bottom`: `plugin/revmesh/tests/boss-bottom.stl`, the same plate with the bored boss
//!   on its bottom face, protruding down.
//! - `block-obj`, `block-ply`, `block-ply-bin`: `plugin/revmesh/tests/block-60x40x6.obj`,
//!   `block-60x40x6.ply` (ASCII) and `block-60x40x6-bin.ply` (binary) — the block of
//!   `block-60x40x6.stl` written as OBJ and PLY, so the format cases import the same geometry.
//!
//! ```sh
//! cargo run -p revmesh-core --example plate_stl > plugin/revmesh/tests/plate-holes.stl
//! cargo run -p revmesh-core --example plate_stl -- bracket > plugin/revmesh/tests/l-bracket.stl
//! cargo run -p revmesh-core --example plate_stl -- inside-hole > plugin/revmesh/tests/l-inside-hole.stl
//! cargo run -p revmesh-core --example plate_stl -- patterns > plugin/revmesh/tests/plate-patterns.stl
//! cargo run -p revmesh-core --example plate_stl -- x-plate > plugin/revmesh/tests/x-plate.stl
//! cargo run -p revmesh-core --example plate_stl -- askew-plate > plugin/revmesh/tests/askew-plate.stl
//! cargo run -p revmesh-core --example plate_stl -- rounded-box > plugin/revmesh/tests/rounded-box.stl
//! cargo run -p revmesh-core --example plate_stl -- rounded-bar-y > plugin/revmesh/tests/rounded-bar-y.stl
//! cargo run -p revmesh-core --example plate_stl -- stadium > plugin/revmesh/tests/stadium.stl
//! cargo run -p revmesh-core --example plate_stl -- cutout-arc > plugin/revmesh/tests/cutout-arc.stl
//! cargo run -p revmesh-core --example plate_stl -- ellipse > plugin/revmesh/tests/ellipse.stl
//! cargo run -p revmesh-core --example plate_stl -- ellipse-cutout > plugin/revmesh/tests/ellipse-cutout.stl
//! cargo run -p revmesh-core --example plate_stl -- mixed-radii > plugin/revmesh/tests/mixed-radii.stl
//! cargo run -p revmesh-core --example plate_stl -- mixed-corners > plugin/revmesh/tests/mixed-corners.stl
//! cargo run -p revmesh-core --example plate_stl -- side-boss > plugin/revmesh/tests/side-boss.stl
//! cargo run -p revmesh-core --example plate_stl -- boss-hole > plugin/revmesh/tests/boss-hole.stl
//! cargo run -p revmesh-core --example plate_stl -- stack-hole > plugin/revmesh/tests/stack-hole.stl
//! cargo run -p revmesh-core --example plate_stl -- boss-bottom > plugin/revmesh/tests/boss-bottom.stl
//! cargo run -p revmesh-core --example plate_stl -- block-obj > plugin/revmesh/tests/block-60x40x6.obj
//! cargo run -p revmesh-core --example plate_stl -- block-ply > plugin/revmesh/tests/block-60x40x6.ply
//! cargo run -p revmesh-core --example plate_stl -- block-ply-bin > plugin/revmesh/tests/block-60x40x6-bin.ply
//! ```
//!
//! The intentionally broken fixtures for the error cases are written raw by the same example
//! (never edited by hand):
//!
//! - `broken`: `plugin/revmesh/tests/broken.stl`, 28 bytes of plain text;
//! - `empty`: `plugin/revmesh/tests/empty.stl`, an ASCII STL with no facet;
//! - `nan`: `plugin/revmesh/tests/nan.stl`, the ASCII tetrahedron of `tests/data/tetra.stl` with
//!   `nan` in three corners;
//! - `two-tetras`: `plugin/revmesh/tests/two-tetras.stl`, the tetrahedron beside its copy: two bodies
//!   (`revmesh_core::bodies`), each turned into a solid;
//! - `askew-plate`: `plugin/revmesh/tests/askew-plate.stl`, a 70 x 40 x 6 plate turned by 25° about an
//!   axis of no world direction;
//! - `two-plates`: `plugin/revmesh/tests/two-plates.stl`, the plate of `x-plate.stl` behind its copy along
//!   the plates' own axis: two bodies, both recognised, whose cuts must not reach each other;
//! - `plate-and-tetra`: `plugin/revmesh/tests/plate-and-tetra.stl`, that plate beside the tetrahedron:
//!   one body recognised, one turned into a solid;
//! - `truncated`: `plugin/revmesh/tests/truncated.stl`, a binary STL whose header announces four
//!   triangles but which ends ten bytes early;
//! - `ascii-bad`: `plugin/revmesh/tests/ascii-bad.stl`, an ASCII STL whose fourth line is a
//!   `vertex` with a coordinate that is not a number;
//! - `obj-bad`: `plugin/revmesh/tests/obj-bad.obj`, an OBJ file whose face names vertex 9 of 3;
//! - `ply-bad`: `plugin/revmesh/tests/ply-bad.ply`, a PLY header in `binary_big_endian`.
//!
//! ```sh
//! cargo run -p revmesh-core --example plate_stl -- broken > plugin/revmesh/tests/broken.stl
//! cargo run -p revmesh-core --example plate_stl -- empty > plugin/revmesh/tests/empty.stl
//! cargo run -p revmesh-core --example plate_stl -- nan > plugin/revmesh/tests/nan.stl
//! cargo run -p revmesh-core --example plate_stl -- two-tetras > plugin/revmesh/tests/two-tetras.stl
//! cargo run -p revmesh-core --example plate_stl -- two-plates > plugin/revmesh/tests/two-plates.stl
//! cargo run -p revmesh-core --example plate_stl -- plate-and-tetra > plugin/revmesh/tests/plate-and-tetra.stl
//! cargo run -p revmesh-core --example plate_stl -- truncated > plugin/revmesh/tests/truncated.stl
//! cargo run -p revmesh-core --example plate_stl -- ascii-bad > plugin/revmesh/tests/ascii-bad.stl
//! cargo run -p revmesh-core --example plate_stl -- obj-bad > plugin/revmesh/tests/obj-bad.obj
//! cargo run -p revmesh-core --example plate_stl -- ply-bad > plugin/revmesh/tests/ply-bad.ply
//! ```

use std::io::Write as _;

use revmesh_core::mesh::{Mesh, snap_mm};
use revmesh_core::recognize::{ArcSide, Axis, BossSpec, CutoutSpec, EllipseSpec, HoleSpec, PlateSpec, ProfileSpec, SideBossSpec, Wall};
use revmesh_core::{obj, ply, stl, synth};

/// The plate in `plate-holes.stl`.
fn plate() -> PlateSpec {
    PlateSpec {
        x: 70.0,
        y: 40.0,
        z: 6.0,
        holes: vec![
            HoleSpec { x: 10.0, y: 10.0, d: 4.5, head: None, blind: None },
            HoleSpec { x: 35.0, y: 20.0, d: 8.0, head: None, blind: None },
            HoleSpec { x: 60.0, y: 30.0, d: 4.5, head: None, blind: None },
        ],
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
    }
}

/// The bracket in `l-bracket.stl`.
fn bracket() -> ProfileSpec {
    ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
        z: 5.0,
        holes: vec![
            HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None },
            HoleSpec { x: 45.0, y: 7.5, d: 6.0, head: None, blind: None },
        ],
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![2.0; 6],
        arcs: Vec::new(),
        splines: Vec::new(),

        ellipse: None,
    }
}

/// The plate in `plate-patterns.stl`: a 2 x 2 grid of 5 mm holes, a row of three 3 mm holes, a
/// bolt circle of six 4 mm holes round a 10 mm bore, and 4 mm rounded corners.
fn patterns() -> PlateSpec {
    let mut holes = vec![
        HoleSpec { x: 10.0, y: 10.0, d: 5.0, head: None, blind: None },
        HoleSpec { x: 110.0, y: 10.0, d: 5.0, head: None, blind: None },
        HoleSpec { x: 10.0, y: 70.0, d: 5.0, head: None, blind: None },
        HoleSpec { x: 110.0, y: 70.0, d: 5.0, head: None, blind: None },
        HoleSpec { x: 35.0, y: 70.0, d: 3.0, head: None, blind: None },
        HoleSpec { x: 50.0, y: 70.0, d: 3.0, head: None, blind: None },
        HoleSpec { x: 65.0, y: 70.0, d: 3.0, head: None, blind: None },
        HoleSpec { x: 60.0, y: 40.0, d: 10.0, head: None, blind: None },
    ];
    holes.extend((0..6).map(|i| {
        let a = (15.0 + 60.0 * f64::from(i)).to_radians();
        HoleSpec { x: snap_mm(60.0 + 15.0 * a.cos()), y: snap_mm(40.0 + 15.0 * a.sin()), d: 4.0, head: None, blind: None }
    }));
    PlateSpec {
        x: 120.0,
        y: 80.0,
        z: 6.0,
        holes,
        cutouts: vec![],
        pads: vec![],
        pockets: vec![],
        bosses: vec![],
        side_bosses: Vec::new(),
        slots: vec![],
        outline_fillet_rs: vec![4.0; 4],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    }
}

/// The L in `l-inside-hole.stl`.
fn inside_hole() -> ProfileSpec {
    ProfileSpec {
        holes: vec![HoleSpec { x: 16.0, y: 16.0, d: 0.4, head: None, blind: None }],
        cutouts: vec![],
        bosses: vec![],
        slots: vec![],
        outline_fillet_rs: vec![5.0; 6],
        outline_pockets: Vec::new(),
        arcs: Vec::new(),
        splines: Vec::new(),
        ..bracket()
    }
}

/// The stadium in `stadium.stl`: a 40 x 20 rectangle with a radius-10 semicircular arc side at
/// each end.
fn stadium() -> ProfileSpec {
    ProfileSpec {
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
    }
}

/// The plate in `cutout-arc.stl`: a 70 x 40 x 6 mm plate with a 16 x 16 cut-out whose top side
/// bulges out as a radius-8 semicircle.
fn cutout_arc() -> ProfileSpec {
    ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [0.0, 40.0]],
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![[10.0, 10.0], [26.0, 10.0], [26.0, 26.0], [10.0, 26.0]],
            arcs: vec![None, None, Some(ArcSide { centre: [18.0, 26.0], r: 8.0, cw: false }), None],
            splines: Vec::new(),
            fillet_rs: Vec::new(),

            ellipse: None,
        }],
        arcs: Vec::new(),
        splines: Vec::new(),
        outline_fillet_rs: Vec::new(),

        ellipse: None,
    }
}

/// The plate in `ellipse.stl`: its outline is one ellipse of semi-axes 40 x 25 mm about
/// (40, 25), its major axis turned 20° from X, 6 mm thick.
fn ellipse() -> ProfileSpec {
    ProfileSpec {
        edge_fillet_r: None,
        corners: vec![],
        arcs: Vec::new(),
        splines: Vec::new(),
        ellipse: Some(EllipseSpec { centre: [40.0, 25.0], a: 40.0, b: 25.0, angle: 20.0_f64.to_radians() }),
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![],
        outline_fillet_rs: Vec::new(),
    }
}

/// The plate in `ellipse-cutout.stl`: a 70 x 40 x 6 mm plate with a 24 x 12 mm elliptical
/// cut-out about its centre.
fn ellipse_cutout() -> ProfileSpec {
    ProfileSpec {
        edge_fillet_r: None,
        corners: vec![[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [0.0, 40.0]],
        arcs: Vec::new(),
        splines: Vec::new(),
        ellipse: None,
        z: 6.0,
        holes: vec![],
        slots: vec![],
        pads: vec![],
        pockets: vec![],
        outline_pockets: Vec::new(),
        bosses: vec![],
        cutouts: vec![CutoutSpec {
            corners: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            fillet_rs: Vec::new(),
            ellipse: Some(EllipseSpec { centre: [35.0, 20.0], a: 12.0, b: 6.0, angle: 0.0 }),
        }],
        outline_fillet_rs: Vec::new(),
    }
}

/// The plate in `mixed-radii.stl`: a 70 x 40 x 6 mm plate with one centred hole and its four
/// corners rounded with different radii, counter-clockwise from the origin corner.
fn mixed_radii() -> PlateSpec {
    PlateSpec {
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
    }
}

/// The plate in `mixed-corners.stl`: a 70 x 40 x 6 mm plate with one centred hole and only the
/// first two corners (counter-clockwise from the origin corner) rounded with 3 mm; the other
/// two stay sharp.
fn mixed_corners() -> PlateSpec {
    PlateSpec {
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
        outline_fillet_rs: vec![3.0, 3.0, 0.0, 0.0],
        edge_fillet_r: None,
        top_edge_fillet: None,
        bottom_edge_fillet: None,
    }
}

/// The plate in `side-boss.stl`: a 60 x 40 x 6 mm plate with a 6 mm through hole and a
/// Ø5 x 5 mm boss on its +X side wall at (y, z) = (20, 3).
fn side_boss() -> PlateSpec {
    PlateSpec {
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
    }
}

/// The plate in `boss-hole.stl`: 60 x 40 x 6 mm with an Ø12 x 8 mm boss whose Ø5 hole runs
/// right through boss and plate (mesh2cad's `through_boss`), an Ø10 x 5 mm boss without one,
/// and an Ø4 through hole beside them.
fn boss_hole() -> PlateSpec {
    let boss = |x: f64, y: f64, d: f64, h: f64| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom: false };
    PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![
            HoleSpec { x: 15.0, y: 20.0, d: 5.0, head: None, blind: None },
            HoleSpec { x: 50.0, y: 10.0, d: 4.0, head: None, blind: None },
        ],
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
    }
}

/// The part in `stack-hole.stl`: a 60 x 40 base 10 high, an L on it 10 high and a diamond 8
/// high on top (no intersection of outlines fits it), with an Ø5 hole at (20, 14) right through
/// all three bands.
fn stack_hole() -> (revmesh_core::mesh::Mesh, String, f64) {
    let bands = [
        (vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]], 0.0, 10.0),
        (vec![[5.0, 5.0], [45.0, 5.0], [45.0, 20.0], [25.0, 20.0], [25.0, 35.0], [5.0, 35.0]], 10.0, 20.0),
        (vec![[20.0, 10.0], [24.0, 14.0], [20.0, 18.0], [16.0, 14.0]], 20.0, 28.0),
    ];
    let mesh = synth::stack(&bands, &[([20.0, 14.0], 5.0)], 48, [0.0; 3]);
    let volume = 60.0 * 40.0 * 10.0 + 900.0 * 10.0 + 32.0 * 8.0 - std::f64::consts::PI * 2.5 * 2.5 * 28.0;
    (mesh, String::from("A 60 x 40 x 28 mm part of 3 outlines stacked along Z with 1 hole"), volume)
}

/// The plate in `boss-bottom.stl`: 60 x 40 x 6 mm with an Ø12 x 8 mm boss on its bottom face
/// whose Ø5 hole runs up through boss and plate, an Ø10 x 5 mm boss on its top face and an Ø4
/// through hole (mesh2cad's `boss_N_side`).
fn boss_bottom() -> PlateSpec {
    let boss = |x: f64, y: f64, d: f64, h: f64, bottom: bool| BossSpec { x, y, d, h, fillet: None, draft_deg: None, chamfer: None, bottom };
    PlateSpec { bosses: vec![boss(40.0, 28.0, 10.0, 5.0, false), boss(15.0, 20.0, 12.0, 8.0, true)], ..boss_hole() }
}

/// The bar in `rounded-bar-y.stl`: a 12 x 50 x 6 mm box rounded all over with 0.5 mm and two Ø3
/// holes, built along Z and turned so its holes run along Y. Its volume: the box less the
/// rounding (`edge_fillet_removed`) and the holes, as `ProfileSpec::volume` gives it.
fn rounded_bar_y() -> (Mesh, String, f64) {
    let holes = [(6.0, 10.0, 3.0), (6.0, 40.0, 3.0)];
    let along_z = synth::rounded_box_with_holes(12.0, 50.0, 6.0, 0.5, &holes, 24, 48);
    let mesh = Mesh { triangles: along_z.triangles.iter().map(|t| t.map(|p| Axis::Y.unrotate(p))).collect() };
    let Some((describe, volume)) = (match revmesh_core::recognize::recognize(&mesh) {
        revmesh_core::recognize::Recognition::Profile { profile, .. } => Some((profile.describe(), profile.volume())),
        _ => None,
    }) else {
        panic!("the bar is a profile along Y")
    };
    (mesh, describe, volume)
}

/// The box in `rounded-box.stl`: 60 x 40 x 30 mm with all twelve edges rounded with 5 mm.
fn rounded_box() -> (PlateSpec, revmesh_core::mesh::Vec3) {
    (
        PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 30.0,
            holes: vec![],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: Vec::new(),
            edge_fillet_r: Some(5.0),
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        },
        [0.0; 3],
    )
}

/// The part in `x-plate.stl`: a 40 x 20 outline extruded 60 mm along X, with a 6 mm hole through
/// along X, placed away from the origin. Written as a Z plate rotated to stand along X, so the
/// import recognises it as a profile extruded along X.
fn x_plate() -> (revmesh_core::mesh::Mesh, String, f64) {
    let spec = PlateSpec {
        x: 40.0,
        y: 20.0,
        z: 60.0,
        holes: vec![HoleSpec { x: 10.0, y: 5.0, d: 6.0, head: None, blind: None }],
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
    let mesh = Axis::X.unrotate_mesh(&synth::plate(&spec, 48, [3.0, 7.0, 11.0]));
    let profile = spec.into_profile();
    (mesh, profile.describe(), profile.volume())
}

/// The part in `askew-plate.stl`: the example plate, turned by 25° about (2, 1, 3). The import lays
/// it straight, recognises it there and turns it back.
fn askew_plate() -> (revmesh_core::mesh::Mesh, String, f64) {
    let spec = plate();
    let axis = [2.0, 1.0, 3.0].map(|v| v / 14.0_f64.sqrt());
    let (sin, cos) = 25.0_f64.to_radians().sin_cos();
    let turn = |p: [f64; 3]| {
        let along = (0..3).map(|i| axis[i] * p[i]).sum::<f64>() * (1.0 - cos);
        std::array::from_fn(|i| {
            let (next, last) = ((i + 1) % 3, (i + 2) % 3);
            p[i] * cos + (axis[next] * p[last] - axis[last] * p[next]) * sin + axis[i] * along
        })
    };
    let mesh = synth::plate(&spec, 48, [5.0, 5.0, 5.0]);
    (revmesh_core::mesh::Mesh::new(mesh.triangles.iter().map(|t| t.map(turn)).collect()), spec.describe(), spec.volume())
}

/// Fixtures made from the tetrahedron or no part at all, most of them intentionally broken for the
/// plugin tests' error cases, written raw — the only
/// way to change them is here, never by hand.
fn broken(which: Option<&str>) -> Option<Vec<u8>> {
    const TETRA: &str = include_str!("../tests/data/tetra.stl");
    const X_PLATE: &[u8] = include_bytes!("../../../plugin/revmesh/tests/x-plate.stl");
    match which? {
        "broken" => Some(b"hello, I am not an STL file\n".to_vec()),
        "empty" => Some(b"solid empty\nendsolid empty\n".to_vec()),
        "two-tetras" => {
            let tetra = stl::parse(TETRA.as_bytes()).expect("fixture parses");
            Some(beside(&tetra, &tetra, 20.0))
        }
        "two-plates" => {
            let plate = stl::parse(X_PLATE).expect("fixture parses");
            Some(beside(&plate, &plate, 100.0))
        }
        "plate-and-tetra" => {
            Some(beside(&stl::parse(X_PLATE).expect("fixture parses"), &stl::parse(TETRA.as_bytes()).expect("fixture parses"), 100.0))
        }
        "nan" => Some(TETRA.replace("vertex 0 10 0", "vertex 0 nan 0").into_bytes()),
        "truncated" => {
            let tetra = Mesh {
                triangles: vec![
                    [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]],
                    [[0.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]],
                    [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 0.0]],
                    [[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]],
                ],
            };
            let mut bytes = stl::write_binary(&tetra);
            bytes.truncate(bytes.len() - 10);
            Some(bytes)
        }
        "ascii-bad" => Some(b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 x 0\nendloop\nendfacet\nendsolid t\n".to_vec()),
        "obj-bad" => Some(b"v 0 0 0\nv 10 0 0\nv 10 10 0\nf 1 2 9\n".to_vec()),
        "ply-bad" => Some(b"ply\nformat binary_big_endian 1.0\nend_header\n".to_vec()),
        _ => None,
    }
}

/// Two bodies in one binary STL: `a`, and `b` moved by `x` along X.
fn beside(a: &Mesh, b: &Mesh, x: f64) -> Vec<u8> {
    let moved = b.triangles.iter().map(|t| t.map(|p| [p[0] + x, p[1], p[2]]));
    stl::write_binary(&Mesh::new(a.triangles.iter().copied().chain(moved).collect()))
}

/// The block of `block-60x40x6.stl` written as OBJ or PLY (ASCII or binary), for the format
/// cases of the plugin tests: the same geometry in every format the entry accepts.
fn block_format(which: Option<&str>) -> Option<Vec<u8>> {
    const BLOCK: &[u8] = include_bytes!("../../../plugin/revmesh/tests/block-60x40x6.stl");
    let mesh = stl::parse(BLOCK).ok()?;
    match which? {
        "block-obj" => Some(obj::write(&mesh)),
        "block-ply" => Some(ply::write_ascii(&mesh)),
        "block-ply-bin" => Some(ply::write_binary(&mesh)),
        _ => None,
    }
}

fn main() -> std::io::Result<()> {
    let which = std::env::args().nth(1);
    if let Some(bytes) = broken(which.as_deref()).or_else(|| block_format(which.as_deref())) {
        std::io::stdout().write_all(&bytes)?;
        return Ok(());
    }
    let (mesh, describe, volume) = if which.as_deref() == Some("x-plate") {
        x_plate()
    } else if which.as_deref() == Some("askew-plate") {
        askew_plate()
    } else if which.as_deref() == Some("stack-hole") {
        stack_hole()
    } else if which.as_deref() == Some("rounded-box") {
        let (spec, offset) = rounded_box();
        (
            synth::rounded_box(spec.x, spec.y, spec.z, spec.edge_fillet_r.expect("the rounded box"), 48, offset),
            spec.describe(),
            spec.volume(),
        )
    } else if which.as_deref() == Some("rounded-bar-y") {
        rounded_bar_y()
    } else if let Some((spec, offset)) = match which.as_deref() {
        Some("bracket") => Some((bracket(), [20.0, 10.0, 0.0])),
        Some("inside-hole") => Some((inside_hole(), [0.0; 3])),
        Some("stadium") => Some((stadium(), [0.0; 3])),
        Some("cutout-arc") => Some((cutout_arc(), [0.0; 3])),
        Some("ellipse") => Some((ellipse(), [0.0; 3])),
        Some("ellipse-cutout") => Some((ellipse_cutout(), [0.0; 3])),
        _ => None,
    } {
        (synth::profile(&spec, 48, offset), spec.describe(), spec.volume())
    } else {
        let spec = match which.as_deref() {
            Some("patterns") => patterns(),
            Some("mixed-radii") => mixed_radii(),
            Some("mixed-corners") => mixed_corners(),
            Some("side-boss") => side_boss(),
            Some("boss-hole") => boss_hole(),
            Some("boss-bottom") => boss_bottom(),
            _ => plate(),
        };
        (synth::plate(&spec, 48, [0.0; 3]), spec.describe(), spec.volume())
    };
    std::io::stdout().write_all(&stl::write_binary(&mesh))?;
    eprintln!("{describe}: volume after rebuild {volume:.6} mm³");
    Ok(())
}
