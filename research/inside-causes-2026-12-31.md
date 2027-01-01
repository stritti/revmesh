# What still stops the parts refused with unexplained cuts inside (roadmap 11.3, 2026-12-31)

Question: which cause behind `cuts.inside` can be fixed in general, and is it worth building next?
Measured at main `d6cb81a` (after #410) on the public corpus. No recogniser changed. The sealed
holdout was not touched.

## Method

A throwaway copy of the layer reader (`stack::layers`) printed, for each reading, every patch of
facets it could not explain. 19 corpus parts stop at the stage `cuts` (17 `inside`, 2
`too_many_inside`); 62 of the 108 parts are not fully recognised. Then a suspected cause was let
through without being read, the checks on volume and section switched off for it, and the parts whose
remaining facets all read were counted. That is an upper bound: letting a patch through proves no
design.

1. **Turned shapes let through** (a patch whose normals all meet one axis along X, Y or Z: pins with
   a conical tip, conical sockets, countersinks across the layers).
2. **Every unexplained patch let through**: how far is each part from being read at all?

## Result

| Let through | Bodies that read | Whole files that would flip |
|---|---|---|
| turned shapes, 62 parts | 2 | 1 (`snap-fit-modular-hinge`) |
| everything, 62 parts | 47 | not a rate: what was let through is still missing |

- `tablet-stand` has a body that reads with its two conical pins let through, but another body of the
  file has more facets than the reader's limit and other shapes left over.
- With everything let through, only 12 parts come within 2.2% of the mesh's volume. Eight of them have
  at most five patches left: `compact-weekly-pill-box`, `snap-fit-modular-hinge`,
  `blum-clip-mounting-plate-jig`, `cable-organizer-clip`, `arduino-uno-mounting-plate`,
  `bambu-lab-x1-spacer`, `hinge-print-in-place` and `remix-bambu-lab-spool-adapter`. The other four
  have ten or more: `unifi-ap-mounting-plate`, `cardboard-spool-adapter`, `watch-stand`, `desk-organizer`.
  Elsewhere the leftover is a large part of the shape.
- 15 parts do not read even then: no flat levels, too many facets, or facets that do not hang together.

The 19 parts by what is left over (a part can be in several groups):

| Geometry | Parts | Alone enough? |
|---|---|---|
| pins with a conical tip and their sockets | snap-fit, reversible and print-in-place hinge, rugged box | snap-fit hinge only |
| a chamfer or round that turns a corner and stops at a wall | reversible and print-in-place hinge, blum jig, M.2 adapter | not shown: each has a further leftover in the axis its band is read in |
| countersinks across the layers | lego wall mount | no |
| engraved letters with rounded strokes | blum jig, cable clip | no |
| slanted or lofted shells | LCD cover, fan bracket, switch dock cover, gridfinity box, rugged box | no |
| rounded pocket floors meeting in corners | desk organizer | no |
| own cases: thread-like grip, too many facets, no level along any axis | extruder knob, gridfinity tool holder, charger port plug, lack enclosure | no |
| several bodies or loose shells | both `y-` holders, cable clip, hinges | no |

## Decision

No cause is both general and enough by itself for more than one corpus part. Nothing was built.

The best candidate is the group of **hinge and snap-fit parts**: turned pins with a conical tip,
facing outwards, which the cone reader refuses because it only knows cones that are cut in. The shape
is common in printed parts, and it is a precise rule (corners on a turned profile, the disc of the
layer round it). It flips one part alone. Together with bands that turn a corner and stop, it could
reach the two other hinges; that is a guess, not measured as a design. A blind family with pins would
have to come first.

**Afterwards:** the pins were built ([note](conical-pins-2026-12-31.md)); the snap-fit hinge is read. The guess about
the bands was wrong: simple ones are read already, and the two other hinges fail for other reasons.
