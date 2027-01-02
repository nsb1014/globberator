//! How a limb bends, authored on the limb: joint limits and axes, the root's
//! range, and named poses such as a folded wing.
//!
//! ```json
//! "articulation": {
//!   "root": [0, 150],
//!   "joints": [{"bend": [10, 115], "axis": [0.2, -0.98, 0.08]}, {"bend": [0, 115]}],
//!   "poses": {"stand": "stowed", "move": "stowed", "stowed": [74, 56], "air": "rest"},
//!   "sweptFlight": true
//! }
//! ```
//! `joints` lists the inner joints from the root outward. A pose is a bend per
//! inner joint in degrees, `"rest"`, the name of another pose, or for a wing
//! `"flank"`: folded against the body by the engine. A joint with an `axis`
//! turns only about it, and its bends are measured around it.
use anyhow::{ensure, Result};
use gb_core::diagnostic::{Diagnostic,pointer};
use gb_core::{json as j,joint_intent::{self,Declaration}};
use serde_json::{json, Map, Value};

use gb_core::field_fact::{FieldFact,FieldGroup,keys};
const FIELDS: [FieldFact;7] = [
    FieldFact::new("root", "Legacy ordered [min,max] degree root bend metadata; not explicit local joint authority."),
    FieldFact::new("joints", "One declaration or null per indexed inner joint (segment count minus one); null inherits each. Inner-only bend/legacy ball accepted."),
    FieldFact::new("poses", "Legacy named bend metadata, not automatic movement. Values rest, another pose name, flank for wing, or one degree number per inner joint. Alias cycles refused."),
    FieldFact::new("sweptFlight", "Legacy Boolean, default false; validated metadata, not automatic flight."),
    FieldFact::new("each", "Shared flat joint declaration applied to every chain bone; null means no declaration; must be explicit and complete."),
    FieldFact::new("first", "Overrides entire each declaration on first bone; null inherits."),
    FieldFact::new("last", "Overrides entire each declaration on terminal bone; null inherits."),
];
const POSE_FIELDS: [FieldFact;5] = [
    FieldFact::new("stand", "Wing-only legacy pose name, rest/flank/alias or inner bend degrees."),
    FieldFact::new("move", "Wing-only legacy pose name, same shape as stand."),
    FieldFact::new("stowed", "Legacy pose; must be named by another pose. Rest/flank (wing only), alias or inner bend degrees."),
    FieldFact::new("air", "Legacy pose; wing accepts only rest. Other limbs accept rest, alias or inner degree bends."),
    FieldFact::new("water", "Legacy pose, rest/flank (wing only), alias or inner degree bends."),
];
const KEYS: [&str;7] = keys(&FIELDS);
pub const POSES: [&str;5] = keys(&POSE_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("limbs.articulation",&FIELDS),FieldGroup::new("limbs.articulation.poses",&POSE_FIELDS)]
}

fn refusal(code:&'static str,uid:&str,path:&str,message:impl Into<String>,received:Option<Value>,allowed:Value)->anyhow::Error {
    Diagnostic::error(code,uid,path,message,received,allowed).into()
}
fn only(v: &Value, keys: &[&str], uid:&str,path:&str) -> Result<()> {
    let o=v.as_object().ok_or_else(||refusal("recipe.invalidField",uid,path,"must be an object",Some(v.clone()),json!({"type":"object"})))?;
    for k in o.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(refusal("recipe.unknownField",uid,&format!("{path}/{}",pointer(k)),format!("unknown field {k:?}"),Some(json!(k)),json!({"enum":keys})));
        }
    }
    Ok(())
}

fn range(v: &Value, uid:&str,path:&str) -> Result<()> {
    let n = j::nums(v);
    if !(v.as_array().is_some_and(|a| a.len() == 2) && n.len() == 2 && n[0] <= n[1]) {
        return Err(refusal("rig.invalidLimit",uid,path,"must be [min,max] in degrees",Some(v.clone()),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"ordered":true})));
    }
    Ok(())
}

/// The limb's articulation in the form the animator reads, checked against a
/// limb of `segments` bones. `None` when the limb has none.
#[derive(Clone,Debug)]
pub struct ScopedDeclaration { pub declaration:Declaration,pub path:String }
#[derive(Clone,Debug)]
pub struct Articulation { pub normalized:Value,pub intents:Vec<Option<ScopedDeclaration>> }
impl std::ops::Deref for Articulation {
    type Target=Value;
    fn deref(&self)->&Value{&self.normalized}
}
pub fn read(limb: &Value, segments: usize) -> Result<Option<Articulation>> {
    let a = &limb["articulation"];
    if a.is_null() && limb["bendLimits"].is_null() { return Ok(None); }
    let uid = j::s(limb, "uid").unwrap_or("limb");
    let inner = segments.saturating_sub(1);
    if !limb["bendLimits"].is_null(){
        if !limb["bendLimits"].as_array().is_some_and(|a|a.len()<=inner) {return Err(refusal("rig.bendLimitCount",uid,"/bendLimits",format!("at most {inner} inner-joint entries"),Some(limb["bendLimits"].clone()),json!({"type":"array","maxItems":inner})));}
    }
    let wing = [&limb["role"], &limb["motion"]].iter().any(|r| r.as_str().is_some_and(|r| r.to_ascii_lowercase().contains("wing")));
    if !a.is_null(){only(a, &KEYS,uid,"/articulation")?;}
    ensure!(segments>0||a["first"].is_null()||a["last"].is_null(),"{uid}.articulation: first and last would declare the same joint");
    let mut intents=vec![None;segments+1];
    let scoped=|raw:&Value,path:String,inner:bool|->Result<ScopedDeclaration>{
        let declaration=joint_intent::read(raw,uid,&format!("/{path}"),inner)?;
        Ok(ScopedDeclaration{declaration,path})
    };
    // An "each" declaration is inherited by every actual chain bone. A
    // more-specific first/last/inner row replaces the whole declaration.
    for key in ["each","first","last"]{
        if a[key].is_null(){continue;}
        let d=scoped(&a[key],format!("articulation/{key}"),false)?;
        ensure!(d.declaration.rotation.is_some()||d.declaration.translation.is_some()||d.declaration.scale.is_some(),"{uid}.articulation.{key}: empty joint declaration");
        ensure!(d.declaration.unresolved.is_empty(),"{uid}.articulation.{key}: missing explicit {}",d.declaration.unresolved.join(", "));
        if key=="each"{intents.fill(Some(d));}
        else if key=="first"{intents[0]=Some(d);}
        else{intents[segments]=Some(d);}
    }
    let mut out = Map::new();
    if !a["root"].is_null() {
        range(&a["root"],uid,"/articulation/root")?;
        out.insert("root".into(), json!({"range_deg": a["root"]}));
    }
    if !a["joints"].is_null(){
        if !a["joints"].as_array().is_some_and(|x|x.len()==inner) {return Err(refusal("rig.innerJointCount",uid,"/articulation/joints",format!("needs {inner} inner-joint entries"),Some(a["joints"].clone()),json!({"type":"array","minItems":inner,"maxItems":inner})));}
    }
    let mut joints=vec![];
    for k in 0..inner{
        let empty=json!({});
        let raw=a["joints"].get(k).filter(|v|!v.is_null()).unwrap_or(&empty);
        let what=format!("{uid}.articulation.joints[{k}]");
        ensure!(raw.is_object(),"{what}: expected a joint object or null");
        let mut effective=raw.clone();
        let legacy_bounds=limb["bendLimits"].get(k).filter(|b|!b.is_null());
        if let Some(bounds)=legacy_bounds{
            if raw.get("bend").is_some()&&!raw["bend"].is_null(){return Err(refusal("rig.duplicateBend",uid,&format!("/bendLimits/{k}"),"duplicate geometric bend declaration",Some(bounds.clone()),json!({"type":"null"})));}
            // Direct local range and geometric bend are different references.
            ensure!(raw.get("min").is_none()&&raw.get("max").is_none()&&!matches!(raw["type"].as_str(),Some("fixed"|"free"|"swing")),
                "{what}: bendLimits conflicts with explicit local rotation declaration");
            effective["bend"]=bounds.clone();
        }
        if effective.as_object().is_some_and(|o|!o.is_empty()){
            let path=if legacy_bounds.is_some()&&raw.as_object().is_some_and(|m|m.is_empty()){
                format!("bendLimits/{k}")
            }else{format!("articulation/joints/{k}")};
            let d=scoped(&effective,path,true)?;
            intents[k+1]=Some(d);
        }
        // Legacy geometric control metadata remains separate from typed
        // local intent until the animation readers switch to the table.
        if let Some(axis)=j::v3k(raw,"axis"){
            if raw.get("min").is_none()&&raw.get("max").is_none()&&raw["type"]!="swing"{
                for s in &j::arr(limb,"segments")[k.min(j::arr(limb,"segments").len())..].iter().take(2).collect::<Vec<_>>(){
                    let along=j::v3(s).map_or(0.,|s|gb_core::dot(gb_core::norm(axis),gb_core::norm(s)).abs());
                    if along>=0.985{return Err(refusal("rig.bendAxis",uid,&format!("/articulation/joints/{k}/axis"),"axis runs along bone",Some(raw["axis"].clone()),json!({"normalizedBoneDot":{"exclusiveMaximum":0.985}})));}
                }
            }
        }
        let old_type=raw["type"].as_str().unwrap_or("hinge");
        let is_geometric=raw.get("min").is_none()&&raw.get("max").is_none()&&matches!(old_type,"hinge"|"ball");
        joints.push(if is_geometric{json!({"bend_deg":raw["bend"],"axis":raw["axis"],"type":old_type})}else{json!({"bend_deg":null,"axis":null,"type":"hinge"})});
    }
    if !a["joints"].is_null(){out.insert("joints".into(),json!(joints));}
    if !a["poses"].is_null() {
        only(&a["poses"], &POSES,uid,"/articulation/poses")?;
        let poses = a["poses"].as_object().unwrap();
        let mut states = Map::new();
        for (name, pose) in poses {
            // A pose the animator never asks this limb for would do nothing.
            if !wing&&matches!(name.as_str(),"stand"|"move"){return Err(refusal("rig.poseRole",uid,&format!("/articulation/poses/{}",pointer(name)),"ground pose name is restricted to wing metadata",Some(json!(name)),json!({"enum":["air","water","stowed"]})));}
            // Follow names to the end, so a loop or a missing pose is an error here.
            let mut at = pose;
            let mut hops = 0;
            while let Some(next) = at.as_str().filter(|s| !matches!(*s, "rest" | "flank")) {
                at = poses.get(next).ok_or_else(|| refusal("rig.unknownPose",uid,&format!("/articulation/poses/{}",pointer(name)),format!("unknown pose alias {next:?}"),Some(json!(next)),json!({"enum":poses.keys().collect::<Vec<_>>()})))?;
                hops += 1;
                if hops>poses.len(){return Err(refusal("rig.poseCycle",uid,&format!("/articulation/poses/{}",pointer(name)),"pose alias cycle",Some(pose.clone()),json!({"acyclicAliases":true})));}
            }
            let state = if at == "rest" { json!("rest") } else if at == "flank" {
                if !wing{return Err(refusal("rig.poseValue",uid,&format!("/articulation/poses/{}",pointer(name)),"flank pose applies only to wing metadata",Some(at.clone()),json!({"not":{"const":"flank"}})));}
                json!({"flank": true})
            } else {
                if !at.as_array().is_some_and(|x| x.len()==inner&&x.iter().all(Value::is_number)){return Err(refusal("rig.poseValue",uid,&format!("/articulation/poses/{}",pointer(name)),format!("expected {inner} bends"),Some(at.clone()),json!({"type":"array","minItems":inner,"maxItems":inner,"items":{"type":"number"}})));}
                json!({"bend": at})
            };
            if wing&&name=="air"&&state!="rest"{return Err(refusal("rig.airPose",uid,"/articulation/poses/air","wing air pose accepts rest",Some(pose.clone()),json!({"const":"rest"})));}
            states.insert(name.clone(), state);
        }
        if poses.get("stowed").is_some()&&!poses.iter().any(|(k,v)|k!="stowed"&&v=="stowed") {
            return Err(refusal("rig.unusedPose",uid,"/articulation/poses/stowed","stowed pose is not referenced",poses.get("stowed").cloned(),json!({"referenced":true})));
        }
        out.insert("states".into(), Value::Object(states));
    }
    if !a["sweptFlight"].is_null()&&!a["sweptFlight"].is_boolean(){return Err(refusal("recipe.invalidField",uid,"/articulation/sweptFlight","sweptFlight must be Boolean or null",a.get("sweptFlight").cloned(),json!({"type":["boolean","null"]})));}
    Ok(Some(Articulation{normalized:if a.is_null(){Value::Null}else{Value::Object(out)},intents}))
}

pub fn swept_flight(limb: &Value) -> bool { limb["articulation"]["sweptFlight"] == true }

#[cfg(test)]
mod tests {
    use super::*;
    fn wing(a: Value) -> Result<Option<Articulation>> { read(&json!({"uid": "wing", "role": "wing", "segments": [[1, 0, 0], [1, 0, 0.5], [1, 0, 0]], "articulation": a}), 3) }

    #[test]
    fn compact_each_is_inherited_and_equal_specificity_bends_are_rejected(){
        let v=json!({"uid":"lever","segments":[[1,0,0],[0,1,0],[0,0,1]],"articulation":{
            "each":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
            "first":{"type":"hinge","axis":[0,1,0],"min":-30,"max":30},
            "last":{"type":"fixed"},"joints":[null,{"type":"hinge","axis":[1,0,0],"bend":[-10,60]}]}});
        let a=read(&v,3).unwrap().unwrap();
        assert_eq!(a.intents[0].as_ref().unwrap().path,"articulation/first");
        assert_eq!(a.intents[1].as_ref().unwrap().path,"articulation/each");
        assert_eq!(a.intents[2].as_ref().unwrap().path,"articulation/joints/1");
        assert_eq!(a.intents[3].as_ref().unwrap().path,"articulation/last");
        let mut dup=v.clone();dup["bendLimits"]=json!([null,[-30,80]]);
        let d=read(&dup,3).unwrap_err().downcast::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.duplicateBend","/bendLimits/1"));
        assert_eq!(d.received,Some(json!([-30,80])));
        let mut bad=v;bad["bendLimits"]=json!([null,null,[0,10]]);
        let d=read(&bad,3).unwrap_err().downcast::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.bendLimitCount","/bendLimits"));
        assert_eq!(d.allowed["maxItems"],json!(2));
    }
    #[test]
    fn poses_follow_names_and_mistakes_say_what_to_fix() {
        let ok = wing(json!({"root": [0, 150], "joints": [{"bend": [10, 115]}, {}], "poses": {"stand": "stowed", "stowed": [74, 56], "air": "rest"}})).unwrap().unwrap();
        assert_eq!(ok["states"], json!({"stand": {"bend": [74, 56]}, "stowed": {"bend": [74, 56]}, "air": "rest"}));
        assert!(read(&json!({"uid": "leg"}), 3).unwrap().is_none());
        for (bad, code, path) in [
            (json!({"pose": {}}), "recipe.unknownField","/articulation/pose"),
            (json!({"root": [90, 10]}), "rig.invalidLimit","/articulation/root"),
            (json!({"joints": [{}]}), "rig.innerJointCount","/articulation/joints"),
            (json!({"joints": [{"axis": [0, 0, 0]}, {}]}), "rig.invalidFrame","/articulation/joints/0/axis"),
            (json!({"joints": [{"type": "saddle"}, {}]}), "recipe.invalidField","/articulation/joints/0/type"),
            (json!({"poses": {"stand": "stowed"}}), "rig.unknownPose","/articulation/poses/stand"),
            (json!({"poses": {"stand": "move", "move": "stand"}}), "rig.poseCycle","/articulation/poses/stand"),
            (json!({"poses": {"stowed": [74]}}), "rig.poseValue","/articulation/poses/stowed"),
            (json!({"poses": {"nap": "rest"}}), "recipe.unknownField","/articulation/poses/nap"),
            (json!({"poses": {"air": [10, 20]}}), "rig.airPose","/articulation/poses/air"),
            (json!({"poses": {"stowed": [10, 20]}}), "rig.unusedPose","/articulation/poses/stowed"),
            (json!({"joints": [{"axis": [2, 0, 0.1]}, {}]}), "rig.bendAxis","/articulation/joints/0/axis"),
            (json!({"joints": [{"axis": [0, 1, 0], "type": "ball"}, {}]}), "rig.invalidLimit","/articulation/joints/0/axis"),
            (json!({"sweptFlight": "yes"}), "recipe.invalidField","/articulation/sweptFlight"),
        ] {
            let e = wing(bad).unwrap_err().downcast::<Diagnostic>().unwrap();
            assert_eq!((e.code,e.path.as_str()),(code,path));
        }
        for (pose,code,path) in [(json!({"stowed":"flank"}),"rig.poseValue","/articulation/poses/stowed"),(json!({"stand":[10,20]}),"rig.poseRole","/articulation/poses/stand")] {
            let e=read(&json!({"uid":"arm","role":"arm","articulation":{"poses":pose}}),3).unwrap_err().downcast::<Diagnostic>().unwrap();
            assert_eq!((e.code,e.path.as_str()),(code,path));
        }
    }
}
