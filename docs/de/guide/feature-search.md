# Geometriegeleitete Feature-Suche

Forschungsplan nach [v0.13.0](/de/guide/roadmap), 20.12.2026. Roadmap 12 / RM-045–052.
Zweiter Rekonstruktionspfad hinter den Erkennern. Seit v0.14.0 versucht der Import den ersten
Teil davon, die begrenzte Suche, wenn alle Erkenner ein Teil ablehnen; bisher erkennt das kein
weiteres Teil des Korpus. Die übrigen Teile werden nur außerhalb des Plugins gemessen.

## Warum ein anderer Ansatz?

Die Release-Baseline unter SolidCraft 0.68.0 enthält 108 Teile:

| Korpus | Vollständig | Teilweise | Mesh |
|---|---:|---:|---:|
| Geprüfte Printables | 7 | 0 | 0 |
| Typische Printables | 8 | 0 | 37 |
| Historischer Holdout | 4 | 1 | 45 |
| Prusa MK3S | 2 | 0 | 4 |
| Gesamt | 21 | 1 | 86 |

Quelle: [Baseline v0.13.0](https://github.com/stritti/revmesh/blob/v0.13.0/baseline.json).
Der erkannte Plan des Socket Organizers scheitert beim tatsächlichen Host-Rebuild und zählt als
Mesh. Von den anderen 85 Ablehnungen stoppen 27 an gekrümmten Flächen, 27 an inneren Schnitten
(einschließlich Stücklimit), 14 an Silhouetten und acht an Kantenbändern (einschließlich nicht
unterstützter Oberkante). Der [Piece-Dispatch-Versuch](https://github.com/stritti/revmesh/blob/v0.13.0/research/piece-dispatch-2026-12.md)
akzeptiert nur zwei von 70 unerklärten Abtragsstücken und konvertiert kein zusätzliches Teil:
47 Stücke lassen sich mit diesem Ansatz nicht schließen. Lockerere Toleranzen oder weitere
Ganzteil-Spezialregeln haben daher keinen Vorrang. Die vorhandenen schnellen Pfade und lokalen
Erkenner bleiben wertvoll.

Der gewichtete Occupancy-/Residuen-Scorer (RM-045) ist nativ implementiert
(`revmesh_core::occupancy`, nur Messung, keine Plugin-Funktion): deterministische
bekannt/unbekannt-Ziel- und Kandidatenmasken per Paritätsstrahlen, gewichtetes IoU und die beiden
nicht aufhebbaren signierten Residuenfehler, adversarielle Dünnwand- und
gleichvolumen/falsches-Loch-Fixtures und ein begrenztes Budget (≤ 2 M Zellen pro Feld, ≤ 256 pro
Achse; ~0,2 s pro vollem Feld, nativ gemessen an einer 528-Dreieck-Platte mit `cargo run --release
-p revmesh-core --example occupancy-budget`). Das WASM-Budget wird nachgemessen, wenn die Suche
(RM-047) ihn verwendet.

Die erste begrenzte Greedy-Schleife ist nativ implementiert (`revmesh_core::search`, RM-047):
jeder stabile Querschnitts-Track wird ein typisierter Extrusionsvorschlag (Profil
mit Kontur und Löchern, Intervall von Event zu Event, Per-Level-Check als Evidenz), abgelehnt,
wenn sich sein Profil nicht wiederholt (`IoU` < 0,95 irgendwo) oder sein Solid ein genommenes
überlappen würde (koinzidente Flächen heben sich per Parität auf — doppeltes Material ist kein
Fortschritt), und die angenommene Montage wird vom Occupancy-Scorer gegen das Mesh bewertet. Das
Ergebnis trägt Vorschläge und gemessene Scores. Der gestufte Host-Rebuild ist verdrahtet
(RM-047): Wo jeder Fast-Pfad verweigert und die angenommene Montage das Mesh innerhalb der
Ganzmodell-Gates abdeckt (gewichtete IoU ≥ 0,99, weder fehlendes noch überschüssiges Material
über 1 %), schreibt der Import die Montage als eine parametrische Historie — je Vorschlag eine
dimensierte Skizze der Kontur samt Löcher, eine Extrusion über sein Intervall, die erste ein
neuer Körper, jede weitere ihm beigefügt — und das Design durchläuft denselben gestuften
Self-Check wie jedes erkannte Design, dessen Host-Rebuild den Outcome verifiziert; ein
fehlgeschlagener Check fällt wie jeder andere auf das Mesh zurück. Die Akzeptanz-Policy
(`search::accepted_assembly`) teilt sich die Klassifikation: Ein nur von der Suche montiertes
Teil zählt als deren — der Corpus misst seinen Rebuild, seine Edits und Laufzeit wie bei jedem
erkannten Teil. Sie läuft nur auf einem topologisch sauberen Mesh (die unbekannten Regionen
eines offenen Mesh sind die vom Scorer ausgeschlossenen Unbekannten — eine Montage darüber
würde Geometrie verwerfen, die kein Gate sieht), muss das exakte Volumen der Proposals zum
Mesh passen (`check::volume_matches` — die gesampelten Gates allein würden dünnes Restmaterial
zwischen den Grid-Zentren verfehlen, eine Insel dünner als der Abstand innerhalb eines
Proposal-Lochs), trägt jeder Achsen-Scan ein kumulatives Punkt-Budget
(`sections::MAX_SCAN_POINTS`): Die Sektionen eines dichten Mesh können die 128-MiB-Sandbox des
Plugins überwiegen, sobald das Mesh selbst nahe der Dreiecksgrenze liegt — ein Scan über Budget
verweigert, die Achse trägt keine Kandidaten bei, und das Teil behält seinen Mesh-Fallback statt
zu trapen. Der Lauf wird dem Import-Budget belastet, und die Abbruch-Anfrage wird an den
eigenen begrenzten Intervallen der Suche abgefragt (je Achse, je Track, je gesampeltem Solid). Der Fast-Pfad-Vergleich und das WASM-Budget sind gemessen (2026-12-28,
[Suche gegen Fast-Pfade](https://github.com/stritti/revmesh/blob/main/research/search-fastpath-2026-12.md)):
Mit einem nur für Messungen vorhandenen `search`-Ausschalter kehrt kein Corpus-, Sealed-Holdout-
oder frisches Blind-Teil in eine der beiden Richtungen (0 Teile klassifizieren als die der Suche),
die Verweigerungen kosten +28–70 % Erkennungszeit, und das Sandbox-Budget hält bis etwa
25 000 Dreiecke (273,6 s, 128 MiB). Ein Scan über Budget verweigert sauber; ob ein Scan
*unterhalb* des Punktbudgets, aber über der Host-Deadline verweigert, bevor die Sandbox ihn
abbricht, ist unverifiziert (`Budget` pollt nur den Abbruch, nicht Restzeit oder Fuel).

## 1. Features suchen statt einer einzigen Teileklasse (RM-045–047)

![Vorgeschlagener Ablauf: Eingabemesh, Zielrepräsentation, Feature-Vorschläge, Bewertung, Prüfung, Wiederholung, Ergebnis](/feature-search/pipeline.svg)

Mesh und Lage bleiben Referenz. Zuerst Topologie diagnostizieren. Für geschlossene, orientierte
Eingaben auf einer gemeinsamen Stichprobendomäne räumlich indizierte Paritäts- oder
[Winding-Number](https://www.dgp.toronto.edu/projects/fast-winding-numbers/)-Abfragen verwenden.
Offene, nicht-mannigfaltige oder unsichere Bereiche als unbekannt kennzeichnen, kein Material
erfinden. Ein bestehender Erkenner, direkter Querschnitt, eine Fläche oder einfache Hülle liefert
den Startkandidaten; er muss noch nicht das ganze Teil erklären.

Zielbelegung T und Kandidatenbelegung C an den gleichen Stichprobenorten i vergleichen.
Gewicht wᵢ repräsentiert das zugehörige Volumen. Unbekannte Stichproben aus der Bewertung
ausschließen, ihren Anteil berichten. Fehlendes Material M⁺ = T ∖ C, zu viel Material M⁻ = C ∖ T.

![Schnittdarstellung: Ziel, Kandidat, fehlendes und überschüssiges Material](/feature-search/residual.svg)

Gewichtete Intersection over Union und gerichtete Restfehler:

- IoU(T,C) = Σ wᵢ · [Tᵢ ∧ Cᵢ] / Σ wᵢ · [Tᵢ ∨ Cᵢ]
- E₊ = Σ wᵢ · [Tᵢ ∧ ¬Cᵢ] / Σ wᵢ · [Tᵢ]
- E₋ = Σ wᵢ · [Cᵢ ∧ ¬Tᵢ] / Σ wᵢ · [Tᵢ]

Klammern bedeuten 1 bei wahr, sonst 0; Nenner null ergibt unbekannt, keine perfekte Bewertung.
Die beiden Fehler können sich nicht wie in einer vorzeichenbehafteten Volumendifferenz aufheben.
Signifikante Restbereiche gruppieren, lokale Flächen und Schnitte zuordnen und Materialzugaben,
Abträge, Ersetzungen oder Parameterkorrekturen vorschlagen. Kein geschlossenes Restmesh pro
Restbereich nötig. Belegung dient der Rangfolge, nicht der Abnahme. Randnahe Stichproben,
Verfeinerung an dünnen Wänden und kleinen Löchern, Fit auf Originalfacetten, unabhängige
Prüfstichproben und Topologietests bleiben nötig. Ein festes Raster allein reicht nicht.

Kandidaten: Linien/Bögen, Extrusionen, Löcher, Formschrägen, Bosse, Rotationen, Verrundungen und
Shells, soweit der Host sie unterstützt. Jeder Vorschlag ist eine typisierte ModelPlan-Operation
mit Evidenz, lokalem Koordinatensystem, Abhängigkeiten, Grenzen, Parametern und erwartetem Score.
Erkenner und Writer wiederverwenden. Zunächst Greedy-Suche: begrenzte Menge erzeugen, geometrisch
unmögliche oder nicht unterstützte Schritte ausschließen, lokale Fehler ohne Verschlechterung
anderer Bereiche bevorzugt reduzieren, kurze Auswahl im Host prüfen. Nach jedem akzeptierten
Schritt Restfehler neu berechnen. Bestes **verifiziertes** Ergebnis behalten, nicht den letzten
oder besten Rasterkandidaten. Bei Stillstand, Abbruch oder Budgetende zurückspringen oder stoppen.

Die Ablation (RM-050) ist nativ implementiert (`revmesh_core::beam`, nur Messung): ein
begrenzter Beam behält pro Schritt die besten `width` teilweisen Montagen, gerankt nach ihrem
gemessenen Occupancy-`IoU` — bei Breite eins ist er exakt die Greedy-Suche, also deterministisch
in Reihenfolge, Tie-Break und Budget, ohne Regression: Greedy bleibt der Standard. `compare`
berichtet den Zusatz-`IoU` des Beams über Greedy auf demselben Mesh, beide Laufzeiten und die
gemessenen Kosten des Beams (gesampelte Occupancy-Felder, Union-Operationen, gleichzeitig
lebende Feld-Bytes). Auf einem adversariellen L-Teil mit losem Solid im Ausschnitt erklärt der
Skip-L-Zweig des Beams, was die Bounding-Box-Verweigerung der Greedy-Suche als Restmaterial
liegen lässt; auf einem schlichten Quader ist der Zusatznutzen null. Deterministische Reihenfolge,
Obergrenzen und vorhandenes Budget verwenden; kein Host-Aufruf pro Stichprobe oder spekulativem
Vorschlag. Eine Bitmaske mit 131.072 binären Stichproben benötigt 16 KiB; 256 Masken 4 MiB
ohne Unbekannt-Masken, Gewichte, Geometrie, Laufzeitumgebung und Serialisierung.
Tatsächlichen Speicher, Laufzeit und Host-Aufrufe nativ und in WASM messen; Reserve für
sicheren Fallback lassen.

Die adaptiven direkten Querschnitte (RM-046) sind nativ implementiert
(`revmesh_core::sections`, nur Messung): Ebenen in den Weltachsen-Frames, geschnitten auf den
Ereignisleveln (die unterschiedlichen Vertex-Koordinaten entlang der Achse) und je einem
Mittelpunkt dazwischen — auf 512 Level begrenzt; Schleifen exakt aus den
Original-Dreiecksschnitten gefügt (eine offene Kante lässt den Level unbekannt, nie eine
geratene Schleife); Linien und Bögen analytisch pro Schleife gefittet (eine Ecke dreht ≥ 40°,
ein tessellierter Kreis ist ein Bogen); stabile Intervallen per Profilsignatur verfolgt; und
das Repräsentativprofil eines Tracks gegen jedes Level per planarer Boolescher Überlagerung
geprüft — ein `IoU` ohne Raster. Ein 0,2-mm-Spalt zwischen zwei Blöcken ist hier zwei
Schleifen und für die 0,5-mm-Zellen des Occupancy-Scorers unsichtbar. Frames jenseits der
Weltachsen (dominante Ebenen, Zylinderachsen) bleiben Roadmap-12.8-Arbeit.

## 2. Adaptive direkte Querschnitte (RM-046, RM-049, RM-052)

![Schnittverfolgung: Stichproben zwischen geometrischen Ereignissen, stabile Profile und eine Öffnung mit gepaarten Wänden](/feature-search/sections.svg)

Originaldreiecke mit Ebenen in plausiblen Koordinatensystemen schneiden (Weltachsen,
dominante Ebenen, Zylinderachsen). Höhen geometrischer Änderungen und Stichproben dazwischen
verwenden. Konturen schließen, Löcher klassifizieren, Linien/Bögen an Originalschnittpunkten
fitten, Konturen über Höhen verfolgen. Degenerierte Eck-/Kantenschnitte, mehrdeutige Schleifen
und Konturaufteilungen behandeln. Ähnliche Profile legen Extrusion nahe; stetige Profiländerung
Loft, starre Verschiebung Sweep, konzentrische Profile Rotation, gepaarte Innen-/Außenwände
Shell. Ähnliche Pixel sind noch kein editierbares Feature. Bei Shell Wandstärke, Öffnungen und
Bodentiefe aus kohärenten Gegenflächen schätzen; native Shell oder gleichwertigen editierbaren
Plan verifizieren.

Rotation wird nativ gemessen (`revmesh_core::revolve`, RM-052, nur Messung): entlang jeder
Weltachse wird jeder durchgehende Lauf von Ebenen, deren Querschnitte ein Kreis sind — oder ein
Kreis um eine koaxiale Bohrungskreis — eine typisierte Hypothese. Das Radiusprofil ist
stückweise linear zwischen Ereignissen, verankert über die Radius-Cluster der Mesh-Vertices an
jedem Ereignis (der Deckelring, die zwei Ringe einer Stufe) und geprüft gegen jede gesampelte
Ebene; die beste Gerade mit der kleinsten Steigung entscheidet die Seite einer Stufe. Der native
Rebuild (`synth::revolve`, mit bit-exakter Naht) wird gegen das Mesh durch den Occupancy-Scorer
bewertet — Evidenz, nie Akzeptanz, und ohne gestuften Host-Rebuild `unchecked`. Das
Revolve-Feature schreiben, gekrümmte Sweep-Pfade und mehrschnittige Lofts bleiben in RM-052 offen.

Schalen und dünne Wände werden inzwischen nativ gemessen (`revmesh_core::shell`, RM-049, nur
Messung): `shell_hypotheses` liest das Teil ereignisbewusst aus den adaptiven Schnitten neu —
jeder stabile Track, dessen einzelne Kavität die konstante Innenverschiebung seiner Kontur ist
(Kanten-interne Stichproben, deren rechtwinkliger Projektionsfuß in einer gegenüberliegenden
Kante liegt, innerhalb einer Toleranz; Ecknahe Stichproben liegen in einer echten Verschiebung
diagonal und werden übersprungen), wird eine typisierte Hypothese: die gemessene Wandstärke, welche Enden offen sind (die
Kavität reicht dort bis ans Materialende) und der gleichwertige editierbare Plan — je geschlossenem
Ende eine Bodenplatte plus der Ring, jedes Stück eine typisierte Extrusionsvorschlag, geprüft über
den eigenen Profilvergleich pro Ebene und bewertet gegen das Mesh durch den Occupancy-Scorer. Der
Plan ist Evidenz, nie Akzeptanz: ohne gestuften Host-Rebuild zählt der Outcome-Contract ihn
`unchecked`. Jede Hypothese bleibt auf ihrer eigenen durchgehenden Materialregion (zwei getrennte
Rohre sind zwei Schalen, nie ein Intervall über die Lücke) und matcht Profile über geometrische
Identität statt Fläche (eine 996×996-Kavität in einer 1000×1000-Kontur ist die Kontur, nie die
Kavität). Wände unter einer vom Aufrufer gewählten Mindeststärke benennt `thin_walls` als
negative Evidenz statt einer Hypothese; eine ungleichmäßige Kavität oder eine Insel in der Kavität
lehnt die Hypothese ab — Restmaterial, keine Schale. Der achsenausgerichtete Ebenenregions-Detektor
(RM-027) bleibt als Surface-IR-Schicht; die Hypothesen-Schicht misst zusätzlich Verschiebungspaare,
die der Ebenendetektor nicht sehen kann (etwa eine Schale mit abgerundeten Achteck-Ecken). Die
Wand- und Boden-Editierungen an einem neu aufgebauten Host-Design und die Plugin-Anbindung
bleiben in RM-049 offen.

### Exploratives Ergebnis auf realen Teilen

[Reproduzierbares Skript, gepinnte Eingaben und Rohdaten](https://github.com/stritti/revmesh/tree/main/research/section-probe)
(20.12.2026): sieben SHA-256-geprüfte Meshes des historischen Holdouts, Raster 256 × 256 auf
128 Ebenen pro Weltachse. Abwechselnde Ebenen für Fit und Validierung. Fit-Ebenen in aufeinander
folgende Intervalle mit beobachteten Medoid-Profilen zerlegen, IoU auf den Zwischenebenen messen.
Beste Achse pro Profilanzahl anhand der Validierungswerte ausgewählt.

| Reales Modell | IoU 1 Profil | 4 Profile | 8 Profile |
|---|---:|---:|---:|
| Pillendose | 75,82% | 94,38% | 97,00% |
| Meta Quest Linsenabdeckung | 64,35% | 93,61% | 96,90% |
| Küchenfolienhalter | 70,39% | 91,30% | 98,70% |
| Schreibtischorganizer | 61,48% | 80,93% | 94,94% |
| Prusa MINI LCD-Rückwand | 75,33% | 84,80% | 92,12% |
| Gridfinity Box lite | 71,17% | 64,02% | 63,61% |
| Eibos Trocknerstopfen (Kontrolle) | 54,38% | 97,71% | 98,18% |

Hinweis auf mögliche Zerlegungen, kein rekonstruiertes CAD und keine höhere Konvertierungsquote.
Das Volumen des Eingangsrasters auf der besten Acht-Profil-Achse weicht vom vorzeichenbehafteten
Meshvolumen beim Schreibtischorganizer um +6,32% und bei Gridfinity um −23,97% ab; dünne
Wände sind besonders anfällig für Aliasing und Orientierungseffekte. Weder mehr Profile noch
höhere IoU garantieren bessere Topologie, Genauigkeit oder Editierbarkeit. Nächster Versuch:
direkte analytische Schnitte, adaptive Stichproben und unabhängige Geometrieprüfungen. Kein
Host-Rebuild und keine Parameteränderungen in diesem Experiment.

## 3. Was gilt als Erfolg? (RM-048)

Vollständiges CAD bleibt das Ziel; eine nützliche verifizierte Teilrekonstruktion ist ebenfalls
wertvoll. Die Ergebnisklassen sind der Contract `revmesh.outcome/2`
(`crates/revmesh-core/src/outcome.rs`, Roadmap 12.4): eine Klassifikation dessen, was ein Import
erzeugt hat, zusammen mit der Evidenz, auf der sie beruht — im `details` des Reports und in der
Corpus-Abrechnung. Eine Klasse wird nur behauptet, wenn ihre erforderliche Evidenz gemessen wurde;
alles Unverifizierte ist `unchecked`, nie ein schwächerer Erfolg:

| Ergebnis | Erforderliche Evidenz | Zählung |
|---|---|---|
| Vollständig parametrisch | Tatsächlicher Host-Rebuild, bestehende beidseitige Flächen- und 1%-Volumengrenzen, Topologie und repräsentative Feature-Edits | Vollständig |
| Vollständiger Hybrid | Gleiche Ganzteilprüfungen, gültiger meshbasierter Rest, editierbare unterstützte Features, gekennzeichnete nichtparametrische Bereiche und Editiergrenzen | Teilweise |
| Lokales/Referenz-Teilergebnis | Host-Rebuild lokaler Features, unabhängige lokale Genauigkeits- und Edittests, unveränderte Quelle als gekennzeichnete Referenz; kein Doppelmaterial im Ergebnis-Solid | Teilweise, eigener Subtyp |
| Opt-in-Approximation | Fehlende Geometrie und Abweichung ausdrücklich angegeben, Nutzerentscheidung; keine implizite Gleichwertigkeit mit Original | Separat, standardmäßig kein verifizierter Erfolg |
| Mesh / fehlgeschlagen / ungeprüft | Quelle erhalten (oder nach aktueller Importpolitik ausdrücklich ungeprüft); kein destruktiver Ersatz | Kein verifizierter Erfolg |

Bei einem lokalen Referenzergebnis darf das Originalmesh als eigene Referenz bleiben, nicht
als zweiter überlappender Fertigungskörper. Eine meshbasierte Boolean-Operation nur akzeptieren,
wenn sie tatsächlich rebuildet und die Ganzteilprüfungen besteht. Keine Lücken stillschweigend
füllen und keinen vereinfachten Kern als vollständiges Modell ausgeben. Der bestehende
Plug-Hybrid und der optionale approximierte Kern sind unterschiedliche Pfade:
[Erkennung](/de/guide/recognition).

Flächenanteil S = A(editierbare, gestützte Quelloberfläche) / A(gesamte Quelloberfläche)
mit flächengewichteten Quellstichproben, Toleranz und lokaler Rückrichtungsprüfung messen.
Meshbasierte Schnitte, erfundene Flächen und Referenzkopien aus dem Zähler ausschließen.
Der Nenner bleibt die gesamte Quelle; unbekannte Flächen separat berichten.
Mittelwert pro Teil und flächengewichteten Anteil neben vollständigen und teilweisen Ergebnissen,
lokalen Feature-Edits, beidseitigen Abweichungen, Topologie, Laufzeit, Peak-Heap und
Fallback-Gründen berichten. Größeres S rechtfertigt keinen Genauigkeitsfehler. Vorhandene
Surface-/Core-Share-Messung bildet die Grundlage, beweist aber keine Editierbarkeit.

## 4. Experimentelle Vergleiche (RM-051, RM-052)

Das Vergleichsprotokoll steht ([research/external-references.md](https://github.com/stritti/revmesh/blob/main/research/external-references.md)):
der identische Fixture-Track (`cargo xtask fixtures` — zwölf Teile generierten CADs mit
bekannten Abmessungen und je einer Edit-Aufgabe, rotierte und tessellierte Varianten,
Dünnwand-Negativfälle; Manifest `research/reference-fixtures.json`, generiert, CI-geprüft) und
der gemessene Lauf (`scripts/reference-bench.py` — Wandzeit, Exit-Status und die Ausgabevolume
gegen den Sollwert je Teil, Negativfälle separat gezählt; Schema `revmesh.reference-results/1`).
Die Werkzeuge bleiben extern und pro Lauf gepinnt; nichts wird vendoriert.

| Ansatz | Was testen? | Grenze |
|---|---|---|
| [CADFit-Paper](https://proceedings.mlr.press/v306/nehme26a.html) / [Code](https://github.com/ghadinehme/CADFit) | Iterativer geometriebewerteter Fit von CAD-Programmen; Vorschläge und Suche vergleichen | Externe Forschung; Repo CC BY-NC-4.0, Patenthinweis; keine Codeportierung ohne Freigabe |
| [StepCAD-Paper](https://arxiv.org/abs/2610.03799) / [Code](https://github.com/ghadinehme/StepCAD) | Geometriegeleitete sequenzielle gelernte Vorschläge gegen deterministische Suche | Nur extern; Code und Gewichte getrennt prüfen |
| [MeshToFeatures](https://github.com/MasoudMiM/MeshToFeatures) / [Paper](https://doi.org/10.3390/app14146183) | Feature- und Schnittextraktion als Referenz | Code LGPL-2.1-or-later; Integrationspflichten prüfen |
| [Reeb-Graphen und Cylinder Maps](https://vgl.csa.iisc.ac.in/pdf/pub/ReebGraphsCylinderMapsSOCG2010.pdf) | Globale Konturverknüpfung und Split-/Merge-Topologie | Algorithmische Inspiration, kein fertiger CAD-Writer |
| [ARCADE](https://huggingface.co/datasets/DeCoDELab/ARCADE) | Evaluationskorpus für CAD-Programm-Rekonstruktion | Daten- und Modellrechte vor Download/Weitergabe prüfen |

Bestehenden Korpus und Ablationen behalten, generiertes CAD mit bekannten Abmessungen sowie
gedrehte, anders tessellierte und dünnwandige Negativfälle nutzen und neuen versiegelten Holdout
anlegen: `corpus/sealed-holdout.json`, blind aus sechs neuen Suchen gepickt und nur als
Aggregat berichtet (`python3 scripts/corpus.py sealed`, der CI-Corpus-Job misst ihn bei jedem
Lauf). Die sieben untersuchten Holdout-Teile sind nicht mehr blind; für Regression verwenden,
nicht als unverzerrten Generalisierungsnachweis. Vergleich mit demselben Host, Geometriegrenzen und
Editieraufgaben. KI, externe Solver und Training sind keine Voraussetzung für das Rust/WASM-Plugin.
Die [Roadmap](/de/guide/roadmap) ist die Prioritätsquelle, das
[Backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
definiert Implementierungsgates.
