//! The `material` layers, read back from the baked textures.
use gb_core::Recipe;
use gb_tools::pipeline::BuildResult;
use serde_json::{json, Value};

fn recipe(material: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("coat", "blank").unwrap();
    r["version"] = json!(2);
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
    for pattern in ["scales", "fur"] {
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
