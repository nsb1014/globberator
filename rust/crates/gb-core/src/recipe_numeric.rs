//! The authored numeric shape schema. Keep keys and types together where
//! there was already an inventory; geometry, range and domain rules still
//! belong to the existing generator/constraint readers.
use crate::{diagnostic::{pointer, Diagnostic}, json, numeric::{self, Field, Kind::*}};
use serde_json::Value;
const fn k(name: &'static str) -> Field { Field::new(name, Other) }
const fn n(name: &'static str) -> Field { Field::new(name, Number) }
const fn v(name: &'static str) -> Field { Field::new(name, Tuple(3)) }
const fn a(name: &'static str) -> Field { Field::new(name, List) }
const fn r(name: &'static str, members: usize) -> Field { Field::new(name, Rows(members)) }

// A numeric field and its lookup fact are one row; the existing numeric and
// unknown-key validators take the original kind and key in the original order.
use crate::field_fact::{FieldAlias, FieldFact, FieldGroup};
#[derive(Clone, Copy)]
struct AuthoredField { numeric: Field, fact: FieldFact }
const fn f(key: &'static str, kind: numeric::Kind, fact: &'static str) -> AuthoredField {
    AuthoredField { numeric: Field::new(key, kind), fact: FieldFact::new(key, fact) }
}
const fn fe(key: &'static str, kind: numeric::Kind, fact: &'static str, example: &'static str) -> AuthoredField {
    AuthoredField { numeric: Field::new(key, kind), fact: FieldFact::with_example(key, fact, example) }
}
const fn numbers<const N: usize>(rows: &[AuthoredField; N]) -> [Field; N] {
    let mut out = [Field::new("", Other); N];
    let mut i = 0;
    while i < N { out[i] = rows[i].numeric; i += 1; }
    out
}
const fn facts<const N: usize>(rows: &[AuthoredField; N]) -> [FieldFact; N] {
    let mut out = [FieldFact::new("", ""); N];
    let mut i = 0;
    while i < N { out[i] = rows[i].fact; i += 1; }
    out
}

const LIMB_ROWS: [AuthoredField; 32] = [
    f("uid", Other, "Required unique text ID across limbs and parts."),
    f("generator", Other, "chain; omitted uses chain. One bone per segment plus terminal; default names UID_0, UID_1, ..., UID_end, with mirrored _L/_R suffix."),
    f("role", Other, "Anatomical role label used by rig and motion classification; does not generate animation."),
    f("mount", Other, "Axial spine bind or a resolved socket mount. For a part, exclusive with on and onLimb."),
    f("mirror", Other, "Boolean; default true for limbs. Paired instance names end in _L and _R."),
    fe("segments", Rows(3), "One or more nonzero [x,y,z] joint-to-joint offsets, recipe units in mount frame; X outward.", r#"[[0.12,-0.08,0],[0.03,-0.12,0]]"#),
    fe("radii", List, "Nonnegative radii in recipe units, exactly segment count + 1 (including terminal).", r#"[0.06,0.04,0.025]"#),
    f("sections", Other, "Ordered asymmetric section rows along the joint chain, instead of round tubes; incompatible with authored shapes."),
    f("sectionsFront", AutomaticTuple(3), "Vector in limb frame defining section-front; omitted/null uses +Z front,+X out for a straight down limb, carried by shortest turns along its segments. Must not be parallel to first segment; required if it points straight up."),
    f("skinSpread", Other, "One number or per-segment list, 0..1.5 (default 0); weight-sharing spread relative to segment length (0 uses the narrow clay.weightFalloff band)."),
    f("joints", Other, "Optional one nonempty bone suffix per segment; defaults to indices 0,1,..."),
    f("terminal", Other, "Suffix of terminal bone; default end."),
    f("tip", Other, "Optional tip definition; null/omitted leaves the terminal alone. Tip presets are sized from the terminal radius; parts and prims tip fields are described under limbs.tip.params."),
    f("scale", Number, "Uniform limb geometry factor; default 1."),
    f("rootOffset", Tuple(3), "Whole-limb [x,y,z] displacement in mount frame, recipe units; X outward."),
    f("rootBlend", Number, "Root-to-host blend radius, recipe units; default 0.05."),
    f("rootReach", Number, "Root blend distance as fraction of first segment; default 1/3. Beyond it root joining uses the distal fillet radius (clay.joinFloor)."),
    f("girdle", List, "Offset [x,y,z] from mount for an additional host-attached bone carrying limb root and its influenced skin."),
    f("girdleFollow", Number, "Fraction of limb fore-and-aft swing shared by girdle; default 0.3."),
    f("girdleWidth", Number, "Girdle clay width as root radius multiplier; default 0.8."),
    f("shapes", Other, "Authored prims shape list in limb frame replaces round cones; incompatible with sections. Unindexed shapes are weighted along the chain; bone N binds rigidly to the indexed limb bone, including terminal."),
    f("shapeBlend", Number, "Default blend radius of authored limb shapes; default 0.02 recipe units."),
    f("tone", Number, "Albedo tone on authored limb shapes, 0..1."),
    f("blend", Number, "Blend radius between limb segments; default 0 recipe units."),
    f("dynamics", Other, "Explicit opt-in spring tuning of an axial chain; no implicit animation."),
    f("motion", Other, "Optional string motion role override (tail, fin or wing); not a clip or automatic gait."),
    f("bendLimits", Other, "Legacy indexed inner geometric [min,max] limits in degrees, at most segments−1; conflicts with explicit local min/max or free/fixed/swing."),
    f("stance", Other, "Retained stance label plantigrade, digitigrade, unguligrade or point. Does not generate foot roll or stance timing."),
    f("surface", Other, "joined (default) shares the host shell with root blend; continuous blends with the host throughout. Skin across the root stretches, and nearby clay can fuse at rest. independent has its own shell and weights per instance: no skin stretches across the root, and gaps or overlaps can appear in motion. separate also requires its own bone and exports its own mesh. Children inherit the host shell unless independent or separate."),
    f("connect", Other, "One declared connection or nonempty array; see mode/to/gap."),
    f("articulation", Other, "Generated joint motion declarations for limb chain; see resolved joint intent."),
    f("pivot", Other, "mount retains the authored root joint; omitted enables automatic centering across the bone (report.pivots)."),
];
const PART_ROWS: [AuthoredField; 20] = [
    LIMB_ROWS[0],
    f("part", Other, "Generator: profile_head, drop_ear, blob, prims, membrane or volume. See the corresponding describe --part card."),
    LIMB_ROWS[3],
    f("on", Other, "Host part UID; inherits host placement and mirror defaults. Offset direction defines the seat normal if there is no explicit normal."),
    f("onLimb", Other, "Host limb UID."),
    f("at", Number, "Fraction along the host limb joint chain, 0..1 (clamped), default 0.5. Each segment gets an equal interval, regardless of its physical length."),
    f("theta", Number, "Angle around host limb in degrees; default 0."),
    f("offset", Tuple(3), "Part placement offset [x,y,z] in recipe units; distinct from generator params.offset."),
    f("bone", Other, "Override mount parent bone by exact name where supported."),
    f("inset", Number, "Seat depth in recipe units; default 0."),
    f("mirror", Other, "Boolean. Spine/core-mounted parts pair when true; part-on-part mirrors by default; limb children follow the existing host sides unless mirror:false."),
    f("normal", Tuple(3), "Optional seat projection direction; defaults to offset direction or +Z where applicable."),
    f("orient", Other, "Seat frame: surface (default, Z along body), face (Z kept up), forward (Z out of surface), native (mount axes), flush (surface aligned to actual clay slope). The seated Y axis grows outward; also accepts authored joint socket mounts."),
    f("params", Other, "Generator-specific object. Select the actual part ID in the lookup path."),
    LIMB_ROWS[28],
    LIMB_ROWS[29],
    f("row", Other, "Repeated numbered pieces from a prims part without params.joints."),
    f("layer", Other, "Layer declarations for linked pieces; see layer fields."),
    LIMB_ROWS[31],
    LIMB_ROWS[16],
];
const MOUNT_ROWS: [AuthoredField; 5] = [
    fe("bind", Bind, "Axial [stationA,stationB,t] interpolates along spine arc length; @front/@rear aliases. Optional fraction defaults to 0.", r#"["hips","chest",0.5]"#),
    f("theta", Number, "Degrees around the local axial section: 0 lateral, 90 section-up, -90 section-down; default 0."),
    f("depth", Number, "Fraction of local section radius; 0 center (default), 1 outermost intersection along the theta ray, including custom contours."),
    f("frame", Other, "Default transported local trunk frame: X outward, Y local up, Z along trunk; on a straight upright trunk Y points back and Z up. world retains world-axis segment/offset directions (shape axes with orient native). Theta/depth still locate the root on the local section; right instance reflects X."),
    fe("socket", Other, "Name of a resolved core or authored joint socket, instead of axial bind where supported.", r#""arm_0""#),
];
const TIP_ROWS: [AuthoredField; 5] = [
    f("part", Other, "prims, paw_digitigrade, cap, hoof, foot, pad, claw or bird_foot."),
    f("params", Other, "Selected tip geometry params; preset tips take prims overrides and size."),
    f("forward", AutomaticTuple(3), "Optional/null auto [x,y,z] forward vector; tip Z follows it exactly, default +Z. Must not be collinear with up. Tip shape, hinge, contact and params.offset coordinates turn together."),
    f("up", AutomaticTuple(3), "Optional/null auto [x,y,z] up vector, default +Y. Tip Y follows it as closely as possible, perpendicular to forward. Must not be collinear with forward. Params pitch/yaw/roll apply inside this frame."),
    f("contactMode", Other, "Omitted measures terminal skin. anatomical preserves declared heel/sole/toe; tipMesh gives its own bone, requires >=3 vertices dominated (>0.5 weight) by tip-subtree bones and measures the lowest 15% of their height range. Explicit modes require a leg with prims or shaped preset tip."),
];
const BLOB_ROWS: [AuthoredField; 9] = [
    f("offset", Tuple(3), "Local [x,y,z] offset in recipe units; default zero."),
    f("radii", Tuple(3), "Ellipsoid radii [rx,ry,rz] in recipe units; default [0.1,0.1,0.1]."),
    f("pitch", Number, "Pitch in degrees, default 0; positive tips +Z toward +Y. Applied after roll before yaw."),
    f("yaw", Number, "Yaw in degrees, default 0; positive turns +Z toward +X. Applied last."),
    f("roll", Number, "Roll in degrees, default 0; positive tips +Y toward -X. Applied first."),
    f("bone", Other, "Boolean; true gives blob its own UID bone at center. Otherwise bound to host bone."),
    f("tag", Other, "Clay label."),
    f("blend", Number, "Smooth-union radius, default 0.04 recipe units."),
    f("tone", Number, "Albedo tone 0..1."),
];
const PRIMS_ROWS: [AuthoredField; 19] = [
    BLOB_ROWS[0], BLOB_ROWS[2], BLOB_ROWS[3], BLOB_ROWS[4],
    f("blend", Number, "Smooth-union radius, default 0.03 recipe units."),
    f("tone", Number, "Albedo tone 0..1; default clay tone 0.55."),
    f("tag", Other, "Shape label; default UID."),
    f("chain", Rows(3), "At least two joint positions [x,y,z], recipe units relative to part origin; bones UID, UID_1, ..., UID_end parented to host bone at root, with side suffix where mirrored."),
    f("shapes", Other, "Nonempty primitive shape list; each type has its own fields. On a chain shapes without an explicit rigid binding are weighted smoothly along it."),
    f("dynamics", Other, "Spring tuning on explicitly enabled part chains; no automatic movement."),
    fe("contacts", Other, "Map of local contact names to [x,y,z] recipe-unit points. Anatomical leg tip needs heel, sole and toe. For declared floor support, the contact point represents the lowest contacting skin in its grounded pose; a marker above the skin gives a higher measured plant target.", r#"{"heel":[0,-0.02,-0.02],"sole":[0,-0.02,0],"toe":[0,-0.02,0.03]}"#),
    f("size", Number, "Size multiplier for shaped preset tips; default 1. A prims shape uses its authored coordinates."),
    f("cap", Other, "Anatomical capability label; a chainless part with cap has its own bone."),
    f("hinges", Other, "Map of moving pieces named with letters/digits only; each has its own bone UID_NAME for a part or UID_tip_NAME for a limb tip, with _L/_R side suffix if mirrored. Each has pivot, axis, angle, role. A shape with hinge:name binds to that piece."),
    f("joint", Other, "Boolean; true gives a chainless part a bone at its origin. Not combined with chain."),
    f("slide", Other, "Explicit linear slide with axis and range; gives a chainless part its own moving bone."),
    f("_bones", Other, "Reserved internal binding metadata, not an authored field."),
    f("_own", Other, "Reserved internal binding metadata, not an authored field."),
    f("_frame", Other, "Reserved internal binding metadata, not an authored field."),
];
const SHAPE_ROWS: [AuthoredField; 30] = [
    f("type", Other, "Primitive: ellipsoid, cone, loft, sweep, mesh or plate; each has specific fields."),
    f("center", Tuple(3), "Primitive center/offset [x,y,z], recipe units, in the part frame."),
    f("radii", Tuple(3), "Ellipsoid half-extents [rx,ry,rz], recipe units."),
    BLOB_ROWS[2], BLOB_ROWS[3], BLOB_ROWS[4],
    f("a", Tuple(3), "Rounded cone start [x,y,z], recipe units."),
    f("b", Tuple(3), "Rounded cone end [x,y,z], recipe units."),
    f("r", Other, "Radius form depends on cone or sweep."),
    f("rings", Rows(5), "At least two [x,y,z,halfWidth,halfThickness] rings in recipe units; ring tangent must not be parallel to across."),
    f("across", Tuple(3), "Loft width direction, default [1,0,0]; projected normal to each ring tangent."),
    f("blend", Number, "Optional union radius in recipe units; defaults to part blend (0 for intersect:true). Within a part each incoming shape rounds the accumulated preceding clay; the first positive shape has no predecessor. For two parallel equal-radius solids, a gap <=blend/2 can close. Plate rejects blend."),
    f("tone", Number, "Optional albedo tone 0..1 per shape."),
    f("subtract", Other, "Boolean; true subtracts from clay in the same shell, not just preceding shapes in this part. Plate rejects it."),
    f("intersect", Other, "Boolean; true keeps overlap with all preceding clay in this part; no preceding positive solid, a preceding plate/kept mesh, or an empty intersection is an error. Later shapes are not clipped by it. Incompatible with plate and subtract/keep/bone/hinge/tone."),
    f("bone", Number, "Index of chain bone for rigid shape binding; exclusive with hinge."),
    f("hinge", Other, "Name of a declared moving piece; exclusive with bone."),
    f("mesh", Other, "Imported vertex/triangle payload; see mesh data fields and help import."),
    f("size", Number, "Positive mesh geometry scale, default 1."),
    f("keep", Other, "Boolean; true keeps imported surface (permits open mesh); omitted uses closed mesh as clay."),
    f("length", Number, "Positive plate length along local Y, recipe units."),
    f("width", Number, "Positive plate width along local X, recipe units."),
    f("thickness", Number, "Positive plate thickness along local Z, recipe units; default 0.06 times width."),
    f("outline", Rows(2), "At least two plate [along,width share] rows; along strictly rises 0..1, share 0..1, only endpoints may have zero share."),
    f("bend", Number, "Plate lengthwise curl toward +Z, degrees -360..360; default 0."),
    f("cup", Number, "Plate widthwise curl toward +Z, degrees -180..180; default 0."),
    f("segments", List, "Plate [along,across] whole numbers 1..64, across at least 2; default [8,4]."),
    f("path", Rows(3), "Sweep path of 2..341 distinct consecutive [x,y,z] points; exclusive with coil."),
    f("coil", Other, "Sweep coil object, exclusive with path. Starts at center heading +Z, curls up toward +Y."),
    f("ridges", Other, "Optional ridge count and height as share of radius."),
];
const CONE_R: AuthoredField = fe("r", Tuple(2), "Two rounded-cone end radii [start,end] in recipe units.", r#"[0.05,0.02]"#);
const SWEEP_R: AuthoredField = fe("r", NumberOrList, "Radius, pair [start,end], or radius per path point; nonnegative, not all zero. Coil takes one or two only.", r#"[0.04,0.01]"#);

const LIMBS: [Field; 32] = numbers(&LIMB_ROWS);
const PARTS: [Field; 20] = numbers(&PART_ROWS);
const MOUNTS: [Field; 5] = numbers(&MOUNT_ROWS);
const TIPS: [Field; 5] = numbers(&TIP_ROWS);
const BLOB: [Field; 9] = numbers(&BLOB_ROWS);
const PRIMS: [Field; 19] = numbers(&PRIMS_ROWS);
const SHAPES: [Field; 30] = numbers(&SHAPE_ROWS);
pub const LIMB_KEYS: [&str; 32] = numeric::names(&LIMBS);
pub const PART_KEYS: [&str; 20] = numeric::names(&PARTS);
pub const MOUNT_KEYS: [&str; 5] = numeric::names(&MOUNTS);
pub const TIP_KEYS: [&str; 5] = numeric::names(&TIPS);
pub const BLOB_PARAM_KEYS: [&str; 9] = numeric::names(&BLOB);
pub const PRIMS_PARAM_KEYS: &[&str] = &numeric::names(&PRIMS);
pub const PRIMS_SHAPE_KEYS: &[&str] = &numeric::names(&SHAPES);
pub const PRIMS_SWEEP_KEYS: [&str; 3] = [SHAPE_ROWS[27].numeric.name, SHAPE_ROWS[28].numeric.name, SHAPE_ROWS[29].numeric.name];
pub const PRIMS_PLATE_KEYS: [&str; 7] = [SHAPE_ROWS[20].numeric.name, SHAPE_ROWS[21].numeric.name, SHAPE_ROWS[22].numeric.name, SHAPE_ROWS[23].numeric.name, SHAPE_ROWS[24].numeric.name, SHAPE_ROWS[25].numeric.name, SHAPE_ROWS[26].numeric.name];
static LIMB_FACTS: [FieldFact; 32] = facts(&LIMB_ROWS);
static PART_FACTS: [FieldFact; 20] = facts(&PART_ROWS);
static MOUNT_FACTS: [FieldFact; 5] = facts(&MOUNT_ROWS);
static TIP_FACTS: [FieldFact; 5] = facts(&TIP_ROWS);
static BLOB_FACTS: [FieldFact; 9] = facts(&BLOB_ROWS);
static PRIMS_FACTS: [FieldFact; 19] = facts(&PRIMS_ROWS);
const TIP_DYNAMICS_FACT: [FieldFact; 1] = [FieldFact::new("dynamics", "Accepted shared prims parameter; separate tip spring motion is not enabled by this field. Declare effective dynamics on the limb chain.")];
const PART_PRIMS_JOINTS: [FieldFact; 1] = [FieldFact::new("joints", "List of at least two existing exact bone names, chain root first. Positions part shapes world-aligned relative to first joint; no mount, on, onLimb or mirror:true.")];
pub const PRIMS_PART_EXTRA_KEYS: [&str; 1] = [PART_PRIMS_JOINTS[0].key];
const PART_VARIANTS: [FieldFact; 6] = [
    FieldFact::new("profile_head", "Traced side contour and breadth function."),
    FieldFact::new("drop_ear", "Folded ear in host head trace frame."),
    FieldFact::new("blob", "Ellipsoid on a host/mount."),
    FieldFact::new("prims", "Authored primitive geometry, optional joints/chain and contacts."),
    FieldFact::new("membrane", "Thin direct mesh held by two anchor rails."),
    FieldFact::new("volume", "Swept clay volume along anchor path, no new bones."),
];
const TIP_VARIANTS: [FieldFact; 8] = [
    FieldFact::new("prims", "Explicit authored shapes and contacts."),
    FieldFact::new("paw_digitigrade", "Digitigrade paw params."),
    FieldFact::new("cap", "Tip preset, prims params override its default surface."),
    FieldFact::new("hoof", "Tip preset, prims params override its default surface."),
    FieldFact::new("foot", "Tip preset, prims params override its default surface."),
    FieldFact::new("pad", "Tip preset, prims params override its default surface."),
    FieldFact::new("claw", "Tip preset, prims params override its default surface."),
    FieldFact::new("bird_foot", "Tip preset, prims params override its default surface."),
];
const SHAPE_VARIANTS: [FieldFact; 6] = [
    FieldFact::new("ellipsoid", "Rounded ellipsoid."),
    FieldFact::new("cone", "Rounded cone between endpoints."),
    FieldFact::new("loft", "Loft through elliptical ring rows."),
    FieldFact::new("sweep", "Round tube along smooth path or coil."),
    FieldFact::new("mesh", "Imported geometry, clay by default."),
    FieldFact::new("plate", "Stiff direct mesh solid following one bone with its own surface; cannot intersect or subtract clay."),
];
const RADIAL_TYPE: [FieldFact; 1] = [FieldFact::new("type", "ellipsoid, cone, loft, sweep or closed mesh fused into clay. Radial body cannot contain plate or kept mesh.")];
const SHAPE_TYPE: [FieldFact; 1] = [SHAPE_ROWS[0].fact];
const CLAY_SHAPE_FIELDS: [FieldFact; 4] = [SHAPE_ROWS[11].fact, SHAPE_ROWS[12].fact, SHAPE_ROWS[13].fact, SHAPE_ROWS[14].fact];
const BIND_FIELDS: [FieldFact; 2] = [SHAPE_ROWS[15].fact, SHAPE_ROWS[16].fact];
const ELLIPSOID_FIELDS: [FieldFact; 5] = [SHAPE_ROWS[1].fact, SHAPE_ROWS[2].fact, SHAPE_ROWS[3].fact, SHAPE_ROWS[4].fact, SHAPE_ROWS[5].fact];
const CONE_FIELDS: [FieldFact; 3] = [SHAPE_ROWS[6].fact, SHAPE_ROWS[7].fact, CONE_R.fact];
const LOFT_FIELDS: [FieldFact; 2] = [SHAPE_ROWS[9].fact, SHAPE_ROWS[10].fact];
const SWEEP_FIELDS: [FieldFact; 8] = [SHAPE_ROWS[1].fact, SHAPE_ROWS[3].fact, SHAPE_ROWS[4].fact, SHAPE_ROWS[5].fact, SWEEP_R.fact, SHAPE_ROWS[27].fact, SHAPE_ROWS[28].fact, SHAPE_ROWS[29].fact];
const MESH_FIELDS: [FieldFact; 7] = [SHAPE_ROWS[1].fact, SHAPE_ROWS[3].fact, SHAPE_ROWS[4].fact, SHAPE_ROWS[5].fact, SHAPE_ROWS[17].fact, SHAPE_ROWS[18].fact, SHAPE_ROWS[19].fact];
const RADIAL_MESH_FIELDS: [FieldFact; 7] = [SHAPE_ROWS[1].fact, SHAPE_ROWS[3].fact, SHAPE_ROWS[4].fact, SHAPE_ROWS[5].fact, SHAPE_ROWS[17].fact, SHAPE_ROWS[18].fact, FieldFact::new("keep", "Must be omitted or false for a radial body; its shapes must be closed clay.")];
const PLATE_FIELDS: [FieldFact; 11] = [SHAPE_ROWS[1].fact, SHAPE_ROWS[3].fact, SHAPE_ROWS[4].fact, SHAPE_ROWS[5].fact, SHAPE_ROWS[20].fact, SHAPE_ROWS[21].fact, SHAPE_ROWS[22].fact, SHAPE_ROWS[23].fact, SHAPE_ROWS[24].fact, SHAPE_ROWS[25].fact, SHAPE_ROWS[26].fact];

// Exact variant groups: context-free shape fields are held once, with
// explicit aliases for genuinely shared schema. A radial body rejects kept
// meshes and plate, and authored limb shapes have no params.hinges.
const LIMB_BIND_FIELDS: [FieldFact; 1] = [SHAPE_ROWS[15].fact];
const RADIAL_VARIANTS: [FieldFact; 5] = [
    SHAPE_VARIANTS[0], SHAPE_VARIANTS[1], SHAPE_VARIANTS[2], SHAPE_VARIANTS[3], SHAPE_VARIANTS[4],
];

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    let mut groups = vec![
        FieldGroup::new("limbs", &LIMB_FACTS).rows(),
        FieldGroup::new("parts", &PART_FACTS).rows(),
        FieldGroup::new("limbs.mount", &MOUNT_FACTS),
        FieldGroup::new("limbs.tip", &TIP_FACTS),
        FieldGroup::new("parts.params", &PART_VARIANTS).variants(),
        FieldGroup::new("limbs.tip.params", &TIP_VARIANTS).variants(),
        FieldGroup::new("parts.params.blob", &BLOB_FACTS),
        FieldGroup::new("parts.params.prims", &PRIMS_FACTS[..16]),
        FieldGroup::new("parts.params.prims", &PART_PRIMS_JOINTS),
        FieldGroup::new("limbs.tip.params.prims", &PRIMS_FACTS[..9]),
        FieldGroup::new("limbs.tip.params.prims", &TIP_DYNAMICS_FACT),
        FieldGroup::new("limbs.tip.params.prims", &PRIMS_FACTS[10..16]),
        FieldGroup::new("limbs.dynamics", &crate::DYNAMICS_FIELDS),
        FieldGroup::new("parts.params.prims.dynamics", &crate::DYNAMICS_FIELDS),
        FieldGroup::new("parts.params.prims.shapes", &SHAPE_TYPE).rows(),
        FieldGroup::new("parts.params.prims.shapes", &SHAPE_VARIANTS).variants(),
        FieldGroup::new("parts.params.prims.shapes", &CLAY_SHAPE_FIELDS),
        FieldGroup::new("parts.params.prims.shapes", &BIND_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.ellipsoid", &ELLIPSOID_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.cone", &CONE_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.loft", &LOFT_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.sweep", &SWEEP_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.mesh", &MESH_FIELDS),
        FieldGroup::new("parts.params.prims.shapes.plate", &PLATE_FIELDS),
        FieldGroup::new("limbs.shapes", &SHAPE_TYPE).rows(),
        FieldGroup::new("limbs.shapes", &SHAPE_VARIANTS).variants(),
        FieldGroup::new("limbs.shapes", &CLAY_SHAPE_FIELDS),
        FieldGroup::new("limbs.shapes", &LIMB_BIND_FIELDS),
        FieldGroup::new("body.params.radial_body.shapes", &RADIAL_TYPE).rows(),
        FieldGroup::new("body.params.radial_body.shapes", &RADIAL_VARIANTS).variants(),
        FieldGroup::new("body.params.radial_body.shapes", &CLAY_SHAPE_FIELDS),
        FieldGroup::new("body.params.radial_body.shapes.mesh", &RADIAL_MESH_FIELDS),
    ];
    groups.extend(profile_ear_groups());
    groups
}

pub(crate) fn field_aliases() -> Vec<FieldAlias> {
    let mut aliases = vec![
        FieldAlias::new("parts.mount", "limbs.mount"),
        FieldAlias::new("parts.params.drop_ear.trace", "parts.params.profile_head.trace"),
        FieldAlias::new("limbs.tip.params.cap", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.hoof", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.foot", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.pad", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.claw", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.bird_foot", "limbs.tip.params.prims"),
        FieldAlias::new("limbs.tip.params.prims.shapes", "parts.params.prims.shapes").rows(),
    ];
    macro_rules! alias_variants {
        ($p:literal, $($v:literal),* $(,)?) => {{
            $(aliases.push(FieldAlias::new(concat!($p, ".", $v), concat!("parts.params.prims.shapes.", $v)));)*
        }}
    }
    alias_variants!("limbs.shapes", "ellipsoid", "cone", "loft", "sweep", "mesh", "plate");
    alias_variants!("body.params.radial_body.shapes", "ellipsoid", "cone", "loft", "sweep");
    // Radial mesh has a different keep fact but identical mesh payload schema;
    // the mesh data reader publishes that nested alias.
    aliases
}

fn mapped_vectors(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (name, at) in v.as_object().into_iter().flatten() { numeric::check(at, id, &format!("{path}/{}", pointer(name)), Tuple(3))?; }
    Ok(())
}
fn shapes(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (i, s) in v.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}/{i}");
        numeric::fields(s, id, &at, &SHAPES)?;
        match s["type"].as_str() {
            Some("cone") => numeric::field(s, id, &at, CONE_R.numeric.name, CONE_R.numeric.kind)?,
            Some("sweep") => {
                numeric::field(s, id, &at, SWEEP_R.numeric.name, SWEEP_R.numeric.kind)?;
                numeric::numbers(&s["coil"], id, &format!("{at}/coil"), &["turns", "radius", "shrink", "rise"])?;
                numeric::numbers(&s["ridges"], id, &format!("{at}/ridges"), &["count", "height"])?;
            }
            _ => {}
        }
    }
    Ok(())
}
fn prims(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::fields(p, id, path, &PRIMS)?;
    shapes(&p["shapes"], id, &format!("{path}/shapes"))?;
    mapped_vectors(&p["contacts"], id, &format!("{path}/contacts"))?;
    for (name, h) in p["hinges"].as_object().into_iter().flatten() {
        let at = format!("{path}/hinges/{}", pointer(name));
        numeric::fields(h, id, &at, &[v("pivot"), v("axis"), n("angle")])?;
    }
    numeric::fields(&p["slide"], id, &format!("{path}/slide"), &[v("axis"), Field::new("range", Tuple(2))])?;
    Ok(())
}
// Traced head and ear readers use these numeric rows; Other-only fields
// document established generator reads without adding a new rejection gate.
const TRACE_ROWS: [AuthoredField; 2] = [
    f("scale", Number, "Trace units per recipe unit; default 1."),
    fe("origin", Tuple(2), "Required trace [x,y] landing on the mount; coordinates x rearward, y downward.", r#"[0,0]"#),
];
const HEAD_ROWS: [AuthoredField; 9] = [
    f("trace", Other, "Trace frame, image X rearward and Y downward."),
    f("size", Number, "Uniform head scale; default 1."),
    f("pitch", Number, "Head pitch in degrees; default 0."),
    f("blend", Number, "Head clay blend radius, default 0.03."),
    f("sections", Rows(4), "Rows [traceX,topY,bottomY,halfBreadth] in increasing trace X; interpolated profile."),
    f("bumps", Rows(5), "Rows [centerX,centerY,amplitude,widthX,widthY] for Gaussian breadth changes in trace units."),
    f("crease", Other, "Optional breadth modulation relative to the mouth trace."),
    f("roundness", Other, "Cross-section exponent base and Gaussian boosts."),
    f("features", Other, "Ellipsoid surface features, unpaired center or paired sides."),
];
const HEAD_NUMERIC: [Field; 5] = [HEAD_ROWS[1].numeric,HEAD_ROWS[2].numeric,HEAD_ROWS[3].numeric,HEAD_ROWS[4].numeric,HEAD_ROWS[5].numeric];
const CREASE_ROWS: [AuthoredField; 5] = [
    f("xmax", Number, "Crease only applies at trace X below xmax; default 0."),
    f("center", Number, "Center trace X of crease weighting; default 0."),
    f("width", Number, "Width of crease weighting in trace units; default 1."),
    f("terms", Rows(3), "Rows [offset,width,amount] relative to the mouth trace Y."),
    f("line", Rows(0), "Two rows: ordered trace X samples and corresponding mouth Y samples; interpolated scalar line."),
];
const ROUND_ROWS: [AuthoredField; 2] = [
    f("base", Number, "Base cross-section exponent; default 2."),
    f("boosts", Rows(3), "Rows [x,width,amount] adding a Gaussian exponent boost along trace X."),
];
const FEATURE_ROWS: [AuthoredField; 8] = [
    f("radii", Tuple(3), "Ellipsoid [axial,vertical,lateral] radii in trace units."),
    f("x", Number, "Trace X; default 0."),
    f("y", Number, "Trace Y; default 0."),
    f("inset", Number, "Paired feature inset from lateral breadth in trace units; default 0."),
    f("blend", Number, "Feature blend in trace units, scaled with head; default 1."),
    f("tone", Number, "Albedo tone 0..1."),
    f("paired", Other, "Boolean; true seats one feature on each side. Default unpaired, centered."),
    f("name", Other, "Feature region tag; default empty."),
];
const EAR_ROWS: [AuthoredField; 10] = [
    f("levels", Rows(5), "Rows [y,frontX,rearX,distanceFromMidline,thickness] in host head trace space."),
    f("extraLevels", List, "Additional sampled Y levels in trace units."),
    f("pivot", Tuple(3), "Root bone pivot [x,y,lateral] in trace units."),
    f("foldScale", Number, "Fold magnitude multiplier; default 1."),
    f("trailingCurl", Number, "Trailing curl multiplier; default 1."),
    f("billowScale", Number, "Billow magnitude multiplier; default 1."),
    f("clearance", Clearance, "Numeric clearance from the head, default 0.006 recipe units, or false to disable."),
    f("tone", Number, "Albedo tone 0..1."),
    f("rest", Other, "Rest pose, splay and swing degrees."),
    f("trace", Other, "Trace frame used with the host origin, size and pitch."),
];
const EAR_REST_ROWS: [AuthoredField; 2] = [
    f("splay", Number, "Rest splay angle in degrees; default 0."),
    f("swing", Number, "Rest swing angle in degrees; default 0."),
];

fn profile_ear_groups() -> Vec<FieldGroup> {
    static HEAD: [FieldFact; 9] = facts(&HEAD_ROWS);
    static TRACE: [FieldFact; 2] = facts(&TRACE_ROWS);
    static CREASE: [FieldFact; 5] = facts(&CREASE_ROWS);
    static ROUND: [FieldFact; 2] = facts(&ROUND_ROWS);
    static FEATURES: [FieldFact; 8] = facts(&FEATURE_ROWS);
    static EAR: [FieldFact; 10] = facts(&EAR_ROWS);
    static EAR_REST: [FieldFact; 2] = facts(&EAR_REST_ROWS);
    vec![
        FieldGroup::new("parts.params.profile_head", &HEAD),
        FieldGroup::new("parts.params.profile_head.trace", &TRACE),
        FieldGroup::new("parts.params.profile_head.crease", &CREASE),
        FieldGroup::new("parts.params.profile_head.roundness", &ROUND),
        FieldGroup::new("parts.params.profile_head.features", &FEATURES).rows(),
        FieldGroup::new("parts.params.drop_ear", &EAR),
        FieldGroup::new("parts.params.drop_ear.rest", &EAR_REST),
    ]
}
fn trace(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::fields(&p["trace"], id, &format!("{path}/trace"), &numbers(&TRACE_ROWS))
}
fn profile_head(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    trace(p, id, path)?;
    numeric::fields(p, id, path, &HEAD_NUMERIC)?;
    if !p["crease"].is_null() { numeric::fields(&p["crease"], id, &format!("{path}/crease"), &numbers(&CREASE_ROWS))?; }
    if !p["roundness"].is_null() { numeric::fields(&p["roundness"], id, &format!("{path}/roundness"), &numbers(&ROUND_ROWS))?; }
    for (i, f) in p["features"].as_array().into_iter().flatten().enumerate() { numeric::fields(f, id, &format!("{path}/features/{i}"), &numbers(&FEATURE_ROWS))?; }
    Ok(())
}
fn drop_ear(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    trace(p, id, path)?;
    numeric::fields(p, id, path, &numbers(&EAR_ROWS))?;
    numeric::fields(&p["rest"], id, &format!("{path}/rest"), &numbers(&EAR_REST_ROWS))
}
/// Anchors already have a typed reader; preserve precise numeric member pointers.
fn anchor(a: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::field(a, id, path, "at", Tuple(3))?;
    if let Some(from) = a.get("from").filter(|v| v.is_object()) { anchor(from, id, &format!("{path}/from"))?; }
    Ok(())
}
fn late(part: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    let p = &part["params"];
    match part["part"].as_str() {
        Some("volume") => {
            numeric::field(p, id, path, "order", Number)?;
            for key in ["width", "depth"] { numeric::field(p, id, path, key, NumberOrRows(2))?; }
            for (i, a) in p["anchors"].as_array().into_iter().flatten().enumerate() { anchor(a, id, &format!("{path}/anchors/{i}"))?; }
        }
        Some("membrane") => for (i, rail) in p["rails"].as_array().into_iter().flatten().enumerate() {
            for (j, a) in rail.as_array().into_iter().flatten().enumerate() { anchor(a, id, &format!("{path}/rails/{i}/{j}"))?; }
        },
        _ => {}
    }
    Ok(())
}
/// Cheap structural pass over authored values before expansion. Motion and domain
/// ranges remain with existing readers. Whole null directions reset to auto.
pub fn validate(recipe: &Value, name: &str) -> Result<(), Diagnostic> {
    numeric::numbers(&recipe["clay"], name, "/clay", &["voxel", "smoothing", "weightFalloff"])?;
    let body = &recipe["body"];
    let p = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => numeric::field(p, "body", "/body/params", "blend", Number)?,
        Some("profile_body") => numeric::fields(p, "body", "/body/params", &[n("samples"), n("blend"), r("profile",5)])?,
        Some("radial_body") => { numeric::field(p, "body", "/body/params", "arms", Number)?; prims(p, "body", "/body/params")?; }
        _ => {}
    }
    for (i, limb) in json::arr(recipe, "limbs").iter().enumerate() {
        let id = json::s(limb, "uid").unwrap_or(name);
        let path = format!("/limbs/{i}");
        numeric::fields(limb, id, &path, &LIMBS)?;
        numeric::fields(&limb["mount"], id, &format!("{path}/mount"), &MOUNTS)?;
        // A whole null keeps the inherited/default articulation.
        if let Some(root) = limb["articulation"].get("root").filter(|v| !v.is_null()) { numeric::check(root, id, &format!("{path}/articulation/root"), Tuple(2))?; }
        shapes(&limb["shapes"], id, &format!("{path}/shapes"))?;
        let tip = &limb["tip"];
        let at = format!("{path}/tip");
        numeric::fields(tip, id, &at, &TIPS)?;
        if let Some(part) = tip["part"].as_str() {
            let params = format!("{at}/params");
            if part == "paw_digitigrade" { numeric::field(&tip["params"], id, &params, "size", Number)?; }
            else { prims(&tip["params"], id, &params)?; }
        }
    }
    for (i, part) in json::arr(recipe, "parts").iter().enumerate() {
        let id = json::s(part, "uid").unwrap_or(name);
        let path = format!("/parts/{i}");
        numeric::fields(part, id, &path, &PARTS)?;
        numeric::fields(&part["mount"], id, &format!("{path}/mount"), &MOUNTS)?;
        let p = &part["params"];
        let at = format!("{path}/params");
        match part["part"].as_str() {
            Some("blob") => numeric::fields(p, id, &at, &BLOB)?,
            Some("prims") => prims(p, id, &at)?,
            Some("profile_head") => profile_head(p, id, &at)?,
            Some("drop_ear") => drop_ear(p, id, &at)?,
            Some("volume" | "membrane") => late(part, id, &at)?,
            _ => {}
        }
    }
    for (name_key, glide) in recipe["rig"]["glides"].as_object().into_iter().flatten() {
        let path = format!("/rig/glides/{}", pointer(name_key));
        for lane in ["along", "across"] { numeric::field(&glide[lane], name, &format!("{path}/{lane}"), "range", Tuple(2))?; }
    }
    for (i, j) in json::arr(&recipe["skeleton"], "joints").iter().enumerate() {
        let id = json::s(j, "id").unwrap_or(name);
        let path = format!("/skeleton/joints/{i}");
        numeric::field(j, id, &path, "blend", Number)?;
    }
    Ok(())
}

#[cfg(test)]
mod structural_fact_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn original_numeric_and_unknown_field_inventories_keep_their_order() {
        assert_eq!(&LIMB_KEYS, &["uid","generator","role","mount","mirror","segments","radii","sections","sectionsFront","skinSpread","joints","terminal","tip","scale","rootOffset","rootBlend","rootReach","girdle","girdleFollow","girdleWidth","shapes","shapeBlend","tone","blend","dynamics","motion","bendLimits","stance","surface","connect","articulation","pivot"]);
        assert_eq!(&PART_KEYS, &["uid","part","mount","on","onLimb","at","theta","offset","bone","inset","mirror","normal","orient","params","surface","connect","row","layer","pivot","rootReach"]);
        assert_eq!(&MOUNT_KEYS, &["bind","theta","depth","frame","socket"]);
        assert_eq!(&TIP_KEYS, &["part","params","forward","up","contactMode"]);
        assert_eq!(&BLOB_PARAM_KEYS, &["offset","radii","pitch","yaw","roll","bone","tag","blend","tone"]);
        assert_eq!(PRIMS_PARAM_KEYS, &["offset","pitch","yaw","roll","blend","tone","tag","chain","shapes","dynamics","contacts","size","cap","hinges","joint","slide","_bones","_own","_frame"]);
        assert_eq!(PRIMS_SHAPE_KEYS, &["type","center","radii","pitch","yaw","roll","a","b","r","rings","across","blend","tone","subtract","intersect","bone","hinge","mesh","size","keep","length","width","thickness","outline","bend","cup","segments","path","coil","ridges"]);
    }

    #[test]
    fn traced_generator_fact_rows_keep_precise_numeric_diagnostics() {
        let bad=profile_head(&json!({"features":[{"radii":[0.1,"bad",0.1]}]}),"head","/parts/0/params").unwrap_err();
        assert_eq!(bad.path,"/parts/0/params/features/0/radii/1");
        let bad=drop_ear(&json!({"rest":{"splay":"bad"}}),"ear","/parts/1/params").unwrap_err();
        assert_eq!(bad.path,"/parts/1/params/rest/splay");
    }
}
