#!/usr/bin/env python3
"""Pick a corpus set from Printables searches, without looking at the parts (roadmap 8.3).

    python3 scripts/pick-printables.py OUT.json DIR SEARCH [SEARCH ...] [--per-search 5]

For each search, in Printables' own result order, the first `--per-search` models licensed
CC0 or CC BY (no NC, ND or SA) that no other set in corpus/ holds yet, and of each model its
first STL file up to 10 MB: the manifest `OUT.json` (see corpus/README.md), its files to be
downloaded into `DIR` by `python3 scripts/corpus.py fetch`. The files are hashed once here so
`fetch` can check them. Chosen blind, such a set measures how general the recognisers are: parts
picked this way are not looked at while tuning a recogniser.

Uses Printables' public GraphQL API (www.printables.com refuses scripted page requests). Stdlib
only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
API = "https://api.printables.com/graphql/"
FILES = "https://files.printables.com/"
LICENCES = {"CC0": "CC0-1.0", "CC-BY": "CC-BY-4.0"}
MAX_BYTES = 10 * 1024 * 1024
AGENT = {"User-Agent": "revmesh-corpus", "Content-Type": "application/json"}


def query(text: str, variables: dict) -> dict:
    body = json.dumps({"query": text, "variables": variables}).encode()
    request = urllib.request.Request(API, data=body, headers=AGENT)
    with urllib.request.urlopen(request, timeout=60) as response:
        reply = json.loads(response.read())
    if "errors" in reply:
        sys.exit(f"Printables API: {reply['errors']}")
    return reply["data"]


SEARCH = """query($q: String!, $n: Int!) { searchPrints2(query: $q, limit: $n) { items {
  id name slug license { abbreviation } user { handle publicUsername } } } }"""
STLS = """query($id: ID!) { print(id: $id) { stls { id name fileSize filePreviewPath } } }"""


def known_models() -> set[str]:
    """The Printables model ids the existing sets already hold."""
    ids = set()
    for path in (ROOT / "corpus").glob("*.json"):
        if path.name == "results.json":
            continue
        for part in json.loads(path.read_text(encoding="utf-8")).get("parts", []):
            url = part.get("url", "")
            if "printables.com/model/" in url:
                ids.add(url.rstrip("/").rsplit("/", 1)[-1].split("-", 1)[0])
    return ids


def stl_of(model: str) -> dict | None:
    """The model's first STL file up to MAX_BYTES, with its download URL."""
    for stl in query(STLS, {"id": model})["print"]["stls"] or []:
        preview = stl.get("filePreviewPath") or ""
        if stl["fileSize"] <= MAX_BYTES and preview.endswith("_preview.png"):
            return {"name": stl["name"], "download": FILES + preview.removesuffix("_preview.png") + ".stl"}
    return None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("out", type=Path)
    parser.add_argument("dir")
    parser.add_argument("searches", nargs="+")
    parser.add_argument("--per-search", type=int, default=5)
    args = parser.parse_args()
    taken = known_models()
    files: set[str] = set()
    parts = []
    for search in args.searches:
        picked = 0
        for item in query(SEARCH, {"q": search, "n": 100})["searchPrints2"]["items"]:
            if picked == args.per_search:
                break
            licence = LICENCES.get((item.get("license") or {}).get("abbreviation", ""))
            if licence is None or item["id"] in taken:
                continue
            stl = stl_of(item["id"])
            if stl is None:
                continue
            file = f"{item['slug']}.stl"
            if file in files:
                continue
            request = urllib.request.Request(stl["download"], headers={"User-Agent": AGENT["User-Agent"]})
            try:
                with urllib.request.urlopen(request, timeout=120) as response:
                    data = response.read()
            except urllib.error.HTTPError:
                continue  # no file behind the preview's path: not downloadable this way
            parts.append(
                {
                    "file": file,
                    "original": stl["name"],
                    "title": item["name"],
                    "url": f"https://www.printables.com/model/{item['id']}",
                    "author": item["user"]["publicUsername"],
                    "author_url": f"https://www.printables.com/@{item['user']['handle']}",
                    "licence": licence,
                    "search": search,
                    "sha256": hashlib.sha256(data).hexdigest(),
                    "download": stl["download"],
                }
            )
            taken.add(item["id"])
            files.add(file)
            picked += 1
        print(f"{search}: {picked} parts", file=sys.stderr)
    args.out.write_text(json.dumps({"dir": args.dir, "parts": parts}, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
