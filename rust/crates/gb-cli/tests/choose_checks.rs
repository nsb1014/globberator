//! `check --only`, and results that still stand: chosen, stored and reused
//! through the real command, in a project folder of its own.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
#[path = "../../gb-tools/tests/common/check_evidence.rs"]
mod evidence;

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
        let mut all = [&["check", "r.json", "--lods", "600,300", "--texture", "64"], args].concat();
        if !args.contains(&"--only") && !args.contains(&"--list") && !args.contains(&"--against") {
            // These pre-existing full-check fixtures mean the former six
            // ordinary checks; rebuild has its own independent test.
            all.extend(["--only","clips,ground,pieces,overlap,stretch,bend"]);
        }
        let result=self.run(&all).unwrap_or_else(|e| panic!("{all:?}: {e}"));
        if args.contains(&"--list"){result}else{evidence::read_check(&self.0,&result)}
    }
    /// A trunk that nods and sways, `thick` at one end.
    fn write(&self, nod: f64, thick: f64) {
        let mut r = gb_tools::ops::new_recipe("chosen", "blank").unwrap();
        r["clay"]["voxel"] = json!(0.02);
        r["spine"][0]["w"] = json!(thick);
        // Same declared nod/sway budget for every edited version, so cache
        // identity remains affected by exactly the intended motion/body edit.
        r["rig"]["constraints"]["chest"] = json!({
            "type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":35,"twist":[0,0]
        });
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
    assert!(p.run(&["check", "r.json", "--against", "some", "--out", "x"]).unwrap_err().contains("result for every check"));

    let all = p.check(&["--out", "all"]);
    assert_eq!(all["pass"], true, "{}", all["checks"]);
    assert_eq!([reused(&all, "bend"), reused(&all, "overlap"), reused(&all, "stretch"), reused(&all, "clips")], ["1 of 1", "2 of 2", "none", "none"]);
    // Reused or worked out again, the findings are the same.
    p.check(&["--out", "again"]);
    let fresh = p.check(&["--out", "fresh", "--fresh"]);
    assert_eq!(reused(&fresh, "bend"), "none");
    let at = |d: &str| found(&p.0.join(d).join("chosen.report.json"));
    fn same(a: &Value, b: &Value, at: &str) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => for k in x.keys().chain(y.keys()) { same(&a[k], &b[k], &format!("{at}/{k}")); },
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => for (i, (p, q)) in x.iter().zip(y).enumerate() { same(p, q, &format!("{at}/{i}")); },
            _ => assert_eq!(a, b, "{at}"),
        }
    }
    same(&at("again"), &at("fresh"), "again");
    same(&at("all"), &at("fresh"), "all");
}

#[test]
fn an_edit_runs_again_only_what_it_touched() {
    let p = Project::new("edit");
    p.write(9.0, 0.12);
    let missing=p.check(&["--list"]);
    assert_eq!(missing["checks"]["bend"]["result"],"not run");
    assert!(!p.0.join(".globberator/checks").is_dir() || p.stored().is_empty());
    p.check(&["--out", "a"]);
    let before:std::collections::BTreeSet<_>=p.stored().into_iter().collect();
    let same = p.check(&["--list"]);
    let after:std::collections::BTreeSet<_>=p.stored().into_iter().collect();
    assert_eq!(before,after,"the cache-status lookup did not run another check");
    assert_eq!(reused(&same,"bend"),"1 of 1");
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
    assert!(listed["checks"]["bend"].is_string() && listed["checks"]["rebuild"].is_string(), "{listed}");
    assert!(listed.get("report").is_none(), "{listed}");
    for (args, says) in [(vec!["--only", "bends"], "choose from clips"), (vec!["--only"], "--only needs a value (a,b|all)"), (vec!["--only", "bend", "--against", "a"], "without --against")] {
        let e = p.run(&[&["check", "r.json"], &args[..]].concat()).unwrap_err();
        assert!(e.contains(says), "{args:?}: {e}");
    }
}

#[test]
fn a_partial_check_that_failed_is_no_baseline_either() {
    let p = Project::new("failed");
    p.write(9.0, 0.12);
    let at = p.0.join("r.json");
    let mut r: Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    r["expectations"] = json!({"clips": ["nod", "bow"]});
    std::fs::write(&at, r.to_string()).unwrap();
    let some = p.check(&["--only", "clips", "--out", "some"]);
    assert_eq!((&some["pass"], &some["checks"]["clips"]["result"]), (&json!(false), &json!("failed")), "{some}");
    assert!(p.run(&["check", "r.json", "--against", "some", "--out", "x"]).unwrap_err().contains("result for every check"));
    // The whole check fails as well, and can be compared with.
    assert_eq!(p.check(&["--out", "all"])["pass"], false);
    let again = p.check(&["--against", "all", "--out", "x"]);
    assert_eq!(again["changes"]["gates"]["newlyFailing"], json!([]), "{again}");
    assert_eq!(again["changes"]["uncomparedChecks"],json!(["bend"]));
    // The same comparison can explicitly request all ordinary checks plus
    // bend, so both sides' measured bend evidence can actually be compared.
    let named=p.check(&["--against","all","--only","clips,ground,pieces,overlap,stretch,bend","--out","named"]);
    assert_ne!(named["checks"]["bend"]["result"],"not run");
    assert!(named["changes"].get("uncomparedChecks").is_none(),"{named}");
    assert_eq!(named["changes"]["gates"]["newlyFailing"],json!([]));
    let err=p.run(&["check","r.json","--against","all","--only","clips,pieces,overlap,stretch,bend","--out","subset"]).unwrap_err();
    assert!(err.contains("all five ordinary checks")&&!p.0.join("subset").exists(),"{err}");
    // A report that doesn't say it is complete is not taken to be.
    let report = p.0.join("all/chosen.report.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    v["gates"].as_object_mut().unwrap().remove("complete");
    std::fs::write(&report, v.to_string()).unwrap();
    assert!(p.run(&["check", "r.json", "--against", "all", "--out", "x"]).unwrap_err().contains("result for every check"));
}

#[test]
fn a_result_answers_only_the_check_and_version_it_was_stored_for() {
    let p = Project::new("swap");
    let only = ["--only", "bend,overlap", "--clips", "nod", "--out", "a"];
    p.write(9.0, 0.12);
    p.check(&only);
    let first = p.stored();
    let of = |files: &[PathBuf], n: &str| files.iter().find(|f| f.file_name().unwrap().to_str().unwrap().starts_with(n)).unwrap().clone();
    p.write(9.0, 0.13);
    p.check(&only);
    let second: Vec<PathBuf> = p.stored().into_iter().filter(|f| !first.contains(f)).collect();
    assert_eq!((first.len(), second.len()), (2, 2));
    // Whole and unedited, but for the other version, and for the other check.
    std::fs::copy(of(&first, "overlap"), of(&second, "overlap")).unwrap();
    std::fs::copy(of(&first, "bend"), of(&second, "bend")).unwrap();
    let v = p.check(&only);
    assert_eq!([reused(&v, "bend"), reused(&v, "overlap")], ["none", "none"]);
    std::fs::copy(of(&second, "bend"), of(&second, "overlap")).unwrap();
    let v = p.check(&only);
    assert_eq!([reused(&v, "bend"), reused(&v, "overlap")], ["1 of 1".to_string(), "none".into()]);
}

#[test]
fn a_broken_declared_limit_is_named_whichever_checks_ran() {
    let p = Project::new("declared");
    p.write(30.0, 0.12);
    let at = p.0.join("r.json");
    let mut r: Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    r["expectations"] = json!({"deformations": (["chest", "pelvis"].map(|b| json!({"clip": "nod", "bone": b, "kind": "stretch", "region": {"center": [0, 0, 0], "radius": 50}, "limit": 1.0001})))});
    let rules = r["expectations"]["deformations"].as_array_mut().unwrap();
    rules.push(json!({"clip":"nod","bone":"chest","kind":"compression","region":{"center":[0,0,0],"radius":50},"limit":0.99}));
    rules.push(json!({"clip":"nod","bone":"chest","kind":"fold","region":{"center":[0,0,0],"radius":50},"limit":1.0}));
    std::fs::write(&at, r.to_string()).unwrap();
    let failed = |v: &Value| v["gates"].as_array().unwrap().iter().filter(|g| g["pass"] != true).map(|g| g["gate"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let some = p.check(&["--only", "stretch", "--out", "some"]);
    assert_eq!((&some["pass"], failed(&some), &some["checks"]["stretch"]["result"]), (&json!(false), vec!["declared deformations stay in their limits".to_string()], &json!("failed")), "{some}");
    let detail = |v: &Value| v["diagnostics"]["declaredDeformations"].clone();
    let rule_gate = |v: &Value| v["gates"].as_array().unwrap().iter()
        .find(|g|g["gate"]=="declared deformations stay in their limits").unwrap().clone();
    let declared = detail(&some);
    assert!(declared["rules"].as_array().unwrap()[..2].iter().any(|r|r["status"]=="failed"));
    assert_eq!(declared["rules"][2]["status"],"passed");
    assert_eq!(declared["rules"][3]["status"],"not tested");
    assert_eq!(declared["rules"][3]["check"],"overlap");
    assert_eq!(rule_gate(&some)["pass"],false,"a tested failure wins over untested rules");
    // The feet are not blamed for it; the full run has the same stretch
    // events and its fold is now tested. Exact matching cache reuse is fine.
    let all = p.check(&["--out", "all"]);
    assert_eq!((failed(&all), &all["checks"]["ground"]["result"]), (failed(&some), &json!("passed")));
    let all_detail = detail(&all);
    let strain: Vec<_> = all_detail["events"].as_array().unwrap().iter().filter(|e| e["kind"]!="fold").cloned().collect();
    assert_eq!(json!(strain),declared["events"]);
    assert_eq!(detail(&all)["rules"][3]["status"],"passed");
    assert_ne!(reused(&all,"stretch"),"none");
    // A skipped sampler is not inferred from a previously cached result.
    let other = p.check(&["--only", "ground", "--out", "other"]);
    assert_eq!(other["pass"],Value::Null);
    assert_eq!(rule_gate(&other)["pass"],Value::Null);
    assert!(detail(&other)["rules"].as_array().unwrap().iter().all(|r|r["status"]=="not tested"));
    let overlap = p.check(&["--only","overlap","--out","overlap"]);
    assert_eq!(rule_gate(&overlap)["pass"],Value::Null);
    assert_eq!(detail(&overlap)["rules"][3]["status"],"passed");
    assert!(detail(&overlap)["rules"].as_array().unwrap()[..3].iter().all(|r|r["status"]=="not tested"));
    assert_eq!(detail(&overlap)["rules"][2]["check"],"stretch");
    assert!(!detail(&overlap)["rules"][3]["samples"].is_null());

    // The same body with permissive limits passes the full check as before.
    // Omit a different clip from the build, not from the authored recipe.
    let rules = r["expectations"]["deformations"].as_array_mut().unwrap();
    for rule in &mut rules[..2] { rule["limit"] = json!(100.0); }
    rules.push(json!({"clip":"sway","bone":"chest","kind":"compression","region":{"center":[0,0,0],"radius":50},"limit":0.99}));
    std::fs::write(&at,r.to_string()).unwrap();
    let missing = p.check(&["--clips","nod","--out","missing"]);
    assert_eq!(missing["pass"],Value::Null);
    assert_eq!(rule_gate(&missing)["pass"],Value::Null);
    assert_eq!(detail(&missing)["rules"][4]["status"],"not tested");
    assert_eq!(detail(&missing)["rules"][4]["reason"],"clip not built");
    assert!(detail(&missing)["rules"].as_array().unwrap()[..4].iter().all(|r|r["status"]=="passed"));
    // The rest still compares, so work on one clip isn't held up by another's rule.
    let one = p.check(&["--clips","nod","--against","missing","--out","one"]);
    assert_eq!(one["pass"],Value::Null);
    assert_eq!(one["changes"]["same"],true);
    assert_eq!(one["changes"]["untestedRules"][0]["index"],4);
    let permissive = p.check(&["--out","permissive"]);
    assert_eq!(permissive["pass"],true);
    assert_eq!(rule_gate(&permissive)["pass"],true);
    assert!(detail(&permissive)["rules"].as_array().unwrap().iter().all(|r|r["status"]=="passed"));
    // The recipe's authored include list can omit a defined clip as well.
    r["motion"]["include"] = json!(["nod"]);
    std::fs::write(&at,r.to_string()).unwrap();
    let included = p.check(&["--out","included"]);
    assert_eq!(included["pass"],Value::Null);
    assert_eq!(detail(&included)["rules"][4]["reason"],"clip not built");
}

#[test]
fn keeping_an_untested_limit_never_calls_a_previous_failure_fixed() {
    let p = Project::new("keep-declared-coverage");
    p.write(30.0, 0.12);
    let at = p.0.join("r.json");
    let mut r: Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    r["expectations"] = json!({"deformations": (["chest","pelvis"].map(|b|json!({
        "clip":"nod","bone":b,"kind":"stretch","region":{"center":[0,0,0],"radius":50},"limit":1.0001
    })))});
    std::fs::write(&at,r.to_string()).unwrap();
    let keep = |more: &[&str]| p.run(&[&["keep","r.json","--wait","--check","clips,ground,pieces,overlap,stretch,bend","--lods","600,300","--texture","64"],more].concat()).unwrap();
    let failure = |v: &Value| v["failures"].as_array().unwrap().iter()
        .find(|g|g["gate"]=="declared deformations stay in their limits").unwrap().clone();
    let first=keep(&[]);
    assert_eq!(first["check"],"failed");
    assert_eq!(failure(&first)["pass"],false);
    let first=p.run(&["kept","r.json","--id","0001","--override","--note","temporary limit failure"]).unwrap();
    assert_eq!(first["finished"],true);
    let next=keep(&["--clips","sway"]);
    assert_eq!(next["check"],"partial");
    assert_eq!(next["finished"],true);
    assert_eq!(next["against"],first["id"]);
    assert_eq!(next["changes"]["untestedRules"].as_array().unwrap().len(),2);
    assert_eq!(next["changes"]["gates"]["fixed"],json!([]));
    // The broken limit's own finding isn't listed as cleared either.
    assert!(!next["changes"]["flags"]["cleared"].as_array().unwrap().iter().any(|l|l.as_str().unwrap().contains("nod")),"{}",next["changes"]);
    let untested=failure(&next);
    assert_eq!(untested["pass"],Value::Null);
    assert_eq!(untested["status"],"not tested");
    assert!(untested["notTested"].as_array().unwrap().iter().any(|r|
        r.as_str().unwrap().contains("stretch on chest in nod: not tested, build clip nod and run stretch")));
    let accepted=p.run(&["kept","r.json","--deliver","before-override","--no-video"]).unwrap();
    assert_eq!(failure(&accepted),untested);
    let delivery=p.run(&["kept","r.json","--id","0002","--deliver","delivery","--no-video"]).unwrap();
    assert_eq!(failure(&delivery),untested);
    let manifest: Value=serde_json::from_slice(&std::fs::read(p.0.join("delivery/delivery.json")).unwrap()).unwrap();
    assert_eq!(failure(&manifest),untested);
}

#[test]
fn simultaneous_checks_have_separate_outputs_and_share_results() {
    let p = Project::new("simultaneous");
    p.write(9.0, 0.12);
    let scratch = p.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let previous = scratch.join("previous");
    std::fs::create_dir(&previous).unwrap();
    std::fs::write(previous.join("note"), b"previous").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(&p.0)
            .env_remove("GLOBBERATOR_PROJECT").env("TMPDIR", &scratch).env("TEMP", &scratch).env("TMP", &scratch)
            .args(args).output().unwrap()
    };
    let check = |extra: &[&str]| {
        let args = [&["check", "r.json", "--lods", "600,300", "--texture", "64"], extra].concat();
        let out = run(&args);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let reply:Value=serde_json::from_slice(&out.stdout).unwrap();
        if extra.contains(&"--list"){reply}else{evidence::read_check(&p.0,&reply)}
    };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| check(&["--only", "clips", "--fresh"]));
        let b = s.spawn(|| check(&["--only", "clips", "--fresh"]));
        (a.join().unwrap(), b.join().unwrap())
    });
    let glb = |v: &Value| PathBuf::from(v["glb"].as_str().unwrap());
    let (a_glb, b_glb) = (glb(&a), glb(&b));
    assert_ne!(a_glb.parent(), b_glb.parent());
    // A plain check should not add a Windows verbatim prefix to its JSON path.
    #[cfg(windows)] if !scratch.to_string_lossy().starts_with(r"\\?\") {
        assert!(!a_glb.to_string_lossy().starts_with(r"\\?\"));
    }
    assert_eq!(std::fs::read(&a_glb).unwrap(), std::fs::read(&b_glb).unwrap());
    assert_eq!(found(&a_glb.with_extension("report.json")), found(&b_glb.with_extension("report.json")));
    assert_eq!(a["checks"]["clips"]["result"], "passed");
    assert_eq!(b["checks"]["clips"]["result"], "passed");

    // A subsequent process reads the completed cache entry.
    let files = p.stored();
    assert_eq!(files.len(), 1);
    let listed = check(&["--list"]);
    assert_eq!(reused(&listed, "clips"), "1 of 1");
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 3);
    // An interrupted or damaged entry isn't an answer.
    std::fs::write(&files[0], "{").unwrap();
    assert_eq!(check(&["--list"])["checks"]["clips"]["result"], "not run");
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 3);
    let c = check(&["--only", "clips"]);
    assert_eq!(reused(&c, "clips"), "none");
    assert_eq!(std::fs::read(glb(&c)).unwrap(), std::fs::read(&a_glb).unwrap());
    assert_eq!(found(&glb(&c).with_extension("report.json")), found(&a_glb.with_extension("report.json")));
    assert_eq!(reused(&check(&["--list"]), "clips"), "1 of 1");
    // A failed invocation leaves the caller's prior outputs alone.
    assert!(!run(&["check", "missing.json", "--only", "clips"]).status.success());
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 4);
    assert_eq!(std::fs::read(previous.join("note")).unwrap(), b"previous");
}
