//! Procedural motion: posing, IK, quadruped gaits, idle, sniff, ear springs,
//! baking to keyframes, clip sampling and skinning.
pub mod pose;
pub mod clip;
pub mod quadruped;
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
pub mod anim;

pub use pose::{Poser, align_quat, two_bone, euler_xyz};
pub use clip::{Clip, Track, Channel, Went};
pub use follow::{grips, Grip};
pub use quadruped::{build_clips, finish_clips, posed_clips, describe_rig, default_specs, dynamic_chains, gait_events, Rig};
pub use skinning::{posed_skin, skin_vertices, pose_at};

pub mod dispatch;
pub mod heading;
pub mod capability;
pub mod core_body;

pub mod native;
