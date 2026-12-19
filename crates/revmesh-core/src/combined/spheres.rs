//! Concave spherical patches set aside before the bands, bores and silhouettes (roadmap 11.3,
//! RM-033): a ball cut into the part — a dimple in a face, in a pocket's floor, across an edge —
//! leaves facets that the top/step band clustering, the bore search or the faces gate would
//! otherwise take, so its spherical cut never reached the cuts stage. Each patch found here is
//! taken out of the facet list and carried as a [`CurvedCut`] with its exact removed volume.
//!
//! A patch is accepted only when it is a sphere throughout (the kinematic fit, then every facet's
//! corners, side middles and centre within the tolerance plus the facet's sagitta of the fitted
//! sphere), concave (every facet faces the centre: a removal, not a dome) and its rim lies on at
//! most one plane per world axis (the faces the ball was cut into), so the removed volume follows
//! exactly from the patch alone. Anything else stays with the readers as before.

use std::collections::HashMap;

use crate::kinematic::KinematicSurface;
use crate::mesh::{Vec3, dot, length, sub};
use crate::recognize::CurvedCut;

use super::PARALLEL;

type Facet = ([Vec3; 3], Vec3);

/// The fewest facets a patch must have: a coarser cap is no sphere to fit.
pub(super) const MIN_FACETS: usize = 8;

/// The least ratio of the smallest to the middle eigenvalue of a patch's normal spread (see
/// [`doubly_curved`]): about 1 for a spherical cap, 0 for a cylinder.
const MIN_BEND: f64 = 0.2;

/// Simpson slices through a ball for its volume within the face planes (even).
const SLICES: usize = 2000;

/// The least the facets' normals must turn across a patch (1 − cos, about 8°).
const MIN_SPREAD: f64 = 0.01;
/// The fewest corners inside a patch's rim: more than a cone's apex.
const MIN_INNER: usize = 3;
/// A facet spanning more grid cells than this is kept on a list every clearance query reads.
const GRID_SPAN: usize = 64;

/// The facets binned by their bounding boxes on a uniform grid, so a ball's clearance check reads
/// the facets near it, not the whole mesh, for each candidate.
struct Grid {
    lo: Vec3,
    cell: Vec3,
    n: usize,
    /// Where each cell's facets start in `facets` (one more entry than cells).
    start: Vec<u32>,
    facets: Vec<u32>,
    /// Facets spanning more than [`GRID_SPAN`] cells.
    big: Vec<u32>,
    /// The last query that listed each facet.
    stamp: Vec<u32>,
    query: u32,
}

impl Grid {
    fn new(all: &[Facet]) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in all.iter().flat_map(|(t, _)| t) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        // About eight facets a cell, at most 64 cells an axis.
        #[allow(clippy::cast_sign_loss)] // a cube root of a count, never negative
        let n = ((all.len() as f64 / 8.0).cbrt().ceil() as usize).clamp(1, 64);
        let cell = [0, 1, 2].map(|k| ((hi[k] - lo[k]) / n as f64).max(f64::MIN_POSITIVE));
        let mut grid =
            Self { lo, cell, n, start: vec![0; n * n * n + 1], facets: Vec::new(), big: Vec::new(), stamp: vec![0; all.len()], query: 0 };
        let spans: Vec<Option<[(usize, usize); 3]>> = all
            .iter()
            .map(|(t, _)| {
                let span = grid.span(
                    [0, 1, 2].map(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)),
                    [0, 1, 2].map(|k| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)),
                );
                (span.iter().map(|(a, b)| b - a + 1).product::<usize>() <= GRID_SPAN).then_some(span)
            })
            .collect();
        for (i, span) in spans.iter().enumerate() {
            match span {
                Some(span) => grid.each_cell(*span, |c, g| g.start[c + 1] += 1),
                None => grid.big.push(u32::try_from(i).unwrap_or(u32::MAX)),
            }
        }
        for c in 0..n * n * n {
            grid.start[c + 1] += grid.start[c];
        }
        let mut fill = grid.start.clone();
        grid.facets = vec![0; grid.start[n * n * n] as usize];
        for (i, span) in spans.iter().enumerate() {
            if let Some(span) = span {
                grid.each_cell(*span, |c, g| {
                    g.facets[fill[c] as usize] = u32::try_from(i).unwrap_or(u32::MAX);
                    fill[c] += 1;
                });
            }
        }
        grid
    }

    /// The cells a box spans, per axis.
    #[allow(clippy::cast_sign_loss)] // clamped at zero first
    fn span(&self, lo: Vec3, hi: Vec3) -> [(usize, usize); 3] {
        let at = |k: usize, v: f64| (((v - self.lo[k]) / self.cell[k]).floor().max(0.0) as usize).min(self.n - 1);
        [0, 1, 2].map(|k| (at(k, lo[k]), at(k, hi[k])))
    }

    fn each_cell(&mut self, span: [(usize, usize); 3], mut f: impl FnMut(usize, &mut Self)) {
        for x in span[0].0..=span[0].1 {
            for y in span[1].0..=span[1].1 {
                for z in span[2].0..=span[2].1 {
                    f((x * self.n + y) * self.n + z, self);
                }
            }
        }
    }

    /// The facets whose cells meet a box, each once (a superset of those meeting the box).
    fn near(&mut self, lo: Vec3, hi: Vec3) -> Vec<usize> {
        self.query += 1;
        let q = self.query;
        let mut out: Vec<usize> = self.big.iter().map(|&i| i as usize).collect();
        let span = self.span(lo, hi);
        for x in span[0].0..=span[0].1 {
            for y in span[1].0..=span[1].1 {
                for z in span[2].0..=span[2].1 {
                    let c = (x * self.n + y) * self.n + z;
                    for &i in &self.facets[self.start[c] as usize..self.start[c + 1] as usize] {
                        if std::mem::replace(&mut self.stamp[i as usize], q) != q {
                            out.push(i as usize);
                        }
                    }
                }
            }
        }
        out
    }
}

/// The curved patches set aside: their curved cuts and the facets they were read from (the
/// silhouettes still see those facets, so a patch's mouth is no opening through the part).
#[derive(Debug, Default)]
pub(super) struct CurvedPatches {
    /// One curved cut per ball.
    pub(super) cuts: Vec<CurvedCut>,
    /// The balls' facets, taken out of the facet list.
    pub(super) facets: Vec<Facet>,
}

/// The facets' shared corners as numbers, and each corner's facets (compressed rows): an index
/// of 4-byte numbers, so a mesh at the recognition ceiling stays well inside the plugin's
/// memory (a map of coordinate keys to lists would hold several times the facets' own bytes).
pub(super) struct Corners {
    /// Each facet's three corner numbers.
    pub(super) of: Vec<[u32; 3]>,
    /// Where each corner's facets start in `facets` (one more entry than corners).
    start: Vec<u32>,
    /// The facets round each corner, corner by corner.
    facets: Vec<u32>,
}

impl Corners {
    pub(super) fn new(facets: &[Facet], tol: f64) -> Self {
        let key = |p: Vec3| p.map(|c| (c / (tol * 0.01)).round() as i64);
        let mut number: HashMap<[i64; 3], u32> = HashMap::new();
        let of: Vec<[u32; 3]> = facets
            .iter()
            .map(|(t, _)| {
                t.map(|p| {
                    let next = u32::try_from(number.len()).unwrap_or(u32::MAX);
                    *number.entry(key(p)).or_insert(next)
                })
            })
            .collect();
        let corners = number.len();
        drop(number);
        let mut start = vec![0u32; corners + 1];
        for c in of.iter().flatten() {
            start[*c as usize + 1] += 1;
        }
        for i in 0..corners {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut round = vec![0u32; of.len() * 3];
        for (i, cs) in of.iter().enumerate() {
            for c in cs {
                round[fill[*c as usize] as usize] = u32::try_from(i).unwrap_or(u32::MAX);
                fill[*c as usize] += 1;
            }
        }
        Self { of, start, facets: round }
    }

    pub(super) fn count(&self) -> usize {
        self.start.len() - 1
    }

    /// The facets round corner `c`.
    pub(super) fn round(&self, c: u32) -> impl Iterator<Item = usize> + '_ {
        self.facets[self.start[c as usize] as usize..self.start[c as usize + 1] as usize].iter().map(|&i| i as usize)
    }
}

/// The concave spherical patches of `facets` (corners relative to the box's lowest corner), taken
/// out of `facets` in place, each as a curved cut.
#[allow(clippy::too_many_lines)] // one search: components, fit, growth, checks
pub(super) fn take_spheres(facets: &mut Vec<Facet>, size: Vec3, tol: f64) -> CurvedPatches {
    if !crate::ablation::on(crate::ablation::Mechanism::CurvedCuts) {
        return CurvedPatches::default();
    }
    let corners = Corners::new(facets, tol);
    let along_axis = |n: Vec3| n.iter().any(|c| c.abs() >= 1.0 - PARALLEL);
    let mut seen = vec![false; facets.len()];
    let mut taken = vec![false; facets.len()];
    // Each corner's facets are visited once per search (a fan of N facets round one corner would
    // otherwise be scanned N times: quadratic).
    let mut expanded = vec![false; corners.count()];
    let mut grown = vec![false; corners.count()];
    let mut in_patch = vec![false; facets.len()];
    let mut found = Vec::new();
    let mut grid: Option<Grid> = None;
    for start in 0..facets.len() {
        if seen[start] || along_axis(facets[start].1) {
            continue;
        }
        // One component of facets facing along no axis, joined at shared corners.
        let mut component = vec![start];
        seen[start] = true;
        let mut k = 0;
        while k < component.len() {
            let i = component[k];
            k += 1;
            for c in corners.of[i] {
                if std::mem::replace(&mut expanded[c as usize], true) {
                    continue;
                }
                for j in corners.round(c) {
                    if !seen[j] && !along_axis(facets[j].1) {
                        seen[j] = true;
                        component.push(j);
                    }
                }
            }
        }
        if component.len() < MIN_FACETS {
            continue;
        }
        let piece = || component.iter().map(|&i| &facets[i]);
        // A sphere bends both ways: the facets' normals must spread by more than a few degrees
        // (a slanted flat face's corners may still lie on some sphere). The sphere itself is
        // fitted to the corners, which pins it far closer than the normals would, and every facet
        // is checked against it below.
        let first = facets[start].1;
        let spread = piece().map(|(_, n)| 1.0 - dot(*n, first)).fold(0.0, f64::max);
        if spread < MIN_SPREAD || !doubly_curved(piece()) {
            continue;
        }
        let Some((centre, radius)) = fit_sphere(piece()) else { continue };
        let residual = piece().flat_map(|(t, _)| t.iter()).map(|p| (length(sub(*p, centre)) - radius).abs()).fold(0.0, f64::max);
        if !(radius > tol && radius < size.iter().copied().fold(0.0, f64::max)) {
            continue;
        }
        let on_sphere = |t: &[Vec3; 3]| on_sphere(t, centre, radius, tol);
        let concave = |(t, n): &Facet| {
            let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            dot(*n, sub(centre, c)) > 0.0
        };
        if !piece().all(|f| on_sphere(&f.0) && concave(f)) {
            continue;
        }
        // Grow over the facets facing along an axis that lie on the sphere too (near a cap's
        // pole), unless one lies in the plane of a face it touches: a flat face's facet spanning
        // the mouth has its corners on the rim, where that face's own facets meet it.
        let mut patch = component;
        let mut k = 0;
        for &i in &patch {
            in_patch[i] = true;
        }
        let mut touched: Vec<u32> = Vec::new();
        let mut face_planes: HashMap<u32, Vec<FacePlane>> = HashMap::new();
        while k < patch.len() {
            let i = patch[k];
            k += 1;
            for c in corners.of[i] {
                if std::mem::replace(&mut grown[c as usize], true) {
                    continue;
                }
                touched.push(c);
                for j in corners.round(c) {
                    if !in_patch[j]
                        && !taken[j]
                        && on_sphere(&facets[j].0)
                        && concave(&facets[j])
                        && !on_face_plane(facets, j, &corners, &mut face_planes, on_sphere, tol)
                    {
                        in_patch[j] = true;
                        patch.push(j);
                    }
                }
            }
        }
        for c in touched {
            grown[c as usize] = false;
        }
        // The ball removes all of itself: accepted only when the rest of it, beyond the patch,
        // meets no other face of the part (else the cut would take material the mesh keeps), and
        // with its analytic volume within the rim's face planes (so a coarse patch shows in the
        // volume gate, not hidden by the patch's own polyhedral volume).
        // A sphere needs support inside its rim beyond one corner: a cone fanned from its apex to
        // one rim ring has every corner on some sphere too.
        let rim = rim_corners(&patch, &corners);
        let mut inner: Vec<u32> = patch.iter().flat_map(|&i| corners.of[i]).filter(|c| rim.binary_search(c).is_err()).collect();
        inner.sort_unstable();
        inner.dedup();
        let planes = (inner.len() >= MIN_INNER).then(|| rim_planes(facets, &patch, &rim, &corners, &in_patch, tol)).flatten();
        let accepted = planes.and_then(|planes| {
            let grid = grid.get_or_insert_with(|| Grid::new(facets));
            let near =
                grid.near(sub(centre, [radius + tol; 3]), [centre[0] + radius + tol, centre[1] + radius + tol, centre[2] + radius + tol]);
            clear_of_rest(facets, near, &in_patch, centre, radius, tol).then(|| ball_within(centre, radius, &planes))
        });
        let Some(volume) = accepted.filter(|v| *v > 0.0) else {
            for &i in &patch {
                in_patch[i] = false;
            }
            continue;
        };
        for &i in &patch {
            taken[i] = true;
            seen[i] = true;
            in_patch[i] = false;
        }
        found.push(CurvedCut { surface: KinematicSurface::Spherical { centre, radius, residual }, volume });
    }
    drop(corners);
    let mut patches = Vec::new();
    if !found.is_empty() {
        patches = Vec::with_capacity(taken.iter().filter(|t| **t).count());
        patches.extend(facets.iter().zip(&taken).filter(|(_, t)| **t).map(|(f, _)| *f));
        let mut i = 0;
        facets.retain(|_| {
            i += 1;
            !taken[i - 1]
        });
        facets.shrink_to_fit();
    }
    CurvedPatches { cuts: found, facets: patches }
}

/// Whether the patch bends both ways, as a sphere does: its area-weighted normals spread about
/// two directions alike (the two smaller eigenvalues of Σ a·n·nᵀ within [`MIN_BEND`] of each
/// other). A cylinder's normals all lie square to its axis, and a coarse cylinder (corners on its
/// two end rings only) has every corner on one sphere: this tells it apart.
fn doubly_curved<'a>(piece: impl Iterator<Item = &'a Facet>) -> bool {
    let mut m = [[0.0f64; 3]; 3];
    for (t, n) in piece {
        let a = length(crate::mesh::cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += a * n[i] * n[j];
            }
        }
    }
    let mut e = symmetric_eigenvalues(m);
    e.sort_by(f64::total_cmp);
    e[1] > 0.0 && e[0] >= MIN_BEND * e[1]
}

/// The eigenvalues of a symmetric 3×3 matrix (the trigonometric closed form).
fn symmetric_eigenvalues(m: [[f64; 3]; 3]) -> [f64; 3] {
    let p1 = m[0][1] * m[0][1] + m[0][2] * m[0][2] + m[1][2] * m[1][2];
    let q = (m[0][0] + m[1][1] + m[2][2]) / 3.0;
    let p2 = (m[0][0] - q).powi(2) + (m[1][1] - q).powi(2) + (m[2][2] - q).powi(2) + 2.0 * p1;
    let p = (p2 / 6.0).sqrt();
    if p <= f64::EPSILON * q.abs().max(1.0) {
        return [q; 3];
    }
    let b = [0, 1, 2].map(|i| [0, 1, 2].map(|j| (m[i][j] - if i == j { q } else { 0.0 }) / p));
    let det = b[0][0] * (b[1][1] * b[2][2] - b[1][2] * b[2][1]) - b[0][1] * (b[1][0] * b[2][2] - b[1][2] * b[2][0])
        + b[0][2] * (b[1][0] * b[2][1] - b[1][1] * b[2][0]);
    let phi = (det / 2.0).clamp(-1.0, 1.0).acos() / 3.0;
    let e0 = q + 2.0 * p * phi.cos();
    let e2 = q + 2.0 * p * (phi + 2.0 * std::f64::consts::PI / 3.0).cos();
    [e0, 3.0 * q - e0 - e2, e2]
}

/// Whether the facet is a chord facet of the sphere: its corners on it within the tolerance and
/// its centre inside by no more than a chord triangle's depth (h²/(2r) for its longest side h).
fn on_sphere(t: &[Vec3; 3], centre: Vec3, radius: f64, tol: f64) -> bool {
    let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
    let h = [0, 1, 2].map(|k| length(sub(t[k], t[(k + 1) % 3]))).into_iter().fold(0.0, f64::max);
    let depth = radius - length(sub(c, centre));
    t.iter().all(|p| (length(sub(*p, centre)) - radius).abs() <= tol) && depth >= -tol && depth <= h * h / (2.0 * radius) + tol
}

/// Whether facet `j` (facing along an axis) lies in the plane of a facet off the sphere that
/// shares one of its corners: a face's own facet, not one of the sphere's.
fn on_face_plane(
    facets: &[Facet],
    j: usize,
    corners: &Corners,
    planes: &mut HashMap<u32, Vec<FacePlane>>,
    on_sphere: impl Fn(&[Vec3; 3]) -> bool,
    tol: f64,
) -> bool {
    let (t, n) = facets[j];
    let Some(a) = (0..3).find(|&a| n[a].abs() >= 1.0 - PARALLEL) else { return false };
    corners.of[j].iter().any(|&c| {
        // The distinct face planes at each corner, found once per corner: a cap's pole is shared
        // by every facet of its fan, so scanning the fan for each of them would be quadratic.
        let at = planes.entry(c).or_insert_with(|| {
            let mut found: Vec<FacePlane> = corners
                .round(c)
                .filter_map(|m| {
                    let (u, w) = facets[m];
                    let b = (0..3).find(|&b| w[b].abs() >= 1.0 - PARALLEL)?;
                    if on_sphere(&u) {
                        return None;
                    }
                    let lo = u.iter().map(|p| p[b]).fold(f64::INFINITY, f64::min);
                    let hi = u.iter().map(|p| p[b]).fold(f64::NEG_INFINITY, f64::max);
                    Some((b, w[b], lo, hi))
                })
                .collect();
            found.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
            found.dedup();
            found
        });
        at.iter().any(|&(b, w, lo, hi)| b == a && w * n[a] >= 1.0 - PARALLEL && (hi - t[0][a]).abs() <= tol && (lo - t[0][a]).abs() <= tol)
    })
}

/// A face's facet at a corner: its axis, normal component along it, and lowest and highest level.
type FacePlane = (usize, f64, f64, f64);

/// The patch's rim corners, sorted: those of patch sides that only one patch facet uses.
pub(super) fn rim_corners(patch: &[usize], corners: &Corners) -> Vec<u32> {
    // The rim: corners of patch sides that only one patch facet uses (sides as sorted corner
    // pairs, counted after sorting: no map of coordinate keys).
    let mut sides: Vec<(u32, u32)> = Vec::with_capacity(patch.len() * 3);
    for &i in patch {
        let c = corners.of[i];
        for k in 0..3 {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            sides.push(if a < b { (a, b) } else { (b, a) });
        }
    }
    sides.sort_unstable();
    let mut rim: Vec<u32> = Vec::new();
    let mut k = 0;
    while k < sides.len() {
        let mut e = k + 1;
        while e < sides.len() && sides[e] == sides[k] {
            e += 1;
        }
        if e - k == 1 {
            rim.extend([sides[k].0, sides[k].1]);
        }
        k = e;
    }
    drop(sides);
    rim.sort_unstable();
    rim.dedup();
    rim
}

/// A face plane the rim lies on: the plane's level along its axis and the side the material lies
/// on (+1 above the level, -1 below).
pub(super) type RimPlane = Option<(f64, f64)>;

/// The face planes the patch's rim lies on, at most one per world axis, each with the side the
/// patch (the removed region) lies on: those of the non-patch facets facing along an axis at each
/// rim corner. `None` when a rim corner lies on no such plane or an axis has two.
pub(super) fn rim_planes(
    facets: &[Facet],
    patch: &[usize],
    rim: &[u32],
    corners: &Corners,
    in_patch: &[bool],
    tol: f64,
) -> Option<[RimPlane; 3]> {
    if rim.is_empty() {
        return None;
    }
    let mut level: [Option<f64>; 3] = [None; 3];
    for &c in rim {
        let first = corners.round(c).next()?;
        let at = corners.of[first].iter().position(|&x| x == c).unwrap_or(0);
        let p = &facets[first].0[at];
        let mut on_any = false;
        for j in corners.round(c) {
            if in_patch[j] {
                continue;
            }
            let n = facets[j].1;
            let Some(axis) = (0..3).find(|&a| n[a].abs() >= 1.0 - PARALLEL) else { continue };
            let l = facets[j].0[0][axis];
            if (p[axis] - l).abs() > tol {
                continue;
            }
            match level[axis] {
                Some(m) if (m - l).abs() > tol => return None,
                _ => level[axis] = Some(l),
            }
            on_any = true;
        }
        if !on_any {
            return None;
        }
    }
    // The removed region lies on the patch's side of each plane.
    let n = patch.len() as f64 * 3.0;
    let mean = patch.iter().flat_map(|&i| facets[i].0).fold([0.0; 3], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n, m[2] + p[2] / n]);
    let mut planes: [RimPlane; 3] = [None; 3];
    for a in 0..3 {
        if let Some(l) = level[a] {
            if (mean[a] - l).abs() <= tol {
                return None;
            }
            planes[a] = Some((l, (mean[a] - l).signum()));
        }
    }
    Some(planes)
}

/// Whether the ball meets no facet but its own patch: every other facet keeps its distance from
/// the centre at least the radius, less the tolerance and the sagitta of any side whose ends lie
/// on the sphere (a face facet along the ball's mouth shares a chord with it).
fn clear_of_rest(facets: &[Facet], near: impl IntoIterator<Item = usize>, in_patch: &[bool], centre: Vec3, radius: f64, tol: f64) -> bool {
    near.into_iter().filter(|&i| !in_patch[i]).all(|i| {
        let t = &facets[i].0;
        // Far facets first, by their bounding box.
        if (0..3).any(|k| t.iter().all(|p| p[k] < centre[k] - radius) || t.iter().all(|p| p[k] > centre[k] + radius)) {
            return true;
        }
        let on = |p: Vec3| (length(sub(p, centre)) - radius).abs() <= tol;
        let sagitta = (0..3)
            .filter(|&k| on(t[k]) && on(t[(k + 1) % 3]))
            .map(|k| {
                let l = length(sub(t[k], t[(k + 1) % 3]));
                radius - (radius * radius - (l * l / 4.0).min(radius * radius)).sqrt()
            })
            .fold(0.0, f64::max);
        length(sub(closest_on_triangle(t, centre), centre)) >= radius - tol - sagitta
    })
}

/// The point of triangle `t` nearest `p` (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(t: &[Vec3; 3], p: Vec3) -> Vec3 {
    let (a, b, c) = (t[0], t[1], t[2]);
    let add = |u: Vec3, v: Vec3, s: f64| [u[0] + v[0] * s, u[1] + v[1] * s, u[2] + v[2] * s];
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    add(add(a, ab, vb * denom), ac, vc * denom)
}

/// The volume of the ball within the planes' material sides: slices along the first axis with a
/// plane (or X), each slice's disc cut by the other two axes' half-planes in closed form, summed
/// by Simpson's rule.
fn ball_within(centre: Vec3, radius: f64, planes: &[RimPlane; 3]) -> f64 {
    let k = (0..3).find(|&a| planes[a].is_some()).unwrap_or(0);
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    // A half-space s·(x − l) ≥ 0 about the centre: s·x' ≥ s·(l − c) for x' = x − c.
    let bound = |a: usize| planes[a].map(|(l, s)| (s, s * (l - centre[a])));
    let (mut lo, mut hi) = (-radius, radius);
    if let Some((s, b)) = bound(k) {
        if s > 0.0 { lo = lo.max(b) } else { hi = hi.min(-b) }
    }
    if hi <= lo {
        return 0.0;
    }
    let (bu, bv) = (bound(u).map_or(f64::NEG_INFINITY, |(_, b)| b), bound(v).map_or(f64::NEG_INFINITY, |(_, b)| b));
    let area = |t: f64| disc_quadrant((radius * radius - t * t).max(0.0).sqrt(), bu, bv);
    let h = (hi - lo) / SLICES as f64;
    let mut sum = area(lo) + area(hi);
    for i in 1..SLICES {
        sum += area(lo + i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    sum * h / 3.0
}

/// The area of the disc of radius `r` about the origin within u ≥ `a` and v ≥ `b` (either may be
/// −∞), in closed form.
fn disc_quadrant(r: f64, a: f64, b: f64) -> f64 {
    if r <= 0.0 {
        return 0.0;
    }
    // ∫ √(r² − u²) du.
    let g = |u: f64| {
        let u = u.clamp(-r, r);
        f64::midpoint(u * (r * r - u * u).max(0.0).sqrt(), r * r * (u / r).asin())
    };
    let half = |u0: f64, u1: f64| if u1 > u0 { g(u1) - g(u0) } else { 0.0 };
    let u0 = a.max(-r);
    if u0 >= r || b >= r {
        return 0.0;
    }
    if b <= -r {
        return 2.0 * half(u0, r);
    }
    // Where |u| ≤ w the chord meets v = b; outside it the chord lies wholly above (b < 0) or below.
    let w = (r * r - b * b).sqrt();
    let inner = |x0: f64, x1: f64| if x1 > x0 { half(x0, x1) - b * (x1 - x0) } else { 0.0 };
    let mut area = inner(u0.max(-w), w);
    if b < 0.0 {
        area += 2.0 * half(u0, -w) + 2.0 * half(u0.max(w), r);
    }
    area
}

/// The least-squares sphere through the facets' corners (the algebraic fit
/// |p|² + d·p + e = 0, solved by its 4×4 normal equations), as centre and radius.
fn fit_sphere<'a>(facets: impl Iterator<Item = &'a Facet> + Clone) -> Option<(Vec3, f64)> {
    let n = facets.clone().count() as f64 * 3.0;
    // Centred on the corners' mean, so the normal equations stay well conditioned.
    let mut mean = [0.0; 3];
    for (t, _) in facets.clone() {
        for p in t {
            for k in 0..3 {
                mean[k] += p[k] / n;
            }
        }
    }
    let mut a = [[0.0f64; 5]; 4];
    for (t, _) in facets {
        for p in t {
            let q = sub(*p, mean);
            let row = [q[0], q[1], q[2], 1.0];
            let rhs = -(q[0] * q[0] + q[1] * q[1] + q[2] * q[2]);
            for i in 0..4 {
                for j in 0..4 {
                    a[i][j] += row[i] * row[j];
                }
                a[i][4] += row[i] * rhs;
            }
        }
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..4 {
        let pivot = (c..4).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs()))?;
        a.swap(c, pivot);
        if a[c][c].abs() < 1e-12 {
            return None;
        }
        for r in 0..4 {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..5 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    let x: [f64; 4] = [0, 1, 2, 3].map(|i| a[i][4] / a[i][i]);
    let centre = [mean[0] - x[0] / 2.0, mean[1] - x[1] / 2.0, mean[2] - x[2] / 2.0];
    let r2 = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]) / 4.0 - x[3];
    (r2 > 0.0).then(|| (centre, r2.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::{ball_within, clear_of_rest, disc_quadrant};
    use std::f64::consts::PI;

    #[test]
    fn disc_quadrant_in_closed_form() {
        let r = 2.0;
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(disc_quadrant(r, f64::NEG_INFINITY, f64::NEG_INFINITY), PI * 4.0));
        assert!(close(disc_quadrant(r, 0.0, f64::NEG_INFINITY), PI * 2.0));
        assert!(close(disc_quadrant(r, 0.0, 0.0), PI));
        assert!(close(disc_quadrant(r, f64::NEG_INFINITY, 0.0), PI * 2.0));
        assert!(close(disc_quadrant(r, 3.0, 0.0), 0.0));
        // A circular segment of height 1: r² acos(1/r) − √(r² − 1).
        assert!(close(disc_quadrant(r, 1.0, f64::NEG_INFINITY), 4.0 * (0.5f64).acos() - 3f64.sqrt()));
        assert!(close(disc_quadrant(r, f64::NEG_INFINITY, 1.0), 4.0 * (0.5f64).acos() - 3f64.sqrt()));
        // Everything but a quarter: u ≥ −∞ and v ≥ −1 less the part with u < 0 cut the same way.
        let below = disc_quadrant(r, f64::NEG_INFINITY, -1.0);
        assert!(close(below, PI * 4.0 - (4.0 * (0.5f64).acos() - 3f64.sqrt())));
        assert!(close(disc_quadrant(r, 0.0, -1.0), below / 2.0));
    }

    #[test]
    fn ball_within_its_face_planes() {
        let (c, r) = ([10.0, 10.0, 14.0], 4.0);
        // A cap 2 deep below z = 12: π h² (3r − h) / 3.
        let cap = ball_within(c, r, &[None, None, Some((12.0, -1.0))]);
        assert!((cap - PI * 4.0 * 10.0 / 3.0).abs() < 1e-6, "{cap}");
        // A quarter ball on an edge (x ≤ 10, y ≥ 10) and an eighth in a corner.
        let quarter = ball_within(c, r, &[Some((10.0, -1.0)), Some((10.0, 1.0)), None]);
        assert!((quarter - PI * 64.0 / 3.0).abs() < 1e-4, "{quarter}");
        let eighth = ball_within(c, r, &[Some((10.0, -1.0)), Some((10.0, 1.0)), Some((14.0, -1.0))]);
        assert!((eighth - PI * 64.0 / 6.0).abs() < 1e-4, "{eighth}");
        // No plane: the whole ball.
        assert!((ball_within(c, r, &[None; 3]) - PI * 256.0 / 3.0).abs() < 1e-6);
    }

    /// A coarse cylinder (its corners on its two end rings only) has every corner on one sphere,
    /// but bends one way only: not a ball.
    #[test]
    fn a_coarse_cylinder_is_not_doubly_curved() {
        let (r, h, n) = (4.0, 3.0, 16);
        let at = |i: usize, z: f64| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [r * a.cos(), r * a.sin(), z]
        };
        let mut wall = Vec::new();
        for i in 0..n {
            let a = (i as f64 + 0.5) / n as f64 * std::f64::consts::TAU;
            let inward = [-a.cos(), -a.sin(), 0.0];
            wall.push(([at(i, 0.0), at(i + 1, 0.0), at(i + 1, h)], inward));
            wall.push(([at(i, 0.0), at(i + 1, h), at(i, h)], inward));
        }
        assert!(!super::doubly_curved(wall.iter()));
        assert!(super::fit_sphere(wall.iter()).is_some(), "its corners do lie on a sphere");
    }

    #[test]
    fn eigenvalues_of_a_symmetric_matrix() {
        let mut e = super::symmetric_eigenvalues([[2.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 0.0, 5.0]]);
        e.sort_by(f64::total_cmp);
        for (x, y) in e.iter().zip([1.0, 3.0, 5.0]) {
            assert!((x - y).abs() < 1e-9, "{e:?}");
        }
    }

    /// A ball whose rest reaches through a pocket's wall cuts material the mesh keeps.
    #[test]
    fn a_ball_through_a_wall_is_not_clear() {
        let wall = ([[4.0, -5.0, 0.0], [4.0, 5.0, 0.0], [4.0, 0.0, 10.0]], [-1.0, 0.0, 0.0]);
        let far = ([[9.0, -5.0, 0.0], [9.0, 5.0, 0.0], [9.0, 0.0, 10.0]], [-1.0, 0.0, 0.0]);
        let (c, r) = ([0.0, 0.0, 5.0], 5.0);
        assert!(!clear_of_rest(&[wall], 0..1, &[false], c, r, 0.01));
        assert!(clear_of_rest(&[far], 0..1, &[false], c, r, 0.01));
        // The patch's own facets are not checked.
        assert!(clear_of_rest(&[wall], 0..1, &[true], c, r, 0.01));
    }
}
