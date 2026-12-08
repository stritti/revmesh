"""Check actual SolidCraft hole geometry after a pitch edit in the CLI example."""
import json
import math
from pathlib import Path
import subprocess
import sys


PARAM = "hole_row_1_pitch"
TOLERANCE_MM = 0.001


def close(actual, expected):
    return math.isclose(actual, expected, rel_tol=0, abs_tol=TOLERANCE_MM)


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write(path, data):
    path.write_text(json.dumps(data), encoding="utf-8")


def measure(cli, work, source, label, pitch=None):
    """Edit through the host, save a rebuilt design, and measure its finished solid."""
    saved = work / f"{label}.json"
    results = work / f"{label}-holes.json"
    evaluated = work / f"{label}-eval.json"
    query = work / "inspect-holes.json"
    write(query, {"commands": [{"command": "inspect.holes", "params": {"body": "Body1"}}]})
    cmd = [cli, "run", str(query), "--in", str(source), "--save", str(saved),
           "--results", "--json-out", str(results)]
    if pitch is not None:
        cmd.extend(["--param", f"{PARAM}={pitch} mm"])
    subprocess.run(cmd, check=True)
    subprocess.run([cli, "eval", str(saved), "--json-out", str(evaluated), "--quiet"], check=True)

    report = read(evaluated)
    bodies = report["bodies"]
    if len(bodies) != 1 or not bodies[0]["closed"] or any(f["error"] for f in report["timeline"]):
        raise SystemExit(f"{label}: expected one closed solid and no feature errors")
    expected_pitch = 22 if pitch is None else pitch
    resolved = [p for p in report["params"] if p["name"] == PARAM]
    if len(resolved) != 1 or resolved[0]["error"] or not close(resolved[0]["value"], expected_pitch):
        raise SystemExit(f"{label}: {PARAM} did not resolve to {expected_pitch} mm")

    bounds = bodies[0]["bbox"]
    for end, expected in (("min", (0, 0, 0)), ("max", (70, 50, 4))):
        if not all(close(a, b) for a, b in zip(bounds[end], expected, strict=True)):
            raise SystemExit(f"{label}: plate bounds changed: {bounds}")

    holes, = read(results)
    if holes["unchecked"]:
        raise SystemExit(f"{label}: not all holes could be inspected")
    measured = []
    for hole in holes["holes"]:
        x, y, z = hole["center"]
        dx, dy, dz = hole["axis"]
        if not (hole["through"] and close(z, 4) and close(hole["depth"], 4)
                and close(dx, 0) and close(dy, 0) and close(abs(dz), 1)):
            raise SystemExit(f"{label}: unexpected hole depth, axis or entry plane: {hole}")
        measured.append((hole["diameter"], x, y))
    return sorted(measured)


def expected_holes(pitch):
    # The first bore is 10 mm from the left and bottom edges; the separate 6 mm bore stays put.
    return [(5, 10 + i * pitch, 10) for i in range(3)] + [(6, 10, 38)]


def matches(measured, expected):
    # The fixture's expected bores are disjoint by much more than the tolerance.
    # Do not let tiny diameter differences change the order of the three bores.
    return len(measured) == len(expected) and all(
        sum(all(close(a, b) for a, b in zip(actual, wanted, strict=True))
            for actual in measured) == 1
        for wanted in expected
    )


def require_geometry(label, measured, pitch):
    expected = expected_holes(pitch)
    if not matches(measured, expected):
        raise SystemExit(f"{label}: measured (diameter, x, y) {measured}; expected {expected}")
    print(f"{label}: hole positions and diameters match {pitch} mm geometry")


def main(cli, work):
    imported = work / "imported.json"
    require_geometry("baseline", measure(cli, work, imported, "baseline"), 22)
    require_geometry("edited", measure(cli, work, imported, "edited", 24), 24)

    # Break only the binding, not the geometry. A successful edit/rebuild is insufficient.
    design = read(imported)
    patterns = [f["pattern"] for f in design["features"] if f["name"] == "HoleRow1Pattern"]
    if len(patterns) != 1 or patterns[0]["spacing1"] != PARAM:
        raise SystemExit(f"cannot construct a negative control for {PARAM}")
    patterns[0]["spacing1"] = "22 mm"
    inert = work / "inert.json"
    write(inert, design)
    measured = measure(cli, work, inert, "inert-edited", 24)
    require_geometry("inert edit", measured, 22)
    if matches(measured, expected_holes(24)):
        raise SystemExit("pitch check accepted the inert binding")
    print("negative control: 24 mm resolves cleanly, but unchanged 22 mm geometry is rejected")


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]))
