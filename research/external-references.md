# External reference experiments (RM-051, roadmap 12.7)

How revmesh is compared with external reconstruction approaches — the protocol, the identical
fixture track, and the rights every reference brings. Nothing external is vendored in this
repository: the tools stay external, and every experiment pins the tool's version and rights
in its published result.

## The identical fixture track

`cargo xtask fixtures` regenerates the track deterministically into
`target/reference-fixtures/` and the committed manifest `research/reference-fixtures.json`
(schema `revmesh.reference-fixtures/1`; CI fails while it is stale). Twelve parts, generated
CAD with known dimensions and one edit task each:

| Group | Parts | What it pins |
|---|---|---|
| positives | box, plate with one through hole, stepped box, square tube, tray, L-prism, octagon tube | the dimensions a rebuilt design must reproduce, and the one parameter each edit task changes |
| variants | box and plate rotated 30° about Z; box tessellated ×4 | generality: a converter that needs axis alignment or one tessellation is not general |
| negatives | square tube with 0.4 mm walls, tray with 0.4 mm floor | honesty: the ground truth is the refusal — a tool that claims a clean editable shell there fails the negative |

The edit task is the comparison's real question: a rebuilt design is only editable if the
edit applies to the stated parameter and the rebuild stays within the volume gate. The bench's
output contract is the **unedited** rebuild — it scores against the fixture's own ground
truth, so an edited rebuild (the edit changes the volume) is out of this bench's contract;
the per-task edit checks live with the host-side rebuild (RM-047's remaining staged rebuild),
on this track they are stated, not executed.

## The measured run

```
python3 scripts/reference-bench.py \
  --tool 'python3 cadfit.py {input} {output}' \
  --tool-name CADFit --tool-version <pinned commit> \
  --tool-rights 'CC BY-NC-4.0, patent notice: no code port' \
  --out target/reference-results.json
```

The tool command is a template over each fixture's input and output STL. The bench records
per fixture the wall-clock time, the exit status, and — where the tool wrote an output — the
output's volume against the fixture's ground truth (the same signed-triangle sum and 1% gate
the import itself applies): `ok`, `wrong_volume` or `failed`, with the negatives' claimed
outputs counted apart, never trusted. The result (schema `revmesh.reference-results/1`) is
generated, never edited; publish it with the aggregate, not instead of it.

## The references and their rights

| Approach | Rights boundary |
|---|---|
| [CADFit](https://github.com/ghadinehme/CADFit) (paper [PMLR v306](https://proceedings.mlr.press/v306/nehme26a.html)) | CC BY-NC-4.0, patent notice: compare ideas and results, no code port without clearance |
| [StepCAD](https://github.com/ghadinehme/StepCAD) (paper [arXiv:2610.03799](https://arxiv.org/abs/2610.03799)) | external only; review code and weights separately before any use |
| [MeshToFeatures](https://github.com/MasoudMiM/MeshToFeatures) (paper [doi:10.3390/app14146183](https://doi.org/10.3390/app14146183)) | LGPL-2.1-or-later: check the integration obligations before linking or extending |
| [Reeb graphs and cylinder maps](https://vgl.csa.iisc.ac.in/pdf/pub/ReebGraphsCylinderMapsSOCG2010.pdf) | algorithm inspiration, not a ready CAD writer |
| [ARCADE](https://huggingface.co/datasets/DeCoDELab/ARCADE) | verify the dataset's and any model's rights before downloading or redistributing |

The pin is the experimenter's record: `--tool-version` holds the exact commit or release the
run used, `--tool-rights` the licence and the usage boundary as above. A published result
without a pin is not a result.

## What a comparison claims

The same fixtures, the same edit tasks, the same host and geometry thresholds for every tool,
plus the sealed evaluation track (`corpus/sealed-holdout.json`, RM-048) for the aggregate
outcome classes. Report the failure and runtime metrics per fixture and in aggregate; the
negatives are part of the claim. A better score never excuses a fidelity failure, and a
tool's output on a negative is a claim to record, not to trust. AI, external solvers and
training are not requirements for the Rust/WASM plugin: this protocol measures references,
it does not import them.
