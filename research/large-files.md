# Concept: importing larger files (roadmap 7.4 remainder)

Status: implemented in the PR that adds this file. This note is the reasoning: the constraints,
the options weighed, and why the chosen one is the optimal fit for the sandbox.

## The problem

Today a file up to `MAX_BYTES` (32 MiB) imports, but recognition only runs up to
`MAX_RECOGNITION_TRIANGLES` (335k triangles, ≈ 16 MiB of binary STL); a larger mesh is kept as
a mesh body with `revmesh.too_large` in the loss report, and anything above `MAX_BYTES` is
refused at read time. So a 20 MiB CAD export — often nothing but a finely triangulated flat
plate — imports without any parametric rebuild, and a 40 MiB file not at all.

## The constraints (measured, see `docs/architecture.md` → "Limits inside SolidCraft")

- The component runs with 128 MiB memory, 120 s deadline, 10^11 fuel (`plugin.json`); the host
  itself accepts imports up to 1 GiB, so the 32 MiB ceiling is ours, not the host's
  (SolidCraft `docs/plugins.md` at v0.51.2 and at main: "an import reads at most 1 GiB").
- Per host call at most 1 MiB (`source::read`, `design::write`, `evaluate.stage`); the file is
  already streamed in 1 MiB chunks and the design written in 1 MiB chunks.
- A mesh in memory is 72 bytes per triangle (9 × f64). Binary STL is 50 bytes per triangle on
  disk, so 64 MiB of STL ≈ 1.34 M triangles ≈ 97 MiB of mesh — that alone fits the 128 MiB
  budget, but only if nothing is held twice (the old mesh-body fallback cloned the mesh, which
  is why the read ceiling was 32 MiB).
- Recognition builds face and wall indexes on top of the mesh at ≈ 250 bytes per triangle
  (measured peak ≈ 90 MiB at 335k triangles), which is what `MAX_RECOGNITION_TRIANGLES` gates.
- Rotated X/Y attempts hold a second mesh copy (≈ 420 bytes per triangle peak), gated at
  `MAX_ROTATED_TRIANGLES` = 200k.
- No threads, no system randomness: everything must be deterministic.

## Options weighed

| Option | Detail loss | Memory in the sandbox | Effort | Verdict |
|---|---|---|---|---|
| A. Raise `MAX_BYTES` to 64 MiB and move (not clone) the mesh into a mesh-body fallback | none — the mesh body keeps the geometry exactly | mesh ≈ 97 MiB at 64 MiB STL + 1 MiB read chunk + 1 MiB write buffer ≈ 99 MiB, fits | small | **taken** |
| B. Lossless simplification above the recognition gate: merge coplanar facets (`simplify.rs`) | none — only vertices whose whole neighbourhood lies in one plane are removed and the hole is re-triangulated inside that plane; crease/rim/arc vertices stay, so loops, rims and volume are preserved within the weld grid (1/16 of the recognition tolerance) | attempted only up to `MAX_SIMPLIFY_TRIANGLES` = 500k (soup ≈ 36 MiB + plane-bucket adjacency ≈ 40 MiB + output ≈ 22 MiB ≈ 98 MiB peak, then dropped before recognition) | medium | **taken** |
| C. Error-bounded decimation (quadric error metrics) of curved regions when B is not enough | real but bounded (a tolerance, reported via `revmesh.deviation`) | needs the same adjacency as B plus per-vertex quadrics; and the simplified mesh would have to be held next to the original to keep the fallback exact | high | rejected for now — the user asked for "möglichst ohne Detailverlust"; B already covers CAD parts, which are mostly flat. Can be added later behind a dialog option |
| D. Slim recognition's own per-triangle storage (index-based face storage) to raise `MAX_RECOGNITION_TRIANGLES` itself | none | unknown until measured; touches the deepest part of `recognize`/`plate` | high | left open (roadmap 7.4's own "more would need index-based face storage") |
| E. Ask for more memory at install (`memory_mib` > 128) | none | works only when the user approves more at install; the manifest still asks for 128 | trivial | not needed — A+B fit in 128 MiB |

## The chosen solution (A + B)

1. `MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs` goes 32 → 64 MiB. Every file up to 64 MiB
   imports; the host's own limit is 1 GiB, so nothing on the host side changes. Text formats
   (ASCII STL, OBJ, PLY) that would expand beyond the budget still fail cleanly at allocation
   (`try_reserve` → `MeshError::Allocation`), never as a trap.
2. Above `MAX_RECOGNITION_TRIANGLES` the import now calls `import_mesh_owned`, which takes the
   mesh by value: a mesh-body fallback *moves* the mesh into the design instead of cloning it,
   so the 97 MiB peak at 64 MiB stays inside the budget. The plugin gets the mesh back
   (`OwnedImport::mesh`) whenever the result is not a mesh body, for the sandbox self-check
   fallback.
3. When the triangle count is between `MAX_RECOGNITION_TRIANGLES` and `MAX_SIMPLIFY_TRIANGLES`
   (500k), `simplify::simplify_lossless` merges coplanar facets down to the recognition gate and
   recognition then runs on the simplified mesh. Because the merge is lossless, recognition
   produces the same design it would have produced on the original, and the existing gates
   (volume within 1 %, per-face deviation) still verify it. The report says what happened:
   `revmesh.simplified` (info: `{before}` → `{after}` triangles, no detail lost) and, if the
   mesh is still too large, `revmesh.too_large` as before.
4. Above `MAX_SIMPLIFY_TRIANGLES` the mesh goes straight to the mesh body (moved, no clone) —
   building the simplification adjacency that large would risk the budget.

Result: files up to 64 MiB import losslessly (as mesh bodies), and the 16–24 MiB band that used
to get no recognition now does — for CAD parts, which is where fine tessellation lives.

## Conformance with the host interface

Checked against SolidCraft's `docs/plugins.md` at the pinned tag v0.51.2 and at main (the
standing gate of the `solidcraft-*` skills): no capability, world, manifest field or host-call
pattern changes — reads and writes stay ≤ 1 MiB per call, progress and cancellation are
reported as before, `memory_mib` stays 128, the import stays under the host's 1 GiB limit. No new
host interface applies (no `dialog@0.1` hook is needed: the import decides itself, as since
roadmap 7.6).

## Hardening after review (PR #131)

- **One mesh in memory, never three.** `simplify_lossless` consumes the mesh and returns it
  unchanged (no clone) when nothing merges; the plane buckets are one sorted run of
  `(key, index)` (~36 bytes per facet) instead of a map entry plus a vector per plane. At the
  500k-facet cap the peak stays at roughly mesh + bucket run + output ≈ 100 MiB, inside 128 MiB.
- **Bounded work per star.** Ear-clipping is quadratic in a star's size, and a triangle fan's
  centre can have hundreds of thousands of facets (≈ 10¹¹ point visits at 335k facets — over
  the fuel budget). Stars above 256 facets are only re-triangulated when the link is convex, as
  a fan in linear time; otherwise the vertex is kept. Regression test: a 20k-facet fan.
- **Welded slivers lock their corners.** A facet whose corners weld to fewer than three grid
  cells passes through outside the adjacency; vertices incident to such facets are marked
  non-removable, so a removal can never re-triangulate across a retained sliver and corrupt the
  topology. Regression test: fan plus a sub-grid sliver stays unchanged.
- **Per-plane topology budget.** A plane whose welded corner count would exceed `MAX_PLANE_VERTS`
  (300k) is passed through unsimplified — a plane of disjoint facets welds three corners per
  facet and would otherwise allocate more next to the mesh and the buckets than the sandbox
  allows (reviewer repro: ~244 MiB peak on 400k disjoint coplanar facets). Regression test:
  110k disjoint triangles in one plane come back unchanged.
- **Bounded removal-loop work.** The worklist dedupes pending vertices, each scanned star is
  compacted (dead entries pruned) so requeued vertices never rescan stale history, and
  `MAX_STAR_SCANS` (2×10⁹ work units: incident-facet scans plus ear-clip O(k²) charges — well
  under the 10¹¹ fuel budget) caps the total; on exhaustion the loop stops with a partial —
  still lossless — result (reviewer repro: ~10.75 billion entry checks on a 463k-triangle mesh).
- **Bounded facet storage.** Dead facet records and their fan replacements no longer accumulate:
  once half of a plane's facet table is dead it is compacted (rebuilt without the dead records,
  indices remapped), with `MAX_LOCAL_FACETS` as a hard stop (reviewer repro: 8.7M records,
  ~357 MiB on a 493k-facet box). Links grown by cascading removals are fanned in O(k) when
  convex, skipped when a big link is non-convex, and ear-clipped only up to `MAX_EAR_CLIP_STAR`
  (64) facets — regression test: the reviewer's 350×350 grid box (492,800 facets) crosses the
  recognition gate losslessly in seconds.
- **No per-plane buffer on the overflow path.** A plane past `MAX_PLANE_VERTS` now drops its weld
  topology first and appends its facets straight into the outer output (`simplify_plane` takes
  `out` by reference); the old code built a full bucket `Vec` on top of the still-alive weld map
  (reviewer repro: ~139.5 MiB peak at the 300k-vertex boundary).
- **Design write budget.** A mesh above `MAX_SIMPLIFY_TRIANGLES` is kept whole as a mesh body, and
  after an inch→mm scaling no coordinate survives the single-precision round trip, so the
  serialised body (≈ 278 bytes per facet worst case) can exceed the host's 256 MiB design write
  limit — a 64 MiB inch STL can estimate past 370 MiB. The plugin therefore calls
  `check_design_budget` right after `convert_units` (`MAX_DESIGN_BYTES` = 240 MiB, worst-case
  estimate via `design::serialized_size_estimate`) and fails cleanly with
  `MeshError::DesignTooLarge` instead of letting the host refuse the design mid-write.
- **Weld cells with distinct coordinates never crack the mesh.** A weld cell that receives two
  distinct corner coordinates keeps one representative; a removal whose link contains such a
  vertex used to emit fan facets with the representative while surviving facets kept their own
  coordinate, opening cracks (reviewer repro: two unit boxes offset by 1e-6 plus a closed
  cylinder — eight unmatched edges). Such a vertex is now locked, and a removal is skipped when a
  facet outside its star survives at an ambiguous link vertex (facets inside the star die with it
  and cannot crack anything). Regression test: the two-box repro stays closed while an unrelated
  box still merges.
- **Degenerate facets count towards the target.** Zero-area facets pass through unchanged, but
  were subtracted from the alive count, so the loop stopped with the returned total above the
  target (reviewer repro: 372,400 facets incl. 10,000 zero-area stopped at 345,000 for a 335,000
  target) and recognition was skipped needlessly. `alive` now counts every facet that ends up in
  the output, so `simplify_lossless(mesh, target)` really returns at most `target` triangles.

## Verification

- Unit tests in `simplify.rs`: a densely triangulated flat box collapses to its 12 boundary
  triangles with identical volume and bounds; a tetrahedron (no flat neighbourhoods) and
  curved walls are untouched; hole rims and creases survive; the result is deterministic and
  stays manifold (every edge covered by exactly two facets).
- Import tests in `import.rs`: a ≈ 365k-triangle subdivided plate (above the gate, inside the
  simplification range) is simplified and recognised parametrically with `revmesh.simplified` in
  the report; a mesh above `MAX_SIMPLIFY_TRIANGLES` stays a mesh body with `revmesh.too_large` and
  no clone (`OwnedImport::mesh` is `None`).
- `cargo test`, `cargo clippy` (workspace + wasm target), `cargo xtask component`,
  coverage gate ≥ 80 %.
