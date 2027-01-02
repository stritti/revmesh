//! # revmesh-plugin
//!
//! The SolidCraft side of revmesh: a WebAssembly component in the `importer-plugin` world of
//! `craft:plugin@0.2.0` (vendored in `wit/plugin.wit`, from SolidCraft 0.62.0). It reads the file
//! SolidCraft hands it, lets [`revmesh_core`] do the work, and writes the design back.
//!
//! A user-initiated import runs with the host's effective 4 GiB memory (the declared 128 MiB only
//! governs install-time checks and hooks), so nothing is held twice anyway: the file is parsed
//! chunk by chunk as it is read, the mesh moves into the design, and the design is serialised
//! straight into 1 MiB writes to the host.
//!
//! Build it for `wasm32-unknown-unknown` (SolidCraft links no WASI) and wrap the module as a
//! component; `cargo xtask dist` does both and packages the plugin.
//!
//! A recognised design is also checked in the app's own sandbox before it is written: the
//! manifest requests the `evaluate@0.2` capability, the serialised design is staged and
//! `document.inspect` rebuilds it there, and a timeline feature that fails falls back to the
//! mesh body with the reason in the loss report (roadmap 7.1; the policy itself lives in
//! `revmesh_core::import::apply_self_check`). The import itself decides what the result is: it
//! always tries recognition and keeps the mesh body where nothing is recognised or the mesh is
//! too large for recognition (`MAX_RECOGNITION_TRIANGLES` in `revmesh_core::import`; up to
//! `MAX_SIMPLIFY_TRIANGLES` the core first merges coplanar facets losslessly, so such a mesh is
//! recognised after all).
//!
//! Every import also checks whether a newer release than this build is out and notes it in the
//! loss report. The sandbox has no network, so the newest release cannot be asked for at import
//! time: `cargo xtask dist` bakes it into the component as `REVMESH_LATEST_VERSION` (see
//! [`latest_release`]). A release published after this component was packaged is therefore not
//! visible to the plugin — the fresh check runs where the network exists, in `cargo xtask
//! plugin-test` and `cargo xtask check`; detecting it inside SolidCraft would need a host
//! interface in `craft:plugin` that does not exist in 0.2.0.
//!
//! On any other target the crate is empty: the bindings export symbols a native linker refuses,
//! and everything worth testing natively lives in `revmesh-core`. Lint it with
//! `cargo clippy -p revmesh-plugin --target wasm32-unknown-unknown`.

#![cfg(target_arch = "wasm32")]
#![allow(unsafe_code, missing_docs, unreachable_pub, clippy::pedantic)] // generated bindings

wit_bindgen::generate!({ path: "wit", world: "importer-plugin" });

use craft::plugin::types::{FieldFailure, PluginError};
use craft::plugin::{control, design, evaluate, log, source};
use exports::craft::plugin::importer::Guest;
use revmesh_core::format::MeshReader;
use revmesh_core::import::{self, SelfCheck};
use revmesh_core::mesh::Mesh;
use revmesh_core::{ImportOptions, Locale, solid, version};

/// Largest read or write the host accepts in one call.
const CHUNK: usize = 1 << 20;

// Binary STL expands from 50 to 72 bytes per triangle; OBJ and PLY hold shared vertices, so they
// expand less. A user-initiated import runs with the host's effective 4 GiB memory regardless of
// the 128 MiB the manifest declares (SolidCraft `docs/plugins.md` at the pinned tag, Importers
// section — the declared `runtime.limits` only govern install-time checks, dialog hooks and
// listeners; see `research/plugin-limits-relaxation.md`), and file reads have no host byte limit,
// so a file up to 256 MiB always fits on its own: the mesh (72 bytes per triangle, so 256 MiB of
// binary STL is ≈ 5.4 M triangles ≈ 387 MiB) plus the 1 MiB read chunk and the 1 MiB write buffer
// stay far inside it — as long as the mesh is never held twice, which is why a mesh body above
// the recognition gate is built by moving the mesh, not cloning it (`import_mesh_owned` in
// `revmesh-core`). Text formats that would expand beyond the budget still fail cleanly at
// allocation (`try_reserve` → `MeshError::Allocation`), never as a trap. Recognition is the
// expensive part — it builds face and wall indexes on top of the mesh (measured: about 250 bytes
// per triangle in all) — so the core gates it at `MAX_RECOGNITION_TRIANGLES`, first merging
// coplanar facets losslessly up to `MAX_SIMPLIFY_TRIANGLES` (see `import_mesh_owned` in
// `revmesh-core`). Rotated X/Y recognition attempts hold a second mesh copy on top, so
// `recognize` skips them above `MAX_ROTATED_TRIANGLES` and only tries Z then. A mesh whose body
// would serialise beyond `MAX_DESIGN_BYTES` is rejected up front (`import::check_design_budget`),
// so the write can never fail mid-way on size.
const MAX_BYTES: u64 = 256 << 20;

struct Importer;

impl Guest for Importer {
    fn import_file(_entry: String, file: source::FileInfo, options: String) -> Result<String, PluginError> {
        let locale = built_locale();
        let update = version::update_notice(env!("CARGO_PKG_VERSION"), latest_release(), locale);
        if let Some(notice) = &update {
            note(log::Level::Warn, &notice.message);
        }
        let mut options = ImportOptions::from_json(&options).map_err(|e| invalid("options", e))?;
        options.locale = locale;
        let mut mesh = read_mesh(&file, MAX_BYTES, locale)?;
        // An inch file is scaled to millimetres in place, so the mesh is held only once.
        import::convert_units(&mut mesh, options.units).map_err(|e| invalid("file", e.message(locale)))?;
        // Above the independent design-size threshold an inch file's coordinates no longer survive
        // a single-precision round trip after the scaling, so the serialised mesh body can grow
        // past the design write budget; fail early and cleanly instead of letting the host refuse
        // the design mid-write. The threshold is decoupled from the recognition gates on purpose:
        // any mesh large enough to overflow the budget is checked, recognised or not.
        if mesh.triangles.len() > import::MAX_UNCHECKED_DESIGN_TRIANGLES {
            import::check_design_budget(&mesh).map_err(|e| invalid("file", e.message(locale)))?;
        }
        control::progress(0.5, locale.text("progress.recognising"));
        // The mesh is handed over, so a mesh-body fallback moves it instead of cloning it — at
        // 256 MiB of STL the mesh alone is ≈ 387 MiB, and twice would not fit a 1 GiB budget.
        // A recognised result gets the mesh back, for the sandbox self-check fallback below.
        // Bounded candidates and cancellation (RM-004): recognition stops safely — the mesh is
        // kept — when the candidate budget is spent or the host cancelled, before the hard
        // fuel/deadline limit.
        let mut budget = revmesh_core::budget::Budget::new(revmesh_core::budget::MAX_CANDIDATES, control::cancelled);
        let import::OwnedImport { mut result, mesh: mut mesh_back } =
            import::import_mesh_owned_with_budget(mesh, &file.name, &options, &mut budget);
        // An explicit user cancellation must not continue into the self-check, the mesh
        // fallback or the design write; only internal budget exhaustion falls back to the mesh.
        if budget.cancelled() {
            return Err(PluginError::Cancelled);
        }
        let mut probes = None;
        if !import::design_is_mesh_body(&result.design) {
            control::progress(0.62, locale.text("progress.checking"));
            // RM-058: the first design the app builds as the part is kept. Fillets and chamfers picked
            // only by points get the host's own edge names first, so a parameter change keeps them on
            // their edges; a design whose named blends fail is checked again with its points alone.
            let mut staged = Staged::default();
            let source = mesh_back.as_ref().filter(|_| result.claims_the_mesh(&options));
            let (mut check, probed) = staged.check(&mut result.design, source)?;
            // A design that fails, or is not the part, leaves the part to the next reader: the mesh is
            // imported again with the readers up to the last one left out. It goes in and comes back, so
            // it is held once, and stays available for the mesh-body fallback below. A part whose first
            // design passes stages nothing more.
            let mut next = result.next_try(&options, staged.built);
            let mut reason = check.clone();
            while let SelfCheck::Failed(why) = &reason
                && staged.count < import::MAX_STAGED_CANDIDATES
                && let Some(variant) = next.take()
                && let Some(mesh) = mesh_back.take()
            {
                note(log::Level::Warn, &format!("candidate {} failed the rebuild check: {why}", staged.count));
                if control::cancelled() {
                    return Err(PluginError::Cancelled);
                }
                let mut budget = revmesh_core::budget::Budget::new(revmesh_core::budget::MAX_CANDIDATES, control::cancelled);
                let retried = import::import_mesh_owned_with_budget(mesh, &file.name, &variant, &mut budget);
                if budget.cancelled() {
                    return Err(PluginError::Cancelled);
                }
                mesh_back = retried.mesh;
                let mut candidate = retried.result;
                if import::design_is_mesh_body(&candidate.design) {
                    break;
                }
                let source = mesh_back.as_ref().filter(|_| candidate.claims_the_mesh(&options));
                (reason, _) = staged.check(&mut candidate.design, source)?;
                next = candidate.next_try(&variant, staged.built);
                if !matches!(reason, SelfCheck::Failed(_)) {
                    result = candidate;
                    check = reason.clone();
                }
            }
            probes = probed;
            // A cancellation during the self-check or the probes must not continue into the
            // design write.
            if control::cancelled() {
                return Err(PluginError::Cancelled);
            }
            if let SelfCheck::Failed(reason) = &check {
                note(log::Level::Warn, &format!("the recognised design failed the app's rebuild check: {reason}"));
            }
            // The recognised design is checked in the app's sandbox before it is written (roadmap
            // 7.1); when the app cannot rebuild it the import falls back to the mesh body, which
            // apply_self_check rebuilds from the mesh it gets back — no second mesh is held.
            match mesh_back.as_ref() {
                Some(mesh) => result = import::apply_self_check(result, mesh, &file.name, &options, update, &check),
                None => {
                    if let Some(notice) = update {
                        result.report.push(notice);
                    }
                }
            }
        } else if let Some(notice) = update {
            result.report.push(notice);
        }
        // A part that stays a mesh: the app's own conversion may still make a solid of it, which is
        // used only where it matches the mesh (`revmesh_core::solid`).
        if let Some(mesh) = mesh_back.as_ref()
            && let Some(candidate) = solid::candidate(&result, mesh)
        {
            control::progress(0.65, locale.text("progress.solid"));
            let replies = solid_replies(&candidate);
            if control::cancelled() {
                return Err(PluginError::Cancelled);
            }
            match solid::check(&candidate, &replies) {
                Ok(check) => result = solid::apply(result, candidate, &check, &options),
                Err(reason) => note(log::Level::Info, &format!("the part stays a mesh, no solid: {reason}")),
            }
        }
        // The capability probes describe the host, not the part: they ride on the final report,
        // also when the self-check fell back to the mesh body.
        if let Some(probes) = probes {
            result.report.details.probes = Some(probes);
        }
        control::progress(0.6, locale.text("progress.writing"));
        let mut out = HostWriter { buffer: Vec::with_capacity(CHUNK), error: None };
        let written = result.design.write_json(&mut out).and_then(|()| out.flush_buffer());
        if let Some(error) = out.error {
            return Err(error);
        }
        written.map_err(|e| PluginError::Trap(format!("writing the design: {e}")))?;
        control::progress(1.0, locale.text("progress.done"));
        Ok(result.report.to_json())
    }
}

/// Writes `text` to the app's log, cut to the length it takes.
fn note(level: log::Level, text: &str) {
    log::log(level, import::log_text(text));
}

/// Reads and parses the file being imported (path `""`) chunk by chunk.
fn read_mesh(file: &source::FileInfo, max_bytes: u64, locale: Locale) -> Result<Mesh, PluginError> {
    let mut offset = 0u64;
    let mut reader: Option<MeshReader> = None;
    while offset < file.size {
        if control::cancelled() {
            return Err(PluginError::Cancelled);
        }
        let chunk = source::read("", offset, CHUNK as u32)?;
        if chunk.is_empty() {
            break;
        }
        let mesh = match &mut reader {
            Some(mesh) => mesh,
            // The first chunk holds the header (1 MiB is far more than `MeshReader::HEAD`), and the
            // file's name tells the format.
            None => reader.insert(
                MeshReader::new_with_size_limit(&chunk, file.size, max_bytes, &file.name)
                    .map_err(|e| invalid("file", e.message(locale)))?,
            ),
        };
        mesh.push(&chunk).map_err(|e| invalid("file", e.message(locale)))?;
        offset += chunk.len() as u64;
        control::progress(0.4 * offset as f32 / file.size.max(1) as f32, locale.text("progress.reading"));
    }
    let reader = match reader {
        Some(reader) => reader,
        None => MeshReader::new(&[], 0, &file.name).map_err(|e| invalid("file", e.message(locale)))?,
    };
    reader.finish().map_err(|e| invalid("file", e.message(locale)))
}

/// The designs of one import staged for the self-check, counted against
/// [`import::MAX_STAGED_CANDIDATES`].
#[derive(Default)]
struct Staged {
    count: usize,
    json: Vec<u8>,
    /// Whether the app built the design checked last, be it the part or not.
    built: bool,
}

impl Staged {
    /// Names the edges `design` picks by points and checks it against the part's `mesh`; when that fails,
    /// checks it once more with the points alone. Leaves the design as it was checked last.
    fn check(
        &mut self,
        design: &mut revmesh_core::design::Design,
        mesh: Option<&Mesh>,
    ) -> Result<(SelfCheck, Option<revmesh_core::probe::ProbeReport>), PluginError> {
        let unnamed = name_picked_edges(design);
        let checked = self.check_once(design, mesh);
        let (SelfCheck::Failed(reason), Some(unnamed)) = (&checked.0, unnamed) else { return Ok(checked) };
        if self.count >= import::MAX_STAGED_CANDIDATES {
            return Ok(checked);
        }
        note(log::Level::Warn, &format!("the design with named blend edges failed the rebuild check: {reason}"));
        if control::cancelled() {
            return Err(PluginError::Cancelled);
        }
        *design = unnamed;
        Ok(self.check_once(design, mesh))
    }

    fn check_once(
        &mut self,
        design: &revmesh_core::design::Design,
        mesh: Option<&Mesh>,
    ) -> (SelfCheck, Option<revmesh_core::probe::ProbeReport>) {
        self.json.clear();
        self.count += 1;
        if design.write_json(&mut self.json).is_err() {
            return (SelfCheck::Unavailable, None);
        }
        let (verdict, probes, built) = self_check(&self.json, mesh);
        self.built = built;
        (verdict, probes)
    }
}

/// Stages the serialised design in the app's private sandbox (capability `evaluate@0.2`) in 1 MiB
/// pieces, runs the read-only commands the pinned WIT allows on it — probing each host operation
/// explicitly (roadmap 10.3, RM-007), `document.inspect` first because it opens the design and
/// evaluates its history — and discards the session. A design the host cannot read fails the
/// check. Other call errors, such as exceeding the reply size limit, leave the result unchecked.
/// A design that builds is then held against `mesh`, where one is given: it fails when it is not the part.
/// Returns the check's verdict, the probe report and whether the design builds.
fn self_check(design_json: &[u8], mesh: Option<&Mesh>) -> (SelfCheck, Option<revmesh_core::probe::ProbeReport>, bool) {
    let mut staged = true;
    for chunk in design_json.chunks(CHUNK) {
        if let Err(error) = evaluate::stage(chunk) {
            note(log::Level::Warn, &format!("the sandbox self-check is unavailable: {error:?}"));
            staged = false;
            break;
        }
    }
    if !staged {
        evaluate::reset();
        return (SelfCheck::Unavailable, None, false);
    }
    let mut probes = Vec::new();
    let mut verdict = SelfCheck::Unavailable;
    let mut built = std::collections::BTreeMap::new();
    // The topology probes (model.edges, model.faces) are body-scoped: they need the staged
    // design's body by name, or the host records them as unsupported.
    let body = revmesh_core::probe::first_body_name(design_json);
    for command in revmesh_core::probe::EVALUATE_COMMANDS {
        let args = revmesh_core::probe::args_for(command, body.as_deref());
        let outcome = evaluate::run(command, &args);
        if command == "document.inspect" {
            verdict = match &outcome {
                Ok(reply) => SelfCheck::from_inspect_reply(reply),
                Err(PluginError::InvalidInput(FieldFailure { field, reason })) => SelfCheck::from_invalid_input(field, reason.clone()),
                Err(error) => {
                    note(log::Level::Warn, &format!("the sandbox self-check could not run: {error:?}"));
                    SelfCheck::Unavailable
                }
            };
        }
        if let Ok(reply) = &outcome {
            built.insert(command, reply.clone());
        }
        // A command-level failure arrives as a JSON reply with a top-level `error`, not as a call
        // error: parse the reply and record it as unsupported (see ProbeOutcome::from_reply).
        let probe = match &outcome {
            Ok(reply) => revmesh_core::probe::ProbeOutcome::from_reply(command, reply),
            Err(error) => revmesh_core::probe::ProbeOutcome {
                operation: command.to_owned(),
                state: revmesh_core::probe::ProbeState::Unsupported,
                note: format!("{error:?}"),
            },
        };
        probes.push(probe);
    }
    evaluate::reset();
    let builds = verdict == SelfCheck::Passed;
    if builds
        && let Some(mesh) = mesh
        && let [Some(measure), Some(faces), Some(edges)] = ["inspect.measure", "model.faces", "model.edges"].map(|c| built.get(c))
        && let Err(reason) = solid::check_design(mesh, measure, faces, edges)
    {
        verdict = SelfCheck::Failed(reason);
    }
    let placement = placement_probe();
    // RM-040 (roadmap 11.1): probe the write features the importer may want to emit — revolve,
    // extrude taper, draft, mirror, sphere, torus, shell, placed sketch planes — each staged as a
    // minimal design carrying the feature and opened with document.inspect.
    for operation in revmesh_core::probe::FEATURE_PROBES {
        // An explicit user cancellation stops the probe loop immediately (AGENTS.md): reset the
        // session and leave the rest unprobed; the caller re-checks and returns Cancelled.
        if control::cancelled() {
            evaluate::reset();
            return (SelfCheck::Unavailable, None, builds);
        }
        let outcome = match revmesh_core::probe::feature_probe_design(operation) {
            Some(design) => {
                let staged = stage_design(&design);
                let reply = if staged {
                    evaluate::run(revmesh_core::probe::FEATURE_PROBE_COMMAND, "{}")
                } else {
                    Err(PluginError::InvalidInput(FieldFailure { field: "stage".into(), reason: "staging failed".into() }))
                };
                evaluate::reset();
                let reply = match reply {
                    Ok(reply) => Ok(reply),
                    Err(error) => Err(format!("{error:?}")),
                };
                revmesh_core::probe::feature_outcome(operation, staged, reply.as_deref().map_err(|e| e.as_str()))
            }
            None => revmesh_core::probe::feature_outcome(operation, false, Err("no probe design")),
        };
        probes.push(outcome);
    }
    (verdict, Some(revmesh_core::probe::ProbeReport::new(probes, placement)), builds)
}

/// Names the edges of the design's fillets and chamfers that pick them only by points (roadmap
/// 11.4, `revmesh_core::edge_names`): stages the design up to the first such feature, lists its
/// bodies' edges with `model.edges`, gives each point the name of the edge it lies on, and goes on with the next
/// one still unnamed. Returns
/// the design as it was before the names when any feature was named, for the caller's retry; the
/// design keeps its points alone when the host cannot list the edges.
fn name_picked_edges(design: &mut revmesh_core::design::Design) -> Option<revmesh_core::design::Design> {
    let original = design.clone();
    let named = revmesh_core::edge_names::name_in_stages(design, |core, bodies| {
        let mut replies = Vec::new();
        if control::cancelled() || !stage_design(&core.to_json()) {
            return replies;
        }
        for body in bodies {
            match evaluate::run("model.edges", &revmesh_core::probe::args_for("model.edges", Some(body))) {
                Ok(reply) => replies.push(reply),
                Err(error) => note(log::Level::Warn, &format!("the blend edges could not be listed: {error:?}")),
            }
        }
        evaluate::reset();
        replies
    });
    (named > 0).then_some(original)
}

/// The app's replies to the solid check's commands on the staged candidate, up to the first call
/// that fails: the check refuses an incomplete list, so the mesh stays.
fn solid_replies(candidate: &solid::Candidate) -> Vec<String> {
    let mut replies = Vec::new();
    if stage_design(&candidate.design.to_json()) {
        for (command, args) in candidate.commands() {
            if control::cancelled() {
                break;
            }
            match evaluate::run(command, &args) {
                Ok(reply) => replies.push(reply),
                Err(error) => {
                    note(log::Level::Info, &format!("the solid could not be checked: {command}: {error:?}"));
                    break;
                }
            }
        }
        evaluate::reset();
    }
    replies
}

/// Stages a serialised design in 1 MiB chunks; `false` when staging failed.
fn stage_design(design_json: &str) -> bool {
    let mut staged = true;
    for chunk in design_json.as_bytes().chunks(CHUNK) {
        if evaluate::stage(chunk).is_err() {
            staged = false;
            break;
        }
    }
    if !staged {
        evaluate::reset();
    }
    staged
}

/// RM-008: probes whether the host can place a body at an arbitrary pose — stages the minimal
/// turned-move design from the core (`rotate_axis` + `angle`) and measures it: only a body whose
/// footprint actually turned answers supported. Otherwise the answer is unsupported, explicitly, and slanted parts keep their pose-or-refuse behaviour (kept as a mesh;
/// the import's `align` option is the separate, explicit reorientation). The plugin crate holds no
/// JSON dependency, so building and interpreting the probe design stays in the core.
fn placement_probe() -> revmesh_core::probe::ProbeOutcome {
    let probe_json = revmesh_core::probe::placement_probe_design();
    if !stage_design(&probe_json) {
        return revmesh_core::probe::placement_outcome(Err("the probe design could not be staged"));
    }
    let outcome = evaluate::run(revmesh_core::probe::PLACEMENT_COMMAND, "{}");
    evaluate::reset();
    let reply = match outcome {
        Ok(reply) => Ok(reply),
        Err(error) => Err(format!("{error:?}")),
    };
    revmesh_core::probe::placement_outcome(reply.as_deref().map_err(|e| e.as_str()))
}

/// Buffers the serialised design and hands it to `design::write` 1 MiB at a time. A host error
/// is kept in `error`, as `std::io::Error` cannot carry it.
struct HostWriter {
    buffer: Vec<u8>,
    error: Option<PluginError>,
}

impl HostWriter {
    fn flush_buffer(&mut self) -> std::io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        match design::write(&self.buffer) {
            Ok(()) => {
                self.buffer.clear();
                Ok(())
            }
            Err(error) => {
                self.error = Some(error);
                Err(std::io::Error::other("SolidCraft refused the design"))
            }
        }
    }
}

impl std::io::Write for HostWriter {
    fn write(&mut self, mut bytes: &[u8]) -> std::io::Result<usize> {
        let written = bytes.len();
        while !bytes.is_empty() {
            let room = CHUNK - self.buffer.len();
            let (now, later) = bytes.split_at(room.min(bytes.len()));
            self.buffer.extend_from_slice(now);
            bytes = later;
            if self.buffer.len() == CHUNK {
                self.flush_buffer()?;
            }
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flush_buffer()
    }
}

/// The language this component was built for: `REVMESH_LOCALE` at compile time (`cargo xtask
/// dist` sets it per package), English when unset.
fn built_locale() -> Locale {
    option_env!("REVMESH_LOCALE").and_then(Locale::from_code).unwrap_or_default()
}

/// The newest release, baked into the component at package time: `cargo xtask dist` builds with
/// `REVMESH_LATEST_VERSION` set to the latest GitHub release (the sandbox itself has no
/// network, so the import-time check in [`Importer::import_file`] compares against this). Built
/// without it, the plugin's own version stands in and the check finds nothing newer.
fn latest_release() -> &'static str {
    option_env!("REVMESH_LATEST_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

export!(Importer);
