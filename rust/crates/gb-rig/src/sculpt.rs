//! The sculpt stack: ordered, reviewable local edits to the clay field.
//!
//! ```json
//! "sculpt": {
//!   "protect": [{"membrane": "web"}],
//!   "ops": [{"id": "ridge", "op": "inflate", "frame": {"station": "mid"},
//!            "mask": {"curve": [[0.12, 0.05, -0.06], [0.12, 0.08, 0.06]]},
//!            "radius": 0.012, "falloff": 0.02, "strength": 0.008}]
//! }
//! ```
//!
//! Operations resolve in rest space once the layout is complete, against the
//! same anchors as volumes and membranes. Mask points, directions and offsets
//! are in the op's `frame`. A `pair` op is built on each side: its right copy
//! resolves the frame for the right side and mirrors local x the way an
//! anchor's `at` does, so it is the local mirror on a bent trunk.
//!
//! Field operations never read skin weights: those are computed after the
//! mesh. A `bone` or `region` filter selects the clay whose primitives that
//! bone or region owns at rest.
use crate::anchor::{self, Anchor, Ctx};
use anyhow::Result;
use gb_clay::sculpt::{Kind, Mask, Op};
use gb_clay::{Bounds, Owner, Prim};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::{json, math::*};
use serde::Serialize;
use serde_json::Value;

use gb_core::field_fact::{keys, FieldAlias, FieldFact, FieldGroup};

const STACK_FIELDS: [FieldFact; 2] = [
    FieldFact::new("protect", "Optional array of protected zones; preserve the skin and clay under each mask, with a band at its boundary."),
    FieldFact::new("ops", "Ordered array of field edits; omitted means none."),
];
const OP_FIELDS: [FieldFact; 21] = [
    FieldFact::new("id", "Required unique nonempty letters/digits/_ id for this sculpt op."),
    FieldFact::new("op", "Required discriminator: inflate,deflate,smooth,grab,flatten,bend,twist,taper,noise,envelope,crease,ridge,pinch,folds."),
    FieldFact::new("stage", "String field (default); mesh explicitly unsupported."),
    FieldFact::new("target", "Optional named region with owned clay, confines the mask to that region."),
    FieldFact::new("frame", "Optional joint/station/socket anchor frame; omitted world axes, origin zero. A pair reflects local X on the right."),
    FieldFact::new("mask", "Required spatial mask except envelope (whose group supplies it); final mask after group/target intersection must be bounded. Crease/ridge/pinch need a sphere, capsule, curve or path, a union whose members all provide a center, or intersect containing one."),
    FieldFact::new("falloff", "Fade distance, recipe units; default 2 voxels, 4 voxels for crease/ridge/pinch. Range 0..10 (line ops 1e-6..10)."),
    FieldFact::new("radius", "Fallback mask radius in recipe units; default 2 voxels, 1e-6 for crease/ridge/pinch; range 1e-6..10."),
    FieldFact::new("strength", "Number, units/default/range depend on op kind; see sculpt.ops.KIND.strength; pinch uses sculpt.ops.op.pinch.strength."),
    FieldFact::new("mirror", "String none (default) or pair (left/right copies)."),
    FieldFact::new("seed", "Unsigned whole integer, default 0; used by noise/folds."),
    FieldFact::new("enabled", "Boolean, default true. False still parses and resolves, but does not apply."),
    FieldFact::with_example("vector", "Required for grab: finite [x,y,z] displacement in op frame, recipe units.", "[0,0,0.01]"),
    FieldFact::new("normal", "Flatten plane outward normal, finite nonzero [x,y,z], normalized in op frame; default [0,1,0]. Clay behind the plane is filled and clay ahead is trimmed, within the mask."),
    FieldFact::new("length", "Recipe units, default radius, 1e-6..10; bend/twist/taper region span."),
    FieldFact::new("iterations", "Smooth iterations 1..50, envelope 0..50; default 2, numeric cast to integer."),
    FieldFact::new("size", "Noise scale (default 2 voxels) or folds wavelength (8 voxels), recipe units 1e-6..10."),
    FieldFact::new("note", "Optional metadata, unused by the parser."),
    FieldFact::with_example("group", "Envelope only: required nonempty array of region names; their clay supplies its mask, intersected with an optional mask.", "[\"body\",\"part\"]"),
    FieldFact::new("pinch", "Crease/ridge only: unitless pull toward line, default 0.5, range 0..0.9."),
    FieldFact::new("uneven", "Folds only: unevenness fraction, default 0.3, range 0..1."),
];
const OP_VARIANTS: [FieldFact; 14] = [
    FieldFact::new("inflate", "Push skin outward by a recipe-unit distance."),
    FieldFact::new("deflate", "Pull skin inward by a recipe-unit distance."),
    FieldFact::new("smooth", "Neighborhood smoothing of the clay field; not available for a morph shape."),
    FieldFact::new("grab", "Translate the masked field by vector * strength."),
    FieldFact::new("flatten", "Move toward a plane through the op frame origin. For clay, the normal points toward the outside: the half-space behind it is filled and the half-space ahead is trimmed within the mask."),
    FieldFact::new("bend", "Turn about the op frame X axis, with angle growing along +Z up to length."),
    FieldFact::new("twist", "Turn about the op frame Z axis, with angle growing along +Z up to length."),
    FieldFact::new("taper", "Scale perpendicular to frame Z, reaching the requested scale along +Z at length."),
    FieldFact::new("noise", "Apply seeded field detail; not available for a morph shape."),
    FieldFact::new("envelope", "Join/enclose named clay regions; not available for a morph shape."),
    FieldFact::new("crease", "Draw in a point/line and depress its center."),
    FieldFact::new("ridge", "Draw in a point/line and raise its center."),
    FieldFact::new("pinch", "Draw skin toward a point/line without depth."),
    FieldFact::new("folds", "Repeated folds along a finite nonzero capsule, curve or path (or intersect containing one)."),
];
const MASK_KIND_FIELDS: [FieldFact; 10] = [
    FieldFact::with_example("sphere", "Finite [x,y,z] center in frame; radius optional, defaults to consumer's fallback.", "[0,0,0]"),
    FieldFact::with_example("capsule", "Exactly two finite [x,y,z] endpoints in frame; radius optional.", "[[0,0,0],[0,0.1,0]]"),
    FieldFact::with_example("curve", "At least two finite [x,y,z] points in frame; radius optional.", "[[0,0,0],[0,0.1,0]]"),
    FieldFact::with_example("path", "At least two finite [x,y,z] points projected onto one connected skin; radius and on optional. Sculpt reads its target clay before the whole stack; other projected paths read finished skin including direct meshes. Refuses jumps or over 50000 steps.", "[[0,0,0],[0,0.1,0]]"),
    FieldFact::with_example("plane", "Finite [x,y,z] point in frame; takes the half-space behind normal. Normal optional. Unbounded alone; intersect where a bounded mask is required.", "[0,0,0]"),
    FieldFact::new("region", "String region with clay primitives; exact name or side-suffixed fallback. Selects owned clay, not skin weights."),
    FieldFact::new("bone", "String bone that owns clay; exact or side-suffixed fallback."),
    FieldFact::with_example("union", "Nonempty array of mask objects, same grammar recursively.", "[{\"sphere\":[0,0,0]},{\"sphere\":[0.1,0,0]}]"),
    FieldFact::with_example("intersect", "Nonempty array of mask objects, same grammar recursively.", "[{\"sphere\":[0,0,0]},{\"plane\":[0,0,0]}]"),
    FieldFact::with_example("invert", "One mask object, same grammar recursively. Unbounded alone.", "{\"sphere\":[0,0,0]}"),
];
const MASK_OPTIONS: [FieldFact; 3] = [
    FieldFact::new("radius", "Sphere/capsule/curve/path only: recipe units 1e-6..10. Default supplied by the consuming edit."),
    FieldFact::new("on", "Path only: optional named region to restrict projection to its connected skin."),
    FieldFact::new("normal", "Plane only: finite nonzero [x,y,z] direction in frame, normalized. Default [0,1,0]."),
];
const PROTECT_FIELDS: [FieldFact; 6] = [
    FieldFact::new("membrane", "Membrane uid; protect its built rail zones on every resolved copy. Takes precedence over region/mask. Radius defaults to 2*membrane thickness + voxel."),
    FieldFact::new("region", "Named clay region; an unsuffixed name includes its sides. Used when membrane omitted; takes precedence over mask."),
    FieldFact::new("mask", "Bounded spatial mask when membrane and region omitted; without frame, one world mask; with frame, resolve both sides."),
    FieldFact::new("frame", "Optional joint/station/socket frame for mask protection; world if omitted."),
    FieldFact::new("radius", "Recipe-unit fallback radius for membrane rails or explicit mask; 1e-6..10. Default 2*membrane thickness + voxel or voxel for mask."),
    FieldFact::new("band", "Recipe-unit protection fade band, 0..10. Default 2 voxels."),
];
const SHAPE_FIELDS: [FieldFact; 8] = [
    FieldFact::new("ops", "Ordered morph surface edits, shared sculpt grammar except smooth/noise/envelope. Can omit when stretch or moves supplied; at least one effective edit, stretch or moves required."),
    FieldFact::new("moves", "Optional explicit rest-place skin displacements."),
    FieldFact::new("stretch", "Optional length/volume morph moves skin and downstream joints; mutually exclusive with follow."),
    FieldFact::new("follow", "Optional turn-driven corrective shape, incompatible with stretch."),
    FieldFact::new("protect", "Optional protected zones, shared sculpt protection grammar."),
    FieldFact::new("pair", "True generates _L/_R names and paired ops; otherwise one shape. Right move coordinates reflect x."),
    FieldFact::new("note", "Optional metadata, unused."),
    FieldFact::new("mend", "Optional object carrying motion mend provenance, not a shape operation. Arbitrary metadata; bone is read."),
];
const MOVE_FIELDS: [FieldFact; 2] = [
    FieldFact::with_example("at", "Required 1..400 rows of six finite numbers [x,y,z,dx,dy,dz]: ungrounded rest place and recipe-unit displacement. Paired right reflects X.", "[[0,0,0,0,0.01,0]]"),
    FieldFact::new("reach", "Required recipe-unit radius 1e-6..10. Blends each displacement by distance and matching facing."),
];
const FOLLOW_FIELDS: [FieldFact; 3] = [
    FieldFact::new("bones", "Required nonempty array of exact names; paired shapes try sided name, then exact."),
    FieldFact::with_example("by", "Required finite [x,y,z] rotation vector in degrees; magnitude 1..180 at full influence, not Euler components.", "[30,0,0]"),
    FieldFact::new("from", "Fraction of by where influence begins, 0..0.95; default 0."),
];
const STRETCH_FIELDS: [FieldFact; 3] = [
    FieldFact::new("bones", "Required nonempty bone-name list; not scene root. Each needs a usable longitudinal axis; ambiguous opposing child directions refused."),
    FieldFact::new("by", "Required length ratio 0.3..3, not 1. Adds morph moves to skin and shifts child joints; not bone scale."),
    FieldFact::new("volume", "Volume compensation amount, 0..2; default 1. At authored weight w, length ratio L=1+w*(by-1); unfaded cross-section linear thickness ratio=L^(-0.5*volume). Above 1 increases radial compensation. The radial change eases near the root and any joined end, so the actual volume is not constant. For used stretches, try and build report an estimate of the affected skin's volume ratio at isolated half and full shape weight, relative to rest; unstretched skin is excluded. This is not a volume measurement of a whole posed clip or a quality verdict. The export bakes an internal thickness morph alongside the authored shape; between baked samples or crossfading baked poses, interpolation is linear rather than a new thickness solve."),
];
const MEND_FIELDS: [FieldFact; 1] = [
    FieldFact::new("bone", "Joint named by motion mend for its corrective follow; metadata, optional."),
];

// Shape edits share the op grammar, except differing defaults and unsupported group/envelope.
const SHAPE_OP_FIELDS: &[FieldFact] = &[
    FieldFact::new("id", "Optional letters/digits/_ id, unique in the shape; omitted op plus zero-based index."),
    FieldFact::new("op", "Required sculpt kind except smooth, noise and envelope."),
    OP_FIELDS[2], OP_FIELDS[3], OP_FIELDS[4],
    FieldFact::new("mask", "Required spatial mask; final mask after target intersection must be bounded. Crease/ridge/pinch need a sphere, capsule, curve or path, a union whose members all provide a center, or intersect containing one."),
    OP_FIELDS[6], OP_FIELDS[7],
    FieldFact::new("strength", "Number; units/default/range depend on kind, see shapes.ops.KIND.strength; pinch uses shapes.ops.op.pinch.strength."),
    FieldFact::new("mirror", "none or pair, default none; shape pair:true forces pair."),
    FieldFact::new("seed","Unsigned whole integer, default 0; used by folds (noise is refused)."),
    OP_FIELDS[11], OP_FIELDS[12], OP_FIELDS[13], OP_FIELDS[14],
    FieldFact::new("iterations","Accepted but unused by morph ops; smooth and envelope are refused."),
    FieldFact::new("size","Folds wavelength in recipe units, 1e-6..10; default 8 voxels."),
    OP_FIELDS[17], OP_FIELDS[19], OP_FIELDS[20],
];
const SHAPE_OP_VARIANTS: &[FieldFact] = &[
    OP_VARIANTS[0], OP_VARIANTS[1], OP_VARIANTS[3], OP_VARIANTS[4], OP_VARIANTS[5],
    OP_VARIANTS[6], OP_VARIANTS[7], OP_VARIANTS[10], OP_VARIANTS[11], OP_VARIANTS[12], OP_VARIANTS[13],
];
// The scalar pinch field (crease/ridge only) collides with the operation
// selector of the same name. Keep the scalar at ops.pinch and the explicit
// operation at ops.op.pinch; parser OP_FIELDS and OP_VARIANTS stay unchanged.
const SCULPT_PATH_VARIANTS: &[FieldFact] = &[
    OP_VARIANTS[0], OP_VARIANTS[1], OP_VARIANTS[2], OP_VARIANTS[3],
    OP_VARIANTS[4], OP_VARIANTS[5], OP_VARIANTS[6], OP_VARIANTS[7],
    OP_VARIANTS[8], OP_VARIANTS[9], OP_VARIANTS[10], OP_VARIANTS[11], OP_VARIANTS[13],
];
const SHAPE_PATH_VARIANTS: &[FieldFact] = &[
    SHAPE_OP_VARIANTS[0], SHAPE_OP_VARIANTS[1], SHAPE_OP_VARIANTS[2], SHAPE_OP_VARIANTS[3],
    SHAPE_OP_VARIANTS[4], SHAPE_OP_VARIANTS[5], SHAPE_OP_VARIANTS[6],
    SHAPE_OP_VARIANTS[7], SHAPE_OP_VARIANTS[8], SHAPE_OP_VARIANTS[10],
];
pub const KEYS: [&str; 2] = keys(&STACK_FIELDS);
pub const OP_KEYS: [&str; 21] = keys(&OP_FIELDS);
pub const OPS: [&str; 14] = keys(&OP_VARIANTS);
const MASK_KINDS: [&str; 10] = keys(&MASK_KIND_FIELDS);
const PROTECT_KEYS: [&str; 6] = keys(&PROTECT_FIELDS);

const INFLATE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Outward recipe-unit offset, 0..1; default one voxel."),
];
const DEFLATE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Inward recipe-unit offset, 0..1; default one voxel."),
];
const SMOOTH_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Unitless smoothing share, 0..1; default 0.5."),
    FieldFact::new("iterations", "Number 1..50, cast to integer; default 2."),
];
const GRAB_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Unitless multiplier of vector, 0..10; default 1."),
    OP_FIELDS[12],
];
const FLATTEN_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Share toward plane, 0..1; default 1."),
    OP_FIELDS[13],
];
const BEND_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Bend angle in degrees, -180..180; default 15. Right mirror flips sign."),
    OP_FIELDS[14],
];
const TWIST_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Twist angle in degrees, -180..180; default 15. Right mirror flips sign."),
    OP_FIELDS[14],
];
const TAPER_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Width scale, 0.05..20; default 0.8."),
    OP_FIELDS[14],
];
const NOISE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Noise amplitude, recipe units 0..1; default half voxel."),
    FieldFact::new("size", "Noise size, recipe units 1e-6..10; default 2 voxels."),
    OP_FIELDS[10],
];
const ENVELOPE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Envelope offset, recipe units 0..1; default 2 voxels."),
    FieldFact::new("iterations", "Number 0..50, cast to integer; default 2."),
    OP_FIELDS[18],
];
const CREASE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Depression depth, recipe units 0..1 and strictly less than falloff; default 2 voxels."),
    OP_FIELDS[19],
];
const RIDGE_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Raised height, recipe units 0..1 and strictly less than falloff; default 2 voxels."),
    OP_FIELDS[19],
];
const PINCH_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Unitless skin draw toward point/line, 0..0.9; default 0.5."),
];
const FOLDS_OP: &[FieldFact] = &[
    FieldFact::new("strength", "Fold height, recipe units 0..10 and <=0.5*size; default 0.25*size."),
    FieldFact::new("size", "Wavelength in recipe units, 1e-6..10; default 8 voxels."),
    OP_FIELDS[10],
    OP_FIELDS[20],
];

const SCULPT_COMMON: &[FieldFact] = &[
    OP_FIELDS[0], OP_FIELDS[1], OP_FIELDS[2], OP_FIELDS[3], OP_FIELDS[4], OP_FIELDS[5],
    OP_FIELDS[6], OP_FIELDS[7], OP_FIELDS[9], OP_FIELDS[11], OP_FIELDS[17],
];
const SHAPE_COMMON: &[FieldFact] = &[
    SHAPE_OP_FIELDS[0], SHAPE_OP_FIELDS[1], SHAPE_OP_FIELDS[2], SHAPE_OP_FIELDS[3],
    SHAPE_OP_FIELDS[4], SHAPE_OP_FIELDS[5], SHAPE_OP_FIELDS[6], SHAPE_OP_FIELDS[7],
    SHAPE_OP_FIELDS[9], SHAPE_OP_FIELDS[11], SHAPE_OP_FIELDS[17],
];

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    let mut groups = vec![
        FieldGroup::new("sculpt", &STACK_FIELDS),
        FieldGroup::new("sculpt.ops", &OP_FIELDS).rows(),
        FieldGroup::new("sculpt.ops", SCULPT_PATH_VARIANTS).variants(),
        FieldGroup::new("sculpt.ops.op", &OP_VARIANTS),
        FieldGroup::new("sculpt.ops.mask", &MASK_KIND_FIELDS),
        FieldGroup::new("sculpt.ops.mask", &MASK_OPTIONS),
        FieldGroup::new("sculpt.ops.frame", &anchor::FRAME_FIELDS),
        FieldGroup::new("sculpt.protect", &PROTECT_FIELDS).rows(),
        FieldGroup::new("shapes", &SHAPE_FIELDS).named(),
        FieldGroup::new("shapes.ops", SHAPE_OP_FIELDS).rows(),
        FieldGroup::new("shapes.ops", SHAPE_PATH_VARIANTS).variants(),
        FieldGroup::new("shapes.ops.op", SHAPE_OP_VARIANTS),
        FieldGroup::new("shapes.moves", &MOVE_FIELDS),
        FieldGroup::new("shapes.follow", &FOLLOW_FIELDS),
        FieldGroup::new("shapes.stretch", &STRETCH_FIELDS),
        FieldGroup::new("shapes.mend", &MEND_FIELDS),
    ];
    groups.push(FieldGroup::new("sculpt.ops.inflate", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.inflate", INFLATE_OP));
    groups.push(FieldGroup::new("shapes.ops.inflate", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.inflate", INFLATE_OP));
    groups.push(FieldGroup::new("sculpt.ops.deflate", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.deflate", DEFLATE_OP));
    groups.push(FieldGroup::new("shapes.ops.deflate", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.deflate", DEFLATE_OP));
    groups.push(FieldGroup::new("sculpt.ops.smooth", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.smooth", SMOOTH_OP));
    groups.push(FieldGroup::new("sculpt.ops.grab", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.grab", GRAB_OP));
    groups.push(FieldGroup::new("shapes.ops.grab", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.grab", GRAB_OP));
    groups.push(FieldGroup::new("sculpt.ops.flatten", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.flatten", FLATTEN_OP));
    groups.push(FieldGroup::new("shapes.ops.flatten", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.flatten", FLATTEN_OP));
    groups.push(FieldGroup::new("sculpt.ops.bend", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.bend", BEND_OP));
    groups.push(FieldGroup::new("shapes.ops.bend", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.bend", BEND_OP));
    groups.push(FieldGroup::new("sculpt.ops.twist", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.twist", TWIST_OP));
    groups.push(FieldGroup::new("shapes.ops.twist", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.twist", TWIST_OP));
    groups.push(FieldGroup::new("sculpt.ops.taper", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.taper", TAPER_OP));
    groups.push(FieldGroup::new("shapes.ops.taper", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.taper", TAPER_OP));
    groups.push(FieldGroup::new("sculpt.ops.noise", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.noise", NOISE_OP));
    groups.push(FieldGroup::new("sculpt.ops.envelope", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.envelope", ENVELOPE_OP));
    groups.push(FieldGroup::new("sculpt.ops.crease", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.crease", CREASE_OP));
    groups.push(FieldGroup::new("shapes.ops.crease", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.crease", CREASE_OP));
    groups.push(FieldGroup::new("sculpt.ops.ridge", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.ridge", RIDGE_OP));
    groups.push(FieldGroup::new("shapes.ops.ridge", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.ridge", RIDGE_OP));
    groups.push(FieldGroup::new("sculpt.ops.op.pinch", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.op.pinch", PINCH_OP));
    groups.push(FieldGroup::new("shapes.ops.op.pinch", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.op.pinch", PINCH_OP));
    groups.push(FieldGroup::new("sculpt.ops.folds", SCULPT_COMMON));
    groups.push(FieldGroup::new("sculpt.ops.folds", FOLDS_OP));
    groups.push(FieldGroup::new("shapes.ops.folds", SHAPE_COMMON));
    groups.push(FieldGroup::new("shapes.ops.folds", FOLDS_OP));
    groups
}

/// The same finite mask, frame and protect schemas at their actual consumers.
pub(crate) fn field_aliases() -> Vec<FieldAlias> {
    vec![
        FieldAlias::new("sculpt.ops.mask.union", "sculpt.ops.mask").rows(),
        FieldAlias::new("sculpt.ops.mask.intersect", "sculpt.ops.mask").rows(),
        FieldAlias::new("sculpt.ops.mask.invert", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.protect.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.protect.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.protect", "sculpt.protect").rows(),
        FieldAlias::new("clay.detail.mask", "sculpt.ops.mask"),
        FieldAlias::new("clay.detail.frame", "sculpt.ops.frame"),
        FieldAlias::new("cages.mask", "sculpt.ops.mask"),
        FieldAlias::new("cages.frame", "sculpt.ops.frame"),
        FieldAlias::new("pads.mask", "sculpt.ops.mask"),
        FieldAlias::new("pads.frame", "sculpt.ops.frame"),
        FieldAlias::new("pads.protect", "sculpt.protect").rows(),
        FieldAlias::new("loose.mask", "sculpt.ops.mask"),
        FieldAlias::new("loose.frame", "sculpt.ops.frame"),
        FieldAlias::new("loose.protect", "sculpt.protect").rows(),
        FieldAlias::new("soft.mask", "sculpt.ops.mask"),
        FieldAlias::new("soft.frame", "sculpt.ops.frame"),
        FieldAlias::new("soft.protect", "sculpt.protect").rows(),
        FieldAlias::new("soft.materials.mask", "sculpt.ops.mask"),
        FieldAlias::new("material.mask", "sculpt.ops.mask"),
        FieldAlias::new("material.frame", "sculpt.ops.frame"),
        FieldAlias::new("material.protect", "sculpt.protect").rows(),
        FieldAlias::new("sculpt.ops.inflate.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.inflate.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.inflate.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.inflate.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.deflate.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.deflate.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.deflate.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.deflate.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.smooth.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.smooth.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.grab.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.grab.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.grab.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.grab.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.flatten.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.flatten.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.flatten.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.flatten.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.bend.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.bend.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.bend.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.bend.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.twist.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.twist.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.twist.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.twist.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.taper.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.taper.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.taper.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.taper.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.noise.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.noise.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.envelope.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.envelope.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.crease.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.crease.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.crease.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.crease.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.ridge.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.ridge.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.ridge.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.ridge.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.op.pinch.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.op.pinch.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.op.pinch.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.op.pinch.frame", "sculpt.ops.frame"),
        FieldAlias::new("sculpt.ops.folds.mask", "sculpt.ops.mask"),
        FieldAlias::new("sculpt.ops.folds.frame", "sculpt.ops.frame"),
        FieldAlias::new("shapes.ops.folds.mask", "sculpt.ops.mask"),
        FieldAlias::new("shapes.ops.folds.frame", "sculpt.ops.frame"),
    ]
}

/// A resolved operation, by side.
#[derive(Clone)]
pub struct SculptOp {
    /// Operation id with the side suffix of a pair.
    pub name: String,
    pub id: String,
    /// Index in `sculpt.ops`.
    pub index: usize,
    /// The region the op is confined to, if it names one.
    pub target: Option<u32>,
    /// An envelope's group: regions it may join into one surface.
    pub group: Vec<u32>,
    pub op: Op,
}

/// What the report lists per operation.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub op: String,
    pub path: String,
    pub frame: Option<V3>,
    /// The frame's axes as the op uses them (x reflected on a right copy).
    pub axes: [V3; 3],
    pub enabled: bool,
    pub bounds: [V3; 2],
}

pub(crate) fn err(code: &'static str, id: &str, path: String, message: String, received: Option<Value>, allowed: Value) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, received, allowed).into()
}

pub(crate) fn vector_schema(n: usize) -> Value {
    serde_json::json!({"type":"array","minItems":n,"maxItems":n,"items":{"type":"number"}})
}

pub(crate) fn one_of_fields(keys: &[&str]) -> Value {
    serde_json::json!({"type":"object","oneOf":keys.iter().map(|key| serde_json::json!({"required":[key]})).collect::<Vec<_>>()})
}

pub(crate) fn unknown(v: &Value, allowed: &[&str], path: &str, id: &str, what: &str) -> Result<()> {
    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !allowed.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", id, format!("{path}/{}", pointer(k)), format!("{what} has no field {k:?}"),
                Some(serde_json::json!(k)), serde_json::json!({"enum":allowed})));
        }
    }
    Ok(())
}

pub(crate) fn number(v: &Value, key: &str, path: &str, id: &str, default: f64, lo: f64, hi: f64) -> Result<f64> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_f64().filter(|n| n.is_finite() && *n >= lo && *n <= hi).ok_or_else(|| err("recipe.invalidField", id,
            format!("{path}/{key}"), format!("{key} must be a number from {lo} to {hi}, got {x}"), Some(x.clone()), serde_json::json!({"type":"number","minimum":lo,"maximum":hi}))),
    }
}

fn vec3(v: &Value, path: &str, id: &str) -> Result<V3> {
    json::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()))
        .ok_or_else(|| err("recipe.invalidField", id, path.into(), format!("{path} must be [x, y, z] finite numbers, got {v}"), Some(v.clone()), vector_schema(3)))
}

/// A frame resolved for one side: origin, axes, and whether local x mirrors.
#[derive(Clone, Copy)]
pub(crate) struct Frame { pub(crate) origin: V3, pub(crate) axes: [V3; 3], pub(crate) flip: bool }

impl Frame {
    fn point(&self, q: V3) -> V3 { add(self.origin, self.dir(q)) }
    fn dir(&self, q: V3) -> V3 {
        let x = if self.flip { -q[0] } else { q[0] };
        add(add(scale(self.axes[0], x), scale(self.axes[1], q[1])), scale(self.axes[2], q[2]))
    }
}

/// What resolving needs beyond the anchor context.
pub struct Scene<'a> {
    pub ctx: &'a Ctx<'a>,
    pub anatomy: &'a crate::graph::ResolvedAnatomy,
    pub primitives: &'a [Prim],
    pub prim_region: &'a [u32],
    pub regions: &'a [String],
    pub membranes: &'a [crate::features::MembraneEntry],
    pub voxel: f64,
}

/// A paired feature needs its own side context, not a frame fixed to one side.
pub(crate) fn paired_frame(scene: &Scene, v: Option<&Value>, path: &str, id: &str, suffix: &str) -> Result<(Frame, Option<Anchor>)> {
    use gb_core::identity::Side;
    let refuse = |key: &str, allowed: &str| err("rig.fixedPairedFrame", id, format!("{path}/{key}"),
        "paired frames resolve their side from each instance".into(), v.and_then(|v| v.get(key)).cloned(),
        serde_json::json!({"description":allowed}));
    if !suffix.is_empty() && v.and_then(|v| json::s(v, "side")).is_some_and(|s| matches!(s, "L" | "R" | "center")) {
        return Err(refuse("side", "omit side for a paired frame"));
    }
    let resolved = frame(scene, v, path, id, suffix)?;
    if let Some(a) = resolved.1.as_ref().filter(|a| !suffix.is_empty() && matches!(a.kind, "joint" | "socket")) {
        // The actual joint/owner identity, not its spelling, determines whether
        // an instance is sided. A centered name can legitimately end in _L.
        let side = scene.ctx.skeleton.joints.iter().find(|j| j.name == a.bone).map(|j| j.side)
            .or_else(|| scene.anatomy.instances.iter().find(|i| i.features.iter().any(|f| f.bone == a.bone)).map(|i| i.id.side));
        if side.is_some_and(|side| side != Side::Center && side.suffix() != suffix) {
            return Err(refuse(a.kind, "joint or socket name resolving on each paired side or a centered name"));
        }
    }
    Ok(resolved)
}

pub(crate) fn frame(scene: &Scene, v: Option<&Value>, path: &str, id: &str, suffix: &str) -> Result<(Frame, Option<Anchor>)> {
    let Some(v) = v else { return Ok((Frame { origin: [0.0; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], flip: suffix == "_R" }, None)) };
    if v.get("surface").is_some() {
        return Err(err("sculpt.invalidFrame", id, format!("{path}/surface"), "a sculpt frame is a joint, station or socket".into(),
            v.get("surface").cloned(), serde_json::json!({"not":{}})));
    }
    let a = anchor::resolve(scene.ctx, v, path, id, suffix)?;
    let right = match json::s(v, "side") { Some("R") => true, Some(_) => false, None => suffix == "_R" };
    // As an anchor's `at`: local x mirrors on the right in every frame.
    let flip = right;
    Ok((Frame { origin: a.point, axes: a.axes, flip }, Some(a)))
}

/// The region named, or its side's copy.
fn region(scene: &Scene, name: &str, suffix: &str, path: &str, id: &str) -> Result<u32> {
    for n in [name.to_string(), format!("{name}{suffix}")] {
        if let Some(i) = scene.regions.iter().position(|r| *r == n) { return Ok(i as u32); }
    }
    Err(err("sculpt.unknownRegion", id, path.into(), format!("no region {name}"), Some(serde_json::json!(name)), serde_json::json!({"enum":scene.regions})))
}

/// A split between the chosen primitives and the rest of their field, over
/// the chosen ones' boxes grown by `pad`.
fn split(scene: &Scene, pick: &dyn Fn(usize, &Prim) -> bool, pad: f64) -> Option<Mask> {
    type Picked<'a> = Vec<(usize, &'a Prim)>;
    let (inside, outside): (Picked, Picked) = scene.primitives.iter().enumerate().partition(|(i, q)| pick(*i, q));
    if inside.is_empty() { return None; }
    let lo = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.min[k]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.max[k]).fold(f64::NEG_INFINITY, f64::max));
    Some(Mask::Split { inside: inside.into_iter().map(|(_, q)| q.clone()).collect(), outside: outside.into_iter().map(|(_, q)| q.clone()).collect(),
        bounds: Bounds::padded(lo, hi, pad) })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mask(scene: &Scene, v: &Value, f: &Frame, radius: f64, pad: f64, path: &str, id: &str, suffix: &str) -> Result<Mask> {
    let kinds: Vec<&str> = MASK_KINDS.iter().copied().filter(|k| v.get(*k).is_some()).collect();
    if kinds.len() != 1 {
        return Err(err("sculpt.invalidMask", id, path.into(), format!("a mask names exactly one of {} (found {})", MASK_KINDS.join(", "),
            if kinds.is_empty() { "none".into() } else { kinds.join(", ") }), Some(v.clone()), one_of_fields(&MASK_KINDS)));
    }
    let kind = kinds[0];
    let allowed: &[&str] = match kind { "plane" => &["plane", MASK_OPTIONS[2].key], "path" => &["path", MASK_OPTIONS[0].key, MASK_OPTIONS[1].key], "sphere" | "capsule" | "curve" => &[kind, MASK_OPTIONS[0].key], _ => &[kind] };
    unknown(v, allowed, path, id, &format!("a {kind} mask"))?;
    let r = number(v, "radius", path, id, radius, 1e-6, 10.0)?;
    let points = |key: &str, min: usize| -> Result<Vec<V3>> {
        let list = v[key].as_array().filter(|a| a.len() >= min).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs {min} or more points [x, y, z]"), v.get(key).cloned(), serde_json::json!({"type":"array","minItems":min,"items":vector_schema(3)})))?;
        list.iter().enumerate().map(|(i, p)| vec3(p, &format!("{path}/{key}/{i}"), id).map(|q| f.point(q))).collect()
    };
    let list = |key: &str| -> Result<Vec<Mask>> {
        let list = v[key].as_array().filter(|a| !a.is_empty()).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs one or more masks"), v.get(key).cloned(), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"object"})})))?;
        list.iter().enumerate().map(|(i, m)| mask(scene, m, f, radius, pad, &format!("{path}/{key}/{i}"), id, suffix)).collect()
    };
    Ok(match kind {
        "sphere" => Mask::Sphere { c: f.point(vec3(&v["sphere"], &format!("{path}/sphere"), id)?), r },
        "capsule" => { let p = points("capsule", 2)?; if p.len() != 2 { return Err(err("sculpt.invalidMask", id, format!("{path}/capsule"), "a capsule has two points".into(), v.get("capsule").cloned(), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"items":vector_schema(3)}))); } Mask::Capsule { a: p[0], b: p[1], r } }
        "curve" => Mask::Curve { points: points("curve", 2)?, r },
        "path" => Mask::Path { points: points("path", 2)?, r, runs: Default::default(), source_path: path.into(), source_on: v.get("on").cloned(),
            on: match v.get("on") { None => None, Some(n) => Some(region(scene, n.as_str().unwrap_or(""), suffix, &format!("{path}/on"), id)?) } },
        "plane" => {
            let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
            if len(n) < 1e-9 { return Err(err("sculpt.invalidMask", id, format!("{path}/normal"), "the normal is zero".into(), v.get("normal").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"}))); }
            Mask::Plane { p: f.point(vec3(&v["plane"], &format!("{path}/plane"), id)?), n: norm(f.dir(n)) }
        }
        "region" => {
            let name = v["region"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/region"), "region is a name".into(), v.get("region").cloned(), serde_json::json!({"type":"string"})))?;
            let r = region(scene, name, suffix, &format!("{path}/region"), id)?;
            split(scene, &|i, _| scene.prim_region[i] == r, pad).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/region"),
                format!("region {name} has no clay"), Some(serde_json::json!(name)), serde_json::json!({"description":"region has clay"})))?
        }
        "bone" => {
            let name = v["bone"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/bone"), "bone is a name".into(), v.get("bone").cloned(), serde_json::json!({"type":"string"})))?;
            let sided = format!("{name}{suffix}");
            let exact = split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if b == name), pad);
            exact.or_else(|| split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if *b == sided), pad)).ok_or_else(|| err("sculpt.unknownBone", id, format!("{path}/bone"),
                format!("no clay is owned by bone {name}"), Some(serde_json::json!(name)), serde_json::json!({"description":"bone owns clay"})))?
        }
        "union" => Mask::Union(list("union")?),
        "intersect" => Mask::Intersect(list("intersect")?),
        _ => Mask::Invert(Box::new(mask(scene, &v["invert"], f, radius, pad, &format!("{path}/invert"), id, suffix)?)),
    })
}

/// The zones every operation leaves alone, by side.
pub(crate) fn protect(scene: &Scene, v: &Value, root: &str, id: &str) -> Result<Vec<(Mask, f64)>> {
    let mut out = vec![];
    let list = match v.get("protect") { None => return Ok(out), Some(l) => l.as_array().ok_or_else(|| err("recipe.invalidField", id, format!("{root}/protect"),
        "protect is an array".into(), Some(l.clone()), serde_json::json!({"type":"array","minItems":0,"items":serde_json::json!({"type":"object"})})))? };
    for (i, p) in list.iter().enumerate() {
        let path = format!("{root}/protect/{i}");
        unknown(p, &PROTECT_KEYS, &path, id, "a protected zone")?;
        let band = number(p, "band", &path, id, 2.0 * scene.voxel, 0.0, 10.0)?;
        if let Some(uid) = p.get("membrane") {
            let uid = uid.as_str().unwrap_or("");
            let mems: Vec<_> = scene.membranes.iter().filter(|m| m.uid == uid).collect();
            if mems.is_empty() {
                return Err(err("sculpt.unknownMembrane", id, format!("{path}/membrane"), format!("no membrane {uid}"),
                    p.get("membrane").cloned(), serde_json::json!({"enum":scene.membranes.iter().map(|m|m.uid.as_str()).collect::<Vec<_>>()})));
            }
            for m in mems {
                // Each rail, as built, where the sheet is seated in the clay.
                let r = number(p, "radius", &path, id, 2.0 * m.thickness + scene.voxel, 1e-6, 10.0)?;
                for rail in &m.rails {
                    let points: Vec<V3> = rail.iter().map(|a| a.point).collect();
                    out.push((Mask::Curve { points, r }, band));
                }
            }
        } else if let Some(name) = p.get("region").and_then(Value::as_str) {
            for (k, r) in scene.regions.iter().enumerate() {
                if r == name || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(name) {
                    if let Some(m) = split(scene, &|i, _| scene.prim_region[i] == k as u32, band) { out.push((m, band)); }
                }
            }
            if out.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/region"), format!("no region {name}"), Some(serde_json::json!(name)), serde_json::json!({"enum":scene.regions}))); }
        } else if let Some(m) = p.get("mask") {
            for suffix in ["", "_R"] {
                let (f, _) = frame(scene, p.get("frame"), &format!("{path}/frame"), id, if suffix.is_empty() { "_L" } else { suffix })?;
                let r = number(p, "radius", &path, id, scene.voxel, 1e-6, 10.0)?;
                let mk = mask(scene, m, &f, r, band, &format!("{path}/mask"), id, suffix)?;
                if mk.bounds().is_none() { return Err(err("sculpt.unboundedMask", id, format!("{path}/mask"), "a protected mask must be bounded".into(), Some(m.clone()), serde_json::json!({"description":"bounded mask"}))); }
                out.push((mk, band));
                if p.get("frame").is_none() { break; }
            }
        } else {
            return Err(err("sculpt.invalidProtect", id, path, "a protected zone names a membrane, a region or a mask".into(), Some(p.clone()), one_of_fields(&["membrane","region","mask"])));
        }
    }
    Ok(out)
}

/// Skin that paths are laid on, in the recipe's space.
pub(crate) struct Ground {
    tris: Vec<[V3; 3]>,
    region: Vec<u32>,
    /// Which connected surface each triangle is part of.
    piece: Vec<u32>,
    /// The cells each triangle is in, sorted.
    cells: Vec<(u64, u32)>,
    /// Triangles that would fill more cells than they are worth.
    large: Vec<u32>,
    step: f64,
    /// For a build that only another build reads: never fail.
    draft: bool,
}

/// A triangle whose box holds more cells than this is kept out of them.
const SPREAD: i64 = 64;
/// Places along one path. More is far finer than the skin it lies on.
const LONG: usize = 50_000;

/// Shells of cells to look through before going over every triangle.
const RINGS: i32 = 6;

impl Ground {
    /// `faces` with the region of each, `step` between the places on a line.
    /// Vertices from `split` on belong to meshes that may give each face its own.
    pub fn new(at: &(dyn Fn(usize) -> V3 + Sync), faces: &[([u32; 3], u32)], split: usize, step: f64, draft: bool) -> Ground {
        use rayon::prelude::*;
        let tris: Vec<[V3; 3]> = faces.par_iter().map(|(f, _)| f.map(|i| at(i as usize))).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 { while up[i as usize] != i { up[i as usize] = up[up[i as usize] as usize]; i = up[i as usize]; } i }
        let mut up: Vec<u32> = (0..faces.iter().flat_map(|f| f.0).max().map_or(0, |m| m + 1)).collect();
        for (f, _) in faces { for k in 1..3 { let (a, b) = (top(&mut up, f[0]), top(&mut up, f[k])); up[a as usize] = b; } }
        // Those are joined where their corners meet.
        let mut corners: Vec<([i64; 3], u32)> = tris.par_iter().zip(faces).filter(|(_, f)| f.0[0] as usize >= split).flat_map_iter(|(t, f)| [0, 1, 2].map(|k| (t[k].map(|x| (x * 1e6).round() as i64), f.0[k]))).collect();
        corners.par_sort_unstable();
        for w in corners.windows(2) { if w[0].0 == w[1].0 && w[0].1 != w[1].1 { let (a, b) = (top(&mut up, w[0].1), top(&mut up, w[1].1)); up[a as usize] = b; } }
        let boxed = |t: &[V3; 3]| [f64::min as fn(f64, f64) -> f64, f64::max].map(|f| Self::cell([0, 1, 2].map(|k| f(f(t[0][k], t[1][k]), t[2][k])), step));
        let wide = |t: &[V3; 3]| { let [lo, hi] = boxed(t); (0..3).map(|k| hi[k] as i64 - lo[k] as i64 + 1).product::<i64>() > SPREAD };
        let large: Vec<u32> = (0..tris.len() as u32).filter(|&n| wide(&tris[n as usize])).collect();
        let mut cells: Vec<(u64, u32)> = tris.par_iter().enumerate().filter(|(_, t)| !wide(t)).flat_map_iter(|(n, t)| {
            let [lo, hi] = boxed(t);
            (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| (Self::key([x, y, z]), n as u32))))
        }).collect();
        cells.par_sort_unstable();
        let piece = faces.iter().map(|f| top(&mut up, f.0[0])).collect();
        Ground { tris, region: faces.iter().map(|f| f.1).collect(), piece, cells, large, step, draft }
    }

    /// The triangles that reach into a cell.
    fn held(&self, c: [i32; 3]) -> impl Iterator<Item = usize> + '_ {
        let c = Self::key(c);
        let from = self.cells.partition_point(|x| x.0 < c);
        self.cells[from..].iter().take_while(move |x| x.0 == c).map(|x| x.1 as usize)
    }

    fn key(c: [i32; 3]) -> u64 { c.iter().fold(0, |k, x| k << 21 | (*x as i64 + (1 << 20)) as u64 & 0x1f_ffff) }

    fn cell(p: V3, step: f64) -> [i32; 3] { p.map(|x| (x / step).floor() as i32) }

    /// The place nearest `p` on the triangles `of` accepts, and which triangle has it.
    fn nearest(&self, p: V3, of: &(dyn Fn(usize) -> bool + Sync)) -> Option<(V3, usize)> {
        use rayon::prelude::*;
        let look = |best: &mut (f64, V3, usize), i: usize| {
            let [a, b, c] = self.tris[i];
            // Too far for any place on it to be nearer.
            if len(sub(p, a)) - len(sub(b, a)).max(len(sub(c, a))) >= best.0 || !of(i) { return; }
            let q = gb_clay::mesh_sdf::on_triangle(p, a, b, c);
            let d = len(sub(p, q));
            if d < best.0 { *best = (d, q, i); }
        };
        let none = (f64::INFINITY, p, usize::MAX);
        let mut best = none;
        for &i in &self.large { look(&mut best, i as usize); }
        let c = Self::cell(p, self.step);
        for ring in 0..=RINGS {
            for x in -ring..=ring { for y in -ring..=ring { for z in -ring..=ring {
                if x.abs().max(y.abs()).max(z.abs()) != ring { continue; }
                for i in self.held([c[0] + x, c[1] + y, c[2] + z]) { look(&mut best, i); }
            } } }
            if best.0 <= ring as f64 * self.step { return Some((best.1, best.2)); }
        }
        let all: Vec<usize> = (0..self.tris.len()).collect();
        let best = all.par_chunks(4096).map(|list| { let mut best = none; for &i in list { look(&mut best, i); } best }).min_by(|a, b| a.0.total_cmp(&b.0))?;
        (best.2 != usize::MAX).then_some((best.1, best.2))
    }

    /// A smooth line through the places nearest `points`, all on one surface.
    fn path(&self, points: &[V3], on: Option<u32>, id: &str, names: &[String], source_path: &str, source_on: Option<&Value>) -> Result<Vec<V3>> {
        let all = |i: usize| on.is_none_or(|r| self.region[i] == r);
        let Some(first) = self.nearest(points[0], &all) else {
            return Err(err("sculpt.pathNoSkin", id, format!("{source_path}/{}",if source_on.is_some() {"on"} else {"path"}), format!("there is no skin{} for the path to lie on here", on.map_or(String::new(), |r| format!(" of {}", names[r as usize]))), source_on.cloned().or_else(|| Some(serde_json::json!({"pointCount":points.len()}))), serde_json::json!({"description":"surface contains skin for projection"})));
        };
        let piece = self.piece[first.1];
        let one = |i: usize| self.draft || self.piece[i] == piece;
        if on.is_none() && !self.draft {
            for (i, p) in points.iter().enumerate() {
                let (_, t) = self.nearest(*p, &|_| true).unwrap();
                if self.piece[t] != piece {
                    let name = |t: usize| &names[self.region[t] as usize];
                    return Err(err("sculpt.pathJumps", id, format!("{source_path}/path/{i}"), format!("the path starts on {} and its point {i} is nearest to {}, a separate surface", name(first.1), name(t)), Some(serde_json::json!({"pointIndex":i,"firstSurface":name(first.1),"pointSurface":name(t)})), serde_json::json!({"description":"all points on one connected surface"})));
                }
            }
        }
        let near = |p: V3| self.nearest(p, &one).map_or(p, |x| x.0);
        let on: Vec<V3> = points.iter().map(|p| near(*p)).collect();
        let n = on.len();
        let mut out = vec![on[0]];
        for i in 0..n - 1 {
            let (a, b) = (on[i], on[i + 1]);
            // A cubic through the points, straight past the ends.
            let before = if i > 0 { on[i - 1] } else { sub(scale(a, 2.0), b) };
            let after = if i + 2 < n { on[i + 2] } else { sub(scale(b, 2.0), a) };
            let steps = (len(sub(b, a)) / self.step).ceil().clamp(1.0, 2.0 * LONG as f64) as usize;
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                let (t2, t3) = (t * t, t * t * t);
                let p = [0, 1, 2].map(|c| 0.5 * (2.0 * a[c] + (b[c] - before[c]) * t + (2.0 * before[c] - 5.0 * a[c] + 4.0 * b[c] - after[c]) * t2 + (3.0 * a[c] - before[c] - 3.0 * b[c] + after[c]) * t3));
                let q = if k == steps { b } else { near(p) };
                if out.len() > LONG { return Err(err("sculpt.pathTooLong", id, format!("{source_path}/path"), format!("the path is more than {LONG} steps of {} long", self.step), Some(serde_json::json!(out.len())), serde_json::json!({"type":"integer","maximum":LONG}))); }
                if !self.join(&near, &mut out, q, 8) {
                    return Err(err("sculpt.pathJumps", id, format!("{source_path}/path/{}",i+1), format!("the path can't stay on the skin between its points {i} and {}", i + 1), Some(serde_json::json!({"from":i,"to":i+1})), serde_json::json!({"description":"points connected on same surface within search"})));
                }
            }
        }
        Ok(out)
    }

    /// Go on to `q`, with places between if it is far. False when the skin has a gap there.
    fn join(&self, near: &dyn Fn(V3) -> V3, out: &mut Vec<V3>, q: V3, deep: usize) -> bool {
        let last = *out.last().unwrap();
        if len(sub(q, last)) <= 2.0 * self.step { out.push(q); return true; }
        if deep == 0 { if self.draft { out.push(q); } return self.draft; }
        let mid = near(scale(add(last, q), 0.5));
        self.join(near, out, mid, deep - 1) && self.join(near, out, q, deep - 1)
    }

    pub fn lay(&self, m: &mut Mask, id: &str, names: &[String]) -> Result<()> { m.lay(&|p, on, source_path, source_on| self.path(p, on, id, names, source_path, source_on)) }
}

/// Resolve the stack. A recipe without `sculpt` has none.
pub fn resolve(recipe: &Value, scene: &Scene) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    let Some(s) = recipe.get("sculpt") else { return Ok((vec![], vec![])) };
    stack(scene, s, "/sculpt", json::s(recipe, "name").unwrap_or("recipe"))
}

/// A surface the skin can move to and back while a clip plays.
#[derive(Clone)]
pub struct Shape { pub name: String, pub(crate) source_path: String, pub ops: Vec<Op>, pub moves: Option<Moves>, pub stretch: Option<Stretch>, pub follow: Option<Follow>,
    /// The joint whose bend `motion mend` made this for.
    pub mends: Option<String> }

/// Moves given place by place, as `motion mend` writes them: the skin at each place on the skin
/// at rest goes by so much, and the skin between goes by a mix of those within `reach`.
#[derive(Clone)]
pub struct Moves { pub at: Vec<[V3; 2]>, pub reach: f64, /// Skin that stays, and over what distance it lets go.
    pub firm: Vec<(Mask, f64)> }

/// More than this is a mesh, not an edit.
pub const PLACES: usize = 400;

impl Moves {
    /// How much a place counts for skin at `p` that faces along `n`. The other side of a thin
    /// part, or of a crease, is near by but faces away.
    pub fn share(&self, from: V3, facing: V3, p: V3, n: V3) -> f64 {
        let d = sub(p, from);
        let near = 1.0 - dot(d, d) / (self.reach * self.reach);
        if near <= 0.0 { return 0.0; }
        let same = (0.5 + 0.5 * dot(n, facing)).max(0.0);
        near * near * near * same * same
    }

    /// The move of every vertex, from its place at rest and the way it faces.
    pub fn carry(&self, skin: &[(V3, V3)]) -> Vec<V3> {
        use rayon::prelude::*;
        let facing: Vec<V3> = self.at.par_iter().map(|[at, _]| skin.iter().min_by(|a, b| len(sub(a.0, *at)).total_cmp(&len(sub(b.0, *at)))).map_or([0.0; 3], |v| v.1)).collect();
        skin.par_iter().map(|&(p, n)| {
            let (mut sum, mut all) = ([0.0; 3], 0.0);
            for ([at, by], facing) in self.at.iter().zip(&facing) { let w = self.share(*at, *facing, p, n); if w > 0.0 { sum = add(sum, scale(*by, w)); all += w; } }
            if all <= 0.0 { return [0.0; 3]; }
            // Past the last places there is less and less of any of them.
            let let_go = self.firm.iter().fold(1.0, |s, (m, band)| s * (1.0 - gb_clay::sculpt::weight(m.distance(p), *band)));
            scale(sum, let_go / all.max(0.3))
        }).collect()
    }
}

fn moves(v: &Value, scene: &Scene, root: &str, rid: &str, right: bool) -> Result<Option<Moves>> {
    let Some(m) = v.get("moves") else { return Ok(None) };
    let path = format!("{root}/moves");
    let bad = |path: String, what: String, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, what, received, allowed);
    if !m.is_object() { return Err(bad(path, "moves is an object".into(), Some(m.clone()), serde_json::json!({"type":"object"}))); }
    unknown(m, &keys(&MOVE_FIELDS), &path, rid, "moves")?;
    if m.get("reach").is_none() { return Err(bad(format!("{path}/reach"), "moves needs a reach: how far each place takes the skin round it along".into(), None, serde_json::json!({"type":"number","minimum":1e-6,"maximum":10.0}))); }
    let reach = number(m, "reach", &path, rid, 0.0, 1e-6, 10.0)?;
    let rows = m["at"].as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(format!("{path}/at"), "at is a list of places".into(), m.get("at").cloned(), serde_json::json!({"type":"array","minItems":1,"maxItems":PLACES,"items":vector_schema(6)})))?;
    if rows.len() > PLACES { return Err(bad(format!("{path}/at"), format!("at has {} places, and the most is {PLACES}", rows.len()), m.get("at").cloned(), serde_json::json!({"type":"array","minItems":1,"maxItems":PLACES,"items":vector_schema(6)}))); }
    let side = if right { [-1.0, 1.0, 1.0] } else { [1.0; 3] };
    let at = rows.iter().enumerate().map(|(i, r)| {
        let x: Vec<f64> = r.as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
        if x.len() != 6 || r.as_array().map(Vec::len) != Some(6) { return Err(bad(format!("{path}/at/{i}"), "a place is six numbers: where it is on the skin at rest, and how far that goes along x, y and z".into(), Some(r.clone()), vector_schema(6))); }
        Ok([[x[0], x[1], x[2]], [x[3], x[4], x[5]]].map(|p| [0, 1, 2].map(|k| p[k] * side[k])))
    }).collect::<Result<_>>()?;
    Ok(Some(Moves { at, reach, firm: protect(scene, v, root, rid)? }))
}

/// Turn a shape on by how far `bones` have together turned from rest towards
/// `by`: an axis times an angle in radians.
#[derive(Clone, Debug)]
pub struct Follow { pub bones: Vec<String>, pub by: V3, /// The share of `by` at which it starts.
    pub from: f64 }

fn follow(v: &Value, root: &str, rid: &str) -> Result<Option<Follow>> {
    let Some(f) = v.get("follow") else { return Ok(None) };
    let bad = |suffix: &str, what: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, format!("{root}/follow{suffix}"), what.into(), received, allowed);
    if !f.is_object() { return Err(bad("", "follow is an object", Some(f.clone()), serde_json::json!({"type":"object"}))); }
    unknown(f, &keys(&FOLLOW_FIELDS), &format!("{root}/follow"), rid, "a follow")?;
    if v.get("stretch").is_some() { return Err(err("shape.incompatibleFollowStretch", rid, format!("{root}/follow"), "a stretch moves joints, so it can't follow one".into(), v.get("follow").cloned(), serde_json::json!({"not":{}}))); }
    let bones: Vec<String> = f["bones"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
    if bones.is_empty() || Some(bones.len()) != f["bones"].as_array().map(Vec::len) { return Err(bad("/bones", "bones is a list of bone names", f.get("bones").cloned(), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"string"})}))); }
    let by = vec3(f.get("by").unwrap_or(&Value::Null), &format!("{root}/follow/by"), rid)?;
    if !(1.0..=180.0).contains(&len(by)) { return Err(bad("/by", "by is the turn in degrees, about x, y and z, at which the shape is fully on: 1 to 180 in all", f.get("by").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"vector magnitude in degrees between 1 and 180"}))); }
    let from = match f.get("from") { None => 0.0, Some(x) => x.as_f64().filter(|x| (0.0..=0.95).contains(x)).ok_or_else(|| bad("/from", "from is the share of by at which the shape starts to come on, from 0 to 0.95", Some(x.clone()), serde_json::json!({"type":"number","minimum":0.0,"maximum":0.95})))? };
    Ok(Some(Follow { bones, by: scale(by, 1f64.to_radians()), from }))
}

/// Make the skin on `bones` `by` times as long. `volume` is how much of its
/// volume it keeps by growing thinner or fatter: 1 all of it, 0 none.
#[derive(Clone, Debug)]
pub struct Stretch { pub bones: Vec<String>, pub by: f64, pub volume: f64, pub(crate) source_path:String, pub(crate) source_bones:Vec<String> }

fn stretch(v: &Value, root: &str, rid: &str) -> Result<Option<Stretch>> {
    let Some(v) = v.get("stretch") else { return Ok(None) };
    let bad = |suffix: &str, what: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, format!("{root}/stretch{suffix}"), what.into(), received, allowed);
    if !v.is_object() { return Err(bad("", "stretch is an object", Some(v.clone()), serde_json::json!({"type":"object"}))); }
    unknown(v, &keys(&STRETCH_FIELDS), &format!("{root}/stretch"), rid, "a stretch")?;
    let names: Vec<String> = v["bones"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
    if names.is_empty() || Some(names.len()) != v["bones"].as_array().map(Vec::len) { return Err(bad("/bones", "bones is a list of bone names", v.get("bones").cloned(), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"string"})}))); }
    let by = v["by"].as_f64().filter(|b| (0.3..=3.0).contains(b) && *b != 1.0).ok_or_else(|| bad("/by", "by is how many times as long the skin gets, from 0.3 to 3", v.get("by").cloned(), serde_json::json!({"type":"number","minimum":0.3,"maximum":3.0,"not":{"const":1.0}})))?;
    let volume = match v.get("volume") { None => 1.0, Some(x) => x.as_f64().filter(|x| (0.0..=2.0).contains(x)).ok_or_else(|| bad("/volume", "volume is how much to thin or thicken it, from 0 to 2", Some(x.clone()), serde_json::json!({"type":"number","minimum":0.0,"maximum":2.0})))? };
    Ok(Some(Stretch { source_path:format!("{root}/stretch"), source_bones:names.clone(), bones: names, by, volume }))
}

/// `shapes.NAME {pair, ops, stretch, protect}`: the sculpt ops that move a surface
/// point, applied to the finished skin instead of the clay.
pub fn shapes(recipe: &Value, scene: &Scene) -> Result<Vec<Shape>> {
    let Some(all) = recipe.get("shapes") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let all = all.as_object().ok_or_else(|| err("recipe.invalidField", rid, "/shapes".into(), "shapes is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))?;
    let mut out: Vec<Shape> = vec![];
    for (name, v) in all {
        let root = format!("/shapes/{}", pointer(name));
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(err("recipe.invalidField", rid, root, "a shape's name is letters, digits and _".into(), Some(serde_json::json!(name)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"})));
        }
        if !v.is_object() { return Err(err("recipe.invalidField", rid, root, "a shape is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &keys(&SHAPE_FIELDS), &root, rid, "a shape")?;
        // What `motion mend` was asked when it wrote this. It says which shapes are its own.
        if v.get("mend").is_some_and(|m| !m.is_object()) { return Err(err("recipe.invalidField", rid, format!("{root}/mend"), "mend says what motion mend was asked, as an object".into(), v.get("mend").cloned(), serde_json::json!({"type":"object"}))); }
        let pair = v["pair"] == true;
        let long = stretch(v, &root, rid)?;
        let turned = follow(v, &root, rid)?;
        let none = if long.is_some() || v.get("moves").is_some() { Value::Array(vec![]) } else { Value::Null };
        let mut s = serde_json::json!({"ops": v.get("ops").cloned().unwrap_or(none)});
        if let Some(p) = v.get("protect") { s["protect"] = p.clone(); }
        for (i, op) in s["ops"].as_array_mut().into_iter().flatten().enumerate() {
            let kind = json::s(op, "op").unwrap_or("");
            if ["smooth", "noise", "envelope"].contains(&kind) {
                return Err(err("shape.unsupportedOp", name, format!("{root}/ops/{i}/op"), format!("{kind} changes the clay, and a shape moves the finished skin"), Some(serde_json::json!(kind)), serde_json::json!({"enum":["inflate","deflate","grab","flatten","bend","twist","taper","crease","ridge","pinch","folds"]})));
            }
            if !op.is_object() { continue; }
            if op.get("id").is_none() { op["id"] = Value::from(format!("op{i}")); }
            if pair { op["mirror"] = Value::from("pair"); }
        }
        let (ops, _) = stack(scene, &s, &root, rid)?;
        if ops.is_empty() && long.is_none() && v.get("moves").is_none() { return Err(err("recipe.invalidField", rid, format!("{root}/ops"), "a shape needs ops or a stretch, or moves".into(), v.get("ops").cloned(), serde_json::json!({"description":"nonempty ops, stretch or moves"}))); }
        for side in if pair { vec!["_L", "_R"] } else { vec![""] } {
            out.push(Shape { name: format!("{name}{side}"), source_path:root.clone(), ops: ops.iter().filter(|o| !pair || o.name.ends_with(side)).map(|o| o.op.clone()).collect(),
                moves: moves(v, scene, &root, rid, side == "_R")?,
                stretch: long.clone().map(|s| Stretch { bones: s.bones.iter().map(|b| format!("{b}{side}")).collect(), ..s }),
                follow: match &turned {
                    None => None,
                    Some(f) => Some(Follow { from: f.from, by: if side == "_R" { [f.by[0], -f.by[1], -f.by[2]] } else { f.by },
                        // A bone on the middle line has no side of its own.
                        bones: f.bones.iter().enumerate().map(|(i,b)| [format!("{b}{side}"), b.clone()].into_iter().find(|b| scene.ctx.bones.iter().any(|x| x.name == *b))
                            .ok_or_else(|| err("recipe.invalidField", rid, format!("{root}/follow/bones/{i}"), format!("no bone {b}"), Some(serde_json::json!(b)), serde_json::json!({"enum":scene.ctx.bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))).collect::<Result<_>>()? }),
                },
                mends: json::s(&v["mend"], "bone").map(|b| match (side, b.strip_suffix("_L").or(b.strip_suffix("_R"))) { ("", _) | (_, None) => b.to_string(), (side, Some(own)) => format!("{own}{side}") }) });
        }
    }
    for (i, a) in out.iter().enumerate() {
        if out[..i].iter().any(|b| b.name == a.name) { return Err(err("recipe.invalidField", rid, "/shapes".into(), format!("two shapes are named {}", a.name), Some(serde_json::json!(a.name)), serde_json::json!({"description":"unique expanded shape names"}))); }
    }
    Ok(out)
}

fn stack(scene: &Scene, s: &Value, root: &str, rid: &str) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    if !s.is_object() { return Err(err("recipe.invalidField", rid, root.into(), "sculpt is an object".into(), Some(s.clone()), serde_json::json!({"type":"object"}))); }
    unknown(s, &KEYS, root, rid, "sculpt")?;
    let zones = protect(scene, s, root, rid)?;
    let ops = match s.get("ops") { None => return Ok((vec![], vec![])), Some(o) => o.as_array().ok_or_else(|| err("recipe.invalidField", rid, format!("{root}/ops"),
        "ops is an array".into(), Some(o.clone()), serde_json::json!({"type":"array","minItems":0,"items":serde_json::json!({"type":"object"})})))? };
    let mut out = vec![];
    let mut entries = vec![];
    let mut ids = std::collections::HashSet::new();
    for (i, v) in ops.iter().enumerate() {
        let path = format!("{root}/ops/{i}");
        unknown(v, &OP_KEYS, &path, rid, "a sculpt op")?;
        let id = json::s(v, "id").filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .ok_or_else(|| err("recipe.invalidField", rid, format!("{path}/id"), "every op has an id of letters, digits and _".into(), v.get("id").cloned(), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"})))?;
        if !ids.insert(id.to_string()) { return Err(err("sculpt.duplicateId", id, format!("{path}/id"), format!("two ops are named {id}"), Some(serde_json::json!(id)), serde_json::json!({"description":"unique op id"}))); }
        let name = json::s(v, "op").unwrap_or("");
        if !OPS.contains(&name) {
            return Err(err("sculpt.unknownOp", id, format!("{path}/op"), format!("no sculpt op {name:?}"), v.get("op").cloned(), serde_json::json!({"enum":OPS})));
        }
        match json::s(v, "stage").unwrap_or("field") {
            "field" => {}
            "mesh" => return Err(err("sculpt.unsupportedStage", id, format!("{path}/stage"), "mesh-stage sculpt detail is not available".into(),
                v.get("stage").cloned(), serde_json::json!({"const":"field"}))),
            other => return Err(err("recipe.invalidField", id, format!("{path}/stage"), format!("stage is field or mesh, got {other:?}"), v.get("stage").cloned(), serde_json::json!({"const":"field"}))),
        }
        let enabled = match v.get("enabled") { None => true, Some(Value::Bool(b)) => *b, Some(x) => return Err(err("recipe.invalidField", id, format!("{path}/enabled"), format!("enabled is true or false, got {x}"), Some(x.clone()), serde_json::json!({"type":"boolean"}))) };
        let pair = match json::s(v, "mirror").unwrap_or("none") { "none" => false, "pair" => true,
            other => return Err(err("recipe.invalidField", id, format!("{path}/mirror"), format!("mirror is none or pair, got {other:?}"), v.get("mirror").cloned(), serde_json::json!({"enum":["none","pair"]}))) };
        // A crease is a line, and its width is its falloff.
        let line = ["crease", "ridge", "pinch"].contains(&name);
        let radius = number(v, "radius", &path, id, if line { 1e-6 } else { 2.0 * scene.voxel }, 1e-6, 10.0)?;
        let falloff = number(v, "falloff", &path, id, if line { 4.0 } else { 2.0 } * scene.voxel, if line { 1e-6 } else { 0.0 }, 10.0)?;
        if v.get("pinch").is_some() && !["crease", "ridge"].contains(&name) {
            return Err(err("recipe.invalidField", id, format!("{path}/pinch"), format!("pinch is for crease and ridge, not {name}"), v.get("pinch").cloned(), serde_json::json!({"not":{}})));
        }
        if v.get("uneven").is_some() && name != "folds" {
            return Err(err("recipe.invalidField", id, format!("{path}/uneven"), format!("uneven is for folds, not {name}"), v.get("uneven").cloned(), serde_json::json!({"not":{}})));
        }
        let seed = match v.get("seed") { None => 0, Some(x) => x.as_u64().ok_or_else(|| err("recipe.invalidField", id, format!("{path}/seed"), "seed is a whole number".into(), Some(x.clone()), serde_json::json!({"type":"integer","minimum":0})))? };
        let names: Vec<&str> = match v.get("group") {
            None if name == "envelope" => return Err(err("sculpt.invalidGroup", id, format!("{path}/group"), "an envelope needs a group of regions".into(), None, serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"string"})}))),
            None => vec![],
            Some(_) if name != "envelope" => return Err(err("recipe.invalidField", id, format!("{path}/group"), format!("group is for envelope, not {name}"), v.get("group").cloned(), serde_json::json!({"not":{}}))),
            Some(g) => g.as_array().filter(|a| !a.is_empty() && a.iter().all(Value::is_string)).map(|a| a.iter().filter_map(Value::as_str).collect())
                .ok_or_else(|| err("sculpt.invalidGroup", id, format!("{path}/group"), "group is a list of region names".into(), Some(g.clone()), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"string"})})))?,
        };
        let v_mask = v.get("mask");
        if v_mask.is_none() && name != "envelope" {
            return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "an op needs a mask".into(), None, serde_json::json!({"type":"object"})));
        }
        for suffix in if pair { vec!["_L", "_R"] } else { vec![""] } {
            let (f, a) = paired_frame(scene, v.get("frame"), &format!("{path}/frame"), id, suffix)?;
            // An envelope's group: each name's region on this side, or both
            // sides' for a one-sided op; its mask is the group's clay.
            let mut group = vec![];
            for (k, g) in names.iter().enumerate() {
                let found: Vec<u32> = if suffix.is_empty() {
                    scene.regions.iter().enumerate().filter(|(_, r)| *r == g || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(g)).map(|(i, _)| i as u32).collect()
                } else { vec![region(scene, g, suffix, &format!("{path}/group/{k}"), id)?] };
                if found.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group/{k}"), format!("no region {g}"), Some(serde_json::json!(g)), serde_json::json!({"enum":scene.regions}))); }
                group.extend(found);
            }
            let clay = (!group.is_empty()).then(|| split(scene, &|k, _| group.contains(&scene.prim_region[k]), falloff)).flatten();
            if !group.is_empty() && clay.is_none() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group"), "the group has no clay".into(), v.get("group").cloned(), serde_json::json!({"description":"regions have clay"}))); }
            let mut m = match (v_mask, clay) {
                (Some(vm), None) => mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?,
                (Some(vm), Some(c)) => Mask::Intersect(vec![mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?, c]),
                (None, Some(c)) => c,
                (None, None) => unreachable!("checked above"),
            };
            let target = match v.get("target").and_then(Value::as_str) {
                None => None,
                Some(t) => {
                    let r = region(scene, t, suffix, &format!("{path}/target"), id)?;
                    let own = split(scene, &|k, _| scene.prim_region[k] == r, falloff).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/target"), format!("region {t} has no clay"), Some(serde_json::json!(t)), serde_json::json!({"description":"region has clay"})))?;
                    m = Mask::Intersect(vec![m, own]);
                    Some(r)
                }
            };
            let strength = |default: f64, lo: f64, hi: f64| number(v, "strength", &path, id, default, lo, hi);
            let length = number(v, "length", &path, id, radius, 1e-6, 10.0)?;
            let kind = match name {
                "inflate" => Kind::Inflate(strength(scene.voxel, 0.0, 1.0)?),
                "deflate" => Kind::Inflate(-strength(scene.voxel, 0.0, 1.0)?),
                "smooth" => Kind::Smooth { strength: strength(0.5, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 1.0, 50.0)? as usize },
                "grab" => {
                    let d = vec3(v.get("vector").ok_or_else(|| err("recipe.invalidField", id, format!("{path}/vector"), "grab needs a vector in the op's frame".into(), None, vector_schema(3)))?, &format!("{path}/vector"), id)?;
                    Kind::Grab(scale(f.dir(d), strength(1.0, 0.0, 10.0)?))
                }
                "flatten" => {
                    let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
                    if len(n) < 1e-9 { return Err(err("recipe.invalidField", id, format!("{path}/normal"), "the normal is zero".into(), v.get("normal").cloned(), serde_json::json!({"description":"nonzero direction vector"}))); }
                    Kind::Flatten { strength: strength(1.0, 0.0, 1.0)?, normal: norm(f.dir(n)) }
                }
                "bend" => Kind::Bend { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "twist" => Kind::Twist { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "taper" => Kind::Taper { scale: strength(0.8, 0.05, 20.0)?, length },
                "envelope" => Kind::Envelope { offset: strength(2.0 * scene.voxel, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 0.0, 50.0)? as usize },
                "crease" | "ridge" => Kind::Crease { raise: strength(2.0 * scene.voxel, 0.0, 1.0)? * if name == "crease" { -1.0 } else { 1.0 }, pinch: number(v, "pinch", &path, id, 0.5, 0.0, 0.9)? },
                "folds" => {
                    let size = number(v, "size", &path, id, 8.0 * scene.voxel, 1e-6, 10.0)?;
                    let height = strength(0.25 * size, 0.0, 10.0)?;
                    if height > 0.5 * size { return Err(err("recipe.invalidField", id, format!("{path}/strength"), format!("a fold is at most half as high as it is wide: strength {height}, size {size}"), Some(serde_json::json!(height)), serde_json::json!({"type":"number","minimum":0.0,"maximum":0.5*size}))); }
                    if m.along([0.0; 3]).is_none() { return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "folds lie side by side along a line".into(), v.get("mask").cloned(), serde_json::json!({"description":"path, curve, or capsule mask, or a bounded intersection with one"}))); }
                    if !m.along([0.0; 3]).is_some_and(|(_, whole)| whole.is_finite() && whole > 1e-6) { return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "the line the folds lie along has no length".into(), v.get("mask").cloned(), serde_json::json!({"description":"line length greater than 1e-6"}))); }
                    Kind::Folds { height, size, uneven: number(v, "uneven", &path, id, 0.3, 0.0, 1.0)?, seed }
                }
                "pinch" => Kind::Crease { raise: 0.0, pinch: strength(0.5, 0.0, 0.9)? },
                _ => Kind::Noise { amount: strength(scene.voxel * 0.5, 0.0, 1.0)?, size: number(v, "size", &path, id, 2.0 * scene.voxel, 1e-6, 10.0)?, seed },
            };
            if let Kind::Crease { raise, .. } = kind { if raise.abs() >= falloff {
                return Err(err("recipe.invalidField", id, format!("{path}/strength"), format!("a {name} is wider than it is deep: strength {} is not less than falloff {falloff}", raise.abs()), Some(serde_json::json!(raise.abs())), serde_json::json!({"type":"number","exclusiveMaximum":falloff})));
            } }
            if line && m.core([0.0; 3]).is_none() {
                return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), format!("{name} draws the skin toward a point or a line"), v.get("mask").cloned(), serde_json::json!({"description":"path, curve, capsule, sphere or union of those"})));
            }
            let mut axes = f.axes;
            if f.flip { axes[0] = scale(axes[0], -1.0); }
            let op = Op { id: format!("{id}{suffix}"), kind, mask: m, falloff, protect: zones.clone(), origin: f.origin, axes };
            let axes = op.axes;
            let b = op.bounds().ok_or_else(|| err("sculpt.unboundedMask", id, format!("{path}/mask"), "the mask is unbounded (a plane or inversion on its own)".into(),
                v.get("mask").cloned(), serde_json::json!({"description":"bounded mask"})))?;
            entries.push(Entry { name: op.id.clone(), op: name.into(), path: path.clone(), frame: a.map(|a| a.point), axes, enabled, bounds: [b.min, b.max] });
            if enabled { out.push(SculptOp { name: op.id.clone(), id: id.into(), index: i, target, group, op }); }
        }
    }
    Ok((out, entries))
}


#[cfg(test)]
mod field_fact_tests {
    use super::*;
    use gb_parts::BoneSpec;
    use serde_json::json;
    use std::{collections::BTreeSet, sync::Arc};

    #[test]
    fn sculpt_facts_match_parser_tables_and_morph_kind_exclusions() {
        assert_eq!(KEYS, keys(&STACK_FIELDS));
        assert_eq!(OP_KEYS, keys(&OP_FIELDS));
        assert_eq!(OPS, keys(&OP_VARIANTS));
        assert_eq!(MASK_KINDS, keys(&MASK_KIND_FIELDS));
        assert_eq!(PROTECT_KEYS, keys(&PROTECT_FIELDS));
        let shape_kinds: BTreeSet<_> = SHAPE_OP_VARIANTS.iter().map(|f| f.key).collect();
        assert_eq!(shape_kinds, OPS.into_iter().filter(|k| !["smooth","noise","envelope"].contains(k)).collect::<BTreeSet<_>>());
        let mut seen = BTreeSet::new();
        for g in field_groups() {
            for f in g.fields {
                assert!(seen.insert(format!("{}.{}",g.parent,f.key)));
                if let Some(example)=f.example { serde_json::from_str::<Value>(example).unwrap(); }
            }
        }
    }

    #[test]
    fn shared_mask_and_structural_field_examples_reach_real_readers() {
        // These are parser/resolver controls, not generated-mesh tests.
        let bones=vec![BoneSpec::new("root",None,[0.;3]),BoneSpec::new("pelvis",Some("root"),[0.;3])];
        let sk=crate::skeleton::Skeleton::default();
        let trunk=crate::layout::Trunk { bones:vec![],weights:Arc::new(|_|vec![]),arcs:vec![],names:vec![] };
        let surface=|_: &str,_: &str| None;
        let ctx=Ctx{bones:&bones,skeleton:&sk,spine:None,trunk:&trunk,sockets:&[],surface:&surface};
        let regions=vec!["body".to_string(),"limb".to_string()];
        let anatomy=crate::graph::ResolvedAnatomy::new(&bones);
        let scene=Scene{ctx:&ctx,anatomy:&anatomy,primitives:&[],prim_region:&[],regions:&regions,membranes:&[],voxel:0.01};
        let sphere=json!({"sphere":[0,0,0],"radius":0.1});
        let nested=json!({"intersect":[sphere.clone(),{"invert":{"sphere":[0.3,0,0],"radius":0.1}}]});
        let r=json!({"sculpt":{"protect":[{"mask":nested.clone(),"band":0.01}],
            "ops":[{"id":"a","op":"inflate","mask":sphere.clone(),"strength":0.01}]}});
        assert_eq!(resolve(&r,&scene).unwrap().0.len(),1);
        let mut bad=r.clone();bad["sculpt"]["ops"][0]["mask"]["on"]=json!("body");
        assert!(resolve(&bad,&scene).is_err());
        let shape=json!({"shapes":{"morph":{"ops":[{"op":"inflate","mask":sphere.clone()}]}}});
        assert_eq!(shapes(&shape,&scene).unwrap().len(),1);
        let mut bad=shape.clone();bad["shapes"]["morph"]["ops"][0]["op"]=json!("smooth");
        assert!(shapes(&bad,&scene).is_err());
        let cage=json!({"cages":{"c":{"box":[[-0.1,-0.1,0],[0.1,0.1,0.3]],"points":[{"z":-1,"by":[0,0,0.01]}],"mask":nested.clone()}}});
        assert_eq!(crate::cage::resolve(&cage,&scene).unwrap().len(),1);
        let pads=json!({"pads":{"p":{"depth":0.02,"mask":sphere.clone(),"count":2}}});
        assert_eq!(crate::pads::resolve(&pads,&scene).unwrap().len(),1);
        let loose=json!({"loose":{"l":{"host":"pelvis","mask":sphere.clone()}}});
        assert_eq!(crate::loose::areas(&loose,&scene,&bones).unwrap().0.len(),1);
        let soft=json!({"soft":{"s":{"by":["limb"],"depth":0.02,"mask":sphere,
            "physical":{"preset":"soft","pressurePa":1000,"thickness":0.05},
            "materials":{"patch":{"mask":nested,"physical":{"preset":"rigid","pressurePa":1000,"thickness":0.05}}}}}});
        assert_eq!(crate::soft::resolve(&soft,&scene).unwrap().len(),1);
        let mut bad=soft;bad["soft"]["s"]["materials"]["patch"]["physical"]["viscosityPaS"]=json!(1);
        assert!(crate::soft::resolve(&bad,&scene).is_err());
    }
}
