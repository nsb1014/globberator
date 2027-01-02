//! #283A: authored grips and explicit support contacts on a real radial rig.
//! Read the serialized keys and independently skin each delivered LOD.
mod common;
use common::{cli, free, glb_clip_times, glb_json, glb_parents, glb_skinned, glb_world_at, intent, read_json, scratch, star, write_json, WorldPose};
use gb_core::{math::{add, dot, len, sub, V3}, Recipe};
use serde_json::{json, Value};
use std::path::PathBuf;

const LAP: V3 = [0., 0., 0.06];
const FEET: [&str; 2] = ["prop_foot_L", "prop_foot_R"];

fn radial() -> Value {
    let mut v = json!({
        "format":"globberator.recipe", "name":"radial_contacts",
        "body":star(4,false), "clay":{"voxel":0.01}, "scale":{"metersPerUnit":1.0},
        "limbs":[{"uid":"grab","role":"arm","mirror":false,"mount":{"socket":"arm_1"},
            "segments":[[0.10,-0.07,0.03],[0.07,0.055,-0.03]], "radii":[0.035,0.025,0.018],
            "articulation":{"each":free()}}],
        "skeleton":{"joints":[
            {"id":"prop","parent":"core","at":[0.13,-0.025,-0.02],"mirror":true,"radius":0.038,
             "constraint":{"type":"hinge","axis":[1,0,0],"min":-55,"max":55}},
            {"id":"prop_knee","parent":"prop","at":[0,-0.16,0.055],"radius":0.032,
             "constraint":{"type":"hinge","axis":[1,0,0],"min":-80,"max":80}},
            {"id":"prop_foot","parent":"prop_knee","at":[0,-0.13,-0.055],"radius":0.03,
             "constraint":{"type":"hinge","axis":[1,0,0],"min":-95,"max":95},
             "contacts":{"heel":[0,-0.03,-0.025],"sole":[0,-0.03,0],"toe":[0,-0.03,0.025],
                         "inner":[-0.015,-0.03,0],"outer":[0.015,-0.03,0]}},
            {"id":"probe","parent":"core","at":[0,0.12,0],"radius":0.018,"contacts":{"tip":[0,0.01,0]}}
        ]},
        "motion":{"fps":30,"include":["direct"],"clips":{"direct":{
            "from":"rest","length":1,"loop":true,"ground":false,
            "tracks":{"bone:core.translation":[[0,0,0,0],[0.5,0,0.012,0],[1,0,0,0]]}
        }}}
    });
    intent(&mut v, "core", json!({"translation":[[0,0],[-0.04,0.02],[0,0]]}));
    v
}

/// A whole number is written without its point, so compare numbers, not JSON.
fn numbers(v: &Value) -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() }

fn marker(asset: &gb_rig::Asset, foot: &str, name: &str) -> V3 {
    let label = format!("{foot}.{name}");
    asset.contacts.iter().find(|(k,_)| k == &label).unwrap().1
}

fn stride(asset: &gb_rig::Asset, end: &str) -> Value {
    // The only coordinates looked up are the real grounded bind markers and
    // socket endpoint. All body keys, phases and displacements are authored.
    let [lx,ly,lz] = marker(asset, FEET[0], "sole");
    let [rx,ry,rz] = marker(asset, FEET[1], "sole");
    let [gx,gy,gz] = asset.bone(end).unwrap().rest;
    json!({"from":"rest","length":1,"loop":true,"ground":true,
        "rootMotion":[[0,0,0,0,0],[1,0,0,LAP[2],0]],
        "tracks":{"bone:core.translation":[[0,0,-0.018,0],[0.25,0,-0.023,0],
            [0.5,0,-0.012,0],[0.75,0,-0.023,0],[1,0,-0.018,0]]},
        "ops":[
            {"id":"left","op":"hold","limb":FEET[0],"to":"scene","end":1,"turn":true,
             "point":[lx,ly,lz],"at":[[0,lx,0,lz],[0.5,lx,0,lz],
             [0.75,lx,0.045,lz+0.03],[1,lx,0,lz+LAP[2]]]},
            {"id":"right","op":"hold","limb":FEET[1],"to":"scene","end":1,"turn":true,
             "point":[rx,ry,rz],"at":[[0,rx,0,rz],[0.25,rx,0,rz],
             [0.5,rx,0.045,rz+0.03],[0.75,rx,0,rz+LAP[2]],[1,rx,0,rz+LAP[2]]]},
            {"id":"grip","op":"hold","limb":"grab","to":"scene","end":1,
             "at":[[0,gx,gy,gz],[1,gx,gy,gz+LAP[2]]]},
            {"id":"down_l","op":"plant","limb":FEET[0],"at":0},
            {"id":"up_l","op":"release","limb":FEET[0],"at":0.5},
            {"id":"down_r","op":"plant","limb":FEET[1],"at":0.75},
            {"id":"up_r","op":"release","limb":FEET[1],"at":0.25}
        ]})
}

fn point(pose: &WorldPose, offset: V3) -> V3 {
    add(pose.0, [0,1,2].map(|c| (0..3).map(|i| pose.1[i][c]*offset[i]).sum()))
}

#[test]
fn radial_holds_plant_real_patches_and_close_a_traveling_loop() {
    let dir = scratch("radial-authored-holds");
    let mut v = radial();
    let opts = gb_tools::BuildOptions {
        triangles:vec![6000,3000,1500], texture:64, ao_rays:4, ..Default::default()
    };
    let direct = gb_tools::build_asset(&Recipe::from_value(v.clone()).unwrap(), &opts).unwrap();
    let asset = &direct.asset;
    assert!(asset.layout.spine.is_none());
    assert!(asset.bone("pelvis").is_none());
    let (_, grab) = asset.layout.limbs.iter().find(|(_, e)| e.uid == "grab").unwrap();
    assert_eq!(asset.bone(&grab.bones[0]).unwrap().parent, Some(asset.bone_index["arm_1"]));
    let end = grab.bones.last().unwrap();
    assert_eq!(asset.layout.skeleton.support_chains().len(), 2);
    v["motion"]["clips"]["stride"] = stride(asset, end);
    // Existing direct no-op route: adding unselected authored ops may not
    // change any bytes of the selected direct GLB.
    let same = gb_tools::build_asset(&Recipe::from_value(v.clone()).unwrap(), &opts).unwrap();
    assert!(direct.glb == same.glb, "direct GLB changed merely by declaring holds");
    v["motion"]["include"] = json!(["stride"]);
    let file = dir.join("recipe.json");
    write_json(&file,&v);
    let recipe = file.to_str().unwrap();
    let plan = cli(&["motion","plan",recipe,"--clips","stride","--strict"]).unwrap();
    // MCP action mapping sends the same parameters through the actual
    // command handler, not a different in-process fixture implementation.
    let argv = gb_tools::actions::to_argv("motion", &json!({"action":"plan","recipe":recipe,
        "clips":"stride","strict":true})).unwrap();
    assert_eq!(gb_tools::cmd::dispatch(&argv).unwrap(),plan);
    let route = &plan["clips"][0];
    assert_eq!(route["engine"],"core","{route}");
    assert_eq!(route["base"],"rest","{route}");
    assert_eq!(route["underlay"],"rest","{route}");
    assert_eq!(route["supportIntent"],"explicit","{route}");
    assert_eq!(route["ops"]["units"]["time"],"s","{route}");
    assert_eq!(route["ops"]["order"].as_array().unwrap().len(),7,"{route}");
    assert!(route["unused"].as_array().unwrap().is_empty(),"{route}");

    let out = dir.join("cli");
    let built = cli(&["build",recipe,"--out",out.to_str().unwrap(),
        "--lods","6000,3000,1500","--texture","64"]).unwrap();
    common::assert_published_integrity(&built);
    assert!(built["missedHolds"].as_array().is_none_or(|rows| rows.is_empty()),"{built}");
    let path = PathBuf::from(built["glb"].as_str().unwrap());
    let argv = gb_tools::actions::to_argv("build",&json!({"recipe":recipe,
        "out":dir.join("mcp"),"lods":"6000,3000,1500","texture":64})).unwrap();
    let mcp = gb_tools::cmd::dispatch(&argv).unwrap();
    assert_eq!(common::digest(&path),common::digest(&PathBuf::from(mcp["glb"].as_str().unwrap())),
        "CLI and MCP action paths must deliver identical GLB bytes");

    let report = read_json(&path.with_extension("report.json"));
    let clip = report["clips"].as_array().unwrap().iter().find(|c| c["name"]=="stride").unwrap();
    assert_eq!(clip["engine"],"core","{clip}");
    assert_eq!(clip["stance"],"explicit plant/release only","{clip}");
    let holds = clip["holds"].as_array().unwrap();
    assert_eq!(holds.len(),3,"{holds:?}");
    for id in ["left","right","grip"] {
        let row=holds.iter().find(|h|h["id"]==id).unwrap();
        // Existing full-strength positional hold tolerance: one percent of
        // the chain length. Flat orientation is independently checked below.
        assert_eq!(row["reached"],true,"{row}");
        assert!(row["maxErrorOfLength"].as_f64().unwrap()<=0.01001,"{row}");
    }
    let contacts = clip["typedContacts"].as_array().unwrap();
    assert_eq!(contacts.len(),4,"{contacts:?}");
    for (id, hold) in [("down_l",[0.,0.5]),("down_r",[0.75,1.25])] {
        let row = contacts.iter().find(|c|c["op"]==id).unwrap();
        assert_eq!(row["verified"],true,"{row}");
        assert_eq!(numbers(&row["hold"]),hold,"{row}");
        assert!(row["maxDrift"].as_f64().unwrap()<0.003,"{row}");
        assert!(row["maxHeight"].as_f64().unwrap().abs()<0.003,"{row}");
    }
    let meta=glb_json(&path);
    let anim=&meta["animations"][0];
    assert_eq!(anim["name"],"stride");
    let extras=&anim["extras"]["globberator"];
    assert_eq!(extras["rootMotion"],true,"{extras}");
    assert_eq!(numbers(extras["travel"].as_array().unwrap().last().unwrap()),[0.,0.,LAP[2],0.]);
    let events=extras["events"].as_array().unwrap();
    assert_eq!(events.len(),4,"{events:?}");
    for (foot,kind,t,source) in [(FEET[0],"footdown",0.,"down_l"),(FEET[0],"footup",0.5,"up_l"),
        (FEET[1],"footdown",0.75,"down_r"),(FEET[1],"footup",0.25,"up_r")] {
        assert!(events.iter().any(|e| e["foot"]==foot && e["type"]==kind
            && e["time"].as_f64()==Some(t) && e["source"]==source),"{events:?}");
    }
    let parents=glb_parents(&path);
    assert!(!parents.contains_key("pelvis") && !parents.contains_key("spine"));
    assert_eq!(parents[&grab.bones[0]].as_deref(),Some("arm_1"));

    let keys=glb_clip_times(&path,"stride");
    assert_eq!(keys.len(),65); // shared sliding-hold loop sampling contract
    let mut times=keys.clone();
    times.extend(keys.windows(2).map(|w|(w[0]+w[1])*0.5));
    times.sort_by(f64::total_cmp);
    let poses:Vec<_>=times.iter().map(|&t|glb_world_at(&path,Some("stride"),t)).collect();
    let rest=glb_world_at(&path,None,0.);
    for (t,y) in [(0.,-0.018),(0.25,-0.023),(0.5,-0.012),(0.75,-0.023),(1.,-0.018)] {
        let world=glb_world_at(&path,Some("stride"),t);
        assert!(len(sub(sub(world["core"].0,rest["core"].0),[0.,y,LAP[2]*t]))<2e-6,
            "authored core transfer at {t}: {:?}",world["core"].0);
    }
    let mut knee_ranges=[(f64::INFINITY,f64::NEG_INFINITY);2];
    for (&t,world) in times.iter().zip(&poses) {
        assert!(len(sub(world["root"].0,[0.,0.,LAP[2]*t]))<2e-6,"root path {t}");
        // Both sides of the periodic seam, every stored key and every
        // between-key sample on each flat planted contact patch.
        for (i,foot) in FEET.iter().enumerate() {
            let stance= if i==0 { t<=0.5 } else { t<=0.25 || t>=0.75 };
            let offset=if i==1 && t>=0.75 {LAP[2]} else {0.};
            let sole=marker(asset,foot,"sole");
            let tip=&world[*foot];
            let bind=asset.bone(foot).unwrap().rest;
            for name in ["heel","sole","toe","inner","outer"] {
                let m=marker(asset,foot,name);
                let actual=point(tip,sub(m,bind));
                if stance {
                    let target=[m[0],m[1]-sole[1],m[2]+offset];
                    assert!(len(sub(actual,target))<0.003,"{foot}.{name} planted {t}: {actual:?} vs {target:?}");
                }
                let swing_peak=if i==0 {0.75} else {0.5};
                if name=="sole" && (t-swing_peak).abs()<1e-7 {
                    assert!(actual[1]>0.025,"{foot} must actually lift, {actual:?}");
                }
            }
            let side=if i==0 {"L"} else {"R"};
            // Read actual local rotations from exported world bases, with
            // all axes relative to each parent (not the world X angle).
            for (bone,limit) in [(format!("prop_{side}"),55.),
                (format!("prop_knee_{side}"),80.),(format!("prop_foot_{side}"),95.)] {
                let parent=parents[&bone].as_ref().unwrap();
                let p=&world[parent];
                let b=&world[&bone];
                let angle=dot(p.1[2],b.1[1]).atan2(dot(p.1[1],b.1[1])).to_degrees();
                assert!(angle.abs()<=limit+0.5,"{bone} at {t}: {angle} outside authored hinge");
                assert!(len(sub(p.1[0],b.1[0]))<1e-4,"{bone} departed its X hinge at {t}");
                assert!((len(sub(p.0,b.0))-len(sub(rest[parent].0,rest[&bone].0))).abs()<2e-5,
                    "{bone} stretched at {t}");
                if bone.starts_with("prop_knee_") {
                    knee_ranges[i].0=knee_ranges[i].0.min(angle);
                    knee_ranges[i].1=knee_ranges[i].1.max(angle);
                }
            }
        }
        // The socket-mounted generated arm also has a solved real scene
        // hold, with an end path that follows travel rather than the body's bob.
        let target=add(asset.bone(end).unwrap().rest,[0.,0.,LAP[2]*t]);
        assert!(len(sub(world[end].0,target))<0.005,"socket grip {t}: {:?}",world[end].0);
    }
    assert!(knee_ranges.iter().all(|(lo,hi)|hi-lo>5.),"actual knee excursions: {knee_ranges:?}");
    let first=&poses[0]; let last=poses.last().unwrap();
    for id in asset.bones.iter().map(|b| &b.name) {
        assert!(len(sub(sub(last[id].0,first[id].0),LAP))<2e-6,"{id} loop translation");
        assert!((0..3).all(|k|len(sub(last[id].1[k],first[id].1[k]))<2e-5),"{id} loop orientation");
    }

    let skin=glb_skinned(&path);
    assert_eq!(skin.meshes.len(),3);
    for mesh in &skin.meshes {
        // Skin the exported vertices, not engine-side poses or a report.
        for i in 0..mesh.positions.len() {
            let a=skin.posed(mesh,i,first); let b=skin.posed(mesh,i,last);
            assert!(len(sub(sub(b,a),LAP))<2e-5,"{} vertex {i} loop seam",mesh.name);
        }
        for (region,plant,swing) in [("prop_L",0.25,0.75),("prop_R",0.875,0.5)] {
            let indices:Vec<_>=mesh.regions.iter().enumerate().filter_map(|(i,r)|(r==region).then_some(i)).collect();
            assert!(!indices.is_empty(),"{} lost {region}",mesh.name);
            let low=|t| {
                let pose=glb_world_at(&path,Some("stride"),t);
                indices.iter().map(|&i|skin.posed(mesh,i,&pose)[1]).fold(f64::INFINITY,f64::min)
            };
            let (on,off)=(low(plant),low(swing));
            assert!(on.abs()<0.015,"{} {region} real skin stance height {on}",mesh.name);
            assert!(off>0.02 && off-on>0.02,"{} {region} real skin swing height {off} from {on}",mesh.name);
        }
    }
    let _=std::fs::remove_dir_all(dir);
}

#[test]
fn spineless_plant_release_needs_a_real_support_and_cannot_manufacture_stance() {
    let v=radial();
    let r=Recipe::from_value(v).unwrap();
    let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
    for (op,field,code) in [
        (json!({"op":"plant","limb":"grab","at":0.}),"limb","motion.spinelessSupport"),
        (json!({"op":"release","limb":"probe","at":0.5}),"limb","motion.spinelessSupport"),
        (json!({"op":"plant","limb":"arm_0","at":0.}),"limb","motion.spinelessSupport"),
        (json!({"op":"oscillate","chain":"grab","axis":"yaw","amp":5,"cycles":1}),"op","motion.spinelessOp"),
        (json!({"op":"follow","source":"missing","chain":"grab","delay":0.1}),"op","motion.spinelessOp"),
    ] {
        let mut bad=r.clone();
        bad.0["motion"]["clips"]["bad"]=json!({"from":"rest","length":1,"ops":[op]});
        let names=vec!["bad".into()];
        let err=gb_motion::core_body::plan(&asset,&bad,Some(&names),true).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.code,code);assert_eq!(d.path,format!("/motion/clips/bad/ops/0/{field}"));
        assert_eq!(d.received,Some(op[field].clone()));assert!(!d.allowed["enum"].as_array().unwrap().contains(&op[field]));
        if field=="op"{assert_eq!(d.allowed["enum"],json!(["hold","plant","release"]));}
        assert!(gb_motion::build_clips(&asset,&bad,Some(&names)).is_err());
    }
    // A genuine support in mid-swing is not planted simply by naming it.
    let end=asset.layout.limbs.iter().find(|(_,e)|e.uid=="grab").unwrap().1.bones.last().unwrap();
    let mut bad=r.clone();
    let mut authored=stride(&asset,end);
    authored["ops"][3]["at"]=json!(0.7);
    authored["ops"][4]["at"]=json!(0.8);
    bad.0["motion"]["clips"]["bad"]=authored;
    let err=gb_motion::build_clips(&asset,&bad,Some(&["bad".into()])).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.id.as_str(),d.path.as_str()),("motion.plantNotPlanted","down_l","/motion/clips/bad/ops/3"));
    assert_eq!(d.received.as_ref().unwrap()["limb"],"prop_foot_L");assert_eq!(d.received.as_ref().unwrap()["stance"],false);assert_eq!(d.allowed["properties"]["stance"]["const"],true);

    // No tracks/root path is needed merely to hold a limb at its existing
    // position: an explicit ops-only clip is legal.
    let mut held=r.clone();
    held.0["motion"]["clips"]["held"]=json!({"from":"rest","length":1,
        "ops":[{"op":"hold","limb":"grab","to":"scene","end":1}]});
    assert!(gb_motion::build_clips(&asset,&held,Some(&["held".into()])).is_ok());
}

/// Reviewer #283: pass the author's own keyed movement down a real radial
/// tail. Remove spring opt-in, then measure each child's LOCAL (not inherited
/// world) turn in the exported file. This is not a procedural wave or follow.
#[test]
fn spineless_keyed_tail_chain_delays_actual_exported_peak_turns() {
    let dir=scratch("radial-keyed-tail-delay");
    let mut v:Value=serde_json::from_str(include_str!("fixtures/spineless_dynamics_radial.json")).unwrap();
    assert!(v["parts"][0]["params"].as_object_mut().unwrap().remove("dynamics").is_some());
    v["motion"]["fps"]=json!(30);
    v["motion"]["include"]=json!(["c"]);
    // These are the author's four keys: a single positive turn, then rest,
    // leaving time for the delayed children to return before the seam.
    v["motion"]["clips"]["c"]["tracks"]["bone:tail.rotation"]=json!({
        "keys":[[0,0,0,0],[0.25,0,30,0],[0.65,0,0,0],[1,0,0,0]],
        "chain":["tail_1","tail_2"],"delay":0.08
    });
    let file=dir.join("r.json");
    write_json(&file,&v);
    let out=cli(&["build",file.to_str().unwrap(),"--out",dir.join("b").to_str().unwrap(),
        "--lods","3000,1500,700","--texture","64"]).unwrap();
    common::assert_published_integrity(&out);
    let path=PathBuf::from(out["glb"].as_str().unwrap());
    let parents=glb_parents(&path);
    assert_eq!(parents["tail_1"].as_deref(),Some("tail"));
    assert_eq!(parents["tail_2"].as_deref(),Some("tail_1"));
    let report=read_json(&path.with_extension("report.json"));
    assert_eq!(report["clips"][0]["engine"],"core");
    // Decode actual sampler times and poses. Relative bases remove the
    // existing authored core roll and the inherited turns of earlier bones.
    let times=glb_clip_times(&path,"c");
    assert_eq!(times.len(),31);
    let poses:Vec<_>=times.iter().map(|&t|glb_world_at(&path,Some("c"),t)).collect();
    let mut peaks=vec![];
    for name in ["tail","tail_1","tail_2"] {
        let parent=parents[name].as_ref().unwrap();
        let yaw=|w:&std::collections::BTreeMap<String,WorldPose>| {
            dot(w[parent].1[0],w[name].1[2]).atan2(dot(w[parent].1[2],w[name].1[2])).to_degrees()
        };
        let first=yaw(&poses[0]);
        assert!(first.abs()<1e-4 && (yaw(poses.last().unwrap())-first).abs()<1e-4,
            "{name}: delayed key track must close");
        let (i,peak)=poses.iter().enumerate().map(|(i,w)|(i,(yaw(w)-first).abs()))
            .max_by(|a,b|a.1.total_cmp(&b.1)).unwrap();
        assert!((29.5..=30.001).contains(&peak),"{name} actual local turn {peak} degrees");
        peaks.push(times[i]);
    }
    // At 30 Hz the delayed maxima are at keys 8, 10 and 12. They must
    // progress down the actual exported hierarchy, not all peak together.
    for (t,k) in peaks.iter().zip([8.,10.,12.]) {
        assert!((*t-k/30.).abs()<1e-6,"actual local peak sequence {peaks:?}");
    }
    let _=std::fs::remove_dir_all(dir);
}
