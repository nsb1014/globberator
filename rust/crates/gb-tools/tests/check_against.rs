//! `check --against` reports what changed and nothing else.
use gb_tools::cmd::dispatch;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
#[path = "common/check_evidence.rs"]
mod evidence;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-against-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn recipe(bend: f64, sink: bool) -> Value {
    let mut r = gb_tools::ops::new_recipe("against", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["motion"]["include"] = json!(["nod", "still"]);
    // The negative ground control is intentionally translated within its
    // declared range; the whole-mesh floor check must still catch the sink.
    // Keep both comparison recipes' rig declarations identical.
    r["rig"]["constraints"]["chest"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":10});
    r["rig"]["constraints"]["pelvis"] = json!({"translation":[[0,0],[-0.6,0],[0,0]]});
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "ground": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}},
        "still": {"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, 3, 0, 0], [1, 0, 0, 0]]}}});
    if sink { r["motion"]["clips"]["nod"]["tracks"]["bone:pelvis.translation"] = json!([[0, 0, 0, 0], [0.5, 0, -0.6, 0], [1, 0, 0, 0]]); }
    r
}
fn check(d: &Path, name: &str, r: &Value, more: &[&str]) -> anyhow::Result<Value> {
    let p = d.join(format!("{name}.json"));
    std::fs::write(&p, r.to_string()).unwrap();
    let out = d.join(name);
    let mut argv = [&["check", p.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", "600,300", "--texture", "64"], more].concat();
    if !more.contains(&"--against") {argv.extend(["--only","clips,ground,pieces,overlap,stretch,bend"]);}
    let reply = dispatch(&argv.iter().map(|s| s.to_string()).collect::<Vec<_>>())?;
    Ok(evidence::read_check(Path::new("."),&reply))
}

#[test]
fn an_unchanged_recipe_reports_nothing_and_a_bad_edit_reports_only_itself() {
    let d = dir("edit");
    let base = recipe(8.0, false);
    check(&d, "base", &base, &[]).unwrap();
    let old = d.join("base");
    let old = old.to_str().unwrap();
    let same = check(&d, "same", &base, &["--against", old]).unwrap();
    assert_eq!(same["changes"]["same"], true, "{same}");
    // The folder being rewritten can be the one compared with.
    assert_eq!(check(&d, "base", &base, &["--against", old]).unwrap()["changes"]["same"], true);

    let sunk = check(&d, "sunk", &recipe(8.0, true), &["--against", old]).unwrap();
    let c = &sunk["changes"];
    assert_eq!((&c["clips"], &c["meshes"], &c["skeletonChanged"]), (&json!({"changed": ["nod"]}), &json!({}), &json!(false)), "{c}");
    assert_eq!((&c["gates"]["newlyFailing"], &sunk["failures"][0]["gate"]), (&json!(["planted feet neither slide nor sink"]), &json!("planted feet neither slide nor sink")), "{c}");
    // Read the other way, the same failure is fixed.
    let sunk_dir = d.join("sunk");
    let back = check(&d, "back", &base, &["--against", sunk_dir.to_str().unwrap()]).unwrap();
    assert_eq!(back["changes"]["gates"], json!({"newlyFailing": [], "stillFailing": [], "fixed": ["planted feet neither slide nor sink"]}));
    // A clip that never said it stands on the ground has no inferred support obligation.
    let unsaid = |sink| { let mut r = recipe(8.0, sink); r["motion"]["clips"]["nod"].as_object_mut().unwrap().remove("ground"); r };
    check(&d, "unsaid", &unsaid(false), &[]).unwrap();
    let warned = check(&d, "warned", &unsaid(true), &["--against", d.join("unsaid").to_str().unwrap()]).unwrap();
    let c = &warned["changes"];
    assert_eq!(c["gates"]["newlyFailing"], json!([]), "{c}");
    assert!(!c["flags"]["new"].as_array().into_iter().flatten().any(|f| f["source"] == "ground" && f["clip"] == "nod"), "{c}");
}

#[test]
fn omitted_ground_clip_is_not_a_repair_and_the_other_clip_is_compared() {
    let tmp=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let d=tmp.path();
    let mut r=recipe(8.0,true);
    // "nod" sinks below ground, whereas "idle" is the other clean clip.
    let idle=r["motion"]["clips"].as_object_mut().unwrap().shift_remove("still").unwrap();
    r["motion"]["clips"]["idle"]=idle;
    r["motion"]["include"]=json!(["nod","idle"]);
    r["expectations"]["clips"]=json!(["idle"]);
    let old=check(d,"old",&r,&[]).unwrap();
    assert_eq!(old["pass"],false);
    assert!(old["gates"].as_array().unwrap().iter().any(|g|g["gate"]=="planted feet neither slide nor sink" && g["pass"]==false),"actual grounded fault");
    let next=check(d,"subset",&r,&["--clips","idle","--against",d.join("old").to_str().unwrap()]).unwrap();
    assert_eq!(next["pass"],true,"{next}");
    let c=&next["changes"];
    assert!(c["notCompared"].is_null(),"{c}");
    assert_eq!(c["clips"],json!({"removed":["nod"]}),"{c}");
    assert!(c["untestedIntent"].as_array().unwrap().iter().any(|r|r["check"]=="ground" && r["detail"]=="nod"),"{c}");
    assert!(!c["gates"]["fixed"].as_array().unwrap().iter().any(|g|g=="planted feet neither slide nor sink"),"{c}");
    // This still detects a change on a clip present in both builds.
    r["motion"]["clips"]["idle"]["tracks"]["bone:chest.rotation"][1][1]=json!(5.0);
    let changed=check(d,"edited",&r,&["--clips","idle","--against",d.join("old").to_str().unwrap()]).unwrap();
    assert_eq!(changed["changes"]["clips"],json!({"changed":["idle"],"removed":["nod"]}));
    // Remove the prior failing clip from the recipe's normal include list.
    // That is not missing intent, but neither is it a repair.
    r["motion"]["include"]=json!(["idle"]);
    let excluded=check(d,"excluded",&r,&["--against",d.join("old").to_str().unwrap()]).unwrap();
    assert_eq!(excluded["pass"],true);
    assert!(excluded["changes"]["untestedIntent"].is_null());
    assert!(!excluded["changes"]["gates"]["fixed"].as_array().unwrap().iter().any(|g|g=="planted feet neither slide nor sink"));
}

#[test]
fn a_missed_required_proportion_fails_the_check() {
    let d = dir("anatomy");
    let mut r = recipe(8.0, false);
    r["anatomy"] = json!({"checks": [{"name": "trunk", "metric": "distance", "bones": ["pelvis", "chest"], "target": 9.0, "tolerance": 0.1, "required": true, "source": "test", "confidence": "design"}]});
    let v = check(&d, "off", &r, &[]).unwrap();
    assert_eq!(v["pass"], false, "{v}");
    let g = v["gates"].as_array().unwrap().iter().find(|g| g["gate"] == "required anatomy").expect("the gate");
    assert_eq!((&g["pass"], &g["detail"]["failed"][0]["name"]), (&json!(false), &json!("trunk")));
}
