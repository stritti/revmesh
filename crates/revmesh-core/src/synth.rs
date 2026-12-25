//! Synthetic meshes of known parts, tessellated the way CAD exporters do it (facet corners on the
//! true surfaces). Tests use them to check recognisers against exact answers, and the
//! `plate_stl` example writes the STL fixtures SolidCraft's plugin tests import.

#![allow(clippy::many_single_char_names)] // points a, b, c and radii r, as in the geometry

use std::f64::consts::PI;

use crate::mesh::{Mesh, Triangle, Vec3};
use crate::recognize::{ArcSide, CutoutSpec, EllipseSpec, HoleSpec, PlateSpec, ProfileSpec, SideBossSpec, SplineSide, Wall};

use crate::geom2d::P2;

/// The plate `spec` as a closed mesh, moved by `offset`. Each hole is a polygon of `segments`
/// corners and each rounded corner a quarter of one (at least one facet). A side boss is a
/// cylinder on its wall, the wall pierced by the boss's footprint. Top and bottom bosses synthesise as
/// straight cylinders; a plain through hole inside one's top runs on through it.
///
/// # Panics
///
/// If a side boss or top boss is given on an outline with rounded corners (only a sharp
/// rectangle is synthesised with them).
#[must_use]
pub fn plate(spec: &PlateSpec, segments: usize, offset: Vec3) -> Mesh {
    let corners = [[0.0, 0.0], [spec.x, 0.0], [spec.x, spec.y], [0.0, spec.y]];
    let outline = rounded(&corners, &spec.outline_fillet_rs, segments);
    let openings = openings(&spec.holes, &spec.cutouts, segments);
    if let Some(t) = &spec.top_edge_fillet {
        return top_edge_plate(spec, &corners, &outline, &openings, t, segments, offset);
    }
    if let Some(t) = &spec.bottom_edge_fillet {
        // The same part mirrored in z (the band hangs off the bottom face): mirroring flips the
        // winding, so each triangle's order is reversed to keep the normals outwards.
        let top = top_edge_plate(spec, &corners, &outline, &openings, t, segments, [offset[0], offset[1], 0.0]);
        let h = spec.z;
        return Mesh::new(
            top.triangles
                .iter()
                .map(|tri| {
                    let m = tri.map(|p| [p[0], p[1], h - p[2] + offset[2]]);
                    [m[2], m[1], m[0]]
                })
                .collect(),
        );
    }
    if spec.side_bosses.is_empty() && spec.bosses.is_empty() {
        return prism(&outline, &openings, spec.z, offset);
    }
    assert!(outline.len() == 4 && outline == corners, "side bosses synthesise on a sharp rectangle only");
    plate_with_side_bosses(spec, &openings, segments, offset)
}

/// The plate with a top-edge round or 45° chamfer (`t`, roadmap 8.4): the bottom face and the
/// walls up to `z - v`, then the band of the carried edges' strips — rings of the outline eroded
/// by the strip's width `g` at depth `u` below the top (`g = v - √(2vu - u²)` for a round,
/// `v - u` for a chamfer; with all four edges carried and the corners rounded with the same
/// radius, the corner rings are the sphere octant's cross-sections). Holes run straight through.
///
/// # Panics
///
/// If the plate has anything but holes (cut-outs, slots, pads, pockets, bosses), a hole comes
/// within `v` plus its radius of a carried edge, or a corner is rounded while not all four top
/// edges are carried (the recogniser refuses that combination).
fn top_edge_plate(
    spec: &PlateSpec,
    corners: &[[f64; 2]; 4],
    outline: &[P2],
    openings: &[Vec<P2>],
    t: &crate::recognize::TopEdgeFillet,
    segments: usize,
    offset: Vec3,
) -> Mesh {
    assert!(
        spec.slots.is_empty() && spec.pads.is_empty() && spec.pockets.is_empty() && spec.bosses.is_empty() && spec.side_bosses.is_empty(),
        "top-edge fillets synthesise on a plain plate with holes and cut-outs only"
    );
    assert!(
        spec.outline_fillet_rs.iter().all(|&r| r <= 0.0) || t.edges.iter().all(|&e| e),
        "a rounded corner needs all four top edges carried"
    );
    let (h, v) = (spec.z, t.r);
    let at = |p: P2, z: f64| [p[0] + offset[0], p[1] + offset[1], z + offset[2]];
    let mut triangles: Vec<Triangle> = Vec::new();
    for [a, b, c] in triangulate(outline, openings) {
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    // The holes' walls run the full height (a hole stays clear of the strips, asserted below).
    let reversed: Vec<Vec<P2>> = openings.iter().map(|ring| ring.iter().rev().copied().collect()).collect();
    for ring in &reversed {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            triangles.push([at(a, 0.0), at(b, 0.0), at(b, h)]);
            triangles.push([at(a, 0.0), at(b, h), at(a, h)]);
        }
    }
    // The outline's walls up to the band.
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        triangles.push([at(a, 0.0), at(b, 0.0), at(b, h - v)]);
        triangles.push([at(a, 0.0), at(b, h - v), at(a, h - v)]);
    }
    // The band, ring by ring from the band's bottom to the top face.
    let steps = (segments / 4).max(4);
    let mut prev = outline.to_vec();
    let mut prev_z = h - v;
    for k in 1..=steps {
        let u = v * (steps - k) as f64 / steps as f64;
        let g = if t.chamfer { v - u } else { v - (2.0 * v * u - u * u).sqrt() };
        let ring = eroded_ring(corners, &spec.outline_fillet_rs, t.edges, g, segments);
        let z = h - u;
        for i in 0..prev.len() {
            let (a, b) = (prev[i], prev[(i + 1) % prev.len()]);
            let (c, d) = (ring[i], ring[(i + 1) % ring.len()]);
            triangles.push([at(a, prev_z), at(b, prev_z), at(c, z)]);
            triangles.push([at(b, prev_z), at(d, z), at(c, z)]);
        }
        prev = ring;
        prev_z = z;
    }
    // The top face: the last ring with consecutive duplicates merged (a fully eroded corner arc
    // collapses to the sharp top corner).
    let mut top = prev.clone();
    top.dedup_by(|a, b| same(*a, *b));
    if top.len() > 1 && same(top[0], top[top.len() - 1]) {
        top.pop();
    }
    for [a, b, c] in triangulate(&top, openings) {
        triangles.push([at(a, h), at(b, h), at(c, h)]);
    }
    // Holes and cut-outs must stay clear of the strips, or their full-height walls would poke
    // through the band.
    for c in &spec.cutouts {
        for &p in &c.corners {
            for i in 0..4 {
                if !t.edges[i] {
                    continue;
                }
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let ab = [b[0] - a[0], b[1] - a[1]];
                let len2 = ab[0] * ab[0] + ab[1] * ab[1];
                let s = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0);
                let d = ((p[0] - (a[0] + s * ab[0])).powi(2) + (p[1] - (a[1] + s * ab[1])).powi(2)).sqrt();
                assert!(d > v, "a cut-out corner comes within the top-edge strip of side {}", i + 1);
            }
        }
    }
    for hspec in &spec.holes {
        let r = hspec.d / 2.0;
        for i in 0..4 {
            if !t.edges[i] {
                continue;
            }
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let d = {
                let ab = [b[0] - a[0], b[1] - a[1]];
                let len2 = ab[0] * ab[0] + ab[1] * ab[1];
                let t = (((hspec.x - a[0]) * ab[0] + (hspec.y - a[1]) * ab[1]) / len2).clamp(0.0, 1.0);
                ((hspec.x - (a[0] + t * ab[0])).powi(2) + (hspec.y - (a[1] + t * ab[1])).powi(2)).sqrt()
            };
            assert!(d > r + v, "a hole comes within the top-edge strip of side {}", i + 1);
        }
    }
    Mesh::new(triangles)
}

/// The box `corners`' outline eroded by `g` on the carried sides: each carried side's line moves
/// `g` inwards, a sharp corner moves to the carried sides' lines, and a rounded corner shrinks its
/// arc by `g` (only all-four-carried rounds a corner, so the arc's angles stay). Faceted like
/// [`rounded`], so every ring has the same corners as the outline.
fn eroded_ring(corners: &[[f64; 2]; 4], radii: &[f64], carried: [bool; 4], g: f64, segments: usize) -> Vec<P2> {
    let n_in = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        [-d[1] / l, d[0] / l]
    };
    let mut out = Vec::new();
    for i in 0..4 {
        let rc = radii.get(i).copied().unwrap_or(0.0);
        let (n_prev, n_next) = (n_in((i + 3) % 4), n_in(i));
        let (gin, gout) = (if carried[(i + 3) % 4] { g } else { 0.0 }, if carried[i] { g } else { 0.0 });
        if rc > 0.0 {
            let centre = [corners[i][0] + rc * (n_prev[0] + n_next[0]), corners[i][1] + rc * (n_prev[1] + n_next[1])];
            let r = (rc - g).max(0.0);
            let a0 = (-n_prev[1]).atan2(-n_prev[0]);
            let turn = ((-n_next[1]).atan2(-n_next[0]) - a0).rem_euclid(2.0 * PI);
            #[allow(clippy::cast_sign_loss)] // a share of `segments`, never negative
            let facets = ((segments as f64 * turn / (2.0 * PI)).round() as usize).max(1);
            for j in 0..=facets {
                let a = a0 + turn * j as f64 / facets as f64;
                out.push([centre[0] + r * a.cos(), centre[1] + r * a.sin()]);
            }
        } else {
            out.push([corners[i][0] + gin * n_prev[0] + gout * n_next[0], corners[i][1] + gin * n_prev[1] + gout * n_next[1]]);
        }
    }
    out
}

/// The plate with side bosses: like [`prism`], but each wall pierced by the footprints of the
/// bosses standing on it and each boss a cylinder out along the wall's normal. Built wall by
/// wall in a local frame (u, v, w = out along the wall's normal), a proper rotation per wall, so
/// the winding is the same everywhere.
fn plate_with_side_bosses(spec: &PlateSpec, openings: &[Vec<P2>], segments: usize, offset: Vec3) -> Mesh {
    let (x, y, z) = (spec.x, spec.y, spec.z);
    let mut t: Vec<Triangle> = Vec::new();
    let at = |p: P2, h: f64| [p[0] + offset[0], p[1] + offset[1], h + offset[2]];
    // Straight bosses stand on the top face (or the bottom), their footprints holes in it.
    let feet: Vec<Vec<P2>> = spec
        .bosses
        .iter()
        .map(|b| {
            (0..segments)
                .map(|i| {
                    let a = 2.0 * PI * i as f64 / segments as f64;
                    [b.x + b.d / 2.0 * a.cos(), b.y + b.d / 2.0 * a.sin()]
                })
                .collect()
        })
        .collect();
    // A hole that comes out of a boss's free end runs on through the boss: it is no hole in the
    // face the boss stands on but one in the boss's end, and its bore is the boss's height longer.
    let bored: Vec<Option<usize>> =
        (0..openings.len()).map(|i| spec.holes.get(i).and_then(|h| crate::recognize::boss_bored_by(h, &spec.bosses))).collect();
    // A face's holes: the openings not bored into a boss on it, and its bosses' footprints. A
    // bored hole comes out of its boss's free end instead.
    let face_holes = |on_bottom: bool| -> Vec<Vec<P2>> {
        let mut holes: Vec<Vec<P2>> = openings
            .iter()
            .zip(&bored)
            .filter(|(_, b)| b.is_none_or(|k| spec.bosses[k].bottom != on_bottom))
            .map(|(o, _)| o.clone())
            .collect();
        holes.extend(spec.bosses.iter().zip(&feet).filter(|(b, _)| b.bottom == on_bottom).map(|(_, f)| f.clone()));
        holes
    };
    for [a, b, c] in triangulate(&[[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]], &face_holes(false)) {
        t.push([at(a, z), at(b, z), at(c, z)]);
    }
    for [a, b, c] in triangulate(&[[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]], &face_holes(true)) {
        t.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    top_and_bottom_bosses(&mut t, spec, &feet, openings, &bored, &at);
    // The openings' bores, as [`prism`] builds them (each hole, seen as the top face's boundary,
    // clockwise, gives outward walls), through the boss a bore comes out of.
    for (ring, bore) in openings.iter().map(|ring| ring.iter().rev().copied().collect::<Vec<P2>>()).zip(&bored) {
        let (bottom, top) = match bore.map(|k| &spec.bosses[k]) {
            Some(b) if b.bottom => (-b.h, z),
            Some(b) => (0.0, z + b.h),
            None => (0.0, z),
        };
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            t.push([at(a, bottom), at(b, bottom), at(b, top)]);
            t.push([at(a, bottom), at(b, top), at(a, top)]);
        }
    }
    // Per wall: the local (u, v, w) to spec-coordinates map (a proper rotation, w out along the
    // wall's normal) and the wall's local size (U, V).
    for wall in [Wall::PosX, Wall::NegX, Wall::PosY, Wall::NegY] {
        let (u_len, v_len) = match wall {
            Wall::PosX | Wall::NegX => (y, z),
            Wall::PosY | Wall::NegY => (x, z),
        };
        let map = |p: P2, w: f64| -> Vec3 {
            match wall {
                Wall::PosX => [x + w, p[0], p[1]],
                Wall::NegX => [-w, p[0], z - p[1]],
                Wall::PosY => [p[0], y + w, z - p[1]],
                Wall::NegY => [p[0], -w, p[1]],
            }
        };
        let bosses: Vec<&SideBossSpec> = spec.side_bosses.iter().filter(|b| b.wall == wall).collect();
        // The boss axis's local (u, v): across the wall, the v coordinate mirrored where the
        // map runs along −z.
        let local_at = |b: &SideBossSpec| match wall {
            Wall::PosX | Wall::NegY => [b.at[0], b.at[1]],
            Wall::NegX | Wall::PosY => [b.at[0], z - b.at[1]],
        };
        let feet: Vec<Vec<P2>> = bosses
            .iter()
            .map(|b| {
                let c = local_at(b);
                (0..segments)
                    .map(|i| {
                        let a = 2.0 * PI * i as f64 / segments as f64;
                        [c[0] + b.d / 2.0 * a.cos(), c[1] + b.d / 2.0 * a.sin()]
                    })
                    .collect()
            })
            .collect();
        let rect = vec![[0.0, 0.0], [u_len, 0.0], [u_len, v_len], [0.0, v_len]];
        let to3 = |p: P2, w: f64| {
            let q = map(p, w);
            [q[0] + offset[0], q[1] + offset[1], q[2] + offset[2]]
        };
        for [a, b, c] in triangulate(&rect, &feet) {
            t.push([to3(a, 0.0), to3(b, 0.0), to3(c, 0.0)]);
        }
        for (b, foot) in bosses.iter().zip(&feet) {
            let h = b.h;
            let n = foot.len();
            for i in 0..n {
                let (a, c) = (foot[i], foot[(i + 1) % n]);
                t.push([to3(a, 0.0), to3(c, h), to3(a, h)]);
                t.push([to3(a, 0.0), to3(c, 0.0), to3(c, h)]);
            }
            for [a, b2, c] in triangulate(foot, &[]) {
                t.push([to3(a, h), to3(b2, h), to3(c, h)]);
            }
        }
    }
    Mesh::new(t)
}

/// The walls and free ends of the plate `spec`'s top and bottom bosses (on `feet`), each free end
/// pierced by the openings `bored` into that boss; `at` places a point at a height.
fn top_and_bottom_bosses(
    t: &mut Vec<Triangle>,
    spec: &PlateSpec,
    feet: &[Vec<P2>],
    openings: &[Vec<P2>],
    bored: &[Option<usize>],
    at: &dyn Fn(P2, f64) -> Vec3,
) {
    let z = spec.z;
    for (k, (b, foot)) in spec.bosses.iter().zip(feet).enumerate() {
        // A top boss from the top face up to `z + h`, a bottom one from the bottom face down to
        // `-h`; its free end faces away from the plate.
        let (from, to) = if b.bottom { (0.0, -b.h) } else { (z, z + b.h) };
        let n = foot.len();
        for i in 0..n {
            let (a, c) = (foot[i], foot[(i + 1) % n]);
            if b.bottom {
                t.push([at(a, to), at(c, to), at(c, from)]);
                t.push([at(a, to), at(c, from), at(a, from)]);
            } else {
                t.push([at(a, from), at(c, from), at(c, to)]);
                t.push([at(a, from), at(c, to), at(a, to)]);
            }
        }
        let in_boss: Vec<Vec<P2>> = openings.iter().zip(bored).filter(|(_, b)| **b == Some(k)).map(|(o, _)| o.clone()).collect();
        for [a, b2, c] in triangulate(foot, &in_boss) {
            if b.bottom {
                t.push([at(a, to), at(c, to), at(b2, to)]);
            } else {
                t.push([at(a, to), at(b2, to), at(c, to)]);
            }
        }
    }
}

/// The plate `spec` with any outline as a closed mesh, moved by `offset`, faceted as [`plate`].
#[must_use]
pub fn profile(spec: &ProfileSpec, segments: usize, offset: Vec3) -> Mesh {
    let arcs = spec.arc_sides();
    let splines = spec.spline_sides();
    let outline = if let Some(e) = &spec.ellipse {
        faceted_ellipse(e, segments * 4)
    } else if arcs.iter().any(Option::is_some) || splines.iter().any(Option::is_some) {
        faceted_polygon(&spec.corners, arcs, splines, segments)
    } else {
        rounded(&spec.corners, &spec.outline_fillet_rs, segments)
    };
    prism(&outline, &openings(&spec.holes, &spec.cutouts, segments), spec.z, offset)
}

/// The spec's openings — its holes and its cut-outs — as counter-clockwise rings, each hole a
/// polygon of `segments` corners, each arc side faceted like [`faceted_polygon`], each elliptical
/// cut-out like [`faceted_ellipse`], and each cut-out whose corners are rounded tessellated like
/// [`rounded`].
fn openings(holes: &[HoleSpec], cutouts: &[CutoutSpec], segments: usize) -> Vec<Vec<P2>> {
    let mut rings = rings(holes, segments);
    rings.extend(cutouts.iter().map(|c| {
        if let Some(e) = &c.ellipse {
            faceted_ellipse(e, segments * 4)
        } else if c.has_rounds() {
            rounded(&c.corners, &c.fillet_rs, segments)
        } else {
            faceted_polygon(&c.corners, c.arc_sides(), c.spline_sides(), segments)
        }
    }));
    rings
}

/// The ellipse `e` faceted into `segments` corners around, counter-clockwise, as a CAD exporter
/// meshes it.
#[must_use]
pub fn faceted_ellipse(e: &EllipseSpec, segments: usize) -> Vec<P2> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a corner count, never negative
    (0..segments).map(|i| e.point(2.0 * PI * i as f64 / segments as f64)).collect()
}

/// The closed polygon through `corners` (counter-clockwise) with each arc side `arcs[i]` faceted
/// into about `segments` facets per quarter circle and each spline side `splines[i]` into about
/// `segments` facets, as a CAD exporter meshes them.
#[must_use]
pub fn faceted_polygon(corners: &[P2], arcs: &[Option<ArcSide>], splines: &[Option<SplineSide>], segments: usize) -> Vec<P2> {
    expand_sides(corners, arcs, splines, segments)
}

/// The outline's corners with each arc side faceted into about `segments` facets per quarter
/// circle and each spline side into about `segments` facets, as a CAD exporter meshes them. A
/// concave side (`cw`) is faceted clockwise.
#[allow(clippy::cast_sign_loss)] // theta's absolute value is in (0, 2 pi], so the quarter count is at least 1
fn expand_sides(corners: &[P2], arcs: &[Option<ArcSide>], splines: &[Option<SplineSide>], segments: usize) -> Vec<P2> {
    let n = corners.len();
    let mut out = Vec::new();
    for i in 0..n {
        let a = corners[i];
        out.push(a);
        if let Some(arc) = arcs.get(i).copied().flatten() {
            let b = corners[(i + 1) % n];
            let aa = (a[1] - arc.centre[1]).atan2(a[0] - arc.centre[0]);
            let ccw = ((b[1] - arc.centre[1]).atan2(b[0] - arc.centre[0]) - aa).rem_euclid(2.0 * std::f64::consts::PI);
            let theta = if arc.cw { ccw - 2.0 * std::f64::consts::PI } else { ccw };
            let steps = (((theta.abs() / (std::f64::consts::PI / 2.0)).round() as usize).max(1)) * segments;
            for k in 1..steps {
                let t = aa + theta * k as f64 / steps as f64;
                out.push([arc.centre[0] + arc.r * t.cos(), arc.centre[1] + arc.r * t.sin()]);
            }
        } else if let Some(spline) = splines.get(i).and_then(Clone::clone) {
            out.extend(expand_spline(&spline.pts, segments));
        }
    }
    out
}

/// The spline through `pts` faceted into about `segments` facets in all, as a CAD exporter
/// meshes it: the sampled curve's interior points, the corners come from the caller.
fn expand_spline(pts: &[P2], segments: usize) -> Vec<P2> {
    let spans = pts.len().saturating_sub(1);
    let per_span = (segments / spans).max(1);
    let poly = crate::plate::spline_polyline(pts, per_span);
    poly[1..poly.len().saturating_sub(1)].to_vec()
}

/// A straight prism of height `z` over the counter-clockwise `outline` with counter-clockwise
/// `holes` in it, moved by `offset`.
///
/// # Panics
///
/// If the outline and holes do not form a simple polygon with holes (the triangulation finds no
/// ear or no bridge to a hole).
#[must_use]
pub fn prism(outline: &[P2], holes: &[Vec<P2>], z: f64, offset: Vec3) -> Mesh {
    try_prism(outline, holes, z, offset).expect("a simple profile always extrudes")
}

/// [`prism`] for rings read from a mesh: `None` when the profile is no simple polygon with
/// holes (a noisy section's zigzag has no ear to clip), instead of a panic. The outline runs
/// counter-clockwise, as do the holes.
#[must_use]
pub fn try_prism(outline: &[P2], holes: &[Vec<P2>], z: f64, offset: Vec3) -> Option<Mesh> {
    let at = |p: P2, h: f64| [p[0] + offset[0], p[1] + offset[1], h + offset[2]];
    let mut triangles: Vec<Triangle> = Vec::new();
    for [a, b, c] in try_triangulate(outline, holes)? {
        triangles.push([at(a, z), at(b, z), at(c, z)]);
        triangles.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
    }
    // Walls: the outline runs counter-clockwise and each hole, seen as the top face's boundary,
    // clockwise; both give outward walls with the same winding.
    let reversed: Vec<Vec<P2>> = holes.iter().map(|ring| ring.iter().rev().copied().collect()).collect();
    for ring in std::iter::once(outline).chain(reversed.iter().map(Vec::as_slice)) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            triangles.push([at(a, 0.0), at(b, 0.0), at(b, z)]);
            triangles.push([at(a, 0.0), at(b, z), at(a, z)]);
        }
    }
    Some(Mesh::new(triangles))
}

/// A solid of revolution around the world `axis` through `center` (in the axis's profile
/// frame): the outer `profile`'s knots `(height, radius)` — piecewise-linear, every radius
/// positive, two knots at one height a step — and an optional coaxial `bore` of the same kind
/// spanning the same interval. `segments` facets per turn, as a CAD exporter meshes a revolve.
/// The caps are annuli when a bore is given, discs otherwise. Measurement-side builder (RM-052):
/// the recognisers do not use it, the revolve hypotheses rebuild with it to be scored.
///
/// # Panics
///
/// Panics when `segments` exceeds `u32::MAX` — a facet count no caller passes.
#[must_use]
pub fn revolve(axis: crate::recognize::Axis, center: P2, profile: &[(f64, f64)], bore: Option<&[(f64, f64)]>, segments: usize) -> Mesh {
    #[allow(clippy::cast_precision_loss)] // a segment count
    let step = 2.0 * PI / segments as f64;
    // The seam must close bit-exactly: the angle after the last segment is the first one again,
    // never `segments * step` (whose sine is a rounding step away from zero, and whose points
    // would not match the first segment's — the mesh would not close edge for edge).
    let angle = |k: usize| if k == segments { 0.0 } else { step * f64::from(u32::try_from(k).expect("a segment index")) };
    let frame = axis.profile_axes();
    let signs = [axis.profile_sign(0), axis.profile_sign(1)];
    let point = |height: f64, angle: f64, radius: f64| {
        let (u, v) = (center[0] + radius * angle.cos(), center[1] + radius * angle.sin());
        let mut world = [0.0; 3];
        world[frame[0]] = signs[0] * u;
        world[frame[1]] = signs[1] * v;
        world[axis.index()] = height;
        world
    };
    let radial = |angle: f64| {
        let mut world = [0.0; 3];
        world[frame[0]] = signs[0] * angle.cos();
        world[frame[1]] = signs[1] * angle.sin();
        world
    };
    let along = |height: f64, sign: f64| {
        let mut world = [0.0; 3];
        world[axis.index()] = sign * height;
        world
    };
    let mut triangles: Vec<Triangle> = Vec::new();
    let band = |triangles: &mut Vec<Triangle>, knots: &[(f64, f64)], inward: bool| {
        for pair in knots.windows(2) {
            let ((h0, r0), (h1, r1)) = (pair[0], pair[1]);
            for k in 0..segments {
                let (a0, a1) = (angle(k), angle(k + 1));
                // The band's outward direction needs the midpoint inside the turn: `a0` and the
                // wrapped `a1` straddle the seam on the last segment, so their midpoint points
                // opposite the band. The unwrapped `step * (k + 0.5)` never wraps — `k` runs to
                // `segments - 1` — and the wrapped angles keep closing the vertices bit-exactly.
                #[allow(clippy::cast_precision_loss)] // a segment index
                let mid = step * (k as f64 + 0.5);
                let flip = if inward { -1.0 } else { 1.0 };
                // Two knots at one height make the band a horizontal shoulder: its triangles
                // are orthogonal to every radial direction, so the radial normal would never
                // apply the inward flip and wind a bore shoulder like an outer one. The
                // shoulder's outward direction is axial — toward the side the material left:
                // away from the larger radius for an outer step, flipped for a bore's.
                let normal = if (h1 - h0).abs() <= 1e-9 { along(1.0, flip * (r0 - r1).signum()) } else { radial(mid).map(|c| c * flip) };
                quad(triangles, point(h0, a0, r0), point(h0, a1, r0), point(h1, a1, r1), point(h1, a0, r1), normal);
            }
        }
    };
    band(&mut triangles, profile, false);
    if let Some(bore) = bore {
        band(&mut triangles, bore, true);
    }
    let cap = |triangles: &mut Vec<Triangle>, height: f64, outward: Vec3, outer: f64, inner: f64| {
        for k in 0..segments {
            let (a0, a1) = (angle(k), angle(k + 1));
            if inner > 0.0 {
                quad(
                    triangles,
                    point(height, a0, inner),
                    point(height, a1, inner),
                    point(height, a1, outer),
                    point(height, a0, outer),
                    outward,
                );
            } else {
                let hub = point(height, 0.0, 0.0);
                let (p0, p1, p2) = (point(height, a0, outer), point(height, a1, outer), hub);
                let n = crate::mesh::cross(crate::mesh::sub(p1, p0), crate::mesh::sub(hub, p0));
                if crate::mesh::dot(n, outward) >= 0.0 {
                    triangles.push([p0, p1, p2]);
                } else {
                    triangles.push([p0, p2, p1]);
                }
            }
        }
    };
    let first = |knots: &[(f64, f64)]| knots.first().map(|&(h, r)| (h, r));
    let last = |knots: &[(f64, f64)]| knots.last().map(|&(h, r)| (h, r));
    let (Some((h0, r0)), Some((h1, r1))) = (first(profile), last(profile)) else {
        return Mesh::new(triangles);
    };
    let inner_at = |height: f64| {
        bore.and_then(|knots| {
            if (knots[0].0 - height).abs() <= 1e-9 {
                Some(knots[0].1)
            } else if (knots[knots.len() - 1].0 - height).abs() <= 1e-9 {
                Some(knots[knots.len() - 1].1)
            } else {
                None
            }
        })
    };
    cap(&mut triangles, h0, along(1.0, -1.0), r0, inner_at(h0).unwrap_or(0.0));
    cap(&mut triangles, h1, along(1.0, 1.0), r1, inner_at(h1).unwrap_or(0.0));
    Mesh::new(triangles)
}

/// A quad as two triangles facing `outward` (the desired unit normal's direction).
fn quad(out: &mut Vec<Triangle>, a: Vec3, b: Vec3, c: Vec3, d: Vec3, outward: Vec3) {
    let n = crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a));
    let (t1, t2) = if crate::mesh::dot(n, outward) >= 0.0 { ([a, b, c], [a, c, d]) } else { ([a, c, b], [a, d, c]) };
    out.push(t1);
    out.push(t2);
}

/// A vertical wall over the plan edge `p`→`q` from `z0` to `z1`, facing outward from the plan.
fn plan_wall(out: &mut Vec<Triangle>, p: P2, q: P2, z0: f64, z1: f64, offset: Vec3) {
    let at = |x: f64, y: f64, z: f64| [x + offset[0], y + offset[1], z + offset[2]];
    let outward = [q[1] - p[1], -(q[0] - p[0]), 0.0];
    quad(out, at(p[0], p[1], z0), at(q[0], q[1], z0), at(q[0], q[1], z1), at(p[0], p[1], z1), outward);
}

/// A flat face of the plan polygon `poly` at `z`, facing up (`up`) or down.
fn plan_face(out: &mut Vec<Triangle>, poly: &[P2], z: f64, up: bool, offset: Vec3) {
    let at = |p: P2| [p[0] + offset[0], p[1] + offset[1], z + offset[2]];
    for [a, b, c] in triangulate(poly, &[]) {
        let t = [at(a), at(b), at(c)];
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        out.push(if (n[2] > 0.0) == up { t } else { [t[0], t[2], t[1]] });
    }
}

/// A vertical wall whose plan is the polygon `profile` in (y, z) at `x`, facing `dir` (±X),
/// fanned from the first corner (for convex profiles).
/// A face at constant `x` given its (y, z) polygon, triangulated as a polygon (not a fan, so
/// profiles with an arc notch are exact).
fn x_face(out: &mut Vec<Triangle>, x: f64, poly: &[P2], dir: f64, offset: Vec3) {
    let at = |p: P2| [x + offset[0], p[0] + offset[1], p[1] + offset[2]];
    for [a, b, c] in triangulate(poly, &[]) {
        let t = [at(a), at(b), at(c)];
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        out.push(if (n[0] > 0.0) == (dir > 0.0) { t } else { [t[0], t[2], t[1]] });
    }
}
/// A face at constant `y` given its (x, z) polygon, triangulated as a polygon (not a fan, so
/// profiles with an arc notch are exact), facing `dir` (±Y).
fn y_face(out: &mut Vec<Triangle>, y: f64, poly: &[P2], dir: f64, offset: Vec3) {
    let at = |p: P2| [p[0] + offset[0], y + offset[1], p[1] + offset[2]];
    for [a, b, c] in triangulate(poly, &[]) {
        let t = [at(a), at(b), at(c)];
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        out.push(if (n[1] > 0.0) == (dir > 0.0) { t } else { [t[0], t[2], t[1]] });
    }
}
fn x_wall(out: &mut Vec<Triangle>, x: f64, profile: &[P2], dir: f64, offset: Vec3) {
    let at = |p: P2| [x + offset[0], p[0] + offset[1], p[1] + offset[2]];
    for i in 1..profile.len() - 1 {
        let (a, b, c) = (profile[0], profile[i], profile[i + 1]);
        let t = [at(a), at(b), at(c)];
        let n = crate::mesh::cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
        out.push(if (n[0] > 0.0) == (dir > 0.0) { t } else { [t[0], t[2], t[1]] });
    }
}

/// A combined test part: an L plan (60×40, the arm x ∈ [20, 60], y ∈ [0, 15] low), high half
/// (x ≤ 30) at z = 30, low half at z = 10 — neither axis gives a prism, so the combined
/// recogniser takes it (roadmap 3.12). Moved by `offset`.
#[must_use]
pub fn stepped_l(offset: Vec3) -> Mesh {
    const L_PLAN: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const HIGH: [[f64; 2]; 6] = [[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const LOW: [[f64; 2]; 4] = [[30.0, 0.0], [60.0, 0.0], [60.0, 15.0], [30.0, 15.0]];
    let mut t: Vec<Triangle> = Vec::new();
    plan_face(&mut t, &L_PLAN, 0.0, false, offset);
    plan_face(&mut t, &LOW, 10.0, true, offset);
    plan_face(&mut t, &HIGH, 30.0, true, offset);
    x_wall(&mut t, 0.0, &[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], -1.0, offset);
    x_wall(&mut t, 20.0, &[[15.0, 0.0], [40.0, 0.0], [40.0, 30.0], [15.0, 30.0]], 1.0, offset);
    x_wall(&mut t, 30.0, &[[0.0, 10.0], [15.0, 10.0], [15.0, 30.0], [0.0, 30.0]], 1.0, offset);
    plan_wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, 10.0, offset);
    plan_wall(&mut t, [60.0, 0.0], [60.0, 15.0], 0.0, 10.0, offset);
    plan_wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, 10.0, offset);
    plan_wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, 30.0, offset);
    Mesh::new(t)
}

/// The stepped L of [`stepped_l`] with a round of radius `r` or a 45° chamfer of leg `r`
/// (`chamfer`) on the mid-height step edge (y = 15, z = 10, x from 30 to 60), `segments` facets
/// across the round. The end faces at x = 30 and x = 60 carry the treatment's end profile.
#[must_use]
pub fn stepped_l_step_edge(r: f64, chamfer: bool, segments: usize, offset: Vec3) -> Mesh {
    const L_PLAN: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const HIGH: [[f64; 2]; 6] = [[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    // The low top shrinks by r in y where the step edge is treated.
    let low = [[30.0, 0.0], [60.0, 0.0], [60.0, 15.0 - r], [30.0, 15.0 - r]];
    // The treatment's profile in (y, z): from the wall's tangent (15, 10 - r) to the floor's
    // tangent (15 - r, 10) — a quarter arc about (15 - r, 10 - r), or one straight leg.
    let n_seg = if chamfer { 1 } else { segments };
    let mut band: Vec<P2> = Vec::new();
    for k in 0..=n_seg {
        let f = k as f64 / n_seg as f64;
        band.push(if chamfer {
            [15.0 - r * f, 10.0 - r + r * f]
        } else {
            let phi = std::f64::consts::FRAC_PI_2 * f;
            [15.0 - r + r * phi.cos(), 10.0 - r + r * phi.sin()]
        });
    }
    let mut t: Vec<Triangle> = Vec::new();
    plan_face(&mut t, &L_PLAN, 0.0, false, offset);
    plan_face(&mut t, &low, 10.0, true, offset);
    plan_face(&mut t, &HIGH, 30.0, true, offset);
    x_wall(&mut t, 0.0, &[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], -1.0, offset);
    x_wall(&mut t, 20.0, &[[15.0, 0.0], [40.0, 0.0], [40.0, 30.0], [15.0, 30.0]], 1.0, offset);
    // The face at x = 30 (between the high and the low region): the rectangle above the step,
    // plus the carved corner below it (the band's end profile), each within its own z range.
    x_face(&mut t, 30.0, &[[0.0, 10.0], [15.0, 10.0], [15.0, 30.0], [0.0, 30.0]], 1.0, offset);
    let mut notch: Vec<P2> = vec![[15.0, 10.0], [15.0 - r, 10.0]];
    notch.extend(band.iter().rev().copied());
    x_face(&mut t, 30.0, &notch, 1.0, offset);
    // The face at x = 60 (the low block's end): the rectangle below the band, plus the band's end
    // profile above it.
    x_face(&mut t, 60.0, &[[0.0, 0.0], [15.0, 0.0], [15.0, 10.0 - r], [0.0, 10.0 - r]], 1.0, offset);
    let mut top: Vec<P2> = vec![[0.0, 10.0 - r], [15.0, 10.0 - r]];
    top.extend(band.iter().copied());
    top.push([0.0, 10.0]);
    x_face(&mut t, 60.0, &top, 1.0, offset);
    plan_wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, 10.0, offset);
    // The wall at y = 15 below the step edge stops r short of the floor.
    plan_wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, 10.0 - r, offset);
    plan_wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, 30.0, offset);
    // The treatment's band along x from 30 to 60.
    let at = |x: f64, y: f64, z: f64| [x + offset[0], y + offset[1], z + offset[2]];
    for k in 0..n_seg {
        let (y0, z0) = (band[k][0], band[k][1]);
        let (y1, z1) = (band[k + 1][0], band[k + 1][1]);
        let outward = [0.0, f64::midpoint(y0, y1) - (15.0 - r), f64::midpoint(z0, z1) - (10.0 - r)];
        quad(&mut t, at(30.0, y0, z0), at(30.0, y1, z1), at(60.0, y1, z1), at(60.0, y0, z0), outward);
    }
    Mesh::new(t)
}

/// A stack of bands — each its counter-clockwise `outline` extruded from `from` to `to` — with
/// the round `holes` (centre and diameter) right through every band, moved by `offset`. Meshed
/// as a CAD exporter would: a bottom face and a cap at each band boundary (each shelf the lower
/// band's section with the band above's footprint and the holes as openings), vertical walls,
/// each hole's ring faceted into `segments` corners.
///
/// # Panics
///
/// If there is no band, or an outline with its openings does not form a simple polygon with
/// holes (the triangulation finds no ear or no bridge to a hole).
#[must_use]
pub fn stack(bands: &[(Vec<P2>, f64, f64)], holes: &[(P2, f64)], segments: usize, offset: Vec3) -> Mesh {
    let at = |p: P2, h: f64| [p[0] + offset[0], p[1] + offset[1], h + offset[2]];
    let rings: Vec<Vec<P2>> = holes
        .iter()
        .map(|&([x, y], d)| {
            (0..segments)
                .map(|i| {
                    let a = 2.0 * PI * i as f64 / segments as f64;
                    [x + d / 2.0 * a.cos(), y + d / 2.0 * a.sin()]
                })
                .collect()
        })
        .collect();
    let mut triangles: Vec<Triangle> = Vec::new();
    let first = bands.first().expect("at least one band");
    for [a, b, c] in triangulate(&first.0, &rings) {
        triangles.push([at(a, first.1), at(c, first.1), at(b, first.1)]);
    }
    for (k, (outline, _, to)) in bands.iter().enumerate() {
        // An internal shelf carries only the band above's footprint as its opening: every hole
        // runs through that band too, so its ring lies inside the footprint already. The top
        // face carries the holes themselves.
        let openings = if k + 1 < bands.len() { vec![bands[k + 1].0.clone()] } else { rings.clone() };
        for [a, b, c] in triangulate(outline, &openings) {
            triangles.push([at(a, *to), at(b, *to), at(c, *to)]);
        }
    }
    // Walls per band: the outline counter-clockwise and each hole's ring clockwise both give
    // outward walls with the same winding, as in `prism`.
    let reversed: Vec<Vec<P2>> = rings.iter().map(|ring| ring.iter().rev().copied().collect()).collect();
    for (outline, from, to) in bands {
        for ring in std::iter::once(outline.as_slice()).chain(reversed.iter().map(Vec::as_slice)) {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                triangles.push([at(a, *from), at(b, *from), at(b, *to)]);
                triangles.push([at(a, *from), at(b, *to), at(a, *to)]);
            }
        }
    }
    Mesh::new(triangles)
}

/// A rectangular box `x` by `y` by `z` with all twelve edges rounded with radius `r` (the
/// Minkowski sum of the inner box and a ball of radius `r`), moved by `offset`, tessellated the
/// way CAD exporters do it: six inset rectangular faces, twelve quarter cylinders and eight
/// sphere octants, each faceted with about `segments` facets per quarter circle.
///
/// # Panics
///
/// If `r` is not smaller than half the smallest side.
#[must_use]
#[allow(clippy::too_many_lines)] // the three patch kinds, read best in one piece
pub fn rounded_box(x: f64, y: f64, z: f64, r: f64, segments: usize, offset: Vec3) -> Mesh {
    assert!(2.0 * r < x.min(y).min(z), "the fillet radius must be under half the smallest side");
    let size = [x, y, z];
    let at = |p: Vec3| [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
    let mut triangles: Vec<Triangle> = Vec::new();

    // One planar face: the rectangle inset by `r` in the plane spanned by axes `a` and `b`, at
    // the fixed coordinate `fixed` on axis `c`, each side faceted into `segments` segments so the
    // ring's edges pair with the quarter cylinders' ends. `flip` turns the winding for the
    // face's outward side.
    let mut face = |a: usize, b: usize, c: usize, fixed: f64, flip: bool| {
        let (lo_a, hi_a) = (r, size[a] - r);
        let (lo_b, hi_b) = (r, size[b] - r);
        let corners = [[lo_a, lo_b], [hi_a, lo_b], [hi_a, hi_b], [lo_a, hi_b]];
        // The ring stays counter-clockwise; `flip` turns the emitted triangles instead.
        let n = segments.max(1);
        let mut ring: Vec<P2> = Vec::with_capacity(4 * n);
        for i in 0..4 {
            let (p, q) = (corners[i], corners[(i + 1) % 4]);
            for j in 0..n {
                #[allow(clippy::cast_precision_loss)]
                let t = j as f64 / n as f64;
                ring.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
            }
        }
        let project = |p: P2| {
            let mut q = [0.0; 3];
            q[a] = p[0];
            q[b] = p[1];
            q[c] = fixed;
            at(q)
        };
        for [p, q, s] in triangulate(&ring, &[]) {
            let (p, q, s) = (project(p), project(q), project(s));
            if flip {
                triangles.push([p, s, q]);
            } else {
                triangles.push([p, q, s]);
            }
        }
    };
    // Top (+Z) and bottom (-Z) faces, in the XY plane.
    face(0, 1, 2, z, false);
    face(0, 1, 2, 0.0, true);
    // Front (-Y) and back (+Y), in the XZ plane: CCW in (x, z) faces -Y.
    face(0, 2, 1, 0.0, false);
    face(0, 2, 1, y, true);
    // Left (-X) and right (+X), in the YZ plane: CCW in (y, z) faces +X.
    face(1, 2, 0, x, false);
    face(1, 2, 0, 0.0, true);

    // One quarter cylinder along axis `a` at the edge where axis `b` is on side `sb` and axis
    // `c` on side `sc` (-1: the low face, +1: the high face).
    let mut edge = |a: usize, b: usize, c: usize, sb: f64, sc: f64| {
        let wall_b = if sb < 0.0 { 0.0 } else { size[b] };
        let c2 = if sc < 0.0 { r } else { size[c] - r };
        let lo = r;
        let hi = size[a] - r;
        let point = |t: f64, phi: f64| {
            let mut p = [0.0; 3];
            p[a] = lo + t * (hi - lo);
            p[b] = wall_b - sb * r * (1.0 - phi.cos());
            p[c] = c2 + sc * r * phi.sin();
            at(p)
        };
        let n = segments.max(1);
        for i in 0..n {
            for j in 0..n {
                let (t0, t1) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
                let (p0, p1) = (j as f64 / n as f64 * PI / 2.0, (j + 1) as f64 / n as f64 * PI / 2.0);
                let (q00, q10, q11, q01) = (point(t0, p0), point(t1, p0), point(t1, p1), point(t0, p1));
                // The winding faces outward when the two sides' signs differ.
                if sb * sc < 0.0 {
                    triangles.push([q00, q10, q11]);
                    triangles.push([q00, q11, q01]);
                } else {
                    triangles.push([q00, q11, q10]);
                    triangles.push([q00, q01, q11]);
                }
            }
        }
    };
    // The four edges along each axis: the two sides of each of the other two axes.
    for a in 0..3 {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        for sb in [-1.0, 1.0] {
            for sc in [-1.0, 1.0] {
                edge(a, b, c, sb, sc);
            }
        }
    }

    // One sphere octant at the corner where each axis is on side `s` (-1: 0, +1: size).
    let mut corner = |sx: f64, sy: f64, sz: f64| {
        let centre =
            [if sx < 0.0 { r } else { size[0] - r }, if sy < 0.0 { r } else { size[1] - r }, if sz < 0.0 { r } else { size[2] - r }];
        let point = |u: f64, v: f64| {
            at([centre[0] + sx * r * u.sin() * v.cos(), centre[1] + sy * r * u.sin() * v.sin(), centre[2] + sz * r * u.cos()])
        };
        let n = segments.max(1);
        for i in 0..n {
            for j in 0..n {
                let (u0, u1) = (i as f64 / n as f64 * PI / 2.0, (i + 1) as f64 / n as f64 * PI / 2.0);
                let (v0, v1) = (j as f64 / n as f64 * PI / 2.0, (j + 1) as f64 / n as f64 * PI / 2.0);
                let (q00, q10, q11, q01) = (point(u0, v0), point(u1, v0), point(u1, v1), point(u0, v1));
                // The winding faces outward when an even number of sides are low.
                if sx * sy * sz > 0.0 {
                    triangles.push([q00, q10, q11]);
                    triangles.push([q00, q11, q01]);
                } else {
                    triangles.push([q00, q11, q10]);
                    triangles.push([q00, q01, q11]);
                }
            }
        }
    };
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                corner(sx, sy, sz);
            }
        }
    }

    Mesh::new(triangles)
}

/// Each hole as a counter-clockwise polygon of `segments` corners on its circle.
pub(crate) fn rings(holes: &[HoleSpec], segments: usize) -> Vec<Vec<P2>> {
    holes
        .iter()
        .map(|h| {
            (0..segments)
                .map(|i| 2.0 * PI * i as f64 / segments as f64)
                .map(|a| [h.x + h.d / 2.0 * a.cos(), h.y + h.d / 2.0 * a.sin()])
                .collect()
        })
        .collect()
}

/// The outline through `corners` (counter-clockwise) with corner `i` rounded with radius
/// `radii[i]` (`0` or missing for a sharp corner), each arc faceted like a circle of `segments`
/// facets (at least one facet per corner).
pub(crate) fn rounded(corners: &[P2], radii: &[f64], segments: usize) -> Vec<P2> {
    let n = corners.len();
    let mut out = Vec::new();
    for i in 0..n {
        let r = radii.get(i).copied().unwrap_or(0.0);
        if r <= 0.0 {
            out.push(corners[i]);
            continue;
        }
        let (a, c, b) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
        let unit = |p: P2, q: P2| {
            let len = (q[0] - p[0]).hypot(q[1] - p[1]);
            [(q[0] - p[0]) / len, (q[1] - p[1]) / len]
        };
        let (d1, d2) = (unit(a, c), unit(c, b));
        let turn = (d1[0] * d2[1] - d1[1] * d2[0]).atan2(d1[0] * d2[0] + d1[1] * d2[1]);
        let t = r * (turn.abs() / 2.0).tan();
        let start = [c[0] - d1[0] * t, c[1] - d1[1] * t];
        // The centre lies to the left of the incoming side for an outside corner, to its right
        // for an inside one.
        let side = r * turn.signum();
        let centre = [start[0] - d1[1] * side, start[1] + d1[0] * side];
        #[allow(clippy::cast_sign_loss)] // a share of `segments`, never negative
        let facets = ((segments as f64 * turn.abs() / (2.0 * PI)).round() as usize).max(1);
        let (sx, sy) = (start[0] - centre[0], start[1] - centre[1]);
        for j in 0..=facets {
            let angle = turn * j as f64 / facets as f64;
            let (sin, cos) = angle.sin_cos();
            out.push([centre[0] + sx * cos - sy * sin, centre[1] + sx * sin + sy * cos]);
        }
    }
    out
}

fn orient(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn same(p: P2, q: P2) -> bool {
    p[0].to_bits() == q[0].to_bits() && p[1].to_bits() == q[1].to_bits()
}

/// Whether segment `a b` crosses an edge of `ring` other than at a shared corner.
fn crosses(a: P2, b: P2, ring: &[P2]) -> bool {
    (0..ring.len()).any(|i| {
        let (c, d) = (ring[i], ring[(i + 1) % ring.len()]);
        if [c, d].iter().any(|p| same(*p, a) || same(*p, b)) {
            return false;
        }
        let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
        o1 * o2 < 0.0 && o3 * o4 < 0.0
    })
}

/// [`rounded_box`] with round through holes along Z (each `(x, y, d)`, faceted with
/// `hole_segments` corners) cut through its top and bottom caps, which must lie clear of the
/// rounds: the caps are the inner rectangle with the holes' loops, the rim as in
/// [`rounded_box`], the holes' walls vertical.
///
/// # Panics
///
/// As [`rounded_box`].
#[must_use]
pub fn rounded_box_with_holes(x: f64, y: f64, z: f64, r: f64, holes: &[(f64, f64, f64)], segments: usize, hole_segments: usize) -> Mesh {
    let n = segments.max(1);
    let corners = [[r, r], [x - r, r], [x - r, y - r], [r, y - r]];
    let mut ring: Vec<P2> = Vec::with_capacity(4 * n);
    for i in 0..4 {
        let (p, q) = (corners[i], corners[(i + 1) % 4]);
        for j in 0..n {
            #[allow(clippy::cast_precision_loss)]
            let t = j as f64 / n as f64;
            ring.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let openings: Vec<Vec<P2>> = holes
        .iter()
        .map(|&(hx, hy, d)| {
            (0..hole_segments)
                .map(|k| 2.0 * PI * k as f64 / hole_segments as f64)
                .map(|a| [hx + d / 2.0 * a.cos(), hy + d / 2.0 * a.sin()])
                .collect()
        })
        .collect();
    let mut mesh = rounded_box(x, y, z, r, segments, [0.0; 3]);
    // The top and bottom caps come first in rounded_box's triangles; replace them with holed ones.
    mesh.triangles.drain(..2 * (4 * n - 2));
    for [a, b, c] in triangulate(&ring, &openings) {
        mesh.triangles.push([[a[0], a[1], z], [b[0], b[1], z], [c[0], c[1], z]]);
        mesh.triangles.push([[a[0], a[1], 0.0], [c[0], c[1], 0.0], [b[0], b[1], 0.0]]);
    }
    for opening in &openings {
        let rev: Vec<P2> = opening.iter().rev().copied().collect();
        for i in 0..rev.len() {
            let (a, b) = (rev[i], rev[(i + 1) % rev.len()]);
            mesh.triangles.push([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], z]]);
            mesh.triangles.push([[a[0], a[1], 0.0], [b[0], b[1], z], [a[0], a[1], z]]);
        }
    }
    mesh
}

/// Ear clipping, after bridging each hole into the outline from its rightmost corner.
pub(crate) fn triangulate(outline: &[P2], holes: &[Vec<P2>]) -> Vec<[P2; 3]> {
    try_triangulate(outline, holes).expect("a simple polygon always has an ear")
}

/// [`triangulate`] for rings read from a mesh: `None` where a hole sees no outline corner or the
/// polygon has no ear left (it was not simple), instead of a panic. The outline runs
/// counter-clockwise, as do the holes.
pub(crate) fn try_triangulate(outline: &[P2], holes: &[Vec<P2>]) -> Option<Vec<[P2; 3]>> {
    let n = outline.len();
    if n < 3 {
        return None;
    }
    if holes.is_empty() && (0..n).all(|i| orient(outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]) > 0.0) {
        // A convex outline: a fan from its first corner (and no cubic ear search for test
        // outlines of thousands of corners).
        return Some((1..n - 1).map(|i| [outline[0], outline[i], outline[i + 1]]).collect());
    }
    let max_x = |ring: &[P2]| ring.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let mut holes: Vec<Vec<P2>> = holes.iter().map(|h| h.iter().rev().copied().collect()).collect();
    holes.sort_by(|a, b| max_x(b).total_cmp(&max_x(a)));
    let mut poly = outline.to_vec();
    for k in 0..holes.len() {
        let hole = &holes[k];
        let m = (0..hole.len()).max_by(|&a, &b| hole[a][0].total_cmp(&hole[b][0]))?;
        let from = hole[m];
        let mut candidates: Vec<usize> = (0..poly.len()).collect();
        let dist = |p: P2| (p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2);
        candidates.sort_by(|&a, &b| dist(poly[a]).total_cmp(&dist(poly[b])));
        let bridge =
            candidates.into_iter().find(|&p| !crosses(from, poly[p], &poly) && holes[k..].iter().all(|h| !crosses(from, poly[p], h)))?;
        let mut merged = poly[..=bridge].to_vec();
        merged.extend(hole[m..].iter().chain(&hole[..=m]));
        merged.extend_from_slice(&poly[bridge..]);
        poly = merged;
    }

    let mut out = Vec::new();
    while poly.len() > 3 {
        let n = poly.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            orient(a, b, c) > 0.0
                && poly.iter().all(|&p| {
                    same(p, a) || same(p, b) || same(p, c) || !(orient(a, b, p) >= 0.0 && orient(b, c, p) >= 0.0 && orient(c, a, p) >= 0.0)
                })
        })?;
        out.push([poly[(ear + n - 1) % n], poly[ear], poly[(ear + 1) % n]]);
        poly.remove(ear);
    }
    out.push([poly[0], poly[1], poly[2]]);
    Some(out)
}

/// A stepped L whose mid-height step edge at y = 15 is rounded only over x ∈ [30, 40] and
/// x ∈ [50, 60] — an internal gap the recogniser must refuse to treat as one whole-edge round
/// (the emitted fillet selects the whole edge). Moved by `offset`.
#[must_use]
pub fn stepped_l_step_edge_gap(r: f64, segments: usize, offset: Vec3) -> Mesh {
    const L_PLAN: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const HIGH: [[f64; 2]; 6] = [[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const H: f64 = 10.0;
    // The treatment's profile in (y, z): a quarter arc about (15 - r, 10 - r).
    let mut band: Vec<P2> = Vec::new();
    for k in 0..=segments {
        let phi = std::f64::consts::FRAC_PI_2 * (k as f64 / segments as f64);
        band.push([15.0 - r + r * phi.cos(), 10.0 - r + r * phi.sin()]);
    }
    // The low top at z = 10: inset by r in y over the treated portions, full in the gap.
    let low =
        [[30.0, 0.0], [60.0, 0.0], [60.0, 15.0 - r], [50.0, 15.0 - r], [50.0, 15.0], [40.0, 15.0], [40.0, 15.0 - r], [30.0, 15.0 - r]];
    let mut t: Vec<Triangle> = Vec::new();
    plan_face(&mut t, &L_PLAN, 0.0, false, offset);
    plan_face(&mut t, &low, H, true, offset);
    plan_face(&mut t, &HIGH, 30.0, true, offset);
    x_wall(&mut t, 0.0, &[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], -1.0, offset);
    x_wall(&mut t, 20.0, &[[15.0, 0.0], [40.0, 0.0], [40.0, 30.0], [15.0, 30.0]], 1.0, offset);
    x_wall(&mut t, 30.0, &[[0.0, H], [15.0, H], [15.0, 30.0], [0.0, 30.0]], 1.0, offset);
    // The notch faces at the treated portions' ends (the carved corner square minus the band's
    // end disk), facing into the carved side.
    let mut notch: Vec<P2> = vec![[15.0, H], [15.0 - r, H]];
    notch.extend(band.iter().rev().copied());
    x_face(&mut t, 30.0, &notch, 1.0, offset);
    x_face(&mut t, 40.0, &notch, -1.0, offset);
    x_face(&mut t, 50.0, &notch, 1.0, offset);
    // The face at x = 60 (the low block's end): the rectangle below the band, plus the band's end
    // profile above it.
    x_face(&mut t, 60.0, &[[0.0, 0.0], [15.0, 0.0], [15.0, H - r], [0.0, H - r]], 1.0, offset);
    let mut top: Vec<P2> = vec![[0.0, H - r], [15.0, H - r]];
    top.extend(band.iter().copied());
    top.push([0.0, H]);
    x_face(&mut t, 60.0, &top, 1.0, offset);
    plan_wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [30.0, 0.0], [60.0, 0.0], 0.0, H, offset);
    // The wall at y = 15: below the band over the treated portions, full height in the gap.
    plan_wall(&mut t, [40.0, 15.0], [30.0, 15.0], 0.0, H - r, offset);
    plan_wall(&mut t, [50.0, 15.0], [40.0, 15.0], 0.0, H, offset);
    plan_wall(&mut t, [60.0, 15.0], [50.0, 15.0], 0.0, H - r, offset);
    plan_wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, 30.0, offset);
    // The treatment's bands along x over the two treated portions.
    let at = |x: f64, y: f64, z: f64| [x + offset[0], y + offset[1], z + offset[2]];
    for &(from, to) in &[(30.0, 40.0), (50.0, 60.0)] {
        for k in 0..segments {
            let (y0, z0) = (band[k][0], band[k][1]);
            let (y1, z1) = (band[k + 1][0], band[k + 1][1]);
            let outward = [0.0, f64::midpoint(y0, y1) - (15.0 - r), f64::midpoint(z0, z1) - (H - r)];
            quad(&mut t, at(from, y0, z0), at(from, y1, z1), at(to, y1, z1), at(to, y0, z0), outward);
        }
    }
    Mesh::new(t)
}

/// The stepped L of [`stepped_l`] with a round of radius `r` on the mid-height step edge around
/// the low block's corner at (60, 15): strips along y = 15 (x from 30 to 60 - r) and along
/// x = 60 (y from 0 to 15 - r), a sphere-octant blend at the corner, and mitre end caps at
/// x = 30 and y = 0. `segments` facets across each strip and the blend.
#[must_use]
pub fn stepped_l_step_corner(r: f64, segments: usize, offset: Vec3) -> Mesh {
    const H: f64 = 10.0;
    const L_PLAN: [[f64; 2]; 6] = [[0.0, 0.0], [60.0, 0.0], [60.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    const HIGH: [[f64; 2]; 6] = [[0.0, 0.0], [30.0, 0.0], [30.0, 15.0], [20.0, 15.0], [20.0, 40.0], [0.0, 40.0]];
    let mut t: Vec<Triangle> = Vec::new();
    plan_face(&mut t, &L_PLAN, 0.0, false, offset);
    plan_face(&mut t, &HIGH, 30.0, true, offset);
    // The low block's top at z = 10: inset by r on the two treated sides (the blend meets it at
    // the single point (60 - r, 15 - r, 10)).
    let cx = 60.0 - r;
    let cy = 15.0 - r;
    plan_face(&mut t, &[[30.0, 0.0], [cx, 0.0], [cx, cy], [30.0, cy]], H, true, offset);
    // The untouched walls.
    x_wall(&mut t, 0.0, &[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], -1.0, offset);
    x_wall(&mut t, 20.0, &[[15.0, 0.0], [40.0, 0.0], [40.0, 30.0], [15.0, 30.0]], 1.0, offset);
    x_wall(&mut t, 30.0, &[[0.0, H], [15.0, H], [15.0, 30.0], [0.0, 30.0]], 1.0, offset);
    plan_wall(&mut t, [0.0, 0.0], [30.0, 0.0], 0.0, 30.0, offset);
    // The y = 0 wall of the low block, with the x = 60 strip's carved corner (the square minus
    // the strip's end disk) left open for the strip's own end arc.
    {
        let mut wall: Vec<P2> = vec![[30.0, 0.0], [60.0, 0.0], [60.0, H - r]];
        for k in 1..=segments {
            let a = std::f64::consts::FRAC_PI_2 * (k as f64 / segments as f64);
            wall.push([60.0 - r + r * a.cos(), H - r + r * a.sin()]);
        }
        wall.push([30.0, H]);
        y_face(&mut t, 0.0, &wall, -1.0, offset);
    }
    plan_wall(&mut t, [30.0, 15.0], [20.0, 15.0], 0.0, 30.0, offset);
    plan_wall(&mut t, [20.0, 40.0], [0.0, 40.0], 0.0, 30.0, offset);
    // The walls below the treated step edges stop r short of the floor.
    plan_wall(&mut t, [60.0, 15.0], [30.0, 15.0], 0.0, H - r, offset);
    plan_wall(&mut t, [60.0, 0.0], [60.0, 15.0], 0.0, H - r, offset);
    // At x = 30 the low block borders the high one below the step (interior, no face); where the
    // y = 15 strip's end disk is carved, the corner square minus the disk is a boundary facing -X.
    {
        let mut notch: Vec<P2> = vec![[15.0, H - r], [15.0, H], [15.0 - r, H]];
        for k in (1..segments).rev() {
            let a = std::f64::consts::FRAC_PI_2 * (k as f64 / segments as f64);
            notch.push([15.0 - r + r * a.cos(), H - r + r * a.sin()]);
        }
        x_face(&mut t, 30.0, &notch, 1.0, offset);
    }
    // The strips: quarter cylinders along X at (y = 15 - r, z = H - r) and along Y at
    // (x = 60 - r, z = H - r), from the wall's tangent to the floor's tangent.
    let at = |x: f64, y: f64, z: f64| [x + offset[0], y + offset[1], z + offset[2]];
    let strip = |t: &mut Vec<Triangle>, axis_x: bool, fixed: f64, from: f64, to: f64, outward_sign: f64| {
        for k in 0..segments {
            let (f0, f1) = (k as f64 / segments as f64, (k + 1) as f64 / segments as f64);
            let phi = |f: f64| std::f64::consts::FRAC_PI_2 * f;
            // Corner centre in the across-z plane, tangent points at phi = 0 and pi/2.
            let (a0, a1) = (fixed - r + r * phi(f0).cos(), H - r + r * phi(f0).sin());
            let (b0, b1) = (fixed - r + r * phi(f1).cos(), H - r + r * phi(f1).sin());
            let (p0, p1) = if axis_x { ((from, a0, a1), (to, a0, a1)) } else { ((a0, from, a1), (a0, to, a1)) };
            let (q0, q1) = if axis_x { ((from, b0, b1), (to, b0, b1)) } else { ((b0, from, b1), (b0, to, b1)) };
            let outward = if axis_x {
                [0.0, outward_sign * f64::midpoint(a0, b0) - (fixed - r), f64::midpoint(a1, b1) - (H - r)]
            } else {
                [outward_sign * f64::midpoint(a0, b0) - (fixed - r), 0.0, f64::midpoint(a1, b1) - (H - r)]
            };
            quad(t, at(p0.0, p0.1, p0.2), at(q0.0, q0.1, q0.2), at(q1.0, q1.1, q1.2), at(p1.0, p1.1, p1.2), outward);
        }
    };
    strip(&mut t, true, 15.0, 30.0, 60.0 - r, 1.0);
    strip(&mut t, false, 60.0, 0.0, 15.0 - r, 1.0);
    // The corner blend's bottom: at z = H - r the carved corner square minus the sphere's disk.
    {
        let mut corner: Vec<P2> = vec![[60.0, 15.0 - r], [60.0, 15.0], [60.0 - r, 15.0]];
        for k in (1..segments).rev() {
            let a = std::f64::consts::FRAC_PI_2 * (k as f64 / segments as f64);
            corner.push([60.0 - r + r * a.cos(), 15.0 - r + r * a.sin()]);
        }
        plan_face(&mut t, &corner, H - r, true, offset);
    }
    // The corner blend: the sphere octant about (60 - r, 15 - r, H - r), x >= 60 - r etc.
    let centre = [60.0 - r + offset[0], 15.0 - r + offset[1], H - r + offset[2]];
    let uv = |i: usize, j: usize| {
        let u = std::f64::consts::FRAC_PI_2 * (i as f64 / segments as f64);
        let v = std::f64::consts::FRAC_PI_2 * (j as f64 / segments as f64);
        [centre[0] + r * u.sin() * v.cos(), centre[1] + r * u.sin() * v.sin(), centre[2] + r * u.cos()]
    };
    for i in 1..segments {
        for j in 0..segments {
            let (a, b, c, d) = (uv(i, j), uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1));
            let outward = [
                f64::midpoint(f64::midpoint(a[0], b[0]), f64::midpoint(c[0], d[0])) - centre[0],
                f64::midpoint(f64::midpoint(a[1], b[1]), f64::midpoint(c[1], d[1])) - centre[1],
                f64::midpoint(f64::midpoint(a[2], b[2]), f64::midpoint(c[2], d[2])) - centre[2],
            ];
            quad(&mut t, a, b, c, d, outward);
        }
    }
    // The fan from the top point uv(0, *) to the first row closes the octant.
    let top = uv(0, 0);
    for j in 0..segments {
        let (a, b) = (uv(1, j), uv(1, j + 1));
        let n = crate::mesh::cross(crate::mesh::sub(a, top), crate::mesh::sub(b, top));
        let outward = [n[0], n[1], n[2]];
        let t1 = if crate::mesh::dot(n, outward) >= 0.0 { [top, a, b] } else { [top, b, a] };
        t.push(t1);
    }
    Mesh::new(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::Axis;

    /// The mesh's signed volume: positive when every closed surface faces outward, shrunken by
    /// every inverted band.
    fn signed_volume(mesh: &Mesh) -> f64 {
        mesh.triangles.iter().map(|tri| crate::mesh::dot(tri[0], crate::mesh::cross(tri[1], tri[2])) / 6.0).sum()
    }

    #[test]
    fn the_seam_band_keeps_its_winding() {
        // The last segment's angles straddle the wrap: their midpoint points opposite the
        // band, so a wrapped-seam normal inverts the closing outer (and bore) band and shrinks
        // the signed volume by more than one per cent (1547.87 instead of 1569.67).
        let solid = revolve(Axis::Z, [0.0, 0.0], &[(0.0, 5.0), (20.0, 5.0)], None, 96);
        let expected = std::f64::consts::PI * 5.0 * 5.0 * 20.0;
        let volume = signed_volume(&solid);
        assert!((volume - expected).abs() / expected < 1e-3, "signed volume {volume} instead of {expected}");
        let tube = revolve(Axis::Z, [0.0, 0.0], &[(0.0, 5.0), (20.0, 5.0)], Some(&[(0.0, 2.0), (20.0, 2.0)]), 96);
        let expected = std::f64::consts::PI * (5.0 * 5.0 - 2.0 * 2.0) * 20.0;
        let volume = signed_volume(&tube);
        assert!((volume - expected).abs() / expected < 1e-3, "signed bore volume {volume} instead of {expected}");
    }

    #[test]
    fn shoulders_face_the_material() {
        // Two knots at one height make a horizontal shoulder whose triangles are orthogonal
        // to every radial direction: a radial normal never applied the inward flip and wound
        // the bore shoulder like an outer one. A bore stepping 2 → 4 leaves the material below
        // (the shoulder faces +Z); an outer wall stepping 5 → 7 leaves it above (−Z).
        let bore_step =
            revolve(Axis::Z, [0.0, 0.0], &[(0.0, 5.0), (20.0, 5.0)], Some(&[(0.0, 2.0), (10.0, 2.0), (10.0, 4.0), (20.0, 4.0)]), 96);
        let expected = std::f64::consts::PI * (5.0 * 5.0 - 2.0 * 2.0) * 10.0 + std::f64::consts::PI * (5.0 * 5.0 - 4.0 * 4.0) * 10.0;
        let volume = signed_volume(&bore_step);
        assert!((volume - expected).abs() / expected < 1e-3, "bore shoulder volume {volume} instead of {expected}");
        let outer_step = revolve(Axis::Z, [0.0, 0.0], &[(0.0, 5.0), (10.0, 5.0), (10.0, 7.0), (20.0, 7.0)], None, 96);
        let expected = std::f64::consts::PI * 5.0 * 5.0 * 10.0 + std::f64::consts::PI * 7.0 * 7.0 * 10.0;
        let volume = signed_volume(&outer_step);
        assert!((volume - expected).abs() / expected < 1e-3, "outer shoulder volume {volume} instead of {expected}");
    }
}
