//! Topological names for edges picked only by points (roadmap 11.4): the blend fillets and
//! chamfers [`crate::sharp_core::push_blends`] appends to a recognised sharp core name no edges,
//! because the core's writers (plate, profile, combined, stack) keep no face-name map of their
//! own. SolidCraft re-finds such an edge on the nearest edge when a parameter moves the geometry,
//! which can land on the wrong edge or none. The host names every edge itself (`model.edges`:
//! `<face A>|<face B>`), so the importer asks it: it stages the design up to the first unnamed
//! fillet or chamfer ([`unnamed_edge_core`]), lists the bodies' edges, and [`name_picked_edges`]
//! gives each picked point the name of the one edge it lies on. The names come from the host, so
//! they hold for every writer alike — no writer-specific map, no per-part rule.
//!
//! Exact or nothing: a feature is named only when every one of its points lies on exactly one
//! listed edge (within [`ON_EDGE`]); otherwise it keeps its points alone, as before.

use serde_json::Value;

use crate::design::{Design, FeatureKind};

type Vec3 = [f64; 3];

/// How far a picked point may lie off an edge and still pick it (mm). The pick points are
/// snapped to a thousandth of a millimetre, so this leaves ample room for that and the host's
/// own rounding, and is still far below any feature the recognisers write.
pub const ON_EDGE: f64 = 0.01;

/// The design to stage before the first fillet or chamfer that names no edges: a copy of `design`
/// with that feature and everything after it left out, plus the names of the bodies its features
/// create (for `model.edges`). `None` when there is no unnamed fillet or chamfer. Only the run of
/// fillets and chamfers starting there is named (`naming_run`): a feature after the run (a
/// `Move`, a cut) could put a later edge on a face, or in a frame, the staged design does not have.
#[must_use]
pub fn unnamed_edge_core(design: &Design) -> Option<(Design, Vec<String>)> {
    let first = naming_run(design)?.start;
    let mut core = design.clone();
    core.features.truncate(first);
    let mut bodies: Vec<String> = Vec::new();
    for name in core.features.iter().flat_map(|f| f.body_names.iter()) {
        if !bodies.contains(name) {
            bodies.push(name.clone());
        }
    }
    (!core.features.is_empty() && !bodies.is_empty()).then_some((core, bodies))
}

/// The features the staged core can name: from the first fillet or chamfer that names no edges
/// up to the first feature that is neither.
fn naming_run(design: &Design) -> Option<std::ops::Range<usize>> {
    let first = design.features.iter().position(|f| unnamed_points(&f.kind).is_some())?;
    let len =
        design.features[first..].iter().take_while(|f| matches!(f.kind, FeatureKind::Fillet { .. } | FeatureKind::Chamfer { .. })).count();
    Some(first..first + len)
}

/// The points of a fillet or chamfer that names none of its edges.
fn unnamed_points(kind: &FeatureKind) -> Option<&[Vec3]> {
    match kind {
        FeatureKind::Fillet { edge_names, edges, .. } | FeatureKind::Chamfer { edge_names, edges, .. }
            if edge_names.is_empty() && !edges.is_empty() =>
        {
            Some(edges)
        }
        _ => None,
    }
}

/// One edge as `model.edges` lists it.
#[derive(Debug, Clone, PartialEq)]
struct ListedEdge {
    name: Option<String>,
    shape: Shape,
}

/// What the three points `model.edges` gives (start, mid, end) and the length say an edge is.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    /// A straight edge from `.0` to `.1`.
    Line(Vec3, Vec3),
    /// A circular arc (or a whole circle) with its centre, radius and plane normal; `span` is
    /// `None` for a whole circle, else the arc's start direction, its sweep in radians and the
    /// in-plane second axis.
    Arc { centre: Vec3, radius: f64, normal: Option<Vec3>, span: Option<(Vec3, Vec3, f64)> },
    /// Neither: only its points' bounding box is known.
    Other(Vec3, Vec3),
}

/// Reads the edges of one `model.edges` reply (`{"body": .., "edges": [..]}`); an error reply
/// or another shape gives none.
fn listed_edges(reply: &str) -> Vec<ListedEdge> {
    let Ok(v) = serde_json::from_str::<Value>(reply) else { return Vec::new() };
    let Some(edges) = v.get("edges").and_then(Value::as_array) else { return Vec::new() };
    let point = |e: &Value, k: &str| -> Option<Vec3> {
        let a = e.get(k)?.as_array()?;
        (a.len() == 3).then(|| [a[0].as_f64(), a[1].as_f64(), a[2].as_f64()]).and_then(|p| Some([p[0]?, p[1]?, p[2]?]))
    };
    edges
        .iter()
        .filter_map(|e| {
            let (s, m, t) = (point(e, "start")?, point(e, "mid")?, point(e, "end")?);
            let length = e.get("length")?.as_f64()?;
            let name = e.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned);
            Some(ListedEdge { name, shape: shape(s, m, t, length) })
        })
        .collect()
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: Vec3) -> Option<Vec3> {
    let n = norm(a);
    (n > 1e-12).then(|| scale(a, 1.0 / n))
}

/// Classifies an edge from its start `s`, mid `m`, end `t` and `length`: straight when the chord
/// is its length, a whole circle when it closes and its length is the circle's through the
/// diametrically opposite mid, an arc when the circle through the three points has its length.
#[allow(clippy::many_single_char_names)] // start s, mid m, end t, as in the geometry
fn shape(s: Vec3, m: Vec3, t: Vec3, length: f64) -> Shape {
    let tol = ON_EDGE.max(length * 1e-6);
    let chord = norm(sub(t, s));
    let lo = [s[0].min(m[0]).min(t[0]), s[1].min(m[1]).min(t[1]), s[2].min(m[2]).min(t[2])];
    let hi = [s[0].max(m[0]).max(t[0]), s[1].max(m[1]).max(t[1]), s[2].max(m[2]).max(t[2])];
    let other = Shape::Other(lo, hi);
    if (chord - length).abs() <= tol && chord > tol {
        // The mid must lie on the chord too.
        let mid = scale(add(s, t), 0.5);
        return if norm(sub(m, mid)) <= tol { Shape::Line(s, t) } else { other };
    }
    if chord <= tol {
        let radius = norm(sub(m, s)) / 2.0;
        let full = 2.0 * std::f64::consts::PI * radius;
        return if radius > tol && (full - length).abs() <= tol.max(length * 1e-4) {
            Shape::Arc { centre: scale(add(s, m), 0.5), radius, normal: None, span: None }
        } else {
            other
        };
    }
    // The circle through s, m, t.
    let (a, b) = (sub(m, s), sub(t, s));
    let n = cross(a, b);
    let nn = dot(n, n);
    if nn < 1e-18 {
        return other;
    }
    let centre = add(s, scale(add(scale(cross(n, a), dot(b, b)), scale(cross(b, n), dot(a, a))), 0.5 / nn));
    let radius = norm(sub(s, centre));
    let Some(normal) = unit(n) else { return other };
    let Some(u) = unit(sub(s, centre)) else { return other };
    let w = cross(normal, u);
    let angle = |p: Vec3| {
        let d = sub(p, centre);
        dot(d, w).atan2(dot(d, u)).rem_euclid(2.0 * std::f64::consts::PI)
    };
    // The normal is s -> m -> t counter-clockwise, so the arc sweeps from 0 to the end's angle.
    let sweep = angle(t);
    if (radius * sweep - length).abs() > tol.max(length * 1e-4) {
        return other;
    }
    Shape::Arc { centre, radius, normal: Some(normal), span: Some((u, w, sweep)) }
}

/// How far `p` lies from the edge; `None` when the edge's shape is unknown and `p` lies within
/// [`ON_EDGE`] of its points' bounding box (it may pick that edge, which makes the pick ambiguous).
#[allow(clippy::many_single_char_names)]
fn distance(shape: &Shape, p: Vec3) -> Option<f64> {
    match shape {
        Shape::Line(s, t) => {
            let d = sub(*t, *s);
            let k = (dot(sub(p, *s), d) / dot(d, d)).clamp(0.0, 1.0);
            Some(norm(sub(p, add(*s, scale(d, k)))))
        }
        Shape::Arc { centre, radius, normal, span } => {
            let d = sub(p, *centre);
            let Some(normal) = normal else {
                // A whole circle whose plane the listing does not tell: the pick must lie at the
                // radius from the centre. Another edge through the same point (only a circle of
                // the same centre and radius could be one) makes the pick ambiguous.
                return Some((norm(d) - radius).abs());
            };
            let off = dot(d, *normal);
            let inplane = sub(d, scale(*normal, off));
            let radial = (norm(inplane) - radius).abs();
            if let Some((u, w, sweep)) = span {
                let a = dot(inplane, *w).atan2(dot(inplane, *u)).rem_euclid(2.0 * std::f64::consts::PI);
                if a > *sweep + ON_EDGE / radius {
                    return Some(f64::INFINITY);
                }
            }
            Some(radial.hypot(off))
        }
        Shape::Other(lo, hi) => {
            let near = (0..3).all(|i| p[i] >= lo[i] - ON_EDGE && p[i] <= hi[i] + ON_EDGE);
            if near { None } else { Some(f64::INFINITY) }
        }
    }
}

/// The name of the one listed edge `p` lies on, or `None` when it lies on none, on more than
/// one, or near an edge whose shape is unknown.
fn edge_at(edges: &[ListedEdge], p: Vec3) -> Option<String> {
    let mut found: Option<&ListedEdge> = None;
    for e in edges {
        match distance(&e.shape, p) {
            None => return None,
            Some(d) if d <= ON_EDGE => {
                if found.is_some() {
                    return None;
                }
                found = Some(e);
            }
            Some(_) => {}
        }
    }
    found?.name.clone()
}

/// Names the edges of the design's fillets and chamfers that pick theirs only by points, from the
/// `model.edges` replies of the staged core's bodies ([`unnamed_edge_core`]), in the run that core
/// stages for (`naming_run`): each feature gets one
/// name per point, in the points' order, when every point lies on exactly one listed edge and the
/// names are distinct; any other feature keeps its points alone. Returns how many features were
/// named.
pub fn name_picked_edges<S: AsRef<str>>(design: &mut Design, replies: &[S]) -> usize {
    let edges: Vec<ListedEdge> = replies.iter().flat_map(|r| listed_edges(r.as_ref())).collect();
    if edges.is_empty() {
        return 0;
    }
    let Some(run) = naming_run(design) else { return 0 };
    let mut count = 0;
    for feature in &mut design.features[run] {
        let names: Option<Vec<String>> =
            unnamed_points(&feature.kind).and_then(|points| points.iter().map(|p| edge_at(&edges, *p)).collect());
        let Some(names) = names else { continue };
        let mut distinct = names.clone();
        distinct.sort();
        distinct.dedup();
        if distinct.len() != names.len() {
            continue;
        }
        if let FeatureKind::Fillet { edge_names, .. } | FeatureKind::Chamfer { edge_names, .. } = &mut feature.kind {
            *edge_names = names;
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(name: &str, s: Vec3, m: Vec3, t: Vec3, length: f64) -> serde_json::Value {
        serde_json::json!({"name": name, "start": s, "mid": m, "end": t, "length": length, "index": 0})
    }

    fn reply(edges: &[serde_json::Value]) -> String {
        serde_json::json!({"body": "Body1", "edges": edges}).to_string()
    }

    #[test]
    fn shapes_are_read_from_three_points_and_the_length() {
        assert!(matches!(shape([0.0; 3], [5.0, 0.0, 0.0], [10.0, 0.0, 0.0], 10.0), Shape::Line(..)));
        let tau = 2.0 * std::f64::consts::PI;
        assert!(matches!(shape([4.0, 0.0, 0.0], [-4.0, 0.0, 0.0], [4.0, 0.0, 0.0], 4.0 * tau), Shape::Arc { normal: None, .. }));
        let h = std::f64::consts::FRAC_1_SQRT_2 * 4.0;
        let quarter = shape([4.0, 0.0, 1.0], [h, h, 1.0], [0.0, 4.0, 1.0], tau);
        let Shape::Arc { centre, radius, span: Some((_, _, sweep)), .. } = quarter else { panic!("{quarter:?}") };
        assert!(norm(sub(centre, [0.0, 0.0, 1.0])) < 1e-9 && (radius - 4.0).abs() < 1e-9 && (sweep - tau / 4.0).abs() < 1e-9);
        // An ellipse's quarter: the circle through its points is not as long.
        assert!(matches!(shape([4.0, 0.0, 0.0], [2.83, 1.41, 0.0], [0.0, 2.0, 0.0], 4.84), Shape::Other(..)));
    }

    #[test]
    fn each_point_takes_the_name_of_the_edge_it_lies_on() {
        let tau = 2.0 * std::f64::consts::PI;
        let edges = reply(&[
            edge("F2:side:l1|F2:top", [0.0, 40.0, 30.0], [3.0, 40.0, 30.0], [6.0, 40.0, 30.0], 6.0),
            edge("F2:side:l3|F4:side", [21.0, 12.0, 6.0], [29.0, 12.0, 6.0], [21.0, 12.0, 6.0], 8.0 * std::f64::consts::PI),
            edge("F2:side:l5|F4:side", [21.0, 12.0, 0.0], [29.0, 12.0, 0.0], [21.0, 12.0, 0.0], 4.0 * tau),
        ]);
        let mut b = crate::design::DesignBuilder::new("t");
        b.feature(
            "Extrude1",
            vec!["Body1".into()],
            FeatureKind::Fillet { edge_names: vec!["kept".into()], edges: vec![[0.0; 3]], radius: "1".into(), tangent_chain: None },
        );
        let mut design = b.build();
        let picks = vec![[3.0, 40.0, 30.0], [25.0, 16.0005, 6.0]];
        design.push_feature(
            "Blend1",
            vec![],
            FeatureKind::Fillet { edge_names: vec![], edges: picks, radius: "r".into(), tangent_chain: None },
        );
        design.push_feature(
            "Blend2",
            vec![],
            FeatureKind::Chamfer {
                edge_names: vec![],
                edges: vec![[25.0, 8.0, 3.0]],
                distance: "c".into(),
                distance2: None,
                tangent_chain: None,
            },
        );
        assert_eq!(name_picked_edges(&mut design, &[edges]), 1);
        let FeatureKind::Fillet { edge_names, .. } = &design.features[1].kind else { panic!() };
        assert_eq!(edge_names, &["F2:side:l1|F2:top", "F2:side:l3|F4:side"]);
        // A point between the two rims lies on neither: the chamfer keeps its point alone.
        let FeatureKind::Chamfer { edge_names, .. } = &design.features[2].kind else { panic!() };
        assert_eq!(edge_names, &Vec::<String>::new());
        let FeatureKind::Fillet { edge_names, .. } = &design.features[0].kind else { panic!() };
        assert_eq!(edge_names, &["kept"], "named features stay as they are");
    }

    #[test]
    fn an_ambiguous_or_unknown_pick_names_nothing() {
        let line = |name: &str, y: f64| edge(name, [0.0, y, 0.0], [5.0, y, 0.0], [10.0, y, 0.0], 10.0);
        let mut design = crate::design::DesignBuilder::new("t").build();
        design.push_feature(
            "Blend1",
            vec![],
            FeatureKind::Fillet { edge_names: vec![], edges: vec![[5.0, 0.002, 0.0]], radius: "r".into(), tangent_chain: None },
        );
        // Two edges within reach of the point.
        assert_eq!(name_picked_edges(&mut design, &[reply(&[line("a", 0.0), line("b", 0.005)])]), 0);
        // An edge of unknown shape around the point.
        let spline = edge("c", [0.0, -1.0, 0.0], [5.0, 3.0, 0.0], [10.0, -1.0, 0.0], 13.0);
        assert_eq!(name_picked_edges(&mut design, &[reply(&[line("a", 0.0), spline])]), 0);
        // An error reply lists nothing.
        assert_eq!(name_picked_edges(&mut design, &["{\"error\": \"no such body\"}"]), 0);
        assert_eq!(name_picked_edges(&mut design, &[reply(&[line("a", 0.0)])]), 1);
    }

    #[test]
    fn the_core_ends_before_the_first_unnamed_blend() {
        let mut b = crate::design::DesignBuilder::new("t");
        b.feature(
            "Extrude1",
            vec!["Body1".into()],
            FeatureKind::Fillet { edge_names: vec!["x".into()], edges: vec![[0.0; 3]], radius: "1".into(), tangent_chain: None },
        );
        let mut design = b.build();
        assert!(unnamed_edge_core(&design).is_none(), "nothing to name");
        design.push_feature(
            "Blend1",
            vec![],
            FeatureKind::Fillet { edge_names: vec![], edges: vec![[1.0; 3]], radius: "r".into(), tangent_chain: None },
        );
        design.push_feature(
            "BlendChamfer1",
            vec![],
            FeatureKind::Chamfer { edge_names: vec![], edges: vec![[2.0; 3]], distance: "c".into(), distance2: None, tangent_chain: None },
        );
        let (core, bodies) = unnamed_edge_core(&design).expect("core");
        assert_eq!(core.features.len(), 1);
        assert_eq!(bodies, ["Body1"]);
        // A move after the run (a combined part's pocket rims, roadmap 8.4) ends the run: the
        // blends before it are named, a later one in the moved frame is not.
        design.push_feature(
            "Move1",
            vec![],
            FeatureKind::Move { bodies: vec!["Body1".into()], translate: ["1".into(), "0".into(), "0".into()], turn: None },
        );
        design.push_feature(
            "Blend2",
            vec![],
            FeatureKind::Fillet { edge_names: vec![], edges: vec![[3.0; 3]], radius: "r".into(), tangent_chain: None },
        );
        assert_eq!(unnamed_edge_core(&design).expect("core").0.features.len(), 1);
        assert_eq!(naming_run(&design), Some(1..3));
        let line = |x: f64| edge(&format!("e{x}"), [x - 1.0, x, x], [x, x, x], [x + 1.0, x, x], 2.0);
        assert_eq!(name_picked_edges(&mut design, &[reply(&[line(1.0), line(2.0), line(3.0)])]), 2);
        let FeatureKind::Fillet { edge_names, .. } = &design.features[1].kind else { panic!("Blend1 is a fillet") };
        assert_eq!(edge_names, &["e1"]);
        let FeatureKind::Fillet { edge_names, .. } = &design.features[4].kind else { panic!("Blend2 is a fillet") };
        assert!(edge_names.is_empty(), "past the move: {edge_names:?}");
    }
}
#[cfg(test)]
mod host_replies {
    //! The `model.edges` replies SolidCraft 0.78.0 gives for the staged cores of two blended
    //! parts, recorded with `solidcraft-cli exec --in core.json model.edges '{"body": "Body1"}'`
    //! on the design [`super::unnamed_edge_core`] returns.

    use super::*;

    fn blended(mesh: &crate::mesh::Mesh) -> Design {
        let mut budget = crate::budget::Budget::unlimited();
        let found = crate::recognize::recognize_blended(mesh, usize::MAX, &mut budget, 1e-3).expect("blended");
        crate::import::recognised_design(&found, crate::i18n::Locale::En).0
    }

    fn names(design: &Design, feature: &str) -> Vec<String> {
        let f = design.features.iter().find(|f| f.name == feature).expect("feature");
        let (FeatureKind::Fillet { edge_names, .. } | FeatureKind::Chamfer { edge_names, .. }) = &f.kind else { panic!("{f:?}") };
        edge_names.clone()
    }

    #[test]
    fn a_rounded_box_names_all_twelve_rounds() {
        let mut design = blended(&crate::synth::rounded_box(20.0, 16.0, 6.0, 2.0, 8, [0.0; 3]));
        let (core, bodies) = unnamed_edge_core(&design).expect("core");
        assert_eq!((core.features.len() + 1, bodies), (design.features.len(), vec!["Body1".to_owned()]));
        assert_eq!(name_picked_edges(&mut design, &[include_str!("../tests/data/model-edges-rounded-box.json")]), 1);
        let mut got = names(&design, "Blend1");
        assert_eq!(got.len(), 12);
        assert!(got.iter().all(|n| n.starts_with("F2:side:l")), "{got:?}");
        got.sort();
        got.dedup();
        assert_eq!(got.len(), 12, "every round its own edge");
    }

    #[test]
    fn hole_rims_name_their_circles() {
        let path = format!("{}/../../plugin/revmesh/tests/ring-blends.stl", env!("CARGO_MANIFEST_DIR"));
        let mesh = crate::stl::parse(&std::fs::read(path).expect("fixture")).expect("STL");
        let mut design = blended(&mesh);
        assert_eq!(name_picked_edges(&mut design, &[include_str!("../tests/data/model-edges-ring-blends.json")]), 3);
        assert_eq!(names(&design, "Blend1"), ["F2:side:l2|F3:side", "F2:side:l6|F3:side"]);
        assert_eq!(names(&design, "Blend2"), ["F2:side:l3|F4:side"]);
        assert_eq!(names(&design, "BlendChamfer1"), ["F2:side:l3|F5:side"]);
    }
}
