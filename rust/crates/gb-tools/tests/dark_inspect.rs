//! A naturally dark implicated part cannot suppress the raw depth palette.
//! Compare actual lower-detail geometry and corresponding shaded diagnostic
//! pixels after changing only material tone, not the retired part-color art.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use common::{cli,scratch,write_json};
use gb_render::Image;
use serde_json::{json,Value};
use std::path::Path;

fn review(d:&Path,b:&Value,tag:&str,pair:&str,lod:usize)->Option<Value>{
    let out=d.join(format!("{tag}-{lod}-{}",pair.replace(',',"-")));let level=lod.to_string();
    match cli(&["render","--glb",b["glb"].as_str().unwrap(),"--show","overlap","--clip","act",
        "--time","0.5","--between",pair,"--lod",&level,"--size","320x240","--out",out.to_str().unwrap()]) {
        Ok(v)=>Some(v),Err(e) if e.to_string().contains("unknown overlap surface")=>None,
        Err(e)=>panic!("actual LOD{lod} review failed: {e}")
    }
}
fn depth(v:&Value)->f64{v["show"]["measurement"]["peakDepth"].as_f64().unwrap_or(0.)}
fn pixels(v:&Value)->Vec<u8>{
    let file=v["files"][1].as_str().expect("measured close-up");
    let (w,h,p)=Image::load_png(&std::fs::read(file).unwrap()).unwrap();
    let rings:Vec<_>=p.chunks_exact(4).enumerate().filter(|(_,c)|c[..3]==[255,241,95]).map(|(i,_)|(i%w,i/w)).collect();
    assert!(!rings.is_empty(),"actual chosen witness ring absent");
    let x0=rings.iter().map(|p|p.0).min().unwrap().saturating_sub(15);
    let y0=rings.iter().map(|p|p.1).min().unwrap().saturating_sub(15);
    let x1=(rings.iter().map(|p|p.0).max().unwrap()+15).min(w-1);
    let y1=(rings.iter().map(|p|p.1).max().unwrap()+15).min(h-1);
    let mut red=0;
    for y in y0..=y1{for x in x0..=x1{
        let c=&p[4*(y*w+x)..];let (r,g,b)=(c[0] as u16,c[1] as u16,c[2] as u16);
        red+=usize::from(r>55&&2*r>3*g&&2*r>3*b);
    }}
    assert!(red>40,"the actual lower-LOD witness patch must remain colored, not just the marker: {red}");
    p
}
#[test]
fn dark_head_contact_matches_real_lower_lod_depth_and_pixels() {
    let d=scratch("visual-dark-head");
    let mut compared:Vec<(usize,String,Value,Vec<u8>)>=vec![];
    for dark in [false,true] {
        let mut body=bodies::walker("head collision picture");
        if dark {
            for part in body["parts"].as_array_mut().unwrap() {
                if matches!(part["uid"].as_str(),Some("head"|"snout")){part["params"]["tone"]=json!(0.12);}
            }
        }
        body["rig"]["constraints"]["head"]["translation"]=json!([[0,0.25],[-0.12,0],[-0.35,0]]);
        body["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{
            "from":"rest","length":1,"loop":false,"ground":false,
            "tracks":{"bone:head.translation":[[0,0,0,0],[0.5,0.25,-0.12,-0.35],[1,0.25,-0.12,-0.35]]}
        }}});
        body["expectations"]["clips"]=json!(["act"]);
        let tag=if dark{"dark"}else{"light"};let p=d.join(format!("{tag}.json"));write_json(&p,&body);
        let out=d.join(format!("{tag}-built"));
        let b=cli(&["build",p.to_str().unwrap(),"--lods","6000,2500,1200","--texture","128","--ao-rays","4",
            "--out",out.to_str().unwrap()]).unwrap();
        if !dark {
            for lod in [1usize,2] {
                // Resolve the actual measured pair within head/snout instead
                // of the old group label that could name a different region.
                let a=review(&d,&b,tag,"body,head",lod);
                let b_view=review(&d,&b,tag,"body,snout",lod);
                let candidates=[("body,head",a),("body,snout",b_view)];
                let Some((pair,r))=candidates.into_iter().filter_map(|(pair,r)|r.map(|r|(pair,r)))
                    .filter(|(_,r)|depth(r)>0.).max_by(|(_,a),(_,b)|depth(a).total_cmp(&depth(b))) else{continue};
                assert_eq!(r["show"]["lod"],lod);
                let img=pixels(&r);compared.push((lod,pair.into(),r["show"].clone(),img));
            }
            assert!(!compared.is_empty(),"the head/body collision must have an actual lower-LOD witness");
        }else{
            for (lod,pair,old,img) in &compared {
                let r=review(&d,&b,tag,pair,*lod).expect("same actual lower-level pair after tone edit");
                assert_eq!(r["show"],*old,"material color cannot alter measured geometry, pose, or camera");
                assert_eq!(pixels(&r),*img,"diagnostic hue and form shading are independent of authored tone");
            }
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
