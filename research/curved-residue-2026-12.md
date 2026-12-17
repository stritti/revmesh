# How much of the curved residue is rotational (roadmap 11.5, 2026-12-17)

Measurement before writing revolve (agreed order 2026-12-17: measure, then decide). On main
`1366f24`, 28 corpus parts stop at `faces` with `reason.combined.curved_surface` (12 typical,
15 held-out, 1 Prusa) and 4 with `reason.combined.tilted`; all 32 are measured here. Nothing is
written; the measurement is `crates/revmesh-core/examples/curved_residue.rs` on
`recognize::tilted_residue`:

```sh
python3 scripts/corpus.py fetch
cargo run -q --release -p revmesh-core --example curved_residue -- target/corpus/printables/<part>.stl …
```

## Method

- **Residue** is what the combined recogniser's faces gate itself refuses
  (`recognize::tilted_residue`): the facets still tilted to every axis after its own
  preprocessing — near-axis facets turned along their axis (`along_axes`), tilted needles
  dropped, bore walls, chamfers, tapers, curved walls and edge/step bands set aside — in the
  attempt that left the fewest. "Raw tilted" is the share of the unprocessed mesh, for
  comparison; it is what a first version of this report measured, and it overstates the residue
  about twentyfold (median 12.9 % of the surface raw, 0.6 % residue).
- The residue is split into smooth patches (edge-connected, normals within 35°; a patch no class
  fits is split again at 11°). Each patch is classified: a slanted **plane**, else
  `kinematic::classify_kinematic` (PR #287: rotational, spherical, extruded, helical), else a
  `surface` primitive (cylinder, cone, torus, sphere) or `classify_revolve`.
- **Rotational** = cone, torus, sphere, any surface of revolution, and helical fits with zero
  pitch (rotational surfaces that only passed the looser screw fit; their axis is recovered by
  least squares and they join the axis groups). Rotational patches are grouped by axis
  (direction within 1.8°, lines within 20 `tol`); spheres join the group whose axis passes
  through their centre. **Line** = slanted planes and extrusions of any direction. **Screw** =
  helical with a real pitch — mostly faceting artefacts, a real thread only on the pill box.
  **Free** = fits none, also after the second split (plus tiny patches).
- **≤0.5° off an axis**: residue area whose normal is within 0.5° of lying along an axis — export
  noise or a draft that `along_axes` did not turn because the facet is too large for its
  tolerance.
- **Lathe**: share of the whole surface consistent with one revolution about the largest axis
  group of the *raw* tilted facets (the residue no longer holds the bores and cones a lathe is
  made of): a cap square to the axis, or a facet spanning at most ~31° about the axis whose
  normal line meets it within half the facet's extent around it. The span limit keeps a coarse
  prism (a square bar's sides span 90°) from passing. ≥ 95 % means the whole part is one revolve;
  flat plates score high from their caps alone, so lower values say little.
- **Next blocker** is a proxy: the combined recogniser re-run with the residue dropped at the
  gate (scratch build, not committed). It shows what else stops the part. The open holes the
  dropped facets leave can cause a `cuts.inside` of their own, so it is an upper bound on how far
  the part gets.

## Result per part

| Part | Set | Blocker | Raw tilted % | Residue % | Residue facets | Rotational | Line | Screw | Free | ≤0.5° off an axis | Largest axis group | Axes | Class | Lathe % | Next blocker with the residue set aside |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---|---:|---|
| arduino-uno-mounting-plate | typical | `curved_surface` | 2.3 | 0.6 | 279 | 97 | 0 | 0 | 3 | 7 | oblique, 49 % | 2 | rotational | 2 | planes `too_many_planes` |
| bambu-lab-x1-spacer-for-spoolholder | typical | `curved_surface` | 22.7 | 2.7 | 3031 | 0 | 3 | 0 | 97 | 12 | – | 0 | free form | 38 | cuts `inside` |
| bike-wall-mount-clip | typical | `curved_surface` | 15.1 | 0.0 | 12 | 0 | 100 | 0 | 0 | 0 | – | 0 | a few stray facets | 0 | holes_and_arcs `curved` |
| cardboard-spool-adapter | typical | `curved_surface` | 7.8 | 0.2 | 15 | 0 | 100 | 0 | 0 | 100 | – | 0 | a few stray facets | 18 | cuts `inside` |
| chip-clip-9000-standard-and-easy-open-versions | typical | `curved_surface` | 15.8 | 10.3 | 5721 | 40 | 54 | 2 | 4 | 4 | Z, 35 % | 11 | line | 38 | silhouettes `silhouette_self_touching` |
| creality-ender-extruder-knob | typical | `tilted` | 35.8 | 14.2 | 1906 | 2 | 16 | 9 | 73 | 3 | oblique, 0 % | 6 | free form | 50 | cuts `inside` |
| filament-clip-v8 | typical | `curved_surface` | 9.1 | 8.8 | 56957 | 18 | 82 | 0 | 0 | 2 | Y, 9 % | 2 | line | 44 | silhouettes `silhouette_self_touching` |
| lboxx-mounting-plate | typical | `curved_surface` | 10.9 | 0.0 | 3500 | 100 | 0 | 0 | 0 | 0 | Z, 25 % | 4 | rotational | 3 | silhouettes `silhouette_self_touching` |
| milwaukee-packout-wall-mount | typical | `curved_surface` | 3.1 | 0.5 | 21 | 0 | 100 | 0 | 0 | 94 | – | 0 | a few stray facets | 59 | cuts `inside` |
| print-in-place-simple-hinge-no-supports-needed | typical | `curved_surface` | 3.7 | 1.9 | 252 | 100 | 0 | 0 | 0 | 0 | Y, 63 % | 2 | rotational | 17 | cuts `inside` |
| remix-bambu-lab-spool-adapter-for-overture-cardb | typical | `curved_surface` | 18.1 | 0.0 | 4 | 0 | 100 | 0 | 0 | 100 | – | 0 | a few stray facets | 0 | cuts `inside` |
| super-simple-universal-controller-wall-mount-ps4 | typical | `curved_surface` | 10.4 | 1.6 | 200 | 0 | 93 | 0 | 7 | 100 | – | 0 | line, near-axis | 56 | silhouettes `silhouette_self_touching` |
| unifi-ap-mounting-plate-u6-lite-u6-u7-lite-ac-li | typical | `curved_surface` | 2.6 | 0.0 | 501 | 5 | 63 | 20 | 12 | 0 | oblique, 3 % | 3 | line | 87 | silhouettes `silhouette_self_touching` |
| beer-crate-battery-holder-aa-aaa-boxes | holdout | `curved_surface` | 2.2 | 0.7 | 348 | 50 | 50 | 0 | 0 | 0 | oblique, 4 % | 12 | line | 3 | cuts `inside` |
| bongo-cat-monitor-mount-cute-webcam-kitty-buddy | holdout | `curved_surface` | 72.1 | 39.1 | 7656 | 0 | 14 | 0 | 86 | 3 | Z, 0 % | 3 | free form | 15 | cuts `inside` |
| car-12v-plug-cover | holdout | `curved_surface` | 33.9 | 0.0 | 4 | 0 | 100 | 0 | 0 | 0 | – | 0 | a few stray facets | 69 | cuts `inside` |
| cat-key-hook | holdout | `curved_surface` | 6.6 | 0.3 | 372 | 84 | 0 | 16 | 0 | 0 | oblique, 42 % | 2 | rotational + line | 3 | cuts `inside` |
| compact-weekly-pill-box | holdout | `curved_surface` | 0.9 | 0.4 | 1746 | 47 | 10 | 43 | 0 | 19 | oblique, 4 % | 12 | mixed | 4 | cuts `too_many_inside` |
| desk-clamp-with-hook-topology-optimized | holdout | `curved_surface` | 16.4 | 4.3 | 9709 | 8 | 4 | 66 | 22 | 6 | oblique, 8 % | 1 | mixed | 25 | cuts `inside` |
| eibos-filament-dryer-plug | holdout | `tilted` | 53.0 | 7.3 | 80 | 0 | 100 | 0 | 0 | 100 | – | 0 | line, near-axis | 98 | cuts `inside` |
| ender-3-v3-seke-bed-handle | holdout | `curved_surface` | 21.0 | 10.3 | 774 | 40 | 41 | 4 | 14 | 0 | Z, 8 % | 9 | rotational + line | 29 | cuts `inside` |
| fillopening-with-plug-for-use-in-your-own-design | holdout | `curved_surface` | 43.6 | 15.8 | 1406 | 23 | 8 | 29 | 40 | 2 | Z, 11 % | 6 | mixed | 65 | silhouettes `silhouette_not_one` |
| gunrifle-wall-mount | holdout | `curved_surface` | 14.9 | 2.7 | 7828 | 29 | 3 | 0 | 67 | 5 | oblique, 29 % | 1 | free form | 35 | silhouettes `silhouette_self_touching` |
| meta-quest-3-lens-cover | holdout | `curved_surface` | 21.6 | 0.0 | 11 | 0 | 100 | 0 | 0 | 0 | – | 0 | a few stray facets | 0 | cuts `inside` |
| phone-holder-phone-stand-smartphone-holder-smartph | holdout | `curved_surface` | 3.8 | 0.6 | 144 | 0 | 100 | 0 | 0 | 0 | – | 0 | line | 0 | holes_and_arcs `curved` |
| portable-cable-organizer-winder | holdout | `curved_surface` | 35.1 | 11.9 | 12319 | 13 | 40 | 3 | 43 | 12 | Z, 8 % | 7 | mixed | 57 | silhouettes `silhouette_self_touching` |
| simple-yet-elegant-organic-catchall-tray-set | holdout | `tilted` | 31.8 | 0.0 | 1 | 0 | 100 | 0 | 0 | 100 | – | 0 | a few stray facets | 0 | silhouettes `silhouette_self_touching` |
| ski-and-pole-carrier-handle | holdout | `curved_surface` | 1.6 | 0.2 | 25 | 0 | 97 | 0 | 3 | 100 | – | 0 | a few stray facets | 0 | silhouettes `silhouette_self_touching` |
| stackable-tray | holdout | `curved_surface` | 0.5 | 0.2 | 7104 | 71 | 4 | 22 | 3 | 0 | X, 20 % | 7 | mixed | 26 | cuts `inside` |
| wall-mount-solution-for-mmu2s | holdout | `tilted` | 2.8 | 0.0 | 2 | 0 | 100 | 0 | 0 | 0 | – | 0 | a few stray facets | 2 | holes_and_arcs `curved` |
| xbox-controller-stand | holdout | `curved_surface` | 0.0 | 0.0 | 1 | 0 | 100 | 0 | 0 | 100 | – | 0 | a few stray facets | 0 | cuts `inside` |
| y-rod-holder | prusa-mk3s | `curved_surface` | 19.7 | 1.8 | 730 | 100 | 0 | 0 | 0 | 0 | oblique, 60 % | 2 | rotational | 40 | cuts `inside` |

Rotational, line, screw and free are percentages of the residue area; "largest axis group" is the
share of the residue one axis explains and whether that axis lies along X, Y or Z.

## Summary

| Class of the residue | Parts | Next blocker with it set aside |
|---|---:|---|
| A few stray facets (≤ 25, ≤ 0.5 % of the surface) | 10 | cuts 6, holes_and_arcs 2, silhouettes 2 |
| Rotational (≥ 90 %) | 4 | cuts 2, planes 1, silhouettes 1 |
| Rotational + line (≥ 80 %) | 2 | cuts 2 |
| Line (slanted planes, extrusions) | 5 | silhouettes 3, cuts 1, holes_and_arcs 1 |
| Line, mostly ≤ 0.5° off an axis | 2 | silhouettes 1, cuts 1 |
| Mixed (no class ≥ 50 %) | 5 | cuts 3, silhouettes 2 |
| Free form (≥ 50 % fits nothing) | 4 | cuts 3, silhouettes 1 |

- **The residue is small.** Median 0.6 % of the surface; in 10 parts it is 1–25 stray facets
  (`along_axes` leaves a facet whose tilt over its extent exceeds the tolerance). The refusal
  `curved_surface` still names a cylinder or sphere because `into_tilted_detail` classifies the
  whole mesh's tilted facets, not the residue — the report misleads about what blocks the part.
- **Rotational residue is real but local.** In 6 parts (hinge knuckles about Y, countersinks
  and cone tips on plates, the y-rod holder's oblique bores) most of the residue is rotational,
  but spread over 2–9 axes and at most 63 % on one; nowhere is the residue one revolve.
- **The next blocker is elsewhere for every part.** With the residue set aside, 17 parts stop at
  `cuts.inside` (+1 `too_many_inside`), 9 at `silhouette_self_touching`, 3 at
  `holes_and_arcs.curved`, 1 each at `silhouette_not_one` and `too_many_planes`. No part reaches
  the volume checks, so reading the residue as features — revolve or otherwise — would not flip
  a part on its own today.
- **Lathes.** Over all 108 parts, two have ≥ 95 % of their surface consistent with one revolve:
  the eibos dryer plug (98 %, stopped at `faces` by 80 near-axis facets of its turned wall) and
  the plant-pot saucer (95 %, `silhouettes.too_many_edges`). The IKEA Skådis spacer (88 %) is a
  revolved body with two pins and a square pocket on its top. These are parts the combined
  recogniser cannot reach anyway; a whole-part revolve would bypass it.

## Recommendation

1. **Revolve now only as a whole-part lathe recogniser** (meridian profile revolved about the
   axis the kinematic fit finds, X/Y/Z first): general, exact-or-nothing, small; +2 parts
   directly (eibos plug, plant-pot saucer), probably +1 more once the combined features on its
   cap are read on top of it (Skådis spacer). This is the only form of revolve with a measurable
   rate gain now.
2. **Revolve as a feature inside the combined recogniser waits** until 11.3/11.2's blockers are
   cleared: the rotational residue it would explain is local (countersinks, knuckles, oblique
   bores) and every such part stops at `cuts.inside` or a silhouette next.
3. **Report fix, cheap and general:** let `into_tilted_detail` classify the gate's residue
   (`tilted_residue`) rather than the whole mesh, and say when it is only a few stray facets, so
   the compatibility page and the refusal name the real blocker. It flips no part.
4. Free-form residue (4 parts: knurls, figurines, organic shapes) stays a mesh.
