# Development

## What an import produces

```sh
cargo run -q -p revmesh-core --example params -- part.stl                      # parameters and report
cargo run -q -p revmesh-core --example params -- part.stl --design part.json   # and the design
```

`part.json` opens in SolidCraft (File › Open) and can be measured headless with
`solidcraft-cli eval part.json`; `solidcraft-cli eval script.json --in part.json` measures it
after a script of `parameters.change` commands, which is how a new feature type is checked to
rebuild when its parameters change. `solidcraft-cli run --in part.json --out rebuilt.stl` exports
the rebuilt part.

`cargo xtask check` does all of that for every fixture in `plugin/revmesh/tests` and compares the
rebuilt part with the source mesh: `solidcraft-cli eval` for feature errors and volume, the
re-export for the surface deviation (Hausdorff, `check.rs`), gated as mesh2cad gates its scripts.
Each driving parameter is also bumped by 1 (mm/deg) and rebuilt: the rebuild must report no feature
error (checked in the eval reply itself, not only via the exit code) — a dependent dimension that
broke under the edit fails here (roadmap 10.2, RM-024); the relationships themselves are pinned by
the native expression tests
(see `docs/architecture.md`, testing level 3).

## Texts and translations

Every text the user sees (the import dialog's option titles and descriptions in `plugin.json`,
the progress messages, the loss report and the STL error messages) is a message in the catalogs
`crates/revmesh-core/locales/<locale>.json`: flat JSON of message id → text, with `{name}`
placeholders, read through `revmesh_core::Locale` (`text`, `format`, `decimal`). English (`en`)
is the default and the fallback; German (`de`) is the second locale.

SolidCraft shows a plugin's manifest texts as the package has them and does not tell the plugin
the app's language, so the language is fixed per package: `cargo xtask dist` builds one zip per
locale, localizing each package's `plugin.json` with `revmesh_core::i18n::localize_manifest` (ids
`manifest.<id>.description` — falling back to `manifest.description` — and
`manifest.<entry>.<option>.title|description`) and building the component with
`REVMESH_LOCALE=<locale>`. The importer source `plugin/revmesh/plugin.json` stays in English.
Option values such as `mm` and `inch` are never translated, as the plugin parses them.

Since revmesh 0.10.0, only the importer is packaged. The retired command's
[archived manifest](https://github.com/stritti/revmesh/blob/main/plugin/revmesh-convert/legacy-manifest.json)
still supplies the workspace code and localization tests, but its filename keeps plugin
catalogues from discovering it as an installable package. Older release archives are unchanged.
For meshes already in a design, use SolidCraft's native Convert Mesh instead.

To add a text, add its id to `en.json` and every other catalog; the tests fail on a message that
is missing in a locale or whose placeholders differ from English. To add a locale, add its
catalog and a `Locale` variant. The reasons the recognisers give for keeping a mesh (the part
after the colon in "No parametric features were recognised: …") are catalog messages too:
recognisers return a `revmesh_core::reason::Reason` (`Reason::new("reason.…")`, placeholders with
`.with(name, value)`), never a bare string, and a test fails on an id that is not in `en.json`.
Report lines are built with `LossItem::new(LossKind::…, …)`, which ties each `revmesh.<kind>` code
to its `report.<kind>.title`/`.message` texts.

## Comparing with mesh2cad

mesh2cad is one of the references listed under
[Research and literature](/guide/comparison#research-and-literature); revmesh uses it as a
comparison reference, so every recogniser is compared with mesh2cad's output on the same STL
files. Install mesh2cad with CadQuery once, for example in
its own virtual environment:

```sh
uv venv ~/.venvs/mesh2cad && VIRTUAL_ENV=~/.venvs/mesh2cad uv pip install "mesh2cad[cadquery]"
export MESH2CAD=~/.venvs/mesh2cad/bin/mesh2cad
```

Then

```sh
scripts/compare-mesh2cad.sh plugin/revmesh/tests/*.stl
```

prints a Markdown table per file: every parameter name either tool writes, mesh2cad's value
(from the CadQuery script it writes) and revmesh's, with `≠` where they differ by more than
0.001. Below each table are mesh2cad's verdict (the script and its deviation from the mesh, or
why it refused) and revmesh's import summary. A pull request that adds or changes a
recogniser includes this table for its test files. The map of mesh2cad's modules to ours, and the
deliberate deviations, is in
[research/mesh2cad-parity.md](https://github.com/stritti/revmesh/blob/main/research/mesh2cad-parity.md).

Differences that are expected, and why:

- **Numbering.** The two tools may number holes in a different order; compare the sets.
- **L-brackets.** mesh2cad writes an L with every corner rounded alike as `base_x`, `base_y`,
  `leg_x`, `leg_y`, `fillet_r` and `base_hole_N_*` / `leg_hole_N_*`; revmesh writes it as
  any other outline (`extrude_len`, `outline_fillet_r`, `hole_N_*`).
- **The outline itself.** mesh2cad's `outline` is a list of points; SolidCraft has no list
  parameters, so revmesh's outline lives in its sketch, where each side can be dimensioned.

## Fixtures

Mesh fixtures (STL, OBJ, PLY) are generated, never edited by hand: `crates/revmesh-core/examples/plate_stl.rs`
writes them from a spec (`synth` tessellates the way CAD exporters do), and prints the volume
SolidCraft should measure after rebuilding. Each fixture in `plugin/revmesh/tests` has a
`.json` case that `cargo xtask plugin-test` runs in SolidCraft. The OBJ/PLY fixtures are the
STL block written in each format (`block-obj`/`block-ply`/`block-ply-bin`).

The retired command's cases remain under `plugin/revmesh-convert/tests` for reference;
`cargo xtask plugin-test` does not run them:
`mesh-block.json`/`mesh-tetra.json` are designs holding a mesh-imported body (regenerate with
`cargo run -q -p revmesh-core --example mesh_body_design`), and `convert-block.json`/
`convert-tetra.json` run the `convert` entry on the selected body and check the reply's loss
report and the resulting model (one parametric body of 14,400 mm³ for the block; the tetrahedron
stays a mesh with `revmesh.unrecognized`).

The intentionally broken fixtures (`broken.stl`, `empty.stl`, `nan.stl`, `truncated.stl`,
`ascii-bad.stl`, `obj-bad.obj`, `ply-bad.ply`) come from the same example's raw modes, listed in
its header. Their `.json`
cases expect an error — `{"error": "invalid_input", "message": "…"}` with a fragment of the
localised reason, as `broken.json` shows.

Real STL files from Printables, under CC0 or CC BY and used unchanged, are in
`plugin/revmesh/tests/printables/`; `crates/revmesh-core/tests/printables.rs` checks them against
the authors' published sources where there are any, and the `printables-*.json` cases import each
in SolidCraft. For any mesh file, `cargo run -q -p revmesh-core --example params -- part.obj` ends
with the feature count and the volume a plugin test case expects.

They are one of five corpora of real printed parts (roadmap 8.3), each a manifest in `corpus/`
with every part's source, author and licence: `printables-checked` (those seven, vendored),
`prusa-mk3s` (six CAD-exported Original Prusa i3 MK3S parts, mesh2cad's `benchmarks/real_parts.py`
set, GPL-2.0) and `printables-typical` (45 typical printed parts chosen by search, CC0 or CC BY;
how and what their rate says: `research/printables-corpus.md`), plus `printables-holdout` (50 more
parts picked blind by `scripts/pick-printables.py` from ten other searches; seven were inspected
in the [section experiment](/guide/feature-search). Retain this set for regression and create a
fresh sealed holdout for unbiased evaluation) and `printables-fresh` (50 picked the same way on
2027-01-01 from ten new searches, open to inspection). The last four are downloaded, not
committed: `python3 scripts/corpus.py fetch` puts them under `target/corpus/` (each checked by
SHA-256). The fresh sealed holdout is `corpus/sealed-holdout.json` (roadmap 12.4, RM-048): 24
parts picked blind from six new searches, downloaded the same way and never looked at —
`python3 scripts/corpus.py sealed` measures it and reports only the aggregate (outcome classes,
refusal reasons, surface shares); the CI corpus job runs it on every pull request, and no
per-part result is ever written or committed, so the set stays blind. `python3 scripts/corpus.py results` imports every part, rebuilds each recognised design
with `solidcraft-cli run` (set `SOLIDCRAFT_CLI`, as for `cargo xtask check`) and rewrites
`corpus/results.json`, which the docs' [compatibility](/guide/compatibility) page is built from;
when a change alters a part's result, run it and commit the file. A part counts as recognised only
when SolidCraft rebuilds its design within `cargo xtask check`'s gate (`rebuild: "ok"`): one the app
cannot build, or that the plugin's self-check finds not to be the part (`"failed"`), is the mesh body the plugin
falls back to once no later reader's design passes either; one the self-check takes but that lies off
the mesh (`"deviates"`) is only an approximation. What a part counts as is the outcome contract
`revmesh.outcome/2` (`revmesh_core::outcome`, roadmap 12.4): `full`, `partial`, `approximate`,
`solid` (kept as a mesh, but SolidCraft's conversion gives a checked solid without parameters,
`solid_faces`), `mesh` or `unchecked` — a result whose verification did not run counts as `unchecked`, never as
success or failure. The `printables` test checks the
vendored set against it and CI's `recognition rate` job the downloaded ones; on a pull request that
job also leaves a comment with how many parts are recognised and the change against main
(`python3 scripts/corpus.py comment base.json head.json`). It also prints each
set per file and per refusal reason:
`cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/prusa`.
Next to the rate, `corpus/results.json` and the comment carry each part's parametric surface share
(roadmap 11.10): the share of its surface the written design reproduces, counted only where the
rebuild passes the gate, per set as the mean of the parts and area-weighted.

`exact_deviation` in the same file says how far a rebuild of solids alone lies from its source, in mm,
measured in SolidCraft on the solids' exact faces (RM-059): `max` and `rms` from the source's vertices
to the faces, and `back` from the faces to the source. Only `back` shows a face the rebuild has and
the source lacks, such as a shallow pocket within one flat face. It also holds the source's own
facets, which cut across every curve, so a small `back` beside a `max` of 0 is usual on round parts.
None of this is a gate. To see where a part is off, put its file in a folder and run

```sh
cargo run -q --release -p revmesh-core --example recognition_rate -- --rebuild --measure --json <folder>
```

For a design of one solid, `places` lists up to ten places where the two differ by more than 0.05 mm,
worst first, each with its `distance`, a point `at` it and the `material` side: `source` where the
rebuild lacks material, `rebuild` where it has too much.

`warnings` names the features of the written design SolidCraft builds with a warning, such as a sketch
whose constraints conflict. Such a part can still be within the gate, but a dimension change may not
arrive. What SolidCraft says about each feature goes to stderr. It is no gate either.

To judge a mechanism,
`python3 scripts/ablation.py --out research/ablation/<date>.json` runs every corpus set and blind
SolidCraft-built parts (`scripts/blind-parts.py`, one fresh seed per experiment, recorded and
reused for every configuration) with everything on and with each mechanism switched off alone
(`recognition_rate --off <mechanism>`, `revmesh_core::ablation`; measurement only, the plugin has no
such switch), and reports rate, stage, surface share, fidelity, parameter edits, time and peak heap.
`cargo run -q --release -p revmesh-core --example piece_dispatch -- target/corpus/printables`
offers the removal pieces `cuts.inside` leaves to every existing reader (roadmap 11.9, step 1).
`python3 scripts/surface-classes.py part.stl` shows what kind of surface a part is made of.
Measure any STL file directly with
`python3 scripts/measure-stl.py part.stl` (triangles, volume, surface, bounding box; `--json` for
scripts, `--gate 0.01 a.stl b.stl` to compare two volumes, the import's own gate).

The example parts in `examples/` (shown in the docs' [examples](/guide/examples) gallery) are
generated the same way, by `crates/revmesh-core/examples/examples_stl.rs`;
`crates/revmesh-core/tests/examples.rs` checks that each imports as the gallery describes. The
gallery's pictures in `docs/public/examples/` come from `scripts/render-stl.py` (numpy and
Pillow): regenerate both after changing an example or a fixture it shows:

```sh
cargo run -q -p revmesh-core --example examples_stl -- examples
python3 scripts/render-stl.py --out docs/public/examples examples/*.stl \
  plugin/revmesh/tests/{stepped-holes,blind-holes,hole-rims,slots,boss-fillet,boss-draft-chamfer,pockets,cutouts,combined,combined-3,combined-windows,combined-cuts}.stl
```

## Large meshes: time and memory

`large_mesh_bench` measures each import stage the way the plugin runs it — the file parsed in
1 MiB chunks, the owned import (simplification, recognition, noise profile) and the design
serialised into a sink — with the time and the peak heap per stage (a counting allocator, so the
number is what the 128 MiB budget sees). `--synth` adds generated meshes up to a million
triangles (spheres nothing is recognised on, boxes with dense rounds, a plate with finely faceted
holes):

```sh
cargo run -q --release -p revmesh-core --example large_mesh_bench -- --synth target/corpus/printables/*.stl
```

`ONLY=<part of a name>` picks synthetic meshes, `STAGES=1` splits recognition from the partial
recogniser, `WRITE_STL=<dir>` keeps the generated files (to import them with `solidcraft-cli
plugin test` in the real sandbox) and `DUMP=<dir>` writes each design and report: a speed or
memory change must leave every dumped file the same (`diff -r` before against after).

## Fuzzing

The readers for STL, OBJ and PLY take untrusted bytes, so they are fuzzed with
[cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) (libFuzzer). `fuzz/` is a crate
outside the main workspace, because cargo-fuzz needs a nightly toolchain. Targets:

- `stl`, `obj`, `ply`: the reader on arbitrary bytes. It must not panic, and reading in memory and
  reading in chunks (the chunk size comes from the first input byte) must agree.
- `import`: the whole import (parse, checks, recognition, design) on arbitrary binary STL. It may
  return an error but must not panic.

```sh
rustup toolchain install nightly --profile minimal && cargo +nightly install cargo-fuzz --locked
scripts/fuzz-seed.sh stl                     # seed fuzz/corpus/stl with the fixtures
cd fuzz && cargo +nightly fuzz run --sanitizer none stl -- -max_total_time=60 -max_len=16384
```

A crash leaves its input in `fuzz/artifacts/<target>/`. Turn it into a unit test next to the
reader before you fix it. The `Fuzz` workflow runs each target for 60 s on pull requests that
touch the core and for 30 min every night. `crates/revmesh-core/tests/parsers_proptest.rs` checks
the same properties with every `cargo test` (proptest).

## Planned regression gates (roadmap 10.1)

Extend existing xtask and corpus checks, not replace them: deterministic area-weighted two-way surface sampling (RMS, P95/P99, maximum sampled distance, coverage), topology and valid host rebuild, volume only for closed bodies, and parameter-edit tests with expected geometric relationships. Record peak WASM memory, duration and fuel where the host exposes it; missing measurements are unknown. Add rotation, translation, scale/unit, triangle ordering and tessellation metamorphic cases, negative fixtures with equal volume but wrong geometry, and cancellation/rollback tests for convert. Keep small PR fixtures and larger licensed, pinned nightly corpora. Compare synthetic noisy input against both noisy and clean references. See [backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md).
