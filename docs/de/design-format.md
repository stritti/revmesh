# Das SolidCraft-Design-Format, so wie revmesh es schreibt

SolidCrafts Dokumentenformat ist intern und hat kein veröffentlichtes Schema. Diese Seite hält fest, worauf
revmesh sich verlässt, gelernt aus Konstruktionen, die SolidCraft als JSON gespeichert hat (verifiziert gegen
0.80.0) und aus handgeschriebenen Dateien, die darin geöffnet wurden. Prüfe es mit jedem SolidCraft-Release
erneut.

## Version

`"format": "solidcraft/110"`: SolidCraft 0.80.0 speichert selbst `solidcraft/110`, und revmesh schreibt genau
dieses Format. Ein älteres Format ließe sich weiterhin öffnen, aber SolidCraft wendet dann bei jedem Import
seine Upgrade-Schritte an, und diese markieren die Features mit Altlast-Flags (`least_face_piece_order` an
jedem Feature, `mirror_outward` an jeder Bohrung), die die importierte Historie auf das Verhalten eines
älteren Builds festlegen. Zwei Gates halten das Format aktuell: der Workflow `SolidCraft version` vergleicht
`FORMAT` bei jedem PR und wöchentlich mit dem höchsten `crates/doc/src/format/v<N>` am gepinnten Tag, und
`cargo xtask plugin-test` (auch `cargo xtask design-format`) vergleicht es mit dem Format, das das gepinnte
`solidcraft-cli` speichert.

### Das Format upgraden

Speichert ein SolidCraft-Release ein neueres Format, schlagen beide Gates fehl. Der Workflow
`SolidCraft version` führt die folgenden Schritte auf seinem Update-PR dann automatisch aus —
`FORMAT` anheben, Golden-Designs neu erzeugen, den Sprung mit
`cargo xtask design-format --from <alt>` beweisen — und stoppt statt den PR zu öffnen, wenn der
Beweis fehlschlägt, also wenn ein Upgrade-Schritt ändern würde, was revmesh schreibt. Dann:

1. Die Änderungsdateien `crates/doc/src/format/v<N>/*.rs` jedes neuen Formats am Release-Tag in
   tangency-labs/solidcraft lesen, vor allem die mit `pub fn step` (sie schreiben ältere Designs beim
   Öffnen um) und die, die ein Feature betreffen, das revmesh schreibt.
2. `FORMAT` in `crates/revmesh-core/src/design/mod.rs` anheben und
   `SOLIDCRAFT_CLI=… cargo xtask design-format --from solidcraft/<alt>` ausführen: Es importiert jedes
   Fixture (`plugin/revmesh/tests`, `examples`) mit den Standardoptionen und mit `align` + `approximate`,
   baut jedes Design einmal als `<alt>` (von SolidCraft aktualisiert) und einmal als `FORMAT` (wie
   geschrieben gelesen) und schlägt fehl, wenn sich ein Körper in Name, Flächen, Kanten, Volumen oder
   Oberfläche unterscheidet. Ein Unterschied heißt, dass ein Upgrade-Schritt ändert, was revmesh schreibt:
   dann schreiben, was der Schritt schreibt (oder das neue Feld, das er einführt), statt nur umzubenennen.
3. Die Golden-Designs mit ihren dokumentierten Befehlen neu erzeugen
   (`crates/revmesh-core/tests/data/plate-with-hole.json`, `plugin/revmesh-convert/tests/mesh-*.json`)
   und diese Seite aktualisieren (EN und DE).

Der Sprung von 63 auf 84 (SolidCraft 0.59.0) hat alle 106 Fixture-Designs identisch neu gebaut; das
Upgrade fügte nur die zwei oben genannten Altlast-Flags hinzu. Der Sprung von 84 auf 85 (SolidCraft
0.62.0) hat alle Fixture-Designs identisch neu gebaut (`cargo xtask design-format --from
solidcraft/84`); die v85-Upgrade-Schritte betreffen Konstruktions-Referenzen, Extrude-Flächennamen,
Thicken-Häute und Gewindeflanken — nichts davon schreibt revmesh. Der Sprung von 85 auf 86
(SolidCraft 0.62.0) hat alle Fixture-Designs identisch neu gebaut (`cargo xtask design-format --from
solidcraft/85`); v86 hat keine Upgrade-Schritte, nur neue optionale Felder (`keep_removed` eines
Schnitts, Plugin-Daten-Auslassungen, akzeptierte Kabelwege), die revmesh nicht schreibt.
Der Sprung von 88 auf 89 (SolidCraft 0.62.0) hat alle Fixture-Designs identisch neu gebaut
(`cargo xtask design-format --from solidcraft/88`); der einzige v89-Upgrade-Schritt schreibt
Blech-Feature-Regelnamen um (RM-030, die revmesh noch nicht schreibt), und die übrigen Änderungen
sind neue optionale Felder und Cache-Synonyme, die revmesh nicht schreibt.

Der Sprung von 89 auf 90 (SolidCraft 0.65.0) hat alle Fixture-Designs identisch neu gebaut
(`cargo xtask design-format --from solidcraft/89`); der einzige v90-Upgrade-Schritt markiert
gespeicherte geflippte Align-Features (`flip_moves_only`), die revmesh nicht schreibt, und die übrigen
Änderungen sind neue optionale Felder, die revmesh nicht schreibt.

Der Sprung von 92 auf 93 (SolidCraft 0.66.0) hat alle
Fixture-Designs identisch neu gebaut (`cargo xtask design-format --from solidcraft/92`); v93 hat keine
Upgrade-Schritte, sondern nur neue optionale Felder und neue Feature-Arten (Rebuild Surface, Living
Hinge, 3D-Skizzen-Constraints, `auto_base` bei Plane at Angle, BOM-Link-Unterdrückung, Move-Einträge
im Modell-Cache, Midsurface-`tolerance`, `shown_pick`), die revmesh nicht schreibt.

## Obere Ebene

```json
{
  "format": "solidcraft/110", "name": "", "units": "mm",
  "params": [ ... ], "features": [ ... ],
  "next_id": 5, "reserved_body_names": ["Body1"], "next_component_color_index": 0
}
```

Ein leerer `name` nennt die Konstruktion nach der importierten Datei.

## Parameter

```json
{"name": "base_x", "expr": "70 mm", "unit": "mm", "model": false}
{"name": "d1",     "expr": "base_x", "unit": "mm", "model": true}
```

`model: false`-Parameter sind die des Nutzers, angezeigt im Parameter-Panel. `model: true`- ones gehören
zu Features (Skizzen-Bemaßungen) und werden von einem Ausdruck getrieben.

## Features, die revmesh schreibt

| `type` | Schlüsselfelder | Anmerkungen |
|---|---|---|
| `sketch` | `plane: {"type":"origin","name":"XY"}`, `sketch: {points, curves, constraints, counters}` | Punkt 0 ist der feste Ursprung. Kurven sind `line`, `arc` und `ellipse`; Bedingungen umfassen `length`, `diameter`, `radius`, `angle` und den Rest. Kurven und Bedingungen verweisen per **Index** auf Punkte und Kurven. Eine `length`-/`diameter`-/`radius`-Bedingung nennt ihren Modell-Parameter in `param`. |
| `extrude` | `sketch` (Feature-ID), `profiles: {"type":"all"}`, `extent: {distance, convention:"total_distance", direction:"positive"}`, `operation: "new_body"` | `body_names` listet den Body auf, den es erzeugt. Ein Schnitt durch alles in beide Richtungen von seiner Skizze: `extent: {distance: "0", convention: "total_distance", direction: "symmetric", through_all: true}`, `operation: "cut"`. |
| `hole` | `position` (Zahlen), `at` (drei Ausdrücke), `direction`, `diameter`, `depth` (einer Sacklochbohrung, von der Fläche; durch alles ohne), `hole: {"type":"simple"}` oder `{"type":"counterbore", cb_diameter, cb_depth}` oder `{"type":"countersink", cs_diameter, cs_angle}` | `at` folgt Parametern; `position` ist die Wahl, von der SolidCraft startet. Eine Bohrung, deren Senkung oder Kegelsenkung auf der Unterseite sitzt, startet dort mit `direction: [0, 0, 1]`. Eine gesenkte Bohrung, die auf der Ebene einer Stufe öffnet (ein Taschenboden nach oben), wird von dieser Ebene gebohrt: Der Achsen-Ausdruck von `at` ist die Fläche der Ebene `<top> - pocket_<n>_depth`, und eine verrundete Kante dort wird an der Startkante der Tasche verrundet (`F<Pocket<n>>:start\|F<hole>:bore:side:0`), geschrieben nach dieser Tasche. `cs_angle` ist der volle Kegelwinkel; ein Parameter in Grad treibt ihn. |
| `fillet` | `edge_names`, `edges` (ein Punkt pro Kante), `radius`, `tangent_chain: false`, wo nur die gewählten Kanten behandelt werden | Siehe unten. |
| `box` | `corner` (drei Ausdrücke: die niedrigste Ecke), `length` (X), `width` (Y), `height` (Z), `operation: "join"` oder `"cut"` | SolidCrafts Box-Primitive. |
| `cylinder` | `base` (drei Ausdrücke: Mittelpunkt der Grundfläche), `axis: [0, 0, 1]`, `radius`, `height`, `operation: "join"` | SolidCrafts eigener Zylinder-Primitive speichert `radius` als `"(10 mm) / 2"`, wenn man ihm einen Durchmesser gibt; revmesh schreibt `"boss_<n>_d / 2"`. |
| `move` | `bodies: ["Body1"]`, `translate: [x, y, z]` (drei Ausdrücke) | Verschiebt den ganzen Body; spätere Features nutzen Weltkoordinaten. Die Flächennamen der Extrusion (`F2:side:l1`) bleiben danach gültig. Das Format dreht Bodies auch: `rotate_axis` (eine Richtung) und `angle` (ein Ausdruck), um `origin` (drei Ausdrücke, Standard der Ursprung); zuerst wird rechtshändig gedreht, dann verschoben. revmesh beendet damit die Konstruktion eines Teils, das schräg in der Datei liegt, als `Turn1`: `angle: "turn"`, ohne Verschiebung, um die unterste Ecke des gerade liegenden Teils (Roadmap 6.1). Die Placement-Probe misst, dass SolidCraft den Body wirklich dreht (RM-008). |
| `pattern` | `features: [ids]`, `pattern: {"type": "rectangular", dir1, count1, spacing1, dir2?, count2?, spacing2?}` oder `{"type": "circular", origin: [3 Ausdrücke], axis, count, angle: "360 deg"}` | Anzahlen inklusive des Originals und Ausdrücke; ein als Anzahl genutzter Parameter darf keine Einheit haben (`"unit": ""`), SolidCraft verweigert eine Länge. Richtungen und die Achse sind Zahlen. |
| `mesh_import` | `file`, `meshes: [{name, positions, triangles}]` | Flache `x,y,z`-Positionen, jede verschiedene Ecke einmal, und flache Ecken-Indizes darauf (drei pro Dreieck); `body_names` listet die Bodies. Eine Position ist eine einfachgenaue Zahl, wenn sie den Roundtrip übersteht (die Präzision des STL selbst, damit die Datei klein bleibt), sonst eine doppeltgenaue — Teile weit vom Ursprung behalten so ihre Präzision. |
| `mesh_convert` | `body` (der Netzkörper), `tolerance` (`"0.05 mm"`), `method: "reconstruct"` (fehlt bei der Standardmethode) | Macht aus dem Netzkörper einen Volumenkörper gleichen Namens. Ohne `method` für die Stopfen eines teilweise erkannten Teils, mit ihr für den Volumenkörper-Rückfall (`revmesh_core::solid`). |

In einer Konstruktion mit mehreren Körpern nennt ein Feature, das Material ändert, auch die einzigen
Körper, auf die es wirkt: `participants: ["Body2"]`. Ohne das wirkt ein Schnitt auf jeden Körper, den er trifft.

## Ebenen

Die `plane` einer Skizze nennt eine der Ursprungsebenen (nur ein schräger seitlicher Schnitt hat eine eigene Ebene). Ihre Achsen, wie SolidCraft sie definiert
(`Plane` in `solidcore-record`): `XY`-Skizzen (x, y) mit Normale +Z, `YZ`-Skizzen (y, z) mit Normale +X und
`XZ`-Skizzen (x, -z) mit Normale +Y. Eine Extrusion mit `direction: "positive"` läuft entlang der Normalen
der Ebene, daher extrudiert eine Skizze auf `YZ` entlang +X und eine auf `XZ` entlang +Y. So schreibt
revmesh ein Teil, das entlang X oder Y steht: Die Koordinaten des erkannten Profils sind exakt die
Skizzen-Koordinaten auf dieser Ebene, und das Teil wird per `move` nach der Extrusion dorthin verschoben, wo
es in der Datei liegt, wie bei einer Z-Platte.

## Kombinierte Extrusionen

Ein Teil, das der Schnitt von Konturen ist, die entlang zweier oder dreier Achsen extrudiert werden, bekommt
eine Skizze pro Kontur auf der Ursprungsebene ihrer Achse (die Ecken der Kontur sind dort die
Skizzen-Koordinaten, die niedrigste Ecke der Bounding Box des Teils am Ursprung, daher auf `XZ` die zweite
Koordinate -Z) und eine Extrusion davon, `extent: {distance: "extrude_<a>_len", direction: "positive"}`, quer
durch das ganze Teil. Jede Kontur-Skizze wird wie die einer Platte bemaßt: eine `Length`-Bedingung pro
treibender Seite, getrieben von `outline_<a>_<i>_len` (`<a>` der Achsen-Buchstabe), und eine `Angle` an ihrer
längsten schrägen Seite, getrieben von `outline_<a>_<i>_angle`, sodass ein kombiniertes Teil in SolidCraft
ebenso Seite für Seite neu bemaßt und neu gewinkelt wird. Die erste Extrusion erzeugt den Body
(`operation: "new_body"`), jede weitere hat `operation: "intersect"` ohne `body_names` und ohne Ziele:
SolidCraft schneidet den bestehenden Body, koinzidente Flächen eingeschlossen, wie `solidcraft-cli 0.80.0`
ihn baut. Ein `move` bringt den Body dann dorthin, wo er ist, seine Translation entlang der Achse jeder
Kontur `extrude_<a>_0`. Ändert man `extrude_x_len` von 60 auf 50 bei `plugin/revmesh/tests/combined.stl`,
baut es auf 32.500 mm³ neu, wie gerechnet, und `extrude_z_0 = 10` hebt das Teil um 10 mm an.

Eine Kontur mit Öffnungen quer durch sie zeichnet diese in ihrer Skizze nach der Kontur (ihre Linien `l1` bis
`l<n>` zuerst, jede Öffnung bemaßt mit `cutout_<n>_<i>_len`/`cutout_<n>_<i>_angle`, über die Konturen in
Design-Reihenfolge nummeriert) und extrudiert `profiles: {"type": "curves", "loops": [["l1", …, "l<n>"]]}`:
das Profil, dessen äußere Schleife die Kontur ist, die Schleifen darin ihre Löcher. Mit `{"type": "all"}`
extrudiert SolidCraft jede Region, die Öffnungen eingeschlossen, und sie kämen wieder gefüllt
(`plugin/revmesh/tests/combined-windows.stl` baut auf 37.000 statt 35.410 mm³ neu).

Ein gerader Sackloch-Schnitt kommt nach den Schnitten und vor dem `move`, im eigenen Frame des Teils:
`Cut<n>Sketch` auf der Ursprungsebene seiner Achse (seine Kontur bemaßt mit
`cut_<n>_<i>_len`/`cut_<n>_<i>_angle`), und `Cut<n>`, eine Extrusion mit `operation: "cut"` und
`extent: {distance: "cut_<n>_len", direction: "positive", start_offset: "cut_<n>_0 - extrude_<a>_0"}`:
`start_offset` (so speichert SolidCraft es) verschiebt den Start entlang der Normalen der Ebene, und
`cut_<n>_0` ist, wo der Schnitt in der Datei beginnt, daher wird die Translation des `move` entlang der Achse
wieder abgezogen (eine Zahl, wo die Achse keine Kontur hat). Eine rechteckige Tasche ist ein Schnitt entlang
jeder Achse, entlang der sie geschlossen oder offen ist; wie bei mesh2cad gewinnt die längste (bei Gleichstand
die erste von X, Y und Z), daher wird die Tasche von `combined-pocket.stl` entlang X von 5 bis 15 geschnitten,
und `cut_1_len = 20` baut auf 36.400 mm³ neu, wie gerechnet. revmesh nummeriert Schnitte nach Achse und Start;
mesh2cad in der Reihenfolge seiner Netz-Regionen, daher können die Nummern bei mehreren Schnitten abweichen.

Eine runde Bohrung ist ein `cylinder` mit `operation: "cut"`, ebenfalls vor dem `move`: `radius:
"hole_<n>_d / 2"`, `base` die zwei Koordinaten der Bohrung im Frame des Teils (`hole_<n>_x - extrude_x_0`,
oder weniger eine Zahl, wo die Achse keine Kontur hat) und, entlang ihrer Achse, `-1` mit
`height: "extrude_<a>_len + 2"` für eine Durchgangsbohrung (1 mm über jedes Ende hinaus), oder 1 mm außerhalb
der Fläche, auf der eine Sacklochbohrung öffnet, mit `height: "hole_<n>_depth + 1"` und `axis` ins Teil hinein.
Ein Zylinder braucht keine Startfläche, daher darf eine Bohrung in eine schräge Seite eintreten. Bei
`plugin/revmesh/tests/combined-holes.stl` (gebaut mit SolidCraft-Zylinder-Schnitten) baut die Konstruktion
auf 35.272.124 mm³ neu, wie SolidCraft die Quelle vermisst, und `hole_3_d = 8`, `hole_2_depth = 5` auf
34.675.221 mm³, wie gerechnet; mesh2cad schreibt dieselben 14 Parameter und Werte für die als `fine`
exportierte Datei.

Eine 45°-Fase an der Mündung einer Bohrung, wo sie auf einer Fläche der Box öffnet (mesh2cads
`hole_<n>_chamfer`; Prusas Druckteile tragen eine an der Druckbett-Seite der meisten Bohrungen), ist
ein `cone` nach dem Zylinder der Bohrung: von 1 mm außerhalb dieser Fläche, wo er 1 mm breiter ist,
`radius: "hole_<n>_d / 2 + hole_<n>_chamfer + 1"` bis `top_radius: "hole_<n>_d / 2"`, `height:
"hole_<n>_chamfer + 1"`, `operation: "cut"` (`hole_<n>_chamfer_lo` und `_hi`, wenn beide Enden
verschiedene tragen). `plugin/revmesh/tests/combined-chamfers.stl` ist diese Konstruktion, von
SolidCraft gebaut aus `crates/revmesh-core/tests/data/combined-chamfers-source.json`
(`solidcraft-cli run --in combined-chamfers-source.json --out combined-chamfers.stl --chord 0.02`):
Fasen von 0,5, 0,8 und 1 mm an den drei Bohrungen von `combined-holes.stl`; sie baut auf
35.255.393 mm³ neu, wie SolidCraft die Quelle vermisst.

Eine 45°-Verjüngung unter dem Boden einer Sacklochbohrung (mesh2cads `chamfer_in`) ist ein
`cone` nach dem Zylinder der Bohrung, von ihrem Kreis, wo die Wand endet, `hole_<n>_depth` von
der Fläche, auf der sie öffnet, hinein bis `top_radius: "hole_<n>_d / 2 - hole_<n>_chamfer_in"`,
`height: "hole_<n>_chamfer_in"`, `operation: "cut"`. `plugin/revmesh/tests/combined-tapers.stl`
ist das Teil von `combined-chamfers.stl` mit einer 1-mm-Verjüngung unter der Sacklochbohrung
entlang Y, gebaut aus `crates/revmesh-core/tests/data/combined-tapers-source.json`; es baut auf
35.248,063 mm³ neu, wie SolidCraft die Quelle vermisst, und mit `hole_2_chamfer_in = 1.5` auf
35.247,146 mm³, wie die Quelle mit derselben Änderung.

Eine Kontur ohne Öffnungen kann Kreisbogenseiten haben (das runde Ende eines Langlochs, eine
Wölbung, eine verrundete Ecke als Bogen zwischen ihren Tangentenpunkten): jede ist eine
`arc`-Kurve um einen freien Mittelpunkt mit einer `Diameter`-Bemaßung, gesteuert von
`outline_<a>_arc_<i>_d`, wie bei einer Platte (`polygon_sketch_arcs`). Die gekrümmten Wände
werden wie Bohrungen gefunden — nahezu achsparallele Facetten, deren Ecken auf einem Kreis
liegen, hier nur über einen Teil des Umfangs — und jede muss auf einer Bogenseite der Kontur
entlang ihrer Achse liegen. `plugin/revmesh/tests/combined-arcs.stl` ist ein Langloch 60 x 20
(runde Enden mit Radius 10) entlang Z, geschnitten von einer Rampe entlang Y, von SolidCraft
gebaut aus `crates/revmesh-core/tests/data/combined-arcs-source.json` (`--chord 0.02`); es baut
auf 26.235,250 mm³ neu, wie SolidCraft die Quelle vermisst, und mit `outline_z_arc_1_d = 16` auf
19.953,227 mm³, wie die Quelle mit derselben Änderung.

Die runden Seiten eines Schnitts sind `arc`-Kurven (Roadmap 5.5), wie die einer Kontur:
`cut_<n>_arc_<i>_d`, die einer Insel `cut_<n>_island_<k>_arc_<i>_d`. Ein Schnitt, dessen Kontur aus
zwei geraden Seiten und zwei runden Enden besteht, wird wie das Langloch einer Platte gezeichnet, mit
`cut_<n>_slot_len`, `cut_<n>_slot_w`, den zwei Koordinaten seiner Mitte (`cut_<n>_slot_x`, `_y` oder
`_z`) und `cut_<n>_slot_angle`; seine Tiefe ist `cut_<n>_len`. Ein Schnitt, der nur auf der hohen
Fläche des Teils öffnet, beginnt bei `cut_<n>_0 = <diese Fläche> - cut_<n>_len`; eine geänderte Länge
verschiebt also seinen Boden und nicht seine Öffnung, außer ein anderer Schnitt geht von diesem Boden
weiter oder das fertige Teil trägt Verrundungen oder Fasen. Schnitte, deren Rand eine Verrundung oder Fase trägt, und die Teile eines teilweisen Designs
behalten gerade Seiten, ebenso ein Design, das SolidCraft mit Bögen nicht bauen kann: Es wird dann
noch einmal mit den Seiten des Meshes versucht.

Ein Schnitt darf Inseln stehen lassen (die Innenfläche eines Buchstabens in eingraviertem
Text): sie werden in seiner Skizze nach seiner Kontur gezeichnet, jede Seite über
`cut_<n>_island_<k>_<i>_len` (und `_angle`), und die Extrusion des Schnitts nimmt die Schleife
der Kontur als Profil (`profiles: {"loops": [["l1", …]]}`), sodass die Inseln die Löcher des
Profils sind. Der Boden einer Tasche darf auf eine weiterführende Bohrung öffnen (eine
Mutterfalle über einer Schraubenbohrung): die Bohrung ist eine der Bohrungen des Teils, durch den
Boden. Eine Durchgangsbohrung, die entlang ihrer Achse von Taschen und Schlitzen unterbrochen
wird, ist ein `Hole<n>`. `plugin/revmesh/tests/combined-traps.stl` ist ein Teil 40 x 30 x 20 mit
einer sechseckigen Mutterfalle ab z = 6 über einer Z-Bohrung, einem 0,8 tief in die Unterseite
gravierten Ring um eine Insel und einem Schlitz quer über eine X-Bohrung, gebaut aus
`crates/revmesh-core/tests/data/combined-traps-source.json`; es baut auf 20.051,164 mm³ neu, wie
SolidCraft die Quelle vermisst, mit `hole_2_d = 4` auf 20.018,177 mm³ und mit `cut_2_len = 10`
auf 20.150,191 mm³, wie berechnet.

## Gestapelte Extrusionen

Ein Stapel von Konturen entlang einer Achse ist pro Band eine `Sketch<k>` und eine `Extrude<k>`: die erste
`operation: "new_body"`, die anderen `operation: "join"` mit `extent.start_offset:
"extrude_<a><k>_0 - extrude_<a>1_0"`, dann ein `move`, dessen Translation entlang der Achse `extrude_<a>1_0`
ist. Die Starts der Bänder nach dem ersten sind Nutzer-Parameter mit Ausdrücken
(`extrude_z2_0 = extrude_z1_0 + extrude_z1_len`), daher hebt eine neue Höhe eines Bandes die Bänder darüber an. Die Skizze jedes Bands wird
wie die Kontur einer Platte bemaßt: eine `Length` pro treibender Seite seiner Kontur, getrieben von
`outline_<k>_<i>_len`, und eine `Angle` an ihrer längsten schrägen Seite, getrieben von
`outline_<k>_<i>_angle` (Öffnungen durch das Band mit `cutout_<n>_<i>_len`/`_angle`, über die Bänder
nummeriert). SolidCraft fusioniert Bänder, die sich Fläche an Fläche treffen, zu einem Body
(`solidcraft-cli 0.80.0`); mesh2cad überlappt sie um 0.02 mm für OpenCascades Fuse, was SolidCraft nicht
braucht. `plugin/revmesh/tests/stack.stl` (eine Basis, ein L und ein Rhombus) baut auf 34.296 mm³ entlang Z
und, gedreht, entlang Y neu; `extrude_z1_len = 15` baut auf 46.296 mm³, die Bänder darüber um 5 mm angehoben.
Runde Öffnungen im Schnitt jedes Bands sind Bohrungen durch den ganzen Stapel: ein `Hole<n>` pro Bohrung,
entlang der Achse von der Oberseite hindurch gebohrt, getrieben von `hole_<n>_d` und positioniert durch
`hole_<n>_<l>`, an der Grundfläche verankert (Roadmap 8.1). `plugin/revmesh/tests/stack-hole.stl` (eine Basis,
ein L und ein Rhombus mit einer Ø5-Bohrung bei (20, 14) durch alle drei Bänder) baut auf 32.706,2237 mm³ neu.

Trägt die Oberkante des obersten Bandes an allen seinen Kanten eine Fase (eine Fase, oder ein Dach, wenn
die Fasen sich treffen), schreibt die Konstruktion nach dem `move` ein `chamfer`-Feature: seine
`edge_names` sind für jede Seite `i` `F<id>:side:l<i>|F<id>:top` der Extrusion des obersten Bands, seine
`edges` die Seitenmitten auf der Oberseite, und `distance` läuft entlang der am höchsten zeigenden
Fläche, mit `distance2` entlang der anderen, wenn beide verschieden sind — entlang der Oberseite
(von der Kante hinein) bei einem Stapel entlang Z; bei einem Stapel entlang X oder Y bekommen die
Kanten, deren Seitenfläche nach oben zeigt, ein zweites `chamfer`-Feature mit vertauschten
Distanzen. Getrieben von `chamfer` (45°) oder `chamfer_w`/`chamfer_h`.

Was von einer anderen Seite in die Bänder geschnitten ist (Roadmap 11.3), folgt nach den Bändern und
vor dem `move`; seine Lage bezieht sich also auf das Teil im Ursprung. Eine Bohrung ist ein `cylinder` mit
`operation: "cut"` namens `SideHole<n>`, gesteuert von `side_hole_<n>_d`, `_len` und `_x`/`_y`/`_z`.
Eine Senkung oder Bohrerspitze ist ein `cone`-Schnitt `Sink<n>`, gesteuert von `sink_<n>_d`, `_tip_d`
(entfällt bei einer Spitze, deren `top_radius` 0 ist), `_len` und der Lage. Ein Schlitz, ein Fenster,
eine Schräge oder eine Strebe ist eine Skizze `SideCut<n>Sketch` auf einer Ursprungsebene und ein
`extrude`-Schnitt `SideCut<n>` ab `side_cut_<n>_0` über `side_cut_<n>_len`. Verläuft er schräg zu
den Achsen des Teils, liegt die Skizze auf einer eigenen Ebene durch den Ursprung
(`"plane": {"type": "custom", "plane": {"origin", "x_dir", "y_dir"}}`), `y_dir` entlang der Achse der
Bänder. Wo nur Luft folgt, läuft ein
Schnitt bis zu 1 mm über die Bänder hinaus, damit keine seiner Flächen in einer der ihren liegt; ebenso
läuft das enge Ende einer Senkung in ihre Bohrung hinein.
Entlang der Achse der Bänder ist jeder Schnitt von dem Bandende aus platziert, mit dem er wandert, und behält so
seinen Platz, wenn ein anderes Band länger wird: das Ende der Bänder, zu dem er offen ist, sonst ein Bandende, an
dem er beginnt oder endet, sonst das seiner Mitte nächste. Die Lage einer Bohrung oder Senkung auf dieser Achse
ist dann dieses Ende und der Rest des Wegs (`extrude_z1_len + 2.5 mm`), und eine `SideCut<n>Sketch` liegt dort auf
einer Ebene (`"plane": {"type": "placed", "origin": ["0", "0", "extrude_z1_len"], "x_dir", "y_dir"}`), ihre
Punkte von ihr aus gemessen. Nur was mit dem Anfang des ersten Bands wandert, der sich nie verschiebt, behält eine
feste Lage und die oben genannten Ebenen.
Ein Zapfen mit kegeliger Spitze, der entlang der Achse auf den Bändern steht, wird dort ebenfalls angefügt: ein
`cylinder` `Pin<n>Neck` über `pin_<n>_neck`, wo er einen Hals hat, und darauf ein `cone` `Pin<n>`, gesteuert von
`pin_<n>_d`, `_tip_d` (entfällt bei einer Spitze), `_len` und der Lage des Fußes, `_x`/`_y`/`_z`; entlang
der Achse ist sie das Ende des Bands, auf dem der Zapfen steht, sodass er ihm folgt. Eine gerundete Nase
ist ein `fillet` nach dem `move`, wie jede andere Verrundung.

Die beiden Hälften eines Bogens von mehr als einem Halbkreis teilen sich den Mittelpunkt und ein `Diameter` an der
ersten: Zwei würden sich widersprechen, sobald eines geändert wird.

Ein Band, dessen Schnitt sich nach oben ändert (eine umlaufende Fase, ein Zapfen, eine Tasche oder ein
Fenster mit Entformschräge, ein breiter werdender Fuß; Roadmap 11.3), wird Schleife für Schleife
geschrieben: der Umriss als `Extrude<k>`, jede Insel als `Extrude<k>Island<j>`, jede Öffnung als eigener
Schnitt `Cutout<n>`. Eine Schleife, deren Seiten alle um denselben Betrag wandern, ist ihre Skizze am Anfang
des Bands, extrudiert mit `extent.taper`, einem Winkel, der positiv ist, wo das ferne Ende größer ist:
`extrude_<a><k>_taper`, `island_<k>_<j>_taper` oder `cutout_<n>_taper`. Wandern die Seiten verschieden weit, ist
sie ein `loft` durch zwei Skizzen, `{"type": "loft", "operation", "sections": [{"sketch": <id>,
"profiles": {"type": "all"}}, …]}`, die zweite mit dem Namen `…Top` und Maßen `<Schleife>_top_…`. Beide liegen
auf Ebenen, deren Ursprung den Parametern des Bands folgt (`"plane": {"type": "placed", "origin",
"x_dir", "y_dir"}`, die Koordinaten von `origin` sind Ausdrücke). Zwischen geraden Seiten, die parallel zu
sich selbst bleiben, sind die Wände eines Lofts Ebenen.

## Ausschnitte

Die Ausschnitte aus geraden Seiten sind eine Skizze, `CutoutsSketch`, aus geschlossenen Schleifen in
Weltkoordinaten (Seiten entlang X oder Y bleiben horizontal bzw. vertikal, jede Seite bemaßt mit einer
`Length`-Bedingung, getrieben von `cutout_<n>_<i>_len`, die längste schräge Seite jedes Polygons mit einer
`Angle` von der X-Achse der Skizze, getrieben von `cutout_<n>_<i>_angle`), und ein Schnitt durch alles in
beide Richtungen davon, `Cutouts`. Er kommt nach der Verrundung der Kontur, wie die Bohrungen: Ein Ausschnitt
darf in dem Material liegen, das die Verrundung einer Innenecke hinzufügt (ein L mit 5 mm Verrundungen und
ein Dreieck in seiner Innenverrundung baut auf 6.169.124 mm³ neu, wie gerechnet). In die eigene Skizze der
Kontur gezeichnet, würde ein solcher Ausschnitt von der Verrundung wieder gefüllt. (Wären die Öffnungen dort
gezeichnet, müsste die Extrusion das Profil der Kontur nennen, so wie SolidCraft es speichert:
`"profiles": {"type": "curves", "loops": [["l1", "l2", "l3", "l4"]]}`; mit `{"type": "all"}` füllt sie jede
Region.) `cutouts.stl` (exportiert von SolidCraft: eine 70 x 40 x 6 Platte mit einem ausgeschnittenen
16 x 20 Rechteck und einem Sechseck 7 mm zu dessen Ecken, und einer Ø5-Bohrung) importiert auf 13.998.378 mm³,
0.022 mm³ über dem, was SolidCraft gemessen hat, da die Ecken des Sechsecks auf 0.01 mm verrundet sind; mit
`extrude_len = 9` und `hole_1_d = 6` baut es fehlerfrei auf den für diese verrundeten Ecken gerechneten Wert
neu. Ein Rechteck mit Ausschnitten wird als Kontur geschrieben, wie mesh2cad es tut (`extrude_len`,
`extrude_0`), nicht als `base_*`-Platte.

Sobald ein Ausschnitt eine Bogen-Seite oder verrundete Ecken hat, bekommt jeder Ausschnitt seine eigene Skizze `Cutout<n>Sketch` und
einen Schnitt `Cutout<n>` durch alles in beide Richtungen, statt der gemeinsamen `CutoutsSketch`: Die
Bogen-Seite ist eine `arc`-Kurve, deren `Diameter`-Bedingung vom Modell-Parameter hinter
`cutout_<n>_arc_<i>_d` getrieben wird, ihr Mittelpunkt ein freier Skizzenpunkt, den der Löser im Abstand des
treibenden Durchmessers von den beiden Ecken der Seite hält (wie die Bogen-Seiten einer Kontur, siehe die
polygonale Kontur unten), die treibenden geraden Seiten mit `cutout_<n>_<i>_len` bemaßt wie zuvor, und eine
gerade Seite, die tangential an eine Bogen-Seite stößt, mit einer `tangent`-Bedingung gehalten. Wie in einer
Kontur ist die einer Bogen-Seite gegenüberliegende Seite, die tangential an beide Nachbarn stößt, abgeleitet,
ihre Länge ist der Durchmesser des Bogens. Ein D-förmiger Ausschnitt (zwei Ecken und der Bogen dazwischen) ist
bloß ein solcher mit Bogen-Seiten. Ein Ausschnitt, dessen Ecken alle verrundet sind, wird scharf gezeichnet und
dann an seinen vertikalen Kanten verrundet: `Cutout<n>Fillet<g>` nach dem Schnitt `Cutout<n>`, eine pro
Radiusgruppe, mit `F<cut>:side:l<i>|F<cut>:side:l<i+1>` pro Ecke, Radius `cutout_<n>_fillet_r` (oder
`cutout_<n>_fillet_r_<g>` pro Gruppe). Eine konkave Bogen-Seite ist eine `arc`-Kurve, die von der
fernen Ecke der Seite zurück zu ihrer nahen läuft (die `arc`s der Skizze laufen gegen den
Uhrzeigersinn, also ist diese Sequenz die Kerbe); ein Ausschnitt, der eine ganze Ellipse ist, wird als eine
`ellipse`-Kurve gezeichnet (siehe Ellipsen-Skizzen unten), bemaßt mit `cutout_<n>_ellipse_a`/`_b`/`_angle`;
eine Kurve, die kein Kreisbogen und keine ganze Ellipse ist, bleibt ein Netz.

## Zapfen

Ein Zapfen ist ein `cylinder`, der mit der Platte verbunden ist, stehend auf dem Ausdruck der Oberseite
(`base_z0 + base_t`, oder `extrude_0 + extrude_len` bei einer Kontur), nach den Bohrungen und Langlöchern.
`bosses.stl` (exportiert von SolidCraft: eine 70 x 40 x 6 Platte mit einem Ø10 x 5 und einem Ø8 x 3 Zapfen und
einer Ø5-Bohrung) importiert auf 17.225.686 mm³, das Volumen, das SolidCraft für das exportierte Teil gemessen
hat. Mit `boss_1_d = 12`, `boss_1_h = 8`, `boss_2_x = 40`, `boss_2_h = 4`, `base_t = 9` und `base_z0 = 2` baut es
fehlerfrei auf 26.129.126 mm³ neu, wie gerechnet; erneut exportiert, wird das neu aufgebaute Teil mit diesen
Werten erkannt.

## Verrundete Zapfenfüße

Ein Zapfen, dessen Fuß verrundet ist, ist derselbe `cylinder`, gefolgt von einer `fillet` der Kante zwischen der
Oberseite der Platte und der Seite des Zylinders: `edge_names: ["F<extrude>:top|F<cylinder>:side"]` (SolidCraft
nennt diese Kante `F1:+z|F2:side` bei einem Box-Primitiv), Radius `boss_<n>_fillet`. Im Netz verbreitert die
Verrundung die Standfläche des Zapfens in der Oberseite um ihren Radius; sie muss in Schritten von höchstens
50° ihres Viertelskreises gemeesht sein (in einem Schritt ist sie eine 45°-Fase, die genauso aussieht).
`boss-fillet.stl` (exportiert von SolidCraft 0.62: eine 70 x 40 x 6 Platte mit einem Ø10 x 8 Zapfen, dessen Fuß
mit 2 mm verrundet ist, einem Ø8 x 5 Zapfen und einer Ø4-Bohrung) importiert auf 17.633.625 mm³, das Volumen, das
SolidCraft für das exportierte Teil gemessen hat (die Verrundung addiert `2π (f² (r + f/2) − π f²/4 (r + f) +
f³/3)`); mit `boss_1_fillet = 3`, `boss_1_d = 12`, `boss_1_x = 22` und `base_t = 8` baut es fehlerfrei auf
23.536.520 mm³ neu, wie gerechnet, und erneut exportiert wird es mit diesen Werten erkannt.

## Verrundete Bohrungsränder

Eine Durchgangsbohrung, deren Rand verrundet ist, ist eine schlichte `hole`, gefolgt von einer `fillet` der Kante
zwischen der Fläche und ihrer Bohrung: `edge_names: ["F<extrude>:top|F<hole>:bore:side:0"]` auf der Oberseite,
`"F<extrude>:start|F<hole>:bore:side:0"` auf der Unterseite, Radius `hole_<n>_rim_r` bzw.
`hole_<n>_bot_rim_r`, wie mesh2cad sie nennt. Im Netz ist die Mündung um den Radius der Verrundung breiter als
die Bohrung und genauso tief, wie eine 90°-Kegelsenkung; sie ist eine Verrundung, wenn ihre Ecken zwischen Fläche
und Bohrung auf dem Viertelskreis liegen (eine Verrundung in einem Schritt bleibt die Kegelsenkung, als die sie
aussieht). `hole-rims.stl` (exportiert von SolidCraft 0.62: eine 70 x 40 x 8 Platte mit einer Ø8-Bohrung, deren
oberer Rand mit 1.5 mm verrundet ist, und einer Ø6-Bohrung, deren unterer Rand mit 1 mm verrundet ist)
importiert auf 21.754.183 mm³, das Volumen, das SolidCraft für das exportierte Teil gemessen hat; mit
`hole_1_rim_r = 2`, `hole_1_d = 9`, `hole_2_bot_rim_r = 1.5`, `hole_2_x = 52` und `base_t = 10` baut es
fehlerfrei auf 27.044.286 mm³ neu, wie gerechnet, und erneut exportiert wird es mit diesen Werten erkannt.

## Zapfen mit Formschräge und Fase

Ein Zapfen mit Formschräge ist ein `cone` (`base`, `axis`, `radius`, `top_radius`, `height`,
`operation: "join"`), dessen `top_radius` `boss_<n>_d / 2 - boss_<n>_h * tan(boss_<n>_draft_deg)` ist
(SolidCrafts Ausdrücke kennen `tan` eines Winkel-Parameters). Ein Zapfen mit gefaster Oberkante ist der
`cylinder`, gefolgt von einer `chamfer` (`edge_names: ["F<cylinder>:side|F<cylinder>:top"]`, `edges`, `distance`
und `distance2`, wenn beide verschieden sind). Die erste Distanz läuft entlang der am weitesten oben
liegenden Fläche, der Oberseite: `boss_<n>_chamfer_w` von der Seite hinein, `distance2` das `boss_<n>_chamfer_h`
an ihr hinab; eine 45°-Fase ist eine einzige `boss_<n>_chamfer`, wie mesh2cad sie schreibt. Im Netz ist die
Oberseite eines solchen Zapfens schmaler als seine Standfläche; seine Wand wird gegen das Profil jeder Art der
Reihe nach geprüft (eine Verrundung am Fuß, ein gerader Kegel, ein Zylinder und dann die Fase), jede Ecke und jede
Kantenmitte auf ihr rund um die Achse. `boss-draft-chamfer.stl` (exportiert von SolidCraft 0.62: eine
70 x 40 x 6 Platte mit einem Ø12 x 8 Zapfen mit 5° Formschräge, einem Ø10 x 6 Zapfen, dessen Oberkante mit
1 mm gefast ist, und einer Ø4-Bohrung) importiert auf 17.984.519 mm³, das Volumen, das SolidCraft für das
exportierte Teil gemessen hat; mit `boss_1_draft_deg = 8`, `boss_1_h = 7`, `boss_2_chamfer = 1.5`, `boss_2_d = 11`
und `base_t = 8` baut es fehlerfrei auf 23.503.294 mm³ neu, wie gerechnet, und erneut exportiert wird es mit
diesen Werten erkannt. Eine 1.5 x 0.5 Fase (`distance: 1.5 mm, distance2: 0.5 mm`) kommt als
`boss_1_chamfer_w = 1.5`, `boss_1_chamfer_h = 0.5` zurück und baut auf das Volumen neu, das SolidCraft gemessen
hat.

## Aufsätze und Taschen

Ein Aufsatz ist eine `box`, mit der Platte verbunden, ihre Ecke bei `[pad_<n>_x - pad_<n>_w / 2, pad_<n>_y -
pad_<n>_l / 2, base_z0 + base_t]`; eine rechteckige Tasche eine `box`, aus der Platte geschnitten, von
`base_z0 + base_t - pocket_<n>_depth` aufwärts bei einer Tasche in der Oberseite, oder von `base_z0` bei einer
in der Unterseite. Eine Tasche mit beliebiger anderer Kontur aus geraden Seiten ist stattdessen eine `sketch`
(die Mund-Kontur auf der Ursprungsebene, jede Seite eine `Length`-Bedingung, getrieben vom Modell-Parameter
hinter `pocket_<n>_<i>_len`, nach den rechteckigen Taschen nummeriert) und eine `extrude` cut von
`pocket_<n>_depth`, startend bei `base_z0 + base_t - pocket_<n>_depth` bei einer Oberseiten-Tasche oder bei
`base_z0` bei einer Unterseiten-Tasche. `pockets.stl` (exportiert von SolidCraft: eine 70 x 40 x 6 Platte mit
einem 16 x 12 x 4 Aufsatz, einer 20 x 14 x 3 Tasche in der Oberseite, einer 12 x 8 x 2 in der Unterseite und
einer Ø4-Bohrung) importiert auf 16.460.602 mm³, das Volumen, das SolidCraft für das exportierte Teil gemessen
hat. Mit `pad_1_w = 20`, `pad_1_h = 6`, `pocket_1_depth = 4`, `pocket_1_l = 10`, `pocket_2_x = 45`,
`pocket_2_depth = 1`, `base_t = 8` und `base_z0 = 3` baut es fehlerfrei auf 22.843.469 mm³ neu, wie gerechnet;
erneut exportiert, wird es mit diesen Größen erkannt.

## Langloch-Skizzen

Ein Langloch wird gezeichnet, wie SolidCrafts Mittelpunkt-Langloch-Werkzeug es zeichnet: Linien `l1` und `l2`,
Bögen `a1` und `a2` (`{"type": "arc", "c", "a", "b"}`, gegen den Uhrzeigersinn von `a` nach `b` um den
Mittelpunkt `c`, dessen Punkte `a1.center` und `a2.center` heißen), und die Konstruktionslinie `l3` zwischen den
Bogen-Mittelpunkten, mit ihrem Mittelpunkt `p5`. Ihre Bedingungen:

- vier `tangent` (`a`, `b`: Kurven-Indizes), `equal` (die zwei Bögen), `midpoint` (`p`, `l`)
- `length` von `l1` und `diameter` (`c`) von `a1`, jede mit einem Modell-Parameter
- `coincident` (`p`, `q`) des Mittelpunkts mit `p6`, einem Punkt, der von den Positions-Parametern gesetzt wird:
  `{"id": "p6", "pos": [x, y], "fixed": true, "exprs": {"x": "slot_1_x", "y": "slot_1_y"}}`. Eine
  `distance_x`-/`distance_y`-Bemaßung vom Ursprung ginge nicht: Diese sind vorzeichenlos (die Seite ist die, auf
  der der Punkt gezeichnet ist, ein negativer `value` schlägt die Skizze mit „invalid value: dimension value -75"
  fehl), daher könnte ein Langloch nicht über den Ursprung hinweg verschoben werden.
- `angle` (`a`, `b`: Kurven-Indizes, `value` in Radiant, sein Modell-Parameter in Grad) zwischen `l3` und der
  X-Achse der Skizze. Die Achse wird als `l4` eingebunden: zwei feste Punkte und eine Konstruktionslinie mit
  `"link": "j1"`, und `links: [{"id": "j1", "kind": "project", "source": {"type": "sketch_axis", "name": "x"}}]`
  auf der Skizze. Winkel von 0 und 90 Grad funktionieren.

Die `counters` der Skizze enthalten dann `"a": 2` und `"j": 1`.

## Ellipsen-Skizzen

Eine elliptische Kontur (oder ein elliptischer Ausschnitt) wird gezeichnet, wie SolidCrafts Ellipsen-Werkzeug
es zeichnet: die Ellipsen-Kurve `e1` (`{"type": "ellipse", "c", "m", "r"}`, um den Mittelpunkt `c` durch den
Endpunkt der Hauptachse `m` mit Nebenradius `r`), die Konstruktionslinie `l1` vom Mittelpunkt zum Hauptachsen-Ende
und die X-Achse der Skizze als Konstruktionslinie `l2` eingebunden (wie `l4` eines Langlochs). Ihre Bedingungen:

- `length` (`l`) von `l1`, getrieben vom Modell-Parameter hinter `ellipse_a` (bzw. `cutout_<n>_ellipse_a`) — die große Halbachse
- `radius` (`c`) von `e1`, getrieben vom Modell-Parameter hinter `ellipse_b` (bzw. `cutout_<n>_ellipse_b`) — die kleine Halbachse
- `angle` (`a`, `b`: Kurven-Indizes, `value` in Radiant, sein Modell-Parameter in Grad) zwischen `l2` und `l1`, getrieben von `ellipse_angle` (bzw. `cutout_<n>_ellipse_angle`)

Die `counters` der Skizze enthalten dann `"e": 1` und `"j": 1`.

`slots.stl` (exportiert von SolidCraft: eine 80 x 50 x 8 Platte mit einem 20 x 6 Langloch entlang X, einem
15 x 8 entlang Y, einem 16 x 5 bei 30 Grad und einer Ø5-Bohrung) importiert auf 28.497.522 mm³, das Volumen,
das SolidCraft für das exportierte Teil gemessen hat. Alle Langloch-Größen ändern, zwei davon verschieben, eines
auf 45 Grad drehen und `base_t = 10` setzen, baut fehlerfrei auf 34.129.978 mm³ neu, wie gerechnet; die
Langlöcher auf 20, 0 und 90 Grad zu drehen hielt das Volumen. Dasselbe Teil an negative Koordinaten verschoben,
und so verschoben, dass die Mitte eines Langlochs auf dem Ursprung liegt, baute ebenfalls neu, und ein Langloch,
von X = 0 nach X = -5 verschoben, war beim erneuten Export und Einlesen des neu aufgebauten Teils da.

Felder, die SolidCraft selbst ableitet und die weggelassen werden können: `param_names`, `face_names`,
`edge_refs`.

## Auf einen scharfen Kern zurückgeschriebene Übergänge

Ein Teil, das kein Erkenner so nimmt, wie es ist, kann ohne seine Übergänge gelesen werden
(Roadmap 11.4): die Rundungen zwischen Ebenen und die Rundungen und Fasen um Bohrungen und
Zapfen werden auf die scharfen Kanten und Kreise abgebildet, die sie ersetzen, der scharfe Kern
wird wie jedes Teil erkannt, und sein Design endet mit den zurückgeschriebenen Übergängen.
Ebenso Rundungen und Fasen entlang jeder anderen Kante einer Fläche quer zu einer Achse — einer
Kontur mit gerundeten Ecken, der Mündung einer Tasche oder eines Fensters, eines Taschenbodens —,
deren gerade und runde Seiten im Netz ein Band sind (`revmesh_core::rim_core`). Das Band
darf in beliebigem Winkel an einer Wand enden, wie an der Kante einer Stufe, die in einen höheren Block läuft.
Geht die scharfe Kante dort ohne Ecke weiter, steht am Fillet oder an der Fase `"tangent_chain": false`, sonst
würde SolidCraft der Kante folgen; eine Behandlung, die mitten auf einer Kante aufhört, wird nicht gelesen.
In einem Teil aus Schichten werden die Rundungen und Fasen an den Kanten eines Schichtendes danach gelesen, wie weit
jede Facette von ihnen entfernt liegt (`revmesh_core::stack::layers`); Nuten, Kerben und runde Ausschnitte dürfen sie
also zerteilt haben. Geschrieben werden sie genauso. Die Übergänge
kommen in umgekehrter Reihenfolge zurück: zuerst die senkrechten Ecken, dann die Kanten, die um
sie laufen, jede Seite einer Kante über einen eigenen Punkt gewählt.
Rundungen eines Radius (auf 0,01 mm), entlang gerader Kanten oder um Kreise, teilen sich ein
`fillet` (`Blend1` mit `blend_r` oder `Blend<g>` mit `blend_r_<g>`); Fasen einer Größe teilen
sich ein `chamfer` (`BlendChamfer1` mit `blend_chamfer` oder `BlendChamfer<g>` mit
`blend_chamfer_<g>`, und `blend_chamfer_<g>_2` als `distance2`, wenn die beiden Abstände
verschieden sind — nur entlang Z, der erste entlang der am meisten nach oben zeigenden Fläche).
Die Writer des Kerns benennen keine Übergangskanten, daher wird jede Kante über einen Punkt
gewählt: die Mitte einer geraden Kante, einen Punkt auf einem Kreis. Im Plugin benennt der Importer diese Punkte
über `model.edges` des Hosts, Stufe für Stufe: zuerst für den Lauf von Verrundungen und Fasen ab der ersten
unbenannten, dann mit den gefundenen Namen erneut ab der nächsten noch unbenannten, höchstens viermal. So bekommt
auch eine Fase Namen, die über Kanten einer früheren Verrundung läuft. Träfe ein Name auch ein Stück einer Kante, das
nicht gewählt ist, bleibt es bei den Punkten;
das schließt die Taschenrand-Behandlungen eines kombinierten Teils (`ChamferTopPockets`,
`FilletStartPockets`, im eigenen Rahmen des Teils vor dem `move` gewählt) ein. Kann SolidCraft ein
Design mit mehreren Kanten in einer Verrundung oder Fase nicht bauen, versucht der Importer dasselbe Design mit einem
Feature je Kante, alle mit demselben Maßparameter (`Design::part_blends`): Übergänge eines Features, die sich auf einer
schmalen Fläche treffen, lehnt SolidCraft zusammen ab, nacheinander baut es sie. Gleiche Fasen, die sich in Ecken
treffen, sind von Anfang an ein `chamfer` (`EdgeChamfer`, `edge_chamfer`, `revmesh_core::bevel_core`), mit `"corner": "chamfer"`, wo eine
kleine Facette die Ecken schließt, und ohne, wo sich die Fasen in einer Spitze treffen; er wird nie zerlegt, weil
einzelne Fasen nacheinander andere Ecken ergeben (`bevel-corners.stl` und `bevel-fork.stl`, gebaut aus den
`-source.json`-Dateien gleichen Namens in `crates/revmesh-core/tests/data`). Ein Design, das SolidCraft auch so nicht bauen kann oder anders baut als das Teil (seine Flächen und Kanten werden gegen das Netz gehalten,
`solid::check_design`), überlässt das Teil dem nächsten
[Leser](https://github.com/stritti/revmesh/blob/main/crates/revmesh-core/src/recognize/order.rs), insgesamt bis zu zehn
Designs; `second-reader.stl` (Teil `crossed-008` aus `scripts/blind-parts.py --seed 80931`) ist ein solches Teil. Eine Fase an einem konkaven
Kreis (eine Verjüngung unter dem Boden einer Sacklochbohrung, ein Zapfenfuß) fügt Material
hinzu, wie dort ein Fillet. `ring-blends.stl` (von SolidCraft 0.65.0 aus
`crates/revmesh-core/tests/data/ring-blends-source.json` mit `--chord 0.02` gebaut: eine
60 x 40 x 6-Basis und eine 6 x 40 x 30-Wand, eine Ø8-Bohrung mit 1,5 mm gerundetem oberem Rand,
eine 1 mm gefaste Ø6-Bohrung, eine Ø5-Bohrung durch die Wand, an beiden Enden 1 mm gerundet)
importiert auf das Volumen, das SolidCraft für das exportierte Teil gemessen hat; mit
`blend_r_1 = 0.5`, `blend_r_2 = 2` und `blend_chamfer = 1.5` baut es fehlerfrei nach.
`pinched-notches.stl` (ein 34 x 21 x 13-Block, zwei obere und zwei untere Kanten 0,75 mm gerundet,
alle senkrechten Kanten scharf) und `boss-rounds.stl` (eine 30 x 20 x 4-Platte mit 1 mm gerundeten
Oberkanten und einem Ø10 x 6-Zapfen mit 1 mm gerundeter Oberkante) und `pocket-rims.stl` (ein
40 x 40 x 10-Block mit einer 24 x 24 x 6-Tasche von oben um eine 8 x 8-Insel, Taschenrand und
Oberkanten der Insel 1 mm gefast, geschrieben von revmeshs eigenem Design-Writer) baut SolidCraft
0.80.0 aus `crates/revmesh-core/tests/data/{pinched-notches,boss-rounds,pocket-rims}-source.json` mit
`solidcraft-cli run --in <Quelle> --out <stl>` (Standardqualität). `lathe-holes.stl` (ein Ø30 x 3-Flansch,
eine Ø16-Nabe, 9 hoch, mit Ø9-Bohrung und 0,8 mm Fase, vier Ø3,4-Bohrungen auf einem 23-mm-Lochkreis
und eine Ø3-Querbohrung unter 45° durch die Nabe) baut SolidCraft 0.80.0 ebenso aus
`crates/revmesh-core/tests/data/lathe-holes-source.json`. `round-slots.stl` (ein 50 x 30 x 14-Block mit einem
blinden R5-Rundschlitz entlang X von x = 8 bis 34, der unten austritt, und einer blinden R4-Rille
entlang Y von y = 6 bis 24, die oben austritt: Abtragsvolumen mit gekrümmter Decke oder gekrümmtem
Boden, Roadmap 11.3) baut SolidCraft 0.80.0 ebenso aus
`crates/revmesh-core/tests/data/round-slots-source.json`. `dimples.stl` (ein 40 x 30 x 12-Block mit einer R4-Mulde,
2 tief, in der Oberseite, einer R3-Mulde, 1,5 tief, im Boden einer 16 x 18 x 4-Tasche und einem
R3-Kugelschnitt mittig auf einer senkrechten Kante: Kugelschnitte, Roadmap 11.3) baut SolidCraft
0.80.0 ebenso aus `crates/revmesh-core/tests/data/dimples-source.json`. `rack.stl` (eine Basis mit vier
Zähnen entlang X, einer mit rundem Ende und zwei mit einem Aufsatz, die Wände mit Eckenreihen bis
3 µm daneben vernetzt: Schichten, Roadmap 11.3) ist das Teil `layers-036` aus
`scripts/blind-parts.py --seed 5150 --families layers`, gebaut von SolidCraft 0.80.0. `sided.stl`
(Schichten entlang Y mit Schrägen als Streben, einer Bohrung quer dazu und einem Sackloch mit
Bohrerspitze: Schichten mit seitlichen Schnitten, Roadmap 11.3) ist das Teil `sided-017` aus
`scripts/blind-parts.py --seed 60618 --families sided --count 26`, gebaut von SolidCraft 0.80.0.
`tapered.stl` (eine Platte mit einem Fenster mit Entformschräge und einer Sechskanttasche, deren Wände um
45° geneigt sind: Schichten mit schrägen Wänden, Roadmap 11.3) ist das Teil `tapered-005` aus
`scripts/blind-parts.py --seed 1202 --families tapered --count 10`, ebenso gebaut. `ledge.stl` (eine Platte mit
Fasen an zwei Kanten, von denen eine an einem schrägen Block endet: Roadmap 11.4) ist das Teil `ledge-005` aus
`scripts/blind-parts.py --seed 1303 --families ledge --count 10`, ebenso gebaut. `pinned.stl` (Schichten entlang X mit
einem Zapfen, dessen kegelige Spitze eine gerundete Nase hat: Roadmap 11.3) ist das Teil `pinned-038` aus
`scripts/blind-parts.py --seed 61204 --families pinned --count 40`, ebenso gebaut. `crossed.stl` (eine ringsum gefaste
Scheibe, danach von zwei Nuten und einer Kerbe geschnitten: Roadmap 11.4) ist das Teil `crossed-003` aus
`scripts/blind-parts.py --seed 41 --families crossed --count 24`, ebenso gebaut.
`notched-chamfer.stl` (ein gestuftes L, dessen gefaste Oberkante eine Kerbe unterbricht) stammt aus den Tests des Kerns: Die
Fase wird mit je einem Punkt für jedes Stück geschrieben, das die Kerbe von der Kante übrig lässt.

## Kantennamen: nötig für robuste Verrundungen

Eine Verrundung, die nur Pick-Punkte (`edges`) hat, findet ihre Kanten nach einem Neuaufbau per Nähe wieder. In
einem Test ließ das Ändern von `base_x` von 70 auf 100 zwei von vier Ecken-Verrundungen auf die falschen Kanten
springen („2 edge reference(s) re-found on the nearest edge“). Mit `edge_names` baute dieselbe Änderung ohne
Warnungen neu. revmesh schreibt sie daher immer:

```text
F<extrude id>:side:<line id>|F<extrude id>:side:<line id>
```

`F2:side:l1` ist die Seitenfläche, die Extrusion 2 aus der Skizzen-Linie `l1` gemacht hat; eine Kante ist das
Paar der Flächen, die sie verbindet. Die Kappen der Extrusion sind `F2:top` (am fernen Ende einer positiven
Extrusion) und `F2:start` (auf der Skizzen-Ebene), daher nennt eine rundum verrundete Box
`F2:side:l<i>|F2:top` und `F2:side:l<i>|F2:start` ebenfalls. Weitere Namen aus gespeicherten Konstruktionen:
`F2:top`, `F3:bore:side:0` (die Bohrung einer Hole), `F4:blend(F2:side:l1|F2:top)` (eine Verrundungsfläche).

## Verifiziert

`crates/revmesh-core/tests/data/plate-with-hole.json` (geschrieben von `PlateSpec::to_design`) öffnete in
SolidCraft 0.80.0 fehlerfrei: Volumen 16.452.05 mm³, von Hand gerechnet (70 × 40 × 6 abzüglich einer 8 mm
Bohrung abzüglich vier 3 mm Ecken-Verrundungen). `base_x = 100`, `hole_1_x = 50` und `hole_1_d = 12` bauen
auf 23.275.06 mm³ neu, ebenfalls wie gerechnet, ohne Warnungen.

Eine polygonale Kontur (`ProfileSpec::to_design`: horizontale und vertikale Bedingungen auf den achsparallelen
Seiten plus eine `Length`-Bedingung pro treibender Seite, getrieben vom Modell-Parameter hinter
`outline_<i>_len`, eine `Angle`-Bedingung an der längsten schrägen Seite, getrieben von `outline_<i>_angle` —
die Länge der Winkelseite ist abgeleitet, und wenn die übrigen Seiten in ihren Orientierungen die Richtung
bereits festlegen, wie die Katheten eines rechtwinkligen Dreiecks, horizontal und vertikal gehalten, es für die
Diagonale tun, ist auch die Länge der längsten achsparallelen Seite abgeleitet (siehe
`dimensioned_sides_for_angle` in `crates/revmesh-core/src/design/sketch.rs`), eine Verrundung auf jeder Ecke
namens `F2:side:l<i>|F2:side:l<i+1>`) funktioniert genauso, Innenecken eingeschlossen. Eine Kontur mit Bogen-Seiten
(`polygon_sketch_arcs`) zeichnet jede Bogen-Seite als `arc`-Kurve, deren `Diameter`-Bedingung vom Modell-Parameter
hinter `arc_<i>_d` getrieben wird; der Mittelpunkt des Bogens ist ein freier Skizzenpunkt (wie die
Langloch-Bogen-Mittelpunkte), den der Löser im Abstand des treibenden Durchmessers von den beiden Ecken der Seite
hält, sodass das Ändern eines `arc_<i>_d` die Skizze lösbar lässt. Eine gerade Seite, die an einer sanft knickenden
Ecke an eine Bogen-Seite stößt, wird tangential zu ihr gehalten, wie die Seiten eines Langlochs, und zwei
Bogen-Seiten, die durch solche tangentialen geraden Seiten verbunden sind (die Enden eines Stadions), teilen über
eine `equal`-Bedingung einen Radius, nur die erste treibt ihren `Diameter`. Die geraden Seiten behalten ihre
`Length`-Bedingungen — außer der einer Bogen-Seite gegenüberliegenden Seite, die tangential an beide Nachbarn in
einem vierseitigen Ring stößt (eine halbrunde Seite an einem Rechteck): Die Tangenten machen ihre Länge zum
Durchmesser des Bogens, daher ist sie abgeleitet. Eine konkave Bogen-Seite (eine Kerbe) läuft im Uhrzeigersinn
von ihrer Ecke zur nächsten, und ihre `arc`-Kurve wird mit vertauschten Endpunkten ausgegeben, sodass der gegen
den Uhrzeigersinn laufende Bogen von `a` nach `b` die Kerbe ist. Das L-Winkelstück aus `plugin/revmesh/tests/l-bracket.stl`
importiert in `solidcraft-cli 0.80.0` auf 6.118.29 mm³, wie gerechnet; `outline_fillet_r = 4`, `hole_1_d = 8`,
`hole_2_x = 50` und `base_z = 8` bauen jede Feature fehlerfrei auf 9.461.81 mm³ neu, ebenfalls wie gerechnet.
Eine elliptische Kontur ist eine `ellipse`-Kurve wie in Ellipsen-Skizzen, ohne Seiten zu bemaßen: `ellipse_a`,
`ellipse_b` und `ellipse_angle` sind die gesamten Parameter der Kontur. `plugin/revmesh/tests/ellipse.stl`
(Halbachsen 40 x 25 mm um 20° gedreht, 6 mm dick) importiert in `solidcraft-cli 0.80.0` auf 18.849.556 mm³, und
`ellipse_a = 50`, `ellipse_b = 30` und `ellipse_angle = 45` bauten jede Feature fehlerfrei neu.

Da revmesh ein Teil dort lässt, wo es in der Datei ist, bleiben Skizze und Extrusion am Ursprung und ein
`move`-Feature direkt nach der Extrusion bringt den Body dorthin: bei einer rechteckigen Platte um
`[base_cx - base_x / 2, base_cy - base_y / 2, base_z0]`, bei einer Kontur um
`[base_cx - base_x / 2, base_cy - base_y / 2, extrude_0]` (die Grundfläche des Bounding Box quer zur
Profilebene, Roadmap 8.1), ebenso bei einem Stapel, und bei einem kombinierten Teil entlang jeder
Achse um die `extrude_<a>_0` ihrer Kontur oder die `base_c<a> - base_<a> / 2` der Box. Bohrungen und
Verrundungs-Picks sind in Weltkoordinaten, an diesen Grundparametern verankert (Roadmap 8.1): eine
mittige Bohrung ist die Mitte der Basis, alles andere ihr Abstand zur näheren Kante. In `solidcraft-cli 0.80.0` baut `plate-holes.stl` mit
`base_cx = 50`, `base_x = 90`, `base_z0 = 5`, `fillet_r = 5` und `hole_2_x = 70` fehlerfrei und ohne Warnungen auf
20.978.79 mm³ neu, und das L-Winkelstück (in der Datei bei (20, 10)) mit `extrude_0 = 4`, `extrude_len = 8` und
`outline_fillet_r = 4` auf 9.706.85 mm³, beides wie gerechnet.

Ein Bohrungsmuster ist ein `hole`-Feature an der ersten Bohrung und ein `pattern`-Feature darauf. Die Richtung
eines Reihen-Musters ist ein Zahlenvektor, kein Ausdruck, daher wird eine Reihe in einem Winkel, der nicht entlang
X oder Y verläuft, als einzelne `hole`-Features geschrieben. Die erste
Bohrung eines Lochkreises liegt bei `[cx + r * cos(angle), cy + r * sin(angle), top]` als Ausdrücke und der
Ursprung ihres Musters bei `[cx, cy, 0]`. `plate-patterns.stl` (ein 2 x 2 Gitter, eine Reihe aus drei, ein
Lochkreis aus sechs um eine einzelne Bohrung) importiert in `solidcraft-cli 0.80.0` auf 55.995.49 mm³, wie
gerechnet; mit `hole_grid_1_nx = 3`, `hole_grid_1_pitch_x = 50`, `hole_row_1_n = 4`, `hole_circle_1_n = 8`,
`hole_circle_1_r = 18` und `hole_circle_1_angle = 0` baut es fehlerfrei und ohne Warnungen auf 55.566.66 mm³ mit
fünf weiteren Bohrungen neu, ebenfalls wie gerechnet.

`stepped-holes.stl` (exportiert von SolidCraft: eine 60 x 40 x 8 Platte mit einer Ø5.5 / Ø10 x 3 Senkung und
einer Ø6 / Ø12 90° Kegelsenkung oben und einer Ø4 / Ø8 x 2.5 Senkung unten) importiert auf 18.311.518 mm³, das
Volumen, das SolidCraft für das exportierte Teil gemessen hat. Mit `hole_1_cbore_d = 12`, `hole_1_cbore_depth = 4`,
`hole_2_cbore_depth = 3.5`, `hole_3_csk_d = 14`, `hole_3_csk_angle = 82` und `base_t = 10` baut es fehlerfrei und
ohne Warnungen auf 22.614.14 mm³ neu, wie gerechnet.

`blind-holes.stl` (exportiert von SolidCraft: eine 60 x 40 x 8 Platte mit Ø6 x 4 und Ø3 x 6 Sacklochbohrungen
von oben, einer Ø8 x 2.5 von unten und einer Ø5 Durchgangsbohrung) importiert auf 18.761.748 mm³, das Volumen,
das SolidCraft für das exportierte Teil gemessen hat. Die `depth` einer Sacklochbohrung reicht bis zu ihrem
flachem Boden. Mit `hole_1_d = 7`, `hole_1_depth = 6`, `hole_3_x = 40`, `hole_3_depth = 4`, `hole_4_depth = 2` und
`base_t = 10` baut es fehlerfrei auf 23.357.544 mm³ neu, wie gerechnet.

In einer polygonalen Kontur kommt die Verrundung vor die Bohrungen: Die Verrundung einer Innenecke fügt Material
hinzu, und eine davor gebohrte Bohrung würde Leere bohren. `l-inside-hole.stl` (5 mm Ecken, eine 0.4 mm Bohrung
bei (16, 16) in diesem Material) baut in `solidcraft-cli 0.80.0` auf 6.267.07 mm³ neu, wie gerechnet, mit
7 zylindrischen Flächen (sechs Verrundungen und die Bohrung) und ohne Feature-Fehler. Die Historie des Rechtecks
behält ihre verifizierte Reihenfolge (Bohrungen, dann Verrundung): Seine Ecken sind alles Außenecken, die nur
Material wegnehmen.

`solidcraft-cli eval design.sc` vermisst eine Konstruktionsdatei direkt (Bodies, Volumen, Flächentypen und der
Fehler jedes Timeline-Features), und `eval script.json --in design.sc` vermisst sie nach einem Skript wie
`{"commands": [{"command": "parameters.change", "params": {"changes": {...}}}]}`.
