#!/usr/bin/env python3
"""Leave-one-out ablation of revmesh's recognition mechanisms (roadmap 11.10, RM-042).

    python3 scripts/ablation.py --out research/ablation/2026-12-18.json [--seed N] [--count 40]

Measures every configuration — all mechanisms on, then each one off alone
(`recognition_rate --off <m>`, revmesh_core::ablation; the plugin has no such switch) — on every
corpus set (`corpus/*.json`, fetched first) and on blind SolidCraft-built parts
(`scripts/blind-parts.py`). The blind parts are generated once per experiment from one fresh
seed (drawn here unless `--seed` is given), recorded in the output, and reused for every
configuration, so the configurations are compared on the same parts.

Per configuration and set: converted parts (a full recognition whose rebuild passes
`check_rebuild`, as `scripts/corpus.py` counts them), the furthest combined stage per part, the
parametric surface share as the mean of the per-part shares and area-weighted (a share counts only
where the rebuild passes the fidelity gate), the rebuilds' worst volume error and surface
distances, the parameter edits that rebuild (RM-024, with all mechanisms on only: a mechanism
switched off either leaves a part's design unchanged or loses the part), and time and peak heap per part. Against
"all on", each configuration lists the parts it loses and gains and the parts whose stage moves.

Needs `SOLIDCRAFT_CLI`. Builds the example in release mode. Writes the JSON to `--out` and a
Markdown summary next to it (`.md`). Stdlib only.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import secrets
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FULL = {"plate", "profile", "combined", "stack", "lathe", "bodies", "search"}
MECHANISMS = ["slabs", "curved_cuts", "cells", "ring_blends", "sharp_core", "pinched_notches", "lathe", "lathe_holes", "plugs", "bosses", "bodies", "rim_blends", "search", "layers", "layer_sides", "layer_tapers", "layer_rims", "layer_pins", "layer_cuts_apart", "askew", "bevels"]
STAGES = ["faces", "planes", "silhouettes", "cuts", "extrusions", "volume", "holes_and_arcs", "edge_bands", "final_volume", "recognised"]
EXAMPLE = ROOT / "target" / "release" / "examples" / "recognition_rate"


def converted(row: dict) -> bool:
    """A part the user gets as a parametric design: a full recognition SolidCraft rebuilds within the gate."""
    return row["result"] in FULL and row.get("rebuild") == "ok"


def run(directory: Path, off: str | None) -> dict:
    cmd = [str(EXAMPLE), "--rebuild", "--measure", "--json"]
    if off:
        cmd += ["--off", off]
    else:
        # Parameter edits (one SolidCraft run each) only with everything on: switching a mechanism
        # off either leaves a part's design as it is or loses the part.
        cmd += ["--param-edits"]
    out = subprocess.run(cmd + [str(directory)], cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def summary(rows: dict) -> dict:
    parts = list(rows.values())
    n = len(parts)
    ok = [r for r in parts if r.get("rebuild") == "ok"]
    area = sum(r["area"] for r in parts) or 1.0
    shares = [r["surface_share"] for r in parts]
    edits = [r["param_edits"] for r in parts if "param_edits" in r]
    times = [r["ms"] for r in parts]
    return {
        "parts": n,
        "converted": sum(converted(r) for r in parts),
        "partial": sum(r["result"] == "partial" and r.get("rebuild") == "ok" for r in parts),
        "share_mean": round(sum(shares) / max(n, 1), 4),
        "share_area": round(sum(r["surface_share"] * r["area"] for r in parts) / area, 4),
        "stages": {s: sum(r["stage"] == s for r in parts) for s in STAGES if any(r["stage"] == s for r in parts)},
        "worst_volume_error_pct": max((r["volume_error_pct"] for r in ok), default=None),
        "worst_distance_over_limit": max((max(r["source_to_rebuilt"], r["rebuilt_to_source"]) / r["limit"] for r in ok), default=None),
        "param_edits": [sum(e[0] for e in edits), sum(e[1] for e in edits)],
        "ms_total": round(sum(times)),
        "ms_median": round(statistics.median(times), 1) if times else None,
        "ms_max": round(max(times), 1) if times else None,
        "peak_mib_max": max((r["peak_mib"] for r in parts), default=None),
    }


def diff(base: dict, rows: dict) -> dict:
    lost = sorted(f for f, r in base.items() if converted(r) and not converted(rows[f]))
    gained = sorted(f for f, r in base.items() if not converted(r) and converted(rows[f]))
    moved = {
        f: [base[f]["stage"], rows[f]["stage"]] for f in sorted(base) if base[f]["stage"] != rows[f]["stage"] and f not in lost + gained
    }
    share = {
        f: [base[f]["surface_share"], rows[f]["surface_share"]]
        for f in sorted(base)
        if abs(base[f]["surface_share"] - rows[f]["surface_share"]) > 1e-3 and f not in lost + gained
    }
    return {"lost": lost, "gained": gained, "stage_moved": moved, "share_changed": share}


def markdown(result: dict) -> str:
    sets = list(result["sets"])
    lines = [
        f"# Ablation {result['revision']} (seed {result['seed']})",
        "",
        "Converted parts (full recognition, rebuild within the gate) and the parametric surface share (mean of parts / area-weighted) per set.",
        "",
        "| configuration | " + " | ".join(sets) + " |",
        "|---|" + "---|" * len(sets),
    ]
    for config, per_set in result["configs"].items():
        cells = []
        for s in sets:
            m = per_set[s]["summary"]
            d = per_set[s].get("diff")
            change = f" −{len(d['lost'])}" if d and d["lost"] else ""
            change += f" +{len(d['gained'])}" if d and d["gained"] else ""
            cells.append(f"{m['converted']}/{m['parts']}{change}, {m['share_mean']:.1%} / {m['share_area']:.1%}")
        lines.append(f"| {config} | " + " | ".join(cells) + " |")
    lines += ["", "Changes against all on:", ""]
    for config, per_set in result["configs"].items():
        if config == "all":
            continue
        for s in sets:
            d = per_set[s]["diff"]
            if d["lost"] or d["gained"] or d["stage_moved"]:
                moved = ", ".join(f"{f} {a}→{b}" for f, (a, b) in d["stage_moved"].items())
                lines.append(
                    f"- `{config}` off, {s}: lost {', '.join(d['lost']) or '—'}; gained {', '.join(d['gained']) or '—'}; stage moved {moved or '—'}"
                )
    lines += ["", "Cost per configuration (all sets): recognition time in s, worst peak heap in MiB, parameter edits that rebuild (all on only).", ""]
    lines += ["| configuration | time s | peak MiB | param edits |", "|---|---|---|---|"]
    for config, per_set in result["configs"].items():
        t = sum(per_set[s]["summary"]["ms_total"] for s in sets) / 1000
        peak = max(per_set[s]["summary"]["peak_mib_max"] or 0 for s in sets)
        ok = sum(per_set[s]["summary"]["param_edits"][0] for s in sets)
        of = sum(per_set[s]["summary"]["param_edits"][1] for s in sets)
        lines.append(f"| {config} | {t:.1f} | {peak:.1f} | {f'{ok}/{of}' if of else '—'} |")
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--seed", type=int, help="the blind parts' seed (default: a fresh one, recorded)")
    parser.add_argument("--count", type=int, default=40, help="blind parts per family")
    parser.add_argument("--configs", default=",".join(MECHANISMS), help="mechanisms to switch off one at a time")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    args = parser.parse_args()
    if not os.environ.get("SOLIDCRAFT_CLI"):
        sys.exit("SOLIDCRAFT_CLI must name solidcraft-cli")
    seed = args.seed if args.seed is not None else secrets.randbits(31)
    subprocess.run(["cargo", "build", "-q", "--release", "--locked", "-p", "revmesh-core", "--example", "recognition_rate"], cwd=ROOT, check=True)
    subprocess.run([sys.executable, str(ROOT / "scripts" / "corpus.py"), "fetch"], cwd=ROOT, check=True)
    # The cache is keyed by seed and count: the same seed with another count is another experiment.
    blind = ROOT / "target" / "blind" / f"{seed}-{args.count}"
    cached = blind / "manifest.json"
    if not cached.exists() or json.loads(cached.read_text(encoding="utf-8")).get("count") != args.count:
        subprocess.run([sys.executable, str(ROOT / "scripts" / "blind-parts.py"), "--seed", str(seed), "--count", str(args.count), "--out", str(blind)],
                       cwd=ROOT, check=True)
    # The sealed evaluation track (roadmap 12.4) reports in aggregate only: an ablation's
    # per-part rows would unseal it, so it is not part of the ablation sets.
    dirs = {}
    for p in sorted((ROOT / "corpus").glob("*.json")):
        if p.stem == "results":
            continue
        manifest = json.loads(p.read_text(encoding="utf-8"))
        if not manifest.get("sealed"):
            dirs[p.stem] = ROOT / manifest["dir"]
    dirs["blind"] = blind
    configs = {"all": None} | {m: m for m in args.configs.split(",") if m}
    jobs = [(c, s) for c in configs for s in dirs]
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        futures = {job: pool.submit(run, dirs[job[1]], configs[job[0]]) for job in jobs}
        rows = {job: f.result() for job, f in futures.items()}
    revision = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    result: dict = {"revision": revision, "seed": seed, "blind_count": args.count, "sets": {s: str(d.relative_to(ROOT)) for s, d in dirs.items()}, "configs": {}}
    for c in configs:
        result["configs"][c] = {}
        for s in dirs:
            entry = {"summary": summary(rows[(c, s)])}
            if c != "all":
                entry["diff"] = diff(rows[("all", s)], rows[(c, s)])
            result["configs"][c][s] = entry
    result["parts"] = {s: rows[("all", s)] for s in dirs}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8")
    args.out.with_suffix(".md").write_text(markdown(result), encoding="utf-8")
    print(markdown(result))


if __name__ == "__main__":
    main()
