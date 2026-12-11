# Compatibility

How revmesh does on real printed parts, measured rather than picked: every part below is
imported the way the plugin imports it, and the tables are generated from that measurement
(see [How this page is made](#how-this-page-is-made)). **Recognised** parts open as an editable
design that SolidCraft rebuilds to match the mesh (checked for every part), **partly** recognised ones are editable with some features cut from the mesh's own
facets ([Partly recognised parts](/guide/recognition#partly-recognised-parts)), and the rest open
as a plain mesh body, unchanged.

<Corpus view="summary" />

What to expect: parts drawn in CAD from flat faces, extrusions, holes, pockets and slots come
over as designs (see [What auto recognises](/guide/recognition)). Rounded or chamfered edges along
a part, which most printed parts have, and freeform shapes such as knurled knobs and hooks stay a
mesh for now; the [roadmap](/guide/roadmap) has rounds and chamfers on some edges next.

The reason in the tables is the one the import reports, which is the first recogniser's (the
plate's). On most refused parts the real obstacle is rounded or chamfered edges: the column
**Curved** gives the share of surface curved both ways, where such edges meet.

## Printables, checked against the source {#printables-checked}

Seven parts from [Printables](https://www.printables.com), under CC0 or CC BY and kept in the
repository as test files. Where the author published the design's source, the tests check
revmesh's parameters against it; the [examples](/guide/examples#real-files-from-printables) show
each with its parameters.

<Corpus view="parts" set="printables-checked" />

## Prusa MK3S printed parts {#prusa-mk3s}

Six CAD-exported printed parts of the Original Prusa i3 MK3S, the set
[mesh2cad](/guide/comparison) benchmarks on. They are GPL 2.0, so they are downloaded from a
pinned commit for the measurement and not part of this repository.

<Corpus view="parts" set="prusa-mk3s" />

## Typical printed parts {#printables-typical}

45 parts chosen without looking at them: for each of nine searches on Printables, the first five
models under CC0 or CC BY, and of each its first STL file. They show how revmesh does on what
people actually print; downloaded for the measurement, not part of this repository. What their
results say about the next recogniser work is in
[research/printables-corpus.md](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md).

<Corpus view="categories" />

<Corpus view="parts" set="printables-typical" />

## Held-out printed parts {#printables-holdout}

50 more parts chosen the same way from ten other searches (holder, hook, stand, cover, box,
handle, tray, organizer, plug, mount), none already in another set. They are not looked at while
a recogniser is tuned: their rate shows whether a change helps printed parts in general or only
the parts it was built on.

<Corpus view="parts" set="printables-holdout" />

## How this page is made

Each set is a manifest in [`corpus/`](https://github.com/stritti/revmesh/tree/main/corpus) with
every part's source, author and licence. `python3 scripts/corpus.py results` downloads the parts
that are not in the repository (each checked against its SHA-256), imports every part, rebuilds every
recognised design in SolidCraft (`solidcraft-cli run`, the release CI tests against) and compares
the rebuild with the mesh, and writes `corpus/results.json`. A design SolidCraft cannot build
counts as a mesh, since the plugin's own check in the app falls back to the mesh body for it; one
that builds off the mesh counts as not recognised. This page is built from that file; the reasons' texts are the plugin's own.
CI checks that file against the current recognisers, so the page changes with the pull request
that changes a result. The parts stay their authors', under the licence named: they are not
covered by revmesh's MIT licence.
