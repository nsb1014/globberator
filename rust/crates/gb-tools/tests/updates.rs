//! Copies of a project preset that keep up with it.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn p(path: &Path) -> &str { path.to_str().unwrap() }

struct Project { dir: PathBuf }

impl Project {
    fn new(name: &str) -> Project { Project { dir: scratch(name) } }
    fn save(&self, name: &str, v: &Value) -> PathBuf { let f = self.dir.join(name); write_json(&f, v); f }
    fn run(&self, args: &[&str]) -> anyhow::Result<Value> { cli(&[args, &["--project", p(&self.dir)]].concat()) }
    fn preset(&self, name: &str) -> PathBuf { self.dir.join(".globberator/presets").join(name) }
    /// A recipe with a copy of the preset in it.
    fn with(&self, out: &str, name: &str, preset: &Path, more: &[&str]) -> PathBuf {
        let (plain, next) = (self.save(&format!("plain_{out}"), &creature(name)), self.dir.join(out));
        let done = self.run(&[&["preset", "apply", p(&plain), p(preset), "--out", p(&next)], more].concat()).unwrap();
        assert_eq!(done["tracked"], true, "{done}");
        next
    }
}

fn creature(name: &str) -> Value {
    let mut r = gb_tools::ops::new_recipe(name, "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r
}

/// A creature with one horn, and the horn saved as a preset with its length as an input.
fn horned(pr: &Project) -> (PathBuf, PathBuf) {
    let mut r = creature("ram");
    r["parts"] = json!([{"uid": "horn", "part": "prims", "orient": "surface", "mirror": true, "mount": {"bind": ["r0", "r1", 0.9], "theta": 60},
        "params": {"tone": 0.2, "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.2, 0], "r": [0.03, 0.006]}]}}]);
    let recipe = pr.save("ram.json", &r);
    pr.run(&["preset", "derive", "local-part", "horn", "--recipe", p(&recipe), "--summary", "every beast in the herd has these"]).unwrap();
    let preset = pr.preset("local-part-horn.json");
    let mut v = read_json(&preset);
    assert_eq!(v["summary"], "every beast in the herd has these");
    v["inputs"] = json!({"length": {"targets": ["/params/shapes/0/b/1"], "units": "recipe", "range": [0.05, 0.4], "value": 0.2}});
    write_json(&preset, &v);
    (recipe, preset)
}

fn horn(r: &Value) -> &Value { r["parts"].as_array().unwrap().iter().find(|p| p["uid"] == "horn").unwrap() }

#[test]
fn two_creatures_share_a_horn_and_an_improved_one_reaches_both() {
    let pr = Project::new("updates-horn");
    let (_, preset) = horned(&pr);
    let goat = pr.with("goat.json", "goat", &preset, &["--inputs", r#"{"length": 0.1}"#]);
    let ibex = pr.with("ibex.json", "ibex", &preset, &["--inputs", r#"{"length": 0.35}"#]);
    // The ibex's horns are moved and thickened at the base by hand.
    let mut v = read_json(&ibex);
    v["parts"][0]["mount"]["theta"] = json!(40);
    v["parts"][0]["params"]["shapes"][0]["r"][0] = json!(0.05);
    write_json(&ibex, &v);
    let status = pr.run(&["preset", "status", p(&goat), p(&ibex)]).unwrap();
    assert!(status["recipes"].as_array().unwrap().iter().all(|r| r["behind"] == false), "{status}");
    assert_eq!(status["recipes"][1]["copies"][0]["own"].as_array().unwrap().len(), 1, "{status}");

    // A better horn: a second ring, a blunter tip, a wider base and a new tone.
    let mut better = read_json(&preset);
    better["value"]["params"]["shapes"][0]["r"] = json!([0.04, 0.012]);
    better["value"]["params"]["tone"] = json!(0.6);
    better["value"]["params"]["blend"] = json!(0.01);
    write_json(&preset, &better);

    // Both are offered it. A folder stands for the recipes in it.
    let status = pr.run(&["preset", "status", p(&pr.dir)]).unwrap();
    let behind: Vec<&str> = status["recipes"].as_array().unwrap().iter().filter(|r| r["behind"] == true).map(|r| r["recipe"].as_str().unwrap().rsplit('/').next().unwrap()).collect();
    assert_eq!(behind, ["goat.json", "ibex.json"], "{status}");

    // A preview writes nothing.
    let before = std::fs::read(&goat).unwrap();
    let look = pr.run(&["preset", "update", p(&goat)]).unwrap();
    assert!(look["written"] == false && look["copies"][0]["offered"].as_array().unwrap().len() == 4 && look["copies"][0].get("both").is_none(), "{look}");
    assert_eq!(before, std::fs::read(&goat).unwrap());

    let (goat2, ibex2) = (pr.dir.join("goat2.json"), pr.dir.join("ibex2.json"));
    pr.run(&["preset", "update", p(&goat), "--out", p(&goat2)]).unwrap();
    let done = pr.run(&["preset", "update", p(&ibex), "--out", p(&ibex2)]).unwrap();
    let (g, i) = (read_json(&goat2), read_json(&ibex2));
    // Each keeps its own length, and takes the rest.
    assert_eq!(horn(&g)["params"]["shapes"][0], json!({"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, 0], "r": [0.04, 0.012]}));
    assert_eq!((&horn(&g)["params"]["tone"], &horn(&g)["params"]["blend"]), (&json!(0.6), &json!(0.01)));
    // The ibex keeps the base and the place it set by hand, and is told what it passed over.
    assert_eq!(horn(&i)["params"]["shapes"][0], json!({"type": "cone", "a": [0, 0, 0], "b": [0, 0.35, 0], "r": [0.05, 0.012]}));
    assert_eq!((&horn(&i)["params"]["tone"], &horn(&i)["mount"]["theta"]), (&json!(0.6), &json!(40)));
    assert_eq!(done["copies"][0]["both"], json!([{"at": "/params/shapes/0/r/0", "was": 0.03, "yours": 0.05, "preset": 0.04}]));
    // Once settled it is not asked again.
    for f in [&goat2, &ibex2] {
        let s = pr.run(&["preset", "update", p(f), "--out", p(&pr.dir.join("never.json"))]).unwrap();
        assert!(s["copies"][0]["state"] == "current" && s["written"] == false, "{s}");
    }
    assert!(!pr.dir.join("never.json").exists());
    gb_tools::build_asset(&gb_core::Recipe::from_value(i).unwrap(), &gb_tools::BuildOptions { anim: false, texture: 64, ..Default::default() }).unwrap();
}

#[test]
fn a_model_can_give_its_better_copy_back() {
    let pr = Project::new("updates-back");
    let (ram, preset) = horned(&pr);
    let goat = pr.with("goat.json", "goat", &preset, &["--inputs", r#"{"length": 0.1}"#]);
    let mut v = read_json(&goat);
    v["parts"][0]["params"]["shapes"][0]["r"] = json!([0.05, 0.02]);
    v["parts"][0]["mount"]["theta"] = json!(15);
    write_json(&goat, &v);
    // Without --replace a preset is never written over.
    assert!(pr.run(&["preset", "derive", "local-part", "horn", "--recipe", p(&goat)]).is_err());
    let r = pr.run(&["preset", "derive", "local-part", "horn", "--recipe", p(&goat), "--replace"]).unwrap();
    // The goat's length and place are its own.
    assert_eq!(r["changes"], json!([{"at": "/params/shapes/0/r/0", "from": 0.03, "to": 0.05}, {"at": "/params/shapes/0/r/1", "from": 0.006, "to": 0.02}]));
    let now = read_json(&preset);
    assert_eq!((&now["value"]["mount"]["theta"], &now["value"]["params"]["shapes"][0]["b"][1], &now["summary"]), (&json!(60), &json!(0.2), &json!("every beast in the herd has these")));
    assert!(now["inputs"]["length"].is_object());
    let s = pr.run(&["preset", "status", p(&goat)]).unwrap();
    assert_eq!(s["recipes"][0]["copies"][0]["state"], "current", "{s}");
    // The recipe it was first made from never became a copy.
    assert_eq!(pr.run(&["preset", "status", p(&ram)]).unwrap()["recipes"], json!([]));
}

#[test]
fn a_clip_and_a_joint_assembly_follow_too() {
    let pr = Project::new("updates-more");
    let mut r = creature("source");
    r["rig"]["constraints"]["chest"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":25});
    r["motion"] = json!({"clips": {"nod": {"length": 1, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, 10, 0, 0], [1, 0, 0, 0]]}}}});
    r["skeleton"] = json!({"joints": [{"id": "fin", "parent": "chest", "at": [0.1, 0, 0.1], "mirror": true, "socket": "tip"}, {"id": "fin_end", "parent": "fin", "at": [0.1, 0, 0]}]});
    let recipe = pr.save("source.json", &r);
    pr.run(&["preset", "derive", "clip", "nod", "--recipe", p(&recipe)]).unwrap();
    pr.run(&["preset", "derive", "component", "fin", "--recipe", p(&recipe)]).unwrap();
    let (clip, fin) = (pr.preset("clip-nod.json"), pr.preset("component-fin.json"));
    // A clip preset supplies motion, not authority on its recipient.
    // The target separately permits the nod and its intended later update.
    let mut target=creature("one");
    target["rig"]["constraints"]["chest"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":25});
    let plain=pr.save("plain_one.json",&target);
    let one=pr.dir.join("one.json");
    let tracked=pr.run(&["preset","apply",p(&plain),p(&clip),"--uid","bow","--out",p(&one)]).unwrap();
    assert_eq!(tracked["tracked"],true,"{tracked}");
    let two = pr.dir.join("two.json");
    pr.run(&["preset", "apply", p(&one), p(&fin), "--uid", "pec", "--out", p(&two)]).unwrap();
    // The model slows its clip and turns its fin.
    let mut v = read_json(&two);
    v["motion"]["clips"]["bow"]["loop"] = json!(false);
    v["skeleton"]["joints"][0]["at"] = json!([0.1, 0, 0.2]);
    write_json(&two, &v);
    let mut c = read_json(&clip);
    c["value"]["tracks"]["bone:chest.rotation"][1] = json!([0.5, 25, 0, 0]);
    write_json(&clip, &c);
    let mut f = read_json(&fin);
    f["value"]["joints"][1]["at"] = json!([0.15, 0, 0]);
    f["value"]["joints"].as_array_mut().unwrap().push(json!({"id": "fin_spur", "parent": "fin", "at": [0, 0.05, 0]}));
    write_json(&fin, &f);
    let three = pr.dir.join("three.json");
    let done = pr.run(&["preset", "update", p(&two), "--out", p(&three)]).unwrap();
    let n = read_json(&three);
    let bow = &n["motion"]["clips"]["bow"];
    assert_eq!((&bow["tracks"]["bone:chest.rotation"][1], &bow["loop"]), (&json!([0.5, 25, 0, 0]), &json!(false)), "{done}");
    let joints = n["skeleton"]["joints"].as_array().unwrap();
    assert_eq!(joints.iter().map(|j| j["id"].as_str().unwrap()).collect::<Vec<_>>(), ["pec", "pec_end", "pec_spur"]);
    assert_eq!((&joints[0]["at"], &joints[1]["at"], &joints[2]["parent"], &joints[0]["socket"]), (&json!([0.1, 0, 0.2]), &json!([0.15, 0, 0]), &json!("pec"), &json!("pec_tip")));
    // One copy alone, by name.
    let alone = pr.run(&["preset", "update", p(&two), "--uid", "bow"]).unwrap();
    assert_eq!(alone["copies"].as_array().unwrap().len(), 1);
}

#[test]
fn what_is_missing_is_said_and_nothing_is_lost() {
    let pr = Project::new("updates-missing");
    let (_, preset) = horned(&pr);
    let goat = pr.with("goat.json", "goat", &preset, &[]);
    // A second copy under another name is a second row.
    let twice = pr.dir.join("twice.json");
    pr.run(&["preset", "apply", p(&goat), p(&preset), "--uid", "spur", "--out", p(&twice)]).unwrap();
    assert_eq!(read_json(&twice)["presets"].as_array().unwrap().len(), 2);
    let mut v = read_json(&twice);
    v["parts"].as_array_mut().unwrap().retain(|x| x["uid"] != "horn");
    write_json(&twice, &v);
    std::fs::rename(&preset, pr.preset("other.json")).unwrap();
    let s = pr.run(&["preset", "status", p(&twice)]).unwrap();
    assert_eq!(s["recipes"][0]["copies"].as_array().unwrap().iter().map(|c| c["state"].as_str().unwrap()).collect::<Vec<_>>(), ["gone", "no preset"]);
    // A preset from outside the project is a plain copy.
    let outside = pr.dir.join("loose-horn.json");
    std::fs::copy(pr.preset("other.json"), &outside).unwrap();
    let plain = pr.save("plain.json", &creature("plain"));
    let done = pr.run(&["preset", "apply", p(&plain), p(&outside), "--out", p(&pr.dir.join("copy.json"))]).unwrap();
    assert!(done["tracked"] == false && read_json(&pr.dir.join("copy.json")).get("presets").is_none(), "{done}");
}

#[test]
fn an_update_never_takes_a_name_that_is_already_used() {
    let pr = Project::new("updates-names");
    let mut r = creature("source");
    r["skeleton"] = json!({"joints": [{"id": "fin", "parent": "chest", "at": [0.1, 0, 0.1]}, {"id": "fin_end", "parent": "fin", "at": [0.1, 0, 0]}]});
    let recipe = pr.save("source.json", &r);
    pr.run(&["preset", "derive", "component", "fin", "--recipe", p(&recipe)]).unwrap();
    let fin = pr.preset("component-fin.json");
    let model = pr.with("model.json", "model", &fin, &["--uid", "pec"]);
    // The model has a joint and a limb of its own by the names the new version brings.
    let mut v = read_json(&model);
    v["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id": "pec_spur", "parent": "pelvis", "at": [0, 0.2, 0]}));
    v["limbs"] = json!([{"uid": "pec_web", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": ["r0", "r1", 0], "theta": 90}, "segments": [[0, 0.1, -0.1]], "radii": [0.03, 0.02]}]);
    write_json(&model, &v);
    let mut f = read_json(&fin);
    f["value"]["joints"][1]["at"] = json!([0.2, 0, 0]);
    f["value"]["joints"].as_array_mut().unwrap().push(json!({"id": "fin_spur", "parent": "fin", "at": [0, 0.05, 0]}));
    f["value"]["parts"] = json!([{"uid": "fin_web", "part": "volume", "params": {"anchors": [{"joint": "fin"}, {"joint": "fin_end"}]}}]);
    write_json(&fin, &f);
    let next = pr.dir.join("next.json");
    let done = pr.run(&["preset", "update", p(&model), "--out", p(&next)]).unwrap();
    assert!(done["written"] == false && !next.exists(), "{done}");
    assert_eq!((&done["copies"][0]["state"], &done["copies"][0]["taken"]), (&json!("blocked"), &json!(["pec_spur", "pec_web"])));
    assert_eq!(pr.run(&["preset", "status", p(&model)]).unwrap()["recipes"][0]["behind"], true);
    // With the names free it goes through, and the renamed ones are untouched.
    v["skeleton"]["joints"][2]["id"] = json!("spike");
    v["limbs"][0]["uid"] = json!("tail");
    write_json(&model, &v);
    pr.run(&["preset", "update", p(&model), "--out", p(&next)]).unwrap();
    let n = read_json(&next);
    assert_eq!(n["skeleton"]["joints"].as_array().unwrap().iter().map(|j| j["id"].as_str().unwrap()).collect::<Vec<_>>(), ["pec", "pec_end", "spike", "pec_spur"]);
    assert_eq!((&n["skeleton"]["joints"][2], &n["limbs"]), (&v["skeleton"]["joints"][2], &v["limbs"]));
}

#[test]
fn two_models_improve_a_preset_in_turn_and_both_changes_last() {
    for flip in [false, true] {
        let pr = Project::new(if flip { "updates-turns-b" } else { "updates-turns-a" });
        let (ram, preset) = horned(&pr);
        let mut v = read_json(&preset);
        v["inputs"]["length"]["tested"] = json!({"range": [0.1, 0.3]});
        write_json(&preset, &v);
        let edit = |file: &str, name: &str, at: &str, to: Value| -> PathBuf {
            let f = pr.with(file, name, &preset, &[]);
            let mut v = read_json(&f);
            *v["parts"][0].pointer_mut(at).unwrap() = to;
            write_json(&f, &v);
            f
        };
        let mut models = [edit("goat.json", "goat", "/params/tone", json!(0.6)), edit("ibex.json", "ibex", "/params/shapes/0/r/0", json!(0.05))];
        if flip { models.reverse(); }
        let give = |f: &Path| pr.run(&["preset", "derive", "local-part", "horn", "--recipe", p(f), "--replace"]);
        // One that was never a copy can't say what it changed.
        let e=give(&ram).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("preset.untrackedCopy","/presets"));assert_eq!(d.received.as_ref().unwrap()["as"],"horn");
        give(&models[0]).unwrap();
        let first = std::fs::read(&preset).unwrap();
        let err = give(&models[1]).unwrap_err();
        let diagnostic = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((diagnostic.code,diagnostic.path.as_str(),diagnostic.id.as_str()),
            ("preset.staleTrackedBase","/presets/0/base","horn"));
        assert_eq!(std::fs::read(&preset).unwrap(), first, "{err}");
        let fresh = pr.dir.join("fresh.json");
        pr.run(&["preset", "update", p(&models[1]), "--out", p(&fresh)]).unwrap();
        give(&fresh).unwrap();
        let now = read_json(&preset);
        assert_eq!((&now["value"]["params"]["tone"], &now["value"]["params"]["shapes"][0]["r"][0]), (&json!(0.6), &json!(0.05)));
        assert!(now["inputs"]["length"].get("tested").is_none(), "{now}");
    }
}

#[test]
fn a_replaced_piece_stops_following_and_a_default_stays_as_built() {
    let pr = Project::new("updates-forget");
    let (_, preset) = horned(&pr);
    let goat = pr.with("goat.json", "goat", &preset, &[]);
    // A new default length is for new models.
    let mut v = read_json(&preset);
    v["inputs"]["length"]["value"] = json!(0.3);
    write_json(&preset, &v);
    let s = pr.run(&["preset", "status", p(&goat)]).unwrap();
    assert_eq!(s["recipes"][0]["copies"][0]["state"], "current", "{s}");
    assert_eq!(horn(&read_json(&pr.with("new.json", "new", &preset, &[])))["params"]["shapes"][0]["b"][1], 0.3);
    // An outside horn in its place is no copy of this one.
    let mut other = v.clone();
    other["value"]["params"]["shapes"] = json!([{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.05, 0.05, 0.05]}]);
    other["inputs"] = json!({});
    let outside = pr.save("elsewhere.json", &other);
    let next = pr.dir.join("next.json");
    pr.run(&["preset", "apply", p(&goat), p(&outside), "--out", p(&next)]).unwrap();
    assert!(read_json(&next).get("presets").is_none());
}
