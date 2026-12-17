# General conversion concepts

A literature survey (2026-12-11) of the classical geometry algorithms that can make revmesh's
recognition **general** — working on as many real parts as possible instead of one more rule per
corpus part. It adds to the sources already on [Comparable tools](/guide/comparison#research-and-literature)
(Efficient RANSAC, Sunil & Pande, Point2Cyl, ComplexGen, the neural fitters and the datasets) and
turns them into roadmap [item 11](/guide/roadmap) and backlog packages RM-033 to RM-040.

Nothing here is implemented or measured yet. Every concept is a hypothesis about where the rate can
move; it is accepted only when the counts on the **held-out set** (`corpus/printables-holdout.json`,
whose parts are never inspected while tuning) move, not just the typical set's.

## Where recognition stands

In v0.11.0 (main `6dd3a4e`, 2026-12-15) the typical Printables set converts 7 of 45 parts and the held-out set 3 of 50 (plus 1 partly). On
the held-out set the combined recogniser stops at (furthest stage, [corpus notes](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md)):

| Blocker | Held-out parts | What it means |
|---|---|---|
| `faces.curved_surface` | 15 | a curved region is left after the edge bands — big rounds, spheres, tori, revolved or organic surfaces |
| `cuts.inside` | 11 | a face lies inside the outlines' intersection — a pocket, a step or a rib that the intersection of extrusions cannot explain |
| `silhouettes.too_many_edges` | 5 | the union of the projected triangles has more than 4,096 open edges (`combined/silhouette.rs`), mostly finely tessellated curves |
| `edge_bands.edge_band` | 4 | a round or chamfer band along an edge that the edge-band check cannot read |
| `silhouettes.silhouette_self_touching` | 3 | the projected outline touches itself |
| `faces.tilted` | 3 | a slanted plane |

The recognisers today are a pipeline of specialised readers (plate, prism, stack, combined), each
exact-or-nothing. Each reader explains one family well; a part that mixes families, or carries one
feature none of them knows, falls through all of them. The concepts below replace "one more reader"
with mechanisms that **decompose** any part into pieces the existing readers already handle.

## What SolidCraft can express

The earlier ceiling ("no freeform surfaces, no draft and no rotation in the pinned format",
[corpus notes](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md)) is
partly outdated:

- Since the design format upgrade to `solidcraft/84` (PR #251) an extrude has `extent.taper`
  (draft) and a `move` can turn a body (`rotate_axis` + `angle`); the placement probe measures a
  real turn on SolidCraft 0.62.0.
- SolidCraft 0.62.0's document model (`crates/doc/src/document.rs` at tag `v0.62.0`) also has
  `Revolve`, `Loft`, `Sweep`, `Shell`, `Draft`, `Mirror`, `Sphere`, `Torus`, `Cone`, `Dome`, `Rib`,
  `ConstructionPlane` and sketches on custom, offset or placed planes. revmesh writes none of these
  yet except cone, and each needs a capability probe before it is used (RM-007, new RM-040).
- What is still missing is a **freeform surface** feature built from points (a NURBS patch), so
  organic blends — the large hand-shaped rounds of clips and spool holders — stay a mesh or a
  partial cut whatever the recogniser does.

So the vocabulary is no longer the hard limit for rounds, spheres, tori, revolved parts, drafts or
slanted parts. The limit is recognising them generally.

## The concepts

### A. Explain a part by subtraction: volume decomposition

**Idea.** Instead of requiring the part to be an intersection of extrusions, take the simplest
enclosing shape the recognisers understand (the intersection of extruded silhouettes, which
revmesh already computes, or the convex hull) and recognise the **difference** — the material
removed — as a set of cuts. Each removal volume is itself recognised recursively with the same
readers. This is the classical *alternating sum of volumes* (ASV, Woo 1982; Tang & Woo 1991; with partitioning, Kim 1992) and *cell-based
volume decomposition* (Sakurai 1995; Woo 2003): split the bounding volume by the planes (and, for
curved parts, the quadrics) of the part's own faces into cells, classify each cell in or out by a
point test, and merge out-cells into maximal removal volumes, each with an access direction.

**Why general.** A pocket, a step, a slot from the side, a rib's gap and a nut trap are all "a cell
group outside the part but inside its hull". No per-feature rule is needed: a removal volume that is
a prism along an axis is a `cut` extrusion; one that is not is split further or stays a partial cut.

**revmesh.** Directly attacks `cuts.inside` (10 held-out parts) and `cuts.too_many_inside`. For
axis-aligned plane faces the cell arrangement is exact and cheap (a grid of the distinct face levels
per axis, as the plate's face levels already are); cylinders add circular cells. Uses the surface IR
(RM-009) for the face planes. Result is a `ModelPlan` of one base extrusion plus ordered cuts —
which the existing writers already emit.

**Limits.** The number of cells grows with the product of face levels; bound it (RM-004 budget) and
fall back. Removal volumes that are not prisms (drafted walls) need the taper of item C or stay
partial.

### B. Remove the blends first, then recognise the sharp core

**Idea.** Fillets and rounds are what make most printed parts "curved". Blend recognition and
suppression (Zhu & Menq 2002; Venkataraman & Sohoni's blend recognition, patented 2001 and expired;
the rolling-ball radius methods of Kós, Martin & Várady 2000) find faces that are constant-radius
rolling-ball blends — a cylinder strip between two planes, a torus strip round an arc, a sphere
corner where three meet — by their curvature (one principal curvature 1/r, the other 0 or constant)
and their adjacency (tangent to both neighbours). Removing them and extending the neighbouring faces
until they meet gives the **sharp core**; the core goes through the normal recognisers, and each
blend chain is written back as a `fillet` (or `chamfer`) on the core's edge with its measured radius.

**Why general.** One rule — "a tangent constant-radius strip between two recognised faces is a
fillet" — covers top edges, bottom edges, vertical corners, step edges and inner corners of any
outline at once, where revmesh today has a separate reader per edge kind (`top_fillet_fit`, edge
bands, corner rounds). The 8.4 work proved the pattern on single cases; this generalises it.

**revmesh.** Attacks `faces.curved_surface` (17) where the curved residue is a blend (the corpus
notes name torus and sphere blends as frequent), and `edge_bands`. The partial path (8.2, RM-021)
already writes a "sharp core" for late refusals; this makes the core the primary path. The volume
gate stays: rebuilt core minus fillets must match the mesh within 1 %.

**Limits.** Variable-radius and setback blends, and blends whose neighbours do not meet within the
part, stay a mesh. SolidCraft's fillet must be able to rebuild the chain (rebuild check in
`cargo xtask check`).

### C. Classify every curved region by its motion: kinematic surfaces

**Idea.** Line geometry (Pottmann & Randrup 1998; Hofer, Odehnal, Pottmann, Steiner & Wallner 2005)
treats each surface point with its normal as a line element. The normals of a surface of revolution
all meet one axis, those of a cylinder or a general extrusion are all perpendicular to one
direction, those of a sphere meet one point, those of a helical surface (a thread) form a linear
complex. Each of these is a **small eigenvalue problem** on the facets' (point, normal) pairs —
closed form, deterministic, no RANSAC — and gives the axis or direction with a residual. Lukács,
Martin & Marshall 1998 give the faithful least-squares refinement for spheres, cylinders, cones and
tori.

**Why general.** It finds an extrusion direction or a revolve axis that is **not** one of X, Y, Z,
without trying candidates, and tells a revolved boss from a torus blend from an organic surface in
one test. RM-017 already names the residue's kind; this gives the axis that a `revolve`, a turned
`move` or a sketch on a construction plane needs.

**revmesh.** Attacks `faces.curved_surface` where the part is revolved (knobs, spools, plugs, caps —
common in the held-out searches "plug", "cover", "handle") and `faces.tilted` (an extrusion along
a slanted direction becomes a sketch on a placed plane, or the part is turned by `move`). Needs
`Revolve` and placed-plane probes (RM-040). Also gives RM-011 (alignment hypotheses) a robust
source: the extrusion direction is the null direction of the normal cloud.

**Limits.** Facet normals of coarse tessellations are noisy; use the area-weighted facet normals
for the hypothesis and refit on vertices (as `docs/architecture.md` requires) before accepting.

### D. Silhouettes from contour edges, curves from line/arc segmentation

**Idea.** The silhouette of a mesh along a direction is bounded by its *contour generator*: the edges
between a facet facing the direction and one facing away, plus the walls parallel to it. Projecting
only those edges and resolving their arrangement with a robust 2D Boolean (Martínez, Rueda & Feito
2009/2013 sweep-line algorithm; pure-Rust implementations such as `i_overlay`, MIT) is linear in
the contour, instead of uniting every projected triangle. The resulting polylines are then
segmented into lines and arcs (Rosin & West 1995, non-parametric line/arc segmentation), so a
finely tessellated round side becomes one arc, not hundreds of edges.

**Why general.** The edge count then depends on the shape, not on the exporter's tessellation —
every part with curved sides benefits, not one.

**revmesh.** Directly attacks `silhouettes.too_many_edges` (10 held-out parts) and makes
`silhouette_open` less likely (gaps between projected triangles vanish when only contour edges are
used). revmesh already fits arcs and splines on outlines (`outline_shape`, `plate/spline.rs`); this
moves the fit before the edge limit. `i_overlay` must pass `cargo deny` and the wasm size budget.

**Limits.** A silhouette that is genuinely open (print-in-place clearances) must still refuse; the
volume gate stays the judge.

### E. One segmentation for all readers: variational and multi-model fitting

**Idea.** Variational Shape Approximation (Cohen-Steiner, Alliez & Desbrun 2004) partitions a mesh
into proxies by Lloyd iteration; the hybrid variant (Wu & Kobbelt 2005) uses planes, spheres,
cylinders and rolling-ball blends as proxies, and hierarchical fitting (Attene, Falcidieno &
Spagnuolo 2006) merges facet clusters bottom-up by the best-fitting primitive. Multi-model fitting
(PEARL, Isack & Boykov 2012; Progressive-X, Barath & Matas 2019) labels all facets at once with an
energy that penalises residual, label count and boundary length, instead of greedy one-model-at-a-
time RANSAC. Benkő & Várady 2004 describe the same for engineering objects, with blends as a
separate class.

**Why general.** Every reader today re-derives faces, walls and bands from facets with its own
thresholds; one shared, complete segmentation (every facet assigned to exactly one primitive with
its residual) lets A, B and C work on faces, not facets, and makes "what is left over" explicit for
the report.

**revmesh.** Extends the surface IR (RM-009: planes and cylinders) to spheres, cones, tori and
blends, with adjacency (RM-015). Deterministic: Lloyd iteration from fixed seeds, energy
minimisation with a fixed label order. A minimum-description-length score (residual + model count)
chooses between explanations — the "candidate selection" of RM-020 at the face level.

### F. Design intent: global relations, symmetry and regularity

**Idea.** GlobFit (Li et al. 2011) detects global relations between fitted primitives — parallel,
orthogonal, coaxial, coplanar, equal radius, equal length — and refits under them; Benkő et al.
2002 (constrained fitting) and Langbein, Marshall & Martin 2004 (consistent constraint selection,
"beautification") choose a consistent subset. Partial symmetry detection (Mitra, Guibas & Pauly
2006) and structural regularity (Pauly et al. 2008) find mirror planes and repeated elements.

**Why general.** This does not move the rate, but it is what makes a converted part worth editing:
a mirror plane becomes a `Mirror` feature, a repeated pocket a `pattern`, equal radii one parameter.
It also stabilises recognition: snapping to detected relations removes the float noise that today
trips exact gates (the 2e-4 near-vertical facets in the Prusa parts).

**revmesh.** RM-018 (design-intent constraints) and roadmap 8.1 (positions as expressions) get a
systematic relation detector. `Mirror` needs a probe (RM-040).

### G. Bounded search over Boolean combinations

**Idea.** Boundary-to-CSG conversion (Shapiro & Vossler 1993; Buchele & Crawford 2004) builds a
CSG expression from the half-spaces of the part's own faces, adding separating half-spaces where the
faces alone cannot tell cells apart. InverseCSG (Du et al. 2018) and Szalinski (Nandi et al. 2020)
search for a compact program — with loops and patterns — over detected primitives and verify it
against the mesh. Fayolle & Friedrich (2023) survey the whole family.

**Why general.** It is the formal version of A: given the faces, a correct CSG tree always exists
(Shapiro & Vossler) — the question is only how compact and editable it is. A bounded search over a
few candidate trees, each verified by the volume and surface gates and scored by feature count and
residual, replaces hand-ordered reader attempts.

**revmesh.** Candidate selection (RM-020) with the RM-004 budget. No SMT solver in the sandbox: a
greedy or beam search over at most a few dozen candidates, each checked with the existing in/out
tests.

### H. Learned methods, outside the sandbox only

Newer learned reconstructors — CAD-SIGNet (Khan et al., CVPR 2024: point cloud to sketch-extrude
sequences), cadrille (2025: multimodal CAD reconstruction with reinforcement learning), FilletRec
(2025: graph network for fillet recognition on B-reps) — still need a GPU and Python. As with the
methods already listed on [Comparable tools](/guide/comparison), only their output representation is
portable; they can serve as optional external proposers of typed plans (roadmap 10.8, RM-031/032),
never as part of the plugin.

### I. Additions from an external analysis (2026-12-17)

An external research analysis proposed seven directions; checked against revmesh's own
measurements ([research note](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md)),
most are already here: global multi-primitive fitting is E (Graph-Cut RANSAC, Barath & Matas, is
the local-optimisation sibling of Progressive-X), feature suppression is B (FR-CSG, Chen et al.
2025, applies it to B-rep input, not meshes), the constraint graph is F (with Mu et al. 2024 as a
further regularity method), and direct sketch-primitive fitting is D's line/arc segmentation
(Point2Primitive, Ma et al. 2025, is learned). Two things are new:

- **Residual-driven piece dispatch** (PS-CAD, Yang et al. 2024, as a control loop without its
  network): A's removal pieces are offered to every existing reader — lathe, ring blends, plate,
  kinematic classes — not only to the cut readers, and the residual is recomputed after each piece
  taken. A continuation of A (RM-041, roadmap 11.9), measured before it is built.
- **Parametric surface share and ablation** (RM-042, roadmap 11.10): the share of a part's surface
  written parametrically, next to the rate, and every mechanism measured alone — so work on parts
  that do not flip yet is visible, and a mechanism that only costs time is found.

Persistent-homology defect analysis (Chen & Lin 2025, RM-043) and differentiable CSG (Liu et al.
2024, RM-044) stay P2 research: no corpus part stops at a mesh defect, and the sandbox has no
gradient optimiser.

## Mapping to blockers, host features and roadmap

| Concept | Main blocker | SolidCraft features it writes | New / extended package | Roadmap |
|---|---|---|---|---|
| A volume decomposition | `cuts.inside`, `too_many_inside` | extrude, cut, pattern | RM-033 | 11.3 |
| B blend suppression, sharp core | `curved_surface` (blends), `edge_bands` | fillet, chamfer | RM-034 | 11.4 |
| C kinematic surfaces | `curved_surface` (revolved), `tilted` | revolve, turned move, sketch on placed plane, sphere, torus, cone | RM-035 | 11.5 |
| D contour silhouettes, line/arc segmentation | `too_many_edges`, `silhouette_open` | sketch arcs | RM-036 | 11.2 |
| E variational / multi-model segmentation | all (foundation) | — | RM-037 (extends RM-009/014/015) | 11.6 |
| F relations, symmetry, regularity | editability | mirror, pattern, constraints | RM-038 (extends RM-018) | 11.7 |
| G bounded CSG search | ordering of attempts | — | RM-039 (extends RM-020) | 11.8 |
| host feature probes | prerequisite for B, C, F | revolve, draft, mirror, sphere, torus, shell, placed planes | RM-040 (extends RM-007) | 11.1 |
| H learned proposers | — | — | RM-031/032 | 10.8 |
| I residual-driven piece dispatch | `cuts.inside` pieces no cut reader takes | any written feature | RM-041 (extends RM-033) | 11.9 |
| I surface share, ablation | measurement | — | RM-042 | 11.10 |
| I persistent homology, differentiable CSG | scans (none in the corpus) | — | RM-043, RM-044 | P2 |

Recommended order: the probes (11.1) first because they are cheap and decide what C and F may
write; then D (11.2), the smallest self-contained change against a measured blocker; then A (11.3)
and B (11.4), the two largest levers; C (11.5) once revolve is probed. E grows underneath them
slice by slice instead of as one rewrite. All work keeps the hard rules: deterministic,
exact-or-nothing with the 1 % volume gate and the rebuild check, mesh fallback, no per-part
special-casing, and the held-out counts as the measure of success.

## Sources

| Source | Venue | Link |
|---|---|---|
| Várady, Martin, Cox: Reverse engineering of geometric models — an introduction | Computer-Aided Design 29(4), 1997 | [ORCA](https://orca.cardiff.ac.uk/48124) |
| Benkő, Martin, Várady: Algorithms for reverse engineering boundary representation models | Computer-Aided Design 33(11), 2001 | [PDF](https://orca.cardiff.ac.uk/1811/1/REalgorithms.pdf) |
| Benkő, Várady: Segmentation methods for smooth point regions of conventional engineering objects | Computer-Aided Design 36(6), 2004 | [record](https://scilit.com/publications/9d1cd2853f67d93b68f6c5d54b713ab5) |
| Sakurai: Volume decomposition and feature recognition, Part 1 — polyhedral objects | Computer-Aided Design 27(11), 1995 | [record](https://scilit.com/publications/78f91d38c27a5a0261ea54c04654f9ef) |
| Woo: Fast cell-based decomposition and applications to solid modeling | Computer-Aided Design 35(11), 2003 | [record](https://www.bohrium.com/paper-details/fast-cell-based-decomposition-and-applications-to-solid-modeling/812430936921604096-2539) |
| Tang, Woo: Algorithmic aspects of alternating sum of volumes, Part 1 | Computer-Aided Design 23(5), 1991 | [record](https://deepblue.lib.umich.edu/items/86ec39b6-d3a6-480c-957a-6e916f3c7965) |
| Vandenbrande, Requicha: Spatial reasoning for the automatic recognition of machinable features in solid models (hint-based) | IEEE PAMI 15(12), 1993 | [record](https://manuscript.isc.ac/Inventory/49/993920.htm) |
| Zhu, Menq: B-rep model simplification by automatic fillet/round suppressing for efficient automatic feature recognition | Computer-Aided Design 34(2), 2002 | [record](https://acnpsearch.tweb-dev.unibo.it/singlejournalindex/86788215) |
| Kós, Martin, Várady: Methods to recover constant radius rolling ball blends in reverse engineering | Computer Aided Geometric Design 17(2), 2000 | [PDF](https://orca.cardiff.ac.uk/13565/1/blend%20radius.pdf) |
| Venkataraman, Sohoni et al.: Method for recognizing blends in solid models (US 6,760,038, filed 2001, expired) | patent | [Google Patents](https://patents.google.com/patent/US6760038) |
| Pottmann, Randrup: Rotational and helical surface approximation for reverse engineering | Computing 60(4), 1998 | [record](https://orbit.dtu.dk/en/publications/rotational-and-helical-surface-approximation-for-reverse-engineer/) |
| Hofer, Odehnal, Pottmann, Steiner, Wallner: 3D shape recognition and reconstruction based on line element geometry | ICCV 2005 | [project](https://www.geometrie.tuwien.ac.at/ig/publications/oldpub/2005/hopsw_line_05/hopsw_line_05.html) |
| Lukács, Martin, Marshall: Faithful least-squares fitting of spheres, cylinders, cones and tori for reliable segmentation | ECCV 1998 | [DOI](https://doi.org/10.1007/BFb0055697) |
| Rosin, West: Nonparametric segmentation of curves into various representations | IEEE PAMI 17(12), 1995 | [record](https://www.scilit.net/publications/2b82f3c94cb5b0d71e55dafff3a2bfe3) |
| Martínez, Rueda, Feito: A new algorithm for computing Boolean operations on polygons (2009) / A simple algorithm for Boolean operations on polygons (2013) | Computers & Geosciences 35(6); Advances in Engineering Software 64 | [author page](https://www4.ujaen.es/~fmartin/bool_op.html) |
| `i_overlay`: 2D polygon Booleans in Rust (MIT) | crate | [lib.rs](https://lib.rs/crates/i_overlay) |
| Cohen-Steiner, Alliez, Desbrun: Variational shape approximation | SIGGRAPH 2004 | [SIGGRAPH archive](https://history.siggraph.org/?p=116170) |
| Wu, Kobbelt: Structure recovery via hybrid variational surface approximation | Eurographics 2005 | [EG library](https://diglib.eg.org/items/c63e9dfd-48d1-461a-bb69-5c47b94bd20a/full) |
| Attene, Falcidieno, Spagnuolo: Hierarchical mesh segmentation based on fitting primitives | The Visual Computer 22(3), 2006 | [DOI](https://doi.org/10.1007/s00371-006-0375-x) |
| Isack, Boykov: Energy-based geometric multi-model fitting (PEARL) | IJCV 97(2), 2012 | [DOI](https://link.springer.com/doi/10.1007/s11263-011-0474-7) |
| Barath, Matas: Progressive-X: efficient, anytime, multi-model fitting | ICCV 2019 | [arXiv](https://arxiv.org/abs/1906.02290) |
| Li, Wu, Chrysathou, Sharf, Cohen-Or, Mitra: GlobFit — consistently fitting primitives by discovering global relations | SIGGRAPH 2011 | [PDF](https://geometry.stanford.edu/lgl_2024/papers/lwcscm-gfcfpdgr-11/lwcscm-gfcfpdgr-11.pdf) |
| Benkő, Kós, Várady, Andor, Martin: Constrained fitting in reverse engineering | Computer Aided Geometric Design 19(3), 2002 | [PDF](https://orca.cardiff.ac.uk/1812/1/ConstrainedFitting.pdf) |
| Langbein, Marshall, Martin: Choosing consistent constraints for beautification of reverse engineered geometric models | Computer-Aided Design 36(3), 2004 | [PDF](https://orca.cardiff.ac.uk/id/eprint/1849/1/choosing_constraints.pdf) |
| Mitra, Guibas, Pauly: Partial and approximate symmetry detection for 3D geometry | SIGGRAPH 2006 | [project](https://graphics.stanford.edu/~niloy/research/approx_symmetry/approx_symm_sig_06.html) |
| Pauly, Mitra, Wallner, Pottmann, Guibas: Discovering structural regularity in 3D geometry | SIGGRAPH 2008 | [project](https://www.dmg.tuwien.ac.at/geom/ig/pottmann/oldpub/2008/discovering08/discovering.html) |
| Shapiro, Vossler: Separation for boundary to CSG conversion | ACM TOG 12(1), 1993 | [dblp](https://dblp1.uni-trier.de/rec/journals/tog/ShapiroV93.html) |
| Buchele, Crawford: Three-dimensional halfspace constructive solid geometry tree construction from implicit boundary representations | Computer-Aided Design 36(11), 2004 | [bibtex](https://researchr.org/publication/BucheleC04/bibtex) |
| Du et al.: InverseCSG — automatic conversion of 3D models to CSG trees | SIGGRAPH Asia 2018 | [project](https://inversecsg.csail.mit.edu) |
| Nandi et al.: Synthesizing structured CAD models with equality saturation and inverse transformations (Szalinski) | PLDI 2020 | [arXiv](https://arxiv.org/abs/1909.12252) |
| Fayolle, Pasko: An evolutionary approach to the extraction of object construction trees from 3D point clouds | Computer-Aided Design 74, 2016 | [record](https://gpbib.cs.ucl.ac.uk/gp-html/Fayolle_2016_CD.html) |
| Fayolle, Friedrich: A survey of methods for converting unstructured data to CSG models | arXiv 2023 | [arXiv](https://arxiv.org/abs/2305.01220) |
| Khan et al.: CAD-SIGNet — CAD language inference from point clouds | CVPR 2024 | [arXiv](https://arxiv.org/abs/2402.17678) |
| cadrille: multimodal CAD reconstruction with reinforcement learning | arXiv 2025 | [arXiv](https://arxiv.org/abs/2505.22914) |
| FilletRec: a lightweight graph neural network for automated fillet recognition | arXiv 2025 | [arXiv](https://arxiv.org/abs/2511.05561) |
| Barath, Matas: Graph-Cut RANSAC (CVPR 2018; TPAMI 2021 as "local optimization on spatially coherent structures") | CVPR 2018 / IEEE TPAMI 2021 | [arXiv](https://arxiv.org/abs/1706.00984) |
| Wekel, Hellwich: Semantic segmentation and model fitting for triangulated surfaces using random jumps and graph cuts | VISAPP 2015 | [DOI](https://doi.org/10.5220/0005265102410250) |
| Chen et al.: FR-CSG — fast and reliable modeling for constructive solid geometry | IEEE TVCG 2025 | [DOI](https://doi.org/10.1109/TVCG.2024.3481278) |
| Yang, Jiang, Pan, Wonka: PS-CAD — local geometry guidance via prompting and selection for CAD reconstruction | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.15188) |
| Mu, Liu, Duan, Tan: Structural regularity detection and enhancement for surface mesh reconstruction in reverse engineering | Computer-Aided Design 2024 | [DOI](https://doi.org/10.1016/j.cad.2024.103780) |
| Chen, Lin: Robust model reconstruction based on the topological understanding of point clouds using persistent homology | arXiv 2025 | [arXiv](https://arxiv.org/abs/2508.00251) |
| Noeckel, Jones, Schulz, Curless: View2CAD — reconstructing view-centric CAD models from single RGB-D scans | arXiv 2025 | [arXiv](https://arxiv.org/abs/2504.04000) |
| Ma et al.: Point2Primitive — CAD reconstruction from point cloud by direct primitive prediction | arXiv 2025 | [arXiv](https://arxiv.org/abs/2505.02043) |
| Zhao: A novel computational paradigm for reconstructing solid CAD features from a segmented manifold triangular mesh | Applied Sciences 14(14), 2024 | [DOI](https://doi.org/10.3390/app14146183) |
| Ali, Khan, Stricker: BRep boundary and junction detection for CAD reverse engineering | arXiv 2024 | [arXiv](https://arxiv.org/abs/2409.14087) |
| Liu, Agrawala, Yuksel, Omernick: A unified differentiable Boolean operator with fuzzy logic | SIGGRAPH 2024 | [arXiv](https://arxiv.org/abs/2407.10954) |
| Lévy: Exact predicates, exact constructions and combinatorics for mesh CSG | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.12949) |
| Zhang et al.: Interactive reverse engineering of CAD models | Computer Aided Geometric Design 2024 | [DOI](https://doi.org/10.1016/j.cagd.2024.102339) |
