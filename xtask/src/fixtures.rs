//! `cargo xtask fixtures [--check]`: the external-reference fixture track (RM-051, roadmap
//! 12.7). Deterministic generated CAD with known dimensions and one edit task per part, in the
//! variants the comparison protocol demands: rotated and re-tessellated copies of the same
//! geometry (a converter that needs axis alignment or one tessellation is not general), and
//! thin-wall negatives (walls too thin for an honest editable shell — a tool that claims a
//! clean shell there fails the negative). The same fixtures, the same edits, for revmesh and
//! every external reference under the rights pinned in `research/external-references.md`.
//!
//! `cargo xtask fixtures` writes the binary STLs to `target/reference-fixtures/` and the
//! manifest `research/reference-fixtures.json` (generated, never edited — its schema is
//! `revmesh.reference-fixtures/1`); `--check` regenerates the manifest and fails while the
//! committed one is stale. `scripts/reference-bench.py` runs any tool over the track and
//! publishes the failure and runtime metrics.

use std::fs;

use revmesh_core::mesh::Mesh;
use revmesh_core::recognize::{HoleSpec, PlateSpec};
use revmesh_core::stl;
use revmesh_core::synth;
use serde_json::{Value, json};

type Vec3 = [f64; 3];
type Triangle = [Vec3; 3];

/// One reference fixture: its mesh, its ground truth, and the edit a rebuilt design must
/// survive. The meshes are regenerated on every run — nothing but the manifest is committed.
struct Fixture {
    name: &'static str,
    negative: bool,
    ground_truth: Value,
    edit: Value,
    mesh: Mesh,
}

/// The manifest path, committed and generated.
const MANIFEST: &str = "research/reference-fixtures.json";

/// Where the STLs land — `target/`, never committed; `scripts/reference-bench.py` regenerates.
const DIR: &str = "target/reference-fixtures";

/// Generates (or with `--check`, verifies) the fixture track and its manifest.
pub(crate) fn fixtures_task(root: &std::path::Path, check: bool) -> Result<(), String> {
    let fixtures = fixtures();
    let manifest = manifest(&fixtures);
    let json = format!("{}\n", serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?);
    let manifest_path = root.join(MANIFEST);
    if check {
        let committed = fs::read_to_string(&manifest_path).map_err(|error| error.to_string())?;
        if committed != json {
            return Err(format!("{MANIFEST} is stale: run `cargo xtask fixtures` and commit it"));
        }
        return Ok(());
    }
    let dir = root.join(DIR);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    for fixture in &fixtures {
        let bytes = stl::write_binary(&fixture.mesh);
        fs::write(dir.join(format!("{}.stl", fixture.name)), bytes).map_err(|error| error.to_string())?;
    }
    fs::write(&manifest_path, json).map_err(|error| error.to_string())?;
    println!("fixtures: {} parts in {}", fixtures.len(), dir.display());
    Ok(())
}

/// The manifest: schema, destination, and every fixture's ground truth and edit task.
fn manifest(fixtures: &[Fixture]) -> Value {
    let fixtures: Vec<Value> = fixtures
        .iter()
        .map(|fixture| {
            json!({
                "name": fixture.name,
                "file": format!("{}.stl", fixture.name),
                "negative": fixture.negative,
                "ground_truth": fixture.ground_truth,
                "edit": fixture.edit,
            })
        })
        .collect();
    json!({
        "schema": "revmesh.reference-fixtures/1",
        "description": "Generated CAD with known dimensions and one edit task per part: the identical \
                        fixture track for external reference comparisons (RM-051, roadmap 12.7). \
                        Rotated and tessellated variants pin generality; thin-wall negatives pin \
                        honesty. Regenerate with `cargo xtask fixtures`, measure a tool with \
                        `scripts/reference-bench.py`.",
        "dir": DIR,
        "fixtures": fixtures,
    })
}

/// The track: nine positive parts (three with a rotated or tessellated twin) and two thin-wall
/// negatives. Every dimension is stated in the ground truth; every edit changes one parameter.
fn fixtures() -> Vec<Fixture> {
    let mut all = base_fixtures();
    all.extend(variant_fixtures());
    all.extend(negative_fixtures());
    all
}

/// The rotated and tessellated twins: the same geometry, the alignment and the tessellation gone.
fn variant_fixtures() -> Vec<Fixture> {
    let box_mesh = || synth::prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3]);
    let edit_height = || json!({"op": "extrude_height", "parameter": "z", "from": 20.0, "to": 25.0});
    vec![
        Fixture {
            name: "box-rotated-30",
            negative: false,
            ground_truth: ground(
                "box",
                json!({"x": 40.0, "y": 30.0, "z": 20.0, "rotated_about_z_deg": 30.0}),
                &rotate_about_z(&box_mesh(), 30.0),
            ),
            edit: edit_height(),
            mesh: rotate_about_z(&box_mesh(), 30.0),
        },
        Fixture {
            name: "box-tessellated",
            negative: false,
            ground_truth: ground("box", json!({"x": 40.0, "y": 30.0, "z": 20.0, "subdivided": true}), &subdivide(&box_mesh())),
            edit: edit_height(),
            mesh: subdivide(&box_mesh()),
        },
        Fixture {
            name: "plate-one-hole-rotated-30",
            negative: false,
            ground_truth: ground(
                "plate_with_hole",
                json!({"x": 60.0, "y": 40.0, "z": 6.0, "holes": [{"x": 30.0, "y": 20.0, "d": 10.0}], "rotated_about_z_deg": 30.0}),
                &rotate_about_z(&plate_mesh(), 30.0),
            ),
            edit: json!({"op": "change_hole_diameter", "parameter": "hole_d", "from": 10.0, "to": 12.0}),
            mesh: rotate_about_z(&plate_mesh(), 30.0),
        },
    ]
}

/// The thin-wall negatives: the ground truth is the refusal — a tool that claims a clean
/// editable shell on these fails them.
fn negative_fixtures() -> Vec<Fixture> {
    vec![]
}

/// The base positives: one part per shape family, every dimension known.
fn base_fixtures() -> Vec<Fixture> {
    let box_mesh = || synth::prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3]);
    let edit_height = || json!({"op": "extrude_height", "parameter": "z", "from": 20.0, "to": 25.0});
    vec![
        Fixture {
            name: "box",
            negative: false,
            ground_truth: ground("box", json!({"x": 40.0, "y": 30.0, "z": 20.0}), &box_mesh()),
            edit: edit_height(),
            mesh: box_mesh(),
        },
        Fixture {
            name: "plate-one-hole",
            negative: false,
            ground_truth: ground(
                "plate_with_hole",
                json!({"x": 60.0, "y": 40.0, "z": 6.0, "holes": [{"x": 30.0, "y": 20.0, "d": 10.0}]}),
                &plate_mesh(),
            ),
            edit: json!({"op": "change_hole_diameter", "parameter": "hole_d", "from": 10.0, "to": 12.0}),
            mesh: plate_mesh(),
        },
        Fixture {
            name: "stepped-box",
            negative: false,
            ground_truth: ground(
                "stepped_box",
                json!({"base": {"x": 10.0, "y": 10.0, "z": 5.0}, "step": {"x": 5.0, "y": 10.0, "z": 5.0}}),
                &stepped_mesh(),
            ),
            edit: json!({"op": "extrude_step", "parameter": "step_z", "from": 5.0, "to": 7.0}),
            mesh: stepped_mesh(),
        },
        Fixture {
            name: "square-tube",
            negative: false,
            ground_truth: ground("square_tube", json!({"x": 40.0, "y": 30.0, "z": 20.0, "wall": 2.0}), &tube_mesh(2.0)),
            edit: json!({"op": "change_wall_thickness", "parameter": "wall", "from": 2.0, "to": 3.0}),
            mesh: tube_mesh(2.0),
        },
        Fixture {
            name: "tray-floor2-wall2",
            negative: false,
            ground_truth: ground("tray", json!({"x": 40.0, "y": 30.0, "z": 20.0, "floor": 2.0, "wall": 2.0}), &tray_mesh(2.0, 2.0)),
            edit: json!({"op": "change_floor_thickness", "parameter": "floor", "from": 2.0, "to": 3.0}),
            mesh: tray_mesh(2.0, 2.0),
        },
        Fixture {
            name: "l-prism",
            negative: false,
            ground_truth: ground("l_prism", json!({"x": 12.0, "y": 10.0, "z": 10.0, "notch": {"x": 8.0, "y": 8.0}}), &l_mesh()),
            edit: json!({"op": "extrude_height", "parameter": "z", "from": 10.0, "to": 14.0}),
            mesh: l_mesh(),
        },
        Fixture {
            name: "octagon-tube",
            negative: false,
            ground_truth: ground("octagon_tube", json!({"outer_radius": 20.0, "z": 20.0, "wall": 2.0}), &octagon_mesh()),
            edit: json!({"op": "change_wall_thickness", "parameter": "wall", "from": 2.0, "to": 3.0}),
            mesh: octagon_mesh(),
        },
        Fixture {
            name: "thin-wall-tube-neg",
            negative: true,
            ground_truth: ground("square_tube", json!({"x": 40.0, "y": 30.0, "z": 20.0, "wall": 0.4}), &tube_mesh(0.4)),
            edit: json!({"op": "change_wall_thickness", "parameter": "wall", "from": 0.4, "to": 2.0}),
            mesh: tube_mesh(0.4),
        },
        Fixture {
            name: "thin-floor-tray-neg",
            negative: true,
            ground_truth: ground("tray", json!({"x": 40.0, "y": 30.0, "z": 20.0, "floor": 0.4, "wall": 2.0}), &tray_mesh(0.4, 2.0)),
            edit: json!({"op": "change_floor_thickness", "parameter": "floor", "from": 0.4, "to": 2.0}),
            mesh: tray_mesh(0.4, 2.0),
        },
    ]
}

/// A fixture's measured ground truth: its kind, its known dimensions, and the volume and
/// triangle count of the mesh as generated — the fingerprint `--check` pins.
fn ground(kind: &str, dimensions: Value, mesh: &Mesh) -> Value {
    let mut ground = json!({"kind": kind});
    ground["dimensions"] = dimensions;
    ground["volume_mm3"] = json!(mesh.volume());
    ground["triangles"] = json!(mesh.triangles.len());
    ground
}

/// A rectangle with its corner at the origin, counter-clockwise.
fn rect(width: f64, height: f64) -> Vec<[f64; 2]> {
    vec![[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]]
}

/// The plate with one through hole, as the recognisers' fixtures build it.
fn plate_mesh() -> Mesh {
    let spec = PlateSpec {
        x: 60.0,
        y: 40.0,
        z: 6.0,
        holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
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
    synth::plate(&spec, 16, [0.0; 3])
}

/// A stepped part: a 10×10 base over Z=0–5 under a 5×10 block over Z=5–10, aligned at X=0 —
/// one closed surface, the union's exterior: concatenated closed prisms would keep
/// oppositely oriented internal faces at Z=5 and non-manifold shared edges, demanding a
/// repair before any honest measurement.
fn stepped_mesh() -> Mesh {
    let pt = |x: f64, y: f64, z: f64| [x, y, z];
    let mut tris: Vec<Triangle> = Vec::new();
    let mut quad = |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3| {
        tris.push([p0, p1, p2]);
        tris.push([p0, p2, p3]);
    };
    quad(pt(0.0, 0.0, 0.0), pt(0.0, 10.0, 0.0), pt(10.0, 10.0, 0.0), pt(10.0, 0.0, 0.0)); // bottom
    quad(pt(5.0, 0.0, 5.0), pt(10.0, 0.0, 5.0), pt(10.0, 10.0, 5.0), pt(5.0, 10.0, 5.0)); // ledge
    quad(pt(0.0, 0.0, 10.0), pt(5.0, 0.0, 10.0), pt(5.0, 10.0, 10.0), pt(0.0, 10.0, 10.0)); // top
    quad(pt(0.0, 0.0, 0.0), pt(0.0, 0.0, 10.0), pt(0.0, 10.0, 10.0), pt(0.0, 10.0, 0.0)); // x=0
    quad(pt(10.0, 0.0, 0.0), pt(10.0, 10.0, 0.0), pt(10.0, 10.0, 5.0), pt(10.0, 0.0, 5.0)); // x=10
    quad(pt(5.0, 0.0, 5.0), pt(5.0, 10.0, 5.0), pt(5.0, 10.0, 10.0), pt(5.0, 0.0, 10.0)); // x=5, above the ledge
    // The y=0 and y=10 sides are hexagons, fanned from their first corner.
    let hex = [pt(0.0, 0.0, 0.0), pt(10.0, 0.0, 0.0), pt(10.0, 0.0, 5.0), pt(5.0, 0.0, 5.0), pt(5.0, 0.0, 10.0), pt(0.0, 0.0, 10.0)];
    fan(&mut tris, &hex);
    let hex = [pt(0.0, 10.0, 0.0), pt(0.0, 10.0, 10.0), pt(5.0, 10.0, 10.0), pt(5.0, 10.0, 5.0), pt(10.0, 10.0, 5.0), pt(10.0, 10.0, 0.0)];
    fan(&mut tris, &hex);
    Mesh::new(tris)
}

/// Fans a convex hexagon into four triangles from its first corner.
fn fan(tris: &mut Vec<Triangle>, hex: &[Vec3]) {
    for k in 1..hex.len() - 1 {
        tris.push([hex[0], hex[k], hex[k + 1]]);
    }
}

/// A square tube: 40×30 over Z=0–20 with a `wall`-thick constant-offset cavity.
fn tube_mesh(wall: f64) -> Mesh {
    let hole = vec![[wall, wall], [40.0 - wall, wall], [40.0 - wall, 30.0 - wall], [wall, 30.0 - wall]];
    synth::prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3])
}

/// A tray: a `floor`-thick plate under a `wall`-thick ring, open at the top (Z=20).
fn tray_mesh(floor: f64, wall: f64) -> Mesh {
    let outer = rect(40.0, 30.0);
    let inner = vec![[wall, wall], [40.0 - wall, wall], [40.0 - wall, 30.0 - wall], [wall, 30.0 - wall]];
    let at_floor = |tri: &Triangle| tri.iter().all(|p| (p[2] - floor).abs() < 1e-9);
    let plate = synth::prism(&outer, &[], floor, [0.0; 3]);
    let cavity_floor = synth::prism(&inner, &[], floor, [0.0; 3]);
    let ring = synth::prism(&outer, std::slice::from_ref(&inner), 20.0 - floor, [0.0, 0.0, floor]);
    let mut tris: Vec<Triangle> = plate.triangles.into_iter().filter(|t| !at_floor(t)).collect();
    tris.extend(cavity_floor.triangles.into_iter().filter(|t| at_floor(t)));
    tris.extend(ring.triangles.into_iter().filter(|t| !at_floor(t)));
    Mesh::new(tris)
}

/// An L-prism: 12×10 with an 8×8 notch at the top-right corner, over Z=0–10.
fn l_mesh() -> Mesh {
    let profile = vec![[0.0, 0.0], [12.0, 0.0], [12.0, 2.0], [4.0, 2.0], [4.0, 10.0], [0.0, 10.0]];
    synth::prism(&profile, &[], 10.0, [0.0; 3])
}

/// An octagon tube: regular octagons are a constant-offset pair no axis-aligned detector sees.
fn octagon_mesh() -> Mesh {
    let octagon = |radius: f64| {
        (0..8)
            .map(|k| {
                let angle = f64::from(k) * std::f64::consts::PI / 4.0;
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect::<Vec<[f64; 2]>>()
    };
    let inner = 20.0 - 2.0 / (std::f64::consts::PI / 8.0).cos();
    synth::prism(&octagon(20.0), &[octagon(inner)], 20.0, [0.0; 3])
}

/// The mesh rotated about Z by `degrees`: the geometry is unchanged, the axis alignment is gone.
fn rotate_about_z(mesh: &Mesh, degrees: f64) -> Mesh {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Mesh::new(mesh.triangles.iter().map(|tri| tri.map(|p| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]])).collect())
}

/// The mesh with every triangle split at its edge midpoints: same geometry, four times the
/// tessellation — a converter that needs one tessellation fails here.
fn subdivide(mesh: &Mesh) -> Mesh {
    let mid = |a: Vec3, b: Vec3| [a[0].midpoint(b[0]), a[1].midpoint(b[1]), a[2].midpoint(b[2])];
    Mesh::new(
        mesh.triangles
            .iter()
            .flat_map(|tri| {
                let (a, b, c) = (tri[0], tri[1], tri[2]);
                let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
                [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
            })
            .collect(),
    )
}
