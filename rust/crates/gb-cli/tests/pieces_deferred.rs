//! #265: optional broad connection and hidden-piece review must not slow
//! every export. The same exact kept file can be reviewed later.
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
fn build_declared_only_then_pieces_rechecks_exact_frozen_export() {
    let d = Temp::new("many");
    fs::write(d.path("r.json"), many_pieces(16).to_string()).unwrap();
    let plain = run(&d, &[&["build","r.json","--out","build"][..],&OPTIONS].concat());
    let b = report(&d,&plain["report"]);
    assert_eq!(plain["connectionCoverage"]["implied"]["status"],"not run");
    assert_eq!(plain["buriedCoverage"],"not run");
    assert!(b["connections"]["implied"].is_null());
    assert!(b["buried"].is_null());
    assert_eq!(b["connections"]["connections"].as_array().unwrap().len(),2);
    assert_eq!(b["connections"]["gated"],json!(["loose"]));
    let rows=b["connections"]["connections"].as_array().unwrap();
    assert!(rows.iter().any(|c|c["name"]=="hidden"&&c["pass"]==true));
    let t = &b["timings"];
    let sum: u64=["assemble","sculptRepair","rom","motion","lod","bake","layers","connections","buried","connectionInputs","export","other"]
        .iter().map(|k|t[*k].as_u64().unwrap_or(0)).sum();
    assert_eq!(sum,t["build"].as_u64().unwrap());
    assert_eq!(t["buried"],0);
    let checked=run(&d,&[&["check","r.json","--only","pieces","--fresh","--out","check"][..],&OPTIONS].concat());
    let c=report(&d,&checked["report"]);
    assert_eq!(file(&d,&plain["glb"]),file(&d,&checked["glb"]),"optional review cannot change the GLB");
    assert_eq!(c["connections"]["coverage"]["implied"]["status"],"measured");
    assert_eq!(c["buriedCoverage"],"measured");
    assert!(c["buried"].as_array().unwrap().iter().any(|v|v=="hidden"),"{}",c["buried"]);
    assert_eq!(c["connections"]["gated"],b["connections"]["gated"]);
    assert_eq!(checked["pass"],false);
    assert!(c["gates"]["gates"].as_array().unwrap().iter().any(|g|g["gate"]=="connections"&&g["pass"]==false));

    let first=run(&d,&[&["keep","r.json"][..],&OPTIONS].concat());
    let before_glb=file(&d,&first["files"]["glb"]);
    let before_report=file(&d,&first["files"]["report"]);
    let saved:Value=serde_json::from_slice(&before_report).unwrap();
    assert_eq!(saved["buriedCoverage"],"not run");
    let reviewed=run(&d,&[&["keep","r.json","--check","pieces","--wait"][..],&OPTIONS].concat());
    assert_eq!(reviewed["id"],first["id"]);
    assert_eq!(reviewed["checks"]["pieces"]["result"],"failed","{reviewed}");
    assert_eq!(file(&d,&reviewed["files"]["glb"]),before_glb);
    assert_eq!(file(&d,&reviewed["files"]["report"]),before_report);
    assert_eq!(before_glb,file(&d,&plain["glb"]));
    let evidence=report(&d,&reviewed["files"]["checkReport"]);
    assert_eq!(evidence["connections"],c["connections"],"deferred and immediate review use the same measurements");
    assert_eq!(evidence["buried"],c["buried"]);
    assert!(evidence["pieceCheckTimings"]["connections"].is_number());
}

#[test]
fn stock_build_and_only_pieces_export_the_same_glb() {
    let d=Temp::new("stock");
    fs::write(d.path("r.json"),include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    let plain=run(&d,&[&["build","r.json","--out","build"][..],&OPTIONS].concat());
    let reviewed=run(&d,&[&["check","r.json","--only","pieces","--fresh","--out","check"][..],&OPTIONS].concat());
    assert_eq!(file(&d,&plain["glb"]),file(&d,&reviewed["glb"]));
    assert_eq!(plain["connectionCoverage"]["implied"]["status"],"not run");
    assert_eq!(report(&d,&reviewed["report"])["connections"]["coverage"]["implied"]["status"],"measured");
}
