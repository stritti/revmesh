# revmesh

[![CI](https://github.com/stritti/revmesh/actions/workflows/ci.yml/badge.svg)](https://github.com/stritti/revmesh/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/stritti/revmesh/branch/main/graph/badge.svg)](https://codecov.io/gh/stritti/revmesh)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-stritti.github.io%2Frevmesh-3e7bd6.svg)](https://stritti.github.io/revmesh/)
[![SolidCraft Workshop](https://img.shields.io/badge/SolidCraft-Workshop-3e7bd6)](https://workshop.solidcraft.io/plugin/stritti/revmesh)
[![Listed on solidcraft-plugins](https://img.shields.io/badge/listed_on-solidcraft--plugins-3e7bd6)](https://tharje.github.io/solidcraft-plugins/)

**Adapt an existing part instead of redrawing it.** revmesh is a plugin that imports STL, OBJ and
PLY files into [SolidCraft](https://github.com/tangency-labs/solidcraft). When it recognises a part,
it rebuilds it as an editable design with sketches, features and named dimensions.

![A NEMA 17 motor plate: STL mesh in, parametric sketch, extrude and holes out](docs/public/examples/nema17-motor-plate.png)

For example, the [corner plate](https://stritti.github.io/revmesh/guide/examples#corner-plate) arrives
with its three holes as a pattern. Change the parameter `hole_row_1_pitch` from 22 mm to another
value, and SolidCraft moves the holes.

**revmesh does not recognise every part.** v0.19.1 rebuilds 47 of the 108 real printed parts we
measure every release with ([all results](https://stritti.github.io/revmesh/guide/compatibility)).
Parts with flat faces, holes and pockets do best; freely curved shapes usually fail. The project is
in early development.

[Documentation](https://stritti.github.io/revmesh/) ·
[Deutsche Dokumentation](https://stritti.github.io/revmesh/de/) ·
[Examples](https://stritti.github.io/revmesh/guide/examples) ·
[Changelog](CHANGELOG.md)

## Install

Open [revmesh in the SolidCraft Workshop](https://workshop.solidcraft.io/plugin/stritti/revmesh) and click
**Open in SolidCraft**. SolidCraft shows the plugin and its permissions and asks before it installs
anything.

To install from a file instead, for example for German plugin texts:

1. Download `revmesh-<version>.zip` (English) or `revmesh-<version>-de.zip` (German) from the
   [latest release](https://github.com/stritti/revmesh/releases/latest). Both are the same plugin,
   so take one.
2. In SolidCraft, open **Preferences › Plugins › Install plugin…** and pick the zip.

Each release is built for one SolidCraft version, and other versions may refuse it. The
[install guide](docs/guide/install.md) has the version table and shows how to install from a script.

## Use

1. On the **Insert** ribbon tab, click **stl** in the **revmesh** group. *File › Open* uses
   SolidCraft's own mesh import instead.
2. Choose the units and options, then the mesh file. It opens as a new, unsaved design.
3. Read the **Import report**. It says what was recognised and, if something was not, why.

To try it, import one of the parts in [`examples/`](examples/). The [user guide](docs/guide/use.md)
explains the options.

| The part is | It opens as |
|---|---|
| recognised | a feature history with parameters such as `base_t` or `hole_1_d` |
| recognised except for some features | the same, with those features cut from the mesh's own facets |
| not recognised, but SolidCraft's own conversion matches the mesh | a solid without parameters |
| none of these | a mesh body, as in the file |

A rebuilt part must match the volume of the mesh within 1 %, otherwise it does not count as
recognised.

If you only need a solid from a mesh that is already in your design, use SolidCraft's built-in
[Convert Mesh](docs/guide/use.md#converting-a-mesh-body).

## What it recognises

- **Base shapes:** plates and extrusions along X, Y or Z with straight, arc, round or elliptical
  outlines, intersections of outlines, stacked layers, also with drafts or bevels, and turned parts
- **Holes:** through, blind, counterbored and countersunk, also as rows, grids and bolt circles
- **Cuts and additions:** slots, cut-outs, pockets, steps, bosses and pads
- **Edges:** many rounds and chamfers
- **Several separate bodies** in one file, each on its own
- **Parts lying askew** in the file, turned about any axis

Each of these has conditions. [What the import recognises](docs/guide/recognition.md) lists them with
the features and parameters you get, and what is still missing.

## Limits

| | Up to |
|---|---|
| File size | 256 MiB |
| Recognition | 2 million triangles, or 4 million if merging flat facets brings the mesh below that |

Larger meshes within the file size stay a mesh body. Details:
[Limits inside SolidCraft](docs/architecture.md#limits-inside-solidcraft).

## Development

revmesh is written in Rust and runs in SolidCraft's WebAssembly sandbox, without Python or
OpenCascade.

| Folder | What it holds |
|---|---|
| [`crates/revmesh-core`](crates/revmesh-core) | Mesh parsing, recognition and the SolidCraft design model, tested natively |
| [`crates/revmesh-plugin`](crates/revmesh-plugin) | The WebAssembly component that connects the core to SolidCraft |
| [`plugin/revmesh`](plugin/revmesh) | The plugin manifest and the test cases SolidCraft runs |
| [`xtask`](xtask) | Build, packaging and test commands |

### Build from source

You need Rust; the toolchain in `rust-toolchain.toml` is installed automatically. The last two
commands also need `solidcraft-cli`, which ships with SolidCraft (set `SOLIDCRAFT_CLI` to its path).

```sh
cargo test                # unit tests
cargo xtask dist          # the installable zips in target/dist/
cargo xtask plugin-test   # the plugin tests in SolidCraft
cargo xtask check         # compares every rebuilt test part with its mesh
```

Read on in [Architecture](docs/architecture.md), [Development](docs/development.md),
[Design format](docs/design-format.md) and the [Roadmap](docs/guide/roadmap.md).

## Contributing

Bug reports, STL files that import badly, recognisers and docs are all welcome. Start with
[CONTRIBUTING.md](CONTRIBUTING.md); coding agents start with [AGENTS.md](AGENTS.md). Everyone taking
part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

revmesh is licensed under the [MIT License](LICENSE). Unless you state otherwise, any contribution you
submit is licensed the same way, without additional terms.

Some recognisers and the parameter names come from
[mesh2cad](https://github.com/emirmrkaljevic/mesh2cad) (MIT, see [NOTICE](NOTICE) and
[its licence](LICENSES/mesh2cad-MIT.txt)); [Research and literature](docs/guide/comparison.md#research-and-literature)
lists the other sources. SolidCraft's plugin interface (`crates/revmesh-plugin/wit/plugin.wit`) is © the
SolidCraft authors, Apache-2.0. revmesh is an independent project and not affiliated with SolidCraft or
mesh2cad.
