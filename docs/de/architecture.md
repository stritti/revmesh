# Architektur

## Die Bedingung, die alles prägt

SolidCraft führt Plugins als WebAssembly-Komponenten aus, gebaut für `wasm32-unknown-unknown`: kein
WASI, keine Threads, kein Netzwerk, keine Subprozesse, keine System-Zufälligkeit. mesh2cad selbst
(Python mit numpy, scipy, trimesh und OpenCascade) kann dort nicht laufen, daher portiert revmesh seine
Erkennung nach Rust.

Ebenso wenig erreicht ein Plugin die in der App konfigurierte KI: `craft:plugin@0.2.0` definiert kein
Modell-Interface, das ein Plugin importieren könnte, und ohne Netzwerk kann die Sandbox auch kein
Modell erreichen. `commands.run` führt nur die CAD-Kommandos der App aus, keinen KI-Aufruf.
KI-gestütztes Bearbeiten bleibt deshalb außerhalb des Plugins, als externer Agenten-Loop über
SolidCrafts MCP-Server (`solidcraft-cli mcp`).

Es portiert **nicht** mesh2cads OpenCascade-Teil, der erkannte Flächen zu einem Volumenkörper näht.
Der Importer schreibt stattdessen eine *Feature-Historie* (Skizze, Extrusion, Bohrungen, Verrundungen)
und lässt SolidCrafts eigenen Kernel den Volumenkörper bauen. Das ist sowohl weniger Code als auch das,
was das Ergebnis bearbeitbar macht.

## Aufbau

```text
crates/
  revmesh-core/     host-unabhängig: STL/OBJ/PLY → Mesh → Erkennung → Design + LossReport
    src/format.rs      das Format (an Name oder ersten Bytes) und der gepufferte MeshReader, gemeinsame Fehler
    src/stl.rs         binäres und ASCII-STL
    src/obj.rs         Wavefront OBJ
    src/ply.rs         PLY, ASCII und binary little-endian
    src/mesh.rs        Dreieckssuppe, Bounds, Volumen, Fläche
    src/recognize/     was die Erkennung findet (`Recognition`), die Extrusionsachse und die
                       Rotationen, die sie auf Z ausrichten (axis.rs), die Drehung eines schräg in
                       der Datei liegenden Teils (turned.rs), die Specs (spec.rs) und
                       PlateSpec/ProfileSpec → Design (to_design.rs)
    src/plate/         der Platten-Erkenner, eine Datei pro Concern: mod.rs (Einstieg, gemeinsame
                       Konstanten), geometry.rs (2D-Messungen), faces.rs und walls.rs (Flächen-
                       und Wand-Klassifikation), outline.rs (Kontur, verrundete Ecken), holes.rs
                       (runde Bohrungen, Langlöcher, polygonale Ausschnitte), bosses.rs, prism.rs
                       (Prismen-Prüfung, Flächenschleifen, Bohrungs-Paarung, der verrundete Rand
                       einer rundum verrundeten Box), prism/deviations.rs (Oberflächenabstände für den
                       Importbericht), tests/ (die Tests, eine Datei pro Concern)
    src/synth.rs       synthetische Netze bekannter Teile (Platten, Profile, rundum verrundete
                       Boxen), für Tests und STL-Fixtures
    src/design/        das SolidCraft-Dokumentenmodell (die Teilmenge, die revmesh schreibt):
                       mod.rs (Design, Features, DesignBuilder), sketch.rs (Skizzen und ihre
                       Konstruktoren)
    src/report.rs      der Verlustbericht, den SolidCraft nach einem Import zeigt
    src/import.rs      die ganze Pipeline und die Importoptionen
    tests/data/        Fixtures und Golden Designs
  revmesh-plugin/   die Komponente: craft:plugin@0.2.0, Welt importer-plugin
    wit/plugin.wit     Vendored WIT, Host und SHA-256 in baseline.json gepinnt
plugin/revmesh/     das Paket: plugin.json, icons/ (das SVG, das SolidCraft im Plugins-Menü zeigt), die gebaute .wasm, SolidCraft-Testfälle
xtask/                 Component-Wrapping, Packaging, Plugin-Tests
```

## Faustregeln

- **Alles Testbare liegt im Core.** Das Plugin-Crate kompiliert auf nativen Targets zu nichts; es liest
  nur die Quelle in 1-MiB-Chunks, ruft `revmesh_core::import` auf und schreibt die Konstruktion in
  1-MiB-Chunks.
- **Die Ausgabeseite steht vor den Erkenner fest.** `PlateSpec::to_design` schreibt bereits die Historie,
  die eine erkannte Platte wird, und ihre Golden-Datei wurde in SolidCraft geöffnet und neu aufgebaut. Die
  Aufgabe eines Erkennens ist nur, eine `PlateSpec` (und ihre Nachfolger) auszufüllen.
- **Verliere nie das Teil des Nutzers.** Was nicht treu rekonstruiert werden kann, wird standardmäßig als Mesh-Body importiert, mit einem
  Eintrag im Verlustbericht.
- **Strikte Ganzteilgenauigkeit.** Ein Erkenner misst das Netz so, wie ein CAD-Exporteur es geschrieben
  hat (Facetten-Ecken auf den wahren Flächen), innerhalb 1 µm oder 10⁻⁵ der Teilgröße, je nachdem, was
  größer ist, und das neu aufgebaute Teil muss dem Netz volumenmäßig innerhalb von 1 % entsprechen. Der Plug-Hybrid unterliegt demselben Ganzteil-Gate. Ein optionaler approximierter Kern darf
  Geometrie weglassen und ist kein verifiziertes Ganzteilergebnis. Für neue lokale Teilergebnisse
  siehe [Feature-Suche](/de/guide/feature-search).
- **Nimm die Exporteure, wie sie sind.** Exporteure unterscheiden sich darin, wie sie netzen: SolidCrafts
  eigener STL-Export mesht hohe Wände in Bändern (Ecken zwischen Ober- und Unterseite, Facetten, die an
  einer gekrümmten Wand leicht anlehnen), mesht Ober- und Unterseite getrennt und verteilt die Ecken von
  Bögen und Rändern ungleichmäßig. Daher wird eine Ecke zwischen den Flächen gegen die Wände selbst geprüft
  (sie muss auf dem Kreis einer Bohrung, einer Seite oder dem Bogen einer Ecke liegen), nicht gegen die
  Normale ihrer Facette, und Bögen und Bohrungen werden dort gelesen, wo ihre Ecken liegen, nicht anhand
  gleicher Facetten. `plugin/revmesh/tests/solidcraft-l-bracket.stl` ist ein solcher Export.
- **Deterministische Numerik.** Keine Threads und keine System-Zufälligkeit in der Sandbox: Algorithmen wie
  RANSAC nutzen einen festen Seed. Die Literatur hinter dem Erkennungsansatz — RANSAC-Formerkennung,
  Feature-Erkennung aus STL-Netzen, Extrusionszylinder-Zerlegung — ist unter
  [Forschung und Literatur](/de/guide/comparison#research-and-literature) gelistet.
- **Eine Pipeline, drei Achsen.** Wie mesh2cad, das ein Prisma entlang X, Y und Z probiert, probiert
  `recognize` jede Achse der Reihe nach: Das Netz wird per eigentlicher Rotation (damit Volumen und
  Windungen erhalten bleiben) in ein Frame gedreht, in dem die Achse +Z ist, die Z-Pipeline läuft
  unverändert, und das Ergebnis wird zurückgedreht. Z wird zuerst probiert, damit eine Box die
  `base_*`-Platte behält. Die Koordinaten des Profils in diesem Frame sind exakt die Skizzen-Koordinaten
  auf SolidCrafts passender Ursprungsebene (YZ: y, z; XZ: x, -z; XY: x, y), daher muss der Design-Schreiber
  nur die Ebene wählen und die Richtungen abbilden.

## Limits in SolidCraft

Die deklarierten `runtime.limits` in `plugin.json` (128 MiB, 2 Minuten, 10¹¹ Fuel) gelten für
Installationsprüfungen, Dialog-Hooks und Listener; ein nutzerinitiierter Import läuft dagegen mit
dem effektiven Budget des Hosts — 4 GiB Speicher unabhängig vom deklarierten `memory_mib`, ohne
Fuel- oder Deadline-Cap und ohne Byte-Gesamtlimit für Datei-Lesen und Konstruktions-Schreiben
(SolidCraft `docs/plugins.md` am gepinnten Tag, Abschnitt Importers; die 1 MiB pro Host-Call, die
64 MiB Komponente und die 256 MiB für gestagte Konstruktionen/Exporte bleiben harte Grenzen). Die
Einordnung ist in
[research/plugin-limits-relaxation.md](https://github.com/stritti/revmesh/blob/main/research/plugin-limits-relaxation.md)
analysiert.

Der Speicher entscheidet, wie groß eine Datei sein darf. Das Plugin hält daher nichts doppelt: Die Datei
wird chunkweise geparst, während sie gelesen wird (`stl::StlReader`), das Plugin übergibt das Netz mit
`import_mesh_owned` — ein Mesh-Body-Fallback verschiebt es in die Konstruktion, statt es zu klonen — und
die Konstruktion wird direkt in 1-MiB-Schreibvorgänge an SolidCraft serialisiert, mit Koordinaten in
einfacher Genauigkeit. Der Import akzeptiert Dateien bis 256 MiB (`MAX_BYTES`; Datei-Reads haben auf dem
Importpfad kein Host-Byte-Limit; 256 MiB binäres STL sind
≈ 5,4 M Dreiecke ≈ 387 MiB als Netz, was mit dem 1-MiB-Lesechunk und dem Schreibpuffer locker in die
effektiven 4 GiB passt; Textformate, die darüber hinaus aufblähen würden, scheitern sauber an der
Allokation, nicht als Trap). Die Erkennung läuft nur bis `MAX_RECOGNITION_TRIANGLES` (2 M Dreiecke —
binäres STL bis ≈ 100 MiB passt darunter; gemessen ≈ 250–270 Bytes pro Dreieck, die Grenze erreicht also etwa
520 MiB der effektiven 4 GiB); darüber, bis `MAX_SIMPLIFY_TRIANGLES` (4 M), werden zuerst koplanare
Facetten verlustfrei zusammengeführt
(`simplify.rs` — nur Ecken mit vollständig ebener Umgebung werden entfernt, Kanten-, Rando- und
Bogenecken bleiben, samt Schleifen, Volumen und Oberfläche) und das kleinere Netz wird erkannt, mit
`revmesh.simplified` im Bericht; ein noch größeres Netz bleibt unverändert (`revmesh.too_large`).
Ein Netz-Body, der über das Konstruktions-Budget serialisiert würde — möglich oberhalb
von `MAX_SIMPLIFY_TRIANGLES`, besonders nach einer Zoll-mm-Umrechnung, wenn keine Koordinate den
Roundtrip in einfacher Genauigkeit überlebt — wird vorab abgelehnt (`check_design_budget`,
`MAX_DESIGN_BYTES` = 1 GiB — revmeshs eigene Preflight-Policy, da der Importpfad-`design.write` kein
Host-Byte-Limit hat; die 256 MiB Host-Cap gilt für gestagte Konstruktionen und Exporte), damit das Schreiben nie mitten drin an der Größe scheitert.
Die Überlegung und die abgewogenen Optionen stehen in
[research/large-files.md](https://github.com/stritti/revmesh/blob/main/research/large-files.md).
Ein Netz-Body wird mit jeder Ecke einmal geschrieben und per Index geteilt
(`design::shared_vertices`, sortierte Eckennummern, 24 zusätzliche Bytes pro Dreieck beim
Schreiben): SolidCraft 0.62 liest eine Konstruktion eines älteren Formats über einen begrenzten
JSON-Baum und lehnte das ungeteilte Layout (eine Ecke pro Dreiecksecke) ab etwa 480.000 Dreiecken
ab („JSON expands past its memory budget“); geteilt ist die Konstruktion etwa ein Drittel so groß.
Gemessen mit SolidCraft 0.62 (`solidcraft-cli plugin test`, 128 MiB): ein Netz-Body mit 1,32
Millionen Dreiecken (63 MiB binäres STL) importiert in etwa 4,4 s. `large_mesh_bench`
([Entwicklung](development.md)) misst Zeit und Spitzen-Heap je Importstufe.

## Selbstprüfung in der Sandbox der App

Im auto-Modus wird die serialisierte Konstruktion in SolidCrafts privater Sandbox gestaget (Capability
`evaluate@0.2`) und dort neu aufgebaut (`document.inspect`), bevor sie in die Konstruktionsdatei
 geschrieben wird. Ein Befehlsfehler oder ein Timeline-Feature mit einem `error` in der
`document.inspect`-Antwort fällt auf den Mesh-Body zurück, mit dem Grund im Verlustbericht (Code
`revmesh.selfcheck`); ein Aufruf-Fehler (eine Konstruktion, die die App nicht öffnen kann, eine Antwort über
1 MiB) ist ein Fehler nur für diesen Aufruf, daher wird die Konstruktion ungeprüft geschrieben. Das Parsen
der Antwort und die Fallback-Richtlinie liegen in `revmesh_core::import` (`SelfCheck`, `apply_self_check`),
nativ getestet; das Plugin stagt und führt nur aus. Mesh-Modus-Importe werden nicht geprüft: Die
Konstruktion ist das Netz, und das doppelte Halten ihres JSON würde das Speicherbudget oben sprengen.

Ein Netz aus mehreren geschlossenen Körpern (höchstens 32, und 100.000 Dreiecke), das als Ganzes nicht
erkannt wird, wird zerlegt (`revmesh_core::bodies`): Jeder Körper durchläuft den Import für sich, und
die Konstruktionen werden zusammengefügt (`Design::append`), mit neuen Feature-IDs, Parameter- und
Körpernamen. Jedes Feature, das Material ändert, wirkt nur auf seinen eigenen Körper (`participants`),
sonst träfe ein Schnitt auch die Nachbarn. Sind alle Körper erkannt, gilt das Teil als erkannt;
übrige gehen mit den anderen in den folgenden Rückfall auf Volumenkörper, jeder gegen sein eigenes
Netz geprüft; sonst bleibt die Datei ein Netz.

Ein Netzkörper aus einem geschlossenen Stück mit höchstens 10.000 Dreiecken bekommt einen weiteren
Versuch (`revmesh_core::solid`): Die Konstruktion mit einem `mesh_convert` (`method: "reconstruct"`)
nach dem Netz wird gestaget, `document.inspect`, `inspect.measure`, `model.faces` und `model.edges`
laufen darauf, und der Volumenkörper wird nur geschrieben, wenn er ein geschlossener Körper ist, der
in Volumen, Oberfläche und Lage zum Netz passt. Anders als oben lehnt ein Aufruf-Fehler ihn ab: Er
wird nie ungeprüft geschrieben. Die App rechnet diese Zeit nicht auf die Frist des Plugins an, und
Abbrechen wirkt zwischen den Befehlen, nicht während der Umwandlung, daher die Dreiecksgrenze.

## Testebenen

1. `cargo test`: Unit-Tests des Core mit synthetischen Netzen und Golden Designs.
2. `cargo xtask plugin-test`: `solidcraft-cli plugin test` installiert die echte Komponente in einem
   Scratch-Ordner und importiert jede Datei in `plugin/revmesh/tests` über SolidCrafts `file.import`, dann
   werden Bodies, Features, der Verlustbericht und das gemessene Volumen geprüft.
3. `cargo xtask check`: importiert jede Fixture, baut die Konstruktion in SolidCraft neu auf
   (`solidcraft-cli eval`: ein Feature-Fehler schlägt die Prüfung fehl) und exportiert sie erneut
   (`solidcraft-cli run --out`), dann vergleicht sie das neu aufgebaute Netz mit der Quell-STL in
   `check.rs`: der Volumenfehler und die Oberflächenabweichung (Hausdorff der beiden Triangulierungen),
   gegated wie mesh2cad seine Skripte gate (Abweichung höchstens `max(4 * 0.1% der Diagonale, 0.1 mm)`,
   Volumenfehler höchstens 1%).
4. Von Hand: eine Golden-Konstruktion (`cargo run -p revmesh-core --example plate_design`) in SolidCraft
   öffnen, Parameter ändern und zusehen, wie sie neu aufgebaut wird.
5. `scripts/example-cli.sh` (CI-Job `example-cli`): installiert das `cargo xtask dist`-Zip in einem
   Scratch-Plugins-Verzeichnis und importiert eine Beispiel-STL über `file.import` der
   `solidcraft-cli` (Eintrag `revmesh.stl`), dann wird das Volumen der neu exportierten STL gegen die
   Quelle innerhalb von 1 % geprüft. Die Skripte liegen in
   [examples/cli/](https://github.com/stritti/revmesh/tree/main/examples/cli).

## Zielarchitektur (Roadmap 10, geplant)

Bestehende `Recognition`, Specs, Design-Builder und Berichte schrittweise weiterentwickeln, nicht komplett ersetzen. Reine Geometrie und Kandidatenplanung bleiben im Core; revmesh-plugin bildet einen begrenzten typisierten ModelPlan auf den angepinnten Host ab. Eine Geometry IR hält gefittete Flächen, belegende Netzregionen, begrenzte Ränder, Nachbarschaft und Unsicherheit statt SolidCraft-Feature-Namen. Feature-Graphen beschreiben plausible Konstruktionsabsicht, nicht die ursprüngliche Historie. Bei neuen Rekonstruktionspfaden tatsächlichen Host-Rebuild vor Commit prüfen; fehlende Evaluation ist ungeprüft und erlaubt kein destruktives Ersetzen. Position, Einheit, Abhängigkeiten und Originalnetz bei Fehler erhalten. Strikte CAD-Erkennung von expliziter Approximation trennen. Ressourcenbudgets und deterministischen Abbruch durchgängig berücksichtigen; große Netze nicht klonen. Siehe [Umsetzungsbacklog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md).

Roadmap 12 erweitert diese Architektur um einen stichprobenbasierten Restfehler-Score, adaptive
Querschnittsverfolgung und begrenzte Kandidatensuche. Der [Feature-Suchplan](/de/guide/feature-search)
definiert vorgeschlagene Ergebnisstufen, Genauigkeitsgates und Versuchsbudgets. Kein geschlossenes
Restmesh und keine neue Host-API werden vorausgesetzt.
