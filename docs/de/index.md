---
layout: home

hero:
  name: revmesh
  text: Ändere das Bauteil, nicht die Dreiecke
  tagline: "Importiere STL, OBJ oder PLY in SolidCraft. Erkennt revmesh das Teil, kannst du Maße wie Lochabstand oder Plattendicke ändern, ohne es neu zu zeichnen."
  image:
    src: /stl-to-design.svg
    alt: "Illustration: Aus einer triangulierten STL wird eine bearbeitbare Konstruktion in SolidCraft"
  actions:
    - theme: brand
      text: revmesh installieren
      link: /de/guide/install
    - theme: alt
      text: Konkretes Beispiel ansehen
      link: /de/guide/examples#eckplatte
    - theme: alt
      text: Anwendung
      link: /de/guide/use
    - theme: alt
      text: GitHub
      link: https://github.com/stritti/revmesh

features:
  - title: Vorhandene Teile passend machen
    details: "Passe einen heruntergeladenen Winkel an ein anderes Lochbild an oder mach eine Platte für den nächsten Druck dicker. Die erkannten Maße änderst du direkt in SolidCraft."
  - title: Mit Skizzen und Features weiterarbeiten
    details: "Bei erfolgreicher Erkennung bekommst du eine Historie mit Skizzen, Extrusionen, Bohrungen oder Mustern. Änderst du einen Parameter, baut SolidCraft die betroffenen Features neu auf."
  - title: Sehen, was erkannt wurde
    details: "Der Importbericht zeigt, was sich geändert hat und woran die Erkennung gegebenenfalls scheitert. Lässt sich ein Teil nicht rekonstruieren, bleibt das Netz erhalten."
    link: /de/guide/recognition
    linkText: Was revmesh erkennt
  - title: Direkt in SolidCraft arbeiten
    details: "Installiere das Plugin und importiere deine Datei direkt in SolidCraft. Du brauchst weder Python noch eine separate CAD-Toolchain."
---

## So änderst du den Lochabstand einer Eckplatte

Die [Eckplatte aus den Beispielen](/de/guide/examples#eckplatte) hat drei Bohrungen am langen
Schenkel. revmesh baut daraus ein Muster mit **22 mm Lochabstand** (`hole_row_1_pitch`).
Ändere dieses eine Maß in SolidCraft, statt die Platte neu zu zeichnen oder jede Bohrung
einzeln zu verschieben.

Wenn das Netz schon im Entwurf liegt und du nur einen Volumenkörper brauchst, nutze SolidCrafts
eingebauten Befehl **Convert Mesh**. Möchtest du aus der Originaldatei editierbare Maße
zurückgewinnen, lohnt sich der Import mit revmesh.
[So unterscheiden sich die beiden Wege](/de/guide/use#einen-mesh-body-konvertieren).

Geplante Verbesserungen findest du auf der [Roadmap](/de/guide/roadmap).
