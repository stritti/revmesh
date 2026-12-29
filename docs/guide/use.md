# Use

1. On the **Insert** ribbon tab, the plugin has its own **revmesh** group with the **stl** button
   (the same entry is in the Plugins menu: **Model** tab › **Plugins** group label › **revmesh ›
   stl**). SolidCraft's own *File › Open* keeps using its built-in mesh import for `.stl`, so
   revmesh is reached through the Insert tab or the Plugins menu.
2. The dialog asks for **Units** — `mm` (the default — mesh files are unitless and read as
   millimetres) or `inch`, converted to millimetres (× 25.4) and noted in the report — and for
   **Align slanted parts to the axes**: a part lying askew in the file is built straight and
   turned to where it lies by its last feature, `Turn1` (its parameter `turn` is the angle),
   reported as `revmesh.slanted`; with this option the turn is left out and the part stays
   straight, its corner where it was, reported as `revmesh.aligned` (roadmap 8.5).
   **Approximate unrecognisable parts** (off by default) may write a recognised core while
   omitting unsupported geometry; this is not a verified complete or hybrid reconstruction.
   Keep the source file and review the report before using the approximation.
   What the import makes of the file it decides itself: features are recognised and the part is
   rebuilt parametrically where possible; where nothing is recognised, the import tries to open the
   part as a [solid without parameters](/guide/recognition#solid-fallback), and otherwise — or when
   the file is too large for recognition — keeps the mesh as it is; the report says why (a file too large for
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
recognised arrives as a solid without parameters where SolidCraft's conversion matches the mesh, else
as a mesh body, and the report says why.

::: tip Try it
Import
[`plugin/revmesh/tests/plate-holes.stl`](https://github.com/stritti/revmesh/blob/main/plugin/revmesh/tests/plate-holes.stl)
from the repository, or one of the [examples](/guide/examples): everyday parts with pictures
and the parameters each one gets.
:::

Which parts are recognised, and which parameters they get, is on
[What the import recognises](/guide/recognition).

## Converting a mesh body

Starting with revmesh v0.10.0, the separate `revmesh-convert` plugin is no longer distributed.
To convert a mesh body already in the open design, select it and choose
**Surface › Mesh › Convert Mesh** in SolidCraft, or search for **Convert Mesh** in the command
palette (`mesh.convert`).

- **Standard** (default) converts a closed mesh with a constant cross-section into analytic planar
  and cylindrical faces. Other closed meshes become faceted solids.
- **Reconstruct** fits planes, cylinders, cones, spheres and tori to regions of the mesh. It can
  keep facets where no suitable surface fits or joins its neighbours. It requires a single
  closed body.

SolidCraft applies its own mesh requirements; see the [SolidCraft v0.62.0 file guide](https://github.com/tangency-labs/solidcraft/blob/v0.62.0/docs/book/src/guide/files.md).

The native command builds a solid but does not promise a revmesh-style feature history. To recover
editable sketches, extrusions, holes and driving dimensions where revmesh recognises them, import
the original mesh file with the revmesh plugin as described above.

[Compare both workflows and what you can edit](/guide/comparison#solidcraft-convert-mesh-vs-revmesh).

## Limits

Mesh input (STL, OBJ, PLY): up to 256 MiB (`MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs`).
Recognition runs up to 2 M triangles — every readable file fits under that
(`MAX_RECOGNITION_TRIANGLES` in `crates/revmesh-core/src/import.rs`); between that and 4 M
triangles (`MAX_SIMPLIFY_TRIANGLES`) the import first merges coplanar facets losslessly and then
recognises the smaller mesh (the report says so, code `revmesh.simplified`); a larger file is kept
as a mesh. A user-initiated import runs with the host's effective 4 GiB memory (the 128 MiB, 120 s
and 10¹¹ fuel requested in `plugin/revmesh/plugin.json` only govern install-time checks and hooks);
the file is still streamed in 1 MiB chunks, and recognition peaks at ≈ 520 MiB at the gate
(binary STL; OBJ and PLY hold shared vertices, so they expand
less). Measured numbers and the reasoning behind them:
[Architecture](/architecture#limits-inside-solidcraft).
