//! The prism and wall checks and the final recognition from the outline's corners.

use super::cutouts::{PlateCutouts, snap_blind_depths, snap_cross_clearance, snap_hole_diameters, snap_pocket_sizes, snap_slot_sizes};
use super::rim::{Rim, TopFillet, close};
use crate::mesh::{Mesh, Vec3, snap_mm, snap_round, sub};
use crate::plate::faces::{Faces, FacetClass, facet_info};
use crate::plate::geometry::{distance, segment_distance, signed_area};
use crate::plate::holes::{BlindHole, Stepped};
use crate::plate::walls::Walls;
use crate::plate::{AREA_MATCH_REL, CHORD_FACET_SPAN, NOT_CLOSED, NOT_FLAT, P2, VOLUME_MATCH_REL, tolerance};
use crate::reason::Reason;
use crate::recognize::{ArcSide, Blind, CutoutSpec, EllipseSpec, HoleHead, HoleSpec, PlateSpec, Prism, ProfileSpec, SplineSide};

/// Without stepped holes the mesh must be a prism over its top face: the two faces match, and
/// walls meshed in bands bulge only a little between the top face's corners (0.1%). A step
/// changes either by far more. A box rounded all over (`rim`) is smaller than its top face times
/// the height; its volume is checked against the rounded box in [`recognition`].
#[allow(clippy::too_many_arguments)] // the faces, the gates' data and the frame
pub(crate) fn check_prism(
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
pub(crate) fn slot_sides_of(cutouts: &PlateCutouts) -> Vec<(usize, P2, P2)> {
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
pub(crate) fn check_walls(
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
pub(crate) fn recognition(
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
        return Err(crate::plate::volume_differs(volume, mesh_volume));
    }
    Ok(found)
}
