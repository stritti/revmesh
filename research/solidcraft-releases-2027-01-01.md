# What SolidCraft 0.77–0.79 offers revmesh (2027-01-01)

Follow-up of the [review of 0.69–0.76](solidcraft-releases-2026-12-28.md). Sources: the release notes of
[0.77.0](https://github.com/tangency-labs/solidcraft/releases/tag/v0.77.0),
[0.78.0](https://github.com/tangency-labs/solidcraft/releases/tag/v0.78.0) and
[0.79.0](https://github.com/tangency-labs/solidcraft/releases/tag/v0.79.0) (read as summaries), the
repository between the tags, and `solidcraft-cli` 0.79.0.

The vendored WIT needs no change, and the sandbox still allows only the same five commands
(`EVALUATE_COMMANDS`). Nothing here raises the recognition rate by itself.

## Useful

| Since | Host change | Use in revmesh | Package |
|---|---|---|---|
| 0.78.0 (#36346) | `inspect.compare` finds deviations between two bodies on the exact faces, no longer on display triangles; one body may be a mesh | The distance from the rebuild back to the source, with the places | RM-059, [built](rm059-exact-fidelity.md) |
| 0.79.0 (#43958) | Thin Extrude can close its `start`, `end` or `both` (`close_ends`) | A tray or hollow part as one feature with one wall thickness, where floor and wall are equally thick | RM-049 |
| 0.79.0 (#36773) | `inspect.section.curves` returns a plane's cut as exact lines, arcs and curves | Compare sections of the rebuild with the mesh's own; needs no sketch | RM-059, not used |
| 0.79.0 (#44865) | `run` and `eval` name a sketch that did not follow its constraints | A wrong sketch shows before its geometry is measured | RM-059, not used |

Tried: a rectangle of 40 × 30 mm, extruded 10 mm as a thin wall of 2 mm inside with `close_ends: start`, is
one closed solid of 4512 mm³, as calculated (12000 − 36 · 26 · 8).

## No action

- Convert Mesh's Reconstruct keeps a step lower than its tolerance (0.78.0, #41853).
- `solidcraft-cli compare` (0.78.0, #37339) lists the bodies that differ between two saved designs.
- OpenSCAD export (0.78.0, #42448), Circular Pattern by total angle and spacing (0.79.0, #41534).

## To watch

The known problems of 0.79.0 say that a fillet or chamfer can move to another edge after a size change
(#44858, #45098, #45115), and that a later fillet can lose its edge when an earlier one starts to round
another corner (#45384). Not tested on revmesh's designs, whose edges are
[named in stages](staged-edge-names-2026-12-31.md).
