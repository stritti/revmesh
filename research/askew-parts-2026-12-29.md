# Parts lying askew in the file (2026-12-29)

Roadmap 6.1 and 9.2, follow-up of [Side cuts at any angle](slanted-side-cuts-2026-12-29.md).
SolidCraft 0.77.0.

## Where it stood

Since v0.3.0 a prism along a slanted axis was recognised, since v0.9.0 a combination of extrusions too, and
both were then kept as a mesh: "SolidCraft sketches on its origin planes only". Stacks, layers, lathes and
blends were not tried in a slanted frame at all, and a part turned about Z on the print bed was read only
where the recognisers take slanted outlines.

## The way back

A `move` turns bodies (`rotate_axis`, `angle`, `origin`; RM-008's probe). Measured on a box turned by
37.123456789° about (1, 2, 3) through (5, 6, 7) and moved by (10, 20, -3): the turn comes first,
right-handed, then the translation, and the corners match to 0.000004 mm, the file's own precision. So a
part is written straight, as always, and one last `move` turns it to where it lies. No recogniser and no
writer has to know about it.

## What was built

`recognize/turned.rs`, in place of the search for a prism's caps by RANSAC:

- **The part's own frame.** Facets are grouped by direction (within 0.1°); the direction with the most
  area is the first axis, the one with the most area square to it the second. Of the 24 ways to lay that
  frame on the world's axes the nearest is taken, so the part turns the least.
- **When.** Only if the part's own frame holds at least 2 % more of its surface than the world's axes. If
  the world's axes hold less than half as much, the part is read in its own frame right after the prisms;
  otherwise, a part turned on the print bed for one, after everything else was tried where it lies.
- **All recognisers** run there, on a budget of their own.
- **Levels.** Turned back, the corners of a flat face scatter by the file's single precision. Coordinates
  within four units of that precision share one value again. Without it two of the 31 parts below were
  refused that are read when they lie straight.
- The turn goes through the straight part's lowest corner, driven by the parameter `turn`. At 0 the part
  lies straight; the import's `align` option leaves the feature out.

## Results

New blind family `askew` in `scripts/blind-parts.py`: a part of any other family, turned as a whole by
5° to 85°, half about Z and half about any axis. Recognised and rebuilt within the gate:

| Parts | Before | After |
|---|---|---|
| `askew`, seed 50101, 31 parts, used while building | 6 | 28 |
| the same parts lying straight, for comparison | 26 | |
| `askew`, fresh seed 71993, 12 parts | 1 | 11 |
| `skewed`, seed 71993, 12 parts | 7 | 11 |
| the other eight families, seed 71993, 95 parts | 81 | 81 |

No part was lost. The parts of `askew` take less time than before (198 s instead of 522 s for the twelve),
because next to nothing is found where they lie and every attempt there runs to its end.

Corpus: full 38 → 39 of 108, none lost. `one-hand-multimeter-probe-tweezer-adapter` lies turned by 18.4°
about Z; its layers were read once it lay straight, and the rebuild is within 0.0044 mm. No other
corpus part lies askew: those files come from parts laid out for printing.

## Layers a micrometre beside each other

CI's machine could not rebuild `one-hand-multimeter-probe-tweezer-adapter`, this one could: its three
layers stood micrometres beside each other. Changing the design's numbers in their 13th to 15th digit
made SolidCraft refuse it in 4 of 24 tries ("triangulation does not follow the boundary"). Four causes, the
first three in the layer writer (`stack/layers/shared.rs`):

- An outline that a notch changes is read anew as a whole, and a rounding of 1.98 mm came out as 2 mm in
  the layer above. Stretches between corners both layers have are now taken from the layer below.
- Corners rounded to micrometres put each side on a slanted wall in a plane of its own. Such sides now
  share one line, as cuts and outlines already did next to a cut. Walls that lean off X or Y by a few
  micrometres only are left alone: sharing those cost the laptop spacer of the corpus.
- A corner of several layers was moved in one of them only. It is now one corner, held by the walls of
  all layers.
- A side along X or Y that ends at a slanted wall has no round length. Its dimension was rounded to
  0.1 µm, which put the corner back up to 80 nm beside the wall. `mesh::side_len` keeps nanometres there.

After that none of 28 tries fails, and none of the 119 parts of seed 71993 is lost. Corpus: still 39 of 108
full, largest deviations moved by at most 0.5 µm.

## Still open

- Three of the 31 parts are no matter of the turn: one is refused lying straight too, one is read only
  in part there, and one misses the gate either way.
- Noisy scans: the frame is found from facets that agree within 0.1°.
- Partial recognition (roadmap 8.2) plugs openings of a straight part only.
