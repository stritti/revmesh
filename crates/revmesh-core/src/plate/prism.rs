//! Recognising the prism itself: the pipeline over the faces' loops — outline, cut-outs,
//! prism and wall checks, and the recognition from the outline's corners.

mod checks;
mod cutouts;
mod deviations;
mod rim;

pub(crate) use deviations::{face_deviations, face_deviations_spec, walls_deviations};

pub(super) use checks::{check_prism, check_walls, recognition};
pub(super) use cutouts::{add_steps, pair_cutouts};
pub(super) use rim::{edge_fillet_kind, face_outlines, rim_fillet, rotate_to_box_order, round_radius, step_levels};

#[cfg(test)]
pub(super) use cutouts::{snap_blind_depths, snap_cross_clearance, snap_hole_diameters, snap_pocket_sizes, snap_slot_sizes};
#[cfg(test)]
pub(super) use rim::{TopFillet, top_fillet_fit};

use super::faces::split_faces;
use super::geometry::signed_area;
use super::holes::inside_polygon;
use super::outline::{OutlineShape, outline_shape};
use super::{P2, tolerance};
use crate::mesh::{Mesh, snap_mm};
use crate::reason::Reason;
use crate::recognize::Prism;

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
