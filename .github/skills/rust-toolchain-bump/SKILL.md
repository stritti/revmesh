---
name: rust-toolchain-bump
description: >-
  Handle a bump of the pinned Rust toolchain (rust-toolchain.toml, usually a Dependabot
  `rust-toolchain` PR) in this repo: read the failing CI logs, reproduce the new compiler/clippy
  lints locally with the pinned toolchain, fix them generically in the code (no `allow`
  suppressions, no downgrade), run the local gates, and push the fix to the PR's head branch.
  Use whenever CI fails only on a toolchain-bump PR.
license: MIT
---

# Rust toolchain bumps

The repo pins the toolchain in `rust-toolchain.toml` on purpose: a new stable release must not turn
CI red without a code change. When a PR bumps that pin (Dependabot `rust-toolchain` ecosystem) and
CI fails, the fix belongs in the code — the new compiler/clippy version found real lint issues.

## Steps

1. **Inspect the PR and its CI.** Check out the PR head branch. Read the failing checks
   (`gh pr checks <n> --repo stritti/revmesh`, then `gh run view <run-id> --log-failed`) and note
   every distinct error, not just the first. Aggregate gate jobs (e.g. `CI ok`) only fail because an
   underlying gate failed — fix the underlying gate.
2. **Reproduce locally with the pinned toolchain.** The first `cargo`/`rustc` call auto-installs
   the pinned channel via rustup. Run what CI runs:

   ```sh
   RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets
   cargo test -p revmesh-core --lib
   ```

3. **Fix new lints generically and minimally.** Prefer semantically identical rewrites over
   suppressions:
   - `unnecessary_lazy_evaluations`: `.then(|| expr)` → `.then_some(expr)` when the closure body is
     cheap and pure (arithmetic on `Copy` values, no side effects).
   - `needless_borrows_for_generic_args`: `.and_then(&f)` / `.map(&f)` → pass by value when the
     function item or closure is `Copy` (captures only references) or is not used afterwards.
   - Where safe, `cargo clippy --fix` and review the diff.
   - Never silence a lint with `#[allow(...)]` just to turn CI green, and never special-case tests
     or fixtures — the fix must hold for arbitrary inputs.
4. **Verify.** Clippy clean with `-D warnings`, `cargo fmt --all -- --check`, and the affected
   crates' tests pass.
5. **Deliver.** Commit the fix on the PR's head branch (a Dependabot PR is updated in place, never
   replaced) and push; report the new CI run.

## Seen on the 1.100.1 → 1.101.0 bump (PR #363)

- `crates/revmesh-core/src/combined/cuts.rs`: `.then(|| total / 2.0 * (hi - lo))` →
  `.then_some(...)`; two `.and_then(&cut)` → `.and_then(cut)` (the closure captures only
  references, so it is `Copy`).

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
