//! Authored holds crossing a displaced loop, from the public #287 reproduction.
//! Compare serialized motion against explicitly smooth (old endpoint) controls.
mod common;
use common::{cli, glb_clip_times, glb_world_at, read_json, scratch, write_json, fixture_dir};
use gb_core::math::{V3, len, scale, sub};
use gb_gltf::Glb;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn recipe(name: &str) -> Value { read_json(&fixture_dir().join(format!("hold_loop_{name}.json"))) }
fn build(dir: &Path, name: &str, r: &Value) -> (PathBuf, Value) {
    let file = dir.join(format!("{name}.json"));
    let out = dir.join(name);
    write_json(&file, r);
    let report = cli(&["build",file.to_str().unwrap(),"--out",out.to_str().unwrap(),
        "--lods","6000,3000,1200","--texture","256"]).unwrap();
    (PathBuf::from(report["glb"].as_str().unwrap()),report)
}
fn explicit(r: &Value) -> Value {
    let mut r=r.clone();
    for op in r["motion"]["clips"]["walk"]["ops"].as_array_mut().unwrap() {
        op["ease"]=json!("smooth");
    }
    r
}
fn same_binary(a: &Path,b: &Path) -> bool {
    let read=|p:&Path| Glb::parse(&std::fs::read(p).unwrap()).unwrap();
    let (x,y)=(read(a),read(b));
    // All geometry, texture and sampler bytes, not just a reported pose.
    x.bin == y.bin
}
fn vec(v: &[Value]) -> V3 { std::array::from_fn(|k|v[k].as_f64().unwrap()) }
fn end(op: &Value) -> String {
    let n=op["limb"].as_str().unwrap();
    let (uid,side)=n.rsplit_once('_').unwrap();
    format!("{uid}_end_{side}")
}
fn velocity(p: &Path, n: &str, a: f64, b: f64) -> V3 {
    let a_pose=glb_world_at(p,Some("walk"),a);
    let b_pose=glb_world_at(p,Some("walk"),b);
    scale(sub(b_pose[n].0,a_pose[n].0),1./(b-a))
}
fn seam_velocity(p: &Path, n: &str) -> (V3,V3) {
    let t=glb_clip_times(p,"walk");
    let last=t.len()-1;
    (velocity(p,n,t[last-1],t[last]), velocity(p,n,t[0],t[1]))
}
fn no_misses(r: &Value) {
    assert!(r["missedHolds"].as_array().is_none_or(|v|v.is_empty()),"{r}");
}
fn check_foot_targets(path: &Path, r: &Value) {
    let c=&r["motion"]["clips"]["walk"];
    let keys=glb_clip_times(path,"walk");
    assert_eq!(keys.len(),65); // minimum 64 intervals for looping sliding holds
    let lap=vec(&c["rootMotion"].as_array().unwrap().last().unwrap().as_array().unwrap()[1..]);
    let ops=c["ops"].as_array().unwrap();
    let mut ts=keys.clone();
    ts.extend(keys.windows(2).map(|w|(w[0]+w[1])*0.5));
    ts.sort_by(f64::total_cmp);
    let sample: Vec<_>=ts.iter().map(|&t|glb_world_at(path,Some("walk"),t)).collect();
    for op in ops {
        let n=end(op);
        let rows=op["at"].as_array().unwrap();
        let first=sample.first().unwrap()[&n].0;
        let last=sample.last().unwrap()[&n].0;
        assert!(len(sub(sub(last,first),lap))<2e-6,"{n}: displaced loop must close");
        // Check actual exported positions at the authored path rows, including
        // touchdown and liftoff, not just the hold solver's returned status.
        for row in rows {
            let row=row.as_array().unwrap();
            let t=row[0].as_f64().unwrap();
            let p=glb_world_at(path,Some("walk"),t)[&n].0;
            assert!(len(sub(p,vec(&row[1..])))<0.005,"{n} target at {t}: {p:?}");
        }
        // Scene-space plant intervals: all their actual keys and intervening
        // samples should stay at the fixed authored point (<=3 mm finite-fps drift).
        for w in rows.windows(2) {
            let (a,b)=(w[0].as_array().unwrap(),w[1].as_array().unwrap());
            if a[1..]==b[1..] {
                let (lo,hi)=(a[0].as_f64().unwrap(),b[0].as_f64().unwrap());
                let target=vec(&a[1..]);
                for (&t,p) in ts.iter().zip(&sample) {
                    if t>=lo && t<=hi {
                        assert!(len(sub(p[&n].0,target))<0.003,"{n} plant at {t}: {:?}",p[&n].0);
                    }
                }
            }
        }
    }
    let j=Glb::parse(&std::fs::read(path).unwrap()).unwrap().json;
    let meshes: Vec<_>=j["nodes"].as_array().unwrap().iter().filter(|n|n["mesh"].is_u64()).collect();
    assert_eq!(meshes.len(),3);
    // All detail levels use the same animated skeleton; no LOD has a stale
    // independent foot path.
    assert!(meshes.iter().all(|n|n["skin"]==meshes[0]["skin"]));
}

/// The reviewer's fast four-leg case is the exact same geometry and paths
/// with every time scaled by 0.45 (1.16 s -> 0.522 s).
fn fast(mut r: Value) -> Value {
    let c=&mut r["motion"]["clips"]["walk"];
    let time=|v:&mut Value| { *v=json!(v.as_f64().unwrap()*0.45); };
    time(&mut c["length"]);
    for row in c["rootMotion"].as_array_mut().unwrap() { time(&mut row[0]); }
    for track in c["tracks"].as_object_mut().unwrap().values_mut() {
        for row in track["keys"].as_array_mut().unwrap() { time(&mut row[0]); }
    }
    for op in c["ops"].as_array_mut().unwrap() {
        time(&mut op["end"]);
        for row in op["at"].as_array_mut().unwrap() { time(&mut row[0]); }
    }
    r
}

#[test]
fn crossing_scene_holds_follow_the_path_without_stopping_at_the_loop() {
    let dir=scratch("hold-loop-cross");
    for (name,moving) in [("four_cross",vec!["fore_end_L"]),
                         ("four_fast",vec!["fore_end_L"]),
                         ("six_cross",vec!["fore_end_L","mid_end_R","hind_end_L"])] {
        let r=if name=="four_fast" { fast(recipe("four_cross")) } else { recipe(name) };
        let (old,_)=build(&dir,&format!("{name}_old"),&explicit(&r));
        let (new,report)=build(&dir,name,&r);
        no_misses(&report);
        check_foot_targets(&new,&r);
        // Explicit endpoint ease also gets the denser sampling. Compare
        // endpoint behavior at the same keys, not against the old 36-key file.
        assert_eq!(glb_clip_times(&old,"walk"),glb_clip_times(&new,"walk"));
        for n in moving {
            let (a,b)=seam_velocity(&new,n);
            let (oa,ob)=seam_velocity(&old,n);
            // Discrete 30 fps GLB playback has non-constant acceleration near
            // the seam; compare speeds across the adjacent frame intervals.
            // The four-leg repro had a 0.566 m/s speed jump; the six-leg
            // fixture slowed to 0.142 m/s before and after each crossing.
            let cycle_scale=if name=="four_fast" {0.45} else {1.};
            assert!(cycle_scale*(len(a)-len(b)).abs()<0.25,"{n}: {a:?} vs {b:?}");
            if name.starts_with("four") {
                assert!((len(a)-len(b)).abs()<(len(oa)-len(ob)).abs(),"four-leg seam not improved");
            } else {
                assert!(len(a).min(len(b))>len(oa).max(len(ob))+0.1,"{n} still stops at seam: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn planted_and_deliberately_ineligible_holds_keep_endpoint_behavior_at_same_density() {
    let dir=scratch("hold-loop-controls");
    let planted=recipe("four_planted");
    let (new,r)=build(&dir,"planted",&planted);
    let (old,_)=build(&dir,"planted_old",&explicit(&planted));
    no_misses(&r);
    assert!(same_binary(&new,&old),"planted-at-seam control changed binary output");
    check_foot_targets(&new,&planted);
    let base=recipe("four_cross");
    for name in ["oneshot","mismatch","ramp","weight","partial","short_path","constant"] {
        let mut r=base.clone();
        let c=&mut r["motion"]["clips"]["walk"];
        if name=="oneshot" { c["loop"]=json!(false); }
        for op in c["ops"].as_array_mut().unwrap() {
            match name {
                "mismatch" => {
                    let rows=op["at"].as_array_mut().unwrap();
                    let last=rows.last_mut().unwrap();
                    last[3]=json!(last[3].as_f64().unwrap()+0.01);
                },
                "ramp" => op["ramp"]=json!(0.05),
                "weight" => op["weight"]=json!(0.9),
                "partial" => op["start"]=json!(0.02),
                "short_path" => op["at"][0][0]=json!(0.02),
                "constant" => op["at"]=op["at"][0].as_array().map(|v|Value::Array(v[1..].to_vec())).unwrap(),
                _ => (),
            }
        }
        let (new,_)=build(&dir,name,&r);
        let (old,_)=build(&dir,&format!("{name}_old"),&explicit(&r));
        assert!(same_binary(&new,&old),"{name}: ineligible interpolation changed binary output");
        assert_eq!(glb_clip_times(&new,"walk").len(),if matches!(name,"oneshot"|"constant") {36} else {65});
    }
}

#[test]
fn hold_miss_reason_distinguishes_between_frame_error_from_key_reach() {
    let dir=scratch("hold-between-frames");
    let mut r=recipe("four_cross");
    // A raised target halfway between saved keys, with all three saved
    // targets at the same feasible rest point. No loop sampling floor.
    r["motion"]=json!({"fps":2,"clips":{"walk":{"from":"rest","ground":false,"length":1,"loop":false,
        "ops":[{"id":"fore_L","op":"hold","limb":"fore_L","to":"scene","turn":true,"end":1,
            "at":[[0,0.343,0.0305,0.276],[0.25,0.343,0.0605,0.276],[0.5,0.343,0.0305,0.276],[1,0.343,0.0305,0.276]]}]}}});
    let (path,report)=build(&dir,"between",&r);
    let row=&report["missedHolds"][0];
    assert_eq!(row["code"],"motion.holdOutOfReach"); // preserve payload/code
    assert!(row["reason"].as_str().unwrap().contains("between them") &&
        !row["reason"].as_str().unwrap().contains("motion.fps"),"{row}");
    assert!(row["maxSavedFrameError"].as_f64().unwrap()<=row["allowedError"].as_f64().unwrap() && row["maxError"].as_f64().unwrap()>row["allowedError"].as_f64().unwrap(),"{row}");
    let keys=glb_clip_times(&path,"walk");
    assert_eq!(keys.len(),3);
    let rest=[0.343,0.0305,0.276];
    for &t in &keys {
        assert!(len(sub(glb_world_at(&path,Some("walk"),t)["fore_end_L"].0,rest))<0.0043);
    }
    let raised=[0.343,0.0605,0.276];
    assert!(len(sub(glb_world_at(&path,Some("walk"),0.25)["fore_end_L"].0,raised))>0.02);

    // A genuinely unreachable target, including at the saved frames, must
    // not receive the suggestion that denser sampling will solve reach.
    r["motion"]["clips"]["walk"]["ops"][0]["at"]=json!([3.0,0.05,0.276]);
    let (path,report)=build(&dir,"reach",&r);
    let row=&report["missedHolds"][0];
    assert_eq!(row["code"],"motion.holdOutOfReach");
    assert!(row["reason"].as_str().unwrap().contains("measured grip error exceeds the allowance") && !row["reason"].as_str().unwrap().contains("move the body"),"{row}");
    assert!(row["maxSavedFrameError"].as_f64().unwrap()>row["allowedError"].as_f64().unwrap(),"{row}");
    assert!(len(sub(glb_world_at(&path,Some("walk"),0.5)["fore_end_L"].0,[3.,0.05,0.276]))>1.);
}
