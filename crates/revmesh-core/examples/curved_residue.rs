//! What the curved residue of a part is (roadmap 11.5, measurement before writing revolve): splits
//! the facets the combined recogniser's faces gate refuses as tilted into smooth
//! patches and classifies each one — rotational (cone, torus, sphere, any surface of revolution),
//! extruded or a slanted plane (line geometry), helical, or free form — then groups the
//! rotational patches by their axis, so the report says how much of the curved surface one
//! revolve about one axis would explain. Measurement only: nothing is written.
//!
//! ```sh
//! cargo run -q --release -p revmesh-core --example curved_residue -- [--json] FILE_OR_DIR...
//! ```
//!
//! Per part: the tilted share of the surface, the share of the tilted area per class, the
//! largest same-axis rotational group (its share, axis and whether it lies along X, Y or Z), the
//! number of distinct rotational axes, the share of the whole surface one revolve about that
//! axis is consistent with (`lathe_pct`), and the combined recogniser's stage. The tilted facets
//! are the ones the faces gate itself refuses (`recognize::tilted_residue`: after its near-axis
//! snapping, needle dropping and the bores, chamfers, tapers, curved walls and bands it sets
//! aside); `raw_tilted_pct` is the raw mesh's tilted share, for comparison.

use std::collections::HashMap;

use revmesh_core::{
    format, kinematic,
    kinematic::KinematicSurface,
    mesh::{Mesh, Vec3, cross, dot, length, sub},
    recognize,
    surface::{self, CurvedSurface, Facet},
};

/// Smooth-patch split: adjacent tilted facets whose normals differ by more than this stay apart
/// (a coarse 16-segment circle steps 22.5°; a 45° chamfer crease is a real edge).
const SMOOTH_DOT: f64 = 0.82;

/// The second split of a patch no class fits (about 11°).
const STRICT_DOT: f64 = 0.98;

/// The class of one patch.
#[derive(Clone, Debug)]
enum Class {
    /// A surface of revolution about the line through `base` along `axis`.
    Rotational { axis: Vec3, base: Vec3 },
    /// A sphere (rotational about any axis through its centre).
    Sphere { centre: Vec3 },
    /// Line geometry: an extrusion along `direction` (a slanted plane counts, its direction the
    /// one of its longest side is arbitrary, so `None`).
    Line { direction: Option<Vec3> },
    /// A screw surface with a real pitch (a thread, or a faceting artefact the screw fit absorbs).
    Helical,
    /// Fits none of the above.
    Free,
    /// Too few facets to fit anything (under 6).
    Small,
}

impl Class {
    fn name(&self) -> &'static str {
        match self {
            Class::Rotational { .. } | Class::Sphere { .. } => "rotational",
            Class::Line { direction: None } => "plane",
            Class::Line { direction: Some(d) } if aligned(*d).is_some() => "extruded_axis",
            Class::Line { .. } => "extruded",
            Class::Helical => "helical",
            Class::Free => "free",
            Class::Small => "small",
        }
    }
}

fn area(f: &Facet) -> f64 {
    0.5 * length(cross(sub(f.0[1], f.0[0]), sub(f.0[2], f.0[0])))
}

fn key(p: Vec3) -> [i64; 3] {
    p.map(|c| (c * 1e4).round() as i64)
}

/// Smooth patches of the facets `idx` (edge-connected, normals within [`SMOOTH_DOT`]).
fn patches(facets: &[Facet], idx: &[usize], smooth: f64) -> Vec<Vec<usize>> {
    let mut edges: HashMap<([i64; 3], [i64; 3]), Vec<usize>> = HashMap::new();
    for &i in idx {
        let t = &facets[i].0;
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            edges.entry(if a < b { (a, b) } else { (b, a) }).or_default().push(i);
        }
    }
    let mut nbrs: HashMap<usize, Vec<usize>> = HashMap::new();
    for list in edges.values() {
        for (x, &a) in list.iter().enumerate() {
            for &b in &list[x + 1..] {
                if dot(facets[a].1, facets[b].1) >= smooth {
                    nbrs.entry(a).or_default().push(b);
                    nbrs.entry(b).or_default().push(a);
                }
            }
        }
    }
    let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for &s in idx {
        if !seen.insert(s) {
            continue;
        }
        let (mut stack, mut patch) = (vec![s], vec![]);
        while let Some(i) = stack.pop() {
            patch.push(i);
            for &j in nbrs.get(&i).map_or(&[][..], |v| &v[..]) {
                if seen.insert(j) {
                    stack.push(j);
                }
            }
        }
        out.push(patch);
    }
    out
}

/// The class of one patch: a slanted plane, else the kinematic class, else a primitive fit.
fn classify(facets: &[Facet], patch: &[usize], tol: f64) -> Class {
    let sub_facets: Vec<Facet> = patch.iter().map(|&i| facets[i]).collect();
    let n0 = sub_facets[0].1;
    if sub_facets.iter().all(|f| dot(f.1, n0) > 0.9998) {
        return Class::Line { direction: None };
    }
    if sub_facets.len() < 6 {
        return Class::Small;
    }
    if let Some(k) = kinematic::classify_kinematic(&sub_facets, tol) {
        return match k {
            KinematicSurface::Rotational { axis, base, .. } => Class::Rotational { axis, base },
            // A cone is a surface of revolution about its axis, through its apex.
            KinematicSurface::Conical { axis, apex, .. } => Class::Rotational { axis, base: apex },
            KinematicSurface::Spherical { centre, .. } => Class::Sphere { centre },
            KinematicSurface::Extruded { direction, .. } => Class::Line { direction: Some(direction) },
            // A zero-pitch screw fit is a surface of revolution that only passed the looser fit:
            // keep its axis so it groups with the rotational patches.
            KinematicSurface::Helical { axis, pitch, .. } if (pitch / patch_size(&sub_facets)).abs() < 1e-3 => {
                axis_point(&sub_facets, axis).map_or(Class::Free, |base| Class::Rotational { axis, base })
            }
            KinematicSurface::Helical { .. } => Class::Helical,
        };
    }
    match surface::classify_curved_whole(&sub_facets, tol) {
        Some(CurvedSurface::Cylinder { axis, .. }) => Class::Line { direction: Some(axis) },
        Some(CurvedSurface::Cone { axis, apex, .. }) => Class::Rotational { axis, base: apex },
        Some(CurvedSurface::Torus { axis, centre, .. }) => Class::Rotational { axis, base: centre },
        Some(CurvedSurface::Sphere { centre, .. }) => Class::Sphere { centre },
        None => match surface::classify_revolve(&sub_facets, tol) {
            Some(r) => Class::Rotational { axis: r.axis, base: r.base },
            None => Class::Free,
        },
    }
}

/// The point on the axis of direction `axis` that the facets' normal lines meet best (least
/// squares, the point square to the axis through the origin): `(c - p) . (n x a) = 0` per facet.
fn axis_point(facets: &[Facet], axis: Vec3) -> Option<Vec3> {
    let mut m = [[0.0; 3]; 3];
    let mut r = [0.0; 3];
    for (t, n) in facets {
        let w = cross(*n, axis);
        let c = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
        let rhs = dot(w, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += w[i] * w[j];
            }
            r[i] += w[i] * rhs;
        }
    }
    // Pin the free direction along the axis: p . a = 0.
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] += axis[i] * axis[j];
        }
    }
    solve3(m, r)
}

/// Solves `m x = r` by Cramer's rule; `None` when `m` is singular.
fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<Vec3> {
    let det = |a: [[f64; 3]; 3]| dot(a[0], cross(a[1], a[2]));
    let d = det(m);
    if d.abs() < 1e-12 {
        return None;
    }
    let col = |k: usize| {
        let mut a = m;
        for i in 0..3 {
            a[i][k] = r[i];
        }
        det(a) / d
    };
    Some([col(0), col(1), col(2)])
}

/// The largest corner distance from the first corner, a patch's size.
fn patch_size(facets: &[Facet]) -> f64 {
    let o = facets[0].0[0];
    facets.iter().flat_map(|f| f.0.iter()).map(|p| length(sub(*p, o))).fold(1e-12, f64::max)
}

/// Distance of point `p` from the line through `base` along unit `axis`.
fn line_dist(p: Vec3, base: Vec3, axis: Vec3) -> f64 {
    let q = sub(p, base);
    length(sub(q, axis.map(|c| c * dot(q, axis))))
}

/// Which coordinate axis `axis` lies along (within 0.5°), if any.
fn aligned(axis: Vec3) -> Option<char> {
    let i = (0..3).max_by(|&a, &b| axis[a].abs().total_cmp(&axis[b].abs()))?;
    (axis[i].abs() > 0.99996).then(|| ['X', 'Y', 'Z'][i])
}

struct Group {
    axis: Vec3,
    base: Vec3,
    area: f64,
    patches: usize,
}

/// The class areas of `facets`' smooth patches, the rotational patches grouped by axis (largest
/// first) and the dominant extrusion direction.
#[allow(clippy::type_complexity)] // three results of one pass
fn classes(facets: &[Facet], tol: f64, scale: f64) -> (std::collections::BTreeMap<&'static str, f64>, Vec<Group>, Option<Vec3>) {
    let mut by_class: std::collections::BTreeMap<&'static str, f64> = std::collections::BTreeMap::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut spheres: Vec<(Vec3, f64)> = Vec::new();
    let mut line_dirs: Vec<(Vec3, f64)> = Vec::new();
    let line_tol = (20.0 * tol).max(0.05);
    let mut work: Vec<(Vec<usize>, Class)> = Vec::new();
    let tilted: Vec<usize> = (0..facets.len()).collect();
    for patch in patches(facets, &tilted, SMOOTH_DOT) {
        let class = classify(facets, &patch, tol);
        if matches!(class, Class::Free) {
            // Re-split a free patch at gentler creases: tangent-joined different surfaces
            // (a cone running into a torus at a small angle) separate, a true free form stays.
            for sub_patch in patches(facets, &patch, STRICT_DOT) {
                let c = classify(facets, &sub_patch, tol);
                let c = if matches!(c, Class::Small) { Class::Free } else { c };
                work.push((sub_patch, c));
            }
        } else {
            work.push((patch, class));
        }
    }
    for (patch, class) in work {
        let a: f64 = patch.iter().map(|&i| area(&facets[i])).sum();
        *by_class.entry(class.name()).or_default() += a;
        match class {
            Class::Rotational { axis, base } => {
                match groups
                    .iter_mut()
                    .find(|g| dot(g.axis, axis).abs() > 0.9995 && line_dist(base, g.base, g.axis) < line_tol.max(1e-3 * scale))
                {
                    Some(g) => {
                        g.area += a;
                        g.patches += 1;
                    }
                    None => groups.push(Group { axis, base, area: a, patches: 1 }),
                }
            }
            Class::Sphere { centre } => spheres.push((centre, a)),
            Class::Line { direction: Some(d) } => line_dirs.push((d, a)),
            _ => {}
        }
    }
    // A sphere joins the group whose axis passes through its centre.
    for (centre, a) in spheres {
        match groups.iter_mut().find(|g| line_dist(centre, g.base, g.axis) < line_tol.max(1e-3 * scale)) {
            Some(g) => {
                g.area += a;
                g.patches += 1;
            }
            None => groups.push(Group { axis: [0.0, 0.0, 1.0], base: centre, area: a, patches: 1 }),
        }
    }
    groups.sort_by(|a, b| b.area.total_cmp(&a.area));
    groups.sort_by(|a, b| b.area.total_cmp(&a.area));
    // The dominant line direction (area-weighted, sign-free).
    let line_main = line_dirs.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(d, _)| *d);
    (by_class, groups, line_main)
}

#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // one part's measurement, read in one piece
fn measure(name: &str, mesh: &Mesh) -> serde_json::Value {
    let all = surface::facets(mesh);
    let scale = mesh.bounds().map_or(0.0, |b| b.size().into_iter().fold(0.0, f64::max));
    let tol = (scale * 1e-5).max(1e-3);
    let total: f64 = all.iter().map(area).sum();
    // The raw tilted facets (normal tilted to every axis), for comparison with the residue.
    let raw_tilted: f64 = all.iter().filter(|f| f.1.iter().all(|c| c.abs() > 1e-4)).map(area).sum();
    // What the faces gate refuses, after the recogniser's own preprocessing.
    let facets = recognize::tilted_residue(mesh);
    let tilted_area: f64 = facets.iter().map(area).sum();
    // Facets within 0.5° of lying along an axis: export noise or a draft, not a real curve.
    let near_axis: f64 = facets.iter().filter(|f| f.1.iter().any(|c| c.abs() < 0.0087)).map(area).sum();

    let (by_class, groups, line_main) = classes(&facets, tol, scale);
    // The lathe axis comes from the whole mesh's tilted facets: the residue no longer holds the
    // surfaces the recogniser set aside (a bore, a cone), which a lathe's are.
    let raw: Vec<Facet> = all.iter().filter(|f| f.1.iter().all(|c| c.abs() > 1e-4)).copied().collect();
    let (_, raw_groups, _) = classes(&raw, tol, scale);
    let share = |x: f64| if tilted_area > 0.0 { (1000.0 * x / tilted_area).round() / 10.0 } else { 0.0 };
    let main = groups.first();
    // Lathe check: the share of the whole surface consistent with a revolution about the main
    // axis — a cap square to it, or a facet spanning at most ~31° about the axis whose normal
    // line meets it within half the facet's extent around the axis (a strip facet's centroid
    // sits off its midline by less than that). The span limit keeps a coarse prism (a square
    // bar's sides span 90°) from passing as a lathe. Near 100 % the whole part is one revolve.
    let lathe = raw_groups.first().map_or(0.0, |g| {
        let on: f64 = all
            .iter()
            .filter(|f| {
                let n = f.1;
                if dot(n, g.axis).abs() > 0.9998 {
                    return true;
                }
                let c = f.0.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / 3.0, a[1] + p[1] / 3.0, a[2] + p[2] / 3.0]);
                let w = cross(n, g.axis);
                let wl = length(w);
                let radius = line_dist(c, g.base, g.axis);
                if wl < 1e-9 || radius < 1e-9 {
                    return false;
                }
                let w = w.map(|x| x / wl);
                let (lo, hi) =
                    f.0.iter().map(|p| dot(sub(*p, c), w)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
                let around = hi - lo;
                let miss = dot(sub(c, g.base), w).abs();
                around / radius <= 0.55 && miss <= (4.0 * tol).max(0.5 * around)
            })
            .map(area)
            .sum();
        if total > 0.0 { (1000.0 * on / total).round() / 10.0 } else { 0.0 }
    });
    let progress = recognize::combined_progress(mesh);
    serde_json::json!({
        "file": name,
        "facets": all.len(),
        "residue_facets": facets.len(),
        "lathe_axis": raw_groups.first().map(|g| g.axis.map(|c| (c * 1000.0).round() / 1000.0)),
        "raw_tilted_pct": if total > 0.0 { (1000.0 * raw_tilted / total).round() / 10.0 } else { 0.0 },
        "tilted_pct": if total > 0.0 { (1000.0 * tilted_area / total).round() / 10.0 } else { 0.0 },
        "classes_pct": by_class.iter().map(|(k, v)| (k.to_string(), serde_json::json!(share(*v)))).collect::<serde_json::Map<_, _>>(),
        "near_axis_pct": share(near_axis),
        "rot_axes": groups.len(),
        "rot_main_pct": main.map_or(0.0, |g| share(g.area)),
        "rot_main_patches": main.map_or(0, |g| g.patches),
        "rot_main_axis": main.map(|g| g.axis.map(|c| (c * 1000.0).round() / 1000.0)),
        "rot_main_along": main.and_then(|g| aligned(g.axis)).map(String::from),
        "rot_top3_pct": share(groups.iter().take(3).map(|g| g.area).sum()),
        "lathe_pct": lathe,
        "line_main_dir": line_main.map(|d| d.map(|c| (c * 1000.0).round() / 1000.0)),
        "stage": progress.name,
        "blocker": progress.blocker,
    })
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.first().is_some_and(|a| a == "--json");
    if json {
        args.remove(0);
    }
    let mut files = Vec::new();
    for a in args {
        let p = std::path::PathBuf::from(&a);
        if p.is_dir() {
            let mut v: Vec<_> = std::fs::read_dir(&p).expect("dir").map(|e| e.expect("entry").path()).collect();
            v.retain(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("stl" | "obj" | "ply")));
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    let mut rows = Vec::new();
    for path in files {
        let name = path.file_name().expect("name").to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).expect("read");
        let mesh = format::parse(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let row = measure(&name, &mesh);
        if !json {
            println!("{row}");
        }
        rows.push(row);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&rows).expect("json"));
    }
}
