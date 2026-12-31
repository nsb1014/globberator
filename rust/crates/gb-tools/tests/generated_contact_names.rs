//! The naming report ignores engine-generated contacts, not author names.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

fn build(r: &Recipe) -> gb_tools::pipeline::BuildResult {
    gb_tools::build_asset(r, &gb_tools::BuildOptions {
        anim: false, texture: 128, ao_rays: 1, triangles: vec![3000], checks: gb_tools::checks::Plan::none(), ..Default::default()
    }).unwrap()
}

#[test]
fn naming_report_keeps_authored_contact_like_bones_and_user_sockets() {
    let mut raw = bodies::walker("naming");
    raw["skeleton"] = json!({"joints":[
        {"id":"author_contact","name":"contact_author_L_heel","parent":"root","at":[0,0,0]},
        {"id":"odd_L","parent":"root","at":[0,0,0]}
    ]});
    raw["sockets"] = json!([{"name":"Bad_L_before","bone":"pelvis","at":[0,0,0]}]);
    let built = build(&Recipe::from_value(raw).unwrap());
    let glb = GlbAsset::load(&built.glb).unwrap();
    let nodes = glb.glb.json["nodes"].as_array().unwrap();
    let issues = built.report["namingIssues"].as_array().unwrap();
    let has = |s: &str| issues.contains(&Value::String(s.into()));
    for s in ["contact_author_L_heel: not lower snake case",
        "contact_author_L_heel: side marker must be the suffix",
        "odd_L: no mirrored odd_R",
        "socket_Bad_L_before: not lower snake case",
        "socket_Bad_L_before: side marker must be the suffix"] {
        assert!(has(s), "lost authored warning {s}: {issues:?}");
    }
    let supports = built.sidecar["groundSupports"].as_array().unwrap();
    assert_eq!(supports.len(),4);
    for row in supports {
        for marker in ["heel","toe"] {
            let name = row[marker].as_str().unwrap();
            assert!(nodes.iter().any(|n|n["name"]==name), "lost exported marker {name}");
            assert!(!issues.iter().any(|s|s.as_str().unwrap().starts_with(name)), "generated warning for {name}");
        }
    }
    for name in ["contact_author_L_heel","socket_Bad_L_before","odd_L"] {
        assert!(nodes.iter().any(|n|n["name"]==name), "changed authored name {name}");
    }
}
