---
name: roadmap-maintenance
description: >-
  Keep the roadmap evaluated and up to date at every occasion it changes:
  docs/guide/roadmap.md (EN) and docs/de/guide/roadmap.md (DE) stay in sync, done items carry the
  release they shipped in (`vX.Y.Z`, or "unreleased" until the next `chore: release` lands), and
  the open items are listed in priority order — update all of it whenever a change lands on a
  roadmap item (reference `roadmap X.Y` in the commit message, as the git history does), when a
  release PR merges, and before picking the next item to work on; the README only
  links to it. Use before merging any PR that implements, extends or invalidates a roadmap item, and
  on every `chore: release` merge.
license: MIT
---

# Roadmap maintenance

The roadmap is the project's plan of record: `docs/guide/roadmap.md` (canonical, English) and
`docs/de/guide/roadmap.md` (German mirror — same structure, same facts).
`README.md` only links to it. `CHANGELOG.md` and the version files are release-please's — never
hand-edit them, only read release tags from them.

## When to run this skill (every occasion)

1. **A change lands on a roadmap item.** Commit messages reference the item (`(roadmap 3.12)` —
   see the git history). In the same pull request, update the roadmap: mark the item (or
   sub-item) done, keeping the existing scope note.
2. **A release is cut.** When a `chore: release x.y.z` PR merges, stamp every `unreleased` done
   item with the new tag `vX.Y.Z` (read the tag from `CHANGELOG.md` / `.release-please-manifest.json`,
   never guess it), and re-check the prioritised open list. Then do the follow-up PR of
   `release-cut` section 3 (release date, Workshop listing) without being asked.
3. **Picking the next item to work on.** Read "Peer-reviewed execution order" and then "Open points, prioritised" in
   `docs/guide/roadmap.md` first, and keep that priority order honest — one line of rationale per
   open point.
4. **Docs drift.** When the README's "What it recognises" list no longer matches what is released,
   sync it (keep it short: details belong in `docs/guide/recognition.md`).

## How to update

- Done items carry their release inline: `(done in v0.1.0-beta.2)`, a range when the item spread
  over releases (`(done in v0.1.0-beta.6–v0.2.0)`), and `(done, unreleased)` for work merged after
  the latest release — re-stamped when the next release is cut. Done items are never deleted or
  renumbered: the numbered structure is stable so commits, issues and docs can reference
  `roadmap X.Y`.
- Open items live in the "Open points, prioritised" section at the top, in priority order with a
  one-line rationale each; sub-remainders inside a partly done item (e.g. 5.2's "round outlines,
  D-shaped cut-outs … stay a mesh") are referenced from there.
- Keep EN and DE identical in structure and facts: same items, same done/unreleased marks, same
  release tags, same priority order — only the language differs.
- Release tags come from the `chore: release` commits / `CHANGELOG.md`; the next version is determined by release-please — confirm
  against `release-please-config.json` and the manifest, don't assume.

## Boundary note

Roadmap and README changes are docs-only and never touch the plugin boundary, so the SolidCraft
`docs/plugins.md` conformance gate of the `solidcraft-*` skills does not apply to this skill; if
a roadmap-driven change does touch the plugin crate, that change itself goes through the gate.

## Peer-reviewed execution order and backlog (roadmap 10)

Read the "Peer-reviewed execution order" before the historical open-point inventory. The
English roadmap remains canonical, the German roadmap mirrors it, and
`research/reverse-engineering-backlog.md` holds RM-001–RM-052 acceptance scenarios and dependencies.
Keep these three consistent; do not create a competing planning system. Roadmap 12
(geometry-guided feature search, RM-045–052) is the current second path behind the recognisers:
`docs/guide/feature-search.md` defines its scoring, its verified/unverified outcome classes and
the experiments; the recognisers' fast paths and whole-solid gates stay untouched by it.

- Quality baseline, fidelity, resource and host contracts precede broad recogniser expansion.
  Continue corpus-driven roadmap 8.4 and safe 8.2 work in parallel once baseline gates exist.
- Pick the highest-priority unblocked package, using measured refusal frequencies and dependency
  status; explain any reprioritisation. Reference both stable roadmap X.Y and RM IDs in the PR.
- Distinguish planned, in progress, merged/unreleased and released. Do not mark a whole item done
  when only a subcase works; record remaining scope and acceptance evidence. An open PR is not
  delivered. Check current main and open release/alignment PRs before updating.
- Update backlog dependencies and acceptance evidence together with both roadmap languages;
  preserve historical item numbers and measured corpus results with their revision.
- Host capabilities and proposed thresholds remain unknown/experimental until tested. Record
  blockers and unavailable checks; no invented release tags or promised version numbers.
- If the execution order changes, update the prioritised inventory or explicitly mark its older
  ordering historical; do not leave two conflicting plans of record.
- The sealed evaluation track (`corpus/sealed-holdout.json`) is picked blind and reported in
  aggregate only (`python3 scripts/corpus.py sealed`): never write, quote or inspect a per-part
  result of it — that would unseal it — and keep it out of ablation per-part output
  (`scripts/ablation.py` excludes it). `corpus/printables-holdout.json` is no longer blind
  (seven parts were inspected for the section experiment): regression only, never an
  unbiased-generalisation claim.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
