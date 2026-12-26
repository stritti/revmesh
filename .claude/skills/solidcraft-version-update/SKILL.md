---
name: solidcraft-version-update
description: >-
  Use when SolidCraft publishes a new release: a "chore: target SolidCraft vX.Y.Z" PR is open or
  missing, the check "vendored interface against latest SolidCraft release" is red on unrelated PRs,
  or the design-format gate fails. Also for reviewing what the automatic update changed.
license: MIT
---

# Moving to a new SolidCraft release

The `SolidCraft version` workflow opens the update PR itself (Mondays 06:00 UTC, or started by hand)
and moves the WIT, version references, `FORMAT`, golden designs and `baseline.json`. The work left is
to start it, review it, and use what the host newly offers. Do not rebuild its steps by hand while it works.

While revmesh lags behind the latest release, **every** open PR fails this check. Update main in its
own PR, then merge main into the others; never mix the update into a feature PR.

## 1. Get the update PR

Look for the branch `dependabot/solidcraft/v<latest>`. If there is none, start the workflow by hand:

```sh
gh api -X POST repos/stritti/revmesh/actions/workflows/solidcraft-version.yml/dispatches -f ref=main
```

| The workflow stops at | Action |
|---|---|
| `SOLIDCRAFT_UPDATE_TOKEN` | the maintainer renews the secret (`CONTRIBUTING.md`, "Staying current with SolidCraft") |
| `design-format --from` | an upgrade step changes what revmesh writes: section 3 |

## 2. Review what it changed

1. **History must stay history.** The workflow replaces the old version number everywhere
   except in `research/`, `solidcraft-workshop.json` and the lines its `history` pattern matches. Look
   for lines about a past state that it missed, restore them and extend the pattern:

   ```sh
   git diff origin/main...HEAD -- '*.md' '*.rs' ':!.agents' ':!.claude' ':!.github' ':!.vibe' | grep '^-.*[0-9]\.[0-9]'
   ```

   Typical: the compatibility rows of released versions (`README.md`, `docs/guide/install.md`, German
   page), "The bump from A to B (SolidCraft …)" in `docs/design-format.md`, "verified in" notes, and
   dated files in `research/`. A released version's row is what its tag says:
   `git show v<x.y.z>:.github/workflows/ci.yml | grep SOLIDCRAFT_VERSION`.
2. **Interface.** `git diff origin/main...HEAD -- crates/revmesh-plugin/wit/plugin.wit`, and compare SolidCraft's
   `docs/plugins.md` at the old and new tag: still compatible? Is there something revmesh can use?
3. **Recognition rate.** A new host can rebuild designs the old one refused, or the reverse. Look at
   the `recognition rate` job; if results changed, update them with `conversion-rate-measurement` and
   name the parts in the PR.
4. `plugin-test` and `cargo xtask check` are green.

To read SolidCraft's sources, clone `https://github.com/tangency-labs/solidcraft` at the tag.

## 3. The design format changed

Follow "Upgrading the format" in `docs/design-format.md`: read the change files of **each** new format,
above all those with `pub fn step`, then prove the bump:

```sh
SOLIDCRAFT_CLI=… cargo xtask design-format --from solidcraft/<old>
```

A difference means revmesh has to write what the step writes. Relabelling a design to get past the
gate is not an option. Add a sentence on the bump to `docs/design-format.md` and its German page, and
leave the earlier sentences alone.

## 4. Use what is new

Put new host features that could raise the rate or the editability on the roadmap
(`roadmap-maintenance`) as an open point with the experiment that would show it. Do not build them in
the update PR.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
