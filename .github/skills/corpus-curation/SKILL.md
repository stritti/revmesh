---
name: corpus-curation
description: >-
  Use when adding real STL files to revmesh's test data: a new corpus set or sealed holdout from
  Printables, a vendored part checked against its author's source, a user's bug-report STL, or when
  a corpus download fails its sha256 or its licence is in question.
license: MIT
---

# Adding real parts to the corpora

A corpus is only worth something if its parts were chosen without knowing how revmesh does on them
and if their licence allows the use. `corpus/README.md` describes the manifests.

## Which set?

| Purpose | Set | Files |
|---|---|---|
| Unbiased evaluation | a new sealed set (`"sealed": true`) | downloaded, never committed |
| Regression on typical parts | a new set picked by search | downloaded, never committed |
| Checking parameters against the author's source | `printables-checked` | vendored in `plugin/revmesh/tests/printables/` |
| One defect | not a corpus: a synthetic fixture or unit test that shows the defect | generated |

Never add a part because it converts well, and never drop one because it does not. Existing sets stay
as they are, or the rate is no longer comparable; new parts go into a new set.

## Licence

Only **CC0 or CC BY** (no NC, ND, SA) from Printables; `scripts/pick-printables.py` filters for them.
A user's file only if they may share it and say so. Each part keeps its author's licence, is used
unchanged, and its manifest entry names author, page and SPDX licence. A vendored part also gets its
entry in `NOTICE`.

## Pick a set blind

```sh
grep -ho '"search": "[^"]*"' corpus/*.json | sort | uniq -c     # searches already used: take others
python3 scripts/pick-printables.py corpus/<set>.json target/corpus/<set> "<search>" "<search>" --per-search 5
python3 scripts/corpus.py fetch
```

Choose the searches before seeing any result and keep what the script picks. It takes the results in
Printables' own order, skips models another set holds, and records the sha256. It uses the public
GraphQL API because www.printables.com refuses scripted requests.

**Sealed set:** add `"sealed": true` to the manifest **before** the first measurement. A single
`corpus.py results` without it writes per-part results and the set is no longer blind. Afterwards only
`python3 scripts/corpus.py sealed` measures it. Once a part has been looked at, the set is a
regression set for good; say so in `corpus/README.md` and pick a new one.

## Register it

1. A label in `LABELS` in `scripts/corpus.py` (it also sets the order in the PR comment). An open set
   also needs its English and German label and its place in `order` in
   `docs/.vitepress/theme/Corpus.vue`, and its section on the compatibility pages (EN and DE).
2. A row in `corpus/README.md` and the paragraph on the corpora in `docs/development.md` and
   `docs/de/development.md`.
3. For an open set `corpus/results.json`, and for every set `baseline.json`: see
   `conversion-rate-measurement`.
4. How the parts were chosen (date, searches, rule) in `research/printables-corpus.md`.
5. State the rate per set. A total over all sets changes when a set is added, without revmesh having
   changed.

A **vendored** part also needs its `printables-*.json` case in `plugin/revmesh/tests` and its expected
values, taken from the author's source and not from revmesh's output, in
`crates/revmesh-core/tests/printables.rs`.

## A download fails

`does not match its sha256` means the author replaced the file. Do not just update the hash: that
swaps the part unnoticed. Say so in the PR and re-measure, or remove the part and note why.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
