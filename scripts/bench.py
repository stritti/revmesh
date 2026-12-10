#!/usr/bin/env python3
"""The noise benchmark track (roadmap 9.5, RM-025): recognition on the vendored fixtures with
deterministic noise — pinned levels (0 / 0.05 / 0.2 mm) x pinned seeds, both pinned in the
`noise_bench` example.

    python3 scripts/bench.py run           # run the bench and rewrite bench/noise.json
    python3 scripts/bench.py run --check   # the same, but fail if bench/noise.json is stale

The bench records every input fixture's sha256, so a fixture change moves the track with the PR
that changes it, like corpus/results.json does for the rate. Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "plugin" / "revmesh" / "tests"
BENCH = ROOT / "bench"
NOISE = BENCH / "noise.json"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_bench() -> dict:
    out = subprocess.run(
        ["cargo", "run", "-q", "-p", "revmesh-core", "--example", "noise_bench", "--", str(FIXTURES)],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    bench = json.loads(out)
    bench["inputs_sha256"] = {p.name: sha256(p) for p in sorted(FIXTURES.glob("*.stl"))}
    return bench


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["run"])
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    bench = run_bench()
    BENCH.mkdir(exist_ok=True)
    text = json.dumps(bench, indent=1, sort_keys=True) + "\n"
    if args.check:
        if not NOISE.is_file():
            print(f"{NOISE} is missing; run `python3 scripts/bench.py run`", file=sys.stderr)
            return 1
        if NOISE.read_text() != text:
            print(f"{NOISE} is stale; run `python3 scripts/bench.py run` and commit it", file=sys.stderr)
            return 1
        print(f"{NOISE} is up to date ({len(bench['parts'])} fixtures x {len(bench['levels'])} levels x {len(bench['seeds'])} seeds)")
        return 0
    NOISE.write_text(text)
    print(f"wrote {NOISE}: {len(bench['parts'])} fixtures, levels {bench['levels']}, {len(bench['seeds'])} seeds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
