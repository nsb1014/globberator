//! Exact field lookup uses the same facts over CLI and MCP, without a recipe.
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Write}, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");

#[test]
fn describe_field_is_exact_short_and_discoverable() {
    let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let entries=|| std::fs::read_dir(root.path()).unwrap().map(|e|e.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>();
    let before=entries();
    let run=|args:&[&str]| Command::new(BIN).current_dir(root.path()).args(args).output().unwrap();
    let leaf="motion.clips.ops.hold.gap";
    let output=run(&["describe","--field",leaf]);
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let v:Value=serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["field"],leaf);
    assert!(v["fact"].as_str().unwrap().contains("skin"));
    assert!(v.get("children").is_none());
    assert!(v.get("example").is_none(), "{v}");
    assert!(output.stdout.len()<1000);
    let parent=run(&["describe","--field","motion.clips.ops.hold"]);
    assert!(parent.status.success(),"{}",String::from_utf8_lossy(&parent.stderr));
    let p:Value=serde_json::from_slice(&parent.stdout).unwrap();
    let children=p["children"].as_array().unwrap();
    for name in ["limb","bone","to","at","gap","ease"] {
        assert!(children.iter().any(|x|x.as_str().is_some_and(|s|s.starts_with(&format!("{name} — ")))),"{p}");
    }
    let literal=run(&["describe","--field","motion.clips.tracks.bone:NAME.rotation.keys"]);
    assert!(literal.status.success(),"{}",String::from_utf8_lossy(&literal.stderr));
    let unknown=run(&["describe","--field","motion.clips.ops.hold.gpa"]);
    assert!(!unknown.status.success());
    let err:Value=serde_json::from_slice(&unknown.stderr).unwrap();
    assert_eq!(err["diagnostic"]["code"],"field.unknown");
    assert_eq!(err["diagnostic"]["received"],"motion.clips.ops.hold.gpa");
    assert!(err["diagnostic"]["allowed"]["suggestions"].as_array().unwrap().contains(&json!(leaf)));
    let ambiguous=run(&["describe","--field","motion.clips.ops.at"]);
    assert!(!ambiguous.status.success());
    let error:Value=serde_json::from_slice(&ambiguous.stderr).unwrap();
    assert_eq!(error["diagnostic"]["received"],"motion.clips.ops.at");
    assert!(["field.ambiguous","field.missingKind"].contains(&error["diagnostic"]["code"].as_str().unwrap()));
    for p in ["motion.clips.ops.hold.at","motion.clips.ops.plant.at","motion.clips.ops.release.at"] {
        assert!(error["diagnostic"]["allowed"]["enum"].as_array().unwrap().contains(&json!(p)),"{error}");
    }
    for (written, canonical) in [
        ("format", "format"),
        ("limbs[2].radii", "limbs.radii"),
        ("/limbs/0/radii", "limbs.radii"),
        ("/limbs/0/segments/1/2", "limbs.segments"),
        ("/parts/0/params/shapes/2/rings", "parts.params.prims.shapes.loft.rings"),
        ("/parts/0/params/shapes/2/mesh/vertices", "parts.params.prims.shapes.mesh.mesh.vertices"),
        ("motion.clips.walk.rootMotion", "motion.clips.rootMotion"),
        ("motion.clips.length.rootMotion", "motion.clips.rootMotion"),
        ("motion.clips.copy.rootMotion", "motion.clips.rootMotion"),
        ("motion.clips.copy.speed", "motion.clips.copy.speed"),
        ("/motion/clips/a/scene/objects/rock/keys/0/time", "motion.clips.scene.objects.keys.time"),
        ("motion.clips.walk.tracks.bone:core.rotation", "motion.clips.tracks.bone:NAME.rotation"),
    ] {
        let o=run(&["describe","--field",written]);
        assert!(o.status.success(),"{written}: {}",String::from_utf8_lossy(&o.stderr));
        let fact:Value=serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(fact["field"],canonical);
    }
    for (written, hint) in [
        ("/parts/0/params/shapes/2/r","parts.params.prims.shapes.cone.r"),
        ("hold.at","motion.clips.ops.hold.at"),
        ("motion.clips.rootMoton","motion.clips.rootMotion"),
        ("motion.clips.sway.ops[0].limb","motion.clips.ops.KIND.limb"),
    ] {
        let o=run(&["describe","--field",written]);
        assert!(!o.status.success(),"{written}");
        let e:Value=serde_json::from_slice(&o.stderr).unwrap();
        let allowed=&e["diagnostic"]["allowed"];
        assert_eq!(e["diagnostic"]["received"],written);
        assert!(allowed["enum"].as_array().is_some_and(|v|v.contains(&json!(hint)))||allowed["suggestions"].as_array().is_some_and(|v|v.contains(&json!(hint)))||allowed["pattern"]==hint,"{e}");
    }
    let unrelated=run(&["describe","--field","unmigrated.radii"]);
    assert!(!unrelated.status.success());
    let e:Value=serde_json::from_slice(&unrelated.stderr).unwrap();
    assert_eq!(e["diagnostic"]["allowed"]["suggestions"],json!([]));
    for args in [
        vec!["describe","missing.json","--field",leaf],
        vec!["describe","--field",leaf,"--part","prims"],
        vec!["describe","--field",leaf,"--field",leaf],
    ] {
        let o=run(&args);
        assert!(!o.status.success(),"{args:?}");
        let error:Value=serde_json::from_slice(&o.stderr).unwrap();
        assert_eq!(error["diagnostic"]["code"],"field.exclusive");
        assert_eq!(error["diagnostic"]["path"],"--field");
    }
    let help=run(&["help","describe"]);
    assert!(help.status.success() && String::from_utf8_lossy(&help.stdout).contains("--field PATH"));
    let find=run(&["find",leaf,"--json"]);
    assert!(find.status.success(),"{}",String::from_utf8_lossy(&find.stderr));
    let f:Value=serde_json::from_slice(&find.stdout).unwrap();
    assert_eq!(f["found"].as_array().unwrap().len(),1);
    assert_eq!(f["found"][0]["run"],format!("globberator describe --field {leaf}"));
    assert_eq!(f["found"][0]["call"],json!({"tool":"describe","arguments":{"field":leaf}}));
    let blend=run(&["describe","--field","parts.params.prims.shapes.blend"]);
    assert!(blend.status.success(), "{}", String::from_utf8_lossy(&blend.stderr));
    let blend:Value=serde_json::from_slice(&blend.stdout).unwrap();
    assert!(blend["fact"].as_str().unwrap().contains("0 for intersect:true"), "{blend}");
    let structural=run(&["find","/limbs/2/radii","--json"]);
    assert!(structural.status.success(),"{}",String::from_utf8_lossy(&structural.stderr));
    let v:Value=serde_json::from_slice(&structural.stdout).unwrap();
    assert_eq!(v["found"][0]["run"],"globberator describe --field limbs.radii");
    assert!(run(&["describe","--part","prims"]).status.success());
    assert!(run(&["describe","--field","motion.clips.ops.hold"]).status.success());
    assert!(!run(&["guide","holds"]).status.success(), "retired CLI guide route");
    assert_eq!(entries(),before,"lookup did not write a recipe");
}

#[test]
fn field_mcp_matches_cli_and_refuses_mixed_modes_before_path_checks() {
    let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let leaf="motion.clips.rootMotion";
    let o=Command::new(BIN).current_dir(root.path()).args(["describe","--field",leaf]).output().unwrap();
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    let expected:Value=serde_json::from_slice(&o.stdout).unwrap();
    assert!(expected.get("example").is_none(), "{expected}");
    let mut child=Command::new(BIN).current_dir(root.path())
        .args(["mcp","--project",root.path().to_str().unwrap()])
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();
    let mut output=BufReader::new(child.stdout.take().unwrap());
    let mut call=|id:u32,args:Value| -> Value {
        writeln!(input,"{}",json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"describe","arguments":args}})).unwrap();
        input.flush().unwrap();
        let mut line=String::new();
        assert!(output.read_line(&mut line).unwrap()>0);
        let reply:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"],id);
        reply["result"].clone()
    };
    let exact=call(1,json!({"field":leaf}));
    assert_eq!(exact["isError"],false,"{exact}");
    let value:Value=serde_json::from_str(exact["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value,expected);
    let wrong=call(2,json!({"field":"motion.clips.rootMoton"}));
    assert_eq!(wrong["isError"],true);
    let e:Value=serde_json::from_str(wrong["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(e["diagnostic"]["allowed"]["suggestions"].as_array().unwrap().contains(&json!(leaf)));
    let mixed=call(3,json!({"field":leaf,"recipe":"../not-authorized.json"}));
    assert_eq!(mixed["isError"],true);
    let e:Value=serde_json::from_str(mixed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(e["diagnostic"]["code"],"field.exclusive");
    let concrete=call(4,json!({"field":"/motion/clips/a/rootMotion"}));
    assert_eq!(concrete["isError"],false,"{concrete}");
    let value:Value=serde_json::from_str(concrete["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value,expected);
    let indexed=call(5,json!({"field":"motion.clips.sway.ops[0].limb"}));
    assert_eq!(indexed["isError"],true);
    let e:Value=serde_json::from_str(indexed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(e["diagnostic"]["allowed"]["pattern"],"motion.clips.ops.KIND.limb");
    for (id, part, path) in [(6, "prims", "parts.params.prims.shapes.cone.r"),
        (7, "chain", "limbs.tip.params.prims.hinges")] {
        let o = Command::new(BIN).current_dir(root.path()).args(["describe","--part",part]).output().unwrap();
        assert!(o.status.success(), "{part}: {}", String::from_utf8_lossy(&o.stderr));
        let cli: Value = serde_json::from_slice(&o.stdout).unwrap();
        let reply = call(id, json!({"part":part}));
        assert_eq!(reply["isError"], false, "{reply}");
        let mcp: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(cli, mcp, "{part}");
        let leaf = Command::new(BIN).current_dir(root.path()).args(["describe","--field",path]).output().unwrap();
        assert!(leaf.status.success(), "{path}");
        let leaf: Value = serde_json::from_slice(&leaf.stdout).unwrap();
        assert_eq!(cli["fieldFacts"]["facts"][path], leaf["fact"], "{part}: {path}");
    }
    drop(call);
    drop(input); child.kill().ok(); child.wait().unwrap();
}
