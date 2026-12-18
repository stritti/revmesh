#!/usr/bin/env python3
"""Blind SolidCraft-built test parts (roadmap 11.10, RM-042): random designs revmesh never saw.

    python3 scripts/blind-parts.py --seed 4711 --count 40 --out target/blind/4711

Writes `--count` random designs per family as SolidCraft design JSON — written here, from
SolidCraft's own features, never by revmesh's writers — builds each with `solidcraft-cli run`
(`SOLIDCRAFT_CLI`) into an STL next to it, and records the seed and every part's parameters in
`manifest.json`. A design SolidCraft cannot build is dropped and counted. Families:

- `box`: a box with one or two edge treatments (rounds or chamfers, each its own size, on
  whole edge groups or a random subset of the twelve edges), an optional rectangular pocket
  from the top, and up to four vertical round holes, through or blind, some with a rounded or
  chamfered rim, all clear of the treated edges;
- `lathe`: one to three coaxial sections along a random world axis, an optional bore through
  or blind, an optional round in a step's inner corner, an optional cross hole square to the
  axis, and an optional round or chamfer on the last section's outer rim.

The same seed always gives the same designs (Python's `random.Random(seed)`). The ablation
(`scripts/ablation.py`) draws one fresh seed per experiment, records it, and reuses the same
parts for every configuration it compares. Stdlib only.
"""

from __future__ import annotations

import argparse
import json
import os
import random
import subprocess
import sys
from pathlib import Path


def num(x: float) -> str:
    """A length as SolidCraft's expressions take it, rounded to 0.1 mm."""
    return f"{round(x, 1):g}"


class Design:
    def __init__(self, name: str) -> None:
        self.name = name
        self.features: list[dict] = []

    def add(self, kind: str, name: str, **fields) -> None:
        self.features.append({"id": len(self.features) + 1, "name": name, "suppressed": False, "type": kind, **fields})

    def json(self) -> dict:
        return {
            "format": "solidcraft/93",
            "name": self.name,
            "units": "mm",
            "params": [],
            "features": self.features,
            "next_id": len(self.features) + 1,
            "reserved_body_names": [],
            "next_component_color_index": 0,
        }


def box_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A box with random edge treatments, vertical holes (some with a treated rim) and an
    optional rectangular pocket, all clear of the treated edges."""
    length, width, height = (round(rng.uniform(lo, hi), 1) for lo, hi in ((15, 80), (10, 60), (4, 25)))
    d = Design(name)
    d.add("box", "Block", corner=["0", "0", "0"], length=num(length), width=num(width), height=num(height), operation="new_body")
    edges = {
        "bottom": [[length / 2, 0, 0], [length / 2, width, 0], [0, width / 2, 0], [length, width / 2, 0]],
        "top": [[length / 2, 0, height], [length / 2, width, height], [0, width / 2, height], [length, width / 2, height]],
        "vertical": [[0, 0, height / 2], [length, 0, height / 2], [0, width, height / 2], [length, width, height / 2]],
    }
    # One or two treatments (fillet or chamfer, each its own size) on disjoint edge sets.
    order = rng.sample(["vertical", "top", "bottom"], 3)
    treatments = []
    if rng.random() < 0.3:
        pool = [p for g in edges.values() for p in g]
        treatments.append(rng.sample(pool, rng.randint(1, 6)))
    else:
        treatments.append([p for g in order[: rng.randint(1, 2)] for p in edges[g]])
        if rng.random() < 0.4:
            treatments.append(edges[order[2]])
    largest = max(0.6, min(length, width, height) / 4)
    specs = [(rng.choice(["fillet", "fillet", "chamfer"]), round(rng.uniform(0.5, largest), 1), picked) for picked in treatments]
    margin = max(size for _, size, _ in specs) + 1.5
    features: list[dict] = []
    # An optional pocket from the top, clear of the edges.
    pocket = None
    if rng.random() < 0.3 and length > 4 * margin and width > 4 * margin and height > 3:
        pl, pw = round(rng.uniform(3, length - 2 * margin - 2), 1), round(rng.uniform(3, width - 2 * margin - 2), 1)
        px, py = round(rng.uniform(margin, length - margin - pl), 1), round(rng.uniform(margin, width - margin - pw), 1)
        depth = round(rng.uniform(1, height - 1.5), 1)
        pocket = (px, py, pl, pw, depth)
        d.add("box", "Pocket", corner=[num(px), num(py), num(height - depth)], length=num(pl), width=num(pw), height=num(depth + 1),
              operation="cut")
    holes = []
    for i in range(rng.randint(0, 4)):
        r = round(rng.uniform(1.0, max(1.1, min(length, width) / 8)), 1)
        lo_x, hi_x, lo_y, hi_y = margin + r + 1, length - margin - r - 1, margin + r + 1, width - margin - r - 1
        if lo_x >= hi_x or lo_y >= hi_y:
            continue
        x, y = round(rng.uniform(lo_x, hi_x), 1), round(rng.uniform(lo_y, hi_y), 1)
        if any((x - hx) ** 2 + (y - hy) ** 2 < (r + hr + 2) ** 2 for hx, hy, hr, _, _ in holes):
            continue
        if pocket and pocket[0] - r - 1.5 < x < pocket[0] + pocket[2] + r + 1.5 and pocket[1] - r - 1.5 < y < pocket[1] + pocket[3] + r + 1.5:
            continue
        through = rng.random() < 0.7
        depth = height + 2 if through else round(rng.uniform(1, height - 1.5), 1)
        d.add("cylinder", f"Hole{i + 1}", base=[num(x), num(y), num(-1 if through else height - depth)], axis=[0.0, 0.0, 1.0],
              radius=num(r), height=num(depth if through else depth + 1), operation="cut")
        rim = None
        if rng.random() < 0.35:
            rim = (rng.choice(["fillet", "chamfer"]), round(rng.uniform(0.3, min(1.0, r / 2, 0.5 if not through else 1.0)), 1))
            extra = {"radius": num(rim[1])} if rim[0] == "fillet" else {"distance": num(rim[1])}
            features.append(dict(kind=rim[0], name=f"Hole{i + 1}Rim", edge_names=[], edges=[[x + r, y, height]], **extra))
        holes.append((x, y, r, depth, rim))
    for k, (kind, size, picked) in enumerate(specs):
        extra = {"radius": num(size)} if kind == "fillet" else {"distance": num(size)}
        d.add(kind, f"Edges{k + 1}", edge_names=[], edges=[[float(round(c, 4)) for c in p] for p in picked], **extra)
    for f in features:
        kind, fname = f.pop("kind"), f.pop("name")
        d.add(kind, fname, **f)
    return d, {"family": "box", "size": [length, width, height], "treatments": [(k, s, len(p)) for k, s, p in specs], "holes": holes,
               "pocket": pocket}


AXES = {"X": [1.0, 0.0, 0.0], "Y": [0.0, 1.0, 0.0], "Z": [0.0, 0.0, 1.0]}
AXES_INDEX = {"X": 0, "Y": 1, "Z": 2}


def lathe_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """Coaxial sections along a world axis, a bore, a rim treatment."""
    axis = rng.choice(list(AXES))
    a = AXES[axis]
    # A point at height h along the axis and radius r off it (in the axis's first other direction).
    other = {"X": 1, "Y": 2, "Z": 0}[axis]

    def at(h: float, r: float) -> list[float]:
        p = [h * c for c in a]
        p[other] += r
        return [round(c, 4) for c in p]

    d = Design(name)
    sections = []
    z = 0.0
    radius = None
    for i in range(rng.randint(1, 3)):
        # Each section's radius differs from the last by at least 1.5 mm.
        while True:
            r = round(rng.uniform(3, 25), 1)
            if radius is None or abs(r - radius) >= 1.5:
                break
        h = round(rng.uniform(2, 15), 1)
        d.add("cylinder", f"Section{i + 1}", base=[num(c) for c in at(z, 0)], axis=a, radius=num(r), height=num(h),
              operation="new_body" if i == 0 else "join")
        sections.append((r, h))
        z = round(z + h, 1)
        radius = r
    smallest = min(r for r, _ in sections)
    bore = None
    if rng.random() < 0.6 and smallest > 3:
        br = round(rng.uniform(1, smallest - 1.5), 1)
        through = rng.random() < 0.7
        depth = z + 2 if through else round(rng.uniform(1, z - 1), 1)
        start = -1 if through else round(z - depth, 1)
        d.add("cylinder", "Bore", base=[num(c) for c in at(start, 0)], axis=a, radius=num(br),
              height=num(depth + (0 if through else 1)), operation="cut")
        bore = {"r": br, "through": through, "depth": depth}
    # An optional round in the inner corner of a step between two sections.
    step = None
    if len(sections) > 1 and rng.random() < 0.4:
        k = rng.randrange(len(sections) - 1)
        (r0, h0), (r1, h1) = sections[k], sections[k + 1]
        zk = sum(h for _, h in sections[: k + 1])
        room = min(abs(r0 - r1), h0, h1) / 3
        if room > 0.5:
            size = round(rng.uniform(0.3, room), 1)
            d.add("fillet", "Step", edge_names=[], edges=[at(zk, min(r0, r1))], radius=num(size))
            step = size
    # An optional cross hole square to the axis through the longest section.
    cross = None
    longest = max(range(len(sections)), key=lambda k: sections[k][1])
    lr, lh = sections[longest]
    if rng.random() < 0.25 and lh > 4:
        cr = round(rng.uniform(0.8, min(lh / 4, lr / 3)), 1)
        zc = sum(h for _, h in sections[:longest]) + lh / 2
        third = 3 - AXES_INDEX[axis] - other
        direction = [0.0, 0.0, 0.0]
        direction[third] = 1.0
        base = at(zc, 0)
        base[third] -= lr + 1
        d.add("cylinder", "CrossHole", base=[num(c) for c in base], axis=direction, radius=num(cr), height=num(2 * lr + 2),
              operation="cut")
        cross = cr
    treatment = None
    last_r, last_h = sections[-1]
    room = min(last_h / 3, (last_r - (bore["r"] if bore else 0)) / 3)
    if rng.random() < 0.6 and room > 0.6:
        kind = rng.choice(["fillet", "chamfer"])
        size = round(rng.uniform(0.5, room), 1)
        extra = {"radius": num(size)} if kind == "fillet" else {"distance": num(size)}
        d.add(kind, "Rim", edge_names=[], edges=[at(z, last_r)], **extra)
        treatment = {"kind": kind, "size": size}
    return d, {"family": "lathe", "axis": axis, "sections": sections, "bore": bore, "rim": treatment, "step": step, "cross": cross}


FAMILIES = {"box": box_part, "lathe": lathe_part}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--count", type=int, default=40, help="parts per family")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--families", default=",".join(FAMILIES))
    args = parser.parse_args()
    cli = os.environ.get("SOLIDCRAFT_CLI")
    if not cli:
        sys.exit("SOLIDCRAFT_CLI must name solidcraft-cli")
    args.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(args.seed)
    manifest: dict = {"seed": args.seed, "count": args.count, "parts": {}, "dropped": []}
    for family in args.families.split(","):
        for i in range(args.count):
            name = f"{family}-{i:03d}"
            design, params = FAMILIES[family](rng, name)
            path = args.out / f"{name}.json"
            path.write_text(json.dumps(design.json(), indent=1), encoding="utf-8")
            stl = args.out / f"{name}.stl"
            run = subprocess.run([cli, "run", "--in", str(path), "--out", str(stl), "--quiet"], capture_output=True, text=True)
            if run.returncode != 0 or not stl.exists():
                manifest["dropped"].append({"name": name, "error": run.stderr.strip()[:300], **params})
                stl.unlink(missing_ok=True)
                continue
            manifest["parts"][f"{name}.stl"] = params
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=1), encoding="utf-8")
    print(f"seed {args.seed}: {len(manifest['parts'])} parts built, {len(manifest['dropped'])} dropped, in {args.out}")


if __name__ == "__main__":
    main()
