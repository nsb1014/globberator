//! `check --only`, and results that still stand: chosen, stored and reused
//! through the real command, in a project folder of its own.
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
    fn check(&self, args: &[&str]) -> Value {
        let all = [&["check", "r.json", "--lods", "600,300", "--texture", "64"], args].concat();
        self.run(&all).unwrap_or_else(|e| panic!("{all:?}: {e}"))
    }
    /// A trunk that nods and sways, `thick` at one end.
    fn write(&self, nod: f64, thick: f64) {
        let mut r = gb_tools::ops::new_recipe("chosen", "blank").unwrap();
        r["clay"]["voxel"] = json!(0.02);
        r["spine"][0]["w"] = json!(thick);
        let clip = |axis: usize, deg: f64| { let mut k = json!([[0, 0, 0, 0], [0.5, 0, 0, 0], [1, 0, 0, 0]]); k[1][axis] = json!(deg); json!({"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": k}}) };
        r["motion"] = json!({"include": ["nod", "sway"], "clips": {"nod": clip(1, nod), "sway": clip(2, 12.0)}});
        std::fs::write(self.0.join("r.json"), r.to_string()).unwrap();
    }
    fn stored(&self) -> Vec<PathBuf> { std::fs::read_dir(self.0.join(".globberator/checks")).unwrap().map(|f| f.unwrap().path()).collect() }
}

fn reused(v: &Value, name: &str) -> String { v["checks"][name]["reused"].as_str().unwrap_or("none").to_string() }

/// What was found, without how long it took to find.
fn found(at: &Path) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => { m.retain(|k, _| !["seconds", "timings", "timingsMs", "checks"].contains(&k.as_str())); m.values_mut().for_each(strip); }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut v = serde_json::from_slice(&std::fs::read(at).unwrap()).unwrap();
    strip(&mut v);
    v
}

#[test]
fn some_checks_are_not_a_pass_and_a_full_check_repeats_none_of_them() {
    let p = Project::new("only");
    p.write(9.0, 0.12);
    let some = p.check(&["--only", "bend,overlap", "--out", "some"]);
    assert_eq!(some["pass"], Value::Null, "{some}");
    for (name, want) in [("bend", true), ("overlap", true), ("clips", false), ("ground", false), ("pieces", false), ("stretch", false), ("rebuild", false)] {
        assert_eq!(some["checks"][name]["result"] != "not run", want, "{name}: {}", some["checks"]);
    }
    assert_eq!(some["gates"].as_array().unwrap().iter().map(|g| g["gate"].clone()).collect::<Vec<_>>(), [json!("valid GLB")]);
    // It can't stand in for a whole check.
    assert!(p.run(&["check", "r.json", "--against", "some", "--out", "x"]).unwrap_err().contains("only some of the checks"));

    let all = p.check(&["--out", "all"]);
    assert_eq!(all["pass"], true, "{}", all["checks"]);
    assert_eq!([reused(&all, "bend"), reused(&all, "overlap"), reused(&all, "stretch"), reused(&all, "clips")], ["1 of 1", "2 of 2", "none", "none"]);
    // Reused or worked out again, the findings are the same.
    p.check(&["--out", "again"]);
    let fresh = p.check(&["--out", "fresh", "--fresh"]);
    assert_eq!(reused(&fresh, "bend"), "none");
    let at = |d: &str| found(&p.0.join(d).join("chosen.report.json"));
    assert!(at("again") == at("fresh") && at("all") == at("fresh"));
}

#[test]
fn an_edit_runs_again_only_what_it_touched() {
    let p = Project::new("edit");
    p.write(9.0, 0.12);
    p.check(&["--out", "a"]);
    let same = p.check(&["--list"]);
    assert!(["clips", "ground", "pieces", "overlap", "stretch", "bend"].iter().all(|n| same["checks"][*n]["result"] == "passed"), "{same}");
    // One clip.
    p.write(14.0, 0.12);
    let v = p.check(&["--list"]);
    assert_eq!((&v["checks"]["bend"]["result"], &v["checks"]["overlap"]["result"], &v["checks"]["clips"]["result"]), (&json!("passed"), &json!("not run"), &json!("not run")), "{v}");
    let v = p.check(&["--out", "a"]);
    assert_eq!([reused(&v, "bend"), reused(&v, "overlap"), reused(&v, "stretch"), reused(&v, "ground")], ["1 of 1", "1 of 2", "1 of 2", "none"]);
    // The shape: everything looks at it.
    p.write(14.0, 0.13);
    let v = p.check(&["--out", "a"]);
    assert!(["clips", "ground", "pieces", "overlap", "stretch", "bend"].iter().all(|n| reused(&v, n) == "none"), "{}", v["checks"]);
    // And back again.
    p.write(9.0, 0.12);
    assert_eq!(reused(&p.check(&["--out", "a"]), "overlap"), "2 of 2");
}

#[test]
fn a_stored_result_that_was_changed_is_not_believed() {
    let p = Project::new("damage");
    p.write(9.0, 0.12);
    p.check(&["--only", "bend,overlap", "--out", "a"]);
    let files = p.stored();
    assert_eq!(files.len(), 3);
    for f in &files {
        let mut v: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
        v["result"]["extra"] = json!(1);
        std::fs::write(f, v.to_string()).unwrap();
    }
    std::fs::write(&files[0], "{").unwrap();
    let v = p.check(&["--only", "bend,overlap", "--out", "a"]);
    assert_eq!([reused(&v, "bend"), reused(&v, "overlap")], ["none", "none"]);
}

#[test]
fn building_twice_is_only_on_request_and_never_remembered() {
    let p = Project::new("rebuild");
    p.write(9.0, 0.12);
    for _ in 0..2 {
        let v = p.check(&["--only", "rebuild", "--out", "a"]);
        assert_eq!((v["checks"]["rebuild"]["result"].clone(), reused(&v, "rebuild")), (json!("passed"), "none".into()), "{v}");
    }
    let listed = p.run(&["check", "--list"]).unwrap();
    assert_eq!((&listed["bend"]["default"], &listed["rebuild"]["default"]), (&json!(true), &json!(false)));
    for (args, says) in [(vec!["--only", "bends"], "choose from clips"), (vec!["--only"], "needs the names"), (vec!["--only", "bend", "--against", "a"], "without --against")] {
        let e = p.run(&[&["check", "r.json"], &args[..]].concat()).unwrap_err();
        assert!(e.contains(says), "{args:?}: {e}");
    }
}
