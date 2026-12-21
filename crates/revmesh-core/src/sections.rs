//! Adaptive direct sections (roadmap 12.2, RM-046): cut the original triangles with planes in
//! the world-axis frames, at levels where the geometry changes and between them, stitch the
//! in-plane loops, fit lines and arcs to the original intersections analytically — no raster, no
//! sampling — and track contour profiles across the levels. Measurement only: this module never
//! reconstructs a feature and never decides an outcome; the candidate search (RM-047) and the
//! outcome contract (roadmap 12.4) do.
//!
//! A section's loops come from the same intersection code the cut reader uses
//! (`combined::cuts::sections`): both triangles sharing an edge compute that edge's crossing
//! identically (fixed endpoint order), so the loops stitch exactly; a point that is not shared
//! by exactly two triangles leaves the level [`Section::open`] — an honest unknown, never a
//! guessed loop. A cut exactly at an event level (a vertex or face lying in the plane) follows
//! the same strict-side convention on every triangle, so it is deterministic; such a level is
//! marked [`Section::at_event`] because the topology there is the change itself, not a sample
//! of a stable interval.
//!
//! The levels are adaptive: the event levels are the vertices' distinct coordinates along the
//! axis (micrometre-rounded), and between two consecutive events the section topology cannot
//! change, so one midpoint samples the interval. Both kinds are bounded by [`MAX_LEVELS`].
//! Frames beyond the world axes (dominant planes, cylinder axes) are roadmap 12.8 (RM-052)
//! work: this module cuts the frames the mesh's own coordinates give.
//!
//! What the direct sections see that a fixed grid cannot: a 0.2 mm gap between two slabs is two
//! loops here, invisible to the occupancy scorer's 0.5 mm cells (the thin-wall fixtures pin
//! that in both modules). The [`extrusion_check`] then scores a track's representative profile
//! against every level of the track by planar Boolean overlay — an independent geometric check,
//! not a raster `IoU`.

use crate::combined::cuts::sections::mesh_section;
use crate::geom2d::{P2, distance, signed_area};
use crate::mesh::Mesh;
use crate::recognize::Axis;

/// The most levels one axis's scan holds (events and samples together): the budget's hard bound.
pub const MAX_LEVELS: usize = 512;

/// The rounding of event coordinates: micrometres, as the repo rounds recognised sizes (an STL
/// stores single-precision floats, so a level's coordinate is only that exact).
const EVENT_ROUNDING: f64 = 1000.0;

/// The fit tolerance: one percent of the loop's larger extent, at least a micrometre — how far
/// a run's points may leave the line or circle fitted to them.
const FIT_SHARE: f64 = 0.01;
const FIT_MIN: f64 = 1e-3;

/// A corner turns at least this many degrees between its neighbouring segments: a tessellated
/// arc of eight segments or more turns 45° or less per vertex, a rectangle's corners turn 90°.
/// A hexagon's 60° turns are corners, as they should be — six straight sides.
const CORNER_TURN_DEGREES: f64 = 40.0;

/// One level's section: the loops the mesh's triangles cut in the plane, in the axis's profile
/// frame (Z sections as `(x, y)`, X as `(y, z)`, Y as `(x, -z)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The axis the plane is perpendicular to.
    pub axis: Axis,
    /// The plane's coordinate along the axis, in millimetres.
    pub height: f64,
    /// The stitched loops, each closed and non-degenerate (≥ 3 points); a hole and its outline
    /// are separate loops, winding as the mesh's triangles give them.
    pub loops: Vec<Vec<P2>>,
    /// The plane cuts through a vertex or an edge of the mesh (an event level): the section is
    /// deterministic but shows the change itself, not a stable interval's profile.
    pub at_event: bool,
    /// The stitching found a point not shared by exactly two triangles: the mesh is open there
    /// and the level's loops are unknown, never guessed.
    pub open: bool,
}

impl Section {
    /// The section's total loop count and its loops' signed areas sorted by magnitude — the
    /// order-insensitive part of a profile signature.
    #[must_use]
    pub fn areas(&self) -> Vec<f64> {
        let mut areas: Vec<f64> = self.loops.iter().map(|l| signed_area(l)).collect();
        areas.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap_or(std::cmp::Ordering::Equal));
        areas
    }
}

/// The mesh's event levels along `axis`: its distinct vertex coordinates, micrometre-rounded and
/// sorted. Between two consecutive events the section topology cannot change.
#[must_use]
pub fn events(mesh: &Mesh, axis: Axis) -> Vec<f64> {
    let index = axis.index();
    let mut heights: Vec<f64> = mesh.triangles.iter().flatten().map(|p| (p[index] * EVENT_ROUNDING).round() / EVENT_ROUNDING).collect();
    heights.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut unique: Vec<f64> = Vec::with_capacity(heights.len());
    for height in heights {
        if unique.last().is_none_or(|&last| (height - last).abs() > f64::EPSILON) {
            unique.push(height);
        }
    }
    unique
}

/// Cuts one section at `height` along `axis` (see [`Section`]).
#[must_use]
pub fn cut(mesh: &Mesh, axis: Axis, height: f64, at_event: bool) -> Section {
    let triangles = mesh.triangles.clone().into_boxed_slice();
    match mesh_section(&triangles, [0.0; 3], axis, height) {
        Some(loops) => Section { axis, height, loops, at_event, open: false },
        None => Section { axis, height, loops: Vec::new(), at_event, open: true },
    }
}

/// The adaptive scan along `axis`: every event level (the geometry can change there) and one
/// midpoint between each two consecutive events (the stable interval's sample). The events are
/// capped at [`MAX_LEVELS`] by striding — the first and last always stay — and the returned scan
/// holds at most [`MAX_LEVELS`] sections, sorted by height.
#[must_use]
pub fn levels(mesh: &Mesh, axis: Axis) -> Vec<Section> {
    let mut heights = events(mesh, axis);
    // Cap the events at half the budget — the events and their midpoint samples together stay
    // within it; the first and last events always stay, so no end of the mesh loses its levels.
    let event_cap = MAX_LEVELS / 2;
    if heights.len() > event_cap {
        let stride = heights.len().div_ceil(event_cap);
        heights = heights.iter().step_by(stride).copied().collect::<Vec<f64>>();
        if let Some(&last) = events(mesh, axis).last()
            && heights.last() != Some(&last)
        {
            heights.push(last);
        }
    }
    let event_set: std::collections::HashSet<u64> = heights.iter().map(|h| h.to_bits()).collect();
    let mut scan: Vec<f64> = heights.clone();
    for pair in heights.windows(2) {
        scan.push(f64::midpoint(pair[0], pair[1]));
    }
    scan.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    scan.into_iter().map(|h| cut(mesh, axis, h, event_set.contains(&h.to_bits()))).collect()
}

/// One analytically fitted contour primitive of a section loop, on the loop's original
/// intersection points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Primitive {
    /// The straight run: every point between its ends lies within the tolerance of the chord.
    Line {
        /// The run's start.
        a: P2,
        /// The run's end.
        b: P2,
    },
    /// The circular run: every point between its ends lies within the tolerance of the circle,
    /// counter-clockwise about its centre when it turns that way, clockwise otherwise.
    Arc {
        /// The arc's centre.
        center: P2,
        /// The arc's radius.
        radius: f64,
        /// The run's start.
        a: P2,
        /// The run's end.
        b: P2,
        /// Whether the run turns counter-clockwise about the centre.
        ccw: bool,
    },
}

/// Fits one closed `loop` of original intersection points with lines and arcs (see the module
/// docs): a Douglas–Peucker pass at the tolerance finds the corners, then each run between
/// corners becomes the straight line or the circle that explains it, split further when neither
/// does. Deterministic; the primitives cover the loop in order.
#[must_use]
pub fn fit(points: &[P2]) -> Vec<Primitive> {
    if points.len() < 3 {
        return Vec::new();
    }
    let tolerance = loop_tolerance(points);
    // Rotate the loop to start at its first corner when there is one (the runs then never
    // cross the seam), else at the point farthest from the centroid.
    let corners = corner_indices(points);
    let start = corners.first().copied().unwrap_or_else(|| {
        let centroid = points.iter().fold([0.0; 2], |acc, p| [acc[0] + p[0] / points.len() as f64, acc[1] + p[1] / points.len() as f64]);
        points
            .iter()
            .enumerate()
            .max_by(|(i, p), (j, q)| {
                distance(**p, centroid).partial_cmp(&distance(**q, centroid)).unwrap_or(std::cmp::Ordering::Equal).then(j.cmp(i))
            })
            .map_or(0, |(i, _)| i)
    });
    let ring: Vec<P2> = points.iter().cycle().skip(start).take(points.len() + 1).copied().collect();
    let mut primitives = Vec::new();
    if corners.is_empty() {
        // No corner: the whole ring is one run — a circle fits as one arc, a blob is split by
        // the fit fallback.
        fit_run(&ring, tolerance, &mut primitives);
    } else {
        let n = points.len();
        let mut breakpoints: Vec<usize> = corners.iter().map(|&c| (c + n - start) % n).collect();
        breakpoints.push(n); // the repeated first point closes the last run
        for pair in breakpoints.windows(2) {
            fit_run(&ring[pair[0]..=pair[1]], tolerance, &mut primitives);
        }
    }
    merge_ring_arcs(primitives, tolerance)
}

/// The corner indices of the closed `points`: the vertices that turn at least
/// [`CORNER_TURN_DEGREES`] between their neighbouring segments. A tessellated circle has no
/// corner — its even turns are its curvature, not its shape — and a rectangle has four.
#[allow(clippy::many_single_char_names)] // the corner a, b, c and the segment directions u, v, as in the geometry
fn corner_indices(points: &[P2]) -> Vec<usize> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let mut corners = Vec::new();
    for i in 0..n {
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees();
        if turn >= CORNER_TURN_DEGREES {
            corners.push(i);
        }
    }
    corners
}

/// Merges the arcs a closed ring's split runs fitted onto the same circle: a tessellated hole
/// splits into runs, each fitting an arc of the circle it shares — one circle is one arc, not
/// sixteen. Adjacent arcs merge when their circles agree within the tolerance and they turn the
/// same way, across the ring's seam included; anything else stays as fitted.
fn merge_ring_arcs(primitives: Vec<Primitive>, tolerance: f64) -> Vec<Primitive> {
    let mut merged = primitives;
    loop {
        let mut next = Vec::with_capacity(merged.len());
        let mut folded = false;
        for primitive in merged {
            match (next.last_mut(), &primitive) {
                (Some(Primitive::Arc { center, radius, ccw, b, .. }), Primitive::Arc { center: c2, radius: r2, a: _, b: b2, ccw: w2 })
                    if *ccw == *w2 && distance(*center, *c2) <= tolerance && (*radius - r2).abs() <= tolerance =>
                {
                    let _ = (radius, folded);
                    *b = *b2;
                    folded = true;
                }
                _ => next.push(primitive),
            }
        }
        // Across the seam: the ring's last and first arcs may share the circle too.
        if next.len() > 1
            && let (
                Primitive::Arc { center: c0, radius: r0, b: b0, ccw: w0, .. },
                Primitive::Arc { center: c1, radius: r1, a: a1, ccw: w1, .. },
            ) = (next[0], next[next.len() - 1])
            && w0 == w1
            && distance(c0, c1) <= tolerance
            && (r0 - r1).abs() <= tolerance
        {
            next[0] = Primitive::Arc { center: c0, radius: r0, a: a1, b: b0, ccw: w0 };
            next.pop();
            folded = true;
        }
        merged = next;
        if !folded {
            return merged;
        }
    }
}

/// The fit tolerance of a loop: one percent of its larger extent, at least a micrometre.
fn loop_tolerance(points: &[P2]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in points {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(p[axis]);
            hi[axis] = hi[axis].max(p[axis]);
        }
    }
    (hi[0] - lo[0]).max(hi[1] - lo[1]).max(0.0) * FIT_SHARE + FIT_MIN
}

/// Fits one run: a line when its points stay within the tolerance of the chord, a circle when
/// they stay within it of one circle and turn one way, else the run splits at its farthest
/// point (a bounded recursion; the deepest level emits the original segments as lines).
fn fit_run(run: &[P2], tolerance: f64, out: &mut Vec<Primitive>) {
    if run.len() < 2 {
        return;
    }
    if run.len() == 2 || run.iter().all(|p| segment_distance(*p, run[0], run[run.len() - 1]) <= tolerance) {
        out.push(Primitive::Line { a: run[0], b: run[run.len() - 1] });
        return;
    }
    if let Some((center, radius)) = circle_fit(run, tolerance) {
        let ccw = signed_area(run) > 0.0;
        out.push(Primitive::Arc { center, radius, a: run[0], b: run[run.len() - 1], ccw });
        return;
    }
    let (mut far, mut deviation) = (0usize, 0.0f64);
    for (k, p) in run.iter().enumerate() {
        let d = segment_distance(*p, run[0], run[run.len() - 1]);
        if d > deviation {
            (far, deviation) = (k, d);
        }
    }
    if far == 0 || far == run.len() - 1 {
        // Nothing splits: the deepest level, the original segments as lines.
        for pair in run.windows(2) {
            out.push(Primitive::Line { a: pair[0], b: pair[1] });
        }
        return;
    }
    fit_run(&run[..=far], tolerance, out);
    fit_run(&run[far..], tolerance, out);
}

/// The least-squares circle of the run (Kasa's fit), when every point lies within `tolerance`
/// of it and they all progress one way around it.
fn circle_fit(run: &[P2], tolerance: f64) -> Option<(P2, f64)> {
    if run.len() < 3 {
        return None;
    }
    // Kasa's linearised fit: minimise Σ (x² + y² + D·x + E·y + F) with the normal equations.
    let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in run {
        let (x, y, z) = (p[0], p[1], p[0] * p[0] + p[1] * p[1]);
        sx += x;
        sy += y;
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
        sxz += x * z;
        syz += y * z;
        sz += z;
    }
    let n = run.len() as f64;
    // The normal equations with the means eliminated (Kasa's fit): the centred curvature
    // matrix times the centre equals the centred moment of the squared radii, halved.
    let (cxx, cxy, cyy) = (sxx - sx * sx / n, sxy - sx * sy / n, syy - sy * sy / n);
    let b = [(sxz - sx * sz / n) / 2.0, (syz - sy * sz / n) / 2.0];
    let det = cxx * cyy - cxy * cxy;
    if det.abs() < 1e-12 {
        return None;
    }
    let center = [(b[0] * cyy - b[1] * cxy) / det, (cxx * b[1] - cxy * b[0]) / det];
    let radius = run.iter().map(|p| distance(*p, center)).sum::<f64>() / n;
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let within = run.iter().all(|p| (distance(*p, center) - radius).abs() <= tolerance);
    if !within {
        return None;
    }
    Some((center, radius))
}

/// The distance of `p` from the segment `a`-`b` (the cut reader's own 2D metric).
fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let length_squared = ab[0] * ab[0] + ab[1] * ab[1];
    if length_squared <= f64::EPSILON {
        return distance(p, a);
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / length_squared).clamp(0.0, 1.0);
    distance(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}

/// A stable interval of the scan: consecutive non-open sections whose loops agree — the same
/// count, areas within a percent, and the same fitted primitive counts per loop. A similar
/// profile across a track is what suggests an extrusion to the search (RM-047); this module
/// only states the similarity.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// The interval's first level, in millimetres.
    pub from: f64,
    /// The interval's last level, in millimetres.
    pub to: f64,
    /// The interval's sections, heights ascending; empty sections never join a track.
    pub sections: Vec<Section>,
}

/// Groups the scan into tracks of similar profiles (see [`Track`]): an open section or a change
/// in loop count, areas or primitive counts breaks the track. Levels are consumed in the given
/// order; event levels belong to the track their profile matches (the change itself shows in
/// the neighbouring samples).
#[must_use]
pub fn track(sections: &[Section]) -> Vec<Track> {
    let mut tracks: Vec<Track> = Vec::new();
    for section in sections {
        let signature = |s: &Section| (s.loops.len(), s.areas(), s.loops.iter().map(|l| fit(l).len()).collect::<Vec<usize>>());
        let similar = |a: &Section, b: &Section| {
            let (la, aa, pa) = signature(a);
            let (lb, ab, pb) = signature(b);
            la == lb && pa == pb && aa.len() == ab.len() && aa.iter().zip(&ab).all(|(x, y)| (x - y).abs() <= 0.01 * x.abs().max(y.abs()))
        };
        if section.open || section.loops.is_empty() {
            continue;
        }
        match tracks.last_mut() {
            Some(track) if similar(&track.sections[0], section) => track.sections.push(section.clone()),
            _ => tracks.push(Track { from: section.height, to: section.height, sections: vec![section.clone()] }),
        }
    }
    for track in &mut tracks {
        track.to = track.sections.last().map_or(track.from, |s| s.height);
    }
    tracks
}

/// The independent geometric check of one track (see the module docs): the representative
/// profile — the middle section — overlaid with every level's actual section by planar Boolean
/// (`EvenOdd` fill), the intersection over union per level. An extrusion that explains the track
/// scores ~1.0 everywhere; a single profile stretched over a change does not. `None` when the
/// track is empty or its middle section has no loops.
#[must_use]
pub fn extrusion_check(track: &Track) -> Option<Vec<(f64, f64)>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let middle = track.sections.get(track.sections.len() / 2)?;
    if middle.loops.is_empty() {
        return None;
    }
    let area = |shapes: &[Vec<P2>]| shapes.iter().map(|s| signed_area(s).abs()).sum::<f64>();
    let mut scores = Vec::with_capacity(track.sections.len());
    for section in &track.sections {
        let intersection = middle.loops.overlay(&section.loops, OverlayRule::Intersect, FillRule::EvenOdd);
        let union = middle.loops.overlay(&section.loops, OverlayRule::Union, FillRule::EvenOdd);
        let (i, u) =
            (area(&intersection.into_iter().flatten().collect::<Vec<_>>()), area(&union.into_iter().flatten().collect::<Vec<_>>()));
        scores.push((section.height, if u > 0.0 { i / u } else { 1.0 }));
    }
    Some(scores)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::recognize::{Axis, HoleSpec, PlateSpec};
    use crate::synth;

    /// A closed axis-aligned block, as the other fixtures build one.
    fn block(x: f64, y: f64, z: f64, at: [f64; 3]) -> Mesh {
        let p = |i: f64, j: f64, k: f64| [at[0] + i * x, at[1] + j * y, at[2] + k * z];
        let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
        let faces = [
            quad(p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)),
            quad(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)),
            quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)),
            quad(p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)),
            quad(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)),
            quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)),
        ];
        Mesh::new(faces.concat())
    }

    /// A plate spec with one through hole, as the other fixtures build it.
    fn plate_with_hole() -> PlateSpec {
        PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: Vec::new(),
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        }
    }

    #[test]
    fn a_box_cuts_one_rectangle_between_its_events() {
        let box_ = block(20.0, 20.0, 10.0, [0.0; 3]);
        let scan = levels(&box_, Axis::Z);
        let heights: Vec<f64> = scan.iter().map(|s| s.height).collect();
        assert_eq!(heights, vec![0.0, 5.0, 10.0], "the two events and their midpoint");
        assert!(scan.iter().all(|s| !s.open));
        assert!(scan[0].at_event);
        assert!(!scan[1].at_event);
        // The material lies below the plane: the bottom event shows the section, the top one not.
        assert_eq!(scan[0].loops.len(), 1);
        assert!((scan[0].areas()[0].abs() - 400.0).abs() < 1e-9);
        assert_eq!(scan[1].loops.len(), 1);
        assert!((scan[1].areas()[0].abs() - 400.0).abs() < 1e-9);
        assert_eq!(scan[2].loops.len(), 0);
    }

    #[test]
    fn a_plate_cuts_an_outline_and_a_hole_and_fits_lines_and_an_arc() {
        let plate = synth::plate(&plate_with_hole(), 16, [0.0; 3]);
        let section = cut(&plate, Axis::Z, 3.0, false);
        assert!(!section.open);
        assert_eq!(section.loops.len(), 2, "an outline and a hole");
        // The loops are separate: the outline carries the rectangle's full area, the hole its own.
        let (outline, hole) = (section.areas()[1].abs(), section.areas()[0].abs());
        assert!((outline - 60.0 * 40.0).abs() < 1.0, "{outline}");
        // The loop is the tessellated hole: a 16-gon of radius 5, its polygon area.
        assert!((hole - 8.0 * 25.0 * (std::f64::consts::PI / 8.0).sin()).abs() < 1e-6, "{hole}");
        // The rectangle fits as four lines; the tessellated hole fits as one arc of radius 5.
        let by_fit: Vec<(usize, usize)> = section.loops.iter().map(|l| (l.len(), fit(l).len())).collect();
        assert!(by_fit.iter().any(|&(_, fitted)| fitted == 4), "an outline of four lines: {by_fit:?}");
        assert!(by_fit.iter().any(|&(_, fitted)| fitted == 1), "a hole of one arc: {by_fit:?}");
        for primitive in section.loops.iter().flat_map(|l| fit(l)) {
            if let Primitive::Arc { radius, .. } = primitive {
                assert!((radius - 5.0).abs() < 0.1, "the hole's arc radius: {radius}");
            }
        }
    }

    #[test]
    fn stepped_profiles_break_into_tracks_that_each_extrude() {
        let stepped = Mesh::new(
            block(10.0, 10.0, 5.0, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(5.0, 5.0, 5.0, [2.5, 2.5, 5.0]).triangles.iter())
                .copied()
                .collect(),
        );
        let scan = levels(&stepped, Axis::Z);
        let tracks = track(&scan);
        assert_eq!(tracks.len(), 2, "a 100 mm² base track and a 25 mm² top track: {tracks:?}");
        assert!((tracks[0].sections[0].areas()[0].abs() - 100.0).abs() < 1e-9);
        assert!((tracks[1].sections[0].areas()[0].abs() - 25.0).abs() < 1e-9);
        for track_ in &tracks {
            let check = extrusion_check(track_).expect("a track with loops");
            assert!(check.iter().all(|&(_, iou)| iou > 0.999), "one profile explains its track: {check:?}");
        }
        // One profile over the whole height explains neither half: the check separates them.
        let mut whole = tracks[0].clone();
        whole.sections.extend(tracks[1].sections.clone());
        let check = extrusion_check(&whole).expect("loops");
        assert!(check.iter().any(|&(_, iou)| iou < 0.5), "a single profile over the step fails: {check:?}");
    }

    /// The thin-gap negative of the occupancy fixtures: the direct section sees the 0.2 mm gap
    /// as two loops, the fixed grid cannot — the independent geometry check the probe's raster
    /// `IoU` is not.
    #[test]
    fn a_thin_gap_is_two_loops_here_and_invisible_to_the_fixed_grid() {
        // Two slabs side by side, 0.2 mm apart in x.
        let solid = block(20.4, 20.0, 20.0, [0.0; 3]);
        let gapped = Mesh::new(
            block(10.0, 20.0, 20.0, [0.0, 0.0, 0.0])
                .triangles
                .iter()
                .chain(block(10.0, 20.0, 20.0, [10.2, 0.0, 0.0]).triangles.iter())
                .copied()
                .collect(),
        );
        // The direct section: the two slabs are two loops, their gap plain to see.
        let scan = levels(&gapped, Axis::Z);
        let between = scan.iter().find(|s| (5.0..15.0).contains(&s.height)).expect("a sample in the slabs");
        assert_eq!(between.loops.len(), 2, "the two slabs are two loops: {between:?}");
        assert!((between.areas()[0].abs() - 200.0).abs() < 1e-9);
        // The fixed grid at ~0.5 mm cells: the gap is sub-cell, the occupancy scorer sees nothing.
        let domain = gapped.bounds().expect("bounds");
        let target = crate::occupancy::SampleField::sample(&solid, domain, [40, 40, 40]);
        let candidate = crate::occupancy::SampleField::sample(&gapped, domain, [40, 40, 40]);
        let score = crate::occupancy::score(&target, &candidate).expect("the same domain");
        assert_eq!(score.missing, Some(0.0), "the fixed grid cannot see the gap: {score:?}");
    }

    #[test]
    fn cuts_at_event_levels_are_deterministic() {
        let box_ = block(10.0, 10.0, 10.0, [0.0; 3]);
        for _ in 0..2 {
            let section = cut(&box_, Axis::Z, 10.0, true);
            assert_eq!((section.height, section.open, section.loops.len()), (10.0, false, 0));
            let bottom = cut(&box_, Axis::Z, 0.0, true);
            assert_eq!((bottom.height, bottom.open, bottom.loops.len()), (0.0, false, 1), "the material below the plane");
        }
    }

    #[test]
    fn rotated_sections_stitch_and_preserve_areas() {
        // A proper rotation by 30° about Z: the Z sections keep their loop count and areas.
        let angle = std::f64::consts::FRAC_PI_6;
        let (cos, sin) = (angle.cos(), angle.sin());
        let rotate = |p: [f64; 3]| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]];
        let plain = block(20.0, 20.0, 10.0, [0.0; 3]);
        let rotated = Mesh::new(plain.triangles.iter().map(|t| t.map(rotate)).collect());
        let section = cut(&rotated, Axis::Z, 5.0, false);
        assert!(!section.open);
        assert_eq!(section.loops.len(), 1);
        assert!((section.areas()[0].abs() - 400.0).abs() < 1e-6, "the rotation preserves the area");
        assert_eq!(fit(&section.loops[0]).len(), 4, "still four lines");
        // Tilted about X, the Z sections change with the height — every level still stitches.
        let tilt = 20f64.to_radians();
        let (cos, sin) = (tilt.cos(), tilt.sin());
        let tilt = |p: [f64; 3]| [p[0], p[1] * cos - p[2] * sin, p[1] * sin + p[2] * cos];
        let tilted = Mesh::new(plain.triangles.iter().map(|t| t.map(tilt)).collect());
        let scan = levels(&tilted, Axis::Z);
        assert!(scan.iter().all(|s| !s.open), "a closed mesh stitches at every level");
        let areas: Vec<f64> = scan.iter().filter(|s| !s.loops.is_empty()).map(|s| s.areas()[0].abs()).collect();
        assert!(areas.windows(2).any(|pair| (pair[0] - pair[1]).abs() > 1.0), "the tilted box's sections vary: {areas:?}");
    }

    #[test]
    fn an_open_mesh_leaves_its_levels_open() {
        // Missing the x = 0 face: the cut planes cross its open vertical rim edges.
        let mut open = block(10.0, 10.0, 10.0, [0.0; 3]);
        open.triangles.retain(|t| t.iter().any(|p| p[0] > 0.0));
        for height in [2.0, 5.0, 8.0] {
            let section = cut(&open, Axis::Z, height, false);
            assert!(section.open, "the open rim leaves the level unknown at {height}");
            assert!(section.loops.is_empty(), "never a guessed loop");
        }
    }

    #[test]
    fn the_level_budget_caps_the_scan() {
        // More events than the budget: 600 stacked slabs, 601 distinct heights.
        let mut tower = Mesh::default();
        for slab in 0..600 {
            tower.triangles.extend(block(5.0, 5.0, 0.05, [0.0, 0.0, f64::from(slab) * 0.05]).triangles);
        }
        assert!(events(&tower, Axis::Z).len() > MAX_LEVELS, "the fixture exceeds the budget");
        let scan = levels(&tower, Axis::Z);
        assert!(scan.len() <= MAX_LEVELS, "the scan is bounded");
        assert_eq!(scan.last().map(|s| s.height), Some(30.0), "the last event stays");
    }
}
