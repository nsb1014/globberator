//! The optional skill index exposes only metadata until one exact name is requested.
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Write}, process::{Command, Stdio}};

const BIN: &str = env!("CARGO_BIN_EXE_globberator");
const NAMES: [&str; 5] = ["globberator-shape", "globberator-rig", "globberator-animate",
    "globberator-match-reference", "globberator-review-fix"];

#[test]
fn skills_are_discoverable_without_loading_all_bodies_over_cli_and_mcp() {
    let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let run = |args: &[&str]| Command::new(BIN).current_dir(root.path()).args(args).output().unwrap();
    let list = run(&["skills"]);
    assert!(list.status.success(), "{}", String::from_utf8_lossy(&list.stderr));
    let list: Value = serde_json::from_slice(&list.stdout).unwrap();
    let skills = list["skills"].as_array().unwrap();
    assert_eq!(skills.len(), NAMES.len(), "{list}");
    for (skill, name) in skills.iter().zip(NAMES) {
        assert_eq!(skill["name"], name);
        assert!(skill["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert!(skill["path"].as_str().unwrap().ends_with("SKILL.md"));
        assert!(skill.get("content").is_none(), "{skill}");
    }
    let out = run(&["skills", "globberator-animate"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let one: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(one["skill"]["name"], "globberator-animate");
    assert_eq!(one["skill"]["content"], std::fs::read_to_string(one["skill"]["path"].as_str().unwrap()).unwrap());
    for wrong in [&["skills", "../LICENSE"][..], &["skills", "animate"][..], &["skills", "globberator-animate", "globberator-shape"][..]] {
        assert!(!run(wrong).status.success(), "{wrong:?}");
    }
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0, "skill lookup writes no project files");

    // Metadata and the one selected installed resource work with ordinary
    // scoped MCP, without adding a read root or any caller-supplied path.
    let mut child = Command::new(BIN).current_dir(root.path())
        .args(["mcp", "--project", root.path().to_str().unwrap()])
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}})).unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    assert!(output.read_line(&mut line).unwrap() > 0);
    let init: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init["id"], 0);
    let instructions = init["result"]["instructions"].as_str().unwrap();
    let descriptions = skills.iter().map(|s| format!("{}: {}", s["name"].as_str().unwrap(), s["description"].as_str().unwrap())).collect::<Vec<_>>().join("\n");
    assert!(instructions.ends_with(&descriptions), "{instructions}");
    assert!(instructions.contains("help COMMAND") && instructions.contains("results for report meanings") && !instructions.contains("new -> try"), "{instructions}");
    assert_eq!(descriptions.lines().count(), NAMES.len());
    assert!(descriptions.chars().count() <= 800 && !instructions.contains("# Animate"), "{instructions}");

    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":10,"method":"tools/list"})).unwrap();
    input.flush().unwrap();
    line.clear();
    assert!(output.read_line(&mut line).unwrap() > 0);
    let listed: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(listed["id"], 10);
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert!(!tools.iter().any(|t| t["name"] == "guide"));
    assert!(tools.iter().any(|t| t["name"] == "skills"));
    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"guide","arguments":{"topic":"start"}}})).unwrap();
    input.flush().unwrap();
    line.clear();
    assert!(output.read_line(&mut line).unwrap() > 0);
    let removed: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(removed["id"], 11);
    assert_eq!(removed["result"]["isError"], true, "{removed}");

    let mut call = |id, args: Value| -> Value {
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"skills","arguments":args}})).unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(output.read_line(&mut line).unwrap() > 0);
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    };
    let reply = call(1, json!({}));
    assert_eq!(reply["isError"], false, "{reply}");
    let metadata: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(metadata, list);
    let reply = call(2, json!({"name":"globberator-animate"}));
    assert_eq!(reply["isError"], false, "{reply}");
    let selected: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(selected, one);
    let reply = call(3, json!({"name":"../LICENSE"}));
    assert_eq!(reply["isError"], true, "{reply}");
    drop(call);
    drop(input);
    child.kill().ok();
    child.wait().unwrap();
}
