//! Parts lying askew in the file (roadmap 6.1, 9.2): the frame a part's own faces are square to,
//! found from the mesh, so that every recogniser can read the part there as if it lay straight. The
//! design is written in that frame and turned back to where the part lies in one last `move`.

use super::Recognition;
use crate::design::{Design, FeatureKind, Param, fmt_number};
use crate::mesh::{Mesh, Vec3, cross, dot, length, snap_mm, sub};

/// Two directions within this angle (0.1°) are one: a flat face exported in single precision
/// scatters far less, a round's neighbouring facets lie further apart.
const SAME_COS: f64 = 0.999_998_476_9;

/// A facet this close to square to an axis (0.01°) counts as lying straight. Anything tilted
/// further fails the recognisers' positional tolerance on the world axes.
const SQUARE_COS: f64 = 0.999_999_984_77;

/// Directions kept, largest facets first. A part with more large flat directions than this has no
/// frame of its own worth trying.
const MAX_DIRECTIONS: usize = 256;

/// The part of the surface that must lie square to the part's own frame but not to the world's
/// axes: less than that is a detail, not a part lying askew.
const MIN_GAIN: f64 = 0.02;

/// How far apart corners of one level may lie, in units of the file's single precision at its
/// farthest coordinate: a corner's three rounded coordinates, and the frame found from them.
const LEVEL_ULPS: f64 = 4.0;

/// How far a corner may move when the turn's angle and axis are rounded to plain numbers (mm).
const ROUNDING: f64 = 1e-4;

/// How a part lies askew in the file: turned by `angle` degrees about `axis` (right-handed) at
/// `about`. Turned back it lies straight.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    axis: Vec3,
    angle: f64,
    about: Vec3,
}

/// The turn of a part, and whether next to nothing of it is square to the world's axes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Askew {
    pub turn: Turn,
    /// The world's axes hold less than half the surface the part's own frame holds, so its own
    /// frame is the better one to read it in.
    pub mostly: bool,
}

/// A direction of the surface: the sum of its facets' area vectors, and their areas.
struct Direction {
    seed: Vec3,
    sum: Vec3,
    area: f64,
}

impl Turn {
    /// The turn's axis, a unit vector.
    #[must_use]
    pub fn axis(&self) -> Vec3 {
        self.axis
    }

    /// The turn's angle in degrees, above 0.
    #[must_use]
    pub fn angle(&self) -> f64 {
        self.angle
    }

    /// The point the turn leaves in place.
    #[must_use]
    pub fn about(&self) -> Vec3 {
        self.about
    }

    /// `p` turned by `degrees` about the turn's axis (Rodrigues' formula).
    fn by(&self, p: Vec3, degrees: f64) -> Vec3 {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let arm = sub(p, self.about);
        let (across, along) = (cross(self.axis, arm), dot(self.axis, arm));
        std::array::from_fn(|i| arm[i] * cos + across[i] * sin + self.axis[i] * along * (1.0 - cos) + self.about[i])
    }

    /// A point of the straight part, where it is in the file.
    #[must_use]
    pub fn apply(&self, p: Vec3) -> Vec3 {
        self.by(p, self.angle)
    }

    /// A point of the file, where it is on the straight part.
    #[must_use]
    pub fn undo(&self, p: Vec3) -> Vec3 {
        self.by(p, -self.angle)
    }

    /// The file's mesh laid straight, its corners levelled: those of a face square to an axis share
    /// one coordinate again, to the last digit, as they do in a file whose part lies straight. The
    /// file's single precision scatters them by far less than any size.
    #[must_use]
    pub fn undo_mesh(&self, mesh: &Mesh) -> Mesh {
        let mut straight = Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| self.undo(p))).collect());
        let reach = mesh.triangles.iter().flatten().flatten().fold(0.0, |far: f64, v| far.max(v.abs()));
        // Far from the origin that precision is coarser than the part's own features may be.
        let scale = mesh.bounds().map_or(0.0, |b| b.size().into_iter().fold(0.0, f64::max));
        let width = (LEVEL_ULPS * reach * f64::from(f32::EPSILON)).min(crate::plate::tolerance(scale));
        for axis in 0..3 {
            level(&mut straight, axis, width);
        }
        straight
    }

    /// Appends the turn to a design of the straight part: the parameter `turn` is its angle, so
    /// setting it to 0 lays the part straight.
    pub(crate) fn push(&self, design: &mut Design) {
        let mut bodies: Vec<String> = Vec::new();
        for name in design.features.iter().flat_map(|f| &f.body_names) {
            if !bodies.contains(name) {
                bodies.push(name.clone());
            }
        }
        design.params.push(Param::angle("turn", self.angle));
        design.push_feature(
            "Turn1",
            vec![],
            FeatureKind::Move {
                bodies,
                translate: ["0".into(), "0".into(), "0".into()],
                turn: Some(crate::design::MoveTurn {
                    rotate_axis: self.axis,
                    angle: "turn".into(),
                    origin: self.about.map(|v| format!("{} mm", fmt_number(v))),
                }),
            },
        );
    }

    /// The turn with rows `rows` of the frame taking the file to the straight part, its numbers
    /// rounded where that moves no corner of a part of size `size` by more than [`ROUNDING`].
    fn from_rows(rows: [Vec3; 3], size: f64) -> Self {
        // The turn back is the frame's inverse: its columns are the rows.
        let trace = rows[0][0] + rows[1][1] + rows[2][2];
        let skew = [rows[1][2] - rows[2][1], rows[2][0] - rows[0][2], rows[0][1] - rows[1][0]];
        let double_sine = length(skew);
        let angle = double_sine.atan2(trace - 1.0).to_degrees();
        let mut axis = skew.map(|v| v / double_sine);
        let slack = ROUNDING / size.max(1.0);
        for i in 0..3 {
            if (0..3).all(|j| j == i || axis[j].abs() * angle.to_radians() <= slack) {
                axis = std::array::from_fn(|j| if j == i { axis[i].signum() } else { 0.0 });
            }
        }
        let rounded = (angle * 100.0).round() / 100.0;
        let angle = if (rounded - angle).abs().to_radians() <= slack { rounded } else { angle };
        Self { axis, angle, about: [0.0; 3] }
    }
}

/// Gives corners of `mesh` whose coordinates along `axis` lie within `width` of each other one
/// coordinate, the middle of theirs.
fn level(mesh: &mut Mesh, axis: usize, width: f64) {
    let mut values: Vec<f64> = mesh.triangles.iter().flatten().map(|p| p[axis]).collect();
    values.sort_by(f64::total_cmp);
    // The first value of each level and the level itself.
    let mut levels: Vec<(f64, f64)> = Vec::new();
    let mut start = 0;
    for i in 0..values.len() {
        if values.get(i + 1).is_none_or(|next| next - values[start] > width) {
            levels.push((values[start], f64::midpoint(values[start], values[i])));
            start = i + 1;
        }
    }
    for p in mesh.triangles.iter_mut().flatten() {
        let at = levels.partition_point(|(first, _)| *first <= p[axis]);
        p[axis] = levels[at - 1].1;
    }
}

/// The turn that lays `mesh` straight, when its own frame holds more of its surface than the
/// world's axes do: the direction most of its flat surface faces, and square to that the next. Of
/// the 24 ways to lay that frame on the axes it is the one that turns the part least.
pub(crate) fn askew(mesh: &Mesh) -> Option<Askew> {
    if !crate::ablation::on(crate::ablation::Mechanism::Askew) {
        return None;
    }
    let mut facets: Vec<(f64, Vec3)> = mesh
        .triangles
        .iter()
        .map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0])))
        .map(|n| (length(n), n))
        .filter(|(area, _)| *area > 0.0)
        .collect();
    // Largest first, ties by the normal: the same frame whatever order the facets came in.
    facets.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.iter().zip(&b.1).map(|(x, y)| x.total_cmp(y)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal))
    });
    let total: f64 = facets.iter().map(|f| f.0).sum();
    let mut directions: Vec<Direction> = Vec::new();
    for &(area, n) in &facets {
        let unit = n.map(|v| v / area);
        if let Some(d) = directions.iter_mut().find(|d| dot(d.seed, unit).abs() >= SAME_COS) {
            let sign = dot(d.seed, unit).signum();
            d.sum = std::array::from_fn(|i| d.sum[i] + sign * n[i]);
            d.area += area;
        } else if directions.len() < MAX_DIRECTIONS {
            directions.push(Direction { seed: unit, sum: n, area });
        }
    }
    let unit = |v: Vec3| v.map(|x| x / length(v));
    let first = directions.iter().max_by(|a, b| a.area.total_cmp(&b.area))?;
    let w = unit(first.sum);
    let across = directions.iter().filter(|d| dot(unit(d.sum), w).abs() <= (1.0 - SAME_COS * SAME_COS).sqrt());
    let v = if let Some(d) = across.max_by(|a, b| a.area.total_cmp(&b.area)) {
        d.sum
    } else {
        // Nothing stands square to it (a disc of few facets, a cone): any direction will do.
        let i = (0..3).min_by(|&a, &b| w[a].abs().total_cmp(&w[b].abs())).unwrap_or(0);
        std::array::from_fn(|j| f64::from(u8::from(i == j)))
    };
    let along = dot(v, w);
    let v = unit(std::array::from_fn(|i| v[i] - along * w[i]));
    let rows = nearest([w, v, cross(w, v)]);
    if (0..3).all(|i| rows[i][i] >= SQUARE_COS) {
        return None;
    }

    let square = |axes: &[Vec3; 3]| -> f64 {
        facets.iter().filter(|(area, n)| axes.iter().any(|a| dot(*a, *n).abs() >= SQUARE_COS * area)).map(|f| f.0).sum::<f64>() / total
    };
    let world = square(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let own = square(&rows);
    if own - world < MIN_GAIN {
        return None;
    }
    let bounds = mesh.bounds()?;
    let mut turn = Turn::from_rows(rows, length(bounds.size()));
    // About the straight part's lowest corner, so that it stays where it is with the turn at 0.
    let low = turn.undo_mesh(mesh).bounds()?.min;
    turn.about = turn.apply(low).map(snap_mm);
    Some(Askew { turn, mostly: world < 0.5 * own })
}

/// The right-handed frame along the three directions of `axes`, either way along each and in any
/// order, that lies nearest the world's.
fn nearest(axes: [Vec3; 3]) -> [Vec3; 3] {
    let mut best = (f64::NEG_INFINITY, axes);
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        for signs in 0..4_u8 {
            let sign = |bit: u8| if signs & bit == 0 { 1.0 } else { -1.0 };
            let x = axes[order[0]].map(|v| v * sign(1));
            let y = axes[order[1]].map(|v| v * sign(2));
            let rows = [x, y, cross(x, y)];
            let trace = rows[0][0] + rows[1][1] + rows[2][2];
            if trace > best.0 + 1e-9 {
                best = (trace, rows);
            }
        }
    }
    best.1
}

impl Recognition {
    /// The part as it lies in the file, `self` being what it is laid straight. `None` when it has
    /// not the volume of `mesh`, the file's own: the recognisers saw only the levelled one.
    pub(crate) fn turned(self, turn: Turn, mesh: &Mesh) -> Option<Self> {
        crate::check::volume_matches(self.volume(), mesh.volume()).then(|| Self::Turned { inner: Box::new(self), turn })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::DesignBuilder;

    fn plate() -> Mesh {
        crate::synth::plate(&crate::recognize::tests::slanted_plate_spec(), 32, [5.0, -3.0, 2.0])
    }

    fn turn(axis: Vec3, angle: f64) -> Turn {
        let l = length(axis);
        Turn { axis: axis.map(|v| v / l), angle, about: [0.0; 3] }
    }

    fn turned(mesh: &Mesh, turn: &Turn) -> Mesh {
        Mesh::new(mesh.triangles.iter().map(|t| t.map(|p| turn.apply(p))).collect())
    }

    #[test]
    fn a_straight_part_is_not_askew() {
        assert_eq!(askew(&plate()), None);
        assert_eq!(askew(&turned(&plate(), &turn([1.0, 0.0, 0.0], 90.0))), None);
    }

    #[test]
    fn the_turn_is_found_and_undone() {
        let given = turn([1.0, 2.0, 3.0], 40.0);
        let mesh = turned(&plate(), &given);
        let found = askew(&mesh).expect("askew");
        assert!(found.mostly);
        assert_eq!(found.turn.angle(), 40.0, "a plain angle is written plainly");
        assert!(length(sub(found.turn.axis(), given.axis())) < 1e-9);
        let size = found.turn.undo_mesh(&mesh).bounds().expect("bounds").size();
        assert!(length(sub(size, [60.0, 40.0, 6.0])) < 1e-9, "{size:?}");
        let p = [3.0, -5.0, 7.0];
        assert!(length(sub(found.turn.apply(found.turn.undo(p)), p)) < 1e-12);
        // The lowest corner stays where it is in the file.
        let low = found.turn.undo_mesh(&mesh).bounds().expect("bounds").min;
        assert!(length(sub(low, found.turn.about())) < 1e-3);
    }

    #[test]
    fn a_part_turned_on_the_bed_turns_about_z() {
        let found = askew(&turned(&plate(), &turn([0.0, 0.0, 1.0], 30.0))).expect("askew");
        assert!(!found.mostly, "its top and bottom lie square to Z");
        assert_eq!((found.turn.axis(), found.turn.angle()), ([0.0, 0.0, 1.0], 30.0));
    }

    /// The levels' width follows the file's precision, but never past what the recognisers tell
    /// apart: a part a kilometre from the origin keeps its 0.4 mm step.
    #[test]
    fn a_part_far_away_keeps_its_steps() {
        let mut far = plate();
        for p in far.triangles.iter_mut().flatten() {
            *p = [p[0] + 1e6, p[1], if p[2] > 5.0 && p[0] > 30.0 { p[2] + 0.4 } else { p[2] }];
        }
        let levels = |mesh: &Mesh| {
            let mut z: Vec<f64> = mesh.triangles.iter().flatten().map(|p| (p[2] * 1e3).round()).collect();
            z.sort_by(f64::total_cmp);
            z.dedup();
            z.len()
        };
        let straight = Turn { axis: [0.0, 0.0, 1.0], angle: 30.0, about: [1e6, 0.0, 0.0] }.undo_mesh(&far);
        assert_eq!(levels(&straight), levels(&far));
        assert!((straight.volume() / far.volume() - 1.0).abs() < 1e-4);
    }

    /// What the recognisers made of the straight part is held against the file's own mesh.
    #[test]
    fn a_part_of_another_volume_is_no_turned_part() {
        let given = turn([1.0, 2.0, 3.0], 40.0);
        let mesh = turned(&plate(), &given);
        let read = || crate::recognize::recognize(&plate());
        assert!(read().turned(given.clone(), &mesh).is_some());
        let mut thicker = mesh.clone();
        thicker.scale_in_place(1.02);
        assert!(read().turned(given, &thicker).is_none());
    }

    #[test]
    fn the_order_of_the_facets_does_not_matter() {
        let mut mesh = turned(&plate(), &turn([2.0, -1.0, 0.5], 61.7));
        let found = askew(&mesh).expect("askew");
        mesh.triangles.reverse();
        let again = askew(&mesh).expect("askew");
        assert!(length(sub(found.turn.axis(), again.turn.axis())) < 1e-9 && (found.turn.angle() - again.turn.angle()).abs() < 1e-7);
    }

    #[test]
    fn the_turn_is_the_designs_last_feature() {
        let mut design = DesignBuilder::new("").build();
        design.push_feature("Extrude1", vec!["Body1".into()], FeatureKind::MeshImport { file: String::new(), meshes: vec![] });
        turn([0.0, 0.0, 1.0], 30.0).push(&mut design);
        let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("json");
        let last = json["features"].as_array().expect("features").last().expect("a feature");
        assert_eq!((last["type"].as_str(), last["angle"].as_str()), (Some("move"), Some("turn")));
        assert_eq!(last["bodies"], serde_json::json!(["Body1"]));
        assert_eq!(last["rotate_axis"], serde_json::json!([0.0, 0.0, 1.0]));
    }
}
