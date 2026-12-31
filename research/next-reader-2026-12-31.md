# The next reader gets the part (2026-12-31)

Roadmap 10.9 (RM-058), follow-up of [Rounds and chamfers at a layer's end](layer-rims-2026-12-30.md). SolidCraft 0.78.0,
base `4f09876`.

## The gap

The readers run in a fixed order and the first one that explains a part writes the design. Each explanation has to match
the mesh's volume within 1%, and a small missing chamfer passes that. Of the 11 parts of three blind sets whose design was wrong,
5 failed in SolidCraft and 6 were built, but lay up to 1.2 mm off the mesh. The combined reader had taken 5 of those 6.

The plugin noticed only the first kind. It wrote the other designs as if they were the part.

## What was built

- **Is it the part?** (`solid::check_design`). The plugin asks SolidCraft's sandbox for the faces and edges of the
  design it built, and holds them against the mesh both ways, as it already did for converted solids. A
  design with spline faces, several bodies or a mesh with more than 200,000 facets gets no verdict and is kept. The core asked for with `approximate` is not checked: it deviates on purpose.
- **The next reader** (`recognize::order`, `ImportResult::next_try`). A design that fails either check sends the part to the
  readers after the one that took it. Each try starts later in the order, so the tries end; at most six
  designs are staged. A part whose first design passes costs nothing more than the check.
- **No design left**: the mesh stays, as for a design that does not build.
- `recognition_rate --rebuild` and `cargo xtask check` do the same, so the corpus counts what the plugin gives. The run
  prints `DESIGN CHECK MISS` wherever the plugin's check and the sampled two-way distance disagree.

## What the check showed on the corpus

It first refused three designs the sampled distance passes:

- `nylock-mod-spacer-tool` and the AD5X enclosure have fins up to 0.013 mm thick where a cut ends micrometres beside
  a wall. Faces narrower than 0.05 mm were left out of the check at first; see
  [No more fins](#no-more-fins).
- `shelf-bracket` had a real fault. A recess takes most of a chamfered edge away; its cut was written without the corner
  the chamfer takes off, so the chamfer cut that corner off again and left a face with nothing behind it, 204 mm²
  large. The cut takes the corner now, and a treated edge is picked once on each piece the cuts leave of it.

SolidCraft's own area of `shelf-bracket` was 1.7% too large because of that face, so the area is no criterion here; the faces are.

## Result

| | before | after |
|---|---|---|
| Blind `crossed`, seeds 41 and 64207, 48 parts | 39 | 44 |
| Blind `crossed`, fresh seed 91377, 24 parts | 21 | 23 |
| Blind `ledge`, fresh seed 91377, 24 parts | 19 | 19 |
| Blind, all families, seed 80931, 128 parts | 114 | 115 |
| Corpus, 108 parts: full, solid, mesh | 46, 3, 59 | 46, 3, 59 |
| Sealed parts, 24: full | 6 | 6 |

No blind part was lost, and the check agreed with the sampled distance on all of them. Of the 277 designs of the corpus and
the first three blind sets, only the first design of `shelf-bracket` changed.

## Still open

- Parts all of whose designs SolidCraft refuses: mostly fillets and chamfers it finds too large for the faces beside a cut.
- A reader that fails along one axis is not asked for its reading along another.
- In a file of several bodies the bodies are still only read again without the rounds and chamfers taken out.

## No more fins

The fins were up to 1.9 mm high on the enclosure and 0.9 mm on the spacer tool. They stood where a corner of a cut lay exactly
on a wall: corners are written to the micrometre and SolidCraft solves the sketch, so the wall ends up about 0.2 µm beside
the corner, and what is between them stays.

- **Along a hollow:** a cut's corners on a round rim were already pushed out of the part. Those on a round hollow
  (an inside corner) are now pushed towards its centre in the same way.
- **At a flat angle to a wall:** a side running on past the wall at 2 degrees left a wedge beside it. From the corner on the wall
  the cut's outline now turns well away from it, where nothing is left to cut.

The exemption for narrow faces is gone: every face and edge SolidCraft built is held against the mesh. No other corpus part had
needed it.

10 of 277 designs (corpus and the first three blind sets) changed. The same 9 of them rebuild within the gate as before; SolidCraft refuses
the tenth both times. Fresh blind seed 48213, all families, 154 parts: 141 before and after, none lost.
