//! Authored numeric types: find every numeric leaf in representative structural
//! recipes automatically. No new field-by-field list in the regression test.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::{diagnostic::{pointer, Diagnostic}, Recipe};
use serde_json::{json, Value};

fn numeric_paths(v: &Value, path: &str, out: &mut Vec<String>) {
    match v {
        Value::Number(_) => out.push(path.to_string()),
        Value::Array(a) => for (i, v) in a.iter().enumerate() { numeric_paths(v, &format!("{path}/{i}"), out); },
        Value::Object(o) => for (k, v) in o { numeric_paths(v, &format!("{path}/{}", pointer(k)), out); },
        _ => {}
    }
}
fn check(v: Value) -> anyhow::Result<()> { let recipe = Recipe::from_value(v)?; gb_rig::layout(&recipe).map(|_| ()) }
fn bad_at(base: &Value, at: &str, v: Value) {
    let mut r = base.clone();
    *r.pointer_mut(at).unwrap() = v;
    let err = check(r).expect_err(at);
    let d = err.downcast_ref::<Diagnostic>().unwrap_or_else(|| panic!("{at}: {err:#}"));
    assert_eq!(d.path, at, "{err:#}");
}
fn blank(name: &str) -> Value {
    let mut r = gb_tools::ops::new_recipe(name, "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r
}
fn walker() -> Value {
    let mut r = bodies::walker("numbers-walker");
    // Scope A: motion/constraint numeric types have their own readers (B).
    r["motion"] = json!({"clips":{}});
    r["expectations"]["clips"] = json!([]);
    r["rig"].as_object_mut().unwrap().shift_remove("constraints");
    for l in r["limbs"].as_array_mut().unwrap() { l.as_object_mut().unwrap().shift_remove("articulation"); }
    r["clay"]["smoothing"] = json!(1);
    r["clay"]["weightFalloff"] = json!(0.025);
    r["limbs"][0]["girdle"] = json!([0.01, 0.04, 0.02]);
    r["limbs"][0]["girdleWidth"] = json!(0.8);
    r["limbs"][0]["girdleFollow"] = json!(0.5);
    r["limbs"][0]["scale"] = json!(0.9);
    r["limbs"][0]["rootOffset"] = json!([0.01, 0., 0.]);
    r["limbs"][0]["rootReach"] = json!(0.2);
    r["limbs"][0]["blend"] = json!(0.01);
    r["limbs"][0]["articulation"] = json!({"root":[0,120]});
    r
}
fn forms() -> Value {
    let mut r = blank("numbers-forms");
    r["body"]["params"] = json!({"samples":36,"blend":0.017,"caps":{"start":{"mode":"round","extent":0.03},"end":"flat"}});
    r["parts"] = json!([
        {"uid":"form","part":"prims","mount":{"bind":["r0","r1",0.5],"theta":90,"depth":0.75},"params":{
          "offset":[0.01,0.01,0.01],"pitch":15,"yaw":10,"roll":-8,"tone":0.3,"blend":0.01,
          "chain":[[0,0,0],[0,0.06,0.008],[0,0.12,0.02]],"shapes":[
            {"type":"ellipsoid","center":[0,0.03,0.01],"radii":[0.018,0.05,0.035],"pitch":15,"yaw":-10,"roll":10,"tone":0.15,"blend":0.012,"bone":1},
            {"type":"cone","a":[0,0.04,0],"b":[0,0.09,0.03],"r":[0.019,0.009],"tone":0.35,"blend":0.009},
            {"type":"loft","rings":[[0,0,0,0.023,0.021],[0,0.04,0.008,0.02,0.012],[0,0.085,0.02,0.009,0.007]],"across":[1,0,0],"blend":0.008},
            {"type":"sweep","path":[[0,0.03,0.01],[0,0.075,0.035],[0.03,0.11,0.06]],"r":[0.009,0.006,0.004],"blend":0.002},
            {"type":"sweep","coil":{"turns":0.75,"radius":0.023,"shrink":0.75,"rise":0.009},"r":0.005,"center":[0.01,0,0],"ridges":{"count":3,"height":0.1},"tone":0.15},
            {"type":"plate","length":0.05,"width":0.035,"thickness":0.006,"bend":20,"cup":15,"outline":[[0,0.5],[0.5,1],[1,0]],"segments":[5,3],"center":[0.04,0.04,0.01],"bone":2,"tone":0.2}]}},
        {"uid":"spots","part":"prims","mount":{"bind":["r0","r1",0.2],"theta":80,"depth":0.6},"params":{"pitch":5,"shapes":[{"type":"ellipsoid","center":[0,0.01,0],"radii":[0.025,0.04,0.025],"tone":0.2}]},"row":{"count":3,"seed":2,"to":[{"t":0.5,"mount":{"bind":["r0","r1",0.35]}},{"t":1,"mount":{"bind":["r0","r1",0.45]},"params":{"pitch":15,"shapes":[{"tone":0.3}]}}],"vary":{"params":{"pitch":2,"shapes":[{"center":[0.001,null,0.002]}]}},"clump":{"size":2,"by":0.4}}},
        {"uid":"slide_probe","part":"prims","mount":{"bind":["r0","r1",0.75],"theta":90,"depth":0.6},"params":{"slide":{"axis":[0,0,1],"range":[-0.02,0.03]},"hinges":{"jaw":{"pivot":[0,0.025,0.03],"axis":[1,0,0],"angle":25,"role":"jaw"}},"contacts":{"contact~probe":[0,0.01,0.02]},"shapes":[{"type":"cone","hinge":"jaw","a":[0,0,0],"b":[0,0.02,0.08],"r":[0.03,0.015]}]}},
        {"uid":"bead","part":"blob","on":"form","mirror":false,"offset":[0.03,0.04,0.02],"params":{"radii":[0.025,0.035,0.04],"offset":[0.01,0.02,0.03],"pitch":15,"yaw":10,"roll":5,"blend":0.012,"tone":0.3}}
    ]);
    r
}
fn profiles() -> Value {
    let mut r = blank("numbers-profile");
    r["body"] = json!({"part":"profile_body","params":{"samples":36,"blend":0.02,"profile":[[0.58,-0.5,0.42,-0.5,0.06],[0.66,-0.12,0.34,-0.12,0.12],[0.65,0.14,0.35,0.14,0.14],[0.56,0.5,0.44,0.5,0.06]]}});
    r["parts"] = json!([
        {"uid":"head","part":"profile_head","mount":{"bind":["r0","r1",0.9],"theta":0,"depth":0},"params":{
            "trace":{"scale":200,"origin":[40,20]},"size":0.6,"pitch":5,"blend":0.02,
            "sections":[[5,15,25,3],[20,5,35,15],[40,10,30,12]],"roundness":{"base":2,"boosts":[[20,5,0.4]]},
            "crease":{"line":[[5,40],[20,20]],"xmax":30,"center":20,"width":8,"terms":[[0,2,0.4]]},"bumps":[[15,16,0.4,3,2]],
            "features":[{"name":"eye","paired":true,"radii":[3,2,1.5],"x":20,"y":14,"inset":0.2,"blend":1,"tone":0.1}]}},
        {"uid":"ear","part":"drop_ear","on":"head","params":{"trace":{"scale":200,"origin":[40,20]},"levels":[[5,26,40,14,2],[20,27,45,13,1.8],[35,31,42,12,0.8]],"extraLevels":[12],"foldScale":0.7,"trailingCurl":0.6,"billowScale":0.5,"pivot":[34,8,14],"rest":{"splay":3,"swing":4},"clearance":false,"tone":0.2}}
    ]);
    r
}
fn late() -> Value {
    let mut r = blank("numbers-late");
    r["parts"] = json!([
        {"uid":"vol","part":"volume","params":{"anchors":[{"station":"r0","at":[0.04,0.03,0]},{"station":"r1","at":[0.04,0.03,0]}],"width":[[0,0.02],[0.5,0.035],[1,0.018]],"depth":0.022,"taper":0.75,"blend":0.008,"order":2,"samples":24,"tone":0.3,"bulge":[{"at":0.4,"spread":0.3,"amount":0.005,"toward":"up"}]}},
        {"uid":"mem","part":"membrane","params":{"rails":[[{"station":"r0","at":[0,0.06,0]},{"station":"r1","at":[0,0.06,0]}],[{"station":"r0","at":[0,0.15,0]},{"station":"r1","at":[0,0.15,0]}]],"thickness":0.004,"edge":0.005,"columns":8,"rows":4,"billow":0.1,"tone":0.4,"support":0.5}}
    ]);
    r
}
fn radial() -> Value {
    let mut r = blank("numbers-radial");
    r.as_object_mut().unwrap().shift_remove("spine");
    r["rig"] = json!({});
    r["body"] = json!({"part":"radial_body","params":{"arms":4,"blend":0.005,"tone":0.4,"offset":[0,0.02,0],"pitch":0,"yaw":0,"roll":0,"shapes":[{"type":"ellipsoid","center":[0,0.06,0],"radii":[0.13,0.06,0.13]}]}});
    r
}
#[test]
fn every_structural_number_in_representative_recipes_rejects_a_quote_at_its_path() {
    let mut count = 0;
    for base in [walker(), forms(), profiles(), late(), radial()] {
        check(base.clone()).unwrap_or_else(|e| panic!("valid test recipe {}: {e:#}", base["name"]));
        let mut paths = Vec::new();
        numeric_paths(&base, "", &mut paths);
        for at in &paths { let n = base.pointer(at).unwrap(); bad_at(&base, at, json!(n.to_string())); count += 1; }
    }
    assert!(count > 250, "only {count} numeric leaves tested");
    eprintln!("{count} structural numeric leaves rejected quoted numbers at their own path");
}
#[test]
fn wrong_types_on_scalars_and_members_and_valid_unions_and_null_disables() {
    let r = walker();
    for at in ["/clay/voxel", "/clay/smoothing", "/limbs/0/mount/bind/2", "/limbs/0/tip/params/shapes/0/rings/0/3", "/parts/0/params/radii/0"] {
        for bad in [Value::Null, json!(true), json!([0.1])] { bad_at(&r, at, bad); }
    }
    let r = forms();
    for at in ["/parts/0/params/chain/1/1", "/parts/0/params/shapes/0/bone", "/parts/0/params/shapes/1/r/0", "/parts/0/params/shapes/2/rings/1/3", "/parts/0/params/shapes/5/thickness", "/parts/2/params/contacts/contact~0probe/1"] {
        for bad in [Value::Null, json!(true), json!([0.1])] { bad_at(&r, at, bad); }
    }
    let mut forms = forms();
    forms["parts"][0]["params"]["shapes"][4]["r"] = json!([0.005]);
    forms["parts"][0]["params"]["shapes"][5]["bend"] = json!(0.0);
    forms["parts"][0]["params"]["shapes"][5].as_object_mut().unwrap().shift_remove("thickness");
    check(forms).unwrap();
    let mut auto = walker();
    auto["limbs"][0]["sections"] = json!([{ "at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07 },{ "at": 0.2, "front": 0.08, "back": 0.07, "out": 0.06 },{ "at": 1, "front": 0.05, "back": 0.04, "out": 0.05 }]);
    auto["limbs"][0]["tip"] = json!({"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,-0.01458,-0.00729],"radii":[0.02187,0.01458,0.02187]},{"type":"ellipsoid","center":[0,-0.01458,0.02916],"radii":[0.0243,0.01458,0.05346]}],"contacts":{"heel":[0,-0.02916,-0.00729],"toe":[0,-0.02916,0.06803999999999999]}},"forward":null,"up":null});
    auto["limbs"][0]["sectionsFront"] = Value::Null;
    check(auto.clone()).unwrap(); // explicit reset to automatic axes
    auto["limbs"][0]["sectionsFront"] = json!([0,0,1]);
    bad_at(&auto,"/limbs/0/sectionsFront/2",Value::Null);
    auto["limbs"][0]["tip"]["forward"] = json!([0,0,1]);
    bad_at(&auto,"/limbs/0/tip/forward/2",Value::Null);
    let mut w = walker();
    w["limbs"][0]["tip"] = Value::Null;
    w["limbs"][0]["skinSpread"] = Value::Null;
    w["limbs"][0]["sections"] = Value::Null;
    w["limbs"][0]["articulation"]["root"] = Value::Null;
    check(w).unwrap();
    let mut p = profiles();
    p["parts"][0]["params"]["roundness"] = Value::Null;
    p["parts"][0]["params"]["crease"] = Value::Null;
    check(p).unwrap();
    let mut l = late(); l["parts"][0]["params"]["width"] = json!(0.03); check(l).unwrap();
}
#[test]
fn a_warm_try_bench_rejects_the_edited_recipe_without_losing_its_valid_cache() {
    let base = blank("numbers-warm");
    let args = gb_tools::try_edit::TryArgs { width: 160, height: 120, views: vec!["side".into()], voxel: Some(0.04), ..Default::default() };
    let mut bench = gb_tools::try_edit::Bench::default();
    assert_eq!(bench.draw(None, &base, &args, false).unwrap().report["reusedCreature"], false);
    assert_eq!(bench.draw(None, &base, &args, false).unwrap().report["reusedCreature"], true);
    let mut invalid = base.clone();
    invalid["clay"]["voxel"] = json!("0.02");
    let e = match bench.draw(None, &invalid, &args, false) { Err(e) => e, Ok(_) => panic!("malformed recipe passed the warm try bench") };
    assert_eq!(e.downcast_ref::<Diagnostic>().unwrap().path, "/clay/voxel");
    assert_eq!(bench.draw(None, &base, &args, false).unwrap().report["reusedCreature"], true);
}
