//! `motion.clips.NAME.drift`: small irregular motion. Each entry becomes an
//! ordinary track before anything reads the clip, so whatever a track can
//! drive can drift, and feet, springs, ops and holds treat it as they would
//! any other. A loop closes, and the same recipe always drifts the same way.
use super::m3::smooth;
use anyhow::{ensure, Context, Result};
use gb_core::json as j;
use gb_core::field_fact::{FieldFact, FieldGroup};
use serde_json::{json, Map, Value};
use std::borrow::Cow;

// One shared grammar for the drift object, with value shape resolved by
// channel. Key validation below uses the same names as these facts.
const BY_SCALAR: FieldFact = FieldFact::with_example("by",
    "Required finite number (or one-element array) in the track's value units; signed amplitude about zero. All-zero amplitude leaves the original track unchanged.", "0.05");
const BY_VECTOR: FieldFact = FieldFact::with_example("by",
    "Required finite [x,y,z] amplitudes in the track's own units (degrees, recipe units or limb lengths); each wanders about zero. All-zero vector leaves the original track unchanged.", "[2,3,1]");
const BY_WEIGHT: FieldFact = FieldFact::with_example("by",
    "Required finite number (or one-element array), unitless. For nonnegative by, drift ranges from 0 to by; with existing plain keys the sum caps at 1. Shape/driver results must still be 0..1; hand weight is clamped at use. Zero leaves keys unchanged.", "0.1");
const EVERY: FieldFact = FieldFact::with_example("every",
    "Required positive seconds, at most half the clip length (+1e-9). At least 8*length/steps, where steps=ceil(120*length) clamped to 24..20000. Number of wander cells is max(2, round(length/every)).", "0.2");
const SEED: FieldFact = FieldFact::new("seed",
    "Unsigned whole number (u64), default 0. Combined with clip and track names to make the same wander on repeat builds.");
const CHAIN: FieldFact = FieldFact::with_example("chain",
    "Optional array of exact bone names, same channel for each. Repeats related wander with a 0.2-cell delay per successive entry, not a direct-child constraint. All generated tracks must be valid for their bones.", r#"["tail_1","tail_2"]"#);
const FIELDS: &[FieldFact] = &[BY_SCALAR, EVERY, SEED, CHAIN];
const SCALAR: &[FieldFact] = &[BY_SCALAR, EVERY, SEED];
const VECTOR: &[FieldFact] = &[BY_VECTOR, EVERY, SEED];
const WEIGHT: &[FieldFact] = &[BY_WEIGHT, EVERY, SEED];
const BONE_VECTOR: &[FieldFact] = &[BY_VECTOR, EVERY, SEED, CHAIN];

// The selector and its exact registered parent share a declaration, rather
// than a second path list. The test compares selectors with track readers.
macro_rules! drift_facts {
    ($(($key:literal, $fact:literal, $fields:ident)),+ $(,)?) => {
        const TRACKS: &[FieldFact] = &[$(FieldFact::new($key, $fact)),+];
        pub(super) fn field_groups() -> Vec<FieldGroup> {
            vec![FieldGroup::new("motion.clips.drift", TRACKS),
                $(FieldGroup::new(concat!("motion.clips.drift.", $key), $fields)),+]
        }
    };
}
drift_facts![
    ("body_pitch", "Wander added to hub pitch, degrees.", SCALAR),
    ("body_roll", "Wander added to hub roll, degrees.", SCALAR),
    ("body_lift", "Wander added to body_lift, unitless factor of max(leg length,body height).", SCALAR),
    ("spine_arch", "Wander added to total spine arch, degrees.", SCALAR),
    ("spine_bend", "Wander added to total spine bend, degrees.", SCALAR),
    ("spine_twist", "Wander added to total spine twist, degrees.", SCALAR),
    ("tail_lift", "Wander added to tail lift, degrees.", SCALAR),
    ("crouch", "Wander added to crouch, unitless factor of max(leg length,body height).", SCALAR),
    ("jump", "Wander added to jump, unitless factor of max(0.6*leg length,0.8*body height).", SCALAR),
    ("head_pitch", "Wander added to head pitch, degrees.", SCALAR),
    ("head_yaw", "Wander added to head yaw, degrees.", SCALAR),
    ("head_tilt", "Wander added to head tilt, degrees.", SCALAR),
    ("mouth", "Wander added to jaw hinge multiplier.", SCALAR),
    ("arms_up", "Wander added to raised arm endpoint blend.", SCALAR),
    ("reach", "Wander added to extended arm endpoint blend.", SCALAR),
    ("grasp", "Wander added to grip-role hinge multiplier.", SCALAR),
    ("finger_curl", "Wander added to digit-role hinge multiplier.", SCALAR),
    ("hand_to_mouth", "Wander added to first arm endpoint blend toward mouth.", SCALAR),
    ("LIMB.hand", "Vector wander added to a hand target in whole limb lengths from limb root, parent's axes; non-leg limbs.", VECTOR),
    ("LIMB.weight", "Unitless wander added to a hand target's blend; requires a hand track, non-leg limbs.", WEIGHT),
    ("LIMB.swivel", "Wander added to swivel, degrees; at least 3 joints, including legs.", SCALAR),
    ("LIMB.hand_pitch", "Wander added to terminal pitch, degrees; non-leg limbs.", SCALAR),
    ("LIMB.hand_yaw", "Wander added to terminal yaw, degrees; non-leg limbs.", SCALAR),
    ("LIMB.hand_roll", "Wander added to terminal roll, degrees; non-leg limbs.", SCALAR),
    ("bone:NAME.rotation", "Vector wander added to local Euler XYZ degrees; existing plain rows only, no track-object interpolation.", BONE_VECTOR),
    ("bone:NAME.translation", "Vector wander added to parent-local recipe-unit offsets; existing plain rows only.", BONE_VECTOR),
    ("bone:NAME.slide", "Scalar wander along the declared slide axis in recipe units; resulting keys must be within its range.", FIELDS),
    ("bone:NAME.glide", "Scalar wander over along direction only, in recipe units; no across value. Existing glide rows must have [seconds,along] width.", FIELDS),
    ("shape:NAME", "Unitless wander of shape weight; output keys must be in 0..1. Existing plain rows only.", WEIGHT),
    ("driver:NAME", "Unitless wander of driver value; output keys must be in 0..1.", WEIGHT),
];
/// Keys a second. Dense, as a track eases to a stop at every key.
const RATE: f64 = 120.0;

/// A number from -1 to 1 for each seed and place.
fn chance(seed: u64, i: u64) -> f64 {
    let mut x = seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

fn seed(parts: &[&str], n: u64) -> u64 {
    parts.iter().flat_map(|p| p.bytes().chain([0])).fold(0xcbf2_9ce4_8422_2325 ^ n.wrapping_mul(0x0100_0000_01b3), |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// A smooth wander through chance values, `cells` of them over 0 to 1. It
/// repeats when it is `closed`.
fn wander(seed: u64, at: f64, cells: usize, closed: bool) -> f64 {
    let x = at * cells as f64 + 0.5 * (chance(seed, u64::MAX) + 1.0);
    let (i, t) = (x.floor(), x - x.floor());
    let v = |k: i64| { let n = i as i64 + k; chance(seed, if closed { n.rem_euclid(cells as i64) } else { n + 8 } as u64) };
    let w = [(1.0 - t).powi(3), 3.0 * t.powi(3) - 6.0 * t * t + 4.0, -3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0, t.powi(3)];
    (0..4).map(|k| w[k] * v(k as i64 - 1)).sum::<f64>() / 6.0
}

/// Rows of `[t, value, ...]` for one track. `shared` is what a chain does together.
fn rows(own: u64, shared: Option<(u64, f64)>, by: &[f64], cells: usize, steps: usize, length: f64, looped: bool, positive: bool) -> Vec<Vec<f64>> {
    let columns: Vec<Vec<f64>> = by.iter().enumerate().map(|(c, most)| {
        let mut v: Vec<f64> = (0..=steps).map(|i| {
            let at = i as f64 / steps as f64;
            let alone = wander(own.wrapping_add(c as u64 * 7919), at, cells, looped);
            shared.map_or(alone, |(s, late)| 0.75 * wander(s.wrapping_add(c as u64 * 7919), if looped { (at - late).rem_euclid(1.0) } else { at - late }, cells, looped) + 0.4 * alone)
        }).collect();
        if looped { v[steps] = v[0]; }
        // About its middle, and as far as it says at the most.
        let mean = v[..steps].iter().sum::<f64>() / steps as f64;
        let peak = v.iter().map(|x| (x - mean).abs()).fold(1e-12, f64::max);
        v.iter().enumerate().map(|(i, x)| {
            let x = (x - mean) / peak;
            // An action leaves from its first pose and comes back to its last.
            let ends = if looped { 1.0 } else { let k = (i.min(steps - i) as f64 * cells as f64 / steps as f64).min(1.0); smooth(k) };
            most * ends * if positive { 0.5 * (x + 1.0) } else { x }
        }).collect()
    }).collect();
    (0..=steps).map(|i| std::iter::once(length * i as f64 / steps as f64).chain(columns.iter().map(|c| c[i])).collect()).collect()
}

/// A track's own keys read at `t`, eased as every track is.
fn read(keys: &[Vec<f64>], t: f64) -> Vec<f64> {
    let i = keys.partition_point(|k| k[0] < t);
    if i == 0 { return keys[0].clone(); }
    let a = &keys[i - 1];
    keys.get(i).map_or(a.clone(), |b| { let s = smooth((t - a[0]) / (b[0] - a[0])); a.iter().zip(b).map(|(x, y)| x + (y - x) * s).collect() })
}

/// The clip with its drift written out as tracks. Its own tracks must have been
/// checked: what is wrong with them can't be seen in the result.
pub fn laid<'a>(clip: &str, spec: &'a Value) -> Result<Cow<'a, Value>> {
    let Some(all) = spec.get("drift") else { return Ok(Cow::Borrowed(spec)) };
    let root = format!("motion.clips.{clip}.drift");
    let all = all.as_object().with_context(|| format!("{root}: expected {{\"TRACK\": {{\"by\": ..., \"every\": ...}}}}"))?;
    let phase = spec.get("base").is_some();
    let (field, length, looped) = if phase { ("overlay", 1.0, true) } else {
        ("tracks", spec["length"].as_f64().filter(|l| l.is_finite() && *l > 0.0).with_context(|| format!("{root}: a clip that drifts needs a length"))?, spec["loop"] == true)
    };
    let steps = if phase { 480 } else { (length * RATE).ceil().clamp(24.0, 20_000.0) as usize };
    let mut out = spec.clone();
    out.as_object_mut().unwrap().remove("drift");
    if out.get(field).is_none() { out[field] = Value::Object(Map::new()); }
    let tracks = out[field].as_object_mut().unwrap();
    for (name, d) in all {
        let at = || format!("{root}.{name}");
        let ptr= format!("/motion/clips/{}/drift/{}",gb_core::diagnostic::pointer(clip),gb_core::diagnostic::pointer(name));
        for k in d.as_object().with_context(|| format!("{}: expected {{by, every, seed, chain}}", at()))?.keys() { ensure!(FIELDS.iter().any(|f| f.key == k.as_str()),gb_core::diagnostic::Diagnostic::error("motion.driftField",clip,format!("{ptr}/{}",gb_core::diagnostic::pointer(k)),"unknown drift field",Some(json!(k)),json!({"enum":FIELDS.iter().map(|f|f.key).collect::<Vec<_>>() }))); }
        let by: Vec<f64> = match &d["by"] { Value::Number(n) => n.as_f64().into_iter().collect(), v => serde_json::from_value(v.clone()).unwrap_or_default() };
        let bone = name.strip_prefix("bone:").and_then(|n| n.rsplit_once('.'));
        let wide = match bone { Some((_, "rotation" | "translation")) => 3, _ if name.ends_with(".hand") => 3, _ => 1 };
        ensure!(by.len() == wide && by.iter().all(|x| x.is_finite()),gb_core::diagnostic::Diagnostic::error("motion.driftBy",clip,format!("{ptr}/by"),"drift amplitude channel width mismatch",d.get("by").cloned(),if wide==1{json!({"anyOf":[{"type":"number"},{"type":"array","minItems":1,"maxItems":1,"items":{"type":"number"}}]})}else{json!({"type":"array","minItems":wide,"maxItems":wide,"items":{"type":"number"}})}));
        let every = d["every"].as_f64().filter(|e| e.is_finite() && *e > 0.0).ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.driftEvery",clip,format!("{ptr}/every"),"expected positive drift interval",d.get("every").cloned(),json!({"type":"number","exclusiveMinimum":0})))?;
        ensure!(every <= 0.5 * length + 1e-9,gb_core::diagnostic::Diagnostic::error("motion.driftEvery",clip,format!("{ptr}/every"),"drift interval exceeds half clip duration",Some(json!(every)),json!({"maximum":0.5*length+1e-9})));
        if every*8.0<length/steps as f64*64.0 {return Err(gb_core::diagnostic::Diagnostic::error("motion.driftEvery",clip,format!("{ptr}/every"),"drift interval is shorter than sample spacing permits",Some(json!(every)),json!({"type":"number","minimum":length/steps as f64*8.0})).into());}
        let cells = (length / every).round().max(2.0) as usize;
        let own = d.get("seed").map_or(Ok(0), |s| s.as_u64().with_context(|| format!("{}: seed is a whole number", at())))?;
        // How far on a shape, a driver or a hand's weight is has a floor of 0.
        let positive = ["shape:", "driver:"].iter().any(|p| name.starts_with(p)) || name.ends_with(".weight");
        let mut names = vec![name.clone()];
        if let Some(chain) = d.get("chain") {
            let Some((_, channel)) = bone else { return Err(gb_core::diagnostic::Diagnostic::error("motion.driftChain",clip,format!("{ptr}/chain"),"chain requires a bone track",Some(chain.clone()),json!({"not":{}})).into()); };
            for b in chain.as_array().with_context(|| format!("{}: chain is a list of bones", at()))? { names.push(format!("bone:{}.{channel}", b.as_str().with_context(|| format!("{}: chain is a list of bones", at()))?)); }
        }
        // Nothing to add, so the tracks stay exactly as written.
        if by.iter().all(|x| *x == 0.0) { continue; }
        let together = seed(&[clip, name, "chain"], own);
        for (k, track) in names.iter().enumerate() {
            let shared = (names.len() > 1).then(|| (together, 0.2 * k as f64 / cells as f64));
            let mut rows = rows(seed(&[clip, track], own), shared, &by, cells, steps, length, looped, positive);
            if let Some(had) = tracks.get(track) {
                let keys: Vec<Vec<f64>> = serde_json::from_value(had.clone()).ok().filter(|k: &Vec<Vec<f64>>| !k.is_empty() && k.iter().all(|r| r.len() == by.len() + 1) && k.windows(2).all(|w| w[0][0] < w[1][0]))
                    .ok_or_else(|| gb_core::diagnostic::Diagnostic::error("motion.driftTrackKeys",clip,format!("/motion/clips/{}/{field}/{}",gb_core::diagnostic::pointer(clip),gb_core::diagnostic::pointer(track)),"drift can add to plain keys only",Some(had.clone()),json!({"type":"array","minItems":1,"items":{"type":"array","minItems":by.len()+1,"maxItems":by.len()+1,"items":{"type":"number"}}})))?;
                // Each of its own keys stays a key, however close to the next.
                let mut times: Vec<f64> = rows.iter().chain(&keys).map(|r| r[0]).collect();
                times.sort_by(f64::total_cmp);
                times.dedup();
                rows = times.into_iter().map(|t| { let mut r = read(&rows, t); r[0] = t; r }).collect();
                let end = |v: f64| if positive { v.min(1.0) } else { v };
                for r in &mut rows { let t = r[0]; for (x, h) in r.iter_mut().zip(read(&keys, t)).skip(1) { *x = end(*x + h); } }
            }
            tracks.insert(track.clone(), json!(rows));
        }
    }
    Ok(Cow::Owned(out))
}

/// What drifts in a clip, for its report.
pub fn report(spec: &Value) -> Option<Value> {
    spec.get("drift").and_then(Value::as_object).map(|d| json!(d.iter().map(|(k, v)| (k.clone(), json!({"by": v["by"], "every": v["every"], "chain": j::arr(v, "chain").len() + 1}))).collect::<Map<_, _>>()))
}


#[cfg(test)]
mod field_tests {
    use super::*;
    use super::super::{bone_tracks, record};
    use std::collections::BTreeSet;

    #[test]
    fn drift_fields_cover_authored_track_selectors_and_exact_options() {
        let keys: BTreeSet<_> = TRACKS.iter().map(|f| f.key).collect();
        let expected: BTreeSet<_> = record::BODY_TRACKS.iter().map(|n| (*n).to_string())
            .chain(record::LIMB_CHANNELS.iter().map(|n| format!("LIMB.{n}")))
            .chain(bone_tracks::channel_names().map(|n| format!("bone:NAME.{n}")))
            .chain(["shape:NAME".to_owned(),"driver:NAME".to_owned()]).collect();
        assert_eq!(keys, expected.iter().map(String::as_str).collect::<BTreeSet<_>>());
        let groups = field_groups();
        for &key in &keys {
            let path = format!("motion.clips.drift.{key}");
            let g = groups.iter().find(|g| g.parent == path).unwrap();
            let expected: BTreeSet<_> = FIELDS.iter().filter(|f| f.key != "chain" || key.starts_with("bone:")).map(|f| f.key).collect();
            assert_eq!(g.fields.iter().map(|f| f.key).collect::<BTreeSet<_>>(), expected);
            for f in g.fields {
                if let Some(example) = f.example { serde_json::from_str::<Value>(example).unwrap(); }
            }
        }
    }

    #[test]
    fn drift_scalar_vector_chain_and_existing_row_facts_match_reader() {
        let spec=json!({"length":1.0,"loop":true,"tracks":{"shape:blink":[[0,0.9],[1,0.9]]},
            "drift":{"body_pitch":{"by":[2],"every":0.2},"bone:tail.rotation":{"by":[2,3,1],"every":0.2,
                "chain":["other"],"seed":17},"shape:blink":{"by":0.4,"every":0.2},
                "bone:scapula.glide":{"by":0.01,"every":0.2}}});
        let a=laid("test",&spec).unwrap();
        assert_eq!(a,laid("test",&spec).unwrap());
        for (key,width) in [("body_pitch",2),("bone:tail.rotation",4),("bone:other.rotation",4),
            ("shape:blink",2),("bone:scapula.glide",2)] {
            let rows=a["tracks"][key].as_array().unwrap();
            assert_eq!(rows.len(),121);
            assert!(rows.iter().all(|r|r.as_array().unwrap().len()==width));
            assert_eq!(rows[0].as_array().unwrap()[1..],rows[120].as_array().unwrap()[1..]);
        }
        assert!(a["tracks"]["shape:blink"].as_array().unwrap().iter().all(|r|(0.0..=1.0).contains(&r[1].as_f64().unwrap())));
        let mut bad=spec.clone();
        bad["drift"]["body_pitch"]["every"]=json!(0.06);
        let e=laid("test",&bad).unwrap_err(); let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.driftEvery","/motion/clips/test/drift/body_pitch/every")); assert_eq!(d.received,Some(json!(0.06)));
        bad=spec.clone();
        bad["drift"]["body_pitch"]["chain"]=json!(["other"]);
        let e=laid("test",&bad).unwrap_err(); let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.driftChain","/motion/clips/test/drift/body_pitch/chain")); assert_eq!(d.received,Some(json!(["other"]))); assert_eq!(d.allowed,json!({"not":{}}));
        bad=spec.clone();
        bad["tracks"]["bone:tail.rotation"]=json!({"keys":[[0,0,0,0],[1,0,0,0]],"interpolation":"continuous"});
        let e=laid("test",&bad).unwrap_err(); let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.driftTrackKeys","/motion/clips/test/tracks/bone:tail.rotation")); assert_eq!(d.received,Some(bad["tracks"]["bone:tail.rotation"].clone()));
        bad["drift"]["bone:tail.rotation"]["by"]=json!([0,0,0]);
        assert_eq!(laid("test",&bad).unwrap()["tracks"]["bone:tail.rotation"],bad["tracks"]["bone:tail.rotation"]);
    }
}
