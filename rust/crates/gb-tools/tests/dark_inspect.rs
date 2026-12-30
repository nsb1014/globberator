//! A naturally dark implicated part must still receive its diagnostic color.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use gb_render::Image;
use serde_json::{json, Value};

#[test]
fn dark_head_collision_colors_both_parts() {
    let mut compared: Option<(Value,Vec<u8>)>=None;
    for dark in [false,true] {
        let mut body=bodies::walker("head collision picture");
        if dark {
            for part in body["parts"].as_array_mut().unwrap() {
                if matches!(part["uid"].as_str(),Some("head"|"snout")) {
                    part["params"]["tone"]=json!(0.12);
                }
            }
        }
        body["rig"]["constraints"]["head"]["translation"]=json!([[0,0.25],[-0.12,0],[-0.35,0]]);
        body["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{
            "from":"rest","length":1,"loop":false,"ground":false,
            "tracks":{"bone:head.translation":[[0,0,0,0],[0.5,0.25,-0.12,-0.35],[1,0.25,-0.12,-0.35]]}
        }}});
        body["expectations"]["clips"]=json!(["act"]);
        let recipe=Recipe::from_value(body).unwrap();
        let dir=std::env::temp_dir().join(format!("gb-dark-head-picture-{dark}-{}",std::process::id()));
        gb_tools::inspect::inspect(&recipe,&dir,None,12).unwrap();
        let report:Value=serde_json::from_slice(&std::fs::read(dir.join("inspect.json")).unwrap()).unwrap();
        let event=report["events"].as_array().unwrap().iter().find(|e|
            e["metric"]=="exported touch maximum" &&
            e["group"]==json!(["body","head"]))
            .expect("stock walker must really have the exported head/body collision");
        assert!(event["lod"].as_u64().unwrap()>0,"this stock fixture must draw an actual lower-tier representative");
        let row=event["row"].as_u64().unwrap() as usize;
        let (w,_,pixels)=Image::load_png(&std::fs::read(dir.join("inspect.png")).unwrap()).unwrap();
        let start=(28+(row-1)*360)*w*4;
        let colors=&pixels[start..start+360*w*4];
        let is_orange=|p: &[u8]|p[0]>60 && p[0]>p[2].saturating_add(40) && p[1]>p[2].saturating_add(15);
        let is_blue=|p: &[u8]|p[2]>60 && p[2]>p[0].saturating_add(35) && p[1]>p[0].saturating_add(15);
        let orange=colors.chunks_exact(4).filter(|p|is_orange(p)).count();
        let blue=colors.chunks_exact(4).filter(|p|is_blue(p)).count();
        assert!(orange>1000 && blue>500,
            "both actual parts must be colored, not just a marker (dark={dark}, orange={orange}, blue={blue})");

        // Changing only the head/snout tones must not change overlap, pose,
        // level or camera. Match corresponding pixels across the two
        // pictures. The broad head patch turns a deeper blue; the already
        // dark eye/nose landmarks stay deep blue, not grey or recolored to
        // the bright skull tone. This is relative evidence, not a golden
        // pixel position tied to one camera.
        if let Some((flags, normal))=compared.take() {
            assert_eq!(report["overlapFindings"],flags);
            let mut deeper=0;
            let mut stable_dark=0;
            for (a,b) in normal.chunks_exact(4).zip(colors.chunks_exact(4)) {
                if is_blue(a) && is_blue(b) {
                    if a[2]>b[2].saturating_add(15) { deeper+=1; }
                    if a[2]<160 && a[..3].iter().zip(&b[..3]).all(|(x,y)|x.abs_diff(*y)<=3) {
                        stable_dark+=1;
                    }
                }
            }
            assert!(deeper>300,"dark skin on the implicated head must get a darker diagnostic blue, not disappear: {deeper}");
            assert!(stable_dark>10,"already-dark eye/nose landmarks must retain their deeper blue: {stable_dark}");
        } else {
            compared=Some((report["overlapFindings"].clone(),colors.to_vec()));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
