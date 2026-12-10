---
title: "revmesh | Reverse Engineering"
lang: de
---

# Strategie für editierbare CAD-Rekonstruktion

**Technisches Strategiepapier · Dezember 2026 · Entwurf zur Projektfreigabe**

![Schematische Entwicklung eines triangulierten Bauteils zu analytischen Regionen und einem parametrischen Modell](figures/mesh-to-cad.svg)

## Kurzfassung

Revmesh soll aus polygonalen Netzen nachvollziehbare, maßhaltige und tatsächlich editierbare CAD-Konstruktionen erzeugen. Das Projekt bleibt eine deterministische, offlinefähige Rust/WASM-Lösung für SolidCraft. Geometrieerkennung, konstruktive Interpretation und Host-Ausgabe werden schrittweise voneinander getrennt. Entscheidend ist nicht die Anzahl erkannter Primitive, sondern die Qualität des tatsächlich neu aufgebauten Modells.

Die Weiterentwicklung baut auf bestehenden Recognizern, parametrischen Skizzen, realen Testkorpora und dem In-Place-Werkzeug revmesh-convert auf. Neue Rekonstruktionsverfahren werden erst nach Einführung belastbarer Validierungs- und Ressourcengrenzen freigegeben. Unsichere Geometrien bleiben erhalten; ein optionaler externer KI-Agent kann später zusätzliche Hypothesen liefern.

**Status:** Dieses Papier beschreibt die Zielarchitektur und den geplanten Ausbau gemäß [PR #179](https://github.com/stritti/revmesh/pull/179). Es ist kein Nachweis bereits implementierter Funktionen oder gemessener Leistungswerte.

## 1. Ausgangslage und Produktvision

Revmesh importiert STL-, OBJ- und PLY-Netze in SolidCraft. Die gemeinsame Rust-Engine erkennt analytische Merkmale und rekonstruiert eine Feature-Historie. Revmesh-convert ergänzt die Konvertierung vorhandener Mesh-Bodies im geöffneten Dokument. Bestehende Erkennungslogik, der parametrische Design-Builder, die Loss Reports und die Testinfrastruktur bleiben Ausgangspunkt.

Das Projekt unterscheidet drei Eingabeklassen: saubere CAD-Tessellationen, funktionale 3D-Druckmodelle und verrauschte bzw. unvollständige Scans. Die ersten beiden sind vorrangig; beliebige organische Freiformen sind kein Ziel für die erste stabile Version.

| Ziel | Konsequenz |
|---|---|
| Maßhaltigkeit | Oberflächen, lokale Maße und Topologie prüfen |
| Editierbarkeit | Sinnvolle Parameter und Beziehungen rekonstruieren |
| Zuverlässigkeit | Original bei nicht nachgewiesener Rekonstruktion erhalten |
| Portabilität | Reine Geometrie und Planung unabhängig vom Host halten |
| Offline-Fähigkeit | Keine externen Dienste für Kernfunktionen voraussetzen |

**Design Intent:** Aus einem Mesh lässt sich die ursprüngliche Konstruktionshistorie nicht eindeutig ableiten. Revmesh erzeugt deshalb eine plausible, geometrisch validierte Historie. Gleich große Bohrungen können beispielsweise über einen gemeinsamen Parameter beschrieben werden, wenn die Messdaten und die Toleranz dies unterstützen.

**Stand der Planung:** Die Strategie beruht auf dem in PR #179 überprüften Stand. Seitdem sind die Achs-Ausrichtung für schräge Importteile (Roadmap 8.5) und revmesh v0.8.0 in `main` angekommen. Der derzeitige SolidCraft-Pin ist v0.60.2. Die weiterführende Ausrichtung und Host-Unterstützung in diesem Papier sind Planungsziele; maßgeblich bleiben die versionierte Roadmap und der aktuelle Projektstand.

## 2. Zielarchitektur

![Geometrie-Pipeline von Mesh-Diagnostik über IR und Modellplan bis zur Host-Validierung](figures/architecture.svg)

Der Core bleibt die einzige Quelle für Geometriealgorithmen. Der Importer und das Convert-Plugin übernehmen die Host-Integration, nicht die Erkennungslogik. Eine Neuentwicklung aller bestehenden Recognizer ist ausdrücklich nicht vorgesehen.

| Baustein | Verantwortung |
|---|---|
| Mesh / Preprocessing | Parsing, Topologie, Rauschdiagnose, Arbeitsrepräsentation |
| Fitting / Alignment | Lokale Bezugssysteme, robuste analytische Flächenmodelle |
| Geometry IR | Flächenparameter, belegende Regionen, begrenzte Ränder, Nachbarschaft und Unsicherheit |
| ModelPlan | Typisierte Operationen, Parameter, Constraints, Abhängigkeiten, Koordinatenrahmen |
| Host-Adapter | Übersetzung unterstützter Pläne in SolidCraft-Operationen für beide Plugins |
| Validator / Report | Tatsächlicher Rebuild, Fidelity, Editierbarkeit, Ressourcen, Ergebnisstatus |

**Architekturregel:** Ein Zylinder ist zunächst geometrischer Befund. Ob er eine Bohrung, Noppe, Rundung oder einen Drehkörper beschreibt, wird erst bei der Feature-Synthese entschieden. Mehrere Kandidaten dürfen dieselbe Region interpretieren; ungültige oder nicht unterstützte Kandidaten werden vor einer Qualitätsbewertung verworfen.

Die Einführung beginnt mit einer vertikalen Scheibe: vorhandene Plattenerkennung → neutraler ModelPlan → bestehende SolidCraft-Ausgabe. Regressionstests müssen dieselben Parameter und geometrisch gleichwertige Ergebnisse nachweisen. Erst danach wird die Geometry IR für Ebenen und Zylinder erweitert.

## 3. Robuste Geometrie und Design Intent

**Eingangspipeline.** Vor dem Fitting werden nicht endliche Koordinaten, degenerierte und doppelte Facetten, offene Ränder, Non-Manifold-Kanten, zusammenhängende Komponenten und lokale Rauschindikatoren erfasst. Das Original bleibt die Referenz. Für saubere CAD-Exporte bleibt der strikte Pfad erhalten. Bei Scans können lokal geschützte Taubin-Normalen, Huber/IRLS-Fitting und begrenztes RANSAC verwendet werden; Voxel-Stichproben dienen nur der Hypothesenerzeugung.

**Ausrichtung.** Flächengewichtete PCA, dominante Ebenen und Zylinderachsen liefern mehrere Kandidaten. Symmetrien und instabile Eigenwerte benötigen deterministische Auswahlregeln. Originalposition und -orientierung sind standardmäßig zu erhalten. Eine explizite Ausrichtung an Weltachsen ist eine andere Operation. Eine beliebige Rotation darf nicht ohne Host-Nachweis als Move1 ausgegeben werden.

**Analytik.** Ebenen und Zylinder werden in die gemeinsame IR migriert; allgemeine Kegel, Kugeln und Torusregionen folgen. Lokale vorhandene Torus-Fits sind davon zu unterscheiden. Flächenschnitte werden auf beobachtete Regionen begrenzt: Ebene/Zylinder und Ebene/Kegel können neben Kreisen auch Ellipsen, Geraden oder weitere Kegelschnitte ergeben. Drahtbereinigung nutzt maßstabs- und featurebezogene Toleranzen statt eines universellen Snap-Werts. Kollabierte und selbstschneidende Konturen werden abgelehnt.

**Parametrisierung.** Koaxiale Flächen können einen Revolve-Kandidaten bilden; parallele, konzentrische oder symmetrische Merkmale können Beziehungen erzeugen. Die Modellwahl gewichtet geometrische Fehler, ungeklärte Regionen, Editierbarkeit und gemessene Rebuild-Kosten. Ein kurzer Feature-Baum ist nicht automatisch besser. Parameteränderungen müssen erwartete geometrische Beziehungen bewahren.

| Native Features | Reihenfolge / Voraussetzung |
|---|---|
| Extrude, Pattern, Fillet, Chamfer | Bestehende Pfade generalisieren und prüfen |
| Revolve | Erste neue native Synthese nach Host-Probe |
| Shell, Loft, Sweep, Multi-Body | Nach stabiler Validierung und Topologie |
| Sheet Metal | Machbarkeitsstudie; keine erfundenen K-Faktoren oder Abwicklungen |

## 4. Qualitätssicherung und sichere Fallbacks

![Validierungsschleife mit harten Gates, Alternativen und Originalerhalt](figures/validation.svg)

Die tatsächliche Host-Geometrie ist maßgeblich. Eine Volumenabweichung allein genügt nicht: Eine verschobene Bohrung kann dasselbe Volumen erzeugen. Für jeden Kandidaten werden beide Oberflächenrichtungen flächengewichtet untersucht. Ein Stichprobenmaximum ist keine mathematisch exakte Hausdorff-Distanz.

| Messgröße | Zweck |
|---|---|
| Host-Rebuild und Solid-Validität | Strukturelle Korrektheit |
| RMS, P95/P99, Stichprobenmaximum | Globale und lokale Abweichung |
| Abdeckung je Richtung | Fehlende oder zusätzliche Flächen |
| Volumen, Komponenten, lokale Maße | Plausibilität und Topologie (Volumen nur bei geeigneten Solids) |
| Parameter-Rebuild | Tatsächliche konstruktive Editierbarkeit |
| Speicher, Fuel, Dauer, Host-Aufrufe | Ausführbarkeit im Sandbox-Budget |

Experimentelle Startprofile für Benchmarks, keine Produktgarantien:

| Profil | Zielabstand | Abdeckung je Richtung | Volumenfehler |
|---|---:|---:|---:|
| CAD-Export | 0,02 mm | ≥ 99 % | ≤ 0,5 % |
| Druck-STL | 0,10 mm | ≥ 98 % | ≤ 1 % |
| Scan | 0,30 mm | ≥ 95 % | ≤ 2 % |

Die Werte werden anhand von Tessellierung, Größe und Messrauschen kalibriert. Bestehende strikte Gates bleiben bis zum Nachweis einer Verbesserung bestehen. Fehlende Messwerte heißen unbekannt, nicht null.

**Ergebnisarten:** exakter parametrischer Solid, angenäherter parametrischer Solid, partielle Rekonstruktion mit separat gekennzeichneter Restgeometrie, gültiger facettierter Solid oder unverändertes Mesh. Eine gemeinsame Hybrid-Geometrie wird nur bei nachgewiesener topologischer Gültigkeit erzeugt. Fehlende Scanflächen werden nicht stillschweigend ergänzt.

## 5. Host-Integration und Ressourcen

Die verfügbare WIT-Schnittstelle, deklarierte Capabilities und tatsächliche Tests gegen die angepinnte Host-Version bestimmen, welche Operationen erlaubt sind. Eine SolidCraft-UI- oder CLI-Funktion allein belegt keine Plugin-Unterstützung. Die Capability-Matrix hält je Einstiegspunkt `supported`, `unsupported` oder `unknown` mit Testnachweis fest. Bei Änderungen des Hosts werden die vendorte Schnittstelle und die Upstream-Dokumentation am Pin und auf Main geprüft.

**In-Place-Transaktion:** Auswahl, Dokumenttoken und Abhängigkeiten erfassen; Kandidat isoliert prüfen; Revision erneut kontrollieren; nur atomar oder mit nachgewiesener Rollback-Semantik ersetzen. Fehler, Abbruch, fehlende Evaluation oder veraltete Auswahl dürfen weder das Original noch unbeteiligte Bodies verändern. Falls diese Garantien nicht verfügbar sind, bleibt das Original erhalten.

| Ressourcen | Dokumentierter Planungsrahmen |
|---|---|
| WASM-Speicher | 128 MiB angefordert |
| Deadline | 120 s angefordert |
| Fuel | 10¹¹ angefordert |
| Host-Transfer | typischerweise 1 MiB pro begrenztem Aufruf; Schnittstelle prüfen |

Diese Angaben sind harte angeforderte Grenzen des geprüften Stands, keine Zielauslastung. Manifest und Host sind vor Implementierung zu überprüfen. Ein zentrales Budget begrenzt Iterationen, Kandidaten, Stichproben, Indizes und Host-Aufrufe. Originaldaten werden nicht als vollständige Kopie dupliziert; temporäre Strukturen werden früh freigegeben. Abbruch und Budgeterschöpfung erhalten explizite Statuscodes.

Parry3D-f64 wird zunächst hinter einer kleinen räumlichen Abfrage-Schnittstelle gegen den Bestand gemessen. Ein BVH garantiert nicht für jede Geometrie logarithmische Laufzeit. Zusätzliche CSG-Engines bleiben zurückgestellt, bis ein konkreter Nutzen nachgewiesen ist. Kernel-Benchmarks werden mit identischem Host, Hardware und Fixtures verglichen.

## 6. Umsetzungsfahrplan

![Abhängige Meilensteine von Baseline bis externem Agenten](figures/roadmap.svg)

| Meilenstein | Ergebnis | Priorität |
|---|---|---|
| M0 · 10.1 | Baseline, Report, Fidelity- und Budget-Gates | P0 |
| M1 · 10.2–3 | Neutraler Plan, Adapter, Capability- und Platzierungstests | P0 |
| M2–3 · 10.4 | Rauschbehandlung, Alignment, IR, robuste Schnitte | P1 |
| M4 · 10.5 | Design Intent, Constraints, Revolve | P1 |
| M5 · 10.6 | Sichere hybride Ergebnisse, Panel und Berichte | P1 |
| M6 · 10.7 | Shell, Loft, Sweep, Multi-Body | P2 |
| M7 · 10.8 | Externer Agent als optionaler Prototyp | P3 |

Die Roadmap 8 bleibt parallel relevant: Korpus-getriebene Fasen und Rundungen an mittleren Stufenkanten sowie sichere Teilerkennung werden nach Einführung der Baseline nicht durch den Architekturumbau blockiert. Die stabilen Nummern der Roadmaps 8 und 9 bleiben erhalten. Roadmap 10 präzisiert ihre Ausführungsreihenfolge.

Der [Implementierungsbacklog](https://github.com/stritti/revmesh/blob/1c00aabf57588097514a00d5aa17922cf3fe211e/research/reverse-engineering-backlog.md) definiert RM-001 bis RM-032, Abhängigkeiten und Abnahmeszenarien. Zuerst werden RM-001 (Baseline), RM-002 (Bericht), RM-003 (Fidelity) und RM-004 (Budget) adressiert. RM-005–008 schaffen Plan, Adapter und Host-Verträge; RM-022 und RM-024 werden frühzeitig für sichere Ersetzung und Parameter-Rebuilds benötigt. Versionsnummern bleiben Aufgabe von release-please; Meilensteine sind keine Release-Zusagen.

## 7. Benchmarking und Definition of Done

| Testebene | Inhalt |
|---|---|
| PR | Unit-, Regression-, Negativ- und metamorphische Tests; Host-Contract; beide Plugins; bestehende Coverage-Grenze von 80 % |
| Nightly (geplant) | Größere lizenzierte Korpora, mehr Seeds, Ausreißer, Verdeckung, Dichte- und Tessellierungsvarianten |
| Release | Dokumentiertes Support-Spektrum, vollständige relevante Host-Matrix, stabile Fallbacks und reproduzierbare Qualität |

Synthetische Rauschtests starten mit 0 / 0,05 / 0,2 mm und drei festen Seeds als Smoke-Test. Erweiterte Varianten prüfen Rotation, Verschiebung, Skalierung mit korrespondierenden Einheiten, umsortierte Dreiecke und variable Tessellierung. Bei synthetischen Scans wird sowohl gegen das saubere Referenzmodell als auch gegen die verrauschte Beobachtung gemessen. Feature Precision und Recall benötigen gelabelte Referenzen. Korpus-Ergebnisse werden pro Fall inklusive Ablehnungsgrund protokolliert.

Jeder Implementierungs-PR referenziert Roadmap- und RM-IDs, dokumentiert Baseline und Änderung, positive und negative Tests, Rebuild- und Parameterprüfungen, Ressourceneffekt und Lizenzherkunft. Bestehende `cargo xtask check`, `cargo xtask plugin-test`, `cargo test`, Clippy, Coverage und `cargo deny` bleiben erhalten. Golden-Dateien werden regeneriert, nicht manuell angepasst. Nicht ausgeführte Prüfungen werden ausdrücklich genannt. EN/DE-Roadmaps und README bleiben synchron.

## 8. Optionale KI-Erweiterung

![Isolierter externer Agent mit deterministischer Prüfung und Benutzerfreigabe](figures/mcp.svg)

Ein eigenständiger Agent kann ungelöste Regionen, Maße, Berichte und optional Ansichten erhalten. Er erzeugt typisierte Modellpläne, keinen beliebigen ausführbaren Code. Kandidaten werden in isolierten Dokumenten aufgebaut. Nur gültige und hinsichtlich der vereinbarten Gesamtqualität bessere Varianten kommen für eine Freigabe infrage. Iterationen und Befehle sind begrenzt. Externe Übertragung von Modellen oder Scans erfordert ausdrückliche Zustimmung. Eigene Modelltrainings sind zurückgestellt; KI und Freiform-Vollständigkeit sind keine Voraussetzungen für eine stabile Kernversion.

## 9. Risiken, Lizenzierung und Quellen

| Risiko | Gegenmaßnahme |
|---|---|
| Host-Vertrag ändert sich | Adapter, gepinnte Contract-Tests |
| Falsch erkannte Features | Harte Gates, Negativfälle, alternative Hypothesen |
| Speicher- oder Fuel-Trap | Begrenzte Arbeitsdaten, Reserven und sichere Abbrüche |
| Uneditierbare Modelle | Parameter-Rebuild und lokale Maßprüfung |
| Lizenzkonflikte | Quellenrevision, SPDX, Attribution und Modellrechte dokumentieren |

Mesh2CAD dient als algorithmische Referenz; MIT-Codeübernahmen benötigen Herkunft und Lizenzhinweise. Unmesh wird konzeptionell genutzt; vor Codeübernahmen aus anderen Projekten sind deren Lizenzen zu prüfen. Für Datensätze gelten die jeweiligen Modellrechte, nicht automatisch die Lizenz des Sammelrepositories. KI-Gewichte und Trainingsdaten sind gesondert zu prüfen.

**Projektquellen:** [revmesh Repository](https://github.com/stritti/revmesh) · [PR #179](https://github.com/stritti/revmesh/pull/179) · [Roadmap](https://stritti.github.io/revmesh/de/guide/roadmap) · [Backlog am geprüften Commit](https://github.com/stritti/revmesh/blob/1c00aabf57588097514a00d5aa17922cf3fe211e/research/reverse-engineering-backlog.md) · [SolidCraft Plugin-Vertrag](https://github.com/tangency-labs/solidcraft/blob/v0.60.2/docs/plugins.md) · [Kernel-Evaluation #3992](https://github.com/tangency-labs/solidcraft/issues/3992).

**Methodische Referenzen:** [mesh2cad](https://github.com/emirmrkaljevic/mesh2cad) · [Parry3D](https://docs.rs/parry3d-f64/) · [Efficient RANSAC, Schnabel et al.](https://doi.org/10.1111/j.1467-8659.2007.01016.x) · [ABC Dataset](https://deep-geometry.github.io/abc-dataset/) · [Fusion 360 Gallery](https://github.com/AutodeskAILab/Fusion360GalleryDataset) · [Thingi10K](https://ten-thousand-models.appspot.com/). Die Referenzen sind Ausgangspunkte für spätere Implementierungsprüfungen, keine Belege für aktuelle revmesh-Benchmarkwerte.

*Alle Abbildungen sind eigens erstellte schematische Darstellungen. Dieses Papier ergänzt die Roadmap; bei Abweichungen gilt der aktuelle, überprüfte Projektstand.*
