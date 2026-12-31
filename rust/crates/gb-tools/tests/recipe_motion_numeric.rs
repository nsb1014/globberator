//! Recipe-only previews must validate motion even when their creature cache
//! intentionally excludes motion, and even when no clip was requested.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::{diagnostic::Diagnostic, Recipe};
use serde_json::{json, Value};

fn walker() -> Value {
    let mut r = bodies::walker("motion-numeric");
    r["clay"]["voxel"] = json!(0.024);
    r["motion"]["fps"] = json!(12);
    r["motion"]["include"] = json!(["idle"]);
    r["motion"]["clips"]["unused/~wave"] = json!({"from":"rest","length":1,"ops":[{"op":"wave","id":"wave","chain":"spine","axis":"yaw","amp":8,"bias":4,"cycles":1,"phase":0.2,"growth":1.1,"wavelength":0.8,"start":0,"end":1,"ramp":0,"weight":1}]});
    r["limbs"][2]["dynamics"] = json!({"freq":1.2,"damping":0.75,"maxDeg":10});
    r
}
fn bad_at(base: &Value, at: &str, value: Value) {
    let mut r = base.clone(); *r.pointer_mut(at).unwrap() = value;
    let e = Recipe::from_value(r).expect_err(at);
    assert_eq!(e.downcast_ref::<Diagnostic>().unwrap().path, at);
}
#[test]
fn actual_stock_recipe_rejects_unselected_numeric_motion_before_layout() {
    let r = walker();
    gb_rig::layout(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    for at in ["/motion/fps","/motion/clips/walk/supportSchedule/duty","/motion/clips/walk/supportSchedule/period","/motion/clips/walk/supportSchedule/touchdownPhases/1","/motion/clips/unused~1~0wave/ops/0/amp","/motion/clips/unused~1~0wave/ops/0/wavelength","/limbs/2/dynamics/freq","/limbs/2/dynamics/damping","/limbs/2/dynamics/maxDeg","/limbs/0/articulation/each/cone","/limbs/0/articulation/each/axis/1"] {
        for bad in [json!(r.pointer(at).unwrap().to_string()), Value::Null, json!(true), json!([0.1])] { bad_at(&r,at,bad); }
    }
    let mut empty = r.clone(); empty["motion"]["include"] = json!([]);
    bad_at(&empty,"/motion/clips/unused~1~0wave/ops/0/amp",json!("8"));
    let mut frequency = r.clone(); frequency["motion"]["clips"]["walk"]["supportSchedule"].as_object_mut().unwrap().shift_remove("period");
    frequency["motion"]["clips"]["walk"]["supportSchedule"]["frequencyHz"] = json!(1.0 / 1.1);
    gb_rig::layout(&Recipe::from_value(frequency).unwrap()).unwrap();
}
#[test]
fn warm_native_try_refuses_bad_motion_without_losing_valid_geometry_cache() {
    let base = walker();
    let args = gb_tools::try_edit::TryArgs { width: 160, height: 120, views: vec!["side".into()], voxel: Some(0.048), ..Default::default() };
    let mut bench = gb_tools::try_edit::Bench::default();
    assert_eq!(bench.draw(None,&base,&args,false).unwrap().report["reusedCreature"],false);
    assert_eq!(bench.draw(None,&base,&args,false).unwrap().report["reusedCreature"],true);
    let mut bad = base.clone(); bad["motion"]["clips"]["unused/~wave"]["ops"][0]["amp"] = json!("8");
    let e = match bench.draw(None,&bad,&args,false) { Err(e) => e, Ok(_) => panic!("cached recipe-only try accepted malformed motion") };
    let d = e.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!(d.path,"/motion/clips/unused~1~0wave/ops/0/amp"); assert_eq!(d.id,"unused/~wave");
    assert_eq!(bench.draw(None,&base,&args,false).unwrap().report["reusedCreature"],true);
}
