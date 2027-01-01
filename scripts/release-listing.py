#!/usr/bin/env python3
"""Points the Workshop listing and the docs at the release being prepared.

    python3 scripts/release-listing.py          # writes the version in plugin.json
    python3 scripts/release-listing.py --check  # fails if a file names another release

Changes solidcraft-workshop.json (version, zip, oldest SolidCraft), the release named in
docs/releasing.md and the roadmap's baseline line, English and German. The day is the one in
CHANGELOG.md. The release-please workflow runs it on the release pull request, and CI runs `--check`
there: the Workshop lists a release by itself only if the listing on the default branch already names
it. A line that no longer looks as expected stops it before anything is written. Stdlib only.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASELINE = r"\[v[\d.]+\]\(https://github\.com/stritti/revmesh/releases/tag/v[\d.]+\)"


def find(path: str, pattern: str) -> str:
    found = re.search(pattern, (ROOT / path).read_text(encoding="utf-8"))
    if found is None:
        sys.exit(f"{path} has no match for {pattern}")
    return found[1]


def main() -> None:
    if sys.argv[1:] not in ([], ["--check"]):
        sys.exit("usage: python3 scripts/release-listing.py [--check]")
    version = json.loads((ROOT / "plugin/revmesh/plugin.json").read_text(encoding="utf-8"))["version"]
    tag = f"v{version}"
    day = find("CHANGELOG.md", rf"(?m)^## \[?{re.escape(version)}\]?.*\((\d{{4}}-\d\d-\d\d)\)$")
    german_day = ".".join(reversed(day.split("-")))
    solidcraft = find(".github/workflows/ci.yml", r"SOLIDCRAFT_VERSION: ([\d.]+)")
    design = find("crates/revmesh-core/src/design/mod.rs", r'pub const FORMAT: &str = "(solidcraft/\d+)"')
    link = f"[{tag}](https://github.com/stritti/revmesh/releases/tag/{tag})"
    host = f"\nSolidCraft {solidcraft} (`{design}`)"
    old_host = r"\nSolidCraft [\d.]+ \(`solidcraft/\d+`\)"
    edits = [
        ("solidcraft-workshop.json", r'"version": "[\d.]+"', f'"version": "{version}"'),
        ("solidcraft-workshop.json", r'"asset": "revmesh-[\d.]+\.zip"', f'"asset": "revmesh-{version}.zip"'),
        ("solidcraft-workshop.json", r'"min_app_version": "[\d.]+"', f'"min_app_version": "{solidcraft}"'),
        ("docs/releasing.md", r"\(today: `v[\d.]+`\)", f"(today: `{tag}`)"),
        ("docs/de/releasing.md", r"\(heute: `v[\d.]+`\)", f"(heute: `{tag}`)"),
        (
            "docs/guide/roadmap.md",
            rf"\*\*Current baseline:\*\* {BASELINE}(, released [\d-]+)?,{old_host}",
            f"**Current baseline:** {link}, released {day},{host}",
        ),
        (
            "docs/de/guide/roadmap.md",
            rf"\*\*Aktuelle Baseline:\*\* {BASELINE}(, veröffentlicht am [\d.]+)?,{old_host}",
            f"**Aktuelle Baseline:** {link}, veröffentlicht am {german_day},{host}",
        ),
    ]
    texts: dict[str, str] = {}
    for path, pattern, new in edits:
        text = texts.get(path) or (ROOT / path).read_text(encoding="utf-8")
        texts[path], count = re.subn(pattern, lambda _: new, text)
        if count != 1:
            sys.exit(f"{path}: {count} matches for {pattern}, expected one")
    stale = [path for path, text in texts.items() if text != (ROOT / path).read_text(encoding="utf-8")]
    if sys.argv[1:] == ["--check"]:
        if stale:
            sys.exit(f"{', '.join(stale)} do not name {tag}: run python3 scripts/release-listing.py and commit it")
        return
    for path, text in texts.items():
        (ROOT / path).write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
