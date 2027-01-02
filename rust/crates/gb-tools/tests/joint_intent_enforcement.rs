//! Global zero-range contract on actual authored motion; no literal lock or
//! guessed role. These controls are deliberately generic procedural bodies.
mod common;
use gb_core::{math::*,Recipe};
use gb_motion::{Channel,Clip,Track};
use serde_json::{json,Value};

fn recipe()->Value{
    let mut r=common::blank(&[[0.2,-0.3,0.12,0.1],[0.25,0.,0.14,0.12],[0.3,0.3,0.09,0.08]],&["base","chest","head"]);
    r["scale"]=json!({"metersPerUnit":0.7});
    r["skeleton"]=json!({"joints":[{"id":"probe","parent":"chest","at":[0.04,0.09,0.05],"radius":0.03},
        {"id":"tip","parent":"probe","at":[0.05,0.08,0.02],"radius":0.02}]});
    r
}
fn clip(r:&mut Value,tracks:Value){
    r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{"from":"rest","ground":false,"length":1,"tracks":tracks}}});
}
fn build(r:&Value,label:&str,extra:&[&str])->anyhow::Result<Value>{
    let dir=common::scratch(label);let p=dir.join("recipe.json");
    common::write_json(&p,r);
    let out=dir.join("out");
    let mut a=vec!["build",p.to_str().unwrap(),"--out",out.to_str().unwrap(),"--lods","3000,1500,700","--texture","128"];
    a.extend_from_slice(extra);common::cli(&a)
}
fn failure(r:&Value,label:&str)->gb_core::diagnostic::Diagnostic{
    build(r,label,&[]).unwrap_err().downcast().unwrap()
}
#[test]
fn default_zero_declares_no_lock_and_geometry_only_still_builds(){
    let mut r=recipe();clip(&mut r,json!({"bone:probe.rotation":[[0,0,0,0],[1,25,0,0]]}));
    assert!(build(&r,"joint-intent-geometry-only",&["--no-anim"]).is_ok());
    let e=failure(&r,"joint-intent-zero-rotation");
    assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());assert!(e.allowed.is_object());
    clip(&mut r,json!({}));
    let out=build(&r,"joint-intent-zero-still",&[]).unwrap();
    common::assert_published_integrity(&out);
    let rr=Recipe::from_value(r).unwrap();let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&a,&rr).unwrap();
    let b=a.bone_index["probe"];
    assert!(matches!(table.rows[b].intent.rotation,gb_rig::joint_limits::RotationIntent::Undeclared));
    assert!(matches!(table.rows[b].intent.effective_rotation(),gb_rig::joint_limits::Limit::Zero));
}
#[test]
fn priority_overwrites_and_eased_full_turns_cannot_hide_undeclared_motion(){
    let mut r=recipe();clip(&mut r,json!({"bone:probe.rotation":[[0,0,0,0],[1,360,0,0]]}));
    let e=failure(&r,"joint-intent-full-turn");
    assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());assert!(e.allowed.is_object());
    clip(&mut r,json!({"bone:probe.rotation":{"interpolation":"continuous","keys":[[0,0,0,0],[1,360,0,0]]}}));
    assert!(build(&r,"joint-intent-continuous-hold",&[]).is_ok());
    clip(&mut r,json!({"bone:probe.rotation":[[0,0,0,0],[1,20,0,0]]}));
    // Direct clips no longer allow a separate base/overlay. Instead an
    // explicit typed op would counter the track; even then its underlying
    // undeclared rotation request must be rejected before blending.
    r["motion"]["clips"]["act"]["ops"]=json!([{"id":"counter","op":"wave","chain":"bone:probe","axis":[1,0,0],
         "amp":0,"bias":0,"cycles":1,"blend":"override","priority":1}]);
    let e=failure(&r,"joint-intent-cancel");
    assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());assert!(e.allowed.is_object());
    clip(&mut r,json!({}));
    r["motion"]["clips"]["act"]["ops"]=json!([
        {"id":"sweep","op":"wave","chain":"bone:probe","axis":[1,0,0],"amp":20,"cycles":1,"start":0,"end":1}
    ]);
    let e=failure(&r,"joint-intent-typed-wave");
    assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());assert!(e.allowed.is_object());
}
#[test]
fn explicit_nonzero_pose_and_actual_declared_bounds_not_bind_pose_are_checked(){
    let mut r=recipe();
    r["rig"]["constraints"]=json!({"probe":{"type":"hinge","axis":[1,0,0],"min":10,"max":40}});
    clip(&mut r,json!({"bone:probe.rotation":[[0,20,0,0],[1,35,0,0]]}));
    assert!(build(&r,"joint-intent-nonzero-pose",&[]).is_ok());
    clip(&mut r,json!({}));
    let e=failure(&r,"joint-intent-omitted");
    assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());assert!(e.allowed.is_object());
    clip(&mut r,json!({"bone:probe.rotation":[[0,20,0,0],[1,60,0,0]]}));
    let e=failure(&r,"joint-intent-outside");assert_eq!(e.code,"motion.jointIntent");assert_eq!(e.id,"probe");assert!(e.received.is_some());
    // This is an explicitly declared zero-width allowed pose, not a
    // permanent lock. Bind identity is not an animated allowed pose here.
    r["rig"]["constraints"]["probe"]["min"]=json!(25);
    r["rig"]["constraints"]["probe"]["max"]=json!(25);
    clip(&mut r,json!({"bone:probe.rotation":[[0,25,0,0],[1,25,0,0]]}));
    assert!(build(&r,"joint-intent-explicit-constant-pose",&[]).is_ok());
}
#[test]
fn undeclared_translation_reports_offset_and_range_without_authoring_advice() {
    let mut r=recipe();
    // A constant relative offset hits the exact same refusal value at t=0,
    // rather than the first tiny nonzero interpolated key of a moving track.
    clip(&mut r,json!({"bone:probe.translation":[[0,0.03,0,0],[1,0.03,0,0]]}));
    let err=failure(&r,"joint-intent-undeclared-translation-guidance");
    assert_eq!((err.code,err.path.as_str(),err.id.as_str()),("motion.jointIntent","/rig/constraints/probe","probe"));let got=err.received.as_ref().unwrap();assert!((got["magnitude"].as_f64().unwrap()-0.03).abs()<1e-6);assert_eq!(err.allowed["range"],json!([[0.0,0.0],[0.0,0.0],[0.0,0.0]]));
    r["rig"]["constraints"]=json!({"probe":{"translation":[[-0.04,0.04],[-0.04,0.04],[-0.04,0.04]]}});
    assert!(build(&r,"joint-intent-intentional-translation",&[]).is_ok());
}
#[test]
fn translation_uses_placed_frame_and_scale_is_independently_declared(){
    let mut r=recipe();
    r["skeleton"]["joints"][0]["rotate"]=json!([0,0,90]);
    r["skeleton"]["joints"][0]["constraint"]=json!({"translation":[[0,0],[-0.04,0.04],[0,0]]});
    // Local declared Y is actual rest-world -X on this placed joint.
    clip(&mut r,json!({"bone:probe.translation":[[0,0,0,0],[1,0.03,0,0]]}));
    assert!(build(&r,"joint-intent-local-translation",&[]).is_ok());
    clip(&mut r,json!({"bone:probe.translation":[[0,0,0,0],[1,0,0.03,0]]}));
    let err=failure(&r,"joint-intent-wrong-translation-axis");
    assert_eq!(err.code,"motion.jointIntent");assert_eq!(err.id,"probe");assert_eq!(err.allowed["range"],json!([[0.0,0.0],[-0.04,0.04],[0.0,0.0]]));assert!(err.received.is_some());
    let rr=Recipe::from_value(r.clone()).unwrap();let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let b=a.bone_index["tip"];
    let clip=Clip{name:"scale_probe".into(),duration:1.,times:vec![0.,1.],tracks:vec![Track{bone:b,channel:Channel::Scale(vec![[1.,1.,1.],[1.,1.1,1.]])}],
        report:json!({}),shapes:vec![],glides:vec![],before:None,dents:vec![],pressed:vec![],skin_anchor_triangles:vec![],settle_pressure:vec![]};
    let e=gb_motion::intent::require_baked(&a,&rr,&[clip.clone()]).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");assert!(d.received.is_some());
    r["rig"]["constraints"]=json!({"tip":{"scale":[[1,1],[0.9,1.2],[1,1]]}});
    let rr=Recipe::from_value(r).unwrap();
    assert!(gb_motion::intent::require_baked(&a,&rr,&[clip]).is_ok());
}
#[test]
fn authored_rotated_heading_tracks_remain_in_original_actual_bind_axes(){
    let mut r=recipe();
    for s in r["spine"].as_array_mut().unwrap(){s["x"]=s["z"].clone();s["z"]=json!(0.);}
    r["limbs"]=json!([common::limb("leg","leg",json!(["r0","r1",0.6]),145.,0.7,
        json!([[0.,-0.1,0.03],[0.,-0.11,-0.02]]),json!([0.035,0.028,0.02]))]);
    r["rig"]["constraints"]=json!({"chest":{"type":"hinge","axis":[1,0,0],"min":-30,"max":40}});
    clip(&mut r,json!({"bone:chest.rotation":[[0,0,0,0],[0.5,30,0,0],[1,30,0,0]]}));
    let out=build(&r,"joint-intent-turned-direct",&[]).unwrap();
    let g=gb_render::scene::GlbAsset::load(&std::fs::read(out["glb"].as_str().unwrap()).unwrap()).unwrap();
    let joints=g.joint_transforms(Some("act"),0.5).unwrap();
    let chest=joints.iter().find(|j|j.name=="chest").unwrap();
    let x=norm(chest.basis[0]);let y=norm(chest.basis[1]);
    assert!(len(sub(x,[1.,0.,0.]))<1e-4,"world X was reinterpreted: {x:?}");
    assert!(len(sub(y,[0.,30_f64.to_radians().cos(),30_f64.to_radians().sin()]))<1e-3,"{y:?}");
}

#[path = "common/bodies.rs"]
mod bodies;

#[test]
fn procedural_missing_authority_aggregates_selected_clips_and_actual_joint_paths(){
    let mut r=bodies::walker("missing procedural authority");
    for (name,length) in [("walk",1.1),("run",0.65)] {
        r["motion"]["clips"][name]=json!({"from":"rest","length":length,"loop":true,"ground":true,
            "tracks":{"crouch":[[0,0.],[length*0.5,0.35],[length,0.]]}});
    }
    r["limbs"][0].as_object_mut().unwrap().remove("articulation");
    r["limbs"][1]["articulation"]["joints"]=json!([{"bend":[-30,80]},null]);
    r["motion"]["clips"]["neutral"]=json!({"from":"rest","ground":false,"length":0.5,"tracks":{}});
    r["motion"]["clips"]["reverse"]=json!({"copy":"walk","speed":-1,"mirror":true});
    let rr=Recipe::from_value(r.clone()).unwrap();let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let e=gb_motion::posed_clips(&a,&rr,Some(&["walk".into(),"run".into()])).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");let rows=d.received.as_ref().unwrap().as_array().unwrap();
    for clip in ["walk","run"]{assert!(rows.iter().any(|r|r["clip"]==clip));}assert!(!rows.iter().any(|r|r["clip"]=="idle"));
    for path in ["/limbs/0/articulation","/limbs/1/articulation/joints/0"]{assert!(rows.iter().any(|r|r["path"]==path));}for bone in ["fore_upper_L","fore_upper_R"]{assert!(rows.iter().any(|r|r["bone"]==bone));}
    let e=gb_motion::posed_clips(&a,&rr,Some(&["reverse".into()])).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let rows=d.received.as_ref().unwrap().as_array().unwrap();assert!(rows.iter().any(|r|r["clip"]=="reverse"&&r["sourceClip"]=="walk"));assert!(!rows.iter().any(|r|r["clip"]=="run"));
    // A missing range is not a requirement to declare every joint solely to
    // construct an asset or record genuinely unchanged rest-only motion.
    assert!(gb_motion::posed_clips(&a,&rr,Some(&["neutral".into()])).is_ok());
    r["motion"]["include"]=json!(["neutral"]);
    assert!(build(&r,"procedural-unselected-rest",&[]).is_ok());
    r["motion"]["include"]=json!(["walk","run"]);
    assert!(build(&r,"procedural-geometry-only",&["--no-anim"]).is_ok());
    let e=failure(&r,"procedural-missing-selected");
    let rows=e.received.as_ref().unwrap().as_array().unwrap();assert!(rows.iter().any(|r|r["clip"]=="walk"));assert!(rows.iter().any(|r|r["clip"]=="run"));
}

#[test]
fn procedural_explicit_fixed_and_narrow_rotation_are_intentional_constraints(){
    let mut r=bodies::walker("deliberate constrained stance");
    r["motion"]["clips"]["walk"]=json!({"from":"rest","length":1.1,"loop":true,"ground":true,
        "tracks":{"crouch":[[0,0.],[0.55,0.1],[1.1,0.]]}});
    // Only these existing controls are constrained; remaining walker authority
    // is unchanged. A missed procedural foot target remains measured, not a
    // missing declaration and not a reason to unlock an intended fixed joint.
    r["limbs"][0]["articulation"]["first"]=json!({"type":"fixed"});
    r["limbs"][1]["articulation"]["first"]=json!({"type":"hinge","axis":[1,0,0],"min":-1,"max":1});
    let rr=Recipe::from_value(r).unwrap();let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let clips=gb_motion::posed_clips(&a,&rr,Some(&["walk".into()])).unwrap();
    assert_eq!(clips.len(),1);
    assert!(clips[0].report.get("missingIkRotationRequests").is_none());
    let misses=clips[0].report["proceduralIk"]["peakSolverAttemptEndpointMissRecipeUnits"].as_object().unwrap();
    assert!(misses.values().any(|v|v.as_f64().is_some_and(|x|x>0.)));
}

#[test]
fn passive_arm_tip_needs_no_rotation_authority_for_a_position_only_request(){
    let mut r=common::seal();
    // This control intentionally retains the stock centered axial sway;
    // its first skeletal root is named tail, not an independent appendage.
    // Same calibrated finite X envelope as the earlier seal controls.
    r["rig"]["constraints"]["tail"]["translation"][0]=json!([-0.08,0.08]);
    let turn=json!({"type":"free","forward":[1,0,0],"up":[0,1,0]});
    // The three moving spans can aim the arm, while the terminal pivot is
    // not a wrist orientation target or a nonzero-offset support point.
    r["limbs"][0]["articulation"]=json!({"first":turn,"joints":[turn,turn]});
    // Use an intentionally moving hand target on a short repeating idle
    // underlay. This suppresses unrelated stock breathing and gaze motion
    // (idle_rate=0), rather than widening the old seal head constraint.
    r["motion"]=json!({"include":["point"],"clips":{"point":{"from":"rest","ground":false,
        "length":1,"loop":true,"tracks":{"fin.hand":[[0,0.75,-0.2,-0.3],[0.5,0.55,0.15,-0.55],[1,0.75,-0.2,-0.3]]}}}});
    let rr=Recipe::from_value(r).unwrap();let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&a,&rr).unwrap();
    let terminal=a.bone_index[a.layout.limbs.iter().find(|(k,_)|k=="fin_L").unwrap().1.bones.last().unwrap()];
    assert!(matches!(table.rows[terminal].intent.rotation,gb_rig::joint_limits::RotationIntent::Undeclared));
    let clips=gb_motion::posed_clips(&a,&rr,Some(&["point".into()])).unwrap();
    assert!(clips[0].report.get("missingIkRotationRequests").is_none());
    let root=a.bone_index["fin_0_L"];
    assert!(clips[0].tracks.iter().filter(|t|t.bone==root).any(|t|match &t.channel {
        Channel::Rotation(q)=>q.windows(2).any(|w|gb_rig::joint_limits::Limit::Zero.past(quat_mul(quat_conj(w[0].map(f64::from)),w[1].map(f64::from)))>0.01),
        _=>false
    }),"the hand target should actually move the arm");
    assert!(clips[0].tracks.iter().filter(|t|t.bone==terminal).all(|t|match &t.channel {
        Channel::Rotation(q)=>q.iter().all(|v|gb_rig::joint_limits::Limit::Zero.past(v.map(f64::from))<1e-4),
        _=>true
    }));
}

#[test]
fn reports_all_missing_baked_trunk_channels_in_one_selected_build(){
    let mut r=bodies::walker("missing trunk authority");
    // Bake actual intentionally authored channels with their real ranges.
    // Then check the same actual tracks against the geometry-only contract
    // without those ranges, exercising post-bake aggregation independently
    // of the earlier authored-request refusal and any stock behavior.
    r["motion"]["include"]=json!(["walk","run"]);
    for name in ["walk","run"] {r["motion"]["clips"][name]=json!({"from":"rest","ground":false,"length":1,"tracks":{
        "bone:pelvis.translation":[[0,0,0,0],[1,0,0.1,0]],
        "bone:chest.rotation":[[0,0,0,0],[1,10,0,0]],
        "bone:head.rotation":[[0,0,0,0],[1,0,15,0]],
        "bone:tail_0.rotation":[[0,0,0,0],[1,0,20,0]]}});}
    let good=Recipe::from_value(r.clone()).unwrap();
    let asset=gb_rig::assemble(&good,&Default::default()).unwrap();
    let clips=gb_motion::posed_clips(&asset,&good,None).unwrap();
    r["rig"].as_object_mut().unwrap().remove("constraints");
    r["limbs"][2].as_object_mut().unwrap().remove("articulation");
    let absent=Recipe::from_value(r.clone()).unwrap();
    let bare=gb_rig::assemble(&absent,&Default::default()).unwrap();
    assert_eq!(asset.bones.len(),bare.bones.len());
    for (a,b) in asset.bones.iter().zip(&bare.bones) {
        assert_eq!((&a.name,a.parent,a.rest),(&b.name,b.parent,b.rest),"changed declaration must not alter bind geometry");
    }
    let e=gb_motion::intent::require_baked(&bare,&absent,&clips).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");let rows=d.received.as_ref().unwrap().as_array().unwrap();
    for path in ["/rig/constraints/pelvis","/rig/constraints/chest","/rig/constraints/head","/rig/constraints/tail_0"]{assert!(rows.iter().any(|r|r["path"]==path));}
    for clip in ["walk","run"]{assert!(rows.iter().any(|r|r["clip"]==clip));}assert!(!rows.iter().any(|r|r["clip"]=="trot"));
    for channel in ["rotation","translation"]{assert!(rows.iter().any(|r|r["channel"]==channel));}
    assert!(build(&r,"missing-baked-trunk-geometry-only",&["--no-anim"]).is_ok());
}

#[test]
fn grouped_ranges_are_exact_declarations_on_two_unlike_chains() {
    for (label, names, constraint, rotations) in [
        ("axial", ["base","chest"], json!({"type":"hinge","axis":[1,0,0],"min":-20,"max":35}),
         json!([[0,0,0,0],[0.5,20,0,0],[1,0,0,0]])),
        ("branch", ["probe","tip"], json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":35,"twist":[-15,15]}),
         json!([[0,0,0,0],[0.5,10,15,0],[1,0,0,0]])),
    ] {
        let mut explicit=recipe();
        explicit["rig"]["constraints"]=json!({(names[0]):constraint.clone(),(names[1]):constraint.clone()});
        let mut tracks=serde_json::Map::new();
        for name in names{tracks.insert(format!("bone:{name}.rotation"),rotations.clone());}
        clip(&mut explicit,Value::Object(tracks));
        let mut grouped=explicit.clone();
        grouped["rig"].as_object_mut().unwrap().remove("constraints");
        grouped["rig"]["constraintGroups"]=json!([{"joints":names,"constraint":constraint}]);
        let a=build(&explicit,&format!("group-exact-{label}"),&[]).unwrap();
        let b=build(&grouped,&format!("group-shorthand-{label}"),&[]).unwrap();
        let load=|out:&Value|gb_gltf::Glb::parse(&std::fs::read(out["glb"].as_str().unwrap()).unwrap()).unwrap();
        let a=load(&a); let b=load(&b);
        assert!(a.bin==b.bin,"{label}: different binary export");
        for k in ["meshes","nodes","skins","animations","accessors","bufferViews"]{
            assert_eq!(a.json[k],b.json[k],"{label}/{k}");
        }
        let dir=common::scratch(&format!("group-resolve-{label}"));
        let path=dir.join("recipe.json");
        common::write_json(&path,&grouped);
        let p=path.to_str().unwrap();
        let got=common::cli(&["rig","resolve",p]).unwrap();
        let argv=gb_tools::actions::to_argv("rig",&json!({"action":"resolve","recipe":p})).unwrap();
        assert_eq!(got,gb_tools::cmd::dispatch(&argv).unwrap());
        let rows=got["jointIntents"]["rows"].as_array().unwrap();
        for n in names{
            let row=rows.iter().find(|r|r["bone"]==n).unwrap();
            assert_eq!(row["intent"]["rotation"]["source"],"/rig/constraintGroups/0/constraint");
        }
        let row=rows.iter().find(|r|r["bone"]=="head").unwrap();
        assert_eq!(row["effectiveRotation"]["kind"],"zero");
    }
}

#[test]
fn grouped_ranges_reject_ambiguous_or_invalid_members() {
    let mut r=recipe();
    let group=json!({"joints":["probe","tip"],"constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}});
    r["rig"]["constraintGroups"]=json!([group.clone()]);
    clip(&mut r,json!({}));
    let mut cases=vec![];
    let mut bad=r.clone(); bad["rig"]["constraintGroups"][0]["joints"][1]=json!("unknown");
    cases.push((bad,"/rig/constraintGroups/0/joints/1","rig.unknownBone"));
    let mut bad=r.clone(); bad["rig"]["constraintGroups"][0]["joints"][1]=json!("probe");
    cases.push((bad,"/rig/constraintGroups/0/joints/1","rig.duplicateGroupJoint"));
    let mut bad=r.clone(); bad["rig"]["constraints"]=json!({"tip":{"type":"fixed"}});
    cases.push((bad,"/rig/constraintGroups/0/joints/1","rig.conflictingGroupConstraint"));
    let mut bad=r.clone(); bad["rig"]["constraintGroups"][0]["constraint"].as_object_mut().unwrap().remove("axis");
    cases.push((bad,"/rig/constraintGroups/0/constraint","rig.incompleteGroupConstraint"));
    for (i,(bad,path,what)) in cases.into_iter().enumerate(){
        let err=failure(&bad,&format!("group-invalid-{i}"));
        assert_eq!((err.code,err.path.as_str()),(what,path));
        let got=err.received.as_ref().unwrap();
        match what {
            "rig.unknownBone"=>{assert_eq!(got,"unknown");assert!(err.allowed["enum"].as_array().unwrap().contains(&json!("probe")));},
            "rig.duplicateGroupJoint"=>{assert_eq!(got,"probe");assert_eq!(err.allowed["uniqueItems"],true);},
            "rig.conflictingGroupConstraint"=>{assert_eq!(got,&group["constraint"]);assert_eq!(err.allowed["maxDeclarationsPerChannel"],1);},
            "rig.incompleteGroupConstraint"=>{assert_eq!(got,&bad["rig"]["constraintGroups"][0]["constraint"]);assert_eq!(err.allowed["required"],json!(["axis"]));},
            _=>unreachable!(),
        }
    }
    // Independent channels and explicit zero-width rotation remain valid.
    r["rig"]["constraintGroups"][0]["constraint"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":0});
    r["rig"]["constraints"]=json!({"tip":{"translation":[[-0.01,0.01],[0,0],[0,0]]}});
    clip(&mut r,json!({"bone:tip.translation":[[0,0,0,0],[1,0.005,0,0]]}));
    assert!(build(&r,"group-independent",&[]).is_ok());
    clip(&mut r,json!({"bone:probe.rotation":[[0,0,0,0],[1,10,0,0]]}));
    let err=failure(&r,"group-zero-motion");
    assert_eq!((err.code,err.path.as_str(),err.id.as_str()),("motion.jointIntent","/rig/constraintGroups/0/constraint","probe"));assert!(err.received.is_some());
    // A declared zero-range coordinate must point back to its existing
    // shared declaration, not tell the author to add a conflicting row.
    r["rig"].as_object_mut().unwrap().remove("constraints");
    r["rig"]["constraintGroups"][0]["constraint"]=json!({"translation":[[-0.01,0.01],[0,0],[0,0]]});
    clip(&mut r,json!({"bone:tip.translation":[[0,0,0,0],[1,0.005,0,0]]}));
    assert!(build(&r,"group-translation-allowed",&[]).is_ok());
    clip(&mut r,json!({"bone:tip.translation":[[0,0,0,0],[1,0,0.005,0]]}));
    let err=failure(&r,"group-translation-zero-coordinate");
    assert_eq!((err.code,err.path.as_str(),err.id.as_str()),("motion.jointIntent","/rig/constraintGroups/0/constraint","tip"));assert_eq!(err.allowed["range"],json!([[-0.01,0.01],[0.0,0.0],[0.0,0.0]]));assert!(err.received.is_some());
}

#[test]
fn group_members_follow_topology_remap_and_axes_follow_heading() {
    let mut r=recipe();
    r["rig"]["constraintGroups"]=json!([{"joints":["base","chest"],"constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}]);
    let rr=Recipe::from_value(r.clone()).unwrap();
    let asset=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let (_,turned)=gb_motion::heading::turn_asset(&asset,&rr,std::f64::consts::FRAC_PI_2).unwrap();
    let axis: V3=serde_json::from_value(turned.0["rig"]["constraintGroups"][0]["constraint"]["axis"].clone()).unwrap();
    assert!(len(sub(axis,[0.,0.,-1.]))<1e-9,"{axis:?}");
    let changed=gb_tools::topology::remap_references(&mut r,&[("chest".into(),"new_chest".into())].into_iter().collect(),false).unwrap();
    assert!(changed.contains(&"/rig/constraintGroups/0/joints/1".into()));
    assert_eq!(r["rig"]["constraintGroups"][0]["joints"],json!(["base","new_chest"]));
}

#[test]
fn motion_plan_refuses_the_same_baked_joint_intent_as_try() {
    let mut r=recipe();clip(&mut r,json!({"bone:probe.rotation":[[0,0,0,0],[1,25,0,0]]}));
    let dir=common::scratch("plan-joint-intent");let p=dir.join("recipe.json");common::write_json(&p,&r);
    let path=p.to_str().unwrap(); let out=dir.join("try");
    let plan=common::cli(&["motion","plan",path,"--clips","act"]).unwrap_err();
    let attempt=common::cli(&["try",path,"--clip","act","--out",out.to_str().unwrap()]).unwrap_err();
    let a=plan.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    let b=attempt.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((a.code,a.id.as_str()),("motion.jointIntent","probe"));
    assert_eq!((a.code,&a.path,&a.id,&a.received,&a.allowed),(b.code,&b.path,&b.id,&b.received,&b.allowed));
    assert!(!out.exists());
}
