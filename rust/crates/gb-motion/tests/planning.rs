use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_motion::{build_clips, dispatch::select};
use serde_json::json;

#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn walker() -> (Recipe, gb_rig::Asset) {
    let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
    recipe.0["clay"]["voxel"] = json!(0.019);
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    (recipe, asset)
}

#[test]
fn named_authored_plans_match_recording() {
    let (mut r,a)=walker();
    r.0["motion"]["clips"]["custom"]=json!({"tracks":{"bone:head.rotation":[[0,0,0,0],[1.7,2,0,0]]}});
    let requested=["walk","trot","run","custom"].map(String::from);
    let (_,plans)=select(&a,&r,Some(&requested),true).unwrap();
    let baked=build_clips(&a,&r,Some(&requested)).unwrap();
    assert_eq!(plans[3].report["duration"],1.7);
    for (p,c) in plans.iter().zip(baked) {
        assert_eq!(p.report,c.report["dispatch"]);
        assert!((p.report["duration"].as_f64().unwrap()-c.duration).abs()<1e-8,"{}",c.name);
        assert_eq!(p.report["base"],"rest");
        assert!(p.report["schedule"].is_null());
    }
}

#[test]
fn strict_planning_detects_unknown_and_retired_controls() {
    let (mut r,a)=walker();
    for (bad,reason) in [
        (json!({"tracks":{},"style":{"lft":0.5}}),"/motion/clips/action/style/lft"),
        (json!({"legs":{"hindleg":{"girdleCycl":3}}}),"motion.legacyControls: motion.clips.action.legs is retired"),
        (json!({"tracks":{"bone:gone.rotation":[[0,0,0,0]]}}),"bone:gone.rotation"),
        (json!({"supportSchedule":{"duty":"late"}}),"motion.removedSupportSchedule")
    ] {
        r.0["motion"]["clips"]=json!({"action":bad});
        let fault=select(&a,&r,Some(&["action".into()]),true).err().unwrap();
        assert!(format!("{fault:#}").contains(reason),"{fault:#}");
    }
}

#[test]
fn authored_travel_and_duration_reach_the_recorder_without_speed_clamping() {
    let (mut r,a)=walker();
    r.0["motion"]["clips"]=json!({"brisk":{"from":"rest","length":0.6,"loop":true,"rootMotion":[[0,0,0,0,0],[0.6,0,0,0.84,0]],"tracks":{}}});
    let names=["brisk".into()];
    let (_,plan)=select(&a,&r,Some(&names),true).unwrap();
    let clip=build_clips(&a,&r,Some(&names)).unwrap().remove(0);
    assert_eq!(&clip.report["dispatch"],&plan[0].report);
    assert_eq!(clip.report["authoredRootMotion"],true);
    assert_eq!(clip.report["travel"].as_array().unwrap().last().unwrap()[2],0.84);
    r.0["motion"]["clips"]["brisk"]["rootMotion"][1][0]=json!(0.5);
    let err=select(&a,&r,Some(&names),true).err().unwrap();
    assert!(err.to_string().contains("rootMotion") && err.to_string().contains("last key must equal"),"{err}");
}

#[test]
fn removed_generator_values_report_precise_paths_even_unselected() {
    let (mut r,a)=walker();
    r.0["motion"]["clips"]["gone/~"]=json!({"supportSchedule":{"duty":"late"}});
    let err=select(&a,&r,Some(&["walk".into()]),false).err().unwrap();
    let d=err.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!(d.code,"motion.removedSupportSchedule");
    assert_eq!(d.path,"/motion/clips/gone~1~0/supportSchedule");
    assert_eq!(d.id,"gone/~");
    assert!(d.fix.contains("globberator describe --field motion.clips.rootMotion"));
    r.0["motion"]["clips"].as_object_mut().unwrap().remove("gone/~");
    for (key,value,path) in [("style",json!({"bob":0}),"/motion/style/bob"),("wholeBody",json!(false),"/motion/wholeBody"),("walkSpeed",json!(1.),"/motion/walkSpeed")] {
        r.0["motion"][key]=value;
        let err=select(&a,&r,Some(&["walk".into()]),false).err().unwrap();
        let d=err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(d.code,"motion.removedGaitControl");assert_eq!(d.path,path);
        r.0["motion"].as_object_mut().unwrap().remove(key);
    }
}
