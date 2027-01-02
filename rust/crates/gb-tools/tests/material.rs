//! The `material` layers, read back from the baked textures.
use gb_core::Recipe;
use gb_gltf::Glb;
use gb_tools::pipeline::BuildResult;
use serde_json::{json, Value};

fn recipe(material: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("coat", "blank").unwrap();
    r["parts"] = json!([{"uid": "horn", "part": "prims", "mirror": true, "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 45, "depth": 1},
        "params": {"joint": true, "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.3, 0], "r": [0.06, 0.02]}]}}]);
    if !material.is_null() { r["material"] = material; }
    r
}

fn build(r: &Value) -> anyhow::Result<BuildResult> {
    gb_tools::build_asset(&Recipe::from_value(r.clone())?, &gb_tools::BuildOptions { texture: 512, ao_rays: 4, anim: false, ..Default::default() })
}

fn pixels(b: &BuildResult, kind: &str) -> Vec<[u8; 4]> {
    let png = &b.textures.iter().find(|(k, _)| k.ends_with(&format!("_{kind}.png"))).unwrap().1;
    let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    r.next_frame(&mut buf).unwrap();
    buf.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
}

fn share(p: &[[u8; 4]], of: impl Fn(&[u8; 4]) -> bool) -> f64 { p.iter().filter(|p| of(p)).count() as f64 / p.len() as f64 }

/// How rough the baked bumps are: the mean step in the normal between neighbors.
fn bumps(b: &BuildResult) -> f64 {
    let n = pixels(b, "normal");
    n.windows(2).map(|w| (0..2).map(|k| (w[0][k] as f64 - w[1][k] as f64).abs()).sum::<f64>()).sum::<f64>() / n.len() as f64
}

#[test]
fn color_and_roughness_go_where_they_are_put() {
    let plain = build(&recipe(Value::Null)).unwrap();
    let b = build(&recipe(json!({"horn": {"on": "horn", "color": [1, 0, 0], "roughness": 0.2}}))).unwrap();
    let red = |p: &[u8; 4]| p[0] > 200 && p[1] < 20 && p[2] < 20;
    let (color, orm) = (pixels(&b, "basecolor"), pixels(&b, "orm"));
    assert_eq!(share(&pixels(&plain, "basecolor"), red), 0.0);
    let on = share(&color, red);
    assert!(on > 0.02 && on < 0.6, "{on}");
    for (c, o) in color.iter().zip(&orm) { if red(c) { assert!(o[1] < 60, "{o:?}"); } }
    assert!(share(&orm, |o| o[1] == 217) > 0.1);
    // The shape, the layout of the texture and its bumps are as without.
    assert_eq!(pixels(&b, "normal"), pixels(&plain, "normal"));
    assert_eq!(b.report["game"]["lods"], plain.report["game"]["lods"]);
}

#[test]
fn patterns_make_bumps_that_plain_covers_and_a_tint_keeps() {
    let of = |m: Value| build(&recipe(m)).unwrap();
    let clay = bumps(&of(Value::Null));
    for pattern in ["scales", "fur", "wrinkles"] {
        let coat = json!({"color": [0.5, 0.5, 0.5], "pattern": pattern, "size": 0.05});
        let bare = of(json!({"coat": coat}));
        let row = &bare.report["game"]["material"]["layers"][0];
        assert!(row["tiles"].as_u64().unwrap() > 20 && row["covers"] == 1.0 && row["texelsAcross"].as_f64().unwrap() > 1.0, "{row}");
        assert!(bumps(&bare) > 1.5 * clay + 0.2, "{pattern}: {} {clay}", bumps(&bare));
        let tint = of(json!({"coat": coat, "tint": {"color": [0, 0, 1]}}));
        assert_eq!(pixels(&tint, "normal"), pixels(&bare, "normal"));
        assert!(share(&pixels(&tint, "basecolor"), |p| p[0] < 5 && p[2] > 100) > 0.5);
        let smooth = of(json!({"coat": coat, "over": {"pattern": "plain"}}));
        assert!((bumps(&smooth) - clay).abs() < 0.05, "{} {clay}", bumps(&smooth));
        // The same recipe bakes the same file.
        assert_eq!(of(json!({"coat": coat})).glb, bare.glb);
    }
}

#[test]
fn material_reports_actual_texel_width() {
    let b = build(&recipe(json!({"fine": {"pattern": "scales", "size": 0.006}, "fit": {"pattern": "scales", "size": 0.2}}))).unwrap();
    let layers=b.report["game"]["material"]["layers"].as_array().unwrap();
    let width=|n:&str|layers.iter().find(|l|l["name"]==n).unwrap()["texelsAcross"].as_f64().unwrap();
    assert!(width("fine")<4. && width("fit")>=4., "{layers:?}");
}

#[test]
fn mistakes_are_named() {
    for (m, say) in [
        (json!({"a": {"pattern": "feathers", "size": 1}}), "no pattern"),
        (json!({"a": {"pattern": "scales"}}), "needs a size"),
        (json!({"a": {"color": [255, 0, 0]}}), "from 0 to 1"),
        (json!({"a": {"color": [1, 0, 0], "size": 0.1}}), "does nothing without tiles"),
        (json!({"a": {}}), "changes nothing"),
        (json!({"a": {"aoStrength": -0.1}}), "aoStrength must be a number from 0 to 1"),
        (json!({"a": {"aoStrength": 1.1}}), "aoStrength must be a number from 0 to 1"),
        (json!({"a": {"aoStrength": "none"}}), "aoStrength must be a number from 0 to 1"),
        (json!({"a": {"aoStrength": null}}), "aoStrength must be a number from 0 to 1"),
        (json!({"aoStrength": 0}), "a material layer is an object"),
        (json!({"a": {"on": "tusk", "color": [1, 0, 0]}}), "no region \"tusk\""),
        (json!({"a": {"color": [1, 0, 0], "falloff": 0.1}}), "without a mask"),
        (json!({"a": {"colour": [1, 0, 0]}}), "colour"),
        (json!({"a": {"pattern": "scales", "size": 0.0002}}), "Raise size"),
    ] {
        let e=build(&recipe(m.clone())).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        let (code,path)=match say {"no pattern"=>("recipe.invalidField","/material/a/pattern"),"needs a size"=>("recipe.invalidField","/material/a/size"),"from 0 to 1"=>("recipe.invalidField","/material/a/color"),"does nothing without tiles"=>("recipe.invalidField","/material/a/size"),"changes nothing"=>("recipe.invalidField","/material/a"),"aoStrength must be a number from 0 to 1"=>("recipe.invalidField","/material/a/aoStrength"),"a material layer is an object"=>("recipe.invalidField","/material/aoStrength"),"no region \"tusk\""=>("recipe.invalidField","/material/a/on"),"without a mask"=>("recipe.invalidField","/material/a/falloff"),"colour"=>("recipe.unknownField","/material/a/colour"),_=>("material.tileBudget","/material/a/size")};
        assert_eq!((d.code,d.path.as_str()),(code,path));assert!(d.allowed.is_object());if say=="needs a size" {assert!(d.received.is_none());}else if say=="Raise size"{assert!(d.received.as_ref().unwrap()["tiles"].as_f64().unwrap()>d.allowed["tiles"]["maximum"].as_f64().unwrap());}else{assert!(d.received.is_some());}
    }
}

/// A plate fixed to the body and a separate one, `gap` apart, facing the same way.
fn plates(gap: f64, material: Value) -> BuildResult {
    let mut r = recipe(material);
    let plate = |uid: &str, surface: &str, up: f64| json!({"uid": uid, "part": "prims", "surface": surface, "mount": {"bind": ["r0", "r1", 0.5], "theta": 90, "depth": 1},
        "params": {"joint": true, "offset": [0, 0.3, 0], "shapes": [{"type": "plate", "length": 0.4, "width": 0.3, "center": [0, 0, up]}]}});
    r["parts"] = json!([plate("fixed", "independent", 0.0), plate("tag", "separate", gap)]);
    build(&r).unwrap()
}

#[test]
fn surfaces_that_lie_together_keep_their_own_material() {
    let both = json!({"a": {"on": "fixed", "color": [1, 0, 0], "roughness": 0.1}, "b": {"on": "tag", "color": [0, 0, 1], "roughness": 0.5}});
    for gap in [0.0, 0.002] {
        let b = plates(gap, both.clone());
        let g = Glb::parse(&b.glb).unwrap();
        let (color, orm) = (pixels(&b, "basecolor"), pixels(&b, "orm"));
        let regions = g.json["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().clone();
        let mut seen = [0, 0];
        for n in g.json["nodes"].as_array().unwrap().iter().filter(|n| n["name"].as_str().is_some_and(|n| n.ends_with("_LOD0"))) {
            let p = &g.json["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0];
            let read = |v: &Value| g.read(v.as_u64().unwrap() as usize).unwrap().0;
            let (uv, region, index) = (read(&p["attributes"]["TEXCOORD_0"]), read(&p["attributes"]["_REGION"]), read(&p["indices"]));
            for t in index.chunks_exact(3) {
                let which = match regions[region[t[0] as usize] as usize].as_str().unwrap() { "fixed" => 0, "tag" => 1, _ => continue };
                // Its middle, in the texture. A triangle under a texel wide has no texel of its own.
                let q = [0, 1].map(|k| t.iter().map(|&v| uv[2 * v as usize + k]).sum::<f64>() / 3.0 * 512.0);
                let e = |i: usize| [0, 1].map(|k| uv[2 * t[i] as usize + k] * 512.0);
                let ([a, b], [c, d], [x, y]) = (e(0), e(1), e(2));
                if ((c - a) * (y - b) - (x - a) * (d - b)).abs() < 8.0 { continue; }
                let at = q[1] as usize * 512 + q[0] as usize;
                let (c, o) = (color[at], orm[at]);
                assert!(if which == 0 { c[0] > 240 && c[2] < 15 && o[1] < 35 } else { c[2] > 240 && c[0] < 15 && (o[1] as i32 - 128).abs() < 9 }, "gap {gap}, {}: {c:?} {o:?}", ["fixed", "tag"][which]);
                seen[which] += 1;
            }
        }
        assert!(seen[0] > 10 && seen[1] > 10, "{seen:?}");
        // One coat over both sets as many tiles on each as it would alone.
        let tiles = |on: Value| plates(gap, json!({"coat": {"on": on, "pattern": "scales", "size": 0.04}})).report["game"]["material"]["layers"][0]["tiles"].as_f64().unwrap();
        let (one, two) = (tiles(json!("tag")), tiles(json!(["fixed", "tag"])));
        assert!(two > 1.9 * one && two < 2.1 * one, "{one} {two}");
    }
}

#[test]
fn a_texel_that_misses_the_clay_is_painted_too() {
    let r = Recipe::from_value(recipe(json!({"all": {"color": [0, 1, 0], "roughness": 0.3, "aoStrength": 0}}))).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let dense = gb_game::lod::Dense { positions: &asset.positions, normals: &asset.normals, indices: &asset.indices, skin_index: &asset.skin_index, skin_weight: &asset.skin_weight, locked: None, shapes: vec![], rings: &Default::default() };
    let (mut lods, _) = gb_game::build_lods(&dense, &[3000], 256).unwrap();
    let l = &mut lods[0];
    l.tangents = gb_game::mikk_tangents(&l.positions, &l.normals, &l.uvs, &l.indices).0;
    // Far from the clay, so that no ray finds it.
    for p in l.positions.chunks_exact_mut(3) { p[0] += 100.0; }
    let surface = gb_game::bake::surfaces(&asset);
    let mut coat = gb_game::material::Coat::new(&asset, &surface, asset.bones.len(), 1.0, asset.ground).unwrap();
    let maps = gb_game::bake_maps(&gb_game::bake::DenseRef { positions: &asset.positions, normals: &asset.normals, colors: &asset.colors, indices: &asset.indices, host: asset.indices.len(), host_vertices: asset.vertex_count(), surface: &surface }, &lods[0], 256, 4, 0.85, coat.as_mut()).unwrap();
    let invalid = gb_game::bake_maps(&gb_game::bake::DenseRef { positions: &asset.positions, normals: &asset.normals, colors: &asset.colors, indices: &asset.indices, host: asset.indices.len(), host_vertices: asset.vertex_count(), surface: &surface }, &lods[0], 256, 1025, 0.85, coat.as_mut()).err().expect("unsafe direct bake allocation was accepted");
    let d=invalid.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("build.aoRaysRange","--ao-rays"));assert_eq!(d.received.as_ref(),Some(&json!(1025)));assert_eq!(d.allowed["maximum"],1024);
    assert!(maps.stats["missRate"] == 1.0 && maps.stats["unmappedTexels"].as_u64().unwrap() > 1000, "{}", maps.stats);
    assert!(maps.color.chunks_exact(4).all(|c| c[0] < 5 && c[1] > 250 && c[2] < 5));
    assert!(maps.orm.chunks_exact(4).all(|o| o[0]==255), "fallback AO did not receive the layer");
    let rough = maps.orm.chunks_exact(4).zip(maps.normal.chunks_exact(4)).filter(|(o, _)| (o[1] as i32 - 77).abs() < 2).count();
    assert!(rough >= maps.stats["texels"].as_u64().unwrap() as usize, "{rough}");
}

#[test]
fn patches_break_a_layer_up_by_their_share_and_streaks_run_down() {
    let of = |patches: Value| build(&recipe(json!({"blotch": {"color": [1, 0, 0], "patches": patches}}))).unwrap();
    let red = |b: &BuildResult| { let p = pixels(b, "basecolor"); share(&p, |p| p[0] > 150 && p[1] < 90) };
    let all = red(&build(&recipe(json!({"blotch": {"color": [1, 0, 0]}}))).unwrap());
    let few = red(&of(json!({"size": 0.1, "share": 0.25, "edge": 0}))) / all;
    let many = red(&of(json!({"size": 0.1, "share": 0.75, "edge": 0}))) / all;
    assert!((0.1..0.45).contains(&few) && (0.55..0.92).contains(&many), "{few} {many}");
    // The same each time, and another seed is another set.
    let one = of(json!({"size": 0.1}));
    assert_eq!(one.glb, of(json!({"size": 0.1})).glb);
    assert_ne!(one.glb, of(json!({"size": 0.1, "seed": 2})).glb);
    // Drawn out downward, so it changes faster across than along.
    let r = Recipe::from_value(recipe(json!({"wet": {"roughness": 0.1, "patches": {"size": 0.05, "length": 0.6, "edge": 1}}}))).unwrap();
    let cover = &gb_rig::layout(&r).unwrap().material[0];
    let change = |d: [f64; 3]| (0..400).map(|i| { let p = [0.013 * (i % 20) as f64, 0.017 * (i / 20) as f64, 0.011 * (i % 7) as f64]; (cover.weight(p, "body") - cover.weight([p[0] + d[0], p[1] + d[1], p[2] + d[2]], "body")).abs() }).sum::<f64>();
    assert!(change([0.02, 0.0, 0.0]) > 3.0 * change([0.0, 0.02, 0.0]));
    for (patches, says) in [(json!({}), "patches need a size"), (json!({"size": 0.1, "shares": 1}), "shares"), (json!({"size": 0.1, "along": [0, 0, 0]}), "along is a direction")] {
        let e=build(&recipe(json!({"blotch":{"color":[1,0,0],"patches":patches}}))).err().expect("it built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,field)=match says{"patches need a size"=>("recipe.invalidField","size"),"shares"=>("recipe.unknownField","shares"),_=>("recipe.invalidField","along")};assert_eq!(d.code,code);assert_eq!(d.path,format!("/material/blotch/patches/{field}"));assert!(d.allowed.is_object());
    }
}

/// A share holds on the skin the layer lies on, even where that is smaller than
/// one patch, and the report says how much really shows.
#[test]
fn a_share_holds_on_a_small_area_and_soft_edges_are_measured() {
    let of = |patches: Value, small: bool| {
        let mut l = json!({"color": [1, 0, 0], "patches": patches});
        if small { l["on"] = json!("horn"); }
        build(&recipe(json!({"spot": l}))).unwrap().report["game"]["material"]["layers"][0].clone()
    };
    let n = |row: &Value, key: &str| row[key].as_f64().unwrap();
    for seed in 0..4 {
        for (small, size) in [(false, 0.1), (true, 0.8)] {
            let row = of(json!({"size": size, "share": 0.4, "edge": 0, "seed": seed}), small);
            assert!((n(&row, "patchShare") - 0.4).abs() < 0.03, "{seed} {small}: {row}");
        }
    }
    // Under a wide soft edge far more skin is touched than fully shows.
    let row = of(json!({"size": 0.1, "share": 0.4, "edge": 1}), false);
    assert!(n(&row, "covers") > n(&row, "shows") + 0.15, "{row}");
    assert!((n(&row, "shows") - n(&row, "patchShare")).abs() < 0.002 && (0.25..0.55).contains(&n(&row, "shows")), "{row}");
}

// Two independent procedural bodies: a recessed eye under a brow, and folded
// forelimbs near the trunk. Read the actual embedded ORM, not an intermediate
// CPU array or the renderer's indirect/cast-shadow result.
#[path = "common/bodies.rs"]
mod bodies;

fn ao_body(eye: bool) -> Value {
    let mut r = bodies::walker(if eye { "AO diagnostic deep eye" } else { "AO diagnostic tucked limb" });
    if eye {
        let e = &mut r["parts"][3]["params"];
        e["radii"] = json!([0.027,0.028,0.025]);
        e["offset"] = json!([0.09,0.06,0.15]);
        e["tone"] = json!(0.68);
        e["blend"] = json!(0.003);
        r["parts"].as_array_mut().unwrap().push(json!({"uid":"brow","part":"blob","on":"head",
            "params":{"radii":[0.042,0.023,0.058],"offset":[0.103,0.097,0.155],"tone":0.68,"blend":0.008}}));
        r["material"] = json!({"uniform_clay":{"color":[0.66,0.57,0.43],"roughness":0.85}});
    } else {
        r["limbs"][0]["segments"] = json!([[0.015,-0.20,-0.11],[-0.015,-0.10,0.03],[0.015,0.06,0.075]]);
        r["limbs"][0]["radii"] = json!([0.085,0.07,0.052,0.042]);
        r["material"] = json!({"uniform_clay":{"color":[0.58,0.65,0.48],"roughness":0.85}});
    }
    r
}

fn ao_build(r: &Value, texture: usize) -> BuildResult {
    gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(),
        &gb_tools::BuildOptions { texture, triangles:vec![10000,5000,2000], anim:false,
            ao_rays:32, ..Default::default() }).unwrap()
}

fn image_payload<'a>(g: &'a Glb, texture: &Value) -> &'a [u8] {
    let i = texture["index"].as_u64().unwrap() as usize;
    let source = g.json["textures"][i]["source"].as_u64().unwrap() as usize;
    let view = &g.json["bufferViews"][g.json["images"][source]["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
    &g.bin[start..start+view["byteLength"].as_u64().unwrap() as usize]
}

fn embedded_orm(g: &Glb) -> (usize, Vec<[u8;4]>) {
    let m = &g.json["materials"][0];
    assert_eq!(m["occlusionTexture"]["index"],m["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"]);
    let mut read = png::Decoder::new(std::io::Cursor::new(image_payload(g,&m["occlusionTexture"]))).read_info().unwrap();
    let mut buf = vec![0;read.output_buffer_size()];
    let info = read.next_frame(&mut buf).unwrap();
    assert_eq!(info.width,info.height);
    (info.width as usize,buf.chunks_exact(4).map(|p| [p[0],p[1],p[2],p[3]]).collect())
}

fn only_ao_differs(a: &Glb,b: &Glb) {
    for k in ["meshes","nodes","skins","animations","materials","textures"] {
        assert_eq!(a.json[k],b.json[k],"{k} changed");
    }
    for (i,_) in a.json["accessors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(a.read(i).unwrap(),b.read(i).unwrap(),"accessor {i} changed");
    }
    let m = &a.json["materials"][0];
    for texture in [&m["normalTexture"],&m["pbrMetallicRoughness"]["baseColorTexture"]] {
        assert_eq!(image_payload(a,texture),image_payload(b,texture));
    }
    let (_,aa)=embedded_orm(a);let (_,bb)=embedded_orm(b);
    assert_eq!(aa.len(),bb.len());
    assert!(aa.iter().zip(&bb).all(|(x,y)|x[1..]==y[1..]),"roughness, metalness or alpha changed");
}

/// Centroids of fully region-owned triangles in the UV chart. All levels
/// retain their own mesh, but must sample the same exported ORM atlas.
fn region_texels(g: &Glb, mesh: &Value, region: &str, size: usize) -> Vec<usize> {
    let regions = g.json["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap();
    let want = regions.iter().position(|v|v==region).unwrap() as f64;
    let mut out=vec![];
    for p in mesh["primitives"].as_array().unwrap() {
        let m=&g.json["materials"][p["material"].as_u64().unwrap() as usize];
        assert_eq!(m["occlusionTexture"],g.json["materials"][0]["occlusionTexture"]);
        let read=|v:&Value|g.read(v.as_u64().unwrap() as usize).unwrap().0;
        let (uv,ids,index)=(read(&p["attributes"]["TEXCOORD_0"]),read(&p["attributes"]["_REGION"]),read(&p["indices"]));
        for tri in index.chunks_exact(3) {
            if !tri.iter().all(|v| ids[*v as usize]==want) { continue; }
            let q=[0,1].map(|k| {
                let u=tri.iter().map(|v|uv[2*(*v as usize)+k]).sum::<f64>()/3.0;
                ((u*size as f64).floor() as usize).min(size-1)
            });
            out.push(q[1]*size+q[0]);
        }
    }
    out
}

#[test]
fn ao_strength_is_local_in_exported_orm_on_both_sides_and_all_lods() {
    for eye in [true,false] {
        let r=ao_body(eye);
        let base=ao_build(&r,1024);
        let mut explicit=r.clone();
        explicit["material"]["uniform_clay"]["aoStrength"]=json!(1);
        assert_eq!(base.glb,ao_build(&explicit,1024).glb,"explicit default changed exported bytes");

        let mut global=r.clone();
        global["material"]["open"]=json!({"aoStrength":0});
        let global=ao_build(&global,1024);
        let g=Glb::parse(&base.glb).unwrap();
        let open=Glb::parse(&global.glb).unwrap();
        only_ao_differs(&g,&open);
        assert!(embedded_orm(&open).1.iter().all(|p|p[0]==255));
        let mut half=r.clone();
        half["material"]["half"]=json!({"aoStrength":0.5});
        let half=ao_build(&half,1024);
        let half=Glb::parse(&half.glb).unwrap();
        only_ao_differs(&g,&half);
        let (_,before)=embedded_orm(&g);
        let (_,after)=embedded_orm(&half);
        assert!(before.iter().zip(&after).all(|(a,b)|
            (b[0] as f64-(255.0+a[0] as f64)*0.5).abs()<=1.0));

        let target=if eye {"brow"} else {"fore"};
        let mut local=r.clone();
        local["material"]["open"]=json!({"on":target,"aoStrength":0});
        let local=ao_build(&local,1024);
        let changed=Glb::parse(&local.glb).unwrap();
        only_ao_differs(&g,&changed);
        let (size,old)=embedded_orm(&g);
        let (_,new)=embedded_orm(&changed);
        assert!(new.iter().zip(&old).all(|(n,o)|n[0]>=o[0]),"AO-only layer darkened texels");
        let meshes=g.json["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(),3);
        for m in meshes {
            for side in ["L","R"] {
                let region=format!("{target}_{side}");
                let p=region_texels(&g,m,&region,size);
                assert!(!p.is_empty() && p.iter().any(|&i|new[i][0] as i32-old[i][0] as i32>5),
                    "{} {region} didn't brighten",m["name"]);
                let outside=region_texels(&g,m,&format!("hind_{side}"),size);
                assert!(!outside.is_empty() && outside.iter().all(|&i|new[i][0]==old[i][0]),
                    "{} unaffected hindlimb changed",m["name"]);
            }
        }
    }
}

#[test]
fn ao_only_layers_blend_masks_protect_and_stack_like_roughness() {
    let mut r=ao_body(false);
    r["material"]["uniform_clay"]["roughness"]=json!(1);
    let base=ao_build(&r,512);
    // A bounded soft mask over the folded front legs, with the right side
    // protected. A roughness-only twin reveals exactly how much of the same
    // layer shows at each texel, including falloff and protection.
    let mask=json!({"on":"fore","mask":{"sphere":[0,0.48,0.12]},"radius":0.20,"falloff":0.10,
        "protect":[{"region":"fore_R","band":0.025}],"strength":0.75});
    let mut rough=r.clone();
    rough["material"]["masked"]=mask.clone();
    rough["material"]["masked"]["roughness"]=json!(0);
    let rough=ao_build(&rough,512);
    let mut partial=r.clone();
    partial["material"]["masked"]=mask.clone();
    partial["material"]["masked"]["aoStrength"]=json!(0);
    let partial=ao_build(&partial,512);
    let mut stack=r.clone();
    stack["material"]["open"]=json!({"aoStrength":0});
    stack["material"]["masked"]=mask.clone();
    stack["material"]["masked"]["aoStrength"]=json!(1);
    // An intervening tint or a zero-weight AO layer must not reset the stack.
    stack["material"]["tint"]=json!({"color":[0.58,0.65,0.48]});
    stack["material"]["hidden"]=json!({"aoStrength":1,"strength":0});
    let stack=ao_build(&stack,512);
    let a=Glb::parse(&base.glb).unwrap();
    let b=Glb::parse(&partial.glb).unwrap();
    let c=Glb::parse(&stack.glb).unwrap();
    only_ao_differs(&a,&b);
    only_ao_differs(&a,&c);
    let (_,base)=embedded_orm(&a);
    let (_,rough)=embedded_orm(&Glb::parse(&rough.glb).unwrap());
    let (_,partial)=embedded_orm(&b);
    let (_,stack)=embedded_orm(&c);
    let mut soft_samples=0;
    let size=512;
    let mut compared=0;
    for m in a.json["meshes"].as_array().unwrap() {
        for side in ["L","R"] {
            for i in region_texels(&a,m,&format!("fore_{side}"),size) {
                let blocked=255.0-base[i][0] as f64;
                let show=1.0-rough[i][1] as f64/255.0;
                if blocked>10.0 {
                    compared+=1;
                    if show>0.02 && show<0.73 { soft_samples+=1; }
                    assert!((partial[i][0] as f64-(base[i][0] as f64+blocked*show)).abs()<=2.0);
                    assert!((stack[i][0] as f64-(255.0-blocked*show)).abs()<=2.0);
                }
            }
        }
    }
    assert!(compared>10);
    assert!(soft_samples>10,"no meaningful soft/partially occluded samples");
    // Check that the protection actually leaves dark AO on the opposite
    // limb even though the same world-space mask spans both.
    let m=&a.json["meshes"][0];
    let avg=|side:&str| {
        let ids=region_texels(&a,m,&format!("fore_{side}"),size);
        ids.iter().map(|&i|255.0-rough[i][1] as f64).sum::<f64>()/ids.len() as f64
    };
    assert!(avg("L")>avg("R")+10.0);
}

#[test]
fn ao_strength_is_findable_from_shadow_language() {
    for query in ["dark patch AO shadow", "ambient occlusion", "aoStrength"] {
        let found=gb_tools::actions::find(query,5,None,None).unwrap();
        assert!(found["found"].as_array().unwrap().iter().any(|v|v["recipeField"]=="material.aoStrength"),"{query}: {found}");
    }
}

#[test]
fn cover_does_not_bake_shadows_into_host_or_from_omitted_pieces() {
    use gb_game::{bake::{DenseRef, surfaces, vertex_ao}, bvh::Bvh};
    let plain=Recipe::from_value(recipe(Value::Null)).unwrap();
    let host=gb_rig::assemble(&plain,&Default::default()).unwrap();
    let mut covered_recipe=plain.0.clone();
    // Deliberately long plates: a cover's extent must not increase the
    // body's AO horizon or projection cage.
    covered_recipe["cover"]=json!({"test":{"on":"body","spacing":0.02,"count":12,"seed":7,
        "params":{"shapes":[{"type":"plate","length":1.8,"width":0.12,"segments":[2,2]}]}}});
    let covered=gb_rig::assemble(&Recipe::from_value(covered_recipe).unwrap(),&Default::default()).unwrap();
    assert!(covered.cover.len()>1);
    assert_eq!(covered.cover[0].vertices.start,host.vertex_count());
    assert_eq!(covered.cover[0].indices.start,host.indices.len());
    let ring=Default::default();
    let dense=gb_game::lod::Dense {positions:&host.positions,normals:&host.normals,indices:&host.indices,
        skin_index:&host.skin_index,skin_weight:&host.skin_weight,locked:None,shapes:vec![],rings:&ring};
    let (mut lods,_)=gb_game::build_lods(&dense,&[3000],256).unwrap();
    let low=&mut lods[0];
    low.tangents=gb_game::mikk_tangents(&low.positions,&low.normals,&low.uvs,&low.indices).0;
    let hs=surfaces(&host);
    let cs=surfaces(&covered);
    let (hv,hi)=(host.vertex_count(),host.indices.len());
    let base=DenseRef{positions:&host.positions,normals:&host.normals,colors:&host.colors,indices:&host.indices,
        host:hi,host_vertices:hv,surface:&hs};
    let all=DenseRef{positions:&covered.positions,normals:&covered.normals,colors:&covered.colors,indices:&covered.indices,
        host:hi,host_vertices:hv,surface:&cs};
    let first=&covered.cover[0];
    let shown=&covered.indices[..first.indices.end];
    let partial=DenseRef{indices:shown,..all};
    let baseline=gb_game::bake_maps(&base,low,256,8,0.85,None).unwrap();
    // Identical body UVs and source positions isolate shading from the
    // separately tested change in atlas packing when more charts are added.
    for from in [&all,&partial] {
        let maps=gb_game::bake_maps(from,low,256,8,0.85,None).unwrap();
        assert_eq!(maps.orm,baseline.orm,"cover shadowed host");
        assert_eq!(maps.color,baseline.color,"cover changed host color");
        assert_eq!(maps.normal,baseline.normal,"cover changed host normal");
    }
    let none=DenseRef{indices:&covered.indices[..hi],..all};
    let maps=gb_game::bake_maps(&none,low,256,8,0.85,None).unwrap();
    assert_eq!(maps.orm,baseline.orm);
    assert_eq!(maps.normal,baseline.normal);
    assert_eq!(maps.color,baseline.color);
    // Removing omitted pieces' vertices as well as their faces produces the
    // same AO on the retained piece. This catches a horizon based on all
    // (including omitted) positions, not merely ray hits on omitted faces.
    let end=first.vertices.end;
    let trimmed=DenseRef {positions:&covered.positions[..3*end],normals:&covered.normals[..3*end],
        colors:&covered.colors[..3*end],indices:shown,host:hi,host_vertices:hv,surface:&cs[..end]};
    let mut farther=covered.positions.clone();
    for p in farther[3*end..].chunks_exact_mut(3) {p[0]+=100.0;}
    let omitted_far=DenseRef{positions:&farther,..partial};
    let ao1=vertex_ao(&omitted_far,&Bvh::new(omitted_far.positions,omitted_far.indices),8).unwrap();
    let ao2=vertex_ao(&trimmed,&Bvh::new(trimmed.positions,trimmed.indices),8).unwrap();
    assert_eq!(&ao1[..end],ao2.as_slice());
    assert!(DenseRef{host:0,..all}.validate().is_err());
    assert!(DenseRef{host_vertices:0,..all}.validate().is_err());
}

#[test]
fn paired_material_uses_both_frames_and_refuses_fixed_side() {
    let mut r = recipe(json!({"paired":{"on":"horn","color":[1,0,0],"pair":true,
        "frame":{"joint":"horn"},"mask":{"sphere":[0,0.12,0],"radius":0.12},"falloff":0.001}}));
    // Horn origins are 0.30 units apart: neither 0.12-radius mask reaches the other side.
    r["parts"][0]["mount"]["theta"]=json!(0);
    let b = build(&r).unwrap();
    let g = Glb::parse(&b.glb).unwrap();
    let color = pixels(&b,"basecolor");
    let regions = g.json["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap();
    let mut seen = [0,0];
    for n in g.json["nodes"].as_array().unwrap().iter().filter(|n| n["name"].as_str().is_some_and(|n| n.ends_with("_LOD0"))) {
        let p = &g.json["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let read = |v:&Value| g.read(v.as_u64().unwrap() as usize).unwrap().0;
        let (uv, region, index) = (read(&p["attributes"]["TEXCOORD_0"]),read(&p["attributes"]["_REGION"]),read(&p["indices"]));
        for t in index.chunks_exact(3) {
            let which = match regions[region[t[0] as usize] as usize].as_str().unwrap() {
                "horn_L"=>0,"horn_R"=>1,_=>continue
            };
            let e = |i:usize| [0,1].map(|k|uv[2*t[i] as usize+k]*512.);
            let ([a,b],[c,d],[x,y]) = (e(0),e(1),e(2));
            if ((c-a)*(y-b)-(x-a)*(d-b)).abs()<8. { continue; }
            let at = (((b+d+y)/3.) as usize)*512 + ((a+c+x)/3.) as usize;
            let p=color[at];
            if p[0]>240 && p[1]<20 && p[2]<20 { seen[which]+=1; }
        }
    }
    assert!(seen[0]>10 && seen[1]>10,"{seen:?}");
    r["material"]["paired"]["frame"]["joint"]=json!("horn_L");
    let err=build(&r).err().unwrap();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"rig.fixedPairedFrame");
    assert_eq!(d.path,"/material/paired/frame/joint");
    assert_eq!(d.received,Some(json!("horn_L")));
}

#[test]
fn paired_material_distinguishes_center_names_from_sided_instances() {
    let paint = |frame:Value| json!({"coat":{"pair":true,"color":[1,0,0],"frame":frame,
        "mask":{"sphere":[0,0,0],"radius":2.0}}});
    let red = |p:&[u8;4]| p[0]>240 && p[1]<20 && p[2]<20;
    // A generated centered joint really is named with an _L suffix.
    let mut r=recipe(paint(json!({"joint":"center_L"})));
    r["parts"][0]["uid"]=json!("center_L");
    r["parts"][0]["mirror"]=json!(false);
    r["parts"][0]["mount"]["theta"]=json!(90);
    assert!(share(&pixels(&build(&r).unwrap(),"basecolor"),red)>0.02);
    // A centered authored socket may likewise have a literal side-like name.
    r["skeleton"]=json!({"joints":[{"id":"anchor_R","parent":"root","at":[0,0.5,0],"socket":"centerSocket_L"}]});
    r["material"]=paint(json!({"socket":"centerSocket_L"}));
    assert!(share(&pixels(&build(&r).unwrap(),"basecolor"),red)>0.02);
    // A real mirrored socket, referenced by only its left instance, is still refused.
    r["skeleton"]=json!({"joints":[{"id":"anchor","parent":"root","at":[0.1,0.5,0],"mirror":true,"socket":"pairedSocket"}]});
    r["material"]=paint(json!({"socket":"pairedSocket_L"}));
    let err=build(&r).err().unwrap();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"rig.fixedPairedFrame");
    assert_eq!(d.path,"/material/coat/frame/socket");
    assert_eq!(d.received,Some(json!("pairedSocket_L")));
    r["material"]["coat"]["pair"]=json!(false);
    assert!(share(&pixels(&build(&r).unwrap(),"basecolor"),red)>0.02);
}
