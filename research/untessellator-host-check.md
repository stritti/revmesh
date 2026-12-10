# SolidCraft host check for the Untessellator spike

This follows the [offline surface-fitting spike](untessellator-spike.md).
It does not add Untessellator to the importer or change the fallback.

## Corner plate: the pitch really moves the bores

The test imports the vendored STL through `file.import` with `revmesh.stl` on
SolidCraft CLI 0.60.0 using the WASM package built from revmesh main at `b03cfbe`.
It saves the imported design, changes `hole_row_1_pitch` through the host's
parameter interface, and remeasures the finished body with `inspect.holes`.

| Run | Resolved pitch | X coordinates of the three Ø5 through bores | Geometry check |
| --- | ---: | --- | --- |
| Baseline | 22 mm | 10, 32, 54 mm | Pass |
| Actual edit | 24 mm | 10, 34, 58 mm | Pass |
| Inert binding (scratch copy only) | 24 mm | 10, 32, 54 mm | Rejected as a 24 mm pattern |

Every bore in the row stays at Y = 10 mm; the first remains at X = 10 mm.
The plate bounds and the separate Ø6 bore at (10, 38) mm stay unchanged.
Both edits rebuild without feature errors and with the same volume to numerical
precision, so neither a clean rebuild nor a volume comparison detects the inert
binding. The existing `example-cli` CI job now checks the geometry directly.

```sh
cargo xtask dist
SOLIDCRAFT_CLI=/path/to/solidcraft-cli bash scripts/example-cli.sh
```

## PTFE bracket: fitted surfaces are not yet editable features

The checksum-pinned [PTFE bracket fixture](../corpus/printables-typical.json) was
tested without changing its coordinates or the importer. The current revmesh
package kept it as an 11,614-triangle mesh. The native SolidCraft path was tested
via `file.insert_mesh` in millimetres, `component.activate` and `mesh.convert`
with `repair` off. Untessellator STEP exports from the offline spike were
opened separately with `solidcraft-cli eval <file.step> --json-out <report.json>`.

| Path | SolidCraft result | Feature history |
| --- | --- | --- |
| revmesh file importer | Original mesh retained | No reconstructed features |
| Native Standard, 0.05 mm | Closed solid, 10,075 planar faces | Mesh conversion feature |
| Native Reconstruct, 0.05 mm | Closed solid, 67 exposed faces, 1,220.973 mm³; no feature error or warning reported | Mesh conversion feature |
| Untessellator STEP, 0.02 mm | Open body, 942 exposed faces; no enclosed volume | One imported base feature |
| Untessellator STEP, 0.05 mm | Closed body, 67 exposed faces, 1,220.973 mm³ | One imported base feature |

For the 0.05 mm STEP, the host warned that some edges did not lie on their
surfaces (largest reported edge/surface gap about 0.388 mm). That is a STEP
import diagnostic, **not** a source-to-rebuild deviation or directly comparable
with Untessellator's sampled fit residual. Closed status and the nearby native
Standard volume (1,221.018 mm³) do not establish geometric fidelity.

For the native Standard STL export at 0.005 mm chord tolerance, revmesh's
4,000-point, area-weighted comparator measured maxima of about 0.000018 mm
source-to-rebuild and 0.000015 mm in reverse. This is a geometric control,
not an editable reconstruction.

On the 0.05 mm STEP, `inspect.holes` identified two pairs of coaxial wall
segments (Ø3 and Ø6 mm, along Y at X ≈ 111.582 and 150.582 mm, both at
Z ≈ 439.400 mm), and an oblique Ø4.2 mm passage with the fitted axis
`(-0.906308, 0.422618, 0)`. The inclined passage has no hole feature in the
timeline; the straight segments are also part of the imported geometry.
For the straight mounting bore at X ≈ 111.582 mm, a direct check on the source
STL corroborated the fit. Filtering for facets whose vertices match the
fitted radius within 0.001 mm and whose winding gives an inward radial
normal found 110 inner facets for Ø3 and 154 for Ø6. The Ø3 wall spans
Y = 384.200–386.200 mm and the Ø6 wall spans Y = 386.200–387.200 mm;
both have ring samples at each end. These source-wall bounds, rather than a
STEP inspection point, are the starting reference for an editable hole.

**Decision:** Keep the existing fallback. Do not add a production dependency
or use the STEP as a replacement. A useful next experiment must contribute at
least one locally validated hole, with a working diameter or position edit,
on the correct region; fewer faces or a closed body alone are not a pass.
