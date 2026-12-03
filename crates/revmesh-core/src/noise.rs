//! The dihedral-angle profile of a mesh (roadmap 9.1): the share of shared edges whose dihedral
//! angle is neither flat (≈0°/180°) nor a right-angle crease (≈90°). A clean CAD export clusters
//! at those discrete values (triangulated quad faces included); a noisy scan or an organic
//! shape scatters continuously. The profile only feeds the import report's `revmesh.noisy` note
//! and later the dual-path preprocessing decision — it never changes a recognition verdict.
//!
//! Deterministic: edges are keyed on the weld grid, buckets are `BTreeMap`s.

use std::collections::BTreeMap;

use crate::mesh::{Mesh, Vec3, cross, dot, length, sub};

/// The dihedral-angle profile of a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NoiseProfile {
    /// The share of shared edges that are flat (dihedral ≈ 0° or 180°).
    pub flat_share: f64,
    /// The share of shared edges that are right-angle creases (dihedral ≈ 90°).
    pub crease_share: f64,
    /// The share of shared edges with any other dihedral angle — the noise/organic mass.
    pub scatter_share: f64,
    /// Whether the scatter share passes the noise threshold.
    pub noisy: bool,
}

/// A mesh counts as noisy when more than this share of its shared edges scatter away from flat
/// and right-angle creases …
const NOISY_SCATTER_SHARE: f64 = 0.02;
/// … and they occupy at least this many distinct angle bins. A clean CAD export clusters at a
/// few discrete values (flat, creases, and a tessellated curve's constant step); a scan
/// scatters continuously over many.
const NOISY_SCATTER_BINS: usize = 4;

/// The dihedral angle counts as flat/crease within this many degrees; bins are this wide.
const ANGLE_BAND_DEG: f64 = 5.0;

/// Profiling allocates a facet record and roughly 1.5 edge-map entries per triangle (about
/// 330 bytes per triangle on 64-bit pointers). Above this many triangles the extra allocations
/// could push a near-limit mesh past the 128 MiB sandbox budget on top of the mesh, its fallback
/// clone and the recognition itself, so the informational note is skipped — the safe fallback is
/// unaffected.
pub(crate) const MAX_PROFILE_TRIANGLES: usize = 100_000;

/// Whether the profile of `mesh` fits the memory budget (see [`MAX_PROFILE_TRIANGLES`]).
pub(crate) fn within_profile_budget(mesh: &Mesh) -> bool {
    mesh.triangles.len() <= MAX_PROFILE_TRIANGLES
}

/// One facet's unit normal and its corners' weld-grid keys.
struct Facet {
    normal: Vec3,
    a: [i64; 3],
    b: [i64; 3],
    c: [i64; 3],
}

/// The profile of `mesh`: for every edge shared by exactly two facets, the angle between the
/// facets' unit normals (0° coplanar, 90° right-angle crease, 180° folded flat), bucketed into
/// flat / crease / scatter. Edges with a different facet count (boundary, non-manifold) are
/// ignored — the topology gate reports those separately.
pub(crate) fn dihedral_profile(mesh: &Mesh) -> NoiseProfile {
    let Some(bounds) = mesh.bounds() else { return NoiseProfile { flat_share: 0.0, crease_share: 0.0, scatter_share: 0.0, noisy: false } };
    let scale = bounds.size().into_iter().fold(0.0, f64::max);
    let grid = crate::plate::tolerance(scale) / crate::plate::WELD_GRID_TOL;
    let key = |p: Vec3| -> [i64; 3] { [0, 1, 2].map(|i| (p[i] / grid).round() as i64) };
    // edge key (sorted endpoint keys) -> (count, accumulated |cos| is not needed; the angle is
    // measured per pair below via the facets' normals)
    let mut facets: Vec<Facet> = Vec::with_capacity(mesh.triangles.len());
    for t in &mesh.triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = length(n);
        if len == 0.0 {
            continue;
        }
        facets.push(Facet { normal: n.map(|c| c / len), a: key(t[0]), b: key(t[1]), c: key(t[2]) });
    }
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = BTreeMap::new();
    for (i, f) in facets.iter().enumerate() {
        for (p, q) in [(f.a, f.b), (f.b, f.c), (f.c, f.a)] {
            let (lo, hi) = if p <= q { (p, q) } else { (q, p) };
            edges.entry((lo, hi)).or_default().push(i);
        }
    }
    let band = ANGLE_BAND_DEG.to_radians();
    let bin = |angle: f64| usize::try_from((angle.to_degrees() / ANGLE_BAND_DEG).round() as i64).unwrap_or(0);
    let (mut flat, mut crease, mut scatter, mut total) = (0usize, 0usize, 0usize, 0usize);
    let mut other_bins: BTreeMap<usize, usize> = BTreeMap::new();
    for pair in edges.values() {
        if pair.len() != 2 {
            continue;
        }
        total += 1;
        let (n0, n1) = (facets[pair[0]].normal, facets[pair[1]].normal);
        let angle = dot(n0, n1).clamp(-1.0, 1.0).acos();
        if angle < band || angle > std::f64::consts::PI - band {
            flat += 1;
        } else if (angle - std::f64::consts::FRAC_PI_2).abs() < band {
            crease += 1;
        } else {
            scatter += 1;
            *other_bins.entry(bin(angle)).or_default() += 1;
        }
    }
    let share = |n: usize| if total == 0 { 0.0 } else { n as f64 / total as f64 };
    let (flat_share, crease_share, scatter_share) = (share(flat), share(crease), share(scatter));
    // Only bins holding a visible share count: tessellation steps are one bin, noise is many.
    let occupied = other_bins.values().filter(|&&n| share(n) >= 0.005).count();
    NoiseProfile { flat_share, crease_share, scatter_share, noisy: scatter_share > NOISY_SCATTER_SHARE && occupied >= NOISY_SCATTER_BINS }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::{HoleSpec, PlateSpec};
    use crate::synth;

    fn plate() -> Mesh {
        synth::plate(
            &PlateSpec {
                x: 60.0,
                y: 40.0,
                z: 6.0,
                holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 6.0, head: None, blind: None }],
                cutouts: vec![],
                pads: vec![],
                pockets: vec![],
                bosses: vec![],
                side_bosses: vec![],
                slots: vec![],
                outline_fillet_rs: vec![],
                edge_fillet_r: None,
                top_edge_fillet: None,
                bottom_edge_fillet: None,
            },
            32,
            [0.0; 3],
        )
    }

    /// A deterministic pseudo-gaussian jitter (Box-Muller on a fixed-seed LCG — the sandbox has
    /// no system randomness, and tests must be reproducible).
    fn jitter(mesh: &Mesh, amp: f64) -> Mesh {
        use std::collections::HashMap;
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        // Jitter each shared vertex once (keyed on its exact bits), so edges stay shared.
        let mut moved: HashMap<[u64; 3], Vec3> = HashMap::new();
        Mesh::new(
            mesh.triangles
                .iter()
                .map(|t| {
                    t.map(|p| {
                        let k = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
                        *moved.entry(k).or_insert_with(|| {
                            let (u1, u2) = (next().max(1e-12), next());
                            let g = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                            [p[0] + amp * g, p[1] + amp * g, p[2] + amp * g]
                        })
                    })
                })
                .collect(),
        )
    }

    #[test]
    fn a_clean_export_is_no_scatter() {
        let p = dihedral_profile(&plate());
        assert!(!p.noisy, "{p:?}"); // the tessellated bore's constant 11.25° step is one bin, not noise
        assert!(p.flat_share > 0.4, "{p:?}");
    }

    #[test]
    fn a_noisy_scan_scatters() {
        let p = dihedral_profile(&jitter(&plate(), 0.05));
        assert!(p.noisy && p.scatter_share > NOISY_SCATTER_SHARE, "{p:?}");
    }

    #[test]
    fn the_profile_budget_bounds_the_mesh_size() {
        let small = Mesh::new(vec![[[0.0; 3]; 3]]);
        assert!(within_profile_budget(&small));
        let mut big = small.clone();
        big.triangles = vec![[[0.0; 3]; 3]; MAX_PROFILE_TRIANGLES + 1];
        assert!(!within_profile_budget(&big));
        big.triangles = vec![[[0.0; 3]; 3]; MAX_PROFILE_TRIANGLES];
        assert!(within_profile_budget(&big));
    }
}
