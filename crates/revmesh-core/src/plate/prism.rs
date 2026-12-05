//! Recognising the prism itself: the pipeline over the faces' loops — outline, cut-outs,
//! prism and wall checks, and the recognition from the outline's corners.

use super::faces::{Faces, FacetClass, facet_info, split_faces};
use super::geometry::{boundary_loops, distance, same_ellipse, segment_distance, signed_area};
use super::holes::{
    BlindHole, Cutouts, FittedHole, FittedSlot, Stepped, axis_rectangle, cutout_shape, inside_polygon, polygon_cutout, round_hole,
    slot_shape,
};
use super::outline::{OutlineShape, outline_shape};
use super::walls::Walls;
use super::{AREA_MATCH_REL, CAP_NORMAL_MIN, CHORD_FACET_SPAN, MIN_HOLE_SEGMENTS, NOT_CLOSED, NOT_FLAT, P2, VOLUME_MATCH_REL, tolerance};
use crate::mesh::{Mesh, Vec3, cross, length, snap_mm, snap_round, sub};
use crate::reason::Reason;
use crate::recognize::{
    ArcSide, Blind, CutoutSpec, EllipseSpec, HoleHead, HoleSpec, OutlinePocketSpec, PlateSpec, PocketSpec, Prism, ProfileSpec, SlotSpec,
    SplineSide,
};

use super::holes::Footprint;
/// Looks for a plate in `mesh`: a prism over its top face, with holes, slots, cut-outs, pockets
/// and pads through or on it.
#[allow(clippy::too_many_lines)] // the outline fit, the edge treatments and the gates, one pass
pub(super) fn recognize_prism(mesh: &Mesh, allow_steps: bool) -> Result<Prism, Reason> {
    let bounds = mesh.bounds().ok_or(Reason::new("reason.mesh.empty"))?;
    let size = bounds.size();
    let scale = size[0].max(size[1]).max(size[2]);
    let tol = tolerance(scale);
    if size.iter().any(|s| *s <= tol) {
        return Err(Reason::new("reason.mesh.flat"));
    }
    let mesh_volume = mesh.volume();
    if mesh_volume <= 0.0 {
        return Err(Reason::new("reason.mesh.not_closed_or_inward"));
    }

    let faces = split_faces(mesh, bounds.min, bounds.max[2], tol)?;
    // A step down from the top face is an up-facing facet level between the faces that shares
    // an edge with the top; the outline is the top face's and the steps' regions together.
    // Steps are recognised along Z only for now; along X or Y they would take parts that are
    // better written as an intersection of extrusions (roadmap 5.3).
    let steps = if allow_steps { step_levels(&faces, size[2], tol)? } else { Vec::new() };
    let face_loops = face_outlines(&faces, &steps, size[2], tol)?;
    let OutlineShape { mut corners, mut radii, arcs: side_arcs, splines: side_splines, ellipse } = outline_shape(&face_loops.outline, tol)?;
    let rim = rim_fillet(&face_loops.outline, &corners, &radii, size, tol);
    // A top- or bottom-edge round or chamfer (roadmap 8.4) needs a rectangular plate; on any
    // other outline the area mismatch stays unexplained.
    let mut top_fillet = face_loops.top_fillet;
    let mut bottom_fillet = face_loops.bottom_fillet;
    if (top_fillet.is_some() || bottom_fillet.is_some())
        && (corners.len() != 4
            || side_arcs.iter().any(Option::is_some)
            || side_splines.iter().any(Option::is_some)
            || ellipse.is_some()
            || rim.is_some())
    {
        return Err(Reason::new(if top_fillet.is_some() {
            "reason.plate.top_edge_unsupported"
        } else {
            "reason.plate.bottom_edge_unsupported"
        }));
    }
    if top_fillet.is_some() || bottom_fillet.is_some() {
        // The carried-edge flags are in the box-edge order (edge `i` from box corner `i` to
        // `i + 1`), so rotate the corners to start at the box's lowest, leftmost corner.
        rotate_to_box_order(&mut corners, &mut radii);
        for (t, at_top) in [(&mut top_fillet, true), (&mut bottom_fillet, false)] {
            let Some(f) = t else { continue };
            let unsupported =
                || Reason::new(if at_top { "reason.plate.top_edge_unsupported" } else { "reason.plate.bottom_edge_unsupported" });
            let face_z = if at_top { size[2] } else { 0.0 };
            f.v = round_radius(f, &faces.between, &corners, &radii, face_z, at_top, tol);
            let all_four = f.edges.iter().all(|&e| e);
            // With only some edges carried the strips run flush into the corner planes: sharp
            // corners. With all four carried, either sharp corners too, or every corner rounded
            // with the same radius as the round, so the corner blend is a sphere octant.
            if (!all_four && radii.iter().any(|&r| r > tol))
                || (all_four && !(radii.iter().all(|&r| r <= tol) || radii.iter().all(|&r| (r - f.v).abs() <= tol)))
            {
                return Err(unsupported());
            }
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
            )?;
            // A chamfer's rounded corners are cones, not sphere octants; neither the surface checks
            // nor SolidCraft's chamfer of the straight edges are verified for them.
            if chamfer && radii.iter().any(|&r| r > tol) {
                return Err(unsupported());
            }
            f.chamfer = chamfer;
        }
    }
    // The corner radii in the box-corner order `[0,0]`, `[x,0]`, `[x,y]`, `[0,y]` (the outline
    // may start anywhere), for the edge strips' corner overlaps.
    let box_corners = [[0.0, 0.0], [size[0], 0.0], [size[0], size[1]], [0.0, size[1]]];
    let box_radii: Vec<f64> = if top_fillet.is_some() || bottom_fillet.is_some() {
        radii.clone()
    } else {
        box_corners
            .iter()
            .map(|q| {
                corners
                    .iter()
                    .position(|c| (c[0] - q[0]).abs() <= tol && (c[1] - q[1]).abs() <= tol)
                    .and_then(|i| radii.get(i).copied())
                    .unwrap_or(0.0)
            })
            .collect()
    };
    let mut cutouts = pair_cutouts(&faces, &face_loops, size[2], tol)?;
    add_steps(&mut cutouts, &steps, size[2], tol)?;
    check_prism(
        &faces,
        mesh_volume,
        size[2],
        &cutouts.stepped,
        &cutouts.blinds,
        rim.as_ref(),
        top_fillet.as_ref(),
        bottom_fillet.as_ref(),
        size,
        &box_radii,
    )?;
    check_walls(
        mesh,
        bounds.min,
        bounds.max[2],
        &faces,
        &corners,
        &radii,
        &side_arcs,
        &side_splines,
        ellipse,
        &cutouts,
        scale,
        tol,
        rim.as_ref(),
        top_fillet.as_ref(),
        bottom_fillet.as_ref(),
    )?;
    // A cut-out whose corners are all rounded is written as a sharp cut plus a fillet of its
    // vertical edges: every sharp corner must lie in the top face's material, or the sharp cut
    // would open a notch through the outline or another opening and the fillet's edges would
    // not exist. The loops are the face's as meshed; the outline is the one counter-clockwise
    // loop, the openings the clockwise ones (boundary_loops' order is by vertex, not winding).
    // A cut-out's own opening is not one of those: a concave cut-out's re-entrant sharp corner
    // lies inside its own rounded loop, and the sharp cut plus the fillet is still valid there.
    let openings: Vec<(usize, &[P2])> =
        face_loops.loops.iter().enumerate().map(|(i, l)| (i, l.as_slice())).filter(|(_, l)| signed_area(l) < 0.0).collect();
    for (c, &own) in cutouts.cutouts.iter().zip(&cutouts.cutout_src) {
        if c.has_rounds()
            && c.corners.iter().any(|&p| {
                !inside_polygon(p, &face_loops.outline, tol) || openings.iter().any(|(i, l)| *i != own && inside_polygon(p, l, tol))
            })
        {
            return Err(Reason::new("reason.cutout.corner_outside"));
        }
    }
    let offset = bounds.min.map(snap_mm);
    recognition(
        &corners,
        &radii,
        side_arcs,
        side_splines,
        ellipse,
        cutouts,
        size,
        offset,
        mesh_volume,
        rim.as_ref(),
        top_fillet,
        bottom_fillet,
    )
}

/// Whether the edge fillet `f` on the top (`at_top`) or bottom face is a 45° chamfer — every
/// carried edge's strip facets in one slanted plane — or a round, whose facets' corners lie at
/// distance `v` from the edge's quarter cylinder (roadmap 8.4). `Err` when neither holds.
/// `corners` and `corner_rs` are in the box-corner order, relative to the mesh's lowest corner;
/// `top_z` is absolute (for the face classification), `face_z` absolute too, the treated face's
/// height.
#[allow(clippy::too_many_arguments)] // the frame, the treated face, the band, one classification
pub(super) fn edge_fillet_kind(
    mesh: &Mesh,
    min: Vec3,
    top_z: f64,
    face_z: f64,
    at_top: bool,
    corners: &[P2],
    corner_rs: &[f64],
    f: &TopFillet,
    tol: f64,
) -> Result<bool, Reason> {
    let s = if at_top { 1.0 } else { -1.0 };
    let axis_z = face_z - s * f.v;
    let mut any_strip = false;
    let mut all_chamfer = true;
    let mut all_round = true;
    for i in 0..4 {
        if !f.edges[i] {
            continue;
        }
        let (_, _, _, len) = TopFillet::edge_frame(i, corners);
        if len <= tol {
            return Err(NOT_FLAT);
        }
        for t in &mesh.triangles {
            let info = facet_info(t, min[2], top_z, tol);
            if info.on_top + info.on_bottom == 3 || info.sliver {
                continue; // a face's own facet
            }
            if t.iter().any(|p| s * (face_z - p[2]) > f.v + tol) {
                continue; // the vertical wall beyond the strip
            }
            let plan = t.map(|p| [p[0] - min[0], p[1] - min[1]]);
            if !plan.iter().all(|&q| f.in_strip(q, i, corners, tol)) {
                continue; // not this edge's strip
            }
            // Near a sharp corner the neighbouring carried edge's footprint overlaps this one: a
            // facet beyond the mitre is that edge's surface, not this one's.
            let centroid = [(plan[0][0] + plan[1][0] + plan[2][0]) / 3.0, (plan[0][1] + plan[1][1] + plan[2][1]) / 3.0];
            if !f.owns(centroid, i, corners, tol) {
                continue;
            }
            // A facet of an uncarried edge's vertical end wall (its plan on that wall's line)
            // can lie inside this strip's footprint near the corner; it is no treatment surface.
            if (0..4).any(|j| !f.edges[j] && plan.iter().all(|&q| segment_distance(q, corners[j], corners[(j + 1) % 4]) <= tol)) {
                continue;
            }
            // A corner blend (both adjacent edges carried, corner rounded) is a sphere octant,
            // not part of this edge's strip: a facet wholly inside the corner's blend disk.
            if (0..2).any(|k| plan.iter().all(|&q| f.in_blend(q, (i + k) % 4, corners, corner_rs, tol))) {
                continue;
            }
            any_strip = true;
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let nl = length(n);
            if nl == 0.0 {
                continue;
            }
            let n = n.map(|c| c / nl);
            let (pn, _) = f.chamfer_plane(i, corners, face_z - min[2], at_top);
            if (n[0] - pn[0]).abs() > 1e-2 || (n[1] - pn[1]).abs() > 1e-2 || (n[2] - pn[2]).abs() > 1e-2 {
                all_chamfer = false; // not the 45° plane through the edge
            }
            // Every corner on the round's quarter cylinder (axis offset `v` inwards and away from
            // the face). A facet's own corners lie on the surface: only the points between them
            // bow inwards, so no sagitta slack here (a long facet's span along the edge would
            // excuse anything).
            for p in t {
                let (_, o) = TopFillet::plan_offsets([p[0] - min[0], p[1] - min[1]], i, corners);
                // `p` and `face_z` are absolute, so measure the depth against the absolute axis.
                let dz = p[2] - axis_z;
                let r2 = (o + f.v) * (o + f.v) + dz * dz;
                if (r2.sqrt() - f.v).abs() > tol {
                    all_round = false;
                }
            }
        }
    }
    // Where two carried edges meet at a rounded corner, the blend facets must lie on the corner's
    // sphere octant.
    for c in 0..4 {
        let Some(centre) = f.blend_centre(c, corners, corner_rs, tol) else { continue };
        let centre3 = [centre[0], centre[1], axis_z - min[2]];
        for t in &mesh.triangles {
            let info = facet_info(t, min[2], top_z, tol);
            if info.on_top + info.on_bottom == 3 || info.sliver {
                continue; // the flat face inside the blend disk is no blend surface
            }
            if t.iter().any(|p| s * (face_z - p[2]) > f.v + tol) {
                continue; // the vertical corner wall beyond the blend
            }
            let plan = t.map(|p| [p[0] - min[0], p[1] - min[1]]);
            if !plan.iter().all(|&q| f.in_blend(q, c, corners, corner_rs, tol)) {
                continue; // a straight strip's facet inside the disk, short of the corner quadrant
            }
            any_strip = true;
            // The facet's own corners on the sphere, without sagitta slack (see the strips).
            for p in t {
                let d = [p[0] - min[0] - centre3[0], p[1] - min[1] - centre3[1], p[2] - min[2] - centre3[2]];
                if ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - f.v).abs() > tol {
                    all_round = false;
                }
            }
        }
    }
    if !any_strip {
        return Err(NOT_FLAT);
    }
    if all_chamfer {
        return Ok(true);
    }
    if all_round {
        return Ok(false);
    }
    Err(NOT_FLAT)
}

/// A box rounded all over (mesh2cad's `edge_fillet_r`): its rim radius and size, for the checks
/// against its surface — every point of it lies at distance `r` from the inner box.
pub(super) struct Rim {
    /// The radius all twelve edges are rounded with.
    pub(super) r: f64,
    /// The box's size along X, Y and Z.
    pub(super) size: Vec3,
}

impl Rim {
    /// Whether `p` (relative to the box's lowest corner) lies on the rounded box's surface, at
    /// distance `r` from the inner box within `tol + slack` — the twelve quarter cylinders, the
    /// eight sphere octants and the four flat side faces all are at exactly that distance.
    pub(super) fn holds(&self, p: Vec3, tol: f64, slack: f64) -> bool {
        let mut d2 = 0.0;
        for i in 0..3 {
            let (lo, hi) = (self.r, self.size[i] - self.r);
            let d = if p[i] < lo {
                lo - p[i]
            } else if p[i] > hi {
                p[i] - hi
            } else {
                0.0
            };
            d2 += d * d;
        }
        (d2.sqrt() - self.r).abs() <= tol + slack
    }

    /// How far `p` (relative to the box's lowest corner) lies from the rounded box's surface:
    /// its distance from the inner box less the radius.
    pub(super) fn deviation(&self, p: Vec3) -> f64 {
        let mut d2 = 0.0;
        for i in 0..3 {
            let (lo, hi) = (self.r, self.size[i] - self.r);
            let d = if p[i] < lo {
                lo - p[i]
            } else if p[i] > hi {
                p[i] - hi
            } else {
                0.0
            };
            d2 += d * d;
        }
        (d2.sqrt() - self.r).abs()
    }

    /// The sagitta a chord of length `len` on the rounded surface bows inward by.
    pub(super) fn sagitta(&self, len: f64) -> f64 {
        let half = len / 2.0;
        if half < self.r { self.r - (self.r * self.r - half * half).sqrt() } else { self.r }
    }
}

/// The rim's rounding when the outline is the rectangle inset by one radius on every side: a box
/// rounded all over has its flat top and bottom faces inset by the radius, so the top face's
/// outline is that inner rectangle. Finely tessellated rims leak near-tangent facets into the cap
/// (their corners lie within the tolerance of its plane), which bulges the outline out by the
/// corner arcs' radius; the true inset is the bounding box's inset plus that radius. The rim
/// needs one radius on every corner (`radii` all equal): mixed corner radii are outline fillets,
/// not a rounded box.
pub(super) fn rim_fillet(outline: &[P2], corners: &[P2], radii: &[f64], size: Vec3, tol: f64) -> Option<Rim> {
    if corners.len() != 4 {
        return None;
    }
    let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in outline {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    // The four corners must be the bounding box's corners, axis-aligned.
    let at = |v: f64, lo: f64, hi: f64| (v - lo).abs() <= tol || (v - hi).abs() <= tol;
    if !corners.iter().all(|c| at(c[0], x0, x1) && at(c[1], y0, y1)) {
        return None;
    }
    let insets = [x0, y0, size[0] - x1, size[1] - y1];
    let inset = insets.iter().sum::<f64>() / 4.0;
    if insets.iter().any(|&d| (d - inset).abs() > tol) || inset <= tol {
        return None;
    }
    let corner_r = match radii.split_first() {
        None => 0.0,
        Some((&first, rest)) if rest.iter().all(|&r| (r - first).abs() <= tol) => first,
        Some(_) => return None,
    };
    let r = inset + corner_r;
    if 2.0 * r >= size[0].min(size[1]).min(size[2]) {
        return None;
    }
    Some(Rim { r, size })
}

/// Whether `a` and `b` are within `rel` of each other, relative to the larger one.
pub(super) fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs())
}

/// The two faces' boundary loops, and the top face's single outline among them.
pub(super) struct FaceLoops {
    /// The top face's single counter-clockwise outline, the steps' regions included — or, when
    /// the top and bottom faces differ by a top-edge round or chamfer, the bottom face's outline
    /// (the plate's full outline).
    pub(super) outline: Vec<P2>,
    /// The top face's boundary loops (the steps' holes included): the outline and the cut-outs'.
    pub(super) loops: Vec<Vec<P2>>,
    /// Each top loop's level, parallel to `loops`: the face's own loops lie at the top, a step's
    /// at the step's height (a hole's mouth there opens on the step's level, not the top face).
    pub(super) loop_z: Vec<f64>,
    /// The bottom face's boundary loops.
    pub(super) bottom_loops: Vec<Vec<P2>>,
    /// A round or 45° chamfer on some of the plate's four top edges, when the two faces' outlines
    /// differ by exactly that (roadmap 8.4).
    pub(super) top_fillet: Option<TopFillet>,
    /// The same on some of the four bottom edges, when the bottom face's outline is the top's
    /// inset by exactly that (roadmap 8.4). Never set together with `top_fillet`: the two faces'
    /// outlines would not contain one another, so neither fit applies.
    pub(super) bottom_fillet: Option<TopFillet>,
}

/// A round or 45° chamfer on some of a rectangular plate's four top edges (roadmap 8.4): `v` is
/// the radius (or the chamfer's leg), `edges[i]` whether the edge from box corner `i` to corner
/// `i + 1` (`[0,0]`, `[x,0]`, `[x,y]`, `[0,y]`) carries it, and `chamfer` whether it is a 45°
/// chamfer rather than a round. Carried edges never share a corner, and a corner beside a
/// carried edge has its vertical round of the same radius (or none; a chamfer only sharp
/// corners), so a round's corner blend is a sphere octant.
#[derive(Clone, Copy)]
pub(super) struct TopFillet {
    pub(super) v: f64,
    pub(super) edges: [bool; 4],
    pub(super) chamfer: bool,
}

impl TopFillet {
    /// The volume the carried edges' strips remove from the box of `size` (see
    /// [`crate::plate::top_edge_removed`]).
    pub(super) fn removed(&self, size: Vec3, corner_rs: &[f64]) -> f64 {
        crate::plate::top_edge_removed(self.v, self.chamfer, self.edges, [size[0], size[1]], corner_rs)
    }

    /// Corner `c`'s blend centre, when two carried edges meet there and the corner is rounded
    /// (radius above `tol`): the corner fillet's centre in the plan frame of `corners` (relative
    /// to the mesh's lowest corner, in the box-corner order). The blend's sphere octant is
    /// centred there, `v` below the top.
    pub(super) fn blend_centre(&self, c: usize, corners: &[P2], corner_rs: &[f64], tol: f64) -> Option<[f64; 2]> {
        if !(self.edges[c] && self.edges[(c + 3) % 4]) {
            return None;
        }
        let rc = *corner_rs.get(c)?;
        if rc <= tol {
            return None;
        }
        let (_, _, n0, _) = Self::edge_frame((c + 3) % 4, corners);
        let (_, _, n1, _) = Self::edge_frame(c, corners);
        Some([corners[c][0] - rc * (n0[0] + n1[0]), corners[c][1] - rc * (n0[1] + n1[1])])
    }

    /// Whether the plan point `q` lies in corner `c`'s blend region, within `pad`: the blend
    /// disk's exterior quadrant, beyond both edges' tangent lines through the corner fillet's
    /// centre. The rest of the disk is the two edges' straight strips (or the flat top face).
    pub(super) fn in_blend(&self, q: [f64; 2], c: usize, corners: &[P2], corner_rs: &[f64], pad: f64) -> bool {
        // `pad` widens the region only; whether the corner is rounded at all is not up to it.
        let Some(centre) = self.blend_centre(c, corners, corner_rs, 0.0) else {
            return false;
        };
        let (_, _, n0, _) = Self::edge_frame((c + 3) % 4, corners);
        let (_, _, n1, _) = Self::edge_frame(c, corners);
        let d = [q[0] - centre[0], q[1] - centre[1]];
        distance(q, centre) <= corner_rs[c] + pad && d[0] * n0[0] + d[1] * n0[1] >= -pad && d[0] * n1[0] + d[1] * n1[1] >= -pad
    }

    /// Edge `i`'s 45° chamfer plane: its unit normal (the outward horizontal side normal and
    /// 1/√2 towards the face) and an anchor on it, the edge's line `v` away from the face.
    /// `corners` are relative to the mesh's lowest corner, `face_z` in the same frame, `at_top`
    /// whether the band hangs off the top face (else the bottom face at `face_z`).
    pub(super) fn chamfer_plane(&self, i: usize, corners: &[P2], face_z: f64, at_top: bool) -> ([f64; 3], Vec3) {
        let (a, _, n_out, _) = Self::edge_frame(i, corners);
        let s = if at_top { 1.0 } else { -1.0 };
        let h = std::f64::consts::FRAC_1_SQRT_2;
        ([n_out[0] * h, n_out[1] * h, s * h], [a[0], a[1], face_z - s * self.v])
    }

    /// Edge `i`'s frame: its start corner, unit direction, outward normal (the outline runs
    /// counter-clockwise, so the interior lies to the left) and length. `corners` are in the
    /// box-corner order.
    fn edge_frame(i: usize, corners: &[P2]) -> (P2, [f64; 2], [f64; 2], f64) {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        let d = [d[0] / len, d[1] / len];
        (a, d, [d[1], -d[0]], len)
    }

    /// The plan point `q`'s offsets on edge `i`: `t` along the edge from its start, `o` outward
    /// from the edge's line (negative inwards, into the plate).
    fn plan_offsets(q: [f64; 2], i: usize, corners: &[P2]) -> (f64, f64) {
        let (a, d, n_out, _) = Self::edge_frame(i, corners);
        (
            [q[0] - a[0], q[1] - a[1]].iter().zip(d).map(|(x, y)| x * y).sum(),
            [q[0] - a[0], q[1] - a[1]].iter().zip(n_out).map(|(x, y)| x * y).sum(),
        )
    }

    /// Whether the plan point `q` lies in edge `i`'s strip footprint, within `pad`: the strip runs
    /// the edge's whole length (flush to the corner planes) and `v` inwards.
    fn in_strip(&self, q: [f64; 2], i: usize, corners: &[P2], pad: f64) -> bool {
        let (_, _, _, len) = Self::edge_frame(i, corners);
        let (t, o) = Self::plan_offsets(q, i, corners);
        t >= -pad && t <= len + pad && o >= -self.v - pad && o <= pad
    }

    /// Whether carried edge `i` owns the plan point `q`: `q` lies in its strip footprint and in no
    /// other carried edge's footprint closer to that edge's line. At a sharp corner two carried
    /// edges' footprints overlap; their surfaces meet on the corner's mitre, and the solid is the
    /// intersection, so the surface there is the one whose edge line is nearer (the larger
    /// outward offset `o`).
    fn owns(&self, q: [f64; 2], i: usize, corners: &[P2], pad: f64) -> bool {
        if !self.edges[i] || !self.in_strip(q, i, corners, pad) {
            return false;
        }
        let (_, oi) = Self::plan_offsets(q, i, corners);
        (0..4).all(|j| {
            j == i || !self.edges[j] || !self.in_strip(q, j, corners, pad) || {
                let (_, oj) = Self::plan_offsets(q, j, corners);
                oi >= oj - pad
            }
        })
    }

    /// Whether the 3D point `p` (relative to the mesh's lowest corner) lies on a carried edge's
    /// surface within `tol + slack`: on the quarter cylinder of radius `v` about the axis through
    /// the edge's inward offset (a round), on the 45° chamfer plane (a chamfer), or — where two
    /// carried edges meet at a corner rounded with the same radius — on the corner's sphere
    /// octant. `corners` and `corner_rs` are in the box-corner order; `face_z` is relative, the
    /// top face's height when `at_top`, else the bottom face's (0).
    #[allow(clippy::too_many_arguments)] // the point, the frame, the treated face, the band
    pub(super) fn holds(&self, p: Vec3, corners: &[P2], corner_rs: &[f64], face_z: f64, at_top: bool, tol: f64, slack: f64) -> bool {
        let s = if at_top { 1.0 } else { -1.0 };
        let axis_z = face_z - s * self.v;
        (0..4).any(|i| {
            if !self.edges[i] {
                return false;
            }
            let (_, _, _, len) = Self::edge_frame(i, corners);
            let (t, o) = Self::plan_offsets([p[0], p[1]], i, corners);
            if t < -tol - slack || t > len + tol + slack || o < -self.v - tol - slack || o > tol + slack {
                return false;
            }
            if self.chamfer {
                // The 45° plane from the edge's line `v` away from the face inwards to the
                // face's inset edge.
                let (n, q) = self.chamfer_plane(i, corners, face_z, at_top);
                (n[0] * (p[0] - q[0]) + n[1] * (p[1] - q[1]) + n[2] * (p[2] - q[2])).abs() <= tol + slack
            } else {
                // The quarter cylinder: its axis lies `v` inwards from the edge's line and `v`
                // away from the face, so a surface point's offset from the axis — `o + v`
                // outward, `dz` along the axis — has length `v`. The band lies on the face's side
                // of the axis only (`s * dz` in [0, v]): the cylinder's other half is where the
                // plate's wall is, not the treatment's surface.
                let dz = s * (p[2] - axis_z);
                if dz < -tol - slack || dz > self.v + tol + slack {
                    return false;
                }
                let r2 = (o + self.v) * (o + self.v) + dz * dz;
                (r2.sqrt() - self.v).abs() <= tol + slack
            }
        }) || !self.chamfer
            && (0..4).any(|c| {
                // A corner where two carried edges meet, rounded with radius ≈ v: a round's blend is the
                // sphere octant of radius `v` about the corner fillet's centre `v` away from the face.
                let Some(centre) = self.blend_centre(c, corners, corner_rs, tol) else {
                    return false;
                };
                let centre = [centre[0], centre[1], axis_z];
                let d = [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
                let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                (dist - self.v).abs() <= tol + slack && s * (p[2] - axis_z) >= -tol - slack
            })
    }
}

/// How many distinct levels a step down may have; more means a slanted or curved surface, no
/// stepful plate.
const MAX_STEP_LEVELS: usize = 8;

/// The up-facing facet levels strictly between the bottom and the top face whose region shares
/// an edge with the top's on which a vertical wall stands — a step down from the top face (a
/// pocket's floor shares no edge with the top, and a slanted surface's facets are caps whose
/// edges no wall stands on). Each level's height and its triangles seen from above.
#[allow(clippy::type_complexity)] // a level's height and its triangles
fn step_levels(faces: &Faces, height: f64, tol: f64) -> Result<Vec<(f64, Vec<[P2; 3]>)>, Reason> {
    let mut levels: Vec<(f64, Vec<[P2; 3]>)> = Vec::new();
    for cap in &faces.caps {
        let n = cross(sub(cap[1], cap[0]), sub(cap[2], cap[0]));
        let len = length(n);
        if len == 0.0 || n[2] / len <= CAP_NORMAL_MIN {
            continue; // down-facing (a pocket's or counterbore's floor) or a sliver
        }
        let z = (cap[0][2] + cap[1][2] + cap[2][2]) / 3.0;
        if z <= tol || z >= height - tol {
            continue; // facets leaked into the caps near the faces (a rounded rim)
        }
        let flat = cap.map(|p| [p[0], p[1]]);
        if let Some((_, ts)) = levels.iter_mut().find(|(lz, _)| (*lz - z).abs() <= tol) {
            ts.push(flat);
        } else {
            if levels.len() >= MAX_STEP_LEVELS {
                return Ok(Vec::new());
            }
            levels.push((z, vec![flat]));
        }
    }
    if levels.is_empty() {
        return Ok(levels);
    }
    // Every wall facet's edge off the top face is a chord; a vertical wall stands on it.
    let bits = |p: P2| (p[0].to_bits(), p[1].to_bits());
    let mut wall_bases: std::collections::HashSet<(u64, u64, u64, u64)> = std::collections::HashSet::new();
    for (a, b, _, _) in &faces.chords {
        let (ka, kb) = (bits(*a), bits(*b));
        wall_bases.insert((ka.0, ka.1, kb.0, kb.1));
        wall_bases.insert((kb.0, kb.1, ka.0, ka.1));
    }
    let edges_of = |ring: &[P2]| (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).collect::<Vec<_>>();
    let same_edge = |(a, b): (P2, P2), (c, d): (P2, P2)| {
        (distance(a, c) <= tol && distance(b, d) <= tol) || (distance(a, d) <= tol && distance(b, c) <= tol)
    };
    // A level is a step when its outer loop shares an edge with the top face's boundary (or with
    // a step already found, for a second level down) and a wall stands on that edge.
    let top_outer =
        boundary_loops(&faces.top, tol)?.into_iter().find(|l| signed_area(l) > 0.0).ok_or(Reason::new("reason.face.no_top_outline"))?;
    let mut union_edges = edges_of(&top_outer);
    let mut steps = Vec::new();
    let mut remaining = levels;
    loop {
        let mut attached = false;
        remaining.retain(|(z, ts)| {
            let Some(outer) = boundary_loops(ts, tol).ok().and_then(|ls| ls.into_iter().find(|l| signed_area(l) > 0.0)) else {
                return true;
            };
            let shared = edges_of(&outer).into_iter().filter(|e| union_edges.iter().any(|u| same_edge(*e, *u))).collect::<Vec<_>>();
            let on_wall = shared.iter().any(|&(a, b)| {
                let (ka, kb) = (bits(a), bits(b));
                wall_bases.contains(&(ka.0, ka.1, kb.0, kb.1))
            });
            if on_wall {
                union_edges.extend(edges_of(&outer));
                steps.push((*z, ts.clone()));
                attached = true;
                false
            } else {
                true
            }
        });
        if !attached {
            break;
        }
    }
    Ok(steps)
}

/// The faces' boundary loops and the top face's single outline among them (the steps' regions
/// included in the top), checked against the bottom face's outline.
pub(super) fn face_outlines(faces: &Faces, steps: &[(f64, Vec<[P2; 3]>)], height: f64, tol: f64) -> Result<FaceLoops, Reason> {
    let mut top = faces.top.clone();
    for (_, ts) in steps {
        top.extend(ts.iter().copied());
    }
    let loops = boundary_loops(&top, tol)?;
    // Each loop's level: a loop inside a step's region lies at the step's height. A level may
    // hold several disconnected regions (two lowered ends of a raised middle,
    // say): keep every region's outer loop, or a hole on the second region would get the
    // plate's top height instead of its level.
    let step_rings: Vec<(f64, Footprint)> = steps
        .iter()
        .filter_map(|(z, ts)| boundary_loops(ts, tol).ok().map(|ls| (*z, ls)))
        .flat_map(|(z, ls)| {
            ls.into_iter().filter(|l| signed_area(l) > 0.0).map(move |ring| (z, Footprint::Polygon { ring })).collect::<Vec<_>>()
        })
        .collect();
    let loop_z = loops.iter().map(|l| step_rings.iter().find(|(_, f)| f.contains(l[0], tol)).map_or(height, |(z, _)| *z)).collect();
    let bottom_loops = boundary_loops(&faces.bottom, tol)?;
    let mut outlines = loops.iter().filter(|l| signed_area(l) > 0.0);
    let outline = outlines.next().ok_or(Reason::new("reason.face.no_top_outline"))?.clone();
    if outlines.next().is_some() {
        return Err(Reason::new("reason.face.several_outlines"));
    }
    let bottom_outline = bottom_loops.iter().find(|l| signed_area(l) > 0.0).ok_or(Reason::new("reason.face.no_bottom_outline"))?;
    // An exporter may mesh the top and bottom faces apart, with their own corners on round
    // edges: their outlines must match to 0.01%. A draft changes that by far more. A round or
    // chamfer on some of the plate's top edges (roadmap 8.4) insets the top outline on exactly
    // those sides, though: fit it, and take the bottom's outline as the plate's. The same on the
    // bottom edges insets the bottom outline instead: fit that way round, and keep the top's.
    let mut outline = outline;
    let mut top_fillet = None;
    let mut bottom_fillet = None;
    if close(signed_area(&outline), signed_area(bottom_outline), AREA_MATCH_REL) {
        // the faces match
    } else if let Some((v, edges)) = top_fillet_fit(&outline, bottom_outline, tol)? {
        outline.clone_from(bottom_outline);
        top_fillet = Some(TopFillet { v, edges, chamfer: false });
    } else if let Some((v, edges)) = top_fillet_fit(bottom_outline, &outline, tol)? {
        bottom_fillet = Some(TopFillet { v, edges, chamfer: false });
    } else {
        return Err(NOT_CLOSED);
    }
    Ok(FaceLoops { outline, loops, loop_z, bottom_loops, top_fillet, bottom_fillet })
}

/// Rotates `corners` — and `radii` with them, when non-empty — to start at the box's lowest,
/// leftmost corner, so the top-edge strips' carried-edge flags line up with the box-edge order
/// (edge `i` from box corner `i` to `i + 1`).
fn rotate_to_box_order(corners: &mut [P2], radii: &mut [f64]) {
    let first = (0..corners.len())
        .min_by(|&a, &b| corners[a][1].total_cmp(&corners[b][1]).then(corners[a][0].total_cmp(&corners[b][0])))
        .unwrap_or(0);
    corners.rotate_left(first);
    if !radii.is_empty() {
        radii.rotate_left(first);
    }
}

/// Fits a top-edge round or chamfer from the two outlines (roadmap 8.4). First their bounding
/// boxes: the top's must lie inside the bottom's, inset by one shared `v > 0` on the carried
/// sides — else the areas would have matched. Then the top outline itself, which must be the
/// bottom's eroded rectangle: every point on one of the four inset lines (extra collinear
/// points allowed) and each eroded corner present — a notch or arc side that happens to inset
/// whole sides fits the boxes but fails here. Returns the shared inset and the carried sides,
/// in the box-edge order (edge `i` from corner `i` to `i + 1`: bottom, right, top, left).
/// Carried sides never share a corner. A bounding-box fit whose outline is no eroded rectangle
/// is a top-edge treatment of an unsupported shape: `reason.plate.top_edge_unsupported`.
pub(super) fn top_fillet_fit(top: &[P2], bottom: &[P2], tol: f64) -> Result<Option<(f64, [bool; 4])>, Reason> {
    let bbox = |l: &[P2]| {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in l {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        (x0, y0, x1, y1)
    };
    let (bx0, by0, bx1, by1) = bbox(bottom);
    let (tx0, ty0, tx1, ty1) = bbox(top);
    if tx0 < bx0 - tol || ty0 < by0 - tol || tx1 > bx1 + tol || ty1 > by1 + tol {
        return Ok(None);
    }
    let insets = [ty0 - by0, bx1 - tx1, by1 - ty1, tx0 - bx0];
    if insets.iter().any(|&d| d < -tol) {
        return Ok(None);
    }
    let mut v: Option<f64> = None;
    for &d in &insets {
        if d > tol {
            match v {
                None => v = Some(d),
                Some(w) if (d - w).abs() <= tol => {}
                _ => return Ok(None),
            }
        }
    }
    let Some(v) = v else { return Ok(None) };
    if v >= (bx1 - bx0).min(by1 - by0) / 2.0 {
        return Ok(None);
    }
    let mut edges = [false; 4];
    for (i, &d) in insets.iter().enumerate() {
        edges[i] = d > tol;
    }
    // Fewer than four carried sides must not share a corner (a corner blend of two partial
    // strips is not the plain sphere octant the full rim's level sets give); all four are the
    // rounded top rim and always fit.
    if !edges.iter().all(|&e| e) && edges.iter().enumerate().any(|(i, &e)| e && edges[(i + 1) % 4]) {
        return Ok(None);
    }
    // The eroded rectangle's side lines: a carried side's line moved `v` inwards, an uncarried
    // side's left at the bottom's own.
    let lx = [bx0 + if edges[3] { v } else { 0.0 }, bx1 - if edges[1] { v } else { 0.0 }];
    let ly = [by0 + if edges[0] { v } else { 0.0 }, by1 - if edges[2] { v } else { 0.0 }];
    // Within the near-tangent leak (see [`round_radius`]): a finely sampled round's last ring
    // joins the top face a little outside the true inset, and with rounded vertical corners
    // that ring's corners are tiny arcs, not the eroded rectangle's sharp corners.
    let pad = (2.0 * v * tol).sqrt() + tol;
    let on_side = |p: &P2| lx.iter().any(|&x| (p[0] - x).abs() <= pad) || ly.iter().any(|&y| (p[1] - y).abs() <= pad);
    let corner_present = |x: f64, y: f64| top.iter().any(|p| (p[0] - x).abs() <= pad && (p[1] - y).abs() <= pad);
    if !top.iter().all(on_side) || lx.iter().any(|&x| ly.iter().any(|&y| !corner_present(x, y))) {
        return Err(Reason::new("reason.plate.top_edge_unsupported"));
    }
    Ok(Some((v, edges)))
}

/// The edge treatment's true size (roadmap 8.4), on the top (`at_top`) or bottom face. `f.v` is
/// the face outline's inset, but a finely sampled round's near-tangent facets lie within `tol` of
/// the face and join it, so the inset falls short of the radius by up to `√(2·r·tol)`. A vertex
/// `a` in from the outline and `d` away from the face lies on the edge's round of radius `r`
/// where `(r − a)² + (r − d)² = r²`, so `r = a + d + √(2ad)`; in a corner blend (the corner
/// rounded with radius `r` too) at plan distance `ρ` from the corner fillet's centre, on the
/// sphere where `ρ² + (r − d)² = r²`, so `r = (ρ² + d²) / 2d`. The vertex farthest from both
/// ends of the arc (largest `min(a, d)`) gives it best. A vertex on a 45° chamfer has `a + d = v`,
/// and the inset stays. `between` is relative to the mesh's lowest corner, `corners` and
/// `corner_rs` in the box-corner order, `face_z` relative.
pub(super) fn round_radius(f: &TopFillet, between: &[Vec3], corners: &[P2], corner_rs: &[f64], face_z: f64, at_top: bool, tol: f64) -> f64 {
    let s = if at_top { 1.0 } else { -1.0 };
    let v = f.v;
    let leak = |r: f64| (2.0 * r * tol).sqrt() + tol;
    let reach = v + leak(v);
    // (min(a, d), a, d, the blend's ρ when in a corner blend)
    let mut best: Option<(f64, f64, f64, Option<f64>)> = None;
    for p in between {
        let q = [p[0], p[1]];
        let d = s * (face_z - p[2]);
        // An uncarried edge's vertical end wall can be refined inside a carried strip's
        // footprint; its vertices are no round's (as in `top_fillet_kind`).
        if (0..4).any(|j| !f.edges[j] && segment_distance(q, corners[j], corners[(j + 1) % 4]) <= tol) {
            continue;
        }
        // Which surface the vertex is on: the corner blend only inside its quadrant, else the
        // owning edge's strip, both within `tol` (as the classification decides it); `reach`
        // only bounds the samples below.
        let sample = if let Some(c) = (0..4).find(|&c| f.in_blend(q, c, corners, corner_rs, tol)) {
            let rho = f.blend_centre(c, corners, corner_rs, tol).map_or(0.0, |centre| distance(q, centre));
            Some((corner_rs[c] - rho, Some(rho)))
        } else {
            (0..4).find(|&i| f.owns(q, i, corners, tol)).map(|i| (-TopFillet::plan_offsets(q, i, corners).1, None))
        };
        let Some((a, rho)) = sample else { continue };
        if a <= 4.0 * tol || d <= 4.0 * tol || a > reach || d > reach {
            continue;
        }
        if best.is_none_or(|(m, ..)| a.min(d) > m) {
            best = Some((a.min(d), a, d, rho));
        }
    }
    let Some((_, a, d, rho)) = best else { return v };
    if (a + d - v).abs() <= tol {
        return v; // on the 45° chamfer plane through the inset
    }
    let r = match rho {
        Some(rho) => (rho * rho + d * d) / (2.0 * d),
        None => a + d + (2.0 * a * d).sqrt(),
    };
    // Only the shortfall the leaked top facets explain; anything else is no round, and the
    // classification refuses it against the inset.
    if r >= v - tol && r <= v + leak(r) { r } else { v }
}

/// The holes, slots, cut-outs and pockets a plate has, from the two faces' boundary loops.
pub(super) struct PlateCutouts {
    /// The through holes' circles, as fitted: the owning hole's index in the sorted `holes`
    /// (the design numbers them `hole_<n>`), the centre and the radius.
    pub(super) circles: Vec<(usize, P2, f64)>,
    /// The loops the walls stand on, as meshed: the outline and the cut-outs'.
    pub(super) wall_loops: Vec<Vec<P2>>,
    /// The slots' two end arcs (the slot's index in the sorted `slots`, centre, radius, corner,
    /// reach), bounded round walls the wall check uses too.
    pub(super) slot_arcs: Vec<(usize, P2, f64, P2, f64)>,
    /// Every hole, sorted from left to right.
    pub(super) holes: Vec<HoleSpec>,
    /// The straight slots, in mesh2cad's order.
    pub(super) slots: Vec<SlotSpec>,
    /// The cut-outs, each counter-clockwise from its lowest corner, the leftmost of those,
    /// sorted by that corner; their corners and arcs as fitted (the output parameters snap, in
    /// `recognition`).
    pub(super) cutouts: Vec<CutoutSpec>,
    /// Each cut-out's own loop's index in the top face's `loops`, in the `cutouts`' order.
    pub(super) cutout_src: Vec<usize>,
    /// The rectangular pockets, sorted from left to right.
    pub(super) pockets: Vec<PocketSpec>,
    /// The pockets of any other outline of straight sides, sorted by their first corner.
    pub(super) outline_pockets: Vec<OutlinePocketSpec>,
    /// The stepped holes (a counterbore or a countersink).
    pub(super) stepped: Vec<Stepped>,
    /// The blind holes and the pockets' mouths.
    pub(super) blinds: Vec<BlindHole>,
}

/// Fits the cut-outs of the two faces' boundary loops into the plate's, pairing each with the
/// same cut-out on the other face. A cut-out that is not round may be a straight slot or a
/// polygon of straight sides; either must go straight through, unless it is a pocket's mouth.
pub(super) fn pair_cutouts(faces: &Faces, face_loops: &FaceLoops, height: f64, tol: f64) -> Result<PlateCutouts, Reason> {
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
pub(super) fn fit_loops(loops: &[Vec<P2>], tol: f64) -> Result<Cutouts, Reason> {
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
pub(super) fn pair_polygons(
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

pub(super) fn snap_hole_diameters(holes: &mut [HoleSpec], height: f64, tol: f64) {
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
pub(super) fn snap_cross_clearance(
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
pub(super) fn snap_slot_sizes(slots: &mut [SlotSpec], x: f64, y: f64) {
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
pub(super) fn snap_blind_depths(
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
pub(super) fn snap_pocket_sizes(pockets: &mut [PocketSpec], x: f64, y: f64) {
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
fn add_steps(cutouts: &mut PlateCutouts, steps: &[(f64, Vec<[P2; 3]>)], height: f64, tol: f64) -> Result<(), Reason> {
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
pub(super) fn pair_slots(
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
pub(super) fn pair_through_holes<'a>(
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
pub(super) fn blind_mouth(centre: P2, r: f64, ring: &[P2], face_z: f64, inward: f64) -> BlindHole {
    BlindHole { foot: Footprint::Round { centre, r }, ring: ring.to_vec(), face_z, inward, depth: 0.0 }
}

/// The floors of the blind holes' and the pockets' mouths: the nearest facets facing up or down
/// within each footprint (beyond them may lie the floor of a pocket facing it from the other
/// face). That they are flat and all at one depth is checked with the other facets below.
pub(super) fn floor_mouths(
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
    let ([head_r, round_d], f) = if let Some(fit) = super::geometry::fit_torus(&profile, tol) {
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
    if step > super::MAX_HOLE_STEP + 1e-9 {
        return None;
    }
    let round_the_axis =
        (super::geometry::sagitta(&s.mouth, s.head_r) / s.head_r).max(super::geometry::sagitta(&s.bore, s.bore_r) / s.bore_r);
    let slack = f * (1.0 - (step / 2.0).cos()) + head_r * round_the_axis;
    // A round is tangent to the bore's wall (its centre one radius out from the bore) and to the
    // face (one radius deep, within the round's own facets); a cone's profile fits a circle with
    // its centre elsewhere.
    let bore_sag = super::geometry::sagitta(&s.bore, s.bore_r);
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
pub(super) fn stepped_hole(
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

/// Without stepped holes the mesh must be a prism over its top face: the two faces match, and
/// walls meshed in bands bulge only a little between the top face's corners (0.1%). A step
/// changes either by far more. A box rounded all over (`rim`) is smaller than its top face times
/// the height; its volume is checked against the rounded box in [`recognition`].
#[allow(clippy::too_many_arguments)] // the faces, the gates' data and the frame
pub(super) fn check_prism(
    faces: &Faces,
    mesh_volume: f64,
    height: f64,
    stepped: &[Stepped],
    blinds: &[BlindHole],
    rim: Option<&Rim>,
    top_fillet: Option<&TopFillet>,
    bottom_fillet: Option<&TopFillet>,
    size: Vec3,
    corner_rs: &[f64],
) -> Result<(), Reason> {
    if stepped.is_empty() && blinds.is_empty() {
        let area = |t: &[[P2; 3]]| t.iter().map(|[a, b, c]| signed_area(&[*a, *b, *c])).sum::<f64>();
        let top_area = area(&faces.top);
        if top_fillet.is_some() || bottom_fillet.is_some() {
            // The edge strips remove from the full face's prism (the bottom face's when the top
            // edges are treated, the top face's when the bottom edges are). Their tessellation
            // always cuts material away (chords of a convex round), by a share that grows with
            // r² × perimeter, so this gate is the final 1% rebuild gate; shape exactness is
            // `check_walls`'s, which checks every strip facet against the cylinder within its
            // sagitta.
            let full_area = if top_fillet.is_some() { area(&faces.bottom) } else { top_area };
            let mut expected = full_area * height;
            for f in [top_fillet, bottom_fillet].into_iter().flatten() {
                expected -= f.removed(size, corner_rs);
            }
            if !crate::check::volume_matches(expected, mesh_volume) {
                return Err(NOT_CLOSED);
            }
        } else if !close(top_area, area(&faces.bottom), AREA_MATCH_REL)
            || (rim.is_none() && !close(top_area * height, mesh_volume, VOLUME_MATCH_REL))
        {
            return Err(NOT_CLOSED);
        }
    }
    Ok(())
}

/// The wall index over the outline's sides and the cut-outs' walls, as `check_walls` checks
/// them: on a rounded rim the top outline is the inner rectangle, which lies inside the rounded
/// box, so its segments must not count as walls — only the cut-outs' walls stay.
#[allow(clippy::too_many_arguments)] // the outline, its ellipse, the cut-outs, the frame, one check
fn walls_of(
    corners: &[P2],
    radii: &[f64],
    arc_sides: &[Option<ArcSide>],
    spline_sides: &[Option<SplineSide>],
    ellipse: Option<EllipseSpec>,
    cutouts: &PlateCutouts,
    scale: f64,
    tol: f64,
    rim: Option<&Rim>,
) -> Walls {
    let (wall_corners, wall_radii, wall_loops): (&[P2], &[f64], &[Vec<P2>]) =
        if rim.is_some() { (&[], &[], &cutouts.wall_loops[1..]) } else { (corners, radii, &cutouts.wall_loops[..]) };
    Walls::new(
        wall_corners,
        wall_radii,
        &cutouts.circles,
        &cutouts.slot_arcs,
        arc_sides,
        spline_sides,
        ellipse,
        wall_loops,
        &cutouts.cutouts,
        &slot_sides_of(cutouts),
        &[],
        0,
        scale,
        tol,
    )
}

/// Each slot's two straight sides as segments — the slot's index in the sorted `slots` (the
/// design's `slot_<n>`) and one side's start and end — so their walls can be indexed like the
/// cut-outs'.
fn slot_sides_of(cutouts: &PlateCutouts) -> Vec<(usize, P2, P2)> {
    let mut out = Vec::new();
    for (i, s) in cutouts.slots.iter().enumerate() {
        let (sin, cos) = s.angle.to_radians().sin_cos();
        let (u, v) = ([cos, sin], [-sin, cos]);
        let (half, r) = (s.len / 2.0, s.w / 2.0);
        let at = |sgn: f64, off: f64| [s.x + sgn * half * u[0] + off * v[0], s.y + sgn * half * u[1] + off * v[1]];
        out.push((i, at(1.0, -r), at(-1.0, -r)));
        out.push((i, at(1.0, r), at(-1.0, r)));
    }
    out
}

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
        let mut walls = Walls::new(outline, &[], circles, &[], &[], &[], None, &[], cutouts, &[], cuts, cutout_base, scale, tol);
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

type SplitBoreChords = std::collections::HashMap<[u64; 2], Vec<(P2, P2)>>;

fn point_key(point: P2) -> [u64; 2] {
    point.map(f64::to_bits)
}

/// Recover bore chords split by a new wall vertex. Both sub-edges must exist in the
/// triangulation, line up, and join two points on the same bore. A dent off the chord
/// or a chord across the whole opening will still fail the wall checks.
fn split_bore_chords(faces: &Faces, walls: &Walls, tol: f64) -> SplitBoreChords {
    let mut neighbors: std::collections::HashMap<_, Vec<P2>> = std::collections::HashMap::new();
    for &(a, b, ..) in &faces.chords {
        for (point, end) in [(a, b), (b, a)] {
            if walls.bore_facet(&[end]) {
                neighbors.entry(point_key(point)).or_default().push(end);
            }
        }
    }
    neighbors
        .into_iter()
        .filter_map(|(key, mut ends)| {
            ends.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            ends.dedup();
            let point = key.map(f64::from_bits);
            let mut chords = Vec::new();
            for (i, &a) in ends.iter().enumerate() {
                for &b in &ends[i + 1..] {
                    if segment_distance(point, a, b) <= tol && walls.bore_facet(&[a, b]) {
                        chords.push((a, b));
                    }
                }
            }
            (!chords.is_empty()).then_some((key, chords))
        })
        .collect()
}

/// A new facet edge can connect points on two split edges. Its supporting endpoints
/// must lie on the same bore and fit inside one allowed facet span.
fn follows_split_bore(a: P2, b: P2, split_chords: &SplitBoreChords, walls: &Walls) -> bool {
    let a_point = [(a, a)];
    let b_point = [(b, b)];
    let a_chords = split_chords.get(&point_key(a));
    let b_chords = split_chords.get(&point_key(b));
    if a_chords.is_none() && b_chords.is_none() {
        return false;
    }
    let a_support = a_chords.map_or(a_point.as_slice(), Vec::as_slice);
    let b_support = b_chords.map_or(b_point.as_slice(), Vec::as_slice);
    a_support
        .iter()
        .any(|&(start, end)| b_support.iter().any(|&(other_start, other_end)| walls.bore_facet(&[start, end, other_start, other_end])))
}

/// The facets and corners between the faces must belong to the walls or to a stepped or blind
/// hole: anywhere else they are a step, a pocket, a boss, or a wall that leans (a sheared prism
/// has the same areas and volume as a straight one).
#[allow(clippy::too_many_arguments)] // the outline, its arc sides and cut-outs, one check
#[allow(clippy::too_many_lines)] // the cap, between-point, chord and topology gates in one pass
pub(super) fn check_walls(
    mesh: &Mesh,
    min: Vec3,
    top_z: f64,
    faces: &Faces,
    corners: &[P2],
    radii: &[f64],
    arc_sides: &[Option<ArcSide>],
    spline_sides: &[Option<SplineSide>],
    ellipse: Option<EllipseSpec>,
    cutouts: &PlateCutouts,
    scale: f64,
    tol: f64,
    rim: Option<&Rim>,
    top_fillet: Option<&TopFillet>,
    bottom_fillet: Option<&TopFillet>,
) -> Result<(), Reason> {
    let on_rim = |p: Vec3, slack: f64| rim.is_some_and(|rim| rim.holds(p, tol, slack));
    // A top- or bottom-edge round or chamfer's surface (roadmap 8.4), in the mesh-relative frame.
    let top_rel = top_z - min[2];
    let on_edge_fillet_f = |f: &TopFillet, at_top: bool, p: Vec3, slack: f64| {
        f.holds(p, corners, radii, if at_top { top_rel } else { 0.0 }, at_top, tol, slack)
    };
    let on_top_fillet = |p: Vec3, slack: f64| top_fillet.is_some_and(|f| on_edge_fillet_f(f, true, p, slack));
    let on_bottom_fillet = |p: Vec3, slack: f64| bottom_fillet.is_some_and(|f| on_edge_fillet_f(f, false, p, slack));
    let on_edge_fillet = |p: Vec3, slack: f64| on_top_fillet(p, slack) || on_bottom_fillet(p, slack);
    // The sagitta a facet's own longest edge bows the rounded surface inward by.
    let sagitta_of = |cap: &[Vec3; 3]| {
        let edge = |a: Vec3, b: Vec3| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let l = edge(cap[0], cap[1]).max(edge(cap[1], cap[2])).max(edge(cap[2], cap[0]));
        rim.map(|rim| rim.sagitta(l))
    };
    // A facet facing up or down between the faces must belong to a counterbore's floor, a
    // countersink's cone or the rounded rim; anywhere else it is a floor or a ledge (of a blind
    // hole, a step or a pocket), even when its corners lie on a hole's circle.
    let cap_on_rim = |cap: &[Vec3; 3]| {
        cap.iter().all(|p| on_rim(*p, 0.0))
            && sagitta_of(cap).is_some_and(|s| {
                let middle = [
                    (cap[0][0] + cap[1][0] + cap[2][0]) / 3.0,
                    (cap[0][1] + cap[1][1] + cap[2][1]) / 3.0,
                    (cap[0][2] + cap[1][2] + cap[2][2]) / 3.0,
                ];
                on_rim(middle, CHORD_FACET_SPAN * s)
            })
    };
    // A cap between the faces on a carried edge is the round's near-tangent facets (or the
    // chamfer's plane): its corners lie on the surface.
    let cap_on_edge_fillet = |cap: &[Vec3; 3]| cap.iter().all(|p| on_edge_fillet(*p, 0.0));
    if !faces.caps.iter().all(|cap| {
        cutouts.stepped.iter().any(|s| s.holds_cap(cap, tol))
            || cutouts.blinds.iter().any(|b| b.holds_cap(cap, tol))
            || cap_on_rim(cap)
            || cap_on_edge_fillet(cap)
    }) {
        return Err(NOT_FLAT);
    }
    let walls = walls_of(corners, radii, arc_sides, spline_sides, ellipse, cutouts, scale, tol, rim);
    let in_step = |p: Vec3| cutouts.stepped.iter().any(|s| s.holds(p, tol)) || cutouts.blinds.iter().any(|b| b.holds(p, tol));
    let split_chords = std::cell::OnceCell::new();
    let split_chords = || {
        split_chords.get_or_init(|| if cutouts.circles.is_empty() { SplitBoreChords::new() } else { split_bore_chords(faces, &walls, tol) })
    };
    let on_split_chord = |p: P2| split_chords().contains_key(&point_key(p));
    if faces.between.iter().any(|p| {
        let xy = [p[0], p[1]];
        !walls.holds(xy) && !in_step(*p) && !on_rim(*p, 0.0) && !on_edge_fillet(*p, 0.0) && !on_split_chord(xy)
    }) {
        return Err(NOT_FLAT);
    }
    // A wall facet's edge in a stepped hole's mouth must follow the hole's surface too: its
    // middle within the sagitta of a chord two facets long, or the facet cuts across the bore.
    // (Pockets facing each other share a footprint: the edge must follow one of them.) On the
    // rounded rim the middle may bow inward by its chord's sagitta, as on any round wall.
    let follows = |&(a, b, mid_z, len): &(P2, P2, f64, f64)| {
        let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), mid_z];
        let mut steps = cutouts.stepped.iter().filter(|s| s.reaches(a, tol) && s.reaches(b, tol)).peekable();
        let mut blind = cutouts.blinds.iter().filter(|h| h.reaches(a, tol) && h.reaches(b, tol)).peekable();
        if steps.peek().is_some() {
            steps.any(|s| s.holds(middle, tol + CHORD_FACET_SPAN * s.sagitta()))
        } else if blind.peek().is_some() {
            // A step's ring shares edges with the plate's outline, so an outline wall's chord
            // can reach the step's corners too: it still follows the outline wall.
            blind.any(|h| h.holds(middle, tol + CHORD_FACET_SPAN * h.sagitta())) || walls.holds_chord(a, b)
        } else {
            walls.holds_chord(a, b)
                || rim.is_some_and(|rim| on_rim(middle, CHORD_FACET_SPAN * rim.sagitta(len)))
                || [(top_fillet, true), (bottom_fillet, false)].into_iter().any(|(f, at_top)| {
                    // A chord of the fillet's surface: its ends in the carried edge's strip, its
                    // middle bowed inward by at most the chord's sagitta on the round's circle.
                    let Some(f) = f else { return false };
                    (0..4).any(|i| {
                        if !f.edges[i] {
                            return false;
                        }
                        if !f.in_strip(a, i, corners, tol) || !f.in_strip(b, i, corners, tol) {
                            return false;
                        }
                        let half2 = distance(a, b).powi(2) / 4.0;
                        let inner = f.v * f.v - half2;
                        let sag = if inner > 0.0 { f.v - inner.sqrt() } else { f.v };
                        on_edge_fillet_f(f, at_top, middle, tol + CHORD_FACET_SPAN * (sag + len * len / (8.0 * f.v)))
                    })
                })
        }
    };
    let on_blind_wall = |p: &P2| cutouts.blinds.iter().any(|b| b.foot.on_wall(*p, &b.ring, tol));
    // A wall's bottom corner on a rounded rim lies on the bottom cap, which is part of the
    // rounded surface (at z = 0 every point of the inner rectangle is at distance `r`).
    // A bottom-edge treatment's inset bottom face may have corner points on the band's sphere
    // octant (a rounded corner eroded by its own radius collapses to the blend's centre foot).
    if faces.rim.iter().any(|p| {
        !walls.holds(*p)
            && !on_rim([p[0], p[1], 0.0], 0.0)
            && !in_step([p[0], p[1], 0.0])
            && !on_blind_wall(p)
            && !on_split_chord(*p)
            && !on_edge_fillet([p[0], p[1], 0.0], 0.0)
    }) || !faces.chords.iter().all(|chord| follows(chord) || follows_split_bore(chord.0, chord.1, split_chords(), &walls))
    {
        return Err(Reason::new("reason.wall.not_vertical"));
    }
    // Topology gate (roadmap 6.6, ComplexGen's perpendicularity): a wall meets its face at 90°,
    // so the facet's plan is a straight line — within the tolerance, plus the sagitta a chord
    // on the part's round walls may bow (a tessellated cylinder's facets lean by up to that,
    // as independently meshed rims do). A sheared or twisted straight wall has a plan with
    // real area and is refused here even when its chords pass.
    let min_round_r = cutouts
        .circles
        .iter()
        .map(|(_, _, r)| *r)
        .chain(cutouts.slot_arcs.iter().map(|(_, _, r, _, _)| *r))
        .chain(arc_sides.iter().flatten().map(|a| a.r))
        .chain(spline_sides.iter().flatten().map(SplineSide::min_radius))
        .chain(radii.iter().copied().filter(|&r| r > 0.0))
        .chain(ellipse.iter().map(EllipseSpec::min_curvature_radius))
        .chain(cutouts.cutouts.iter().flat_map(|c| c.ellipse.iter().map(EllipseSpec::min_curvature_radius)))
        .chain(cutouts.cutouts.iter().flat_map(|c| c.fillet_rs.iter().copied()).filter(|&r| r > 0.0))
        .chain(rim.map(|r| r.r))
        .chain(top_fillet.map(|f| f.v))
        .chain(bottom_fillet.map(|f| f.v))
        .fold(f64::INFINITY, f64::min);
    for t in &mesh.triangles {
        let info = facet_info(t, min[2], top_z, tol);
        if info.class() != FacetClass::Wall || info.sliver {
            continue;
        }
        if rim.is_some_and(|rim| t.iter().all(|p| rim.holds(sub(*p, min), tol, 0.0))) {
            continue;
        }
        // An edge round's or chamfer's facet leans by design; its corners lie on the strip's
        // surface (no sagitta slack: that is for the points between them).
        if [(top_fillet, true), (bottom_fillet, false)]
            .into_iter()
            .any(|(f, at_top)| f.is_some_and(|f| t.iter().all(|p| on_edge_fillet_f(f, at_top, sub(*p, min), 0.0))))
        {
            continue;
        }
        if t.iter().all(|p| in_step(sub(*p, min))) {
            continue;
        }
        let plan = |p: Vec3| [p[0] - min[0], p[1] - min[1]];
        let [a, b, c] = t.map(plan);
        let plan_area2 = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
        let plan_long = [distance(a, b), distance(b, c), distance(c, a)].into_iter().fold(0.0, f64::max);
        let sag = if min_round_r.is_finite() { CHORD_FACET_SPAN * plan_long * plan_long / (8.0 * min_round_r) } else { 0.0 };
        // The plan's height off its longest side: twice the area over the base.
        if plan_long > 0.0 && plan_area2 / plan_long > tol + sag {
            return Err(Reason::new("reason.wall.not_vertical"));
        }
    }
    Ok(())
}

/// The ellipse's output parameters snap to micrometres and a hundredth of a degree, as the
/// outline's corners and the slots' angles do.
fn snap_ellipse(e: EllipseSpec) -> EllipseSpec {
    EllipseSpec {
        centre: e.centre.map(snap_mm),
        a: snap_round(e.a),
        b: snap_round(e.b),
        angle: ((e.angle.to_degrees() * 100.0).round() / 100.0).to_radians(),
    }
}

/// The cut-outs' output parameters snap, as the outline's corners and arcs do; the wall checks
/// above kept the exact fits. An arc's radius must cover half its snapped corners' distance, or
/// the sketch's Diameter constraint has no solution.
fn snap_cutouts(cutouts: &mut [CutoutSpec], size: Vec3) {
    for c in cutouts.iter_mut() {
        c.corners = c.corners.iter().map(|p| p.map(snap_mm)).collect();
        if let Some(e) = c.ellipse {
            let s = snap_ellipse(e);
            // Rounding a semiaxis must not open the cut-out through an outer wall: an ellipse
            // 0.002 mm from the edge of a 40 mm plate keeps its fitted semiaxes.
            let (ca, sa) = (s.angle.cos(), s.angle.sin());
            let ex = (s.a * s.a * ca * ca + s.b * s.b * sa * sa).sqrt();
            let ey = (s.a * s.a * sa * sa + s.b * s.b * ca * ca).sqrt();
            c.ellipse =
                Some(if s.centre[0] - ex >= 0.0 && s.centre[0] + ex <= size[0] && s.centre[1] - ey >= 0.0 && s.centre[1] + ey <= size[1] {
                    s
                } else {
                    EllipseSpec { a: snap_mm(e.a), b: snap_mm(e.b), ..s }
                });
        }
        if c.fillet_rs.len() == c.corners.len() {
            c.fillet_rs = c.fillet_rs.iter().map(|&r| snap_round(r)).collect();
        } else {
            c.fillet_rs.clear();
        }
        for (i, arc) in c.arcs.iter_mut().enumerate() {
            if let Some(a) = arc {
                a.centre = a.centre.map(snap_mm);
                a.r = snap_mm(a.r);
                let chord = distance(c.corners[i], c.corners[(i + 1) % c.corners.len()]);
                a.r = a.r.max(chord / 2.0);
            }
        }
        for spline in c.splines.iter_mut().flatten() {
            spline.pts = spline.pts.iter().map(|p| p.map(snap_mm)).collect();
        }
    }
}

/// The recognition from the outline's corners: a rectangular outline without cut-outs becomes a
/// [`PlateSpec`], any other outline (or one with cut-outs) a [`ProfileSpec`]; the rebuilt part
/// must match the mesh's volume within [`crate::check::MAX_VOLUME_ERROR`].
#[allow(clippy::too_many_arguments)] // the outline, its cut-outs and the frame, one recognition
#[allow(clippy::too_many_lines)] // the plate and profile branches, read best in one piece
pub(super) fn recognition(
    corners: &[P2],
    radii: &[f64],
    side_arcs: Vec<Option<ArcSide>>,
    side_splines: Vec<Option<SplineSide>>,
    ellipse: Option<EllipseSpec>,
    cutouts: PlateCutouts,
    size: Vec3,
    offset: Vec3,
    mesh_volume: f64,
    rim: Option<&Rim>,
    top_fillet: Option<TopFillet>,
    bottom_fillet: Option<TopFillet>,
) -> Result<Prism, Reason> {
    let tol = tolerance(size[0].max(size[1]).max(size[2]));
    let z = snap_round(size[2]);
    // On a rounded rim the outline's own corner arcs are the leaked rim facets, not a fillet.
    // The output radii snap, one per corner, in the outline's corner order.
    let fitted_radii = radii;
    let radii: Vec<f64> = if rim.is_some() { Vec::new() } else { fitted_radii.iter().map(|&r| snap_round(r)).collect() };
    let box_corners = [[0.0, 0.0], [size[0], 0.0], [size[0], size[1]], [0.0, size[1]]];
    let PlateCutouts { mut holes, mut slots, mut cutouts, mut pockets, mut outline_pockets, .. } = cutouts;
    let exact_hole_d: Vec<f64> = holes.iter().map(|h| h.d).collect();
    let exact_slot: Vec<(f64, f64)> = slots.iter().map(|s| (s.len, s.w)).collect();
    let exact_pocket: Vec<(f64, f64)> = pockets.iter().map(|p| (p.w, p.l)).collect();
    snap_hole_diameters(&mut holes, size[2], tol);
    snap_cutouts(&mut cutouts, size);
    // A through hole in a pocket's or step's region goes only up to that level, not through the
    // whole plate: from the bottom face it is blind, as deep as the level lies above it. A blind
    // hole already measured beneath the region keeps its own depth. A hole whose counterbore,
    // countersink or round opens on the level is drilled from the level itself — the writer
    // picks the level's face, one `pocket_<n>_depth` below the top (see `single_hole`).
    for h in &mut holes {
        if let Some(p) = outline_pockets.iter().find(|p| !p.bottom && p.contains([h.x, h.y], tol))
            && h.blind.is_none()
        {
            h.blind = Some(Blind { depth: snap_mm(size[2] - p.depth), bottom: true });
        }
    }
    snap_blind_depths(&mut holes, &mut pockets, &mut outline_pockets, size[2], tol);
    // A rectangle with cut-outs is an outline, as mesh2cad writes it (`extrude_len`, the
    // outline's corners and each cut-out's). The rectangle is the box itself, or — when the rim is
    // rounded — the top face's inner rectangle inset by the radius (rim_fillet checked the shape).
    let matches = |want: &[[f64; 2]; 4]| {
        corners.len() == 4 && want.iter().all(|q| corners.iter().any(|c| (c[0] - q[0]).abs() <= tol && (c[1] - q[1]).abs() <= tol))
    };
    // A pocket of any outline but a rectangle also turns the plate into a profile: its sketch
    // is the pocket's, not the rectangle's.
    let rectangle = cutouts.is_empty()
        && outline_pockets.is_empty()
        && corners.len() == 4
        && side_arcs.iter().all(Option::is_none)
        && side_splines.iter().all(Option::is_none)
        && (matches(&box_corners) || rim.is_some());
    if rim.is_some() && !rectangle {
        return Err(Reason::new("reason.box.rounded_with_cutouts"));
    }
    // An edge round or chamfer has no profile representation either: refuse rather than
    // silently filling the treatment in when the volume gate happens to pass (roadmap 8.4).
    if top_fillet.is_some() && !rectangle {
        return Err(Reason::new("reason.plate.top_edge_with_cutouts"));
    }
    if bottom_fillet.is_some() && !rectangle {
        return Err(Reason::new("reason.plate.bottom_edge_with_cutouts"));
    }
    let (found, volume) = if rectangle {
        // The plate's corners are the box's in the fixed order, so its radii are the outline's
        // reordered to match (the outline may start anywhere).
        let plate_radii_of = |rs: &[f64]| -> Vec<f64> {
            box_corners
                .iter()
                .map(|q| {
                    corners
                        .iter()
                        .position(|c| (c[0] - q[0]).abs() <= tol && (c[1] - q[1]).abs() <= tol)
                        .and_then(|i| rs.get(i).copied())
                        .unwrap_or(0.0)
                })
                .collect()
        };
        let mut plate_radii: Vec<f64> = if radii.is_empty() { Vec::new() } else { plate_radii_of(&radii) };
        // Round the extents, but keep the micrometre snap when rounding would push a hole or
        // slot through an outer wall (a bore 0.003 mm from the edge of a 40.004 mm plate does
        // not fit into a rounded 40 mm one).
        let opening_r = |h: &HoleSpec| {
            let head = match &h.head {
                Some(HoleHead::Counterbore { d, .. } | HoleHead::Countersink { d, .. }) => d / 2.0,
                Some(HoleHead::Round { r, .. }) => h.d / 2.0 + r,
                None => 0.0,
            };
            (h.d / 2.0).max(head)
        };
        let fits = |x: f64, y: f64| {
            holes.iter().all(|h| {
                let r = opening_r(h);
                h.x - r >= 0.0 && h.x + r <= x && h.y - r >= 0.0 && h.y + r <= y
            }) && slots.iter().all(|s| {
                let reach = s.len / 2.0 + s.w / 2.0;
                s.x - reach >= 0.0 && s.x + reach <= x && s.y - reach >= 0.0 && s.y + reach <= y
            }) && pockets.iter().all(|p| {
                // A pocket's footprint counts too: shrinking the plate must not open a pocket
                // through an outer wall.
                p.x - p.w / 2.0 >= 0.0 && p.x + p.w / 2.0 <= x && p.y - p.l / 2.0 >= 0.0 && p.y + p.l / 2.0 <= y
            })
        };
        // Adjacent corner fillets must not overlap after rounding: on a side of length L the two
        // adjoining radii need at most L — a 3.994 mm side with two 1.996 mm fillets must not
        // become 3.995 mm with two 2 mm fillets.
        let fillets_ok = |x: f64, y: f64, rs: &[f64]| {
            if rs.is_empty() {
                return true;
            }
            let lens = [x, y, x, y];
            (0..4).all(|k| rs[k] + rs[(k + 1) % 4] <= lens[k] + tol)
        };
        let (x, y) = {
            let (rx, ry) = (snap_round(size[0]), snap_round(size[1]));
            if fits(rx, ry) && fillets_ok(rx, ry, &plate_radii) { (rx, ry) } else { (snap_mm(size[0]), snap_mm(size[1])) }
        };
        if (x - snap_round(size[0])).abs() > 1e-9 || (y - snap_round(size[1])).abs() > 1e-9 {
            // The fitted extents are kept, so the radii keep their fitted values too.
            plate_radii =
                if fitted_radii.is_empty() { Vec::new() } else { plate_radii_of(fitted_radii).iter().map(|&r| snap_mm(r)).collect() };
        }
        snap_pocket_sizes(&mut pockets, x, y);
        snap_slot_sizes(&mut slots, x, y);
        snap_cross_clearance(&mut holes, &exact_hole_d, &mut slots, &exact_slot, &mut pockets, &exact_pocket);
        let mut plate = PlateSpec {
            x,
            y,
            z,
            holes,
            slots,
            pads: vec![],
            pockets,
            bosses: vec![],
            side_bosses: Vec::new(),
            cutouts,
            outline_fillet_rs: plate_radii,
            edge_fillet_r: rim.map(|rim| snap_round(rim.r)),
            top_edge_fillet: top_fillet.map(|f| crate::recognize::TopEdgeFillet { r: snap_round(f.v), edges: f.edges, chamfer: f.chamfer }),
            bottom_edge_fillet: bottom_fillet.map(|f| crate::recognize::TopEdgeFillet {
                r: snap_round(f.v),
                edges: f.edges,
                chamfer: f.chamfer,
            }),
        };
        // A carried top or bottom edge round or chamfer consumes its radius across the face and on
        // the thickness: revalidate it against the final rounded extents — two opposite rounds on
        // a 3.994 mm wide plate (emitted 3.995 mm) must not become 2 mm each and overlap.
        let min_extent = plate.x.min(plate.y).min(plate.z);
        for (t, f) in [(&mut plate.top_edge_fillet, &top_fillet), (&mut plate.bottom_edge_fillet, &bottom_fillet)] {
            if let (Some(t), Some(f)) = (t, f)
                && 2.0 * t.r >= min_extent
            {
                t.r = snap_mm(f.v);
            }
        }
        let volume = plate.volume();
        // The all-edge fillet must stay feasible against the rounded extents (twice its radius
        // below every one), as rim_fillet checked it against the fitted ones; a thin plate's
        // rounded thickness can push the volume past the 1% gate too (0.104 mm rounds to
        // 0.1 mm): retry with the micrometre-snapped extents before letting the gate reject.
        let rim_ok = |p: &PlateSpec| p.edge_fillet_r.is_none_or(|r| 2.0 * r < p.x.min(p.y).min(p.z));
        let (plate, volume) = if crate::check::volume_matches(volume, mesh_volume) && rim_ok(&plate) {
            (plate, volume)
        } else {
            let exact = PlateSpec {
                x: snap_mm(size[0]),
                y: snap_mm(size[1]),
                z: snap_mm(size[2]),
                edge_fillet_r: rim.map(|rim| snap_mm(rim.r)),
                ..plate.clone()
            };
            let exact_volume = exact.volume();
            if crate::check::volume_matches(exact_volume, mesh_volume) && rim_ok(&exact) { (exact, exact_volume) } else { (plate, volume) }
        };
        (Prism::Plate { plate, offset }, volume)
    } else {
        let mut corners: Vec<P2> = corners.iter().map(|c| c.map(snap_mm)).collect();
        // Start at the lowest corner, the leftmost of those, so that line l1 is predictable.
        let first =
            (0..corners.len()).min_by(|&a, &b| corners[a][1].total_cmp(&corners[b][1]).then(corners[a][0].total_cmp(&corners[b][0])));
        corners.rotate_left(first.unwrap_or(0));
        // The arc sides and the corner radii are parallel to the corners, so they rotate with them
        // (the radii are empty when every corner is sharp, then there is nothing to rotate).
        let mut side_arcs = side_arcs;
        side_arcs.rotate_left(first.unwrap_or(0));
        let mut side_splines = side_splines;
        if !side_splines.is_empty() {
            side_splines.rotate_left(first.unwrap_or(0));
        }
        let mut radii = radii;
        if !radii.is_empty() {
            radii.rotate_left(first.unwrap_or(0));
        }
        let mut arcs = if side_arcs.iter().any(Option::is_some) { side_arcs } else { Vec::new() };
        // The output parameters snap; the wall checks above kept the exact fitted circles. An
        // arc's diameter must cover the distance between its snapped endpoints, or the sketch's
        // Diameter constraint has no solution; snapping can shave the radius below it. A radius
        // rounded independently of its tangent sides breaks their tangency in the sketch (the
        // allowance is 1e-3 r, e.g. 0.002 mm at r = 2): keep the fitted radius then.
        let n = corners.len();
        let straight: Vec<bool> = arcs.iter().map(Option::is_none).collect();
        for (i, arc) in arcs.iter_mut().enumerate() {
            if let Some(a) = arc {
                let mut r = snap_round(a.r);
                for &j in &[(i + n - 1) % n, (i + 1) % n] {
                    if !straight[j] {
                        continue;
                    }
                    let (p, q) = (corners[j], corners[(j + 1) % n]);
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if d <= tol {
                        continue;
                    }
                    let dist = ((a.centre[0] - p[0]) * (q[1] - p[1]) - (a.centre[1] - p[1]) * (q[0] - p[0])).abs() / d;
                    let tangent = (a.r - dist).abs() <= tol;
                    let stays_tangent = (r - dist).abs() <= 1e-3 * r.max(1.0);
                    if tangent && !stays_tangent {
                        r = snap_mm(a.r);
                    }
                }
                a.centre = a.centre.map(snap_mm);
                a.r = r;
                let chord = distance(corners[i], corners[(i + 1) % n]);
                a.r = a.r.max(chord / 2.0);
            }
        }
        let mut splines = if side_splines.iter().any(Option::is_some) { side_splines } else { Vec::new() };
        for spline in splines.iter_mut().flatten() {
            spline.pts = spline.pts.iter().map(|p| p.map(snap_mm)).collect();
        }
        let profile = ProfileSpec {
            edge_fillet_r: None,
            corners,
            arcs,
            splines,
            ellipse: ellipse.map(snap_ellipse),
            z,
            holes,
            slots,
            pads: vec![],
            pockets,
            outline_pockets,
            bosses: vec![],
            cutouts,
            outline_fillet_rs: radii,
        };
        let volume = profile.volume();
        // The pipeline runs in a frame where the extrusion axis is Z.
        (Prism::Profile { profile, offset }, volume)
    };
    if !crate::check::volume_matches(volume, mesh_volume) {
        return Err(super::volume_differs(volume, mesh_volume));
    }
    Ok(found)
}
