//! Nested block validation for `clay`, `scale`, `sockets`, `body`, `body.params`, `motion`, `skin`,
//! `anatomy`, `expectations` and `rig`. Unknown keys are refused. Dynamic map keys (clip names, bones, limb IDs, track names) stay
//! open. Existing typed readers continue to check variant-specific schemas
//! (ops, finWave, paint, anatomy metrics, diffusion, deformation rules).
use super::pointer;
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, field_fact::{FieldFact, FieldGroup, keys}, json, DYNAMICS_FIELDS};
use gb_core::recipe::{BODY_FIELDS, SPINE_BODY_FIELDS, PROFILE_BODY_FIELDS, RADIAL_BODY_FIELDS, CLAY_FIELDS, SCALE_FIELDS};
use crate::{layout::{RIG_FIELDS, RIG_SPINE_FIELDS}, paint::SKIN_FIELDS,
    diffusion::{DIFFUSION_FIELDS, DIFFUSION_REGION_FIELDS}, mass::{PHYSICS_FIELDS, PHYSICS_PART_FIELDS}};
use serde_json::Value;

// Tool-side readers cannot be a dependency of gb-rig. Their field coverage
// tests compare these exact existing validation inventories to the facts.
pub const ANATOMY_KEYS: [&str; 1] = ["checks"];
pub const EXPECTATION_KEYS: [&str; 3] = ["clips", "views", "deformations"];
pub const DEFORMATION_KEYS: [&str; 5] = ["clip", "bone", "region", "kind", "limit"];
pub const DEFORMATION_REGION_KEYS: [&str; 2] = ["center", "radius"];

// The game metadata reader resolves these to zero-weight socket bones.
const SOCKET_FIELDS: [FieldFact; 3] = [
    FieldFact::new("name", "Socket name string; default socket, and socket_ is prepended unless already present. May replace an existing socket location without changing anatomical support identity."),
    FieldFact::new("bone", "Exact existing parent bone name; missing or unknown parent is rejected when sockets are added."),
    FieldFact::with_example("at", "Absolute ungrounded rest [x,y,z] in recipe units, default [0,0,0]; export applies grounding and scale.", "[0,0.2,0.1]"),
];

pub(super) fn structural_field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("sockets", &SOCKET_FIELDS).rows()]
}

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
            Some(serde_json::json!(self.key)), serde_json::json!({"enum":self.known}))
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

/// Global spring scopes; local object overrides share the same seven leaf facts.
const DYNAMICS_SCOPES: [FieldFact; 2] = [
    FieldFact::with_example("tail", "Optional object overriding built-in tail spring defaults for enabled limbs with role tail. Missing, false or null leaves built-in defaults. Local limb values override this object.", r#"{"freq":1.5}"#),
    FieldFact::with_example("appendage", "Optional object overriding built-in appendage spring defaults for other enabled limbs and prims part chains. Missing, false or null leaves built-in defaults. Local chain values override this object.", r#"{"freq":4}"#),
];

const MOTION_FIELDS: [FieldFact; 9] = [
    FieldFact::with_example("fps", "Samples per second; default 30. Spineless: 1..240 inclusive. Axial: finite positive rate, zero uses default 30. Bakes at least two intervals, at least 64 for looped sliding holds. Clip work capped at 8 million bone samples.", r#"30"#),
    FieldFact::with_example("include", "Array of declared clip names to export. Omitted: all declared clips. Explicit command clip selection overrides this list. An empty list exports none.", r#"["idle"]"#),
    FieldFact::with_example("clips", "Object keyed by arbitrary clip name. Names never choose movement. Each value is authored tracks/ops/rootMotion/drift, a copy, or a blend. Names and declaration grammar are checked even when not selected. Spineless direct clips accept only from, length, loop, ground, rootMotion, tracks, ops and scene: bone rotation/translation and shape tracks; hold, plant and release ops; no rig.glides or rig.layers.", r#"{"still":{"tracks":{}}}"#),
    FieldFact::new("drivers", "Named reusable pose drivers. Refer to a declared driver with a driver:NAME track."),
    FieldFact::with_example("massCenter", "Authored rest [x,y,z] point in recipe units for mass/support estimates; distinct from physics mass. Internal rig default is signed-volume centroid, with hub fallback for negligible volume. Behavior review uses exported LOD0 rest centroid if omitted; no estimate if |6*volume| <= 1e-12 or authored point lacks scale metadata.", r#"[0,0.5,0]"#),
    FieldFact::with_example("trunkFlexibility", "Global review intent: literal \"flexible\" enables advisory frozenTrunk testing when support timing is measured (or legacy exported schedule exists); other or absent values suppress it. No enforced enum, automatic transfer or override of explicit spine_arch/bend tracks.", r#""flexible""#),
    FieldFact::new("touches", "Array of declared intended contact or clearance relationships for motion review. Does not author motion."),
    FieldFact::new("corrections", "Array of clip-specific post-bake corrections, referencing an id and clip; applied to authored motion."),
    FieldFact::new("dynamics", "Object with optional tail and appendage defaults. A local limbs.dynamics or parts.params.dynamics object (including {}) enables springs on a spine-backed chain with at least two resolved bones or prims chain points. Local values override global defaults; absent, false or null opt out. Spineless clips refuse local dynamics objects; global settings alone do not enable springs. Typed ops reserve their bones and ancestors from springs."),
];

const CLIP_FIELDS: [FieldFact; 16] = [
    FieldFact::new("drift", "Object keyed by track, adding deterministic seeded wander as ordinary timed rows. Axial only; needs explicit positive length. Nonzero drift combines with matching plain rows, not track objects. One-shot fades to zero at both ends; loop wander closes. Not allowed on copy or blend."),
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
    vec![
        FieldGroup::new("motion", &MOTION_FIELDS),
        FieldGroup::new("motion.clips", &CLIP_FIELDS),
        FieldGroup::new("motion.dynamics", &DYNAMICS_SCOPES),
        FieldGroup::new("motion.dynamics.tail", &DYNAMICS_FIELDS),
        FieldGroup::new("motion.dynamics.appendage", &DYNAMICS_FIELDS),
    ]
}

fn collect_motion(out: &mut Vec<NestedUnknown>, v: &Value) {
    collect_fields(
        out,
        v,
        "/motion",
        &MOTION_FIELDS.map(|f| f.key),
    );
    let scopes = DYNAMICS_SCOPES.map(|f| f.key);
    collect_fields(out, &v["dynamics"], "/motion/dynamics", &scopes);
    for k in scopes {
        collect_fields(
            out,
            &v["dynamics"][k],
            &format!("/motion/dynamics/{k}"),
            &DYNAMICS_FIELDS.map(|f| f.key),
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
    collect_fields(&mut out, &r["clay"], "/clay", &keys(&CLAY_FIELDS));
    collect_fields(&mut out, &r["scale"], "/scale", &keys(&SCALE_FIELDS));
    for (i, row) in json::arr(r, "sockets").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/sockets/{i}"), &keys(&SOCKET_FIELDS));
    }
    let body = &r["body"];
    collect_fields(&mut out, body, "/body", &keys(&BODY_FIELDS));
    let params = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => collect_fields(&mut out, params, "/body/params", &keys(&SPINE_BODY_FIELDS)),
        Some("profile_body") => collect_fields(&mut out, params, "/body/params", &keys(&PROFILE_BODY_FIELDS)),
        Some("radial_body") => collect_fields(&mut out, params, "/body/params", &keys(&RADIAL_BODY_FIELDS)),
        Some(_) => {}
        None => {}
    }
    collect_fields(&mut out, &r["rig"], "/rig", &keys(&RIG_FIELDS));
    for (i, row) in json::arr(&r["rig"], "spine").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/rig/spine/{i}"), &keys(&RIG_SPINE_FIELDS));
    }
    collect_fields(&mut out, &r["skin"], "/skin", &keys(&SKIN_FIELDS));
    collect_fields(&mut out, &r["anatomy"], "/anatomy", &ANATOMY_KEYS);
    collect_fields(&mut out, &r["physics"], "/physics", &keys(&PHYSICS_FIELDS));
    for (i, row) in json::arr(&r["physics"], "parts").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/physics/parts/{i}"), &keys(&PHYSICS_PART_FIELDS));
    }
    collect_fields(&mut out, &r["expectations"], "/expectations", &EXPECTATION_KEYS);
    for (i, rule) in json::arr(&r["expectations"], "deformations").iter().enumerate() {
        let path = format!("/expectations/deformations/{i}");
        collect_fields(&mut out, rule, &path, &DEFORMATION_KEYS);
        collect_fields(&mut out, &rule["region"], &format!("{path}/region"), &DEFORMATION_REGION_KEYS);
    }
    collect_fields(&mut out, &r["skin"]["diffusion"], "/skin/diffusion", &keys(&DIFFUSION_FIELDS));
    for (i, region) in json::arr(&r["skin"]["diffusion"], "regions").iter().enumerate() {
        collect_fields(&mut out, region, &format!("/skin/diffusion/regions/{i}"), &keys(&DIFFUSION_REGION_FIELDS));
    }
    collect_motion(&mut out, &r["motion"]);
    for (i, limb) in json::arr(r, "limbs").iter().enumerate() {
        collect_fields(&mut out, &limb["dynamics"], &format!("/limbs/{i}/dynamics"), &DYNAMICS_FIELDS.map(|f| f.key));
    }
    for (i, part) in json::arr(r, "parts").iter().enumerate() {
        collect_fields(&mut out, &part["params"]["dynamics"], &format!("/parts/{i}/params/dynamics"), &DYNAMICS_FIELDS.map(|f| f.key));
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

#[cfg(test)]
mod dynamics_fact_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shared_dynamics_keys_are_accepted_in_all_actual_scopes() {
        let dynamics = Value::Object(DYNAMICS_FIELDS.iter().map(|f| (
            f.key.to_owned(), serde_json::from_str::<Value>(f.example.unwrap()).unwrap()
        )).collect());
        let mut recipe = json!({
            "motion":{"dynamics":{"tail":dynamics,"appendage":dynamics}},
            "limbs":[{"dynamics":dynamics}],
            "parts":[{"part":"prims","params":{"dynamics":dynamics}}]
        });
        assert!(collect_unknown(&recipe).is_empty());
        for path in ["/motion/dynamics/tail", "/motion/dynamics/appendage", "/limbs/0/dynamics", "/parts/0/params/dynamics"] {
            recipe.pointer_mut(path).unwrap()["unknown"] = json!(1);
            let unknown = collect_unknown(&recipe);
            assert_eq!(unknown.len(), 1);
            assert_eq!(unknown[0].path, format!("{path}/unknown"));
            assert_eq!(unknown[0].known, DYNAMICS_FIELDS.map(|f| f.key.to_owned()).to_vec());
            recipe.pointer_mut(path).unwrap().as_object_mut().unwrap().shift_remove("unknown");
        }
        recipe["motion"]["dynamics"]["unknown"] = json!({});
        let unknown = collect_unknown(&recipe);
        assert_eq!(unknown.len(), 1);
        assert_eq!(unknown[0].known, DYNAMICS_SCOPES.map(|f| f.key.to_owned()).to_vec());
    }
}
