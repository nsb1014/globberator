//! Authored motion number types, before clip choice, time inference, mirroring
//! or a recipe-only preview. Existing motion readers own grammar, lengths,
//! ranges and rig applicability; this pass does not bake or alter a motion.
use crate::{diagnostic::{pointer, Diagnostic}, numeric::{self, Kind}};
use serde_json::Value;
use crate::field_fact::FieldFact;

/// The same seven spring parameters for global defaults and local overrides.
/// Numeric validation, nested-key validation and the spring reader share these names.
pub const DYNAMICS_FIELDS: [FieldFact; 7] = [
    FieldFact::with_example("freq", "Natural frequency in Hz at the tip simulated bone. Tail default 1.2, appendage 3.5. Values below 0.05 clamp to 0.05.", "2"),
    FieldFact::with_example("damping", "Dimensionless damping ratio; 1 is critical damping. Tail default 0.75, appendage 0.5. Negative values clamp to 0.", "0.6"),
    FieldFact::with_example("inertia", "Dimensionless multiplier of joint acceleration in the opposite direction; 1 uses the full acceleration. Tail default 0.6, appendage 0.8. No clamp.", "0.7"),
    FieldFact::with_example("drag", "Drag coefficient per second against velocity in world space. Tail default 1, appendage 0.4. Negative values clamp to 0.", "0.5"),
    FieldFact::with_example("stiffen", "Dimensionless root stiffness increase: root frequency = freq*(1+stiffen), falling linearly to freq at the tip; a single simulated bone uses freq. Default 1 for both. Negative values clamp to 0.", "0.5"),
    FieldFact::with_example("maxDeg", "Angular deviation cap in degrees from the authored pose. Tail default 10, appendage 15. Passed directly to the cap; parser does not clamp its lower bound.", "12"),
    FieldFact::with_example("gravity", "Signed constant downward (-Y) acceleration in recipe units per second squared; negative acts upward. Default 0 for both. No clamp.", "0.2"),
];

// The remaining numeric leaves are not a second grammar/unknown-key table.
const OP_COMMON: &[&str] = &["start", "end", "ramp", "weight", "priority"];

fn field(v: &Value, id: &str, path: &str, key: &str, kind: Kind) -> Result<(), Diagnostic> { numeric::field(v, id, path, key, kind) }
fn list(v: &Value, id: &str, path: &str, key: &str) -> Result<(), Diagnostic> { field(v, id, path, key, Kind::List) }
fn rows(v: &Value, id: &str, path: &str, key: &str) -> Result<(), Diagnostic> { field(v, id, path, key, Kind::Rows(0)) }
/// Names and null are automatic/named directions as in named_axis. A supplied
/// vector must have numeric members; the existing reader owns its length.
fn named_axis(v: &Value, id: &str, path: &str, key: &str) -> Result<(), Diagnostic> {
    if let Some(a) = v.get(key).filter(|a| !a.is_null() && !a.is_string()) { numeric::check(a, id, &format!("{path}/{}", pointer(key)), Kind::List)?; }
    Ok(())
}
fn hold_at(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    let Some(at) = v.get("at") else { return Ok(()) };
    let p = format!("{path}/at");
    if v["to"].as_str().is_some_and(|s| s.starts_with("scene:")) {
        // A scene target's face is text; point is a pair of coordinates.
        list(at, id, &p, "point")
    } else if at.as_array().and_then(|a| a.first()).is_some_and(Value::is_array) {
        numeric::check(at, id, &p, Kind::Rows(0))
    } else { numeric::check(at, id, &p, Kind::List) }
}
fn ops(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (i, op) in v.as_array().into_iter().flatten().enumerate() {
        let p = format!("{path}/{i}");
        numeric::numbers(op, id, &p, OP_COMMON)?;
        match op["op"].as_str() {
            Some("oscillate" | "wave") => {
                numeric::numbers(op, id, &p, &["amp", "bias", "cycles", "period", "phase", "wavelength", "growth"])?;
                named_axis(op, id, &p, "axis")?;
            }
            Some("twist") => numeric::numbers(op, id, &p, &["angle"] )?,
            Some("reach") => { numeric::numbers(op, id, &p, &["iterations"])?; list(op, id, &p, "target")?; }
            Some("track") => { numeric::numbers(op, id, &p, &["maxDeg"])?; list(op, id, &p, "target")?; named_axis(op, id, &p, "aim")?; }
            Some("grip" | "compress" | "extend") => numeric::numbers(op, id, &p, &["amount", "unlimitedDeg"] )?,
            Some("follow") => numeric::numbers(op, id, &p, &["delay", "gain"] )?,
            Some("swing") => numeric::numbers(op, id, &p, &["lift"] )?,
            Some("plant" | "release") => numeric::numbers(op, id, &p, &["at"] )?,
            Some("balance") => numeric::numbers(op, id, &p, &["amount"] )?,
            Some("hold") => { numeric::numbers(op, id, &p, &["gap"])?; list(op, id, &p, "point")?; hold_at(op, id, &p)?; }
            Some("along") => {
                numeric::numbers(op, id, &p, &["cycles"])?;
                rows(op, id, &p, "path")?;
                for (j, key) in op["keys"].as_array().into_iter().flatten().enumerate() {
                    let at = format!("{p}/keys/{j}");
                    if let Some(t) = key.get(0) { numeric::check(t, id, &format!("{at}/0"), Kind::Number)?; }
                    if let Some(points) = key.get(1) { numeric::check(points, id, &format!("{at}/1"), Kind::Rows(0))?; }
                }
            }
            Some("settle") => numeric::numbers(op, id, &p, &["press"] )?,
            _ => {}
        }
    }
    Ok(())
}
/// Track rows are numeric in each supported channel; an object is the bone
/// chain's keys/delay form. Channel-specific widths belong to BoneTrack.
fn track(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    if v.is_object() { rows(v, id, path, "keys")?; field(v, id, path, "delay", Kind::Number) }
    else { numeric::check(v, id, path, Kind::Rows(0)) }
}
fn tracks(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (key, value) in v.as_object().into_iter().flatten() { track(value, id, &format!("{path}/{}", pointer(key)))?; }
    Ok(())
}
fn drivers(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (name, driver) in v.as_object().into_iter().flatten() {
        for (key, mv) in driver["moves"].as_object().into_iter().flatten() {
            let p = format!("{path}/{}/moves/{}", pointer(name), pointer(key));
            if key.starts_with("pose:") {
                for (i, row) in mv.as_array().into_iter().flatten().enumerate().filter(|(_, r)| !r.is_null()) {
                    let at = format!("{p}/{i}");
                    numeric::numbers(row, id, &at, &["from", "to"])?;
                    list(row, id, &at, "aim")?;
                    if !row["face"].is_null() { list(row, id, &at, "face")?; }
                }
            } else if key.starts_with("row:") {
                rows(mv, id, &p, "first")?; rows(mv, id, &p, "last")?;
            } else if key.starts_with("bone:") || key.starts_with("shape:") { track(mv, id, &p)?; }
        }
    }
    Ok(())
}
fn scene(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (name, obj) in v["objects"].as_object().into_iter().flatten() {
        let p = format!("{path}/objects/{}", pointer(name));
        let shape = &obj["shape"];
        match shape["type"].as_str() {
            Some("box") => list(shape, id, &format!("{p}/shape"), "size")?,
            Some("cylinder") => numeric::numbers(shape, id, &format!("{p}/shape"), &["radius", "height"] )?,
            _ => {}
        }
        for (i, key) in obj["keys"].as_array().into_iter().flatten().enumerate() {
            let at = format!("{p}/keys/{i}");
            numeric::numbers(key, id, &at, &["time"])?;
            list(key, id, &at, "position")?; list(key, id, &at, "rotation")?;
        }
    }
    for (i, probe) in v["probes"].as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}/probes/{i}");
        numeric::numbers(probe, id, &at, &["start", "end"])?; list(probe, id, &at, "point")?;
    }
    Ok(())
}
fn clip(v: &Value, name: &str, path: &str) -> Result<(), Diagnostic> {
    if v.get("blend").is_some() {
        numeric::numbers(v, name, path, &["weight", "speed"])?; return rows(v, name, path, "phasePairs");
    }
    if v.get("copy").is_some() {
        numeric::numbers(v, name, path, &["speed", "length"])?; return rows(v, name, path, "timing");
    }
    numeric::numbers(v, name, path, &["length"])?;
    rows(v, name, path, "rootMotion")?;
    if let Some(g) = v.get("ground").filter(|g| !g.is_boolean()) { numeric::check(g, name, &format!("{path}/ground"), Kind::Rows(0))?; }
    tracks(&v["tracks"], name, &format!("{path}/tracks"))?;
    ops(&v["ops"], name, &format!("{path}/ops"))?;
    for (k, drift) in v["drift"].as_object().into_iter().flatten() {
        let p = format!("{path}/drift/{}", pointer(k));
        field(drift, name, &p, "by", Kind::NumberOrList)?;
        numeric::numbers(drift, name, &p, &["every", "seed"])?;
    }
    scene(&v["scene"], name, &format!("{path}/scene"))
}
/// The underlying joint-intent reader owns applicability, required fields,
/// lengths and ranges. Report bad numeric members at the original scope and
/// index, before the reader synthesizes a legacy bend into a joint object.
fn articulation(limb: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    let a = &limb["articulation"];
    let joint = |v: &Value, at: &str, inherited_bend: bool| -> Result<(), Diagnostic> {
        numeric::numbers(v, id, at, &["min", "max", "reference", "cone"])?;
        for key in ["axis", "forward", "up", "twist"] { list(v, id, at, key)?; }
        // A null joint bend alongside a legacy bendLimits entry is replaced
        // by that legacy range by articulation::read; preserve that inheritance.
        if !inherited_bend || !v["bend"].is_null() { list(v, id, at, "bend")?; }
        for key in ["translation", "scale"] { rows(v, id, at, key)?; }
        Ok(())
    };
    for key in ["each", "first", "last"] { joint(&a[key], &format!("{path}/articulation/{key}"), false)?; }
    for (i, j) in a["joints"].as_array().into_iter().flatten().enumerate() {
        let inherited = limb["bendLimits"].get(i).is_some_and(|b| !b.is_null());
        joint(j, &format!("{path}/articulation/joints/{i}"), inherited)?;
    }
    for (i, b) in limb["bendLimits"].as_array().into_iter().flatten().enumerate().filter(|(_, b)| !b.is_null()) {
        numeric::check(b, id, &format!("{path}/bendLimits/{i}"), Kind::List)?;
    }
    for (name, p) in a["poses"].as_object().into_iter().flatten() {
        if !p.is_string() { numeric::check(p, id, &format!("{path}/articulation/poses/{}", pointer(name)), Kind::List)?; }
    }
    Ok(())
}
pub(crate) fn validate(recipe: &Value, id: &str) -> Result<(), Diagnostic> {
    let motion = &recipe["motion"];
    // Migration errors precede numeric validation, even for unselected clips
    // and declarations with malformed obsolete controls.
    for (name, spec) in motion["clips"].as_object().into_iter().flatten() {
        if let Some(value)=spec.get("supportSchedule") { return Err(crate::diagnostic::removed_support_schedule(name, Some(value.clone()))); }
    }
    let retired = |v: &Value, who: &str, ptr: &str, dot: &str, keys: &[&str]| -> Result<(), Diagnostic> {
        for key in keys {
            if let Some(value)=v.get(*key) {
                let (path, dotted, received)=if *key=="style" {
                    if let Some((field,leaf))=value.as_object().and_then(|o|o.iter().next()) {
                        (format!("{ptr}/style/{}",pointer(field)),format!("{dot}.style.{field}"),leaf)
                    } else { (format!("{ptr}/{key}"),format!("{dot}.{key}"),value) }
                } else { (format!("{ptr}/{key}"),format!("{dot}.{key}"),value) };
                return Err(crate::diagnostic::removed_gait_control(who,&path,&dotted,Some(received.clone())));
            }
        }
        Ok(())
    };
    retired(motion,id,"/motion","motion",&["style","wholeBody","walkSpeed"])?;
    for (name,spec) in motion["clips"].as_object().into_iter().flatten() {
        retired(spec,name,&format!("/motion/clips/{}",pointer(name)),&format!("motion.clips.{name}"),&["style","overlay","wholeBody","walkSpeed","trunkFlexibility"])?;
    }
    numeric::numbers(motion, id, "/motion", &["fps"])?;
    list(motion, id, "/motion", "massCenter")?;
    for key in ["tail", "appendage"] { numeric::numbers(&motion["dynamics"][key], id, &format!("/motion/dynamics/{key}"), &DYNAMICS_FIELDS.map(|f| f.key))?; }
    for (name, spec) in motion["clips"].as_object().into_iter().flatten() { clip(spec, name, &format!("/motion/clips/{}", pointer(name)))?; }
    drivers(&motion["drivers"], id, "/motion/drivers")?;
    for (i, corr) in motion["corrections"].as_array().into_iter().flatten().enumerate() {
        let p = format!("/motion/corrections/{i}");
        numeric::numbers(corr, id, &p, &["amount"])?;
        for key in ["bones", "glides", "moves"] {
            for (name, value) in corr[key].as_object().into_iter().flatten() { numeric::check(value, id, &format!("{p}/{key}/{}", pointer(name)), Kind::Rows(0))?; }
        }
    }
    for (i, touch) in motion["touches"].as_array().into_iter().flatten().enumerate() { numeric::numbers(touch, id, &format!("/motion/touches/{i}"), &["gap", "depth", "start", "end"])?; }
    for (i, limb) in recipe["limbs"].as_array().into_iter().flatten().enumerate() {
        let id = limb["uid"].as_str().unwrap_or(id);
        let p = format!("/limbs/{i}");
        numeric::numbers(&limb["dynamics"], id, &format!("{p}/dynamics"), &DYNAMICS_FIELDS.map(|f| f.key))?;
        articulation(limb, id, &p)?;
    }
    for (i, part) in recipe["parts"].as_array().into_iter().flatten().enumerate() {
        if part["part"] == "prims" {
            let id = part["uid"].as_str().unwrap_or(id);
            numeric::numbers(&part["params"]["dynamics"], id, &format!("/parts/{i}/params/dynamics"), &DYNAMICS_FIELDS.map(|f| f.key))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // A type grammar fixture, not one playable clip: each variant appears
    // with its authored numeric leaves, independent of rig applicability.
    fn types() -> Value {
        serde_json::from_str(r#"{"motion":{
            "fps":12,"massCenter":[0.1,0.2,0.3],
            "dynamics":{"tail":{"freq":1.2,"damping":0.75,"inertia":0.6,"drag":1,"stiffen":1,"maxDeg":10,"gravity":0},"appendage":{"freq":3.5,"damping":0.5,"inertia":0.8,"drag":0.4,"stiffen":1,"maxDeg":15,"gravity":0}},
            "clips":{
                "walk/~": {"tracks":{"bone:head.rotation":[[0,0,0,0],[1,5,0,0]]},"rootMotion":[[0,0,0,0,0],[1,0,0,0.16,0]]},
                "direct/~": {"length":1.5,"ground":[[0,0.5],[1,1.5]],"rootMotion":[[0,0,0,0,0],[1.5,0,0,0.2,0]],
                    "tracks":{"body_pitch":[[0,0],[1,3]],"fore.hand":[[0,0.1,0.2,0.3]],"fore.weight":[[0,0.5]],"bone:chest.rotation":{"keys":[[0,0,0,0],[1,6,0,0]],"chain":["head"],"delay":0.1},"bone:head.translation":[[0,0,0,0]],"bone:slider.slide":[[0,0.02]],"bone:glider.glide":[[0,0.02],[1,0.03,0.02]],"driver:turn/~":[[0,0],[1,1]],"shape:blink":[[0,0.5]]},
                    "ops":[
                        {"op":"oscillate","axis":"pitch","amp":8,"bias":4,"cycles":1,"phase":0.1,"growth":1,"start":0,"end":1,"ramp":0.1,"weight":0.9,"priority":0},
                        {"op":"wave","axis":[0,1,0],"amp":8,"bias":4,"period":0.5,"wavelength":0.8,"phase":0.2,"growth":1.1},
                        {"op":"twist","angle":20}, {"op":"reach","target":[1,0.2,0.3],"iterations":24}, {"op":"track","target":[0,1,2],"aim":[0,0,1],"maxDeg":45},
                        {"op":"grip","amount":0.5,"unlimitedDeg":30},{"op":"compress","amount":0.6,"unlimitedDeg":40},{"op":"extend","amount":0,"unlimitedDeg":10},
                        {"op":"follow","delay":0,"gain":0.8},{"op":"swing","lift":0.5},{"op":"plant","at":0.2},{"op":"release","at":0.3},{"op":"balance","amount":6},{"op":"lock"},
                        {"op":"along","path":[[0,0,0],[0,1,0]],"cycles":1,"repeat":true},{"op":"along","keys":[[0,[[0,0,0],[0,1,0]]],[1,[[0,0,0],[0,1,1]]]],"cycles":0},
                        {"op":"hold","to":"scene","at":[0,1,2],"point":[0.1,0.2,0.3]}, {"op":"hold","to":"skin","gap":0.01,"at":[[0,0,1,2],[1,1,2,3]]}, {"op":"hold","to":"scene:target","at":{"face":"+y","point":[0.2,0.3]},"turn":"sole"},
                        {"op":"settle","press":0.5,"tilt":false}],
                    "drift":{"body_pitch":{"by":0.4,"every":0.2,"seed":3},"bone:head.rotation":{"by":[0.2,0.3,0.4],"every":0.3}},
                    "scene":{"objects":{"box/~":{"shape":{"type":"box","size":[1,2,3]},"keys":[{"time":0,"position":[0,0,0],"rotation":[0,10,0]}]},"cylinder":{"shape":{"type":"cylinder","radius":0.5,"height":1},"keys":[{"time":0,"position":[0,0,0]}]}},"probes":[{"joint":"head","object":"box/~","face":"+y","point":[0.1,0.2],"start":0,"end":1}]}
                },
                "slow":{"copy":"direct/~","speed":-0.5},"lasting":{"copy":"direct/~","length":2},"retime":{"copy":"direct/~","timing":[[0,0],[1,0.5]]},"mixed":{"blend":["direct/~","walk/~"],"weight":0.5,"speed":0.8,"phasePairs":[[0.2,0.3],[0.8,0.7]]}
            },
            "drivers":{"turn/~":{"pair":true,"moves":{"pose:fore":[null,{"aim":[0,1,0],"face":null,"from":0,"to":0.6}],"bone:joint.rotation":{"keys":[[0,0,0,0],[1,2,3,4]],"chain":["child"],"delay":0.1},"row:spots.rotation":{"first":[[0,0,0,0],[1,3,2,1]],"last":[[0,0,0,0],[1,4,5,6]]},"shape:smile":[[0,0],[1,1]]}}},
            "corrections":[{"id":"c","clip":"walk/~","amount":0.4,"bones":{"b/~":[[0,1,2,3]]},"glides":{"g":[[0,0.1,0.2]]},"moves":{"m":[[0,0.1,0.2,0.3]]}}],
            "touches":[{"between":["a","b"],"as":"clear","gap":0.02,"start":0,"end":1},{"between":["a","c"],"as":"press","depth":0.01}]
        },"limbs":[{"uid":"fore/~","dynamics":{"freq":3,"damping":0.6,"maxDeg":20},"bendLimits":[null,[0,80]],"articulation":{"each":{"type":"swing","axis":[0,0,1],"cone":45,"twist":[-10,10],"up":[0,1,0]},"first":{"type":"hinge","axis":[0,1,0],"min":-30,"max":30,"reference":0},"last":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[0,0],[0,0]],"scale":[[1,1],[1,2],[1,1]]},"joints":[{"bend":[0,80],"axis":[1,0,0]},{"bend":null}],"poses":{"stand":"stowed","stowed":[20,40],"air":"rest"}}}],"parts":[{"part":"prims","uid":"spring","params":{"dynamics":{"freq":2,"damping":0.5,"maxDeg":10}}}]}"#).unwrap()
    }
    fn leaves(v: &Value, path: &str, out: &mut Vec<String>) {
        match v {
            Value::Number(_) => out.push(path.into()),
            Value::Array(a) => for (i, x) in a.iter().enumerate() { leaves(x, &format!("{path}/{i}"), out); },
            Value::Object(o) => for (k, x) in o { leaves(x, &format!("{path}/{}", pointer(k)), out); },
            _ => {}
        }
    }
    fn bad_at(base: &Value, path: &str, bad: Value) {
        let mut x = base.clone(); *x.pointer_mut(path).unwrap() = bad;
        let e = validate(&x, "probe").expect_err(path); assert_eq!(e.path, path, "{e:?}");
        if let Some(key) = path.strip_prefix("/motion/clips/") { let name = key.split('/').next().unwrap().replace("~1", "/").replace("~0", "~"); assert_eq!(e.id, name); }
    }
    #[test]
    fn every_numeric_motion_leaf_in_the_variant_fixture_has_its_authored_pointer() {
        let v = types(); validate(&v, "probe").unwrap();
        let mut paths = vec![]; leaves(&v, "", &mut paths);
        for path in &paths { bad_at(&v, path, json!(v.pointer(path).unwrap().to_string())); }
        assert!(paths.len() > 250, "{} leaves", paths.len());
        eprintln!("{} authored motion numeric leaves reject quotes at their own path", paths.len());
    }
    #[test]
    fn numeric_non_types_and_deliberate_motion_unions() {
        let v = types();
        for path in ["/motion/fps", "/motion/massCenter/2", "/motion/clips/walk~1~0/rootMotion/1/3", "/motion/clips/direct~1~0/ops/1/axis/1", "/motion/clips/direct~1~0/ops/15/keys/1/1/1/2", "/motion/drivers/turn~1~0/moves/pose:fore/1/from", "/limbs/0/dynamics/maxDeg", "/limbs/0/articulation/each/axis/2", "/limbs/0/bendLimits/1/1"] {
            for bad in [Value::Null, json!(true), json!([0.1])] { bad_at(&v, path, bad); }
        }
        let mut s = v.clone(); s["motion"]["clips"]["direct/~"]["ground"] = json!(false);
        s["motion"]["clips"]["direct/~"]["ops"][1]["axis"] = Value::Null;
        s["motion"]["clips"]["direct/~"]["ops"][4]["aim"] = json!("side");
        s["motion"]["clips"]["direct/~"]["drift"]["body_pitch"]["by"] = json!([0.4]);
        s["limbs"][0]["dynamics"] = json!(false);
        s["parts"][0]["params"]["dynamics"] = Value::Null;
        s["limbs"][0]["articulation"]["each"] = Value::Null;
        validate(&s,"probe").unwrap();
        // B does not change list lengths or numerical ranges; selected typed
        // readers remain the only authority for e.g. cone/priority/fps ranges.
        s["motion"]["massCenter"] = json!([0.2]); s["motion"]["fps"] = json!(-1.0);
        validate(&s,"probe").unwrap();
    }
}
