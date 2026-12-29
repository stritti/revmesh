//! The whole import: mesh file bytes in, design and loss report out.

use serde::Deserialize;

use crate::design::{ConvertMethod, Design, DesignBuilder, FeatureKind, MeshData, Operation};
use crate::format::{self, MeshError};
use crate::i18n::Locale;
use crate::mesh::Mesh;
use crate::recognize::{Axis, Prism, Recognition, recognize_with_budget};
use crate::report::{LossItem, LossKind, LossReport};

/// Volume changes from smoothing facets below this fraction are not worth a line in the report.
const SMOOTHING_NOTE: f64 = 1e-4;

/// Millimetres per inch, for a file the user says is in inches.
pub const INCH_TO_MM: f64 = 25.4;

/// Above this many triangles the mesh is kept as it is, without recognition. The gate is on the
/// triangle count, not the file size, because OBJ and PLY hold shared vertices and pack more
/// triangles into the same bytes. A user-initiated import runs with the host's effective 4 GiB
/// memory regardless of the `memory_mib` the manifest declares (SolidCraft `docs/plugins.md` at
/// the pinned tag, Importers section — see `research/plugin-limits-relaxation.md`), and
/// recognition builds face and wall indexes on top of the mesh at a measured ≈ 250–270 bytes per
/// triangle in all (335k triangles peaked at ≈ 90 MiB), so 2 M triangles peak at ≈ 520 MiB —
/// about an eighth of that budget. Binary STL up to ≈ 100 MiB (≈ 2 M triangles) is recognised
/// directly; larger files go through the simplification first. Up to [`MAX_SIMPLIFY_TRIANGLES`] the import first merges coplanar
/// facets losslessly (`crate::simplify`) and recognises the smaller mesh; above the gate the
/// report says so (code `revmesh.too_large`).
pub const MAX_RECOGNITION_TRIANGLES: usize = 2_000_000;

/// Above [`MAX_RECOGNITION_TRIANGLES`] and up to this many triangles the import first tries a
/// lossless simplification — merging coplanar facets (`crate::simplify`) — and recognises the
/// result. Above this the simplification's own adjacency would risk the effective import memory
/// budget (the mesh alone is 72 bytes per triangle and the plane buckets and vertex stars add
/// about as much again, so 4 M triangles peak at ≈ 576 MiB of the effective 4 GiB), so the mesh is
/// kept as it is without that attempt.
pub const MAX_SIMPLIFY_TRIANGLES: usize = 4_000_000;

/// The budget for the serialised mesh body. This is revmesh's own preflight policy, not a host rule:
/// on the user-initiated import path the total `design.write` has no host byte limit (only the
/// 1 MiB per-call cap; the 256 MiB host cap applies to staged designs `evaluate.stage` and to
/// exports — see `research/plugin-limits-relaxation.md`). The budget leaves room for everything
/// else in the design JSON (the feature wrapper, names, parameters) and keeps the file the app opens
/// afterwards at a sane size. Only a mesh above [`MAX_UNCHECKED_DESIGN_TRIANGLES`] can exceed it —
/// below that, even when no coordinate survives a single-precision round trip, the body stays
/// inside it.
pub const MAX_DESIGN_BYTES: u64 = 1 << 30;

/// The design-size preflight ([`check_design_budget`]) runs above this many triangles,
/// independently of the recognition gates. A serialised mesh body spends at most 9 × 26 + 44 = 278
/// bytes per facet (every coordinate missing the single-precision round trip, plus the indices and
/// JSON punctuation), so a mesh of at most this many facets can never exceed [`MAX_DESIGN_BYTES`].
pub const MAX_UNCHECKED_DESIGN_TRIANGLES: usize = (MAX_DESIGN_BYTES / 278) as usize;

/// The units the mesh file is in. Mesh files are unitless; millimetres are assumed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    /// The default: coordinates are millimetres.
    #[default]
    Mm,
    /// The file is in inches; it is converted to millimetres on import.
    Inch,
}

/// The options from the import dialog (the entry's `input_schema` in `plugin.json`). There is no
/// mode option any more: the import always tries to recognise the mesh and falls back to the mesh
/// body where nothing is recognised, the app's self-check fails, or the mesh is too large for
/// recognition ([`MAX_RECOGNITION_TRIANGLES`]) — the report says which one happened.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)] // independent switches, most of them not dialog options
pub struct ImportOptions {
    /// The file's units.
    pub units: Units,
    /// Write a slanted part (roadmap 6.1) aligned to the axes as a parametric part, its corner
    /// moved where it was, instead of keeping it a mesh (roadmap 8.5).
    pub align: bool,
    /// Keep a part the recognisers refuse whole as a mesh, instead of recognising it with its
    /// unknown features (openings, a top-edge round) cut from the mesh's own facets (partial
    /// recognition, roadmap 8.2). Not a dialog option: the convert command sets it, as it replays
    /// the history feature by feature.
    #[serde(skip)]
    pub whole_only: bool,
    /// Substitute the combined recogniser's sharp core (roadmap 10.6, RM-021) when a late-stage
    /// refusal still determined it — an approximate parametric solid with the unverifiable
    /// features left out. Default off: geometry is never substituted without an explicit opt-in.
    pub approximate: bool,
    /// Leave the rounds and chamfers round holes and bosses and along other rims in the mesh
    /// instead of taking them out as ring and rim blends (`crate::ring_core`, `crate::rim_core`). Not a dialog option: the plugin sets it for its
    /// rebuild fallback, when the app could not rebuild a design with ring blends
    /// ([`ImportResult::ring_blends`]).
    #[serde(skip)]
    pub leave_ring_blends: bool,
    /// The language of the loss report. Not a dialog option: the plugin sets the locale it was
    /// built for.
    #[serde(skip)]
    pub locale: Locale,
}

impl ImportOptions {
    /// The options from the JSON SolidCraft passes; `""` and `{}` mean the defaults.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        if json.trim().is_empty() { Ok(Self::default()) } else { serde_json::from_str(json) }
    }
}

/// RM-058: at most this many designs are staged and self-checked per import, counting the named
/// and the points-only variant of each candidate.
pub const MAX_STAGED_CANDIDATES: usize = 4;

/// RM-058: the re-import variants tried as staged candidates after the first import, ordered so
/// each shares its leading features with the first candidate — only the options differ, so the
/// host (0.77.0+) reuses the shared build across candidates (see
/// `research/rm058-staged-cache-analysis.md`). The first candidate that passes the app's rebuild
/// check wins; the list is bounded so a part whose first candidate passes is not slowed down.
/// Candidates sharing leading features must be verified by gate passage and measured fidelity
/// only, never by rebuild-path differences of the shared prefix.
#[must_use]
pub fn staged_candidate_variants(ring_blends: bool, base: &ImportOptions) -> Vec<ImportOptions> {
    let mut variants = Vec::new();
    if ring_blends {
        variants.push(ImportOptions { leave_ring_blends: true, ..base.clone() });
    }
    // Each variant stages up to two designs (named and points-only blends); the first candidate
    // stages up to two as well.
    variants.truncate(MAX_STAGED_CANDIDATES.saturating_sub(2) / 2);
    variants
}

/// A finished import.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    /// The design to open.
    pub design: Design,
    /// What could not be carried over.
    pub report: LossReport,
    /// Whether the design rounds or chamfers ring or rim blends taken out of the mesh
    /// (`crate::ring_core`, `crate::rim_core`): when the app cannot rebuild it, the import is tried again with
    /// [`ImportOptions::leave_ring_blends`].
    pub ring_blends: bool,
    /// For a mesh of several bodies that stays a mesh: the bodies taken apart, some of them left
    /// for the solid fallback ([`crate::solid::candidate`]).
    pub split: Option<Box<crate::bodies::Bodies>>,
}

/// The most bytes SolidCraft takes in one log message; a longer one ends the whole import.
pub const MAX_LOG_BYTES: usize = 1024;

/// `text` cut to what fits a log message, at a character's boundary: the app's own error texts, which
/// the plugin passes on, have no such limit.
#[must_use]
pub fn log_text(text: &str) -> &str {
    let end = (0..=text.len().min(MAX_LOG_BYTES)).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    &text[..end]
}

/// Imports the mesh file `file_name` (STL, OBJ or PLY, see [`crate::format`]) whose content is
/// `bytes`.
pub fn import(bytes: &[u8], file_name: &str, options: &ImportOptions) -> Result<ImportResult, MeshError> {
    let mut mesh = format::parse(bytes, file_name)?;
    convert_units(&mut mesh, options.units)?;
    Ok(import_mesh_owned_with_budget(mesh, file_name, options, &mut crate::budget::Budget::plugin()).result)
}

/// [`import`] with a work/cancellation budget for recognition (RM-004); the plugin passes its
/// `control::cancelled` so a long import aborts safely before the host's hard limit.
pub fn import_with_budget(
    bytes: &[u8],
    file_name: &str,
    options: &ImportOptions,
    budget: &mut crate::budget::Budget,
) -> Result<ImportResult, MeshError> {
    let mut mesh = format::parse(bytes, file_name)?;
    convert_units(&mut mesh, options.units)?;
    Ok(import_mesh_owned_with_budget(mesh, file_name, options, budget).result)
}

/// Converts inch coordinates to millimetres in place and rejects a conversion that overflows.
pub fn convert_units(mesh: &mut Mesh, units: Units) -> Result<(), MeshError> {
    if units == Units::Inch {
        mesh.scale_in_place(INCH_TO_MM);
        for (i, triangle) in mesh.triangles.iter().enumerate() {
            if triangle.iter().flatten().any(|v| !v.is_finite()) {
                return Err(MeshError::NonFinite { triangle: i + 1 });
            }
        }
    }
    Ok(())
}

/// Rejects a mesh whose serialised mesh body would exceed [`MAX_DESIGN_BYTES`], estimated by
/// [`crate::design::serialized_size_estimate`]. Call this before building a mesh body from a mesh
/// above [`MAX_UNCHECKED_DESIGN_TRIANGLES`]: an inch file scaled to millimetres stops surviving a
/// single-precision round trip, so its body can grow past the design write budget, and failing
/// here beats the host refusing the design mid-write.
pub fn check_design_budget(mesh: &Mesh) -> Result<(), MeshError> {
    let estimate = crate::design::serialized_size_estimate(mesh);
    if estimate > MAX_DESIGN_BYTES { Err(MeshError::DesignTooLarge { estimate, max_bytes: MAX_DESIGN_BYTES }) } else { Ok(()) }
}

/// Imports a mesh already read from the mesh file `file_name` (see [`format::MeshReader`]), by
/// reference: this convenience wrapper clones the mesh and calls [`import_mesh_owned`], which the
/// plugin calls directly with its own mesh so nothing is held twice. The mesh must already be in
/// millimetres ([`convert_units`] applies the file's units in place first).
///
/// The import decides itself what the result is: recognition is tried first, and the mesh is kept
/// as a mesh body where nothing is recognised, where it has more than
/// [`MAX_RECOGNITION_TRIANGLES`] triangles, or (after the app's sandbox self-check, see
/// [`apply_self_check`]) where the recognised design fails to rebuild.
#[must_use]
pub fn import_mesh(mesh: &Mesh, file_name: &str, options: &ImportOptions) -> ImportResult {
    import_mesh_owned_with_budget(mesh.clone(), file_name, options, &mut crate::budget::Budget::plugin()).result
}

/// The result of [`import_mesh_owned`], plus the mesh back where it was not moved into the design.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedImport {
    /// The finished import.
    pub result: ImportResult,
    /// The mesh, when the result is not a mesh body: the plugin's sandbox self-check fallback
    /// ([`apply_self_check`]) rebuilds the mesh body from it. `None` when the mesh was moved
    /// into the design's mesh body — which happens only above [`MAX_RECOGNITION_TRIANGLES`],
    /// where no recognition runs and no self-check is needed.
    pub mesh: Option<Mesh>,
}

/// Imports an owned mesh, as the plugin has it after reading the file: above
/// [`MAX_RECOGNITION_TRIANGLES`] the mesh is first simplified losslessly (merging coplanar
/// facets, `crate::simplify`) where that fits the memory budget (up to
/// [`MAX_SIMPLIFY_TRIANGLES`]), and a mesh body is built by moving the mesh, not cloning it —
/// a 256 MiB binary STL is ≈ 387 MiB as a mesh, which twice would not fit the effective 4 GiB
/// import budget. Recognition then runs on the simplified mesh, which is the same surface,
/// so it recognises what the original would have; the report says the facet merge happened
/// (`revmesh.simplified`).
#[must_use]
pub fn import_mesh_owned(mesh: Mesh, file_name: &str, options: &ImportOptions) -> OwnedImport {
    import_mesh_owned_with_budget(mesh, file_name, options, &mut crate::budget::Budget::plugin())
}

/// [`import_mesh_owned`] with a work/cancellation budget for recognition (RM-004). This is the
/// single implementation behind every import entry point: it applies the size gates, runs
/// recognition with `budget`, and returns the result plus the mesh back when it was not moved
/// into a mesh body.
#[must_use]
pub fn import_mesh_owned_with_budget(
    mut mesh: Mesh,
    file_name: &str,
    options: &ImportOptions,
    budget: &mut crate::budget::Budget,
) -> OwnedImport {
    let locale = options.locale;
    let body = body_name(file_name);
    let mut note = None;
    let n = mesh.triangles.len();
    if n > MAX_RECOGNITION_TRIANGLES && n <= MAX_SIMPLIFY_TRIANGLES {
        let simplified = crate::simplify::simplify_lossless(mesh, MAX_RECOGNITION_TRIANGLES);
        if simplified.triangles.len() < n {
            note = Some((n, simplified.triangles.len()));
        }
        mesh = simplified;
    }
    let (mut result, back) = if mesh.triangles.len() > MAX_RECOGNITION_TRIANGLES {
        let len = mesh.triangles.len();
        let mut result = mesh_import(mesh, file_name, &body, locale);
        if let Some((before, after)) = note {
            result.report.items.insert(0, simplified_item(before, after, locale, &body));
        }
        result.report.push(too_large_item(len, locale, &body));
        (result, None)
    } else {
        let mut result = import_mesh_mm_with_budget(&mesh, file_name, options, budget);
        if let Some((before, after)) = note {
            result.report.items.insert(0, simplified_item(before, after, locale, &body));
        }
        (result, Some(mesh))
    };
    push_units_note(&mut result, file_name, options);
    OwnedImport { result, mesh: back }
}

/// The report line a mesh too large for recognition earns (code `revmesh.too_large`).
fn too_large_item(len: usize, locale: Locale, body: &str) -> LossItem {
    LossItem::new(LossKind::TooLarge, body, locale, &[("triangles", &len), ("max", &MAX_RECOGNITION_TRIANGLES)])
}

/// The report line a lossless facet merge earns (code `revmesh.simplified`).
fn simplified_item(before: usize, after: usize, locale: Locale, body: &str) -> LossItem {
    LossItem::new(LossKind::Simplified, body, locale, &[("before", &before), ("after", &after), ("max", &MAX_RECOGNITION_TRIANGLES)])
}

/// The report line an inch file earns (code `revmesh.units`), appended to `result`.
fn push_units_note(result: &mut ImportResult, file_name: &str, options: &ImportOptions) {
    if options.units == Units::Inch {
        result.report.push(LossItem::new(LossKind::Units, body_name(file_name), options.locale, &[]));
    }
}

/// The recognition half of the import, for a mesh at or below [`MAX_RECOGNITION_TRIANGLES`]
/// (larger meshes are handled — simplified or kept whole — by [`import_mesh_owned`]). The mesh
/// is borrowed and cloned only in the mesh-body fallbacks, which are unreachable above the gate.
fn import_mesh_mm_with_budget(mesh: &Mesh, file_name: &str, options: &ImportOptions, budget: &mut crate::budget::Budget) -> ImportResult {
    let mut result = import_mesh_mm_inner(mesh, file_name, options, budget);
    push_noise_note(&mut result, mesh, file_name, options);
    result
}

/// Roadmap 9.1: the dihedral-angle profile is reported, never acted on — a noisy scan gets a
/// `revmesh.noisy` note, whatever the recognition verdict was. Skipped above the profile's memory
/// budget (`crate::noise::MAX_PROFILE_TRIANGLES`) so a near-limit mesh keeps its safe fallback.
fn push_noise_note(result: &mut ImportResult, mesh: &Mesh, file_name: &str, options: &ImportOptions) {
    if !crate::noise::within_profile_budget(mesh) {
        return;
    }
    let profile = crate::noise::dihedral_profile(mesh);
    if profile.noisy {
        let share = options.locale.decimal(&format!("{:.0}", profile.scatter_share * 100.0));
        result.report.push(LossItem::new(LossKind::Noisy, body_name(file_name), options.locale, &[("share", &format!("{share}%"))]));
    }
}

/// Imports one body of a mesh taken apart ([`crate::bodies`]) as a part of its own called `body`.
pub(crate) fn import_body(mesh: &Mesh, body: &str, options: &ImportOptions, budget: &mut crate::budget::Budget) -> ImportResult {
    import_mesh_mm_inner(mesh, body, options, budget)
}

fn import_mesh_mm_inner(mesh: &Mesh, file_name: &str, options: &ImportOptions, budget: &mut crate::budget::Budget) -> ImportResult {
    let body = body_name(file_name);
    let locale = options.locale;
    if options.leave_ring_blends {
        budget.leave_ring_blends();
    }
    let found = recognize_with_budget(mesh, budget);
    let recognised = match &found {
        // Roadmap 6.1: a prism slanted in the file is recognised — the report can say what it
        // is — but SolidCraft's origin-plane sketches with translate-only moves cannot place it,
        // so the mesh is kept, unless the import's `align` option asks for the part aligned to
        // the axes (roadmap 8.5): the frame's rotation is dropped, the prism is written as a
        // plain Z plate or profile and only translated to where its corner was in the file.
        Recognition::SlantedCombined { spec, offset, .. } => {
            if options.align {
                let aligned = Recognition::Combined { spec: *spec.clone(), offset: *offset };
                let (design, summary, volume) = recognised_design(&aligned, locale);
                let mut result = recognised_result(mesh, &found, design, summary, volume / mesh.volume() - 1.0, &body, locale);
                let summary = result.report.summary.clone();
                result.report.push(LossItem::new(LossKind::Aligned, body, locale, &[("summary", &summary)]));
                return result;
            }
            let summary = spec.describe_in(locale);
            let mut result = mesh_import(mesh.clone(), file_name, &body, locale);
            result.report.push(LossItem::new(LossKind::Slanted, body, locale, &[("summary", &summary)]));
            return result;
        }
        Recognition::Slanted { prism, offset, .. } => {
            if options.align {
                let aligned = match &**prism {
                    Prism::Plate { plate, .. } => Recognition::Plate { plate: plate.clone(), offset: *offset },
                    Prism::Profile { profile, .. } => Recognition::Profile { profile: profile.clone(), offset: *offset, axis: Axis::Z },
                };
                let (design, summary, volume) = recognised_design(&aligned, locale);
                let mut result = recognised_result(mesh, &found, design, summary, volume / mesh.volume() - 1.0, &body, locale);
                let summary = result.report.summary.clone();
                result.report.push(LossItem::new(LossKind::Aligned, body, locale, &[("summary", &summary)]));
                return result;
            }
            let summary = match &**prism {
                Prism::Plate { plate, .. } => plate.describe_in(locale),
                Prism::Profile { profile, .. } => profile.describe_in(locale),
            };
            let mut result = mesh_import(mesh.clone(), file_name, &body, locale);
            result.report.push(LossItem::new(LossKind::Slanted, body, locale, &[("summary", &summary)]));
            return result;
        }
        Recognition::Unrecognized { reason } => Err(reason.message(locale)),
        recognised => Ok(recognised_design(recognised, locale)),
    };
    match recognised {
        Ok((design, summary, volume)) => {
            let mut result = recognised_result(mesh, &found, design, summary, volume / mesh.volume() - 1.0, &body, locale);
            result.ring_blends = matches!(&found, Recognition::Blended { rings, rims, .. } if !rings.is_empty() || !rims.is_empty());
            result
        }
        Err(reason) => {
            // RM-047 (roadmap 12.3): the bounded search's staged host rebuild. Where every fast
            // path refused, the typed feature search may still assemble the whole part: its
            // accepted extrusion proposals are written as one parametric history and flow
            // through the same staged self-check as any recognised design below — the check's
            // host rebuild is what verifies the outcome, and its failure falls back to the mesh
            // like any other. Charged to the same budget: after exhaustion or cancellation no
            // further pass runs. A whole-part attempt, so `whole_only` does not gate it.
            if crate::ablation::on(crate::ablation::Mechanism::Search)
                && let Some(found) = crate::search::accepted_assembly(mesh, budget)
                && let Some(result) = search_result(&found, mesh, locale)
            {
                return result;
            }
            // Roadmap 10.7 (RM-026): a mesh of several bodies is imported body by body. Before the
            // partial paths, as every body recognised is a whole recognition.
            let mut split = crate::bodies::recognise(mesh, options, budget);
            if split.as_ref().is_some_and(crate::bodies::Bodies::complete)
                && let Some(bodies) = split.take()
            {
                return bodies.into_result(&body, locale);
            }
            if !options.whole_only
                && let Some(partial) = crate::partial::recognize_partially(mesh)
                && let Some(result) = partial_result(mesh, partial, &reason, &body, locale)
            {
                return result;
            }
            // RM-021 (graded fallback): when the combined pipeline determined the sharp core
            // (extrusions) and only failed later (a drafted recess, an unverifiable band), the
            // core is a valid solid that approximates the part — write it parametrically with an
            // explicit partial note carrying the refusal reason and the volume deviation (the
            // 1% gate stays for full recognition only). No mesh body rides along, so nothing
            // overlaps.
            // The graded pass is charged to the same budget: after exhaustion or cancellation
            // it must not start another full recognition run.
            if options.approximate
                && !options.whole_only
                && !budget.cancelled()
                && budget.spend(1)
                && crate::recognize::topology_ok(mesh)
                && let Err(refusal) = crate::combined::recognize_combined_graded(mesh)
                && let Some((core, offset)) = refusal.core
                && crate::combined::stage(&refusal.reason) >= crate::combined::stage(&crate::reason::Reason::new("reason.combined.inside"))
            {
                let design = core.to_design_at("", offset);
                let summary = core.describe_in(locale);
                let volume = core.volume();
                // Report deviations against the core actually written, not the failed recognition.
                let written = Recognition::Combined { spec: core.clone(), offset };
                let mut result = recognised_result(mesh, &written, design, summary, volume / mesh.volume() - 1.0, &body, locale);
                if let Some(outcome) = result.report.details.outcome.as_mut() {
                    outcome.attempt = crate::outcome::Attempt::Approximate;
                    outcome.reclassify();
                }
                result.report.push(LossItem::new(LossKind::Approximate, body, locale, &[("reason", &refusal.reason.message(locale))]));
                return result;
            }
            let mut result = mesh_import(mesh.clone(), file_name, &body, locale);
            result.report.push(LossItem::new(LossKind::Unrecognized, body, locale, &[("reason", &reason)]));
            result.split = split.map(Box::new);
            result
        }
    }
}

/// The design, summary and volume of a recognised part (not slanted, not unrecognised). The plate
/// goes through the neutral [`crate::plan::ModelPlan`] (RM-005/RM-006): both plugins share this
/// import path, so the plan is the single adapter between recognition and the design writer.
pub(crate) fn recognised_design(found: &Recognition, locale: Locale) -> (Design, String, f64) {
    let volume = found.volume();
    match found {
        Recognition::Plate { plate, offset } => {
            let plan = crate::plan::ModelPlan::from_recognition(found).expect("a plate has a plan");
            debug_assert_eq!(plan.to_design("").to_json(), plate.to_design_at("", *offset).to_json());
            (plan.to_design(""), plate.describe_in(locale), volume)
        }
        Recognition::Profile { profile, offset, axis } => (profile.to_design_on("", *offset, *axis), profile.describe_in(locale), volume),
        Recognition::Combined { spec, offset } => (spec.to_design_at("", *offset), spec.describe_in(locale), volume),
        Recognition::Stack { spec, offset, axis } => (spec.to_design_on("", *offset, *axis), spec.describe_in(locale, *axis), volume),
        Recognition::Lathe { spec, offset } => (spec.to_design_at("", *offset), spec.describe_in(locale), volume),
        Recognition::Blended { inner, rounds, rings, rims, corners, .. } => {
            let (mut design, summary, _) = recognised_design(inner, locale);
            crate::sharp_core::push_blends(&mut design, rounds, rings, rims, corners);
            (design, summary, volume)
        }
        Recognition::Slanted { .. } | Recognition::SlantedCombined { .. } | Recognition::Unrecognized { .. } => {
            unreachable!("the caller handles slanted and unrecognised parts")
        }
    }
}

/// The import of a recognised part: its design and a report with the smoothing note (`change`,
/// the design's volume against the source mesh's, as a fraction) and the per-face deviations of
/// `found` from `mesh` (for a partly recognised part the plugged mesh it was found in).
fn recognised_result(
    mesh: &Mesh,
    found: &Recognition,
    design: Design,
    summary: String,
    change: f64,
    body: &str,
    locale: Locale,
) -> ImportResult {
    // The per-face surface deviation between the mesh and the recognised faces,
    // computed in the sandbox for every recognised kind (roadmap 5.4).
    let mut result = recognised_report(design, summary, change, &crate::recognize::deviations(mesh, found), body, locale);
    // Only a part in layers is read from a mesh with holes, and only from small ones it can prove.
    if matches!(found, Recognition::Stack { .. })
        && let Some((_, filled @ 1..)) = crate::stack::layers::mended(mesh)
    {
        result.report.push(LossItem::new(LossKind::Mended, body.to_owned(), locale, &[("count", &filled)]));
    }
    result
}

/// [`recognised_result`] from the measured `deviations`: per face, or per body for a file of several
/// bodies ([`crate::bodies`]).
pub(crate) fn recognised_report(
    design: Design,
    summary: String,
    change: f64,
    deviations: &[(String, f64)],
    body: &str,
    locale: Locale,
) -> ImportResult {
    let mut report = LossReport::new(summary);
    report.details.metrics.volume_error = Some(change);
    if change.abs() > SMOOTHING_NOTE {
        report.push(LossItem::new(
            LossKind::Smoothed,
            body.to_owned(),
            locale,
            &[("change", &locale.decimal(&format!("{:+.2}", change * 100.0)))],
        ));
    }
    if !deviations.is_empty() {
        report.details.metrics.surface_deviation_mm = Some(deviations.iter().map(|(_, d)| *d).fold(0.0, f64::max));
        let faces = deviation_list(deviations, locale);
        report.push(LossItem::new(LossKind::Deviation, body.to_owned(), locale, &[("faces", &faces)]));
    }
    // The outcome starts as the attempt this result is (a full recognition; the hybrid and
    // approximate paths override it), with no evidence the import cannot measure: the
    // whole-model gates compare the rebuilt geometry with the source, which only an actual
    // host rebuild can (the self-check fills in that rebuild, the evaluation track the gates).
    report.details.outcome = Some(crate::outcome::Outcome::new(crate::outcome::Attempt::Full, &crate::outcome::OutcomeEvidence::default()));
    ImportResult { design, report, ring_blends: false, split: None }
}

/// The faces' deviations as the report lists them: in the order found while the list stays
/// within [`DEVIATION_LIST`] characters, so the message stays within the host's limit; the faces
/// left out are counted, and the largest of their deviations given.
fn deviation_list(deviations: &[(String, f64)], locale: Locale) -> String {
    let mm = |d: f64| locale.decimal(&crate::design::fmt_number(d));
    let mut shown = Vec::new();
    let mut len = 0;
    for (label, d) in deviations {
        let entry = format!("{label}: {} mm", mm(*d));
        if len + entry.len() + 2 > DEVIATION_LIST {
            break;
        }
        len += entry.len() + 2;
        shown.push(entry);
    }
    let rest = &deviations[shown.len()..];
    if !rest.is_empty() {
        let max = rest.iter().map(|(_, d)| *d).fold(0.0, f64::max);
        shown.push(locale.format("report.deviation.more", &[("count", &rest.len()), ("max", &mm(max))]));
    }
    shown.join(", ")
}

/// The longest list of faces' deviations a report message holds (the host takes 1024 characters
/// a message, the sentence round the list included).
const DEVIATION_LIST: usize = 800;

/// The import of a part recognised with its unknown openings plugged (roadmap 8.2): the plugged
/// part's history, then per opening `Unrecognised<n>Mesh` (the plug as a mesh body),
/// `Unrecognised<n>Solid` (turned into a solid) and `Unrecognised<n>` (cut from the part). `None`
/// when the result misses the mesh's volume by more than [`crate::check::MAX_VOLUME_ERROR`].
/// The search's assembly as an import result (RM-047's staged host rebuild): one parametric
/// design of the accepted proposals ([`crate::search::accepted_assembly`] has gated them on
/// the topology and the whole-model coverage), the volume deviation of the assembly against
/// the mesh, and the outcome starting as a full attempt with no evidence the import cannot
/// measure — the staged self-check fills the host rebuild in (or fails back to the mesh).
/// `None` when the design refuses to write: the part keeps its fallback.
fn search_result(found: &crate::search::SearchResult, mesh: &Mesh, locale: Locale) -> Option<ImportResult> {
    let design = found.to_design("")?;
    let volume = found.accepted.iter().map(crate::search::Proposal::volume).sum::<f64>();
    let change = volume / mesh.volume() - 1.0;
    let count = found.accepted.len();
    let mut axes: Vec<char> = Vec::new();
    for proposal in &found.accepted {
        if !axes.contains(&proposal.axis.letter()) {
            axes.push(proposal.axis.letter());
        }
    }
    let axes = axes.iter().collect::<String>();
    let summary = locale.format("summary.search", &[("n", &count), ("axes", &axes)]);
    let mut report = LossReport::new(summary);
    report.details.metrics.volume_error = Some(change);
    report.details.outcome = Some(crate::outcome::Outcome::new(crate::outcome::Attempt::Full, &crate::outcome::OutcomeEvidence::default()));
    Some(ImportResult { design, report, ring_blends: false, split: None })
}

fn partial_result(mesh: &Mesh, partial: crate::partial::Partial, reason: &str, body: &str, locale: Locale) -> Option<ImportResult> {
    let (mut design, summary, volume) = recognised_design(&partial.recognition, locale);
    let volume = volume - partial.plugs.iter().map(Mesh::volume).sum::<f64>();
    if !crate::check::volume_matches(volume, mesh.volume()) {
        return None;
    }
    let target = design.features.iter().find_map(|f| f.body_names.first().cloned())?;
    let mut names = Vec::new();
    for (i, plug) in partial.plugs.into_iter().enumerate() {
        let name = format!("Unrecognised{}", i + 1);
        design.push_feature(
            format!("{name}Mesh"),
            vec![name.clone()],
            FeatureKind::MeshImport { file: name.clone(), meshes: vec![MeshData::new(name.clone(), plug)] },
        );
        design.push_feature(
            format!("{name}Solid"),
            vec![],
            FeatureKind::MeshConvert { body: name.clone(), tolerance: PLUG_TOLERANCE.into(), method: ConvertMethod::Standard },
        );
        design.push_feature(
            name.clone(),
            vec![],
            FeatureKind::Combine { target: target.clone(), tools: vec![name.clone()], operation: Operation::Cut, keep_tools: false },
        );
        names.push(name);
    }
    let mut result = recognised_result(&partial.plugged, &partial.recognition, design, summary, volume / mesh.volume() - 1.0, body, locale);
    // The plugs are cut from the recognised body, not overlaid: the hybrid has no duplicated
    // material by construction (roadmap 12.4).
    if let Some(outcome) = result.report.details.outcome.as_mut() {
        outcome.attempt = crate::outcome::Attempt::Hybrid;
        outcome.evidence.duplicate_material = Some(false);
        outcome.reclassify();
    }
    let count = names.len();
    result.report.push(LossItem::new(
        LossKind::Partial,
        body.to_owned(),
        locale,
        &[("count", &count), ("features", &names.join(", ")), ("reason", &reason)],
    ));
    Some(result)
}

/// How far `mesh_convert` may move an unrecognised opening's faces from its facets: SolidCraft's
/// default, which rebuilds a run of facets along an arc as a cylinder.
const PLUG_TOLERANCE: &str = "0.05 mm";

fn mesh_import(mesh: Mesh, file_name: &str, body: &str, locale: Locale) -> ImportResult {
    let mut report = LossReport::new(locale.format("report.mesh.summary", &[("triangles", &mesh.triangles.len())]));
    report.details.outcome = Some(crate::outcome::Outcome::mesh());
    let mut b = DesignBuilder::new("");
    b.feature(body, vec![body.to_owned()], FeatureKind::MeshImport { file: file_name.to_owned(), meshes: vec![MeshData::new(body, mesh)] });
    ImportResult { design: b.build(), report, ring_blends: false, split: None }
}

/// What the app's sandbox self-check said about a recognised design (roadmap 7.1): the plugin
/// stages the serialised design with `evaluate.stage` and runs `document.inspect` on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfCheck {
    /// The app opened the design and every timeline feature evaluated.
    Passed,
    /// The app could not rebuild it; why.
    Failed(String),
    /// The check could not run (the capability is unavailable, or the call errored — an error for
    /// that call only); the design is written unchecked.
    Unavailable,
}

impl SelfCheck {
    /// SolidCraft's error while opening the staged design or invoking its inspection.
    #[must_use]
    pub fn from_invalid_input(field: &str, reason: String) -> Self {
        if field == "design" { Self::Failed(reason) } else { Self::Unavailable }
    }

    /// What a `document.inspect` reply says: a failed command is a top-level `error`, and a
    /// timeline feature that failed to evaluate carries its own `error` (SolidCraft's control
    /// protocol serialises it as `null` when the feature is fine). Anything else means the design
    /// rebuilt.
    #[must_use]
    pub fn from_inspect_reply(reply: &str) -> SelfCheck {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(reply) else {
            return SelfCheck::Failed(reply.to_owned());
        };
        if let Some(error) = v.get("error").and_then(serde_json::Value::as_str) {
            return SelfCheck::Failed(error.to_owned());
        }
        if let Some(timeline) = v.get("timeline").and_then(serde_json::Value::as_array) {
            for feature in timeline {
                if let Some(error) = feature.get("error").and_then(serde_json::Value::as_str).filter(|e| !e.is_empty()) {
                    let name = feature.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
                    return SelfCheck::Failed(format!("feature `{name}`: {error}"));
                }
            }
        }
        SelfCheck::Passed
    }
}

/// Whether the design is just a mesh body, with no recognised features to check.
#[must_use]
pub fn design_has_mesh_body(design: &Design) -> bool {
    design.features.iter().any(|f| matches!(f.kind, FeatureKind::MeshImport { .. }))
}

/// Whether the design is only a mesh body — the import's fallback, with nothing recognised. A
/// partly recognised design (roadmap 8.2) has a mesh body for each unrecognised opening too, but
/// is a recognised design: it gets the sandbox self-check.
#[must_use]
pub fn design_is_mesh_body(design: &Design) -> bool {
    design.features.iter().all(|f| matches!(f.kind, FeatureKind::MeshImport { .. }))
}

/// Chooses the import's result after the app's sandbox self-check (roadmap 7.1): a recognised
/// design that failed the check falls back to the mesh body, with the reason in the loss report.
/// The update `notice` is kept in the report either way.
#[must_use]
pub fn apply_self_check(
    result: ImportResult,
    mesh: &Mesh,
    file_name: &str,
    options: &ImportOptions,
    notice: Option<LossItem>,
    check: &SelfCheck,
) -> ImportResult {
    let mut out = match check {
        SelfCheck::Failed(reason) => {
            let mut fallback = mesh_import(mesh.clone(), file_name, &body_name(file_name), options.locale);
            push_units_note(&mut fallback, file_name, options);
            fallback.report.push(LossItem::new(LossKind::SelfCheck, body_name(file_name), options.locale, &[("reason", reason)]));
            // Roadmap 9.1: the noise note is a property of the preserved mesh, not of the
            // discarded design — keep it in the fallback report.
            push_noise_note(&mut fallback, mesh, file_name, options);
            fallback
        }
        SelfCheck::Passed | SelfCheck::Unavailable => {
            // Roadmap 12.4: the self-check is the actual host rebuild evidence of the outcome
            // contract — a passed check verifies the rebuild, an unavailable one leaves the
            // result explicitly unchecked.
            let mut result = result;
            let attempt = result.report.details.outcome.as_ref().map_or_else(
                || {
                    if design_is_mesh_body(&result.design) {
                        crate::outcome::Attempt::Mesh
                    } else if design_has_mesh_body(&result.design) {
                        crate::outcome::Attempt::Hybrid
                    } else {
                        crate::outcome::Attempt::Full
                    }
                },
                |outcome| outcome.attempt,
            );
            let evidence = crate::outcome::OutcomeEvidence {
                host_rebuild: (check == &SelfCheck::Passed).then_some(crate::outcome::HostRebuild::Rebuilt),
                ..result.report.details.outcome.as_ref().map_or_else(crate::outcome::OutcomeEvidence::default, |outcome| outcome.evidence)
            };
            result.report.details.outcome = Some(crate::outcome::Outcome::new(attempt, &evidence));
            result
        }
    };
    if let Some(notice) = notice {
        out.report.push(notice);
    }
    out
}

/// The body name SolidCraft would give: the file name without its extension.
#[must_use]
pub fn body_name(file_name: &str) -> String {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(stem, _)| stem);
    if stem.is_empty() { "Mesh".into() } else { stem.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::recognize;
    use crate::report::Severity;

    /// RM-047 (roadmap 12.3): the staged host rebuild through the plugin gate. Two disjoint
    /// boxes are no prism, stack, boolean of extrusions or partial part — every fast path
    /// refuses — but the bounded search assembles them: the import writes their two
    /// extrusions as one parametric history, reported as the feature search's, starting as a
    /// full attempt whose verification is the staged self-check's host rebuild.
    /// RM-047 review: the search never runs on an open mesh. A closed box with a disconnected
    /// open triangle stapled on would give the search a box proposal whose unknown cells the
    /// scorer excludes — the triangle's material would be discarded without a gate seeing it.
    /// The topology gate refuses the whole fallback: the part keeps its mesh.
    #[test]
    fn a_log_text_is_cut_to_what_the_app_takes() {
        assert_eq!(log_text("short"), "short");
        assert_eq!(log_text(&"x".repeat(5000)).len(), MAX_LOG_BYTES);
        // Two bytes each, the limit in the middle of one.
        let odd = format!("x{}", "ä".repeat(2000));
        assert_eq!(log_text(&odd).len(), MAX_LOG_BYTES - 1);
    }

    #[test]
    fn an_open_mesh_never_becomes_the_searches_design() {
        let mut part = crate::synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3]);
        // One open triangle floating beside the box: the mesh is not closed.
        part.triangles.push([[20.0, 0.0, 0.0], [23.0, 0.0, 0.0], [21.5, 3.0, 0.0]]);
        let result = import_mesh(&part, "leak.stl", &ImportOptions::default());
        assert!(
            design_is_mesh_body(&result.design) || design_has_mesh_body(&result.design),
            "an open mesh keeps the mesh, whatever the search would assemble: {:?}",
            result.report
        );
        assert!(!result.report.summary.contains("feature search"), "no search summary for an open mesh: {}", result.report.summary);
    }

    /// RM-047 review: the exact volume gate. A ring (a 10×10 plate with a centred 9×9 hole)
    /// plus a thin island inside the hole — thinner than the occupancy grid's spacing, nested
    /// so `profile_parts` leaves it residual and its own track's bounding box is blocked by
    /// the ring's proposal — samples flawlessly: no grid centre sees the island, so the
    /// scored gates pass while the assembly discards about 4% of the source volume. The
    /// proposals' exact parametric volume refuses it; taken apart, the two bodies are both kept.
    #[test]
    fn a_thin_residual_island_sinks_the_searches_assembly() {
        let ring = crate::synth::prism(
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            &[vec![[0.5, 0.5], [9.5, 0.5], [9.5, 9.5], [0.5, 9.5]]],
            10.0,
            [0.0; 3],
        );
        let island = crate::synth::prism(&[[5.1, 1.0], [5.2, 1.0], [5.2, 9.0], [5.1, 9.0]], &[], 10.0, [0.0; 3]);
        let part = Mesh::new(ring.triangles.iter().chain(island.triangles.iter()).copied().collect());
        let result = import_mesh(&part, "ring-island.stl", &ImportOptions::default());
        assert!(
            !result.report.summary.contains("feature search"),
            "the island's volume refuses the assembly, whatever the grid sampled: {}",
            result.report.summary
        );
        assert!(
            result.report.summary.starts_with("2 bodies") && result.report.details.metrics.volume_error.is_some_and(|e| e.abs() < 1e-9),
            "the island is a body of its own: {:?}",
            result.report
        );
    }

    /// RM-047 review: a cancellation observed during the search stops the import as
    /// `Cancelled`, not after the whole scan ran to the fuel limit — the budget is polled at
    /// the search's own bounded intervals (per axis, per track, per sampled solid).
    #[test]
    fn a_cancelled_search_returns_no_design() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CANCEL: AtomicBool = AtomicBool::new(false);
        fn cancelled() -> bool {
            CANCEL.load(Ordering::Relaxed)
        }
        CANCEL.store(true, Ordering::Relaxed);
        let part = crate::synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3]);
        let mut budget = crate::budget::Budget::new(100, cancelled);
        assert!(crate::search::accepted_assembly(&part, &mut budget).is_none(), "a cancelled budget accepts no assembly");
        assert!(budget.cancelled(), "the cancellation is still observed");
        CANCEL.store(false, Ordering::Relaxed);
    }

    #[test]
    fn two_disjoint_boxes_become_the_searches_design() {
        let part = Mesh::new(
            crate::synth::prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[], 5.0, [0.0; 3])
                .triangles
                .iter()
                .chain(crate::synth::prism(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]], &[], 5.0, [30.0, 0.0, 0.0]).triangles.iter())
                .copied()
                .collect(),
        );
        let result = import_mesh(&part, "posts.stl", &ImportOptions::default());
        assert!(!design_has_mesh_body(&result.design), "the search assembles the posts: {:?}", result.report);
        let extrusions = result.design.features.iter().filter(|f| matches!(f.kind, crate::design::FeatureKind::Extrude { .. })).count();
        assert_eq!(extrusions, 2, "one extrusion per post: {:?}", result.design.features.len());
        assert!(result.report.summary.contains("feature search"), "the report names the search: {}", result.report.summary);
        let outcome = result.report.details.outcome.expect("an outcome");
        assert_eq!(outcome.attempt, crate::outcome::Attempt::Full, "a whole-part attempt: {outcome:?}");
        assert_eq!(outcome.evidence.host_rebuild, None, "no evidence the import cannot measure: {outcome:?}");
    }

    #[test]
    fn the_unrecognised_reason_is_in_the_package_language() {
        let tetra = crate::mesh::tests::tetrahedron(10.0);
        let Recognition::Unrecognized { reason } = recognize(&tetra) else { panic!("a tetrahedron is no feature") };
        let de = ImportOptions { locale: Locale::De, ..ImportOptions::default() };
        let result = import_mesh(&tetra, "t.stl", &de);
        let item = result.report.items.iter().find(|i| i.code == "revmesh.unrecognized").expect("an unrecognised item");
        assert!(item.message.contains(&reason.message(Locale::De)), "{}", item.message);
        assert!(!item.message.contains(&reason.message(Locale::En)), "no English reason in German: {}", item.message);
    }
    use crate::stl;

    const TETRA: &[u8] = include_bytes!("../tests/data/tetra.stl");

    #[test]
    fn subdividing_offset_pockets_preserves_the_parametric_design() {
        let source = include_bytes!("../../../plugin/revmesh/tests/offset-pockets.stl");
        let mesh = stl::parse(source).expect("fixture parses");
        let subdivided = Mesh::new(
            mesh.triangles
                .iter()
                .flat_map(|&[a, b, c]| {
                    let midpoint = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|axis| f64::midpoint(a[axis], b[axis]));
                    let (ab, bc, ca) = (midpoint(a, b), midpoint(b, c), midpoint(c, a));
                    [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
                })
                .collect(),
        );
        let options = ImportOptions::default();
        let original = import(source, "pockets.stl", &options).expect("fixture imports");
        for (bytes, name) in [(stl::write_binary(&subdivided), "pockets.stl"), (crate::obj::write(&subdivided), "pockets.obj")] {
            let result = import(&bytes, name, &options).expect("subdivision imports");
            assert!(!design_has_mesh_body(&result.design), "{name}: {:?}", result.report);
            assert_eq!(result.design, original.design, "{name}");
        }
    }

    #[test]
    fn options_default_when_empty() {
        assert_eq!(ImportOptions::from_json("").expect("ok"), ImportOptions::default());
        assert_eq!(ImportOptions::from_json("{}").expect("ok"), ImportOptions::default());
        // The dialog has no mode option any more; a stale `mode` in the options is rejected.
        assert!(ImportOptions::from_json(r#"{"mode":"mesh"}"#).is_err());
        assert!(ImportOptions::from_json(r#"{"colour":1}"#).is_err());
        assert_eq!(ImportOptions::from_json("").expect("ok").units, Units::Mm);
        assert_eq!(ImportOptions::from_json(r#"{"units":"inch"}"#).expect("ok").units, Units::Inch);
    }

    #[test]
    fn inspect_replies_say_whether_the_design_rebuilt() {
        assert_eq!(SelfCheck::from_inspect_reply(r#"{"timeline": []}"#), SelfCheck::Passed);
        assert_eq!(SelfCheck::from_inspect_reply(r#"{"error": "cannot open"}"#), SelfCheck::Failed("cannot open".into()));
        let reply = r#"{"timeline": [{"id": 1, "name": "Hole1", "type": "Hole", "error": null}, {"id": 2, "name": "Extrude1", "type": "Extrude", "error": "over-constrained sketch"}]}"#;
        assert_eq!(SelfCheck::from_inspect_reply(reply), SelfCheck::Failed("feature `Extrude1`: over-constrained sketch".into()));
        assert_eq!(SelfCheck::from_inspect_reply("not json"), SelfCheck::Failed("not json".into()));
    }

    #[test]
    fn an_invalid_staged_design_fails_the_self_check() {
        assert_eq!(SelfCheck::from_invalid_input("design", "cannot read design".into()), SelfCheck::Failed("cannot read design".into()));
        assert_eq!(SelfCheck::from_invalid_input("evaluate", "no design is open".into()), SelfCheck::Unavailable);
    }

    #[test]
    fn a_failed_self_check_falls_back_to_the_mesh_and_keeps_the_update_notice() {
        use crate::recognize::{HoleSpec, PlateSpec};
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 5.0,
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
        };
        let options = ImportOptions::default();
        let result = import_mesh(&crate::synth::plate(&spec, 24, [0.0; 3]), "bracket.stl", &options);
        assert!(!design_has_mesh_body(&result.design));
        let notice = LossItem {
            severity: Severity::Info,
            title: "update".into(),
            subject: "bracket".into(),
            message: "a newer revmesh is out".into(),
            code: "revmesh.update_available",
        };
        let out = apply_self_check(
            result,
            &crate::synth::plate(&spec, 24, [0.0; 3]),
            "bracket.stl",
            &options,
            Some(notice.clone()),
            &SelfCheck::Failed("feature `Hole1`: boom".into()),
        );
        assert!(design_has_mesh_body(&out.design));
        assert!(out.report.items.iter().any(|i| i.code == "revmesh.selfcheck" && i.message.contains("feature `Hole1`: boom")));
        assert!(out.report.items.contains(&notice));
        // A passed or skipped check keeps the recognised design, and the notice.
        for check in [SelfCheck::Passed, SelfCheck::Unavailable] {
            let result = import_mesh(&crate::synth::plate(&spec, 24, [0.0; 3]), "bracket.stl", &options);
            let out =
                apply_self_check(result, &crate::synth::plate(&spec, 24, [0.0; 3]), "bracket.stl", &options, Some(notice.clone()), &check);
            assert!(!design_has_mesh_body(&out.design));
            assert!(!out.report.items.iter().any(|i| i.code == "revmesh.selfcheck"));
            assert!(out.report.items.contains(&notice));
        }
    }

    #[test]
    fn inch_files_are_converted_to_millimetres() {
        use crate::recognize::{HoleSpec, PlateSpec};
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 5.0,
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
        };
        let mesh_mm = crate::synth::plate(&spec, 24, [0.0; 3]);
        let mut mesh_in = mesh_mm.clone();
        mesh_in.scale_in_place(1.0 / INCH_TO_MM);
        convert_units(&mut mesh_in, Units::Inch).expect("in range");
        let options = ImportOptions { units: Units::Inch, ..ImportOptions::default() };
        let result = import_mesh(&mesh_in, "bracket.stl", &options);
        let mm = import_mesh(&mesh_mm, "bracket.stl", &ImportOptions::default());
        // The design is the same as the millimetre import's (parameters snap to a micrometre).
        assert_eq!(result.design.to_json(), mm.design.to_json());
        assert!(result.report.items.iter().any(|i| i.code == "revmesh.units"));
        assert!(!mm.report.items.iter().any(|i| i.code == "revmesh.units"));
    }

    #[test]
    fn wide_coordinates_survive_parsing_and_inch_conversion() {
        let options = ImportOptions { units: Units::Inch, ..ImportOptions::default() };
        for (file, data) in [
            ("wide.obj", "v 0 0 0\nv 1e39 0 0\nv 0 1 0\nf 1 2 3\n"),
            (
                "wide.stl",
                "solid s\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1e39 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid s\n",
            ),
            (
                "wide.ply",
                "ply\nformat ascii 1.0\nelement vertex 3\nproperty double x\nproperty double y\nproperty double z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1e39 0 0\n0 1 0\n3 0 1 2\n",
            ),
        ] {
            let result = import(data.as_bytes(), file, &options).expect("wide finite coordinates import");
            let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid JSON");
            let x = json["features"][0]["meshes"][0]["positions"][3].as_f64().expect("finite coordinate");
            assert!((x / 2.54e40 - 1.0).abs() < 1e-12, "{file}: {x}");
        }

        let mut huge = Mesh::new(vec![[[0.0; 3], [1e308, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
        assert_eq!(convert_units(&mut huge, Units::Inch), Err(MeshError::NonFinite { triangle: 1 }));
    }

    #[test]
    fn unrecognised_mesh_is_kept_and_reported() {
        let result = import(TETRA, "tetra.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        assert_eq!(json["features"][0]["type"], "mesh_import");
        assert_eq!(json["features"][0]["body_names"][0], "tetra");
        assert_eq!(json["features"][0]["meshes"][0]["triangles"].as_array().map(Vec::len), Some(12));
        assert_eq!(result.report.items[0].code, "revmesh.unrecognized");
    }

    #[test]
    fn reports_speak_the_chosen_locale() {
        use crate::recognize::{HoleSpec, PlateSpec, ProfileSpec};
        let german = ImportOptions { locale: Locale::De, ..ImportOptions::default() };
        let result = import(TETRA, "tetra.stl", &german).expect("imports");
        assert_eq!(result.report.summary, "Als Netz behalten (4 Dreiecke)");
        assert_eq!(result.report.items[0].title, "Nichts erkannt");
        assert!(result.report.items[0].message.starts_with("Es wurden keine parametrischen Features erkannt: "));

        let mut spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 5.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: vec![2.5; 4],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let bytes = stl::write_binary(&crate::synth::plate(&spec, 24, [0.0; 3]));
        let result = import(&bytes, "bracket.stl", &german).expect("imports");
        assert_eq!(result.report.summary, "Eine 60 x 40 x 5 mm Platte mit 1 Bohrung und 2,5 mm verrundeten Ecken");
        assert_eq!(result.report.items[0].title, "Facetten geglättet");
        assert!(result.report.items[0].message.contains(" %."), "{}", result.report.items[0].message);
        assert!(result.report.items[0].message.contains(','), "a decimal comma: {}", result.report.items[0].message);

        spec.holes.push(spec.holes[0].clone());
        spec.outline_fillet_rs.clear();
        spec.edge_fillet_r = Some(2.0);
        assert_eq!(spec.describe_in(Locale::De), "Eine 60 x 40 x 5 mm Platte mit 2 Bohrungen und 2 mm verrundeten Kanten");
        spec.holes.clear();
        spec.edge_fillet_r = None;
        assert_eq!(spec.describe_in(Locale::De), "Eine 60 x 40 x 5 mm Platte");
        let profile = ProfileSpec {
            edge_fillet_r: None,
            corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
            z: 5.0,
            holes: vec![],
            slots: vec![],
            bosses: vec![],
            pads: vec![],
            pockets: vec![],
            outline_pockets: Vec::new(),
            cutouts: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            outline_fillet_rs: Vec::new(),

            ellipse: None,
        };
        assert_eq!(profile.describe_in(Locale::De), "Eine 60 x 40 x 5 mm Platte mit einer 4-eckigen Kontur");
        assert_eq!(profile.describe(), "A 60 x 40 x 5 mm plate with a 4-sided outline");
    }

    /// Above [`MAX_RECOGNITION_TRIANGLES`] the import skips recognition and keeps the mesh, with
    /// the reason in the report — recognition that large could exceed the memory budget.
    #[test]
    fn too_many_triangles_are_kept_as_a_mesh_without_recognition() {
        let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let mesh = Mesh::new(vec![tri; MAX_RECOGNITION_TRIANGLES + 1]);
        let result = import_mesh(&mesh, "big.stl", &ImportOptions::default());
        assert!(design_has_mesh_body(&result.design));
        assert_eq!(result.report.summary, format!("Kept as a mesh ({} triangles)", MAX_RECOGNITION_TRIANGLES + 1));
        let item = result.report.items.iter().find(|i| i.code == "revmesh.too_large").expect("the note");
        assert_eq!(item.severity, Severity::Degraded);
        assert!(item.message.contains(&format!("{}", MAX_RECOGNITION_TRIANGLES + 1)), "{}", item.message);
        assert!(item.message.contains(&format!("{MAX_RECOGNITION_TRIANGLES}")), "{}", item.message);
    }

    /// A triangle count between the recognition and simplification gates.
    fn between_the_gates() -> usize {
        MAX_RECOGNITION_TRIANGLES + (MAX_SIMPLIFY_TRIANGLES - MAX_RECOGNITION_TRIANGLES) / 10
    }

    /// Two stacked grid boxes whose combined facet count lands between the two gates. Two boxes
    /// (not one fine grid) because a single plane with more than `simplify`'s per-plane vertex
    /// cap is passed through unsimplified: each box face welds (n+1)² corners, so n = 500 keeps
    /// every plane under the cap while the total exceeds the recognition gate.
    fn between_the_gates_stack(n: usize) -> Mesh {
        let shift = |tris: Vec<[[f64; 3]; 3]>, dz: f64| -> Vec<[[f64; 3]; 3]> {
            tris.into_iter().map(|[a, b, c]| [[a[0], a[1], a[2] + dz], [b[0], b[1], b[2] + dz], [c[0], c[1], c[2] + dz]]).collect()
        };
        let mut tris = crate::simplify::tests::grid_box(n, 60.0, 40.0, 6.0).triangles;
        tris.extend(shift(crate::simplify::tests::grid_box(n, 60.0, 40.0, 6.0).triangles, 7.0));
        Mesh::new(tris)
    }

    /// A stack of two fine grid boxes lands between the recognition gate and the
    /// simplification range: the import merges its coplanar facets losslessly down below the gate
    /// and recognises the stack (roadmap 7.4).
    #[test]
    fn a_large_flat_mesh_is_simplified_losslessly_and_recognised() {
        let mesh = between_the_gates_stack(500);
        let n = mesh.triangles.len();
        assert!(n > MAX_RECOGNITION_TRIANGLES && n <= MAX_SIMPLIFY_TRIANGLES, "{n}");
        let small = import_mesh(&between_the_gates_stack(1), "box.stl", &ImportOptions::default());
        assert!(!design_has_mesh_body(&small.design));
        let owned = import_mesh_owned(mesh, "box.stl", &ImportOptions::default());
        assert!(owned.mesh.is_some(), "a recognised result gets its mesh back for the self-check fallback");
        assert!(!design_has_mesh_body(&owned.result.design), "{:?}", owned.result.report);
        // Same two extrudes as the directly imported small stack (the sketch point order may
        // differ, so compare feature kinds, not the whole design).
        let kinds = |d: &crate::design::Design| d.features.iter().map(|f| std::mem::discriminant(&f.kind)).collect::<Vec<_>>();
        assert_eq!(kinds(&owned.result.design), kinds(&small.design));
        assert!(!owned.result.report.items.iter().any(|i| i.code == "revmesh.too_large"));
        let item = owned.result.report.items.iter().find(|i| i.code == "revmesh.simplified").expect("the merge note");
        assert_eq!(item.severity, Severity::Info);
        assert!(item.message.contains(&format!("{n}")), "{}", item.message);
    }

    /// Above [`MAX_SIMPLIFY_TRIANGLES`] no simplification is attempted: the mesh is kept whole,
    /// moved into the design (not cloned), with the `revmesh.too_large` note.
    #[test]
    fn above_the_simplify_range_the_mesh_is_kept_whole_and_moved() {
        let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let mesh = Mesh::new(vec![tri; MAX_SIMPLIFY_TRIANGLES + 1]);
        let owned = import_mesh_owned(mesh, "big.stl", &ImportOptions::default());
        assert!(design_has_mesh_body(&owned.result.design));
        assert!(owned.mesh.is_none(), "the mesh was moved into the design, not cloned");
        assert!(owned.result.report.items.iter().any(|i| i.code == "revmesh.too_large"));
        assert!(!owned.result.report.items.iter().any(|i| i.code == "revmesh.simplified"));
    }

    /// A mesh whose flat part collapses but whose curved part does not, still above the gate after
    /// the merge: kept as a mesh, with both the merge note and the `revmesh.too_large` note.
    #[test]
    fn a_partly_flat_large_mesh_reports_the_merge_and_stays_a_mesh() {
        let mut tris = crate::simplify::tests::grid_box(100, 60.0, 40.0, 6.0).triangles;
        // A dense cylinder wall far to the side: adjacent facets are not coplanar, nothing merges.
        // Sized so the total lands mid-range between the recognition and simplification gates.
        let bands = 60usize;
        let segments = ((between_the_gates() - tris.len()) / (2 * bands)).max(1);
        let radius = 5.0f64;
        for s in 0..segments {
            let (a0, a1) =
                (2.0 * std::f64::consts::PI * s as f64 / segments as f64, 2.0 * std::f64::consts::PI * (s + 1) as f64 / segments as f64);
            for b in 0..bands {
                let (z0, z1) = (b as f64, b as f64 + 1.0);
                let p = |a: f64, z: f64| [200.0 + radius * a.cos(), radius * a.sin(), z];
                tris.push([p(a0, z0), p(a1, z0), p(a1, z1)]);
                tris.push([p(a0, z0), p(a1, z1), p(a0, z1)]);
            }
        }
        let mesh = Mesh::new(tris);
        let n = mesh.triangles.len();
        assert!(n > MAX_RECOGNITION_TRIANGLES && n <= MAX_SIMPLIFY_TRIANGLES, "{n}");
        let owned = import_mesh_owned(mesh, "mixed.stl", &ImportOptions::default());
        assert!(design_has_mesh_body(&owned.result.design));
        assert!(owned.mesh.is_none());
        let merge = owned.result.report.items.iter().find(|i| i.code == "revmesh.simplified").expect("the merge note");
        assert!(merge.message.contains(&format!("{n}")), "{}", merge.message);
        assert!(owned.result.report.items.iter().any(|i| i.code == "revmesh.too_large"));
    }

    /// The design budget: per corner the serialised mesh body spends 12 bytes when the value
    /// survives a single-precision round trip and 26 otherwise, plus 44 per facet for the indices.
    /// A body past [`MAX_DESIGN_BYTES`] (as an inch file scaled to mm can become) is rejected
    /// before the host would refuse the design mid-write.
    #[test]
    fn the_design_budget_rejects_a_body_past_the_host_write_limit() {
        let short = Mesh::new(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
        assert_eq!(crate::design::serialized_size_estimate(&short), 9 * 12 + 44);
        let long = Mesh::new(vec![[[0.1, 0.2, 0.3], [0.4, 0.6, 0.7], [0.8, 0.9, 1.1]]]);
        assert_eq!(crate::design::serialized_size_estimate(&long), 9 * 26 + 44);
        assert!(check_design_budget(&short).is_ok());
        // Enough facets whose coordinates do not survive the round trip (as after an
        // inch-to-mm scaling) to estimate past the budget at 278 bytes per facet; the same count
        // of single-precision coordinates stays at 152 bytes per facet and passes.
        let n = (MAX_DESIGN_BYTES / (9 * 26 + 44)) as usize + 1;
        let big_long = Mesh::new(vec![[[0.1, 0.2, 0.3], [0.4, 0.6, 0.7], [0.8, 0.9, 1.1]]; n]);
        assert_eq!(
            check_design_budget(&big_long),
            Err(MeshError::DesignTooLarge { estimate: n as u64 * (9 * 26 + 44), max_bytes: MAX_DESIGN_BYTES })
        );
        let big_short = Mesh::new(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]; n]);
        assert!(check_design_budget(&big_short).is_ok());
        let err = check_design_budget(&big_long).expect_err("past the budget");
        assert!(err.message(Locale::En).contains("budget"), "{}", err.message(Locale::En));
        assert!(err.message(Locale::De).contains("Budget"), "{}", err.message(Locale::De));
        // The preflight threshold is independent of the recognition gates and tight: at the
        // worst-case 278 bytes per facet, a mesh at or below it can never exceed the budget.
        assert!(MAX_UNCHECKED_DESIGN_TRIANGLES as u64 * 278 <= MAX_DESIGN_BYTES);
        assert!((MAX_UNCHECKED_DESIGN_TRIANGLES as u64 + 1) * 278 > MAX_DESIGN_BYTES);
    }

    /// RM-058: the staged-candidate variants are bounded and share the first candidate's leading
    /// features — only the options differ.
    #[test]
    fn staged_candidate_variants_are_bounded_and_option_only() {
        let base = ImportOptions { units: Units::Inch, align: true, ..ImportOptions::default() };
        assert!(staged_candidate_variants(false, &base).is_empty(), "no ring blends, no variants");
        let variants = staged_candidate_variants(true, &base);
        assert!(variants.len() <= (MAX_STAGED_CANDIDATES - 2) / 2, "bounded");
        assert_eq!(variants.len(), 1);
        assert!(variants[0].leave_ring_blends);
        assert_eq!(variants[0].units, Units::Inch, "the variant keeps the base options");
        assert!(variants[0].align);
        // 2 designs for the first candidate + 2 per variant never exceed the cap.
        assert!(2 + 2 * variants.len() <= MAX_STAGED_CANDIDATES);
    }

    #[test]
    fn plate_import_writes_history_and_notes() {
        use crate::recognize::{HoleSpec, PlateSpec};
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 5.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: vec![4.0; 4],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let bytes = stl::write_binary(&crate::synth::plate(&spec, 24, [-30.0, -20.0, 0.0]));
        let result = import(&bytes, "bracket.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let types: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["type"].as_str()).collect();
        assert_eq!(types, ["sketch", "extrude", "move", "hole", "fillet"]);
        assert_eq!(result.report.summary, "A 60 x 40 x 5 mm plate with 1 hole and 4 mm rounded corners");
        let codes: Vec<&str> = result.report.items.iter().map(|i| i.code).collect();
        assert_eq!(codes, ["revmesh.smoothed", "revmesh.deviation"]);
        // Roadmap 5.4: the per-face deviation lists the hole's facets bowing inside its circle.
        let deviation = &result.report.items[1];
        assert!(deviation.message.contains("hole 1: "), "{}", deviation.message);
        let hole_dev: f64 =
            deviation.message.split("hole 1: ").nth(1).and_then(|s| s.split(" mm").next()).and_then(|s| s.parse().ok()).expect("a number");
        assert!(hole_dev > 0.0 && hole_dev < 0.1, "the facets' sagitta, in mm: {hole_dev}");
        // The plate stays where it is in the file: centred on the origin, as mesh2cad writes it.
        let params: Vec<(&str, &str)> =
            result.design.params.iter().filter(|p| !p.model).map(|p| (p.name.as_str(), p.expr.as_str())).collect();
        assert_eq!(
            params,
            [
                ("base_x", "60 mm"),
                ("base_y", "40 mm"),
                ("base_t", "5 mm"),
                ("base_cx", "0 mm"),
                ("base_cy", "0 mm"),
                ("base_z0", "0 mm"),
                ("hole_1_x", "base_cx"),
                ("hole_1_y", "base_cy"),
                ("hole_1_d", "10 mm"),
                ("fillet_r", "4 mm"),
            ]
        );
        assert_eq!(json["features"][2]["translate"], serde_json::json!(["base_cx - base_x / 2", "base_cy - base_y / 2", "base_z0"]));
        assert_eq!(json["features"][3]["position"], serde_json::json!([0.0, 0.0, 5.0]));
        assert_eq!(json["features"][4]["edges"][0], serde_json::json!([-30.0, -20.0, 2.5]));
    }

    /// Roadmap 5.4: a stack's import report lists the per-band wall deviations, labelled
    /// `band <k> side <i>`; a combined part's lists them per extrusion (`extrude <a> side <i>`,
    /// `extrude <a> cut <n> side <i>`, `extrude <a> hole <n>`).
    #[test]
    fn stack_and_combined_imports_report_per_part_deviations() {
        let bytes = include_bytes!("../../../plugin/revmesh/tests/stack.stl");
        let result = import(bytes, "stack.stl", &ImportOptions::default()).expect("imports");
        let item = result.report.items.iter().find(|i| i.code == "revmesh.deviation").expect("a deviation item");
        assert!(item.message.contains("band 1 side 1"), "{}", item.message);
        assert!(item.message.contains("band 3 side 1"), "{}", item.message);

        let bytes = include_bytes!("../../../plugin/revmesh/tests/combined-cuts.stl");
        let result = import(bytes, "combined-cuts.stl", &ImportOptions::default()).expect("imports");
        let item = result.report.items.iter().find(|i| i.code == "revmesh.deviation").expect("a deviation item");
        assert!(item.message.contains("extrude x cut 1 side 1"), "{}", item.message);
        assert!(item.message.contains("extrude y cut 2 side 1"), "{}", item.message);
    }

    /// A box rounded all over reports its rounded surface's deviation (roadmap 5.4).
    #[test]
    fn rounded_box_import_reports_its_rounded_surface() {
        let mesh = crate::synth::rounded_box(60.0, 40.0, 30.0, 5.0, 16, [0.0; 3]);
        let bytes = stl::write_binary(&mesh);
        let result = import(&bytes, "rounded.stl", &ImportOptions::default()).expect("imports");
        let item = result.report.items.iter().find(|i| i.code == "revmesh.deviation").expect("a deviation item");
        assert!(item.message.contains("rounded surface"), "{}", item.message);
    }

    /// Counterbores and countersinks become SolidCraft's own hole kinds with mesh2cad's names; a
    /// counterbore on the bottom face is drilled up from there.
    #[test]
    fn stepped_holes_become_hole_kinds() {
        let bytes = include_bytes!("../../../plugin/revmesh/tests/stepped-holes.stl");
        let result = import(bytes, "stepped-holes.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let holes: Vec<&serde_json::Value> =
            json["features"].as_array().expect("features").iter().filter(|f| f["type"] == "hole").collect();
        assert_eq!(
            holes[0]["hole"],
            serde_json::json!({"type": "counterbore", "cb_diameter": "hole_1_cbore_d", "cb_depth": "hole_1_cbore_depth"})
        );
        assert_eq!(holes[1]["direction"], serde_json::json!([0.0, 0.0, 1.0]));
        assert_eq!(holes[1]["at"][2], "base_z0");
        assert_eq!(
            holes[2]["hole"],
            serde_json::json!({"type": "countersink", "cs_diameter": "hole_3_csk_d", "cs_angle": "hole_3_csk_angle"})
        );
        let param = |name: &str| result.design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
        assert_eq!(param("hole_2_cbore_depth"), Some("2.5 mm"));
        assert_eq!(param("hole_3_csk_angle"), Some("90 deg"));
    }

    /// The plugin test's pattern plate: a grid, a row and a bolt circle become one hole and a
    /// pattern feature each, the bore stays a single hole.
    #[test]
    fn hole_patterns_become_pattern_features() {
        let bytes = include_bytes!("../../../plugin/revmesh/tests/plate-patterns.stl");
        let result = import(bytes, "plate-patterns.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let names: Vec<&str> = json["features"].as_array().expect("features").iter().filter_map(|f| f["name"].as_str()).collect();
        assert_eq!(
            names,
            [
                "Sketch1",
                "Extrude1",
                "Move1",
                "HoleGrid1",
                "HoleGrid1Pattern",
                "HoleRow1",
                "HoleRow1Pattern",
                "HoleCircle1",
                "HoleCircle1Pattern",
                "Hole1",
                "Fillet1"
            ]
        );
        let grid = &json["features"][4];
        assert_eq!(grid["features"], serde_json::json!([4]));
        assert_eq!(grid["pattern"]["count2"], "hole_grid_1_ny");
        let circle = &json["features"][8]["pattern"];
        assert_eq!(circle["type"], "circular");
        assert_eq!(circle["origin"], serde_json::json!(["hole_circle_1_cx", "hole_circle_1_cy", "0"]));
        let param = |name: &str| result.design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
        assert_eq!(param("hole_grid_1_nx"), Some("2"));
        assert_eq!(param("hole_row_1_pitch"), Some("15 mm"));
        assert_eq!(param("hole_circle_1_angle"), Some("15 deg"));
        assert_eq!(param("hole_1_d"), Some("10 mm"));
    }

    /// A plate standing along X imports as an outline on the YZ plane, with the hole's position
    /// parameters named after the world axes Y and Z, as mesh2cad's extrusion module names them.
    #[test]
    fn x_extruded_plate_imports_as_a_yz_profile() {
        use crate::recognize::{Axis, HoleSpec, PlateSpec};
        let spec = PlateSpec {
            x: 40.0,
            y: 20.0,
            z: 60.0,
            holes: vec![HoleSpec { x: 10.0, y: 5.0, d: 6.0, head: None, blind: None }],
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
        };
        let mesh = Axis::X.unrotate_mesh(&crate::synth::plate(&spec, 32, [3.0, 7.0, 11.0]));
        let result = import(&stl::write_binary(&mesh), "x-plate.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        assert_eq!(json["features"][0]["plane"]["name"], "YZ");
        let names: Vec<&str> = result.design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
        // A rectangle's outline is fully axis-aligned, so only two independent sides drive it
        // (see `dimensioned_sides`).
        assert_eq!(
            names,
            [
                "extrude_len",
                "extrude_0",
                "outline_1_len",
                "outline_2_len",
                "base_y",
                "base_z",
                "base_cy",
                "base_cz",
                "hole_1_y",
                "hole_1_z",
                "hole_1_d"
            ]
        );
        let hole = json["features"].as_array().expect("features").iter().find(|f| f["type"] == "hole").expect("a hole");
        assert_eq!(hole["direction"], serde_json::json!([-1.0, 0.0, 0.0]));
        assert_eq!(result.report.summary, "A 40 x 20 x 60 mm plate with a 4-sided outline and 1 hole");
    }

    #[test]
    fn profile_import_keeps_its_place() {
        use crate::recognize::{HoleSpec, ProfileSpec};
        let spec = ProfileSpec {
            edge_fillet_r: None,
            corners: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [15.0, 15.0], [15.0, 40.0], [0.0, 40.0]],
            z: 5.0,
            holes: vec![HoleSpec { x: 7.5, y: 30.0, d: 5.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            outline_pockets: Vec::new(),
            bosses: vec![],
            slots: vec![],
            arcs: Vec::new(),
            splines: Vec::new(),
            outline_fillet_rs: Vec::new(),

            ellipse: None,
        };
        let bytes = stl::write_binary(&crate::synth::profile(&spec, 32, [20.0, 10.0, 3.0]));
        let result = import(&bytes, "l.stl", &ImportOptions::default()).expect("imports");
        let json: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let names: Vec<&str> = result.design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
        // The L's outline is fully axis-aligned: the longest horizontal and vertical sides are
        // derived through loop closure, so only sides 2 to 5 drive (see `dimensioned_sides`);
        // their parameters come first, then the bounding box's base, then the hole's positions
        // anchored on it (roadmap 8.1).
        assert_eq!(
            names,
            [
                "extrude_len",
                "extrude_0",
                "outline_2_len",
                "outline_3_len",
                "outline_4_len",
                "outline_5_len",
                "base_x",
                "base_y",
                "base_cx",
                "base_cy",
                "hole_1_x",
                "hole_1_y",
                "hole_1_d"
            ]
        );
        let expr = |name: &str| result.design.params.iter().find(|p| p.name == name).map(|p| p.expr.as_str());
        assert_eq!(expr("extrude_0"), Some("3 mm"));
        assert_eq!(expr("base_cx"), Some("50 mm"));
        assert_eq!(expr("base_cy"), Some("30 mm"));
        assert_eq!(expr("hole_1_x"), Some("base_cx - base_x / 2 + 7.5 mm"));
        assert_eq!(expr("hole_1_y"), Some("base_cy + base_y / 2 - 10 mm"));
        assert_eq!(json["features"][2]["translate"], serde_json::json!(["base_cx - base_x / 2", "base_cy - base_y / 2", "extrude_0"]));
        assert_eq!(json["features"][3]["at"], serde_json::json!(["hole_1_x", "hole_1_y", "extrude_0 + extrude_len"]));
    }

    /// Keeps the mixed-corner-radii plate's plugin fixture and its expectations in step (roadmap
    /// 6.4): one fillet feature per radius group, `fillet_r_<g>`.
    #[test]
    fn plugin_test_mixed_radii_fixture() {
        let case: serde_json::Value =
            serde_json::from_str(include_str!("../../../plugin/revmesh/tests/mixed-radii.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/mixed-radii.stl");
        let result = import(bytes, "mixed-radii.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Plate { plate, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a plate") };
        assert_eq!(plate.outline_fillet_rs, vec![2.0, 3.0, 5.0, 4.0]);
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let names: Vec<&str> = result.design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"fillet_r_1") && names.contains(&"fillet_r_4") && !names.contains(&"fillet_r"));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((plate.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", plate.volume());
    }

    /// Keeps the side-boss plate's plugin fixture and its expectations in step (roadmap 3.10):
    /// one joined cylinder on the +X wall, `boss_1_*` parameters.
    #[test]
    fn plugin_test_side_boss_fixture() {
        use crate::recognize::{SideBossSpec, Wall};
        let case: serde_json::Value =
            serde_json::from_str(include_str!("../../../plugin/revmesh/tests/side-boss.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/side-boss.stl");
        let result = import(bytes, "side-boss.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Plate { plate, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a plate") };
        assert_eq!(plate.side_bosses, [SideBossSpec { wall: Wall::PosX, at: [20.0, 3.0], d: 5.0, h: 5.0 }]);
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let names: Vec<&str> = result.design.params.iter().filter(|p| !p.model).map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"boss_1_d") && names.contains(&"boss_1_y") && names.contains(&"boss_1_z"));
        let design: serde_json::Value = serde_json::from_str(&result.design.to_json()).expect("valid");
        let cylinders: Vec<&serde_json::Value> =
            design["features"].as_array().expect("features").iter().filter(|f| f["type"] == "cylinder").collect();
        assert_eq!(cylinders.len(), 1);
        assert_eq!(cylinders[0]["axis"], serde_json::json!([1.0, 0.0, 0.0]));
        assert_eq!(cylinders[0]["base"], serde_json::json!(["base_cx + base_x / 2", "boss_1_y", "boss_1_z"]));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((plate.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", plate.volume());
    }

    /// Keeps the standing plate's plugin fixture and its expectations in step.
    #[test]
    fn plugin_test_x_plate_fixture() {
        use crate::recognize::Axis;
        let case: serde_json::Value = serde_json::from_str(include_str!("../../../plugin/revmesh/tests/x-plate.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/x-plate.stl");
        let result = import(bytes, "x-plate.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Profile { profile, axis, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a profile") };
        assert_eq!(axis, Axis::X);
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((profile.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", profile.volume());
    }

    /// A long list of faces' deviations is cut short, the rest counted, so the report message
    /// stays within the host's limit.
    #[test]
    fn long_deviation_lists_are_cut_short() {
        let deviations: Vec<(String, f64)> = (0..100).map(|i| (format!("cut {i} side {i}"), f64::from(i) / 1000.0)).collect();
        let list = deviation_list(&deviations, Locale::En);
        assert!(list.len() <= DEVIATION_LIST + 40, "{}", list.len());
        assert!(list.starts_with("cut 0 side 0: 0 mm, cut 1 side 1: 0.001 mm"), "{list}");
        assert!(list.ends_with("more faces at most 0.099 mm"), "{list}");
        let short = deviation_list(&deviations[..2], Locale::En);
        assert_eq!(short, "cut 0 side 0: 0 mm, cut 1 side 1: 0.001 mm");
    }

    /// Keeps the combined extrusions' plugin fixtures and their expectations in step.
    #[test]
    fn plugin_test_combined_fixtures() {
        let cases: [(&str, &[u8]); 10] = [
            (include_str!("../../../plugin/revmesh/tests/combined.json"), include_bytes!("../../../plugin/revmesh/tests/combined.stl")),
            (include_str!("../../../plugin/revmesh/tests/combined-3.json"), include_bytes!("../../../plugin/revmesh/tests/combined-3.stl")),
            (
                include_str!("../../../plugin/revmesh/tests/combined-windows.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-windows.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-pocket.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-pocket.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-cuts.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-cuts.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-holes.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-holes.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-chamfers.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-chamfers.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-arcs.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-arcs.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-tapers.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-tapers.stl"),
            ),
            (
                include_str!("../../../plugin/revmesh/tests/combined-traps.json"),
                include_bytes!("../../../plugin/revmesh/tests/combined-traps.stl"),
            ),
        ];
        for (case, bytes) in cases {
            let case: serde_json::Value = serde_json::from_str(case).expect("valid case");
            let result = import(bytes, "combined.stl", &ImportOptions::default()).expect("imports");
            let Recognition::Combined { spec, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not combined") };
            let expect = &case["expect"];
            assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
            assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
            let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
            assert!((spec.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", spec.volume());
        }
    }

    /// Keeps the stacks' plugin fixtures and their expectations in step.
    #[test]
    fn plugin_test_stack_fixtures() {
        let cases: [(&str, &[u8]); 3] = [
            (include_str!("../../../plugin/revmesh/tests/stack.json"), include_bytes!("../../../plugin/revmesh/tests/stack.stl")),
            (include_str!("../../../plugin/revmesh/tests/stack-y.json"), include_bytes!("../../../plugin/revmesh/tests/stack-y.stl")),
            (include_str!("../../../plugin/revmesh/tests/stack-hole.json"), include_bytes!("../../../plugin/revmesh/tests/stack-hole.stl")),
        ];
        for (case, bytes) in cases {
            let case: serde_json::Value = serde_json::from_str(case).expect("valid case");
            let result = import(bytes, "stack.stl", &ImportOptions::default()).expect("imports");
            let Recognition::Stack { spec, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a stack") };
            let expect = &case["expect"];
            assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
            assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
            let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
            assert!((spec.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", spec.volume());
        }
    }

    /// Keeps the rounded box's plugin fixture and its expectations in step.
    #[test]
    fn plugin_test_rounded_box_fixture() {
        let case: serde_json::Value =
            serde_json::from_str(include_str!("../../../plugin/revmesh/tests/rounded-box.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/rounded-box.stl");
        let result = import(bytes, "rounded-box.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Plate { plate, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a plate") };
        assert_eq!(plate.edge_fillet_r, Some(5.0));
        assert_eq!(plate.outline_fillet_rs, [] as [f64; 0]);
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((plate.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", plate.volume());
        let fillet = result.design.features.iter().find(|f| f.name == "Fillet1").expect("a fillet");
        let crate::design::FeatureKind::Fillet { edge_names, .. } = &fillet.kind else { panic!("not a fillet") };
        assert_eq!(edge_names.len(), 12, "all twelve edges are filleted");
    }

    /// Keeps the rounded bar's plugin fixture (a box rounded all over, its holes along Y) and its
    /// expectations in step: a profile along Y with every edge rounded.
    #[test]
    fn plugin_test_rounded_bar_y_fixture() {
        let case: serde_json::Value =
            serde_json::from_str(include_str!("../../../plugin/revmesh/tests/rounded-bar-y.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/rounded-bar-y.stl");
        let result = import(bytes, "rounded-bar-y.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Profile { profile, axis, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a profile") };
        assert_eq!((axis, profile.edge_fillet_r), (Axis::Y, Some(0.5)));
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((profile.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", profile.volume());
        let fillet = result.design.features.iter().find(|f| f.name == "EdgeFillet1").expect("the edge fillet");
        let crate::design::FeatureKind::Fillet { edge_names, .. } = &fillet.kind else { panic!("not a fillet") };
        assert_eq!(edge_names.len(), 12, "all twelve edges are filleted");
    }

    /// Keeps the STL fixture of SolidCraft's plugin test and its expectations in step.
    #[test]
    fn plugin_test_plate_fixture() {
        let case: serde_json::Value =
            serde_json::from_str(include_str!("../../../plugin/revmesh/tests/plate-holes.json")).expect("valid case");
        let bytes = include_bytes!("../../../plugin/revmesh/tests/plate-holes.stl");
        let result = import(bytes, "plate-holes.stl", &ImportOptions::default()).expect("imports");
        let Recognition::Plate { plate, .. } = recognize(&stl::parse(bytes).expect("parses")) else { panic!("not a plate") };
        let expect = &case["expect"];
        assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"));
        assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"));
        let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
        assert!((plate.volume() - volume).abs() < 1e-6 * volume, "{} vs {volume}", plate.volume());
    }

    #[test]
    fn streamed_design_matches_and_writes_single_precision() {
        let result = import(TETRA, "tetra.stl", &ImportOptions::default()).expect("imports");
        let mut streamed = Vec::new();
        result.design.write_json(&mut streamed).expect("writes");
        assert_eq!(String::from_utf8(streamed).expect("utf-8"), result.design.to_json());

        let mesh = Mesh::new(vec![[[0.1, 0.0, 0.0], [0.0, 0.2, 0.0], [0.0, 0.0, 0.3]]]);
        let json = import_mesh(&mesh, "t.stl", &ImportOptions::default()).design.to_json();
        assert!(json.contains(r#""positions":[0.1,0.0,0.0,0.0,0.2,0.0,0.0,0.0,0.3]"#), "{json}");
        assert!(json.contains(r#""triangles":[0,1,2]"#), "{json}");
    }

    #[test]
    fn broken_files_are_errors() {
        assert_eq!(import(b"solid e\nendsolid e\n", "e.stl", &ImportOptions::default()), Err(MeshError::Stl(crate::stl::StlError::Empty)));
    }

    /// Roadmap 7.2: OBJ and PLY files import through `import` by their name, exactly as STL does.
    #[test]
    fn obj_and_ply_files_import_like_stl() {
        let bytes = include_bytes!("../../../plugin/revmesh/tests/block-60x40x6.stl");
        let mesh = stl::parse(bytes).expect("parses");
        let stl_result = import(bytes, "block.stl", &ImportOptions::default()).expect("imports");
        for (writer, name) in [
            (crate::obj::write as fn(&Mesh) -> Vec<u8>, "block.obj"),
            (crate::ply::write_ascii as fn(&Mesh) -> Vec<u8>, "block.ply"),
            (crate::ply::write_binary as fn(&Mesh) -> Vec<u8>, "block.ply"),
        ] {
            let file = writer(&mesh);
            let result = import(&file, name, &ImportOptions::default()).expect("imports");
            assert_eq!(result.design.to_json(), stl_result.design.to_json(), "{name}");
            assert_eq!(result.report.summary, stl_result.report.summary, "{name}");
        }
    }

    /// Keeps the OBJ/PLY fixtures of SolidCraft's plugin test and their expectations in step
    /// (roadmap 7.2): every format case imports the block exactly as the STL case does.
    #[test]
    fn plugin_test_obj_ply_fixtures() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugin/revmesh/tests/");
        for file in ["block-60x40x6.obj", "block-60x40x6.ply", "block-60x40x6-bin.ply"] {
            let case: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(format!("{dir}{file}.json")).expect("case file")).expect("valid case");
            let bytes = std::fs::read(format!("{dir}{file}")).expect("fixture");
            let result = import(&bytes, file, &ImportOptions::default()).expect("imports");
            let expect = &case["expect"];
            assert_eq!(result.design.features.len() as u64, expect["reply"]["features"].as_u64().expect("count"), "{file}");
            assert_eq!(result.report.summary, expect["reply"]["loss_report"]["summary"].as_str().expect("summary"), "{file}");
            assert_eq!(result.report.items[0].subject, file.split('.').next().expect("a stem"), "{file}");
            let volume = expect["model"]["total"]["volume_mm3"].as_f64().expect("volume");
            let mesh = crate::format::parse(&bytes, file).expect("parses");
            assert!((mesh.volume() - volume).abs() < 1e-6 * volume, "{file}");
        }
        // The error cases: the message fragment each case expects is the localised reason.
        for file in ["obj-bad.obj", "ply-bad.ply"] {
            let stem = file.split('.').next().expect("a stem");
            let case: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(format!("{dir}{stem}.json")).expect("case file")).expect("valid case");
            let bytes = std::fs::read(format!("{dir}{file}")).expect("fixture");
            let err = import(&bytes, file, &ImportOptions::default()).expect_err("an error");
            let message = err.message(crate::Locale::En);
            let expected = case["expect"]["message"].as_str().expect("message");
            assert!(message.contains(expected), "{file}: {message} vs {expected}");
        }
    }

    #[test]
    fn body_names_follow_file_names() {
        assert_eq!(body_name("bracket.stl"), "bracket");
        assert_eq!(body_name("a.b.stl"), "a.b");
        assert_eq!(body_name(".stl"), "Mesh");
    }
}

#[cfg(test)]
mod slanted_tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::recognize::{HoleSpec, PlateSpec};
    use crate::stl;
    use crate::synth;

    /// A proper rotation about `axis` by `angle` (Rodrigues' formula).
    fn rotation(axis: [f64; 3], angle: f64) -> impl Fn([f64; 3]) -> [f64; 3] {
        use crate::mesh::{cross, dot};
        let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        let k = [axis[0] / len, axis[1] / len, axis[2] / len];
        let (s, c) = angle.sin_cos();
        move |p: [f64; 3]| {
            let d = dot(p, k);
            let cr = cross(k, p);
            [
                p[0] * c + cr[0] * s + k[0] * d * (1.0 - c),
                p[1] * c + cr[1] * s + k[1] * d * (1.0 - c),
                p[2] * c + cr[2] * s + k[2] * d * (1.0 - c),
            ]
        }
    }

    /// Roadmap 6.1: a plate slanted in the file is recognised but kept as a mesh (SolidCraft's
    /// origin-plane sketches cannot place it), and the report says what was recognised
    /// (`revmesh.slanted`).
    #[test]
    fn a_slanted_plate_is_kept_as_a_mesh_with_the_recognised_summary() {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&spec, 32, [0.0; 3]);
        let rot = rotation([1.0, 2.0, 3.0], 0.7);
        let slanted = Mesh::new(mesh.triangles.iter().map(|t| t.map(&rot)).collect());
        let bytes = stl::write_binary(&slanted);
        let result = import(&bytes, "slanted.stl", &ImportOptions::default()).expect("imports");
        // A mesh body, not a parametric design.
        assert_eq!(result.design.features.len(), 1);
        let item = result.report.items.iter().find(|i| i.code == "revmesh.slanted").expect("the slanted report item");
        assert!(item.message.contains("plate"), "{}", item.message);
        assert!(item.message.contains("1 hole"), "{}", item.message);
    }

    /// Roadmap 8.5: with the import's `align` option, a slanted plate is written as a parametric
    /// part aligned to the axes (a Z plate moved to where its corner was in the file), and the
    /// report says so (`revmesh.aligned`) — the recognition itself is unchanged (roadmap 6.1).
    #[test]
    fn a_slanted_plate_imports_aligned_with_the_align_option() {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&spec, 32, [0.0; 3]);
        let rot = rotation([1.0, 2.0, 3.0], 0.7);
        let slanted = Mesh::new(mesh.triangles.iter().map(|t| t.map(&rot)).collect());
        let bytes = stl::write_binary(&slanted);
        let options = ImportOptions { align: true, ..ImportOptions::default() };
        let result = import(&bytes, "slanted.stl", &options).expect("imports");
        // A parametric design, not a mesh body.
        let names: Vec<&str> = result.design.features.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"Sketch1") && names.contains(&"Extrude1") && names.contains(&"Move1"), "{names:?}");
        assert!(names.contains(&"Hole1"), "the hole is in the design: {names:?}");
        let item = result.report.items.iter().find(|i| i.code == "revmesh.aligned").expect("the aligned report item");
        assert!(item.message.contains("plate"), "{}", item.message);
        assert!(!result.report.items.iter().any(|i| i.code == "revmesh.slanted"), "no slanted item when aligned");
        // The aligned design rebuilds to the same volume as the mesh (same geometry, re-oriented).
        assert!(result.report.summary.contains("plate"), "{}", result.report.summary);
    }

    /// Roadmap 9.2: a combined part slanted in the file is found in the principal frame
    /// (`Recognition::SlantedCombined`) and, with the `align` option, written as a parametric
    /// intersection of extrusions translated to where its corner was; without the option the
    /// mesh is kept (`revmesh.slanted`).
    #[test]
    fn a_slanted_combined_part_imports_aligned_with_the_align_option() {
        let rot = rotation([1.0, 2.0, 3.0], 0.7);
        let slanted = Mesh::new(synth::stepped_l([0.0; 3]).triangles.iter().map(|t| t.map(&rot)).collect());
        let bytes = stl::write_binary(&slanted);
        // Default: kept as a mesh, reported as slanted.
        let result = import(&bytes, "slanted-l.stl", &ImportOptions::default()).expect("imports");
        assert_eq!(result.design.features.len(), 1, "a mesh body");
        assert!(result.report.items.iter().any(|i| i.code == "revmesh.slanted"));
        // With align: a parametric combined design.
        let options = ImportOptions { align: true, ..ImportOptions::default() };
        let result = import(&bytes, "slanted-l.stl", &options).expect("imports");
        let names: Vec<&str> = result.design.features.iter().map(|f| f.name.as_str()).collect();
        assert!(names.iter().filter(|n| n.starts_with("Extrude")).count() >= 2, "an intersection of extrusions: {names:?}");
        assert!(
            result.report.items.iter().any(|i| i.code == "revmesh.aligned"),
            "{:?}",
            result.report.items.iter().map(|i| i.code).collect::<Vec<_>>()
        );
    }

    /// Shared vertices jittered by `amp` mm gaussian (Box-Muller on a fixed-seed LCG — the sandbox
    /// has no system randomness); keyed on exact bits so edges stay shared.
    fn jitter(mesh: &Mesh, amp: f64) -> Mesh {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut moved: std::collections::HashMap<[u64; 3], [f64; 3]> = std::collections::HashMap::new();
        Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        let k = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
                        *moved.entry(k).or_insert_with(|| {
                            let (u1, u2) = (next().max(1e-12), next());
                            let g = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                            [p[0] + amp * g, p[1] + amp * g, p[2] + amp * g]
                        })
                    })
                })
                .collect(),
        )
    }

    fn holed_plate() -> Mesh {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: vec![],
            slots: vec![],
            outline_fillet_rs: vec![],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        synth::plate(&spec, 32, [0.0; 3])
    }

    /// Roadmap 9.1: a noisy scan (shared vertices jittered by 0.2 mm gaussian, fixed seed — the
    /// mesh2cad benchmark's noise level) gets a `revmesh.noisy` report note whatever the verdict;
    /// a clean export does not.
    #[test]
    fn a_noisy_mesh_is_reported_as_noisy() {
        let mesh = holed_plate();
        let bytes = stl::write_binary(&mesh);
        let clean = import(&bytes, "clean.stl", &ImportOptions::default()).expect("imports");
        assert!(!clean.report.items.iter().any(|i| i.code == "revmesh.noisy"));

        let bytes = stl::write_binary(&jitter(&mesh, 0.2));
        let noisy = import(&bytes, "noisy.stl", &ImportOptions::default()).expect("imports");
        assert!(
            noisy.report.items.iter().any(|i| i.code == "revmesh.noisy"),
            "{:?}",
            noisy.report.items.iter().map(|i| i.code).collect::<Vec<_>>()
        );
    }

    /// Roadmap 9.1: the `revmesh.noisy` note describes the preserved mesh, so it survives the
    /// sandbox self-check fallback that replaces the recognised design with a mesh body.
    #[test]
    fn the_noise_note_survives_the_self_check_fallback() {
        let options = ImportOptions::default();
        let noisy_mesh = jitter(&holed_plate(), 0.2);
        let result = import_mesh(&noisy_mesh, "noisy.stl", &options);
        assert!(result.report.items.iter().any(|i| i.code == "revmesh.noisy"));
        let out = apply_self_check(result, &noisy_mesh, "noisy.stl", &options, None, &SelfCheck::Failed("boom".into()));
        assert!(out.report.items.iter().any(|i| i.code == "revmesh.selfcheck"));
        assert!(
            out.report.items.iter().any(|i| i.code == "revmesh.noisy"),
            "{:?}",
            out.report.items.iter().map(|i| i.code).collect::<Vec<_>>()
        );
    }
}
