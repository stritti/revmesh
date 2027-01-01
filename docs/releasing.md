# Releasing

Releases are made by [release-please](https://github.com/googleapis/release-please) from the
Conventional Commit messages on `main`:

1. Every push to `main` updates (or opens) the release pull request `chore: release x.y.z`. It
   bumps the version in `Cargo.toml`, `plugin/revmesh/plugin.json` and `CHANGELOG.md`; a
   second job brings `Cargo.lock` in step. `"always-update": true` in `release-please-config.json`
   does this for commits the changelog hides (`ci`, `chore`) too, so the pull request never lags `main`.
2. Merging that pull request tags `vx.y.z` and creates the GitHub release **as a draft**
   (`"draft": true` with `"force-tag-creation": true` in `release-please-config.json`). This
   repository has immutable releases enabled: a published release can never get assets later
   (`HTTP 422: Cannot upload assets to an immutable release`).
3. The `publish-plugin` job builds the plugin, attaches `revmesh-x.y.z.zip` (English),
   `revmesh-x.y.z-de.zip` (German) and `SHA256SUMS.txt` to the draft and then publishes it
   (`gh release edit --draft=false --latest=true`).

If that fails before the release is published, the release stays a draft and can be finished by
hand — **Actions → release-please → Run workflow** with input `tag` (e.g. `v0.4.1`), or by
re-running the failed `publish-plugin` job; the `release: published` event run is a no-op when
the assets are already attached. A release that is already published and immutable cannot be
backfilled and its tag cannot be reused — that is why `v0.3.0` and `v0.4.0` have no zips; the
Workshop listing must point at a release that has assets (today: `v0.19.1`).

The SolidCraft Workshop listing (`solidcraft-workshop.json` at the root) is published from this
repository. The Workshop lists a new release by itself, but only if the listing on `main` already names
it. So the `sync-lockfile` job moves the listing, the release named above and the roadmap's baseline
line (English and German) in the release pull request, and CI checks them there. If that check fails,
run `python3 scripts/release-listing.py` on the release branch and commit the result.

The home page shows how many corpus parts each release recognises. The `sync-lockfile` job adds the
new row to the release pull request, and CI checks it there. If that check fails, run
`python3 scripts/release-rates.py` on the release branch and commit the result.

## One-time setup: the release token

Pull requests and commits made with a workflow's own `GITHUB_TOKEN` start no other workflows.
With that token the release pull request would never get its CI checks, and with the required
check "CI ok" it could never be merged. release-please therefore uses a token of its own:

1. Create a **fine-grained personal access token** (GitHub › Settings › Developer settings ›
   Personal access tokens › Fine-grained tokens):
   - Repository access: only this repository.
   - Permissions: **Contents** read and write, **Pull requests** read and write.
   - Expiry: as long as you are comfortable with; renew it before it runs out.
2. Add it to the repository as the Actions secret **`RELEASE_PLEASE_TOKEN`** (Settings › Secrets
   and variables › Actions).

Without the secret the release workflow stops with an error that points here.

A GitHub App installation token works as well and is not tied to a person; swap the secret for
one created with `actions/create-github-app-token` if the project grows more maintainers.

## Branch protection

Protect `main` and require the status check **CI ok**, which only passes when every quality
gate in `.github/workflows/ci.yml` passed. Require pull requests and squash merging, so the PR
title (checked by `pr-title.yml`) becomes the commit release-please reads.

## Leaving the beta phase

While `release-please-config.json` sets `"prerelease": true` with `"prerelease-type": "beta"`,
every release is a pre-release (`v0.1.0-beta.N`) and GitHub marks it as one. To go stable, set
`"prerelease": false` and pin the first stable version with `"release-as": "0.1.0"` in the same
change: the next run on `main` then opens `chore: release 0.1.0`, and merging it tags `v0.1.0`
as a normal release. Remove `release-as` again once `v0.1.0` exists — left in the config it
would pin every later release to that version. `Release-As: 0.1.0` as a footer on a single
commit on `main` works too, but does not end the beta phase on its own: while `prerelease` is
true, release-please keeps marking releases as pre-releases.

Note that release-please only opens a release PR when at least one user-facing commit
(`feat`, `fix`, `docs`, ...) landed since the last release — a bare `ci`/`chore` change does
not trigger one, even with `release-as` set. So to cut the stable release, land any small
user-facing change (a docs line, say) after switching `prerelease` off.
