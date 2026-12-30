# Architecture

## The constraint that shapes everything

SolidCraft runs plugins as WebAssembly components built for `wasm32-unknown-unknown`: no WASI,
no threads, no network, no subprocesses, no system randomness. mesh2cad itself (Python with
numpy, scipy, trimesh and OpenCascade) cannot run there, so revmesh ports its recognition to
Rust.

The AI configured in the app is likewise out of a plugin's reach: `craft:plugin@0.2.0` defines no
model interface a plugin could import, and with no network the sandbox cannot reach a model
either. `commands.run` runs only the app's CAD commands, never an AI call. AI-assisted editing
therefore stays outside the plugin, as an external agent loop over SolidCraft's MCP server
(`solidcraft-cli mcp`).

It does **not** port mesh2cad's OpenCascade part, which stitches recognised faces into a solid.
The importer writes a *feature history* instead (sketch, extrusion, holes, fillets) and lets
SolidCraft's own kernel build the solid. That is both less code and what makes the result
editable.

## Layout

```text
crates/
  revmesh-core/     host-independent: STL/OBJ/PLY → Mesh → Recognition → Design + LossReport
    src/format.rs      the format (by name or first bytes) and the chunked MeshReader, shared errors
    src/stl.rs         binary and ASCII STL
    src/obj.rs         Wavefront OBJ
    src/ply.rs         PLY, ASCII and binary little-endian
    src/mesh.rs        triangle soup, bounds, volume, area
    src/recognize/     what recognition finds (`Recognition`), the extrusion axis and the
                       rotations that align it with Z (axis.rs), the turn of a part lying
                       askew in the file (turned.rs), the specs (spec.rs) and
                       PlateSpec/ProfileSpec → Design (to_design.rs)
    src/plate/         the plate recogniser, one file per concern: mod.rs (entry point, shared
                       constants), geometry.rs (2D measurements), faces.rs and walls.rs (face
                       and wall classification), outline.rs (outline, rounded corners), holes.rs
                       (round holes, slots, polygonal cut-outs), bosses.rs, prism.rs (prism
                       check, face loops, hole pairing, the rounded rim of an all-over-rounded
                       box), prism/deviations.rs (surface distances for the import report),
                       tests/ (the tests, one file per concern)
    src/synth.rs       synthetic meshes of known parts (plates, profiles, all-over-rounded
                       boxes), for tests and STL fixtures
    src/design/        the SolidCraft document model (the subset revmesh writes):
                       mod.rs (Design, features, DesignBuilder), sketch.rs (sketches and
                       their constructors)
    src/report.rs      the loss report SolidCraft shows after an import
    src/import.rs      the whole pipeline, and the import options
    src/convert.rs     adapting a recognised design to the open document (issue #70)
    tests/data/        fixtures and golden designs
  revmesh-plugin/   the importer component: craft:plugin@0.2.0, importer-plugin world
    wit/plugin.wit     vendored WIT; exact host and SHA-256 pinned in baseline.json
  revmesh-convert/  retired command component (historical since v0.10.0)
plugin/revmesh/          active importer package, icons and host test cases
plugin/revmesh-convert/  archived command package, not distributed
xtask/                 component wrapping, packaging, active importer tests
```

## Rules of thumb

- **Everything testable lives in the core.** The plugin crate compiles to nothing on native
  targets; it only reads the source in 1 MiB chunks, calls `revmesh_core::import` and writes
  the design in 1 MiB chunks.
- **The output side is fixed before the recognisers.** `PlateSpec::to_design` already writes the
  history a recognised plate becomes, and its golden file has been opened and rebuilt in
  SolidCraft. A recogniser's job is only to fill in a `PlateSpec` (and its successors).
- **Never lose the user's part.** By default, whatever cannot be faithfully reconstructed is imported as a
  mesh body with an entry in the loss report.
- **Strict whole-model fidelity.** A recogniser measures the mesh as a CAD exporter wrote it
  (facet corners on the true surfaces), within 1 µm or 10⁻⁵ of the part's size, whichever is
  larger, and the rebuilt part must match the mesh's volume within 1%. The plug-based hybrid is subject to the same whole-model gate. An opt-in approximate core
  may omit geometry and is not a verified whole-model result. For new local partial results, see
  [Feature search](/guide/feature-search).
- **Take exporters as they are.** Exporters differ in how they mesh: SolidCraft's own STL
  export meshes tall walls in bands (corners between the top and the bottom face, facets that
  lean a little on a curved wall), meshes the top and bottom faces apart, and spaces the corners
  of arcs and rims unevenly. So a corner between the faces is checked against the walls
  themselves (it must lie on a hole's circle, a side or a corner's arc), not against its facet's
  normal, and arcs and holes are read from where their corners lie, not from equal facets.
  `plugin/revmesh/tests/solidcraft-l-bracket.stl` is such an export.
- **Deterministic numerics.** No threads and no system randomness in the sandbox: algorithms
  such as RANSAC use a fixed seed. The literature behind the recognition approach — RANSAC shape
  detection, feature recognition from STL meshes, extrusion-cylinder decomposition — is listed
  under [Research and literature](/guide/comparison#research-and-literature).
- **One pipeline, three axes.** Like mesh2cad, which tries a prism along X, Y and Z, `recognize`
  tries each axis in turn: the mesh is rotated by a proper rotation (so volumes and windings
  survive) into a frame where the axis is +Z, the Z pipeline runs unchanged, and the result is
  rotated back. Z is tried first, so a box keeps the `base_*` plate. The profile's coordinates in
  that frame are exactly the sketch coordinates on SolidCraft's matching origin plane (YZ: y, z;
  XZ: x, -z; XY: x, y), so the design writer only has to pick the plane and map directions.

## Limits inside SolidCraft

The declared `runtime.limits` in `plugin.json` (128 MiB, 2 minutes, 10^11 fuel) govern
install-time checks, dialog hooks and listeners; a user-initiated import runs with the host's
effective budget instead — 4 GiB memory regardless of the declared `memory_mib`, no fuel or
deadline cap, and no total byte limit on file reads or design writes (SolidCraft `docs/plugins.md`
at the pinned tag, Importers section; the per-host-call 1 MiB, the 64 MiB component and the 256 MiB
staged-design/export caps remain hard). The classification is analysed in
[research/plugin-limits-relaxation.md](https://github.com/stritti/revmesh/blob/main/research/plugin-limits-relaxation.md).

Memory decides how large a file can be. The plugin therefore holds nothing twice: the file is
parsed chunk by chunk as it is read (`stl::StlReader`), the plugin hands the mesh over with
`import_mesh_owned` — a mesh-body fallback moves it into the design instead of cloning it — and the
design is serialised straight into 1 MiB writes to SolidCraft, with coordinates in single
precision. The import accepts files up to 256 MiB (`MAX_BYTES`; file reads have no host byte limit on
the import path; 256 MiB of binary STL is ≈ 5.4 M
triangles ≈ 387 MiB as a mesh, which with the 1 MiB read chunk and write buffer fits the effective
4 GiB with room to spare; text formats that would expand beyond that fail cleanly at allocation,
never as a trap).
Recognition runs only up to `MAX_RECOGNITION_TRIANGLES` (2 M triangles — binary STL up to ≈ 100 MiB
fits under it; measured ≈ 250–270 bytes per triangle in all, so the gate peaks at ≈ 520 MiB
of the effective 4 GiB); above that, up to `MAX_SIMPLIFY_TRIANGLES` (4 M), the import first merges
coplanar facets
losslessly (`simplify.rs` — only vertices with a fully flat neighbourhood are removed, so crease,
rim and arc corners, and with them the loops, the volume and the surface, are preserved) and
recognises the smaller mesh, reporting the merge as `revmesh.simplified`; a still larger mesh is
kept as it is (`revmesh.too_large`). A mesh body that would serialise beyond the design budget
— possible above `MAX_SIMPLIFY_TRIANGLES`, especially after an inch-to-mm scaling,
when no coordinate survives the single-precision round trip — is rejected up front
(`check_design_budget`, `MAX_DESIGN_BYTES` = 1 GiB — revmesh's own preflight policy, since the
import-path `design.write` has no host byte limit; the 256 MiB host cap covers staged designs and
exports), so the write can never fail mid-way on size. The reasoning and the options weighed are in
[research/large-files.md](https://github.com/stritti/revmesh/blob/main/research/large-files.md).
A rotated X/Y recognition attempt would hold a second mesh copy plus the
face/wall indexes on top of the original (measured up to ~400 bytes per triangle peak on a
densely banded mesh — 133 MiB at 333k triangles), so `recognize` only tries Z above 1.5 M
triangles (≈ 600 MiB peak) and a larger part lying along X or Y falls back to a mesh body instead
of trapping the component. A mesh body is written with each corner once, shared by index
(`design::shared_vertices`, sorted corner numbers, 24 extra bytes per triangle while writing):
SolidCraft 0.62 reads a design of an older format through a bounded JSON tree and refused the
unshared layout (one vertex per triangle corner) from about 480k triangles on ("JSON expands past
its memory budget"); shared, the design is about a third of the size. Measured with SolidCraft
0.62 (`solidcraft-cli plugin test`, 128 MiB): a mesh body of 1.32 million triangles (63 MiB of
binary STL) imports in about 4.4 s. `large_mesh_bench` ([development](development.md)) measures
time and peak heap per import stage.

## Self-check in the app's sandbox

A recognised design is staged in SolidCraft's private sandbox (capability
`evaluate@0.2`) and rebuilt there (`document.inspect`) before it is written to the design file.
A command failure or a timeline feature with an `error` in the `document.inspect` reply falls
back to the mesh body, with the reason in the loss report (code `revmesh.selfcheck`); a call error
(a design the app cannot open, a reply over 1 MiB) is an error for that call only, so the design
is written unchecked. The reply parsing and the fallback policy live in `revmesh_core::import`
(`SelfCheck`, `apply_self_check`), tested natively; the plugin only stages and runs. Mesh-body
imports are not checked: the design is the mesh, and holding its JSON twice would break the
memory budget above.

A mesh of several closed pieces (at most 32, and 100,000 triangles) that is not recognised as a whole
is taken apart (`revmesh_core::bodies`): each piece goes through the import on its own, and the designs
are joined (`Design::append`), with new feature ids, parameter and body names, and with every
solid-modifying feature scoped to its own body (`participants`), as a cut would otherwise reach the
neighbours. All pieces recognised is a recognised part; pieces left over go to the solid fallback
below together with the rest, each checked against its own mesh; else the file stays a mesh.

A mesh body of one closed piece and at most 10,000 triangles gets one more attempt
(`revmesh_core::solid`): the design with a `mesh_convert` (`method: "reconstruct"`) after the mesh is
staged, `document.inspect`, `inspect.measure`, `model.faces` and `model.edges` are run on it, and
the solid is written only when it is one closed body that matches the mesh in volume, area and
surface. Unlike above, a call error refuses the solid: it is never written unchecked. The app does
not count this time against the plugin's deadline, and Cancel works between the commands, not
during the conversion, hence the triangle limit.

## Testing levels

1. `cargo test`: unit tests of the core with synthetic meshes, and golden designs.
2. `cargo xtask plugin-test`: `solidcraft-cli plugin test` installs the real component in a
   scratch folder and imports each file in `plugin/revmesh/tests` through SolidCraft's
   `file.import`, then checks bodies, features, the loss report and the measured volume; the historical command package is no longer host-tested.
3. `cargo xtask check`: imports each fixture, rebuilds the design in SolidCraft
   (`solidcraft-cli eval`: a feature error fails the check) and re-exports it
   (`solidcraft-cli run --out`), then compares the rebuilt mesh with the source STL in
   `check.rs`: the volume error and the surface deviation (Hausdorff of the two
   triangulations), gated as mesh2cad gates its scripts (deviation at most
   `max(4 * 0.1% of the diagonal, 0.1 mm)`, volume error at most 1%).
4. By hand: open a golden design (`cargo run -p revmesh-core --example plate_design`) in
   SolidCraft, change parameters and watch it rebuild.
5. `scripts/example-cli.sh` (CI job `example-cli`): installs the `cargo xtask dist` zip in a
   scratch plugins dir and imports an example STL through `solidcraft-cli`'s `file.import`
   (entry `revmesh.stl`), then checks the import's loss report is a parametric rebuild (no
   `revmesh.unrecognized`/`revmesh.selfcheck` fallback) and the rebuilt STL's volume against the
   source within 1 %.
   The scripts it runs are in
   [examples/cli/](https://github.com/stritti/revmesh/tree/main/examples/cli).

## Target architecture (roadmap 10, planned)

Evolve the existing `Recognition`, specs, design builder and report rather than replace them in one rewrite. Keep pure geometry and candidate planning in core; revmesh-plugin adapts a bounded, typed ModelPlan to the pinned host. A Geometry IR holds fitted surfaces, supporting mesh regions, trimmed boundaries, adjacency and uncertainty, not SolidCraft feature names. Candidate feature graphs express plausible design intent, not recovered original history. For new reconstruction paths, validate the actual host rebuild before committing; unavailable evaluation is explicitly unverified and cannot authorise destructive replacement. Preserve pose, units, dependencies and original mesh on failure. Separate strict clean-CAD recognition from opt-in approximation. Keep resource budgets and deterministic cancellation throughout; do not clone large meshes. See [the implementation backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md).

Roadmap 12 extends this architecture with a sampled residual scorer, adaptive section tracks and
bounded candidate search. The [feature-search plan](/guide/feature-search) specifies the proposed
result classes, fidelity gates and experimental budget. No closed residual mesh or new host API
is assumed.
