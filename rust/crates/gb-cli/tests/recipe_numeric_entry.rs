//! Actual installed CLI and MCP entry points reject malformed authored numbers
//! before asset output, including after a successful same-path MCP try.
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Write}, path::{Path, PathBuf}, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("gb-numeric-entry-{}", std::process::id()));
        fs::create_dir(&p).unwrap(); Self(p)
    }
    fn write(&self, n: &str, v: &Value) { fs::write(self.0.join(n), serde_json::to_vec(v).unwrap()).unwrap(); }
}
impl Drop for Project { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn recipe() -> Value {
    let mut r = gb_tools::ops::new_recipe("numbers", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.024);
    r["parts"] = json!([{"uid":"probe","part":"blob","mount":{"bind":["r0","r1",0.5],"theta":90,"depth":0.8},"params":{"radii":[0.05,0.07,0.08],"offset":[0.,0.03,0.]}}]);
    r
}
fn error_path(text: &[u8]) -> String {
    let v: Value = serde_json::from_slice(text).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(text)));
    v["diagnostic"]["path"].as_str().unwrap_or_else(|| panic!("{v}")).to_string()
}
fn cli_refuses(p: &Path, args: &[&str], at: &str) {
    let out = Command::new(BIN).current_dir(p).args(args).output().unwrap();
    assert!(!out.status.success(), "{args:?}");
    assert_eq!(error_path(&out.stderr), at, "{args:?}");
}
#[test]
fn numeric_recipe_validation_matches_cli_mcp_before_any_asset_output() {
    let p = Project::new(); let good = recipe(); p.write("good.json", &good);
    let edited = |at: &str, value: Value| { let mut v = good.clone(); *v.pointer_mut(at).unwrap() = value; v };
    let paths = [
        ("/clay/voxel", json!("0.024")),
        ("/parts/0/mount/bind/2", Value::Null),
        ("/parts/0/params/radii/0", json!(true)),
        ("/parts/0/params/radii/1", json!([0.07])),
    ];
    let mut child = Command::new(BIN).current_dir(&p.0).args(["mcp", "--project", p.0.to_str().unwrap()])
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap(); let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut seq = 0;
    let mut call = |tool: &str, args: Value| -> Value {
        seq += 1;
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":seq,"method":"tools/call","params":{"name":tool,"arguments":args}})).unwrap();
        input.flush().unwrap();
        let mut line=String::new(); assert!(output.read_line(&mut line).unwrap()>0);
        let reply:Value=serde_json::from_str(&line).unwrap(); assert_eq!(reply["id"],seq);
        reply["result"].clone()
    };
    p.write("moving.json", &good);
    let warm = call("try",json!({"recipe":"moving.json","views":"side","size":"160x120","out":"warm"}));
    assert_eq!(warm["isError"],false,"{warm}");
    for (i, (at, value)) in paths.into_iter().enumerate() {
        p.write("moving.json", &edited(at,value.clone()));
        let build = format!("bad-build-{i}"); let image = format!("bad-try-{i}");
        cli_refuses(&p.0,&["build","moving.json","--dense","--out",&build],at);
        assert!(!p.0.join(&build).exists());
        cli_refuses(&p.0,&["try","moving.json","--views","side","--size","160x120","--out",&image],at);
        assert!(!p.0.join(&image).exists());
        cli_refuses(&p.0,&["describe","moving.json"],at);
        p.write("edit.json",&json!([{"op":"set","path":at,"value":value}]));
        cli_refuses(&p.0,&["apply","good.json","edit.json","--out","bad-apply.json"],at);
        assert!(!p.0.join("bad-apply.json").exists());
        for (tool, args, out) in [
            ("build",json!({"recipe":"moving.json","dense":true,"out":"bad-mcp-build"}),Some("bad-mcp-build")),
            ("try",json!({"recipe":"moving.json","views":"side","size":"160x120","out":"bad-mcp-try"}),Some("bad-mcp-try")),
            ("describe",json!({"recipe":"moving.json"}),None),
            ("apply",json!({"recipe":"good.json","ops":"edit.json","out":"bad-mcp-apply.json"}),Some("bad-mcp-apply.json")),
        ] {
            let r = call(tool,args); assert_eq!(r["isError"],true,"{tool}: {r}");
            assert_eq!(error_path(r["content"][0]["text"].as_str().unwrap().as_bytes()),at,"{tool}");
            if let Some(o)=out { assert!(!p.0.join(o).exists()); }
        }
    }
    drop(call); drop(input); child.kill().ok(); child.wait().unwrap();
}
