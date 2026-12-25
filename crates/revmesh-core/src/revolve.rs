//! Revolve hypotheses (RM-052, roadmap 12.8): a solid of revolution measured from the adaptive
//! tracked sections — the first generalisation of the two-cap detectors (RM-028's loft,
//! RM-029's straight sweep) past ruled two-section shapes. Along a world axis, every section of
//! a revolved part is one circle (or a ring: a circle around a coaxial bore circle); between two
//! consecutive events the radius changes linearly, so the sampled radii of one event interval
//! lie on one line — a cylinder is a constant line, a cone a slope, a step two knots at one
//! height. The hypothesis states the axis, the centre, the piecewise-linear radius profile
//! (and the bore's, when every level shows one), and rebuilds natively through
//! [`crate::synth::revolve`] to be scored against the mesh by the occupancy scorer.
//!
//! Measurement only: the hypothesis is evidence, never acceptance; without a staged host
//! rebuild the outcome contract counts it `unchecked` (roadmap 12.4). Writing a revolve feature,
//! the fidelity and edit tests, curved-path sweeps and multi-section lofts stay open in
//! RM-052 — this slice proves the correspondence and the topology on the sections it measures.

use crate::geom2d::P2;
use crate::mesh::{Mesh, Vec3};
use crate::occupancy::{self, ResidualScore, SampleField};
use crate::recognize::Axis;
use crate::search;
use crate::sections::{self, Primitive, Section};
use crate::synth;

/// The facets per turn the native rebuild tessellates, as a CAD exporter meshes a revolve.
const SEGMENTS: usize = 96;

/// The grid the hypothesis scores its rebuild on: bounded, like every field the scorer takes.
const SCORE_GRID: [usize; 3] = [64, 64, 64];

/// A typed revolve hypothesis: one contiguous interval of circular sections along a world axis,
/// its measured radius profile, and its native rebuild's measured score against the mesh. The
/// score is evidence, never acceptance — the outcome contract counts the hypothesis
/// `unchecked` until a staged host rebuild verifies it.
#[derive(Debug, Clone, PartialEq)]
pub struct RevolveHypothesis {
    /// The world axis the part revolves around.
    pub axis: Axis,
    /// The revolution axis's position, in the axis's profile frame.
    pub center: P2,
    /// The interval's first event, in millimetres along the axis.
    pub from: f64,
    /// The interval's last event, in millimetres along the axis.
    pub to: f64,
    /// The outer radius profile's knots `(height, radius)`: piecewise-linear between events,
    /// two knots at one height a step, every radius positive.
    pub profile: Vec<(f64, f64)>,
    /// The bore profile's knots, `None` when every level is a solid disc.
    pub bore: Option<Vec<(f64, f64)>>,
    /// The native rebuild's measured score against the mesh.
    pub score: Option<ResidualScore>,
}

/// The revolve hypotheses of `mesh` (see the module docs): every contiguous run of levels whose
/// sections are one circle, or one circle around a coaxial bore circle, becomes one
/// hypothesis; the radii must follow one line per event interval within `tol`, and the rebuild
/// is scored against the mesh. Deterministic and bounded: the adaptive scan's level budget and
/// the scorer's cell budget bound the cost.
#[must_use]
pub fn revolve_hypotheses(mesh: &Mesh, tol: f64) -> Vec<RevolveHypothesis> {
    let mut hypotheses = Vec::new();
    for axis in Axis::ALL {
        let scan = sections::levels(mesh, axis);
        let events = sections::events(mesh, axis);
        // The plane index is built once per axis: every event's anchors binary-search it
        // instead of rescanning the mesh, so a densely banded part's many events cost one
        // sort, not a scan each.
        let planes = PlaneIndex::new(mesh, axis);
        for (from, to, levels) in circular_runs(&scan, tol) {
            let Some(planned) = hypothesise(mesh, &planes, axis, &events, from, to, &levels, tol) else {
                continue;
            };
            hypotheses.push(planned);
        }
    }
    hypotheses
}

/// The mesh's vertices grouped by their coordinate along one axis: the micrometre-deduplicated
/// planes, each with its vertices, sorted for a binary search. Built once per axis and reused
/// by every event's anchor search — rebuilding it per anchor made a densely banded part's
/// profile measurement cost a mesh scan per event.
struct PlaneIndex {
    axis: Axis,
    planes: Vec<f64>,
    vertices: Vec<Vec<Vec3>>,
}

impl PlaneIndex {
    /// Groups every vertex occurrence by plane, sorted by coordinate, deduplicated within a
    /// micrometre.
    fn new(mesh: &Mesh, axis: Axis) -> Self {
        let index = axis.index();
        let mut occurrences: Vec<(f64, Vec3)> = mesh.triangles.iter().flatten().map(|vertex| (vertex[index], *vertex)).collect();
        occurrences.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut planes: Vec<f64> = Vec::new();
        let mut vertices: Vec<Vec<Vec3>> = Vec::new();
        for (coordinate, vertex) in occurrences {
            match (planes.last_mut(), vertices.last_mut()) {
                (Some(last_plane), Some(plane_vertices)) if (*last_plane - coordinate).abs() <= 1e-6 => {
                    plane_vertices.push(vertex);
                }
                _ => {
                    planes.push(coordinate);
                    vertices.push(vec![vertex]);
                }
            }
        }
        Self { axis, planes, vertices }
    }

    /// The vertices of the plane nearest `event`, `None` when the nearest plane is farther
    /// than `tol`. A binary search between the two neighbours around `event` finds it.
    fn vertices_near(&self, event: f64, tol: f64) -> Option<&[Vec3]> {
        let after = self.planes.partition_point(|&plane| plane < event);
        let best = [after.wrapping_sub(1), after, after + 1]
            .into_iter()
            .filter(|&index| index < self.planes.len())
            .min_by(|&a, &b| (self.planes[a] - event).abs().total_cmp(&(self.planes[b] - event).abs()))?;
        if (self.planes[best] - event).abs() > tol {
            return None;
        }
        Some(&self.vertices[best])
    }
}

/// One level's circles: the loops as fitted circles — `None` for any loop that is not exactly
/// one full circle, or when a level's circles are not coaxial within `tol`.
#[derive(Debug, Clone, Copy)]
struct Level {
    height: f64,
    /// The largest circle's centre (the run's reference centre) and radius.
    outer: (P2, f64),
    /// The smaller circle's radius, when the level is a ring.
    bore: Option<f64>,
}

/// The fitted circle of one loop, when the loop is exactly one full circle within `tol`.
fn circle_of(loop_points: &[P2], tol: f64) -> Option<(P2, f64)> {
    // The section reader stitches a wall triangle's diagonal into the loop as a point exactly
    // on the chord between two rim vertices; fitting those interior points with the rim biases
    // the measured radius inward (a 32-facet radius-25 cylinder reads ≈ 24.94). Points exactly
    // on the segment between their neighbours — nanometre-exact, as the intersections are —
    // carry no shape of their own, so they collapse before the fit. A genuine fine tessellation
    // keeps its sagitta (micrometres to millimetres) and stays.
    let points = collapse_collinear(loop_points);
    // A degenerate closing line (both ends the same point) is the fit's seam artefact, not a
    // primitive of the loop's shape: it must not split a circle into two primitives. A level
    // cut exactly through a cap may stitch the cap's fan chords into the loop, splitting the
    // fit into several arcs — they are arcs of one circle, so they still count; a polygon's
    // lines never do.
    let primitives: Vec<Primitive> = sections::fit(&points)
        .into_iter()
        .filter(|primitive| match primitive {
            Primitive::Line { a, b } => (a[0] - b[0]).abs() > tol || (a[1] - b[1]).abs() > tol,
            Primitive::Arc { .. } => true,
        })
        .collect();
    let mut centre: Option<(P2, f64)> = None;
    for primitive in &primitives {
        let Primitive::Arc { center, radius, .. } = primitive else {
            return None;
        };
        if *radius <= tol {
            return None;
        }
        match centre {
            None => centre = Some((*center, *radius)),
            Some((known_centre, known_radius)) => {
                let same = (center[0] - known_centre[0]).abs() <= tol
                    && (center[1] - known_centre[1]).abs() <= tol
                    && (radius - known_radius).abs() <= tol;
                if !same {
                    return None;
                }
            }
        }
    }
    let (centre, radius) = centre?;
    // The fitter's own tolerance is a percentage of the loop's extent, which can exceed the
    // caller's: an ellipse of semiaxes 5 and 4.95 fits as one circle at `tol = 0.001`. The
    // caller's threshold is the evidence, so every point's radial residual must meet it.
    if points.iter().any(|point| (((point[0] - centre[0]).powi(2) + (point[1] - centre[1]).powi(2)).sqrt() - radius).abs() > tol) {
        return None;
    }
    Some((centre, radius))
}

/// Drops every point that lies exactly on the segment between its cyclic neighbours: the
/// section reader's chord intersections, at nanometre exactness, not a tessellation's sagitta.
/// The loop is closed — the last point's neighbours are the second-to-last and the first — so
/// an interior point may sit at either end, and a duplicated closing point is dropped first.
pub(crate) fn collapse_collinear(points: &[P2]) -> Vec<P2> {
    let len_in = points.len();
    let closed =
        len_in >= 2 && (points[0][0] - points[len_in - 1][0]).abs() <= 1e-9 && (points[0][1] - points[len_in - 1][1]).abs() <= 1e-9;
    let ring: &[P2] = if closed { &points[..len_in - 1] } else { points };
    let len = ring.len();
    if len < 3 {
        return ring.to_vec();
    }
    let sagitta = |index: usize| {
        let (a, point, b) = (ring[(index + len - 1) % len], ring[index], ring[(index + 1) % len]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let ap = [point[0] - a[0], point[1] - a[1]];
        let length = (ab[0] * ab[0] + ab[1] * ab[1]).sqrt();
        if length <= 1e-9 {
            return f64::INFINITY;
        }
        (ab[0] * ap[1] - ab[1] * ap[0]).abs() / length
    };
    ring.iter().enumerate().filter(|(index, _)| sagitta(*index) > 1e-9).map(|(_, point)| *point).collect()
}

/// The contiguous runs of levels whose sections are coaxial circles (a disc or a ring): a gap,
/// a discontinuous sample (the scan discarded events around it — the interval is unknown, not
/// measured), a non-circular loop, a third circle or a wandering centre breaks the run. Each
/// run carries its levels' `(height, outer, bore)` readings, bounded by its events.
fn circular_runs(scan: &[Section], tol: f64) -> Vec<(f64, f64, Vec<Level>)> {
    let mut runs: Vec<Vec<Level>> = vec![Vec::new()];
    for section in scan {
        let mut circles: Vec<(P2, f64)> = Vec::new();
        let mut circular = !section.open && !section.loops.is_empty() && !section.discontinuous;
        for loop_points in &section.loops {
            let Some(circle) = circle_of(loop_points, tol) else {
                circular = false;
                break;
            };
            circles.push(circle);
        }
        if !circular || circles.len() > 2 {
            runs.push(Vec::new());
            continue;
        }
        circles.sort_by(|a, b| b.1.total_cmp(&a.1));
        // The level's circles share one centre — a bore is coaxial with its outer circle on
        // every level, including the first, where no run history can check it.
        let centre = circles[0].0;
        let coaxial = circles.iter().all(|(known, _)| (known[0] - centre[0]).abs() <= tol && (known[1] - centre[1]).abs() <= tol);
        // A centre that wanders ends the run: two coaxial cylinders joined by a laterally
        // translating loft are two solids of revolution, not one — keeping them in one run
        // measures every radius against the first centre and loses both. Every level is
        // compared against the run's fixed reference centre — its first level's — never
        // against the immediately preceding one: a centre drifting by less than `tol` per
        // sample would otherwise accumulate an arbitrary displacement inside one run while
        // the rebuild keeps revolving around the first centre.
        let agrees = runs
            .last()
            .and_then(|run| run.first())
            .is_none_or(|level| (level.outer.0[0] - centre[0]).abs() <= tol && (level.outer.0[1] - centre[1]).abs() <= tol);
        if !coaxial || !agrees {
            runs.push(Vec::new());
        }
        let bore = circles.get(1).map(|circle| circle.1);
        runs.last_mut().expect("a run just pushed").push(Level { height: section.height, outer: (centre, circles[0].1), bore });
    }
    runs.into_iter()
        .filter(|run| run.len() >= 2)
        .map(|run| {
            let heights: Vec<f64> = run.iter().map(|level| level.height).collect();
            (heights[0], heights[heights.len() - 1], run)
        })
        .collect()
}

/// Builds one run's hypothesis: the radius profile from one line per event interval (the
/// sampled radii of an interval lie on it within `tol`), the same for the bore, and the native
/// rebuild's score. `None` when a reading contradicts its interval's line, a radius is not
/// positive, or the bore is not smaller than the outer circle — refused, never guessed.
#[allow(clippy::too_many_arguments)] // one hypothesis: mesh, index, axis, interval, samples, tolerance
fn hypothesise(
    mesh: &Mesh,
    planes: &PlaneIndex,
    axis: Axis,
    events: &[f64],
    run_from: f64,
    run_to: f64,
    levels: &[Level],
    tol: f64,
) -> Option<RevolveHypothesis> {
    let (from, to) = search::bounded_interval(events, run_from, run_to);
    if to <= from {
        return None;
    }
    let centre = levels[0].outer.0;
    let outer = radius_profile(planes, centre, events, from, to, levels, |level| level.outer.1, false, tol)?;
    let all_bored = levels.iter().all(|level| level.bore.is_some());
    let no_bore = levels.iter().all(|level| level.bore.is_none());
    let bore = if all_bored {
        Some(radius_profile(planes, centre, events, from, to, levels, |level| level.bore.unwrap_or_default(), true, tol)?)
    } else if no_bore {
        None
    } else {
        // A bore that starts or ends inside the run is not measured by this slice.
        return None;
    };
    if bore.as_deref().is_some_and(|bore| !bore_within(&outer, bore)) {
        return None;
    }
    if outer.iter().any(|knot| knot.1 <= tol) {
        return None;
    }
    let solid = synth::revolve(axis, centre, &outer, bore.as_deref(), SEGMENTS);
    let score = solid_score(mesh, &solid);
    Some(RevolveHypothesis { axis, center: centre, from, to, profile: outer, bore, score })
}

/// Every radius the piecewise-linear `profile` takes at `height`, in side order: two at a
/// step's height — the interval ending there first (the lower side), the interval starting
/// there second (the upper side) — one elsewhere, the clamped end radius outside the span.
fn profile_values(profile: &[(f64, f64)], height: f64) -> Vec<f64> {
    let mut values: Vec<f64> =
        profile.iter().filter(|(knot_height, _)| (*knot_height - height).abs() <= 1e-9).map(|&(_, radius)| radius).collect();
    if values.is_empty() {
        if height < profile[0].0 || height > profile[profile.len() - 1].0 {
            let index = if height < profile[0].0 { 0 } else { profile.len() - 1 };
            values.push(profile[index].1);
        } else {
            let (left, right) = profile
                .windows(2)
                .map(|pair| (pair[0], pair[1]))
                .find(|&((h0, _), (h1, _))| h0 < height && height < h1)
                .expect("an interior height lies between two knots");
            values.push(left.1 + (right.1 - left.1) * (height - left.0) / (right.0 - left.0));
        }
    }
    values
}

/// Whether the `bore` profile stays strictly inside the `outer` profile at matching heights:
/// the profiles are compared piecewise-linear at the union of their knot heights, both sides
/// of a step included — never by pairing knots per index, which compares radii at unrelated
/// heights when the two profiles step at different places. A height where both profiles step
/// compares the corresponding sides — the lower bore radius against the lower outer radius,
/// the upper against the upper — never every bore side against every outer side: a shoulder
/// the wall and the bore take together leaves the lower bore strictly inside the lower wall
/// and the upper bore strictly inside the upper wall, and that tube is valid.
fn bore_within(outer: &[(f64, f64)], bore: &[(f64, f64)]) -> bool {
    let mut heights: Vec<f64> = outer.iter().chain(bore).map(|&(height, _)| height).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
    heights.iter().all(|&height| {
        let outer_values = profile_values(outer, height);
        let bore_values = profile_values(bore, height);
        // A profile that does not step at this height stays on one radius: its side clamps
        // to the other's, so a smooth bore is checked against both sides of an outer step.
        (0..outer_values.len().max(bore_values.len()))
            .all(|side| bore_values[side.min(bore_values.len() - 1)] < outer_values[side.min(outer_values.len() - 1)])
    })
}

/// The radius profile over `[from, to]`: one line per event interval, anchored by the radius
/// clusters of the mesh's own vertices at the bounding events — a cap's rim, a step's two rims —
/// and verified against every interior sample: each sampled radius must lie within `tol` of the
/// interval's line. The clusters at an event carry the profile's jump: two clusters are a step,
/// one is a smooth continuation; the passing line decides which cluster is the interval's side.
/// `bore` selects the smaller clusters (the bore's rims sit below the outer ones). `None` when
/// no candidate line fits the samples or a radius is not positive — refused, never guessed.
#[allow(clippy::too_many_arguments)] // one profile measurement: index, interval, samples, selector, side
fn radius_profile(
    planes: &PlaneIndex,
    centre: P2,
    events: &[f64],
    from: f64,
    to: f64,
    levels: &[Level],
    radius_of: fn(&Level) -> f64,
    bore: bool,
    tol: f64,
) -> Option<Vec<(f64, f64)>> {
    let bounds: Vec<f64> = events.iter().copied().filter(|&event| event > from - 1e-9 && event < to + 1e-9).collect();
    let mut clusters: Vec<Vec<f64>> = bounds.iter().map(|&event| event_clusters(planes, centre, event, bore, tol)).collect();
    // A feature whose steps sit at other heights than the outer wall's has no vertices of its
    // own at those events — a constant bore across the outer wall's steps, a straight outer
    // wall across the bore's. The section's fitted radius at the event is a measurement too,
    // so it joins the vertex clusters as an anchor candidate; the fit still refuses any line
    // the interior readings contradict.
    for (cluster, &event) in clusters.iter_mut().zip(&bounds) {
        if let Some(radius) = levels.iter().find(|level| (level.height - event).abs() <= 1e-9).map(radius_of)
            && radius > tol
            && !cluster.iter().any(|&known| (known - radius).abs() <= tol)
        {
            cluster.push(radius);
        }
    }
    let mut knots: Vec<(f64, f64)> = Vec::new();
    for (left_index, pair) in bounds.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let right_index = left_index + 1;
        let readings: Vec<(f64, f64)> = levels
            .iter()
            .filter(|level| level.height > a + 1e-9 && level.height < b - 1e-9)
            .map(|level| (level.height, radius_of(level)))
            .collect();
        let mut best: Option<(f64, f64, f64, f64)> = None;
        for &left in &clusters[left_index] {
            for &right in &clusters[right_index] {
                if left <= tol || right <= tol {
                    continue;
                }
                let slope = (right - left) / (b - a);
                let fits = readings.iter().all(|&(height, radius)| {
                    let line = left + slope * (height - a);
                    (line - radius).abs() <= tol
                });
                if !fits {
                    continue;
                }
                // The least slope wins — by magnitude, never signed: a descending candidate
                // stored first would otherwise keep its negative slope as the bar and beat a
                // constant line that fits exactly.
                let better = best.is_none_or(|(best_slope, _, _, _)| slope.abs() < best_slope.abs());
                if better {
                    best = Some((slope, left, right, 0.0));
                }
            }
        }
        let (_, left, right, _) = best?;
        let new_knot = knots.last().is_none_or(|&(height, radius)| (height - a).abs() > 1e-9 || (radius - left).abs() > tol);
        if new_knot {
            knots.push((a, left));
        }
        knots.push((b, right));
    }
    if knots.iter().any(|&(_, radius)| radius <= tol) {
        return None;
    }
    Some(knots)
}

/// The radius clusters of the mesh's vertices on the plane `event`: their distances from the
/// revolution axis, deduplicated within `tol`, descending. `bore` keeps the four smallest
/// clusters (the bore's rims sit below the outer part's), else the four largest. The vertices
/// belong to their own event plane — the plane whose micrometre-rounded coordinate is nearest
/// — never to a `tol`-wide window around `event`, which would pool the rim radii of two
/// events closer than `tol` and let their heights be exchanged.
fn event_clusters(planes: &PlaneIndex, centre: P2, event: f64, bore: bool, tol: f64) -> Vec<f64> {
    let frame = planes.axis.profile_axes();
    let signs = [planes.axis.profile_sign(0), planes.axis.profile_sign(1)];
    let Some(vertices) = planes.vertices_near(event, tol) else {
        return Vec::new();
    };
    let mut radii: Vec<f64> = Vec::new();
    for vertex in vertices {
        let u = vertex[frame[0]] * signs[0] - centre[0];
        let v = vertex[frame[1]] * signs[1] - centre[1];
        let radius = (u * u + v * v).sqrt();
        if radius <= tol {
            continue;
        }
        if !radii.iter().any(|&known| (known - radius).abs() <= tol) {
            radii.push(radius);
        }
    }
    radii.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    // Up to four clusters: a shoulder the wall and the bore take together leaves both
    // features' rims on one event plane — two sides each — and a set of two would cut a true
    // rim (the bore's upper side) in favour of the other feature's lower one. The fit refuses
    // every spurious candidate; the set only has to carry the true ones.
    if bore {
        radii.reverse();
        radii.truncate(4);
        radii.reverse();
    } else {
        radii.truncate(4);
    }
    radii
}

/// One closed solid's measured score against the mesh: both sampled on one shared domain,
/// compared by the occupancy scorer. `None` when the mesh has no bounds — there is nothing
/// honest to compare then.
fn solid_score(mesh: &Mesh, solid: &Mesh) -> Option<ResidualScore> {
    let target = mesh.bounds()?;
    let solid_bounds = solid.bounds()?;
    let domain = crate::mesh::Aabb {
        min: [target.min[0].min(solid_bounds.min[0]), target.min[1].min(solid_bounds.min[1]), target.min[2].min(solid_bounds.min[2])],
        max: [target.max[0].max(solid_bounds.max[0]), target.max[1].max(solid_bounds.max[1]), target.max[2].max(solid_bounds.max[2])],
    };
    let target_field = SampleField::sample(mesh, domain, SCORE_GRID);
    let solid_field = SampleField::sample(solid, domain, SCORE_GRID);
    occupancy::score(&target_field, &solid_field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::recognize::Axis;
    use crate::synth;

    const TOL: f64 = 0.05;
    const SEGMENTS: usize = 32;

    fn circle(radius: f64) -> Vec<P2> {
        synth::faceted_ellipse(&crate::recognize::EllipseSpec { centre: [0.0, 0.0], a: radius, b: radius, angle: 0.0 }, SEGMENTS)
    }

    /// A solid of revolution built independently of the synth builder the hypothesis rebuilds
    /// with, so the tests measure detection, not self-agreement: outer and bore profiles of
    /// `(height, radius)` knots, piecewise-linear, tessellated with an unwrapped seam midpoint.
    #[allow(clippy::cast_precision_loss)] // a segment count
    fn revolved_fixture(outer: &[(f64, f64)], bore: Option<&[(f64, f64)]>) -> Mesh {
        // The seam closes bit-exactly: the angle after the last segment is the first one again.
        let angle = |k: usize| if k == SEGMENTS { 0.0 } else { 2.0 * std::f64::consts::PI * k as f64 / SEGMENTS as f64 };
        let mid = |k: usize| std::f64::consts::PI * (2 * k + 1) as f64 / SEGMENTS as f64;
        let point = |height: f64, angle: f64, radius: f64| [radius * angle.cos(), radius * angle.sin(), height];
        let orient = |tri: [[f64; 3]; 3], outward: [f64; 3]| {
            let n = crate::mesh::cross(crate::mesh::sub(tri[1], tri[0]), crate::mesh::sub(tri[2], tri[0]));
            if crate::mesh::dot(n, outward) >= 0.0 { tri } else { [tri[0], tri[2], tri[1]] }
        };
        let mut triangles: Vec<[[f64; 3]; 3]> = Vec::new();
        let wall = |triangles: &mut Vec<[[f64; 3]; 3]>, knots: &[(f64, f64)], inward: bool| {
            for pair in knots.windows(2) {
                let ((h0, r0), (h1, r1)) = (pair[0], pair[1]);
                for k in 0..SEGMENTS {
                    let (a0, a1) = (angle(k), angle(k + 1));
                    let outward = [mid(k).cos() * if inward { -1.0 } else { 1.0 }, mid(k).sin() * if inward { -1.0 } else { 1.0 }, 0.0];
                    for tri in [
                        [point(h0, a0, r0), point(h0, a1, r0), point(h1, a1, r1)],
                        [point(h0, a0, r0), point(h1, a1, r1), point(h1, a0, r1)],
                    ] {
                        triangles.push(orient(tri, outward));
                    }
                }
            }
        };
        wall(&mut triangles, outer, false);
        if let Some(bore) = bore {
            wall(&mut triangles, bore, true);
        }
        let cap = |triangles: &mut Vec<[[f64; 3]; 3]>, height: f64, up: f64, outer_r: f64, inner_r: f64| {
            let outward = [0.0, 0.0, up];
            for k in 0..SEGMENTS {
                let (a0, a1) = (angle(k), angle(k + 1));
                let tris = if inner_r > 0.0 {
                    [
                        [point(height, a0, inner_r), point(height, a1, inner_r), point(height, a1, outer_r)],
                        [point(height, a0, inner_r), point(height, a1, outer_r), point(height, a0, outer_r)],
                    ]
                    .to_vec()
                } else {
                    vec![[point(height, 0.0, 0.0), point(height, a0, outer_r), point(height, a1, outer_r)]]
                };
                for tri in tris {
                    triangles.push(orient(tri, outward));
                }
            }
        };
        let (h0, r0) = outer[0];
        let (h1, r1) = outer[outer.len() - 1];
        let bore_at = |end: usize| bore.map_or(0.0, |knots| knots[end].1);
        cap(&mut triangles, h0, -1.0, r0, bore_at(0));
        cap(&mut triangles, h1, 1.0, r1, bore_at(bore.map_or(0, |knots| knots.len() - 1)));
        Mesh::new(triangles)
    }

    /// A cone frustum from `r0` at `h0` to `r1` at `h1`.
    fn cone(r0: f64, r1: f64, h0: f64, h1: f64) -> Mesh {
        revolved_fixture(&[(h0, r0), (h1, r1)], None)
    }

    #[test]
    fn a_cylinder_is_one_constant_profile() {
        let mesh = synth::prism(&circle(5.0), &[], 20.0, [0.0; 3]);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert!((found.from - 0.0).abs() < TOL && (found.to - 20.0).abs() < TOL, "{found:?}");
        assert_eq!(found.profile.len(), 2, "one constant interval: {found:?}");
        assert!((found.profile[0].0 - 0.0).abs() < TOL && (found.profile[1].0 - 20.0).abs() < TOL, "{found:?}");
        assert!(found.profile.iter().all(|&(_, radius)| (radius - 5.0).abs() < TOL), "a constant radius line: {found:?}");
        assert!(found.bore.is_none(), "a solid disc: {found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the cylinder: {score:?}");
    }

    #[test]
    fn a_cone_is_one_sloped_profile() {
        let mesh = cone(5.0, 7.0, 0.0, 20.0);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        let slope = (found.profile[1].1 - found.profile[0].1) / (found.profile[1].0 - found.profile[0].0);
        assert!((slope - 0.1).abs() < TOL, "5→7 mm over 20 mm: {found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the cone: {score:?}");
    }

    #[test]
    fn a_stepped_shaft_is_knots_at_one_height() {
        let lower = synth::prism(&circle(5.0), &[], 10.0, [0.0; 3]);
        let upper = synth::prism(&circle(7.0), &[], 10.0, [0.0, 0.0, 10.0]);
        let mut tris = lower.triangles;
        tris.extend(upper.triangles);
        let mesh = Mesh::new(tris);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert_eq!(found.profile.len(), 4, "the step is two knots at one height: {found:?}");
        assert!((found.profile[1].0 - found.profile[2].0).abs() < 1e-9, "the step's knots share their height: {found:?}");
        assert!(
            (found.profile[0].1 - 5.0).abs() < TOL
                && (found.profile[1].1 - 5.0).abs() < TOL
                && (found.profile[2].1 - 7.0).abs() < TOL
                && (found.profile[3].1 - 7.0).abs() < TOL,
            "5 mm below the step, 7 mm above: {found:?}"
        );
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the stepped shaft: {score:?}");
    }

    #[test]
    fn a_bored_cylinder_carries_its_bore() {
        let mesh = synth::prism(&circle(5.0), std::slice::from_ref(&circle(2.0)), 20.0, [0.0; 3]);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        let bore = found.bore.clone().expect("the ring's inner circle: {found:?}");
        assert_eq!(bore.len(), 2, "{found:?}");
        assert!(bore.iter().all(|&(_, radius)| (radius - 2.0).abs() < TOL), "the ring's inner circle: {found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the tube: {score:?}");
    }

    #[test]
    fn a_cylinder_along_x_is_measured_on_its_own_axis() {
        let upright = synth::prism(&circle(5.0), &[], 20.0, [0.0; 3]);
        let lying = Mesh::new(upright.triangles.iter().map(|t| t.map(|p| [p[2], p[1], -p[0]])).collect());
        let hypotheses = revolve_hypotheses(&lying, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::X).cloned().expect("an X revolve hypothesis");
        assert!(found.profile.len() == 2 && found.profile.iter().all(|&(_, radius)| (radius - 5.0).abs() < TOL), "{found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the lying cylinder: {score:?}");
    }

    #[test]
    fn a_square_prism_is_no_revolve() {
        let mesh = synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 20.0, [0.0; 3]);
        assert!(revolve_hypotheses(&mesh, TOL).is_empty(), "no circle, no hypothesis: measurement only");
    }

    #[test]
    fn a_downward_step_keeps_its_constant_side() {
        // A step of 0.08 mm at height 5 leaves both rims as event clusters: the descending
        // candidate (5.06 → 5.0) fits the constant readings within `tol`, and when the first
        // passing candidate's slope is negative the least-slope bar must still compare by
        // magnitude — the constant line (5.0 → 5.0) wins, not a taper across the interval.
        let lower = synth::prism(&circle(5.06), &[], 5.0, [0.0; 3]);
        let upper = synth::prism(&circle(5.0), &[], 5.0, [0.0, 0.0, 5.0]);
        let mesh = Mesh::new([lower.triangles, upper.triangles].concat());
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert_eq!(found.profile.len(), 4, "the step is two knots at one height: {found:?}");
        assert!(
            (found.profile[2].1 - 5.0).abs() <= TOL && (found.profile[3].1 - 5.0).abs() <= TOL,
            "the constant 5 mm side above the step, not a taper from 5.06: {found:?}"
        );
        assert!((found.profile[0].1 - 5.06).abs() <= TOL && (found.profile[1].1 - 5.06).abs() <= TOL, "{found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the tiny-stepped shaft: {score:?}");
    }

    #[test]
    fn a_shoulder_the_bore_takes_with_the_wall_is_still_a_tube() {
        // The wall steps 5 → 10 and the bore 2 → 8 at the same height: checking every bore
        // side against every outer side compared the upper bore radius 8 with the lower outer
        // radius 5 and rejected a valid tube. The corresponding sides compare: 2 < 5 below
        // the shoulder, 8 < 10 above it.
        let outer = [(0.0, 5.0), (10.0, 5.0), (10.0, 10.0), (20.0, 10.0)];
        let bore = [(0.0, 2.0), (10.0, 2.0), (10.0, 8.0), (20.0, 8.0)];
        assert!(bore_within(&outer, &bore), "a shared shoulder keeps its wall thickness on both sides");
        let poking_above = [(0.0, 2.0), (10.0, 2.0), (10.0, 12.0), (20.0, 12.0)];
        assert!(!bore_within(&outer, &poking_above), "a bore above the upper wall is refused");
        let poking_below = [(0.0, 6.0), (10.0, 6.0), (10.0, 8.0), (20.0, 8.0)];
        assert!(!bore_within(&outer, &poking_below), "a bore above the lower wall is refused");
        // A smooth bore is checked against both sides of an outer step: 3 fits inside 5 below
        // but not inside 2 above.
        let outer_step_down = [(0.0, 5.0), (10.0, 5.0), (10.0, 2.0), (20.0, 2.0)];
        let smooth = [(0.0, 3.0), (20.0, 3.0)];
        assert!(!bore_within(&outer_step_down, &smooth), "the upper side of an outer step must check a clamped bore");
        // The whole mesh: both features' rims sit on the shared event plane, so the anchor
        // clusters must carry all four — the bore's upper rim included.
        let mesh = revolved_fixture(&outer, Some(&bore));
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        let bore_profile = found.bore.clone().expect("the tube's bore profile: {found:?}");
        assert!(
            bore_profile.iter().any(|&(_, radius)| (radius - 2.0).abs() <= TOL)
                && bore_profile.iter().any(|&(_, radius)| (radius - 8.0).abs() <= TOL),
            "the bore steps 2 → 8 with the wall: {found:?}"
        );
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the shared-shoulder tube: {score:?}");
    }

    #[test]
    fn a_many_banded_shaft_is_measured() {
        // Sixty bands of alternating 5 and 6 mm radii: every band boundary is an event whose
        // anchors are searched twice (outer profile) — with the plane index that is one binary
        // search per event, not a mesh scan per anchor. The measured profile carries both
        // knots of each of the sixty steps.
        let band_radius = |band: i32| if band % 2 == 0 { 5.0 } else { 6.0 };
        let mut knots = vec![(0.0, band_radius(0))];
        for band in 1..60 {
            knots.push((f64::from(band), band_radius(band - 1)));
            knots.push((f64::from(band), band_radius(band)));
        }
        knots.push((60.0, band_radius(59)));
        let mesh = revolved_fixture(&knots, None);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert_eq!(found.profile.len(), 120, "every band boundary is two knots: {found:?}");
        assert!(
            found.profile.iter().all(|&(_, radius)| (radius - 5.0).abs() <= TOL || (radius - 6.0).abs() <= TOL),
            "the radii alternate 5 and 6 mm: {found:?}"
        );
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the banded shaft: {score:?}");
    }

    #[test]
    fn the_measurements_are_deterministic() {
        let mesh = cone(5.0, 7.0, 0.0, 20.0);
        assert_eq!(revolve_hypotheses(&mesh, TOL), revolve_hypotheses(&mesh, TOL));
    }

    #[test]
    fn a_slowly_drifting_centre_never_spans_one_run() {
        // Centres advancing 0.02 mm per level stay within `tol` of their predecessor but not
        // of the run's fixed reference centre: comparing against the previous level only
        // would let one run accumulate an arbitrary displacement (0.02 × 400 = 8 mm) while
        // the rebuild keeps revolving around the first centre.
        let scan: Vec<Section> = (0..401)
            .map(|k| {
                let drift = 0.02 * f64::from(k);
                let loops = vec![circle(5.0).iter().map(|point| [point[0] + drift, point[1]]).collect()];
                Section { axis: Axis::Z, height: f64::from(k), loops, at_event: false, open: false, discontinuous: false }
            })
            .collect();
        let runs = circular_runs(&scan, TOL);
        assert!(runs.len() > 100, "a drifting loft is many small runs, not one: {} runs", runs.len());
        for (_, _, levels) in &runs {
            let first = levels[0].outer.0;
            assert!(
                levels.iter().all(|level| (level.outer.0[0] - first[0]).abs() <= TOL && (level.outer.0[1] - first[1]).abs() <= TOL),
                "no run may drift past the tolerance: {levels:?}"
            );
        }
    }

    #[test]
    fn an_ellipse_within_the_fitters_tolerance_is_refused() {
        // The fitter's own tolerance is a percentage of the loop's extent: an ellipse of
        // semiaxes 5 and 4.95 mm fits as one circle with a 0.0257 mm residual, far above a
        // caller's 0.001 mm threshold. The caller's threshold is the evidence.
        let ellipse: Vec<P2> = (0..32)
            .map(|k| {
                let angle = 2.0 * std::f64::consts::PI * f64::from(k) / 32.0;
                [5.0 * angle.cos(), 4.95 * angle.sin()]
            })
            .collect();
        assert!(circle_of(&ellipse, 0.001).is_none(), "a 0.0257 mm residual is not a circle at 0.001 mm");
        assert!(circle_of(&circle(5.0), 0.001).is_some(), "a true circle meets the strict threshold");
    }

    #[test]
    fn a_large_faceted_cylinder_keeps_its_rim_radius() {
        // An intermediate section of a tessellated cylinder carries the polygon's rim vertices
        // and the wall triangles' diagonal intersections on the chords: fitting all of them
        // biased a radius-25, 32-facet cylinder's reading to ≈ 24.94 and refused it at
        // `tol = 0.05`. The chord intersections collapse; the rim radius is measured.
        let mesh = synth::prism(&circle(25.0), &[], 20.0, [0.0; 3]);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert!(
            found.profile.iter().all(|&(_, radius)| (radius - 25.0).abs() <= TOL),
            "the rim radius, not the chord-biased fit: {found:?}"
        );
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the large cylinder: {score:?}");
    }

    #[test]
    fn events_closer_than_tol_keep_their_own_anchors() {
        // Events 0 and 0.02 mm are closer than `tol`: a `tol`-wide window around each pools
        // both rims' radii into each event's candidates, and the profile comes back with the
        // taper reversed (0, 10) → (0.02, 5). Anchors belong to their own event plane.
        let mesh = revolved_fixture(&[(0.0, 5.0), (0.02, 10.0), (20.0, 10.0)], None);
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert_eq!(found.profile.len(), 3, "one taper, then one constant interval: {found:?}");
        assert!(
            (found.profile[0].1 - 5.0).abs() <= TOL && (found.profile[1].1 - 10.0).abs() <= TOL && (found.profile[2].1 - 10.0).abs() <= TOL,
            "the taper rises 5 → 10 at its own event: {found:?}"
        );
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the shouldered solid: {score:?}");
    }

    #[test]
    fn a_wandering_centre_splits_the_run() {
        // Two cylinders that revolve around different axes: keeping them in one run
        // measures every radius against the first centre and loses both portions. The portions
        // sit at disjoint heights so no shared event plane pollutes the other's clusters; each
        // rebuild is scored against the whole two-part mesh, so the score is evidence of the
        // portion, not a whole-mesh IoU.
        let lower = synth::prism(&circle(5.0), &[], 10.0, [0.0; 3]);
        let upper = synth::prism(&circle(5.0), &[], 10.0, [10.0, 0.0, 12.0]);
        let mesh = Mesh::new([lower.triangles, upper.triangles].concat());
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found: Vec<&RevolveHypothesis> = hypotheses.iter().filter(|h| h.axis == Axis::Z).collect();
        assert_eq!(found.len(), 2, "two portions, not one wandering revolve: {hypotheses:?}");
        let centres: Vec<P2> = found.iter().map(|h| h.center).collect();
        assert!(
            centres.iter().any(|c| c[0].abs() <= TOL && c[1].abs() <= TOL)
                && centres.iter().any(|c| (c[0] - 10.0).abs() <= TOL && c[1].abs() <= TOL),
            "each portion revolves around its own axis: {hypotheses:?}"
        );
        for hypothesis in found {
            assert!(
                hypothesis.profile.iter().all(|&(_, radius)| (radius - 5.0).abs() <= TOL),
                "each portion is a constant 5 mm revolve: {hypothesis:?}"
            );
            assert!(hypothesis.score.is_some(), "each portion's rebuild is scored: {hypothesis:?}");
        }
    }

    #[test]
    fn an_off_axis_bore_is_no_revolve() {
        // A bore must be coaxial with its outer circle on every level, including the first,
        // where no run history can check it.
        let mut hole = circle(2.0);
        for point in &mut hole {
            point[0] += 2.0;
            point[1] += 1.0;
        }
        let mesh = synth::prism(&circle(5.0), &[hole], 20.0, [0.0; 3]);
        assert!(
            !revolve_hypotheses(&mesh, TOL).iter().any(|h| h.axis == Axis::Z),
            "an off-axis bore is refused, never guessed: {:?}",
            revolve_hypotheses(&mesh, TOL)
        );
    }

    #[test]
    fn a_discontinuous_sample_splits_the_run() {
        // A sample whose events the level budget discarded vouches for nothing around it: the
        // run must end there, as a track already does, instead of bridging an unknown gap.
        let section = |height: f64, discontinuous: bool| Section {
            axis: Axis::Z,
            height,
            loops: vec![circle(5.0)],
            at_event: false,
            open: false,
            discontinuous,
        };
        let scan = vec![section(0.0, false), section(5.0, false), section(10.0, true), section(15.0, false), section(20.0, false)];
        let runs = circular_runs(&scan, TOL);
        assert_eq!(runs.len(), 2, "an unknown interval is not measured continuity: {runs:?}");
    }

    #[test]
    fn bore_radii_are_compared_at_matching_heights() {
        // The outer wall steps at 5, 10 and 15 mm while the bore steps at 15 mm: pairing knots
        // per index compares the outer knot (10, 7) with the bore knot (15, 8) and rejects a
        // valid tube; the profiles must be compared at their common heights instead.
        let outer = [(0.0, 5.0), (5.0, 6.0), (10.0, 7.0), (15.0, 10.0), (25.0, 10.0)];
        let bore = [(0.0, 2.0), (15.0, 2.0), (15.0, 8.0), (25.0, 8.0)];
        assert!(bore_within(&outer, &bore), "the bore is strictly inside at every height");
        let poking = [(0.0, 2.0), (15.0, 2.0), (15.0, 8.0), (25.0, 12.0)];
        assert!(!bore_within(&outer, &poking), "a bore above the outer wall is refused");
    }

    #[test]
    fn a_bore_stepping_apart_from_the_outer_wall_is_still_a_tube() {
        let outer = [(0.0, 5.0), (5.0, 6.0), (10.0, 7.0), (15.0, 10.0), (25.0, 10.0)];
        let bore = [(0.0, 2.0), (15.0, 2.0), (15.0, 8.0), (25.0, 8.0)];
        let mesh = revolved_fixture(&outer, Some(&bore));
        let hypotheses = revolve_hypotheses(&mesh, TOL);
        let found = hypotheses.iter().find(|h| h.axis == Axis::Z).cloned().expect("a Z revolve hypothesis");
        assert!(found.bore.is_some(), "the tube's bore profile: {found:?}");
        let score = found.score.expect("a scored rebuild");
        assert!(score.iou.expect("material") > 0.9, "the rebuild is the tube: {score:?}");
    }
}
