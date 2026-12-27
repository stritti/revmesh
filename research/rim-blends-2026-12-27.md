# Rounds and chamfers along rims of straight and round sides (2026-12-27)

Roadmap 11.4, RM-034. Branch measured on main `4a7f6a6` with SolidCraft 0.74.0.

## What was missing

`ring_core` takes a round or chamfer off a circle, `sharp_core` off a straight edge between two
planes. A rim that has both, such as an outline with rounded corners, a pocket's mouth or a pocket's
floor, is one band in the mesh, and neither reader could take it off. In a new blind family, `rim`,
built from SolidCraft's own features and never through revmesh's writers, main rebuilt 5 of 47 parts.

## What was built

- `rim_core`: a band between a face across a world axis and the walls along that axis is described
  by its crease, the line where face and walls would meet. The band is folded flat onto the face
  and the walls are carried on to the crease. Bands that do not follow their crease, run out to a
  point or do not close are refused.
- `round_walls`: a rounded wall that the mesher filled with free corners is replaced by one strip
  between its two borders. Tilted facets there kept the sharp core from reading the corner.
- `sharp_core`: takes the upright corners afterwards, and reads unevenly meshed rounds.
- Written back in reverse order: upright corners first, then the rims around them.
- If the core without rims is not recognised, the import tries again as before the change.

## Results

| Set | Parts | main | branch |
|---|---|---|---|
| `rim`, seeds 11 to 14 (used while building) | 47 | 5 | 45 |
| All five families, fresh seed 73519 | 58 | 39 | 53 |

Full means recognised and rebuilt by SolidCraft within the gate. On the fresh seed 14 parts were
gained and none lost: 11 of 12 `rim` parts and 3 `box` parts. A few parts of the first set ran into
a 60 s limit on main and count there as not converted.

The corpus of 108 parts goes from 21 to 23 full: `kitchen-packet-organizer` (partial before) and
`bike-wall-mount-clip` (mesh before). No part got worse and no other row changed.

Large meshes that stay unrecognised take longer, because one more reading is tried: 1.3 to 1.4 times
main's processor time on the slowest three holdout parts (45 s instead of 35 s, 25 s instead of
18 s, 17 s instead of 13 s, native). In the plugin, whose budget caps the readings, the
first two take as long as with 0.14.0 (73 s against 72 s, 47 s against 49 s). A blob that is no band is therefore given up at its first
corner that shows it, and the sharp core is read once for the attempts with and without rims.

### With files of several bodies (after #371)

The corpus goes from 22 (main `d7fa658`) to 25 full: the two parts above and
`trashistand-mechanical-keyboard-stand`, which needs both changes. Nothing got worse.

The rim reading runs once per body. On 14 files of the `multi` family (seed 60417), main `d7fa658`
rebuilds 5 in full and the merged branch 9, none lost. The four slowest of them took at most 54 s in the
plugin, of 120 s allowed.

Reading body by body also brought up a case neither change had alone: 155 facets of one body of
`compact-weekly-pill-box`, lying over each other on their face, sent the overlay in `untangle` into
more than a million splinter corners and the triangulation after it into hours. `untangle` now gives up where
the facets cover more than 1.5 times the area they add up to (real folds: up to 1.06) or where the
overlay returns more sides than the facets had.

## Still open

- Two of the 47: the round of a pocket mouth on a small rounded corner whose wall was meshed freely.
- Corpus parts that still stop at their edge bands: chamfers that meet in a ridge on a thin wall
  (foil box), conical through openings without a straight bore (skadis), pegs across Y (flashforge),
  blends on slanted walls and along slanted axes.
- Chamfers with two different distances on rims across X or Y: SolidCraft measures the first
  distance along the face facing up most, which changes from side to side there. They are left in
  the mesh, as `ring_core` does; writing them needs one feature per orientation.
- Four `bowl` parts of the fresh seed stop at `not_two_axes`; that is unrelated to blends.

## Tried and rejected

- Fitting the round walls with a trimmed fit, or falling back to a smaller ring: both lost parts.
- Checking chamfers against a width read from the crease corners instead of the median: 37 of 47
  rather than 45. The finer width is used only for the size that is written.
