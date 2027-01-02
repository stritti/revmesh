# RM-059: exact-face fidelity in the measurement runs

SolidCraft 0.76.0, 2026-12-29. Sources: [release review](solidcraft-releases-2026-12-28.md), backlog
RM-059.

## What is measured

`recognition_rate --rebuild` measures every rebuilt design that is solids alone with
`pointcloud.deviation`: the distance of the source mesh's vertices to the exact faces of the rebuilt
solids, without the export tessellation's error. `corpus/results.json` keeps it per part as
`exact_deviation`: `vertices` measured, `max` and `rms` in mm, to 0.1 µm.

The command takes a point cloud or a mesh body of the design, not a file. The first version (#387) sent
the file's `path`; the host refused every call, and the error was dropped, so nothing was recorded.
The source now goes into the design with `file.insert_mesh`. With several solids each vertex counts
with the nearest one. A call that fails is named on stderr.

## A wrong fillet

Designs of three plugin fixtures, rebuilt with the right radius and with one 0.2 mm too small:

| Fixture, radius | Volume | Sampled max | Sampled gate | Exact max | Exact rms |
|---|---|---|---|---|---|
| `rim-blends`, 2.3 mm (right) | +0.000 % | 0.014 | passes | 0.0000 | 0.0000 |
| `rim-blends`, 2.1 mm | +0.031 % | 0.084 | passes | 0.0828 | 0.0211 |
| `rounded-box`, 5 mm (right) | +0.021 % | 0.015 | passes | 0.0000 | 0.0000 |
| `rounded-box`, 4.8 mm | +0.268 % | 0.142 | passes | 0.1464 | 0.0750 |
| `ring-blends`, 1 mm (right) | +0.001 % | 0.014 | passes | 0.0000 | 0.0000 |
| `ring-blends`, 0.8 mm | +0.013 % | 0.089 | passes | 0.0828 | 0.0251 |

The sampled distance of a right part is the tessellation's error, 0.01 to 0.02 mm here; the exact one
is zero. The limit of 0.3 to 0.4 mm lets all six pass.

## Corpus: exact against sampled

The 28 downloaded parts that rebuild in full, largest distance from the source to the rebuild:

- 17 lie within 0.0015 mm of the exact faces, where sampling reads up to 0.081 mm.
- 11 are off by 0.0099 to 0.2424 mm. All are within their limit; `shelf-bracket` uses the largest part
  of it (0.242 of 0.739 mm).
- In three the exact distance is clearly larger than the sampled one: `shelf-bracket` (0.242 against
  0.035 mm), `corner-bracket-collection` (0.113 against 0.039 mm) and `ski-and-pole-carrier-handle`
  (0.079 against 0.066 mm). Sampling misses single vertices.

## What it does not say

- `max` and `rms` look in one direction only, from the source to the rebuild; since 2027-01-01 `back`
  looks in the other (below).
- They look at vertices only: a flat face is measured at its corners.

## Back to the source (2027-01-01)

Base `2cdf1fa` (after v0.19.1), SolidCraft 0.79.0 (0.80.0 gives the same values for every part), whose `inspect.compare` samples the solid's exact faces
([release review](solidcraft-releases-2027-01-01.md)). `exact_deviation` now also keeps `back`, the largest
distance from the solids' faces to the source's triangles, and with `--measure` the `places` that differ
by more than 0.05 mm.

What it adds, on a 40 × 30 × 10 mm block whose rebuild has a 12 × 12 mm pocket, 0.2 mm deep, that the source lacks:

| Measure | Reads |
|---|---|
| Volume | −0.24 % (gate 1 %) |
| Source vertices to exact faces (`max`) | 0.0 mm |
| Limit of the sampled gate | 0.204 mm, so 0.2 mm passes |
| Exact faces back to the source (`back`) | 0.2 mm, with the place |

A larger extra feature was never at risk: the sampled gate measures both ways and refuses it.

**SolidCraft can report a wrong worst point.** On `ikea-365-lid-holder-kitchen-organizer` `inspect.compare`
gave 2.5 mm, on a right part. The point lay on the plane of a face but beyond its edges, 2.5 mm inside the
solid (`inspect.distance_to_body`), and with 400,000 points the
sampled area was 715 mm² larger than the solid's. With 2,000,000 points the same happened, with 100,000 not. So the worst point of every solid must lie on the solid,
else fewer points are sampled (200,000, 100,000, 50,000); if none works, `back` is left out and stderr says
so.

**Corpus.** All 59 parts that rebuild in full have a `back`: 53 are within 0.05 mm, where the source's own
facets cut across its curves. The six others are all within their limit:

| Part | `max` | `back` | Limit | What it is |
|---|---|---|---|---|
| `socket-organizer` | 0.0009 | 0.1710 | 0.714 | coarse facets of the source's circles |
| `framework-laptop-16-trackpad-spacer` | 0.0030 | 0.1485 | 0.471 | the rebuild has a ridge 0.15 mm high and about 0.01 mm wide, 33 mm long, that the source lacks |
| `shelf-bracket` | 0.2424 | 0.1433 | 0.739 | corners where three chamfers meet, as [known](exact-deviation-causes-2026-12-29.md) |
| `phone-holder-phone-stand` | 0.0027 | 0.0983 | 0.503 | one place of 3 × 5 mm on a rounding, cause not looked at |
| `new-enclosure-of-flashforge-ad5x` | 0.0007 | 0.0794 | 0.785 | not looked at; `max` near zero points to facets |
| `milwaukee-packout-wall-mount` | 0.0374 | 0.0698 | 0.833 | not looked at |

Two parts, then, are off where no vertex shows it. A 60th part shows the same more strongly: the first design of
`norcot-creality-k1-max-glass-lid-raiser` reads 0.013 mm by its vertices and 0.714 mm back to the source. The
plugin's own check already refuses it (0.707 mm, limit 0.526 mm), so it was not counted as recognised. The measurement adds one to a few seconds per full part.

## Causes of the 11

Looked at since, one by one: [note](exact-deviation-causes-2026-12-29.md).

## Decision

The sampled distances stay the gate. The exact ones are good enough to tell a wrong size from
tessellation error, so a tighter second gate from source to rebuild is worth proposing; the 11 parts
above have to be looked at first, because export noise and a wrong dimension both show there.
`back` is recorded in the same way and is no gate either: it holds the source's facets, which a second gate would
have to take out first. `inspect.section.measure` is not used yet. `inspect.check_body` stays an
extra signal: it calls the Skådis adapter's unexportable solid sound. None of these commands runs in
the plugin's sandbox; asking SolidCraft to allow them there is a separate decision.
