# Rounds and chamfers that end on a wall (2026-12-30)

Roadmap 11.4, follow-up of [Rounds and chamfers on rims](rim-blends-2026-12-27.md) and
[Layers whose outline tapers](tapered-layers-2026-12-30.md). SolidCraft 0.77.0, base `3d1cc54`.

## Why this and not bevels beginning inside an edge

The last note named bevels that begin inside an edge as the next refusal. In the parts themselves most of
them are chamfers or rounds along a part of a rim that stop because a wall stands there: a step's edge
running into a higher block, a lip ending at a rib. Taking such a band out of the mesh and writing it back
as a chamfer or fillet covers rounds too, and needs no new section reader. So this was built.

## What was built

- **Bands with ends** (`rim_core`, `rim_core/ends.rs`). A band no longer has to run all round or stop at a
  corner of its own face. Where it meets a wall, square or leaning, its corners are carried on in that wall to
  the sharp edge. A piece of the wall that then faces against it is dropped.
- **Half an edge is refused.** A band that stops in the middle of an edge, with no wall there, stays as it is: a
  chamfer feature would treat the whole edge.
- **`tangent_chain: false`.** SolidCraft follows a picked edge through tangent corners by default. Where the
  treatment stops earlier, the feature now says so.
- **Cuts through a treated edge.** The combined recogniser refuses a design whose later cut takes away the
  edge its own chamfer picks. Before, SolidCraft refused the design and the part stayed a mesh, although
  another reader could take it.
- **Outline union at lower precision.** The union of a side view's facets ran for minutes on some of these
  meshes. A coarser snapping grid ends it.

- **Measuring tool.** `recognition_rate --param-edits` now names the edges of fillets and chamfers before it
  changes a parameter, as the plugin does before it writes the design. Without names a pick stays where the
  edge was, and the edit fails. `framework-laptop-16-trackpad-spacer` showed it: it is now written with seven
  chamfers instead of five of its side cuts (largest exact distance 0.041 → 0.003 mm), and all four
  edits failed in the tool while all four rebuild with the names the plugin writes.

## Results

| | Before | After |
|---|---|---|
| Corpus, full | 40 of 108 | 44 of 108: 3 by recognition, 1 by the measuring tool |
| Sealed holdout, full (aggregate only) | 4 of 24 (2026-12-29) | 4 of 24 |
| Blind `ledge`, fresh seed 55021, 23 parts | 9 | 17 |
| Blind, all families, seeds 80931 and 80932, 127 parts | 97 | 110 |
| of these `ledge`, 24 parts | 5 | 18 |

Newly recognised: `ultimate-card-box-v4`, `kitchen-foil-tray-holder` and `wall-mount-solution-for-mmu2s`, largest
exact distance 0.0006 mm. The fourth, `print-in-place-simple-hinge`, was recognised before but counted as
unchecked: its edits rebuild once its edges are named. No part was lost.

No blind part was lost. All gains of seeds 80931 and 80932 are in `ledge`. Its parts there were looked at while the cut
check was built, and seeds 1301 to 1304 during development (14 → 33 of 40), so only seed 55021 is an
unbiased figure.

`ledge` is a new family in `scripts/blind-parts.py`: a base with a higher block, square, slanted or round, and
chamfers or fillets on its upper edges that end at the block, built from SolidCraft's own features.

## Still open

- **Bands ending on a round wall.** The facets of a freely meshed cylinder count as leaning and join the band.
  Taking the band out would need the round wall meshed anew.
- Three equal chamfers meeting in a corner (`90-degree-bracket`).
- Some slanted blocks with rounded corners, or whose flattened face keeps leftover inner corners.
- One kind of part is rebuilt exactly, but with slanted cuts instead of a chamfer feature.
- Several corpus parts get further now and stop at another blocker (`parametric-rugged-box`,
  `gridfinity-box`, `snap-fit-modular-hinge`, `reversible-hinge`, `ender-3-v3-seke-bed-handle`).
- Trying the axes with open ends first changed nothing and was dropped.
