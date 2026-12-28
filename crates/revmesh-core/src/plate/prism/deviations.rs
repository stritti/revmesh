//! Surface distances for the import report's prism and wall measurements.

use super::checks::slot_sides_of;
use super::cutouts::{add_steps, pair_cutouts};
use super::rim::{TopFillet, edge_fillet_kind, face_outlines, rim_fillet, rotate_to_box_order, round_radius, step_levels};
use crate::mesh::{Mesh, Vec3, cross, length, sub};
use crate::plate::faces::split_faces;
use crate::plate::geometry::{distance, segment_distance};
use crate::plate::outline::{OutlineShape, outline_shape};
use crate::plate::walls::Walls;
use crate::plate::{CHORD_FACET_SPAN, P2, tolerance};
use crate::reason::Reason;
use crate::recognize::{ArcSide, CutoutSpec, PlateSpec};

/// Records the farthest deviation seen for a report label.
fn note_deviation(worst: &mut std::collections::BTreeMap<String, f64>, label: &str, d: f64) {
    let e = worst.entry(label.to_owned()).or_insert(0.0);
    if d > *e {
        *e = d;
    }
}

/// The mesh's per-face surface deviation from the recognised plate: each wall piece's label with
/// the farthest its sampled mesh points lie from it (a facet chord of a round wall bows inward by
/// its sagitta; planar faces lie exactly on theirs). A box rounded all over is measured against
/// its rounded envelope ("rounded surface"), its holes against their circles. Empty when the mesh
/// is no Z prism. Best effort: any pipeline error yields no report rather than failing the import.
#[allow(clippy::too_many_lines)] // one sample kind after another, each with its own exclusions
pub(crate) fn face_deviations(mesh: &Mesh) -> Vec<(String, f64)> {
    face_deviations_spec(mesh, None)
}

/// [`face_deviations`], measured against the emitted (rounded) plate spec where one is given:
/// the top face's deviation is how far the rounded thickness moved it, and a hole's circle is
/// the rounded diameter, so the report reflects the solid that is actually written.
#[allow(clippy::too_many_lines)] // the whole deviation pipeline, one pass
pub(crate) fn face_deviations_spec(mesh: &Mesh, spec: Option<&PlateSpec>) -> Vec<(String, f64)> {
    let run = || -> Result<Vec<(String, f64)>, Reason> {
        let bounds = mesh.bounds().ok_or(Reason::new("reason.mesh.empty"))?;
        let size = bounds.size();
        let scale = size[0].max(size[1]).max(size[2]);
        let tol = tolerance(scale);
        if size.iter().any(|s| *s <= tol) {
            return Err(Reason::new("reason.mesh.flat"));
        }
        let faces = split_faces(mesh, bounds.min, bounds.max[2], tol)?;
        let steps = step_levels(&faces, size[2], tol)?;
        let face_loops = face_outlines(&faces, &steps, size[2], tol)?;
        let OutlineShape { mut corners, mut radii, arcs: side_arcs, splines: side_splines, ellipse } =
            outline_shape(&face_loops.outline, tol)?;
        let rim = rim_fillet(&face_loops.outline, &corners, &radii, size, tol);
        // A top- or bottom-edge round's or chamfer's surface (roadmap 8.4) is measured against its
        // own cylinder or plane, labelled per carried edge; the flags are in the box-edge order,
        // so the corners rotate to start at the box's lowest, leftmost corner, as in the
        // recogniser.
        let mut top_fillet = face_loops.top_fillet;
        let mut bottom_fillet = face_loops.bottom_fillet;
        if top_fillet.is_some() || bottom_fillet.is_some() {
            rotate_to_box_order(&mut corners, &mut radii);
            for (t, at_top) in [(&mut top_fillet, true), (&mut bottom_fillet, false)] {
                let Some(f) = t else { continue };
                // The radius from the curved surface, as in the recogniser.
                f.v = round_radius(f, &faces.between, &corners, &radii, if at_top { size[2] } else { 0.0 }, at_top, tol);
                // The deviation pipeline never runs the recogniser's kind classification, so tell
                // round from chamfer here too, or chamfers would be measured against the cylinder.
                let chamfer = edge_fillet_kind(
                    mesh,
                    bounds.min,
                    bounds.max[2],
                    if at_top { bounds.max[2] } else { bounds.min[2] },
                    at_top,
                    &corners,
                    &radii,
                    f,
                    tol,
                )
                .unwrap_or(false);
                f.chamfer = chamfer;
            }
        }
        let top_rel = size[2];
        let edge_fillet_dev = |f: &TopFillet, at_top: bool, p: Vec3, chord: f64| -> Option<(String, f64)> {
            let face = if at_top { "top" } else { "bottom" };
            let s = if at_top { 1.0 } else { -1.0 };
            let face_z = if at_top { top_rel } else { 0.0 };
            let axis_z = face_z - s * f.v;
            let plan = [p[0], p[1]];
            // A sample of an uncarried edge's vertical end wall (plan on its line) is measured
            // against the wall, not the treatment — even inside a carried edge's strip footprint.
            if (0..4).any(|j| !f.edges[j] && segment_distance(plan, corners[j], corners[(j + 1) % 4]) <= tol) {
                return None;
            }
            // Within the band's depth from the face.
            if s * (face_z - p[2]) < -f.v - tol || s * (face_z - p[2]) > f.v + tol {
                return None;
            }
            // A corner blend's samples first: near a corner they also lie in the adjacent edges'
            // strip footprints, but on the sphere octant, not the cylinders.
            let blend = (0..4).find_map(|c| {
                let centre = f.blend_centre(c, &corners, &radii, tol)?;
                if !f.in_blend(plan, c, &corners, &radii, tol) {
                    return None;
                }
                let d = [p[0] - centre[0], p[1] - centre[1], p[2] - axis_z];
                let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let dev = (dist - f.v).abs();
                Some((format!("{face} corner {} round", c + 1), (dev - chord * chord / (8.0 * f.v)).max(0.0)))
            });
            blend.or_else(|| {
                (0..4).find_map(|i| {
                    if !f.owns(plan, i, &corners, tol) {
                        return None;
                    }
                    let (_, o) = TopFillet::plan_offsets(plan, i, &corners);
                    let dev = if f.chamfer {
                        let (n, q) = f.chamfer_plane(i, &corners, face_z, at_top);
                        (n[0] * (p[0] - q[0]) + n[1] * (p[1] - q[1]) + n[2] * (p[2] - q[2])).abs()
                    } else {
                        let dz = p[2] - axis_z;
                        ((o + f.v) * (o + f.v) + dz * dz).sqrt() - f.v
                    }
                    .abs();
                    // A chord's middle bows inward by up to its sagitta.
                    let sag = if f.v > 0.0 { CHORD_FACET_SPAN * chord * chord / (8.0 * f.v) } else { 0.0 };
                    Some((format!("{face} edge {} {}", i + 1, if f.chamfer { "chamfer" } else { "round" }), (dev - sag).max(0.0)))
                })
            })
        };
        let top_fillet_dev =
            |p: Vec3, chord: f64| -> Option<(String, f64)> { top_fillet.and_then(|f| edge_fillet_dev(&f, true, p, chord)) };
        let bottom_fillet_dev =
            |p: Vec3, chord: f64| -> Option<(String, f64)> { bottom_fillet.and_then(|f| edge_fillet_dev(&f, false, p, chord)) };
        let mut cutouts = pair_cutouts(&faces, &face_loops, size[2], tol)?;
        add_steps(&mut cutouts, &steps, size[2], tol)?;
        // Against the ideal walls only, not the meshed boundary loops (a facet's own chord would
        // measure zero): outline sides, arc sides and corner rounds, the holes' circles, the
        // slots' arcs and straight sides, the cut-outs' straight sides. A box rounded all over
        // has no straight side walls: its surface is the rounded envelope around the inner box,
        // measured directly, and only its holes' circles are indexed.
        let slot_sides = slot_sides_of(&cutouts);
        // The holes' circles as emitted (the rounded diameters), matched to the fitted circles by
        // centre; without a spec the fitted radii are used.
        let circles: Vec<(usize, P2, f64)> = match spec {
            Some(s) => cutouts
                .circles
                .iter()
                .map(|&(n, c, r)| (n, c, s.holes.iter().find(|h| distance(c, [h.x, h.y]) <= tol).map_or(r, |h| h.d / 2.0)))
                .collect(),
            None => cutouts.circles.clone(),
        };
        let walls = if rim.is_some() {
            Walls::new(&[], &[], &circles, &cutouts.slot_arcs, &[], &[], None, &[], &[], &slot_sides, &[], 0, scale, tol)
        } else {
            Walls::new(
                &corners,
                &radii,
                &circles,
                &cutouts.slot_arcs,
                &side_arcs,
                &side_splines,
                ellipse,
                &[],
                &cutouts.cutouts,
                &slot_sides,
                &[],
                0,
                scale,
                tol,
            )
        };
        // No wall of the part is indexed, and the box is not rounded all over: no deviation to
        // report.
        if walls.pieces.is_empty() && rim.is_none() {
            return Ok(Vec::new());
        }
        let mut worst: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
        // The faces themselves lie in their planes by construction.
        if rim.is_none() {
            // The emitted top face lies at the rounded thickness, not the fitted one; float noise
            // below the tolerance still reports as zero.
            let top_dev = spec.map_or(0.0, |s| {
                let d = (s.z - size[2]).abs();
                if d > tol { d } else { 0.0 }
            });
            note_deviation(&mut worst, "top face", top_dev);
            note_deviation(&mut worst, "bottom face", 0.0);
        }
        // Wall corners and chord middles: their distance to the nearest ideal wall. `faces`
        // keeps every point relative to the mesh's lowest corner, as the walls are.
        // Samples of unsupported features (blind or stepped holes, whose surfaces are not
        // indexed) are excluded rather than attributed to distant outer walls.
        let in_unsupported = |p: Vec3| cutouts.stepped.iter().any(|s| s.holds(p, tol)) || cutouts.blinds.iter().any(|b| b.holds(p, tol));
        let footprint_unsupported = |q: P2| {
            cutouts.stepped.iter().any(|s| distance(q, s.centre) <= s.head_r + tol)
                || cutouts.blinds.iter().any(|b| b.foot.contains(q, tol))
        };
        // On a box rounded all over every surface point but a hole's lies on the rounded
        // envelope: measure those against it, the holes' bore points against their circles.
        // A sample point of an opening (a hole's circle, a slot's end arc or straight side), so
        // on a rounded box it is measured against the opening's own walls, not the envelope.
        let in_opening = |q: P2| {
            cutouts.circles.iter().any(|&(_, c, r)| distance(q, c) <= r + tol)
                || cutouts.slot_arcs.iter().any(|&(_, c, r, _, _)| distance(q, c) <= r + tol)
                || slot_sides.iter().any(|&(_, a, b)| segment_distance(q, a, b) <= tol)
        };
        let note_point = |worst: &mut std::collections::BTreeMap<String, f64>, p: Vec3| {
            let q = [p[0], p[1]];
            if rim.is_none()
                && let Some((label, d)) = top_fillet_dev(p, 0.0).or_else(|| bottom_fillet_dev(p, 0.0))
            {
                note_deviation(worst, &label, d);
                return;
            }
            if let Some(rim) = &rim {
                if in_opening(q)
                    && let Some((d, k)) = walls.deviation(q, &[])
                {
                    note_deviation(worst, &walls.labels[k], d);
                } else if !in_opening(q) && !footprint_unsupported(q) {
                    note_deviation(worst, "rounded surface", rim.deviation(p));
                }
            } else if !in_unsupported(p)
                && let Some((d, k)) = walls.deviation(q, &[])
            {
                note_deviation(worst, &walls.labels[k], d);
            }
        };
        for p in &faces.between {
            note_point(&mut worst, *p);
        }
        for p in &faces.rim {
            // Bottom-rim mouths of unsupported features (a bottom blind hole's, a step's) are
            // excluded like the other sample kinds, not attributed to distant outer walls.
            if footprint_unsupported(*p) && rim.is_none() {
                continue;
            }
            if rim.is_some() {
                note_point(&mut worst, [p[0], p[1], 0.0]);
            } else if let Some((d, k)) = walls.deviation(*p, &[]) {
                note_deviation(&mut worst, &walls.labels[k], d);
            }
        }
        let note_chord = |worst: &mut std::collections::BTreeMap<String, f64>, a: P2, b: P2, middle: P2, middle3: Vec3| {
            // A chord of an unsupported feature (a blind or stepped hole's bore or mouth) has
            // no indexed surface: skip it rather than attributing it to a distant outer wall.
            if footprint_unsupported(a) || footprint_unsupported(middle) {
                return;
            }
            if let Some(rim) = &rim {
                if in_opening(a) || in_opening(b) || in_opening(middle) {
                    for p in [a, b] {
                        if let Some((d, k)) = walls.deviation(p, &[]) {
                            note_deviation(worst, &walls.labels[k], d);
                        }
                    }
                    if let Some((d, k)) = walls.deviation_chord(a, b, middle) {
                        note_deviation(worst, &walls.labels[k], d);
                    }
                } else {
                    // Only the chord's real middle (a mesh point with its own height): the ends'
                    // vertices are sampled with their heights via `faces.between`, and mixing an
                    // end's XY with the middle's Z would measure a point off the mesh.
                    note_deviation(worst, "rounded surface", rim.deviation(middle3));
                }
                return;
            }
            if let Some((label, d)) = top_fillet_dev(middle3, distance(a, b)).or_else(|| bottom_fillet_dev(middle3, distance(a, b))) {
                note_deviation(worst, &label, d);
                return;
            }
            for p in [a, b] {
                if let Some((d, k)) = walls.deviation(p, &[]) {
                    note_deviation(worst, &walls.labels[k], d);
                }
            }
            // The chord's middle is measured against the wall owning its ends (a coarse round
            // wall's middle lies several cells inside its circle, so the wall is found through
            // the ends), not against a neighbouring feature that happens to lie nearer.
            if let Some((d, k)) = walls.deviation_chord(a, b, middle) {
                note_deviation(worst, &walls.labels[k], d);
            }
        };
        for &(a, b, mid_z, _) in &faces.chords {
            let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), mid_z];
            note_chord(&mut worst, a, b, [middle[0], middle[1]], middle);
        }
        // The boundary loops' chords too: `split_faces` skips edges lying wholly on a face, so a
        // coarsely tessellated rim's chords would otherwise not be sampled. With a top-edge round
        // the outline is the bottom face's (the plate's full outline), so the top face's own loops
        // are the rings to sample; with a bottom-edge round it is the top face's, so the bottom
        // face's own loops are.
        let top_rings: Vec<&Vec<P2>> = if top_fillet.is_some() {
            face_loops.loops.iter().collect()
        } else {
            std::iter::once(&face_loops.outline).chain(face_loops.loops.iter()).collect()
        };
        for ring in top_rings {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                if distance(a, b) > tol {
                    let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                    note_chord(&mut worst, a, b, mid, [mid[0], mid[1], size[2]]);
                }
            }
        }
        if bottom_fillet.is_some() {
            for ring in &face_loops.bottom_loops {
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    if distance(a, b) > tol {
                        let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                        note_chord(&mut worst, a, b, mid, [mid[0], mid[1], 0.0]);
                    }
                }
            }
        }
        Ok(worst.into_iter().collect())
    };
    run().unwrap_or_default()
}

/// The per-face surface deviation of one extrusion of a combined part or one band of a stack
/// (roadmap 5.4): `mesh` already rotated into the axis's frame with the spec's corner at the
/// origin, the outline's sides, the cut-outs', blind cuts' and holes' circles indexed as walls,
/// and every
/// mesh edge whose ends lie on one of them measured (a facet chord's middle bows inward by its
/// sagitta; a point on another extrusion's wall is not on these and is skipped). `span` limits
/// the samples to the run along the axis (an extrusion's is the whole box). `prefix` labels the
/// walls ("extrude z", "band 2"). Best effort: any error yields no report.
#[allow(clippy::too_many_arguments)] // one outline's walls, its span and its label prefix
pub(crate) fn walls_deviations(
    mesh: &Mesh,
    outline: &[P2],
    arcs: &[Option<ArcSide>],
    cutouts: &[CutoutSpec],
    cuts: &[(usize, Vec<P2>)],
    circles: &[(usize, P2, f64)],
    cutout_base: usize,
    span: (f64, f64),
    prefix: &str,
) -> Vec<(String, f64)> {
    let run = || -> Result<Vec<(String, f64)>, Reason> {
        let bounds = mesh.bounds().ok_or(Reason::new("reason.mesh.empty"))?;
        let size = bounds.size();
        let scale = size[0].max(size[1]).max(size[2]);
        let tol = tolerance(scale);
        let mut walls = Walls::new(outline, &[], circles, &[], arcs, &[], None, &[], cutouts, &[], cuts, cutout_base, scale, tol);
        for label in &mut walls.labels {
            *label = format!("{prefix} {label}");
        }
        let mut worst: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
        for t in &mesh.triangles {
            // Only a vertical facet's edges are wall chords: a cap's interior diagonals (a blind
            // hole's floor's fan, a band's level's) have both ends on a circle but are no wall.
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = length(n);
            if len > 0.0 && (n[2] / len).abs() > 0.5 {
                continue;
            }
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (t[i], t[j]);
                if a[2] < span.0 - tol || a[2] > span.1 + tol || b[2] < span.0 - tol || b[2] > span.1 + tol {
                    continue;
                }
                let (qa, qb) = ([a[0], a[1]], [b[0], b[1]]);
                let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                // An end counts as on a wall only within the tolerance (a recognised part's
                // wall corners lie on theirs); a cap's diagonal whose ends are two corners of
                // different walls is no wall chord, and its middle is not measured.
                let dev_a = walls.deviation(qa, &[]).filter(|(d, _)| *d <= tol);
                let dev_b = walls.deviation(qb, &[]).filter(|(d, _)| *d <= tol);
                for dev in [dev_a, dev_b].into_iter().flatten() {
                    let (d, k) = dev;
                    note_deviation(&mut worst, &walls.labels[k], d);
                }
                if dev_a.is_some()
                    && dev_b.is_some()
                    && walls.holds_chord(qa, qb)
                    && let Some((d, k)) = walls.deviation_chord(qa, qb, middle)
                {
                    note_deviation(&mut worst, &walls.labels[k], d);
                }
            }
        }
        Ok(worst.into_iter().collect())
    };
    run().unwrap_or_default()
}
