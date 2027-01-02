//! Selected overlap views use the shipped skin, not an unrelated dense ray.
//! Aggregate flags, severity, cache reuse and against-delta rules are retired;
//! raw measurements are requested at an actual clip time and LOD.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use gb_core::math::*;
use gb_render::scene::GlbAsset;
use serde_json::{json,Value};
use std::path::Path;

fn build(d:&Path,name:&str,r:&Value,extra:&[&str])->Value {
    let p=d.join("recipe.json");write_json(&p,r);let out=d.join(name);
    let mut args=vec!["build",p.to_str().unwrap(),"--lods","6000,2500,1200","--texture","128",
        "--ao-rays","4","--out",out.to_str().unwrap()];
    args.extend_from_slice(extra);let v=cli(&args).unwrap();
    assert!(v.get("pass").is_none()&&v.get("checks").is_none(),"{v}");v
}
fn file(r:&Value)->GlbAsset {
    GlbAsset::load(&std::fs::read(r["glb"].as_str().unwrap()).unwrap()).unwrap()
}
fn view(d:&Path,name:&str,r:&Value,metric:&str,pair:Option<&str>,clip:Option<&str>,time:Option<f64>,lod:usize)->Value {
    let out=d.join(name);let lod=lod.to_string();let at=time.map(|t|t.to_string());
    let mut args=vec!["render","--glb",r["glb"].as_str().unwrap(),"--out",out.to_str().unwrap(),
       "--show",metric,"--lod",&lod,"--size","160x120"];
    if let Some(p)=pair{args.extend(["--between",p]);}
    if let Some(c)=clip{args.extend(["--clip",c]);}
    if let Some(t)=&at{args.extend(["--time",t]);}
    let v=cli(&args).unwrap();assert!(v.get("pass").is_none()&&v["show"].get("pass").is_none(),"{v}");
    assert!(Path::new(v["contactSheet"].as_str().unwrap()).is_file());v["show"].clone()
}
fn depth(v:&Value)->f64{v["measurement"]["peakDepth"].as_f64().unwrap_or(0.)}
fn exact_witness(glb:&GlbAsset,lod:usize,clip:&str,v:&Value) {
    let scene=glb.render_scene(lod,Some(clip),v["time"].as_f64().unwrap(),false).unwrap();
    let witness=&v["measurement"]["peakWitness"];
    let at=|w:&Value|->V3{
        let m=&scene.meshes[w["mesh"].as_u64().unwrap() as usize];
        let f=w["triangle"].as_u64().unwrap() as usize;
        let shares=w["barycentric"].as_array().unwrap();
        let p=[0,1,2].map(|axis|(0..3).map(|k|m.positions[3*m.indices[3*f+k] as usize+axis] as f64*
            shares[k].as_f64().unwrap()).sum::<f64>());
        let q:V3=serde_json::from_value(w["point"].clone()).unwrap();
        assert!(len(sub(p,q))<0.0002,"{w}");q
    };
    let a=at(&witness["source"]);let b=at(&witness["target"]);
    assert!((len(sub(a,b))-depth(v)).abs()<0.0002,"{v}");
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
fn crossed_foreleg_has_actual_body_hit_on_each_lod() {
    let d=scratch("exported-overlap-actual");
    let r=walker();let first=build(&d,"first",&r,&[]);let glb=file(&first);
    for lod in 0..3 {
        let hit=view(&d,&format!("crossed-{lod}"),&first,"overlap",Some("body,fore_R"),Some("crossed"),
            if lod==0{None}else{Some(0.5)},lod);
        assert_eq!(hit["lod"],lod);
        assert_eq!(hit["measurement"]["peakParts"],json!(["body","fore_R"]));
        let (lo,hi)=glb.scene(lod,None,0.,false).unwrap().bounds();
        assert!(depth(&hit)>0.0,"{hit}");
        if lod==0 {
            assert!(depth(&hit)/(hi[1]-lo[1])>=0.05,"{hit}");
            assert!(hit["sampling"]["sampledCount"].as_u64().unwrap()>=31);
            assert_eq!(hit["sampling"]["times"].as_array().unwrap().last().unwrap(),&json!(1.0));
        }
        exact_witness(&glb,lod,"crossed",&hit);
        let a=region(&glb,lod,"fore_L",Some("crossed"),0.533333333);
        let b=region(&glb,lod,"fore_R",Some("crossed"),0.533333333);
        let body=region(&glb,lod,"body",Some("crossed"),0.5);
        let fore=region(&glb,lod,"fore_R",Some("crossed"),0.5);
        assert_eq!(crossing(&a,&b),0,"the two actual forelegs do not cross");
        assert!(crossing(&body,&fore)>10,"the right foreleg crosses the actual body");
    }
    // Compare unchanged quiet skin across a duration edit. Old per-clip
    // quality-cache invalidation assertions no longer have a subject.
    let mut edited=r.clone();edited["motion"]["clips"]["crossed"]["length"]=json!(1.5);
    let next=build(&d,"next",&edited,&[]);let next_glb=file(&next);
    let pose=|g:&GlbAsset|g.scene(0,Some("quiet"),0.5,false).unwrap().meshes.into_iter().map(|m|m.positions).collect::<Vec<_>>();
    assert_eq!(pose(&glb),pose(&next_glb));
}

#[test]
fn easing_an_exported_overlap_still_measures_the_same_pair() {
    let d=scratch("overlap-edit");let mut r=walker();
    let mut old=None;
    for (name,angle) in [("old",[48.,0.,28.]),("eased",[46.,0.,26.])] {
        r["motion"]["clips"]["crossed"]=clip("fore_upper_R",angle);
        let built=build(&d,name,&r,&[]);
        let v=view(&d,&format!("{name}-view"),&built,"overlap",Some("body,fore_R"),Some("crossed"),Some(0.5),0);
        assert!(depth(&v)>0.0,"{v}");
        assert_eq!(v["measurement"]["peakParts"],json!(["body","fore_R"]));
        exact_witness(&file(&built),0,"crossed",&v);
        if let Some(before)=old.take() {
            let before:Value=before;
            assert_ne!(before["measurement"]["peakWitness"],v["measurement"]["peakWitness"],"the actual witness changes with the edit");
        }else{old=Some(v);}
    }
}

#[test]
fn excluded_ground_clip_and_omitted_airborne_clip_do_not_claim_clearance() {
    let d=scratch("subset-review");let mut r=walker();
    r["motion"]["clips"]["spare"]=r["motion"]["clips"]["quiet"].clone();
    r["motion"]["clips"]["spare"]["ground"]=json!(true);r["expectations"]["clips"]=json!(["quiet"]);
    let all=build(&d,"full",&r,&[]);let glb=file(&all);
    assert_eq!(glb.animation_names().len(),2);
    assert!(!glb.animation_names().iter().any(|c|c=="spare"));
    let overlap=view(&d,"airborne-overlap",&all,"overlap",Some("body,fore_R"),Some("crossed"),Some(0.5),0);
    assert!(depth(&overlap)>0.0,"{overlap}");
    let strain=view(&d,"airborne-strain",&all,"stretch",None,Some("crossed"),Some(0.5),0);
    assert!(strain["measurement"]["maximumPrincipalRatio"].as_f64().unwrap()>1.0);
    let subset=build(&d,"subset",&r,&["--clips","quiet"]);
    assert_eq!(file(&subset).animation_names(),vec!["quiet".to_owned()]);
    let err=cli(&["render","--glb",subset["glb"].as_str().unwrap(),"--show","overlap","--clip","crossed",
        "--out",d.join("missing").to_str().unwrap()]).unwrap_err();
    let diag=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("render.unknownClip","--clip",Some(json!("crossed"))));
    assert_eq!(diag.allowed["enum"],json!(["quiet"]));
    let actual=view(&d,"selected-quiet",&subset,"overlap",Some("body,fore_R"),Some("quiet"),Some(0.5),0);
    assert_eq!(actual["clip"],"quiet");assert_eq!(actual["sampling"]["sampledCount"],1);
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
fn raw_rest_overlap_remains_visible_and_sliding_skin_increases_contact() {
    let d=scratch("overlap-plates");let r=build(&d,"plates",&plates(),&[]);let glb=file(&r);
    let overlap=|clip,t| {
        let a=region(&glb,0,"plate_a",clip,t);let b=region(&glb,0,"plate_b",clip,t);
        let bounds=|p:&[[V3;3]]|p.iter().flatten().fold([f64::INFINITY,f64::NEG_INFINITY],
            |[lo,hi],q|[lo.min(q[2]),hi.max(q[2])]);
        let (a,b)=(bounds(&a),bounds(&b));a[1].min(b[1])-a[0].max(b[0])
    };
    let rest=overlap(None,0.);let still=overlap(Some("still"),0.5);let moved=overlap(Some("slide"),1.);
    assert!(rest>0.06&&(rest-still).abs()<1e-5&&moved-rest>0.12,"{rest} {still} {moved}");
    let old=view(&d,"rest",&r,"overlap",Some("plate_a,plate_b"),None,None,0);
    let quiet=view(&d,"still",&r,"overlap",Some("plate_a,plate_b"),Some("still"),Some(0.5),0);
    let slide=view(&d,"slide",&r,"overlap",Some("plate_a,plate_b"),Some("slide"),Some(1.),0);
    assert!(depth(&old)>0.&& (depth(&old)-depth(&quiet)).abs()<1e-5,"{old} {quiet}");
    assert!(depth(&slide)>0.,"{slide}");
    assert!(slide["measurement"]["trianglesWithDepth"].as_u64().unwrap()>
        quiet["measurement"]["trianglesWithDepth"].as_u64().unwrap(),"new penetrating skin must not disappear");
    exact_witness(&glb,0,"slide",&slide);
}

#[test]
fn declared_press_changes_contract_not_raw_view_or_export() {
    let d=scratch("overlap-press");let mut recipe=common::seal();
    let old=build(&d,"old",&recipe,&[]);
    let raw=view(&d,"old-view",&old,"overlap",Some("body,fin_L"),Some("press"),None,0);
    let deep=depth(&raw);let glb=file(&old);
    let unit=glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    assert!(deep>0.02,"{raw}");let time=raw["time"].as_f64().unwrap();
    for (name,fraction) in [("within",2.),("beyond",0.1)] {
        recipe["motion"]["touches"]=json!([{"between":["body","fin_L"],"as":"press","depth":fraction*deep/unit,"clips":["press"]}]);
        let now=build(&d,name,&recipe,&[]);
        assert_eq!(file(&now).glb.bin,glb.glb.bin);
        let shown=view(&d,&format!("{name}-view"),&now,"overlap",Some("body,fin_L"),Some("press"),Some(time),0);
        assert!((depth(&shown)-deep).abs()<1e-5,"{shown}");
        // Compare the declared touch at the actual overlap witness time, not a
        // different time where the named touch may report missing contact.
        let at=time.to_string();
        let touch=cli(&["motion","touch",now["glb"].as_str().unwrap(),"--recipe",d.join("recipe.json").to_str().unwrap(),
            "--between","body,fin_L","--clips","press","--lod","0","--from",&at,"--to",&at]).unwrap();
        let worst=&touch["pairs"][0]["worst"];
        assert_eq!(worst["meant"]["as"],"press","{touch}");
        if name=="within"{assert!(worst.get("wrong").is_none(),"{touch}");}
        else{assert_eq!(worst["wrong"],"too deep");assert!(worst["byM"].as_f64().unwrap()>0.);}
    }
}

#[test]
fn a_firm_skin_hold_reports_its_actual_rest_intent() {
    let d=scratch("overlap-hold");let mut recipe=common::seal();
    recipe["limbs"][0]["articulation"]["joints"]=json!([
        {"type":"swing","axis":[1,0,-0.5],"up":[0,1,0],"cone":120,"twist":[-60,60]},
        {"type":"swing","axis":[1,0,-1],"up":[0,1,0],"cone":100,"twist":[-60,60]}]);
    recipe["motion"]["clips"]["press"]["tracks"]=json!({"bone:chest.rotation":[[0,0,0,0],[1,0,12,0],[2,0,0,0]]});
    recipe["motion"]["clips"]["press"]["ops"]=json!([
        {"id":"h","op":"hold","limb":"fin_L","to":"skin:body","at":[0.26,0.17,-0.1],"start":0.6,"end":1.4,"ramp":0.2}]);
    let report=build(&d,"hold",&recipe,&[]);
    let touch=cli(&["motion","touch",report["glb"].as_str().unwrap(),"--recipe",d.join("recipe.json").to_str().unwrap(),
        "--between","body,fin_L","--clips","press","--from","0.8","--to","1.2"]).unwrap();
    let worst=&touch["pairs"][0]["worst"];
    assert_eq!(worst["meant"]["as"],"rest","firm whole-limb hold on actual exported skin: {touch}");
    assert_eq!(worst["wrong"],"goes in","actual held fin penetrates here");
    assert_eq!(worst["meant"]["limitM"],0.0);
    assert!(touch["pairs"][0]["atRestM"].is_null()&&worst["depthM"].as_f64().unwrap()>0.003);
    let time=worst["time"].as_f64().unwrap();assert!((0.8-1e-6..=1.2+1e-6).contains(&time));
    let raw=view(&d,"hold-view",&report,"overlap",Some("body,fin_L"),Some("press"),Some(time),0);
    assert!(depth(&raw)>0.003,"{raw}");
}
/// A two-triangle kept shell, with a deliberately long free edge. The two
/// corners of that edge must remain outside the ball even when the middle
/// slides in. This differs from a solid going through the middle of a web.
fn sliding_open_shell() -> Value {
    let mut r=gb_tools::ops::new_recipe("open shell sliding into a ball","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1});
    r["clay"]["voxel"]=json!(0.012);
    let sheet=gb_parts::mesh_shape::MeshShape {
        verts:vec![[-0.24,0.,-0.25],[0.,0.,-0.25],[0.,0.,0.25],[-0.24,0.,0.25]],
        tris:vec![[0,2,1],[0,3,2]],
    };
    assert_eq!(sheet.open_edges(),4);
    r["parts"]=json!([
        {"uid":"ball","part":"prims","surface":"separate","orient":"native","mount":{"bind":["r0","r1",0.5]},
         "params":{"offset":[0.,0.9,0.],"shapes":[{"type":"ellipsoid","center":[0.,0.,0.],"radii":[0.12,0.12,0.12]}]}},
        {"uid":"sheet","part":"prims","surface":"separate","orient":"native","mount":{"bind":["r0","r1",0.5]},
         "params":{"offset":[-0.28,0.9,0.],"shapes":[{"type":"mesh","keep":true,"mesh":sheet.to_json()}]}}
    ]);
    r["rig"]["constraints"]=json!({"sheet":{"translation":[[0.,0.21],[0.,0.],[0.,0.]]}});
    let slide=|x:f64|json!({"from":"rest","length":1,"loop":false,"ground":false,
        "tracks":{"bone:sheet.translation":[[0.,0.,0.,0.],[0.5,x,0.,0.],[1.,x,0.,0.]]}});
    r["motion"]=json!({"fps":12,"include":["still","slide"],"clips":{"still":slide(0.),"slide":slide(0.21)}});
    r
}

#[test]
fn open_sheet_rim_sliding_into_ball_reports_sheet_depth_on_each_exported_lod() {
    let d=scratch("exported-overlap-open-rim");
    let report=build(&d,"open-rim",&sliding_open_shell(),&[]);
    let glb=file(&report);
    let pair=|row:&Value| row["between"]==json!(["ball","sheet"]) || row["between"]==json!(["sheet","ball"]);
    let nearest=|q:V3, tris:&[[V3;3]]| tris.iter().map(|[a,b,c]|common::point_triangle(q,*a,*b,*c)).fold(f64::INFINITY,f64::min);
    let bounds=|tris:&[[V3;3]]| tris.iter().flatten().fold(([f64::INFINITY;3],[f64::NEG_INFINITY;3]),
        |(lo,hi),p|([0,1,2].map(|k|lo[k].min(p[k])),[0,1,2].map(|k|hi[k].max(p[k]))));
    let check_depth=|lod:usize,time:f64,depth:f64,places:&Value| {
        let sheet=region(&glb,lod,"sheet",Some("slide"),time);
        let ball=region(&glb,lod,"ball",Some("slide"),time);
        assert!(crossing(&sheet,&ball)>0,"LOD{lod} actual surfaces cross at {time}");
        let (lo,hi)=bounds(&ball);
        let center=scale(add(lo,hi),0.5);
        let (_,sheet_hi)=bounds(&sheet);
        // Find the actual long leading edge in the delivered triangles, not
        // a synthetic sampling point unrelated to the exported topology.
        let [a,b]=sheet.iter().flat_map(|t|[[t[0],t[1]],[t[1],t[2]],[t[2],t[0]]])
            .filter(|[a,b]|(a[0]-sheet_hi[0]).abs()<1e-5&&(b[0]-sheet_hi[0]).abs()<1e-5)
            .max_by(|[a,b],[c,e]|len(sub(*a,*b)).total_cmp(&len(sub(*c,*e))))
            .expect("export retains the leading free edge");
        assert!(a[2].max(b[2])>hi[2]&&a[2].min(b[2])<lo[2],
            "LOD{lod}: both corners remain outside the ball: {a:?} {b:?}, ball {lo:?} {hi:?}");
        let mid=scale(add(a,b),0.5);
        let reference=nearest(mid,&ball);
        let radius=ball.iter().flatten().map(|q|len(sub(*q,center))).fold(f64::INFINITY,f64::min);
        assert!(len(sub(mid,center))<radius-0.01 && (0.015..0.075).contains(&reference),
            "LOD{lod}: the actual edge midpoint is inside: {mid:?}, center {center:?}, nearest {reference}");
        // Nearest-surface distance is measured on the actual exported ball,
        // independently of the overlap finder. A far side of the ball is not
        // a depth of this shell; the deepest point is near its edge midpoint.
        assert!((depth-reference).abs()<0.012,
            "LOD{lod} at {time}: depth {depth}, midpoint-to-ball {reference} ({places})");
        let at=|name:&str|->V3 {
            let w=places.as_array().unwrap().iter().find(|w|w["part"]==name).unwrap();
            assert!(w["triangle"].is_u64()&&w["share"].is_array(),"{w}");
            serde_json::from_value(w["at"].clone()).unwrap()
        };
        let a=at("sheet");let b=at("ball");
        assert!(nearest(a,&sheet)<0.002&&nearest(b,&ball)<0.002,
            "LOD{lod}: witnesses are on their exported triangles");
        assert!((nearest(a,&ball)-depth).abs()<0.004&&(len(sub(a,b))-depth).abs()<0.004,
            "LOD{lod}: nearest exit from shell witness {a:?} to {b:?}: measured {depth}");
    };
    for lod in 0..3 {
        let sheet=region(&glb,lod,"sheet",None,0.);
        let ball=region(&glb,lod,"ball",None,0.);
        assert_eq!(crossing(&sheet,&ball),0,"LOD{lod}: separated bind pose");
        assert!(bounds(&sheet).1[0]<bounds(&ball).0[0],"LOD{lod}: no preexisting burial");
    }
    for lod in 0..3 {
        let still=view(&d,&format!("still-{lod}"),&report,"overlap",Some("ball,sheet"),Some("still"),Some(1.),lod);
        assert_eq!(depth(&still),0.0,"{still}");
    }
    let review=cli(&["motion","touch",report["glb"].as_str().unwrap(),"--between","ball,sheet","--clips","slide",
        "--lod","all","--recipe",d.join("recipe.json").to_str().unwrap()]).unwrap();
    let rows:Vec<_>=review["pairs"].as_array().unwrap().iter().filter(|row|pair(row)).collect();
    assert_eq!(rows.len(),3,"one named touch per level: {review}");
    for lod in 0..3 {
        let touch=rows.iter().find(|row|row["lod"]==json!(lod)).unwrap();
        let worst=&touch["worst"];
        assert_eq!(worst["crosses"],true,"{touch}");
        let time=worst["time"].as_f64().unwrap();
        check_depth(lod,time,worst["depthM"].as_f64().unwrap(),&worst["places"]);
        let v=view(&d,&format!("rim-{lod}"),&report,"overlap",Some("ball,sheet"),Some("slide"),Some(time),lod);
        let w=&v["measurement"]["peakWitness"];
        let places=json!(["source","target"].map(|k|json!({"part":w[k]["part"],"triangle":w[k]["triangle"],"share":w[k]["barycentric"],"at":w[k]["point"]})));
        check_depth(lod,time,depth(&v),&places);
        exact_witness(&glb,lod,"slide",&v);
    }
}
