---
name: release-cut
description: >-
  Use when a revmesh release is due or asked for: checking whether the open "chore: release x.y.z" PR
  can be merged, preparing the docs for it, following it up after the merge, or when a release has no
  zips, stays a draft, or release-please opens no PR.
license: MIT
---

# Cutting a release

release-please does the versions, changelog, tag and draft release; `docs/releasing.md` explains how.
This skill covers what it does not do. **Merging the release PR publishes an immutable release: only
the maintainer decides that.** Prepare, report, and wait for the go-ahead.

## 1. Check the release PR

- Title `chore: release x.y.z`, branch `release-please--branches--main--components--revmesh`. The version comes
  from there; never choose or guess it.
- `CI ok` green on its latest commit.
- Its changelog lists what was merged. PRs are squash-merged and the PR title becomes the commit, so
  a missing entry means a wrong title. `refactor`, `test`, `ci` and `chore` are hidden on purpose.
- `Cargo.lock` follows the version (the `sync-lockfile` job pushes it).
- `docs/.vitepress/theme/releases.json` has the release's row (same job, checked by CI). If it is stale, run
  `python3 scripts/release-rates.py` on the release branch and commit it there.
- Never edit `CHANGELOG.md`, the manifest or version fields by hand.

## 2. Prepare the docs (own PR, merged before the release PR)

Title it `docs: stamp the roadmap and update compatibility for release x.y.z`.

1. **Roadmap**, EN and DE: every `unreleased` or `unveröffentlicht` mark on merged work becomes `vX.Y.Z`;
   the baseline line at the top too. If older marks were missed, find the first tag that holds the
   work: `git tag --contains <commit> --sort=v:refname | head -1`. See `roadmap-maintenance`.
2. **Compatibility tables** in `docs/guide/install.md` and `docs/de/guide/install.md`: add a
   row for the release. Take each row's values from its own revision, not from the current files:

   ```sh
   REV=origin/main      # for an older row its tag, e.g. v0.13.0
   git show $REV:.github/workflows/ci.yml | grep -m1 'SOLIDCRAFT_VERSION:'
   git show $REV:crates/revmesh-core/src/design/mod.rs | grep 'pub const FORMAT'
   ```

   Check the older rows the same way.
3. **Numbers in the text** (parts converted, refusal groups) match `baseline.json`. The README's introduction names
   the newest release and its count of recognised parts (`docs/.vitepress/theme/releases.json`).

release-please updates its PR after this one is merged; check step 1 again on the new commit.

## 3. After the merge

```sh
gh api repos/stritti/revmesh/releases/latest --jq '.tag_name, .draft, .assets[].name'
```

Expected: the new tag, `false`, and `revmesh-x.y.z.zip`, `revmesh-x.y.z-de.zip`, `SHA256SUMS.txt`.

Then `solidcraft-workshop.json`: `version`, the package `asset` name and
`min_app_version` (the SolidCraft version CI pins at the release tag) move to the release, only once
the zip exists. Compare it at every release; it has been left behind before.

## Problems

| Symptom | Cause and action |
|---|---|
| Release is a draft without zips | `publish-plugin` failed: re-run it, or run the `release-please` workflow with input `tag` |
| Published release without zips | immutable, cannot be repaired: a new release is needed |
| No release PR appears | no `feat`, `fix`, `docs` or `perf` commit since the last release, or `RELEASE_PLEASE_TOKEN` is missing or expired |
| Local `plugin-test` fails on `revmesh.update_available` | the checkout is older than the published release: merge main |

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
