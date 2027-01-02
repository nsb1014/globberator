//! Ordinary recipe previews show authored material color in place, without baking maps.
use gb_core::Recipe;
use gb_tools::render::{render_at, render_one, shared_frame, RenderArgs, Source};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn recipe(material: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("coat", "blank").unwrap();
    r["scale"] = json!({"metersPerUnit":1});
    r["parts"] = json!([{"uid":"horn","part":"prims","mirror":true,"surface":"independent",
        "mount":{"bind":["r0","r1",0.5],"theta":45,"depth":1},
        "params":{"joint":true,"shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.3,0],"r":[0.06,0.02]}]}}]);
    if !material.is_null() { r["material"] = material; }
    r
}
fn dispatch(args: &[&str]) -> Value {
    gb_tools::cmd::dispatch(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
}
fn temp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("globberator-preview-color-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn first_png(result: &Value) -> Vec<u8> {
    std::fs::read(result["files"][0].as_str().unwrap()).unwrap()
}
fn run(p: &Path, out: &Path, clay: bool) -> Value {
    let mut args = vec!["render", p.to_str().unwrap(), "--out", out.to_str().unwrap(), "--views", "front", "--size", "480x360", "--voxel", "0.01"];
    if clay { args.push("--clay"); }
    dispatch(&args)
}
#[test]
fn ordinary_render_color_marks_the_same_location_as_export_and_clay_is_explicit() {
    let d = temp();
    let rpath = d.join("r.json");
    let bare = recipe(Value::Null);
    let ra = RenderArgs { views:vec!["front".into()], width:480,height:360,..Default::default() };
    std::fs::write(&rpath, bare.to_string()).unwrap();
    let plain = run(&rpath, &d.join("plain"), false);
    let plain_clay = run(&rpath, &d.join("plain-clay"), true);
    assert!(plain.get("previewColor").is_none() && plain_clay.get("previewColor").is_none());
    assert_eq!(first_png(&plain), first_png(&plain_clay));

    // Same localized color, three distinct fine pattern definitions. The coarse
    // preview isn't expected to reproduce tiled texels, bump or GLB lighting.
    for pattern in ["scales", "fur", "wrinkles"] {
        let value = recipe(json!({"horn":{"on":"horn","color":[1,0,0],"pattern":pattern,"size":0.05}}));
        std::fs::write(&rpath, value.to_string()).unwrap();
        let drawn = run(&rpath, &d.join(pattern), false);
        assert!(drawn["previewColor"].as_str().unwrap().contains("fine tiled"));
        let clay = run(&rpath, &d.join(format!("{pattern}-clay")), true);
        assert!(clay.get("previewColor").is_none());
        assert_eq!(first_png(&clay), first_png(&plain));
        let r = Recipe::from_value(value).unwrap();
        let mut asset = gb_rig::assemble(&r, &gb_rig::AssembleOptions{voxel:Some(0.01),..Default::default()}).unwrap();
        let original = asset.colors.clone();
        let (colors, roughness) = gb_game::material::preview_material(&asset);
        asset.colors = colors;
        asset.preview_roughness = Some(roughness);
        assert_ne!(asset.colors,original);
        let preview = Source::asset_source(asset,vec![],&r).unwrap();
        let expected = render_one(&preview,"front",None,0.,&ra).unwrap();
        assert_eq!(first_png(&drawn), expected.png(), "{pattern}: command did not draw preview colors");
        let built = gb_tools::build_asset(&r,&gb_tools::BuildOptions{voxel:Some(0.01),texture:256,ao_rays:4,anim:false,..Default::default()}).unwrap();
        let export = Source::from_bytes(&built.glb,0).unwrap();
        // Both representations share a single camera in unscaled recipe units.
        let cam = shared_frame(&preview,Some(&export),"front",ra.width,ra.height).unwrap();
        let a = render_at(&preview,&cam,None,0.,&ra).unwrap();
        let b = render_at(&export,&cam,None,0.,&ra).unwrap();
        let red = |p:&[u8;3]| p[0]>p[1].saturating_add(35) && p[0]>p[2].saturating_add(35);
        let counts = (a.px.iter().filter(|p|red(p)).count(),b.px.iter().filter(|p|red(p)).count());
        let overlap = a.px.iter().zip(&b.px).filter(|(x,y)|red(x)&&red(y)).count();
        assert!(counts.0>100 && counts.1>100 && overlap*2>counts.0.min(counts.1),
            "{pattern}: coarse and baked colored locations should overlap, {counts:?}, common {overlap}");
        // GLB ordinary path remains fully textured.
        let glb_path = d.join(format!("{pattern}.glb"));
        std::fs::write(&glb_path,&built.glb).unwrap();
        let actual = dispatch(&["render","--glb",glb_path.to_str().unwrap(),"--out",d.join(format!("{pattern}-glb")).to_str().unwrap(),"--views","front","--size","480x360"]);
        assert!(actual.get("previewColor").is_none());
        assert_eq!(first_png(&actual),render_one(&export,"front",None,0.,&ra).unwrap().png());
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn ordinary_recipe_preview_exposes_roughness_and_retains_white_surface_detail() {
    let d = std::env::temp_dir().join(format!("globberator-preview-finish-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&d);std::fs::create_dir_all(&d).unwrap();
    let path=d.join("r.json");
    let draw=|name:&str,material:Value,clay:bool|{
        std::fs::write(&path,recipe(material).to_string()).unwrap();
        let r=run(&path,&d.join(name),clay);
        let raw=first_png(&r);
        raw
    };
    let smooth=json!({"finish":{"color":[1.,1.,1.],"roughness":0.15}});
    let rough=json!({"finish":{"color":[1.,1.,1.],"roughness":0.9}});
    let a=draw("smooth",smooth.clone(),false);
    let b=draw("matte",rough.clone(),false);
    assert_ne!(a,b,"roughness edits must affect ordinary colored review");
    assert_eq!(draw("smooth-clay",smooth,true),draw("matte-clay",rough,true));
    // The direct material sampler uses the same layering and roughness units
    // as the bake, not a color trick.
    let r=Recipe::from_value(recipe(json!({"finish":{"roughness":0.2}}))).unwrap();
    let asset=gb_rig::assemble(&r,&gb_rig::AssembleOptions{voxel:Some(0.01),..Default::default()}).unwrap();
    let (colors,roughness)=gb_game::material::preview_material(&asset);
    assert_eq!(colors,asset.colors);
    assert!(roughness.iter().all(|v|(*v-0.2).abs()<1e-6));
    std::fs::remove_dir_all(d).unwrap();
}
