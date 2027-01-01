//! inspect and check use the same measured exported skin, not an unrelated dense ray.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, read_json, scratch, write_json};
use gb_render::{Image, scene::GlbAsset};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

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

fn ordinary(v: &Value) -> bool { v["metric"]=="exported touch maximum" }

// Both commands get the same default file geometry. Options like the reduced
// LOD budget used by the dedicated overlap tests would not be the same input.
fn paired(dir: &Path, r: &Value) -> (Value, Value, GlbAsset) {
    let path=dir.join("recipe.json");
    write_json(&path,r);
    let checked=cli(&["check",path.to_str().unwrap(),"--only","overlap","--fresh",
        "--out",dir.join("check").to_str().unwrap()]).unwrap();
    let check=read_json(Path::new(checked["report"].as_str().unwrap()));
    let result=cli(&["inspect",path.to_str().unwrap(),"--top","12",
        "--out",dir.join("inspect").to_str().unwrap()]).unwrap();
    let inspect=read_json(&dir.join("inspect/inspect.json"));
    let mut expected:Vec<_>=check["flags"].as_array().unwrap().iter().filter(|v|ordinary(v)).cloned().collect();
    for flag in &mut expected { flag.as_object_mut().unwrap().shift_remove("guide"); }
    assert_eq!(inspect["overlapFindings"],json!(expected),
        "same findings, including every field and importance order, regardless of the picture budget");
    // Command JSON uses jsfmt's number normalization (e.g. 1.0 -> 1).
    let printed:Value=serde_json::from_str(&gb_tools::jsfmt::pretty(&result)).unwrap();
    let summaries: Vec<_>=expected.iter().map(|f|json!({"severity":f["severity"],"look":f["look"]})).collect();
    assert_eq!(printed["overlapFindings"],json!(summaries));
    assert!(!gb_tools::jsfmt::pretty(&printed).contains("\"witnesses\""));
    assert!(!gb_tools::jsfmt::pretty(&printed).contains("\"places\""));
    assert!(expected.windows(2).all(|pair| pair[0]["severity"]!=pair[1]["severity"] ||
        pair[0]["depthOfHeight"].as_f64().unwrap()>=pair[1]["depthOfHeight"].as_f64().unwrap()),
        "equal severity overlap findings must be deepest first");
    let drawn:Vec<_>=inspect["events"].as_array().unwrap().iter().filter(|v|ordinary(v)).map(|e| {
        let mut v=e.clone();
        v.as_object_mut().unwrap().shift_remove("row");
        v.as_object_mut().unwrap().shift_remove("at");
        v
    }).collect();
    assert_eq!(&drawn[..],&expected[..drawn.len()],"the picture subset must preserve ordinary finding priority");
    for c in inspect["reviewCoverage"]["clips"].as_array().unwrap() {
        let other=check["reviewCoverage"]["clips"].as_array().unwrap().iter().find(|r|r["clip"]==c["clip"]).unwrap();
        assert_eq!(c["overlapLevels"],other["overlapLevels"],"same actual measured tiers and times");
    }
    let glb=GlbAsset::load(&std::fs::read(checked["glb"].as_str().unwrap()).unwrap()).unwrap();
    (inspect,check,glb)
}

// Independent GLB reconstruction: preserve the primitive-local index offset
// used by the witness triangle numbers. The reported mesh digest is of this
// specific rest level, not of the dense body or a different tier.
fn mesh(glb: &GlbAsset, lod: usize, clip: Option<&str>, time: f64) -> (Vec<f32>, Vec<u32>) {
    let (mut p,mut i)=(vec![],vec![]);
    let normal=glb.scene(lod,clip,time,false).unwrap();
    let geometric=glb.geometry_scene(lod,clip,time).unwrap();
    assert_eq!(normal.joints,geometric.joints);
    assert_eq!(normal.meshes.len(),geometric.meshes.len());
    for (a,b) in normal.meshes.iter().zip(&geometric.meshes) {
        assert_eq!(a.positions,b.positions);
        assert_eq!(a.normals,b.normals);
        assert_eq!(a.indices,b.indices);
        assert!(b.colors.is_empty() && b.uvs.is_none() && b.tangents.is_none() && b.textures.is_none());
    }
    for m in normal.meshes {
        let base=(p.len()/3) as u32;
        p.extend(m.positions);
        i.extend(m.indices.into_iter().map(|v|v+base));
    }
    (p,i)
}

fn witness(glb: &GlbAsset, clip: &str, f: &Value) {
    let lod=f["lod"].as_u64().unwrap() as usize;
    let (p,i)=mesh(glb,lod,None,0.);
    let mut hash=Sha256::new();
    for x in &p { hash.update(x.to_le_bytes()); }
    for x in &i { hash.update(x.to_le_bytes()); }
    assert_eq!(f["mesh"],format!("{:x}",hash.finalize())[..16]);
    let t=f["peakTime"].as_f64().unwrap();
    let (posed,triangles)=mesh(glb,lod,Some(clip),t);
    assert_eq!(triangles,i);
    for place in f["places"].as_array().into_iter().flatten() {
        let face=place["triangle"].as_u64().unwrap() as usize;
        let vertices=&triangles[3*face..3*face+3];
        let share=place["share"].as_array().unwrap();
        for axis in 0..3 {
            let measured=(0..3).map(|k| posed[3*vertices[k] as usize+axis] as f64*share[k].as_f64().unwrap()).sum::<f64>();
            let stated=place["at"][axis].as_f64().unwrap();
            // place() rounds to five decimal places and barycentrics to six.
            assert!((measured-stated).abs()<0.0002,
                "witness point must be on the exact exported LOD{lod} at {t}, not a substitute tier: {place}");
        }
    }
}

fn picture(dir: &Path, e: &Value) {
    let (w,h,p)=Image::load_png(&std::fs::read(dir.join("inspect/inspect.png")).unwrap()).unwrap();
    let row=e["row"].as_u64().unwrap() as usize;
    let y=28+(row-1)*360;
    assert!(w==1080 && y+360<=h);
    let colors=&p[y*w*4..(y+360)*w*4];
    let orange=colors.chunks_exact(4).filter(|c|c[0]>100 && c[0]>c[2].saturating_add(55) && c[1]>c[2].saturating_add(20)).count();
    let blue=colors.chunks_exact(4).filter(|c|c[2]>100 && c[2]>c[0].saturating_add(50) && c[1]>c[0].saturating_add(20)).count();
    assert!(orange>100 && blue>100,"both exported parts remain visible: {orange}, {blue}");
    assert!(colors.chunks_exact(4).any(|c|c[..3]==[255,0,150]),"actual buried witness marker absent");
    assert!(colors.chunks_exact(4).any(|c|c[..3]==[255,241,95]),"measured location ring absent");
}

#[test]
fn crossed_foreleg_is_the_real_body_hit_and_endpoint_uses_the_same_witness() {
    let dir=scratch("inspect-exported-crossed");
    let (inspect,_,glb)=paired(&dir,&walker());
    let flags=inspect["overlapFindings"].as_array().unwrap();
    let crossed:Vec<_>=flags.iter().filter(|f|f["clip"]=="crossed").collect();
    let hit=crossed.iter().find(|f|f["between"]==json!(["body","fore_R"]) && f["severity"]=="warning")
        .expect("actual right foreleg goes into the body");
    assert!(hit["depthOfHeight"].as_f64().unwrap()>=0.05);
    assert!(!crossed.iter().any(|f|f["between"]==json!(["fore_L","fore_R"])),"the two real forelegs never cross");
    assert!(!flags.iter().any(|f|f["clip"]=="quiet"));
    let drawn=inspect["events"].as_array().unwrap().iter().find(|e|e["clip"]=="crossed" && e["between"]==json!(["body","fore_R"])).expect("show the actual body hit");
    witness(&glb,"crossed",drawn);
    picture(&dir,drawn);
    let mut lower=false;
    for f in hit["witnesses"].as_array().unwrap() {
        witness(&glb,"crossed",f);
        lower |= f["lod"].as_u64().unwrap()>0;
    }
    assert!(lower,"the planted fault also has real lower-tier witnesses");
    let endpoint:Vec<_>=flags.iter().filter(|f|f["clip"]=="endpoint").collect();
    assert!(!endpoint.is_empty(),"the final-only exported collision must not disappear");
    for e in endpoint {
        assert_eq!(e["peakTime"],1.);
        assert_eq!(e["from"],1.);
        assert_eq!(e["to"],1.);
        assert_eq!(e["broadSampleSeconds"],0.);
        assert_eq!(e["separatedSampleSeconds"],0.);
        witness(&glb,"endpoint",e);
    }
    // If a lower tier wins the group, the representative picture must have
    // its own level digest and posed witness, never borrow LOD0 geometry.
    for e in inspect["events"].as_array().unwrap().iter().filter(|e|ordinary(e)&&e["lod"].as_u64().unwrap()>0) {
        witness(&glb,e["clip"].as_str().unwrap(),e);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_intended_press_is_not_an_inspect_fault() {
    let mut r=walker();
    r["motion"]["include"]=json!(["crossed"]);
    r["expectations"]["clips"]=json!(["crossed"]);
    r["motion"]["touches"]=json!([{"between":["body","fore_R"],"as":"press","depth":0.5,"clips":["crossed"]}]);
    let dir=scratch("inspect-exported-press");
    let (inspect,_,_)=paired(&dir,&r);
    assert!(!inspect["overlapFindings"].as_array().unwrap().iter().any(|f|f["between"]==json!(["body","fore_R"])));
    assert!(!inspect["events"].as_array().unwrap().iter().any(|f|ordinary(f)&&f["between"]==json!(["body","fore_R"])));
    std::fs::remove_dir_all(dir).unwrap();
}


#[test]
fn a_strain_warning_comes_before_overlap_notes() {
    let mut r=bodies::walker("inspect strain priority");
    r["motion"]=json!({"fps":30,"include":["reach"],"clips":{
        "reach":clip("fore_upper_L",json!([[0,0,0,0],[0.5,-98,0,0],[1,0,0,0]]))
    }});
    r["expectations"]["clips"]=json!(["reach"]);
    let dir=scratch("inspect-walk-priority");
    let path=dir.join("recipe.json");
    write_json(&path,&r);
    let result=cli(&["inspect",path.to_str().unwrap(),"--top","1","--out",dir.join("inspect").to_str().unwrap()]).unwrap();
    let saved=read_json(&dir.join("inspect/inspect.json"));
    let findings=saved["overlapFindings"].as_array().unwrap();
    assert!(!findings.is_empty() && findings.iter().all(|f|f["severity"]=="info"),"must have real overlap notes but no overlap warnings: {findings:?}");
    assert_eq!(result["events"].as_array().unwrap().len(),1);
    let event=&saved["events"][0];
    assert_eq!(event["severity"],"warning","a note may not displace a real strain warning");
    assert!(matches!(event["kind"].as_str(),Some("compression"|"stretch")),"expected a real strain warning: {event}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_bone_folding_into_itself_colors_both_sides() {
    let mut r=bodies::walker("inspect elbow self fold");
    r["limbs"][0]["articulation"]["each"]["cone"]=json!(180);
    r["motion"]=json!({"fps":30,"include":["reverse"],"clips":{
        "reverse":clip("fore_lower_L",json!([[0,0,0,0],[0.5,-150,0,0],[1,-150,0,0]]))
    }});
    r["expectations"]["clips"]=json!(["reverse"]);
    let dir=scratch("inspect-one-bone-fold");
    let (inspect,_,glb)=paired(&dir,&r);
    let event=inspect["events"].as_array().unwrap().iter().find(|e|ordinary(e) && e["bone"]==e["into"] && e["between"][0]==e["between"][1])
        .expect("a real exported same-region same-bone self fold must be drawn");
    witness(&glb,event["clip"].as_str().unwrap(),event);
    picture(&dir,event);
    let (w,_,pixels)=Image::load_png(&std::fs::read(dir.join("inspect/inspect.png")).unwrap()).unwrap();
    let y=28+(event["row"].as_u64().unwrap() as usize-1)*360;
    let colors:Vec<_>=(y..y+360).flat_map(|row|pixels[(row*w+540)*4..(row*w+w)*4].iter().copied()).collect();
    let orange=colors.chunks_exact(4).filter(|p|p[..3]!=[255,241,95] && p[0]>100 && p[0]>p[2].saturating_add(75) && p[1]>p[2].saturating_add(25)).count();
    let blue=colors.chunks_exact(4).filter(|p|p[2]>100 && p[2]>p[0].saturating_add(65) && p[1]>p[0].saturating_add(25)).count();
    assert!(orange>150 && blue>150,"color the two actual skin patches, not merely the witness triangle or ring: {orange}, {blue}");
    std::fs::remove_dir_all(dir).unwrap();
}
