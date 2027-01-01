//! What is cut into a part in layers other than along its axis (roadmap 11.3): bores and windows
//! across it, bevels, and cones along it such as countersinks.
//!
//! Such a cut changes the section inside a layer, so the plain reader refuses the part. Here the
//! layer is what its sections say together ([`whole_section`]): beside, above or below a cut the
//! layer is whole. The facets that then lie on no wall belong to the cuts. Each connected patch of
//! them is read as one of three shapes ([`FrameCut`]), by the distance of its corners as the walls
//! are, and all cuts together must take out of the layers what the mesh lacks. A patch that is none
//! of them, or that stands out of the layers instead of going into them, refuses the part.
//!
//! A cut is run past the layers' surface where nothing but air follows, so that no face of it
//! coincides with one of theirs: SolidCraft's booleans are least sure there.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::pins::{self, Tip};
use super::rims::{self, Rim};
use super::tapers::Slope;
use super::{
    Corner, MAX_ARC_STEP, MAX_BOW, SLACK, arc_sides, area, band_loops, cleaned, corner_of, distance, loop_sides, max_bow, section,
};
use crate::budget::Budget;
use crate::combined::silhouette::{P2, area2, drop_collinear, segment_distance};
use crate::mesh::{Mesh, Vec3, cross, dot, length, snap_mm, sub};
use crate::plate::geometry::fit_circle;
use crate::recognize::{SideCut, SideShape};
use crate::rim_core::RimBlend;
use crate::stack::Band;

/// At most this many facets: a layer's section is cut from all of them at many heights.
pub(super) const MAX_FACETS: usize = 50_000;

/// At most this many cuts, and corners of one cut's profile.
const MAX_CUTS: usize = 64;
const MAX_NODES: usize = 512;

/// The most heights between leaning facets a layer's section is looked at.
const MAX_HEIGHTS: usize = 8;

/// How close to a level, in millimetres, a section is read besides: under half a micrometre, so
/// that a bevel beginning in the level is where the level has it.
pub(super) const AT_LEVEL: f64 = 2e-4;

/// The narrow flat side at a bore's crown is at most this many times as wide as its neighbours.
const MAX_CROWN: f64 = 2.5;

/// How upright the normal of a facet that makes a level stands (0.5°).
const MIN_FLAT: f64 = 0.999_96;

/// How far off upright a wall's normal's height is at least where the wall leans (1.1°).
pub(super) const MIN_LEAN: f64 = 0.02;

/// A direction this close to X or Y is that axis: the facets are checked against it.
const NEAR_AXIS: f64 = 0.02;

/// The least a bore's wall turns (150°): less of a circle is the rounded side of something else.
const MIN_BORE_TURN: f64 = 150.0 * std::f64::consts::PI / 180.0;

/// How far, in millimetres, a cut is run on into the air, the first that is free.
const RUN_ON: [f64; 3] = [1.0, 0.25, 0.05];

/// Heights a cut's volume is summed over, in each layer.
const SLICES: usize = 48;

/// The sine of the angle below which two cuts run the same way.
const SAME_WAY: f64 = 1e-4;
/// The cosine above which two smooth pieces run the same way (0.25°): each tells its direction by its own facets.
const SAME_RUN: f64 = 1.0 - 1e-5;
/// The most directions a cut of upright faces is tried in.
const MAX_WAYS: usize = 4;
/// The share of the cuts' volume the sum over [`SLICES`] may be off by.
const SLICE_ERROR: f64 = 0.005;

/// A layer: its span and its section's rings, the material on their left, with those at its end where
/// they are others there.
pub(super) struct Layer<'a> {
    pub from: f64,
    pub to: f64,
    pub rings: &'a [Vec<P2>],
    pub top: Option<&'a [Vec<P2>]>,
}

impl Layer<'_> {
    /// Its section at the height `h`.
    fn at(&self, h: f64) -> std::borrow::Cow<'_, [Vec<P2>]> {
        super::tapers::between(self.rings, self.top, (h - self.from) / (self.to - self.from))
    }
}

/// The cuts read, the volume they take out of the layers as meshed, and how far that may be off
/// because the facets on their curved walls are chords.
#[derive(Default)]
pub(super) struct Sides {
    cuts: Vec<(FrameCut, f64)>,
    rims: Vec<Rim>,
    pub volume: f64,
    pub bowed: f64,
    bows: Vec<Bow>,
}

/// One cut in the layers' frame, their axis Z.
#[derive(Debug, Clone)]
enum FrameCut {
    /// A cylinder round the horizontal line through `centre` along `dir`, between `span` along it.
    Bore { centre: Vec3, dir: Vec3, r: f64, span: [f64; 2] },
    /// A cone round the vertical through `centre`, from (height, radius) `low` to `high`.
    Cone { centre: P2, low: [f64; 2], high: [f64; 2] },
    /// `ring`, counter-clockwise as (place across `along`, height), run over `span`, with the `posts`,
    /// counter-clockwise too, left standing in it: what an engraved A or O encloses.
    Prism { along: Along, ring: Vec<P2>, posts: Vec<Vec<P2>>, span: [f64; 2] },
}

/// The horizontal direction a prism runs in.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Along {
    /// Its unit direction.
    dir: P2,
    /// The horizontal unit direction across it its profile is measured in.
    side: P2,
}

impl Along {
    /// X (0) or Y (1), the profile measured along the other.
    fn axis(k: usize) -> Self {
        if k == 0 { Self { dir: [1.0, 0.0], side: [0.0, 1.0] } } else { Self { dir: [0.0, 1.0], side: [1.0, 0.0] } }
    }

    /// `d`: one of the two, or any other horizontal direction.
    fn of(d: Vec3) -> Self {
        (0..2).find(|&k| d[k] > 1.0 - 1e-9).map_or(Self { dir: [d[0], d[1]], side: [-d[1], d[0]] }, Self::axis)
    }

    /// How far `p` lies along it.
    fn t(&self, p: Vec3) -> f64 {
        p[0] * self.dir[0] + p[1] * self.dir[1]
    }

    /// `p` in the profile.
    fn flat(&self, p: Vec3) -> P2 {
        [p[0] * self.side[0] + p[1] * self.side[1], p[2]]
    }

    /// The point `t` along it and `s` across.
    fn at(&self, t: f64, s: f64) -> P2 {
        [t * self.dir[0] + s * self.side[0], t * self.dir[1] + s * self.side[1]]
    }

    /// Whether `t` along and `s` across run the way X and Y do.
    fn turns_left(&self) -> bool {
        self.dir[0] * self.side[1] > self.dir[1] * self.side[0]
    }
}

/// Which facets make a level: those truly flat, unless they are the crown (or the bottom) of a round
/// wall lying across the axis. There a patch of them goes on smoothly into leaning facets along most
/// of its edge and is hardly wider than those are.
pub(super) fn level_facets(mesh: &Mesh, slack: f64) -> Vec<bool> {
    let normals: Vec<Option<Vec3>> = mesh.triangles.iter().map(unit_normal).collect();
    let mut flat: Vec<bool> = mesh
        .triangles
        .iter()
        .zip(&normals)
        .map(|(t, n)| {
            let (lo, hi) = heights_of(t);
            n.is_some_and(|n| n[2].abs() > MIN_FLAT) && hi - lo <= slack
        })
        .collect();
    let at = by_edge(&mesh.triangles);
    let regions =
        patches(&mesh.triangles, &at, |i, j| flat[i] && flat[j] && normals[i].zip(normals[j]).is_some_and(|(n, m)| n[2] * m[2] > 0.0));
    for region in regions {
        if !flat[region[0]] {
            continue;
        }
        // The length of its edge, that where a leaning facet goes on smoothly, and those facets' width
        // summed along it.
        let (mut edge_len, mut smooth, mut beside) = (0.0, 0.0, 0.0);
        let mut size = 0.0;
        for &i in &region {
            let t = &mesh.triangles[i];
            size += area(t);
            for e in 0..3 {
                let (p, q) = (t[e], t[(e + 1) % 3]);
                let len = length(sub(q, p));
                for &j in at.get(&edge(p, q)).into_iter().flatten() {
                    // The facets of one region facing the same way are inside it.
                    let Some((n, m)) = normals[i].zip(normals[j]).filter(|(n, m)| i != j && !(flat[j] && n[2] * m[2] > 0.0)) else {
                        continue;
                    };
                    edge_len += len;
                    if dot(n, m) >= MAX_ARC_STEP.cos() {
                        smooth += len;
                        beside += 2.0 * area(&mesh.triangles[j]);
                    }
                }
            }
        }
        if smooth > edge_len / 2.0 && 2.0 * size / smooth <= MAX_CROWN * beside / smooth {
            for i in region {
                flat[i] = false;
            }
        }
    }
    flat
}

/// The spans along the axis the leaning facets among `walls` cover, merged and in order.
#[derive(Default)]
pub(super) struct Leaning {
    spans: Vec<(f64, f64)>,
    /// Where any of them begins or ends.
    ends: Vec<f64>,
}

impl Leaning {
    pub(super) fn of(walls: &[[Vec3; 3]], slack: f64) -> Self {
        let mut spans: Vec<(f64, f64)> =
            walls.iter().filter(|t| unit_normal(t).is_some_and(|n| n[2].abs() > MIN_LEAN)).map(heights_of).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ends: Vec<f64> = spans.iter().flat_map(|s| [s.0, s.1]).collect();
        ends.sort_by(f64::total_cmp);
        ends.dedup_by(|a, b| *a - *b <= slack);
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (lo, hi) in spans {
            match merged.last_mut() {
                Some(last) if lo <= last.1 + slack => last.1 = last.1.max(hi),
                _ => merged.push((lo, hi)),
            }
        }
        Self { spans: merged, ends }
    }
}

/// The heights of the level rims a leaning wall and an upright one meet in, all the way round: where
/// a drill's tip begins, or a cone under a boss ends. One that parts nothing does no harm: the same
/// section on either side of it stays one layer.
fn rims(mesh: &Mesh, corner: Vec3, slack: f64) -> Vec<f64> {
    let at = by_edge(&mesh.triangles);
    let leans = |i: usize| unit_normal(&mesh.triangles[i]).filter(|n| n[2].abs() < MIN_FLAT);
    // Each corner's neighbours along sharp, level edges.
    let mut next: BTreeMap<Corner, Vec<Corner>> = BTreeMap::new();
    for (&(a, b), facets) in &at {
        let &[i, j] = facets.as_slice() else { continue };
        let level = (f64::from_bits(a[2]) - f64::from_bits(b[2])).abs() <= slack;
        if level
            && let Some((n, m)) = leans(i).zip(leans(j))
            && dot(n, m) < MAX_ARC_STEP.cos()
            && n[2].abs().max(m[2].abs()) > MAX_ARC_STEP.sin()
        {
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        }
    }
    let mut seen: BTreeSet<Corner> = BTreeSet::new();
    let mut heights = Vec::new();
    for &start in next.keys() {
        let mut rim = vec![start];
        let mut k = 0;
        while k < rim.len() {
            let here = rim[k];
            k += 1;
            if seen.insert(here) {
                rim.extend(next[&here].iter().filter(|c| !seen.contains(*c)));
            }
        }
        if rim.len() > 2 && rim.iter().all(|c| next[c].len() == 2) {
            heights.push(f64::from_bits(start[2]) - corner[2]);
        }
    }
    heights
}

/// `levels` and those no flat facet shows: where a slope ends in an upright wall, as a brace under a
/// wall does. Between two heights with no leaning facet the section differs, and the slope between
/// them belongs to the one with more material; or it is the same, with a ridge between them.
pub(super) fn with_hidden(mesh: &Mesh, corner: Vec3, levels: &[f64], leaning: &Leaning, tol: f64) -> Vec<f64> {
    let mut out = vec![levels[0]];
    let size = |h: f64| {
        band_loops(mesh, corner, h, tol)
            .map(|rings| (rings.iter().map(|r| area2(r) / 2.0).sum::<f64>(), rings.iter().map(|r| around(r)).sum::<f64>()))
    };
    let edge = SLACK * tol;
    let rims = if leaning.spans.is_empty() { Vec::new() } else { rims(mesh, corner, edge) };
    for w in levels.windows(2) {
        let (from, to) = (w[0], w[1]);
        let at = AT_LEVEL.min((to - from) / 16.0);
        let mut between: Vec<f64> = rims.iter().copied().filter(|h| *h > from + edge && *h < to - edge).collect();
        let spans: Vec<(f64, f64)> =
            leaning.spans.iter().copied().filter(|s| s.1 > from + edge && s.0 < to - edge).take(MAX_HEIGHTS).collect();
        if !spans.is_empty() {
            // Heights with upright walls only, each with where it begins and ends.
            let mut free = vec![(from, from + at, from)];
            let mut above = from;
            for s in &spans {
                if s.0 > above + edge {
                    free.push((above, f64::midpoint(above, s.0), s.0));
                }
                above = above.max(s.1);
            }
            if to > above + edge {
                free.push((above, f64::midpoint(above, to), to));
            }
            free.push((to, to - at, to));
            let sizes: Vec<Option<(f64, f64)>> = free.iter().map(|f| size(f.1)).collect();
            for (f, s) in free.windows(2).zip(sizes.windows(2)) {
                let (Some(low), Some(high)) = (s[0], s[1]) else { continue };
                let off = edge * low.1.max(high.1);
                let level = if low.0 > high.0 { f[1].0 } else { f[0].2 };
                let inside = |level: f64| level > from + edge && level < to - edge;
                if (low.0 - high.0).abs() > off {
                    between.extend(Some(level).filter(|l| inside(*l)));
                } else if size(f64::midpoint(f[0].2, f[1].0)).is_some_and(|s| s.0 > low.0.max(high.0) + off) {
                    // A ridge stands out there, a layer of its own.
                    between.extend([f[0].2, f[1].0].into_iter().filter(|l| inside(*l)));
                }
            }
        }
        between.sort_by(f64::total_cmp);
        between.dedup_by(|a, b| *a - *b <= edge);
        out.extend(between.into_iter().map(snap_mm));
        out.push(to);
    }
    out
}

/// The whole section between the levels `span`, what the part has at any height of it: read next to
/// either level, in the middle and between the `leaning` heights where cuts begin and end. Mostly
/// that is the section with the most material, of readings as good as the same the one with the
/// fewest sides; where another height has more elsewhere, that is added ([`completed`]).
pub(super) fn whole_section(mesh: &Mesh, corner: Vec3, span: [f64; 2], leaning: &Leaning, tol: f64) -> Option<Vec<Vec<P2>>> {
    let mut found: Vec<(f64, f64, usize, Vec<Vec<P2>>)> = Vec::new();
    for h in heights_between(span, leaning, tol) {
        let Some(rings) = band_loops(mesh, corner, h, tol) else { continue };
        let around: f64 = rings.iter().map(|r| around(r)).sum();
        found.push((size_of(&rings), around, loop_sides(&rings, tol), rings));
    }
    let (most, around) = found.iter().map(|f| (f.0, f.1)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    let same = |f: &(f64, f64, usize, Vec<Vec<P2>>)| f.0 >= most - tol * around;
    let best = (0..found.len()).filter(|&i| same(&found[i])).min_by(|&i, &j| {
        let (a, b) = (&found[i], &found[j]);
        a.2.cmp(&b.2).then(b.0.total_cmp(&a.0))
    })?;
    let mut whole = found.swap_remove(best).3;
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (.., rings) in found {
        whole = completed(whole, &rings, tol)?;
    }
    Some(whole)
}

/// The heights the section between two levels is looked at.
fn heights_between([from, to]: [f64; 2], leaning: &Leaning, tol: f64) -> Vec<f64> {
    let tall = to - from;
    let (near, at) = (tol.min(tall / 8.0), AT_LEVEL.min(tall / 16.0));
    let mut heights = vec![from + near, to - near, from + tall * 0.487, from + at, to - at];
    let mut stops = vec![from];
    stops.extend(leaning.ends.iter().filter(|h| **h > from + near && **h < to - near));
    stops.push(to);
    let mut gaps: Vec<(f64, f64)> = stops.windows(2).map(|w| (w[1] - w[0], f64::midpoint(w[0], w[1]))).collect();
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    heights.extend(gaps.iter().take(MAX_HEIGHTS).map(|g| g.1));
    heights
}

/// `whole` with what `other` has beside it. An outline of `other` that holds those of `whole` it
/// meets takes their place as it was read; else the two are united. What a curved wall read at
/// another height is off by its chords is no more material.
fn completed(whole: Vec<Vec<P2>>, other: &[Vec<P2>], tol: f64) -> Option<Vec<Vec<P2>>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::core::overlay_rule::OverlayRule;
    use i_overlay::float::single::SingleFloatOverlay;
    let more = |a: &[Vec<P2>], b: &[Vec<P2>]| {
        let shapes: Vec<Vec<Vec<P2>>> = a.to_vec().overlay(&b.to_vec(), OverlayRule::Difference, FillRule::EvenOdd);
        shapes.iter().any(|shape| {
            let size: f64 = shape.iter().enumerate().map(|(k, r)| area2(r).abs() / if k == 0 { 2.0 } else { -2.0 }).sum();
            let around: f64 = shape.iter().map(|r| around(r)).sum();
            // Wide for its length; or deep somewhere, as a strip is that trails hairs along the walls both
            // have.
            let deep = |p: &P2| {
                b.iter()
                    .flat_map(|r| (0..r.len()).map(move |i| segment_distance(*p, r[i], r[(i + 1) % r.len()])))
                    .all(|off| off > SLACK * tol + MAX_BOW)
            };
            size > (SLACK * tol + MAX_BOW / 2.0) * around || size > SLACK * tol * around && shape.iter().flatten().any(deep)
        })
    };
    if !more(other, &whole) {
        return Some(whole);
    }
    let mut parts = pieces_of(whole);
    for piece in pieces_of(other.to_vec()) {
        let (met, apart): (Vec<_>, Vec<_>) = parts.into_iter().partition(|part| {
            let shared: Vec<Vec<Vec<P2>>> = piece.overlay(part, OverlayRule::Intersect, FillRule::EvenOdd);
            !shared.is_empty()
        });
        parts = apart;
        let met: Vec<Vec<P2>> = met.into_iter().flatten().collect();
        if met.is_empty() || !more(&met, &piece) {
            parts.push(piece);
        } else if more(&piece, &met) {
            let united: Vec<Vec<Vec<P2>>> = met.overlay(&piece, OverlayRule::Union, FillRule::EvenOdd);
            for shape in united {
                let rings = shape.into_iter().enumerate().map(|(k, mut ring)| {
                    if (area2(&ring) > 0.0) != (k == 0) {
                        ring.reverse();
                    }
                    ring
                });
                // Along the walls both have, the two readings are a hair apart.
                let clean = cleaned(rings.collect(), tol)?;
                parts.push(clean);
            }
        } else {
            parts.extend(pieces_of(met));
        }
    }
    Some(parts.into_iter().flatten().collect())
}

/// The outlines of a section, each with the openings in it.
fn pieces_of(rings: Vec<Vec<P2>>) -> Vec<Vec<Vec<P2>>> {
    let (outer, openings): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| area2(r) > 0.0);
    let mut pieces: Vec<Vec<Vec<P2>>> = outer.into_iter().map(|r| vec![r]).collect();
    for opening in openings {
        // The smallest outline round it: an island may lie in an opening of a larger one.
        let at = opening[0];
        let round = pieces.iter_mut().filter(|p| holds(&p[0], at)).min_by(|a, b| area2(&a[0]).total_cmp(&area2(&b[0])));
        if let Some(piece) = round {
            piece.push(opening);
        }
    }
    pieces
}

/// Whether `ring` runs round `p`.
pub(super) fn holds(ring: &[P2], p: P2) -> bool {
    (0..ring.len())
        .map(|i| (ring[i], ring[(i + 1) % ring.len()]))
        .filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
        .count()
        % 2
        == 1
}

/// The area inside `rings`.
fn size_of(rings: &[Vec<P2>]) -> f64 {
    rings.iter().map(|r| area2(r) / 2.0).sum()
}

/// What the facets of a curved wall leave out of it: the heights they lie between and the volume.
pub(super) struct Bow {
    pub span: (f64, f64),
    pub volume: f64,
}

impl Bow {
    /// The most of it at the height `h`: a facet is widest at one of its corners.
    fn at(&self, h: f64) -> f64 {
        if self.span.0 <= h && h <= self.span.1 { 2.0 * self.volume / (self.span.1 - self.span.0).max(f64::EPSILON) } else { 0.0 }
    }
}

/// Reads `aside`, the facets on none of the walls of `layers`, as cuts into them; `None` when some
/// patch of them is no cut this reader knows. Those patches are left in `left` if all of them are walls
/// between level rims. With `walls`, the facets that lean but lie on a wall, the rounds and
/// chamfers along the layers' edges are read too ([`rims`]). With `apart_too` a patch may be several
/// cuts that run into one another ([`run_together`]).
pub(super) fn read(
    aside: &[[Vec3; 3]],
    walls: Option<&[[Vec3; 3]]>,
    layers: &[Layer],
    apart_too: bool,
    left: &mut Vec<Slope>,
    tol: f64,
    budget: &Budget,
) -> Option<Sides> {
    let needle: Vec<bool> = aside.iter().map(|t| is_needle(t, tol)).collect();
    let at = by_edge(aside);
    let together = patches(aside, &at, |_, _| true);
    if together.len() > MAX_CUTS + needle.iter().filter(|n| **n).count() {
        return None;
    }
    let cut_of = |facets: &[[Vec3; 3]]| cone(facets, tol).or_else(|| bore(facets, tol)).or_else(|| prism(facets, layers, tol));
    // A patch as a cut, or else as what of it is rims and what is not.
    let read = |patch: &[usize]| {
        let facets: Vec<[Vec3; 3]> = patch.iter().filter(|&&i| !needle[i]).map(|&i| aside[i]).collect();
        let Some(walls) = walls else { return (cut_of(&facets), None) };
        // A band all along an edge is a rim, though the piece at one straight side may pass for a cut.
        let along = rims::take(&facets, layers, tol);
        let rim = along.1.is_empty() && !along.0.is_empty() && cone(&facets, tol).is_none();
        if rim {
            return (None, Some(along));
        }
        // The first facets of a cut's round may have been taken for the wall it begins at.
        (cut_of(&facets).or_else(|| cut_of(&grown(&facets, walls)?)), Some(along))
    };
    let mut rims = Vec::new();
    let mut found: Vec<(FrameCut, f64)> = Vec::new();
    let mut apart = None;
    for patch in together.iter().filter(|p| p.iter().any(|&i| !needle[i])) {
        if budget.cancelled() {
            return None;
        }
        // A step of micrometres an export leaves in a wall between two levels is no cut.
        let (low, high) = extent(patch.iter().flat_map(|&i| aside[i]).map(|p| p[2]));
        if high - low <= SLACK * tol {
            continue;
        }
        let (cut, mut along) = read(patch);
        if let Some(cut) = cut {
            found.push(cut);
            continue;
        }
        // A needle is no part of a face, yet it may be all that holds one together, or the only
        // thing two cuts share.
        let apart = apart.get_or_insert_with(|| patches(aside, &at, |i, j| !needle[i] && !needle[j]));
        let mut held = vec![false; aside.len()];
        for &i in patch {
            held[i] = true;
        }
        let parts: Vec<&Vec<usize>> = apart.iter().filter(|p| held[p[0]] && !needle[p[0]]).collect();
        let whole = [patch];
        for part in if parts.len() < 2 { whole.to_vec() } else { parts } {
            if part.len() < patch.len() {
                let (cut, part_along) = read(part);
                if let Some(cut) = cut {
                    found.push(cut);
                    continue;
                }
                along = part_along;
            }
            let facets: Vec<[Vec3; 3]> = part.iter().map(|&i| aside[i]).collect();
            let (low, high) = extent(facets.iter().flatten().map(|p| p[2]));
            if part.len() < patch.len() && high - low <= SLACK * tol {
                continue;
            }
            if let Some((along, rest)) = along.take()
                && !along.is_empty()
                && let Some(others) = beside_rims(&rest, cut_of)
            {
                rims.extend(along);
                found.extend(others);
                continue;
            }
            if let Some(cuts) = round_one_floor(&facets, tol, cut_of) {
                found.extend(cuts);
                continue;
            }
            if apart_too && let Some(cuts) = run_together(&facets, tol, cut_of) {
                found.extend(cuts);
                continue;
            }
            let Some(slope) = Slope::of(&facets, tol) else {
                left.clear();
                return None;
            };
            left.push(slope);
        }
    }
    if !left.is_empty() {
        return None;
    }
    let mut rims = Rim::joined(rims, SLACK * tol);
    for rim in &mut rims {
        rim.claim(walls.unwrap_or_default(), layers, tol);
    }
    if found.len() > MAX_CUTS {
        return None;
    }
    let bows: Vec<Bow> = found.iter().map(|(cut, bow)| Bow { span: cut.heights(), volume: *bow }).collect();
    let cuts: Vec<FrameCut> = found.into_iter().map(|f| f.0).collect();
    // What each takes out, less what two of them share.
    let volumes: Vec<f64> = cuts.iter().map(|c| taken(&[c], layers)).collect();
    let mut volume: f64 = volumes.iter().sum();
    for (i, a) in cuts.iter().enumerate() {
        volume -= cuts[i + 1..].iter().map(|b| taken(&[a, b], layers)).sum::<f64>();
    }
    let all: f64 = volumes.iter().sum();
    let rounded: f64 = rims.iter().map(|r| r.volume(layers)).sum();
    // The share of the volume each stands for, so that they add up to what all take out.
    let share = if all > 0.0 { volume / all } else { 0.0 };
    let cuts: Vec<(FrameCut, f64)> = cuts.into_iter().zip(volumes).map(|(c, v)| (run_on(c, layers, tol), v * share)).collect();
    Some(Sides { cuts, rims, volume: volume + rounded, bowed: bows.iter().map(|b| b.volume).sum::<f64>() + SLICE_ERROR * all, bows })
}

impl Sides {
    /// Whether the layers less the cuts have as much material at each height as `mesh` has. The
    /// volume alone would let a small cut pass that is not the one there. `bows` are those of
    /// the layers' own walls.
    pub(super) fn agree(&self, mesh: &Mesh, corner: Vec3, layers: &[Layer], leaning: &Leaning, bows: &[Bow], tol: f64) -> bool {
        layers.iter().all(|layer| {
            // Next to a level a step of micrometres may still hold, see [`read`].
            let near = (SLACK * tol).min((layer.to - layer.from) / 4.0);
            let clear = |h: &f64| *h >= layer.from + near && *h <= layer.to - near;
            heights_between([layer.from, layer.to], leaning, tol).into_iter().skip(2).filter(clear).all(|h| {
                let Some(rings) = section(mesh, corner, h) else { return true };
                let whole = layer.at(h);
                let mut left = size_of(&whole);
                let mut off = SLACK * tol * rings.iter().map(|r| around(r)).sum::<f64>();
                off += bows.iter().chain(&self.bows).map(|b| b.at(h)).sum::<f64>();
                let here: Vec<&FrameCut> =
                    self.cuts.iter().map(|c| &c.0).filter(|c| (c.heights().0..=c.heights().1).contains(&h)).collect();
                for (i, cut) in here.iter().enumerate() {
                    let pieces = cut.section(h);
                    left -= pieces.iter().map(|p| shared(&whole, p)).sum::<f64>();
                    off += cut.unsure(h);
                    // What two take out together counts once.
                    for other in &here[i + 1..] {
                        let with = other.section(h);
                        let both = pieces.iter().flat_map(|a| with.iter().map(|b| clipped(a, b))).filter(|p| p.len() >= 3);
                        left += both.map(|p| shared(&whole, &p)).sum::<f64>();
                    }
                }
                left -= self.rims.iter().map(|r| r.section(h, layers)).sum::<f64>();
                (left - size_of(&rings)).abs() <= off
            })
        })
    }

    /// Moves the sides of `rings`, a layer's between the heights `from` and `to`, that a cut takes away
    /// out into what it takes. The layer reaches just as far as the mesh does there, so to a chord of the
    /// cut's round wall, a hair inside the arc that is written: left there it would end that wall in a
    /// sliver of a face.
    pub(super) fn free_sides(&mut self, rings: &mut [Vec<P2>], from: f64, to: f64, slack: f64) {
        let tall = to - from;
        for k in 0..rings.len() {
            let n = rings[k].len();
            for i in 0..n {
                let at = |j: usize| rings[k][(i + n + j - 1) % n];
                let [before, a, b, after] = [at(0), at(1), at(2), at(3)];
                let long = distance(a, b);
                if n < 4 || long <= slack {
                    continue;
                }
                let out = [(b[1] - a[1]) / long, (a[0] - b[0]) / long];
                // The sides next to it lead straight out or in, and far enough.
                let square = |from: P2, to: P2, m: f64| {
                    let run = (to[0] - from[0]) * out[0] + (to[1] - from[1]) * out[1];
                    (run.abs() - distance(from, to)).abs() <= slack && (run > 0.0 || -run > 2.0 * m)
                };
                // Of the material that would stand beside it from `near` to `far` out, the share `cut` takes.
                let strip = |near: f64, far: f64| {
                    let on = |p: P2, m: f64| [p[0] + out[0] * m, p[1] + out[1] * m];
                    vec![vec![on(a, near), on(a, far), on(b, far), on(b, near)]]
                };
                let share = |cut: &FrameCut, near: f64, far: f64| {
                    let rings = strip(near, far);
                    taken(&[cut], &[Layer { from, to, rings: &rings, top: None }]) / ((far - near) * long * tall)
                };
                let reaches = |m: &f64| *m > MAX_BOW && square(before, a, *m) && square(after, b, *m);
                let found = RUN_ON.into_iter().filter(reaches).find_map(|m| {
                    let room: f64 = strip(0.0, m).iter().map(|s| shared(rings, s)).sum();
                    // Only next to the side may the cut's round wall leave a film for the layer to fill, and
                    // the side may not end where the cut does.
                    let takes = |cut: &FrameCut| {
                        share(cut, MAX_BOW, m + MAX_BOW) > 1.0 - 1e-6 && share(cut, 0.0, MAX_BOW) > 0.5 && share(cut, -m, 0.0) > 0.5
                    };
                    (room <= slack * long).then(|| self.cuts.iter().position(|(c, _)| takes(c)))?.map(|cut| (cut, m))
                });
                if let Some((cut, m)) = found {
                    for j in [i, (i + 1) % n] {
                        rings[k][j] = [rings[k][j][0] + out[0] * m, rings[k][j][1] + out[1] * m];
                    }
                    self.cuts[cut].1 += m * long * tall;
                }
            }
        }
    }

    /// The rims as the design writes them, in the layers' frame.
    pub(super) fn blends(&self, layers: &[Layer], tol: f64) -> Option<Vec<RimBlend>> {
        let cuts = |h: f64| -> Vec<Vec<P2>> {
            let here = self.cuts.iter().map(|c| &c.0).filter(|c| (c.heights().0..=c.heights().1).contains(&h));
            here.flat_map(|c| c.section(h)).collect()
        };
        self.rims.iter().map(|rim| rim.written(layers, &cuts, tol)).collect()
    }

    /// The cuts as the design writes them, a cone round the bore it opens where that is one of
    /// `centres`: read apart, the two are a hair off each other.
    pub(super) fn written(self, centres: &[P2], tol: f64) -> Vec<SideCut> {
        let write = |(mut cut, volume): (FrameCut, f64)| {
            if let FrameCut::Cone { centre, .. } = &mut cut
                && let Some(bore) = centres.iter().find(|c| distance(**c, *centre) <= SLACK * tol)
            {
                *centre = *bore;
            }
            SideCut { shape: cut.shape(tol), volume }
        };
        self.cuts.into_iter().map(write).collect()
    }
}

/// Gives the walls of slanted prisms and the outlines' walls along and across them the very same
/// places. Rounded to micrometres one by one, a cut would end a fraction of one beside the edge it
/// starts at and one wall would lie in several planes from layer to layer, and SolidCraft can
/// neither keep them apart nor make them one. Along X and Y the rounding does that. Returns those
/// walls, each as two points on it.
pub(super) fn align(bands: &mut [Band], sides: &mut [SideCut], slack: f64) -> Vec<(P2, P2)> {
    // The directions, and per direction the places across it, each as first met.
    let mut known: Vec<(Along, Vec<f64>, [f64; 2])> = Vec::new();
    for cut in sides {
        let SideShape::Prism { dir, side, outline, posts, span, .. } = &mut cut.shape else { continue };
        if dir.contains(&0.0) {
            continue;
        }
        let own = Along { dir: *dir, side: *side };
        let same = |a: &Along| (a.dir[0] * dir[1] - a.dir[1] * dir[0]).abs() <= SAME_WAY && a.dir[0] * dir[0] + a.dir[1] * dir[1] > 0.0;
        let k = known.iter().position(|(a, ..)| same(a)).unwrap_or_else(|| {
            known.push((own, Vec::new(), *span));
            known.len() - 1
        });
        let (along, places, reach) = &mut known[k];
        // Turned to the shared direction about the middle of the cut.
        let middle = f64::midpoint(span[0], span[1]);
        for p in outline.iter_mut().chain(posts.iter_mut().flat_map(|(corners, _)| corners)) {
            let at = own.at(middle, p[0]);
            let place = along.flat([at[0], at[1], 0.0])[0];
            p[0] = places.iter().copied().find(|q| (q - place).abs() <= slack).unwrap_or_else(|| {
                places.push(place);
                place
            });
        }
        (*dir, *side) = (along.dir, along.side);
        *reach = [reach[0].min(span[0]), reach[1].max(span[1])];
    }
    let mut shared_walls = Vec::new();
    for (along, across, reach) in &mut known {
        let mut loops: Vec<&mut Vec<P2>> =
            bands.iter_mut().flat_map(|b| std::iter::once(&mut b.outline).chain(&mut b.islands).chain(&mut b.cutouts)).collect();
        let flat = |p: P2| [along.t([p[0], p[1], 0.0]), along.flat([p[0], p[1], 0.0])[0]];
        // The walls along and across the cuts: their places in either direction.
        let mut places = [Vec::new(), std::mem::take(across)];
        for ring in &loops {
            for i in 0..ring.len() {
                let (a, b) = (flat(ring[i]), flat(ring[(i + 1) % ring.len()]));
                for k in 0..2 {
                    let wall = (a[k] - b[k]).abs() <= slack && (a[1 - k] - b[1 - k]).abs() > 2.0 * slack;
                    if wall && !places[k].iter().any(|q| (q - a[k]).abs() <= slack) {
                        places[k].push(a[k]);
                    }
                }
            }
        }
        for p in loops.iter_mut().flat_map(|ring| ring.iter_mut()) {
            let at = flat(*p);
            if at[0] < reach[0] - slack || at[0] > reach[1] + slack {
                continue;
            }
            let shared = [0, 1].map(|k| places[k].iter().copied().find(|q| (q - at[k]).abs() <= slack));
            if shared != [None; 2] {
                *p = along.at(shared[0].unwrap_or(at[0]), shared[1].unwrap_or(at[1]));
            }
        }
        shared_walls.extend(places[0].iter().map(|&t| (along.at(t, 0.0), along.at(t, 1.0))));
        shared_walls.extend(places[1].iter().map(|&flat| (along.at(0.0, flat), along.at(1.0, flat))));
    }
    shared_walls
}

/// A cone round a vertical, its wall facing it; with the volume its facets may miss of it. Its wide
/// end is a circle in one plane. The narrow one may meet a bore meshed with other corners: those lie
/// on the cone's chords, inside it.
fn cone(facets: &[[Vec3; 3]], tol: f64) -> Option<(FrameCut, f64)> {
    let slack = SLACK * tol;
    let (lo, hi) = extent(facets.iter().flatten().map(|p| p[2]));
    let tall = hi - lo;
    if tall <= slack {
        return None;
    }
    let circles = [lo, hi].map(|h| {
        let mut ring: Vec<P2> = facets.iter().flatten().filter(|p| (p[2] - h).abs() <= slack).map(|p| [p[0], p[1]]).collect();
        ring.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        ring.dedup();
        let (centre, r) = if ring.len() >= 6 { fit_circle(&ring)? } else { return None };
        ring.iter().all(|p| (distance(*p, centre) - r).abs() <= slack).then_some((centre, r))
    });
    let up = circles[1].map_or(0.0, |c| c.1) > circles[0].map_or(0.0, |c| c.1);
    let (centre, wide) = circles[usize::from(up)]?;
    let depth = |p: Vec3| if up { hi - p[2] } else { p[2] - lo };
    // Every corner lies on the cone or inside it, so the widest reading is the cone.
    let narrowing = facets
        .iter()
        .flatten()
        .filter(|p| depth(**p) > tall / 4.0)
        .map(|p| (wide - distance([p[0], p[1]], centre)) / depth(*p))
        .fold(f64::INFINITY, f64::min);
    if narrowing * tall <= slack {
        return None;
    }
    let at = |p: Vec3| wide - narrowing * depth(p);
    let inside = |p: Vec3| at(p) - distance([p[0], p[1]], centre);
    let mut bowed = 0.0;
    for t in facets {
        if samples(t).into_iter().any(|p| inside(p) < -slack || inside(p) > slack + max_bow(at(p).max(0.0))) {
            return None;
        }
        let (m, n) = (middle(t), cross(sub(t[1], t[0]), sub(t[2], t[0])));
        if n[0] * (m[0] - centre[0]) + n[1] * (m[1] - centre[1]) > 0.0 {
            return None;
        }
        bowed += inside(m).max(0.0) * area(t);
    }
    let narrow = wide - narrowing * tall;
    let narrow = if narrow <= slack { 0.0 } else { narrow };
    let (low, high) = if up { ([lo, narrow], [hi, wide]) } else { ([lo, wide], [hi, narrow]) };
    Some((FrameCut::Cone { centre, low, high }, bowed))
}

/// The horizontal direction the leaning walls of `facets` run along: the one their normals are
/// squarest to, all together, as each small one alone is off by what its corners are rounded.
fn direction(facets: &[[Vec3; 3]]) -> Option<Vec3> {
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for t in facets {
        let Some(n) = unit_normal(t).filter(|n| n[2].abs() > MIN_LEAN) else { continue };
        let a = area(t);
        xx += a * n[0] * n[0];
        xy += a * n[0] * n[1];
        yy += a * n[1] * n[1];
    }
    if xx + yy <= 0.0 {
        return None;
    }
    // The normals' main direction, and the one square to it.
    let main = (2.0 * xy).atan2(xx - yy) / 2.0;
    let d = [-main.sin(), main.cos(), 0.0];
    for k in 0..2 {
        if d[1 - k].abs() < NEAR_AXIS {
            let mut axis = [0.0; 3];
            axis[k] = 1.0;
            return Some(axis);
        }
    }
    Some(d)
}

/// `facets` as a shape run along the horizontal `d`: its walls and its span along `d`, without the
/// faces square to `d` at the span's ends. A facet on a round wall may have its corners at three
/// places round it and lean to `d`, so whether the walls run along `d` is told by their corners
/// lying on one profile, not by their normals.
fn run_along(facets: &[[Vec3; 3]], d: Vec3, slack: f64) -> Option<(Vec<&[Vec3; 3]>, [f64; 2])> {
    let (lo, hi) = extent(facets.iter().flatten().map(|p| dot(*p, d)));
    let at_end = |t: &[Vec3; 3]| [lo, hi].iter().any(|end| t.iter().all(|p| (dot(*p, d) - end).abs() <= slack));
    let walls: Vec<&[Vec3; 3]> = facets.iter().filter(|t| !at_end(t)).collect();
    (!walls.is_empty() && hi - lo > slack).then_some((walls, [lo, hi]))
}

/// A round bore across the axis, its wall facing its middle, all round it or most of the way. Its
/// facets may run any way over the wall, so it is their corners that count, not their normals.
fn bore(facets: &[[Vec3; 3]], tol: f64) -> Option<(FrameCut, f64)> {
    let slack = SLACK * tol;
    let d = direction(facets)?;
    let (lo, hi) = extent(facets.iter().flatten().map(|p| dot(*p, d)));
    let at_end = |t: &[Vec3; 3]| [lo, hi].iter().any(|end| t.iter().all(|p| (dot(*p, d) - end).abs() <= slack));
    let walls: Vec<&[Vec3; 3]> = facets.iter().filter(|t| !at_end(t)).collect();
    if walls.is_empty() || hi - lo <= slack {
        return None;
    }
    let side = [-d[1], d[0]];
    let flat = |p: Vec3| [p[0] * side[0] + p[1] * side[1], p[2]];
    let mut ring: Vec<P2> = walls.iter().flat_map(|t| t.map(flat)).collect();
    ring.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    ring.dedup_by(|a, b| distance(*a, *b) <= tol / 2.0);
    if ring.len() < 6 {
        return None;
    }
    let (centre, r) = fit_circle(&ring)?;
    if ring.iter().any(|p| (distance(*p, centre) - r).abs() > slack) {
        return None;
    }
    let (mut turns, mut bowed) = (Vec::with_capacity(walls.len()), 0.0);
    for t in &walls {
        let (m, n) = (flat(middle(t)), flat(unit_normal(t)?));
        if n[0] * (m[0] - centre[0]) + n[1] * (m[1] - centre[1]) >= 0.0 {
            return None;
        }
        let bow = r - distance(m, centre);
        if samples(t).into_iter().any(|p| r - distance(flat(p), centre) > slack + max_bow(r)) {
            return None;
        }
        turns.push(n[1].atan2(n[0]));
        bowed += bow.max(0.0) * area(t);
    }
    turns.sort_by(f64::total_cmp);
    let mut gaps: Vec<f64> = turns.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.push(turns[0] + std::f64::consts::TAU - turns[turns.len() - 1]);
    gaps.sort_by(|a, b| b.total_cmp(a));
    // One gap may be wide, where the bore is open to a side; the others are its facets' steps.
    if gaps.get(1).is_none_or(|g| *g > 1.02 * MAX_ARC_STEP) || std::f64::consts::TAU - gaps[0] < MIN_BORE_TURN {
        return None;
    }
    let centre = [centre[0] * side[0], centre[0] * side[1], centre[1]];
    Some((FrameCut::Bore { centre, dir: d, r, span: [lo, hi] }, bowed))
}

/// Any other shape run in one horizontal direction: a window, a slot or a bevel. Where its walls leave its profile
/// open, it is closed along the layers' surface, square to it.
fn prism(facets: &[[Vec3; 3]], layers: &[Layer], tol: f64) -> Option<(FrameCut, f64)> {
    if let Some(d) = direction(facets) {
        return prism_along(facets, d, layers, tol);
    }
    // Only upright faces: its level ones are levels of the layers. It runs square to one of its faces.
    let mut ways: Vec<Vec3> = Vec::new();
    for n in facets.iter().filter_map(unit_normal) {
        let d = (0..2).find(|&k| n[1 - k].abs() < NEAR_AXIS).map_or([n[0], n[1], 0.0], |k| [0, 1, 2].map(|i| f64::from(u8::from(i == k))));
        if ways.len() < MAX_WAYS && ways.iter().all(|w| dot(*w, d).abs() < SAME_RUN) {
            ways.push(d);
        }
    }
    ways.into_iter().find_map(|d| prism_along(facets, d, layers, tol))
}

/// [`prism`] run along `d`.
fn prism_along(facets: &[[Vec3; 3]], d: Vec3, layers: &[Layer], tol: f64) -> Option<(FrameCut, f64)> {
    let slack = SLACK * tol;
    let along = Along::of(d);
    let (walls, span) = run_along(facets, d, slack)?;
    let flat = |p: Vec3| along.flat(p);
    let ends = || span.iter().map(|end| rim_pieces(&walls, |p| (along.t(p) - end).abs() <= slack, flat));
    let Some((path, closed)) = pieces_of_profile(&walls, flat)
        .and_then(|pieces| in_a_row(&pieces, slack))
        .or_else(|| ends().find_map(|pieces| in_a_row(&pieces?, slack)))
    else {
        // Several rings, the cut's own and those of the posts in it, or a ring without its level sides.
        let pieces = ends().flatten();
        return pieces.into_iter().find_map(|pieces| around_posts(&walls, &rings_of(&pieces, slack)?, along, span, tol));
    };
    // Seen along them the walls may be chords of a profile with other corners at its far end.
    let mut bowed = 0.0;
    for t in &walls {
        let off = samples(t).into_iter().map(|p| off_line(flat(p), &path, closed)).fold(0.0, f64::max);
        if off > slack + MAX_BOW {
            return None;
        }
        bowed += off * area(t);
    }
    if closed {
        let ring = drop_collinear(&path, tol / 2.0);
        return (ring.len() >= 3 && area2(&ring) > 0.0).then_some((FrameCut::Prism { along, ring, posts: Vec::new(), span }, bowed));
    }
    let (first, last) = (path[0], path[path.len() - 1]);
    // Straight across where both ends are on one level or one wall, else round the corner.
    let corners: Vec<Option<P2>> = if (0..2).any(|k| (first[k] - last[k]).abs() <= slack) {
        vec![None]
    } else {
        vec![Some([first[0], last[1]]), Some([last[0], first[1]])]
    };
    let mut rings: Vec<(f64, Vec<P2>, Vec<P2>)> = corners
        .into_iter()
        .filter_map(|corner| {
            let mut ring = path.clone();
            ring.extend(corner);
            let closing: Vec<P2> = std::iter::once(last).chain(corner).chain([first]).collect();
            (area2(&ring) > 0.0 && simple(&ring)).then(|| (area2(&ring), ring, closing))
        })
        .collect();
    rings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (_, ring, closing) = rings.into_iter().next()?;
    // Each closing side run on into the air beyond it.
    let runs: Vec<P2> = closing.windows(2).map(|w| outward(w[0], w[1], along, span, layers, slack)).collect();
    let mut pushed = path;
    for (i, p) in closing.iter().enumerate() {
        let shift =
            [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|k| runs.get(k)).fold([0.0; 2], |s, r| [s[0] + r[0], s[1] + r[1]]);
        if distance(shift, [0.0; 2]) > 0.0 || (i > 0 && i + 1 < closing.len()) {
            pushed.push([p[0] + shift[0], p[1] + shift[1]]);
        }
    }
    let of = |ring: &[P2]| FrameCut::Prism { along, ring: drop_collinear(ring, tol / 2.0), posts: Vec::new(), span };
    let (tight, wide) = (of(&ring), of(&pushed));
    let more = taken(&[&wide], layers) - taken(&[&tight], layers);
    // What [`outward`] lets lie before the air; [`Sides::agree`] checks what is written.
    let film = MAX_BOW * closing.windows(2).map(|w| distance(w[0], w[1])).sum::<f64>() * (span[1] - span[0]);
    let free = simple(&pushed) && more.abs() <= SLICE_ERROR * taken(&[&tight], layers) + film;
    Some((if free { wide } else { tight }, bowed))
}

/// How far the side `a`–`b` of a counter-clockwise profile may move out of it through air only. Up to
/// [`MAX_BOW`] of material may lie before the air: a facet that close to the wall the side lies on
/// counts as the wall's, and the profile ends short of it. Left standing it would be a sheet of its own.
fn outward(a: P2, b: P2, along: Along, span: [f64; 2], layers: &[Layer], slack: f64) -> P2 {
    let len = distance(a, b);
    if len <= slack {
        return [0.0; 2];
    }
    let n = [(b[1] - a[1]) / len, (a[0] - b[0]) / len];
    let air = |from: f64, to: f64| {
        let at = |p: P2, m: f64| [p[0] + n[0] * m, p[1] + n[1] * m];
        let ring = vec![at(a, from), at(a, to), at(b, to), at(b, from)];
        taken(&[&FrameCut::Prism { along, ring, posts: Vec::new(), span }], layers) <= slack * (to - from) * (span[1] - span[0]).max(len)
    };
    let free = RUN_ON.into_iter().find(|&m| air(0.0, m) || (m > 2.0 * MAX_BOW && air(MAX_BOW + slack, m)));
    free.map_or([0.0; 2], |m| [n[0] * m, n[1] * m])
}

/// The profile of `walls` seen along them, in pieces: each from corner to corner with the direction of
/// the open space beside it.
fn pieces_of_profile(walls: &[&[Vec3; 3]], flat: impl Fn(Vec3) -> P2) -> Option<Vec<Piece>> {
    let mut pieces = Vec::with_capacity(walls.len());
    for t in walls {
        let p = t.map(&flat);
        // The two corners farthest apart; the third lies between them.
        let (a, b) =
            [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])].into_iter().max_by(|x, y| distance(x.0, x.1).total_cmp(&distance(y.0, y.1)))?;
        pieces.push((a, b, flat(unit_normal(t)?)));
    }
    Some(pieces)
}

/// As [`pieces_of_profile`], read from the walls' edges in the plane `at` holds in only: where the profile's two
/// ends are meshed with different corners, all walls together are no line.
fn rim_pieces(walls: &[&[Vec3; 3]], at: impl Fn(Vec3) -> bool, flat: impl Fn(Vec3) -> P2) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    for t in walls {
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            if at(p) && at(q) {
                pieces.push((flat(p), flat(q), flat(unit_normal(t)?)));
            }
        }
    }
    Some(pieces)
}

/// The cut whose `walls` make the `rings`: the one that holds all others, which are posts in it.
fn around_posts(walls: &[&[Vec3; 3]], rings: &[Vec<P2>], along: Along, span: [f64; 2], tol: f64) -> Option<(FrameCut, f64)> {
    let slack = SLACK * tol;
    let (outer, inner): (Vec<&Vec<P2>>, Vec<&Vec<P2>>) = rings.iter().partition(|ring| area2(ring) > 0.0);
    let [outer] = outer[..] else { return None };
    if !inner.iter().all(|post| holds(outer, post[0])) {
        return None;
    }
    let mut bowed = 0.0;
    for t in walls {
        let off_rings = |p: P2| rings.iter().map(|ring| off_line(p, ring, true)).fold(f64::INFINITY, f64::min);
        let off = samples(t).into_iter().map(|p| off_rings(along.flat(p))).fold(0.0, f64::max);
        if off > slack + MAX_BOW {
            return None;
        }
        bowed += off * area(t);
    }
    let ring = drop_collinear(outer, tol / 2.0);
    let posts: Vec<Vec<P2>> = inner.iter().map(|post| drop_collinear(&post.iter().rev().copied().collect::<Vec<_>>(), tol / 2.0)).collect();
    let whole = ring.len() >= 3 && posts.iter().all(|post| post.len() >= 3);
    whole.then_some((FrameCut::Prism { along, ring, posts, span }, bowed))
}

/// How far `p` lies off the line through the corners of `path`.
fn off_line(p: P2, path: &[P2], closed: bool) -> f64 {
    let n = path.len();
    (0..if closed { n } else { n - 1 }).map(|i| segment_distance(p, path[i], path[(i + 1) % n])).fold(f64::INFINITY, f64::min)
}

/// A stretch of a profile: its two ends and the direction of the open space beside it.
type Piece = (P2, P2, P2);

/// `pieces` from corner to corner: the corners, and per corner the next one with the open space on the
/// left of the way there. `None` where they branch.
fn linked_up(pieces: &[Piece], slack: f64) -> Option<(Vec<P2>, BTreeMap<usize, usize>)> {
    let mut nodes: Vec<P2> = Vec::new();
    let mut linked: Vec<(usize, usize, P2)> = Vec::with_capacity(pieces.len());
    for (a, b, n) in pieces {
        let [a, b] = [a, b].map(|p| {
            nodes.iter().position(|q| distance(*q, *p) <= slack).unwrap_or_else(|| {
                nodes.push(*p);
                nodes.len() - 1
            })
        });
        if nodes.len() > MAX_NODES {
            return None;
        }
        if a != b {
            linked.push((a, b, *n));
        }
    }
    // Every piece from corner to corner, split at those on it, with the open space on its left.
    let mut next: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (a, b, n) in linked {
        let (p, q) = (nodes[a], nodes[b]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let side = d[0] * n[1] - d[1] * n[0];
        let along = |c: P2| (c[0] - p[0]) * d[0] + (c[1] - p[1]) * d[1];
        let mut on: Vec<usize> = (0..nodes.len()).filter(|&i| i == a || i == b || segment_distance(nodes[i], p, q) <= slack).collect();
        on.sort_by(|&i, &j| along(nodes[i]).total_cmp(&along(nodes[j])));
        if side < 0.0 {
            on.reverse();
        }
        next.extend(on.windows(2).map(|w| (w[0], w[1])));
    }
    let after: BTreeMap<usize, usize> = next.iter().copied().collect();
    let ends: BTreeSet<usize> = next.iter().map(|e| e.1).collect();
    (after.len() == next.len() && ends.len() == next.len()).then_some((nodes, after))
}

/// `pieces` as one row of corners with the open space on their left, and whether they close up. `None`
/// where they are no single line.
fn in_a_row(pieces: &[Piece], slack: f64) -> Option<(Vec<P2>, bool)> {
    let (nodes, after) = linked_up(pieces, slack)?;
    let ends: BTreeSet<usize> = after.values().copied().collect();
    let mut starts = after.keys().copied().filter(|a| !ends.contains(a));
    let start = starts.next();
    if starts.next().is_some() {
        return None;
    }
    let first = start.or_else(|| after.keys().next().copied())?;
    let mut path = vec![nodes[first]];
    let mut at = first;
    while let Some(&to) = after.get(&at) {
        at = to;
        if at == first {
            break;
        }
        path.push(nodes[at]);
    }
    let steps = if start.is_some() { path.len() - 1 } else { path.len() };
    (steps == after.len() && path.len() >= 2).then_some((path, start.is_none()))
}

/// `pieces` as rings, each with the open space on its left. A level side of them may be missing, as
/// the foot of an engraved letter is, which lies on a level of the layers. `None` where one does not
/// close up.
fn rings_of(pieces: &[Piece], slack: f64) -> Option<Vec<Vec<P2>>> {
    let (nodes, mut after) = linked_up(pieces, slack)?;
    let ends: BTreeSet<usize> = after.values().copied().collect();
    let mut starts: Vec<usize> = after.keys().copied().filter(|a| !ends.contains(a)).collect();
    for end in ends.into_iter().filter(|e| !after.contains_key(e)).collect::<Vec<_>>() {
        let across = |k: &usize| (nodes[starts[*k]][0] - nodes[end][0]).abs();
        let level = (0..starts.len()).filter(|&k| (nodes[starts[k]][1] - nodes[end][1]).abs() <= slack);
        let nearest = level.min_by(|a, b| across(a).total_cmp(&across(b)))?;
        after.insert(end, starts.swap_remove(nearest));
    }
    let mut rings = Vec::new();
    while let Some((first, mut at)) = after.pop_first() {
        let mut ring = vec![nodes[first]];
        while at != first {
            ring.push(nodes[at]);
            at = after.remove(&at)?;
        }
        rings.push(ring);
    }
    Some(rings)
}

/// Whether no two sides of `ring` that are not neighbours cross.
fn simple(ring: &[P2]) -> bool {
    let n = ring.len();
    let turn = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (0..n).all(|i| {
        (i + 2..n).filter(|j| (j + 1) % n != i).all(|j| {
            let (a, b, c, d) = (ring[i], ring[(i + 1) % n], ring[j], ring[(j + 1) % n]);
            turn(a, b, c) * turn(a, b, d) >= 0.0 || turn(c, d, a) * turn(c, d, b) >= 0.0
        })
    })
}

/// `cut` with its open ends run on into the air (a bevel's sides already are, see [`prism`]).
fn run_on(cut: FrameCut, layers: &[Layer], tol: f64) -> FrameCut {
    let slack = SLACK * tol;
    match cut {
        FrameCut::Bore { centre, dir, r, span } => {
            let of = |span| FrameCut::Bore { centre, dir, r, span };
            FrameCut::Bore { centre, dir, r, span: longer(span, r, &of, layers, slack) }
        }
        FrameCut::Prism { along, ring, posts, span } => {
            let of = |span| FrameCut::Prism { along, ring: ring.clone(), posts: posts.clone(), span };
            let (lo, hi) = extent(ring.iter().map(|p| p[1]));
            let span = longer(span, hi - lo, &of, layers, slack);
            FrameCut::Prism { along, ring, posts, span }
        }
        FrameCut::Cone { centre, low, high } => {
            // The wide end opens on a face, the narrow one mostly into a bore as wide as itself: run on
            // into that, its rim lies on no wall.
            let up = high[1] > low[1];
            let (wide, narrow) = if up { (high, low) } else { (low, high) };
            let slope = (wide[1] - narrow[1]) / (wide[0] - narrow[0]).abs();
            let sign = if up { 1.0 } else { -1.0 };
            let at = |end: [f64; 2], m: f64| [end[0] + sign * m, end[1] + slope * m];
            let of = |a: [f64; 2], b: [f64; 2]| {
                if up { FrameCut::Cone { centre, low: a, high: b } } else { FrameCut::Cone { centre, low: b, high: a } }
            };
            let end = RUN_ON.into_iter().find(|&m| taken(&[&of(wide, at(wide, m))], layers) <= slack * m * wide[1]);
            let tip = RUN_ON.into_iter().filter(|m| narrow[1] > 2.0 * slope * m).find(|&m| {
                // The bore's facets are chords, a little inside it.
                let chords = std::f64::consts::TAU * max_bow(narrow[1]);
                taken(&[&of(at(narrow, -m), narrow)], layers) <= (slack + chords) * m * narrow[1]
            });
            of(tip.map_or(narrow, |m| at(narrow, -m)), end.map_or(wide, |m| at(wide, m)))
        }
    }
}

/// `span` with either end run on as far as the shape `of` it, about `size` across, meets only air: a
/// film as thin as the slack may lie before it, where the end was read a hair short of the wall.
fn longer(span: [f64; 2], size: f64, of: &dyn Fn([f64; 2]) -> FrameCut, layers: &[Layer], slack: f64) -> [f64; 2] {
    let free = |m: &f64, more: [f64; 2]| taken(&[&of(more)], layers) <= slack * m.max(size) * size;
    let low = RUN_ON.into_iter().find(|m| free(m, [span[0] - m, span[0]])).unwrap_or(0.0);
    let high = RUN_ON.into_iter().find(|m| free(m, [span[1], span[1] + m])).unwrap_or(0.0);
    [span[0] - low, span[1] + high]
}

impl FrameCut {
    /// The heights it lies between.
    fn heights(&self) -> (f64, f64) {
        match self {
            Self::Bore { centre, r, .. } => (centre[2] - r, centre[2] + r),
            Self::Cone { low, high, .. } => (low[0], high[0]),
            Self::Prism { ring, .. } => extent(ring.iter().map(|p| p[1])),
        }
    }

    /// Its section at the height `h`, in convex pieces, counter-clockwise.
    fn section(&self, h: f64) -> Vec<Vec<P2>> {
        match self {
            Self::Bore { centre, dir, r, span } => {
                let w = (r * r - (h - centre[2]) * (h - centre[2])).max(0.0).sqrt();
                let at = |t: f64, s: f64| [centre[0] + t * dir[0] - s * dir[1], centre[1] + t * dir[1] + s * dir[0]];
                vec![vec![at(span[0], -w), at(span[1], -w), at(span[1], w), at(span[0], w)]]
            }
            Self::Cone { centre, low, high } => {
                const N: usize = 32;
                let step = std::f64::consts::TAU / N as f64;
                let r = low[1] + (high[1] - low[1]) * (h - low[0]) / (high[0] - low[0]);
                // As large as the circle.
                let r = r * (step / step.sin()).sqrt();
                vec![(0..N).map(|i| (i as f64 * step).sin_cos()).map(|(s, c)| [centre[0] + r * c, centre[1] + r * s]).collect()]
            }
            Self::Prism { along, ring, posts, span } => {
                let mut at: Vec<f64> = std::iter::once(ring)
                    .chain(posts)
                    .flat_map(|ring| (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])))
                    .filter(|(a, b)| (a[1] > h) != (b[1] > h))
                    .map(|(a, b)| a[0] + (h - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                    .collect();
                at.sort_by(f64::total_cmp);
                at.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| {
                        let [a, b, c, d] = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| along.at(span[i], s[j]));
                        if along.turns_left() { vec![a, b, c, d] } else { vec![a, d, c, b] }
                    })
                    .collect()
            }
        }
    }

    /// How far the area of its section at `h` may be off the mesh's, where the facets on its round
    /// wall are chords: most near a bore's crown, where a chord moves its edge farthest.
    fn unsure(&self, h: f64) -> f64 {
        match self {
            Self::Bore { centre, r, span, .. } => {
                let half = |r: f64| (r * r - (h - centre[2]) * (h - centre[2])).max(0.0).sqrt();
                2.0 * (half(*r) - half(r - max_bow(*r))) * (span[1] - span[0])
            }
            Self::Cone { low, high, .. } => {
                let r = low[1].max(high[1]);
                std::f64::consts::TAU * r * max_bow(r)
            }
            Self::Prism { .. } => 0.0,
        }
    }

    /// The cut as the design writes it.
    fn shape(self, tol: f64) -> SideShape {
        let snap = |p: Vec3| p.map(snap_mm);
        match self {
            Self::Bore { centre, dir, r, span } => {
                let from = [centre[0] + span[0] * dir[0], centre[1] + span[0] * dir[1], centre[2]];
                SideShape::Bore { from: snap(from), dir, r: snap_mm(2.0 * r) / 2.0, len: snap_mm(span[1] - span[0]) }
            }
            Self::Cone { centre, low, high } => {
                let up = high[1] > low[1];
                let (wide, narrow, dir) = if up { (high, low, [0.0, 0.0, -1.0]) } else { (low, high, [0.0, 0.0, 1.0]) };
                SideShape::Cone {
                    from: snap([centre[0], centre[1], wide[0]]),
                    dir,
                    r: snap_mm(wide[1]),
                    top_r: snap_mm(narrow[1]),
                    len: snap_mm((wide[0] - narrow[0]).abs()),
                }
            }
            Self::Prism { along, ring, posts, span } => {
                let read = |ring: &Vec<P2>| {
                    let read = arc_sides(ring, tol);
                    (read.corners, read.arcs)
                };
                let (outline, arcs) = read(&ring);
                let posts = posts.iter().map(read).collect();
                SideShape::Prism { dir: along.dir, side: along.side, outline, arcs, posts, span: span.map(snap_mm) }
            }
        }
    }
}

/// The volume all of `cuts` (one, or two at once) take out of the layers' material together.
fn taken(cuts: &[&FrameCut], layers: &[Layer]) -> f64 {
    let (lo, hi) = cuts.iter().map(|c| c.heights()).fold((f64::NEG_INFINITY, f64::INFINITY), |s, c| (s.0.max(c.0), s.1.min(c.1)));
    let mut sum = 0.0;
    for layer in layers {
        let (from, to) = (lo.max(layer.from), hi.min(layer.to));
        if to <= from {
            continue;
        }
        let step = (to - from) / SLICES as f64;
        for i in 0..SLICES {
            let h = from + (i as f64 + 0.5) * step;
            let mut pieces = cuts[0].section(h);
            for other in &cuts[1..] {
                let with = other.section(h);
                pieces = pieces.iter().flat_map(|a| with.iter().map(|b| clipped(a, b))).filter(|p| p.len() >= 3).collect();
            }
            let whole = layer.at(h);
            sum += step * pieces.iter().map(|p| shared(&whole, p)).sum::<f64>();
        }
    }
    sum
}

/// The area `rings` and the convex `piece` share.
fn shared(rings: &[Vec<P2>], piece: &[P2]) -> f64 {
    let bounds = |ring: &[P2]| [0, 1].map(|k| extent(ring.iter().map(|p| p[k])));
    let here = bounds(piece);
    rings.iter().filter(|r| bounds(r).iter().zip(&here).all(|(a, b)| a.0 < b.1 && b.0 < a.1)).map(|r| area2(&clipped(r, piece)) / 2.0).sum()
}

/// `ring` clipped to the convex, counter-clockwise `piece` (Sutherland–Hodgman); where that leaves
/// several parts they hang together by sides run there and back, which hold no area.
fn clipped(ring: &[P2], piece: &[P2]) -> Vec<P2> {
    let mut out = ring.to_vec();
    for i in 0..piece.len() {
        let (a, b) = (piece[i], piece[(i + 1) % piece.len()]);
        let side = |p: P2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let from = std::mem::take(&mut out);
        for (k, &p) in from.iter().enumerate() {
            let q = from[(k + 1) % from.len()];
            let (s, t) = (side(p), side(q));
            if s >= 0.0 {
                out.push(p);
            }
            if (s > 0.0 && t < 0.0) || (s < 0.0 && t > 0.0) {
                let x = s / (s - t);
                out.push([p[0] + x * (q[0] - p[0]), p[1] + x * (q[1] - p[1])]);
            }
        }
    }
    out
}

/// Whether the facet `t` is a line rather than a face: it says nothing its neighbours do not.
pub(super) fn is_needle(t: &[Vec3; 3], tol: f64) -> bool {
    let longest = (0..3).map(|i| length(sub(t[(i + 1) % 3], t[i]))).fold(0.0, f64::max);
    2.0 * area(t) <= tol * longest
}

pub(super) fn extent(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

pub(super) fn heights_of(t: &[Vec3; 3]) -> (f64, f64) {
    extent(t.iter().map(|p| p[2]))
}

/// Where a facet is held against a shape: at its corners, half way along its sides and in its middle.
pub(super) fn samples(t: &[Vec3; 3]) -> [Vec3; 7] {
    let half = |i: usize| [0, 1, 2].map(|k| f64::midpoint(t[i][k], t[(i + 1) % 3][k]));
    [t[0], t[1], t[2], half(0), half(1), half(2), middle(t)]
}

fn middle(t: &[Vec3; 3]) -> Vec3 {
    [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0)
}

fn around(ring: &[P2]) -> f64 {
    (0..ring.len()).map(|i| distance(ring[i], ring[(i + 1) % ring.len()])).sum()
}

pub(super) fn unit_normal(t: &[Vec3; 3]) -> Option<Vec3> {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let len = length(n);
    (len > 0.0).then(|| n.map(|c| c / len))
}

pub(super) fn edge(p: Vec3, q: Vec3) -> (Corner, Corner) {
    let (a, b) = (corner_of(p), corner_of(q));
    if a <= b { (a, b) } else { (b, a) }
}

pub(super) fn by_edge(triangles: &[[Vec3; 3]]) -> HashMap<(Corner, Corner), Vec<usize>> {
    let mut at: HashMap<(Corner, Corner), Vec<usize>> = HashMap::with_capacity(2 * triangles.len());
    for (i, t) in triangles.iter().enumerate() {
        for e in 0..3 {
            at.entry(edge(t[e], t[(e + 1) % 3])).or_default().push(i);
        }
    }
    at
}

/// The facets in patches that hang together by edges at which `joined` holds, in the order of their
/// first facets.
fn patches(triangles: &[[Vec3; 3]], at: &HashMap<(Corner, Corner), Vec<usize>>, joined: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; triangles.len()];
    let mut out = Vec::new();
    for start in 0..triangles.len() {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut patch = vec![start];
        let mut k = 0;
        while k < patch.len() {
            let i = patch[k];
            k += 1;
            for e in 0..3 {
                for &j in &at[&edge(triangles[i][e], triangles[i][(e + 1) % 3])] {
                    if !seen[j] && joined(i, j) {
                        seen[j] = true;
                        patch.push(j);
                    }
                }
            }
        }
        out.push(patch);
    }
    out
}

/// The cuts among `facets`, what the rims of a patch leave of it. The upright faces a rim ends at are
/// none: whether anything is missing there the sections tell ([`Sides::agree`]).
fn beside_rims(facets: &[[Vec3; 3]], cut_of: impl Fn(&[[Vec3; 3]]) -> Option<(FrameCut, f64)>) -> Option<Vec<(FrameCut, f64)>> {
    let mut out = Vec::new();
    for piece in in_pieces(facets) {
        if let Some(cut) = cut_of(&piece) {
            out.push(cut);
            continue;
        }
        let leaning: Vec<[Vec3; 3]> = piece.into_iter().filter(|t| unit_normal(t).is_some_and(|n| n[2].abs() > MIN_LEAN)).collect();
        for part in in_pieces(&leaning) {
            out.push(cut_of(&part)?);
        }
    }
    Some(out)
}

/// The cuts among `facets` where it is only the floor they end at that holds them together, as the rounded
/// corners of a recess: each smooth piece of the patch a cut, or a floor of one.
fn round_one_floor(
    facets: &[[Vec3; 3]],
    tol: f64,
    cut_of: impl Fn(&[[Vec3; 3]]) -> Option<(FrameCut, f64)>,
) -> Option<Vec<(FrameCut, f64)>> {
    let slack = SLACK * tol;
    let normals: Vec<Option<Vec3>> = facets.iter().map(|t| if is_needle(t, tol) { None } else { unit_normal(t) }).collect();
    let smooth = |i: usize, j: usize| normals[i].zip(normals[j]).is_some_and(|(n, m)| dot(n, m) > MAX_ARC_STEP.cos());
    let pieces: Vec<Vec<usize>> =
        patches(facets, &by_edge(facets), smooth).into_iter().filter(|p| p.iter().any(|&i| normals[i].is_some())).collect();
    if pieces.len() < 3 {
        return None;
    }
    let flat = |piece: &[usize]| {
        let first = normals[piece[0]];
        piece.iter().all(|&i| first.zip(normals[i]).is_some_and(|(n, m)| dot(n, m) > 1.0 - 1e-6))
    };
    let (floors, walls): (Vec<_>, Vec<_>) = pieces.into_iter().partition(|p| flat(p));
    let of = |piece: &[usize]| piece.iter().map(|&i| facets[i]).collect::<Vec<_>>();
    let cuts = walls.iter().map(|piece| cut_of(&of(piece))).collect::<Option<Vec<_>>>()?;
    let ends = |piece: &[usize]| {
        cuts.iter().any(|(cut, _)| {
            let FrameCut::Prism { along, span, .. } = cut else { return false };
            span.iter().any(|end| piece.iter().flat_map(|&i| facets[i]).all(|p| (along.t(p) - end).abs() <= slack))
        })
    };
    (cuts.len() >= 2 && floors.iter().all(|piece| ends(piece))).then_some(cuts)
}

/// The cuts among `facets` where several run into one another, as a bore through a brace, or stand round
/// what is left between them, as above and below a ridge along a wall: first each smooth piece that is a
/// bore or a cone by itself, then what is left by the direction it runs in. Upright faces left over
/// are no cut of their own: whether anything is missing there the sections tell ([`Sides::agree`]).
fn run_together(facets: &[[Vec3; 3]], tol: f64, cut_of: impl Fn(&[[Vec3; 3]]) -> Option<(FrameCut, f64)>) -> Option<Vec<(FrameCut, f64)>> {
    let facets: Vec<[Vec3; 3]> = facets.iter().filter(|t| !is_needle(t, tol)).copied().collect();
    let normals: Vec<Option<Vec3>> = facets.iter().map(unit_normal).collect();
    let smooth = |i: usize, j: usize| normals[i].zip(normals[j]).is_some_and(|(n, m)| dot(n, m) > MAX_ARC_STEP.cos());
    let mut out = Vec::new();
    // The rest by direction, and its upright faces.
    let mut ways: Vec<(Vec3, Vec<[Vec3; 3]>)> = Vec::new();
    let mut upright = Vec::new();
    for piece in patches(&facets, &by_edge(&facets), smooth) {
        let piece: Vec<[Vec3; 3]> = piece.iter().map(|&i| facets[i]).collect();
        if let Some(cut) = cut_of(&piece).filter(|(cut, _)| !matches!(cut, FrameCut::Prism { .. })) {
            out.push(cut);
            continue;
        }
        let Some(d) = direction(&piece) else {
            upright.extend(piece);
            continue;
        };
        match ways.iter_mut().find(|(e, _)| dot(*e, d).abs() > SAME_RUN) {
            Some((_, run)) => run.extend(piece),
            None => ways.push((d, piece)),
        }
    }
    let leans = |t: &[Vec3; 3]| unit_normal(t).is_some_and(|n| n[2].abs() > MIN_LEAN);
    // A lone triangle runs along any of its sides: taken apart, a twisted wall is made of them, no cut.
    let cut_of = |facets: &[[Vec3; 3]]| if facets.iter().filter(|t| leans(t)).nth(1).is_some() { cut_of(facets) } else { None };
    for (d, run) in ways {
        // With the upright faces beside it that run its way, or without.
        let mut with = run.clone();
        with.extend(upright.iter().filter(|t| unit_normal(t).is_some_and(|n| dot(n, d).abs() < SAME_WAY)));
        let whole = in_pieces(&with).iter().filter(|p| p.iter().any(leans)).map(|p| cut_of(p)).collect::<Option<Vec<_>>>();
        out.extend(match whole {
            Some(cuts) => cuts,
            None => in_pieces(&run)
                .iter()
                .map(|p| cut_of(p).map(|cut| vec![cut]).or_else(|| either_side(p, d, cut_of)))
                .collect::<Option<Vec<_>>>()?
                .concat(),
        });
    }
    (!out.is_empty()).then_some(out)
}

/// The two cuts either side of a ridge, whose `facets` run along `d`: the layer is as wide as the ridge at its
/// crest, and what it lacks above and below that, or to the left and right of it, are two cuts.
fn either_side(facets: &[[Vec3; 3]], d: Vec3, cut_of: impl Fn(&[[Vec3; 3]]) -> Option<(FrameCut, f64)>) -> Option<Vec<(FrameCut, f64)>> {
    let along = Along::of(d);
    // The crest lies where the ridge goes furthest across to either side, up or down.
    [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)].into_iter().find_map(|(k, sign)| {
        let crest = facets.iter().flatten().map(|p| along.flat(*p)).max_by(|a, b| (sign * a[k]).total_cmp(&(sign * b[k])))?;
        let (one, other): (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>) = facets.iter().partition(|t| along.flat(middle(t))[1 - k] < crest[1 - k]);
        if one.is_empty() || other.is_empty() {
            return None;
        }
        Some(vec![cut_of(&one)?, cut_of(&other)?])
    })
}

/// `facets` as a pin's tip; its first facets hardly leave the cylinder and may be among the walls `leaning`.
fn tip_of(facets: &[[Vec3; 3]], leaning: &[[Vec3; 3]], tol: f64) -> Option<Tip> {
    let whole = || pins::ends_round(facets, tol).then(|| grown(facets, leaning)).flatten();
    pins::tip(facets, tol).or_else(|| pins::tip(&whole()?, tol))
}

/// The tips of turned pins ([`pins`]) among the facets on none of the layers' walls.
pub(super) fn tips(aside: &[[Vec3; 3]], leaning: &[[Vec3; 3]], tol: f64) -> Vec<Tip> {
    let needle: Vec<bool> = aside.iter().map(|t| is_needle(t, tol)).collect();
    let parts = patches(aside, &by_edge(aside), |i, j| !needle[i] && !needle[j]);
    let of = |patch: &Vec<usize>| -> Vec<[Vec3; 3]> { patch.iter().map(|&i| aside[i]).collect() };
    parts.iter().filter(|p| !needle[p[0]]).filter_map(|p| tip_of(&of(p), leaning, tol)).collect()
}

/// `facets` with those of `walls` that hang together with them, `None` if there are none.
fn grown(facets: &[[Vec3; 3]], walls: &[[Vec3; 3]]) -> Option<Vec<[Vec3; 3]>> {
    let all: Vec<[Vec3; 3]> = facets.iter().chain(walls).copied().collect();
    let at = by_edge(&all);
    let patch = patches(&all, &at, |_, _| true).into_iter().find(|patch| patch.contains(&0))?;
    (patch.len() > facets.len()).then(|| patch.iter().map(|&i| all[i]).collect())
}

/// `facets` in the patches that hang together.
fn in_pieces(facets: &[[Vec3; 3]]) -> Vec<Vec<[Vec3; 3]>> {
    let at = by_edge(facets);
    patches(facets, &at, |_, _| true).iter().map(|patch| patch.iter().map(|&i| facets[i]).collect()).collect()
}

#[cfg(test)]
mod tests;
