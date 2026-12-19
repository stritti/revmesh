//! Concave conical patches set aside after the chamfers and tapers (roadmap 11.3, the cone of
//! RM-033): a cone cut into the part — a conical recess in a pocket's floor, say — leaves
//! facets that the step-band clustering or the faces gate would otherwise take, so its curved
//! cut never reached the cuts stage. Each patch found here is taken out of the facet list and
//! carried as a [`CurvedCut`] with its exact removed volume.
//!
//! A patch is accepted only when it is a cone throughout (the kinematic fit, which already
//! checks every facet's corners against the fitted surface), concave (every facet faces the
//! axis: a removal, not a spike) and its rim lies on one plane of a face of the part, square
//! to the cone's axis (the face the cone was cut into), so the removed volume follows exactly
//! from the patch alone. Anything else stays with the readers as before.

use crate::kinematic::{KinematicSurface, classify_kinematic};
use crate::mesh::{Vec3, dot, length, sub};
use crate::recognize::CurvedCut;

use super::PARALLEL;
use super::spheres::{Corners, CurvedPatches, MIN_FACETS, rim_corners, rim_planes};

type Facet = ([Vec3; 3], Vec3);

/// The concave conical patches of `facets` (corners relative to the box's lowest corner), taken
/// out of `facets` in place, each as a curved cut.
pub(super) fn take_cones(facets: &mut Vec<Facet>, size: Vec3, tol: f64) -> CurvedPatches {
    if !crate::ablation::on(crate::ablation::Mechanism::CurvedCuts) {
        return CurvedPatches::default();
    }
    let corners = Corners::new(facets, tol);
    let along_axis = |n: Vec3| n.iter().any(|c| c.abs() >= 1.0 - PARALLEL);
    let mut seen = vec![false; facets.len()];
    let mut taken = vec![false; facets.len()];
    let mut in_patch = vec![false; facets.len()];
    let mut found = Vec::new();
    let mut patches = Vec::new();
    for start in 0..facets.len() {
        if seen[start] || along_axis(facets[start].1) {
            continue;
        }
        // One component of facets facing along no axis, joined at shared corners, as the balls
        // are: a cone's facets all face off every axis, and the face it opens into faces along
        // one, so the component is the cone alone.
        let mut component = vec![start];
        seen[start] = true;
        let mut k = 0;
        while k < component.len() {
            let i = component[k];
            k += 1;
            for c in corners.of[i] {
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
        let piece: Vec<Facet> = component.iter().map(|&i| facets[i]).collect();
        let Some(KinematicSurface::Conical { axis, apex, half_angle, height, residual }) = classify_kinematic(&piece, tol) else {
            continue;
        };
        // A cone the part could not hold is no conversion of it.
        let span = size.iter().copied().fold(0.0, f64::max);
        if height <= tol || height > span {
            continue;
        }
        // A removal, not a spike: every facet faces the axis.
        let concave = |(t, n): &Facet| {
            let cen = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            let h = dot(sub(cen, apex), axis);
            let on_axis = [apex[0] + axis[0] * h, apex[1] + axis[1] * h, apex[2] + axis[2] * h];
            dot(*n, sub(on_axis, cen)) > 0.0
        };
        if !piece.iter().all(concave) {
            continue;
        }
        for &i in &component {
            in_patch[i] = true;
        }
        // The rim must lie on one plane of a face of the part, square to the cone's axis, and
        // the fitted cone must end there: then the removed volume is the cone from the apex to
        // that plane, exactly.
        let rim = rim_corners(&component, &corners);
        let planes = rim_planes(facets, &component, &rim, &corners, &in_patch, tol);
        let volume = planes.and_then(|planes| cone_within(apex, axis, half_angle, height, &planes, tol));
        let Some(volume) =
            volume.filter(|v| *v > 0.0).filter(|_| clear_of_rest(facets, &in_patch, apex, axis, half_angle.tan(), height, tol))
        else {
            for &i in &component {
                in_patch[i] = false;
            }
            continue;
        };
        for &i in &component {
            taken[i] = true;
            seen[i] = true;
            in_patch[i] = false;
        }
        found.push(CurvedCut { surface: KinematicSurface::Conical { axis, apex, half_angle, height, residual }, volume });
        patches.extend(piece);
    }
    drop(corners);
    if found.is_empty() {
        return CurvedPatches { cuts: found, facets: patches };
    }
    let mut i = 0;
    facets.retain(|_| {
        i += 1;
        !taken[i - 1]
    });
    facets.shrink_to_fit();
    CurvedPatches { cuts: found, facets: patches }
}

/// The cone's volume from its apex to the one rim plane, when the rim lies on exactly one face
/// plane and the cone's axis is square to it (the face the cone was cut into): `None` when the
/// rim lies on several planes, the axis is slanted in the face or the fitted cone does not end
/// at the plane.
fn cone_within(apex: Vec3, axis: Vec3, half_angle: f64, height: f64, planes: &[Option<(f64, f64)>; 3], tol: f64) -> Option<f64> {
    let mut planes = planes.iter().enumerate().filter_map(|(a, p)| p.map(|(l, _)| (a, l)));
    let (a, level) = planes.next()?;
    if planes.next().is_some() {
        return None;
    }
    // The rim circle lies in the face plane, so the axis stands square to it; the plane cuts the
    // cone at the fitted height only then.
    if axis[a].abs() < 1.0 - PARALLEL {
        return None;
    }
    let h = (level - apex[a]) / axis[a];
    if h <= 0.0 || (h - height).abs() > tol {
        return None;
    }
    let radius = half_angle.tan() * h;
    (radius > tol).then_some(std::f64::consts::PI * radius * radius * h / 3.0)
}

/// Whether the cone removes only itself: no facet outside the patch reaches into the region
/// between the apex and the rim plane (a rib the mesh keeps would be taken with it). Sampled
/// at each facet's corners, side middles and centre; a facet side whose ends lie on the cone
/// is a chord of its rim, whose middle may dip inside by the chord's sagitta, and a sliver
/// that slips between the samples shows in the volume gate that follows.
fn clear_of_rest(facets: &[Facet], in_patch: &[bool], apex: Vec3, axis: Vec3, tan: f64, height: f64, tol: f64) -> bool {
    let rim = tan * height;
    // How far a chord of the rim circle `l` long dips inside it.
    let sagitta = |l: f64| rim - (rim * rim - (l * l / 4.0).min(rim * rim)).sqrt();
    let at = |p: Vec3| {
        let d = sub(p, apex);
        let h = dot(d, axis);
        let radial = length(sub(d, [axis[0] * h, axis[1] * h, axis[2] * h]));
        (h, radial)
    };
    facets.iter().zip(in_patch).filter(|(_, p)| !**p).all(|((t, _), _)| {
        let ends = t.map(at);
        // A side whose both ends lie on the cone, at its rim, is a chord of the rim circle.
        let chord = (0..3)
            .filter(|&k| {
                let (h0, r0) = ends[k];
                let (h1, r1) = ends[(k + 1) % 3];
                (h0 - height).abs() <= tol && (h1 - height).abs() <= tol && (r0 - rim).abs() <= tol && (r1 - rim).abs() <= tol
            })
            .map(|k| sagitta(length(sub(t[k], t[(k + 1) % 3]))))
            .fold(0.0, f64::max);
        let inside = |p: Vec3| {
            let (h, radial) = at(p);
            h >= -tol && h <= height + tol && radial < tan * h - tol - chord
        };
        let mid = |u: usize, v: usize| [0, 1, 2].map(|k| f64::midpoint(t[u][k], t[v][k]));
        let cen = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        !inside(t[0]) && !inside(t[1]) && !inside(t[2]) && !inside(mid(0, 1)) && !inside(mid(1, 2)) && !inside(mid(2, 0)) && !inside(cen)
    })
}
