---
name: solidcraft-plugin-landscape
description: >-
  Re-audit the SolidCraft community plugin landscape and turn it into actionable learnings for
  revmesh. Sources: the index at https://tharje.github.io/solidcraft-plugins/ (source repo
  tharje/solidcraft-plugins — data/plugins.json, data/compat.json, verified.json, repos.txt,
  scripts/update.py, scripts/compat.py, the quality-check issue template) and, above all, the
  GitHub repos behind the listed plugins — above all the ones relevant to mesh-to-CAD: importers
  (dutchman-cad/dutchman, Autodesk Import, sw2sc, Parasolid XT), mesh repair and recognition
  (JakeMathews/mesh-solidify, MisterMakerNL/OpenSourceCAD.nl-Pattern-Finder), and the
  highest-starred, most-downloaded, recently updated or newest entries, plus revmesh's own two
  listings. Run on a cadence and on triggers (new SolidCraft release, roadmap reprioritisation,
  a watched repo ships), record a dated snapshot under research/plugin-landscape/, and feed
  actionable findings into the roadmap via roadmap-maintenance — never a competing tracker.
license: MIT
---

# SolidCraft plugin landscape watch

The SolidCraft plugin ecosystem is the project's neighbourhood: the same host, the same sandbox
limits, the same users. revmesh is itself listed on the index (the `revmesh` importer and
`revmesh-convert` command, owner `stritti`). Watching the neighbours shows what works in practice
under the same constraints — distribution, CI, quality gates, honest documentation of host limits —
and where mesh-to-CAD is heading (importers that rebuild editable history, pattern recognition on
imported bodies, mesh repair).

## When to run this skill

- **Cadence:** about monthly.
- **On a new SolidCraft release** (the pinned tag in `AGENTS.md` changes, or a new release appears
  in tangency-labs/solidcraft): the whole landscape re-validates against it; check `compat.json`
  for which plugins load in the newest version.
- **Before picking the next roadmap item** (together with `roadmap-maintenance`): a competitor's
  move may reprioritise recognition work.
- **When a watched repo ships a release** or jumps in stars/downloads on the index.
- **When revmesh's own listing changes** (version, stars, downloads, "Loads in SolidCraft …" status).

## What to inspect, and where

1. **The index and its machinery** — `gh api repos/tharje/solidcraft-plugins/...`:
   - `repos.txt` (curated overrides) and the GitHub topic `solidcraft-plugin`
     (`gh api "search/repositories?q=topic:solidcraft-plugin&per_page=100"`) for the full set.
   - `data/plugins.json`: per plugin — repo, version, release zip, stars, downloads, topics,
     permissions declared in the manifest, last update. Sort by stars, downloads, `updated`, and
     creation date; the site's own sort orders are "Most stars", "Most downloads", "Recently
     updated", "Newest".
   - `data/compat.json`: the automated "Loads in SolidCraft X" results.
   - `verified.json` + the `quality-check.yml` issue template: the community quality-check
     protocol and its criteria (installs clean via `plugin check`; every command runs via
     `solidcraft-cli plugin test` with body-count and volume assertions; bodies stay valid and
     editable; permissions no broader than needed — never network; open-source licence, README
     with install/use, a zip per release, issues open).
   - `.github/workflows/update.yml` / `compat.yml` and `scripts/update.py` / `compat.py`: daily
     scrape from GitHub; compat test runs each plugin's latest release inside SolidCraft's sandbox
     in CI under a read-only token, with a separate publish job.
2. **The GitHub repos of the relevant plugins.** Relevance filter for revmesh: everything in the
   index categories "Import & export" and mesh-related "3D printing" (mesh repair, mesh-to-panels),
   anything doing recognition/patterns on imported bodies, and the top entries overall. For each,
   read the README, releases (zip naming, release notes, stated host-version support), CI
   workflows, tests, and the plugin manifest(s) (`plugin.json`: entries, commands, permissions).
   Permanent watch list: `dutchman-cad/dutchman`, `JakeMathews/mesh-solidify`,
   `MisterMakerNL/OpenSourceCAD.nl-Pattern-Finder`, `TomasDJo/solidcraft-woodwork`,
   `tharje/gridfinity-solidcraft`, `TechSquidTV/SolidCraft-Plugins`, `stritti/revmesh`.

## What to compare against revmesh (the learning checklist)

- **Distribution and release hygiene:** a zip per release, release notes that say what changed,
  an open-source licence, README with install + use, issues enabled, a stated host-version support
  window. Compare with `docs/releasing.md` and the release-please setup.
- **Automated compat/quality CI:** does the plugin prove it loads and runs in the newest SolidCraft
  (like `compat.py`), and does it publish the result? revmesh has `cargo xtask plugin-test` and the
  eval gates — does anything publish revmesh's own status the way the index does?
- **Honest host-limit documentation:** concrete numbers in the README (triangle/vertex caps of
  `model.mesh`, the 1 MiB command cap, the fuel ceiling, platform quirks), as mesh-solidify does —
  not just "see the limits skill". Check `docs/` and README for revmesh's equivalents.
- **Exactness and safety semantics:** recognition that proves exactness before replacing (tolerance,
  decimals kept), keeps body/feature names so downstream features survive, one undo step per
  replace, refusal on stale state, "save before you replace" warnings for young features. Compare
  with revmesh's exact-or-nothing rule and mesh fallback (`docs/architecture.md`).
- **Minimal permissions:** what the manifest asks for and why (revmesh's importer needs an input
  folder; nothing ever needs network). Note plugins that ask for more than they need.
- **Companion CLI for beyond-host inputs:** mesh-solidify ships a standalone CLI because the host
  caps plugin input/output sizes. Is there a case where revmesh should offer a native CLI path
  (large meshes)? See `research/large-files.md`.
- **Diagnostics without side effects:** an "Inspect Mesh"-style command that reports holes, loose
  parts, recognition coverage without changing the design. Does revmesh expose its recognition/fidelity
  report the same way?
- **Panels and per-user settings:** docked panels that persist their options across runs.
- **i18n and honesty labels:** German/English UI (revmesh ships both), "beta / provided as is"
  labelling, update checks at start with a bundled latest-version constant (no network in sandbox).

## How to record findings

- Write one dated snapshot per run: `research/plugin-landscape/YYYY-MM-DD.md` — a table of the
  watched plugins (repo, version, stars, downloads, updated, compat/quality status) plus the
  learnings, each mapped to a concrete revmesh location (roadmap item, doc, code) or marked
  "no action". Keep the watch list stable so snapshots are comparable.
- If a finding is actionable, surface it as a roadmap open point via `roadmap-maintenance`
  (EN + DE + README summary) — do not create a separate tracker; `research/plugin-landscape/`
  holds history, the roadmap holds the plan of record.
- Delete nothing from older snapshots; they are the trend line.

## Boundary note

This skill is research and docs only — it never touches the plugin boundary, so the SolidCraft
`docs/plugins.md` conformance gate of the `solidcraft-*` skills does not apply to the audit itself;
any code change that comes out of it goes through that gate.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
