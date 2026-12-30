//! Joining designs: several parts, each recognised on its own, as the bodies of one design
//! (roadmap 10.7, `crate::bodies`).
//!
//! Every design revmesh writes numbers its features from 1 and names its parameters and its body
//! alike, so an appended design gets new feature ids, parameter names and body names, and every
//! reference to them is rewritten. Its solid-modifying features are also scoped to its own body
//! (`participants`): without that a cut works on every body of the design.

use std::collections::HashMap;

use super::{Constraint, Design, Feature, FeatureKind, HoleKind, PatternKind, Sketch};

impl Design {
    /// Appends `other`'s timeline to this one, its body called `body` (`body_2`, … where it
    /// builds several). Its user parameters are prefixed with `body` in lower case, its model
    /// parameters numbered on.
    pub fn append(&mut self, other: Design, body: &str) {
        let base = self.next_id - 1;
        let mut bodies: HashMap<String, String> = HashMap::new();
        for name in other.features.iter().flat_map(|f| &f.body_names) {
            let n = bodies.len();
            bodies.entry(name.clone()).or_insert_with(|| if n == 0 { body.to_owned() } else { format!("{body}_{}", n + 1) });
        }
        let prefix = body.to_lowercase();
        let mut model = self.params.iter().filter(|p| p.model).count();
        let params: HashMap<String, String> = other
            .params
            .iter()
            .map(|p| {
                let name = if p.model {
                    model += 1;
                    format!("d{model}")
                } else {
                    format!("{prefix}_{}", p.name)
                };
                (p.name.clone(), name)
            })
            .collect();
        for mut p in other.params {
            p.name.clone_from(&params[&p.name]);
            p.expr = rename_params(&p.expr, &params);
            self.params.push(p);
        }
        for mut f in other.features {
            f.renumber(base);
            f.kind.each_expression(&mut |e| *e = rename_params(e, &params));
            f.name = format!("{body} {}", f.name);
            for name in f.body_names.iter_mut().chain(f.kind.body_references()) {
                if let Some(new) = bodies.get(name) {
                    name.clone_from(new);
                }
            }
            if f.kind.modifies_existing_solid() {
                let mut own: Vec<String> = bodies.values().cloned().collect();
                own.sort();
                f.participants = own;
            }
            self.reserved_body_names.extend(f.body_names.iter().cloned());
            self.features.push(f);
        }
        self.next_id = base + other.next_id;
    }
}

impl Feature {
    /// Moves the feature's id, and every id it refers to, up by `base`.
    fn renumber(&mut self, base: u32) {
        self.id += base;
        match &mut self.kind {
            FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } => *sketch += base,
            FeatureKind::Loft { sections, .. } => sections.iter_mut().for_each(|s| s.sketch += base),
            FeatureKind::Pattern { features, .. } => features.iter_mut().for_each(|f| *f += base),
            FeatureKind::Fillet { edge_names, .. } | FeatureKind::Chamfer { edge_names, .. } => {
                for name in edge_names {
                    *name = crate::convert::remap_edge_name(name, &|id| base + id);
                }
            }
            _ => {}
        }
    }
}

impl FeatureKind {
    /// The bodies the feature refers to by name.
    fn body_references(&mut self) -> Vec<&mut String> {
        match self {
            Self::MeshImport { meshes, .. } => meshes.iter_mut().map(|m| &mut m.name).collect(),
            Self::MeshConvert { body, .. } => vec![body],
            Self::Move { bodies, .. } => bodies.iter_mut().collect(),
            Self::Combine { target, tools, .. } => std::iter::once(target).chain(tools).collect(),
            _ => Vec::new(),
        }
    }

    /// Calls `f` on every expression and parameter name the feature holds. The `match` lists every
    /// variant on purpose: an expression missed here would keep naming another body's parameter.
    fn each_expression(&mut self, f: &mut dyn FnMut(&mut String)) {
        match self {
            Self::MeshImport { .. } | Self::MeshConvert { .. } | Self::Combine { .. } | Self::Loft { .. } => {}
            Self::Sketch { plane, sketch } => {
                if let super::Plane::Placed { origin, .. } = plane {
                    origin.iter_mut().for_each(&mut *f);
                }
                sketch.each_expression(f);
            }
            Self::Extrude { extent, .. } => {
                f(&mut extent.distance);
                extent.start_offset.iter_mut().chain(&mut extent.taper).for_each(f);
            }
            Self::Revolve { angle, .. } => f(angle),
            Self::Hole { at, diameter, depth, hole, .. } => {
                at.iter_mut().chain([diameter]).chain(depth).for_each(&mut *f);
                match hole {
                    HoleKind::Simple => {}
                    HoleKind::Counterbore { cb_diameter: a, cb_depth: b } | HoleKind::Countersink { cs_diameter: a, cs_angle: b } => {
                        f(a);
                        f(b);
                    }
                }
            }
            Self::Pattern { pattern, .. } => match pattern {
                PatternKind::Rectangular { count1, spacing1, count2, spacing2, .. } => {
                    [count1, spacing1].into_iter().chain(count2).chain(spacing2).for_each(f);
                }
                PatternKind::Circular { origin, count, angle, .. } => origin.iter_mut().chain([count, angle]).for_each(f),
            },
            Self::Cylinder { base, radius, height, .. } => base.iter_mut().chain([radius, height]).for_each(f),
            Self::Cone { base, radius, top_radius, height, .. } => base.iter_mut().chain([radius, top_radius, height]).for_each(f),
            Self::Chamfer { distance, distance2, .. } => std::iter::once(distance).chain(distance2).for_each(f),
            Self::Sphere { centre, radius, .. } => centre.iter_mut().chain([radius]).for_each(f),
            Self::Box { corner, length, width, height, .. } => corner.iter_mut().chain([length, width, height]).for_each(f),
            Self::Move { translate, turn, .. } => {
                translate.iter_mut().for_each(&mut *f);
                if let Some(turn) = turn {
                    turn.origin.iter_mut().chain([&mut turn.angle]).for_each(f);
                }
            }
            Self::Fillet { radius, .. } => f(radius),
        }
    }
}

impl Sketch {
    fn each_expression(&mut self, f: &mut dyn FnMut(&mut String)) {
        for exprs in self.points.iter_mut().filter_map(|p| p.exprs.as_mut()) {
            f(&mut exprs.x);
            f(&mut exprs.y);
        }
        for constraint in &mut self.constraints {
            match constraint {
                Constraint::Length { param, .. }
                | Constraint::Diameter { param, .. }
                | Constraint::Radius { param, .. }
                | Constraint::DistanceX { param, .. }
                | Constraint::DistanceY { param, .. }
                | Constraint::Angle { param, .. } => f(param),
                Constraint::Horizontal { .. }
                | Constraint::Vertical { .. }
                | Constraint::Coincident { .. }
                | Constraint::Tangent { .. }
                | Constraint::Equal { .. }
                | Constraint::Midpoint { .. } => {}
            }
        }
    }
}

/// `expr` with every whole identifier that is a key of `names` replaced; units, functions and
/// numbers stay.
fn rename_params(expr: &str, names: &HashMap<String, String>) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(expr.len());
    let mut rest = expr;
    while let Some(first) = rest.chars().next() {
        let end = if word(first) { rest.find(|c| !word(c)).unwrap_or(rest.len()) } else { first.len_utf8() };
        let (token, tail) = rest.split_at(end);
        out.push_str(names.get(token).map_or(token, String::as_str));
        rest = tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{ImportOptions, import_mesh};
    use crate::mesh::Mesh;

    fn plate() -> Mesh {
        crate::stl::parse(include_bytes!("../../../../plugin/revmesh/tests/combined-holes.stl")).expect("fixture")
    }

    #[test]
    fn only_whole_names_are_replaced() {
        let names = HashMap::from([("base_x".to_owned(), "body2_base_x".to_owned()), ("d1".to_owned(), "d7".to_owned())]);
        assert_eq!(rename_params("(base_x - 2 mm)/2 + base_x2 + d1*d11", &names), "(body2_base_x - 2 mm)/2 + base_x2 + d7*d11");
        assert_eq!(rename_params("", &names), "");
    }

    #[test]
    fn an_appended_design_shares_no_name_or_id_and_cuts_only_its_own_body() {
        let one = import_mesh(&plate(), "a.stl", &ImportOptions::default()).design;
        assert!(one.params.iter().any(|p| p.model) && one.params.iter().any(|p| !p.model));
        let mut both = super::super::DesignBuilder::new("").build();
        both.append(one.clone(), "Body1");
        both.append(one.clone(), "Body2");
        assert_eq!(both.features.len(), 2 * one.features.len());
        let distinct = |mut v: Vec<String>| {
            let n = v.len();
            v.sort();
            v.dedup();
            v.len() == n
        };
        assert!(distinct(both.params.iter().map(|p| p.name.clone()).collect()));
        assert!(distinct(both.features.iter().map(|f| f.id.to_string()).collect()));
        assert!(distinct(both.features.iter().map(|f| f.name.clone()).collect()));
        let second = &both.features[one.features.len()..];
        // No reference of the second body points at the first.
        let text = serde_json::to_string(second).expect("JSON");
        assert!(!text.contains("body1_") && !text.contains("\"Body1\""), "{text}");
        for f in second {
            assert_eq!(f.participants, if f.kind.modifies_existing_solid() { vec!["Body2".to_owned()] } else { vec![] });
            if let FeatureKind::Extrude { sketch, .. } = &f.kind {
                assert!(second.iter().any(|s| s.id == *sketch && matches!(s.kind, FeatureKind::Sketch { .. })));
            }
        }
        assert!(second.iter().any(|f| !f.participants.is_empty()), "the hole is scoped");
    }
}
