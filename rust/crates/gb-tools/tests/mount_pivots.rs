//! Mount pivots must preserve exactly the selected owner, including mirrors.
mod common;
use common::*;
use gb_core::{diagnostic::Diagnostic, math::*, Recipe};
use serde_json::{json, Value};
use std::path::Path;

fn probe() -> Value {
    let limb = |uid: &str, a: &str, b: &str| json!({
        "uid": uid, "role": "leg", "mirror": true,
        "mount": {"bind":[a,b,0.5], "theta":-25, "depth":0.8},
        "segments":[[0.06,-0.26,-0.08],[0,-0.2,0.05]],
        "radii":[0.09,0.065,0.04], "rootBlend":0.07
    });
    let part = |uid: &str, t: f64| json!({
        "uid": uid, "part":"blob", "mirror":true,
        "mount":{"bind":["b","c",t],"theta":48,"depth":0.8},
        "params":{"bone":true,"radii":[0.10,0.12,0.15],"offset":[0.055,0.04,0.05],"blend":0.055}
    });
    json!({
        "format":"globberator.recipe","version":1,"name":"pivot_probe",
        "spine":[
            {"id":"a","z":-0.75,"y":0.5,"w":0.18,"h":0.20},
            {"id":"b","z":-0.25,"y":0.5,"w":0.18,"h":0.20},
            {"id":"c","z":0.25,"y":0.5,"w":0.18,"h":0.20},
            {"id":"d","z":0.75,"y":0.5,"w":0.18,"h":0.20}
        ],
        "body":{"part":"spine_body"},"clay":{"voxel":0.016,"weightFalloff":0.04},
        "limbs":[limb("arm","a","b"),limb("arm_back","c","d")],
        "parts":[part("plate",0.2),part("plate_back",0.8)]
    })
}

fn export(tmp: &Path, name: &str, recipe: &Value) -> (std::collections::BTreeMap<String,V3>, Value) {
    let recipe_path = tmp.join(format!("{name}.json"));
    write_json(&recipe_path, recipe);
    let out = tmp.join(name);
    cli(&["build", recipe_path.to_str().unwrap(), "--out", out.to_str().unwrap(), "--dense", "--no-anim"]).unwrap();
    (glb_bind_positions(&out.join("pivot_probe.glb")), read_json(&out.join("pivot_probe.report.json")))
}

#[test]
fn mount_keeps_only_its_own_roots_in_the_exported_glb() {
    let tmp = scratch("mount-pivots");
    let mut r = probe();
    let (base, report) = export(&tmp, "auto", &r);
    r["limbs"][0]["pivot"] = json!("mount");
    r["parts"][0]["pivot"] = json!("mount");
    let (locked, changed) = export(&tmp, "mount", &r);
    let rows = report["pivots"].as_array().unwrap();
    let kept = ["arm_0_L", "arm_0_R", "plate_L", "plate_R"];
    for bone in kept {
        let row = rows.iter().find(|v| v["bone"] == bone).unwrap();
        let from: V3 = serde_json::from_value(row["fromRecipe"].clone()).unwrap();
        let to: V3 = serde_json::from_value(row["toRecipe"].clone()).unwrap();
        let correction = sub(from,to);
        assert!(len(correction)>0.01, "control {bone} did not move enough");
        assert!(len(sub(sub(locked[bone],base[bone]),correction))<2e-6, "mount {bone} did not keep the authored pivot");
        assert!(!changed["pivots"].as_array().unwrap().iter().any(|v| v["bone"]==bone));
    }
    for bone in ["arm_back_0_L","arm_back_0_R","plate_back_L","plate_back_R"] {
        let row = rows.iter().find(|v| v["bone"] == bone).unwrap();
        assert!(row["shift"].as_f64().unwrap()>0.01, "control {bone} did not move enough");
        assert_eq!(changed["pivots"].as_array().unwrap().iter().find(|v| v["bone"]==bone).unwrap(), row);
    }
    for (name, p) in &base {
        if !kept.contains(&name.as_str()) {
            assert!(len(sub(*p,locked[name]))<2e-6, "unexpected pivot change for {name}");
        }
    }
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn invalid_pivot_modes_have_actionable_paths() {
    let tmp = scratch("invalid-mount-pivots");
    for kind in ["limbs", "parts"] {
        for bad in [json!("auto"),json!(true),json!(0),json!(null),json!({"mount":true})] {
            let mut r = probe();
            r[kind][0]["pivot"] = bad;
            let err = Recipe::from_value(r.clone()).err().unwrap();
            let d = err.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!(d.code,"recipe.invalidField");
            assert_eq!(d.path,format!("/{kind}/0/pivot"));
            let path = tmp.join("invalid.json");
            write_json(&path,&r);
            let out = tmp.join("out");
            let error = cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--dense"]).unwrap_err();
            let d = error.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!(d.code,"recipe.invalidField");
            assert_eq!(d.path,format!("/{kind}/0/pivot"));
            assert!(!out.exists(), "invalid recipe wrote output");
        }
    }
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn part_offsets_follow_the_host_frame_once_on_both_sides() {
    let delta=[0.09,0.06,0.04];
    let bone = |l:&gb_rig::Layout, name:&str| l.bones.iter().find(|b|b.name==name).unwrap().position;
    for upright in [false,true] {
        let mut r=probe();
        if upright { for (i,s) in r["spine"].as_array_mut().unwrap().iter_mut().enumerate() {s["z"]=json!(0.);s["y"]=json!(0.3+0.5*i as f64);} }
        r["scale"]=json!({"metersPerUnit":1});
        let part=|name:&str,place:Value,params:Value| {
            let mut v=json!({"uid":name,"part":"prims","mirror":true,"surface":"separate","pivot":"mount","offset":[0.3,0.2,0.0],"params":params});
            v.as_object_mut().unwrap().extend(place.as_object().unwrap().clone());v
        };
        let params=json!({"joint":true,"blend":0.,"shapes":[{"type":"ellipsoid","center":[0.,0.,0.],"radii":[0.045,0.045,0.045]}]});
        let mut b=part("bump_blob",json!({"on":"plate","part":"blob"}),json!({"bone":true,"blend":0.,"radii":[0.045,0.045,0.045]}));b["offset"]=json!([0.3,0.2,0.2]);
        let mut ear=part("ear",json!({"on":"plate","part":"drop_ear"}),json!({"trace":{"scale":200,"origin":[40,20]},"levels":[[5,26,40,14,2],[20,27,45,13,1.8],[35,31,42,12,0.8]],"extraLevels":[12],"foldScale":0.7,"trailingCurl":0.6,"billowScale":0.5,"pivot":[34,8,14],"rest":{"splay":3,"swing":4},"clearance":false,"tone":0.2}));
        ear.as_object_mut().unwrap().remove("pivot");
        ear["offset"]=json!([0.3,0.2,0.4]);
        r["parts"].as_array_mut().unwrap().extend([
            part("bump",json!({"on":"plate"}),params.clone()),b,ear,
            part("limb_bump",json!({"onLimb":"arm","at":0.5}),params.clone()),
            part("trunk_bump",json!({"mount":{"bind":["b","c",0.2],"theta":48,"depth":0.8}}),params.clone()),
            part("oriented",json!({"on":"plate","orient":"native","normal":[0.,1.,0.]}),params)
        ]);
        let base_r=Recipe::from_value(r.clone()).unwrap();
        let base=gb_rig::layout(&base_r).unwrap();
        let mut moved=r.clone();
        for p in moved["parts"].as_array_mut().unwrap().iter_mut().skip(2) {
            let o:V3=serde_json::from_value(p["offset"].clone()).unwrap();
            p["offset"]=json!(add(o,delta));
        }
        let edit=gb_rig::layout(&Recipe::from_value(moved.clone()).unwrap()).unwrap();
        for (name,host) in [("bump","plate"),("bump_blob","plate"),("ear","plate"),("limb_bump","arm"),("trunk_bump","plate"),("oriented","plate")] {
            let axes=gb_rig::layout::host_axes(&base_r,base.spine.as_deref(),host).unwrap();
            for (suffix,sign) in [("_L",1.),("_R",-1.)] {
                let local=[delta[0]*sign,delta[1],delta[2]];
                let expected=axes.map_or(local,|a|add(add(scale(a[0],local[0]),scale(a[1],local[1])),scale(a[2],local[2])));
                let id=format!("{name}{suffix}");
                assert!(len(sub(sub(bone(&edit,&id),bone(&base,&id)),expected))<1e-7,"{upright} {id}");
            }
        }
        // Explicit orient has its own seating path. The test's authored
        // points are far outside the host with fixed normal, so neither is
        // re-seated; the exact delta assertion above also guards double-add.
        for l in [&base,&edit] {
            let fits:Vec<_>=l.fits.iter().filter(|f|f["uid"]=="oriented").collect();
            assert_eq!(fits.len(),2,"{upright}: {fits:?}");
            assert!(fits.iter().all(|f|f["seatShift"]==0.0),"{upright}: {fits:?}");
        }
        // Exported bind positions and mesh coordinates, independently read.
        // Compare relative to the unchanged plate bone to cancel global grounding.
        let tmp=scratch(if upright {"on-offset-upright"} else {"on-offset-level"});
        let (before,_)=export(&tmp,"before",&r);
        let (after,_)=export(&tmp,"after",&moved);
        let meshes=[glb_skinned_vertices(&tmp.join("before/pivot_probe.glb")),glb_skinned_vertices(&tmp.join("after/pivot_probe.glb"))];
        for name in ["bump","bump_blob"] { for suffix in ["_L","_R"] {
            let id=format!("{name}{suffix}");let host=format!("plate{suffix}");
            let expected=sub(bone(&edit,&id),bone(&base,&id));
            let diff=sub(sub(after[&id],after[&host]),sub(before[&id],before[&host]));
            assert!(len(sub(diff,expected))<0.001,"bind {upright} {id}: {diff:?}, {expected:?}");
            let delta_mesh=sub(sub(meshes[1][&id].1,after[&host]),sub(meshes[0][&id].1,before[&host]));
            assert!(len(sub(delta_mesh,expected))<0.001,"mesh {upright} {id}: {delta_mesh:?}, {expected:?}");
        }}
        std::fs::remove_dir_all(tmp).unwrap();
    }
}

#[test]
fn explicit_seated_depth_moves_both_mounts_in_the_export() {
    let part = gb_tools::cmd::dispatch(&["describe".into(),"--field".into(),"parts.mount.depth".into()]).unwrap();
    let limb = gb_tools::cmd::dispatch(&["describe".into(),"--field".into(),"limbs.mount.depth".into()]).unwrap();
    for row in [&part,&limb] { assert!(row["fact"].as_str().is_some_and(|s| !s.is_empty())); }
    assert_ne!(part["fact"],limb["fact"]);
    let tmp = scratch("explicit-seated-depth");
    let mut r = probe();
    r["limbs"] = json!([]);
    r["parts"] = json!([{
        "uid":"seat","part":"prims","surface":"separate","mirror":true,"pivot":"mount","orient":"native",
        "mount":{"bind":["b","c",0.5],"theta":0,"depth":0},
        "params":{"joint":true,"shapes":[{"type":"ellipsoid","center":[0.,0.,0.],"radii":[0.035,0.035,0.035]}]}
    }]);
    let (center,_) = export(&tmp,"center",&r);
    r["parts"][0]["mount"]["depth"] = json!(1);
    let (edge,_) = export(&tmp,"edge",&r);
    r["parts"][0]["mount"].as_object_mut().unwrap().remove("depth");
    let (automatic,_) = export(&tmp,"automatic",&r);
    for (suffix,sign) in [("_L",1.),("_R",-1.)] {
        let bone = format!("seat{suffix}");
        // The straight, constant-radius spine has a lateral radius of 0.18.
        assert!((edge[&bone][0]-center[&bone][0]-sign*0.18).abs()<0.001);
        assert!((edge[&bone][0]-automatic[&bone][0]).abs()<0.02);
    }
    std::fs::remove_dir_all(tmp).unwrap();
}
