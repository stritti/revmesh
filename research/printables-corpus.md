# The wide Printables corpus

The seven vendored Printables parts (`plugin/revmesh/tests/printables`) were picked because they
can be checked against their authors' sources, and the six Prusa MK3S parts are mesh2cad's
benchmark: neither says how revmesh does on the parts people actually print. This corpus does
(roadmap 8.3). It decides the order of the recogniser work on data instead of guesses.

## How the parts were chosen

On 2026-12-01, for each of nine searches on Printables (bracket, mounting plate, spacer, wall
mount, clip, hinge, knob, adapter, enclosure), the first five models in the search's own order
licensed CC0 or CC BY (no NC, ND or SA), and of each model its first STL file up to 10 MB:
45 parts, chosen without looking at them, so the rate is not tuned to what revmesh knows.
`corpus/printables-typical.json` lists them (source, author, licence, SHA-256);
`python3 scripts/corpus.py fetch` downloads them into `target/corpus/printables`, they are not
committed. CI's `recognition rate` job measures them with
`cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/printables`, and checks
`corpus/results.json` against the recognisers.

## What the rate says (2026-12-01)

**2 of 45 recognised** (the Space Pi vent spacer as a profile, the Nylock tool as a combined
part), 43 kept as a mesh. The reasons the import reports are the plate recogniser's (it is
tried first); asking the plate, combined and stack recognisers one by one shows the same gap:

- **Rounded or chamfered edges are the gap.** On 38 of the 43, the combined recogniser stops at
  `reason.combined.tilted`: faces neither square to an axis nor along one. These are the
  rounded edges and corners of printed parts: where two rounded edges meet, the surface curves
  both ways. The share of such surface (column "Curved" on the compatibility page, by facet area) is 3.7 % for the
  median part, at least 0.5 % on 36 parts and over 15 % on 10 (mostly knobs, knurls and hooks).
  Rounds or chamfers on some of a part's edges (roadmap 8.4) are therefore the first gap to
  close; the Prusa parts point the same way (bed-side 45° chamfers along their outlines).
- **Eight parts have no such surface** (curved under 0.5 % and no slanted plane): the two
  recognised, and six near misses, each refused for its own reason: a rounded outline with arc
  sides (`filament-clip`), faces inside the part that the combined recogniser reads as no straight cut
  (`framework-laptop-16-trackpad-spacer`, `new-enclosure-of-flashforge-ad5x`), a volume off the
  gate (`trash-bag-clip`), a top face that is not flat (`modular-enclosure-for-3d-printer`) and
  a few tilted facets (`flashforge-adventurer-5m-enclosure`). They are the cheap wins after 8.4.
- Knurled knobs and organic hooks will stay meshes for a long time: their surfaces are no
  extrusions with rounded edges.

## Why the rate stood still (2026-12-05)

Between 2026-12-02 and 2026-12-05 six recogniser changes merged (rounds and chamfers on combined
parts' top, bottom and step edges, corner blends, value snapping, slanted combined parts), and
not one corpus part changed its result. The reason the import reported hid why: it was the plate
recogniser's (mostly `plate.not_closed`), and the combined recogniser's own was its last attempt's
(the one without edge bands, so `combined.tilted`). Taking instead the attempt that got furthest
through the combined pipeline (`STAGES` in `crates/revmesh-core/src/combined/mod.rs`: faces →
planes → silhouettes → cuts → extrusions → volume → holes and arcs → edge bands → final volume):

| furthest stage | parts |
|---|---|
| faces (doubly curved or slanted surface left after the bands) | 16 |
| silhouettes (`silhouette_open`, `too_many_edges`, `silhouette_not_one`) | 11 |
| cuts (`inside`, `cuts_overlap`: pockets, steps, holes inside the outlines) | 9 |
| planes (more than 256) | 4 |
| extrusions (one outline only: a prism the plate recogniser refuses) | 2 |
| edge bands (where the rounds and chamfers are verified) | 1 |
| recognised | 2 |

Silhouette chaining now tolerates redundant duplicate boundary pieces (two nearly identical
edges whose quantised dedup cells differ): a leftover that cannot be chained is accepted when it
lies within `2 * eps` of an already chained ring, otherwise the silhouette still refuses open.
That moved two corpus parts further (shelf-bracket to holes_and_arcs, the Platsa enclosure to
cuts); neither is recognised yet — the next blockers are holes inside outlines and arcs.

So the edge-band removal works (27 of the 43 get past the tilted faces with the bands set aside),
but only one part reaches the check where the round and chamfer work applies: each part has a
chain of blockers, and with all-or-nothing recognition a change that clears one link shows
nowhere. Ignoring tilted residue up to 2 % of the surface flips no part either. Since then
`corpus/results.json` records each part's `stage` and `blocker`, the import reports the combined
refusal when it got past the silhouettes and the plate's reason only says "no plate", and every
PR's corpus comment lists the parts that got further. The recogniser work goes part by part,
with each fixture derived from a corpus part, the near misses without curved surface first.

## What blocks the cuts/inside cluster (2026-12-05)

The near misses without curved surface (framework-laptop-16-trackpad-spacer, y-belt-holder,
new-enclosure-of-flashforge-ad5x, all <= 0.2 % curved) fail at `cuts` because their recesses have
**drafted (slanted) walls**: the inside facets form one piece whose wall normals are not parallel
to any axis, so no `cut_along` matches. The pinned design format has no draft on extrudes (drafts
are cones, i.e. round only), so a prismatic drafted pocket cannot be emitted exactly — these parts
need the graded fallback (RM-021: valid sharp core plus an explicit partial/approximate result),
not exact draft support. Same for the two edge_bands parts (endstop-block, hidden-hinge), whose
50-degree slanted faces are drafts, not chamfers.

Silhouette chaining also drops leftover pieces shorter than `100 * eps` as export noise
(a longer uncovered leftover still refuses open). That moved ikea-lack-enclosure past the
silhouettes (now `too_many_edges`); the other three `silhouette_open` parts have genuinely open
boundaries (158–223 mm chains where a curved region interrupts the outline) and need curved-wall
handling, not chaining tolerance.

To see what kind of surface stops a part,
`python3 scripts/surface-classes.py target/corpus/printables/*.stl` splits each part's surface by
facet area into planes square to an axis, planes along one, curves along one, slanted planes and
doubly curved surface.

## The parts

Every part with its model, author, licence, search, result, reported reason and curved share is
on the docs' [compatibility page](https://stritti.github.io/revmesh/guide/compatibility#printables-typical),
generated from `corpus/printables-typical.json` and `corpus/results.json` (so it shows today's
results, not the 2026-12-01 snapshot above). The parts are not covered by revmesh's MIT licence
and not redistributed here: each stays its author's, under the licence named there.

## What the rate says (2026-12-07)

**12 of 58 recognised** across the three sets: 7/7 of the checked set (plates, profiles, one
combined), 3/45 of the typical printed parts, 2/6 of the Prusa MK3S parts. The 46 kept as
meshes, by the combined recogniser's furthest stage:

| furthest stage | parts | blocker |
|---|---|---|
| faces | 17 | `reason.combined.curved_surface` (15 — RM-017 names the surface: cylinder of any axis, sphere, cone or torus, with its parameters) and `reason.combined.tilted` (2) — doubly curved or slanted surface left after the bands |
| cuts | 13 | `inside` (11), `cuts_overlap`, `too_many_inside` — drafted walls; the pinned design format cannot emit prismatic drafts (cones only) |
| silhouettes | 11 | `too_many_edges` (8), `silhouette_open` (2), `silhouette_self_touching` |
| extrusions | 2 | `not_two_axes` |
| edge bands | 2 | `edge_band` (a big slanted face, a chamfer along a rounded corner) |
| holes and arcs | 1 | `hole` (a bore whose cut outline is no circle) |

What changed since 2026-12-05: the surface IR (RM-009, bounded plane/cylinder regions), pocket
plugs in the partial path (top/bottom pockets are openings with a floor now), grid-accelerated
silhouette split/chaining, and scale-relative noise tolerance for hairline silhouette gaps
(0.2 % of the extent; the volume gate still refuses a wrongly closed silhouette). That moved
the Platsa enclosure from `silhouette_open` to `cuts/inside` — under the opt-in `approximate`
policy (RM-021) it now converts as the parametric sharp core; on the default policy the rate is
unchanged. The two genuinely open silhouettes (print-in-place hinge clearances, leftovers
longer than the part itself) still refuse, as they should. On 2026-12-07 RM-017 (general
curved surfaces) landed in two slices (#228, #229): `surface::classify_curved` classifies the
tilted residue as a cylinder of any axis, sphere, cone or torus and the refusal reports
`reason.combined.curved_surface` with the kind and parameters — 15 of the 17 `faces` parts now
name their surface; the rate is unchanged.

**The honest ceiling** (revised 2026-12-09, see below): at the pinned SolidCraft version the design format has no freeform
surfaces and `move` has no rotation (the placement probe says unsupported), so the 17
`faces` parts — genuinely curved clips, hooks, mounts with big rounds — cannot be
written parametrically at all, and the drafted `cuts/inside` parts only via the opt-in
approximate fallback. General surface recognition (RM-017, done 2026-12-07) names 15 of the
17 exactly, which improves the reports, not the rate. The next real rate gains need host-side
features (draft angles on extrudes, rotation in `move`, freeform bodies), not more recogniser
work.

**Revision 2026-12-09:** part of that ceiling was revmesh's own pinned design format
(`solidcraft/63`) and a probe artefact, not the host. revmesh now writes `solidcraft/84`, the
format SolidCraft 0.62.0 saves, which has extrude draft (`extent.taper`) and turned moves
(`rotate_axis` + `angle`); the placement probe staged a `rotation` field the host ignores and
now measures a real turn (supported). Drafted `cuts/inside` parts and slanted parts are therefore
recogniser work again; freeform surfaces still need host features.

## A held-out set (2026-12-11)

The typical set has been looked at part by part since 2026-12-05, and recogniser changes were
made against its parts, so its rate partly measures how well revmesh fits those 45. To see
whether a change helps printed parts in general, `corpus/printables-holdout.json` holds 50 more
parts chosen the same blind way (`scripts/pick-printables.py`: ten other searches — holder, hook,
stand, cover, box, handle, tray, organizer, plug, mount — five CC0 or CC BY models each, none
already in another set). Its parts are not looked at while tuning; only its counts are.

At the start: **3 of 50** recognised (6 %), against 7 of 45 (16 %) on the typical set. The gap is
the fit to the typical parts. The furthest combined stages are distributed like the typical set's
(curved surface 17, too many silhouette edges 10, faces inside 10, open silhouette 4, tilted 3),
so the same general blockers matter; work on them is measured on both sets.

## A fresh open set (2027-01-01)

After a month of work against them, typical and holdout parts no longer show what to build next
([note](open-parts-2027-01-01.md)), and the sealed set may not be looked at. `corpus/printables-fresh.json` holds 50 more
parts chosen the same blind way: ten searches not used before (clamp, jig, lid, foot, rack, pulley, tube, case, battery, dock),
five CC0 or CC BY models each, in Printables' own order, none already in another set. It is open: parts are
inspected to find causes, so it is a regression set and not an unbiased measure.

At the start: **8 of 50** recognised in full (16 %), against 47 of 108 on the older open sets. What stopped them and what was built
is in [fresh-parts-2027-01-01.md](fresh-parts-2027-01-01.md).

The chart of recognised parts per release keeps counting the 108 parts of the four older sets, so
that its rows compare.
