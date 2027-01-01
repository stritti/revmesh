# Compatibility

How revmesh does on real printed parts, measured rather than picked: every part below is
imported the way the plugin imports it, and the tables are generated from that measurement
(see [How this page is made](#how-this-page-is-made)). **Recognised** parts open as an editable
design that SolidCraft rebuilds to match the mesh (checked for every part), **partly** recognised ones are editable with some features cut from the mesh's own
facets ([Partly recognised parts](/guide/recognition#partly-recognised-parts)), and the rest open
as a [solid without parameters](/guide/recognition#solid-fallback) where SolidCraft's own conversion
matches the mesh, or as a plain mesh body. Neither of these counts as recognised.

<Corpus view="summary" />

CAD-like shapes with flat surfaces, extrusions, holes, pockets, slots or rotational profiles
are good candidates, not a guarantee. A combination of unsupported features can still prevent
a full rebuild. The main v0.19.0 refusal groups are curved surfaces and inside cuts, followed
by silhouettes and edge bands; see [Feature search](/guide/feature-search) for the pinned
baseline and next approach, and the [roadmap](/guide/roadmap) for priorities. A recognised
candidate that fails host rebuild is counted as mesh.

## Recognised parts per release {#releases}

The same 108 parts for every release, each rebuilt in the SolidCraft version that release was
tested with. The other tables on this page show the current development state, which can be ahead
of the newest release.

<ReleaseRates view="table" />

Up to v0.10.0 the numbers were measured afterwards, on 2026-12-29, because the set of parts was
smaller then and rebuilds were not checked. From v0.11.0 on they come from the
`corpus/results.json` of each release. v0.2.0 recognised as many parts as v0.1.0, but SolidCraft
could no longer rebuild two of the designs. The parts are also used to develop revmesh, so expect
a lower rate on parts it has never seen.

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
handle, tray, organizer, plug, mount), none already in another set. Originally held out; seven parts were inspected during the 2026-12-20 section probe.
The set now serves regression only. Unbiased evaluation uses a separate sealed set, which is
measured in every CI run and reported only as a total.

<Corpus view="parts" set="printables-holdout" />

## Everyday printed parts {#printables-fresh}

50 more parts chosen the same way on 2027-01-01 from ten other searches (clamp, jig, lid, foot,
rack, pulley, tube, case, battery, dock), to see what stops revmesh on parts it was not developed
with. They are open to inspection and now used for development too. They are not in the table of
recognised parts per release, which keeps its 108 parts.

<Corpus view="parts" set="printables-fresh" />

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
