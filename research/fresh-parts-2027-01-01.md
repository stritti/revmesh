# What stops revmesh on 50 parts it was not developed with (roadmap 11.3, 2027-01-01)

Follow-up of [the open corpus parts](open-parts-2027-01-01.md), which showed no lever left in the corpus. Base: `de695e1`.
SolidCraft 0.79.0.

## The set

`corpus/printables-fresh.json`: for each of ten new searches (clamp, jig, lid, foot, rack, pulley, tube, case, battery, dock) the
first five models under CC0 or CC BY in Printables' own order and of each its first STL up to 10 MB, picked by
`scripts/pick-printables.py` and kept as picked. The searches were chosen before any result was seen. The set is
open to inspection, so from now on it is a regression set; the sealed set stays the unbiased measure.

## First measurement

**8 of 50 full (16 %)**, against 47 of 108 in the corpus used so far.

| | Parts |
|---|---|
| full | 8 |
| partly recognised and rebuilt | 1 |
| recognised in full or in part, but SolidCraft cannot rebuild the design or it is not the part | 5 |
| refused at `faces` | 21 |
| refused at `cuts` | 10 |
| refused at `edge_bands`, `planes`, `silhouettes` | 5 |

The five were the surprise: in the old corpus one part of 108 fails that way, as such faults were fixed part by part.

## Causes and what was built

| Cause | Parts it turned full | Fix |
|---|---|---|
| A round outline was written as two arcs through two meshed corners, their centres 0.2 µm apart. SolidCraft refuses to stack it on the circle below | `compact-chisel-sharpening-jig` | it is one circle with its corners on it, as round openings already were |
| A meshed round body cut by a plane in the middle of a facet, as OpenSCAD leaves it: the new corner lies inside the circle. The arc came out with R 46.02 in place of 48 mm, as two arcs and a splinter | `project-pulley-systems-v2` | the corner moves along the straight side it ends to where that meets the circle (`stack/layers/clipped.rs`) |
| Letters engraved in a wall: the part left standing in an A was no profile, and a letter's level sides lie on levels of the layers and were missing from its ring | `aa-battery-holder`, `simple-aa-battery-storage-box` | a side cut may have posts left standing in it, and a ring closes across a missing level side |

The other three rebuild failures have a cause each: chamfers that meet in a slot 5 mm wide, chamfers on the edges of two bores, a cut through a
round edge.

## Result

Official run (`scripts/corpus.py results`, with parameter edits):

| Set | Full before | Full now |
|---|---|---|
| the 50 new parts | 8 | 12 |
| the 108 older parts | 47 | 47, each at the same stage as before |

All 12 also follow their parameter edits. Six more of the 50 open as a solid by SolidCraft's own conversion, one is partial, one approximate. The sealed set stays at 6 of 24.

Blind: new family `engraved` (a stepped block with words in one wall or two walls square to each other), seed 27011: full 21 → 22 of
24, none lost. The combined recogniser already read most of them; the new reading is for parts only the layers fit.
SolidCraft exports its own rounds meshed evenly, so no blind family has clipped arcs; unit tests do.

## What is next in this set

Share of the surface the layers explain with everything unread let through: `608-pulley` 94 % (gussets), `screw-sizer` 96 % (40
bodies), `e3d-v6-nozzle-holder` 96 %, `cheap-steam-deck-dock` 93 %, `jc-creality-k1-lid-riser` 92 %. Four parts are sculpted (feet, a cat,
a switch cover) and will stay meshes.
