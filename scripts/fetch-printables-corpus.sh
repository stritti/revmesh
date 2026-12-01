#!/usr/bin/env bash
# Downloads 45 printed parts shared on Printables under CC0 or CC BY into a directory, for the
# recognition rate on typical printed parts (roadmap 8.3):
#
#   scripts/fetch-printables-corpus.sh target/corpus/printables
#   cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/printables
#
# Chosen without looking at the parts, so the rate is not tuned to what revmesh already knows:
# on 2026-12-01, for each of nine searches (bracket, mounting plate, spacer, wall mount, clip,
# hinge, knob, adapter, enclosure), the first five models under CC0 or CC BY, and of each its
# first STL file up to 10 MB. Authors, links and licences: research/printables-corpus.md. They are
# downloaded rather than committed (the vendored test files stay the seven in
# plugin/revmesh/tests/printables); each is checked against its SHA-256. See docs/development.md.
set -euo pipefail

dir=${1:-target/corpus/printables}
parts=(
  "ender-3-v3-se-25-40mm-fan-bracket-low-profile 977d3f6c48c7873c0dca787fc71443e8a3ad16370bd571befd835982978f6fda https://files.printables.com/media/prints/718283/stls/5651123_abebf8e7-8733-484b-9b2e-4f14046069d8_48003d18-69fe-4634-a3e3-73338302afcb/25mm-40mm-shroudv8.stl"
  "bambu-lab-p1p-ptfe-tube-bracket 0fef4cd1483c3bc30ae3c04763b354486ec5af9e166675abfd77f6d30179253a https://files.printables.com/media/prints/333616/stls/2861380_389b9f5d-3064-410d-bcd5-3189070209ee/ptfe-bracket-outer-plate.stl"
  "corner-bracket-collection efa7f0c94cffcdcadc0bf1ffb5fdee67a98562c917983dda39a8ee197936673c https://files.printables.com/media/prints/1108084/stls/8372659_81740eda-7e41-40f8-a6a0-92e82b5ce5db_7cae8284-f50d-4097-b8e5-24810cb77759/h1.stl"
  "shelf-bracket 6c62dcecb78c3073a71ab167abcc566b9d0c8a97d21f14355e5c758b2a3f55d5 https://files.printables.com/media/prints/264348/stls/2357397_91932b53-7ca8-4f2e-b8ea-c58842c3bd12/shelf_bracket_left.stl"
  "90-degree-bracket-for-2020-extrusion-for-ender-5 b915bd1d21ee88533e2bc15853a1277e45afefae88621ed557e86b2108b24fb5 https://files.printables.com/media/prints/82832/stls/886068_0930479f-bb88-4a48-b1da-a247aab60a68/90_degree_brack_for_2020_extrusion_small_4bolt.stl"
  "arduino-uno-mounting-plate fc8406c93abf0856c0be37a1353e85ae679d54851cc3ee067cdd92c75a017551 https://files.printables.com/media/prints/204147/stls/1877672_8c86d6d3-fec6-49a6-abd0-f971a299a2d9/arduino_uno_mount.stl"
  "lboxx-mounting-plate 0fd6f5ab53eaab8e021d64babe64503902da9dda15796b504d05d4238fe6f212 https://files.printables.com/media/prints/171174/stls/1612426_69471bfa-ffc9-449d-b704-f9d3c67d4d05/clip_lboxx_repaired_1.stl"
  "unifi-ap-mounting-plate-u6-lite-u6-u7-lite-ac-li 6fa55fa6873328fa0eb36b72aebf5ba53296800634a46a740ba8732a0b7ff9d4 https://files.printables.com/media/prints/660502/stls/5204009_3f3ca6c1-168d-4555-a19d-644c391262cb_c581093e-4aeb-476c-992b-a248fd5cb175/unifi-u6-lite-mounting-plate.stl"
  "micro-servo-sg90-round-mounting-plate add8ff2d91313a1104504f842226e222c5316ea767564cf4e5fc38ef256bd5b8 https://files.printables.com/media/prints/81715/stls/874522_869f87e3-635a-4365-9903-ac3f4d09ff7e/servo_mount_disc.stl"
  "blum-clip-mounting-plate-jig cc6b5e013f28d5a646a55dc3a92347b8ac61809f3501af1331f544452170e799 https://files.printables.com/media/prints/143579/stls/1359079_79147898-9a69-4f33-9efb-195e6a625c4a/blum_clip_mounting_plate_jig.stl"
  "creality-space-pi-air-vent-gap-spacer 4fe02c0f9b621ffd5a4a9f02267c88ce0b4b931d4dcca2b413ea8c594d46c646 https://files.printables.com/media/prints/812162/stls/6278748_fb93610f-9f9e-41e3-9254-9cd314717cd8_c7c576ff-efae-4e63-a87a-0d95d9935e37/creality-space-pi-air-vent-gap-spacer-2mm.stl"
  "bambu-lab-x1-spacer-for-spoolholder e90a21d42d14f321c600e4411013c3c61757304a0a59b47d7266d31af2a5cd88 https://files.printables.com/media/prints/272204/stls/2523679_4125f424-21e4-4235-8014-1250a63666c4/x1_spacer_spoolholder2.stl"
  "ikea-skadis-spacer 129747ce57d7786bb7ca0c45a28b83845a6889625780205934bc885134e1872b https://files.printables.com/media/prints/137742/stls/1311776_978c198b-0cba-4725-be58-3732bb390944/ikea_skadis_spacer_24mm.stl"
  "framework-laptop-16-trackpad-spacer 37b88cfda6c37c2726509eadda75b5c72a9b4369b9fae7ed2ca0014d4953236a https://files.printables.com/media/prints/94d5d833-36a9-4c12-98ad-6319e3f60907/stls/9901825_a2fe684e-4375-447c-9e89-73a91d060bfe_b9dc854a-a7c5-4481-81a2-1521187fa59d/fl16-trackpad-spacer-v162.stl"
  "nylock-mod-spacer-tool 14559e6f51a1c0bec9a4b38436357716c436d32539392436c332368f9753bdf7 https://files.printables.com/media/prints/20656/stls/5703614_2028a32d-9fe2-494f-ade6-49c13f7003fb_92bc31b3-b1c5-4d59-aab6-bc18303f2448/nylock-tool.stl"
  "guitar-wall-mount 6361343b3863632e258f4eaa995b5a610a50c891735bb5ecff1bd98dcfe00269 https://files.printables.com/media/prints/90461/stls/5939075_061f6953-d5e9-4b7d-b5a3-b9ef2e061cc7_09a6d78b-62f5-46f5-bb1d-a4bdfbfaf251/asymetric-wall-banjo-hanger_36mm-skivvie.stl"
  "milwaukee-packout-wall-mount c3bb9bc35d0e6cefb65d9ce48e8e39b467944f94c7ce346c03ba6235864faf83 https://files.printables.com/media/prints/357256/stls/3027517_85feeec9-7288-480e-bf52-cc099b54a51f/milwaukee-packout-dbl-2.stl"
  "bike-wall-mount-clip 8d6dfe945a59af609276f0ef9d8cc686dd49e56e73f6de960bb661a5dc755c44 https://files.printables.com/media/prints/5609/stls/36743_9c5eee64-7588-426b-8b6a-48fa80730987/bike-wall-mount-49mm.stl"
  "lego-speed-champions-wall-mount eee24cb20b85ac6edd256b19d76c3be05e016558a5893be2cb8afbdaa5154c45 https://files.printables.com/media/prints/585326/stls/5250859_9a2ade1c-a0c7-42fa-bf57-cff4f05a3990_7d0ec261-3f28-4985-9ec2-b2d850db8907/lego_speed_champions_wall_mount_v2.stl"
  "super-simple-universal-controller-wall-mount-ps4 14f1a2c3b080b61c2ee6015f24f69b0599292e1bb2019e282bd7223f994ceab5 https://files.printables.com/media/prints/9777/stls/79568_3c28daf5-8e5a-4e11-aeae-668f6c8681ff/mount.stl"
  "filament-clip-v8 079e082290b1650d9f487a2be0237a95b91c5220cb30df17526126d28fd56332 https://files.printables.com/media/prints/3458/stls/22123_33ea3bb3-64ba-4e81-8f27-5c8119e3e807/filament_clip_v8.stl"
  "chip-clip-9000-standard-and-easy-open-versions b756713cc73568884cda16805709826b36fe57639e0b87e7712e9772d383e2ac https://files.printables.com/media/prints/938715/stls/7404605_9265102d-4ccb-4db1-8cf4-9fae6cbccf11_5fbdde7e-75b2-40ae-9397-6a12bdfdb594/chip-clip-9000.stl"
  "trash-bag-clip 63236c87fe8fa1e3e71fd8570e6fa6ee96a4a151f88d82ee0c2a5e8c0d39e553 https://files.printables.com/media/prints/585189/stls/4668040_fe8218b9-8392-4365-86b5-e787a8438359/trash_bag_clip.stl"
  "cable-organizer-clip-easy-to-open-print-in-place 65bb3ec5ec6bcd43956578e9d5f0dab3b6bc12a39b354cdf9a59e90453ca982b https://files.printables.com/media/prints/1215835/stls/9124245_5baa07c7-6743-4c2c-a533-df475c762b99_9a9e0a38-07ca-4bd5-8008-ff8917d3f1a8/cableclip-20mm.stl"
  "filament-clip 3dc75f5f11c8fe4ca05c464e019211a469842455dcc59fd13dbb477563f8a074 https://files.printables.com/media/prints/118104/stls/1150669_c87754f3-c1b2-411d-a794-f1652e2d5a93/filament_clip.stl"
  "reversible-hinge 72e2ebf16c6efd6d078f7279eece5da2987cbcc3560e2b294398f7f6f10d4c0a https://files.printables.com/media/prints/107612/stls/1069480_743ed805-cfb8-45f3-9e32-f1752c46e3fe/double-sided-hinge.stl"
  "hidden-hinge 068b0f3a713e56e0e772f5eef9a7768f75da1820d38dad052bc7d9227e09cf96 https://files.printables.com/media/prints/1220639/stls/9155959_2c4ee0d2-e607-470a-bce9-722464f4eb60_bcdc02b4-150c-42d8-b7a2-06b89c28e472/hinge_arm_a_x1.stl"
  "hinge-print-in-place-optimized-for-3d-printing aba70342b273e5667ea3270f81ac65517278600c8d22a7b9db257fa08ca2eba8 https://files.printables.com/media/prints/49060/stls/488981_cf114384-4955-4a0c-bac5-8534aabe93fd/hinge.stl"
  "snap-fit-modular-hinge-for-3d-printing-step-stl- 55da40f94a1a609e7eb0fdc4bb96aab54b4b4910aed6e8bf25d9b5de7b93399f https://files.printables.com/media/prints/18263b7f-f260-4a40-8e3b-0e92be133116/stls/11721583_9e88f5a9-86f4-4404-a843-a7d34cfedd7a_e8c40fb0-adbf-4ed3-b003-600fd1af6e43/snap-fit_hinge_demo_lid_stl_v10.stl"
  "print-in-place-simple-hinge-no-supports-needed 4741e633b91562e26c467c3b1969f8f4b2a39052b3b0b9f0c56bd59d564ee27c https://files.printables.com/media/prints/882612/stls/6819505_b464f772-3f1f-4e78-8bb3-f91b16c15e8a_9436f24a-db4a-4058-9aad-c0fb5806fa96/print-in-place-parameterized-simple-hinge-v4.stl"
  "star-grip-knob-sterngriff-m3-m4-m5-m6-m8-m10 bb6e2389f0818198cb644e509572191972de72c91700b27f49b6e897dd02d2ca https://files.printables.com/media/prints/334088/stls/5943185_ebe12987-6516-4137-98c3-e2ac332c37a7_d7f67fea-6c86-49ce-b8a9-7cbb703ecd74/star-gripf_m3.stl"
  "knurled-knob 0e49702d528b223c71127cd943542cc44b7da311f8749b4b18fb7be7f3cb9bf3 https://files.printables.com/media/prints/47011/stls/653952_99cd4a5c-0811-4bfb-a94d-cb2e1c75cc11/prusa_knob_20mm_flattop.stl"
  "professional-ender-3-v2-extruder-motor-knob 08f7311fa680ad8e92cff81492392a35569bae2a033aecc60f91c7da9ebac935 https://files.printables.com/media/prints/145380/stls/1373645_11b78e4a-af6e-4cdc-86ac-f9859b644f91/extruder_motor_knob_knurled_x-large.stl"
  "knurled-screw-knob-nut-m3-m4-m5-m6-m8 8cd1d491405f1ad706f2715d00d65fb556129b02e65e2acdf3c773487d193e82 https://files.printables.com/media/prints/328149/stls/2823496_7113dbfc-84ef-4014-9747-495030d8570c/knurled_screw-nut-m3.stl"
  "creality-ender-extruder-knob 52a37be762cdfc505e5c2187348d7a2085fbf59965cdf81d0e03b89182c4aa10 https://files.printables.com/media/prints/196893/stls/1821489_55852352-f9f6-4ac7-866a-0227e0378ff7/ender3_extruder_knob.stl"
  "223022422260-to-2280-m2-adapter-ssd 466d42cb5b44cfe89668f7a1c60f3870a5492c17ef3b5446687f29177bfc7d39 https://files.printables.com/media/prints/217264/stls/1982479_7e82126a-b2b5-4d07-814f-bdfb35769424/2230_to_2280-remix.stl"
  "remix-bambu-lab-spool-adapter-for-overture-cardb 2f909cb43314f42251a748a058b4ca8306cbc5489c556bb0456c58424b5ba6ba https://files.printables.com/media/prints/426799/stls/3532194_1f3c55e4-81d9-463c-bf94-fbbe24e7a460/bambu-filamenthub-overture.stl"
  "ikea-skadis-skadis-wall-mount-screw-adapter 6523457233b0df44b5bb58af2f1bb13b747d3d785871ce1cf687b09601b17961 https://files.printables.com/media/prints/135908/stls/1297158_d72e0ac3-dbad-465e-9746-7253fc757dba/skadis_screwadapter.stl"
  "one-hand-multimeter-probe-tweezer-adapter e676e92d79170a99b8e90bb973c50d50d6f2bec5c5976e4864f14ec2c59b0afe https://files.printables.com/media/prints/83110ad4-4e6d-4943-9119-be39e3c935c4/stls/11127099_ff5af2ea-aeb5-4c85-b23e-07f641929274_0899e55d-3abc-4e37-9177-36e987f41510/sondy.stl"
  "cardboard-spool-adapter efbc6eb6e1050f242f9dba1f04c5674e1bf590fb927a99fc19f7fafb1d17ba91 https://files.printables.com/media/prints/241319/stls/2178695_82e8a1c7-d355-498d-a110-e3ba0d589687/carboard-spool-adapter.stl"
  "flashforge-adventurer-5m-enclosure 6f44ef5c6c02fd3f0fdf29e14c0fd5e945d5661b14fb37cdb34e51b25da0b2ed https://files.printables.com/media/prints/756373/stls/5899057_941aa2da-a4a5-429d-91c0-aaa64eae7734_cd82076f-3f91-4af7-af27-7f3fb279977a/shielding-plate.stl"
  "modular-enclosure-for-3d-printer b2380507bb1e38c2fc04b998d958d8817b7dbf2675302902ccee3abb9f3fdaf6 https://files.printables.com/media/prints/681278/stls/5498478_be7df403-2efd-4a8a-ac53-7fe79923b943_e2c398da-205d-4610-9a27-9d73885c966a/connector.stl"
  "ikea-platsa-modular-dual-prusa-enclosure-minimk3 5acfc1fb4469544d9513348a7977f421107097f7aeeabd6e66e8c1a446a0fdc8 https://files.printables.com/media/prints/51298/stls/506513_bc213a3b-ec54-405f-bf93-f308e8af63e6/platsa_lamp_wo_switch_lr.stl"
  "ikea-lack-enclosure 834ecd65f8c0f82585615042dda85ce822793b1520b820a08614a66beafe89d6 https://files.printables.com/media/prints/388132/stls/3248625_5675679e-e170-4fbd-82dc-fff944d71c93/base_corner_fr.stl"
  "new-enclosure-of-flashforge-ad5x 600cb909294f6139319c8726a4ae1ef644a4cd38b0f7079f4bda25d19f7bf31e https://files.printables.com/media/prints/44adfc70-78fb-44ff-b812-0aaf12551f14/stls/9941450_61e36a05-6c34-4800-a8fa-980bddc64406_1f38e0ee-1e15-4070-a349-1f976987d0e7/a1.stl"
)

mkdir -p "$dir"
for entry in "${parts[@]}"; do
  read -r name sha url <<<"$entry"
  file="$dir/$name.stl"
  if [ ! -s "$file" ] || ! echo "$sha  $file" | sha256sum --check --status; then
    curl -fsSL --retry 3 -o "$file" "$url"
    echo "$sha  $file" | sha256sum --check --quiet
  fi
done
echo "${#parts[@]} Printables parts in $dir"
