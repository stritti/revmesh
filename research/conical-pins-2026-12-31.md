# Turned pins with a conical tip (roadmap 11.3, 2026-12-31)

Follow-up of [what still stops the parts refused with unexplained cuts inside](inside-causes-2026-12-31.md),
which named the hinge and snap-fit parts as the best candidate. Base: `486f96d` (0.18.0 and #410). Rebuilt with
SolidCraft 0.79.0 (the first runs with 0.78.0).

## What was missing

The layer reader (`stack::layers`) knows cones that are cut in, and whole layers that narrow. A pin does neither:
its section changes inside a layer where nothing else's does, and where its neck ends would be a level of its own
in the middle of a bore beside it.

## What was built

1. The tips are found among the facets that lie on no wall: a cone round the layers' axis, its narrow end
   closed by a cap, the edge between them sharp or rounded (`stack/layers/sides.rs`, `pins.rs`).
2. The pins are taken out of the mesh, the place each stood on is closed, and the rest is read as any part.
3. The design joins them again: a cylinder for the neck, a cone for the tip, a fillet for a rounded nose, all with
   parameters (`pin_<n>_…`).

Pins are tried before layers that narrow as a whole. A cone standing on a plate is therefore a pin now, not a drafted
layer: one feature with its own two diameters.

Three faults of the layer reader that the snap-fit hinge showed are fixed with it, each for any part:

- The two halves of an arc of more than a half circle were two circles micrometres apart, which left steps of
  that size between layers (294 edges instead of 136 on the hinge). They are one circle now, with one diameter: two
  driving diameters on one circle made any change of one of them fail.
- A side of the outline that a cut takes away was read where the cut ended. It now lies in the cut.
- Rounded corners of a recess that only its floor holds together are read one by one.

## Measured

| | Before | After |
|---|---|---|
| Blind `pinned`, seed 61204 (used while building) | 5 of 40 | 40 of 40 |
| Blind `pinned`, seed 16307 (fresh) | 5 of 40 | 40 of 40 |
| Other blind families, seed 48213, 154 parts | | 12 designs differ, all with the result they had, none lost |
| Public corpus, fully recognised | 46 of 108 | 46 of 108, none lost |
| `snap-fit-modular-hinge` | solid without parameters | read and rebuilt within 0.001 mm, but "unchecked" |
| Sealed holdout, fully recognised | 6 of 24 | 6 of 24 |

The snap-fit hinge does not count as full: only one of the four checked parameter changes works. Its last chamfer covers 36
edges, not all of which have a lasting name, so all of them are picked by points, and points do not
follow when a layer gets longer. All 40 parts of seed 61204 pass four of four changes.

A pin's foot is written as the end of the layer it stands on, so it follows that layer. The corpus run was made just
before that was added; the hinge, the only corpus part with a pin, was measured again and its row is the same.

Time over the 154 parts without pins: 481 s before, 487 s after. The new family `pinned` in
`scripts/blind-parts.py` builds plates in layers with one or more pins from SolidCraft's own features.

## The other half of the guess: bands that turn a corner and stop at a wall

The earlier note guessed that such bands, together with pins, could reach the two other hinges. Measured, they do not:

- 24 generated plates with a chamfer or round that turns a corner and stops at a wall: 23 are read and rebuilt already.
  One is read, but its rebuild fails; not looked into.
- `hinge-print-in-place`: the round of its second body runs on from the plate through a concave fillet round the
  knuckle.
- `reversible-hinge`: countersunk bores across the layers, and bands and pins that its legs trim.

So nothing was built for it.

## Open

- Fillets and chamfers with an edge that has no lasting name: every edge of the feature falls back to points.
- Side cuts keep their place in the part when a layer below them changes; pins no longer do.
