---
name: recognition-blocker-diagnosis
description: >-
  Use when a part stays a mesh and the cause is unclear, when the conversion rate stagnates although
  recogniser PRs merge, when choosing which recogniser work comes next, or when a design is
  recognised but SolidCraft's rebuild fails. Symptoms: reason.combined.*, reason.plate.*, stage or
  blocker in corpus/results.json, "SMLib boolean" errors.
license: MIT
---

# Diagnosing what blocks recognition

Recognition is all or nothing and most refused parts have a **chain** of blockers. Removing the
first one usually flips nothing. So measure how far the chain goes before writing a recogniser.

## 1. Find where parts stop

```sh
python3 - <<'PY'
import collections, json
from pathlib import Path
rows = collections.Counter()
for name, parts in json.loads(Path("corpus/results.json").read_text()).items():
    for r in parts.values():
        if r["outcome"] != "full":
            rows[r["stage"], r["blocker"] or f"rebuild {r['rebuild']}"] += 1
for (stage, blocker), n in rows.most_common():
    print(f"{n:3} {stage:15} {blocker}")
PY
```

- `stage` and `blocker` are the **combined** recogniser's furthest attempt; `reason` is what the import
  tells the user and can come from another recogniser. Rank work by stage and blocker.
- Stage order and the refusals of each stage: `STAGES` in `crates/revmesh-core/src/combined/mod.rs`.
- A blocker's text and id: `crates/revmesh-core/locales/en.json`.

## 2. Look closer with the measuring tools

Each is measurement only and takes files or folders. Build with `--release`.

| Parts stop at | Run | It tells you |
|---|---|---|
| `faces` | `cargo run -q --release -p revmesh-core --example curved_residue -- FILE...` | whether the curved residue is rotational, extruded, helical or free form |
| `faces` | `python3 scripts/surface-classes.py FILE...` | the share of square, slanted and doubly curved surface |
| `cuts` | `cargo run -q --release -p revmesh-core --example piece_dispatch -- FILE...` | the unexplained removal pieces, whether they close, whether a reader takes them |
| any | `cargo run -q -p revmesh-core --example params -- FILE --design out.json` | the parameters and report, and the design to open |

Before deriving a new mechanism, read what was already measured and rejected: `research/`
(`curved-residue-*`, `cuts-inside-*`, `piece-dispatch-*`, `partial-recognition-*`,
`surface-share-ablation-*`) and the roadmap item's notes.

## 3. Test the lever before building it

1. In a scratch worktree, make the suspected blocker pass unconditionally (skip the refusal, ignore
   the facets). This code is thrown away.
2. Run `recognition_rate --json` over the corpus folders and list the **next** stage and blocker of
   every affected part.
3. Decide from the counts:

| Result | Decision |
|---|---|
| Parts flip and rebuild | build the general version |
| Parts move on and land on one shared next blocker | build only together with that one |
| Parts scatter over many blockers, or nothing moves | record the measurement in `research/`, choose another lever |

4. Group affected parts by geometry, not by blocker id: one id often hides unrelated shapes. A lever
   that fits one part is a special case and is not built.

## 4. Recognised, but the rebuild fails

`recognition_rate --rebuild` prints SolidCraft's error on stderr and keeps the design in
`$TMPDIR/revmesh-corpus-rebuild-<pid>/` (`/tmp` without `TMPDIR`). Rebuild it alone with `"$SOLIDCRAFT_CLI" run --in part.json --out part.stl`.
Known causes of SMLib boolean errors, each with a general remedy in the writer:

- a cut wall coincident with an outline wall: push the cut wall out past the material;
- a chord edge tangent to another outline's wall: write the arc instead of chords;
- a cut corner lying on an outline arc: push it off radially;
- a bore ending exactly in a face: run it past the end.

Never widen a tolerance or drop the part from the measurement to hide a failed rebuild.

## Record the result

Write a dated note in `research/` with revision, counts and decision, **also when the answer is
"no lever"**, and correct the open item's rationale (`roadmap-maintenance`). For building the
recogniser use `revmesh-recognition-knowhow`; for proving its effect `conversion-rate-measurement`.

Holdout parts: `printables-holdout` is a regression set. Parts of `corpus/sealed-holdout.json` must
never be diagnosed one by one.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
