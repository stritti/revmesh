# Concept: relaxing the plugin's limits without violating SolidCraft's host rules

Status: analysis. No manifest or core constant is changed by this note; it records which limits
are ours and which are the host's, and what a rule-compliant relaxation would look like.

## The question

Can revmesh's limits (128 MiB memory, 120 s deadline, 10^11 fuel, 335k recognition triangles)
be softened without breaking SolidCraft's conditions? Answer: partly. Most of the current limits
are self-imposed safeguards tuned to SolidCraft's *default* ceilings, not the host's hard caps.
They can be raised in the manifest with explicit user approval at install; a few are hard-wired
in the host and can only be designed around.

## The constraints (verified against the repo and the pinned host docs)

Source of truth: `docs/architecture.md` ("Limits inside SolidCraft"), the `solidcraft-wasm-limits`
skill, and SolidCraft `docs/plugins.md` at the pinned tag `v0.75.0`.

| Parameter | revmesh declares (`plugin.json`) | SolidCraft default ceiling | Hard host ceiling | Relaxable? |
|---|---|---|---|---|
| Memory (`memory_mib`) | 128 MiB | 128 MiB | 4 GiB, only with user approval at install | yes, with approval |
| Fuel (`fuel`) | 100,000,000,000 (10^11) | 100,000,000,000 (10^11) | 10,000,000,000,000 (10^13) approved ceiling | yes, with approval above 10^11 |
| Deadline (`deadline_ms`) | 120,000 ms (2 min) | — | 600,000 ms (10 min) for importers | yes, up to 10 min |
| Stack (`stack_kib`) | manifest default | 512 KiB | 64 MiB for importers | yes |
| Component size | — | 64 MiB | hard | no |
| Design file | — | 256 MiB | hard (`design.write`/`evaluate.stage` total) | no |
| Per host call | — | 1 MiB payload | hard (`source.read`, `design.write`, `evaluate.stage`, JSON reply) | no |
| Unshared vertices | — | ~480k triangles then host refuses | hard | no — use `design::shared_vertices` |
| Sandbox | — | single linear memory, no threads, no network, no WASI without permission | hard | no |
| Listeners / dialog hooks | — | listener ≤ 16 MiB, 10^6 fuel, 100 ms; dialog hook ≤ 5×10^6 fuel, 500 ms | hard | no |

## The rule-compliant path to raise limits

1. Raise the values in `plugin/revmesh/plugin.json` under `runtime.limits` (`fuel`,
   `memory_mib`, `deadline_ms`, optional `stack_kib`).
2. The content approval hash covers the declared budgets, so every change needs a fresh
   `plugin.check` / `plugin.install` and explicit user re-approval.
3. When a requested value exceeds the default ceiling (e.g. `memory_mib` > 128 or `fuel` > 10^11),
   SolidCraft refuses with an `over_ceiling` error and names the exact setting the user must
   raise in **Preferences › Plugins** (or via CLI `--plugin-limits`, e.g. `max_memory_mib`,
   `max_fuel`, `max_deadline_ms`). Raising a host ceiling never auto-approves anything.
4. User-initiated imports have no fuel or time limit at all (the importer sees the maximum u64),
   and host calls do not count against the guest's deadline.

## Knock-on effect on the internal triangle gates

The core constants are memory heuristics for the 128 MiB budget, not host rules:

- `MAX_RECOGNITION_TRIANGLES = 335_000` (`crates/revmesh-core/src/import.rs`) — recognition builds
  face/wall indexes at ≈ 250 bytes/triangle, measured peak ≈ 90 MiB.
- `MAX_SIMPLIFY_TRIANGLES = 500_000` — lossless coplanar merge between recognition and mesh fallback.
- `MAX_ROTATED_TRIANGLES = 200_000` (`crates/revmesh-core/src/recognize/mod.rs`) — a rotated X/Y
  attempt would hold a second mesh copy at up to ≈ 420 bytes/triangle.

With a user-approved higher `memory_mib` (e.g. 512 MiB or 1 GiB) these thresholds could be scaled
up proportionally without risking a WASM trap.

## What cannot be relaxed (design around them)

- 1 MiB per host call: keep chunked streaming (`CHUNK = 1 << 20`).
- 256 MiB design file: `MAX_DESIGN_BYTES` = 240 MiB up-front check stays.
- 64 MiB component: enforced by CI, not the manifest.
- ~480k unshared vertices: always write mesh bodies with `design::shared_vertices`.
- No threads, network, Memory64/Multi-Memory, or WASI in the sandbox.

## Recommendation

Keep the default release conservative (128 MiB / 2 min / 10^11) so installation stays frictionless,
and optionally offer a higher-memory profile that SolidCraft gates behind the regular approval
dialog. In parallel, keep improving internal memory efficiency — no double buffering, f32
coordinates, `design::shared_vertices`, early lossless simplification — so more parts convert even
within the default budget.
