# Allgemeine Konvertierungskonzepte

Eine Literaturrecherche (2026-12-11) zu den klassischen Geometrie-Algorithmen, die revmesh's
Erkennung **allgemein** machen können — so dass sie auf möglichst vielen echten Teilen greift,
statt pro Korpus-Teil eine weitere Regel zu bekommen. Sie ergänzt die Quellen, die schon unter
[Vergleichbare Werkzeuge](/de/guide/comparison#research-and-literature) stehen (Efficient RANSAC,
Sunil & Pande, Point2Cyl, ComplexGen, die neuronalen Fitter und die Datensätze), und macht daraus
Roadmap-[Punkt 11](/de/guide/roadmap) und die Backlog-Pakete RM-033 bis RM-040.

Nichts davon ist schon umgesetzt oder gemessen. Jedes Konzept ist eine Hypothese, wo sich die
Quote bewegen lässt; angenommen wird es erst, wenn sich die Zahlen des **Holdout-Sets**
(`corpus/printables-holdout.json`, dessen Teile beim Tunen nie angesehen werden) bewegen, nicht nur
die des typischen Sets.

## Wo die Erkennung steht

In v0.11.0 (main `6dd3a4e`, 2026-12-15) konvertiert das typische Printables-Set 7 von 45 Teilen und das Holdout-Set 3 von 50 (plus 1 teilweise).
Im Holdout-Set bleibt der Combined-Erkenner hier stehen (weiteste Stufe,
[Korpus-Notizen](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md)):

| Blocker | Holdout-Teile | Bedeutung |
|---|---|---|
| `faces.curved_surface` | 15 | nach den Kantenbändern bleibt eine gekrümmte Fläche — große Rundungen, Kugeln, Tori, Rotations- oder Freiformflächen |
| `cuts.inside` | 11 | eine Fläche liegt innerhalb des Schnitts der Umrisse — eine Tasche, eine Stufe oder eine Rippe, die der Schnitt von Extrusionen nicht erklärt |
| `silhouettes.too_many_edges` | 5 | die Vereinigung der projizierten Dreiecke hat mehr als 4.096 offene Kanten (`combined/silhouette.rs`), meist fein tesselierte Kurven |
| `edge_bands.edge_band` | 4 | ein Rundungs- oder Fasenband entlang einer Kante, das die Kantenband-Prüfung nicht lesen kann |
| `silhouettes.silhouette_self_touching` | 3 | der projizierte Umriss berührt sich selbst |
| `faces.tilted` | 3 | eine schräge Ebene |

Die Erkenner sind heute eine Kette spezialisierter Leser (Platte, Prisma, Stapel, Combined), jeder
exakt-oder-nichts. Jeder erklärt eine Familie gut; ein Teil, das Familien mischt oder ein Merkmal
trägt, das keiner kennt, fällt durch alle durch. Die Konzepte unten ersetzen „noch ein Leser“ durch
Mechanismen, die ein beliebiges Teil in Stücke **zerlegen**, die die vorhandenen Leser schon können.

## Was SolidCraft ausdrücken kann

Die frühere Obergrenze („keine Freiformflächen, keine Formschräge und keine Drehung im gepinnten
Format“, [Korpus-Notizen](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md))
stimmt nur noch teilweise:

- Seit dem Upgrade auf das Designformat `solidcraft/84` (PR #251) hat eine Extrusion
  `extent.taper` (Formschräge), und ein `move` kann einen Körper drehen (`rotate_axis` + `angle`);
  die Platzierungsprobe misst unter SolidCraft 0.62.0 eine echte Drehung.
- Das Dokumentmodell von SolidCraft 0.62.0 (`crates/doc/src/document.rs` am Tag `v0.62.0`) kennt
  außerdem `Revolve`, `Loft`, `Sweep`, `Shell`, `Draft`, `Mirror`, `Sphere`, `Torus`, `Cone`,
  `Dome`, `Rib`, `ConstructionPlane` und Skizzen auf eigenen, versetzten oder platzierten Ebenen.
  revmesh schreibt davon bisher nur den Kegel; jedes braucht vor der Nutzung eine
  Fähigkeitsprobe (RM-007, neu RM-040).
- Was weiterhin fehlt, ist ein **Freiformflächen**-Feature aus Punkten (eine NURBS-Fläche).
  Organische Übergänge — die großen, von Hand geformten Rundungen von Clips und Spulenhaltern —
  bleiben daher Mesh oder partieller Schnitt, egal was der Erkenner tut.

Das Vokabular ist also für Rundungen, Kugeln, Tori, Drehteile, Formschrägen und schräge Teile
nicht mehr die harte Grenze. Die Grenze ist, sie allgemein zu erkennen.

## Die Konzepte

### A. Ein Teil durch Abziehen erklären: Volumenzerlegung

**Idee.** Statt zu verlangen, dass das Teil ein Schnitt von Extrusionen ist, nimmt man die
einfachste umhüllende Form, die die Erkenner verstehen (den Schnitt der extrudierten Silhouetten,
den revmesh schon berechnet, oder die konvexe Hülle), und erkennt die **Differenz** — das entfernte
Material — als eine Menge von Schnitten. Jedes entfernte Volumen wird rekursiv mit denselben Lesern
erkannt. Das ist die klassische *Alternating Sum of Volumes* (ASV, Woo 1982; Tang & Woo 1991; mit
Partitionierung Kim 1992) und die *zellbasierte Volumenzerlegung* (Sakurai 1995; Woo 2003): das
umhüllende Volumen an den Ebenen (bei gekrümmten Teilen den Quadriken) der eigenen Flächen in Zellen
teilen, jede Zelle per Punkttest als innen oder außen einstufen und Außenzellen zu maximalen
Abtragsvolumen mit Zugriffsrichtung zusammenfassen.

**Warum allgemein.** Tasche, Stufe, seitlicher Schlitz, Lücke zwischen Rippen und Mutterfalle sind
alle „eine Zellgruppe außerhalb des Teils, aber innerhalb der Hülle“. Es braucht keine Regel pro
Merkmal: ein Abtragsvolumen, das ein Prisma entlang einer Achse ist, ist eine `cut`-Extrusion; eines,
das keins ist, wird weiter geteilt oder bleibt ein partieller Schnitt.

**revmesh.** Greift direkt `cuts.inside` (10 Holdout-Teile) und `cuts.too_many_inside` an. Für
achsparallele ebene Flächen ist die Zellanordnung exakt und billig (ein Gitter der verschiedenen
Flächenhöhen je Achse, wie die Flächenebenen der Platte schon sind); Zylinder ergänzen
kreisförmige Zellen. Nutzt das Surface-IR (RM-009) für die Flächenebenen. Ergebnis ist ein
`ModelPlan` aus einer Basis-Extrusion plus geordneten Schnitten — das schreiben die vorhandenen
Writer schon.

**Grenzen.** Die Zahl der Zellen wächst mit dem Produkt der Flächenhöhen; begrenzen (RM-004-Budget)
und zurückfallen. Abtragsvolumen, die keine Prismen sind (Wände mit Formschräge), brauchen die
Schräge aus Konzept C oder bleiben partiell.

### B. Erst die Übergänge entfernen, dann den scharfen Kern erkennen

**Idee.** Verrundungen machen die meisten Druckteile „gekrümmt“. Blend-Erkennung und -Unterdrückung
(Zhu & Menq 2002; die Blend-Erkennung von Venkataraman & Sohoni, 2001 patentiert und abgelaufen;
die Rolling-Ball-Radiusverfahren von Kós, Martin & Várady 2000) finden Flächen, die
Rolling-Ball-Übergänge mit konstantem Radius sind — ein Zylinderstreifen zwischen zwei Ebenen, ein
Torusstreifen um einen Bogen, eine Kugelecke, wo drei zusammenkommen — an ihrer Krümmung (eine
Hauptkrümmung 1/r, die andere 0 oder konstant) und ihrer Nachbarschaft (tangential zu beiden
Nachbarn). Entfernt man sie und verlängert die Nachbarflächen, bis sie sich schneiden, entsteht der
**scharfe Kern**; der Kern geht durch die normalen Erkenner, und jede Übergangskette wird als
`fillet` (oder `chamfer`) auf der Kante des Kerns mit dem gemessenen Radius zurückgeschrieben.

**Warum allgemein.** Eine Regel — „ein tangentialer Streifen mit konstantem Radius zwischen zwei
erkannten Flächen ist eine Verrundung“ — deckt obere Kanten, untere Kanten, senkrechte Ecken,
Stufenkanten und Innenecken jedes Umrisses auf einmal ab, wo revmesh heute je Kantenart einen
eigenen Leser hat (`top_fillet_fit`, Kantenbänder, Eckrundungen). Die 8.4-Arbeit hat das Muster an
Einzelfällen bewiesen; das hier verallgemeinert es.

**revmesh.** Greift `faces.curved_surface` (17) an, wo der gekrümmte Rest ein Übergang ist (die
Korpus-Notizen nennen Torus- und Kugelübergänge häufig), und `edge_bands`. Der partielle Pfad (8.2,
RM-021) schreibt bei späten Ablehnungen schon einen „scharfen Kern“; das hier macht den Kern zum
Hauptpfad. Das Volumen-Gate bleibt: neu gebauter Kern minus Verrundungen muss innerhalb von 1 % zum
Mesh passen.

**Grenzen.** Übergänge mit variablem Radius oder Setback und Übergänge, deren Nachbarn sich nicht
innerhalb des Teils treffen, bleiben Mesh. SolidCraft's Fillet muss die Kette nachbauen können
(Rebuild-Prüfung in `cargo xtask check`).

### C. Jede gekrümmte Fläche nach ihrer Bewegung einordnen: kinematische Flächen

**Idee.** Die Liniengeometrie (Pottmann & Randrup 1998; Hofer, Odehnal, Pottmann, Steiner & Wallner
2005) behandelt jeden Flächenpunkt mit seiner Normalen als Linienelement. Die Normalen einer
Rotationsfläche treffen alle eine Achse, die eines Zylinders oder einer allgemeinen Extrusion stehen
alle senkrecht auf einer Richtung, die einer Kugel treffen einen Punkt, die einer Schraubfläche
(eines Gewindes) bilden einen linearen Komplex. Jedes davon ist ein **kleines Eigenwertproblem** auf
den (Punkt, Normale)-Paaren der Facetten — geschlossen lösbar, deterministisch, ohne RANSAC — und
liefert die Achse oder Richtung samt Residuum. Lukács, Martin & Marshall 1998 liefern die
„treue“ Kleinste-Quadrate-Verfeinerung für Kugeln, Zylinder, Kegel und Tori.

**Warum allgemein.** Es findet eine Extrusionsrichtung oder Drehachse, die **nicht** X, Y oder Z ist,
ohne Kandidaten durchzuprobieren, und unterscheidet in einem Test einen gedrehten Zapfen von einem
Torusübergang und von einer Freiformfläche. RM-017 benennt schon die Art des Rests; das hier
liefert die Achse, die ein `revolve`, ein gedrehtes `move` oder eine Skizze auf einer
Konstruktionsebene braucht.

**revmesh.** Greift `faces.curved_surface` an, wo das Teil ein Drehteil ist (Knöpfe, Spulen,
Stopfen, Kappen — häufig in den Holdout-Suchen „plug“, „cover“, „handle“), und `faces.tilted`
(eine Extrusion entlang einer schrägen Richtung wird eine Skizze auf einer platzierten Ebene, oder
das Teil wird per `move` gedreht). Braucht Proben für `Revolve` und platzierte Ebenen (RM-040).
Gibt außerdem RM-011 (Ausrichtungshypothesen) eine robuste Quelle: die Extrusionsrichtung ist die
Nullrichtung der Normalenwolke.

**Grenzen.** Facettennormalen grober Tesselierungen sind verrauscht; für die Hypothese die
flächengewichteten Facettennormalen nehmen und vor der Annahme auf den Ecken nachfitten (wie
`docs/architecture.md` verlangt).

### D. Silhouetten aus Konturkanten, Kurven aus Linien-/Bogen-Segmentierung

**Idee.** Die Silhouette eines Meshs entlang einer Richtung wird von seinem *Konturgenerator*
begrenzt: den Kanten zwischen einer Facette, die zur Richtung zeigt, und einer, die wegzeigt, plus
den dazu parallelen Wänden. Projiziert man nur diese Kanten und löst ihre Anordnung mit einer
robusten 2D-Boolesche-Operation auf (Sweep-Line-Algorithmus von Martínez, Rueda & Feito 2009/2013;
reine Rust-Umsetzungen wie `i_overlay`, MIT), ist das linear in der Kontur, statt jedes projizierte
Dreieck zu vereinigen. Die entstehenden Polylinien werden dann in Linien und Bögen segmentiert
(Rosin & West 1995, nichtparametrische Linien-/Bogen-Segmentierung), so dass eine fein tesselierte
runde Seite ein Bogen wird statt hunderter Kanten.

**Warum allgemein.** Die Kantenzahl hängt dann von der Form ab, nicht von der Tesselierung des
Exporters — jedes Teil mit runden Seiten profitiert, nicht eines.

**revmesh.** Greift direkt `silhouettes.too_many_edges` (10 Holdout-Teile) an und macht
`silhouette_open` unwahrscheinlicher (Lücken zwischen projizierten Dreiecken verschwinden, wenn nur
Konturkanten genutzt werden). revmesh fittet schon Bögen und Splines auf Umrisse (`outline_shape`,
`plate/spline.rs`); das hier zieht den Fit vor die Kantengrenze. `i_overlay` muss `cargo deny` und
das Wasm-Größenbudget bestehen.

**Grenzen.** Eine wirklich offene Silhouette (Spiel bei Print-in-Place) muss weiter abgelehnt werden;
das Volumen-Gate bleibt der Richter.

### E. Eine Segmentierung für alle Leser: variationelles und Multi-Modell-Fitting

**Idee.** Variational Shape Approximation (Cohen-Steiner, Alliez & Desbrun 2004) teilt ein Mesh per
Lloyd-Iteration in Proxies; die hybride Variante (Wu & Kobbelt 2005) nutzt Ebenen, Kugeln, Zylinder
und Rolling-Ball-Übergänge als Proxies, und hierarchisches Fitting (Attene, Falcidieno & Spagnuolo
2006) fasst Facettengruppen von unten nach oben nach dem bestpassenden Primitiv zusammen.
Multi-Modell-Fitting (PEARL, Isack & Boykov 2012; Progressive-X, Barath & Matas 2019) beschriftet
alle Facetten auf einmal mit einer Energie, die Residuum, Zahl der Labels und Grenzlänge bestraft,
statt gierig ein Modell nach dem anderen per RANSAC. Benkő & Várady 2004 beschreiben dasselbe für
technische Teile, mit Übergängen als eigener Klasse.

**Warum allgemein.** Jeder Leser leitet heute Flächen, Wände und Bänder mit eigenen Schwellen aus
Facetten ab; eine gemeinsame, vollständige Segmentierung (jede Facette genau einem Primitiv mit
Residuum zugeordnet) lässt A, B und C auf Flächen statt Facetten arbeiten und macht „was übrig
bleibt“ für den Bericht explizit.

**revmesh.** Erweitert das Surface-IR (RM-009: Ebenen und Zylinder) um Kugeln, Kegel, Tori und
Übergänge, mit Nachbarschaft (RM-015). Deterministisch: Lloyd-Iteration aus festen Startwerten,
Energieminimierung mit fester Label-Reihenfolge. Ein Minimum-Description-Length-Score (Residuum +
Modellzahl) wählt zwischen Erklärungen — die „Kandidatenauswahl“ von RM-020 auf Flächenebene.

### F. Konstruktionsabsicht: globale Beziehungen, Symmetrie und Regelmäßigkeit

**Idee.** GlobFit (Li et al. 2011) erkennt globale Beziehungen zwischen gefitteten Primitiven —
parallel, orthogonal, koaxial, koplanar, gleicher Radius, gleiche Länge — und fittet unter diesen
neu; Benkő et al. 2002 (Constrained Fitting) und Langbein, Marshall & Martin 2004 (konsistente
Constraint-Auswahl, „Beautification“) wählen eine widerspruchsfreie Teilmenge. Partielle
Symmetrieerkennung (Mitra, Guibas & Pauly 2006) und strukturelle Regelmäßigkeit (Pauly et al. 2008)
finden Spiegelebenen und wiederholte Elemente.

**Warum allgemein.** Das bewegt die Quote nicht, macht ein konvertiertes Teil aber erst
bearbeitenswert: eine Spiegelebene wird ein `Mirror`-Feature, eine wiederholte Tasche ein
`pattern`, gleiche Radien ein Parameter. Es stabilisiert auch die Erkennung: das Einrasten auf
erkannte Beziehungen entfernt das Float-Rauschen, das heute exakte Gates auslöst (die um 2e-4
geneigten Facetten in den Prusa-Teilen).

**revmesh.** RM-018 (Konstruktionsabsicht-Constraints) und Roadmap 8.1 (Positionen als Ausdrücke)
bekommen einen systematischen Beziehungsdetektor. `Mirror` braucht eine Probe (RM-040).

### G. Begrenzte Suche über Boolesche Kombinationen

**Idee.** Die B-Rep-zu-CSG-Konvertierung (Shapiro & Vossler 1993; Buchele & Crawford 2004) baut
einen CSG-Ausdruck aus den Halbräumen der eigenen Flächen und ergänzt trennende Halbräume, wo die
Flächen allein Zellen nicht unterscheiden. InverseCSG (Du et al. 2018) und Szalinski (Nandi et al.
2020) suchen ein kompaktes Programm — mit Schleifen und Mustern — über erkannte Primitive und prüfen
es gegen das Mesh. Fayolle & Friedrich (2023) geben einen Überblick über die ganze Familie.

**Warum allgemein.** Das ist die formale Fassung von A: aus den Flächen gibt es immer einen
korrekten CSG-Baum (Shapiro & Vossler) — offen ist nur, wie kompakt und bearbeitbar er ist. Eine
begrenzte Suche über wenige Kandidatenbäume, jeder per Volumen- und Flächen-Gate geprüft und nach
Feature-Zahl und Residuum bewertet, ersetzt die handgeordneten Leser-Versuche.

**revmesh.** Kandidatenauswahl (RM-020) mit dem RM-004-Budget. Kein SMT-Solver in der Sandbox:
eine gierige oder Beam-Suche über höchstens einige Dutzend Kandidaten, jeder mit den vorhandenen
Innen/Außen-Tests geprüft.

### H. Gelernte Verfahren, nur außerhalb der Sandbox

Neuere gelernte Rekonstruktoren — CAD-SIGNet (Khan et al., CVPR 2024: Punktwolke zu
Sketch-Extrude-Sequenzen), cadrille (2025: multimodale CAD-Rekonstruktion mit Reinforcement
Learning), FilletRec (2025: Graphnetz zur Verrundungserkennung auf B-Reps) — brauchen weiterhin
GPU und Python. Wie bei den Verfahren unter [Vergleichbare Werkzeuge](/de/guide/comparison) ist nur
ihre Ausgabedarstellung übertragbar; sie können optionale externe Vorschlaggeber für typisierte
Pläne sein (Roadmap 10.8, RM-031/032), nie Teil des Plugins.

### I. Ergänzungen aus einer externen Analyse (2026-12-17)

Eine externe Forschungsanalyse schlug sieben Richtungen vor; gegen revmeshs eigene Messungen
geprüft ([Research-Notiz](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md)),
ist das meiste schon da: globales Multi-Primitiv-Fitting ist E (Graph-Cut RANSAC, Barath & Matas,
ist das Geschwister von Progressive-X mit lokaler Optimierung), Feature-Unterdrückung ist B
(FR-CSG, Chen et al. 2025, wendet sie auf B-Rep-Eingaben an, nicht auf Meshes), der Constraint-Graph
ist F (mit Mu et al. 2024 als weiterem Regelmäßigkeitsverfahren), und direktes Fitten von
Skizzenprimitiven ist D's Linien-/Bogen-Segmentierung (Point2Primitive, Ma et al. 2025, ist gelernt).
Neu sind zwei Dinge:

- **Residuengetriebene Stückverteilung** (PS-CAD, Yang et al. 2024, als Steuerschleife ohne sein
  Netz): die Abtragsstücke aus A werden jedem vorhandenen Leser angeboten — Drehteil,
  Ring-Übergänge, Platte, kinematische Klassen —, nicht nur den Schnitt-Lesern, und das Residuum wird
  nach jedem übernommenen Stück neu berechnet. Eine Fortsetzung von A (RM-041, Roadmap 11.9), die
  vor dem Bau gemessen wird.
- **Parametrischer Flächenanteil und Ablation** (RM-042, Roadmap 11.10): der Anteil der Oberfläche
  eines Teils, der parametrisch geschrieben wird, neben der Rate, und jeder Mechanismus einzeln
  gemessen — so wird Arbeit an Teilen sichtbar, die noch nicht kippen, und ein Mechanismus, der nur
  Zeit kostet, fällt auf.

Defektanalyse mit Persistent Homology (Chen & Lin 2025, RM-043) und differenzierbare CSG (Liu et al.
2024, RM-044) bleiben P2-Forschung: kein Korpusteil scheitert an einem Mesh-Defekt, und die Sandbox
hat keinen Gradienten-Optimierer.

## Zuordnung zu Blockern, Host-Features und Roadmap

| Konzept | Hauptblocker | SolidCraft-Features, die es schreibt | Neues / erweitertes Paket | Roadmap |
|---|---|---|---|---|
| A Volumenzerlegung | `cuts.inside`, `too_many_inside` | Extrude, Cut, Pattern | RM-033 | 11.3 |
| B Übergänge unterdrücken, scharfer Kern | `curved_surface` (Übergänge), `edge_bands` | Fillet, Chamfer | RM-034 | 11.4 |
| C kinematische Flächen | `curved_surface` (Drehteile), `tilted` | Revolve, gedrehtes Move, Skizze auf platzierter Ebene, Sphere, Torus, Cone | RM-035 | 11.5 |
| D Kontur-Silhouetten, Linien-/Bogen-Segmentierung | `too_many_edges`, `silhouette_open` | Skizzenbögen | RM-036 | 11.2 |
| E variationelle / Multi-Modell-Segmentierung | alle (Fundament) | — | RM-037 (erweitert RM-009/014/015) | 11.6 |
| F Beziehungen, Symmetrie, Regelmäßigkeit | Bearbeitbarkeit | Mirror, Pattern, Constraints | RM-038 (erweitert RM-018) | 11.7 |
| G begrenzte CSG-Suche | Reihenfolge der Versuche | — | RM-039 (erweitert RM-020) | 11.8 |
| Host-Feature-Proben | Voraussetzung für B, C, F | Revolve, Draft, Mirror, Sphere, Torus, Shell, platzierte Ebenen | RM-040 (erweitert RM-007) | 11.1 |
| H gelernte Vorschlaggeber | — | — | RM-031/032 | 10.8 |
| I residuengetriebene Stückverteilung | `cuts.inside`-Stücke, die kein Schnitt-Leser nimmt | jedes geschriebene Feature | RM-041 (erweitert RM-033) | 11.9 |
| I Flächenanteil, Ablation | Messung | — | RM-042 | 11.10 |
| I Persistent Homology, differenzierbare CSG | Scans (keine im Korpus) | — | RM-043, RM-044 | P2 |

Empfohlene Reihenfolge: zuerst die Proben (11.1), weil sie billig sind und entscheiden, was C und F
schreiben dürfen; dann D (11.2), die kleinste in sich geschlossene Änderung gegen einen gemessenen
Blocker; dann A (11.3) und B (11.4), die beiden größten Hebel; C (11.5), sobald Revolve geprobt ist.
E wächst darunter Stück für Stück statt als ein Umbau. Alle Arbeit hält die harten Regeln ein:
deterministisch, exakt-oder-nichts mit 1-%-Volumen-Gate und Rebuild-Prüfung, Mesh-Fallback, keine
Sonderfälle pro Teil, und die Holdout-Zahlen als Erfolgsmaß.

## Quellen

Titel im Original.

| Source | Venue | Link |
|---|---|---|
| Várady, Martin, Cox: Reverse engineering of geometric models — an introduction | Computer-Aided Design 29(4), 1997 | [ORCA](https://orca.cardiff.ac.uk/48124) |
| Benkő, Martin, Várady: Algorithms for reverse engineering boundary representation models | Computer-Aided Design 33(11), 2001 | [PDF](https://orca.cardiff.ac.uk/1811/1/REalgorithms.pdf) |
| Benkő, Várady: Segmentation methods for smooth point regions of conventional engineering objects | Computer-Aided Design 36(6), 2004 | [record](https://scilit.com/publications/9d1cd2853f67d93b68f6c5d54b713ab5) |
| Sakurai: Volume decomposition and feature recognition, Part 1 — polyhedral objects | Computer-Aided Design 27(11), 1995 | [record](https://scilit.com/publications/78f91d38c27a5a0261ea54c04654f9ef) |
| Woo: Fast cell-based decomposition and applications to solid modeling | Computer-Aided Design 35(11), 2003 | [record](https://www.bohrium.com/paper-details/fast-cell-based-decomposition-and-applications-to-solid-modeling/812430936921604096-2539) |
| Tang, Woo: Algorithmic aspects of alternating sum of volumes, Part 1 | Computer-Aided Design 23(5), 1991 | [record](https://deepblue.lib.umich.edu/items/86ec39b6-d3a6-480c-957a-6e916f3c7965) |
| Vandenbrande, Requicha: Spatial reasoning for the automatic recognition of machinable features in solid models (hint-based) | IEEE PAMI 15(12), 1993 | [record](https://manuscript.isc.ac/Inventory/49/993920.htm) |
| Zhu, Menq: B-rep model simplification by automatic fillet/round suppressing for efficient automatic feature recognition | Computer-Aided Design 34(2), 2002 | [record](https://acnpsearch.tweb-dev.unibo.it/singlejournalindex/86788215) |
| Kós, Martin, Várady: Methods to recover constant radius rolling ball blends in reverse engineering | Computer Aided Geometric Design 17(2), 2000 | [PDF](https://orca.cardiff.ac.uk/13565/1/blend%20radius.pdf) |
| Venkataraman, Sohoni et al.: Method for recognizing blends in solid models (US 6,760,038, filed 2001, expired) | patent | [Google Patents](https://patents.google.com/patent/US6760038) |
| Pottmann, Randrup: Rotational and helical surface approximation for reverse engineering | Computing 60(4), 1998 | [record](https://orbit.dtu.dk/en/publications/rotational-and-helical-surface-approximation-for-reverse-engineer/) |
| Hofer, Odehnal, Pottmann, Steiner, Wallner: 3D shape recognition and reconstruction based on line element geometry | ICCV 2005 | [project](https://www.geometrie.tuwien.ac.at/ig/publications/oldpub/2005/hopsw_line_05/hopsw_line_05.html) |
| Lukács, Martin, Marshall: Faithful least-squares fitting of spheres, cylinders, cones and tori for reliable segmentation | ECCV 1998 | [DOI](https://doi.org/10.1007/BFb0055697) |
| Rosin, West: Nonparametric segmentation of curves into various representations | IEEE PAMI 17(12), 1995 | [record](https://www.scilit.net/publications/2b82f3c94cb5b0d71e55dafff3a2bfe3) |
| Martínez, Rueda, Feito: A new algorithm for computing Boolean operations on polygons (2009) / A simple algorithm for Boolean operations on polygons (2013) | Computers & Geosciences 35(6); Advances in Engineering Software 64 | [author page](https://www4.ujaen.es/~fmartin/bool_op.html) |
| `i_overlay`: 2D polygon Booleans in Rust (MIT) | crate | [lib.rs](https://lib.rs/crates/i_overlay) |
| Cohen-Steiner, Alliez, Desbrun: Variational shape approximation | SIGGRAPH 2004 | [SIGGRAPH archive](https://history.siggraph.org/?p=116170) |
| Wu, Kobbelt: Structure recovery via hybrid variational surface approximation | Eurographics 2005 | [EG library](https://diglib.eg.org/items/c63e9dfd-48d1-461a-bb69-5c47b94bd20a/full) |
| Attene, Falcidieno, Spagnuolo: Hierarchical mesh segmentation based on fitting primitives | The Visual Computer 22(3), 2006 | [DOI](https://doi.org/10.1007/s00371-006-0375-x) |
| Isack, Boykov: Energy-based geometric multi-model fitting (PEARL) | IJCV 97(2), 2012 | [DOI](https://link.springer.com/doi/10.1007/s11263-011-0474-7) |
| Barath, Matas: Progressive-X: efficient, anytime, multi-model fitting | ICCV 2019 | [arXiv](https://arxiv.org/abs/1906.02290) |
| Li, Wu, Chrysathou, Sharf, Cohen-Or, Mitra: GlobFit — consistently fitting primitives by discovering global relations | SIGGRAPH 2011 | [PDF](https://geometry.stanford.edu/lgl_2024/papers/lwcscm-gfcfpdgr-11/lwcscm-gfcfpdgr-11.pdf) |
| Benkő, Kós, Várady, Andor, Martin: Constrained fitting in reverse engineering | Computer Aided Geometric Design 19(3), 2002 | [PDF](https://orca.cardiff.ac.uk/1812/1/ConstrainedFitting.pdf) |
| Langbein, Marshall, Martin: Choosing consistent constraints for beautification of reverse engineered geometric models | Computer-Aided Design 36(3), 2004 | [PDF](https://orca.cardiff.ac.uk/id/eprint/1849/1/choosing_constraints.pdf) |
| Mitra, Guibas, Pauly: Partial and approximate symmetry detection for 3D geometry | SIGGRAPH 2006 | [project](https://graphics.stanford.edu/~niloy/research/approx_symmetry/approx_symm_sig_06.html) |
| Pauly, Mitra, Wallner, Pottmann, Guibas: Discovering structural regularity in 3D geometry | SIGGRAPH 2008 | [project](https://www.dmg.tuwien.ac.at/geom/ig/pottmann/oldpub/2008/discovering08/discovering.html) |
| Shapiro, Vossler: Separation for boundary to CSG conversion | ACM TOG 12(1), 1993 | [dblp](https://dblp1.uni-trier.de/rec/journals/tog/ShapiroV93.html) |
| Buchele, Crawford: Three-dimensional halfspace constructive solid geometry tree construction from implicit boundary representations | Computer-Aided Design 36(11), 2004 | [bibtex](https://researchr.org/publication/BucheleC04/bibtex) |
| Du et al.: InverseCSG — automatic conversion of 3D models to CSG trees | SIGGRAPH Asia 2018 | [project](https://inversecsg.csail.mit.edu) |
| Nandi et al.: Synthesizing structured CAD models with equality saturation and inverse transformations (Szalinski) | PLDI 2020 | [arXiv](https://arxiv.org/abs/1909.12252) |
| Fayolle, Pasko: An evolutionary approach to the extraction of object construction trees from 3D point clouds | Computer-Aided Design 74, 2016 | [record](https://gpbib.cs.ucl.ac.uk/gp-html/Fayolle_2016_CD.html) |
| Fayolle, Friedrich: A survey of methods for converting unstructured data to CSG models | arXiv 2023 | [arXiv](https://arxiv.org/abs/2305.01220) |
| Khan et al.: CAD-SIGNet — CAD language inference from point clouds | CVPR 2024 | [arXiv](https://arxiv.org/abs/2402.17678) |
| cadrille: multimodal CAD reconstruction with reinforcement learning | arXiv 2025 | [arXiv](https://arxiv.org/abs/2505.22914) |
| FilletRec: a lightweight graph neural network for automated fillet recognition | arXiv 2025 | [arXiv](https://arxiv.org/abs/2511.05561) |
| Barath, Matas: Graph-Cut RANSAC (CVPR 2018; TPAMI 2021 as "local optimization on spatially coherent structures") | CVPR 2018 / IEEE TPAMI 2021 | [arXiv](https://arxiv.org/abs/1706.00984) |
| Wekel, Hellwich: Semantic segmentation and model fitting for triangulated surfaces using random jumps and graph cuts | VISAPP 2015 | [DOI](https://doi.org/10.5220/0005265102410250) |
| Chen et al.: FR-CSG — fast and reliable modeling for constructive solid geometry | IEEE TVCG 2025 | [DOI](https://doi.org/10.1109/TVCG.2024.3481278) |
| Yang, Jiang, Pan, Wonka: PS-CAD — local geometry guidance via prompting and selection for CAD reconstruction | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.15188) |
| Mu, Liu, Duan, Tan: Structural regularity detection and enhancement for surface mesh reconstruction in reverse engineering | Computer-Aided Design 2024 | [DOI](https://doi.org/10.1016/j.cad.2024.103780) |
| Chen, Lin: Robust model reconstruction based on the topological understanding of point clouds using persistent homology | arXiv 2025 | [arXiv](https://arxiv.org/abs/2508.00251) |
| Noeckel, Jones, Schulz, Curless: View2CAD — reconstructing view-centric CAD models from single RGB-D scans | arXiv 2025 | [arXiv](https://arxiv.org/abs/2504.04000) |
| Ma et al.: Point2Primitive — CAD reconstruction from point cloud by direct primitive prediction | arXiv 2025 | [arXiv](https://arxiv.org/abs/2505.02043) |
| Zhao: A novel computational paradigm for reconstructing solid CAD features from a segmented manifold triangular mesh | Applied Sciences 14(14), 2024 | [DOI](https://doi.org/10.3390/app14146183) |
| Ali, Khan, Stricker: BRep boundary and junction detection for CAD reverse engineering | arXiv 2024 | [arXiv](https://arxiv.org/abs/2409.14087) |
| Liu, Agrawala, Yuksel, Omernick: A unified differentiable Boolean operator with fuzzy logic | SIGGRAPH 2024 | [arXiv](https://arxiv.org/abs/2407.10954) |
| Lévy: Exact predicates, exact constructions and combinatorics for mesh CSG | arXiv 2024 | [arXiv](https://arxiv.org/abs/2405.12949) |
| Zhang et al.: Interactive reverse engineering of CAD models | Computer Aided Geometric Design 2024 | [DOI](https://doi.org/10.1016/j.cagd.2024.102339) |
