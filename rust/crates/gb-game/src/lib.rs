//! Game export: real-world scale, sockets, collision, LODs sharing one UV
//! atlas, MikkTSpace tangents, and baked normal / base colour / ORM maps.
pub mod meta;
pub mod contacts;
pub mod lod;
pub mod tangents;
pub use gb_core::bvh;
pub mod bake;
pub mod material;

pub use meta::{measure, resolve_scale, scale_asset, add_sockets, collision_shapes, with_root_motion, check_bone_names, Scale};
pub use lod::{build_lods, Lod, Atlas};
pub use tangents::mikk_tangents;
pub use bake::{bake_maps, Maps, encode_png};

mod simplify;
mod unwrap;
mod fit;
