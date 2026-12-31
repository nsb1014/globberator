//! Regression coverage for the documented part root reach #244.
//! Test both layout semantics and actual exported geometry; not report-string-only.
use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_tools::{build_asset, BuildOptions};
use serde_json::{json, Value};

fn blank(name: &str) -> Value {
    let mut r = gb_tools::ops::new_recipe(name, "blank").unwrap();
    r["clay"]["voxel"] = json!(0.024);
    r
}
fn build(v: Value) -> Vec<u8> {
    let a = build_asset(&Recipe::from_value(v).unwrap(), &BuildOptions {
        anim: false, dense: true, triangles: vec![6000], texture: 64, ao_rays: 2,
        checks: gb_tools::checks::Plan::none(), ..Default::default()
    }).unwrap();
    assert_eq!(&a.glb[..4], b"glTF");
    a.glb
}
fn bin(glb: &[u8]) -> &[u8] {
    let at = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    assert_eq!(&glb[at + 4..at + 8], b"BIN\0");
    &glb[at + 8..]
}

#[test]
fn part_root_reach_controls_its_join_and_rejects_wrong_types() {
    let mut r = blank("root-reach");
    r["parts"] = json!([{"uid":"probe","part":"prims","mount":{"bind":["r0","r1",0.5],"theta":90,"depth":0.7},
        "params":{"chain":[[0,0,0],[0,0.12,0]],"shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.12,0],"r":[0.05,0.018]}]}}]);
    let reach = |v: &Value| {
        let lay = gb_rig::layout(&Recipe::from_value(v.clone()).unwrap()).unwrap();
        let i = lay.join_bones.iter().position(|b| b == "probe").expect("boned part has a join");
        lay.joins[i].reach
    };
    let default = reach(&r);
    assert!(default > 0.);
    r["parts"][0]["rootReach"] = json!(0.8);
    let authored = reach(&r);
    assert!((authored / default - 2.4).abs() < 1e-9, "{default} -> {authored}");
    assert!(!bin(&build(r.clone())).is_empty());
    for bad in [json!("0.8"), Value::Null, json!(true), json!([0.8])] {
        r["parts"][0]["rootReach"] = bad;
        let err = Recipe::from_value(r.clone()).unwrap_err();
        let d = err.downcast_ref::<Diagnostic>().expect("typed diagnostic");
        assert_eq!(d.path, "/parts/0/rootReach");
        assert_eq!(d.code, "recipe.invalidField");
    }
}
