# How much of the curved residue is rotational (roadmap 11.5, 2026-12-17)

Measurement before writing revolve (agreed order 2026-12-17: measure, then decide). On main
`1366f24`, 28 corpus parts stop at `faces` with `reason.combined.curved_surface` (12 typical,
15 held-out, 1 Prusa) and 4 with `reason.combined.tilted`; all 32 are measured here. Nothing is
written; the measurement is `crates/revmesh-core/examples/curved_residue.rs`:

```sh
python3 scripts/corpus.py fetch
cargo run -q --release -p revmesh-core --example curved_residue -- target/corpus/printables/<part>.stl …
```

## Method

- **Tilted facets** are the ones the combined recogniser refuses (normal tilted to every axis by
  more than `1e-4`, `combined::PARALLEL`). Their share of the surface is the first column.
- They are split into smooth patches (edge-connected, normals within 35°; a patch no class fits
  is split again at 11°). Each patch is classified: a slanted **plane**, else
  `kinematic::classify_kinematic` (PR #287: rotational, spherical, extruded, helical), else a
  `surface` primitive (cylinder, cone, torus, sphere) or `classify_revolve`.
- **Rotational** = cone, torus, sphere, any surface of revolution, plus helical fits with zero
  pitch (which are rotational surfaces that only passed the looser screw fit). Rotational patches
  are grouped by axis (direction within 1.8°, lines within 20 `tol`); spheres join the group
  whose axis passes through their centre. **Line** = slanted planes and extrusions of any
  direction. **Screw** = helical with a real pitch — mostly faceting artefacts, real only on the
  pill box's thread. **Free** = fits none, also after the second split (plus tiny patches).
- **≤0.5° off an axis**: tilted area whose normal is within 0.5° of lying along an axis — export
  noise or a draft, not a real curve.
- **Lathe**: share of the whole surface consistent with a revolution about the largest axis
  group (normal line meets the axis, or a cap square to it). ≥ 95 % means the whole part is one
  revolve.
- **Next blocker** is a proxy: the combined recogniser re-run with the tilted facets dropped
  from the core (scratch build, not committed). It shows what else stops the part. The open
  holes the dropped facets leave can cause a `cuts.inside` of their own, so for a part whose
  residue is fully rotational (the lathe) it overstates; for the others it matches the blockers
  their axis-aligned parts show elsewhere in the corpus.

## Result per part

| Part | Set | Blocker | Tilted % of surface | Rotational | Line | Screw | Free | ≤0.5° off an axis | Largest axis group | Axes | Class | Next blocker with the tilted facets set aside |
|---|---|---|---:|---:|---:|---:|---:|---:|---|---:|---|---|
| arduino-uno-mounting-plate | typical | `curved_surface` | 2.3 | 16 | 46 | 2 | 35 | 73 | oblique, 12 % | 3 | mixed | planes `too_many_planes` |
| bambu-lab-x1-spacer-for-spoolholder | typical | `curved_surface` | 22.7 | 17 | 32 | 0 | 50 | 79 | Z, 9 % | 2 | free form | cuts `inside` |
| bike-wall-mount-clip | typical | `curved_surface` | 15.1 | 0 | 7 | 0 | 93 | 47 | – | 0 | free form | holes_and_arcs `curved` |
| cardboard-spool-adapter | typical | `curved_surface` | 7.8 | 0 | 26 | 7 | 67 | 24 | oblique, 0 % | 1 | free form | cuts `inside` |
| chip-clip-9000-standard-and-easy-open-versions | typical | `curved_surface` | 15.8 | 32 | 59 | 5 | 3 | 25 | Z, 27 % | 15 | line | silhouettes `silhouette_self_touching` |
| creality-ender-extruder-knob | typical | `tilted` | 35.8 | 3 | 34 | 7 | 57 | 13 | – | 0 | free form | cuts `inside` |
| filament-clip-v8 | typical | `curved_surface` | 9.1 | 19 | 81 | 0 | 0 | 5 | – | 0 | line | silhouettes `silhouette_self_touching` |
| lboxx-mounting-plate | typical | `curved_surface` | 10.9 | 19 | 43 | 2 | 36 | 54 | oblique, 3 % | 7 | mixed | silhouettes `silhouette_self_touching` |
| milwaukee-packout-wall-mount | typical | `curved_surface` | 3.1 | 58 | 15 | 0 | 27 | 39 | Z, 10 % | 6 | mixed | cuts `inside` |
| print-in-place-simple-hinge-no-supports-needed | typical | `curved_surface` | 3.7 | 100 | 0 | 0 | 0 | 0 | Y, 75 % | 2 | rotational | cuts `inside` |
| remix-bambu-lab-spool-adapter-for-overture-cardb | typical | `curved_surface` | 18.1 | 0 | 81 | 12 | 8 | 80 | – | 0 | line, near-axis | cuts `inside` |
| super-simple-universal-controller-wall-mount-ps4 | typical | `curved_surface` | 10.4 | 4 | 61 | 0 | 35 | 87 | Y, 2 % | 2 | line, near-axis | silhouettes `silhouette_self_touching` |
| unifi-ap-mounting-plate-u6-lite-u6-u7-lite-ac-li | typical | `curved_surface` | 2.6 | 48 | 46 | 0 | 5 | 40 | Z, 11 % | 36 | rotational + line | silhouettes `silhouette_self_touching` |
| beer-crate-battery-holder-aa-aaa-boxes | holdout | `curved_surface` | 2.2 | 23 | 58 | 19 | 0 | 58 | oblique, 2 % | 16 | line, near-axis | cuts `inside` |
| bongo-cat-monitor-mount-cute-webcam-kitty-buddy | holdout | `curved_surface` | 72.1 | 0 | 10 | 0 | 90 | 2 | Z, 0 % | 2 | free form | cuts `inside` |
| car-12v-plug-cover | holdout | `curved_surface` | 33.9 | 42 | 40 | 13 | 6 | 41 | Z, 23 % | 4 | rotational + line | cuts `inside` |
| cat-key-hook | holdout | `curved_surface` | 6.6 | 25 | 59 | 13 | 3 | 90 | oblique, 2 % | 6 | line, near-axis | cuts `inside` |
| compact-weekly-pill-box | holdout | `curved_surface` | 0.9 | 43 | 13 | 44 | 0 | 43 | oblique, 5 % | 16 | mixed | cuts `too_many_inside` |
| desk-clamp-with-hook-topology-optimized | holdout | `curved_surface` | 16.4 | 4 | 46 | 40 | 11 | 48 | Y, 4 % | 15 | mixed | cuts `inside` |
| eibos-filament-dryer-plug | holdout | `tilted` | 53.0 | 99 | 0 | 0 | 1 | 41 | Z, 52 % | 1 | lathe (whole part) | cuts `inside` |
| ender-3-v3-seke-bed-handle | holdout | `curved_surface` | 21.0 | 38 | 40 | 8 | 14 | 4 | Z, 8 % | 15 | mixed | cuts `inside` |
| fillopening-with-plug-for-use-in-your-own-design | holdout | `curved_surface` | 43.6 | 29 | 19 | 3 | 49 | 20 | Z, 11 % | 6 | mixed | silhouettes `silhouette_not_one` |
| gunrifle-wall-mount | holdout | `curved_surface` | 14.9 | 14 | 3 | 0 | 82 | 29 | Z, 8 % | 5 | free form | silhouettes `silhouette_self_touching` |
| meta-quest-3-lens-cover | holdout | `curved_surface` | 21.6 | 0 | 1 | 0 | 99 | 57 | – | 0 | free form | cuts `inside` |
| phone-holder-phone-stand-smartphone-holder-smartph | holdout | `curved_surface` | 3.8 | 0 | 66 | 34 | 0 | 83 | – | 0 | line, near-axis | holes_and_arcs `curved` |
| portable-cable-organizer-winder | holdout | `curved_surface` | 35.1 | 17 | 38 | 10 | 35 | 29 | Z, 10 % | 8 | mixed | silhouettes `silhouette_self_touching` |
| simple-yet-elegant-organic-catchall-tray-set | holdout | `tilted` | 31.8 | 0 | 2 | 0 | 98 | 6 | – | 0 | free form | silhouettes `silhouette_self_touching` |
| ski-and-pole-carrier-handle | holdout | `curved_surface` | 1.6 | 0 | 99 | 0 | 1 | 100 | – | 0 | line, near-axis | silhouettes `silhouette_self_touching` |
| stackable-tray | holdout | `curved_surface` | 0.5 | 33 | 35 | 20 | 12 | 23 | X, 14 % | 2 | mixed | cuts `inside` |
| wall-mount-solution-for-mmu2s | holdout | `tilted` | 2.8 | 0 | 12 | 8 | 79 | 91 | – | 0 | free form | holes_and_arcs `curved` |
| xbox-controller-stand | holdout | `curved_surface` | 0.0 | 0 | 100 | 0 | 0 | 100 | – | 0 | line, near-axis | cuts `inside` |
| y-rod-holder | prusa-mk3s | `curved_surface` | 19.7 | 28 | 68 | 4 | 0 | 77 | Y, 12 % | 8 | line, near-axis | cuts `inside` |

Rotational, line, screw and free are percentages of the tilted area; "largest axis group" is the
share of the tilted area one axis explains and whether that axis lies along X, Y or Z.

## Summary

| Class | Parts | Which |
|---|---:|---|
| Lathe: whole part one revolve | 1 | eibos dryer plug |
| Rotational residue (≥ 90 %), not a lathe | 1 | print-in-place hinge (knuckle about Y + countersinks) |
| Rotational + line (≥ 80 %) | 2 | car 12 V plug cover (revolved body + cut fingers), UniFi plate |
| Line, mostly ≤ 0.5° off an axis | 8 | xbox stand and ski handle 100 % noise/draft, y-rod holder, cat hook, … |
| Line (real slanted planes/extrusions) | 2 | chip clip, filament clip |
| Mixed (no class ≥ 50 %) | 9 | milwaukee, lboxx, arduino, pill box, stackable tray, … |
| Free form (≥ 50 % fits nothing) | 9 | organic tray, bongo cat, lens cover, knurled knob, bike clip, … |

- **One axis rarely explains the residue.** The median part has 2 rotational axis groups, several
  have 15–36; only 4 parts have one group covering more than 20 % of their tilted area (eibos
  52 % + 47 % zero-pitch = 99 %, hinge 75 %, car plug 23 %, chip clip 27 %). Where rotational
  surface occurs it is mostly small features about a Z or Y axis: countersinks, cone tips,
  torus transitions at boss feet, beads and grooves.
- **A third of the residue is not curved at all.** In 13 of 32 parts at least half the tilted
  area is within 0.5° of axis-parallel (export noise, slight drafts); for two (xbox stand, ski
  handle) it is all of it.
- **The next blocker is elsewhere for every part.** With the tilted facets set aside, 17 parts
  stop at `cuts.inside` (+1 `too_many_inside`), 9 at `silhouette_self_touching`, 3 at
  `holes_and_arcs.curved`, 1 each at `silhouette_not_one` and `too_many_planes`. No part reaches
  the volume checks, so even a perfect reading of all curved residue as features would not flip
  a part on its own today, except a whole-part lathe.
- **Lathes outside this list.** Over all 108 parts, three have ≥ 90 % of their surface consistent
  with one revolve: eibos plug (95.8 %, blocked at `faces`), plant-pot saucer (98.4 %, blocked
  at `silhouettes.too_many_edges`) and the IKEA Skådis spacer (91.4 %: revolved body plus two
  pins and a square pocket on its top, `too_many_edges`).

## Recommendation

Writing revolve is worth it in one form now and one later:

1. **Now: a whole-part lathe recogniser** (profile from a meridian section, revolved about the
   axis the kinematic fit finds, X/Y/Z first). General, exact-or-nothing, small: it takes turned
   parts as one sketch + one revolve. Corpus effect +2 directly (eibos plug, plant-pot saucer),
   probably +1 more once the combined features on its cap are read on top of it (Skådis spacer), and it is the base
   body the car plug cover needs. This is the part of 11.5 with a measurable rate gain.
2. **Later: revolve as a feature inside the combined recogniser** (revolved boss/cut about an
   axis-aligned axis: countersinks, beads, grooves, torus feet). It explains real residue in
   ~10 parts, but each of them stops at `cuts.inside` or `silhouette_self_touching` next, so it
   pays only after 11.3's next blockers and 11.2. Keep it behind them.
3. **Not revolve, but cheaper and more general:** treat facets within about 0.5° of an axis (or
   whose deviation over the facet stays inside `tol`) as along that axis before the `faces`
   gate. It clears the residue of 2 parts outright and most of it in 11 more; on its own it flips
   nothing either (their next blockers are `cuts.inside`/`self_touching`), so it belongs with the
   11.3 work rather than 11.5.
4. Free-form residue (9 parts: organic trays, knurls, figurines) stays a mesh; no revolve or
   sweep explains it.
