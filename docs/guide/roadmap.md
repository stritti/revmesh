# Roadmap

**Current baseline:** [v0.18.0](https://github.com/stritti/revmesh/releases/tag/v0.18.0), released 2026-12-31,
SolidCraft 0.78.0 (`solidcraft/108`). The canonical plan below replaces the earlier execution order;
stable item numbers and release evidence are retained. Completed slices carry their release tag;
work merged after the release is marked **unreleased**. The [December 2 strategy paper (PDF)](/downloads/reverse-engineering-strategy.en.pdf)
is a historical snapshot, not the current plan.

## Peer-reviewed execution order (roadmap 10) {#peer-reviewed-execution-order-roadmap-10}

**Product goal (2026-12-20):** maximise useful, accurately editable CAD geometry on real models.
A fully parametric, verified reconstruction remains the preferred result. A verified partial
reconstruction with meaningful editable features is also a success, reported separately; it must
not be counted as a full conversion. An unverified approximation is not a verified partial result.
No per-model rules and no relaxed fidelity gates to inflate either rate.

The [pinned v0.18.0 baseline](https://github.com/stritti/revmesh/blob/v0.18.0/baseline.json)
records 46 full rebuilds and 62 parts that are not rebuilt, of which 3 open as a checked solid without
parameters and 59 as a mesh. One of these 59 is recognised, but no design for it passes the host rebuild. See [Compatibility](/guide/compatibility) for live results,
[Feature search](/guide/feature-search) for the new experiments and
[the implementation backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
for dependencies and acceptance tests. The previously named holdout has now been inspected for
research; it is a regression set only. Improvements are evaluated on the sealed holdout that exists since v0.14.0.

### Open points, prioritised {#open-points-prioritised}

This is the single execution order after v0.18.0. Within a priority, work proceeds in the order
listed, subject to dependencies. Existing released recognisers remain the fast path.

| Rank | Priority | Roadmap / packages | Next experiment or gate | Evidence / decision |
|---|---|---|---|---|
| 1 | P0 | 10.1–10.3, 10.6, 11.10, 12.4 / RM-001–008, 021, 024, 025, 040, 042, 048 | Pin full/partial/mesh outcomes, editability and fidelity; resolve host-rebuild and resource risks; safe partial output (contract and sealed holdout done in v0.14.0) | 46 full in v0.18.0; one recognised part has no plan that passes the host rebuild and stays a mesh. Preserve valid outputs and original input; improve partial share without weakening gates |
| 2 | P0 | 12.1 / RM-045 (extends 013, 020, 039) | Occupancy and residual scorer, measured outside WASM first — native scorer done (v0.14.0) | 47/70 unexplained removal pieces could not be closed; score additions and removals without requiring residual mesh booleans |
| 3 | P0 | 12.2 / RM-046 (extends 033, 036) | Adaptive direct cross-sections, analytic profiles and contour connectivity — native tool done (v0.14.0) | On seven real models the exploratory section test finds promising regions; thin walls expose raster aliasing |
| 4 | P0 | 12.3–12.4 / RM-047, 048 (extends 005/006, 020/021, 041) | Local feature proposals, small deterministic iterative search, valid full or explicitly partial plans | Existing dispatch accepts only 2/70 residual pieces and flips no part; test independently of the hull and retain useful valid partial plans — greedy search and staged host rebuild done (v0.14.0); its fast-path comparison (v0.16.0, [search vs fast paths](https://github.com/stritti/revmesh/blob/main/research/search-fastpath-2026-12.md)): 0 flips on the regression corpus, the sealed holdout and a fresh 238-part blind set, +28–70 % recognition time on refusals, WASM sandbox in budget to ~25 000 triangles (273.6 s) with over-budget scans refusing cleanly |
| 5 | P1 | 12.5 / RM-049 (extends 027) | Thin-wall/shell hypotheses, native writer and edit tests — native hypotheses done (v0.14.0), host rebuild and plugin wiring open | Existing axis-aligned shell detector is detection-only; thin-walled boxes need event-aware sampling and paired surfaces |
| 6 | P1 | 12.6 / RM-050 (extends 039) | Bounded beam search and feature reordering | Only expand when rank 4 misses valid combinations; compare marginal gain against greedy search — native ablation done (roadmap 12.6): `revmesh_core::beam` (`beam_search`, `compare`; measurement only, not in the plugin's import path), width-bounded states ranked by measured occupancy IoU, width one is exactly the greedy; reports marginal IoU, run times, fields sampled, unions and peak field bytes; feature reordering and the corpus-wide ablation remain |
| 7 | P1 | 12.7 / RM-051 | External comparison: CADFit, StepCAD, MeshToFeatures; richer blind fixtures | Same corpus, actual host rebuild and edits, separate license/compute constraints; no dependency in the plugin — protocol done (roadmap 12.7): identical fixture track `cargo xtask fixtures` (rotated/tessellated variants, thin-wall negatives, edit tasks; CI-checked manifest), measured run `scripts/reference-bench.py` (`revmesh.reference-results/1`), pinned rights in `research/external-references.md`; running the external tools and publishing the metrics remain |
| 8 | P1 | 8.4, 11.2–11.7 / RM-033–038 | Targeted classical fixes and incremental geometry IR | Parallel only for measured blockers or regressions: e.g. mixed rims (level ones done in v0.15.0; those ending on a wall and those cut into pieces on parts in layers done in v0.18.0), parts in layers (plain ones and those with cross bores, countersinks, bevels and conical drill tips done in v0.16.0; side cuts at any angle done in v0.17.0; tapering outlines, i.e. bevels all round and drafts, done in v0.18.0; pins with a conical tip done, unreleased), parts lying askew in the file (done for clean exports in v0.17.0), local contour/fit hypotheses; do not extend the stalled closed-piece dispatch blindly |
| 9 | P2 | 10.7, 12.8 / RM-026, 028–030, 052 | Touching bodies and cavities (separate bodies done in v0.15.0), general loft/sweep/revolve subfeatures; sheet-metal feasibility | Reuse cross-section tracks; host probes and editability before writing; prioritize only by measured benefit |
| 10 | P2/P3 | 9.1–9.3, 10.8, 12.9 / RM-010–017, 031–032, 043–044 | Scan robustness, external typed AI proposals, differentiable refinement | Independent scan evidence, explicit external-data consent, no model training or network in the plugin |
| 11 | P1 | 6.2, 9.1, 11.2–11.7 / RM-014, 036, 037, 038, 053–057 | Recognition-rate improvement strategies (2026-12-28 analysis): robust circle/arc fitting (Pratt/Taubin/Hyper + Huber-IRLS), two-pass tolerance learning from the dihedral profile, hybrid partial reconstruction as standard path, moment-based quadric segmentation, coaxial normal-angle splitting + GlobFit, ellipse/conic contour segmentation | First slices of circle fitting, tolerance learning and normal-angle splitting done (v0.16.0); circle fitting brought one more corpus part. [Analysis](https://github.com/stritti/revmesh/blob/main/research/recognition-rate-improvement-2026-12-28.md): baseline then 23.1 % full parametric (25/108); strategies ranked by WASM compatibility and expected measurable gain; no relaxed fidelity gates |
| 12 | P1/P2 | 10.9 / RM-058–060 (feeds 021, 047, 049, 052) | Use what SolidCraft 0.69–0.76 added: exact-face fidelity measurements in the corpus run first (recorded per part, v0.16.0; the wrong arc dimensions they revealed are fixed in v0.17.0), then several staged candidates per import (bounded list done in v0.16.0; a design that fails or is not the part leaves it to the next reader, v0.18.0; reuse not measured yet), then the source mesh kept beside a solid without parameters | [Release review](https://github.com/stritti/revmesh/blob/main/research/solidcraft-releases-2026-12-28.md): the new inspection commands work from `solidcraft-cli` but are closed to the plugin's sandbox; cache reuse between staged designs shows no clear gain on small fixtures; Check Body calls a known bad solid sound, so no own gate is dropped. [Next reader](https://github.com/stritti/revmesh/blob/main/research/next-reader-2026-12-31.md): blind `crossed` parts 60 → 67 of 72, no corpus or blind part lost |

Foundation gates remain mandatory throughout. Profiling, cancellation, licensing and native
host capabilities are checked before any production integration. The 1% volume and existing
bidirectional surface-deviation gates stay in force for a complete or hybrid solid; a separate
partial reference result is not compared as if it were the whole solid.

Release evidence and detailed former blocker ordering from 2026-12-17 are preserved in
the [v0.13.0 roadmap](https://github.com/stritti/revmesh/blob/v0.13.0/docs/guide/roadmap.md),
[cut-rim/conical measurements](https://github.com/stritti/revmesh/blob/main/research/cuts-inside-2026-12-19.md),
[piece dispatch](https://github.com/stritti/revmesh/blob/main/research/piece-dispatch-2026-12.md),
[ablation](https://github.com/stritti/revmesh/blob/main/research/surface-share-ablation-2026-12.md) and
[recognition-rate improvement strategies](https://github.com/stritti/revmesh/blob/main/research/recognition-rate-improvement-2026-12-28.md).
The older priority inventory is superseded, not a second plan.

## Items (stable numbering — referenced as `roadmap X.Y`)

One file per item; measurement records live in [research/](https://github.com/stritti/revmesh/blob/main/research/) and are linked from the items.

- [1. Skeleton](/roadmap/1)
- [2. Plates](/roadmap/2)
- [3. Recognisers checked against the reference tools](/roadmap/3)
- [4. Checking](/roadmap/4)
- [5. Reworkable sketches](/roadmap/5)
- [6. More parts, fitted robustly](/roadmap/6)
- [7. Import and conversion](/roadmap/7)
- [8. Usable in practice](/roadmap/8)
- [9. Noise-robust, versatile reverse engineering](/roadmap/9)
- [10. Verified, editable reconstruction (peer review, 2026-12-02)](/roadmap/10)
- [11. General recognition mechanisms (literature survey, 2026-12-11)](/roadmap/11)
- [12. Geometry-guided feature search (2026-12-20, in progress)](/roadmap/12)

The historical in-place converter (7.7, [issue #70](https://github.com/stritti/revmesh/issues/70))
was released in v0.5.0 and is no longer distributed since v0.10.0. SolidCraft's native
`mesh.convert` is a different workflow: see [Use](/guide/use#converting-a-mesh-body).
Its solid conversion does not promise a revmesh-style feature history.

Contributions are very welcome: bug reports, STL files that import badly, recognisers, docs.
Start with [CONTRIBUTING.md](https://github.com/stritti/revmesh/blob/main/CONTRIBUTING.md).
