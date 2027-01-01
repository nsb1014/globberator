//! Recipe → rest-pose skinned clay mesh.
//!
//! 1. Lay out the skeleton from the spine and every limb/part mount.
//! 2. Ask each part generator for primitives (and direct meshes).
//! 3. Smooth-union the primitives per shell and mesh each zero set.
//! 4. Skin each clay vertex by the primitives closest to it.
//! 5. Drop the asset so its lowest point rests on y = 0.
mod surface;
mod diffusion;
pub mod layout;
pub mod skeleton;
pub mod joint_limits;
pub mod params;
pub mod anchor;
pub mod features;
pub mod layer;
pub mod links;
pub mod glide;
pub mod loose;
pub mod detail;
pub mod pads;
pub mod soft;
pub mod spread;
pub mod rings;
pub mod mass;
pub mod material;
pub mod sculpt;
pub mod cage;
pub mod connect;
pub mod core_body;
pub mod invariants;
pub mod graph;
pub mod scale;
pub mod skin;
pub mod stretch;
pub mod paint;
pub mod asset;
pub mod cover;
pub use cover::CoverPiece;

pub use layout::{layout, Layout, LimbEntry, PartEntry, TipContacts};
pub use asset::{assemble, assemble_layout, volume_pivot, Asset, Bone, AssembleOptions, SculptMode};

pub const CLAY_TONE: f64 = 0.55;
pub const MAX_INFLUENCES: usize = 4;

/// Structural field lookups are supplied by the actual declaration owners.
pub fn structural_field_groups() -> Vec<gb_core::field_fact::FieldGroup> {
    let mut groups=params::structural_field_groups();
    groups.extend(anchor::field_groups());
    groups.extend(features::field_groups());
    groups.extend(detail::field_groups());
    groups.extend(asset::field_groups());
    groups.extend(diffusion::field_groups());
    groups.extend(glide::field_groups());
    groups.extend(joint_limits::field_groups());
    groups.extend(layer::field_groups());
    groups.extend(layout::field_groups());
    groups.extend(links::field_groups());
    groups.extend(paint::field_groups());
    groups.extend(skeleton::field_groups());
    groups.extend(sculpt::field_groups());
    groups.extend(cage::field_groups());
    groups.extend(pads::field_groups());
    groups.extend(loose::field_groups());
    groups.extend(soft::field_groups());
    groups.extend(material::field_groups());
    groups.extend(cover::field_groups());
    groups.extend(mass::field_groups());
    groups
}

pub fn structural_field_aliases() -> Vec<gb_core::field_fact::FieldAlias> {
    let mut aliases=anchor::field_aliases();
    aliases.extend(sculpt::field_aliases());
    aliases.extend(cover::field_aliases());
    aliases
}
