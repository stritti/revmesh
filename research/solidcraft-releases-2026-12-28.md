# What SolidCraft 0.69–0.76 offers revmesh (2026-12-28)

Reviewed: every stable release after 0.68.0 (the v0.13.0 baseline's host) up to 0.76.0. Sources:
the SolidCraft repository at each tag (commit history, `docs/plugins.md`, command schemas, WIT) and
the release notes of 0.72.0, 0.74.0 and 0.75.0. The notes of 0.76.0 and 0.73.0 could not be fetched,
those of 0.69–0.71 were not read in full; these versions are covered from the source only.

The vendored WIT needs no change. The sandbox still allows only `document.inspect`,
`inspect.measure`, `model.edges`, `model.faces` and `timeline.roll_to`
(`EVALUATE_COMMANDS` in `crates/engine/src/plugin.rs`, 0.76.0). Every newer inspection command
below can therefore be used by our scripts through `solidcraft-cli`, not by the plugin.

## Useful

| Since | Host change | Use in revmesh | Package |
|---|---|---|---|
| 0.76.0 (#41722) | An importer's next staged design reuses the features the previous one already built, also after `evaluate.reset` | Several candidates per import that share their leading features: search assemblies, with and without ring blends, shell against plates | RM-058 |
| 0.74.0 (#39574) | `pointcloud.deviation` measures a mesh body's vertices against a solid's exact faces | Mesh-to-solid distance without the export's tessellation error | RM-059 |
| 0.73.0 (#36406) | `inspect.section.measure`: area, perimeter, centroid and holes of a plane's cut, on exact faces | Compare sections of the rebuild with the mesh's own (`revmesh_core::sections`); finds errors that cancel in the volume | RM-059 |
| 0.75.0 (#40559) | `inspect.check_body`: crossing faces, open, crowded and short edges, with a verdict | An extra signal in the corpus run, not a gate (see below) | RM-059 |
| 0.70.0 | `inspect.distance_to_body`: signed distance and closest face for given points | Names the face, so the feature, that deviates | RM-059 |
| 0.75.0 (#35562) | Convert Mesh can keep the mesh beside the solid (`replace_source: false`) | The original as a reference next to a solid without parameters | RM-060 |
| 0.76.0 | Sketches and picks on a converted mesh survive edits that leave the mesh the same | Solids without parameters become easier to design on; nothing to do | – |
| 0.76.0 (#36445, #40966) | A chain of cuts stores shared geometry once; large pin patterns join faster | Lower rebuild cost of parts with many features; nothing to do | – |

For packages that already exist:

- **RM-049 (shell):** many Shell fixes in 0.73–0.76; since 0.76.0 (#40671) a shell that lost its main
  hollow is refused instead of reported as built. 0.75.0 still lists cases that leave material solid
  (#34146, #37404, #38217). Try the native shell again on 0.76.0, with floor plates plus ring as the
  fallback when the host refuses or the volume is off.
- **RM-028, RM-029, RM-052 (loft, sweep):** Solid Sweep (0.70.0), smooth ends for solid lofts along
  three or more rails (0.75.0, #36014), paired circle starts (0.76.0, #34857). A sweep round a closed
  path with sharp corners can come out too small (#38472, #41220): probe before writing.
- **RM-030 (sheet metal):** Recognize Sheet Metal can keep each bend's own radius (0.75.0, #39206), so
  a rebuilt solid could be handed to the host instead of inferring bends ourselves. Feasibility only.

## Measured

`solidcraft-cli` 0.75.0 and 0.76.0, revmesh 0.15.0 (main `4fc3c8f`), cloud container.

- **Cache reuse does not speed up small imports noticeably.** `plugin test` on the four rim and ring
  blend fixtures, best of two runs, 0.75.0 → 0.76.0: `ring-blends` 6.70 → 6.26 s, `rim-blends`
  8.29 → 7.61 s, `hole-rims` 1.99 → 1.96 s, `pocket-rims` 1.02 → 1.14 s. That is within or near the
  noise of two runs, and it compares whole releases, not the cache alone. Evaluating the finished
  `ring-blends` design takes 0.06 s in total, so there is little to save there. The benefit has to be
  shown on designs with an expensive rebuild before a second candidate becomes standard.
- **Check Body misses the known bad solid.** The Skådis screw adapter, converted with `reconstruct`,
  is reported as closed with 0 errors and 0 notes by 0.75.0 and 0.76.0, yet 0.76.0 refuses to export
  it: "tessellation: face 0 (plane): boundary crosses itself". Our own test of planar face
  boundaries in `revmesh_core::solid` stays necessary.
- `inspect.distance_to_body`, `inspect.section.measure` and `pointcloud.deviation` answer on 0.76.0
  as documented. With `replace_source: false`, mesh and solid stand in one design, so one script can
  convert and measure.

## Not useful now

New in these releases but without a use here: T-spline, cage and surface tools, drawings, joints,
STEP import speed, plugin panels and workspaces (the importer has none), and MCP modelling (only for
the external path, RM-031/032).

The host's open problems confirm the gates rather than relax them: a boss's foot round can be up to
13 % off (#42380), and a chamfer too large for a slanted shaft end is reported as built but cuts too
little (#40576). Such errors can stay below 1 % of a part's volume; only the surface distance shows them.
