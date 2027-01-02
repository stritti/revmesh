# Changelog

## [0.20.0](https://github.com/stritti/revmesh/compare/v0.19.1...v0.20.0) (2027-01-02)


### Features

* read engraved letters and clipped arcs, add 50 new real parts (roadmap 11.3) ([#421](https://github.com/stritti/revmesh/issues/421)) ([81066d9](https://github.com/stritti/revmesh/commit/81066d91013325c0b8a00cb16838e7600e389b7f))
* read ridges and cuts that run into one another (roadmap 11.3) ([#432](https://github.com/stritti/revmesh/issues/432)) ([6684a08](https://github.com/stritti/revmesh/commit/6684a0895fca4fc35729e7ba4b708276a9ed76ac))
* write arcs and slots in the cuts of combined parts (roadmap 5.5) ([#431](https://github.com/stritti/revmesh/issues/431)) ([635cfb2](https://github.com/stritti/revmesh/commit/635cfb2045c6d267c64d2031c458567bad113b5d))


### Bug Fixes

* let go of sketch dimensions that contradict each other beside arcs (roadmap 10.9) ([#430](https://github.com/stritti/revmesh/issues/430)) ([0058cc8](https://github.com/stritti/revmesh/commit/0058cc838bf8e99014b1d4aeeb678433b32cf9e3))


### Documentation

* reorder the roadmap after measuring mesh2cad 0.45 and SolidCraft 0.79 ([#423](https://github.com/stritti/revmesh/issues/423)) ([2cdf1fa](https://github.com/stritti/revmesh/commit/2cdf1faa2ac19c823ac3fbaecaba39e8aefd5877))
* show how to install revmesh from the SolidCraft Workshop ([#429](https://github.com/stritti/revmesh/issues/429)) ([6807dae](https://github.com/stritti/revmesh/commit/6807dae74b8b89e392c94142ff20c1c07bbffd26))

## [0.19.1](https://github.com/stritti/revmesh/compare/v0.19.0...v0.19.1) (2027-01-01)


### Documentation

* point the Workshop listing at release 0.19.0 ([#420](https://github.com/stritti/revmesh/issues/420)) ([3258f5f](https://github.com/stritti/revmesh/commit/3258f5f32a36f3fb29ff6dee45c62fd10c2da2f9))

## [0.19.0](https://github.com/stritti/revmesh/compare/v0.18.1...v0.19.0) (2027-01-01)


### Features

* cuts from the side follow their layer (roadmap 11.3) ([#417](https://github.com/stritti/revmesh/issues/417)) ([bd76546](https://github.com/stritti/revmesh/commit/bd765462db76c3a8dd6ff2a9917c0c676db79efa))
* fillets and chamfers over rounded corners follow parameter changes (roadmap 11.4) ([#416](https://github.com/stritti/revmesh/issues/416)) ([7870e11](https://github.com/stritti/revmesh/commit/7870e1104850c1634032f302fd7bc2c86155d190))
* turned pins with a conical tip are read and stay editable (roadmap 11.3) ([#414](https://github.com/stritti/revmesh/issues/414)) ([35188fe](https://github.com/stritti/revmesh/commit/35188fe54a9d6b9927e084256dfc6580af1a8b77))


### Documentation

* stamp the roadmap and update compatibility for release 0.19.0 ([#419](https://github.com/stritti/revmesh/issues/419)) ([363e7fa](https://github.com/stritti/revmesh/commit/363e7fa2c8a7d014b403af0678eec5a710677495))
* what keeps the open corpus parts from being full (roadmap 11) ([#418](https://github.com/stritti/revmesh/issues/418)) ([de695e1](https://github.com/stritti/revmesh/commit/de695e1c024b5bfd919857e0aeded778bd5112c7))

## [0.18.1](https://github.com/stritti/revmesh/compare/v0.18.0...v0.18.1) (2026-12-31)


### Bug Fixes

* no more hair-thin fins where a cut ends beside a wall (roadmap 10.9) ([#410](https://github.com/stritti/revmesh/issues/410)) ([d6cb81a](https://github.com/stritti/revmesh/commit/d6cb81a6dffcf4662363bf46320334d96e5dc63c))


### Documentation

* point the Workshop listing at release 0.18.0 ([#411](https://github.com/stritti/revmesh/issues/411)) ([486f96d](https://github.com/stritti/revmesh/commit/486f96de3f329edc6aa9aefa50247fc1c1e5785e))

## [0.18.0](https://github.com/stritti/revmesh/compare/v0.17.1...v0.18.0) (2026-12-31)


### Features

* give a part whose design fails to the next reader (roadmap 10.9) ([#409](https://github.com/stritti/revmesh/issues/409)) ([747c74e](https://github.com/stritti/revmesh/commit/747c74e145fab16f0fa60c768535c2fe5fe4d455))
* **recognize:** read layers whose outline tapers (roadmap 11.3) ([#403](https://github.com/stritti/revmesh/issues/403)) ([3d1cc54](https://github.com/stritti/revmesh/commit/3d1cc5450902cf28d8f9308dbb8187de4ee365f6))
* rounds and chamfers that cuts have left in pieces (roadmap 11.4) ([#407](https://github.com/stritti/revmesh/issues/407)) ([ebb6c69](https://github.com/stritti/revmesh/commit/ebb6c698673c162653fe11fde4ae19ff6540603a))
* rounds and chamfers that end on a wall (roadmap 11.4) ([#405](https://github.com/stritti/revmesh/issues/405)) ([8ae5a43](https://github.com/stritti/revmesh/commit/8ae5a43b7b1db7f1cae104993442e332f7dce510))


### Documentation

* stamp the roadmap and update compatibility for release 0.18.0 ([#408](https://github.com/stritti/revmesh/issues/408)) ([8945256](https://github.com/stritti/revmesh/commit/8945256afc45716b785a9612dd3cf324c66c3c68))

## [0.17.1](https://github.com/stritti/revmesh/compare/v0.17.0...v0.17.1) (2026-12-30)


### Documentation

* bring roadmap and documentation up to v0.17.0 ([#401](https://github.com/stritti/revmesh/issues/401)) ([c0c16e9](https://github.com/stritti/revmesh/commit/c0c16e90e7bfab41d72737c5298b58e7ede22c36))

## [0.17.0](https://github.com/stritti/revmesh/compare/v0.16.0...v0.17.0) (2026-12-30)


### Features

* **recognize:** write parts lying askew in the file as a design (roadmap 6.1) ([#400](https://github.com/stritti/revmesh/issues/400)) ([ac96769](https://github.com/stritti/revmesh/commit/ac96769e056bd50b459015563aa26ce999b7ab29))
* **stack:** read side cuts at any angle across the layers (roadmap 11.3) ([#399](https://github.com/stritti/revmesh/issues/399)) ([b023bb3](https://github.com/stritti/revmesh/commit/b023bb39306f8cd3cd34bae6ede854ea649abc34))


### Bug Fixes

* **core:** keep arcs from moving walls in the rebuilt sketch ([#398](https://github.com/stritti/revmesh/issues/398)) ([230f49f](https://github.com/stritti/revmesh/commit/230f49f69ae2fc723cde8b788f0c35d9abe7de70))


### Documentation

* shorten the README and bring README and roadmap up to date ([#396](https://github.com/stritti/revmesh/issues/396)) ([df00862](https://github.com/stritti/revmesh/commit/df008624c59a3f669f3c64f9bb045c65f4c5b3eb))

## [0.16.0](https://github.com/stritti/revmesh/compare/v0.15.0...v0.16.0) (2026-12-29)


### Features

* **core:** a search ablation switch, the fast-path comparison and the WASM budget (roadmap 12.3, RM-047) ([#377](https://github.com/stritti/revmesh/issues/377)) ([0ed03af](https://github.com/stritti/revmesh/commit/0ed03afcaad9f03bfb8baad1bfdde52cc197f9a7))
* **core:** coaxial normal-angle splitting for curved surface classification (RM-056) ([#388](https://github.com/stritti/revmesh/issues/388)) ([389e37e](https://github.com/stritti/revmesh/commit/389e37e756e9070de68898264c3bb91ee163812c))
* **core:** re-base the recognition gates on the host's effective 4 GiB import budget ([#381](https://github.com/stritti/revmesh/issues/381)) ([3d2ce0a](https://github.com/stritti/revmesh/commit/3d2ce0a9a56a998aec9726251e14879fff56759b))
* **core:** robust circle fitting with Huber-IRLS refinement (RM-053) ([#383](https://github.com/stritti/revmesh/issues/383)) ([3e3499b](https://github.com/stritti/revmesh/commit/3e3499bb5e8d482bc72db25a2b90f90238dc8a72))
* **measure:** record pointcloud.deviation per rebuilt part (RM-059 plumbing) ([#387](https://github.com/stritti/revmesh/issues/387)) ([141f8ea](https://github.com/stritti/revmesh/commit/141f8eaec01dabb743d022927e50059cb0c00b0d))
* **plugin:** bounded staged-candidate list per import (RM-058) ([#391](https://github.com/stritti/revmesh/issues/391)) ([2bc21c1](https://github.com/stritti/revmesh/commit/2bc21c161bbaf4453dad4ac1485d92d17fbe95c2))
* **plugin:** raise the file ceiling to 256 MiB and the design budget to 1 GiB ([#385](https://github.com/stritti/revmesh/issues/385)) ([99904af](https://github.com/stritti/revmesh/commit/99904afba6bafebd028fa0d245a4d7446dc1cb6b))
* **stack:** read parts in layers from noisy meshes and with several outlines (roadmap 11.3) ([#389](https://github.com/stritti/revmesh/issues/389)) ([f281105](https://github.com/stritti/revmesh/commit/f28110549f3afaee5a47df23beba7ad5c3c8bb84))
* **stack:** read parts in layers with cuts from the side (roadmap 11.3) ([#392](https://github.com/stritti/revmesh/issues/392)) ([06ee0e5](https://github.com/stritti/revmesh/commit/06ee0e59927d29a91308529e99ac146a3529faa1))


### Bug Fixes

* **measure:** record the exact deviation of every rebuilt part (RM-059) ([#395](https://github.com/stritti/revmesh/issues/395)) ([dfeb536](https://github.com/stritti/revmesh/commit/dfeb53625c608947299d365071a566ddb306ad53))


### Documentation

* add each release's recognition count automatically ([#394](https://github.com/stritti/revmesh/issues/394)) ([cfebc75](https://github.com/stritti/revmesh/commit/cfebc758aafd574c1561fbf31f3c70bc9b9c61ae))
* analyse RM-058 — 0.76.0 staged-design cache vs. our self-check chain ([#386](https://github.com/stritti/revmesh/issues/386)) ([6d1c94c](https://github.com/stritti/revmesh/commit/6d1c94c8c8397a8bf61783271a4024b655f0e30c))
* analyse which plugin limits are relaxable within SolidCraft's host rules ([#380](https://github.com/stritti/revmesh/issues/380)) ([defb1e4](https://github.com/stritti/revmesh/commit/defb1e4a1dd76654384892eb75ede66d9cbf771e))
* recognition-rate improvement analysis and roadmap strategies (2026-12-28) ([#379](https://github.com/stritti/revmesh/issues/379)) ([f6a7fb4](https://github.com/stritti/revmesh/commit/f6a7fb448c798133d5f17bcde6d61dce717afe66))
* review SolidCraft 0.69–0.76 and add roadmap 10.9 (RM-058–060) ([#384](https://github.com/stritti/revmesh/issues/384)) ([1530d81](https://github.com/stritti/revmesh/commit/1530d8106f42ede4e4e5609858d7091efb6116b9))
* show the recognised parts per release on the home page ([#390](https://github.com/stritti/revmesh/issues/390)) ([a4ffc3e](https://github.com/stritti/revmesh/commit/a4ffc3eda2b2c068256d6191cace910ff3858942))

## [0.15.0](https://github.com/stritti/revmesh/compare/v0.14.0...v0.15.0) (2026-12-27)


### Features

* **import:** recognise files of several separate bodies body by body (roadmap 10.7) ([#371](https://github.com/stritti/revmesh/issues/371)) ([d7fa658](https://github.com/stritti/revmesh/commit/d7fa658d7e16b6c76f5422d7476fe9af33035650))
* read rounds and chamfers along rims with rounded corners ([#372](https://github.com/stritti/revmesh/issues/372)) ([8550a3d](https://github.com/stritti/revmesh/commit/8550a3df57f572afe3d163fa946fbb92821ef17d))


### Documentation

* decouple the roadmap monolith into per-item files plus a short index ([#328](https://github.com/stritti/revmesh/issues/328)) ([#375](https://github.com/stritti/revmesh/issues/375)) ([b9aa9e9](https://github.com/stritti/revmesh/commit/b9aa9e938915497a31eb3e3ec629d332cad636ca))

## [0.14.0](https://github.com/stritti/revmesh/compare/v0.13.0...v0.14.0) (2026-12-27)


### Features

* **core:** adaptive direct sections (roadmap 12.2, RM-046) ([#350](https://github.com/stritti/revmesh/issues/350)) ([b89b19f](https://github.com/stritti/revmesh/commit/b89b19f14ff550c5dba4e552abd180aab25d7ac4))
* **core:** boss-in-pocket reader, cuts.rs split, recognition-measurement skill (rest of [#360](https://github.com/stritti/revmesh/issues/360)) ([#366](https://github.com/stritti/revmesh/issues/366)) ([e998391](https://github.com/stritti/revmesh/commit/e998391c96deb7d2e2531f9b451b2bfde8fa9f56))
* **core:** bounded beam search with a measured greedy comparison (roadmap 12.6, RM-050) ([#354](https://github.com/stritti/revmesh/issues/354)) ([b9b9825](https://github.com/stritti/revmesh/commit/b9b9825018ad06afea7327658755f77fe9346013))
* **core:** event-aware shell hypotheses with equivalent plans and thin-wall negatives (roadmap 12.5, RM-049) ([#352](https://github.com/stritti/revmesh/issues/352)) ([c1b9870](https://github.com/stritti/revmesh/commit/c1b9870c0f89ad2884de683d2ecb516e466d1ded))
* **core:** revolve hypotheses from tracked sections with a native rebuild (roadmap 12.8, RM-052) ([#356](https://github.com/stritti/revmesh/issues/356)) ([14982ce](https://github.com/stritti/revmesh/commit/14982ce7af5709695f5b9db98f48f500ef7112d1))
* **core:** the search's staged host rebuild through the plugin gate (roadmap 12.3, RM-047) ([#361](https://github.com/stritti/revmesh/issues/361)) ([c5362c9](https://github.com/stritti/revmesh/commit/c5362c964a1e01b69879eddf1189ec19de856502))
* **core:** typed extrusion proposals and a bounded greedy search (roadmap 12.3, RM-047) ([#351](https://github.com/stritti/revmesh/issues/351)) ([bb93bc9](https://github.com/stritti/revmesh/commit/bb93bc9e79d2d01a81cad56ea6202d298ac62d0b))
* **core:** verified partial result contract and sealed evaluation track (roadmap 12.4, RM-048) ([#347](https://github.com/stritti/revmesh/issues/347)) ([8e70693](https://github.com/stritti/revmesh/commit/8e7069379b2e801e15b527e3cecbab4763c5d6e5))
* **core:** weighted occupancy and signed residual scorer (roadmap 12.1, RM-045) ([#348](https://github.com/stritti/revmesh/issues/348)) ([638b590](https://github.com/stritti/revmesh/commit/638b5900f92c419c6ad364ba34987d9786d27001))
* open unrecognised parts as checked solids without parameters (roadmap 10.6) ([#369](https://github.com/stritti/revmesh/issues/369)) ([897d3f2](https://github.com/stritti/revmesh/commit/897d3f2c0e2ca8f4fc01f0eb39ecd12c6288e477))
* **xtask:** the external-reference comparison protocol: identical fixture track, measured bench, pinned rights (roadmap 12.7, RM-051) ([#355](https://github.com/stritti/revmesh/issues/355)) ([f892ad0](https://github.com/stritti/revmesh/commit/f892ad07156f791471d1f144c6bd2dfbf00b9e27))


### Documentation

* prioritize geometry-guided reconstruction and verified partial results (roadmap 12) ([#345](https://github.com/stritti/revmesh/issues/345)) ([19ec948](https://github.com/stritti/revmesh/commit/19ec9481e1d9f56cf1e04ea0d4a5d9ef0b2ab9b9))
* **skills:** add six skills for recurring project work ([#367](https://github.com/stritti/revmesh/issues/367)) ([ba2e8c8](https://github.com/stritti/revmesh/commit/ba2e8c87d5c46b1b45fdf488ccf2ad12302e3f35))
* **skills:** roadmap 12, the outcome contract and the sealed track in the skills ([#349](https://github.com/stritti/revmesh/issues/349)) ([370d4ea](https://github.com/stritti/revmesh/commit/370d4eac9c6254ab971b325331ab7a910a278732))

## [0.13.0](https://github.com/stritti/revmesh/compare/v0.12.0...v0.13.0) (2026-12-20)


### Features

* **combined:** spherical cuts for dimples, measured on a new blind family `bowl` (roadmap 11.3) ([#325](https://github.com/stritti/revmesh/issues/325)) ([1015c5a](https://github.com/stritti/revmesh/commit/1015c5ad2967535cf2667f6a9bea3a658b75be61))
* **core:** conical curved cuts (roadmap 11.3, RM-033) ([#339](https://github.com/stritti/revmesh/issues/339)) ([f5e4875](https://github.com/stritti/revmesh/commit/f5e4875bbe293f76225fb3b35883d5cba3559ab1))
* **cuts:** blind round slots and grooves with a curved roof meet at their ends (roadmap 11.3) ([#324](https://github.com/stritti/revmesh/issues/324)) ([a9e35ea](https://github.com/stritti/revmesh/commit/a9e35ea2efba4bb2f20065db50d879a497509666))


### Bug Fixes

* **ring-core:** spread a sharp rim's corners evenly round the circle (roadmap 11.4) ([#322](https://github.com/stritti/revmesh/issues/322)) ([be6b1e1](https://github.com/stritti/revmesh/commit/be6b1e1f785de4b6eb38cfc20afe34d9ecc59f39))


### Performance

* **recognize:** allocate rotated meshes on demand ([#342](https://github.com/stritti/revmesh/issues/342)) ([4c61aed](https://github.com/stritti/revmesh/commit/4c61aed0019c0f08200d2c12a16e32dc7db67727))
* **recognize:** compute prism_axes once, reuse mesh volume ([#337](https://github.com/stritti/revmesh/issues/337)) ([1331a49](https://github.com/stritti/revmesh/commit/1331a4953369f771e20cae60a613c14c3eb6b17a))
* **recognize:** rotate mesh into X/Y frames once, share between loops ([#341](https://github.com/stritti/revmesh/issues/341)) ([72a2423](https://github.com/stritti/revmesh/commit/72a24231e2a8c5eba98740b2f355ac725ec8aed8))
* **recognize:** try the lathe right after the prisms, size the combined silhouette lists once (roadmap 11.5) ([#321](https://github.com/stritti/revmesh/issues/321)) ([a66e198](https://github.com/stritti/revmesh/commit/a66e19873f4266321306428f737ec9fa5ca01732))


### Documentation

* align revmesh 0.13.0 compatibility and roadmap ([#340](https://github.com/stritti/revmesh/issues/340)) ([51866b8](https://github.com/stritti/revmesh/commit/51866b8a8cb50a95ae146e161f98c59cfd474af5))

## [0.12.0](https://github.com/stritti/revmesh/compare/v0.11.0...v0.12.0) (2026-12-18)


### Features

* **blend:** rounds and chamfers round holes and bosses to a sharp core (roadmap 11.4, RM-034) ([#296](https://github.com/stritti/revmesh/issues/296)) ([529f2cc](https://github.com/stritti/revmesh/commit/529f2cca56bb28c651889d84bae0c15dd03ccc17))
* **blend:** stable edge names for blend fillets and chamfers (roadmap 11.4) ([#298](https://github.com/stritti/revmesh/issues/298)) ([7c4d90a](https://github.com/stritti/revmesh/commit/7c4d90a3df5c2df2a93b28d76115bc4bf4316d14))
* **combined:** carry top and bottom rounds and chamfers round pocket rims (roadmap 8.4) ([#315](https://github.com/stritti/revmesh/issues/315)) ([db99434](https://github.com/stritti/revmesh/commit/db994349d76de549565aee92b550b95907e913dc))
* **combined:** join twice-read cuts and read slabs over slanted faces (roadmap 11.3, RM-033) ([#301](https://github.com/stritti/revmesh/issues/301)) ([eb0c2c0](https://github.com/stritti/revmesh/commit/eb0c2c0bbfd3512574824938f2d4d05a58439825))
* **combined:** read floor-only pieces in slabs and require cuts to span their piece (roadmap 11.3, RM-033) ([#304](https://github.com/stritti/revmesh/issues/304)) ([1366f24](https://github.com/stritti/revmesh/commit/1366f24de084ae27986867a31c94d62eeb5cf4b9))
* **measure:** parametric surface share, leave-one-out ablation and piece dispatch measurement (roadmap 11.10, 11.9) ([#318](https://github.com/stritti/revmesh/issues/318)) ([1d81a78](https://github.com/stritti/revmesh/commit/1d81a7869b166daae490f453c87ab1423f5ecc02))
* **recognize:** lathes with straight round holes through them (roadmap 11.5, [#290](https://github.com/stritti/revmesh/issues/290)) ([#316](https://github.com/stritti/revmesh/issues/316)) ([7702353](https://github.com/stritti/revmesh/commit/7702353f16ada23e081465defb343af4413c3239))
* **recognize:** measure the faces gate's curved residue (roadmap 11.5) ([#306](https://github.com/stritti/revmesh/issues/306)) ([4b0165c](https://github.com/stritti/revmesh/commit/4b0165c06b125adac5b4e9414105ed9c34be7062))
* **recognize:** write whole-part lathes as one revolve (roadmap 11.5, RM-035) ([#309](https://github.com/stritti/revmesh/issues/309)) ([a41114d](https://github.com/stritti/revmesh/commit/a41114d08b2b1d7fb4d935f85717305b19a9d4a8))


### Bug Fixes

* **blend:** fill pinched notches and read coarse boss walls on blend cores (roadmap 11.4, RM-034) ([#305](https://github.com/stritti/revmesh/issues/305)) ([df38774](https://github.com/stritti/revmesh/commit/df387745078a77bf0c8fdd774bb4f82f514a0789))
* **combined:** check the whole area a cut's pushes add beyond the regions found clear (Codex review of [#300](https://github.com/stritti/revmesh/issues/300)) ([#302](https://github.com/stritti/revmesh/issues/302)) ([dc9ac86](https://github.com/stritti/revmesh/commit/dc9ac866574c46d283a11485047e80c0bfddd769))
* **combined:** leave folds in flat faces out of the cuts (roadmap 11.3, RM-033) ([#308](https://github.com/stritti/revmesh/issues/308)) ([b4f190c](https://github.com/stritti/revmesh/commit/b4f190c556e1c7a817955aac4487370dcf834009))
* **combined:** leave zero-width slits out of the cuts (roadmap 11.3, RM-033) ([#307](https://github.com/stritti/revmesh/issues/307)) ([a902249](https://github.com/stritti/revmesh/commit/a902249129522c5d152dc78b1cf66f57de61dbff))
* **combined:** rebuild cuts touching another outline's face (roadmap 8.4) ([#300](https://github.com/stritti/revmesh/issues/300)) ([f7d4ac4](https://github.com/stritti/revmesh/commit/f7d4ac4ba83915cbf9c7adefebb9eb2778351e8b))
* **recognize:** drive a lathe taper's angle with the lengths that assume it ([#312](https://github.com/stritti/revmesh/issues/312)) ([cc369b2](https://github.com/stritti/revmesh/commit/cc369b2eb7a839b5077a344e7facfbdfefd1b5b8))


### Documentation

* **research:** feasibility of partial recognition with a mesh residue (roadmap 10.6) ([#313](https://github.com/stritti/revmesh/issues/313)) ([b188517](https://github.com/stritti/revmesh/commit/b188517673b98c510d9a08225ab91a22fc78e791))
* **roadmap:** fold the external research analysis into roadmap 11 (roadmap 11.9, 11.10, RM-041-RM-044) ([#314](https://github.com/stritti/revmesh/issues/314)) ([7aeec5f](https://github.com/stritti/revmesh/commit/7aeec5f037e8d9196963e68d0acdb6ee96b100af))
* **roadmap:** park 11.2 line/arc segmentation behind 11.3 with its measurement (roadmap 11.2, RM-036) ([#310](https://github.com/stritti/revmesh/issues/310)) ([fa033fe](https://github.com/stritti/revmesh/commit/fa033fef07abdf492cd17be0171aad781de97a65))
* **roadmap:** refresh corpus numbers and item 11 status after [#296](https://github.com/stritti/revmesh/issues/296)-[#302](https://github.com/stritti/revmesh/issues/302) ([#303](https://github.com/stritti/revmesh/issues/303)) ([bf3ed72](https://github.com/stritti/revmesh/commit/bf3ed723e33a6eabbc4e8733062dfab2b0c62adb))
* stamp the roadmap and update compatibility for release 0.12.0 ([#320](https://github.com/stritti/revmesh/issues/320)) ([df87c61](https://github.com/stritti/revmesh/commit/df87c61913435fe248b0baff55b14b382fcf5061))

## [0.11.0](https://github.com/stritti/revmesh/compare/v0.10.0...v0.11.0) (2026-12-15)


### Features

* **blend:** sharp core and fillets for plane blends (RM-034, roadmap 11.4) ([#293](https://github.com/stritti/revmesh/issues/293)) ([88bab27](https://github.com/stritti/revmesh/commit/88bab2785e3e4a52334f838454ad70fa5227c4cb))
* **blend:** tangent constant-radius blend strips + sharp core (RM-034, roadmap 11.4) ([#286](https://github.com/stritti/revmesh/issues/286)) ([f70ddbe](https://github.com/stritti/revmesh/commit/f70ddbe6fa3d363f9a04e01cf7e851aa94485c78))
* **combined:** cell decomposition of mixed rest pieces (RM-033) ([#292](https://github.com/stritti/revmesh/issues/292)) ([6dd3a4e](https://github.com/stritti/revmesh/commit/6dd3a4e5253e7b2ff18ffc095bf8191c36769c27))
* **combined:** curved cuts + roadmap measurement notes ([#291](https://github.com/stritti/revmesh/issues/291)) ([2db75da](https://github.com/stritti/revmesh/commit/2db75dade29208cd5ab4f950144bf38365143d52))
* **combined:** fall back to a robust 2D union where silhouette edges cannot be chained ([#281](https://github.com/stritti/revmesh/issues/281)) ([2b13e40](https://github.com/stritti/revmesh/commit/2b13e408dd2cc86b9f3239237d3c9727d454f9ca))
* **combined:** read bores and countersinks from CSG exports, leave needle facets out ([#276](https://github.com/stritti/revmesh/issues/276)) ([2efedef](https://github.com/stritti/revmesh/commit/2efedefc1b3dac281dc342bf4c22821658e4742d))
* **combined:** read countersinks whose mouth opens on a face inside the part ([#277](https://github.com/stritti/revmesh/issues/277)) ([ab10a87](https://github.com/stritti/revmesh/commit/ab10a8787388254f8b53668f435a6383926edfa6))
* **combined:** read inside pieces as slabs of the removal volume (roadmap 11.3) ([#282](https://github.com/stritti/revmesh/issues/282)) ([3444f06](https://github.com/stritti/revmesh/commit/3444f06098e1bd3f382b599c00a653864db22d4a))
* **combined:** read pockets round a round hub as one cut (servo plate) ([#268](https://github.com/stritti/revmesh/issues/268)) ([d725133](https://github.com/stritti/revmesh/commit/d725133a422b6e6ade91e32f345760354141a3ed))
* **combined:** read terraced pockets, crossing cuts and open cuts over slopes ([#275](https://github.com/stritti/revmesh/issues/275)) ([6fcd49f](https://github.com/stritti/revmesh/commit/6fcd49f922a3764eb6950f4260da952f976ebd03))
* **combined:** split dense silhouettes in near-linear time and raise the edge limit ([#279](https://github.com/stritti/revmesh/issues/279)) ([33297a0](https://github.com/stritti/revmesh/commit/33297a09f3b17598e00dfd1de80aa4e8c6bc2683))
* **corpus:** add a held-out set of 50 printed parts picked blind ([#272](https://github.com/stritti/revmesh/issues/272)) ([9079767](https://github.com/stritti/revmesh/commit/90797679279508573888c48a4a38c5dd60034f03))
* **corpus:** count a part as recognised only when SolidCraft rebuilds it ([#262](https://github.com/stritti/revmesh/issues/262)) ([9a013f9](https://github.com/stritti/revmesh/commit/9a013f9222eac958e9977355a1752b9cc0155b55))
* **design:** write the design format SolidCraft saves (solidcraft/84) and gate it (roadmap 10.3) ([#251](https://github.com/stritti/revmesh/issues/251)) ([1dc82b5](https://github.com/stritti/revmesh/commit/1dc82b5237ecbbc0cb4100f59c547833193bf70a))
* **kinematic:** classify tilted residue rotational/extruded/spherical/helical (RM-035, roadmap 11.5) ([#287](https://github.com/stritti/revmesh/issues/287)) ([f249f62](https://github.com/stritti/revmesh/commit/f249f6245ac77709ad2d0fb4b4284470bd3e9eb1))
* **loft:** detect two-section lofts with ruled sides on the mesh (RM-028, first slice) ([#256](https://github.com/stritti/revmesh/issues/256)) ([b9459c9](https://github.com/stritti/revmesh/commit/b9459c9beec3facbddf8193176d773e116b3fdb7))
* **mesh,recognize:** split disconnected components and classify them per body (RM-026) ([#252](https://github.com/stritti/revmesh/issues/252)) ([1bb3cc8](https://github.com/stritti/revmesh/commit/1bb3cc81b235f3abe32b9f68bc838e84e6534870))
* **probe:** host write-feature probes with tri-state outcomes (RM-040, roadmap 11.1) ([#285](https://github.com/stritti/revmesh/issues/285)) ([4ff9acb](https://github.com/stritti/revmesh/commit/4ff9acb75773a0b07c5be862554ecbc93ac59fa9))
* **recognize:** read round outline ends as arcs and carry edge chamfers round them ([#260](https://github.com/stritti/revmesh/issues/260)) ([d2068c2](https://github.com/stritti/revmesh/commit/d2068c24bedca9e4d52b05ec5408fa99aa1d0abc))
* **recognize:** windows with rounded, chamfered rims in combined parts ([#265](https://github.com/stritti/revmesh/issues/265)) ([850e5b3](https://github.com/stritti/revmesh/commit/850e5b3b3afcf4282221348708f451492373d936))
* **shell:** detect constant-thickness hollow parts with openings (RM-027, first slice) ([#255](https://github.com/stritti/revmesh/issues/255)) ([5e280e1](https://github.com/stritti/revmesh/commit/5e280e1a085c2074d0a449b930e5bd39632d98dc))
* **sweep:** detect straight oblique sweeps on the mesh (RM-029, first slice) ([#257](https://github.com/stritti/revmesh/issues/257)) ([23364d1](https://github.com/stritti/revmesh/commit/23364d1ee51103b3b6e7e0e6396c8883f925c22a))


### Bug Fixes

* **combined:** bound bore run-on by the whole disc and check strip gaps continuously ([#270](https://github.com/stritti/revmesh/issues/270)) ([1d1914c](https://github.com/stritti/revmesh/commit/1d1914cfe444ed75c67e31869efe5f170d9ef7e9))
* **combined:** chain silhouettes across boundary runs doubled by export noise ([#274](https://github.com/stritti/revmesh/issues/274)) ([9b71992](https://github.com/stritti/revmesh/commit/9b7199272bccbe159caed08f4fd37d79087f47e6))
* **ply:** skip binary elements without properties instead of reading them one empty record at a time ([#280](https://github.com/stritti/revmesh/issues/280)) ([aba752b](https://github.com/stritti/revmesh/commit/aba752b6ee7d53f44ba2c5529056fd0084d6bf7b))
* **report:** clearer import report summary and item title ([#283](https://github.com/stritti/revmesh/issues/283)) ([18a7de8](https://github.com/stritti/revmesh/commit/18a7de85f11ebb510dacc343a4bd1b3e94bca321))


### Documentation

* **roadmap:** mark roadmap 11 in progress, record [#276](https://github.com/stritti/revmesh/issues/276)/[#277](https://github.com/stritti/revmesh/issues/277) and the current rate ([#278](https://github.com/stritti/revmesh/issues/278)) ([6a65acb](https://github.com/stritti/revmesh/commit/6a65acbe1977ab6bf6390653d9b87e3e31992650))
* **roadmap:** stamp released items and current corpus numbers for v0.11.0 ([#295](https://github.com/stritti/revmesh/issues/295)) ([ebcd016](https://github.com/stritti/revmesh/commit/ebcd01691dca9ae74df88d04c23d3e802508141c))
* survey general mesh-to-CAD concepts and add roadmap item 11 ([#273](https://github.com/stritti/revmesh/issues/273)) ([e30ec60](https://github.com/stritti/revmesh/commit/e30ec603a4b1aa705e01ab77f6e028e58ff5b868))

## [0.10.0](https://github.com/stritti/revmesh/compare/v0.9.0...v0.10.0) (2026-12-09)


### Features

* **bench:** noise benchmark track with pinned levels, seeds and input checksums (RM-025) ([#250](https://github.com/stritti/revmesh/issues/250)) ([caa316b](https://github.com/stritti/revmesh/commit/caa316b572b03f5d855d64abdfe5e9b70057e4b6))
* **combined:** recognise top/bottom edge chamfers at any angle (roadmap 8.4) ([#210](https://github.com/stritti/revmesh/issues/210)) ([9024cb3](https://github.com/stritti/revmesh/commit/9024cb3e4fdc78b584c208f1a6db2d03ec36d12b))
* **core:** classify a torus among the tilted residue (RM-017, torus slice) ([#229](https://github.com/stritti/revmesh/issues/229)) ([637b381](https://github.com/stritti/revmesh/commit/637b381f47d8527576f504e589e04937ae9472aa))
* **core:** classify the tilted residue as a general surface (RM-017, first slice) ([#228](https://github.com/stritti/revmesh/issues/228)) ([bb79b9c](https://github.com/stritti/revmesh/commit/bb79b9c988c896ee36580f48e7c9e89f27b76258))
* **core:** local normal smoothing and robust plane fit (RM-012, first slice) ([#239](https://github.com/stritti/revmesh/issues/239)) ([b03cfbe](https://github.com/stritti/revmesh/commit/b03cfbee199af59224d364df5f6a222e93ffec82))
* **core:** mesh diagnostics (RM-010) — degenerate, duplicate, boundary, non-manifold, components ([#236](https://github.com/stritti/revmesh/issues/236)) ([70648c2](https://github.com/stritti/revmesh/commit/70648c2acd37a82b8b27d8a054424b6ba9330d44))
* **core:** surface IR with bounded plane/cylinder regions (RM-009) ([#219](https://github.com/stritti/revmesh/issues/219)) ([9aeb372](https://github.com/stritti/revmesh/commit/9aeb372927018370f71e21e5565aaa797a0a5e83))
* **core:** trimmed plane intersections (RM-016) — circle, ellipse, lines, tangent, degenerate ([#245](https://github.com/stritti/revmesh/issues/245)) ([897e294](https://github.com/stritti/revmesh/commit/897e294053935cd8b83dbc720300f877d6c47bc4))
* **import:** graded fallback to the sharp core on late combined refusals (RM-021) ([#214](https://github.com/stritti/revmesh/issues/214)) ([686a1d3](https://github.com/stritti/revmesh/commit/686a1d39db0b586eca70791273f0229da776fe92))
* **panel:** profile/reason cells and explicit approximate/align options (RM-023) ([#249](https://github.com/stritti/revmesh/issues/249)) ([742d7d7](https://github.com/stritti/revmesh/commit/742d7d7772561d32bf82a751a9420dd52ea0d302))
* **partial:** plug pockets (recesses that do not go right through) as openings ([#220](https://github.com/stritti/revmesh/issues/220)) ([6d6282e](https://github.com/stritti/revmesh/commit/6d6282e56988041330cba26805f2c3bbf33aa482))
* **recognize:** adaptive noise healing in prism_axes (RM-012 wired in) ([#240](https://github.com/stritti/revmesh/issues/240)) ([b064082](https://github.com/stritti/revmesh/commit/b064082c751d7fcf2a255038a1f0f1820b5216a2))
* **recognize:** canonical order for prism alignment hypotheses (RM-011) ([#238](https://github.com/stritti/revmesh/issues/238)) ([15a480b](https://github.com/stritti/revmesh/commit/15a480bf9e15a2eba0a38d35c96ecb1e9ede6d77))
* **recognize:** volume gate precedes band scoring in stack selection (RM-020) ([#248](https://github.com/stritti/revmesh/issues/248)) ([54f894d](https://github.com/stritti/revmesh/commit/54f894d59126a1ee2d403ffdec92f9af7b86fa43))
* **surface:** detect surfaces of revolution (RM-019, first slice) ([#247](https://github.com/stritti/revmesh/issues/247)) ([cb76404](https://github.com/stritti/revmesh/commit/cb764043d7630d95431d4ff5ccc65ab2a5f6a0c0))
* **surface:** region adjacency with explicit components (RM-015) ([#244](https://github.com/stritti/revmesh/issues/244)) ([d6930ae](https://github.com/stritti/revmesh/commit/d6930ae40a3c58266e84dc7f3bc6e09d7136650a))
* **surface:** robust residual gate for curved-surface fits (RM-014) ([#243](https://github.com/stritti/revmesh/issues/243)) ([9a47931](https://github.com/stritti/revmesh/commit/9a47931619ac3ea1eb7484f665bd3f2a3c6d5a19))


### Bug Fixes

* **combined:** chain silhouettes over redundant duplicate pieces (roadmap 8.3) ([#209](https://github.com/stritti/revmesh/issues/209)) ([d6a4376](https://github.com/stritti/revmesh/commit/d6a4376e2bcee794ebf1dc0ad08855efb906e365))
* **combined:** drop sub-100*eps sliver leftovers when chaining silhouettes (roadmap 8.3) ([#216](https://github.com/stritti/revmesh/issues/216)) ([30a60fd](https://github.com/stritti/revmesh/commit/30a60fd7cd6d66547ab998956b27133ec6542739))
* **combined:** raise the plane cap 256 → 4096 (roadmap 8.3) ([#218](https://github.com/stritti/revmesh/issues/218)) ([bb2ede5](https://github.com/stritti/revmesh/commit/bb2ede59de3fcadc585f2c6526e4cb48766a1db7))
* **combined:** treat hairline silhouette gaps as export noise, scale-relative ([#225](https://github.com/stritti/revmesh/issues/225)) ([6110840](https://github.com/stritti/revmesh/commit/611084097bbe3b3085fe206e2dbf12f6ea4640e9))


### Performance

* **combined:** grid-accelerated silhouette split, inside test and chaining ([#221](https://github.com/stritti/revmesh/issues/221)) ([8b53f4d](https://github.com/stritti/revmesh/commit/8b53f4da317aa8d79b608f39afc7956961c25ebe))
* import large STL files faster, leaner and up to 1.3M triangles ([#215](https://github.com/stritti/revmesh/issues/215)) ([6ca049b](https://github.com/stritti/revmesh/commit/6ca049b8e2465d62176f7b276a6503c007f01cdc))


### Documentation

* compare native mesh conversion with revmesh import ([#234](https://github.com/stritti/revmesh/issues/234)) ([529c9e1](https://github.com/stritti/revmesh/commit/529c9e1998c119a8b8bd26684d7922b48ec1582b))
* consolidate the 2026-12-07 state (rate 12/58, merged PRs [#219](https://github.com/stritti/revmesh/issues/219)–[#222](https://github.com/stritti/revmesh/issues/222)) ([#226](https://github.com/stritti/revmesh/issues/226)) ([2e0ecc5](https://github.com/stritti/revmesh/commit/2e0ecc5559cb51b43a6c77820f7df2acfee99b37))
* **corpus:** record what blocks the cuts/inside and edge_bands clusters (roadmap 8.2/8.3) ([#213](https://github.com/stritti/revmesh/issues/213)) ([0c15246](https://github.com/stritti/revmesh/commit/0c15246e0401452cdeea9aaaed8346a4267b4390))
* explain native mesh conversion after plugin retirement ([#227](https://github.com/stritti/revmesh/issues/227)) ([6ed6ff0](https://github.com/stritti/revmesh/commit/6ed6ff0e1a816a381305187bef21221b616ed5b1))
* highlight practical benefits of revmesh ([#237](https://github.com/stritti/revmesh/issues/237)) ([b1345af](https://github.com/stritti/revmesh/commit/b1345afc4c7ab45d517210ce0eb2bc8de5ab49fb))
* mark RM-017 done after [#228](https://github.com/stritti/revmesh/issues/228)/[#229](https://github.com/stritti/revmesh/issues/229) (15/17 tilted parts name their surface) ([#232](https://github.com/stritti/revmesh/issues/232)) ([6f734aa](https://github.com/stritti/revmesh/commit/6f734aa52724b2916ab46ce5ff5f0556e535c3c6))
* **research:** benchmark Untessellator surface evidence (RM-014) ([#241](https://github.com/stritti/revmesh/issues/241)) ([c37f888](https://github.com/stritti/revmesh/commit/c37f888d3c92fb3d6912b81cff68337ba20c8722))
* **skills:** add github PR review loop skill ([#223](https://github.com/stritti/revmesh/issues/223)) ([4c73b52](https://github.com/stritti/revmesh/commit/4c73b52e686fef5736cb1f1d11220f6c0868ce82))

## [0.9.0](https://github.com/stritti/revmesh/compare/v0.8.0...v0.9.0) (2026-12-05)


### Features

* **check:** gate the rebuild deviation in both directions (roadmap 10.2, RM-003) ([#198](https://github.com/stritti/revmesh/issues/198)) ([e34a3d6](https://github.com/stritti/revmesh/commit/e34a3d6905332ce8460ab4e0e7ad1358a4223007))
* **ci:** pin the roadmap 10.1 baseline (RM-001) ([#196](https://github.com/stritti/revmesh/issues/196)) ([ac0f4ca](https://github.com/stritti/revmesh/commit/ac0f4ca3b58fedcc295e748b90d0d67591a58ac5))
* **corpus:** record how far the combined recogniser gets on each part (roadmap 8.3) ([#206](https://github.com/stritti/revmesh/issues/206)) ([04726a3](https://github.com/stritti/revmesh/commit/04726a3d0433a6523fd1006282226293c3a36ea1))
* **import:** report the dihedral-angle noise profile (revmesh.noisy, roadmap 9.1) ([#185](https://github.com/stritti/revmesh/issues/185)) ([17b4e8b](https://github.com/stritti/revmesh/commit/17b4e8b8a1251b10c8f4c65d9ce04f28f7857ea2))
* **import:** route plates through the neutral ModelPlan (roadmap 10.2, RM-006) ([#201](https://github.com/stritti/revmesh/issues/201)) ([a8a6908](https://github.com/stritti/revmesh/commit/a8a6908cf7efc490ccc99e01ced8eef894e63f85))
* **plan:** CAD-neutral ModelPlan vertical slice for plates (roadmap 10.2, RM-005) ([#200](https://github.com/stritti/revmesh/issues/200)) ([3af9f1a](https://github.com/stritti/revmesh/commit/3af9f1a88c89775ee19265fdf8f1518ec349052a))
* **probe:** probe arbitrary placement explicitly (roadmap 10.3, RM-008) ([#205](https://github.com/stritti/revmesh/issues/205)) ([f423d9c](https://github.com/stritti/revmesh/commit/f423d9c094d39d4d64e223a862a618fe81fe2266))
* **probe:** probe the host's evaluate commands explicitly (roadmap 10.3, RM-007) ([#202](https://github.com/stritti/revmesh/issues/202)) ([a0a4e52](https://github.com/stritti/revmesh/commit/a0a4e52fccbbbc3902bd23508823f63e05dbe0cf))
* **recognize:** bound candidates and honour cancellation mid-recognition (roadmap 10.2, RM-004) ([#199](https://github.com/stritti/revmesh/issues/199)) ([a07f30b](https://github.com/stritti/revmesh/commit/a07f30bd48ffdd88d1cf6fd9519101acd7802edb))
* **recognize:** recognise rounds and 45° chamfers on combined parts' mid-height step edges (roadmap 8.4) ([#188](https://github.com/stritti/revmesh/issues/188)) ([e0e97be](https://github.com/stritti/revmesh/commit/e0e97be5d0e8c75d4bd5038ac2b7b46378826094))
* **recognize:** recognise slanted combined parts in the principal frame, alignable via the import option (roadmap 9.2) ([#183](https://github.com/stritti/revmesh/issues/183)) ([855b68b](https://github.com/stritti/revmesh/commit/855b68bddef6e4de59c17efcde95a7d0fb1f9a58))
* **recognize:** Snap recognised values to round steps within 0.005 mm (ported from stl-rebuild-solidcraft) ([#187](https://github.com/stritti/revmesh/issues/187)) ([99338df](https://github.com/stritti/revmesh/commit/99338df56ac151c473fa2ee7f23e2fce9af6e710))
* **recognize:** sphere-octant corner blends at step-edge ends (roadmap 9.3, first slice) ([#189](https://github.com/stritti/revmesh/issues/189)) ([791775f](https://github.com/stritti/revmesh/commit/791775f794450e51604045ac8a4ae4a195a33340))
* **recognize:** write a box rounded all over along X or Y as a profile (roadmap 8.3) ([#207](https://github.com/stritti/revmesh/issues/207)) ([574e814](https://github.com/stritti/revmesh/commit/574e814fc6f88d522db3f87f651522b60e3bf9c3))
* **report:** version the import report's details (roadmap 10.2, RM-002) ([#197](https://github.com/stritti/revmesh/issues/197)) ([9ad925a](https://github.com/stritti/revmesh/commit/9ad925a4278ab119fec87d69b2497b2057ea2d02))
* **xtask:** verify parameter edits drive the rebuild (roadmap 10.2, RM-024) ([#208](https://github.com/stritti/revmesh/issues/208)) ([5793460](https://github.com/stritti/revmesh/commit/5793460e6837a8f674acc8ff44224cef6a1a0084))


### Documentation

* add solidcraft-plugin-landscape agent skill ([#191](https://github.com/stritti/revmesh/issues/191)) ([7dc9cac](https://github.com/stritti/revmesh/commit/7dc9cac0094622ce4c0de9a9cbcae447d26abd30))
* first solidcraft-plugin-landscape snapshot (2026-12-03) ([#192](https://github.com/stritti/revmesh/issues/192)) ([1333ef2](https://github.com/stritti/revmesh/commit/1333ef2e63669419fced3a5596602e5896102cda))
* note that plugins cannot access the app's configured AI ([#190](https://github.com/stritti/revmesh/issues/190)) ([43a19cb](https://github.com/stritti/revmesh/commit/43a19cb6b7e4416880d59cfb23c15786d3de9b8b))
* plugin-landscape implementation deep dive (2026-12-03) ([#194](https://github.com/stritti/revmesh/issues/194)) ([5630ec7](https://github.com/stritti/revmesh/commit/5630ec76772385af236cc54c693d5f2b3310edc1))
* publish bilingual reverse-engineering strategy ([#182](https://github.com/stritti/revmesh/issues/182)) ([f907c10](https://github.com/stritti/revmesh/commit/f907c10e4927347b9dda6f35064a1b6bd33786b2))
* publish the CI quality gates in the README ([#193](https://github.com/stritti/revmesh/issues/193)) ([a6ca2d7](https://github.com/stritti/revmesh/commit/a6ca2d79cc61b00dd1e9f6e3808144c3a5138572))
* refine reverse engineering strategy and roadmap ([#179](https://github.com/stritti/revmesh/issues/179)) ([f953194](https://github.com/stritti/revmesh/commit/f9531943c46f4e37b48f8b754e0fcf66e414c7d3))
* treat mesh2cad as one reference among others ([#186](https://github.com/stritti/revmesh/issues/186)) ([1a8c451](https://github.com/stritti/revmesh/commit/1a8c451c2c59ae6a9d33622034befc7262dbd2f7))

## [0.8.0](https://github.com/stritti/revmesh/compare/v0.7.0...v0.8.0) (2026-12-03)


### Features

* **import:** align slanted parts to the axes as parametric parts (roadmap 8.5) ([#178](https://github.com/stritti/revmesh/issues/178)) ([005f5d9](https://github.com/stritti/revmesh/commit/005f5d9a09a72aacd3dd7566174e4a0ccae99399))

## [0.7.0](https://github.com/stritti/revmesh/compare/v0.6.0...v0.7.0) (2026-12-02)


### Features

* **combined:** circular arc sides in combined parts' outlines (roadmap 8.4) ([#165](https://github.com/stritti/revmesh/issues/165)) ([fcd819f](https://github.com/stritti/revmesh/commit/fcd819ffe9efb78493b42a08968f82629c109c61))
* **combined:** nut traps, engraved text and broken holes (roadmap 8.3, 8.4) ([#168](https://github.com/stritti/revmesh/issues/168)) ([e3133b3](https://github.com/stritti/revmesh/commit/e3133b3348b9a9960415fbb696ca7b7c8d08c986))
* **combined:** recognise 45° tapers under blind hole floors (roadmap 8.4) ([#167](https://github.com/stritti/revmesh/issues/167)) ([a8a1fb0](https://github.com/stritti/revmesh/commit/a8a1fb097922cced6eac7040dc00acaa9393f8e3))
* **combined:** recognise rounds and 45° chamfers on a combined part's bottom edges (roadmap 8.4) ([#175](https://github.com/stritti/revmesh/issues/175)) ([90debee](https://github.com/stritti/revmesh/commit/90debee625d82ba5139b2cf1f0b9165d9de7ad92))
* **combined:** recognise rounds and 45° chamfers on a combined part's top edges (roadmap 8.4) ([#174](https://github.com/stritti/revmesh/issues/174)) ([92db6e7](https://github.com/stritti/revmesh/commit/92db6e784e1054f5136e66a371dbff20bb969624))
* **plate:** recognise rounds and 45° chamfers on a plate's bottom edges (roadmap 8.4) ([#177](https://github.com/stritti/revmesh/issues/177)) ([aebe966](https://github.com/stritti/revmesh/commit/aebe9668fb320da95b07949494f2f13d1a32f818))
* **plate:** recognise rounds and 45° chamfers on a plate's top edges (roadmap 8.4) ([#169](https://github.com/stritti/revmesh/issues/169)) ([03ddeb8](https://github.com/stritti/revmesh/commit/03ddeb87b537f0d8a2480b706e3a41d2cadecc92))


### Documentation

* compatibility page generated from the printed-part corpora (roadmap 8.3) ([#171](https://github.com/stritti/revmesh/issues/171)) ([956ea54](https://github.com/stritti/revmesh/commit/956ea5434af357d68de801915fb71a163682e596))
* **roadmap:** chart the noise-robust reverse-engineering strategy as item 9 ([#176](https://github.com/stritti/revmesh/issues/176)) ([5abae2d](https://github.com/stritti/revmesh/commit/5abae2dc8a5510e84fdbc9459abdd23447984ce0))

## [0.6.0](https://github.com/stritti/revmesh/compare/v0.5.0...v0.6.0) (2026-12-01)


### Features

* **ci:** track the recognition rate on the printables corpus (roadmap 8.3) ([#157](https://github.com/stritti/revmesh/issues/157)) ([c8ff21e](https://github.com/stritti/revmesh/commit/c8ff21e28f18152222afbc2db01572cd83ca6a5c))
* **combined:** recognise 45° chamfers on hole mouths, measure the Prusa MK3S parts (roadmap 8.3, 8.4) ([#163](https://github.com/stritti/revmesh/issues/163)) ([f707652](https://github.com/stritti/revmesh/commit/f7076522a59bc1432685b2cce317fe3aab0412fb))
* **convert:** offer the conversion in a Mesh bodies panel (roadmap 8.7) ([#154](https://github.com/stritti/revmesh/issues/154)) ([b067ecc](https://github.com/stritti/revmesh/commit/b067ecc6136989addaece860e76de2b9f999701d))
* **design:** anchor a plate's positions on its base (roadmap 8.1) ([#152](https://github.com/stritti/revmesh/issues/152)) ([00555f9](https://github.com/stritti/revmesh/commit/00555f917cf2f87af4f2bd5cad4b9590c4fd43a7))
* **design:** anchor outlines', stacks' and combined parts' positions on their base (roadmap 8.1) ([#155](https://github.com/stritti/revmesh/issues/155)) ([960bd88](https://github.com/stritti/revmesh/commit/960bd88c80793df9940ab3b161cf437f74f761e9))
* **i18n:** translate recognition reasons; shared geom2d and LossKind ([#146](https://github.com/stritti/revmesh/issues/146)) ([5eecc0e](https://github.com/stritti/revmesh/commit/5eecc0e1d24d1ac3365e1e65731ba1a907a18e7c))
* **import:** cut an unknown top-edge round from the mesh on a recognised part (roadmap 8.2) ([#156](https://github.com/stritti/revmesh/issues/156)) ([5199732](https://github.com/stritti/revmesh/commit/5199732799b784e64bd0a18a9169223b03a09833))
* **import:** cut unknown through-openings from the mesh on a recognised part (roadmap 8.2) ([#153](https://github.com/stritti/revmesh/issues/153)) ([167a097](https://github.com/stritti/revmesh/commit/167a0975c86ff0aa03c26fae75ae332d51f91fbf))
* **plate:** recognise countersinks whose cone runs through the whole plate (roadmap 8.4) ([#160](https://github.com/stritti/revmesh/issues/160)) ([86e3e42](https://github.com/stritti/revmesh/commit/86e3e42491b23503432c730366985094c17438dc))
* **plate:** recognise holes running right through a top boss (roadmap 8.4) ([#161](https://github.com/stritti/revmesh/issues/161)) ([fe173a6](https://github.com/stritti/revmesh/commit/fe173a603bf10180b1584ff9f0cd37ec5029d39f))
* **plate:** recognise outlines with only some corners rounded (roadmap 8.4) ([#158](https://github.com/stritti/revmesh/issues/158)) ([65a5b0b](https://github.com/stritti/revmesh/commit/65a5b0b79800e9ceecfca42a254168d0205454f5))
* **plate:** recognise round bosses on the bottom face (roadmap 8.4) ([#162](https://github.com/stritti/revmesh/issues/162)) ([b70d438](https://github.com/stritti/revmesh/commit/b70d438279e2194a21735683293bb669c397ff59))
* **plate:** spline sides in outlines and cut-outs (roadmap 5.2, open point 1) ([#150](https://github.com/stritti/revmesh/issues/150)) ([33b93c1](https://github.com/stritti/revmesh/commit/33b93c175a7dfb6be614bf66e46f9e4f15ac9526))
* **stack:** recognise round holes through a stack (roadmap 8.4) ([#164](https://github.com/stritti/revmesh/issues/164)) ([6db45b7](https://github.com/stritti/revmesh/commit/6db45b797263dadae4bfd0ebcece61dd34bbb4ae))


### Bug Fixes

* refuse unmeasured conversion volumes and resolve code-review findings ([#144](https://github.com/stritti/revmesh/issues/144)) ([65c6e70](https://github.com/stritti/revmesh/commit/65c6e70e2e0eaa76a41f5c92b17f611d3107a1d3))


### Documentation

* link the importer and convert packages and install both together ([#149](https://github.com/stritti/revmesh/issues/149)) ([921ea28](https://github.com/stritti/revmesh/commit/921ea28527232d099ad1fef011f85d88b88581d2))
* **roadmap:** add item 8 "usable in practice" and reprioritise the open points ([#151](https://github.com/stritti/revmesh/issues/151)) ([9e3f3c3](https://github.com/stritti/revmesh/commit/9e3f3c3e86e855a6e9a4334ebf902d48184e9d59))

## [0.5.0](https://github.com/stritti/revmesh/compare/v0.4.2...v0.5.0) (2026-11-29)


### Features

* **convert:** convert a selected mesh body in the open design (roadmap 7.7, issue [#70](https://github.com/stritti/revmesh/issues/70)) ([#141](https://github.com/stritti/revmesh/issues/141)) ([8d3ef11](https://github.com/stritti/revmesh/commit/8d3ef1129e72e6e036b59266f37075ad6d4d8a80))
* **import:** import files up to 64 MiB and simplify large meshes losslessly before recognition (roadmap 7.4) ([#131](https://github.com/stritti/revmesh/issues/131)) ([fa4dff8](https://github.com/stritti/revmesh/commit/fa4dff84d2a750e62697db417a6e67dd8aff8dc7))
* **plate:** concave arc sides in outlines and cut-outs (roadmap 5.2) ([#140](https://github.com/stritti/revmesh/issues/140)) ([0470f63](https://github.com/stritti/revmesh/commit/0470f6357f5914a425f037efd034a4fa76030915))
* **plate:** D-shaped and rounded-corner cut-outs (roadmap 5.2) ([#132](https://github.com/stritti/revmesh/issues/132)) ([11fabaa](https://github.com/stritti/revmesh/commit/11fabaa04b19e5705d35114f115f845026849485))
* **plate:** full ellipses in outlines and cut-outs (roadmap 5.2, open point 1) ([#143](https://github.com/stritti/revmesh/issues/143)) ([d154a0f](https://github.com/stritti/revmesh/commit/d154a0f4cb0f29d3d76158a3d8e37533c130ad8f))


### Documentation

* point the Workshop listing at v0.4.2 ([#138](https://github.com/stritti/revmesh/issues/138)) ([2192bcf](https://github.com/stritti/revmesh/commit/2192bcf24559526c05911f658769de65e3090355))

## [0.4.2](https://github.com/stritti/revmesh/compare/v0.4.1...v0.4.2) (2026-11-28)


### Bug Fixes

* **ci:** read isDraft from gh release view so publish-plugin attaches to the draft and publishes it ([#136](https://github.com/stritti/revmesh/issues/136)) ([29d18a2](https://github.com/stritti/revmesh/commit/29d18a2d16ed51d818a69a56880be990077fd0ec))

## [0.4.1](https://github.com/stritti/revmesh/compare/v0.4.0...v0.4.1) (2026-11-28)


### Bug Fixes

* **ci:** create releases as drafts, attach the plugin zips, then publish (immutable releases) ([#133](https://github.com/stritti/revmesh/issues/133)) ([c87dba9](https://github.com/stritti/revmesh/commit/c87dba9a35eef9da5076230b76a3e9408306d23d))


### Documentation

* point the Workshop listing at v0.2.0, the newest release with assets ([#134](https://github.com/stritti/revmesh/issues/134)) ([9e865ea](https://github.com/stritti/revmesh/commit/9e865ea3195aaaf67b8d4c41206cb36d94e1ff05))

## [0.4.0](https://github.com/stritti/revmesh/compare/v0.3.0...v0.4.0) (2026-11-28)


### Features

* **plate:** recognise round outlines as two arc sides (roadmap 5.2) ([#128](https://github.com/stritti/revmesh/issues/128)) ([dbb5964](https://github.com/stritti/revmesh/commit/dbb5964225051b16d2a1bc2e2f80e2da5fb918b2))


### Documentation

* list revmesh in the SolidCraft Workshop (solidcraft-workshop.json) ([#130](https://github.com/stritti/revmesh/issues/130)) ([51f360e](https://github.com/stritti/revmesh/commit/51f360ef5e5ec8093c0ee58a3ed462777a6589db))
* tag done roadmap items with their releases, prioritise open points, add roadmap-maintenance skill ([#126](https://github.com/stritti/revmesh/issues/126)) ([7af4743](https://github.com/stritti/revmesh/commit/7af47433b7f820e48cd684bc2144fd24a3433a7e))

## [0.3.0](https://github.com/stritti/revmesh/compare/v0.2.0...v0.3.0) (2026-11-28)


### Features

* **ci:** headless CLI example — install dist zip, file.import an example STL, verify rebuilt volume ([#104](https://github.com/stritti/revmesh/issues/104)) ([efb9f6b](https://github.com/stritti/revmesh/commit/efb9f6be343a3e627b05b9bfefed2d91d5847f65))
* **design:** mesh coordinates beyond f32 range keep double precision (roadmap 7.3) ([#120](https://github.com/stritti/revmesh/issues/120)) ([052296a](https://github.com/stritti/revmesh/commit/052296aa3c847b633654aed6c2a28d28df5de04b))
* drop the auto/mesh import choice; the plugin picks the result itself ([#114](https://github.com/stritti/revmesh/issues/114)) ([8da8de1](https://github.com/stritti/revmesh/commit/8da8de1fa84a9bfff372b142b69c0d27260687d3))
* **import:** raise the auto ceiling to 16 MiB, localise STL syntax errors, add a units option ([#97](https://github.com/stritti/revmesh/issues/97)) ([f1f72a7](https://github.com/stritti/revmesh/commit/f1f72a77a618c7123982191407d77b72be2fdd40))
* OBJ and PLY input next to STL (roadmap 7.2) ([#105](https://github.com/stritti/revmesh/issues/105)) ([c54cbcb](https://github.com/stritti/revmesh/commit/c54cbcbb967241997fb0c0a98fdfd73577aad602))
* **patterns:** hole rows at any angle are written as single holes (roadmap 6.5) ([#119](https://github.com/stritti/revmesh/issues/119)) ([e56a99a](https://github.com/stritti/revmesh/commit/e56a99a28336a3f36403921153b89c196d1727d4))
* per-corner radii in outlines (roadmap 6.4) ([#110](https://github.com/stritti/revmesh/issues/110)) ([3235183](https://github.com/stritti/revmesh/commit/3235183eed2da999884c4b21177e26d4b13917de))
* **plugin:** also place the stl importer in the Insert ribbon tab ([#95](https://github.com/stritti/revmesh/issues/95)) ([2b1383f](https://github.com/stritti/revmesh/commit/2b1383f584cdcc488444ae0aaa4ed96402c3335b))
* **plugin:** show the project link in the plugin card description ([#98](https://github.com/stritti/revmesh/issues/98)) ([cb9f702](https://github.com/stritti/revmesh/commit/cb9f7025a9edd778c94837cbd0040b658ca2eb43))
* recognise prisms along an arbitrary axis by RANSAC (roadmap 6.1) ([#117](https://github.com/stritti/revmesh/issues/117)) ([99d06dd](https://github.com/stritti/revmesh/commit/99d06ddbebd94cde5634fecda7012f7ddb21c2e4))
* **recognize:** ComplexGen-style topology gates — closed edge loops, walls at 90° ([#101](https://github.com/stritti/revmesh/issues/101)) ([53a0cc4](https://github.com/stritti/revmesh/commit/53a0cc472a4949ccdc7c5981c29c4ad1d491d3c2))
* **recognize:** crossing holes in combined parts, roofs and bevels on stacks (roadmap 3.12) ([#118](https://github.com/stritti/revmesh/issues/118)) ([5d3857d](https://github.com/stritti/revmesh/commit/5d3857d837e3ed74ebe88d4dfc4d150375b4232e))
* round bosses on side walls (roadmap 3.10) ([#112](https://github.com/stritti/revmesh/issues/112)) ([dbcf20b](https://github.com/stritti/revmesh/commit/dbcf20b139ff50af7e829b0307c8bf6742fea6eb))
* **scripts:** add scripts/measure-stl.py and document script-based install in README/docs ([#108](https://github.com/stritti/revmesh/issues/108)) ([93ea701](https://github.com/stritti/revmesh/commit/93ea701c7eb2a1a60e08f5c86eb6c9380fd098b2))


### Bug Fixes

* **import:** preserve concave faces and wide mesh coordinates ([#121](https://github.com/stritti/revmesh/issues/121)) ([b254c9c](https://github.com/stritti/revmesh/commit/b254c9c28d91537c871fea443bf6b36fd05fb20b))
* **plate:** recognize subdivided through-hole walls ([#123](https://github.com/stritti/revmesh/issues/123)) ([3510e00](https://github.com/stritti/revmesh/commit/3510e009969469b17be9d183e94f1902cbcfa38c))
* **recognize:** one two-pointer sweep over a line's events in closed_loops ([#107](https://github.com/stritti/revmesh/issues/107)) ([0830c59](https://github.com/stritti/revmesh/commit/0830c59955e172d74b3761febdbc58b69756d64f))


### Documentation

* add DE/EN locales to the docs site and enlarge the home hero image ([#96](https://github.com/stritti/revmesh/issues/96)) ([f502bf8](https://github.com/stritti/revmesh/commit/f502bf867ed943d4c3ede481acb1e3961e977ef9))
* add hero image so the plugin-list card has a picture ([#115](https://github.com/stritti/revmesh/issues/115)) ([b5ee0f1](https://github.com/stritti/revmesh/commit/b5ee0f1def36014135264b3f37035037cce98e4e))
* add research/mesh2cad-parity.md and fix stale 8 MiB ceiling in DE docs ([#103](https://github.com/stritti/revmesh/issues/103)) ([7335b9e](https://github.com/stritti/revmesh/commit/7335b9ee94cd2f1b5aab666a39535e18845daacd))
* document SolidCraft compatibility and runtime limits in README and docs site ([#100](https://github.com/stritti/revmesh/issues/100)) ([d93c5df](https://github.com/stritti/revmesh/commit/d93c5df8964fcf8b014a0b9871ba2fe8bc9bfbe5))
* move the plugin-list mention from the hero button to the footer ([#116](https://github.com/stritti/revmesh/issues/116)) ([8d37b94](https://github.com/stritti/revmesh/commit/8d37b94e0c12764dc18ef10cb4270832aee8f87a))
* spike for issue [#70](https://github.com/stritti/revmesh/issues/70) — convert a mesh body in the open design ([#109](https://github.com/stritti/revmesh/issues/109)) ([d41c52c](https://github.com/stritti/revmesh/commit/d41c52c2d0c97a2f084d38e29892daeaa3f18458))

## [0.2.0](https://github.com/stritti/revmesh/compare/v0.1.0...v0.2.0) (2026-11-26)


### Features

* **design:** dimension the stack's and combined's sketches ([#84](https://github.com/stritti/revmesh/issues/84)) ([dd18ad9](https://github.com/stritti/revmesh/commit/dd18ad940f437ad87a59cab412b23ac64765d949))
* **plugin:** check the recognised design in the app's sandbox before writing it ([#90](https://github.com/stritti/revmesh/issues/90)) ([322e7d7](https://github.com/stritti/revmesh/commit/322e7d7d8a92f553e14465eb87416d218cfa43d4))
* **plugin:** name the GitHub repository in plugin.json for SolidCraft's plugin card ([#87](https://github.com/stritti/revmesh/issues/87)) ([7d87983](https://github.com/stritti/revmesh/commit/7d87983b328df6c9bd563c86e29725a45912f28c))
* **plugin:** spell out the auto/mesh differences in the import dialog ([#91](https://github.com/stritti/revmesh/issues/91)) ([a8ad87e](https://github.com/stritti/revmesh/commit/a8ad87ebd99fcf81dc1db00b487fd4dbfb58ccf7))
* **recognize:** arc sides in cut-outs ([#82](https://github.com/stritti/revmesh/issues/82)) ([065147c](https://github.com/stritti/revmesh/commit/065147c8dba08fb9a895ab64e3e82c34064de80f))
* **recognize:** fit rim and foot rounds as tori in the profile plane ([#89](https://github.com/stritti/revmesh/issues/89)) ([71a13fe](https://github.com/stritti/revmesh/commit/71a13fe3a91b4d343585139b4539d2836c502a9d))
* **recognize:** headed holes opening on a step's level ([#85](https://github.com/stritti/revmesh/issues/85)) ([246db61](https://github.com/stritti/revmesh/commit/246db61a19d1afe285c80d643168c5947c0de281))
* **recognize:** robust circle fits for rim loops via fixed-seed RANSAC ([#88](https://github.com/stritti/revmesh/issues/88)) ([a2b4205](https://github.com/stritti/revmesh/commit/a2b42053d43b8aae8fc00ecdb96a1fd6b3f2b689))
* **report:** deviation report for combined, stacked and all-over-rounded parts ([#86](https://github.com/stritti/revmesh/issues/86)) ([8565616](https://github.com/stritti/revmesh/commit/8565616f9d4a976f1496964cc4846f699fac7713))


### Bug Fixes

* [ImgBot] Optimize images ([#93](https://github.com/stritti/revmesh/issues/93)) ([dcac8cd](https://github.com/stritti/revmesh/commit/dcac8cdbb5f6047f0e4e9e92acc3f61599b27c06))


### Documentation

* animated STL-to-design SVG as the home page hero ([#92](https://github.com/stritti/revmesh/issues/92)) ([27a0157](https://github.com/stritti/revmesh/commit/27a0157d6703fe7945c70d41e1539b1a45858b2d))
* make the home page benefit-first, move technical detail behind links ([#94](https://github.com/stritti/revmesh/issues/94)) ([81fab07](https://github.com/stritti/revmesh/commit/81fab072b52e8eb3cc1f0ebcf5e8a0d4ce03616e))
* **skills:** always check SolidCraft plugin-interface compatibility and full utilization ([#81](https://github.com/stritti/revmesh/issues/81)) ([6b0c962](https://github.com/stritti/revmesh/commit/6b0c9628444977180ee5a32c9389bbefd50e418e))

## [0.1.0](https://github.com/stritti/revmesh/compare/v0.1.0-beta.6...v0.1.0) (2026-11-25)


### Documentation

* **release:** note that a release PR needs a user-facing commit since the last release ([#78](https://github.com/stritti/revmesh/issues/78)) ([08a7d9d](https://github.com/stritti/revmesh/commit/08a7d9d519dced140aad23091bd73b0bcab0c3e1))

## [0.1.0-beta.6](https://github.com/stritti/revmesh/compare/v0.1.0-beta.5...v0.1.0-beta.6) (2026-11-25)


### Features

* check for a newer release on every import ([#63](https://github.com/stritti/revmesh/issues/63)) ([a92cbe9](https://github.com/stritti/revmesh/commit/a92cbe9cd350843657a504d36382b9214bdbf79a))
* **design:** angle the longest slanted side of an outline or cut-out sketch (roadmap 5.1) ([#72](https://github.com/stritti/revmesh/issues/72)) ([5b1e1b0](https://github.com/stritti/revmesh/commit/5b1e1b0b779e1f6f7550bbd33d824f0c430a5688))
* **design:** dimension every side of an outline and cut-out sketch ([#67](https://github.com/stritti/revmesh/issues/67)) ([75afacf](https://github.com/stritti/revmesh/commit/75afacfd73e6f3128c052b1f089f8eb5ce59b872))
* **plate:** recognise arc sides in outlines as sketch arcs ([#68](https://github.com/stritti/revmesh/issues/68)) ([3a9c9da](https://github.com/stritti/revmesh/commit/3a9c9da8495bfa5faf21627ef7153c31bdfbc4bf))
* **plate:** recognise pockets of any straight-sided outline ([#69](https://github.com/stritti/revmesh/issues/69)) ([c262639](https://github.com/stritti/revmesh/commit/c262639f5270920f9f7c00497386c613a9d3921d))
* **plate:** recognise steps down from the top face (along Z) ([#71](https://github.com/stritti/revmesh/issues/71)) ([e37fcf1](https://github.com/stritti/revmesh/commit/e37fcf1a49bc0e5a1ae13ec0654a33caa27667f1))
* **plugin:** give the stl importer its own icon in SolidCraft's Plugins menu ([#75](https://github.com/stritti/revmesh/issues/75)) ([f3f065b](https://github.com/stritti/revmesh/commit/f3f065b180527939e72c85b640db9d56b294c987))
* **report:** per-face surface deviation in the import report (roadmap 5.4) ([#74](https://github.com/stritti/revmesh/issues/74)) ([8d26b4c](https://github.com/stritti/revmesh/commit/8d26b4c595b6c52ca9ad1825bdfc3322363ae8da))


### Documentation

* add example STL parts and real Printables files with a gallery ([#61](https://github.com/stritti/revmesh/issues/61)) ([1a1d98b](https://github.com/stritti/revmesh/commit/1a1d98ba01ebf346bf0b0278ef556e50a413241d))
* add revmesh-recognition-knowhow agent skill ([#64](https://github.com/stritti/revmesh/issues/64)) ([203b1fc](https://github.com/stritti/revmesh/commit/203b1fc94b78ffd89476b4a9433ac46a26ed47f0))
* add roadmap items 6 and 7 from the code review against the references ([#66](https://github.com/stritti/revmesh/issues/66)) ([770957f](https://github.com/stritti/revmesh/commit/770957f01cc51ad6d58182a20b36cf2057d59bcb))

## [0.1.0-beta.5](https://github.com/stritti/revmesh/compare/v0.1.0-beta.4...v0.1.0-beta.5) (2026-11-24)


### Features

* **combined:** recognise openings through the outlines ([#58](https://github.com/stritti/revmesh/issues/58)) ([17e6bc2](https://github.com/stritti/revmesh/commit/17e6bc24cb501e6d6dc9bc491450f346db527909))
* **combined:** recognise round holes in combined extrusions ([#60](https://github.com/stritti/revmesh/issues/60)) ([da8d7cd](https://github.com/stritti/revmesh/commit/da8d7cd655430be29415072fee3e5afa1ec19ec9))
* **combined:** recognise straight blind cuts and pockets ([#59](https://github.com/stritti/revmesh/issues/59)) ([c79e558](https://github.com/stritti/revmesh/commit/c79e5583df40d300694b5aa6afec47800536039e))
* **plate:** recognise drafted bosses and chamfered boss tops ([#52](https://github.com/stritti/revmesh/issues/52)) ([b50ea33](https://github.com/stritti/revmesh/commit/b50ea33ca54d70a509aac15130050fda57bff897))
* **plate:** recognise rounded hole rims ([#55](https://github.com/stritti/revmesh/issues/55)) ([5590d6a](https://github.com/stritti/revmesh/commit/5590d6a3329a6d55e33a761923046580b7db2f18))
* recognise intersections of outlines extruded along X, Y and Z ([#57](https://github.com/stritti/revmesh/issues/57)) ([8e1185c](https://github.com/stritti/revmesh/commit/8e1185c31825b1e1e5959a84ef1ace69b92079a8))
* recognise outlines stacked along an axis ([#62](https://github.com/stritti/revmesh/issues/62)) ([c0d3ae2](https://github.com/stritti/revmesh/commit/c0d3ae2bdb2c2e15cc4dd84abf1a72c28594ce4d))
* translate the plugin's texts into German (i18n, English default) ([#56](https://github.com/stritti/revmesh/issues/56)) ([15c1653](https://github.com/stritti/revmesh/commit/15c165393c0078f7a0ae9915a5412fc8f99a2571))


### Documentation

* map concepts from the tools and literature to mesh2cad and revmesh ([#53](https://github.com/stritti/revmesh/issues/53)) ([594d055](https://github.com/stritti/revmesh/commit/594d05578b47bb77f8f03b2f1dd5b286e6d521be))

## [0.1.0-beta.4](https://github.com/stritti/revmesh/compare/v0.1.0-beta.3...v0.1.0-beta.4) (2026-11-24)


### Features

* check rebuilds against the source mesh (roadmap 4) ([#45](https://github.com/stritti/revmesh/issues/45)) ([968b92c](https://github.com/stritti/revmesh/commit/968b92ccbdc21d97c58dd838e15b22eacb8d4667))
* **ci:** enforce a &gt;= 80% line-coverage gate on revmesh-core, documented in the agent skills ([#44](https://github.com/stritti/revmesh/issues/44)) ([181e9cd](https://github.com/stritti/revmesh/commit/181e9cd55528d1a036d7620faeaf5ddb88a3f6a0))
* **plate:** recognise rounds at the foot of round bosses ([#51](https://github.com/stritti/revmesh/issues/51)) ([e8c7b36](https://github.com/stritti/revmesh/commit/e8c7b36aebd5a4a9260a5ec1caed56a1949328bf))
* recognise boxes with all twelve edges rounded (edge_fillet_r) ([#47](https://github.com/stritti/revmesh/issues/47)) ([7b678e7](https://github.com/stritti/revmesh/commit/7b678e7ec17e9d9fd2acdce5665743ea55461bf8))
* recognise extrusions along X and Y ([#42](https://github.com/stritti/revmesh/issues/42)) ([a169c0a](https://github.com/stritti/revmesh/commit/a169c0af1c5399f6578b0a8ddc9f1553061fae26))


### Documentation

* add agent skills for SolidCraft WebAssembly plugin development ([#41](https://github.com/stritti/revmesh/issues/41)) ([b2af198](https://github.com/stritti/revmesh/commit/b2af1985328930c3b33c6c60dba5f19ae82e4438))
* list comparable mesh-to-CAD tools with links, licenses and matrix ([#50](https://github.com/stritti/revmesh/issues/50)) ([0c386c4](https://github.com/stritti/revmesh/commit/0c386c4d1a45524b775b50da9712abe811004a29))

## [0.1.0-beta.3](https://github.com/stritti/revmesh/compare/v0.1.0-beta.2...v0.1.0-beta.3) (2026-11-23)


### Bug Fixes

* cut the first beta release under the revmesh name ([#35](https://github.com/stritti/revmesh/issues/35)) ([71412cc](https://github.com/stritti/revmesh/commit/71412cc22c3f84f20ac9a901f4f23f11f79d1e7a))

## [0.1.0-beta.2](https://github.com/stritti/revmesh/compare/v0.1.0-beta.1...v0.1.0-beta.2) (2026-11-22)


### Features

* name parameters as mesh2cad does and keep the part in place ([#9](https://github.com/stritti/revmesh/issues/9)) ([da49758](https://github.com/stritti/revmesh/commit/da49758e90e2e7c9f38cd00923b02fbd959a40d4))
* **plate:** recognise blind holes ([#14](https://github.com/stritti/revmesh/issues/14)) ([a6c067c](https://github.com/stritti/revmesh/commit/a6c067c3e8a3a55f15b9e9062e874b7e43f76ad2))
* **plate:** recognise polygonal cut-outs ([#21](https://github.com/stritti/revmesh/issues/21)) ([ee4bcf6](https://github.com/stritti/revmesh/commit/ee4bcf609203c6dd0fe061069c1ed3f42d930499))
* **plate:** recognise rectangular pads and pockets ([#22](https://github.com/stritti/revmesh/issues/22)) ([ac47e78](https://github.com/stritti/revmesh/commit/ac47e787a20344b6b6c5e27fb326fe2b14f337ad))
* **plate:** recognise round bosses on the top face ([#20](https://github.com/stritti/revmesh/issues/20)) ([f77c985](https://github.com/stritti/revmesh/commit/f77c9850b302991219d06e67ec7eaf5f41a51307))
* **plate:** recognise straight slots ([#15](https://github.com/stritti/revmesh/issues/15)) ([2bc1a2b](https://github.com/stritti/revmesh/commit/2bc1a2bb8e725749963388f62fe86033ecc9939c))
* **recognize:** counterbored and countersunk holes ([#13](https://github.com/stritti/revmesh/issues/13)) ([aa80639](https://github.com/stritti/revmesh/commit/aa80639752a961193fe60db18a53c95b57422be7))
* **recognize:** hole rows, grids and bolt circles as SolidCraft patterns ([#11](https://github.com/stritti/revmesh/issues/11)) ([3c4a64d](https://github.com/stritti/revmesh/commit/3c4a64d0a9fd9a034efe510e0d687d1ca7ee84e6))


### Bug Fixes

* **import:** preserve placement and handle STL input limits ([#32](https://github.com/stritti/revmesh/issues/32)) ([9769821](https://github.com/stritti/revmesh/commit/9769821494416353a5e5596efb91426c6b10ea8d))
* **recognize:** recognise STL files that SolidCraft itself exports ([#12](https://github.com/stritti/revmesh/issues/12)) ([1839760](https://github.com/stritti/revmesh/commit/18397609897781bcdd527dc87731a608b3da27b0))


### Documentation

* explain how to use the plugin in SolidCraft ([#6](https://github.com/stritti/revmesh/issues/6)) ([2147de1](https://github.com/stritti/revmesh/commit/2147de1bc9db6556a5f263d369c628618d7f36ea))
* publish a VitePress site on GitHub Pages ([#10](https://github.com/stritti/revmesh/issues/10)) ([e8a6486](https://github.com/stritti/revmesh/commit/e8a64864f5147c13dc425c249a02d8d6a6f0f780))

## 0.1.0-beta.1 (2026-11-21)


### Features

* project skeleton for the revmesh SolidCraft importer ([66706d6](https://github.com/stritti/revmesh/commit/66706d694a40899bc86997f3fdc193fa72676e23))
* **recognize:** recognise plates with any outline of straight sides ([5e248b4](https://github.com/stritti/revmesh/commit/5e248b45ef2a1034b19e6d5bfae7673d443065d4))
* **recognize:** recognise plates with holes, rounded corners and any straight-sided outline ([9ac04bd](https://github.com/stritti/revmesh/commit/9ac04bd00a83ebc97b8e5c22090fbb06822db883))
* **recognize:** recognise plates with through holes and rounded corners ([24eae8e](https://github.com/stritti/revmesh/commit/24eae8e5f368dd31800bdc567ae169666920635a))


### Bug Fixes

* **recognize:** fit rounded corners robustly in single-precision STL ([533eb14](https://github.com/stritti/revmesh/commit/533eb14d90fa5969e2b54ec2157cc88997e3c737))
* **recognize:** refuse D-shaped cut-outs, fillet before holes, linear outline scan ([f96ce65](https://github.com/stritti/revmesh/commit/f96ce6569224bf04d0119db0afd9ab59dd0e09a2))
* stream large STL files, reject broken ones, own token for release-please ([#5](https://github.com/stritti/revmesh/issues/5)) ([8313750](https://github.com/stritti/revmesh/commit/8313750630eeb66a12b0a54fc4cfbf52b11f2b1c))
