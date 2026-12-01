#!/usr/bin/env python3
"""Splits each STL file's surface into the kinds revmesh's recognisers tell apart, by facet area.

    python3 scripts/surface-classes.py target/corpus/printables/*.stl

Per file, the share of the surface (in %) that is

- `square`: planes square to X, Y or Z (a plate's top, an extrusion's ends and flat sides);
- `plane-along`: other planes along an axis (an outline's slanted sides, a 45° edge chamfer);
- `curve-along`: curved surface along an axis (holes, arc sides, rounds along an axis's edges);
- `slanted`: planes along no axis (a corner clip, a part rotated off the axes);
- `curved`: surface curved both ways (where rounded edges meet, spheres, knurls).

A facet counts as a plane when its plane (normal to 0.001, offset to 0.1 mm) holds at least 2 %
of the surface or 20 mm²; otherwise it is curved. The combined recogniser refuses any facet along
no axis (`reason.combined.tilted`), so `slanted` and `curved` are what it cannot read yet
(research/printables-corpus.md). Stdlib only; reads binary and ASCII STL as measure-stl.py does.
"""

from __future__ import annotations

import argparse
import importlib.util
import math
from collections import defaultdict
from pathlib import Path

_spec = importlib.util.spec_from_file_location("measure_stl", Path(__file__).with_name("measure-stl.py"))
assert _spec is not None and _spec.loader is not None
_measure = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_measure)

KINDS = ("square", "plane-along", "curve-along", "slanted", "curved")


def classes(path: Path) -> tuple[int, dict[str, float]]:
    tris = _measure.read_stl(path)
    planes: dict[tuple[float, ...], float] = defaultdict(float)
    total = 0.0
    for a, b, c in tris:
        u = [b[k] - a[k] for k in range(3)]
        v = [c[k] - a[k] for k in range(3)]
        n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        length = math.sqrt(sum(x * x for x in n))
        if length < 1e-12:
            continue
        n = [x / length for x in n]
        area = length / 2
        total += area
        planes[(*(round(x, 3) for x in n), round(sum(n[k] * a[k] for k in range(3)), 1))] += area
    shares: dict[str, float] = defaultdict(float)
    for key, area in planes.items():
        zeros = sum(1 for x in key[:3] if abs(x) < 2e-3)
        if zeros == 2:
            kind = "square"
        elif area >= 0.02 * total or area >= 20.0:
            kind = "plane-along" if zeros == 1 else "slanted"
        else:
            kind = "curve-along" if zeros == 1 else "curved"
        shares[kind] += area
    return len(tris), {k: 100 * shares[k] / total if total else 0.0 for k in KINDS}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    print(f"{'file':44} {'triangles':>9} " + " ".join(f"{k:>11}" for k in KINDS))
    for path in sorted(args.files):
        count, shares = classes(path)
        print(f"{path.name[:44]:44} {count:9d} " + " ".join(f"{shares[k]:11.1f}" for k in KINDS))


if __name__ == "__main__":
    main()
