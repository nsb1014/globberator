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
fn picture(reply: &Value) -> bool { reply["content"].as_array().unwrap().iter().any(|c| c["type"] == "image") }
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
    s.ok("guide", json!({"topic":"start"}));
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
    s.ok("guide", json!({"topic":"start"}));
    drop(s);
    let mut s = Server::run(&d.0, &["--project",p.to_str().unwrap(),"--read-root",r.to_str().unwrap()], Some(&d.0));
    s.ok("reference", json!({"action":"measure","spec":"measure.json"}));
}

#[test]
fn kept_worker_and_current_pictures() {
    let d = Folders::new("keep");
    let p = d.project();
    recipe(&p.join("model.json"));
    let mut s = Server::run(&d.0, &["--project",p.to_str().unwrap()], None);
    let started = data(&s.ok("keep", json!({"recipe":"model.json","out":"saved","dense":true,"no_anim":true})));
    let final_result = s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"wait":true}));
    let checked = data(&final_result);
    assert_eq!(checked["check"], "passed", "{checked}");
    assert!(!picture(&final_result), "a previous call's picture remains a file path");
    let delivery = s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"deliver":"delivered","no_video":true}));
    assert!(picture(&delivery), "the current call copied the checked picture");
    let output = p.join(data(&delivery)["files"]["glb"].as_str().unwrap());
    let original = p.join(checked["files"]["glb"].as_str().unwrap());
    assert_eq!(fs::read(output).unwrap(),fs::read(original).unwrap());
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
    let started = data(&s.ok("keep", json!({"recipe":"model.json","out":"saved","references":"reference.lock.json","dense":true,"no_anim":true})));
    let checked = data(&s.ok("kept", json!({"recipe":"model.json","out":"saved","id":started["id"],"wait":true})));
    assert_eq!(checked["check"], "error", "{checked}");
    assert!(checked["error"].as_str().unwrap().contains("MCP file access refused"));
    s.ok("guide", json!({"topic":"start"}));
}
