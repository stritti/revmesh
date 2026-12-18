#!/usr/bin/env python3
"""The pinned roadmap 10.1 baseline (backlog RM-001): one file tying the measured corpus results
to the exact toolchain, host and fixtures that produced them.

    python3 scripts/baseline.py           # rewrite baseline.json at the current revision
    python3 scripts/baseline.py --check   # fail if baseline.json is stale

The file lives at the repository root, not in `corpus/`: both `scripts/corpus.py` and the docs
site's `corpus.data.ts` treat every `corpus/*.json` as a set manifest. `baseline.json` records the
generating git revision (informational only — `--check` ignores it, since every commit moves it)
and the pinned toolchain channel and its file hash, the SolidCraft version CI tests against plus
the vendored WIT's hash, the corpus manifests' and the vendored fixtures' hashes, and the corpus
results with a refusal-reason histogram and the counts of recognised / partly recognised /
mesh-only parts. CI's `recognition rate` job runs `--check` after the `corpus/results.json` check,
so the baseline moves with the pull request that changes a result. Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "corpus"
BASELINE = ROOT / "baseline.json"
RESULTS = CORPUS / "results.json"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def toolchain() -> dict:
    file = ROOT / "rust-toolchain.toml"
    channel = re.search(r'channel = "([^"]+)"', file.read_text(encoding="utf-8"))
    return {"channel": channel.group(1) if channel else None, "file_sha256": sha256(file)}


def host() -> dict:
    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    version = re.search(r"SOLIDCRAFT_VERSION: ([0-9]+\.[0-9]+\.[0-9]+)", ci)
    wit = ROOT / "crates" / "revmesh-plugin" / "wit" / "plugin.wit"
    return {
        "solidcraft_version": version.group(1) if version else None,
        "vendored_wit_sha256": sha256(wit),
    }


def fixtures() -> dict:
    manifests = {}
    for path in sorted(CORPUS.glob("*.json")):
        if path.name not in ("results.json", "baseline.json"):
            manifests[f"corpus/{path.name}"] = sha256(path)
    stls = sorted((ROOT / "plugin" / "revmesh" / "tests" / "printables").glob("*.stl"))
    combined = hashlib.sha256()
    for stl in stls:
        combined.update(stl.name.encode())
        combined.update(sha256(stl).encode())
    return {"corpus_manifests": manifests, "vendored_stl_count": len(stls), "vendored_stl_sha256": combined.hexdigest()}


def results() -> dict:
    data = json.loads(RESULTS.read_text(encoding="utf-8"))
    by_result: Counter[str] = Counter()
    reasons: Counter[str] = Counter()
    rebuild: Counter[str] = Counter()
    per_set = {}
    shares = {}
    for set_name, parts in data.items():
        set_counts: Counter[str] = Counter()
        for part, entry in parts.items():
            by_result[entry["result"]] += 1
            set_counts[entry["result"]] += 1
            if entry.get("rebuild"):
                rebuild[entry["rebuild"]] += 1
            if entry.get("reason"):
                reasons[entry["reason"]] += 1
        per_set[set_name] = dict(sorted(set_counts.items()))
        # Roadmap 11.10 (RM-042): the parametric surface share, mean of parts and area-weighted.
        if parts and all("surface_share" in e for e in parts.values()):
            area = sum(e["area"] for e in parts.values()) or 1.0
            shares[set_name] = {
                "mean": round(sum(e["surface_share"] for e in parts.values()) / len(parts), 4),
                "area_weighted": round(sum(e["surface_share"] * e["area"] for e in parts.values()) / area, 4),
            }
    return {
        "parts": data,
        "summary": {
            "total": sum(by_result.values()),
            "by_result": dict(sorted(by_result.items())),
            "per_set": per_set,
            "refusal_reasons": dict(sorted(reasons.items())),
            "solidcraft_rebuild": dict(sorted(rebuild.items())),
            "surface_share": shares,
        },
    }


def build() -> dict:
    return {
        "revision": git("rev-parse", "HEAD"),
        "toolchain": toolchain(),
        "host": host(),
        "fixtures": fixtures(),
        "results": results(),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if baseline.json is stale")
    args = parser.parse_args()

    current = build()
    if not args.check:
        BASELINE.write_text(json.dumps(current, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        summary = current["results"]["summary"]
        print(f"wrote {BASELINE.relative_to(ROOT)} at revision {current['revision'][:12]}: "
              f"{summary['total']} parts, {dict(summary['by_result'])}")
        return 0

    if not BASELINE.exists():
        print(f"{BASELINE.relative_to(ROOT)} is missing: run python3 scripts/baseline.py and commit it", file=sys.stderr)
        return 1
    committed = json.loads(BASELINE.read_text(encoding="utf-8"))
    committed.pop("revision", None)
    expected = {k: v for k, v in current.items() if k != "revision"}
    if committed == expected:
        return 0
    print(f"{BASELINE.relative_to(ROOT)} is out of date: run python3 scripts/baseline.py and commit it", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
