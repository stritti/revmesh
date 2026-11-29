# Converting a mesh body in the open design — spike for issue #70

Issue: [#70](https://github.com/stritti/revmesh/issues/70) — today revmesh only runs as a file
importer (STL/OBJ/PLY file → new design); the ask is to select a mesh body already in the open
design (from SolidCraft's own *File › Open*, or revmesh's mesh fallback) and convert it in place.

Sources checked 2026-11-26: the vendored `crates/revmesh-plugin/wit/plugin.wit`
(`craft:plugin@0.2.0`, from SolidCraft **v0.52.0**), SolidCraft's `docs/plugins.md` at tag v0.52.0,
command schemas via `solidcraft-cli 0.52.0 exec engine.describe`, and
[gridfinity-solidcraft](https://github.com/tharje/gridfinity-solidcraft)'s package as a working
`commands@0.2` example (its `edit` entry edits a picked body in the open design).

## Finding 1 — packaging: one component = one world, so a second package

- The WIT defines separate worlds: `importer-plugin` (exports only `importer.import-file`) and
  `command-plugin` (imports `commands`, `files`, `storage`, …; exports only `entry.execute`).
  No world combines them, and the manifest has a single `runtime.module` — one component per
  package.
- **Recommendation:** keep `revmesh` as the importer package and ship a second package, e.g. id
  `revmesh-convert`, zip `revmesh-convert-<version>.zip`, implementing world `command-plugin` with
  capabilities `commands@0.2` (+ `storage@0.1` for per-design data, optionally `design@0.1`, and
  later `ui@0.1` for a panel). It links the same `revmesh-core`, so all recognition is reused
  unchanged and stays natively testable (`cargo test`), and `xtask dist` packages both.

## Finding 2 — reading the selected body's mesh

- The entry's `input_schema` declares a selection property; the host passes the picked body as a
  `geometry-ref` in the entry's `params` (plugins.md "x-solidcraft-selection"; gridfinity's `edit`
  entry does exactly this):

  ```json
  "body": {"type": "array", "title": "Body to convert", "minItems": 1, "maxItems": 1,
            "x-solidcraft-selection": {"version": 1, "accept": ["body"]}}
  ```

- Map the ref to a body name with `document.inspect` (output has `bodies` and `selection`), then
  read the mesh with **`model.mesh`** `{body: <name>, tolerance: 0.05}` →
  `{positions: [[x,y,z]…], triangles: […], frame, component}` (millimetres, owning component's
  coordinates). List both in `runtime.commands`; model commands need no `command_groups` grant
  (only `file`/`doc`/`app`/`plugin` groups are gated). Note: `model.mesh` is *not* in the
  `evaluate` sandbox allowlist (`document.inspect`, `inspect.measure`, `model.edges`,
  `model.faces`, `timeline.roll_to`) — it runs on the open design via `commands.run`.
- Rebuild `revmesh_core::mesh::Mesh` from `positions` + `triangles` (as f64; apply `frame` when it
  is not identity), then call `import_mesh(&mesh, name, &options)` unchanged. Apply the
  `AUTO_MAX_BYTES`/`MESH_MAX_BYTES` ceilings to the triangle count instead of file bytes. A binary
  STL is 50 bytes per triangle, so the 16 MiB file ceiling is ≈ 335k triangles; the measured
  in-memory peak is ≈ 90 MiB at that size (≈ 270 B per triangle, `docs/architecture.md` "Limits
  inside SolidCraft"), inside the 128 MiB budget — so state the `auto` ceiling directly as
  **≈ 335k triangles**, matching today's 16 MiB file limit. Note that `model.mesh` returns
  positions and indices as JSON, whose parse buffer adds to the peak that a file import streams
  instead — keep a margin below the budget.

## Finding 3 — writing the result back into the open design

- A command run is one transaction with one undo step; `runtime.commands` may list write commands
  on the open design. gridfinity's manifest lists `sketch.create`, `solid.extrude`, `solid.box`,
  `timeline.group`, `timeline.delete`, `parameters.add`, `storage.get`, `storage.patch`, …
- **`timeline.add`** `{feature: …, params: …}` appends one recorded feature "as the design file or
  `timeline.inspect` has it — every feature kind replays exactly" — the same recorded format the
  importer's design writer emits. So the write-back path is: append the recognized features one by
  one (`timeline.add`), add the named parameters (`parameters.add`), then delete the mesh body's
  import feature (`timeline.delete`). If nothing is recognized, leave the body and return the loss
  report as the entry's JSON result (no changes).
- **`storage@0.1`** (`put-blob`/`get-blob`/`get-document`) keeps the plugin's own files in the open
  design — there the import options and report per body belong (the "settings stored with the
  design" pattern from gridfinity's Edit bin, which stores its settings in the design via
  `storage.get`/`storage.patch`). `user-storage@0.1` covers per-user settings outside designs.

## Recommendation

1. New package `revmesh-convert` (world `command-plugin`, capabilities `commands@0.2` +
   `storage@0.1`), one entry `convert` with the selection field plus `mode`/`units` options,
   reusing `revmesh-core::import_mesh`. `runtime.commands`: `document.inspect`, `model.mesh`,
   `timeline.add`, `timeline.delete`, `parameters.add`, `parameters.list`, `storage.get`,
   `storage.patch` (start minimal; extend per recogniser).
2. A panel (`ui@0.1`, world `panel-plugin`: `ui.declarations` with `panel-spec`/`workspace-spec`,
   `set-data`, `show-panel`) can live in the same package later — gridfinity's `panel.rs` is the
   working reference (Parts/Quick/Layout/Settings tabs → our "imported parts + reports" list).
3. Testing: extend `cargo xtask plugin-test` with a command case — open a design containing a mesh
   body (import `tetra.stl` via `file.import` first), run the entry via `plugin.run` with the body
   ref, then check timeline, parameters and the loss report; keep the ≥ 80 % line-coverage gate.

## Open questions for the implementation

- `geometry-ref` → body name: confirm the exact field shapes in `document.inspect`'s `bodies` /
  `selection` on 0.52.0 (the ref is "stable across edits"; the inspect reply uses names).
- `model.mesh`'s `frame`: apply it when positions are in the owning component's coordinates.
- Verify `timeline.add` accepts every feature kind the design writer emits (plate sketch, extrude,
  holes, fillet, patterns) with a plugin-test case.
- Set the byte→triangle ceilings from the measured memory profile (`docs/architecture.md`
  "Limits inside SolidCraft"): ≈ 335k triangles ≈ 16 MiB binary STL ≈ 90 MiB peak, plus the
  `model.mesh` JSON parse buffer on top.

## Implemented — roadmap 7.7 (closes issue #70)

Shipped as the second package `revmesh-convert` (`crates/revmesh-convert` + `plugin/revmesh-convert`,
world `command-plugin`, capability `commands@0.2`, one entry `convert` with effect `edit` on the
Model ribbon and a `body` selection field — `x-solidcraft-selection` with `accept: ["body"]`).
The open questions above, answered:

- The selection arrives in the entry's params as `{"body": [{"type": "body", "name": "<body>"}]}`;
  the name is what `document.inspect`, `model.body_features`, `model.mesh` and `inspect.measure`
  take.
- `model.mesh` replies with `frame: "component-local-mm"`, shared `positions: [[f64; 3]]` and
  `triangles: [[u32; 3]]`; the host caps the transfer at 8,192 vertices / 16,384 triangles /
  1 MiB of result. A bigger body is refused by the host (`CommandFailed`), which the entry reports
  as a deliberate refusal and leaves the body a mesh — the same policy as the importer's
  recognition ceiling, one budget lower.
- `timeline.add` does replay every feature kind the design writer emits: the plugin-test cases
  `plugin/revmesh-convert/tests/convert-block.json` and `convert-tetra.json` run the entry through
  SolidCraft's own test runner against designs holding a mesh-imported body
  (`mesh-block.json`/`mesh-tetra.json`, generated by
  `crates/revmesh-core/examples/mesh_body_design.rs`). The block converts in place — the reply
  carries the loss report (`summary` "A 60 x 40 x 6 mm plate") and the model ends with one body of
  14,400 mm³; the tetrahedron is recognised as nothing and stays a mesh with code
  `revmesh.unrecognized`.
- Two review findings from the first PR round, both verified against the v0.52.0 engine and
  covered by cases `convert-plate-keeps-sibling.json` (a second, coincident mesh body keeps its
  full 16,262.122388520482 mm³ while the plate converts beside it) and
  `convert-shared-import.json` (a body sharing its `mesh_import` with another is refused with
  `unsupported`, the design unchanged):
  - **Scoping.** A cut without targets works on *every* body of the component (verified: a
    through-all cylinder cut shrank two coincident boxes alike), and a `hole` record silently
    drops `targets` — but `participants: [<body>]` is honoured on hole, cylinder and pattern
    records alike. So `plan_convert` sets `participants: [body]` on every solid-modifying
    feature (extrusions except the `new_body` one, holes, cylinders, cones, boxes, patterns).
  - **Shared imports.** `model.body_features` lists every body's building features; when the
    selected body's import feature id also appears under another body, the conversion is refused
    (`ConvertError::SharedImport`) instead of deleting the siblings with it.

The write-back is one `plugin.run` transaction (one undo step; a failed host call or a guest error
discards it whole, leaving the design as it was): `document.inspect` (highest timeline id,
parameter names) → `model.body_features` (the import feature that made the body) → `model.mesh` →
`import_mesh` (unchanged, same pipeline as a file import) → if the result still has a mesh body,
return the loss report without touching the design → `plan_convert`
(`crates/revmesh-core/src/convert.rs`, pure and unit-tested natively: feature ids renumbered past
the document's highest, `sketch` / `features` / `edge_names` (`F<id>:…`, split on `|`) references
rewritten, `body_names`/`bodies` take the converted body's name, each model parameter rides with
the sketch step whose constraints use it, user parameters are clash-checked against the document's)
→ `timeline.delete` of the import feature (freeing the body's name) → `parameters.add` per user
parameter → `timeline.add` per feature, a reply `error` failing the run → `inspect.measure` and
the volume gate within 1 % (`convert::volume_gate`, the import's own
`plate::MAX_VOLUME_ERROR` — the decision lives in the core with native tests, the plugin only
reads the measurement). `runtime.commands` lists exactly those seven commands; the manifest's
limits are fuel 10¹¹, 128 MiB, 30 s (the host's command-deadline ceiling is 30,000 ms, importers
get 600,000 ms — verified at v0.52.0).

`cargo xtask component` / `dist` / `plugin-test` now handle both packages (`PACKAGES` in
`xtask/src/main.rs`); CI builds and size-checks both components (importer ≤ 64 MiB, command
≤ 16 MiB) and runs `plugin test --require-cases` on each package folder.
