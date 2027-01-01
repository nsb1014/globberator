//! Command-owned file facts over the actual CLI and MCP help routes.
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Write}, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");

#[test]
fn file_help_is_exact_and_shared_by_cli_and_mcp() {
    let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let run = |args: &[&str]| Command::new(BIN).current_dir(root.path()).args(args).output().unwrap();
    // The parser's fields, not merely the filename option, are in ordinary help.
    let top = run(&["help", "motion", "fit"]);
    assert!(top.status.success(), "{}", String::from_utf8_lossy(&top.stderr));
    let top = String::from_utf8(top.stdout).unwrap();
    for fact in ["--observations", "samples[].points.<name>", "sigmaPx",
        "globberator help motion fit constraints"] {
        assert!(top.contains(fact), "{fact}: {top}");
    }
    let implicit = run(&["motion", "fit", "does-not-exist.json", "--help"]);
    assert!(implicit.status.success());
    assert_eq!(String::from_utf8(implicit.stdout).unwrap(), top);

    let cases = [
        ("motion fit constraints", "contactAnchors.<plantId>"),
        ("build results", "firmKeys"),
        ("motion swing results", "passThroughAsThin"),
        ("validate results", "requiredClipsReadable"),
        ("motion bvh-observations", "targetOriginM"),
        ("motion c3d-observations", "targetOriginM"),
        ("motion glb-observations", "sourceTimes"),
        ("rig pose", "rotations"),
        ("rig reach", "twoLink"),
        ("rig fit", "assembled"),
        ("optimize", "held-out"),
        ("rig resolve", "swapTip"),
        ("rig resolve joints", "insertJoint"),
        ("study", "--spec STUDY.json"),
        ("reference measure", "--spec MEASURE.json"),
        ("reference lock", "globberator.referenceLock"),
        ("reference lock manifest", "globberator.references"),
        ("reference lock calibration", "origin"),
        ("reference lock checks", "regionIou"),
        ("reference compare", "manifestSha256"),
        ("reference propose", "design.limits"),
        ("apply", "OPS.json: array"),
        ("apply sculpt", "sculptToggle"),
        ("try", "globberator help apply"),
    ];
    let mut child = Command::new(BIN).current_dir(root.path())
        .args(["mcp", "--project", root.path().to_str().unwrap()])
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut call = |id: usize, topic: &str| -> Value {
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"help","arguments":{"command":topic}}})).unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(output.read_line(&mut line).unwrap() > 0);
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    };
    let reply = call(0, "motion fit");
    assert_eq!(reply["isError"], false);
    assert_eq!(reply["content"][0]["text"].as_str().unwrap().trim_end(), top.trim_end());
    for (i, (topic, fact)) in cases.iter().enumerate() {
        let args = std::iter::once("help").chain(topic.split_whitespace()).collect::<Vec<_>>();
        let cli = run(&args);
        assert!(cli.status.success(), "{topic}: {}", String::from_utf8_lossy(&cli.stderr));
        let cli = String::from_utf8(cli.stdout).unwrap();
        assert!(cli.contains(*fact), "{topic}: {cli}");
        // The former literal sidecar fixtures are still covered by parser tests,
        // but the public CLI/MCP output contains only their grammar.
        let removed = match *topic {
            "rig pose" => Some("\"knee_L\":[30,0,0]"),
            "rig reach" => Some("\"elbow\":20"),
            "rig fit" => Some("\"measurement\":\"side.json\""),
            "optimize" => Some("\"path\":\"/limbs/0/rootOffset/1\""),
            "rig resolve" => Some("\"uid\":\"leg\""),
            "rig resolve joints" => Some("\"joint\":\"antenna\""),
            "study" => Some("\"source\":\"frame 12\""),
            "reference measure" => Some("\"landmarks\":{\"a\":[10,5]"),
            "reference lock manifest" => Some("\"provenance\":\"artist sketch\""),
            "reference lock checks" => Some("\"min\":0.85"),
            "apply" => Some("\"value\":0.01"),
            "apply sculpt" => Some("\"strength\":0.01"),
            _ => None,
        };
        if let Some(literal) = removed { assert!(!cli.contains(literal), "{topic}: {cli}"); }
        if ["rig pose", "rig reach", "rig fit", "study", "reference measure", "optimize"].contains(topic) {
            assert!(cli.contains("fields are below") && !cli.contains("The guide gives the fields"), "{topic}: {cli}");
        }
        if *topic == "try" {
            assert!(!cli.contains("OPS.json: array") && !cli.contains("sculptAdd") && cli.chars().count() < 3000, "{cli}");
        }
        let reply = call(i + 1, topic);
        assert_eq!(reply["isError"], false, "{reply}");
        assert_eq!(reply["content"][0]["text"].as_str().unwrap().trim_end(), cli.trim_end(), "{topic}");
    }
    for wrong in ["motion fit constraint", "motion fit constraints extra", "motion mend constraints", "try sculpt", "motion swing result", "apply results"] {
        let args = std::iter::once("help").chain(wrong.split_whitespace()).collect::<Vec<_>>();
        let cli = run(&args);
        assert!(!cli.status.success(), "{wrong}");
        let reply = call(cases.len() + 1, wrong);
        assert_eq!(reply["isError"], true, "{reply}");
        assert!(reply["content"][0]["text"].as_str().unwrap().contains("no help section"), "{reply}");
    }
    drop(call);
    drop(input);
    child.kill().ok();
    child.wait().unwrap();
}
