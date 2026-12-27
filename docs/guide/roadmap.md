# Roadmap

**Current baseline:** [v0.13.0](https://github.com/stritti/revmesh/releases/tag/v0.13.0), released 2026-12-20,
SolidCraft 0.68.0 (`solidcraft/96`). The canonical plan below replaces the earlier execution order;
stable item numbers and release evidence are retained. Completed slices carry their release tag;
work merged after the release is marked **unreleased**. The [December 2 strategy paper (PDF)](/downloads/reverse-engineering-strategy.en.pdf)
is a historical snapshot, not the current plan.

## Peer-reviewed execution order (roadmap 10) {#peer-reviewed-execution-order-roadmap-10}

**Product goal (2026-12-20):** maximise useful, accurately editable CAD geometry on real models.
A fully parametric, verified reconstruction remains the preferred result. A verified partial
reconstruction with meaningful editable features is also a success, reported separately; it must
not be counted as a full conversion. An unverified approximation is not a verified partial result.
No per-model rules and no relaxed fidelity gates to inflate either rate.

The [pinned v0.13.0 baseline](https://github.com/stritti/revmesh/blob/v0.13.0/baseline.json)
records 21 full rebuilds, one partial rebuild and 86 mesh fallbacks (85 recognition refusals and
one failed host rebuild). See [Compatibility](/guide/compatibility) for live results,
[Feature search](/guide/feature-search) for the new experiments and
[the implementation backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
for dependencies and acceptance tests. The previously named holdout has now been inspected for
research; keep it as a regression set and establish a fresh sealed holdout before evaluating improvements.

### Open points, prioritised {#open-points-prioritised}

This is the single execution order after v0.13.0. Within a priority, work proceeds in the order
listed, subject to dependencies. Existing released recognisers remain the fast path.

| Rank | Priority | Roadmap / packages | Next experiment or gate | Evidence / decision |
|---|---|---|---|---|
| 1 | P0 | 10.1–10.3, 10.6, 11.10, 12.4 / RM-001–008, 021, 024, 025, 040, 042, 048 | Pin full/partial/mesh outcomes, editability and fidelity; resolve host-rebuild and resource risks; define safe partial output and a fresh holdout | 21 full + 1 partial; the socket organizer's recognised plan fails the host rebuild. Preserve valid outputs and original input; improve partial share without weakening gates |
| 2 | P0 | 12.1 / RM-045 (extends 013, 020, 039) | Occupancy and residual scorer, measured outside WASM first | 47/70 unexplained removal pieces could not be closed; score additions and removals without requiring residual mesh booleans |
| 3 | P0 | 12.2 / RM-046 (extends 033, 036) | Adaptive direct cross-sections, analytic profiles and contour connectivity | On seven real models the exploratory section test finds promising regions; thin walls expose raster aliasing |
| 4 | P0 | 12.3–12.4 / RM-047, 048 (extends 005/006, 020/021, 041) | Local feature proposals, small deterministic iterative search, valid full or explicitly partial plans | Existing dispatch accepts only 2/70 residual pieces and flips no part; test independently of the hull and retain useful valid partial plans |
| 5 | P1 | 12.5 / RM-049 (extends 027) | Thin-wall/shell hypotheses, native writer and edit tests | Existing axis-aligned shell detector is detection-only; thin-walled boxes need event-aware sampling and paired surfaces |
| 6 | P1 | 12.6 / RM-050 (extends 039) | Bounded beam search and feature reordering | Only expand when rank 4 misses valid combinations; compare marginal gain against greedy search — native ablation done (roadmap 12.6): `revmesh_core::beam` (`beam_search`, `compare`; measurement only, not in the plugin's import path), width-bounded states ranked by measured occupancy IoU, width one is exactly the greedy; reports marginal IoU, run times, fields sampled, unions and peak field bytes; feature reordering and the corpus-wide ablation remain |
| 7 | P1 | 12.7 / RM-051 | External comparison: CADFit, StepCAD, MeshToFeatures; richer blind fixtures | Same corpus, actual host rebuild and edits, separate license/compute constraints; no dependency in the plugin — protocol done (roadmap 12.7): identical fixture track `cargo xtask fixtures` (rotated/tessellated variants, thin-wall negatives, edit tasks; CI-checked manifest), measured run `scripts/reference-bench.py` (`revmesh.reference-results/1`), pinned rights in `research/external-references.md`; running the external tools and publishing the metrics remain |
| 8 | P1 | 8.4, 11.2–11.7 / RM-033–038 | Targeted classical fixes and incremental geometry IR | Parallel only for measured blockers or regressions: e.g. conical drill tips, mixed rims (level ones done, unreleased), local contour/fit hypotheses; do not extend the stalled closed-piece dispatch blindly |
| 9 | P2 | 10.7, 12.8 / RM-026, 028–030, 052 | Touching bodies and cavities (separate bodies done), general loft/sweep/revolve subfeatures; sheet-metal feasibility | Reuse cross-section tracks; host probes and editability before writing; prioritize only by measured benefit |
| 10 | P2/P3 | 9.1–9.3, 10.8, 12.9 / RM-010–017, 031–032, 043–044 | Scan robustness, external typed AI proposals, differentiable refinement | Independent scan evidence, explicit external-data consent, no model training or network in the plugin |

Foundation gates remain mandatory throughout. Profiling, cancellation, licensing and native
host capabilities are checked before any production integration. The 1% volume and existing
bidirectional surface-deviation gates stay in force for a complete or hybrid solid; a separate
partial reference result is not compared as if it were the whole solid.

Release evidence and detailed former blocker ordering from 2026-12-17 are preserved in
the [v0.13.0 roadmap](https://github.com/stritti/revmesh/blob/v0.13.0/docs/guide/roadmap.md),
[cut-rim/conical measurements](https://github.com/stritti/revmesh/blob/main/research/cuts-inside-2026-12-19.md),
[piece dispatch](https://github.com/stritti/revmesh/blob/main/research/piece-dispatch-2026-12.md)
and [ablation](https://github.com/stritti/revmesh/blob/main/research/surface-share-ablation-2026-12.md).
The older priority inventory is superseded, not a second plan.

## Items (stable numbering — referenced as `roadmap X.Y`)

1. **Skeleton** (done in v0.1.0-beta.1): plugin pipeline, document writer, mesh fallback, quality gates,
   releases.
2. **Plates** (done in v0.1.0-beta.1): any outline of straight sides with round through holes and rounded
   vertical corners.
3. **Recognisers checked against the reference tools**, one per pull request, each compared with
   mesh2cad's output as one of the references (`scripts/compare-mesh2cad.sh`, see [Development](/development)):
   1. (done in v0.1.0-beta.2) parameter names as mesh2cad writes them (`base_t`, `fillet_r`, `extrude_len`, …),
      and the part kept where it is in the file
   2. (done in v0.1.0-beta.2) hole rows, grids and bolt circles as SolidCraft patterns
   3. (done in v0.1.0-beta.2) counterbored and countersunk holes
   4. (done in v0.1.0-beta.2) blind holes
   5. (done in v0.1.0-beta.2) slots
   6. (done in v0.1.0-beta.2) bosses on the top face
   7. (done in v0.1.0-beta.2) polygonal cut-outs
   8. (done in v0.1.0-beta.2) pads and rectangular pockets (steps and other pockets later)
   9. (done in v0.1.0-beta.4) extrusions along X and Y
   10. (done in v0.1.0-beta.4) boxes with every edge rounded (`edge_fillet_r`), with through holes in them, and
       (done in v0.3.0: a side wall's round boss is stripped with the wall rotated to face up
       (`plate/bosses.rs::strip_side_bosses`) and written as a `cylinder` joined on the wall's
       `base_*` expression with the wall's outward normal as its axis) bosses on side faces
   11. (done in v0.1.0-beta.4–v0.1.0-beta.5) chamfers, drafts and the rounds at a boss's foot or a hole's rim
   12. combined extrusions: (done in v0.1.0-beta.5) the intersection of outlines extruded along X, Y and Z, with
       openings through them, straight blind cuts into them and round holes, and (done in v0.1.0-beta.5) unions
       of outlines stacked along an axis; (done in v0.3.0) round holes that cross inside a combined part —
       the bores are split out of their corner-sharing groups by circle consensus
       (`combined/holes.rs::crossed_bore`), a bore is accepted with a gap in its wall where the
       gap lies inside another bore's cylinder, and the volume takes the crossing once — and
       (done in v0.3.0) roofs and bevels on a stack: the top band's top edges may all carry one chamfer
       (`w` in on the top face, `h` down the walls — a bevel when small, a roof when the
       chamfers meet), recognised in `stack/mod.rs::recognize_chamfer` on a convex top outline
       and written as one `Chamfer1` with `chamfer` (45°) or `chamfer_w`/`chamfer_h`
4. **Checking** (done in v0.1.0-beta.4 as `cargo xtask check`, and at import time in v0.2.0 through the
   in-sandbox self-check of item 7.1): compare the rebuilt part with the mesh through SolidCraft's `evaluate` (volume
   and deviation), as mesh2cad does with CadQuery.
5. **Reworkable sketches** — beyond the references' coverage: every sketch fully dimensioned and constrained, so it
   can be reworked in SolidCraft. The concepts behind this and their sources (products and
   papers) are mapped in [Comparable tools → Concepts from the list, applied to
   revmesh](/guide/comparison#concepts-from-the-list-applied-to-revmesh):
   1. (done in v0.1.0-beta.6–v0.2.0 for plate outlines and cut-outs, and for the stack's and combined's sketches: a
      stack band `k`'s outline as `outline_<k>_<i>_len`/`_angle`, a combined extrusion along
      axis `a` as `outline_<a>_<i>_len`/`_angle`, their openings as `cutout_<n>_<i>_len`/`_angle`
      and a combined cut's outline as `cut_<n>_<i>_len`/`_angle`) a
      `Length` constraint per side with its own parameter (`outline_<i>_len`,
      `cutout_<n>_<i>_len`) and an `Angle` from the sketch's X axis on the longest slanted side
      with its own parameter (`outline_<i>_angle`, `cutout_<n>_<i>_angle`) in
      `polygon_sketch_dimensioned`/`polygons_sketch_dimensioned`
      (`crates/revmesh-core/src/design/sketch.rs`; parallel slanted sides share their angle and a
      loop's turns sum to 360°, so one angle per polygon is the independent one — and that side's
      length is then derived, driving both would over-constrain the sketch; likewise, when the
      remaining lengths and orientations already fix that side's direction, as a right triangle's
      legs held horizontal and vertical do for the diagonal, the longest axis-aligned side's
      length is derived too (`dimensioned_sides_for_angle`), so the angle parameter stays
      editable)
   2. (done in v0.1.0-beta.6–v0.2.0 for outlines and cut-outs) arc sides in outlines and in cut-outs as
      `SketchCurve::Arc` with a `Diameter` constraint driven by `arc_<i>_d` (an outline's) or
      `cutout_<n>_arc_<i>_d` (a cut-out's), the centre a free sketch point the solver
      places equidistant from the side's corners (like a slot's arc centres)
      (`polygon_sketch_arcs`, `crates/revmesh-core/src/design/sketch.rs`; recognised as
      `ProfileSpec::arcs` in `plate/outline.rs::outline_shape` and as `CutoutSpec::arcs` in
      `plate/holes.rs::cutout_shape`, which reads a cut-out's loop like an outline) — round
      outlines (done in v0.4.0: a run all
      the way round one circle is read as two opposite corners with a semicircular arc side
      either way, the two arcs sharing one centre point and one `arc_1_d` driving the
      `Diameter`) — D-shaped cut-outs and rounded-corner cut-outs (done in v0.5.0: a
      cut-out's loop is accepted with arc sides — a D-shape of two corners
      included, a full circle excluded — or with every corner rounded, cut sharp and then
      filleted on its vertical edges, `cutout_<n>_fillet_r` per radius group) — concave arc sides
      (done in v0.5.0: a concave side sweeps clockwise round its circle, and the sketch's
      counter-clockwise `arc` runs from the side's far corner back to its near one, so that sweep
      is the notch) — full ellipses (done in v0.5.0: a run all the way round one ellipse is
      fitted by its centroid and covariance eigenvectors, then Gauss-Newton on the algebraic
      residual, and read as one `EllipseSpec` with no corners — in `plate/geometry.rs::fit_ellipse`,
      recognised in `plate/outline.rs::outline_shape`, written as one `SketchCurve::Ellipse` with
      a `Length` on the construction centreline (`ellipse_a`), a `Radius` on the curve
      (`ellipse_b`) and an `Angle` from the sketch's X axis (`ellipse_angle`), as
      `ellipse_sketch` in `crates/revmesh-core/src/design/sketch.rs`; a cut-out that is one full
      ellipse gets `cutout_<n>_ellipse_a`/`_b`/`_angle`) — a curve that is no circular arc or full
      ellipse (a spline, a partial conic) is a spline side (done in v0.6.0: a long gentle
      run on no circle is fitted as a natural cubic spline through as few of its corners as keep
      them all within the tolerance — a partial conic is such a curve — in
      `plate/spline.rs::fit_spline`, recognised in `plate/outline.rs::curved_sides` and, for
      cut-outs, read like an outline in `plate/holes.rs::cutout_shape`, written as one
      `SketchCurve::Spline` through the fit points with each interior fit point a fixed sketch
      point placed by `spline_<i>_<k>_x`/`_y` (a cut-out's `cutout_<n>_spline_<i>_<k>_x`/`_y`), as
      `polygon_sketch_arcs` in `crates/revmesh-core/src/design/sketch.rs`; a run too rough for one
      spline, or a whole loop in one run that is no ellipse, stays a mesh)
   3. (done in v0.1.0-beta.6–v0.2.0 for pockets of any straight-sided outline, for steps down from the top face
      several levels deep along Z, for headed holes opening on a step's level — measured from
      the level and drilled from it, a rounded rim filleted on the pocket's start edge — and
      for steps along X or Y, which the stack recogniser reads as outlines stacked along that
      axis) one sketch per face level: generalise `split_faces` beyond
      bottom and top — arbitrary pockets and steps, both written as `Pocket<n>Sketch` +
      `Pocket<n>` cut with `pocket_<n>_<i>_len` per side
      (`recognize/to_design.rs::block_features`; the levels in `plate/prism.rs::step_levels`,
      each top loop's level tagged in `face_outlines`, heads measured from their mouth's face in
      `stepped_hole`),
      and with 3.12 combined extrusions
   4. (done in v0.1.0-beta.6–v0.2.0 for every recognised kind) per-face surface deviation in the import report,
      computed in the sandbox at import: each recognised face's label with the farthest its mesh
      points lie from the ideal surface (`recognize::deviations`: `plate::face_deviations` for
      prisms, a box rounded all over reports its rounded envelope as "rounded surface",
      `plate::walls_deviations` per extrusion and per band for combined and stacked parts,
      labelled `extrude <a> side <i>` / `band <k> side <i>`; `Walls::deviation`; the volume
      within 1% stays the gate, Hausdorff in `cargo xtask check`)
6. **More parts, fitted robustly** — from the code review of the recognisers against the
   references (the extracted know-how is packaged in the `revmesh-recognition-knowhow` agent
   skill; the concept → code mapping with the sources is [Comparable tools → Concepts from the
   list, applied to revmesh](/guide/comparison#concepts-from-the-list-applied-to-revmesh)):
   1. (done in v0.3.0: `prism_axes` in `recognize/axis.rs` fits the dominant parallel plane pairs by
      fixed-seed RANSAC (Schnabel et al. 2007, as `ransac_circle` does for circles) — one facet
      per 3-point sample, inliers within the tolerance scored by area, the opposite-facing
      plane as the dominant cluster of the anti-parallel facets, the part required to lie
      between the two planes and the axis off every world axis (up to three candidate planes,
      largest first, so a long extrusion's dominant wall does not hide its caps) — and returns
      the proper rotation `Frame` taking that axis to +Z; when no principal axis fits,
      `recognize` runs the Z pipeline in that frame and returns
      `Recognition::Slanted { prism, frame, offset }`.
      Recognition-side only: revmesh writes origin-plane sketches and translate-only moves, so
      the import keeps the mesh and reports what was recognised (`revmesh.slanted`); the design
      format `solidcraft/84` turns bodies in `move` (`rotate_axis` + `angle`, probed supported),
      which is the way to write it parametrically)
   2. (done in v0.2.0: a fixed-seed RANSAC circle in `plate/geometry.rs::ransac_circle` augmenting the
      algebraic `fit_circle` — 3-point minimal samples, inliers within tolerance, the
      iteration count adapted to the inlier ratio — behind `round_hole` in `plate/holes.rs`:
      a rim loop with a few corners off the circle is fitted on its inliers when at least
      `MIN_RING_SEGMENTS` (6) of them are a strict majority of the loop, their steps stay even
      and the excluded corners lie within one facet's sagitta of the circle, while the ring's
      own edges keep the original 50° gate, so an exporter's uneven rim reads as a round
      hole but a real flat or lobe stays refused: in a face's own loops fewer than
      `MIN_HOLE_SEGMENTS` (8) corners are read as a polygonal cut-out first, so a hexagon stays
      a cut-out there, and a D-shape's flat side and an omitted facet's long step are still
      one long step) robust circle fits on rim loops
   3. (done in v0.2.0: a torus about the known axis is a circle in the (radial, axial) profile plane, so
      `plate/geometry.rs::fit_torus` fits it as one — least-squares circle through the round's
      band corners, refused when they lie on no circle — in `rounded_rim` for hole rims
      (`plate/prism.rs`, with tangency to the bore's wall and to the face checked) and in
      `round_foot` for boss feet (`plate/bosses.rs`), replacing the per-corner averaging) analytic
      torus detection for the rounds at hole rims and boss feet
   4. (done in v0.3.0: `outline_shape` in `plate/outline.rs` returns one fitted radius per rounded corner and
      the design writes one `Fillet<g>` per radius group with `fillet_r_<g>` / `outline_fillet_r_<g>`
      — a single shared radius keeps the plain `fillet_r` / `outline_fillet_r` and `Fillet1`)
      per-corner radii in outlines
   5. (done in v0.3.0: `hole_groups` in `crates/revmesh-core/src/recognize/to_design.rs` writes a row whose
      angle is not 0° or ±90° as single holes, as a pattern's direction is not an expression in
      SolidCraft; an axis-aligned row stays a `HoleRow<n>` pattern) hole rows at any angle (a
      pattern's direction is not an expression in SolidCraft — write them as single holes or on
      a rotated sketch)
   6. (done in v0.3.0: `closed_loops` in `crates/revmesh-core/src/recognize/mod.rs` refuses, before any axis
      is tried, a mesh whose edges are not covered by two facets in opposite directions —
      corners welded on a sub-tolerance grid, an exporter's T-junctions counted by their sub-edges'
      length — so the recognised faces close into loops; and `check_walls` in `plate/prism.rs`
      refuses a wall facet whose plan is not a straight line within the tolerance plus the round
      walls' sagitta, so walls meet their face at 90°) ComplexGen-style topology gates
      alongside exact-or-nothing and the volume check: recognised faces close into loops, walls
      meet their face at 90°
7. **Import and conversion**:
   1. (done in v0.2.0: the manifest requests `evaluate@0.2`; a recognised design is staged
      and rebuilt in the app's private sandbox (`document.inspect`) before it is written, and a
      design the app cannot open falls back to the mesh body with the reason in the loss report,
      code `revmesh.selfcheck`; mesh-body imports are not checked — `self_check` in
      `crates/revmesh-plugin/src/lib.rs`, closing item 4 at import time) an in-sandbox self-check:
      request the `evaluate@0.2` capability, stage the produced design
      and rebuild it, and on feature errors fall back to the mesh body with the reason in the
      report
   2. (done in v0.3.0: `plugin.json` accepts `stl`, `obj` and `ply`; `format.rs` tells the format by
      the file's name or its first bytes, and `MeshReader` streams all three in chunks with the same
      size limits as `StlReader`; `obj.rs` and `ply.rs` (ASCII and binary little-endian) parse
      into the same `Mesh` with localised line/record errors; `import`, the plugin's `read_mesh`
      and `cargo xtask check` take any of them; the plugin-test fixtures `block-60x40x6.obj`,
      `block-60x40x6.ply` and `block-60x40x6-bin.ply` import the STL block unchanged, and
      `obj-bad.obj`/`ply-bad.ply` cover the error cases) OBJ and PLY input next to STL
   3. (done in v0.3.0) OBJ, PLY and ASCII STL accept finite double-precision coordinates. The mesh
      fallback preserves coordinates beyond the single-precision range. Parametric feature
      recognition uses its existing coordinate range.
   4. (done in v0.3.0: files up to 32 MiB are accepted (`MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs`)
      and recognition is gated at `MAX_RECOGNITION_TRIANGLES` (≈ 335k triangles ≈ 16 MiB of binary
      STL) in `revmesh-core` — `import_mesh` takes the mesh by reference and clones only in the
      mesh/unrecognized fallback paths, and `Faces.chords` is slimmed from (a, b, middle, length)
      to (a, b, mid_z, length); measured peak ≈ 90 MiB at 16 MiB, inside the 128 MiB budget; more
      would need index-based face storage) a higher recognition ceiling (335k triangles today,
      `revmesh-core`) by slimming the face and wall indexes recognition
      builds
   5. (done in v0.3.0: ASCII-STL syntax errors carry a `SyntaxReason` (`stl.rs`) rendered in the import
      language via `stl.syntax.reason.*` in the locale catalogs; the dialog's `units` option
      (`plugin.json`) reads inch files as inches and scales them to millimetres in place
      (`convert_units`, range-checked afterwards), noted in the report as `revmesh.units`).
   6. (done in v0.3.0: the import dialog's `mode` option (`auto`/`mesh`) is gone — `plugin.json` only asks
      for `units`; the import always tries recognition and falls back to the mesh body where
      nothing is recognised (`revmesh.unrecognized`), the app's self-check fails
      (`revmesh.selfcheck`) or the mesh exceeds `MAX_RECOGNITION_TRIANGLES` (`revmesh.too_large`),
      and the loss report says which one happened) an import dialog without a mode choice
   7. (done in v0.5.0: the second package `revmesh-convert` (`crates/revmesh-convert` +
      `plugin/revmesh-convert`, world `command-plugin`), one `convert` command on the Model ribbon
      that takes the selected body (`x-solidcraft-selection`); it reads the body's mesh with
      `model.mesh` (the host's 16,384-triangle transfer budget), recognises it exactly like a file
      import, and writes the result back into the open design in one `plugin.run` transaction —
      `timeline.delete` of the import feature, `parameters.add` of the user parameters,
      `timeline.add` per feature with ids renumbered past the document's
      (`revmesh-core::convert::plan_convert`), replayed cuts and holes carrying `participants` so
      sibling bodies stay untouched, and a volume gate within 1 % via `inspect.measure`
      (`convert::volume_gate`, the import's own gate); any failure discards the whole transaction
      and the design stays as it was, a body whose import feature also builds other bodies is
      refused, and a body that is not recognised stays a mesh with the report saying so —
      issue #70) converting a selected mesh body in the open design

8. **Usable in practice** — from the product review of both plugins on 2026-11-30 (after the
   clean-code reviews were closed): what decides whether an imported part can be edited and
   designed on, rather than which shapes are recognised:
   1. (done in v0.6.0: `anchored` and `pattern_pos_param` in
      `recognize/to_design.rs` write a part's hole, slot, boss, pad, pocket and cut positions on
      its base parameters — for a plate `base_cx`/`base_cy`/`base_z0`, for an outline its
      bounding box's `base_<l>`/`base_c<l>` across the profile plane with `extrude_0`/`extrude_len`
      along the axis, for a stack the same across the stacking axis with the bands'
      `extrude_<a><k>_*` spans along it, for a combined part the outlines' `extrude_<a>_*` along
      their axes and the box's `base_<a>`/`base_c<a>` along the rest — the centre, or the
      distance from the nearer edge, and a centred grid or row from the centre by half its span;
      each part's move follows its base) design intent in the parameters: a hole, boss or cut-out that sits on the part's centre,
      on a symmetry line or at an even distance from an edge is written as an expression on the
      base parameters (`hole_2_x` = `base_cx`, `hole_3_x` = `base_cx + base_x / 2 - 10`), so
      changing the base keeps it where the designer meant it
   2. (partly done in v0.6.0: `partial.rs` plugs the through-openings along Z that no
      recogniser knows and the top-edge cap (the outer wall run whose top and bottom border loops
      differ — a round or chamfer all round), recognises the plugged part and cuts each feature
      back out of its own facets — `mesh_import`, `mesh_convert`, `combine` cut — exact, within
      the volume gate, reported as `revmesh.partial`; bosses, pockets and other non-through
      regions, bottom-edge rounds, other axes and the convert command remain) partial
      recognition: when the base part is recognised but one feature is not, keep the
      parametric base and report what is missing instead of falling back to a mesh for the whole
      part — the volume gate then has to account for the missing feature (a spike settles
      whether the remainder can stay as a mesh body combined with the base)
   3. (the tracking half done in v0.6.0: `recognize::classify` plus the
      `recognition_rate` example report the rate per refusal reason over
      `plugin/revmesh/tests/printables/`, CI's `recognition rate` job prints the table, and
      `crates/revmesh-core/tests/printables.rs::the_corpus_recognition_rate` holds the counts;
      the corpus itself still grows to about 50 functional parts under CC0 / CC BY, added per the
      printables README) a real-world corpus: about 50 functional parts (CC0 / CC BY, as in
      `plugin/revmesh/tests/printables/`) with the recognition rate per kind of failure tracked
      in CI, so the open points are ordered by how often each gap occurs
   4. (partly done in v0.6.0: outlines with only some corners rounded are recognised, with
      one radius per corner (`0` for a sharp corner) and one fillet feature per non-zero radius
      group — `outline_shape` in `plate/outline.rs`, `radius_groups` in `recognize/to_design.rs`;
      a plain hole right through a top boss (mesh2cad 0.33's `through_boss`) is a `Hole<n>`
      drilled from the boss's top, following the boss when it lies on its axis —
      `plate/bosses.rs::plug_bores`, `BossSpec::bores`; a countersink whose cone runs right
      through the plate is a countersunk through hole — `stepped_hole` in `plate/prism.rs`
      accepts the straight cone down to the far face; round bosses on the bottom face
      (mesh2cad's `boss_N_side = -1`), straight, drafted, chamfered or with a foot round, are
      stripped with the part turned over and written pointing down from `base_z0` —
      `plate/mod.rs::recognize_bottom_bosses`, `BossSpec::bottom`; a round or 45° chamfer on
      some of a rectangular plate's four top edges is recognised — `face_outlines`/`top_fillet_fit`
      in `plate/prism.rs` fit the top outline's inset against the bottom's, `top_fillet_kind` tells
      round from chamfer, `check_prism`/`check_walls` gate the volume (level-set integral,
      `plate::top_edge_removed`) and the surface, and the design writes `FilletTop1`/`ChamferTop1`
      (`recognize/to_design.rs`) — all four carried edges need the corners rounded with the same
      radius (sphere-octant blends, rounds only) or sharp; circular arc sides in a
      combined part's outlines (without openings) are `outline_<a>_arc_<i>_d` — the curved
      walls set aside as bores are and checked against the outline's arc sides,
      `combined/curves.rs`; a 45° taper under a blind hole's floor is `hole_<n>_chamfer_in` —
      `combined/holes.rs::find_tapers`, a `Hole<n>Taper` cone cut; bores and countersinks exported
      by CSG/mesh-boolean tools, whose seam corners lie on the other polygon's chords rather than
      on its circle, are read too, and facets thinner than half the tolerance no longer tilt a
      part — `combined/holes.rs::faceted_circle` (v0.11.0, #276); a countersink whose
      mouth opens on a face inside a combined part (not on the box face) is `hole_<n>_mouth`, its
      cone running on only through empty space — `combined/holes.rs::inner_mouth`
      (v0.11.0, #277); a cut may leave islands
      standing (`Cut::islands`, `cut_<n>_island_<k>_<i>_len`) and its floor may open on a hole
      going on down, and a through hole broken by pockets and slots is one hole —
      `combined/cuts.rs::cut_along`, `with_holes`; a round or 45° chamfer on some of a rectangular plate's four bottom edges is recognised too — `top_fillet_fit` read the other way round (the bottom outline as the top's inset), checked and written like the top edges as `FilletStart1`/`ChamferStart1` with `bottom_fillet_r`/`bottom_chamfer` (v0.7.0); combined parts' mid-height step edges and holes in stacks and combined parts remain, see
      [Not recognised yet](/guide/recognition#not-recognised-yet)) the common gaps in printed
      parts: rounds or chamfers on only some vertical edges, top edges of non-rectangular
      outlines, holes in stacks and combined parts
   5. slanted parts (recognised since 6.1, kept a mesh): an import option that writes them
      aligned to the axes as a parametric part, or construction planes once the SolidCraft pin
      offers them
   6. converting bodies above `model.mesh`'s 16,384-triangle transfer budget: chunked reads or a
      larger budget, requested upstream
   7. (first step done in v0.6.0: the `revmesh-convert` package's docked **Mesh bodies**
      panel lists the open design's mesh bodies — `panel.rs` reads them from `document.inspect` —
      and converts the one picked with its **Convert** button; a body imported together with
      others is listed as not convertible; SolidCraft 0.62 has no context menu, so the panel is
      the place to offer it) discoverability and actionable reports: the convert command offered
      where the mesh bodies are, the import reached from *File › Open* where
      SolidCraft allows a plugin to take over a format, and a failed recognition naming what
      blocked it and what to try (a different unit, the convert command, a simpler export)

9. **Noise-robust, versatile reverse engineering** — the five-stage extension adopted from the
   strategy review on 2026-12-02 (reasoning, evidence and references:
   [research/reverse-engineering-strategy.md](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-strategy.md);
   concepts mapped in [Comparable tools → Concepts from the list, applied to revmesh](/guide/comparison#concepts-from-the-list-applied-to-revmesh)):
   1. noise-adaptive preprocessing (first step done in v0.9.0: every import now computes
      the dihedral-angle profile of the shared edges — flat / right-angle crease / scatter — and
      reports a `revmesh.noisy` note when the scatter share passes the noise threshold, whatever
      the recognition verdict was; the profile is report-only and feeds the dual path below):
      profile the dihedral-angle distribution of neighbouring facets
      and choose the path — clustered at discrete values (clean CAD exports) segment on raw
      normals and keep faces of one or two facets, continuous (noisy scans) use a Taubin-smoothed
      working copy for normal estimation and region growing only, with the final least-squares
      fits on the raw vertices (mesh2cad 0.11.0's dual path); plus a switchable voxel filter for
      dense scans (Detessellate's `PointPlaneSketch`), tolerance presets for CAD export / 3D-print
      STL / noisy scan with adjustable angle, projection and stitch tolerances
      (Danxtream/Mesh2CAD-Converter), and 50 µm wire healing before the constraint solver
      (Detessellate's `ConstrainAllPointOnPoint` / `SketcherWireDoctor`)
   2. automatic 3-2-1 / principal-axis alignment before recognition (Unmesh, Detessellate's
      `MeshPlacement`), the inverse rigid transform applied only through a proven host capability (10.3) — builds on 8.5:
      slanted parts are recognised since 6.1 but kept a mesh
   3. a wider analytical vocabulary and stable intersection construction (first slice done in
      v0.9.0: sphere-octant corner blends at the ends of mid-height step-edge treatments,
      verified as an octant of the step edge's own round radius and carried with it): general
      spheres (small noisy patches merged into one spherical region) and cones (normal-ray,
      algebraic and constant-normal-angle fits with robust non-linear refinement), coaxial
      cylinder-cone transitions split by the normal-to-axis angle, narrow partial fillets between
      two planes (mesh2cad 0.11.0–0.34.0), and sharp edges / circle contours from analytical
      surface intersections (plane ∩ cylinder, plane ∩ sphere, plane ∩ cone, triple-plane)
      instead of raw triangle borders — a single noisy vertex where cone and bore wall touch is
      enough to collapse a B-rep build (mesh2cad's `countersunk_plate` at 0.2 mm noise falls back
      to 16,342 facets in 2 of 3 seeds)
   4. SolidCraft-native features under the WASM budget (128 MiB RAM, 120 s deadline, 10¹¹ fuel):
      revolve (a coaxial run of cylinders, cones, ring faces and perpendicular planes as one
      half-section sketch), shell (opposite parallel faces at constant normal distance, with a
      central `shell_t`), sheet-metal flanges (constant bend radii between planar legs) and loft
      (Detessellate's `MeshCSToSplines` cross-section splines); an optional `parry3d-f64` BVH
      (and `csgrs`) for in-memory distance, raycast and intersection queries; fillets as arcs in the
      base sketch instead of late 3D fillet chains; historically proposed revmesh-convert sub-selection of single regions
      instead of whole bodies
   5. a staged fallback with an in-memory fidelity report and noise benchmarks: full parametric
      feature tree → hybrid facet body (8.2's partial recognition generalised: recognised vertices
      snapped onto the fitted surfaces, unrecognised sub-meshes kept as mesh) → diagnosed raw
      mesh, each stage reporting volume error, RMS and Hausdorff distance and the surface share
      within the tolerance, gated by mesh2cad's thresholds (volume ≤ 1 %, deviation
      ≤ max(4·tol, 0.1 mm)); CI tracks next to the real-file corpora of 8.3 (ABC, Fusion 360
      Gallery, MCB, Thingi10K samples) deterministic noise levels (0 / 0.05 / 0.2 mm Gaussian × 3
      seeds) and scan artefacts. An optional external AI edit loop (CADReasoner-style
      edit-compile-render-check with best-so-far acceptance over `solidcraft-cli mcp`, PLLM-style
      self-training on ABC) refines organic rest bodies outside the sandbox — a companion package,
      never inside the plugin

10. **Verified, editable reconstruction (peer review, 2026-12-02)** — refines item 9:
    1. baseline, bidirectional area-weighted fidelity, topology, parameter-edit and resource gates;
       unavailable validation is not success; preserve the original on failed in-place replacement.
    2. evolve existing Recognition/spec/design/report contracts into a bounded neutral ModelPlan
       and versioned ConversionReport; isolate host mapping without rewriting all recognisers.
    3. capability matrix tested against the pinned host; arbitrary rigid placement only when proven,
       otherwise preserve mesh or explicitly opt into reorientation; no rotational Move1 assumption.
    4. incremental Geometry IR with surface support, adjacency and uncertainty; local noise models,
       deterministic orientation hypotheses, scale-aware wire healing and trimmed conic intersections.
    5. candidate feature graph with measured constraints and editability tests; revolve before
       advanced features, select only valid supported plans, preserve existing parameter names.
    6. distinguish exact/approximate parametric solid, partial reconstruction, faceted solid and
       preserved mesh; residuals stay separate references unless a valid joined solid is proven —
       solid without parameters done (unreleased): a refused part goes through SolidCraft's
       `reconstruct` conversion, is checked against the mesh in the sandbox (`revmesh_core::solid`)
       and counted as `solid`, never as recognised.
    7. shell/loft/sweep after validation; multi-body done (unreleased): a file of separate bodies is
       recognised body by body into one design (`revmesh_core::bodies`), the rest converted and checked,
       all or nothing; bodies that touch and cavities stay open; sheet-metal feasibility only, no inferred
       manufacturing constants without evidence; benchmark spatial indexes before adding dependencies.
    8. optional external typed MCP plan proposals in isolated documents with deterministic
       acceptance, bounded iterations and explicit consent for external data; training deferred.

11. **General recognition mechanisms (literature survey, 2026-12-11)** — from
    [General conversion concepts](/guide/concepts); each package in the
    [backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
    (RM-033–RM-040; RM-041–RM-044 from the external analysis of 2026-12-17,
    [research](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md)).
    In progress since 2026-12-11. The historical holdout is now a regression set; new hypotheses require a fresh sealed holdout. Existing volume and rebuild gates apply to complete and hybrid solids; local partial results are reported separately.
    Status at main `ab10a87` (2026-12-11): 20 of 108 corpus parts convert (typical 7/45, held-out
    3/50 plus 1 partial, Prusa 2/6, checked 7/7). Merged groundwork (v0.11.0): bores and
    countersinks from CSG exports and inner countersink mouths (#276, #277, see 8.4) moved parts a
    stage further on both sets but flipped none. Tried and rejected: loosening the curved-wall fit
    tolerance 2–3× for walls with noisy corner rounds (about 270 typical and 550 held-out wall
    groups fit only at 2–6× tolerance) flipped 0 parts and made several held-out parts stop
    earlier, so noise is not the blocker there. Remaining blockers at that revision: typical
    curved surface 12, faces inside 8, too many silhouette edges 8, silhouette open 3; held-out
    curved surface 15, too many silhouette edges 9, faces inside 8, silhouette open 6, edge band 3,
    tilted 3. Status at main `eb0c2c0` (2026-12-17, v0.12.0): 21 of 108 convert (typical 8/45
    since the AD5X enclosure rebuilds again, held-out 3/50 plus 1 partial, Prusa 2/6, checked 7/7),
    every recognised part rebuilt in SolidCraft 0.67.0; blockers typical faces inside 14, curved
    surface 12, edge band 3, too many silhouette edges 3; held-out curved surface 15, faces inside
    12, too many silhouette edges 5, silhouette self-touching 3, tilted 3, edge band 3:
    1. host feature probes beyond RM-007/008: revolve, extrude taper, draft, mirror, sphere, torus,
       shell and sketches on placed planes, each staged through `evaluate` and recorded as
       supported/unsupported (RM-040) — done (v0.11.0, #285)
    2. silhouettes from the mesh's contour edges with a robust 2D Boolean (Martínez–Rueda–Feito,
       e.g. `i_overlay`) and line/arc segmentation (Rosin & West) before the edge limit — against
       `too_many_edges` and `silhouette_open` (RM-036) — in progress since 2026-12-11. First step
       merged (v0.11.0, #279): the split grid follows the median edge and enters each edge
       only in the cells it covers, so dense curves beside long sides split in near-linear time;
       the edge limit rose from 4096 to 65536 (with a bound on candidate pairs), and dropping
       near-collinear corners no longer straightens finely meshed arcs into chords. 8 typical and
       8 held-out parts get past the silhouettes stage, none flips yet (they stop at
       `silhouette_open` and `cuts.inside`). Second step (v0.11.0, #281): where splitting and
       chaining cannot close a silhouette (thin layers of nearly coincident facets seen
       edge-on, or more crossings than it splits), the exact union of the front-facing
       triangles' boundary loops decides (`i_overlay`, corners snapped to a quarter-tolerance
       grid and returned to the mesh's own afterwards), refused past 2^20 edge crossings or
       when a ring touches itself; against #279, 3 typical and 6 held-out parts get further
       (mostly `silhouette_open` → `cuts.inside`), none stops earlier or changes its result,
       none flips yet; line/arc segmentation remains
    3. volume decomposition: the part as its extruded-silhouette hull minus removal volumes found by
       a cell decomposition on the part's own face planes (ASV, Sakurai, Woo), each removal volume
       recognised recursively as a cut — against `cuts.inside` (RM-033) — in progress since
       2026-12-12. First step (v0.11.0): an inside piece that is no single cut along any
       axis is read in slabs along an axis between its own face levels; each slab's outline is
       the section of the outlines' intersection less the mesh's section (and less the cuts
       already found) where the piece's walls bound it (`i_overlay`), so floors facing both ways
       (overhangs) and walls meeting other features need no rule of their own; slabs with the
       same outline merge, at most 16 cuts per piece, and the slabs must bound every facet of the
       piece. A piece nothing explains that is a needle of export noise (under 0.1 mm across,
       not a flat strip, all of them under 10⁻⁴ of the volume) is left out. A piece no straight
       cut or slab explains may be a curved removal volume — a spherical bowl, say: the kinematic
       classifier fits it and the spec takes the piece's volume (closed at its rim) out exactly,
       written as a sphere cut (`CurvedCut`). Measured on the corpus: 0 flips so far — the
       remaining inside pieces are mixed curved patches that need the cell decomposition to split
       first. Second step (v0.11.0): a mixed rest piece no slab or curved fit explains is
       split into cells at its own face planes along the coarsest axis (at most 16 cells),
       facets clipped at the split planes so a spanning wall is read trimmed in each cell; each
       cell read on its own — a straight cut, slabs, or a curved removal volume; a spherical
       cell only when its ball lies in the cell's span or the out-of-span part holds no material.
       Measured on the corpus: 0 flips, no blocker changes against main. Against main
       `2b13e40`: 2 typical and 1 held-out part get past `cuts`, none stops earlier or changes
       its result, none flips yet; the next blocker there is `cuts_overlap` (slabs beside cuts
       along other axes) and pieces whose walls are not all parallel to one axis; third step (v0.12.0): cuts along one axis that the pieces read twice or nested (a
       slot's two walls, a deeper pocket inside a wider one from the same face) are joined — the
       narrower dropped or trimmed to the part beyond the wider — and cuts along the three axes
       may all cross in one place (the volume takes the shared part back by inclusion-exclusion);
       a slab whose section changes along another outline's slanted or curved face is read as
       the union of its sections through it, and runs of such slabs as one cut, wherever the mesh
       holds no material inside the union. Against main `b1d9a59`: `cuts_overlap` 2 → 0 typical
       and 1 → 0 held-out, 2 held-out parts get further (to `holes_and_arcs` and `edge_bands`),
       1 held-out part stops earlier (two coincident cuts it was read with contradicted its own
       end faces), none changes its result; most pieces left in `cuts.inside` have walls all
       parallel to one axis, so the next blockers are the check after the cuts and bosses
       standing inside a pocket; fourth step (v0.12.0): a piece of floors or ceilings alone (its
       walls lie on the outlines' sides) is read in slabs too — its removal volume runs on to the
       box's face, stepping at the mesh's faces and the outlines' sides across the axis over it,
       through every slab section overlapping the one its ends bound — and a cut along one axis
       only explains a piece it spans along that axis (walls running on past it are another cut's).
       Against main `f7d4ac4` with #301: 1 typical and 1 held-out part get further (to `edge_bands`
       and `holes_and_arcs`), none stops earlier or changes its result; of 300 random voxel parts
       34 more are recognised as combined, all rebuilt in SolidCraft 0.67.0; fifth step
       (v0.13.0): blind removal volumes with a curved roof or floor — a horizontal round slot
       breaking out of the bottom, a round groove out of the top, both stopping inside the part.
       Their round walls are set aside as curved walls, so each flat end is a piece of ends alone
       whose cut runs on to the box's face; two such runs along one axis facing each other with
       nesting outlines are now the two ends of one cut and stop at each other (the outline
       holding both ends' silhouettes), and a rest piece the cuts found so far already bound (an
       end face the exporter split) needs no cut of its own. Measured on a new blind family
       (`scripts/blind-parts.py --families terrace`: nested and side-by-side pockets, stacked
       tiers, tunnels, grooves, arched slots): stepped roofs were already read (all nested,
       side-by-side and stacked parts); with this step seeds 101/202/303 go 51 → 57, 100 → 103,
       93 → 99 and the fresh seed 9090 (terrace, box, lathe) 212 → 221 of 238, none lost, all 24
       new parts rebuilt in SolidCraft 0.67.1. Corpus unchanged: its `cuts.inside` pieces are not
       curved roofs but terraces with export noise (floors 2 µm apart, doubled inner walls),
       pin tips and bosses in pockets. Measured again (v0.13.0) after this step: blind arched
       slots (a round roof over a rectangular slot) are mostly read already (5 of 7 blind ones on
       seeds 101/202/303, the other 2 stop at `cuts.inside`); a new blind family
       (`--families bowl`: spherical dimples in a face, dimples in a pocket's floor, ball-end
       holes, through holes under a spherical seat, a dimple across an edge) is read for 1 of 120
       parts, and switching `curved_cuts` or `cells` off changes none of the 240 terrace and bowl
       parts: a ball's facets never reach the cuts stage — top and step bands, bores and tapers
       take them, or the faces gate refuses them as tilted; sixth step (v0.13.0): concave
       spherical patches are set aside before the bands, bores and silhouettes — a patch of
       facets facing along no axis whose corners all lie on one fitted sphere, bending both ways
       (a coarse cylinder's corners lie on a sphere too), every facet facing its centre, its rim
       on at most one face plane per axis, and the rest of the ball meeting no other face — and
       each becomes a sphere cut with the ball's analytic volume within those face planes (a
       coarse patch shows in the volume gate); the silhouettes still see the patch, so a ball's
       mouth is no opening. Blind seeds 101/202/303 (all four families) go 327 → 403 of 474,
       none lost, all rebuilt in SolidCraft 0.67.1: dimples 25/25, pocket-floor dimples 28/28,
       edge dimples 23/26; corpus unchanged. Open: balls meeting a bore (ball-end holes,
       spherical seats), whose rim lies on a cylinder. Seventh step (#326): a leftover piece
       that bounds material, not removal — its closed signed volume positive, its facets facing
       out of the solid — is a boss or pad standing in a cut's volume and is absorbed as an island
       of that cut: the cut splits along its axis at the piece's ends and the piece's footprint
       (the silhouette of its ends) is the island of the slab it spans; cuts leaving different
       islands never merge. Measured on the corpus (101 parts, typical/holdout/prusa): 0 flips,
       0 regressions — the corpus's bosses weld to their pocket floor and the slab reader already
       reads them; the new reader covers the unwelded case (a treated floor rim set aside as a
       band between boss and floor), pinned by unit tests at the cut reader and behind the
       `bosses` ablation switch.
       Pocket-floor and cavity-ceiling chamfers and fillets (v0.13.0, #333, #338) have fixtures
       checked for rebuild and after dimension edits in SolidCraft 0.68.0. The remaining
       `cuts.inside` blockers are still open.
    4. blend suppression: constant-radius rolling-ball strips (cylinder, torus, sphere corners)
       found by curvature and tangency, removed to a sharp core that the existing readers recognise,
       and written back as fillet/chamfer chains (Zhu & Menq, Kós–Martin–Várady) — against
       `curved_surface` where the residue is a blend, and `edge_bands` (RM-034) — detection,
       plane–plane sharp core and fillet write-back done (v0.11.0); axisymmetric ring blends and
       stable edge names for the written blends done (v0.12.0, #296, #298); pinched notches and
       coarse boss walls done (v0.12.0); ring-blend fallback without the rings done
       (v0.12.0); unevenly meshed rounded hole rims in the ring core itself done (v0.13.0);
       rims of straight and round sides (rounded outlines, pocket and window mouths, pocket
       floors) done (unreleased, `rim_core`, `research/rim-blends-2026-12-27.md`): three corpus
       parts more; open: chamfers meeting in a ridge on thin walls, blends on slanted walls, slanted
       axes (see the current priority table)
    5. kinematic surface classification by line geometry (Pottmann et al.): rotational,
       cylindrical/extruded, spherical and helical regions with their axis in closed form, feeding
       revolve, turned moves and placed sketch planes — against revolved `curved_surface` parts and
       `tilted` (RM-035) — classification done (v0.11.0, #287), used for spherical cuts (11.3);
       whole-part lathes written as one revolve done (v0.12.0); revolve as a feature inside a
       part, turned moves and placed sketches stay open
    6. one shared segmentation for all readers: hybrid variational shape approximation and
       multi-model fitting (VSA, Wu & Kobbelt, Attene et al., PEARL, Progressive-X) with an MDL
       score, growing the surface IR slice by slice (RM-037)
    7. design-intent relations: GlobFit-style parallel/coaxial/equal-radius detection,
       constraint beautification, symmetry and regularity detection written as mirror, pattern and
       shared parameters (RM-038)
    8. bounded search over Boolean combinations of recognised half-spaces (Shapiro & Vossler,
       Buchele & Crawford, InverseCSG, Szalinski) for candidate selection (RM-039)
    9. residual-driven piece dispatch: every piece `cuts.inside` leaves is offered to each existing
       reader (lathe, ring blends, plate/prism, kinematic classes), the residual recomputed after
       each piece taken, each step checked on the whole model (PS-CAD's control loop, without its
       network) — against `cuts.inside` (RM-041) — step 1 measured (v0.12.0, 2026-12-18,
       [research](https://github.com/stritti/revmesh/blob/main/research/piece-dispatch-2026-12.md), `examples/piece_dispatch.rs`): of the 70 pieces 25
       `cuts.inside` parts leave unexplained, the existing readers take 2 and no part would flip;
       two thirds cannot be closed into a solid without a 3D boolean (their rims lie on curved or
       faceted hull faces) and none is one kinematic surface. The loop (step 2) is not built; it
       waits for a reader of mixed curved removal pieces
    10. parametric surface share and ablation: the share of each part's surface written
        parametrically, reported next to the rate (per part, and over each set as a mean of
        the parts and area-weighted; never at the cost of fidelity), and every mechanism measured alone
        (leave-one-out on all corpus sets and the blind generators: rate, stage, surface share,
        fidelity, parameter edits, time, peak memory) — measurement for all of item 11 (RM-042) —
        done (v0.12.0): `surface_share`/`area`/`core_share` in `corpus/results.json`, the
        baseline and the PR comment, off switches in the measurement examples only
        (`revmesh_core::ablation`), blind SolidCraft-built parts (`scripts/blind-parts.py`) and the
        runner (`scripts/ablation.py`, one fresh seed per experiment). First run 2026-12-18
        ([research](https://github.com/stritti/revmesh/blob/main/research/surface-share-ablation-2026-12.md)): share = rate plus partial parts on the
        corpus; lathe, lathe holes, slabs, ring blends, sharp core and pinched notches each lose
        parts when off; `curved_cuts` and `cells` show no effect (no blind part has their
        features yet); ring blends also spoil four blind parts that convert with them off — a
        fallback without them is done (v0.12.0): all four convert, blind 65 → 69 of 78

12. **Geometry-guided feature search (2026-12-20, planned)** — an experimental second
    reconstruction path, reusing existing readers as local feature proposers. See
    [Feature search](/guide/feature-search). All nine slices are planned; the section
    probe is measurement only, not a CAD conversion.
    1. Occupancy/residual score with positive and negative masks (RM-045) — the native scorer is
       `revmesh_core::occupancy` (measurement only, not in the plugin's import path).
    2. Adaptive direct sections, analytic profiles and contour tracks independent of a hull
       (RM-046) — the native tool is `revmesh_core::sections` (measurement only, not in the
       plugin's import path).
    3. Typed feature proposals and bounded iterative search with staged host validation
       (RM-047) — the first bounded greedy loop is `revmesh_core::search` (measurement only, not
       in the plugin's import path) — the staged host rebuild is wired now (RM-047): every
       fast path refused, the import writes the search's accepted assembly as one parametric
       history through the same staged self-check as any recognised design, gated on the
       assembly covering the mesh (IoU ≥ 0.99, ≤ 1% missing and excess); the fast-path corpus
       comparison and the WASM budget of the integrated search remain.
    4. Graded valid partial results, reference preservation and separate editability measures (RM-048). The contract is `revmesh.outcome/2` (`revmesh_core::outcome`): one classification of full / complete hybrid / local partial / approximate / mesh / unchecked with the evidence it was decided on, in the report and the corpus accounting alike, plus the sealed evaluation track `corpus/sealed-holdout.json` (`scripts/corpus.py sealed`, aggregate only).
    5. Thin-wall and shell hypotheses with native or equivalent editable plans (RM-049) —
       the native layer is `revmesh_core::shell` (`shell_hypotheses`, `thin_walls`; measurement only, not in the plugin's import path): event-aware paired
       surfaces from the adaptive sections, a typed hypothesis with the measured thickness, the
       open ends and the equivalent plan of floor plates plus ring — each piece gated on its own
       per-level profile check and scored by the occupancy scorer; walls below a caller's floor
       are negative evidence. The host-side shell rebuild with wall/base edits and the plugin
       wiring remain.
    6. Bounded beam search and feature ordering, only if greedy search leaves a measured gap
       (RM-050) — the native ablation is `revmesh_core::beam` (`beam_search`, `compare`;
       measurement only, not in the plugin's import path): the same bounded candidates as the
       greedy, `width` partial assemblies per step ranked by measured occupancy `IoU` (width
       one is exactly the greedy), reporting the marginal `IoU` benefit, both run times and the
       beam's measured cost. Feature reordering and the corpus-wide comparison remain.
    7. External reference comparisons and licensed, more diverse benchmark tracks (RM-051) —
       the protocol is in place: the identical fixture track `cargo xtask fixtures`
       (`research/reference-fixtures.json`, generated, CI-checked), the measured run
       `scripts/reference-bench.py` (`revmesh.reference-results/1`), and the pinned
       rights/versions in `research/external-references.md`. Running the external references
       themselves and publishing the metrics remain.
    8. Generalised swept features from tracked sections, if supported and measured (RM-052) —
       the first slice is native (`revmesh_core::revolve`; measurement only, not in the
       plugin's import path): revolve hypotheses from the tracked sections — a contiguous run
       of circular levels, the radius profile piecewise-linear between events and anchored by
       the mesh's vertex clusters at each event, an optional coaxial bore, and the native
       rebuild (`synth::revolve`) scored by the occupancy scorer. Writing the revolve feature,
       curved-path sweeps, multi-section lofts and dominant-plane/cylinder frames remain.
    9. Optional external learned candidate generator (extends RM-031/032; no AI inside WASM).

The historical in-place converter (7.7, [issue #70](https://github.com/stritti/revmesh/issues/70))
was released in v0.5.0 and is no longer distributed since v0.10.0. SolidCraft's native
`mesh.convert` is a different workflow: see [Use](/guide/use#converting-a-mesh-body).
Its solid conversion does not promise a revmesh-style feature history.

Contributions are very welcome: bug reports, STL files that import badly, recognisers, docs.
Start with [CONTRIBUTING.md](https://github.com/stritti/revmesh/blob/main/CONTRIBUTING.md).
