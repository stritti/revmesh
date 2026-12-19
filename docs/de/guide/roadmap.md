# Roadmap

**Illustriertes Strategiepapier (PDF):** [Deutsch](/downloads/reverse-engineering-strategy.de.pdf) · [English](/downloads/reverse-engineering-strategy.en.pdf).

Erledigte Punkte tragen ihr Release-Tag (`vX.Y.Z`); noch keinem Release zugeordnete Änderungen
sind als **unveröffentlicht** markiert. Die Einträge für v0.13.0 folgen
[Release-PR #323](https://github.com/stritti/revmesh/pull/323); veröffentlichte Pakete stehen unter
[GitHub Releases](https://github.com/stritti/revmesh/releases).

## Begutachtete Umsetzungsreihenfolge (Roadmap 10)

Die Korpus-Arbeit aus Punkt 8 bleibt eine parallele Produktpriorität; Punkt 9 behält seine IDs.
Die folgenden Gates gehen neuen allgemeinen Erkennern voraus. Kein Punkt ist als geliefert markiert.

**Priorisierungskriterium** (Stephan, 2026-12-17): Ziel ist eine möglichst hohe Konvertierungsrate
an echten Modellen — Teile, die konvertiert *und* im gepinnten SolidCraft nachgebaut werden. Offene
Arbeit wird danach gereiht, wie viele Korpusteile ihr Blocker aufhält (typisch und Holdout
zusammen), und es zählen nur allgemeine Mechanismen: keine Regel, die nur ein einzelnes Teil trifft.

1. P0 — 10.1: Baseline für Erkennung und echten Host-Rebuild; Fidelity- und Transaktions-Gates stärken.
   Die Baseline ist in `baseline.json` gepinnt (`scripts/baseline.py`, CI-geprüft, v0.9.0).
   Die Fidelity-Gates sind gestärkt (v0.9.0, RM-003): `check_rebuild` misst und prüft die
   Oberflächenabweichung in beide Richtungen, und eine Fixture mit gleichem Volumen, aber falschem
   Loch zeigt, dass das Volumen-Gate allein nicht reicht. Das Transaktions-Gate ist per Tests gepinnt
   (v0.9.0, RM-022): der Convert-Plan ist rein und atomar — ein Delete des Import-Features,
   dann die Adds in Abhängigkeitsreihenfolge — sodass eine `plugin.run`-Transaktion ein Undo-Schritt
   ist, Verweigerungen nichts schreiben und jeder volumenverändernde Schritt nur auf den gewählten
   Body scoped ist (Nicht-gewählte Bodies und Shared-Import-Abhängigkeiten über Plugin-Test-Fixtures
   abgedeckt). Auf dem gepinnten Host (v0.10.0, RM-022): `cargo xtask check` beweist jetzt
   außerdem, dass ein fehlgeschlagener Schreibvorgang nichts schreibt und die Eingabe unberührt
   lässt, und dass ein einzelnes `edit.undo` nach einem erfolgreichen `timeline.delete` das
   gelöschte Feature samt Volumen wiederherstellt.
2. P0 — 10.2: versionierter Bericht, begrenzter CAD-neutraler Modellplan und dünne Adapter beider Plugins.
   Der versionierte Bericht ist done (v0.9.0, RM-002): `details` mit Schema
   `revmesh.report/1`, expliziten `null`-Metriken und gepinnten `revmesh.*`-Codes, round-trip-getestet.
   Der Vertical Slice des Modellplans ist done (v0.9.0, RM-005): `plan::ModelPlan` (Schema
   `revmesh.plan/1`) bildet eine erkannte Platte ab und erzeugt das identische Design mit denselben
   Parameternamen wie der direkte Pfad, per Test bewiesen. Der Platten-Adapter ist eingebaut
   (v0.9.0, RM-006): der gemeinsame Import-Pfad — beide Plugins nutzen ihn — routet Platten
   durch den Plan, sodass dort keine host-spezifische Erkennungslogik bleibt; die anderen
   Erkennungsarten folgen mit ihren Adaptern. Das Parameter-Rebuild-Gate ist gestärkt
   (v0.10.0, RM-024): `cargo xtask check` baut das editierte Design nach dem Hochsetzen
   eines treibenden Parameters auf dem gepinnten Host neu, exportiert das rebuilt Teil und
   erkennt es erneut — jede Position und jeder Durchmesser eines einfachen Lochs muss weiterhin
   zu den aufgelösten `hole_<i>_*`-Werten des editierten Designs passen (mustererzeugte Löcher
   bleiben über die nativen Ausdrucks-Tests gepinnt).
3. P0 — 10.3: Host-Contract-Tests (Platzierung, Evaluate, Rollback, native Features); Originalposition
   standardmäßig erhalten. Explizite Neuausrichtung (8.5) ist eine andere Operation. Die Evaluate-Seite
   ist geprobt (v0.9.0, RM-007): der Sandbox-Self-Check führt alle fünf `evaluate`-Kommandos
   auf dem gestagten Design aus und zeichnet jedes in `details.probes` des Berichts auf (Schema
   `revmesh.probe/1`), nicht unterstützte Operationen explizit mit der Antwort des Hosts. Der
   Placement-Probe ist ebenfalls drin (v0.9.0, RM-008): `details.probes.placement` zeichnet
   auf, ob ein `move` einen Body drehen kann. Seit dem Upgrade des Design-Formats auf `solidcraft/84`
   (v0.11.0) nutzt der Probe die eigenen Felder des Hosts (`rotate_axis` + `angle`; das frühere
   Feld `rotation` ignoriert der Host) und misst, dass die gestagte Platte sich wirklich gedreht hat:
   SolidCraft 0.62.0 antwortet supported. Schräge Teile mit gedrehtem `move` zu schreiben ist der
   nächste Schritt; bis dahin bleiben sie Pose-erhalten-oder-ablehnen (das Netz bleibt) und die
   `align`-Option die separate, explizit getestete Neuausrichtung; Rollback-Probes bleiben offen.
4. P1 — 8.4 / 8.2: Korpus-getriebene Verrundungen/Fasen mittlerer Stufen und sichere Teilerkennung fortführen.
   Kantenfasen an Ober-/Unterseite unter **jedem Winkel** (nicht nur 45°) werden jetzt erkannt (v0.10.0, Roadmap 8.4):
   Die Band-Verifikation übernimmt den Winkel der Streifenebene selbst (5°–85° zur Fläche), das Design gibt beide
   Schenkel aus (`distance`/`distance2`); Volumen- und 45°-Verhalten unverändert, bei 60° Ende-zu-Ende getestet.
5. P1 — 11: allgemeine Erkennungsmechanismen aus der Literaturrecherche vom 2026-12-11
   ([Allgemeine Konvertierungskonzepte](/de/guide/concepts), RM-033–RM-040), gezielt gegen die
   gemessenen Hauptblocker (`curved_surface`, `too_many_edges`, `inside`) und am Holdout-Set
   gemessen, nie durch Regeln pro Teil: zuerst Host-Feature-Proben (11.1), dann Kontur-Silhouetten
   (11.2), Volumenzerlegung (11.3) und Übergangsunterdrückung (11.4). Die Host-Feature-Proben
   (11.1, RM-040) sind erledigt (v0.11.0): Revolve, Extrude-Taper, Draft, Mirror, Sphere,
   Torus, Shell und platzierte Skizzierebenen werden je als minimales Design gestaget und mit
   `document.inspect` geöffnet, als supported/unsupported/unknown in `details.probes` vermerkt
   (Probe-Schema `revmesh.probe/2`); alle acht bauen auf SolidCraft 0.62.0. Die
   Übergangsunterdrückung (11.4, RM-034) hat ihren ersten Slice (v0.11.0):
   `blend::classify_blends` erkennt tangentiale Streifen konstanter Krümmung und den scharfen
   Kern, und das Refusal-Detail nennt sie. Zweiter Schritt erledigt (v0.11.0):
   `sharp_core::sharp_core` bildet jede Rolling-Ball-Rundung zwischen Ebenen (konvexe und konkave
   Kantenrundungen, Eckkugeln, Gehrungen, wo zwei Rundungen um eine Ecke laufen, Rundungen, die an
   einer Stirnfläche auslaufen oder in eine Wand laufen) per Zentralprojektion der Kugel auf den
   scharfen Kern ab (Zhu & Menq 2002, Kós–Martin–Várady 2000); ein Teil, das kein anderer
   Erkenner nimmt, wird auf diesem Kern erkannt und mit einem `Blend<n>`-Fillet pro Radius
   (`blend_r`) geschrieben, Kanten über ihre Mittelpunkte gewählt. Gates: die Rundung muss über
   die ganze Kante laufen, und das Kernvolumen abzüglich der Fillets muss auf 1 % zum Mesh passen.
   In SolidCraft gebaute Testteile bauen in 0.63.0 exakt nach; der Korpus bleibt unverändert
   (typical 7/45, Holdout 3/50, keine Regression), weil sein gekrümmter Rest Rundungen und Fasen
   um Bögen sind (Torus- und Kegelbänder), die dieser Ebene–Ebene-Schritt nicht anfasst. Dritter
   Schritt erledigt (v0.12.0): `ring_core` bildet die rotationssymmetrischen Übergänge —
   eine Rundung (Torusband) oder Fase (Kegelband), wo eine Fläche senkrecht zu einer Weltachse auf
   einen Zylinder um sie trifft: Bohrungsränder, Zapfenfüße und Zapfenoberkanten, konvex und
   konkav — in Meridiankoordinaten auf den scharfen Kreis ab (dieselbe Zentralprojektion, in der
   (ρ, h)-Halbebene), vor dem Ebene–Ebene-Schritt; zurückgeschrieben werden sie als
   `Blend<n>`-Fillets und `BlendChamfer<n>`-Fasen (`blend_chamfer`), gewählt auf dem scharfen
   Kreis. Gates: jede Bandecke auf dem Viertelkreis bzw. der Fasenstrecke, das Band ein
   geschlossener Ring, der nur an die Fläche und den Zylinder grenzt, jede abgebildete Facette
   zeigt wie ihre Fläche, und die Pappus-Volumina passen auf 1 % zum Mesh. Das neue Fixture
   `ring-blends.stl` (ein L-Winkel mit einer gerundeten und einer gefasten Bohrung und einer an
   beiden Enden gerundeten Bohrung) baut in SolidCraft 0.67.0 exakt nach, auch mit geänderten
   Radien. Im Korpus findet es Ringübergänge in 15 von 45 typischen und 9 von 50 Holdout-Teilen,
   jeder Kern geschlossen und auf 0,01 % am Mesh-Volumen, kippt aber keins (typical 7/45, Holdout
   3/50, keine Regression): ihre Kerne scheitern weiter an `cuts.inside`, Zapfen-Lesungen oder
   gekrümmtem Rest. Offen: Ringe, die an anderen Übergängen enden (gerundeter Langlochrand,
   Umrissecke mit Oberkantenrundung) und Ringe auf schrägen Achsen. Ungleichmäßig vernetzte
   gerundete Bohrungsränder erledigt (v0.13.0): SolidCraft teilt den Torus eines Rands in
   ungleiche Streifen (ein Schritt bis zum 3,6-Fachen des Medians), und der scharfe Rand übernahm
   seine Ecken aus diesen Streifen, sodass der Rundloch-Test der Platte ihn verwarf; der Ring-Kern
   teilt jetzt jeden Schritt auf dem scharfen Kreis, der länger als das 1,5-Fache des Medians ist,
   in Schritte etwa der Medianlänge (auf dem Kreis, beide Facetten von ihrer dritten Ecke aus
   aufgefächert, keine umgeklappt). Die drei Blindteile, die dafür den Rückfall brauchten (box-026,
   -029, -036 von Seed 499983750), behalten ihre Ränder jetzt als Ring-Übergänge; Blindraten
   unverändert (499983750: 69/78, 471616920: 64/75, frisch 902211537: 68/77), der Rückfall greift
   bei ihnen nicht mehr. Korpus unverändert (alle 108 Zeilen gleich). Rückfall ohne Ring-Übergänge erledigt (v0.12.0): Ein Teil, dessen
   Ring-Kern die Erkenner verwerfen, wird mit den Ringen im Mesh erneut versucht (nach dem Drehteil,
   damit andere Teile nicht dafür zahlen), und das Plugin importiert ein Design mit Ring-Übergängen,
   das die App nicht nachbauen kann, ohne sie neu; Blindteile (Seed 499983750) 65 → 69 von 78, ein
   frischer Seed (471616920) und der Korpus unverändert. Eingeschnürte Kerben und grobe Zapfenwände erledigt (v0.12.0): wo
   zwei Rundungen sich über einer scharfen Kante in einer Gehrung treffen, berühren sich ihre Kerben
   in den beiden Stirnflächen an der Ecke, und der Ebene–Ebene-Schritt verfolgt dort jede
   Kerbenschleife auf ihrer eigenen Fläche; flächenlose Facetten, die Kerben ohne Breite schlossen,
   gehen in die Facette jenseits ihrer längsten Kante auf (kein T-Stoß mehr für die Leser); und ein
   Zapfen, dessen gerundeten Fuß oder Kopf ein Übergangsschritt abgenommen hat, wird gelesen, obwohl
   seine Wand gröber vernetzt ist als die Rundung (Wandkanten wölben sich um ihre eigene Sehne
   ein, der Deckel bleibt um seine eigene hinter dem Kreis zurück). Neue Fixtures
   `pinched-notches.stl` und `boss-rounds.stl` (SolidCraft 0.67.0). Auf blinden, in SolidCraft
   gebauten Testteilen (Quader mit zufälligen Kantenrundungen und Bohrungen, nie darauf
   abgestimmt) steigen die nachgebauten Teile von 35 auf 43 von 50 und in einer zweiten Serie von
   30 auf 35 von 40, keins verloren; der Korpus bleibt unverändert (21/108), seine blockierten
   Teile scheitern vor dem Übergangsschritt. Stabile
   Kantennamen für die Übergänge erledigt (v0.12.0): der Importer stagt den Kern bis zum
   ersten Übergang, listet seine Kanten mit `model.edges` und benennt jede gewählte Kante mit dem
   Namen des Hosts (`edge_names::name_picked_edges`, exakt oder gar nicht), sodass eine
   Parameteränderung die Fillets und Fasen auf ihren Kanten hält — an der gerundeten Testbox hielt
   eine geänderte Größe alle zwölf Rundungen, wo Pick-Punkte allein vier verloren. Die kinematische
   Flächenklassifikation (11.5, RM-035) hat ihren ersten Slice (v0.11.0):
   `kinematic::classify_kinematic` bestimmt die Klasse des Tilt-Rests — rotational, extrudiert,
   sphärisch oder helikal — mit Achse und Residual, per Vertex-Refit vor der Annahme, und das
   Refusal-Detail nennt sie. Ganze Drehteile erledigt (v0.12.0): ein Teil, das ein einziges um
   eine Weltachse gedrehtes Profil ist, wird als Skizze seines Meridians und ein `revolve`
   geschrieben (`recognize::lathe`); das Profil wird über die eigenen Vertices des Meshs entlang
   eines Ebenenschnitts durch die Achse gelesen, nachgefittet (Linien achsparallel, Rundungen
   tangential) und gegen jeden Vertex, jede Kante und das Volumen geprüft. Blinde, in SolidCraft
   gebaute Drehteile (zufällige Stufenprofile, Bohrungen, Fasen, Rundungen, jede Weltachse, nie
   darauf abgestimmt): 129 von 130 rebuilt in vier
   Serien, eine frische letzte Serie 40 von 40 (main: 18 der ersten 50, als extrudierte Kreise); zehn Fast-Drehteile
   (Querbohrung, Abflachung, Stift, Nut, 12- bis 48-Eck-Prismen) werden nicht als Drehteil genommen.
   Korpus 21 → 22/108 (der Eibos-Stopfen), keins verloren; der Pflanzen-Untersetzer hat eine
   Abflachung am Rand und bleibt ein Mesh. Drehteile mit geraden Rundbohrungen fertig (v0.12.0, Issue #290): Bohrungen auf einem Lochkreis und Querbohrungen in beliebigem Winkel um die Achse (durch eine Bohrung oder durch eine volle Achse) werden als konkave Zylinderflächen beiseitegelegt, das Profil wird dort geschnitten, wo keine Bohrung ist, und jede Bohrung als `cylinder`-Schnitt nach dem Revolve geschrieben (`recognize::lathe_holes`); die Ränder werden weiter am Profil geprüft, eine Sackbohrung wird also abgelehnt. Blind von SolidCraft gebaute gebohrte Flansche: eine frische Serie 37 von 37 gültigen Teilen rebuilt, 20 von 20 Beinahe-Treffer (Sackbohrungen, Abflachungen) abgelehnt, keins falsch genommen; das Teil aus dem Issue baut nach; Korpus unverändert (kein gebohrtes Drehteil darin). Facetten innerhalb 0,5° einer Achse zählen jetzt als
   achsparallel (`along_axes`): keine Flips, zwei Holdout-Teile kommen weiter. Das Drehteil wird direkt nach den Prismen versucht (v0.13.0): vor den langsameren Erkennern importiert das 27k-Facetten-Fixture `lathe-holes` im Plugin in 3,6 s statt 32 s; Korpus unverändert, fünf Blind-Drehteile, die der Kern ohne Rundungen als Profil las, sind jetzt Revolves, die nachbauen. In Arbeit: an der Volumenzerlegung
   (11.3, RM-033) seit 2026-12-12; die Kontur-Silhouetten (11.2, RM-036), seit 2026-12-11 in
   Arbeit, sind dahinter geparkt (siehe (d) unten); die Vorarbeit an Teilen mit wenig Krümmung davor ist gemergt
   (v0.11.0, siehe Punkt 11).
   Läuft neben 8.4. Reihenfolge innerhalb von Punkt 11 (vereinbart 2026-12-17, nach blockierten
   Teilen auf main `eb0c2c0`): (a) die nächsten Blocker von 11.3 — die Prüfung nach den Schnitten
   und Zapfen, die in einer Tasche stehen —, weil `cuts.inside` 14 typische und 12 Holdout-Teile
   aufhält und auch die Kerne der Ring-Übergänge, die in 15 typischen Teilen schon gefunden werden;
   (b) der Rest von 11.4 — Ringe, die an anderen Übergängen enden (die eingeschnürte Kerbe ist
   erledigt); (c) 11.5 vom Klassifizieren zum Schreiben, zuerst als
   Drehteil-Erkennung für ganze Teile: gemessen auf `1366f24` ([gekrümmter Rest](https://github.com/stritti/revmesh/blob/main/research/curved-residue-2026-12.md))
   ist, was das faces-Gate bei den 32 dort gestoppten Teilen ablehnt, klein (Median 0,6 % der
   Oberfläche, bei 10 Teilen nur einzelne Splitter-Facetten), nirgends ein einziger Revolve, und
   bei jedem Teil folgt `cuts.inside` oder eine Silhouette. Von zwei Kandidaten für die
   Drehteil-Erkennung baut der Eibos-Filamenttrocknerstopfen nach; der Pflanzen-Untersetzer
   bleibt ein Mesh. Revolve als Feature im kombinierten Erkenner wartet, bis diese Blocker
   gelöst sind; (d) die Linien-/Bogensegmentierung von 11.2, hinter 11.3
   geparkt (gemessen 2026-12-17 auf `a902249`): die `too_many_edges`-Silhouetten (3 typisch,
   5 Holdout) sind lange Schleifen echter zackiger Geometrie (Rändelungen, Zickzack-Konturgeneratoren
   auf neu vernetzten Freiformflächen), keine dichte Tessellierung — Ausdünnen innerhalb von
   0,25–4 Toleranzen entfernt etwa 5 % ihrer Kanten; ohne alle Silhouetten-Limits kommen sie durch,
   aber mit bis zu 50 s und 1 GB pro Teil (das Plugin hat 128 MiB), und von allen 14 bei den
   Silhouetten gestoppten Teilen wird keins erkannt, auch wenn sich berührende Umrisse durchgelassen
   werden: 9 stoppen danach bei `cuts` (11.3), 3 bei `holes_and_arcs` (eins ein abgesetztes
   Drehteil, 11.5), 2 bleiben `silhouette_not_one`. 11.2 geht weiter, sobald 11.3 die Schnitte
   dieser Teile nimmt. Eine externe Forschungsanalyse (2026-12-17, gegen diese Messungen geprüft in
   [externe Analyse](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md))
   ändert keinen Rang: ihre P0-Feature-Unterdrückung ist 11.4 (gebaut, 0 Korpus-Kipper, weil die Teile
   früher stoppen), ihre P0-globale Primitiv-Optimierung und der Constraint-Graph sind 11.6/11.7 (kein
   erkanntes Teil scheitert an widersprüchlichen Flächen; jedes wird nachgebaut). Sie ergänzt (e) 11.9,
   residuengetriebene Stückverteilung (RM-041) — die Abtragsstücke aus 11.3 jedem vorhandenen Leser
   angeboten, vor dem Bau gemessen — direkt nach (a), und (f) 11.10, den parametrischen
   Flächenanteil neben der Rate mit einem Ablationslauf je Mechanismus (RM-042), an dem alle anderen
   Punkte gemessen werden. Beide gemessen am 2026-12-18: die vorhandenen Leser nehmen 2 von 70
   unerklärten Stücken und kippen kein Teil, also wartet die Schleife von 11.9; die Ablation von
   11.10 steht und fand als ersten Hebel einen Rückfall ohne Ring-Übergänge (erledigt, v0.12.0: Blindteile 65 → 69 von 78, Korpus unverändert). Persistent Homology (RM-043) und differenzierbare CSG (RM-044) sind
   P2-Forschung und warten auf einen Scan-Korpus oder einen gemessenen Bedarf.
6. P1 — 10.4 / 9.1–9.3: inkrementelle Flächen-IR, robuste Fits, Ausrichtung und begrenzte Schnittkurven. Erstes Slice done (v0.10.0, RM-009): `surface::segment` gruppiert Facetten in begrenzte Ebenen- und Zylinder-Regionen (`SurfaceIr`, jede Region referenziert genau ihre Facetten); wird on demand gebaut, der Legacy-Erkennungspfad bleibt unverändert.
7. P1 — 10.5 / 9.4: plausible Konstruktionsabsicht ableiten und Parameteränderungen testen; zuerst Revolve, falls unterstützt.
8. P1 — 10.6 / 9.5: abgestufter Fallback und hilfreiche Berichte für beide Einstiegspunkte. Erstes Slice done (v0.10.0, RM-021): Eine kombinierte Verweigerung ab der Cut-Phase oder später trägt den scharfen Kern, und der Import schreibt ihn als parametrisches Design mit `revmesh.partial`-Hinweis (kein Mesh-Body, also keine Überlappung). Machbarkeitsprüfung allgemeiner Teilerkennung (2026-12-17, [Research](https://github.com/stritti/revmesh/blob/main/research/partial-recognition-2026-12.md)): Kern plus Mesh-Rest als Boolesche Operationen mit konvertiertem Mesh baut in SolidCraft 0.67.0 nur für 9 der 87 als Mesh behaltenen Teile (38 erreichen einen Kern, 27 dieser Kerne bauen, der Rest scheitert an SMLib-Booleschen Operationen auf gemeinsamen Flächen), bildet im Median 49 % der Oberfläche ab und lässt Bohrungen und Taschen eingefroren — kein Hebel für die Quote, wird nicht verfolgt. Als Nächstes: Rebuild-Gate für den approximativen Kern und eine Teilerkennung auf Ebene einzelner Cut-Stücke messen; die Flächenanteil-Kennzahl neben der Quote ist erledigt (11.10, v0.12.0).
9. P2 — 10.7: Shell, Loft, Sweep, Multi-Body; Sheet Metal erst nach Machbarkeitsstudie. Erste Ausbaustufen erledigt (v0.11.0, nur Erkennung — ins Design wird noch nichts geschrieben): `mesh::components` zerlegt ein Mesh in seine Körper und `recognize::classify_components` meldet jeden einzeln (RM-026); `shell::classify_shell` erkennt ein hohles Teil konstanter Wandstärke und seine Öffnungen (RM-027); `loft::classify_loft` erkennt einen Loft aus zwei Querschnitten mit Regelflächen entlang einer Weltachse (RM-028); `sweep::classify_sweep` erkennt ein entlang eines geraden, schrägen Pfads gezogenes Profil (RM-029). Offen: Anbindung an den Report, Schreiben der Features, Lofts mit mehr Querschnitten und gekrümmte Sweep-Pfade.
10. P3 — 10.8: optionaler externer MCP-Kandidatengenerator; keine Zusage für Modelltraining.

Der [Umsetzungsbacklog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
enthält Abhängigkeiten und Abnahmetests. Die bisherige Liste unten bleibt als Umfangs- und
Korpusnachweis erhalten; ihre Reihenfolge wird durch diese Umsetzungsreihenfolge ersetzt.

## Offene Punkte, priorisiert

Am 2026-11-30 nach einem Produkt-Review beider Plugins neu priorisiert (Punkt 8): Was ein
importiertes Teil bearbeitbar macht und wie viele echte Teile heute erkannt werden, kommt vor
weiteren Kurvenarten und größeren Dateien. Erweitert am 2026-12-02 um die Erkenntnisse des
Strategie-Reviews zum Reverse Engineering (Punkt 9, vollständige Begründung und Referenzen in
[research/reverse-engineering-strategy.md](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-strategy.md)):
rausch-adaptive Vorverarbeitung mit automatischer Achs-Ausrichtung, ein breiteres analytisches
Vokabular, native Features innerhalb des WASM-Budgets und abgestufte Fallbacks mit Rausch-Benchmarks.

1. **Konstruktionsabsicht in den Parametern** (Roadmap 8.1): erledigt (v0.6.0)
   für Platten, Konturen, Stapel und kombinierte Teile — Bohrungen, Langlöcher, Zapfen, Pads, Taschen
   und Schnitte werden als Ausdrücke auf den Grundparametern des Teils geschrieben, und das
   Verschieben folgt der Basis.
2. **Teilerkennung statt alles oder nichts** (Roadmap 8.2): unbekannte durchgehende Durchbrüche
   — gestufte über eine Zwischenstufe hinweg eingeschlossen — und eine Verrundung entlang der
   Oberkante (die flache Verbindungsplatte) werden aus den Netzfacetten auf einem parametrischen
   Teil geschnitten (v0.6.0); Taschen an Ober-/Unterseite (Aussparungen, die nicht
   ganz durchgehen) werden ebenfalls als Öffnungen gestopft (v0.10.0); unbekannte
   Zapfen, andere nicht durchgehende Bereiche, Verrundungen an der Unterkante, andere Achsen und
   der Convert-Befehl machen das ganze Teil weiterhin zum Netz.
3. **Erkennungsquote an echten Dateien messen** (Roadmap 8.3): die Quote über den
   Printables-Korpus wird im CI getrackt (der Job `recognition rate` führt
   `cargo run -p revmesh-core --example recognition_rate -- plugin/revmesh/tests/printables` aus
   und druckt sie pro Datei und pro Ablehnungsgrund; heute alle sieben vollständig erkannt,
   v0.10.0); derselbe Job misst sechs CAD-exportierte
   Prusa-MK3S-Teile, mesh2cads Real-Parts-Satz, geladen von `scripts/corpus.py`
   (GPL-2.0, nicht im Repo): heute zwei von sechs erkannt (der Riemen-Idler seit Punkt 4:
   Verjüngungen, Mutterfallen, gravierter Text), die anderen vier scheitern zuerst an Flächen
   entlang keiner Achse: 45°-Fasen am Druckbett entlang von Umrisskanten (drei Teile: eine
   Bogenaussparung, eine seitlich offene Sechskantfalle, rundum am Umriss), dann ein schräger
   Eckschnitt (eins) und eine segmentierte Extrusion mit geprägter Schrift (eins), kein Teil an
   nur einer Lücke (v0.6.0). Ein dritter Satz, 45 typische Druckteile, per Suche
   auf Printables ausgewählt (CC0 / CC BY, geladen von `scripts/corpus.py`,
   siehe `research/printables-corpus.md`), gibt die Reihenfolge der Erkenner-Arbeit unten vor:
   7 von 45 werden in v0.11.0 konvertiert, 8 von 45 auf main `eb0c2c0`, seit das
   Flashforge-AD5X-Gehäuse wieder nachgebaut wird (v0.12.0; der Riegel des Modular-Enclosure, seit eine rundum
   verrundete Box auch entlang X oder Y geschrieben wird, v0.9.0). Der Korpus hält pro Teil fest, wie
   weit der Kombi-Erkenner kommt (`stage` und `blocker` in `corpus/results.json`, der weiteste
   seiner Versuche; der Korpus-Kommentar jedes PRs listet die Teile, die weiter kamen): von den
   41 in v0.11.0 als Mesh behaltenen Teilen (main `6dd3a4e`, insgesamt 17 von 58 erkannt) stoppen
   17 an Cuts innerhalb der Umrisse (14 `reason.combined.inside`, 2 überlappende Cuts, 1 zu viele
   Innenstücke), 14 an zu jeder Achse geneigten Flächen (13 als Zylinder beliebiger Achse, Kugel,
   Kegel oder Torus über `reason.combined.curved_surface` benannt, RM-017, 1 geneigt), 5 an der
   Kantenband-Prüfung, 4 an Silhouetten (3 zu viele Kanten, 1 selbstberührend) und 1 an nur einer
   Extrusion. Auf main `eb0c2c0` (2026-12-17, v0.12.0) sind 41 von 58 noch Meshes: 17
   stoppen an Cuts innerhalb der Umrisse (16 `reason.combined.inside`, 1 zu viele Innenstücke,
   keine überlappenden Cuts mehr), 14 an geneigten Flächen (13 gekrümmte Fläche, 1 geneigt), 5 an
   der Kantenband-Prüfung, 4 an Silhouetten und 1 an nur einer Extrusion.
   Die Quote zählt, was beim Nutzer ankommt: `corpus.py results` baut jedes erkannte Teil mit
   `solidcraft-cli run` nach, und nur eine Konstruktion, die SolidCraft innerhalb des Gates von
   `cargo xtask check` baut, zählt (`rebuild` in `corpus/results.json`); 17 von 58 erkannt, alle
   17 im gepinnten SolidCraft 0.67.0 nachgebaut (das Flashforge-AD5X-Gehäuse, seit Cut-Ecken und
   -Seiten in der Fläche eines anderen Umrisses dorthin nach außen geschoben werden, wo das Teil
   nichts hält, und ein aus einem Boden gelesener Cut, der einen Teil dieses Bodens über Material
   ungeschnitten lässt, stattdessen in Scheiben gelesen wird (v0.12.0); das Nylock-Werkzeug, seit Cut-Seiten in der eigenen Wand
   des Teils nach außen verlängert und runde Enden als Bögen geschrieben werden; der Regalwinkel,
   seit Fenster eines Kombi-Teils gerundete Ecken als Bogenseiten behalten, eine obere oder untere
   Fase auch um den Fensterrand läuft, getragene Seiten an einer scharfen Ecke auf Gehrung stoßen
   dürfen und eine Bohrung durch eine Innenwand von einer Öffnung in die andere läuft; die
   Servo-Halteplatte, seit Taschen um eine runde Nabe ein Cut mit der Nabe als Insel sind, runde
   Seiten eines Cuts Sehnen einer gekrümmten Wand sein dürfen und Cut-Ecken auf einem runden Rand
   von ihm weggeschoben werden, v0.11.0).
   Jedes Teil hat eine Kette von Blockern, deshalb geht die
   Erkenner-Arbeit Teil für Teil vor; die fünf übrigen knappen Fehlschläge ohne gekrümmte
   Fläche brauchen je einen größeren neuen Baustein (Taschen mit verrundeten Innenecken,
   gestapelte Umrisse mit innenliegender Bohrung, 45°-Flächen innerhalb der Umrisse).
4. **Lücken bei echten Teilen** (Roadmap 8.4): Konturen mit nur einigen verrundeten Ecken,
   Bohrungen durch einen Zapfen, durchgehende Kegelsenkungen, Zapfen auf der Unterseite und
   45°-Fasen an den Mündern der Bohrungen kombinierter Teile (die häufigste Lücke der
   Prusa-Teile, Punkt 3), Bohrungen durch einen Stapel, Kreisbogenseiten in den Konturen
   kombinierter Teile und 45°-Verjüngungen unter den Böden von Sacklochbohrungen kombinierter
   Teile (mesh2cads `chamfer_in`), Mutterfallen (eine Tasche über einer Bohrung), Schnitte mit
   Inseln (gravierter Text) und von Taschen unterbrochene Bohrungen sowie Verrundungen oder
   45°-Fasen an den Oberkanten einer rechteckigen Platte (alle vier, oder eine nicht
   benachbarte Teilmenge an scharfen Ecken) sowie an einigen der vier Unterkanten einer
   rechteckigen Platte sowie Verrundungen oder 45°-Fasen an einigen
   Ober- und Unterkanten eines kombinierten Teils (den Seiten seiner Z-Kontur oben und unten,
   mit Kugelachtel an Ecken, die mit gleichem Radius verrundet sind) sind erledigt
   (v0.6.0–v0.7.0); eine Rundung oder 45°-Fase an den Stufenkanten in mittlerer Höhe
   eines kombinierten Teils (eine horizontale Kante des scharfen Teils bei 0 < z < size[2], wo
   der Boden einer Stufe auf eine Wand trifft) wird ebenfalls erkannt und als Verrundung/Fase
   dieser Kante geschrieben (v0.9.0); eine obere oder untere Rundung oder Fase läuft auch um
   die Ränder von Taschen, die sich zu dieser Fläche öffnen, und um die Inseln darin, geschrieben
   als zweite Verrundung/Fase gleicher Größe, deren Kanten der Host aus ihren Pickpunkten
   benennt (v0.12.0); wo eine so behandelte Stufenkante an einer
   vertikalen Kante des Teils endet, wird die Kugelachtel-Eckenverschmelzung mit erkannt
   (v0.9.0, erster Abschnitt von Roadmap 9.3) — 8.4 ist damit für die Ober- und
   Unterkanten von Platten/Boxen, die Ober- und Unterkanten kombinierter Teile und die geraden
   Stufenkanten in mittlerer Höhe kombinierter Teile samt ihren Eckenverschmelzungen erledigt.
   Offen bleiben in 8.4 die Behandlungen an in der Draufsicht schrägen Kanten und doppelt
   gekrümmte Übergänge (16 der 42 nicht erkannten Korpus-Teile stoppen zuerst dort, Punkt 3);
   die brauchen das breitere analytische Vokabular von 9.3, weit vor Splines.
5. **Schräge Teile als ausgerichtetes parametrisches Teil** (Roadmap 8.5): erledigt
   (v0.8.0) — die Import-Option **Schräge Teile an den Achsen ausrichten**
   (`align` im Dialog) schreibt ein schräges Teil — ein Prisma (seit 6.1 erkannt) oder ein
   kombiniertes Teil aus dem Hauptachsen-Frame (9.2, `Recognition::SlantedCombined`) — als
   einfache Z-Platte/-Kontur oder Schnitt von Extrusionen, verschoben an die Stelle, an der
   seine Ecke in der Datei war, berichtet als `revmesh.aligned`; ohne die Option bleibt das
   Netz wie bisher.
6. **Eine ganze geschlossene Kurve, die in einem Lauf weder Kreis noch Ellipse ist** (ein grob
   facettierter Squircle, als ein Ring gelesen), und **gekrümmte Seiten, die keine Spline
   innerhalb der Toleranz hält**, in Konturen und Ausschnitten: weiterhin nur als Netz — siehe
   [Noch nicht erkannt](/de/guide/recognition#not-recognised-yet). Kreisbogen-Seiten sind
   parametrisch geworden (Roadmap 5.2), ganze Ellipsen ebenso (v0.5.0, Roadmap 5.2),
   und jede andere Kurve, die eine Spline innerhalb der Toleranz hält, wurde ebenfalls zur
   Spline-Seite (v0.6.0, Roadmap 5.2); diese beiden sind der Rest der Kurvenlücke
   bei nacharbeitbaren Skizzen (Punkt 5).
7. **Bodies über 16.384 Dreiecken konvertieren** (Roadmap 8.6): der Convert-Befehl lehnt sie
   wegen des Transfer-Budgets von `model.mesh` ab; braucht eine Änderung in SolidCraft.
8. **Auffindbarkeit und hilfreiche Berichte** (Roadmap 8.7): der Convert-Befehl wird jetzt dort
   angeboten, wo die Mesh-Bodies sind (Panel **Mesh-Bodies**, v0.6.0); *Datei › Öffnen* nutzt weiter
   SolidCrafts eigenen STL-Import, und eine fehlgeschlagene Erkennung sagt warum, aber nicht,
   was man als Nächstes versuchen kann.
9. **Eine höhere Erkennungsgrenze jenseits des verlustfreien Facetten-Merges** (Rest von Punkt 7.4,
   [research/large-files.md](https://github.com/stritti/revmesh/blob/main/research/large-files.md)):
   Dateien bis 64 MiB importieren jetzt, und Netze bis 500.000 Dreiecke werden vor der Erkennung
   verlustfrei vereinfacht; darüber hinaus würde indexbasierte Flächen-Speicherung in der Erkennung
   `MAX_RECOGNITION_TRIANGLES` selbst anheben, und fehlerbeschränkte Dezimierung gekrümmter
   Bereiche (hinter einer Dialog-Option) würde organische Scans abdecken — beides abgewogen und
   dort zurückgestellt.
10. **Rausch-adaptive Vorverarbeitung und automatische Ausrichtung** (Roadmap 9.1, 9.2): ein
    Diederwinkel-Profil-Test mit Taubin-Dualpfad, Voxel-Filter und Toleranz-Presets, 3-2-1- /
    Hauptachsen-Ausrichtung undefined sowie 50-µm-Drahtbereinigung — zuerst
    für Scans und schräge Dateien, die heute ein Netz bleiben (8.5); der Druckteile-Korpus
    stoppt dagegen an verrundeten oder gefasten Kanten (Punkt 4 oben), daher rangiert das für
    Druckdateien hinter dem Rest von 8.4 und für Scandaten an erster Stelle.
11. **Breiteres analytisches Vokabular mit stabiler Schnittkonstruktion** (Roadmap 9.3): allgemeine
    Kugeln und Kegel, koaxiale Zylinder-Kegel-Übergänge, Teil-Fillets sowie scharfe Kanten aus
    analytischen Flächenschnitten (Ebene ∩ Zylinder/Kugel/Kegel) statt roher Dreieckskanten —
    der Countersunk-Plate-Misserfolg unter 0,2 mm gaußschem Rauschen im mesh2cad-Selbsttest
    (2 von 3 Seeds fallen auf ein 16.342-Facetten-Netz zurück) zeigt, warum rohe Dreieckskanten
    die Topologie nicht tragen können.
12. **SolidCraft-native Features innerhalb des WASM-Budgets** (Roadmap 9.4): Revolve-, Shell-,
    Sheet-Metal- und Loft-Erkennung; ein optionaler `parry3d-f64`-BVH für In-Memory-Abfragen;
    Verrundungen als Skizzenbögen statt später 3D-Fillet-Ketten; revmesh-convert-Sub-Selektion
    einzelner Regionen.
13. **Abgestufter Fallback, Fidelity-Bericht und Rausch-Benchmarks** (Roadmap 9.5): die partielle
    Erkennung aus 8.2 zu einer dreistufigen Kaskade verallgemeinern (vollparametrisch →
    Hybrid-Facettenkörper → diagnostiziertes Roh-Netz), jede Stufe mit Volumenfehler, RMS,
    Hausdorff-Abstand und Flächenanteil innerhalb der Toleranz; ein CI-Track mit deterministischen
    Rauschstufen (0 / 0,05 / 0,2 mm × 3 Seeds) neben den echten Datei-Korpora aus 8.3.
14. **Optionaler externer KI-Layer über SolidCrafts MCP-Server** (externer Teil von Roadmap 9.5):
    ein Edit-Compile-Render-Check-Loop (CADReasoner-artig) über `solidcraft-cli mcp` für organische
    oder stark verrauschte Restkörper — ein Begleitpaket außerhalb der WASM-Sandbox, nie im Plugin.

15. **Allgemeine Erkennungsmechanismen statt Regeln pro Teil** (Roadmap 11, Literaturrecherche
    2026-12-11, [Allgemeine Konvertierungskonzepte](/de/guide/concepts)): das Holdout-Set
    konvertiert 3 von 50 plus 1 teilweise, und seine Blocker sind die des typischen Sets (auf main
    `eb0c2c0`: gekrümmte Fläche 15, Flächen innen 12, zu viele Silhouettenkanten 5, selbstberührende
    Silhouette 3, geneigt 3, Kantenband 3); die nächsten Gewinne kommen also von
    Mechanismen, die jedes Teil zerlegen — durch Abziehen erklären, den scharfen Kern unter den
    Übergängen erkennen, gekrümmte Bereiche nach ihrer Achse einordnen, Silhouetten aus
    Konturkanten bauen — nicht von noch einem Leser. SolidCraft 0.62.0 hat schon Revolve, Draft,
    Mirror, Sphere, Torus und platzierte Skizzenebenen; das Vokabular ist für diese Teile nicht mehr
    die Grenze, Freiform-Übergänge bleiben eine. Eine externe Analyse (2026-12-17) empfahl
    dieselbe Richtung — erkannte Stücke zu gültigen, bearbeitbaren Konstruktionen zusammensetzen
    statt Leser hinzuzufügen; ihre neuen Teile sind 11.9 und 11.10 (siehe Umsetzungsreihenfolge
    Punkt 5).

## Punkte (stabile Nummerierung — referenziert als `roadmap X.Y`)

1. **Gerüst** (erledigt in v0.1.0-beta.1): Plugin-Pipeline, Dokument-Schreiber, Netz-Fallback, Qualitäts-Gates,
   Releases.
2. **Platten** (erledigt in v0.1.0-beta.1): beliebige Kontur aus geraden Seiten mit runden Durchgangsbohrungen und
   verrundeten vertikalen Ecken.
3. **Erkenner, gegen die Referenz-Werkzeuge geprüft**, ein Erkenner pro Pull Request, jeder mit
   mesh2cads Ausgabe als einer der Referenzen verglichen (`scripts/compare-mesh2cad.sh`, siehe [Entwicklung](/de/development)):
   1. (erledigt in v0.1.0-beta.2) Parameternamen, wie mesh2cad sie schreibt (`base_t`, `fillet_r`, `extrude_len`, …),
      und das Teil bleibt an seiner Stelle in der Datei
   2. (erledigt in v0.1.0-beta.2) Bohrungsreihen, -gitter und -lochkreise als SolidCraft-Muster
   3. (erledigt in v0.1.0-beta.2) Bohrungen mit Senkung und mit Kegelsenkung
   4. (erledigt in v0.1.0-beta.2) Sacklochbohrungen
   5. (erledigt in v0.1.0-beta.2) Langlöcher
   6. (erledigt in v0.1.0-beta.2) Zapfen auf der Oberseite
   7. (erledigt in v0.1.0-beta.2) polygonale Ausschnitte
   8. (erledigt in v0.1.0-beta.2) Aufsätze und rechteckige Taschen (Stufen und andere Taschen später)
   9. (erledigt in v0.1.0-beta.4) Extrusionen entlang X und Y
   10. (erledigt in v0.1.0-beta.4) Boxen, deren Kanten alle verrundet sind (`edge_fillet_r`), mit Durchgangsbohrungen
       darin, und (erledigt in v0.3.0: ein runder Zapfen an einer Seitenwand wird abgezogen, indem die Wand
       nach oben gedreht wird (`plate/bosses.rs::strip_side_bosses`), und als `cylinder` geschrieben,
       der an der Wand-`base_*`-Ausdruck mit der Wand-Außennormale als Achse verbunden wird)
       Zapfen an Seitenflächen
   11. (erledigt in v0.1.0-beta.4–v0.1.0-beta.5) Fasen, Formschrägen und die Verrundungen an einem Zapfenfuß oder einem Bohrungsrand
   12. kombinierte Extrusionen: (erledigt in v0.1.0-beta.5) der Schnitt von Konturen, die entlang X, Y und Z extrudiert
       werden, mit Öffnungen durch sie, geraden Sackloch-Schnitten hinein und runden Bohrungen, und
       (erledigt in v0.1.0-beta.5) Vereinigungen von Konturen, die entlang einer Achse gestapelt sind;
       (erledigt in v0.3.0) sich kreuzende runde Bohrungen in einem kombinierten Teil — die Bohrungen werden per
       Kreis-Konsens aus ihren ecken-teilenden Gruppen gelöst (`combined/holes.rs::crossed_bore`),
       eine Bohrung mit Lücke in ihrer Wand wird akzeptiert, wenn die Lücke im Zylinder einer
       anderen Bohrung liegt, und das Volumen rechnet die Kreuzung einmal — und (erledigt in v0.3.0)
       Dächer und Fasen auf einem Stapel: die Oberkanten des obersten Bands dürfen alle eine Fase tragen
       (`w` auf der Oberseite hinein, `h` an den Wänden hinab — eine Fase, wenn klein, ein Dach,
       wenn die Fasen sich treffen), erkannt in `stack/mod.rs::recognize_chamfer` an einer konvexen
       Oberkante und als ein `Chamfer1` mit `chamfer` (45°) oder `chamfer_w`/`chamfer_h` geschrieben
4. **Prüfung** (erledigt in v0.1.0-beta.4 als `cargo xtask check`, und zur Importzeit in v0.2.0 über die
   In-Sandbox-Selbstprüfung von Punkt 7.1): das neu aufgebaute Teil mit dem Netz durch SolidCrafts `evaluate` vergleichen (Volumen
   und Abweichung), wie mesh2cad es mit CadQuery tut.
5. **Nacharbeitbare Skizzen** — jenseits der Referenzen: jede Skizze vollständig bemaßt und bestimmt, sodass
   sie in SolidCraft nachgearbeitet werden kann. Die Konzepte dahinter und ihre Quellen (Produkte und
   Paper) sind unter [Vergleichbare Werkzeuge → Konzepte aus der Liste, auf revmesh angewendet](/de/guide/comparison#concepts-from-the-list-applied-to-revmesh)
   kartiert:
   1. (erledigt in v0.1.0-beta.6–v0.2.0 für Plattenkonturen und Ausschnitte sowie für die Skizzen von Stapel und Schnitt: eine
      Kontur des Stapel-Bands `k` als `outline_<k>_<i>_len`/`_angle`, eine kombinierte Extrusion entlang
      Achse `a` als `outline_<a>_<i>_len`/`_angle`, ihre Öffnungen als `cutout_<n>_<i>_len`/`_angle` und
      die Kontur eines kombinierten Schnitts als `cut_<n>_<i>_len`/`_angle`) eine
      `Length`-Bedingung pro Seite mit eigenem Parameter (`outline_<i>_len`,
      `cutout_<n>_<i>_len`) und eine `Angle` von der X-Achse der Skizze an der längsten schrägen Seite
      mit eigenem Parameter (`outline_<i>_angle`, `cutout_<n>_<i>_angle`) in
      `polygon_sketch_dimensioned`/`polygons_sketch_dimensioned`
      (`crates/revmesh-core/src/design/sketch.rs`; parallele schräge Seiten teilen ihren Winkel und die
      Knicke eines Rings summieren sich zu 360°, daher ist ein Winkel pro Polygon der unabhängige — und
      die Länge dieser Seite ist dann abgeleitet, beide zu treiben würde die Skizze überbestimmen;
      ebenso, wenn die übrigen Längen und Orientierungen die Richtung dieser Seite bereits festlegen,
      wie die Katheten eines rechtwinkligen Dreiecks, horizontal und vertikal gehalten, es für die
      Diagonale tun, ist auch die Länge der längsten achsparallelen Seite abgeleitet
      (`dimensioned_sides_for_angle`), sodass der Winkel-Parameter bearbeitbar bleibt)
   2. (erledigt in v0.1.0-beta.6–v0.2.0 für Konturen und Ausschnitte) Bogen-Seiten in Konturen und Ausschnitten als
      `SketchCurve::Arc` mit einer `Diameter`-Bedingung, getrieben von `arc_<i>_d` (einer Kontur) bzw.
      `cutout_<n>_arc_<i>_d` (eines Ausschnitts), der Mittelpunkt ein freier Skizzenpunkt, den der
      Löser im Abstand des treibenden Durchmessers von den beiden Ecken der Seite hält (wie die
      Bogen-Mittelpunkte eines Langlochs)
      (`polygon_sketch_arcs`, `crates/revmesh-core/src/design/sketch.rs`; erkannt als
      `ProfileSpec::arcs` in `plate/outline.rs::outline_shape` und als `CutoutSpec::arcs` in
      `plate/holes.rs::cutout_shape`, das einen Ausschnitt-Ring wie eine Kontur liest) — runde
      Konturen (erledigt in v0.4.0: ein Lauf einmal ganz um einen Kreis herum wird als zwei
      gegenüberliegende Ecken mit je einer Halbkreis-Bogen-Seite gelesen, wobei die beiden Bögen
      einen Mittelpunkt teilen und ein `arc_1_d` den `Diameter` treibt) — D-förmige Ausschnitte
      und Ausschnitte mit verrundeten Ecken (erledigt in v0.5.0: ein Ausschnitt-Ring wird
      mit Bogen-Seiten angenommen — eine D-Form aus zwei Ecken eingeschlossen, ein voller Kreis
      ausgeschlossen — oder mit lauter verrundeten Ecken, scharf geschnitten und dann an seinen
      vertikalen Kanten verrundet, `cutout_<n>_fillet_r` pro Radiusgruppe) — konkave Bogen-Seiten
      (erledigt in v0.5.0: eine konkave Seite läuft im Uhrzeigersinn um ihren Kreis,
      und der gegen den Uhrzeigersinn laufende `arc` der Skizze läuft von der fernen Ecke der
      Seite zurück zu ihrer nahen, sodass dieser Bogen die Kerbe ist) — ganze Ellipsen (erledigt in
      v0.5.0: ein Lauf ganz um eine Ellipse wird über Schwerpunkt und
      Kovarianz-Eigenvektoren initialisiert und dann per Gauss-Newton am algebraischen Rest
      eingepasst und als ein `EllipseSpec` ohne Ecken gelesen — in
      `plate/geometry.rs::fit_ellipse`, erkannt in `plate/outline.rs::outline_shape`, geschrieben
      als eine `SketchCurve::Ellipse` mit einem `Length` an der Konstruktions-Mittellinie
      (`ellipse_a`), einem `Radius` an der Kurve (`ellipse_b`) und einem `Angle` von der
      X-Achse der Skizze (`ellipse_angle`), als `ellipse_sketch` in
      `crates/revmesh-core/src/design/sketch.rs`; ein Ausschnitt, der eine ganze Ellipse ist, bekommt
      `cutout_<n>_ellipse_a`/`_b`/`_angle`) — eine Kurve, die kein Kreisbogen und keine ganze
      Ellipse ist (ein Spline, ein partieller Kegelschnitt), ist eine Spline-Seite (erledigt in
      v0.6.0: ein langer sanfter Lauf auf keinem Kreis wird als natürlicher
      kubischer Spline durch so wenige seiner Ecken gepasst, dass alle innerhalb der Toleranz
      bleiben — ein partieller Kegelschnitt ist eine solche Kurve — in
      `plate/spline.rs::fit_spline`, erkannt in `plate/outline.rs::curved_sides` und für
      Ausschnitte wie eine Kontur gelesen in `plate/holes.rs::cutout_shape`, geschrieben als eine
      `SketchCurve::Spline` durch die Stützpunkte, wobei jeder innere Stützpunkt ein fester
      Skizzenpunkt ist, platziert durch `spline_<i>_<k>_x`/`_y` (eines Ausschnitts
      `cutout_<n>_spline_<i>_<k>_x`/`_y`), als `polygon_sketch_arcs` in
      `crates/revmesh-core/src/design/sketch.rs`; ein Lauf, der für eine Spline zu rau ist, oder
      ein ganzer Ring in einem Lauf, der keine Ellipse ist, bleibt ein Netz)
   3. (erledigt in v0.1.0-beta.6–v0.2.0 für Taschen beliebiger geradliniger Kontur, für Stufen von der Oberseite mehrere
      Ebenen tief entlang Z, für gesenkte Bohrungen, die auf der Ebene einer Stufe öffnen — von der
      Ebene gemessen und von ihr gebohrt, eine verrundete Kante auf der Startkante der Tasche verrundet
      — und für Stufen entlang X oder Y, die der Stapel-Erkenner als entlang dieser Achse gestapelte
      Konturen liest) eine Skizze pro Flächenebene: `split_faces` über Unter- und Oberseite hinaus
      verallgemeinern — beliebige Taschen und Stufen, beide als `Pocket<n>Sketch` +
      `Pocket<n>`-Schnitt mit `pocket_<n>_<i>_len` pro Seite geschrieben
      (`recognize/to_design.rs::block_features`; die Ebenen in `plate/prism.rs::step_levels`,
      jede Oberseiten-Schleife in `face_outlines` mit ihrer Ebene versehen, Köpfe von ihrer Mund-Fläche
      aus gemessen in `stepped_hole`), und mit 3.12 kombinierten Extrusionen
   4. (erledigt in v0.1.0-beta.6–v0.2.0 für jede erkannte Art) Oberflächenabweichung pro Fläche im Importbericht, in der Sandbox
      beim Import berechnet: jede erkannte Fläche mit ihrem Label und der weitesten Entfernung ihrer
      Netz-Punkte von der idealen Fläche (`recognize::deviations`: `plate::face_deviations` für Prismen,
      eine rundum verrundete Box meldet ihre verrundete Hülle als "rounded surface",
      `plate::walls_deviations` pro Extrusion und pro Band bei kombinierten und gestapelten Teilen,
      beschriftet `extrude <a> side <i>` / `band <k> side <i>`; `Walls::deviation`; das Volumen
      innerhalb von 1 % bleibt das Gate, Hausdorff in `cargo xtask check`)
6. **Mehr Teile, robust eingepasst** — aus dem Code-Review der Erkenner gegen die Referenzen (das
   extrahierte Know-how ist im Agent-Skill `revmesh-recognition-knowhow` paketiert; die Konzept → Code
   Kartierung mit den Quellen ist [Vergleichbare Werkzeuge → Konzepte aus der Liste, auf revmesh
   angewendet](/de/guide/comparison#concepts-from-the-list-applied-to-revmesh)):
   1. (erledigt in v0.3.0: `prism_axes` in `recognize/axis.rs` passt die dominanten parallelen
      Ebenenpaare per fixed-seed RANSAC an (Schnabel et al. 2007, wie `ransac_circle` für Kreise) —
      eine Facette pro 3-Punkt-Probe, Inlier innerhalb der Toleranz nach Fläche bewertet, die
      gegenüberliegende Ebene als dominante Menge der antiparallelen Facetten, das Teil muss zwischen
      den beiden Ebenen liegen und die Achse abseits jeder Welt-Achse (bis zu drei Kandidaten-Ebenen,
      größte zuerst, damit die dominante Wand einer langen Extrusion nicht ihre Kappen versteckt) —
      und liefert die eigentliche Drehung `Frame`, die diese Achse auf +Z bringt; wenn keine
      Hauptachse passt, läuft `recognize` die Z-Pipeline in diesem Frame und liefert
      `Recognition::Slanted { prism, frame, offset }`.
      Nur auf Erkennungsseite: revmesh schreibt Skizzen auf Ursprungsebenen und
      translate-only-Verschiebungen, daher behält der Import das Netz und meldet, was erkannt wurde
      (`revmesh.slanted`); das Design-Format `solidcraft/84` dreht Bodies im `move` (`rotate_axis` +
      `angle`, als supported geprobt), das ist der Weg zum parametrischen Schreiben)
   2. (erledigt in v0.2.0: ein fixed-seed RANSAC-Kreis in `plate/geometry.rs::ransac_circle`, der den algebraischen
      `fit_circle` ergänzt — 3-Punkt-Minimalproben, Inlier innerhalb der Toleranz, die Iterationszahl an
      das Inlier-Verhältnis angepasst — hinter `round_hole` in `plate/holes.rs`: ein Rand-Ring mit
      wenigen Ecken neben dem Kreis wird auf seinen Inliern eingepasst, wenn mindestens
      `MIN_RING_SEGMENTS` (6) von ihnen eine strikte Mehrheit des Rings sind, ihre Schritte gleichmäßig
      bleiben und die ausgeschlossenen Ecken innerhalb einer Facetten-Pfeilhöhe des Kreises liegen,
      während die eigenen Kanten des Rings das ursprüngliche 50°-Gate behalten, sodass ein ungleichmäßiger
      Exporteur-Rand als runde Bohrung gelesen wird, eine echte Fläche oder Lappung aber abgelehnt
      bleibt: in den eigenen Schleifen einer Fläche werden weniger als `MIN_HOLE_SEGMENTS` (8) Ecken
      zuerst als polygonaler Ausschnitt gelesen, daher bleibt ein Sechseck dort ein Ausschnitt, und die
      flache Seite eines D und der lange Schritt einer ausgelassenen Facette sind weiter ein langer
      Schritt) robuste Kreis-Einpassungen auf Rand-Ringen
   3. (erledigt in v0.2.0: ein Torus um die bekannte Achse ist ein Kreis in der (radialen, axialen)
      Profilebene, daher passt `plate/geometry.rs::fit_torus` ihn als einen an — kleinstes-Quadrate-Kreis
      durch die Ecken des Verrundungs-Bands, abgelehnt, wenn sie auf keinem Kreis liegen — in
      `rounded_rim` für Bohrungsränder (`plate/prism.rs`, mit Tangente an die Bohrungswand und an die
      Fläche geprüft) und in `round_foot` für Zapfenfüße (`plate/bosses.rs`), statt des
      Mittelwerts pro Ecke) analytische Torus-Erkennung für die Verrundungen an Bohrungsrändern und
      Zapfenfüßen
   4. (erledigt in v0.3.0: `outline_shape` in `plate/outline.rs` liefert einen angepassten Radius pro verrundeter
      Ecke und das Design schreibt ein `Fillet<g>` pro Radius-Gruppe mit `fillet_r_<g>` /
      `outline_fillet_r_<g>` — ein gemeinsamer Radius behält das schlichte `fillet_r` /
      `outline_fillet_r` und `Fillet1`) pro-Ecken-Radien in Konturen
   5. (erledigt in v0.3.0: `hole_groups` in `crates/revmesh-core/src/recognize/to_design.rs` schreibt eine Reihe,
      deren Winkel nicht 0° oder ±90° ist, als einzelne Bohrungen, da die Richtung eines Musters in
      SolidCraft kein Ausdruck ist; eine achsparallele Reihe bleibt ein `HoleRow<n>`-Muster)
      Bohrungsreihen in beliebigem Winkel (die Richtung eines Musters ist in SolidCraft kein Ausdruck —
      als einzelne Bohrungen oder auf einer gedrehten Skizze schreiben)
   6. (erledigt in v0.3.0: `closed_loops` in `crates/revmesh-core/src/recognize/mod.rs` lehnt, bevor eine Achse
      probiert wird, ein Netz ab, dessen Kanten nicht von zwei Facetten in Gegenrichtung bedeckt
      sind — Ecken auf einem Sub-Toleranz-Raster verschweißt, T-Junctions eines Exporters über
      ihre Subkanten-Längen gezählt — erkannte Flächen schließen also zu Schleifen; und `check_walls`
      in `plate/prism.rs` lehnt eine Wandfacette ab, deren Grundriss nicht innerhalb der Toleranz
      plus der Pfeilhöhe der runden Wände eine Gerade ist, Wände also ihre Fläche rechtwinklig
      treffen) ComplexGen-artige Topologie-Gates neben exact-or-nothing und der Volumen-Prüfung:
      erkannte Flächen schließen zu Schleifen, Wände treffen ihre Fläche rechtwinklig
7. **Import und Konvertierung**:
   1. (erledigt in v0.2.0: das Manifest fordert `evaluate@0.2`; wird eine erkannte Konstruktion
      in der privaten Sandbox der App gestaget und dort neu aufgebaut (`document.inspect`), bevor sie
      geschrieben wird, und eine Konstruktion, die die App nicht öffnen kann, fällt mit dem Grund im
      Verlustbericht auf den Mesh-Body zurück, Code `revmesh.selfcheck`; Mesh-Body-Importe werden nicht
      geprüft — `self_check` in `crates/revmesh-plugin/src/lib.rs`, schließt Punkt 4 zur Importzeit)
      eine Selbstprüfung in der App-Sandbox: die Capability `evaluate@0.2` anfordern, die erzeugte
      Konstruktion stagen und neu aufbauen, und bei Feature-Fehlern mit dem Grund im Bericht auf den
      Mesh-Body zurückfallen
   2. (erledigt in v0.3.0: `plugin.json` akzeptiert `stl`, `obj` und `ply`; `format.rs` erkennt das Format an
      Dateiname oder den ersten Bytes, und `MeshReader` streamt alle drei gepuffert mit denselben
      Größenlimits wie `StlReader`; `obj.rs` und `ply.rs` (ASCII und binary little-endian) parsen
      in dasselbe `Mesh` mit lokalisierten Zeilen-/Datensatz-Fehlern; `import`, `read_mesh` des
      Plugins und `cargo xtask check` nehmen alle drei; die Plugin-Test-Fixtures
      `block-60x40x6.obj`, `block-60x40x6.ply` und `block-60x40x6-bin.ply` importieren den
      STL-Block unverändert, `obj-bad.obj`/`ply-bad.ply` decken die Fehlerfälle ab) OBJ- und
      PLY-Eingabe neben STL
   3. (erledigt in v0.3.0) OBJ, PLY und ASCII-STL akzeptieren endliche Koordinaten mit doppelter
      Genauigkeit. Der Netz-Fallback erhält Koordinaten auch jenseits des einfachgenauen
      Wertebereichs. Für die parametrische Erkennung gilt der bisherige Koordinatenbereich.
   4. (erledigt in v0.3.0: Dateien bis 32 MiB werden akzeptiert (`MAX_BYTES` in
      `crates/revmesh-plugin/src/lib.rs`) und die Erkennung ist bei `MAX_RECOGNITION_TRIANGLES`
      (≈ 335.000 Dreiecke ≈ 16 MiB binäres STL) in `revmesh-core` begrenzt — `import_mesh` nimmt das
      Netz als Referenz und klont nur in den Mesh-/Unrecognized-Fallback-Pfaden, und `Faces.chords`
      ist von (a, b, middle, length) auf (a, b, mid_z, length) verschlankt; gemessene Spitze ≈ 90 MiB
      bei 16 MiB, innerhalb des 128-MiB-Budgets; mehr bräuchte indexbasierte Flächenspeicherung)
      eine höhere Erkennungsgrenze (heute 335k Dreiecke, `revmesh-core`), indem
      die Indexe, die die Erkennung über Flächen und Wände baut, schlanker werden
   5. (erledigt in v0.3.0: ASCII-STL-Syntaxfehler tragen einen `SyntaxReason` (`stl.rs`), gerendert in der
      Importsprache über `stl.syntax.reason.*` in den Lokalisierungskatalogen; die Dialogoption
      `units` (`plugin.json`) liest Zoll-Dateien als Zoll und skaliert sie direkt auf Millimeter
      (`convert_units`, danach bereichsgeprüft), vermerkt im Bericht als `revmesh.units`)
   6. (erledigt in v0.3.0: die Dialogoption `mode` (`auto`/`mesh`) ist entfallen — `plugin.json` fragt nur
      noch nach `units`; der Import versucht immer die Erkennung und fällt auf den Mesh-Body
      zurück, wo nichts erkannt wird (`revmesh.unrecognized`), die Selbstprüfung der App
      fehlschlägt (`revmesh.selfcheck`) oder das Netz `MAX_RECOGNITION_TRIANGLES` überschreitet
      (`revmesh.too_large`), und der Verlustbericht sagt, welcher Fall eingetreten ist) einen
      Import-Dialog ohne Moduswahl
   7. (erledigt in v0.5.0: das zweite Paket `revmesh-convert` (`crates/revmesh-convert` +
      `plugin/revmesh-convert`, World `command-plugin`), ein `convert`-Befehl in der Ribbon-Gruppe
      Model, der den ausgewählten Body nimmt (`x-solidcraft-selection`); er liest das Netz des
      Bodys mit `model.mesh` (das 16.384-Dreiecke-Transferbudget des Hosts), erkennt es genau wie
      ein Datei-Import und schreibt das Ergebnis in einer `plugin.run`-Transaktion in die offene
      Konstruktion zurück — `timeline.delete` des Import-Features, `parameters.add` der
      Benutzerparameter, `timeline.add` pro Feature mit über die des Dokuments hinaus nummerierten
      Ids (`revmesh-core::convert::plan_convert`), wiedergegebene Schnitte und Bohrungen mit
      `participants`, damit Sibling-Bodies unangetastet bleiben, und ein Volumen-Gate innerhalb
      von 1 % über `inspect.measure` (`convert::volume_gate`, das Gate des Imports selbst); jeder
      Fehler verwirft die ganze Transaktion und die Konstruktion bleibt, wie sie war, ein Body,
      dessen Import-Feature auch andere Bodies baut, wird abgelehnt, und ein nicht erkannter Body
      bleibt ein Netz mit entsprechendem Bericht —
      Issue #70) einen ausgewählten Mesh-Body in der offenen Konstruktion konvertieren

8. **Praxistauglich** — aus dem Produkt-Review beider Plugins am 2026-11-30 (nachdem die
   Clean-Code-Reviews abgeschlossen waren): was darüber entscheidet, ob man ein importiertes Teil
   bearbeiten und daran weiterkonstruieren kann, statt welche Formen erkannt werden:
   1. (erledigt in v0.6.0: `anchored` und `pattern_pos_param` in
      `recognize/to_design.rs` schreiben die Positionen von Bohrungen, Langlöchern, Zapfen, Pads,
      Taschen und Schnitten eines Teils auf dessen Grundparameter — bei einer Platte
      `base_cx`/`base_cy`/`base_z0`, bei einer Kontur ihr Bounding-Box-Grundfläche
      `base_<l>`/`base_c<l>` quer zur Profilebene mit `extrude_0`/`extrude_len` entlang der Achse,
      bei einem Stapel ebenso quer zur Stapelachse mit den Bändern `extrude_<a><k>_*` entlang
      derselben, bei einem kombinierten Teil die `extrude_<a>_*` der Konturen entlang ihrer Achsen
      und der Box-Grundfläche `base_<a>`/`base_c<a>` entlang des Übrigen — die Mitte oder den Abstand
      zur näheren Kante, und ein zentriertes Raster oder eine zentrierte Reihe von der Mitte aus um
      die halbe Spannweite; das Verschieben jedes Teils folgt seiner Basis) Konstruktionsabsicht in den Parametern: eine Bohrung, ein Zapfen oder ein Ausschnitt, der
      auf der Mitte des Teils, auf einer Symmetrielinie oder in gleichem Abstand zu einer Kante
      sitzt, wird als Ausdruck auf den Grundparametern geschrieben (`hole_2_x` = `base_cx`,
      `hole_3_x` = `base_cx + base_x / 2 - 10`), sodass er bei einer Änderung des Grundkörpers
      bleibt, wo der Konstrukteur ihn wollte
   2. (teilweise erledigt in v0.6.0: `partial.rs` verschließt die Durchbrüche
      entlang Z, die kein Erkenner kennt, und die Oberkanten-Kappe (der äußere Wandlauf, dessen obere
      und untere Begrenzungsschleife sich unterscheiden — eine Verrundung oder Fase rundum),
      erkennt das verschlossene Teil und schneidet jedes Merkmal aus seinen eigenen Facetten
      wieder heraus — `mesh_import`, `mesh_convert`, `combine` cut — exakt, innerhalb des
      Volumen-Gates, gemeldet als `revmesh.partial`; Zapfen, Taschen und andere nicht durchgehende
      Bereiche, Verrundungen an der Unterkante, andere Achsen und der Convert-Befehl fehlen noch)
      Teilerkennung: wird der Grundkörper erkannt, ein Merkmal aber nicht, bleibt der
      parametrische Grundkörper und der Bericht nennt, was fehlt, statt das ganze Teil als Netz
      zu importieren — das Volumen-Gate muss dann das fehlende Merkmal berücksichtigen (ein
      Spike klärt, ob der Rest als Netz-Body zusammen mit dem Grundkörper bleiben kann)
   3. (die Tracking-Hälfte erledigt in v0.6.0: `recognize::classify` und das Beispiel
      `recognition_rate` melden die Quote pro Ablehnungsgrund über
      `plugin/revmesh/tests/printables/`, der CI-Job `recognition rate` druckt die Tabelle, und
      `crates/revmesh-core/tests/printables.rs::the_corpus_recognition_rate` hält die Zahlen fest;
      der Korpus selbst wächst noch auf etwa 50 funktionale Teile unter CC0 / CC BY, ergänzt nach
      der README der Printables-Dateien) ein Korpus echter Teile: etwa 50 funktionale Teile
      (CC0 / CC BY, wie in `plugin/revmesh/tests/printables/`), die Erkennungsquote pro Fehlerart
      im CI verfolgt, sodass die offenen Punkte danach geordnet sind, wie oft jede Lücke
      vorkommt
   4. (teilweise erledigt in v0.6.0: Konturen, bei denen nur einige Ecken verrundet
      sind, werden erkannt, mit einem Radius pro Ecke (`0` für eine scharfe Ecke) und einem
      Verrundungs-Feature pro Radiusgruppe ohne Null — `outline_shape` in `plate/outline.rs`,
      `radius_groups` in `recognize/to_design.rs`; ein glattes Durchgangsloch durch einen Zapfen
      auf der Oberseite (mesh2cad 0.33s `through_boss`) ist ein `Hole<n>`, von der
      Zapfen-Oberseite gebohrt, das dem Zapfen folgt, wenn es auf seiner Achse liegt —
      `plate/bosses.rs::plug_bores`, `BossSpec::bores`; eine Kegelsenkung, deren Kegel sich
      durch die ganze Platte zieht, ist eine durchgehende Senkbohrung — `stepped_hole` in
      `plate/prism.rs` akzeptiert den geraden Kegel bis zur Gegenseite; runde Zapfen auf der
      Unterseite (mesh2cads `boss_N_side = -1`), gerade, mit Formschräge, gefast oder mit
      Fußverrundung, werden am umgedrehten Teil abgenommen und von `base_z0` nach unten zeigend
      geschrieben — `plate/mod.rs::recognize_bottom_bosses`, `BossSpec::bottom`; eine Verrundung
      oder 45°-Fase an einigen der vier Oberkanten einer rechteckigen Platte ist erkannt —
      `face_outlines`/`top_fillet_fit` in `plate/prism.rs` passen die Einziehung der oberen Kontur an
      die untere an, `top_fillet_kind` unterscheidet Verrundung von Fase, `check_prism`/`check_walls`
      prüfen Volumen (Level-Set-Integral, `plate::top_edge_removed`) und Oberfläche, und das Design
      schreibt `FilletTop1`/`ChamferTop1` (`recognize/to_design.rs`) — alle vier Kanten benötigen
      dieselbe Eckenverrundung (Kugelachtel-Überblendung, nur bei Verrundungen) oder scharfe Ecken; Kreisbogenseiten in den
      Konturen eines kombinierten Teils (ohne Öffnungen) sind `outline_<a>_arc_<i>_d` — die
      gekrümmten Wände werden wie Bohrungen beiseitegelegt und gegen die Bogenseiten der Kontur
      geprüft, `combined/curves.rs`; eine 45°-Verjüngung unter dem Boden einer Sacklochbohrung ist
      `hole_<n>_chamfer_in` — `combined/holes.rs::find_tapers`, ein `Hole<n>Taper`-Kegelschnitt;
      Bohrungen und Senkungen aus CSG-/Mesh-Boolean-Exporten, deren Nahtecken auf den Sehnen des
      anderen Polygons statt auf dessen Kreis liegen, werden ebenfalls gelesen, und Facetten
      dünner als die halbe Toleranz kippen ein Teil nicht mehr —
      `combined/holes.rs::faceted_circle` (v0.11.0, #276); eine Senkung, deren Mündung auf
      einer Fläche im Inneren eines kombinierten Teils öffnet (nicht auf der Quaderfläche), ist
      `hole_<n>_mouth`, ihr Kegel läuft nur durch leeren Raum weiter —
      `combined/holes.rs::inner_mouth` (v0.11.0, #277);
      ein Schnitt darf Inseln stehen lassen (`Cut::islands`, `cut_<n>_island_<k>_<i>_len`) und
      sein Boden auf eine weiterführende Bohrung öffnen, und eine von Taschen und Schlitzen
      unterbrochene Durchgangsbohrung ist eine Bohrung — `combined/cuts.rs::cut_along`,
      `with_holes`; eine Verrundung oder 45°-Fase an einigen der vier Unterkanten einer rechteckigen Platte ist ebenfalls erkannt — `top_fillet_fit` umgekehrt gelesen (die untere Kontur als Einzug der oberen), geprüft und geschrieben wie die Oberkanten als `FilletStart1`/`ChamferStart1` mit `bottom_fillet_r`/`bottom_chamfer` (v0.7.0); Kanten von Stufen in mittlerer Höhe kombinierter Teile sowie Bohrungen in Stapeln und kombinierten Teilen bleiben, siehe [Noch nicht erkannt](/de/guide/recognition#not-recognised-yet)) die
      häufigen Lücken bei Druckteilen: Verrundungen oder Fasen an nur einigen Kanten,
      verrundete Oberkanten, Bohrungen in Stapeln und kombinierten Teilen
   5. schräge Teile (seit 6.1 erkannt, als Netz behalten): eine Import-Option, die sie an den
      Achsen ausgerichtet als parametrisches Teil schreibt, oder Konstruktionsebenen, sobald die
      angepinnte SolidCraft-Version sie bietet
   6. Bodies über dem Transfer-Budget von `model.mesh` (16.384 Dreiecke) konvertieren:
      stückweises Lesen oder ein größeres Budget, bei SolidCraft angefragt
   7. (erster Schritt erledigt in v0.6.0: das angedockte Panel **Mesh-Bodies** des
      Pakets `revmesh-convert` listet die Mesh-Bodies der offenen Konstruktion — `panel.rs` liest
      sie aus `document.inspect` — und konvertiert den gewählten mit seiner Schaltfläche
      **Konvertieren**; ein zusammen mit anderen importierter Body wird als nicht konvertierbar
      gelistet; SolidCraft 0.62 hat kein Kontextmenü, daher ist das Panel der Ort dafür)
      Auffindbarkeit und hilfreiche Berichte: der Convert-Befehl dort angeboten, wo die
      Mesh-Bodies sind, der Import über *Datei › Öffnen*, sobald SolidCraft
      einem Plugin ein Format überlässt, und eine fehlgeschlagene Erkennung, die nennt, was sie
      blockiert hat und was man versuchen kann (andere Einheit, der Convert-Befehl, ein
      einfacherer Export)

9. **Rauschrobustes, vielseitiges Reverse Engineering** — die fünftstufige Erweiterung aus dem
   Strategie-Review vom 2026-12-02 (Begründung, Evidenz und Referenzen:
   [research/reverse-engineering-strategy.md](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-strategy.md);
   Konzepte gemappt in [Vergleichbare Werkzeuge → Konzepte aus der Liste, auf revmesh angewendet](/de/guide/comparison#concepts-from-the-list-applied-to-revmesh)):
   1. rausch-adaptive Vorverarbeitung (erster Schritt erledigt in v0.9.0: jeder Import
      berechnet jetzt das Diederwinkel-Profil der geteilten Kanten — flach / rechter-Winkel-Knick /
      Streuung — und meldet einen `revmesh.noisy`-Hinweis, sobald der Streuanteil die
      Rauschschwelle passiert, unabhängig vom Erkennungsurteil; das Profil ist rein meldend und
      speist künftig den Dualpfad unten): das Verteilungsprofil der Diederwinkel benachbarter Facetten
      auswerten und den Pfad wählen — gehäuft auf diskreten Werten (saubere CAD-Exporte) auf den
      Roh-Normalen segmentieren und Flächen aus ein oder zwei Facetten erhalten, kontinuierlich
      gestreut (verrauschte Scans) eine Taubin-geglättete Arbeitskopie nur für Normalenschätzung
      und Region-Growing nutzen, die finalen Least-Squares-Fits aber gegen die Roh-Vertices rechnen
      (mesh2cad 0.11.0s Dualpfad); dazu ein zuschaltbarer Voxel-Filter für dichte Scans
      (Detessellates `PointPlaneSketch`), Toleranz-Presets für CAD-Export / 3D-Druck-STL /
      verrauschte Scans mit anpassbaren Winkel-, Projektions- und Stitch-Toleranzen
      (Danxtream/Mesh2CAD-Converter) sowie 50-µm-Drahtbereinigung vor dem Constraint-Solver
      (Detessellates `ConstrainAllPointOnPoint` / `SketcherWireDoctor`)
   2. automatische 3-2-1- / Hauptachsen-Ausrichtung vor der Erkennung (Unmesh, Detessellates
      `MeshPlacement`), die inverse rigide Transformation nur über eine nachgewiesene Host-Funktion (10.3) — baut
      auf 8.5 auf: schräge Teile werden seit 6.1 erkannt, aber als Netz behalten
   3. ein breiteres analytisches Vokabular und stabile Schnittkonstruktion (erster Abschnitt
      erledigt in v0.9.0: Kugelachtel-Eckenverschmelzungen an den Enden von
      Stufenkanten-Behandlungen in mittlerer Höhe, geprüft als Oktant des eigenen Rundungsradius
      der Kante und mit der Stufenkante getragen): allgemeine Kugeln
      (kleine verrauschte Teilflächen zu einer Kugelregion verschmolzen) und Kegel
      (Normalenstrahl-, algebraische und konstante-Normalenwinkel-Fits mit robuster nichtlinearer
      Verfeinerung), koaxiale Zylinder-Kegel-Übergänge anhand des Normalen-zu-Achse-Winkels,
      schmale Teil-Fillets zwischen zwei Ebenen (mesh2cad 0.11.0–0.34.0), und scharfe Kanten /
      Kreiskonturen aus analytischen Flächenschnitten (Ebene ∩ Zylinder, Ebene ∩ Kugel,
      Ebene ∩ Kegel, Dreifach-Ebenen-Schnitt) statt roher Dreieckskanten — ein einzelner verrauschter
      Vertex, an dem Kegel und Bohrungswand sich berühren, genügt, um einen B-Rep-Aufbau
      kollabieren zu lassen (mesh2cads `countersunk_plate` bei 0,2 mm Rauschen fällt in 2 von 3
      Seeds auf 16.342 Facetten zurück)
   4. SolidCraft-native Features innerhalb des WASM-Budgets (128 MiB RAM, 120 s Deadline, 10¹¹
      Fuel): Revolve (eine koaxiale Folge aus Zylindern, Kegeln, Kreisringen und senkrechten
      Ebenen als eine Halbschnitt-Skizze), Shell (gegenüberliegende parallele Flächen mit
      konstantem Normalenabstand, mit zentralem `shell_t`), Sheet-Metal-Flanges (konstante
      Biegeradien zwischen planen Schenkeln) und Loft (Detessellates `MeshCSToSplines`-
      Querschnitt-Splines); ein optionaler `parry3d-f64`-BVH (und `csgrs`) für In-Memory-Abstands-,
      Raycast- und Schnitt-Abfragen; Verrundungen als Bögen in der Grundskizze statt später
      3D-Fillet-Ketten; revmesh-convert-Sub-Selektion einzelner Regionen statt ganzer Bodies
   5. abgestufter Fallback mit In-Memory-Fidelity-Bericht und Rausch-Benchmarks: vollparametrischer
      Feature-Baum → Hybrid-Facettenkörper (8.2s partielle Erkennung verallgemeinert: erkannte
      Vertices auf die gefitteten Flächen gesnappt, nicht erkannte Sub-Netze als Mesh behalten) →
      diagnostiziertes Roh-Netz, jede Stufe mit Volumenfehler, RMS und Hausdorff-Abstand sowie dem
      Flächenanteil innerhalb der Toleranz, abgesichert durch mesh2cads Schwellen (Volumen ≤ 1 %,
      Abweichung ≤ max(4·Tol; 0,1 mm)); CI-Tracks neben den echten Datei-Korpora aus 8.3 (ABC,
      Fusion 360 Gallery, MCB, Thingi10K-Stichproben) mit deterministischen Rauschstufen
      (0 / 0,05 / 0,2 mm gaußsch × 3 Seeds) und Scan-Artefakten. Ein optionaler externer KI-Edit-Loop
      (CADReasoner-artiger Edit-Compile-Render-Check mit Best-so-far über `solidcraft-cli mcp`,
      PLLM-artiges Selbsttraining auf ABC) verfeinert organische Restkörper außerhalb der Sandbox —
      ein Begleitpaket, nie im Plugin

10. **Geprüfte, editierbare Rekonstruktion (Peer Review, 2026-12-02)** — präzisiert Punkt 9:
    1. Baseline, bidirektionale flächengewichtete Fidelity-, Topologie-, Parameteränderungs- und
       Ressourcen-Gates; fehlende Validierung ist kein Erfolg; Original bei fehlgeschlagenem Ersetzen erhalten.
    2. bestehende Recognition-/Spec-/Design-/Report-Verträge zu begrenztem neutralem ModelPlan und
       versioniertem ConversionReport weiterentwickeln; Host-Abbildung isolieren, kein Komplettumbau.
    3. Capability-Matrix gegen angepinnten Host testen; beliebige rigide Platzierung nur bei Nachweis,
       sonst Netz erhalten oder explizit neu ausrichten; keine Rotation durch Move1 voraussetzen.
    4. inkrementelle Geometry IR mit Flächenbelegen, Nachbarschaft und Unsicherheit; lokale Rauschmodelle,
       deterministische Ausrichtungshypothesen, skalengerechte Drahtbereinigung und begrenzte Kegelschnitte.
    5. Feature-Kandidatengraph mit gemessenen Constraints und Editierbarkeitstests; Revolve vor
       erweiterten Features, nur gültige unterstützte Pläne wählen, bestehende Parameternamen erhalten.
    6. exakten/angenäherten parametrischen Solid, Teilerkennung, Facetten-Solid und erhaltenes Netz
       unterscheiden; Restflächen als separate Referenzen, sofern kein gültiger verbundener Solid nachgewiesen ist.
    7. Shell/Loft/Sweep und Multi-Body nach Validierung; Sheet Metal nur als Machbarkeitsstudie,
       keine unbelegten Fertigungsparameter; räumliche Indizes vor Abhängigkeitseinführung messen.
    8. optionale externe typisierte MCP-Planvorschläge in isolierten Dokumenten mit deterministischer
       Abnahme, begrenzten Iterationen und expliziter Einwilligung zur externen Datenübertragung; Training zurückgestellt.

11. **Allgemeine Erkennungsmechanismen (Literaturrecherche, 2026-12-11)** — aus
    [Allgemeine Konvertierungskonzepte](/de/guide/concepts); jedes Paket im
    [Backlog](https://github.com/stritti/revmesh/blob/main/research/reverse-engineering-backlog.md)
    (RM-033–RM-040; RM-041–RM-044 aus der externen Analyse vom 2026-12-17,
    [Research](https://github.com/stritti/revmesh/blob/main/research/external-analysis-2026-12-17.md)).
    In Arbeit seit 2026-12-11. Erfolg wird am Holdout-Korpus
    (`corpus/printables-holdout.json`) mit den bestehenden Exakt-oder-nichts-, Volumen- und
    Rebuild-Gates gemessen. Stand auf main `ab10a87` (2026-12-11): 20 von 108 Korpusteilen werden
    konvertiert (typisch 7/45, Holdout 3/50 plus 1 teilweise, Prusa 2/6, geprüft 7/7). Gemergte
    Vorarbeit (v0.11.0): Bohrungen und Senkungen aus CSG-Exporten und innere
    Senkungsmündungen (#276, #277, siehe 8.4) brachten Teile in beiden Sets eine Stufe weiter,
    kippten aber keins. Versucht und verworfen: die Passtoleranz gekrümmter Wände 2–3× zu lockern
    für Wände mit verrauschten Eckrundungen (rund 270 typische und 550 Holdout-Wandgruppen passen
    erst bei 2–6× Toleranz) kippte 0 Teile und ließ mehrere Holdout-Teile früher scheitern;
    Rauschen ist dort also nicht der Blocker. Verbleibende Blocker auf diesem Stand: typisch
    gekrümmte Fläche 12, Flächen im Inneren 8, zu viele Silhouettenkanten 8, offene Silhouette 3;
    Holdout gekrümmte Fläche 15, zu viele Silhouettenkanten 9, Flächen im Inneren 8, offene
    Silhouette 6, Kantenband 3, geneigt 3. Stand auf main `eb0c2c0` (2026-12-17, v0.12.0):
    21 von 108 werden konvertiert (typisch 8/45, seit das AD5X-Gehäuse wieder nachgebaut wird,
    Holdout 3/50 plus 1 teilweise, Prusa 2/6, geprüft 7/7), jedes erkannte Teil in SolidCraft 0.67.0
    nachgebaut; Blocker typisch Flächen im Inneren 14, gekrümmte Fläche 12, Kantenband 3, zu viele
    Silhouettenkanten 3; Holdout gekrümmte Fläche 15, Flächen im Inneren 12, zu viele
    Silhouettenkanten 5, selbstberührende Silhouette 3, geneigt 3, Kantenband 3:
    1. Host-Feature-Proben über RM-007/008 hinaus: Revolve, Extrude-Taper, Draft, Mirror, Sphere,
       Torus, Shell und Skizzen auf platzierten Ebenen, jede über `evaluate` gestagt und als
       supported/unsupported festgehalten (RM-040) — erledigt (v0.11.0, #285)
    2. Silhouetten aus den Konturkanten des Meshs mit robuster 2D-Boolescher Operation
       (Martínez–Rueda–Feito, z. B. `i_overlay`) und Linien-/Bogen-Segmentierung (Rosin & West) vor
       der Kantengrenze — gegen `too_many_edges` und `silhouette_open` (RM-036) — in Arbeit seit
       2026-12-11. Erster Schritt gemergt (v0.11.0, #279): das Raster beim Zerschneiden folgt
       der Median-Kante und trägt jede Kante nur in die Zellen ein, die sie berührt, sodass dichte
       Bögen neben langen Seiten nahezu linear zerschnitten werden; die Kantengrenze stieg von 4096
       auf 65536 (mit einer Grenze für Kandidatenpaare), und das Weglassen fast kollinearer Ecken
       begradigt fein vernetzte Bögen nicht mehr zu Sehnen. 8 typische und 8 Holdout-Teile kommen
       über die Silhouetten-Stufe, noch keins kippt (sie stoppen an `silhouette_open` und
       `cuts.inside`). Zweiter Schritt (v0.11.0, #281): wo Zerschneiden und
       Verketten eine Silhouette nicht schließen (dünne Schichten fast deckungsgleicher Facetten
       in Kantenansicht oder mehr Kreuzungen, als es zerschneidet), entscheidet die exakte
       Vereinigung der Randschleifen der zugewandten Dreiecke (`i_overlay`, Ecken auf ein Raster
       von einem Viertel der Toleranz gerundet und danach auf die eigenen Ecken des Meshs
       zurückgesetzt), abgelehnt ab 2^20 Kantenkreuzungen oder wenn ein Ring sich selbst
       berührt; gegenüber #279 kommen 3 typische und 6 Holdout-Teile weiter (meist
       `silhouette_open` → `cuts.inside`), keins scheitert früher oder ändert sein Ergebnis,
       noch keins kippt; die Linien-/Bogen-Segmentierung bleibt offen
    3. Volumenzerlegung: das Teil als Hülle der extrudierten Silhouetten minus Abtragsvolumen, die
       eine Zellzerlegung an den eigenen Flächenebenen findet (ASV, Sakurai, Woo), jedes
       Abtragsvolumen rekursiv als Schnitt erkannt — gegen `cuts.inside` (RM-033) — in Arbeit
       seit 2026-12-12. Erster Schritt (v0.11.0): ein inneres Stück, das entlang keiner
       Achse ein einzelner Schnitt ist, wird in Scheiben entlang einer Achse zwischen seinen
       eigenen Flächenebenen gelesen; die Kontur jeder Scheibe ist der Schnitt der
       Kontur-Schnittmenge minus dem Netzschnitt (und minus den schon gefundenen Schnitten), wo
       die Wände des Stücks ihn begrenzen (`i_overlay`), sodass Böden in beide Richtungen
       (Hinterschnitte) und Wände an anderen Features keine eigene Regel brauchen; Scheiben mit
       gleicher Kontur verschmelzen, höchstens 16 Schnitte je Stück, und die Scheiben müssen jede
       Facette des Stücks begrenzen. Ein Stück, das nichts erklärt und eine Export-Nadel ist
       (unter 0,1 mm quer, kein flacher Streifen, alle zusammen unter 10⁻⁴ des Volumens), bleibt
       außen vor. Ein Stück, das kein gerader Schnitt und keine Scheibe erklärt, kann ein
       gekrümmtes Abtragsvolumen sein — eine Kugelschale etwa: der kinematische Klassifikator
       fitet sie, und die Spezifikation zieht das Volumen des Stücks (am Rand geschlossen) exakt
       ab, als Kugelschnitt geschrieben (`CurvedCut`). Auf dem Korpus gemessen: bisher 0 Kipps —
       die verbleibenden inneren Stücke sind gemischte gekrümmte Patches, die die Zellzerlegung
       zuerst splitten muss. Zweiter Schritt (v0.11.0): ein gemischtes Reststück, das kein
       Slab und kein gekrümmter Fit erklärt, wird an seinen eigenen Flächenebenen entlang der
       gröbsten Achse in Zellen gesplittet (höchstens 16), Facetten an den Schnittebenen
       geclippt, sodass eine überspannende Wand in jeder Zelle getrimmt gelesen wird; jede Zelle
       einzeln gelesen — ein gerader Schnitt, Scheiben oder ein gekrümmtes Abtragsvolumen; eine
       Kugel-Zelle nur, wenn ihre Kugel im Zellen-Intervall liegt oder der Teil außerhalb kein
       Material enthält. Auf dem Korpus gemessen: 0 Kipps, keine Blocker-Änderungen gegen main. Gegen main `2b13e40`: 2 typische und 1 Holdout-Teil kommen über `cuts` hinaus,
       keins scheitert früher oder ändert sein Ergebnis, noch keins kippt; nächster Blocker dort
       ist `cuts_overlap` (Scheiben neben Schnitten entlang anderer Achsen) und Stücke, deren
       Wände nicht alle zu einer Achse parallel sind; dritter Schritt (v0.12.0): Schnitte entlang einer Achse, die die Stücke doppelt
       oder verschachtelt gelesen haben (die zwei Wände eines Schlitzes, eine tiefere Tasche in
       einer breiteren von derselben Fläche), werden zusammengeführt — die schmalere entfällt oder
       wird auf den Teil jenseits der breiteren gekürzt —, und Schnitte entlang aller drei Achsen
       dürfen sich an einer Stelle kreuzen (das Volumen gibt den gemeinsamen Teil per
       Inklusion-Exklusion zurück); eine Scheibe, deren Schnitt sich entlang einer schrägen oder
       gekrümmten Fläche einer anderen Kontur ändert, wird als Vereinigung ihrer Schnitte gelesen,
       und Folgen solcher Scheiben als ein Schnitt, wo das Netz in der Vereinigung kein Material
       hält. Gegen main `b1d9a59`: `cuts_overlap` 2 → 0 typisch und 1 → 0 Holdout, 2 Holdout-Teile
       kommen weiter (bis `holes_and_arcs` und `edge_bands`), 1 Holdout-Teil scheitert früher
       (zwei deckungsgleiche Schnitte, mit denen es gelesen wurde, widersprachen seinen eigenen
       Endflächen), keins ändert sein Ergebnis; die meisten Stücke in `cuts.inside` haben Wände
       parallel zu einer Achse, nächste Blocker sind die Prüfung nach den Schnitten und Zapfen,
       die in einer Tasche stehen; vierter Schritt (v0.12.0): ein Stück nur aus Böden
       oder Decken (seine Wände liegen auf den Seiten der Umrisse) wird ebenfalls in Scheiben
       gelesen — sein Abtragsvolumen läuft bis zur Fläche der Box weiter, stuft sich an den
       Netzflächen und den quer liegenden Umrissseiten darüber ab und reicht durch jeden
       Scheibenschnitt, der den von seinen Enden begrenzten überlappt — und ein Schnitt entlang
       einer Achse erklärt nur ein Stück, das er entlang dieser Achse ganz überspannt (darüber
       hinauslaufende Wände gehören zu einem anderen Schnitt). Gegen main `f7d4ac4` mit #301:
       1 typisches und 1 Holdout-Teil kommen weiter (bis `edge_bands` und `holes_and_arcs`),
       keins scheitert früher oder ändert sein Ergebnis; von 300 zufälligen Voxelteilen werden
       34 mehr als Kombination erkannt, alle in SolidCraft 0.67.0 nachgebaut; fünfter Schritt
       (v0.13.0): blinde Abtragsvolumen mit gekrümmter Decke oder gekrümmtem Boden — ein
       waagrechter Rundschlitz, der unten austritt, eine runde Rille, die oben austritt, beide
       enden im Teil. Ihre runden Wände werden als gekrümmte Wände beiseitegelegt, also ist jede
       ebene Endfläche ein Stück nur aus Enden, dessen Schnitt bis zur Fläche der Box weiterläuft;
       zwei solche Läufe entlang einer Achse, die einander zugewandt sind und deren Umrisse
       ineinander liegen, sind jetzt die beiden Enden eines Schnitts und enden aneinander (der
       Umriss hält die Silhouetten beider Enden), und ein Reststück, das die bisher gefundenen
       Schnitte schon begrenzen (eine vom Exporter geteilte Endfläche), braucht keinen eigenen
       Schnitt. Gemessen an einer neuen Blindfamilie (`scripts/blind-parts.py --families
       terrace`: verschachtelte und nebeneinander liegende Taschen, gestapelte Stufen, Tunnel,
       Rillen, Bogenschlitze): gestufte Decken wurden schon gelesen (alle verschachtelten,
       nebeneinander liegenden und gestapelten Teile); mit diesem Schritt gehen die Seeds
       101/202/303 von 51 → 57, 100 → 103, 93 → 99 und der frische Seed 9090 (terrace, box,
       lathe) von 212 → 221 von 238, keins verloren, alle 24 neuen Teile in SolidCraft 0.67.1
       nachgebaut. Korpus unverändert: seine `cuts.inside`-Stücke sind keine gekrümmten Decken,
       sondern Terrassen mit Exportrauschen (Böden 2 µm auseinander, doppelte Innenwände),
       Stiftspitzen und Zapfen in Taschen. Nach diesem Schritt erneut gemessen (v0.13.0):
       blinde Bogenschlitze (runde Decke über einem rechteckigen Schlitz) werden meist schon
       gelesen (5 von 7 blinden auf den Seeds 101/202/303, die übrigen 2 enden bei
       `cuts.inside`); eine neue Blindfamilie (`--families bowl`: Kugelmulden in einer Fläche,
       Mulden im Boden einer Tasche, Kugelkopf-Sacklöcher, Durchgangslöcher unter einem
       Kugelsitz, eine Mulde über eine Kante) wird für 1 von 120 Teilen gelesen, und `curved_cuts`
       oder `cells` auszuschalten ändert keins der 240 Terrassen- und Muldenteile: die Facetten
       einer Kugel erreichen die Schnittstufe nie — Ober- und Stufenbänder, Bohrungen und
       Verjüngungen nehmen sie, oder die Flächenprüfung lehnt sie als geneigt ab; sechster Schritt
       (v0.13.0): konkave Kugelflächen werden vor den Bändern, Bohrungen und Silhouetten
       beiseitegelegt — ein Flecken von Facetten, die entlang keiner Achse zeigen, deren Ecken alle
       auf einer angepassten Kugel liegen, in beide Richtungen gekrümmt (auch die Ecken eines
       groben Zylinders liegen auf einer Kugel), jede Facette ihrem Mittelpunkt zugewandt, der
       Rand auf höchstens einer Flächenebene je Achse, und der Rest der Kugel trifft keine andere
       Fläche — und jeder wird ein Kugelschnitt mit dem analytischen Volumen der Kugel innerhalb
       dieser Flächenebenen (ein grober Flecken zeigt sich in der Volumenprüfung); die
       Silhouetten sehen den Flecken weiterhin, so ist die Mündung einer Kugel keine Öffnung.
       Blinde Seeds 101/202/303 (alle vier Familien) gehen von 327 → 403 von 474, keins verloren,
       alle in SolidCraft 0.67.1 nachgebaut: Mulden 25/25, Mulden im Taschenboden 28/28,
       Kantenmulden 23/26; Korpus unverändert. Offen: Kugeln, die auf eine Bohrung treffen
       (Kugelkopf-Sacklöcher, Kugelsitze), deren Rand auf einem Zylinder liegt.
       Fasen und Rundungen am Taschenboden und an der Hohlraumdecke (v0.13.0, #333, #338)
       sind mit Fixtures beim Neuaufbau und nach Maßänderungen in SolidCraft 0.68.0 geprüft.
       Die nächsten `cuts.inside`-Blocker bleiben offen.
    4. Übergangsunterdrückung: Rolling-Ball-Streifen mit konstantem Radius (Zylinder, Torus,
       Kugelecken) über Krümmung und Tangentialität finden, zu einem scharfen Kern entfernen, den
       die vorhandenen Leser erkennen, und als Fillet-/Chamfer-Ketten zurückschreiben (Zhu & Menq,
       Kós–Martin–Várady) — gegen `curved_surface`, wo der Rest ein Übergang ist, und `edge_bands`
       (RM-034) — Erkennung, scharfer Kern für Ebene–Ebene-Übergänge und Fillet-Rückschreiben
       erledigt (v0.11.0); rotationssymmetrische Ring-Übergänge und stabile Kantennamen für die
       geschriebenen Übergänge erledigt (v0.12.0, #296, #298); eingeschnürte Kerben und
       grobe Zapfenwände erledigt (v0.12.0); Rückfall ohne Ring-Übergänge erledigt
       (v0.12.0); ungleichmäßig vernetzte gerundete Bohrungsränder im Ring-Kern selbst erledigt
       (v0.13.0); bisher 0 gekippte Korpusteile; offen: Ringe, die an anderen
       Übergängen enden, schräge Achsen (siehe Ausführungsreihenfolge Punkt 5)
    5. kinematische Flächenklassifikation per Liniengeometrie (Pottmann et al.): Rotations-,
       Zylinder-/Extrusions-, Kugel- und Schraubflächen mit ihrer Achse in geschlossener Form, für
       Revolve, gedrehte Moves und platzierte Skizzenebenen — gegen gedrehte `curved_surface`-Teile
       und `tilted` (RM-035) — Klassifikation erledigt (v0.11.0, #287), genutzt für Kugel-Cuts
       (11.3); ganze Drehteile als ein Revolve erledigt (v0.12.0); Revolve als Feature innerhalb
       eines Teils, gedrehte Moves und platzierte Skizzen bleiben offen
    6. eine gemeinsame Segmentierung für alle Leser: hybride Variational Shape Approximation und
       Multi-Modell-Fitting (VSA, Wu & Kobbelt, Attene et al., PEARL, Progressive-X) mit MDL-Score,
       das Surface-IR Stück für Stück erweitert (RM-037)
    7. Beziehungen der Konstruktionsabsicht: GlobFit-artige Erkennung von parallel/koaxial/gleichem
       Radius, Constraint-Beautification, Symmetrie- und Regelmäßigkeitserkennung, geschrieben als
       Mirror, Pattern und gemeinsame Parameter (RM-038)
    8. begrenzte Suche über Boolesche Kombinationen erkannter Halbräume (Shapiro & Vossler,
       Buchele & Crawford, InverseCSG, Szalinski) für die Kandidatenauswahl (RM-039)
    9. residuengetriebene Stückverteilung: jedes Stück, das `cuts.inside` übrig lässt, wird jedem
       vorhandenen Leser angeboten (Drehteil, Ring-Übergänge, Platte/Prisma, kinematische Klassen),
       das Residuum nach jedem übernommenen Stück neu berechnet, jeder Schritt am ganzen Modell
       geprüft (die Steuerschleife von PS-CAD, ohne sein Netz) — gegen `cuts.inside` (RM-041) —
       Schritt 1 gemessen (v0.12.0, 2026-12-18, [Recherche](https://github.com/stritti/revmesh/blob/main/research/piece-dispatch-2026-12.md),
       `examples/piece_dispatch.rs`): von den 70 Stücken, die 25 `cuts.inside`-Teile unerklärt
       lassen, nehmen die vorhandenen Leser 2, kein Teil würde kippen; zwei Drittel lassen sich ohne
       3D-Boolesche Operation nicht zu einem Körper schließen (ihr Rand liegt auf gekrümmten oder
       facettierten Rumpfflächen), und keines ist eine einzige kinematische Fläche. Die Schleife
       (Schritt 2) wird nicht gebaut; sie wartet auf einen Leser gemischter gekrümmter Abtragsstücke
    10. parametrischer Flächenanteil und Ablation: der Anteil der Oberfläche jedes Teils, der
        parametrisch geschrieben wird, neben der Rate berichtet (pro Teil, und je Set als
        Mittel der Teile und flächengewichtet; nie auf Kosten der Treue), und jeder Mechanismus einzeln
        gemessen (Leave-one-out auf allen Korpus-Sets und den Blind-Generatoren: Rate, Stufe,
        Flächenanteil, Treue, Parameteränderungen, Zeit, Spitzenspeicher) — Messung für ganz
        Punkt 11 (RM-042) — erledigt (v0.12.0): `surface_share`/`area`/`core_share` in
        `corpus/results.json`, der Baseline und dem PR-Kommentar, Abschalter nur in den
        Messbeispielen (`revmesh_core::ablation`), blind in SolidCraft gebaute Teile
        (`scripts/blind-parts.py`) und der Läufer (`scripts/ablation.py`, ein frischer Seed je
        Experiment). Erster Lauf 2026-12-18 ([Recherche](https://github.com/stritti/revmesh/blob/main/research/surface-share-ablation-2026-12.md)):
        Anteil = Quote plus Teilerkennungen im Korpus; Drehteil, Drehteil-Bohrungen, Scheiben,
        Ring-Übergänge, scharfer Kern und eingeschnürte Kerben verlieren je Teile, wenn abgeschaltet;
        `curved_cuts` und `cells` zeigen keine Wirkung (noch kein Blindteil hat ihre Merkmale);
        Ring-Übergänge verderben außerdem vier Blindteile, die ohne sie konvertieren — ein
        Rückfall ohne sie ist erledigt (v0.12.0): alle vier konvertieren, Blindteile 65 → 69 von 78

Einen Mesh-Body, der bereits in der offenen Konstruktion liegt, direkt zu konvertieren (nicht nur
eine STL-Datei) ist als Roadmap 7.7 geliefert (schließt
[Issue #70](https://github.com/stritti/revmesh/issues/70)); die Ergebnisse des Spikes — zweites
Paket mit der `command-plugin`-World, Body über `model.mesh` lesen, über
`timeline.add`/`timeline.delete` zurückschreiben, Auswahl über `x-solidcraft-selection` — stehen
in
[research/convert-mesh-body.md](https://github.com/stritti/revmesh/blob/main/research/convert-mesh-body.md).

Beiträge sind sehr willkommen: Bug-Reports, STL-Dateien, die schlecht importieren, Erkenner, Doku.
Fang an mit [CONTRIBUTING.md](https://github.com/stritti/revmesh/blob/main/CONTRIBUTING.md).
