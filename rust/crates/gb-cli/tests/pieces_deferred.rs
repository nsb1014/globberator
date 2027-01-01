//! Explicit connection contracts stay enforced; independent components can
//! be viewed on the actual immutable exported file without automatic grades.
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}, process::Command};

const BIN: &str = env!("CARGO_BIN_EXE_globberator");
const OPTIONS: [&str; 9] = ["--no-anim","--lods","3000,1500","--texture","64","--ao-rays","2","--smoothing","1"];

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("gb-deferred-pieces-{name}-{}",std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn path(&self, name: &str) -> PathBuf { self.0.join(name) }
}
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn run(root: &Temp, args: &[&str]) -> Value {
    let out = Command::new(BIN).current_dir(&root.0).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}
fn file(root: &Temp, v: &Value) -> Vec<u8> { fs::read(root.0.join(Path::new(v.as_str().unwrap()))).unwrap() }
fn report(root: &Temp, v: &Value) -> Value { serde_json::from_slice(&file(root, v)).unwrap() }

fn many_pieces(count: usize) -> Value {
    let mut r = gb_tools::ops::new_recipe("pieces", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let mut parts = vec![
        // The pin inside a blank trunk is the same known buried control as
        // the rows test. Authored overlap is allowed to be inside the host.
        json!({"uid":"hidden","part":"prims","orient":"native","inset":0.12,
            "mount":{"bind":["r0","r1",0.5],"theta":90},
            "connect":[{"mode":"overlap","to":"body"}],
            "params":{"joint":true,"shapes":[{"type":"plate","length":0.03,"width":0.02,"thickness":0.005}]}}),
        json!({"uid":"loose","part":"prims","surface":"separate","orient":"native",
            "mount":{"bind":["r0","r1",0.5],"theta":90,"frame":"world"},
            "connect":[{"mode":"overlap","to":"body"}],
            "params":{"joint":true,"offset":[0,0.4,0],"shapes":[{"type":"plate","length":0.06,"width":0.04,"thickness":0.008}]}})
    ];
    for i in 0..count {
        let t = 0.1 + 0.8 * (i as f64 + 0.5) / count as f64;
        parts.push(json!({"uid":format!("feather_{i}"),"part":"prims","surface":"independent","orient":"surface",
            "mount":{"bind":["r0","r1",t],"theta":if i%2==0 {0}else{180}},"inset":0.002,
            "params":{"shapes":[{"type":"plate","length":0.035,"width":0.025,"thickness":0.006}]}}));
    }
    r["parts"] = json!(parts);
    r
}


#[test]
fn declared_attachment_is_enforced_but_independent_piece_is_visual_evidence() {
    let d=Temp::new("many");
    let mut recipe=many_pieces(16);
    fs::write(d.path("r.json"),recipe.to_string()).unwrap();
    // The old pieces gate found the explicitly declared overlap on "loose".
    // Now ordinary build refuses this authored violation before any output.
    let bad=Command::new(BIN).current_dir(&d.0).args([&["build","r.json","--out","invalid"][..],&OPTIONS].concat()).output().unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("loose"),"{}",String::from_utf8_lossy(&bad.stderr));
    assert!(!d.path("invalid").exists());
    // A loose independent piece with no declared attachment is valid art.
    recipe["parts"][1].as_object_mut().unwrap().remove("connect");
    fs::write(d.path("r.json"),recipe.to_string()).unwrap();
    let plain=run(&d,&[&["build","r.json","--out","build"][..],&OPTIONS].concat());
    let b=report(&d,&plain["report"]);
    let rows=b["connections"]["connections"].as_array().unwrap();
    assert_eq!(rows.len(),1,"{b}");
    assert!(rows.iter().any(|c|c["name"]=="hidden"&&c["pass"]==true));
    assert!(b["buried"].is_null());assert!(b.get("gates").is_none());assert!(b.get("flags").is_none());
    assert!(b["timings"]["buried"].as_u64().unwrap_or(0)==0);
    let bytes=file(&d,&plain["glb"]);
    let glb=plain["glb"].as_str().unwrap();
    let show=run(&d,&["render","--glb",glb,"--show","pieces","--out","shown"]);
    assert!(d.path(show["contactSheet"].as_str().unwrap()).is_file());
    assert!(show["show"]["measurement"]["components"].as_u64().unwrap()>1,"{show}");
    assert!(show.get("pass").is_none());assert_eq!(file(&d,&plain["glb"]),bytes);
    let first=run(&d,&[&["keep","r.json"][..],&OPTIONS].concat());
    let before_glb=file(&d,&first["files"]["glb"]);
    let before_report=file(&d,&first["files"]["report"]);
    assert_eq!(before_glb,bytes);
    let shown=run(&d,&["render","--glb",first["files"]["glb"].as_str().unwrap(),"--show","pieces","--out","kept-shown"]);
    assert_eq!(shown["show"]["measurement"]["components"],show["show"]["measurement"]["components"]);
    assert_eq!(file(&d,&first["files"]["glb"]),before_glb);
    assert_eq!(file(&d,&first["files"]["report"]),before_report);
    assert!(!d.path(first["folder"].as_str().unwrap()).join("check.json").exists());
}

#[test]
fn ordinary_build_and_visual_piece_review_use_the_same_glb() {
    let d=Temp::new("stock");
    fs::write(d.path("r.json"),include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    let plain=run(&d,&[&["build","r.json","--out","build"][..],&OPTIONS].concat());
    let bytes=file(&d,&plain["glb"]);let before=file(&d,&plain["report"]);
    let shown=run(&d,&["render","--glb",plain["glb"].as_str().unwrap(),"--show","pieces","--out","shown"]);
    assert!(shown["show"]["measurement"]["components"].as_u64().unwrap()>0);
    assert_eq!(file(&d,&plain["glb"]),bytes);assert_eq!(file(&d,&plain["report"]),before);
}
