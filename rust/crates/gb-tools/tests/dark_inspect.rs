//! A naturally dark implicated part must still receive its diagnostic color.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use gb_render::Image;
use serde_json::json;

#[test]
fn dark_head_collision_colors_both_parts() {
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
        let report=gb_tools::inspect::inspect(&recipe,&dir,None,12).unwrap();
        let event=report["events"].as_array().unwrap().iter().find(|e|
            e["kind"]=="collision" &&
            e["bone"]=="chest" && e["into"]=="head")
            .expect("stock walker must really have a head/chest collision");
        let row=event["row"].as_u64().unwrap() as usize;
        let (w,_,pixels)=Image::load_png(&std::fs::read(dir.join("inspect.png")).unwrap()).unwrap();
        let start=(28+(row-1)*360)*w*4;
        let colors=&pixels[start..start+360*w*4];
        let orange=colors.chunks_exact(4).filter(|p|p[0]>60 && p[0]>p[2].saturating_add(40) && p[1]>p[2].saturating_add(15)).count();
        let blue=colors.chunks_exact(4).filter(|p|p[2]>60 && p[2]>p[0].saturating_add(35) && p[1]>p[0].saturating_add(15)).count();
        // The named head includes the skull AND separate snout, not just the
        // representative region. Count a meaningful patch, not an isolated pixel.
        assert!(orange>1000 && blue>6000,
            "both diagnostic parts must be colored, including the snout (dark={dark}, orange={orange}, blue={blue})");
        // In this fixed stock side detail, the eye and nose should retain a
        // darker blue than their nearby skull and snout. Use small pixel
        // neighborhoods and relative lightness, not golden RGB values.
        let mean_blue = |x: usize, y: usize| {
            let mut sum=0u32;
            for j in y-3..=y+3 { for i in x-3..=x+3 { sum+=colors[(j*w+i)*4+2] as u32; } }
            sum/49
        };
        let eye=mean_blue(836,136);
        let skull=mean_blue(840,115);
        let nose=mean_blue(893,155);
        let snout=mean_blue(880,151);
        assert!(eye+12<skull && nose+12<snout,
            "dark eye/nose landmarks disappeared (dark={dark}, eye={eye}, skull={skull}, nose={nose}, snout={snout})");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
