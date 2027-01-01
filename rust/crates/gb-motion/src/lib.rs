//! Procedural motion: posing, IK, idle, sniff, ear springs,
//! baking to keyframes, clip sampling and skinning.
pub mod pose;
pub mod clip;
pub mod bake;
mod budget;
pub mod skinning;
pub mod dynamics;
pub mod contact;
pub mod correct;
pub mod refine;
pub mod touch;
pub mod loose;
pub mod pads;
pub mod mend;
pub mod soft;
pub mod follow;
pub mod links;
pub mod glides;
pub mod reuse;
pub mod graded;
pub mod anim;
pub mod intent;

pub use pose::{Poser, align_quat, two_bone, euler_xyz};
pub use clip::{Clip, Track, Channel, Went};
pub use follow::{grips, Grip};
pub use bake::{build_clips, finish_clips, posed_clips, dynamic_chains};
pub use skinning::{posed_skin, skin_vertices, pose_at};

pub mod dispatch;
pub mod heading;
pub mod capability;
pub mod core_body;
pub mod environment;

/// Facts for the motion schemas, supplied by their accepting parsers.
pub fn field_groups() -> Vec<gb_core::field_fact::FieldGroup> {
    let mut groups=anim::field_groups();
    groups.extend(reuse::field_groups());
    groups.extend(graded::field_groups());
    groups.extend(correct::field_groups());
    groups.extend(touch::field_groups());
    groups
}
