//! MCP server over stdio (JSON-RPC 2.0, one message per line). Tools mirror
//! the CLI commands; results are JSON text, and renders attach their contact
//! sheet as an image so the agent sees it directly.
use gb_tools::actions::{complete, to_argv, tools};
use gb_tools::preview::b64;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOL: &str = "2025-06-18";

fn call(name: &str, args: &Value) -> Value {
    gb_core::file_access::begin_call();
    let result = complete(name, args).and_then(|_| to_argv(name, args)).and_then(|argv| {
        gb_tools::actions::check_mcp_paths(name, args)?;
        gb_tools::cmd::dispatch(&argv)
    });
    let result = match gb_core::file_access::denied() { Some(message) => Err(anyhow::anyhow!(message)), None => result };
    match result {
        // To read, not a result to parse.
        Ok(v) if ["guide", "help"].contains(&name) => json!({"content": [{"type": "text", "text": v[name]}], "isError": false}),
        Ok(v) => {
            let mut content = vec![json!({"type": "text", "text": gb_tools::jsfmt::pretty(&v)})];
            // Show the contact sheet, and what a kept version was compared with, so the agent looks at them.
            let sheet = v["contactSheet"].as_str().or(v["files"]["sheet"].as_str().filter(|_| v["sheet"].is_null()));
            let compared = ["comparisonSheet", "standard"].map(|k| v["files"][k].as_str());
            let rig_sheets = ["sheet", "claySheet", "weightSheet", "articulationSheet"].map(|key| v[key].as_str());
            for p in [sheet].into_iter().chain(compared).chain(rig_sheets).flatten() {
                if let Some(bytes) = gb_core::file_access::picture(std::path::Path::new(p)) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // Range-of-motion strips (rom): the first four, worst first.
            for p in v.get("strips").and_then(Value::as_array).into_iter().flatten().take(4).filter_map(Value::as_str) {
                if let Some(bytes) = gb_core::file_access::picture(std::path::Path::new(p)) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // A close-up of each sculpt op, and the cut through a seat.
            for p in v["ops"].as_array().into_iter().flatten().take(4).filter_map(|op| op["sheet"].as_str()).chain(v["section"]["image"].as_str()) {
                if let Some(bytes) = gb_core::file_access::picture(std::path::Path::new(p)) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // One sheet for each sample of a component's inputs.
            for p in v["samples"].as_array().into_iter().flatten().filter_map(|row| row["renders"].as_str()).take(6) {
                if let Some(bytes) = gb_core::file_access::picture(std::path::Path::new(p)) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            json!({"content": content, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": crate::error_json(&e).to_string()}], "isError": true}),
    }
}

pub fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "globberator", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Neutral-clay creature builder for game assets. Call find with what you want or what looks wrong to get the tool for it, help for what an action takes, and guide with topic start for the loop. In short: new -> try (look at the sheet, edit, repeat until nothing you can improve matters to the brief) -> keep (runs every check on that version) -> deliver the file keep exported. Edit again and you check again. Checks find broken files; they do not show that the creature fits the brief or looks good.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => call(msg["params"]["name"].as_str().unwrap_or(""), &msg["params"]["arguments"]),
        _ if id.is_none() => return None, // notifications
        _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {method}")}})),
    };
    id.map(|id| json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn serve() -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() { continue; }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&msg),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})),
        };
        if let Some(r) = reply { writeln!(out, "{}", serde_json::to_string(&r)?)?; out.flush()?; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol() {
        let init = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "globberator");
        assert!(handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let list = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "check"));
        assert!(call("guide", &json!({"topic": "start"}))["content"][0]["text"].as_str().unwrap().starts_with("# Build a creature"));
        assert!(call("guide", &json!({}))["content"][0]["text"].as_str().unwrap().contains("rows"));
        let err = handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "describe", "arguments": {"part": "no_such_part"}}})).unwrap();
        assert_eq!(err["result"]["isError"], true);
        assert_eq!(handle(&json!({"jsonrpc": "2.0", "id": 4, "method": "bogus"})).unwrap()["error"]["code"], -32601);
    }
    #[test]
    fn held_fluid_is_refused_by_mcp() {
        let args = json!({"action":"swing","recipe":"not-opened.json","clip":"idle",
            "held":"hinge","medium":"water","density":0});
        let result = call("motion", &args);
        assert_eq!(result["isError"], true);
        assert!(result["content"][0]["text"].as_str().unwrap().contains("--held and fluid"), "{result}");
    }
    /// The table that makes the tools is tested beside it. This asks the server.
    #[test]
    fn a_problem_leads_to_a_call_that_works() {
        let list = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        for command in gb_tools::actions::commands() { assert!(command == "mcp" || list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == command), "no tool for {command}"); }
        let read = |v: &Value| v["content"][0]["text"].as_str().unwrap().to_string();
        let found: Value = serde_json::from_str(&read(&call("find", &json!({"query": "is the creature balanced"})))).unwrap();
        assert_eq!(found["found"][0]["call"]["arguments"]["action"], "mass", "{found}");
        // As told, with the recipe's own path.
        let path = std::env::temp_dir().join(format!("gb-mcp-find-{}.json", std::process::id()));
        std::fs::write(&path, crate::bodies::walker("found").to_string()).unwrap();
        let mut args = found["found"][0]["call"]["arguments"].clone();
        args["recipe"] = json!(path);
        args["columns"] = json!(60);
        let answer = call(found["found"][0]["call"]["tool"].as_str().unwrap(), &args);
        assert!(answer["isError"] == false && read(&answer).contains("\"kg\""), "{answer}");
        std::fs::remove_file(path).unwrap();
        assert!(read(&call("help", &json!({"command": "motion mend"}))).contains("--bone BONE"));
        for (tool, args, says) in [("motion", json!({"action": "mend", "recipe": "r"}), "needs clip"), ("motion", json!({"action": "fly"}), "It has list"), ("kept", json!({"recipe": "r", "id": "1", "override": true}), "user's decision"),
            ("kept", json!({"recipe": ["r", "--override"], "id": "1", "note": "x"}), "recipe must be text"), ("kept", json!({"recipe": "r", "id": "1", "note": "--override"}), "not start with --"), ("rig", json!({"action": "mass", "recipe": "r", "columns": "many"}), "columns must be a number")] {
            let answer = call(tool, &args);
            assert!(answer["isError"] == true && read(&answer).contains(says), "{answer}");
        }
    }
    fn to_argv(name: &str, args: &Value) -> Vec<String> { super::to_argv(name, args).unwrap() }
    #[test]
    fn sculpting_and_a_seat_come_back_as_pictures() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut recipe = crate::bodies::walker("look");
        recipe["clay"]["voxel"] = json!(0.03);
        recipe["parts"] = json!([{"uid": "horn", "part": "prims", "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90, "depth": 0.7}, "mirror": false,
            "params": {"shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.3, 0], "r": [0.06, 0.03]}]}}]);
        recipe["sculpt"] = json!({"ops": [{"id": "dent", "op": "inflate", "frame": {"station": "r0"}, "mask": {"sphere": [0, 0, 0]}, "radius": 0.3, "falloff": 0.1, "strength": 0.03}]});
        let path = dir.join("look.json");
        std::fs::write(&path, recipe.to_string()).unwrap();
        for (tool, args) in [("sculpt", json!({"action": "preview", "recipe": path, "out": dir.join("sculpt")})), ("mount", json!({"recipe": path, "parts": "horn", "out": dir.join("mount")}))] {
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], false, "{answer}");
            assert!(answer["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"), "{tool} showed no picture");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Real calls: what each new argument asks for is what comes back.
    #[test]
    fn a_component_is_sampled_and_found_and_a_touch_takes_its_sizes() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-component-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).display().to_string();
        let ok = |tool: &str, args: Value| -> (Value, usize) {
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], false, "{tool} {args}: {answer}");
            let content = answer["content"].as_array().unwrap();
            (serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap(), content.iter().filter(|c| c["type"] == "image").count())
        };
        let mut plain = gb_tools::ops::new_recipe("plain", "blank").unwrap();
        plain["clay"]["voxel"] = json!(0.03);
        let mut stalked = plain.clone();
        stalked["skeleton"] = json!({"joints": [
            {"id": "stalk", "parent": "chest", "station": "r1", "at": [0, 0.12, 0], "radius": 0.05},
            {"id": "stalk_tip", "parent": "stalk", "at": [0, 0.2, 0], "radius": 0.04, "socket": "bud"}]});
        std::fs::write(at("from.json"), stalked.to_string()).unwrap();
        std::fs::write(at("to.json"), plain.to_string()).unwrap();
        std::fs::create_dir_all(dir.join(".globberator/presets")).unwrap();
        ok("preset", json!({"action": "derive", "kind": "component", "id": "stalk", "recipe": at("from.json"), "out": at("stalk.json")}));
        let mut component: Value = serde_json::from_slice(&std::fs::read(at("stalk.json")).unwrap()).unwrap();
        component["summary"] = json!("a stalk with a bud");
        component["inputs"] = json!({"tall": {"targets": ["/joints/1/at/1"], "units": "recipe", "range": [0.15, 0.25], "value": 0.2}});
        std::fs::write(at("stalk.json"), component.to_string()).unwrap();
        let project = dir.display().to_string();
        let (sampled, pictures) = ok("preset", json!({"action": "sample", "recipe": at("to.json"), "preset": at("stalk.json"), "uid": "horn", "lods": "1500,600,300", "renders": at("looks"), "views": "side",
            "out": at(".globberator/presets/component-stalk.json")}));
        assert_eq!((sampled["samples"].as_array().unwrap().len(), pictures), (3, 3), "{sampled}");
        assert_eq!(sampled["inputs"]["tall"]["tested"]["range"], json!([0.15, 0.25]), "{sampled}");
        for (extra, found) in [(json!({"socket": "bud", "fits": "tall=0.2"}), true), (json!({"socket": "claw"}), false), (json!({"fits": "tall=0.4"}), false)] {
            let mut args = json!({"action": "search", "term": "stalk", "project": project});
            args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert_eq!(ok("preset", args.clone()).0.to_string().contains("component-stalk.json"), found, "{args}");
        }
        // Clay and seat sizes reach the measurement.
        let mut walker = crate::bodies::walker("sizes");
        walker["clay"]["voxel"] = json!(0.03);
        std::fs::write(at("walker.json"), walker.to_string()).unwrap();
        let measured = |args: Value| { let mut a = json!({"action": "touch", "recipe": at("walker.json"), "clips": "walk", "between": ["fore_L,body"]}); a.as_object_mut().unwrap().extend(args.as_object().unwrap().clone()); ok("motion", a).0 };
        let (small, large) = (measured(json!({"voxel": 0.04, "seat": 0.01})), measured(json!({"voxel": 0.04, "seat": 0.3})));
        assert_ne!(small["pairs"][0]["seatReachM"], large["pairs"][0]["seatReachM"], "{small}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn paired_preview_matches_cli_and_rejects_invalid_tip() {
        let mut recipe=crate::bodies::walker("paired");
        recipe["clay"]["voxel"]=json!(0.016);
        let path=std::env::temp_dir().join(format!("paired-{}.json",std::process::id()));
        std::fs::write(&path,serde_json::to_vec(&recipe).unwrap()).unwrap();
        let args=json!({"action":"resolve","recipe":path});
        let graph=gb_tools::cmd::dispatch(&to_argv("rig",&args)).unwrap();
        for (tip,valid) in [("hoof",true),("hand_pincer",false)] {
            let args=json!({"action":"resolve","recipe":path,"limb":"fore","tip":tip,"revision":graph["revision"]});
            let cli=gb_tools::cmd::dispatch(&to_argv("rig",&args));
            let mcp=call("rig",&args);
            assert_eq!(mcp["isError"],!valid);
            let text=mcp["content"][0]["text"].as_str().unwrap();
            if valid {assert_eq!(text,gb_tools::jsfmt::pretty(&cli.unwrap()));}
            else {
                let error: Value = serde_json::from_str(text).unwrap();
                assert_eq!(error, crate::error_json(&cli.unwrap_err()));
                assert_eq!(error["diagnostic"]["code"], "rig.unknownTip");
                assert_eq!(error["diagnostic"]["path"], "/limbs/0/tip/part");
            }
        }
        let ops = path.with_extension("ops.json");
        let out = path.with_extension("candidate.json");
        let args = json!({"action":"resolve","recipe":path,"revision":graph["revision"],"ops":ops,"out":out});
        for (part, valid) in [("hand_pincer", false), ("hoof", true)] {
            let edits = json!([{"op":"swapTip","uid":"fore","tip":part}]);
            std::fs::write(&ops, edits.to_string()).unwrap();
            let result = call("rig", &args);
            assert_eq!(result["isError"], !valid, "{result}");
            assert_eq!(out.exists(), valid);
            if valid {
                let candidate: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
                assert_eq!(candidate["limbs"][0]["tip"]["part"], part);
                std::fs::remove_file(&out).unwrap();
            }
        }
        std::fs::remove_file(ops).unwrap();
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn new_defaults_to_the_same_blank_as_the_cli() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a.json"), dir.join("b.json"), dir.join("c.json"));
        let default = call("new", &json!({"out": a}));
        let explicit = call("new", &json!({"out": b, "template": "blank"}));
        assert_eq!(default["isError"], false);
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let cli = gb_tools::cmd::dispatch(&["new".into(), "--out".into(), c.display().to_string()]).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&c).unwrap());
        let text: Value = serde_json::from_str(default["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!((text["template"].clone(), text["defaulted"].clone()), (json!("blank"), json!(true)));
        assert_eq!(text["note"], cli["note"]);
        let text: Value = serde_json::from_str(explicit["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(text.get("defaulted").is_none());
        let removed_out = dir.join("removed_quad.json");
        let removed = call("new", &json!({"out": removed_out, "template": "quadruped"}));
        assert_eq!(removed["isError"], true, "{removed}");
        let err_text = removed["content"][0]["text"].as_str().unwrap();
        assert!(err_text.contains("new --template blank"), "{err_text}");
        assert!(!removed_out.exists(), "removed quadruped starter must not write output");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn argv_mapping() {
        assert_eq!(to_argv("preview",&json!({"glb":"a.glb","out":"v.html"})),["preview","a.glb","--out","v.html"]);
        assert_eq!(to_argv("anatomy",&json!({"action":"validate","recipe":"r","views":"top"})),["anatomy","validate","r","--views","top"]);
        assert_eq!(to_argv("reference",&json!({"action":"measure","spec":"m"})),["reference","measure","--spec","m"]);
        assert_eq!(to_argv("reference",&json!({"action":"lock","manifest":"m.json","recipe":"r.json","out":"l.json"})),["reference","lock","m.json","--recipe","r.json","--out","l.json"]);
        assert_eq!(to_argv("reference",&json!({"action":"compare","recipe":"r.json","lock":"l.json","out":"d"})),["reference","compare","r.json","--lock","l.json","--out","d"]);
        assert_eq!(to_argv("rig",&json!({"action":"edit","recipe":"r","mode":"pivot","mirror":true,"delta":"0,0,1"})),["rig","edit","r","--mode","pivot","--mirror","--delta","0,0,1"]);
        assert_eq!(to_argv("rig",&json!({"action":"optimize","recipe":"r","preserve_shape":true})),["rig","optimize","r","--preserve-shape"]);
        assert_eq!(to_argv("preset",&json!({"action":"derive","kind":"clip","id":"spin","recipe":"r"})),["preset","derive","clip","spin","--recipe","r"]);
        assert_eq!(to_argv("preset",&json!({"action":"apply","preset":"p","recipe":"r","out":"o"})),["preset","apply","r","p","--out","o"]);
        assert_eq!(to_argv("preset",&json!({"action":"update","recipe":"r","uid":"horn","out":"o"})),["preset","update","r","--uid","horn","--out","o"]);
        assert_eq!(to_argv("preset",&json!({"action":"apply","preset":"p","recipe":"r","inputs":{"length":0.1}})),["preset","apply","r","p","--inputs","{\"length\":0.1}"]);
        assert_eq!(to_argv("reference",&json!({"action":"promote","name":"v1","dir":"out"})),["reference","promote","v1","--dir","out"]);
        assert_eq!(to_argv("inspect",&json!({"recipe":"r","out":"o"})),["inspect","r","--out","o"]);
        assert_eq!(to_argv("study",&json!({"recipe":"r","spec":"s","out":"o","draft":true})),["study","r","--spec","s","--out","o","--draft"]);
        assert_eq!(to_argv("optimize",&json!({"recipe":"r","spec":"s","out":"o"})),["optimize","r","--spec","s","--out","o"]);
        assert_eq!(to_argv("surface", &json!({"recipe": "r.json", "x": 0, "y": 1.5, "z": -0.2})), ["surface", "r.json", "0", "1.5", "-0.2"]);
        assert_eq!(to_argv("kept", &json!({"recipe": "r.json", "deliver": "out", "no_video": true})), ["kept", "r.json", "--deliver", "out", "--no-video"]);
        assert_eq!(to_argv("build", &json!({"recipe": "r", "out": "o", "no_anim": true, "dense": false})), ["build", "r", "--out", "o", "--no-anim"]);
    }
    #[test]
    fn a_file_or_a_part_comes_before_the_options() {
        assert_eq!(to_argv("import", &json!({"file": "a.obj", "out": "s.json", "keep": true})), ["import", "a.obj", "--out", "s.json", "--keep"]);
        assert_eq!(to_argv("mount", &json!({"recipe": "r.json", "parts": "a,b", "out": "d"})), ["mount", "review", "r.json", "a,b", "--out", "d"]);
        assert_eq!(to_argv("motion", &json!({"action": "deform", "glb": "a.glb", "diagnose": "d", "recipe": "r.json"})), ["motion", "deform", "a.glb", "--diagnose", "d", "--recipe", "r.json"]);
        assert_eq!(to_argv("motion", &json!({"action": "audit", "glb": "a.glb"})), ["motion", "audit", "a.glb"]);
    }
    #[test]
    fn a_touch_measures_the_file_and_takes_what_is_meant_from_the_recipe() {
        let argv = |a: Value| to_argv("motion", &a);
        assert_eq!(argv(json!({"action": "touch", "glb": "a.glb", "recipe": "r.json"})), ["motion", "touch", "a.glb", "--recipe", "r.json"]);
        assert_eq!(argv(json!({"action": "touch", "recipe": "r.json", "between": ["a,b", "c,d"]})), ["motion", "touch", "r.json", "--between", "a,b", "--between", "c,d"]);
        assert_eq!(argv(json!({"action": "clear", "recipe": "r.json", "clip": "walk", "between": ["a,b"], "most": 10})), ["motion", "clear", "r.json", "--clip", "walk", "--between", "a,b", "--most", "10"]);
        assert_eq!(argv(json!({"action": "mend", "recipe": "r.json", "clip": "fold", "bone": "hind_1_L"})), ["motion", "mend", "r.json", "--clip", "fold", "--bone", "hind_1_L"]);
        assert_eq!(argv(json!({"action": "mend", "recipe": "r.json", "bone": "hind_0_L", "clip": "fold", "form": true})), ["motion", "mend", "r.json", "--bone", "hind_0_L", "--clip", "fold", "--form"]);
        for action in ["plan", "list"] { assert_eq!(argv(json!({"action": action, "recipe": "r.json"})), ["motion", action, "r.json"]); }
    }
    #[test]
    fn base64() { assert_eq!(b64(b"Man"), "TWFu"); assert_eq!(b64(b"Ma"), "TWE="); assert_eq!(b64(b"M"), "TQ=="); }
}
