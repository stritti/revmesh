//! A round or 45° chamfer on a mid-height step edge of a combined part (roadmap 8.4): a horizontal
//! edge of the sharp part at a level `z` with 0 < z < size[2] — where a step's floor (or ceiling)
//! meets a wall. The treatment's facets face up-and-out (above a floor) or down-and-out (under a
//! ceiling) but are not flat, so they are set aside before the silhouettes are built (like the top
//! and bottom bands in `edges`); the sharp core is recognised as usual — the band's bounding box is
//! fed into every silhouette, so each outline keeps the sharp corner — and the band is then verified
//! against the recognised part's step edges: every band facet must lie on the quarter cylinder (a
//! round) or the 45° plane (a chamfer) of one carried step edge.

use crate::geom2d::P2;
use crate::mesh::Vec3;
use crate::reason::Reason;
use crate::recognize::{Axis, CombinedSpec, StepEdge};

use super::{BAND, PARALLEL};

/// A detected band at a mid-height level: the set-aside facets, and the band's z range.
pub(crate) struct StepBand {
    /// The band's facets with their normals.
    pub facets: Vec<([Vec3; 3], Vec3)>,
    /// The band facets' indices in the facet list they were found in.
    pub indices: Vec<usize>,
    /// The band's lowest and highest z.
    pub z_lo: f64,
    pub z_hi: f64,
}

/// One cluster of band-candidate facets whose z ranges overlap.
pub(crate) struct Cluster {
    pub indices: Vec<usize>,
    pub z_lo: f64,
    pub z_hi: f64,
}

impl StepBand {
    /// The step band a mid-height [`Cluster`] is, absorbing the band's end caps: facets facing
    /// along the edge (a vertical normal) whose z range lies within the band's and which touch
    /// the band's plan extent — the mitre faces where the treatment ends at a wall.
    pub(crate) fn from_cluster(facets: &[([Vec3; 3], Vec3)], mut cl: Cluster, tol: f64) -> Self {
        let r = cl.z_hi - cl.z_lo;
        let plan_box = |idx: &[usize]| -> ([f64; 2], [f64; 2]) {
            let mut lo = [f64::INFINITY; 2];
            let mut hi = [f64::NEG_INFINITY; 2];
            for &i in idx {
                for p in facets[i].0 {
                    lo[0] = lo[0].min(p[0]);
                    lo[1] = lo[1].min(p[1]);
                    hi[0] = hi[0].max(p[0]);
                    hi[1] = hi[1].max(p[1]);
                }
            }
            (lo, hi)
        };
        let (blo, bhi) = plan_box(&cl.indices);
        let mut claimed = vec![false; facets.len()];
        for &i in &cl.indices {
            claimed[i] = true;
        }
        for (i, f) in facets.iter().enumerate() {
            if claimed[i] || f.1[2].abs() > PARALLEL {
                continue;
            }
            let zs = f.0.iter().map(|p| p[2]);
            let (lo, hi) = (zs.clone().fold(f64::INFINITY, f64::min), zs.fold(f64::NEG_INFINITY, f64::max));
            if lo < cl.z_lo - tol || hi > cl.z_hi + tol {
                continue;
            }
            let (lo2, hi2) = plan_box(&[i]);
            let within =
                lo2[0] >= blo[0] - r - tol && hi2[0] <= bhi[0] + r + tol && lo2[1] >= blo[1] - r - tol && hi2[1] <= bhi[1] + r + tol;
            if within {
                cl.indices.push(i);
            }
        }
        StepBand { facets: cl.indices.iter().map(|&i| facets[i]).collect(), indices: cl.indices, z_lo: cl.z_lo, z_hi: cl.z_hi }
    }
}

/// A facet's normal facing up-and-out or down-and-out but not flat is a candidate band facet (a
/// round's or a chamfer's strip, or a corner blend).
fn is_candidate(n: Vec3) -> bool {
    let z = n[2].abs();
    z > PARALLEL && z < 1.0 - PARALLEL
}

/// All candidate band facets of `facets` (their corners relative to the box's lowest corner, `size`
/// the box's size), grouped into clusters whose z ranges overlap within `tol` — one cluster per
/// band at a distinct level.
#[must_use]
pub(crate) fn cluster_bands(facets: &[([Vec3; 3], Vec3)], size: [f64; 3], tol: f64) -> Vec<Cluster> {
    // Facets facing up and facets facing down never form one band: a top treatment and a bottom
    // treatment on separate edges may overlap in z, but they do not intersect geometrically.
    let mut out = Vec::new();
    for sign in [1.0, -1.0] {
        let z_range = |i: usize| {
            let zs = facets[i].0.iter().map(|p| p[2]);
            (zs.clone().fold(f64::INFINITY, f64::min), zs.fold(f64::NEG_INFINITY, f64::max))
        };
        let mut candidates: Vec<usize> =
            (0..facets.len()).filter(|&i| is_candidate(facets[i].1) && (facets[i].1[2] > 0.0) == (sign > 0.0)).collect();
        candidates.sort_by(|&a, &b| z_range(a).0.total_cmp(&z_range(b).0));
        let mut indices: Vec<usize> = Vec::new();
        let mut z_lo = f64::INFINITY;
        let mut z_hi = f64::NEG_INFINITY;
        for i in candidates {
            let (lo, hi) = z_range(i);
            if !indices.is_empty() && lo > z_hi + tol {
                out.push(Cluster { indices: std::mem::take(&mut indices), z_lo, z_hi });
                z_lo = f64::INFINITY;
                z_hi = f64::NEG_INFINITY;
            }
            indices.push(i);
            z_lo = z_lo.min(lo);
            z_hi = z_hi.max(hi);
        }
        if !indices.is_empty() {
            out.push(Cluster { indices, z_lo, z_hi });
        }
    }
    let _ = size;
    out
}

/// A candidate step edge of the sharp `spec`: a plan segment of a wall (an outline side running
/// vertical) crossed by a floor or ceiling face at level `h`, where the two meet in a horizontal
/// edge along `axis` from `from` to `to` at the plan coordinate `at`.
#[derive(Debug)]
pub(super) struct Candidate {
    axis: Axis,
    pub(super) at: f64,
    from: f64,
    to: f64,
    /// The wall's side face: (extrusion index, outline side).
    pub(super) wall: (usize, usize),
    /// The floor's side face, as `wall`.
    floor: (usize, usize),
    /// The wall line of a cut (roadmap 11.3) this candidate is, if any: the cut's index and
    /// the treated edge's level along Z.
    pub(super) cut: Option<(usize, f64)>,
}

/// The intervals where the ring spans the line whose fixed coordinate is `at` — along X (y = `at`)
/// or along Y (x = `at`) — as `(from, to)` pairs along the moving coordinate. The boundary counts as
/// inside: the line is probed just to either side, so a tangent corner at `at` still ends the span.
fn line_intervals(ring: &[[f64; 2]], axis: Axis, at: f64, tol: f64) -> Vec<(f64, f64)> {
    let (move_i, fix_i) = if axis == Axis::X { (0, 1) } else { (1, 0) };
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for &probe in &[at - tol * 0.1, at + tol * 0.1] {
        let mut crossings: Vec<f64> = Vec::new();
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[fix_i] - probe) * (b[fix_i] - probe) < 0.0 {
                let t = (probe - a[fix_i]) / (b[fix_i] - a[fix_i]);
                crossings.push(a[move_i] + t * (b[move_i] - a[move_i]));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for c in crossings.chunks(2) {
            if c.len() == 2 && c[1] - c[0] > tol {
                spans.push((c[0], c[1]));
            }
        }
    }
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in spans {
        if let Some(last) = out.last_mut()
            && lo <= last.1 + tol
        {
            last.1 = last.1.max(hi);
            continue;
        }
        out.push((lo, hi));
    }
    out
}

/// The intervals of a profile ring (profile coordinates, v = z up to sign) at profile height `v`,
/// along u: where the extrusion's material spans the level.
fn profile_intervals(ring: &[[f64; 2]], v: f64, tol: f64) -> Vec<(f64, f64)> {
    line_intervals(ring, Axis::X, v, tol)
}

/// The overlap of two sorted interval lists.
fn intersect(a: &[(f64, f64)], b: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(alo, ahi) in a {
        for &(blo, bhi) in b {
            let (lo, hi) = (alo.max(blo), ahi.min(bhi));
            if hi - lo > tol {
                out.push((lo, hi));
            }
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// The candidate step edges of `spec` at level `h` (world z), within `tol`: every horizontal
/// outline side at that level of an X or Y extrusion is a floor (or ceiling) face, and where it
/// crosses a wall's plan segment the two meet in a step edge.
pub(super) fn candidates_at(spec: &CombinedSpec, h: f64, tol: f64) -> Vec<Candidate> {
    // The floors at level h: (plan coordinate span lo..hi across the whole other plan axis,
    // extrusion index, outline side, the floor extrusion's axis).
    let mut floors: Vec<(f64, f64, usize, usize, Axis)> = Vec::new();
    for (ei, e) in spec.extrusions.iter().enumerate() {
        if e.axis == Axis::Z {
            continue;
        }
        let n = e.outline.len();
        let sign = e.axis.profile_sign(1);
        for i in 0..n {
            let (a, b) = (e.outline[i], e.outline[(i + 1) % n]);
            if (a[1] - b[1]).abs() > tol || (a[1] - sign * h).abs() > tol {
                continue;
            }
            floors.push((a[0].min(b[0]), a[0].max(b[0]), ei, i, e.axis));
        }
    }
    if floors.is_empty() {
        return Vec::new();
    }
    // The wall segments in plan: the Z outline's sides, and the X/Y extrusions' sides at constant
    // first profile coordinate (their vertical walls), mapped to plan.
    let mut plan_walls: Vec<(P2, P2, usize, usize)> = Vec::new();
    for (ei, e) in spec.extrusions.iter().enumerate() {
        let n = e.outline.len();
        for i in 0..n {
            let (a, b) = (e.outline[i], e.outline[(i + 1) % n]);
            match e.axis {
                Axis::Z => plan_walls.push(([a[0], a[1]], [b[0], b[1]], ei, i)),
                Axis::X => {
                    if (a[0] - b[0]).abs() <= tol {
                        // Only a side that actually reaches the level meets a floor there: another
                        // vertical side at the same plan coordinate but a different height must
                        // not become the edge's wall.
                        let (zlo, zhi) = (a[1].min(b[1]), a[1].max(b[1]));
                        if h >= zlo - tol && h <= zhi + tol {
                            plan_walls.push(([0.0, a[0]], [spec.size[0], a[0]], ei, i));
                        }
                    }
                }
                Axis::Y => {
                    if (a[0] - b[0]).abs() <= tol {
                        // As for X, with the profile's second coordinate running along -Z.
                        let (zlo, zhi) = (-a[1].max(b[1]), -a[1].min(b[1]));
                        if h >= zlo - tol && h <= zhi + tol {
                            plan_walls.push(([a[0], 0.0], [a[0], spec.size[1]], ei, i));
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for (a, b, wi, si) in &plan_walls {
        // The wall's plan direction: along X when its y is constant, along Y when its x is.
        let (axis, at, lo, hi) = if (a[1] - b[1]).abs() <= tol {
            (Axis::X, a[1], a[0].min(b[0]), a[0].max(b[0]))
        } else if (a[0] - b[0]).abs() <= tol {
            (Axis::Y, a[0], a[1].min(b[1]), a[1].max(b[1]))
        } else {
            continue; // a slanted wall in plan: no straight step edge
        };
        for &(flo, fhi, ei, fi, faxis) in &floors {
            // The floor's plan rectangle: from an X extrusion y in [flo, fhi] across all x; from
            // a Y extrusion x in [flo, fhi] across all y. The step edge is the wall's segment
            // clipped to that rectangle, running along the wall's direction.
            let (from, to) = if axis == Axis::X {
                let (inside, xlo, xhi) =
                    if faxis == Axis::X { (at >= flo - tol && at <= fhi + tol, 0.0, spec.size[0]) } else { (true, flo, fhi) };
                if !inside {
                    continue;
                }
                (lo.max(xlo), hi.min(xhi))
            } else {
                let (inside, ylo, yhi) =
                    if faxis == Axis::Y { (at >= flo - tol && at <= fhi + tol, 0.0, spec.size[1]) } else { (true, flo, fhi) };
                if !inside {
                    continue;
                }
                (lo.max(ylo), hi.min(yhi))
            };
            if to - from <= tol {
                continue;
            }
            // Clip to the combined solid's actual edge: the wall exists only where it lies inside
            // every extrusion's outline at this level — another extrusion may shorten a step edge
            // (e.g. a Y wall spanning the box's full Y while the Z outline ends it early).
            let mut segs = vec![(from, to)];
            if let Some(z) = spec.extrusions.iter().find(|e| e.axis == Axis::Z) {
                segs = intersect(&segs, &line_intervals(&z.outline, axis, at, tol), tol);
            }
            for e in &spec.extrusions {
                let (v, clips_along) = match e.axis {
                    Axis::Z => continue,
                    Axis::X => (h, axis == Axis::Y),
                    Axis::Y => (-h, axis == Axis::X),
                };
                let ivs = profile_intervals(&e.outline, v, tol);
                if clips_along {
                    segs = intersect(&segs, &ivs, tol);
                } else if !ivs.iter().any(|&(lo, hi)| at >= lo - tol && at <= hi + tol) {
                    segs.clear();
                }
            }
            for (from, to) in segs {
                if to - from <= tol {
                    continue;
                }
                out.push(Candidate { axis, at, from, to, wall: (*wi, *si), floor: (ei, fi), cut: None });
            }
        }
    }
    out
}

/// The candidate cut rims of `spec` at level `h` (world z), within `tol` (roadmap 11.3): every
/// plan-straight side of a Z cut's outline whose floor (or ceiling) rim lies at `h` — where the
/// cut's wall meets its floor (or the bridge over it), the rim the treatment runs along. A rim
/// at the box's own face (a cut opening there) has no edge to treat, so it is no candidate.
pub(super) fn cut_candidates_at(spec: &CombinedSpec, h: f64, tol: f64) -> Vec<Candidate> {
    let mut out = Vec::new();
    // A cut's wall stands at the level h, but only where a horizontal face of the sharp spec
    // meets it is there an edge to treat: some cut's own floor or ceiling — a wall standing
    // alone at h has none.
    if !spec.cuts.iter().any(|o| match o.axis {
        Axis::Z => (o.from - h).abs() <= tol || (o.to - h).abs() <= tol,
        Axis::X => o.outline.iter().any(|p| (p[1] - h).abs() <= tol),
        Axis::Y => o.outline.iter().any(|p| (p[1] + h).abs() <= tol),
    }) {
        return out;
    }
    for (k, cut) in spec.cuts.iter().enumerate() {
        match cut.axis {
            // A Z-cut's outline is the plan of its walls, standing at every level of its span.
            Axis::Z => {
                if h < cut.from - tol || h > cut.to + tol {
                    continue;
                }
                let ring = &cut.outline;
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    if (a[1] - b[1]).abs() <= tol && (a[0] - b[0]).abs() > tol {
                        out.push(Candidate {
                            axis: Axis::X,
                            at: a[1],
                            from: a[0].min(b[0]),
                            to: a[0].max(b[0]),
                            wall: (0, 0),
                            floor: (0, 0),
                            cut: Some((k, h)),
                        });
                    } else if (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() > tol {
                        out.push(Candidate {
                            axis: Axis::Y,
                            at: a[0],
                            from: a[1].min(b[1]),
                            to: a[1].max(b[1]),
                            wall: (0, 0),
                            floor: (0, 0),
                            cut: Some((k, h)),
                        });
                    }
                }
            }
            // A cut along X or Y is sliced at the level: its rim runs round each range's
            // rectangle — the two wall lines along its axis at the range's ends, the two end
            // lines across it over the cut's span.
            Axis::X | Axis::Y => {
                for (lo, hi) in cut.rim_ranges(h, tol) {
                    let mut push = |axis: Axis, at: f64, from: f64, to: f64| {
                        out.push(Candidate { axis, at, from, to, wall: (0, 0), floor: (0, 0), cut: Some((k, h)) });
                    };
                    if cut.axis == Axis::X {
                        push(Axis::X, lo, cut.from, cut.to);
                        push(Axis::X, hi, cut.from, cut.to);
                        push(Axis::Y, cut.from, lo, hi);
                        push(Axis::Y, cut.to, lo, hi);
                    } else {
                        push(Axis::Y, lo, cut.from, cut.to);
                        push(Axis::Y, hi, cut.from, cut.to);
                        push(Axis::X, cut.from, lo, hi);
                        push(Axis::X, cut.to, lo, hi);
                    }
                }
            }
        }
    }
    out
}

/// The step bands `bands` verified against the recognised sharp `spec` (the part's bounding box's
/// corner at the origin): the treatments they carry, or `Err` when a band is no round or 45°
/// chamfer on the part's step edges (the part is refused as before).
/// Whether `p` lies inside the sharp `spec` (inside every extrusion's outline, in no cut's span).
fn point_inside(spec: &CombinedSpec, p: Vec3) -> bool {
    let contains = |ring: &[[f64; 2]], q: [f64; 2]| {
        let n = ring.len();
        let mut inside = false;
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
        inside
    };
    spec.extrusions.iter().all(|e| {
        let q = e.axis.rotate(p);
        e.rings().iter().fold(false, |acc, r| acc ^ contains(r, [q[0], q[1]]))
    }) && !spec.cuts.iter().any(|c| {
        let q = c.axis.rotate(p);
        q[2] >= c.from && q[2] <= c.to && contains(&c.outline, [q[0], q[1]]) && !c.islands.iter().any(|is| contains(is, [q[0], q[1]]))
    })
}

/// What one verified band carries: a treatment on the sharp part's step edge, or on a cut's
/// floor (or ceiling) rim (roadmap 11.3).
#[derive(Debug)]
pub(crate) enum Edging {
    /// The treatment on a step edge, as before.
    Step(StepEdge),
    /// The treatment along a cut's whole rim.
    Cut(crate::recognize::CutEdge),
}

pub(crate) fn verify_step_bands(
    spec: &CombinedSpec,
    bands: &[StepBand],
    tol: f64,
) -> Result<(Vec<StepEdge>, Vec<crate::recognize::CutEdge>), Reason> {
    let mut out: Vec<Edging> = Vec::new();
    for band in bands {
        let r = band.z_hi - band.z_lo;
        if r <= tol {
            return Err(BAND);
        }
        // The edge's level: at the band's top when the corner is convex (the band hangs below the
        // step's floor), at its bottom when concave (the band rises above it). The sharp part has
        // a horizontal outline edge at the level; try the top first, but an unrelated step at the
        // other level must not veto this one \u2014 refuse the band only after both levels fail.
        let mut done = false;
        let mut last_err = BAND;
        for &(h, sz) in &[(band.z_hi, -1.0), (band.z_lo, 1.0)] {
            let mut candidates = candidates_at(spec, h, tol);
            candidates.extend(cut_candidates_at(spec, h, tol));
            if candidates.is_empty() {
                continue;
            }
            // An unrelated shelf at the other level must not veto the correct hypothesis: try the
            // other level too when this one's verification fails, and reject the band only if
            // neither verifies.
            match verify_band_at(spec, band, h, sz, r, &candidates, tol) {
                Ok(edges) => {
                    out.extend(edges);
                    done = true;
                    break;
                }
                Err(e) => last_err = e,
            }
        }
        if !done {
            return Err(last_err);
        }
    }
    let (steps, cuts): (Vec<_>, Vec<_>) = out
        .into_iter()
        .map(|e| match e {
            Edging::Step(s) => (Some(s), None),
            Edging::Cut(c) => (None, Some(c)),
        })
        .unzip();
    Ok((steps.into_iter().flatten().collect(), cuts.into_iter().flatten().collect()))
}

/// One candidate edge's carried treatment: the covered ranges along the edge (a partial
/// treatment with an internal gap is refused, since the emitted fillet/chamfer selects the
/// whole edge), whether its facets are a round or a 45° chamfer, and the band's side in plan
/// (sigma).
#[derive(Clone)]
struct Carried {
    intervals: Vec<(f64, f64)>,
    round: bool,
    chamfer: bool,
    sigma: f64,
}

/// The union of `intervals`, merged where they overlap or touch within `tol`.
fn merge_intervals(mut intervals: Vec<(f64, f64)>, tol: f64) -> Vec<(f64, f64)> {
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(intervals.len());
    for (lo, hi) in intervals {
        if let Some(last) = merged.last_mut()
            && lo <= last.1 + tol
        {
            last.1 = last.1.max(hi);
            continue;
        }
        merged.push((lo, hi));
    }
    merged
}

/// One band at level `h` (`sz` = +1 when the band rises above the level, -1 when it hangs below),
/// radius `r`, verified against the candidate step edges.
#[allow(clippy::too_many_lines)]
fn verify_band_at(
    spec: &CombinedSpec,
    band: &StepBand,
    h: f64,
    sz: f64,
    r: f64,
    candidates: &[Candidate],
    tol: f64,
) -> Result<Vec<Edging>, Reason> {
    let unsupported = || Reason::new("reason.combined.step_edge_unsupported");
    // Per candidate edge: the carried range along the axis, the kind, and the band's side in plan.
    let mut carried: Vec<Option<Carried>> = vec![None; candidates.len()];
    let mut leftover: Vec<(&[Vec3; 3], &Vec3)> = Vec::new();
    for (t, nrm) in &band.facets {
        let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
        let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
        // The depth into the band: within [0, r] past the level.
        let w = |p: Vec3| sz * (p[2] - h);
        if t.iter().any(|p| w(*p) < -tol || w(*p) > r + tol) {
            return Err(BAND);
        }
        let mut facet_ok = false;
        for (ci, c) in candidates.iter().enumerate() {
            let size_along = spec.size[c.axis.index()];
            let along = |p: Vec3| if c.axis == Axis::X { p[0] } else { p[1] };
            let plan_at = |p: Vec3| if c.axis == Axis::X { p[1] } else { p[0] };
            let alongs: Vec<f64> = t.iter().map(|p| along(*p)).collect();
            if alongs.iter().any(|&a| a < c.from - r - tol || a > c.to + r + tol) {
                continue;
            }
            let _ = size_along;
            // An end cap: the facet faces along the edge at one place along it, within the
            // treatment's cross-section.
            let n_along = if c.axis == Axis::X { nrm[0] } else { nrm[1] };
            if n_along.abs() > 1.0 - PARALLEL {
                let (amin, amax) =
                    (alongs.iter().copied().fold(f64::INFINITY, f64::min), alongs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                if amax - amin <= tol
                    && amin >= c.from - r - tol
                    && amax <= c.to + r + tol
                    && t.iter().all(|p| (plan_at(*p) - c.at).abs() <= r + tol)
                    && t.iter().all(|p| w(*p) >= -tol && w(*p) <= r + tol)
                {
                    let entry = carried[ci].get_or_insert(Carried { intervals: Vec::new(), round: false, chamfer: false, sigma: 1.0 });
                    entry.intervals.push((amin, amax));
                    facet_ok = true;
                    break;
                }
                continue;
            }
            // u: plan offset from the edge's line (the band lies on one side); w: depth past the
            // level into the band. The side is read off the band's centroid.
            let u = |p: Vec3| plan_at(p) - c.at;
            if t.iter().any(|p| u(*p) < -r - tol || u(*p) > r + tol) {
                continue;
            }
            let u_mid = if c.axis == Axis::X { q[1] - c.at } else { q[0] - c.at };
            let sigma = if u_mid >= 0.0 { 1.0 } else { -1.0 };
            let along_min = alongs.iter().copied().fold(f64::INFINITY, f64::min);
            let along_max = alongs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            // A 45° chamfer at a convex corner: the plane w - u = r, normal (-sigma, +1/sz)/√2 in
            // (plan, z). A verified chamfer plane is not also a round (its corners lie on the
            // cylinder's tangent points), so it is checked first.
            let half = std::f64::consts::FRAC_1_SQRT_2;
            let n_across = if c.axis == Axis::X { nrm[1] } else { nrm[0] };
            // The chamfer's normal faces into the removal it cuts: away from a step edge's band
            // (its material), back toward a cut's rim (its void).
            let normal_matches = if c.cut.is_some() {
                (n_across - sigma * half).abs() <= 1e-2 && (nrm[2] - sz * half).abs() <= 1e-2
            } else {
                (n_across + sigma * half).abs() <= 1e-2 && (nrm[2] + half / sz).abs() <= 1e-2
            };
            let on_plane = t.iter().all(|p| (w(*p) + sigma * u(*p) - r).abs() <= tol);
            // A round: the corners on the quarter cylinder — centred at (u, w) = (-r, r) when the
            // band hangs into the material side (a convex corner), at (r, r) when it fills the
            // void (a concave fillet).
            let on_round = t.iter().all(|p| {
                let (u, w) = (u(*p), w(*p));
                (((u + r) * (u + r) + (w - r) * (w - r)).sqrt() - r).abs() <= tol
                    || (((u - r) * (u - r) + (w - r) * (w - r)).sqrt() - r).abs() <= tol
                    // A pocket's floor treatment read against the wall the slab reader inset the
                    // floor's rim from (roadmap 11.3): the ball then sits past the level, or,
                    // its radius the inset itself, right on the candidate's corner.
                    || (((u + r) * (u + r) + (w + r) * (w + r)).sqrt() - r).abs() <= tol
                    || (((u - r) * (u - r) + (w + r) * (w + r)).sqrt() - r).abs() <= tol
                    || ((u * u + w * w).sqrt() - r).abs() <= tol
            });
            if normal_matches && on_plane || on_round {
                let entry = carried[ci].get_or_insert(Carried { intervals: Vec::new(), round: false, chamfer: false, sigma });
                entry.intervals.push((along_min, along_max));
                entry.round |= on_round && !(normal_matches && on_plane);
                entry.chamfer |= normal_matches && on_plane;
                facet_ok = true;
                break;
            }
            if facet_ok {
                break;
            }
        }
        if !facet_ok {
            leftover.push((t, nrm));
        }
    }
    // The facets no strip or cap claimed are corner blends: where a carried step edge ends at a
    // plan corner (another treated edge or a wall meets it), the round continues around the corner
    // as a sphere octant of the same radius (roadmap 9.3), centred r away from both edge lines and
    // the level. Which candidate ends carry a blend is retained for the volume.
    let mut blend_ends: Vec<[bool; 2]> = vec![[false; 2]; candidates.len()];
    for (t, _) in &leftover {
        let plan: Vec<P2> = t.map(|p| [p[0], p[1]]).to_vec();
        let q = [plan.iter().map(|p| p[0]).sum::<f64>() / 3.0, plan.iter().map(|p| p[1]).sum::<f64>() / 3.0];
        let mut blend_ok = false;
        'cand: for (ci, c) in candidates.iter().enumerate() {
            let Some(c0) = &carried[ci] else { continue };
            if !c0.round && !c0.chamfer {
                continue;
            }
            let along = |p: Vec3| if c.axis == Axis::X { p[0] } else { p[1] };
            let plan_at = |p: Vec3| if c.axis == Axis::X { p[1] } else { p[0] };
            let q_along = along([q[0], q[1], h]);
            let q_across = plan_at([q[0], q[1], h]);
            for &e in &[c.from, c.to] {
                for sa in [-1.0, 1.0] {
                    for sp in [-1.0, 1.0] {
                        // The sphere centre: r past the end along the edge, r across past the
                        // wall's line, r past the level into the band.
                        let centre = if c.axis == Axis::X {
                            [e + sa * r, c.at + sp * r, h + sz * r]
                        } else {
                            [c.at + sp * r, e + sa * r, h + sz * r]
                        };
                        let on_sphere = t.iter().all(|p| {
                            (((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2) + (p[2] - centre[2]).powi(2)).sqrt() - r).abs() <= tol
                        });
                        // ... and the facet lies in the corner's quadrant (past the end and past
                        // the wall's line).
                        let in_quadrant = sa * (q_along - e) >= -tol && sp * (q_across - c.at) >= -tol;
                        if on_sphere && in_quadrant {
                            blend_ok = true;
                            blend_ends[ci][usize::from((e - c.from).abs() > tol)] = true;
                            break 'cand;
                        }
                    }
                }
            }
        }
        if !blend_ok {
            return Err(BAND); // no corner blend either: the part is refused as before
        }
    }
    let mut out = Vec::new();
    for (ci, c) in candidates.iter().enumerate() {
        let Some(c0) = &carried[ci] else { continue };
        if !c0.round && !c0.chamfer {
            continue;
        }
        if c0.round && c0.chamfer {
            return Err(unsupported());
        }
        let chamfer = c0.chamfer;
        let sigma = c0.sigma;
        let merged = merge_intervals(c0.intervals.clone(), tol);
        let (mut from, mut to) = (
            merged.first().copied().unwrap_or((f64::INFINITY, f64::NEG_INFINITY)).0,
            merged.last().copied().unwrap_or((f64::INFINITY, f64::NEG_INFINITY)).1,
        );
        // The treated range: where the band actually is, clamped to the wall segment.
        from = from.clamp(c.from - r - tol, c.to + r + tol).max(c.from);
        to = to.clamp(c.from - r - tol, c.to + r + tol).min(c.to);
        // A partial treatment is refused: the emitted fillet/chamfer selects the whole edge, so
        // the band must cover it (within the corner zones at its ends) with no internal gap.
        if from > c.from + r + tol || to < c.to - r - tol {
            return Err(unsupported());
        }
        for w in merged.windows(2) {
            let (gap_lo, gap_hi) = (w[0].1, w[1].0);
            if gap_hi - gap_lo > tol && gap_lo < c.to - r - tol && gap_hi > c.from + r + tol {
                return Err(unsupported());
            }
        }
        let wall = c.wall;
        // Whether the corner is concave (a round there adds material to the sharp part): probe
        // just beyond the wall on its material side, past the level into the band's side.
        let delta = (r / 2.0).max(tol);
        let p = if c.axis == Axis::X {
            [f64::midpoint(from, to), c.at - sigma * delta, h + sz * delta]
        } else {
            [c.at - sigma * delta, f64::midpoint(from, to), h + sz * delta]
        };
        let concave = point_inside(spec, p);
        if let Some((cut, _z)) = c.cut {
            // A cut's rim (roadmap 11.3): the treatment runs along the whole rim loop, written
            // as one fillet or chamfer of its edges, so the sides merge into one treatment —
            // no carried range or blend ends are kept.
            let z = crate::mesh::snap_mm(h);
            if !out.iter().any(|e| matches!(e, Edging::Cut(c) if c.cut == cut && (c.z - z).abs() <= 1e-9)) {
                out.push(Edging::Cut(crate::recognize::CutEdge { cut, z, r: crate::mesh::snap_mm(r), chamfer, concave }));
            }
            continue;
        }
        out.push(Edging::Step(StepEdge {
            axis: c.axis,
            z: crate::mesh::snap_mm(h),
            at: crate::mesh::snap_mm(c.at),
            from: crate::mesh::snap_mm(from),
            to: crate::mesh::snap_mm(to),
            r: crate::mesh::snap_mm(r),
            chamfer,
            concave,
            wall,
            floor: c.floor,
            blends: blend_ends[ci],
        }));
    }
    Ok(out)
}
