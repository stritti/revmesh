# The wide Printables corpus

The seven vendored Printables parts (`plugin/revmesh/tests/printables`) were picked because they
can be checked against their authors' sources, and the six Prusa MK3S parts are mesh2cad's
benchmark: neither says how revmesh does on the parts people actually print. This corpus does
(roadmap 8.3). It decides the order of the recogniser work on data instead of guesses.

## How the parts were chosen

On 2026-12-01, for each of nine searches on Printables (bracket, mounting plate, spacer, wall
mount, clip, hinge, knob, adapter, enclosure), the first five models in the search's own order
licensed CC0 or CC BY (no NC, ND or SA), and of each model its first STL file up to 10 MB:
45 parts, chosen without looking at them, so the rate is not tuned to what revmesh knows.
`scripts/fetch-printables-corpus.sh target/corpus/printables` downloads them (each checked
against its SHA-256); they are not committed. CI's `recognition rate` job measures them with
`cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/printables`.

## What the rate says (2026-12-01)

**2 of 45 recognised** (the Space Pi vent spacer as a profile, the Nylock tool as a combined
part), 43 kept as a mesh. The reasons the import reports are the plate recogniser's (it is
tried first); asking the plate, combined and stack recognisers one by one shows the same gap:

- **Rounded or chamfered edges are the gap.** On 38 of the 43, the combined recogniser stops at
  `reason.combined.tilted`: faces neither square to an axis nor along one. These are the
  rounded edges and corners of printed parts: where two rounded edges meet, the surface curves
  both ways. The share of such surface (column "curved" below, by facet area) is 3.7 % for the
  median part, at least 0.5 % on 36 parts and over 15 % on 10 (mostly knobs, knurls and hooks).
  Rounds or chamfers on some of a part's edges (roadmap 8.4) are therefore the first gap to
  close; the Prusa parts point the same way (bed-side 45° chamfers along their outlines).
- **Eight parts have no such surface** (curved under 0.5 % and no slanted plane): the two
  recognised, and six near misses, each refused for its own reason: a rounded outline with arc
  sides (`filament-clip`), faces inside the part that the combined recogniser reads as no straight cut
  (`framework-laptop-16-trackpad-spacer`, `new-enclosure-of-flashforge-ad5x`), a volume off the
  gate (`trash-bag-clip`), a top face that is not flat (`modular-enclosure-for-3d-printer`) and
  a few tilted facets (`flashforge-adventurer-5m-enclosure`). They are the cheap wins after 8.4.
- Knurled knobs and organic hooks will stay meshes for a long time: their surfaces are no
  extrusions with rounded edges.

To see what kind of surface stops a part,
`python3 scripts/surface-classes.py target/corpus/printables/*.stl` splits each part's surface by
facet area into planes square to an axis, planes along one, curves along one, slanted planes and
doubly curved surface.

## The parts

Not covered by revmesh's MIT licence and not redistributed here: each stays its author's, under
the licence named. "Curved" is the share of doubly curved surface.

| File (original name) | Model | Author | Licence | Search | Curved | Result |
|---|---|---|---|---|---|---|
| `ender-3-v3-se-25-40mm-fan-bracket-low-profile.stl` (`25mm-40mm shroudV8.stl`) | [Ender 3 V3 SE 25-40mm fan bracket - Low profile](https://www.printables.com/model/718283) | [KILLbabylon](https://www.printables.com/@JacekTyras_250926) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | bracket | 4.7 % | mesh (`reason.plate.not_closed`) |
| `bambu-lab-p1p-ptfe-tube-bracket.stl` (`ptfe bracket outer plate.stl`) | [Bambu Lab P1P ptfe tube bracket](https://www.printables.com/model/333616) | [thrutheframe](https://www.printables.com/@thrutheframe) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | bracket | 16.2 % | mesh (`reason.plate.not_closed`) |
| `corner-bracket-collection.stl` (`h1.stl`) | [Corner Bracket Collection](https://www.printables.com/model/1108084) | [Roman](https://www.printables.com/@RomanZelenak_1104777) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | bracket | 2.8 % | mesh (`reason.plate.not_closed`) |
| `shelf-bracket.stl` (`shelf_bracket_left.stl`) | [Shelf bracket](https://www.printables.com/model/264348) | [remizik](https://www.printables.com/@remizik_230778) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | bracket | 0.3 % | mesh (`reason.plate.not_closed`) |
| `90-degree-bracket-for-2020-extrusion-for-ender-5.stl` (`90_Degree_Brack_for_2020_Extrusion_Small_4bolt.stl`) | [90 Degree Bracket for 2020 Extrusion for Ender-5, Pro, Plus](https://www.printables.com/model/82832) | [EB3D_Printing](https://www.printables.com/@EB3D_Printing_172978) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | bracket | 6.0 % | mesh (`reason.plate.not_closed`) |
| `arduino-uno-mounting-plate.stl` (`Arduino_Uno_Mount.stl`) | [Arduino Uno Mounting Plate](https://www.printables.com/model/204147) | [Chris Morgan](https://www.printables.com/@ChrisMorgan_29286) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | mounting plate | 1.4 % | mesh (`reason.boss.unknown`) |
| `lboxx-mounting-plate.stl` (`Clip_LBoxx_repaired_1.stl`) | [LBOXX Mounting plate](https://www.printables.com/model/171174) | [WHerzog](https://www.printables.com/@WHerzog) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | mounting plate | 5.5 % | mesh (`reason.plate.not_closed`) |
| `unifi-ap-mounting-plate-u6-lite-u6-u7-lite-ac-li.stl` (`Unifi U6 Lite Mounting Plate.stl`) | [UniFi AP Mounting Plate - U6 Lite, U6+, U7 Lite, AC Lite, AC LR](https://www.printables.com/model/660502) | [hadigar](https://www.printables.com/@hadigar_558608) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | mounting plate | 2.5 % | mesh (`reason.boss.unknown`) |
| `micro-servo-sg90-round-mounting-plate.stl` (`servo_mount_disc.stl`) | [Micro-servo (SG90) round mounting plate](https://www.printables.com/model/81715) | [mavu](https://www.printables.com/@mavu_21683) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | mounting plate | 5.0 % | mesh (`reason.boss.unknown`) |
| `blum-clip-mounting-plate-jig.stl` (`Blum_CLIP_Mounting_Plate_Jig.stl`) | [Blum CLIP Mounting Plate Jig](https://www.printables.com/model/143579) | [Friedmutant](https://www.printables.com/@Friedmutant) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | mounting plate | 1.6 % | mesh (`reason.face.several_outlines`) |
| `creality-space-pi-air-vent-gap-spacer.stl` (`Creality Space Pi - Air Vent Gap Spacer - 2mm.stl`) | [Creality Space Pi - Air Vent Gap Spacer](https://www.printables.com/model/812162) | [OndraM](https://www.printables.com/@OndraM) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | spacer | 0.0 % | profile |
| `bambu-lab-x1-spacer-for-spoolholder.stl` (`X1_spacer_spoolholder2.stl`) | [Bambu Lab X1 Spacer for spoolholder](https://www.printables.com/model/272204) | [Coat](https://www.printables.com/@Coat) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | spacer | 4.9 % | mesh (`reason.plate.not_closed`) |
| `ikea-skadis-spacer.stl` (`Ikea_Skadis_spacer_24mm.stl`) | [Ikea Skadis Spacer](https://www.printables.com/model/137742) | [jcq](https://www.printables.com/@jcq_194086) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | spacer | 75.1 % | mesh (`reason.plate.not_closed`) |
| `framework-laptop-16-trackpad-spacer.stl` (`FL16 Trackpad Spacer v16.2.stl`) | [Framework Laptop 16 Trackpad Spacer](https://www.printables.com/model/804797) | [TDCB](https://www.printables.com/@_21338) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | spacer | 0.0 % | mesh (`reason.boss.unknown`) |
| `nylock-mod-spacer-tool.stl` (`Nylock Tool.stl`) | [Nylock Mod Spacer Tool](https://www.printables.com/model/20656) | [Jackv_Makes](https://www.printables.com/@Jackv_Makes_37653) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | spacer | 0.0 % | combined |
| `guitar-wall-mount.stl` (`Asymetric Wall Banjo hanger_36mm (skivvie).stl`) | [Guitar wall mount](https://www.printables.com/model/90461) | [XYZ_Pierre](https://www.printables.com/@XYZ_Pierre_185077) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | wall mount | 49.2 % | mesh (`reason.boss.unknown`) |
| `milwaukee-packout-wall-mount.stl` (`Milwaukee Packout DBL-2.stl`) | [Milwaukee Packout Wall Mount](https://www.printables.com/model/357256) | [Sean&Lucia](https://www.printables.com/@SeanLucia_463435) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | wall mount | 2.8 % | mesh (`reason.face.touches`) |
| `bike-wall-mount-clip.stl` (`bike-wall-mount-49mm.stl`) | [Bike Wall Mount Clip](https://www.printables.com/model/5609) | [ensoniq2k](https://www.printables.com/@ensoniq2k_15177) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | wall mount | 8.2 % | mesh (`reason.plate.not_closed`) |
| `lego-speed-champions-wall-mount.stl` (`LEGO_speed_champions_wall_mount_v2.stl`) | [Lego Speed Champions wall mount](https://www.printables.com/model/585326) | [Daan Kleinen](https://www.printables.com/@DaanKleinen_445825) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | wall mount | 2.4 % | mesh (`reason.plate.not_closed`) |
| `super-simple-universal-controller-wall-mount-ps4.stl` (`mount.stl`) | [Super Simple Universal Controller Wall Mount (PS4,XBOX,SWITCH)](https://www.printables.com/model/9777) | [GLeZz](https://www.printables.com/@GLeZz) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | wall mount | 1.6 % | mesh (`reason.face.several_outlines`) |
| `filament-clip-v8.stl` (`filament_clip_v8.stl`) | [Filament Clip V8](https://www.printables.com/model/3458) | [MrMinion](https://www.printables.com/@MrMinion_12568) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | clip | 9.0 % | mesh (`reason.face.several_outlines`) |
| `chip-clip-9000-standard-and-easy-open-versions.stl` (`Chip Clip 9000.stl`) | [Chip Clip 9000, Standard and easy-open versions](https://www.printables.com/model/938715) | [Martin_au](https://www.printables.com/@Martin_au) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | clip | 8.4 % | mesh (`reason.boss.unknown`) |
| `trash-bag-clip.stl` (`trash_bag_clip.stl`) | [Trash bag clip](https://www.printables.com/model/585189) | [John](https://www.printables.com/@John_56680) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | clip | 0.0 % | mesh (`reason.plate.volume`) |
| `cable-organizer-clip-easy-to-open-print-in-place.stl` (`CableClip 20mm.stl`) | [Cable Organizer / Clip - Easy to open, Print in place](https://www.printables.com/model/1215835) | [Barto](https://www.printables.com/@Barto) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | clip | 5.4 % | mesh (`reason.boss.unknown`) |
| `filament-clip.stl` (`filament_clip.stl`) | [Filament clip](https://www.printables.com/model/118104) | [Valec](https://www.printables.com/@Valec) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | clip | 0.0 % | mesh (`reason.outline.rounded_and_arcs`) |
| `reversible-hinge.stl` (`Double Sided Hinge.stl`) | [Reversible Hinge](https://www.printables.com/model/107612) | [ImAThingsGuy](https://www.printables.com/@ImAThingsGuy) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | hinge | 21.7 % | mesh (`reason.plate.not_closed`) |
| `hidden-hinge.stl` (`hinge_arm_a_x1.stl`) | [Hidden Hinge](https://www.printables.com/model/1220639) | [hartk1213](https://www.printables.com/@hartk) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | hinge | 4.8 % | mesh (`reason.face.several_outlines`) |
| `hinge-print-in-place-optimized-for-3d-printing.stl` (`hinge.stl`) | [Hinge Print In Place (optimized for 3D printing)](https://www.printables.com/model/49060) | [MajorOCD](https://www.printables.com/@MajorOCD) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | hinge | 7.0 % | mesh (`reason.face.no_top_outline`) |
| `snap-fit-modular-hinge-for-3d-printing-step-stl-.stl` (`Snap-Fit_Hinge_Demo_Lid_STL_v1.0.stl`) | [Snap-Fit Modular Hinge for 3D Printing (STEP + STL Demo)](https://www.printables.com/model/1551870) | [Iker Libano | KNIN Custom](https://www.printables.com/@KNIN_Custom) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | hinge | 1.2 % | mesh (`reason.face.no_bottom_outline`) |
| `print-in-place-simple-hinge-no-supports-needed.stl` (`print-in-place parameterized simple hinge v4.stl`) | [Print-in-Place Simple Hinge (no supports needed)](https://www.printables.com/model/882612) | [EcoDad](https://www.printables.com/@EcoDad) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | hinge | 3.7 % | mesh (`reason.face.no_top_outline`) |
| `star-grip-knob-sterngriff-m3-m4-m5-m6-m8-m10.stl` (`star-gripf_M3.stl`) | [star grip / Knob / Sterngriff M3, M4, M5, M6, M8, M10](https://www.printables.com/model/334088) | [genja](https://www.printables.com/@genja) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | knob | 29.4 % | mesh (`reason.plate.not_closed`) |
| `knurled-knob.stl` (`Prusa_Knob_20mm_FlatTop.stl`) | [Knurled Knob](https://www.printables.com/model/47011) | [rtm](https://www.printables.com/@artemonic) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | knob | 37.1 % | mesh (`reason.plate.not_closed`) |
| `professional-ender-3-v2-extruder-motor-knob.stl` (`Extruder_Motor_Knob_Knurled_X-Large.stl`) | [Professional Ender 3 v2 Extruder Motor Knob](https://www.printables.com/model/145380) | [K2_Kevin](https://www.printables.com/@K2_Kevin) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | knob | 16.7 % | mesh (`reason.plate.not_closed`) |
| `knurled-screw-knob-nut-m3-m4-m5-m6-m8.stl` (`knurled_screw-nut-M3.stl`) | [Knurled Screw /Knob/ Nut M3, M4, M5, M6, M8](https://www.printables.com/model/328149) | [genja](https://www.printables.com/@genja) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | knob | 65.1 % | mesh (`reason.hole.no_floor`) |
| `creality-ender-extruder-knob.stl` (`Ender3_Extruder_Knob.stl`) | [Creality Ender Extruder Knob](https://www.printables.com/model/196893) | [ellegamee](https://www.printables.com/@ellegamee) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | knob | 35.3 % | mesh (`reason.plate.not_closed`) |
| `223022422260-to-2280-m2-adapter-ssd.stl` (`2230_to_2280-remix.stl`) | [2230/2242/2260 to 2280 m.2 adapter ssd](https://www.printables.com/model/217264) | [nzalog](https://www.printables.com/@nzalog) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | adapter | 0.8 % | mesh (`reason.mesh.not_manifold`) |
| `remix-bambu-lab-spool-adapter-for-overture-cardb.stl` (`Bambu-filamentHub - Overture.stl`) | [REMIX-Bambu Lab Spool Adapter for Overture Cardboard Spools](https://www.printables.com/model/426799) | [Sluggles](https://www.printables.com/@Sluggles) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | adapter | 3.7 % | mesh (`reason.face.several_outlines`) |
| `ikea-skadis-skadis-wall-mount-screw-adapter.stl` (`Skadis_ScrewAdapter.stl`) | [IKEA SKÅDIS / SKADIS wall mount screw adapter](https://www.printables.com/model/135908) | [Kilian](https://www.printables.com/@Kilian_220917) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | adapter | 16.3 % | mesh (`reason.face.several_outlines`) |
| `one-hand-multimeter-probe-tweezer-adapter.stl` (`sondy.stl`) | [One-Hand Multimeter Probe Tweezer Adapter](https://www.printables.com/model/1476330) | [Mateusz Tokarz](https://www.printables.com/@MateuszTokarz) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | adapter | 2.8 % | mesh (`reason.face.several_outlines`) |
| `cardboard-spool-adapter.stl` (`carboard-spool-adapter.stl`) | [Cardboard Spool Adapter](https://www.printables.com/model/241319) | [VACInc](https://www.printables.com/@VACInc) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | adapter | 6.7 % | mesh (`reason.plate.not_closed`) |
| `flashforge-adventurer-5m-enclosure.stl` (`Shielding Plate.STL`) | [FLASHFORGE ADVENTURER 5M ENCLOSURE](https://www.printables.com/model/756373) | [Allar3D](https://www.printables.com/@Allar3D_1204273) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | enclosure | 0.1 % | mesh (`reason.plate.not_closed`) |
| `modular-enclosure-for-3d-printer.stl` (`Connector.stl`) | [Modular Enclosure for 3D printer](https://www.printables.com/model/681278) | [Tyler Spurgeon](https://www.printables.com/@TylerSpurgeon_673940) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | enclosure | 0.1 % | mesh (`reason.plate.not_flat`) |
| `ikea-platsa-modular-dual-prusa-enclosure-minimk3.stl` (`platsa_lamp_wo_switch_lr.stl`) | [Ikea Platsa Modular Dual Prusa Enclosure  (MINI/MK3s/Bear)](https://www.printables.com/model/51298) | [padigree](https://www.printables.com/@padigree) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | enclosure | 1.8 % | mesh (`reason.face.several_outlines`) |
| `ikea-lack-enclosure.stl` (`BASE_CORNER_FR.stl`) | [Ikea Lack Enclosure](https://www.printables.com/model/388132) | [pjp_innovation](https://www.printables.com/@pjp_innovation) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | enclosure | 1.6 % | mesh (`reason.plate.not_closed`) |
| `new-enclosure-of-flashforge-ad5x.stl` (`A1.stl`) | [New Enclosure of Flashforge AD5X](https://www.printables.com/model/1317655) | [PeterLu](https://www.printables.com/@PeterLu_39806) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | enclosure | 0.0 % | mesh (`reason.plate.not_closed`) |
