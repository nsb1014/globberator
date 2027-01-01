//! Closed-surface volume of the actual exported stretch, judged within
//! the limits of blended skin and the intentional root thickness fade.
//! Internal numerical regression fixtures, not authored workflow examples.
mod common;
use gb_core::{math::*,Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json,Value};
use std::collections::BTreeMap;

fn recipe(curved:bool)->Value{
    let mut r=gb_tools::ops::new_recipe("stretch volume regression","blank").unwrap();
    let ids:Vec<_>=r["spine"].as_array().unwrap().iter().map(|s|s["id"].clone()).collect();
    let chain=if curved {
        [[0.,0.8,0.],[0.,0.8,0.15],[0.03,0.85,0.29],[0.03,0.92,0.42],[0.,0.95,0.56]]
    }else{[[0.,0.8,0.],[0.,0.8,0.15],[0.,0.8,0.30],[0.,0.8,0.45],[0.,0.8,0.60]]};
    let radii=if curved {[0.10,0.087,0.072,0.052,0.038]}else{[0.06;5]};
    let shapes:Vec<_>=(0..4).map(|i|json!({"type":"cone","a":chain[i],"b":chain[i+1],"r":[radii[i],radii[i+1]],"blend":0.01})).collect();
    r["clay"]["voxel"]=json!(0.015);
    r["parts"]=json!([
        {"uid":"nose","part":"prims","surface":"separate","mount":{"bind":[ids[0],ids[1],0.0],"theta":90},
         "params":{"chain":chain,"shapes":shapes}},
        {"uid":"wart","part":"prims","surface":"separate","orient":"surface","inset":-0.05,"mirror":true,
         "mount":{"bind":[ids[0],ids[1],0.5],"theta":40},
         "params":{"chain":[[0,0,0],[0,0.1,0],[0,0.2,0]],
             "shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.2,0],"r":[0.05,0.05]}]}}
    ]);
    let bones=json!(["nose","nose_1","nose_2","nose_3"]);
    let clip=|n:&str,bend:bool|{let mut tracks=json!({(format!("shape:{n}")):[[0,0],[0.5,0.5],[1,1],[1.5,0.5],[2,0]]});
        if bend {tracks["bone:nose_1.rotation"]=json!([[0,0,0,0],[0.5,25,0,0],[1,50,0,0],[1.5,25,0,0],[2,0,0,0]]);}
        json!({"from":"rest","length":2,"loop":false,"ground":false,"tracks":tracks})
    };
    if curved{
        r["shapes"]=json!({"out":{"stretch":{"bones":bones,"by":2.0}},"in":{"stretch":{"bones":bones,"by":0.5}}});
        r["motion"]=json!({"fps":30,"include":["grow","contract","bend"],"clips":{"grow":clip("out",false),"contract":clip("in",false),"bend":clip("out",true)}});
        common::intent(&mut r,"nose_1",json!({"type":"hinge","axis":[1,0,0],"min":0,"max":50}));
    } else {
        r["shapes"]=json!({"short":{"stretch":{"bones":bones,"by":0.4}}});
        r["motion"]=json!({"fps":30,"include":["shorten"],"clips":{"shorten":clip("short",false)}});
    }
    r
}

struct Export { glb:GlbAsset, nose_edges:Vec<(String,String)> }
fn build(r:Value)->Export{
    let mut r=Recipe::from_value(r).unwrap();
    let rest=gb_rig::assemble(&r,&Default::default()).unwrap();
    let mut edges=vec![];
    for bone in &rest.bones {
        if let Some(parent)=bone.parent.map(|p|&rest.bones[p]) {
            if bone.name.starts_with("nose")&&parent.name.starts_with("nose")&&len(sub(bone.rest,parent.rest))>1e-6{
                edges.push((parent.name.clone(),bone.name.clone()));
            }
        }
    }
    // Translation is explicitly allowed, not inferred from an animation.
    // Use a symmetric recipe-unit box around both possible full-pull
    // components, including bent joints with a non-world constraint frame.
    let mut bounds=BTreeMap::<String,f64>::new();
    for shape in &rest.layout.shapes {
        if let Some(s)=&shape.stretch{
            for (b,by) in gb_rig::stretch::pulls(&rest.bones,s).unwrap(){
                let bound=2.0*len(by)+0.01;
                bounds.entry(rest.bones[b].name.clone()).and_modify(|v|*v=v.max(bound)).or_insert(bound);
            }
        }
    }
    for (name,bound) in bounds{common::intent(&mut r.0,&name,json!({"translation":[[-bound,bound],[-bound,bound],[-bound,bound]]}));}
    let b=gb_tools::build_asset(&r,&gb_tools::BuildOptions{triangles:vec![20000,8000,3000],texture:128,ao_rays:4,..Default::default()}).unwrap();
    assert_eq!(b.report["validation"]["errors"],0,"{}",b.report);
    let glb=GlbAsset::load(&b.glb).unwrap();
    assert_eq!(glb.mesh_nodes().len(),3);
    assert!(!edges.is_empty());
    Export{glb,nose_edges:edges}
}

/// Sum oriented tetrahedra about a point of the actual closed component.
/// Weld UV duplicates by their *rest* coordinates; open cuts or mixed
/// ownership are rejected instead of silently being counted as a volume.
fn volume(g:&GlbAsset,lod:usize,name:&str,clip:Option<&str>,time:f64)->f64{
    let rest=g.render_scene(lod,None,0.,false).unwrap();
    let posed=g.render_scene(lod,clip,time,false).unwrap();
    let parts=g.review_mesh_parts(lod).unwrap();
    let j=&g.glb.json;
    let id=(name!="*").then(||j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|v|v==name).unwrap() as f64);
    let mut weld=BTreeMap::<[i64;3],usize>::new();
    let mut edges=BTreeMap::<(usize,usize),(usize,i32)>::new();
    let mut sum=0.;let mut origin=None;let mut faces=0;
    assert_eq!(parts.len(),rest.meshes.len());
    for (((node,pi,_),a),b) in parts.into_iter().zip(rest.meshes).zip(posed.meshes){
        assert_eq!(a.indices,b.indices);
        let mesh=j["nodes"][node]["mesh"].as_u64().unwrap() as usize;
        let p=&j["meshes"][mesh]["primitives"][pi];
        let (own,width)=g.glb.read(p["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap();
        assert_eq!(width,1);
        let at=|positions:&[f32],v:u32|[0,1,2].map(|k|positions[3*v as usize+k] as f64);
        assert_eq!(own.len()*3,a.positions.len());
        for t in a.indices.chunks_exact(3){
            if id.is_some_and(|id|!t.iter().all(|&v|own[v as usize]==id)){continue;}
            let v=[t[0],t[1],t[2]];
            let p=v.map(|v|at(&b.positions,v));
            let o=*origin.get_or_insert(p[0]);
            let ids=v.map(|v|{
                let key=at(&a.positions,v).map(|x|(x*1e7).round() as i64);
                let n=weld.len();*weld.entry(key).or_insert(n)
            });
            if ids[0]==ids[1]||ids[0]==ids[2]||ids[1]==ids[2]{continue;}
            for (x,y) in [(ids[0],ids[1]),(ids[1],ids[2]),(ids[2],ids[0])]{
                let row=edges.entry((x.min(y),x.max(y))).or_default();row.0+=1;row.1+=if x<y{1}else{-1};
            }
            sum+=dot(sub(p[0],o),cross(sub(p[1],o),sub(p[2],o)))/6.0;faces+=1;
        }
    }
    assert!(faces>20,"no closed region {name} at LOD {lod}");
    let open=edges.values().filter(|&&(n,orient)|n!=2||orient!=0).count();
    assert_eq!(open,0,"{name}, LOD {lod}: {open} unmatched/invalid welded edges; cannot infer a volume");
    assert!(sum.is_finite()&&sum.abs()>1e-10,"{name} {lod}: {sum}");
    sum.abs()
}

fn length(b:&Export,clip:Option<&str>,time:f64)->f64{
    let joints:BTreeMap<String,V3>=b.glb.joint_positions(clip,time).unwrap().into_iter().collect();
    b.nose_edges.iter().map(|(a,z)|len(sub(joints[a],joints[z]))).sum()
}

#[test]
fn measured_closed_skin_volume_and_joint_arc_across_stretch_and_retract(){
    for curved in [false,true]{
        let b=build(recipe(curved));let rest_length=length(&b,None,0.);
        let clips=if curved{vec![("grow",2.),("contract",0.5),("bend",2.)]}else{vec![("shorten",0.4)]};
        for lod in 0..3 {
            let rest=volume(&b.glb,lod,"nose",None,0.);
            for &(clip,by) in &clips {
                for (time,w) in [(0.,0.),(0.5,0.5),(1.,1.),(1.5,0.5),(2.,0.)]{
                    let ratio=volume(&b.glb,lod,"nose",Some(clip),time)/rest;
                    let arc=length(&b,Some(clip),time)/rest_length;
                    let expected=1.0+w*(by-1.0);
                    println!("{clip} LOD{lod} t={time:.1}: volume/rest={ratio:.4}, joint arc/rest={arc:.4} (target {expected:.4})");
                    assert!((arc-expected).abs()<0.02,"{clip} t={time}: {arc} vs {expected}");
                    if w==0.0 {assert!((ratio-1.).abs()<0.005,"return to rest {clip} LOD {lod}: {ratio}");}
                    else {
                        // Reviewer observed up to 29% residual volume in the
                        // previous taper and 10–13% with shortening. The
                        // fade is retained, so the acceptance here is a
                        // bounded measured residual (not perfect volume).
                        // Lower LOD and flexing skin get additional slack.
                        let tolerance=if curved{0.35}else{0.20};
                        assert!((ratio-1.).abs()<tolerance,"{clip} LOD{lod} t={time}: {ratio}");
                    }
                }
            }
        }
    }
}

#[test]
fn attached_branch_keeps_its_closed_volume_when_its_host_stretches(){
    let mut r=recipe(false);r["shapes"]=json!({});
    let rest=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let trunk:Vec<_>=rest.bones.iter().filter(|b|b.parent.is_some()&&!["nose","wart","socket"].iter().any(|n|b.name.starts_with(n))).map(|b|b.name.clone()).collect();
    r["shapes"]=json!({"host":{"stretch":{"bones":trunk,"by":1.3}}});
    r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{"from":"rest","length":2,"loop":false,"ground":false,"tracks":{"shape:host":[[0,0],[0.5,0.5],[1,1],[1.5,0.5],[2,0]]}}}});
    let b=build(r);
    for side in ["wart_L","wart_R"] {
        let bind:BTreeMap<String,V3>=b.glb.joint_positions(None,0.).unwrap().into_iter().collect();
        let end:BTreeMap<String,V3>=b.glb.joint_positions(Some("act"),1.).unwrap().into_iter().collect();
        assert!(len(sub(end[side],bind[side]))>0.002,"{side} was not carried");
        for lod in 0..3{
            let rest=volume(&b.glb,lod,side,None,0.);
            for t in [0.,0.5,1.,1.5,2.]{
                let ratio=volume(&b.glb,lod,side,Some("act"),t)/rest;
                println!("carried {side} LOD{lod} t={t}: volume/rest={ratio:.4}");
                assert!((ratio-1.).abs()<0.10,"{side} LOD{lod} t={t}: {ratio}");
            }
        }
    }
}


/// Query the actual CLI replies, not a direct call to the estimator. The
/// exported dense file is a normal GLB with posed skin; the earlier tests
/// independently cover differences among decimated LODs.
fn reported_export(r:&Value,tag:&str,show_try:bool)->(GlbAsset,Value){
    let d=common::scratch(tag);
    let src=d.join("recipe.json");common::write_json(&src,r);
    let build=common::cli(&["build",src.to_str().unwrap(),"--dense","--out",d.join("build").to_str().unwrap()]).unwrap();
    let rows=build["stretchVolumes"].as_array().expect("build reply must contain stretchVolumes");
    assert_eq!(rows.len(),1,"{build}");
    let row=rows[0].clone();
    assert_eq!(row["shape"],r["shapes"].as_object().unwrap().keys().next().unwrap().as_str());
    assert_eq!(row["source"],"assembledMeshAffectedVolumeEstimate");
    assert_eq!(row["clips"],json!(["act"]));
    if show_try{
        let preview=common::cli(&["try",src.to_str().unwrap(),"--clip","act","--fine","--frames","2","--views","side","--size","160x120","--out",d.join("try").to_str().unwrap()]).unwrap();
        let p=&preview["stretchVolumes"][0];
        assert_eq!(p["shape"],row["shape"]);assert_eq!(p["source"],row["source"]);assert_eq!(p["clips"],row["clips"]);
        for key in ["halfRatio","fullRatio"]{
            assert!((p[key].as_f64().unwrap()-row[key].as_f64().unwrap()).abs()<0.06,"{p} {row}");
        }
    }
    let glb=GlbAsset::load(&std::fs::read(build["glb"].as_str().unwrap()).unwrap()).unwrap();
    std::fs::remove_dir_all(d).unwrap();
    (glb,row)
}

fn report_recipe(mut r:Value,bones:Vec<String>,by:f64,v:f64)->Value{
    r["shapes"]=json!({"measure":{"stretch":{"bones":bones,"by":by,"volume":v}}});
    r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{"from":"rest","length":2,"loop":false,"ground":false,
        "tracks":{"shape:measure":[[0,0],[0.5,0.5],[1,1],[1.5,0.5],[2,0]]}}}});
    r["expectations"]["clips"]=json!(["act"]);
    let rest=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    for (b,by) in gb_rig::stretch::pulls(&rest.bones,rest.layout.shapes[0].stretch.as_ref().unwrap()).unwrap(){
        let n=2.*len(by)+0.01;
        common::intent(&mut r,&rest.bones[b].name,json!({"translation":[[-n,n],[-n,n],[-n,n]]}));
    }
    r
}

#[test]
fn replies_measure_a_separate_closed_stretched_part(){
    let r=report_recipe(recipe(false),["nose","nose_1","nose_2","nose_3"].map(str::to_owned).to_vec(),0.4,1.);
    let (g,row)=reported_export(&r,"stretch-volume-report-separate",true);
    let rest=volume(&g,0,"nose",None,0.);
    assert_eq!(row["volume"],1.0); assert_eq!(row["by"],0.4);
    for (t,key) in [(0.5,"halfRatio"),(1.,"fullRatio")] {
        let actual=volume(&g,0,"nose",Some("act"),t)/rest;
        let estimated=row[key].as_f64().unwrap();
        println!("separate {key}: reported {estimated:.4}, actual closed exported part {actual:.4}");
        assert!((estimated-actual).abs()<=0.06,"{row}: {actual}");
    }
}

#[path="common/bodies.rs"]
mod bodies;
#[test]
fn replies_measure_stretch_joined_to_a_closed_body(){
    // A tail fused into the trunk. A triangle cut at its region boundary
    // would not be watertight. Instead measure the entire closed exported
    // surface, and derive the affected rest volume from a second exported
    // axial-only stretch. This removes the unstretched trunk contribution,
    // using actual vertices rather than the production estimator.
    let mut r=bodies::walker("joined tail volume regression");
    r["parts"]=json!([]);
    // Without legs there are no withers to scale by.
    r["scale"]["measure"]=json!("length");
    r["limbs"].as_array_mut().unwrap().retain(|p|p["uid"]=="tail");
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":2,"loop":false,"ground":false,"tracks":{}}}});
    r["expectations"]["clips"]=json!(["act"]);
    let rest=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let bones:Vec<_>=rest.bones.iter().filter(|b|b.name.starts_with("tail")&&!b.leaf).map(|b|b.name.clone()).collect();
    assert!(!bones.is_empty());
    let (g,row)=reported_export(&report_recipe(r.clone(),bones.clone(),2.,1.),"stretch-volume-report-joined",true);
    let (axial,_)=reported_export(&report_recipe(r,bones,2.,0.),"stretch-volume-report-joined-axial",false);
    let rest=volume(&g,0,"*",None,0.);
    let axial_rest=volume(&axial,0,"*",None,0.);
    assert!((rest-axial_rest).abs()/rest<1e-6,"unequal exported bind geometry");
    let affected=volume(&axial,0,"*",Some("act"),1.)-axial_rest;
    assert!(affected>0.&&affected<rest,"actual affected volume {affected}; whole rest {rest}");
    for (t,key) in [(0.5,"halfRatio"),(1.,"fullRatio")]{
        let actual=1.+(volume(&g,0,"*",Some("act"),t)-rest)/affected;
        let estimated=row[key].as_f64().unwrap();
        println!("joined {key}: reported {estimated:.4}, actual equivalent affected exported volume {actual:.4}");
        assert!((estimated-actual).abs()<=0.06,"{row}: {actual}");
    }
}
