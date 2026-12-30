# Layers whose outline tapers (2026-12-30)

Roadmap 11.3, follow-up of [Side cuts at any angle](slanted-side-cuts-2026-12-29.md) and
[Parts lying askew](askew-parts-2026-12-29.md). SolidCraft 0.77.0, base `ac96769` (v0.17.0).

## The blockers, counted again

Of 108 corpus parts 69 are not fully recognised. By the combined recogniser's furthest stage:
`curved_surface` 26, `cuts.inside` 19, `too_many_edges` 7, `silhouette_self_touching` 5, `edge_band` 5,
`curved` 3, `too_many_inside` 2, `hole` 1, `top_edge_unsupported` 1.

By geometry about a dozen of them are parts in layers with only leaning bands left over: a bevel round an
outline, a drafted boss, pocket or window, a foot that widens, a cone standing on a plate. No cut across or
along the layers makes such a band, so the reader refused the part. No blind family had the feature either.

## What was built

- **Second reading.** Patches of facets no reader of side cuts takes, but which run between level rims, give
  the heights they begin, bend and end at. The part is read once more with levels there. A part with any
  other patch left over is refused as before, so only these parts take longer.
- **A ruled section.** Between two such levels the section is read at both ends. One must be the other with
  its sides moved: straight sides stay parallel to themselves, arcs keep their angles. Every facet is
  proven against the walls between them, at its own height, with the tolerances used for upright walls.
- **Output.** A loop whose sides all move alike is one extrusion with a draft angle to edit. Rounding to
  micrometres makes such sides seem to move by different amounts; within the mesh's own slack they are set
  to one angle, a tenth of a degree where one fits. Any other loop is a loft between two sketches.

## Results

| | Before | After |
|---|---|---|
| Corpus, full | 39 of 108 | 40 of 108, and one more rebuilt but unchecked |
| Blind `tapered`, seeds 1201–1204, 10 parts each | 4 | 36 of 40 |
| Blind, all 11 families, seed 77310, 87 parts | 67 | 74 |
| of these `tapered`, 8 parts | 1 | 8 |

Gained: `flashforge-adventurer-5m-enclosure`, largest exact distance 0.0018 mm. The print-in-place
`simple-hinge` is now recognised and rebuilt too (0.0017 mm), but counts as unchecked: none of the four
dimension edits tried on it rebuilds. All four are in its other leaf, which has no tapering layer.
No part was lost in the corpus or in the blind runs. The recognition time of seven refused parts, the
slowest at 30 s, did not change measurably.

`tapered` is a new family in `scripts/blind-parts.py`: a plate with bosses, pockets, windows and feet with
random drafts, built from SolidCraft's own features. Seeds 1201 to 1204 were looked at while building,
seed 77310 was drawn afterwards.

## Still open

- **Sides that begin on the way up.** The most frequent next refusal among the parts with leaning bands: at one
  end of the band the outline has more corners than at the other, as a bevel starts or ends inside an edge
  (`ultimate-card-box`, `kitchen-foil`, `reversible-hinge`, `gridfinity-box`, `snap-fit-modular-hinge`,
  `parametric-rugged-box`). Most of these parts have a second blocker.
- Rounds instead of bevels at the end of a layer (`star-grip`, `ender-3-v3-seke-bed-handle`).
- Four of the 40 blind parts still fail. In two a rounded corner has shrunk so far at the narrow end that its
  arc reads as three short sides. Reading it with the sides of the wide end was tried: one of them is
  recognised then, but SolidCraft refuses the design, so the change was dropped. In the third a corner of the
  narrow end sticks out of the plate's edge. The fourth is recognised, but SolidCraft fails on its small
  radii, so it is imported as a mesh.
- Making a draft one exact angle also where the next layer goes on from it was tried and dropped: no part
  gained, one lost.
