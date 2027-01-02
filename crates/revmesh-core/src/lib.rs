//! # revmesh-core
//!
//! The host-independent part of revmesh: everything that turns the bytes of an STL file into a
//! SolidCraft design, without knowing anything about WebAssembly or the plugin interface.
//!
//! The pipeline is:
//!
//! 1. [`format::parse`] reads STL, OBJ or PLY into a [`mesh::Mesh`].
//! 2. [`recognize::recognize`] looks for features (plates, holes, fillets, …) in the mesh.
//! 3. [`import::import`] turns what was recognised into a [`design::Design`], a SolidCraft
//!    document with a parametric feature history, and a [`report::LossReport`] of what could not
//!    be carried over.
//!
//! The crate is kept free of host calls so that every step can be tested with `cargo test` on the
//! developer's machine. The `revmesh-plugin` crate is a thin wrapper that feeds it the file and
//! writes the design back to SolidCraft.
//!
//! Parts of the recognition are ported from [mesh2cad](https://github.com/emirmrkaljevic/mesh2cad)
//! (MIT licensed); see `NOTICE` at the repository root.

pub mod ablation;
pub mod beam;
pub mod bevel_core;
pub mod blend;
pub mod bodies;
pub mod budget;
pub mod check;
pub(crate) mod combined;
pub mod convert;
pub mod design;
pub mod edge_names;
pub mod format;
pub mod geom2d;
pub mod i18n;
pub mod import;
pub mod kinematic;
pub mod loft;
pub mod mesh;
pub(crate) mod noise;
pub mod obj;
pub mod occupancy;
pub mod outcome;
pub mod panel;
pub mod partial;
pub mod patterns;
pub mod plan;
pub mod plate;
pub mod ply;
pub mod probe;
pub mod reason;
pub mod recognize;
pub mod report;
pub mod revolve;
pub mod rim_core;
pub mod ring_core;
pub(crate) mod robust_fit;
mod round_walls;
pub mod search;
pub mod sections;
pub mod sharp_core;
pub mod shell;
pub(crate) mod simplify;
pub mod solid;
pub(crate) mod stack;
pub mod stl;
pub mod surface;
pub mod sweep;
pub mod synth;
pub mod trim;
pub mod version;

pub use format::{Format, MeshError, MeshReader};
pub use i18n::Locale;
pub use import::{ImportOptions, ImportResult, OwnedImport, Units, convert_units, import, import_mesh, import_mesh_owned};
