# Partial recognition as a rate lever: feasibility check (roadmap 10.6, 2026-12-17)

Question (Stephan, 2026-12-17): would writing what *is* recognised as editable history and
keeping only the rest as mesh — instead of the all-or-nothing fallback — raise the conversion rate
or the user's benefit markedly? Measured on main `fa033fe` (corpus 21/108 rebuilt, PR #309 open
with 22/108), SolidCraft 0.67.0 (`solidcraft-cli`), no production code changed.

## What SolidCraft 0.73 offers

- A **mesh body cannot take part in modelling**: a boolean refuses it ("a boolean needs a solid
  body; mesh bodies can only be moved, measured and exported"). Mixing needs `mesh.convert`
  first, which turns a closed mesh into a faceted solid (one planar face per triangle).
- After conversion, `solid.combine` (join/cut/intersect) works between a parametric body and the
  converted mesh. This is what revmesh's existing partial path (roadmap 8.2, `partial.rs`) already
  writes for plugged openings: `mesh_import` → `mesh_convert` → `combine cut`.
- `mesh.convert` has a `reconstruct` method (faces fitted as plane, cylinder, cone, sphere,
  torus). On two corpus parts it failed both times (SMLib check failures, open faces) after
  20–48 s, and it yields no feature history anyway. Not a usable fallback today.

## What already exists in revmesh

- **8.2 plugs** (default on): unknown through-openings, pockets and a top-edge cap are cut from a
  recognised part as converted-mesh tools. In the corpus this fires on one part.
- **RM-021 approximate core** (opt-in `approximate`): from the `cuts` stage on, the combined
  recogniser's sharp core (the extrusions, without cuts) is written alone, no mesh.

## Experiment

For every part the import keeps as a mesh (87 of 101 downloaded/vendored files), the RM-021 core
was written (`import` with `approximate: true`), rebuilt with `solidcraft-cli run`, and compared
with the mesh (manifold3d booleans, trimesh distances). Then a **hybrid** design was built:
core + residue as converted mesh tools, in three variants:

1. `core − (core − mesh) ∪ (mesh − core)`: the residue pieces as exact cut/join tools;
2. the same with the cut tools' faces that lie on the core pushed 0.01 mm outwards (no
   coincident faces);
3. `core ∩ mesh`: one intersect with the whole converted mesh (a robustness probe; its editing
   semantics are poor, see below).

**Coverage** = share of the mesh's surface (20,000 area-uniform samples) lying within
`max(0.02 mm, 2e-4 · size)` of the core's surface, i.e. what the parametric part reproduces.

## Results

| Step | Parts |
|---|---|
| Kept as mesh | 87 |
| Reach a core (stage `cuts` or later) | 38 |
| Core rebuilds in SolidCraft 0.73 | 27 (11 fail in SMLib booleans of the core's own extrusions) |
| Hybrid builds exactly, variant 1 | 5 (+1 builds but deviates 11 %) |
| Hybrid builds, variant 2 | 1 |
| Hybrid builds exactly, variant 3 | 7 |
| Hybrid builds exactly in **any** variant | **9** |

The failures are SMLib boolean robustness on faces and vertices the tools share with the core
("a merged vertex needs tolerance … which reaches a vertex it does not bound", "no radial sector
lies between the faces", "an intersection was missed"), plus residue meshes that weld into
non-manifold edges where two residue pieces touch. Pushing the tools off the core (variant 2) made
it worse: the pushed facets create slivers.

Coverage of the 27 buildable cores: median **49 %** (quartiles 29 % / 69 %); 4 parts ≥ 80 %.
The core is nearly always a superset of the part (`mesh − core` ≤ 0.1 % of the volume): it is
the extruded hull, and the residue is what is cut away inside it — median 80 % of the part's own
volume, up to 38× for a hollow box.

| Part | Coverage % | Cut residue % of volume | V1 | V2 | V3 |
|---|---:|---:|:---:|:---:|:---:|
| flashforge-adventurer-5m-enclosure | 86 | 17 | ok | – | ok |
| prusa-steel-sheet-holder | 81 | 7 | ok | – | – |
| reversible-hinge | 49 | 23 | deviates | – | ok |
| desk-organizer | 42 | 530 | ok | – | ok |
| gridfinity-box-quick-print-lite | 40 | 3811 | ok | – | ok |
| playstation-ps5-dualsense-controller-stand | 26 | 187 | – | ok | – |
| star-grip-knob | 26 | 80 | – | – | ok |
| car-seat-headrest-hook | 23 | 188 | ok | – | ok |
| knurled-screw-knob-nut | 11 | 69 | – | – | ok |

## Assessment

- **Rate**: partial results do not count as converted, so the rate is unchanged. Counted as a
  share of the corpus' surface reproduced parametrically (below), 9 hybrids at a mean 43 %
  coverage add about 3.9 part-equivalents to today's 22: from 20 % to about 24 %. Even if every
  one of the 38 cores built and every hybrid worked, it would add about 14 (to about 33 %).
- **Reach**: the 32 parts stopped at `faces` and the 14 at `silhouettes` have no core at all.
  Partial recognition does not get past the two largest blockers; it only re-packages parts that
  already reach `cuts`.
- **Benefit**: what is parametric is the outer extruded hull; holes, pockets and ribs — the
  features users most often want to change — sit in the frozen residue. A dimension edit moves
  the hull and leaves the residue where it was in the file (as the 8.2 plugs already do); in
  variant 3 any growth is clipped by the original mesh. That is a weak "keep designing" story.
- **Rebuild fidelity**: every hybrid depends on SMLib booleans between a faceted solid and exact
  faces that coincide with it; at 9 of 27 this is not a property revmesh can guarantee or fix on
  its side. A self-check fallback to the mesh would hide the failures, not remove them.
- **Cost**: the residue must be computed inside the wasm sandbox (3D mesh booleans in Rust within
  128 MiB — no such dependency today), welded into closed, non-touching pieces and then pass the
  host's self-check. Estimate 2–3 weeks for a robust version, for about 9 of 87 parts.

## Recommendation

Not the breakthrough; do not build the general hybrid now. The rate is held by `cuts.inside`
(24 parts) and the faces gate (32), and only recognisers that clear them move it (roadmap 11.3
first, as agreed). Three cheap follow-ups are worth it:

1. **Rebuild gate for the RM-021 core** (≈ ½ day): 11 of 38 approximate cores do not build in
   SolidCraft 0.73. The opt-in path should rebuild-check the core like a full recognition (the
   plugin's self-check) and fall back to the mesh, and `corpus.py` should measure it.
2. **Surface-share metric next to the rate** (≈ 1–2 days): report per part and in total the share
   of the mesh surface a written design reproduces parametrically (1 for a rebuilt part, the
   coverage for a partial one, 0 for a mesh). It shows progress inside parts that still fail and
   is honest about partial results; the binary rate stays the headline.
3. **Piece-level partial in `cuts`** (measure first, ≈ 1 week if it pays): where `find_cuts`
   explains all inside pieces but one, write the explained cuts parametrically and plug only the
   unexplained piece through the existing 8.2 path. That keeps holes and pockets editable — the
   part of the benefit the hull-plus-residue variant lacks — and touches far fewer shared faces.
   Measure first how many `cuts.inside` parts have exactly one or two unexplained pieces.
