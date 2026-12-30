# Side cuts at any angle, and what else stops the rest (2026-12-29)

Roadmap 11.3, follow-up of [Layers with cuts from the side](layer-sides-2026-12-29.md). SolidCraft 0.77.0.

## The blockers, counted again

Of 108 corpus parts 73 are not fully recognised. By the combined recogniser's furthest stage:
`curved_surface` 27, `cuts.inside` 22, `too_many_edges` 7, `silhouette_self_touching` 5, `edge_band` 5,
`curved` 3, `too_many_inside` 2, `hole` 1, `top_edge_unsupported` 1.

The ids hide the shapes, so the parts were also measured by geometry: about 20 are layers for at least
94 % of their surface with a few additions. Those additions are varied (compound patches, engraved
lettering, posts tapering outwards, fillets); no single one covers many parts. Two causes were general
and are solved here:

1. **Side cuts at an angle.** Slots, windows, bevels and braces were read along X and Y only.
2. **Steps of micrometres.** An export may leave one level at two heights a few micrometres apart; the
   step was taken for a side cut nobody could read.

## What was built

- A prism cut runs in any horizontal direction. Its sketch lies on a plane of its own through the origin.
- Its walls are told by their corners lying on one profile, no longer by each facet's normal: a facet on
  a finely meshed round wall leans by more than the limit allowed.
- Patches no taller than five tolerances are no cuts, and the check of the heights leaves out the same
  span next to a level.
- **Walls in one plane.** Rounded to micrometres corner by corner, a slanted wall lies in a slightly
  different plane in each layer, and a cut ends a fraction of a micrometre beside the edge it starts at.
  SolidCraft then failed on three of 20 parts ("a merged vertex needs tolerance ..."). The corners on
  walls along and across a slanted cut now share one place, to the last digit.
- **What is missing from a layer's outline** is measured by its depth. A strip 0.4 mm wide was taken for the
  chords of a curve, because hairs along the walls beside it made it look long (one blind part, 0.36 mm off,
  0.0005 mm now).

A bore that leans along a layer and a corner cut off at an angle are read too. Two tests of the plate
recogniser had used them as parts nothing recognises; SolidCraft rebuilds both within 0.0044 mm.

## Results

| | Before | After |
|---|---|---|
| Corpus, full | 35 of 108 | 38 of 108 |
| Blind, 9 families, seed 32991, 86 parts | 64 | 72 |
| of these `skewed`, 10 parts | 0 | 8 |
| Blind `skewed`, seed 5501, 24 parts | 0 | 22 |
| Blind `skewed` and `sided`, seed 62583, 20 each | 0 and 20 | 11 and 20 |

Gained, with the largest exact distance: `phone-holder-phone-stand-smartphone-holder-smartph` (0.0026 mm),
`framework-laptop-16-trackpad-spacer` (0.0030 mm) and `xbox-controller-stand` (0.2777 mm: one stray corner
of the source at the tip of its engraved logo; everything else lies within 0.038 mm). No part was lost, in
the corpus or in the blind runs.

`skewed` is a new family in `scripts/blind-parts.py`: an arm at a random angle with windows, grooves and
cut corners, built from SolidCraft's own features. Seed 5501 was looked at while building. One part of
seed 32991 led to the last change (the depth above). Seed 62583 was drawn after it.

## Set aside

Bevels of two different widths (`flashforge`, `kitchen-foil`). SolidCraft assigns a chamfer's first
distance to the end face on a boss and to the cylinder on a hole along X or Y, on Z also depending on
whether the edge is above or below. A wrong guess swaps the two widths, and it concerns one or two parts.

## Still open

- **Parts lying askew in the file.** Eight of the nine `skewed` parts missing in seed 62583 have no base
  plate. The importer recognises them as a slanted plate or outline and then keeps the mesh, because
  "SolidCraft sketches on its origin planes only". That no longer holds: the custom plane used here builds.
  Done since, for every recogniser, by one turn at the end: [Parts lying askew](askew-parts-2026-12-29.md).
- Two features on one arm that run into each other, or windows whose rounded corners meet a bevel.
- Convex additions: posts tapering outwards, pins, lettering.
- Countersunk or chamfered cross holes.
