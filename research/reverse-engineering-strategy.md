# Strategy: from mesh-to-CAD converter to noise-robust reverse-engineering system (roadmap 9)

Status: historical strategy, refined by the peer review in [reverse-engineering-backlog.md](reverse-engineering-backlog.md) and roadmap 10. Where they differ, the peer-reviewed gates and execution order take precedence. Original strategy adopted into the roadmap as item 9 on 2026-12-02. This note is the reasoning:
the five stages, the evidence behind them, the reference sources with their licenses, and the
acceptance criteria. Nothing here is implemented yet; each sub-item lands as its own pull request.

> Historical strategy from 2026-12-02. Host pins, measurements and the proposed two-plugin
> workflow describe that point in time. revmesh-convert was retired in v0.10.0.
> The current execution order and acceptance criteria are in the [roadmap](../docs/guide/roadmap.md)
> and [feature-search plan](../docs/guide/feature-search.md).

## The problem

revmesh recognises clean, axis-aligned CAD exports and printed parts well (see the recognition
rate tracked in CI, roadmap 8.3), but three classes of input still fall back to a mesh body:

1. **Noisy or slanted input.** The recognisers are pinned to sketches on the XY/YZ/XZ planes and
   to axis-parallel extrusions. A scan or a file exported rotated in space is recognised as a
   slanted prism (roadmap 6.1) but kept a mesh (roadmap 8.5), and realistic measurement noise
   degrades primitive fitting: in mesh2cad's own self-test benchmarks, at 0.2 mm Gaussian noise
   `countersunk_plate` fails in 2 of 3 seeds and falls back to a 16,342-triangle facet mesh
   (0.590 mm Hausdorff error), `filleted_plate` is exact in only 2 of 3 seeds (0.857 mm) and
   `filleted_box` degrades to 0.845 mm — mesh2cad therefore explicitly excludes noisy scans and
   organic shapes.
2. **Analytical gaps.** General spheres and cones as standalone primitives, partial fillets
   between two planes, and coaxial cylinder-cone transitions are not recognised (countersink
   cones and drafted bosses exist as hole/boss features only). The remaining roadmap gaps are
   edge rounds/chamfers on only some edges of combined parts (the most common blocker in the
   printed-parts corpus, roadmap 8.3/8.4).
3. **Fallback and verification.** Beyond 8.2's partial recognition there is no staged degradation
   with a machine-readable fidelity report (volume error, RMS, Hausdorff, surface share within
   tolerance), and `cargo xtask check` has no track for controlled noise.

## The five stages (roadmap 9.1–9.5)

1. **Noise-adaptive preprocessing, alignment, wire healing** (revmesh-core). Profile the
   dihedral-angle distribution of neighbouring facets: clustered at discrete values (clean CAD
   exports) → segment on raw normals, keeping faces of one or two facets; continuous (scans) →
   Taubin-smoothed working copy for normal estimation and region growing only, with the final
   least-squares fits on the raw vertices (mesh2cad 0.11.0's dual path). Add a switchable voxel
   filter for dense scans (Detessellate's `PointPlaneSketch`), configurable tolerance presets
   (CAD export / 3D-print STL / noisy scan; angle, projection, stitch tolerances as in
   Danxtream/Mesh2CAD-Converter), automatic 3-2-1 / principal-axis alignment before recognition
   (Unmesh, Detessellate's `MeshPlacement`) with the inverse rigid transform written back as
   `Move1`, and 50 µm wire healing (Detessellate's `ConstrainAllPointOnPoint`,
   `SketcherWireDoctor`) before the constraint solver.
2. **Analytical extension and stable intersection construction** (revmesh-core). General spheres
   (merging small noisy patches into one spherical region) and cones (normal-ray, algebraic and
   constant-normal-angle fits with robust non-linear refinement), coaxial cylinder-cone splits by
   the normal-to-axis angle, 45° hole chamfers and narrow partial fillets (mesh2cad
   0.11.0–0.34.0). Edges and circle contours come from analytical surface intersections
   (plane ∩ cylinder/sphere/cone, triple-plane intersections), never from raw triangle borders —
   the `countersunk_plate` failure under noise shows a single noisy vertex touching cone and
   bore wall is enough to collapse the B-rep build.
3. **SolidCraft-native features under the WASM budget** (revmesh-core, revmesh-plugin).
   Recognise revolve (coaxial cylinder/cone/ring runs → one half-section sketch + `revolve`),
   shell (constant wall thickness → extrude + `shell` with `shell_t`), sheet-metal flanges
   (constant bend radii between planar legs) and loft (Detessellate's `MeshCSToSplines`
   cross-section splines → `loft`). Protect the budget (128 MiB RAM, 120 s deadline, 10¹¹ fuel;
   solidcore rebuild latency from its issue #3992) with an optional `parry3d-f64` R*-tree (and
   `csgrs`) for in-memory distance/raycast queries, sketch-level fillet arcs instead of late 3D
   fillet chains, patterns for repeats, and revmesh-convert sub-selection of single regions.
4. **Staged hybrid fallback, fidelity report, benchmark suite** (revmesh-core, xtask). Three-stage
   cascade building on 8.2: full parametric feature tree → hybrid facet body (vertices snapped
   onto the fitted surfaces, unrecognised sub-meshes kept via revmesh-convert) → diagnosed raw
   mesh. Each stage reports volume error, RMS and Hausdorff distance and the surface share within
   the tolerance, gated by mesh2cad's thresholds (volume ≤ 1 %, deviation ≤ max(4·tol, 0.1 mm)).
   Extend CI next to the real-file corpora (8.3) with deterministic noise levels
   (0 / 0.05 / 0.2 mm Gaussian × 3 seeds, as in mesh2cad) plus occlusion/density artefacts, over
   ABC, Fusion 360 Gallery, MCB and Thingi10K samples.
5. **Optional external AI layer over SolidCraft's MCP server** (companion package, never inside
   the WASM sandbox). revmesh-convert converts all safely identifiable prismatic and
   rotationally symmetric features and marks the remaining rest bodies with bounding box, main
   axes and the deviation report. An external orchestration layer (CADReasoner-style
   edit-compile-render-check loop with best-so-far acceptance, via `solidcraft-cli mcp`, whose
   host transactions discard invalid steps) refines the rest geometry; PLLM-style self-training on
   unlabeled B-rep corpora (ABC) provides SolidCraft-syntax training pairs long-term.

## Reference sources and licenses

| Source | License | Use |
|---|---|---|
| emirmrkaljevic/mesh2cad | MIT | direct algorithmic port to Rust (dual normal path, sphere/cone fits, analytical intersections, hybrid fallback, gates) — revmesh-core & xtask |
| bit-spirit/unmesh | AGPL-3.0 | concept and UX inspiration only (no code port, copyleft): 3-2-1 alignment, ±0.1 mm report, MCP workflow |
| DesignWeaver3D/Detessellate | not stated in the sources — check before any code port | geometric heuristics: 50 µm snap, wire healing, voxel filter, loft cross-section splines |
| Danxtream/Mesh2CAD-Converter | not stated — check | configurable tolerance presets instead of fixed thresholds |
| parry3d / parry3d-f64, csgrs | open-source Rust crates (exact SPDX id to verify in `deny.toml`) | direct Cargo dependency for R*-tree distance, raycast and intersection queries in WASM — revmesh-core |
| CADReasoner, CAD-Recode, PLLM, Point2CAD, ComplexGen | academic publications | architecture template for the iterative edit-render-check loop and self-training, outside the sandbox |
| ABC, Fusion 360 Gallery, MCB, Thingi10K | public research datasets | regression tests and scan-simulation benchmarks — xtask check / CI |

## Acceptance criteria (CI / xtask)

- Arbitrarily rotated standard parts produce valid SolidCraft sketches (stage 1); closed wire
  contours without solver errors.
- Noisy countersunk/rounded parts (0.2 mm Gaussian noise) beat mesh2cad's benchmark (1/3 resp.
  2/3 seeds exact) (stage 2).
- WASM budget respected (128 MiB, 120 s, 10¹¹ fuel) and measurable solidcore rebuild-time reduction
  vs. single-fillet chains (stage 3).
- Full-parametric stage holds ≤ 1 % volume error and ≤ max(4·tol, 0.1 mm) deviation; the fidelity
  report states the surface share within ±0.1 mm (stage 4).
- The external MCP loop monotonically reduces geometric error per accepted step, with no invalid
  B-rep states thanks to host transactions (stage 5).
