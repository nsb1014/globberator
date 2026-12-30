//! Signed-distance clay: primitives, smooth-union field sampling, surface nets,
//! Taubin smoothing and triangulation.
pub mod prim;
pub mod field;
mod sparse;
mod sweep_bound;
pub mod mesh;
pub mod mesh_sdf;
pub mod nest;
pub mod sculpt;

pub use prim::{Prim, Shape, Ring, SectionRing, Owner, BoneWeights, Bounds, rounded_end, round_section_ends, resolve_end, Caps, CapSpec};
pub use field::{Grid, Join, smin, staged, primitive_bounds, OUTSIDE};
pub use mesh::{surface_nets, quad_adjacency, taubin, triangulate, signed_volume, mesh_field, mesh_nested, ClayMesh};
