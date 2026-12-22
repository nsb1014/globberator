//! `keep` through the real command, whose check runs in a process of its own.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-keep-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn run(args: &[&str]) -> Result<Value, String> {
    let o = Command::new(env!("CARGO_BIN_EXE_globberator")).args(args).output().unwrap();
    if o.status.success() { Ok(serde_json::from_slice(&o.stdout).unwrap()) } else { Err(String::from_utf8_lossy(&o.stderr).into()) }
}
fn ok(args: &[&str]) -> Value { run(args).unwrap_or_else(|e| panic!("{args:?}: {e}")) }
/// A trunk with one nodding clip, written with odd spacing that undo must keep.
fn text(bend: f64) -> String {
    let mut r = gb_tools::ops::new_recipe("kept", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}}});
    r["motion"]["include"] = json!(["nod"]);
    format!("\n  {r}\n\n")
}
const SMALL: [&str; 4] = ["--lods", "600,300", "--texture", "64"];
fn keep(r: &Path, more: &[&str]) -> Value { ok(&[&["keep", r.to_str().unwrap()], more, &SMALL].concat()) }

#[test]
fn a_check_belongs_to_the_version_it_was_asked_for_and_going_back_builds_nothing() {
    let d = dir("cycle");
    let path = d.join("r.json");
    let r = path.to_str().unwrap();
    let good = text(8.0);
    std::fs::write(&path, &good).unwrap();
    let first = keep(&path, &["--note", "start", "--wait"]);
    assert_eq!((&first["check"], &first["finished"], &first["changes"]["first"]), (&json!("passed"), &json!(true), &json!(true)), "{first}");

    // Keep an edit, and edit again while its check runs behind us.
    std::fs::write(&path, text(20.0)).unwrap();
    let t = Instant::now();
    let second = keep(&path, &["--note", "nod further"]);
    let returned = t.elapsed();
    assert_eq!((&second["check"], &second["finished"]), (&json!("pending"), &json!(false)), "{second}");
    std::fs::write(&path, text(31.0)).unwrap();
    let during = ok(&["kept", r]);
    assert_eq!(during["live"]["status"], "unchecked", "{during}");
    let done = ok(&["kept", r, "--id", "0002", "--wait"]);
    assert_eq!((&done["check"], &done["against"]), (&json!("passed"), &first["id"]), "{done}");
    assert!(returned.as_secs_f64() < 5.0, "keep held the editor for {returned:?}");
    assert_eq!((&done["changes"]["clips"], &done["changes"]["meshes"]), (&json!({"changed": ["nod"]}), &json!({})), "{done}");
    assert_eq!(ok(&["kept", r])["live"]["status"], "unchecked", "the check marked the newer edit");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text(31.0), "keep touched the live recipe");

    // Reject it and go back: exact bytes, the saved export, and no new build.
    let rejected = ok(&["kept", r, "--id", "0002", "--reject", "--note", "too far"]);
    assert_eq!((&rejected["finished"], &rejected["check"]), (&json!(false), &json!("passed")));
    let glb = PathBuf::from(first["files"]["glb"].as_str().unwrap());
    let (bytes, made) = (std::fs::read(&glb).unwrap(), std::fs::metadata(&glb).unwrap().modified().unwrap());
    let back = ok(&["kept", r, "--id", "0001", "--restore"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), good);
    assert_eq!(std::fs::read_to_string(back["replacedRecipe"].as_str().unwrap()).unwrap(), text(31.0), "the replaced edit is saved");
    assert_eq!((std::fs::read(&glb).unwrap(), std::fs::metadata(&glb).unwrap().modified().unwrap()), (bytes, made));
    assert_eq!(ok(&["kept", r])["live"], json!({"status": "kept", "id": first["id"]}));
    let again = keep(&path, &[]);
    assert_eq!((&again["id"], &again["alreadyKept"], &again["check"]), (&first["id"], &json!(true), &json!("passed")));

    // A rejected version is never what a later one is read against.
    std::fs::write(&path, text(12.0)).unwrap();
    assert_eq!(keep(&path, &["--wait"])["against"], first["id"]);
}

#[test]
fn a_failed_check_stays_visible_and_only_a_reasoned_override_finishes_it() {
    let d = dir("fail");
    let path = d.join("r.json");
    let r = path.to_str().unwrap();
    let mut v: Value = serde_json::from_str(&text(8.0)).unwrap();
    // Asks for a clip that nothing makes.
    v["expectations"] = json!({"clips": ["nod", "moonwalk"]});
    std::fs::write(&path, v.to_string()).unwrap();
    let s = keep(&path, &["--wait"]);
    assert_eq!((&s["check"], &s["finished"]), (&json!("failed"), &json!(false)), "{s}");
    assert_eq!(s["failures"][0]["gate"], "clips exist and loop");
    assert!(run(&["kept", r, "--id", "0001", "--override"]).unwrap_err().contains("--note"));
    let o = ok(&["kept", r, "--id", "0001", "--override", "--note", "the clip comes later"]);
    assert_eq!((&o["check"], &o["finished"], &o["failures"][0]["gate"]), (&json!("failed"), &json!(true), &json!("clips exist and loop")), "{o}");
    // The next version still says the failure is there.
    v["name"] = json!("Kept");
    std::fs::write(&path, v.to_string()).unwrap();
    let next = keep(&path, &["--wait"]);
    assert_eq!(next["changes"]["gates"], json!({"newlyFailing": [], "stillFailing": ["clips exist and loop"], "fixed": []}), "{next}");
    assert_eq!(next["finished"], false);
    // A kept copy that someone edits is refused, not passed off as checked.
    let copy = d.join("kept/r/0001/recipe.json");
    std::fs::write(&copy, text(9.0)).unwrap();
    assert!(run(&["kept", r, "--id", "0001", "--restore"]).unwrap_err().contains("edited after it was kept"));
}

#[test]
fn a_check_that_died_says_so_and_can_be_asked_for_again() {
    let d = dir("died");
    let path = d.join("r.json");
    std::fs::write(&path, text(8.0)).unwrap();
    keep(&path, &["--wait"]);
    let v = d.join("kept/r/0001");
    // As a killed check leaves it: no result, nobody holding the lock, a while ago.
    std::fs::remove_file(v.join("check.json")).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for f in ["version.json", "check.log"] { if let Ok(f) = std::fs::File::options().write(true).open(v.join(f)) { f.set_modified(old).unwrap(); } }
    let s = ok(&["kept", path.to_str().unwrap(), "--id", "0001"]);
    assert_eq!((&s["check"], &s["finished"]), (&json!("interrupted"), &json!(false)));
    assert_eq!(keep(&path, &["--wait"])["check"], "passed");
}

fn edit(path: &Path, f: impl Fn(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(path, v.to_string()).unwrap();
}

/// A result vouches for one build of the engine and for the bytes it checked.
#[test]
fn a_passed_check_does_not_vouch_for_another_engine_or_other_bytes() {
    let d = dir("vouch");
    let path = d.join("r.json");
    let r = path.to_str().unwrap();
    std::fs::write(&path, text(8.0)).unwrap();
    let first = keep(&path, &["--wait"]);
    let v = d.join("kept/r/0001");
    let glb = PathBuf::from(first["files"]["glb"].as_str().unwrap());
    let good = std::fs::read(&glb).unwrap();
    let see = || ok(&["kept", r, "--id", "0001"]);

    // Other bytes in place of the export, then none.
    let mut other = good.clone();
    *other.last_mut().unwrap() ^= 1;
    std::fs::write(&glb, &other).unwrap();
    let s = see();
    assert_eq!((&s["check"], &s["was"], &s["finished"]), (&json!("damaged"), &json!("passed"), &json!(false)), "{s}");
    assert!(s["problem"].as_str().unwrap().contains("changed after it was checked"), "{s}");
    assert_eq!(ok(&["kept", r])["live"]["status"], "unchecked");
    std::fs::remove_file(&glb).unwrap();
    assert!(see()["problem"].as_str().unwrap().contains("missing"));
    // Keeping the same recipe makes and checks the export again.
    let again = keep(&path, &["--wait"]);
    assert_eq!((&again["id"], &again["check"], std::fs::read(&glb).unwrap() == good), (&first["id"], &json!("passed"), true), "{again}");

    // The same package version, built from other code.
    for f in ["version.json", "check.json"] { edit(&v.join(f), |x| x["engine"] = json!("0".repeat(64))); }
    let s = see();
    assert_eq!((&s["check"], &s["was"], &s["finished"]), (&json!("stale"), &json!("passed"), &json!(false)), "{s}");
    assert_eq!(ok(&["kept", r])["live"]["status"], "unchecked");
    let new = keep(&path, &["--wait"]);
    assert_eq!((&new["alreadyKept"], &new["check"], &new["against"], &new["changes"]["engineChanged"]), (&Value::Null, &json!("passed"), &first["id"], &json!(true)), "{new}");
    assert_eq!(new["changes"]["same"], true);
    // It is still there to look at and to go back to.
    std::fs::write(&path, text(20.0)).unwrap();
    ok(&["kept", r, "--id", "0001", "--restore"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text(8.0));

    // Kept by one build and checked by the next: the result is the checker's.
    edit(&d.join("kept/r/0002/version.json"), |x| x["engine"] = json!("0".repeat(64)));
    assert_eq!(ok(&["kept", r, "--id", "0002"])["check"], "passed");

    // An edited recipe copy is not the version that was checked.
    std::fs::write(d.join("kept/r/0002/recipe.json"), text(9.0)).unwrap();
    let s = ok(&["kept", r, "--id", "0002"]);
    assert_eq!((&s["check"], &s["finished"]), (&json!("damaged"), &json!(false)), "{s}");
    assert_eq!(keep(&path, &["--wait"])["id"].as_str().unwrap()[..4], *"0003");
}

#[test]
fn recipes_side_by_side_keep_their_own_histories() {
    let d = dir("pair");
    let (a, b) = (d.join("a.json"), d.join("b.json"));
    std::fs::write(&a, text(8.0)).unwrap();
    std::fs::write(&b, text(12.0)).unwrap();
    let first = keep(&a, &["--wait"]);
    let other = keep(&b, &["--wait"]);
    assert_eq!((&other["changes"]["first"], &other["against"]), (&json!(true), &Value::Null), "b was read against a: {other}");
    assert_eq!(ok(&["kept", a.to_str().unwrap()])["versions"].as_array().unwrap().len(), 1);
    // One folder for both, on request: numbered together, never mixed.
    let shared = d.join("shared");
    let out = ["--out", shared.to_str().unwrap(), "--wait"];
    keep(&a, &out);
    // The same bytes as a: still b's own version.
    std::fs::write(&b, text(8.0)).unwrap();
    let theirs = keep(&b, &out);
    assert_eq!((&theirs["alreadyKept"], &theirs["changes"]["first"]), (&Value::Null, &json!(true)), "{theirs}");
    let e = run(&["kept", b.to_str().unwrap(), "--out", out[1], "--id", "0001", "--restore"]).unwrap_err();
    assert!(e.contains("no kept version 0001 of"), "{e}");
    std::fs::write(&a, text(10.0)).unwrap();
    assert_eq!(keep(&a, &out)["against"].as_str().unwrap()[..4], *"0001", "a was read against b");

    // A project that is moved keeps its history.
    let moved = d.with_extension("moved");
    let _ = std::fs::remove_dir_all(&moved);
    std::fs::rename(&d, &moved).unwrap();
    let rows = ok(&["kept", moved.join("a.json").to_str().unwrap()]);
    assert_eq!((&rows["versions"][0]["id"], &rows["versions"][0]["check"]), (&first["id"], &json!("passed")), "{rows}");
}
