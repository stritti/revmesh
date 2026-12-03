# Anwendung

1. Klicke auf der Ribbon-Registerkarte **Model** auf die Beschriftung der Gruppe **Plugins**, um das
   Plugins-Menü zu öffnen, und wähle **revmesh › stl**. SolidCrafts eigenes *File › Open* nutzt für
   `.stl` weiterhin den eingebauten Netz-Import, daher erreicht man revmesh über das Plugins-Menü.
2. Der Dialog fragt nach **Einheiten** — `mm` (die Standardeinstellung — Netzdateien sind
   einheitenlos und werden als Millimeter gelesen) oder `inch`, was in Millimeter umgerechnet
   (× 25,4) und im Bericht vermerkt wird — und nach **Schräge Teile an den Achsen ausrichten**:
   Damit wird ein Teil, dessen Achse schräg in der Datei liegt, als parametrisches Teil an den
   Achsen ausgerichtet geschrieben (seine Ecke dort, wo sie war), berichtet als
   `revmesh.aligned`; ohne die Option bleibt ein solches Teil ein Netz (Roadmap 8.5). Was der Import aus der Datei macht, entscheidet er selbst:
   Wo möglich werden Features erkannt und das Teil parametrisch neu aufgebaut; wo nichts erkannt
   wird — oder die Datei zu groß für die Erkennung ist — bleibt das Netz so, wie es ist, und der
   Bericht sagt, warum (eine für die Erkennung zu große, aber für das verlustfreie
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
Mesh-Body an, und der Bericht sagt warum.

::: tip Probiere es aus
Importiere
[`plugin/revmesh/tests/plate-holes.stl`](https://github.com/stritti/revmesh/blob/main/plugin/revmesh/tests/plate-holes.stl)
aus dem Repository oder eines der [Beispiele](/de/guide/examples): alltägliche Teile mit Bildern und
den Parametern, die jedes einzelne bekommt.
:::

Welche Teile erkannt werden und welche Parameter sie bekommen, steht unter
[Was der Import erkennt](/de/guide/recognition).

## Einen Mesh-Body konvertieren

Ein Mesh-Body, der schon in der offenen Konstruktion liegt (über SolidCrafts eigenes
*File › Open* geöffnet, oder ein Import, der nicht erkannt wurde), wird mit dem Paket
**revmesh-convert** an Ort und Stelle konvertiert:

- **Panel Mesh-Bodies**: die Schaltfläche **Mesh-Bodies** in der Gruppe revmesh-convert der
  Registerkarte Model öffnet ein angedocktes Panel, das die Mesh-Bodies der Konstruktion auflistet,
  und nur diese. Wähle eine Zeile (sie wählt den Body im Modell aus) und klicke auf
  **Konvertieren**. **Aktualisieren** frischt die Liste auf, nachdem sich die Konstruktion
  geändert hat. Ein Body, der in einem Schritt zusammen mit anderen importiert wurde, ist als
  nicht konvertierbar gelistet, weil die Konvertierung die anderen mit löschen würde.
- Schaltfläche **convert**: dieselbe Konvertierung aus dem Ribbon, für den im Dialog gewählten
  Body (ein vorher ausgewählter Body ist schon eingetragen).

Der Body wird genau wie ein Datei-Import erkannt und in einem Rückgängig-Schritt durch seine
parametrische Historie ersetzt; das Volumen wird auf 1 % gegen das Netz geprüft. Wird nichts
erkannt, bleibt der Body ein Netz, und der Bericht sagt warum. Bodies über 16.384 Dreiecken kann
ein Plugin noch nicht lesen; sie bleiben Netze (Roadmap 8.6).

## Grenzen

Netz-Eingabe (STL, OBJ, PLY): bis 64 MiB (`MAX_BYTES` in `crates/revmesh-plugin/src/lib.rs`).
Die Erkennung läuft bis etwa 335.000 Dreiecken — etwa 16 MiB binäres STL
(`MAX_RECOGNITION_TRIANGLES` in `crates/revmesh-core/src/import.rs`); zwischen dieser Grenze und
500.000 Dreiecken (`MAX_SIMPLIFY_TRIANGLES`) werden zuerst koplanare Facetten verlustfrei
zusammengeführt und dann wird das kleinere Netz erkannt (der Bericht meldet das, Code
`revmesh.simplified`); eine größere Datei bleibt als Netz erhalten. Laufzeit: 128 MiB Speicher,
eine Deadline von 120 s und 10¹¹ Fuel, wie in
`plugin/revmesh/plugin.json` angefordert. Die Datei wird in 1-MiB-Chunks gestreamt, daher erreicht
die Erkennung einer 16-MiB-Datei etwa 90 MiB Spitzenwert im Speicher (binäres STL; OBJ und PLY
halten gemeinsame Vertices, dehnen sich also weniger aus).
Gemessene Werte und die Begründung dahinter: [Architektur](/de/architecture#limits-in-solidcraft).
