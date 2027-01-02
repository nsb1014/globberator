//! Generated paths only: semantic names in recipes and exports stay unchanged.
mod common;
use common::*;
use serde_json::json;
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}};
use unicode_normalization::UnicodeNormalization;

fn p(path: &Path) -> &str { path.to_str().unwrap() }
fn key(name: &str) -> String {
    name.nfc().flat_map(char::to_uppercase).flat_map(char::to_lowercase).nfc().collect()
}
fn leaf(path: &Path) -> &str { path.file_name().unwrap().to_str().unwrap() }
fn png(path: &Path) -> Vec<u8> {
    let bytes = fs::read(path).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    bytes
}

#[test]
fn generated_texture_paths_and_explicit_names_preserve_labels_and_bytes() {
    let tmp = scratch("portable-build-names");
    let recipe = tmp.join("base.json");
    let mut v = gb_tools::ops::new_recipe("Élan 東京", "blank").unwrap();
    v["clay"]["voxel"] = json!(0.02);
    write_json(&recipe, &v);
    let out = tmp.join("out");
    let result = cli(&["build", p(&recipe), "--out", p(&out), "--name", "Café 2", "--lods", "1800",
        "--texture", "64", "--ao-rays", "1", "--textures", "--no-anim"]).unwrap();
    let glb = PathBuf::from(result["glb"].as_str().unwrap());
    assert_eq!(leaf(&glb), "Café 2.glb");
    let side = read_json(&out.join("Café 2.asset.json"));
    let hash = common::digest(&glb);
    let validated = cli(&["validate", "--glb", p(&glb)]).unwrap();
    assert_eq!(validated["valid"], true, "{validated}");
    assert_eq!(Path::new(validated["glb"].as_str().unwrap()), glb);
    assert_eq!(common::digest(&glb), hash);
    assert_eq!(side["name"], "Élan 東京");
    assert_eq!(glb_json(&glb)["scenes"][0]["name"], "Élan 東京");
    for (k, suffix) in [("baseColor", "basecolor"), ("normal", "normal"), ("orm", "orm")] {
        let file = format!("Élan 東京_{suffix}.png");
        assert_eq!(side["material"][k], file);
        png(&out.join(file));
    }
    let repeat = tmp.join("repeat");
    let next = cli(&["build", p(&recipe), "--out", p(&repeat), "--name", "Café 2", "--lods", "1800",
        "--texture", "64", "--ao-rays", "1", "--textures", "--no-anim"]).unwrap();
    assert_eq!(fs::read(next["glb"].as_str().unwrap()).unwrap(), fs::read(glb).unwrap());
    for n in result["textures"].as_array().unwrap() {
        let n = n.as_str().unwrap();
        assert_eq!(png(&out.join(n)), png(&repeat.join(n)));
    }

    // Explicit stems are not semantic labels; reject unusable requests before writing.
    let long = "x".repeat(260);
    for request in ["CON", "view:detail", "trail.", &long] {
        let invalid = tmp.join("refused");
        let err = cli(&["build", p(&recipe), "--out", p(&invalid), "--name", request, "--dense"]).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("output.invalidName","--name"));
        assert_eq!(d.received,Some(json!(request)));
        assert_eq!(d.allowed["maxBytesWithSuffix"],255);
        assert_eq!(d.allowed["suffix"],".report.json");
        assert!(!invalid.exists());
    }

    // A punctuation-bearing recipe label stays intact in the GLB. Its
    // external baked textures use reported portable leaf names.
    v["name"] = json!("Profile: left");
    write_json(&recipe, &v);
    let out = tmp.join("punctuation");
    let result = cli(&["build", p(&recipe), "--out", p(&out), "--lods", "1800",
        "--texture", "64", "--ao-rays", "1", "--textures", "--no-anim"]).unwrap();
    let glb = PathBuf::from(result["glb"].as_str().unwrap());
    assert_eq!(glb_json(&glb)["scenes"][0]["name"], "Profile: left");
    let side = read_json(&glb.with_extension("asset.json"));
    for (k, suffix) in [("baseColor", "basecolor"), ("normal", "normal"), ("orm", "orm")] {
        let file = side["material"][k].as_str().unwrap();
        assert!(!file.contains(':') && result["textures"].as_array().unwrap().contains(&json!(file)));
        assert_eq!(png(&out.join(file)), png(&repeat.join(format!("Élan 東京_{suffix}.png"))));
    }

    // A generated stem can be repaired without changing the creature's actual label.
    v["name"] = json!("CON");
    write_json(&recipe, &v);
    let out = tmp.join("reserved");
    let r = cli(&["build", p(&recipe), "--out", p(&out), "--dense", "--no-anim"]).unwrap();
    let glb = Path::new(r["glb"].as_str().unwrap());
    assert_ne!(leaf(glb).to_ascii_lowercase(), "con.glb");
    assert_eq!(glb.parent(), Some(out.as_path()));
    assert_eq!(glb_json(glb)["scenes"][0]["name"], "CON");
}

#[test]
fn render_results_are_unique_and_match_their_single_view_bytes() {
    let tmp = scratch("portable-render-names");
    let recipe = tmp.join("base.json");
    let mut r = gb_tools::ops::new_recipe("Render", "blank").unwrap();
    // Actual named joints retain case/Unicode normalization and reserved
    // labels, instead of exercising the now-refused unknown-camera fallback.
    let first = r["spine"][0].clone();
    let last = r["spine"][1].clone();
    for (i, name) in ["Café", "CAFE\u{301}", "東京", "犬", "contact_sheet"].iter().enumerate() {
        let id = format!("view_{i}");
        let at = (i+1) as f64 / 6.;
        let mut station = first.clone();
        station["id"] = json!(id);
        for key in ["x","y","z","w","h"] {
            if let (Some(a),Some(b)) = (first[key].as_f64(),last[key].as_f64()) {station[key]=json!(a*(1.-at)+b*at);}
        }
        r["spine"].as_array_mut().unwrap().insert(i+1,station);
        r["rig"]["spine"].as_array_mut().unwrap().insert(i+1,json!({"name":name,"station":id}));
    }
    write_json(&recipe, &r);
    let views = ["side", "side", "joint:Café", "joint:CAFE\u{301}", "joint:東京", "joint:犬", "joint:contact_sheet", "joint:chest"];
    let out = tmp.join("render");
    let render = |dir: &Path, views: &str| cli(&["render", p(&recipe), "--out", p(dir), "--views", views, "--size", "160x120"]).unwrap();
    let result = render(&out, &views.join(","));
    let rows = result["files"].as_array().unwrap();
    assert_eq!(rows.len(), views.len());
    let mut seen = BTreeSet::new();
    let sheet = Path::new(result["contactSheet"].as_str().unwrap());
    assert!(seen.insert(key(leaf(sheet))));
    png(sheet);
    for (i, (name, view)) in rows.iter().zip(views).enumerate() {
        let path = Path::new(name.as_str().unwrap());
        assert_eq!(path.parent(), Some(out.as_path()));
        assert!(seen.insert(key(leaf(path))), "{}", path.display());
        let solo = render(&tmp.join(format!("solo{i}")), view);
        assert_eq!(png(path), png(Path::new(solo["files"][0].as_str().unwrap())));
    }
    assert_eq!(fs::read_dir(out).unwrap().count(), views.len() + 1);
}

#[test]
fn reference_render_keeps_id_but_names_actual_images_portably() {
    let tmp = scratch("portable-reference-names");
    let recipe = tmp.join("base.json");
    write_json(&recipe, &gb_tools::ops::new_recipe("Ref", "blank").unwrap());
    let long = "骨".repeat(150);
    let render = |out: &Path, id: &str| cli(&["reference", "render", p(&recipe), "--out", p(out),
        "--view", "side", "--scale", "100", "--id", id]).unwrap();
    let baseline = tmp.join("ordinary");
    let base = render(&baseline, "ordinary");
    assert_eq!(base["image"], "ordinary.png");
    let base_image = png(&baseline.join("ordinary.png"));
    let base_regions = png(&baseline.join("ordinary_regions.png"));
    for (i, id) in ["space here", "Élan 東京", "CON", &long].iter().enumerate() {
        let out = tmp.join(format!("ref{i}"));
        let r = render(&out, id);
        assert_eq!(r["id"], *id);
        let image = r["image"].as_str().unwrap();
        let regions = r["regions"]["image"].as_str().unwrap();
        assert!(image.len() <= 255 && regions.len() <= 255 && key(image) != key(regions));
        assert_eq!(png(&out.join(image)), base_image);
        assert_eq!(png(&out.join(regions)), base_regions);
        if i < 2 { assert_eq!(image, format!("{id}.png")); } else { assert_ne!(image, format!("{id}.png")); }
    }
}

#[test]
fn parallel_rom_strips_preserve_joint_ids_and_distinct_files() {
    let tmp = scratch("portable-rom-names");
    let recipe = tmp.join("base.json");
    let mut r = gb_tools::ops::new_recipe("ROM", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id":"mid","y":0.63,"z":0,"w":0.16,"h":0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name":"Café","station":"mid"}));
    r["rig"]["spine"][2]["name"] = json!("CAFE\u{301}");
    write_json(&recipe, &r);
    let out = tmp.join("rom");
    let result = cli(&["rom", p(&recipe), "--out", p(&out), "--joints", "Café,CAFE\u{301}"]).unwrap();
    let strips = result["strips"].as_array().unwrap();
    assert_eq!(strips.len(), 2);
    let a = Path::new(strips[0].as_str().unwrap());
    let b = Path::new(strips[1].as_str().unwrap());
    assert_eq!(a.parent(), Some(out.as_path()));
    assert_eq!(b.parent(), Some(out.as_path()));
    assert_ne!(key(leaf(a)), key(leaf(b)));
    assert_ne!(png(a), png(b));
    for id in ["Café", "CAFE\u{301}"] {
        assert!(result["joints"].as_array().unwrap().iter().any(|j| j["bone"] == id));
    }
}

#[test]
fn sculpt_preview_keeps_original_ids_and_uses_distinct_portable_files() {
    let tmp = scratch("portable-sculpt-names");
    let recipe = tmp.join("base.json");
    let long = "ridge".repeat(60);
    let mut r = gb_tools::ops::new_recipe("Sculpt", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.018);
    let op = |id: &str, at: [f64; 3]| json!({"id": id, "op": "inflate", "mask": {"sphere": at},
        "radius": 0.05, "falloff": 0.02, "strength": 0.006});
    r["sculpt"] = json!({"ops": [
        op("ordinary", [0., 0.5, 0.15]), op("Ridge", [0.15, 0.5, 0.]),
        op("ridge", [-0.15, 0.5, 0.]), op(&long, [0., 0.5, -0.15])
    ]});
    write_json(&recipe, &r);
    let preview = |dir: &Path| cli(&["sculpt", "preview", p(&recipe), "--out", p(dir), "--size", "240x160"]).unwrap();
    let out = tmp.join("views");
    let repeat = tmp.join("repeat");
    let a = preview(&out);
    let b = preview(&repeat);
    let mut seen = BTreeSet::new();
    for v in a["files"].as_array().unwrap() {
        let path = Path::new(v.as_str().unwrap());
        assert_eq!(path.parent(), Some(out.as_path()));
        assert!(seen.insert(key(leaf(path))));
        assert!(leaf(path).len() <= 255);
        assert_eq!(png(path), png(&repeat.join(leaf(path))));
    }
    assert_eq!(seen.len(), 8); // four displacement views and four operation sheets
    assert_eq!(fs::read_dir(&out).unwrap().count(), 8);
    let rows = a["ops"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for (row, id) in rows.iter().zip(["ordinary", "Ridge", "ridge", &long]) {
        assert_eq!(row["name"], id);
        let file = Path::new(row["sheet"].as_str().unwrap());
        if id == "ordinary" { assert_eq!(leaf(file), "op_ordinary.png"); }
        assert!(file.is_file());
    }
    for (a, b) in rows.iter().zip(b["ops"].as_array().unwrap()) {
        assert_eq!(a["name"], b["name"]);
        assert_eq!(leaf(Path::new(a["sheet"].as_str().unwrap())), leaf(Path::new(b["sheet"].as_str().unwrap())));
    }
}
