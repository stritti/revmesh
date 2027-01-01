#!/usr/bin/env python3
"""Records a release's recognition count for the docs' home and compatibility pages.

    python3 scripts/release-rates.py          # writes the row of the version in plugin.json
    python3 scripts/release-rates.py --check  # fails if that row is missing or out of date

Counts corpus/results.json, which CI keeps true for the current recognisers, by the outcome the user
gets (scripts/corpus.py `kind`) and writes the row into docs/.vitepress/theme/releases.json. The
release-please workflow runs it on the release pull request, where plugin.json already has the new
version, and CI runs `--check` there. Running it again replaces the row. A row stands for its minor
version, so a patch release replaces the row of the one before.

Every row counts the same parts, those of `SETS`; a set picked later is not among them. When one of
these sets changes size, the rows no longer compare: the script stops, and the earlier releases have to
be measured again. Stdlib only.
"""

from __future__ import annotations

import importlib.util
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RELEASES = ROOT / "docs/.vitepress/theme/releases.json"
# The sets every release so far was measured on.
SETS = ("printables-checked", "prusa-mk3s", "printables-typical", "printables-holdout")

_spec = importlib.util.spec_from_file_location("corpus", Path(__file__).with_name("corpus.py"))
assert _spec is not None and _spec.loader is not None
corpus = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(corpus)


def main() -> None:
    if sys.argv[1:] not in ([], ["--check"]):
        sys.exit("usage: python3 scripts/release-rates.py [--check]")
    version = json.loads((ROOT / "plugin/revmesh/plugin.json").read_text(encoding="utf-8"))["version"]
    # Between releases plugin.json still names the last one, whose row must stay as released.
    if subprocess.run(["git", "tag", "--list", f"v{version}"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip():
        sys.exit(f"v{version} is already released: its row stays as it is")
    data = json.loads(RELEASES.read_text(encoding="utf-8"))
    results = json.loads(corpus.RESULTS.read_text(encoding="utf-8"))
    kinds = [corpus.kind(record) for name in SETS for record in results[name].values()]
    if len(kinds) != data["parts"]:
        sys.exit(f"the sets have {len(kinds)} parts, {RELEASES.name} counts {data['parts']}: measure the earlier releases on the new corpus first")
    solidcraft = re.search(r"SOLIDCRAFT_VERSION: ([\d.]+)", (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8"))
    assert solidcraft is not None
    minor = version.rsplit(".", 1)[0]
    rows = [row for row in data["releases"] if row["version"].rsplit(".", 1)[0] != minor]
    rows.append({"version": version, "solidcraft": solidcraft[1], "full": kinds.count("full")})
    rows.sort(key=lambda row: [int(n) for n in row["version"].split(".")])
    if sys.argv[1:] == ["--check"]:
        if rows != data["releases"]:
            sys.exit(f"{RELEASES.name} has no current row for v{version}: run python3 scripts/release-rates.py and commit it")
        return
    data["releases"] = rows
    write(data)
    print(f"v{version}: {kinds.count('full')} of {len(kinds)} recognised")


def write(data: dict) -> None:
    rows = ",\n".join("    " + json.dumps(row) for row in data["releases"])
    RELEASES.write_text(f'{{\n  "parts": {data["parts"]},\n  "releases": [\n{rows}\n  ]\n}}\n', encoding="utf-8")


if __name__ == "__main__":
    main()
