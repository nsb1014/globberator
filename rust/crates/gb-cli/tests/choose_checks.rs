//! No aggregate quality checks: explicit pictures, native validity, authored
//! scoped contracts and independent deterministic builds through the CLI.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Project(PathBuf);
impl Drop for Project { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

impl Project {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("globberator-checks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Project(d)
    }
    fn run(&self, args: &[&str]) -> Result<Value, String> {
        let o = Command::new(env!("CARGO_BIN_EXE_globberator")).args(args).current_dir(&self.0).env_remove("GLOBBERATOR_PROJECT").output().unwrap();
        if o.status.success() { Ok(serde_json::from_slice(&o.stdout).unwrap()) } else { Err(String::from_utf8_lossy(&o.stderr).into()) }
    }
    fn build(&self,out:&str,extra:&[&str])->Value {
        let args=[&["build","r.json","--lods","600,300","--texture","64","--out",out][..],extra].concat();
        self.run(&args).unwrap_or_else(|e|panic!("{args:?}: {e}"))
    }
    fn report(&self,v:&Value)->Value {
        serde_json::from_slice(&std::fs::read(self.0.join(v["report"].as_str().unwrap())).unwrap()).unwrap()
    }
    fn bytes(&self,v:&Value)->Vec<u8> {std::fs::read(self.0.join(v["glb"].as_str().unwrap())).unwrap()}
    /// A trunk that nods and sways, `thick` at one end.
    fn write(&self, nod: f64, thick: f64) {
        let mut r = gb_tools::ops::new_recipe("chosen", "blank").unwrap();
        r["clay"]["voxel"] = json!(0.02);
        r["spine"][0]["w"] = json!(thick);
        // Same declared joint limits for each motion/body edit.
        r["rig"]["constraints"]["chest"] = json!({
            "type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":35,"twist":[0,0]
        });
        let clip = |axis: usize, deg: f64| { let mut k = json!([[0, 0, 0, 0], [0.5, 0, 0, 0], [1, 0, 0, 0]]); k[1][axis] = json!(deg); json!({"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": k}}) };
        r["motion"] = json!({"include": ["nod", "sway"], "clips": {"nod": clip(1, nod), "sway": clip(2, 12.0)}});
        std::fs::write(self.0.join("r.json"), r.to_string()).unwrap();
    }
}

#[test]
fn obsolete_quality_route_cannot_write_or_populate_a_cache() {
    let p=Project::new("only");p.write(9.,0.12);
    for args in [vec!["check"],vec!["check","r.json","--only","stretch","--out","refused"],vec!["build","r.json","--check","--out","refused"]] {
        let e=p.run(&args).unwrap_err();let d=serde_json::from_str::<Value>(&e).unwrap()["diagnostic"].clone();if args[0]=="check"{assert_eq!(d["code"],"command.retired");assert_eq!(d["path"],"command");assert_eq!(d["received"],"check");}else{assert_eq!(d["code"],"argument.retired");assert_eq!(d["path"],"--check");assert_eq!(d["received"],true);}
    }
    assert!(!p.0.join("refused").exists());assert!(!p.0.join(".globberator/checks").exists());
    let built=p.build("build",&[]);let report=p.report(&built);let bytes=p.bytes(&built);
    for key in ["checks","flags","gates","pass"]{assert!(report.get(key).is_none(),"{key}: {report}");}
    let glb=built["glb"].as_str().unwrap();
    let validity=p.run(&["validate","--glb",glb,"--clips","nod,sway"]).unwrap();
    assert_eq!((&validity["valid"],&validity["requiredClipsReadable"]),(&json!(true),&json!(true)));
    for mode in ["stretch","overlap","floor","pieces"] {
        let shown=p.run(&["render","--glb",glb,"--show",mode,"--clip","nod","--time","0.5","--out",mode]).unwrap();
        assert!(p.0.join(shown["contactSheet"].as_str().unwrap()).is_file());
        assert!(shown["show"]["measurement"].is_object(),"{shown}");
        assert!(shown.get("pass").is_none());assert_eq!(p.bytes(&built),bytes);
    }
    assert!(!p.0.join(".globberator/checks").exists());
}

#[test]
fn motion_and_shape_edits_change_actual_artifacts_not_cached_quality() {
    let p=Project::new("edit");p.write(9.,0.12);
    let a=p.build("a",&[]);
    let old=p.bytes(&a);
    let get=|v:&Value|gb_tools::render::Source::from_glb(&p.0.join(v["glb"].as_str().unwrap()),0).unwrap();
    let positions=|src:&gb_tools::render::Source,name|src.scene(name,0.5,None).unwrap().meshes.into_iter().map(|m|m.positions).collect::<Vec<_>>();
    let a_src=get(&a);
    p.write(14.,0.12);let b=p.build("b",&[]);let b_src=get(&b);
    assert_eq!(positions(&a_src,None),positions(&b_src,None));
    assert_eq!(positions(&a_src,Some("sway")),positions(&b_src,Some("sway")));
    assert_ne!(positions(&a_src,Some("nod")),positions(&b_src,Some("nod")));
    p.write(14.,0.13);let c=p.build("c",&[]);
    assert_ne!(positions(&b_src,None),positions(&get(&c),None));
    p.write(9.,0.12);let back=p.build("back",&[]);
    assert_eq!(p.bytes(&back),old);assert_eq!(p.bytes(&a),old);
}

#[test]
fn historical_result_files_are_neither_used_nor_overwritten() {
    let p=Project::new("damage");p.write(9.,0.12);
    let cache=p.0.join(".globberator/checks");std::fs::create_dir_all(&cache).unwrap();
    let stale=cache.join("old.json");
    let bogus=b"{\"pass\":true,\"flags\":[]}";
    std::fs::write(&stale,bogus).unwrap();
    let built=p.build("actual",&[]);assert!(p.report(&built).get("pass").is_none());
    let picture=p.run(&["render","--glb",built["glb"].as_str().unwrap(),"--show","stretch","--clip","nod","--time","0.5","--out","pic"]).unwrap();
    assert!(picture["show"]["measurement"]["measuredFaces"].as_u64().unwrap()>0);
    assert!(picture.get("pass").is_none());
    assert_eq!(std::fs::read(&stale).unwrap(),bogus);
    assert_eq!(std::fs::read_dir(cache).unwrap().count(),1);
}

#[test]
fn uncached_native_rebuild_is_an_internal_determinism_regression() {
    let p=Project::new("rebuild");p.write(9.,0.12);
    let recipe=gb_core::Recipe::load(&p.0.join("r.json")).unwrap();
    let opts=gb_tools::BuildOptions{triangles:vec![600,300],texture:64,uncached:true,..Default::default()};
    let first=gb_tools::build_asset(&recipe,&opts).unwrap();
    let second=gb_tools::build_asset(&recipe,&opts).unwrap();
    assert_eq!(first.glb,second.glb);
    assert!(!p.0.join(".globberator/checks").exists());
}

#[test]
fn omitted_required_clip_is_not_an_approval_and_explicit_absence_is_refused() {
    let p=Project::new("required");p.write(9.,0.12);
    let at=p.0.join("r.json");let mut r:Value=serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    r["expectations"]=json!({"clips":["nod","bow"]});
    std::fs::write(&at,r.to_string()).unwrap();
    let built=p.build("subset",&["--clips","nod"]);
    let glb=built["glb"].as_str().unwrap();
    let out=Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(&p.0).args(["validate","--glb",glb,"--clips","bow"]).output().unwrap();
    assert!(!out.status.success());
    let invalid_clip:Value=serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(invalid_clip["valid"],true);
    assert_eq!(invalid_clip["requiredClipsReadable"],false);
    assert_eq!(invalid_clip["missingRequiredClips"],json!(["bow"]));
    let e=p.run(&["build","r.json","--clips","bow","--out","invalid"]).unwrap_err();
    let d=serde_json::from_str::<Value>(&e).unwrap()["diagnostic"].clone();assert_eq!(d["code"],"motion.unavailable");assert_eq!(d["received"],"bow");assert!(!p.0.join("invalid").exists());
}

fn deformation_recipe(p:&Project)->Value {
    p.write(30.,0.12);
    let mut r:Value=serde_json::from_slice(&std::fs::read(p.0.join("r.json")).unwrap()).unwrap();
    r["expectations"]=json!({"deformations":(["chest","pelvis"].map(|b|json!({"clip":"nod","bone":b,"kind":"stretch",
        "region":{"center":[0,0,0],"radius":50},"limit":1.0001})))});
    r
}
fn rules(report:&Value)->&Vec<Value>{report["authoredContracts"]["deformations"]["rules"].as_array().unwrap()}

#[test]
fn declared_deformation_rules_are_measured_in_scope_and_visible_on_export() {
    let p=Project::new("declared");
    let at=p.0.join("r.json");let mut r=deformation_recipe(&p);
    let declared=r["expectations"]["deformations"].as_array_mut().unwrap();
    declared.push(json!({"clip":"nod","bone":"chest","kind":"compression","region":{"center":[0,0,0],"radius":50},"limit":0.99}));
    declared.push(json!({"clip":"nod","bone":"chest","kind":"fold","region":{"center":[0,0,0],"radius":50},"limit":1.0}));
    std::fs::write(&at,r.to_string()).unwrap();
    // The underlying native report retains exact authored measurements.
    // A publishing command produces the same observations for review.
    let raw=gb_tools::build_asset(&gb_core::Recipe::load(&at).unwrap(),&gb_tools::BuildOptions{
        triangles:vec![600,300],texture:64,..Default::default()}).unwrap();
    let measured=rules(&raw.report);
    assert!(measured[..2].iter().any(|r|r["status"]=="failed"),"{measured:?}");
    assert_eq!(measured[2]["status"],"passed");assert_eq!(measured[3]["status"],"passed");
    assert!(!measured[3]["samples"].is_null());
    let observed=p.build("observed",&[]);
    let report=p.report(&observed);
    // Persisted JSON uses the public writer's normalization (integral floats
    // print as integers). Compare every measured fact after that same numeric
    // normalization, without relaxing the values or omitting any fields.
    let native: Value = serde_json::from_str(&gb_tools::jsfmt::pretty(&json!(measured))).unwrap();
    assert_eq!(&report["authoredContracts"]["deformations"]["rules"],&native);
    let violations=report["authoredContracts"]["violations"].as_array().unwrap();
    assert!(violations.iter().any(|v|v.to_string().contains("stretch")));
    let misses:Vec<_>=violations.iter().filter(|v|v["code"]=="deformation.declared").cloned().collect();
    assert!(!misses.is_empty());
    let printed_misses:Vec<_>=observed["authoredMisses"].as_array().unwrap().iter()
        .filter(|v|v["code"]=="deformation.declared").cloned().collect();
    assert_eq!(printed_misses,misses,"the reply contains the raw declared deformation misses");
    assert!(observed["authoredMisses"].as_array().unwrap().iter().all(|v|
        v["code"]!="hold.unreached"&&v["code"]!="clip.required"));
    assert!(observed.get("authoredContracts").is_none());
    let declared=r["expectations"]["deformations"].as_array_mut().unwrap();
    for rule in &mut declared[..2] {rule["limit"]=json!(100.0);}
    declared.push(json!({"clip":"sway","bone":"chest","kind":"compression","region":{"center":[0,0,0],"radius":50},"limit":0.99}));
    std::fs::write(&at,r.to_string()).unwrap();
    let one=p.build("subset",&["--clips","nod"]);let report=p.report(&one);
    let subset=rules(&report);
    assert_eq!(subset[4]["status"],"not tested");assert_eq!(subset[4]["reason"],"clip not built");
    assert!(subset[..4].iter().all(|r|r["status"]=="passed"));
    let both=p.build("both",&[]);assert!(rules(&p.report(&both)).iter().all(|r|r["status"]=="passed"));
    assert!(both.get("authoredMisses").is_none(),"{both}");
    r["motion"]["include"]=json!(["nod"]);std::fs::write(&at,r.to_string()).unwrap();
    let included=p.build("include",&[]);
    assert_eq!(rules(&p.report(&included))[4]["reason"],"clip not built");
}

#[test]
fn keeping_an_omitted_limit_does_not_claim_a_previous_miss_was_repaired() {
    let p=Project::new("kept-scoped");
    let r=deformation_recipe(&p);std::fs::write(p.0.join("r.json"),r.to_string()).unwrap();
    let keep_args=&["keep","r.json","--lods","600,300","--texture","64"];
    let first=p.run(keep_args).unwrap();
    assert_eq!(first["artifactReady"],true);
    let failed=p.report(&json!({"report":first["files"]["report"]}));
    assert!(rules(&failed).iter().any(|r|r["status"]=="failed"));
    let before=std::fs::read(p.0.join(first["files"]["report"].as_str().unwrap())).unwrap();
    let next=p.run(&[&keep_args[..],&["--clips","sway"]].concat()).unwrap();
    assert_eq!(std::fs::read(p.0.join(first["files"]["report"].as_str().unwrap())).unwrap(),before);
    assert_eq!(next["artifactReady"],true);assert!(next.get("pass").is_none());
    let report=p.report(&json!({"report":next["files"]["report"]}));
    let omitted=rules(&report);assert_eq!(omitted.len(),2);
    assert!(omitted.iter().all(|r|r["status"]=="not tested"&&r["reason"]=="clip not built"));
    let delivery=p.run(&["kept","r.json","--id",next["id"].as_str().unwrap(),"--deliver","delivery","--no-video"]).unwrap();
    assert_eq!(std::fs::read(p.0.join(delivery["files"]["report"].as_str().unwrap())).unwrap(),
        std::fs::read(p.0.join(next["files"]["report"].as_str().unwrap())).unwrap());
}

#[test]
fn concurrent_native_exports_have_independent_outputs_and_preserve_other_scratch() {
    let p=Project::new("simultaneous");p.write(9.,0.12);
    let scratch=p.0.join("scratch");std::fs::create_dir(&scratch).unwrap();
    let previous=scratch.join("previous");std::fs::create_dir(&previous).unwrap();std::fs::write(previous.join("note"),b"previous").unwrap();
    let run=|out:&str| {
        Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(&p.0).env_remove("GLOBBERATOR_PROJECT")
            .env("TMPDIR",&scratch).env("TEMP",&scratch).env("TMP",&scratch)
            .args(["build","r.json","--lods","600,300","--texture","64","--out",out]).output().unwrap()
    };
    let (a,b)=std::thread::scope(|s| {
        let a=s.spawn(||run("a"));let b=s.spawn(||run("b"));(a.join().unwrap(),b.join().unwrap())
    });
    assert!(a.status.success(),"{}",String::from_utf8_lossy(&a.stderr));assert!(b.status.success(),"{}",String::from_utf8_lossy(&b.stderr));
    let (a,b):(Value,Value)=(serde_json::from_slice(&a.stdout).unwrap(),serde_json::from_slice(&b.stdout).unwrap());
    assert_ne!(a["glb"],b["glb"]);assert_eq!(p.bytes(&a),p.bytes(&b));
    assert_eq!(p.report(&a)["validation"],p.report(&b)["validation"]);
    assert!(!p.0.join(".globberator/checks").exists());
    assert_eq!(std::fs::read(previous.join("note")).unwrap(),b"previous");
    assert!(p.run(&["build","missing.json","--out","not-written"]).is_err());assert!(!p.0.join("not-written").exists());
}
