//! The CAD-neutral model plan (roadmap 10.2, RM-005/RM-006): recognition's neutral intermediate
//! representation between the mesh and the design writer. Vertical slice: plates only.
//! [`ModelPlan::from_recognition`] maps a recognised plate, [`ModelPlan::to_design`] emits the
//! same design with the same feature and parameter names as the direct path, and the import
//! routes plates through it — both plugins share that import path, so the plan is the single
//! adapter and no host-specific recognition logic remains. The other recognition kinds move over
//! with their adapters later.

use crate::design::Design;
use crate::mesh::Vec3;
use crate::recognize::{PlateSpec, Recognition};

/// The schema version of a serialised plan — the version hook for the versioned artifacts of
/// RM-002 (`revmesh.report/1` on the report side).
pub const PLAN_SCHEMA: &str = "revmesh.plan/1";

/// A CAD-neutral plan of a recognised part.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelPlan {
    /// A plate, its corner at the origin, placed by `offset` where its corner was in the file.
    Plate {
        /// The plate, its corner at the origin.
        plate: PlateSpec,
        /// Where the plate's corner was in the file; the design puts it at the origin.
        offset: Vec3,
    },
}

impl ModelPlan {
    /// The plan's schema version.
    #[must_use]
    pub fn schema(&self) -> &'static str {
        PLAN_SCHEMA
    }

    /// The plan for a recognition; `None` for the kinds not moved over yet.
    #[must_use]
    pub fn from_recognition(found: &Recognition) -> Option<Self> {
        match found {
            Recognition::Plate { plate, offset } => Some(Self::Plate { plate: plate.clone(), offset: *offset }),
            _ => None,
        }
    }

    /// The plan as a parametric design, with the same feature and parameter names as the direct
    /// path (`PlateSpec::to_design_at`).
    #[must_use]
    pub fn to_design(&self, name: &str) -> Design {
        match self {
            Self::Plate { plate, offset } => plate.to_design_at(name, *offset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognize::{HoleSpec, recognize};
    use crate::synth;

    fn param_names(design: &Design) -> Vec<String> {
        let json: serde_json::Value = serde_json::from_str(&design.to_json()).expect("valid JSON");
        json["params"].as_array().expect("params").iter().map(|p| p["name"].as_str().expect("name").to_owned()).collect()
    }

    #[test]
    fn a_plate_recognition_emits_the_same_design_and_names_through_the_plan() {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: vec![2.0, 0.0, 2.0, 0.0],
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&spec, 24, [5.0, 7.0, 11.0]);
        let found = recognize(&mesh);
        let Recognition::Plate { plate, offset } = &found else { panic!("a plate: {found:?}") };
        let plan = ModelPlan::from_recognition(&found).expect("a plate has a plan");
        assert_eq!(plan.schema(), PLAN_SCHEMA);
        let direct = plate.to_design_at("", *offset);
        let via_plan = plan.to_design("");
        assert_eq!(via_plan.to_json(), direct.to_json(), "the plan emits the identical design");
        assert_eq!(param_names(&via_plan), param_names(&direct), "the plan emits the same parameter names");
        // Kinds not moved over yet have no plan.
        let tetra = crate::mesh::tests::tetrahedron(10.0);
        assert!(ModelPlan::from_recognition(&recognize(&tetra)).is_none());
    }

    /// RM-006: the import itself routes plates through the plan — both plugins share the import
    /// path, so this is the one adapter, with no host-specific recognition logic.
    #[test]
    fn the_import_routes_plates_through_the_plan() {
        let spec = PlateSpec {
            x: 60.0,
            y: 40.0,
            z: 6.0,
            holes: vec![HoleSpec { x: 30.0, y: 20.0, d: 10.0, head: None, blind: None }],
            cutouts: vec![],
            pads: vec![],
            pockets: vec![],
            bosses: vec![],
            side_bosses: Vec::new(),
            slots: vec![],
            outline_fillet_rs: Vec::new(),
            edge_fillet_r: None,
            top_edge_fillet: None,
            bottom_edge_fillet: None,
        };
        let mesh = synth::plate(&spec, 24, [0.0; 3]);
        let result = crate::import::import_mesh(&mesh, "plate.stl", &crate::ImportOptions::default());
        let plan = ModelPlan::from_recognition(&recognize(&mesh)).expect("a plate has a plan");
        assert_eq!(result.design.to_json(), plan.to_design("").to_json(), "the import's design is the plan's design");
    }
}
