# Kompatibilität

Wie revmesh mit echten Druckteilen zurechtkommt, gemessen statt ausgesucht: Jedes Teil unten wird
so importiert, wie das Plugin es importiert, und die Tabellen werden aus dieser Messung erzeugt
(siehe [Wie diese Seite entsteht](#wie-diese-seite-entsteht)). **Erkannte** Teile öffnen sich als
bearbeitbare Konstruktion, die SolidCraft passend zum Netz nachbaut (für jedes Teil geprüft), **teilweise** erkannte sind bearbeitbar, wobei einige Features aus den
Facetten des Netzes ausgeschnitten werden ([Teilweise erkannte Teile](/de/guide/recognition#partly-recognised-parts)),
und der Rest öffnet sich unverändert als Netzkörper.

<Corpus view="summary" lang="de" />

Was zu erwarten ist: Teile, die im CAD aus ebenen Flächen, Extrusionen, Bohrungen, Taschen und
Langlöchern gezeichnet wurden, kommen als Konstruktion an (siehe [Was auto erkennt](/de/guide/recognition)).
Verrundete oder gefaste Kanten entlang eines Teils, wie sie die meisten Druckteile haben, und
Freiformen wie Rändelknäufe und Haken bleiben vorerst ein Netz; laut [Roadmap](/de/guide/roadmap)
kommen Verrundungen und Fasen an einzelnen Kanten als Nächstes.

Der Grund in den Tabellen ist der, den der Import meldet, also der des ersten Erkenners (der
Platte). Bei den meisten abgelehnten Teilen sind verrundete oder gefaste Kanten das eigentliche
Hindernis: Die Spalte **Gekrümmt** zeigt den Anteil der in beide Richtungen gekrümmten Oberfläche,
dort, wo solche Kanten zusammentreffen.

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
handle, tray, organizer, plug, mount), keines schon in einem anderen Satz. Sie werden beim
Abstimmen eines Erkenners nicht angesehen: Ihre Quote zeigt, ob eine Änderung Druckteilen
allgemein hilft oder nur den Teilen, an denen sie gebaut wurde.

<Corpus view="parts" set="printables-holdout" lang="de" />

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
