//! The verified result contract (roadmap 12.4, RM-048): what an import produced, as one
//! classified outcome with the evidence it was decided on — the single definition the runtime
//! report and the corpus accounting both use, so a result never counts differently in the two.
//!
//! The contract's classes are the [feature search](https://stritti.github.io/revmesh/guide/feature-search)
//! success criteria: full parametric, complete hybrid, local/reference partial, opt-in
//! approximation, mesh and unchecked. A class is only asserted when its required evidence was
//! actually measured: anything unverified downgrades to [`OutcomeClass::Unchecked`], never to a
//! weaker success. Evidence that was not measured is `None`, never a silent `false`.

use serde::{Deserialize, Serialize};

/// The schema version of a serialised outcome (the version hook of `revmesh.report/1` and its
/// successors): bump it when the outcome's shape changes.
pub const OUTCOME_SCHEMA: &str = "revmesh.outcome/1";

/// What the import produced, before it is verified: the attempt the contract classifies. The
/// verification evidence decides which class it is; the attempt alone never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attempt {
    /// A fully recognised part, written as one parametric design.
    Full,
    /// A partly recognised part: a parametric body with mesh-backed cuts of its unknown features
    /// (the plugs, roadmap 8.2).
    Hybrid,
    /// Host-rebuilt local features with the untouched source kept as a separate reference. Not
    /// produced by the current import; the contract reserves the class so a future local result
    /// cannot be counted as a new whole-part success.
    LocalPartial,
    /// The opt-in approximate core (the `approximate` import option): never a verified success.
    Approximate,
    /// The mesh fallback: nothing was recognised, or the rebuild failed. The source is preserved
    /// as the mesh body.
    Mesh,
}

/// What the actual host rebuild of a produced design did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostRebuild {
    /// The host rebuilt the design and it matched the source within the whole-model gates.
    Rebuilt,
    /// The host rebuilt it, but off the mesh: the design deviates (the `deviates` rebuild).
    Deviates,
    /// The host could not rebuild the design (a failed rebuild, or the sandbox self-check
    /// refused the staged design).
    Failed,
}

/// The evidence an outcome was decided on. Every field is optional: `None` is *not measured*,
/// not `false` — the classification asserts only what was measured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct OutcomeEvidence {
    /// What the host did with the produced design; `None` when no rebuild ran.
    pub host_rebuild: Option<HostRebuild>,
    /// Whether the whole-model gates passed (the 1% volume rule and the two-way surface
    /// deviation); `None` when they were not measured.
    pub whole_model_gates: Option<bool>,
    /// Whether the local fidelity and edit tests of a local/reference partial passed; `None`
    /// when no local result was measured.
    pub local_gates: Option<bool>,
    /// Whether representative parameter edits rebuilt; `None` when not measured. Recorded as
    /// evidence only: it does not upgrade an outcome by itself.
    pub parameter_edits: Option<bool>,
    /// Whether the result contains duplicated material (the same volume twice). A hybrid that
    /// duplicates material is not a verified partial.
    pub duplicate_material: Option<bool>,
    /// Whether the original source is preserved (as the mesh body, or as a separate reference
    /// for a local partial) — never destructively replaced.
    pub source_preserved: Option<bool>,
    /// The share of the source surface written parametrically, `0..=1`; `None` when not
    /// measured.
    pub parametric_surface_share: Option<f64>,
}

impl OutcomeEvidence {
    /// The evidence of a mesh fallback: the source is preserved, nothing was rebuilt.
    #[must_use]
    pub fn mesh() -> Self {
        Self { source_preserved: Some(true), ..Self::default() }
    }
}

/// The classified outcome of an import, with the evidence it was decided on. Serialised into the
/// report's `details` (schema [`OUTCOME_SCHEMA`]), so a result counts the same everywhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// Always [`OUTCOME_SCHEMA`].
    pub schema: String,
    /// The attempt the classification decided on.
    pub attempt: Attempt,
    /// The classified outcome.
    pub class: OutcomeClass,
    /// The evidence the classification was decided on.
    pub evidence: OutcomeEvidence,
}

impl Outcome {
    /// The outcome of `attempt` decided on `evidence`, with the schema version set.
    #[must_use]
    pub fn new(attempt: Attempt, evidence: &OutcomeEvidence) -> Self {
        Self { schema: OUTCOME_SCHEMA.to_owned(), attempt, class: classify(attempt, evidence), evidence: *evidence }
    }

    /// The outcome of a mesh fallback (the source preserved, nothing rebuilt).
    #[must_use]
    pub fn mesh() -> Self {
        Self::new(Attempt::Mesh, &OutcomeEvidence::mesh())
    }

    /// Re-decides the class on the current evidence, after a caller changed it (the self-check
    /// fills in the host rebuild, the evaluation track the two-way gates and the edits).
    pub fn reclassify(&mut self) {
        self.class = classify(self.attempt, &self.evidence);
    }
}

/// The result classes of the contract (roadmap 12.4, the [feature
/// search](https://stritti.github.io/revmesh/guide/feature-search) success criteria).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeClass {
    /// A fully recognised part the host rebuilt within the whole-model gates.
    FullParametric,
    /// A complete hybrid: a parametric body with mesh-backed cuts of its unknown features, whole
    /// gates passed, no duplicated material.
    CompleteHybrid,
    /// Host-rebuilt local features with the untouched source kept as a separate reference, local
    /// gates passed, no duplicated material.
    LocalPartial,
    /// The opt-in approximation: explicitly not a verified success.
    Approximate,
    /// The mesh fallback (or a produced design that failed its verification): the source is
    /// preserved.
    Mesh,
    /// Nothing was verified: no rebuild ran, or a required gate was not measured. Never counted
    /// as success or failure.
    Unchecked,
}

impl OutcomeClass {
    /// How the class counts (roadmap 12.4): full parametric counts `full`, the two verified
    /// partial subtypes count `partial`, the approximation and the mesh count separately, and
    /// an unverified result never counts as either.
    #[must_use]
    pub fn counting(self) -> &'static str {
        match self {
            Self::FullParametric => "full",
            Self::CompleteHybrid | Self::LocalPartial => "partial",
            Self::Approximate => "approximate",
            Self::Mesh => "mesh",
            Self::Unchecked => "unchecked",
        }
    }
}

/// Classifies `attempt` on `evidence`. The one definition of what counts as a verified result
/// (see [`OutcomeClass`]); deterministic, so every consumer of the contract agrees.
///
/// - The mesh fallback is the mesh: its source is preserved by construction.
/// - The opt-in approximation is the approximation whatever a rebuild said: it is explicitly
///   chosen, never a verified success.
/// - Without a host rebuild nothing is verified: unchecked, whatever the attempt was.
/// - A rebuild that failed falls back to the mesh (the import policy); one that deviates is the
///   opt-in-style approximation, never a verified success.
/// - A full or hybrid result additionally needs its whole-model gates measured and passed; a
///   hybrid or local partial also needs the no-duplicated-material evidence, a local partial the
///   local gates and the preserved source reference. A gate that was not measured leaves the
///   result unchecked, and one that failed it the mesh.
#[must_use]
pub fn classify(attempt: Attempt, evidence: &OutcomeEvidence) -> OutcomeClass {
    if attempt == Attempt::Mesh {
        return OutcomeClass::Mesh;
    }
    if attempt == Attempt::Approximate {
        return OutcomeClass::Approximate;
    }
    match evidence.host_rebuild {
        None => return OutcomeClass::Unchecked,
        Some(HostRebuild::Failed) => return OutcomeClass::Mesh,
        Some(HostRebuild::Deviates) => return OutcomeClass::Approximate,
        Some(HostRebuild::Rebuilt) => {}
    }
    let gates = evidence.whole_model_gates;
    match attempt {
        Attempt::Full => match gates {
            Some(true) => OutcomeClass::FullParametric,
            Some(false) => OutcomeClass::Mesh,
            None => OutcomeClass::Unchecked,
        },
        Attempt::Hybrid => match (gates, evidence.duplicate_material) {
            (Some(true), Some(false)) => OutcomeClass::CompleteHybrid,
            (_, Some(true)) | (Some(false), _) => OutcomeClass::Mesh,
            (_, _) => OutcomeClass::Unchecked,
        },
        Attempt::LocalPartial => match (evidence.local_gates, evidence.duplicate_material, evidence.source_preserved) {
            (Some(true), Some(false), Some(true)) => OutcomeClass::LocalPartial,
            (Some(false), _, _) | (_, Some(true), _) | (Some(true), _, Some(false)) => OutcomeClass::Mesh,
            _ => OutcomeClass::Unchecked,
        },
        Attempt::Approximate => OutcomeClass::Approximate,
        Attempt::Mesh => OutcomeClass::Mesh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outcome of a recognised part the host rebuilt within the gates.
    fn full(gates: Option<bool>) -> OutcomeEvidence {
        OutcomeEvidence { host_rebuild: Some(HostRebuild::Rebuilt), whole_model_gates: gates, ..OutcomeEvidence::default() }
    }

    #[test]
    fn a_full_rebuild_within_the_gates_is_full_parametric() {
        assert_eq!(classify(Attempt::Full, &full(Some(true))), OutcomeClass::FullParametric);
        assert_eq!(Outcome::new(Attempt::Full, &full(Some(true))).class.counting(), "full");
    }

    #[test]
    fn a_full_attempt_without_a_rebuild_is_unchecked() {
        assert_eq!(classify(Attempt::Full, &OutcomeEvidence::default()), OutcomeClass::Unchecked);
    }

    #[test]
    fn gates_not_measured_leave_a_full_result_unchecked() {
        assert_eq!(classify(Attempt::Full, &full(None)), OutcomeClass::Unchecked);
    }

    #[test]
    fn failed_gates_are_the_mesh_whatever_the_attempt() {
        assert_eq!(classify(Attempt::Full, &full(Some(false))), OutcomeClass::Mesh);
    }

    #[test]
    fn a_failed_rebuild_falls_back_to_the_mesh() {
        let failed = OutcomeEvidence { host_rebuild: Some(HostRebuild::Failed), ..OutcomeEvidence::default() };
        assert_eq!(classify(Attempt::Full, &failed), OutcomeClass::Mesh);
        assert_eq!(classify(Attempt::Hybrid, &failed), OutcomeClass::Mesh);
        assert_eq!(Outcome::new(Attempt::Full, &failed).class.counting(), "mesh");
    }

    #[test]
    fn a_deviating_rebuild_is_an_approximation_not_a_success() {
        let deviates = OutcomeEvidence { host_rebuild: Some(HostRebuild::Deviates), ..OutcomeEvidence::default() };
        assert_eq!(classify(Attempt::Full, &deviates), OutcomeClass::Approximate);
        assert_eq!(classify(Attempt::Hybrid, &deviates), OutcomeClass::Approximate);
    }

    #[test]
    fn the_opt_in_approximation_never_counts_as_verified() {
        let evidence =
            OutcomeEvidence { host_rebuild: Some(HostRebuild::Rebuilt), whole_model_gates: Some(true), ..OutcomeEvidence::default() };
        assert_eq!(classify(Attempt::Approximate, &evidence), OutcomeClass::Approximate);
        // Also without any rebuild evidence: the approximation is chosen, never verified.
        assert_eq!(classify(Attempt::Approximate, &OutcomeEvidence::default()), OutcomeClass::Approximate);
    }

    #[test]
    fn the_mesh_fallback_is_the_mesh_whatever_the_evidence_says() {
        assert_eq!(classify(Attempt::Mesh, &OutcomeEvidence::default()), OutcomeClass::Mesh);
        assert_eq!(classify(Attempt::Mesh, &OutcomeEvidence::mesh()), OutcomeClass::Mesh);
        assert_eq!(Outcome::mesh().class, OutcomeClass::Mesh);
        assert_eq!(Outcome::mesh().evidence.source_preserved, Some(true));
    }

    #[test]
    fn a_hybrid_needs_its_gates_and_the_no_duplicate_evidence() {
        let gates = OutcomeEvidence {
            host_rebuild: Some(HostRebuild::Rebuilt),
            whole_model_gates: Some(true),
            duplicate_material: Some(false),
            ..OutcomeEvidence::default()
        };
        assert_eq!(classify(Attempt::Hybrid, &gates), OutcomeClass::CompleteHybrid);
        assert_eq!(Outcome::new(Attempt::Hybrid, &gates).class.counting(), "partial");
        // A hybrid with duplicated material is the mesh, and one whose duplication was not
        // checked is unchecked, never a verified partial.
        let duplicated = OutcomeEvidence { duplicate_material: Some(true), ..gates };
        assert_eq!(classify(Attempt::Hybrid, &duplicated), OutcomeClass::Mesh);
        let unchecked = OutcomeEvidence { duplicate_material: None, ..gates };
        assert_eq!(classify(Attempt::Hybrid, &unchecked), OutcomeClass::Unchecked);
        let no_gates = OutcomeEvidence { whole_model_gates: None, duplicate_material: Some(false), ..gates };
        assert_eq!(classify(Attempt::Hybrid, &no_gates), OutcomeClass::Unchecked);
    }

    #[test]
    fn a_local_partial_needs_local_gates_a_reference_and_no_duplicates() {
        let evidence = OutcomeEvidence {
            host_rebuild: Some(HostRebuild::Rebuilt),
            local_gates: Some(true),
            duplicate_material: Some(false),
            source_preserved: Some(true),
            ..OutcomeEvidence::default()
        };
        assert_eq!(classify(Attempt::LocalPartial, &evidence), OutcomeClass::LocalPartial);
        assert_eq!(Outcome::new(Attempt::LocalPartial, &evidence).class.counting(), "partial");
        assert_eq!(classify(Attempt::LocalPartial, &OutcomeEvidence { local_gates: None, ..evidence }), OutcomeClass::Unchecked);
        assert_eq!(classify(Attempt::LocalPartial, &OutcomeEvidence { source_preserved: Some(false), ..evidence }), OutcomeClass::Mesh);
        assert_eq!(classify(Attempt::LocalPartial, &OutcomeEvidence { duplicate_material: Some(true), ..evidence }), OutcomeClass::Mesh);
    }

    #[test]
    fn parameter_edits_and_surface_share_are_evidence_not_gates() {
        let with_edits = OutcomeEvidence { parameter_edits: Some(false), parametric_surface_share: Some(0.5), ..full(Some(true)) };
        assert_eq!(classify(Attempt::Full, &with_edits), OutcomeClass::FullParametric);
        assert_eq!(Outcome::new(Attempt::Full, &with_edits).evidence.parameter_edits, Some(false));
    }

    #[test]
    fn an_outcome_serialises_and_round_trips() {
        let outcome = Outcome::new(
            Attempt::Hybrid,
            &OutcomeEvidence {
                host_rebuild: Some(HostRebuild::Rebuilt),
                whole_model_gates: Some(true),
                duplicate_material: Some(false),
                parameter_edits: Some(true),
                parametric_surface_share: Some(0.75),
                ..OutcomeEvidence::default()
            },
        );
        let json = serde_json::to_string(&outcome).expect("serialises");
        let back: Outcome = serde_json::from_str(&json).expect("parses back");
        assert_eq!(back, outcome);
        assert_eq!(back.schema, OUTCOME_SCHEMA);
        assert_eq!(back.class, OutcomeClass::CompleteHybrid);
    }

    #[test]
    fn the_classes_serialise_to_stable_snake_case() {
        assert_eq!(serde_json::to_string(&OutcomeClass::FullParametric).expect("serialises"), "\"full_parametric\"");
        assert_eq!(serde_json::to_string(&OutcomeClass::CompleteHybrid).expect("serialises"), "\"complete_hybrid\"");
        assert_eq!(serde_json::to_string(&OutcomeClass::LocalPartial).expect("serialises"), "\"local_partial\"");
        assert_eq!(serde_json::to_string(&Attempt::LocalPartial).expect("serialises"), "\"local_partial\"");
        assert_eq!(serde_json::to_string(&HostRebuild::Deviates).expect("serialises"), "\"deviates\"");
    }

    #[test]
    fn every_class_counts_and_the_partial_subtypes_count_together() {
        let counting = [
            OutcomeClass::FullParametric.counting(),
            OutcomeClass::CompleteHybrid.counting(),
            OutcomeClass::LocalPartial.counting(),
            OutcomeClass::Approximate.counting(),
            OutcomeClass::Mesh.counting(),
            OutcomeClass::Unchecked.counting(),
        ];
        assert_eq!(counting, ["full", "partial", "partial", "approximate", "mesh", "unchecked"]);
    }
}
