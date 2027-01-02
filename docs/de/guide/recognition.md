# Was der Import erkennt

| In der STL | In SolidCraft | Parameter |
|---|---|---|
| Eine rechteckige Platte, Dicke entlang Z | `Sketch1` (Rechteck auf XY), `Extrude1` und `Move1` (dorthin, wo die Platte liegt) | `base_x`, `base_y`, `base_t`; die Mitte `base_cx`, `base_cy` und die Unterseite `base_z0` |
| Eine Platte mit einer beliebigen anderen Kontur aus geraden Seiten | `Sketch1` (die Kontur auf XY, Seiten entlang X oder Y bleiben horizontal bzw. vertikal, jede Seite eine `Length`-Bemaßung, die längste schräge Seite eine `Angle` von der X-Achse), `Extrude1` und `Move1` | `extrude_len` (Dicke), `extrude_0` (Unterseite), die Grundfläche des Bounding Box `base_x`, `base_y` und ihre Mitte `base_cx`, `base_cy` quer zur Profilebene (Roadmap 8.1), `outline_<i>_len` pro Seite, `outline_<i>_angle` an der längsten schrägen Seite |
| Eine Kontur mit Kreisbogen-Seiten (eine Wölbung, das runde Ende eines Stadions, eine konkave Kerbe) | `Sketch1` (die Kontur auf XY, jede Bogen-Seite eine `arc`-Kurve mit einer `Diameter`-Bemaßung, jede gerade Seite eine `Length`-Bemaßung), `Extrude1` und `Move1` | `extrude_len`, `extrude_0`, `outline_<i>_len` pro gerader Seite, `arc_<i>_d` pro Bogen-Seite (deren Mittelpunkt ein freier Skizzenpunkt) |
| Eine runde Kontur (ein Kreis ganz herum) | `Sketch1` (der Kreis auf XY als zwei `arc`-Kurven um einen gemeinsamen Mittelpunkt, eine `Diameter`-Bemaßung an der ersten), `Extrude1` und `Move1` | `extrude_len`, `extrude_0`, `arc_1_d` |
| Eine elliptische Kontur (eine Ellipse ganz herum) | `Sketch1` (die Ellipse auf XY als eine `ellipse`-Kurve um ihren freien Mittelpunkt durch das Ende der Hauptachse, eine Konstruktions-Mittellinie mit einer `Length`-Bemaßung, eine `Radius`-Bemaßung an der Kurve, ein `Angle` von der verknüpften X-Achse), `Extrude1` und `Move1` | `extrude_len`, `extrude_0`, `ellipse_a`, `ellipse_b` (die Halbachsen), `ellipse_angle` (die Hauptachse von +X) |
| Jede dieser Konturen, entlang X oder Y extrudiert (ein stehendes Teil) | `Sketch1` auf der YZ- oder XZ-Ebene, `Extrude1` entlang dieser Achse, `Move1` | `extrude_len`, `extrude_0` (entlang der Achse); die Basis der Bounding Box `base_<l>`, `base_c<l>` quer zur Profilebene; die Positionen der Bohrungen und Langlöcher heißen nach den Weltachsen der Profilebene, etwa `hole_1_y`, `hole_1_z` bei einer X-Extrusion |
| Runde vertikale Durchgangsbohrungen (8 oder mehr Facetten, die gleichmäßig um den Kreis laufen; ein Rand mit wenigen Ecken neben dem Kreis wird auf dem Rest per fixed-seed RANSAC-Kreis eingepasst) | `Hole1`, `Hole2`, … von links nach rechts nummeriert | `hole_<n>_x`, `hole_<n>_y` (an der Basis des Teils verankert — ihre Mitte oder die nähere Kante, siehe unten), `hole_<n>_d` |
| Eine Durchgangsbohrung mit Senkung (Counterbore), deren Senkung auf der Ober- oder Unterseite sitzt | `Hole<n>` vom Typ Counterbore (von dieser Fläche gebohrt) | `hole_<n>_d`, `hole_<n>_cbore_d`, `hole_<n>_cbore_depth` (von dieser Fläche) |
| Eine Durchgangsbohrung mit Kegelsenkung (Countersink) auf der Ober- oder Unterseite — der Kegel darf sich durch die ganze Platte ziehen (Roadmap 8.4) | `Hole<n>` vom Typ Countersink | `hole_<n>_d`, `hole_<n>_csk_d` (an der Fläche), `hole_<n>_csk_angle` (der volle Kegelwinkel) |
| Eine Durchgangsbohrung mit verrundetem Rand auf der Ober- oder Unterseite | `Hole<n>` und `Hole<n>Rim` (eine Verrundung der Kante zwischen Fläche und Bohrung) | `hole_<n>_d`, `hole_<n>_rim_r` (oben) bzw. `hole_<n>_bot_rim_r` (unten) |
| Drei oder mehr Bohrungen eines Durchmessers auf einer Geraden mit gleichem Abstand entlang X oder Y | `HoleRow<n>` und `HoleRow<n>Pattern` (ein rechteckiges Muster entlang der Reihe) | `hole_row_<n>_n`, `_pitch`, `_d` sowie die erste Bohrung `_x`, `_y` |
| Dieselbe Reihe in einem beliebigen anderen Winkel (die Richtung eines Musters ist in SolidCraft kein Ausdruck) | eine `Hole<n>` pro Bohrung | `hole_<n>_x`, `hole_<n>_y`, `hole_<n>_d` |
| Bohrungen eines Durchmessers in einem achsparallel Gitter von mindestens 2 x 2 | `HoleGrid<n>` und `HoleGrid<n>Pattern` | `hole_grid_<n>_nx`, `_ny`, `_pitch_x`, `_pitch_y`, `_d` sowie die Eckbohrung `_x`, `_y` |
| Drei oder mehr Bohrungen eines Durchmessers gleichmäßig auf einem Kreis verteilt (ein Lochkreis) | `HoleCircle<n>` und `HoleCircle<n>Pattern` (ein kreisförmiges Muster um den Kreis-Mittelpunkt) | `hole_circle_<n>_n`, `_d`, `_r` (Mittelpunkt zu Bohrung), `_cx`, `_cy`, `_angle` (erste Bohrung, von +X) |
| Eine runde Sacklochbohrung mit flachem Boden, von der Ober- oder Unterseite gebohrt | `Hole<n>` mit einer Tiefe (von dieser Fläche gebohrt) | `hole_<n>_d`, `hole_<n>_depth` (von dieser Fläche) |
| Ein gerades Langloch durch die Platte (zwei runde Enden einer Breite), entlang X, Y oder in einem beliebigen Winkel | `Slot<n>Sketch` (das Langloch auf XY) und `Slot<n>` (ein Schnitt durch alles) | `slot_<n>_len` (zwischen den End-Mittelpunkten), `_w`, die Mitte `_x`, `_y` und `_angle` (der langen Achse, von +X) |
| Ein gerader runder Zapfen an einer Seitenwand (der X- oder Y-Wand einer rechteckigen Platte), entlang der Wand-Normale vorstehend | `Boss<n>` (ein `cylinder`, mit der Platte verbunden, seine Basis an der Wand-`base_*`-Ausdruck, seine Achse die Wand-Außennormale), nach den Ober-Zapfen nummeriert | `boss_<n>_d`, `boss_<n>_h` (aus der Wand), die Achse quer zur Wand `boss_<n>_y`/`_z` (an einer X-Wand) bzw. `boss_<n>_x`/`_z` (an einer Y-Wand) |
| Ein runder Zapfen auf der Oberseite, gerade, mit Formschräge (nach oben schmaler) oder mit gefaster Oberkante | `Boss<n>` (ein Zylinder, mit der Platte verbunden, auf ihrer Oberseite) | `boss_<n>_d`, `boss_<n>_h` (über der Oberseite), `boss_<n>_fillet` (eine Verrundung an seinem Fuß, falls vorhanden; `Boss<n>Fillet`), `boss_<n>_draft_deg` (ein Zapfen mit Formschräge ist ein Kegel), `boss_<n>_chamfer` (45°) oder `boss_<n>_chamfer_h` und `_w` (`Boss<n>Chamfer`), die Mitte `boss_<n>_x`, `boss_<n>_y` |
| Ein runder Zapfen auf der Unterseite, nach unten vorstehend (mesh2cads `boss_N_side = -1`), gerade, mit Formschräge, gefast oder mit Fußverrundung | `Boss<n>` (ein Zylinder oder Kegel, mit der Platte verbunden, auf ihrer Unterseite, nach unten zeigend), nach den Ober-Zapfen nummeriert | wie ein Ober-Zapfen: `boss_<n>_d`, `boss_<n>_h` (unter der Unterseite), `boss_<n>_fillet`, `boss_<n>_draft_deg`, `boss_<n>_chamfer`, die Mitte `boss_<n>_x`, `boss_<n>_y` |
| Ein glattes Durchgangsloch, das am freien Ende eines Zapfens austritt (mesh2cads `through_boss`) | `Hole<n>`, von der Oberseite eines Ober-Zapfens (bei einem Unter-Zapfen von der Oberseite der Platte) durch Zapfen und Platte gebohrt, nach den Zapfen; nach den anderen Bohrungen nummeriert und nie Teil eines Musters | `hole_<n>_d`; die Mitte `hole_<n>_x`, `hole_<n>_y` — `boss_<k>_x`, `boss_<k>_y`, wenn die Bohrung auf der Achse des Zapfens liegt, damit sie dem Zapfen folgt |
| Ein Ausschnitt aus geraden Seiten durch die Platte (3 bis 24 Ecken, jede ein echter Knick) | `CutoutsSketch` (jeder Ausschnitt auf XY, jede Seite eine `Length`-Bemaßung) und `Cutouts` (ein Schnitt durch alles, nach der Verrundung der Kontur) | `cutout_<n>_<i>_len` pro Seite (mesh2cad schreibt die Ecken als Punktliste `cutout_<n>`) |
| Ein Ausschnitt mit Kreisbogen-Seiten — konvex oder konkav — oder D-förmig (zwei Ecken und ihr Bogen), durch die Platte | `Cutout<n>Sketch` und `Cutout<n>` pro Ausschnitt (jede Bogen-Seite eine `arc`-Kurve mit `Diameter`-Bemaßung), ein Schnitt durch alles | `cutout_<n>_<i>_len` pro treibender gerader Seite, `cutout_<n>_arc_<i>_d` pro Bogen-Seite (deren Mittelpunkt ein freier Skizzenpunkt) |
| Ein Ausschnitt, der eine ganze Ellipse ist, durch die Platte | `Cutout<n>Sketch` und `Cutout<n>` (eine `ellipse`-Kurve wie bei einer elliptischen Kontur), ein Schnitt durch alles | `cutout_<n>_ellipse_a`, `cutout_<n>_ellipse_b`, `cutout_<n>_ellipse_angle` |
| Ein Ausschnitt aus geraden Seiten, dessen Ecken verrundet sind (einige dürfen scharf bleiben), durch die Platte | `Cutout<n>Sketch` (das scharfe Polygon) und `Cutout<n>` (ein Schnitt durch alles), danach `Cutout<n>Fillet<g>` seiner vertikalen Kanten | `cutout_<n>_<i>_len` pro treibender Seite, `cutout_<n>_fillet_r` (oder `cutout_<n>_fillet_r_<g>` pro Radiusgruppe) |
| Ein rechteckiger Block (Aufsatz) entlang X und Y auf der Oberseite | `Pad<n>` (eine mit der Platte verbundene Box) | `pad_<n>_w` (entlang X), `pad_<n>_l` (entlang Y), `pad_<n>_h`, die Mitte `pad_<n>_x`, `pad_<n>_y` |
| Eine rechteckige Sackloch-Tasche entlang X und Y mit flachem Boden in der Ober- oder Unterseite | `Pocket<n>` (eine aus der Platte ausgeschnittene Box) | `pocket_<n>_w`, `pocket_<n>_l`, `pocket_<n>_depth` (von dieser Fläche), die Mitte `pocket_<n>_x`, `pocket_<n>_y` |
| Eine Sackloch-Tasche mit beliebiger anderer Kontur aus geraden Seiten (3 bis 24 Ecken, jede ein echter Knick) mit flachem Boden in der Ober- oder Unterseite | `Pocket<n>Sketch` (die Mund-Kontur auf XY, jede Seite eine `Length`-Bemaßung) und `Pocket<n>` (ein Schnitt von dieser Fläche um `pocket_<n>_depth` nach unten), nach den rechteckigen Taschen nummeriert | `pocket_<n>_depth`, `pocket_<n>_<i>_len` pro Seite |
| Eine Stufe von der Oberseite entlang Z nach unten (eine niedrigere Ebene, deren Bereich eine Kante mit der Kontur teilt) | wie eine Tasche dieser Bereichs-Kontur geschrieben: `Pocket<n>Sketch` und `Pocket<n>`, von oben bis zur Ebene geschnitten | `pocket_<n>_depth` (die Stufenhöhe), `pocket_<n>_<i>_len` pro Seite |
| Die vertikalen Ecken einer rechteckigen Platte verrundet, jede mit eigenem Radius (einige dürfen scharf bleiben) | ein `Fillet<g>` pro Radius-Gruppe ohne Null | `fillet_r` (alle verrundeten Ecken ein Radius) oder `fillet_r_<g>` pro Gruppe |
| Die vertikalen Ecken einer beliebigen anderen Kontur verrundet, jede mit eigenem Radius (einige dürfen scharf bleiben), Innen- und Außenecken gleichermaßen | ein `Fillet<g>` pro Radius-Gruppe ohne Null (vor den Bohrungen, sodass eine Bohrung in der Verrundung einer Innenecke liegen darf) | `outline_fillet_r` (alle verrundeten Ecken ein Radius) oder `outline_fillet_r_<g>` pro Gruppe |
| Eine rechteckige Box, deren zwölf Kanten alle mit einem Radius verrundet sind, mit Durchgangsbohrungen | `Fillet1` auf allen zwölf Kanten der Extrusion (den vier `side|side`, den vier `side|top`, den vier `side|start`), vor den Bohrungen; eine Box, deren Bohrungen entlang X oder Y laufen (ein liegender Riegel), ist ein Profil entlang dieser Achse mit `EdgeFillet1` auf denselben zwölf Kanten | `edge_fillet_r` |
| Eine Verrundung oder 45°-Fase an einigen der vier Oberkanten einer rechteckigen Platte — eine Verrundung an allen vier auch dann, wenn die senkrechten Ecken mit demselben Radius verrundet sind, sodass die Ecken als Kugelachtel überblenden (eine Fase braucht scharfe Ecken; Roadmap 8.4) | `FilletTop1` (eine Verrundung) oder `ChamferTop1` (eine 45°-Fase) der Oberkanten der betroffenen Seiten (`F2:side:l<i>\|F2:top`), nach den Ecken-Verrundungen und den Bohrungen | `top_fillet_r` bzw. `top_chamfer` |
| Eine Verrundung oder 45°-Fase an einigen der vier Unterkanten einer rechteckigen Platte — wie oben, mit Kugelachteln an Ecken, die mit gleichem Radius verrundet sind (eine Fase braucht scharfe Ecken; Roadmap 8.4) | `FilletStart1` (eine Verrundung) oder `ChamferStart1` (eine 45°-Fase) der Unterkanten der betroffenen Seiten (`F2:side:l<i>\|F2:start`), nach den Ecken-Verrundungen und den Bohrungen | `bottom_fillet_r` bzw. `bottom_chamfer` |
| Der Schnitt von Konturen aus geraden und Kreisbogen-Seiten (das runde Ende eines Langlochs, eine Wölbung), die das Teil entlang zweier oder dreier von X, Y und Z rechtwinklig durchziehen (eine von oben gesehene Platte, geschnitten von einer von der Seite gesehenen Rampe; jede Fläche eben und parallel zu mindestens einer Achse) | `Sketch<k>` (jede Kontur auf der Ebene ihrer Achse) und `Extrude<k>` (die erste ein neuer Body, jede weitere `intersect`), `Move1` | `extrude_<a>_len` (die Länge entlang Achse `a`), `extrude_<a>_0` (wo sie entlang dieser beginnt) für die Achse jeder Kontur; die Ecken der Konturen wie in der Datei (mesh2cads Punktlisten `outline_<a>`); jede Bogenseite einer Kontur ohne Öffnungen eine `arc`-Kurve mit einer `Diameter`-Bemaßung, `outline_<a>_arc_<i>_d` (ihr Mittelpunkt ein freier Skizzenpunkt; eine verrundete Ecke einer solchen Kontur ist eine Bogenseite zwischen ihren Tangentenpunkten); Öffnungen aus geraden Seiten quer durch eine Kontur (ein Fenster durch das Teil entlang dieser Achse) werden in ihrer Skizze gezeichnet und sind die Löcher des extrudierten Profils (mesh2cads `outline_<a>_cutout_<i>`); gerade Sackloch-Schnitte und Taschen aus geraden Seiten entlang X, Y oder Z sind `Cut<n>Sketch` und `Cut<n>` (eine Schnitt-Extrusion von ihrem Start; Inseln, die er stehen lässt, etwa die Innenfläche eines Buchstabens in eingraviertem Text, werden in seiner Skizze als Löcher des Profils gezeichnet, `cut_<n>_island_<k>_<i>_len`, und der Boden einer Tasche darf eine weiterführende Bohrung haben, wie bei einer Mutterfalle), `cut_<n>_len`, `cut_<n>_0` (an der Basis des Teils verankert — der Flächenausdruck, wo er auf eine Fläche öffnet); eine runde Seite eines Schnitts oder einer Insel ist ein `arc` mit eigenem Durchmesser, `cut_<n>_arc_<i>_d` (`cut_<n>_island_<k>_arc_<i>_d`), und ein Schnitt mit zwei runden Enden ein Langloch, `cut_<n>_slot_len`, `cut_<n>_slot_w`, seine Mitte, `cut_<n>_slot_angle` und als Tiefe `cut_<n>_len` (Roadmap 5.5); wobei die längste der Achsen gewinnt, in die eine rechteckige Tasche passt; entlang einer Achse ohne eigene Kontur die Box `base_<a>`, `base_c<a>`; runde Bohrungen entlang X, Y oder Z, durch das Teil oder sacklochartig von einer Fläche — auch zwei, die einander innen kreuzen, und eine, die von Taschen und Schlitzen unterbrochen wird — sind `Hole<n>` (ein herausgeschnittener Zylinder), `hole_<n>_d`, die zwei Koordinaten der Bohrung quer zu ihrer Achse (`hole_<n>_x`, `hole_<n>_y` entlang Z, an der Basis verankert, siehe unten), `hole_<n>_depth` bei einer Sacklochbohrung, `hole_<n>_chamfer` bei einer 45°-Fase an ihrer Mündung, wo sie auf einer Fläche der Box öffnet (ein `Hole<n>Chamfer`-Kegelschnitt, wie an der Druckbett-Seite von Prusas Druckteilen), `hole_<n>_chamfer_in` bei einer 45°-Verjüngung unter dem Boden einer Sacklochbohrung (mesh2cads `chamfer_in`, ein `Hole<n>Taper`-Kegelschnitt); eine Verrundung oder 45°-Fase an einigen Oberkanten der Z-Kontur (Kugelachtel an Ecken, die mit gleichem Radius verrundet sind) ist ein `FilletTop1` (Verrundung) oder `ChamferTop1` (45°-Fase) der Oberkanten der betroffenen Seiten (`F<id>:side:<Kurve>\|F<id>:top`), und ebenso an einigen Unterkanten ein `FilletStart1`/`ChamferStart1` der Unterkanten (`…\|F<id>:start`), nach den Bohrungen, `top_fillet_r` bzw. `top_chamfer` und `bottom_fillet_r` bzw. `bottom_chamfer` (Roadmap 8.4) |
| Entlang X, Y oder Z gestapelte Konturen, jede über ihren eigenen Bereich extrudiert (eine Basis, ein kleinerer Block auf einem Teil davon, darauf ein weiterer), wenn kein Schnitt von Konturen passt: jede Fläche winklig zur Achse oder entlang ihr, oder eine Fase an allen Oberkanten des obersten Bands (eine Fase, oder ein Dach); runde Öffnungen im Schnitt jedes Bands sind Bohrungen durch den ganzen Stapel | pro Band `Sketch<k>` (ihr Schnitt auf der Ebene der Achse) und `Extrude<k>` von wo das Band darunter endet (das erste ein neuer Body, die anderen verbunden), `Move1`, die Fase oben als `Chamfer1`, und runde Bohrungen durch jedes Band als `Hole<n>`, entlang der Achse gebohrt | `extrude_<a><k>_len` und `extrude_<a><k>_0` (mesh2cads Namen; ein Band beginnt bei `extrude_<a><k-1>_0 + extrude_<a><k-1>_len`, daher hebt eine neue Höhe eines Bandes die Bänder darüber an); die Grundfläche des Bounding Box `base_<l>`, `base_c<l>` quer zur Stapelachse, der das Verschieben folgt (Roadmap 8.1); runde Bohrungen durch jedes Band als `hole_<n>_d`, positioniert durch `hole_<n>_<l>`, an der Grundfläche verankert (Roadmap 8.1); von den Achsen, entlang derer es stapelt, die mit den wenigsten Bändern |
| Dasselbe mit mehreren Konturen auf einer Höhe (ein Rechen, ein Kamm, ein Clip mit Zähnen), mit runden Seiten oder aus einem ungenauen Netz: Wände mit Eckenreihen, die einige Mikrometer danebenliegen, minimal geneigte Facetten, ein Teil, das sich selbst an einer Kante berührt, eine oder zwei fehlende Facetten (die Löcher werden geschlossen und der Bericht nennt es, Code `revmesh.mended`). Jede Wandfacette muss trotzdem auf dem Schnitt ihrer Schicht liegen, eine wirklich geneigte Wand wird also abgelehnt | wie oben, die Skizze jedes Bands mit einem geschlossenen Zug pro Kontur; Folgen kurzer Seiten auf einem Kreis sind `arc`-Kurven | wie oben; die weiteren Konturen eines Bands sind als `outline_<k>_island_<i>_…` bemaßt, ein Bogen über seinen Durchmesser |
| Schichten wie oben, in die von einer anderen Seite etwas eingeschnitten ist: runde Bohrungen quer zu den Schichten, gerundete Schlitze und Fenster, Schrägen und Streben, diese auch in jedem Winkel quer zu den Schichten, Senkungen und Bohrerspitzen entlang der Achse und in eine Wand gravierte Schrift, wobei stehen bleibt, was ein A oder O einschließt. Eine Leiste an einer Wand, etwa eine Rastleiste, ist eine eigene Schicht mit einem Schnitt auf jeder Seite; Schnitte, die ineinander laufen, werden einzeln gelesen. Was nichts davon ist, führt weiterhin zur Ablehnung | wie oben, dann je Bohrung ein Zylinderschnitt `SideHole<n>`, je Senkung oder Bohrerspitze ein Kegelschnitt `Sink<n>`, je Schlitz, Schräge, Strebe oder Buchstabe eine Skizze mit Extrusionsschnitt `SideCut<n>` | wie oben, dazu `side_hole_<n>_d`, `_len` und `_x`/`_y`/`_z`; `sink_<n>_d`, `_tip_d`, `_len` und die Lage; `side_cut_<n>_len`, `_0` und die Maße der Skizze. Jeder Schnitt behält seinen Platz in seiner Schicht, wenn eine andere Schicht länger wird |
| Schichten, deren Umriss sich nach oben ändert: eine umlaufende Fase, ein Zapfen, eine Tasche oder ein Fenster mit Entformschräge, ein breiter werdender Fuß | wie oben; eine Schleife, deren Seiten alle gleich geneigt sind, wird mit einem Schrägenwinkel extrudiert, eine mit verschieden geneigten Seiten ist ein `loft` zwischen zwei Skizzen | wie oben, dazu `extrude_<a><k>_taper`, `island_<k>_<j>_taper`, `cutout_<n>_taper` oder die Maße `<Schleife>_top_…` der zweiten Skizze |
| Gedrehte Zapfen mit kegeliger Spitze, die entlang der Achse auf Schichten stehen, wie an Scharnieren und Schnappverbindungen: mit oder ohne zylindrischen Hals, die Spitze spitz, stumpf oder gerundet; auch ein Kegel auf einer Platte | das Teil ohne seine Zapfen wie oben, dann je Zapfen ein Zylinder `Pin<n>Neck` und ein Kegel `Pin<n>`, beide angefügt, und eine Verrundung für eine gerundete Nase | wie oben, dazu `pin_<n>_d`, `_tip_d`, `_len`, `_neck` und `_x`/`_y`/`_z` sowie der Radius der Verrundung |
| Verrundungen und Fasen entlang eines Randes, ganz herum oder auf einem Teil, der an einer Ecke oder an einer geraden oder schrägen Wand endet (die Kante einer Stufe, die in einen höheren Block läuft), bei einem Teil aus Schichten auch von Nuten, Kerben oder runden Ausschnitten zerteilt; eine Behandlung, die mitten auf einer Kante aufhört, bleibt ein Netz | das Teil ohne sie, danach `Blend<g>` (ein `fillet`) und `BlendChamfer<g>` (ein `chamfer`) an seinen scharfen Kanten | `blend_r`, `blend_chamfer` oder je Größe `blend_r_<g>`, `blend_chamfer_<g>` |
| Dieselbe Fase entlang von Kanten, die sich in Ecken treffen, auch über gerundete Wände | das scharfkantige Teil, danach `EdgeChamfer`, ein `chamfer` mit allen diesen Kanten; sein `corner` ist `chamfer`, wo eine kleine Facette jede Ecke abschneidet, und fehlt, wo sich die Fasen in einer Spitze treffen | `edge_chamfer` |
| Jedes dieser Teile, wenn es schräg in der Datei liegt, um eine beliebige Achse gedreht (Roadmap 6.1) | das Teil wie oben, gerade gelegt, danach `Turn1`, ein `move`, das es in seine Lage dreht; mit der Import-Option **ausrichten** entfällt die Drehung | wie oben, dazu `turn`, der Winkel; mit 0 liegt das Teil gerade |

Die [Beispiele](/de/guide/examples) zeigen das an konkreten STL-Dateien. Die Parameternamen sind die von
mesh2cad, und das Teil bleibt an seiner Stelle in der Datei. Eine gefaste Ecke ist einfach eine weitere
gerade Seite, kommt also exakt rüber.

Eine Kontur wird zuerst entlang Z versucht, dann X, dann Y; eine Box ist also immer eine Platte
entlang Z. Bei einer Y-Extrusion zeigt die senkrechte Skizzenachse nach -Z, der Winkel eines
Langlochs läuft dort also von +X nach -Z.

Ein Gitter geht vor einem Lochkreis, weil vier Eckbohrungen beides sind. Zwei Bohrungen sind nie ein
Muster, und ein Muster, in dem eine Bohrung fehlt oder versetzt ist, bleibt bei einzelnen Bohrungen.
Nur neben einem vollständigen Gitter darf eine weitere Bohrung desselben Durchmessers liegen, wenn
sie mit ihm keine Zeile oder Spalte teilt. Sacklöcher und Bohrungen mit Senkung bleiben immer einzeln.

Die Positionen folgen der Basis des Teils (Roadmap 8.1): was auf seiner Mitte sitzt, wird als
Mitte der Basis geschrieben, alles andere als Abstand zur näheren Kante, und ein zentriertes
Bohrungsraster oder eine zentrierte Reihe von der Mitte aus um die halbe Spannweite; Ausschnitte
verankern die erste Ecke ihrer Skizze (bei einer Ellipse ihren Mittelpunkt) ebenso an der Basis. Auf einer
rechteckigen Platte ist die Basis `base_cx` / `base_cy` (an einer Seitenwand nach oben
`base_z0 + base_t / 2`) mit `base_x` / `base_y` quer dazu (`base_cx - base_x / 2 + 10 mm`,
`base_cx - hole_grid_1_pitch_x * (hole_grid_1_nx - 1) / 2`). Auf jeder anderen Kontur ist die
Basis ihr Bounding Box quer zur Profilebene, `base_<l>` / `base_c<l>`, mit `extrude_0` /
`extrude_len` entlang der Extrusionsachse; bei einem Stapel ebenso quer zur Stapelachse, mit
den Bändern `extrude_<a><k>_len` entlang derselben; bei einem kombinierten Teil die
`extrude_<a>_0` / `extrude_<a>_len` der Konturen entlang ihrer Achsen und der Box `base_<a>` /
`base_c<a>` entlang des Übrigen; bei einer rechteckigen Kontur sind die Basis-Extents die Parameter
der Kontur treibenden Seiten selbst, sodass eine Seitenänderung die Basis mit skaliert. Das Verschieben jedes Teils folgt seiner Basis, ein größeres
`base_x` hält also eine mittige Bohrung mittig und eine Eckbohrung auf ihrem Randabstand, und ein
neuer Abstand oder eine neue Anzahl hält ein zentriertes Muster zentriert.

## Prüfungen

Das neu aufgebaute Teil muss dem Netz volumenmäßig innerhalb von 1 % entsprechen, sonst bleibt das
Netz. Der Importbericht vermerkt, um wie viel sich das Volumen geändert hat, weil runde Facetten zu
echten Kreisen wurden.

SolidCraft baut das Design in seiner Sandbox, bevor es geschrieben wird, und die gebauten Flächen und Kanten müssen auf
dem Netz liegen (0,4 % der Diagonale des Teils, mindestens 0,1 mm). Kann es das Design nicht bauen oder fehlt dem
gebauten Teil ein Merkmal, bekommt der nächste Erkenner das Teil, insgesamt bis zu sechs Designs. Das Netz bleibt nur,
wenn keines davon besteht.

Davor lehnen Topologie-Gates ein Netz rundweg ab: Jede Kante muss zu zwei Flächen gehören (die
erkannten Flächen schließen zu Schleifen; T-Junctions eines Exporters zählen), und eine Seitenwand
muss ihre Fläche rechtwinklig treffen. Ein Netz, das beides nicht erfüllt, bleibt ein Netz, mit dem
Grund im Bericht.

## Teilweise erkannte Teile {#partly-recognised-parts}

Wird ein Teil nur wegen Merkmalen abgelehnt, die noch kein Erkenner kennt — ein Durchbruch durch
das ganze Teil (eine Bohrung, die sich ganz durch in einer Kurve verjüngt, die kein Kegel einer
Kegelsenkung ist) oder eine Verrundung entlang der Oberkante einer nicht rechteckigen Kontur —
behält der Import es nicht als Ganzes als Netz (Roadmap 8.2). Er verschließt diese Merkmale, erkennt das verschlossene Teil wie üblich und
schneidet jedes Merkmal aus den Facetten des Netzes selbst wieder heraus: `Unrecognised<n>Mesh` (das
Merkmal als Netz-Body), `Unrecognised<n>Solid` (mit SolidCrafts Netzkonvertierung in einen
Volumenkörper umgewandelt) und `Unrecognised<n>` (aus dem Teil geschnitten). Ein Durchbruch ist
ein Lauf von Seitenfacetten, der eine Lochschleife in der Oberseite mit einer in der Unterseite
verbindet; sein Stopfen sind seine Wände nach innen gekehrt und an beiden Seiten flach abgedeckt.
Eine Tasche (eine Aussparung, die nicht ganz durchgeht) ist ein Durchbruch von einer Seite zur
Randschleife ihres Bodens: Wände und Boden werden entfernt, die Öffnung abgedeckt, und der Stopfen
sind die nach innen gekehrten Wände, abgedeckt an der Seite und am Boden.
Eine Verrundung oder Fase an der Oberkante einer Kontur, die der Platten-Erkenner nicht liest
(nicht rechteckig, oder Ecken mit einem anderen Radius verrundet), ist der äußere Wandlauf, dessen
obere und untere Begrenzungsschleifen sich unterscheiden; sein Stopfen sind die Facetten des Bandes oberhalb der
Knicklinie nach innen gekehrt, geschlossen durch den senkrechten Streifen von der Knicklinie bis
zur Oberseite und den Ring oben. Das Ergebnis entspricht dem Netz und besteht weiterhin das
1-%-Volumen-Gate; der Bericht nennt, welche Merkmale ausgeschnitten wurden und warum (Code
`revmesh.partial`). Der Rest des Teils ist wie gewohnt parametrisch, diese Schnitte aber nicht: Sie
bleiben, wo sie in der Datei liegen, wenn sich die Parameter des Teils ändern. Durchbrüche mit
senkrechten Wänden werden nur verschlossen, wenn das Teil auch mit den anderen verschlossen
abgelehnt wird. Die native SolidCraft-Netzkonvertierung ist ein anderer Workflow, siehe [Anwendung](/de/guide/use).

## Mehrere Körper in einer Datei {#several-bodies}

Eine Datei mit mehreren getrennten Teilen, etwa eine Druckplatte mit Kleinteilen, eine Dose neben
ihrem Deckel oder ein fertig gedrucktes Scharnier, wird zerlegt, und jeder Körper durchläuft die
Erkennung für sich (Code `revmesh.bodies`). Werden alle erkannt, enthält die Konstruktion für jeden
einen Körper (`Body1`, `Body2`, …) mit eigenen Skizzen, Features und Parametern; die Parameter
tragen den Namen des Körpers, etwa `body2_base_x`. Körper, die nichts erkennt, werden als
[Volumenkörper ohne Parameter](#solid-fallback) versucht. Klappt bei einem Körper beides nicht,
bleibt die ganze Datei ein Netz.

Zerlegt wird bis 100.000 Dreiecke und 32 Körper. Körper, die sich an einer Kante oder Fläche
berühren, und Teile mit einem geschlossenen Hohlraum werden nicht zerlegt.

## Als Volumenkörper ohne Parameter {#solid-fallback}

Ein Teil, das nichts erkennt, bleibt nicht immer ein Netz. Bis 10.000 Dreiecke hängt bei einem
einzelnen geschlossenen Körper oder bei jedem von [mehreren](#several-bodies) der Import in der Timeline SolidCrafts eigenes **Convert Mesh**
(Methode *Reconstruct*) an das Netz an. Das Ergebnis öffnet sich als Volumenkörper, auf dem du
weiterkonstruieren kannst, aber ohne Skizzen und Maße; der Bericht meldet das (Code
`revmesh.solid`) neben dem Grund, warum das Teil nicht erkannt wurde. Unterdrücke `ConvertMesh1` in
der Timeline (`Body2 ConvertMesh1` bei einem von mehreren Körpern), um den Netzkörper zurückzubekommen.

Die Umwandlung kann das Teil ohne Fehlermeldung verfehlen, deshalb prüft revmesh sie vorher in der
Sandbox der App: ein geschlossener Körper, Volumen und Oberfläche innerhalb von 1 % des Netzes,
Flächen, Kanten und Facetten innerhalb der Abweichungsgrenze eines Nachbaus (0,4 % der
Teilediagonale, mindestens 0,1 mm) und keine ebene Fläche, deren Umriss sich selbst berührt, denn
die kann SolidCraft weder anzeigen noch exportieren. Sonst bleibt das Netz, wie es ist. Der Versuch kann bis zu etwa
einer Minute dauern. Ein solcher Volumenkörper zählt nie als erkannt.

## Noch nicht erkannt {#not-recognised-yet}

Diese Varianten sind nicht allgemein unterstützt; eingeschränkte Fälle können erkannt werden.
Seit v0.12.0 werden ganze Drehteile als Revolve geschrieben; v0.13.0 ergänzt gekrümmte
Sackloch-Profile, Kugel-/Kegelabträge und weitere Taschenrandfälle, v0.15.0
Verrundungen und Fasen an Rändern mit gerundeten Ecken, v0.16.0 Schicht-Teile mit seitlichen
Schnitten, v0.17.0 seitliche Schnitte in jedem Winkel sowie schräg in der Datei liegende Teile,
v0.18.0 Schichten mit schrägen Wänden sowie Verrundungen und Fasen, die an einer Wand enden oder von
Schnitten zerteilt sind; ein Teil, dessen Design SolidCraft nicht bauen kann, bekommt nun der nächste
Erkenner. v0.19.0 ergänzt gedrehte Zapfen mit kegeliger Spitze; ändert sich ein Maß, behalten
seitliche Schnitte ihren Platz in ihrer Schicht, und mehr Verrundungen und Fasen über gerundete Ecken bleiben an ihren Kanten. v0.20.0
ergänzt gravierte Schrift, Leisten an Wänden und ineinander laufende Schnitte und schreibt Bögen und
Langlöcher in den Schnitten kombinierter Teile mit eigenen Maßen. Der optionale
approximierte Kern ist kein verifizierter vollständiger Hybrid. Geplante Ergebnisstufen:
[Feature-Suche](/de/guide/feature-search).

- eine ganze geschlossene Kurve, die in einem Lauf weder Kreis noch Ellipse ist, und gekrümmte
  Seiten, die keine Spline innerhalb der Toleranz hält
- allgemeine Sackloch- oder schräge Langlöcher
- Ecken, die fast ihre ganze Seite entlang verrundet sind
- Taschen mit gekrümmten Seiten, andere Formen auf der Oberseite und Bohrungen, die einen Zapfen treffen, ohne an seinem Ende auszutreten, Blöcke auf der Unterseite sowie alles außer einem geraden runden Zapfen an einer Seitenwand
- allgemeine Sacklochbohrungen mit Bohrerspitze oder Senkung
- eine Verrundung oder Fase, die mitten auf einer Kante aufhört, an einer schrägen Wand liegt oder an einer
  runden Wand eines Teils endet, das nicht aus Schichten besteht; gleiche Fasen, die ein anderer Block des Teils teilweise zudeckt
- kombinierte Extrusionen mit runden Bohrungen, die in einer schrägen Fläche enden (sie bleiben Öffnungen ihrer Facetten), gesenkte Bohrungen, runde Bohrungen aus dem Boden einer Tasche (eine Mutterfalle), gekrümmte Seiten, die keine Kreisbögen sind oder in einer Kontur mit Öffnungen liegen, Schnitte, die einander berühren
- Schichten mit Senkungen an Bohrungen quer zu den Schichten oder mit einem schrägen
  Band, dessen Umriss an einem Ende mehr Ecken hat als am anderen

Die [Roadmap](/de/guide/roadmap) listet die Reihenfolge, in der sie kommen.
