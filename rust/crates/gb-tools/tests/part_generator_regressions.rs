//! Regression coverage for the small documented generator mismatches #244–246.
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

#[test]
fn blob_roll_turns_anisotropic_geometry_and_mirrors() {
    let mut params = json!({"radii":[0.07,0.12,0.05]});
    let primitive = |p: &Value, side| gb_parts::blob::blob("probe", side, "", [0.;3], "host", p).primitives.remove(0);
    let start = primitive(&params, 1.);
    params["roll"] = json!(90);
    let rolled = primitive(&params, 1.);
    let point = [0.10,0.,0.];
    assert!(start.sdf(point) > 0. && rolled.sdf(point) < 0., "roll tips the long axis across x");
    params["offset"] = json!([0.015,0.03,0.02]);
    params["roll"] = json!(37);
    params["pitch"] = json!(15);
    params["yaw"] = json!(10);
    let left = primitive(&params, 1.);
    let right = primitive(&params, -1.);
    for p in [[0.08,0.04,0.01],[-0.03,0.10,0.05],[0.02,-0.05,-0.02]] {
        let a = left.sdf(p);
        let b = right.sdf([-p[0],p[1],p[2]]);
        assert!((a-b).abs() < 1e-12, "mirror distance at {p:?}: {a}, {b}");
    }
    params["roll"] = json!(0);
    let explicit = primitive(&params, 1.);
    params.as_object_mut().unwrap().shift_remove("roll");
    let omitted = primitive(&params, 1.);
    for p in [[0.08,0.04,0.01],[-0.03,0.10,0.05],[0.02,-0.05,-0.02]] {
        assert_eq!(explicit.sdf(p), omitted.sdf(p));
    }
    let mut r = blank("blob-roll");
    r["parts"] = json!([{"uid":"probe","part":"blob","mount":{"bind":["r0","r1",0.5],"theta":90,"depth":1},
        "params":{"radii":[0.07,0.12,0.05],"offset":[0,0.05,0],"pitch":15,"yaw":10,"roll":0,"blend":0.02}}]);
    let before = build(r.clone());
    r["parts"][0]["params"]["roll"] = json!(45);
    let after = build(r);
    assert_ne!(bin(&before), bin(&after), "nonzero roll changes the exported binary geometry");
}

#[test]
fn profile_body_fixture_builds_and_fields_resolve() {
    let card = gb_tools::cmd::dispatch(&["describe".into(), "--part".into(), "profile_body".into()]).unwrap();
    assert_eq!(card["id"], "profile_body");
    assert_eq!(card["fields"], "describe --field body.params.profile_body");
    for key in ["profile", "samples", "blend"] {
        let path = format!("body.params.profile_body.{key}");
        let fact = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), path.clone()]).unwrap();
        assert_eq!(fact["field"], path);
        assert!(fact["fact"].is_string(), "{fact}");
    }
    let mut r = blank("described-profile");
    r["body"] = serde_json::from_str(include_str!("fixtures/profile_body.json")).unwrap();
    assert!(!bin(&build(r)).is_empty());
    let blob = gb_tools::ops::describe_part("blob").unwrap();
    assert_eq!(blob["fields"], "describe --field parts.params.blob");
    for key in ["pitch","yaw","roll"] {
        let fact = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), format!("parts.params.blob.{key}")]).unwrap();
        assert!(fact["fact"].as_str().unwrap().contains("degrees"), "{fact}");
    }
}
