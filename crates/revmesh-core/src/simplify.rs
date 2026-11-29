//! Lossless simplification of a mesh: merging coplanar facets (roadmap 7.4).
//!
//! Recognition is gated at `MAX_RECOGNITION_TRIANGLES` because it builds face and wall indexes on
//! top of the mesh. A mesh above the gate is often that large only because an exporter
//! triangulated a flat face finely; merging those facets does not change the surface.
//! [`simplify_lossless`] does exactly that and nothing else: it buckets the triangles by their
//! plane and removes every vertex whose whole neighbourhood lies in that one plane (its link is
//! a single cycle), re-triangulating the hole inside the plane. Crease, rim and arc vertices —
//! the ones recognition reads — sit on the boundary of a plane's region and are kept, so face
//! loops, hole rims and the volume are preserved; the surface stays within the weld grid, a
//! sixteenth of the recognition tolerance. Curved regions (a cylinder's wall) have no coplanar
//! neighbours and are left untouched.
//!
//! Everything is deterministic: buckets are a `BTreeMap`, candidates are processed in id order
//! from a FIFO worklist, and the local weld map is never iterated.

use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};

use crate::geom2d::turn;
use crate::mesh::{Mesh, Triangle, Vec3, cross, dot, length, sub};
use crate::plate::{WELD_GRID_TOL, tolerance};

/// Merges coplanar facets of `mesh` until it has at most `target` triangles, or until no vertex
/// with a fully flat neighbourhood is left, and returns the result. See the module docs for why
/// this is lossless. Degenerate facets pass through unchanged. The mesh is consumed, so when
/// nothing merges the original comes back without a copy — the plugin's sandbox holds the mesh
/// only once.
pub(crate) fn simplify_lossless(mesh: Mesh, target: usize) -> Mesh {
    let n = mesh.triangles.len();
    let Some(bounds) = mesh.bounds() else { return mesh };
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    if n <= target || scale == 0.0 {
        return mesh;
    }
    let grid = tolerance(scale) / WELD_GRID_TOL;

    // Bucket the triangles by their plane: the unit normal quantised finely, the offset on the
    // weld grid. Facets of one true plane share a bucket (up to fp noise at a cell boundary,
    // which only means less merging, never a wrong one). One sorted run of (key, index) costs
    // ~36 bytes per facet — a map entry plus a vector per plane would not fit a 500k-facet mesh
    // next to it in the sandbox.
    let mut bucketed: Vec<([i64; 4], u32)> = Vec::with_capacity(n);
    let mut out: Vec<Triangle> = Vec::new(); // degenerate facets pass through unchanged
    for (i, &tri) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = tri;
        let normal = cross(sub(b, a), sub(c, a));
        let len = length(normal);
        if len == 0.0 {
            out.push(tri);
            continue;
        }
        let normal = normal.map(|v| v / len);
        let key = [q(normal[0]), q(normal[1]), q(normal[2]), (dot(normal, a) / grid).round() as i64];
        bucketed.push((key, i as u32));
    }
    bucketed.sort_unstable(); // by key, then index — deterministic
    // `alive` counts every facet that will end up in the output, the degenerate passthrough ones
    // included, so stopping at `target` really returns a mesh of at most `target` triangles.
    let mut alive = n;
    let mut changed = false;
    let mut start = 0;
    while start < bucketed.len() {
        let key = bucketed[start].0;
        let end = bucketed.partition_point(|(k, _)| *k <= key);
        if end - start < 3 {
            // Too few facets in this plane for any vertex to have a removable star: pass through.
            out.extend(bucketed[start..end].iter().map(|&(_, ti)| mesh.triangles[ti as usize]));
        } else {
            let tris: Vec<u32> = bucketed[start..end].iter().map(|&(_, ti)| ti).collect();
            let removed = simplify_plane(&mesh, &tris, grid, &mut alive, target, &mut out);
            changed |= removed > 0;
        }
        start = end;
    }
    if changed { Mesh::new(out) } else { mesh }
}

/// Quantises a unit-normal component (range ±1) to a fine grid.
fn q(v: f64) -> i64 {
    (v * 1e9).round() as i64
}

/// Stars larger than this are not ear-clipped (that is quadratic in the star size, and a fan's
/// centre can have hundreds of thousands of facets); above it only a convex link is fanned.
const MAX_EAR_CLIP_STAR: usize = 64;

/// A plane whose welded corner count exceeds this is passed through unsimplified: building its
/// weld map, coordinates and adjacency would allocate more than the sandbox budget allows next to
/// the mesh and the sorted buckets (a plane of disjoint facets welds three corners per facet).
const MAX_PLANE_VERTS: usize = 300_000;

/// Total work units (incident-facet scans plus ear-clip O(k²) charges) the removal loop may
/// spend before it stops with a partial (still lossless) result — a hard bound well under the
/// sandbox's 10¹¹ fuel budget, whatever the mesh's shape.
const MAX_STAR_SCANS: u64 = 2_000_000_000;

/// Hard bound on the facet records one plane may hold while simplifying (16 bytes each, so this
/// is ≈ 24 MiB): past it the removal loop stops and keeps the partial result.
const MAX_LOCAL_FACETS: usize = 1_500_000;

/// Rebuilds `local`, `dead` and `star_of` without the dead facets, remapping facet indices, so
/// removal replacements do not accumulate on top of the dead records.
fn compact(local: &mut Vec<Facet>, dead: &mut Vec<bool>, star_of: &mut Vec<Vec<u32>>) {
    let mut remap = vec![0u32; local.len()];
    let mut new_local: Vec<Facet> = Vec::with_capacity(local.len() - dead.iter().filter(|d| **d).count());
    for (old, facet) in local.iter().enumerate() {
        if !dead[old] {
            remap[old] = new_local.len() as u32;
            new_local.push(Facet { face: facet.face, orig: facet.orig });
        }
    }
    let mut new_star = vec![Vec::new(); star_of.len()];
    for (old, facet) in local.iter().enumerate() {
        if !dead[old] {
            for &corner in &facet.face {
                new_star[corner as usize].push(remap[old]);
            }
        }
    }
    *local = new_local;
    *dead = vec![false; local.len()];
    *star_of = new_star;
}

/// One plane's facet: its corners as local vertex ids, and the mesh's triangle index
/// (`u32::MAX` for a fan facet added by a removal).
struct Facet {
    face: [u32; 3],
    orig: u32,
}

/// One plane's welded topology while it is simplified.
struct Plane {
    /// Local id → 3D corner.
    verts: Vec<Vec3>,
    /// Local id → 2D projection in the plane's (u, v) basis.
    p2: Vec<[f64; 2]>,
    /// The facets taking part in the removal, originals first, then the fans that replace stars.
    local: Vec<Facet>,
    /// Local id whose weld cell holds distinct coordinates.
    ambiguous: Vec<bool>,
    /// Local id that no removal may use.
    locked: Vec<bool>,
    /// Mesh triangles that welded to fewer than three corners and pass through unchanged.
    passthrough: HashSet<u32>,
    /// Vertex → incident facets (dead ones are filtered when read).
    star_of: Vec<Vec<u32>>,
    dead: Vec<bool>,
}

/// Simplifies one plane's facets: removes every vertex whose link within this plane is a single
/// cycle — those are exactly the vertices an exporter added inside a flat region — and
/// re-triangulates each removed star as an ear-clipped fan of the same planar polygon, so the
/// covered surface is identical. Appends the plane's output facets (surviving originals, then the
/// new fans) to `out` — directly, without an intermediate buffer — and returns how many vertices
/// were removed. `alive` is the mesh-wide count of living triangles and stops the work at `target`.
fn simplify_plane(mesh: &Mesh, tris: &[u32], grid: f64, alive: &mut usize, target: usize, out: &mut Vec<Triangle>) -> usize {
    let Some(mut plane) = Plane::weld(mesh, tris, grid) else {
        // Too many corners for the sandbox budget: the plane passes through unsimplified.
        out.extend(tris.iter().map(|&ti| mesh.triangles[ti as usize]));
        return 0;
    };
    let verts = plane.verts.len();
    let mut queued = vec![true; verts];
    let mut work: VecDeque<u32> = (0..verts as u32).collect();
    let mut scans_left = MAX_STAR_SCANS;
    let mut removed = 0usize;
    let mut dead_count = 0usize;

    while *alive > target && scans_left > 0 {
        let Some(w) = work.pop_front() else { break };
        queued[w as usize] = false;
        if plane.locked[w as usize] {
            continue;
        }
        let star: Vec<u32> = plane.star_of[w as usize].iter().copied().filter(|&ti| !plane.dead[ti as usize]).collect();
        // Count the scan and prune the dead entries, so a requeued vertex never rescans the whole
        // history of its removed stars; each entry is also queued at most once at a time.
        scans_left = scans_left.saturating_sub(star.len() as u64);
        plane.star_of[w as usize].clone_from(&star);
        let k = star.len();
        if k < 3 {
            continue;
        }
        let Some(cycle) = plane.link_cycle(w, &star, &mut scans_left) else { continue };
        let Some(fan) = plane.triangulate_link(&cycle, &mut scans_left) else { continue };
        plane.replace_star(&star, &fan);
        *alive -= 2; // a star of k facets is replaced by k − 2
        for &corner in &cycle {
            if !queued[corner as usize] && !plane.locked[corner as usize] {
                queued[corner as usize] = true;
                work.push_back(corner);
            }
        }
        removed += 1;
        dead_count += k;
        // Dead facet records and their fan replacements would accumulate without bound on a
        // densely tessellated face (review finding: 8.7M records, ~357 MiB on a 493k-facet box).
        // Compact the topology once half of it is dead, and stop outright at the hard budget.
        if dead_count * 2 > plane.local.len() {
            compact(&mut plane.local, &mut plane.dead, &mut plane.star_of);
            dead_count = 0;
        }
        if plane.local.len() > MAX_LOCAL_FACETS {
            break; // storage budget exhausted: keep the partial, still lossless result
        }
    }
    plane.emit(mesh, tris, out);
    removed
}

impl Plane {
    /// Welds the plane's corners on the weld grid and builds its adjacency, or returns `None`
    /// when the plane has more corners than [`MAX_PLANE_VERTS`] (the partial topology is released
    /// before returning, so the caller can pass the plane through within the sandbox budget).
    #[allow(clippy::many_single_char_names)] // points a, b, c and axes u, v, n, as in the geometry
    fn weld(mesh: &Mesh, tris: &[u32], grid: f64) -> Option<Self> {
        // A 2D basis of the plane, from its first facet (which is non-degenerate).
        let [a0, b0, c0] = mesh.triangles[tris[0] as usize];
        let n = cross(sub(b0, a0), sub(c0, a0));
        let n = n.map(|v| v / length(n));
        let u = sub(b0, a0).map(|v| v / length(sub(b0, a0)));
        let v = cross(n, u);

        // Quantised 2D key → local id.
        let mut ids: HashMap<(i64, i64), u32> = HashMap::new();
        let mut verts: Vec<Vec3> = Vec::new();
        let mut p2: Vec<[f64; 2]> = Vec::new();
        let mut local: Vec<Facet> = Vec::with_capacity(tris.len());
        let mut passthrough: Vec<(u32, [u32; 3])> = Vec::new(); // facets that weld to fewer than 3 corners
        let mut ambiguous: Vec<bool> = Vec::new();
        for &ti in tris {
            let tri = mesh.triangles[ti as usize];
            let mut face = [0u32; 3];
            for (k, point) in tri.iter().enumerate() {
                let d = sub(*point, a0);
                let xy = [dot(d, u), dot(d, v)];
                let key = ((xy[0] / grid).round() as i64, (xy[1] / grid).round() as i64);
                face[k] = match ids.entry(key) {
                    Entry::Occupied(e) => {
                        let id = *e.get();
                        // A cell holding two distinct coordinates keeps one representative: a removal
                        // around it would emit replacement facets with that representative while
                        // surviving facets keep their own coordinate, cracking the closed mesh.
                        if verts[id as usize].iter().zip(point.iter()).any(|(a, b)| a.to_bits() != b.to_bits()) {
                            ambiguous[id as usize] = true;
                        }
                        id
                    }
                    Entry::Vacant(e) => {
                        let id = verts.len() as u32;
                        verts.push(*point);
                        p2.push(xy);
                        ambiguous.push(false);
                        e.insert(id);
                        id
                    }
                };
            }
            if face[0] == face[1] || face[1] == face[2] || face[2] == face[0] {
                passthrough.push((ti, face));
            } else {
                local.push(Facet { face, orig: ti });
            }
            // Bound the per-plane topology: a plane holding hundreds of thousands of disjoint facets
            // would allocate more weld map, coordinate and adjacency entries than the sandbox budget
            // allows next to the mesh and the buckets — release the partial topology first (it is
            // dropped on return), then the caller passes such a plane through unsimplified.
            if verts.len() > MAX_PLANE_VERTS {
                return None;
            }
        }
        drop(ids);
        // A facet that welded away a corner is kept as it is and excluded from the adjacency; its
        // corners must not be removed either, or the re-triangulation would run across the retained
        // sliver and break the topology. A weld cell combining distinct coordinates is locked the
        // same way: no removal may use its representative.
        let mut locked = ambiguous.clone();
        let passthrough: HashSet<u32> = passthrough
            .iter()
            .map(|&(ti, face)| {
                for &corner in &face {
                    locked[corner as usize] = true;
                }
                ti
            })
            .collect();
        let mut star_of: Vec<Vec<u32>> = vec![Vec::new(); verts.len()];
        for (ti, facet) in local.iter().enumerate() {
            for &corner in &facet.face {
                star_of[corner as usize].push(ti as u32);
            }
        }
        let dead = vec![false; local.len()];
        Some(Self { verts, p2, local, ambiguous, locked, passthrough, star_of, dead })
    }

    /// The link of `w` (the opposite edge of every facet of its living `star`) as one cycle of
    /// link vertices, or `None` when `w` must stay. A removable vertex's link is one cycle — k
    /// distinct edges over k link vertices, each of degree 2. A boundary vertex of the plane's
    /// region has a path link; a non-manifold one a repeated edge; a bowtie two cycles.
    fn link_cycle(&self, w: u32, star: &[u32], scans_left: &mut u64) -> Option<Vec<u32>> {
        let k = star.len();
        let mut edges: Vec<(u32, u32)> = Vec::with_capacity(k);
        for &ti in star {
            let face = self.local[ti as usize].face;
            let (a, b) = if face[0] == w {
                (face[1], face[2])
            } else if face[1] == w {
                (face[2], face[0])
            } else {
                (face[0], face[1])
            };
            edges.push((a.min(b), a.max(b)));
        }
        edges.sort_unstable();
        if edges.windows(2).any(|pair| pair[0] == pair[1]) {
            return None;
        }
        if self.ambiguous_clash(&edges, star, scans_left) {
            return None;
        }
        let mut adj: HashMap<u32, [u32; 2]> = HashMap::with_capacity(k);
        for &(a, b) in &edges {
            for (x, y) in [(a, b), (b, a)] {
                let entry = adj.entry(x).or_insert([u32::MAX, u32::MAX]);
                if entry[0] == u32::MAX { entry[0] = y } else { entry[1] = y }
            }
        }
        if adj.len() != k || adj.values().any(|n| n[0] == u32::MAX || n[1] == u32::MAX) {
            return None;
        }
        // Walk the cycle from any link vertex.
        let start = edges[0].0;
        let mut cycle = vec![start];
        let (mut prev, mut cur) = (u32::MAX, start);
        loop {
            let [x, y] = adj[&cur];
            let next = if x == prev { y } else { x };
            if next == start {
                break;
            }
            cycle.push(next);
            prev = cur;
            cur = next;
        }
        (cycle.len() == k).then_some(cycle) // more than one cycle (a bowtie): keep the vertex
    }

    /// Whether a link vertex whose weld cell combines distinct coordinates is still used by a
    /// living facet outside `star`. Such a vertex must not appear in a replacement fan: the fan
    /// would carry the representative coordinate and the shared edge would crack (review
    /// finding). Facets inside the star die with it and cannot crack anything.
    fn ambiguous_clash(&self, edges: &[(u32, u32)], star: &[u32], scans_left: &mut u64) -> bool {
        if !edges.iter().any(|&(a, b)| self.ambiguous[a as usize] || self.ambiguous[b as usize]) {
            return false;
        }
        let mut star_sorted = star.to_vec();
        star_sorted.sort_unstable();
        for &(a, b) in edges {
            for x in [a, b] {
                if !self.ambiguous[x as usize] {
                    continue;
                }
                for &ti in &self.star_of[x as usize] {
                    *scans_left = scans_left.saturating_sub(1);
                    if !self.dead[ti as usize] && star_sorted.binary_search(&ti).is_err() {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Re-triangulates the link polygon `cycle` into k − 2 facets, counter-clockwise in the
    /// (u, v) basis, or returns `None` when the whole polygon does not triangulate (the star is
    /// then kept). The work is charged to `scans_left`.
    fn triangulate_link(&self, cycle: &[u32], scans_left: &mut u64) -> Option<Vec<[u32; 3]>> {
        let p2 = &self.p2;
        let k = cycle.len();
        let mut ring = cycle.to_vec();
        let area: f64 = ring
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let a = p2[v as usize];
                let b = p2[ring[(i + 1) % ring.len()] as usize];
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            / 2.0;
        if area < 0.0 {
            ring.reverse();
        }
        let mut fan: Vec<[u32; 3]> = Vec::with_capacity(k - 2);
        // Ear-clipping is quadratic in the star size, and cascading removals grow a vertex's link
        // (the hole around it) — a link larger than MAX_EAR_CLIP_STAR is therefore re-triangulated
        // in linear time only when it is convex, as a fan from one corner (a triangle fan's centre
        // with hundreds of thousands of rim facets would otherwise burn the fuel budget). All
        // work is charged to the budget, which stops the loop on pathological shapes.
        if k > MAX_EAR_CLIP_STAR {
            let convex =
                (0..k).all(|i| turn(p2[ring[(i + k - 1) % k] as usize], p2[ring[i] as usize], p2[ring[(i + 1) % k] as usize]) > 0.0);
            if !convex {
                return None; // a big non-convex link would cost O(k²): keep the vertex
            }
            *scans_left = scans_left.saturating_sub(k as u64);
            for i in 1..k - 1 {
                fan.push([ring[0], ring[i], ring[i + 1]]);
            }
            return Some(fan);
        }
        *scans_left = scans_left.saturating_sub((k * k) as u64); // ear-clipping costs O(k²)
        while ring.len() > 3 {
            let m = ring.len();
            let i = (0..m).find(|&i| is_ear(p2, &ring, i))?;
            fan.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
            ring.remove(i);
        }
        fan.push([ring[0], ring[1], ring[2]]);
        (fan.len() == k - 2).then_some(fan)
    }

    /// Kills the facets of `star` and adds the facets of its replacement `fan`.
    fn replace_star(&mut self, star: &[u32], fan: &[[u32; 3]]) {
        for &ti in star {
            self.dead[ti as usize] = true;
        }
        for face in fan {
            let ti = self.local.len() as u32;
            self.local.push(Facet { face: *face, orig: u32::MAX });
            self.dead.push(false);
            for &corner in face {
                self.star_of[corner as usize].push(ti);
            }
        }
    }

    /// Appends the plane's output facets to `out`: the passed-through originals in input order,
    /// then the living facets (original coordinates for survivors, welded ones for fans).
    fn emit(self, mesh: &Mesh, tris: &[u32], out: &mut Vec<Triangle>) {
        out.reserve(self.local.len() - self.dead.iter().filter(|d| **d).count());
        for &orig in tris {
            if self.passthrough.contains(&orig) {
                out.push(mesh.triangles[orig as usize]);
            }
        }
        for (li, facet) in self.local.iter().enumerate() {
            if self.dead[li] {
                continue;
            }
            let [a, b, c] = facet.face;
            out.push(if facet.orig == u32::MAX {
                [self.verts[a as usize], self.verts[b as usize], self.verts[c as usize]]
            } else {
                mesh.triangles[facet.orig as usize]
            });
        }
    }
}

/// Whether corner `i` of `ring` is an ear: it turns left (strictly) and no other corner of the
/// ring lies inside or on its triangle.
#[allow(clippy::many_single_char_names)] // points a, b, c, p and ring indices, as in the geometry
fn is_ear(p2: &[[f64; 2]], ring: &[u32], i: usize) -> bool {
    let m = ring.len();
    let (ja, jb, jc) = ((i + m - 1) % m, i, (i + 1) % m);
    let (a, b, c) = (p2[ring[ja] as usize], p2[ring[jb] as usize], p2[ring[jc] as usize]);
    if turn(a, b, c) <= 0.0 {
        return false; // reflex or straight corner
    }
    !(0..m).any(|j| {
        let p = p2[ring[j] as usize];
        j != ja && j != jb && j != jc && turn(a, b, p) >= 0.0 && turn(b, c, p) >= 0.0 && turn(c, a, p) >= 0.0
    })
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::many_single_char_names)] // points a, b, c, d and grid indices i, j, as in the geometry

    use std::collections::BTreeMap;

    use super::*;
    use crate::mesh::Mesh;

    /// A closed box `x` × `y` × `z` whose top and bottom faces are triangulated as an `n` × `n`
    /// grid and whose walls are triangle strips — every face flat, `4 n² + 8 n` facets.
    pub(crate) fn grid_box(n: usize, x: f64, y: f64, z: f64) -> Mesh {
        let mut tris: Vec<Triangle> = Vec::new();
        let gx = |i: usize| x * i as f64 / n as f64;
        let gy = |j: usize| y * j as f64 / n as f64;
        for i in 0..n {
            for j in 0..n {
                let (p00, p10) = ([gx(i), gy(j), z], [gx(i + 1), gy(j), z]);
                let (p01, p11) = ([gx(i), gy(j + 1), z], [gx(i + 1), gy(j + 1), z]);
                tris.push([p00, p10, p11]);
                tris.push([p00, p11, p01]);
                let (q00, q10) = ([gx(i), gy(j), 0.0], [gx(i + 1), gy(j), 0.0]);
                let (q01, q11) = ([gx(i), gy(j + 1), 0.0], [gx(i + 1), gy(j + 1), 0.0]);
                tris.push([q00, q01, q11]);
                tris.push([q00, q11, q10]);
            }
        }
        // Walls, each quad A–B (z = 0) / C–D (z = z) split into two facets with outward winding:
        // y = 0 → −y, y = y → +y, x = 0 → −x, x = x → +x.
        for i in 0..n {
            let (a, b, c, d) = ([gx(i), 0.0, 0.0], [gx(i + 1), 0.0, 0.0], [gx(i + 1), 0.0, z], [gx(i), 0.0, z]);
            tris.push([a, b, c]);
            tris.push([a, c, d]);
            let (a, b, c, d) = ([gx(i), y, 0.0], [gx(i + 1), y, 0.0], [gx(i + 1), y, z], [gx(i), y, z]);
            tris.push([a, d, c]);
            tris.push([a, c, b]);
        }
        for j in 0..n {
            let (a, b, c, d) = ([0.0, gy(j), 0.0], [0.0, gy(j + 1), 0.0], [0.0, gy(j + 1), z], [0.0, gy(j), z]);
            tris.push([a, d, c]);
            tris.push([a, c, b]);
            let (a, b, c, d) = ([x, gy(j), 0.0], [x, gy(j + 1), 0.0], [x, gy(j + 1), z], [x, gy(j), z]);
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
        Mesh::new(tris)
    }

    /// Every edge of a closed manifold is covered by exactly two facets in opposite directions.
    fn assert_closed(mesh: &Mesh) {
        let mut ids: HashMap<[u64; 3], u32> = HashMap::new();
        let mut coords: Vec<Vec3> = Vec::new();
        let mut id = |p: &Vec3| {
            *ids.entry(p.map(f64::to_bits)).or_insert_with(|| {
                coords.push(*p);
                coords.len() as u32 - 1
            })
        };
        let mut edges: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
        for tri in &mesh.triangles {
            let mut face = [0u32; 3];
            for (k, p) in tri.iter().enumerate() {
                face[k] = id(p);
            }
            for k in 0..3 {
                let (a, b) = (face[k], face[(k + 1) % 3]);
                let e = edges.entry((a.min(b), a.max(b))).or_insert((0, 0));
                if a < b { e.0 += 1 } else { e.1 += 1 }
            }
        }
        for (&(a, b), &(f, r)) in &edges {
            assert_eq!((f, r), (1, 1), "edge {a}–{b} covered {f} forward, {r} backward");
        }
    }

    #[test]
    fn a_densely_triangulated_box_loses_only_its_interior_facets() {
        let mesh = grid_box(20, 60.0, 40.0, 6.0);
        assert_eq!(mesh.triangles.len(), 4 * 400 + 8 * 20);
        let simple = simplify_lossless(mesh.clone(), 12);
        // Every face's interior vertices are merged away; the boundary rings (the crease edges)
        // stay, so each face keeps its outline: 2 × (4n − 2) for top and bottom, 4 × 2n walls.
        assert_eq!(simple.triangles.len(), 16 * 20 - 4, "{}", simple.triangles.len());
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs());
        assert_eq!(simple.bounds(), mesh.bounds());
        assert_closed(&simple);
    }

    #[test]
    fn the_target_stops_the_merging() {
        let mesh = grid_box(20, 60.0, 40.0, 6.0);
        let n = mesh.triangles.len();
        let simple = simplify_lossless(mesh.clone(), n - 100);
        assert_eq!(simple.triangles.len(), n - 100);
        assert_closed(&simple);
    }

    #[test]
    fn nothing_flat_is_left_untouched() {
        // A tetrahedron: every vertex's neighbourhood spans several planes.
        let tetra = crate::mesh::tests::tetrahedron(10.0);
        assert_eq!(simplify_lossless(tetra.clone(), 2), tetra);
        // A cylinder wall: adjacent facets are not coplanar, so nothing merges.
        let mut wall = Vec::new();
        let (segments, bands) = (64usize, 4usize);
        for s in 0..segments {
            let (a0, a1) =
                (2.0 * std::f64::consts::PI * s as f64 / segments as f64, 2.0 * std::f64::consts::PI * (s + 1) as f64 / segments as f64);
            for b in 0..bands {
                let (z0, z1) = (b as f64, b as f64 + 1.0);
                let p = |a: f64, z: f64| [5.0 * a.cos(), 5.0 * a.sin(), z];
                wall.push([p(a0, z0), p(a1, z0), p(a1, z1)]);
                wall.push([p(a0, z0), p(a1, z1), p(a0, z1)]);
            }
        }
        let mesh = Mesh::new(wall);
        assert_eq!(simplify_lossless(mesh.clone(), 8), mesh);
    }

    #[test]
    fn simplification_is_deterministic() {
        let mesh = grid_box(12, 30.0, 20.0, 5.0);
        assert_eq!(simplify_lossless(mesh.clone(), 12), simplify_lossless(mesh.clone(), 12));
    }

    #[test]
    fn crease_corners_survive() {
        // Crease vertices sit on the boundary of two planes' regions and are never removed: after
        // collapsing, exactly the two boundary rings (4n vertices each) remain, the 8 box corners
        // included.
        let mesh = grid_box(16, 60.0, 40.0, 6.0);
        let simple = simplify_lossless(mesh.clone(), 12);
        let mut corners: Vec<Vec3> = simple.triangles.iter().flatten().copied().collect();
        corners.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        corners.dedup();
        assert_eq!(corners.len(), 2 * 4 * 16, "{}", corners.len());
        for corner in [
            [0.0, 0.0, 0.0],
            [60.0, 0.0, 0.0],
            [0.0, 40.0, 0.0],
            [60.0, 40.0, 0.0],
            [0.0, 0.0, 6.0],
            [60.0, 0.0, 6.0],
            [0.0, 40.0, 6.0],
            [60.0, 40.0, 6.0],
        ] {
            assert!(corners.contains(&corner), "{corner:?} missing");
        }
    }

    #[test]
    fn a_high_valence_fan_centre_is_fanned_not_ear_clipped() {
        // A flat disc exported as a triangle fan: the centre's link is the whole rim. With tens of
        // thousands of rim facets the star is above the ear-clip bound, so it must be fanned in
        // linear time (the link is convex), not scanned quadratically.
        let segments = 20_000usize;
        let centre = [0.0, 0.0, 0.0];
        let rim = |s: usize| {
            let a = 2.0 * std::f64::consts::PI * s as f64 / segments as f64;
            [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
        };
        let mesh = Mesh::new((0..segments).map(|s| [centre, rim(s), rim(s + 1)]).collect());
        let simple = simplify_lossless(mesh.clone(), 2);
        assert_eq!(simple.triangles.len(), mesh.triangles.len() - 2, "the centre is removed, the rim stays");
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs().max(1.0));
    }

    #[test]
    fn a_vertex_touching_a_welded_sliver_is_not_removed() {
        // A fan around the centre plus one sliver whose two corners weld to the same grid cell:
        // the sliver passes through untouched and outside the adjacency, so the centre must be
        // locked — removing it would re-triangulate across the sliver and overlap it.
        let segments = 8usize;
        let centre = [0.0, 0.0, 0.0];
        let rim = |s: usize| {
            let a = 2.0 * std::f64::consts::PI * s as f64 / segments as f64;
            [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
        };
        let mut tris: Vec<Triangle> = (0..segments).map(|s| [centre, rim(s), rim(s + 1)]).collect();
        let eps = [1e-6, 0.0, 0.0]; // welds to the centre on the weld grid
        tris.push([centre, [centre[0] + eps[0], centre[1] + eps[1], centre[2]], rim(1)]); // not collinear: a real sliver
        let mesh = Mesh::new(tris);
        assert_eq!(simplify_lossless(mesh.clone(), 2), mesh, "the welded sliver locks its corners");
    }

    #[test]
    fn a_plane_with_too_many_disjoint_corners_is_passed_through() {
        // Many disjoint triangles sharing one plane: the welded corner count would exceed
        // MAX_PLANE_VERTS, so the plane is not simplified at all — building its topology would
        // allocate more than the sandbox budget allows (review finding: ~244 MiB repro).
        let count = 110_000usize; // 3 disjoint corners each: 330k > MAX_PLANE_VERTS
        let tris: Vec<Triangle> = (0..count)
            .map(|i| {
                let x = 0.02 * i as f64;
                [[x, 0.0, 0.0], [x + 0.005, 0.0, 0.0], [x, 0.005, 0.0]]
            })
            .collect();
        let mesh = Mesh::new(tris);
        assert_eq!(simplify_lossless(mesh.clone(), 2), mesh);
    }

    #[test]
    fn a_larger_grid_box_collapses_quickly() {
        // Many removals with requeued neighbours: the worklist dedupes and prunes dead adjacency,
        // so this stays linear-ish instead of rescanning stale star entries (review finding:
        // ~10.75 billion entry checks on a 463k-triangle mesh).
        let mesh = grid_box(60, 60.0, 40.0, 6.0);
        let simple = simplify_lossless(mesh.clone(), 12);
        assert_eq!(simple.triangles.len(), 16 * 60 - 4, "{}", simple.triangles.len());
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs());
        assert_closed(&simple);
    }

    #[test]
    fn dead_and_replacement_facets_do_not_accumulate() {
        // The review's reproduction: a 350×350 grid box (492,800 facets, one plane holding 245k of
        // them) accumulated 8.7M facet records (~357 MiB) before. With periodic compaction the
        // topology stays bounded and the box still collapses to its boundary rings.
        let mesh = grid_box(350, 60.0, 40.0, 6.0);
        assert_eq!(mesh.triangles.len(), 492_800);
        let simple = simplify_lossless(mesh.clone(), 12);
        // The point of the merge is crossing the recognition gate, losslessly — not a minimal
        // triangulation (a few non-convex cascade links may keep their vertex).
        assert!(simple.triangles.len() <= crate::import::MAX_RECOGNITION_TRIANGLES, "{}", simple.triangles.len());
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs());
        assert_eq!(simple.bounds(), mesh.bounds());
        assert_closed(&simple);
    }

    #[test]
    fn weld_cells_with_distinct_coordinates_never_crack_the_mesh() {
        // Review finding: two coplanar regions whose boundary corners land in one weld cell get a
        // single representative coordinate; a removal next to such a cell used to emit fan facets
        // with that representative while surviving facets kept their own coordinate, opening
        // cracks in a closed mesh. Two unit boxes offset by less than the weld grid reproduce it;
        // a third, far-away box shows unrelated interior vertices still merge.
        let eps = 1e-6;
        let mut tris = grid_box(2, 1.0, 1.0, 1.0).triangles;
        tris.extend(grid_box(2, 1.0, 1.0, 1.0).triangles.iter().map(|t| t.map(|p| [p[0] + 1.0 + eps, p[1] + 1.0 + eps, p[2]])));
        tris.extend(grid_box(4, 1.0, 1.0, 1.0).triangles.iter().map(|t| t.map(|p| [p[0] + 100.0, p[1] + 100.0, p[2]])));
        let mesh = Mesh::new(tris);
        let simple = simplify_lossless(mesh.clone(), 10);
        assert!(simple.triangles.len() < mesh.triangles.len(), "unrelated interior vertices still merge");
        assert_closed(&simple);
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs());
        assert_eq!(simple.bounds(), mesh.bounds());
    }

    #[test]
    fn degenerate_facets_count_towards_the_target() {
        // Review finding: zero-area facets pass through, but they were subtracted from the alive
        // count, so the loop stopped with the total above the target and recognition was skipped
        // needlessly. The target is on the returned mesh, degenerates included.
        let mut tris = grid_box(300, 60.0, 40.0, 6.0).triangles; // 362,400 facets
        tris.extend(vec![[[1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [2.0, 2.0, 2.0]]; 10_000]); // zero-area
        let mesh = Mesh::new(tris);
        assert_eq!(mesh.triangles.len(), 372_400);
        let simple = simplify_lossless(mesh.clone(), crate::import::MAX_RECOGNITION_TRIANGLES);
        assert!(simple.triangles.len() <= crate::import::MAX_RECOGNITION_TRIANGLES, "{}", simple.triangles.len());
        assert!((simple.volume() - mesh.volume()).abs() < 1e-9 * mesh.volume().abs());
        assert_eq!(simple.bounds(), mesh.bounds());
    }
}
