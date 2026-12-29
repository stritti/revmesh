# RM-059: exact-face fidelity in the measurement runs — plumbing landed, measurement pending

Status: the measurement plumbing is in (`recognition_rate` example, `scripts/corpus.py`); the
corpus run with a real SolidCraft 0.76.0 host is the next step. Sources:
[release review](solidcraft-releases-2026-12-28.md), backlog RM-059.

## What landed

- `crates/revmesh-core/examples/recognition_rate.rs`: with `--rebuild`, every part whose design
  SolidCraft builds now also gets one `solidcraft-cli eval` run of `pointcloud.deviation`
  (0.74.0 #39574, answers on 0.76.0) — the source mesh's vertices against the rebuilt solid's
  exact faces, without the export tessellation's error. The raw reply is recorded per part as
  `exact_deviation`, beside the existing sampled distances (`source_to_rebuilt`,
  `rebuilt_to_source`, `limit`). The reply is parsed defensively: a failed command records `null`
  and never fails the run.
- `scripts/corpus.py` passes `exact_deviation` through into `corpus/results.json` (optional key,
  like `core_share`/`solid_faces`), so the vendored-set test (`printables.rs`, which compares only
  `result`/`reason`) is unaffected.

## Rules that stay

- The sampled distances stay the **gate**; `exact_deviation` is recorded next to them until the
  two are compared on the whole corpus (backlog RM-059).
- `inspect.check_body` stays an extra signal only — it reports the Skådis adapter's unexportable
  solid as closed with 0 errors (release review), so no own gate is dropped.
- None of the new commands run in the plugin's sandbox (`EVALUATE_COMMANDS` unchanged); asking
  SolidCraft to allow them there is a separate decision.

## Acceptance for the first real run (SolidCraft 0.76.0, `SOLIDCRAFT_CLI` set)

1. Verify the `pointcloud.deviation` `params` schema against the host's command list on the first
   run (the example sends `body` + the source mesh `path`); adjust `exact_deviation` in
   `recognition_rate.rs` if the host expects different fields.
2. `python3 scripts/corpus.py results` regenerates `corpus/results.json` with the new field and
   commit it in the same change.
3. A wrong fillet below 1 % of the part's volume must show in `exact_deviation` while the sampled
   gate still passes — that is the case the new measurement exists for.
4. Then compare `exact_deviation` against the sampled distances across the whole corpus before any
   gate changes.
