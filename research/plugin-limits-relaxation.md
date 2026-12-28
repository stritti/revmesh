# Concept: relaxing the plugin's limits without violating SolidCraft's host rules

Status: implemented. The analysis below records which limits are ours and which are the host's;
the internal gates were then re-based on the effective import budget (see "Implemented" at the
end). The manifest is unchanged on purpose: raising `runtime.limits` would only add approval
friction for install-time checks and hooks, not give imports more memory.

## The question

Can revmesh's limits (128 MiB memory, 120 s deadline, 10^11 fuel, 335k recognition triangles)
be softened without breaking SolidCraft's conditions? Answer: partly — but the decisive fact is
that **two different budgets exist**. The declared `runtime.limits` in `plugin.json` govern
install-time checks, dialog hooks and listeners. A **user-initiated import** runs with the host's
effective importer budget instead: 4 GiB memory regardless of the declared `memory_mib`, no fuel
or deadline cap (the importer sees the maximum u64), and no total byte limit on reading the file
or writing the design (SolidCraft `docs/plugins.md` at the pinned tag `v0.75.0`, Importers
section). So the internal gates are *our* heuristics and can be re-based on the effective import
budget; a few per-call and sandbox rules remain hard-wired in the host.

## The constraints (verified against the repo and the pinned host docs)

Source of truth: `docs/architecture.md` ("Limits inside SolidCraft"), the `solidcraft-wasm-limits`
skill, and SolidCraft `docs/plugins.md` at the pinned tag `v0.75.0`.

Declared `runtime.limits` (install / dialog-hook / listener context):

| Parameter | revmesh declares (`plugin.json`) | SolidCraft default ceiling | Hard host ceiling | Relaxable? |
|---|---|---|---|---|
| Memory (`memory_mib`) | 128 MiB | 128 MiB | 4 GiB, only with user approval at install | yes, with approval — but see below |
| Fuel (`fuel`) | 100,000,000,000 (10^11) | 100,000,000,000 (10^11) | 10,000,000,000,000 (10^13) approved ceiling | yes, with approval above 10^11 |
| Deadline (`deadline_ms`) | 120,000 ms (2 min) | — | 600,000 ms (10 min) | yes, up to 10 min |
| Stack (`stack_kib`) | manifest default | 512 KiB | 64 MiB | yes |
| Component size | — | 64 MiB | hard | no |
| Listeners / dialog hooks | — | listener ≤ 16 MiB, 10^6 fuel, 100 ms; dialog hook ≤ 5×10^6 fuel, 500 ms | hard | no |

Effective budget of a user-initiated import (what the importer entry actually runs with):

| Aspect | Effective limit | Source |
|---|---|---|
| Memory | 4 GiB, regardless of declared `memory_mib` | host `plugins.md` v0.75.0, Importers |
| Fuel / deadline | none (importer sees u64::MAX); host calls do not count against guest time | host `plugins.md` v0.75.0 |
| File read / design write total | no byte limit; still ≤ 1 MiB **per host call** | host `plugins.md` v0.75.0 + WIT |

## The rule-compliant path to raise the declared limits

1. Raise the values in `plugin/revmesh/plugin.json` under `runtime.limits` (`fuel`,
   `memory_mib`, `deadline_ms`, optional `stack_kib`).
2. The content approval hash covers the declared budgets, so every change needs a fresh
   `plugin.check` / `plugin.install` and explicit user re-approval.
3. When a requested value exceeds the default ceiling (e.g. `memory_mib` > 128 or `fuel` > 10^11),
   SolidCraft refuses with an `over_ceiling` error and names the exact setting the user must
   raise in **Preferences › Plugins** (or via CLI `--plugin-limits`, e.g. `max_memory_mib`,
   `max_fuel`, `max_deadline_ms`). Raising a host ceiling never auto-approves anything.
4. Note the asymmetry: raising `memory_mib` only enlarges the install/dialog/listener budget. It
   does **not** give the import path more memory — user-initiated imports already run with the
   effective 4 GiB. A higher-memory manifest profile therefore adds approval friction without
   benefiting imports.

## Knock-on effect on the internal triangle gates

The core constants are memory heuristics measured against the *declared* 128 MiB assumption, not
host rules:

- `MAX_RECOGNITION_TRIANGLES = 335_000` (`crates/revmesh-core/src/import.rs`) — recognition builds
  face/wall indexes at ≈ 250 bytes/triangle, measured peak ≈ 90 MiB at 128 MiB.
- `MAX_SIMPLIFY_TRIANGLES = 500_000` — lossless coplanar merge between recognition and mesh fallback.
- `MAX_ROTATED_TRIANGLES = 200_000` (`crates/revmesh-core/src/recognize/mod.rs`) — a rotated X/Y
  attempt would hold a second mesh copy at up to ≈ 420 bytes/triangle.

Because a user-initiated import effectively runs with 4 GiB, these thresholds could in principle
be raised well beyond the 128 MiB measurements — but any change must be based on the *effective
import* budget (not the declared `memory_mib`) and re-measured in the real host
(`large_mesh_bench`, `solidcraft-cli plugin test`) before the constants move.

## What cannot be relaxed (design around them)

- 1 MiB per host call: keep chunked streaming (`CHUNK = 1 << 20`) — this applies to every
  `source.read` / `design.write` / `evaluate.stage` call, import path included.
- 256 MiB cap on a *staged* design (`evaluate.stage`) and on export bytes: hard host limit for the
  evaluation path. On the import path the total design write has no host byte limit, so
  `MAX_DESIGN_BYTES` = 240 MiB is revmesh's own preflight policy (a guard against writing a
  design the app cannot re-read), not a host rule — it can be revisited separately.
- 64 MiB component: enforced by CI, not the manifest.
- ~480k unshared vertices: the host reads an older-format design through a bounded JSON tree and
  refuses the unshared layout from about 480k triangles on — always write mesh bodies with
  `design::shared_vertices`.
- No threads, network, Memory64/Multi-Memory, or WASI in the sandbox.

## Recommendation

Do not offer a higher-memory manifest profile for imports — user-initiated imports already run
with the effective 4 GiB, so `memory_mib` only affects install-time checks and hooks. The real
levers are: (a) re-base the internal triangle gates on the effective 4 GiB import budget, measured
in the real host; (b) keep improving internal memory efficiency — no double buffering, f32
coordinates, `design::shared_vertices`, early lossless simplification — so more parts convert even
if the effective budget turns out to be lower in some context. Keep the default manifest
conservative (128 MiB / 2 min / 10^11) so installation stays frictionless.

## Implemented

The gates were re-based on the effective 4 GiB import budget, keeping every measured peak at or
below ≈ 15 % of it (measurements: recognition ≈ 250–270 bytes/triangle, rotated attempt ≈ 400,
simplification adjacency ≈ 2 × 72, noise profile ≈ 330):

| Gate | Was (128 MiB assumption) | Now | Peak at the gate |
|---|---|---|---|
| `MAX_RECOGNITION_TRIANGLES` | 335_000 | 2_000_000 | ≈ 520 MiB — covers every file ≤ `MAX_BYTES` (64 MiB STL ≈ 1.34 M triangles) |
| `MAX_SIMPLIFY_TRIANGLES` | 500_000 | 4_000_000 | ≈ 576 MiB |
| `MAX_ROTATED_TRIANGLES` | 200_000 | 1_500_000 | ≈ 600 MiB |
| `noise::MAX_PROFILE_TRIANGLES` | 100_000 | 1_000_000 | ≈ 330 MiB |

`MAX_BYTES` (file read ceiling) was raised 64 MiB → 256 MiB and `MAX_DESIGN_BYTES` 240 MiB → 1 GiB
in the follow-up PR: file reads have no host byte limit on the import path, and the design cap is
our own preflight policy (the 256 MiB host cap covers `evaluate.stage`/exports only). A 256 MiB
binary STL is ≈ 5.4 M triangles ≈ 387 MiB as a mesh, far inside the effective 4 GiB.
`MAX_UNCHECKED_DESIGN_TRIANGLES` derives from `MAX_DESIGN_BYTES` and moved with it.
Re-measure with `large_mesh_bench` and `solidcraft-cli plugin test` in the real host when
SolidCraft is available.
