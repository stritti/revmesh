# One chamfer along all edges (2027-01-02)

Roadmap 11.4 (RM-064), follow-up of [Fillets and chamfers edge by edge](parted-blends-2027-01-02.md). SolidCraft 0.80.0.

## What was wrong

Where three equal chamfers meet, a CAD program closes the corner in one of two ways: the chamfers run on until they
meet in a point, or a small facet cuts the corner off. No reader knew either corner. The part was read all the same, but
with the upright chamfers drawn into the outline, or as a block with eight slanted side cuts:

- the chamfer's size was written in several places, so it could not be changed as one
- `shelf-bracket`, whose corners have the facet, came out 0.242 mm off at its corners

A design written by hand, the sharp outline and one chamfer along all edges with `"corner": "chamfer"`, was 0.0006 mm off.

## What was built

`bevel_core` takes the chamfers out before every other reader: each corner of a chamfer goes to where the faces beside it
meet. Over rounded walls, where a chamfer is a band of cone facets, `rim_core` takes the ones round the faces
first and the flat ones between the walls follow. The sharp part is recognised as any other, and the design ends with one
`chamfer` along all those edges, with one distance and the corner the mesh has. A part without such a corner is read as before.

One chamfer that SolidCraft refuses is not tried edge by edge: one after another the chamfers leave other corners. The
next reader gets the part.

The test part `parted-chamfers.stl` of the edge-by-edge try is read by this reader now, with 6 features instead of 25, so `bevel-fork.stl`
replaces it. No part was found on which only the edge-by-edge try builds; its order and its writing stay covered by the core's tests.

## Result

| | Before | After |
|---|---|---|
| Corpus, full (older sets, fresh) | 48 of 108, 15 of 50 | 48 of 108, 15 of 50 |
| `shelf-bracket`, off the source, off the solid | 0.242, 0.143 mm | 0.001, 0.009 mm |
| Blind `edged`, seed 91125 | 29 of 40 | 29 of 40 |
| of them written as a block with side cuts | 7 | 0 |
| Blind `edged`, seed 27302 | 22 of 24 | 22 of 24 |
| Blind, the other families, seed 80080 | | 3 of 149 designs changed, all three full before and after |

Of the 158 corpus parts the designs of two change, `shelf-bracket` and `duncans-battery-box` (0.013 mm off before and after).
Only the changed designs were rebuilt again; the first design of every other part is the same byte for byte.

## Limits

- Blind `edged` parts that still fail stand on a foot or a base that covers part of a chamfer. Their author chamfered before
  joining the two; one chamfer at the end cannot do that.
- SolidCraft cannot build the facet where chamfers of outside and inside edges meet.
