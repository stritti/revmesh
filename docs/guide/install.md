# Install

revmesh ships as one package, **`revmesh`**, the importer: it opens an STL, OBJ or PLY file as an
editable design. Mesh bodies that are already in the open design are converted by SolidCraft's
native functionality; the former `revmesh-convert` command package is no longer published.

## From the SolidCraft Workshop

1. Open [revmesh in the SolidCraft Workshop](https://workshop.solidcraft.io/plugin/stritti/revmesh).
2. Click **Open in SolidCraft**. SolidCraft shows the author, the tier and the permissions and asks
   before it installs anything.

The Workshop offers the package with English plugin texts. For German texts, install the
`-de.zip` from a file. revmesh is in the tier *Unverified*: the Workshop has checked the package
by machine, but nobody there has reviewed it. A new release can appear in the Workshop later than
on GitHub.

## From a file

1. Download `revmesh-<version>.zip` from the
   [releases](https://github.com/stritti/revmesh/releases) (`-de.zip` variants have German plugin
   texts; the English and German zip are the same plugin with the same id).
2. In SolidCraft, open **Preferences › Plugins › Install plugin…** (also *File › Plugins…*) and
   pick the zip.

revmesh is also listed in the community [SolidCraft plugin list](https://tharje.github.io/solidcraft-plugins/),
which offers the latest zip as a download button.

## From a script

With `solidcraft-cli`, review the package first and install it with the approval hash
it prints — SolidCraft runs plugin code only for the exact package reviewed:

```sh
solidcraft-cli exec plugin.check '{"path": "revmesh-<version>.zip"}'  # prints "approval": "…"
solidcraft-cli exec plugin.install '{"path": "revmesh-<version>.zip", "approval": "…", "approve": {}}'
```

[examples/cli/](https://github.com/stritti/revmesh/tree/main/examples/cli) shows the whole flow
headless (check → install → `file.import` → export), and
[scripts/example-cli.sh](https://github.com/stritti/revmesh/tree/main/scripts/example-cli.sh) runs
it in one command (CI job `example-cli`). Or unpack the zip into the per-user plugins folder:
`~/.local/share/solidcraft/plugins/` (Linux), `%LOCALAPPDATA%\SolidCraft\plugins\` (Windows),
`~/Library/Application Support/SolidCraft/plugins/` (macOS).

## Which SolidCraft version

| revmesh | SolidCraft target and CI CLI | Design format |
|---|---|---|
| 0.20.0 | 0.80.0 | `solidcraft/110` |
| 0.19.1 | 0.79.0 | `solidcraft/109` |
| 0.19.0 | 0.79.0 | `solidcraft/109` |
| 0.18.1 | 0.79.0 | `solidcraft/109` |
| 0.18.0 | 0.78.0 | `solidcraft/108` |
| 0.17.1 | 0.77.0 | `solidcraft/107` |
| 0.17.0 | 0.77.0 | `solidcraft/107` |
| 0.16.0 | 0.77.0 | `solidcraft/107` |
| 0.15.0 | 0.75.0 | `solidcraft/104` |
| 0.14.0 | 0.74.0 | `solidcraft/103` |
| 0.13.0 | 0.68.0 | `solidcraft/96` |
| 0.12.0 | 0.67.1 | `solidcraft/95` |

The plugin interface comes from the listed SolidCraft target for each release. Plugin support
is experimental: a different SolidCraft version may refuse the package or need a different
revmesh version.

To build the plugin yourself, see [Development](/development) and the
[README](https://github.com/stritti/revmesh#build-from-source).

Next: [use it](/guide/use).
