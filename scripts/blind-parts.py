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
- `terrace`: a block whose removal volume has a stepped or curved roof (roadmap 11.3): nested
  pockets at growing depths, overlapping pockets side by side, stacked tiers on top, or a
  horizontal round tunnel, groove or arched slot along X or Y, through or blind.
- `bowl`: a block with curved removal volumes (roadmap 11.3, the `curved_cuts` and `cells`
  mechanisms): spherical dimples in a face, dimples in a rectangular pocket's floor, ball-end
  blind holes, through holes under a spherical seat, or one dimple across a block's edge.
- `rim`: a block whose rims each carry their own round or chamfer (roadmap 11.4): the outline
  at the top and the bottom, up to three windows and pockets at their mouths, the pockets at
  their floors, with sharp or rounded vertical corners.
- `layers`: a part built up along a random world axis (roadmap 11.3): a rack of teeth on a base,
  each tooth its own shape and some of them cut again, or a clip of bars and round ends with one
  curved outline, some with openings. Half of them are meshed with a row of corners halfway up
  their walls, up to 3 µm off, as many exporters leave them.
- `sided`: a base with one to three ribs along a random world axis and something cut in from the
  side (roadmap 11.3): bores and rounded slots through the ribs, bevelled rib ends, braces, holes
  in the base with a countersink or a drill's tip, and a blind bore into the base's edge.
- `skewed`: an upright arm at a random angle on a base plate, along a random world axis, with
  windows, grooves and cut-off ends running square through the arm, so slanted to every axis:
  polygons, some with a rounded side (roadmap 11.3).
- `tapered`: a base along a random world axis with walls that lean all along an outline (roadmap 11.3):
  drafted bosses, pockets and windows, bosses with a tapered top, and a bevel along part of the base's
  edges, all of them with straight, slanted and rounded sides.
- `askew`: a part of one of the families above but `tapered`, turned in the file as a whole (roadmap 6.1): half
  of them about Z, as a part turned on the print bed, half about any axis.
- `multi`: two to four parts of the families above but `sided`, `skewed`, `tapered` and `askew` as one file (roadmap 10.7),
  side by side along a random axis with a small gap, so a cut that reached past its own body would show.
- `ledge`: a base along a random world axis with a higher block on it, square, slanted or round, and a round or
  a chamfer along the base's upper edges that ends where they run into that block (roadmap 11.4).
- `crossed`: a plate along a random world axis with a round or a chamfer all along its upper edges, sometimes
  the lower ones too, cut afterwards by slots, notches and round bites that leave those edges in pieces (roadmap 11.4).
- `pinned`: a hinge or snap leaf along a random world axis: a plate with upright lugs, turned pins with a conical tip
  standing out of them across the gap, some with a rounded nose, some opposite a conical socket, and bores or a
  bevel in the plate at the same heights (roadmap 11.3).
- `engraved`: a stepped block along a random world axis with a word of one to four letters cut a little way into one
  or into two of its walls square to each other, some letters with a part left standing in them, as in A and O (roadmap 11.3).
- `slotted`: a block along a random world axis, often stepped, with one to three blind cuts with two round ends in its
  faces: slots at any angle, and pockets whose ends differ in size (roadmap 5.5).
- `ridged`: a tray or a stepped block along a random world axis with one to three snap ridges, half round or roof-shaped,
  along its walls, most of them short of the walls' ends, and in some a recess in the end wall (roadmap 11.3).
- `edged`: a box, a tray or a fork along a random world axis with one chamfer along every outer edge, the upright
  ones too, some on a smaller foot or a wider base (roadmap 10.9).

The same seed always gives the same designs (Python's `random.Random(seed)`). The ablation
(`scripts/ablation.py`) draws one fresh seed per experiment, records it, and reuses the same
parts for every configuration it compares. Stdlib only.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import random
import struct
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


def terrace_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A block whose removal volume has a stepped or curved roof (roadmap 11.3): nested pockets
    at growing depths (a terraced pocket), overlapping pockets side by side at different depths,
    stacked blocks on top (a stepped roof seen from above), or a horizontal round tunnel or groove
    along X or Y (a curved roof or floor), alone or over a rectangular slot."""
    length, width, height = (round(rng.uniform(lo, hi), 1) for lo, hi in ((20, 80), (15, 60), (6, 25)))
    d = Design(name)
    d.add("box", "Block", corner=["0", "0", "0"], length=num(length), width=num(width), height=num(height), operation="new_body")
    kind = rng.choice(["nested", "side_by_side", "stacked", "tunnel", "groove", "arched_slot"])
    params: dict = {"family": "terrace", "kind": kind, "size": [length, width, height]}
    if kind == "nested":
        # Each pocket inside the one before (one side may run flush with it), each deeper.
        x0, y0, x1, y1, depth = 2.0, 2.0, length - 2.0, width - 2.0, 0.0
        steps = []
        for i in range(rng.randint(2, 3)):
            if x1 - x0 < 4 or y1 - y0 < 4 or depth > height - 2.5:
                break
            nx0 = x0 if rng.random() < 0.3 else round(rng.uniform(x0 + 0.5, x0 + (x1 - x0) / 3), 1)
            ny0 = y0 if rng.random() < 0.3 else round(rng.uniform(y0 + 0.5, y0 + (y1 - y0) / 3), 1)
            nx1 = round(rng.uniform(nx0 + (x1 - nx0) * 2 / 3, x1), 1)
            ny1 = round(rng.uniform(ny0 + (y1 - ny0) * 2 / 3, y1), 1)
            depth = round(rng.uniform(depth + 1, max(depth + 1.2, depth + (height - 1.5 - depth) / 2)), 1)
            d.add("box", f"Pocket{i + 1}", corner=[num(nx0), num(ny0), num(height - depth)], length=num(nx1 - nx0), width=num(ny1 - ny0),
                  height=num(depth + 1), operation="cut")
            steps.append([nx0, ny0, nx1, ny1, depth])
            x0, y0, x1, y1 = nx0, ny0, nx1, ny1
        params["pockets"] = steps
    elif kind == "side_by_side":
        pockets = []
        for i in range(rng.randint(2, 3)):
            pl, pw = round(rng.uniform(4, length / 2), 1), round(rng.uniform(4, width - 4), 1)
            px, py = round(rng.uniform(2, length - 2 - pl), 1), round(rng.uniform(2, width - 2 - pw), 1)
            depth = round(rng.uniform(1, height - 1.5), 1)
            d.add("box", f"Pocket{i + 1}", corner=[num(px), num(py), num(height - depth)], length=num(pl), width=num(pw), height=num(depth + 1),
                  operation="cut")
            pockets.append([px, py, pl, pw, depth])
        params["pockets"] = pockets
    elif kind == "stacked":
        x0, y0, x1, y1, z = 0.0, 0.0, length, width, height
        tiers = []
        for i in range(rng.randint(1, 3)):
            if x1 - x0 < 5 or y1 - y0 < 5:
                break
            nx0 = round(rng.uniform(x0, x0 + (x1 - x0) / 3), 1)
            ny0 = round(rng.uniform(y0, y0 + (y1 - y0) / 3), 1)
            nx1 = round(rng.uniform(nx0 + (x1 - nx0) / 2, x1), 1)
            ny1 = round(rng.uniform(ny0 + (y1 - ny0) / 2, y1), 1)
            h = round(rng.uniform(1, 8), 1)
            d.add("box", f"Tier{i + 1}", corner=[num(nx0), num(ny0), num(z)], length=num(nx1 - nx0), width=num(ny1 - ny0), height=num(h),
                  operation="join")
            tiers.append([nx0, ny0, nx1, ny1, h])
            x0, y0, x1, y1, z = nx0, ny0, nx1, ny1, z + h
        params["tiers"] = tiers
    else:
        along = rng.choice(["X", "Y"])
        span, across = (length, width) if along == "X" else (width, length)
        r = round(rng.uniform(1.5, min(across / 2 - 1.5, height - 1.5 if kind != "groove" else height - 1)), 1)
        c = round(rng.uniform(r + 1.5, across - r - 1.5), 1)
        slot = 0.0
        if kind == "tunnel":
            zc = round(rng.uniform(0, min(r * 0.7, height - r - 1.5)), 1)
        elif kind == "groove":
            # At least 1 mm of material under the groove: deeper, it would split the block in two.
            zc = round(rng.uniform(max(height - r + 0.5, r + 1), max(height - r + 0.5, r + 1, height + r * 0.5)), 1)
        else:
            slot = round(rng.uniform(1, max(1.1, height - r - 2)), 1)
            zc = slot
        through = rng.random() < 0.6
        start, run = (-1.0, span + 2) if through else (round(rng.uniform(-1, span / 3), 1), 0.0)
        if not through:
            run = round(rng.uniform(span / 3, span - start - 1.5), 1)
        base = [start, c, zc] if along == "X" else [c, start, zc]
        d.add("cylinder", "Round", base=[num(v) for v in base], axis=AXES[along], radius=num(r), height=num(run), operation="cut")
        if kind == "arched_slot":
            corner = [start, c - r, -1.0] if along == "X" else [c - r, start, -1.0]
            size = [run, 2 * r] if along == "X" else [2 * r, run]
            d.add("box", "Slot", corner=[num(v) for v in corner], length=num(size[0]), width=num(size[1]), height=num(slot + 1), operation="cut")
        params.update({"along": along, "r": r, "centre": c, "z": zc, "through": through})
    return d, params


def bowl_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A block with curved removal volumes (roadmap 11.3): spherical dimples in one face (a
    removal piece that is a ball cap alone, the `curved_cuts` mechanism), dimples in the floor of
    a rectangular pocket, ball-end blind holes and through holes under a spherical seat (mixed
    pieces, flat or straight walls with a ball cap: the `cells` mechanism), or one dimple across
    an edge of the block. Every ball stays clear of the others and of the block's other faces."""
    length, width, height = (round(rng.uniform(lo, hi), 1) for lo, hi in ((20, 80), (15, 60), (6, 25)))
    d = Design(name)
    d.add("box", "Block", corner=["0", "0", "0"], length=num(length), width=num(width), height=num(height), operation="new_body")
    kind = rng.choice(["dimples", "pocket_dimples", "ball_end_holes", "seated_holes", "edge_dimple"])
    params: dict = {"family": "bowl", "kind": kind, "size": [length, width, height]}
    size = [length, width, height]
    placed: list[tuple[float, float, float]] = []  # (u, v, clearance radius) on the face

    def spot(lo_u: float, hi_u: float, lo_v: float, hi_v: float, clear: float) -> tuple[float, float] | None:
        """A free point in the rectangle, `clear` from every spot taken so far (10 tries)."""
        if lo_u + clear >= hi_u - clear or lo_v + clear >= hi_v - clear:
            return None
        for _ in range(10):
            u, v = round(rng.uniform(lo_u + clear, hi_u - clear), 1), round(rng.uniform(lo_v + clear, hi_v - clear), 1)
            if all((u - pu) ** 2 + (v - pv) ** 2 >= (clear + pc + 1.5) ** 2 for pu, pv, pc in placed):
                placed.append((u, v, clear))
                return u, v
        return None

    if kind == "dimples":
        # Ball caps into one face along a random world axis, from its top or its bottom side.
        axis = rng.choice(["X", "Y", "Z", "Z"])
        k = AXES_INDEX[axis]
        u_axis, v_axis = [i for i in range(3) if i != k]
        top = rng.random() < 0.7
        dimples = []
        for i in range(rng.randint(1, 3)):
            r = round(rng.uniform(1.5, max(1.6, min(size[u_axis], size[v_axis]) / 4)), 1)
            # The cap's depth below the face: at most the ball's radius and 1.5 mm short of the far face.
            cap = round(rng.uniform(0.6, min(r, size[k] - 1.5)), 1)
            if cap < 0.6:
                continue
            ring = (r * r - (r - cap) ** 2) ** 0.5
            at = spot(1.0, size[u_axis] - 1.0, 1.0, size[v_axis] - 1.0, ring)
            if at is None:
                continue
            centre = [0.0, 0.0, 0.0]
            centre[u_axis], centre[v_axis] = at
            centre[k] = round(size[k] + r - cap, 1) if top else round(cap - r, 1)
            d.add("sphere", f"Dimple{i + 1}", center=[num(c) for c in centre], radius=num(r), operation="cut")
            dimples.append({"centre": centre, "r": r, "cap": cap})
        params.update({"axis": axis, "top": top, "dimples": dimples})
    elif kind == "pocket_dimples":
        pl, pw = round(rng.uniform(8, length - 4), 1), round(rng.uniform(8, width - 4), 1)
        px, py = round(rng.uniform(2, length - 2 - pl), 1), round(rng.uniform(2, width - 2 - pw), 1)
        depth = round(rng.uniform(1, max(1.1, height / 2)), 1)
        floor = height - depth
        d.add("box", "Pocket", corner=[num(px), num(py), num(floor)], length=num(pl), width=num(pw), height=num(depth + 1), operation="cut")
        dimples = []
        for i in range(rng.randint(1, 2)):
            r = round(rng.uniform(1.5, max(1.6, min(pl, pw) / 4)), 1)
            cap = round(rng.uniform(0.6, min(r, floor - 1.5)), 1)
            if cap < 0.6 or floor - cap < 1.5:
                continue
            # The ball's centre lies above the floor, inside the pocket: its widest section (the
            # radius itself) must stay clear of the pocket's walls, not only its ring at the floor.
            ring = r
            at = spot(px + 1.0, px + pl - 1.0, py + 1.0, py + pw - 1.0, ring)
            if at is None:
                continue
            centre = [at[0], at[1], round(floor + r - cap, 1)]
            d.add("sphere", f"Dimple{i + 1}", center=[num(c) for c in centre], radius=num(r), operation="cut")
            dimples.append({"centre": centre, "r": r, "cap": cap})
        params.update({"pocket": [px, py, pl, pw, depth], "dimples": dimples})
    elif kind == "ball_end_holes":
        holes = []
        for i in range(rng.randint(1, 3)):
            r = round(rng.uniform(1.0, max(1.1, min(length, width) / 8)), 1)
            # The straight part's depth below the top face; the ball's bottom 1.5 mm above the floor.
            straight = round(rng.uniform(0.5, max(0.6, height - r - 2)), 1)
            if height - straight - r < 1.5:
                continue
            at = spot(1.5, length - 1.5, 1.5, width - 1.5, r)
            if at is None:
                continue
            zc = round(height - straight, 1)
            d.add("cylinder", f"Hole{i + 1}", base=[num(at[0]), num(at[1]), num(zc)], axis=[0.0, 0.0, 1.0], radius=num(r),
                  height=num(straight + 1), operation="cut")
            d.add("sphere", f"Hole{i + 1}End", center=[num(at[0]), num(at[1]), num(zc)], radius=num(r), operation="cut")
            holes.append({"at": list(at), "r": r, "straight": straight})
        params["holes"] = holes
    elif kind == "seated_holes":
        holes = []
        for i in range(rng.randint(1, 3)):
            r = round(rng.uniform(1.0, max(1.1, min(length, width) / 10)), 1)
            # A ball centred above the top face whose cap is wider than the hole: a spherical seat.
            seat = round(rng.uniform(r + 0.8, 2.5 * r + 1), 1)
            lift = round(rng.uniform(0, seat * 0.6), 1)
            cap = seat - lift
            if cap > height - 1.5:
                continue
            ring = (seat * seat - lift * lift) ** 0.5
            if ring <= r + 0.3:
                continue
            at = spot(1.5, length - 1.5, 1.5, width - 1.5, ring)
            if at is None:
                continue
            d.add("cylinder", f"Hole{i + 1}", base=[num(at[0]), num(at[1]), "-1"], axis=[0.0, 0.0, 1.0], radius=num(r), height=num(height + 2),
                  operation="cut")
            d.add("sphere", f"Hole{i + 1}Seat", center=[num(at[0]), num(at[1]), num(height + lift)], radius=num(seat), operation="cut")
            holes.append({"at": list(at), "r": r, "seat": seat, "lift": lift})
        params["holes"] = holes
    else:
        # One ball centred on a block edge parallel to a random axis, at a random point along it.
        axis = rng.choice(["X", "Y", "Z"])
        k = AXES_INDEX[axis]
        u_axis, v_axis = [i for i in range(3) if i != k]
        r = round(rng.uniform(1.5, max(1.6, min(size[u_axis], size[v_axis]) / 3 - 1)), 1)
        if size[k] < 2 * r + 3:
            r = round(max(1.0, (size[k] - 3) / 2), 1)
        centre = [0.0, 0.0, 0.0]
        centre[k] = round(rng.uniform(r + 1.5, size[k] - r - 1.5), 1)
        centre[u_axis] = rng.choice([0.0, size[u_axis]])
        centre[v_axis] = rng.choice([0.0, size[v_axis]])
        d.add("sphere", "Corner", center=[num(c) for c in centre], radius=num(r), operation="cut")
        params.update({"axis": axis, "centre": centre, "r": r})
    if len(d.features) == 1 or not any(f["type"] == "sphere" for f in d.features):
        # Every candidate was skipped: a plain block is no bowl. Draw again (deterministic: the
        # same generator goes on).
        return bowl_part(rng, name)
    return d, params


def rim_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A block with windows and pockets side by side, sharp or rounded vertical corners, and a
    round or a chamfer of its own size (or none) on every horizontal rim: the outline's top and
    bottom edge, each opening's mouth (a window's both ends) and each pocket's floor."""
    cells = rng.randint(1, 3)
    width, height = round(rng.uniform(18, 50), 1), round(rng.uniform(8, 30), 1)
    pitch, wall = round(rng.uniform(14, 35), 1), round(rng.uniform(2.5, 4), 1)
    length = round(cells * pitch + wall, 1)
    d = Design(name)
    d.add("box", "Block", corner=["0", "0", "0"], length=num(length), width=num(width), height=num(height), operation="new_body")
    loops = []  # (name, x0, y0, x1, y1, corner radius, level, room for a treatment)
    room = wall / 2 - 0.2
    corner = round(rng.uniform(1, 5), 1) if rng.random() < 0.6 else 0.0
    loops += [("OutlineTop", 0.0, 0.0, length, width, corner, height, room), ("OutlineBottom", 0.0, 0.0, length, width, corner, 0.0, room)]
    uprights = [("Outline", 0.0, 0.0, length, width, corner, height / 2)]
    openings = []
    for i in range(cells):
        x0, x1 = round(wall + i * pitch, 1), round((i + 1) * pitch, 1)
        y0, y1 = wall, round(width - wall, 1)
        window = rng.random() < 0.3
        floor = 0.0 if window else round(rng.uniform(1.5, height / 2), 1)
        start = -1.0 if window else floor
        d.add("box", f"Opening{i + 1}", corner=[num(x0), num(y0), num(start)], length=num(x1 - x0), width=num(y1 - y0),
              height=num(height + 1 - start), operation="cut")
        r = round(rng.uniform(1, min(4.0, (x1 - x0) / 3)), 1) if rng.random() < 0.6 else 0.0
        uprights.append((f"Opening{i + 1}", x0, y0, x1, y1, r, (floor + height) / 2))
        loops.append((f"Mouth{i + 1}", x0, y0, x1, y1, r, height, room))
        loops.append((f"{'Under' if window else 'Floor'}{i + 1}", x0, y0, x1, y1, r, floor, room if window else min(height - floor, x1 - x0) / 4))
        openings.append([x0, y0, x1, y1, r, floor])
    for label, x0, y0, x1, y1, r, z in uprights:
        if r > 0:
            d.add("fillet", f"{label}Corners", edge_names=[], edges=[[x, y, round(z, 4)] for x in (x0, x1) for y in (y0, y1)], radius=num(r))
    treatments = []
    for label, x0, y0, x1, y1, r, z, limit in loops:
        if rng.random() < 0.45:
            continue
        # Round a rounded corner a treatment is at most as deep as the corner (often just as deep).
        most = min(limit, r) if r > 0 else limit
        if most < 0.4:
            continue
        size = round(most - 0.049, 1) if rng.random() < 0.3 else round(rng.uniform(0.4, most), 1)
        kind = rng.choice(["fillet", "chamfer"])
        xm, ym = (x0 + x1) / 2, (y0 + y1) / 2
        edges = [[xm, y0, z], [xm, y1, z], [x0, ym, z], [x1, ym, z]]
        if r > 0:
            k = r * (1 - 0.5**0.5)
            edges += [[x, y, z] for x in (x0 + k, x1 - k) for y in (y0 + k, y1 - k)]
        extra = {"radius": num(size)} if kind == "fillet" else {"distance": num(size)}
        d.add(kind, label, edge_names=[], edges=[[float(round(c, 4)) for c in e] for e in edges], **extra)
        treatments.append([label, kind, size])
    if not treatments:
        return rim_part(rng, name)
    return d, {"family": "rim", "size": [length, width, height], "corner": corner, "openings": openings, "treatments": treatments}


def layers_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A part whose section along one axis changes only from layer to layer: a rack (a base with
    teeth side by side, some topped by another, some slotted) or a clip (bars and round ends
    of one height, less round and square openings)."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3
    made = 0

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def block(lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        nonlocal made
        made += 1
        length, width, height = place(*size)
        d.add("box", f"Block{made}", corner=[num(c) for c in place(*lo)], length=num(length), width=num(width), height=num(height),
              operation=operation)

    def round_(centre: tuple[float, float], from_: float, height: float, r: float, operation: str) -> None:
        nonlocal made
        made += 1
        d.add("cylinder", f"Round{made}", base=[num(c) for c in place(*centre, from_)], axis=place(0.0, 0.0, 1.0), radius=num(r),
              height=num(height), operation=operation)

    kind = rng.choice(["rack", "clip"])
    params: dict = {"family": "layers", "kind": kind, "axis": "XYZ"[axis], "rows": rng.random() < 0.5}
    if kind == "rack":
        teeth = rng.randint(2, 5)
        pitch, width, base = round(rng.uniform(8, 16), 1), round(rng.uniform(12, 40), 1), round(rng.uniform(2, 8), 1)
        block((0.0, 0.0, 0.0), (teeth * pitch, width, base), "new_body")
        params.update({"pitch": pitch, "width": width, "base": base, "teeth": []})
        for k in range(teeth):
            height = round(rng.uniform(3, 15), 1) if rng.random() < 0.5 else 10.0
            middle, thick = round((k + 0.5) * pitch, 1), round(rng.uniform(2.5, pitch - 2.5), 1)
            shape = rng.choice(["block", "post", "rounded", "topped", "slotted"])
            if shape == "post":
                round_((middle, width / 2), base, height, thick / 2, "join")
            else:
                lo, run = round(middle - thick / 2, 1), round(rng.uniform(6, width - 2), 1)
                block((lo, 1.0, base), (thick, run, height), "join")
                if shape == "rounded":
                    # A round end as wide as the tooth is thick.
                    round_((lo + thick / 2, 1.0 + run), base, height, thick / 2, "join") if run + thick / 2 < width - 1.5 else None
                elif shape == "topped":
                    block((lo, 1.0, base + height), (thick, round(run / 2, 1), 2.5), "join")
                elif shape == "slotted":
                    block((lo - 0.5, round(1.0 + run / 3, 1), base + 1.5), (thick + 1.0, round(run / 4, 1), height), "cut")
            params["teeth"].append([shape, thick, height])
    else:
        height, r = round(rng.uniform(4, 25), 1), round(rng.uniform(3, 8), 1)
        length, gap = round(rng.uniform(15, 50), 1), round(rng.uniform(2, 10), 1)
        # Two bars with round free ends, joined by a round or a square back.
        outer = round(r + gap / 2 + r, 1)
        block((0.0, -outer, 0.0), (length, 2 * outer, height), "new_body")
        round_((0.0, 0.0), 0.0, height, outer, "join")
        block((0.0, round(-gap / 2, 1), -1.0), (length + 20.0, round(gap / 2, 1) + round(gap / 2, 1), height + 2.0), "cut")
        round_((0.0, 0.0), -1.0, height + 2.0, round(gap / 2, 1), "cut")
        ends = rng.random() < 0.7
        if ends:
            middle = round((outer + round(gap / 2, 1)) / 2, 1)
            round_((length, middle), 0.0, height, round(middle - gap / 2 - 0.2, 1), "join")
        openings = rng.randint(0, 2)
        for k in range(openings):
            at = (round(length * (0.3 + 0.35 * k), 1), round(-(outer + gap / 2) / 2, 1))
            if rng.random() < 0.5:
                round_(at, -1.0, height + 2.0, round(r / 3, 1), "cut")
            else:
                block((at[0], at[1] - 1.0, -1.0), (round(r / 2, 1), 2.0, height + 2.0), "cut")
        params.update({"height": height, "bar": r, "length": length, "gap": gap, "ends": ends, "openings": openings})
    return d, params


def sided_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A part in layers with something cut in from the side: a base plate along a random axis with
    upright ribs, bores and rounded slots through the ribs or into the base's edge, ribs with bevelled
    ends or braces, and holes in the base with a countersink or a drill's tip."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3
    made = 0

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def exprs(at: tuple[float, float, float]) -> list[str]:
        return [num(round(c, 4)) for c in place(*at)]

    def block(lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        nonlocal made
        made += 1
        length, width, height = exprs(size)
        d.add("box", f"Block{made}", corner=exprs(lo), length=length, width=width, height=height, operation=operation)

    def bore(from_: tuple[float, float, float], along: tuple[float, float, float], r: float, length: float) -> None:
        nonlocal made
        made += 1
        d.add("cylinder", f"Round{made}", base=exprs(from_), axis=place(*along), radius=num(r), height=num(length), operation="cut")

    ribs = rng.randint(1, 3)
    pitch, width, base = round(rng.uniform(16, 30), 1), round(rng.uniform(24, 60), 1), round(rng.uniform(4, 9), 1)
    block((0.0, 0.0, 0.0), (ribs * pitch, width, base), "new_body")
    params: dict = {"family": "sided", "axis": "XYZ"[axis], "pitch": pitch, "width": width, "base": base, "ribs": [], "holes": [],
                    "rows": False}
    for k in range(ribs):
        height, thick = round(rng.uniform(14, 30), 1), round(rng.uniform(2.5, 5), 1)
        lo, run = round((k + 0.5) * pitch - thick / 2, 1), round(rng.uniform(16, width - 4), 1)
        block((lo, 2.0, base), (thick, run, height), "join")
        what = rng.choice(["bore", "slot", "two", "bevel", "bevel", "brace", "plain"])
        middle, up, r = 2.0 + run / 2, round(base + height / 2, 1), round(rng.uniform(1.2, 4), 1)
        across, start = (1.0, 0.0, 0.0), lo - 1.0
        if what == "bore":
            bore((start, middle, up), across, r, thick + 2.0)
        elif what == "two":
            bore((start, 2.0 + run / 4, up), across, min(r, 3.0), thick + 2.0)
            bore((start, 2.0 + 3 * run / 4, up + 1.5), across, 1.5, thick + 2.0)
        elif what == "slot":
            half = round(rng.uniform(1, run / 2 - r - 1), 1) if run / 2 - r - 1 > 1 else 1.0
            r = min(r, round(run / 2 - half - 1, 1))
            bore((start, middle - half, up), across, r, thick + 2.0)
            bore((start, middle + half, up), across, r, thick + 2.0)
            block((start, middle - half, up - r), (thick + 2.0, 2 * half, 2 * r), "cut")
        elif what == "bevel":
            size, other = round(rng.uniform(3, 10), 1), round(rng.uniform(3, 10), 1)
            edge = place(lo + thick / 2, 2.0 + run, base + height)
            d.add("chamfer", f"Bevel{k + 1}", edge_names=[], edges=[[round(c, 4) for c in edge]], distance=num(size),
                  **({"distance2": num(other)} if rng.random() < 0.5 else {}))
        elif what == "brace":
            # A brace beside the rib: a block with its outer upper edge cut off right down to the base.
            leg = round(rng.uniform(4, (pitch - thick) / 2 - 1), 1)
            at = round(rng.uniform(3, run - 3), 1)
            block((lo + thick, at, base), (leg, 3.0, leg), "join")
            edge = place(lo + thick + leg, at + 1.5, base + leg)
            d.add("chamfer", f"Brace{k + 1}", edge_names=[], edges=[[round(c, 4) for c in edge]], distance=num(round(leg - 0.2, 1)))
        params["ribs"].append([what, thick, height, run, r])
        if rng.random() < 0.6:
            # A hole beside the rib, most right through with a countersink.
            r = round(rng.uniform(1, 2), 1)
            at = (round(k * pitch + 3.6, 1), round(rng.uniform(5, width - 5), 1))
            deep = round(rng.uniform(0.5, 1.4), 1) if rng.random() < 0.75 else 0.0
            if not deep:
                # Drilled part of the way, with the drill's tip at its end.
                tip, end = round(0.6 * r, 2), round(rng.uniform(1.5, 2.5), 1)
                bore((*at, base + 1.0), (0.0, 0.0, -1.0), r, round(base + 1.0 - end, 4))
                made += 1
                d.add("cone", f"Tip{made}", base=exprs((*at, end)), axis=place(0.0, 0.0, -1.0), radius=num(r), top_radius=num(0.0),
                      height=num(tip), operation="cut")
                params["holes"].append([*at, r, "drilled"])
                continue
            bore((*at, -1.0), (0.0, 0.0, 1.0), r, base + 2.0)
            made += 1
            d.add("cone", f"Sink{made}", base=exprs((*at, base)), axis=place(0.0, 0.0, -1.0), radius=num(r + deep), top_radius=num(r),
                  height=num(deep), operation="cut")
            params["holes"].append([*at, r, deep])
    if rng.random() < 0.4:
        r = round(rng.uniform(0.8, base / 2 - 0.8), 1)
        deep = round(rng.uniform(4, 12), 1)
        bore((round(pitch / 2, 1), -1.0, base / 2), (0.0, 1.0, 0.0), r, deep)
        params["edge_bore"] = [r, deep]
    return d, params


def skewed_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """An upright arm at a random angle on a base plate along a random axis, with one to three shapes
    cut square through the arm."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3
    angle = math.radians(rng.uniform(8, 82))
    c, s = math.cos(angle), math.sin(angle)

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def sketch(label: str, plane: dict, corners: list[tuple[float, float]], bulge: float) -> int:
        """A closed outline of lines; with `bulge` its first side is an arc standing out by that."""
        points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
        points += [{"id": f"p{i + 1}", "pos": list(q), "fixed": True} for i, q in enumerate(corners)]
        n = len(corners)
        curves: list[dict] = []
        for i in range(n):
            a, b = i + 1, (i + 1) % n + 1
            if i == 0 and bulge:
                (ax, ay), (bx, by) = corners[0], corners[1]
                half = math.hypot(bx - ax, by - ay) / 2
                back = (half * half - bulge * bulge) / (2 * bulge)
                nx, ny = -(by - ay) / (2 * half), (bx - ax) / (2 * half)
                points.append({"id": f"p{n + 1}", "pos": [(ax + bx) / 2 + nx * back, (ay + by) / 2 + ny * back], "fixed": True})
                curves.append({"type": "arc", "id": "a1", "c": n + 1, "a": a, "b": b, "construction": False})
            else:
                curves.append({"type": "line", "id": f"l{i + 1}", "a": a, "b": b, "construction": False})
        d.add("sketch", label, plane={"type": "custom", "plane": plane},
              sketch={"points": points, "curves": curves, "constraints": [], "links": [],
                      "counters": {"a": 1, "l": n, "p": n + 1}})
        return len(d.features)

    def extrude(label: str, of: int, start: float, length: float, operation: str) -> None:
        d.add("extrude", label, sketch=of, profiles={"type": "all"}, operation=operation,
              extent={"distance": f"{length:g}", "convention": "total_distance", "direction": "positive", "start_offset": f"{start:g}"})

    long, thick = round(rng.uniform(30, 70), 1), round(rng.uniform(3, 9), 1)
    base, height = round(rng.uniform(3, 8), 1), round(rng.uniform(16, 40), 1)
    # The arm lies along (c, s), its profile's X; its own thickness along (-s, c) from 0.
    flat = {"origin": [0.0, 0.0, 0.0], "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 1.0, 0.0)}
    arm = [(0.0, 0.0), (long * c, long * s), (long * c - thick * s, long * s + thick * c), (-thick * s, thick * c)]
    if rng.random() < 0.7:
        lo_u, hi_u, hi_v = -thick * s - 4.0, long * c + 4.0, long * s + thick * c + 4.0
        plate = sketch("PlateSketch", flat, [(lo_u, -4.0), (hi_u, -4.0), (hi_u, hi_v), (lo_u, hi_v)], 0.0)
        extrude("Plate", plate, 0.0, base, "new_body")
    else:
        base = 0.0
    extrude("Arm", sketch("ArmSketch", flat, arm, 0.0), base, height, "join" if base else "new_body")
    # Sketch X along the arm and Y up: the normal is (s, -c), out of the arm at its thickness 0.
    upright = {"origin": [0.0, 0.0, 0.0], "x_dir": place(c, s, 0.0), "y_dir": place(0.0, 0.0, 1.0)}
    params: dict = {"family": "skewed", "axis": "XYZ"[axis], "angle": round(math.degrees(angle), 2), "arm": [long, thick, height],
                    "base": base, "cuts": []}
    slots = rng.randint(1, 3)
    pitch = long / slots
    for k in range(slots):
        what = rng.choice(["window", "window", "groove", "corner"] if k == slots - 1 else ["window", "groove"])
        middle, wide = (k + 0.5) * pitch, round(rng.uniform(0.3, 0.7) * pitch, 1)
        low, high = base + rng.uniform(0.2, 0.4) * height, base + rng.uniform(0.6, 0.8) * height
        slope = rng.uniform(0.1, 0.35) * wide
        top = base + height
        if what == "window":
            ring = [(middle - wide / 2, low), (middle + wide / 2, low), (middle + wide / 2 - slope, high), (middle - wide / 2 + slope, high)]
        elif what == "groove":
            ring = [(middle - wide / 2 + slope, low), (middle + wide / 2 - slope, low), (middle + wide / 2, top + 1.0), (middle - wide / 2, top + 1.0)]
        else:
            ring = [(long - wide, top + 1.0), (long + 1.0, low), (long + 1.0, top + 1.0)]
        bulge = round(rng.uniform(0.08, 0.2) * wide, 2) if what != "corner" and rng.random() < 0.5 else 0.0
        ring = [(round(x, 3), round(y, 3)) for x, y in ring]
        extrude(f"Cut{k + 1}", sketch(f"Cut{k + 1}Sketch", upright, ring, bulge), -thick - 1.0, thick + 2.0, "cut")
        params["cuts"].append([what, wide, bulge])
    return d, params


def tapered_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A part in layers along a random axis with walls leaning all along an outline or part of it: a base
    whose upper edges are bevelled in part, and drafted bosses, pockets, stacked feet and windows on it."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def extrude(label: str, corners: list[tuple[float, float]], r: float, start: float, length: float, operation: str,
                taper: float = 0.0) -> None:
        """Extrudes a convex outline, with `r` its corners rounded, tapered by `taper` degrees."""
        n = len(corners)
        points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
        curves: list[dict] = []

        def point(p: tuple[float, float]) -> int:
            points.append({"id": f"p{len(points)}", "pos": [p[0], p[1]], "fixed": True})
            return len(points) - 1

        ends = []
        for i, (x, y) in enumerate(corners):
            (ax, ay), (bx, by) = corners[i - 1], corners[(i + 1) % n]
            la, lb = math.hypot(ax - x, ay - y), math.hypot(bx - x, by - y)
            (ux, uy), (wx, wy) = ((ax - x) / la, (ay - y) / la), ((bx - x) / lb, (by - y) / lb)
            if not r:
                k = point((x, y))
                ends.append((k, k))
                continue
            half = math.acos(max(-1.0, min(1.0, ux * wx + uy * wy))) / 2
            back, out = r / math.tan(half), r / math.sin(half)
            mx, my = ux + wx, uy + wy
            m = math.hypot(mx, my)
            a, b = point((x + ux * back, y + uy * back)), point((x + wx * back, y + wy * back))
            centre = point((x + mx / m * out, y + my / m * out))
            curves.append({"type": "arc", "id": f"a{i + 1}", "c": centre, "a": a, "b": b, "construction": False})
            ends.append((a, b))
        for i in range(n):
            curves.append({"type": "line", "id": f"l{i + 1}", "a": ends[i][1], "b": ends[(i + 1) % n][0], "construction": False})
        d.add("sketch", f"{label}Sketch",
              plane={"type": "custom", "plane": {"origin": [0.0, 0.0, 0.0], "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 1.0, 0.0)}},
              sketch={"points": points, "curves": curves, "constraints": [], "links": [],
                      "counters": {"a": n, "l": n, "p": len(points) - 1}})
        extent = {"distance": f"{length:g}", "convention": "total_distance", "direction": "positive", "start_offset": f"{start:g}"}
        if taper:
            extent["taper"] = f"{taper:g} deg"
        d.add("extrude", label, sketch=len(d.features), profiles={"type": "all"}, operation=operation, extent=extent)

    def outline(cx: float, cy: float, size: float) -> tuple[list[tuple[float, float]], float]:
        """A rectangle, a turned one, a hexagon or a trapezium about (cx, cy), and its corners' radius."""
        what = rng.choice(["rectangle", "rectangle", "turned", "hexagon", "trapezium"])
        w, h = size, round(rng.uniform(0.6, 1.0) * size, 1)
        if what == "hexagon":
            turn = rng.uniform(0, 1)
            ring = [(cx + size / 2 * math.cos(turn + k * math.pi / 3), cy + size / 2 * math.sin(turn + k * math.pi / 3)) for k in range(6)]
        else:
            lean = round(rng.uniform(1, 0.2 * w), 1) if what == "trapezium" else 0.0
            turn = rng.uniform(0.1, 1.4) if what == "turned" else 0.0
            c, s = math.cos(turn), math.sin(turn)
            flat = [(-w / 2, -h / 2), (w / 2, -h / 2), (w / 2 - lean, h / 2), (-w / 2 + lean, h / 2)]
            ring = [(cx + x * c - y * s, cy + x * s + y * c) for x, y in flat]
        return ring, round(rng.uniform(0.1, 0.25) * size, 1) if rng.random() < 0.5 else 0.0

    cells = rng.randint(1, 3)
    pitch, base = round(rng.uniform(20, 34), 1), round(rng.uniform(4, 9), 1)
    length = round(cells * pitch, 1)
    r = round(rng.uniform(2, 5), 1) if rng.random() < 0.5 else 0.0
    extrude("Base", [(0.0, 0.0), (length, 0.0), (length, pitch), (0.0, pitch)], r, 0.0, base, "new_body")
    params: dict = {"family": "tapered", "axis": "XYZ"[axis], "length": length, "pitch": pitch, "base": base, "r": r, "edges": [], "cells": []}
    for k in range(cells):
        size = round(rng.uniform(0.45, 0.6) * pitch, 1)
        ring, round_ = outline((k + 0.5) * pitch, pitch / 2, size)
        angle = rng.choice([45.0, 30.0, round(rng.uniform(1, 12), 1), round(rng.uniform(1, 12), 1)])
        # No taper runs an outline to a point: at most a sixth of its size on either side, and less than its corners' radius.
        most = min(size / 6, 0.8 * round_ or size) / math.tan(math.radians(angle))
        what = rng.choice(["boss", "boss", "pocket", "window", "foot", "plain"])
        if what == "boss":
            tall = round(min(most, rng.uniform(3, 14)), 1)
            extrude(f"Boss{k + 1}", ring, round_, base, tall, "join", -angle)
        elif what == "pocket":
            deep = round(min(most, rng.uniform(0.4, 0.7) * base), 1)
            extrude(f"Pocket{k + 1}", ring, round_, round(base - deep, 1), deep, "cut", angle)
        elif what == "window":
            angle = round(rng.uniform(1, 12), 1)
            extrude(f"Window{k + 1}", ring, round_, 0.0, base, "cut", rng.choice([-1, 1]) * min(angle, 6.0))
        elif what == "foot":
            low, straight = round(min(most, rng.uniform(1, 4)), 1), round(rng.uniform(1, 6), 1)
            extrude(f"Foot{k + 1}", ring, round_, base, straight, "join")
            extrude(f"Top{k + 1}", ring, round_, round(base + straight, 1), low, "join", -angle)
        else:
            extrude(f"Boss{k + 1}", ring, round_, base, round(rng.uniform(3, 14), 1), "join")
        params["cells"].append([what, len(ring), size, round_, angle])
    if rng.random() < 0.6:
        # With rounded corners the bevel runs on along the whole edge by itself.
        spots = [(length / 2, 0.0), (length, pitch / 2), (length / 2, pitch), (0.0, pitch / 2)]
        chosen = spots[:1] if r else rng.sample(spots, rng.randint(1, 3))
        width = round(min(rng.uniform(0.5, 2.0), 0.8 * r or 2.0), 1)
        d.add("chamfer", "Bevel", edge_names=[], edges=[[round(c, 4) for c in place(*at, base)] for at in chosen], distance=num(width))
        params["edges"] = [width, len(chosen)]
    return d, params


def ledge_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A base with a higher block across one end or a round one on its front edge, and a round or a chamfer along
    some of the base's upper edges, which ends where they run into the block."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = round(at_u, 4), round(at_v, 4), round(at_w, 4)
        return p

    def prism(label: str, corners: list[tuple[float, float]], start: float, length: float, operation: str) -> None:
        points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
        points += [{"id": f"p{i + 1}", "pos": [x, y], "fixed": True} for i, (x, y) in enumerate(corners)]
        n = len(corners)
        curves = [{"type": "line", "id": f"l{i + 1}", "a": i + 1, "b": (i + 1) % n + 1, "construction": False} for i in range(n)]
        d.add("sketch", f"{label}Sketch",
              plane={"type": "custom", "plane": {"origin": [0.0, 0.0, 0.0], "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 1.0, 0.0)}},
              sketch={"points": points, "curves": curves, "constraints": [], "links": [], "counters": {"l": n, "p": n}})
        d.add("extrude", label, sketch=len(d.features), profiles={"type": "all"}, operation=operation,
              extent={"distance": f"{length:g}", "convention": "total_distance", "direction": "positive", "start_offset": f"{start:g}"})

    length, width, base = round(rng.uniform(25, 60), 1), round(rng.uniform(14, 40), 1), round(rng.uniform(4, 12), 1)
    tall = round(rng.uniform(3, 20), 1)
    prism("Base", [(0.0, 0.0), (length, 0.0), (length, width), (0.0, width)], 0.0, base, "new_body")
    what = rng.choice(["square", "square", "slanted", "slanted", "round", "middle"])
    # Each upper edge of the base as the points its free stretches are picked at: the front, the left and the back one.
    left = place(0.0, width / 2, base)
    if what in ("square", "slanted"):
        at = round(rng.uniform(0.35, 0.7) * length, 1)
        lean = round(rng.uniform(-0.25, 0.25) * length, 1) if what == "slanted" else 0.0
        prism("Block", [(at, 0.0), (length, 0.0), (length, width), (at + lean, width)], 0.0, base + tall, "join")
        edges = {"front": [place(at / 2, 0.0, base)], "left": [left], "back": [place((at + lean) / 2, width, base)]}
    elif what == "round":
        r = round(rng.uniform(0.15, 0.3) * min(length, width * 1.5), 1)
        at = round(rng.uniform(0.4, 0.6) * length, 1)
        d.add("cylinder", "Block", base=[num(c) for c in place(at, round(rng.uniform(-0.3, 0.6) * r, 1), 0.0)], axis=place(0.0, 0.0, 1.0),
              radius=num(r), height=num(base + tall), operation="join")
        edges = {"front": [place((at - r) / 2, 0.0, base), place((at + r + length) / 2, 0.0, base)], "left": [left],
                 "back": [place(length / 2, width, base)]}
    else:
        lo, hi = round(rng.uniform(0.25, 0.4) * length, 1), round(rng.uniform(0.6, 0.75) * length, 1)
        prism("Block", [(lo, 0.0), (hi, 0.0), (hi, width), (lo, width)], 0.0, base + tall, "join")
        edges = {side: [place(lo / 2, y, base), place((hi + length) / 2, y, base)] for side, y in (("front", 0.0), ("back", width))}
        edges["left"] = [left]
    corner = round(rng.uniform(1.5, 5), 1) if rng.random() < 0.4 else 0.0
    if corner:
        d.add("fillet", "Corners", edge_names=[], edges=[place(0.0, y, base / 2) for y in (0.0, width)], radius=num(corner))
    chosen = rng.choice([["front"], ["back", "front"], ["back", "front", "left"], ["front", "left"], ["front"]])
    if corner:
        # A treatment follows a rounded corner to the next edges by itself.
        chosen = ["back", "front", "left"]
    size = round(rng.uniform(0.4, min(3.0, base - 1, 0.9 * corner or 3.0)), 1)
    kind = rng.choice(["fillet", "chamfer", "chamfer"])
    picks = [p for side in chosen for p in edges[side]]
    if corner:
        k = corner * (1 - 0.5**0.5)
        picks += [place(k, y, base) for y in (k, width - k)]
    d.add(kind, "Rim", edge_names=[], edges=picks, **{"radius" if kind == "fillet" else "distance": num(size)})
    return d, {"family": "ledge", "axis": "XYZ"[axis], "size": [length, width, base], "block": [what, tall], "corner": corner,
               "rim": [kind, size, chosen]}


def crossed_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A plate with a round or a chamfer all along its upper edges, sometimes its lower ones too, and only then cut: slots
    across it, notches and round bites in its sides, so that the treated edges are left in pieces."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = round(at_u, 4), round(at_v, 4), round(at_w, 4)
        return p

    def prism(label: str, corners: list[tuple[float, float]], start: float, length: float, operation: str) -> None:
        points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
        points += [{"id": f"p{i + 1}", "pos": [x, y], "fixed": True} for i, (x, y) in enumerate(corners)]
        n = len(corners)
        curves = [{"type": "line", "id": f"l{i + 1}", "a": i + 1, "b": (i + 1) % n + 1, "construction": False} for i in range(n)]
        d.add("sketch", f"{label}Sketch",
              plane={"type": "custom", "plane": {"origin": [0.0, 0.0, 0.0], "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 1.0, 0.0)}},
              sketch={"points": points, "curves": curves, "constraints": [], "links": [], "counters": {"l": n, "p": n}})
        d.add("extrude", label, sketch=len(d.features), profiles={"type": "all"}, operation=operation,
              extent={"distance": f"{length:g}", "convention": "total_distance", "direction": "positive", "start_offset": f"{start:g}"})

    def cylinder(label: str, x: float, y: float, start: float, r: float, height: float, operation: str) -> None:
        d.add("cylinder", label, base=[num(c) for c in place(x, y, start)], axis=place(0.0, 0.0, 1.0), radius=num(r), height=num(height),
              operation=operation)

    length, width, tall = round(rng.uniform(30, 70), 1), round(rng.uniform(20, 45), 1), round(rng.uniform(5, 14), 1)
    size = round(rng.uniform(0.4, min(2.5, tall / 3)), 1)
    what = rng.choice(["rectangle", "rounded", "angle", "disc"])
    if what == "disc":
        length = width
        cylinder("Base", width / 2, width / 2, 0.0, width / 2, tall, "new_body")
        edges = [(0.0, width / 2)]
    elif what == "angle":
        a, b = round(rng.uniform(0.35, 0.65) * length, 1), round(rng.uniform(0.35, 0.65) * width, 1)
        corners = [(0.0, 0.0), (length, 0.0), (length, b), (a, b), (a, width), (0.0, width)]
        prism("Base", corners, 0.0, tall, "new_body")
        edges = [((p[0] + q[0]) / 2, (p[1] + q[1]) / 2) for p, q in zip(corners, corners[1:] + corners[:1])]
    else:
        prism("Base", [(0.0, 0.0), (length, 0.0), (length, width), (0.0, width)], 0.0, tall, "new_body")
        edges = [(length / 2, 0.0), (length, width / 2), (length / 2, width), (0.0, width / 2)]
        if what == "rounded":
            r = round(rng.uniform(size + 0.5, 0.35 * width), 1)
            d.add("fillet", "Corners", edge_names=[], edges=[place(x, y, tall / 2) for x in (0.0, length) for y in (0.0, width)], radius=num(r))
            k = r * (1 - 0.5**0.5)
            edges += [(x, y) for x in (k, length - k) for y in (k, width - k)]
    kind = rng.choice(["fillet", "chamfer"])
    ends = rng.choice([[tall], [tall], [0.0, tall]])
    d.add(kind, "Rim", edge_names=[], edges=[place(x, y, h) for h in ends for x, y in edges],
          **{"radius" if kind == "fillet" else "distance": num(size)})
    cuts = []
    # Each cut keeps to its own stretch of the length.
    for i, at in enumerate(rng.sample([0.18, 0.5, 0.82], rng.randint(1, 3))):
        x, wide = at * length, round(rng.uniform(0.08, 0.2) * length, 1)
        x = round(x, 1)
        cut = rng.choice(["slot", "notch", "bite", "slanted"])
        cuts.append(cut)
        lo, hi = x - wide / 2, x + wide / 2
        if cut == "slot":
            deep = round(rng.uniform(size + 0.4, tall - 1.0 - size), 1)
            prism(f"Cut{i + 1}", [(lo, -1.0), (hi, -1.0), (hi, width + 1), (lo, width + 1)], tall - deep, deep + 1, "cut")
        elif cut == "bite":
            cylinder(f"Cut{i + 1}", x, 0.0, -1.0, wide / 2, tall + 2, "cut")
        else:
            far = round(rng.uniform(0.12, 0.3) * width, 1)
            lean = wide * 0.3 if cut == "slanted" else 0.0
            prism(f"Cut{i + 1}", [(lo, -1.0), (hi, -1.0), (hi - lean, far), (lo + lean, far)], -1.0, tall + 2, "cut")
    return d, {"family": "crossed", "axis": "XYZ"[axis], "base": [what, length, width, tall], "rim": [kind, size, len(ends)], "cuts": cuts}


def pinned_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A hinge or snap leaf along a random axis: a plate with upright lugs and turned pins with conical tips
    standing out of the lugs along the axis, with bores or a bevel in the plate beside them."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def exprs(at_u: float, at_v: float, at_w: float) -> list[str]:
        return [num(c) for c in place(at_u, at_v, at_w)]

    def block(label: str, lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        length, width, height = exprs(*size)
        d.add("box", label, corner=exprs(*lo), length=length, width=width, height=height, operation=operation)

    lugs = rng.randint(1, 3)
    r = round(rng.uniform(1.5, 4), 1)
    lug, gap = round(rng.uniform(4, 9), 1), round(rng.uniform(8, 14), 1)
    first = round(rng.uniform(0, 3), 1)
    width, thick = round(rng.uniform(20, 45), 1), round(rng.uniform(2, 4), 1)
    long = round(first + lugs * (lug + gap) + rng.uniform(0, 4), 1)
    up = round(thick + r + rng.uniform(1, 4), 1)
    deep = round(2 * r + rng.uniform(1, 4), 1)
    block("Plate", (0.0, 0.0, 0.0), (thick, width, long), "new_body")
    params: dict = {"family": "pinned", "axis": "XYZ"[axis], "r": r, "pins": [], "plate": [thick, width, long]}
    top = round(up + r + 1.0, 1)
    for k in range(lugs):
        lo = round(first + k * (lug + gap), 1)
        block(f"Lug{k + 1}", (0.0, 0.0, lo), (top, deep, lug), "join")
    for k in range(lugs):
        lo = round(first + k * (lug + gap), 1)
        hi = round(lo + lug, 1)
        # Its neck, tip and end; a socket is cut into the next lug's near face where there is one.
        neck = round(rng.uniform(0.5, 2), 1) if rng.random() < 0.6 else 0.0
        tall = round(rng.uniform(0.4, 1.0) * r, 1)
        end = round(rng.uniform(0.2, 0.7) * r, 1)
        nose = 0.0
        d.add("cone" if not neck else "cylinder", f"Neck{k + 1}" if neck else f"Pin{k + 1}", base=exprs(up, deep / 2, hi), axis=place(0.0, 0.0, 1.0),
              radius=num(r), height=num(neck or tall), operation="join", **({} if neck else {"top_radius": num(end)}))
        if neck:
            d.add("cone", f"Pin{k + 1}", base=exprs(up, deep / 2, hi + neck), axis=place(0.0, 0.0, 1.0), radius=num(r), top_radius=num(end),
                  height=num(tall), operation="join")
        if rng.random() < 0.5:
            nose = round(rng.uniform(0.2, 0.5) * end, 1)
            if nose:
                rim = place(up + end, round(deep / 2, 1), hi + neck + tall)
                d.add("fillet", f"Nose{k + 1}", edge_names=[], edges=[[round(c, 4) for c in rim]], radius=num(nose))
        socket = k + 1 < lugs and rng.random() < 0.6
        if socket:
            d.add("cone", f"Socket{k + 1}", base=exprs(up, deep / 2, hi + gap), axis=place(0.0, 0.0, 1.0), radius=num(r), top_radius=num(end),
                  height=num(min(tall, lug - 1)), operation="cut")
        params["pins"].append([neck, tall, end, nose, socket])
    for k in range(rng.randint(0, 2)):
        # A bore through the plate, most at a pin's height.
        size = round(rng.uniform(1, 3), 1)
        at = round(min(long - size - 1, max(size + 1, first + rng.randrange(lugs) * (lug + gap) + lug + rng.uniform(0, 3))), 1)
        d.add("cylinder", f"Bore{k + 1}", base=exprs(-1.0, round(deep + 4 + k * 7.0, 1), at), axis=place(1.0, 0.0, 0.0), radius=num(size),
              height=num(thick + 2), operation="cut")
    if rng.random() < 0.4:
        # The plate's far edge, all along or at one end.
        spot = place(thick, width, long / 2) if rng.random() < 0.5 else place(thick, (deep + width) / 2, long)
        d.add("chamfer", "Bevel", edge_names=[], edges=[[round(c, 4) for c in spot]], distance=num(rng.uniform(0.5, thick - 0.6)))
    return d, params


# Letters as (outline, what it encloses), in a cell 1 wide and 1 high, counter-clockwise; O is a ring.
LETTERS: dict[str, tuple[list[tuple[float, float]], list[tuple[float, float]]]] = {
    "A": ([(0, 0), (0.22, 0), (0.32, 0.3), (0.68, 0.3), (0.78, 0), (1, 0), (0.62, 1), (0.38, 1)], [(0.39, 0.48), (0.61, 0.48), (0.5, 0.84)]),
    "D": ([(0, 0), (0.65, 0), (1, 0.3), (1, 0.7), (0.65, 1), (0, 1)], [(0.22, 0.2), (0.6, 0.2), (0.78, 0.36), (0.78, 0.64), (0.6, 0.8), (0.22, 0.8)]),
    "E": ([(0, 0), (0.9, 0), (0.9, 0.2), (0.22, 0.2), (0.22, 0.4), (0.75, 0.4), (0.75, 0.6), (0.22, 0.6), (0.22, 0.8), (0.9, 0.8), (0.9, 1), (0, 1)], []),
    "L": ([(0, 0), (0.85, 0), (0.85, 0.2), (0.22, 0.2), (0.22, 1), (0, 1)], []),
    "O": ([], []),
    "P": ([(0, 0), (0.22, 0), (0.22, 0.4), (0.9, 0.4), (0.9, 1), (0, 1)], [(0.22, 0.58), (0.68, 0.58), (0.68, 0.82), (0.22, 0.82)]),
    "T": ([(0.39, 0), (0.61, 0), (0.61, 0.8), (1, 0.8), (1, 1), (0, 1), (0, 0.8), (0.39, 0.8)], []),
    "V": ([(0.39, 0), (0.61, 0), (1, 1), (0.77, 1), (0.5, 0.28), (0.23, 1), (0, 1)], []),
}


def engraved_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A stepped block along a random axis with a word cut a little way into one of its walls or into two
    that stand square to each other."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def block(label: str, lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        length, width, height = (num(c) for c in place(*size))
        d.add("box", label, corner=[num(c) for c in place(*lo)], length=length, width=width, height=height, operation=operation)

    size = round(rng.uniform(5, 14), 1)
    words = [[rng.choice("ADELOPTV") for _ in range(rng.randint(1, 4))] for _ in range(rng.randint(1, 2))]
    pitch = 1.25 * size
    long = round(max(map(len, words)) * pitch + rng.uniform(4, 12), 1)
    deep = round(max(rng.uniform(15, 35), (len(words[1]) * pitch + 6.0) if len(words) > 1 else 0.0), 1)
    height = round(size + rng.uniform(4, 12), 1)
    cut = round(rng.uniform(0.3, 1.5), 1)
    block("Block", (0.0, 0.0, 0.0), (long, deep, height), "new_body")
    step = round(rng.uniform(2, 8), 1)
    if rng.random() < 0.7:
        block("Step", (4.0, round(deep / 3, 1), height), (long - 9.0, round(deep / 3, 1), step), "join")
    else:
        step = 0.0
    if rng.random() < 0.5:
        d.add("cylinder", "Bore", base=[num(c) for c in place(long / 2, deep / 2, -1.0)], axis=place(0.0, 0.0, 1.0),
              radius=num(rng.uniform(1.5, 2.4)), height=num(height + step + 2), operation="cut")
    if rng.random() < 0.6:
        # The two corners away from the words rounded.
        edges = [[round(c, 4) for c in place(long, at, height / 2)] for at in (0.0, deep)]
        d.add("fillet", "Corners", edge_names=[], edges=edges, radius=num(rng.uniform(1.5, 3.5)))
    low = round(rng.uniform(1.5, height - size - 1.5), 1)
    for side, word in enumerate(words):
        # Sketch X along the wall, read from outside, and Y up: the normal points out of the wall.
        plane = ({"origin": place(0.0, 0.0, 0.0), "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 0.0, 1.0)} if side == 0 else
                 {"origin": place(0.0, deep, 0.0), "x_dir": place(0.0, -1.0, 0.0), "y_dir": place(0.0, 0.0, 1.0)})
        for k, letter in enumerate(word):
            at = 2.0 + k * pitch
            outer, inner = LETTERS[letter]
            points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
            curves: list[dict] = []
            loop: list[str] = []
            if letter == "O":
                centre = [round(at + size / 2, 3), round(low + size / 2, 3)]
                points.append({"id": "p1", "pos": centre, "fixed": True})
                for r in (size / 2, 0.28 * size):
                    i = len(points)
                    points += [{"id": f"p{i}", "pos": [round(centre[0] - r, 3), centre[1]], "fixed": True},
                               {"id": f"p{i + 1}", "pos": [round(centre[0] + r, 3), centre[1]], "fixed": True}]
                    curves += [{"type": "arc", "id": f"a{len(curves) + 1}", "c": 1, "a": i, "b": i + 1, "construction": False},
                               {"type": "arc", "id": f"a{len(curves) + 2}", "c": 1, "a": i + 1, "b": i, "construction": False}]
                loop = ["a1", "a2"]
            for ring in (outer, inner):
                first = len(points)
                points += [{"id": f"p{first + i}", "pos": [round(at + x * size, 3), round(low + y * size, 3)], "fixed": True} for i, (x, y) in enumerate(ring)]
                curves += [{"type": "line", "id": f"l{first + i}", "a": first + i, "b": first + (i + 1) % len(ring), "construction": False} for i in range(len(ring))]
                loop = loop or [c["id"] for c in curves]
            label = f"Letter{side + 1}{k + 1}"
            d.add("sketch", f"{label}Sketch", plane={"type": "custom", "plane": plane},
                  sketch={"points": points, "curves": curves, "constraints": [], "links": [], "counters": {"a": len(curves), "l": len(points), "p": len(points)}})
            d.add("extrude", label, sketch=len(d.features), profiles={"type": "curves", "loops": [loop]}, operation="cut",
                  extent={"distance": f"{cut + 1.0:g}", "convention": "total_distance", "direction": "positive", "start_offset": f"{-cut:g}"})
    return d, {"family": "engraved", "axis": "XYZ"[axis], "words": ["".join(w) for w in words], "size": size, "depth": cut}


def slotted_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A block along a random axis, often stepped, with one to three blind cuts with round ends in its faces: slots at any
    angle, and pockets whose two ends differ."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def block(label: str, lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        length, width, height = (num(c) for c in place(*size))
        d.add("box", label, corner=[num(c) for c in place(*lo)], length=length, width=width, height=height, operation=operation)

    count = rng.randint(1, 3)
    cell = round(rng.uniform(22, 36), 1)
    long, deep, height = round(count * cell + 10.0, 1), round(cell + rng.uniform(2, 8), 1), round(rng.uniform(8, 18), 1)
    block("Block", (0.0, 0.0, 0.0), (long, deep, height), "new_body")
    step = round(rng.uniform(2, 8), 1) if rng.random() < 0.7 else 0.0
    if step:
        block("Step", (0.0, 0.0, height), (6.0, deep, step), "join")
    kinds = []
    for k in range(count):
        r1 = round(rng.uniform(2, 0.17 * cell), 1)
        r2 = r1 if rng.random() < 0.7 else round(r1 * rng.uniform(0.55, 0.85), 1)
        apart = round(rng.uniform(1.2 * r1, 0.94 * cell - 2 * r1), 1)
        turn = math.radians(rng.choice([0.0, 90.0, round(rng.uniform(0, 180), 1)]))
        depth = round(rng.uniform(1.0, 0.7 * height), 1)
        top = rng.random() < 0.6
        middle = (8.0 + (k + 0.5) * cell, deep / 2)
        cos, sin = math.cos(turn), math.sin(turn)
        # Where the common tangents of the two ends touch them.
        lean = (r1 - r2) / apart
        up = math.sqrt(1 - lean * lean)

        def at(s: float, t: float) -> list[float]:
            return [round(middle[0] + s * cos - t * sin, 6), round(middle[1] + s * sin + t * cos, 6)]

        points = [[0.0, 0.0], at(-apart / 2, 0.0), at(apart / 2, 0.0), at(-apart / 2 + r1 * lean, -r1 * up), at(apart / 2 + r2 * lean, -r2 * up),
                  at(apart / 2 + r2 * lean, r2 * up), at(-apart / 2 + r1 * lean, r1 * up)]
        curves = [{"type": "line", "id": "l1", "a": 3, "b": 4, "construction": False}, {"type": "arc", "id": "a1", "c": 2, "a": 4, "b": 5, "construction": False},
                  {"type": "line", "id": "l2", "a": 5, "b": 6, "construction": False}, {"type": "arc", "id": "a2", "c": 1, "a": 6, "b": 3, "construction": False}]
        plane = {"origin": place(0.0, 0.0, 0.0), "x_dir": place(1.0, 0.0, 0.0), "y_dir": place(0.0, 1.0, 0.0)}
        d.add("sketch", f"Slot{k + 1}Sketch", plane={"type": "custom", "plane": plane},
              sketch={"points": [{"id": f"p{i}" if i else "origin", "pos": p, "fixed": True} for i, p in enumerate(points)], "curves": curves,
                      "constraints": [], "links": [], "counters": {"a": 2, "l": 2, "p": 6}})
        d.add("extrude", f"Slot{k + 1}", sketch=len(d.features), profiles={"type": "curves", "loops": [["l1", "a1", "l2", "a2"]]}, operation="cut",
              extent={"distance": f"{depth + 1.0:g}", "convention": "total_distance", "direction": "positive",
                      "start_offset": f"{height - depth if top else -1.0:g}"})
        kinds.append({"ends": [r1, r2], "apart": apart, "angle": round(math.degrees(turn), 1), "depth": depth, "top": top})
    return d, {"family": "slotted", "axis": "XYZ"[axis], "step": step, "cuts": kinds}


def ridged_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A tray or a stepped block along a random axis with snap ridges, round or roof-shaped, along its
    walls, most short of the walls' ends, and rectangular recesses in a wall at their height."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = at_u, at_v, at_w
        return p

    def exprs(*at: float) -> list[str]:
        return [num(round(c, 4)) for c in place(*at)]

    def block(label: str, lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        length, width, height = exprs(*size)
        d.add("box", label, corner=exprs(*lo), length=length, width=width, height=height, operation=operation)

    long, deep, height = (round(rng.uniform(*r), 1) for r in ((25, 60), (18, 40), (12, 24)))
    block("Block", (0.0, 0.0, 0.0), (long, deep, height), "new_body")
    wall = round(rng.uniform(1.6, 3), 1)
    tray = rng.random() < 0.6
    if tray:
        block("Inside", (wall, wall, wall), (long - 2 * wall, deep - 2 * wall, height), "cut")
    else:
        block("Step", (4.0, round(deep / 3, 1), height), (long - 9.0, round(deep / 3, 1), 3.0), "join")
    ridges = []
    for k in range(rng.randint(1, 3)):
        r = round(rng.uniform(0.5, 1.4), 1)
        # On the near wall, the far wall, or inside the tray on the near wall; each once.
        side = [0, 1, 2][k] if tray else k % 2
        if not tray and k == 2:
            break
        at_v, out = ((0.0, -1.0), (deep, 1.0), (wall, 1.0))[side]
        at_w = round(rng.uniform(wall + r + 1, height - r - 1), 1)
        start = round(rng.uniform(2, 6), 1) + wall if rng.random() < 0.75 else (wall if side == 2 else 0.0)
        run = round(long - start - rng.uniform(wall + 1, 9), 1)
        shape = rng.choice(["round", "round", "roof"])
        if shape == "round":
            d.add("cylinder", f"Ridge{k + 1}", base=exprs(start, at_v, at_w), axis=place(1.0, 0.0, 0.0), radius=num(r), height=num(run), operation="join")
        else:
            # Drawn in the plane across the run: sketch X out of the wall, Y up the part's axis.
            plane = {"origin": place(start, at_v, at_w), "x_dir": place(0.0, out, 0.0), "y_dir": place(0.0, 0.0, 1.0)}
            corners = [(-0.5, -r), (0.0, -r), (r, 0.0), (0.0, r), (-0.5, r)]
            points = [{"id": "origin", "pos": [0.0, 0.0], "fixed": True}]
            points += [{"id": f"p{i + 1}", "pos": [x, y], "fixed": True} for i, (x, y) in enumerate(corners)]
            curves = [{"type": "line", "id": f"l{i + 1}", "a": i + 1, "b": (i + 1) % 5 + 1, "construction": False} for i in range(5)]
            d.add("sketch", f"Ridge{k + 1}Sketch", plane={"type": "custom", "plane": plane},
                  sketch={"points": points, "curves": curves, "constraints": [], "links": [], "counters": {"l": 5, "p": 6}})
            d.add("extrude", f"Ridge{k + 1}", sketch=len(d.features), profiles={"type": "curves", "loops": [[c["id"] for c in curves]]}, operation="join",
                  extent={"distance": f"{run:g}", "convention": "total_distance", "direction": "positive" if out > 0 else "negative"})
        ridges.append([shape, side, r, run])
    if rng.random() < 0.5:
        # A recess in the end wall, half as deep as that is thick in a tray.
        tall, wide = round(rng.uniform(3, height - wall - 3), 1), round(rng.uniform(4, deep - 8), 1)
        depth = round(wall / 2, 1) if tray else 1.5
        block("Recess", (long - depth, round((deep - wide) / 2, 1), wall + 1.2), (depth + 1, wide, tall), "cut")
        ridges.append(["recess", tall, wide, depth])
    return d, {"family": "ridged", "axis": "XYZ"[axis], "tray": tray, "ridges": ridges}


def edged_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A box, a tray or a fork along a random axis, every outer edge with the same chamfer, upright ones
    too, standing on a smaller foot or a wider base in some."""
    d = Design(name)
    axis = rng.randrange(3)
    u, v = (axis + 1) % 3, (axis + 2) % 3

    def place(at_u: float, at_v: float, at_w: float) -> list[float]:
        p = [0.0, 0.0, 0.0]
        p[u], p[v], p[axis] = (round(c, 4) for c in (at_u, at_v, at_w))
        return p

    def block(label: str, lo: tuple[float, float, float], size: tuple[float, float, float], operation: str) -> None:
        length, width, height = (num(c) for c in place(*size))
        d.add("box", label, corner=[num(c) for c in place(*lo)], length=length, width=width, height=height, operation=operation)

    long, deep, height = (round(rng.uniform(*r), 1) for r in ((24, 70), (16, 40), (6, 26)))
    size = round(rng.uniform(0.4, 1.5), 1)
    block("Block", (0.0, 0.0, 0.0), (long, deep, height), "new_body")
    kind = rng.choice(["box", "tray", "fork"])
    wall = round(2 * size + rng.choice([0.4, 1.0, 2.0]), 1)
    edges = [place(x, y, height / 2) for x in (0.0, long) for y in (0.0, deep)]
    ends = [[(long / 2, 0.0), (long / 2, deep), (0.0, deep / 2), (long, deep / 2)]] * 2
    if kind == "tray":
        block("Inside", (wall, wall, wall), (long - 2 * wall, deep - 2 * wall, height), "cut")
    elif kind == "fork":
        # Two arms, chamfered along the slot and round their ends as well.
        root = round(rng.uniform(5, long / 2), 1)
        block("Slot", (root, wall, -1.0), (long, deep - 2 * wall, height + 2), "cut")
        edges += [place(long, y, height / 2) for y in (wall, deep - wall)]
        half = (root + long) / 2
        ends = [[(long / 2, 0.0), (long / 2, deep), (0.0, deep / 2), (long, wall / 2), (long, deep - wall / 2),
                 (half, wall), (half, deep - wall), (root, deep / 2)]] * 2
    edges += [place(x, y, level) for level, ring in zip((0.0, height), ends) for x, y in ring]
    d.add("chamfer", "Edges", edge_names=[], edges=edges, distance=num(size))
    foot = rng.choice([None, "foot", "base"])
    if foot:
        out = -2.0 if foot == "base" else size + 1.0
        block("Foot", (out, out, -4.0), ((long if kind != "fork" else root) - 2 * out if kind != "fork" else root - out - 1, deep - 2 * out, 4.0), "join")
    return d, {"family": "edged", "axis": "XYZ"[axis], "kind": kind, "size": size, "wall": wall, "foot": foot}


def add_rows(rng: random.Random, facets: list[tuple[float, ...]], axis: int) -> list[tuple[float, ...]]:
    """`facets` with every wall edge that climbs along `axis` split in the middle, the new corner up
    to 3 µm off it (the same for all facets at the edge), as an exporter that adds rows of corners."""
    middles: dict[tuple, tuple[float, ...]] = {}

    def middle(a: tuple[float, ...], b: tuple[float, ...]) -> tuple[float, ...] | None:
        if abs(a[axis] - b[axis]) < 1.0:
            return None
        key = (min(a, b), max(a, b))
        if key not in middles:
            off = [0.0 if i == axis else rng.uniform(-0.003, 0.003) / 2**0.5 for i in range(3)]
            exact = [(p + q) / 2 + o for p, q, o in zip(a, b, off)]
            middles[key] = struct.unpack("<3f", struct.pack("<3f", *exact))
        return middles[key]

    out: list[tuple[float, ...]] = []
    for f in facets:
        corners = [f[0:3], f[3:6], f[6:9]]
        ring = []
        for i in range(3):
            ring.append(corners[i])
            new = middle(corners[i], corners[(i + 1) % 3])
            if new:
                ring.append(new)
        # A wall facet has at most two climbing edges or three; fan from a new corner.
        while len(ring) > 3 and ring[0] in corners:
            ring = ring[1:] + ring[:1]
        out += [(*ring[0], *ring[i], *ring[i + 1]) for i in range(1, len(ring) - 1)]
    return out


def read_stl(path: Path) -> list[tuple[float, ...]]:
    """The facets of a binary STL as SolidCraft exports it, nine coordinates each."""
    data = path.read_bytes()
    count = struct.unpack_from("<I", data, 80)[0]
    return [struct.unpack_from("<9f", data, 96 + 50 * i) for i in range(count)]


def write_stl(path: Path, facets: list[tuple[float, ...]]) -> None:
    records = b"".join(struct.pack("<12fH", 0, 0, 0, *f, 0) for f in facets)
    path.write_bytes(bytes(80) + struct.pack("<I", len(facets)) + records)


def build(cli: str, design: Design, path: Path, stl: Path) -> str | None:
    """Builds `design` into `stl`; SolidCraft's error when it cannot."""
    path.write_text(json.dumps(design.json(), indent=1), encoding="utf-8")
    run = subprocess.run([cli, "run", "--in", str(path), "--out", str(stl), "--quiet"], capture_output=True, text=True)
    if run.returncode != 0 or not stl.exists():
        stl.unlink(missing_ok=True)
        return run.stderr.strip()[:300]
    return None


def multi_part(cli: str, rng: random.Random, name: str, out: Path) -> tuple[str | None, dict]:
    """Builds the parts of one `multi` file one by one and joins their meshes."""
    axis = rng.randrange(3)
    # The others came later: leaving them out keeps the `multi` parts of a seed as they were.
    families = [rng.choice([f for f in FAMILIES if f not in ("sided", "skewed", "tapered", "askew", "ledge", "crossed", "pinned", "engraved", "slotted", "ridged", "edged")]) for _ in range(rng.randint(2, 4))]
    params: dict = {"family": "multi", "axis": "XYZ"[axis], "parts": []}
    facets: list[tuple[float, ...]] = []
    at = 0.0
    error = None
    for k, family in enumerate(families):
        design, part = FAMILIES[family](rng, f"{name}-{k}")
        gap = round(rng.uniform(0.5, 10), 1)
        params["parts"].append(part)
        built = out / f"{name}-{k}.stl"
        error = error or build(cli, design, out / f"{name}-{k}.json", built)
        if error:
            continue
        piece = read_stl(built)
        built.unlink()
        # Whole tenths of a millimetre, as a slicer or a CAD assembly would place them.
        shift = round(at - min(min(f[axis::3]) for f in piece), 1)
        moved = [tuple(c + shift if i % 3 == axis else c for i, c in enumerate(f)) for f in piece]
        facets += moved
        at = max(max(f[axis::3]) for f in moved) + gap
    if not error:
        write_stl(out / f"{name}.stl", facets)
    return error, params


def askew_part(rng: random.Random, name: str) -> tuple[Design, dict]:
    """A part of another family, turned about a random axis by its last feature."""
    family = rng.choice([f for f in FAMILIES if f not in ("tapered", "askew", "ledge", "crossed", "pinned", "engraved", "slotted", "ridged", "edged")])
    design, part = FAMILIES[family](rng, name)
    axis = [0.0, 0.0, 1.0] if rng.random() < 0.5 else [rng.gauss(0, 1) for _ in range(3)]
    size = math.hypot(*axis)
    axis = [x / size for x in axis]
    angle = round(rng.uniform(5, 85), 1)
    design.add("move", "Turn", bodies=["Body1"], translate=["0", "0", "0"], rotate_axis=axis, angle=f"{angle} deg", origin=["0", "0", "0"])
    return design, {"family": "askew", "axis": axis, "angle": angle, "part": part}


FAMILIES = {"box": box_part, "lathe": lathe_part, "terrace": terrace_part, "bowl": bowl_part, "rim": rim_part, "layers": layers_part, "sided": sided_part,
            "skewed": skewed_part, "tapered": tapered_part, "askew": askew_part, "ledge": ledge_part, "crossed": crossed_part,
            "pinned": pinned_part, "engraved": engraved_part, "slotted": slotted_part, "ridged": ridged_part, "edged": edged_part}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--count", type=int, default=40, help="parts per family")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--families", default=",".join([*(f for f in FAMILIES if f not in ("ledge", "crossed", "pinned", "engraved", "slotted", "ridged", "edged")), "multi", "ledge", "crossed", "pinned", "engraved", "slotted", "ridged", "edged"]))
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
            if family == "multi":
                error, params = multi_part(cli, rng, name, args.out)
            else:
                design, params = FAMILIES[family](rng, name)
                error = build(cli, design, args.out / f"{name}.json", args.out / f"{name}.stl")
                if error is None and params.get("rows"):
                    stl = args.out / f"{name}.stl"
                    write_stl(stl, add_rows(rng, read_stl(stl), "XYZ".index(params["axis"])))
            if error is not None:
                manifest["dropped"].append({"name": name, "error": error, **params})
                continue
            manifest["parts"][f"{name}.stl"] = params
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=1), encoding="utf-8")
    print(f"seed {args.seed}: {len(manifest['parts'])} parts built, {len(manifest['dropped'])} dropped, in {args.out}")


if __name__ == "__main__":
    main()
