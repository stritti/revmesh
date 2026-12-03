# Plugin landscape snapshot — 2026-12-03, implementation deep dive

Second run of the `solidcraft-plugin-landscape` skill, this time on the plugins' source (cloned
from GitHub on 2026-12-03): `dutchman-cad/dutchman`, `JakeMathews/mesh-solidify`,
`MisterMakerNL/OpenSourceCAD.nl-Pattern-Finder` (OPRP), `tharje/gridfinity-solidcraft`.
Companion to [2026-12-03.md](2026-12-03.md) (ecosystem level).

## What the implementations look like

| Plugin | Layout | Tests | Build/packaging |
|---|---|---|---|
| mesh-solidify | workspace: `crates/core` (pure Rust: grid, bvh, contour, decimate, slice, fair, gpu for the CLI), `crates/cli`, thin `crates/plugin` | native `cargo test` on core; plugin built by `scripts/build-plugin.sh` | `opt-level="s"`, lto, strip; `--remap-path-prefix` keeps user paths out of the wasm; wasm-tools component wrap |
| OPRP | one crate `oprp-src` (lib + cdylib), `detect.rs` pure geometry, `placements.rs`, `lib.rs` host calls | `cargo test` native + `.sc`/`.json` fixtures run by `solidcraft-cli plugin test --require-cases` in `build.sh` | same release profile + path remap; zip via PowerShell |
| gridfinity | `plugin/src/` (lib, geometry, plate, drawer, panel, icons) | `package/*/tests/*.json` fixtures for `plugin test` | — |
| dutchman | big workspace (per-format crates, gui, launcher, web, telemetry) + `dutchman-plugin`; ~20 CI workflows incl. corpus sweeps and fixture scoring | fixture-score / corpus-sweep CI | — |

## Learnings for revmesh

| Learning | Source | revmesh status | Action |
|---|---|---|---|
| Thin plugin crate + pure core, host interaction behind a small trait (`Monitor`: `progress`/`cancelled`) so the core is natively testable | mesh-solidify | same shape (logic in `revmesh-core`, plugin moves bytes) | none |
| Release profile `opt-level="s"`, `lto`, `strip`, `codegen-units=1`; `plugin test --require-cases` | OPRP, mesh-solidify | already identical (`Cargo.toml` profile, `cargo xtask plugin-test` uses `--require-cases`) | none |
| `--remap-path-prefix` on the wasm build so build-machine paths (user names, folders) never land in the shipped component (panic locations) | OPRP `build.sh`, mesh-solidify | **gap**: not set in `cargo xtask component` | added in a follow-up PR |
| Explicit output-budget constant (`MAX_ARGS` ≈ 1 MiB) with an auto-simplify-until-it-fits loop, documented in the crate docs | mesh-solidify plugin | covered by the 1 MiB streaming + `MAX_DESIGN_BYTES` estimate (`research/large-files.md`) | none |
| Recognition signal = host-reported mass properties (`inspect.measure`: volume, area, face/edge/vertex counts, bbox, centre of mass), detector pure and host-call-free → unit-testable natively; candidates then **proved** by building them and requiring exact boolean overlap with the replaced bodies | OPRP `detect.rs`/`lib.rs` | revmesh recognises from the mesh directly and proves with volume-within-1 % + surface deviation (`cargo xtask check`) | idea for roadmap 10.3 host-capability probes — no direct PR |
| Quantise lengths/angles to 9 decimals when writing parameters, so float noise (`20.000000000000014`) becomes `20` | OPRP `lib.rs` | revmesh rounds via its parameter writer; worth an explicit regression test if not covered | none (covered by golden files) |
| Trial → overlap-check → delete → build as the replace protocol; one replace = one undo step; stale state refused | OPRP | same semantics in `revmesh-convert` (in-place replace, one undo, volume gate) | none |
| Fixture style `.sc` design + `.json` expected reply per command, `--require-cases` so no command ships untested | OPRP, gridfinity | revmesh has STL fixtures + golden JSON under `plugin/*/tests`, same runner | none |
| Companion CLI for inputs beyond host caps | mesh-solidify | researched and declined (`research/large-files.md`) | none |

Conclusion: revmesh's implementation practices already match the best of the ecosystem; the only
concrete gap found is path remapping in the release build. The mass-properties pre-filter and
exact-boolean proof are recorded as input for roadmap 10.3 (host capability probes), which stays
the plan of record.
