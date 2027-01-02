# The SolidCraft design format, as revmesh writes it

SolidCraft's document format is internal and has no published schema. This page records what
revmesh relies on, learnt from designs SolidCraft saved as JSON (verified against 0.80.0) and
from hand-written files opened in it. Re-check it with every SolidCraft release.

## Version

`"format": "solidcraft/110"`: the format SolidCraft 0.80.0 saves itself, and revmesh
writes exactly that. An older format would still open, but SolidCraft then runs its upgrade steps on
every import, and those mark each feature with legacy flags (`least_face_piece_order` on every
feature, `mirror_outward` on every hole) that keep the imported history on an older build's
behaviour. Two gates keep the format current: the `SolidCraft version` workflow compares `FORMAT`
with the highest `crates/doc/src/format/v<N>` at the pinned tag on every PR and every week, and
`cargo xtask plugin-test` (also `cargo xtask design-format`) compares it with the format the pinned
`solidcraft-cli` saves.

### Upgrading the format

When a SolidCraft release saves a newer format, both gates fail. The `SolidCraft version`
workflow then performs the steps below on its update PR automatically — bump `FORMAT`,
regenerate the golden designs, prove the bump with `cargo xtask design-format --from <old>` — and
stops instead of opening the PR when the proof fails, i.e. when an upgrade step would change what
revmesh writes. Then:

1. Read the change files `crates/doc/src/format/v<N>/*.rs` of every new format at the release tag
   in tangency-labs/solidcraft, above all those with a `pub fn step` (they rewrite older designs as
   they open) and those touching a feature revmesh writes.
2. Bump `FORMAT` in `crates/revmesh-core/src/design/mod.rs` and run
   `SOLIDCRAFT_CLI=… cargo xtask design-format --from solidcraft/<old>`: it imports every fixture
   (`plugin/revmesh/tests`, `examples`) with the default options and with `align` + `approximate`,
   rebuilds each design once labelled `<old>` (upgraded by SolidCraft) and once labelled `FORMAT`
   (read as written) and fails if any body differs in name, faces, edges, volume or area. A
   difference means an upgrade step changes what revmesh writes: write what the step writes (or
   the new field it introduces) instead of relabelling.
3. Regenerate the golden designs with their documented commands
   (`crates/revmesh-core/tests/data/plate-with-hole.json`, `plugin/revmesh-convert/tests/mesh-*.json`)
   and update this page (EN and DE).

The bump from 63 to 84 (SolidCraft 0.59.0) rebuilt all 106 fixture designs identically; the
upgrade added only the two legacy flags above. The bump from 84 to 85 (SolidCraft 0.62.0) rebuilt
every fixture design identically (`cargo xtask design-format --from solidcraft/84`); the v85
upgrade steps touch construction references, extrude face names, thicken skins and tapped-hole
flanks, none of which revmesh writes. The bump from 85 to 86 (SolidCraft 0.62.1) rebuilt every
fixture design identically (`cargo xtask design-format --from solidcraft/85`); v86 has no upgrade
steps, only new optional fields (a cut's `keep_removed`, plugin-data omissions, accepted cable
routes) that revmesh does not write. The bump from 86 to 88 (SolidCraft 0.62.0) rebuilt every
fixture design identically (`cargo xtask design-format --from solidcraft/86`); v87 and v88 have
no upgrade steps that revmesh writes. The bump from 88 to 89 (SolidCraft 0.62.0) rebuilt every
fixture design identically (`cargo xtask design-format --from solidcraft/88`); v89's only upgrade
step rewrites sheet-metal rule names (RM-030, which revmesh does not write yet), and its other
changes are new optional fields and model-cache synonyms that revmesh does not write.

The bump from 89 to 90 (SolidCraft 0.65.0) rebuilt every
fixture design identically (`cargo xtask design-format --from solidcraft/89`); v90's only upgrade
step marks saved flipped Align features (`flip_moves_only`), which revmesh does not write, and its
other changes are new optional fields that revmesh does not write.

The bump from 92 to 93 (SolidCraft 0.66.0) rebuilt every
fixture design identically (`cargo xtask design-format --from solidcraft/92`); v93 has no upgrade
steps, only new optional fields and new feature kinds (Rebuild Surface, living hinge, 3D sketch
constraints, plane-at-angle `auto_base`, BOM link suppression, model-cache move records,
midsurface `tolerance`, `shown_pick`), none of which revmesh writes.

## Top level

```json
{
  "format": "solidcraft/110", "name": "", "units": "mm",
  "params": [ ... ], "features": [ ... ],
  "next_id": 5, "reserved_body_names": ["Body1"], "next_component_color_index": 0
}
```

An empty `name` names the design after the imported file.

## Parameters

```json
{"name": "base_x", "expr": "70 mm", "unit": "mm", "model": false}
{"name": "d1",     "expr": "base_x", "unit": "mm", "model": true}
```

`model: false` parameters are the user's, shown in the parameter panel. `model: true` ones belong
to features (sketch dimensions) and are driven by an expression.

## Features revmesh writes

| `type` | Key fields | Notes |
|---|---|---|
| `sketch` | `plane: {"type":"origin","name":"XY"}`, `sketch: {points, curves, constraints, counters}` | Point 0 is the fixed origin. Curves are `line`, `arc`, `ellipse` and `spline`; constraints include `length`, `diameter`, `radius`, `angle` and the rest. Curves and constraints refer to points and curves by **index**. A `length`/`diameter`/`radius` constraint names its model parameter in `param`. |
| `extrude` | `sketch` (feature id), `profiles: {"type":"all"}`, `extent: {distance, convention:"total_distance", direction:"positive"}`, `operation: "new_body"` | `body_names` lists the body it creates. A cut through everything both ways from its sketch: `extent: {distance: "0", convention: "total_distance", direction: "symmetric", through_all: true}`, `operation: "cut"`. |
| `revolve` | `sketch` (feature id), `profiles: {"type":"all"}`, `axis: {"type":"world","axis":"Z"}` (or `X`, `Y`), `angle: "360 deg"`, `operation: "new_body"` | A whole-part lathe (roadmap 11.5): the meridian profile sketched on the origin plane holding the axis (`XZ` for Z at sketch `(-r, -h)`, `XY` for X at `(h, -r)` and for Y at `(r, h)`), sides dimensioned as an outline's (`profile_<i>_len`, `arc_<i>_d`), held on the axis (a solid profile's corner on the axis `coincident` with the origin, a bored one's low inner corner a `distance_x`/`distance_y` from it driven by `revolve_r`), turned a full turn about the world axis through the origin, then a `move` to the part's axis (`revolve_0` where it starts along it). Straight round holes through the lathe that are no part of the turn (bolt holes on a pitch circle, cross holes at any angle about the axis; issue #290) follow the move as `cylinder` cuts in place, each with `hole_<n>_d` and `hole_<n>_len`. |
| `hole` | `position` (numbers), `at` (three expressions), `direction`, `diameter`, `depth` (a blind hole's, from the face; through all without it), `hole: {"type":"simple"}`, `{"type":"counterbore", cb_diameter, cb_depth}` or `{"type":"countersink", cs_diameter, cs_angle}` | `at` follows parameters; `position` is the pick SolidCraft starts from. A hole whose counterbore or countersink is on the bottom face starts there with `direction: [0, 0, 1]`. A headed hole opening on a step's level (a pocket floor facing up) is drilled from that level: `at`'s axis expression is the level's face `<top> - pocket_<n>_depth`, and a rounded rim there is filleted on the pocket's start edge (`F<Pocket<n>>:start\|F<hole>:bore:side:0`), written after that pocket. `cs_angle` is the cone's full angle; a parameter in degrees drives it. |
| `fillet` | `edge_names`, `edges` (one point per edge), `radius`, `tangent_chain: false` where the picked edges alone are treated | See below. |
| `box` | `corner` (three expressions: the lowest corner), `length` (X), `width` (Y), `height` (Z), `operation: "join"` or `"cut"` | SolidCraft's box primitive. |
| `cylinder` | `base` (three expressions: the bottom face's centre), `axis: [0, 0, 1]`, `radius`, `height`, `operation: "join"` | SolidCraft's own cylinder primitive saves `radius` as `"(10 mm) / 2"` when given a diameter; revmesh writes `"boss_<n>_d / 2"`. |
| `sphere` | `center` (three expressions), `radius`, `operation: "cut"` | SolidCraft's sphere primitive spells the field `center` (as its probe schema does); revmesh writes curved removal volumes as `ccut_<n>_x/_y/_z` and `ccut_<n>_r`. |
| `move` | `bodies: ["Body1"]`, `translate: [x, y, z]` (three expressions) | Moves the whole body; later features use world coordinates. The extrusion's face names (`F2:side:l1`) stay valid after it. The format also turns bodies: `rotate_axis` (a direction) and `angle` (an expression), about `origin` (three expressions, default the origin); the turn comes first, right-handed, then the translation. revmesh ends the design of a part lying askew in the file with one, `Turn1`: `angle: "turn"`, no translation, about the straight part's lowest corner (roadmap 6.1). The placement probe measures that SolidCraft really turns the body (RM-008). |
| `pattern` | `features: [ids]`, `pattern: {"type": "rectangular", dir1, count1, spacing1, dir2?, count2?, spacing2?}` or `{"type": "circular", origin: [3 expressions], axis, count, angle: "360 deg"}` | Counts include the original and are expressions; a parameter used as a count must have no unit (`"unit": ""`), SolidCraft refuses a length. Directions and the axis are numbers. |
| `mesh_import` | `file`, `meshes: [{name, positions, triangles}]` | Flat `x,y,z` positions, each distinct corner once, and flat corner indices into them (three per triangle); `body_names` lists the bodies. A position is a single-precision number when it survives that round trip (STL's own precision, so the file stays small), a double otherwise — parts far from the origin keep their precision. |
| `mesh_convert` | `body` (the mesh body), `tolerance` (`"0.05 mm"`), `method: "reconstruct"` (left out for the standard method) | Turns the mesh body into a solid of the same name. Without `method` for the plugs of a partly recognised part, with it for the solid fallback (`revmesh_core::solid`). |

In a design of several bodies a feature that changes material also names the only bodies it works on:
`participants: ["Body2"]`. Without it a cut works on every body it meets.

## Planes

A sketch's `plane` names one of the origin planes (only a side cut at an angle has a plane of its own). Their axes, as SolidCraft defines them
(`solidcore-record`'s `Plane`): `XY` sketches (x, y) with normal +Z, `YZ` sketches (y, z) with
normal +X, and `XZ` sketches (x, -z) with normal +Y. An extrusion with `direction: "positive"`
runs along the plane normal, so a sketch on `YZ` extrudes along +X and one on `XZ` along +Y.
revmesh writes a part standing along X or Y this way: the recognised profile's coordinates are
exactly the sketch coordinates on that plane, and the part is moved to where it is in the file by
the `move` after the extrusion, as for a Z plate.

## Combined extrusions

A part that is the intersection of outlines extruded along two or three axes gets one sketch per
outline on its axis's origin plane (the outline's corners are the sketch coordinates there, the
part's bounding box's lowest corner at the origin, so on `XZ` the second coordinate is -Z) and
one extrusion of it, `extent: {distance: "extrude_<a>_len", direction: "positive"}`, right across
the part. Each outline's sketch is dimensioned like a plate's: a `Length` constraint per driving
side driven by `outline_<a>_<i>_len` (`<a>` the axis letter) and an `Angle` on its longest
slanted side driven by `outline_<a>_<i>_angle`, so a combined part re-dimensions side by side
and re-angles in SolidCraft too. The first extrusion makes the body (`operation: "new_body"`), every further one has
`operation: "intersect"` with no `body_names` and no targets: SolidCraft intersects the existing
body, coincident faces included, as `solidcraft-cli 0.80.0` builds it. A `move` then takes the
body to where it is, its translation along each outline's axis `extrude_<a>_0`. Changing
`extrude_x_len` from 60 to 50 on `plugin/revmesh/tests/combined.stl` rebuilds to 32,500 mm³, as
computed, and `extrude_z_0 = 10` lifts the part by 10 mm.

An outline with openings right through it draws them in its sketch after the outline (its lines
`l1` to `l<n>` first, each opening dimensioned by `cutout_<n>_<i>_len`/`cutout_<n>_<i>_angle`,
numbered across the outlines in design order) and extrudes `profiles: {"type": "curves", "loops": [["l1", …, "l<n>"]]}`:
the profile whose outer loop is the outline, the loops inside it its holes. With `{"type":
"all"}` SolidCraft extrudes every region, the openings included, and they come back filled
(`plugin/revmesh/tests/combined-windows.stl` rebuilt to 37,000 instead of 35,410 mm³).

A straight blind cut comes after the intersections and before the `move`, in the part's own
frame: `Cut<n>Sketch` on its axis's origin plane (its outline dimensioned by
`cut_<n>_<i>_len`/`cut_<n>_<i>_angle`), and `Cut<n>`, an extrusion with `operation:
"cut"` and `extent: {distance: "cut_<n>_len", direction: "positive", start_offset: "cut_<n>_0 -
extrude_<a>_0"}`: `start_offset` (as SolidCraft saves it) moves the start along the plane's
normal, and `cut_<n>_0` is where the cut starts in the file, so the move's translation along the
axis is taken off again (a number where the axis has no outline). A rectangular pocket is a cut
along each axis it is closed or open along; as mesh2cad, the longest wins (the first of X, Y
and Z on a tie), so the pocket of `combined-pocket.stl` is cut along X from 5 to 15, and
`cut_1_len = 20` rebuilds to 36,400 mm³, as computed. revmesh numbers cuts by axis and start;
mesh2cad in the order of its mesh regions, so with several cuts the numbers may differ.

A round hole is a `cylinder` with `operation: "cut"`, also before the `move`: `radius:
"hole_<n>_d / 2"`, `base` the hole's two coordinates in the part's frame (`hole_<n>_x -
extrude_x_0`, or less a number where the axis has no outline) and, along its axis, `-1` with
`height: "extrude_<a>_len + 2"` for a through hole (1 mm beyond each end), or 1 mm outside the
face a blind hole opens on with `height: "hole_<n>_depth + 1"` and `axis` pointing into the
part. A cylinder needs no face to start from, so a hole may enter a slanted side. On
`plugin/revmesh/tests/combined-holes.stl` (built with SolidCraft cylinder cuts) the design
rebuilds to 35,272.124 mm³ as SolidCraft measures the source, and `hole_3_d = 8`,
`hole_2_depth = 5` to 34,675.221 mm³, as computed; mesh2cad writes the same 14 parameters and
values for the file exported `fine`.

A 45° chamfer on a hole's mouth, where it opens on the box's face (mesh2cad's
`hole_<n>_chamfer`; Prusa's printed parts carry one on the bed side of most holes), is a `cone`
after the hole's cylinder: from 1 mm outside that face, where it is 1 mm wider, `radius:
"hole_<n>_d / 2 + hole_<n>_chamfer + 1"` in to `top_radius: "hole_<n>_d / 2"`, `height:
"hole_<n>_chamfer + 1"`, `operation: "cut"` (`hole_<n>_chamfer_lo` and `_hi` when both ends carry
different ones). `plugin/revmesh/tests/combined-chamfers.stl` is that design built by SolidCraft
from `crates/revmesh-core/tests/data/combined-chamfers-source.json` (`solidcraft-cli run --in
combined-chamfers-source.json --out combined-chamfers.stl --chord 0.02`): chamfers of 0.5, 0.8
and 1 mm on the three holes of `combined-holes.stl`; it rebuilds to 35,255.393 mm³, as
SolidCraft measures the source.

A 45° taper under a blind hole's floor (mesh2cad's `chamfer_in`) is a `cone` after the hole's
cylinder, from its circle where the wall ends, `hole_<n>_depth` in from the face it opens on,
in to `top_radius: "hole_<n>_d / 2 - hole_<n>_chamfer_in"`, `height: "hole_<n>_chamfer_in"`,
`operation: "cut"`. `plugin/revmesh/tests/combined-tapers.stl` is `combined-chamfers.stl`'s
part with a 1 mm taper under the blind Y hole, built from
`crates/revmesh-core/tests/data/combined-tapers-source.json`; it rebuilds to 35,248.063 mm³ as
SolidCraft measures the source, and `hole_2_chamfer_in = 1.5` to 35,247.146 mm³, as the source
with the same change.

An outline without openings may have circular arc sides (a stadium's round end, a bulge, a
rounded corner as the arc between its tangent points): each is an `arc` curve about a free
centre point with a `Diameter` dimension driven by `outline_<a>_arc_<i>_d`, as a plate's
(`polygon_sketch_arcs`). The curved walls are found as bores are — nearly axis-parallel facets
whose corners lie on one circle, here only part of the way round — and each must lie on an arc
side of the outline along its axis. `plugin/revmesh/tests/combined-arcs.stl` is a stadium 60 x
20 (round ends of radius 10) along Z cut by a ramp along Y, built by SolidCraft from
`crates/revmesh-core/tests/data/combined-arcs-source.json` (`--chord 0.02`); it rebuilds to
26,235.250 mm³ as SolidCraft measures the source, and `outline_z_arc_1_d = 16` to
19,953.227 mm³, as the source with the same change.

A cut's round sides are `arc` curves (roadmap 5.5), as an outline's are: `cut_<n>_arc_<i>_d`, an
island's `cut_<n>_island_<k>_arc_<i>_d`. A cut whose outline is two straight sides and two round
ends is drawn as a plate's slot, with `cut_<n>_slot_len`, `cut_<n>_slot_w`, its centre's two
coordinates (`cut_<n>_slot_x`, `_y` or `_z`) and `cut_<n>_slot_angle`; its depth is `cut_<n>_len`. A
cut that opens on the part's high face only starts at `cut_<n>_0 = <that face> - cut_<n>_len`, so
changing its length moves its floor and not its mouth, unless another cut goes on from that floor or the finished part carries fillets or chamfers.
Cuts whose rim carries a fillet or chamfer, and the parts of a partial design, keep straight sides,
and so does a design SolidCraft cannot build with arcs: it is then tried once more with the mesh's
own sides.

A cut may leave islands standing (a letter's counter in engraved text): they are drawn in its
sketch after its outline, each side by `cut_<n>_island_<k>_<i>_len` (and `_angle`), and the
cut's extrude takes the outline's loop as its profile (`profiles: {"loops": [["l1", …]]}`), so
the islands are the profile's holes. A pocket's floor may open on a hole going on down from it
(a nut trap over a screw hole): the hole is one of the part's holes, through the floor. A
through hole broken along its axis by pockets and slots is one `Hole<n>`.
`plugin/revmesh/tests/combined-traps.stl` is a 40 x 30 x 20 part with a hexagonal nut trap from
z = 6 over a Z hole, a ring engraved 0.8 deep in its bottom face around an island, and a slot
across an X hole, built from `crates/revmesh-core/tests/data/combined-traps-source.json`; it
rebuilds to 20,051.164 mm³ as SolidCraft measures the source, `hole_2_d = 4` to
20,018.177 mm³ and `cut_2_len = 10` to 20,150.191 mm³, as computed.

## Stacked extrusions

A stack of outlines along one axis is one `Sketch<k>` and one `Extrude<k>` per band: the first
`operation: "new_body"`, the others `operation: "join"` with `extent.start_offset:
"extrude_<a><k>_0 - extrude_<a>1_0"`, then a `move` whose translation along the axis is
`extrude_<a>1_0`. The bands' starts after the first are user parameters with expressions
(`extrude_z2_0 = extrude_z1_0 + extrude_z1_len`), so a band's height moves the bands above it.
Each band's sketch is dimensioned like a plate's outline: a `Length` per driving side of its
outline driven by `outline_<k>_<i>_len` and an `Angle` on its longest slanted side driven by
`outline_<k>_<i>_angle` (openings through the band by `cutout_<n>_<i>_len`/`_angle`, numbered
across the bands).
SolidCraft fuses bands that meet face to face into one body (`solidcraft-cli 0.80.0`); mesh2cad
overlaps them by 0.02 mm for OpenCascade's fuse, which SolidCraft does not need.
`plugin/revmesh/tests/stack.stl` (a base, an L and a diamond) rebuilds to 34,296 mm³ along Z and,
turned, along Y; `extrude_z1_len = 15` rebuilds to 46,296 mm³, the bands above lifted by 5 mm.
Round openings in every band's section are holes right through the stack: one `Hole<n>` per hole,
drilled along the axis from the top face right through, driven by `hole_<n>_d` and positioned by
`hole_<n>_<l>` anchored on the base (roadmap 8.1). `plugin/revmesh/tests/stack-hole.stl` (a base,
an L and a diamond with an Ø5 hole at (20, 14) through all three bands) rebuilds to 32,706.2237 mm³.

When the top band's top edges all carry one chamfer (a bevel, or a roof when the chamfers meet),
the design writes one `chamfer` feature after the `move`: its `edge_names` are the top band's
extrusion's `F<id>:side:l<i>|F<id>:top` for every side `i`, its `edges` the sides' middles on the
top, and its `distance` runs along the face facing up most with `distance2` along the other when
the two differ — along the top face (in from the edge) on a Z stack; on an X or Y stack the edges
whose side face points up get a second `chamfer` feature with the two distances swapped. Driven
by `chamfer` (a 45° one) or `chamfer_w`/`chamfer_h`.

What is cut into the bands from another side (roadmap 11.3) follows the bands and comes before the
`move`, so its positions are those of the part at the origin. A bore is a `cylinder` with
`operation: "cut"` named `SideHole<n>`, driven by `side_hole_<n>_d`, `_len` and `_x`/`_y`/`_z`. A
countersink or a drill's tip is a `cone` cut `Sink<n>`, driven by `sink_<n>_d`, `_tip_d` (none
for a tip, whose `top_radius` is 0), `_len` and its position. A slot, window, bevel or brace is a sketch
`SideCut<n>Sketch` on an origin plane and an `extrude` cut `SideCut<n>` from `side_cut_<n>_0` over
`side_cut_<n>_len`. One that runs at an angle to the part's axes is drawn on a plane of its own through
the origin (`"plane": {"type": "custom", "plane": {"origin", "x_dir", "y_dir"}}`), with `y_dir` along
the bands' axis. Where only air follows, a cut runs on up to 1 mm past the bands, so that none of
its faces lies in one of theirs; a countersink's narrow end likewise runs on into its bore.
Along the bands' axis each cut is placed from the band end it moves with, so that it keeps its place when another
band gets longer: the end of the bands it is open to, else a band end it starts or ends at, else the one nearest to
its middle. A bore's or countersink's position on that axis is then that end and the rest of the way
(`extrude_z1_len + 2.5 mm`), and a `SideCut<n>Sketch` lies on a plane there (`"plane": {"type": "placed",
"origin": ["0", "0", "extrude_z1_len"], "x_dir", "y_dir"}`), its points measured from it. Only what moves with
the first band's start, which never moves, keeps a plain position and the planes named above.
A pin with a conical tip standing on the bands along their axis is joined to them there too: a `cylinder`
`Pin<n>Neck` over `pin_<n>_neck`, where it has a neck, and a `cone` `Pin<n>` on it, driven by `pin_<n>_d`,
`_tip_d` (none for a point), `_len` and the position of the neck's foot, `_x`/`_y`/`_z`,
which along the axis is the end of the band it stands on, so that the pin follows that band. A rounded nose is a
`fillet` after the `move`, as any other round.

The two halves of an arc of more than a half circle share their centre point and one `Diameter`, on the first of
them: two would contradict each other as soon as one is changed.

A band whose section changes on the way up (a bevel all round, a drafted boss, pocket or window, a foot
that widens; roadmap 11.3) is written loop by loop: the outline as `Extrude<k>`, each island as
`Extrude<k>Island<j>`, each opening as a cut `Cutout<n>` of its own. A loop all of whose sides move by the same
amount is its sketch at the band's start, extruded with `extent.taper`, an angle that is positive where
the far end is larger: `extrude_<a><k>_taper`, `island_<k>_<j>_taper` or `cutout_<n>_taper`. Where the sides move
by different amounts, it is a `loft` through two sketches, `{"type": "loft", "operation", "sections":
[{"sketch": <id>, "profiles": {"type": "all"}}, …]}`, the second named `…Top` and its dimensions
`<loop>_top_…`. Both lie on planes whose origin follows the band's parameters (`"plane": {"type": "placed",
"origin", "x_dir", "y_dir"}`, the coordinates of `origin` expressions). Between straight sides that
stay parallel to themselves a loft's walls are planes.

## Cut-outs

The cut-outs of straight sides are one sketch, `CutoutsSketch`, of closed loops in world
coordinates (sides along X or Y held horizontal or vertical, every side dimensioned by a `Length`
constraint driven by `cutout_<n>_<i>_len`, each polygon's longest slanted side by an `Angle` from
the sketch's X axis driven by `cutout_<n>_<i>_angle`), and a cut through
everything both ways from it, `Cutouts`. It comes after the outline's fillet, as the holes do: a
cut-out may lie in the material an inside corner's rounding adds (an L with 5 mm rounds and a
triangle in its inside rounding rebuilds to 6,169.124 mm³, as computed). Drawn into the outline's
own sketch instead, such a cut-out would be filled again by the fillet. (Had the openings been
drawn there, the extrusion would have to name the outline's profile, as SolidCraft saves it:
`"profiles": {"type": "curves", "loops": [["l1", "l2", "l3", "l4"]]}`; with `{"type": "all"}` it
fills every region.) `cutouts.stl` (exported by SolidCraft: a
70 x 40 x 6 plate with a 16 x 20 rectangle and a hexagon 7 mm to its corners cut out, and an Ø5
hole) imports to 13,998.378 mm³, 0.022 mm³ over what SolidCraft measured, as the hexagon's corners
are rounded to 0.01 mm; with `extrude_len = 9` and `hole_1_d = 6` it rebuilt without errors to the
value computed for those rounded corners. A rectangle with cut-outs is written as an outline,
as mesh2cad writes it (`extrude_len`, `extrude_0`), not as a `base_*` plate.

As soon as one cut-out has an arc side or rounded corners, every cut-out gets its own sketch
`Cutout<n>Sketch` and a
cut `Cutout<n>` through everything both ways, instead of the shared `CutoutsSketch`: the arc side
is an `arc` curve whose `Diameter` constraint is driven by the model parameter behind
`cutout_<n>_arc_<i>_d`, its centre a free sketch point the solver keeps equidistant from the
side's two corners at the driving diameter (like an outline's arc sides, see the polygon outline
below), the driving straight sides dimensioned by `cutout_<n>_<i>_len` as before, and a straight
side meeting an arc side tangentially held with a `tangent` constraint. As in an outline, the
side opposite an arc side tangent to both its neighbours is derived, its length being the arc's
diameter. A D-shaped cut-out (two corners and the arc between them) is just such an arc-sided
one. A cut-out whose every corner is rounded is drawn sharp and then filleted on its vertical
edges: `Cutout<n>Fillet<g>` after the `Cutout<n>` cut, one per radius group, naming
`F<cut>:side:l<i>|F<cut>:side:l<i+1>` per corner, radius `cutout_<n>_fillet_r` (or
`cutout_<n>_fillet_r_<g>` per group). A concave arc side is an `arc` curve running from the
side's far corner back to its near one (the sketch's arcs are counter-clockwise, so that sweep
is the notch); a cut-out that is one full ellipse is drawn as one `ellipse` curve (see Ellipse
sketches below), dimensioned by `cutout_<n>_ellipse_a`/`_b`/`_angle`; a curve that is no circular
arc or full ellipse is a `spline` curve (`{"type": "spline", "pts": [...]}`, the fit points as
sketch point indices) through its fitted points, each interior fit point a fixed sketch point
placed by `cutout_<n>_spline_<i>_<k>_x`/`_y`.

## Bosses

A boss is a `cylinder` joined to the plate, standing on the top face's expression
(`base_z0 + base_t`, or `extrude_0 + extrude_len` for an outline), after the holes and slots.
A boss on a side wall (roadmap 3.10) is the same `cylinder` with its base on the wall's
expression (`base_cx ± base_x / 2`, `base_cy ± base_y / 2`) and its axis the wall's outward
normal (`[±1, 0, 0]` or `[0, ±1, 0]`); its position across the wall is `boss_<n>_y`/`_z` (on an X
wall) or `boss_<n>_x`/`_z` (on a Y wall). `side-boss.stl` (a 60 x 40 x 6 plate with a 6 mm hole and
a Ø5 x 5 boss on its +X wall) imports to 14,328.529 mm³ as computed.
`bosses.stl` (exported by SolidCraft: a 70 x 40 x 6 plate with an Ø10 x 5 and an Ø8 x 3 boss and
an Ø5 hole) imports to 17,225.686 mm³, the volume SolidCraft measured for the part it exported.
With `boss_1_d = 12`, `boss_1_h = 8`, `boss_2_x = 40`, `boss_2_h = 4`, `base_t = 9` and
`base_z0 = 2` it rebuilt without errors to 26,129.126 mm³, as computed; exported again, the
rebuilt part is recognised with those parameters.

## Rounded boss feet

A boss whose foot is rounded is the same `cylinder`, followed by a `fillet` of the edge between
the plate's top face and the cylinder's side: `edge_names: ["F<extrude>:top|F<cylinder>:side"]`
(SolidCraft names that edge `F1:+z|F2:side` on a box primitive), radius `boss_<n>_fillet`. In
the mesh the round widens the boss's footprint in the top face by its radius; it must be meshed
in steps of at most 50° of its quarter circle (in one step it is a 45° chamfer, which looks the
same). `boss-fillet.stl` (exported by SolidCraft 0.62: a 70 x 40 x 6 plate with an Ø10 x 8 boss
rounded at its foot with 2 mm, an Ø8 x 5 boss and an Ø4 hole) imports to 17,633.625 mm³, the
volume SolidCraft measured for the part it exported (the round adds `2π (f² (r + f/2) −
π f²/4 (r + f) + f³/3)`); with `boss_1_fillet = 3`, `boss_1_d = 12`, `boss_1_x = 22` and
`base_t = 8` it rebuilt without errors to 23,536.520 mm³, as computed, and exported again it is
recognised with those values.

## Rounded hole rims

A through hole whose rim is rounded is a plain `hole` followed by a `fillet` of the edge between
the face and its bore: `edge_names: ["F<extrude>:top|F<hole>:bore:side:0"]` on the top face,
`"F<extrude>:start|F<hole>:bore:side:0"` on the bottom face, radius `hole_<n>_rim_r` or
`hole_<n>_bot_rim_r` as mesh2cad names them. In the mesh the mouth is wider than the bore by the
round's radius and exactly as deep, like a 90° countersink; it is a round when its corners between
the face and the bore lie on the quarter circle (a round in one step stays the countersink it looks
like). `hole-rims.stl` (exported by SolidCraft 0.62: a 70 x 40 x 8 plate with an Ø8 hole rounded
1.5 mm at its top rim and an Ø6 hole rounded 1 mm at its bottom rim) imports to 21,754.183 mm³,
the volume SolidCraft measured for the part it exported; with `hole_1_rim_r = 2`, `hole_1_d = 9`,
`hole_2_bot_rim_r = 1.5`, `hole_2_x = 52` and `base_t = 10` it rebuilt without errors to
27,044.286 mm³, as computed, and exported again it is recognised with those values.

## Drafted and chamfered bosses

A drafted boss is a `cone` (`base`, `axis`, `radius`, `top_radius`, `height`, `operation:
"join"`) whose `top_radius` is `boss_<n>_d / 2 - boss_<n>_h * tan(boss_<n>_draft_deg)`
(SolidCraft's expressions know `tan` of an angle parameter). A boss with a chamfered top edge is
the `cylinder`, followed by a `chamfer` (`edge_names: ["F<cylinder>:side|F<cylinder>:top"]`,
`edges`, `distance`, and `distance2` when the two differ). The first distance runs along the
face facing up most, the top: `boss_<n>_chamfer_w` in from the side, `distance2` the
`boss_<n>_chamfer_h` down it; a 45° chamfer is one `boss_<n>_chamfer`, as mesh2cad writes it.
In the mesh such a boss's top is narrower than its footprint; its wall is checked against the
profile of each kind in turn (a round at the foot, a straight cone, a cylinder and then the
chamfer), every corner and edge middle on it round the axis. `boss-draft-chamfer.stl` (exported
by SolidCraft 0.62: a 70 x 40 x 6 plate with an Ø12 x 8 boss drafted by 5°, an Ø10 x 6 boss
chamfered by 1 mm at its top and an Ø4 hole) imports to 17,984.519 mm³, the volume SolidCraft
measured for the part it exported; with `boss_1_draft_deg = 8`, `boss_1_h = 7`,
`boss_2_chamfer = 1.5`, `boss_2_d = 11` and `base_t = 8` it rebuilt without errors to
23,503.294 mm³, as computed, and exported again it is recognised with those values. A 1.5 x 0.5
chamfer (`distance: 1.5 mm, distance2: 0.5 mm`) comes back as `boss_1_chamfer_w = 1.5`,
`boss_1_chamfer_h = 0.5` and rebuilds to the volume SolidCraft measured.

## Pads and pockets

A pad is a `box` joined to the plate, its corner at `[pad_<n>_x - pad_<n>_w / 2, pad_<n>_y -
pad_<n>_l / 2, base_z0 + base_t]`; a rectangular pocket a `box` cut out of it, from
`base_z0 + base_t - pocket_<n>_depth` up for a pocket in the top face, or from `base_z0` for
one in the bottom face. A pocket of any other outline of straight sides is instead a `sketch`
(the mouth's outline on the origin plane, every side a `Length` constraint driven by the model
parameter behind `pocket_<n>_<i>_len`, numbered after the rectangular pockets) and an `extrude`
cut of `pocket_<n>_depth`, starting at `base_z0 + base_t - pocket_<n>_depth` for a top pocket
or at `base_z0` for a bottom one.
`pockets.stl` (exported by SolidCraft: a 70 x 40 x 6 plate with a 16 x 12 x 4 pad, a 20 x 14 x 3
pocket in the top face, a 12 x 8 x 2 one in the bottom face and an Ø4 hole) imports to
16,460.602 mm³, the volume SolidCraft measured for the part it exported. With `pad_1_w = 20`,
`pad_1_h = 6`, `pocket_1_depth = 4`, `pocket_1_l = 10`, `pocket_2_x = 45`, `pocket_2_depth = 1`,
`base_t = 8` and `base_z0 = 3` it rebuilt without errors to 22,843.469 mm³, as computed; exported
again, it is recognised with those sizes.

## Slot sketches

A slot is drawn as SolidCraft's centre-point slot tool draws it: lines `l1` and `l2`, arcs `a1`
and `a2` (`{"type": "arc", "c", "a", "b"}`, counter-clockwise from `a` to `b` about centre `c`,
whose points are named `a1.center` and `a2.center`), and the construction line `l3` between the
arc centres, with its midpoint `p5`. Its constraints:

- four `tangent` (`a`, `b`: curve indices), `equal` (the two arcs), `midpoint` (`p`, `l`)
- `length` of `l1` and `diameter` (`c`) of `a1`, each with a model parameter
- `coincident` (`p`, `q`) of the midpoint with `p6`, a point placed by the position parameters: `{"id": "p6", "pos": [x, y], "fixed": true, "exprs": {"x": "slot_1_x", "y": "slot_1_y"}}`. A `distance_x` / `distance_y` dimension from the origin would not do: those are unsigned (the side is the one the point is drawn on, a negative `value` fails the sketch with "invalid value: dimension value -75"), so a slot could not be moved across the origin.
- `angle` (`a`, `b`: curve indices, `value` in radians, its model parameter in degrees) between `l3` and the sketch's X axis. The axis is linked in as `l4`: two fixed points and a construction line carrying `"link": "j1"`, and `links: [{"id": "j1", "kind": "project", "source": {"type": "sketch_axis", "name": "x"}}]` on the sketch. Angles of 0 and 90 degrees work.

The sketch's `counters` then include `"a": 2` and `"j": 1`.

## Ellipse sketches

An elliptical outline (or an elliptical cut-out) is drawn as SolidCraft's ellipse tool draws it:
the ellipse curve `e1` (`{"type": "ellipse", "c", "m", "r"}`, about centre point `c` through the
major-axis end point `m` with minor radius `r`), the construction line `l1` from the centre to
the major-axis end, and the sketch's X axis linked in as the construction line `l2` (as a slot's
`l4`). Its constraints:

- `length` (`l`) of `l1`, driven by the model parameter behind `ellipse_a` (or
  `cutout_<n>_ellipse_a`) — the semi-major axis
- `radius` (`c`) of `e1`, driven by the model parameter behind `ellipse_b` (or
  `cutout_<n>_ellipse_b`) — the semi-minor axis
- `angle` (`a`, `b`: curve indices, `value` in radians, its model parameter in degrees) between
  `l2` and `l1`, driven by `ellipse_angle` (or `cutout_<n>_ellipse_angle`)

The sketch's `counters` then include `"e": 1` and `"j": 1`.

`slots.stl` (exported by SolidCraft: an 80 x 50 x 8 plate with a 20 x 6 slot along X, a 15 x 8
one along Y, a 16 x 5 one at 30 degrees and an Ø5 hole) imports to 28,497.522 mm³, the volume
SolidCraft measured for the part it exported. Changing every slot's sizes, moving two of them,
turning one to 45 degrees and setting `base_t = 10` rebuilt without errors to 34,129.978 mm³, as
computed; turning the slots to 20, 0 and 90 degrees kept the volume. The same part moved to
negative coordinates, and moved so that a slot's middle lies on the origin, rebuilt as well, and
a slot moved from X = 0 to X = -5 was there when the rebuilt part was exported and read again.

Fields SolidCraft derives itself and that can be left out: `param_names`, `face_names`,
`edge_refs`.

## Blends written back on a sharp core

A part no recogniser takes as it is may be read with its blends taken out (roadmap 11.4): the
plane–plane rounds and the rounds and chamfers round holes and bosses are mapped onto the sharp
edges and circles they replace, the sharp core is recognised as any part is, and its design ends
with the blends written back. So are rounds and chamfers along any other rim of a face across an axis —
an outline with rounded corners, a pocket's or window's mouth, a pocket's floor — whose straight
and round sides are one band in the mesh (`revmesh_core::rim_core`). The band may end on a wall at any
angle, as a step's edge running into a higher block does. Where the sharp edge goes on past such an end
without a corner, its fillet or chamfer says `"tangent_chain": false`, or SolidCraft would follow the edge
round; one that stops midway along an edge is not read at all. In a part of layers the rounds and chamfers along
the edges at a layer's end are read by how far each facet lies from them (`revmesh_core::stack::layers`), so that
slots, notches and round bites may have cut them into pieces; they are written the same way. The blends come back in the
reverse order they were taken out: first the upright corners, then the rims running round them,
each side of a rim picked by its own point. Rounds of one radius (within 0.01 mm), along straight edges or
round circles, share one `fillet` (`Blend1` with `blend_r`, or `Blend<g>` with `blend_r_<g>`);
chamfers of one size share one `chamfer` (`BlendChamfer1` with `blend_chamfer`, or
`BlendChamfer<g>` with `blend_chamfer_<g>`, and `blend_chamfer_<g>_2` as `distance2` when the two
distances differ — only along Z, the first along the face facing up most). Each edge is picked
by a point (a straight edge's middle, a point on a circle) and, in the plugin, also named: the
core's writers keep no face names for the blend edges, so the importer stages the design up to
the first blend, lists the body's edges with `model.edges` (the host's own `<face A>|<face B>`
names) and gives each point the name of the one edge it lies on within 0.01 mm
(`revmesh_core::edge_names`). A later blend may run along edges an earlier one makes, such as a chamfer
over rounded corners, so the importer goes on stage by stage: it stages the design up to the next
blend still unnamed, with the names found so far, up to four times. A blend whose points do not each lie on
exactly one listed edge, or whose names would take in a piece of an edge it does not pick, keeps its points alone,
and a design whose named blends fail the sandbox check is checked again
without the names. Where SolidCraft cannot build a design with several edges in one fillet or chamfer, the same design
is tried with one feature per edge, all with the same size parameter (`Design::part_blends`): blends of one feature that
meet on a narrow face are refused together and build one after another. Equal chamfers that meet in corners are
one `chamfer` from the start (`EdgeChamfer`, `edge_chamfer`, `revmesh_core::bevel_core`), with `"corner": "chamfer"` where
a small facet closes the corners and without it where the chamfers meet in a point; that one is never parted, since
one after another they leave other corners (`bevel-corners.stl` and `bevel-fork.stl`, built from the
`-source.json` files of the same names in `crates/revmesh-core/tests/data`). A design SolidCraft still cannot build, or builds as something else than the part (its
faces and edges are held against the mesh, `solid::check_design`), leaves the part to the next
[reader](https://github.com/stritti/revmesh/blob/main/crates/revmesh-core/src/recognize/order.rs), up to ten
staged designs in all; `second-reader.stl` (part `crossed-008` of `scripts/blind-parts.py --seed 80931`) is such a
part. One stage names only the run of fillets and chamfers it ends before; a
later one after another feature gets a stage of its own. So a combined part's pocket-rim treatments
(`ChamferTopPockets`, `FilletStartPockets`, picked in the part's own frame before the `move`) are
named too. On the rounded test box, `base_x` 20 → 30 and `base_t` 6 → 10 kept all twelve
rounds with names; with points alone four were lost ("10 edge reference(s) re-found on the
nearest edge"). A chamfer on a concave circle (a taper under a blind hole's floor, a boss's foot) adds
material, as a fillet there does. `ring-blends.stl` (built by SolidCraft 0.65.0 from
`crates/revmesh-core/tests/data/ring-blends-source.json` with `--chord 0.02`: a 60 x 40 x 6 base
and a 6 x 40 x 30 wall, an Ø8 hole rounded 1.5 mm at its top rim, an Ø6 hole chamfered 1 mm, an
Ø5 hole through the wall rounded 1 mm at both ends) imports to the volume SolidCraft measured
for the part it exported; with `blend_r_1 = 0.5`, `blend_r_2 = 2` and `blend_chamfer = 1.5` it
rebuilds without errors. `pinched-notches.stl` (a 34 x 21 x 13 block, two top and two bottom edges
rounded 0.75 mm, every vertical edge sharp) and `boss-rounds.stl` (a 30 x 20 x 4 plate with its top
edges rounded 1 mm and an Ø10 x 6 boss, its top edge rounded 1 mm) and `pocket-rims.stl` (a
40 x 40 x 10 block with a 24 x 24 x 6 pocket from the top round an 8 x 8 island, the pocket's rim
and the island's top edges chamfered 1 mm, written by revmesh's own design writer) are built by
SolidCraft 0.80.0 from `crates/revmesh-core/tests/data/{pinched-notches,boss-rounds,pocket-rims}-source.json` with
`solidcraft-cli run --in <source> --out <stl>` (default quality). `lathe-holes.stl` (an Ø30 x 3
flange, an Ø16 hub 9 high with an Ø9 bore and a 0.8 mm chamfer, four Ø3.4 bolt holes on a 23 mm
circle and an Ø3 cross hole through the hub at 45°) is built the same way by SolidCraft 0.80.0
from `crates/revmesh-core/tests/data/lathe-holes-source.json`. `round-slots.stl` (a 50 x 30 x 14
block with a blind R5 round slot along X from x = 8 to 34 breaking out of the bottom and a blind R4
groove along Y from y = 6 to 24 breaking out of the top: removal volumes with a curved roof or
floor, roadmap 11.3) is built the same way by SolidCraft 0.80.0 from
`crates/revmesh-core/tests/data/round-slots-source.json`. `dimples.stl` (a 40 x 30 x 12 block with an R4 dimple
2 deep in its top, an R3 dimple 1.5 deep in the floor of a 16 x 18 x 4 pocket and an R3 ball cut
centred on a vertical edge: spherical cuts, roadmap 11.3) is built the same way by SolidCraft 0.80.0
from `crates/revmesh-core/tests/data/dimples-source.json`. `rack.stl` (a base with four teeth
along X, one with a round end and two topped by another, its walls meshed with rows of corners up to
3 µm off: layers, roadmap 11.3) is part `layers-036` of `scripts/blind-parts.py --seed 5150
--families layers`, built by SolidCraft 0.80.0. `sided.stl` (layers along Y with bracing slants, a bore across
them and a blind hole with a drill tip: layers with cuts from the side, roadmap 11.3) is part
`sided-017` of `scripts/blind-parts.py --seed 60618 --families sided --count 26`, built by SolidCraft
0.80.0. `tapered.stl` (a plate with a drafted window and a hexagonal pocket whose walls lean by 45°: layers
that taper, roadmap 11.3) is part `tapered-005` of `scripts/blind-parts.py --seed 1202 --families tapered
--count 10`, built the same way. `ledge.stl` (a plate chamfered along two edges, one of which ends at a slanted
block: roadmap 11.4) is part `ledge-005` of `scripts/blind-parts.py --seed 1303 --families ledge --count 10`,
built the same way. `pinned.stl` (layers along X with a pin whose conical tip has a rounded nose: roadmap 11.3)
is part `pinned-038` of `scripts/blind-parts.py --seed 61204 --families pinned --count 40`, built the same way.
`crossed.stl` (a disc chamfered all round and then cut by two slots and a notch: roadmap 11.4)
is part `crossed-003` of `scripts/blind-parts.py --seed 41 --families crossed --count 24`, built the same way.
`notched-chamfer.stl` (a stepped L whose chamfered top edge a notch interrupts) is made by the core's tests: the chamfer goes
out with one pick point for each piece the notch leaves of the edge.

## Edge names: required for robust fillets

A fillet that has only pick points (`edges`) re-finds its edges by proximity after a rebuild.
In a test, changing `base_x` from 70 to 100 made two of four corner fillets snap to the wrong
edges ("2 edge reference(s) re-found on the nearest edge"). With `edge_names` the same change
rebuilt without warnings. revmesh therefore always writes them:

```text
F<extrude id>:side:<line id>|F<extrude id>:side:<line id>
```

`F2:side:l1` is the side face extrusion 2 made from sketch line `l1`; an edge is the pair of
faces it joins. The extrude's caps are `F2:top` (at the far end of a positive extrusion) and
`F2:start` (on the sketch plane), so a box rounded on all twelve edges names
`F2:side:l<i>|F2:top` and `F2:side:l<i>|F2:start` too. Other names seen in saved designs:
`F2:top`, `F3:bore:side:0` (a hole's bore), `F4:blend(F2:side:l1|F2:top)` (a fillet face).

## Verified

`crates/revmesh-core/tests/data/plate-with-hole.json` (written by `PlateSpec::to_design`)
opened in SolidCraft 0.80.0 with no errors: volume 16,452.05 mm³ as computed by hand
(70 × 40 × 6 minus an 8 mm hole minus four 3 mm corner fillets). Setting `base_x = 100`,
`hole_1_x = 50` and `hole_1_d = 12` rebuilt to 23,275.06 mm³, again as computed, with no
warnings.

A polygon outline (`ProfileSpec::to_design`: horizontal and vertical constraints on the
axis-aligned sides plus a `Length` constraint per driving side driven by the model parameter
behind `outline_<i>_len`, an `Angle` constraint on the longest slanted side driven by
`outline_<i>_angle` — the angle side's length is derived, and when the other sides' orientations
already fix its direction, as a right triangle's legs held horizontal and vertical do for the
diagonal, the longest axis-aligned side's length is derived too (see `dimensioned_sides_for_angle`
in `crates/revmesh-core/src/design/sketch.rs`), a fillet on every corner named
`F2:side:l<i>|F2:side:l<i+1>`) works the same
way, inside corners included. An outline with arc sides (`polygon_sketch_arcs`) draws each arc
side as an `arc` curve whose `Diameter` constraint is driven by the model parameter behind
`arc_<i>_d`; the arc's centre is a free sketch point (like a slot's arc centres), which the
solver keeps equidistant from the side's two corners at the driving diameter, so changing one
`arc_<i>_d` leaves the sketch solvable. A straight side meeting an arc side at a gently turning
corner is held tangent to it, like a slot's sides, and two arc sides joined by such tangent
straight sides (a stadium's ends) share one radius through an `equal` constraint, only the first
driving its `Diameter`. The straight sides keep their `Length` constraints — except the side
opposite an arc side that is tangent to both its neighbours in a four-sided loop (a semicircular
side on a rectangle): the tangents make its length the arc's diameter, so it is derived. A
concave arc side (a notch) sweeps clockwise from its corner to the next, and its `arc` curve is
emitted with the two endpoints swapped, so the counter-clockwise sweep from `a` to `b` is the
notch. A spline side (a curve that is no circular arc or full ellipse) is one `spline` curve
(`{"type": "spline", "pts": [...]}`) through its fitted points: the side's two corners, which the
sketch already has as points, and each interior fit point a fixed sketch point placed by
`spline_<i>_<k>_x`/`_y`, so the curve re-dimensions like the sides do. The
L-bracket of `plugin/revmesh/tests/l-bracket.stl` imports
in `solidcraft-cli 0.80.0` to 6,118.29 mm³ as computed; setting `outline_fillet_r = 4`,
`hole_1_d = 8`, `hole_2_x = 50` and `base_z = 8` rebuilt every feature without errors to
9,461.81 mm³, again as computed. An elliptical outline is one `ellipse` curve as in Ellipse
sketches, with no sides to dimension: `ellipse_a`, `ellipse_b` and `ellipse_angle` are the whole
outline's parameters. `plugin/revmesh/tests/ellipse.stl` (semi-axes 40 x 25 mm turned 20°, 6 mm
thick) imports in `solidcraft-cli 0.80.0` to 18,849.556 mm³, and setting `ellipse_a = 50`,
`ellipse_b = 30` and `ellipse_angle = 45` rebuilt every feature without errors.

Since revmesh keeps a part where it is in the file, the sketch and extrusion stay at the
origin and a `move` feature right after the extrusion takes the body there: for a rectangular
plate by `[base_cx - base_x / 2, base_cy - base_y / 2, base_z0]`, for an outline by
`[base_cx - base_x / 2, base_cy - base_y / 2, extrude_0]` (the bounding box's base across the
profile plane, roadmap 8.1), likewise for a stack, and for a combined part along each axis by
its outline's `extrude_<a>_0` or the box's `base_c<a> - base_<a> / 2`. Holes and fillet picks
are in world coordinates, anchored on those base parameters (roadmap 8.1): a centred hole is
the base's middle, anything else its distance from the nearer edge. In `solidcraft-cli 0.80.0`
`plate-holes.stl` with `base_cx = 50`, `base_x = 90`, `base_z0 = 5`, `fillet_r = 5` and
`hole_2_x = 70` rebuilt without errors or warnings to 20,978.79 mm³, and the L-bracket (in the
file at (20, 10)) with `extrude_0 = 4`, `extrude_len = 8` and `outline_fillet_r = 4` to
9,706.85 mm³, both as computed.

A hole pattern is one `hole` feature at the first hole and a `pattern` feature on it. A row's
pattern direction is a number vector, not an expression, so a row at an angle other than along X
or Y is written as single `hole` features instead. A bolt
circle's first hole is at `[cx + r * cos(angle), cy + r * sin(angle), top]` as expressions and
its pattern's origin is `[cx, cy, 0]`. `plate-patterns.stl` (a 2 x 2 grid, a row of three, a
bolt circle of six round a single bore) imports in `solidcraft-cli 0.80.0` to 55,995.49 mm³ as
computed; with `hole_grid_1_nx = 3`, `hole_grid_1_pitch_x = 50`, `hole_row_1_n = 4`,
`hole_circle_1_n = 8`, `hole_circle_1_r = 18` and `hole_circle_1_angle = 0` it rebuilt without
errors or warnings to 55,566.66 mm³ with five more bores, again as computed.

`stepped-holes.stl` (exported by SolidCraft: a 60 x 40 x 8 plate with an Ø5.5 / Ø10 x 3
counterbore and an Ø6 / Ø12 90° countersink on top and an Ø4 / Ø8 x 2.5 counterbore on the
bottom) imports to 18,311.518 mm³, the volume SolidCraft measured for the part it exported. With
`hole_1_cbore_d = 12`, `hole_1_cbore_depth = 4`, `hole_2_cbore_depth = 3.5`, `hole_3_csk_d = 14`,
`hole_3_csk_angle = 82` and `base_t = 10` it rebuilt without errors or warnings to
22,614.14 mm³, as computed.

`blind-holes.stl` (exported by SolidCraft: a 60 x 40 x 8 plate with Ø6 x 4 and Ø3 x 6 blind
holes from the top, an Ø8 x 2.5 one from the bottom and an Ø5 hole through) imports to
18,761.748 mm³, the volume SolidCraft measured for the part it exported. A blind hole's `depth`
runs to its flat floor. With `hole_1_d = 7`, `hole_1_depth = 6`, `hole_3_x = 40`,
`hole_3_depth = 4`, `hole_4_depth = 2` and `base_t = 10` it rebuilt without errors to
23,357.544 mm³, as computed.

In a polygon outline the fillet comes before the holes: an inside corner's rounding adds
material, and a hole drilled before it would drill empty space. `l-inside-hole.stl` (5 mm
corners, a 0.4 mm hole at (16, 16) inside that material) rebuilds in `solidcraft-cli 0.80.0` to
6,267.07 mm³ as computed, with 7 cylindrical faces (six roundings and the hole) and no feature
errors. The rectangle's history keeps its verified order (holes, then fillet): its corners are
all outside corners, which only take material away.

`solidcraft-cli eval design.sc` measures a design file directly (bodies, volume, face types and
each timeline feature's error), and `eval script.json --in design.sc` measures it after a script
such as `{"commands": [{"command": "parameters.change", "params": {"changes": {...}}}]}`.
