//! A new project is a
//! motion-free blank, proved on the exported GLB. Everything
//! runs through the command handler shared by the CLI and MCP.
mod common;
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
    let err = format!("{:#}", cli(&["new", "--template", "quadruped", "--out", removed.to_str().unwrap()]).unwrap_err());
    assert!(err.contains("was removed") && err.contains("new --template blank"), "{err}");
    assert!(!removed.exists(), "removed quadruped starter must not write a recipe");

    // CLI help text matches blank-only creation and guarded v1/v2 migration.
    let usage = gb_tools::cmd::USAGE;
    assert!(usage.contains("new --out RECIPE.json [--name NAME] [--template blank]"), "{usage}");
    assert!(!usage.contains("quadruped includes"), "stale quadruped starter help remained:\n{usage}");
    assert!(usage.contains("migrate RECIPE --to 1|2 --out NEW.json"), "{usage}");
    assert!(usage.contains("recipe.lossyDowngrade"), "{usage}");

    let r = read_json(&a);
    assert_eq!(r["limbs"], json!([]));
    assert_eq!(r["parts"], json!([]));
    assert_eq!(r["motion"], json!({"include": []}));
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
    r["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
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
    assert!(d["message"].as_str().unwrap().contains("MISSING"), "{d}");
}

/// Decoded RGBA pixels of a render, so PNG encoder changes cannot hide a
/// geometric difference.
fn decoded(path: &Path) -> (usize, usize, Vec<u8>) {
    gb_render::image::Image::load_png(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn ignored_station_x_warns_without_changing_output() {
    let tmp = scratch("blank-ignored");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let mut r = read_json(&blank);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    let control = tmp.join("control.json");
    write_json(&control, &r);
    r["spine"][1]["x"] = json!(0.35);
    let offset = tmp.join("offset.json");
    write_json(&offset, &r);

    let graph_c = cli(&["rig", "resolve", control.to_str().unwrap()]).unwrap();
    let graph_o = cli(&["rig", "resolve", offset.to_str().unwrap()]).unwrap();
    assert!(graph_c.get("warnings").is_none(), "{}", graph_c["warnings"]);
    let w = graph_o["warnings"].as_array().expect("offset recipe reports warnings");
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!((w[0]["code"].as_str(), w[0]["path"].as_str(), w[0]["severity"].as_str()),
        (Some("recipe.ignoredField"), Some("/spine/1/x"), Some("warning")));
    for key in ["bones", "contacts", "sockets", "anatomy"] {
        assert_eq!(graph_o[key], graph_c[key], "{key} changed");
    }

    for (name, path) in [("control", &control), ("offset", &offset)] {
        let res = cli(&["render", path.to_str().unwrap(), "--views", "top", "--size", "240x180",
            "--out", tmp.join(name).to_str().unwrap()]).unwrap();
        assert_eq!(res.get("warnings").is_some(), name == "offset", "{res}");
    }
    assert_eq!(decoded(&tmp.join("offset/top.png")), decoded(&tmp.join("control/top.png")),
        "an ignored field changed the top-view mask");

    let glb_c = build(&control, &tmp.join("glb_control"));
    let glb_o = build(&offset, &tmp.join("glb_offset"));
    assert_eq!(std::fs::read(glb_o).unwrap(), std::fs::read(glb_c).unwrap(), "an ignored field changed the GLB");
}

#[test]
fn unknown_fields_warn_and_newer_versions_are_rejected() {
    let tmp = scratch("blank-version");
    let (blank, _) = new_recipe(&tmp, "blank.json", None);
    let mut r = read_json(&blank);
    r["colour"] = json!("red");
    let odd = tmp.join("odd.json");
    write_json(&odd, &r);
    let res = cli(&["describe", odd.to_str().unwrap()]).unwrap();
    assert_eq!(res["warnings"][0]["path"], "/colour", "{res}");

    // Apply reports warnings for the recipe it wrote.
    let ops = tmp.join("ops.json");
    write_json(&ops, &json!([{"op": "set", "path": "spine.1.roll", "value": 15}]));
    let next = tmp.join("next.json");
    let res = cli(&["apply", blank.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
    assert_eq!(res["warnings"][0]["path"], "/spine/1/roll", "{res}");

    // Phase 2 made version 2 readable; the next unsupported version is 3.
    r["version"] = json!(3);
    let v3 = tmp.join("v3.json");
    write_json(&v3, &r);
    let out = tmp.join("v3-build");
    let d = fails_atomically(&v3, &out, &["build", v3.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some("recipe.unsupportedVersion"), Some("/version")));
}

#[test]
fn describe_examples_each_apply_to_a_fresh_blank_and_build() {
    let tmp = scratch("blank-examples");
    let examples = cli(&["describe", "--examples"]).unwrap();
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
fn a_removed_template_is_named_and_writes_nothing() {
    let out = scratch("blank-removed").join("q.json");
    let err = format!("{:#}", cli(&["new", "--template", "quadruped", "--out", out.to_str().unwrap()]).unwrap_err());
    assert!(err.contains("was removed") && err.contains("new --template blank"), "{err}");
    assert!(!out.exists());
}

#[test]
fn zero_radius_is_kept_on_load_but_rejected_as_a_new_edit() {
    let tmp = scratch("blank-zero");
    let source = tmp.join("zero.json");
    write_json(&source, &pointed_tail());
    let s = source.to_str().unwrap();
    // The version 1 reader accepted the explicit zero, so loading still does.
    cli(&["rig", "resolve", s]).unwrap();
    // An unrelated edit leaves the existing zero untouched and succeeds.
    let rename = tmp.join("rename.json");
    write_json(&rename, &json!([{"op": "set", "path": "name", "value": "Renamed"}]));
    let renamed = tmp.join("renamed.json");
    cli(&["apply", s, rename.to_str().unwrap(), "--out", renamed.to_str().unwrap()]).unwrap();
    assert_eq!(read_json(&renamed)["spine"][0]["w"], 0);
    // Setting a new zero radius is rejected with its path, atomically.
    let zero = tmp.join("set-zero.json");
    write_json(&zero, &json!([{"op": "set", "path": "spine.2.h", "value": 0}]));
    let out = tmp.join("next.json");
    let d = fails_atomically(&source, &out, &["apply", s, zero.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some("recipe.invalidField"), Some("/spine/2/h")));
}
