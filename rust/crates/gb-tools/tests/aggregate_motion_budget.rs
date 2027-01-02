//! Aggregate planning uses real resolved rigs, but never allocates a frame.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use serde_json::{json,Value};
use gb_core::Recipe;

#[test]
fn aggregate_budget_counts_selected_clips_before_recording_on_both_rigs(){
    let radial=json!({"format":"globberator.recipe","name":"budget radial",
        "body":common::star(2,false),"clay":{"voxel":0.02},"motion":{"clips":{}}});
    for (kind,mut recipe) in [("spine",bodies::walker("budget walker")),("core",radial)]{
        // The mesh is only assembled once; the plans never bake any motion.
        recipe["motion"]=json!({"fps":30,"clips":{}});
        let asset=gb_rig::assemble(&Recipe::from_value(recipe.clone()).unwrap(),&Default::default()).unwrap();
        assert_eq!(asset.layout.spine.is_some(),kind=="spine");
        let clips:serde_json::Map<String,Value>=(0..5000).map(|i|
            (format!("clip_{i:04}"),json!({"from":"rest","length":60,"tracks":{},"loop":true}))).collect();
        recipe["motion"]["clips"]=Value::Object(clips);
        let recipe=Recipe::from_value(recipe).unwrap();
        let selected:Vec<_>=(0..200).map(|i|format!("clip_{i:04}")).collect();
        let plan=|only:Option<&[String]>|->anyhow::Result<usize>{
            if asset.layout.spine.is_some(){
                Ok(gb_motion::dispatch::select(&asset,&recipe,only,false)?.1.len())
            }else{Ok(gb_motion::core_body::plan(&asset,&recipe,only,false)?.len())}
        };
        assert_eq!(plan(Some(&selected)).unwrap(),200,"{kind}");
        let error=plan(None).unwrap_err();let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.aggregateBudget");assert!(d.path.starts_with("/motion/clips/clip_"));let r=d.received.as_ref().unwrap();assert!(r["keys"].as_u64().unwrap()>4_000_000||r["bytes"].as_u64().unwrap()>768*1024*1024);assert_eq!(d.allowed["properties"]["keys"]["maximum"],4_000_000);assert_eq!(d.allowed["properties"]["bytes"]["maximum"],768*1024*1024);
    }
}
