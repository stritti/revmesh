# Clone audit in the recognize path (issue #330, 2026-12-20)

Question (Codex review 2026-12, issue #331 → #330): of the `clone()` sites in non-test
`revmesh-core` code, which ones in the hot `recognize`/`check` path hold full `Mesh`/`Vec<Vec3>`
data and could be borrows or `Cow` — measured before/after, keeping only real wins under the
128 MiB WASM budget, no blanket removal.

## Method

1. Counted `clone()` per module in non-test code (234 sites total in `revmesh-core`); the hot
   recognize path concentrates in `recognize/`, `combined/`, `plate/`, `import.rs`, `partial.rs`.
2. Classified each site by what it copies: full triangle lists (≈72 bytes/facet, up to 335k
   facets at the recognition ceiling ≈ 24 MiB per copy), facet lists `(triangle, normal)`
   (≈96 bytes/facet), or small spec data (rings, intervals, parameters — left alone).
3. Kept the wins, verified each with `cargo test -p revmesh-core --lib` (982 tests), pedantic
   `cargo clippy --workspace --all-targets`, and a before/after verdict hash over 67 plugin
   fixture parts (`examples/recognition_rate --json`, comparing `result`/`reason`/`blocker` per
   part): 0 differences.

## Wins kept

1. **`sections::cut` no longer clones the mesh's triangle list per level**
   (`crates/revmesh-core/src/sections.rs`). `levels()` calls `cut()` per event level along each
   axis (up to `MAX_LEVELS` = 512) in the revolve, shell and search readers; every call copied
   the whole `mesh.triangles` into a boxed slice only to pass `&triangles` to `mesh_section`,
   which borrows. On a 27k-facet part that is up to 512 × 3 × ≈2 MiB of churn per scan; now the
   slice is borrowed directly. This is the single largest remaining per-call full-mesh copy in
   the recognize path.
2. **`plate::strip_side_bosses` no longer clones the mesh when no side wall has a boss**
   (`crates/revmesh-core/src/plate/bosses.rs`). It ran per axis attempt (and again in the
   deviations report) and copied the full mesh up front even when the part has no side bosses —
   the common case — only to rotate it per wall. Now the working mesh is a `Cow`: borrowed until
   a wall actually has bosses stripped, owned (the stripped copy) after; `into_owned` at the end
   copies nothing because a non-empty result implies an owned value.

## Audited, intentionally kept

- `import.rs` fallback `mesh.clone()`s: the mesh is borrowed there and the mesh-body fallback
  needs it owned; the plugin entry point (`import_mesh_owned_with_budget`) moves the mesh, so
  nothing is held twice on the import path.
- `recognize/mod.rs` `mesh.clone()` into `simplify_lossless` (classify/combined_progress
  reports only, above the recognition ceiling): `simplify_lossless` consumes its input by
  design ("the plugin's sandbox holds the mesh only once"); the import path passes the owned mesh.
- `combined/mod.rs` `base.clone()` into a late refusal's core and `spec.clone()` per band attempt:
  spec data (outlines), not mesh data; refusal path only.
- `whole_inside`'s `cx.clone()` (`combined/cuts.rs`): the `Context` is all references plus a
  `Vec3` and a `bool` — the clone copies pointers, not facet data.
- Per-wall rotated meshes in `strip_side_bosses` and the `AxisFrames` rotated copies in
  `recognize_inner`: full copies, but computed once, shared, and explicitly released
  (`drop(frames)`, in-place `retain`) before the next allocation — already at the budget's
  design point.

## Measurement

- `plugin/revmesh/tests/lathe-holes.stl` (27k facets), `recognition_rate --measure`, release,
  best of 3: 350 ms before vs 356 ms after — wall time unchanged there (the lathe reader now
  wins early and never reaches the section scan); the win is allocation churn/peak memory on
  parts that do reach `sections::levels` (shell/search/revolve), not this fixture's runtime.
- 67 plugin fixture parts, verdict/reason/blocker before vs after: 0 differences.
