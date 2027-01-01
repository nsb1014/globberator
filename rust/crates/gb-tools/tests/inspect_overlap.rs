//! Actual selected visual witnesses survive pose and LOD changes. The old
//! inspect/check ranking, picture quota and severity duplicate are retired.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use common::{cli,scratch,write_json};
use gb_render::{Image,scene::GlbAsset};
use serde_json::{json,Value};
use std::path::Path;
fn build(d:&Path,r:&Value)->Value{build_lods(d,r,"6000,2500,1200")}
fn build_lods(d:&Path,r:&Value,lods:&str)->Value{
    let p=d.join("recipe.json");write_json(&p,r);
    cli(&["build",p.to_str().unwrap(),"--lods",lods,"--texture","128","--ao-rays","4",
        "--out",d.join("built").to_str().unwrap()]).unwrap()
}
fn show(d:&Path,name:&str,b:&Value,mode:&str,clip:&str,time:Option<f64>,pair:Option<&str>,lod:usize)->Value{
    let t=time.map(|v|v.to_string());let level=lod.to_string();let out=d.join(name);
    let mut args=vec!["render","--glb",b["glb"].as_str().unwrap(),"--clip",clip,"--show",mode,
        "--lod",&level,"--size","240x160","--out",out.to_str().unwrap()];
    if let Some(t)=&t{args.extend(["--time",t]);}
    if let Some(p)=pair{args.extend(["--between",p]);}
    let r=cli(&args).unwrap();assert!(r.get("pass").is_none()&&r["show"].get("pass").is_none(),"{r}");r
}
fn glb(b:&Value)->GlbAsset{GlbAsset::load(&std::fs::read(b["glb"].as_str().unwrap()).unwrap()).unwrap()}
fn depth(r:&Value)->f64{r["show"]["measurement"]["peakDepth"].as_f64().unwrap_or(0.)}
fn witness(g:&GlbAsset,clip:&str,r:&Value) {
    let s=&r["show"];let lod=s["lod"].as_u64().unwrap() as usize;let t=s["time"].as_f64().unwrap();
    let normal=g.render_scene(lod,Some(clip),t,false).unwrap();
    let geometric=g.geometry_scene(lod,Some(clip),t).unwrap();
    assert_eq!(normal.joints,geometric.joints);
    assert_eq!(normal.meshes.len(),geometric.meshes.len());
    for (a,b) in normal.meshes.iter().zip(&geometric.meshes) {
        assert_eq!(a.positions,b.positions);assert_eq!(a.normals,b.normals);assert_eq!(a.indices,b.indices);
        assert!(b.colors.is_empty()&&b.uvs.is_none()&&b.tangents.is_none()&&b.textures.is_none());
    }
    let w=&s["measurement"]["peakWitness"];
    let at=|name:&str|{
        let w=&w[name];let m=&normal.meshes[w["mesh"].as_u64().unwrap() as usize];
        let face=w["triangle"].as_u64().unwrap() as usize;let vertices=&m.indices[3*face..3*face+3];
        let share=w["barycentric"].as_array().unwrap();
        let p=[0,1,2].map(|axis|(0..3).map(|k|m.positions[3*vertices[k] as usize+axis] as f64*
            share[k].as_f64().unwrap()).sum::<f64>());
        let reported:gb_core::V3=serde_json::from_value(w["point"].clone()).unwrap();
        assert!(gb_core::len(gb_core::sub(p,reported))<0.0002,"wrong actual face or time {w}");reported
    };
    assert!((gb_core::len(gb_core::sub(at("source"),at("target")))-depth(r)).abs()<0.0002,"{r}");
}
fn picture(r:&Value,allow_blue:bool) {
    let file=r["files"][1].as_str().unwrap();
    let (w,h,p)=Image::load_png(&std::fs::read(file).unwrap()).unwrap();
    let rings:Vec<_>=p.chunks_exact(4).enumerate().filter(|(_,p)|p[..3]==[255,241,95])
        .map(|(i,_)|(i%w,i/w)).collect();
    assert!(!rings.is_empty(),"actual selected witness ring absent");
    let x0=rings.iter().map(|p|p.0).min().unwrap().saturating_sub(12);
    let y0=rings.iter().map(|p|p.1).min().unwrap().saturating_sub(12);
    let x1=(rings.iter().map(|p|p.0).max().unwrap()+12).min(w-1);
    let y1=(rings.iter().map(|p|p.1).max().unwrap()+12).min(h-1);
    let mut count=0;
    for y in y0..=y1{for x in x0..=x1{
        let c=&p[4*(y*w+x)..];let (r,g,b)=(c[0] as u16,c[1] as u16,c[2] as u16);
        count+=usize::from(r>55&&2*r>3*g&&2*r>3*b||allow_blue&&b>55&&2*b>3*r&&2*b>3*g);
    }}
    assert!(count>=8,"only {count} actual measured pixels near selected witness");
}
fn clip(bone: &str, keys: Value) -> Value {
    json!({
        "from":"rest","length":1,"loop":false,"ground":false,
        "tracks":{(format!("bone:{bone}.rotation")):keys}
    })
}

fn walker() -> Value {
    let mut r=bodies::walker("inspect exported overlap");
    r["motion"]=json!({"fps":30,"include":["crossed","endpoint","quiet"],"clips":{
        "crossed":clip("fore_upper_R",json!([[0,0,0,0],[0.5,60,0,40],[1,60,0,40]])),
        "endpoint":clip("hind_upper_L",json!([[0,0,0,0],[0.97,0,0,0],[1,-80,0,0]])),
        "quiet":clip("hind_upper_R",json!([[0,0,0,0],[0.5,-10,0,0],[1,-10,0,0]]))
    }});
    r["expectations"]["clips"]=json!(["crossed","endpoint","quiet"]);
    r
}

#[test]
fn crossed_foreleg_and_endpoint_use_actual_lower_lod_witnesses() {
    let d=scratch("visual-crossed-endpoint");let b=build(&d,&walker());let g=glb(&b);
    for lod in 0..3 {
        let r=show(&d,&format!("cross-{lod}"),&b,"overlap","crossed",Some(0.5),Some("body,fore_R"),lod);
        assert!(depth(&r)>0.,"{r}");
        assert_eq!(r["show"]["measurement"]["peakParts"],json!(["body","fore_R"]));witness(&g,"crossed",&r);
        picture(&r,false);
    }
    let end=show(&d,"endpoint",&b,"overlap","endpoint",None,Some("body,hind_L"),0);
    assert!(depth(&end)>0.,"{end}");
    assert_eq!(end["show"]["time"],1.0);
    assert_eq!(end["show"]["sampling"]["times"].as_array().unwrap().last().unwrap(),&json!(1.0));
    witness(&g,"endpoint",&end);picture(&end,false);
    for lod in 1..3 {
        let r=show(&d,&format!("endpoint-{lod}"),&b,"overlap","endpoint",Some(1.0),Some("body,hind_L"),lod);
        assert!(depth(&r)>0.,"{r}");witness(&g,"endpoint",&r);
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn intended_press_does_not_hide_the_actual_visible_overlap() {
    let mut r=walker();
    r["motion"]["include"]=json!(["crossed"]);
    r["expectations"]["clips"]=json!(["crossed"]);
    r["motion"]["touches"]=json!([{"between":["body","fore_R"],"as":"press","depth":0.5,"clips":["crossed"]}]);
    let d=scratch("visual-authored-press");let b=build(&d,&r);
    let raw=show(&d,"raw",&b,"overlap","crossed",Some(0.5),Some("body,fore_R"),0);
    assert!(depth(&raw)>0.,"{raw}");picture(&raw,false);
    let touch=cli(&["motion","touch",b["glb"].as_str().unwrap(),"--recipe",d.join("recipe.json").to_str().unwrap(),
        "--between","body,fore_R","--clips","crossed","--lod","0","--from","0.5","--to","0.5"]).unwrap();
    let worst=&touch["pairs"][0]["worst"];assert_eq!(worst["meant"]["as"],"press");
    assert!(worst.get("wrong").is_none(),"{touch}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn real_strain_is_visible_without_an_overlap_priority_queue() {
    let mut r=bodies::walker("visual strain");
    r["motion"]=json!({"fps":30,"include":["reach"],"clips":{
        "reach":clip("fore_upper_L",json!([[0,0,0,0],[0.5,-98,0,0],[1,0,0,0]]))
    }});
    r["expectations"]["clips"]=json!(["reach"]);
    let d=scratch("visual-strain");let b=build(&d,&r);
    let strain=show(&d,"strain",&b,"stretch","reach",Some(0.5),None,0);
    let m=&strain["show"]["measurement"];
    assert!(m["minimumPrincipalRatio"].as_f64().unwrap()<0.5 || m["maximumPrincipalRatio"].as_f64().unwrap()>1.7,"{strain}");
    assert!(m["patchSelection"]["averageAbsLog2Ratio"].as_f64().unwrap()>0.0);
    picture(&strain,true);
    let overlap=show(&d,"overlap",&b,"overlap","reach",Some(0.5),Some("body,fore_L"),0);
    assert_eq!(overlap["show"]["metric"],"overlap");assert_eq!(overlap["show"]["sampling"]["sampledCount"],1);
    assert!(overlap.get("events").is_none()&&strain.get("events").is_none());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn same_bone_self_fold_has_actual_same_region_witness() {
    let mut r=bodies::walker("visual elbow self fold");
    r["limbs"][0]["articulation"]["each"]["cone"]=json!(180);
    r["motion"]=json!({"fps":30,"include":["reverse"],"clips":{
        "reverse":clip("fore_lower_L",json!([[0,0,0,0],[0.5,-150,0,0],[1,-150,0,0]]))
    }});
    r["expectations"]["clips"]=json!(["reverse"]);
    let d=scratch("visual-self-fold");let b=build_lods(&d,&r,"20000,8000,3000");let g=glb(&b);
    // The original inspect searched the entire clip on its default 20k LOD.
    // Search the same selected surface and interval instead of a guessed half-cycle.
    let r=show(&d,"self",&b,"overlap","reverse",None,Some("fore_L,fore_L"),0);
    assert!(depth(&r)>0.,"{r}");
    assert_eq!(r["show"]["measurement"]["peakParts"],json!(["fore_L","fore_L"]));witness(&g,"reverse",&r);
    let w=&r["show"]["measurement"]["peakWitness"];
    if w["source"]["component"]==w["target"]["component"] {assert_eq!(r["show"]["closeUpHiddenFaces"],0,"{r}");}
    // Same connected surface can occlude its own witness. Numeric
    // witness and the see-through marker remain exact even when there is
    // no independently covering piece; no false assertion of visibility.
    let (w,h,p)=Image::load_png(&std::fs::read(r["files"][1].as_str().unwrap()).unwrap()).unwrap();
    assert!(w>0&&h>0&&p.chunks_exact(4).any(|c|c[..3]==[255,241,95]));
    std::fs::remove_dir_all(d).unwrap();
}
