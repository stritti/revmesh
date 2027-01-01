#!/usr/bin/env python3
"""The test corpora of real printed parts (roadmap 8.3): download them and measure what revmesh makes of them.

    python3 scripts/corpus.py fetch            # downloads the sets that are not vendored
    python3 scripts/corpus.py results          # fetches, measures and rewrites corpus/results.json
    python3 scripts/corpus.py results --check  # the same, but fails if corpus/results.json is stale
    python3 scripts/corpus.py sealed           # measures the sealed sets (roadmap 12.4, RM-048): aggregates only
    python3 scripts/corpus.py comment BASE.json HEAD.json [SHA] [SEALED.json]  # a PR comment: HEAD against BASE

Each set is a manifest `corpus/<set>.json`: the directory its files live in, and per part its
source, author and licence. Parts with a `download` URL and a `sha256` are not committed (licence
or size): `fetch` downloads them into the manifest's `dir` (under target/) and checks each hash.

A manifest with `"sealed": true` is the sealed evaluation track (roadmap 12.4, RM-048): its parts
are picked blind (`scripts/pick-printables.py`, never looked at while tuning a recogniser) and its
per-part results are never written anywhere — `sealed` measures them and reports only the
aggregate (counts by outcome class, refusal histogram, surface shares), so the set stays blind.
`results` and the docs' compatibility page skip sealed sets.

`results` runs the `recognition_rate` example (`--json`) on every set — each part's result and
reported reason, how far the combined recogniser got (`stage`, with the `blocker` that
stopped it), its surface `area` and parametric `surface_share` (roadmap 11.10, with `core_share`
where the opt-in sharp core exists) — and adds each part's share of doubly curved surface (scripts/surface-classes.py's `curved`), then writes
`corpus/results.json`. The docs' compatibility page is generated from the manifests and that
file, and `crates/revmesh-core/tests/printables.rs` checks the vendored set against it, so a
recogniser change that changes a part's result updates it in the same pull request:
run `results` and commit the file.

`results` needs `SOLIDCRAFT_CLI` (the path of `solidcraft-cli`, the release CI pins): every part a
recogniser takes is also rebuilt in SolidCraft and compared with the mesh (the example's
`--rebuild`), and only a part whose design SolidCraft rebuilds within `cargo xtask check`'s gate
counts as recognised. A design SolidCraft cannot build (`rebuild: "failed"`) is one the plugin's
self-check replaces by the mesh body, so it counts as a mesh; one that builds off the mesh
(`"deviates"`) counts as approximate. The example also reports the outcome contract's counting
per part (`outcome`, roadmap 12.4: full / partial / approximate / solid / mesh / unchecked, from
`revmesh_core::outcome`), which `sealed` aggregates; `results.json` records the fields the class
is decided on, not the class itself.

`comment` writes the Markdown of the pull request comment CI's `recognition rate` job leaves for
the `pr-comments` workflow: per set how many parts are recognised at the PR's head, with the
change against the base branch's `corpus/results.json`, and every part whose result changed. A
`SEALED.json` (the `sealed --out` aggregates of the head) adds the sealed track's aggregate
section. Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
import subprocess
import sys
import urllib.request
from collections import Counter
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


def is_sealed(manifest: dict) -> bool:
    """Whether a set is sealed (roadmap 12.4, RM-048): picked blind, reported in aggregate only."""
    return bool(manifest.get("sealed"))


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


def measure(manifest: dict) -> tuple[dict[str, dict], dict[str, str]]:
    """One set's per-part records (`corpus/results.json`'s shape, including the outcome
    contract's own counting per part) and the same counting as a map (what the sealed track
    aggregates). The record's `outcome` is the one classification (roadmap 12.4, RM-048:
    full / partial / approximate / solid / mesh / unchecked), so the reported counts keep the
    verified/unverified distinction even where the fields alone would not show it — a rebuild
    whose parameter edits failed is unchecked, not full."""
    directory = ROOT / manifest["dir"]
    out = subprocess.run(
        ["cargo", "run", "-q", "-p", "revmesh-core", "--locked", "--example", "recognition_rate", "--", "--rebuild", "--param-edits", "--json", str(directory)],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    rates = json.loads(out)
    results = {}
    outcomes = {}
    for part in manifest["parts"]:
        rate = rates.get(part["file"])
        if rate is None:
            sys.exit(f"{part['file']} is in the manifest but not in {manifest['dir']}")
        _, shares = _surface.classes(directory / part["file"])
        outcomes[part["file"]] = rate.get("outcome") or kind({k: v for k, v in rate.items() if k in ("result", "rebuild")})

        results[part["file"]] = {
            "result": rate["result"],
            "reason": rate["reason"],
            "stage": rate["stage"],
            "blocker": rate["blocker"],
            "rebuild": rate["rebuild"],
            "outcome": rate.get("outcome"),
            "curved_pct": round(shares["curved"], 1),
            "area": rate["area"],
            "surface_share": rate["surface_share"],
        }
        for key in ("core_share", "solid_faces", "exact_deviation", "warnings"):
            if key in rate:
                results[part["file"]][key] = rate[key]
    return results, outcomes


FULL = {"plate", "profile", "combined", "stack", "lathe", "bodies", "search"}
LABELS = {
    "printables-checked": "Printables, checked against the source",
    "prusa-mk3s": "Prusa MK3S printed parts",
    "printables-typical": "Typical printed parts",
    "printables-holdout": "Held-out printed parts",
    "printables-fresh": "Everyday printed parts",
}
PAGE = "https://stritti.github.io/revmesh/guide/compatibility"
# The combined recogniser's stages in pipeline order (crates/revmesh-core/src/combined/mod.rs STAGES).
STAGES = ["faces", "planes", "silhouettes", "cuts", "extrusions", "volume", "holes_and_arcs", "edge_bands", "final_volume", "recognised"]


def stage_rank(result: dict | None) -> int | None:
    """The index of the part's combined stage, None when not recorded (older results)."""
    stage = (result or {}).get("stage")
    return STAGES.index(stage) if stage in STAGES else None


RANK = ["mesh", "solid", "unchecked", "approximate", "partial", "full"]
COUNTS = ("full", "partial", "approximate", "solid", "mesh", "unchecked")


def kind(record: dict) -> str:
    """What the user gets: the outcome contract's counting (roadmap 12.4, RM-048) when the
    measurement reports it, otherwise the same class derived from the recorded fields — a design
    SolidCraft cannot rebuild is the mesh body the plugin falls back to, one that rebuilds off
    the mesh only an approximation, one whose rebuild was never measured unchecked."""
    if "outcome" in record:
        return record["outcome"]
    rebuild = record.get("rebuild")
    if rebuild == "failed":
        return "mesh"
    if rebuild == "deviates":
        return "approximate"
    result = record["result"]
    return "full" if result in FULL else "partial" if result == "partial" else "approximate" if result == "approximate" else "mesh"


def surface_share(records: dict) -> tuple[float, float] | None:
    """The set's parametric surface share (roadmap 11.10, RM-042): the mean of the per-part shares and
    the area-weighted share; None for results from before the share was measured."""
    parts = list(records.values())
    if not parts or any("surface_share" not in r for r in parts):
        return None
    area = sum(r["area"] for r in parts) or 1.0
    return sum(r["surface_share"] for r in parts) / len(parts), sum(r["surface_share"] * r["area"] for r in parts) / area


def show_share(now: tuple[float, float] | None, before: tuple[float, float] | None) -> str:
    if now is None:
        return "—"
    text = f"{now[0]:.1%} / {now[1]:.1%}"
    if before is not None and (abs(now[0] - before[0]) >= 5e-4 or abs(now[1] - before[1]) >= 5e-4):
        text += f" ({(now[0] - before[0]) * 100:+.1f} / {(now[1] - before[1]) * 100:+.1f} pt)"
    return text


def delta(n: int) -> str:
    return f" ({n:+d})" if n else ""


def sealed_json(sets: dict[str, dict]) -> dict[str, dict]:
    """The sealed sets' aggregates (roadmap 12.4, RM-048): per set the parts' count, the outcome
    classes' counts, the surface shares and the refusal-reason histogram — never a per-part
    result, so the set stays blind."""
    aggregates = {}
    for name, manifest in sets.items():
        records, outcomes = measure(manifest)
        counts = {k: 0 for k in COUNTS}
        for outcome in outcomes.values():
            counts[outcome] += 1
        refusals = Counter(r["reason"] for r in records.values() if r["reason"])
        aggregates[name] = {
            "n": len(records),
            **counts,
            "surface_share": surface_share(records),
            "refusals": dict(sorted(refusals.items())),
        }
    return aggregates


def sealed_section(aggregates: dict[str, dict]) -> list[str]:
    """The sealed track's aggregate Markdown: counts by outcome class and the refusal reasons,
    no per-part rows."""
    rows = []
    refusals = {}
    for name, agg in sorted(aggregates.items()):
        label = LABELS.get(name, name)
        rows.append(
            f"| {label} | {agg['n']} | {agg['full']} | {agg['partial']} | {agg['approximate']} "
            f"| {agg['solid']} | {agg['mesh']} | {agg['unchecked']} | {show_share(agg['surface_share'], None)} |"
        )
        refusals.update({f"{label}: {reason}": count for reason, count in agg["refusals"].items()})
    lines = [
        "## Sealed evaluation track (roadmap 12.4)",
        "",
        "Picked blind, measured in aggregate only — no per-part results, so the set stays blind.",
        "",
        "| Set | Parts | Full | Partial | Approx. | Solid | Mesh | Unchecked | Surface share (mean / area-weighted) |",
        "|---|---|---|---|---|---|---|---|---|",
        *rows,
        "",
        f"<details><summary>Refusal reasons</summary>",
        "",
        "| Set: reason | Parts |",
        "|---|---|",
        *(f"| {reason} | {count} |" for reason, count in sorted(refusals.items())),
        "",
        "</details>",
        "",
    ]
    return lines


def comment(base: dict, head: dict, committed: dict | None, sha: str, sealed_head: dict | None = None) -> str:
    """The PR comment's Markdown: counts per set at `head` with their change against `base`, and
    the sealed track's aggregate when its measurement is given."""
    lines = ["<!-- revmesh-corpus -->", "## Real printed parts", ""]
    changed = []
    moved = []
    rows = []
    totals = {"parts": 0}
    for key in COUNTS:
        totals[key] = totals["d" + key] = 0
    for name in sorted(set(base) | set(head), key=lambda n: list(LABELS).index(n) if n in LABELS else 99):
        now, before = head.get(name, {}), base.get(name, {})
        count = {k: sum(kind(r) == k for r in now.values()) for k in COUNTS}
        was = {k: sum(kind(r) == k for r in before.values()) for k in COUNTS}
        rows.append(
            f"| [{LABELS.get(name, name)}]({PAGE}#{name}) | {len(now)}{delta(len(now) - len(before))} "
            f"| {count['full']}{delta(count['full'] - was['full'])} "
            f"| {count['partial']}{delta(count['partial'] - was['partial'])} "
            f"| {count['approximate']}{delta(count['approximate'] - was['approximate'])} "
            f"| {count['solid']}{delta(count['solid'] - was['solid'])} "
            f"| {count['mesh']}{delta(count['mesh'] - was['mesh'])} "
            f"| {count['unchecked']}{delta(count['unchecked'] - was['unchecked'])} "
            f"| {show_share(surface_share(now), surface_share(before))} |"
        )
        totals["parts"] += len(now)
        for key in COUNTS:
            totals[key] += count[key]
            totals["d" + key] += count[key] - was[key]
        for file in sorted(set(now) | set(before)):
            old, new = before.get(file), now.get(file)
            a, b = stage_rank(old), stage_rank(new)
            if a is not None and b is not None and (a, (old or {}).get("blocker")) != (b, (new or {}).get("blocker")):
                arrow = "⬆️" if b > a else "⬇️" if b < a else "↔️"
                show_stage = lambda r: f"{r['stage']}" + (f" (`{r['blocker']}`)" if r.get("blocker") else "")
                moved.append((b - a, f"| {arrow} | {LABELS.get(name, name)} | `{file}` | {show_stage(old)} | {show_stage(new)} |"))
            # A rebuild that works is no change (results from before the rebuild was measured
            # have none); one that fails or deviates is.
            failed = lambda r: r.get("rebuild") if r.get("rebuild") not in (None, "ok") else None
            if old and new and (kind(old), old["result"], old["reason"], failed(old)) == (kind(new), new["result"], new["reason"], failed(new)):
                continue
            better = old and new and RANK.index(kind(new)) - RANK.index(kind(old))
            mark = "⬆️" if better and better > 0 else "⬇️" if better and better < 0 else "↔️"
            show = lambda r: "—" if r is None else f"{r['result']}" + (f" (`{r['reason']}`)" if r["reason"] else "") + (
                f", SolidCraft rebuild {r['rebuild']}" if r.get("rebuild") not in (None, "ok") else ""
            ) + (f", solid with {r['solid_faces']} faces" if "solid_faces" in r else "")
            changed.append(f"| {mark} | {LABELS.get(name, name)} | `{file}` | {show(old)} | {show(new)} |")
    parametric = totals["full"] + totals["partial"]
    dpar = totals["dfull"] + totals["dpartial"]
    icon = "⬆️" if dpar > 0 else "⬇️" if dpar < 0 else "➖"
    at = f" at {sha[:7]}" if sha else ""
    lines += [
        f"{icon} **{parametric} of {totals['parts']}** parts open as an editable design{at} "
        f"({totals['full']} fully, {totals['partial']} partly): "
        + (f"**{dpar:+d}** against main." if dpar else "no net change against main." if changed else "no change against main."),
        "",
        "| Set | Parts | Recognised | Partly | Approx. | Solid | Mesh | Unchecked | Surface share (mean / area-weighted) |",
        "|---|---|---|---|---|---|---|---|---|",
        *rows,
        "",
        "Solid: not recognised, but SolidCraft's own conversion gives a solid that matches the mesh (no parameters).",
        "",
        "Surface share: the share of each part's surface its written design reproduces parametrically, counted only "
        "where SolidCraft rebuilds the design within the fidelity gate (roadmap 11.10).",
        "",
    ]
    if changed:
        lines += [
            f"<details{' open' if len(changed) <= 10 else ''}><summary>{len(changed)} part(s) changed</summary>",
            "",
            "| | Set | File | main | this PR |",
            "|---|---|---|---|---|",
            *changed,
            "",
            "</details>",
            "",
        ]
    else:
        lines += ["No part's result changed.", ""]
    if moved:
        closer = sum(d > 0 for d, _ in moved)
        back = sum(d < 0 for d, _ in moved)
        lines += [
            f"<details{' open' if len(moved) <= 10 else ''}><summary>Combined recogniser: {closer} part(s) got further, "
            f"{back} fell back, {len(moved) - closer - back} stopped elsewhere at the same stage</summary>",
            "",
            "How far the combined recogniser gets on each part (stages: " + " → ".join(STAGES) + "): "
            "progress towards recognition that the all-or-nothing result does not show yet.",
            "",
            "| | Set | File | main | this PR |",
            "|---|---|---|---|---|",
            *(row for _, row in sorted(moved, key=lambda m: -m[0])),
            "",
            "</details>",
            "",
        ]
    if committed is not None and committed != head:
        lines += [
            "❌ `corpus/results.json` in this PR does not match what the recognisers give: run "
            "`python3 scripts/corpus.py results` and commit it (the docs' compatibility page is built from it).",
            "",
        ]
    if sealed_head:
        lines += sealed_section(sealed_head)
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=["fetch", "results", "sealed", "comment"])
    parser.add_argument("args", nargs="*", help="comment: BASE.json HEAD.json [SHA] [SEALED.json]")
    parser.add_argument("--check", action="store_true", help="results: fail instead of writing when corpus/results.json differs")
    parser.add_argument("--out", type=Path, help="results/sealed: write the measurement here instead of corpus/results.json")
    args = parser.parse_args()
    if args.command == "comment":
        if len(args.args) not in (2, 3, 4):
            parser.error("comment takes BASE.json HEAD.json [SHA] [SEALED.json]")
        base, head = (json.loads(Path(p).read_text(encoding="utf-8")) for p in args.args[:2])
        committed = json.loads(RESULTS.read_text(encoding="utf-8")) if RESULTS.is_file() else None
        sealed_head = json.loads(Path(args.args[3]).read_text(encoding="utf-8")) if len(args.args) == 4 else None
        print(comment(base, head, committed, args.args[2] if len(args.args) >= 3 else "", sealed_head))
        return
    if args.command in ("results", "sealed") and not os.environ.get("SOLIDCRAFT_CLI"):
        sys.exit(f"{args.command} rebuilds every recognised part in SolidCraft: set SOLIDCRAFT_CLI to solidcraft-cli's path")
    sets = manifests()
    for name, manifest in sets.items():
        fetch(name, manifest)
    if args.command == "fetch":
        return
    if args.command == "sealed":
        sealed_sets = {name: manifest for name, manifest in sets.items() if is_sealed(manifest)}
        if not sealed_sets:
            sys.exit("no sealed set: a manifest needs \"sealed\": true")
        aggregates = sealed_json(sealed_sets)
        if args.out:
            args.out.write_text(json.dumps(aggregates, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print("\n".join(sealed_section(aggregates)))
        return
    sets = {name: manifest for name, manifest in sets.items() if not is_sealed(manifest)}
    text = json.dumps({name: measure(m)[0] for name, m in sets.items()}, indent=2, ensure_ascii=False) + "\n"
    if args.out:
        args.out.write_text(text, encoding="utf-8")
    if args.check:
        if not RESULTS.is_file() or RESULTS.read_text(encoding="utf-8") != text:
            if not args.out:
                sys.stderr.write(text)
            sys.exit("corpus/results.json is out of date: run `python3 scripts/corpus.py results` and commit it")
        return
    if not args.out:
        RESULTS.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
