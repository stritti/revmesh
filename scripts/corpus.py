#!/usr/bin/env python3
"""The test corpora of real printed parts (roadmap 8.3): download them and measure what revmesh makes of them.

    python3 scripts/corpus.py fetch            # downloads the sets that are not vendored
    python3 scripts/corpus.py results          # fetches, measures and rewrites corpus/results.json
    python3 scripts/corpus.py results --check  # the same, but fails if corpus/results.json is stale

Each set is a manifest `corpus/<set>.json`: the directory its files live in, and per part its
source, author and licence. Parts with a `download` URL and a `sha256` are not committed (licence
or size): `fetch` downloads them into the manifest's `dir` (under target/) and checks each hash.

`results` runs the `recognition_rate` example (`--json`) on every set and adds each part's share
of doubly curved surface (scripts/surface-classes.py's `curved`), then writes
`corpus/results.json`. The docs' compatibility page is generated from the manifests and that
file, and `crates/revmesh-core/tests/printables.rs` checks the vendored set against it, so a
recogniser change that changes a part's result updates it in the same pull request:
run `results` and commit the file. Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "corpus"
RESULTS = CORPUS / "results.json"

_spec = importlib.util.spec_from_file_location("surface_classes", Path(__file__).with_name("surface-classes.py"))
assert _spec is not None and _spec.loader is not None
_surface = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_surface)


def manifests() -> dict[str, dict]:
    """Every set, by its manifest's file stem."""
    return {
        path.stem: json.loads(path.read_text(encoding="utf-8"))
        for path in sorted(CORPUS.glob("*.json"))
        if path != RESULTS
    }


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fetch(name: str, manifest: dict) -> None:
    directory = ROOT / manifest["dir"]
    parts = [p for p in manifest["parts"] if "download" in p]
    if not parts:
        return
    directory.mkdir(parents=True, exist_ok=True)
    for part in parts:
        target = directory / part["file"]
        if target.is_file() and sha256(target) == part["sha256"]:
            continue
        request = urllib.request.Request(part["download"], headers={"User-Agent": "revmesh-corpus"})
        for attempt in range(3):
            try:
                with urllib.request.urlopen(request, timeout=60) as response:
                    target.write_bytes(response.read())
                break
            except OSError:
                if attempt == 2:
                    raise
        if sha256(target) != part["sha256"]:
            target.unlink()
            sys.exit(f"{name}: {part['file']} does not match its sha256")
    print(f"{len(parts)} parts of {name} in {manifest['dir']}", file=sys.stderr)


def measure(manifest: dict) -> dict[str, dict]:
    directory = ROOT / manifest["dir"]
    out = subprocess.run(
        ["cargo", "run", "-q", "-p", "revmesh-core", "--locked", "--example", "recognition_rate", "--", "--json", str(directory)],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    rates = json.loads(out)
    results = {}
    for part in manifest["parts"]:
        rate = rates.get(part["file"])
        if rate is None:
            sys.exit(f"{part['file']} is in the manifest but not in {manifest['dir']}")
        _, shares = _surface.classes(directory / part["file"])
        results[part["file"]] = {"result": rate["result"], "reason": rate["reason"], "curved_pct": round(shares["curved"], 1)}
    return results


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=["fetch", "results"])
    parser.add_argument("--check", action="store_true", help="results: fail instead of writing when corpus/results.json differs")
    args = parser.parse_args()
    sets = manifests()
    for name, manifest in sets.items():
        fetch(name, manifest)
    if args.command == "fetch":
        return
    text = json.dumps({name: measure(m) for name, m in sets.items()}, indent=2, ensure_ascii=False) + "\n"
    if args.check:
        if not RESULTS.is_file() or RESULTS.read_text(encoding="utf-8") != text:
            sys.stderr.write(text)
            sys.exit("corpus/results.json is out of date: run `python3 scripts/corpus.py results` and commit it")
        return
    RESULTS.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
