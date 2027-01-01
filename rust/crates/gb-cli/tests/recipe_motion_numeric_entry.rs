//! Actual CLI/MCP entry points reject malformed motion in unselected clips,
//! including recipe-only try, describe and apply before asset output.
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Write}, path::{Path, PathBuf}, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("gb-motion-numeric-entry-{}", std::process::id()));
        fs::create_dir(&p).unwrap(); Self(p)
    }
    fn write(&self, n: &str, v: &Value) { fs::write(self.0.join(n), serde_json::to_vec(v).unwrap()).unwrap(); }
}
impl Drop for Project { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn recipe() -> Value {
    let mut r: Value = serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    r["name"] = json!("motion-numbers"); r["clay"]["voxel"] = json!(0.024);
    r["motion"]["fps"] = json!(12);
    r["motion"]["include"] = json!(["idle"]);
    r["motion"]["clips"]["unused/~wave"] = json!({"from":"rest","length":1,"ops":[{"op":"wave","chain":"spine","axis":"yaw","amp":8,"cycles":1,"wavelength":0.8}]});
    r["limbs"][2]["dynamics"] = json!({"freq":1.2,"damping":0.75,"maxDeg":10});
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
fn motion_numeric_validation_matches_cli_mcp_before_any_asset_output() {
    let p = Project::new(); let good = recipe(); p.write("good.json", &good);
    let edited = |at: &str, value: Value| { let mut v = good.clone(); *v.pointer_mut(at).unwrap() = value; v };
    let paths = [
        ("/motion/fps", json!("12")),
        ("/motion/clips/walk/rootMotion/1/3", Value::Null),
        ("/motion/clips/unused~1~0wave/ops/0/amp", json!(true)),
        ("/limbs/2/dynamics/maxDeg", json!([10])),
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
        cli_refuses(&p.0,&["build","moving.json","--dense","--clips","idle","--out",&build],at);
        assert!(!p.0.join(&build).exists());
        cli_refuses(&p.0,&["try","moving.json","--views","side","--size","160x120","--out",&image],at);
        assert!(!p.0.join(&image).exists());
        cli_refuses(&p.0,&["describe","moving.json"],at);
        p.write("edit.json",&json!([{"op":"set","path":at,"value":value}]));
        cli_refuses(&p.0,&["apply","good.json","edit.json","--out","bad-apply.json"],at);
        assert!(!p.0.join("bad-apply.json").exists());
        for (tool, args, out) in [
            ("build",json!({"recipe":"moving.json","dense":true,"clips":"idle","out":"bad-mcp-build"}),Some("bad-mcp-build")),
            ("try",json!({"recipe":"moving.json","views":"side","size":"160x120","out":"bad-mcp-try"}),Some("bad-mcp-try")),
            ("describe",json!({"recipe":"moving.json"}),None),
            ("apply",json!({"recipe":"good.json","ops":"edit.json","out":"bad-mcp-apply.json"}),Some("bad-mcp-apply.json")),
        ] {
            let r = call(tool,args); assert_eq!(r["isError"],true,"{tool}: {r}");
            assert_eq!(error_path(r["content"][0]["text"].as_str().unwrap().as_bytes()),at,"{tool}");
            if let Some(o)=out { assert!(!p.0.join(o).exists()); }
        }
    }
    // A formerly legal supportSchedule must fail before any build or
    // recipe-only output even when nobody selects the escaped legacy clip.
    let name="legacy/~schedule";
    let pointer="/motion/clips/legacy~1~0schedule/supportSchedule";
    let mut removed=good.clone();
    removed["motion"]["clips"][name]=json!({"supportSchedule":{"groups":[["fore_L"],["fore_R"]],"touchdownPhases":[0,0.5],"duty":0.7,"period":1,"stride":0.2}});
    p.write("removed.json",&removed);
    p.write("removed-edit.json",&json!([{"op":"set","path":"/motion/clips","value":removed["motion"]["clips"]}]));
    let diagnostic=|v:&Value|{
        let d=&v["diagnostic"];
        assert_eq!(d["code"],"motion.removedSupportSchedule","{v}");
        assert_eq!(d["id"],name,"{v}");
        assert_eq!(d["path"],pointer,"{v}");
        assert!(d["message"].as_str().unwrap().contains("motion.clips.legacy/~schedule.supportSchedule was removed"),"{v}");
        assert!(d["fix"].as_str().unwrap().contains("globberator describe --field motion.clips.rootMotion"),"{v}");
    };
    for (args,out) in [
        (vec!["build","removed.json","--dense","--clips","idle","--out","removed-build"],Some("removed-build")),
        (vec!["try","removed.json","--views","side","--size","160x120","--out","removed-try"],Some("removed-try")),
        (vec!["describe","removed.json"],None),
        (vec!["apply","good.json","removed-edit.json","--out","removed-apply.json"],Some("removed-apply.json"))
    ] {
        let result=Command::new(BIN).current_dir(&p.0).args(args).output().unwrap();
        assert!(!result.status.success());
        diagnostic(&serde_json::from_slice(&result.stderr).unwrap());
        if let Some(o)=out {assert!(!p.0.join(o).exists());}
    }
    for (tool,args,out) in [
        ("build",json!({"recipe":"removed.json","dense":true,"clips":"idle","out":"removed-mcp-build"}),Some("removed-mcp-build")),
        ("try",json!({"recipe":"removed.json","views":"side","size":"160x120","out":"removed-mcp-try"}),Some("removed-mcp-try")),
        ("describe",json!({"recipe":"removed.json"}),None),
        ("apply",json!({"recipe":"good.json","ops":"removed-edit.json","out":"removed-mcp-apply.json"}),Some("removed-mcp-apply.json"))
    ] {
        let r=call(tool,args);assert_eq!(r["isError"],true,"{tool}: {r}");
        diagnostic(&serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap());
        if let Some(o)=out {assert!(!p.0.join(o).exists());}
    }
    let mut radial = gb_tools::ops::new_recipe("radial-numeric", "blank").unwrap();
    radial.as_object_mut().unwrap().shift_remove("spine"); radial["rig"] = json!({});
    radial["body"] = json!({"part":"radial_body","params":{"arms":4,"shapes":[{"type":"ellipsoid","center":[0,0.06,0],"radii":[0.13,0.06,0.13]}]}});
    radial["motion"] = json!({"fps":"12","clips":{}}); p.write("radial.json",&radial);
    cli_refuses(&p.0,&["build","radial.json","--dense","--out","bad-radial"],"/motion/fps");
    let radial_bad=call("build",json!({"recipe":"radial.json","dense":true,"out":"bad-radial-mcp"}));
    assert_eq!(radial_bad["isError"],true,"{radial_bad}");
    assert_eq!(error_path(radial_bad["content"][0]["text"].as_str().unwrap().as_bytes()),"/motion/fps");
    assert!(!p.0.join("bad-radial").exists()); assert!(!p.0.join("bad-radial-mcp").exists());
    drop(call); drop(input); child.kill().ok(); child.wait().unwrap();
}
