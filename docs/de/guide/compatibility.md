# Kompatibilität

Wie revmesh mit echten Druckteilen zurechtkommt, gemessen statt ausgesucht: Jedes Teil unten wird
so importiert, wie das Plugin es importiert, und die Tabellen werden aus dieser Messung erzeugt
(siehe [Wie diese Seite entsteht](#wie-diese-seite-entsteht)). **Erkannte** Teile öffnen sich als
bearbeitbare Konstruktion, die SolidCraft passend zum Netz nachbaut (für jedes Teil geprüft), **teilweise** erkannte sind bearbeitbar, wobei einige Features aus den
Facetten des Netzes ausgeschnitten werden ([Teilweise erkannte Teile](/de/guide/recognition#partly-recognised-parts)),
und der Rest öffnet sich als [Volumenkörper ohne Parameter](/de/guide/recognition#solid-fallback), wo
SolidCrafts eigene Umwandlung zum Netz passt, sonst als Netzkörper. Beides zählt nicht als erkannt.

<Corpus view="summary" lang="de" />

CAD-nahe Formen mit ebenen Flächen, Extrusionen, Bohrungen, Taschen, Langlöchern oder
Rotationsprofilen sind gute Kandidaten, keine Garantie. Kombinationen nicht unterstützter
Features können einen vollständigen Rebuild verhindern. Hauptgruppen der Ablehnungen in
v0.20.0 sind gekrümmte Flächen und innere Schnitte, gefolgt von Silhouetten und Kantenbändern.
[Feature-Suche](/de/guide/feature-search) enthält Release-Baseline und neuen Ansatz,
die [Roadmap](/de/guide/roadmap) die Prioritäten. Ein erkannter Kandidat mit fehlgeschlagenem
Host-Rebuild zählt als Mesh.

## Erkannte Teile je Release {#releases}

Dieselben 108 Teile für jedes Release, jeweils nachgebaut in der SolidCraft-Version, mit der das
Release getestet wurde. Die übrigen Tabellen auf dieser Seite zeigen den aktuellen
Entwicklungsstand, der dem neuesten Release voraus sein kann.

<ReleaseRates view="table" lang="de" />

Bis v0.10.0 wurden die Zahlen am 29.12.2026 nachgemessen, weil es damals weniger Testteile gab und
der Nachbau nicht geprüft wurde. Ab v0.11.0 stammen sie aus der `corpus/results.json` des
jeweiligen Releases. v0.2.0 erkannte so viele Teile wie v0.1.0, zwei der Konstruktionen konnte
SolidCraft aber nicht mehr nachbauen. An den Teilen wird revmesh auch entwickelt, bei unbekannten
Teilen ist also eine niedrigere Quote zu erwarten.

## Printables, am Original geprüft {#printables-checked}

Sieben Teile von [Printables](https://www.printables.com) unter CC0 oder CC BY, als Testdateien im
Repository. Wo der Autor die Quelle der Konstruktion veröffentlicht hat, prüfen die Tests die
Parameter von revmesh dagegen; die [Beispiele](/de/guide/examples#echte-dateien-von-printables) zeigen jedes mit seinen Parametern.

<Corpus view="parts" set="printables-checked" lang="de" />

## Prusa-MK3S-Druckteile {#prusa-mk3s}

Sechs aus dem CAD exportierte Druckteile des Original Prusa i3 MK3S, der Satz, an dem
[mesh2cad](/de/guide/comparison) misst. Sie stehen unter GPL 2.0 und werden daher für die Messung
von einem festen Commit geladen; sie sind nicht Teil dieses Repositorys.

<Corpus view="parts" set="prusa-mk3s" lang="de" />

## Typische Druckteile {#printables-typical}

45 Teile, ausgewählt ohne sie anzusehen: für jede von neun Suchen auf Printables die ersten fünf
Modelle unter CC0 oder CC BY, und von jedem die erste STL-Datei. Sie zeigen, wie revmesh mit dem
zurechtkommt, was tatsächlich gedruckt wird; für die Messung geladen, nicht Teil dieses
Repositorys. Was ihre Ergebnisse für die nächste Erkenner-Arbeit bedeuten, steht in
[research/printables-corpus.md](https://github.com/stritti/revmesh/blob/main/research/printables-corpus.md)
(englisch).

<Corpus view="categories" lang="de" />

<Corpus view="parts" set="printables-typical" lang="de" />

## Zurückgehaltene Druckteile {#printables-holdout}

50 weitere Teile, genauso ausgewählt, aus zehn anderen Suchen (holder, hook, stand, cover, box,
handle, tray, organizer, plug, mount), keines schon in einem anderen Satz. Ursprünglicher Holdout; sieben Teile wurden im Schnittversuch vom 20.12.2026 untersucht.
Der Satz dient nur noch der Regression. Für die unverzerrte Bewertung gibt es einen eigenen
versiegelten Satz, der in jedem CI-Lauf gemessen und nur als Summe ausgewiesen wird.

<Corpus view="parts" set="printables-holdout" lang="de" />

## Druckteile aus dem Alltag {#printables-fresh}

50 weitere Teile, am 01.01.2027 genauso ausgewählt, aus zehn anderen Suchen (clamp, jig, lid, foot,
rack, pulley, tube, case, battery, dock). Sie zeigen, woran revmesh bei Teilen scheitert, mit denen es
nicht entwickelt wurde. Sie dürfen angesehen werden und dienen jetzt auch der Entwicklung. In der
Tabelle der erkannten Teile je Release fehlen sie, dort bleiben es dieselben 108 Teile.

<Corpus view="parts" set="printables-fresh" lang="de" />

## Wie diese Seite entsteht

Jeder Satz ist ein Manifest in [`corpus/`](https://github.com/stritti/revmesh/tree/main/corpus) mit
Quelle, Autor und Lizenz jedes Teils. `python3 scripts/corpus.py results` lädt die Teile, die nicht
im Repository liegen (jedes gegen seinen SHA-256 geprüft), importiert jedes Teil, baut jede
erkannte Konstruktion in SolidCraft nach (`solidcraft-cli run`, die Version, gegen die CI testet),
vergleicht den Nachbau mit dem Netz und schreibt `corpus/results.json`. Eine Konstruktion, die
SolidCraft nicht bauen kann, zählt als Netz, weil der eigene Check des Plugins in der App dann auf
den Netzkörper zurückfällt; eine, die neben dem Netz landet, zählt als nicht erkannt. Das ist die Datei, aus der diese Seite gebaut wird; die Texte der Gründe sind die des Plugins.
CI prüft diese Datei gegen die aktuellen Erkenner, die Seite ändert sich also mit dem Pull Request,
der ein Ergebnis ändert. Die Teile bleiben die ihrer Autoren, unter der genannten Lizenz: Sie fallen
nicht unter die MIT-Lizenz von revmesh.
