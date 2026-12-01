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
