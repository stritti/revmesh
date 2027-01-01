# Roadmap

**Aktuelle Baseline:** [v0.18.0](https://github.com/stritti/revmesh/releases/tag/v0.18.0), veröffentlicht am 31.12.2026,
SolidCraft 0.78.0 (`solidcraft/108`). Der folgende verbindliche Plan ersetzt die frühere
Umsetzungsreihenfolge; stabile Punktnummern und Release-Nachweise bleiben erhalten. Abgeschlossene
Slices tragen ihren Release-Tag, nach dem Release gemergte Arbeit ist als **unveröffentlicht** markiert.
Das [Strategiepapier vom 2. Dezember (PDF)](/downloads/reverse-engineering-strategy.de.pdf)
ist ein historischer Stand, nicht der aktuelle Plan.

## Begutachtete Umsetzungsreihenfolge (Roadmap 10) {#begutachtete-umsetzungsreihenfolge-roadmap-10}

**Produktziel (20.12.2026):** möglichst viel tatsächlich und maßhaltig bearbeitbare CAD-Geometrie
aus realen Modellen gewinnen. Eine vollständige, geprüfte parametrische Rekonstruktion bleibt
das bevorzugte Ergebnis. Auch eine geprüfte Teilerkennung mit sinnvoll bearbeitbaren Features
ist ein Erfolg, wird aber getrennt ausgewiesen und zählt nicht als Vollkonvertierung. Eine ungeprüfte
Approximation gilt nicht als geprüfte Teilerkennung. Keine Sonderregeln für einzelne Modelle
und keine gelockerten Genauigkeits-Gates zur Verbesserung der Kennzahlen.

Die [gepinnte Baseline v0.18.0](https://github.com/stritti/revmesh/blob/v0.18.0/baseline.json)
enthält 46 vollständige Rebuilds und 62 Teile ohne Rebuild; davon öffnen 3 als geprüfter
Volumenkörper ohne Parameter und 59 als Mesh. Eines dieser 59 wird erkannt, aber kein Design dafür besteht den Host-Rebuild. Siehe [Kompatibilität](/de/guide/compatibility)
für laufende Ergebnisse, [Feature-Suche](/de/guide/feature-search) für die neuen Experimente und
[Umsetzungsbacklog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
für Abhängigkeiten und Abnahmetests. Das bisherige Holdout wurde für die Forschung betrachtet;
es ist nur noch Regressionssatz. Verbesserungen werden am versiegelten Holdout-Satz bewertet, den es
seit v0.14.0 gibt.

### Offene Punkte, priorisiert {#offene-punkte-priorisiert}

Dies ist die einzige Umsetzungsreihenfolge nach v0.18.0. Innerhalb einer Priorität gilt die
Reihenfolge der Tabelle unter Berücksichtigung der Abhängigkeiten. Die veröffentlichten
Erkenner bleiben der schnelle Pfad.

| Rang | Priorität | Roadmap / Pakete | Nächstes Experiment oder Gate | Evidenz / Entscheidung |
|---|---|---|---|---|
| 1 | P0 | 10.1–10.3, 10.6, 11.10, 12.4 / RM-001–008, 021, 024, 025, 040, 042, 048 | Voll-/Teil-/Mesh-Ergebnisse, Editierbarkeit und Genauigkeit pinnen; Host-Rebuild- und Ressourcenrisiken klären; sichere Teilausgabe (Vertrag und versiegelter Holdout in v0.14.0 erledigt) | 46 vollständig in v0.18.0; für ein erkanntes Teil besteht kein Plan den Host-Rebuild, es bleibt ein Mesh. Gültige Ergebnisse und Original erhalten; Teilanteil ohne schwächere Gates erhöhen |
| 2 | P0 | 12.1 / RM-045 (erweitert 013, 020, 039) | Occupancy- und Residuen-Bewertung zuerst außerhalb von WASM messen — nativer Scorer erledigt (v0.14.0) | 47/70 unerklärte Aussparungsstücke ließen sich nicht schließen; Addition und Subtraktion ohne Residuen-Mesh-Booleans bewerten |
| 3 | P0 | 12.2 / RM-046 (erweitert 033, 036) | Adaptive direkte Querschnitte, analytische Profile und Konturzusammenhang — natives Werkzeug erledigt (v0.14.0) | Der explorative Schnitttest auf sieben realen Modellen findet vielversprechende Regionen; dünne Wände zeigen Raster-Aliasing |
| 4 | P0 | 12.3–12.4 / RM-047, 048 (erweitert 005/006, 020/021, 041) | Lokale Feature-Vorschläge, kleine deterministische iterative Suche, gültige vollständige oder explizit partielle Pläne | Bisheriger Dispatch nimmt 2/70 Residuenstücke und konvertiert kein zusätzliches Teil; unabhängig von Hüllkörpern testen und nützliche gültige Teilpläne erhalten — die begrenzte Greedy-Schleife (`revmesh_core::search`) und der gestufte Host-Rebuild sind erledigt (v0.14.0, RM-047): verweigert jeder Fast-Pfad, schreibt der Import die angenommene Montage der Suche als eine parametrische Historie durch denselben gestuften Self-Check wie jedes erkannte Design, gegatet darauf, dass die Montage das Mesh abdeckt (IoU ≥ 0,99, ≤ 1 % fehlend und überschüssig); der Fast-Pfad-Vergleich und das WASM-Budget sind gemessen (v0.16.0, [Suche gegen Fast-Pfade](https://github.com/stritti/revmesh/blob/main/research/search-fastpath-2026-12.md)): 0 Flips auf dem Corpus, dem versiegelten Holdout und einem frischen 238-Teile-Blindset, +28–70 % Erkennungszeit auf Verweigerungen, WASM-Sandbox im Budget bis ~25 000 Dreiecke (273,6 s), Scans über Budget verweigern sauber |
| 5 | P1 | 12.5 / RM-049 (erweitert 027) | Dünnwand-/Shell-Hypothesen, nativer Writer und Edittests — native Hypothesen erledigt (v0.14.0), Host-Rebuild und Plugin-Anbindung offen | Achsenparalleler Shell-Detektor erkennt bisher nur; dünnwandige Boxen benötigen ereignisbezogene Schnitte und Flächenpaare |
| 6 | P1 | 12.6 / RM-050 (erweitert 039) | Begrenzte Beam Search und Feature-Umsortierung | Erst ausbauen, wenn Rang 4 gültige Kombinationen verfehlt; Zusatznutzen gegenüber Greedy Search messen — native Ablation fertig (Roadmap 12.6): `revmesh_core::beam` (`beam_search`, `compare`; nur Messung, nicht im Importpfad des Plugins), breitenbegrenzte Zustände, gerankt nach gemessenem Occupancy-IoU, Breite eins ist exakt die Greedy-Suche; berichtet Zusatz-IoU, Laufzeiten, gesampelte Felder, Unions und Spitzen-Feld-Bytes; Feature-Umsortierung und die korpusweite Ablation bleiben offen |
| 7 | P1 | 12.7 / RM-051 | Externer Vergleich: CADFit, StepCAD, MeshToFeatures; komplexere Blind-Fixtures | Gleicher Korpus, tatsächliche Host-Rebuilds und Edits, separate Lizenz- und Ressourcenbedingungen; keine Plugin-Abhängigkeit — Protokoll fertig (Roadmap 12.7): identischer Fixture-Track `cargo xtask fixtures` (rotierte/tessellierte Varianten, Dünnwand-Negativfälle, Edit-Aufgaben; CI-geprüftes Manifest), gemessener Lauf `scripts/reference-bench.py` (`revmesh.reference-results/1`), gepinnte Rechte in `research/external-references.md`; die externen Werkzeuge zu laufen und die Metriken zu veröffentlichen bleibt offen |
| 8 | P1 | 8.4, 11.2–11.7 / RM-033–038 | Gezielte klassische Korrekturen und inkrementelle Geometry IR | Parallel nur bei gemessenen Blockern oder Regressionen: z. B. gemischte Ränder (ebene in v0.15.0 erledigt; an einer Wand endende und bei Schicht-Teilen zerteilte in v0.18.0 erledigt), Schicht-Teile (reine und solche mit Querbohrungen, Senkungen, Schrägen und konischen Bohrerspitzen in v0.16.0 erledigt; seitliche Schnitte in jedem Winkel in v0.17.0 erledigt; Umrisse mit schrägen Wänden, also umlaufende Fasen und Entformschrägen, in v0.18.0 erledigt; Zapfen mit kegeliger Spitze erledigt, unveröffentlicht), schräg in der Datei liegende Teile (für saubere Exporte in v0.17.0 erledigt), lokale Kontur-/Fit-Hypothesen; blockierten Closed-Piece-Dispatch nicht pauschal ausbauen |
| 9 | P2 | 10.7, 12.8 / RM-026, 028–030, 052 | Sich berührende Körper und Hohlräume (getrennte Körper in v0.15.0 erledigt), allgemeine Loft-/Sweep-/Revolve-Teilfeatures; Blech-Machbarkeit | Querschnittsverläufe wiederverwenden; Host-Proben und Editierbarkeit vor Ausgabe; nur nach gemessenem Nutzen priorisieren |
| 10 | P2/P3 | 9.1–9.3, 10.8, 12.9 / RM-010–017, 031–032, 043–044 | Scan-Robustheit, externe typisierte KI-Vorschläge, differenzierbare Verfeinerung | Unabhängige Scan-Evidenz, explizite Zustimmung zu externen Daten, kein Modelltraining oder Netzwerk im Plugin |
| 11 | P1 | 6.2, 9.1, 11.2–11.7 / RM-014, 036, 037, 038, 053–057 | Strategien zur Steigerung der Erkennungsrate (Analyse 2026-12-28): robustes Kreis-/Bogen-Fitting (Pratt/Taubin/Hyper + Huber-IRLS), Zwei-Pass-Toleranzlernen aus dem Diederwinkelprofil, hybride Teil-Rekonstruktion als Standardpfad, momentenbasierte hierarchische Quadrik-Segmentierung, koaxiale Normalenwinkel-Aufspaltung + GlobFit, Ellipsen-/Kegelschnitt-Kontursegmentierung | Erste Slices von Kreis-Fitting, Toleranzlernen und Normalenwinkel-Aufspaltung erledigt (v0.16.0); das Kreis-Fitting brachte ein weiteres Korpusteil. [Analyse](https://github.com/stritti/revmesh/blob/main/research/recognition-rate-improvement-2026-12-28.md): damalige Baseline 23,1 % vollständig parametrisch (25/108); Strategien nach WASM-Kompatibilität und erwartetem messbarem Gewinn sortiert; keine abgeschwächten Genauigkeits-Gates |
| 12 | P1/P2 | 10.9 / RM-058–060 (Zuarbeit für 021, 047, 049, 052) | Neuerungen aus SolidCraft 0.69–0.76 nutzen: zuerst Genauigkeitsmessung an exakten Flächen im Korpuslauf (wird je Teil aufgezeichnet, v0.16.0; die dabei gefundenen falschen Bogenmaße sind in v0.17.0 korrigiert), dann mehrere gestufte Kandidaten pro Import (begrenzte Liste in v0.16.0 erledigt; ein Design, das scheitert oder nicht das Teil ist, überlässt das Teil dem nächsten Leser, v0.18.0; Wiederverwendung noch nicht gemessen), dann das Original-Mesh neben einem Volumenkörper ohne Parameter | [Release-Auswertung](https://github.com/stritti/revmesh/blob/main/research/solidcraft-releases-2026-12-28.md): Die neuen Prüfbefehle laufen über `solidcraft-cli`, sind für die Sandbox des Plugins aber gesperrt; die Cache-Wiederverwendung zwischen gestuften Designs bringt bei kleinen Fixtures keinen klaren Gewinn; Check Body meldet einen bekannt fehlerhaften Körper als fehlerfrei, daher entfällt kein eigenes Gate. [Nächster Leser](https://github.com/stritti/revmesh/blob/main/research/next-reader-2026-12-31.md): Blindteile `crossed` 60 → 67 von 72, kein Korpus- oder Blindteil verloren |

Die Grundlagen-Gates gelten durchgängig. Profiling, Abbruch, Lizenzierung und native
Host-Fähigkeiten werden vor jeder Produktionsintegration geprüft. Das 1-%-Volumen-Gate und
die bestehenden bidirektionalen Oberflächen-Gates gelten für vollständige und hybride
Volumenkörper weiter; ein separates Teilresultat mit Referenz wird nicht wie der vollständige
Volumenkörper verglichen.

Release-Nachweise und die frühere detaillierte Blocker-Reihenfolge vom 17.12.2026 sind in der
[v0.13.0-Roadmap](https://github.com/stritti/revmesh/blob/v0.13.0/docs/de/guide/roadmap.md),
den [Cut-Rand-/Kegel-Messungen](https://github.com/stritti/revmesh/blob/main/research/cuts-inside-2026-12-19.md),
[Piece Dispatch](https://github.com/stritti/revmesh/blob/main/research/piece-dispatch-2026-12.md)
und [Ablation](https://github.com/stritti/revmesh/blob/main/research/surface-share-ablation-2026-12.md)
erhalten. Die ältere Prioritätenliste ist abgelöst, kein zweiter Plan.

## Punkte (stabile Nummerierung — referenziert als `roadmap X.Y`)

Die ausführlichen Punkte liegen auf Englisch unter [Roadmap-Punkte](/roadmap/1); Messprotokolle in [research/](https://github.com/stritti/revmesh/tree/main/research/).

- [1. Gerüst](/roadmap/1)
- [2. Platten](/roadmap/2)
- [3. Erkenner, gegen die Referenz-Werkzeuge geprüft](/roadmap/3)
- [4. Prüfung](/roadmap/4)
- [5. Nacharbeitbare Skizzen](/roadmap/5)
- [6. Mehr Teile, robust eingepasst](/roadmap/6)
- [7. Import und Konvertierung](/roadmap/7)
- [8. Praxistauglich](/roadmap/8)
- [9. Rauschrobustes, vielseitiges Reverse Engineering](/roadmap/9)
- [10. Geprüfte, editierbare Rekonstruktion (Peer Review, 2026-12-02)](/roadmap/10)
- [11. Allgemeine Erkennungsmechanismen (Literaturrecherche, 2026-12-11)](/roadmap/11)
- [12. Geometriegestützte Feature-Suche (20.12.2026, in Arbeit)](/roadmap/12)

Der historische In-Place-Konverter (7.7, [Issue #70](https://github.com/stritti/revmesh/issues/70))
erschien in v0.5.0 und wird seit v0.10.0 nicht mehr ausgeliefert. SolidCrafts natives
`mesh.convert` ist ein anderer Arbeitsablauf: siehe [Anwendung](/de/guide/use#einen-mesh-body-konvertieren).
Seine Volumenkörperkonvertierung verspricht keine revmesh-Feature-Historie.

Beiträge sind sehr willkommen: Bug-Reports, STL-Dateien, die schlecht importieren, Erkenner, Doku.
Fang an mit [CONTRIBUTING.md](https://github.com/stritti/revmesh/blob/main/CONTRIBUTING.md).
