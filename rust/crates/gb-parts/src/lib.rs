//! Part generators. A recipe names a part by generator id; each id maps to a
//! generator that turns the part's parameters into clay primitives, direct
//! meshes, bones and contact points.
pub mod body;
pub mod limb;
pub mod paw;
pub mod head;
pub mod ear;
pub mod blob;
pub mod prims;
pub mod sweep;
pub mod membrane;
pub mod articulation;
pub mod mesh_shape;
pub mod plate;
pub mod seat;
pub mod sections;

use gb_clay::Prim;
use gb_core::V3;

#[derive(Clone, Debug)]
pub struct BoneSpec { pub name: String, pub parent: Option<String>, pub position: V3, pub leaf: bool }
impl BoneSpec {
    pub fn new(name: &str, parent: Option<&str>, position: V3) -> Self {
        BoneSpec { name: name.into(), parent: parent.map(Into::into), position, leaf: false }
    }
}

/// A mesh built directly (features thinner than a voxel), skinned explicitly.
#[derive(Clone, Debug, Default)]
pub struct DirectMesh {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    pub weights: Vec<Vec<(String, f64)>>,
    pub tone: Option<f64>,
    /// The source region its vertices are attributed to (the owning uid and
    /// side); empty takes the owner's tag when the layout records it.
    pub tag: String,
    /// The way a stiff piece faces: its shape's z.
    pub up: Option<[f64; 3]>,
}

#[derive(Default)]
pub struct PartOut {
    pub primitives: Vec<Prim>,
    pub meshes: Vec<DirectMesh>,
    pub bones: Vec<BoneSpec>,
    pub contacts: Vec<(String, V3)>,
    pub pitch: Option<f64>,
    /// Motion data for the animator: capability, frame and hinges.
    pub anim: Option<serde_json::Value>,
}

pub const BODY_IDS: &[&str] = &["spine_body", "profile_body", "radial_body"];
pub const LIMB_IDS: &[&str] = &["chain"];
pub const TIP_IDS: &[&str] = &["paw_digitigrade"];
pub const PART_IDS: &[&str] = &["profile_head", "drop_ear", "blob", "prims", "membrane", "volume"];

pub fn implemented() -> Vec<&'static str> {
    let mut v: Vec<&str> = BODY_IDS.iter().chain(TIP_IDS).chain(PART_IDS).copied().collect();
    v.sort();
    v
}

pub fn missing(kind: &str, id: &str, table: &[&str]) -> anyhow::Error {
    anyhow::anyhow!("there is no {kind} \"{id}\". The built-in {kind}s are {}. The part library was removed: build other shapes from prims (describe --part prims), or bring in a model with import", table.join(", "))
}

/// Parser-owned structural lookup facts; generator code remains their owner.
pub fn field_groups() -> Vec<gb_core::field_fact::FieldGroup> {
    let mut groups=body::field_groups();
    groups.extend(prims::field_groups());
    groups.extend(sweep::field_groups());
    groups.extend(sections::field_groups());
    groups.extend(paw::field_groups());
    groups.extend(articulation::field_groups());
    groups.extend(mesh_shape::field_groups());
    groups
}

pub fn field_aliases() -> Vec<gb_core::field_fact::FieldAlias> {
    let mut aliases=body::field_aliases();
    aliases.extend(prims::field_aliases());
    aliases.push(gb_core::field_fact::FieldAlias::new(
        "body.params.radial_body.shapes.mesh.mesh", "parts.params.prims.shapes.mesh.mesh"));
    aliases
}
