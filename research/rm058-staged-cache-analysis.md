# RM-058 analysis: SolidCraft 0.76.0's staged-design feature cache and our self-check chain

Status: analysis done (P0 rank 1, "resolve host-rebuild risks"). Next step stays the measurement
the backlog asks for — reuse vs. a cold session on parts whose rebuild is expensive — then the
bounded candidate list. Sources: [release review](solidcraft-releases-2026-12-28.md) (0.76.0
#41722), `crates/revmesh-plugin/src/lib.rs` (`self_check`, the retry chain in `import_file`),
`crates/revmesh-core/src/probe.rs`.

## What changed in 0.76.0

Since 0.76.0 (#41722) an importer's next staged design **reuses the features the previous staged
design already built — also after `evaluate.reset`**. The reset no longer clears the build cache;
it only ends the evaluation session.

## Where we stage designs

`self_check` in the plugin stages the serialised design in 1 MiB chunks, runs the five allowed
commands (`document.inspect`, `inspect.measure`, `model.edges`, `model.faces`,
`timeline.roll_to`), then calls `evaluate::reset()`. Per import it can stage up to three
candidates in sequence: the recognised design with named blend edges, its points-only variant, and
the `leave_ring_blends` retry — plus the placement/feature probes, which stage minimal designs
sharing the base plate. Every candidate ends its `self_check` with `evaluate::reset()`.

## Impact on verdicts: none

- The cache holds only features that **built successfully** in the previous staged design. A
  candidate's own differing features are still built and evaluated: `document.inspect` still
  evaluates the whole staged history and returns that design's verdict, and `inspect.measure`
  still measures the resulting solid. Reuse saves rebuild work; it does not fabricate results.
- Our chain already selects by **gate passage** (first candidate that passes wins), which is exactly
  what remains meaningful. What is no longer possible: comparing candidates by how the *shared
  prefix* rebuilds — the host does not rebuild it per candidate. Rebuild-path quality of shared
  leading features cannot be compared across candidates anymore; per-candidate fidelity must come
  from `inspect.measure` on the final solid.
- The probes are unaffected: their added feature is still built and inspected; only the shared
  base plate may come from the cache.
- In practice the chain runs green against the pinned 0.76.0 host: #382 moved
  `SOLIDCRAFT_VERSION` to 0.76.0 and the `SolidCraft plugin tests` plus corpus jobs on main and on
  #381 passed with it.

## Consequence for the RM-058 implementation

The planned bounded candidate list (search assemblies, with and without ring blends, shell against
plates), ordered to share leading features, first candidate passing every gate wins, stays valid:
per-candidate `SelfCheck` verdicts and `inspect.measure` fidelity are unaffected by the cache, and
candidates sharing a prefix are cheaper to stage than before — the 0.76.0 change is an
opportunity for exactly this, not a blocker. The open caveat: candidate selection must never rely
on rebuild-path differences of the shared prefix, only on gate passage and measured fidelity.

Superseded in part by [the next reader](next-reader-2026-12-31.md) (2026-12-31). Landed: `import::staged_candidate_variants` + `import::MAX_STAGED_CANDIDATES` plan the re-import
variants; the plugin stages and self-checks candidates in that order (named blends, then
points-only, then the option variants) with a shared staged-candidate counter, first pass wins,
deterministic, cancellable between candidates, and nothing extra staged when the first candidate
passes. Search-assembly and shell-against-plates candidates remain once the core exposes them as
import variants; the reuse-vs-cold-session measurement on expensive-rebuild parts is still the
gate before extending the list.
