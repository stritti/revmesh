//! A mesh of several separate bodies, taken apart and imported body by body (roadmap 10.7,
//! RM-026): plates of small parts, hinges printed in place, a box beside its lid.
//!
//! The recognisers and SolidCraft's own conversion both expect one body, so such a file stayed a
//! mesh even where every body in it is a plain part. Here each body goes through the import on its
//! own, and the designs are joined into one with a body each ([`Design::append`]).
//!
//! All or nothing: where every body is recognised the joined design is a fully recognised part.
//! Bodies nobody recognises are left to the solid fallback ([`crate::solid`]), which converts and
//! checks them together with the recognised ones. One body that is neither keeps the whole file a
//! mesh, as mixing solids with left-over mesh bodies would hide what is missing.
//!
//! Not taken apart: bodies that touch along an edge (not manifold as one mesh), and meshes with an
//! inner cavity (an inward-facing shell is no body).

use crate::budget::Budget;
use crate::design::{Design, DesignBuilder};
use crate::i18n::Locale;
use crate::import::{self, ImportOptions, ImportResult};
use crate::mesh::Mesh;
use crate::report::{LossItem, LossKind, Severity};

/// The most bodies a file is taken apart into: each is recognised on its own, in the import's one
/// deadline.
pub const MAX_BODIES: usize = 32;

/// Above this many triangles a mesh is not taken apart: the bodies are held beside the mesh, and
/// their recognition comes on top of the whole mesh's.
pub const MAX_SPLIT_TRIANGLES: usize = 100_000;

/// The most different summaries a report lists.
const MAX_SUMMARIES: usize = 3;

/// One body of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Its name in the design.
    pub name: String,
    /// Its part of the mesh.
    pub mesh: Mesh,
    /// Whether the recognisers took it; otherwise it is written as a mesh to convert.
    pub recognised: bool,
    /// Its import's summary, volume error, deviation and what was not carried over.
    summary: String,
    volume_error: Option<f64>,
    deviation: Option<f64>,
    items: Vec<LossItem>,
}

/// A file taken apart, every body recognised or small enough to convert.
#[derive(Debug, Clone, PartialEq)]
pub struct Bodies {
    /// Every body's history, one after the other. An unrecognised body is its mesh and the
    /// conversion into a solid, which [`crate::solid`] has to check.
    pub design: Design,
    /// The bodies, in the file's order.
    pub bodies: Vec<Body>,
    /// Whether a body's design has ring blends ([`ImportResult::ring_blends`]).
    pub ring_blends: bool,
    /// Whether any body's design has arcs read from short sides ([`ImportResult::cut_arcs`]).
    pub cut_arcs: bool,
    /// Whether some body's were read at the ends of its layers ([`ImportResult::layer_rims`]).
    pub layer_rims: bool,
}

/// The separate bodies of `mesh`, in the order of their first facets; `None` for a single body, for
/// more than [`MAX_BODIES`], and where a piece is not a closed solid of its own.
#[must_use]
pub fn split(mesh: &Mesh) -> Option<Vec<Mesh>> {
    if mesh.triangles.len() > MAX_SPLIT_TRIANGLES {
        return None;
    }
    let pieces = crate::mesh::components(mesh);
    let solid = |piece: &Mesh| piece.volume() > 0.0 && crate::recognize::topology_ok(piece);
    ((2..=MAX_BODIES).contains(&pieces.len()) && pieces.iter().all(solid)).then_some(pieces)
}

/// Takes `mesh` apart and imports each body. `None` when it is a single body, or as soon as the
/// unrecognised bodies are too large to convert.
#[must_use]
pub fn recognise(mesh: &Mesh, options: &ImportOptions, budget: &Budget) -> Option<Bodies> {
    if !crate::ablation::on(crate::ablation::Mechanism::Bodies) {
        return None;
    }
    // A body is exact or left out: no plugs, no approximation, and never turned out of its place
    // beside the others.
    let options = ImportOptions { whole_only: true, approximate: false, align: false, read_after: None, ..options.clone() };
    let pieces = split(mesh)?;
    // The largest first: one too large to convert that nobody recognises ends the attempt early.
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(pieces[i].triangles.len()));
    let mut imports: Vec<Option<ImportResult>> = vec![None; pieces.len()];
    let mut to_convert = 0;
    for i in order {
        if budget.cancelled() {
            return None;
        }
        let result = import::import_body(&pieces[i], &body_name(i), &options, &mut budget.for_body());
        if import::design_is_mesh_body(&result.design) {
            to_convert += pieces[i].triangles.len();
            if to_convert > crate::solid::MAX_SOLID_TRIANGLES {
                return None;
            }
        }
        imports[i] = Some(result);
    }
    let mut out =
        Bodies { design: DesignBuilder::new("").build(), bodies: Vec::new(), ring_blends: false, cut_arcs: false, layer_rims: false };
    for (i, (piece, result)) in pieces.into_iter().zip(imports.into_iter().flatten()).enumerate() {
        let name = body_name(i);
        let recognised = !import::design_is_mesh_body(&result.design);
        let design = if recognised { result.design } else { crate::solid::with_conversion(result.design)? };
        out.design.append(design, &name);
        out.ring_blends |= result.ring_blends;
        out.cut_arcs |= result.cut_arcs;
        out.layer_rims |= result.layer_rims;
        let metrics = result.report.details.metrics;
        // What keeps a body a mesh is told per body; notes on a recognised one are summed up.
        let items = result.report.items.into_iter().filter(|item| item.severity == Severity::Degraded);
        out.bodies.push(Body {
            items: items.map(|item| LossItem { subject: name.clone(), ..item }).collect(),
            name,
            mesh: piece,
            recognised,
            summary: result.report.summary,
            volume_error: metrics.volume_error,
            deviation: metrics.surface_deviation_mm,
        });
    }
    Some(out)
}

/// The name of the `i`-th body in the design.
fn body_name(i: usize) -> String {
    format!("Body{}", i + 1)
}

impl Bodies {
    /// Whether every body was recognised.
    #[must_use]
    pub fn complete(&self) -> bool {
        self.bodies.iter().all(|b| b.recognised)
    }

    /// How many bodies were recognised.
    #[must_use]
    pub fn recognised(&self) -> usize {
        self.bodies.iter().filter(|b| b.recognised).count()
    }

    /// The import of a file whose bodies were all recognised.
    #[must_use]
    pub(crate) fn into_result(self, body: &str, locale: Locale) -> ImportResult {
        let volume: f64 = self.bodies.iter().map(|b| b.mesh.volume()).sum();
        let change = self.bodies.iter().filter_map(|b| Some(b.volume_error? * b.mesh.volume())).sum::<f64>() / volume;
        let deviations: Vec<_> = self.bodies.iter().filter_map(|b| Some((b.name.clone(), b.deviation?))).collect();
        let summary = locale.format("report.bodies.summary", &[("count", &self.bodies.len()), ("parts", &self.summaries())]);
        let note = self.note(body, locale);
        let mut result = import::recognised_report(self.design, summary, change, &deviations, body, locale);
        result.report.items.insert(0, note);
        result.ring_blends = self.ring_blends;
        result.cut_arcs = self.cut_arcs;
        result.layer_rims = self.layer_rims;
        result
    }

    /// The report line that says the file was taken apart.
    pub(crate) fn note(&self, body: &str, locale: Locale) -> LossItem {
        let recognised = self.recognised();
        let args: [(&str, &dyn std::fmt::Display); 3] =
            [("count", &self.bodies.len()), ("recognised", &recognised), ("solids", &(self.bodies.len() - recognised))];
        LossItem::new(LossKind::Bodies, body, locale, &args)
    }

    /// Why the bodies that were not recognised were not.
    pub(crate) fn refusals(&self) -> impl Iterator<Item = LossItem> + '_ {
        self.bodies.iter().flat_map(|b| b.items.iter().cloned())
    }

    /// What the bodies are, equal ones counted: `2 × …; …`.
    fn summaries(&self) -> String {
        let mut counted: Vec<(&str, usize)> = Vec::new();
        for b in &self.bodies {
            match counted.iter_mut().find(|(s, _)| *s == b.summary) {
                Some((_, n)) => *n += 1,
                None => counted.push((&b.summary, 1)),
            }
        }
        let mut parts: Vec<_> =
            counted.iter().take(MAX_SUMMARIES).map(|(s, n)| if *n == 1 { (*s).to_owned() } else { format!("{n} × {s}") }).collect();
        if counted.len() > MAX_SUMMARIES {
            parts.push("…".into());
        }
        parts.join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::import_mesh;
    use crate::outcome::Attempt;

    /// A square frame with a thin wall standing inside it: two bodies the feature search does not
    /// assemble as one part.
    fn frame(x: f64) -> Mesh {
        let square = |lo: f64, hi: f64| vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
        crate::synth::prism(&square(0.0, 10.0), &[square(0.5, 9.5)], 10.0, [x, 0.0, 0.0])
    }

    fn wall(x: f64) -> Mesh {
        crate::synth::prism(&[[5.1, 1.0], [5.2, 1.0], [5.2, 9.0], [5.1, 9.0]], &[], 10.0, [x, 0.0, 0.0])
    }

    fn moved(mesh: &Mesh, x: f64) -> Mesh {
        Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| [p[0] + x, p[1], p[2]])).collect())
    }

    fn tetra(x: f64) -> Mesh {
        moved(&crate::mesh::tests::tetrahedron(10.0), x)
    }

    fn join(parts: &[Mesh]) -> Mesh {
        Mesh::new(parts.iter().flat_map(|m| m.triangles.iter().copied()).collect())
    }

    fn found(mesh: &Mesh) -> Option<Bodies> {
        recognise(mesh, &ImportOptions::default(), &Budget::unlimited())
    }

    /// The readers that failed on the whole part have not seen its bodies one by one.
    #[test]
    fn a_body_is_open_to_the_readers_the_whole_part_is_past() {
        let mesh = join(&[wall(0.0), frame(0.0), wall(20.0)]);
        let after = crate::recognize::Place { turned: false, reader: crate::recognize::Reader::LayerRims };
        let options = ImportOptions { read_after: Some(after), ..ImportOptions::default() };
        let result = import_mesh(&mesh, "pair.stl", &options);
        assert!(!import::design_has_mesh_body(&result.design), "{}", result.report.summary);
        assert!(result.report.summary.starts_with("3 bodies: 2 × "), "{}", result.report.summary);
    }

    #[test]
    fn bodies_the_recognisers_know_become_one_design() {
        let mesh = join(&[wall(0.0), frame(0.0), wall(20.0)]);
        let result = import_mesh(&mesh, "pair.stl", &ImportOptions::default());
        assert!(!import::design_has_mesh_body(&result.design), "{}", result.report.summary);
        let mut names: Vec<_> = result.design.features.iter().flat_map(|f| f.body_names.clone()).collect();
        names.dedup();
        assert_eq!(names, ["Body1", "Body2", "Body3"]);
        assert!(result.report.summary.starts_with("3 bodies: 2 × "), "{}", result.report.summary);
        assert_eq!(result.report.items[0].code, "revmesh.bodies");
        assert_eq!(result.report.details.outcome.expect("outcome").attempt, Attempt::Full);
        assert!(result.report.details.metrics.volume_error.expect("measured").abs() < 0.01);
        assert!(result.split.is_none());
        assert_eq!(crate::recognize::classify(&mesh), ("bodies", None));
    }

    #[test]
    fn an_unrecognised_body_leaves_the_file_a_mesh_with_the_split_for_the_solid_fallback() {
        let result = import_mesh(&join(&[frame(0.0), tetra(500.0)]), "mixed.stl", &ImportOptions::default());
        assert!(import::design_is_mesh_body(&result.design));
        let split = result.split.expect("both are small enough to convert");
        assert_eq!((split.bodies.len(), split.recognised(), split.complete()), (2, 1, false));
        assert_eq!(split.refusals().map(|i| i.subject).collect::<Vec<_>>(), ["Body2"]);
    }

    #[test]
    fn what_is_not_a_set_of_solids_is_not_taken_apart() {
        assert!(split(&tetra(0.0)).is_none(), "one body");
        let mut open = tetra(0.0);
        open.triangles.pop();
        assert!(split(&join(&[tetra(50.0), open])).is_none(), "an open body");
        // The same facets turned inside out: the wall of a cavity.
        let cavity = Mesh::new(tetra(0.0).triangles.iter().map(|t| [t[0], t[2], t[1]]).collect());
        assert!(split(&join(&[tetra(50.0), cavity])).is_none(), "a cavity");
        let many: Vec<_> = (0..=MAX_BODIES).map(|i| tetra(20.0 * i as f64)).collect();
        assert!(split(&join(&many)).is_none(), "too many");
        assert_eq!(split(&join(&many[1..])).expect("just enough").len(), MAX_BODIES);
    }

    #[test]
    fn a_cancelled_import_takes_nothing_apart() {
        assert!(recognise(&join(&[tetra(0.0), tetra(50.0)]), &ImportOptions::default(), &Budget::new(16, || true)).is_none());
        assert!(found(&join(&[tetra(0.0), tetra(50.0)])).is_some());
    }

    #[test]
    fn different_parts_are_listed_up_to_a_limit() {
        let mut b = found(&join(&[tetra(0.0), tetra(20.0), tetra(40.0), tetra(60.0), tetra(80.0)])).expect("split");
        for (body, s) in b.bodies.iter_mut().zip(["a", "b", "a", "c", "d"]) {
            body.summary = s.into();
        }
        assert_eq!(b.summaries(), "2 × a; b; c; …");
    }
}
