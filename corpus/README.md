# Corpora of real printed parts

What revmesh makes of real parts (roadmap 8.3), measured on six sets. Each `<set>.json` is the
single list of its parts; the docs' [compatibility page](https://stritti.github.io/revmesh/guide/compatibility)
and the test and CI checks are generated from or checked against these files.

| Manifest | Parts | Files |
|---|---|---|
| `printables-checked.json` | Printables parts checked against their authors' sources (CC0 / CC BY) | vendored in `plugin/revmesh/tests/printables/` |
| `prusa-mk3s.json` | Original Prusa i3 MK3S printed parts, mesh2cad's benchmark (GPL-2.0) | downloaded, never committed |
| `printables-typical.json` | 45 typical printed parts chosen by search (CC0 / CC BY), see `research/printables-corpus.md` | downloaded, never committed |
| `printables-holdout.json` | 50 more parts picked the same way from ten other searches by `scripts/pick-printables.py`, never looked at while tuning a recogniser | downloaded, never committed |
| `printables-fresh.json` | 50 parts picked the same way on 2027-01-01 from ten new searches, to find what stops parts revmesh was not developed with; open to inspection | downloaded, never committed |
| `sealed-holdout.json` | the sealed evaluation track (roadmap 12.4, RM-048): 24 parts picked blind from six new searches, measured in aggregate only — `python3 scripts/corpus.py sealed` reports the outcome classes' counts, refusal reasons and surface shares, and no per-part result is ever written | downloaded, never committed |

A manifest is `{"dir": …, "parts": [...]}` (a sealed one adds `"sealed": true`); each part has `file`, `title`, `url` (the model's
page), `author`, `author_url` and `licence` (SPDX), and optionally `original` (the file's name at
the source), `search` (the Printables search it came from), `checked_against`, and `download` with
`sha256` for files that are not committed.

`results.json` is generated, never edited: `python3 scripts/corpus.py results` downloads the
missing files, imports every part (`recognition_rate --json`) and records per part its `result`,
the `reason` the import reports, the outcome contract's counting (`outcome`, roadmap 12.4:
full / partial / approximate / solid / mesh / unchecked, where `solid` is a part kept as a mesh that
SolidCraft's own conversion turns into a checked solid without parameters, with `solid_faces` faces — a rebuild whose parameter edits failed is
unchecked, not full), `curved_pct` (`scripts/surface-classes.py`), and the part's
surface `area` and parametric `surface_share` (roadmap 11.10: the share of its surface the written
design reproduces, counted only where SolidCraft rebuilds it within the gate; `core_share` where
the opt-in sharp core exists). `exact_deviation` (RM-059) is the distance in mm between the source and
the rebuilt solids' exact faces: `max` and `rms` over the source's `vertices`, and `back`, the largest distance from
the faces back to the source. It is recorded beside the gate, not part of it. `warnings` names the
features SolidCraft builds with a warning, such as a sketch whose constraints conflict. Run it and commit
the file whenever a change alters a result; `crates/revmesh-core/tests/printables.rs` and CI's
`recognition rate` job fail otherwise. The parts are not covered by revmesh's MIT licence: each
stays its author's, under the licence named in its manifest.

The pinned roadmap 10.1 baseline (backlog RM-001) is `baseline.json` at the repository root — not
in this folder, because everything in `corpus/` is read as a set manifest. It ties the results above
to the generating revision, the pinned toolchain (`rust-toolchain.toml`), the SolidCraft version CI
tests against plus the vendored WIT's hash, and the hashes of the manifests and vendored fixtures,
with a refusal-reason histogram. Like `results.json` it is generated, never edited:
`python3 scripts/baseline.py` rewrites it, `python3 scripts/baseline.py --check` (run in CI) fails
while it is stale.
