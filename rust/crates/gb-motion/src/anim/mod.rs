//! Mechanical support/pose solver and explicit animation authoring tools.
pub mod animator;
mod along;
mod bone_tracks;
mod track_fields;
mod continuous;
mod rotation_curve;
mod drivers;
pub mod drift;
pub mod mass;
pub mod glide;
pub(crate) mod hold;
pub(crate) mod skin;
pub(crate) mod grip;
mod layer;
mod settle;
pub mod m3;
pub mod ops;
pub mod pose;
pub mod record;
pub mod rig;
pub mod solve;

pub use animator::{bend_about, Animator};
pub use rig::AnimRig;

pub(crate) fn field_groups() -> Vec<gb_core::field_fact::FieldGroup> {
    let mut groups=ops::field_groups();
    groups.extend(track_fields::groups());
    groups.extend(drift::field_groups());
    groups
}
