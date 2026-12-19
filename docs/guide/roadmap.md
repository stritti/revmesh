# Roadmap

**Illustrated strategy paper (PDF):** [English](/downloads/reverse-engineering-strategy.en.pdf) · [Deutsch](/downloads/reverse-engineering-strategy.de.pdf).

Done items carry their release tag (`vX.Y.Z`); work not yet assigned to a release is marked
**unreleased**. Entries for v0.13.0 follow [release PR #323](https://github.com/stritti/revmesh/pull/323);
published packages are listed under [GitHub Releases](https://github.com/stritti/revmesh/releases).

## Peer-reviewed execution order (roadmap 10)

The existing item 8 corpus work remains a parallel product priority; item 9 retains its stable IDs.
The following gates precede new broad recognisers. No item below is marked shipped.

**Prioritisation criterion** (Stephan, 2026-12-17): the goal is the highest possible conversion
rate on real models — parts that convert *and* rebuild in the pinned SolidCraft. Open work is
ranked by how many corpus parts its blocker stops (typical and held-out together), and only
general mechanisms count: no rule that fits a single part.

1. P0 — 10.1: baseline current recognition and actual host rebuilds; strengthen fidelity and
   transaction gates before expanding recognition. The baseline is pinned in `baseline.json`
   (`scripts/baseline.py`, checked in CI, v0.9.0). The fidelity gates are strengthened
   (v0.9.0, RM-003): `check_rebuild` measures and gates the surface deviation in both
   directions, and an equal-volume wrong-hole fixture proves the volume gate alone is not enough.
   The transaction gate is pinned by tests (v0.9.0, RM-022): the convert plan is pure and
   all-or-nothing — one delete of the import feature, then the adds in dependency order — so one
   `plugin.run` transaction is one undo step, refusals write nothing, and every solid-modifying
   step is scoped to the selected body only (non-selected bodies and shared-import dependencies
   covered by plugin-test fixtures). On the pinned host (v0.10.0, RM-022):
   `cargo xtask check` now also proves a failed write leaves nothing written and the input
   untouched, and that a single `edit.undo` after a successful `timeline.delete` restores the
   deleted feature and its volume.
2. P0 — 10.2: versioned report, bounded CAD-neutral model plan and thin adapters for both plugins.
   The versioned report is done (v0.9.0, RM-002): `details` with schema `revmesh.report/1`,
   explicit `null` metrics and pinned `revmesh.*` codes, round-trip tested. The model plan's
   vertical slice is done (v0.9.0, RM-005): `plan::ModelPlan` (schema `revmesh.plan/1`)
   maps a recognised plate and emits the identical design and parameter names as the direct path,
   proven by test. The plate adapter is in place (v0.9.0, RM-006): the shared import path —
   both plugins use it — routes plates through the plan, so no host-specific recognition logic
   remains there; the other recognition kinds follow with their adapters. The parameter-rebuild
   gate is strengthened (v0.10.0, RM-024): `cargo xtask check` now rebuilds the edited
   design on the pinned host after bumping a driving parameter, exports the rebuilt part and
   re-recognises it — every plain hole's position and diameter must still match the edited
   design's resolved `hole_<i>_*` values (pattern-generated holes stay pinned by the native
   expression tests).
3. P0 — 10.3: host capability probes (placement, evaluate, rollback, native features); preserve
   original pose by default. Explicit reorientation (8.5) is a different operation. The evaluate
   side is probed (v0.9.0, RM-007): the sandbox self-check runs all five `evaluate`
   commands on the staged design and records each in the report's `details.probes` (schema
   `revmesh.probe/1`), unsupported operations explicit with the host's answer. The placement probe
   is in too (v0.9.0, RM-008): `details.probes.placement` records whether a `move` can
   turn a body. Since the design format upgrade to `solidcraft/84` (v0.11.0) the probe uses
   the host's own fields (`rotate_axis` + `angle`; the earlier `rotation` field was one the host
   ignores) and measures that the staged plate really turned: SolidCraft 0.62.0 answers
   supported. Writing slanted parts with a turned `move` is the next step; until then they keep
   pose-or-refuse (the mesh is kept) and the import's `align` option stays the separate,
   explicitly tested reorientation; rollback probes remain open.
4. P1 — 8.4 / 8.2: continue corpus-driven mid-height rounds/chamfers and safe partial recognition.
   Top/bottom edge chamfers at **any angle** (not only 45°) are recognised now (v0.10.0, roadmap 8.4):
   the band verification takes the strip plane's own angle (5°–85° from the face) and the design emits the
   two legs (`distance`/`distance2`); volume and 45° behaviour unchanged, tested at 60° end to end.
5. P1 — 11: general recognition mechanisms from the literature survey of 2026-12-11
   ([General conversion concepts](/guide/concepts), RM-033–RM-040), aimed at the measured top
   blockers (`curved_surface`, `too_many_edges`, `inside`) and measured on the held-out set, never
   by per-part rules: host feature probes first (11.1), then contour silhouettes (11.2), volume
   decomposition (11.3) and blend suppression (11.4). The host feature probes (11.1, RM-040) are
   done (v0.11.0): revolve, extrude taper, draft, mirror, sphere, torus, shell and placed
   sketch planes are each staged as a minimal design and opened with `document.inspect`, recorded
   supported/unsupported/unknown in `details.probes` (probe schema `revmesh.probe/2`); all eight
   build on SolidCraft 0.62.0. Blend suppression (11.4, RM-034) first slice done (v0.11.0):
   `blend::classify_blends` detects tangent constant-radius strips and the sharp core, and the
   refusal detail names them. Second step done (v0.11.0): `sharp_core::sharp_core` maps
   every plane–plane rolling-ball blend (edge rounds convex and concave, corner balls, mitres where
   two rounds turn a corner, rounds running out on an end face or into a wall) onto its sharp core
   by the ball's central projection (Zhu & Menq 2002, Kós–Martin–Várady 2000); a part no other
   recogniser takes is recognised on that core and written with one `Blend<n>` fillet per radius
   (`blend_r`), edges picked by their midpoints. Gates: the round must run along its whole edge,
   and the core's volume less the fillets' must match the mesh within 1 %. SolidCraft-built test
   parts rebuild exactly in 0.63.0; the corpus is unchanged (typical 7/45, holdout 3/50, no
   regressions), since its curved residue is rounds and chamfers around arcs (torus and cone
   bands) that this plane–plane step leaves alone. Third step done (v0.12.0): `ring_core`
   maps the rotationally symmetric blends — a round (torus band) or chamfer (cone band) where a
   face perpendicular to a world axis meets a cylinder round it: hole rims, boss feet and boss
   tops, convex and concave — onto the sharp circle in meridian coordinates (the same central
   projection, in the (ρ, h) half-plane), before the plane–plane step; they are written back as
   `Blend<n>` fillets and `BlendChamfer<n>` chamfers (`blend_chamfer`) picked on the sharp
   circle. Gates: every band corner on the quarter circle or chamfer segment, the band a closed
   ring bordering only the face and the cylinder, every mapped facet facing its surface, and the
   Pappus volumes within 1 % of the mesh. The new fixture `ring-blends.stl` (an L bracket with a
   rounded and a chamfered hole and a hole rounded at both ends) rebuilds exactly in SolidCraft
   0.67.0, also with changed radii. On the corpus it finds ring blends in 15 of 45 typical and 9
   of 50 held-out parts, every core closed and within 0.01 % of the mesh volume, but flips none
   (typical 7/45, holdout 3/50, no regressions): their cores still stop at `cuts.inside`, boss
   readings or curved residue. Open: rings that end on other blends (a slot's rounded rim, an
   outline corner with a top-edge round) and rings on slanted axes. Unevenly meshed rounded hole
   rims done (v0.13.0): SolidCraft strips a rim's torus unevenly (a step up to 3.6 times the
   median), and the sharp rim took its corners from those strips, so the plate's round-hole test
   refused it; the ring core now splits every step on the sharp circle longer than 1.5 times the
   median into steps about the median's length (on the circle, both facets fanned from their third
   corner, none turned over). The three blind parts that needed the fallback for it (box-026,
   -029, -036 of seed 499983750) now keep their rims as ring blends; blind rates unchanged
   (499983750: 69/78, 471616920: 64/75, fresh 902211537: 68/77), the fallback is never taken on
   them any more. Corpus unchanged (all 108 rows identical).
   Ring-blend fallback done (v0.12.0): a part whose ring core the recognisers refuse is tried
   again with its rings left in the mesh (after the lathe, so other parts do not pay for it), and
   the plugin re-imports a design with ring blends the app cannot rebuild without them; blind
   parts (seed 499983750) 65 → 69 of 78, a fresh seed (471616920) and the corpus unchanged.
   Pinched notches and coarse boss walls done (v0.12.0): where two rounds meet in a mitre over a
   sharp edge, the notches they leave in the two end faces touch at the corner, and the plane–plane
   step now traces each notch loop on its own face there; facets of no area that closed zero-width
   notches go into the facet across their longest edge (no T-junction left for the readers); and a
   boss whose rounded foot or top a blend step took off reads although its wall is meshed coarser
   than the round (wall edges bow in by their own chord, the top falls short of the circle by its
   own). New fixtures `pinched-notches.stl` and `boss-rounds.stl` (SolidCraft 0.67.0). On blind
   SolidCraft-built test parts (boxes with random edge rounds and holes, never tuned on) the rebuilt
   parts rise from 35 to 43 of 50 and from 30 to 35 of 40 on a second batch, none lost; the corpus is
   unchanged (21/108), its blocked parts stop before the blend step. Stable edge names for the blends
   done (v0.12.0): the importer stages the core up to the first blend, lists its edges with
   `model.edges` and names each picked edge with the host's own name (`edge_names::name_picked_edges`,
   exact or nothing), so a parameter change keeps the fillets and chamfers on their edges — on the
   rounded test box a changed size kept all twelve rounds, where pick points alone lost four. Kinematic
   surface classification (11.5, RM-035) first slice done (v0.11.0):
   `kinematic::classify_kinematic` gives the tilted
   residue's class — rotational, extruded, spherical or helical — with axis and residual,
   vertex-refit before acceptance, and the refusal detail names it. Whole-part lathes done
   (v0.12.0): a part that is one profile turned about a world axis is written as a sketch of its
   meridian and one `revolve` (`recognize::lathe`); the profile is read through the mesh's own
   vertices along a plane cut through the axis, refitted (lines square to the axes, rounds tangent),
   and checked against every vertex and edge and the volume. Blind SolidCraft-built lathes (random
   stepped profiles, bores, chamfers, rounds, any world axis, never tuned on): 129 of 130 rebuilt
   in four batches, a fresh last batch 40 of 40 (main: 18 of the first 50, as extruded circles); ten near-lathes (cross hole, flat, pin, slot, 12- to 48-gon
   prisms) are not taken for lathes. Corpus 21 → 22/108 (the eibos plug), none lost; the plant-pot
   saucer has a flat on its rim and stays a mesh. Lathes with straight round holes through them done (v0.12.0, issue #290): bolt holes on a pitch circle and cross holes at any angle about the axis (through a bore or through a solid axis) are set aside as concave cylinder patches, the profile is cut where no hole is, and each hole is written as a `cylinder` cut after the revolve (`recognize::lathe_holes`); rims stay checked on the profile, so a blind hole is refused. Blind SolidCraft-built drilled flanges: a fresh batch 37 of 37 valid parts rebuilt, 20 of 20 near-misses (blind holes, flats) refused, none wrongly taken; the issue's part rebuilds; corpus unchanged (no drilled lathe in it). Facets within 0.5° of an axis now count as facing
   along it (`along_axes`): no flips, two held-out parts get further. The lathe is tried right after the prisms (v0.13.0): before the slower recognisers, the 27k-facet `lathe-holes` fixture imports in 3.6 s instead of 32 s in the plugin; corpus unchanged, five blind lathes the blended core read as profiles are now revolves that rebuild. In progress: volume decomposition (11.3, RM-033) since
   2026-12-12; contour silhouettes (11.2, RM-036), worked on since 2026-12-11, are parked behind
   it (see (d) below); the low-curvature groundwork before them is merged (v0.11.0, see item 11).
   Runs next to 8.4. Order within item 11 (agreed 2026-12-17, by blocked parts on main
   `eb0c2c0`): (a) 11.3's next blockers — the check after the cuts and bosses standing inside a
   pocket — since `cuts.inside` stops 14 typical and 12 held-out parts and also the ring-blend cores
   already found in 15 typical parts; (b) 11.4's remainder — rings ending on other blends (the
   pinched notch is done); (c) 11.5 from classifying to writing, as a whole-part
   lathe recogniser first: measured on `1366f24` ([curved residue](https://github.com/stritti/revmesh/blob/main/research/curved-residue-2026-12.md)),
   what the faces gate refuses in the 32 parts stopped there is small (median 0.6 % of the
   surface, in 10 parts a few stray facets), nowhere one revolve, and every part's next blocker
   is `cuts.inside` or a silhouette. Of the two whole-part lathe candidates, the Eibos filament
   dryer plug rebuilds; the plant-pot saucer remains a mesh. Revolve as a feature inside the
   combined recogniser waits until those blockers are cleared; (d) 11.2's line/arc segmentation, parked behind 11.3 (measured
   2026-12-17 on `a902249`): the `too_many_edges` silhouettes (3 typical, 5 held-out) are
   long loops of real jagged geometry (knurls, zigzag contour generators on remeshed curved
   surfaces), not dense tessellation — thinning them within 0.25–4 tolerances removes about 5 %
   of their edges; with every silhouette limit lifted they pass at up to 50 s and 1 GB per part
   (the plugin has 128 MiB), and of all 14 parts stopped at the silhouettes none is recognised
   even with self-touching outlines let through: 9 stop next at `cuts` (11.3), 3 at
   `holes_and_arcs` (one a stepped lathe, 11.5), 2 stay `silhouette_not_one`. 11.2 resumes once
   11.3 takes those parts' cuts. An external research analysis (2026-12-17, checked against these
   measurements in [external analysis](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md))
   changes no rank: its P0 feature suppression is 11.4 (built, 0 corpus flips because the parts stop
   earlier) and its P0 global primitive optimisation and constraint graph are 11.6/11.7 (no recognised
   part fails on inconsistent faces; every one rebuilds). It adds (e) 11.9, residual-driven piece
   dispatch (RM-041) — 11.3's removal pieces offered to every existing reader, measured before it is
   built — right after (a), and (f) 11.10, the parametric surface share next to the rate with an
   ablation run per mechanism (RM-042), which judges all other items. Both measured 2026-12-18:
   11.9's existing readers take 2 of 70 unexplained pieces and flip no part, so its loop waits;
   11.10's ablation is in place and found a ring-blend fallback as the first lever (done, v0.12.0: blind 65 → 69 of 78, corpus unchanged). Persistent homology (RM-043)
   and differentiable CSG (RM-044) are P2 research, waiting for a scan corpus or a measured need.
6. P1 — 10.4 / 9.1–9.3: incremental surface IR, robust fitting, alignment and trimmed intersections. First slice done (v0.10.0, RM-009): `surface::segment` groups facets into bounded plane and cylinder regions (`SurfaceIr`, each region referencing exactly its facets); built on demand, the legacy recognition path is unchanged.
7. P1 — 10.5 / 9.4: infer plausible design intent and test parameter edits; revolve first if supported.
8. P1 — 10.6 / 9.5: graded fallback and actionable reports for both entry points. First slice done (v0.10.0, RM-021): a combined refusal at the cuts stage or later carries the sharp core, and the import writes it as a parametric design with a `revmesh.partial` note (no mesh body, so nothing overlaps). Feasibility check of general partial recognition (2026-12-17, [research](https://github.com/stritti/revmesh/blob/main/research/partial-recognition-2026-12.md)): the core plus the mesh residue as converted-mesh booleans builds in SolidCraft 0.67.0 for only 9 of the 87 parts kept as meshes (38 reach a core, 27 of those cores rebuild, the rest fail in SMLib booleans on shared faces), reproduces a median 49 % of the surface and leaves holes and pockets frozen — no rate lever, not pursued. Next: rebuild-gate the approximate core and measure a piece-level partial inside `cuts`; the surface-share metric next to the rate is done (11.10, v0.12.0).
9. P2 — 10.7: shell, loft, sweep, multi-body; sheet metal only after feasibility study. First slices done (v0.11.0, detection only — nothing is written to the design yet): `mesh::components` splits a mesh into its bodies and `recognize::classify_components` reports each (RM-026); `shell::classify_shell` finds a constant-thickness hollow part and its openings (RM-027); `loft::classify_loft` finds a two-section loft with ruled sides along a world axis (RM-028); `sweep::classify_sweep` finds a profile swept along a straight oblique path (RM-029). Open: wiring them into the report, writing the features, multi-section lofts and curved sweep paths.
10. P3 — 10.8: optional external MCP candidate generator; no model training commitment.

See [implementation backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
for dependencies and acceptance tests. The older open-point inventory below remains useful for
scope and measured corpus evidence; its order is superseded by this execution order.

## Open points, prioritised

Reprioritised on 2026-11-30 from a product review of both plugins (item 8): what makes an
imported part worth editing and how many real parts are recognised now comes before more curve
kinds and larger files. Extended on 2026-12-02 with the findings of the reverse-engineering
strategy review (item 9, full reasoning and references in
[research/reverse-engineering-strategy.md](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-strategy.md)):
noise-adaptive preprocessing with automatic axis alignment, a wider analytical vocabulary, native
features under the WASM budget, and staged fallbacks with noise benchmarks.

1. **Design intent in the parameters** (roadmap 8.1): done (v0.6.0) for plates,
   outlines, stacks and combined parts — holes, slots, bosses, pads, pockets and cuts are
   written as expressions on the part's base parameters, and the move follows the base.
2. **Partial recognition instead of all-or-nothing** (roadmap 8.2): unknown openings right
   through a part — including stepped ones across an intermediate shoulder — and a round along
   the top edge (the flat mending plate), are cut from the mesh's facets on a parametric part
   (v0.6.0); top/bottom pockets (recesses that do not go right through) are plugged as
   openings too (v0.10.0); unknown bosses, other non-through regions, bottom-edge rounds,
   other axes and the convert command still turn the whole part into a mesh.
3. **Measure the recognition rate on real files** (roadmap 8.3): the rate on the Printables
   corpus is tracked in CI (the `recognition rate` job runs
   `cargo run -p revmesh-core --example recognition_rate -- plugin/revmesh/tests/printables` and
   prints it per file and per refusal reason; today all seven fully recognised, v0.10.0);
   the same job measures six CAD-exported Prusa MK3S parts, mesh2cad's
   real-parts set, downloaded by `scripts/corpus.py` (GPL-2.0, not vendored): today
   two of six recognised (the belt idler since item 4: tapers, nut traps, engraved text), the
   other four stopped first by faces along no axis: 45° bed-side chamfers along outline edges
   (three parts: an arc notch, a hexagon trap open to the side, all round the outline), then a
   slanted corner clip (one) and a segmented extrusion with embossed text (one), no part on a
   single gap (v0.6.0). A third set, 45 typical printed parts chosen by search on
   Printables (CC0 / CC BY, downloaded by `scripts/corpus.py`, see
   `research/printables-corpus.md`), gives the order of the recogniser work below: 7 of 45
   convert in v0.11.0, 8 of 45 on main `eb0c2c0` since the Flashforge AD5X enclosure rebuilds
   again (v0.12.0; the modular enclosure's bar since a box rounded all over is written along
   X or Y too, v0.9.0). The corpus records per part how far the combined recogniser gets
   (`stage` and `blocker` in `corpus/results.json`, the furthest of its attempts, and every PR's
   corpus comment lists the parts that got further): of the 41 kept as meshes in v0.11.0
   (main `6dd3a4e`, 17 of 58 recognised overall), 17 stop at cuts inside the outlines
   (14 `reason.combined.inside`, 2 overlapping cuts, 1 too many inside pieces), 14 at faces tilted
   to every axis (13 named as a cylinder of any axis, sphere, cone or torus via
   `reason.combined.curved_surface`, RM-017, 1 tilted), 5 at the edge-band check, 4 at
   silhouettes (3 too many edges, 1 self-touching) and 1 at a single extrusion. On main
   `eb0c2c0` (2026-12-17, v0.12.0) 41 of 58 are still meshes: 17 stop at cuts inside the
   outlines (16 `reason.combined.inside`, 1 too many inside pieces, no overlapping cuts any more),
   14 at tilted faces (13 curved surface, 1 tilted), 5 at the edge-band check, 4 at silhouettes
   and 1 at a single extrusion.
   The rate counts what the user gets: `corpus.py results` rebuilds every recognised part with
   `solidcraft-cli run` and only a design SolidCraft builds within `cargo xtask check`'s gate
   counts (`rebuild` in `corpus/results.json`); 17 of 58 recognised, all 17 rebuilt in the
   pinned SolidCraft 0.67.0 (the Flashforge AD5X enclosure since a cut's corners and sides lying
   in another outline's face are pushed out where the part holds nothing, and a cut read from a
   floor that leaves part of that floor over material uncut is read in slabs instead (v0.12.0);
   the nylock spacer tool after cut sides in the part's own wall are pushed out and round
   ends written as arcs; the shelf bracket since a combined part's windows keep rounded corners as
   arc sides, a top or bottom chamfer runs round a window's rim too, carried sides may mitre at a
   sharp corner, and a bore through an inner wall runs from one opening into another; the servo
   mounting plate since pockets round a round hub are one cut with the hub as island, a cut's
   round sides may be chords of a curved wall, and cut corners on a round rim are pushed off it,
   v0.11.0).
   Every part has a chain of blockers, so the recogniser work goes part by part; the five other near misses
   without curved surface each need a larger new piece (pockets with rounded inner corners,
   stacked outlines with a hole inside, 45° faces inside the outlines).
4. **Real-world feature gaps** (roadmap 8.4): outlines with only some corners rounded, holes
   right through a boss, countersinks through the whole plate, bosses on the bottom face, 45°
   chamfers on the mouths of a combined part's holes (the most common gap in the Prusa parts,
   item 3), holes right through a stack, circular arc sides in combined parts' outlines and 45°
   tapers under a combined part's blind hole floors (mesh2cad's `chamfer_in`), nut traps
   (a pocket over a hole), cuts with islands (engraved text) and holes broken by pockets are
   done (v0.6.0–v0.7.0); a round or 45° chamfer on some of a rectangular plate's four top
   edges and on some of its four bottom edges is recognised as well, and a round or 45°
   chamfer on some of a combined part's top and bottom edges (the Z outline's sides at the top
   and at the bottom, with sphere octant blends at corners rounded with the same radius) is
   recognised too (v0.7.0); a round or 45° chamfer on a combined part's mid-height step
   edges (a horizontal edge of the sharp part at 0 < z < size[2], where a step's floor meets a
   wall) is recognised as well and written as a fillet/chamfer of that edge (v0.9.0); a top
   or bottom round or chamfer also runs round the rims of pockets opening on that face and
   the islands standing in them, written as a second fillet/chamfer of the same size whose
   edges the host names from their pick points (v0.12.0) —
   roadmap 8.4 is done for plates' and boxes' top and bottom edges, for combined parts' top and
   bottom edges, and for combined parts' straight mid-height step edges; where such a treated
   step edge ends at a vertical edge of the part, the sphere-octant corner blend is recognised
   with it (v0.9.0, roadmap 9.3's first slice). What remains of 8.4 is treatments on
   edges slanted in plan and doubly curved blends (16 of the 42 unrecognised corpus parts stop
   there first, item 3); those need the wider analytical vocabulary of 9.3, well ahead of
   splines.
5. **Slanted parts as an aligned parametric part** (roadmap 8.5): done (v0.8.0) — the
   import's **Align slanted parts to the axes** option (`align` in the dialog) writes a slanted
   part — a prism (recognised since 6.1) or a combined part found in the principal frame
   (9.2, `Recognition::SlantedCombined`) — as a plain Z plate/profile or intersection of
   extrusions translated to where its corner was, reported as `revmesh.aligned`; without the
   option the mesh is kept as before.
6. **A whole closed curve that is no circle or ellipse in one run** (a coarse squircle read as
   one loop), and **curved sides too rough for one spline within the tolerance**, in outlines
   and cut-outs: still mesh-only — see
   [Not recognised yet](/guide/recognition#not-recognised-yet). Arc sides became parametric
   (roadmap 5.2), full ellipses did too (v0.5.0, roadmap 5.2), and any other curve a
   spline holds within the tolerance became a spline side as well (v0.6.0, roadmap 5.2);
   these two are what is left of the curve gap in reworkable sketches (item 5).
7. **Converting bodies above 16,384 triangles** (roadmap 8.6): the convert command refuses them
   because of `model.mesh`'s transfer budget; needs an upstream change in SolidCraft.
8. **Discoverability and actionable reports** (roadmap 8.7): the convert command is now offered
   where the mesh bodies are (the **Mesh bodies** panel, v0.6.0); *File › Open* keeps
   SolidCraft's own STL import, and a failed recognition says why but not what to try next.
9. **A higher recognition ceiling beyond the lossless facet merge** (roadmap 7.4's remainder,
   [research/large-files.md](https://github.com/stritti/revmesh/blob/main/research/large-files.md)):
   files up to 64 MiB now import and meshes up to 500k triangles are simplified losslessly before
   recognition; beyond that, index-based face storage in recognition would raise
   `MAX_RECOGNITION_TRIANGLES` itself, and error-bounded decimation of curved regions (behind a
   dialog option) would cover organic scans — both weighed and deferred there.
10. **Noise-adaptive preprocessing and automatic alignment** (roadmap 9.1, 9.2): a dihedral-angle
    profile test with a Taubin dual path, a voxel filter and tolerance presets, 3-2-1 / principal-
    axis alignment with host-verified inverse placement (10.3), and 50 µm wire healing — first for scans and slanted
    files, which today stay a mesh (8.5); the printed-parts corpus instead stops at rounded or
    chamfered edges (point 4 above), so this ranks after 8.4's remainder for print files and first
    for scan data.
11. **Wider analytical vocabulary with stable intersection construction** (roadmap 9.3): general
    spheres and cones, coaxial cylinder-cone transitions, partial fillets, and sharp edges from
    analytical surface intersections (plane ∩ cylinder/sphere/cone) instead of raw triangle
    borders — the countersunk-plate failure under 0.2 mm Gaussian noise in mesh2cad's self-test
    (2 of 3 seeds fall back to a 16,342-facet mesh) shows why raw triangle edges cannot carry the
    topology.
12. **SolidCraft-native features under the WASM budget** (roadmap 9.4): revolve, shell, sheet-
    metal and loft recognition; an optional `parry3d-f64` BVH for in-memory queries; fillets as
    sketch arcs instead of late 3D fillet chains; revmesh-convert sub-selection of single regions.
13. **Staged fallback, fidelity report and noise benchmarks** (roadmap 9.5): generalise 8.2's
    partial recognition to a three-stage cascade (full parametric → hybrid facet body → diagnosed
    raw mesh), each stage reporting volume error, RMS, Hausdorff and the surface share within the
    tolerance; a CI track with deterministic noise levels (0 / 0.05 / 0.2 mm × 3 seeds) next to
    the real-file corpora of 8.3.
14. **Optional external AI layer over SolidCraft's MCP server** (roadmap 9.5's external part): an
    edit-compile-render-check loop (CADReasoner-style) over `solidcraft-cli mcp` for organic or
    heavily scanned rest bodies — a companion outside the WASM sandbox, never inside the plugin.

15. **General recognition mechanisms instead of per-part rules** (roadmap 11, literature survey
    2026-12-11, [General conversion concepts](/guide/concepts)): the held-out set converts 3 of 50
    plus 1 partial and its blockers are the typical set's (on main `eb0c2c0`: curved surface 15,
    faces inside 12, too many silhouette edges 5, silhouette self-touching 3, tilted 3, edge band 3),
    so the next gains come from mechanisms that decompose any part — explain it by
    subtraction, recognise the sharp core under its blends, classify curved regions by their axis,
    build silhouettes from contour edges — not from one more reader. SolidCraft 0.62.0 already has
    revolve, draft, mirror, sphere, torus and placed sketch planes, so the vocabulary is no longer
    the limit for these parts; freeform blends remain one. An external analysis (2026-12-17) asked
    for the same direction — assemble recognised pieces into valid editable constructions instead of
    adding readers; its new parts are 11.9 and 11.10 (see execution order point 5).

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
      base sketch instead of late 3D fillet chains; revmesh-convert sub-selection of single regions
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
       preserved mesh; residuals stay separate references unless a valid joined solid is proven.
    7. shell/loft/sweep and multi-body after validation; sheet-metal feasibility only, no inferred
       manufacturing constants without evidence; benchmark spatial indexes before adding dependencies.
    8. optional external typed MCP plan proposals in isolated documents with deterministic
       acceptance, bounded iterations and explicit consent for external data; training deferred.

11. **General recognition mechanisms (literature survey, 2026-12-11)** — from
    [General conversion concepts](/guide/concepts); each package in the
    [backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
    (RM-033–RM-040; RM-041–RM-044 from the external analysis of 2026-12-17,
    [research](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md)).
    In progress since 2026-12-11. Success is measured on the held-out corpus
    (`corpus/printables-holdout.json`) with the existing exact-or-nothing, volume and rebuild gates.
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
       spherical seats), whose rim lies on a cylinder.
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
       0 corpus flips so far; open: rings ending on other blends, slanted axes (see execution
       order point 5)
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

Converting a mesh body that is already in the open design (not just an STL file) shipped as
roadmap 7.7, closing [issue #70](https://github.com/stritti/revmesh/issues/70); the spike's
findings — second package with the `command-plugin` world, read the body via `model.mesh`, write
back via `timeline.add` / `timeline.delete`, selection via `x-solidcraft-selection` — are in
[research/convert-mesh-body.md](https://github.com/stritti/revmesh/blob/main/research/convert-mesh-body.md).

Contributions are very welcome: bug reports, STL files that import badly, recognisers, docs.
Start with [CONTRIBUTING.md](https://github.com/stritti/revmesh/blob/main/CONTRIBUTING.md).
