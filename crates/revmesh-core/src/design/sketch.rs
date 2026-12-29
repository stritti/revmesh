use serde::Serialize;

use crate::mesh::{side_len, snap_dim};
use crate::recognize::{ArcSide, SplineSide};

/// A sketch: points, curves between them, and constraints on both.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sketch {
    /// Points; index 0 is the fixed origin.
    pub points: Vec<SketchPoint>,
    /// Curves, referring to points by index.
    pub curves: Vec<SketchCurve>,
    /// Constraints, referring to points and curves by index.
    pub constraints: Vec<Constraint>,
    /// Geometry linked from outside the sketch, such as its X axis.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    counters: Counters,
}

/// Geometry a sketch takes from elsewhere: `j<n>`, a projection of one of the sketch's own axes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    /// `j<n>`.
    pub id: String,
    kind: &'static str,
    source: LinkSource,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct LinkSource {
    #[serde(rename = "type")]
    kind: &'static str,
    name: &'static str,
}

/// A sketch point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SketchPoint {
    /// `origin`, or `p<n>`.
    pub id: String,
    /// Position in sketch coordinates.
    pub pos: [f64; 2],
    /// Whether the solver may move it.
    pub fixed: bool,
    /// The link (`j<n>`) that places it, for a point of linked geometry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The expressions that place a fixed point, which follow the parameters they name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exprs: Option<PointExprs>,
}

/// Where a point placed by parameters lies: an expression for each coordinate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PointExprs {
    /// X.
    pub x: String,
    /// Y.
    pub y: String,
}

impl Sketch {
    /// Pins point `p` to the fixed origin (point 0) with a `coincident` constraint, so an edit
    /// of the sketch's dimensions keeps it there.
    pub fn pin_to_origin(&mut self, p: usize) {
        self.counters.k += 1;
        self.constraints.push(Constraint::Coincident { id: format!("k{}", self.counters.k), p: 0, q: p });
    }

    /// Dimensions point `p`'s distance from the fixed origin along sketch X (`along_y` false) or
    /// Y, driven by the model parameter `param`: unsigned, `p` stays on the side it is drawn on.
    pub fn dimension_from_origin(&mut self, p: usize, along_y: bool, value: f64, param: impl Into<String>) {
        self.counters.k += 1;
        let (id, param) = (format!("k{}", self.counters.k), param.into());
        self.constraints.push(if along_y {
            Constraint::DistanceY { id, p: 0, q: p, value, param }
        } else {
            Constraint::DistanceX { id, p: 0, q: p, value, param }
        });
    }
}

impl SketchPoint {
    fn new(id: impl Into<String>, pos: [f64; 2], fixed: bool) -> Self {
        Self { id: id.into(), pos, fixed, link: None, exprs: None }
    }
}

/// A sketch curve.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SketchCurve {
    /// A line between two points.
    Line {
        /// `l<n>`.
        id: String,
        /// Start point index.
        a: usize,
        /// End point index.
        b: usize,
        /// Construction geometry makes no profile.
        construction: bool,
        /// The link (`j<n>`) it comes from, for linked geometry.
        #[serde(skip_serializing_if = "Option::is_none")]
        link: Option<String>,
    },
    /// An arc about centre `c`, counter-clockwise from point `a` to point `b`. A concave side's
    /// arc runs from the side's far corner back to its near one, so the counter-clockwise sweep
    /// from `a` to `b` is the notch itself.
    Arc {
        /// `a<n>`.
        id: String,
        /// Centre point index.
        c: usize,
        /// Start point index.
        a: usize,
        /// End point index.
        b: usize,
        /// Construction geometry makes no profile.
        construction: bool,
    },
    /// A full ellipse: centre point `c`, major-axis end point `m`, minor radius `r`.
    Ellipse {
        /// `e<n>`.
        id: String,
        /// Centre point index.
        c: usize,
        /// Major-axis end point index.
        m: usize,
        /// The minor radius.
        r: f64,
        /// Construction geometry makes no profile.
        construction: bool,
    },
    /// A fit spline through its points `pts` (indices into the sketch's points), from the first
    /// to the last: SolidCraft's `spline` curve with default (fit, cubic, natural) settings, the
    /// way its fit-spline tool draws it.
    Spline {
        /// `s<n>`.
        id: String,
        /// The fit point indices, from the side's near corner to its far one.
        pts: Vec<usize>,
    },
}

/// A sketch constraint.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Constraint {
    /// Line `l` is horizontal.
    Horizontal {
        /// `k<n>`.
        id: String,
        /// Curve index.
        l: usize,
    },
    /// Line `l` is vertical.
    Vertical {
        /// `k<n>`.
        id: String,
        /// Curve index.
        l: usize,
    },
    /// Points `p` and `q` coincide.
    Coincident {
        /// `k<n>`.
        id: String,
        /// Point index.
        p: usize,
        /// Point index.
        q: usize,
    },
    /// Line `l` has a length driven by the model parameter `param`.
    Length {
        /// `k<n>`.
        id: String,
        /// Curve index.
        l: usize,
        /// The length now.
        value: f64,
        /// The model parameter that drives it.
        param: String,
        /// Where the dimension text sits, relative to the line.
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<[f64; 2]>,
    },
    /// Curves `a` and `b` are tangent where they meet.
    Tangent {
        /// `k<n>`.
        id: String,
        /// Curve index.
        a: usize,
        /// Curve index.
        b: usize,
    },
    /// Curves `a` and `b` are equal (two arcs: one radius).
    Equal {
        /// `k<n>`.
        id: String,
        /// Curve index.
        a: usize,
        /// Curve index.
        b: usize,
    },
    /// Point `p` is the midpoint of line `l`.
    Midpoint {
        /// `k<n>`.
        id: String,
        /// Point index.
        p: usize,
        /// Curve index.
        l: usize,
    },
    /// Arc or circle `c` has a diameter driven by `param`.
    Diameter {
        /// `k<n>`.
        id: String,
        /// Curve index.
        c: usize,
        /// The diameter now.
        value: f64,
        /// The model parameter that drives it.
        param: String,
    },
    /// Ellipse `c` has its minor radius `value`, driven by `param`.
    Radius {
        /// `k<n>`.
        id: String,
        /// Curve index.
        c: usize,
        /// The minor radius now.
        value: f64,
        /// The model parameter that drives it.
        param: String,
    },
    /// Point `q` lies `value` along X from point `p`, driven by `param`.
    DistanceX {
        /// `k<n>`.
        id: String,
        /// Point index.
        p: usize,
        /// Point index.
        q: usize,
        /// The distance now.
        value: f64,
        /// The model parameter that drives it.
        param: String,
    },
    /// Point `q` lies `value` along Y from point `p`, driven by `param`.
    DistanceY {
        /// `k<n>`.
        id: String,
        /// Point index.
        p: usize,
        /// Point index.
        q: usize,
        /// The distance now.
        value: f64,
        /// The model parameter that drives it.
        param: String,
    },
    /// Line `b` is turned `value` (radians) from line `a`, driven by `param` (in degrees).
    Angle {
        /// `k<n>`.
        id: String,
        /// Curve index.
        a: usize,
        /// Curve index.
        b: usize,
        /// The angle now, in radians.
        value: f64,
        /// The model parameter that drives it.
        param: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Counters {
    #[serde(skip_serializing_if = "is_zero")]
    a: usize,
    #[serde(skip_serializing_if = "is_zero")]
    e: usize,
    #[serde(skip_serializing_if = "is_zero")]
    j: usize,
    k: usize,
    l: usize,
    p: usize,
    #[serde(skip_serializing_if = "is_zero")]
    s: usize,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes the field by reference
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A rectangle from the origin to `(width, height)` on the XY plane, its sides driven by the
/// model parameters `d1` (along X) and `d2` (along Y). Lines are `l1` (bottom), `l2` (right),
/// `l3` (top) and `l4` (left).
#[must_use]
pub fn rectangle_sketch(width: f64, height: f64) -> Sketch {
    let point = SketchPoint::new;
    let line = |n: usize, a: usize, b: usize| SketchCurve::Line { id: format!("l{n}"), a, b, construction: false, link: None };
    Sketch {
        points: vec![
            point("origin", [0.0, 0.0], true),
            point("p1", [0.0, 0.0], false),
            point("p2", [width, 0.0], false),
            point("p3", [width, height], false),
            point("p4", [0.0, height], false),
        ],
        curves: vec![line(1, 1, 2), line(2, 2, 3), line(3, 3, 4), line(4, 4, 1)],
        constraints: vec![
            Constraint::Horizontal { id: "k1".into(), l: 0 },
            Constraint::Horizontal { id: "k2".into(), l: 2 },
            Constraint::Vertical { id: "k3".into(), l: 1 },
            Constraint::Vertical { id: "k4".into(), l: 3 },
            Constraint::Coincident { id: "k5".into(), p: 0, q: 1 },
            Constraint::Length { id: "k6".into(), l: 0, value: width, param: "d1".into(), text: Some([0.0, -5.0]) },
            Constraint::Length { id: "k7".into(), l: 1, value: height, param: "d2".into(), text: Some([0.0, -5.0]) },
        ],
        links: vec![],
        counters: Counters { a: 0, e: 0, j: 0, k: 7, l: 4, p: 4, s: 0 },
    }
}

/// A closed polygon through `corners` (counter-clockwise) on the XY plane. Line `l<k>` runs from
/// corner `k - 1` to corner `k` (wrapping round), point `p<k>` is corner `k - 1`. Lines along X or
/// Y are constrained horizontal or vertical; the corners are otherwise free, as drawn.
#[must_use]
pub fn polygon_sketch(corners: &[[f64; 2]]) -> Sketch {
    polygon_sketch_sized(corners, &[], None)
}

/// Like [`polygon_sketch`], but with a `Length` constraint per side driven by the model parameter
/// `lens[i]`, where `Some`, so the outline re-dimensions in SolidCraft side by side like the
/// rectangle's do, and with an `Angle` constraint on one slanted side when `angle` is `Some`,
/// measured from the sketch's X axis (linked in as a construction line, as in [`slot_sketch`]),
/// so a slanted outline re-angles too. See [`dimensioned_sides`] and [`dimensioned_angle`] for
/// which sides may drive.
#[must_use]
pub fn polygon_sketch_dimensioned(corners: &[[f64; 2]], lens: &[Option<String>], angle: Option<&PolygonAngle>) -> Sketch {
    polygon_sketch_sized(corners, lens, angle)
}

/// What drives a polygon's angle: the side the `Angle` constraint sits on, the angle now (in
/// degrees, the side's own direction from the sketch's X axis, in [0, 360)) and the model
/// parameter driving it.
#[derive(Debug, Clone, PartialEq)]
pub struct PolygonAngle {
    /// The side's line index.
    pub side: usize,
    /// The angle now, in degrees.
    pub degrees: f64,
    /// The model parameter that drives it.
    pub param: String,
}

/// Which side of a closed polygon may get the driving `Angle` constraint: the longest side that
/// is neither horizontal nor vertical. Parallel slanted sides share their angle and a loop's
/// turns sum to 360°, so one angle per polygon is the independent one; the sides' lengths (see
/// [`dimensioned_sides_for_angle`]) fix the shape. `None` when every side is axis-aligned.
#[must_use]
pub fn dimensioned_angle(corners: &[[f64; 2]]) -> Option<usize> {
    let n = corners.len();
    (0..n)
        .filter(|&i| {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            (a[1] - b[1]).abs() >= 1e-9 && (a[0] - b[0]).abs() >= 1e-9
        })
        .max_by(|&a, &b| {
            let len = |i: usize| {
                let (p, q) = (corners[i], corners[(i + 1) % n]);
                (p[0] - q[0]).hypot(p[1] - q[1])
            };
            len(a).total_cmp(&len(b))
        })
}

/// Which sides of a closed polygon may get a driving `Length` constraint. Sides are grouped by
/// line direction; within a group of two or more parallel sides, loop closure makes one length
/// dependent on the others (for axis-aligned sides, a sum in their direction; for parallel
/// slanted sides, as in a parallelogram, an equality), and driving a dependent one too would
/// leave no solution when one parameter changes. So the longest side of every such group does
/// not drive.
#[allow(clippy::many_single_char_names)] // points a, b, directions d, u, as in the geometry
#[must_use]
pub fn dimensioned_sides(corners: &[[f64; 2]]) -> Vec<bool> {
    let n = corners.len();
    let side = |i: usize| (corners[i], corners[(i + 1) % n]);
    let len = |i: usize| {
        let (a, b) = side(i);
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let (a, b) = side(i);
        let d = [b[0] - a[0], b[1] - a[1]];
        let group = groups.iter_mut().find(|g| {
            let (c, e) = side(g[0]);
            let u = [e[0] - c[0], e[1] - c[1]];
            (d[0] * u[1] - d[1] * u[0]).abs() <= 1e-9 * len(i) * len(g[0])
        });
        match group {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    let mut dim = vec![true; n];
    for g in &groups {
        if let Some(&longest) = g.iter().filter(|_| g.len() >= 2).max_by(|&&a, &&b| len(a).total_cmp(&len(b))) {
            dim[longest] = false;
        }
    }
    dim
}

/// Whether side `i` of a closed polygon is axis-aligned, so the sketch holds it horizontal or
/// vertical (as `polygon_sketch_sized` does).
#[must_use]
pub fn axis_aligned(corners: &[[f64; 2]], i: usize) -> bool {
    let n = corners.len();
    let (a, b) = (corners[i], corners[(i + 1) % n]);
    (a[1] - b[1]).abs() < 1e-9 || (a[0] - b[0]).abs() < 1e-9
}

/// Which sides of a closed polygon may get a driving `Length` constraint when side `angle` (see
/// [`dimensioned_angle`]) drives the `Angle` too. As in [`dimensioned_sides`], but the angle
/// side does not drive a length (with the other sides fixed, the angle determines it), and so do
/// no further sides while the driving constraints exceed the polygon's shape degrees of freedom:
/// its `n` corners are free in the plane and two degrees of freedom are its position, so `2n - 2`
/// remain for the shape, and every axis-aligned side takes one for its horizontal or vertical
/// constraint, every driving length one, the angle one. When they exceed that — a right
/// triangle's two legs with their horizontal and vertical constraints already fix the
/// diagonal's direction, so driving the angle too would leave no solution when the angle
/// parameter changes — the longest axis-aligned driving side's length is released (derived
/// through loop closure instead), until they fit.
#[allow(clippy::many_single_char_names)] // points a, b, as in the geometry
#[must_use]
pub fn dimensioned_sides_for_angle(corners: &[[f64; 2]], angle: usize) -> Vec<bool> {
    let n = corners.len();
    let len = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    let mut dim = dimensioned_sides(corners);
    dim[angle] = false;
    let hv = (0..n).filter(|&i| axis_aligned(corners, i)).count();
    while hv + dim.iter().filter(|&&d| d).count() + 1 > 2 * n - 2 {
        let Some(release) = (0..n).filter(|&i| dim[i]).max_by(|&a, &b| match axis_aligned(corners, a).cmp(&axis_aligned(corners, b)) {
            std::cmp::Ordering::Equal => len(a).total_cmp(&len(b)),
            ord => ord,
        }) else {
            break;
        };
        dim[release] = false;
    }
    dim
}

fn polygon_sketch_sized(corners: &[[f64; 2]], lens: &[Option<String>], angle: Option<&PolygonAngle>) -> Sketch {
    let n = corners.len();
    let mut points = vec![SketchPoint::new("origin", [0.0, 0.0], true)];
    points.extend(corners.iter().enumerate().map(|(i, c)| SketchPoint::new(format!("p{}", i + 1), *c, false)));
    let mut curves: Vec<SketchCurve> = (0..n)
        .map(|i| SketchCurve::Line { id: format!("l{}", i + 1), a: i + 1, b: (i + 1) % n + 1, construction: false, link: None })
        .collect();
    let mut constraints = Vec::new();
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        if (a[1] - b[1]).abs() < 1e-9 {
            constraints.push(Constraint::Horizontal { id: format!("k{}", constraints.len() + 1), l: i });
        } else if (a[0] - b[0]).abs() < 1e-9 {
            constraints.push(Constraint::Vertical { id: format!("k{}", constraints.len() + 1), l: i });
        }
        if let Some(param) = lens.get(i).and_then(|l| l.as_ref()) {
            constraints.push(Constraint::Length {
                id: format!("k{}", constraints.len() + 1),
                l: i,
                value: side_len(a, b),
                param: param.clone(),
                text: None,
            });
        }
    }
    let mut links = Vec::new();
    let _axis_line = if let Some(a) = angle {
        let axis = || Some("j1".to_owned());
        points.push(SketchPoint { link: axis(), ..SketchPoint::new(format!("p{}", n + 1), [-100.0, 0.0], true) });
        points.push(SketchPoint { link: axis(), ..SketchPoint::new(format!("p{}", n + 2), [100.0, 0.0], true) });
        curves.push(SketchCurve::Line { id: format!("l{}", n + 1), a: n + 1, b: n + 2, construction: true, link: axis() });
        links.push(Link { id: "j1".into(), kind: "project", source: LinkSource { kind: "sketch_axis", name: "x" } });
        constraints.push(Constraint::Angle {
            id: format!("k{}", constraints.len() + 1),
            a: n,
            b: a.side,
            value: a.degrees.to_radians(),
            param: a.param.clone(),
        });
        Some(n)
    } else {
        None
    };
    // The counters count every allocated ID, the linked axis's `l<n+1>`, `p<n+1>`, `p<n+2>`
    // included, so a later edit allocates fresh IDs (as `slot_sketch`'s counters do).
    let counters = Counters { a: 0, e: 0, j: links.len(), k: constraints.len(), l: curves.len(), p: points.len() - 1, s: 0 };
    Sketch { points, curves, constraints, links, counters }
}

/// A sketch on the XY plane of closed polygons (each `corners` counter-clockwise or not), drawn as
/// [`polygon_sketch`] draws its outline: free corners, sides along X or Y held horizontal or
/// vertical.
#[must_use]
pub fn polygons_sketch(polygons: &[Vec<[f64; 2]>]) -> Sketch {
    polygons_sketch_sized(polygons, &[], &[])
}

/// Like [`polygons_sketch`], but with a `Length` constraint per side driven by the model parameter
/// `lens[polygon][side]`, where `Some`, and an `Angle` constraint per polygon where
/// `angles[polygon]` is `Some`, so every side re-dimensions in SolidCraft and slanted polygons
/// re-angle. The angle is measured from one shared X axis, linked in as a construction line, as
/// in [`slot_sketch`]. See [`dimensioned_sides`] and [`dimensioned_angle`] for which sides may
/// drive.
#[must_use]
pub fn polygons_sketch_dimensioned(polygons: &[Vec<[f64; 2]>], lens: &[Vec<Option<String>>], angles: &[Option<PolygonAngle>]) -> Sketch {
    polygons_sketch_sized(polygons, lens, angles)
}

fn polygons_sketch_sized(polygons: &[Vec<[f64; 2]>], lens: &[Vec<Option<String>>], angles: &[Option<PolygonAngle>]) -> Sketch {
    let mut sketch = Sketch {
        points: vec![SketchPoint::new("origin", [0.0, 0.0], true)],
        curves: vec![],
        constraints: vec![],
        links: vec![],
        counters: Counters { a: 0, e: 0, j: 0, k: 0, l: 0, p: 0, s: 0 },
    };
    // One construction line along the sketch's X axis, shared by every polygon's angle; its id
    // follows the polygons' lines and points, and the counters count it too, so a later edit
    // allocates fresh IDs (as `slot_sketch`'s counters do).
    let axis_line = if angles.iter().any(Option::is_some) {
        let total: usize = polygons.iter().map(Vec::len).sum();
        let axis = || Some("j1".to_owned());
        sketch.points.push(SketchPoint { link: axis(), ..SketchPoint::new(format!("p{}", total + 1), [-100.0, 0.0], true) });
        sketch.points.push(SketchPoint { link: axis(), ..SketchPoint::new(format!("p{}", total + 2), [100.0, 0.0], true) });
        sketch.curves.push(SketchCurve::Line { id: format!("l{}", total + 1), a: 1, b: 2, construction: true, link: axis() });
        sketch.links.push(Link { id: "j1".into(), kind: "project", source: LinkSource { kind: "sketch_axis", name: "x" } });
        Some(0)
    } else {
        None
    };
    add_polygons(&mut sketch, polygons, lens, angles, axis_line);
    if axis_line.is_some() {
        sketch.counters.p += 2;
        sketch.counters.l += 1;
    }
    sketch.counters.j = sketch.links.len();
    sketch
}

#[allow(clippy::too_many_arguments)] // one sketch's polygons, their lengths and angles, the axis
fn add_polygons(
    sketch: &mut Sketch,
    polygons: &[Vec<[f64; 2]>],
    lens: &[Vec<Option<String>>],
    angles: &[Option<PolygonAngle>],
    axis_line: Option<usize>,
) {
    for (pi, corners) in polygons.iter().enumerate() {
        let n = corners.len();
        let first = sketch.points.len();
        let base_point = sketch.counters.p;
        let base_line = sketch.counters.l;
        for (i, c) in corners.iter().enumerate() {
            sketch.points.push(SketchPoint::new(format!("p{}", base_point + i + 1), *c, false));
        }
        for i in 0..n {
            let line = sketch.curves.len();
            sketch.curves.push(SketchCurve::Line {
                id: format!("l{}", base_line + i + 1),
                a: first + i,
                b: first + (i + 1) % n,
                construction: false,
                link: None,
            });
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            if (a[1] - b[1]).abs() < 1e-9 {
                sketch.constraints.push(Constraint::Horizontal { id: format!("k{}", sketch.counters.k + 1), l: line });
                sketch.counters.k += 1;
            } else if (a[0] - b[0]).abs() < 1e-9 {
                sketch.constraints.push(Constraint::Vertical { id: format!("k{}", sketch.counters.k + 1), l: line });
                sketch.counters.k += 1;
            }
            if let Some(param) = lens.get(pi).and_then(|l| l.get(i)).and_then(|o| o.as_ref()) {
                sketch.constraints.push(Constraint::Length {
                    id: format!("k{}", sketch.counters.k + 1),
                    l: line,
                    value: side_len(a, b),
                    param: param.clone(),
                    text: None,
                });
                sketch.counters.k += 1;
            }
        }
        if let (Some(a), Some(axis)) = (angles.get(pi).and_then(|o| o.as_ref()), axis_line) {
            sketch.constraints.push(Constraint::Angle {
                id: format!("k{}", sketch.counters.k + 1),
                a: axis,
                b: axis + 1 + base_line + a.side,
                value: a.degrees.to_radians(),
                param: a.param.clone(),
            });
            sketch.counters.k += 1;
        }
        sketch.counters.p += n;
        sketch.counters.l += n;
    }
}

/// How far along a side, in mm, an arc's centre may lie from the perpendicular at their shared
/// corner for the two to count as tangent: what rounding corners and centre to micrometres leaves.
const TANGENT_OFFSET: f64 = 2e-3;

/// Whether the straight side from `line_from` through `corner` is tangent to the arc of radius
/// `r` about `centre` at `corner`. The corner lies on the arc, so the side is tangent to it
/// exactly when the centre lies on the perpendicular to the side there. SolidCraft's solver moves
/// the walls until a `Tangent` constraint holds, so a side that is only nearly tangent must not get
/// one. The centre's distance to the side's line does not tell: with a radius of 5 mm it changes by
/// 4 µm when the centre is 0.2 mm off the perpendicular.
#[must_use]
pub fn line_arc_tangent(line_from: [f64; 2], corner: [f64; 2], centre: [f64; 2], r: f64) -> bool {
    let (dx, dy) = (corner[0] - line_from[0], corner[1] - line_from[1]);
    let along = ((centre[0] - corner[0]) * dx + (centre[1] - corner[1]) * dy).abs() / dx.hypot(dy);
    along <= TANGENT_OFFSET && ((centre[0] - corner[0]).hypot(centre[1] - corner[1]) - r).abs() <= 1e-3 * r.max(1.0)
}

/// A closed polygon through `corners` (counter-clockwise) where side `i` is the arc `arcs[i]`
/// when `Some`, the spline `splines[i]` when that is `Some`, else a straight line — like
/// [`polygon_sketch_dimensioned`], with a `Length`
/// constraint on each driving line side (`lens[i]`) and a `Diameter` constraint on each driving
/// arc side (`arc_params[i]`, the model parameter behind the side's `arc_<i>_d` user parameter).
/// An arc side's centre is a free sketch point: the solver places it equidistant from the side's
/// two corners at the driving diameter, so the centre follows the corners when a parameter
/// changes — like a slot's arc centres, which are free points too — and the sketch stays
/// solvable. A straight side whose shared corner with an arc side turns gently is held tangent
/// to the arc (as a slot's sides are), which keeps a driving diameter change solvable to first
/// order even for a semicircular side. Arc side pairs in `arc_equals` share one radius (`Equal`,
/// as a slot's ends do) and only the first of a pair drives — unless they share their centre
/// point and their two endpoints (a full circle's two semicircles), when the shared centre ties
/// their radii and no `Equal` is emitted. A concave arc side (`cw`) sweeps clockwise from corner
/// `i` to corner `i + 1`; the sketch's arcs run counter-clockwise, so its curve is emitted with
/// the two endpoints swapped and the counter-clockwise sweep between them is the notch.
/// `arcs`, `arc_params`, `splines` and `spline_params` are parallel to `corners`. A spline
/// side's curve is one `spline` through the side's fit points: the two corners, which the sketch
/// already has as points, and the interior fit points, each a fixed sketch point placed by its
/// two parameters (`spline_params[i][k]`, `(x, y)` user-parameter names — the outline's
/// `spline_<i>_<k>_x`/`_y`, a cut-out's `cutout_<n>_spline_<i>_<k>_x`/`_y`), so the curve
/// re-dimensions in SolidCraft like the sides do.
#[must_use]
#[allow(clippy::too_many_lines)]
#[allow(clippy::many_single_char_names)] // corner counts n, points p, fit point index k, as in the geometry
pub fn polygon_sketch_arcs(
    corners: &[[f64; 2]],
    arcs: &[Option<ArcSide>],
    splines: &[Option<SplineSide>],
    lens: &[Option<String>],
    arc_params: &[Option<String>],
    spline_params: &[Option<Vec<(String, String)>>],
    arc_equals: &[(usize, usize)],
) -> Sketch {
    let n = corners.len();
    let mut points = vec![SketchPoint::new("origin", [0.0, 0.0], true)];
    points.extend(corners.iter().enumerate().map(|(i, c)| SketchPoint::new(format!("p{}", i + 1), *c, false)));
    let mut centre_of = vec![None; n];
    for (i, arc) in arcs.iter().enumerate() {
        if let Some(arc) = arc {
            // An arc side whose centre an earlier arc side already has (a full circle's two
            // semicircles) refers to that centre point instead of adding a coincident one.
            let shared = (0..i).find(|&j| {
                arcs[j].is_some_and(|prev| {
                    (prev.centre[0] - arc.centre[0]).hypot(prev.centre[1] - arc.centre[1]) <= 1e-9 * prev.r.max(arc.r).max(1.0)
                })
            });
            let idx = if let Some(idx) = shared.and_then(|j| centre_of[j]) {
                idx
            } else {
                let idx = points.len();
                points.push(SketchPoint::new(format!("p{idx}"), arc.centre, false));
                idx
            };
            centre_of[i] = Some(idx);
        }
    }
    let mut curves: Vec<SketchCurve> = Vec::new();
    let mut constraints = Vec::new();
    let mut n_lines = 0;
    let mut n_arcs = 0;
    let mut n_splines = 0;
    let mut side_curve = vec![0_usize; n];
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        if let Some(spline) = splines.get(i).and_then(Clone::clone) {
            // A spline side: one `spline` curve through its fit points. The endpoints are the
            // side's corners (points i+1 and (i+1)%n+1); each interior fit point becomes a fixed
            // sketch point placed by its x/y parameter expressions, so the curve is driven.
            n_splines += 1;
            let curve = curves.len();
            side_curve[i] = curve;
            let mut pts = vec![i + 1];
            let params = spline_params.get(i).and_then(|p| p.as_ref());
            for (k, p) in spline.pts[1..spline.pts.len().saturating_sub(1)].iter().enumerate() {
                let idx = points.len();
                let point = match params.and_then(|ps| ps.get(k)) {
                    Some((x, y)) => SketchPoint {
                        id: format!("p{idx}"),
                        pos: *p,
                        fixed: true,
                        link: None,
                        exprs: Some(PointExprs { x: x.clone(), y: y.clone() }),
                    },
                    None => SketchPoint::new(format!("p{idx}"), *p, false),
                };
                points.push(point);
                pts.push(idx);
            }
            pts.push((i + 1) % n + 1);
            curves.push(SketchCurve::Spline { id: format!("s{n_splines}"), pts });
        } else if let (Some(arc), Some(ci)) = (arcs.get(i).copied().flatten(), centre_of[i]) {
            n_arcs += 1;
            let curve = curves.len();
            side_curve[i] = curve;
            // The sketch's arcs run counter-clockwise from `a` to `b`; a concave side sweeps
            // clockwise from corner i to corner i+1, so its curve runs from the far corner back
            // to the near one, and the counter-clockwise sweep between them is the notch.
            let (pa, pb) = if arc.cw { ((i + 1) % n + 1, i + 1) } else { (i + 1, (i + 1) % n + 1) };
            curves.push(SketchCurve::Arc { id: format!("a{n_arcs}"), c: ci, a: pa, b: pb, construction: false });
            if let Some(param) = arc_params.get(i).and_then(Clone::clone) {
                constraints.push(Constraint::Diameter {
                    id: format!("k{}", constraints.len() + 1),
                    c: curve,
                    value: snap_dim(2.0 * arc.r),
                    param,
                });
            }
        } else {
            n_lines += 1;
            let line = curves.len();
            side_curve[i] = line;
            curves.push(SketchCurve::Line { id: format!("l{n_lines}"), a: i + 1, b: (i + 1) % n + 1, construction: false, link: None });
            if (a[1] - b[1]).abs() < 1e-9 {
                constraints.push(Constraint::Horizontal { id: format!("k{}", constraints.len() + 1), l: line });
            } else if (a[0] - b[0]).abs() < 1e-9 {
                constraints.push(Constraint::Vertical { id: format!("k{}", constraints.len() + 1), l: line });
            }
            if let Some(param) = lens.get(i).and_then(|l| l.as_ref()) {
                constraints.push(Constraint::Length {
                    id: format!("k{}", constraints.len() + 1),
                    l: line,
                    value: side_len(a, b),
                    param: param.clone(),
                    text: None,
                });
            }
        }
    }
    // A straight side actually tangent to an arc side at their shared corner (within the
    // snapped geometry's tolerance) is held with a `Tangent` constraint, like a slot's sides.
    // Without it, growing a semicircular side's diameter would need its centre to slide off the
    // chord — second order, which no solver does from the snapped position.
    // A side is a straight line only when it is neither an arc nor a spline: a spline side's
    // endpoint chord is not its tangent, so a spline neighbouring an arc never gets a `Tangent`
    // from this chord test (tangency to a spline would have to come from the spline itself).
    let is_line = |k: usize| arcs.get(k).is_none_or(Option::is_none) && splines.get(k).is_none_or(Option::is_none);
    for i in 0..n {
        let Some(arc) = arcs.get(i).copied().flatten() else { continue };
        let prev = (i + n - 1) % n;
        if is_line(prev) && line_arc_tangent(corners[prev], corners[i], arc.centre, arc.r) {
            constraints.push(Constraint::Tangent { id: format!("k{}", constraints.len() + 1), a: side_curve[prev], b: side_curve[i] });
        }
        let next = (i + 1) % n;
        if is_line(next) && line_arc_tangent(corners[(i + 2) % n], corners[next], arc.centre, arc.r) {
            constraints.push(Constraint::Tangent { id: format!("k{}", constraints.len() + 1), a: side_curve[i], b: side_curve[next] });
        }
    }
    for &(p, q) in arc_equals {
        // Arc sides sharing their centre point and their two endpoints (a full circle's two
        // semicircles) are tied through the shared centre already; an `Equal` between them
        // would be redundant. Concentric arcs with their own endpoints keep their `Equal`.
        let near = |u: [f64; 2], w: [f64; 2]| (u[0] - w[0]).hypot(u[1] - w[1]) <= 1e-9;
        let (p_from, p_to) = (corners[p], corners[(p + 1) % n]);
        let (q_from, q_to) = (corners[q], corners[(q + 1) % n]);
        let same_ends = (near(p_from, q_from) && near(p_to, q_to)) || (near(p_from, q_to) && near(p_to, q_from));
        if centre_of[p] != centre_of[q] || !same_ends {
            constraints.push(Constraint::Equal { id: format!("k{}", constraints.len() + 1), a: side_curve[p], b: side_curve[q] });
        }
    }
    let counters = Counters { a: n_arcs, e: 0, j: 0, k: constraints.len(), l: n_lines, p: points.len() - 1, s: n_splines };
    Sketch { points, curves, constraints, links: vec![], counters }
}

/// One sketch of several loops, each drawn as [`polygon_sketch_arcs`] draws it (the outline first,
/// then the openings inside it): their points, curves and constraints follow one another, the
/// curves numbered per kind across the loops (`l1`.., `a1`..), so a loop's lines and arcs keep
/// their ids in the order they are drawn. Returns the sketch and each loop's curve ids in order,
/// which name the outline's loop as the profile.
#[must_use]
pub fn loops_sketch(loops: Vec<Sketch>) -> (Sketch, Vec<Vec<String>>) {
    let mut out = Sketch {
        points: vec![SketchPoint::new("origin", [0.0, 0.0], true)],
        curves: vec![],
        constraints: vec![],
        links: vec![],
        counters: Counters { a: 0, e: 0, j: 0, k: 0, l: 0, p: 0, s: 0 },
    };
    let mut ids = Vec::with_capacity(loops.len());
    for sketch in loops {
        // The loop's points after the origin (index 0, shared) move up by the points so far, its
        // curves by the curves so far.
        let p0 = out.points.len() - 1;
        let c0 = out.curves.len();
        let pt = |i: usize| if i == 0 { 0 } else { i + p0 };
        for point in sketch.points.into_iter().skip(1) {
            let n = out.points.len();
            out.points.push(SketchPoint { id: format!("p{n}"), ..point });
        }
        let mut loop_ids = Vec::new();
        for curve in sketch.curves {
            let curve = match curve {
                SketchCurve::Line { a, b, construction, link, .. } => {
                    out.counters.l += 1;
                    SketchCurve::Line { id: format!("l{}", out.counters.l), a: pt(a), b: pt(b), construction, link }
                }
                SketchCurve::Arc { c, a, b, construction, .. } => {
                    out.counters.a += 1;
                    SketchCurve::Arc { id: format!("a{}", out.counters.a), c: pt(c), a: pt(a), b: pt(b), construction }
                }
                SketchCurve::Spline { pts, .. } => {
                    out.counters.s += 1;
                    SketchCurve::Spline { id: format!("s{}", out.counters.s), pts: pts.into_iter().map(pt).collect() }
                }
                SketchCurve::Ellipse { c, m, r, construction, .. } => {
                    out.counters.e += 1;
                    SketchCurve::Ellipse { id: format!("e{}", out.counters.e), c: pt(c), m: pt(m), r, construction }
                }
            };
            loop_ids.push(match &curve {
                SketchCurve::Line { id, .. }
                | SketchCurve::Arc { id, .. }
                | SketchCurve::Ellipse { id, .. }
                | SketchCurve::Spline { id, .. } => id.clone(),
            });
            out.curves.push(curve);
        }
        ids.push(loop_ids);
        for constraint in sketch.constraints {
            let id = format!("k{}", out.constraints.len() + 1);
            let c = |i: usize| i + c0;
            out.constraints.push(match constraint {
                Constraint::Horizontal { l, .. } => Constraint::Horizontal { id, l: c(l) },
                Constraint::Vertical { l, .. } => Constraint::Vertical { id, l: c(l) },
                Constraint::Coincident { p, q, .. } => Constraint::Coincident { id, p: pt(p), q: pt(q) },
                Constraint::Length { l, value, param, text, .. } => Constraint::Length { id, l: c(l), value, param, text },
                Constraint::Tangent { a, b, .. } => Constraint::Tangent { id, a: c(a), b: c(b) },
                Constraint::Equal { a, b, .. } => Constraint::Equal { id, a: c(a), b: c(b) },
                Constraint::Midpoint { p, l, .. } => Constraint::Midpoint { id, p: pt(p), l: c(l) },
                Constraint::Diameter { c: k, value, param, .. } => Constraint::Diameter { id, c: c(k), value, param },
                Constraint::Radius { c: k, value, param, .. } => Constraint::Radius { id, c: c(k), value, param },
                Constraint::DistanceX { p, q, value, param, .. } => Constraint::DistanceX { id, p: pt(p), q: pt(q), value, param },
                Constraint::DistanceY { p, q, value, param, .. } => Constraint::DistanceY { id, p: pt(p), q: pt(q), value, param },
                Constraint::Angle { a, b, value, param, .. } => Constraint::Angle { id, a: c(a), b: c(b), value, param },
            });
        }
    }
    out.counters.p = out.points.len() - 1;
    out.counters.k = out.constraints.len();
    (out, ids)
}

/// What drives a slot's sketch: model parameters for the distance between the end centres,
/// the width and the long axis's angle from X, and expressions for where the middle lies.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotDimensions {
    /// Between the end centres.
    pub len: String,
    /// The width (the ends' diameter).
    pub w: String,
    /// The middle's X, an expression (a point placed by it, not a dimension).
    pub x: String,
    /// The middle's Y, as `x`.
    pub y: String,
    /// The long axis from X (in degrees); `None` holds a slot along X or Y horizontal or
    /// vertical instead.
    pub angle: Option<String>,
}

/// A straight slot on the XY plane, as SolidCraft's centre-point slot tool draws it: lines `l1`
/// and `l2` tangent to arcs `a1` (about the end at `+len / 2` along `angle`, in degrees) and
/// `a2`, and the construction line `l3` between the arc centres. Its midpoint `p5` coincides
/// with `p6`, a point placed by the expressions `dims.x` and `dims.y` (SolidCraft's X and Y
/// distances are unsigned, so a dimension could not follow a position across the origin). With
/// an angle, it is measured from the sketch's X axis, linked in as `l4`; without, the slot is
/// held horizontal or vertical.
#[must_use]
pub fn slot_sketch(centre: [f64; 2], len: f64, w: f64, angle: f64, dims: &SlotDimensions) -> Sketch {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (u, v, r) = ([cos, sin], [-sin, cos], w / 2.0);
    let at = |s: f64, t: f64| [centre[0] + s * u[0] + t * v[0], centre[1] + s * u[1] + t * v[1]];
    let half = len / 2.0;
    let mut points = vec![
        SketchPoint::new("origin", [0.0, 0.0], true),
        SketchPoint::new("p1", at(-half, -r), false),
        SketchPoint::new("p2", at(half, -r), false),
        SketchPoint::new("p3", at(half, r), false),
        SketchPoint::new("p4", at(-half, r), false),
        SketchPoint::new("a1.center", at(half, 0.0), false),
        SketchPoint::new("a2.center", at(-half, 0.0), false),
        SketchPoint::new("p5", centre, false),
        SketchPoint { exprs: Some(PointExprs { x: dims.x.clone(), y: dims.y.clone() }), ..SketchPoint::new("p6", centre, true) },
    ];
    let line = |n: usize, a: usize, b: usize, construction: bool| SketchCurve::Line { id: format!("l{n}"), a, b, construction, link: None };
    let mut curves = vec![
        line(1, 1, 2, false),
        SketchCurve::Arc { id: "a1".into(), c: 5, a: 2, b: 3, construction: false },
        line(2, 3, 4, false),
        SketchCurve::Arc { id: "a2".into(), c: 6, a: 4, b: 1, construction: false },
        line(3, 6, 5, true),
    ];
    let mut constraints: Vec<Constraint> = Vec::new();
    let mut add = |make: &dyn Fn(String) -> Constraint| {
        let id = format!("k{}", constraints.len() + 1);
        constraints.push(make(id));
    };
    add(&|id| Constraint::Tangent { id, a: 0, b: 1 });
    add(&|id| Constraint::Tangent { id, a: 2, b: 1 });
    add(&|id| Constraint::Tangent { id, a: 0, b: 3 });
    add(&|id| Constraint::Tangent { id, a: 2, b: 3 });
    add(&|id| Constraint::Equal { id, a: 3, b: 1 });
    add(&|id| Constraint::Midpoint { id, p: 7, l: 4 });
    add(&|id| Constraint::Length { id, l: 0, value: len, param: dims.len.clone(), text: None });
    add(&|id| Constraint::Diameter { id, c: 1, value: w, param: dims.w.clone() });
    add(&|id| Constraint::Coincident { id, p: 7, q: 8 });
    let mut links = vec![];
    match &dims.angle {
        None if sin.abs() < 0.5 => add(&|id| Constraint::Horizontal { id, l: 4 }),
        None => add(&|id| Constraint::Vertical { id, l: 4 }),
        Some(param) => {
            let axis = || Some("j1".to_owned());
            points.push(SketchPoint { link: axis(), ..SketchPoint::new("p7", [-100.0, 0.0], true) });
            points.push(SketchPoint { link: axis(), ..SketchPoint::new("p8", [100.0, 0.0], true) });
            curves.push(SketchCurve::Line { id: "l4".into(), a: 9, b: 10, construction: true, link: axis() });
            links.push(Link { id: "j1".into(), kind: "project", source: LinkSource { kind: "sketch_axis", name: "x" } });
            add(&|id| Constraint::Angle { id, a: 5, b: 4, value: angle.to_radians(), param: param.clone() });
        }
    }
    let counters = Counters { a: 2, e: 0, j: links.len(), k: constraints.len(), l: curves.len() - 2, p: points.len() - 3, s: 0 };
    Sketch { points, curves, constraints, links, counters }
}

/// What drives an ellipse's sketch: the model parameters for the semi-major axis `a` (the
/// centreline's `Length`), the semi-minor axis `b` (the ellipse's `Radius`) and the major axis's
/// angle from the sketch's X axis (in degrees, the `Angle` constraint's `param`).
#[derive(Debug, Clone, PartialEq)]
pub struct EllipseDimensions {
    /// The semi-major axis.
    pub a: String,
    /// The semi-minor axis.
    pub b: String,
    /// The major axis's angle from X, in degrees.
    pub angle: String,
}

/// An ellipse on the XY plane, as SolidCraft's ellipse tool draws it: the ellipse curve `e1`
/// about its centre `p1` through the major-axis end `p2` with minor radius `b`, the construction
/// line `l1` from the centre to the major-axis end, and the sketch's X axis linked in as the
/// construction line `l2`. The semi-major axis `a` drives `l1`'s `Length`, the semi-minor `b` the
/// ellipse's `Radius`, and the major axis's angle from X (`angle`, radians) the `Angle` from `l2`
/// to `l1`, so the ellipse re-dimensions in SolidCraft side by side like the rectangle's sides.
#[must_use]
pub fn ellipse_sketch(centre: [f64; 2], a: f64, b: f64, angle: f64, dims: &EllipseDimensions) -> Sketch {
    let (sin, cos) = angle.sin_cos();
    let end = [centre[0] + a * cos, centre[1] + a * sin];
    let axis = || Some("j1".to_owned());
    let points = vec![
        SketchPoint::new("origin", [0.0, 0.0], true),
        SketchPoint::new("p1", centre, false),
        SketchPoint::new("p2", end, false),
        SketchPoint { link: axis(), ..SketchPoint::new("p3", [-100.0, 0.0], true) },
        SketchPoint { link: axis(), ..SketchPoint::new("p4", [100.0, 0.0], true) },
    ];
    let curves = vec![
        SketchCurve::Ellipse { id: "e1".into(), c: 1, m: 2, r: b, construction: false },
        SketchCurve::Line { id: "l1".into(), a: 1, b: 2, construction: true, link: None },
        SketchCurve::Line { id: "l2".into(), a: 3, b: 4, construction: true, link: axis() },
    ];
    let constraints = vec![
        Constraint::Length { id: "k1".into(), l: 1, value: snap_dim(a), param: dims.a.clone(), text: None },
        Constraint::Radius { id: "k2".into(), c: 0, value: snap_dim(b), param: dims.b.clone() },
        Constraint::Angle { id: "k3".into(), a: 2, b: 1, value: angle, param: dims.angle.clone() },
    ];
    let links = vec![Link { id: "j1".into(), kind: "project", source: LinkSource { kind: "sketch_axis", name: "x" } }];
    let counters = Counters { a: 0, e: 1, j: 1, k: 3, l: 2, p: 4, s: 0 };
    Sketch { points, curves, constraints, links, counters }
}
