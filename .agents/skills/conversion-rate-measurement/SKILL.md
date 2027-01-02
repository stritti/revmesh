---
name: conversion-rate-measurement
description: >-
  Use when a change touches recognition (crates/revmesh-core plate/, combined/, recognize/, stack/,
  blends, lathe) and you need to know whether it raises, keeps or lowers the conversion rate: before
  claiming a rate gain or "no regression", when corpus/results.json or baseline.json is stale, when
  CI's recognition rate job is red, or when judging whether a mechanism earns its place (ablation).
license: MIT
---

# Measuring the conversion rate

The rate counts parts SolidCraft **rebuilds within the gate**, not parts a recogniser accepts. A
change is judged on three things: corpus parts flipped, blind parts gained and lost, and parts that
got further without flipping.

## Setup

```sh
V=$(grep -m1 -oP 'SOLIDCRAFT_VERSION: \K[0-9.]+' .github/workflows/ci.yml)
mkdir -p /tmp/solidcraft && curl -fsSL "https://github.com/tangency-labs/solidcraft/releases/download/v$V/solidcraft-$V-linux-x86_64.tar.gz" | tar xz -C /tmp/solidcraft
export SOLIDCRAFT_CLI=/tmp/solidcraft/solidcraft-$V-linux-x86_64/bin/solidcraft-cli
python3 scripts/corpus.py fetch
```

Use the version CI pins; another SolidCraft can build or refuse different designs.

## 1. Compare base and branch on blind parts

Blind parts show whether a change generalises; the corpus alone rewards tuning to its parts. Build
the base in its own worktree with its own target directory, and measure both on the same seed:

```sh
SEED=$RANDOM; BLIND=$PWD/target/blind/$SEED
python3 scripts/blind-parts.py --seed $SEED --count 40 --out "$BLIND"      # per family; 10 while iterating
git worktree add /tmp/revmesh-base origin/main
build() { cargo build -q --release --locked -p revmesh-core --example recognition_rate; }
build && (cd /tmp/revmesh-base && CARGO_TARGET_DIR=/tmp/revmesh-base/target build)
mkdir -p /tmp/rate
target/release/examples/recognition_rate --rebuild --json "$BLIND" > /tmp/rate/head.json &
/tmp/revmesh-base/target/release/examples/recognition_rate --rebuild --json "$BLIND" > /tmp/rate/base.json &
wait
python3 - /tmp/rate/base.json /tmp/rate/head.json <<'PY'
import json, sys
base, head = (json.load(open(p)) for p in sys.argv[1:])
FULL = {"plate", "profile", "combined", "stack", "lathe", "bodies"}
ok = lambda r: r["result"] in FULL and r["rebuild"] == "ok"
print("full:", sum(map(ok, base.values())), "->", sum(map(ok, head.values())), "of", len(head))
for f in sorted(head):
    b, h = base[f], head[f]
    if ok(b) != ok(h) or b["stage"] != h["stage"]:
        print("GAINED" if ok(h) > ok(b) else "LOST" if ok(b) > ok(h) else "moved", f, b["stage"], "->", h["stage"], h["blocker"], h["rebuild"])
PY
git worktree remove --force /tmp/revmesh-base
```

`outcome` reads `unchecked` here because the parameter edits were not run; add `--param-edits` for
the outcome class (one SolidCraft run per parameter, slow).

Every `LOST` part needs an explanation or a fix before the PR. Tuned on one seed? Confirm on a
fresh one.

**No blind family has the feature?** (`scripts/blind-parts.py` lists them: box, lathe, terrace,
bowl, rim, layers, sided, skewed, tapered, askew, multi, ledge, crossed, pinned, engraved, slotted, ridged, edged.) Then the blind run says nothing about the change. Add a family that builds the feature from
SolidCraft's own features, never through revmesh's writers, and measure base against it first.

## 2. Update the corpus results

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=3 CARGO_TARGET_DIR=target/corpus-build python3 scripts/corpus.py results
python3 scripts/baseline.py                # after results, never before: it hashes them
python3 scripts/corpus.py sealed           # aggregate only
git diff --stat corpus/results.json baseline.json
```

`corpus.py results` takes 15 to 20 minutes that way: run it in the background, once the blind
comparison looks right.

Commit both files in the PR that changes them. Both are generated: never edit them by hand.

CI's `recognition rate` job checks both files and is part of the required check `CI ok`.

## 3. Judge a mechanism (optional, long)

`python3 scripts/ablation.py --out research/ablation/<date>.json` switches each mechanism off alone.
Run it for a new mechanism or when one looks useless, not per PR. A new mechanism needs a switch in
`crates/revmesh-core/src/ablation.rs` **and** an entry in `MECHANISMS` in `scripts/ablation.py`.

## Report

State all four, also when they are zero:

| | Report |
|---|---|
| Corpus | full, partial, approximate, mesh, unchecked: before → after, and which parts flipped |
| Blind | full before → after, gained and lost, seed and count |
| Progress | parts that moved to a later or earlier stage |
| Conditions | revision and SolidCraft version |

"0 flips, N parts one stage further" is a valid result. Partial and full are never added up.

## What does not count

- A part recognised with `rebuild: "failed"` (the user gets the mesh) or `"deviates"`.
- A gain from a rule keyed to one corpus part, or from a wider fidelity gate.
- Per-part results of `corpus/sealed-holdout.json`: never print, inspect or commit them. Do not run
  `recognition_rate` on `target/corpus/sealed`; only `corpus.py sealed`.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
