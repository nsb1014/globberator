mod common;
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};

fn rig() -> Value {
    let mut r=gb_tools::ops::new_recipe("branched_fit","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});
    r["clay"]["voxel"]=json!(0.018);
    r["skeleton"]=json!({"joints":[
        {"id":"a","parent":"chest","at":[0.18,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"a_tip","parent":"a","at":[0.17,-0.08,0.04]},
        {"id":"b","parent":"chest","at":[-0.14,0.03,0.07],"constraint":{"type":"hinge","axis":[1,0,0],"min":-25,"max":40}},
        {"id":"b_tip","parent":"b","at":[-0.07,-0.2,0.1]},
        {"id":"tag","parent":"pelvis","at":[0.07,0.04,-0.08]}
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
    assert_eq!(v["selectedLimitCheck"]["withinTolerance"],true);
    assert_eq!(common::read_json(&out.join("recipe.json"))["skeleton"],r["skeleton"]);
    assert!(v["observations"][0]["landmarks"][0]["observed"]==false);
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
        assert!(e.to_string().contains("motion fit"),"{tag}: {e:#}");
    }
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
    r["skeleton"]["joints"][0].as_object_mut().unwrap().remove("constraint");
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
fn inactive_default_tail_is_allowed_but_active_one_shot_dynamics_are_named() {
    let mut r=rig();
    r["limbs"]=json!([{"uid":"tail","generator":"chain","role":"tail","mirror":false,
        "mount":{"bind":["r0","r1",0.05],"theta":90},
        "segments":[[0.0,0.0,-0.15],[0.0,0.0,-0.15],[0.0,0.0,-0.15]],"radii":[0.05,0.05,0.04,0.03]}]);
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
    let e=invoke(&on,&o,"landmark-active-tail").unwrap_err().to_string();
    assert!(e.contains("one-shot") && e.contains("tail") && e.contains("dynamics:false"),"{e}");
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
