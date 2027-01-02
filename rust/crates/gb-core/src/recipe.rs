//! Recipe model and the spine frame every part mounts to.
//!
//! A spine station is `{id, y, z, w, h}` on the midline, with w and h the
//! half-width and half-height of the trunk cross-section. A mount is
//! `{bind: [stationA, stationB, t], theta, depth}`: the point at t between two
//! stations pushed out toward angle theta (0 = left side, 90 = top, -90 =
//! belly) by `depth` of the local radius.
//!
//! A station can also have `x` (lateral position), `roll` (degrees about the
//! trunk tangent), independent `left`/`right` and `dorsal`/`ventral` extents
//! and a superellipse `exponent`. Frames are evaluated on a transported 3D
//! curve (see `curve.rs`).
use crate::curve::{Curve, Section};
use crate::diagnostic::Diagnostic;
use crate::json;
use crate::math::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const FORMAT: &str = "globberator.recipe";

/// The recipe `version` this engine reads.
pub const VERSION: u64 = 1;

/// The format before this one. Its version 1 ignored fields that are read now, so
/// a recipe in it is refused rather than guessed at.
const OLD_FORMAT: &str = "globberator3js.recipe";

use crate::field_fact::{FieldFact as RootFact, FieldGroup as RootGroup};
/// Top-level fields, in the parser's existing accepted-key order.
pub const ROOT_FIELDS: [RootFact; 27] = [
    RootFact::with_example("format", "Required literal globberator.recipe. Older format names are refused, not guessed.", r#""globberator.recipe""#),
    RootFact::with_example("version", "Optional unsigned recipe version; the only accepted value is 1.", "1"),
    RootFact::with_example("name", "Creature name string; absent or nonstring uses creature.", r#""creature""#),
    RootFact::new("notes", "Optional annotation metadata; the root parser does not constrain its contents."),
    RootFact::new("clay", "Mesh construction settings in recipe units, including voxel resolution, smoothing and local detail."),
    RootFact::new("scale", "Optional conversion from recipe units to metres, by explicit factor or measured feature; absent uses one metre per unit."),
    RootFact::new("spine", "Ordered stations defining the axial curve and cross sections; at least two for an axial body. Consecutive centers must differ by >=1e-6 recipe units; turns over 150 degrees between chords are refused (spine.reversal). Omit for a spineless body."),
    RootFact::new("rig", "Authored rig settings and per-joint constraints, links, pivots, glides and export metadata."),
    RootFact::new("body", "Selected body generator and its parameters."),
    RootFact::new("limbs", "Array of limb chains; every limb needs a unique uid across limbs and parts."),
    RootFact::new("parts", "Array of attached parts; each has a generator and a uid unique across limbs and parts."),
    RootFact::new("motion", "Authored clips, tracks, operations, pose drivers, corrections and review intent. Clip names never choose movement."),
    RootFact::new("skin", "Optional skin weight painting, diffusion, transfer and rings."),
    RootFact::new("anatomy", "Declared anatomy measurements used for review; not shape generation."),
    RootFact::new("expectations", "Declared clip and deformation review requirements; does not author motion."),
    RootFact::new("sockets", "Array of named attachment sockets on bones."),
    RootFact::new("presets", "Tool-recorded provenance of copied pieces; not a modeling generator."),
    RootFact::new("skeleton", "Optional authored joints and their skin/contact and constraint declarations."),
    RootFact::new("sculpt", "Ordered rest-geometry edits and protected regions."),
    RootFact::new("shapes", "Named morph shape definitions, authored independently of the rest asset."),
    RootFact::new("loose", "Named loose-skin regions for secondary deformation."),
    RootFact::new("material", "Ordered named procedural material layers; baked game GLB color, roughness, AO and normal maps, distinct from plain clay preview. Native recipes do not embed imported image textures."),
    RootFact::new("cages", "Named deformation cages, applied after other rest geometry; each samples pre-cage rest and their displacements add. Move skin, joint positions, contacts and morphs, not joint axes. Incompatible with rig.glides."),
    RootFact::new("pads", "Named deformable support pads."),
    RootFact::new("soft", "Named soft deformation regions and materials."),
    RootFact::new("cover", "Named surface-cover placements; repeated direct-mesh prototypes attached to the finished host skin."),
    RootFact::new("physics", "Density and part mass properties for the physics export."),
];
pub const TOP_LEVEL_KEYS: [&str; 27] = crate::field_fact::keys(&ROOT_FIELDS);

pub fn root_field_groups() -> Vec<RootGroup> {
    vec![RootGroup::new("", &ROOT_FIELDS)]
}

// Numeric metadata shares these existing key inventories.
pub use crate::recipe_numeric::{LIMB_KEYS, PART_KEYS, MOUNT_KEYS, TIP_KEYS, BLOB_PARAM_KEYS, PRIMS_SWEEP_KEYS, PRIMS_PLATE_KEYS, PRIMS_PART_EXTRA_KEYS};
use crate::field_fact::{keys as fact_keys, FieldAlias, FieldFact, FieldGroup};

/// Shared structural field facts. The original public key arrays remain in
/// parser order, derived from the same rows.
pub const CONNECT_FIELDS: [FieldFact; 3] = [
    FieldFact::with_example("mode", "Required for explicit connect: weld (shared mesh; seam ratio 0.25..4 vs adjacent skin), overlap (within one voxel or inside/crossing target), clear (separate with gap). Omitted means weld, or overlap for independent/separate; implied failures advisory.", r#""clear""#),
    FieldFact::with_example("to", "Limb, part, authored joint tree or body UID, or nonempty list. Absent uses host (including socket tree), paired uses same side, unpaired both. Cannot name itself.", r#""body""#),
    FieldFact::with_example("gap", "Finite nonnegative minimum distance in recipe units; clear only, default one voxel. Crossing, inside or enclosing the target is no gap.", r#"0.01"#),
];
pub const CONNECT_KEYS: [&str; 3] = fact_keys(&CONNECT_FIELDS);
pub const STATION_FIELDS: [FieldFact; 13] = [
    FieldFact::with_example("id", "Required unique nonempty station name.", r#""mid""#),
    FieldFact::new("x", "Finite lateral midpoint coordinate, recipe units; default 0; +X creature left."),
    FieldFact::new("y", "Finite vertical midpoint coordinate, recipe units; default 0; +Y up."),
    FieldFact::new("z", "Finite fore-aft midpoint coordinate, recipe units; default 0; +Z forward."),
    FieldFact::new("w", "Positive half-width in recipe units; required unless lateral extents or contour supply both sides. Explicit side extents take precedence."),
    FieldFact::new("h", "Positive half-height in recipe units; required unless vertical extents or contour supply both sides. Explicit side extents take precedence."),
    FieldFact::new("roll", "Degrees about the transported trunk tangent; positive turns the left side up. Default 0."),
    FieldFact::new("left", "Positive left half-extent; absent uses contour reach or w."),
    FieldFact::new("right", "Positive right half-extent; absent uses contour reach or w."),
    FieldFact::new("dorsal", "Positive upward half-extent; absent uses contour reach or h."),
    FieldFact::new("ventral", "Positive downward half-extent; absent uses contour reach or h."),
    FieldFact::new("exponent", "Superellipse exponent 1..16; default 2 (ellipse)."),
    FieldFact::with_example("contour", "Closed 2D points [lateral,up] in recipe units, at least three, enclosing the origin without self-crossing; affects the loft, frames and mounts.", r#"[[0.2,0],[0,0.12],[-0.2,0],[0,-0.12]]"#),
];
pub const STATION_KEYS: [&str; 13] = fact_keys(&STATION_FIELDS);

// Also consumed by the nested strict structural parser in gb-rig.
pub const CLAY_FIELDS: [FieldFact; 5] = [
    FieldFact::with_example("voxel", "Base clay cell size, recipe units; default 0.008. Build-time voxel overrides recipe.", r#"0.008"#),
    FieldFact::new("smoothing", "Number of mesh smoothing rounds; default 3. Build-time smoothing overrides recipe."),
    FieldFact::new("weightFalloff", "Skin weight blending band in recipe units; default 0.012."),
    FieldFact::new("detail", "Map of named finer-clay regions or finite masks; refinement occurs in powers of two below base cell size. Refinement cannot reopen a gap closed by geometry or smooth union."),
    FieldFact::with_example("joinFloor", "Map of exact resolved join-root bone names to distal fillet radius, finite nonnegative recipe units; list both sides explicitly. Zero hard union. Default two base cells capped by root blend. Explicit radius stays fixed across preview resolutions.", r#"{"fore_0_L":0.004}"#),
];
pub const SCALE_FIELDS: [FieldFact; 3] = [
    FieldFact::with_example("measure", "Landmark: withers (default, requires foreleg mounted on the spine), height (ground to maximum Y), or length (Z span). Used only without metersPerUnit.", r#""height""#),
    FieldFact::new("meters", "Positive finite target landmark size in metres; default 1. Divided by measured recipe units."),
    FieldFact::with_example("metersPerUnit", "Positive finite metres per recipe unit; overrides landmark scaling. No scale object means 1 m/unit.", r#"0.36"#),
];
pub const BODY_FIELDS: [FieldFact; 2] = [
    FieldFact::with_example("part", "Generator id: spine_body, profile_body or radial_body. Axial bodies need a spine; radial has a core and sockets.", r#""spine_body""#),
    FieldFact::new("params", "Generator-specific object. Select the actual body.part in the lookup path; describe --part ID lists its construction card."),
];
pub const SPINE_BODY_FIELDS: [FieldFact; 3] = [
    FieldFact::new("samples", "Number of interpolated trunk rings, integer 2..4096; default 64."),
    FieldFact::new("caps", "End-cap mode or specification object, default taper; separate start/end in authored order."),
    FieldFact::new("blend", "Fillet radius in recipe units; default 0."),
];
pub const PROFILE_BODY_FIELDS: [FieldFact; 3] = [
    FieldFact::new("samples", "Number of interpolated profile rings; default 82."),
    FieldFact::with_example("profile", "At least two rear-to-front rows [dorsalY,dorsalZ,ventralY,ventralZ,halfBreadth] in recipe units; shapes the clay, not joints.", r#"[[0.4,-0.1,0.2,-0.1,0.1],[0.4,0.1,0.2,0.1,0.1]]"#),
    FieldFact::new("blend", "Fillet radius in recipe units; default 0."),
];
pub const RADIAL_BODY_FIELDS: [FieldFact; 10] = [
    FieldFact::new("arms", "Number of evenly spaced socket directions, whole 2..64; default 5. First faces +Z (two face left/right)."),
    FieldFact::new("armName", "Nonempty socket/bone prefix, default arm; e.g. arm_0."),
    FieldFact::new("rigid", "Boolean default false; true uses one core bone, false adds bone per direction."),
    FieldFact::new("shapes", "Prims shape array surrounding the origin; closed clay only, no kept mesh or plate."),
    FieldFact::new("blend", "Smooth-union radius in recipe units; same as prims."),
    FieldFact::new("tone", "Albedo tone (0..1), as in prims."),
    FieldFact::new("offset", "Local [x,y,z] offset in recipe units; shapes must still surround the origin."),
    FieldFact::new("pitch", "Shape frame pitch in degrees; same convention as prims."),
    FieldFact::new("yaw", "Shape frame yaw in degrees; same convention as prims."),
    FieldFact::new("roll", "Shape frame roll in degrees; same convention as prims."),
];
const BODY_VARIANTS: [FieldFact; 3] = [
    FieldFact::new("spine_body", "Continuous trunk loft through the spine stations. Section fold ratio (curvature times reach toward bend) >=1 warns, >=1.5 is refused (spine.foldover)."),
    FieldFact::new("profile_body", "Trunk loft through a traced side profile and half-breadths."),
    FieldFact::new("radial_body", "Spineless core with radial sockets; shape the clay directly."),
];

/// Exact groups for structural recipes; root envelope is registered separately.
pub fn structural_field_groups() -> Vec<FieldGroup> {
    let mut groups = vec![
        FieldGroup::new("spine", &STATION_FIELDS).rows(),
        FieldGroup::new("limbs.connect", &CONNECT_FIELDS).optional_rows(),
        FieldGroup::new("clay", &CLAY_FIELDS),
        FieldGroup::new("scale", &SCALE_FIELDS),
        FieldGroup::new("body", &BODY_FIELDS),
        FieldGroup::new("body.params", &BODY_VARIANTS).variants(),
        FieldGroup::new("body.params.spine_body", &SPINE_BODY_FIELDS),
        FieldGroup::new("body.params.profile_body", &PROFILE_BODY_FIELDS),
        FieldGroup::new("body.params.radial_body", &RADIAL_BODY_FIELDS),
    ];
    groups.extend(crate::recipe_numeric::field_groups());
    groups.extend(crate::row::field_groups());
    groups
}
pub fn structural_field_aliases() -> Vec<FieldAlias> {
    let mut aliases = crate::recipe_numeric::field_aliases();
    aliases.push(FieldAlias::new("parts.connect", "limbs.connect").optional_rows());
    aliases
}

/// An unknown field inside a limb, part, mount, tip or fixed params block.
struct Unknown { id: String, path: String, what: &'static str, key: String, allowed: &'static [&'static str] }

/// Unknown fields inside limbs, parts, mounts, tips and the params of parts
/// whose fields are fixed here, in recipe order. The rest are checked in layout.
fn nested_unknown(v: &Value) -> Vec<Unknown> {
    let mut out = vec![];
    let mut check = |item: &Value, allowed: &'static [&'static str], path: String, id: &str, what: &'static str| {
        for key in item.as_object().into_iter().flat_map(|o| o.keys()) {
            if !allowed.contains(&key.as_str()) {
                out.push(Unknown { id: id.into(), path: format!("{path}/{}", crate::diagnostic::pointer(key)), what, key: key.clone(), allowed });
            }
        }
    };
    for (i, l) in json::arr(v, "limbs").iter().enumerate() {
        let id = json::s(l, "uid").unwrap_or("");
        check(l, &LIMB_KEYS, format!("/limbs/{i}"), id, "limb");
        check(&l["mount"], &MOUNT_KEYS, format!("/limbs/{i}/mount"), id, "mount");
        check(&l["tip"], &TIP_KEYS, format!("/limbs/{i}/tip"), id, "tip");
        check(&l["connect"], &CONNECT_KEYS, format!("/limbs/{i}/connect"), id, "connect");
    }
    for (i, p) in json::arr(v, "parts").iter().enumerate() {
        let id = json::s(p, "uid").unwrap_or("");
        check(p, &PART_KEYS, format!("/parts/{i}"), id, "part");
        check(&p["mount"], &MOUNT_KEYS, format!("/parts/{i}/mount"), id, "mount");
        check(&p["connect"], &CONNECT_KEYS, format!("/parts/{i}/connect"), id, "connect");
        if p["part"] == "blob" { check(&p["params"], &BLOB_PARAM_KEYS, format!("/parts/{i}/params"), id, "blob param"); }
    }
    out
}

/// Warnings for a recipe: mild foldovers of the trunk. Reporting never changes
/// how the recipe builds.
pub fn recipe_warnings(v: &Value) -> Vec<Diagnostic> {
    if v["body"]["part"] != "spine_body" { return vec![]; }
    Recipe(v.clone()).spine().ok().and_then(|s| s.curve.foldover()).filter(|d| d.severity == "warning").into_iter().collect()
}

/// A recipe is kept as JSON so tools can edit any field; typed views are
/// built on demand.
#[derive(Clone, Debug)]
pub struct Recipe(pub Value);

impl Recipe {
    pub fn from_value(v: Value) -> Result<Self> {
        let r = Recipe(v);
        r.validate()?;
        Ok(r)
    }
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = crate::file_access::read_to_string(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        Self::from_value(serde_json::from_str(&text)?)
    }
    pub fn get(&self, key: &str) -> &Value { self.0.get(key).unwrap_or(&Value::Null) }
    pub fn name(&self) -> &str { json::s(&self.0, "name").unwrap_or("creature") }
    pub fn limbs(&self) -> &[Value] { json::arr(&self.0, "limbs") }
    pub fn parts(&self) -> &[Value] { json::arr(&self.0, "parts") }

    pub fn validate(&self) -> Result<()> {
        match json::s(&self.0, "format") {
            Some(FORMAT) => {}
            Some(OLD_FORMAT) => return Err(Diagnostic::error("recipe.oldFormat", self.name(), "/format",
                format!("{OLD_FORMAT:?} is an older recipe format that this engine no longer reads"),
                format!("If it says \"version\": 2, only the header changed: set \"format\": {FORMAT:?} and \"version\": {VERSION}. A version 1 recipe \
                    can come out a different shape after the same change: station fields it ignored (x, roll, left, right, dorsal, \
                    ventral, exponent, contour) now apply, and attachments follow the trunk. Remove what the errors name, \
                    give the mount of anything that shouldn't turn \"frame\": \"world\", and look at the shape and rig again")).into()),
            _ => return Err(Diagnostic::error("recipe.format", self.name(), "/format", format!("expected a {FORMAT} recipe"),
                format!("Set \"format\": {FORMAT:?}")).into()),
        }
        if let Some(v) = self.0.get("version").filter(|v| v.as_u64() != Some(VERSION)) {
            return Err(Diagnostic::error("recipe.unsupportedVersion", self.name(), "/version",
                format!("recipe version {v} is not supported; this engine reads version {VERSION}"),
                format!("Use an engine that supports version {v}, or write \"version\": {VERSION} \
                    and remove fields that need a newer version")).into());
        }
        let spine = json::arr(&self.0, "spine");
        if spine.len() < 2 && !(self.get("spine").is_null() && self.get("body")["part"].is_string()) { bail!("recipe needs at least two spine stations"); }
        let mut ids = HashSet::new();
        for s in spine {
            let id = json::s(s, "id").unwrap_or("");
            if !ids.insert(id.to_string()) { bail!("duplicate spine station {id}"); }
        }
        let mut uids = HashSet::new();
        for item in self.limbs().iter().chain(self.parts()) {
            let uid = json::s(item, "uid").ok_or_else(|| anyhow!("every limb and part needs a uid"))?;
            if !uids.insert(uid.to_string()) { bail!("duplicate uid {uid}"); }
        }
        self.validate_fields()
    }

    /// No unknown top-level or station fields, finite
    /// coordinates, positive extents, and a curve with a unique frame.
    fn validate_fields(&self) -> Result<()> {
        let name = self.name().to_string();
        for key in self.0.as_object().into_iter().flat_map(|o| o.keys()) {
            if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", name, format!("/{}", crate::diagnostic::pointer(key)),
                    format!("top-level field {key:?} is not part of a recipe"),
                    format!("Remove it, or check the spelling against: {}", TOP_LEVEL_KEYS.join(", "))).into());
            }
        }
        if let Some(v) = self.0.get("scale").filter(|v| !v.is_object()) {
            return Err(Diagnostic::error("recipe.invalidField", &name, "/scale",
                format!("scale is {v}, expected an object"),
                r#"Set scale to {"metersPerUnit": 0.103} (using your intended metres per unit), or omit scale to use 1 metre per unit"#).into());
        }
        for key in ["metersPerUnit", "meters"] {
            if let Some(v) = self.get("scale").get(key).filter(|v| !v.as_f64().is_some_and(|x| x.is_finite() && x > 0.0)) {
                return Err(Diagnostic::error("recipe.invalidField", &name, format!("/scale/{key}"),
                    format!("scale {key} is {v}, expected a number above 0"),
                    format!("Set /scale/{key} to a plain number of metres, without quotes, such as 0.103")).into());
            }
        }
        // Refuse a retired generator before its obsolete parameters are validated.
        // Keep the path exact so an old recipe is not silently changed.
        for (i, limb) in self.limbs().iter().enumerate() {
            if let Some(part) = limb["tip"]["part"].as_str().filter(|part|
                ["cap", "hoof", "foot", "pad", "claw", "bird_foot", "paw_digitigrade"].contains(part))
            {
                return Err(Diagnostic::error("recipe.retiredTip", json::s(limb, "uid").unwrap_or(&name),
                    format!("/limbs/{i}/tip/part"), format!("tip generator {part:?} has been retired"),
                    "author the tip with `prims`").into());
            }
        }
        self.validate_nested()?;
        crate::recipe_numeric::validate(&self.0, &name)?;
        crate::motion_numeric::validate(&self.0, &name)?;
        for (i, s) in json::arr(&self.0, "spine").iter().enumerate() {
            let id = json::s(s, "id").unwrap_or("").to_string();
            if id.is_empty() {
                return Err(Diagnostic::error("recipe.invalidField", name, format!("/spine/{i}/id"),
                    format!("spine station {i} has no id"), format!("Set /spine/{i}/id to a unique name such as \"s{i}\"")).into());
            }
            for key in s.as_object().into_iter().flat_map(|o| o.keys()) {
                if !STATION_KEYS.contains(&key.as_str()) {
                    return Err(Diagnostic::error("recipe.unknownField", id.clone(), format!("/spine/{i}/{}", crate::diagnostic::pointer(key)),
                        format!("station {id} field {key:?} is not part of a station"),
                        format!("Remove it; stations read only {}", STATION_KEYS.join(", "))).into());
                }
            }
            station(s, i)?;
        }
        if !self.get("spine").is_null() {
            let spine = self.spine()?;
            // Folded sections only matter where the trunk is lofted from them.
            if self.get("body")["part"] == "spine_body" {
                if let Some(d) = spine.curve.foldover().filter(|d| d.severity == "error") { return Err(d.into()); }
            }
        }
        Ok(())
    }

    /// Reject unknown fields inside limbs, parts, mounts, tips and the
    /// params of parts whose fields are fixed here. The rest are checked in layout.
    fn validate_nested(&self) -> Result<()> {
        if let Some(u) = nested_unknown(&self.0).into_iter().next() {
            return Err(Diagnostic::error("recipe.unknownField", &u.id, u.path,
                format!("{} field {:?} is not part of a recipe", u.what, u.key),
                format!("Remove it, or check the spelling against: {}", u.allowed.join(", "))).into());
        }
        for (kind, items) in [("limbs", self.limbs()), ("parts", self.parts())] {
            for (i, item) in items.iter().enumerate() {
                if let Some(v) = item.get("pivot").filter(|v| v.as_str() != Some("mount")) {
                    return Err(Diagnostic::error("recipe.invalidField", json::s(item, "uid").unwrap_or(""),
                        format!("/{kind}/{i}/pivot"), format!("pivot is {v}, expected \"mount\""),
                        "Set pivot to \"mount\" to keep the authored root, or remove it for automatic centering").into());
                }
            }
        }
        Ok(())
    }

    pub fn spine(&self) -> Result<Spine> {
        if self.get("spine").is_null() { bail!("operation requires axial spine"); }
        let raw = json::arr(&self.0, "spine");
        Spine::new(raw.iter().enumerate().map(|(i, s)| station(s, i)).collect::<Result<Vec<_>>>()?)
    }
}

/// Read one station, rejecting unusable values with a JSON Pointer.
pub fn station(s: &Value, i: usize) -> Result<Station> {
    let id = json::s(s, "id").unwrap_or("").to_string();
    let num = |key: &str| -> Result<Option<f64>> {
        match s.get(key) {
            None => Ok(None),
            Some(v) => match v.as_f64().filter(|x| x.is_finite()) {
                Some(x) => Ok(Some(x)),
                None => Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{key}"),
                    format!("station {id} {key} is {v}, expected a finite number"),
                    format!("Set /spine/{i}/{key} to a finite number")).into()),
            },
        }
    };
    let extent = |key: &str, fallback: Option<f64>, base: &str| -> Result<f64> {
        let v = num(key)?.or(fallback).ok_or_else(|| Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{base}"),
            format!("station {id} has no {base} and no {key}"), format!("Set /spine/{i}/{base}, for example 0.15")))?;
        if v <= 0.0 {
            let k = if s.get(key).is_some() { key } else { base };
            return Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{k}"),
                format!("station {id} {k} is {v}, expected a finite number greater than 0"),
                format!("Set /spine/{i}/{k} to a finite number greater than 0, for example 0.15")).into());
        }
        Ok(v)
    };
    // A supplied base radius is checked at its own pointer, even when both
    // side extents override it.
    let base = |key: &str| -> Result<Option<f64>> {
        match num(key)? {
            Some(v) if v <= 0.0 => Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{key}"),
                format!("station {id} {key} is {v}, expected a finite number greater than 0"),
                format!("Set /spine/{i}/{key} to a finite number greater than 0, for example 0.15")).into()),
            v => Ok(v),
        }
    };
    let (w, h) = (base("w")?, base("h")?);
    // A contour supplies the extents it reaches, for mounts and frames,
    // unless they are given.
    let contour = s.get("contour").map(|c| crate::contour::read(c, &id, i)).transpose()?;
    let reach = |f: &dyn Fn(&[f64; 2]) -> f64| contour.as_ref().map(|c| c.iter().map(f).fold(0.0f64, f64::max));
    let (cl, cr, cd, cv) = (reach(&|q| q[0]), reach(&|q| -q[0]), reach(&|q| q[1]), reach(&|q| -q[1]));
    let (left, right) = (extent("left", cl.or(w), "w")?, extent("right", cr.or(w), "w")?);
    let (dorsal, ventral) = (extent("dorsal", cd.or(h), "h")?, extent("ventral", cv.or(h), "h")?);
    let exponent = num("exponent")?.unwrap_or(2.0);
    if !(1.0..=16.0).contains(&exponent) {
        return Err(Diagnostic::error("recipe.invalidField", id, format!("/spine/{i}/exponent"),
            format!("station {} exponent is {exponent}, expected 1 to 16", json::s(s, "id").unwrap_or("")),
            format!("Set /spine/{i}/exponent to 2 for an ellipse, higher for a squarer section")).into());
    }
    Ok(Station {
        x: num("x")?.unwrap_or(0.0), y: num("y")?.unwrap_or(0.0), z: num("z")?.unwrap_or(0.0),
        w: w.unwrap_or(0.5 * (left + right)), h: h.unwrap_or(0.5 * (dorsal + ventral)),
        roll: num("roll")?.unwrap_or(0.0), left, right, dorsal, ventral, exponent, id, contour,
    })
}

/// A spine station.
#[derive(Clone, Debug)]
pub struct Station {
    pub id: String, pub x: f64, pub y: f64, pub z: f64, pub w: f64, pub h: f64,
    pub roll: f64, pub left: f64, pub right: f64, pub dorsal: f64, pub ventral: f64, pub exponent: f64,
    /// A closed custom contour in the section plane, as authored
    /// and checked; the trunk lofts through its canonical form.
    pub contour: Option<Vec<[f64; 2]>>,
}
impl Station { pub fn p(&self) -> V3 { [self.x, self.y, self.z] } }

#[derive(Clone, Debug)]
pub struct Frame {
    pub center: V3, pub tangent: V3, pub lateral: V3, pub up: V3, pub w: f64, pub h: f64,
    /// The section, with independent extents.
    pub section: Section,
    /// The canonical contour here, in (lateral, up), when the trunk lofts
    /// through custom contours. Mounts and surface queries then follow it
    /// rather than the section's bounding extents.
    pub contour: Option<Vec<crate::contour::P2>>,
}
impl Frame {
    /// Outward unit normal of the section at `theta` radians on `side`.
    pub fn normal(&self, theta: f64, side: f64) -> V3 {
        let (s, c) = (theta.sin(), theta.cos());
        if let Some((_, n)) = self.contour.as_ref().and_then(|p| crate::contour::ray(p, [c * side, s])) {
            return norm(add(scale(self.lateral, n[0]), scale(self.up, n[1])));
        }
        let (a, b) = crate::curve::section_normal(&self.section, s, c, side);
        norm(add(scale(self.lateral, a), scale(self.up, b)))
    }
    /// On a contour: the point at `depth` along the ray at `theta_deg`
    /// (polar, from +lateral toward +up, lateral mirrored by `side`), as
    /// (lateral, up). Depth 1 is on the contour.
    pub fn contour_point(&self, theta_deg: f64, depth: f64, side: f64) -> Option<(f64, f64)> {
        let (s, c) = theta_deg.to_radians().sin_cos();
        let dir = [c * side, s];
        let (r, _) = crate::contour::ray(self.contour.as_ref()?, dir)?;
        Some((dir[0] * r * depth, dir[1] * r * depth))
    }
    /// The inverse of [`Frame::contour_point`]: side, theta (degrees, -90 to
    /// 90) and depth of a point at (`lat`, `up`), on a contour.
    pub fn contour_inverse(&self, lat: f64, up: f64) -> Option<(f64, f64, f64)> {
        let p = self.contour.as_ref()?;
        let side = if lat < 0.0 { -1.0 } else { 1.0 };
        let d = lat.hypot(up);
        if d < 1e-12 { return Some((side, 0.0, 0.0)); }
        let (r, _) = crate::contour::ray(p, [lat, up])?;
        Some((side, up.atan2(lat.abs()).to_degrees(), d / r))
    }
    /// Half-width and half-height on the side a mount at `theta` degrees faces.
    pub fn radii(&self, theta_deg: f64, side: f64) -> (f64, f64) {
        let (s, (sn, cs)) = (&self.section, theta_deg.to_radians().sin_cos());
        (if cs * side >= 0.0 { s.left } else { s.right }, if sn >= 0.0 { s.dorsal } else { s.ventral })
    }
}

#[derive(Clone, Debug)]
pub struct MountPoint { pub point: V3, pub frame: Frame }

#[derive(Clone, Debug)]
pub struct Spine {
    pub stations: Vec<Station>,
    index: HashMap<String, usize>,
    pub arc: Vec<f64>,
    /// The transported 3D curve that frames come from.
    pub curve: Curve,
}

impl Spine {
    pub fn new(stations: Vec<Station>) -> Result<Self> {
        let index = stations.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        let mut arc = vec![0.0];
        for i in 1..stations.len() {
            let d = len(sub(stations[i].p(), stations[i - 1].p()));
            arc.push(arc[i - 1] + d);
        }
        let curve = Curve::new(&stations, &arc)?;
        Ok(Spine { stations, index, arc, curve })
    }
    /// Arc position of a bind `[a, b, t]`.
    pub fn bind_arc(&self, bind: &Value) -> Result<f64> {
        let b = bind.as_array().ok_or_else(|| anyhow!("mount.bind must be [a, b, t]"))?;
        let ia = self.station(b.first().and_then(Value::as_str).unwrap_or(""))?;
        let ib = self.station(b.get(1).and_then(Value::as_str).unwrap_or(""))?;
        let t = b.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        Ok(lerp(self.arc[ia], self.arc[ib], t))
    }
    /// The frame at arc position `s`.
    pub fn frame_at_arc(&self, s: f64) -> Frame {
        let c = &self.curve;
        let (center, tangent, lateral, up) = c.frame(s);
        let sec = c.section(s);
        Frame { center, tangent, lateral, up, w: 0.5 * (sec.left + sec.right), h: 0.5 * (sec.dorsal + sec.ventral), section: sec, contour: c.contour(s) }
    }
    pub fn length(&self) -> f64 { *self.arc.last().unwrap() }

    /// Station pair and interpolation fraction at a normalized arc length.
    pub fn bind_for_u(&self, u: f64) -> Value {
        let s = clamp(u, 0.0, 1.0) * self.length();
        let mut i = 0;
        while i < self.arc.len() - 2 && self.arc[i + 1] < s { i += 1; }
        let (a, b) = (self.arc[i], self.arc[i + 1]);
        serde_json::json!([self.stations[i].id, self.stations[i+1].id,
            round_dp(if b > a { (s-a)/(b-a) } else { 0.0 }, 4)])
    }
    pub fn station(&self, id: &str) -> Result<usize> {
        match id {
            "@front" => Ok(self.stations.len() - 1),
            "@rear" => Ok(0),
            _ => self.index.get(id).copied().ok_or_else(|| anyhow!("unknown spine station {id}")),
        }
    }
    pub fn tangent(&self, i: usize) -> V3 {
        let n = self.stations.len();
        let a = self.stations[i.saturating_sub(1)].p();
        let b = self.stations[(i + 1).min(n - 1)].p();
        norm(sub(b, a))
    }
    pub fn frame_at(&self, bind: &Value) -> Result<Frame> { Ok(self.frame_at_arc(self.bind_arc(bind)?)) }
    pub fn mount_point(&self, mount: &Value, side: f64) -> Result<MountPoint> {
        let f = self.frame_at(mount.get("bind").unwrap_or(&Value::Null))?;
        let (theta, depth) = (json::f(mount, "theta", 0.0), json::f(mount, "depth", 0.0));
        // The side sign mirrors the transported lateral axis, never world X.
        let (lat, up) = f.contour_point(theta, depth, side).unwrap_or_else(|| crate::curve::section_point(&f.section, theta, depth, side));
        let off = add(scale(f.lateral, lat), scale(f.up, up));
        Ok(MountPoint { point: add(f.center, off), frame: f })
    }
    /// Arc-length parameter of the closest point on the curve.
    pub fn project(&self, p: V3) -> f64 { self.curve.project(p) }
    pub fn arc_of(&self, id: &str) -> Result<f64> { Ok(self.arc[self.station(id)?]) }
}

#[cfg(test)]
mod retired_tip_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn retired_tip_precedes_obsolete_param_numeric_validation() {
        for part in ["cap", "hoof", "foot", "pad", "claw", "bird_foot", "paw_digitigrade"] {
            let bad = Recipe::from_value(json!({
                "format": FORMAT, "body": {"part": "radial_body"},
                "limbs": [
                    {"uid": "first", "tip": null},
                    {"uid": "second", "tip": {"part": part, "params": {"size": "obsolete"}}}
                ]
            })).unwrap_err();
            let d = bad.downcast_ref::<Diagnostic>().expect("precise recipe diagnostic");
            assert_eq!(d.code, "recipe.retiredTip");
            assert_eq!(d.path, "/limbs/1/tip/part");
            assert!(d.message.contains(part), "{d}");
            assert_eq!(d.fix, "author the tip with `prims`");
        }
    }

    #[test]
    fn omitted_null_and_authored_primitive_tips_remain_readable() {
        Recipe::from_value(json!({
            "format": FORMAT, "body": {"part": "radial_body"},
            "limbs": [
                {"uid": "omitted"},
                {"uid": "null", "tip": null},
                {"uid": "authored", "tip": {"part": "prims", "forward": null,
                    "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [1, 1, 1]}]}}}
            ]
        })).unwrap();
    }
}
