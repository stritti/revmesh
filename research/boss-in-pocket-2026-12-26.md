# Boss-in-pocket: material islands at `cuts.inside` (roadmap 11.3 step 7, #326, 2026-12-26)

Question (roadmap 11.3, RM-033, continuing #326's measurement): can a leftover piece that bounds
*material* — a boss or pad standing in a pocket — be read generally, as an island of the cut it
stands in?

## Measurement first (what `cuts.inside` actually leaves)

`--example piece_dispatch -- --json` on `printables-typical` (45) and `printables-holdout` (50),
main + this branch:

- 13 + 10 parts stop at `cuts.inside`, leaving 32 + 33 unexplained pieces.
- Classes: `rim_not_planar` 24 + 16 (the dominant class by area, up to 53 % of a part's
  surface — removal volumes opening onto curved or slanted hull walls), `closed → mesh` 7 + 14
  (closed solids no existing reader takes, mostly small pads/ribs), `cap_failed` 1 + 2,
  `closed → plate` 1.
- The closed solids are the boss/pad class of #326's plan — but small (0.1–0.7 % of surface each).

## Finding: welded bosses already work

A synthetic box with a rectangular pocket and a rectangular boss welded to its floor
(60 x 40 x 20, pocket 30 x 20 x 10, boss 10 x 10 x 5) is recognised as combined *before* this
change: the pocket+boss is one touching piece and the slab reader splits it into two Z cuts,
the lower carrying the boss footprint as an island. So the corpus's bosses are read when they
weld to the pocket floor.

## The mechanism built

A piece that arrives *separate* (its base rim not welded to the floor — e.g. a treated floor rim
set aside as a band between boss and floor) and bounds material (closed signed volume positive)
is absorbed by `boss_island`/`absorb_boss` in `combined/cuts.rs`: the containing cut splits along
its axis at the piece's ends and the piece's footprint (the silhouette of its end facets) becomes
the island of the middle slab. `merge_same_axis` never merges cuts with different islands
(`same_islands`), so the split survives. Gates unchanged: the `bounded` check and the 1 % volume
gate after the cut loop.

Supporting changes: `piece_volume` now returns the *signed* volume (callers take the magnitude);
new `bosses` ablation mechanism (`ablation.rs`, `scripts/ablation.py`).

## Result on the corpus

101 parts (typical + holdout + prusa), `recognition_rate --json` before/after: **0 flips,
0 regressions** (verdict and refusal reason identical on every part). Piece dispatch on holdout:
33 → 33 unexplained pieces — the reader fires on none of them, because the real pieces either
weld (read by slabs) or are rim_not_planar removal volumes. Pinned by two unit tests at the cut
reader (`a_boss_standing_in_a_pocket_becomes_an_island_of_the_pocket_cut`,
`a_removal_piece_in_a_pocket_is_no_boss`).

## Assessment

The mechanism is general (not tuned to any part) and safe, but adds no measured conversion yet —
kept as the 11.3 step-7 building block behind the `bosses` switch, exactly the discipline the
roadmap uses for 0-flip steps. The measured next lever by area is `rim_not_planar` (40 pieces,
dominant surface share), which needs the trimmed-intersection groundwork (roadmap 9.5) or a
curved-rim reader — not this step.
