//! A new project is a
//! motion-free blank, proved on the exported GLB. Everything
//! runs through the command handler shared by the CLI and MCP.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn new_recipe(dir: &Path, name: &str, template: Option<&str>) -> (std::path::PathBuf, Value) {
    let out = dir.join(name);
    let mut args = vec!["new", "--out", out.to_str().unwrap()];
    if let Some(t) = template { args.extend(["--template", t]); }
    let res = cli(&args).unwrap();
    (out, res)
}

#[test]
fn default_is_the_blank_template_with_no_clips() {
    let tmp = scratch("blank-default");
    let (a, res_a) = new_recipe(&tmp, "a.json", None);
    let (b, res_b) = new_recipe(&tmp, "b.json", Some("blank"));
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap(), "default and explicit blank differ");

    assert_eq!(res_a["template"], "blank");
    assert_eq!(res_a["defaulted"], true);
    assert!(res_a["note"].as_str().unwrap().contains("--template blank"), "{res_a}");
    assert!(res_b.get("defaulted").is_none() && res_b.get("note").is_none(), "{res_b}");

    // Explicitly requesting the removed quadruped starter must fail clearly without writing output.
    let removed = tmp.join("removed_quad.json");
    let err=cli(&["new", "--template", "quadruped", "--out", removed.to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("recipe.removedTemplate","--template"));assert_eq!(d.received.as_ref(),Some(&json!("quadruped")));assert_eq!(d.allowed["enum"],json!(["blank"]));
    assert!(!removed.exists(), "removed quadruped starter must not write a recipe");

    let usage = gb_tools::actions::usage();
    assert!(usage.contains("new --out RECIPE.json [--name NAME] [--template blank]"), "{usage}");
    assert!(!usage.contains("quadruped includes"), "stale quadruped starter help remained:\n{usage}");

    let r = read_json(&a);
    assert_eq!(r["limbs"], json!([]));
    assert_eq!(r["parts"], json!([]));
    assert_eq!(r["motion"], json!({"clips": {}}));
    assert!(r["rig"].get("constraints").is_none(), "blank must not imply joint permissions");
    let stations: Vec<&str> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(stations, ["r0", "r1"]);
    assert_eq!(r["rig"]["spine"], json!([{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]));
}

#[test]
fn exported_blank_has_no_animations_and_authored_swim_exports_alone() {
    let tmp = scratch("blank-export");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let glb = build(&blank, &tmp.join("blank"));
    assert_eq!(glb_animations(&glb), Vec::<String>::new(), "a new blank exported clips");
    assert_eq!(glb_skins(&glb), 1);

    // Station probe: a middle station and bone with an authored swim.
    let mut r = read_json(&blank);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    // The production blank stays undeclared. This separate authored axial
    // swimmer declares the three trunk joints that take the stock stroke.
    // Axial lateral swim is a signed Y wave, including the relative
    // differences between neighboring stations (rather than free turns).
    // The wave's largest source angular amplitude is about 34 degrees.
    for n in ["pelvis","bend","chest"] {
        intent(&mut r,n,json!({"type":"hinge","axis":[0,1,0],"min":-50,"max":50}));
    }
    // The original root carries the wave about its interior body hub.
    intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[0,0],[-0.35,0.35]]}));
    r["motion"] = json!({"include":["swim"],"clips":{"swim":{"from":"rest","ground":false,"length":1,"loop":true,"tracks":{
        "bone:pelvis.rotation":[[0,0,0,0],[0.5,0,10,0],[1,0,0,0]],
        "bone:bend.rotation":[[0,0,0,0],[0.5,0,-20,0],[1,0,0,0]],
        "bone:chest.rotation":[[0,0,0,0],[0.5,0,10,0],[1,0,0,0]]}}}});
    let swim = tmp.join("swim.json");
    write_json(&swim, &r);
    let glb = build(&swim, &tmp.join("swim"));
    assert_eq!(glb_animations(&glb), ["swim"]);
    assert_eq!(glb_skins(&glb), 1);
}

#[test]
fn swap_core_from_the_default_blank_leaves_no_trunk_bones() {
    let tmp = scratch("blank-core");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let b = blank.to_str().unwrap();
    let revision = cli(&["rig", "resolve", b]).unwrap()["revision"].as_str().unwrap().to_string();
    let ops = tmp.join("swap.json");
    write_json(&ops, &json!([{"op": "swapCore", "body": star(10, true), "mounts": {}}]));
    let out = tmp.join("core.json");
    let preview = cli(&["rig", "resolve", b, "--ops", ops.to_str().unwrap(), "--revision", &revision]).unwrap();
    assert_eq!(preview["applicable"], true, "{preview}");
    assert!(!out.exists(), "a preview wrote a file");
    let res = cli(&["rig", "resolve", b, "--ops", ops.to_str().unwrap(), "--revision", &revision,
        "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(res["removedBones"], json!(["chest", "pelvis"]), "{res}");

    let swapped = read_json(&out);
    assert!(swapped.get("spine").is_none(), "spine stations survived the swap");
    assert!(swapped["rig"].get("spine").is_none(), "rig.spine survived the swap");
    assert_eq!(swapped["body"]["part"], "radial_body");
    let graph = cli(&["rig", "resolve", out.to_str().unwrap()]).unwrap();
    let bones: Vec<&str> = graph["bones"].as_array().unwrap().iter().map(|b| b["bone"].as_str().unwrap()).collect();
    assert_eq!(bones, ["root", "core"]);
}

/// Run a failing command and prove it left the source untouched and wrote nothing.
fn fails_atomically(source: &Path, out: &Path, args: &[&str]) -> Value {
    let before = digest(source);
    let err = cli(args).expect_err("command should fail");
    assert_eq!(digest(source), before, "{} changed", source.display());
    assert!(!out.exists(), "{} was written", out.display());
    let diagnostic = err.downcast_ref::<gb_core::diagnostic::Diagnostic>()
        .unwrap_or_else(|| panic!("no diagnostic: {err:#}"));
    serde_json::to_value(diagnostic).unwrap()
}

#[test]
fn stale_invalid_and_missing_host_edits_fail_atomically() {
    let tmp = scratch("blank-atomic");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let b = blank.to_str().unwrap();
    let out = tmp.join("next.json");
    let o = out.to_str().unwrap();

    let ops = tmp.join("swap.json");
    write_json(&ops, &json!([{"op": "swapCore", "body": star(10, true), "mounts": {}}]));
    let d = fails_atomically(&blank, &out,
        &["rig", "resolve", b, "--ops", ops.to_str().unwrap(), "--revision", "0000stale", "--out", o]);
    assert_eq!(d["code"], "rig.stale");

    let neg = tmp.join("neg.json");
    write_json(&neg, &json!([{"op": "set", "path": "spine.0.w", "value": -1}]));
    let d = fails_atomically(&blank, &out, &["apply", b, neg.to_str().unwrap(), "--out", o]);
    assert_eq!(d["code"], "recipe.invalidField");
    assert_eq!(d["path"], "/spine/0/w");

    let fin = tmp.join("fin.json");
    write_json(&fin, &json!({"uid": "fin", "part": "prims", "params": {
        "chain": [[0, 0, 0], [0, 0.1, 0]],
        "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, 0], "r": [0.03, 0.01]}]}}));
    let d = fails_atomically(&blank, &out, &["attach", b, fin.to_str().unwrap(), "--on", "MISSING", "--out", o]);
    assert_eq!(d["code"], "rig.unknownHost");
    assert_eq!(d["received"],"MISSING");
}

#[test]
fn unknown_fields_and_other_formats_are_refused_and_write_nothing() {
    let tmp = scratch("blank-version");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let blank = read_json(&blank);
    for (name, key, value, code) in [("odd", "colour", json!("red"), "recipe.unknownField"), ("newer", "version", json!(2), "recipe.unsupportedVersion"),
        ("other", "format", json!("something.else"), "recipe.format"), ("old", "format", json!("globberator3js.recipe"), "recipe.oldFormat")] {
        let mut r = blank.clone();
        r[key] = value.clone();
        let path = tmp.join(format!("{name}.json"));
        write_json(&path, &r);
        let out = tmp.join(format!("{name}-build"));
        let d = fails_atomically(&path, &out, &["build", path.to_str().unwrap(), "--out", out.to_str().unwrap()]);
        assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some(code), Some(format!("/{key}").as_str())), "{name}");
        // The old format reports the accepted header and changed semantics.
        assert_eq!(d["received"],if name=="odd" {json!(key)} else {value}); if name=="old" { assert_eq!(d["allowed"]["const"],"globberator.recipe"); }
    }
}

#[test]
fn anatomy_ops_fixtures_each_apply_to_a_fresh_blank_and_build() {
    let tmp = scratch("blank-examples");
    let examples: Value = serde_json::from_str(include_str!("fixtures/anatomy_ops.json")).unwrap();
    let list = examples["examples"].as_array().unwrap();
    let ids: Vec<&str> = list.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["limb_chain", "haunch", "primitive_chain", "spine_mount", "horn", "ear", "jaw"]);
    for e in list {
        let id = e["id"].as_str().unwrap();
        let (blank, _) = new_recipe(&tmp, &format!("{id}-base.json"), Some("blank"));
        let ops = tmp.join(format!("{id}-ops.json"));
        write_json(&ops, &e["ops"]);
        let next = tmp.join(format!("{id}.json"));
        let res = cli(&["apply", blank.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
        assert!(res.get("warnings").is_none(), "{id}: {res}");
        let graph = cli(&["rig", "resolve", next.to_str().unwrap()]).unwrap();
        let bones: Vec<&str> = graph["bones"].as_array().unwrap().iter().map(|b| b["bone"].as_str().unwrap()).collect();
        let mut want = vec!["root", "pelvis", "chest"];
        want.extend(e["bones"].as_array().unwrap().iter().map(|b| b.as_str().unwrap()));
        assert_eq!(bones, want, "{id}");
        let glb = build(&next, &tmp.join(id));
        assert_eq!(glb_animations(&glb), Vec::<String>::new(), "{id}: an example added clips");
    }
}

#[test]
fn removed_examples_have_exact_field_paths_and_no_public_route() {
    assert!(cli(&["describe", "--examples"]).is_err());
    for path in [
        "limbs.mirror", "limbs.segments", "limbs.radii", "limbs.sections.at",
        "limbs.sections.front", "limbs.sections.back", "limbs.sections.out",
        "limbs.skinSpread", "parts.mount.bind", "parts.mount.theta", "parts.mount.depth",
        "parts.params.prims.chain", "parts.params.prims.shapes.loft.rings",
        "parts.params.prims.hinges.pivot", "parts.params.prims.hinges.axis",
        "parts.params.prims.hinges.angle", "parts.params.prims.hinges.role",
        "parts.params.prims.shapes.hinge", "parts.orient", "parts.inset",
    ] {
        let value = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), path.into()]).unwrap();
        assert!(value["fact"].as_str().is_some_and(|s| !s.is_empty()), "{path}: {value}");
    }
}

#[test]
fn a_removed_template_is_named_and_writes_nothing() {
    let out = scratch("blank-removed").join("q.json");
    let err=cli(&["new", "--template", "quadruped", "--out", out.to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("recipe.removedTemplate","--template"));assert_eq!(d.received.as_ref(),Some(&json!("quadruped")));assert_eq!(d.allowed["enum"],json!(["blank"]));
    assert!(!out.exists());
}


/// A misspelled size or scale used to build with the default, and so did an edit that wrote one.
#[test]
fn a_misspelled_clay_or_scale_is_refused_before_anything_is_written() {
    let tmp = scratch("blank-blocks");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let good = json!({"clay": {"voxel": 0.016, "smoothing": 2, "weightFalloff": 0.02}, "scale": {"measure": "length", "meters": 2}});
    for (block, key) in [("clay", "weightFaloff"), ("scale", "metres")] {
        let mut r = read_json(&blank);
        for k in ["clay", "scale"] { r[k] = good[k].clone(); }
        let sound = tmp.join(format!("{block}-sound.json"));
        write_json(&sound, &r);
        cli(&["rig", "resolve", sound.to_str().unwrap()]).unwrap();
        r[block][key] = json!(0.05);
        let path = tmp.join(format!("{block}.json"));
        write_json(&path, &r);
        let want = format!("/{block}/{key}");
        let out = tmp.join(format!("{block}-build"));
        let d = fails_atomically(&path, &out, &["build", path.to_str().unwrap(), "--out", out.to_str().unwrap()]);
        assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some("recipe.unknownField"), Some(want.as_str())));
        let ops = tmp.join(format!("{block}-ops.json"));
        write_json(&ops, &json!([{"op": "set", "path": format!("{block}.{key}"), "value": 0.05}]));
        let next = tmp.join(format!("{block}-next.json"));
        let d = fails_atomically(&sound, &next, &["apply", sound.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]);
        assert_eq!(d["path"].as_str(), Some(want.as_str()));
    }
}

/// No implicit catalogue, even on a rig that can generate gaits or a stroke.
/// The actual skinned positions of a default still clip are the bind mesh,
/// and names are available only after explicitly authored; copied clips remain available.
#[test]
fn declared_clips_only_and_neutral_default_on_axial_and_core() {
    use gb_render::scene::GlbAsset;
    let tmp = scratch("motion-selection-default");
    let cases = [
        ("axial", bodies::walker("defaults"), "idle", "head"),
        ("core", json!({"format":"globberator.recipe","name":"defaults","body":star(4,false),"clay":{"voxel":0.02}}), "crawl", "core"),
    ];
    for (label, mut v, stock, bone) in cases {
        let dir = tmp.join(label);
        std::fs::create_dir_all(&dir).unwrap();
        v.as_object_mut().unwrap().remove("expectations");
        v.as_object_mut().unwrap().remove("motion");
        if label == "core" {
            // The explicit crawl control flexes four named radial arms in
            // horizontal planes; the authored gesture turns the core on Y.
            // No automatic declaration is added to star().
            for n in ["arm_0","arm_1","arm_2","arm_3"] {
                intent(&mut v,n,swing([0.,1.,0.],[0.,0.,1.],20.,[0.,0.]));
            }
            intent(&mut v,"core",json!({"type":"hinge","axis":[0,1,0],"min":0,"max":10}));

        }
        let recipe = dir.join("recipe.json");
        write_json(&recipe, &v);
        let no_anim = build(&recipe, &dir.join("no_motion"));
        assert!(glb_animations(&no_anim).is_empty());
        assert_eq!(glb_skins(&no_anim), 1);
        let list = cli(&["motion","list",recipe.to_str().unwrap()]).unwrap();
        assert!(list["available"].as_array().unwrap().is_empty(), "{list}");
        assert!(cli(&["motion","plan",recipe.to_str().unwrap()]).unwrap()["clips"].as_array().unwrap().is_empty());
        // Explicit preview requests must not require adding a generated clip to the recipe.
        assert!(cli(&["render",recipe.to_str().unwrap(),"--clip",stock,"--out",dir.join("render").to_str().unwrap(),
            "--views","side","--frames","3","--size","160x120","--voxel","0.025"]).is_err());
        v["motion"]["clips"] = json!({"still":{"length":1,"tracks":{}},
            "gesture":{"length":1,"tracks":{(format!("bone:{bone}.rotation")):[[0,0,0,0],[1,0,10,0]]}},
            "copied":{"copy":"gesture"}, "path":{"rootMotion":[[0,0,0,0,0],[1,0,0,0.1,0]]}});
        write_json(&recipe, &v);
        let plan = cli(&["motion","plan",recipe.to_str().unwrap(),"--strict"]).unwrap();
        let selected:Vec<_> = plan["clips"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
        assert_eq!(selected, ["still","gesture","copied","path"]);
        for p in plan["clips"].as_array().unwrap().iter().filter(|p| p["name"]!="copied") {
            assert_eq!(p["underlay"],"rest","{p}");
        }
        let authored = build(&recipe, &dir.join("authored"));
        assert_eq!(glb_animations(&authored), ["still","gesture","copied","path"]);
        let actual = GlbAsset::load(&std::fs::read(&authored).unwrap()).unwrap();
        let rig = GlbAsset::load(&std::fs::read(&no_anim).unwrap()).unwrap();
        let bind = rig.scene(0,None,0.,false).unwrap().meshes.remove(0).positions;
        for t in [0.,0.25,0.5,0.75,1.] {
            let fixed = actual.scene(0,Some("still"),t,false).unwrap().meshes.remove(0).positions;
            assert_eq!(bind.len(),fixed.len());
            assert!(bind.iter().zip(fixed).all(|(a,b)|(*a-b).abs()<2e-6),"{label} rest mesh changed at {t}");
        }
        // Explicit rest and implicit rest export identically.
        for name in ["still","gesture","path"] {v["motion"]["clips"][name]["from"]=json!("rest");}
        write_json(&recipe, &v);
        let explicit = build(&recipe, &dir.join("explicit"));
        assert_eq!(digest(&authored),digest(&explicit),"{label} rest defaults differ");
        v["motion"]["clips"][stock]=json!({"from":"rest","ground":false,"length":1,"tracks":{(format!("bone:{bone}.rotation")):[[0,0,0,0],[0.5,0,10,0],[1,0,0,0]]}});
        v["motion"]["include"] = json!([stock]);
        write_json(&recipe, &v);
        let generated = build(&recipe, &dir.join("stock"));
        assert_eq!(glb_animations(&generated),[stock]);
        let stock_asset = GlbAsset::load(&std::fs::read(&generated).unwrap()).unwrap();
        let a = stock_asset.scene(0,Some(stock),0.,false).unwrap().meshes.remove(0).positions;
        let b = stock_asset.scene(0,Some(stock),0.3,false).unwrap().meshes.remove(0).positions;
        assert!(a.iter().zip(b).any(|(a,b)|(*a-b).abs()>1e-4),"{label} selected generated clip did not animate");
    }
}
