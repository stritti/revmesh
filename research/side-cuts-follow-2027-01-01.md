# Cuts from the side follow their layer (roadmap 11.3, 2027-01-01)

Follow-up of [the staged edge names](staged-edge-names-2026-12-31.md), which left the snap-fit hinge "unchecked" because its
side cuts kept their place when a layer got longer. Base: `35188fe`. SolidCraft 0.79.0.

## What was wrong

Bores, countersinks, slots, windows and bevels cut into a part in layers were written at their distance from the
bottom of the part. When a layer below got longer, the layers above moved and the cuts stayed: the part rebuilt without
an error and was another one. RM-024 does not see this, as it only counts feature errors.

Measured by making each of the first six layers of a part 3 mm longer. Where no cut reaches into that layer, the volume must grow
by as much as the same design without its cuts does; cuts that keep their place in their layer take away the same as before.

| | Changes that can be judged so | Wrong body before | Wrong body after |
|---|---|---|---|
| 33 blind parts with side cuts (seeds 48213 and 61204) | 76 | 29 | 0 |
| 11 corpus parts with side cuts | 18 | 17 | 0 |

The measure is a lower bound: a cut that stays behind inside one thick layer takes away the same volume.

## What was built

Each cut is placed from the end of a layer, as an expression of the layers' lengths (`recognize/stack/level.rs`):

1. the end of the part it is open to, so that it stays open;
2. else a layer's end it starts or ends at;
3. else the layer's end nearest to its middle: the one it crosses, or the nearer end of the layer it lies in.

Bores and countersinks carry the expression in their position parameter; a drawn cut lies on a sketch plane whose origin
is the expression. This holds for every axis and every angle across the layers. Pins use the same levels.

## Measured

| | Before | After |
|---|---|---|
| Public corpus, fully recognised | 46 of 108 | 47 of 108, none lost |
| `snap-fit-modular-hinge` | rebuilt, but "unchecked" | full, 4 of 4 parameter changes |
| 36 blind parts with side cuts, rebuilt and edited (+1 mm) | 33 full, 132 of 132 changes | the same |

The sealed holdout is reported in the pull request.

## Open

- A cut that spans a whole layer does not stretch with it: it keeps its height and moves with one of its ends. A
  window through exactly one layer then leaves a rest of it when that layer gets longer.
- Cuts of designs that are no layers (`combined`) are placed as before.
