//! Detail material: color, roughness, AO receiving strength and fine bumps for the finished model,
//! baked into the game textures and nowhere else.
//!
//! ```json
//! "material": {
//!   "hide":  {"color": [0.35, 0.4, 0.2], "roughness": 0.6, "pattern": "scales", "size": 0.03},
//!   "belly": {"color": [0.8, 0.75, 0.6], "frame": {"station": "mid"}, "mask": {"sphere": [0, -0.2, 0]}, "radius": 0.1, "falloff": 0.08}
//! }
//! ```
//!
//! Each entry is a layer over the ones before it. `gb_game::material` bakes them.
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::{weight, Mask};
use gb_core::{field_fact::{keys, FieldFact, FieldGroup}, json, math::*};
use serde_json::Value;

const MATERIAL_FIELDS: [FieldFact; 19] = [
    FieldFact::with_example("on", "Region name or array; unsuffixed name also selects matching _L/_R regions. Unknown names refused. Omitted or [] covers every region.", r#""body""#),
    FieldFact::with_example("frame", "Optional joint, station or socket frame for mask coordinates; no surface frame. Omitted: recipe axes. Requires mask.", r#"{"station":"b"}"#),
    FieldFact::with_example("mask", "Optional shared sculpt mask; omitted covers entire selected region. Material mask falloff uses this layer's falloff, with 2 extra voxels for region-field bounds. See sculpt.ops.mask.", r#"{"sphere":[0,0,0]}"#),
    FieldFact::with_example("protect", "Optional array of protected zones using shared sculpt.protect fields; reduces coverage by each zone's weight.", r#"[{"mask":{"sphere":[0,0,0]},"radius":0.1}]"#),
    FieldFact::with_example("radius", "Fallback mask radius in recipe units. Default 2 voxels, explicit range 1e-6..10. Requires mask.", r#"0.1"#),
    FieldFact::with_example("falloff", "Mask edge falloff in recipe units. Default 4 voxels, explicit range 1e-6..10. Requires mask.", r#"0.04"#),
    FieldFact::with_example("pair", "Literal true evaluates mask twice with _L and _R frames; union coverage uses the larger weight. Default false; requires mask. Does not duplicate/split layer.", r#"true"#),
    FieldFact::with_example("color", "Optional exactly three finite sRGB numbers in [0,1]. Omitted keeps lower/base color. Converted to linear color for blending; baked to basecolor texture.", r#"[0.35,0.4,0.2]"#),
    FieldFact::with_example("roughness", "Optional finite [0,1]; blends baked roughness toward this value. Omitted leaves lower layers/base roughness unchanged; no layer-local metallic field.", r#"0.6"#),
    FieldFact::with_example("aoStrength", "Optional finite [0,1] multiplier of received baked occlusion. 0 makes the layer receive none; 1 restores original AO. Omitted keeps the lower layer. Does not change AO rays or casting geometry.", r#"0"#),
    FieldFact::with_example("vary", "Tiled patterns only; per-tile brightness variation [0,1]. Default 0.05 wrinkles, 0.15 scales/fur.", r#"0.1"#),
    FieldFact::with_example("pattern", "Optional plain, scales, fur or wrinkles. Omitted tints without replacing lower bump pattern; requires color, roughness or aoStrength. Explicit plain removes lower pattern. Tiled types require size and bake normal/brightness detail, not geometry.", r#""scales""#),
    FieldFact::with_example("size", "Required width of one tile (scales, fur, wrinkles only), recipe units. Finite 0.0001..10; omitted rejected for tiled pattern. Measured texelsAcross below 4 warns that baked detail is too fine.", r#"0.03"#),
    FieldFact::with_example("length", "Tile length in recipe units, tiled patterns only. Explicit 0.0001..10 and length/size 0.25..20. Default size*1.2 scales, size*6 fur, size wrinkles.", r#"0.04"#),
    FieldFact::with_example("depth", "Tiled-pattern bump height in recipe units, not mesh displacement. Explicit [0,1]. Default size*0.2 scales, size*0.4 fur, size*0.12 wrinkles.", r#"0.006"#),
    FieldFact::with_example("flow", "Tiled patterns only: finite nonzero [x,y,z] direction (length >=1e-9) projected along the surface. Default bone/skin flow follows nose-to-tail on trunk, outward on limbs and own-bone parts.", r#"[0,0,-1]"#),
    FieldFact::with_example("strength", "Layer coverage multiplier [0,1], default 1. Multiplies region/mask/patch/protect coverage, not baked geometry.", r#"0.75"#),
    FieldFact::with_example("patches", "Optional object breaking coverage into uneven seeded patches; required size; can be used on tint, plain or tiled layers.", r#"{"size":0.2,"share":0.4}"#),
    FieldFact::with_example("note", "Accepted metadata; no baked material effect.", r#""coat note""#),
];
const PATTERN_FIELDS: [FieldFact; 4] = [
    FieldFact::new("plain", "Smooth coverage: overwrites the underlying normal/detail pattern but preserves unspecified color, roughness and AO."),
    FieldFact::new("scales", "Tiled scale ridges in baked normal and brightness maps."),
    FieldFact::new("fur", "Tiled elongated tuft texture in baked normal and brightness maps."),
    FieldFact::new("wrinkles", "Irregular skin plates separated by creases in baked normal and brightness maps."),
];
const PATCH_FIELDS: [FieldFact; 6] = [
    FieldFact::with_example("size", "Required patch width in recipe units; finite 0.0001..100.", r#"0.2"#),
    FieldFact::with_example("share", "Desired fraction of the layer's weighted surface area [0.02,0.98]; default 0.5. Fits noise threshold to actual layer skin.", r#"0.4"#),
    FieldFact::with_example("edge", "Dimensionless softness of noise threshold [0,1], default 0.4. Internal width max(0.35*edge,1e-6).", r#"0.4"#),
    FieldFact::with_example("along", "Nonzero finite [x,y,z], length >1e-9, normalized. Default [0,-1,0]; patch elongation direction.", r#"[0,-1,0]"#),
    FieldFact::with_example("length", "Patch extent along direction in recipe units; finite 0.0001..100. Default size.", r#"0.3"#),
    FieldFact::with_example("seed", "Unsigned whole number (u64), default 0; controls repeatable noise.", r#"1"#),
];

pub const KEYS: [&str; 19] = keys(&MATERIAL_FIELDS);
pub const PATTERNS: [&str; 4] = keys(&PATTERN_FIELDS);
const PATCH_KEYS: [&str; 6] = keys(&PATCH_FIELDS);

/// Material layers are a named ordered map; the layer name is not a schema key.
pub fn field_groups() -> Vec<FieldGroup> {
    vec![
        FieldGroup::new("material", &MATERIAL_FIELDS).named(),
        FieldGroup::new("material.pattern", &PATTERN_FIELDS),
        FieldGroup::new("material.patches", &PATCH_FIELDS),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Colors what is there, over whatever pattern it has.
    Tint,
    /// Smooth: covers the patterns below.
    Plain, Scales, Fur,
    /// Irregular plates of skin with creases crossing between them.
    Wrinkles,
}

impl Pattern { pub fn tiled(self) -> bool { matches!(self, Pattern::Scales | Pattern::Fur | Pattern::Wrinkles) } }

/// Breaks a layer up, so that it shows in uneven patches that never repeat.
#[derive(Clone)]
pub struct Patches {
    size: f64,
    /// Which way they are drawn out, and to what length.
    along: V3,
    length: f64,
    /// Where the noise has to be for the layer to show, and how soft the edge is.
    level: f64,
    edge: f64,
    seed: u64,
    share: f64,
}

impl Patches {
    fn noise(q: V3, seed: u64) -> f64 {
        let n = |k: f64, s: u64| gb_clay::sculpt::noise(scale(q, k), seed.wrapping_mul(31).wrapping_add(s));
        0.65 * n(1.0, 1) + 0.25 * n(2.3, 2) + 0.1 * n(5.1, 3)
    }

    /// `share` is how much of the skin they cover. The level is a guess until `fit`.
    fn new(size: f64, along: V3, length: f64, share: f64, edge: f64, seed: u64) -> Self {
        // The level that this share of the noise is above.
        let mut all: Vec<f64> = (0..4096).map(|i| Self::noise([0.37 * (i % 16) as f64, 0.41 * (i / 16 % 16) as f64, 0.43 * (i / 256) as f64], seed)).collect();
        all.sort_by(f64::total_cmp);
        let level = all[((1.0 - share) * 4095.0).round() as usize];
        Patches { size, along, length, level, edge: (0.35 * edge).max(1e-6), seed, share }
    }

    fn place(&self, p: V3) -> V3 {
        let on = dot(p, self.along);
        add(scale(sub(p, scale(self.along, on)), 1.0 / self.size), scale(self.along, on / self.length))
    }

    /// Set the level from the layer's own skin, given as places and their areas.
    /// Otherwise a few large patches could miss a small area or swallow it.
    pub fn fit(&mut self, skin: &[(V3, f64)]) {
        let mut all: Vec<(f64, f64)> = skin.iter().map(|(p, area)| (Self::noise(self.place(*p), self.seed), *area)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut left = self.share * all.iter().map(|x| x.1).sum::<f64>();
        for (n, area) in all { left -= area; if left <= 0.0 { self.level = n; return; } }
    }

    /// How much shows at a place, 0 to 1.
    fn at(&self, p: V3) -> f64 {
        let x = ((Self::noise(self.place(p), self.seed) - self.level) / self.edge + 0.5).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
}

#[derive(Clone)]
pub struct Cover {
    pub name: String,
    /// Source regions it lies on. Empty means all of them.
    pub on: Vec<String>,
    /// Where it lies: anywhere in one of these. Empty means everywhere.
    pub masks: Vec<Mask>,
    pub falloff: f64,
    pub protect: Vec<(Mask, f64)>,
    pub strength: f64,
    /// sRGB, 0 to 1.
    pub color: Option<V3>,
    pub roughness: Option<f64>,
    /// Receiving strength of baked ambient occlusion; None keeps the layer below.
    pub ao_strength: Option<f64>,
    /// How much one tile's brightness differs from the next.
    pub vary: f64,
    pub pattern: Pattern,
    /// A tile's width and length, and how far it stands out, in recipe units.
    pub size: f64,
    pub length: f64,
    pub depth: f64,
    /// Which way tiles lie, instead of tailward along the body and outward along limbs.
    pub flow: Option<V3>,
    pub patches: Option<Patches>,
}

impl Cover {
    /// How much of the layer shows at a point of the recipe's space, 0 to 1.
    pub fn weight(&self, p: V3, region: &str) -> f64 {
        if !self.on.is_empty() && !self.on.iter().any(|n| n == region) { return 0.0; }
        let at = if self.masks.is_empty() { 1.0 } else { self.masks.iter().map(|m| weight(m.distance(p), self.falloff)).fold(0.0, f64::max) };
        let at = if at > 0.0 { at * self.patches.as_ref().map_or(1.0, |b| b.at(p)) } else { at };
        self.protect.iter().fold(self.strength * at, |x, (zone, edge)| if x > 0.0 { x * (1.0 - weight(zone.distance(p), *edge)) } else { 0.0 })
    }
}

pub fn covers(recipe: &Value, scene: &Scene) -> Result<Vec<Cover>> {
    let mut out = vec![];
    let Some(all) = recipe.get("material") else { return Ok(out) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, message, received, allowed);
    let all = all.as_object().ok_or_else(|| bad("/material".into(), "material is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))?;
    for (name, v) in all {
        let root = format!("/material/{}", gb_core::diagnostic::pointer(name));
        if !v.is_object() { return Err(bad(root, "a material layer is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &KEYS, &root, rid, "a material layer")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        let pattern = match v.get("pattern") {
            None => Pattern::Tint,
            Some(value) => match value.as_str().and_then(|name| PATTERNS.iter().position(|p| *p == name)) {
                Some(i) => [Pattern::Plain, Pattern::Scales, Pattern::Fur, Pattern::Wrinkles][i],
                None => return Err(bad(format!("{root}/pattern"), format!("no pattern {}", v["pattern"]), v.get("pattern").cloned(), serde_json::json!({"enum":PATTERNS}))),
            },
        };
        if !pattern.tiled() {
            if let Some(k) = ["size", "length", "depth", "flow", "vary"].iter().find(|k| v.get(**k).is_some()) {
                return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without tiles"), v.get(*k).cloned(), serde_json::json!({"not":{}})));
            }
            if pattern == Pattern::Tint && v.get("color").is_none() && v.get("roughness").is_none() && v.get("aoStrength").is_none() { return Err(bad(root, "this layer changes nothing".into(), Some(v.clone()), serde_json::json!({"description":"tint layer has color, roughness or aoStrength"}))); }
        } else if v.get("size").is_none() {
            return Err(bad(format!("{root}/size"), "a pattern needs a size".into(), None, serde_json::json!({"type":"number","minimum":1e-4,"maximum":10.0})));
        }
        let size = n("size", 0.0, 1e-4, 10.0)?;
        let length = n("length", size * match pattern { Pattern::Fur => 6.0, Pattern::Wrinkles => 1.0, _ => 1.2 }, 1e-4, 10.0)?;
        if pattern.tiled() && !(0.25..=20.0).contains(&(length / size)) { return Err(bad(format!("{root}/length"), format!("a length of {length} does not suit a size of {size}"), Some(serde_json::json!(length)), serde_json::json!({"type":"number","minimum":0.25*size,"maximum":20.0*size}))); }
        let depth = n("depth", size * match pattern { Pattern::Fur => 0.4, Pattern::Wrinkles => 0.12, _ => 0.2 }, 0.0, 1.0)?;
        let triple = |key: &str| -> Result<Option<V3>> {
            v.get(key).map(|x| json::v3(x).filter(|p| x.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|c| c.is_finite()))
                .ok_or_else(|| bad(format!("{root}/{key}"), format!("{key} must be three numbers, got {x}"), Some(x.clone()), crate::sculpt::vector_schema(3)))).transpose()
        };
        let color = triple("color")?;
        if color.is_some_and(|c| c.iter().any(|x| !(0.0..=1.0).contains(x))) { return Err(bad(format!("{root}/color"), "a color's red, green and blue go from 0 to 1".into(), v.get("color").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":serde_json::json!({"type":"number","minimum":0.0,"maximum":1.0})}))); }
        let flow = triple("flow")?;
        if flow.is_some_and(|f| len(f) < 1e-9) { return Err(bad(format!("{root}/flow"), "flow has no direction".into(), v.get("flow").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"}))); }
        let patches = match v.get("patches") {
            None => None,
            Some(b) => {
                let at = format!("{root}/patches");
                if !b.is_object() { return Err(bad(at, "patches is an object".into(), Some(b.clone()), serde_json::json!({"type":"object"}))); }
                unknown(b, &PATCH_KEYS, &at, rid, "a layer's patches")?;
                if b.get("size").is_none() { return Err(bad(format!("{at}/size"), "patches need a size".into(), None, serde_json::json!({"type":"number","minimum":1e-4,"maximum":100.0}))); }
                let n = |key: &str, default: f64, lo: f64, hi: f64| number(b, key, &at, name, default, lo, hi);
                let size = n("size", 0.0, 1e-4, 100.0)?;
                let along = match b.get("along") { None => [0.0, -1.0, 0.0], Some(x) => json::v3(x).filter(|d| x.as_array().is_some_and(|a| a.len() == 3) && d.iter().all(|c| c.is_finite()) && len(*d) > 1e-9)
                    .ok_or_else(|| bad(format!("{at}/along"), format!("along is a direction, got {x}"), Some(x.clone()), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"})))? };
                let seed = b.get("seed").map_or(Ok(0), |s| s.as_u64().ok_or_else(|| bad(format!("{at}/seed"), "seed is a whole number".into(), Some(s.clone()), serde_json::json!({"type":"integer","minimum":0}))))?;
                Some(Patches::new(size, norm(along), n("length", size, 1e-4, 100.0)?, n("share", 0.5, 0.02, 0.98)?, n("edge", 0.4, 0.0, 1.0)?, seed))
            }
        };
        let mut on = vec![];
        for (i, w) in v.get("on").map(|o| o.as_array().cloned().unwrap_or_else(|| vec![o.clone()])).unwrap_or_default().iter().enumerate() {
            let raw=w;
            let w = w.as_str().unwrap_or("");
            let found: Vec<String> = scene.regions.iter().filter(|r| *r == w || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(w)).cloned().collect();
            if found.is_empty() { return Err(bad(if v["on"].is_array(){format!("{root}/on/{i}")}else{format!("{root}/on")}, format!("no region {w:?}"), Some(raw.clone()), serde_json::json!({"enum":scene.regions}))); }
            on.extend(found);
        }
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", 4.0 * scene.voxel, 1e-6, 10.0)?;
        let mut masks = vec![];
        if let Some(m) = v.get("mask") {
            for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
                crate::sculpt::paired_frame(v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                masks.push(mask(scene, m, &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?);
            }
        } else if let Some(k) = ["frame", "radius", "falloff", "pair"].iter().find(|k| v.get(**k).is_some()) {
            return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without a mask"), v.get(*k).cloned(), serde_json::json!({"not":{}})));
        }
        out.push(Cover { name: name.clone(), on, masks, falloff, protect: protect(scene, v, &root, name)?, strength: n("strength", 1.0, 0.0, 1.0)?, color,
            roughness: v.get("roughness").map(|_| n("roughness", 0.85, 0.0, 1.0)).transpose()?,
            ao_strength: v.get("aoStrength").map(|_| n("aoStrength", 1.0, 0.0, 1.0)).transpose()?, vary: n("vary", if pattern == Pattern::Wrinkles { 0.05 } else { 0.15 }, 0.0, 1.0)?, pattern, size, length, depth, flow, patches });
    }
    Ok(out)
}

#[cfg(test)]
mod field_fact_tests {
    use super::*;
    use gb_core::Recipe;
    use serde_json::json as j;

    fn resolved(layer: Value) -> Result<Vec<Cover>> {
        let recipe = Recipe(j!({
            "format":"globberator.recipe", "name":"material_facts",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"},"clay":{"voxel":0.02},
            "material":{"test":layer}
        }));
        Ok(crate::layout::layout(&recipe)?.material)
    }

    #[test]
    fn layer_facts_and_shared_patch_examples_are_read_by_layout() {
        let mut layer = Value::Object(MATERIAL_FIELDS.iter().map(|f| (
            f.key.to_owned(), serde_json::from_str::<Value>(f.example.unwrap()).unwrap()
        )).collect());
        layer["patches"] = Value::Object(PATCH_FIELDS.iter().map(|f| (
            f.key.to_owned(), serde_json::from_str::<Value>(f.example.unwrap()).unwrap()
        )).collect());
        let rows = resolved(layer.clone()).unwrap();
        assert_eq!(rows.len(),1);
        let c = &rows[0];
        assert_eq!(c.pattern,Pattern::Scales);
        assert_eq!(c.color,Some([0.35,0.4,0.2]));
        assert_eq!(c.roughness,Some(0.6));
        assert_eq!(c.ao_strength,Some(0.0));
        assert_eq!(c.flow,Some([0.,0.,-1.]));
        assert_eq!((c.size,c.length,c.depth,c.vary,c.strength),(0.03,0.04,0.006,0.1,0.75));
        assert_eq!(c.masks.len(),2);
        assert!(!c.protect.is_empty());
        let p = c.patches.as_ref().unwrap();
        assert_eq!((p.size,p.length,p.share,p.seed),(0.2,0.3,0.4,1));
        layer["patches"]["unknown"] = j!(1);
        let e = resolved(layer.clone()).err().unwrap();
        let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.as_ref()),("recipe.unknownField","/material/test/patches/unknown",Some(&j!("unknown"))));
        assert_eq!(d.allowed,j!({"enum":["size","share","edge","along","length","seed"]}));
        layer["patches"].as_object_mut().unwrap().shift_remove("unknown");
        layer["metallic"] = j!(0.5);
        let e = resolved(layer).err().unwrap();
        let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.as_ref()),("recipe.unknownField","/material/test/metallic",Some(&j!("metallic"))));
        assert_eq!(d.allowed,j!({"enum":["on","frame","mask","protect","radius","falloff","pair","color","roughness","aoStrength","vary","pattern","size","length","depth","flow","strength","patches","note"]}));
    }

    #[test]
    fn material_variant_facts_preserve_defaults_and_refusals() {
        for (key, pattern, ratio, depth, vary) in [
            (PATTERNS[1], Pattern::Scales, 1.2, 0.2, 0.15),
            (PATTERNS[2], Pattern::Fur, 6.0, 0.4, 0.15),
            (PATTERNS[3], Pattern::Wrinkles, 1.0, 0.12, 0.05)
        ] {
            let rows=resolved(j!({"pattern":key,"size":0.05})).unwrap();
            let c=&rows[0];
            assert_eq!(c.pattern,pattern);
            assert_eq!((c.length,c.depth,c.vary),(0.05*ratio,0.05*depth,vary));
            assert!(c.color.is_none() && c.roughness.is_none() && c.ao_strength.is_none());
            assert_eq!(c.strength,1.0);
            assert!(resolved(j!({"pattern":key})).is_err());
        }
        assert_eq!(resolved(j!({"pattern":PATTERNS[0]})).unwrap()[0].pattern,Pattern::Plain);
        assert_eq!(resolved(j!({"color":[0,0,0]})).unwrap()[0].pattern,Pattern::Tint);
        for bad in [
            j!({"pattern":"Tint"}), j!({"pattern":null}), j!({"pattern":PATTERNS[0],"vary":0.1}),
            j!({"pattern":PATTERNS[1],"size":0.1,"length":0.01}), j!({"color":[1,0,0],"pair":true}),
            j!({"color":[1,0,0],"patches":{"share":0.5}}), j!({"color":[1,0,0],"patches":{"size":0.1,"seed":-1}})
        ] { assert!(resolved(bad).is_err()); }
    }
}
