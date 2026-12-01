# Real STL files from Printables

Parts other people designed and shared on [Printables](https://www.printables.com), used
unchanged (only renamed) as test files: the plugin tests `../printables-*.json` import each in
SolidCraft (`cargo xtask plugin-test`), `crates/revmesh-core/tests/printables.rs` checks the
recognised parameters natively, and the docs'
[examples](https://stritti.github.io/revmesh/guide/examples#real-files-from-printables) show them. They are
not covered by revmesh's MIT licence: each keeps its author's licence (see below). Only files under
CC0 or CC BY are taken, so they may be redistributed here.

They were chosen because they can be checked: where the author published the design's source
(a DXF or an OpenSCAD file), the test expects that source's numbers.

Each file's model, author, licence and original name are in
[`corpus/printables-checked.json`](../../../../corpus/printables-checked.json), and the docs'
[compatibility page](https://stritti.github.io/revmesh/guide/compatibility#printables-checked)
lists them with what revmesh makes of each.

The files are stored as downloaded; never edit them. To add one, take a model under CC0 or
CC BY (not NC, ND or SA), add an entry to `corpus/printables-checked.json` with the original file
name, run `python3 scripts/corpus.py results`, add a test in
`crates/revmesh-core/tests/printables.rs`, and a case `../printables-<name>.json`: its
`features`, `summary` and `volume_mm3` are what
`cargo run -q -p revmesh-core --example params -- <file>` prints on its last lines.
