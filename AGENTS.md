# AGENTS.md

Orientation for agents working on revmesh. Keep this file short: point to the details, don't
duplicate them.

## Agent skills

Eighteen [Agent Skills](https://agentskills.io) for professional WebAssembly-in-Rust development of
SolidCraft plugins are mirrored into the four locations skills-compatible agents scan:
`.agents/skills/`, `.github/skills/`, `.claude/skills/`, `.vibe/skills/`. Edit `.agents/skills/`
(the canonical copy) and run `cargo xtask skills --sync` to copy it to the other three; `cargo test`
fails while a mirror differs. Overview table: the
[CONTRIBUTING](CONTRIBUTING.md#agent-skills) "Agent skills" section. The skills cover scaffolding a plugin,
the `craft:plugin` WIT worlds, the wasm build/packaging pipeline, runtime limits and streaming,
host calls and error mapping, the importer workflow, testing, the recognition know-how
extracted from the literature (`revmesh-recognition-knowhow`), keeping the roadmap itself
evaluated and up to date (`roadmap-maintenance`), running the GitHub PR review loop
(`github-pr-review-loop`), re-auditing the SolidCraft plugin landscape
for learnings (`solidcraft-plugin-landscape`), the recurring project work: measuring the
conversion rate (`conversion-rate-measurement`), diagnosing what blocks recognition
(`recognition-blocker-diagnosis`), adding real parts to the corpora (`corpus-curation`), import time
and memory (`import-performance`), releases (`release-cut`) and new SolidCraft versions
(`solidcraft-version-update`), and handling bumps of the pinned Rust
toolchain (`rust-toolchain-bump`).

Every SolidCraft skill opens with the same mandatory conformance gate: before any change that
touches the plugin boundary, check it against SolidCraft's `docs/plugins.md` — [at the pinned tag
`v0.77.0`](https://github.com/tangency-labs/solidcraft/blob/v0.77.0/docs/plugins.md) and [at
`main`](https://github.com/tangency-labs/solidcraft/blob/main/docs/plugins.md) — for compatibility
with the host and for full utilization of the plugin interface.

## Conventions

- Read [CONTRIBUTING.md](CONTRIBUTING.md) first: development setup, the CI gates to run locally
  before a PR, Conventional Commits for commit messages and PR titles, and the contribution
  licence.
- Architecture and rules of thumb (thin plugin crate, mesh fallback, strict recognition and verified partial outcomes, limits): [docs/architecture.md](docs/architecture.md).
- Only the `revmesh` importer (`crates/revmesh-plugin` + `plugin/revmesh`) is built,
  packaged, and host-tested by `cargo xtask`. SolidCraft now converts mesh bodies natively.
  The retired `revmesh-convert` crate remains in the workspace with the shared WIT and its
  archived manifest; do not restore an installable `plugin.json` for it on the default branch.
- Testing levels, fixtures and the mesh2cad comparison: [docs/development.md](docs/development.md).
- The SolidCraft design JSON subset the importer writes: [docs/design-format.md](docs/design-format.md).

- For reconstruction work, use the [prioritized roadmap](docs/guide/roadmap.md) as the single
  execution order and the [feature-search plan](docs/guide/feature-search.md) for experiments
  and separate full, partial and unverified outcomes. No weaker fidelity gates or per-model rules.

## Commands

```sh
cargo test                                                            # core unit tests, native
cargo clippy -p revmesh-plugin -p revmesh-convert -p revmesh-core --target wasm32-unknown-unknown -- -D warnings
cargo xtask component                                                 # build the importer component
cargo xtask dist                                                      # installable zips in target/dist/
cargo xtask plugin-test                                               # end-to-end importer tests in SolidCraft (set SOLIDCRAFT_CLI)
cargo llvm-cov --workspace --fail-under-lines 80                      # coverage gate >= 80% lines, whole workspace (needs llvm-tools-preview + cargo-llvm-cov)
```

## Hard rules

- Keep the plugin crate thin: all logic lives in `revmesh-core` and is tested natively; the
  plugin crate only moves bytes between SolidCraft and the core.
- No `unsafe` outside the generated `wit_bindgen` bindings (workspace lint denies it); no
  panics/`unwrap` in plugin code — panics abort the wasm component.
- Inside SolidCraft's sandbox there is no WASI, no threads, no network, no system randomness:
  stream host I/O in ≤ 1 MiB chunks (`source::read` / `design::write`), report progress, honour
  `control::cancelled()`, stay deterministic (fixed seeds).
- Never hand-edit golden files (`crates/revmesh-core/tests/data/*.json`), STL fixtures
  (`plugin/revmesh/tests/*.stl`) or example parts (`examples/*.stl`); regenerate them with the
  documented commands.
- Coverage gate: at least 80% line coverage across the whole workspace, no source excluded,
  enforced by the CI `coverage` job (`cargo llvm-cov --workspace --fail-under-lines 80`,
  required via `ci-ok`) — new code comes with tests that keep it above the gate.

- For reconstruction changes, use the updated recognition, roadmap, testing, host-call and WASM-limit skills together; follow the [peer-reviewed implementation backlog](research/reverse-engineering-backlog.md) (roadmap 10): baseline first, incremental neutral plans, proven host capabilities, deterministic fidelity and editability checks, safe fallback. Do not treat planned features as shipped.
