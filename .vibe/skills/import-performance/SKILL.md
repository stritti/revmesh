---
name: import-performance
description: >-
  Use when an import is slow or runs out of memory, when a change could affect run time or peak heap
  (new recognition attempts, facet lists, hash maps, RANSAC), when optimising revmesh-core, or when
  refactoring it and the written designs must stay the same byte for byte.
license: MIT
---

# Measuring and improving import time and memory

The plugin runs in a sandbox with a memory limit (`limits.memory_mib` in `plugin/revmesh/plugin.json`).
Native numbers are the first check, the sandbox decides. An optimisation must leave every design
unchanged; one that changes results is a recogniser change and goes through
`conversion-rate-measurement`.

## Before and after

Build the base in its own worktree and target directory. Compare the written designs of both, then time:

```sh
python3 scripts/corpus.py fetch
git worktree add /tmp/revmesh-base origin/main
build() { cargo build -q --release --locked -p revmesh-core --example large_mesh_bench; }
build && (cd /tmp/revmesh-base && CARGO_TARGET_DIR=/tmp/revmesh-base/target build)
mkdir -p /tmp/perf/base /tmp/perf/head
FILES="examples/*.stl target/corpus/printables/*.stl target/corpus/holdout/*.stl target/corpus/prusa/*.stl"
# results: file by file on all cores
dump() { ls $FILES | xargs -P "$(nproc)" -I{} env DUMP=/tmp/perf/$1 "$2" {} > /dev/null; }
dump base /tmp/revmesh-base/target/release/examples/large_mesh_bench
dump head target/release/examples/large_mesh_bench
diff -r /tmp/perf/base /tmp/perf/head && echo "designs identical"
# time and peak heap: alone on the machine, base then head, on the parts that matter
/tmp/revmesh-base/target/release/examples/large_mesh_bench SLOW.stl LARGE.stl
target/release/examples/large_mesh_bench SLOW.stl LARGE.stl
```

- The bench panics on unreadable meshes: leave out the broken fixtures in `plugin/revmesh/tests`.
- `--synth` adds meshes up to a million triangles, `ONLY=<name>` picks one, `STAGES=1` splits
  recognition from partial recognition, `WRITE_STL=<dir>` keeps the generated files.
- Remove the worktree afterwards: `git worktree remove --force /tmp/revmesh-base`.

## Find the cause

Profile before changing anything:

```sh
CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_DEBUG=true cargo build --release -p revmesh-core --example large_mesh_bench
valgrind --tool=massif target/release/examples/large_mesh_bench part.stl    # heap; --tool=callgrind for time
```

Causes found here before: whole facet lists copied per attempt, vectors grown instead of sized once,
hash maps over all edges, a slow recogniser placed before a cheap one that takes the same part, and
`hypot` in inner loops, which is a slow software routine in wasm while harmless natively.

## Check in the sandbox

Native time does not show wasm-only costs. For a large file, copy `plugin/revmesh` with the built
component to a scratch folder, replace its `tests/` by a case for that file, and run
`"$SOLIDCRAFT_CLI" plugin test <folder> --json`. `cargo xtask plugin-test` covers the normal fixtures.

## Traps

- **More parts passing an early stage costs memory.** A part that used to stop early now reaches the
  expensive stages. Check the peak of every part that moved on, not just of the slowest one.
- **Measure what the import runs.** A diagnostic path can do work the import never does and report a
  peak no user sees; `large_mesh_bench` follows the import.
- Raising a limit (`MAX_EDGES`, `memory_mib`) is no optimisation. Show with a measurement that parts
  flip because of it.
- Stay deterministic: no iteration over a `HashMap` may decide a result, and seeds stay fixed.

Report time and peak heap per stage before and after, the slowest and the largest part, and the
result of `diff -r`. Sandbox limits and streaming: `solidcraft-wasm-limits`.

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
