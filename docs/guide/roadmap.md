# Roadmap

**Current baseline:** [v0.20.0](https://github.com/stritti/revmesh/releases/tag/v0.20.0), released 2027-01-02,
SolidCraft 0.80.0 (`solidcraft/110`). The canonical plan below replaces the earlier execution order;
stable item numbers and release evidence are retained. Completed slices carry their release tag;
work merged after the release is marked **unreleased**. The [December 2 strategy paper (PDF)](/downloads/reverse-engineering-strategy.en.pdf)
is a historical snapshot, not the current plan.

## Peer-reviewed execution order (roadmap 10) {#peer-reviewed-execution-order-roadmap-10}

**Product goal (2026-12-20):** maximise useful, accurately editable CAD geometry on real models.
A fully parametric, verified reconstruction remains the preferred result. A verified partial
reconstruction with meaningful editable features is also a success, reported separately; it must
not be counted as a full conversion. An unverified approximation is not a verified partial result.
No per-model rules and no relaxed fidelity gates to inflate either rate.

The [pinned v0.20.0 baseline](https://github.com/stritti/revmesh/blob/v0.20.0/baseline.json)
records 48 full rebuilds and 60 parts that are not rebuilt, of which 1 opens as a checked solid without
parameters and 59 as a mesh. Two of these 59 are recognised, but no design for them passes the host rebuild. See [Compatibility](/guide/compatibility) for live results,
[Feature search](/guide/feature-search) for the new experiments and
[the implementation backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
for dependencies and acceptance tests. The previously named holdout has now been inspected for
research; it is a regression set only. Improvements are evaluated on the sealed holdout that exists since v0.14.0.

### Open points, prioritised {#open-points-prioritised}

This is the single execution order after v0.20.0. Within a priority, work proceeds in the order
listed, subject to dependencies. Existing released recognisers remain the fast path.

**Reordered on 2027-01-01** on new measurements. Editability moves up: 8 of the 47 full parts contain arcs
written as chains of short straight sides, which are exact but hardly editable ([mesh2cad 0.45 measured](https://github.com/stritti/revmesh/blob/main/research/mesh2cad-0.45-2027-01-01.md)).
The classical fixes move up because they brought the recent gains in the rate. The feature search moves down:
it is built and flipped no part. SolidCraft 0.78 and 0.79 bring a comparison in both directions and a thin extrusion with a
closed end, which are entered at ranks 1 and 5.

| Rank | Priority | Roadmap / packages | Next experiment or gate | Evidence / decision |
|---|---|---|---|---|
| 1 | P0 | 10.1–10.3, 10.6, 10.9, 11.10, 12.4 / RM-001–008, 021, 024, 025, 040, 042, 048, 059 | Pin full/partial/mesh outcomes, editability and fidelity; resolve host-rebuild and resource risks; safe partial output (contract and sealed holdout done in v0.14.0); compare source and rebuild in both directions in the measurement runs (`inspect.compare`, RM-059; done in v0.20.0) | 48 full in v0.20.0; two recognised parts have no plan that passes the host rebuild and stay a mesh. Both directions are recorded per part: [59 full parts measured](https://github.com/stritti/revmesh/blob/main/research/rm059-exact-fidelity.md), of them two are off by 0.10 and 0.15 mm where no source vertex shows it, all are within their limit. Preserve valid outputs and original input; improve partial share without weakening gates |
| 2 | P0 | 5.5, 11.4 / RM-061, 064 | Equal chamfers that meet in corners as one chamfer along all their edges (done, unreleased); done in v0.20.0: arcs and round slots in the cuts of combined parts as arcs and slots with their own dimensions, instead of chains of short sides | Full corpus parts with such chains 8 → 3, no full part lost; length, width, depth and angle of slots changed and rebuilt ([note](https://github.com/stritti/revmesh/blob/main/research/cut-arcs-2027-01-01.md)). The chamfers: `shelf-bracket` 0.242 → 0.001 mm off, one size to change ([note](https://github.com/stritti/revmesh/blob/main/research/bevel-core-2027-01-02.md)). Both raise editability, not the rate |
| 3 | P0 | 8.4, 11.2–11.7 / RM-033–038 | Targeted classical fixes and incremental geometry IR | Rank causes on real parts not used for development so far (50 new ones since 2027-01-01, `printables-fresh`) and build what frees several; done so far: mixed rims (level ones done in v0.15.0; those ending on a wall and those cut into pieces on parts in layers done in v0.18.0), parts in layers (plain ones and those with cross bores, countersinks, bevels and conical drill tips done in v0.16.0; side cuts at any angle done in v0.17.0; tapering outlines, i.e. bevels all round and drafts, done in v0.18.0; pins with a conical tip done in v0.19.0; engraved letters, ridges along walls and cuts that run into one another done in v0.20.0), parts lying askew in the file (done for clean exports in v0.17.0), local contour/fit hypotheses; do not extend the stalled closed-piece dispatch blindly |
| 4 | P1 | 5.6, 5.7 / RM-062, 063 (extends 038) | Counterbores as one feature, then hole patterns, also through pads, on combined parts | Counterbores: 5 in 2 of 47 full corpus parts. Patterns: count them on the corpus before building |
| 5 | P1 | 12.5 / RM-049 (extends 027) | Thin-wall/shell hypotheses, native writer and edit tests — native hypotheses done (v0.14.0), host rebuild and plugin wiring open | Existing axis-aligned shell detector is detection-only; thin-walled boxes need event-aware sampling and paired surfaces. First writer to try: Thin Extrude with `close_ends` (SolidCraft 0.80.0), which built a test tray with exact volume in one feature; floor and wall must be equally thick |
| 6 | P1 | 6.2, 9.1, 11.2–11.7 / RM-014, 036, 037, 038, 053–057 | Recognition-rate improvement strategies (2026-12-28 analysis): robust circle/arc fitting (Pratt/Taubin/Hyper + Huber-IRLS), two-pass tolerance learning from the dihedral profile, hybrid partial reconstruction as standard path, moment-based quadric segmentation, coaxial normal-angle splitting + GlobFit, ellipse/conic contour segmentation | First slices of circle fitting, tolerance learning and normal-angle splitting done (v0.16.0); circle fitting brought one more corpus part. [Analysis](https://github.com/stritti/revmesh/blob/main/research/recognition-rate-improvement-2026-12-28.md): baseline then 23.1 % full parametric (25/108); strategies ranked by WASM compatibility and expected measurable gain; no relaxed fidelity gates |
| 7 | P1 | 12.7 / RM-051 | External comparison: CADFit, StepCAD, MeshToFeatures; richer blind fixtures | Same corpus, actual host rebuild and edits, separate license/compute constraints; no dependency in the plugin — protocol done (roadmap 12.7): identical fixture track `cargo xtask fixtures` (rotated/tessellated variants, thin-wall negatives, edit tasks; CI-checked manifest), measured run `scripts/reference-bench.py` (`revmesh.reference-results/1`), pinned rights in `research/external-references.md`; running the external tools and publishing the metrics remain |
| 8 | P1/P2 | 10.9 / RM-058, 060 (feeds 021, 047, 049, 052) | Use what SolidCraft 0.69–0.76 added: several staged candidates per import (bounded list done in v0.16.0; a design that fails or is not the part leaves it to the next reader, v0.18.0; one that SolidCraft refuses is first tried with its fillets and chamfers edge by edge, unreleased; reuse not measured yet), then the source mesh kept beside a solid without parameters | [Release review](https://github.com/stritti/revmesh/blob/main/research/solidcraft-releases-2026-12-28.md): the new inspection commands work from `solidcraft-cli` but are closed to the plugin's sandbox; cache reuse between staged designs shows no clear gain on small fixtures; Check Body calls a known bad solid sound, so no own gate is dropped. [Next reader](https://github.com/stritti/revmesh/blob/main/research/next-reader-2026-12-31.md): blind `crossed` parts 60 → 67 of 72, no corpus or blind part lost |
| 9 | P2 | 12.1–12.4 / RM-045–048 (extends 005/006, 013, 020/021, 033, 036, 039, 041) | Occupancy scorer, adaptive cross-sections and greedy search are built and stay as the last reader; extend only when a measured part needs it | 47/70 unexplained removal pieces could not be closed; score additions and removals without requiring residual mesh booleans. On seven real models the exploratory section test finds promising regions; thin walls expose raster aliasing. Existing dispatch accepts only 2/70 residual pieces and flips no part; test independently of the hull and retain useful valid partial plans — greedy search and staged host rebuild done (v0.14.0); its fast-path comparison (v0.16.0, [search vs fast paths](https://github.com/stritti/revmesh/blob/main/research/search-fastpath-2026-12.md)): 0 flips on the regression corpus, the sealed holdout and a fresh 238-part blind set, +28–70 % recognition time on refusals, WASM sandbox in budget to ~25 000 triangles (273.6 s) with over-budget scans refusing cleanly |
| 10 | P2 | 12.6 / RM-050 (extends 039) | Bounded beam search and feature reordering | Only expand when rank 9 misses valid combinations; compare marginal gain against greedy search — native ablation done (roadmap 12.6): `revmesh_core::beam` (`beam_search`, `compare`; measurement only, not in the plugin's import path), width-bounded states ranked by measured occupancy IoU, width one is exactly the greedy; reports marginal IoU, run times, fields sampled, unions and peak field bytes; feature reordering and the corpus-wide ablation remain |
| 11 | P2 | 10.7, 12.8 / RM-026, 028–030, 052 | Touching bodies and cavities (separate bodies done in v0.15.0), general loft/sweep/revolve subfeatures; sheet-metal feasibility | Reuse cross-section tracks; host probes and editability before writing; prioritize only by measured benefit |
| 12 | P2/P3 | 9.1–9.3, 10.8, 12.9 / RM-010–017, 031–032, 043–044 | Scan robustness, external typed AI proposals, differentiable refinement | Independent scan evidence, explicit external-data consent, no model training or network in the plugin |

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
