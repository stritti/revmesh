# Layers with cuts from the side (2026-12-29)

Roadmap 11.3, rank 8, the next step named in [Parts in layers](layers-2026-12-28.md). Measured against
main `f281105` with SolidCraft 0.76.0.

## What stopped the parts

Eight corpus parts are layers but for a few per cent of their surface. What is off the layers there:
bores and windows across the axis, countersinks, bracing slants and bevels, and the conical tips of
drilled holes. Three things hid the shape:

- crowns of a finely meshed bore look like levels, so the part fell into needless bands;
- a slant starts and ends at heights where no facet lies flat, so real levels were missing;
- at a single height a section shows the part with a bite taken out of it.

## What was built

`stack::layers::sides`, tried last, after the blends:

1. Levels come from facets that are truly flat, and from closed level rims and the ends of slants.
2. A band's outline is what its heights say together: the widest reading, completed by the others.
3. Facets on no wall are put aside, joined into patches and read as a bore, a cone or a prism cut.
4. Proof: every facet lies on a wall or on its cut (corners, edge middles, inner points), the cuts
   agree with the mesh's section at every height, and the volume gate stays at 1 %. A cone fitted to a
   twisted taper and a bevel whose middle only touched an edge were accepted by weaker checks.

Cuts are written as cylinders, cones and sketch extrusions with their own parameters.

## The plugin's candidate limit

The plugin tries a bounded number of candidates per part, the measuring tools tried any number. The new
attempt is the last one, and the cores without rounds before it used up the 16. Two of five blind
parts tried in the plugin stayed a mesh although the measurement counted them, and so did two of the
six corpus parts gained here. The limit is 48 now, and `classify` and `import` measure with it.
In the plugin itself, over the 101 downloaded corpus parts: every part counted as full is now written with
its features, none stays a mesh. The price is time on parts that are refused, up to 2.4 times as long,
and 1354 → 1632 s for all of them (two runs side by side on a busy machine); no import ran into a host
limit for it.

That run also showed three parts the plugin could not open at all (`desk-organizer`,
`prusa-mini-lcd-back-cover-upgrade`, `super-simple-universal-controller-wall-mount-ps4`), on main too:
SolidCraft ends an import whose log message is longer than 1024 bytes, and its own error texts, which
the plugin logs, can be longer. They are cut now, and the three open as meshes.

## Results

| | Before | After |
|---|---|---|
| Corpus, full | 29 of 108 | 35 of 108 |
| Corpus, checked solid | 10 | 8 |
| Corpus, partial | 1 | 1 |
| Corpus, mesh | 68 | 64 |
| Blind `sided`, seed 60618, 26 parts | 10 | 25 |
| Blind, 8 families, seed 60617, 111 parts | 92 | 96 |
| Drilled blind holes with a tip, 8 probes | 0 | 8 |
| Sealed holdout, full (aggregate only) | not measured | 4 of 24 |

Gained: `prusa-steel-sheet-holder`, `hexagon-a4-paper-tray`, `corner-bracket-collection`,
`milwaukee-packout-wall-mount`, `ikea-skadis-skadis-wall-mount-screw-adapter` and
`ikea-platsa-modular-dual-prusa-enclosure`. No part was lost, in the corpus or in any blind run. The
blind limits were 60 s per part before and 120 s after; `multi-004` runs into both. Both seeds were
drawn after the recogniser's last change; seeds 4711 and 9137 were looked at while building.

The cuts search read the same mesh section again and again. It keeps them now: two blind parts went
from 55 to 6 s and from 50 to 4 s.

## Still open

- Countersunk or chamfered cross holes, and side cuts at other angles (`phone-holder`; done since, see
  [Side cuts at any angle](slanted-side-cuts-2026-12-29.md)).
- Convex features on the side, such as pins.
- `kitchen-foil`, a spacer for the Framework laptop and an Xbox stand still stop elsewhere.
- Some `sided` parts are taken by the combined recogniser first, whose design misses the gate
  although the layers fit (RM-058).
