//! Which driving dimensions of a sketched loop contradict each other, and which of them to let go.
//!
//! A loop of straight and arc sides closes only if its sides, one after the other, lead back to where
//! they began, and arcs about one centre point close a second loop through it. The dimensions may
//! drive whatever the sides' lengths, radii and directions leave open once the loops close. When they
//! drive more than that, they agree only as far as the file's rounded coordinates do, and no edit has a
//! solution: SolidCraft then reports conflicting constraints and leaves the sketch as it was.

use super::ArcSide;
use super::spec::SplineSide;
use crate::design::{axis_aligned, line_arc_tangent};

/// The loops close with this little freedom at least: one millimetre on a dimension may move the sides
/// that follow it by 1 / `MIN_FREEDOM` mm. With less, as for a side running from one circle straight out
/// to a concentric one, rounding alone decides whether the dimensions have a solution.
const MIN_FREEDOM: f64 = 0.05;

/// The side lengths and radii that close the loops, one entry per coordinate of each loop.
type Column = Vec<f64>;

/// Groups of things tied to each other; each thing is in one of its own at first.
struct Ties(Vec<usize>);

impl Ties {
    fn join(&mut self, i: usize, j: usize) {
        let (to, from) = (self.0[i], self.0[j]);
        self.0.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
    }
}

/// Takes driving dimensions out of `dim` until the rest have a solution whichever of them is changed.
/// `dim` and `equals` are as the sketch writes them: a straight side's length, an arc side's diameter,
/// arc sides of one radius. A slanted side's length goes first, then the longest one along X or Y, and a
/// diameter only when no length helps.
pub(super) fn release_conflicts(
    corners: &[[f64; 2]],
    arcs: &[Option<ArcSide>],
    splines: &[Option<SplineSide>],
    equals: &[(usize, usize)],
    dim: &mut [bool],
) {
    let n = corners.len();
    let loops = Loops::new(corners, arcs, splines, equals);
    let mut basis: Vec<Column> = Vec::new();
    let mut free = loops.directions();
    free.extend((0..n).filter(|&i| !loops.driven(i, dim)).filter_map(|i| loops.size(i)));
    loop {
        // What is free, strongest first, spans the ways the loops can give.
        while let Some((left, column)) = free
            .iter()
            .map(|c| rest(c, &basis))
            .map(|c| (norm(&c), c))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(l, _)| *l >= MIN_FREEDOM)
        {
            basis.push(column.into_iter().map(|v| v / left).collect());
        }
        if basis.len() == loops.rows {
            return;
        }
        let gain = |i: usize| loops.size(i).map_or(0.0, |c| norm(&rest(&c, &basis)));
        let driving: Vec<(usize, f64)> = (0..n).filter(|&i| dim[i]).map(|i| (i, gain(i))).filter(|(_, g)| *g >= MIN_FREEDOM).collect();
        // A side that hardly helps would have to change a lot for a small edit.
        let best = |arc: bool| driving.iter().filter(|(i, _)| loops.arc(*i).is_some() == arc).map(|(_, g)| *g).fold(0.0, f64::max);
        let arc = best(false) == 0.0;
        let enough = 0.5 * best(arc);
        let Some(&(release, _)) =
            driving.iter().filter(|(i, g)| loops.arc(*i).is_some() == arc && *g >= enough).max_by(|(i, _), (j, _)| {
                let slanted = |k: usize| !axis_aligned(corners, k);
                slanted(*i).cmp(&slanted(*j)).then(loops.length(*i).total_cmp(&loops.length(*j)))
            })
        else {
            return; // the sides' directions alone hold the loops: nothing to let go
        };
        dim[release] = false;
        free.extend(loops.size(release));
    }
}

/// The loops a sketched loop closes: around its sides, and through each centre that arcs share.
struct Loops<'a> {
    corners: &'a [[f64; 2]],
    arcs: &'a [Option<ArcSide>],
    splines: &'a [Option<SplineSide>],
    /// Arc sides `(j, i)` about one centre point, `j` the first of them.
    shared: Vec<(usize, usize)>,
    /// Two coordinates per loop.
    rows: usize,
    /// The sides whose radii are tied.
    radii: Ties,
}

impl<'a> Loops<'a> {
    fn new(corners: &'a [[f64; 2]], arcs: &'a [Option<ArcSide>], splines: &'a [Option<SplineSide>], equals: &[(usize, usize)]) -> Self {
        let n = corners.len();
        let arc = |i: usize| arcs.get(i).copied().flatten();
        let mut shared = Vec::new();
        for i in 0..n {
            let Some(a) = arc(i) else { continue };
            // As the sketch shares the centre point, see `polygon_sketch_arcs`.
            let first = (0..i).find(|&j| {
                arc(j).is_some_and(|b| (a.centre[0] - b.centre[0]).hypot(a.centre[1] - b.centre[1]) <= 1e-9 * a.r.max(b.r).max(1.0))
            });
            shared.extend(first.map(|j| (j, i)));
        }
        let mut radii = Ties((0..n).collect());
        for &(i, j) in equals {
            radii.join(i, j);
        }
        Self { corners, arcs, splines, rows: 2 + 2 * shared.len(), shared, radii }
    }

    fn arc(&self, i: usize) -> Option<ArcSide> {
        self.arcs.get(i).copied().flatten()
    }

    fn spline(&self, i: usize) -> bool {
        self.splines.get(i).is_some_and(Option::is_some)
    }

    fn line(&self, i: usize) -> bool {
        self.arc(i).is_none() && !self.spline(i)
    }

    /// The vector from side `i`'s first corner to its second.
    fn side(&self, i: usize) -> [f64; 2] {
        sub(self.corners[(i + 1) % self.corners.len()], self.corners[i])
    }

    fn length(&self, i: usize) -> f64 {
        norm(&self.side(i))
    }

    /// Whether a dimension drives side `i`'s length or radius, on itself or on a side tied to it.
    fn driven(&self, i: usize, dim: &[bool]) -> bool {
        let same = |j: usize| j == i || self.arc(i).is_some() && self.arc(j).is_some() && self.radii.0[i] == self.radii.0[j];
        (0..dim.len()).any(|j| dim[j] && same(j))
    }

    /// Adds `v`, a part of the way along side `i`, to `column`: to the way around, and to each way from a
    /// shared centre along the sides between its two arcs and back.
    fn along(&self, column: &mut Column, i: usize, v: [f64; 2]) {
        add(column, 0, v, 1.0);
        for (k, &(from, to)) in self.shared.iter().enumerate() {
            if (from..to).contains(&i) {
                add(column, k + 1, v, 1.0);
            }
        }
    }

    /// Adds `v`, a part of arc side `i`'s radius at its start, to the ways that begin or end there.
    fn spoke(&self, column: &mut Column, i: usize, v: [f64; 2]) {
        for (k, &(from, to)) in self.shared.iter().enumerate() {
            if from == i {
                add(column, k + 1, v, 1.0);
            }
            if to == i {
                add(column, k + 1, v, -1.0);
            }
        }
    }

    /// What a longer side `i`, or a larger radius of it and the arcs tied to it, changes. `None` for a
    /// spline, which has neither.
    fn size(&self, i: usize) -> Option<Column> {
        let mut column = vec![0.0; self.rows];
        if self.spline(i) {
            return None;
        }
        if self.line(i) {
            self.along(&mut column, i, scaled(self.side(i), 1.0 / self.length(i)));
            return Some(column);
        }
        for j in (0..self.corners.len()).filter(|&j| self.radii.0[j] == self.radii.0[i]) {
            let Some(arc) = self.arc(j) else { continue };
            self.along(&mut column, j, scaled(self.side(j), 1.0 / arc.r));
            self.spoke(&mut column, j, scaled(sub(self.corners[j], arc.centre), 1.0 / arc.r));
        }
        Some(column)
    }

    /// What turning each free direction changes, per millimetre at its longest lever: a straight side's
    /// that is not along X or Y, and the radius to each end of an arc, which a tangent ties to the side
    /// it meets. A spline's ends move on their own.
    fn directions(&self) -> Vec<Column> {
        let n = self.corners.len();
        // Three directions per side: its own, and an arc's radii at its start and end.
        let mut ties = Ties((0..3 * n).collect());
        let (side, start, end) = (|i: usize| 3 * i, |i: usize| 3 * i + 1, |i: usize| 3 * i + 2);
        for i in 0..n {
            let Some(arc) = self.arc(i) else { continue };
            let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
            if self.line(prev) && line_arc_tangent(self.corners[prev], self.corners[i], arc.centre, arc.r) {
                ties.join(side(prev), start(i));
            }
            if self.line(next) && line_arc_tangent(self.corners[(i + 2) % n], self.corners[next], arc.centre, arc.r) {
                ties.join(side(next), end(i));
            }
        }
        let held: Vec<usize> = (0..n).filter(|&i| self.line(i) && axis_aligned(self.corners, i)).map(|i| ties.0[side(i)]).collect();
        let mut turns: Vec<Option<(Column, f64)>> = vec![None; 3 * n];
        let mut out = Vec::new();
        let mut turn = |direction: usize, lever: [f64; 2], put: &dyn Fn(&mut Column, [f64; 2])| {
            let group = ties.0[direction];
            if held.contains(&group) {
                return;
            }
            let (column, longest) = turns[group].get_or_insert_with(|| (vec![0.0; self.rows], 0.0));
            put(column, [-lever[1], lever[0]]);
            *longest = longest.max(norm(&lever));
        };
        for i in 0..n {
            if let Some(arc) = self.arc(i) {
                let (from, to) = (sub(self.corners[i], arc.centre), sub(self.corners[(i + 1) % n], arc.centre));
                turn(start(i), from, &|c, v| {
                    self.along(c, i, scaled(v, -1.0));
                    self.spoke(c, i, v);
                });
                turn(end(i), to, &|c, v| self.along(c, i, v));
            } else if self.line(i) {
                turn(side(i), self.side(i), &|c, v| self.along(c, i, v));
            } else {
                for v in [[1.0, 0.0], [0.0, 1.0]] {
                    let mut column = vec![0.0; self.rows];
                    self.along(&mut column, i, v);
                    out.push(column);
                }
            }
        }
        out.extend(turns.into_iter().flatten().filter(|(_, longest)| *longest > 0.0).map(|(c, longest)| scale(c, 1.0 / longest)));
        out
    }
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn scaled(v: [f64; 2], by: f64) -> [f64; 2] {
    v.map(|x| x * by)
}

fn scale(column: Column, by: f64) -> Column {
    column.into_iter().map(|x| x * by).collect()
}

fn add(column: &mut Column, row: usize, v: [f64; 2], by: f64) {
    column[2 * row] += by * v[0];
    column[2 * row + 1] += by * v[1];
}

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// What is left of `column` outside the span of the unit vectors `basis`.
fn rest(column: &Column, basis: &[Column]) -> Column {
    let mut out = column.clone();
    for b in basis {
        let along: f64 = out.iter().zip(b).map(|(x, y)| x * y).sum();
        out.iter_mut().zip(b).for_each(|(x, y)| *x -= along * y);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::to_design::arc_polygon_dim;
    use crate::recognize::ArcSide;

    #[test]
    fn a_rounded_triangle_drives_two_sides_and_its_radii() {
        // A right triangle with rounded corners, each round tangent to both its sides: with the two legs
        // along X and Y and the three diameters, the legs' lengths fix the third side's.
        let arc = |x: f64, y: f64, r: f64| Some(ArcSide { centre: [x, y], r, cw: false });
        // 3-4-5: the slanted side's outward normal is (0.6, 0.8).
        let corners = [[4.0, 0.0], [34.0, 0.0], [35.2, 3.6], [4.8, 26.4], [0.0, 24.0], [0.0, 4.0]];
        let arcs = [None, arc(34.0, 2.0, 2.0), None, arc(3.0, 24.0, 3.0), None, arc(4.0, 4.0, 4.0)];
        let (dim, _) = arc_polygon_dim(&corners, &arcs, &[]);
        assert_eq!(dim, [true, true, false, true, true, true]);
    }

    #[test]
    fn a_side_between_concentric_arcs_does_not_drive_beside_both_diameters() {
        // Half a ring, one end straight out between the two circles along X, the other slanted: its
        // length is the difference of the radii, which both diameters give already.
        let (s, c) = (0.6, 0.8);
        let corners = [[10.0, 0.0], [14.0, 0.0], [-14.0 * c, 14.0 * s], [-10.0 * c, 10.0 * s]];
        let arcs =
            [None, Some(ArcSide { centre: [0.0, 0.0], r: 14.0, cw: false }), None, Some(ArcSide { centre: [0.0, 0.0], r: 10.0, cw: true })];
        let (dim, _) = arc_polygon_dim(&corners, &arcs, &[]);
        assert_eq!(dim, [false, true, false, true]);
    }

    #[test]
    fn dimensions_that_agree_all_stay() {
        // A plate with one rounded corner: each direction has a side that follows.
        let corners = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [35.0, 25.0], [0.0, 25.0]];
        let round = Some(ArcSide { centre: [35.0, 20.0], r: 5.0, cw: false });
        let (dim, _) = arc_polygon_dim(&corners, &[None, None, round, None, None], &[]);
        assert_eq!(dim, [false, true, true, true, false]);
    }
}
