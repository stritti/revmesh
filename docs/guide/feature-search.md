# Geometry-guided feature search

Research plan after [v0.13.0](/guide/roadmap), 2026-12-20. Roadmap 12 / RM-045–052.
This is a second path behind the recognisers. Since v0.14.0 the import tries its first slice, the
bounded search, after every recogniser has refused a part; so far that recognises no further part of the
corpus. The other slices are measured outside the plugin only.

## Why change the approach?

The release baseline on SolidCraft 0.68.0 contains 108 parts:

| Set | Full | Partial | Mesh |
|---|---:|---:|---:|
| Checked Printables | 7 | 0 | 0 |
| Typical Printables | 8 | 0 | 37 |
| Historical holdout | 4 | 1 | 45 |
| Prusa MK3S | 2 | 0 | 4 |
| Total | 21 | 1 | 86 |

Source: [v0.13.0 baseline](https://github.com/stritti/revmesh/blob/v0.13.0/baseline.json).
A recognised plan for the socket organizer fails the actual host rebuild and counts as mesh.
Of the other 85 refusals, 27 stop at curved surfaces, 27 at inside cuts (including the inside-piece
limit), 14 at silhouettes and eight at edge-band checks (including an unsupported top edge).
The [piece-dispatch experiment](https://github.com/stritti/revmesh/blob/v0.13.0/research/piece-dispatch-2026-12.md)
accepts just two of 70 unexplained removal pieces and converts no extra part: 47 pieces cannot
be closed by that approach. Relaxing fit gates or adding another whole-part rule is not the next
priority. Existing fast paths and local recognisers remain valuable.

The weighted occupancy and signed residual scorer (RM-045) is implemented natively
(`revmesh_core::occupancy`, measurement only, not a plugin feature): deterministic
known/unknown target and candidate masks by parity ray casts, weighted IoU and the two signed
residual errors that cannot cancel, adversarial thin-wall and equal-volume/wrong-hole fixtures,
and a bounded budget (≤ 2 M cells per field, ≤ 256 per axis; ~0.2 s per full field, measured
natively on a 528-triangle plate with `cargo run --release -p revmesh-core --example
occupancy-budget`). The WASM budget is re-measured when the search (RM-047) uses it.

## 1. Search for features, not a single part class (RM-045–047)

![Proposed pipeline: input mesh, target representation, feature proposals, score, validate, repeat, result](/feature-search/pipeline.svg)

Keep mesh and its pose as the reference. Diagnose topology first. For closed oriented input,
use a spatially indexed parity or [winding-number](https://www.dgp.toronto.edu/projects/fast-winding-numbers/)
query on a shared sample domain. Open, non-manifold or uncertain regions carry an unknown label,
not invented material. Use a seed from an existing recogniser, direct section, surface or simple
enclosing volume. It need not explain the complete part.

Compare target occupancy T and candidate occupancy C at the same sample locations i. A sample's
weight wᵢ represents its domain volume; exclude unknown samples from the score and report their
share. Define missing material M⁺ = T ∖ C and excess material M⁻ = C ∖ T.

![Cross-section diagram: target, candidate, missing material and excess material](/feature-search/residual.svg)

The weighted intersection over union and signed residual errors are:

- IoU(T,C) = Σ wᵢ · [Tᵢ ∧ Cᵢ] / Σ wᵢ · [Tᵢ ∨ Cᵢ]
- E₊ = Σ wᵢ · [Tᵢ ∧ ¬Cᵢ] / Σ wᵢ · [Tᵢ]
- E₋ = Σ wᵢ · [Cᵢ ∧ ¬Tᵢ] / Σ wᵢ · [Tᵢ]

Brackets mean 1 if true, zero otherwise; a zero denominator gives unknown, not a perfect score.
The two errors cannot cancel as they can in a signed volume difference. Cluster significant
residuals, find local surface and section support, and propose additions, cuts, replacements or
parameter corrections. There is no need to construct a closed mesh for each residual. The
occupancy score ranks hypotheses, not acceptance. Align samples to boundaries, refine around
thin walls and small holes, refit on original facets, test at independent sample locations and
check topology. A fixed grid alone is insufficient.

Candidate geometry: lines/arcs, extrusions, holes, drafted cuts, bosses, revolve, blends and
shell where the host supports them. Each proposal is a typed ModelPlan operation with evidence,
local frame, dependencies, bounds, parameters and predicted score. Reuse readers and writers.
Greedy search first: generate a bounded set, reject geometrically impossible or unsupported steps,
prefer reduced local error without increasing other errors, then shortlist for staged rebuild.
Recompute residuals after each accepted step. Preserve the best **validated** result, not the last
or best raster-scoring candidate. Backtrack or stop on no progress, cancellation or budget.

The first bounded greedy loop is implemented natively (`revmesh_core::search`, RM-047):
every stable section track becomes a typed extrusion proposal (profile with
outline and holes, interval event to event, per-level check as evidence), rejected when its
profile does not repeat (`IoU` < 0.95 somewhere) or its solid would overlap a taken one
(coincident surfaces cancel by parity — double material is not progress), and the accepted
assembly is scored against the mesh by the occupancy scorer. The result carries proposals and
measured scores. The staged host rebuild is wired (RM-047): where every fast path refuses and
the search's accepted assembly covers the mesh within the whole-model gates (weighted IoU ≥
0.99, neither missing nor excess material beyond 1%), the import writes the assembly as one
parametric history — a dimensioned sketch of the outline and its holes per proposal, an
extrusion over its interval, the first a new body, each further one joining it — and the
design flows through the same staged self-check as any recognised design, whose host rebuild
is what verifies the outcome; a failed check falls back to the mesh like any other. The
acceptance policy (`search::accepted_assembly`) is shared with the classification, so a
search-only part counts as the search's — the corpus measures its rebuild, edits and runtime
like any recognised part; it runs only on a topologically sound mesh (an open mesh's unknown
regions are the scorer's excluded unknowns — an assembly over one would discard geometry no
gate sees), the proposals' exact volume must match the mesh (`check::volume_matches` — the
sampled gates alone would miss thin residual material between the grid's centres, an island
thinner than the spacing inside a proposal's hole), it is charged to the import's budget, and
the cancellation is polled at the search's own bounded intervals (per axis, per track, per
sampled solid). Each axis's scan carries a cumulative point budget
(`sections::MAX_SCAN_POINTS`): a dense mesh's sections can outweigh the plugin's 128 MiB
sandbox once the mesh itself is near the triangle ceiling, so a scan over budget refuses —
the axis contributes no candidates and the part keeps its mesh fallback, never a trap. The
fast-path comparison and the WASM budget are measured (2026-12-28,
[search vs fast paths](https://github.com/stritti/revmesh/blob/main/research/search-fastpath-2026-12.md)):
with a measurement-only `search` off-switch, no corpus, sealed-holdout or fresh blind part flips
either way (0 parts classify as the search's), the refusals cost +28–70 % recognition time, and
the sandbox budget holds to about 25 000 triangles (273.6 s, 128 MiB). An over-budget scan
refuses cleanly; whether a scan *below* the point budget but over the host deadline refuses
before the sandbox terminates it remains unverified (`Budget` polls only the cancellation,
not elapsed time or fuel).

The ablation (RM-050) is implemented natively (`revmesh_core::beam`, measurement only): a
bounded beam keeps the best `width` partial assemblies per step, ranked by their measured
occupancy `IoU` — at width one it is exactly the greedy search, so it is deterministic in
ordering, tie-break and budget, with no regression: the greedy stays the default. `compare`
reports the beam's marginal `IoU` over the greedy on the same mesh, both run times, and the
beam's measured cost (occupancy fields sampled, unions taken, field bytes alive at once). On
an adversarial L-with-loose-solid part the beam's skipped-L branch explains what the greedy's
bounding-box refusal leaves residual; on a plain box the marginal benefit is zero. Use
deterministic ordering, caps and the existing Budget; do not make a host call per sample or per
speculative proposal. A bit mask for 131,072 binary samples takes 16 KiB; 256 masks take 4 MiB before unknown
masks, weights, geometry, runtime and serialization. Measure actual memory, time and host calls
on native and WASM; preserve reserve for safe fallback.

## 2. Adaptive direct sections (RM-046, RM-049, RM-052)

![Cross-section tracks: samples between geometric events, stable profiles and an opening with paired walls](/feature-search/sections.svg)

The adaptive direct sections (RM-046) are implemented natively
(`revmesh_core::sections`, measurement only): planes in the world-axis frames, cut at the
event levels (the vertices' distinct coordinates along the axis) and one midpoint between each
two — bounded to 512 levels; loops stitched exactly from the original triangle intersections
(an open boundary leaves the level unknown, never a guessed loop); lines and arcs fitted
analytically per loop (a corner turns ≥ 40°, a tessellated circle is one arc); stable intervals
tracked by profile signature; and a track's representative profile checked against every level
by planar Boolean — an `IoU` without a raster. A 0.2 mm gap between two slabs is two loops
here and invisible to the occupancy scorer's 0.5 mm cells. Frames beyond the world axes
(dominant planes, cylinder axes) remain roadmap 12.8 work.

Intersect the original triangles with planes in plausible frames (world axes, dominant planes,
cylinder axes). Use levels where geometry changes and samples between them. Stitch in-plane
loops, classify holes, fit lines/arcs to original intersections and track contours across levels.
Handle vertex/edge degeneracies, ambiguous loops and contour splits explicitly. Similar
profiles suggest extrusion; smooth profile change suggests loft, rigid translation suggests sweep,
concentric profiles suggest revolve, paired inside/outside walls suggest shell. Do not equate
similar pixels with an editable feature. For shell, estimate wall thickness, openings and base
depth from coherent opposing surfaces; verify the native shell or equivalent editable plan.

Revolve is measured natively (`revmesh_core::revolve`, RM-052, measurement only): along every
world axis, each contiguous run of levels whose sections are one circle — or one circle around
a coaxial bore circle — becomes a typed hypothesis. The radius profile is piecewise-linear
between events, anchored by the radius clusters of the mesh's own vertices at each event (a
cap's rim, a step's two rims) and verified against every sampled level; the passing line with
the least slope decides a step's side. The native rebuild (`synth::revolve`, with a bit-exact
seam) is scored against the mesh by the occupancy scorer — evidence, never acceptance, and
`unchecked` without a staged host rebuild. Writing the revolve feature, curved-path sweeps and
multi-section lofts stay open in RM-052.

Shell and thin walls are measured natively now (`revmesh_core::shell`, RM-049, measurement
only): `shell_hypotheses` re-reads the part event-aware from the adaptive sections — every
stable track whose single cavity is its outline's constant-offset inset (edge-interior samples
whose perpendicular foot falls inside an opposing edge, within a tolerance; corner-adjacent
samples sit diagonally in a true inset and are skipped) becomes a typed hypothesis: the
measured thickness, which ends are open (the cavity reaching the material's end there), and the
equivalent editable plan — one floor plate per closed end plus the ring, each piece a typed
extrusion proposal gated on its own per-level profile check and scored against the mesh by the
occupancy scorer — each bounded to its own contiguous material region (two separated tubes are
two shells, never one interval spanning the gap) and matched by geometric loop identity, not
area (a 996×996 cavity in a 1000×1000 outline is the outline, never the cavity). The plan is
evidence, never acceptance: without a staged host rebuild the
outcome contract counts it `unchecked`. Walls below a caller's floor are stated by
`thin_walls` as negative evidence instead of a hypothesis; an uneven cavity or an island inside
the cavity refuses the hypothesis — the residual, not a shell. The axis-aligned plane-region
detector (RM-027) stays as the surface-IR layer; the hypothesis layer also measures offset
pairs the plane detector cannot see (a round-cornered octagon shell, for instance). The wall
and base edits on a rebuilt host design and the plugin wiring remain open in RM-049.

### Exploratory result on real parts

[Reproducible script, pinned inputs and raw output](https://github.com/stritti/revmesh/tree/main/research/section-probe)
(2026-12-20): seven SHA-256-checked meshes from the historical holdout; a 256 × 256 raster at
128 planes per world axis. Alternate planes are fit/validation. Split the fit planes into
consecutive intervals with observed medoid profiles, then measure IoU on interleaved planes.
Best axis per profile count was selected using validation scores.

| Real model | 1 profile IoU | 4 profiles | 8 profiles |
|---|---:|---:|---:|
| Daily pill box | 75.82% | 94.38% | 97.00% |
| Meta Quest lens cover | 64.35% | 93.61% | 96.90% |
| Kitchen foil tray holder | 70.39% | 91.30% | 98.70% |
| Desk organizer | 61.48% | 80.93% | 94.94% |
| Prusa MINI LCD back cover | 75.33% | 84.80% | 92.12% |
| Gridfinity box lite | 71.17% | 64.02% | 63.61% |
| Eibos dryer plug (control) | 54.38% | 97.71% | 98.18% |

This is evidence of potential decompositions, not reconstructed CAD or a conversion-rate gain.
The original raster volume on the best eight-profile axis differs from signed mesh volume by
+6.32% for the desk organizer and −23.97% for Gridfinity; thin walls are particularly vulnerable
to aliasing and orientation. Neither more profiles nor a higher IoU guarantees better topology,
fidelity or editability. Direct analytic sections, adaptive sampling and independent geometric
checks are the next test. No host rebuild or parameter edits were performed in this probe.

## 3. What counts as success? (RM-048)

Full CAD remains the goal; a useful verified partial reconstruction is also valuable.
The outcome classes are the contract `revmesh.outcome/2` (`crates/revmesh-core/src/outcome.rs`,
roadmap 12.4): one classification of what an import produced, with the evidence it was decided
on, in the report's `details` and the corpus accounting alike. A class is only asserted when its
required evidence was measured; anything unverified is `unchecked`, never a weaker success:

| Result | Required evidence | Counting |
|---|---|---|
| Full parametric | Actual host rebuild, existing two-way surface and 1% volume gates, topology and representative feature edits | Full |
| Complete hybrid | Same whole-model gates, valid mesh-backed remainder, editable supported features, explicit non-parametric regions and edit limits | Partial |
| Local/reference partial | Host-rebuilt local features, independent local fidelity and edit tests, untouched source as identified reference; no duplicated material in the resulting solid | Partial, separate subtype |
| Opt-in approximation | Explicit missing geometry, deviation and user choice; no implicit equivalence to original | Separate, not verified success by default |
| Mesh / failed / unchecked | Source retained (or explicitly marked unverified under current import policy); no destructive replacement | Not verified success |

For a local/reference result the original mesh may remain a separate reference, not a second
overlapping manufacturing body. A mesh-backed Boolean is accepted only if it actually rebuilds
and passes the whole-part gates. Do not silently fill gaps or present a simplified core as a
complete model. The current plug-based hybrid and optional approximate core are different paths;
see [Recognition](/guide/recognition#partly-recognised-parts).

Measure area share S = A(editable, supported source surface) / A(all source surface), using
area-weighted source samples with tolerance and reverse local checks. Exclude mesh-backed
cuts, invented surfaces and reference copies from the numerator. The denominator stays the whole
source; report unknown surface separately. Report mean per part and area-weighted share alongside
full and partial counts, local feature edits, bidirectional deviations, topology, run time, peak heap
and fallback reasons. A bigger S never excuses a fidelity failure. The existing surface/core-share
measurement is a foundation, not proof of editability.

## 4. Experimental comparisons (RM-051, RM-052)

The comparison protocol is in place ([research/external-references.md](https://github.com/stritti/revmesh/blob/main/research/external-references.md)):
the identical fixture track (`cargo xtask fixtures` — twelve parts of generated CAD with known
dimensions and one edit task each, rotated and tessellated variants, thin-wall negatives;
manifest `research/reference-fixtures.json`, generated, CI-checked) and the measured run
(`scripts/reference-bench.py` — wall time, exit status and the output's volume against the
ground truth per fixture, negatives counted apart; schema `revmesh.reference-results/1`).
The tools stay external and pinned per run; nothing is vendored.

| Approach | What to test | Boundary |
|---|---|---|
| [CADFit paper](https://proceedings.mlr.press/v306/nehme26a.html) / [code](https://github.com/ghadinehme/CADFit) | Iterative geometry-scored fitting of CAD programs; compare proposal/search ideas | External research; repo CC BY-NC-4.0, patent notice; no code port without clearance |
| [StepCAD paper](https://arxiv.org/abs/2610.03799) / [code](https://github.com/ghadinehme/StepCAD) | Geometry-guided sequential learned proposals vs deterministic search | External only, review code and weights separately |
| [MeshToFeatures](https://github.com/MasoudMiM/MeshToFeatures) / [paper](https://doi.org/10.3390/app14146183) | Feature and section extraction as a reference | LGPL-2.1-or-later code; check integration obligations |
| [Reeb graphs and cylinder maps](https://vgl.csa.iisc.ac.in/pdf/pub/ReebGraphsCylinderMapsSOCG2010.pdf) | Global contour connectivity and split/merge topology | Algorithm inspiration, not a ready CAD writer |
| [ARCADE](https://huggingface.co/datasets/DeCoDELab/ARCADE) | Program-reconstruction evaluation track | Verify data and model rights before downloading/redistributing |

Keep the existing corpus and ablations, use generated CAD with known dimensions, rotated/re-tessellated
and thin-wall negatives, and create a fresh sealed holdout: `corpus/sealed-holdout.json`, picked
blind from six new searches and reported only in aggregate (`python3 scripts/corpus.py sealed`,
the CI corpus job measures it every run). The seven inspected holdout parts
are no longer blind; keep them for regression, not unbiased claims of generalization. Compare
with the same host, geometry thresholds and edit tasks. AI, external solvers and training are not
requirements for the Rust/WASM plugin. The [roadmap](/guide/roadmap) is the priority source;
the [backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
defines implementation gates.
