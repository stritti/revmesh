# Spike: Untessellator surface evidence for revmesh

**Decision:** benchmark a native surface-evidence adapter before changing the importer. Do not
replace revmesh's feature synthesis or add a runtime dependency based on this spike.

## Where reuse fits

SolidCraft 0.60.0's **Reconstruct** method uses a
[mirror of Untessellator v0.4.0](https://github.com/tangency-labs/solidcraft/blob/v0.60.0/crates/feature-mesh-fit/src/untessellator/README.md)
at commit `5934bc113e3aa29a8eee5e523dbc34c1843d6c3d`. The fitter groups triangles and estimates
surfaces. [The host then builds a solid](https://github.com/tangency-labs/solidcraft/blob/v0.60.0/crates/doc/src/mesh_reconstruct.rs)
from the fitted boundary. Neither step turns a cylindrical patch into a named hole, relates it to
an edge, or recovers a driving pattern pitch.

- **Existing host command:** [`mesh.convert`](https://github.com/tangency-labs/solidcraft/blob/v0.60.0/docs/book/src/guide/files.md)
  can be called from external SolidCraft automation for a comparison. The revmesh importer does
  not import `commands.run`. Its [`evaluate` interface](../crates/revmesh-plugin/wit/plugin.wit)
  can inspect a staged design with allowed read-only calls; it cannot run the editing command
  `mesh.convert` as a conversion service.
- **Library seam:** [`auto_paint_watched`](https://github.com/romanjumper/untessellator-rs/blob/v0.4.0/crates/untessellator-core/src/paint.rs)
  offers groups with triangle membership, fit types and residuals. Use those as hypotheses for
  [RM-009 / RM-014–016](reverse-engineering-backlog.md), not as accepted features. Keep the existing
  revmesh recognition path and geometric gates authoritative.
- **Build seam:** [Untessellator v0.4.0](https://github.com/romanjumper/untessellator-rs/blob/v0.4.0/crates/untessellator-core/Cargo.toml)
  declares MIT or Apache-2.0 and requires Rust 1.95. The revmesh workspace supports Rust 1.88,
  even though its pinned development compiler is newer. A production dependency would require
  an explicit compatibility decision, notices and checks for single-threaded WASM memory, size,
  fuel and cancellation. The offline spike does not change any of these contracts.

## First measurement

Ran the verified upstream v0.4.0 Linux x86-64 binary, one thread, on revmesh
`2824f6f40fa5189f85b95d0bfc5ce58a7f4e5ed9`. The control is the vendored
[`corner-plate.stl`](../examples/corner-plate.stl). The second case is the Bambu Lab P1P PTFE
tube bracket, by [thrutheframe](https://www.printables.com/model/333616), CC BY 4.0, downloaded
and checksum-checked against the [corpus manifest](../corpus/printables-typical.json).
At this revmesh revision its recorded result is mesh fallback
(combined-stage blocker `reason.combined.curved_surface`; see [corpus results](../corpus/results.json)).

| Model | Requested tolerance | Surface groups | Area classified on-surface by the fitter | Worst sampled fit distance | Offline STEP output |
|---|---:|---|---:|---:|---|
| Corner plate (1,092 triangles) | 0.02 and 0.05 mm | 18 at either setting: 8 planes, 10 cylinders | 100% | < 0.00001 mm | 18 fitted faces, 0 facets at either setting |
| PTFE bracket (11,614 triangles) | 0.02 mm | 66: 22 planes, 24 cylinders, 8 cones, 1 sphere, 9 tori, 2 without an analytic type | 99.08% | 0.01998 mm | 71 fitted faces, 892 facets |
| PTFE bracket (11,614 triangles) | 0.05 mm | 60: 18 planes, 24 cylinders, 10 cones, 1 sphere, 7 tori | 100% | 0.04995 mm | 67 fitted faces, 0 facets |

The three 2.5 mm-radius cylinders of the control have XY centres at approximately
`(10, 10)`, `(32, 10)`, and `(54, 10)` mm. That is evidence for a 22 mm pitch, not a
recovered pattern or an editability test. In the PTFE bracket at 0.05 mm, one fitted cylinder
has radius about 2.10 mm and axis approximately `(-0.9063, 0.4226, 0)`. The looser setting
removed facets in this export while increasing the measured fit deviation. It is not necessarily
the better fit for reconstructing editable features.

The fit metrics describe sampled input-to-surface deviation, not bidirectional deviation to the
rebuilt body. Group count and exported-face count refer to different stages. The STEP exports
were **not** opened or rebuilt in SolidCraft; neither desktop **Convert Mesh**, feature editability,
nor plugin WASM resource use was tested here.

## Reproduce the offline measurement

Use the [upstream v0.4.0 release](https://github.com/romanjumper/untessellator-rs/releases/tag/v0.4.0)
and check the binary archive against the published SHA-256 sums before using it. In this
repository, run `python3 scripts/corpus.py fetch` to populate the external corpora with their
pinned file hashes; the command may download more fixtures than the single bracket used here.
Put the verified `untessellator` binary on PATH, then run from the repository root:

```sh
for tolerance in 0.02 0.05; do
  out="target/untessellator-spike/$tolerance"
  mkdir -p "$out"
  for mesh in examples/corner-plate.stl \
    target/corpus/printables/bambu-lab-p1p-ptfe-tube-bracket.stl; do
    untessellator "$mesh" --threads 1 --no-html --solid --tol "$tolerance" -o "$out" || exit 1
  done
done
```

Record per-group parameters and deviations from the JSON and the face/facet counts from console
output. Keep the external STL and generated JSON, GLB and STEP files out of Git.

## Host follow-up and go/no-go

See the [SolidCraft host check](untessellator-host-check.md) for the measured control and
initial bracket comparison.

1. **Control:** exercise the existing revmesh file-import workflow on the pinned SolidCraft host.
   Set `hole_row_1_pitch` from 22 to 24 mm. Confirm the three 5 mm bores stay on the same row
   and retain their diameter and intended edge reference, with centres at the positions the
   pattern anchor predicts. Include an inert or wrong binding as a negative control so a clean
   rebuild or unchanged volume cannot pass the test. This extends the [RM-024](reverse-engineering-backlog.md)
   checks to this pattern rather than repeating the plain-hole checks.
2. **Candidate:** feed only the fitted bracket regions plus their triangle membership into a
   native, optional experiment beside the current `SurfaceIr` pipeline. Require one recoverable
   feature on the right region and prove an intended edit in the actual host rebuild; reporting
   a cylinder again is not a recognition gain. Check trimmed boundaries, both directions of
   mesh-to-rebuild deviation, and false positives on the control. Preserve the existing fallback
   when a hypothesis fails.
3. **Choose the smallest integration** only if the feature-level test improves and the measured
   budget fits. Prefer a small adapter or selected fitting steps over embedding the whole mesh
   converter. If the fitter needs to stay host-side, propose a bounded read-only analysis API
   returning source-region references, primitive fits, tolerances and residuals, not document
   edits. No such importer API is assumed to exist today.
