//! Shared math, interpolation and the recipe model.
//!
//! Coordinates: creature units, Y up, +Z forward (the glTF front), +X to the
//! creature's left. All geometry math is f64; grids and meshes store f32.

pub mod math;
pub mod bvh;
pub mod pchip;
pub mod recipe;
pub mod row;
pub mod curve;
pub mod contour;
pub mod json;
pub mod numeric;
pub mod field_fact;
mod recipe_numeric;
mod motion_numeric;
pub use motion_numeric::DYNAMICS_FIELDS;
pub use recipe_numeric::{PRIMS_PARAM_KEYS, PRIMS_SHAPE_KEYS};
pub mod diagnostic;
pub mod identity;
pub mod joint_intent;

pub use math::*;
pub use pchip::{linspace, Pchip};
pub use recipe::{Recipe, Spine, Frame, MountPoint, FORMAT};

pub mod file_access;
pub mod asset_io;
