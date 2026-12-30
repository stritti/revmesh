//! A band whose section runs evenly from one outline into another on the way up, as features
//! (roadmap 11.3).
//!
//! Each loop that changes is a feature of its own. Where all its sides move by the same amount it is its
//! sketch extruded with a draft angle, `extrude_<a><n>_taper`, `island_<n>_<j>_taper` or
//! `cutout_<c>_taper`; where only some of them do (a bevel along part of an edge), a loft between its
//! sketch at the band's start and another at its end, that one's dimensions named `<loop>_top_…`.

use super::super::combined::arc_loop_sketch;
use super::super::to_design::dimensioned_polygon_params;
use super::{ArcSide, Axis, Band};
use crate::design::{
    DesignBuilder, Extent, FeatureKind, LoftSection, Operation, Param, Plane, Profiles, Sketch, loops_sketch, polygons_sketch_dimensioned,
};

type P2 = [f64; 2];
/// A loop's corners and the arcs of its sides.
type Loop = (Vec<P2>, Vec<Option<ArcSide>>);

/// Within this, in mm, two places are one: calculation noise.
const SAME: f64 = 1e-7;

/// The section half way between `low` and `high`.
pub(super) fn halfway(low: &Band, high: &Band) -> Band {
    let point = |a: P2, b: P2| [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
    let ring = |a: &[P2], b: &[P2]| a.iter().zip(b).map(|(a, b)| point(*a, *b)).collect::<Vec<P2>>();
    let rings = |a: &[Vec<P2>], b: &[Vec<P2>]| a.iter().zip(b).map(|(a, b)| ring(a, b)).collect::<Vec<_>>();
    let arc = |(a, b): (&Option<ArcSide>, &Option<ArcSide>)| {
        a.zip(*b).map(|(a, b)| ArcSide { centre: point(a.centre, b.centre), r: f64::midpoint(a.r, b.r), cw: a.cw })
    };
    Band {
        outline: ring(&low.outline, &high.outline),
        islands: rings(&low.islands, &high.islands),
        cutouts: rings(&low.cutouts, &high.cutouts),
        arcs: low.arcs.iter().zip(&high.arcs).map(|(a, b)| a.iter().zip(b).map(arc).collect()).collect(),
        top: None,
        ..low.clone()
    }
}

/// How a loop changes on the way up.
#[derive(Debug, PartialEq)]
enum Change {
    /// Not at all.
    None,
    /// Every side moves out by this much (in by less than nothing).
    Even(f64),
    /// Its sides move by different amounts.
    Uneven,
}

fn change(low: &Loop, high: &Loop) -> Change {
    let n = low.0.len();
    let near = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]) <= SAME;
    let mut moves = (0..n).map(|i| {
        let next = (i + 1) % n;
        let (a, b) = (low.0[i], low.0[next]);
        if let (Some(p), Some(q)) = (low.1[i], high.1[i]) {
            return near(p.centre, q.centre).then_some(if p.cw { p.r - q.r } else { q.r - p.r });
        }
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let out = |p: P2| ((p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])) / len;
        let (from, to) = (out(high.0[i]), out(high.0[next]));
        ((from - to).abs() <= SAME).then_some(from)
    });
    let Some(first) = moves.next().flatten() else { return Change::Uneven };
    if !moves.all(|m| m.is_some_and(|m| (m - first).abs() <= SAME)) {
        return Change::Uneven;
    }
    if first.abs() > SAME {
        return Change::Even(first);
    }
    // No side moved off its line; one may still end elsewhere on it.
    if low.0.iter().zip(&high.0).all(|(a, b)| near(*a, *b)) { Change::None } else { Change::Uneven }
}

/// The angle in degrees of a wall that moves by `out` over `tall`, as a round number where it is one.
fn degrees(out: f64, tall: f64) -> f64 {
    let angle = out.atan2(tall).to_degrees();
    let round = (angle * 1e4).round() / 1e4;
    if (round.to_radians().tan() * tall - out).abs() <= SAME / 10.0 { round } else { angle }
}

/// Whether `ring` runs round `p`.
fn holds(ring: &[P2], p: P2) -> bool {
    let sides = (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]));
    let right = |a: P2, b: P2| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
    sides.filter(|(a, b)| right(*a, *b)).count() % 2 == 1
}

/// The loops of `band` with their arcs: the outline, the islands, the openings.
fn loops(band: &Band) -> Vec<Loop> {
    let arcs = |j: usize, n: usize| band.arcs.get(j).cloned().unwrap_or_else(|| vec![None; n]);
    band.loops().enumerate().map(|(j, ring)| (ring.clone(), arcs(j, ring.len()))).collect()
}

/// Writes band `n` (from 1), whose section at its end is `top`, its openings numbered on from
/// `cutout_n`: each outline by itself, joined to what is there, then its openings cut.
pub(super) fn features(builder: &mut DesignBuilder, axis: Axis, n: usize, band: &Band, top: &Band, cutout_n: &mut usize) {
    let a = axis.letter().to_ascii_lowercase();
    let len = format!("extrude_{a}{n}_len");
    let from = if n == 1 { "0".to_owned() } else { format!("extrude_{a}{n}_0 - extrude_{a}1_0") };
    let to = if n == 1 { len.clone() } else { format!("{from} + {len}") };
    let mut w = Writer { b: builder, axis, len, from, to, tall: band.to - band.from };
    let (low, high) = (loops(band), loops(top));
    let outlines = 1 + band.islands.len();
    // Each opening belongs to the smallest outline round it.
    let traced: Vec<Vec<P2>> = (0..outlines).map(|j| band.traced(j, &low[j].0)).collect();
    let size = |o: usize| super::ring_area(&traced[o]);
    let owner = |j: usize| {
        let round = (0..outlines).filter(|&o| holds(&traced[o], low[j].0[0]));
        round.min_by(|p, q| size(*p).total_cmp(&size(*q))).unwrap_or(0)
    };
    let owners: Vec<usize> = (outlines..low.len()).map(owner).collect();
    for o in 0..outlines {
        let (name, prefix, angle) = if o == 0 {
            (n.to_string(), format!("outline_{n}"), format!("extrude_{a}{n}_taper"))
        } else {
            (format!("{n}Island{o}"), format!("outline_{n}_island_{o}"), format!("island_{n}_{o}_taper"))
        };
        let operation = if n == 1 && o == 0 { Operation::NewBody } else { Operation::Join };
        w.shape(&[format!("Sketch{name}"), format!("Extrude{name}")], &prefix, &angle, [&low[o], &high[o]], operation);
        for j in (outlines..low.len()).filter(|j| owners[j - outlines] == o) {
            *cutout_n += 1;
            let c = *cutout_n;
            let names = [format!("Cutout{c}Sketch"), format!("Cutout{c}")];
            w.shape(&names, &format!("cutout_{c}"), &format!("cutout_{c}_taper"), [&low[j], &high[j]], Operation::Cut);
        }
    }
}

/// What the features of one band share.
struct Writer<'a> {
    b: &'a mut DesignBuilder,
    axis: Axis,
    /// The parameter of the band's length, and where it starts and ends above the part's lowest
    /// corner.
    len: String,
    from: String,
    to: String,
    tall: f64,
}

impl Writer<'_> {
    /// A loop as it is at the band's start and at its end, as one feature: its sketch and the feature are
    /// called `names`, its parameters begin with `prefix`, `angle` is that of its draft.
    fn shape(&mut self, names: &[String; 2], prefix: &str, angle: &str, [low, high]: [&Loop; 2], operation: Operation) {
        let bodies = if operation == Operation::NewBody { vec!["Body1".to_owned()] } else { vec![] };
        let first = self.sketch(prefix, low);
        let extent = Extent::positive(&self.len);
        let extent = if self.from == "0" { extent } else { extent.starting_at(&self.from) };
        let extent = match change(low, high) {
            Change::None => extent,
            Change::Even(out) => {
                self.b.param(Param::angle(angle, degrees(out, self.tall)));
                extent.tapered(angle)
            }
            Change::Uneven => {
                let second = self.sketch(&format!("{prefix}_top"), high);
                let ends = [(names[0].clone(), self.plane(&self.from), first), (format!("{}Top", names[0]), self.plane(&self.to), second)];
                let sections = ends.map(|(name, plane, sketch)| LoftSection {
                    sketch: self.b.feature(name, vec![], FeatureKind::Sketch { plane, sketch }),
                    profiles: Profiles::All,
                });
                self.b.feature(&names[1], bodies, FeatureKind::Loft { sections: sections.to_vec(), operation });
                return;
            }
        };
        let plane = Plane::Origin { name: self.axis.plane() };
        let sketch = self.b.feature(&names[0], vec![], FeatureKind::Sketch { plane, sketch: first });
        self.b.feature(&names[1], bodies, FeatureKind::Extrude { sketch, profiles: Profiles::All, extent, operation });
    }

    /// The loop's sketch, dimensioned by parameters that begin with `prefix`.
    fn sketch(&mut self, prefix: &str, (corners, arcs): &Loop) -> Sketch {
        if arcs.iter().any(Option::is_some) {
            return loops_sketch(vec![arc_loop_sketch(self.b, prefix, corners, arcs)]).0;
        }
        let (lens, angle) = dimensioned_polygon_params(self.b, prefix, corners);
        polygons_sketch_dimensioned(std::slice::from_ref(corners), &[lens], &[angle])
    }

    /// The plane square to the axis at the height `at`, an expression, its X and Y those of the axis's
    /// origin plane.
    fn plane(&self, at: &str) -> Plane {
        let up = self.axis.unrotate([0.0, 0.0, 1.0]);
        let origin = up.map(|c| if c.abs() > 0.5 { at.to_owned() } else { "0".to_owned() });
        Plane::Placed { origin, x_dir: self.axis.unrotate([1.0, 0.0, 0.0]), y_dir: self.axis.unrotate([0.0, 1.0, 0.0]) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(half: f64) -> Loop {
        (vec![[-half, -half], [half, -half], [half, half], [-half, half]], vec![None; 4])
    }

    #[test]
    fn tells_how_a_loop_changes() {
        assert_eq!(change(&square(5.0), &square(5.0)), Change::None);
        assert!(matches!(change(&square(5.0), &square(4.0)), Change::Even(out) if (out + 1.0).abs() < 1e-12));
        let mut one_side = square(5.0);
        one_side.0[1][0] = 6.0;
        one_side.0[2][0] = 6.0;
        assert_eq!(change(&square(5.0), &one_side), Change::Uneven);
        let half = |r: f64, cw: bool| (vec![[-r, 0.0], [r, 0.0]], vec![Some(ArcSide { centre: [0.0; 2], r, cw }); 2]);
        assert_eq!(change(&half(3.0, false), &half(4.0, false)), Change::Even(1.0));
        assert_eq!(change(&half(3.0, true), &half(4.0, true)), Change::Even(-1.0));
        let mut aside = half(3.0, false);
        aside.1[0] = Some(ArcSide { centre: [1.0, 0.0], r: 3.0, cw: false });
        assert_eq!(change(&half(3.0, false), &aside), Change::Uneven);
    }

    #[test]
    fn drafts_are_round_numbers_where_they_are() {
        assert_eq!(degrees(2.0, 2.0).to_bits(), 45.0_f64.to_bits());
        assert_eq!(degrees(-10.0 * 3.0_f64.to_radians().tan(), 10.0).to_bits(), (-3.0_f64).to_bits());
        assert!((degrees(1.0, 3.0) - 18.434_948_822_9).abs() < 1e-9);
    }
}
