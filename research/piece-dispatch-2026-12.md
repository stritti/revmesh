# Residual-driven piece dispatch, step 1: would an existing reader take the pieces? (roadmap 11.9, 2026-12-18)

Question (roadmap 11.9, RM-041, step 1 — measurement only): of the removal pieces that stop
parts at `cuts.inside`, how many would one of revmesh's existing readers take if each were offered
alone, and how many parts would flip if they all were? The dispatch loop of step 2 is built only if
that count is large enough. Measured on the branch of the 11.10 work (on main `7702353`,
SolidCraft 0.68.0); no recogniser changed.

## Method

`examples/piece_dispatch.rs`, on every corpus part that is kept as a mesh with the combined
recogniser stopped at `reason.combined.inside`:

1. **The unexplained pieces.** `recognize::unexplained_pieces` runs the combined recogniser with a
   recording on: where the cut reader (straight cuts, slabs, the spherical cut, cells, the noise
   rules) explains no piece, it records *every* such piece instead of refusing at the first, and
   the attempt with the fewest is kept. The recogniser's verdict is unchanged.
2. **Closed into a solid.** `recognize::close_piece` turns the piece's facets round (they face into
   the removed material) and caps each rim loop: flat when the loop lies in one plane; where it
   meets the hull on several faces, each rim edge takes the plane of the part's facet beside it,
   the loop is split into one run per plane and each plane is capped with its runs, joined along
   the hull's edges (through the corner where three planes meet). T-junctions on the rim (an
   exporter splitting a wall at another facet's corner) are split, and a rim that passes a corner
   twice is walked loop by loop.
3. **Offered to every reader.** The closed piece goes through `recognize::classify` — plates,
   profiles, combined parts, stacks, blends, lathes; a verdict other than `mesh` means a reader
   takes it as a solid that could be cut from the hull. The open piece is also classified
   kinematically (`kinematic::classify_kinematic`: rotational, extruded, spherical, helical), the
   class a cut reader along a slanted or rotation axis would need.

## Result

25 corpus parts stop at `cuts.inside` and stay meshes. 23 of them leave unexplained pieces (the
other two, `blum-clip-mounting-plate-jig` and `prusa-steel-sheet-holder`, find cuts for every
piece but fail the boundary check afterwards — not a dispatch case).

| Outcome per piece | Pieces |
|---|---:|
| Taken by a reader (`plate` 1, `profile` 1) | **2** |
| Closed, but no reader takes it (`not_manifold` slivers, `face.no_top_outline`, `inward`, flat single facets) | 21 |
| Cannot be closed by caps on the hull's planes (`rim_not_planar`: the faces beside the rim are curved or faceted, no planes meeting in corners) | 44 |
| Cap fails (the rim crosses itself in its plane) | 3 |
| **All** | **70** |

- **Parts with every piece taken: 0.** The two taken pieces are in `gridfinity-box-quick-print-lite`
  (a 56-facet lip, 1.2 % of the surface; its 306-facet piece, 23 %, does not close) and
  `y-belt-holder` (39 facets, 0.9 %; two more pieces do not close).
- **Kinematic class of the open pieces: none for all 70.** No unexplained piece is one rotational,
  extruded, spherical or helical surface; they are mixed patches (walls with curved floors, stairs,
  ribs, steps of slanted faces), as the part-by-part `cuts.inside` diagnosis of 2026-12-17 already
  found (roadmap 11.4's remainder).
- The largest pieces by surface share all fall in the "cannot be closed" group: `ultimate-card-box`
  54 %, `switch-dock-cover` 45 %, `m2-adapter` 30 %, `prusa-mini-lcd-back-cover` 28 %,
  `framework-trackpad-spacer` 25 %, `ikea-platsa` 24 % ×2, `desk-organizer` 24 %,
  `gridfinity-box` 23 %.

Per part (pieces: facets, share of the part's surface, outcome) the example prints the full list;
run it on the corpus directories after `python3 scripts/corpus.py fetch`.

## Assessment

- **Step 2 as specified is not worth building now.** Offering the pieces to the existing readers
  takes 2 of 70 and flips no part; the rule "the loop only if parts would flip" says stop.
- **Why the readers do not get the pieces:** two thirds of them do not even reach a reader as a
  solid. Their rims sit on curved or finely faceted parts of the hull (fillets, chamfers, tilted
  walls next to the pocket), so the removal volume is "hull minus part" bounded by curved patches;
  building it needs a 3D mesh boolean inside the sandbox (none today, see the
  [partial recognition check](partial-recognition-2026-12.md): 2–3 weeks and SMLib-robustness
  risk on the host side). Of the pieces that do close, the readers refuse them for the same reasons
  they refuse the parts: slivers, no single top outline, inward walls.
- **What this means for the order.** `cuts.inside` is not a missing-dispatch problem but a
  missing-reader problem for mixed curved patches; the levers are the same as for the faces gate:
  blends on pocket floors and rims (11.4's sharp core applied to the removal volume, not only to
  the outside), stepped or sloped floors read as several slabs at tilted levels, and rotational
  sub-pieces (11.5) — each of which the kinematic class "none" says is not one surface but a
  combination. The dispatch loop (RM-041 step 2) becomes useful once one of those readers exists
  and a piece set has more than one reader each taking a part of it.

Re-run this measurement whenever a piece reader lands: `piece_dispatch` is cheap (about two minutes
on the corpus in release mode).
