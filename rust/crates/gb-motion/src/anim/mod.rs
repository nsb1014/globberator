//! The procedural animator: footprint
//! planning for any number of legs, slither, swim, flight, wings, parts and
//! role-based actions, recorded into looping clips.
pub mod animator;
mod along;
mod bone_tracks;
mod continuous;
mod rotation_curve;
mod drivers;
pub mod drift;
pub(crate) mod clearance;
pub mod gait;
pub mod glide;
mod fin_wave;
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

pub use animator::{available_clips, bend_about, Animator};
pub use rig::AnimRig;
