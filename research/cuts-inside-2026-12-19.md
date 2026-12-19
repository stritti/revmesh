# What `cuts.inside` leaves: measured probes and the first target mechanism (roadmap 11.3, 2026-12-19)

Question (roadmap 11.3, RM-033, continuing the [piece dispatch](piece-dispatch-2026-12.md) of
2026-12-18): what geometry class does the combined recogniser's cut reader actually leave
unexplained on real parts, and which general mechanism takes the most of it first? Measured at
main `a9e35ea` (v0.12.0 plus the unreleased cuts work), no recogniser changed.

## Method

Two probes, both on synthetic watertight parts (built with exact CSG booleans, `manifold3d`),
so the recognition — not the meshing — is what fails:

1. **Probes of what already works.** A square boss (10 x 10) and a round boss (d = 12) standing
   on the flat floor of a rectangular pocket, and a round pocket with a torus fillet at its
   floor, each in a 60 x 60 x 20 plate. All are *recognised*: the bosses become the pocket
   cut's islands (the slab reader's sections exclude the boss footprint as material), the
   round filleted pocket goes through the plate reader. So simple bosses are **not** a blocker.
2. **Probes of what fails.** A rectangular pocket (40 x 40, corner radius 4 at the mouth) whose
   floor rim carries a 2 mm treatment — once a 45° chamfer, once a quarter round. Both are
   *refused*, each at its own stage:

| Fixture | Refusal | Stage |
|---|---|---|
| `pocket-floor-chamfer.stl` | `reason.combined.edge_band` | `edge_bands` |
| `pocket-floor-round.stl` | `reason.combined.inside` | `cuts` |

Both fall back to the RM-021 sharp core (`partial`), so the import is safe but the pocket's
treatment is lost and with it the editable floor geometry.

The same two fixtures are committed under `plugin/revmesh/tests/`, pinned by
`combined::tests::a_treatment_on_a_pocket_floor_rim_refuses_today`.

## Why the readers refuse

- The band reader (`combined/edges.rs`) carries a top or bottom band round the rims of cuts
  that open on the top or bottom face (`verify_band`'s pockets), and the step-edge reader
  carries a treatment on the sharp part's own mid-height step edges. The rim where a
  pocket's **floor** meets its walls is neither: it is a cut's edge at 0 < z < size[2]. The
  chamfer's facets are set aside as a band and then refused (`edge_band`); the round's facets
  are not even read as a band — the cut reader leaves them unexplained (`inside`).
- This matches the piece dispatch's part-by-part finding ("walls with curved floors, stairs,
  ribs, steps of slanted faces") and the roadmap's own 8.4 remainder ("treatments on edges
  slanted in plan and doubly curved blends"): the measured real-part residue is dominated by
  treatments on removal-volume rims, of which the axis-plan pocket floor rim is the
  axis-aligned case every other class builds on.

## The mechanism to build next

**Cut-rim treatments (11.3 / 8.4 remainder):** a round or 45° chamfer along the rim where a
cut's floor meets its walls, plan-straight, carried as one `Blend<n>` / `BlendChamfer<n>`
feature of the cut's floor edge — the same write-back the ring blends use (edges picked on the
staged body by `edge_names::name_picked_edges`), and the same gates as the step-edge treatment:
the band runs along the whole rim loop, its cross-section is one radius or one 45° leg pair,
and the volume it leaves matches the mesh within the existing gate.

Measured order after that stays as the piece dispatch set it: tilted floors and rotational
sub-pieces, each judged by the corpus and the ablation run before it counts.

## Update 2026-12-19: the mechanism, first slice landed

`CombinedSpec::cut_edges` (roadmap 11.3): a round or 45° chamfer along a cut's wall line at a
level — the wall the slab reader stood at the rim it read — verified against the band with the
step-edge machinery's gates (whole-loop coverage, one radius or one 45° leg pair, sphere-octant
corner blends, plus the two centres a pocket's floor treatment needs: the ball past the level
and, its radius the rim's inset, right on the corner), written as one `PocketFillet` /
`PocketChamfer` of the rim's edges, picked by their sides' midpoints.

| Fixture | Recognition | Rebuild (SolidCraft 0.67.1) |
|---|---|---|
| `pocket-floor-chamfer.stl` | `combined`, `cut_edges` = 1 (r = 2, chamfer) | **ok, surface share 1.0** |
| `pocket-floor-round.stl` | `combined`, `cut_edges` = 1 (r = 2, round) | deviates: +0.64 %, 1.17 mm |

The chamfer is exact end to end: the nested reading's stub corner carries the 45° plane the
mesh's band lies on. The round is recognised (spec and volume) but its fillet belongs to the
*virtual* edge where the wall plane and the floor plane meet — two cuts' faces, 2 mm apart, no
edge of the design — so the host's fillet of the stub corner rebuilds off the mesh and the
plugin's self-check falls back to the mesh body, as before (no regression, no gain either).
The follow-up: read such a pocket as one cut (the wall's own rim), or a feature that bridges
the two cuts' faces. The same nested reading bounds the parameter edits (RM-024): the host
refuses a chamfer larger than the 2 mm stub it sits on (`eval after changing pocket_1_chamfer
failed` in `cargo xtask check`), so both fixtures live in `crates/revmesh-core/tests/data/`
(recognition tests) until that representation lands; the plugin gates keep their fixtures.

Corpus: typical and held-out both byte-identical to `baseline.json` (0 diffs on result, stage
and blocker), the ablation-friendly gates unchanged.

Re-measure with the fixtures above; the round flips when its representation lands.

## Update 2026-12-19: one-cut reading landed, both rims exact

The pocket now reads as **one cut**: with the band set aside, the walls and the floor touch
only through the treatment, so `pieces` splits them and each piece read on its own nests the
pocket (a channel over a floor slab). `find_cuts` offers the whole inside as one slab reading
besides — with the bands' bounding boxes taken off the material sections (so the treatment's
region does not pinch the cut's ring at the band's levels) — and keeps it when it explains
the inside with fewer cuts. The subtraction is confined to that offer: the plain path's
sections see the mesh's own material, so a step edge's band (an extrusion's fillet, its box
over solid material) does not corrupt the notch's reading (the stepped-L corner-blend test
caught exactly that while the subtraction ran unconditionally).

The rim the treatment belongs to is now real: whatever axis the cut reads along. A cut along
X or Y is sliced at the level (`Cut::rim_ranges`), its rim running round each range's
rectangle; the candidates, the writer's edge picks and the volume's rim length and corners
follow the same slice. A chamfer at such a rim *adds* material relative to the sharp cut (the
cut over-removes the corner; the 45° plane keeps the wedge), so the volume's corner term is
the mitre's double-counted overlap, r³/3 per corner, signed by the rim's material side.

| Fixture | Recognition | Rebuild (SolidCraft 0.67.1) |
|---|---|---|
| `pocket-floor-chamfer.stl` | `combined`, 1 cut (X, 10–50 × 8–20), `cut_edges` = 1 (z = 8, r = 2, chamfer, concave) | **ok, surface share 1.0, deviation 0.0000 mm, volume +0.000 %** |
| `pocket-floor-round.stl` | `combined`, same cut, `cut_edges` = 1 (z = 8, r = 2, round, concave) | **ok, surface share 1.0, deviation 0.0161 mm, volume +0.006 %** |

The round's fillet now sits on the design's own floor-rim edge (RM-024 follows: the host
rebuilds after `pocket_1_chamfer`/`pocket_1_fillet_r` +1 mm, `cargo xtask check` all green),
so both fixtures moved back to `plugin/revmesh/tests/` and take part in the plugin gates.
Corpus: typical and held-out re-measured, 0 diffs on result, stage and blocker against
`baseline.json`.

## Update 2026-12-19: the ceiling rim carries unchanged

The treatment's mirror — the rim where a cavity's **ceiling** meets its walls — carries with
no change to the mechanism. Probes: the pocket-floor fixtures mirrored (z -> 20 - z), the
cavity opening on the bottom face with its treated rim at z = 12, once a 45° chamfer, once a
quarter round. Both read `combined` with one cut and one `cut_edges` entry (z = 12, r = 2,
the round concave), and both rebuild exact in SolidCraft 0.68.0 (chamfer 0.0000 mm, round
0.0161 mm deviation, surface share 1.0 each — the mirror image of the floor fixtures' numbers).
The band's hypotheses run both ways round the level, the round's mirrored centres and the
signed volume terms cover the hanging band, and the concave probe lands on the material side
either way: the mechanism is direction-general, pinned by
`combined::tests::a_treatment_on_a_cavity_ceiling_rim_is_carried` and the plugin gates
(59 rebuilds green, param edits included). Corpus: 0 diffs against `baseline.json`.
