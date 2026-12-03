# Use

1. On the **Insert** ribbon tab, the plugin has its own **revmesh** group with the **stl** button
   (the same entry is in the Plugins menu: **Model** tab › **Plugins** group label › **revmesh ›
   stl**). SolidCraft's own *File › Open* keeps using its built-in mesh import for `.stl`, so
   revmesh is reached through the Insert tab or the Plugins menu.
2. The dialog asks for **Units** — `mm` (the default — mesh files are unitless and read as
   millimetres) or `inch`, converted to millimetres (× 25.4) and noted in the report — and for
   **Align slanted parts to the axes**: with it, a part whose axis lies slanted in the file is
   written as a parametric part aligned to the axes (its corner where it was), reported as
   `revmesh.aligned`; without it such a part stays a mesh (roadmap 8.5).
   What the import makes of the file it decides itself: features are recognised and the part is
   rebuilt parametrically where possible; where nothing is recognised — or the file is too large
   for recognition — the mesh is kept as it is, and the report says why (a file too large for
   recognition but small enough for the lossless facet merge is simplified first and then
   recognised, see [Limits](#limits)).
3. Its button chooses the mesh file (`.stl`, `.obj` or `.ply`). It opens as a new, unsaved
   design.
4. The **Import report** follows: a summary, one line per kind of change, and everything in
   detail under *Details*. **Plugins › Last import report…** shows it again later. For programs,
   the report's `details` carries a versioned schema (`revmesh.report/1`) with the measured
   metrics — volume error and largest surface deviation, explicit `null` when not measured — and
   every item's stable `code` (`revmesh.*`), so a report can be parsed back and compared across
   runs (roadmap 10.2).

A recognised part arrives as a timeline (sketch, extrusion, holes, fillet) with its sizes as
parameters in the parameter panel: change `base_t` or `hole_1_d` and SolidCraft rebuilds it. The
report also lists the surface deviation per recognised face — how far the mesh's facets lie from
the ideal faces (a hole's facets bow inside its true circle by their sagitta; a box rounded all
over reports its rounded surface; a combined or stacked part reports its walls per extrusion or
band, labelled `extrude z side 1`, `band 2 side 3`). A part that is not
recognised arrives as a mesh body, and the report says why.

::: tip Try it
Import
[`plugin/revmesh/tests/plate-holes.stl`](https://github.com/stritti/revmesh/blob/main/plugin/revmesh/tests/plate-holes.stl)
from the repository, or one of the [examples](/guide/examples): everyday parts with pictures
and the parameters each one gets.
:::

Which parts are recognised, and which parameters they get, is on
[What the import recognises](/guide/recognition).

## Converting a mesh body

A mesh body that is already in the open design (opened through SolidCraft's own *File › Open*, or
an import that was not recognised) converts in place with the **revmesh-convert** package:

- **Mesh bodies panel**: the **Mesh bodies** button in the Model tab's revmesh-convert group opens a
  docked panel that lists the design's mesh bodies, and only those. Pick a row (it selects the body
  in the model) and press **Convert**. **Refresh** updates the list after the design changed. A
  body imported in one step together with other bodies is listed as not convertible, because the
  conversion would delete the others with it.
- **convert** button: the same conversion from the ribbon, for the body picked in its dialog (a
  body selected before opening it is filled in).

The body is recognised exactly like a file import and replaced by its parametric history in one
undo step, with the volume checked against the mesh within 1 %. If nothing is recognised, the body
stays a mesh and the report says why. Bodies over 16,384 triangles cannot be read by a plugin yet
and stay meshes (roadmap 8.6).

## Limits

Mesh input (STL, OBJ, PLY): up to 64 MiB (`MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs`).
Recognition runs up to ≈ 335k triangles — about 16 MiB of binary STL
(`MAX_RECOGNITION_TRIANGLES` in `crates/revmesh-core/src/import.rs`); between that and 500k
triangles (`MAX_SIMPLIFY_TRIANGLES`) the import first merges coplanar facets losslessly and then
recognises the smaller mesh (the report says so, code `revmesh.simplified`); a larger file is kept
as a mesh. Runtime: 128 MiB memory, a 120 s deadline and 10¹¹ fuel, as requested in
`plugin/revmesh/plugin.json`. The file is streamed in 1 MiB chunks, so recognition of a 16 MiB
file peaks at ≈ 90 MiB in memory (binary STL; OBJ and PLY hold shared vertices, so they expand
less). Measured numbers and the reasoning behind them:
[Architecture](/architecture#limits-inside-solidcraft).
