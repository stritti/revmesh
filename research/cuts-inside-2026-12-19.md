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
