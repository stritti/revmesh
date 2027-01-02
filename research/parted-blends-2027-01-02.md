# Fillets and chamfers edge by edge (2027-01-02)

Roadmap 10.9 (RM-058), follow-up of [The next reader gets the part](next-reader-2026-12-31.md). SolidCraft 0.80.0.

## What fails in parts that are read

Six corpus parts are read, but SolidCraft does not build what is written:

| Part | What SolidCraft refuses |
|---|---|
| `duncans-battery-box` | a chamfer of 0.8 mm beside corners chamfered in the step before: "the largest distance that fits is 0.7999 mm" |
| `norcot-creality-k1-max-glass-lid-raiser` | a chamfer on both sides of 5 mm wide arms: "one blend runs inside the band another takes off a face they share" |
| `remix-bambu-lab-spool-adapter` | a 3 mm fillet over the whole width of a 3 mm wall with ribs |
| `simple-ptfe-tube-cutter` | a chamfer round a bore that runs into another cut |
| `y-rod-holder` | a join and a side cut of two outlines that touch, and the chamfers after them |
| `bambu-lab-nozzle-wiper` | a cut whose edge lies 0.00005 mm beside another |

Five of the six have a fillet or chamfer among it. Tried on the designs themselves:

| Remedy | Built |
|---|---|
| the blends before the side cuts | 0 of 2 |
| the size 0.1% smaller | 0 of 2 |
| one feature per level | 1 of 3 |
| **one feature per edge** | **2 of 5** (the first two) |

## What was built

`Design::part_blends` writes each edge of a fillet or chamfer as a feature of its own. All of them keep the one size
parameter, so a change still reaches every edge. It is the next try (`ImportResult::next_try`) of a design SolidCraft
**refuses**, before the part goes to the next reader. A design that builds but is not the part skips it: in none of the blind
parts did it help there. At most ten designs are staged now (eight before).

## Result

| | Before | After |
|---|---|---|
| The six parts above, full | 0 | 2 |
| Blind, new family `edged` (one chamfer along every outer edge), seed 27302 | 21 of 24 | 22 of 24 |

The two corpus parts also rebuild after parameter changes (4 of 4 each), so both count as full.

The table was measured before the arcs in cuts (roadmap 5.5), which make `norcot-creality-k1-max-glass-lid-raiser` full by
themselves. On top of them this change adds `duncans-battery-box`: the fresh parts go from 14 to 15 of 50, the older sets
stay at 48 of 108, and no part is lost.

Fillets that meet in a corner do not gain: a single one ends in the corner, where SolidCraft finds no room for the ball.

## Next

In most `edged` parts the combined and the blended reader miss the small triangle where three chamfers meet, and the part is read as a
block with eight or more side cuts. One chamfer over all the edges of the sharp block would be the design its author made, and can be edited as one.
