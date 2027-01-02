mod common;
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};

fn rig() -> Value {
    let mut r=gb_tools::ops::new_recipe("branched_fit","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});
    r["clay"]["voxel"]=json!(0.018);
    // This specific shared-branch fixture intentionally compares unrestricted
    // three-axis chest motion with constrained child hinges, and an
    // unobserved, independently authored free tag. Keep their explicit
    // reference frames rather than treating omission as a free joint.
    common::intent(&mut r,"chest",common::free());
    r["skeleton"]=json!({"joints":[
        {"id":"a","parent":"chest","at":[0.18,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"a_tip","parent":"a","at":[0.17,-0.08,0.04]},
        {"id":"b","parent":"chest","at":[-0.14,0.03,0.07],"constraint":{"type":"hinge","axis":[1,0,0],"min":-25,"max":40}},
        {"id":"b_tip","parent":"b","at":[-0.07,-0.2,0.1]},
        {"id":"tag","parent":"pelvis","at":[0.07,0.04,-0.08],"constraint":common::free()}
    ]});
    r["motion"]=json!({"fps":60,"include":["act","other"],"clips":{
        "act":{"from":"rest","length":1.2,"loop":false,"ground":false,"tracks":{
            "bone:tag.rotation":{"keys":[[0,0,0,0],[0.7,10,4,2],[1.2,0,0,0]],"interpolation":"continuous"}
        }},
        "other":{"from":"rest","length":1,"ground":false,"tracks":{"bone:chest.rotation":[[0,0,0,0],[1,0,8,0]]}}
    }});
    r
}
fn target(r: &Value) -> Value {
    let mut t=r.clone();
    let rows=|a:V3,b:V3|json!({"keys":[[0,0,0,0],[0.55,a[0],a[1],a[2]],[1.2,b[0],b[1],b[2]]],"interpolation":"continuous"});
    t["motion"]["clips"]["act"]["tracks"]["bone:chest.rotation"]=rows([8.,12.,-6.],[3.,-5.,10.]);
    t["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=rows([0.,0.,24.],[0.,0.,-16.]);
    t["motion"]["clips"]["act"]["tracks"]["bone:b.rotation"]=rows([20.,0.,0.],[-12.,0.,0.]);
    t["motion"]["clips"]["act"]["rootMotion"]=json!([[0,0,0,0,0],[0.55,0.05,0.03,0.1,0],[1.2,0.08,-0.02,0.2,0]]);
    t
}

fn observations(r: &Value) -> Value {
    let target=Recipe::from_value(target(r)).unwrap();
    // Observations come from a separately built actual GLB, not the fitter's
    // draft FK or its travel helper. The build report's unscaled floor shift
    // is converted explicitly into metres.
    let built=gb_tools::build_asset(&target,&gb_tools::BuildOptions {
        texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
    }).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let root=glb.joint_transforms(Some("act"),1.2).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    assert!(len(sub(root.position,[0.064,-0.016,0.16]))<1e-6);
    let map=[
        ("pelvis","pelvis",[0.,0.,0.]),("center","chest",[0.,0.,0.]),
        ("side","chest",[0.07,0.01,0.]),("up","chest",[0.,0.08,0.04]),
        ("a","a_tip",[0.,0.,0.]),("a_outer","a_tip",[0.03,0.04,0.]),
        ("b","b_tip",[0.,0.,0.]),("b_outer","b_tip",[0.,0.04,0.03])
    ];
    let mapping=map.iter().map(|(k,b,p)|(k.to_string(),json!({"bone":b,"offsetM":p}))).collect::<serde_json::Map<_,_>>();
    let samples:Vec<_>=[0.,0.23,0.55,0.91,1.2].into_iter().enumerate().map(|(i,t)| {
        let joints=glb.joint_transforms(Some("act"),t).unwrap();
        let points=map.iter().map(|(name,b,offset)|{
            let j=joints.iter().find(|j|j.name==*b).unwrap();
            let v=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
            let obs=if i==1 && *name=="a_outer" {Value::Null} else if i==3 && *name=="b_outer" {json!({"position":[5.,5.,5.],"confidence":0.})} else {json!({"position":v})};
            (name.to_string(),obs)
        }).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"points":points})
    }).collect();
    json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],"rotations":["chest","a","b","tag"],"rootTranslation":true,"landmarks":mapping,"samples":samples,"iterations":32})
}
fn invoke(r: &Value, o: &Value, tag: &str) -> anyhow::Result<(Value, std::path::PathBuf)> {
    let dir=common::scratch(tag);
    let rp=dir.join("r.json");let op=dir.join("observations.json");
    common::write_json(&rp,r);common::write_json(&op,o);
    let out=dir.join("out");
    let digest=common::digest(&rp);
    let result=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",op.to_str().unwrap(),"--out",out.to_str().unwrap()]);
    assert_eq!(digest,common::digest(&rp),"source recipe unchanged");
    if result.is_err(){assert!(!out.join("recipe.json").exists() && !out.join("landmark_fit.json").exists());}
    result.map(|v|(v,out))
}

#[test]
fn fits_shared_branch_and_root_to_observed_motion() {
    let r=rig();let obs=observations(&r);
    let (v,out)=invoke(&r,&obs,"landmark-fit-known").unwrap();
    println!("{}",v["summary"]);
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert!(v["summary"]["beforeRmsM"].as_f64().unwrap()>0.04);
    assert!(v["summary"]["afterRmsM"].as_f64().unwrap()<0.003,"{}",v["summary"]);
    assert_eq!(v["summary"]["observations"],38);
    assert_eq!(v["coverage"]["missing"],1);
    assert_eq!(v["coverage"]["zeroConfidence"],1);
    assert_eq!(v["untouchedTracks"],json!(["bone:tag.rotation"]));
    assert_eq!(v["unobservedControlsKept"],json!(["tag"]));
    let limits=&v["selectedLimitCheck"];
    assert_eq!(limits["withinTolerance"],true);
    assert_eq!(v["rigEvaluation"],"assembled");
    assert_eq!(limits["constrainedCheckedCount"],2);
    assert_eq!(limits["unconstrainedRotationCount"],2);
    assert_eq!(limits["unconstrainedRotations"],json!(["chest","tag"]));
    let row=|n|limits["byBone"].as_array().unwrap().iter().find(|r|r["bone"]==n).unwrap();
    assert_eq!(row("chest")["limit"],"free");
    assert_eq!(row("chest")["source"],"rig.constraints");
    assert_eq!(row("chest")["fitControlActive"],true);
    assert_eq!(row("chest")["constraintChecked"],false);
    assert!(row("chest")["offDegrees"].is_null());
    assert_eq!(row("tag")["fitControlActive"],false);
    assert_eq!(row("tag")["constraintChecked"],false);
    assert_eq!(row("a")["limit"],"hinge");
    assert_eq!(row("a")["source"],"constraint");
    assert_eq!(row("a")["constraintChecked"],true);
    assert!(row("a")["offDegrees"].is_number());
    assert_eq!(v["midpoints"].as_array().unwrap().len(),4);
    let candidate=common::read_json(&out.join("recipe.json"));
    assert_eq!(candidate["motion"]["clips"]["other"],r["motion"]["clips"]["other"]);
    assert_eq!(candidate["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],r["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
    assert_eq!(candidate["skeleton"],r["skeleton"]);
    assert_eq!(candidate["motion"]["include"],r["motion"]["include"]);
    assert_eq!(candidate["motion"]["clips"]["act"]["rootMotion"][0],json!([0.,0.,0.,0.,0.]));
    let end=candidate["motion"]["clips"]["act"]["rootMotion"].as_array().unwrap().last().unwrap();
    assert!((end[3].as_f64().unwrap()-0.2).abs()<0.005,"the scene actually travels: {end}");
    // Read actual final exported joints in the same explicit recipeWorld frame.
    let build=gb_tools::build_asset(&Recipe::from_value(candidate).unwrap(), &gb_tools::BuildOptions{
        texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
    }).unwrap();
    assert_eq!(build.report["validation"]["errors"],0,"{}",build.report["validation"]);
    let glb=gb_render::scene::GlbAsset::load(&build.glb).unwrap();
    assert_eq!(glb.animation_names(),vec!["act","other"]);
    let ground=glb.joint_transforms(None,0.).unwrap();
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    // Actual exported floor shift follows the posed rig's translation-only
    // pelvis, whose recipe-world position is invariant under grounded export.
    let pelvis=ground.iter().find(|j|j.name=="pelvis").unwrap().position;
    let floor=pelvis[1]-(draft.bone("pelvis").unwrap().rest[1]-draft.ground)*0.8;
    assert!((floor-build.report["groundShift"].as_f64().unwrap()*0.8).abs()<1e-6);
    let mut worst:f64=0.;
    let mut target_worst:f64=0.;
    for s in v["observations"].as_array().unwrap() {
        let frames=glb.joint_transforms(Some("act"),s["time"].as_f64().unwrap()).unwrap();
        for l in s["landmarks"].as_array().unwrap().iter().filter(|l|l["confidence"].is_number()) {
            let m=&obs["landmarks"][l["landmark"].as_str().unwrap()];
            let j=frames.iter().find(|j| j.name==m["bone"].as_str().unwrap()).unwrap();
            let offset:V3=serde_json::from_value(m["offsetM"].clone()).unwrap();
            let p=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
            let q:V3=serde_json::from_value(l["afterM"].clone()).unwrap();
            worst=worst.max(len(sub(p,q)));
            let original_target:V3=serde_json::from_value(l["targetM"].clone()).unwrap();
            target_worst=target_worst.max(len(sub(p,original_target)));
        }
    }
    println!("actual GLB worst draft agreement {worst:.8}m, target {target_worst:.8}m");
    assert!(worst<0.002,"export differs from evaluated candidate by {worst}m");
    assert!(target_worst<0.003,"export differs from observations by {target_worst}m");
    let root=glb.joint_transforms(Some("act"),1.2).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    assert!(len(sub(root.position,[0.064,-0.016,0.16]))<0.001, "scene root travel lost: {:?}",root.position);
    // Compare source and candidate local sampler contents without relying on
    // accessor indices (the fitted action legitimately has more channels).
    let source=gb_tools::build_asset(&Recipe::from_value(r).unwrap(),&gb_tools::BuildOptions{
        texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
    }).unwrap();
    let tracks=|bytes:&[u8], clip:&str, only:Option<&str>| {
        let g=gb_gltf::Glb::parse(bytes).unwrap();
        let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]==clip).unwrap();
        a["channels"].as_array().unwrap().iter().filter_map(|c|{
            let node=&g.json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"];
            if only.is_some_and(|n|node!=n) {return None;}
            let sampler=&a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            Some((format!("{}:{}",node,c["target"]["path"]),g.read(sampler["input"].as_u64().unwrap() as usize).unwrap(),g.read(sampler["output"].as_u64().unwrap() as usize).unwrap()))
        }).collect::<Vec<_>>()
    };
    assert_eq!(tracks(&source.glb,"other",None),tracks(&build.glb,"other",None));
    assert_eq!(tracks(&source.glb,"act",Some("tag")),tracks(&build.glb,"act",Some("tag")));
    let file=out.join("actual.glb");std::fs::write(file,&build.glb).unwrap();
    // Identical recipe shape at twice the physical scale: scale all metre
    // observations, offsets and Huber cutoff, but not prior weights.
    let mut bigger=common::read_json(&out.parent().unwrap().join("r.json"));
    bigger["scale"]["metersPerUnit"]=json!(1.6);
    let mut doubled=obs.clone();
    doubled["huberM"]=json!(0.08);
    for m in doubled["landmarks"].as_object_mut().unwrap().values_mut() {
        let v:V3=serde_json::from_value(m["offsetM"].clone()).unwrap();m["offsetM"]=json!(scale(v,2.));
    }
    for row in doubled["samples"].as_array_mut().unwrap() {
        for o in row["points"].as_object_mut().unwrap().values_mut().filter(|o|!o.is_null()) {
            let p:V3=serde_json::from_value(o["position"].clone()).unwrap();o["position"]=json!(scale(p,2.));
        }
    }
    let (scaled,scaled_out)=invoke(&bigger,&doubled,"landmark-fit-scale").unwrap();
    assert_eq!(scaled["candidateWritten"],true);
    assert!((scaled["regularization"]["referenceLengthM"].as_f64().unwrap()/v["regularization"]["referenceLengthM"].as_f64().unwrap()-2.).abs()<1e-10);
    assert!((scaled["summary"]["afterRmsM"].as_f64().unwrap()*0.5-v["summary"]["afterRmsM"].as_f64().unwrap()).abs()<1e-7);
    let scaled_candidate=common::read_json(&scaled_out.join("recipe.json"));
    let end=scaled_candidate["motion"]["clips"]["act"]["rootMotion"].as_array().unwrap().last().unwrap();
    assert!((end[3].as_f64().unwrap()-0.2).abs()<0.005,"scale-invariant path {end}");
}

#[test]
fn impossible_partial_observation_keeps_hinge_limit_and_names_ambiguity() {
    let r=rig();let mut o=observations(&r);
    o["rotations"]=json!(["a"]);o["rootTranslation"]=json!(false);
    o["landmarks"]=json!({"a":{"bone":"a_tip"}});
    o["samples"]=json!([{"time":0.0,"points":{"a":null}},{"time":0.4,"points":{"a":{"position":[3.,3.,3.]}}},{"time":1.2,"points":{}}]);
    let (v,out)=invoke(&r,&o,"landmark-fit-impossible").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert!(v["summary"]["afterRmsM"].as_f64().unwrap()>1.);
    assert_eq!(v["solves"][0]["rankEstimate"],0);
    let limits=&v["selectedLimitCheck"];
    assert_eq!(limits["withinTolerance"],true);
    assert_eq!(limits["constrainedCheckedCount"],1);
    assert_eq!(limits["unconstrainedRotationCount"],0);
    let row=&limits["byBone"][0];
    assert_eq!(row["limit"],"hinge");
    assert_eq!(row["constraintChecked"],true);
    let bounds:V3=serde_json::from_value(json!([row["restRelativeRangeDegrees"][0],row["restRelativeRangeDegrees"][1],row["referenceDegrees"]])).unwrap();
    assert!(len(sub(bounds,[-35.,35.,0.]))<1e-8);
    assert!(row["offDegrees"].as_f64().unwrap()<=0.05);
    assert_eq!(common::read_json(&out.join("recipe.json"))["skeleton"],r["skeleton"]);
    assert!(v["observations"][0]["landmarks"][0]["observed"]==false);
}

#[test]
fn selected_limit_check_distinguishes_free_and_resolved_swing_without_new_gate() {
    let mut r=rig();
    let o=observations(&r);
    let mut free=o.clone();
    free["rotations"]=json!(["chest"]);
    free["rootTranslation"]=json!(false);
    let (v,_)=invoke(&r,&free,"landmark-fit-free-unverified").unwrap();
    let limits=&v["selectedLimitCheck"];
    assert_eq!(v["candidateWritten"],true);
    assert_eq!(v["rigEvaluation"],"assembled");
    assert!(limits["withinTolerance"].is_null() && limits["worstDegrees"].is_null());
    assert_eq!(limits["constrainedCheckedCount"],0);
    assert_eq!(limits["unconstrainedRotations"],json!(["chest"]));
    assert_eq!(limits["byBone"][0]["constraintChecked"],false);
    assert!(limits["byBone"][0]["offDegrees"].is_null());
    // A genuine resolved swing advertises its numerical bounds; the
    // generated candidate is still checked under the same existing rule.
    r["skeleton"]["joints"][0]["constraint"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":80,"twist":[-90,90]});
    free["rotations"]=json!(["a"]);
    free["landmarks"]=json!({"a":{"bone":"a_tip"}});
    free["samples"]=json!([{"time":0.0,"points":{"a":o["samples"][0]["points"]["a"]}}]);
    let (v,_)=invoke(&r,&free,"landmark-fit-swing-resolved").unwrap();
    let limits=&v["selectedLimitCheck"];
    assert_eq!(v["candidateWritten"],true);
    assert_eq!(limits["withinTolerance"],true);
    assert_eq!(limits["constrainedCheckedCount"],1);
    assert_eq!(limits["unconstrainedRotationCount"],0);
    let row=&limits["byBone"][0];
    assert_eq!(row["limit"],"swing");
    assert_eq!(row["source"],"constraint");
    assert_eq!(row["constraintChecked"],true);
    assert!((row["coneDegrees"].as_f64().unwrap()-80.).abs()<1e-8);
    assert_eq!(row["twistRangeDegrees"],json!([-90.,90.]));
    assert!(row["axisRestWorld"].is_array());
}

#[test]
fn refuses_unsupported_intent_and_units_without_candidate() {
    let r=rig();let o=observations(&r);
    for (tag, mut r, mut o) in [("ground",r.clone(),o.clone()),("units",r.clone(),o.clone()),("interval",r.clone(),o.clone()),("copy",r.clone(),o.clone()),("fixed",r.clone(),o.clone())] {
        match tag {
            "ground"=>r["motion"]["clips"]["act"]["ground"]=json!(true),
            "units"=>o["units"]=json!("pixels"),
            "interval"=>o["interval"]=json!([0.1,1.2]),
            "copy"=>r["motion"]["clips"]["other"]=json!({"copy":"act"}),
            _=>{r["skeleton"]["joints"][0]["constraint"]=json!({"type":"fixed"});}
        }
        let e=invoke(&r,&o,&format!("landmark-fit-reject-{tag}")).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        match tag {
            "ground"=>{assert_eq!((d.code,d.path.as_str()),("fit.directClip","/motion/clips/act"));assert_eq!(d.received.as_ref().unwrap()["ground"],true);assert_eq!(d.allowed["properties"]["ground"]["const"],false);},
            "units"=>{assert_eq!((d.code,d.path.as_str()),("fit.imageCameras","/cameras"));assert!(d.received.is_none());},
            "interval"=>{assert_eq!((d.code,d.path.as_str()),("fit.interval","/interval"));assert_eq!(d.received,Some(json!([0.1,1.2])));assert_eq!(d.allowed["const"],json!([0.0,1.2]));},
            "copy"=>{assert_eq!((d.code,d.path.as_str()),("fit.copiedClip","/motion/clips/other/copy"));assert_eq!(d.received,Some(json!("act")));},
            "fixed"=>{assert_eq!((d.code,d.path.as_str()),("fit.fixedRotation","/rotations"));assert_eq!(d.received,Some(json!("a")));},
            _=>unreachable!(),
        }
    }
}

#[test]
fn blend_source_cannot_be_fitted_independently() {
    let mut r=rig();let o=observations(&r);
    r["motion"]["clips"]["graded"]=json!({"blend":["act","other"],"weight":0.5});
    let e=invoke(&r,&o,"landmark-fit-blend-source").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.blendedClip","/motion/clips/graded/blend"));assert_eq!(d.received,Some(json!(["act","other"])));
}

#[test]
fn ambiguous_point_reports_rank_without_inventing_hidden_pose() {
    let r=rig();let mut o=observations(&r);
    let point=o["samples"][2]["points"]["a"].clone();
    o["rotations"]=json!(["chest","a"]);
    o["landmarks"]=json!({"a":{"bone":"a_tip"}});
    o["samples"]=json!([{"time":0.55,"points":{"a":point}}]);
    let (v,_)=invoke(&r,&o,"landmark-fit-ambiguous").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    let solved=&v["solves"][1];
    assert_eq!(solved["underconstrained"],true,"{solved}");
    assert!(solved["rankEstimate"].as_u64().unwrap()<solved["selectedDofs"].as_u64().unwrap(),"{solved}");
    assert!(v["summary"]["afterRmsM"].as_f64().unwrap()<0.002,"{}",v["summary"]);
}

#[test]
fn one_sided_hinges_keep_half_turns_at_either_signed_limit() {
    for sign in [1.,-1.] {
        let mut r=rig();
        let (min,max)=if sign>0. {(0.,180.)} else {(-180.,0.)};
        r["skeleton"]["joints"][0]["constraint"]=json!({"type":"hinge","axis":[0,0,1],"min":min,"max":max});
        r["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,sign*180.],[0.6,0,0,sign*165.],[1.2,0,0,sign*180.]],"interpolation":"continuous"});
        let mut target=r.clone();
        target["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,sign*180.],[1.2,0,0,sign*180.]],"interpolation":"continuous"});
        let b=gb_tools::build_asset(&Recipe::from_value(target).unwrap(),&gb_tools::BuildOptions{
            texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
        }).unwrap();
        assert_eq!(b.report["validation"]["errors"],0);
        let glb=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
        let points:Vec<_>=[0.,0.6,1.2].into_iter().map(|t|{
            let j=glb.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="a_tip").unwrap();
            json!({"time":t,"points":{"tip":{"position":sub(j.position,[0.,floor,0.])}}})
        }).collect();
        let observation=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],
            "rotations":["a"],"landmarks":{"tip":{"bone":"a_tip"}},"samples":points});
        let (v,out)=invoke(&r,&observation,&format!("landmark-half-turn-{sign}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["selectedLimitCheck"]["withinTolerance"],true);
        // Prior is already the correct half-turn at the ends. The middle
        // alone needs to fit the last 15 degrees toward that boundary.
        for index in [0,2] {
            let row=&v["observations"][index]["landmarks"][0];
            assert!(row["beforeResidualM"].as_f64().unwrap()<1e-5,"{row}");
            assert!(row["afterResidualM"].as_f64().unwrap()<1e-5,"{row}");
        }
        assert!(v["summary"]["afterMaxM"].as_f64().unwrap()<0.002,"{}",v["summary"]);
        let candidate=common::read_json(&out.join("recipe.json"));
        let b=gb_tools::build_asset(&Recipe::from_value(candidate).unwrap(),&gb_tools::BuildOptions{
            texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
        }).unwrap();
        assert_eq!(b.report["validation"]["errors"],0);
        let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        for t in [0.,0.6,1.2] {
            let point=|f:&gb_render::scene::GlbAsset|f.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="a_tip").unwrap().position;
            assert!(len(sub(point(&actual),point(&glb)))<0.002,"sign {sign} time {t}");
        }
    }
}

fn built(r: &Value) -> gb_tools::BuildResult {
    gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(),&gb_tools::BuildOptions{
        texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
    }).unwrap()
}
fn angle_basis(a: [V3;3], b: [V3;3]) -> f64 {
    ((a.iter().zip(b).map(|(a,b)|dot(*a,b)).sum::<f64>()-1.)*0.5).clamp(-1.,1.).acos().to_degrees()
}

/// Joint centers almost along one line barely observe twist. Seeded
/// independent measurement noise must not buy a violent axial spin just
/// to lower point RMS. Read the actual known and fitted GLB rotations.
#[test]
fn noisy_nearly_straight_chain_preserves_rotation_quality() {
    let mut r=rig();
    r["skeleton"]["joints"][0]["constraint"]=common::free();
    r["skeleton"]["joints"][1]["at"]=json!([0.27,0.,0.]);
    r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id":"a_end","parent":"a_tip","at":[0.22,0.004,0.]}));
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0.,0.,0.],[0.6,0.,10.,-20.],[1.2,0.,-8.,4.]],"interpolation":"continuous"});
    let target=built(&known);
    let glb=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let marks=json!({"tip":{"bone":"a_tip"},"end":{"bone":"a_end"}});
    for (label,noise,pose,warm,limit,speed_limit) in [
        ("clean",0.,1e-4,1e-4,8.,150.),
        ("moderate",0.005,1e-4,1e-4,20.,300.),
        ("noisy-default",0.015,1e-4,1e-4,35.,500.),
        ("noisy",0.015,4e-4,1e-3,25.,400.),
    ] {
        let mut state=47u64;
        let samples:Vec<_>=(0..=12).map(|i|{
            let t=i as f64*0.1;
            let all=glb.joint_transforms(Some("act"),t).unwrap();
            let mut points=serde_json::Map::new();
            for (k,b) in [("tip","a_tip"),("end","a_end")] {
                let p=sub(all.iter().find(|j|j.name==b).unwrap().position,[0.,floor,0.]);
                let z=p.map(|x|{state=state.wrapping_mul(6364136223846793005).wrapping_add(1);x+noise*(2.*((state>>32) as f64/u32::MAX as f64)-1.)});
                points.insert(k.into(),json!({"position":z}));
            }
            json!({"time":t.min(1.2),"points":points})
        }).collect();
        let mut o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],"rotations":["a"],
            "landmarks":marks,"samples":samples});
        if label=="noisy" {o["poseWeight"]=json!(pose);o["warmWeight"]=json!(warm);}
        let (v,dir)=invoke(&r,&o,&format!("landmark-noise-{label}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["regularization"]["poseWeight"],json!(pose));
        assert_eq!(v["regularization"]["warmWeight"],json!(warm));
        let candidate=common::read_json(&dir.join("recipe.json"));
        let c=built(&candidate);
        assert_eq!(c.report["validation"]["errors"],0);
        let actual=gb_render::scene::GlbAsset::load(&c.glb).unwrap();
        let at=|g:&gb_render::scene::GlbAsset,t|g.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="a").unwrap().basis;
        let mut worst=0f64;let mut speeds=[0f64;2];let mut previous=None;
        for i in 0..=144 {
            let t=i as f64/120.;
            let a=at(&glb,t);let b=at(&actual,t);
            worst=worst.max(angle_basis(a,b));
            if let Some((p,q))=previous {
                speeds[0]=speeds[0].max(angle_basis(p,a)*120.);
                speeds[1]=speeds[1].max(angle_basis(q,b)*120.);
            }
            previous=Some((a,b));
        }
        println!("noise {label}: rms {:?}, worst angle {worst:.2}°, peak known/fitted {:.1}/{:.1}°/s",v["summary"]["afterRmsM"],speeds[0],speeds[1]);
        assert!(worst<limit && speeds[1]<speed_limit,"{label} worst {worst}°, speeds {speeds:?}");
        assert!(v["summary"]["afterRmsM"].as_f64().unwrap()<0.002+noise*2.,"{}",v["summary"]);
        let advised=v["angularMotionAdvisory"]["byBone"].as_array().unwrap().iter().find(|b|b["bone"]=="a").unwrap()["afterPeakDegPerSec"].as_f64().unwrap();
        assert!((advised-speeds[1]).abs()<1.0,"advisory {advised} vs sampled GLB {}",speeds[1]);
        std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
        std::fs::write(dir.join("candidate.glb"),&c.glb).unwrap();
    }
}

#[test]
fn unrequested_tail_dynamics_are_off_but_active_one_shot_dynamics_are_named() {
    let mut r=rig();
    r["limbs"]=json!([{"uid":"tail","generator":"chain","role":"tail","mirror":false,
        "mount":{"bind":["r0","r1",0.05],"theta":90},
        "segments":[[0.0,0.0,-0.15],[0.0,0.0,-0.15],[0.0,0.0,-0.15]],"radii":[0.05,0.05,0.04,0.03],
        // The authored 30° root turn plus the tail solver's explicit 10°
        // deviation cap; only the actual simulated links have a range.
        "articulation":{"first":common::swing([0.,0.,-1.],[0.,1.,0.],42.,[-15.,15.]),
            "joints":[common::swing([0.,0.,-1.],[0.,1.,0.],12.,[-12.,12.]),
                      common::swing([0.,0.,-1.],[0.,1.,0.],12.,[-12.,12.])]}}]);
    r["motion"]["clips"]["act"]["tracks"]["bone:tail_0.rotation"]=json!([[0,0,0,0],[0.6,0,30,0],[1.2,0,0,0]]);
    let mut disabled=r.clone();disabled["limbs"][0]["dynamics"]=json!(false);
    // Same actual one-shot local channels and geometry with an ordinary
    // implicit tail and with dynamics explicitly disabled.
    let plain=built(&r);let off=built(&disabled);
    assert_eq!(plain.report["validation"]["errors"],0);
    let anim=|bytes:&[u8]|{
        let g=gb_gltf::Glb::parse(bytes).unwrap();
        let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="act").unwrap();
        a["samplers"].as_array().unwrap().iter().map(|s|(
            g.read(s["input"].as_u64().unwrap() as usize).unwrap(),
            g.read(s["output"].as_u64().unwrap() as usize).unwrap()
        )).collect::<Vec<_>>()
    };
    assert_eq!(anim(&plain.glb),anim(&off.glb));
    let o=observations(&r);
    let (report,dir)=invoke(&r,&o,"landmark-inactive-tail").unwrap();
    assert_eq!(report["candidateWritten"],true,"{report}");
    assert_eq!(common::read_json(&dir.join("recipe.json"))["limbs"],common::read_json(&dir.parent().unwrap().join("r.json"))["limbs"]);
    let mut on=r.clone();
    on["limbs"][0]["dynamics"]=json!({"freq":2.5,"damping":0.3});
    let e=invoke(&on,&o,"landmark-active-tail").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.activeDynamics","/motion/clips/act"));
    assert_eq!(d.received.as_ref().unwrap()["periodic"],false);
    assert!(d.received.as_ref().unwrap()["chains"].as_array().unwrap().contains(&json!("tail")));
    assert_eq!(d.allowed["chains"]["maxItems"],0);
    // Explicitly requested dynamics actually run in a direct-rest one-shot.
    let active=built(&on);
    assert!(active.report["clips"][0]["secondary"].as_array().is_some_and(|a|!a.is_empty()),"{}",active.report["clips"][0]);
    assert_ne!(anim(&active.glb),anim(&plain.glb));
    std::fs::write(dir.join("default.glb"),&plain.glb).unwrap();
    std::fs::write(dir.join("disabled.glb"),&off.glb).unwrap();
    std::fs::write(dir.join("active.glb"),&active.glb).unwrap();
}

/// A branch disappears while another remains visible. Missing positions
/// are not measurements of the authored rest pose.
#[test]
fn interior_occlusion_bridges_observed_keys_per_branch() {
    let r=rig();
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,0],[0.4,0,0,-32],[0.8,0,0,-32],[1.2,0,0,0]],"interpolation":"continuous"});
    known["motion"]["clips"]["act"]["tracks"]["bone:b.rotation"]=json!({"keys":[[0,0,0,0],[0.6,18,0,0],[1.2,0,0,0]],"interpolation":"continuous"});
    let target=built(&known);
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let times=[0.,0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9,1.,1.1,1.2];
    let samples:Vec<_>=times.into_iter().map(|t|{
        let joints=g.joint_transforms(Some("act"),t).unwrap();
        let points=["a_tip","b_tip"].into_iter().map(|n|(n.to_owned(),json!({"position":sub(joints.iter().find(|j|j.name==n).unwrap().position,[0.,floor,0.])}))).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"points":points})
    }).collect();
    let clean=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],"rotations":["a","b","tag"],
        "landmarks":{"a_tip":{"bone":"a_tip"},"b_tip":{"bone":"b_tip"}},"samples":samples});
    let mut equivalent=None;
    for (label,missing,zero) in [("clean",vec![],false),("one",vec![6],false),("two",vec![6,7],false),("two-zero",vec![6,7],true),("boundary",vec![0,12],false)] {
        let mut o=clean.clone();
        for &i in &missing {o["samples"][i]["points"]["a_tip"]=if zero {json!({"position":[9.,9.,9.],"confidence":0.})}else{Value::Null};}
        let (report,dir)=invoke(&r,&o,&format!("landmark-gap-{label}")).unwrap();
        assert_eq!(report["candidateWritten"],true,"{report:#}");
        assert_eq!(report["summary"]["observations"],26-missing.len());
        let c=common::read_json(&dir.join("recipe.json"));
        let keys=&c["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]["keys"];
        let gap_times:Vec<_>=missing.iter().map(|&i|times[i]).collect();
        let advisory=report["unobservedControlAdvisory"]["byControl"].as_array().unwrap();
        assert_eq!(advisory.iter().find(|a|a["control"]=="a").unwrap()["unobservedTimes"],json!(gap_times));
        assert_eq!(advisory.iter().find(|a|a["control"]=="b").unwrap()["unobservedTimes"],json!([]));
        assert_eq!(keys.as_array().unwrap().len(),13-missing.iter().filter(|&&i|i!=0&&i!=12).count());
        for &i in &missing {
            let key=keys.as_array().unwrap().iter().find(|k|k[0]==times[i]);
            if i==0||i==12 {assert_eq!(key.unwrap(),&json!([times[i],0.,0.,0.]));}
            else {assert!(key.is_none());}
            let row=report["observations"][i]["landmarks"].as_array().unwrap().iter().find(|l|l["landmark"]=="a_tip").unwrap();
            assert_eq!(row["observed"],false);
            assert!(row.get("afterResidualM").is_none());
        }
        assert_eq!(c["motion"]["clips"]["other"],r["motion"]["clips"]["other"]);
        assert_eq!(c["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],r["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
        if label=="two" {equivalent=Some(c.clone());}
        if label=="two-zero" {assert_eq!(Some(&c),equivalent.as_ref());}
        let b=built(&c);
        assert_eq!(b.report["validation"]["errors"],0);
        let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        let at=|gl:&gb_render::scene::GlbAsset,t|{let joints=gl.joint_transforms(Some("act"),t).unwrap();(joints.iter().find(|j|j.name=="a").unwrap().basis,joints.iter().find(|j|j.name=="a_tip").unwrap().position)};
        let mut worst_angle=0f64;let mut worst_tip=0f64;let mut peak=[0f64;2];let mut previous=None;
        for i in 0..=144 {
            let t=i as f64/120.;
            let (q,p)=at(&g,t);let (v,w)=at(&a,t);
            worst_angle=worst_angle.max(angle_basis(q,v));worst_tip=worst_tip.max(len(sub(p,w)));
            if let Some((x,y))=previous {peak[0]=peak[0].max(angle_basis(x,q)*120.);peak[1]=peak[1].max(angle_basis(y,v)*120.);}
            previous=Some((q,v));
        }
        println!("gap {label}: actual known angle error {worst_angle:.3}°, tip {worst_tip:.6}m, peak known/fitted {peak:?}");
        assert!(worst_angle<3. && worst_tip<0.01 && peak[1]<peak[0]*1.4,"{label}: {worst_angle}°, {worst_tip}m, {peak:?}");
        std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
        std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
    }
}

// Independent test calibration/projection of the actual GLB observations,
// not the fitter's camera or draft FK implementation.
fn image_cameras() -> Value {
    let camera=|origin:V3,ortho:bool|{
        let unit=|v:V3|scale(v,1./len(v));
        let f=unit(sub([0.,0.3,0.05],origin));
        let r=unit(cross(f,[0.,1.,0.]));
        let d=cross(f,r);
        let mut c=json!({"projection":if ortho {"orthographic"}else{"perspective"},
            "imageSize":if ortho {[1000,600]}else{[1040,620]},
            "originM":origin,"right":r,"down":d,"forward":f,
            "cx":if ortho {470.}else{520.},"cy":if ortho {280.}else{310.}});
        if ortho {c["pxPerM"]=json!([430.,370.]);}else{c["fx"]=json!(900.);c["fy"]=json!(780.);}
        c
    };
    json!({"ortho":camera([1.7,1.3,2.2],true),"perspective":camera([-1.1,0.7,1.8],false)})
}
fn camera_pixels(c:&Value,p:V3)->[f64;2] {
    let vector=|key:&str|serde_json::from_value::<V3>(c[key].clone()).unwrap();
    let v=sub(p,vector("originM"));
    let x=dot(v,vector("right"));let y=dot(v,vector("down"));let z=dot(v,vector("forward"));
    assert!(z>0.0001);
    let n=|key:&str|c[key].as_f64().unwrap();
    let gain=if c["projection"]=="perspective" {[n("fx")/z,n("fy")/z]}
        else {serde_json::from_value::<[f64;2]>(c["pxPerM"].clone()).unwrap()};
    [n("cx")+gain[0]*x,n("cy")+gain[1]*y]
}
fn image_observations(r:&Value)->Value {
    let mut o=observations(r);
    let cameras=image_cameras();
    o["units"]=json!("normalized");
    o["cameras"]=cameras.clone();
    for (i,row) in o["samples"].as_array_mut().unwrap().iter_mut().enumerate(){
        let points=row.as_object_mut().unwrap().shift_remove("points").unwrap();
        let views=cameras.as_object().unwrap().iter().map(|(view,c)|{
            let size:[f64;2]=serde_json::from_value(c["imageSize"].clone()).unwrap();
            let points=points.as_object().unwrap().iter().filter(|(k,_)| !(i==0&&view=="perspective"&&*k=="up")).map(|(k,v)|{
                let val=if v.is_null(){Value::Null}else if v["confidence"]==0.{
                    json!({"position":[3.,-2.],"sigmaPx":2.,"confidence":0.})
                }else{
                    let p:V3=serde_json::from_value(v["position"].clone()).unwrap();
                    let xy=camera_pixels(c,p);
                    json!({"position":[xy[0]/size[0],xy[1]/size[1]],"sigmaPx":2.})
                };
                (k.clone(),val)
            }).collect::<serde_json::Map<_,_>>();
            (view.clone(),json!(points))
        }).collect::<serde_json::Map<_,_>>();
        row["views"]=json!(views);
    }
    o
}

#[test]
fn calibrated_off_axis_views_fit_actual_motion_in_non_square_images() {
    let r=rig();
    let obs=image_observations(&r);
    let (v,out)=invoke(&r,&obs,"landmark-fit-calibrated").unwrap();
    println!("calibrated {}",v["summary"]);
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["inputUnits"],"normalized");
    assert_eq!(v["units"],"pixels");
    assert_eq!(v["robustHuberSigma"],3.);
    assert_eq!(v["cameras"]["ortho"]["nearM"],0.0001);
    assert_eq!(v["coverage"]["mappedViews"],2);
    assert_eq!(v["coverage"]["missing"],3);
    assert_eq!(v["coverage"]["zeroConfidence"],2);
    assert_eq!(v["summary"]["observations"],75);
    assert_eq!(v["summary"]["byView"]["ortho"]["observations"],38);
    assert_eq!(v["summary"]["byView"]["perspective"]["observations"],37);
    assert!(v["summary"]["beforeRmsPx"].as_f64().unwrap()>10.);
    assert!(v["summary"]["afterRmsPx"].as_f64().unwrap()<1.0,"{}",v["summary"]);
    assert_eq!(v["unobservedControlsKept"],json!(["tag"]));
    assert_eq!(v["selectedLimitCheck"]["withinTolerance"],true);
    let candidate=common::read_json(&out.join("recipe.json"));
    assert_eq!(candidate["skeleton"],r["skeleton"]);
    assert_eq!(candidate["motion"]["clips"]["other"],r["motion"]["clips"]["other"]);
    assert_eq!(candidate["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],r["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
    let built=gb_tools::build_asset(&Recipe::from_value(candidate).unwrap(),&gb_tools::BuildOptions{
        texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()
    }).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    assert_eq!(glb.glb.json["meshes"].as_array().unwrap().len(),3);
    let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let mut worst=0f64;
    let mut target_worst=0f64;
    for sample in v["observations"].as_array().unwrap().iter().chain(v["midpoints"].as_array().unwrap()){
        let frames=glb.joint_transforms(Some("act"),sample["time"].as_f64().unwrap()).unwrap();
        for l in sample["landmarks"].as_array().unwrap().iter().filter(|l|l["confidence"].is_number()){
            let m=&obs["landmarks"][l["landmark"].as_str().unwrap()];
            let camera=&obs["cameras"][l["view"].as_str().unwrap()];
            let j=frames.iter().find(|j|j.name==m["bone"].as_str().unwrap()).unwrap();
            let offset:V3=serde_json::from_value(m["offsetM"].clone()).unwrap();
            let p=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
            let actual=camera_pixels(camera,p);
            let error=|key:&str|{let q:[f64;2]=serde_json::from_value(l[key].clone()).unwrap();
                (actual[0]-q[0]).hypot(actual[1]-q[1])};
            worst=worst.max(error("afterPx"));
            if sample["kind"]=="observed"{target_worst=target_worst.max(error("targetPx"));}
        }
    }
    println!("actual GLB projection parity {worst}px; max observed target {target_worst}px");
    assert!(worst<1.0,"actual GLB differs from draft report by {worst}px");
    assert!(target_worst<2.0,"actual GLB differs from measured targets by {target_worst}px");
}

#[test]
fn calibrated_views_report_rank_and_leave_missing_views_unmeasured() {
    let r=rig();
    let mut o=image_observations(&r);
    o["units"]=json!("pixels");
    o["rotations"]=json!([]);
    o["landmarks"]=json!({"pelvis":o["landmarks"]["pelvis"]});
    let mut views=o["samples"][2]["views"].clone();
    for (name,row) in views.as_object_mut().unwrap(){
        let size:[f64;2]=serde_json::from_value(o["cameras"][name]["imageSize"].clone()).unwrap();
        let mut p=row["pelvis"].clone();
        let xy:[f64;2]=serde_json::from_value(p["position"].clone()).unwrap();
        p["position"]=json!([xy[0]*size[0],xy[1]*size[1]]);
        *row=json!({"pelvis":p});
    }
    o["samples"]=json!([{"time":0.,"views":{}},{"time":0.55,"views":views}]);
    let mut one=o.clone();
    one["cameras"].as_object_mut().unwrap().shift_remove("perspective");
    one["samples"][1]["views"].as_object_mut().unwrap().shift_remove("perspective");
    let (a,_)=invoke(&r,&one,"landmark-fit-one-view").unwrap();
    let (b,_)=invoke(&r,&o,"landmark-fit-two-views").unwrap();
    assert_eq!(a["solves"][1]["rankEstimate"],2,"{}",a["solves"]);
    assert_eq!(a["solves"][1]["selectedDofs"],3);
    assert_eq!(a["solves"][1]["underconstrained"],true);
    assert_eq!(b["solves"][1]["rankEstimate"],3,"{}",b["solves"]);
    assert_eq!(b["solves"][1]["underconstrained"],false);
    assert_eq!(a["coverage"]["missing"],1);
    assert_eq!(b["coverage"]["missing"],2);
    assert!(a["summary"]["afterRmsPx"].as_f64().unwrap()<0.01);
    assert!(b["summary"]["afterRmsPx"].as_f64().unwrap()<0.01);
    assert_eq!(b["midpointSummary"]["observations"],0);
    assert!(b["midpointSummary"]["byView"]["ortho"]["afterRmsPx"].is_null());
    // A second declared but fully occluded view is not counted as extra rank.
    let mut occluded=o.clone();
    occluded["samples"][1]["views"].as_object_mut().unwrap().shift_remove("perspective");
    let (c,_)=invoke(&r,&occluded,"landmark-fit-occluded-camera").unwrap();
    assert_eq!(c["solves"][1]["rankEstimate"],2);
    assert_eq!(c["summary"]["byView"]["perspective"]["observations"],0);
    assert!(c["summary"]["byView"]["perspective"]["afterMaxPx"].is_null());
}

#[test]
fn calibrated_infeasible_targets_keep_limits_and_bad_calibration_is_refused() {
    let r=rig();
    let mut o=image_observations(&r);
    o["units"]=json!("pixels");
    o["rotations"]=json!(["a"]);
    o["rootTranslation"]=json!(false);
    o["landmarks"]=json!({"tip":{"bone":"a_tip"}});
    o["cameras"].as_object_mut().unwrap().shift_remove("perspective");
    o["samples"]=json!([{"time":0.55,"views":{"ortho":{"tip":{"position":[980.,40.],"sigmaPx":2.}}}}]);
    let (v,_)=invoke(&r,&o,"landmark-fit-image-infeasible").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert!(v["summary"]["afterRmsPx"].as_f64().unwrap()>100.);
    assert_eq!(v["selectedLimitCheck"]["withinTolerance"],true);
    for problem in ["handedness","nonorthogonal","intrinsics","near","behind","sigma","mixed","unknown","bounds","huber"] {
        let mut wrong=o.clone();
        match problem {
            "handedness"=>wrong["cameras"]["ortho"]["right"]=json!(scale(serde_json::from_value(wrong["cameras"]["ortho"]["right"].clone()).unwrap(),-1.)),
            "nonorthogonal"=>wrong["cameras"]["ortho"]["right"]=wrong["cameras"]["ortho"]["down"].clone(),
            "intrinsics"=>wrong["cameras"]["ortho"]["fx"]=json!(900.),
            "near"=>wrong["cameras"]["ortho"]["nearM"]=json!(100.),
            "behind"=>{let c=&mut wrong["cameras"]["ortho"];
                c["originM"]=json!([0.,0.,-3.]);c["right"]=json!([1.,0.,0.]);c["down"]=json!([0.,-1.,0.]);c["forward"]=json!([0.,0.,-1.]);},
            "sigma"=>wrong["samples"][0]["views"]["ortho"]["tip"]["sigmaPx"]=json!(0.),
            "mixed"=>wrong["samples"][0]["points"]=json!({}),
            "unknown"=>wrong["samples"][0]["views"]["unknown"]=json!({}),
            "bounds"=>wrong["samples"][0]["views"]["ortho"]["tip"]["position"]=json!([1001.,20.]),
            "huber"=>wrong["huberM"]=json!(0.04),
            _=>unreachable!(),
        }
        let e=invoke(&r,&wrong,&format!("landmark-fit-image-invalid-{problem}")).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{problem}: {e:#}"));
        let (code,path)=match problem {
            "handedness"|"nonorthogonal"=>("fit.cameraBasis","/cameras/ortho"),
            "intrinsics"=>("fit.orthographicIntrinsics","/cameras/ortho"),
            "near"|"behind"=>("fit.nearPlane","/cameras/ortho/nearM"),
            "sigma"=>("fit.imageObservation","/samples/0/views/ortho/tip"),
            "mixed"=>("fit.mixedObservation","/samples/0/points"),
            "unknown"=>("fit.unknownCamera","/samples/0/views/unknown"),
            "bounds"=>("fit.imageBounds","/cameras/ortho/imageSize"),
            "huber"=>("fit.imageHuberM","/huberM"),
            _=>unreachable!(),
        };
        assert_eq!((d.code,d.path.as_str()),(code,path),"{problem}: {d:?}");
        assert!(d.received.is_some());
        if problem=="sigma"{assert_eq!(d.received.as_ref().unwrap()["sigmaPx"],0.0);}
        if problem=="bounds"{assert_eq!(d.received,Some(json!([1001.0,20.0])));}
        if problem=="unknown"{assert_eq!(d.received,Some(json!("unknown")));}
    }
    // A bad projection in one positive-confidence view is an error even
    // with a separate valid view. It cannot vanish from the objective.
    let mut two=o.clone();
    two["cameras"]["perspective"]=image_cameras()["perspective"].clone();
    two["cameras"]["perspective"]["nearM"]=json!(100.);
    two["samples"][0]["views"]["perspective"]=json!({"tip":{"position":[520.,310.],"sigmaPx":2.}});
    let e=invoke(&r,&two,"landmark-fit-image-invalid-second-view").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.nearPlane","/cameras/perspective/nearM"));
    assert_eq!(d.allowed["exclusiveMinimum"],100.0);
    assert!(d.received.as_ref().unwrap().as_f64().unwrap()<=100.0);
}

#[test]
fn image_sigma_and_confidence_weight_the_same_pixel_residual() {
    let r=rig();
    let o=observations(&r);
    let p:V3=serde_json::from_value(o["samples"][2]["points"]["pelvis"]["position"].clone()).unwrap();
    let cameras=image_cameras();
    let c=&cameras["ortho"];
    let [u,v]=camera_pixels(c,p);
    // Identical fixed views intentionally disagree. In the quadratic loss
    // range the pixel-space optimum uses confidence/sigmaPx² weights.
    let obs=json!({"units":"pixels","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":[],"rootTranslation":true,"huberSigma":100.,"poseWeight":0.,"warmWeight":0.,
        "landmarks":{"pelvis":{"bone":"pelvis"}},"cameras":{"a":c,"b":c},
        "samples":[{"time":0.55,"views":{
            "a":{"pelvis":{"position":[u+10.,v],"sigmaPx":1.}},
            "b":{"pelvis":{"position":[u-10.,v],"sigmaPx":2.,"confidence":0.5}}
        }}]});
    let (fit,_)=invoke(&r,&obs,"landmark-fit-image-weights").unwrap();
    let rows=fit["observations"][0]["landmarks"].as_array().unwrap();
    let want=u+(10.-10.*0.125)/(1.+0.125);
    for row in rows {
        let actual=row["afterPx"][0].as_f64().unwrap();
        assert!((actual-want).abs()<0.01,"weighted optimum {want}, got {actual}");
    }
    assert_eq!(fit["summary"]["weight"],1.5);
    assert_eq!(fit["solves"][1]["rankEstimate"],2);
}

#[test]
fn unavailable_image_midpoints_are_advisory_but_observed_depth_is_strict() {
    let mut source=rig();
    // Both observed end poses are in front of the camera; the unmeasured
    // authored journey crosses behind it at .6s.
    source["motion"]["clips"]["act"]["rootMotion"]=json!([[0,0,0,0,0],[0.6,0,0,-4,0],[1.2,0,0,0,0]]);
    let world=observations(&rig());
    let camera=json!({"projection":"perspective","imageSize":[1000,800],"originM":[0,0,-1.5],
        "right":[-1,0,0],"down":[0,-1,0],"forward":[0,0,1],"fx":500,"fy":500,"cx":500,"cy":400});
    let samples:Vec<_>=[0usize,4].into_iter().map(|i|{
        let row=&world["samples"][i];
        let p:V3=serde_json::from_value(row["points"]["pelvis"]["position"].clone()).unwrap();
        json!({"time":row["time"],"views":{"front":{"pelvis":{"position":camera_pixels(&camera,p),"sigmaPx":2.}}}})
    }).collect();
    let spec=json!({"units":"pixels","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":[],"rootTranslation":true,"landmarks":{"pelvis":{"bone":"pelvis"}},
        "cameras":{"front":camera},"samples":samples});
    let (v,out)=invoke(&source,&spec,"landmark-fit-invalid-advisory-midpoint").unwrap();
    assert_eq!(v["candidateWritten"],true);
    assert_eq!(v["summary"]["observations"],2);
    let m=&v["midpoints"][0]["landmarks"][0];
    assert_eq!(v["midpoints"][0]["time"],0.6);
    assert_eq!(m["view"],"front");
    assert_eq!(m["landmark"],"pelvis");
    assert!(m["beforeProjectionUnavailable"].as_str().unwrap().contains("near plane"),"{m}");
    assert!(m["beforePx"].is_null() && m["beforeResidualPx"].is_null() && m["beforeResidualSigma"].is_null());
    assert!(m["afterResidualPx"].is_number() && m["afterProjectionUnavailable"].is_null(),"{m}");
    let mid=&v["midpointSummary"];
    assert_eq!(mid["beforeUnavailable"],1);
    assert_eq!(mid["afterUnavailable"],0);
    assert_eq!(mid["beforeMeasured"],0);
    assert_eq!(mid["afterMeasured"],1);
    assert_eq!(mid["beforeMeasuredWeight"],0.);
    assert_eq!(mid["afterMeasuredWeight"],1.);
    assert!(mid["beforeRmsPx"].is_null() && mid["beforeMaxPx"].is_null());
    assert!(mid["afterRmsPx"].is_number());
    assert_eq!(mid["byView"]["front"]["beforeUnavailable"],1);
    assert_eq!(mid["byLandmark"]["pelvis"]["afterMeasured"],1);
    assert!(v["selectedLimitCheck"]["withinTolerance"].is_null());
    assert_eq!(v["selectedLimitCheck"]["constrainedCheckedCount"],0);
    assert!(v["selectedLimitCheck"]["sampleCount"].as_u64().unwrap()>2);
    assert!(out.join("recipe.json").exists());

    // A deliberately unselected root journey is retained, so both midpoint
    // projections are now unavailable. Still no new global projection gate.
    let mut unchanged=spec.clone();
    unchanged["rootTranslation"]=json!(false);
    unchanged["rotations"]=json!(["tag"]);
    let (v,out)=invoke(&source,&unchanged,"landmark-fit-retained-invalid-midpoint").unwrap();
    assert_eq!(v["candidateWritten"],true);
    assert_eq!(v["rootMotionRetained"],true);
    let m=&v["midpoints"][0]["landmarks"][0];
    assert!(m["beforeProjectionUnavailable"].is_string()&&m["afterProjectionUnavailable"].is_string());
    assert!(m["beforeResidualPx"].is_null()&&m["afterResidualPx"].is_null());
    assert_eq!(v["midpointSummary"]["beforeUnavailable"],1);
    assert_eq!(v["midpointSummary"]["afterUnavailable"],1);
    assert!(v["midpointSummary"]["beforeRmsPx"].is_null()&&v["midpointSummary"]["afterRmsPx"].is_null());
    assert_eq!(common::read_json(&out.join("recipe.json"))["motion"]["clips"]["act"]["rootMotion"],
        source["motion"]["clips"]["act"]["rootMotion"]);

    // Same authored depth, but actually observed this time: fail closed.
    let mut observed=spec;
    let middle=json!({"time":0.6,"views":observed["samples"][0]["views"]});
    observed["samples"].as_array_mut().unwrap().insert(1,middle);
    let e=invoke(&source,&observed,"landmark-fit-observed-invalid-midpoint").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.nearPlane","/cameras/front/nearM"));
    assert!(d.received.as_ref().unwrap().as_f64().unwrap()<=d.allowed["exclusiveMinimum"].as_f64().unwrap());
}

#[test]
fn candidate_only_unavailable_midpoint_is_also_advisory() {
    let source=rig();
    let world=observations(&source);
    let p:V3=serde_json::from_value(world["samples"][0]["points"]["pelvis"]["position"].clone()).unwrap();
    let f=std::f64::consts::FRAC_1_SQRT_2;
    let oblique=json!({"projection":"orthographic","imageSize":[1000,800],
        "originM":sub(p,scale([f,0.,f],0.05)),"right":[-f,0.,f],"down":[0,-1,0],"forward":[f,0.,f],
        "pxPerM":[100.,100.],"cx":500,"cy":400});
    let side=json!({"projection":"orthographic","imageSize":[1000,800],
        "originM":add(p,[0.,0.,3.]),"right":[1,0,0],"down":[0,-1,0],"forward":[0,0,-1],
        "pxPerM":[100.,100.],"cx":500,"cy":400});
    // Two off-axis views constrain the three translations. All sampled
    // targets have positive depth, but the continuous component-wise root
    // curve can cross the oblique plane between the first two points.
    let samples:Vec<_>=[(0.,[0.,0.,0.]),(0.6,[0.8,0.,-0.8]),(1.2,[1.6,0.,-0.8])].into_iter().map(|(t,s)|{
        json!({"time":t,"views":{
            "oblique":{"pelvis":{"position":camera_pixels(&oblique,add(p,s)),"sigmaPx":1.}},
            "side":{"pelvis":{"position":camera_pixels(&side,add(p,s)),"sigmaPx":1.}}
        }})
    }).collect();
    let spec=json!({"units":"pixels","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":[],"rootTranslation":true,"landmarks":{"pelvis":{"bone":"pelvis"}},
        "cameras":{"oblique":oblique,"side":side},"samples":samples});
    let (v,_)=invoke(&source,&spec,"landmark-fit-candidate-invalid-midpoint").unwrap();
    assert_eq!(v["candidateWritten"],true);
    assert!(v["selectedLimitCheck"]["withinTolerance"].is_null());
    assert_eq!(v["selectedLimitCheck"]["constrainedCheckedCount"],0);
    let row=v["midpoints"][0]["landmarks"].as_array().unwrap().iter().find(|r|r["view"]=="oblique").unwrap();
    assert_eq!(v["midpoints"][0]["time"],0.3);
    assert!(row["beforeResidualPx"].is_number()&&row["beforeProjectionUnavailable"].is_null());
    assert!(row["afterProjectionUnavailable"].as_str().unwrap().contains("near plane"),"{row}");
    assert!(row["afterResidualPx"].is_null()&&row["afterPx"].is_null());
    assert_eq!(v["midpointSummary"]["byView"]["oblique"]["beforeUnavailable"],0);
    assert_eq!(v["midpointSummary"]["byView"]["oblique"]["afterUnavailable"],1);
    assert_eq!(v["midpointSummary"]["byView"]["side"]["afterUnavailable"],0);
}

/// A weak twist cue is only a few pixels wide. Fit the same independently
/// exported swing through two supplied calibrated views, with and without
/// seeded image jitter; point residual alone must not hide a spinning joint.
#[test]
fn calibrated_noisy_nearly_straight_chain_preserves_rotation_quality() {
    let mut r=rig();
    r["skeleton"]["joints"][0]["constraint"]=common::free();
    r["skeleton"]["joints"][1]["at"]=json!([0.27,0.,0.]);
    r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id":"a_end","parent":"a_tip","at":[0.22,0.004,0.]}));
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0.,0.,0.],[0.6,0.,10.,-20.],[1.2,0.,-8.,4.]],"interpolation":"continuous"});
    let target=built(&known);
    assert_eq!(target.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let cameras=image_cameras();
    let map=[("tip","a_tip",[0.;3]),("end","a_end",[0.;3]),("outer","a_tip",[0.,0.005,0.])];
    let marks=map.iter().map(|(name,bone,offset)|(name.to_string(),json!({"bone":bone,"offsetM":offset}))).collect::<serde_json::Map<_,_>>();
    for (label,noise,sigma,limit,speed_limit) in [
        ("clean",0.,2.,10.,150.),
        ("moderate",2.,2.,25.,250.),
        ("noisy",5.,5.,35.,350.)
    ] {
        let mut state=47u64;
        let samples:Vec<_>=(0..=12).map(|i|{
            let t=(i as f64*0.1).min(1.2);
            let joints=glb.joint_transforms(Some("act"),t).unwrap();
            let views=cameras.as_object().unwrap().iter().map(|(name,c)|{
                let pixels=map.iter().map(|(mark,bone,offset)|{
                    let j=joints.iter().find(|j|j.name==*bone).unwrap();
                    let p=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
                    let xy=camera_pixels(c,p).map(|x|{state=state.wrapping_mul(6364136223846793005).wrapping_add(1);x+noise*(2.*((state>>32) as f64/u32::MAX as f64)-1.)});
                    (mark.to_string(),json!({"position":xy,"sigmaPx":sigma}))
                }).collect::<serde_json::Map<_,_>>();
                (name.clone(),json!(pixels))
            }).collect::<serde_json::Map<_,_>>();
            json!({"time":t,"views":views})
        }).collect();
        let obs=json!({"units":"pixels","frame":"recipeWorld","clip":"act","interval":[0,1.2],"rotations":["a"],
            "landmarks":marks,"cameras":cameras,"samples":samples,"iterations":32});
        let (v,dir)=invoke(&r,&obs,&format!("landmark-image-noise-{label}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["regularization"]["poseWeight"],4.);
        assert_eq!(v["regularization"]["warmWeight"],4.);
        assert_eq!(v["regularization"]["poseCoefficientSigma2"],4.);
        assert!(v["regularization"]["poseCoefficientM2"].is_null());
        let candidate=common::read_json(&dir.join("recipe.json"));
        let c=built(&candidate);
        assert_eq!(c.report["validation"]["errors"],0);
        let actual=gb_render::scene::GlbAsset::load(&c.glb).unwrap();
        let at=|g:&gb_render::scene::GlbAsset,t|g.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="a").unwrap().basis;
        let mut worst=0f64;
        let mut speeds=[0f64;2];let mut previous=None;
        for i in 0..=144 {
            let t=i as f64/120.;
            let a=at(&glb,t);let b=at(&actual,t);
            worst=worst.max(angle_basis(a,b));
            if let Some((p,q))=previous {
                speeds[0]=speeds[0].max(angle_basis(p,a)*120.);
                speeds[1]=speeds[1].max(angle_basis(q,b)*120.);
            }
            previous=Some((a,b));
        }
        println!("image noise {label}: rms {:?}, max angle {worst:.2}°, peak known/fitted {:.1}/{:.1}°/s",v["summary"]["afterRmsPx"],speeds[0],speeds[1]);
        assert!(worst<limit&&speeds[1]<speed_limit,"{label}: angle {worst}°, speeds {speeds:?}");
        assert!(v["summary"]["afterRmsPx"].as_f64().unwrap()<0.75+noise*1.5,"{}",&v["summary"]);
        let advised=v["angularMotionAdvisory"]["byBone"].as_array().unwrap().iter().find(|row|row["bone"]=="a").unwrap()["afterPeakDegPerSec"].as_f64().unwrap();
        assert!((advised-speeds[1]).abs()<1.,"advisory {advised} vs sampled GLB {}",speeds[1]);
        std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
        std::fs::write(dir.join("candidate.glb"),&c.glb).unwrap();
    }
}

/// One view missing does not hide a joint that another view still observes.
/// Both views missing do not pin that branch back to the authored pose.
#[test]
fn calibrated_cross_view_occlusion_bridges_only_hidden_controls() {
    let mut r=rig();
    r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id":"chest_probe","parent":"chest","at":[0.,0.14,0.23]}));
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,0],[0.4,0,0,-32],[0.8,0,0,-32],[1.2,0,0,0]],"interpolation":"continuous"});
    known["motion"]["clips"]["act"]["tracks"]["bone:b.rotation"]=json!({"keys":[[0,0,0,0],[0.6,18,0,0],[1.2,0,0,0]],"interpolation":"continuous"});
    let target=built(&known);
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let cameras=image_cameras();
    let times=[0.,0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9,1.,1.1,1.2];
    let samples:Vec<_>=times.into_iter().map(|t|{
        let joints=g.joint_transforms(Some("act"),t).unwrap();
        let views=cameras.as_object().unwrap().iter().map(|(view,c)|{
            let points=["a_tip","b_tip","chest_probe"].into_iter().map(|n|{
                let p=sub(joints.iter().find(|j|j.name==n).unwrap().position,[0.,floor,0.]);
                (n.to_owned(),json!({"position":camera_pixels(c,p),"sigmaPx":1.}))
            }).collect::<serde_json::Map<_,_>>();
            (view.clone(),json!(points))
        }).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"views":views})
    }).collect();
    let mut obs=json!({"units":"pixels","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":["a","b","chest","tag"],"landmarks":{"a_tip":{"bone":"a_tip"},"b_tip":{"bone":"b_tip"},"chest_probe":{"bone":"chest_probe"}},
        "cameras":cameras,"samples":samples});
    obs["samples"][5]["views"]["ortho"]["a_tip"]=Value::Null;
    for i in [6,7] {
        obs["samples"][i]["views"]["ortho"]["a_tip"]=Value::Null;
        obs["samples"][i]["views"]["perspective"]["a_tip"]=json!({"position":[0.,0.],"sigmaPx":1.,"confidence":0.});
    }
    let (v,dir)=invoke(&r,&obs,"landmark-calibrated-gap").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["summary"]["observations"],73);
    assert_eq!(v["unobservedControlsKept"],json!(["tag"]));
    let advisory=v["unobservedControlAdvisory"]["byControl"].as_array().unwrap();
    assert_eq!(advisory.iter().find(|a|a["control"]=="a").unwrap()["unobservedTimes"],json!([0.6,0.7]));
    for n in ["b","chest"] {assert_eq!(advisory.iter().find(|a|a["control"]==n).unwrap()["unobservedTimes"],json!([]));}
    let fitted=common::read_json(&dir.join("recipe.json"));
    let tracks=&fitted["motion"]["clips"]["act"]["tracks"];
    for n in ["a","b","chest"] {
        let keys=tracks[format!("bone:{n}.rotation")]["keys"].as_array().unwrap();
        assert_eq!(keys.len(),if n=="a"{11}else{13});
        assert!(keys.iter().any(|k|k[0]==0.5));
        for t in [0.6,0.7] {assert_eq!(keys.iter().any(|k|k[0]==t),n!="a");}
    }
    for i in [5,6,7] {
        let rows=v["observations"][i]["landmarks"].as_array().unwrap();
        for view in ["ortho","perspective"] {
            let row=rows.iter().find(|r|r["view"]==view&&r["landmark"]=="a_tip").unwrap();
            let visible=i==5&&view=="perspective";
            assert_eq!(row["confidence"].is_number(),visible);
            if !visible {assert_eq!(row["observed"],false);}
            assert_eq!(row["afterResidualPx"].is_number(),visible);
        }
    }
    // Null, missing and zero-confidence view observations are equivalent.
    let mut nulls=obs.clone();
    nulls["samples"][5]["views"]["ortho"].as_object_mut().unwrap().shift_remove("a_tip");
    for i in [6,7] {nulls["samples"][i]["views"]["perspective"]["a_tip"]=Value::Null;}
    let (_,equivalent)=invoke(&r,&nulls,"landmark-calibrated-gap-equivalent").unwrap();
    assert_eq!(common::read_json(&equivalent.join("recipe.json")),fitted);
    let b=built(&fitted);
    assert_eq!(b.report["validation"]["errors"],0);
    assert_eq!(gb_render::scene::GlbAsset::load(&b.glb).unwrap().glb.json["meshes"].as_array().unwrap().len(),3);
    let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    let at=|gl:&gb_render::scene::GlbAsset,t|{let joints=gl.joint_transforms(Some("act"),t).unwrap();(joints.iter().find(|j|j.name=="a").unwrap().basis,joints.iter().find(|j|j.name=="a_tip").unwrap().position)};
    let mut worst_angle=0f64;let mut worst_tip=0f64;let mut peak=[0f64;2];let mut previous=None;
    for i in 0..=144 {
        let (q,p)=at(&g,i as f64/120.);let (v,w)=at(&a,i as f64/120.);
        worst_angle=worst_angle.max(angle_basis(q,v));worst_tip=worst_tip.max(len(sub(p,w)));
        if let Some((x,y))=previous {peak[0]=peak[0].max(angle_basis(x,q)*120.);peak[1]=peak[1].max(angle_basis(y,v)*120.);}
        previous=Some((q,v));
    }
    println!("calibrated gap: actual known angle error {worst_angle:.3}°, tip {worst_tip:.6}m, peak known/fitted {peak:?}");
    assert!(worst_angle<5.&&worst_tip<0.02&&peak[1]<peak[0]*1.5,"{worst_angle}°, {worst_tip}m, {peak:?}");
    std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
    std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
}

/// Read the independent actual GLB's local channel values, not the fitted
/// recipe or solver's pose buffer.
fn local_channel(g:&gb_render::scene::GlbAsset,bone:&str,path:&str)->(Vec<f64>,Vec<f64>,usize) {
    let a=g.glb.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="act").unwrap();
    let node=g.glb.json["nodes"].as_array().unwrap().iter().position(|n|n["name"]==bone).unwrap();
    let ch=a["channels"].as_array().unwrap().iter().find(|c|c["target"]["node"]==node&&c["target"]["path"]==path).unwrap();
    let s=&a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
    let (t,_)=g.glb.read(s["input"].as_u64().unwrap() as usize).unwrap();
    let (values,n)=g.glb.read(s["output"].as_u64().unwrap() as usize).unwrap();
    (t,values,n)
}
fn actual_seam(g:&gb_render::scene::GlbAsset,bone:&str)->(f64,V3,V3) {
    let (t,v,n)=local_channel(g,bone,"rotation");
    assert_eq!(n,4);
    let q=|i:usize|quat_normalize(v[4*i..4*i+4].try_into().unwrap());
    let angle=|a:Quat,b:Quat|2.*a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>().abs().min(1.).acos().to_degrees();
    let velocity=|a:Quat,b:Quat,dt:f64|{
        let mut d=quat_normalize(quat_mul(b,quat_conj(a)));
        if d[3]<0. {d=d.map(|x|-x);}
        let xyz=[d[0],d[1],d[2]];let l=len(xyz);
        if l<1e-12 {[0.;3]}else{scale(xyz,2.*l.atan2(d[3]).to_degrees()/(l*dt))}
    };
    let end=t.len()-1;
    (angle(q(0),q(end)),velocity(q(end-1),q(end),t[end]-t[end-1]),velocity(q(0),q(1),t[1]-t[0]))
}
fn periodic_rig(travel:bool)->Value {
    let mut r=rig();
    r["motion"]["clips"]["act"]["loop"]=json!(true);
    if travel {r["motion"]["clips"]["act"]["rootMotion"]=json!([[0,0,0,0,0],[0.4,0.1,0.04,0.12,25],[0.8,0.2,-0.04,0.24,-12],[1.2,0.3,0,0.36,0]]);}
    r
}
fn periodic_samples(target:&gb_tools::BuildResult,marks:&Value,image:bool)->Value {
    let glb=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let cameras=image_cameras();
    let times=[0.,0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9,1.,1.1,1.2];
    let samples:Vec<_>=times.into_iter().map(|t|{
        let joints=glb.joint_transforms(Some("act"),t).unwrap();
        let points=marks.as_object().unwrap().iter().map(|(name,m)|{
            let j=joints.iter().find(|j|j.name==m["bone"].as_str().unwrap()).unwrap();
            let offset:V3=m.get("offsetM").map(|v|serde_json::from_value(v.clone()).unwrap()).unwrap_or([0.;3]);
            let p=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
            (name.clone(),p)
        }).collect::<Vec<_>>();
        if image {
            let views=cameras.as_object().unwrap().iter().map(|(name,c)|{
                let points=points.iter().map(|(mark,p)|(mark.clone(),json!({"position":camera_pixels(c,*p),"sigmaPx":1.}))).collect::<serde_json::Map<_,_>>();
                (name.clone(),json!(points))
            }).collect::<serde_json::Map<_,_>>();
            json!({"time":t,"views":views})
        } else {
            let points=points.into_iter().map(|(name,p)|(name,json!({"position":p}))).collect::<serde_json::Map<_,_>>();
            json!({"time":t,"points":points})
        }
    }).collect();
    let mut o=json!({"units":if image{"pixels"}else{"meters"},"frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":["a"],"landmarks":marks,"samples":samples});
    if image {o["cameras"]=cameras;}
    o
}

#[test]
fn periodic_free_rotation_fits_shared_boundary_in_actual_scene_and_images() {
    for (label,travel,image) in [("local",false,false),("travel",true,false),("calibrated",true,true)] {
        let mut r=periodic_rig(travel);
        r["skeleton"]["joints"][0]["constraint"]=common::free();
        let mut known=r.clone();
        // Noncommuting axes, unequal key spacing and nonzero boundary motion.
        known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,4,8,-12],[0.25,12,14,-25],[0.6,-12,6,14],[0.95,-7,1,8],[1.2,4,8,-12]],"interpolation":"continuous"});
        let target=built(&known);
        let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
        let marks=json!({"tip":{"bone":"a_tip"},"up":{"bone":"a_tip","offsetM":[0.,0.07,0.]},"side":{"bone":"a_tip","offsetM":[0.03,0.,0.065]}});
        let o=periodic_samples(&target,&marks,image);
        let (v,dir)=invoke(&r,&o,&format!("landmark-periodic-{label}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        let c=common::read_json(&dir.join("recipe.json"));
        assert_eq!(c["motion"]["clips"]["act"]["rootMotion"],r["motion"]["clips"]["act"]["rootMotion"]);
        assert_eq!(c["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],r["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
        assert_eq!(c["motion"]["clips"]["other"],r["motion"]["clips"]["other"]);
        let keys=c["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]["keys"].as_array().unwrap();
        assert_eq!(keys.first().unwrap().as_array().unwrap()[1..],keys.last().unwrap().as_array().unwrap()[1..]);
        assert_eq!(v["solves"][0]["sharedEndpointTime"],1.2);
        assert_eq!(v["solves"][12]["sharedSolveTime"],0.);
        assert_eq!(v["periodicBoundary"]["startVisible"],if image{6}else{3});
        assert_eq!(v["periodicBoundary"]["endVisible"],if image{6}else{3});
        assert_eq!(v["periodicBoundary"]["byControl"][0]["startObserved"],true);
        assert_eq!(v["periodicBoundary"]["byControl"][0]["endObserved"],true);
        if image {
            assert!(v["summary"]["afterMaxPx"].as_f64().unwrap()<1.0,"{}",v["summary"]);
        }else{assert!(v["summary"]["afterMaxM"].as_f64().unwrap()<0.003,"{}",v["summary"]);}
        let b=built(&c);
        assert_eq!(b.report["validation"]["errors"],0);
        let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        assert_eq!(a.glb.json["meshes"].as_array().unwrap().len(),3);
        if travel {
            assert_eq!(local_channel(&a,"root","translation"),local_channel(&g,"root","translation"));
            assert_eq!(local_channel(&a,"root","rotation"),local_channel(&g,"root","rotation"));
            let lap:V3=serde_json::from_value(v["periodicBoundary"]["after"]["rootLapTranslationM"].clone()).unwrap();
            assert!(len(sub(lap,[0.24,0.,0.288]))<1e-6);
            assert_eq!(v["periodicBoundary"]["rootMotionRetained"],true);
        }
        let (closure,incoming,outgoing)=actual_seam(&a,"a");
        let (known_closure,known_in,known_out)=actual_seam(&g,"a");
        let diagnostic=&v["periodicBoundary"]["after"]["byBone"][0];
        assert!(closure<0.0001&&known_closure<0.0001);
        assert!((diagnostic["endpointErrorDeg"].as_f64().unwrap()-closure).abs()<0.0001);
        let vec=|k:&str|serde_json::from_value::<V3>(diagnostic[k].clone()).unwrap();
        assert!(len(sub(incoming,vec("incomingDegPerSec")))<0.002);
        assert!(len(sub(outgoing,vec("outgoingDegPerSec")))<0.002);
        let known_delta=len(sub(known_out,known_in));
        let fitted_delta=len(sub(outgoing,incoming));
        let mut error=0f64;
        for i in 0..=144 {
            let t=i as f64/120.;
            let basis=|g:&gb_render::scene::GlbAsset|g.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="a").unwrap().basis;
            error=error.max(angle_basis(basis(&a),basis(&g)));
        }
        println!("periodic {label}: actual closure {closure:.8}°, max known angle error {error:.3}°, incoming/outgoing velocity difference known/fitted {known_delta:.3}/{fitted_delta:.3}°/s, speeds in/out {:.2}/{:.2}°/s",len(incoming),len(outgoing));
        assert!(error<5.&&fitted_delta<35.&&len(incoming)>5.&&len(outgoing)>5.,"{error}°, {incoming:?}, {outgoing:?}");
        std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
        std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
    }
}

#[test]
fn periodic_missing_boundaries_use_other_observation_or_authored_pose() {
    let mut r=periodic_rig(true);
    r["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,6],[1.2,0,0,6]],"interpolation":"continuous"});
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,12],[0.3,0,0,26],[0.8,0,0,-12],[1.2,0,0,12]],"interpolation":"continuous"});
    known["motion"]["clips"]["act"]["tracks"]["bone:b.rotation"]=json!({"keys":[[0,10,0,0],[0.6,-15,0,0],[1.2,10,0,0]],"interpolation":"continuous"});
    let target=built(&known);
    let marks=json!({"a":{"bone":"a_tip"},"b":{"bone":"b_tip"}});
    for (label,missing,image) in [("start",vec![0],false),("end",vec![12],false),("both",vec![0,12],false),("camera-start",vec![0],true)] {
        let mut o=periodic_samples(&target,&marks,image);
        o["rotations"]=json!(["a","b"]);
        for &i in &missing {
            if image {for view in ["ortho","perspective"] {o["samples"][i]["views"][view]["a"]=Value::Null;}}
            else{o["samples"][i]["points"]["a"]=Value::Null;}
        }
        let (v,dir)=invoke(&r,&o,&format!("landmark-periodic-missing-{label}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        let controls=v["periodicBoundary"]["byControl"].as_array().unwrap();
        let a=controls.iter().find(|c|c["control"]=="a").unwrap();
        assert_eq!(a["startObserved"],!missing.contains(&0));
        assert_eq!(a["endObserved"],!missing.contains(&12));
        let b=controls.iter().find(|c|c["control"]=="b").unwrap();
        assert_eq!(b["startObserved"],true);assert_eq!(b["endObserved"],true);
        let candidate=common::read_json(&dir.join("recipe.json"));
        let keys=candidate["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]["keys"].as_array().unwrap();
        assert_eq!(keys[0].as_array().unwrap()[1..],keys[12].as_array().unwrap()[1..]);
        let angle=keys[0][3].as_f64().unwrap();
        let expected=if missing.len()==2 {6.}else{12.};
        assert!((angle-expected).abs()<0.2,"{label}: {angle}");
        assert_eq!(candidate["motion"]["clips"]["act"]["rootMotion"],r["motion"]["clips"]["act"]["rootMotion"]);
        for &i in &missing {
            let rows=v["observations"][i]["landmarks"].as_array().unwrap();
            assert!(rows.iter().filter(|row|row["landmark"]=="a").all(|row|row["observed"]==false&&!row["afterResidualM"].is_number()&&!row["afterResidualPx"].is_number()));
        }
        let b=built(&candidate);
        assert_eq!(b.report["validation"]["errors"],0);
        let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        assert!(actual_seam(&a,"a").0<0.0001);
        println!("periodic missing {label}: actual emitted boundary angle {angle:.3}° (expected {expected}°)");
    }
}

#[test]
fn periodic_contradictory_endpoint_observations_share_one_solution() {
    let r=periodic_rig(false);
    // Produce contradictory world points from two distinct endpoint
    // poses, not by moving the rig or fabricating a second periodic pose.
    let mut target=r.clone();
    target["motion"]["clips"]["act"]["loop"]=json!(false);
    target["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,18],[1.2,0,0,-18]],"interpolation":"continuous"});
    let g=built(&target);
    let mut o=periodic_samples(&g,&json!({"tip":{"bone":"a_tip"}}),false);
    o["samples"]=json!([o["samples"][0].clone(),o["samples"][12].clone()]);
    o["huberM"]=json!(1.);
    let (v,dir)=invoke(&r,&o,"landmark-periodic-contradictory").unwrap();
    assert_eq!(v["candidateWritten"],true);
    assert_eq!(v["summary"]["observations"],2);
    let left=v["observations"][0]["landmarks"][0]["afterResidualM"].as_f64().unwrap();
    let right=v["observations"][1]["landmarks"][0]["afterResidualM"].as_f64().unwrap();
    assert!(left>0.02&&right>0.02&&(left-right).abs()<0.0001,"{left}, {right}");
    let c=common::read_json(&dir.join("recipe.json"));
    let keys=c["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]["keys"].as_array().unwrap();
    assert_eq!(keys.len(),2);assert!(keys[0][3].as_f64().unwrap().abs()<0.1);
    assert_eq!(keys[0].as_array().unwrap()[1..],keys[1].as_array().unwrap()[1..]);
    let b=built(&c);
    let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    assert_eq!(b.report["validation"]["errors"],0);
    assert!(actual_seam(&a,"a").0<0.0001);
    println!("periodic contradictory: both endpoint residuals {left:.6}/{right:.6}m, shared local pose");
    let mut unsupported=o.clone();unsupported["rootTranslation"]=json!(true);
    let e=invoke(&r,&unsupported,"landmark-periodic-root-refused").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("fit.periodicRoot","/rootTranslation",Some(json!(true))));
    assert_eq!(d.allowed["const"],false);
}

#[test]
fn periodic_signed_half_turns_retain_one_sided_limits() {
    for sign in [1.,-1.] {
        let mut r=periodic_rig(false);
        let (min,max)=if sign>0. {(0.,180.)}else{(-180.,0.)};
        r["skeleton"]["joints"][0]["constraint"]=json!({"type":"hinge","axis":[0,0,1],"min":min,"max":max});
        let mut known=r.clone();
        r["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,sign*180.],[0.6,0,0,sign*165.],[1.2,0,0,sign*180.]],"interpolation":"continuous"});
        known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,sign*180.],[0.6,0,0,sign*170.],[1.2,0,0,sign*180.]],"interpolation":"continuous"});
        let target=built(&known);
        let o=periodic_samples(&target,&json!({"tip":{"bone":"a_tip"}}),false);
        let (v,dir)=invoke(&r,&o,&format!("landmark-periodic-half-{sign}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["selectedLimitCheck"]["withinTolerance"],true);
        assert!(v["summary"]["afterMaxM"].as_f64().unwrap()<0.002);
        let c=common::read_json(&dir.join("recipe.json"));
        let b=built(&c);
        let g=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        assert_eq!(b.report["validation"]["errors"],0);
        assert!(actual_seam(&g,"a").0<0.0001);
        let rows=v["observations"].as_array().unwrap();
        for i in [0,12]{assert!(rows[i]["landmarks"][0]["afterResidualM"].as_f64().unwrap()<1e-5);}
    }
}

/// A generic authored chain and genuine heel-to-toe support, with a
/// horizontal hinge sweep. Independent actual GLB playback supplies the
/// opposite scene-root trajectory that leaves the patch planted.
fn grounded_fixture()->(Value,Value,Value,gb_tools::BuildResult) {
    let mut r=rig();
    r["motion"]["fps"]=json!(30);
    r["motion"]["clips"]["act"]["length"]=json!(1.);
    r["motion"]["clips"]["act"]["ground"]=json!(true);
    r["motion"]["clips"]["act"]["tracks"]=json!({"bone:tag.rotation":[[0,0,0,0],[1,0,0,0]]});
    let tree=r["skeleton"]["joints"].as_array_mut().unwrap();
    tree.extend([
        json!({"id":"stand","parent":"pelvis","at":[0,-0.09,0.],"radius":0.04,"constraint":{"type":"hinge","axis":[0,1,0],"min":-60,"max":60}}),
        json!({"id":"stand_knee","parent":"stand","at":[0,-0.18,0.1],"radius":0.03,"constraint":{"type":"fixed"}}),
        json!({"id":"probe","parent":"stand_knee","at":[0,-0.18,0.11],"radius":0.025,"constraint":{"type":"hinge","axis":[0,1,0],"min":-60,"max":60},
            "contacts":{"heel":[0,-0.025,-0.02],"sole":[0,-0.025,0],"toe":[0,-0.025,0.02]}})
    ]);
    // Align the declared procedural patch to the real meshed floor, not the
    // draft's lowest contact. This is fixture construction only.
    let asset=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let sole=asset.contacts.iter().find(|(k,_)|k=="probe.sole").unwrap().1;
    let joint=asset.layout.skeleton.joints.iter().find(|j|j.name=="probe").unwrap();
    let dy=[0.,-sole[1],0.];
    let local=joint.axes.map(|axis|dot(axis,dy));
    let contacts=r["skeleton"]["joints"].as_array_mut().unwrap().last_mut().unwrap()["contacts"].as_object_mut().unwrap();
    for p in contacts.values_mut() {
        let world:V3=serde_json::from_value(p.clone()).unwrap();*p=json!(add(world,local));
    }
    let mut swept=r.clone();
    swept["motion"]["clips"]["act"]["tracks"]["bone:stand.rotation"]=json!({"keys":[[0,0,0,0],[1,0,30,0]],"interpolation":"continuous"});
    swept["motion"]["clips"]["act"]["tracks"]["bone:probe.rotation"]=json!({"keys":[[0,0,0,0],[1,0,-30,0]],"interpolation":"continuous"});
    swept["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,0],[0.5,0,0,20],[1,0,0,0]],"interpolation":"continuous"});
    let moving=built(&swept);
    let gl=gb_render::scene::GlbAsset::load(&moving.glb).unwrap();
    let floor=moving.report["groundShift"].as_f64().unwrap()*0.8;
    let positions=|t|gl.joint_transforms(Some("act"),t).unwrap();
    let first=positions(0.);
    let get=|name:&str|first.iter().find(|j|j.name==name).unwrap().position;
    let sole=get("socket_probe");
    assert!(sole[1].abs()<1e-6,"assembled contact must start on floor: {sole:?}");
    let anchor=|p:V3|sub(p,[0.,floor,0.]);
    let anchors=json!({"plant":{"positionM":anchor(sole),"heelM":anchor(get("contact_probe_heel")),
        "toeM":anchor(get("contact_probe_toe")),"weight":1000.}});
    let mut path=vec![];
    for i in 0..=30 {
        let t=i as f64/30.;
        let p=positions(t).into_iter().find(|j|j.name=="socket_probe").unwrap().position;
        let d=scale(sub(sole,p),1./0.8);
        path.push(if i==0 {[0.;5]}else{[t,d[0],d[1],d[2],0.]});
    }
    let ops=json!([{"id":"plant","op":"plant","limb":"probe","at":0.2},{"id":"let_go","op":"release","limb":"probe","at":0.8}]);
    swept["motion"]["clips"]["act"]["ops"]=ops.clone();
    r["motion"]["clips"]["act"]["ops"]=ops;
    let mut known=swept.clone();
    known["motion"]["clips"]["act"]["rootMotion"]=json!(path);
    let target=built(&known);
    assert_eq!(target.report["validation"]["errors"],0);
    (r,swept,anchors,target)
}

fn grounded_observations(target:&gb_tools::BuildResult,anchors:&Value,rotations:Value,root:bool)->Value {
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let rows:Vec<_>=[0.,0.5,1.].into_iter().map(|t|{
        let joints=g.joint_transforms(Some("act"),t).unwrap();
        let points=["pelvis","a_tip"].into_iter().map(|n|(n.to_owned(),json!({"position":sub(joints.iter().find(|j|j.name==n).unwrap().position,[0.,floor,0.])}))).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"points":points})
    }).collect();
    json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1],
        "rotations":rotations,"rootTranslation":root,"landmarks":{"pelvis":{"bone":"pelvis"},"a_tip":{"bone":"a_tip"}},
        "samples":rows,"contactAnchors":anchors})
}

// The former floor gate used the third distinct below-plane vertex on every
// exported detail level at the actual keys, midpoints and ground moments.
// Keep exactly that numeric regression, not a creative status.
fn assert_floor_measurement(m:&Value) {
    let rows=m["clips"].as_array().unwrap();
    assert_eq!(rows.len(),3,"all detail levels: {m}");
    for r in rows {
        assert_eq!(r["grounded"],true,"{r}");
        assert!(r["samples"].as_u64().unwrap()>0,"{r}");
        assert!(r["thirdDepthM"].as_f64().unwrap()<=0.003,"{r}");
    }
}

#[test]
fn grounded_fit_preserves_actual_support_while_root_or_joints_move() {
    let (rest,swept,anchors,target)=grounded_fixture();
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let (clock,travel,n)=local_channel(&g,"root","translation");
    assert_eq!(n,3);
    let path:Vec<_>=clock.iter().zip(travel.chunks_exact(3)).enumerate().map(|(i,(t,d))|
        if i==0 {[0.;5]}else{[(*t).min(1.),d[0]/0.8,d[1]/0.8,d[2]/0.8,0.]}).collect();
    assert!(len([path.last().unwrap()[1],path.last().unwrap()[2],path.last().unwrap()[3]])>0.08);
    for (label,mut source,root,rotations) in [
        ("root",swept.clone(),true,json!(["a"])),
        ("joints",rest.clone(),false,json!(["stand","probe","a"]))
    ] {
        if !root {
            source["motion"]["clips"]["act"]["rootMotion"]=json!(path);
        }
        let o=grounded_observations(&target,&anchors,rotations,root);
        let (v,dir)=invoke(&source,&o,&format!("landmark-grounded-{label}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert!(v["contactConstraints"]["priorTypedContactError"].is_string(),"prior intentionally fails: {}",v["contactConstraints"]);
        assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
        assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],true);
        assert_eq!(v["summary"]["observations"],6);
        assert_eq!(v["coverage"]["mappedLandmarks"],2);
        assert!(v["solves"].as_array().unwrap().iter().any(|s|s["visible"]==0&&s["contactTargets"]==3&&s["selectedDofs"].as_u64().unwrap()>0));
        let c=common::read_json(&dir.join("recipe.json"));
        assert_eq!(c["motion"]["clips"]["act"]["ops"],source["motion"]["clips"]["act"]["ops"]);
        assert_eq!(c["motion"]["clips"]["act"]["ground"],true);
        assert_eq!(c["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],source["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
        assert_eq!(c["motion"]["clips"]["other"],source["motion"]["clips"]["other"]);
        if root {
            for key in ["bone:stand.rotation","bone:probe.rotation"] {assert_eq!(c["motion"]["clips"]["act"]["tracks"][key],source["motion"]["clips"]["act"]["tracks"][key]);}
        } else {
            // Recipe serialization canonicalizes 0.0 to 0. Compare the
            // actual source file with the candidate, not in-memory f64 vs int.
            let original=common::read_json(&dir.parent().unwrap().join("r.json"));
            assert_eq!(c["motion"]["clips"]["act"]["rootMotion"],original["motion"]["clips"]["act"]["rootMotion"]);
        }
        let b=built(&c);
        assert_eq!(b.report["validation"]["errors"],0);
        let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        assert_eq!(actual.glb.json["meshes"].as_array().unwrap().len(),3);
        let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
        let requested=&anchors["plant"];
        assert!(v["contactConstraints"]["after"]["plants"][0]["markers"][0]["targetHeightAboveFloorM"].as_f64().unwrap().abs()<1e-6);
        assert!(floor.abs()>0.001);
        assert!((floor+v["contactConstraints"]["after"]["floorYM"].as_f64().unwrap()).abs()<1e-7);
        let mut worst=0f64;
        let mut marker_errors=[[0f64;2];3];
        for i in 12..=48 {
            let t=i as f64/60.;
            let joints=actual.joint_transforms(Some("act"),t).unwrap();
            for (j,(name,k)) in [("socket_probe","positionM"),("contact_probe_heel","heelM"),("contact_probe_toe","toeM")].into_iter().enumerate() {
                let p=sub(joints.iter().find(|j|j.name==name).unwrap().position,[0.,floor,0.]);
                let want:V3=serde_json::from_value(requested[k].clone()).unwrap();
                let d=sub(p,want);
                worst=worst.max(len(d));
                marker_errors[j][0]=marker_errors[j][0].max(d[1].abs());
                marker_errors[j][1]=marker_errors[j][1].max(d[0].hypot(d[2]));
            }
        }
        for (j,row) in v["contactConstraints"]["after"]["plants"][0]["markers"].as_array().unwrap().iter().enumerate() {
            assert!((row["maxHeightErrorM"].as_f64().unwrap()-marker_errors[j][0]).abs()<1e-6);
            assert!((row["maxLateralAnchorErrorM"].as_f64().unwrap()-marker_errors[j][1]).abs()<1e-6);
        }
        let (times,values,_)=local_channel(&actual,"root","translation");
        assert!(!times.is_empty()&&len(values[values.len()-3..].try_into().unwrap())>0.05);
        let g=gb_tools::floor_measurements::measure(&actual,Some("act")).unwrap();
        assert_floor_measurement(&g);
        println!("grounded {label}: actual 3LOD key/midpoint max anchor error {worst:.6}m, typed contacts verified");
        assert!(worst<0.01,"{v:#}");
        std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
    }
}

#[test]
fn explicit_positive_micrometre_sole_target_preserves_actual_plant_contract(){
    let (_,source,anchors,target)=grounded_fixture();
    let mut o=grounded_observations(&target,&anchors,json!(["a"]),true);
    for kind in ["positionM","heelM","toeM"]{
        let y=o["contactAnchors"]["plant"][kind][1].as_f64().unwrap();
        o["contactAnchors"]["plant"][kind][1]=json!(y+0.00005);
    }
    let (v,dir)=invoke(&source,&o,"landmark-grounded-positive-height").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
    let plant=&v["contactConstraints"]["after"]["plants"][0];
    let row=&plant["markers"][0];
    assert!((row["targetHeightAboveFloorM"].as_f64().unwrap()-0.00005).abs()<1e-6);
    let b=built(&common::read_json(&dir.join("recipe.json")));
    let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    let mut sampled=[f64::INFINITY,f64::NEG_INFINITY];
    for k in 12..=48{
        let joints=actual.joint_transforms(Some("act"),k as f64/60.).unwrap();
        let y=joints.iter().find(|j|j.name=="socket_probe").unwrap().position[1];
        sampled[0]=sampled[0].min(y);sampled[1]=sampled[1].max(y);
    }
    let got: [f64;2]=serde_json::from_value(row["actualHeightAboveFloorRangeM"].clone()).unwrap();
    assert!(len([got[0]-sampled[0],got[1]-sampled[1],0.])<1e-6,"{got:?} vs {sampled:?}");
    assert!(row["maxHeightErrorM"].as_f64().unwrap()<1e-4,"{row}");
    let floor_measurement=gb_tools::floor_measurements::measure(&actual,Some("act")).unwrap();
    assert_floor_measurement(&floor_measurement);
    let floor=v["contactConstraints"]["after"]["floorYM"].as_f64().unwrap();
    let bound=plant["heightToleranceM"].as_f64().unwrap();
    for (name,height) in [("below",-0.00005),("above",bound+0.0001)]{
        o["contactAnchors"]["plant"]["positionM"][1]=json!(floor+height);
        let e=invoke(&source,&o,&format!("landmark-grounded-height-{name}")).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fit.anchorHeight","/contactAnchors/plant/positionM/1"));
        assert!((d.received.as_ref().unwrap().as_f64().unwrap()-(floor+height)).abs()<1e-9);
        let min=d.allowed["minimum"].as_f64().unwrap();let max=d.allowed["maximum"].as_f64().unwrap();
        assert!(height+floor<min||height+floor>max);
    }
}

#[test]
fn grounded_fit_writes_editable_draft_for_unmet_anchor_when_typed_plant_is_valid() {
    let (rest,_,anchors,target)=grounded_fixture();
    let mut o=grounded_observations(&target,&anchors,json!(["a"]),false);
    // A valid stationary patch cannot reach a different world anchor with
    // only an unrelated joint selected. The existing typed plant must pass
    // but the requested fit objective must remain visibly unmet.
    for key in ["positionM","heelM","toeM"] {
        let x=o["contactAnchors"]["plant"][key][0].as_f64().unwrap();
        o["contactAnchors"]["plant"][key][0]=json!(x+0.5);
    }
    let (v,dir)=invoke(&rest,&o,"landmark-grounded-unmet-anchor-draft").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["candidateSafeForSelectedLimits"],true);
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
    assert_eq!(v["contactConstraints"]["anchorsMet"],false);
    assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],false);
    assert!(v["contactConstraints"]["candidateTypedContactError"].is_null());
    let c=common::read_json(&dir.join("recipe.json"));
    let original=common::read_json(&dir.parent().unwrap().join("r.json"));
    assert_eq!(c["motion"]["clips"]["act"]["ops"],original["motion"]["clips"]["act"]["ops"]);
    assert_eq!(c["motion"]["clips"]["act"]["ground"],true);
    assert_eq!(c["skeleton"],original["skeleton"]);
    let b=built(&c);
    assert_eq!(b.report["validation"]["errors"],0);
    let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    assert_eq!(actual.glb.json["meshes"].as_array().unwrap().len(),3);
    let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
    let plant=&v["contactConstraints"]["after"]["plants"][0];
    let tolerance=plant["lateralToleranceM"].as_f64().unwrap();
    let mut max=0f64;
    for (name,key) in [("socket_probe","positionM"),("contact_probe_heel","heelM"),("contact_probe_toe","toeM")] {
        let wanted:V3=serde_json::from_value(o["contactAnchors"]["plant"][key].clone()).unwrap();
        let worst=(12..=48).map(|i|{
            let joints=actual.joint_transforms(Some("act"),i as f64/60.).unwrap();
            let p=sub(joints.iter().find(|j|j.name==name).unwrap().position,[0.,floor,0.]);
            let delta=sub(p,wanted);
            delta[0].hypot(delta[2])
        }).fold(0.,f64::max);
        let row=plant["markers"].as_array().unwrap().iter().find(|r|r["marker"]==name).unwrap();
        assert_eq!(row["withinTolerance"],false);
        assert!(worst>tolerance&&(worst-row["maxLateralAnchorErrorM"].as_f64().unwrap()).abs()<1e-6);
        max=max.max(worst);
    }
    println!("unmet anchor: actual GLB peak lateral error {max:.6}m, original typed plant verified; editable draft saved");
    std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
}

#[test]
fn grounded_fit_reports_impossible_anchors_without_weakening_plant_checks() {
    let (_rest,swept,anchors,target)=grounded_fixture();
    let mut o=grounded_observations(&target,&anchors,json!(["a"]),false);
    // Selected joint is unrelated to the support; the invalid plant must
    // not disappear merely because a nearby landmark fits.
    let (v,dir)=invoke(&swept,&o,"landmark-grounded-impossible").unwrap();
    assert_eq!(v["candidateWritten"],false);
    assert!(!dir.join("recipe.json").exists());
    assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],false);
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],false);
    assert_eq!(v["contactConstraints"]["anchorsMet"],false);
    assert!(v["contactConstraints"]["candidateTypedContactError"].is_string());
    assert!(v.get("next").is_none());
    assert!(v["candidateWriteReason"].as_str().unwrap().contains("contactConstraints.candidateTypedContactError"));
    assert!(v["contactConstraints"]["after"]["plants"][0]["markers"][0]["maxLateralAnchorErrorM"].as_f64().unwrap()>0.03);
    // Wrong floor, unknown or missing anchor ids and non-support socket
    // identity all refuse rather than silently skip a plant.
    o["contactAnchors"]["plant"]["positionM"][1]=json!(anchors["plant"]["positionM"][1].as_f64().unwrap()+0.1);
    let e=invoke(&swept,&o,"landmark-grounded-wrong-floor").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.anchorHeight","/contactAnchors/plant/positionM/1"));
    assert_eq!(d.received,Some(o["contactAnchors"]["plant"]["positionM"][1].clone()));
    let mut missing=grounded_observations(&target,&anchors,json!(["a"]),false);
    missing["contactAnchors"]=json!({"wrong":anchors["plant"]});
    let e=invoke(&swept,&missing,"landmark-grounded-unknown-anchor").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.contactAnchorIds","/contactAnchors"));
    assert_eq!(d.received,Some(json!(["wrong"])));assert_eq!(d.allowed["required"],json!(["plant"]));
    let mut wrong=swept.clone();
    wrong["sockets"]=json!([{"name":"socket_probe","bone":"a_tip","at":[0.,0.,0.]}]);
    let e=invoke(&wrong,&grounded_observations(&target,&anchors,json!(["a"]),false),"landmark-grounded-overridden-sole").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.contactMarker","/contactAnchors/plant"));
    assert_eq!(d.received.as_ref().unwrap()["parent"],"a_tip");
}

/// Two unlike authored support chains. A known target is constructed from
/// independently baked root transforms and planar two-link geometry; all
/// limb segments remain rigid, and the terminal patch counter-turns.
fn grounded_periodic_fixture()->(Value,Value,gb_tools::BuildResult,V3) {
    grounded_periodic_fixture_with_offset([0.;3])
}
fn grounded_periodic_fixture_with_offset(offset:V3)->(Value,Value,gb_tools::BuildResult,V3) {
    let mut r=rig();
    r["motion"]["fps"]=json!(30);
    r["motion"]["clips"]["act"]=json!({"from":"rest","ground":true,"loop":true,"length":1,
        "rootMotion":[[0,0,0,0,0],[0.3,0.01,0,0.032,7],[0.7,0.028,0,0.073,-5],[1,0.045,0,0.1,0]],
        "tracks":{"bone:tag.rotation":[[0,0,0,0],[1,0,0,0]]}});
    let joints=r["skeleton"]["joints"].as_array_mut().unwrap();
    for (names,offsets,radii) in [
        (["wrap_root","wrap_mid","wrap_sole"],[[0.13,-0.09,0.],[0.17,-0.18,0.08],[-0.14,-0.18,0.12]],[0.04,0.03,0.025]),
        (["inner_root","inner_mid","inner_sole"],[[-0.17,-0.08,0.07],[-0.15,-0.17,0.1],[0.10,-0.20,0.14]],[0.042,0.031,0.026])
    ] {
        for j in 0..3 {
            let parent=if j==0{"pelvis"}else{names[j-1]};
            let mut row=json!({"id":names[j],"parent":parent,"at":offsets[j],"radius":radii[j],
                "constraint":{"type":"hinge","axis":[0,1,0],"min":-170,"max":170}});
            if j==2 {row["contacts"]=json!({"heel":add([0.,-radii[j],-0.02],offset),"sole":add([0.,-radii[j],0.],offset),"toe":add([0.,-radii[j],0.02],offset)});}
            joints.push(row);
        }
    }
    let asset=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    for name in ["wrap_sole","inner_sole"] {
        let sole=asset.contacts.iter().find(|(k,_)|k==&format!("{name}.sole")).unwrap().1;
        let joint=asset.layout.skeleton.joints.iter().find(|j|j.name==name).unwrap();
        let local=joint.axes.map(|axis|dot(axis,[0.,-sole[1],0.]));
        let row=r["skeleton"]["joints"].as_array_mut().unwrap().iter_mut().find(|j|j["id"]==name).unwrap();
        for p in row["contacts"].as_object_mut().unwrap().values_mut(){
            let v:V3=serde_json::from_value(p.clone()).unwrap();*p=json!(add(v,local));
        }
    }
    let assembled=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let root_export=built(&r);
    let gl=gb_render::scene::GlbAsset::load(&root_export.glb).unwrap();
    let pos=|t|gl.joint_transforms(Some("act"),t).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    let lap=sub(pos(1.).position,pos(0.).position);
    assert!(len(lap)>0.05);
    let floor=root_export.report["groundShift"].as_f64().unwrap()*0.8;
    assert!(floor.abs()>0.001);
    let rest=gl.joint_transforms(Some("act"),0.).unwrap();
    let world=|n:&str|rest.iter().find(|j|j.name==n).unwrap().position;
    let mut anchors=json!({});
    let mut known=r.clone();
    for (label,names,plant,release,wrapped) in [
        ("cross_seam",["wrap_root","wrap_mid","wrap_sole"],0.7,0.2,true),
        ("interior",["inner_root","inner_mid","inner_sole"],0.3,0.6,false)
    ] {
        let initial=world(&format!("socket_{}",names[2]));
        assert!(initial[1].abs()<1e-6,"{initial:?}");
        let offset=if wrapped{lap}else{scale(lap,0.5)};
        let anchor=add(initial,offset);
        let in_world=|name:&str|sub(add(world(name),offset),[0.,floor,0.]);
        anchors[label]=json!({"positionM":sub(anchor,[0.,floor,0.]),
            "heelM":in_world(&format!("contact_{}_heel",names[2])),
            "toeM":in_world(&format!("contact_{}_toe",names[2])),"weight":1000.});
        let bones=names.map(|n|assembled.bones[assembled.bone_index[n]].rest);
        let sole=assembled.contacts.iter().find(|(k,_)|k==&format!("{}.sole",names[2])).unwrap().1;
        let local=sub(sole,bones[2]);
        let vecs=[sub(bones[1],bones[0]),sub(bones[2],bones[1])];
        let lengths=vecs.map(|v|v[0].hypot(v[2]));
        let thetas=vecs.map(|v|v[0].atan2(v[2]));
        let wrap=|x:f64|(x+std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)-std::f64::consts::PI;
        let sign=wrap(thetas[1]-thetas[0]).signum();
        let ease=|v:f64|smoothstep(0.,1.,v);
        let mut keys=[vec![],vec![],vec![]];
        for i in 0..=30 {
            let t=i as f64/30.;
            // Target patch fixed in its physical planted interval; smooth
            // swing from/rest to next-lap rest otherwise.
            let want=if wrapped {
                if t<=release {initial} else if t>=plant {anchor}
                else {lerp3(initial,anchor,ease((t-release)/(plant-release)))}
            } else if t<plant {lerp3(initial,anchor,ease(t/plant))}
            else if t<=release {anchor}
            else {lerp3(anchor,add(initial,lap),ease((t-release)/(1.-release)))};
            let root=pos(t);
            let yaw=root.basis[2][0].atan2(root.basis[2][2]);
            let target=sub(sub(scale(want,1./0.8),local),scale(root.position,1./0.8));
            let p=quat_rotate(quat_axis_angle([0.,1.,0.],-yaw),target);
            let d=sub(p,bones[0]);
            let d2=d[0]*d[0]+d[2]*d[2];
            let cos=(d2-lengths[0]*lengths[0]-lengths[1]*lengths[1])/(2.*lengths[0]*lengths[1]);
            assert!((-1.-1e-6..=1.+1e-6).contains(&cos),"fixture reach {label} {t} cos {cos}");
            let beta=sign*cos.clamp(-1.,1.).acos();
            let direction=d[0].atan2(d[2])-(lengths[1]*beta.sin()).atan2(lengths[0]+lengths[1]*beta.cos());
            let h=wrap(direction-thetas[0]);
            let k=wrap(direction+beta-thetas[1]-h);
            let f=wrap(-yaw-h-k);
            let angles=if i==0||i==30{[0.;3]}else{[h.to_degrees(),k.to_degrees(),f.to_degrees()]};
            for j in 0..3 {keys[j].push([t,0.,angles[j],0.]);}
        }
        for j in 0..3 {
            known["motion"]["clips"]["act"]["tracks"][format!("bone:{}.rotation",names[j])]=json!({"keys":keys[j],"interpolation":"continuous"});
        }
    }
    let ops=json!([
        {"id":"wrap_release","op":"release","limb":"wrap_sole","at":0.2},
        {"id":"cross_seam","op":"plant","limb":"wrap_sole","at":0.7},
        {"id":"interior","op":"plant","limb":"inner_sole","at":0.3},
        {"id":"inner_release","op":"release","limb":"inner_sole","at":0.6}
    ]);
    r["motion"]["clips"]["act"]["ops"]=ops.clone();
    known["motion"]["clips"]["act"]["ops"]=ops;
    let target=built(&known);
    assert_eq!(target.report["validation"]["errors"],0);
    (r,anchors,target,lap)
}

#[test]
fn grounded_periodic_wrapped_stance_uses_actual_root_lap_and_shared_local_boundary() {
    let (r,anchors,target,lap)=grounded_periodic_fixture();
    let gl=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let sample:Vec<_>=[0.,0.2,0.3,0.5,0.6,0.7,1.].into_iter().map(|t|{
        let joints=gl.joint_transforms(Some("act"),t).unwrap();
        let mut points=serde_json::Map::new();
        for name in ["wrap_mid","inner_mid"] {
            // No landmark evidence for the wrapped control at either seam
            // endpoint: the explicit plant must keep it constrained.
            if name=="wrap_mid"&&(t==0.||t==1.) {points.insert(name.into(),Value::Null);continue;}
            points.insert(name.into(),json!({"position":sub(joints.iter().find(|j|j.name==name).unwrap().position,[0.,floor,0.])}));
        }
        json!({"time":t,"points":points})
    }).collect();
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1],
        "rotations":["wrap_root","wrap_mid","wrap_sole","inner_root","inner_mid","inner_sole"],
        "landmarks":{"wrap_mid":{"bone":"wrap_mid"},"inner_mid":{"bone":"inner_mid"}},"samples":sample,"contactAnchors":anchors});
    let (v,dir)=invoke(&r,&o,"landmark-grounded-periodic-wrap").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
    assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],true);
    assert_eq!(v["periodicBoundary"]["startContactTargets"],3);
    assert_eq!(v["periodicBoundary"]["endContactTargets"],3);
    let seam=v["periodicBoundary"]["byControl"].as_array().unwrap().iter().find(|c|c["control"]=="wrap_root").unwrap();
    assert_eq!(seam["startObserved"],false);assert_eq!(seam["endObserved"],false);
    assert_eq!(seam["startContactConstrained"],true);assert_eq!(seam["endContactConstrained"],true);
    let controls=v["contactConstraints"]["after"]["plants"].as_array().unwrap();
    let cross=controls.iter().find(|p|p["plant"]=="cross_seam").unwrap();
    let interior=controls.iter().find(|p|p["plant"]=="interior").unwrap();
    assert_eq!(cross["interval"],json!([0.7,1.2]));assert_eq!(cross["wrapped"],true);
    assert_eq!(interior["interval"],json!([0.3,0.6]));assert_eq!(interior["wrapped"],false);
    let actual_lap:V3=serde_json::from_value(v["contactConstraints"]["after"]["periodic"]["worldLapTranslationM"].clone()).unwrap();
    assert!(len(sub(actual_lap,lap))<1e-7);
    let candidate=common::read_json(&dir.join("recipe.json"));
    let original=common::read_json(&dir.parent().unwrap().join("r.json"));
    assert_eq!(candidate["motion"]["clips"]["act"]["rootMotion"],original["motion"]["clips"]["act"]["rootMotion"]);
    assert_eq!(candidate["motion"]["clips"]["act"]["ops"],original["motion"]["clips"]["act"]["ops"]);
    assert_eq!(candidate["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"],original["motion"]["clips"]["act"]["tracks"]["bone:tag.rotation"]);
    let b=built(&candidate);
    assert_eq!(b.report["validation"]["errors"],0);
    let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    assert_eq!(actual.glb.json["meshes"].as_array().unwrap().len(),3);
    assert_eq!(local_channel(&actual,"root","translation"),local_channel(&gl,"root","translation"));
    assert_eq!(local_channel(&actual,"root","rotation"),local_channel(&gl,"root","rotation"));
    let mut worst=0f64;
    let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
    for (label,foot,a,z) in [("cross_seam","wrap_sole",42usize,72usize),("interior","inner_sole",18,36)] {
        let report=controls.iter().find(|p|p["plant"]==label).unwrap();
        let mut per_marker=[[0f64;2];3];
        for i in a..=z {
            let u=i as f64/60.;let (t,shift)=if u>1.{(u-1.,lap)}else{(u,[0.;3])};
            let joints=actual.joint_transforms(Some("act"),t).unwrap();
            for (j,(marker,k)) in [(format!("socket_{foot}"),"positionM"),(format!("contact_{foot}_heel"),"heelM"),(format!("contact_{foot}_toe"),"toeM")].iter().enumerate(){
                let p=add(sub(joints.iter().find(|j|j.name==*marker).unwrap().position,[0.,floor,0.]),shift);
                let want:V3=serde_json::from_value(anchors[label][*k].clone()).unwrap();
                let e=sub(p,want);worst=worst.max(len(e));
                per_marker[j][0]=per_marker[j][0].max(e[1].abs());per_marker[j][1]=per_marker[j][1].max(e[0].hypot(e[2]));
            }
        }
        for (j,row) in report["markers"].as_array().unwrap().iter().enumerate(){
            assert!((row["maxHeightErrorM"].as_f64().unwrap()-per_marker[j][0]).abs()<1e-6);
            assert!((row["maxLateralAnchorErrorM"].as_f64().unwrap()-per_marker[j][1]).abs()<1e-6);
        }
    }
    for n in ["wrap_root","wrap_mid","wrap_sole","inner_root","inner_mid","inner_sole"] {assert!(actual_seam(&actual,n).0<0.0001);}
    let floor_measurement=gb_tools::floor_measurements::measure(&actual,Some("act")).unwrap();
    assert_floor_measurement(&floor_measurement);
    assert!(worst<0.01,"{v:#}");
    println!("grounded periodic: actual 3LOD unwrapped key/midpoint anchor error {worst:.6}m, retained lap {lap:?}, local seams closed");
    std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
    std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
    // Cannot meet a displaced wrap anchor with only an unrelated joint.
    let mut impossible=o.clone();
    impossible["rotations"]=json!(["a"]);
    for key in ["positionM","heelM","toeM"] {
        let old=impossible["contactAnchors"]["cross_seam"][key][0].as_f64().unwrap();
        impossible["contactAnchors"]["cross_seam"][key][0]=json!(old+0.5);
    }
    let (bad,out)=invoke(&r,&impossible,"landmark-grounded-periodic-impossible").unwrap();
    assert_eq!(bad["candidateWritten"],false);assert!(!out.join("recipe.json").exists());
    assert_eq!(bad["contactConstraints"]["candidateSatisfiesContactIntent"],false);
    let mut full=r.clone();
    full["motion"]["clips"]["act"]["ops"]=json!([{"id":"cross_seam","op":"plant","limb":"wrap_sole","at":0.7}]);
    let mut full_o=o.clone();full_o["contactAnchors"]=json!({"cross_seam":anchors["cross_seam"]});
    let e=invoke(&full,&full_o,"landmark-grounded-periodic-full-lap").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.wholeLapAnchor","/contactAnchors/cross_seam"));
    let lap:V3=serde_json::from_value(d.received.as_ref().unwrap()["lapM"].clone()).unwrap();
    assert!(len(lap)>1e-6);
    let mut root_o=o.clone();root_o["rootTranslation"]=json!(true);
    let e=invoke(&r,&root_o,"landmark-grounded-periodic-root-refused").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("fit.periodicRoot","/rootTranslation",Some(json!(true))));
    assert_eq!(d.allowed["const"],false);
}

#[test]
fn late_ground_contact_keeps_authored_sample_on_same_encoded_baked_tick() {
    let (mut r,_,anchors,target)=grounded_fixture();
    r["motion"]["clips"]["act"]["length"]=json!(21.);
    r["motion"]["clips"]["act"]["ops"]=json!([
        {"id":"plant","op":"plant","limb":"probe","at":20.0},
        {"id":"let_go","op":"release","limb":"probe","at":20.2}
    ]);
    let t=20.1f64;
    let encoded=t as f32 as f64;
    assert!((encoded-t).abs()>1e-7);
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let p=sub(g.joint_transforms(Some("act"),0.).unwrap().into_iter().find(|j|j.name=="pelvis").unwrap().position,[0.,floor,0.]);
    let mut o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,21],
        "rotations":["stand","probe"],"landmarks":{"pelvis":{"bone":"pelvis"}},"samples":[{"time":t,"points":{"pelvis":{"position":p}}}],
        "contactAnchors":anchors});
    let (v,dir)=invoke(&r,&o,"landmark-grounded-late-clock").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["summary"]["observations"],1);
    let c=common::read_json(&dir.join("recipe.json"));
    let keys=c["motion"]["clips"]["act"]["tracks"]["bone:stand.rotation"]["keys"].as_array().unwrap();
    let times:Vec<_>=keys.iter().map(|k|k[0].as_f64().unwrap()).collect();
    assert!(times.contains(&t),"authored time lost: {times:?}");
    assert!(!times.contains(&encoded),"synthetic baked key duplicated authored clock: {times:?}");
    assert!(times.windows(2).all(|w|(w[0] as f32)<(w[1] as f32)));
    let mut duplicate=o["samples"][0].clone();
    duplicate["time"]=json!(t+1e-10);
    o["samples"].as_array_mut().unwrap().push(duplicate);
    let e=invoke(&r,&o,"landmark-grounded-late-clock-duplicate").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.clockCollision","/samples"));
    let times:Vec<f64>=serde_json::from_value(d.received.clone().unwrap()).unwrap();
    assert!(times.windows(2).any(|w|(w[0] as f32)==(w[1] as f32)));
    println!("late contact: authored {t}s retained; baked {encoded:.12}s shares tick; duplicate authored observation refused");
}

/// Actual target exports give all three joints' trajectories. A sole-only
/// anchor is underdetermined (the terminal contact is off-pivot), so the
/// synthetic half-rate keys must preserve the observed motion's correction
/// instead of pulling the chain back to the authored neutral pose.
fn sparse_grounded_observations(target:&gb_tools::BuildResult,anchors:&Value,times:&[f64])->Value {
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let mut anchors=anchors.clone();
    for a in anchors.as_object_mut().unwrap().values_mut() {
        a.as_object_mut().unwrap().shift_remove("heelM");
        a.as_object_mut().unwrap().shift_remove("toeM");
    }
    let names=["wrap_root","wrap_mid","wrap_sole","inner_root","inner_mid","inner_sole"];
    let mut marks=serde_json::Map::new();
    for &n in &names {
        marks.insert(n.into(),json!({"bone":n}));
        // An actual bone-local observation identifies terminal orientation
        // even when the contact alone has unconstrained rotations.
        marks.insert(format!("{n}_off"),json!({"bone":n,"offsetM":[0.025,0.01,0.017]}));
    }
    let samples:Vec<_>=times.iter().map(|&t|{
        let j=g.joint_transforms(Some("act"),t).unwrap();
        let points=marks.iter().map(|(n,m)|{
            let b=j.iter().find(|b|b.name==m["bone"].as_str().unwrap()).unwrap();
            let offset:V3=m.get("offsetM").map_or([0.;3],|v|serde_json::from_value(v.clone()).unwrap());
            let p=(0..3).fold(sub(b.position,[0.,floor,0.]),|p,k|add(p,scale(b.basis[k],offset[k])));
            (n.clone(),json!({"position":p}))
        }).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"points":points})
    }).collect();
    json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1],
        "rotations":names,"landmarks":marks,"samples":samples,"contactAnchors":anchors})
}

#[test]
fn sparse_grounded_motion_preserves_all_joint_pose_and_speed_at_half_rate(){
    let (r,anchors,target,lap)=grounded_periodic_fixture_with_offset([0.012,0.,0.016]);
    let times:Vec<_>=(0..=15).map(|i|i as f64/15.).collect();
    let o=sparse_grounded_observations(&target,&anchors,&times);
    let (v,dir)=invoke(&r,&o,"landmark-sparse-grounded-all-joints").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
    assert_eq!(v["summary"]["observations"],16*12);
    assert!(v["solves"].as_array().unwrap().iter().any(|s|s["visible"]==0&&s["contactTargets"].as_u64().unwrap_or(0)>0
        &&s["interpolatedCorrectionControls"].as_array().is_some_and(|x|!x.is_empty())));
    let candidate=common::read_json(&dir.join("recipe.json"));
    let out=built(&candidate);assert_eq!(out.report["validation"]["errors"],0);
    let known=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let actual=gb_render::scene::GlbAsset::load(&out.glb).unwrap();
    std::fs::write(dir.join("candidate.glb"),&out.glb).unwrap();
    std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
    let full_times:Vec<_>=(0..=30).map(|i|i as f64/30.).collect();
    let full_o=sparse_grounded_observations(&target,&anchors,&full_times);
    let (full_v,full_dir)=invoke(&r,&full_o,"landmark-full-grounded-all-joints").unwrap();
    assert_eq!(full_v["candidateWritten"],true);
    let full=built(&common::read_json(&full_dir.join("recipe.json")));
    std::fs::write(full_dir.join("candidate.glb"),&full.glb).unwrap();
    let full=gb_render::scene::GlbAsset::load(&full.glb).unwrap();
    let metrics=|g:&gb_render::scene::GlbAsset|{
        let names=["wrap_root","wrap_mid","wrap_sole","inner_root","inner_mid","inner_sole"];
        let mut max_position=0f64;let mut max_angle=0f64;
        let mut worst=("",0.);let mut stance_angle=0f64;
        for i in 0..=60{
            let t=i as f64/60.;
            let a=g.joint_transforms(Some("act"),t).unwrap();
            let b=known.joint_transforms(Some("act"),t).unwrap();
            for n in names {
                let a=a.iter().find(|j|j.name==n).unwrap();let b=b.iter().find(|j|j.name==n).unwrap();
                max_position=max_position.max(len(sub(a.position,b.position)));
                let e=angle_basis(a.basis,b.basis);
                if e>max_angle{max_angle=e;worst=(n,t);}
                let planted=if n.starts_with("wrap"){t<=0.2||t>=0.7}else{t>=0.3&&t<=0.6};
                if planted {stance_angle=stance_angle.max(e);}
            }
        }
        let mut worst_speed_delta=0f64;let mut highest_known=0f64;let mut highest_fitted=0f64;
        let mut planted_known=0f64;let mut planted_fit=0f64;
        for n in names {
            let (ta,qa,na)=local_channel(g,n,"rotation");
            let (tb,qb,nb)=local_channel(&known,n,"rotation");
            assert_eq!(ta,tb);assert_eq!((na,nb),(4,4));
            let speeds=|q:&[f64]|q.chunks_exact(4).collect::<Vec<_>>().windows(2).enumerate().map(|(i,w)|{
                let a:Quat=w[0].try_into().unwrap();let b:Quat=w[1].try_into().unwrap();
                2.*quat_normalize(a).iter().zip(quat_normalize(b)).map(|(x,y)|x*y).sum::<f64>().abs().min(1.).acos().to_degrees()/(ta[i+1]-ta[i])
            }).collect::<Vec<_>>();
            let a=speeds(&qa);let b=speeds(&qb);
            for (i,(x,y)) in a.iter().zip(b.iter()).enumerate(){
                worst_speed_delta=worst_speed_delta.max((x-y).abs());highest_known=highest_known.max(*y);highest_fitted=highest_fitted.max(*x);
                let t=(ta[i]+ta[i+1])*0.5;
                let planted=if n.starts_with("wrap"){t<=0.2||t>=0.7}else{t>=0.3&&t<=0.6};
                if planted {planted_known=planted_known.max(*y);planted_fit=planted_fit.max(*x);}
            }
        }
        println!("all-joint pos {max_position:.6}m; angular {max_angle:.4}° ({worst:?}); planted {stance_angle:.4}°; peak known/fit {highest_known:.2}/{highest_fitted:.2}°/s; planted velocity peak {planted_known:.2}/{planted_fit:.2}°/s; speed error {worst_speed_delta:.2}°/s");
        [max_position,max_angle,stance_angle,worst_speed_delta,highest_known,highest_fitted]
    };
    let sparse=metrics(&actual);
    let dense=metrics(&full);
    let floor=out.report["groundShift"].as_f64().unwrap()*0.8;
    let mut worst_anchor=0f64;
    for (label,foot,a,z) in [("cross_seam","wrap_sole",42,72),("interior","inner_sole",18,36)] {
        let want:V3=serde_json::from_value(anchors[label]["positionM"].clone()).unwrap();
        for i in a..=z {
            let u=i as f64/60.;let (t,shift)=if u>1.{(u-1.,lap)}else{(u,[0.;3])};
            let j=actual.joint_transforms(Some("act"),t).unwrap();
            let p=add(sub(j.iter().find(|j|j.name==format!("socket_{foot}")).unwrap().position,[0.,floor,0.]),shift);
            worst_anchor=worst_anchor.max(len(sub(p,want)));
        }
    }
    println!("sparse actual sole max {worst_anchor:.6}m");
    // A half-rate observation fit need not reproduce the unobserved
    // trajectory exactly. Compare all-joint errors to the same solver with
    // measured targets on every baked frame, and rule out spurious angular
    // velocity spikes relative to both the capture and the full-rate fit.
    assert!(dense[0]<0.005&&dense[1]<6.,"full-rate control {dense:?}");
    assert!(sparse[0]<=dense[0]+0.001&&sparse[1]<=dense[1]+1.5&&sparse[2]<=dense[2]+1.5,
        "sparse {sparse:?} vs full-rate {dense:?}");
    assert!(sparse[3]<=dense[3]+15.&&sparse[5]<=sparse[4].max(dense[5])+15.,
        "sparse {sparse:?} vs full-rate {dense:?}");
    assert!(worst_anchor<0.003);
    std::fs::write(dir.join("candidate.glb"),&out.glb).unwrap();
    std::fs::write(dir.join("known.glb"),&target.glb).unwrap();
}

#[test]
fn near_plant_events_coalesce_only_synthetic_keys_and_measure_exact_boundary(){
    let (r,anchors,target,_)=grounded_periodic_fixture_with_offset([0.012,0.,0.016]);
    let mut times:Vec<_>=(0..=15).map(|i|i as f64/15.).collect();
    times.push(0.7);times.sort_by(f64::total_cmp);
    let o=sparse_grounded_observations(&target,&anchors,&times);
    for delta in [0.000001,0.0001,0.001,0.003] {
        let mut r=r.clone();
        let t=0.7+delta;
        r["motion"]["clips"]["act"]["ops"].as_array_mut().unwrap().iter_mut()
            .find(|op|op["id"]=="cross_seam").unwrap()["at"]=json!(t);
        let (v,dir)=invoke(&r,&o,&format!("landmark-near-plant-{delta}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
        let merged=v["contactFitClock"]["mergedEvents"].as_array().unwrap();
        assert!(merged.iter().any(|m|m["eventTime"].as_f64()==Some(t)),"{merged:?}");
        let p=v["contactConstraints"]["after"]["plants"].as_array().unwrap().iter().find(|p|p["plant"]=="cross_seam").unwrap();
        assert_eq!(p["interval"][0],json!(t));
        let candidate=common::read_json(&dir.join("recipe.json"));
        let keys=candidate["motion"]["clips"]["act"]["tracks"]["bone:wrap_root.rotation"]["keys"].as_array().unwrap();
        assert!(keys.iter().any(|k|k[0]==0.7));
        assert!(!keys.iter().any(|k|k[0]==t));
        let b=built(&candidate);assert_eq!(b.report["validation"]["errors"],0);
        let actual=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
        let j=actual.joint_transforms(Some("act"),t).unwrap();
        let p=sub(j.iter().find(|j|j.name=="socket_wrap_sole").unwrap().position,[0.,floor,0.]);
        let want:V3=serde_json::from_value(anchors["cross_seam"]["positionM"].clone()).unwrap();
        assert!(len(sub(p,want))<0.003);
    }
}

#[test]
fn free_fit_uses_actual_mesh_centered_pivots_not_nominal_layout(){
    let mut r=rig();
    r["scale"]["metersPerUnit"]=json!(0.37);
    r["spine"]=json!([
        {"id":"r0","y":0.6,"z":-0.43,"w":0.17,"h":0.18},
        {"id":"r1","y":0.6,"z":0.3,"w":0.17,"h":0.18}
    ]);
    r["limbs"]=json!([{"uid":"lever","role":"arm","mirror":false,"dynamics":false,
        "mount":{"bind":["r0","r1",0.25],"theta":-22,"frame":"world","depth":0.8},
        "segments":[[0.,-0.2,0.07],[0.,-0.18,-0.08],[0.,-0.09,0.08]],
        "radii":[0.095,0.075,0.045,0.035],"rootBlend":0.05,
        "joints":["upper","middle","lower"],"terminal":"tip",
        "articulation":{"first":common::free()}}]);
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let names=draft.layout.limbs.iter().find(|(_,l)|l.uid=="lever").unwrap().1.bones.clone();
    let rest=built(&r);
    let assembled=gb_render::scene::GlbAsset::load(&rest.glb).unwrap();
    let floor=rest.report["groundShift"].as_f64().unwrap()*0.37;
    let nominal=scale(sub(draft.bone(&names[0]).unwrap().rest,[0.,draft.ground,0.]),0.37);
    let actual=sub(assembled.joint_transforms(None,0.).unwrap().iter().find(|j|j.name==names[0]).unwrap().position,[0.,floor,0.]);
    let shift=len(sub(nominal,actual));
    assert!(shift>0.01,"fixture must have a meaningful fitted pivot shift: {shift}");
    let mut target=r.clone();
    target["motion"]["clips"]["act"]["tracks"][format!("bone:{}.rotation",names[0])]=
        json!({"keys":[[0,4,5,-3],[0.6,-25,8,7],[1.2,8,-3,10]],"interpolation":"continuous"});
    let known=built(&target);
    let target=gb_render::scene::GlbAsset::load(&known.glb).unwrap();
    let mut landmarks=serde_json::Map::new();
    for (name,offset) in [("head",[0.,0.,0.]),("side",[0.03,0.02,0.]),("forward",[0.,0.02,0.04])] {
        landmarks.insert(name.into(),json!({"bone":names[0],"offsetM":offset}));
    }
    let samples:Vec<_>=[0.,0.2,0.4,0.6,0.8,1.,1.2].into_iter().map(|t|{
        let j=target.joint_transforms(Some("act"),t).unwrap();
        let j=j.iter().find(|j|j.name==names[0]).unwrap();
        let points=landmarks.iter().map(|(n,m)|{
            let offset:V3=serde_json::from_value(m["offsetM"].clone()).unwrap();
            let p=(0..3).fold(sub(j.position,[0.,floor,0.]),|p,k|add(p,scale(j.basis[k],offset[k])));
            (n.clone(),json!({"position":p}))
        }).collect::<serde_json::Map<_,_>>();
        json!({"time":t,"points":points})
    }).collect();
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":[names[0]],"landmarks":landmarks,"samples":samples});
    let (v,dir)=invoke(&r,&o,"landmark-free-actual-centered").unwrap();
    assert_eq!(v["candidateWritten"],true);
    assert!((v["assembledGroundShiftM"].as_f64().unwrap()-floor).abs()<1e-7);
    assert!(v["summary"]["afterRmsM"].as_f64().unwrap()<0.001);
    let b=built(&common::read_json(&dir.join("recipe.json")));
    let g=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    let mut error=0f64;
    for i in 0..=72 {
        let a=g.joint_transforms(Some("act"),i as f64/60.).unwrap();
        let b=target.joint_transforms(Some("act"),i as f64/60.).unwrap();
        error=error.max(len(sub(a.iter().find(|j|j.name==names[1]).unwrap().position,b.iter().find(|j|j.name==names[1]).unwrap().position)));
    }
    println!("free actual pivot shift {shift:.6}m, exported child error {error:.6}m; setup {}ms",v["timingMs"]["draftAndRead"]);
    assert!(error<0.003);
    assert_eq!(b.report["validation"]["errors"],0);
    std::fs::write(dir.join("candidate.glb"),&b.glb).unwrap();
}

/// A target with longer rigid segments than a source capture. The input
/// retains actual observed directions, while both source segments are
/// shortened independently. This is a deterministic mismatch control,
/// not a species preset or inferred scale.
fn direction_chain()->(Value,Value,gb_tools::BuildResult){
    let mut r=rig();
    let joints=r["skeleton"]["joints"].as_array_mut().unwrap();
    joints[0]["at"]=json!([0.18,0.02,0.03]);
    joints[0]["constraint"]=json!({"type":"hinge","axis":[0,0,1],"min":-80,"max":80});
    joints[1]["at"]=json!([0.26,0.,0.]); // target proximal segment .208m
    joints[1]["constraint"]=json!({"type":"hinge","axis":[0,0,1],"min":-110,"max":110});
    joints.push(json!({"id":"a_end","parent":"a_tip","at":[0.22,0.,0.]})); // distal .176m
    r["motion"]["clips"]["act"]["rootMotion"]=json!([[0,0,0,0,0],[0.6,0.04,0,0.1,12],[1.2,0.08,0,0.2,-7]]);
    let mut known=r.clone();
    known["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!({"keys":[[0,0,0,6],[0.6,0,0,-26],[1.2,0,0,14]],"interpolation":"continuous"});
    known["motion"]["clips"]["act"]["tracks"]["bone:a_tip.rotation"]=json!({"keys":[[0,0,0,-2],[0.6,0,0,8],[1.2,0,0,-4]],"interpolation":"continuous"});
    let target=built(&known);
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let samples:Vec<_>=[0.,0.2,0.4,0.6,0.8,1.,1.2].into_iter().map(|t|{
        let j=g.joint_transforms(Some("act"),t).unwrap();
        let at=|n|sub(j.iter().find(|j|j.name==n).unwrap().position,[0.,floor,0.]);
        let (a,b,c)=(at("a"),at("a_tip"),at("a_end"));
        let b_short=add(a,scale(sub(b,a),0.45));
        let c_short=add(b_short,scale(sub(c,b),0.5));
        json!({"time":t,"points":{"base":{"position":a},"mid":{"position":b_short},"end":{"position":c_short}}})
    }).collect();
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":["a","a_tip"],"rootTranslation":true,
        "landmarks":{"base":{"bone":"a","fitPosition":false},"mid":{"bone":"a_tip","fitPosition":false},"end":{"bone":"a_end","fitPosition":false}},
        "directions":{"proximal":{"from":"base","to":"mid"},"distal":{"from":"mid","to":"end"}},
        "samples":samples});
    (r,o,target)
}

#[test]
fn directional_segments_fit_mismatched_capture_without_chasing_source_length_or_root() {
    let (r,o,target)=direction_chain();
    let (v,dir)=invoke(&r,&o,"landmark-direction-length").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["rootTranslationSelected"],false);
    assert_eq!(v["unobservedControlsKept"],json!(["rootTranslation"]));
    assert_eq!(v["summary"]["observations"],0);
    assert!(v["summary"]["afterRmsM"].is_null());
    assert_eq!(v["coverage"]["missing"],0);
    assert_eq!(v["coverage"]["positionFittedLandmarks"],0);
    assert_eq!(v["directionConstraints"]["observations"],14);
    assert!(v["directionConstraints"]["afterMaxDeg"].as_f64().unwrap()<1.);
    let rows=v["directionConstraints"]["byDirection"].as_array().unwrap();
    for (name,ratio,lever) in [("proximal",0.45,0.208),("distal",0.5,0.176)]{
        let row=rows.iter().find(|x|x["direction"]==name).unwrap();
        assert!((row["inputLengthAdvisory"]["sourceMedianToTargetRestRatio"].as_f64().unwrap()-ratio).abs()<1e-5);
        assert!((row["targetRestLeverM"].as_f64().unwrap()-lever).abs()<1e-5);
    }
    for sample in v["observations"].as_array().unwrap() {
        for row in sample["landmarks"].as_array().unwrap() {
            assert_eq!(row["positionFit"],false);
            assert_eq!(row["sourceObserved"],true);
            assert!(row["sourcePositionM"].is_array()&&row["sourceConfidence"].is_number());
            assert!(row.get("afterResidualM").is_none());
        }
    }
    let c=common::read_json(&dir.join("recipe.json"));
    let original=common::read_json(&dir.parent().unwrap().join("r.json"));
    assert_eq!(c["motion"]["clips"]["act"]["rootMotion"],original["motion"]["clips"]["act"]["rootMotion"]);
    assert_eq!(c["motion"]["clips"]["other"],original["motion"]["clips"]["other"]);
    let result=built(&c);
    assert_eq!(result.report["validation"]["errors"],0);
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let actual=gb_render::scene::GlbAsset::load(&result.glb).unwrap();
    assert_eq!(actual.glb.json["meshes"].as_array().unwrap().len(),3);
    assert_eq!(local_channel(&actual,"root","translation"),local_channel(&g,"root","translation"));
    assert_eq!(local_channel(&actual,"root","rotation"),local_channel(&g,"root","rotation"));
    let mut joint_error=0f64;let mut physical_length_error=0f64;
    for i in 0..=144{
        let t=i as f64/120.;
        let a=actual.joint_transforms(Some("act"),t).unwrap();
        let b=g.joint_transforms(Some("act"),t).unwrap();
        for n in ["a","a_tip"] {
            let q=a.iter().find(|j|j.name==n).unwrap().basis;
            let p=b.iter().find(|j|j.name==n).unwrap().basis;
            joint_error=joint_error.max(angle_basis(q,p));
        }
        for (x,y,length) in [("a","a_tip",0.208),("a_tip","a_end",0.176)] {
            let pos=|n|a.iter().find(|j|j.name==n).unwrap().position;
            physical_length_error=physical_length_error.max((len(sub(pos(y),pos(x)))-length).abs());
        }
    }
    println!("direction shortened source: actual peak known joint error {joint_error:.3}°, target span error {physical_length_error:.8}m");
    assert!(joint_error<4.&&physical_length_error<1e-6);
    std::fs::write(dir.join("candidate.glb"),&result.glb).unwrap();
    // Mixing a meaningful proximal position and the two segment directions
    // is expressible without chasing the shortened distal positions.
    let mut mixed=o.clone();
    mixed["landmarks"]["base"]["fitPosition"]=json!(true);
    mixed["rootTranslation"]=json!(false);
    let (m,_)=invoke(&r,&mixed,"landmark-direction-mixed").unwrap();
    assert_eq!(m["candidateWritten"],true);
    assert_eq!(m["summary"]["observations"],7);
    assert_eq!(m["directionConstraints"]["observations"],14);
    assert!(m["summary"]["afterRmsM"].as_f64().unwrap()<0.002);
}

#[test]
fn directional_missing_confidence_and_coincident_source_do_not_invent_measurements() {
    let (r,mut o,_)=direction_chain();
    o["samples"][2]["points"]["end"]=Value::Null;
    o["samples"][3]["points"]["end"]["confidence"]=json!(0.);
    // Coincident source pair: positions exist, but its direction is undefined.
    o["samples"][4]["points"]["end"]["position"]=o["samples"][4]["points"]["mid"]["position"].clone();
    let (v,dir)=invoke(&r,&o,"landmark-direction-gap").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["directionConstraints"]["observations"],11);
    assert_eq!(v["coverage"]["missing"],1);
    assert_eq!(v["coverage"]["zeroConfidence"],1);
    let distal=v["directionConstraints"]["byDirection"].as_array().unwrap().iter().find(|r|r["direction"]=="distal").unwrap();
    assert_eq!(distal["missingOrZeroConfidence"],2);
    assert_eq!(distal["coincidentSourcePairs"],1);
    let samples=v["directionConstraints"]["angleSamples"].as_array().unwrap().iter().find(|r|r["direction"]=="distal").unwrap()["samples"].as_array().unwrap();
    for i in [2,3,4]{assert_eq!(samples[i]["observed"],false);assert!(samples[i]["afterAngleDeg"].is_null());}
    // Distal direction does not bridge the three missing intervals for raw
    // input speed, nor emit an invented elbow correction key.
    assert_eq!(distal["sourceAngularSpeedDeg"]["adjacentMeasuredIntervals"],2);
    let candidate=common::read_json(&dir.join("recipe.json"));
    let keys=candidate["motion"]["clips"]["act"]["tracks"]["bone:a_tip.rotation"]["keys"].as_array().unwrap();
    assert_eq!(keys.len(),4);for t in [0.4,0.6,0.8]{assert!(!keys.iter().any(|k|k[0]==t));}
    let mut equivalent=o.clone();
    equivalent["samples"][2]["points"].as_object_mut().unwrap().shift_remove("end");
    equivalent["samples"][3]["points"]["end"]=Value::Null;
    let (_,d)=invoke(&r,&equivalent,"landmark-direction-gap-equivalent").unwrap();
    assert_eq!(candidate,common::read_json(&d.join("recipe.json")));
    // A positive-confidence source angular spike remains a measured
    // observation and is surfaced in the input advisory, not auto-deleted.
    let mut spike=equivalent.clone();
    let mid:V3=serde_json::from_value(spike["samples"][5]["points"]["mid"]["position"].clone()).unwrap();
    spike["samples"][5]["points"]["end"]=json!({"position":add(mid,[0.,0.08,0.]),"confidence":0.1});
    let (s,_)=invoke(&r,&spike,"landmark-direction-source-spike").unwrap();
    let row=s["directionConstraints"]["byDirection"].as_array().unwrap().iter().find(|r|r["direction"]=="distal").unwrap();
    assert!(row["sourceAngularSpeedDeg"]["peakPerSecond"].as_f64().unwrap()>200.);
    assert_eq!(row["observations"],4);
}

#[test]
fn directional_target_pair_degeneracy_and_image_mode_are_refused() {
    let mut r=rig();
    r["skeleton"]["joints"][1]["at"]=json!([0.25,0.,0.]);
    // This intentionally malformed *direction pair* must be coincident
    // because of valid authorized translation, not an undeclared movement.
    common::intent(&mut r,"a_tip",json!({"translation":[[-0.25,0.],[0,0],[0,0]]}));
    r["motion"]["clips"]["act"]["tracks"]["bone:a_tip.translation"]=json!([[0,-0.25,0,0],[1.2,-0.25,0,0]]);
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],"rotations":["a"],
        "landmarks":{"base":{"bone":"a","fitPosition":false},"tip":{"bone":"a_tip","fitPosition":false}},
        "directions":{"axis":{"from":"base","to":"tip"}},"samples":[{"time":0.6,"points":{"base":{"position":[0.,0.,0.]},"tip":{"position":[0.1,0.,0.]}}}]});
    let e=invoke(&r,&o,"landmark-direction-target-degenerate").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.directionPoseSpan","/directions/axis"));
    assert!(d.received.as_ref().unwrap().as_f64().unwrap()<=1e-9);
    let mut same=o.clone();
    same["landmarks"]["tip"]["bone"]=json!("a");
    let e=invoke(&r,&same,"landmark-direction-rest-degenerate").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fit.directionRestSpan","/directions/axis"));
    assert!(d.received.as_ref().unwrap().as_f64().unwrap()<=1e-9);
    let mut image=image_observations(&rig());
    image["directions"]=json!({"axis":{"from":"center","to":"up"}});
    let e=invoke(&rig(),&image,"landmark-direction-image-refused").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("fit.directionUnits","/units"));assert_eq!(d.received,Some(json!("normalized")));
}

#[test]
fn directional_periodic_contacts_share_actual_world_endpoints_and_keep_lap() {
    let (r,anchors,target,lap)=grounded_periodic_fixture();
    let g=gb_render::scene::GlbAsset::load(&target.glb).unwrap();
    let floor=target.report["groundShift"].as_f64().unwrap()*0.8;
    let samples:Vec<_>=[0.,0.2,0.3,0.5,0.6,0.7,1.].into_iter().map(|t|{
        let j=g.joint_transforms(Some("act"),t).unwrap();
        let pos=|n|sub(j.iter().find(|b|b.name==n).unwrap().position,[0.,floor,0.]);
        let a=pos("wrap_root");let b=pos("wrap_mid");
        // Shorter source direction and missing endpoint evidence; actual
        // planted patch still constrains the combined shared boundary.
        let tip=if t==0.{Value::Null}else{json!({"position":add(a,scale(sub(b,a),0.4))})};
        json!({"time":t,"points":{"base":{"position":a},"mid":tip}})
    }).collect();
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1],
        "rotations":["wrap_root","wrap_mid","wrap_sole","inner_root","inner_mid","inner_sole"],
        "landmarks":{"base":{"bone":"wrap_root","fitPosition":false},"mid":{"bone":"wrap_mid","fitPosition":false}},
        "directions":{"upper":{"from":"base","to":"mid"}},"samples":samples,"contactAnchors":anchors});
    let (v,dir)=invoke(&r,&o,"landmark-direction-grounded-periodic").unwrap();
    assert_eq!(v["candidateWritten"],true,"{v:#}");
    assert_eq!(v["summary"]["observations"],0);
    assert_eq!(v["directionConstraints"]["observations"],6);
    assert_eq!(v["periodicBoundary"]["startDirectionTargets"],0);
    assert_eq!(v["periodicBoundary"]["endDirectionTargets"],1);
    assert_eq!(v["periodicBoundary"]["startContactTargets"],3);
    assert_eq!(v["periodicBoundary"]["endContactTargets"],3);
    assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
    assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],true);
    assert!(v["directionConstraints"]["afterMaxDeg"].as_f64().unwrap()<5.);
    let c=common::read_json(&dir.join("recipe.json"));
    let b=built(&c);
    assert_eq!(b.report["validation"]["errors"],0);
    let a=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    assert_eq!(local_channel(&a,"root","translation"),local_channel(&g,"root","translation"));
    assert_eq!(local_channel(&a,"root","rotation"),local_channel(&g,"root","rotation"));
    let mut peak=0f64;
    for i in 42..=72 {
        let u=i as f64/60.;let (t,shift)=if u>1.{(u-1.,lap)}else{(u,[0.;3])};
        let j=a.joint_transforms(Some("act"),t).unwrap();
        let p=add(sub(j.iter().find(|j|j.name=="socket_wrap_sole").unwrap().position,[0.,floor,0.]),shift);
        let target:V3=serde_json::from_value(anchors["cross_seam"]["positionM"].clone()).unwrap();
        peak=peak.max(len(sub(p,target)));
    }
    println!("direction+grounded periodic actual wrap anchor {peak:.6}m");
    assert!(peak<0.01&&actual_seam(&a,"wrap_root").0<0.0001);
    let floor_measurement=gb_tools::floor_measurements::measure(&a,Some("act")).unwrap();
    assert_floor_measurement(&floor_measurement);
}

/// A single generated appendage on a generic spindle. Mesh-centering the
/// blended proximal seat changes the rest bend of the next joint.
fn generated_hinge_fixture(mount:bool,straight:bool)->Value {
    let mut r=rig();
    r["scale"]["metersPerUnit"]=json!(0.37);
    r["spine"]=json!([
        {"id":"r0","y":0.6,"z":-0.43,"w":0.17,"h":0.18},
        {"id":"r1","y":0.6,"z":0.3,"w":0.17,"h":0.18}
    ]);
    let mut limb=json!({"uid":"lever","role":"arm","mirror":false,"dynamics":false,
        "mount":{"bind":["r0","r1",0.25],"theta":-22,"frame":"world","depth":0.8},
        "segments":if straight {json!([[0.,-0.2,0.],[0.,-0.18,0.],[0.,-0.09,0.]])}
            else{json!([[0.,-0.2,0.07],[0.,-0.18,-0.08],[0.,-0.09,0.08]])},
        "radii":[0.095,0.075,0.045,0.035],"rootBlend":0.05,
        "joints":["upper","middle","lower"],"terminal":"tip"});
    if mount {
        limb["bendLimits"]=json!([[18,68]]);
        // Straight unresolved-axis negative control deliberately has no
        // axis. The motion control explicitly declares its signed axis.
        if !straight {limb["articulation"]=json!({"joints":[{"axis":[1,0,0]},null]});}
    }else{
        limb["articulation"]=json!({"joints":[{"type":"hinge","axis":[1,0,0],"bend":[18,68]},{}]});
    }
    r["limbs"]=json!([limb]);
    r["motion"]["clips"]["act"]["tracks"]=json!({});
    r["motion"]["clips"]["act"]["loop"]=json!(mount&&!straight);
    if mount {
        // Pin the actual mount head through the current supported exact
        // override, in recipe-world units (before the automatic floor lift).
        let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
        let name=&draft.layout.limbs.iter().find(|(_,l)|l.uid=="lever").unwrap().1.bones[0];
        let rest=draft.bone(name).unwrap().rest;
        r["rig"]["pivots"]=json!({name:sub(rest,[0.,draft.ground,0.])});
    }
    r
}

// Independently measure a physical projected angle from actual exported
// joint heads and parent basis, rather than the fitter's resolved reference.
fn glb_bend(g:&gb_render::scene::GlbAsset,names:&[String],clip:Option<&str>,time:f64)->f64 {
    let j=g.joint_transforms(clip,time).unwrap();
    let get=|i|j.iter().find(|x|x.name==names[i]).unwrap();
    let (a,b,c)=(get(0),get(1),get(2));
    let ax=a.basis[0];
    let project=|v:V3|sub(v,scale(ax,dot(v,ax)));
    let u=project(sub(b.position,a.position));let v=project(sub(c.position,b.position));
    dot(ax,cross(u,v)).atan2(dot(u,v)).to_degrees()
}

#[test]
fn generated_hinge_fit_uses_actual_auto_pivot_reference_and_calibrated_mount_loop() {
    for mount in [false,true] {
        let r=generated_hinge_fixture(mount,false);
        let recipe=Recipe::from_value(r.clone()).unwrap();
        let draft=gb_rig::asset::draft(&recipe).unwrap();
        let names=draft.layout.limbs.iter().find(|(_,l)|l.uid=="lever").unwrap().1.bones.clone();
        let at=|i:usize|draft.bone(names[i].as_str()).unwrap().rest;
        let nominal=gb_motion::anim::bend_about([1.,0.,0.],sub(at(1),at(0)),sub(at(2),at(1))).to_degrees();
        let base=built(&r);
        let g=gb_render::scene::GlbAsset::load(&base.glb).unwrap();
        let actual=glb_bend(&g,&names,None,0.);
        let shift=(actual-nominal).abs();
        if mount {assert!(shift<0.001,"mount pivot reference must stay fixed: {nominal} vs {actual}");}
        else {assert!(shift>2.,"automatic pivot fixture must change the rest reference: {nominal} vs {actual}");}
        let mut target=r.clone();
        let keys=json!([[0,5.-actual,0,0],[0.6,82.-actual,0,0],[1.2,5.-actual,0,0]]);
        target["motion"]["clips"]["act"]["tracks"][format!("bone:{}.rotation",names[1])]=
            json!({"keys":keys,"interpolation":"continuous"});
        // The independent known capture intentionally has a wider range
        // than the target rig. Its actual GLB is valid under its own intent;
        // the target still must stop at 18..68 degrees.
        if mount {target["limbs"][0]["bendLimits"]=json!([[0,100]]);}
        else {target["limbs"][0]["articulation"]["joints"][0]["bend"]=json!([0,100]);}
        let b=built(&target);
        let known=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        let floor=b.report["groundShift"].as_f64().unwrap()*0.37;
        let cameras=image_cameras();
        let samples:Vec<_>=[0.,0.3,0.6,0.9,1.2].into_iter().map(|t|{
            let j=known.joint_transforms(Some("act"),t).unwrap();
            let p=sub(j.iter().find(|j|j.name==names[2]).unwrap().position,[0.,floor,0.]);
            if mount {
                let views=cameras.as_object().unwrap().iter().map(|(n,c)|
                    (n.clone(),json!({"tip":{"position":camera_pixels(c,p),"sigmaPx":1.}}))).collect::<serde_json::Map<_,_>>();
                json!({"time":t,"views":views})
            }else{json!({"time":t,"points":{"tip":{"position":p}}})}
        }).collect();
        let mut o=json!({"units":if mount{"pixels"}else{"meters"},"frame":"recipeWorld","clip":"act","interval":[0,1.2],
            "rotations":[names[1]],"landmarks":{"tip":{"bone":names[2]}},"samples":samples,
            "poseWeight":0.,"warmWeight":0.});
        if mount {o["cameras"]=cameras;}
        let (v,dir)=invoke(&r,&o,if mount{"landmark-generated-mount-loop"}else{"landmark-generated-auto-reference"}).unwrap();
        assert_eq!(v["candidateWritten"],true,"{v:#}");
        assert_eq!(v["rigEvaluation"],"assembled");
        assert!(v["draftGroundShiftM"].is_null());
        assert!((v["assembledGroundShiftM"].as_f64().unwrap()-floor).abs()<1e-7);
        let limits=&v["selectedLimitCheck"];
        assert_eq!(limits["withinTolerance"],true);
        assert_eq!(limits["constrainedCheckedCount"],1);
        let row=&limits["byBone"][0];
        assert_eq!(row["source"],"bendLimits");
        assert_eq!(row["declaredBendRangeDegrees"],json!([18.,68.]));
        assert!((row["referenceDegrees"].as_f64().unwrap()-actual).abs()<1e-4);
        let c=common::read_json(&dir.join("recipe.json"));
        let result=built(&c);
        assert_eq!(result.report["validation"]["errors"],0);
        let exported=gb_render::scene::GlbAsset::load(&result.glb).unwrap();
        assert_eq!(exported.glb.json["meshes"].as_array().unwrap().len(),3);
        let mut range=[f64::INFINITY,f64::NEG_INFINITY];
        for i in 0..=144 {
            let t=i as f64/120.;
            let a=glb_bend(&exported,&names,Some("act"),t);
            range[0]=range[0].min(a);range[1]=range[1].max(a);
        }
        assert!(range[0]>=18.-0.05&&range[1]<=68.+0.05,"{range:?}");
        assert!((range[0]-18.).abs()<0.05&&(range[1]-68.).abs()<0.05,"target should press both actual limits: {range:?}");
        let measured:[f64;2]=serde_json::from_value(row["geometricBend"]["sampledRangeDegrees"].clone()).unwrap();
        assert!((measured[0]-range[0]).abs()<1e-4&&(measured[1]-range[1]).abs()<1e-4);
        assert_eq!(row["geometricBend"]["withinTolerance"],true);
        if mount {assert!(actual_seam(&exported,&names[1]).0<0.0001);}
        println!("generated mount={mount}: nominal rest {nominal:.4}°, actual rest {actual:.4}°, exported signed bend [{:.4},{:.4}]°; setup {}ms",range[0],range[1],v["timingMs"]["draftAndRead"]);
        std::fs::write(dir.join("candidate.glb"),&result.glb).unwrap();
    }
}

#[test]
fn declared_bend_without_resolved_axis_refuses_motion_fit_selection() {
    let r=generated_hinge_fixture(true,true);
    let b=built(&r);
    let a=gb_rig::asset::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let names=a.layout.limbs.iter().find(|(_,l)|l.uid=="lever").unwrap().1.bones.clone();
    let g=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    let j=g.joint_transforms(None,0.).unwrap();
    let p=sub(j.iter().find(|j|j.name==names[2]).unwrap().position,[0.,a.ground*0.37,0.]);
    let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0,1.2],
        "rotations":[names[1]],"landmarks":{"tip":{"bone":names[2]}},"samples":[{"time":0.,"points":{"tip":{"position":p}}}]});
    assert_eq!(r["limbs"][0]["bendLimits"],json!([[18,68]]));
    assert!(r["limbs"][0].get("articulation").is_none());
    let e=invoke(&r,&o,"landmark-generated-unresolved-axis").unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"fit.unresolvedRotation");assert_eq!(d.received,Some(json!(names[1])));assert_eq!(d.allowed["resolvedRotationIntent"],true);
}
