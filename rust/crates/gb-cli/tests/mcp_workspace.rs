//! Exercise the installed stdio entry point in synthetic project folders.
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Write}, path::{Path, PathBuf}, process::{Child, ChildStdin, Command, Stdio}};

struct Folders(PathBuf);
impl Folders {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("gb-workspace-{tag}-{}", std::process::id()));
        // Each test owns its own newly created tree.
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("project")).unwrap();
        fs::create_dir(root.join("references")).unwrap();
        Self(root)
    }
    fn project(&self) -> PathBuf { self.0.join("project") }
    fn references(&self) -> PathBuf { self.0.join("references") }
}
impl Drop for Folders { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

struct Server { child: Child, input: ChildStdin, output: BufReader<std::process::ChildStdout>, count: u64 }
impl Server {
    fn run(cwd: &Path, args: &[&str], home: Option<&Path>) -> Self { Self::run_config(cwd,args,home,None) }
    fn run_config(cwd: &Path, args: &[&str], home: Option<&Path>, project: Option<&Path>) -> Self {
        let mut c = Command::new(env!("CARGO_BIN_EXE_globberator"));
        c.current_dir(cwd).arg("mcp").args(args).env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        if let Some(home) = home { c.env("HOME", home).env("USERPROFILE", home); }
        if let Some(project) = project { c.env("GLOBBERATOR_PROJECT", project); }
        let mut child = c.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, input, output, count: 0 }
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.count += 1;
        writeln!(self.input, "{}", json!({"jsonrpc":"2.0","id":self.count,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "server closed");
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.count);
        reply["result"].clone()
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let reply = self.call(name, args);
        assert_eq!(reply["isError"], false, "{name}: {reply}");
        reply
    }
    fn refused(&mut self, name: &str, args: Value) {
        let reply = self.call(name, args);
        assert_eq!(reply["isError"], true, "{name}: {reply}");
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("MCP file access refused") && text.contains("GLOBBERATOR_PROJECT"), "{text}");
    }
}
impl Drop for Server { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
fn data(reply: &Value) -> Value { serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap() }
fn pictures(reply: &Value) -> usize { reply["content"].as_array().unwrap().iter().filter(|c| c["type"] == "image").count() }
fn picture(reply: &Value) -> bool { pictures(reply) > 0 }
fn recipe(path: &Path) {
    let mut r = gb_tools::ops::new_recipe("example", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    fs::write(path, r.to_string()).unwrap();
}

#[test]
fn workspace_paths_and_read_only_references() {
    let d = Folders::new("paths");
    let p = d.project(); let r = d.references();
    recipe(&r.join("model.json"));
    let sentinel = fs::read(r.join("model.json")).unwrap();
    let mut s = Server::run(&p, &[], None);
    s.ok("new", json!({"out":"sub/model.json"}));
    s.ok("describe", json!({"recipe":p.join("sub/model.json")}));
    s.refused("describe", json!({"recipe":r.join("model.json")}));
    s.refused("describe", json!({"recipe":"../references/model.json"}));
    s.refused("new", json!({"out":r.join("model.json")}));
    s.refused("reference", json!({"action":"list","project":r}));
    #[cfg(not(windows))]
    {
        s.refused("new", json!({"out":"C:\\model.json"}));
        s.refused("new", json!({"out":"\\\\server\\folder\\model.json"}));
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&r, p.join("linked")).unwrap();
        s.refused("new", json!({"out":"linked/new/model.json"}));
        s.refused("describe", json!({"recipe":"linked/model.json"}));
    }
    s.ok("new", json!({"out":"sub/next/model.json"}));
    assert_eq!(fs::read(r.join("model.json")).unwrap(), sentinel);
    assert!(!r.join("new").exists());
    assert!(!r.join(".globberator").exists());
    drop(s);
    let mut s = Server::run(&d.0, &["--project",p.to_str().unwrap(),"--read-root",r.to_str().unwrap()], None);
    s.ok("describe", json!({"recipe":r.join("model.json")}));
    s.refused("new", json!({"out":r.join("model.json")}));
    s.ok("new", json!({"out":"next/model.json"}));
    assert!(p.join("next/model.json").is_file());
    assert_eq!(fs::read(r.join("model.json")).unwrap(), sentinel);
    // The direct CLI remains a user-controlled explicit-path workflow.
    let cli = Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(&p).args(["new","--out",r.join("cli.json").to_str().unwrap()]).output().unwrap();
    assert!(cli.status.success());
    assert!(r.join("cli.json").is_file());
}

#[test]
fn project_setup_and_nested_reference() {
    let d = Folders::new("setup");
    let p = d.project(); let r = d.references();
    // The synthetic home stands in for a client with a broad startup directory.
    let mut s = Server::run(&d.0, &[], Some(&d.0));
    s.ok("help", json!({"command":"describe"}));
    s.ok("find", json!({"query":"preview"}));
    s.refused("new", json!({"out":"model.json"}));
    assert!(!d.0.join("model.json").exists());
    drop(s);
    recipe(&p.join("model.json"));
    let mut s = Server::run_config(&d.0, &[], Some(&d.0), Some(&p));
    let looked = s.ok("try", json!({"recipe":"model.json","views":"side","size":"160x120","voxel":0.04}));
    assert!(picture(&looked), "preview should include its newly rendered picture");
    let rendered = data(&s.ok("reference", json!({"action":"render","recipe":"model.json","view":"side","scale":100,"out":"references"})));
    fs::copy(p.join("references").join(rendered["image"].as_str().unwrap()), r.join("reference.png")).unwrap();
    fs::write(p.join("measure.json"), json!({"image":r.join("reference.png"),"view":"side"}).to_string()).unwrap();
    s.refused("reference", json!({"action":"measure","spec":"measure.json"}));
    s.ok("help", json!({"command":"describe"}));
    drop(s);
    let mut s = Server::run(&d.0, &["--project",p.to_str().unwrap(),"--read-root",r.to_str().unwrap()], Some(&d.0));
    s.ok("reference", json!({"action":"measure","spec":"measure.json"}));
}

#[test]
fn kept_worker_and_reference_pictures() {
    let d = Folders::new("keep");
    let p = d.project();
    recipe(&p.join("model.json"));
    let mut s = Server::run(&d.0, &["--project",p.to_str().unwrap()], None);
    let started = data(&s.ok("keep", json!({"recipe":"model.json","out":"saved","dense":true,"no_anim":true})));
    let final_result = s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"wait":true}));
    let checked = data(&final_result);
    assert_eq!(checked["check"], "not run", "{checked}");
    assert_eq!(checked["artifactReady"],true);
    assert_eq!(pictures(&final_result), 1, "the worker's finished picture is attached");
    let delivery = s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"deliver":"delivered","no_video":true}));
    assert_eq!(pictures(&delivery), 1, "delivery attaches the checked picture");
    let output = p.join(data(&delivery)["files"]["glb"].as_str().unwrap());
    let original = p.join(checked["files"]["glb"].as_str().unwrap());
    assert_eq!(fs::read(output).unwrap(),fs::read(&original).unwrap());
    let timestamp=fs::metadata(&original).unwrap().modified().unwrap();
    let asked=data(&s.ok("keep",json!({"recipe":"model.json","out":"saved","dense":true,"no_anim":true,"check":"pieces"})));
    assert_eq!(asked["id"],started["id"]);assert_eq!(asked["artifactReady"],true);
    let one=data(&s.ok("kept",json!({"recipe":"model.json","out":"saved","id":asked["id"],"wait":true})));
    assert_eq!(one["id"],started["id"]);assert_eq!(one["check"],"partial");
    assert_eq!(one["checks"]["overlap"]["result"],"not run");
    assert_eq!(fs::metadata(&original).unwrap().modified().unwrap(),timestamp);

    s.ok("reference", json!({"action":"promote","name":"standard","dir":"delivered"}));
    let selected = s.ok("reference", json!({"action":"use","name":"standard"}));
    assert_eq!(pictures(&selected), 1, "the existing standard picture is attached");
    let compared = data(&s.ok("keep", json!({"recipe":"model.json","out":"compared","dense":true,"no_anim":true,"standard":"standard"})));
    let compared = s.ok("kept", json!({"recipe":"model.json","out":"compared","id":compared["id"],"wait":true}));
    assert_eq!(data(&compared)["check"], "not run");
    assert_eq!(pictures(&compared), 2, "the worker's sheet and standard comparison are both attached");

    let sheet = PathBuf::from(data(&selected)["contactSheet"].as_str().unwrap());
    let saved_picture = d.references().join("standard.png");
    fs::copy(&sheet, &saved_picture).unwrap();
    fs::write(&sheet, b"not a PNG").unwrap();
    assert_eq!(pictures(&s.ok("reference", json!({"action":"use","name":"standard"}))), 0);
    #[cfg(unix)]
    {
        fs::remove_file(&sheet).unwrap();
        std::os::unix::fs::symlink(&saved_picture, &sheet).unwrap();
        assert_eq!(pictures(&s.ok("reference", json!({"action":"use","name":"standard"}))), 0);
    }
    s.ok("help", json!({"command":"describe"}));
}

#[test]
fn kept_reference_scope_survives_restart() {
    let d = Folders::new("worker");
    let p = d.project(); let r = d.references();
    recipe(&p.join("model.json"));
    fs::write(r.join("manifest.json"), json!({"format":"globberator.references","version":1,"sources":[]}).to_string()).unwrap();
    let mut s = Server::run(&p, &["--read-root",r.to_str().unwrap()], None);
    s.ok("reference", json!({"action":"lock","recipe":"model.json","manifest":r.join("manifest.json"),"out":"reference.lock.json"}));
    drop(s);
    // The new session does not inherit the former session's read grant.
    let mut s = Server::run(&p, &[], None);
    let started = data(&s.ok("keep", json!({"recipe":"model.json","out":"saved","references":"reference.lock.json","dense":true,"no_anim":true,"check":"clips"})));
    let checked = data(&s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"wait":true})));
    assert_eq!(checked["check"], "error", "{checked}");
    assert!(checked["error"].as_str().unwrap().contains("MCP file access refused"));
    s.ok("help", json!({"command":"describe"}));
}

#[test]
fn invalid_explicit_launch_folder_explains_the_problem() {
    let d = Folders::new("invalid-setup");
    let p = d.project();
    let missing = d.0.join("missing");
    for flag in ["--project", "--read-root"] {
        let command = Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(&p)
            .args(["mcp",flag,missing.to_str().unwrap()]).env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
            .stdin(Stdio::null()).output().unwrap();
        assert!(!command.status.success());
        let error = String::from_utf8_lossy(&command.stderr);
        assert!(error.contains("missing") && error.contains("GLOBBERATOR_PROJECT"), "{error}");
    }
}

#[test]
fn simultaneous_servers_keep_separate_check_outputs() {
    let d = Folders::new("simultaneous");
    let p = d.project();
    recipe(&p.join("model.json"));
    let mut first = Server::run(&p, &[], None);
    let mut second = Server::run(&p, &[], None);
    let args = json!({"recipe":"model.json","dense":true,"no_anim":true,"only":"clips","fresh":true});
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| data(&first.ok("check", args.clone())));
        let b = s.spawn(|| data(&second.ok("check", args.clone())));
        (a.join().unwrap(), b.join().unwrap())
    });
    let file = |v: &Value| p.join(v["glb"].as_str().unwrap());
    let (a_glb, b_glb) = (file(&a), file(&b));
    assert_ne!(a_glb.parent(), b_glb.parent());
    let scratch = fs::canonicalize(p.join(".globberator/tmp")).unwrap();
    assert!(a_glb.starts_with(&scratch));
    assert!(b_glb.starts_with(&scratch));
    assert_eq!(fs::read(&a_glb).unwrap(), fs::read(&b_glb).unwrap());
    let read = |v:&Value| serde_json::from_slice::<Value>(&fs::read(p.join(v["report"].as_str().unwrap())).unwrap()).unwrap();
    let (a_report,b_report)=(read(&a),read(&b));
    assert_eq!(a_report["checks"]["clips"]["result"], b_report["checks"]["clips"]["result"]);
    assert_eq!(a_report["gates"], b_report["gates"]);
    let cache = p.join(".globberator/checks");
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    let mut list = args.clone();
    let obj = list.as_object_mut().unwrap();
    obj.remove("only");
    obj.remove("fresh");
    obj.insert("list".into(), json!(true));
    let known = data(&second.ok("check", list.clone()));
    assert_eq!(known["checks"]["clips"]["reused"], "1 of 1");
    let stored = fs::read_dir(&cache).unwrap().next().unwrap().unwrap().path();
    fs::write(stored, b"{").unwrap();
    assert_eq!(data(&first.ok("check", list.clone()))["checks"]["clips"]["result"], "not run");
    let mut ordinary_args = args;
    ordinary_args.as_object_mut().unwrap().remove("fresh");
    let ordinary = data(&first.ok("check", ordinary_args));
    assert!(read(&ordinary)["checks"]["clips"]["reused"].is_null());
    assert_eq!(fs::read(file(&ordinary)).unwrap(), fs::read(&a_glb).unwrap());
    assert_eq!(data(&second.ok("check", list))["checks"]["clips"]["reused"], "1 of 1");
    assert_eq!(fs::read_dir(p.join(".globberator/tmp")).unwrap().count(), 3);
    first.ok("help", json!({"command":"describe"}));
}

#[test]
fn final_outputs_rerender_without_changing_scope_or_refusals() {
    let d = Folders::new("atomic");
    let p = d.project();
    recipe(&p.join("model.json"));
    let mut s = Server::run(&d.0, &["--project", p.to_str().unwrap()], None);
    let args = json!({"recipe":"model.json","out":"built","dense":true,"no_anim":true});
    let first = data(&s.ok("build", args.clone()));
    let glb = p.join(first["glb"].as_str().unwrap());
    let bytes = fs::read(&glb).unwrap();
    let second = data(&s.ok("build", args));
    assert_eq!(first["glb"], second["glb"]);
    assert_eq!(bytes, fs::read(&glb).unwrap());
    let args = json!({"recipe":"model.json","out":"views","views":"side","size":"160x120"});
    let first = s.ok("render", args.clone());
    let sheet = p.join(data(&first)["contactSheet"].as_str().unwrap());
    let before = fs::read(&sheet).unwrap();
    assert!(picture(&first));
    let second = s.ok("render", args);
    assert!(picture(&second));
    assert_eq!(data(&first)["contactSheet"], data(&second)["contactSheet"]);
    assert_eq!(before, fs::read(&sheet).unwrap());
    let images = |v: &Value| v["content"].as_array().unwrap().iter().filter(|x| x["type"] == "image").cloned().collect::<Vec<_>>();
    assert_eq!(images(&first), images(&second));

    #[cfg(unix)]
    {
        let linked = p.join("linked.json");
        std::os::unix::fs::symlink(p.join("model.json"), &linked).unwrap();
        s.ok("new", json!({"out":"linked.json"}));
        assert!(fs::symlink_metadata(&linked).unwrap().is_symlink());
        assert!(serde_json::from_slice::<Value>(&fs::read(p.join("model.json")).unwrap()).is_ok());
    }
    fs::write(p.join("viewer.html"), b"do not overwrite").unwrap();
    let refusal = s.call("preview", json!({"glb":glb,"out":"viewer.html"}));
    assert_eq!(refusal["isError"], true);
    assert_eq!(fs::read(p.join("viewer.html")).unwrap(), b"do not overwrite");
    s.refused("new", json!({"out":d.references().join("outside.json")}));
    s.ok("help", json!({"command":"describe"}));
}

#[test]
fn mistyped_settings_fail_before_writing_and_valid_calls_match() {
    let d = Folders::new("settings");
    let p = d.project();
    // A literal positional recipe named "true" is not a flag value.
    recipe(&p.join("true"));
    let cli = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_globberator"))
        .current_dir(&p).args(args).env_remove("GLOBBERATOR_PROJECT").output().unwrap();
    let refused = |args: &[&str], setting: &str, why: &str| {
        let o = cli(args);
        let error = String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success() && error.contains(setting) && error.contains(why), "{args:?}: {error}");
    };
    for v in ["true", "false", "1"] {
        refused(&["build", "true", "--out", "bad", "--dense", v], "--dense", "takes no value");
    }
    refused(&["build", "true", "--out", "bad", "--voxel"], "--voxel", "needs a value");
    refused(&["build", "true", "--out", "bad", "--voxel", "NaN"], "--voxel", "a number");

    let built = cli(&["build", "true", "--out", "cli", "--lods", "1500,600,300", "--texture", "64", "--voxel", "2e-2", "--no-anim"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let glb = "cli/example.glb";
    for v in ["-1", "0.9", "1.7", "nan", "1e-999"] {
        refused(&["render", "--glb", glb, "--out", "bad", "--lod", v], "--lod", "nonnegative whole number");
    }
    refused(&["render", "--glb", glb, "--out", "bad", "--lod"], "--lod", "needs a value");

    let mut mcp = Server::run(&p, &[], None);
    for (name, args, setting, why) in [
        ("build", json!({"recipe":"true","out":"bad","dense":"true"}), "dense", "true or false"),
        ("build", json!({"recipe":"true","out":"bad","voxel":true}), "voxel", "a number"),
        ("render", json!({"glb":glb,"out":"bad","lod":-1}), "lod", "nonnegative whole number"),
        ("render", json!({"glb":glb,"out":"bad","lod":1.7}), "lod", "nonnegative whole number"),
        ("render", json!({"glb":glb,"out":"bad","lod":"nan"}), "lod", "nonnegative whole number"),
        ("render", json!({"glb":glb,"lod":1}), "out", "needs"),
    ] {
        let r = mcp.call(name, args);
        let text = r["content"][0]["text"].as_str().unwrap_or("");
        assert_eq!(r["isError"], true, "{name}: {r}");
        assert!(text.contains(setting) && text.contains(why), "{name}: {text}");
    }
    assert!(!p.join("bad").exists());

    mcp.ok("build", json!({"recipe":"true","out":"mcp","lods":"1500,600,300","texture":64,"voxel":"2e-2","no_anim":true,"dense":false}));
    assert_eq!(fs::read(p.join(glb)).unwrap(), fs::read(p.join("mcp/example.glb")).unwrap());
    let rendered = cli(&["render","--glb",glb,"--out","cli-view","--lod","1","--views","side","--size","160x120"]);
    assert!(rendered.status.success(), "{}", String::from_utf8_lossy(&rendered.stderr));
    mcp.ok("render", json!({"glb":glb,"out":"mcp-view","lod":1,"views":"side","size":"160x120"}));
    let images = |dir: &str| fs::read_dir(p.join(dir)).unwrap().filter_map(|e| {
        let path = e.ok()?.path();
        (path.extension().is_some_and(|e| e == "png")).then(|| (path.file_name().unwrap().to_owned(), fs::read(&path).unwrap()))
    }).collect::<std::collections::BTreeMap<_,_>>();
    let cli_images = images("cli-view");
    assert!(!cli_images.is_empty());
    assert_eq!(cli_images, images("mcp-view"));
    // Integral exponent form is meaningful too, without changing the
    // user's filename spelling. A valid index still has to exist.
    let rendered = cli(&["render","--glb",glb,"--out","exponent","--lod","1e0","--views","side","--size","160x120"]);
    assert!(rendered.status.success(), "{}", String::from_utf8_lossy(&rendered.stderr));
    assert_eq!(images("exponent").into_values().collect::<Vec<_>>(), cli_images.into_values().collect::<Vec<_>>());
    let o = cli(&["render","--glb",glb,"--out","bad","--lod","9","--views","side","--size","160x120"]);
    assert!(!o.status.success());
}


#[test]
fn scale_requires_an_object_and_positive_numbers_through_cli_mcp_and_recipe_validation() {
    let d = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let p = d.path();
    let mut s = Server::run(p, &[], None);
    let mut r = gb_tools::ops::new_recipe("scale-control", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let mut bad = vec![];
    for value in [json!(0.103), json!("small"), json!(null), json!(true), json!([])] {
        bad.push((value, "/scale".to_string(), r#"{"metersPerUnit": 0.103}"#.to_string()));
    }
    for key in ["metersPerUnit", "meters"] {
        for value in [json!("0.1"), json!(-0.1), json!(0), json!(null), json!(true), json!([]), json!({})] {
            let mut scale = json!({"measure":"height"});
            scale[key] = value;
            let path = format!("/scale/{key}");
            let fix = format!("Set {path} to a plain number of metres, without quotes");
            bad.push((scale, path, fix));
        }
    }
    for (value, path, fix) in bad {
        r["scale"] = value;
        let err = gb_core::Recipe::from_value(r.clone()).unwrap_err();
        let diagnostic = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(diagnostic.path, path);
        assert!(diagnostic.fix.contains(&fix));
        fs::write(p.join("model.json"), r.to_string()).unwrap();
        for args in [&["build", "model.json", "--out", "built"][..],
            &["try", "model.json", "--out", "tried"][..], &["rig", "resolve", "model.json"][..]] {
            let result = Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(p).args(args).output().unwrap();
            assert!(!result.status.success(), "{args:?}: {}", String::from_utf8_lossy(&result.stdout));
            let err: Value = serde_json::from_slice(&result.stderr).unwrap();
            assert_eq!(err["diagnostic"]["path"], path, "{args:?}: {err}");
            assert!(err["diagnostic"]["fix"].as_str().unwrap().contains(&fix));
        }
        for (tool, args) in [("build", json!({"recipe":"model.json","out":"built"})),
            ("try", json!({"recipe":"model.json","out":"tried"})),
            ("rig", json!({"action":"resolve","recipe":"model.json"}))] {
            let reply = s.call(tool, args);
            assert_eq!(reply["isError"], true, "{tool}: {reply}");
            let err = data(&reply);
            assert_eq!(err["diagnostic"]["path"], path, "{tool}: {err}");
            assert!(err["diagnostic"]["fix"].as_str().unwrap().contains(&fix));
        }
    }
    assert!(!p.join("built").exists() && !p.join("tried").exists());
    // Keep object variants valid at the schema boundary; measure/empty objects
    // retain the existing resolver's measurement semantics.
    for value in [json!({}), json!({"measure":"length","meters":0.103})] {
        r["scale"] = value;
        gb_core::Recipe::from_value(r.clone()).unwrap();
    }
    for (value, meters) in [(None, 1.0), (Some(json!({"metersPerUnit":0.103})), 0.103)] {
        r.as_object_mut().unwrap().remove("scale");
        if let Some(value) = value { r["scale"] = value; }
        fs::write(p.join("model.json"), r.to_string()).unwrap();
        let summary = data(&s.ok("build", json!({"recipe":"model.json","out":"built","lods":"600,300","texture":64})));
        assert_eq!(summary["metersPerUnit"].as_f64(), Some(meters));
        let bytes = fs::read(p.join(summary["glb"].as_str().unwrap())).unwrap();
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let glb: Value = serde_json::from_slice(&bytes[20..20+len]).unwrap();
        assert_eq!(glb["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64(), Some(meters));
    }
}

#[test]
fn audit_on_export_with_recipe_matches_cli_through_mcp() {
    let d=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let p=d.path();
    fs::write(p.join("recipe.json"),include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    let mut s=Server::run(p,&[],None);
    let built=data(&s.ok("build",json!({"recipe":"recipe.json","clips":"walk","texture":128,"lods":"6000,2500","out":"built"})));
    let file=Path::new(built["glb"].as_str().unwrap());
    let result=Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(p)
        .args(["motion","audit",file.to_str().unwrap(),"--recipe","recipe.json","--clips","walk"]).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let cli:Value=serde_json::from_slice(&result.stdout).unwrap();
    let mcp=data(&s.ok("motion",json!({"action":"audit","glb":file,"recipe":"recipe.json","clips":"walk"})));
    assert_eq!(cli,mcp);
    assert!(cli["recipeRig"].is_null(),"verified matching native bind: {cli}");
    assert!(cli["clips"][0]["samples"].as_u64().unwrap()>cli["clips"][0]["keys"].as_u64().unwrap());
}


// Native CLI and MCP use the same public table. Keep these integration
// cases on the real installed binary rather than testing an isolated parser.
fn run_cli(p:&Path,args:&[&str])->std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_globberator")).current_dir(p)
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS").args(args).output().unwrap()
}
fn cli_ok(p:&Path,args:&[&str])->Value {
    let out=run_cli(p,args);
    assert!(out.status.success(),"{args:?}: {}",String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}
fn cli_error(p:&Path,args:&[&str])->String {
    let out=run_cli(p,args);
    assert!(!out.status.success(),"{args:?}: {}",String::from_utf8_lossy(&out.stdout));
    String::from_utf8(out.stderr).unwrap()
}
fn mcp_error(s:&mut Server,tool:&str,args:Value)->String {
    let v=s.call(tool,args);
    assert_eq!(v["isError"],true,"{tool}: {v}");
    v["content"][0]["text"].as_str().unwrap().to_owned()
}
fn exact_report(p:&Path,v:&Value)->Value {
    serde_json::from_slice(&fs::read(p.join(v["report"].as_str().unwrap())).unwrap()).unwrap()
}

#[test]
fn camera_typos_are_refused_before_cli_or_mcp_output() {
    let d=Folders::new("camera-lookup");let p=d.project();
    recipe(&p.join("model.json"));
    let mut s=Server::run(&p,&[],None);
    for (cmd,flag,out) in [("render","--views","bad-render"),("video","--view","bad-video.mp4")] {
        let err=cli_error(&p,&[cmd,"model.json",flag,"sidee","--out",out]);
        let msg:Value=serde_json::from_str(&err).unwrap();
        let text=msg["error"].as_str().unwrap();
        assert!(text.contains(&format!("unknown {cmd} view"))&&text.contains("sidee"),"{text}");
        let mut args=json!({"recipe":"model.json","out":out});
        args[flag.trim_start_matches("--")]=json!("sidee");
        let mcp=mcp_error(&mut s,cmd,args);
        for view in ["side","front","three_quarter","top","bottom","rear","head","paw","paw_side","low_side","part:UID","joint:BONE"] {
            assert!(text.contains(view)&&mcp.contains(view),"{cmd}: {text}; {mcp}");
        }
        assert!(mcp.contains(&format!("unknown {cmd} view"))&&mcp.contains("sidee"),"{mcp}");
        assert!(!p.join(out).exists(),"{cmd} created output on refusal");
    }
    // Multiple views are checked before any first picture is saved.
    let err=cli_error(&p,&["render","model.json","--views","side,sidee","--out","mixed"]);
    assert!(err.contains("sidee"));assert!(!p.join("mixed").exists());
    let help=run_cli(&p,&["help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("top bottom rear"));
    let bottom=cli_ok(&p,&["render","model.json","--views","bottom","--size","160x120","--out","bottom"]);
    assert_eq!(bottom["files"].as_array().unwrap().len(),1);
    assert!(p.join(bottom["files"][0].as_str().unwrap()).is_file());
}

#[test]
fn scene_actions_require_their_actual_arguments_and_ao_rays_stays_private() {
    let d=Folders::new("required-lookup");let p=d.project();
    recipe(&p.join("model.json"));
    let mut s=Server::run(&p,&[],None);
    // The MCP schema's action-specific requirement text comes from the same
    // table as CLI help; verify it on the actual stdio protocol.
    s.count+=1;
    writeln!(s.input,"{}",json!({"jsonrpc":"2.0","id":s.count,"method":"tools/list","params":{}})).unwrap();
    s.input.flush().unwrap();
    let mut line=String::new();
    assert!(s.output.read_line(&mut line).unwrap()>0);
    let reply:Value=serde_json::from_str(&line).unwrap();
    let motion=reply["result"]["tools"].as_array().unwrap().iter().find(|t|t["name"]=="motion").unwrap();
    let needs=motion["inputSchema"]["properties"]["action"]["description"].as_str().unwrap();
    assert!(needs.contains("scene-query needs recipe, clip, object, face, point, time"),"{needs}");
    assert!(needs.contains("scene-audit needs glb, recipe, clip"),"{needs}");
    let help=run_cli(&p,&["help","motion","scene-query"]);
    assert!(help.status.success());
    let help=String::from_utf8_lossy(&help.stdout);
    for required in ["--clip NAME","--object ID","--face FACE","--point U,V","--time SEC"] {
        assert!(help.lines().any(|l|l.contains(required)&&l.contains("(needed)")),"{required}: {help}");
    }
    let required=[("clip","walk"),("object","deck"),("face","+y"),("point","0,0"),("time","0")];
    for (missing,_) in required {
        let mut args=vec!["motion","scene-query","model.json"];
        let mut map=json!({"action":"scene-query","recipe":"model.json"});
        let flags=["--clip","--object","--face","--point","--time"];
        for ((key,value),flag) in required.iter().zip(flags) {
            if *key!=missing {args.extend([flag,*value]);map[*key]=if *key=="time"{json!(0)}else{json!(*value)};}
        }
        let err=cli_error(&p,&args);
        assert!(err.contains("motion scene-query needs")&&err.contains(&format!("--{missing}")),"{err}");
        let err=mcp_error(&mut s,"motion",map);
        assert!(err.contains("scene-query")&&err.contains(missing),"{err}");
    }
    // A real, valid GLB is reused below. Missing flags must be named before
    // attempting scene or GLB processing, including output creation.
    let built=cli_ok(&p,&["build","model.json","--lods","600,300","--texture","64","--no-anim","--ao-rays","1","--out","valid"]);
    let glb=built["glb"].as_str().unwrap();
    let help=run_cli(&p,&["help","motion","scene-audit"]);
    assert!(help.status.success());
    let help=String::from_utf8_lossy(&help.stdout);
    for required in ["--recipe RECIPE","--clip NAME"] {
        assert!(help.lines().any(|l|l.contains(required)&&l.contains("(needed)")),"{required}: {help}");
    }
    for (args,map,missing) in [
        (vec!["motion","scene-audit",glb,"--clip","walk","--out","bad-audit.json"],json!({"action":"scene-audit","glb":glb,"clip":"walk","out":"bad-audit.json"}),"recipe"),
        (vec!["motion","scene-audit",glb,"--recipe","model.json","--out","bad-audit.json"],json!({"action":"scene-audit","glb":glb,"recipe":"model.json","out":"bad-audit.json"}),"clip")
    ] {
        let err=cli_error(&p,&args);
        assert!(err.contains("scene-audit needs")&&err.contains(&format!("--{missing}")),"{err}");
        let err=mcp_error(&mut s,"motion",map);
        assert!(err.contains("scene-audit")&&err.contains(missing),"{err}");
        assert!(!p.join("bad-audit.json").exists());
    }
    for (cmd,extra) in [("build",vec![]),("check",vec!["--only","pieces"]),("keep",vec![])] {
        let mut args=vec![cmd,"model.json","--ao-rays","0","--out","invalid-ao"];args.extend(extra);
        let err=cli_error(&p,&args);
        assert!(err.contains("--ao-rays")&&err.contains("at least 1"),"{err}");
        assert!(!p.join("invalid-ao").exists());
    }
    // The legacy positive CLI value is still accepted but not an MCP knob.
    let err=mcp_error(&mut s,"build",json!({"recipe":"model.json","ao_rays":1,"dense":true,"out":"mcp-ao"}));
    assert!(err.contains("ao_rays"),"{err}");assert!(!p.join("mcp-ao").exists());
    let help=run_cli(&p,&["help","build"]);
    assert!(!String::from_utf8_lossy(&help.stdout).contains("--ao-rays"));
}

#[test]
fn check_discovery_runs_nothing_and_explicit_all_preserves_full_saved_measurements() {
    let d=Folders::new("check-discovery");let p=d.project();
    recipe(&p.join("model.json"));
    let mut s=Server::run(&p,&[],None);
    let verify_discovery=|v:&Value| {
        for name in ["clips","ground","pieces","overlap","stretch","bend","rebuild"] {
            assert!(v["checks"][name].as_str().is_some_and(|q|!q.is_empty()),"{name}: {v}");
        }
        assert!(v.get("report").is_none()&&v.get("glb").is_none()&&v.get("findings").is_none(),"{v}");
    };
    for args in [vec!["check"],vec!["check","model.json"],vec!["check","--list"]] {
        verify_discovery(&cli_ok(&p,&args));
    }
    verify_discovery(&data(&s.ok("check",json!({"recipe":"model.json"}))));
    // Build/output options cannot be mistaken for an actual selection.
    let err=cli_error(&p,&["check","model.json","--out","should-not-exist"]);
    assert!(err.contains("--only"),"{err}");
    let err=mcp_error(&mut s,"check",json!({"recipe":"model.json","out":"should-not-exist"}));
    assert!(err.contains("--only"),"{err}");
    assert!(!p.join("should-not-exist").exists());
    assert!(!p.join(".globberator/checks").exists(),"discovery populated the check cache");
    // Use the actual binary, not a simulated report or direct Plan.
    let one=cli_ok(&p,&["check","model.json","--only","ground","--dense","--no-anim","--out","one"]);
    let one_saved=exact_report(&p,&one);
    assert_eq!(one["pass"],Value::Null);
    assert_ne!(one_saved["checks"]["ground"]["result"],"not run");
    for name in ["clips","pieces","overlap","stretch","bend","rebuild"] {
        assert_eq!(one_saved["checks"][name]["result"],"not run","{one_saved}");
    }
    assert!(one.get("gates").is_none()&&one.get("diagnostics").is_none());
    let all=cli_ok(&p,&["check","model.json","--only","all","--dense","--no-anim","--fresh","--out","all"]);
    let named=cli_ok(&p,&["check","model.json","--only","clips,ground,pieces,overlap,stretch","--dense","--no-anim","--fresh","--out","named"]);
    let (all_saved,named_saved)=(exact_report(&p,&all),exact_report(&p,&named));
    assert_eq!(all["pass"],true,"{all}");
    assert_eq!(all["pass"],named["pass"]);
    for name in ["clips","ground","pieces","overlap","stretch"] {
        assert_ne!(all_saved["checks"][name]["result"],"not run");
        assert_eq!(all_saved["checks"][name]["result"],named_saved["checks"][name]["result"]);
    }
    for name in ["bend","rebuild"] {
        assert_eq!(all_saved["checks"][name]["result"],"not run");
        assert_eq!(named_saved["checks"][name]["result"],"not run");
    }
    let special=cli_ok(&p,&["check","model.json","--only","bend,rebuild","--dense","--no-anim","--fresh","--out","special"]);
    let special=exact_report(&p,&special);
    for name in ["bend","rebuild"] { assert_ne!(special["checks"][name]["result"],"not run"); }
    for name in ["clips","ground","pieces","overlap","stretch"] { assert_eq!(special["checks"][name]["result"],"not run"); }
    assert!(special["gates"]["gates"].as_array().unwrap().iter().any(|g|g["gate"]=="deterministic build"));
    assert_eq!(all_saved["gates"],named_saved["gates"]);
    fn without_timing(v:&Value)->Value{
        let mut v=v.clone();
        match &mut v {
            Value::Object(m)=>{m.retain(|k,_|!["seconds","timings","timingsMs"].contains(&k.as_str()));
                for x in m.values_mut(){*x=without_timing(x);}},
            Value::Array(a)=>for x in a {*x=without_timing(x);},
            _=>{}
        }
        v
    }
    assert_eq!(without_timing(&all_saved["diagnostics"]),without_timing(&named_saved["diagnostics"]));
    assert_eq!(all_saved["flags"],named_saved["flags"]);
    // No copies of successful gate/observation rows in a passing reply;
    // its complete saved report remains independently readable.
    for key in ["gates","flags","diagnostics","behavior","notRun"] {assert!(all.get(key).is_none(),"{all}");}
    assert!(all["findings"].as_array().is_none_or(|a|a.is_empty()),"{all}");
    assert!(serde_json::to_string(&all).unwrap().len()<1000,"{all}");
}

#[test]
fn external_glb_checks_only_run_supported_explicit_selections() {
    let d=Folders::new("check-external-select");let p=d.project();
    let mut walker:Value=serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    walker["clay"]["voxel"]=json!(0.024);
    walker["motion"]=json!({"fps":12,"include":["stand"],"clips":{"stand":{"from":"rest","length":1,"loop":true,"ground":true,"tracks":{}}}});
    walker["expectations"]["clips"]=json!(["stand"]);
    fs::write(p.join("model.json"),walker.to_string()).unwrap();
    let built=cli_ok(&p,&["build","model.json","--dense","--out","built"]);
    let glb=built["glb"].as_str().unwrap();
    let before=fs::read(p.join(glb)).unwrap();
    let mut s=Server::run(&p,&[],None);
    let discovery=|v:&Value| {
        let checks=v["checks"].as_object().unwrap();
        assert_eq!(checks.len(),3,"{v}");
        for name in ["clips","ground","pieces"] {assert!(checks[name].as_str().is_some_and(|q|!q.is_empty()),"{v}");}
        assert!(v.get("report").is_none()&&v.get("glb").is_none(),"{v}");
    };
    discovery(&cli_ok(&p,&["check","--glb",glb]));
    discovery(&cli_ok(&p,&["check","--glb",glb,"--list"]));
    discovery(&data(&s.ok("check",json!({"glb":glb}))));
    let err=cli_error(&p,&["check","--glb",glb,"--out","discovery"]);
    assert!(err.contains("--only"),"{err}");
    let err=mcp_error(&mut s,"check",json!({"glb":glb,"out":"discovery"}));
    assert!(err.contains("--only"),"{err}");
    assert!(!p.join("discovery").exists());
    let selected=cli_ok(&p,&["check","--glb",glb,"--only","ground","--out","ground"]);
    let from_mcp=data(&s.ok("check",json!({"glb":glb,"only":"ground","out":"mcp-ground"})));
    let (only,mcp)=(exact_report(&p,&selected),exact_report(&p,&from_mcp));
    let gates=|r:&Value|r["gates"].as_array().unwrap().iter().map(|g|g["gate"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let ground_gates=gates(&only);
    let measured=only["gates"].as_array().unwrap().iter().find(|g|g["gate"]=="planted feet neither slide nor sink").expect("actual ground gate");
    assert!(measured["detail"]["clips"]["stand"].is_object(),"{measured}");
    assert!(!ground_gates.iter().any(|g|g=="clips exist and loop endpoints match"),"{only}");
    assert_eq!(ground_gates,gates(&mcp));
    let all=cli_ok(&p,&["check","--glb",glb,"--only","all","--out","all"]);
    let all=exact_report(&p,&all);
    assert!(gates(&all).iter().any(|g|g=="clips exist and loop endpoints match"),"{all}");
    assert!(gates(&all).iter().all(|g|g!="deterministic build"),"{all}");
    for g in ground_gates {assert!(gates(&all).contains(&g),"{g}: {all}");}
    for unsupported in ["nonsense","overlap","stretch","bend","rebuild"] {
        let err=cli_error(&p,&["check","--glb",glb,"--only",unsupported,"--out","refused"]);
        assert!(err.contains(unsupported),"{err}");
        for name in ["clips","ground","pieces"] {assert!(err.contains(name),"{err}");}
        let err=mcp_error(&mut s,"check",json!({"glb":glb,"only":unsupported,"out":"refused"}));
        assert!(err.contains(unsupported)&&err.contains("ground"),"{err}");
        assert!(!p.join("refused").exists());
    }
    for extra in [vec!["--fresh"],vec!["--texture","64"],vec!["--lods","600"],vec!["--sculpt","bounded"],vec!["--voxel",".02"],vec!["--dense"],vec!["--no-anim"],vec!["--ao-rays","1"]] {
        let mut args=vec!["check","--glb",glb,"--only","ground","--out","refused"];
        args.extend(extra.iter().copied());
        let err=cli_error(&p,&args);
        assert!(err.contains(extra[0]),"{err}");
        assert!(!p.join("refused").exists());
    }
    for (key,value) in [("fresh",json!(true)),("texture",json!(64)),("lods",json!("600")),("sculpt",json!("bounded"))] {
        let mut args=json!({"glb":glb,"only":"ground","out":"refused"});args[key]=value;
        let err=mcp_error(&mut s,"check",args);
        assert!(err.contains(key),"{err}");assert!(!p.join("refused").exists());
    }
    assert_eq!(fs::read(p.join(glb)).unwrap(),before,"checks must never edit the source GLB");
}


#[path = "../../gb-fbx/tests/common/texture_fixture.rs"]
mod fbx_texture_fixture;

#[test]
fn fbx_texture_directory_requires_explicit_mcp_read_authority() {
    let d = Folders::new("fbx-textures");
    let p = d.project();
    let r = d.references();
    let sentinel = fbx_texture_fixture::png();
    fs::write(r.join("paint.png"), &sentinel).unwrap();
    let source = fbx_texture_fixture::fbx("other/paint.png", "paint.png");
    fs::write(p.join("source.fbx"), &source).unwrap();
    let mut s = Server::run(&p, &[], None);
    s.refused("glb", json!({"action":"convert", "file":"source.fbx", "out":"denied.glb", "textures": &r}));
    assert!(!p.join("denied.glb").exists() && !p.join("denied.report.json").exists());
    drop(s);
    let mut s = Server::run(&p, &["--project",p.to_str().unwrap(),"--read-root",r.to_str().unwrap()], None);
    let result = data(&s.ok("glb", json!({"action":"convert", "file":"source.fbx", "out":"allowed.glb", "textures": &r})));
    assert_eq!(result["summary"]["resolvedExternalTextures"], 1);
    assert!(result["summary"].get("missingTextures").is_none());
    assert!(p.join("allowed.glb").is_file() && p.join("allowed.report.json").is_file());
    let detail: Value = serde_json::from_slice(&fs::read(p.join("allowed.report.json")).unwrap()).unwrap();
    assert_eq!(detail["summary"]["missingTextures"], 0);
    assert_eq!(fs::read(p.join("source.fbx")).unwrap(), source.as_bytes());
    assert_eq!(fs::read(r.join("paint.png")).unwrap(), sentinel);
}
