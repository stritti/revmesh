//! The SolidCraft design document an importer writes.
//!
//! SolidCraft's document format is internal and has no published schema. What is modelled here
//! is the subset revmesh writes, taken from designs SolidCraft itself saved as JSON (see
//! `docs/design-format.md`). SolidCraft upgrades older format versions when it opens a file, so
//! the importer pins one version, [`FORMAT`], and is tested against each SolidCraft release.
//!
//! Fields SolidCraft derives on its own (`param_names`, `face_names`, `edge_refs`) are left out.
//! `edge_names` are written: without them SolidCraft re-finds fillet edges only by their pick
//! points, which can snap to the wrong edge once a parameter moves the geometry.

mod append;
mod sketch;
#[cfg(test)]
mod tests;

pub use sketch::{
    Constraint, EllipseDimensions, Link, PointExprs, PolygonAngle, Sketch, SketchCurve, SketchPoint, SlotDimensions, axis_aligned,
    dimensioned_angle, dimensioned_sides, dimensioned_sides_for_angle, ellipse_sketch, line_arc_tangent, loops_sketch, polygon_sketch,
    polygon_sketch_arcs, polygon_sketch_dimensioned, polygons_sketch, polygons_sketch_dimensioned, rectangle_sketch, slot_sketch,
};

use serde::Serialize;

use crate::mesh::Mesh;

/// The document format version revmesh writes: `solidcraft/110`, the format SolidCraft 0.80.0 itself
/// saves. Writing the host's own format means no upgrade step runs on an imported design, so no
/// legacy marker (such as `least_face_piece_order` or a hole's `mirror_outward`) pins it to an older
/// build's behaviour. `cargo xtask plugin-test` fails while the pinned SolidCraft saves another
/// format; `cargo xtask design-format --from <old>` proves a bump rebuilds every fixture the same.
pub const FORMAT: &str = "solidcraft/110";

/// A complete SolidCraft design.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Design {
    format: &'static str,
    /// The design's name; empty names it after the imported file.
    pub name: String,
    units: &'static str,
    /// User and model parameters, in the order the parameter panel lists them.
    pub params: Vec<Param>,
    /// The timeline.
    pub features: Vec<Feature>,
    next_id: u32,
    reserved_body_names: Vec<String>,
    next_component_color_index: u32,
}

impl Design {
    /// Appends a feature to the finished design, as [`DesignBuilder::feature`] does, and returns
    /// its id: partial recognition (roadmap 8.2) adds the mesh's unrecognised regions after the
    /// recognised history.
    pub fn push_feature(&mut self, name: impl Into<String>, body_names: Vec<String>, kind: FeatureKind) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.reserved_body_names.extend(body_names.iter().cloned());
        self.features.push(Feature { id, name: name.into(), suppressed: false, body_names, participants: vec![], kind });
        id
    }

    /// Whether a fillet or chamfer has several edges to part ([`Self::part_blends`]).
    #[must_use]
    pub fn has_joint_blends(&self) -> bool {
        self.features.iter().any(|f| f.kind.blended_edges().is_some_and(|edges| edges.len() > 1))
    }

    /// Writes every fillet and chamfer of several edges as one feature per edge, in the same order and all with
    /// the same size parameter. SolidCraft refuses a feature whose own blends meet on a narrow face, where
    /// the same blends one after another build. Every edge is picked, so none takes those running on tangent
    /// to it along.
    pub fn part_blends(&mut self) {
        let features = std::mem::take(&mut self.features);
        for feature in features {
            let count = feature.kind.blended_edges().map_or(0, <[_]>::len);
            if count < 2 {
                self.features.push(feature);
                continue;
            }
            for k in 0..count {
                let mut one = feature.clone();
                if k > 0 {
                    one.id = self.next_id;
                    self.next_id += 1;
                }
                one.name = format!("{}_{}", feature.name, k + 1);
                one.kind.keep_edge(k);
                self.features.push(one);
            }
        }
    }

    /// The design as the JSON SolidCraft opens.
    ///
    /// # Panics
    ///
    /// Never: every field serialises (no maps with non-string keys, no failing `Serialize`).
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a design always serialises")
    }

    /// Writes the design as JSON to `writer` as it is serialised, without building it in memory
    /// first. The plugin writes large mesh designs this way.
    pub fn write_json<W: std::io::Write>(&self, writer: W) -> std::io::Result<()> {
        serde_json::to_writer(writer, self).map_err(std::io::Error::other)
    }

    /// The design as indented JSON, for golden files and reading by eye.
    ///
    /// # Panics
    ///
    /// Never, as [`Design::to_json`].
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).expect("a design always serialises")
    }
}

/// A named parameter.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Param {
    /// The name expressions refer to, such as `base_x`.
    pub name: String,
    /// Its expression, such as `"60 mm"` or `"base_x / 2"`.
    pub expr: String,
    unit: &'static str,
    /// `true` for a parameter that belongs to a feature (a sketch dimension), `false` for one the
    /// user sees in the parameter panel.
    pub model: bool,
}

impl Param {
    /// A user parameter in millimetres.
    #[must_use]
    pub fn user(name: impl Into<String>, millimetres: f64) -> Self {
        Self { name: name.into(), expr: format!("{} mm", fmt_number(millimetres)), unit: "mm", model: false }
    }

    /// A user parameter in millimetres driven by `expr`, which follows the parameters it names.
    #[must_use]
    pub fn user_expr(name: impl Into<String>, expr: impl Into<String>) -> Self {
        Self { name: name.into(), expr: expr.into(), unit: "mm", model: false }
    }

    /// A model parameter (a sketch dimension) driven by `expr`.
    #[must_use]
    pub fn model(name: impl Into<String>, expr: impl Into<String>) -> Self {
        Self { name: name.into(), expr: expr.into(), unit: "mm", model: true }
    }

    /// A model parameter for an angle dimension, driven by `expr` (in degrees).
    #[must_use]
    pub fn model_angle(name: impl Into<String>, expr: impl Into<String>) -> Self {
        Self { name: name.into(), expr: expr.into(), unit: "deg", model: true }
    }

    /// A user parameter without a unit, such as a pattern's count (SolidCraft refuses a length
    /// as a count).
    #[must_use]
    pub fn count(name: impl Into<String>, count: usize) -> Self {
        Self { name: name.into(), expr: count.to_string(), unit: "", model: false }
    }

    /// A user parameter in degrees.
    #[must_use]
    pub fn angle(name: impl Into<String>, degrees: f64) -> Self {
        Self { name: name.into(), expr: format!("{} deg", fmt_number(degrees)), unit: "deg", model: false }
    }
}

/// One timeline entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Feature {
    /// Unique within the design; later features refer to earlier ones by it.
    pub id: u32,
    /// The name shown in the timeline.
    pub name: String,
    suppressed: bool,
    /// Bodies this feature creates.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub body_names: Vec<String>,
    /// The only bodies a solid-modifying feature works on; empty for every body it meets. Set where
    /// the design has several bodies ([`Design::append`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<String>,
    /// What the feature is.
    #[serde(flatten)]
    pub kind: FeatureKind,
}

/// The turn of a [`FeatureKind::Move`]: right-handed about an axis through a point, before the
/// translation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MoveTurn {
    /// The axis's direction.
    pub rotate_axis: [f64; 3],
    /// The angle, as an expression.
    pub angle: String,
    /// A point on the axis, as three expressions.
    pub origin: [String; 3],
}

/// The kinds of feature revmesh writes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeatureKind {
    /// A mesh body, as SolidCraft's own STL import makes it.
    MeshImport {
        /// The file it came from.
        file: String,
        /// The meshes, one body each.
        meshes: Vec<MeshData>,
    },
    /// A sketch on an origin plane.
    Sketch {
        /// The plane.
        plane: Plane,
        /// Its geometry and constraints.
        sketch: Sketch,
    },
    /// An extrusion of every profile of a sketch.
    Extrude {
        /// The sketch feature's id.
        sketch: u32,
        /// Which profiles.
        profiles: Profiles,
        /// How far.
        extent: Extent,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A solid through two sections, its walls ruled between them.
    Loft {
        /// The sections in order.
        sections: Vec<LoftSection>,
        /// What the loft does to existing bodies.
        operation: Operation,
    },
    /// Every profile of a sketch turned a full turn about a world axis through the origin
    /// (roadmap 11.5): a turned part.
    Revolve {
        /// The sketch feature's id.
        sketch: u32,
        /// Which profiles.
        profiles: Profiles,
        /// The axis it turns about.
        axis: RevolveAxis,
        /// How far it turns (an expression).
        angle: String,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A hole drilled from a face.
    Hole {
        /// The entry point as numbers, a pick SolidCraft uses to find the face.
        position: [f64; 3],
        /// The entry point as expressions, which follow parameters.
        at: [String; 3],
        /// The drilling direction.
        direction: [f64; 3],
        /// The diameter expression.
        diameter: String,
        /// How deep a blind hole goes from the face (an expression); through all without it.
        #[serde(skip_serializing_if = "Option::is_none")]
        depth: Option<String>,
        /// The hole's kind.
        hole: HoleKind,
    },
    /// Copies of earlier features (holes), in a row, a grid or round an axis.
    Pattern {
        /// The ids of the features it repeats.
        features: Vec<u32>,
        /// Where the copies go.
        pattern: PatternKind,
    },
    /// A cylinder primitive: `base` is the centre of its bottom face (three expressions), and it
    /// stands `height` along `axis`.
    Cylinder {
        /// The bottom face's centre.
        base: [String; 3],
        /// The direction from the bottom to the top.
        axis: [f64; 3],
        /// The radius expression.
        radius: String,
        /// The height expression.
        height: String,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A cone primitive (a frustum): `base` is the centre of its bottom circle of `radius`, its
    /// top circle of `top_radius` lies `height` along `axis`.
    Cone {
        /// The bottom circle's centre.
        base: [String; 3],
        /// The direction from the bottom to the top.
        axis: [f64; 3],
        /// The bottom radius expression.
        radius: String,
        /// The top radius expression.
        top_radius: String,
        /// The height expression.
        height: String,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A chamfer of edges: `distance` along the first face (the one facing up most), and
    /// `distance2` along the second when the two differ.
    Chamfer {
        /// Topological names of the edges, as for a fillet.
        edge_names: Vec<String>,
        /// One point on each edge.
        edges: Vec<[f64; 3]>,
        /// The distance along the first face (an expression).
        distance: String,
        /// How the chamfers close a corner all of whose edges are chamfered: `"chamfer"` cuts it off with a
        /// flat facet; without it they run on until they meet in a point.
        #[serde(skip_serializing_if = "Option::is_none")]
        corner: Option<&'static str>,
        /// The distance along the second face, if it differs.
        #[serde(skip_serializing_if = "Option::is_none")]
        distance2: Option<String>,
        /// Whether a picked edge takes the edges running on tangent to it along, too; SolidCraft
        /// does unless this says `false`.
        #[serde(skip_serializing_if = "Option::is_none")]
        tangent_chain: Option<bool>,
    },
    /// A sphere primitive: `center` is its centre (three expressions, as the host's sphere schema
    /// spells it) and `radius` its radius.
    Sphere {
        /// The centre.
        #[serde(rename = "center")]
        centre: [String; 3],
        /// The radius expression.
        radius: String,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A box primitive from its lowest `corner` (three expressions), `length` along X, `width`
    /// along Y and `height` along Z.
    Box {
        /// The lowest corner.
        corner: [String; 3],
        /// Along X.
        length: String,
        /// Along Y.
        width: String,
        /// Along Z.
        height: String,
        /// What it does to existing bodies.
        operation: Operation,
    },
    /// A move of whole bodies: a turn, if any, then a translation whose three parts are expressions.
    Move {
        /// The bodies it moves.
        bodies: Vec<String>,
        /// The translation along X, Y and Z.
        translate: [String; 3],
        /// The turn before it, if any.
        #[serde(flatten, skip_serializing_if = "Option::is_none")]
        turn: Option<MoveTurn>,
    },
    /// A mesh body turned into a solid (SolidCraft's `mesh.convert`): planar facets merged, a run
    /// of facets within `tolerance` of an arc rebuilt as a cylinder. Not parametric; partial
    /// recognition (roadmap 8.2) turns the mesh's unrecognised regions into solids with it.
    MeshConvert {
        /// The mesh body, by name.
        body: String,
        /// How far the rebuilt faces may stray from the facets, as an expression.
        tolerance: String,
        /// How the faces are found.
        #[serde(skip_serializing_if = "ConvertMethod::is_standard")]
        method: ConvertMethod,
    },
    /// A boolean of whole bodies (SolidCraft's `solid.combine`): the `tools` joined to, cut from
    /// or intersected with the `target`, and used up unless `keep_tools`.
    Combine {
        /// The body the tools combine with.
        target: String,
        /// The tool bodies.
        tools: Vec<String>,
        /// What the tools do to the target.
        operation: Operation,
        /// Whether the tools stay as bodies.
        keep_tools: bool,
    },
    /// A constant-radius fillet.
    Fillet {
        /// Topological names of the edges, which keep the fillet on the right edges when
        /// parameters change. `F<id>:side:<line>` is the side face an extrusion `<id>` made from
        /// sketch line `<line>`; an edge is two faces joined by `|`.
        edge_names: Vec<String>,
        /// A point on each edge, in the same order.
        edges: Vec<[f64; 3]>,
        /// The radius expression.
        radius: String,
        /// Whether a picked edge takes the edges running on tangent to it along, too; SolidCraft
        /// does unless this says `false`.
        #[serde(skip_serializing_if = "Option::is_none")]
        tangent_chain: Option<bool>,
    },
}

/// How `mesh_convert` finds a mesh's faces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConvertMethod {
    /// Merged planar facets, and cylinders where the mesh has one cross-section; the host's
    /// default, left out of the design.
    #[default]
    Standard,
    /// Planes, cylinders, cones, spheres and tori fitted to the mesh ([`crate::solid`]).
    Reconstruct,
}

impl ConvertMethod {
    #[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
    fn is_standard(&self) -> bool {
        *self == Self::Standard
    }
}

/// A mesh body, serialised in SolidCraft's layout: `positions` (flat `x, y, z` per vertex) and
/// `triangles` (three vertex indices each).
///
/// The mesh is kept as STL has it (one vertex per triangle corner) and laid out only while the
/// design is written, so a large mesh is never held twice. Corners with the same coordinates
/// (bit for bit) are written once and shared by index: lossless, and about a third of the
/// unshared size — which is what lets SolidCraft read a mesh body of a million triangles at all
/// (it reads a design of an older format through a bounded JSON tree, refused past 256 MiB of
/// it, so an unshared body failed from about 400k triangles on). A coordinate that survives a
/// single-precision round trip is written as one (the precision STL stores it in, which keeps
/// the design small: `0.1` rather than `0.10000000149011612`); any finer coordinate is written as
/// a double, so parts far from the origin keep their precision in the mesh fallback.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshData {
    /// The body's name.
    pub name: String,
    /// The mesh.
    pub mesh: Mesh,
    /// Write every coordinate as the double it is, instead of the short single-precision form,
    /// which reads back up to half a single-precision step off. Longer, but what SolidCraft's own
    /// mesh import gives its conversion ([`crate::solid`]), which is that sensitive.
    pub exact: bool,
}

impl MeshData {
    /// The body `name` made of `mesh`.
    #[must_use]
    pub fn new(name: impl Into<String>, mesh: Mesh) -> Self {
        Self { name: name.into(), mesh, exact: false }
    }
}

/// The corner `c` (triangle `c / 3`, corner `c % 3`) of `mesh`.
fn corner(mesh: &Mesh, c: u32) -> crate::mesh::Vec3 {
    mesh.triangles[c as usize / 3][c as usize % 3]
}

/// Each corner's shared vertex number: corners with the same coordinates (bit for bit) share one,
/// numbered in the order the vertices are first used, so vertex `k` is the corner where number
/// `k` first appears. Sorting corner numbers instead of hashing coordinates keeps the extra
/// memory at two `u32`s per corner (24 bytes a triangle, against the mesh's 72).
///
/// # Panics
///
/// If the mesh has 2³² corners or more (the import's size ceiling is far below).
#[must_use]
pub fn shared_vertices(mesh: &Mesh) -> Vec<u32> {
    let corners = u32::try_from(mesh.triangles.len() * 3).expect("fewer than 2^32 corners");
    let bits = |c: u32| corner(mesh, c).map(f64::to_bits);
    // Corners ordered by coordinates, ties by number: each run is one vertex, its first entry the
    // corner it is first used at.
    let mut order: Vec<u32> = (0..corners).collect();
    order.sort_unstable_by(|&a, &b| bits(a).cmp(&bits(b)).then(a.cmp(&b)));
    // Each corner's run, and each run's first corner moved to the front of `order` in place.
    let mut ids = vec![0_u32; order.len()];
    let mut runs = 0_usize;
    for i in 0..order.len() {
        let c = order[i];
        if i == 0 || bits(order[runs - 1]) != bits(c) {
            order[runs] = c;
            runs += 1;
        }
        ids[c as usize] = u32::try_from(runs - 1).expect("fewer runs than corners");
    }
    order.truncate(runs);
    // Renumber the runs by first use: walking the corners in order, a run's first corner is the
    // first time its number comes up. `order[run]` holds that corner until then, and the new
    // number after — never the same value, as a new number is at most the corner's own.
    let mut next = 0_u32;
    for c in 0..corners {
        let run = ids[c as usize] as usize;
        if order[run] == c {
            order[run] = next;
            next += 1;
        }
        ids[c as usize] = order[run];
    }
    ids
}

impl Serialize for MeshData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeSeq, SerializeStruct};

        struct Positions<'a>(&'a Mesh, &'a [u32], bool);
        impl Serialize for Positions<'_> {
            #[allow(clippy::float_cmp)] // exact equality is intended: a coordinate is single-precision exactly when it survives the round trip
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let vertices = self.1.iter().copied().max().map_or(0, |m| m as usize + 1);
                let mut seq = serializer.serialize_seq(Some(vertices * 3))?;
                // Vertex k is written at the corner where its number first comes up.
                let mut written = 0_u32;
                for (c, &id) in (0_u32..).zip(self.1) {
                    if id != written {
                        continue;
                    }
                    written += 1;
                    for value in corner(self.0, c) {
                        if !self.2 && value == f64::from(value as f32) {
                            seq.serialize_element(&(value as f32))?;
                        } else {
                            seq.serialize_element(&value)?;
                        }
                    }
                }
                seq.end()
            }
        }
        struct Indices<'a>(&'a [u32]);
        impl Serialize for Indices<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
                for index in self.0 {
                    seq.serialize_element(index)?;
                }
                seq.end()
            }
        }

        let ids = shared_vertices(&self.mesh);
        let mut out = serializer.serialize_struct("MeshData", 3)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("positions", &Positions(&self.mesh, &ids, self.exact))?;
        out.serialize_field("triangles", &Indices(&ids))?;
        out.end()
    }
}

/// Worst-case size of the serialised mesh body in bytes: 9 coordinates per facet — short when
/// the value survives a single-precision round trip, long (full double) otherwise — plus the 3
/// vertex indices and JSON punctuation per facet.
#[must_use]
pub fn serialized_size_estimate(mesh: &Mesh) -> u64 {
    #[allow(clippy::float_cmp)] // exact equality is intended: single-precision exactly when it survives the round trip
    let bytes =
        mesh.triangles.iter().flatten().flatten().fold(0u64, |sum, value| sum + if *value == f64::from(*value as f32) { 12 } else { 26 });
    bytes + mesh.triangles.len() as u64 * 44
}

/// A sketch plane.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Plane {
    /// One of the origin planes: `XY`, `XZ` or `YZ`.
    Origin {
        /// The plane's name.
        name: &'static str,
    },
    /// A plane placed anywhere.
    Custom {
        /// Where it lies.
        plane: PlaneFrame,
    },
    /// A plane whose origin follows the design's parameters.
    Placed {
        /// Its origin, each coordinate an expression.
        origin: [String; 3],
        /// The direction of the sketch's X in world coordinates.
        x_dir: [f64; 3],
        /// The direction of the sketch's Y in world coordinates.
        y_dir: [f64; 3],
    },
}

/// Where a placed sketch plane lies: its origin and the directions of the sketch's X and Y.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaneFrame {
    /// The sketch's origin, in mm.
    pub origin: [f64; 3],
    /// The unit direction of its X.
    pub x_dir: [f64; 3],
    /// The unit direction of its Y, square to X.
    pub y_dir: [f64; 3],
}

/// Which profiles of a sketch an extrusion uses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Profiles {
    /// Every profile.
    All,
    /// The profiles whose outer loops are made of these curves (by id), the loops inside them
    /// their holes.
    Curves {
        /// Each profile's outer loop.
        loops: Vec<Vec<String>>,
    },
}

/// How far an extrusion goes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Extent {
    /// The distance expression.
    pub distance: String,
    convention: &'static str,
    direction: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    through_all: bool,
    /// Where it starts along the sketch normal, if not on the sketch plane.
    #[serde(skip_serializing_if = "Option::is_none")]
    start_offset: Option<String>,
    /// The draft angle of its walls: positive where the far end is larger.
    #[serde(skip_serializing_if = "Option::is_none")]
    taper: Option<String>,
}

/// One section of a [`FeatureKind::Loft`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoftSection {
    /// The sketch's feature id.
    pub sketch: u32,
    /// Its profiles.
    pub profiles: Profiles,
}

impl Extent {
    /// `distance` along the sketch normal.
    #[must_use]
    pub fn positive(distance: impl Into<String>) -> Self {
        Self {
            distance: distance.into(),
            convention: "total_distance",
            direction: "positive",
            through_all: false,
            start_offset: None,
            taper: None,
        }
    }

    /// The same extent, starting `offset` along the sketch normal from the sketch plane.
    #[must_use]
    pub fn starting_at(mut self, offset: impl Into<String>) -> Self {
        self.start_offset = Some(offset.into());
        self
    }

    /// The same extent, its walls drafted by the angle `taper`.
    #[must_use]
    pub fn tapered(mut self, taper: impl Into<String>) -> Self {
        self.taper = Some(taper.into());
        self
    }

    /// Through everything, both ways from the sketch plane.
    #[must_use]
    pub fn through_all() -> Self {
        Self {
            distance: "0".into(),
            convention: "total_distance",
            direction: "symmetric",
            through_all: true,
            start_offset: None,
            taper: None,
        }
    }
}

impl FeatureKind {
    /// The picks of a fillet or chamfer, one point on each edge.
    fn blended_edges(&self) -> Option<&[[f64; 3]]> {
        match self {
            Self::Fillet { edges, .. } | Self::Chamfer { edges, .. } => Some(edges),
            _ => None,
        }
    }

    /// Leaves a fillet or chamfer only its edge `k`, with the edge's name where each edge has one, and without
    /// the edges tangent to it.
    fn keep_edge(&mut self, k: usize) {
        if let Self::Fillet { edges, edge_names, tangent_chain, .. } | Self::Chamfer { edges, edge_names, tangent_chain, .. } = self {
            *edge_names = if edge_names.len() == edges.len() { edge_names.get(k).cloned().into_iter().collect() } else { Vec::new() };
            *edges = edges.get(k).copied().into_iter().collect();
            *tangent_chain = Some(false);
        }
    }

    /// Whether the feature changes the material of bodies that already exist (a cut, a join, an
    /// intersect, a hole, a pattern of those) rather than making a new body or only editing
    /// edges, sketches or placement. Converting in place scopes such features to the converted
    /// body (`participants`), as without it they work on every body of the component.
    ///
    /// The `match` lists every variant on purpose: a new kind must decide here, or the build
    /// fails, so a new material-removing feature cannot silently cut sibling bodies.
    #[must_use]
    pub fn modifies_existing_solid(&self) -> bool {
        match self {
            Self::Extrude { operation, .. }
            | Self::Cylinder { operation, .. }
            | Self::Cone { operation, .. }
            | Self::Sphere { operation, .. }
            | Self::Box { operation, .. }
            | Self::Revolve { operation, .. }
            | Self::Loft { operation, .. } => *operation != Operation::NewBody,
            Self::Hole { .. } | Self::Pattern { .. } | Self::Combine { .. } => true,
            Self::MeshImport { .. }
            | Self::MeshConvert { .. }
            | Self::Sketch { .. }
            | Self::Chamfer { .. }
            | Self::Move { .. }
            | Self::Fillet { .. } => false,
        }
    }
}

/// The axis a [`FeatureKind::Revolve`] turns about: a world axis through the origin, written as
/// SolidCraft's timeline gives it back (`{"type": "world", "axis": "Z"}`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RevolveAxis {
    /// The world axis `X`, `Y` or `Z`.
    World {
        /// The axis's letter.
        axis: &'static str,
    },
}

/// What a feature does to existing bodies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// Makes a new body.
    NewBody,
    /// Cuts the profile out of existing bodies.
    Cut,
    /// Adds to an existing body.
    Join,
    /// Keeps only what the profile's extrusion and the existing bodies have in common.
    Intersect,
}

/// Where a pattern puts its copies. Counts, spacings and the origin are expressions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PatternKind {
    /// `count1` copies `spacing1` apart along `dir1`, and as many rows of them `spacing2` apart
    /// along `dir2`; the counts include the original.
    Rectangular {
        /// First direction.
        dir1: [f64; 3],
        /// Copies along it, the original included.
        count1: String,
        /// Their spacing.
        spacing1: String,
        /// Second direction, for a grid.
        #[serde(skip_serializing_if = "Option::is_none")]
        dir2: Option<[f64; 3]>,
        /// Copies along it.
        #[serde(skip_serializing_if = "Option::is_none")]
        count2: Option<String>,
        /// Their spacing.
        #[serde(skip_serializing_if = "Option::is_none")]
        spacing2: Option<String>,
    },
    /// `count` copies spread over `angle` about the axis through `origin`.
    Circular {
        /// A point on the axis.
        origin: [String; 3],
        /// The axis direction.
        axis: [f64; 3],
        /// Copies, the original included.
        count: String,
        /// The angle they spread over (`"360 deg"`: all the way round).
        angle: String,
    },
}

/// A hole's kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HoleKind {
    /// A plain through hole.
    Simple,
    /// A through hole with a flat-bottomed recess at its mouth.
    Counterbore {
        /// The recess's diameter (an expression).
        cb_diameter: String,
        /// Its depth from the face (an expression).
        cb_depth: String,
    },
    /// A through hole with a cone at its mouth.
    Countersink {
        /// The cone's diameter at the face (an expression).
        cs_diameter: String,
        /// The cone's full angle (an expression in degrees).
        cs_angle: String,
    },
}

/// Builds a [`Design`], handing out feature ids and body names in order.
#[derive(Debug, Default)]
pub struct DesignBuilder {
    name: String,
    params: Vec<Param>,
    features: Vec<Feature>,
    bodies: Vec<String>,
    /// The next `d<n>` sequence number for a model parameter, so
    /// [`Self::next_model_param_name`] need not rescan the parameters per name.
    model_param_seq: usize,
}

impl DesignBuilder {
    /// An empty design called `name` (empty: named after the imported file).
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// Adds a parameter.
    pub fn param(&mut self, param: Param) -> &mut Self {
        self.params.push(param);
        self
    }

    /// A name for the next model parameter, `d<n>`, that no parameter has yet. The sequence
    /// advances monotonically, so allocating a name does not rescan all parameters.
    #[must_use]
    pub fn next_model_param_name(&mut self) -> String {
        loop {
            self.model_param_seq += 1;
            let name = format!("d{}", self.model_param_seq);
            if self.params.iter().all(|p| p.name != name) {
                return name;
            }
        }
    }

    /// Appends a feature and returns its id.
    pub fn feature(&mut self, name: impl Into<String>, body_names: Vec<String>, kind: FeatureKind) -> u32 {
        let id = self.features.last().map_or(1, |f| f.id + 1);
        self.bodies.extend(body_names.iter().cloned());
        self.features.push(Feature { id, name: name.into(), suppressed: false, body_names, participants: vec![], kind });
        id
    }

    /// The finished design.
    #[must_use]
    pub fn build(self) -> Design {
        let next_id = self.features.last().map_or(1, |f| f.id + 1);
        Design {
            format: FORMAT,
            name: self.name,
            units: "mm",
            params: self.params,
            features: self.features,
            next_id,
            reserved_body_names: self.bodies,
            next_component_color_index: 0,
        }
    }
}

/// A number as SolidCraft writes it in an expression: no trailing `.0`.
#[must_use]
pub fn fmt_number(value: f64) -> String {
    let text = format!("{value}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}
