//! Stretches of an outline that go on from the layer below, written as they are there.
//!
//! A notch or a step on one side of a layer makes its outline another one, though the rest of it
//! stands on the outline below. Its corners are then read anew, starting elsewhere: a short straight
//! side counts as the first facet of the arc next to it, a radius comes out as 2 mm in place of
//! 1.98 mm. Both fit the mesh, but one on the other they leave a step of micrometres, which
//! SolidCraft builds or refuses depending on the last digit. So each stretch between two corners
//! that both layers have is taken from the layer below where the mesh's corners lie on that too.

use super::{distance, max_bow};
use crate::combined::silhouette::{P2, segment_distance};
use crate::recognize::{ArcSide, Band};

type Arcs = Vec<Option<ArcSide>>;

/// The sides between two corners both outlines have: from corner `here.0` of the outline on over
/// `here.1` sides, and the same of the one below.
struct Stretch {
    here: (usize, usize),
    below: (usize, usize),
    taken: bool,
}

/// `corners` and `arcs`, read from the meshed `ring`, with the stretches that go on from one of the
/// outlines `below` as they are there. `None` where nothing changes.
pub(super) fn going_on<'a>(
    below: impl Iterator<Item = (&'a [P2], &'a [Option<ArcSide>])>,
    ring: &[P2],
    corners: &[P2],
    arcs: &[Option<ArcSide>],
    slack: f64,
) -> Option<(Vec<P2>, Arcs)> {
    let matched = |other: &[P2]| -> Vec<(usize, usize)> {
        let nearest = |p: P2| {
            let near = other.iter().enumerate().map(|(i, q)| (i, distance(p, *q))).filter(|(_, d)| *d <= slack);
            near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
        };
        corners.iter().enumerate().filter_map(|(j, p)| Some((j, nearest(*p)?))).collect()
    };
    // The outline below with the most corners in common, the first of several.
    let mut best: Option<(&[P2], &[Option<ArcSide>])> = None;
    let mut pairs = Vec::new();
    for (other, other_arcs) in below.filter(|(c, a)| c.len() == a.len()) {
        let found = matched(other);
        if found.len() > pairs.len() {
            (best, pairs) = (Some((other, other_arcs)), found);
        }
    }
    let (other, other_arcs) = best?;
    let (n, m) = (corners.len(), other.len());
    let side = |i: usize| (corners[i % n], corners[(i + 1) % n], arcs[i % n]);
    let other_side = |i: usize| (other[i % m], other[(i + 1) % m], other_arcs[i % m]);

    // The mesh's corners by the side of the outline each belongs to.
    let mut on: Vec<Vec<P2>> = vec![Vec::new(); n];
    for &p in ring {
        let nearest = (0..n).map(|i| (i, off_side(p, side(i)))).min_by(|a, b| a.1.total_cmp(&b.1));
        on[nearest?.0].push(p);
    }
    let off_ring = |p: P2| (0..ring.len()).map(|k| segment_distance(p, ring[k], ring[(k + 1) % ring.len()])).fold(f64::INFINITY, f64::min);
    let count = pairs.len();
    let span = |from: usize, to: usize, len: usize| (to + len - from - 1) % len + 1;
    let mut stretches: Vec<Stretch> = (0..count)
        .map(|k| {
            let ((j, i), (to_j, to_i)) = (pairs[k], pairs[(k + 1) % count]);
            let (here, below) = ((j, span(j, to_j, n)), (i, span(i, to_i, m)));
            let sides = || (below.0..below.0 + below.1).map(other_side);
            // The mesh's corners lie on the sides below, and those sides' corners on its sides.
            let taken = (here.0..here.0 + here.1).flat_map(|s| &on[s % n]).all(|p| sides().any(|side| off_side(*p, side) <= slack))
                && sides().skip(1).all(|(corner, _, arc)| {
                    let bow = arc.or(other_side(below.0).2).map_or(0.0, |a| max_bow(a.r));
                    off_ring(corner) <= slack + bow
                })
                // An arc ends where a straight side does too: a ridge that stops at the level between.
                && sides().all(|(a, b, arc)| arc.is_none_or(|arc| off_ring(half_way(a, b, arc)) <= slack + max_bow(arc.r)));
            Stretch { here, below, taken }
        })
        .collect();
    // A corner moves with the stretch it bounds; an arc left as read must keep its ends.
    loop {
        let mut again = false;
        for k in 0..count {
            let next = (k + 1) % count;
            let (j, i) = pairs[next];
            if stretches[k].taken == stretches[next].taken || distance(corners[j], other[i]) <= f64::EPSILON {
                continue;
            }
            let (left, kept) = if stretches[k].taken { (arcs[j], k) } else { (arcs[(j + n - 1) % n], next) };
            if left.is_some() {
                stretches[kept].taken = false;
                again = true;
            }
        }
        if !again {
            break;
        }
    }

    let (mut out, mut out_arcs) = (Vec::with_capacity(n), Vec::with_capacity(n));
    let mut first = 0;
    for (k, s) in stretches.iter().enumerate() {
        let start = out.len();
        if s.taken {
            for i in s.below.0..s.below.0 + s.below.1 {
                out.push(other[i % m]);
                out_arcs.push(other_arcs[i % m]);
            }
        } else {
            for j in s.here.0..s.here.0 + s.here.1 {
                if j == n {
                    first = out.len();
                }
                out.push(corners[j % n]);
                out_arcs.push(arcs[j % n]);
            }
            if stretches[(k + count - 1) % count].taken {
                out[start] = other[s.below.0];
            }
        }
    }
    // The outline still starts at the corner it did, where that is left.
    out.rotate_left(first);
    out_arcs.rotate_left(first);
    (out != corners || out_arcs != arcs).then_some((out, out_arcs))
}

/// The point half way along `arc` from `a` to `b`.
fn half_way(a: P2, b: P2, arc: ArcSide) -> P2 {
    let (sin, cos) = (arc.sweep(a, b) / 2.0).sin_cos();
    let d = [a[0] - arc.centre[0], a[1] - arc.centre[1]];
    [arc.centre[0] + cos * d[0] - sin * d[1], arc.centre[1] + sin * d[0] + cos * d[1]]
}

/// How far `p` lies from a side, straight or an arc.
fn off_side(p: P2, (a, b, arc): (P2, P2, Option<ArcSide>)) -> f64 {
    let Some(arc) = arc else { return segment_distance(p, a, b) };
    let (whole, part) = (arc.sweep(a, b), arc.sweep(a, p));
    if part.abs() <= whole.abs() { (distance(p, arc.centre) - arc.r).abs() } else { distance(p, a).min(distance(p, b)) }
}

/// A straight side counts for a wall from this many times the slack on: a shorter one lies along
/// any line that passes it.
const MIN_WALL: f64 = 20.0;
/// Below this sine two walls run on in one direction and leave their corner open along them.
const SHALLOW: f64 = 0.05;

/// A straight side's line, and whether another side or a cut lies on it too.
type Line = ((P2, P2), bool);

/// Writes the slanted walls that several sides lie on (over one another, or side by side past a
/// notch) as one: their corners, each rounded to micrometres, would put every side in a plane of its
/// own a fraction of one from the next. Along X and Y the rounding makes them one.
/// `known` are the walls that cuts share, each as two points on it; the others follow as first met,
/// those that end in an arc before the rest: an arc tangent to its wall stays as it is.
pub(super) fn walls(bands: &mut [Band], known: Vec<(P2, P2)>, slack: f64) {
    let sides = lines(bands, known, slack);
    let corners = corners_of(bands, &sides);
    // Corners of several layers at one place are one corner, held by the walls of them all.
    let mut order: Vec<usize> = (0..corners.len()).collect();
    order.sort_by(|&i, &j| corners[i].at[0].total_cmp(&corners[j].at[0]).then(i.cmp(&j)));
    let mut seen = vec![false; corners.len()];
    let mut places: Vec<Option<P2>> = vec![None; corners.len()];
    for (k, &first) in order.iter().enumerate() {
        if seen[first] {
            continue;
        }
        let at = corners[first].at;
        let near = order[k..].iter().copied().take_while(|&i| corners[i].at[0] - at[0] <= slack);
        let mut one: Vec<usize> = near.filter(|&i| !seen[i] && distance(corners[i].at, at) <= slack).collect();
        one.sort_unstable();
        for &i in &one {
            seen[i] = true;
        }
        let mut one: Vec<(usize, &Corner)> = one.into_iter().map(|i| (i, &corners[i])).collect();
        while let Some(p) = place(&one) {
            // A corner that a wall of its own holds elsewhere is another one.
            let (there, others): (Vec<_>, Vec<_>) =
                one.into_iter().partition(|(_, c)| distance(p, c.at) <= 2.0 * slack && c.held().all(|w| off_line(p, w) <= SAME_PLACE));
            if there.is_empty() {
                break;
            }
            for (i, _) in there {
                places[i] = Some(p);
            }
            one = others;
        }
    }
    let mut places = places.into_iter();
    for (ring, arcs) in bands.iter_mut().flat_map(loops) {
        let ends: Vec<Option<P2>> = places.by_ref().take(ring.len()).collect();
        for (p, place) in ring.iter_mut().zip(&ends) {
            *p = place.unwrap_or(*p);
        }
        let n = ring.len();
        for i in (0..n).filter(|&i| ends[i].or(ends[(i + 1) % n]).is_some()) {
            arcs[i] = arcs[i].map(|arc| through(arc, ring[i], ring[(i + 1) % n]));
        }
    }
}

/// A corner of a loop: the lines of the straight sides before and after it, or the arc there.
struct Corner {
    at: P2,
    sides: [Option<Line>; 2],
    arc: Option<ArcSide>,
}

impl Corner {
    /// The lines this corner has to lie on: shared walls and those along X or Y.
    fn held(&self) -> impl Iterator<Item = (P2, P2)> {
        self.sides.into_iter().flatten().filter(|(line, shared)| *shared || square(*line, f64::EPSILON)).map(|(line, _)| line)
    }
}

/// Whether a side runs along X or Y within `by`.
fn square((a, b): (P2, P2), by: f64) -> bool {
    (a[0] - b[0]).abs() <= by || (a[1] - b[1]).abs() <= by
}

fn corners_of(bands: &mut [Band], lines: &[Vec<Option<Line>>]) -> Vec<Corner> {
    let of_loop = |((ring, arcs), lines): ((&mut Vec<P2>, &mut Arcs), &Vec<Option<Line>>)| -> Vec<Corner> {
        let n = ring.len();
        let before = |i: usize| (i + n - 1) % n;
        (0..n).map(|i| Corner { at: ring[i], sides: [lines[before(i)], lines[i]], arc: arcs[before(i)].or(arcs[i]) }).collect()
    };
    bands.iter_mut().flat_map(loops).zip(lines).flat_map(of_loop).collect()
}

/// Where the shared walls that meet in `one` corner put it; `None` where none does, or it is there.
fn place(one: &[(usize, &Corner)]) -> Option<P2> {
    let sides = || one.iter().flat_map(|(_, c)| c.sides).flatten();
    let (line, _) = sides().find(|(_, shared)| *shared)?;
    let there = |p: P2| one.iter().all(|(_, c)| distance(c.at, p) <= SAME_PLACE);
    let other = one.iter().flat_map(|(_, c)| c.held()).find_map(|other| crossing(line, other));
    let p = other.or_else(|| match one.iter().find_map(|(_, c)| c.arc) {
        // On the wall already, it may be where a cut ends too.
        Some(arc) => {
            let on = one.iter().map(|(_, c)| c.at).find(|p| off_line(*p, line) <= SAME_PLACE);
            on.or_else(|| meeting(line, arc, one[0].1.at))
        }
        None => sides().find_map(|(own, _)| crossing(line, own)),
    });
    p.filter(|p| !there(*p))
}

/// `arc` between the corners `a` and `b`, its radius kept.
fn through(arc: ArcSide, a: P2, b: P2) -> ArcSide {
    if [a, b].iter().all(|p| (distance(*p, arc.centre) - arc.r).abs() <= SAME_PLACE) {
        return arc;
    }
    let half = distance(a, b) / 2.0;
    let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
    let normal = [(a[1] - b[1]) / (2.0 * half), (b[0] - a[0]) / (2.0 * half)];
    let r = arc.r.max(half);
    let off = (r * r - half * half).sqrt();
    let side = (arc.centre[0] - middle[0]) * normal[0] + (arc.centre[1] - middle[1]) * normal[1];
    let off = off.copysign(side);
    ArcSide { centre: [middle[0] + off * normal[0], middle[1] + off * normal[1]], r, cw: arc.cw }
}

/// Writes the two halves an arc of more than a half circle comes in ([`super::arc_sides`]) as one circle,
/// tangent to a straight side at its end where the mesh is. Each half read on its own has a centre and a
/// radius of its own, micrometres off the other's: SolidCraft's solver then moves the corners between them,
/// and the layer ends in a step of that size against the next.
pub(super) fn halves(bands: &mut [Band], slack: f64) {
    for (ring, arcs) in bands.iter_mut().flat_map(loops) {
        let n = ring.len();
        for i in 0..n {
            let (m, e) = ((i + 1) % n, (i + 2) % n);
            let (Some(one), Some(two)) = (arcs[i], arcs[m]) else { continue };
            if one.cw != two.cw || distance(one.centre, two.centre) > slack || (one.r - two.r).abs() > slack {
                continue;
            }
            let (a, b) = (ring[i], ring[e]);
            let chord = [b[0] - a[0], b[1] - a[1]];
            let long = chord[0].hypot(chord[1]);
            if long <= slack {
                continue;
            }
            let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
            let normal = [-chord[1] / long, chord[0] / long];
            let read = [f64::midpoint(one.centre[0], two.centre[0]), f64::midpoint(one.centre[1], two.centre[1])];
            let at = |off: f64| [middle[0] + off * normal[0], middle[1] + off * normal[1]];
            // The centre level with `end` along the straight side `to` it.
            let level = |end: P2, to: P2| {
                let d = [end[0] - to[0], end[1] - to[1]];
                let lean = normal[0] * d[0] + normal[1] * d[1];
                let off = ((end[0] - middle[0]) * d[0] + (end[1] - middle[1]) * d[1]) / lean;
                Some(at(off)).filter(|c| off.is_finite() && distance(*c, read) <= slack)
            };
            let before = (i + n - 1) % n;
            let centre = (arcs[before].is_none().then(|| level(a, ring[before])).flatten())
                .or_else(|| arcs[e].is_none().then(|| level(b, ring[(e + 1) % n])).flatten())
                .unwrap_or_else(|| at((read[0] - middle[0]) * normal[0] + (read[1] - middle[1]) * normal[1]));
            let r = distance(a, centre);
            let off = distance(ring[m], centre);
            if off <= slack {
                continue;
            }
            ring[m] = [0, 1].map(|k| centre[k] + (ring[m][k] - centre[k]) * r / off);
            let whole = Some(ArcSide { centre, r, cw: one.cw });
            (arcs[i], arcs[m]) = (whole, whole);
        }
    }
}

/// Per loop of all `bands` the lines its straight sides are written on: the first known one each
/// lies on, or its own.
fn lines(bands: &mut [Band], known: Vec<(P2, P2)>, slack: f64) -> Vec<Vec<Option<Line>>> {
    let wall = |ring: &[P2], arcs: &[Option<ArcSide>], i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        // One that leans off X or Y by no more than that is no slanted wall.
        (arcs[i].is_none() && !square((a, b), slack) && distance(a, b) >= MIN_WALL * slack).then_some((a, b))
    };
    // Each wall with the number of sides on it; a cut's own counts.
    let mut known: Vec<((P2, P2), usize)> = known.into_iter().map(|w| (w, 1)).collect();
    let on = |known: &[((P2, P2), usize)], (a, b): (P2, P2)| {
        known.iter().position(|(w, _)| off_line(a, *w) <= slack && off_line(b, *w) <= slack)
    };
    for by_arc in [true, false] {
        for (ring, arcs) in bands.iter_mut().flat_map(loops) {
            let n = ring.len();
            for i in (0..n).filter(|&i| (arcs[(i + n - 1) % n].is_some() || arcs[(i + 1) % n].is_some()) == by_arc) {
                let Some(side) = wall(ring, arcs, i) else { continue };
                match on(&known, side) {
                    Some(k) => known[k].1 += 1,
                    None => known.push((side, 1)),
                }
            }
        }
    }
    let of_loop = |(ring, arcs): (&mut Vec<P2>, &mut Arcs)| {
        let n = ring.len();
        // A side goes on a line with both ends or not at all: with one it would turn.
        let ends = |line: (P2, P2), corner: P2, beside: usize| {
            let there = match arcs[beside] {
                Some(arc) => meeting(line, arc, corner),
                None => crossing(line, (ring[beside], ring[(beside + 1) % n])),
            };
            off_line(corner, line) <= SAME_PLACE || there.is_some_and(|p| distance(p, corner) <= 2.0 * slack)
        };
        let line = |i: usize| {
            let own = (ring[i], ring[(i + 1) % n]);
            if arcs[i].is_some() || distance(own.0, own.1) <= f64::EPSILON {
                return None;
            }
            let shared = wall(ring, arcs, i)
                .and_then(|side| on(&known, side))
                .map(|k| known[k])
                .filter(|(w, sides)| *sides > 1 && (*w == own || ends(*w, own.0, (i + n - 1) % n) && ends(*w, own.1, (i + 1) % n)));
            Some(shared.map_or((own, false), |(w, _)| (w, true)))
        };
        (0..n).map(line).collect()
    };
    bands.iter_mut().flat_map(loops).map(of_loop).collect()
}

/// The loops of a band with their arcs.
fn loops(band: &mut Band) -> impl Iterator<Item = (&mut Vec<P2>, &mut Arcs)> {
    let rings = std::iter::once(&mut band.outline).chain(&mut band.islands).chain(&mut band.cutouts);
    rings.zip(&mut band.arcs).filter(|(ring, arcs)| ring.len() > 2 && ring.len() == arcs.len())
}

/// Where a line meets an arc's circle next to `near`; `None` where it is as good as tangent to it.
fn meeting((a, b): (P2, P2), arc: ArcSide, near: P2) -> Option<P2> {
    let l = distance(a, b);
    let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let along = |p: P2| (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
    let (middle, off) = (along(arc.centre), off_line(arc.centre, (a, b)));
    let half = (arc.r * arc.r - off * off).max(0.0).sqrt();
    if half <= SHALLOW * arc.r {
        return None;
    }
    let t = if along(near) < middle { middle - half } else { middle + half };
    Some([a[0] + t * d[0], a[1] + t * d[1]])
}

/// How far, in mm, a corner may be off its place and count as there: calculation noise.
const SAME_PLACE: f64 = 1e-10;

/// How far `p` lies from the endless line through `a` and `b`.
fn off_line(p: P2, (a, b): (P2, P2)) -> f64 {
    ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / distance(a, b)
}

/// Where two lines cross.
fn crossing((a, b): (P2, P2), (c, d): (P2, P2)) -> Option<P2> {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let area = u[0] * v[1] - u[1] * v[0];
    if area.abs() <= SHALLOW * distance(a, b) * distance(c, d) {
        return None;
    }
    let t = ((c[0] - a[0]) * v[1] - (c[1] - a[1]) * v[0]) / area;
    Some([a[0] + t * u[0], a[1] + t * u[1]])
}

#[cfg(test)]
mod tests {
    use super::{going_on, halves, off_line, walls};
    use crate::combined::silhouette::P2;
    use crate::mesh::snap_mm;
    use crate::recognize::{ArcSide, Band};

    const SLACK: f64 = 0.005;

    fn band(outline: Vec<P2>, arcs: Vec<Option<ArcSide>>, from: f64) -> Band {
        Band {
            outline,
            cutouts: Vec::new(),
            holes: Vec::new(),
            from,
            to: from + 2.0,
            chamfer: None,
            islands: Vec::new(),
            arcs: vec![arcs],
            top: None,
        }
    }

    /// `p` turned by 17° and rounded to micrometres.
    fn turned(p: P2) -> P2 {
        let (sin, cos) = 17.0_f64.to_radians().sin_cos();
        [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos].map(snap_mm)
    }

    #[test]
    fn writes_a_slanted_wall_of_several_layers_as_one() {
        let lower: Vec<P2> = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]].map(turned).to_vec();
        let upper: Vec<P2> = [[7.3, 0.0], [31.7, 0.0], [31.7, 13.1], [7.3, 13.1]].map(turned).to_vec();
        let wall = (lower[0], lower[1]);
        assert!(upper[..2].iter().any(|p| off_line(*p, wall) > 1e-5), "rounded one by one they are off it");
        let mut bands = [band(lower.clone(), vec![None; 4], 0.0), band(upper.clone(), vec![None; 4], 2.0)];
        walls(&mut bands, Vec::new(), SLACK);
        assert_eq!(bands[0].outline, lower);
        assert!(bands[1].outline[..2].iter().all(|p| off_line(*p, wall) < 1e-9), "{:?}", bands[1].outline);
        assert_eq!(bands[1].outline[2..], upper[2..]);
    }

    #[test]
    fn a_wall_that_moves_meets_its_arc_on_the_circle() {
        // The wall [0, 0] to [30, 10] ends in an arc about [30, 0], another layer's wall 2 µm beside it.
        let arc = ArcSide { centre: [30.0, 0.0], r: 10.0, cw: true };
        let outline = vec![[0.0, 0.0], [30.0, 10.0], [40.0, 0.0]];
        let known = ([0.0, 0.002], [30.0, 10.002]);
        let mut bands = [band(outline, vec![None, Some(arc), None], 0.0)];
        walls(&mut bands, vec![known], SLACK);
        let end = bands[0].outline[1];
        assert!(off_line(end, known) < 1e-9 && ((end[0] - 30.0).hypot(end[1]) - 10.0).abs() < 1e-9, "{end:?}");
    }

    #[test]
    fn a_corner_of_two_layers_stays_one() {
        // The lower outline's wall goes on another one; the upper one's own wall starts at the same corner.
        let lower = vec![[0.0, 0.0], [30.0, 10.0], [20.0, 30.0]];
        let upper = vec![[4.0, 25.0], [30.0, 10.0], [22.0, 24.0]];
        let known = ([0.0, 0.002], [30.0, 10.002]);
        let mut bands = [band(lower, vec![None; 3], 0.0), band(upper, vec![None; 3], 2.0)];
        walls(&mut bands, vec![known], SLACK);
        assert!(off_line(bands[0].outline[1], known) < 1e-9);
        assert_eq!(bands[0].outline[1], bands[1].outline[1]);
    }

    #[test]
    fn a_ridge_that_ends_at_the_level_between_does_not_go_on() {
        // Half a cylinder along the wall x = 10, in the layer below only.
        let ridge = ArcSide { centre: [10.0, 5.0], r: 1.0, cw: false };
        let below = [[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [10.0, 6.0], [10.0, 10.0], [0.0, 10.0]];
        let below_arcs = [None, None, Some(ridge), None, None, None];
        // Here the wall is plain between the same corners.
        let (corners, arcs) = (below, [None; 6]);
        let gone = going_on(std::iter::once((&below[..], &below_arcs[..])), &corners, &corners, &arcs, SLACK);
        assert!(gone.is_none_or(|(_, arcs)| arcs.iter().all(Option::is_none)));
    }

    #[test]
    fn takes_a_stretch_as_the_layer_below_has_it() {
        // A rounded corner of 1.98 mm, read as 2 mm where a notch changes the outline elsewhere.
        let arc = |r: f64| ArcSide { centre: [10.0 - r, 10.0 - r], r, cw: false };
        let ring = |r: f64, rest: &[P2]| {
            let mut ring = vec![[0.0, 0.0], [10.0, 0.0]];
            ring.extend((0..=6).map(|i| {
                let a = f64::from(i) * 15.0_f64.to_radians();
                [10.0 - r + r * a.cos(), 10.0 - r + r * a.sin()]
            }));
            ring.extend(rest);
            ring
        };
        let below = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.02], [8.02, 10.0], [0.0, 10.0]];
        let below_arcs = [None, None, Some(arc(1.98)), None, None];
        let notch = [[3.0, 10.0], [3.0, 7.0], [0.0, 7.0]];
        let read = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [8.0, 10.0], notch[0], notch[1], notch[2]];
        let arcs = [None, None, Some(arc(2.0)), None, None, None, None];
        let going = |mesh: &[P2]| going_on(std::iter::once((&below[..], &below_arcs[..])), mesh, &read, &arcs, SLACK);
        // The corners 20 µm on are not the same ones, and the side after them ends elsewhere.
        assert!(going(&ring(1.98, &notch)).is_none());
        // With the notch past a corner both have, all between is as below.
        let read = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [8.0, 10.0], [0.0, 10.0], [0.0, 6.0], [3.0, 5.0]];
        let mesh = ring(1.98, &read[4..]);
        let (corners, taken) = going_on(std::iter::once((&below[..], &below_arcs[..])), &mesh, &read, &arcs, SLACK).expect("shared");
        assert_eq!(corners[..5], below);
        assert_eq!(corners[5..], read[5..]);
        assert_eq!(taken[2], below_arcs[2]);
        // Where the mesh itself has the other radius, it stays as read.
        assert!(going_on(std::iter::once((&below[..], &below_arcs[..])), &ring(2.5, &read[4..]), &read, &arcs, SLACK).is_none());
    }

    /// A knuckle at a plate's end, its round of more than a half circle read in two halves.
    #[test]
    fn the_halves_of_an_arc_become_one_circle() {
        let half = |centre: P2, r: f64| Some(ArcSide { centre, r, cw: false });
        let outline = vec![[0.0, 3.0], [90.0, 3.0], [95.121, 0.878], [93.0, 6.0], [0.0, 6.0]];
        let arcs = vec![None, half([93.0001, 2.9998], 3.0001), half([92.9997, 2.9997], 3.0003), None, None];
        let mut bands = vec![band(outline, arcs, 0.0)];
        halves(&mut bands, SLACK);
        let whole = Some(ArcSide { centre: [93.0, 3.0], r: 3.0, cw: false });
        assert_eq!(bands[0].arcs[0], [None, whole, whole, None, None], "level with the plate's top where it runs into that");
        let between = bands[0].outline[2];
        assert!(((between[0] - 93.0).hypot(between[1] - 3.0) - 3.0).abs() < 1e-12, "{between:?}");
        assert_eq!((bands[0].outline[1], bands[0].outline[3]), ([90.0, 3.0], [93.0, 6.0]), "its ends stay");
    }
}
