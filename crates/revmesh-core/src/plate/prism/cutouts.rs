//! The plate's cut-outs from the two faces' boundary loops: through holes, slots,
//! polygonal cut-outs, blind holes and pockets, and their snapped dimensions.

use super::rim::FaceLoops;
use crate::mesh::{Vec3, snap_mm, snap_round};
use crate::plate::faces::Faces;
use crate::plate::geometry::{boundary_loops, distance, same_ellipse, signed_area};
use crate::plate::holes::Footprint;
use crate::plate::holes::{
    BlindHole, Cutouts, FittedHole, FittedSlot, Stepped, axis_rectangle, cutout_shape, polygon_cutout, round_hole, slot_shape,
};
use crate::plate::{MIN_HOLE_SEGMENTS, P2};
use crate::reason::Reason;
use crate::recognize::{Blind, CutoutSpec, HoleHead, HoleSpec, OutlinePocketSpec, PocketSpec, SlotSpec};

/// The holes, slots, cut-outs and pockets a plate has, from the two faces' boundary loops.
pub(crate) struct PlateCutouts {
    /// The through holes' circles, as fitted: the owning hole's index in the sorted `holes`
    /// (the design numbers them `hole_<n>`), the centre and the radius.
    pub(crate) circles: Vec<(usize, P2, f64)>,
    /// The loops the walls stand on, as meshed: the outline and the cut-outs'.
    pub(crate) wall_loops: Vec<Vec<P2>>,
    /// The slots' two end arcs (the slot's index in the sorted `slots`, centre, radius, corner,
    /// reach), bounded round walls the wall check uses too.
    pub(crate) slot_arcs: Vec<(usize, P2, f64, P2, f64)>,
    /// Every hole, sorted from left to right.
    pub(crate) holes: Vec<HoleSpec>,
    /// The straight slots, in mesh2cad's order.
    pub(crate) slots: Vec<SlotSpec>,
    /// The cut-outs, each counter-clockwise from its lowest corner, the leftmost of those,
    /// sorted by that corner; their corners and arcs as fitted (the output parameters snap, in
    /// `recognition`).
    pub(crate) cutouts: Vec<CutoutSpec>,
    /// Each cut-out's own loop's index in the top face's `loops`, in the `cutouts`' order.
    pub(crate) cutout_src: Vec<usize>,
    /// The rectangular pockets, sorted from left to right.
    pub(crate) pockets: Vec<PocketSpec>,
    /// The pockets of any other outline of straight sides, sorted by their first corner.
    pub(crate) outline_pockets: Vec<OutlinePocketSpec>,
    /// The stepped holes (a counterbore or a countersink).
    pub(crate) stepped: Vec<Stepped>,
    /// The blind holes and the pockets' mouths.
    pub(crate) blinds: Vec<BlindHole>,
}

/// Fits the cut-outs of the two faces' boundary loops into the plate's, pairing each with the
/// same cut-out on the other face. A cut-out that is not round may be a straight slot or a
/// polygon of straight sides; either must go straight through, unless it is a pocket's mouth.
pub(crate) fn pair_cutouts(faces: &Faces, face_loops: &FaceLoops, height: f64, tol: f64) -> Result<PlateCutouts, Reason> {
    let (tops, top_slots, top_polygons) = fit_loops(&face_loops.loops, tol)?;
    let (bottoms, bottom_slots, bottom_polygons) = fit_loops(&face_loops.bottom_loops, tol)?;
    let mut out = PlateCutouts {
        circles: Vec::new(),
        wall_loops: vec![face_loops.outline.clone()],
        slot_arcs: Vec::new(),
        holes: Vec::new(),
        slots: Vec::new(),
        cutouts: Vec::new(),
        cutout_src: Vec::new(),
        pockets: Vec::new(),
        outline_pockets: Vec::new(),
        stepped: Vec::new(),
        blinds: Vec::new(),
    };
    let pocket_mouths = pair_polygons(faces, &top_polygons, &bottom_polygons, face_loops, &mut out, height, tol)?;
    pair_slots(&top_slots, &bottom_slots, face_loops, &mut out, tol)?;
    let mut mouths: Vec<(Option<&HoleSpec>, BlindHole)> = pocket_mouths.into_iter().map(|b| (None, b)).collect();
    mouths.extend(pair_through_holes(faces, &tops, &bottoms, face_loops, &mut out, height, tol)?);
    floor_mouths(faces, mouths, &mut out, height, tol)?;
    Ok(out)
}

/// Fits the round holes, the straight slots and the polygonal cut-outs in one face's boundary
/// loops.
pub(crate) fn fit_loops(loops: &[Vec<P2>], tol: f64) -> Result<Cutouts, Reason> {
    let (mut holes, mut slots, mut polygons) = (Vec::new(), Vec::new(), Vec::new());
    for (k, l) in loops.iter().enumerate().filter(|(_, l)| signed_area(l) < 0.0) {
        if l.len() < MIN_HOLE_SEGMENTS {
            // Few corners: a polygonal cut-out first — a hexagon is a cut-out, not a hole — and
            // a round loop only through the RANSAC fit behind round_hole (roadmap 6.2).
            if let Some(poly) = cutout_shape(l, tol) {
                polygons.push((poly, k));
                continue;
            }
            match round_hole(l, tol) {
                Ok((h, c)) => holes.push((h, c, k)),
                Err(why) => return Err(why),
            }
            continue;
        }
        match round_hole(l, tol) {
            Ok((h, c)) => holes.push((h, c, k)),
            Err(why) => {
                if let Some((spec, geometry)) = slot_shape(l, tol) {
                    slots.push((spec, geometry, k));
                } else {
                    polygons.push((cutout_shape(l, tol).ok_or(why)?, k));
                }
            }
        }
    }
    Ok((holes, slots, polygons))
}

/// The cut-outs. A cut-out on both faces goes through; a polygon on one face only is a
/// pocket's mouth (a rectangle along X and Y, or any other outline of straight sides), its
/// floor found with the blind holes'. Returns the pockets' mouths. Each through cut-out is
/// written counter-clockwise from its lowest corner, the leftmost of those.
pub(crate) fn pair_polygons(
    faces: &Faces,
    top: &[(CutoutSpec, usize)],
    bottom: &[(CutoutSpec, usize)],
    face_loops: &FaceLoops,
    out: &mut PlateCutouts,
    height: f64,
    tol: f64,
) -> Result<Vec<BlindHole>, Reason> {
    let loops = &face_loops.loops;
    let bottom_loops = &face_loops.bottom_loops;
    let same_polygon = |a: &CutoutSpec, b: &CutoutSpec| {
        // Two elliptical cut-outs match when their ellipses are the same wall within the
        // tolerance (an empty corner list alone would match any two ellipse cut-outs, however
        // different); the comparison is geometric, as a near-circle's fitted angle is
        // ill-conditioned (see `same_ellipse`).
        if let (Some(ea), Some(eb)) = (&a.ellipse, &b.ellipse) {
            return same_ellipse(ea, eb, tol);
        }
        a.ellipse.is_none()
            && b.ellipse.is_none()
            && a.corners.len() == b.corners.len()
            && a.corners.iter().all(|p| b.corners.iter().any(|q| distance(*p, *q) <= tol))
    };
    // A cut-out's lowest, leftmost corner orders them; an elliptical one's centre does.
    let key = |c: &CutoutSpec| match &c.ellipse {
        Some(e) => e.centre,
        None => c.corners[0],
    };
    let pocket = |ring: &[P2], face_z: f64, inward: f64| -> Result<BlindHole, Reason> {
        let foot = match axis_rectangle(ring, tol) {
            Some((lo, hi)) => Footprint::Rect { lo, hi },
            None => Footprint::Polygon { ring: pocket_corners(ring, tol)? },
        };
        Ok(BlindHole { foot, ring: ring.to_vec(), face_z, inward, depth: 0.0 })
    };
    // Two rectangles matching on the faces are two pockets when floors lie between them, facets
    // facing up or down inside the rectangle.
    let floored = |ring: &[P2]| {
        axis_rectangle(ring, tol).is_some_and(|(lo, hi)| {
            let foot = Footprint::Rect { lo, hi };
            faces.caps.iter().any(|cap| cap.iter().all(|p| p[2] > tol && p[2] < height - tol && foot.contains([p[0], p[1]], tol)))
        })
    };
    let mut pocket_mouths = Vec::new();
    let mut paired = vec![false; bottom.len()];
    for (c, k) in top {
        match bottom.iter().position(|(other, _)| same_polygon(c, other)) {
            Some(j) if floored(&loops[*k]) => {
                paired[j] = true;
                pocket_mouths.push(pocket(&loops[*k], height, -1.0)?);
                pocket_mouths.push(pocket(&bottom_loops[bottom[j].1], 0.0, 1.0)?);
            }
            Some(j) => {
                paired[j] = true;
                out.wall_loops.push(loops[*k].clone());
                out.cutout_src.push(*k);
                // The shape is counter-clockwise already; its first corner is the lowest, the
                // leftmost of those, and the arc sides rotate with the corners. An elliptical
                // cut-out has no corners to rotate.
                let mut c = c.clone();
                let first = (0..c.corners.len())
                    .min_by(|&a, &b| c.corners[a][1].total_cmp(&c.corners[b][1]).then(c.corners[a][0].total_cmp(&c.corners[b][0])));
                let first = first.unwrap_or(0);
                c.corners.rotate_left(first);
                if !c.arcs.is_empty() {
                    c.arcs.rotate_left(first);
                }
                if !c.splines.is_empty() {
                    c.splines.rotate_left(first);
                }
                if !c.fillet_rs.is_empty() {
                    c.fillet_rs.rotate_left(first);
                }
                out.cutouts.push(c);
            }
            None => pocket_mouths.push(pocket(&loops[*k], height, -1.0)?),
        }
    }
    for ((_, k), _) in bottom.iter().zip(&paired).filter(|(_, paired)| !**paired) {
        pocket_mouths.push(pocket(&bottom_loops[*k], 0.0, 1.0)?);
    }
    let mut order: Vec<usize> = (0..out.cutouts.len()).collect();
    order.sort_by(|&a, &b| {
        let (ka, kb) = (key(&out.cutouts[a]), key(&out.cutouts[b]));
        ka[1].total_cmp(&kb[1]).then(ka[0].total_cmp(&kb[0]))
    });
    out.cutouts = order.iter().map(|&i| out.cutouts[i].clone()).collect();
    out.cutout_src = order.iter().map(|&i| out.cutout_src[i]).collect();
    Ok(pocket_mouths)
}

/// The holes' diameters rounded to round steps — but a pair whose rounded openings would merge
/// keeps its micrometre-snapped diameters: two Ø1.996 mm holes 1.999 mm apart have a valid
/// 0.003 mm wall, which rounding both to Ø2 would remove.
/// A hole's opening radius: its bore, or its head when the head is wider (a counterbore's or
/// countersink's diameter, a rim round's reach) — the rounded clearance checks must use it, or
/// rounding two adjacent counterbore heads can remove the wall between their recesses.
fn hole_opening_r(h: &HoleSpec) -> f64 {
    let head = match &h.head {
        Some(HoleHead::Counterbore { d, .. } | HoleHead::Countersink { d, .. }) => d / 2.0,
        Some(HoleHead::Round { r, .. }) => h.d / 2.0 + r,
        None => 0.0,
    };
    (h.d / 2.0).max(head)
}

pub(crate) fn snap_hole_diameters(holes: &mut [HoleSpec], height: f64, tol: f64) {
    let exact: Vec<f64> = holes.iter().map(|h| h.d).collect();
    let rounded: Vec<f64> = exact.iter().map(|&d| snap_round(d)).collect();
    let mut out = rounded.clone();
    // The heads' rounded radii, for the clearance check below.
    let mut head_out: Vec<f64> = holes
        .iter()
        .map(|h| match &h.head {
            Some(HoleHead::Counterbore { d, .. } | HoleHead::Countersink { d, .. }) => snap_round(*d) / 2.0,
            Some(HoleHead::Round { r, .. }) => snap_round(*r),
            None => 0.0,
        })
        .collect();
    for i in 0..holes.len() {
        for j in (i + 1)..holes.len() {
            let gap = (holes[i].x - holes[j].x).hypot(holes[i].y - holes[j].y);
            // Compare the rounded openings, heads included: two Ø2 bores with Ø5.996 counterbore
            // heads 5.999 mm apart have a valid 0.003 mm wall between the recesses, which rounding
            // both heads to Ø6 removes.
            let reach = (out[i] / 2.0).max(head_out[i]) + (out[j] / 2.0).max(head_out[j]);
            if gap < reach {
                out[i] = exact[i];
                out[j] = exact[j];
                head_out[i] = 0.0;
                head_out[j] = 0.0;
            }
        }
    }
    for (i, h) in holes.iter_mut().enumerate() {
        h.d = out[i];
        // Round the head too, but a counterbore or countersink must stay wider than its bore: a
        // Ø6.004 mm head over a Ø5.996 mm bore would round both to Ø6 and erase the shoulder.
        if let Some(head) = &mut h.head {
            match head {
                HoleHead::Counterbore { d, depth, .. } => {
                    let rd = snap_round(*d);
                    if rd > h.d && head_out[i] > 0.0 {
                        *d = rd;
                    }
                    // The rounded depth must leave bore under the counterbore's shoulder: a
                    // 4.996 mm deep counterbore in a 5 mm plate must not become 5 mm.
                    let rdepth = snap_round(*depth);
                    if rdepth < height - tol {
                        *depth = rdepth;
                    }
                }
                HoleHead::Countersink { d, .. } => {
                    let rd = snap_round(*d);
                    if rd > h.d && head_out[i] > 0.0 {
                        *d = rd;
                    }
                }
                HoleHead::Round { r, .. } => {
                    if head_out[i] > 0.0 {
                        *r = snap_round(*r);
                    }
                }
            }
        }
    }
}

/// Cross-type clearance between openings: a rounded pocket or slot must not partially overlap a
/// rounded hole or another opening — a 19.996 mm wide pocket at (20, 20) beside a Ø1.996 mm hole
/// at (30.999, 20) has a valid 0.003 mm wall, which rounding both removes. A hole fully inside a
/// pocket's floor (a nut trap) is fine. On conflict the involved dimensions revert to their
/// micrometre-snapped originals.
pub(crate) fn snap_cross_clearance(
    holes: &mut [HoleSpec],
    exact_hole_d: &[f64],
    slots: &mut [SlotSpec],
    exact_slot: &[(f64, f64)],
    pockets: &mut [PocketSpec],
    exact_pocket: &[(f64, f64)],
) {
    // Partial overlap between a circle and a rectangle (full containment is not an overlap).
    let circle_rect = |cx: f64, cy: f64, r: f64, lo: [f64; 2], hi: [f64; 2]| {
        if cx - r >= lo[0] && cx + r <= hi[0] && cy - r >= lo[1] && cy + r <= hi[1] {
            return false;
        }
        let qx = cx.clamp(lo[0], hi[0]);
        let qy = cy.clamp(lo[1], hi[1]);
        (cx - qx).hypot(cy - qy) < r
    };
    for i in 0..holes.len() {
        // The hole's full opening, head included: a counterbore's recess must keep its wall to a
        // neighbouring pocket or slot, not just its bore.
        let hr = hole_opening_r(&holes[i]);
        let (hx, hy) = (holes[i].x, holes[i].y);
        for j in 0..pockets.len() {
            let p = &pockets[j];
            let lo = [p.x - p.w / 2.0, p.y - p.l / 2.0];
            let hi = [p.x + p.w / 2.0, p.y + p.l / 2.0];
            if circle_rect(hx, hy, hr, lo, hi) {
                holes[i].d = exact_hole_d[i];
                pockets[j].w = exact_pocket[j].0;
                pockets[j].l = exact_pocket[j].1;
            }
        }
        for j in 0..slots.len() {
            let sl = &slots[j];
            let reach = sl.len / 2.0 + sl.w / 2.0;
            if (hx - sl.x).hypot(hy - sl.y) < hr + reach {
                holes[i].d = exact_hole_d[i];
                slots[j].len = exact_slot[j].0;
                slots[j].w = exact_slot[j].1;
            }
        }
    }
    for i in 0..pockets.len() {
        let p = &pockets[i];
        let lo = [p.x - p.w / 2.0, p.y - p.l / 2.0];
        let hi = [p.x + p.w / 2.0, p.y + p.l / 2.0];
        for j in 0..slots.len() {
            let sl = &slots[j];
            let reach = sl.len / 2.0 + sl.w / 2.0;
            if circle_rect(sl.x, sl.y, reach, lo, hi) {
                pockets[i].w = exact_pocket[i].0;
                pockets[i].l = exact_pocket[i].1;
                slots[j].len = exact_slot[j].0;
                slots[j].w = exact_slot[j].1;
            }
        }
    }
}

/// The slots' lengths and widths rounded to round steps, but never so far that the rounded slot
/// would reach an outer wall: a slot at x=4.998 with len 7.996 and w 1.996 has 0.002 mm
/// clearance, which rounding both to 8 and 2 would remove.
pub(crate) fn snap_slot_sizes(slots: &mut [SlotSpec], x: f64, y: f64) {
    let exact: Vec<(f64, f64)> = slots.iter().map(|s| (s.len, s.w)).collect();
    let mut out: Vec<(f64, f64)> = exact.iter().map(|&(len, w)| (snap_round(len), snap_round(w))).collect();
    // Clearance to the outer walls.
    for i in 0..slots.len() {
        let s = &slots[i];
        let reach = out[i].0 / 2.0 + out[i].1 / 2.0;
        if !(s.x - reach > 0.0 && s.x + reach < x && s.y - reach > 0.0 && s.y + reach < y) {
            out[i] = exact[i];
        }
    }
    // Separation between slots: two slots 1.999 mm apart with w 1.996 have a valid 0.003 mm wall,
    // which rounding both widths to 2 mm would remove. (Each slot is taken as a circle of its
    // reach around its centre — conservative.)
    for i in 0..slots.len() {
        for j in (i + 1)..slots.len() {
            let (a, b) = (&slots[i], &slots[j]);
            let reach = out[i].0 / 2.0 + out[i].1 / 2.0 + out[j].0 / 2.0 + out[j].1 / 2.0;
            if (a.x - b.x).hypot(a.y - b.y) < reach {
                out[i] = exact[i];
                out[j] = exact[j];
            }
        }
    }
    for (i, s) in slots.iter_mut().enumerate() {
        s.len = out[i].0;
        s.w = out[i].1;
    }
}

/// Blind depths rounded to round steps, keeping every floor and every web: each rounded depth
/// must leave floor under its cavity (a 4.996 mm pocket in a 5 mm plate stays 4.996), and two
/// cavities opening from opposite faces whose footprints overlap must keep their combined
/// rounded depths below the body's height, or their floors would meet in a through-opening.
pub(crate) fn snap_blind_depths(
    holes: &mut [HoleSpec],
    pockets: &mut [PocketSpec],
    outline_pockets: &mut [OutlinePocketSpec],
    height: f64,
    tol: f64,
) {
    let mut bottoms: Vec<bool> = Vec::new();
    let mut exact: Vec<f64> = Vec::new();
    let mut boxes: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for h in holes.iter() {
        let Some(b) = h.blind else { continue };
        bottoms.push(b.bottom);
        exact.push(b.depth);
        let r = h.d / 2.0;
        boxes.push(([h.x - r, h.y - r], [h.x + r, h.y + r]));
    }
    for p in pockets.iter() {
        bottoms.push(p.bottom);
        exact.push(p.depth);
        boxes.push(([p.x - p.w / 2.0, p.y - p.l / 2.0], [p.x + p.w / 2.0, p.y + p.l / 2.0]));
    }
    for p in outline_pockets.iter() {
        bottoms.push(p.bottom);
        exact.push(p.depth);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for c in &p.corners {
            for k in 0..2 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        boxes.push((lo, hi));
    }
    let mut out: Vec<f64> = exact
        .iter()
        .map(|&d| {
            let r = snap_round(d);
            if r >= height - tol { d } else { r }
        })
        .collect();
    for i in 0..exact.len() {
        for j in (i + 1)..exact.len() {
            if bottoms[i] == bottoms[j]
                || boxes[i].0[0] > boxes[j].1[0]
                || boxes[j].0[0] > boxes[i].1[0]
                || boxes[i].0[1] > boxes[j].1[1]
                || boxes[j].0[1] > boxes[i].1[1]
            {
                continue;
            }
            // Rounding must not change whether the two cavities connect: a bore through a step's
            // floor (3.003 mm deep from the bottom under a 2.004 mm step in a 5.007 mm plate)
            // stays open, and two blind cavities that did not meet must not be joined into a
            // through-opening.
            let was_open = exact[i] + exact[j] >= height - tol;
            let is_open = out[i] + out[j] >= height - tol;
            if was_open != is_open {
                out[i] = exact[i];
                out[j] = exact[j];
            }
        }
    }
    let mut k = 0;
    for h in holes.iter_mut().filter(|h| h.blind.is_some()) {
        if let Some(b) = &mut h.blind {
            b.depth = out[k];
        }
        k += 1;
    }
    for p in pockets.iter_mut() {
        p.depth = out[k];
        k += 1;
    }
    for p in outline_pockets.iter_mut() {
        p.depth = out[k];
        k += 1;
    }
}

/// The pockets' widths and lengths rounded to round steps, but never so far that the rounded
/// footprint would reach an outer wall: a 19.996 mm wide pocket centred at x=10 has a valid
/// 0.002 mm side wall, which rounding its width to 20 mm would remove.
pub(crate) fn snap_pocket_sizes(pockets: &mut [PocketSpec], x: f64, y: f64) {
    let exact_w: Vec<f64> = pockets.iter().map(|p| p.w).collect();
    let exact_l: Vec<f64> = pockets.iter().map(|p| p.l).collect();
    let mut w: Vec<f64> = exact_w.iter().map(|&v| snap_round(v)).collect();
    let mut l: Vec<f64> = exact_l.iter().map(|&v| snap_round(v)).collect();
    // Clearance to the outer walls.
    for i in 0..pockets.len() {
        let p = &pockets[i];
        if !(p.x - w[i] / 2.0 > 0.0 && p.x + w[i] / 2.0 < x && p.y - l[i] / 2.0 > 0.0 && p.y + l[i] / 2.0 < y) {
            w[i] = exact_w[i];
            l[i] = exact_l[i];
        }
    }
    // Separation between pockets on the same face: two 19.996 mm wide pockets 20 mm apart have a
    // valid 0.004 mm wall, which rounding both widths to 20 mm would remove.
    for i in 0..pockets.len() {
        for j in (i + 1)..pockets.len() {
            let (a, b) = (&pockets[i], &pockets[j]);
            if a.bottom != b.bottom {
                continue;
            }
            let overlap_x = a.x - w[i] / 2.0 < b.x + w[j] / 2.0 && b.x - w[j] / 2.0 < a.x + w[i] / 2.0;
            let overlap_y = a.y - l[i] / 2.0 < b.y + l[j] / 2.0 && b.y - l[j] / 2.0 < a.y + l[i] / 2.0;
            if overlap_x && overlap_y {
                w[i] = exact_w[i];
                l[i] = exact_l[i];
                w[j] = exact_w[j];
                l[j] = exact_l[j];
            }
        }
    }
    for (i, p) in pockets.iter_mut().enumerate() {
        p.w = w[i];
        p.l = l[i];
    }
}

/// Each step as a pocket cut from the top face down to the step's level: the step region's
/// outline (which shares edges with the plate's outline) as an outline pocket, and a blind over
/// it so the wall checks hold the step's wall and its level's facets.
pub(crate) fn add_steps(cutouts: &mut PlateCutouts, steps: &[(f64, Vec<[P2; 3]>)], height: f64, tol: f64) -> Result<(), Reason> {
    for (z, ts) in steps {
        for l in boundary_loops(ts, tol)?.iter().filter(|l| signed_area(l) > 0.0) {
            let corners = pocket_corners(l, tol)?;
            let depth = height - z;
            cutouts.outline_pockets.push(OutlinePocketSpec { corners: corners.clone(), depth: snap_mm(depth), bottom: false });
            cutouts.blinds.push(BlindHole {
                foot: Footprint::Polygon { ring: corners },
                ring: l.clone(),
                face_z: height,
                inward: -1.0,
                depth,
            });
        }
    }
    cutouts.outline_pockets.sort_by(|a, b| a.corners[0][1].total_cmp(&b.corners[0][1]).then(a.corners[0][0].total_cmp(&b.corners[0][0])));
    Ok(())
}

/// A pocket mouth's polygon of straight sides: counter-clockwise from its lowest corner, the
/// leftmost of those, its corners snapped.
fn pocket_corners(ring: &[P2], tol: f64) -> Result<Vec<P2>, Reason> {
    let mut corners = polygon_cutout(ring, tol).ok_or(Reason::new("reason.cutout.not_through"))?;
    if signed_area(&corners) < 0.0 {
        corners.reverse();
    }
    let mut corners: Vec<P2> = corners.iter().map(|p| p.map(snap_mm)).collect();
    let first = (0..corners.len()).min_by(|&a, &b| corners[a][1].total_cmp(&corners[b][1]).then(corners[a][0].total_cmp(&corners[b][0])));
    corners.rotate_left(first.unwrap_or(0));
    Ok(corners)
}

/// The straight slots, which must go straight through. In mesh2cad's order: by Y, then X, angle
/// and width.
pub(crate) fn pair_slots(
    top: &[FittedSlot],
    bottom: &[FittedSlot],
    face_loops: &FaceLoops,
    out: &mut PlateCutouts,
    tol: f64,
) -> Result<(), Reason> {
    if top.len() != bottom.len() || !top.iter().all(|(_, g, _)| bottom.iter().any(|(_, other, _)| g.matches(other, tol))) {
        return Err(Reason::new("reason.slot.not_through"));
    }
    // Sort the slots with their geometry and loop, in mesh2cad's order, so each end arc keeps
    // the number its slot gets in the design (`slot_<n>`).
    let mut fitted = top.to_vec();
    fitted.sort_by(|a, b| {
        a.0.y.total_cmp(&b.0.y).then(a.0.x.total_cmp(&b.0.x)).then(a.0.angle.total_cmp(&b.0.angle)).then(a.0.w.total_cmp(&b.0.w))
    });
    for (i, (spec, g, k)) in fitted.into_iter().enumerate() {
        out.slot_arcs.extend(g.halves().into_iter().map(|(centre, r, corner, t)| (i, centre, r, corner, t)));
        out.wall_loops.push(face_loops.loops[k].clone());
        out.slots.push(spec);
    }
    Ok(())
}

/// Pairs each circle on the top face with the circle about the same centre on the bottom face
/// (the circles as fitted; the parameters are rounded). Where the two differ, the wider one is
/// the mouth of a counterbore or a countersink. Returns the mouths of holes that go through
/// neither face: the blind holes'.
pub(crate) fn pair_through_holes<'a>(
    faces: &Faces,
    tops: &'a [FittedHole],
    bottoms: &'a [FittedHole],
    face_loops: &FaceLoops,
    out: &mut PlateCutouts,
    height: f64,
    tol: f64,
) -> Result<Vec<(Option<&'a HoleSpec>, BlindHole)>, Reason> {
    let loops = &face_loops.loops;
    let bottom_loops = &face_loops.bottom_loops;
    let mut mouths = Vec::new();
    let mut paired = vec![false; bottoms.len()];
    for (hole, (centre, top_r), loop_index) in tops {
        let Some(j) = bottoms.iter().position(|(_, (c, _), _)| distance(*c, *centre) <= tol) else {
            mouths.push((Some(hole), blind_mouth(*centre, *top_r, &loops[*loop_index], height, -1.0)));
            continue;
        };
        paired[j] = true;
        let (_, (bottom_centre, bottom_r), bottom_index) = &bottoms[j];
        if (top_r - bottom_r).abs() <= tol {
            out.circles.push((0, *centre, *top_r)); // the owning index is set once `holes` is sorted
            out.wall_loops.push(loops[*loop_index].clone());
            out.holes.push(hole.clone());
            continue;
        }
        let (spec, s) = stepped_hole(
            faces,
            (*centre, *top_r),
            (*bottom_centre, *bottom_r),
            (&loops[*loop_index], &bottom_loops[*bottom_index]),
            face_loops.loop_z[*loop_index],
            height,
            tol,
        )?;
        out.holes.push(spec);
        out.stepped.push(s);
    }
    for ((hole, (centre, r), k), _) in bottoms.iter().zip(&paired).filter(|(_, paired)| !**paired) {
        mouths.push((Some(hole), blind_mouth(*centre, *r, &bottom_loops[*k], 0.0, 1.0)));
    }
    Ok(mouths)
}

/// A blind hole's round mouth on one face only; its depth is found from the facets within it.
pub(crate) fn blind_mouth(centre: P2, r: f64, ring: &[P2], face_z: f64, inward: f64) -> BlindHole {
    BlindHole { foot: Footprint::Round { centre, r }, ring: ring.to_vec(), face_z, inward, depth: 0.0 }
}

/// The floors of the blind holes' and the pockets' mouths: the nearest facets facing up or down
/// within each footprint (beyond them may lie the floor of a pocket facing it from the other
/// face). That they are flat and all at one depth is checked with the other facets below.
pub(crate) fn floor_mouths(
    faces: &Faces,
    mouths: Vec<(Option<&HoleSpec>, BlindHole)>,
    out: &mut PlateCutouts,
    height: f64,
    tol: f64,
) -> Result<(), Reason> {
    for (hole, mut b) in mouths {
        let (face_z, inward) = (b.face_z, b.inward);
        let inside = |p: &Vec3| p[2] > tol && p[2] < height - tol;
        b.depth = faces
            .caps
            .iter()
            .filter(|cap| cap.iter().all(|p| inside(p) && b.reaches([p[0], p[1]], tol)))
            .flatten()
            .map(|p| (p[2] - face_z) * inward)
            .reduce(f64::min)
            .ok_or(Reason::new("reason.hole.no_floor"))?;
        match (hole, &b.foot) {
            (Some(hole), _) => {
                out.holes.push(HoleSpec { blind: Some(Blind { depth: snap_mm(b.depth), bottom: inward > 0.0 }), ..hole.clone() });
            }
            (None, Footprint::Rect { lo, hi }) => {
                let [x, y] = b.foot.middle().map(snap_mm);
                out.pockets.push(PocketSpec {
                    x,
                    y,
                    w: snap_mm(hi[0] - lo[0]),
                    l: snap_mm(hi[1] - lo[1]),
                    depth: snap_mm(b.depth),
                    bottom: inward > 0.0,
                });
            }
            (None, Footprint::Polygon { ring }) => {
                out.outline_pockets.push(OutlinePocketSpec { corners: ring.clone(), depth: snap_mm(b.depth), bottom: inward > 0.0 });
            }
            (None, Footprint::Round { .. }) => unreachable!("a round mouth is a hole's"),
        }
        out.blinds.push(b);
    }
    out.holes.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    // Each through hole's circle carries its hole's index in the sorted holes, so the wall
    // labels name the design's `hole_<n>`, not the order the circles were fitted in.
    for c in &mut out.circles {
        let best = out
            .holes
            .iter()
            .enumerate()
            .map(|(i, h)| (i, distance([h.x, h.y], c.1)))
            .filter(|(_, d)| *d <= tol)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = best {
            c.0 = i;
        }
    }
    out.pockets.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    out.outline_pockets.sort_by(|a, b| a.corners[0][1].total_cmp(&b.corners[0][1]).then(a.corners[0][0].total_cmp(&b.corners[0][0])));
    Ok(())
}

/// Whether the mouth of the stepped hole `s` (its corners between the faces `mine`) is a round of
/// its rim: a quarter circle about (mouth radius, as deep as the mouth is wider than the bore),
/// meshed in steps along it no coarser than a round hole's (a round in one step has no corners
/// between the face and the bore: it is a 90° countersink, which looks the same). Every corner
/// between lies on it, or off it by no more than its facets do (a corner an exporter added
/// within one): that allowance, the sagitta of its largest step along the quarter circle and
/// of the loops' facets round the axis, is returned.
fn rounded_rim(s: &Stepped, mine: &[Vec3], tol: f64) -> Option<(f64, f64)> {
    let depth = |p: &Vec3| (p[2] - s.face_z) * s.inward;
    let r = |p: &Vec3| distance([p[0], p[1]], s.centre);
    let between: Vec<&Vec3> =
        mine.iter().filter(|p| depth(p) > tol && depth(p) < s.head_r - s.bore_r + tol && r(p) > s.bore_r + tol).collect();
    if between.is_empty() {
        return None;
    }
    // The round as a torus about the bore's axis (6.3): a circle in the (radial, depth) profile
    // plane fitted to the corners between the faces — its centre is the mouth's radius and the
    // round's depth, its radius the round's.
    let profile: Vec<P2> = between.iter().map(|p| [r(p), depth(p)]).collect();
    let ([head_r, round_d], f) = if let Some(fit) = crate::plate::geometry::fit_torus(&profile, tol) {
        fit
    } else {
        // Fewer than three corners, or no circle through them: each corner alone gives the
        // radius, `a` out from the bore and `d` down from the face on the quarter circle.
        let f = between.iter().map(|p| (r(p) - s.bore_r, depth(p))).map(|(a, d)| a + d + (2.0 * a * d).sqrt()).sum::<f64>()
            / between.len() as f64;
        ([s.bore_r + f, f], f)
    };
    // The mouth as measured agrees with the fitted circle: as wide, or narrower by no more than
    // the round's first facets can lie within the tolerance of the face (rising by `tol` at
    // most, they reach `sqrt(2 f tol)` in from the mouth).
    let narrower = head_r - s.head_r;
    if narrower < -tol || narrower > (2.0 * f * tol).sqrt() + tol {
        return None;
    }
    let off = |p: &Vec3| ((r(p) - head_r).hypot(depth(p) - round_d) - f).abs();
    // The steps along the quarter circle between its own corners (those on it), from the face
    // (at -90° about its centre) to the bore (at 180°).
    let along = |p: &Vec3| (depth(p) - round_d).atan2(r(p) - head_r).rem_euclid(2.0 * std::f64::consts::PI);
    let mut angles: Vec<f64> = between.iter().filter(|p| off(p) <= tol).map(|p| along(p)).collect();
    angles.extend([1.5 * std::f64::consts::PI, std::f64::consts::PI]);
    angles.sort_by(f64::total_cmp);
    let step = angles.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    if step > crate::plate::MAX_HOLE_STEP + 1e-9 {
        return None;
    }
    let round_the_axis =
        (crate::plate::geometry::sagitta(&s.mouth, s.head_r) / s.head_r).max(crate::plate::geometry::sagitta(&s.bore, s.bore_r) / s.bore_r);
    let slack = f * (1.0 - (step / 2.0).cos()) + head_r * round_the_axis;
    // A round is tangent to the bore's wall (its centre one radius out from the bore) and to the
    // face (one radius deep, within the round's own facets); a cone's profile fits a circle with
    // its centre elsewhere.
    let bore_sag = crate::plate::geometry::sagitta(&s.bore, s.bore_r);
    if (head_r - f - s.bore_r).abs() > bore_sag + tol || (round_d - f).abs() > slack + tol {
        return None;
    }
    // It meets the bore where the bore's corners nearest the face are, at its own depth (a
    // flatter cone meets it higher up, though its corners may fit a round as wide): the
    // shallowest of them lies as deep as the round is at its radius.
    let bore_in = s.bore_r - bore_sag - tol;
    let round_at = |p: &Vec3| round_d - (f * f - (head_r - r(p)).powi(2)).max(0.0).sqrt();
    let meets =
        mine.iter().filter(|p| depth(p) > tol && r(p) >= bore_in && r(p) <= s.bore_r + tol).min_by(|a, b| depth(a).total_cmp(&depth(b)));
    if meets.is_none_or(|p| (depth(p) - round_at(p)).abs() > slack + tol) {
        return None;
    }
    between.iter().all(|p| off(p) <= slack + tol).then_some((f, slack))
}

/// A hole whose top and bottom circles differ in radius: the wider one is the mouth of a
/// counterbore or a countersink, told apart by the corners between the faces.
pub(crate) fn stepped_hole(
    faces: &Faces,
    top: (P2, f64),
    bottom: (P2, f64),
    loops: (&[P2], &[P2]),
    top_z: f64,
    height: f64,
    tol: f64,
) -> Result<(HoleSpec, Stepped), Reason> {
    let (top_centre, top_r) = top;
    let (bottom_centre, bottom_r) = bottom;
    let centre = [f64::midpoint(top_centre[0], bottom_centre[0]), f64::midpoint(top_centre[1], bottom_centre[1])];
    let on_top = top_r > bottom_r;
    let (head_r, bore_r) = if on_top { (top_r, bottom_r) } else { (bottom_r, top_r) };
    // The mouth may lie on a step's level, not the top face: measure from where it opens.
    let (face_z, inward) = if on_top { (top_z, -1.0) } else { (0.0, 1.0) };
    let (mouth, bore) = if on_top { (loops.0.to_vec(), loops.1.to_vec()) } else { (loops.1.to_vec(), loops.0.to_vec()) };
    let mut s =
        Stepped { centre, bore_r, head_r, bore, mouth, face_z, inward, depth: 0.0, counterbore: false, rounded: false, round_slack: 0.0 };
    // Its corners between the faces tell the kind: a counterbore has some on its wide wall,
    // down to its floor; a countersink's cone meets the bore at the bore's corners nearest
    // the face. The ceiling is the mouth's own face: a mouth opening on a step's level has its
    // vertices at that level, and they are the mouth, not a floor.
    let ceiling = if on_top { face_z } else { height };
    let inside = |p: &Vec3| p[2] > tol && p[2] < ceiling - tol;
    let mine: Vec<Vec3> =
        faces.between.iter().chain(faces.caps.iter().flatten()).copied().filter(|p| inside(p) && s.reaches([p[0], p[1]], tol)).collect();
    let depth = |p: &Vec3| (p[2] - face_z) * inward;
    let r = |p: &Vec3| distance([p[0], p[1]], centre);
    let extent = if on_top { face_z } else { height };
    // A countersink running right through the plate (roadmap 8.4): the wall between the faces
    // is one straight cone from the mouth down to the far face — with no corner between the
    // faces the wall runs from one face's ring straight to the other's, and with corners they
    // all lie on that cone, within their chords' sagitta as for the walls. (A turned ring's
    // facets cut inside the cone; the wall checks refuse them.)
    let cone_through = mine.iter().all(|p| (r(p) - (head_r - (head_r - bore_r) * depth(p) / extent)).abs() <= tol + s.sagitta());
    if let Some(floor) = mine.iter().filter(|p| (r(p) - head_r).abs() <= tol).map(depth).reduce(f64::max) {
        s.counterbore = true;
        s.depth = floor;
    } else if let Some((f, slack)) = rounded_rim(&s, &mine, tol) {
        // A round of the rim of radius `f`, as deep: the mouth is the bore widened by it (its
        // first, nearly flat facets may lie within the tolerance of the face, the face's loop a
        // little narrower).
        s.rounded = true;
        s.round_slack = slack;
        s.head_r = bore_r + f;
        s.depth = f;
    } else if cone_through {
        s.depth = extent;
    } else {
        s.depth =
            mine.iter().filter(|p| (r(p) - bore_r).abs() <= tol).map(depth).reduce(f64::min).ok_or(Reason::new("reason.hole.tapered"))?;
    }
    if s.depth <= tol || s.depth > extent + tol || (!cone_through && s.depth >= extent - tol) {
        return Err(Reason::new("reason.hole.head_too_deep"));
    }
    let spec = HoleSpec { x: snap_mm(centre[0]), y: snap_mm(centre[1]), d: snap_mm(2.0 * bore_r), head: Some(s.head()), blind: None };
    Ok((spec, s))
}
