# mesh2cad 0.45 measured against revmesh (roadmap 5.5–5.7, 2027-01-01)

Upstream: mesh2cad v0.45.0 (`c967852`, also the head of its main branch that day). revmesh: `363e7fa`, SolidCraft 0.79.0.
Follow-up of the [parity map](mesh2cad-parity.md), which was last compared at v0.33. Nothing was built.

## Result

mesh2cad offers **no lever for the recognition rate**, but it shows where parts revmesh reads **exactly are hard to edit**.

| Measured | Result |
|---|---|
| mesh2cad on corpus parts revmesh has not in full (58 of 61, the three largest left out; 90 s limit) | a CadQuery script for 1 (`endstop-block`), 28 refused, 29 over the limit |
| revmesh on the shapes of mesh2cad's own tests (213 meshes, CadQuery's own tessellation, no noise) | 203 read and rebuilt by SolidCraft within the gate, 2 partial, 8 not |

The 8 are single cases, such as a boss on a slanted wall or a drill point in a tapered boss. The limit of 90 s is short
for mesh2cad: its documentation reports scripts for all six Prusa parts. Three of them, run again with 160 s, did not finish here either.

## Exact but hard to edit

All three concern parts read as a combination of extrusions (`combined`). mesh2cad names the feature, revmesh does not.

| Feature | mesh2cad | revmesh | Full corpus parts (of 47) |
|---|---|---|---|
| Round ends and arcs in blind cuts, pockets and slots | `slot_N_len`, `_w`, `_depth`, `_angle` | the cut's sketch is a chain of short straight sides, each with its own length: 63 or 126 of them for one blind slot, depending on how finely it was meshed | 8, clearly in 6 |
| Counterbore | `hole_N_cbore_d`, `_cbore_depth` | two separate bores on one axis | 2 (5 counterbores) |
| Row, grid or bolt circle through a pad | one pattern | single holes | not counted |

Counted in the written designs: eight or more neighbouring corners of straight sides on one circle (radius below 200 mm,
within 3 µm); pairs of holes at the same position. The eight parts are `handle-extruder-ender-3-v3-ke`, `socket-organizer`,
`micro-servo-sg90-round-mounting-plate`, `nylock-mod-spacer-tool`, `one-hand-multimeter-probe-tweezer-adapter` and
`new-enclosure-of-flashforge-ad5x`, and with short runs only `nema17-spacer-plate` and `y-belt-idler`. The branch of #421, which writes circles and
clipped arcs of parts in *layers* whole, gives the same count: it does not touch these cuts.

Causes in the code: `combined/cuts.rs` carries no arc sides, `combined/curves.rs` keeps an arc whose facets lie exactly along
the axis as straight sides, and `hole_features` in `recognize/combined.rs` writes each bore as a cylinder cut, without the
heads and patterns the plate writer has.

## Not taken over

- Fitting noisy meshes: revmesh reads exact exports (scans are roadmap 9).
- Refusing edits that no longer fit, script exporters and the MCP server: they belong to mesh2cad's scripts; in revmesh
  SolidCraft edits and rebuilds the design.
