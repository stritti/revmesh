# Reverse-engineering implementation backlog

Status: proposed, peer-reviewed 2026-12-02. Plan of record: roadmap 10, refining stable items 8 and 9.
Baseline main: aebe9668fb320da95b07949494f2f13d1a32f818; release manifest at this revision: 0.6.0. An alignment PR and a 0.7.0 release PR are open; reconcile their merged changes before implementation. This is planning, not implementation evidence.

## Product and architecture decisions

- Recover plausible editable design intent, not unknowable original history. Keep mesh2cad parity as a regression reference.
- Reuse current recognisers, specs, builders, reports and partial recognition. Introduce neutral contracts one vertical slice at a time; no speculative crate proliferation.
- Geometry IR: stable region IDs, analytic surface parameters, support references (not duplicated vertices), trimmed boundary loops, adjacency, fit residuals, coverage and conditioning. ModelPlan: typed operations, dependencies, units, local frames, expressions and candidate scores. Host adapters lower supported plans for importer and convert.
- Strict clean CAD path remains default. Approximation and pose changes require explicit policy; never remove a small feature merely because it is small.
- Distinguish validity, fidelity, editability and confidence. Confidence is evidence, not a calibrated probability unless calibration is demonstrated.
- Reject invalid/unsupported candidates before ranking valid ones by geometric error, unresolved coverage, editability and measured rebuild cost. Feature count alone is not a quality metric.

## Ordered work packages (proposal IDs, not GitHub issues)

| ID | Priority | Scope | Depends on | Acceptance |
|---|---|---|---|---|
| RM-001 | P0 | Current corpus/host baseline | none | pin revision, toolchain, fixtures, host and results; report refusals and partial outcomes — baseline done (**unreleased**): `baseline.json`, CI-checked via `scripts/baseline.py --check` |
| RM-002 | P0 | Versioned conversion report | 001 | round-trip schema, explicit unknown metrics, stable reason codes — done (**unreleased**, roadmap 10.2): report `details` with schema `revmesh.report/1`, metrics as explicit `null`, `revmesh.*` codes pinned by test |
| RM-003 | P0 | Fidelity gates | 001 | equal-volume wrong-hole fixture rejected; both distance directions measured — done (**unreleased**, roadmap 10.2): `check_rebuild` reports and gates `source_to_rebuilt`/`rebuilt_to_source` separately, negative fixture in `check.rs` tests |
| RM-004 | P0 | Budget and cancellation | 001 | bounded candidates, memory and samples; safe abort before host hard limit — done (**unreleased**, roadmap 10.2): `budget::Budget` caps candidates (`MAX_CANDIDATES`) and is asked `control::cancelled` per candidate, aborting to the mesh fallback with `reason.budget.exhausted`; memory/sample bounds stay the existing `MAX_*` constants |
| RM-005 | P0 | Neutral ModelPlan vertical slice | 002 | existing plate emits equivalent design and names — vertical slice done (**unreleased**, roadmap 10.2): `plan::ModelPlan` (schema `revmesh.plan/1`) maps a recognised plate and emits the identical design and parameter names, proven by test; other recognition kinds and the adapters (RM-006) remain |
| RM-006 | P0 | Host adapters for both plugins | 005 | no host-specific recognition logic; legacy regression passes — plate slice done (**unreleased**, roadmap 10.2): the shared import path routes plates through `plan::ModelPlan`, proven equivalent by test, all golden/plugin tests unchanged; the other recognition kinds follow with their adapters |
| RM-007 | P0 | Capability probes | 006 | pinned WIT and actual rebuild for each supported operation; unsupported explicit — evaluate side done (**unreleased**, roadmap 10.3): the import's sandbox self-check probes all five `evaluate` commands on the staged design and records each in `details.probes` (schema `revmesh.probe/1`, unsupported explicit with the host's answer); the WIT stays pinned via `baseline.json`'s `vendored_wit_sha256` + the solidcraft-version workflow; placement/rollback probes remain (RM-008) |
| RM-008 | P0 | Arbitrary placement | 007 | preserve world pose or refuse; explicit reorientation separately tested — done (**unreleased**, roadmap 10.3): the placement probe (`move.rotate_axis`, staged turned-move design via `evaluate`, measured with `inspect.measure`) records the host's answer explicitly in `details.probes.placement`. The first probe staged a `rotation` field the host ignores; since the design format upgrade to `solidcraft/84` it uses the host's `rotate_axis` + `angle` and SolidCraft 0.60.1 answers supported. Slanted parts still keep pose-or-refuse (mesh kept) until a recogniser writes the turned move, and the `align` option remains the explicit reorientation with its own tests |
| RM-009 | P1 | Surface IR planes/cylinders | 005 | bounded region references, legacy path preserved — done (**unreleased**, roadmap 10.4): `surface::segment` builds `SurfaceIr` with bounded plane/cylinder regions (Kåsa cylinder fit with a sagitta check so box sides are not misread as cylinders), legacy path untouched, proven by tests |
| RM-010 | P1 | Mesh diagnostics | 002 | invalid coordinates, degenerate, duplicate, boundary and non-manifold cases — done (**unreleased**): `mesh::diagnose` returns a `MeshDiagnostics` counting non-finite corners, degenerate and duplicate triangles, boundary and non-manifold edges and disconnected components (vertices compared after `snap_mm`), with one test per case |
| RM-011 | P1 | Alignment hypotheses | 009 | symmetric and rotated fixtures deterministic; no PCA-only assumption |
| RM-012 | P1 | Adaptive noise and healing | 010 | local normal smoothing, raw-data robust fits, thin features preserved |
| RM-013 | P1 | Spatial queries | 004 | benchmark existing index versus Parry BVH in WASM; no blanket complexity claim |
| RM-014 | P1 | Robust surface fitting | 009 | outliers and ill-conditioned patches detected; model selection |
| RM-015 | P1 | Surface adjacency | 009 | oriented boundaries and neighbours, disconnected components explicit |
| RM-016 | P1 | Trimmed intersections | 014,015 | circle, ellipse, line, conic and near-degenerate cases |
| RM-017 | P1 | General cone/sphere/torus | 014 | distinguish existing local blends from general surfaces — done (**unreleased**, 2026-12-07, #228 + #229): the tilted residue is classified as a cylinder of any axis, sphere, cone or torus (`surface::classify_curved`/`fit_torus`) and the refusal reports `reason.combined.curved_surface` with kind and parameters — 15 of the 17 corpus `faces` parts now name their surface. At the pinned design format (no freeform features, no rotation in `move`) this is report-quality only; it does not move the conversion rate, see `research/printables-corpus.md` |
| RM-018 | P1 | Design-intent constraints | 009 | linked dimensions and false-symmetry negative tests |
| RM-019 | P1 | Revolve reconstruction | 007,017 | validated shaft/stepped bore and non-axisymmetric remainder |
| RM-020 | P1 | Candidate selection | 003,018 | bounded alternatives; hard validity gates precede scoring |
| RM-021 | P1 | Graded fallbacks | 003,005 | valid solid or explicit partial/reference result; no overlapping fake solids — first slice done (**unreleased**, roadmap 10.6): a late-stage combined refusal (cuts and later) carries the sharp core; the import writes it as a parametric design with a `revmesh.partial` note and no mesh body (no overlap); 2 graded tests |
| RM-022 | P0 | In-place transaction safety | 003,007 | rollback, undo, dependency and non-selected body tests — **open** (**unreleased**, roadmap 10.1): core tests pin the plan's atomic shape (one delete, dependency-ordered adds, refusals write nothing, participants scoped to the selected body), plugin-test fixtures cover shared-import refusal with unchanged model and sibling preservation, and `cargo xtask check` pins the pinned-host behaviour — a failed write leaves nothing written and the input untouched, and one `edit.undo` after a successful `timeline.delete` restores the deleted feature and its volume — but a failed conversion after the original body's deletion (rollback) and one `edit.undo` after a complete successful conversion remain unexercised; keep open until pinned-host tests cover both |
| RM-023 | P1 | Extend existing Mesh bodies panel | 002,021 | profile, tolerance, reasons, explicit approximate/pose confirmation |
| RM-024 | P0 | Automated parameter rebuild tests | 001,005 | dimension/position relationships survive edits — done (**unreleased**, roadmap 10.2): `cargo xtask check` rebuilds every fixture after bumping each driving parameter by 1 (mm/deg) and fails on any feature error in the eval reply, and now also inspects the edited geometry after the real host rebuild — the rebuilt STL is re-recognised and every plain hole's position and diameter must match the edited design's resolved `hole_<i>_*` values; the native expression tests pin the relationships' expressions (holes/bosses/patterns anchored on the base) |
| RM-025 | P1 | Curated benchmark tracks | 001 | pinned seeds, checksums, model licences and clean/noisy references |
| RM-026 | P2 | Multi-body reconstruction | 015,021 | component count and placement preserved — first slice done (**unreleased**): `mesh::components` splits a mesh into its edge-connected components (union-find over shared quantised vertices, deterministic) and `recognize::classify_components` classifies each part separately, so a compound solid reports per body and the remaining mesh keeps its refusal reason explicit (pinned by test); emitting several bodies in one design stays open |
| RM-027 | P2 | Shell | 007,016 | offset consistency, openings and validated rebuild — first slice done (**unreleased**): new `shell` module, `classify_shell` detects a hollow part from the axis-aligned plane regions (tilted walls excluded) — per axis a side is closed when the outer wall faces out and the next wall faces back into the cavity; a shell needs closed sides on at least two axes, all within tol of one thickness (any disagreeing side refuses), and the opening corners are counted on cavity edges that border a non-cavity region; pinned by closed hollow box, open tube, open tray, solid box, inconsistent thickness, deep-slot block, one-axis H-profile and tilted-wall tests. Detection only: not yet wired into the report or the design; the validated rebuild stays open |
| RM-028 | P2 | Loft | 007,016 | bounded sections, no twist, fidelity and edit tests — first slice done (**unreleased**): new `loft` module, `classify_loft(&facets, tol)` finds a two-section loft along a world axis on the mesh itself — exactly two plane caps facing down and up the axis, one boundary ring each with the same corner count, and every other facet on the ruled side between corresponding section edges (no intermediate section or step); corners correspond by the best-matching cyclic shift, a twisted top section (mean turn > 0.5°) refuses, congruent sections (prism, straight sweep) are no loft; pinned by tapered-block, rectangle-to-square (any start corner), cone-frustum, prism, oblique-prism, twisted and stepped tests. Detection only: not yet wired into the report or the design; multi-section lofts, writing the loft feature and the fidelity/edit tests stay open |
| RM-029 | P2 | Sweep | 007,016 | path/profile continuity and rebuild — first slice done (**unreleased**): new `sweep` module, `classify_sweep(&facets, tol)` finds a profile swept along a straight oblique path on the mesh — the two-section shape of RM-028 (two caps on a world axis, ruled side between corresponding edges) with congruent sections moved by one path vector that is not along the axis; reports the path vector and its length (rise included); a straight extrusion, a scaled (loft) or twisted section and a stepped part are no sweep; pinned by tests, any start corner. Detection only: not yet wired into the report or the design; curved paths, writing the sweep feature and the rebuild stay open |
| RM-030 | P3 | Sheet-metal feasibility | 007 | observed bend geometry only; unknown K-factor remains unknown |
| RM-031 | P3 | External agent contract | 002,005,021 | typed plans, isolated test document, consent and allowlist |
| RM-032 | P3 | MCP prototype | 031 | bounded best-valid-candidate loop; no production auto-commit |

See the [Untessellator spike](untessellator-spike.md) for measurements and acceptance
gates for using external surface-fit evidence in RM-014–016 without changing recognition.

Run existing 8.4 mid-height edge work and safe 8.2 partial recognition in parallel once baseline gates are available. Do not postpone the highest observed corpus blocker behind a broad rewrite. RM-022 and RM-024 start as soon as dependencies allow, before approximate replacement.

## Acceptance specification

### Fidelity and result semantics

For every candidate report actual rebuild validity, two-way area-weighted RMS and P95/P99, maximum sampled deviation (not exact Hausdorff unless proven), directional coverage, components, and volume error only when meaningful for closed oriented solids. Record sampling algorithm, seed, density, units, tessellation error and reference identity. Missing metrics are unknown, not zero. Check local hole/boss dimensions and topology; a volume-only pass never authorises replacement.

Initial experimental profiles (not release guarantees): CAD export 0.02 mm / 99% coverage / 0.5% volume; print 0.10 mm / 98% / 1%; scan 0.30 mm / 95% / 2%. Calibrate against tessellation, scale and noise; retain current strict gates until evidence supports change. Coverage is required in both directions. Set local maximum and topology requirements per fixture; P95 alone cannot hide missing features. STL units must be explicit or reported as assumed.

Result classes: exact parametric solid, approximate parametric solid, partial reconstruction, valid faceted solid, preserved mesh. Partial means separate identified reference remainder unless a topologically valid joined solid is demonstrated. Never silently fill missing scan geometry or replace a mesh with an unverified candidate.

### Host and transaction scenarios

- Given a rotated input, when supported placement is available, rebuilt world coordinates match original; otherwise preserve input unless the user explicitly chooses axis alignment.
- Given host error, timeout, cancellation, stale selection, unresolved dependency or missing evaluation, when converting in place, the original and unrelated bodies survive unchanged.
- Given a valid accepted candidate, commit atomically (or prove equivalent rollback), keep undo and verify references. If the host cannot provide this guarantee, keep the original and offer non-destructive output.
- Given a reconstructed plate, edit base dimensions and bore/pattern parameters; rebuild and assert expected relative positions and dimensions, not just absence of solver errors.

Capability matrix to populate by tests: extrude, pattern, fillet, chamfer, construction plane, rigid transform, revolve, shell, loft, sweep, sheet metal, mesh region selection, evaluate, rollback/undo. Record supported/unsupported/unknown separately for each pinned host and entry point. Read upstream plugins.md at pin and main and vendored WIT before boundary changes. Current Move1 translation is not assumed to rotate.

### Robustness and performance

Use local dihedral/noise evidence, feature-preserving normal estimation and robust raw-vertex fitting (Huber/IRLS, deterministic bounded RANSAC if useful). Voxel sampling is for hypotheses, never the sole validation reference. Align via dominant planes/cylinder axes/area-weighted PCA hypotheses with deterministic tie-breaks. Use scale- and feature-aware tolerance policy for welding, angles, snapping and stitching; reject self-intersecting or collapsed loops. Analytic intersections need trimmed support, not just infinite surfaces.

Measure native and actual WASM peak memory, fuel if exposed, wall-clock, allocations and host calls. Existing requested 128 MiB / 120 s / 10^11 fuel are hard limits, not performance targets; verify against current manifests and host. Preserve reserve for runtime and serialisation, avoid duplicating original mesh, bound all candidate searches. Benchmark Parry BVH against existing code before adding it; defer extra CSG engines unless a measured gap requires them. Spatial search is not universally logarithmic. Use same host, fixtures and hardware for rebuild comparisons; upstream issue #3992 is historical evidence, not a current speed guarantee.

### Benchmark tracks

PR: existing tests, curated positive/negative fixtures, seeded transforms and noise (0/0.05/0.2 mm, three seeds as smoke test), parser failures, deterministic ordering, host contract and both plugin paths; retain existing 80% workspace coverage gate. Nightly proposal: expanded seeds, outliers, occlusion, density and tessellation variation, real-file corpus and licensed subsets of ABC, Fusion 360 Gallery, MCB and Thingi10K. Record per-case results including failures; no aggregate-only gate. Synthetic scans compare with clean ground truth and noisy observations separately. Measure precision/recall only where labelled ground truth exists.

### Definition of done

Each implementation PR references stable roadmap IDs and relevant RM IDs; records baseline/delta, positive and negative tests, relevant metamorphic and actual host rebuild tests, parameter edit checks, resource impact, licence/provenance, and updates EN/DE roadmap and README. Use existing cargo xtask check, plugin-test, test, clippy, coverage and deny gates. No hand edits to goldens or release-please files. New thresholds require evidence. Unavailable tests must be reported, not assumed passed.

## External research and licence boundaries

[mesh2cad](https://github.com/emirmrkaljevic/mesh2cad): MIT port with notices; pin source revision. [Unmesh](https://github.com/bit-spirit/unmesh): concept only under AGPL concerns. [Detessellate](https://github.com/DesignWeaver3D/Detessellate): verify licence before code reuse. [Parry](https://docs.rs/parry3d-f64/): benchmark and verify dependency licences. [SolidCraft](https://github.com/tangency-labs/solidcraft) and [kernel issue](https://github.com/tangency-labs/solidcraft/issues/3992): capability and historical performance context. [ABC](https://deep-geometry.github.io/abc-dataset/), [Fusion 360 Gallery](https://github.com/AutodeskAILab/Fusion360GalleryDataset), [Thingi10K](https://ten-thousand-models.appspot.com/): verify per-model rights, attribution, checksums and redistribution before use. Research models and weights need separate licence review. No external scan transfer without explicit consent. AI training and freeform generality are not release prerequisites.

## Release policy

Foundation, robustness, parametric and hybrid milestones are outcome-based, not promises of version numbers. Release-please determines tags. A stable release requires documented support envelope, repeatable quality and safe failure, not every possible surface type.
