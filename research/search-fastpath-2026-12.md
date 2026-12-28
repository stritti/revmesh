# The feature search versus the fast paths (roadmap 12.3, RM-047)

Measured 2026-12-28, main `b9aa9e9` plus the `search` ablation switch of this branch, built
`--release --locked`, SolidCraft 0.75.0 (`SOLIDCRAFT_CLI`), toolchain per `rust-toolchain.toml`.
The two remaining RM-047 points: the fast-path comparison on the fixed regression corpus and the
fresh holdout, and the WASM budget of the integrated search. The switch is measurement-only
(`revmesh_core::ablation::Mechanism::Search`, `recognition_rate --off search`); the plugin always
runs the search.

## Fast-path comparison

Every corpus set, all mechanisms on versus the search switched off, `recognition_rate --rebuild
--measure --json`. The "Rebuild-verified" columns count a full recognition whose SolidCraft
rebuild passes — a rebuild-only success. **Parameter edits were not run** (no `--param-edits`),
so the outcome contract (roadmap 12.4, RM-048) classifies every rebuild-verified part in these
runs as `unchecked`, not as a verified full outcome; these are not verified-full counts. The
comparison the table exists for is relative — identical invocation both sides — and the CI corpus
comment at `94ddf64` (which runs the parameter edits) independently confirms 25 of 108 parts
fully recognised with no change against main. The fresh holdout is the sealed track, reported in
aggregate only.

| Set | Parts | Rebuild-verified (all on) | Rebuild-verified (search off) | Parts via search | Recognition ms (on / off) | Peak MiB (on / off) |
|---|---:|---:|---:|---:|---|---|
| Checked Printables | 7 | 7 | 7 | 0 | 28 / 29 | 1.1 / 1.1 |
| Typical Printables | 45 | 9 | 9 | 0 | 183 873 / 132 552 | 81.1 / 81.1 |
| Historical holdout | 50 | 7 | 7 | 0 | 237 792 / 167 458 | 114.2 / 114.2 |
| Prusa MK3S | 6 | 2 | 2 | 0 | 6 725 / 5 266 | — |
| Sealed holdout (aggregate) | 24 | 3 | 3 | 0 | 119 249 / 69 972 | 40.1 / 40.1 |
| Blind, seed 20261228 | 238 | 192 | 192 | 0 | 1 048 684 / 695 575 | 170.0 / 170.0 |

No part flips, gains or loses in either direction; no part's furthest combined stage or result
class moves (the typical, holdout and blind comparisons list zero diffs). The search converts no
part of the regression corpus, the sealed holdout or the fresh blind set: every corpus refusal it
sees fails its own whole-model gates (assembly coverage, exact volume, topologically sound mesh),
so the parts keep their mesh fallback as before. The search costs runtime on the refusals —
between +28 % and +70 % of a set's recognition time depending on the set (the scan runs on
every part whose fast paths refuse) — and no measurable peak-heap change (the peaks are
dominated by the largest meshes either way).

Consequence: the search stays a bounded second path behind the fast paths (its whole-model gates
held, no trap, no fake success on the corpus), and the next rate levers are the ones the roadmap
ranks next (RM-049's host-side shell rebuild, RM-050's ordering, the RM-051 external references).

## WASM budget of the integrated search

`solidcraft-cli plugin test` on the built component (`cargo xtask component`, plugin.json limits:
128 MiB, 120 s deadline, 10¹¹ fuel), scratch plugin folder with synthetic two-post fixtures (two
disjoint boxes — every fast path refuses, the search assembles them; the walls subdivided so the
sections see interior event levels):

| Fixture | Triangles | Interior z levels (per post) | Sandbox result |
|---|---:|---:|---|
| posts.stl | 24 | 0 | passed, 0.23 s |
| posts-n8 | 1 536 | 7 | passed, 2.3 s |
| posts-n16 | 6 144 | 15 | passed, 32.6 s |
| posts-n32 | 24 576 | 31 | passed, 273.6 s |
| posts-dense (native `large_mesh_bench`) | 98 304 | 63 | parametric, 198.2 s, 61 MiB peak |

The search itself fits the 128 MiB (the occupancy fields are capped as designed); its cost is
time, superlinear in the scan points per level, and a scan over the point budget
(`sections::MAX_SCAN_POINTS`) refuses the axis and keeps the mesh fallback, so an over-dense
scan contributes no candidate (pinned by the fixture budget tests). At about
25 000 triangles and 31 interior levels a search-converted part passes the sandbox in under five
minutes; the 98 000-triangle case finishes natively in 198 s at 61 MiB and is beyond a practical
in-app import.

Not verified by these measurements — and not claimed: that a scan *below* the point budget but
over the plugin's deadline or fuel refuses before the sandbox terminates it. `Budget` counts
candidate units and polls the cancellation callback (`control::cancelled`); it does not see
elapsed time or remaining fuel, and the deadline is the host's, not the search's. The sandbox
run of the 98 000-triangle case was stopped from the outside after more than nine minutes
without a completed refusal, which is consistent with that gap. `a_cancelled_search_returns_no_design`
pins only a cancellation already set before the search starts, not an exhausted deadline
mid-scan. Deadline and fuel safety for an under-budget but over-deadline scan remains open —
the scan-point bound is the only guard measured here.

Measurement artefacts: the per-part `ms` above are the example's own timing (native process time
including the SolidCraft rebuild); the plugin-test `ms` include the CLI's model check. Both runs
were alone on the machine except where noted.
