//! `soft`: skin that gives way where another part presses it, such as a belly
//! under a flipper or a flank under a folded leg.
//!
//! ```json
//! "soft": {"belly": {"by": ["fin"], "depth": 0.05}}
//! ```
//!
//! Here is only what doesn't change in a clip: which skin gives, how far and which way.
//! `gb_motion::soft` works out how a finished clip presses it, and gives the clip a few
//! shapes that show it: `soft_NAME_1` and on.
use crate::asset::Asset;
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::Mask;
use gb_core::{bvh::Bvh, json, math::*};
use rayon::prelude::*;
use serde_json::{json, Value};

use gb_core::field_fact::{keys, FieldFact, FieldGroup};

const FIELDS: [FieldFact; 17] = [
    FieldFact::with_example("by", "Required nonempty string array of pressing region/part names; an unsuffixed uid includes both sides. Those regions are excluded from the soft skin.", "[\"fin\"]"),
    FieldFact::new("depth", "Required maximum compression, recipe units 1e-6..10; local limit is min(depth,0.4*smoothed thickness) times mask weight. Depth above 0.4 of the 90th percentile thickness at mask weight >0.3 is refused (soft.tooDeep)."),
    FieldFact::new("mask", "Optional spatial mask; default {region:body}. Must cover at least three core clay vertices outside the pressing regions."),
    FieldFact::new("frame", "Optional joint/station/socket anchor for local coordinates. Omitted means origin zero and world axes; pair reflects local X on right."),
    FieldFact::new("radius", "Fallback mask radius, recipe units 1e-6..10; default 2 voxels."),
    FieldFact::new("falloff", "Mask fade distance, recipe units 1e-6..10; default max(6 voxels,2*depth)."),
    FieldFact::new("protect", "Optional protected zones; firm zones from all soft areas apply to every soft area."),
    FieldFact::new("edge", "Dent margin, recipe units 1e-6..10 and >=0.75*depth. Default 3*depth, limited by measured thickness to max(0.4*thickness,1.5*depth) if available."),
    FieldFact::new("spread", "Outward skin spread, recipe units 1e-6..10; default twice resolved edge."),
    FieldFact::new("bulge", "Unitless outward displacement fraction, 0..1; default 1."),
    FieldFact::new("ease", "Seconds before contact dent may begin, 0..1; default 0.07. Cannot supply with viscosityPaS."),
    FieldFact::new("release", "Seconds for most dent to fill again, 0..10; default 0.1. Cannot supply with viscosityPaS."),
    FieldFact::new("shapes", "Maximum baked morph shapes over built clips, numeric 1..128 cast to integer; default 24."),
    FieldFact::new("pair", "Literal true resolves paired _L/_R copies with mirrored frame; otherwise one."),
    FieldFact::new("note", "Optional metadata, unused."),
    FieldFact::new("physical", "Optional prescribed-pressure compression material, not measured-force simulation. Local physical layer limits combine with geometric limits."),
    FieldFact::new("materials", "Optional named map of local static prescribed-pressure material layers. Names nonempty letters/digits/_. Incompatible with homogeneous viscosity if nonempty."),
];
pub const KEYS: [&str; 17] = keys(&FIELDS);
const PHYSICAL_FIELDS: [FieldFact; 6] = [
    FieldFact::new("preset", "rigid (modulus 1e9 Pa,maxStrain .001), soft (1e5,.3), elastic (1e6,.15), custom requires modulusPa. Omitted infers custom only if modulus supplied."),
    FieldFact::new("pressurePa", "Required prescribed compressive pressure in pascals, 0..1e12; not inferred from contact."),
    FieldFact::new("modulusPa", "Compressive modulus in pascals, 1..1e12; defaults from preset, required custom."),
    FieldFact::new("thickness", "Required recipe-unit layer thickness, 1e-9..1e6."),
    FieldFact::new("maxStrain", "Dimensionless cap 0..0.4; default preset or 0.4 custom. Compression limit = thickness*min(pressurePa/modulusPa,maxStrain)."),
    FieldFact::new("viscosityPaS", "Optional 1e-12..1e16 pascal-seconds; causal retardation time viscosityPaS/modulusPa in seconds. Homogeneous area only; excludes explicit ease/release and nonempty local materials."),
];
const LAYER_FIELDS: [FieldFact; 3] = [
    FieldFact::new("mask", "Required shared spatial mask in enclosing area's frame; uses its fallback radius."),
    FieldFact::new("falloff", "Recipe-unit fade, 1e-6..10; defaults to enclosing soft falloff."),
    FieldFact::new("physical", "Required static prescribed-pressure material; viscosityPaS forbidden."),
];
const LOCAL_PHYSICAL_FIELDS: &[FieldFact] = &[
    PHYSICAL_FIELDS[0], PHYSICAL_FIELDS[1], PHYSICAL_FIELDS[2], PHYSICAL_FIELDS[3], PHYSICAL_FIELDS[4],
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("soft", &FIELDS).named(),
        FieldGroup::new("soft.physical", &PHYSICAL_FIELDS),
        FieldGroup::new("soft.materials", &LAYER_FIELDS).named(),
        FieldGroup::new("soft.materials.physical", LOCAL_PHYSICAL_FIELDS)]
}
/// More than this share of the way through to the other side would fold the skin.
const MOST: f64 = 0.4;
#[derive(Clone)]
pub struct Soft {
    /// Optional one-way, prescribed-pressure compression of this masked area.
    pub physical: Option<Physical>,
    /// Local static pressure limits on this contact operation; never separate dents.
    pub materials: Vec<MaterialLayer>,
    /// Its name in the recipe, with the side of a pair.
    pub name: String,
    /// The name without the side.
    pub id: String,
    /// The regions that press it.
    pub by: Vec<u32>,
    pub mask: Mask,
    pub falloff: f64,
    pub firm: Vec<(Mask, f64)>,
    pub depth: f64,
    /// How far beyond what presses it the skin is drawn in.
    /// Which of `edge` and `spread` the recipe gives. The others are sized to the body.
    pub given: [bool; 2],
    pub edge: f64,
    /// How far what is pressed in may move along the skin.
    pub spread: f64,
    /// How much of it comes out beside.
    pub bulge: f64,
    /// Seconds before it is touched that a dent may begin.
    pub ease: f64,
    /// The most shapes it may have, over all clips built together.
    pub shapes: usize,
    /// Seconds in which most of a dent fills again.
    pub release: f64,
    /// Its places on the finished skin.
    pub skin: std::sync::Arc<Vec<Place>>,
    /// For each vertex past the clay, the clay's own that it goes with.
    pub carried: std::sync::Arc<Vec<Option<usize>>>,
}

#[derive(Clone)]
pub struct MaterialLayer {
    pub name: String,
    pub mask: Mask,
    pub falloff: f64,
    pub physical: Physical,
}

/// A vertex of soft skin.
pub struct Place {
    /// A material is assigned here, including in an overlapping geometric area.
    pub material: bool,
    /// The material actually reduced the geometric allowance at this point.
    pub limited: bool,
    pub vertex: usize,
    /// Which way it goes out, at rest and without the small bumps.
    pub out: V3,
    /// The furthest it can be pressed in, and can swell.
    pub deep: f64,
    pub swell: f64,
    /// The skin around it that is its own.
    pub area: f64,
    /// The places that share an edge with it.
    pub near: Vec<u32>,
}

/// A simple linear compressive layer loaded by a prescribed normal pressure.
/// The pressure is an input, NOT derived from intersecting skin or measured forces.
/// Thickness uses recipe length units (the exported thickness is thickness * metresPerUnit).
#[derive(Clone, Debug)]
pub struct Physical {
    pub preset: String,
    pub pressure_pa: f64,
    pub modulus_pa: f64,
    pub thickness: f64,
    pub max_strain: f64,
    /// A causal pressure response instead of the geometric ease/release, in Pa seconds.
    pub viscosity_pa_s: Option<f64>,
}

impl Physical {
    fn read(v: &Value, root: &str, name: &str) -> Result<Self> {
        let bad = |key: &str, what: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", name, format!("{root}{key}"), what.into(), received, allowed);
        if !v.is_object() { return Err(bad("", "physical is an object", Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &keys(&PHYSICAL_FIELDS), root, name, "prescribed-pressure material")?;
        let preset = match v.get("preset") {
            None if v.get("modulusPa").is_some() => "custom",
            Some(p) => p.as_str().unwrap_or(""),
            None => "",
        };
        // Illustrative engineering starting values, not measured biological constants.
        let (modulus, strain) = match preset {
            "rigid" => (1e9, 0.001),
            "soft" => (1e5, 0.3),
            "elastic" => (1e6, 0.15),
            "custom" if v.get("modulusPa").is_some() => (0.0, MOST),
            "custom" => return Err(bad("/modulusPa", "custom material needs a compressive modulus", None, serde_json::json!({"type":"number","minimum":1.0,"maximum":1e12}))),
            _ => return Err(bad("/preset", "unknown physical material", v.get("preset").cloned(), serde_json::json!({"enum":["rigid","soft","elastic","custom"]}))),
        };
        for key in ["pressurePa", "thickness"] {
            if v.get(key).is_none() { return Err(bad(&format!("/{key}"), "physical material needs this field", None, if key == "pressurePa" { serde_json::json!({"type":"number","minimum":0.0,"maximum":1e12}) } else { serde_json::json!({"type":"number","minimum":1e-9,"maximum":1e6}) })); }
        }
        let n = |k, default, lo, hi| number(v, k, root, name, default, lo, hi);
        Ok(Self { preset: preset.into(), pressure_pa: n("pressurePa", 0.0, 0.0, 1e12)?,
            modulus_pa: n("modulusPa", modulus, 1.0, 1e12)?, thickness: n("thickness", 0.0, 1e-9, 1e6)?,
            max_strain: n("maxStrain", strain, 0.0, MOST)?,
            viscosity_pa_s: v.get("viscosityPaS").map(|_| n("viscosityPaS", 0.0, 1e-12, 1e16)).transpose()? })
    }

    pub fn strain(&self) -> f64 { (self.pressure_pa / self.modulus_pa).min(self.max_strain) }
    pub fn limit(&self) -> f64 { self.thickness * self.strain() }
    /// Kelvin–Voigt retardation time; absence keeps the artist's geometric timing.
    pub fn retardation(&self) -> Option<f64> { self.viscosity_pa_s.map(|eta| eta / self.modulus_pa) }
    pub fn report(&self) -> Value {
        let mut row = json!({"model": "prescribed-pressure linear compression (one-way)", "preset": self.preset,
            "pressurePa": self.pressure_pa, "modulusPa": self.modulus_pa,
            "thicknessUnits": self.thickness, "maxStrain": self.max_strain,
            "strain": self.strain(), "compressionLimitUnits": self.limit(),
            "strainLimited": self.pressure_pa / self.modulus_pa > self.max_strain});
        if let Some(eta) = self.viscosity_pa_s {
            row["viscosityPaS"] = json!(eta);
            row["retardationSeconds"] = json!(self.retardation());
            row["timing"] = json!("causal Kelvin–Voigt pressure response with a unilateral geometric contact stop");
        }
        row
    }
}

/// An edge of this share of the depth, or of the most that the body could give, is coarse enough to be smoothed a step at a time.
const STEP: f64 = 0.3;

pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Soft>> {
    let Some(all) = recipe.get("soft") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, message.into(), received, allowed);
    let mut out = vec![];
    for (name, v) in all.as_object().ok_or_else(|| bad("/soft".into(), "soft is an object", Some(all.clone()), serde_json::json!({"type":"object"})))? {
        let root = format!("/soft/{}", gb_core::diagnostic::pointer(name));
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err(bad(root, "its name is letters, digits and _", Some(serde_json::json!(name)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"}))); }
        if !v.is_object() { return Err(bad(root, "each is an object", Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &KEYS, &root, rid, "soft skin")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        if v.get("depth").is_none() { return Err(bad(format!("{root}/depth"), "soft skin needs a depth: how far it can be pressed in", None, serde_json::json!({"type":"number","minimum":1e-6,"maximum":10.0}))); }
        let depth = n("depth", 0.0, 1e-6, 10.0)?;
        let physical = v.get("physical").map(|p| Physical::read(p, &format!("{root}/physical"), name)).transpose()?;
        if physical.as_ref().and_then(Physical::retardation).is_some() {
            for field in ["ease", "release"] {
                if v.get(field).is_some() { return Err(bad(format!("{root}/{field}"), "geometric timing would be applied twice with viscosityPaS",
                    v.get(field).cloned(), serde_json::json!({"not":{}}))); }
            }
        }
        let names: Vec<&str> = v["by"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if names.is_empty() || v["by"].as_array().is_some_and(|a| a.len() != names.len()) { return Err(bad(format!("{root}/by"), "say what presses it", v.get("by").cloned(), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"string"})}))); }
        let mut by = vec![];
        for (i, p) in names.iter().enumerate() {
            let found: Vec<u32> = scene.regions.iter().enumerate().filter(|(_, r)| r == p || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(p)).map(|(k, _)| k as u32).collect();
            if found.is_empty() { return Err(err("recipe.invalidField", rid, format!("{root}/by/{i}"), format!("no part {p:?}"), Some(serde_json::json!(p)), serde_json::json!({"enum":scene.regions}))); }
            by.extend(found);
        }
        let edge = n("edge", 3.0 * depth, 1e-6, 10.0)?;
        if edge < 0.75 * depth { return Err(err("recipe.invalidField", rid, format!("{root}/edge"), format!("an edge of {edge} would fold skin that is pressed in by {depth}"), Some(serde_json::json!(edge)), serde_json::json!({"type":"number","minimum":0.75*depth,"maximum":10.0}))); }
        let spread = n("spread", 2.0 * edge, 1e-6, 10.0)?;
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", (6.0 * scene.voxel).max(2.0 * depth), 1e-6, 10.0)?;
        let firm = protect(scene, v, &root, name)?;
        let whole = json!({"region": "body"});
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            crate::sculpt::paired_frame(v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let mask = mask(scene, v.get("mask").unwrap_or(&whole), &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?;
            let mut materials = vec![];
            if let Some(layers) = v.get("materials") {
                let path = format!("{root}/materials");
                let layers = layers.as_object().ok_or_else(|| bad(path.clone(), "materials is an object of named local pressure limits", Some(layers.clone()), serde_json::json!({"type":"object"})))?;
                if physical.as_ref().and_then(Physical::retardation).is_some() && !layers.is_empty() {
                    return Err(bad(path, "local materials cannot yet share causal timing", v.get("materials").cloned(), serde_json::json!({"type":"object","maxProperties":0})));
                }
                for (layer_name, layer) in layers {
                    let path = format!("{root}/materials/{}", gb_core::diagnostic::pointer(layer_name));
                    if layer_name.is_empty() || !layer_name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        return Err(bad(path, "its name is letters, digits and _", Some(serde_json::json!(layer_name)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"})));
                    }
                    if !layer.is_object() { return Err(bad(path, "each material is an object", Some(layer.clone()), serde_json::json!({"type":"object"}))); }
                    unknown(layer, &keys(&LAYER_FIELDS), &path, name, "local prescribed-pressure material")?;
                    let physical = Physical::read(&layer["physical"], &format!("{path}/physical"), name)?;
                    if physical.retardation().is_some() {
                        return Err(bad(format!("{path}/physical/viscosityPaS"), "local materials cannot yet share causal timing", Some(serde_json::json!(physical.viscosity_pa_s)), serde_json::json!({"not":{}})));
                    }
                    let falloff = number(layer, "falloff", &path, name, falloff, 1e-6, 10.0)?;
                    let local_mask = layer.get("mask").ok_or_else(|| bad(format!("{path}/mask"), "a local material needs a mask", None, serde_json::json!({"type":"object"})))?;
                    let local_mask = crate::sculpt::mask(scene, local_mask, &f, radius, falloff + 2.0 * scene.voxel, &format!("{path}/mask"), name, suffix)?;
                    materials.push(MaterialLayer { name: layer_name.clone(), physical, mask: local_mask, falloff });
                }
                materials.sort_by(|a, b| a.name.cmp(&b.name));
            }
            out.push(Soft { physical: physical.clone(), materials, name: format!("{name}{suffix}"), id: name.clone(), by: by.clone(), mask, falloff, firm: firm.clone(), depth, given: ["edge", "spread"].map(|k| !v[k].is_null()), edge, spread,
                bulge: n("bulge", 1.0, 0.0, 1.0)?, release: n("release", 0.1, 0.0, 10.0)?, ease: n("ease", 0.07, 0.0, 1.0)?, shapes: n("shapes", 24.0, 1.0, 128.0)? as usize, skin: Default::default(), carried: Default::default() });
        }
    }
    // Skin over bone is firm whoever presses it.
    let firm: Vec<_> = out.iter().flat_map(|s: &Soft| s.firm.clone()).collect();
    for s in &mut out { s.firm = firm.clone(); }
    Ok(out)
}

/// Find the places of each on the finished skin, after any cage.
pub(crate) fn apply(asset: &mut Asset) -> Result<()> {
    let mut constraints = vec![];
    for i in 0..asset.layout.soft.len() {
        if let Some(s) = asset.layout.shapes.iter().find(|s| s.name.starts_with("soft_")) {
            return Err(err("recipe.invalidField", &s.name, format!("/shapes/{}", s.name), "names that start with soft_ belong to soft skin".into(), Some(serde_json::json!(s.name)), serde_json::json!({"type":"string","not":{"pattern":"^soft_"}})));
        }
        let mut soft = asset.layout.soft[i].clone();
        size(asset, &mut soft);
        let (skin, carried, row, limits) = places(asset, &soft)?;
        constraints.extend(limits);
        asset.layout.soft[i] = soft;
        asset.layout.soft[i].skin = skin.into();
        asset.layout.soft[i].carried = carried.into();
        if asset.report["soft"].is_null() { asset.report["soft"] = json!([]); }
        asset.report["soft"].as_array_mut().unwrap().push(row);
    }
    if !constraints.is_empty() { constrain(asset, &constraints); }
    Ok(())
}

/// Overlapping contact areas ordinarily share the largest geometric allowance. Where a
/// pressure material is explicitly assigned, all of them respect its limit. At the
/// edge of its mask, fade from that limit to the geometric allowance. The most
/// restrictive blended limit wins, independent of the order assignments are written.
fn constrain(asset: &mut Asset, limits: &[(usize, f64, f64)]) {
    use std::collections::HashMap;
    let mut maximum: HashMap<usize, [f64; 2]> = HashMap::new();
    for p in asset.layout.soft.iter().flat_map(|s| s.skin.iter()) {
        let m = maximum.entry(p.vertex).or_default();
        *m = [m[0].max(p.deep), m[1].max(p.swell)];
    }
    let mut caps: HashMap<usize, [f64; 2]> = HashMap::new();
    for &(v, share, compression) in limits {
        let baseline = maximum[&v];
        let limit = baseline.map(|d| d + share * (compression.min(d) - d));
        let c = caps.entry(v).or_insert(baseline);
        *c = [c[0].min(limit[0]), c[1].min(limit[1])];
    }
    for (i, s) in asset.layout.soft.iter_mut().enumerate() {
        // All these vectors were freshly allocated above, not the input mesh's.
        let skin = std::sync::Arc::get_mut(&mut s.skin).expect("newly resolved soft skin");
        for p in skin.iter_mut() {
            if let Some(c) = caps.get(&p.vertex) {
                let baseline = maximum[&p.vertex];
                p.material |= p.deep > 0.0 || p.swell > 0.0;
                p.limited |= (p.deep > 0.0 || p.swell > 0.0) && (c[0] < baseline[0] || c[1] < baseline[1]);
                p.deep = p.deep.min(c[0]);
                p.swell = p.swell.min(c[1]);
            }
        }
        let row = &mut asset.report["soft"][i];
        row["vertices"] = json!(skin.iter().filter(|p| p.deep > 0.0).count());
        if let Some(physical) = &s.physical {
            row["physical"] = physical.report();
            row["physical"]["resolvedMaxInUnits"] = json!(skin.iter().map(|p| p.deep).fold(0.0, f64::max));
        }
    }
}

/// A deep dent in a small body would draw in all of it, so by default it goes no wider than a
/// share of how thick the body is.
fn size(asset: &Asset, soft: &mut Soft) {
    if let (false, Some(t)) = (soft.given[0], thick(asset, soft)) { soft.edge = soft.edge.min((MOST * t).max(1.5 * soft.depth)); }
    if !soft.given[1] { soft.spread = 2.0 * soft.edge; }
}

/// How far it is through to the other side of the body, at the middle one of many places.
fn thick(asset: &Asset, soft: &Soft) -> Option<f64> {
    let clay = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
    let faces: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay).flatten().copied().collect();
    let tree = Bvh::new(&asset.positions[..3 * clay], &faces);
    let step = (clay / 4096).max(1);
    let mut thick: Vec<f64> = (0..clay).into_par_iter().step_by(step).filter(|&v| !soft.by.contains(&asset.region[v]) && crate::pads::share(asset, v, &soft.mask, soft.falloff, 0.0, &soft.firm) > 0.3).filter_map(|v| {
        let [at, n] = [&asset.positions, &asset.normals].map(|x| [0, 1, 2].map(|k| x[3 * v + k] as f64));
        tree.raycast(add(at, scale(n, -0.05 * soft.depth)), scale(n, -1.0), 0.0, f64::INFINITY).map(|h| h.t)
    }).collect();
    thick.sort_by(f64::total_cmp);
    thick.get(thick.len() / 2).copied()
}

fn places(asset: &Asset, soft: &Soft) -> Result<(Vec<Place>, Vec<Option<usize>>, Value, Vec<(usize, f64, f64)>)> {
    let n = asset.vertex_count();
    let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
    let path = format!("/soft/{}", soft.id);
    let clay = asset.mesh_start.first().copied().unwrap_or(n);
    // What presses it isn't part of it, even where the mask covers both.
    let own = |v: usize| !soft.by.contains(&asset.region[v]);
    let share = |v: usize, more: f64| if own(v) { crate::pads::share(asset, v, &soft.mask, soft.falloff, more, &soft.firm) } else { 0.0 };
    // It may swell a little further out than it can be pressed.
    let (on, swells): (Vec<f64>, Vec<f64>) = (0..clay).into_par_iter().map(|v| (share(v, 0.0), share(v, 0.5 * soft.spread))).unzip();
    // What is firm gives nothing, but what goes into it has to be told all the same.
    let covers: Vec<bool> = if soft.firm.is_empty() { vec![false; clay] } else { (0..clay).into_par_iter().map(|v| own(v) && crate::pads::share(asset, v, &soft.mask, soft.falloff, 0.0, &[]) > 0.3).collect() };
    let core: Vec<usize> = (0..clay).filter(|&v| on[v] > 0.3).collect();
    if core.len() < 3 { return Err(err("soft.missesSkin", &soft.name, if covers.contains(&true) { format!("{path}/protect") } else { format!("{path}/mask") }, if covers.contains(&true) { "all of its skin is protected" } else { "the mask misses the skin" }.into(), Some(serde_json::json!(core.len())), serde_json::json!({"type":"integer","minimum":3}))); }
    let close = reached(asset, soft, &core);
    let some: Vec<usize> = (0..clay).filter(|&v| (on[v] > 0.0 || swells[v] > 0.0 || covers[v]) && close(at(v))).collect();
    let near = neighbours(asset, clay);
    let mut area = vec![0.0; clay];
    let clay_faces: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay).flatten().copied().collect();
    for f in clay_faces.chunks_exact(3) { let [a, b, c] = [f[0], f[1], f[2]].map(|v| at(v as usize)); let s = len(cross(sub(b, a), sub(c, a))) / 6.0; for v in f { area[*v as usize] += s; } }
    let mut index = vec![u32::MAX; clay];
    for (i, v) in some.iter().enumerate() { index[*v] = i as u32; }
    let mut skin: Vec<Place> = some.iter().map(|&v| Place { material: false, limited: false, vertex: v, out: [0, 1, 2].map(|k| asset.normals[3 * v + k] as f64), deep: 0.0, swell: 0.0, area: area[v], near: near[v].iter().map(|u| index[*u as usize]).filter(|u| *u != u32::MAX).collect() }).collect();
    // Which way is out is smoothed as far over fine clay as over coarse, or a crease in fine
    // clay would send its places every way. `pass` takes four steps for each halving of a cell.
    let coarse = STEP * thick(asset, soft).map_or(soft.depth, |t| soft.depth.min(MOST * t));
    let fine: Vec<u8> = skin.par_iter().map(|p| {
        let step = p.near.iter().map(|u| len(sub(at(some[*u as usize]), at(p.vertex)))).sum::<f64>() / p.near.len().max(1) as f64;
        if step > 0.0 { (coarse / step).log2().round().clamp(0.0, 3.0) as u8 } else { 0 }
    }).collect();
    let mut out: Vec<V3> = skin.iter().map(|p| p.out).collect();
    for _ in 0..8 { crate::detail::pass(&fine, &mut out, |i, x, _| norm(skin[i].near.iter().fold(x[i], |s, u| add(s, x[*u as usize])))); }
    // How far it is to the other side. No more than a share of that can be pressed in.
    let tree = Bvh::new(&asset.positions[..3 * clay], &clay_faces);
    let tiny = 0.05 * soft.depth;
    let far = 2.0 * soft.depth / MOST;
    let mut thick: Vec<f64> = some.par_iter().zip(&out).map(|(v, o)| tree.raycast(add(at(*v), scale(*o, -tiny)), scale(*o, -1.0), 0.0, far).map_or(far, |h| h.t + tiny)).collect();
    let mut sorted: Vec<f64> = some.iter().zip(&thick).filter(|(v, _)| on[**v] > 0.3).map(|x| *x.1).collect();
    sorted.sort_by(f64::total_cmp);
    let thickest = sorted.get(sorted.len() * 9 / 10).copied().unwrap_or(0.0);
    if soft.depth > MOST * thickest {
        return Err(err("soft.tooDeep", &soft.name, format!("{path}/depth"), format!("a depth of {} is most of the way through what is there, which is {thickest:.4} thick", soft.depth), Some(serde_json::json!(soft.depth)), serde_json::json!({"type":"number","maximum":MOST*thickest})));
    }
    for _ in 0..8 { crate::detail::pass(&fine, &mut thick, |i, x, _| skin[i].near.iter().fold(x[i], |s, u| s + x[*u as usize]) / (1 + skin[i].near.len()) as f64); }
    let mut limits = vec![];
    for (i, p) in skin.iter_mut().enumerate() {
        let most = soft.depth.min(MOST * thick[i]);
        (p.out, p.deep, p.swell) = (out[i], most * on[p.vertex], most * swells[p.vertex]);
    }
    // A plate or a scale goes where the clay under it does.
    let under = crate::pads::carried(asset, &some, clay, soft.edge, &|v| own(v));
    let (all, thin) = skin.iter().filter(|p| on[p.vertex] > 0.3).fold((0.0, 0.0), |s, p| (s.0 + p.area, s.1 + if p.deep < 0.95 * soft.depth * on[p.vertex] { p.area } else { 0.0 }));
    let mut row = json!({"name": soft.name, "vertices": skin.iter().filter(|p| p.deep > 0.0).count(), "area": round_dp(all, 4)});
    if thin > 0.01 * all { row["thin"] = json!({"share": round_dp(thin / all, 3), "depth": round_dp(MOST * thick.iter().copied().fold(f64::INFINITY, f64::min), 4)}); }
    if let Some(physical) = &soft.physical {
        let compression = physical.limit();
        for p in &mut skin {
            if on[p.vertex] > 0.0 { limits.push((p.vertex, on[p.vertex], compression)); }
            let (deep, swell) = (p.deep.min(compression * on[p.vertex]), p.swell.min(compression * swells[p.vertex]));
            p.material = p.deep > 0.0 || p.swell > 0.0;
            p.limited = deep < p.deep || swell < p.swell;
            (p.deep, p.swell) = (deep, swell);
        }
        row["physical"] = physical.report();
        row["physical"]["resolvedMaxInUnits"] = json!(skin.iter().map(|p| p.deep).fold(0.0, f64::max));
        row["vertices"] = json!(skin.iter().filter(|p| p.deep > 0.0).count());
    }
    // Resolve local assignments only where this operation can deform. These
    // contribute to the same shared static cap as homogeneous materials. They
    // do not get their own normals, swelling, presses or animation shapes.
    if !soft.materials.is_empty() {
        let mut rows = serde_json::Map::new();
        for layer in &soft.materials {
            let compression = layer.physical.limit();
            let mut covered = 0usize;
            let mut full = 0usize;
            let mut area = 0.0;
            for p in skin.iter().filter(|p| p.deep > 0.0 || p.swell > 0.0) {
                let share = crate::pads::share(asset, p.vertex, &layer.mask, layer.falloff, 0.0, &soft.firm);
                if share <= 0.0 { continue; }
                limits.push((p.vertex, share, compression));
                covered += 1;
                full += usize::from(share >= 1.0 - 1e-9);
                area += share * p.area;
            }
            rows.insert(layer.name.clone(), json!({"physical":layer.physical.report(),"vertices":covered,"fullVertices":full,"weightedArea":round_dp(area,4)}));
        }
        row["materials"] = Value::Object(rows);
    }
    Ok((skin, under, row, limits))
}

/// Whether what presses the skin can get to a place: no further from where it joins than it
/// is long. One that joins it nowhere could come from anywhere.
fn reached(asset: &Asset, soft: &Soft, core: &[usize]) -> impl Fn(V3) -> bool {
    let at = |v: u32| [0, 1, 2].map(|k| asset.positions[3 * v as usize + k] as f64);
    let region = |v: u32| asset.region[v as usize];
    let home: std::collections::BTreeSet<u32> = core.iter().map(|v| asset.region[*v]).collect();
    let limbs: Option<Vec<(V3, f64)>> = soft.by.iter().map(|by| {
        let ring: Vec<V3> = asset.indices.chunks_exact(3).filter(|f| f.iter().any(|v| region(*v) == *by) && f.iter().any(|v| home.contains(&region(*v)))).flatten().map(|v| at(*v)).collect();
        if ring.is_empty() { return None; }
        let middle = scale(ring.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / ring.len() as f64);
        let far = (0..asset.vertex_count() as u32).filter(|v| region(*v) == *by).map(|v| len(sub(at(v), middle))).fold(0.0, f64::max);
        Some((middle, far + soft.edge + soft.spread))
    }).collect();
    move |p| limbs.as_ref().is_none_or(|l| l.iter().any(|(m, far)| len(sub(p, *m)) < *far))
}

/// The vertices that share an edge with each.
fn neighbours(asset: &Asset, clay: usize) -> Vec<Vec<u32>> {
    let mut near = vec![vec![]; clay];
    for f in asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay) {
        for k in 0..3 { let (a, b) = (f[k], f[(k + 1) % 3]); near[a as usize].push(b); near[b as usize].push(a); }
    }
    for n in &mut near { n.sort_unstable(); n.dedup(); }
    near
}

#[cfg(test)]
mod physical_tests {
    use super::*;
    #[test]
    fn linear_pressure_compression_is_scale_aware_and_bounded() {
        let p = |v: Value| Physical::read(&v, "/soft/test/physical", "test").unwrap();
        let hard = p(json!({"preset":"rigid","pressurePa":20000,"thickness":0.2}));
        let soft = p(json!({"preset":"soft","pressurePa":20000,"thickness":0.2}));
        assert!((soft.limit() - 0.04).abs() < 1e-12);
        assert!((hard.limit() - 0.000004).abs() < 1e-12);
        let twice = p(json!({"preset":"soft","pressurePa":20000,"thickness":0.4}));
        assert!((twice.limit() - 2.0 * soft.limit()).abs() < 1e-12);
        let unloaded = p(json!({"preset":"soft","pressurePa":0,"thickness":0.2}));
        assert_eq!(unloaded.limit(), 0.0);
        let capped = p(json!({"modulusPa":100000,"pressurePa":200000,"thickness":0.2,"maxStrain":0.1}));
        assert!((capped.limit() - 0.02).abs() < 1e-12);
        assert_eq!(capped.report()["strainLimited"], true);
        let override_preset = p(json!({"preset":"rigid","modulusPa":100000,"pressurePa":20000,"thickness":0.2,"maxStrain":0.3}));
        assert_eq!(override_preset.limit(), soft.limit());
        let viscous = p(json!({"preset":"soft","pressurePa":20000,"thickness":0.2,"viscosityPaS":20000}));
        assert_eq!(viscous.retardation(), Some(0.2));
        assert_eq!(soft.retardation(), None);
        assert_eq!(viscous.report()["viscosityPaS"], 20000.0);
    }
    #[test]
    fn rejects_ambiguous_or_nonphysical_inputs() {
        for (v, field) in [
            (json!(null), "/physical"),
            (json!({"preset":"flesh","pressurePa":10,"thickness":1}), "/preset"),
            (json!({"preset":"soft","thickness":1}), "/pressurePa"),
            (json!({"preset":"soft","pressurePa":10}), "/thickness"),
            (json!({"preset":"custom","pressurePa":10,"thickness":1}), "/modulusPa"),
            (json!({"modulusPa":0,"pressurePa":10,"thickness":1}), "/modulusPa"),
            (json!({"preset":"soft","pressurePa":-1,"thickness":1}), "/pressurePa"),
            (json!({"preset":"soft","pressurePa":10,"thickness":0}), "/thickness"),
            (json!({"preset":"soft","pressurePa":10,"thickness":1,"maxStrain":0.8}), "/maxStrain"),
            (json!({"preset":"soft","pressurePa":10,"thickness":1,"presssure":1}), "/presssure"),
            (json!({"preset":"soft","pressurePa":10,"thickness":1,"viscosityPaS":0}), "/viscosityPaS"),
            (json!({"preset":"soft","pressurePa":10,"thickness":1,"viscosityPaS":-1}), "/viscosityPaS"),
            (json!({"preset":"soft","pressurePa":10,"thickness":1,"viscosityPaS":null}), "/viscosityPaS")
        ] {
            let error = Physical::read(&v, "/soft/test/physical", "test").unwrap_err();
            let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            let path=if field=="/physical" {"/soft/test/physical".into()} else {format!("/soft/test/physical{field}")};
            assert_eq!(d.path,path);
            if field=="/presssure" {
                assert_eq!(d.code,"recipe.unknownField");
                assert_eq!(d.received,Some(json!("presssure")));
                assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("pressurePa")));
            } else {
                assert_eq!(d.code,"recipe.invalidField");
                assert_eq!(d.received,if field=="/physical" {Some(v.clone())} else {v.pointer(field).cloned()});
                assert!(d.allowed.is_object());
            }
        }
    }
}
