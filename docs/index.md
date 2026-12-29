---
layout: home

hero:
  name: revmesh
  text: Edit the part, not the triangles
  tagline: "Import STL, OBJ or PLY into SolidCraft. When revmesh recognises the part, you can change dimensions such as hole spacing or plate thickness without redrawing it."
  image:
    src: /stl-to-design.svg
    alt: "Illustration of a triangulated STL becoming an editable design in SolidCraft"
  actions:
    - theme: brand
      text: Install revmesh
      link: /guide/install
    - theme: alt
      text: See a real example
      link: /guide/examples#corner-plate
    - theme: alt
      text: Use
      link: /guide/use
    - theme: alt
      text: GitHub
      link: https://github.com/stritti/revmesh

features:
  - title: Adapt an existing part
    details: "Make a downloaded bracket fit a different mounting pattern, or thicken a plate for your next print. Change the dimensions that revmesh recovers in SolidCraft."
  - title: Keep designing from features
    details: "Where recognition succeeds, you get a timeline with sketches, extrusions, holes or patterns. Change a parameter and SolidCraft rebuilds the affected features."
  - title: Know what was recovered
    details: "The import report explains what changed and why recognition stopped. If revmesh cannot reconstruct a part, it keeps the mesh."
    link: /guide/recognition
    linkText: See what revmesh recognises
  - title: Work inside SolidCraft
    details: "Install the plugin and import your file from SolidCraft. No separate Python or CAD toolchain is needed."
---

## What revmesh recognises, release by release

revmesh does not recognise every part, and most real parts still open without editable
dimensions. We measure this with the same real printed parts for every release:

<ReleaseRates view="chart" />

A part counts only if SolidCraft rebuilds the recognised design and the result matches the mesh.
All other parts still open, but without editable dimensions for the whole part. Simple parts with
flat faces and holes do best, freely curved shapes are usually not recognised.
[See the result for every part](/guide/compatibility).

## Try it on an L-shaped bracket

The [corner plate example](/guide/examples#corner-plate) has three holes along its long leg.
revmesh recovers them as a pattern with a **22 mm pitch** (`hole_row_1_pitch`).
Change that one dimension in SolidCraft to space the holes differently, instead of redrawing the
plate or moving each hole individually.

Already have a mesh open and just need a solid? Use SolidCraft’s native **Convert Mesh**.
If you want to recover editable dimensions from the source file, try revmesh instead.
[See how both workflows fit together](/guide/use#converting-a-mesh-body).

For planned improvements, see the [roadmap](/guide/roadmap).
