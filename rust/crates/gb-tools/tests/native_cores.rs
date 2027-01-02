//! Bodies with no trunk: arm sockets, supports, actions and ground checks.
mod common;
use common::star;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn radial_attachment_retains_its_radial_owner() {
    use gb_core::math::*;
    for (arms, rigid, socket) in [(8, false, "arm_1"), (5, false, "arm_1"), (10, true, "arm_1"), (2, false, "arm_0")] {
        let id = arms;
        let recipe = Recipe::from_value(json!({"format":"globberator.recipe",
            "body":star(arms, rigid),"limbs":[{"uid":"attachment","role":"arm","mount":{"socket":socket},
            "segments":[[0.1,-0.02,0.03]],"radii":[0.035,0.023],"mirror":true}]}))
        .unwrap();
        let layout = gb_rig::layout(&recipe).unwrap();
        assert!(layout.spine.is_none());
        assert_eq!(layout.limbs.len(), 2);
        let parent = layout.sockets.iter().find(|s| s.name == socket).unwrap();
        let reflected = layout
            .sockets
            .iter()
            .find(|s| {
                s.name != socket
                    && len(sub(
                        s.normal,
                        [-parent.normal[0], parent.normal[1], parent.normal[2]],
                    )) < 1e-9
            })
            .unwrap();
        for ((_, limb), mount) in layout.limbs.iter().zip([parent, reflected]) {
            assert_eq!(limb.spine_bone, mount.owner, "{id}");
            assert!(len(sub(limb.joints[0], mount.point)) < 1e-9, "{id}");
            assert!(dot(mount.point, mount.normal) > 0., "{id}");
        }
    }
}

#[test]
fn cores_export_their_own_supports() {
    for (action, count) in [("pulse", 8), ("crawl", 5), ("idle", 10), ("swim", 2)] {
        let id = action;
        let mut v = json!({"format":"globberator.recipe","body":star(count, action == "idle"),"clay":{"voxel":if count==2{0.022}else{0.012}}});
        // Rigid idle only turns the core; nonrigid named radial arms
        // flex without twist in the deliberately selected stroke.
        common::intent(&mut v,"core",json!({"type":"hinge","axis":[0,1,0],"min":-2,"max":2}));
        if action != "idle" {
            for i in 0..count {
                common::intent(&mut v,&format!("arm_{i}"),json!({"type":"hinge","axis":[0,1,0],"min":-20,"max":20}));
            }
        }
        let floating=matches!(action,"swim"|"pulse");
        v["motion"]=json!({"clips":{"idle":{"from":"rest","length":1,"ground":!floating,"loop":true,
            "tracks":{"bone:core.rotation":[[0,0,0,0],[0.5,0,1,0],[1,0,0,0]]}}}});
        if action!="idle" {
            // Radial arms are authored individually around world Y; their
            // declared swing cone permits this in-plane arc.
            let tracks:serde_json::Map<String,serde_json::Value>=(0..count).map(|i|(format!("bone:arm_{i}.rotation"),json!([[0,0,0,0],[0.5,0,15,0],[1,0,0,0]]))).collect();
            v["motion"]["clips"][action]=json!({"from":"rest","length":1,"ground":!floating,"loop":true,"tracks":tracks});
        }
        let r = Recipe::from_value(v).unwrap();
        let b =
            gb_tools::build_asset(&r, &Default::default()).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(b.sidecar.get("rigJson").is_none(), "{id}");
        let body = &b.sidecar["collision"]["body"];
        assert!(body["radius"].as_f64().unwrap() > 0., "{id}");
        assert!(body["center"].as_array().unwrap().iter().all(|x| x.is_number()));
        let discovery = gb_tools::playable::list(&r).unwrap();
        assert!(discovery["available"].as_array().unwrap().contains(&json!(action)), "{discovery}");
        assert!(!discovery["available"].as_array().unwrap().contains(&json!("walk")), "{discovery}");
        let glb = GlbAsset::load(&b.glb).unwrap();
        assert_eq!(b.asset.layout.sockets.len(), count);
        for s in &b.asset.layout.sockets {
            let k = b.asset.bone_index[&s.owner];
            assert!(
                b.asset
                    .skin_index
                    .iter()
                    .zip(&b.asset.skin_weight)
                    .any(|(&i, &w)| i as usize == k && w > 0.05),
                "{id} {}",
                s.owner
            );
        }
        let floating = matches!(action, "swim" | "pulse");
        let floor=gb_tools::floor_measurements::measure(&glb,None).unwrap();
        let rows = floor["clips"]
            .as_array().expect("whole-mesh ground rows");
        for name in glb.animation_names() {
            let matching: Vec<_> = rows.iter().filter(|row| row["clip"] == name).collect();
            let meta = &glb.glb.json["scenes"][0]["extras"]["globberator"]["clips"][&name];
            if floating {
                assert_eq!(matching.len(), 1, "{id} {name}: {rows:?}");
                assert_eq!(matching[0]["grounded"], false, "{id} {name}");
                assert_eq!(meta["grounded"], false, "{id} {name}");
            } else {
                assert_eq!(matching.len(), glb.mesh_nodes().len(), "{id} {name}: {rows:?}");
                assert!(matching.iter().all(|row| row["grounded"] == true), "{id} {name}");
                assert_ne!(meta["grounded"], false, "{id} {name}");
            }
        }
        let duration = glb.animation_duration(action).unwrap();
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let (a, b) = glb
                .scene(0, Some(action), t * duration, false)
                .unwrap()
                .bounds();
            assert!(a.iter().chain(&b).all(|v| v.is_finite()));
        }
    }
}

/// Each arm's socket sits on the clay at the arm's end, and opposite arms agree.
#[test]
fn arm_sockets_sit_on_the_surface_and_bad_bodies_are_refused() {
    use gb_core::math::*;
    let layout = |body| gb_rig::layout(&Recipe::from_value(json!({"format":"globberator.recipe","body":body})).unwrap());
    let lay = layout(star(6, false)).unwrap();
    assert_eq!(lay.sockets.len(), 6);
    for s in &lay.sockets {
        let d = lay.primitives.iter().map(|p| p.sdf(s.point)).fold(f64::INFINITY, f64::min);
        assert!(d.abs() < 1e-4, "{} is {d} from the clay", s.name);
        assert!((dot(s.point, s.normal) - 0.395).abs() < 0.01, "{} at {:?}", s.name, s.point);
        let across = lay.sockets.iter().find(|t| dot(t.normal, s.normal) < -0.999).unwrap();
        assert!(len(add(s.point, across.point)) < 1e-4);
    }
    // Named arms.
    let mut named = star(3, false);
    named["params"]["armName"] = json!("petal");
    assert_eq!(layout(named).unwrap().sockets[2].name, "petal_2");
    // Faults say what to change.
    for (edit, want) in [(json!({"arms": 1}), "from 2 to 64"), (json!({"cap": "flop"}), "/body/params has no field \"cap\""),
        (json!({"shapes": [{"type": "ellipsoid", "center": [0.5, 0, 0], "radii": [0.1, 0.1, 0.1]}]}), "no clay reaches direction")] {
        let mut b = star(5, false);
        for (k, v) in edit.as_object().unwrap() { b["params"][k] = v.clone(); }
        let err=layout(b).err().unwrap();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=match want{"from 2 to 64"=>("rig.radialArmCount","/body/params/arms"),"no clay reaches direction"=>("rig.radialMissingDirection","/body/params/shapes"),_=>("recipe.unknownField","/body/params/cap")};assert_eq!((d.code,d.path.as_str()),(code,path));assert!(d.received.is_some());
    }
    let err = layout(json!({"part": "bell_radial"})).err().unwrap().to_string();
    assert!(err.contains("removed") && err.contains("radial_body"), "{err}");
}

/// A small body far from the origin is measured or refused at once: the work
/// follows its size, not its distance.
#[test]
fn a_body_moved_far_away_costs_no_more_to_measure() {
    use gb_core::math::*;
    let at = |offset: [f64; 3]| {
        let mut b = star(5, false);
        b["params"]["offset"] = json!(offset);
        gb_rig::layout(&Recipe::from_value(json!({"format":"globberator.recipe","body":b})).unwrap())
    };
    let t = std::time::Instant::now();
    let err=at([300.,0.,0.]).err().unwrap();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.radialMissingDirection");assert!(d.received.is_some());
    // Straight up it still surrounds the axis, so it is measured where it is.
    let (home, far) = (at([0.0; 3]).unwrap(), at([0.0, 300.0, 0.0]).unwrap());
    for (a, b) in home.sockets.iter().zip(&far.sockets) {
        assert!((dot(a.point, a.normal) - dot(b.point, b.normal)).abs() < 0.02 && (b.point[1] - 300.0).abs() < 0.1, "{:?} {:?}", a.point, b.point);
    }
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

/// Direct authoring on a real core with two different kinds of branches: a
/// socket-mounted appendage and a user-defined fork. No axial skeleton.
#[test]
fn spineless_authored_rest_bakes_actual_branches_shapes_and_travel() {
    use gb_core::math::*;
    use common::{cli, glb_world_at, scratch, write_json, read_json};
    use std::path::{Path, PathBuf};
    let tmp = scratch("spineless-authored");
    let mut v = json!({"format":"globberator.recipe","name":"core_controls",
        "body":star(5,false),"clay":{"voxel":0.015},"scale":{"metersPerUnit":0.4},
        "limbs":[{"uid":"attachment","role":"arm","mount":{"socket":"arm_1"},
            "segments":[[0.08,-0.025,0.01],[0.06,0.025,0.01]],"radii":[0.035,0.023,0.014]}],
        "skeleton":{"joints":[{"id":"fork","parent":"core","at":[0,0.07,0],"radius":0.035},
            {"id":"prong","parent":"fork","at":[0.06,0.07,0],"radius":0.022,"socket":"tip"},
            {"id":"side","parent":"fork","at":[-0.06,0.06,0],"radius":0.021}]},
        "shapes":{"bulge":{"ops":[{"op":"inflate","mask":{"sphere":[0,0.06,0]},"radius":0.09,"falloff":0.07,"strength":0.025}]}},
        "motion":{"include":["idle","pulse","retimed"],"clips":{"idle":{"from":"rest","ground":false,"length":1,"tracks":{}},"pulse":{"from":"rest","ground":false,"length":1,"loop":true,"tracks":{"bone:core.rotation":[[0,0,0,0],[0.5,0,1,0],[1,0,0,0]]}},"retimed":{"copy":"pulse","speed":1.4}}}});
    // Declare stock pulse and direct branches before either build: the
    // stock-byte equality assertion must not compare different rig metadata.
    common::intent(&mut v,"core",json!({"type":"hinge","axis":[0,1,0],"min":-2,"max":2}));
    for n in ["arm_0","arm_1","arm_2","arm_3","arm_4"] {
        common::intent(&mut v,n,common::swing([0.,1.,0.],[0.,0.,1.],25.,[0.,0.]));
    }
    common::intent(&mut v,"fork",common::swing([0.,0.,1.],[0.,1.,0.],30.,[0.,0.]));
    // Its authored socket faces +Z, so the stock pulse uses cross(+Z,+Y)
    // = -X with signed sinusoidal excursions of ±14.33°. The delayed direct
    // X rotation reaches +25°. One signed hinge covers both actions.
    common::intent(&mut v,"prong",json!({"type":"hinge","axis":[1,0,0],"min":-15,"max":25}));
    common::intent(&mut v,"side",json!({"translation":[[0,0.03],[0,0],[0,0]]}));
    let opts=gb_tools::BuildOptions { triangles:vec![3000,1500,700],texture:64,ao_rays:4,..Default::default() };
    let stock=gb_tools::build_asset(&Recipe::from_value(v.clone()).unwrap(),&opts).unwrap();
    let socket_owner=&stock.asset.layout.sockets.iter().find(|s|s.name=="arm_1").unwrap().owner;
    assert_eq!(socket_owner,"arm_1");
    assert!(stock.asset.layout.spine.is_none() && stock.asset.bone("fork").is_some());
    let child = stock.asset.layout.limbs[0].1.bones[0].clone();
    let a = stock.asset.bone(&child).unwrap();
    assert_eq!(a.parent,Some(stock.asset.bone_index["arm_1"]));
    v["motion"]["clips"]["still"]=json!({"from":"rest","length":1,"tracks":{},"ground":[[0,0.4],[0.6,1]]});
    v["motion"]["clips"]["gesture"]=json!({"from":"rest","length":1,"ground":false,
        "rootMotion":[[0,0,0,0,0],[0.5,0.05,0.04,0.18,15],[1,0.1,0.08,0.36,30]],
        "tracks":{"bone:fork.rotation":{"keys":[[0,0,0,0],[0.5,25,0,0],[0.9,0,0,0]],"chain":["prong"],"delay":0.1},
            "bone:side.translation":[[0,0,0,0],[0.5,0.03,0,0],[1,0,0,0]],
            "bone:arm_1.rotation":[[0,0,0,0],[0.5,0,0,22],[1,0,0,0]],
            "shape:bulge":[[0,0],[0.5,1],[1,0]]}});
    v["motion"]["clips"]["lap"]=json!({"from":"rest","loop":true,"ground":false,
        "rootMotion":[[0,0,0,0,0],[0.5,0,0,0.15,0],[1,0,0,0.3,0]],
        "tracks":{"bone:fork.rotation":[[0,0,0,0],[0.5,0,15,0],[1,0,0,0]]}});
    v["motion"]["clips"]["fast_lap"]=json!({"copy":"lap","speed":2});
    let r=Recipe::from_value(v.clone()).unwrap();
    // Adding authored clips does not alter explicitly selected stock output.
    let same=gb_tools::build_asset(&r,&opts).unwrap();
    assert!(stock.glb==same.glb,"stock GLB changed with unselected authored clips");
    v["motion"]["include"]=json!(["still","gesture","lap","fast_lap"]);
    let recipe=tmp.join("r.json"); write_json(&recipe,&v);
    let plan=cli(&["motion","plan",recipe.to_str().unwrap(),"--strict"]).unwrap();
    assert!(plan["clips"].as_array().unwrap().iter().all(|p| p["underlay"]=="rest"),"{plan}");
    let list=cli(&["motion","list",recipe.to_str().unwrap()]).unwrap();
    for clip in ["still","gesture","lap","fast_lap"] { assert!(list["available"].as_array().unwrap().contains(&json!(clip)),"{list}"); }
    let build=|name:&str, root_flag:bool| {
        let path=tmp.join(name);
        let mut args=vec!["build",recipe.to_str().unwrap(),"--out",path.to_str().unwrap(),"--lods","3000,1500,700","--texture","64"];
        if root_flag { args.push("--root-motion"); }
        let out=cli(&args).unwrap(); common::assert_published_integrity(&out);
        PathBuf::from(out["glb"].as_str().unwrap())
    };
    let p=build("a",false); let q=build("b",false);
    assert_eq!(common::digest(&p),common::digest(&q),"explicit root path must export once and repeat byte-identically");
    let bad=tmp.join("refused");
    let e=cli(&["build",recipe.to_str().unwrap(),"--out",bad.to_str().unwrap(),"--root-motion"]).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("argument.retired","--root-motion"));assert_eq!(d.received.as_ref(),Some(&json!(true)));
    assert!(!bad.exists());
    let meta=common::glb_json(&p);
    let clip_meta=|name:&str| &meta["animations"].as_array().unwrap().iter().find(|a|a["name"]==name).unwrap()["extras"]["globberator"];
    assert_eq!(clip_meta("still")["groundTimes"],json!([[0.,0.4],[0.6,1.]]));
    assert_eq!(clip_meta("still")["rootMotion"],false);
    assert_eq!(clip_meta("gesture")["travel"].as_array().unwrap().last().unwrap(),&json!([0.04,0.032,0.144,30.]));
    assert_eq!(clip_meta("lap")["travel"].as_array().unwrap().last().unwrap(),&json!([0.,0.,0.12,0.]));
    assert_eq!(clip_meta("fast_lap")["travel"].as_array().unwrap().last().unwrap(),&json!([0.,0.,0.12,0.]));
    assert_eq!(clip_meta("gesture")["events"],json!([]));
    let rest=glb_world_at(&p,None,0.);
    for clip in ["still","gesture","lap"] {
        let start=glb_world_at(&p,Some(clip),0.);
        for name in stock.asset.bones.iter().map(|b| &b.name) {
            assert!(len(sub(start[name].0,rest[name].0))<2e-6,"{clip} {name} moved at start");
        }
    }
    let mid=glb_world_at(&p,Some("gesture"),0.5);
    let expected_root=[0.02,0.016,0.072];
    assert!(len(sub(mid["root"].0,expected_root))<2e-6);
    let undo=|p:V3| quat_rotate(quat_axis_angle([0.,1.,0.],-15f64.to_radians()),sub(p,expected_root));
    assert!(len(sub(undo(mid["arm_0"].0),rest["arm_0"].0))<2e-6,"untracked radial arm moved");
    assert!(len(sub(undo(mid[&child].0),rest[&child].0))>0.015,"socket appendage did not follow owner");
    assert!(len(sub(undo(mid["prong"].0),rest["prong"].0))>0.008,"authored child did not move");
    assert!(len(sub(undo(mid["side"].0),rest["side"].0))>0.008,"authored side branch did not move");
    let glb=GlbAsset::load(&std::fs::read(&p).unwrap()).unwrap();
    let mut unmorphed=GlbAsset::load(&std::fs::read(&p).unwrap()).unwrap();
    for animation in unmorphed.glb.json["animations"].as_array_mut().unwrap() {
        animation["channels"].as_array_mut().unwrap().retain(|c| c["target"]["path"]!="weights");
    }
    assert_eq!(glb.mesh_nodes().len(),3);
    for lod in 0..3 {
        let sample=|g:&GlbAsset,t:f64| g.scene(lod,Some("gesture"),t,false).unwrap().meshes.remove(0).positions;
        let a=sample(&glb,0.5); let b=sample(&unmorphed,0.5);
        let d=a.chunks_exact(3).zip(b.chunks_exact(3)).map(|(x,y)|len(sub([x[0],x[1],x[2]].map(|v|v as f64),[y[0],y[1],y[2]].map(|v|v as f64)))).fold(0.,f64::max);
        assert!(d>0.006 && d<0.014,"LOD {lod} morph displacement {d}");
    }
    for (name,duration) in [("lap",1.),("fast_lap",0.5)] {
        let a=glb_world_at(&p,Some(name),0.); let b=glb_world_at(&p,Some(name),duration);
        for id in stock.asset.bones.iter().map(|b| &b.name) { assert!(len(sub(sub(b[id].0,a[id].0),[0.,0.,0.12]))<2e-6,"{name} {id} does not close locally"); }
    }
    let tools=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let three=std::env::var_os("GB_THREE_DIR").map(PathBuf::from).unwrap_or_else(||tools.clone());
    if three.join("node_modules/three/package.json").exists() {
        let samples=tmp.join("samples.json");
        cli(&["motion","samples",p.to_str().unwrap(),"--out",samples.to_str().unwrap(),"--every","9"]).unwrap();
        let out=tmp.join("three.json");
        let status=std::process::Command::new("node").arg(tools.join("three_motion_parity.mjs")).arg(&three).arg(&p).arg(&samples).arg(&out).status().unwrap();
        let r=read_json(&out);
        assert!(status.success() && r["pass"]==true,"{r}");
    } else { eprintln!("Three.js parity skipped: install pinned dependency"); }
}

#[test]
fn spineless_rest_refuses_unknown_or_unsupported_authoring() {
    let v=json!({"format":"globberator.recipe","body":star(3,false),"clay":{"voxel":0.02}});
    let r=Recipe::from_value(v.clone()).unwrap();
    let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
    for (clip,expected) in [
        (json!({"from":"rest","tracks":{"bone:no_such.rotation":[[0,0,0,0]]}}),"unknown bone"),
        (json!({"from":"rest","tracks":{"bone:root.translation":[[0,0,0,0]]}}),"scene root is reserved"),
        (json!({"from":"rest","tracks":{"bone:arm_0.rotation":{"keys":[[0,0,0,0]],"chain":["arm_1"]}}}),"direct child"),
        (json!({"from":"rest","tracks":{"body_lift":[[0,1]]}}),"spineless rest clips use"),
        (json!({"from":"rest","ops":[{"op":"settle"}]}),"motion.clips.bad.ops[0].op"),
        (json!({"from":"rest","rootMotion":[[0,0,0,0,0],[1,0,0,0.2,90]],"loop":true}),"matching start/end"),
        (json!({"from":"idle","tracks":{}}),"from"),
        (json!({"from":"rest","tracks":{"shape:no_such":[[0,0]]}}),"no shape"),
        (json!({"from":"rest","tracks":{},"length":1000000}),"8 million bone samples"),
    ] {
        let mut r=r.clone(); r.0["motion"]["clips"]["bad"]=clip;
        let err=gb_motion::core_body::plan(&asset,&r,Some(&["bad".into()]),false).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let code=match expected{"unknown bone"=>"rig.unknownBone","scene root is reserved"=>"motion.reservedRoot","direct child"=>"motion.trackChainParent","spineless rest clips use"=>"motion.spinelessTrack","motion.clips.bad.ops[0].op"=>"motion.spinelessOp","matching start/end"=>"motion.rootLoopSeam","from"=>"motion.invalidSource","no shape"=>"motion.unknownShape",_=>"motion.boneSampleLimit"};assert_eq!(d.code,code);assert!(d.allowed.is_object());
        assert!(gb_motion::build_clips(&asset,&r,Some(&["bad".into()])).is_err());
    }
}

/// #284: the same opted-in springy tail on a radial and spine-backed body.
/// The underlying spineless recorder must not advertise/build motion that
/// silently discards an explicit spring. Geometry-only and tuning-only
/// inputs still work, and the real axial GLB contains the spring channels.
#[test]
fn spineless_dynamics_refusal_is_selected_and_precise() {
    use common::{cli, glb_json, scratch, write_json};
    use serde_json::Value;
    let tmp = scratch("spineless-dynamics");
    let radial: Value = serde_json::from_str(include_str!("fixtures/spineless_dynamics_radial.json")).unwrap();
    let axial: Value = serde_json::from_str(include_str!("fixtures/spineless_dynamics_axial.json")).unwrap();
    let put = |name: &str, r: &Value| {
        let p = tmp.join(format!("{name}.json")); write_json(&p, r); p
    };
    let rad = put("radial", &radial);
    let spine = put("axial", &axial);
    let build = |r: &std::path::Path, name: &str, extra: &[&str]| {
        let out = tmp.join(name);
        let mut args = vec!["build", r.to_str().unwrap(), "--out", out.to_str().unwrap(), "--dense"];
        args.extend_from_slice(extra);
        cli(&args)
    };
    let err = build(&rad, "bad", &[]).unwrap_err();
    let e = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed unsupported dynamics");
    assert_eq!(e.code, "motion.unsupportedDynamics");
    assert_eq!(e.path, "/parts/0/params/dynamics");
    assert_eq!(e.id,radial["parts"][0]["uid"].as_str().unwrap());
    assert!(radial["parts"][0]["params"]["dynamics"].is_object());
    let output=tmp.join("bad");
    assert!(!output.exists() || std::fs::read_dir(&output).unwrap().next().is_none(),"refused build wrote output");
    let plan = cli(&["motion", "plan", rad.to_str().unwrap()]).unwrap_err();
    let d=plan.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed planning refusal");
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(e.code,e.path.as_str(),e.id.as_str()));
    let list = cli(&["motion", "list", rad.to_str().unwrap()]).unwrap();
    let blocked=list["blocked"]["c"].as_str().unwrap();
    assert!(blocked.contains("motion.unsupportedDynamics")&&blocked.contains("/parts/0/params/dynamics"));

    let mesh = build(&rad, "geometry", &["--no-anim"]).unwrap();
    let mesh_json = glb_json(std::path::Path::new(mesh["glb"].as_str().unwrap()));
    assert!(mesh_json["animations"].as_array().is_none_or(|a| a.is_empty()));
    let mut no_clips = radial.clone();
    no_clips["motion"]["include"] = json!([]);
    let no_clips = put("no-clips", &no_clips);
    build(&no_clips, "empty-selection", &[]).unwrap();

    // Tuning the global spring without opting in cannot invalidate direct
    // authored motion. Explicit false and null are not opt-ins either.
    let mut direct = radial.clone();
    direct["parts"][0]["params"]["dynamics"] = json!(false);
    direct["motion"]["dynamics"] = json!({"appendage":{"freq":2}});
    direct["motion"]["clips"]["c"]["tracks"]["bone:tail.rotation"] =
        json!([[0,0,0,0],[0.5,0,12,0],[1,0,0,0]]);
    let direct_file = put("direct", &direct);
    let direct_glb = build(&direct_file, "ok", &[]).unwrap();
    direct["parts"][0]["params"]["dynamics"] = Value::Null;
    build(&put("null", &direct), "null", &[]).unwrap();

    let rotation_nodes = |p: &str| {
        let g = glb_json(std::path::Path::new(p));
        g["animations"][0]["channels"].as_array().unwrap().iter()
            .filter(|ch| ch["target"]["path"] == "rotation")
            .map(|ch| g["nodes"][ch["target"]["node"].as_u64().unwrap() as usize]["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let direct_names = rotation_nodes(direct_glb["glb"].as_str().unwrap());
    assert!(direct_names.contains(&"core".into()) && direct_names.contains(&"tail".into()));
    assert!(!direct_names.contains(&"tail_1".into()) && !direct_names.contains(&"tail_2".into()));
    let axial_glb = build(&spine, "axial", &[]).unwrap();
    let axial_names = rotation_nodes(axial_glb["glb"].as_str().unwrap());
    for name in ["pelvis", "tail", "tail_1", "tail_2"] {
        assert!(axial_names.contains(&name.to_string()), "missing axial spring channel {name}: {axial_names:?}");
    }

    // Limbs have their own opt-in field; report that source path instead.
    let mut limb = radial.clone();
    limb["parts"][0]["params"]["dynamics"] = json!(false);
    limb["limbs"] = json!([{"uid":"spring","generator":"chain","role":"arm","mirror":false,
        "mount":{"socket":"arm_1"},"segments":[[0.12,0.02,0.0]],"radii":[0.03,0.02],"dynamics":{}}]);
    let limb = Recipe::from_value(limb).unwrap();
    let asset = gb_rig::assemble(&limb, &Default::default()).unwrap();
    let err = gb_motion::core_body::plan(&asset, &limb, None, false).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().path, "/limbs/0/dynamics");
}
