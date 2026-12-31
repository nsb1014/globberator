//! `keep` through the real command, whose check runs in a process of its own.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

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
    r["rig"]["constraints"]["chest"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":35});
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}}});
    r["motion"]["include"] = json!(["nod"]);
    format!("\n  {r}\n\n")
}
const ALL:&str="clips,ground,pieces,overlap,stretch,bend";
const SMALL: [&str; 4] = ["--lods", "600,300", "--texture", "64"];
fn keep(r: &Path, more: &[&str]) -> Value { ok(&[&["keep", r.to_str().unwrap()], more, &SMALL].concat()) }

#[test]
fn a_check_belongs_to_the_version_it_was_asked_for_and_going_back_builds_nothing() {
    let d = dir("cycle");
    let path = d.join("r.json");
    let r = path.to_str().unwrap();
    let good = text(8.0);
    std::fs::write(&path, &good).unwrap();
    let first = keep(&path, &["--note", "start", "--check",ALL,"--wait"]);
    assert_eq!((&first["check"], &first["finished"], &first["changes"]["first"]), (&json!("passed"), &json!(true), &json!(true)), "{first}");

    // Keep an edit, and edit again while its check runs behind us.
    std::fs::write(&path, text(20.0)).unwrap();
    let second = keep(&path, &["--note", "nod further","--check",ALL]);
    assert!(matches!(second["check"].as_str(),Some("pending"|"passed")));
    assert_eq!(second["finished"],true,"{second}");
    std::fs::write(&path, text(31.0)).unwrap();
    let during = ok(&["kept", r]);
    assert_eq!(during["live"]["status"], "unchecked", "{during}");
    let done = ok(&["kept", r, "--id", "0002", "--wait"]);
    assert_eq!((&done["check"], &done["against"]), (&json!("passed"), &first["id"]), "{done}");
    // Export is now synchronous by design; only the selected diagnostics
    // use the worker. Readiness and the queued request prove that boundary.
    assert!(Path::new(second["files"]["glb"].as_str().unwrap()).is_file());
    let request:Value=serde_json::from_slice(&std::fs::read(Path::new(second["folder"].as_str().unwrap()).join("request.json")).unwrap()).unwrap();
    assert_eq!(request["checks"].as_array().unwrap().len(),6);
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
    assert_eq!(keep(&path, &["--wait","--check",ALL])["against"], first["id"]);
}

#[test]
fn a_failed_check_stays_visible_and_delivery_does_not_require_override() {
    let d = dir("fail");
    let path = d.join("r.json");
    let r = path.to_str().unwrap();
    let mut v: Value = serde_json::from_str(&text(8.0)).unwrap();
    // Asks for a clip that nothing makes.
    v["expectations"] = json!({"clips": ["nod", "moonwalk"]});
    std::fs::write(&path, v.to_string()).unwrap();
    let untouched=keep(&path,&[]);
    assert_eq!((&untouched["check"],&untouched["pass"]),(&json!("not run"),&Value::Null));
    assert_eq!(untouched["checks"],"none requested");
    assert!(untouched.get("notRun").is_none());
    let artifact:Value=serde_json::from_slice(&std::fs::read(Path::new(untouched["folder"].as_str().unwrap()).join("artifact.json")).unwrap()).unwrap();
    assert!(artifact["notRun"].as_array().unwrap().iter().any(|r|r["check"]=="clips" && r["detail"]=="moonwalk" && r["action"]=="keep RECIPE --check clips"));
    let error=run(&["keep",r,"--check",""]).unwrap_err();
    assert!(error.contains("--check") && !error.contains("--only"),"{error}");
    let s=keep(&path,&["--wait","--check",ALL]);
    assert_eq!(s["id"],untouched["id"]);
    assert_eq!((&s["check"], &s["finished"]), (&json!("failed"), &json!(true)), "{s}");
    let delivered=ok(&["kept",r,"--deliver",d.join("failed-delivery").to_str().unwrap(),"--no-video"]);
    assert_eq!((&delivered["check"],&delivered["failures"]),(&s["check"],&s["failures"]));
    assert_eq!(s["failures"][0]["gate"], "clips exist and loop endpoints match");
    assert!(run(&["kept", r, "--id", "0001", "--override"]).unwrap_err().contains("--note"));
    let o = ok(&["kept", r, "--id", "0001", "--override", "--note", "the clip comes later"]);
    assert_eq!((&o["check"], &o["finished"], &o["failures"][0]["gate"]), (&json!("failed"), &json!(true), &json!("clips exist and loop endpoints match")), "{o}");
    // The next version still says the failure is there.
    v["name"] = json!("Kept");
    std::fs::write(&path, v.to_string()).unwrap();
    let next = keep(&path, &["--wait","--check",ALL]);
    assert_eq!(next["changes"]["gates"], json!({"newlyFailing": [], "stillFailing": ["clips exist and loop endpoints match"], "fixed": []}), "{next}");
    assert_eq!(next["finished"], true);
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
    keep(&path, &["--wait","--check","clips"]);
    let v = d.join("kept/r/0001");
    // As a killed check leaves it: no result, nobody holding the lock, a while ago.
    std::fs::remove_file(v.join("check.json")).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for f in ["version.json", "check.log","request.json"] { if let Ok(f) = std::fs::File::options().write(true).open(v.join(f)) { f.set_modified(old).unwrap(); } }
    let s = ok(&["kept", path.to_str().unwrap(), "--id", "0001"]);
    assert_eq!((&s["check"], &s["finished"]), (&json!("interrupted"), &json!(true)));
    assert_eq!(keep(&path, &["--wait","--check","clips"])["check"], "partial");
}

fn edit(path: &Path, f: impl Fn(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(path, v.to_string()).unwrap();
}

/// A result vouches for one build of the engine and for the bytes it checked.
#[test]
fn artifact_damage_and_stale_evidence_are_distinct() {
    let d=dir("vouch");
    let path=d.join("r.json"); let r=path.to_str().unwrap();
    std::fs::write(&path,text(8.)).unwrap();
    let first=keep(&path,&["--wait","--check","clips"]);
    let folder=Path::new(first["folder"].as_str().unwrap());
    let glb=PathBuf::from(first["files"]["glb"].as_str().unwrap());
    let good=std::fs::read(&glb).unwrap();
    edit(&folder.join("check.json"),|x|x["engine"]=json!("0".repeat(64)));
    let stale=ok(&["kept",r,"--id",first["id"].as_str().unwrap()]);
    assert_eq!((&stale["check"],&stale["finished"],&stale["pass"]),(&json!("stale"),&json!(true),&Value::Null));
    let delivered=ok(&["kept",r,"--deliver",d.join("stale").to_str().unwrap(),"--no-video"]);
    assert!(delivered["files"]["checkReport"].is_null());
    assert_eq!(std::fs::read(delivered["files"]["glb"].as_str().unwrap()).unwrap(),good);
    let again=keep(&path,&["--wait","--check","clips"]);
    assert_eq!(again["id"],first["id"]);assert_eq!(again["check"],"partial");
    let mut changed=good.clone(); *changed.last_mut().unwrap()^=1; std::fs::write(&glb,&changed).unwrap();
    let s=ok(&["kept",r,"--id",first["id"].as_str().unwrap()]);
    assert_eq!((&s["check"],&s["finished"]),(&json!("damaged"),&json!(false)));
    assert!(run(&["kept",r,"--id",first["id"].as_str().unwrap(),"--deliver",d.join("bad").to_str().unwrap(),"--no-video"]).is_err());
    std::fs::remove_file(&glb).unwrap();
    assert!(ok(&["kept",r,"--id",first["id"].as_str().unwrap()])["problem"].as_str().unwrap().contains("missing"));
    let new=keep(&path,&[]); assert_ne!(new["id"],first["id"]);
    let folder=Path::new(new["folder"].as_str().unwrap());
    std::fs::remove_file(folder.join("artifact.json")).unwrap();
    assert!(run(&["kept",r,"--id",new["id"].as_str().unwrap(),"--deliver",d.join("unfinished").to_str().unwrap(),"--no-video"]).is_err());
    std::fs::write(folder.join("check.json"),"{}").unwrap();
    assert_eq!(ok(&["kept",r,"--id",new["id"].as_str().unwrap()])["check"],"incompatible");
}

#[test]
fn explicit_checks_enrich_one_frozen_export_and_never_run_on_delivery() {
    let d=dir("opt-in"); let path=d.join("r.json");let r=path.to_str().unwrap();
    std::fs::write(&path,text(8.)).unwrap();
    let first=keep(&path,&[]);
    assert_eq!((&first["check"],&first["finished"],&first["pass"]),(&json!("not run"),&json!(true),&Value::Null));
    assert_eq!(first["checks"],"none requested");
    assert!(first.get("notRun").is_none());
    let folder=Path::new(first["folder"].as_str().unwrap());
    let artifact:Value=serde_json::from_slice(&std::fs::read(folder.join("artifact.json")).unwrap()).unwrap();
    assert!(artifact["checks"].as_object().unwrap().values().all(|c|c["result"]=="not run"));
    assert!(!folder.join("check.log").exists() && !folder.join("request.json").exists());
    let immutable:Vec<_>=["glb","report","sheet","sidecar"].iter().map(|k| {
        let p=PathBuf::from(first["files"][k].as_str().unwrap());
        let b=std::fs::read(&p).unwrap();let t=std::fs::metadata(&p).unwrap().modified().unwrap();(p,b,t)
    }).collect();
    let plain=ok(&["kept",r,"--deliver",d.join("plain").to_str().unwrap(),"--no-video"]);
    assert_eq!(plain["check"],"not run");assert!(!folder.join("request.json").exists());
    assert!(plain["checks"].as_object().unwrap().values().all(|c|c["result"]=="not run"));
    let a=keep(&path,&["--check","ground","--wait"]);
    assert_eq!(a["id"],first["id"]);assert_eq!(a["check"],"partial");
    assert_ne!(a["checks"]["ground"]["result"],"not run");
    assert!(a["checks"].get("overlap").is_none());
    let a_report:Value=serde_json::from_slice(&std::fs::read(a["files"]["checkReport"].as_str().unwrap()).unwrap()).unwrap();
    assert_ne!(a_report["checks"]["ground"]["result"],"not run");
    assert_eq!(a_report["checks"]["overlap"]["result"],"not run");
    let b=keep(&path,&["--check","overlap","--wait"]);
    assert_eq!(b["id"],first["id"]);
    assert_ne!(b["checks"]["overlap"]["result"],"not run");
    assert!(b["checks"].get("ground").is_none() && b["checks"].get("clips").is_none());
    let b_report:Value=serde_json::from_slice(&std::fs::read(b["files"]["checkReport"].as_str().unwrap()).unwrap()).unwrap();
    assert_ne!(b_report["checks"]["ground"]["result"],"not run");
    assert_ne!(b_report["checks"]["overlap"]["result"],"not run");
    assert_eq!(b_report["checks"]["clips"]["result"],"not run");
    let c=keep(&path,&["--check","overlap","--wait"]);assert_eq!(c["id"],first["id"]);
    assert_eq!(ok(&["kept",r])["versions"].as_array().unwrap().len(),1);
    for (p,bytes,time) in immutable {assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(),time);}
    let saved:Value=serde_json::from_slice(&std::fs::read(b["files"]["checkReport"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(saved["glbSha256"],sha(&std::fs::read(first["files"]["glb"].as_str().unwrap()).unwrap()));
    let delivered=ok(&["kept",r,"--deliver",d.join("reviewed").to_str().unwrap(),"--no-video"]);
    assert_eq!(delivered["checks"],saved["checks"]);
    assert_eq!(std::fs::read(delivered["files"]["glb"].as_str().unwrap()).unwrap(),std::fs::read(first["files"]["glb"].as_str().unwrap()).unwrap());
}

#[test]
fn a_required_proportion_is_an_observation_until_pieces_is_requested() {
    let d=dir("anatomy-opt-in");
    let path=d.join("r.json");let r=path.to_str().unwrap();
    let mut recipe:Value=serde_json::from_str(&text(8.)).unwrap();
    recipe["anatomy"]=json!({"checks":[{"name":"trunk","metric":"distance","bones":["pelvis","chest"],"target":9.0,
        "tolerance":0.1,"required":true,"source":"test","confidence":"design"}]});
    std::fs::write(&path,recipe.to_string()).unwrap();
    let first=keep(&path,&[]);
    let saved:Value=serde_json::from_slice(&std::fs::read(first["files"]["report"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(saved["anatomy"]["pass"],Value::Null);
    assert_eq!(saved["anatomy"]["status"],"not run");
    assert_eq!(saved["anatomy"]["observedPass"],false);
    assert_eq!(first["checks"],"none requested");
    assert!(first.get("notRun").is_none());
    let artifact:Value=serde_json::from_slice(&std::fs::read(Path::new(first["folder"].as_str().unwrap()).join("artifact.json")).unwrap()).unwrap();
    assert!(artifact["notRun"].as_array().unwrap().iter().any(|r|r["check"]=="pieces"&&r["detail"]=="trunk"));
    let got=keep(&path,&["--check","pieces","--wait"]);
    assert_eq!(got["id"],first["id"]);
    assert_eq!((&got["pass"],&got["finished"]),(&json!(false),&json!(true)));
    assert_eq!(got["checks"]["pieces"]["result"],"failed");
    assert!(got["failures"].as_array().unwrap().iter().any(|r|r["gate"]=="required anatomy"&&r["pass"]==false));
    assert_eq!(ok(&["kept",r,"--deliver",d.join("out").to_str().unwrap(),"--no-video"])["check"],"failed");
}

#[test]
fn recipes_side_by_side_keep_their_own_histories() {
    let d = dir("pair");
    let (a, b) = (d.join("a.json"), d.join("b.json"));
    std::fs::write(&a, text(8.0)).unwrap();
    std::fs::write(&b, text(12.0)).unwrap();
    let first = keep(&a, &["--wait","--check",ALL]);
    let other = keep(&b, &["--wait","--check",ALL]);
    assert_eq!((&other["changes"]["first"], &other["against"]), (&json!(true), &Value::Null), "b was read against a: {other}");
    assert_eq!(ok(&["kept", a.to_str().unwrap()])["versions"].as_array().unwrap().len(), 1);
    // One folder for both, on request: numbered together, never mixed.
    let shared = d.join("shared");
    let out = ["--out", shared.to_str().unwrap(), "--wait","--check",ALL];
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

#[test]
fn what_is_delivered_is_what_was_checked_and_can_become_a_standard() {
    let d = dir("deliver");
    let (path, home) = (d.join("r.json"), d.to_str().unwrap().to_string());
    let r = path.to_str().unwrap();
    let to = |n: &str| d.join(n).to_str().unwrap().to_string();
    std::fs::write(&path, text(8.0)).unwrap();
    let kept = keep(&path, &["--wait", "--project", &home]);
    let glb = std::fs::read(kept["files"]["glb"].as_str().unwrap()).unwrap();

    let out = ok(&["kept", r, "--deliver", &to("out"), "--brief", "a trunk that nods", "--seconds", "1"]);
    assert_eq!((&out["id"], &out["check"], &out["clips"]), (&kept["id"], &json!("not run"), &json!(["nod"])), "{out}");
    let made: Value = serde_json::from_slice(&std::fs::read(d.join("out/delivery.json")).unwrap()).unwrap();
    assert_eq!(made["brief"], "a trunk that nods");
    let named: Vec<&String> = made["files"].as_object().unwrap().keys().collect();
    assert_eq!(named, ["recipe", "glb", "report", "sheet", "sidecar", "video"]);
    for f in made["files"].as_object().unwrap().values() {
        let b = std::fs::read(d.join("out").join(f["file"].as_str().unwrap())).unwrap();
        assert!(!b.is_empty());
        assert_eq!(f["sha256"], sha(&b).as_str(), "{f}");
    }
    assert_eq!(std::fs::read(d.join("out").join(made["files"]["glb"]["file"].as_str().unwrap())).unwrap(), glb);
    assert_eq!(std::fs::read_to_string(d.join("out/recipe.json")).unwrap(), text(8.0));
    // One second of a one-second clip at 30 frames a second is its real speed.
    let probe = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", &to("out/review.mp4")]).output();
    if let Ok(p) = probe { let long: f64 = String::from_utf8_lossy(&p.stdout).trim().parse().unwrap(); assert!((long - 1.0).abs() < 0.05, "{long}"); }

    // A folder in use is left alone, and an edit that nobody checked is not delivered.
    assert!(run(&["kept", r, "--deliver", &to("out")]).unwrap_err().contains("already has something"));
    std::fs::write(&path, text(20.0)).unwrap();
    assert!(run(&["kept", r, "--deliver", &to("no")]).unwrap_err().contains("edited since"));
    ok(&["kept", r, "--id", "0001", "--reject"]);
    assert!(run(&["kept", r, "--id", "0001", "--deliver", &to("no")]).unwrap_err().contains("rejected"));
    assert!(!d.join("no").exists());

    // Approved, it is what the next version is drawn beside, unless told otherwise.
    ok(&["reference", "promote", "v1", "--dir", &to("out"), "--project", &home]);
    let recorded=keep(&path,&["--project",&home]);
    assert!(recorded["files"]["standard"].is_null());
    let next=keep(&path,&["--wait","--project",&home,"--standard","v1"]);
    assert_eq!(recorded["id"],next["id"]);
    assert!(std::fs::metadata(next["files"]["standard"].as_str().unwrap()).unwrap().len() > 1000, "{next}");
    // It is only for looking at, so one that can't be drawn or is gone undoes nothing.
    let standard = d.join(".globberator/references/v1");
    let model = std::fs::read(standard.join("asset.glb")).unwrap();
    for (file, bytes) in [("asset.glb", &b"not a model"[..]), ("standard.json", b"")] {
        std::fs::write(standard.join(file), bytes).unwrap();
        if bytes.is_empty() { std::fs::remove_file(standard.join(file)).unwrap(); }
        let v = keep(&path, &["--wait", "--project", &home]);
        assert_eq!((&v["check"], &v["finished"]), (&json!("not run"), &json!(true)), "{file}: {v}");
        assert!(v["files"]["standard"].is_null(), "{file}: {v}");
    }
    // A version kept with no standard isn't handed back as if none was asked for.
    let none = keep(&path, &["--wait", "--project", &home, "--standard", "none"]);
    let lost = keep(&path, &["--wait", "--project", &home]);
    assert!(none["standard"].is_null() && lost["id"] != none["id"] && lost["standard"]["unavailable"].is_string(), "{none} {lost}");
    ok(&["kept", r, "--deliver", &to("lost"), "--id", lost["id"].as_str().unwrap(), "--no-video"]);
    let sent: Value = serde_json::from_slice(&std::fs::read(d.join("lost/delivery.json")).unwrap()).unwrap();
    assert_eq!(sent["standard"], lost["standard"]);
    assert!(run(&["keep", r, "--project", &home, "--standard", "v1"]).unwrap_err().contains("v1"), "one that is asked for by name must be there");
    std::fs::write(standard.join("asset.glb"), model).unwrap();
    std::fs::copy(d.join("out/delivery.json"), standard.join("standard.json")).unwrap();
    let plain = keep(&path, &["--wait", "--project", &home, "--standard", "none","--check",ALL]);
    assert!(plain["files"]["standard"].is_null() && plain["id"] != next["id"], "{plain}");

    // Moving the target is not the same as meeting it.
    assert!(plain["changes"]["anatomyChecksChanged"].is_null());
    let mut looser: Value = serde_json::from_str(&text(20.0)).unwrap();
    looser["anatomy"] = json!({"checks": [{"name": "legs", "metric": "limb_count", "role": "leg", "target": 0, "tolerance": 0.1, "source": "none are asked for", "confidence": "design"}]});
    std::fs::write(&path, looser.to_string()).unwrap();
    assert_eq!(keep(&path, &["--wait", "--project", &home,"--check",ALL])["changes"]["anatomyChecksChanged"], true);
}

/// The digest another program makes of the same bytes.
fn sha(b: &[u8]) -> String {
    use std::io::Write;
    let mut c = Command::new("sha256sum").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b).unwrap();
    String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()[..64].into()
}
