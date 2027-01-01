# Contributing to revmesh

Thank you for helping! revmesh is a young project and every contribution counts: a bug
report, an STL file that imports badly, a ported recogniser, a fix in the docs.

## Ways to help

- **Report an import that goes wrong.** Open a [bug report](../../issues/new?template=bug_report.yml)
  and attach the STL (only files you may share) and what you expected to get.
- **Suggest a feature** with the [feature request](../../issues/new?template=feature_request.yml)
  form.
- **Port a recogniser** from [mesh2cad](https://github.com/emirmrkaljevic/mesh2cad). Please open
  an issue first, so two people don't port the same thing. What is already ported, and where we
  deliberately differ: [research/mesh2cad-parity.md](research/mesh2cad-parity.md).
- **Improve the docs.** Small fixes can go straight into a pull request. The site at
  <https://stritti.github.io/revmesh/> is built from `docs/` with VitePress: `cd docs && npm ci && npm run dev`
  previews it.

## Development setup

```sh
git clone https://github.com/stritti/revmesh
cd revmesh
cargo test              # rustup installs the pinned toolchain and the wasm target on first use
cargo xtask component   # the WebAssembly component
```

For end-to-end tests install SolidCraft and point `SOLIDCRAFT_CLI` at its `solidcraft-cli`:

```sh
SOLIDCRAFT_CLI=/path/to/solidcraft-cli cargo xtask plugin-test
```

### Agent skills

The repository's own [Agent Skills](https://agentskills.io) live in [`.agents/skills/`](.agents/skills/),
with identical copies in `.github/skills/`, `.claude/skills/` and `.vibe/skills/`. Edit `.agents/skills/`
and run `cargo xtask skills --sync`; `cargo test` fails while a copy differs.

| Skill | Use it when |
|---|---|
| [`solidcraft-plugin-scaffold`](.agents/skills/solidcraft-plugin-scaffold/SKILL.md) | creating a plugin crate, manifest or xtask wiring |
| [`solidcraft-wit-worlds`](.agents/skills/solidcraft-wit-worlds/SKILL.md) | choosing a `craft:plugin` world, capability or `plugin-error` variant |
| [`solidcraft-wasm-build`](.agents/skills/solidcraft-wasm-build/SKILL.md) | building, wrapping, packaging or shrinking the component |
| [`solidcraft-wasm-limits`](.agents/skills/solidcraft-wasm-limits/SKILL.md) | working within memory/fuel/deadline limits and streaming large files |
| [`solidcraft-host-calls`](.agents/skills/solidcraft-host-calls/SKILL.md) | calling host interfaces and mapping errors |
| [`solidcraft-importer-workflow`](.agents/skills/solidcraft-importer-workflow/SKILL.md) | implementing an importer slot end to end |
| [`solidcraft-plugin-testing`](.agents/skills/solidcraft-plugin-testing/SKILL.md) | adding unit, golden, eval or plugin-test coverage |
| [`revmesh-recognition-knowhow`](.agents/skills/revmesh-recognition-knowhow/SKILL.md) | adding or changing a recogniser or sketch writer — the portable building blocks from the literature (RANSAC, loop fits, dihedral segmentation, extrusion cylinders, sketch constraints, validity gates), mapped to this repo's code |
| [`roadmap-maintenance`](.agents/skills/roadmap-maintenance/SKILL.md) | keeping the roadmap current — release tags on done items, prioritised open points, EN/DE in sync — on every roadmap-touching change and every release |
| [`github-pr-review-loop`](.agents/skills/github-pr-review-loop/SKILL.md) | running the PR review loop automatically for every new PR: fix review comments, resolve threads, watch merge conflicts and new PRs, keep the pipeline green |
| [`solidcraft-plugin-landscape`](.agents/skills/solidcraft-plugin-landscape/SKILL.md) | re-auditing the SolidCraft plugin ecosystem (tharje.github.io/solidcraft-plugins and the plugins' GitHub repos) for learnings for revmesh — on a cadence and on triggers, snapshots under `research/plugin-landscape/` |
| [`conversion-rate-measurement`](.agents/skills/conversion-rate-measurement/SKILL.md) | proving what a recogniser change does to the conversion rate: base against branch on blind parts, corpus results, baseline, ablation |
| [`recognition-blocker-diagnosis`](.agents/skills/recognition-blocker-diagnosis/SKILL.md) | finding out why parts stay a mesh or a rebuild fails, and which lever is worth building |
| [`corpus-curation`](.agents/skills/corpus-curation/SKILL.md) | adding real STL parts to the corpora: licence, blind selection, sealed sets |
| [`import-performance`](.agents/skills/import-performance/SKILL.md) | measuring or improving import time and memory with unchanged designs |
| [`release-cut`](.agents/skills/release-cut/SKILL.md) | preparing and following up a release: release PR check, roadmap stamps, compatibility tables, assets, and the follow-up PR (Workshop listing, release date) after every release |
| [`solidcraft-version-update`](.agents/skills/solidcraft-version-update/SKILL.md) | moving to a new SolidCraft release: update PR, review of its rewrites, design format |
| [`rust-toolchain-bump`](.agents/skills/rust-toolchain-bump/SKILL.md) | handling a bump of the pinned Rust toolchain (Dependabot `rust-toolchain` PRs): reproduce the new clippy/rustc lints locally, fix them generically in the code, keep CI green |

`.claude/settings.json` registers [obra/superpowers-marketplace](https://github.com/obra/superpowers-marketplace)
as a known plugin marketplace and enables its `superpowers` plugin (`enabledPlugins`), so Claude Code
installs the skills automatically once the project folder is trusted. More plugins from the marketplace
can be installed manually:

```sh
/plugin install <plugin>@superpowers-marketplace
```

## Before you open a pull request

CI runs these gates; run them locally first:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p revmesh-plugin --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
cargo llvm-cov --workspace --fail-under-lines 80   # coverage gate >= 80% lines, whole workspace (llvm-tools-preview + cargo-llvm-cov)
cargo deny check            # cargo install cargo-deny
cargo audit                 # cargo install cargo-audit
zizmor --strict-collection .github/workflows  # if you changed a workflow; pipx install zizmor
cargo xtask plugin-test     # if you have SolidCraft
```

Pull requests that touch `crates/revmesh-core` also run a short fuzzing round (the `Fuzz`
workflow); see [Fuzzing](docs/development.md#fuzzing) to run it locally. GitHub Actions are
pinned to commit SHAs (Dependabot updates them); keep new `uses:` lines pinned the same way.

On every pull request the `PR comments` workflow posts two comments and updates each on every
push, for pull requests from forks too: the coverage report, and how many real printed parts
(the corpora in `corpus/`) open as an editable design, with the change against main and every
part whose result changed. To see the coverage table locally:

```sh
cargo llvm-cov report --workspace --json --summary-only --output-path coverage.json
scripts/coverage-markdown.sh coverage.json
```

### Staying current with SolidCraft

`SOLIDCRAFT_VERSION` in `.github/workflows/ci.yml` is the SolidCraft release the plugin is built and
tested against. The `SolidCraft version` workflow (`.github/workflows/solidcraft-version.yml`) checks
it weekly against the latest release of
[tangency-labs/solidcraft](https://github.com/tangency-labs/solidcraft): pull requests that lag behind
fail that check, and when a newer release exists the workflow opens a dependabot-style update PR
(re-vendored `wit/plugin.wit` plus all version references). Dependabot itself cannot track another
repo's release into a vendored file, which is why this is a workflow.

The update job needs the repo secret `SOLIDCRAFT_UPDATE_TOKEN`: a fine-grained PAT or GitHub App token with
`contents: write`, `pull-requests: write` and `workflows: write`. The `workflows` scope is required because the
update branch changes `.github/workflows/ci.yml` — the default `GITHUB_TOKEN` cannot push that (the `workflows`
scope cannot be granted from a workflow file's `permissions` key), and a non-`GITHUB_TOKEN` identity is needed
so the new PR's CI actually runs. Without the secret the scheduled run fails with an explanatory error.

Guidelines:

- When `SOLIDCRAFT_VERSION` moves (weekly check or update PR), re-read `docs/plugins.md` in
  [tangency-labs/solidcraft](https://github.com/tangency-labs/solidcraft) at the new release tag
  (today: [`v0.79.0`](https://github.com/tangency-labs/solidcraft/blob/v0.79.0/docs/plugins.md))
  and diff [`main`](https://github.com/tangency-labs/solidcraft/blob/main/docs/plugins.md):
  confirm the re-vendored plugin is still compatible (capabilities, worlds, limits, manifest
  fields) and uses every interface feature the new host offers that applies. The same two-part
  check is a standing gate in every `solidcraft-*` skill (see `.agents/skills/`).
- **Keep the plugin crate thin.** Logic belongs in `revmesh-core`, where it can be tested
  natively. The plugin only moves bytes between SolidCraft and the core.
- **Test what you add.** Recognisers get unit tests with small synthetic meshes, and, where it
  matters, a case in `plugin/revmesh/tests` that SolidCraft runs on the real component.
- **Golden files** (`crates/revmesh-core/tests/data/*.json`) are regenerated, never edited by
  hand: see the comment in the failing test.
- **No `unsafe`** outside the generated bindings.
- **Ported code** from mesh2cad names the module it comes from in the file header, e.g.
  `//! Ported from mesh2cad `mesh2cad/features/holes.py` (MIT, see NOTICE).`

## Commit messages and releases

We use [Conventional Commits](https://www.conventionalcommits.org/); the pull request title must
follow them too, because PRs are squash-merged and the title becomes the commit:

```text
feat(recognize): detect through holes in plates
fix(stl): accept binary files whose header starts with "solid"
docs: explain the loss report
```

`feat` and `fix` appear in the changelog. [release-please](https://github.com/googleapis/release-please)
turns them into a release pull request; merging it tags the version, and CI attaches the plugin
zip to the GitHub release. Breaking changes (`feat!:` or a `BREAKING CHANGE:` footer) bump the
minor version while revmesh is below 1.0. Maintainers: the setup is in
[docs/releasing.md](docs/releasing.md).

When a commit implements or changes a roadmap item, reference it in the message — `(roadmap 3.12)`
as in the git history — and update the roadmap in the same pull request: mark the item done (with
its release once the release PR merges) and re-prioritise the open points. How the roadmap is
kept current at every occasion is described in the `roadmap-maintenance` agent skill
(`.agents/skills/roadmap-maintenance/`).

### Release phase

The initial beta series is historical. Releases now use 0.x versions without the beta suffix;
release-please manages versioning and changelogs. See [Releasing](docs/releasing.md) for the
current process.

## Licence of contributions

revmesh is licensed under the MIT License. By submitting a contribution you agree that it is
licensed under the same terms, and that you have the right to submit it. Code ported from
mesh2cad keeps its original copyright notice (see `NOTICE`).

## Code of Conduct

Everyone taking part follows our [Code of Conduct](CODE_OF_CONDUCT.md).

## Reconstruction changes (roadmap 10)

Use the [implementation backlog](research/reverse-engineering-backlog.md) for dependencies and acceptance scenarios. New recognisers must preserve strict-mode baselines, add negative and metamorphic cases, validate actual host rebuilds and parameter edits where applicable, and record resource impact. Do not equate volume agreement with fidelity or unverified host operations with support. Record provenance for ported algorithms and per-model dataset licences. Keep both roadmap languages and README in sync; do not edit release-please files manually.
