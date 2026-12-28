# Recognition-rate improvement strategies (2026-12-28)

Analysis of `stritti/revmesh` (v0.15.0, main `0ed03af`) with prioritised strategies to raise
the parametric recognition rate beyond the current baseline. Grounded in the pinned
`baseline.json` (108 corpus parts, revision `5b75aee`, SolidCraft 0.75.0), the source of
`revmesh-core`, and the published literature already referenced in the project's know-how.

## Current baseline (`baseline.json` at main `5b75aee`, SolidCraft 0.75.0)

| Outcome | Count | Share |
|---|---|---|
| full (parametric) | 25 | 23.1 % |
| solid (recognised, not parametric) | 11 | 10.2 % |
| approximate | 1 | 0.9 % |
| mesh (fallback) | 71 | 65.7 % |

The parametric recognition rate is **~23 %** (25/108 full). The hard "exact-or-nothing" principle
with `tolerance(scale) = max(1e-5 · scale, 1e-3 mm)` (`plate/mod.rs:169`) and the 1 % volume gate
(`check.rs:24`) refuse 66 % of real Printables STLs entirely. The historical v0.13.0 baseline
(21 full + 1 partial + 86 mesh, documented in `docs/guide/roadmap.md`) is a separate revision;
the current `baseline.json` records zero partial outcomes.

## Architecture assessment

**Strengths** (confirmed in source):

- Strict separation: `revmesh-core` in pure Rust for `wasm32-unknown-unknown`, thin plugin wrapper.
- Determinism: fixed-seed SplitMix64 RNG for all RANSAC (`plate/geometry.rs:96`); no system randomness.
- Quality gates: ≥ 80 % coverage, golden tests, `cargo-deny`, `cargo-audit`, `ci-ok` rollup.
- Partial recognition already implemented (`partial.rs`): unknown features are plugged and cut back
  as mesh. The current `baseline.json` records zero partial outcomes (the historical v0.13.0
  baseline had one).
- Surface IR (`surface.rs`): plane + cylinder regions with fixed-seed RANSAC, Huber reweighting
  already present as RM-012 concept (`axis.rs:303`).

**Key blocker**: not code quality but the combination of strict WASM resource limits, the
"exact-or-nothing" principle, and geometric gaps on noisy, coarsely tessellated or complex
compound CAD exports.

## Prioritised strategies

### 1. Robust circle/arc fitting (Quick Win, high WASM compatibility)

**Problem**: `fit_circle` (`round_walls.rs:32`) and `fit_circle2` (`surface.rs:1132`) use purely
algebraic Kåsa fits. On partial arcs (corner rounds, stadium ends, partially occluded
transitions) and noisy data these fail.

**Solution**: two-stage fitting — Pratt/Taubin/Hyper initialisation followed by geometric
Gauss–Newton refinement with Huber-IRLS and MAD scale estimation. Huber/IRLS is already named as
a concept in RM-012 (`axis.rs:303`) but not consistently applied to all partial arcs in
`plate/outline.rs` and `plate/holes.rs`.

**WASM**: very high — small 3×3 matrices, fully deterministic.

### 2. Two-pass tolerance learning (measurable lever)

**Problem**: the rigid tolerance `max(1 µm, 10⁻⁵ · size)` does not scale with the actual export
tessellation. Coarsely exported Printables STLs break into dozens of short line segments.

**Solution**: first pass analyses the mesh's dihedral-angle histogram (normal distribution) and
learns the actual faceting fineness; second pass uses adapted tolerances. Pre-classify clean CAD
exports (few exact dihedral angles) vs. noisy meshes. Reference: `gregfranco/mesh2cad` uses
exactly this two-pass approach successfully.

**Note**: roadmap 9.1 already profiles the dihedral-angle distribution (report-only, v0.9.0) —
the next step is feeding it into the tolerance selection.

### 3. Expand hybrid partial reconstruction

**Problem**: a single unrecognised feature (logo, snap-fit, decorative chamfer) makes the whole
part fall back to mesh.

**Status**: `partial.rs` implements the plug concept, but the current baseline records zero partial
outcomes (0/108). The verified partial result contract (RM-048) is introduced in v0.14.0 but not
yet the standard path.

**Expansion**: parametric base body + recognised features + explicitly reported rest-mesh for
unrecognised regions in the import report — never silent geometry gaps.

### 4. Moment-based hierarchical quadric segmentation

**Problem**: sequential RANSAC fragments residual faces.
**Solution**: moment accumulation in local PCA frame, O(1) merge cost, deterministic without PRNG.
Attractive for single-thread WASM with 10¹¹ fuel budget.

### 5. Coaxial normal-angle splitting + GlobFit relations

Split coaxial cylinder/cone faces (bores with countersinks) by normal-to-axis angle before
fitting. GlobFit: align high-confidence main planes/axes globally first (parallelism,
orthogonality), then optimise fine structures under constraints.

### 6. Extended 2D contour segmentation (ellipses/conic sections)

Oblique cuts on cylinders/cones produce ellipses, not circular arcs. Extend Rosin–West
segmentation (RM-036) with ellipse recognition — matches the already supported `EllipseSpec`.

## Not yet exploited (research 2024–2026)

- **Bounded local SDF gradient refinement**: as a final step on an almost-fitting `ModelPlan`,
  pure Rust, to pull borderline cases under the 1 % volume / Hausdorff threshold.
- **MDL scoring**: mathematical criterion when multiple `ModelPlan` hypotheses fit geometrically.
- **Optional external AI sidecar**: typed `ModelPlan` proposals for parts where the deterministic
  WASM pipeline breaks. `revmesh-core` stays the deterministic verifier.

## Recommended next steps

1. **Robustify existing algorithms first**: Pratt/Taubin/Hyper + Huber-IRLS on partial arcs,
   two-pass tolerance learning for real Printables STLs, coaxial normal-angle splitting.
2. **Modernise segmentation**: moment-based hierarchical quadric segmentation and GlobFit alignment.
3. **Establish hybrid partial reconstruction as the standard path** before the total fallback.
4. Only when the neutral `ModelPlan` IR is stable: advanced optimisers like bounded SDF refinement
   or an optional external AI suggestion module.

## Mapping to roadmap / backlog

| Strategy | Roadmap item | Backlog ID | Status |
|---|---|---|---|
| Robust circle/arc fitting | 6.2, 11 (RM-014) | RM-014, new RM-053 | RM-014 open; RM-053 proposed |
| Two-pass tolerance learning | 9.1 | new RM-054 | 9.1 report-only since v0.9.0 |
| Hybrid partial reconstruction | 8.2, 12.4 | RM-021, RM-048 | contract done, standard path open |
| Moment-based quadric segmentation | 11.6 (RM-037) | new RM-055 | not started |
| Coaxial splitting + GlobFit | 11.7 (RM-038) | new RM-056 | RM-038 open |
| Ellipse/conic contours | 11.2 (RM-036) | new RM-057 | RM-036 parked |
