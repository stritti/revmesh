#!/usr/bin/env python3
"""Records a release's recognition count for the docs' home and compatibility pages.

    python3 scripts/release-rates.py 0.16.0

Counts corpus/results.json, which CI keeps true for the current recognisers, by the outcome the user
gets (scripts/corpus.py `kind`) and writes the row into docs/.vitepress/theme/releases.json. Run it
while preparing the release (docs/releasing.md); running it again replaces the row. A row stands for
its minor version, so a patch release replaces the row of the one before.

Every row counts the same parts. When the corpus changes size, the rows no longer compare: the script
stops, and the earlier releases have to be measured again on the new parts. Stdlib only.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RELEASES = ROOT / "docs/.vitepress/theme/releases.json"

_spec = importlib.util.spec_from_file_location("corpus", Path(__file__).with_name("corpus.py"))
assert _spec is not None and _spec.loader is not None
corpus = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(corpus)


def main() -> None:
    if len(sys.argv) != 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        sys.exit("usage: python3 scripts/release-rates.py X.Y.Z")
    version = sys.argv[1]
    data = json.loads(RELEASES.read_text(encoding="utf-8"))
    results = json.loads(corpus.RESULTS.read_text(encoding="utf-8"))
    kinds = [corpus.kind(record) for parts in results.values() for record in parts.values()]
    if len(kinds) != data["parts"]:
        sys.exit(f"the corpus has {len(kinds)} parts, {RELEASES.name} counts {data['parts']}: measure the earlier releases on the new corpus first")
    solidcraft = re.search(r"SOLIDCRAFT_VERSION: ([\d.]+)", (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8"))
    assert solidcraft is not None
    minor = version.rsplit(".", 1)[0]
    rows = [row for row in data["releases"] if row["version"].rsplit(".", 1)[0] != minor]
    rows.append({"version": version, "solidcraft": solidcraft[1], "full": kinds.count("full")})
    rows.sort(key=lambda row: [int(n) for n in row["version"].split(".")])
    data["releases"] = rows
    write(data)
    print(f"v{version}: {kinds.count('full')} of {len(kinds)} recognised")


def write(data: dict) -> None:
    rows = ",\n".join("    " + json.dumps(row) for row in data["releases"])
    RELEASES.write_text(f'{{\n  "parts": {data["parts"]},\n  "releases": [\n{rows}\n  ]\n}}\n', encoding="utf-8")


if __name__ == "__main__":
    main()
