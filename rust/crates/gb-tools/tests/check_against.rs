//! Matched actual exports reveal changed channels and floor measurements;
//! omitting a clip is not evidence that its geometry improved.
mod common;
use gb_tools::cmd::dispatch;
use gb_render::GlbAsset;
use serde_json::{json,Value};
use std::path::{Path,PathBuf};
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-against-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn recipe(bend: f64, sink: bool) -> Value {
    let mut r = gb_tools::ops::new_recipe("against", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["motion"]["include"] = json!(["nod", "still"]);
    // The negative ground control is intentionally translated within its
    // declared range; the selected floor measurement must still find the sink.
    // Keep both comparison recipes' rig declarations identical.
    r["rig"]["constraints"]["chest"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":10});
    r["rig"]["constraints"]["pelvis"] = json!({"translation":[[0,0],[-0.6,0],[0,0]]});
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "ground": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}},
        "still": {"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, 3, 0, 0], [1, 0, 0, 0]]}}});
    if sink { r["motion"]["clips"]["nod"]["tracks"]["bone:pelvis.translation"] = json!([[0, 0, 0, 0], [0.5, 0, -0.6, 0], [1, 0, 0, 0]]); }
    r
}

fn build(d:&Path,name:&str,r:&Value,more:&[&str])->(Vec<u8>,GlbAsset) {
    let p=d.join(format!("{name}.json"));std::fs::write(&p,r.to_string()).unwrap();
    let out=d.join(name);
    let argv=[&["build",p.to_str().unwrap(),"--out",out.to_str().unwrap(),"--lods","600,300","--texture","64"][..],more].concat();
    let reply=dispatch(&argv.iter().map(|s|s.to_string()).collect::<Vec<_>>()).unwrap();
    common::assert_published_integrity(&reply);
    assert!(reply.get("gates").is_none()&&reply.get("pass").is_none());
    let bytes=std::fs::read(reply["glb"].as_str().unwrap()).unwrap();
    let glb=GlbAsset::load(&bytes).unwrap();
    (bytes,glb)
}

// Snapshot exact actual mesh attributes, skin weights, indices and morph
// target arrays; not the source recipe fingerprint or an aggregate status.
fn geometry(g:&GlbAsset)->Vec<(String,Vec<f64>)> {
    let mut out=vec![];
    for (mi,m) in g.glb.json["meshes"].as_array().unwrap().iter().enumerate() {
        for (pi,p) in m["primitives"].as_array().unwrap().iter().enumerate() {
            let mut add=|k:String,v:&Value| {
                if let Some(i)=v.as_u64(){out.push((format!("{mi}/{pi}/{k}"),g.glb.read(i as usize).unwrap().0));}
            };
            for (k,v) in p["attributes"].as_object().unwrap(){add(k.clone(),v);}
            add("indices".into(),&p["indices"]);
            for (ti,t) in p["targets"].as_array().into_iter().flatten().enumerate() {
                for (k,v) in t.as_object().unwrap(){add(format!("target{ti}/{k}"),v);}
            }
        }
    }
    out
}

fn clip(g:&GlbAsset,name:&str)->Vec<(String,String,Vec<f64>,Vec<f64>)>{
    let a=g.glb.json["animations"].as_array().unwrap().iter().find(|a|a["name"]==name).unwrap();
    a["channels"].as_array().unwrap().iter().map(|c|{
        let node=c["target"]["node"].as_u64().unwrap() as usize;
        let sampler=&a["samplers"][c["sampler"].as_u64().unwrap() as usize];
        let data=|k:&str|g.glb.read(sampler[k].as_u64().unwrap() as usize).unwrap().0;
        (g.glb.json["nodes"][node]["name"].as_str().unwrap_or("").to_string(),
            c["target"]["path"].as_str().unwrap().to_string(),data("input"),data("output"))
    }).collect()
}
fn bind(g:&GlbAsset)->Vec<(String,[f64;3],[[f64;3];3])>{
    g.joint_transforms(None,0.).unwrap().into_iter().map(|n|(n.name,n.position,n.basis)).collect()
}
fn depth(g:&GlbAsset,name:&str)->f64{
    let report=gb_tools::floor_measurements::measure(g,Some(name)).unwrap();
    let rows=report["clips"].as_array().unwrap();
    assert_eq!(rows.len(),2,"{report}");
    rows.iter().map(|r|r["thirdDepthM"].as_f64().unwrap()).fold(0.,f64::max)
}

#[test]
fn unchanged_export_and_changed_clip_have_exact_matched_evidence() {
    let d=dir("edit");
    let base=recipe(8.,false);
    let (bytes,old)=build(&d,"base",&base,&[]);
    let (same,_)=build(&d,"same",&base,&[]);
    assert_eq!(same,bytes);
    // The same output folder can safely be rebuilt, with the same bytes.
    assert_eq!(build(&d,"base",&base,&[]).0,bytes);
    let (_,sunk)=build(&d,"sunk",&recipe(8.,true),&[]);
    assert_eq!(geometry(&old),geometry(&sunk));
    assert_eq!(bind(&old),bind(&sunk));
    assert_eq!(clip(&old,"still"),clip(&sunk,"still"));
    assert_ne!(clip(&old,"nod"),clip(&sunk,"nod"));
    assert!(depth(&old,"nod")<=0.003);
    assert!(depth(&sunk,"nod")>0.003);
    let (_,back)=build(&d,"back",&base,&[]);
    assert_eq!(clip(&back,"nod"),clip(&old,"nod"));
    assert!(depth(&back,"nod")<=0.003);

    // A clip that never said it stands does not inherit a foot obligation;
    // actual posed skin can still be below the reference plane.
    let unsaid=|sink|{let mut r=recipe(8.,sink);r["motion"]["clips"]["nod"].as_object_mut().unwrap().remove("ground");r};
    let (_,a)=build(&d,"unsaid",&unsaid(false),&[]);
    let (_,b)=build(&d,"unsaid-sunk",&unsaid(true),&[]);
    assert_ne!(clip(&a,"nod"),clip(&b,"nod"));
    let raw=gb_tools::floor_measurements::measure(&b,Some("nod")).unwrap();
    assert_eq!(raw["clips"],json!([{"clip":"nod","grounded":false}]));
    assert!(b.scene(0,Some("nod"),0.5,false).unwrap().bounds().0[1] < -0.003);
}

#[test]
fn omitted_clip_is_absent_not_repaired_and_remaining_clip_is_compared(){
    let tmp=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let d=tmp.path();let mut r=recipe(8.,true);
    let idle=r["motion"]["clips"].as_object_mut().unwrap().shift_remove("still").unwrap();
    r["motion"]["clips"]["idle"]=idle;
    r["motion"]["include"]=json!(["nod","idle"]);
    r["expectations"]["clips"]=json!(["idle"]);
    let (old_bytes,old)=build(d,"old",&r,&[]);
    assert!(depth(&old,"nod")>0.003);
    let (_,next)=build(d,"subset",&r,&["--clips","idle"]);
    assert_eq!(next.animation_names(),vec!["idle"]);
    assert_eq!(clip(&next,"idle"),clip(&old,"idle"));
    let absent=gb_tools::floor_measurements::measure(&next,Some("nod")).unwrap();
    assert!(absent["clips"].as_array().unwrap().is_empty());
    // The old, measured sinking clip was not altered or replaced.
    assert_eq!(std::fs::read(d.join("old").join("against.glb")).unwrap(),old_bytes);
    assert!(depth(&old,"nod")>0.003);

    r["motion"]["clips"]["idle"]["tracks"]["bone:chest.rotation"][1][1]=json!(5.0);
    let (_,changed)=build(d,"edited",&r,&["--clips","idle"]);
    assert_eq!(changed.animation_names(),vec!["idle"]);
    assert_ne!(clip(&changed,"idle"),clip(&next,"idle"));
    r["motion"]["include"]=json!(["idle"]);
    let (_,excluded)=build(d,"excluded",&r,&[]);
    assert_eq!(excluded.animation_names(),vec!["idle"]);
    assert_eq!(clip(&excluded,"idle"),clip(&changed,"idle"));
    assert!(gb_tools::floor_measurements::measure(&excluded,Some("nod")).unwrap()["clips"].as_array().unwrap().is_empty());
}

#[test]
fn a_missed_required_proportion_is_reported_on_valid_publication(){
    let d=dir("anatomy");let mut r=recipe(8.,false);
    r["anatomy"] = json!({"checks":[{"name":"trunk","metric":"distance","bones":["pelvis","chest"],"target":9.0,"tolerance":0.1,"required":true,"source":"test","confidence":"design"}]});
    let recipe=gb_core::Recipe::from_value(r.clone()).unwrap();
    let b=gb_tools::build_asset(&recipe,&gb_tools::BuildOptions{triangles:vec![600,300],texture:64,..Default::default()}).unwrap();
    let row=&b.report["anatomy"]["checks"][0];assert_eq!(row["name"],"trunk");assert_eq!(row["pass"],false);
    assert!(b.report["authoredContracts"]["violations"].as_array().unwrap().iter().any(|v|v["code"]=="anatomy.required"&&v["path"]=="/anatomy/checks/0"));
    let p=d.join("off.json");std::fs::write(&p,r.to_string()).unwrap();
    let out=d.join("published");std::fs::create_dir(&out).unwrap();
    let exported=dispatch(&["build".to_owned(),p.display().to_string(),"--out".into(),out.display().to_string(),"--lods".into(),"600,300".into(),"--texture".into(),"64".into()]).unwrap();
    common::assert_published_integrity(&exported);
    assert!(std::path::Path::new(exported["glb"].as_str().unwrap()).is_file());
    assert!(exported.get("authoredContracts").is_none(),"{exported}");
    let miss=exported["authoredMisses"].as_array().unwrap().iter().find(|v|v["code"]=="anatomy.required"&&v["path"]=="/anatomy/checks/0").unwrap();
    assert_eq!(miss["detail"]["name"],"trunk");
    assert_eq!(miss["detail"]["pass"],false);
    let saved:Value=serde_json::from_slice(&std::fs::read(exported["report"].as_str().unwrap()).unwrap()).unwrap();
    assert!(saved["authoredContracts"]["violations"].as_array().unwrap().iter().any(|v|v["code"]=="anatomy.required"&&v["path"]=="/anatomy/checks/0"));
    assert_eq!(saved["anatomy"]["checks"][0]["name"],"trunk");
    assert_eq!(saved["anatomy"]["checks"][0]["pass"],false);
}
