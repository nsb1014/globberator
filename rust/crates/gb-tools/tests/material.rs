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
fn a_pattern_too_fine_for_the_texture_is_told() {
    let b = build(&recipe(json!({"fine": {"pattern": "scales", "size": 0.006}, "fit": {"pattern": "scales", "size": 0.2}}))).unwrap();
    let flags = gb_tools::gates::material_flags(&b.report["game"]["material"]);
    assert!(flags.len() == 1 && flags[0]["piece"] == "fine" && flags[0]["severity"] == "warning", "{flags:?}");
}

#[test]
fn mistakes_are_named() {
    for (m, say) in [
        (json!({"a": {"pattern": "feathers", "size": 1}}), "no pattern"),
        (json!({"a": {"pattern": "scales"}}), "needs a size"),
        (json!({"a": {"color": [255, 0, 0]}}), "from 0 to 1"),
        (json!({"a": {"color": [1, 0, 0], "size": 0.1}}), "does nothing without tiles"),
        (json!({"a": {}}), "changes nothing"),
        (json!({"a": {"on": "tusk", "color": [1, 0, 0]}}), "no region \"tusk\""),
        (json!({"a": {"color": [1, 0, 0], "falloff": 0.1}}), "without a mask"),
        (json!({"a": {"colour": [1, 0, 0]}}), "colour"),
        (json!({"a": {"pattern": "scales", "size": 0.0002}}), "Raise size"),
    ] {
        let e = format!("{:#}", build(&recipe(m)).err().unwrap());
        assert!(e.contains(say) && e.contains("material"), "{e}");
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
    let r = Recipe::from_value(recipe(json!({"all": {"color": [0, 1, 0], "roughness": 0.3}}))).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let dense = gb_game::lod::Dense { positions: &asset.positions, normals: &asset.normals, indices: &asset.indices, skin_index: &asset.skin_index, skin_weight: &asset.skin_weight, locked: None, authored_shapes: 0, soles: &[], shapes: vec![], rings: &Default::default() };
    let (mut lods, _) = gb_game::build_lods(&dense, &[3000], 256).unwrap();
    let l = &mut lods[0];
    l.tangents = gb_game::mikk_tangents(&l.positions, &l.normals, &l.uvs, &l.indices).0;
    // Far from the clay, so that no ray finds it.
    for p in l.positions.chunks_exact_mut(3) { p[0] += 100.0; }
    let surface = gb_game::bake::surfaces(&asset);
    let mut coat = gb_game::material::Coat::new(&asset, &surface, asset.bones.len(), 1.0, asset.ground).unwrap();
    let maps = gb_game::bake_maps(&gb_game::bake::DenseRef { positions: &asset.positions, normals: &asset.normals, colors: &asset.colors, indices: &asset.indices, surface: &surface }, &lods[0], 256, 4, 0.85, coat.as_mut());
    assert!(maps.stats["missRate"] == 1.0 && maps.stats["unmappedTexels"].as_u64().unwrap() > 1000, "{}", maps.stats);
    assert!(maps.color.chunks_exact(4).all(|c| c[0] < 5 && c[1] > 250 && c[2] < 5));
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
        let e = format!("{:#}", build(&recipe(json!({"blotch": {"color": [1, 0, 0], "patches": patches}}))).err().expect("it built"));
        assert!(e.contains(says), "{e}");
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
