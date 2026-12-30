# Anwendung

1. Klicke auf der Ribbon-Registerkarte **Model** auf die Beschriftung der Gruppe **Plugins**, um das
   Plugins-Menü zu öffnen, und wähle **revmesh › stl**. SolidCrafts eigenes *File › Open* nutzt für
   `.stl` weiterhin den eingebauten Netz-Import, daher erreicht man revmesh über das Plugins-Menü.
2. Der Dialog fragt nach **Einheiten** — `mm` (die Standardeinstellung — Netzdateien sind
   einheitenlos und werden als Millimeter gelesen) oder `inch`, was in Millimeter umgerechnet
   (× 25,4) und im Bericht vermerkt wird — und nach **Schräge Teile an den Achsen ausrichten**:
   Ein Teil, das schräg in der Datei liegt, wird gerade aufgebaut und vom letzten Feature
   `Turn1` in seine Lage gedreht (der Winkel ist der Parameter `turn`), berichtet als
   `revmesh.slanted`; mit dieser Option entfällt die Drehung und das Teil liegt gerade, seine
   Ecke dort, wo sie war, berichtet als `revmesh.aligned` (Roadmap 8.5).
   **Approximate unrecognisable parts** ist standardmäßig aus und kann einen erkannten Kern
   unter Weglassen nicht unterstützter Geometrie schreiben. Das ist keine verifizierte vollständige
   oder hybride Rekonstruktion. Quelldatei behalten und Bericht prüfen.
   Was der Import aus der Datei macht, entscheidet er selbst:
   Wo möglich werden Features erkannt und das Teil parametrisch neu aufgebaut; wo nichts erkannt
   wird, versucht der Import, das Teil als [Volumenkörper ohne Parameter](/de/guide/recognition#solid-fallback)
   zu öffnen; sonst — oder wenn die Datei zu groß für die Erkennung ist — bleibt das Netz so, wie es
   ist, und der Bericht sagt, warum (eine für die Erkennung zu große, aber für das verlustfreie
   Facetten-Merging kleine genug Datei wird zuerst vereinfacht und dann erkannt, siehe
   [Grenzen](#grenzen)).
3. Seine Schaltfläche wählt die Netzdatei (`.stl`, `.obj` oder `.ply`). Sie öffnet sich als neue,
   ungespeicherte Konstruktion.
4. Danach folgt der **Importbericht**: eine Zusammenfassung, eine Zeile pro Art der Änderung und
   alles im Detail unter *Details*. **Plugins › Last import report…** zeigt ihn später erneut an.
   Für Programme trägt das `details` des Berichts ein versioniertes Schema (`revmesh.report/1`) mit
   den gemessenen Metriken — Volumenfehler und größte Oberflächenabweichung, explizit `null`, wenn
   nicht gemessen — und jedes Item hat seinen stabilen `code` (`revmesh.*`), sodass ein Bericht
   zurückgelesen und über Läufe verglichen werden kann (Roadmap 10.2).

Ein erkanntes Teil kommt als Timeline (Skizze, Extrusion, Bohrungen, Verrundung) mit seinen Größen
als Parametern im Parameter-Panel an: Ändere `base_t` oder `hole_1_d`, und SolidCraft baut es neu.
Der Bericht nennt auch die Oberflächenabweichung pro erkannter Fläche — wie weit die Facetten des
Netzes von den idealen Flächen entfernt liegen (bei einer Bohrung wölben sich deren Facetten um ihre
Pfeilhöhe nach innen in den wahren Kreis hinein; eine rundum verrundete Box meldet ihre verrundete
Oberfläche; ein kombiniertes oder gestapftes Teil meldet seine Wände pro Extrusion oder Band,
beschriftet `extrude z side 1`, `band 2 side 3`). Ein Teil, das nicht erkannt wird, kommt als
Mesh-Body an — oder als Volumenkörper ohne Parameter, wo SolidCrafts Umwandlung zum Netz passt —, und
der Bericht sagt warum.

::: tip Probiere es aus
Importiere
[`plugin/revmesh/tests/plate-holes.stl`](https://github.com/stritti/revmesh/blob/main/plugin/revmesh/tests/plate-holes.stl)
aus dem Repository oder eines der [Beispiele](/de/guide/examples): alltägliche Teile mit Bildern und
den Parametern, die jedes einzelne bekommt.
:::

Welche Teile erkannt werden und welche Parameter sie bekommen, steht unter
[Was der Import erkennt](/de/guide/recognition).

## Einen Mesh-Body konvertieren

Ab revmesh v0.10.0 wird das separate Plugin `revmesh-convert` nicht mehr ausgeliefert. Wähle
einen Mesh-Body in der offenen Konstruktion aus und rufe in SolidCraft
**Surface › Mesh › Convert Mesh** auf. Alternativ findest du **Convert Mesh** in der
Befehlspalette (`mesh.convert`).

- **Standard** (Vorgabe) wandelt ein geschlossenes Netz mit konstantem Querschnitt in analytische
  ebene und zylindrische Flächen um. Andere geschlossene Netze werden zu facettierten Volumenkörpern.
- **Reconstruct** passt Ebenen, Zylinder, Kegel, Kugeln und Tori an Netzbereiche an. Wo sich keine
  passende Fläche finden oder mit ihren Nachbarflächen verbinden lässt, können Facetten erhalten
  bleiben. Der Modus setzt einen einzelnen geschlossenen Körper voraus.

Es gelten SolidCrafts eigene Anforderungen an das Netz, siehe
[Datei-Handbuch für SolidCraft v0.62.0](https://github.com/tangency-labs/solidcraft/blob/v0.62.0/docs/book/src/guide/files.md).

Der native Befehl baut einen Volumenkörper auf, garantiert aber keine Feature-Historie wie revmesh. Wenn du bearbeitbare Skizzen, Extrusionen,
Bohrungen und treibende Maße zurückgewinnen willst, importiere die ursprüngliche Netzdatei wie
oben beschrieben mit revmesh. Welche Merkmale editierbar werden, hängt von der Erkennung ab.

[Beide Wege und ihre Bearbeitungsmöglichkeiten im Vergleich](/de/guide/comparison#solidcraft-convert-mesh-vs-revmesh).

## Grenzen

Netz-Eingabe (STL, OBJ, PLY): bis 256 MiB (`MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs`).
Die Erkennung läuft bis 2 M Dreiecken — jede lesbare Datei passt darunter
(`MAX_RECOGNITION_TRIANGLES` in `crates/revmesh-core/src/import.rs`); zwischen dieser Grenze und
4 M Dreiecken (`MAX_SIMPLIFY_TRIANGLES`) werden zuerst koplanare Facetten verlustfrei
zusammengeführt und dann wird das kleinere Netz erkannt (der Bericht meldet das, Code
`revmesh.simplified`); eine größere Datei bleibt als Netz erhalten. Ein nutzerinitiierter Import
läuft mit dem effektiven 4-GiB-Speicher des Hosts (die in `plugin/revmesh/plugin.json` angeforderten
128 MiB, 120 s und 10¹¹ Fuel gelten nur für Installationsprüfungen und Hooks); die Datei wird
weiterhin in 1-MiB-Chunks gestreamt, und die Erkennung erreicht an der Grenze etwa 520 MiB
Spitzenwert (binäres STL; OBJ und PLY halten gemeinsame Vertices, dehnen sich also weniger aus).
Gemessene Werte und die Begründung dahinter: [Architektur](/de/architecture#limits-in-solidcraft).
