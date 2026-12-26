//! Frozen native UV provenance is not a substitute for reconstructing a
//! surface carrier's pose from its original construction patch.
mod common;
use gb_core::Recipe;
use gb_tools::{pipeline,BuildOptions,gates};
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn native_surface_trajectory_is_partial_and_invalid_uv_is_not_waived(){
    let mut r=common::seal();
    r["rig"]["glides"]=json!({"girdle":{"bone":"fin_0","pair":true,"end":"free","along":{"way":[0,1,0],"range":[-0.1,0.1]}}});
    r["motion"]=json!({"include":["row"],"clips":{"row":{"from":"rest","ground":false,"loop":false,"length":1,
        "tracks":{"bone:fin_0_L.glide":[[0,0],[0.5,0.04],[1,0]]}}}});
    let recipe=Recipe::from_value(r).unwrap();
    let b=pipeline::build_asset(&recipe,&BuildOptions{dense:true,texture:64,ao_rays:4,..Default::default()}).unwrap();
    let mut g=GlbAsset::load(&b.glb).unwrap();
    let report=gates::export_clip_gates(&g,&["row".into()]).unwrap();
    assert_eq!(report["jointLimitContract"]["status"],"partial","{report}");
    assert_eq!(report["jointLimitContract"]["blocking"],false);
    assert!(report["clips"]["row"]["jointLimits"].as_array().unwrap().iter().any(|r|r["status"]=="unmeasuredNativeSurface"&&r["measured"]==false));
    let mut changed=recipe.clone();
    changed.0["limbs"][0]["connect"]=json!({"mode":"clear","to":"body"});
    let report=gates::check_some(&b.glb,&changed,&json!({"errors":0}),None,&["clips"]).unwrap();
    assert_eq!(report["jointLimitContract"]["sourceMatch"],false);
    let carrier=g.glb.json["animations"][0]["extras"]["globberator"]["jointMotionProvenance"]["surfaceGlides"][0]["node"].as_u64().unwrap() as usize;
    let mut conflict=GlbAsset::load(&b.glb).unwrap();
    conflict.glb.json["scenes"][0]["extras"]["globberator"]["jointMotionContract"]["rows"][carrier]["intent"]["translation"]["source"]=json!("/rig/constraints/carrier");
    let report=gates::export_clip_gates(&conflict,&["row".into()]).unwrap();
    assert_eq!(report["jointLimitContract"]["status"],"malformed");
    assert_eq!(report["jointLimitContract"]["blocking"],true);
    g.glb.json["animations"][0]["extras"]["globberator"]["jointMotionProvenance"]["surfaceGlides"][0]["keys"][0][1]=json!(100.);
    let report=gates::export_clip_gates(&g,&["row".into()]).unwrap();
    assert_eq!(report["jointLimitContract"]["blocking"],true,"{report}");
    assert_eq!(report["clips"]["row"]["pass"],false);
}
