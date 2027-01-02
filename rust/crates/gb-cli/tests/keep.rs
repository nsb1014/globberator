//! `keep`: immutable artifacts, scoped explicit evidence and real delivery.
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
fn diagnostic(error:String)->Value {serde_json::from_str::<Value>(&error).unwrap()["diagnostic"].clone()}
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
const SMALL: [&str; 4] = ["--lods", "600,300", "--texture", "64"];
fn keep(r: &Path, more: &[&str]) -> Value { ok(&[&["keep", r.to_str().unwrap()], more, &SMALL].concat()) }


fn ready(v:&Value) {
    assert_eq!((&v["artifactStatus"],&v["artifactReady"],&v["finished"]),(&json!("ready"),&json!(true),&json!(true)),"{v}");
    for k in ["check","checks","pass","failures","notRun","changes"] {assert!(v.get(k).is_none(),"{k}: {v}");}
}
fn saved(v:&Value,k:&str)->PathBuf {PathBuf::from(v["files"][k].as_str().unwrap())}

#[test]
fn frozen_versions_and_restoration_preserve_exact_bytes_and_do_not_rebuild() {
    let d=dir("cycle");let path=d.join("r.json");let r=path.to_str().unwrap();
    let good=text(8.0);std::fs::write(&path,&good).unwrap();
    let first=keep(&path,&["--note","start"]);ready(&first);
    std::fs::write(&path,text(20.0)).unwrap();
    let second=keep(&path,&["--note","nod further"]);ready(&second);
    std::fs::write(&path,text(31.0)).unwrap();
    let during=ok(&["kept",r]);assert_eq!(during["live"]["status"],"not kept","{during}");
    let done=ok(&["kept",r,"--id","0002"]);ready(&done);
    assert_eq!(done["id"],second["id"]);
    // The previous comparison asserted clip changes with unchanged mesh data.
    // Compare the actual saved rest and animated meshes instead of check flags.
    let a=gb_tools::render::Source::from_glb(&saved(&first,"glb"),0).unwrap();
    let b=gb_tools::render::Source::from_glb(&saved(&second,"glb"),0).unwrap();
    let positions=|s:&gb_tools::render::Source,clip|s.scene(clip,0.5,None).unwrap().meshes.into_iter().map(|m|m.positions).collect::<Vec<_>>();
    assert_eq!(positions(&a,None),positions(&b,None));
    assert_ne!(positions(&a,Some("nod")),positions(&b,Some("nod")));
    assert_eq!(ok(&["kept",r])["live"]["status"],"not kept");
    assert_eq!(std::fs::read_to_string(&path).unwrap(),text(31.0),"keep touched the live recipe");
    let rejected=ok(&["kept",r,"--id","0002","--reject","--note","too far"]);
    assert_eq!((&rejected["finished"],&rejected["artifactStatus"],&rejected["decision"]["is"]),(&json!(false),&json!("ready"),&json!("rejected")));
    let glb=saved(&first,"glb");
    let (bytes,made)=(std::fs::read(&glb).unwrap(),std::fs::metadata(&glb).unwrap().modified().unwrap());
    let back=ok(&["kept",r,"--id","0001","--restore"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(),good);
    assert_eq!(std::fs::read_to_string(back["replacedRecipe"].as_str().unwrap()).unwrap(),text(31.0));
    assert_eq!((std::fs::read(&glb).unwrap(),std::fs::metadata(&glb).unwrap().modified().unwrap()),(bytes,made));
    assert_eq!(ok(&["kept",r])["live"],json!({"status":"kept","id":first["id"]}));
    let again=keep(&path,&[]);ready(&again);
    assert_eq!((&again["id"],&again["alreadyKept"]),(&first["id"],&json!(true)));
    assert_eq!(std::fs::metadata(&glb).unwrap().modified().unwrap(),made);
    assert_eq!(diagnostic(run(&["kept",r,"--id","0002","--deliver",d.join("rejected").to_str().unwrap(),"--no-video"]).unwrap_err())["code"],"keep.notReady");
}

#[test]
fn selected_clip_validation_and_removed_quality_options_do_not_approve_a_version() {
    let d=dir("missing");let path=d.join("r.json");let r=path.to_str().unwrap();
    let mut v:Value=serde_json::from_str(&text(8.)).unwrap();
    v["expectations"]=json!({"clips":["nod","moonwalk"]});
    // motion.include requests only nod; moonwalk is omitted, not evaluated.
    std::fs::write(&path,v.to_string()).unwrap();
    let kept=keep(&path,&[]);ready(&kept);
    let glb=saved(&kept,"glb");
    let before=std::fs::read(&glb).unwrap();
    let report=Command::new(env!("CARGO_BIN_EXE_globberator")).args(["validate","--glb",glb.to_str().unwrap(),"--clips","moonwalk"]).output().unwrap();
    assert!(!report.status.success());
    let missing:Value=serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(missing["valid"],true);
    assert_eq!(missing["requiredClipsReadable"],false);
    assert_eq!(missing["missingRequiredClips"],json!(["moonwalk"]));
    assert_eq!(std::fs::read(&glb).unwrap(),before);
    for flag in ["--check","--wait"] {
        let args=if flag=="--check" {vec!["keep",r,flag,"pieces"]}else{vec!["keep",r,flag]};
        let d=diagnostic(run(&args).unwrap_err());assert_eq!(d["code"],"argument.retired");assert_eq!(d["path"],flag);assert!(d.get("received").is_some());
    }
    let diag=diagnostic(run(&["kept",r,"--id","0001","--override","--note","ignore"]).unwrap_err());assert_eq!(diag["code"],"argument.retired");assert_eq!(diag["path"],"--override");assert_eq!(diag["received"],true);
    let delivered=ok(&["kept",r,"--deliver",d.join("delivery").to_str().unwrap(),"--no-video"]);
    assert_eq!(delivered["artifactReady"],true);assert!(delivered.get("check").is_none());
    let copy=d.join("kept/r/0001/recipe.json");
    std::fs::write(&copy,text(9.)).unwrap();
    assert_eq!(diagnostic(run(&["kept",r,"--id","0001","--restore"]).unwrap_err())["code"],"keep.recipeChanged");
}

#[test]
fn an_interrupted_export_is_not_ready_and_can_be_retried() {
    let d=dir("interrupted");let path=d.join("r.json");let r=path.to_str().unwrap();
    std::fs::write(&path,text(8.)).unwrap();let first=keep(&path,&[]);
    let v=Path::new(first["folder"].as_str().unwrap());
    let glb=saved(&first,"glb");let bytes=std::fs::read(&glb).unwrap();
    std::fs::remove_file(v.join("artifact.json")).unwrap();
    let old=std::time::SystemTime::now()-std::time::Duration::from_secs(60);
    std::fs::File::options().write(true).open(v.join("version.json")).unwrap().set_modified(old).unwrap();
    let state=ok(&["kept",r,"--id","0001"]);
    assert_eq!((&state["artifactStatus"],&state["finished"]),(&json!("interrupted"),&json!(false)));
    let retried=keep(&path,&[]);ready(&retried);
    assert_eq!(retried["id"],first["id"]);
    assert_eq!(std::fs::read(&glb).unwrap(),bytes);
}

#[test]
fn artifact_damage_and_stale_or_historical_evidence_are_distinct() {
    let d=dir("vouch");let path=d.join("r.json");let r=path.to_str().unwrap();
    std::fs::write(&path,text(8.)).unwrap();let first=keep(&path,&[]);ready(&first);
    let folder=Path::new(first["folder"].as_str().unwrap());
    let glb=saved(&first,"glb");let good=std::fs::read(&glb).unwrap();
    // Legacy quality metadata (including override) cannot be current approval.
    std::fs::write(folder.join("check.json"),json!({"pass":true,"status":"passed","files":{"checkReport":"check.json"}}).to_string()).unwrap();
    std::fs::write(folder.join("decision.json"),json!({"is":"overridden","note":"old check"}).to_string()).unwrap();
    std::fs::write(folder.join("review.json"),json!({"glbSha256":sha(&good),"engine":"0".repeat(64),"files":{},"reference":{"lockId":"stale"}}).to_string()).unwrap();
    let stale=ok(&["kept",r,"--id",first["id"].as_str().unwrap()]);ready(&stale);
    assert!(stale.get("decision").is_none());assert!(stale["reference"].is_null());assert!(stale["reviewProblem"].is_string());
    let delivered=ok(&["kept",r,"--deliver",d.join("stale").to_str().unwrap(),"--no-video"]);
    assert!(delivered["files"]["checkReport"].is_null());
    assert_eq!(std::fs::read(saved(&delivered,"glb")).unwrap(),good);
    let again=keep(&path,&[]);ready(&again);assert_eq!(again["id"],first["id"]);
    let mut changed=good.clone();*changed.last_mut().unwrap()^=1;std::fs::write(&glb,&changed).unwrap();
    let state=ok(&["kept",r,"--id",first["id"].as_str().unwrap()]);
    assert_eq!((&state["artifactStatus"],&state["finished"]),(&json!("damaged"),&json!(false)));
    assert!(run(&["kept",r,"--id",first["id"].as_str().unwrap(),"--deliver",d.join("bad").to_str().unwrap(),"--no-video"]).is_err());
    std::fs::remove_file(&glb).unwrap();
    assert!(ok(&["kept",r,"--id",first["id"].as_str().unwrap()])["problem"].as_str().unwrap().contains("missing"));
    let new=keep(&path,&[]);ready(&new);assert_ne!(new["id"],first["id"]);
    let folder=Path::new(new["folder"].as_str().unwrap());
    std::fs::remove_file(folder.join("artifact.json")).unwrap();
    assert!(run(&["kept",r,"--id",new["id"].as_str().unwrap(),"--deliver",d.join("unfinished").to_str().unwrap(),"--no-video"]).is_err());
    std::fs::write(folder.join("check.json"),"{}").unwrap();
    assert_eq!(ok(&["kept",r,"--id",new["id"].as_str().unwrap()])["artifactStatus"],"incompatible");
}

#[test]
fn selected_pictures_never_change_a_frozen_export_or_create_approval() {
    let d=dir("opt-in");let path=d.join("r.json");let r=path.to_str().unwrap();
    std::fs::write(&path,text(8.)).unwrap();
    let first=keep(&path,&[]);ready(&first);
    let folder=Path::new(first["folder"].as_str().unwrap());
    let artifact:Value=serde_json::from_slice(&std::fs::read(folder.join("artifact.json")).unwrap()).unwrap();
    for key in ["check","checks","pass","notRun"] {assert!(artifact.get(key).is_none());}
    for name in ["check.log","check.json","request.json","review.json"] {assert!(!folder.join(name).exists());}
    let immutable:Vec<_>=["glb","report","sheet","sidecar"].iter().map(|k|{
        let p=saved(&first,k);let b=std::fs::read(&p).unwrap();let t=std::fs::metadata(&p).unwrap().modified().unwrap();(p,b,t)
    }).collect();
    let glb=saved(&first,"glb");let glb=glb.to_str().unwrap();
    let plain=ok(&["kept",r,"--deliver",d.join("plain").to_str().unwrap(),"--no-video"]);
    assert_eq!(plain["artifactReady"],true);assert!(plain.get("check").is_none());
    for show in ["floor","overlap"] {
        let out=ok(&["render","--glb",glb,"--show",show,"--out",d.join(show).to_str().unwrap()]);
        assert!(Path::new(out["contactSheet"].as_str().unwrap()).is_file(),"{out}");
        assert!(out.get("pass").is_none(),"{out}");
    }
    let again=keep(&path,&[]);ready(&again);assert_eq!(again["id"],first["id"]);
    assert_eq!(ok(&["kept",r])["versions"].as_array().unwrap().len(),1);
    for (p,bytes,time) in immutable {assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(),time);}
    let delivered=ok(&["kept",r,"--deliver",d.join("reviewed").to_str().unwrap(),"--no-video"]);
    assert_eq!(std::fs::read(saved(&delivered,"glb")).unwrap(),std::fs::read(glb).unwrap());
}

#[test]
fn a_required_proportion_is_measured_on_a_deliverable_artifact() {
    let d=dir("anatomy");let path=d.join("r.json");let r=path.to_str().unwrap();
    let mut recipe:Value=serde_json::from_str(&text(8.)).unwrap();
    recipe["anatomy"]=json!({"checks":[{"name":"trunk","metric":"distance","bones":["pelvis","chest"],"target":9.0,
        "tolerance":0.1,"required":true,"source":"test","confidence":"design"}]});
    std::fs::write(&path,recipe.to_string()).unwrap();
    let first=keep(&path,&[]);ready(&first);
    let report:Value=serde_json::from_slice(&std::fs::read(saved(&first,"report")).unwrap()).unwrap();
    let violations=report["authoredContracts"]["violations"].as_array().unwrap();
    assert!(violations.iter().any(|v|v["code"]=="anatomy.required" && v.to_string().contains("trunk")),"{violations:?}");
    let delivered=ok(&["kept",r,"--deliver",d.join("out").to_str().unwrap(),"--no-video"]);
    assert_eq!(delivered["artifactReady"],true);
    assert_eq!(std::fs::read(saved(&delivered,"report")).unwrap(),std::fs::read(saved(&first,"report")).unwrap());
}

#[test]
fn recipes_side_by_side_keep_their_own_histories() {
    let d=dir("pair");let (a,b)=(d.join("a.json"),d.join("b.json"));
    std::fs::write(&a,text(8.)).unwrap();std::fs::write(&b,text(12.)).unwrap();
    let first=keep(&a,&[]);ready(&first);let other=keep(&b,&[]);ready(&other);
    assert_eq!(ok(&["kept",a.to_str().unwrap()])["versions"].as_array().unwrap().len(),1);
    let shared=d.join("shared");let out=["--out",shared.to_str().unwrap()];
    let theirs_a=keep(&a,&out);
    std::fs::write(&b,text(8.)).unwrap();let theirs=keep(&b,&out);ready(&theirs);
    assert_ne!(theirs["folder"],theirs_a["folder"]);assert!(theirs.get("alreadyKept").is_none());
    assert_eq!(diagnostic(run(&["kept",b.to_str().unwrap(),"--out",out[1],"--id","0001","--restore"]).unwrap_err())["code"],"keep.unknownVersion");
    std::fs::write(&a,text(10.)).unwrap();
    let a_next=keep(&a,&out);assert_ne!(a_next["folder"],theirs["folder"]);
    assert_eq!(ok(&["kept",a.to_str().unwrap(),"--out",out[1]])["versions"].as_array().unwrap().len(),2);
    assert_eq!(ok(&["kept",b.to_str().unwrap(),"--out",out[1]])["versions"].as_array().unwrap().len(),1);
    let moved=d.with_extension("moved");let _=std::fs::remove_dir_all(&moved);std::fs::rename(&d,&moved).unwrap();
    let rows=ok(&["kept",moved.join("a.json").to_str().unwrap()]);
    assert_eq!((&rows["versions"][0]["id"],&rows["versions"][0]["artifactStatus"]),(&first["id"],&json!("ready")),"{rows}");
}

#[test]
fn what_is_delivered_is_what_was_kept_and_can_become_a_standard() {
    let d = dir("deliver");
    let (path, home) = (d.join("r.json"), d.to_str().unwrap().to_string());
    let r = path.to_str().unwrap();
    let to = |n: &str| d.join(n).to_str().unwrap().to_string();
    std::fs::write(&path, text(8.0)).unwrap();
    let kept = keep(&path, &["--project", &home]);
    let glb = std::fs::read(kept["files"]["glb"].as_str().unwrap()).unwrap();

    let out = ok(&["kept", r, "--deliver", &to("out"), "--brief", "a trunk that nods", "--seconds", "1"]);
    assert_eq!((&out["id"], &out["artifactStatus"], &out["clips"]), (&kept["id"], &json!("ready"), &json!(["nod"])), "{out}");
    assert!(out.get("check").is_none());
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
    assert_eq!(diagnostic(run(&["kept", r, "--deliver", &to("out")]).unwrap_err())["code"],"keep.destinationNotEmpty");
    std::fs::write(&path, text(20.0)).unwrap();
    assert_eq!(diagnostic(run(&["kept", r, "--deliver", &to("no")]).unwrap_err())["code"],"keep.notKept");
    ok(&["kept", r, "--id", "0001", "--reject"]);
    assert_eq!(diagnostic(run(&["kept", r, "--id", "0001", "--deliver", &to("no")]).unwrap_err())["code"],"keep.notReady");
    assert!(!d.join("no").exists());

    // Approved, it is what the next version is drawn beside, unless told otherwise.
    ok(&["reference", "promote", "v1", "--dir", &to("out"), "--project", &home]);
    let recorded=keep(&path,&["--project",&home]);
    assert!(recorded["files"]["standard"].is_null());
    let next=keep(&path,&["--project",&home,"--standard","v1"]);
    assert_eq!(recorded["id"],next["id"]);
    assert!(std::fs::metadata(next["files"]["standard"].as_str().unwrap()).unwrap().len() > 1000, "{next}");
    // It is only for looking at, so one that can't be drawn or is gone undoes nothing.
    let standard = d.join(".globberator/references/v1");
    let model = std::fs::read(standard.join("asset.glb")).unwrap();
    for (file, bytes) in [("asset.glb", &b"not a model"[..]), ("standard.json", b"")] {
        std::fs::write(standard.join(file), bytes).unwrap();
        if bytes.is_empty() { std::fs::remove_file(standard.join(file)).unwrap(); }
        let v = keep(&path, &["--project", &home]);
        ready(&v);
        assert!(v["files"]["standard"].is_null(), "{file}: {v}");
    }
    // A version kept with no standard isn't handed back as if none was asked for.
    let none = keep(&path, &["--project", &home, "--standard", "none"]);
    let lost = keep(&path, &["--project", &home]);
    assert!(none["standard"].is_null() && lost["id"] != none["id"] && lost["standard"]["unavailable"].is_string(), "{none} {lost}");
    ok(&["kept", r, "--deliver", &to("lost"), "--id", lost["id"].as_str().unwrap(), "--no-video"]);
    let sent: Value = serde_json::from_slice(&std::fs::read(d.join("lost/delivery.json")).unwrap()).unwrap();
    assert_eq!(sent["standard"], lost["standard"]);
    let diag=diagnostic(run(&["keep",r,"--project",&home,"--standard","v1"]).unwrap_err());assert_eq!(diag["code"],"project.unknownReference");assert_eq!(diag["received"],"v1");assert_eq!(diag["allowed"]["required"],json!(["standard.json","asset.glb"]));
    std::fs::write(standard.join("asset.glb"), model).unwrap();
    std::fs::copy(d.join("out/delivery.json"), standard.join("standard.json")).unwrap();
    let plain = keep(&path, &["--project", &home, "--standard", "none"]);
    assert!(plain["files"]["standard"].is_null() && plain["id"] != next["id"], "{plain}");

    // Changing declared proportions remains visible in the native factual report,
    // but does not manufacture a quality comparison or automatic approval.
    let mut looser: Value = serde_json::from_str(&text(20.0)).unwrap();
    looser["anatomy"] = json!({"checks": [{"name": "legs", "metric": "limb_count", "role": "leg", "target": 0, "tolerance": 0.1, "source": "none are asked for", "confidence": "design"}]});
    std::fs::write(&path, looser.to_string()).unwrap();
    let changed=keep(&path,&["--project",&home]);ready(&changed);
    let measured:Value=serde_json::from_slice(&std::fs::read(saved(&changed,"report")).unwrap()).unwrap();
    assert!(measured["anatomy"]["checks"].as_array().unwrap().iter().any(|a|a["name"]=="legs"),"{measured}");
}

/// The digest another program makes of the same bytes.
fn sha(b: &[u8]) -> String {
    use std::io::Write;
    let mut c = Command::new("sha256sum").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b).unwrap();
    String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()[..64].into()
}
