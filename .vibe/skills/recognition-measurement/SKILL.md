---
name: recognition-measurement
description: >-
  Measure any change to revmesh's recognisers before it counts: run the pinned unit tests, the
  blind SolidCraft-built fixtures, the real-printables corpus and the leave-one-out ablation, and
  record the numbers. Covers the corpus workflow (`scripts/corpus.py fetch` / `baseline.py
  --check`), the recognition-rate and piece-dispatch examples, `scripts/ablation.py` with the
  `ablation::Mechanism` switches, and the roadmap's measurement rules — never tune on the
  holdout, never quote the tuned `printables-checked` set as a quality measure, no rule that fits
  a single part. Use before and after every recogniser change (crates/revmesh-core), when
  diagnosing a `cuts.inside` blocker, when adding an ablation mechanism, and before claiming a
  roadmap item (11.10 / RM-042) is done.
license: MIT
---

# Recognition measurement

A recogniser change only counts with numbers behind it (roadmap 11.10, RM-042). This skill is
the measurement half of recogniser work; [`revmesh-recognition-knowhow`](../revmesh-recognition-knowhow/SKILL.md)
is the building half. Record every measurement in `research/<topic>-<YYYY-MM-DD>.md` and in the
roadmap entry (EN and DE), as the existing research notes do.

## The loop, in order

1. **Unit tests pin the behaviour.** `cargo test -p revmesh-core --lib` (≈980 tests). New
   mechanisms get unit tests at the reader they extend (e.g. `combined/cuts/tests.rs`), plus a
   negative test (a removal piece is no boss, a sliver is no feature).
2. **Gates stay green.** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
   warnings` (CI also runs clippy for `wasm32-unknown-unknown`), `cargo test --workspace`.
3. **Blind fixtures** — random SolidCraft-built designs revmesh never saw
   (`scripts/blind-parts.py --seed <S> --count 40 --out target/blind/<S>-40`; needs
   `SOLIDCRAFT_CLI`). Families: `box`, `lathe`, `terrace`, `bowl` (`--families`). Measure:
   `cargo run --release -p revmesh-core --example recognition_rate -- --json target/blind/<S>-40`.
   A new mechanism gets a fresh blind family when its geometry class has none. The same seed
   always gives the same parts — reuse one seed per experiment so configurations compare on
   identical parts (`scripts/ablation.py` does this itself).
4. **The real corpus.** `python3 scripts/corpus.py fetch` (downloads into `target/corpus/`,
   never committed), then per set
   `cargo run --release -p revmesh-core --example recognition_rate -- --json target/corpus/<set>`
   for `printables` (typical), `holdout`, `prusa`. Compare verdict + refusal reason per part
   against `baseline.json`; CI pins this with `python3 scripts/baseline.py --check` and the
   "recognition rate on the printables corpus" job. Rebuilds need `SOLIDCRAFT_CLI`:
   `corpus.py results` / `sealed`.
5. **Diagnose a blocker.** `cargo run --release -p revmesh-core --example piece_dispatch --
   --json target/corpus/holdout` lists, per `cuts.inside` part, every unexplained piece with its
   close error (`rim_not_planar`, `cap_failed`, closed volume + verdict), area share and
   kinematic class.
6. **Ablation (leave-one-out).** `python3 scripts/ablation.py` switches one mechanism off at a
   time on corpus + blind parts from one fresh recorded seed. Mechanisms live in
   `crates/revmesh-core/src/ablation.rs` (`Mechanism::ALL`, `name()`) and the mirrored
   `MECHANISMS` list in `scripts/ablation.py` — add new ones to both. The plugin never switches
   anything off; only measurement examples call `switch_off`. Quick manual check:
   `recognition_rate --off <name> --json <dir>`.

## The rules that make the numbers honest

- **Never tune on `printables-holdout`** — it is the regression set. Improvements are judged on
  `printables-typical` + blind seeds; establish a fresh sealed holdout (`sealed-holdout.json`,
  aggregate-only reporting via `corpus.py sealed`) before evaluating.
- **`printables-checked` is the tuned set** (100 % by construction) — never quote it as a
  quality measure. The honest numbers are the typical/holdout rates (currently ~10–18 %) and the
  area-weighted surface share (holdout ~4 % despite 10 % part rate).
- **No rule that fits a single part.** Every mechanism must be general and measured alone; a
  "0 flips so far" step may land as a building block only if it is general, gated and recorded
  (see the 11.3 steps in the roadmap), never as a special case.
- **Report flips, regressions and blockers moved** — e.g. "`cuts.inside` 21 → 18, 2 parts flipped
  to combined, none stopped earlier, none changed verdict" — and the corpus/blind numbers behind
  each claim.
- Baseline changes go through the CI-pinned `baseline.json` (the `baseline-update.yml` workflow
  regenerates it on merges); never hand-edit it.

## Adding a measurement knob

New mechanism → new `Mechanism` variant in `ablation.rs` (doc comment with roadmap ref, entry in
`ALL`, `name()` arm), same name in `scripts/ablation.py`'s `MECHANISMS`, `crate::ablation::on(...)`
at the single decision point in the recogniser, and the roadmap entry noting the switch exists.
