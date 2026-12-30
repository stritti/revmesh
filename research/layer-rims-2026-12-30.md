# Rounds and chamfers at a layer's end (2026-12-30)

Roadmap 11.4, follow-up of [Rounds and chamfers that end on a wall](ended-rims-2026-12-30.md) and
[Layers with side cuts](layer-sides-2026-12-29.md). SolidCraft 0.78.0, base `8ae5a43`.

## What the other 64 parts stop at

Recounted on `8ae5a43`, by the furthest stage of the combined recogniser:

| Parts | Blocker |
|---|---|
| 24 | curved surface that is no cylinder the readers know |
| 20 | cuts the readers cannot explain (18), or too many of them (2) |
| 12 | silhouettes with too many edges (7) or that touch themselves (5) |
| 8 | openings with curved sides (3), edge bands (3), a hole, a top edge |

The blocker's name says little about the shape behind it. So the layer reader ran over all 64 parts, and what
it could not explain was sorted by geometry. Most frequent, in about 20 parts: rounds and chamfers along the edges at
a layer's end that a slot, a notch, a hole or a round wall has cut into pieces. `rim_core` finds such bands by the
mesh's edges and gives up there.

## What was built

- **Reading by distance** (`stack/layers/rims.rs`). The layers are known by then. How deep a facet's corners lie
  below the layer's end (h) and how far inside its outline (d) says whether it lies on a round, (r−d)² + (r−h)² = r², or
  on a chamfer, d/w + h/a = 1, and of which size. No facet needs its neighbours, so it does not matter what cut
  the band into pieces.
- **All or nothing per edge.** A rim must reach from the wall to the level and cover every free piece of the edges it
  runs along, else the part stays as it was. The sections with the rims taken out must match the mesh at every height,
  and the volume must match too.
- **Written as features.** The part in layers comes first, then a fillet or chamfer on the sharp edges, with
  `tangent_chain: false` where the edge goes on untreated.
- **The plugin's second try.** When SolidCraft cannot rebuild a design with rounds or chamfers taken out, the plugin tries
  again without them. It leaves the layers' rims out only if the first design had them from there: one blind part
  whose first design fails is rebuilt with them on the second try.
- **The last reading tried.** Plain layers and layers with cuts come first. A band that reads as a cut keeps doing so
  unless the rim explains all of it.
- **Openings that stay the same in a tapering layer** use the corners of its lower end at both ends. Before, two
  readings of one circle differed by micrometres and the layer was refused.

Two parts the tests used to expect as refused are now read and rebuilt: a plate with rounded corners and a chamfer of
the same size (exact), and a rounded box with a triangular opening (largest distance 0.003 mm).

## Results

| | Before | After |
|---|---|---|
| Corpus, full | 44 of 108 | 46 of 108 |
| Sealed holdout, full (aggregate only) | 4 of 24 | 6 of 24 |
| Blind `crossed`, fresh seed 64207, 24 parts | 17 | 20 |
| Blind `crossed`, seed 41, 24 parts (used during development) | 15 | 19 |
| Blind, all families, seed 80931, 128 parts | 113 | 114 |

`crossed` is a new family in `scripts/blind-parts.py`: a plate with a fillet or a chamfer all along its upper edges,
sometimes the lower ones too, cut afterwards by slots, notches and round bites.

Newly recognised: `star-grip-knob` (largest exact distance 0.003 mm) and `ipad-halter-ipad-mount` (0.02 mm). No corpus
part and no blind part was lost. `remix-bambu-lab-spool-adapter` is now recognised too, but SolidCraft cannot rebuild the
design, so it stays a mesh.

**Run time.** The extra reading runs on parts nothing else has read. It begins with the sections of the reading before it.
On five
corpus parts that stay meshes, among them the two worst cases found, recognition took 0.92 to 1.30 times as long as before
(14.1 → 18.2 s and 7.6 → 9.7 s at worst).

The main bodies of `tablet-stand` and `cable-organizer-clip` are now read as well. Their files stay meshes because of their
other bodies.

## Tried and dropped

- **Engraved letters** as cuts with islands: no part gained.
- **Rims inside a part whose other blends were taken out first**: several fillet stages came out that SolidCraft refuses.
  So they are read for the whole part only.
- **Any side the facet faces**: a corner far from a side can lie at the right distance from it by chance. It must lie
  beside the side or be nearest to it.

## Still open

- Parts another recogniser takes first with a design that deviates or fails (RM-058): 6 of the 9 blind `crossed` parts
  of both seeds that still fail.
- SolidCraft refuses some fillets and chamfers near a cut as too large for the faces beside them.
- Among the corpus parts: chamfers where two bores cross, countersinks on bores across the layers, engraved
  text, silhouettes of slots with bridges. Each concerns few parts.
