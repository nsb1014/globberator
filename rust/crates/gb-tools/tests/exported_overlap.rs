//! Ordinary overlap uses the shipped skin, not the nearest unrelated ray exit.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use gb_core::math::*;
use gb_render::scene::GlbAsset;
use serde_json::{json,Value};
use std::path::Path;

fn check(d: &Path, name: &str, r: &Value, fresh: bool) -> Value {
    let p=d.join("recipe.json"); write_json(&p,r);
    let out=d.join(name);
    let mut args=vec!["check",p.to_str().unwrap(),"--only","overlap","--lods","6000,2500,1200",
        "--texture","128","--ao-rays","4","--out",out.to_str().unwrap()];
    if fresh { args.push("--fresh"); }
    cli(&args).unwrap()
}
fn file(r:&Value)->GlbAsset {
    GlbAsset::load(&std::fs::read(r["glb"].as_str().unwrap()).unwrap()).unwrap()
}
fn flags<'a>(r:&'a Value, clip:&str)->Vec<&'a Value> {
    r["flags"].as_array().unwrap().iter().filter(|f| f["source"]=="clipping" && f["clip"]==clip).collect()
}
fn region(glb:&GlbAsset, lod:usize, name:&str, clip:Option<&str>, t:f64)->Vec<[V3;3]> {
    let j=&glb.glb.json;
    let id=j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|r|r==name).unwrap() as u32;
    let mesh=j["nodes"][glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
    let own:Vec<_>=j["meshes"][mesh]["primitives"].as_array().unwrap().iter().flat_map(|p|
        glb.glb.read(p["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0).collect();
    // Kept plates are separate primitives, not just the first clay surface.
    let (mut positions,mut indices)=(Vec::new(),Vec::new());
    for m in glb.scene(lod,clip,t,false).unwrap().meshes {
        let offset=(positions.len()/3) as u32;
        positions.extend(m.positions);
        indices.extend(m.indices.into_iter().map(|v|v+offset));
    }
    assert_eq!(positions.len()/3,own.len());
    let triangles:Vec<_>=indices.chunks_exact(3).filter(|c| c.iter().filter(|v|own[**v as usize] as u32==id).count()>=2)
        .map(|c|[0,1,2].map(|k|[0,1,2].map(|a|positions[3*c[k] as usize+a] as f64))).collect();
    assert!(!triangles.is_empty(),"missing actual region {name}");
    triangles
}
fn crossing(a:&[[V3;3]],b:&[[V3;3]])->usize {
    a.iter().flat_map(|x|b.iter().filter(move |y|gb_core::bvh::cuts(x,y))).count()
}
fn clip(bone:&str, angle:[f64;3])->Value {
    json!({"from":"rest","length":1,"loop":false,"ground":false,
        "tracks":{(format!("bone:{bone}.rotation")):[[0.,0.,0.,0.],[0.5,angle[0],angle[1],angle[2]],[1.,angle[0],angle[1],angle[2]]]}})
}
fn walker()->Value {
    let mut r=bodies::walker("exported overlap");
    r["motion"]=json!({"fps":30,"include":["crossed","quiet"],"clips":{
        "crossed":clip("fore_upper_R",[60.,0.,40.]),"quiet":clip("hind_upper_R",[-10.,0.,0.])}});
    r["expectations"]["clips"]=json!(["crossed","quiet"]);r
}
#[test]
fn crossed_foreleg_warns_about_the_actual_body_hit_and_reuses_the_other_clip() {
    let unique=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let d=unique.path();
    let mut r=walker();
    // Cache lives in the current project. A private, unique export identity
    // avoids a prior failed test run pre-populating this edit's exact result.
    r["name"]=json!(format!("exported overlap {}",d.file_name().unwrap().to_string_lossy()));
    let first=check(&d,"first",&r,true);
    let f=flags(&first,"crossed");
    assert_eq!(f.iter().filter(|f|f["severity"]=="warning").count(),1,"{f:?}");
    let hit=f.iter().find(|f|f["severity"]=="warning").unwrap();
    assert_eq!(hit["between"],json!(["body","fore_R"]));
    assert!(hit["depthOfHeight"].as_f64().unwrap()>=0.05);
    assert!(!f.iter().any(|f|f["between"]==json!(["fore_L","fore_R"])));
    assert!(flags(&first,"quiet").is_empty());
    for field in ["witnesses","places","out","mesh","metric","group","crosses"] {
        assert!(hit.get(field).is_none(),"printed findings do not duplicate {field}");
    }
    assert!(hit.as_object().unwrap().values().all(|v| !v.is_null()));
    assert!(hit["look"].as_str().unwrap().contains("body and fore_R overlap"));
    assert!(hit["look"].as_str().unwrap().contains("LOD0"));
    let printed=&first["diagnostics"]["clipping"]["clips"]["crossed"]["exportedReview"]["coverage"][0];
    assert_eq!(printed["moments"],31);
    assert!(printed.get("times").is_none() && printed.get("unmeasuredPairs").is_none());
    let saved=common::read_json(Path::new(first["report"].as_str().unwrap()));
    let full=flags(&saved,"crossed")[0];
    for field in ["witnesses","places","out","mesh","metric","group","crosses"] {
        assert!(full.get(field).is_some(),"saved findings preserve {field}");
    }
    assert_eq!(full["metric"],"exported touch maximum");
    let witnesses=full["witnesses"].as_array().unwrap();
    assert_eq!(witnesses.len(),3,"same fault at all three exported levels");
    let glb=file(&first);
    for lod in 0..3 {
        let a=region(&glb,lod,"fore_L",Some("crossed"),0.533333333);
        let b=region(&glb,lod,"fore_R",Some("crossed"),0.533333333);
        let body=region(&glb,lod,"body",Some("crossed"),0.5);
        let fore=region(&glb,lod,"fore_R",Some("crossed"),0.5);
        assert_eq!(crossing(&a,&b),0,"the two actual forelegs do not cross");
        assert!(crossing(&body,&fore)>10,"the right foreleg crosses the actual body");
    }
    let cov=&saved["reviewCoverage"]["clips"];
    let c=cov.as_array().unwrap().iter().find(|c|c["clip"]=="crossed").unwrap();
    assert_eq!(c["overlapLevels"][0]["times"].as_array().unwrap().len(),31);
    assert_eq!(printed["unmeasuredPairCount"],c["overlapLevels"][0]["unmeasuredPairs"].as_array().unwrap().len());
    assert_eq!(c["overlapLevels"][1]["times"].as_array().unwrap().len(),1);
    assert_eq!(c["overlapLevels"][2]["times"].as_array().unwrap().len(),1);
    // An edit that changes the size of the actual first animation cannot
    // invalidate an unchanged second animation just by shifting accessors.
    r["motion"]["clips"]["crossed"]["length"]=json!(1.5);
    let next=check(&d,"next",&r,false);
    assert_eq!(next["checks"]["overlap"]["reused"],"1 of 2","{next}");
    // A contact meant in one clip also must not invalidate the other.
    r["motion"]["touches"]=json!([{"between":["body","fore_R"],"as":"press","depth":0.5,"clips":["crossed"]}]);
    let meant=check(&d,"meant",&r,false);
    assert_eq!(meant["checks"]["overlap"]["reused"],"1 of 2","{meant}");
    assert!(flags(&meant,"crossed").is_empty(),"declared depth exceeds the actual hit");
    let quiet=json!({"between":["body","hind_R"],"as":"press","depth":0.5,"clips":["quiet"]});
    // Appending an unrelated row does not shift the crossed row or its path.
    r["motion"]["touches"].as_array_mut().unwrap().push(quiet.clone());
    let appended=check(&d,"appended",&r,false);
    assert_eq!(appended["checks"]["overlap"]["reused"],"1 of 2","{appended}");
    // Inserting the same row before it changes the crossed row's index and
    // may change a saved source path, so both clips must remeasure.
    r["motion"]["touches"].as_array_mut().unwrap().insert(0,quiet);
    let inserted=check(&d,"inserted",&r,false);
    assert!(inserted["checks"]["overlap"]["reused"].is_null(),"{inserted}");
    assert!(flags(&inserted,"crossed").is_empty());

}

#[test]
fn easing_an_exported_overlap_keeps_the_same_finding_in_against() {
    let unique=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let d=unique.path();
    let mut r=walker();
    r["name"]=json!(format!("overlap delta {}",d.file_name().unwrap().to_string_lossy()));
    let recipe=d.join("recipe.json");
    let run=|name:&str, r:&Value, before:Option<&Path>| {
        write_json(&recipe,r);
        let out=d.join(name);
        let mut args=vec!["check",recipe.to_str().unwrap(),"--lods","6000,2500,1200",
            "--texture","128","--ao-rays","4","--out",out.to_str().unwrap(),"--fresh"];
        if let Some(p)=before { args.extend(["--against",p.to_str().unwrap()]); }
        cli(&args).unwrap()
    };
    r["motion"]["clips"]["crossed"]=clip("fore_upper_R",[48.,0.,28.]);
    let old=run("old",&r,None);
    let old_path=Path::new(old["report"].as_str().unwrap());
    let old_full=common::read_json(old_path);
    assert_eq!(old_full["gates"]["complete"],true);
    let before=flags(&old_full,"crossed").into_iter().find(|f|f["severity"]=="warning").unwrap();
    r["motion"]["clips"]["crossed"]=clip("fore_upper_R",[46.,0.,26.]);
    let eased=run("eased",&r,Some(old_path));
    let new_full=common::read_json(Path::new(eased["report"].as_str().unwrap()));
    let after=flags(&new_full,"crossed").into_iter().find(|f|f["severity"]=="warning").unwrap();
    assert_eq!(before["group"],after["group"]);
    assert_ne!((&before["bone"],&before["into"]),(&after["bone"],&after["into"]),
        "the deepest witness moves to a different bone identity");
    let changes=&eased["changes"]["flags"];
    assert!(changes["new"].as_array().unwrap().iter().all(|f| f["source"]!="clipping" || f["clip"]!="crossed"),"{changes}");
    assert!(changes["cleared"].as_array().unwrap().iter().all(|f|f!=&before["look"]),"{changes}");
    assert!(changes["unchanged"].as_u64().unwrap()>0,"{changes}");
}


#[test]
fn an_excluded_ground_clip_and_an_omitted_airborne_overlap_are_not_false_failures_or_repairs() {
    let unique=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let d=unique.path();
    let mut r=walker();
    r["name"]=json!(format!("subset review {}",d.file_name().unwrap().to_string_lossy()));
    r["motion"]["clips"]["spare"]=r["motion"]["clips"]["quiet"].clone();
    r["motion"]["clips"]["spare"]["ground"]=json!(true);
    // The spare grounded clip is explicitly outside this version; only
    // quiet is expected. Crossed is airborne and has a real body overlap.
    r["expectations"]["clips"]=json!(["quiet"]);
    let recipe=d.join("recipe.json");
    write_json(&recipe,&r);
    let run=|name:&str, more:&[&str]| {
        let out=d.join(name);
        let args=[&["check",recipe.to_str().unwrap(),"--lods","6000,2500,1200","--texture","128","--ao-rays","4","--out",out.to_str().unwrap()][..],more].concat();
        cli(&args).unwrap()
    };
    let all=run("full",&[]);
    assert_eq!(all["pass"],true,"{}",all["checks"]);
    assert!(all["notRun"].as_array().unwrap().iter().all(|row|row["detail"]!="spare"),"{}",all["notRun"]);
    assert!(flags(&all,"crossed").iter().any(|f|f["severity"]=="warning"),"actual exported airborne overlap");
    let faults:Vec<_>=all["flags"].as_array().unwrap().iter().filter(|f|f["clip"]=="crossed").collect();
    assert!(faults.iter().any(|f|f["source"]=="deformation"),"airborne strain also measured");
    let subset=run("subset",&["--clips","quiet","--against",all["report"].as_str().unwrap()]);
    assert_eq!(subset["pass"],true,"{subset}");
    assert_eq!(subset["changes"]["clips"],json!({"removed":["crossed"]}));
    assert!(subset["changes"]["notCompared"].is_null());
    assert!(subset["changes"]["untestedIntent"].is_null(),"no grounded/hold declarations on the omitted airborne clip");
    assert!(subset["changes"]["flags"]["cleared"].as_array().unwrap().iter().all(|f|faults.iter().all(|old|f!=&old["look"])),"{}",subset["changes"]);
}


fn thin_plate()->Value {
    // Closed, independently kept mesh, wide and thin. Plenty of corners
    // along the sliding direction so new skin can enter an existing contact.
    let (n,k)=(32usize,16usize);
    let mut v=vec![[0.,0.018,0.]];
    for j in 1..k { for i in 0..n {
        let th=std::f64::consts::PI*j as f64/k as f64;
        let ph=std::f64::consts::TAU*i as f64/n as f64;
        v.push([0.16*th.sin()*ph.cos(),0.018*th.cos(),0.20*th.sin()*ph.sin()]);
    } }
    v.push([0.,-0.018,0.]);let mut t=vec![];
    for i in 0..n {t.push([0,1+i,1+(i+1)%n]);}
    for j in 0..k-2 { for i in 0..n {
        let a=1+j*n+i; let b=1+j*n+(i+1)%n;
        t.extend([[a,a+n,b+n],[a,b+n,b]]);
    }}
    for i in 0..n {t.push([v.len()-1,1+(k-2)*n+(i+1)%n,1+(k-2)*n+i]);}
    for f in &mut t {
        let [a,b,c]=f.map(|i|v[i]);
        if dot(cross(sub(b,a),sub(c,a)),a)<0. {f.swap(1,2);}
    }
    gb_parts::mesh_shape::MeshShape{verts:v,tris:t.into_iter().map(|f|f.map(|i|i as u32)).collect()}.to_json()
}
fn plates()->Value {
    let mut r=gb_tools::ops::new_recipe("sliding plates","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1});
    r["clay"]["voxel"]=json!(0.025);
    let shape=json!({"type":"mesh","keep":true,"mesh":thin_plate()});
    r["parts"]=json!([("plate_a",0.34,-0.20),("plate_b",0.35,0.08),("plate_c",0.34,0.36)].map(|(uid,y,z)|json!({
        "uid":uid,"part":"prims","surface":"separate","orient":"native","mount":{"bind":["r0","r1",0.5]},
        "params":{"offset":[0,y,z],"shapes":[shape.clone()]}
    })));
    r["rig"]["constraints"]=json!({"plate_a":{"translation":[[0,0],[0,0],[0,0.15]]}});
    let slide=|z:f64|json!({"from":"rest","length":1,"loop":false,"ground":false,
        "tracks":{"bone:plate_a.translation":[[0.,0.,0.,0.],[0.5,0.,0.,z],[1.,0.,0.,z]]}});
    r["motion"]=json!({"fps":30,"include":["still","slide"],"clips":{"still":slide(0.),"slide":slide(0.15)}});
    r
}
#[test]
fn a_still_rest_overlap_is_ignored_but_new_skin_sliding_into_it_warns() {
    let d=scratch("exported-overlap-plates");
    let r=check(&d,"plates",&plates(),true);
    let glb=file(&r);
    let overlap=|clip,t| {
        let a=region(&glb,0,"plate_a",clip,t);
        let b=region(&glb,0,"plate_b",clip,t);
        let bounds=|p:&[[V3;3]]|p.iter().flatten().fold([f64::INFINITY,f64::NEG_INFINITY],
            |[lo,hi],q|[lo.min(q[2]),hi.max(q[2])]);
        let (a,b)=(bounds(&a),bounds(&b));
        a[1].min(b[1])-a[0].max(b[0])
    };
    let rest=overlap(None,0.);
    let still=overlap(Some("still"),0.5);
    let moved=overlap(Some("slide"),1.);
    assert!(rest>0.06 && (rest-still).abs()<1e-5 && moved-rest>0.12,"{rest} {still} {moved}");
    assert!(flags(&r,"still").is_empty(),"still independent intersections must not become clip findings");
    assert!(flags(&r,"slide").iter().any(|f|f["between"]==json!(["plate_a","plate_b"])&&f["severity"]=="warning"),"{r}");
}
#[test]
fn declared_press_changes_only_the_finding_not_the_export() {
    let d=scratch("exported-overlap-press");
    let mut recipe=common::seal();
    let old=check(&d,"old",&recipe,true);
    let peak=flags(&old,"press").into_iter().find(|f|f["between"]==json!(["body","fin_L"])).unwrap();
    let deep=peak["depth"].as_f64().unwrap();
    let glb=file(&old); let unit=glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    assert!(deep>0.02);
    for (name,fraction) in [("within",2.),("beyond",0.1)] {
        recipe["motion"]["touches"]=json!([{"between":["body","fin_L"],"as":"press","depth":fraction*deep/unit,"clips":["press"]}]);
        let now=check(&d,name,&recipe,true);
        // No geometry or animation changes, only the source provenance.
        assert!(file(&now).glb.bin==glb.glb.bin);
        let rows:Vec<_>=flags(&now,"press").into_iter().filter(|f|f["between"]==json!(["body","fin_L"])).collect();
        if name=="within" { assert!(rows.is_empty(),"{rows:?}"); }
        else { assert!(rows.iter().any(|f|f["severity"]=="warning" && f["beyondTouchM"].as_f64().is_some_and(|v|v>0.)), "{rows:?}"); }
    }
}

#[test]
fn a_firm_skin_hold_uses_the_same_rest_intent_as_touch() {
    let d=scratch("exported-overlap-hold");
    // Same still-flank contact producer used by the grip/dent regressions.
    let mut recipe=common::seal();
    recipe["limbs"][0]["articulation"]["joints"]=json!([
        {"type":"swing","axis":[1,0,-0.5],"up":[0,1,0],"cone":120,"twist":[-60,60]},
        {"type":"swing","axis":[1,0,-1],"up":[0,1,0],"cone":100,"twist":[-60,60]}]);
    recipe["motion"]["clips"]["press"]["tracks"]=json!({"bone:chest.rotation":[[0,0,0,0],[1,0,12,0],[2,0,0,0]]});
    recipe["motion"]["clips"]["press"]["ops"]=json!([
        {"id":"h","op":"hold","limb":"fin_L","to":"skin:body","at":[0.26,0.17,-0.1],"start":0.6,"end":1.4,"ramp":0.2}]);
    let report=check(&d,"hold",&recipe,true);
    let path=d.join("recipe.json");
    let touch=cli(&["motion","touch",report["glb"].as_str().unwrap(),"--recipe",path.to_str().unwrap(),
        "--between","body,fin_L","--clips","press","--from","0.8","--to","1.2"]).unwrap();
    let worst=&touch["pairs"][0]["worst"];
    assert_eq!(worst["meant"]["as"],"rest","firm whole-limb hold on actual exported skin: {touch}");
    let saved=common::read_json(Path::new(report["report"].as_str().unwrap()));
    let rows:Vec<_>=flags(&saved,"press").into_iter().filter(|f| f["between"]==json!(["body","fin_L"])).collect();
    // Missing a grip is not itself a clipping finding. Where newly buried
    // skin exceeds the firm hold's zero-depth limit, retain that witness.
    assert_eq!(worst["wrong"],"goes in","the actual held fin penetrates here");
    assert!(touch["pairs"][0]["atRestM"].is_null() && worst["depthM"].as_f64().unwrap()>0.003);
    assert!(rows.iter().any(|f| f["touchLimitM"]==0.0 && f["severity"]=="warning"
        && (0.8-1e-6..=1.2+1e-6).contains(&f["peakTime"].as_f64().unwrap())), "{rows:?}");
    for row in rows {
        assert!(!row.get("wrong").is_some_and(|w|w=="does not touch"));
    }
}
