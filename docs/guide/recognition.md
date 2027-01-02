# What the import recognises

| In the STL | In SolidCraft | Parameters |
|---|---|---|
| A rectangular plate, thickness along Z | `Sketch1` (rectangle on XY), `Extrude1` and `Move1` (to where the plate is) | `base_x`, `base_y`, `base_t`; the centre `base_cx`, `base_cy` and the bottom `base_z0` |
| A plate with any other outline of straight sides | `Sketch1` (the outline on XY, sides along X or Y kept horizontal or vertical, every side a `Length` dimension, the longest slanted side an `Angle` from the X axis), `Extrude1` and `Move1` | `extrude_len` (thickness), `extrude_0` (bottom), the bounding box's base `base_x`, `base_y` and centre `base_cx`, `base_cy` across the profile plane (roadmap 8.1), `outline_<i>_len` per side, `outline_<i>_angle` on the longest slanted side |
| An outline with circular arc sides (a bulge, a stadium's round end, a concave notch) | `Sketch1` (the outline on XY, each arc side an `arc` curve with a `Diameter` dimension, each straight side a `Length` dimension), `Extrude1` and `Move1` | `extrude_len`, `extrude_0`, `outline_<i>_len` per straight side, `arc_<i>_d` per arc side (its centre a free sketch point) |
| A round outline (a circle all the way round) | `Sketch1` (the circle on XY as two `arc` curves about one shared centre point, one `Diameter` dimension on the first), `Extrude1` and `Move1` | `extrude_len`, `extrude_0`, `arc_1_d` |
| An elliptical outline (one ellipse all the way round) | `Sketch1` (the ellipse on XY as one `ellipse` curve about its free centre point through the major-axis end, a construction centreline with a `Length` dimension, a `Radius` dimension on the curve, an `Angle` from the linked X axis), `Extrude1` and `Move1` | `extrude_len`, `extrude_0`, `ellipse_a`, `ellipse_b` (the semi-axes), `ellipse_angle` (the major axis from +X) |
| Any of those outlines extruded along X or Y (a part standing upright) | `Sketch1` on the YZ or XZ plane, `Extrude1` along that axis, `Move1` | `extrude_len`, `extrude_0` (along the axis); the bounding box's base `base_<l>`, `base_c<l>` across the profile plane; the holes' and slots' positions named after the profile plane's world axes, such as `hole_1_y`, `hole_1_z` on an X extrusion |
| Round vertical through holes (8 or more facets going evenly round the circle; a rim with a few corners off the circle is fitted on the rest by a fixed-seed RANSAC circle) | `Hole1`, `Hole2`, … numbered from left to right | `hole_<n>_x`, `hole_<n>_y` (anchored on the part's base — its centre or nearer edge, see below), `hole_<n>_d` |
| A counterbored through hole, its counterbore on the top or the bottom face | `Hole<n>` of type counterbore (drilled from that face) | `hole_<n>_d`, `hole_<n>_cbore_d`, `hole_<n>_cbore_depth` (from that face) |
| A countersunk through hole, on the top or the bottom face — the cone may run right through the plate (roadmap 8.4) | `Hole<n>` of type countersink | `hole_<n>_d`, `hole_<n>_csk_d` (at the face), `hole_<n>_csk_angle` (the cone's full angle) |
| A through hole whose rim is rounded, on the top or the bottom face | `Hole<n>` and `Hole<n>Rim` (a fillet of the edge between the face and the bore) | `hole_<n>_d`, `hole_<n>_rim_r` (top) or `hole_<n>_bot_rim_r` (bottom) |
| Three or more holes of one diameter on a straight line at one pitch, along X or Y | `HoleRow<n>` and `HoleRow<n>Pattern` (a rectangular pattern along the row) | `hole_row_<n>_n`, `_pitch`, `_d`, and the first hole `_x`, `_y` |
| The same row at any other angle (a pattern's direction is not an expression in SolidCraft) | one `Hole<n>` per hole | `hole_<n>_x`, `hole_<n>_y`, `hole_<n>_d` |
| Holes of one diameter in an axis-aligned grid of at least 2 x 2 | `HoleGrid<n>` and `HoleGrid<n>Pattern` | `hole_grid_<n>_nx`, `_ny`, `_pitch_x`, `_pitch_y`, `_d`, and the corner hole `_x`, `_y` |
| Three or more holes of one diameter equally spaced on a circle (a bolt circle) | `HoleCircle<n>` and `HoleCircle<n>Pattern` (a circular pattern about the circle's centre) | `hole_circle_<n>_n`, `_d`, `_r` (centre to hole), `_cx`, `_cy`, `_angle` (first hole, from +X) |
| A round blind hole with a flat floor, drilled from the top or the bottom face | `Hole<n>` with a depth (drilled from that face) | `hole_<n>_d`, `hole_<n>_depth` (from that face) |
| A straight slot through the plate (two round ends of one width), along X, Y or at any angle | `Slot<n>Sketch` (the slot on XY) and `Slot<n>` (a cut through everything) | `slot_<n>_len` (between the end centres), `_w`, the middle `_x`, `_y`, and `_angle` (of the long axis, from +X) |
| A straight round boss on a side wall (the X or Y wall of a rectangular plate), protruding along the wall's normal | `Boss<n>` (a `cylinder` joined to the plate, its base on the wall's `base_*` expression, its axis the wall's outward normal), numbered after the top bosses | `boss_<n>_d`, `boss_<n>_h` (out from the wall), the axis across the wall `boss_<n>_y`/`_z` (on an X wall) or `boss_<n>_x`/`_z` (on a Y wall) |
| A round boss standing on the top face, straight, drafted (narrowing upwards) or with its top edge chamfered | `Boss<n>` (a cylinder joined to the plate, on its top face) | `boss_<n>_d`, `boss_<n>_h` (above the top face), `boss_<n>_fillet` (a round at its foot, if it has one; `Boss<n>Fillet`), `boss_<n>_draft_deg` (a drafted boss is a cone), `boss_<n>_chamfer` (45°) or `boss_<n>_chamfer_h` and `_w` (`Boss<n>Chamfer`), the centre `boss_<n>_x`, `boss_<n>_y` |
| A round boss standing on the bottom face, protruding down (mesh2cad's `boss_N_side = -1`), straight, drafted, chamfered or with a round at its foot | `Boss<n>` (a cylinder or cone joined to the plate, on its bottom face, pointing down), numbered after the top bosses | as a top boss: `boss_<n>_d`, `boss_<n>_h` (below the bottom face), `boss_<n>_fillet`, `boss_<n>_draft_deg`, `boss_<n>_chamfer`, the centre `boss_<n>_x`, `boss_<n>_y` |
| A plain hole right through the part that comes out of a boss's free end (mesh2cad's `through_boss`) | `Hole<n>` drilled from a top boss's top (or the top face, for a bottom boss) through boss and plate, after the bosses; numbered after the other holes and never part of a pattern | `hole_<n>_d`; the centre `hole_<n>_x`, `hole_<n>_y` — `boss_<k>_x`, `boss_<k>_y` when the hole lies on the boss's axis, so it follows the boss |
| A cut-out of straight sides through the plate (3 to 24 corners, each a real turn) | `CutoutsSketch` (every cut-out, on XY, every side a `Length` dimension) and `Cutouts` (a cut through everything, after the outline's fillet) | `cutout_<n>_<i>_len` per side (mesh2cad writes the corners as the point list `cutout_<n>`) |
| A cut-out with circular arc sides — convex or concave — or D-shaped (two corners and its arc), through the plate | `Cutout<n>Sketch` and `Cutout<n>` per cut-out (each arc side an `arc` curve with a `Diameter` dimension), a cut through everything | `cutout_<n>_<i>_len` per driving straight side, `cutout_<n>_arc_<i>_d` per arc side (its centre a free sketch point) |
| A cut-out that is one full ellipse, through the plate | `Cutout<n>Sketch` and `Cutout<n>` (one `ellipse` curve as for an elliptical outline), a cut through everything | `cutout_<n>_ellipse_a`, `cutout_<n>_ellipse_b`, `cutout_<n>_ellipse_angle` |
| A cut-out of straight sides whose corners are rounded (some may stay sharp), through the plate | `Cutout<n>Sketch` (the sharp polygon) and `Cutout<n>` (a cut through everything), then `Cutout<n>Fillet<g>` of its vertical edges | `cutout_<n>_<i>_len` per driving side, `cutout_<n>_fillet_r` (or `cutout_<n>_fillet_r_<g>` per radius group) |
| A rectangular block (pad) along X and Y standing on the top face | `Pad<n>` (a box joined to the plate) | `pad_<n>_w` (along X), `pad_<n>_l` (along Y), `pad_<n>_h`, the middle `pad_<n>_x`, `pad_<n>_y` |
| A rectangular blind pocket along X and Y with a flat floor, in the top or the bottom face | `Pocket<n>` (a box cut out of the plate) | `pocket_<n>_w`, `pocket_<n>_l`, `pocket_<n>_depth` (from that face), the middle `pocket_<n>_x`, `pocket_<n>_y` |
| A blind pocket of any other outline of straight sides (3 to 24 corners, each a real turn) with a flat floor, in the top or the bottom face | `Pocket<n>Sketch` (the mouth's outline on XY, every side a `Length` dimension) and `Pocket<n>` (a cut from that face down by `pocket_<n>_depth`), numbered after the rectangular pockets | `pocket_<n>_depth`, `pocket_<n>_<i>_len` per side |
| A step down from the top face along Z (a lower level whose region shares an edge with the outline) | written like a pocket of that region's outline: `Pocket<n>Sketch` and `Pocket<n>` cut from the top down to the level | `pocket_<n>_depth` (the step's height), `pocket_<n>_<i>_len` per side |
| The vertical corners of a rectangular plate rounded, each with its own radius (some may stay sharp) | one `Fillet<g>` per non-zero radius group | `fillet_r` (all rounded corners one radius) or `fillet_r_<g>` per group |
| The vertical corners of any other outline rounded, each with its own radius (some may stay sharp), inside and outside corners alike | one `Fillet<g>` per non-zero radius group (before the holes, so a hole may lie in an inside corner's rounding) | `outline_fillet_r` (all rounded corners one radius) or `outline_fillet_r_<g>` per group |
| A rectangular box with all twelve edges rounded with one radius, with through holes | `Fillet1` on all twelve edges of the extrude (the four `side|side`, the four `side|top`, the four `side|start`), before the holes; a box whose holes run along X or Y (a bar lying on its side) is a profile along that axis with `EdgeFillet1` on the same twelve edges | `edge_fillet_r` |
| A round or 45° chamfer on some of a rectangular plate's four top edges — a round on all four also when the vertical corners are rounded with the same radius, so the corners blend as sphere octants (a chamfer needs sharp corners; roadmap 8.4) | `FilletTop1` (a round) or `ChamferTop1` (a 45° chamfer) of the carried sides' top edges (`F2:side:l<i>\|F2:top`), after the corner fillets and the holes | `top_fillet_r` or `top_chamfer` |
| A round or 45° chamfer on some of a rectangular plate's four bottom edges — the same as the top, with sphere octants at corners rounded with the same radius (a chamfer needs sharp corners; roadmap 8.4) | `FilletStart1` (a round) or `ChamferStart1` (a 45° chamfer) of the carried sides' bottom edges (`F2:side:l<i>\|F2:start`), after the corner fillets and the holes | `bottom_fillet_r` or `bottom_chamfer` |
| The intersection of outlines of straight and circular arc sides (a stadium's round end, a bulge) extruded right across the part along two or three of X, Y and Z (a plate seen from above cut by a ramp seen from the side; every face flat and parallel to at least one axis) | `Sketch<k>` (each outline on its axis's plane) and `Extrude<k>` (the first a new body, each further one `intersect`), `Move1` | `extrude_<a>_len` (the length along axis `a`), `extrude_<a>_0` (where it starts along it) for each outline's axis; the outlines' corners as in the file (mesh2cad's point lists `outline_<a>`); each arc side of an outline without openings an `arc` curve with a `Diameter` dimension, `outline_<a>_arc_<i>_d` (its centre a free sketch point; a rounded corner of such an outline is an arc side between its tangent points); openings of straight sides right through an outline (a window through the part along that axis) are drawn in its sketch and are the extruded profile's holes (mesh2cad's `outline_<a>_cutout_<i>`); straight blind cuts and pockets of straight sides along X, Y or Z are `Cut<n>Sketch` and `Cut<n>` (a cut extrusion from its start; islands it leaves standing, as a letter's counter in engraved text, are drawn in its sketch as the profile's holes, `cut_<n>_island_<k>_<i>_len`, and a pocket's floor may have a hole going on down from it, as a nut trap's), `cut_<n>_len`, `cut_<n>_0` (anchored on the part's base — the face's expression where it opens on a face); a round side of a cut or of an island is an `arc` with its own diameter, `cut_<n>_arc_<i>_d` (`cut_<n>_island_<k>_arc_<i>_d`), and a cut with two round ends a slot, `cut_<n>_slot_len`, `cut_<n>_slot_w`, its centre, `cut_<n>_slot_angle` and, as its depth, `cut_<n>_len` (roadmap 5.5); the longest of the axes a rectangular pocket fits; along an axis without an outline the box's `base_<a>`, `base_c<a>`; round holes along X, Y or Z, through it or blind from a face — also two that cross inside the part, and one broken by pockets and slots along it — are `Hole<n>` (a cylinder cut out of it), `hole_<n>_d`, the hole's two coordinates across its axis (`hole_<n>_x`, `hole_<n>_y` along Z, anchored on the base, see below), `hole_<n>_depth` for a blind one, `hole_<n>_chamfer` for a 45° chamfer on its mouth where it opens on the box's face (a `Hole<n>Chamfer` cone cut, as on the bed side of Prusa's printed parts), `hole_<n>_chamfer_in` for a 45° taper under a blind hole's floor (mesh2cad's `chamfer_in`, a `Hole<n>Taper` cone cut); a round or 45° chamfer on some of the Z outline's top edges (sphere octant blends at corners rounded with the same radius) is a `FilletTop1` (round) or `ChamferTop1` (45° chamfer) of the carried sides' top edges (`F<id>:side:<curve>\|F<id>:top`), and likewise on some of its bottom edges a `FilletStart1`/`ChamferStart1` of the bottom edges (`…\|F<id>:start`), after the holes, `top_fillet_r`/`top_chamfer` and `bottom_fillet_r`/`bottom_chamfer` (roadmap 8.4) |
| Outlines stacked along X, Y or Z, each extruded over its own span (a base, a smaller block on part of it, another on that), when no intersection of outlines fits: every face square to the axis or along it, or one chamfer on all top edges of the top band (a bevel, or a roof); round openings in every band's section are holes right through the stack | per band `Sketch<k>` (its section on the axis's plane) and `Extrude<k>` from where the band below ends (the first a new body, the others joined), `Move1`, the top chamfer as `Chamfer1`, and round holes through every band as `Hole<n>` drilled along the axis | `extrude_<a><k>_len` and `extrude_<a><k>_0` (mesh2cad's names; a band's start is `extrude_<a><k-1>_0 + extrude_<a><k-1>_len`, so a band's new height moves the bands above); the bounding box's base `base_<l>`, `base_c<l>` across the stacking axis, which the move follows (roadmap 8.1); round holes through every band as `hole_<n>_d`, positioned by `hole_<n>_<l>` anchored on the base (roadmap 8.1); of the axes it stacks along, the one with the fewest bands |
| The same with several outlines at one height (a rack, a comb, a clip with teeth), with round sides, or from a mesh that is not exact: walls meshed with rows of corners a few micrometres off, facets leaning by a hair, a part touching itself along an edge, a facet or two missing (the holes are closed and the report says so, code `revmesh.mended`). Every wall facet must still lie on its layer's section, so a wall that really leans is refused | as above, each band's sketch with one closed loop per outline; runs of short sides on one circle are `arc` curves | as above; a band's further outlines are dimensioned as `outline_<k>_island_<i>_…`, an arc by its diameter |
| Layers as above with something cut in from another side: round bores across the layers, rounded slots and windows, bevels and braces, these also at any angle across the layers, countersinks and drill tips along the axis, and lettering engraved in a wall, with what stands in an A or O left standing. A ridge along a wall, such as a snap ridge, is a layer of its own with a cut on either side of it; cuts that run into one another are read one by one. Whatever is not one of these still refuses the part | as above, then per bore a cylinder cut `SideHole<n>`, per countersink or drill tip a cone cut `Sink<n>`, per slot, bevel, brace or letter a sketch and an extrude cut `SideCut<n>` | as above, plus `side_hole_<n>_d`, `_len` and `_x`/`_y`/`_z`; `sink_<n>_d`, `_tip_d`, `_len` and position; `side_cut_<n>_len`, `_0` and the sketch's dimensions. Each cut keeps its place in its layer when another layer gets longer |
| Layers whose outline changes on the way up: a bevel all round, a drafted boss, pocket or window, a foot that widens | as above; a loop whose sides all lean alike is extruded with a draft angle, one whose sides lean differently is a `loft` between two sketches | as above, plus `extrude_<a><k>_taper`, `island_<k>_<j>_taper`, `cutout_<n>_taper`, or the second sketch's `<loop>_top_…` |
| Turned pins with a conical tip standing on layers along their axis, as on hinges and snap fits: with or without a cylindrical neck, the tip pointed, blunt or rounded; a cone standing on a plate too | the part without its pins as above, then per pin a cylinder `Pin<n>Neck` and a cone `Pin<n>`, both joined, and a fillet for a rounded nose | as above, plus `pin_<n>_d`, `_tip_d`, `_len`, `_neck` and `_x`/`_y`/`_z`, and the fillet's radius |
| Rounds and chamfers along a rim, all round it or along a part of it that ends at a corner or on a wall, square or slanted (a step's edge running into a higher block), and in a part of layers also one that slots, notches or round bites have cut into pieces; a treatment that stops midway along an edge stays a mesh | the part without them, then `Blend<g>` (a `fillet`) and `BlendChamfer<g>` (a `chamfer`) on its sharp edges | `blend_r`, `blend_chamfer`, or one per size: `blend_r_<g>`, `blend_chamfer_<g>` |
| The same chamfer along edges that meet in corners, also over rounded walls | the sharp part, then `EdgeChamfer`, one `chamfer` with all these edges; its `corner` is `chamfer` where a small facet cuts each corner off, and left out where the chamfers meet in a point | `edge_chamfer` |
| Any of these lying askew in the file, turned about any axis (roadmap 6.1) | the part as above, laid straight, then `Turn1`, a `move` that turns it to where it lies; with the import's **align** option the turn is left out | as above, and `turn`, the angle; 0 lays the part straight |

The [examples](/guide/examples) show these on concrete STL files. The parameter names are
mesh2cad's, and the part stays where it is in the file. A chamfered
corner is simply one more straight side, so it comes over exactly.

An outline is tried along Z first, then X, then Y, so a box is always a plate along Z. On a Y
extrusion the sketch's vertical axis is -Z, so a slot's angle runs from +X towards -Z.

A grid wins over a bolt circle, because four corner holes are both. Two holes are never a pattern,
and a pattern with one hole missing or out of place stays single holes. Only a complete grid may
have one more hole of the same diameter beside it, if that hole shares no row or column with it.
Blind, counterbored and countersunk holes always stay single holes.

The positions follow the part's base (roadmap 8.1): what sits on its centre is written as the
base's middle, anything else as its distance from the nearer edge, and a hole grid or row
centred on the part from the middle by half its span; cut-outs anchor their sketch's first
corner (an elliptical one's centre) on the base the same way. On a rectangular plate the base is
`base_cx` / `base_cy` (or `base_z0 + base_t / 2` up a side wall) with `base_x` / `base_y` across
(`base_cx - base_x / 2 + 10 mm`, `base_cx - hole_grid_1_pitch_x * (hole_grid_1_nx - 1) / 2`). On
any other outline the base is its bounding box across the profile plane, `base_<l>` /
`base_c<l>`, with `extrude_0` / `extrude_len` along the extrusion axis; on a stack the same
across the stacking axis, with the bands' `extrude_<a><k>_len` spans along it; on a combined
part the outlines' `extrude_<a>_0` / `extrude_<a>_len` along their axes and the box's
`base_<a>` / `base_c<a>` along the rest; on a rectangular outline the base extents are the
outline's driving sides' own parameters, so resizing a side resizes the base with it. Each
part's move follows its base, so a larger base
keeps a centred hole centred and a corner hole at its edge distance, and a new pitch or count
keeps a centred pattern centred.

## Checks

The rebuilt part must match the mesh's volume within 1%, otherwise the mesh is kept. The import
report notes how much the volume changed because round facets became true circles.

SolidCraft builds the design in its sandbox before it is written, and the faces and edges it built must lie on the mesh
(0.4% of the part's diagonal, at least 0.1 mm). When it cannot build the design, or a feature is missing from what it
built, the next recogniser gets the part, up to six designs in all. The mesh is kept only when none of them passes.

Before that, topology gates refuse a mesh outright: every edge must belong to two faces (the
recognised faces close into loops; an exporter's T-junctions count), and a side wall must meet
its face at 90°. A mesh that fails either is kept as a mesh, with the reason in the report.

## Partly recognised parts

When a part is refused only because of features no recogniser knows yet — an opening right
through it (a hole that tapers all the way through in a curve no countersink's cone fits) or a
round along the top edge of a non-rectangular outline — the import does not keep it whole as a
mesh (roadmap 8.2).
It plugs those features, recognises the plugged part as usual, and cuts each feature back out of
it from the mesh's own facets: `Unrecognised<n>Mesh` (the feature as a mesh body),
`Unrecognised<n>Solid` (turned into a solid with SolidCraft's mesh conversion) and
`Unrecognised<n>` (cut from the part). An opening is a run of wall facets joining one hole loop
in the top face to one in the bottom face; its plug is its walls turned inside out and capped flat
at both faces. A pocket (a recess that does not go right through) is an opening from one face to
the rim loop of its floor: its walls and floor are dropped, the mouth is capped, and the plug is
the walls turned inside out, capped at the face and at the floor. A top-edge round or chamfer on an outline the plate recogniser does not read (not a rectangle,
or corners rounded with another radius) is the outer wall run whose top and bottom border loops
differ; its plug is the band's facets above the crease turned inside out, closed by the vertical
strip from the crease up to the top face and the annulus at the top. The result matches the mesh
and still passes the 1% volume gate; the report says which features were cut and why (code
`revmesh.partial`). The rest of the part is parametric as usual, but these cuts are not: they stay
where they are in the file when the part's parameters change. Openings with square walls are
plugged only when the part is refused even with the others plugged. SolidCraft’s native mesh conversion is a different workflow; see [Use](/guide/use).

## Several bodies in one file {#several-bodies}

A file that holds several separate parts, such as a plate of small parts, a box beside its lid or a
hinge printed in place, is taken apart, and every body goes through the recognition on its own
(code `revmesh.bodies`). Where all of them are recognised, the design holds one body for each
(`Body1`, `Body2`, …) with its own sketches, features and parameters; the parameters carry the
body's name, such as `body2_base_x`. Bodies that nothing recognises are tried as
[solids without parameters](#solid-fallback). If a single body is neither, the whole file stays a
mesh.

Files are taken apart up to 100,000 triangles and 32 bodies. Bodies that touch each other along an
edge or a face, and parts with a closed cavity inside, are not taken apart.

## Kept as a solid without parameters {#solid-fallback}

A part nothing recognises is not always left as a mesh. Up to 10,000 triangles, for a single
closed body or for each of [several](#several-bodies), the import adds SolidCraft's own **Convert Mesh** (method *Reconstruct*) after the mesh
in the timeline. The result opens as a solid you can model on, without sketches or dimensions;
the report says so (code `revmesh.solid`), next to why the part was not recognised. Suppress
`ConvertMesh1` in the timeline (`Body2 ConvertMesh1` for one of several bodies) to get the mesh body
back.

The conversion can miss the part without an error, so revmesh checks it in the app's sandbox first:
one closed body, volume and area within 1% of the mesh's, and faces, edges and facets within the
deviation limit of a rebuild (0.4% of the part's diagonal, at least 0.1 mm), and no flat face whose
outline touches itself, which SolidCraft can neither show nor export. Otherwise the mesh
stays as it is. The attempt can take up to about a minute. Such a solid never counts as
recognised.

## Not recognised yet

These variants are not generally supported; constrained variants can be recognised.
Since v0.12.0 whole-part lathes are written as revolve; v0.13.0 adds curved blind-cut profiles,
sphere/cone cuts and additional pocket-rim cases, v0.15.0 rounds and chamfers along rims with
rounded corners, v0.16.0 parts in layers with cuts from the side, v0.17.0 side cuts at any angle
and parts lying askew, v0.18.0 layers whose outline tapers, and rounds and chamfers that end on a
wall or that cuts have left in pieces; a part whose design SolidCraft cannot build now goes to the next
recogniser. v0.19.0 adds turned pins with a conical tip; when a dimension changes, cuts from the
side keep their place in their layer, and more fillets and chamfers over rounded corners stay on their edges. v0.20.0 adds
engraved letters, ridges along walls and cuts that run into one another, and writes arcs and round
slots in the cuts of combined parts with their own dimensions. The opt-in approximated core is not a verified
complete hybrid. Planned result classes: [Feature search](/guide/feature-search).

- a whole closed curve that is no circle or ellipse in one run, and curved sides too rough for
  one spline within the tolerance
- general blind or slanted slots
- corners rounded almost all the way along their sides
- pockets with curved sides, other shapes on the top face, a hole that meets a boss without coming out of its free end, pads on the bottom face, and any but a straight round boss on a side wall
- general blind holes with a drill point or a counterbore
- a round or chamfer that stops midway along an edge, lies on a slanted wall, or ends on a round wall
  of a part that is not in layers; equal chamfers that another block standing on the part partly covers
- combined extrusions with round holes ending in a slanted face (they stay openings of their
  facets), counterbored holes, round holes from a pocket's floor (a nut trap), curved sides other than
  circular arcs or in an outline with openings, cuts that touch each other
- layers with countersinks on bores across the layers, or a slanted band whose
  outline has more corners at one end than at the other

The [roadmap](/guide/roadmap) lists the order in which they are coming.
