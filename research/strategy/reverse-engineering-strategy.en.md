---
title: "revmesh | Reverse Engineering"
lang: en
---

# Strategy for Editable CAD Reconstruction

**Technical strategy paper · December 2026 · Draft for project review**

![From a triangulated part through analytical regions to a parametric model](figures/en/mesh-to-cad.svg)

## Executive summary

revmesh aims to turn polygon meshes into traceable, dimensionally accurate and genuinely editable CAD designs. It remains a deterministic Rust/WASM solution for SolidCraft that runs offline. Geometric recognition, interpretation of design intent and host output are separated gradually. Success is measured by the quality of the rebuilt model, not by the number of primitives recognised.

The work builds on existing recognisers, parametric sketches, real-world test corpora and the in-place revmesh-convert tool. New reconstruction methods are enabled only once reliable validation and resource limits are in place. Uncertain geometry is preserved. An optional external AI agent may later propose additional hypotheses.

**Status:** This paper describes the target architecture and the proposed work in [PR #179](https://github.com/stritti/revmesh/pull/179). It does not establish that planned features are implemented or that experimental targets have been measured.

## 1. Starting point and product vision

revmesh imports STL, OBJ and PLY meshes into SolidCraft. Its shared Rust engine recognises analytical features and reconstructs a feature history. revmesh-convert converts existing mesh bodies in the open document. The existing recognisers, parametric design builder, loss reports and test infrastructure form the starting point.

The project distinguishes three input classes: clean CAD tessellations, functional 3D-print models, and noisy or incomplete scans. The first two take priority. Arbitrary organic freeforms are not a goal for the first stable version.

| Goal | Practical consequence |
|---|---|
| Dimensional accuracy | Check surfaces, local dimensions and topology |
| Editability | Reconstruct useful parameters and geometric relationships |
| Reliability | Keep the original unless reconstruction has been validated |
| Portability | Keep pure geometry and planning independent of the host |
| Offline operation | Do not require external services for core functions |

**Design intent:** A mesh does not uniquely determine the original feature history. revmesh therefore generates a plausible, geometrically validated history. For example, equally sized holes may share one parameter when the measurements and tolerance support that choice.

**Planning baseline:** The strategy builds on the snapshot reviewed in PR #179. Since then, axis alignment for slanted imported parts (roadmap 8.5) and revmesh v0.8.0 have landed on `main`. The current SolidCraft pin is v0.54.1. Further alignment and host capabilities discussed here are planning goals; the versioned roadmap and current project state remain authoritative.

## 2. Target architecture

![Geometry pipeline from mesh diagnostics to the IR, model plan and host validation](figures/en/architecture.svg)

The core remains the single source of geometry algorithms. The importer and convert plugin handle host integration, not recognition. The strategy does not call for rewriting all recognisers.

| Component | Responsibility |
|---|---|
| Mesh / preprocessing | Parsing, topology, noise diagnostics and working representation |
| Fitting / alignment | Local reference frames and robust analytical surface models |
| Geometry IR | Surface parameters, supporting regions, bounded edges, adjacency and uncertainty |
| ModelPlan | Typed operations, parameters, constraints, dependencies and coordinate frames |
| Host adapter | Translate supported plans into SolidCraft operations for both plugins |
| Validator / report | Actual rebuild, fidelity, editability, resources and outcome status |

**Architecture rule:** A cylinder is a geometric observation first. Whether it is a hole, boss, fillet or revolved body is decided in feature synthesis. Multiple candidates may interpret the same region; invalid or unsupported ones are discarded before scoring.

Start with one end-to-end slice: existing plate recognition → neutral ModelPlan → existing SolidCraft output. Regression tests must show identical parameters and geometrically equivalent results. Only then extend the Geometry IR to planes and cylinders.

## 3. Robust geometry and design intent

**Input pipeline.** Before fitting, record non-finite coordinates, degenerate and duplicate facets, open boundaries, non-manifold edges, connected components and local noise indicators. The original remains the reference. Keep the strict path for clean CAD exports. Scans may use feature-preserving local Taubin smoothing of normals, Huber/IRLS fitting and bounded RANSAC; use voxel samples only to generate hypotheses.

**Alignment.** Area-weighted PCA, dominant planes and cylinder axes yield multiple candidates. Symmetries and unstable eigenvalues require deterministic tie-breaking. Keep the original position and orientation by default. Explicit alignment to world axes is a separate operation. Do not emit an arbitrary rotation as Move1 without evidence that the host supports it.

**Analytical geometry.** Migrate planes and cylinders to the shared IR; general cones, spheres and toroidal regions follow. Existing local torus fits are a separate case. Limit surface intersections to observed regions: plane/cylinder and plane/cone intersections can produce ellipses, lines or other conic sections as well as circles. Wire cleanup uses scale- and feature-aware tolerances rather than a universal snap value. Reject collapsed and self-intersecting contours.

**Parametrisation.** Coaxial surfaces may form a revolve candidate; parallel, concentric or symmetric features may yield constraints. Model selection weighs geometric error, unexplained regions, editability and measured rebuild cost. A shorter feature tree is not necessarily better. Parameter edits must preserve the expected geometric relationships.

| Native features | Order / prerequisite |
|---|---|
| Extrude, pattern, fillet, chamfer | Generalise and validate the existing paths |
| Revolve | First new native synthesis after a host capability test |
| Shell, loft, sweep, multi-body | Follow stable validation and topology handling |
| Sheet metal | Feasibility study; do not invent K-factors or flat patterns |

## 4. Quality assurance and safe fallbacks

![Validation loop with hard gates, alternatives and original-geometry preservation](figures/en/validation.svg)

The actual host geometry is the reference for validating the reconstruction. A volume difference alone is not enough: a displaced hole can preserve volume. Evaluate area-weighted surface distances in both directions for every candidate. A sampled maximum is not an exact Hausdorff distance.

| Metric | Purpose |
|---|---|
| Host rebuild and solid validity | Structural correctness |
| RMS, P95/P99, sampled maximum | Global and local deviation |
| Coverage in each direction | Missing or extra surfaces |
| Volume, components, local dimensions | Plausibility and topology; volume only for suitable solids |
| Rebuild after parameter edits | Genuine design editability |
| Memory, fuel, duration, host calls | Feasibility within the sandbox budget |

Experimental starting profiles for benchmarks, not product guarantees:

| Profile | Distance threshold | Coverage in each direction | Volume error |
|---|---:|---:|---:|
| CAD export | 0.02 mm | ≥ 99% | ≤ 0.5% |
| Print STL | 0.10 mm | ≥ 98% | ≤ 1% |
| Scan | 0.30 mm | ≥ 95% | ≤ 2% |

Calibrate these values against tessellation, part size and measurement noise. Keep existing strict gates until an improvement has been demonstrated. A missing measurement is unknown, not zero.

**Outcome types:** exact parametric solid, approximate parametric solid, partial reconstruction with separately marked residual geometry, valid faceted solid, or unchanged mesh. Combine geometry into a hybrid only when topological validity has been demonstrated. Do not silently fill missing scan surfaces.

## 5. Host integration and resources

The available WIT interface, declared capabilities and tests against the pinned host version determine which operations are allowed. A SolidCraft UI or CLI feature alone does not establish plugin support. The capability matrix records `supported`, `unsupported` or `unknown` per entry point, together with test evidence. When the host changes, check the vendored interface and upstream documentation at both the pinned version and main.

**In-place transaction:** Capture the selection, document token and dependencies; validate the candidate in isolation; check the revision again; replace only atomically or with proven rollback semantics. Errors, cancellation, unavailable evaluation or stale selections must not change the original or unrelated bodies. Keep the original if these guarantees are unavailable.

| Resource | Documented planning bounds |
|---|---|
| WASM memory | 128 MiB requested |
| Deadline | 120 s requested |
| Fuel | 10¹¹ requested |
| Host transfer | Typically 1 MiB per bounded call; verify the interface |

These are limits requested by the reviewed snapshot, not utilisation targets. Check the manifest and host before implementation. A central budget limits iterations, candidates, samples, indices and host calls. Avoid duplicating the full input; release temporary structures early. Report cancellation and exhaustion with explicit status codes.

Benchmark Parry3D-f64 behind a small spatial-query interface against the existing implementation first. A BVH does not guarantee logarithmic runtime for every geometry. Defer additional CSG engines until there is evidence of a concrete benefit. Compare kernel benchmarks with the same host, hardware and fixtures.

## 6. Implementation roadmap

![Dependent milestones from baseline through the optional external agent](figures/en/roadmap.svg)

| Milestone | Outcome | Priority |
|---|---|---|
| M0 · 10.1 | Baseline, report, fidelity and budget gates | P0 |
| M1 · 10.2–3 | Neutral plan, adapter, capability and placement tests | P0 |
| M2–3 · 10.4 | Noise handling, alignment, IR and robust intersections | P1 |
| M4 · 10.5 | Design intent, constraints and revolve | P1 |
| M5 · 10.6 | Safe hybrid results, panel and reports | P1 |
| M6 · 10.7 | Shell, loft, sweep and multi-body | P2 |
| M7 · 10.8 | Optional external-agent prototype | P3 |

Roadmap 8 continues in parallel. After establishing the baseline, the architectural work does not block corpus-driven chamfers and fillets on intermediate step edges or safe partial recognition. The stable identifiers in roadmaps 8 and 9 are retained. Roadmap 10 clarifies execution order.

The [implementation backlog](https://github.com/stritti/revmesh/blob/1c00aabf57588097514a00d5aa17922cf3fe211e/research/reverse-engineering-backlog.md) defines RM-001 to RM-032, their dependencies and acceptance scenarios. Start with RM-001 (baseline), RM-002 (report), RM-003 (fidelity) and RM-004 (budget). RM-005–008 provide the plan, adapters and host contracts; RM-022 and RM-024 are needed early for safe replacement and rebuilds after parameter edits. release-please assigns version numbers; the milestones are not release commitments.

## 7. Benchmarking and definition of done

| Test level | Scope |
|---|---|
| PR | Unit, regression, negative and metamorphic tests; host contract; both plugins; existing 80% coverage gate |
| Nightly (planned) | Larger licensed corpora, more seeds, outliers, occlusion, varying density and tessellation |
| Release | Documented support scope, full relevant host matrix, stable fallbacks and reproducible quality |

Synthetic-noise smoke tests start with 0 / 0.05 / 0.2 mm and three fixed seeds. Extended variants cover rotation, translation, scaling with corresponding units, reordered triangles and variable tessellation. For synthetic scans, compare against both the clean reference model and the noisy observation. Feature precision and recall require labelled reference data. Record corpus results and rejection reasons case by case.

Each implementation PR references roadmap and RM identifiers and records the baseline, change, positive and negative tests, rebuild and parameter checks, resource impact and provenance. Retain the existing `cargo xtask check`, `cargo xtask plugin-test`, `cargo test`, Clippy, coverage and `cargo deny` checks. Regenerate golden files rather than editing them by hand. State which checks were not run. Keep both roadmap locales and the README in sync.

## 8. Optional AI extension

![Isolated external agent with deterministic validation and user approval](figures/en/mcp.svg)

An independent agent can receive unresolved regions, dimensions, reports and optional views. It proposes typed model plans, not arbitrary executable code. Build candidates in isolated documents. Only valid candidates that improve the agreed overall quality are eligible for user approval. Bound the number of iterations and commands. Sending models or scans outside the system requires explicit consent. Defer custom model training; neither AI nor complete freeform reconstruction is a prerequisite for a stable core release.

## 9. Risks, licensing and sources

| Risk | Mitigation |
|---|---|
| Host contract changes | Adapter and pinned contract tests |
| Incorrect feature recognition | Hard gates, negative cases and alternative hypotheses |
| Memory or fuel trap | Bounded working data, headroom and safe cancellation |
| Models that cannot be edited | Rebuilds after parameter edits and local dimension checks |
| Licence conflicts | Record source revision, SPDX, attribution and model rights |

mesh2cad is an algorithmic reference. Code reused under MIT requires provenance and licence notices. Unmesh is a conceptual reference; verify licensing before reusing code from other projects. Dataset models retain their individual terms; the licence of the collection does not automatically apply. Review AI weights and training data separately.

**Project sources:** [revmesh repository](https://github.com/stritti/revmesh) · [PR #179](https://github.com/stritti/revmesh/pull/179) · [Roadmap](https://stritti.github.io/revmesh/guide/roadmap) · [Backlog at the reviewed commit](https://github.com/stritti/revmesh/blob/1c00aabf57588097514a00d5aa17922cf3fe211e/research/reverse-engineering-backlog.md) · [SolidCraft plugin contract](https://github.com/tangency-labs/solidcraft/blob/v0.54.1/docs/plugins.md) · [Kernel evaluation #3992](https://github.com/tangency-labs/solidcraft/issues/3992).

**Method references:** [mesh2cad](https://github.com/emirmrkaljevic/mesh2cad) · [Parry3D](https://docs.rs/parry3d-f64/) · [Efficient RANSAC, Schnabel et al.](https://doi.org/10.1111/j.1467-8659.2007.01016.x) · [ABC Dataset](https://deep-geometry.github.io/abc-dataset/) · [Fusion 360 Gallery](https://github.com/AutodeskAILab/Fusion360GalleryDataset) · [Thingi10K](https://ten-thousand-models.appspot.com/). These references inform later implementation checks; they do not establish current revmesh benchmark results.

*All figures are original schematic illustrations. This paper supplements the roadmap; where they differ, use the current verified project state.*
