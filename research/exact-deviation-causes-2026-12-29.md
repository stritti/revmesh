# The 11 recognised parts off by 0.01 mm or more

Base `bfd8282` (v0.16.0), SolidCraft 0.77.0, 2026-12-29. Follow-up of
[RM-059](rm059-exact-fidelity.md): for every part the source vertices farthest from the rebuild's exact
faces, and the feature they belong to.

## Causes

1. **Arcs held tangent that are not (seven parts).** An arc runs through the first and last corner of its
   run. On an export with noise these lie up to 0.1 mm along the straight sides, so the arc meets the
   sides at an angle of a degree or two and its radius comes out too large (5.04 to 5.06 mm for 5 mm).
   The sketch still got a `Tangent` constraint: the check compared the centre's distance to the side with
   the radius, which hardly changes (4 µm for a centre 0.2 mm off the perpendicular). SolidCraft's solver
   then moves the walls until the constraint holds: 0.07 mm in `milwaukee-packout-wall-mount`.
2. **Arcs that take in the short straight side next to them.** The Skådis adapter's R2.45 roundings with
   0.1 mm between them were read as R2.466.
3. **Circles in two arcs whose corners are not quite opposite.** The corners lie 0.7 µm inside the circle;
   the solver keeps the diameter and moves one arc by 0.010 mm (`micro-servo-sg90`, Ø 20.4).

## Remedies

- An arc between two nearly tangent straight sides is fitted to them: tangent to both, only its radius
  free, rounded where the corners do not tell the two apart. The sides keep their line, and the fit
  counts only where the run's corners stay on it (`stack/layers/tangent.rs`).
- `Tangent` is written only where the centre lies within 2 µm of the perpendicular at the shared corner.
- An outline's arcs are read within the plain tolerance first; the wider slack for noise is used where
  that breaks arcs up.
- A circle in two arcs starts and ends right across.
- Arcs that run into each other are joined without a kink: centres and corners move by the micrometre
  rounding took from them. `star-grip-knob` needed that: read tightly, its knob has the drawn Ø 35 and
  Ø 10 in place of Ø 13.93 and Ø 10.05, but its arcs then met at up to 0.01°, and SolidCraft refused the
  2 mm round on their edges ("Corner Edge Computation Failure"). Exactly tangent it builds.

## Largest exact distance, mm

| Part | Before | After | What is left |
|---|---|---|---|
| `shelf-bracket` | 0.2424 | 0.2424 | 7 vertices where three 1 mm chamfers meet: another corner shape, sizes right |
| `milwaukee-packout-wall-mount` | 0.1228 | 0.0374 | noise in the source round the countersinks |
| `corner-bracket-collection` | 0.1128 | 0.0095 | lettering, free curves read as arcs |
| `socket-organizer` | 0.1092 | 0.0009 | |
| `ski-and-pole-carrier-handle` | 0.0789 | 0.0169 | noise in the source |
| `ikea-platsa-modular-dual-prusa-enclosure` | 0.0307 | 0.0307 | 4 source vertices on chords of a countersink's edge |
| `micro-servo-sg90-round-mounting-plate` | 0.0180 | 0.0180 | Ø 20.4 now exact; a Ø 7 step meshed twice as fine above as below, cut as a polygon |
| `filament-clip` | 0.0149 | 0.0085 | noise in the source |
| `ikea-365-lid-holder-kitchen-organizer` | 0.0147 | 0.0003 | |
| `ikea-skadis-skadis-wall-mount-screw-adapter` | 0.0111 | 0.0019 | |
| `eibos-filament-dryer-plug` | 0.0099 | 0.0099 | a 0.01 mm step the lathe profile leaves out |

## Open

- The combined recogniser writes cuts as polygons, a round step in a pocket too: dozens of side lengths
  in place of one diameter.
- A box chamfered on all its edges has another corner where three chamfers meet than an outline with cut
  corners chamfered above and below.
