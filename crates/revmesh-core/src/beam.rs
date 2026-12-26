//! Bounded beam search and its measured comparison with the greedy search (roadmap 12.6,
//! RM-050): where the greedy keeps the first explanation of an interval, a beam keeps the
//! `width` best partial assemblies by their measured occupancy score and lets a skipped
//! candidate prove itself. Both walk the **same** candidates, in the same deterministic order,
//! under the same budget — the beam is the greedy at width one. Measurement only: like the
//! greedy, the beam never rewrites a design and never decides an outcome; its assembly counts
//! `unchecked` until a staged host rebuild verifies it (roadmap 12.4).
//!
//! The comparison reports what the backlog asks for: the marginal `IoU` benefit of the beam
//! over the greedy on the same mesh, both run times, and the beam's measured cost — the
//! occupancy fields it samples, the unions it takes, and the field bytes alive at once, the
//! search's dominant memory. Bounded by construction: at most [`MAX_PROPOSALS`](crate::search::MAX_PROPOSALS)
//! candidates, `width` states per step, one union per state and candidate — no unbounded
//! search, no regression: the greedy stays the default, the beam is an experiment's answer.
//!
//! The staged host rebuild of a beam result and the WASM budget of the integrated search stay
//! open in RM-047 — this module needs neither.

use std::time::Duration;

use crate::mesh::{Aabb, Mesh};
use crate::occupancy::{self, Occupancy, ResidualScore, SampleField};
use crate::search::{self, MIN_TRACK_IOU, Proposal, SEARCH_GRID, SearchResult};

/// The beam width the roadmap's ablation compares with the greedy: three states per step.
pub const DEFAULT_BEAM_WIDTH: usize = 3;

/// The beam's result: the best assembly it kept, with its measured score and cost. The score
/// is evidence, never acceptance: without a staged host rebuild the outcome contract counts
/// the assembly `unchecked`.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamResult {
    /// The best assembly's proposals, in candidate order.
    pub accepted: Vec<Proposal>,
    /// The assembly's measured score against the mesh, `None` when nothing was accepted.
    pub score: Option<ResidualScore>,
    /// The occupancy fields the beam sampled: the target and one per candidate.
    pub fields_sampled: usize,
    /// The field unions the beam took: one per state expansion that added a candidate.
    pub unions: usize,
    /// The occupancy field bytes alive at once at the beam's measured high-water mark — the
    /// target, the candidate cache and the live states' fields, counted as they are held: its
    /// dominant memory, never a width-based estimate.
    pub peak_field_bytes: usize,
}

/// The greedy and the beam on one mesh, with the beam's marginal benefit and both run times.
/// The durations are wall-clock measurements of this run, for the report — every structural
/// claim is deterministic and comparable across runs.
#[derive(Debug, Clone)]
pub struct BeamComparison {
    /// The greedy's result, unchanged — no regression: the greedy stays the default.
    pub greedy: SearchResult,
    /// The beam's result at the compared width.
    pub beam: BeamResult,
    /// The beam's `IoU` minus the greedy's, `None` when either has no scored material.
    pub marginal_iou: Option<f64>,
    /// The greedy's wall-clock run time.
    pub greedy_duration: Duration,
    /// The beam's wall-clock run time.
    pub beam_duration: Duration,
}

/// The beam search (see the module docs): the same candidates as the greedy, `width` partial
/// assemblies per step, each expanded by the next candidate when their boxes do not overlap,
/// ranked by the measured `IoU` of their occupancy union — deterministic in ordering, tie-break
/// and budget. Candidates whose profile does not repeat are dropped, exactly as the greedy
/// refuses them.
#[must_use]
pub fn beam_search(mesh: &Mesh, width: usize) -> BeamResult {
    beam_with_costs(mesh, width.max(1))
}

/// The greedy and the beam on one mesh (see the module docs), at the given beam width.
#[must_use]
pub fn compare(mesh: &Mesh, width: usize) -> BeamComparison {
    let greedy_start = std::time::Instant::now();
    let greedy = search::search(mesh);
    let greedy_duration = greedy_start.elapsed();
    let beam_start = std::time::Instant::now();
    let beam = beam_with_costs(mesh, width.max(1));
    let beam_duration = beam_start.elapsed();
    let marginal_iou = match (greedy.score.and_then(|score| score.iou), beam.score.and_then(|score| score.iou)) {
        (Some(greedy), Some(beam)) => Some(beam - greedy),
        _ => None,
    };
    BeamComparison { greedy, beam, marginal_iou, greedy_duration, beam_duration }
}

/// One partial assembly of the beam: the candidate indices it holds, its unioned occupancy
/// field (`None` while empty), and that union's measured `IoU` (`None` while unmeasured).
struct BeamState {
    chosen: Vec<usize>,
    field: Option<SampleField>,
    iou: Option<f64>,
}

/// The beam itself plus its measured costs (the public reader keeps the costs in the result).
fn beam_with_costs(mesh: &Mesh, width: usize) -> BeamResult {
    let candidates: Vec<Proposal> =
        search::candidates(mesh).into_iter().filter(|proposal| proposal.worst_level() >= MIN_TRACK_IOU).collect();
    let Some(target_bounds) = mesh.bounds() else {
        return empty_result();
    };
    let (mut min, mut max) = (target_bounds.min, target_bounds.max);
    for candidate in &candidates {
        let bounds = candidate.aabb();
        for axis in 0..3 {
            min[axis] = min[axis].min(bounds.min[axis]);
            max[axis] = max[axis].max(bounds.max[axis]);
        }
    }
    let domain = Aabb { min, max };
    let target = SampleField::sample(mesh, domain, SEARCH_GRID);
    let fields: Option<Vec<SampleField>> =
        candidates.iter().map(|candidate| candidate.solid().map(|solid| SampleField::sample(&solid, domain, SEARCH_GRID))).collect();
    let Some(fields) = fields else {
        return empty_result();
    };
    let field_bytes = target.grid()[0] * target.grid()[1] * target.grid()[2] * std::mem::size_of::<Occupancy>();
    let mut unions = 0usize;
    // The occupancy buffers alive at once: the target, the candidate cache, and the fields the
    // states hold — counted as they are actually held, so the peak is a high-water mark, never
    // a width-based estimate (a width above the reachable state count must not overstate it).
    let mut peak_alive = 1 + fields.len();
    let mut states_alive = 0usize;
    let mut states = vec![BeamState { chosen: Vec::new(), field: None, iou: None }];
    for (index, candidate) in candidates.iter().enumerate() {
        let mut next: Vec<BeamState> = Vec::with_capacity(states.len() + 1);
        let mut next_alive = 0usize;
        for state in &states {
            next.push(BeamState { chosen: state.chosen.clone(), field: state.field.clone(), iou: state.iou });
            if state.field.is_some() {
                next_alive += 1;
                peak_alive = peak_alive.max(1 + fields.len() + states_alive + next_alive);
            }
            if state.chosen.iter().any(|&taken| search::aabb_overlap(candidate, &candidates[taken])) {
                continue;
            }
            // During the union the inputs and its result are all alive: one transient buffer.
            if state.field.is_some() {
                peak_alive = peak_alive.max(1 + fields.len() + states_alive + next_alive + 1);
            }
            let field = match &state.field {
                Some(field) => {
                    unions += 1;
                    field.union(&fields[index])
                }
                None => fields[index].clone(),
            };
            next_alive += 1;
            let iou = occupancy::score(&target, &field).and_then(|score| score.iou);
            let mut chosen = state.chosen.clone();
            chosen.push(index);
            next.push(BeamState { chosen, field: Some(field), iou });
            peak_alive = peak_alive.max(1 + fields.len() + states_alive + next_alive);
        }
        // Width one preserves the greedy acceptance rule: a non-overlapping candidate is
        // accepted regardless of its score — even when it adds no occupied cell (a solid below
        // the grid's resolution ties the skip branch's `IoU` and must still be kept, exactly as
        // the greedy keeps it). Wider beams rank by the measured score, preferring the branch
        // that accepted more on a tie, then the lexicographically smaller assembly.
        next.sort_by(|a, b| {
            if width == 1 {
                return b.chosen.len().cmp(&a.chosen.len()).then_with(|| a.chosen.cmp(&b.chosen));
            }
            let (left, right) = (a.iou.unwrap_or(f64::NEG_INFINITY), b.iou.unwrap_or(f64::NEG_INFINITY));
            right.total_cmp(&left).then_with(|| b.chosen.len().cmp(&a.chosen.len())).then_with(|| a.chosen.cmp(&b.chosen))
        });
        next.truncate(width);
        states = next;
        states_alive = states.iter().filter(|state| state.field.is_some()).count();
    }
    let best = states
        .into_iter()
        .max_by(|a, b| {
            let (left, right) = (a.iou.unwrap_or(f64::NEG_INFINITY), b.iou.unwrap_or(f64::NEG_INFINITY));
            left.total_cmp(&right).then_with(|| b.chosen.cmp(&a.chosen))
        })
        .unwrap_or(BeamState { chosen: Vec::new(), field: None, iou: None });
    let accepted: Vec<Proposal> = best.chosen.iter().map(|&index| candidates[index].clone()).collect();
    let score = best.field.as_ref().and_then(|field| occupancy::score(&target, field));
    BeamResult { accepted, score, fields_sampled: 1 + fields.len(), unions, peak_field_bytes: field_bytes * peak_alive }
}

/// An empty beam's result: nothing proposed, nothing scored, nothing measured.
fn empty_result() -> BeamResult {
    BeamResult { accepted: Vec::new(), score: None, fields_sampled: 0, unions: 0, peak_field_bytes: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::synth::prism;

    /// A closed axis-aligned block, as the search tests build one.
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

    /// The adversarial case the greedy loses: an L-prism whose bounding box blocks every
    /// smaller explanation, with a loose solid in the L's notch the Z proposal cannot cover.
    /// Greedy takes the L and leaves the notch solid residual; a beam that skips the L
    /// decomposes the part along X and explains more.
    fn l_with_loose_solid() -> Mesh {
        let l_profile = vec![[0.0, 0.0], [12.0, 0.0], [12.0, 2.0], [4.0, 2.0], [4.0, 10.0], [0.0, 10.0]];
        let l = prism(&l_profile, &[], 10.0, [0.0; 3]);
        let loose = prism(&[[5.0, 3.0], [11.0, 3.0], [11.0, 9.0], [5.0, 9.0]], &[], 10.0, [0.0; 3]);
        let mut tris = l.triangles;
        tris.extend(loose.triangles);
        Mesh::new(tris)
    }

    #[test]
    fn greedy_and_beam_agree_on_a_box() {
        let comparison = compare(&block(20.0, 20.0, 10.0, [0.0; 3]), DEFAULT_BEAM_WIDTH);
        assert_eq!(comparison.beam.accepted.len(), 1, "one extrusion explains the box: {:?}", comparison.beam);
        let marginal = comparison.marginal_iou.expect("both scored");
        assert!(marginal.abs() < 0.02, "no marginal benefit where the greedy is already right: {marginal}");
    }

    #[test]
    fn the_beam_finds_the_decomposition_the_greedy_blocks() {
        let mesh = l_with_loose_solid();
        let comparison = compare(&mesh, DEFAULT_BEAM_WIDTH);
        let greedy = comparison.greedy.score.and_then(|score| score.iou).expect("the greedy scores");
        let beam = comparison.beam.score.and_then(|score| score.iou).expect("the beam scores");
        assert!(greedy < 0.7, "the greedy's L leaves the notch solid residual: {greedy}");
        assert!(beam > greedy + 0.15, "the beam's skipped-L branch explains more: {beam} vs {greedy}");
        let marginal = comparison.marginal_iou.expect("both scored");
        assert!((marginal - (beam - greedy)).abs() < 1e-9, "the marginal is the difference");
    }

    #[test]
    fn a_beam_of_width_one_is_the_greedy_search() {
        let mesh = l_with_loose_solid();
        let greedy = search::search(&mesh);
        let beam = beam_search(&mesh, 1);
        assert_eq!(beam.accepted, greedy.accepted, "width one keeps only the best branch — the greedy's");
    }

    #[test]
    fn the_beam_is_bounded_and_deterministic() {
        let mesh = l_with_loose_solid();
        let first = beam_search(&mesh, DEFAULT_BEAM_WIDTH);
        let second = beam_search(&mesh, DEFAULT_BEAM_WIDTH);
        assert_eq!(first, second, "the beam is deterministic");
        assert!(first.accepted.len() <= crate::search::MAX_PROPOSALS, "the budget holds");
        assert!(first.fields_sampled <= 1 + crate::search::MAX_PROPOSALS, "one field per candidate at most");
        assert!(first.unions <= DEFAULT_BEAM_WIDTH * crate::search::MAX_PROPOSALS, "one union per state and candidate at most");
        assert!(first.peak_field_bytes > 0, "the memory is reported");
    }

    /// A solid below the sampling grid's resolution adds no occupied cell, so the skip and the
    /// add branch tie on `IoU` — width one must still accept it, exactly as the greedy accepts
    /// every non-overlapping candidate regardless of its score.
    #[test]
    fn a_sub_cell_proposal_is_accepted_at_width_one() {
        let mut tris = block(20.0, 20.0, 10.0, [0.0; 3]).triangles;
        tris.extend(block(0.1, 0.1, 0.1, [30.0, 30.0, 0.0]).triangles);
        let mesh = Mesh::new(tris);
        let greedy = search::search(&mesh);
        assert!(
            greedy.accepted.iter().any(|proposal| proposal.aabb().min[0] > 29.0),
            "the greedy accepts the tiny far solid: {:?}",
            greedy.accepted
        );
        let beam = beam_search(&mesh, 1);
        assert_eq!(beam.accepted, greedy.accepted, "width one keeps it too, score-blind like the greedy");
    }

    /// The peak memory is a high-water mark of live fields, not a width-based estimate: a
    /// wider beam holds more live fields, and a width above the reachable state count does not
    /// overstate it.
    #[test]
    fn the_peak_memory_counts_live_fields_not_width() {
        let mesh = l_with_loose_solid();
        assert!(
            beam_search(&mesh, 3).peak_field_bytes > beam_search(&mesh, 1).peak_field_bytes,
            "a wider beam holds more live state fields"
        );
        let part = block(20.0, 20.0, 10.0, [0.0; 3]);
        assert_eq!(
            beam_search(&part, 10).peak_field_bytes,
            beam_search(&part, 3).peak_field_bytes,
            "a width above the reachable state count does not overstate memory"
        );
    }

    #[test]
    fn the_costs_are_reported() {
        let comparison = compare(&l_with_loose_solid(), DEFAULT_BEAM_WIDTH);
        assert!(comparison.beam.fields_sampled > 1, "the target and every candidate field: {:?}", comparison.beam);
        assert!(comparison.beam.unions > 0, "the beam unions as it expands: {:?}", comparison.beam);
        assert!(!comparison.greedy_duration.is_zero(), "the greedy's time is measured");
        assert!(!comparison.beam_duration.is_zero(), "the beam's time is measured");
    }
}
