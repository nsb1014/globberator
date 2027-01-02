//! A bare known generator name gets a hint, not a different command.
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Write}, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");

#[test]
fn describe_missing_known_part_suggests_explicit_flag_without_hiding_file_errors() {
    let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let run = |args: &[&str]| Command::new(BIN).current_dir(root.path()).args(args).output().unwrap();
    let missing = run(&["describe","profile_body"]);
    assert!(!missing.status.success());
    let error:Value=serde_json::from_slice(&missing.stderr).unwrap();
    let d=&error["diagnostic"];
    assert_eq!(d["code"],"describe.generatorAsRecipe");
    assert_eq!(d["received"],"profile_body");
    assert_eq!(d["allowed"]["oneOf"][1]["properties"]["--part"]["const"],"profile_body");
    let card = run(&["describe","--part","profile_body"]);
    assert!(card.status.success(), "{}", String::from_utf8_lossy(&card.stderr));
    assert_eq!(serde_json::from_slice::<Value>(&card.stdout).unwrap()["id"],"profile_body");
    for path in ["not_a_generator", "./profile_body", "missing/profile_body"] {
        let out=run(&["describe",path]);
        assert!(!out.status.success());
        let error:Value=serde_json::from_slice(&out.stderr).unwrap();
        assert_ne!(error["diagnostic"]["code"],"describe.generatorAsRecipe");
        assert!(!root.path().join(path).exists());
    }

    let mut child=Command::new(BIN).current_dir(root.path()).args(["mcp","--project",root.path().to_str().unwrap()])
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();
    let mut output=BufReader::new(child.stdout.take().unwrap());
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"describe","arguments":{"recipe":"profile_body"}}})).unwrap();
    input.flush().unwrap();
    let mut line=String::new(); assert!(output.read_line(&mut line).unwrap()>0);
    let reply:Value=serde_json::from_str(&line).unwrap();
    assert_eq!(reply["result"]["isError"],true,"{reply}");
    let error:Value=serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(error["diagnostic"]["code"],"describe.generatorAsRecipe");
    assert_eq!(error["diagnostic"]["received"],"profile_body");
    assert_eq!(error["diagnostic"]["allowed"]["oneOf"][1]["properties"]["--part"]["const"],"profile_body");
    drop(input); child.kill().ok(); child.wait().unwrap();

    // An actual file with the identical bare name takes precedence.
    let file=root.path().join("profile_body");
    fs::write(&file,gb_tools::ops::new_recipe("described_recipe","blank").unwrap().to_string()).unwrap();
    let out=run(&["describe","profile_body"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["name"],"described_recipe");
    fs::write(&file,"not valid JSON").unwrap();
    let out=run(&["describe","profile_body"]);
    let error:Value=serde_json::from_slice(&out.stderr).unwrap();
    assert!(!out.status.success());
    assert_ne!(error["diagnostic"]["code"],"describe.generatorAsRecipe");
    assert_eq!(fs::read_to_string(&file).unwrap(),"not valid JSON");
}
