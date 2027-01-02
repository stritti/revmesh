# Entwicklung

## Was ein Import produziert

```sh
cargo run -q -p revmesh-core --example params -- part.stl                      # Parameter und Bericht
cargo run -q -p revmesh-core --example params -- part.stl --design part.json   # und die Konstruktion
```

`part.json` öffnet in SolidCraft (File › Open) und lässt sich headless mit `solidcraft-cli eval part.json`
vermessen; `solidcraft-cli eval script.json --in part.json` vermisst sie nach einem Skript aus
`parameters.change`-Befehlen, womit geprüft wird, dass ein neuer Feature-Typ beim Ändern seiner
Parameter neu aufgebaut wird. `solidcraft-cli run --in part.json --out rebuilt.stl` exportiert das neu
aufgebaute Teil.

`cargo xtask check` macht das für jede Fixture in `plugin/revmesh/tests` und vergleicht das neu aufgebaute
Teil mit dem Quell-Netz: `solidcraft-cli eval` für Feature-Fehler und Volumen, der Re-Export für die
Oberflächenabweichung (Hausdorff, `check.rs`), gegated wie mesh2cad seine Skripte gate. Jeder treibende
Parameter wird außerdem um 1 (mm/deg) erhöht und neu aufgebaut: Der Rebuild darf keinen Feature-Fehler
melden (in der eval-Antwort selbst geprüft, nicht nur über den Exit-Code) — eine abhängige Dimension,
die unter der Änderung bricht, fällt hier auf (Roadmap 10.2, RM-024); die Beziehungen selbst sind durch
die nativen Ausdrucks-Tests gepinnt
`docs/architecture.md`, Testebene 3).

## Texte und Übersetzungen

Jeder Text, den der Nutzer sieht (die Options-Titel und -Beschreibungen des Import-Dialogs in
`plugin.json`, die Fortschrittsmeldungen, der Verlustbericht und die STL-Fehlermeldungen), ist eine
Nachricht in den Katalogen `crates/revmesh-core/locales/<locale>.json`: flaches JSON von Nachrichten-ID
→ Text, mit `{name}`-Platzhaltern, gelesen über `revmesh_core::Locale` (`text`, `format`, `decimal`).
Englisch (`en`) ist die Standardeinstellung und der Fallback; Deutsch (`de`) ist die zweite Locale.

SolidCraft zeigt die Manifest-Texte eines Plugins so, wie das Paket sie hat, und teilt dem Plugin die
Sprache der App nicht mit, daher ist die Sprache pro Paket festgelegt: `cargo xtask dist` baut eine zip
pro Locale, lokalisiert `plugin.json` mit `revmesh_core::i18n::localize_manifest` (IDs
`manifest.description` und `manifest.<entry>.<option>.title|description`) und baut die Komponente mit
`REVMESH_LOCALE=<locale>`. `plugin/revmesh/plugin.json` bleibt die englische Quelle und muss zu `en.json`
passen (ein Test prüft das). Optionswerte wie `mm` und `inch` werden nie übersetzt, da das Plugin sie
parst.

Um einen Text hinzuzufügen, ergänze seine ID in `en.json` und jedem anderen Katalog; die Tests schlagen
fehl bei einer Nachricht, die in einer Locale fehlt oder deren Platzhalter von Englisch abweichen. Um
eine Locale hinzuzufügen, ergänze ihren Katalog und eine `Locale`-Variante. Auch die Gründe, die die
Erkenner fürs Behalten eines Netzes nennen (der Teil nach dem Doppelpunkt in „Es wurden keine
parametrischen Features erkannt: …"), sind Katalogtexte: Erkenner geben ein
`revmesh_core::reason::Reason` zurück (`Reason::new("reason.…")`, Platzhalter mit
`.with(name, wert)`), nie einen bloßen String, und ein Test schlägt bei einer ID fehl, die nicht in
`en.json` steht. Berichtszeilen entstehen mit `LossItem::new(LossKind::…, …)`, das jeden Code
`revmesh.<kind>` an seine Texte `report.<kind>.title`/`.message` bindet.

## Vergleich mit mesh2cad

mesh2cad ist eine der Referenzen unter
[Forschung und Literatur](/de/guide/comparison#research-and-literature); revmesh nutzt sie als
Vergleichsreferenz, daher wird jeder Erkenner mit mesh2cads Ausgabe auf
denselben STL-Dateien verglichen. Installiere mesh2cad mit CadQuery einmal, zum Beispiel in einer eigenen
virtuellen Umgebung:

```sh
uv venv ~/.venvs/mesh2cad && VIRTUAL_ENV=~/.venvs/mesh2cad uv pip install "mesh2cad[cadquery]"
export MESH2CAD=~/.venvs/mesh2cad/bin/mesh2cad
```

Dann

```sh
scripts/compare-mesh2cad.sh plugin/revmesh/tests/*.stl
```

gibt pro Datei eine Markdown-Tabelle aus: jeder Parametername, den eines der beiden Werkzeuge schreibt,
mesh2cads Wert (aus dem CadQuery-Skript, das es schreibt) und revmeshs, mit `≠` wo sie um mehr als 0.001
abweichen. Unter jeder Tabelle stehen mesh2cads Verdict (das Skript und seine Abweichung vom Netz, oder
warum es abgelehnt hat) und revmeshs Import-Zusammenfassung. Ein Pull Request, der einen Erkenner ergänzt
oder ändert, enthält diese Tabelle für seine Testdateien. Die Abbildung der mesh2cad-Module auf unsere und die
bewussten Abweichungen stehen in
[research/mesh2cad-parity.md](https://github.com/stritti/revmesh/blob/main/research/mesh2cad-parity.md).

Unterschiede, die erwartet sind, und warum:

- **Nummerierung.** Die beiden Werkzeuge können Bohrungen in anderer Reihenfolge nummerieren; vergleiche
  die Mengen.
- **L-Winkel.** mesh2cad schreibt ein L mit gleich verrundeten Ecken als `base_x`, `base_y`, `leg_x`,
  `leg_y`, `fillet_r` und `base_hole_N_*` / `leg_hole_N_*`; revmesh schreibt es wie jede andere Kontur
  (`extrude_len`, `outline_fillet_r`, `hole_N_*`).
- **Die Kontur selbst.** mesh2cads `outline` ist eine Punktliste; SolidCraft hat keine Listen-Parameter,
  daher liegt revmeshs Kontur in ihrer Skizze, wo jede Seite bemaßt werden kann.

## Fixtures

Netz-Fixtures (STL, OBJ, PLY) werden generiert, nie von Hand bearbeitet: `crates/revmesh-core/examples/plate_stl.rs`
schreibt sie aus einem Spec (`synth` tesselliert so, wie CAD-Exporteure es tun) und gibt das Volumen aus,
das SolidCraft nach dem Neuaufbau messen soll. Jede Fixture in `plugin/revmesh/tests` hat eine
`.json`-Case, die `cargo xtask plugin-test` in SolidCraft ausführt. Die OBJ/PLY-Fixtures sind der
STL-Block im jeweiligen Format (`block-obj`/`block-ply`/`block-ply-bin`).

Die absichtlich kaputten Fixtures (`broken.stl`, `empty.stl`, `nan.stl`, `truncated.stl`,
`ascii-bad.stl`, `obj-bad.obj`, `ply-bad.ply`) kommen aus den Raw-Modi desselben Beispiels (in dessen Header aufgelistet). Ihre
`.json`-Cases erwarten einen Fehler — `{"error": "invalid_input", "message": "…"}` mit einem
Ausschnitt des lokalisierten Grundes, wie `broken.json` zeigt.

Echte STL-Dateien von Printables, unter CC0 oder CC BY und unverändert verwendet, liegen in
`plugin/revmesh/tests/printables/`; `crates/revmesh-core/tests/printables.rs` prüft sie gegen die
veröffentlichten Quellen der Autoren, wo es sie gibt, und die `printables-*.json`-Cases importieren
jede in SolidCraft. Für jede Netzdatei endet `cargo run -q -p revmesh-core --example params -- part.obj`
mit der Feature-Anzahl und dem Volumen, das ein Plugin-Test-Case erwartet.

Sie sind einer von fünf Korpora echter Druckteile (Roadmap 8.3), jeder ein Manifest in `corpus/` mit
Quelle, Autor und Lizenz jedes Teils: `printables-checked` (diese sieben, eingecheckt), `prusa-mk3s`
(sechs CAD-exportierte Teile des Original Prusa i3 MK3S, der Satz aus mesh2cads
`benchmarks/real_parts.py`, GPL-2.0) und `printables-typical` (45 typische Druckteile, per Suche
ausgewählt, CC0 oder CC BY; wie und was ihre Quote sagt: `research/printables-corpus.md`), dazu `printables-holdout` (50 weitere
Teile, blind per `scripts/pick-printables.py` aus zehn anderen Suchen ausgewählt; sieben davon wurden
für das [Schnittexperiment](/de/guide/feature-search) untersucht. Der Satz bleibt Regression;
für unverzerrte Evaluation ist ein neuer versiegelter Holdout nötig) und `printables-fresh` (50 am
01.01.2027 genauso aus zehn neuen Suchen ausgewählte Teile, die angesehen werden dürfen). Die
letzten vier werden geladen, nicht eingecheckt: `python3 scripts/corpus.py fetch` legt sie unter
`target/corpus/` ab (jede per SHA-256 geprüft). Der neue versiegelte Holdout ist
`corpus/sealed-holdout.json` (Roadmap 12.4, RM-048): 24 blind aus sechs neuen Suchen gewählte
Teile, genauso geladen und nie angesehen — `python3 scripts/corpus.py sealed` misst ihn und
berichtet nur das Aggregat (Ergebnisklassen, Ablehnungsgründe, Flächenanteile); der CI-Corpus-Job
führt ihn in jedem Pull Request aus, und kein pro-Teil-Ergebnis wird je geschrieben oder
eingecheckt, damit der Satz blind bleibt. `python3 scripts/corpus.py results` importiert jedes
Teil, baut jedes erkannte Design mit `solidcraft-cli run` nach (`SOLIDCRAFT_CLI` setzen, wie für
`cargo xtask check`) und schreibt `corpus/results.json` neu, aus der die Doku-Seite
[Kompatibilität](/de/guide/compatibility) gebaut wird; ändert eine Änderung das Ergebnis eines Teils,
das Skript laufen lassen und die Datei mit committen. Ein Teil zählt nur als erkannt, wenn
SolidCraft sein Design innerhalb des Gates von `cargo xtask check` nachbaut (`rebuild: "ok"`): eines,
das die App nicht bauen kann oder das laut Selbsttest des Plugins nicht das Teil ist (`"failed"`), ist der Netzkörper, auf
den das Plugin zurückfällt, wenn auch kein späterer Leser ein passendes Design liefert; eines, das der Selbsttest annimmt,
das aber neben dem Netz liegt (`"deviates"`), nur eine Näherung. Was ein Teil
zählt, bestimmt der Ergebnis-Contract `revmesh.outcome/2` (`revmesh_core::outcome`, Roadmap 12.4):
`full`, `partial`, `approximate`, `solid` (bleibt Netz, aber SolidCrafts Umwandlung ergibt einen
geprüften Volumenkörper ohne Parameter, `solid_faces`), `mesh` oder `unchecked` — ein Ergebnis, dessen Verifizierung
nicht lief, zählt als `unchecked`, nie als Erfolg oder Misserfolg. Der Test `printables` prüft den eingecheckten
Satz dagegen, der CI-Job `recognition rate` die geladenen; in einem Pull Request hinterlässt dieser
Job außerdem einen Kommentar, wie viele Teile erkannt werden und was sich gegenüber main ändert
(`python3 scripts/corpus.py comment base.json head.json`). Er druckt außerdem jeden Satz pro Datei
und pro Ablehnungsgrund:
`cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/prusa`.
Neben der Quote führen `corpus/results.json` und der Kommentar den parametrischen Flächenanteil
jedes Teils (Roadmap 11.10): den Anteil seiner Oberfläche, den das geschriebene Design nachbildet,
nur gezählt, wo der Nachbau das Gate besteht, je Satz als Mittel der Teile und flächengewichtet.

`exact_deviation` in derselben Datei sagt, wie weit ein Nachbau nur aus Volumenkörpern von seiner Quelle
abweicht, in mm, gemessen in SolidCraft auf den exakten Flächen der Körper (RM-059): `max` und `rms` von
den Eckpunkten der Quelle zu den Flächen, `back` von den Flächen zurück zur Quelle. Nur `back` zeigt eine
Fläche, die der Nachbau hat und die Quelle nicht, etwa eine flache Tasche mitten in einer ebenen Fläche.
Darin stecken auch die Facetten der Quelle, die jede Rundung abkürzen; ein kleines `back` neben einem `max`
von 0 ist bei runden Teilen also normal. Nichts davon ist ein Gate. Wo ein Teil abweicht, zeigt dieser
Aufruf, mit der Datei des Teils in einem Ordner:

```sh
cargo run -q --release -p revmesh-core --example recognition_rate -- --rebuild --measure --json <Ordner>
```

Bei einem Design aus einem Körper nennt `places` bis zu zehn Stellen, an denen beide um mehr als 0,05 mm
auseinanderliegen, die größte zuerst, je mit `distance`, einem Punkt `at` und der Seite `material`: `source`,
wo dem Nachbau Material fehlt, `rebuild`, wo er zu viel hat.

`warnings` nennt die Features des geschriebenen Designs, die SolidCraft nur mit einer Warnung baut, etwa
eine Skizze mit widersprüchlichen Bedingungen. So ein Teil kann trotzdem im Gate liegen, eine Maßänderung
kommt dann aber womöglich nicht an. Den Wortlaut je Feature schreibt die Messung nach stderr. Auch das
ist kein Gate.

Um einen Mechanismus zu bewerten, lässt `python3 scripts/ablation.py --out research/ablation/<Datum>.json`
jeden Korpus-Satz und blind in SolidCraft gebaute Teile (`scripts/blind-parts.py`, ein frischer
Seed je Experiment, festgehalten und für jede Konfiguration wiederverwendet) mit allem an und mit
jedem Mechanismus einzeln abgeschaltet laufen (`recognition_rate --off <Mechanismus>`,
`revmesh_core::ablation`; nur zum Messen, das Plugin hat keinen solchen Schalter) und berichtet Quote,
Stufe, Flächenanteil, Treue, Parameteränderungen, Zeit und Spitzenspeicher.
`cargo run -q --release -p revmesh-core --example piece_dispatch -- target/corpus/printables` bietet
die Abtragsstücke, die `cuts.inside` übrig lässt, jedem vorhandenen Leser an (Roadmap 11.9, Schritt 1).
`python3 scripts/surface-classes.py part.stl` zeigt, aus welcher Art Fläche ein Teil besteht.
Jede STL-Datei direkt messen:
`python3 scripts/measure-stl.py part.stl` (Dreiecke, Volumen, Oberfläche, Bounding Box; `--json` für
Skripte, `--gate 0.01 a.stl b.stl` zum Volumenvergleich zweier Dateien — das eigene 1-%-Gate des Imports).

Die Beispielteile in `examples/` (in der [Beispiel-Galerie](/de/guide/examples) der Doku gezeigt) werden
genauso erzeugt, von `crates/revmesh-core/examples/examples_stl.rs`; `crates/revmesh-core/tests/examples.rs`
prüft, dass jede so importiert, wie die Galerie es beschreibt. Die Bilder der Galerie in
`docs/public/examples/` kommen von `scripts/render-stl.py` (numpy und Pillow): regeneriere beides nach dem
Ändern eines Beispiels oder einer Fixture, die es zeigt:

```sh
cargo run -q -p revmesh-core --example examples_stl -- examples
python3 scripts/render-stl.py --out docs/public/examples examples/*.stl \
  plugin/revmesh/tests/{stepped-holes,blind-holes,hole-rims,slots,boss-fillet,boss-draft-chamfer,pockets,cutouts,combined,combined-3,combined-windows,combined-cuts}.stl
```

## Große Meshes: Zeit und Speicher

`large_mesh_bench` misst jede Importstufe so, wie das Plugin sie ausführt — die Datei in
1-MiB-Stücken gelesen, der Import (Vereinfachung, Erkennung, Rauschprofil) und das Design in eine
Senke serialisiert — mit Zeit und Spitzen-Heap je Stufe (ein zählender Allokator, also die Zahl,
die das 128-MiB-Budget sieht). `--synth` ergänzt erzeugte Meshes bis zu einer Million Dreiecken
(Kugeln, auf denen nichts erkannt wird, Quader mit feinen Rundungen, eine Platte mit fein
facettierten Bohrungen):

```sh
cargo run -q --release -p revmesh-core --example large_mesh_bench -- --synth target/corpus/printables/*.stl
```

`ONLY=<Namensteil>` wählt synthetische Meshes, `STAGES=1` trennt die Erkennung von der
Teilerkennung, `WRITE_STL=<Ordner>` behält die erzeugten Dateien (um sie mit `solidcraft-cli
plugin test` in der echten Sandbox zu importieren) und `DUMP=<Ordner>` schreibt jedes Design und
jeden Bericht: Eine Änderung an Zeit oder Speicher muss jede geschriebene Datei gleich lassen
(`diff -r` vorher gegen nachher).

## Fuzzing

Die Leser für STL, OBJ und PLY bekommen nicht vertrauenswürdige Bytes, deshalb werden sie mit
[cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) (libFuzzer) gefuzzt. `fuzz/` ist
ein Crate außerhalb des Haupt-Workspaces, weil cargo-fuzz eine Nightly-Toolchain braucht. Ziele:

- `stl`, `obj`, `ply`: der Leser auf beliebigen Bytes. Er darf nicht paniken, und das Lesen im
  Speicher und das Lesen in Stücken (die Stückgröße kommt aus dem ersten Eingabebyte) müssen
  übereinstimmen.
- `import`: der ganze Import (Lesen, Prüfungen, Erkennung, Design) auf beliebigem binärem STL. Er
  darf einen Fehler liefern, aber nicht paniken.

```sh
rustup toolchain install nightly --profile minimal && cargo +nightly install cargo-fuzz --locked
scripts/fuzz-seed.sh stl                     # fuzz/corpus/stl mit den Fixtures füllen
cd fuzz && cargo +nightly fuzz run --sanitizer none stl -- -max_total_time=60 -max_len=16384
```

Ein Absturz legt seine Eingabe in `fuzz/artifacts/<Ziel>/` ab. Mach daraus zuerst einen Unit-Test
neben dem Leser, dann behebe ihn. Der Workflow `Fuzz` läuft für jedes Ziel 60 s bei Pull Requests,
die den Core ändern, und jede Nacht 30 min. `crates/revmesh-core/tests/parsers_proptest.rs` prüft
dieselben Eigenschaften bei jedem `cargo test` (proptest).

## Geplante Regressions-Gates (Roadmap 10.1)

Bestehende xtask- und Korpus-Prüfungen erweitern: deterministische flächengewichtete bidirektionale Oberflächenstichproben (RMS, P95/P99, maximaler Stichprobenabstand, Abdeckung), Topologie und gültiger Host-Rebuild, Volumen nur bei geschlossenen Körpern sowie Parameteränderungstests mit erwarteten geometrischen Beziehungen. WASM-Speicherspitze, Laufzeit und Fuel erfassen, soweit der Host sie bereitstellt; fehlende Messwerte sind unbekannt. Metamorphische Tests für Rotation, Translation, Skalierung/Einheit, Dreiecksreihenfolge und Tessellierung, Negativfälle mit gleichem Volumen aber falscher Geometrie sowie Abbruch/Rollback für Convert ergänzen. Kleine PR-Fixtures und größere lizenzierte, gepinnte Nightly-Korpora nutzen. Synthetisches Rauschen gegen verrauschte und saubere Referenz prüfen. Siehe [Backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md).
