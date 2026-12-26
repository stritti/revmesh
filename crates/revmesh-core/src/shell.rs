//! Shell detection and shell hypotheses (RM-027, RM-049): a hollow part is an outer boundary
//! whose cavity walls are the outer walls offset inwards by one constant thickness.
//!
//! Two layers, both measurement only:
//!
//! * **Detection** (RM-027): `classify_shell` works on the axis-aligned plane regions of the
//!   surface IR. Per axis the walls are sorted along it; a side of the axis is *closed* when
//!   its outermost wall faces outwards and the next wall faces back into the cavity (and is not
//!   the opposite outer wall) — the gap between them is a wall thickness. A shell needs closed
//!   sides on at least two axes and every closed side within `tol` of one thickness; any
//!   disagreeing side refuses. Openings are the cavity regions' edges that border a
//!   non-cavity region — where the cavity meets the outside.
//! * **Hypotheses** (RM-049): `shell_hypotheses` re-measures the same part event-aware — from
//!   the adaptive direct sections, not rastered plane regions — and states it as a typed,
//!   editable plan: the outer profile, the cavity, the measured thickness, which ends are open,
//!   and the equivalent plan of extrusion proposals (a floor plate per closed end plus the
//!   ring) the host can rebuild as a shell or as the given extrusions. Every claim is measured
//!   evidence: the cavity must be the outline's constant-offset inset, the plan's profiles must
//!   repeat per level, and the plan's assembly is scored against the mesh by the occupancy
//!   scorer — never accepted by it. `thin_walls` lists the walls a caller's floor refuses: a
//!   constant-offset wall thinner than the floor is negative evidence, not a shell.
//!
//! Neither layer rewrites a design or decides an outcome: without a staged host rebuild the
//! outcome contract counts a hypothesis `unchecked` (roadmap 12.4).

use std::collections::{BTreeMap, BTreeSet};

use crate::geom2d::P2;
use crate::mesh::Mesh;
use crate::occupancy::ResidualScore;
use crate::recognize::Axis;
use crate::search::{self, Proposal};
use crate::sections::{self, Section, Track};
use crate::surface::{Facet, SurfaceRegion, corner_key, plane_regions};

/// A normal counts as axis-aligned when its axis component is within this of ±1 (the plane
/// regions' normal grid is 1e-3, so a tilted wall never qualifies).
const AXIS_ALIGNED: f64 = 1.0 - 1e-3;

/// A detected shell: one constant wall thickness and the openings' boundary corner count.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellInfo {
    /// The wall thickness in mm (the mean of all closed sides' gaps).
    pub thickness: f64,
    /// Distinct corners on the cavity edges that border the outside (0 for a closed cavity).
    pub opening_corners: usize,
}

/// One axis-aligned wall: its coordinate along the axis, the side its normal faces (-1 or +1)
/// and its region index.
#[derive(Debug, Clone, Copy)]
struct Wall {
    coord: f64,
    facing: i8,
    region: usize,
}

/// The axis-aligned walls of `regions`, grouped per axis (0 = x, 1 = y, 2 = z) and sorted along
/// it (ties by facing, then region — deterministic).
fn walls_per_axis(regions: &[SurfaceRegion]) -> [Vec<Wall>; 3] {
    let mut per_axis: [Vec<Wall>; 3] = Default::default();
    for (region, r) in regions.iter().enumerate() {
        let SurfaceRegion::Plane { normal, offset, .. } = r else { continue };
        let Some(axis) = (0..3).find(|&a| normal[a].abs() >= AXIS_ALIGNED) else { continue };
        let facing: i8 = if normal[axis] > 0.0 { 1 } else { -1 };
        // offset = dot(n, p) = facing * coordinate for an axis-aligned normal.
        per_axis[axis].push(Wall { coord: offset * f64::from(facing), facing, region });
    }
    for walls in &mut per_axis {
        walls.sort_by(|a, b| a.coord.total_cmp(&b.coord).then(a.facing.cmp(&b.facing)).then(a.region.cmp(&b.region)));
    }
    per_axis
}

/// The closed sides of one axis as `(gap, cavity wall region)`: low side when the first wall
/// faces down the axis and the second faces up, high side mirrored; the cavity wall must not be
/// the opposite outer wall.
fn closed_sides(walls: &[Wall]) -> Vec<(f64, usize)> {
    let n = walls.len();
    let mut sides = Vec::new();
    if n < 3 {
        return sides;
    }
    let (o0, i0) = (walls[0], walls[1]);
    if o0.facing < 0 && i0.facing > 0 {
        sides.push((i0.coord - o0.coord, i0.region));
    }
    let (i1, o1) = (walls[n - 2], walls[n - 1]);
    if o1.facing > 0 && i1.facing < 0 {
        sides.push((o1.coord - i1.coord, i1.region));
    }
    sides
}

/// Distinct corners on the edges of `cavity` regions whose neighbouring facet across the edge
/// lies in no cavity region.
fn opening_corners(facets: &[Facet], regions: &[SurfaceRegion], cavity: &BTreeSet<usize>) -> usize {
    let mut region_of: Vec<Option<usize>> = vec![None; facets.len()];
    for (ri, r) in regions.iter().enumerate() {
        for &f in r.facets() {
            region_of[f] = Some(ri);
        }
    }
    let in_cavity = |f: usize| region_of[f].is_some_and(|r| cavity.contains(&r));
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = BTreeMap::new();
    for (f, (tri, _)) in facets.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (corner_key(tri[k]), corner_key(tri[(k + 1) % 3]));
            edges.entry(if a <= b { (a, b) } else { (b, a) }).or_default().push(f);
        }
    }
    let mut corners: BTreeSet<[i64; 3]> = BTreeSet::new();
    for ((a, b), fs) in &edges {
        if fs.iter().any(|&f| in_cavity(f)) && fs.iter().any(|&f| !in_cavity(f)) {
            corners.insert(*a);
            corners.insert(*b);
        }
    }
    corners.len()
}

/// Whether the plane regions of `facets` form a shell of one constant wall thickness (within
/// `tol`), with the corners of its openings. `None` when fewer than two axes have a closed side
/// or when any closed side disagrees with the others.
#[must_use]
pub fn classify_shell(facets: &[Facet], tol: f64) -> Option<ShellInfo> {
    let regions = plane_regions(facets, tol);
    let axes = walls_per_axis(&regions);
    let mut gaps: Vec<f64> = Vec::new();
    let mut cavity: BTreeSet<usize> = BTreeSet::new();
    let mut closed_axes = 0;
    for walls in &axes {
        let sides = closed_sides(walls);
        if !sides.is_empty() {
            closed_axes += 1;
        }
        for (gap, region) in sides {
            gaps.push(gap);
            cavity.insert(region);
        }
    }
    if closed_axes < 2 {
        return None;
    }
    let (lo, hi) = gaps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &g| (lo.min(g), hi.max(g)));
    if lo <= tol || hi - lo > tol {
        return None; // a zero-thickness side, or the offsets disagree: no constant-thickness shell
    }
    #[allow(clippy::cast_precision_loss)] // at most six sides
    let thickness = gaps.iter().sum::<f64>() / gaps.len() as f64;
    Some(ShellInfo { thickness, opening_corners: opening_corners(facets, &regions, &cavity) })
}

/// A typed shell hypothesis (RM-049): one hollow interval measured event-aware, with the
/// equivalent editable plan the host can rebuild — a shell of the measured thickness, or the
/// plan's extrusions as they stand. Measurement only: the plan's assembly score is evidence,
/// never acceptance; without a staged host rebuild the outcome contract counts it `unchecked`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellHypothesis {
    /// The axis the cavity runs along.
    pub axis: Axis,
    /// The material interval's first event, in millimetres along the axis.
    pub from: f64,
    /// The material interval's last event, in millimetres along the axis.
    pub to: f64,
    /// The measured wall thickness: the constant offset between the outline and the cavity.
    pub thickness: f64,
    /// Whether each end is open (`[low, high]`): the cavity reaches the material's end there,
    /// so the plan has no floor plate on that side.
    pub open: [bool; 2],
    /// The equivalent editable plan: one floor plate per closed end plus the ring, every piece
    /// a typed extrusion proposal with its own per-level evidence.
    pub plan: Vec<Proposal>,
    /// The plan's measured assembly score against the mesh, `None` when the plan is empty.
    pub score: Option<ResidualScore>,
}

/// A wall the floor refuses (RM-049): a constant-offset wall thinner than the caller's floor —
/// negative evidence why no shell hypothesis forms there, never silently dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThinWall {
    /// The axis the wall pairs were measured along.
    pub axis: Axis,
    /// The material interval's first event, in millimetres along the axis.
    pub from: f64,
    /// The material interval's last event, in millimetres along the axis.
    pub to: f64,
    /// The measured wall thickness — below the floor the caller passed.
    pub thickness: f64,
}

/// The shell hypotheses of `mesh` (see the module docs): every stable section track whose single
/// cavity is its outline's constant-offset inset within `tol`, with wall thickness at least
/// `floor`. Deterministic and bounded: the adaptive section scan and the occupancy scorer's
/// budgets bound the cost. Every hypothesis is measured evidence, never an acceptance.
#[must_use]
pub fn shell_hypotheses(mesh: &Mesh, floor: f64, tol: f64) -> Vec<ShellHypothesis> {
    scan_shells(mesh, floor, tol).hypotheses
}

/// The thin walls of `mesh` (see the module docs): every stable section track whose cavity is a
/// constant-offset inset of its outline within `tol`, but thinner than `floor` — negative
/// evidence, stated instead of a shell hypothesis.
#[must_use]
pub fn thin_walls(mesh: &Mesh, floor: f64, tol: f64) -> Vec<ThinWall> {
    scan_shells(mesh, floor, tol).thin
}

/// Both shell measurements at once, as the two public readers share the section scan.
struct ShellScan {
    hypotheses: Vec<ShellHypothesis>,
    thin: Vec<ThinWall>,
}

fn scan_shells(mesh: &Mesh, floor: f64, tol: f64) -> ShellScan {
    let mut hypotheses = Vec::new();
    let mut thin = Vec::new();
    for axis in Axis::ALL {
        let scan = sections::levels(mesh, axis);
        let events = sections::events(mesh, axis);
        for track in sections::track(&scan) {
            let Some(middle) = track.sections.get(track.sections.len() / 2) else { continue };
            let Some((outline, holes)) = search::profile_parts(&middle.loops) else { continue };
            // One cavity, and it is empty: an island inside the cavity is material the shell
            // does not explain — the cavity is not the outline's offset then.
            if holes.len() != 1 {
                continue;
            }
            let cavity = &holes[0];
            let island = middle
                .loops
                .iter()
                .any(|l| !same_loop(l, &outline) && !same_loop(l, cavity) && l.iter().all(|&p| search::winding_inside(p, cavity)));
            if island {
                continue;
            }
            // The cavity must be the outline's constant-offset inset: every non-corner-adjacent
            // sample of either boundary sits one thickness from the other, within tol.
            let Some(thickness) = constant_offset(&outline, cavity, tol) else { continue };
            // The material interval is the track's own contiguous region: the run of scan levels
            // around the middle that carry the outline profile, bounded by the events that carry
            // them. A gap or an unstitchable level breaks the run — two identical tubes
            // separated along the axis are two shells, never one interval spanning the gap.
            let has_outline = |s: &Section| !s.open && s.loops.iter().any(|l| same_loop(l, &outline));
            let Some(mid) = scan.iter().position(|s| (s.height - middle.height).abs() <= f64::EPSILON) else { continue };
            if !has_outline(&scan[mid]) {
                continue;
            }
            let mut lo = mid;
            while lo > 0 && has_outline(&scan[lo - 1]) {
                lo -= 1;
            }
            let mut hi = mid;
            while hi + 1 < scan.len() && has_outline(&scan[hi + 1]) {
                hi += 1;
            }
            let region = &scan[lo..=hi];
            let (from, to) = search::bounded_interval(&events, region[0].height, region[region.len() - 1].height);
            if to <= from {
                continue;
            }
            if thickness < floor {
                thin.push(ThinWall { axis, from, to, thickness });
                continue;
            }
            // The cavity interval: the levels of the same region whose profile carries the
            // cavity loop — matched by geometric identity, not area: a near-miss outline (a
            // 996x996 cavity in a 1000x1000 outline) is the outline, never the cavity. Bounded
            // by the events that carry them — event-aware, so a sampled middle stands for the
            // whole event-bounded interval.
            let has_cavity = |s: &Section| !s.open && s.loops.iter().any(|l| same_loop(l, cavity));
            let cavity_heights: Vec<f64> = region.iter().filter(|s| has_cavity(s)).map(|s| s.height).collect();
            if cavity_heights.is_empty() {
                continue;
            }
            let cavity_from = events.iter().rev().find(|&&e| e <= cavity_heights[0]).copied().unwrap_or(cavity_heights[0]);
            let cavity_to = events
                .iter()
                .find(|&&e| e >= cavity_heights[cavity_heights.len() - 1])
                .copied()
                .unwrap_or(cavity_heights[cavity_heights.len() - 1]);
            if cavity_to <= cavity_from {
                continue;
            }
            let Some(planned) = plan_hypothesis(mesh, axis, region, &outline, cavity, from, to, cavity_from, cavity_to, thickness, tol)
            else {
                continue;
            };
            hypotheses.push(planned);
        }
    }
    ShellScan { hypotheses, thin }
}

/// Builds the hypothesis's equivalent plan and gates it on measured evidence: a floor plate per
/// closed end plus the ring, every piece's profile checked per level over the scan levels it
/// covers — a plan piece whose profile does not repeat is a mismatched interval, and the
/// hypothesis is refused. `None` when any piece has no level to measure or fails the check.
#[allow(clippy::too_many_arguments)]
fn plan_hypothesis(
    mesh: &Mesh,
    axis: Axis,
    scan: &[Section],
    outline: &[P2],
    cavity: &[P2],
    from: f64,
    to: f64,
    cavity_from: f64,
    cavity_to: f64,
    thickness: f64,
    tol: f64,
) -> Option<ShellHypothesis> {
    let has_cavity = |s: &Section| !s.open && s.loops.iter().any(|l| same_loop(l, cavity));
    let has_outline = |s: &Section| !s.open && s.loops.iter().any(|l| same_loop(l, outline));
    let plate = |s: &Section| has_outline(s) && !has_cavity(s);
    let piece = |lo: f64, hi: f64, keep: &dyn Fn(&Section) -> bool, holes: Vec<Vec<P2>>| -> Option<Proposal> {
        let per_level = sub_check(scan, lo, hi, keep)?;
        let proposal = Proposal { axis, from: lo, to: hi, outline: outline.to_vec(), holes, per_level };
        (proposal.worst_level() >= search::MIN_TRACK_IOU).then_some(proposal)
    };
    let open_low = cavity_from - from <= tol;
    let open_high = to - cavity_to <= tol;
    let mut plan = Vec::new();
    if !open_low {
        plan.push(piece(from, cavity_from, &plate, vec![])?);
    }
    plan.push(piece(cavity_from, cavity_to, &has_cavity, vec![cavity.to_vec()])?);
    if !open_high {
        plan.push(piece(cavity_to, to, &plate, vec![])?);
    }
    let score = search::assembly_score(mesh, &plan, &mut crate::budget::Budget::unlimited());
    Some(ShellHypothesis { axis, from, to, thickness, open: [open_low, open_high], plan, score })
}

/// The per-level extrusion check of one plan piece: the scan sections in `[lo, hi]` that `keep`
/// matches, as a track of their own. Every level strictly inside the interval must match — a
/// gap or a mismatched profile inside a piece is refused, never silently dropped from its
/// evidence (the boundary events may legitimately show the neighbouring piece's profile, so
/// only they are exempt). `None` when no level matches or an interior level disagrees — an
/// unmeasured piece is an unproposed one, never a guessed profile.
fn sub_check(scan: &[Section], lo: f64, hi: f64, keep: &dyn Fn(&Section) -> bool) -> Option<Vec<(f64, f64)>> {
    if scan.iter().any(|s| s.height > lo + 1e-9 && s.height < hi - 1e-9 && !keep(s)) {
        return None;
    }
    let sections: Vec<Section> = scan.iter().filter(|s| s.height >= lo - 1e-9 && s.height <= hi + 1e-9 && keep(s)).cloned().collect();
    if sections.is_empty() {
        return None;
    }
    let from = sections.first().map(|s| s.height)?;
    let to = sections.last().map(|s| s.height)?;
    sections::extrusion_check(&Track { from, to, sections })
}

/// Whether two loops are the same geometry: their micrometre-rounded corner sets, sorted, are
/// equal. The stitching's traversal order and winding are artefacts; the coordinates are not —
/// and an area tolerance cannot tell a 996x996 cavity from its 1000x1000 outline (0.8% apart),
/// so the shell layers match profiles by identity, never by area.
fn same_loop(a: &[P2], b: &[P2]) -> bool {
    loop_signature(a) == loop_signature(b)
}

/// A loop's canonical signature: its corners micrometre-rounded, collinear points dropped and
/// the rest sorted — order and winding dropped, geometry kept. The collinear points must go:
/// the wall triangulations' diagonals cross each cut plane at a height-dependent point, so the
/// same straight wall stitches to different point sets at different levels.
fn loop_signature(ring: &[P2]) -> Vec<[i64; 2]> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let mut rounded: Vec<[i64; 2]> = ring.iter().map(|p| [(p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64]).collect();
    while rounded.len() > 1 && rounded[0] == rounded[rounded.len() - 1] {
        rounded.pop();
    }
    rounded.dedup();
    let mut corners = Vec::new();
    for k in 0..rounded.len() {
        let n = rounded.len();
        let (a, b, c) = (rounded[(k + n - 1) % n], rounded[k], rounded[(k + 1) % n]);
        let (first, second) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let cross = first[0] * second[1] - first[1] * second[0];
        let dot = first[0] * second[0] + first[1] * second[1];
        if cross != 0 || dot < 0 {
            corners.push(b);
        }
    }
    corners.sort_unstable();
    corners
}

/// The constant offset between an outline and its cavity: every sample of either boundary
/// whose perpendicular foot lies inside an edge of the other sits within `tol` of one
/// thickness. Samples whose foot falls outside every opposing edge are corner-adjacent —
/// their nearest point is the other boundary's corner, at the diagonal (`t·√2`) of a true
/// inset — and are skipped, not measured. `None` when the offsets disagree, a side has no
/// measurable sample, or the thickness is zero — a cavity that is not a uniform inset of its
/// outline is not a shell.
fn constant_offset(outline: &[P2], cavity: &[P2], tol: f64) -> Option<f64> {
    let cavity_side: Vec<f64> = edge_samples(cavity).iter().filter_map(|p| boundary_distance(*p, outline)).collect();
    let outline_side: Vec<f64> = edge_samples(outline).iter().filter_map(|p| boundary_distance(*p, cavity)).collect();
    if cavity_side.is_empty() || outline_side.is_empty() {
        return None;
    }
    let mut distances = cavity_side;
    distances.extend(outline_side);
    let (lo, hi) = distances.iter().fold((f64::INFINITY, 0.0_f64), |(lo, hi), &d| (lo.min(d), hi.max(d)));
    if hi - lo > tol || hi <= 0.0 {
        return None;
    }
    Some(distances.iter().sum::<f64>() / distances.len() as f64)
}

/// Interior samples of the closed `ring`'s edges: the quarter, half and three-quarter points of
/// every edge — never the corners, which an offset pair shares only diagonally.
fn edge_samples(ring: &[P2]) -> Vec<P2> {
    let n = ring.len();
    (0..n)
        .flat_map(|k| {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            [0.25, 0.5, 0.75].map(move |t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
        })
        .collect()
}

/// The perpendicular distance from `p` to the closed `ring`'s boundary, counting only edges
/// whose projection of `p` falls strictly inside the edge: `None` when no edge accepts the
/// foot, because `p` then faces a corner and its nearest boundary point is the corner itself —
/// the diagonal of a true offset, never its thickness.
fn boundary_distance(point: P2, ring: &[P2]) -> Option<f64> {
    (0..ring.len())
        .filter_map(|k| {
            let (start, end) = (ring[k], ring[(k + 1) % ring.len()]);
            let delta = [end[0] - start[0], end[1] - start[1]];
            let length = delta[0] * delta[0] + delta[1] * delta[1];
            if length <= 0.0 {
                return None;
            }
            let share = ((point[0] - start[0]) * delta[0] + (point[1] - start[1]) * delta[1]) / length;
            if share <= 0.0 || share >= 1.0 {
                return None;
            }
            let foot = [start[0] + share * delta[0], start[1] + share * delta[1]];
            Some(((point[0] - foot[0]) * (point[0] - foot[0]) + (point[1] - foot[1]) * (point[1] - foot[1])).sqrt())
        })
        .fold(None::<f64>, |best, d| Some(best.map_or(d, |b| b.min(d))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Mesh, Vec3};
    use crate::surface::facets;
    use crate::synth::prism;

    const TOL: f64 = 0.05;

    fn rect(w: f64, h: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    /// The outer box 40x30x20 with a closed cavity of `size` at `at` (inverted normals).
    fn hollow_mesh(size: Vec3, at: Vec3) -> Mesh {
        let outer = prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3]);
        let inner = prism(&rect(size[0], size[1]), &[], size[2], at);
        let mut tris = outer.triangles;
        tris.extend(inner.triangles.iter().map(|t| [t[0], t[2], t[1]]));
        Mesh::new(tris)
    }

    /// `box_with_cavity`'s mesh as facets.
    fn box_with_cavity(size: Vec3, at: Vec3) -> Vec<Facet> {
        facets(&hollow_mesh(size, at))
    }

    /// A tray: floor 2 mm, walls 2 mm, open at the top — a 2 mm plate whose top keeps only the
    /// cavity floor, under a ring whose bottom (inside the solid) is dropped: one closed solid.
    fn tray_mesh() -> Mesh {
        let at_z2 = |t: &[Vec3; 3]| t.iter().all(|p| (p[2] - 2.0).abs() < 1e-9);
        let inner = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let plate = prism(&rect(40.0, 30.0), &[], 2.0, [0.0; 3]);
        let floor = prism(&inner, &[], 2.0, [0.0; 3]);
        let ring = prism(&rect(40.0, 30.0), std::slice::from_ref(&inner), 18.0, [0.0, 0.0, 2.0]);
        let mut tris: Vec<_> = plate.triangles.into_iter().filter(|t| !at_z2(t)).collect();
        tris.extend(floor.triangles.into_iter().filter(|t| at_z2(t)));
        tris.extend(ring.triangles.into_iter().filter(|t| !at_z2(t)));
        Mesh::new(tris)
    }

    /// `tray_mesh` as facets.
    fn open_tray() -> Vec<Facet> {
        facets(&tray_mesh())
    }

    #[test]
    fn a_hollow_box_is_a_closed_shell() {
        let shell = classify_shell(&box_with_cavity([36.0, 26.0, 16.0], [2.0; 3]), TOL).expect("a hollow box is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 0, "a closed cavity has no opening");
    }

    #[test]
    fn a_solid_box_is_no_shell() {
        assert_eq!(classify_shell(&facets(&prism(&rect(40.0, 30.0), &[], 20.0, [0.0; 3])), TOL), None);
    }

    #[test]
    fn inconsistent_wall_thickness_is_no_shell() {
        // Wall 2 in x/y, 1 in z: no consistent offset.
        assert_eq!(classify_shell(&box_with_cavity([36.0, 26.0, 18.0], [2.0, 2.0, 1.0]), TOL), None);
    }

    #[test]
    fn an_open_tube_is_a_shell_with_its_openings() {
        // 40x30 tube, wall 2, open at both ends: x and y closed, z open; 4 + 4 rim corners.
        let hole = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let shell = classify_shell(&facets(&prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3])), TOL).expect("a tube is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 8, "both rims are openings");
    }

    #[test]
    fn an_open_tray_is_a_shell_open_at_the_top() {
        let shell = classify_shell(&open_tray(), TOL).expect("a tray is a shell");
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.opening_corners, 4, "only the top rim is an opening");
    }

    #[test]
    fn a_block_with_a_deep_slot_is_no_shell() {
        // Slot walls 10 thick in x, but the slot floor leaves 25 in y: offsets disagree.
        let u = [[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [20.0, 30.0], [20.0, 25.0], [10.0, 25.0], [10.0, 30.0], [0.0, 30.0]];
        assert_eq!(classify_shell(&facets(&prism(&u, &[], 20.0, [0.0; 3])), TOL), None);
    }

    #[test]
    fn walls_on_one_axis_only_are_no_shell() {
        // An H-profile slab: the x walls pair up, but no other axis has a closed side.
        let h = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 14.0],
            [28.0, 14.0],
            [28.0, 0.0],
            [30.0, 0.0],
            [30.0, 30.0],
            [28.0, 30.0],
            [28.0, 16.0],
            [2.0, 16.0],
            [2.0, 30.0],
            [0.0, 30.0],
        ];
        assert_eq!(classify_shell(&facets(&prism(&h, &[], 20.0, [0.0; 3])), TOL), None);
    }

    /// A hypothesis along `axis`, or a panic with all of them for the assertion message.
    fn along_axis(hypotheses: &[ShellHypothesis], axis: Axis) -> ShellHypothesis {
        hypotheses.iter().find(|h| h.axis == axis).cloned().expect("a hypothesis along the axis")
    }

    #[test]
    fn a_hollow_box_measures_a_closed_shell_hypothesis() {
        let mesh = hollow_mesh([36.0, 26.0, 16.0], [2.0; 3]);
        let hypotheses = shell_hypotheses(&mesh, 1.0, TOL);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.open, [false, false], "the closed box's cavity has a floor and a lid: {shell:?}");
        assert_eq!(shell.plan.len(), 3, "floor, ring, lid: {shell:?}");
        assert!((shell.plan[0].to - 2.0).abs() < TOL && (shell.plan[2].from - 18.0).abs() < TOL, "{shell:?}");
        let score = shell.score.expect("an assembled plan to score");
        assert!(score.iou.expect("material") > 0.9, "the plan explains the hollow box: {score:?}");
    }

    #[test]
    fn an_open_tube_is_an_open_shell_hypothesis() {
        let hole = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let mesh = prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3]);
        let hypotheses = shell_hypotheses(&mesh, 1.0, TOL);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.open, [true, true], "both ends are open: {shell:?}");
        assert_eq!(shell.plan.len(), 1, "the ring alone explains the tube: {shell:?}");
        assert_eq!(shell.plan[0].holes.len(), 1, "the cavity is the ring proposal's hole");
        let score = shell.score.expect("an assembled plan to score");
        assert!(score.iou.expect("material") > 0.9, "the plan explains the tube: {score:?}");
    }

    #[test]
    fn an_open_tray_is_a_shell_with_one_floor() {
        let hypotheses = shell_hypotheses(&tray_mesh(), 1.0, TOL);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.open, [false, true], "a floor below, open above: {shell:?}");
        assert_eq!(shell.plan.len(), 2, "floor and ring: {shell:?}");
        assert!((shell.plan[0].to - 2.0).abs() < TOL && (shell.plan[1].from - 2.0).abs() < TOL, "{shell:?}");
        let score = shell.score.expect("an assembled plan to score");
        assert!(score.iou.expect("material") > 0.9, "the plan explains the tray: {score:?}");
    }

    #[test]
    fn a_thin_walled_box_is_negative_evidence_not_a_hypothesis() {
        // Walls 0.4 mm — a constant offset, but below the 1 mm floor.
        let hole = vec![[0.4, 0.4], [39.6, 0.4], [39.6, 29.6], [0.4, 29.6]];
        let mesh = prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3]);
        assert!(shell_hypotheses(&mesh, 1.0, TOL).is_empty(), "no hypothesis below the floor");
        let thin = thin_walls(&mesh, 1.0, TOL);
        assert!(!thin.is_empty(), "the thin wall is stated, not dropped");
        assert!(thin.iter().any(|w| w.axis == Axis::Z && (w.thickness - 0.4).abs() < TOL), "the 0.4 mm wall is measured: {thin:?}");
    }

    #[test]
    fn an_uneven_cavity_is_no_shell() {
        // The cavity is inset 2 in x but 4 in y: no constant offset.
        let hole = vec![[2.0, 4.0], [38.0, 4.0], [38.0, 26.0], [2.0, 26.0]];
        let mesh = prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3]);
        assert!(shell_hypotheses(&mesh, 1.0, TOL).is_empty(), "no hypothesis without a constant offset");
        assert!(thin_walls(&mesh, 1.0, TOL).is_empty(), "an uneven cavity is not a thin wall either");
    }

    #[test]
    fn an_offset_octagon_shell_is_measured() {
        // Regular octagons are a constant-offset pair the axis-aligned plane detector cannot
        // see: the walls are flat but not axis-aligned. The inner octagon keeps every edge
        // 2 mm from the outer's.
        let octagon = |radius: f64| {
            (0..8)
                .map(|k| {
                    let a = f64::from(k) * std::f64::consts::PI / 4.0;
                    [radius * a.cos(), radius * a.sin()]
                })
                .collect::<Vec<P2>>()
        };
        let inner_radius = 20.0 - 2.0 / (std::f64::consts::PI / 8.0).cos();
        let mesh = prism(&octagon(20.0), &[octagon(inner_radius)], 20.0, [0.0; 3]);
        let hypotheses = shell_hypotheses(&mesh, 1.0, TOL);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < 2.0 * TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.open, [true, true], "a through cavity: {shell:?}");
        let score = shell.score.expect("an assembled plan to score");
        assert!(score.iou.expect("material") > 0.9, "the plan explains the octagon tube: {score:?}");
    }

    #[test]
    fn an_island_in_the_cavity_refuses_the_hypothesis() {
        // A post inside the tube's cavity is material the shell does not explain: the cavity is
        // not the outline's offset then.
        let hole = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let tube = prism(&rect(40.0, 30.0), &[hole], 20.0, [0.0; 3]);
        let post = prism(&rect(4.0, 4.0), &[], 20.0, [18.0, 13.0, 0.0]);
        let mut tris = tube.triangles;
        tris.extend(post.triangles);
        let mesh = Mesh::new(tris);
        assert!(shell_hypotheses(&mesh, 1.0, TOL).is_empty(), "an island in the cavity is no shell: measurement only");
        assert!(thin_walls(&mesh, 1.0, TOL).is_empty(), "the walls are thick; the island is residual, not thin");
    }

    /// Two identical tubes separated along Z: each is its own contiguous material region —
    /// no hypothesis may span the gap and fill material that is not there.
    #[test]
    fn separated_tubes_are_two_shells_not_one_spanning_the_gap() {
        let hole = vec![[2.0, 2.0], [38.0, 2.0], [38.0, 28.0], [2.0, 28.0]];
        let tube = prism(&rect(40.0, 30.0), std::slice::from_ref(&hole), 10.0, [0.0, 0.0, 0.0]);
        let second = prism(&rect(40.0, 30.0), &[hole], 10.0, [0.0, 0.0, 20.0]);
        let mut tris = tube.triangles;
        tris.extend(second.triangles);
        let mesh = Mesh::new(tris);
        let hypotheses = shell_hypotheses(&mesh, 1.0, TOL);
        let z: Vec<ShellHypothesis> = hypotheses.iter().filter(|h| h.axis == Axis::Z).cloned().collect();
        assert_eq!(z.len(), 2, "one hypothesis per contiguous tube: {hypotheses:?}");
        assert!((z[0].from - 0.0).abs() < TOL && (z[0].to - 10.0).abs() < TOL, "{z:?}");
        assert!((z[1].from - 20.0).abs() < TOL && (z[1].to - 30.0).abs() < TOL, "{z:?}");
        assert!(z.iter().all(|h| h.open == [true, true]), "both tubes are open: {z:?}");
        for h in &z {
            let score = h.score.expect("an assembled plan to score");
            assert!(score.excess.expect("material") < 0.02, "no invented material: {score:?}");
            assert!(score.missing.expect("material") > 0.4, "the other tube stays residual: {score:?}");
        }
    }

    /// A tessellated 10x10 tube with a 6x6 cavity: the stitched loops carry short collinear
    /// segments, so corner-adjacent samples see the cavity corner diagonally. The measurement
    /// skips them instead of rejecting the uniform 2 mm wall — even at a 1 µm tolerance.
    #[test]
    fn corner_adjacent_samples_do_not_reject_a_uniform_wall() {
        let outline = vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 5.0], [10.0, 10.0], [5.0, 10.0], [0.0, 10.0], [0.0, 5.0]];
        let cavity = vec![[2.0, 2.0], [5.0, 2.0], [8.0, 2.0], [8.0, 5.0], [8.0, 8.0], [5.0, 8.0], [2.0, 8.0], [2.0, 5.0]];
        let mesh = prism(&outline, &[cavity], 10.0, [0.0; 3]);
        let hypotheses = shell_hypotheses(&mesh, 1.0, 0.001);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < 0.001, "the uniform wall survives a 1 µm tolerance: {}", shell.thickness);
        let score = shell.score.expect("an assembled plan to score");
        assert!(score.iou.expect("material") > 0.9, "the plan explains the tube: {score:?}");
    }

    /// A 996x996 cavity inside a 1000x1000 outline: the two profiles differ by 0.8% in area, so
    /// an area tolerance mistakes the outline itself for the cavity. Geometric identity does
    /// not: the solid floor and lid are plates, and the box stays closed.
    #[test]
    fn a_near_miss_cavity_is_never_mistaken_for_the_outline() {
        let outer = prism(&rect(1000.0, 1000.0), &[], 1000.0, [0.0; 3]);
        let inner = prism(&rect(996.0, 996.0), &[], 996.0, [2.0, 2.0, 2.0]);
        let mut tris = outer.triangles;
        tris.extend(inner.triangles.iter().map(|t| [t[0], t[2], t[1]]));
        let mesh = Mesh::new(tris);
        let hypotheses = shell_hypotheses(&mesh, 1.0, TOL);
        let shell = along_axis(&hypotheses, Axis::Z);
        assert!((shell.thickness - 2.0).abs() < TOL, "thickness {}", shell.thickness);
        assert_eq!(shell.open, [false, false], "the near-miss cavity still has a floor and a lid: {shell:?}");
        assert_eq!(shell.plan.len(), 3, "floor, ring, lid: {shell:?}");
    }

    #[test]
    fn the_shell_measurements_are_deterministic() {
        let mesh = tray_mesh();
        assert_eq!(shell_hypotheses(&mesh, 1.0, TOL), shell_hypotheses(&mesh, 1.0, TOL));
        assert_eq!(thin_walls(&mesh, 1.0, TOL), thin_walls(&mesh, 1.0, TOL));
    }

    #[test]
    fn a_tilted_wall_is_not_an_axis_wall() {
        // A trapezoid prism: the tilted side (normal ~(0.93, 0.37, 0)) must not pair as an x wall.
        let regions = plane_regions(&facets(&prism(&[[0.0, 0.0], [40.0, 0.0], [28.0, 30.0], [0.0, 30.0]], &[], 10.0, [0.0; 3])), TOL);
        let axes = walls_per_axis(&regions);
        assert_eq!(axes[0].len(), 1, "only the x = 0 wall: {:?}", axes[0]);
    }
}
