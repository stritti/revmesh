# External research analysis, checked against revmesh's measurements (2026-12-17)

Stephan passed on an external research analysis ("Forschungsanalyse: revmesh — neue Algorithmen
und Konzepte zur Verbesserung der Mesh-to-CAD-Konvertierungsrate", 2026-12-17). It proposes seven
research directions and a priority order (P0: feature suppression, residual-driven reconstruction,
global primitive optimisation). This note records what of it is new for revmesh, what is already
planned or measured, and what changes in the roadmap. The goal it is checked against is Stephan's
(2026-12-17): the highest possible conversion rate on real models — parts that convert *and*
rebuild in the pinned SolidCraft — with general mechanisms only, no per-part rules.

State on main `b188517` (SolidCraft 0.67.0, `corpus/results.json`): 22 of 108 corpus parts
convert and rebuild (typical 8/45, held-out 4/50 plus 1 partial, Prusa 2/6, checked
7/7). Furthest-stage blockers of the 86 others (typical + held-out + Prusa): `faces.curved_surface`
27, `cuts.inside` 25 (+1 `too_many_inside`), silhouettes 14 (too many edges 7, self-touching 5,
not one 2), `edge_bands` 8 (+1 `top_edge_unsupported`), `holes_and_arcs.curved` 3, `faces.tilted`
2 and single cases. Every recognised part rebuilds; the corpus has no scan data and no part stops
at a mesh defect.

## Verdict per direction

| # | Direction (analysis priority) | Already in revmesh | What was measured | New for revmesh | Roadmap result |
|---|---|---|---|---|---|
| 2.1 | Global multi-primitive fitting (P0) | 11.6 / RM-037: multi-model fitting with a global energy (PEARL, Progressive-X — same authors as Graph-Cut RANSAC); 11.7 / RM-038: GlobFit refit under relations | Loosening the curved-wall fit 2–3× flipped 0 parts (2026-12-11); the faces gate's curved residue is a median 0.6 % of the surface ([curved residue](curved-residue-2026-12.md)); every recognised part rebuilds, so inconsistent face intersections are not a measured failure | The joint least-squares refit of *adjacent* recognised regions (shared edges, common axes) as one step — a refinement of RM-037/038, not a new direction | No new item; GC-RANSAC and Wekel & Hellwich added to 11.6's sources. **Not P0**: no measured blocker it removes |
| 2.2 | Feature suppression, FR-CSG (P0) | 11.4 / RM-034: blends suppressed to a sharp core and written back as fillets/chamfers (Zhu & Menq) — exactly this for blends, steps 1–3 and pinched notches merged | Blend suppression flips 0 corpus parts — the blocked parts stop before the blend step (`cuts.inside`, curved residue); blind SolidCraft-built parts 35 → 43 of 50 | FR-CSG also removes *other* small features and subdivides the model before primitive fitting. It works on B-rep CAD input (its abstract: "reconstructing CSG trees from CAD models"), not on meshes. Removing holes and pockets first is what 11.3 does from the other side (hull minus removal volumes) | Noted in RM-034 as the general form; **not P0**: the measured lever is 11.3, which runs first |
| 2.3 | Residual-driven reconstruction, PS-CAD (P0) | 11.3 / RM-033 is a one-step residual: hull of the extruded silhouettes minus removal volumes, each piece read as cut, slabs, cells or a spherical cut; RM-020 / RM-039 candidate selection; #313 measured core + residue as mesh (no lever) | `cuts.inside` stops 25 parts — the residual pieces that no piece reader explains | **Yes, partly**: (a) a piece in the residual is offered to *every* reader that already exists (lathe, ring blends, plate/prism, kinematic classes), not only the cut readers; (b) iteration — after a piece is taken, the residual is recomputed and the next piece chosen by how much residual volume it removes; (c) candidates checked on the full model, not locally. PS-CAD itself is a learned network (point clouds, DeepCAD); only the control loop is portable | New **11.9 / RM-041 (P1)**, as 11.3's continuation: first measure how many failing pieces an existing reader would take, then build the loop |
| 2.4 | Constraint graph, regularity (P1) | 11.7 / RM-038 (GlobFit, constrained fitting, beautification, symmetry, regularity), RM-018, 8.1 expressions, RM-024 parameter-edit rebuild gate | — | Mu et al. 2024 (regularity by registering similar surfaces) as an extra method | Unchanged; source added to RM-038. Editability, not rate: stays behind the rate items |
| 2.5 | Persistent homology (P2) | RM-010 `mesh::diagnose` (boundary, non-manifold, components) | No corpus part stops at a mesh defect; no scan corpus | A topological pre-check that tells a defect hole from a design opening across scales | New **RM-043 (P2)**, triggered only by a scan corpus; nothing built before that |
| 2.6 | Uncertainty model (P1 for scans) | Backlog decision: validity, fidelity, editability and confidence kept apart, confidence as evidence not probability; 9.5 staged fallback with surface share; #313 proposed a surface-share metric next to the rate | #313: median 49 % surface coverage of hybrid cores | "Observation coverage" (share of a reconstruction backed by input data) matters for scans only; the surface share recognised parametrically is useful now — it shows progress on parts that do not flip yet | New **11.10 / RM-042 (P1)**: report the parametric surface share per part and in the corpus comment; coverage/confidence for scans stays with RM-043's trigger |
| 2.7 | Direct sketch-primitive optimisation, Point2Primitive (P1) | 11.2 / RM-036 line/arc segmentation (parked behind 11.3); roadmap 5 arcs/ellipses/splines; the lathe's profile refit (lines square to the axes, rounds tangent) | `too_many_edges` loops are real jagged geometry; thinning removes ~5 % of edges; with every silhouette limit lifted none of the 14 silhouette parts converts (2026-12-17) | Fitting a closed contour as lines and arcs with tangency and closure jointly, instead of segment by segment. Point2Primitive is a transformer; only the representation is portable | Noted in RM-036; **no rate lever measured**, stays parked behind 11.3 |
| — | Differentiable CSG (P2) | RM-039 bounded Boolean search (no solver in the sandbox) | — | Fuzzy-logic Boolean operator (Liu et al. 2024) for gradient-based parameter refinement of a CSG tree | New **RM-044 (P2)**, research only; no gradient optimiser in the sandbox without a measured need |
| — | Transformer primitive prediction (P2) | RM-031/032, 10.8: learned methods only as optional external proposers | — | — | Unchanged |

## What changes in the priority order

Nothing in the rate order. The analysis ranks feature suppression and global optimisation P0;
revmesh's own measurements do not support that for the current corpus: blend suppression is built
and flips 0 parts because the parts stop earlier, and no recognised part fails on inconsistent
face intersections. The measured top blockers remain `curved_surface` (27, mostly small residue,
see [curved residue](curved-residue-2026-12.md)) and `cuts.inside` (25), so 11.3 stays first.

Two additions:

1. **11.9 / RM-041 residual-driven piece dispatch (P1)** directly after 11.3's current steps,
   because it is 11.3 generalised: the pieces `cuts.inside` leaves are the residual. Step 1 is a
   measurement only (which existing reader, if any, takes each failing piece when offered it
   alone); the loop is built only if that count is large enough to flip parts.
2. **11.10 / RM-042 surface share and ablation (P1)**, cheap and a prerequisite for judging every
   other item: the share of the surface recognised parametrically per part, next to the rate,
   and the ablation plan below.

## Ablation plan

Every new mechanism is judged by what it adds alone. For mechanism *M* (blend suppression,
ring blends, lathe, volume decomposition steps, piece dispatch, …):

- **Switch.** Each mechanism gets an off switch in the measurement tools only
  (`recognition_rate` / `curved_residue` examples), never in the plugin's options. The plugin
  always runs everything.
- **Runs.** On main: all on; each *M* off alone (leave-one-out); for new work also *M* alone on
  top of main. Sets: typical, held-out, Prusa, checked (`scripts/corpus.py results`), and the
  blind SolidCraft-built generators (random boxes with rounds and holes, random lathes;
  `scripts/blind-parts.py`) with one fresh seed per experiment, recorded with the results and
  reused for every configuration of that experiment, so all configurations are compared on the
  same parts (`scripts/ablation.py`).
- **Per run:** converted and rebuilt parts (the rate), stage reached and blocker per part,
  parametric surface share (RM-042), volume error and both surface distances (`check_rebuild`),
  parameter-edit rebuilds (RM-024) on the parts that convert, time and peak memory per part
  (the plugin has 128 MiB and 120 s).
- **Surface share** (Stephan, 2026-12-17): per part, and over each corpus set both as the mean
  of the per-part shares and area-weighted, so a few large parts cannot dominate the total. A
  higher share counts only if geometric fidelity (volume error, both surface distances) holds.
- **Decision rule.** A mechanism counts when switching it off loses parts or stages on the
  held-out set or the blind generators; one that only costs time is dropped or simplified. Results
  go into the PR and `corpus/results.json` as today, with the revision.

Full / partial conversion, geometric fidelity, feature accuracy, editability and runtime — the
analysis's metric list — map onto existing gates except the surface share; feature accuracy
(correct holes, pockets, radii) is checked by the rebuild gate and the generators' known designs.

## Sources (links checked 2026-12-17)

| Source | Venue | Link | Used for |
|---|---|---|---|
| Barath, Matas: Graph-Cut RANSAC | CVPR 2018; extended as "Graph-Cut RANSAC: local optimization on spatially coherent structures", IEEE TPAMI 2021 | [arXiv](https://arxiv.org/abs/1706.00984), [DOI](https://doi.org/10.1109/TPAMI.2021.3071812) | 11.6 |
| Wekel, Hellwich: Semantic segmentation and model fitting for triangulated surfaces using random jumps and graph cuts | VISAPP 2015 | [DOI](https://doi.org/10.5220/0005265102410250) | 11.6 |
| Chen, Shen, Zhao, Jia, Yan, Wang: FR-CSG — fast and reliable modeling for constructive solid geometry | IEEE TVCG 2025 | [DOI](https://doi.org/10.1109/TVCG.2024.3481278) | 11.4 (B-rep input) |
| Yang, Jiang, Pan, Wonka: PS-CAD — local geometry guidance via prompting and selection for CAD reconstruction | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.15188) | 11.9 |
| Mu, Liu, Duan, Tan: Structural regularity detection and enhancement for surface mesh reconstruction in reverse engineering | Computer-Aided Design 2024 | [DOI](https://doi.org/10.1016/j.cad.2024.103780) | 11.7 |
| Chen, Lin: Robust model reconstruction based on the topological understanding of point clouds using persistent homology | arXiv 2025 (the journal version the analysis names was not found) | [arXiv](https://arxiv.org/abs/2508.00251) | RM-043 |
| Noeckel, Jones, Schulz, Curless: View2CAD — reconstructing view-centric CAD models from single RGB-D scans | arXiv 2025 | [arXiv](https://arxiv.org/abs/2504.04000) | RM-042/043 (scans) |
| Ma et al.: Point2Primitive — CAD reconstruction from point cloud by direct primitive prediction | arXiv 2025 | [arXiv](https://arxiv.org/abs/2505.02043) | 11.2 |
| Zhao: A novel computational paradigm for reconstructing solid CAD features from a segmented manifold triangular mesh | Applied Sciences 14(14):6183, 2024 | [DOI](https://doi.org/10.3390/app14146183) | 10.7 / 11.5 (extrude, revolve, sweep, loft as generalised sweeps) |
| Ali, Khan, Stricker: BRep boundary and junction detection for CAD reverse engineering | arXiv 2024 | [arXiv](https://arxiv.org/abs/2409.14087) | learned, external only |
| Liu, Agrawala, Yuksel, Omernick: A unified differentiable Boolean operator with fuzzy logic | SIGGRAPH 2024 | [arXiv](https://arxiv.org/abs/2407.10954) | RM-044 |
| Lévy: Exact predicates, exact constructions and combinatorics for mesh CSG | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.12949) | robust 3D Booleans in measurement tools |
| Zhang, Zhao, Shen, Wang et al.: Interactive reverse engineering of CAD models | Computer Aided Geometric Design 2024 | [DOI](https://doi.org/10.1016/j.cagd.2024.102339) | 8.7 / convert sub-selection |

Not verified and left out: the analysis's claims about effort and benefit are its own estimates,
and PS-CAD's reported gains (about 10 % geometry error, 15 % structural error on DeepCAD) are
improvements over a learned baseline, not conversion rates.
