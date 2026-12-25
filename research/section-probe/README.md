# revmesh section probe (2026-12-20)
Independent exploratory Python measurement, not production code and not a reconstruction tool.
No STL files are redistributed. Download exactly the seven models from the project manifest
(corpus/printables-holdout.json), using the filenames and SHA-256 values in manifest.json.

Requirements: Python 3, numpy, scipy.
Run: python section_probe.py <directory> --xy 256 --slices 128
Low-resolution comparison: --xy 96 --slices 96

For each axis independently, intersect STL triangles with offset sampling planes, rasterize
cross-section interiors using even/odd ray parity, use alternate planes as fit and validation
samples, and partition the fit planes by minimum within-segment Hamming distance to an observed
profile (medoid). Report 1, 2, 4 and 8 consecutive constant-profile regions. IoU is evaluated
on the interleaved validation planes. Selecting the best axis after observing validation scores
makes this exploratory, not an unbiased benchmark. The volume error of the input raster against
the signed tetrahedral mesh volume (which itself assumes coherent orientation) indicates aliasing
or geometry issues. Particularly bad for the thin-walled Gridfinity box. Neither the sampled IoU
nor the sample volume error is the project's geometric acceptance criterion. No analytic curve
fit, CAD model, SolidCraft rebuild, parameter edit, Hausdorff measurement, or conversion-rate gain
is established by this experiment. Default Python memory use is not representative of a bounded
Rust/WASM implementation. This complements rather than replaces the project's existing stack/slab
recognizers: it tests direct cross-sectional discretization without needing a closed residual mesh.

Data: https://github.com/stritti/revmesh/blob/v0.13.0/corpus/printables-holdout.json
Baseline: https://github.com/stritti/revmesh/blob/v0.13.0/baseline.json (SolidCraft 0.72.1)

