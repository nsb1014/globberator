//! Nested block validation for `clay`, `scale`, `sockets`, `body`, `body.params`, `motion`, `skin`,
//! `anatomy`, `expectations` and `rig`. Unknown keys are refused. Dynamic map keys (clip names, bones, limb IDs, track names) stay
//! open. Existing typed readers continue to check variant-specific schemas
//! (ops, finWave, paint, anatomy metrics, diffusion, deformation rules).
use super::pointer;
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, field_fact::{FieldFact, FieldGroup}, json};
use serde_json::Value;

struct NestedUnknown {
    id: String,
    path: String,
    owner: String,
    key: String,
    known: Vec<String>,
}

impl NestedUnknown {
    fn diagnostic(&self) -> Diagnostic {
        Diagnostic::error("recipe.unknownField", &self.id, self.path.clone(), format!("{} has no field {:?}", self.owner, self.key),
            format!("Use one of: {}", self.known.join(", ")))
    }
}

fn collect_fields(out: &mut Vec<NestedUnknown>, v: &Value, path: &str, keys: &[&str]) {
    for key in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !keys.contains(&key.as_str()) {
            out.push(NestedUnknown {
                id: path.into(),
                path: format!("{path}/{}", pointer(key)),
                owner: path.into(),
                key: key.clone(),
                known: keys.iter().map(|s| (*s).to_owned()).collect(),
            });
        }
    }
}

/// What a hanging chain takes, wherever it is written.
const DYNAMICS: [&str; 7] = ["freq", "damping", "inertia", "drag", "stiffen", "maxDeg", "gravity"];

const MOTION_FIELDS: [FieldFact; 9] = [
    FieldFact::with_example("fps", "Samples per second; default 30. Spineless: 1..240 inclusive. Axial: finite positive rate, zero uses default 30. Bakes at least two intervals, at least 64 for looped sliding holds. Clip work capped at 8 million bone samples.", r#"30"#),
    FieldFact::with_example("include", "Array of declared clip names to export. Omitted: all declared clips. Explicit command clip selection overrides this list. An empty list exports none.", r#"["idle"]"#),
    FieldFact::with_example("clips", "Object keyed by arbitrary clip name. Names never choose movement. Each value is authored tracks/ops/rootMotion/drift, a copy, or a blend. Names and declaration grammar are checked even when not selected. Spineless direct clips accept only from, length, loop, ground, rootMotion, tracks, ops and scene: bone rotation/translation and shape tracks; hold, plant and release ops; no rig.glides or rig.layers.", r#"{"still":{"tracks":{}}}"#),
    FieldFact::new("drivers", "Named reusable pose drivers. Refer to a declared driver with a driver:NAME track."),
    FieldFact::with_example("massCenter", "Authored [x,y,z] point in recipe units; omitted: uniform-density mesh volume centroid, falling back to the rig hub for negligible enclosed volume.", r#"[0,0.5,0]"#),
    FieldFact::with_example("trunkFlexibility", "Global trunk-flexibility intent; \"flexible\" enables the support-timing diagnostic. Does not generate trunk transfer or override explicit spine_arch/bend tracks.", r#""flexible""#),
    FieldFact::new("touches", "Array of declared intended contact or clearance relationships for motion review. Does not author motion."),
    FieldFact::new("corrections", "Array of clip-specific post-bake corrections, referencing an id and clip; applied to authored motion."),
    FieldFact::new("dynamics", "Object with tail and appendage global spring parameters. Tunes explicitly enabled chains, does not enable dynamics on its own. Spineless authored clips do not yet solve secondary dynamics."),
];

const CLIP_FIELDS: [FieldFact; 16] = [
    FieldFact::new("drift", "Object keyed by track, adding seeded variation. Axial only; requires explicit positive length. Cannot be combined with copy or blend."),
    FieldFact::with_example("tracks", "Object keyed by control, bone, shape or driver track. Empty object makes a still pose. Spineless uses bone rotation/translation and shape tracks only.", r#"{}"#),
    FieldFact::with_example("from", "String; default and only supported value \"rest\". Clip starts from authored bind pose, never another movement preset.", r#""rest""#),
    FieldFact::with_example("rootMotion", "At least two [seconds,x,y,z,yawDegrees] rows, displacement in recipe units, yaw unwrapped. First row exactly [0,0,0,0,0], strictly increasing times, last time equals clip length within 1e-9 s. Finite f32-representable values; sampled yaw step under 179 degrees. Loop requires final Y within 1e-9 of zero and final yaw a multiple of 360 (within 1e-9 turns); horizontal displacement may be nonzero. Separate local pose and scene journey. Shape-preserving interpolation; one-shot eases at ends, loop inherits seam slopes.", r#"[[0,0,0,0,0],[1,0,0,0.2,0]]"#),
    FieldFact::with_example("loop", "Boolean; direct default false. A direct loop closes local pose; rootMotion may travel across the seam. Copy true override must close source timing; omitted infers closure for a looped source. Blend inherits common source loop intent.", r#"true"#),
    FieldFact::with_example("length", "Positive seconds. Direct default max(latest non-phase track key, ops end/contact time, rootMotion last time, 0.1). With rootMotion last key must equal length. Copy: mutually exclusive with speed/timing. Blend derives duration.", r#"1"#),
    FieldFact::with_example("ground", "Boolean or nonempty ordered disjoint [[start,end],...] in seconds. Each start >=0, strictly before end, each next start strictly after previous end; end <= length + 1e-6. Omitted: plant or settle declares ground; otherwise unspecified. False refuses settle. Does not infer stance; plant/release explicitly mark support.", r#"[[0,0.3],[0.7,1]]"#),
    FieldFact::with_example("ops", "Array of typed operations. Spineless clips support hold, plant and release; plant/release require a declared support with heel and toe contacts.", r#"[]"#),
    FieldFact::with_example("copy", "String naming a declared source clip, including another copy; cycles refused. Uses source baked pose and journey. See motion.clips.copy for variant fields.", r#""idle""#),
    FieldFact::with_example("mirror", "Copy-only boolean, default false. Mirrors the source pose and journey across x=0, remapping paired names; warns for missing, ambiguous or uneven partners.", r#"true"#),
    FieldFact::with_example("speed", "Copy: signed multiplier with absolute value 0.01..100, default 1; negative reverses. Exclusive with length/timing. Blend: positive 0.01..100, default 1, scales blended pace.", r#"0.5"#),
    FieldFact::with_example("timing", "Copy-only [[seconds here,seconds in source],...] retiming rows; exclusive with length/speed. See motion.clips.copy.timing.", r#"[[0,0],[2,1]]"#),
    FieldFact::with_example("blend", "Array of two different directly authored rest clip names. Both source clips must have compatible loop, journey and support intent. See motion.clips.blend for restrictions.", r#"["slow","fast"]"#),
    FieldFact::with_example("weight", "Blend-only required numeric interpolation fraction, 0..1 inclusive (0 first clip, 1 second).", r#"0.5"#),
    FieldFact::with_example("phasePairs", "Blend-only optional array of increasing interior phase pairs; each component in (0,1), maximum 256 pairs, default empty.", r#"[[0.4,0.6]]"#),
    FieldFact::new("scene", "Clip-local scene data for typed scene hold targets. On axial route discarded when no scene hold; spineless requires ops. See motion.clips.scene."),
];

pub(super) fn motion_field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("motion", &MOTION_FIELDS), FieldGroup::new("motion.clips", &CLIP_FIELDS)]
}

fn collect_motion(out: &mut Vec<NestedUnknown>, v: &Value) {
    collect_fields(
        out,
        v,
        "/motion",
        &MOTION_FIELDS.map(|f| f.key),
    );
    collect_fields(out, &v["dynamics"], "/motion/dynamics", &["tail", "appendage"]);
    for k in ["tail", "appendage"] {
        collect_fields(
            out,
            &v["dynamics"][k],
            &format!("/motion/dynamics/{k}"),
            &DYNAMICS,
        );
    }
    for (name, clip) in v["clips"].as_object().into_iter().flatten() {
        let p = format!("/motion/clips/{}", pointer(name));
        collect_fields(
            out,
            clip,
            &p,
            &CLIP_FIELDS.map(|f| f.key),
        );

    }
}

fn collect_unknown(r: &Value) -> Vec<NestedUnknown> {
    let mut out = vec![];
    collect_fields(&mut out, &r["clay"], "/clay", &["voxel", "smoothing", "weightFalloff", "detail", "joinFloor"]);
    collect_fields(&mut out, &r["scale"], "/scale", &["measure", "meters", "metersPerUnit"]);
    for (i, row) in json::arr(r, "sockets").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/sockets/{i}"), &["name", "bone", "at"]);
    }
    let body = &r["body"];
    collect_fields(&mut out, body, "/body", &["part", "params"]);
    let params = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => collect_fields(&mut out, params, "/body/params", &["samples", "caps", "blend"]),
        Some("profile_body") => collect_fields(&mut out, params, "/body/params", &["samples", "profile", "blend"]),
        Some("radial_body") => collect_fields(&mut out, params, "/body/params", &["arms", "armName", "rigid", "shapes", "blend", "tone", "offset", "pitch", "yaw", "roll"]),
        Some(_) => {}
        None => {}
    }
    collect_fields(&mut out, &r["rig"], "/rig", &["spine", "pivots", "links", "glides", "constraints", "constraintGroups", "exportMetadata"]);
    for (i, row) in json::arr(&r["rig"], "spine").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/rig/spine/{i}"), &["station", "name"]);
    }
    collect_fields(&mut out, &r["skin"], "/skin", &["paint", "diffusion", "transfer", "rings"]);
    collect_fields(&mut out, &r["anatomy"], "/anatomy", &["checks"]);
    collect_fields(&mut out, &r["physics"], "/physics", &["density", "parts"]);
    for (i, row) in json::arr(&r["physics"], "parts").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/physics/parts/{i}"), &["on", "density", "mass"]);
    }
    collect_fields(&mut out, &r["expectations"], "/expectations", &["clips", "views", "deformations"]);
    for (i, rule) in json::arr(&r["expectations"], "deformations").iter().enumerate() {
        let path = format!("/expectations/deformations/{i}");
        collect_fields(&mut out, rule, &path, &["clip", "bone", "region", "kind", "limit"]);
        collect_fields(&mut out, &rule["region"], &format!("{path}/region"), &["center", "radius"]);
    }
    collect_fields(&mut out, &r["skin"]["diffusion"], "/skin/diffusion", &["iterations", "strength", "anchor", "regions"]);
    for (i, region) in json::arr(&r["skin"]["diffusion"], "regions").iter().enumerate() {
        collect_fields(&mut out, region, &format!("/skin/diffusion/regions/{i}"), &["bone", "strength", "anchor"]);
    }
    collect_motion(&mut out, &r["motion"]);
    for (i, limb) in json::arr(r, "limbs").iter().enumerate() {
        collect_fields(&mut out, &limb["dynamics"], &format!("/limbs/{i}/dynamics"), &DYNAMICS);
    }
    for (i, part) in json::arr(r, "parts").iter().enumerate() {
        collect_fields(&mut out, &part["params"]["dynamics"], &format!("/parts/{i}/params/dynamics"), &DYNAMICS);
    }
    out
}

pub(super) fn refuse(r: &Value) -> Result<()> {
    if let Some(u) = collect_unknown(r).into_iter().next() {
        return Err(u.diagnostic().into());
    }
    Ok(())
}

#[cfg(test)]
mod motion_fact_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn motion_and_clip_fact_keys_feed_strict_parser() {
        let mut recipe = json!({"motion":{}});
        for field in MOTION_FIELDS {
            recipe["motion"][field.key] = field.example.map(|e| serde_json::from_str::<Value>(e).unwrap()).unwrap_or(Value::Null);
        }
        recipe["motion"]["clips"] = json!({"trial":{}});
        for field in CLIP_FIELDS {
            recipe["motion"]["clips"]["trial"][field.key] = field.example.map(|e| serde_json::from_str::<Value>(e).unwrap()).unwrap_or(Value::Null);
        }
        assert!(collect_unknown(&recipe).is_empty());
        recipe["motion"]["clips"]["trial"]["unknownClipField"] = json!(true);
        let bad = collect_unknown(&recipe);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].path, "/motion/clips/trial/unknownClipField");
        assert_eq!(bad[0].known, CLIP_FIELDS.map(|f| f.key.to_owned()).to_vec());
        recipe["motion"]["unknownMotionField"] = json!(true);
        assert!(collect_unknown(&recipe).iter().any(|u| u.path == "/motion/unknownMotionField"));
    }
}
