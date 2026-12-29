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

- Only one direction: a face the rebuild has and the source lacks shows only through the sampled
  distances.
- Only vertices: a flat face is measured at its corners.

## Causes of the 11

Looked at since, one by one: [note](exact-deviation-causes-2026-12-29.md).

## Decision

The sampled distances stay the gate. The exact ones are good enough to tell a wrong size from
tessellation error, so a tighter second gate from source to rebuild is worth proposing; the 11 parts
above have to be looked at first, because export noise and a wrong dimension both show there.
`inspect.section.measure` and `inspect.distance_to_body` are not used yet. `inspect.check_body` stays an
extra signal: it calls the Skådis adapter's unexportable solid sound. None of these commands runs in
the plugin's sandbox; asking SolidCraft to allow them there is a separate decision.
