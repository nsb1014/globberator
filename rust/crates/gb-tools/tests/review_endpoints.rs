//! One-shot terminal poses and actual sampled moments, without the retired
//! interval-persistence heuristic, quality warning threshold or check cache.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use common::{cli,scratch,write_json};
use serde_json::{json,Value};
use std::path::Path;
fn build(dir:&Path,r:&Value,extra:&[&str])->Value{
    let p=dir.join("walker.json");write_json(&p,r);
    let out=dir.join("built");
    let mut args=vec!["build",p.to_str().unwrap(),"--dense","--texture","128","--ao-rays","4","--out",out.to_str().unwrap()];
    args.extend_from_slice(extra);cli(&args).unwrap()
}
fn show(dir:&Path,b:&Value,name:&str,mode:&str,clip:Option<&str>,time:Option<f64>)->Value {
    let out=dir.join(name);let time=time.map(|t|t.to_string());
    let mut args=vec!["render","--glb",b["glb"].as_str().unwrap(),"--show",mode,"--size","160x120","--out",out.to_str().unwrap()];
    if mode=="overlap"&&name!="mild-overlap"{args.extend(["--between","body,hind_L"]);}
    if let Some(c)=clip{args.extend(["--clip",c]);}if let Some(t)=&time{args.extend(["--time",t]);}
    let r=cli(&args).unwrap();assert!(r.get("pass").is_none()&&r["show"].get("pass").is_none(),"{r}");r["show"].clone()
}
fn depth(s:&Value)->f64{s["measurement"]["peakDepth"].as_f64().unwrap_or(0.)}
fn walker() -> Value {
    let mut r = bodies::walker("review endpoints");
    // Same stock real body and same legal hind swing at the held and final
    // poses. The final-only clip reaches it after the last 15Hz sample.
    let clip = |keys: Value, looping| json!({
        "from":"rest","length":1,"loop":looping,"ground":false,
        "tracks":{"bone:hind_upper_L.rotation":keys}
    });
    r["motion"] = json!({"fps":30,"include":["held","endpoint","loop","clear","mild"],"clips":{
        "held": clip(json!([[0,0,0,0],[0.5,-80,0,0],[1,-80,0,0]]),false),
        "endpoint": clip(json!([[0,0,0,0],[0.97,0,0,0],[1,-80,0,0]]),false),
        "loop": clip(json!([[0,-80,0,0],[0.5,0,0,0],[1,-80,0,0]]),true),
        "clear": clip(json!([[0,0,0,0],[1,0,0,0]]),false),
        "mild": clip(json!([[0,0,0,0],[0.97,0,0,0],[1,80,0,0]]),false)
    }});
    r["expectations"]["clips"] = json!(["held","endpoint","loop","clear","mild"]);
    r
}

#[test]
fn actual_endpoints_remain_measured_without_persistence_claims() {
    let dir=scratch("review-endpoints");let b=build(&dir,&walker(),&[]);
    let glb=gb_render::scene::GlbAsset::load(&std::fs::read(b["glb"].as_str().unwrap()).unwrap()).unwrap();
    let pose=|clip|glb.scene(0,Some(clip),1.,false).unwrap().meshes.remove(0).positions;
    let (held,end)=(pose("held"),pose("endpoint"));
    let loop_keys=common::glb_clip_times(Path::new(b["glb"].as_str().unwrap()),"loop");
    assert!(!loop_keys.is_empty());
    assert!(held.iter().zip(&end).all(|(a,b)|(a-b).abs()<1e-5));
    let final_view=show(&dir,&b,"endpoint-overlap","overlap",Some("endpoint"),None);
    assert_eq!(final_view["time"],1.0);
    assert_eq!(final_view["sampling"]["times"].as_array().unwrap().last().unwrap(),&json!(1.));
    assert!(final_view["sampling"]["sampledCount"].as_u64().unwrap()>=31);
    assert!(depth(&final_view)>0.,"actual final skin penetrates: {final_view}");
    let held_view=show(&dir,&b,"held-overlap","overlap",Some("held"),Some(1.));
    assert!((depth(&held_view)-depth(&final_view)).abs()<1e-5,"identical final poses: {held_view} {final_view}");
    let loop_view=show(&dir,&b,"loop-overlap","overlap",Some("loop"),Some(0.));
    assert!(depth(&loop_view)>0.,"actual loop start is the penetrated pose");
    let loop_auto=show(&dir,&b,"loop-samples","overlap",Some("loop"),None);
    let samples=loop_auto["sampling"]["times"].as_array().unwrap();
    assert!(loop_keys.iter().all(|key|samples.iter().any(|t|(t.as_f64().unwrap()-key).abs()<1e-6)),
        "inspect actual loop keys rather than a theoretical persistence interval");
    let mild=show(&dir,&b,"mild-overlap","overlap",Some("mild"),Some(1.));
    let rest=show(&dir,&b,"rest-overlap","overlap",None,None);
    let clear=show(&dir,&b,"clear-overlap","overlap",Some("clear"),Some(1.));
    assert!((depth(&clear)-depth(&rest)).abs()<1e-5,"identical rest skin has the same raw measurement");
    assert_eq!(mild["sampling"]["sampledCount"],1);
    assert!(depth(&mild)>0.||mild["measurement"]["largestPairEstimate"].as_f64().unwrap()>0.,
        "a light actual sampled contact must not vanish: {mild}");
    for r in [&final_view,&held_view,&loop_view,&mild,&clear] {
        assert!(r.get("pass").is_none()&&r["measurement"].get("severity").is_none());
        assert!(r["measurement"].get("broadSampleSeconds").is_none());
    }
    let stretch=show(&dir,&b,"final-stretch","stretch",Some("endpoint"),None);
    assert_eq!(stretch["time"],1.0);assert_eq!(stretch["sampling"]["times"].as_array().unwrap().last().unwrap(),&json!(1.));
    let end=show(&dir,&b,"end-stretch","stretch",Some("endpoint"),Some(1.));
    let held=show(&dir,&b,"held-stretch","stretch",Some("held"),Some(1.));
    let max=|s:&Value|s["measurement"]["maximumPrincipalRatio"].as_f64().unwrap();
    let min=|s:&Value|s["measurement"]["minimumPrincipalRatio"].as_f64().unwrap();
    assert!(max(&end)>1.&&min(&end)<0.95,"real final skin stretch and squeeze: {end}");
    assert!((max(&end)-max(&held)).abs()<1e-5&&(min(&end)-min(&held)).abs()<1e-5);
    let clear=show(&dir,&b,"clear-stretch","stretch",Some("clear"),Some(1.));
    assert!((max(&clear)-1.).abs()<1e-5&&(min(&clear)-1.).abs()<1e-5,"{clear}");
    // The same selected query is deterministic; there is no quality-result
    // cache or aggregate clearance to re-test.
    let again=show(&dir,&b,"repeated-end","overlap",Some("endpoint"),Some(1.));
    assert_eq!(again["measurement"],show(&dir,&b,"other-end","overlap",Some("endpoint"),Some(1.))["measurement"]);
}

#[test]
fn static_selected_views_do_not_claim_clip_clearance() {
    let dir=scratch("review-no-clips");let mut r=walker();r.as_object_mut().unwrap().remove("expectations");
    let b=build(&dir,&r,&["--no-anim"]);
    let g=gb_render::scene::GlbAsset::load(&std::fs::read(b["glb"].as_str().unwrap()).unwrap()).unwrap();
    assert!(g.animation_names().is_empty());
    for metric in ["overlap","stretch"]{
        let v=show(&dir,&b,metric,metric,None,None);
        assert_eq!(v["sampling"]["method"],"rest");assert_eq!(v["sampling"]["sampledCount"],1);
        assert!(v["clip"].is_null()&&v.get("pass").is_none());
    }
    let e=cli(&["render","--glb",b["glb"].as_str().unwrap(),"--show","stretch","--clip","endpoint",
        "--out",dir.join("missing").to_str().unwrap()]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("render.unknownClip","--clip",Some(json!("endpoint"))));
    assert_eq!(d.allowed["enum"],json!([]));
}
