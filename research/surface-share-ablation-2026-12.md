# Parametric surface share and leave-one-out ablation (roadmap 11.10, 2026-12-18)

Roadmap 11.10 (RM-042): report, next to the rate, how much of each part's surface the written
design reproduces parametrically, and judge every recognition mechanism by what it adds alone.
Rule (Stephan, 2026-12-17): the share per part and per set, both as the mean of the parts and
area-weighted; a share gain counts only where the fidelity gates hold. Measured on this work's code (pre-squash commit `10f531c`
on main `7702353`; no recogniser changed), SolidCraft 0.67.1. Raw data:
[ablation/2026-12-18.json](ablation/2026-12-18.json), summary
[ablation/2026-12-18.md](ablation/2026-12-18.md), blind parts
[ablation/2026-12-18-blind-manifest.json](ablation/2026-12-18-blind-manifest.json).

## What was built

- **Surface share** (`check::surface_share`): of 4,000 area-uniform points on the mesh, the share
  within the rebuild gate's deviation limit (`max(4 · tol, 0.1 mm)`) of the rebuilt design.
  Counted only where the rebuild passes `check_rebuild` (volume and both surface distances), else
  0. A `partial` part (8.2 plugs) counts the parametric body alone, without the plugs cut from the
  mesh. Where the opt-in RM-021 sharp core exists for a part kept as a mesh, `core_share` records
  what that core would reproduce — reported, never counted. `recognition_rate --rebuild` writes
  `area`, `surface_share` and `core_share`; `corpus/results.json`, `baseline.json` and the PR
  corpus comment carry them (mean of parts / area-weighted per set).
- **Off switches** (`revmesh_core::ablation`): one relaxed atomic per mechanism, set only by the
  measurement examples (`recognition_rate --off slabs,lathe`); the plugin has no option for it and
  runs everything. Mechanisms: `slabs`, `curved_cuts`, `cells` (11.3), `ring_blends`,
  `sharp_core`, `pinched_notches` (11.4), `lathe`, `lathe_holes` (11.5, #290), `plugs` (8.2).
- **Blind generator** (`scripts/blind-parts.py`): random SolidCraft designs written from
  SolidCraft's own features (never by revmesh's writers), built by `solidcraft-cli run`. `box`:
  one or two edge treatments (rounds/chamfers on edge groups or random edges), an optional pocket,
  up to four vertical holes through or blind, some with a rounded or chamfered rim. `lathe`: one to
  three coaxial sections along X, Y or Z, an optional bore, step round, cross hole and rim
  treatment. Same seed, same parts.
- **Ablation runner** (`scripts/ablation.py`): all on, then each mechanism off alone, on the four
  corpus sets and the blind parts. One fresh seed per experiment (here **499983750**: 40 boxes and
  40 lathes, 78 built, 2 dropped because SolidCraft cannot fillet them), recorded and reused for
  every configuration. Per part: rate, stage, blocker, share, fidelity, recognition time and peak
  heap; parameter edits (RM-024, the first four millimetre parameters raised by 1 mm) with all on.

## Results with everything on

| Set | Converted | Surface share, mean of parts | area-weighted | `core_share` of mesh parts (median, n) |
|---|---:|---:|---:|---:|
| checked | 7/7 | 100.0 % | 100.0 % | — |
| typical | 8/45 | 17.8 % | 13.8 % | 56 % (13) |
| held-out | 4/50 (+1 partial) | 8.7 % | 4.2 % | 56 % (13) |
| Prusa | 2/6 | 33.3 % | 33.4 % | 65 % (3) |
| blind | 65/78 (boxes 26/38, lathes 39/40) | 86.8 % | 84.0 % | 95 % (3) |

- The share of the corpus sets is the rate plus partial parts: every converted part reproduces
  its whole surface (the rebuild gate already demands it), the one held-out `partial`
  (`kitchen-packet-organizer`) adds 0.355 of a part. The area-weighted share sits below the mean:
  the parts revmesh converts are the small, simple ones.
- **Fidelity held** on every converted part (that is the gate), **parameter edits 358/360**: the
  two failures are blind lathes with a cross hole (`lathe-002`, `lathe-019`), one hole parameter
  each — a lathe-holes design that breaks when one of its hole dimensions changes.
- Where SolidCraft builds the RM-021 sharp core of a corpus part kept as a mesh (29 parts), the
  core would reproduce a median 56 % of its surface; that is the size of the gap the cut readers
  leave (cf. the 49 % of the [partial recognition check](partial-recognition-2026-12.md), measured
  there with a tighter tolerance).
- Cost: median recognition 0.8–1.1 s per corpus part (max 20 s). **Peak heap 149 MiB natively on
  `eibos-cyclopes-vent-plug` (held-out)** — above the plugin's 128 MiB; it is kept as a mesh
  either way, but the import may trap instead of falling back. Worth a separate look (11.x budget,
  `large-stl-performance`).

## Leave-one-out

| Mechanism off | Held-out | Typical | Blind | Other effect |
|---|---|---|---|---|
| `slabs` (11.3) | 0 parts; 2 stages back (car-seat hook, skadis hooks to `cuts`) | **−1** (AD5X enclosure), knurled knob `edge_bands` → `cuts` | 0 | — |
| `curved_cuts` (11.3) | 0 | 0 | 0 | none measured |
| `cells` (11.3) | 0 | 0 | 0 | none measured |
| `ring_blends` (11.4) | 0 | 0 | **−4 +4** | the four gained are parts ring blends spoil (below) |
| `sharp_core` (11.4) | 0 | 0 | **−2 +1** | — |
| `pinched_notches` (11.4) | 0 | 0 | **−3** | — |
| `lathe` (11.5) | **−1** (eibos dryer plug) | 0 | **−27** | — |
| `lathe_holes` (#290) | 0 | 0 | **−11** | — |
| `plugs` (8.2) | 0 parts, share −0.7 pt (kitchen-packet partial) | 0 | 0 parts, share −3.5 pt (three partial boxes) | — |

Times per configuration are not comparable in this run (four configurations ran in parallel on
four cores); peak heap was the same part in every configuration.

## What it says

1. **Every 11.4/11.5 mechanism earns its place on the blind parts**, none on the corpus except the
   lathe (eibos plug) and slabs (AD5X): the corpus parts still stop before the blend step, as
   measured before. Slabs is the only 11.3 step with a measured corpus effect.
2. **`curved_cuts` and `cells` show no effect anywhere.** By the decision rule they are candidates
   to simplify — but the blind generator has no spherical bowls or mixed removal pieces, so the
   rule cannot judge them yet. Before dropping anything: add a pocket family with curved floors and
   stepped pockets to `blind-parts.py` and re-run.
3. **Ring blends both win and lose.** With `ring_blends` off, four blind parts are lost (box rims)
   but four others convert that fail with it on: three boxes become `partial` with ring blends on
   (`box-026`, `box-029`, `box-036`: rounded edges plus a rounded hole rim) and one lathe's design
   no longer rebuilds (`lathe-014`, chamfered rim). The general fix is a fallback in
   `recognize_blended`: when the ring-blend core is refused, try the plane–plane core alone. That
   is the first improvement this ablation finds; it is not in this PR (measurement only).
4. **`sharp_core` off gains `box-036`** too — the same part ring blends spoil; the fallback in 3
   covers it.
5. **The parametric share does not move the priority.** On the corpus it is the rate plus one
   partial part; the gap it shows (a median 56 % for the sharp cores of mesh parts) is the cut and
   blend residue the 11.3 readers do not explain — the same `cuts.inside` and curved-surface
   blockers. The share becomes informative once partial or hybrid results are written more often.

## Next

- ~~`recognize_blended` fallback without ring blends (point 3)~~ — done, see below.
- Lathe hole parameter edits that break the rebuild (2 of 360).
- The 149 MiB heap peak on one held-out part.
- A blind pocket family (curved floors, steps) so `curved_cuts` and `cells` can be judged.
- Re-run `scripts/ablation.py` (fresh seed) for every recogniser PR of item 11; the
  [piece dispatch measurement](piece-dispatch-2026-12.md) (roadmap 11.9) used the same code base.

## Ring-blend fallback (2026-12-18)

Cause of the four parts spoiled by ring blends:

- `box-026`, `box-029`, `box-036`: through holes with a rounded top rim. `ring_core` maps the
  rim onto its sharp circle, and the sharp rim takes its corners from where the band's facets
  cross it. SolidCraft meshes the torus band in strips whose pattern changes in one sector, so
  the restored rim has steps of 1.4° and, in that sector, up to 5.2° (3.6 times the median). The
  plate's round-hole test allows 2.5 times the median (`steps_even`), refuses the rim as round,
  reads it as a polygon pocket and stops at `cutout.not_through`. On the mesh as it is the plate
  reads the rounded rim itself.
- `lathe-014`: a disc with a 0.8 chamfer on its outer rim. With the chamfer as a ring blend the
  core is read as a profile and passes the volume gate, but SolidCraft cannot chamfer the picked
  edge 0.8 (the largest that fits there is 0.3 mm). Without the ring blend the part is a lathe.

The fallback: `recognize_inner` tries the part's ring core first; when the recognisers refuse
it, the part is tried again with the rings left in the mesh, after the lathe (with the
plugin's 16-candidate budget, a fallback before the lathe used up the budget of 13 blind
lathes). The import reports `ImportResult::ring_blends`; when the app's self-check fails a
design with ring blends, the plugin imports again with `ImportOptions::leave_ring_blends` and
keeps that design when it passes. `recognition_rate --rebuild` does the same when a rebuild
fails.

| set | before | after |
|---|---|---|
| blind, seed 499983750 (78 parts) | 65 | 69 (+box-026, box-029, box-036, lathe-014; none lost) |
| blind, fresh seed 471616920 (75 parts) | 64 | 64 (ring blends gain 3 there, spoil none) |
| corpus (108 parts) | 21 | 21 (every part's result, rebuild and stage unchanged) |

Root fix still open: the ring core's restored rim could be resampled evenly (or take the
cylinder's own corners), so the plate reads it without the fallback.
