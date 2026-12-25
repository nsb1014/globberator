//! MCP server over stdio (JSON-RPC 2.0, one message per line). Tools mirror
//! the CLI commands; results are JSON text, and renders attach their contact
//! sheet as an image so the agent sees it directly.
use gb_tools::preview::b64;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOL: &str = "2025-06-18";

fn s(desc: &str) -> Value { json!({"type": "string", "description": desc}) }
fn n(desc: &str) -> Value { json!({"type": "number", "description": desc}) }
fn b(desc: &str) -> Value { json!({"type": "boolean", "description": desc}) }
fn arr(desc: &str) -> Value { json!({"type": "array", "items": {"type": "string"}, "description": desc}) }

fn tool(name: &str, desc: &str, props: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": desc, "inputSchema": {"type": "object", "properties": props, "required": required}})
}

pub fn tools() -> Vec<Value> {
    vec![
        tool("guide", "How to do one thing: building, rigging, animating, reviewing. No topic lists the pages. A warning's guide field is a topic.", json!({"topic": s("a page such as rows, a section such as skeleton#constraints, or words to find")}), &[]),
        tool("rig", "Fit a starting skeleton to reference landmarks or refine a rest rig. Inspect shows skeleton, joint limits, clay, weights and articulation. Pose exercises custom rotations. Reach poses hinge limits and solves bounded IK targets on the joint limits. Mass says what each bone's part of the body weighs, where its centre is and how hard the weight below each joint turns it. Optimize searches weights and pivots while preserving shape.", json!({
            "action":s("resolve | inspect | fit | edit | pose | reach | mass | optimize"), "ops":s("topology or joint edit array JSON path for revision-bound resolve"), "limb":s("limb UID for resolve"), "tip":s("replacement tip ID"), "revision":s("revision from rig resolve"), "recipe":s("recipe path"),
            "out":s("output directory, or fresh recipe file for edit"), "joints":s("comma-separated bone names"),
            "top":n("inspect joint count"), "mode":s("construct or pivot for edit"), "bone":s("exact bone name for edit"),
            "delta":s("x,y,z in recipe units for edit"), "mirror":b("edit a paired limb symmetrically"),
            "spec":s("fit, pose or reach JSON path"), "columns":n("mass: columns across the longest side, 20 to 1000 (240). More measure thin parts better"), "rounds":n("optimization rounds, 1 to 4"), "preserve_shape":b("always enabled for rig optimization")
        }), &["action","recipe"]),
        tool("anatomy", "Validate pinned proportions, landmark positions and silhouette profiles.", json!({"action":s("validate"),"recipe":s("recipe path"),"views":s("optional comma-separated profiles")}), &["action","recipe"]),
        tool("reference", "Measure PNG landmarks and silhouettes; render known orthographic references; lock a reference manifest's calibration; compare a recipe or GLB with the locked views (masks, contours, landmarks, regions, gaps, findings, held-out regressions); propose bounded control changes; list, promote or use project standards.", json!({"action":s("list | promote | use | measure | render | lock | compare | propose"),"spec":s("measurement JSON (measure) or search spec (propose)"),"name":s("standard name, or none for use"),"dir":s("delivery to promote: the folder kept wrote with deliver"),"project":s("project directory"),
            "recipe":s("recipe path (render, compare, propose; lock resolves anchors on it)"),"manifest":s("reference manifest (lock)"),"glb":s("GLB instead of a recipe"),"lod":n("GLB LOD"),"voxel":n("cell size of the clay (render, compare, propose)"),"view":s("side | front | top (render)"),"scale":n("pixels per unit (render)"),"id":s("source id (render)"),"pad":n("pixels around the silhouette (render)"),
            "lock":s("lock file (compare, propose)"),"out":s("output dir, or the lock file for lock"),"against":s("earlier comparison.json (compare)"),"rounds":n("search rounds (propose)")}), &["action"]),
        tool("preset", "Derive an editable local preset, apply one to a new recipe, or bring copies up to date with it: status says which are behind, update previews the changes and writes them with out. For a component: sample builds a recipe with each input low, middle and high and writes a preset that says which values work; search finds one by words, a socket or a value it must fit.", json!({"action":s("list | derive | apply | status | update | sample | search"),"kind":s("local-part | limb | clip | component"),"id":s("UID, clip name or root joint"),"recipe":s("source recipe"),"preset":s("apply, sample: preset path"),"term":s("search: words in the name, summary, function or inputs"),"socket":s("search: only those that give this socket"),"fits":s("search: only those tested at NAME=VALUE"),"lods":s("sample: triangle counts, 4000,1600,700"),"renders":s("sample: folder for one sheet of pictures per sample"),"views":s("sample: views in those sheets, side,top"),"inputs":json!({"type":"object","description":"values for the preset's inputs, for apply"}),"replace":json!({"type":"boolean","description":"derive: improve the existing preset"}),"summary":s("derive: what is shared, and for which models"),"uid":s("destination name or target limb"),"project":s("project directory"),"out":s("new file path")}), &["action"]),
        tool("inspect", "Render selected clipping frames with affected regions highlighted.", json!({"recipe":s("recipe path"),"out":s("directory"),"clips":s("clip names separated by commas"),"top":n("maximum events"),"glb":s("inspect exported support and motion"),"video":b("render normal speed playback")}), &["recipe","out"]),
        tool("study", "Preview skeleton motion, trajectories and projected angles against optional observations.", json!({"recipe":s("recipe path"),"spec":s("study JSON path"),"out":s("directory"),"draft":b("use layout without meshing, with approximate grounding and pivots")}), &["recipe","spec","out"]),
        tool("optimize", "Search bounded recipe variables against quality objectives. Review candidate.json and optimization.json.", json!({"recipe":s("recipe path"),"spec":s("optimization specification file"),"out":s("directory")}), &["recipe","spec","out"]),
        tool("preview", "Write a self-contained offline HTML viewer for a GLB.", json!({"glb":s("input GLB path"), "out":s("new HTML path")}), &["glb","out"]),
        tool("new", "Start a new recipe. Choose anatomy from the brief and check the silhouette before detailing.", json!({"out": s("recipe path to write"), "name": s("creature name"), "template": s("blank (default and only starter: two-station trunk, bones pelvis and chest, no limbs, parts or clips)")}), &["out"]),
        tool("describe", "Describe a recipe (uids, mounts, bones), a built-in generator, the generator list, the weight-painting format (skin), or (motion) the animator's view of a recipe: clips it can play, gait numbers, limb roles and stances, dynamics chains.", json!({"recipe": s("recipe path"), "part": s("generator id"), "generators": b("list generators"), "skin": b("the skin.paint weight-painting format"), "examples": b("smallest runnable chain, primitive and mount examples for a fresh blank"), "motion": s("recipe path for the motion view")}), &[]),
        tool("motion", "list: the clips this recipe can bake, generated or its own, and what the others need. plan: explain clip dispatch and unused inputs before baking. touch: which parts touch or go into each other in a clip, when, how deep, where on each, and what a turn of each joint between them does. touch reads a GLB, or a recipe without building it; with neither between nor like it looks for every pair that overlaps or that the recipe says something of. clear: turn joints of one clip a little so that parts no longer go into each other, within limits and with planted feet and holds kept; writes a copy of the recipe, or says what stands in the way. mend: work out an editable shape for skin that a pose spoils, either round a joint that bends far (bone) or where two parts press (between); writes a copy of the recipe, or says why no shape will do. audit: slipping feet, joints past their limits and skin under the ground in a GLB. deform: how far each bone's skin stretches in a GLB, or with diagnose the worst place, with pictures and what to edit.", json!({"action":s("list|plan|touch|clear|mend|audit|deform"),"recipe":s("recipe path (with glb: says which touches are meant)"),"glb":s("touch, audit, deform: measure this GLB"),"between":arr("touch, clear, mend (one pair): pairs of parts, each A,B; bone:NAME is the skin a bone moves, and + joins several"),"clips":s("comma-separated clip names"),"clip":s("clear, mend: the clip"),"bone":s("mend: the joint whose bend spoils the skin"),"shapes":n("mend: at most this many shapes (3)"),"form":b("mend with bone: only give what shows of a shoulder or hip the form it was built with, crease aside"),"id":s("clear, mend: what to call the result; a second run replaces its own"),"joints":s("clear: only these may turn, BONE[.xyz][=DEG][*COST],...; BONE.glide[=UNITS] is the root of a limb in rig.glides"),"keep":s("clear: bones that may not turn, a,b"),"most":n("clear: the most each joint may turn, degrees (25)"),"gap":n("clear: room to leave, recipe units"),"ease":n("clear: seconds before and after the overlap to change over (0.3)"),"ends":s("clear: keep|free, the first and last pose"),"from":n("touch, clear, mend: start, s"),"to":n("touch, clear, mend: end, s"),"lod":s("touch: a detail level of the GLB, or all. deform with diagnose: a level"),"out":s("touch, clear, mend: folder for the report and a picture of the worst; clear and mend also put the changed recipe there. audit, deform: file for the report"),"video":b("touch, clear: with out, also a film with the skeleton beside it"),"like":s("touch: an earlier touch.json to measure again. deform: an earlier diagnosis.json"),"bones":s("deform: only these bones, a,b"),"against":s("deform: an earlier GLB, to list changed weights"),"diagnose":s("deform: folder for the worst place, with pictures"),"tolerance":n("touch: metres that count as touching"),"seat":n("touch: metres along the skin from a join that its seat goes (as wide as the join)"),"voxel":n("touch, clear, mend: clay size to work on when it is a recipe"),"strict":b("plan: fail on unused clip inputs")}), &["action"]),
        tool("surface", "Spine mount (u, bind, theta, depth) and nearest clay for a recipe-space point.", json!({"recipe": s("recipe path"), "x": n("x"), "y": n("y"), "z": n("z")}), &["recipe", "x", "y", "z"]),
        tool("attach", "Mount a shape (part or limb JSON file) on the spine, a part, or a limb tip.", json!({"recipe": s("recipe path"), "shape": s("shape JSON path"), "out": s("output recipe path"), "uid": s("uid"), "u": n("arc fraction 0..1"), "theta": n("degrees"), "depth": n("fraction of radius"), "bind": s("A,B,T"), "on": s("host part uid"), "on_limb": s("limb uid for a tip"), "socket": s("socket on the body or on an authored joint")}), &["recipe", "shape", "out"]),
        tool("import", "Turn a GLB or OBJ model into a shape for attach: geometry only, fused into the clay, or kept as it is.", json!({"file": s("GLB or OBJ path"), "out": s("shape JSON path to write"), "uid": s("what to call it"), "size": n("longest side, recipe units"), "node": s("one mesh of a file with several"), "keep": b("keep its own surface instead of fusing it")}), &["file", "out"]),
        tool("sculpt", "list: each sculpt op as resolved, with its frame and box. preview: shows each op's surface before and after, its mask and how far the skin moved.", json!({"action": s("list | preview"), "recipe": s("recipe path"), "out": s("preview: folder"), "op": s("preview: only this op ID"), "voxel": n("clay size"), "size": s("WxH per image")}), &["action", "recipe"]),
        tool("mount", "See how parts sit in their host: how much is sunk in and how deep, which way the tip points, and a cut through the seat.", json!({"recipe": s("recipe path"), "parts": s("part UIDs, a,b"), "out": s("folder"), "plane": s("where to cut, such as x=0.0"), "voxel": n("clay size")}), &["recipe", "parts", "out"]),
        tool("apply", "Edit a recipe with set/scale/add/remove/rename ops (JSON file of ops).", json!({"recipe": s("recipe path"), "ops": s("ops JSON path"), "out": s("output recipe path")}), &["recipe", "ops", "out"]),
        tool("build", "Build the game GLB (LODs, baked textures, clips, sockets, collision) and sidecar.", json!({"recipe": s("recipe path"), "out": s("output dir"), "no_anim": b("static"), "clips": s("a,b"), "root_motion": b("root motion"), "dense": b("dense clay, no LODs"), "texture": n("texture size"), "textures": b("also write the textures as PNG files"), "lods": s("20000,8000,3000"), "name": s("file name, in place of the recipe's"), "voxel": n("clay size"), "smoothing": n("rounds of smoothing on the clay"), "sculpt": s("bounded | dense | off"), "check": b("also run the hard gates")}), &["recipe", "out"]),
        tool("check", "Build, then run the hard gates (valid GLB, clips loop, feet planted, no detached/missing geometry, and any proportions the recipe requires) and report flags (range of motion, clipping, rest-pose fusion) and diagnostics. With glb instead of recipe, checks a file from any tool and lists what it had to skip.", json!({"recipe": s("recipe path"), "glb": s("check this GLB on its own instead of a recipe: every check that needs only the file"), "clips": s("a,b: with a recipe, the clips to build; with glb, the clips it must hold"), "only": s("a,b: run only these checks; list names them. pass is null until all have run"), "list": b("run nothing: the checks, or with a recipe which already have a result for this version"), "fresh": b("run again what already has a result"), "out": s("output dir"), "texture": n("texture size"), "against": s("folder or report of an earlier check: return only what changed since"), "references": s("reference lock: the exported GLB's declared design checks as the reference gate")}), &[]),
        tool("rom", "Range-of-motion sweep: every joint bent, side-bent and twisted alone on the skin as built, within its limits (articulation or bendLimits) or default ranges. Reports volume change and folded surface per pose, flags, and shows a strip per named (or worst) joint.", json!({"recipe": s("recipe path"), "out": s("output dir"), "joints": s("bone names, comma-separated"), "top": n("strips for the N worst joints (default 8)"), "voxel": n("clay voxel size")}), &["recipe", "out"]),
        tool("try", "Draw an edit with no checks; saves a numbered recipe and sheet and shows the sheet. Draws only the edited version unless compare or against is set.", json!({"recipe": s("recipe path"), "ops": s("OPS.json path"), "compare": b("also draw the version before the edit, above it"), "against": s("recipe path to draw above it"), "views": s("side,three_quarter,head,part:UID"), "clip": s("clip name"), "paths": s("leg,head: with clip, one picture of the whole clip, with the path each limb, part or bone takes and ghosts at equal times. NAME:top, :side or :front follows a marker held off the point, which shows a turn"), "hold_still": s("with paths: a bone everything is drawn relative to, e.g. chest"), "clock": b("with clip and compare or against: match frames by seconds, not by fraction of the clip"), "frames": n("frames"), "fine": b("normal clay instead of coarse"), "voxel": n("clay size"), "size": s("WxH per image"), "out": s("folder for tries")}), &["recipe"]),
        tool("keep", "Fix this version of a recipe under an ID, then export and check that copy in the background. Edits made meanwhile are unchecked until they are kept too. Read the result with kept.", json!({"recipe": s("recipe path"), "note": s("what changed and why"), "wait": b("return when the check ends"), "out": s("folder for kept versions"), "texture": n("texture size"), "lods": s("20000,8000,3000"), "clips": s("a,b"), "no_anim": b("static"), "references": s("reference manifest or lock: compare this version, and every one kept after it, with those views; none stops that"), "standard": s("project standard to draw beside it, or none; default the active one"), "project": s("project directory")}), &["recipe"]),
        tool("kept", "Kept versions: pending, passed or failed, with what changed since the last good one, and whether the live recipe is one of them. Can reject a version, put its exact recipe back, or deliver a finished one: the checked files copied into a new folder, with each clip on video at its real speed and a list of the files. Accepting a failed check is the user's decision and is only in the CLI.", json!({"recipe": s("recipe path"), "id": s("version, e.g. 0002"), "wait": b("return when the check ends"), "reject": b("reject this version"), "restore": b("put this version's exact recipe back"), "deliver": s("new folder for the files of the version named by id, or of the live recipe"), "brief": s("with deliver: the brief, for the list"), "seconds": n("with deliver: seconds per clip"), "view": s("with deliver: view of the video"), "no_video": b("with deliver: leave the video out"), "note": s("why"), "out": s("folder for kept versions")}), &["recipe"]),
        tool("render", "Render review views (or clip frames) of a recipe or GLB; returns files and shows the contact sheet.", json!({"recipe": s("recipe path"), "glb": s("GLB path instead of recipe"), "lod": n("LOD index"), "out": s("output dir"), "views": s("side,front,three_quarter,top,rear,head,paw,paw_side,low_side"), "clip": s("clip name"), "frames": n("frames"), "bone": s("weight heat map of a bone"), "wire": b("wireframe overlay"), "voxel": n("clay size"), "size": s("WxH")}), &["out"]),
        tool("video", "Record clips to MP4 (needs ffmpeg).", json!({"recipe": s("recipe path"), "glb": s("GLB path"), "out": s("mp4 path"), "clips": s("a,b"), "view": s("view"), "seconds": n("seconds per clip"), "fps": n("fps"), "no_label": b("leave out the clip names"), "size": s("WxH"), "lod": n("detail level of a GLB"), "voxel": n("cell size of the clay")}), &["out"]),
    ]
}

fn flag(argv: &mut Vec<String>, k: &str, v: &Value) {
    match v {
        Value::Bool(true) => argv.push(format!("--{k}")),
        Value::Object(_) => { argv.push(format!("--{k}")); argv.push(v.to_string()); }
        Value::Bool(false) | Value::Null => {}
        Value::String(s) => { argv.push(format!("--{k}")); argv.push(s.clone()); }
        Value::Number(x) => { argv.push(format!("--{k}")); argv.push(x.to_string()); }
        Value::Array(a) => for x in a { flag(argv, k, x) },
    }
}

/// MCP arguments → CLI argv.
pub fn to_argv(name: &str, args: &Value) -> Vec<String> {
    let g = |k: &str| args.get(k).and_then(Value::as_str).map(String::from);
    let mut argv = vec![name.to_string()];
    let mut used: Vec<&str> = vec![];
    match name {
        "preview" => { argv.push(g("glb").unwrap_or_default()); used.push("glb"); }
        "reference" => {
            let action = g("action").unwrap_or_default();
            argv.push(action.clone());
            if let Some(n) = g("name") { argv.push(n); }
            match action.as_str() {
                "lock" => { argv.push(g("manifest").unwrap_or_default()); used.push("manifest"); }
                "render" | "compare" | "propose" => if let Some(r) = g("recipe") { argv.push(r); used.push("recipe"); },
                _ => {}
            }
            used.extend(["action","name"]);
        }
        "preset" => {
            let action=g("action").unwrap_or_default();
            let fields=match action.as_str() { "derive" => vec!["kind","id"], "status" | "update" => vec!["recipe"], "search" => vec!["term"], _ => vec!["recipe","preset"] };
            argv.push(action);
            if argv[1]!="list" { for field in fields { argv.push(g(field).unwrap_or_default()); used.push(field); } }
            used.push("action");
        }
        "describe" | "build" | "check" | "render" | "video" | "rom" | "inspect" | "study" | "optimize" | "keep" | "kept" => { if let Some(r) = g("recipe") { argv.push(r); } used.push("recipe"); if matches!(name, "keep" | "kept") { used.extend(["override", "check"]); } }
        "try" => { for k in ["recipe", "ops"] { if let Some(p) = g(k) { argv.push(p); } } used.extend(["recipe", "ops", "watch"]); } // watch never returns
        "surface" => { argv.push(g("recipe").unwrap_or_default()); for k in ["x", "y", "z"] { argv.push(args.get(k).map(|v| v.to_string()).unwrap_or_default()); } used.extend(["recipe", "x", "y", "z"]); }
        "attach" => { argv.push(g("recipe").unwrap_or_default()); argv.push(g("shape").unwrap_or_default()); used.extend(["recipe", "shape"]); }
        "apply" => { argv.push(g("recipe").unwrap_or_default()); argv.push(g("ops").unwrap_or_default()); used.extend(["recipe", "ops"]); }
        "import" => { argv.push(g("file").unwrap_or_default()); used.push("file"); }
        "mount" => { argv.extend(["review".into(), g("recipe").unwrap_or_default(), g("parts").unwrap_or_default()]); used.extend(["recipe", "parts"]); }
        "motion" if ["touch", "audit", "deform"].iter().any(|m| args["action"] == *m) => {
            // The file is what is measured, and then the recipe only says what is meant.
            argv.extend([g("action").unwrap(), g("glb").or(g("recipe")).unwrap_or_default()]);
            used.push("action");
            used.push(if g("glb").is_some() { "glb" } else { "recipe" });
        }
        "rig" | "anatomy" | "motion" | "sculpt" => { argv.push(g("action").unwrap_or_default()); argv.push(g("recipe").unwrap_or_default()); used.extend(["action", "recipe"]); }
        _ => {}
    }
    if let Some(o) = args.as_object() {
        for (k, v) in o {
            if used.contains(&k.as_str()) { continue; }
            flag(&mut argv, &k.replace('_', "-"), v);
        }
    }
    argv
}

fn call(name: &str, args: &Value) -> Value {
    if name == "guide" {
        return match gb_tools::guide::guide(args["topic"].as_str()) {
            Ok(page) => json!({"content": [{"type": "text", "text": page}], "isError": false}),
            Err(e) => json!({"content": [{"type": "text", "text": crate::error_json(&e).to_string()}], "isError": true}),
        };
    }
    let argv = to_argv(name, args);
    match gb_tools::cmd::dispatch(&argv) {
        Ok(v) => {
            let mut content = vec![json!({"type": "text", "text": gb_tools::jsfmt::pretty(&v)})];
            // Show the contact sheet, and what a kept version was compared with, so the agent looks at them.
            let sheet = v["contactSheet"].as_str().or(v["files"]["sheet"].as_str().filter(|_| v["sheet"].is_null()));
            let compared = ["comparisonSheet", "standard"].map(|k| v["files"][k].as_str());
            let rig_sheets = ["sheet", "claySheet", "weightSheet", "articulationSheet"].map(|key| v[key].as_str());
            for p in [sheet].into_iter().chain(compared).chain(rig_sheets).flatten() {
                if let Ok(bytes) = std::fs::read(p) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // Range-of-motion strips (rom): the first four, worst first.
            for p in v.get("strips").and_then(Value::as_array).into_iter().flatten().take(4).filter_map(Value::as_str) {
                if let Ok(bytes) = std::fs::read(p) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // A close-up of each sculpt op, and the cut through a seat.
            for p in v["ops"].as_array().into_iter().flatten().take(4).filter_map(|op| op["sheet"].as_str()).chain(v["section"]["image"].as_str()) {
                if let Ok(bytes) = std::fs::read(p) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
            }
            // One sheet for each sample of a component's inputs.
            for p in v["samples"].as_array().into_iter().flatten().filter_map(|row| row["renders"].as_str()).take(6) {
                if let Ok(bytes) = std::fs::read(p) { content.push(json!({"type": "image", "data": b64(&bytes), "mimeType": "image/png"})); }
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
            "instructions": "Neutral-clay creature builder for game assets. Call guide with topic start for the loop, and guide with no topic for a page on each task. In short: new -> try (look at the sheet, edit, repeat until nothing you can improve matters to the brief) -> keep (runs every check on that version) -> deliver the file keep exported. Edit again and you check again. Checks find broken files; they do not show that the creature fits the brief or looks good.",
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
    /// What the guides teach works over MCP too.
    #[test]
    fn every_command_in_the_help_has_a_tool() {
        let tools = tools();
        for line in gb_tools::cmd::USAGE.lines().filter(|l| l.starts_with("  ") && l[2..].starts_with(char::is_alphabetic)) {
            let command = line.split_whitespace().next().unwrap();
            assert!(command == "mcp" || tools.iter().any(|t| t["name"] == command), "no tool for {line:?}");
        }
    }
    /// An option in the help is an argument of the tool, but for those that are the user's or never return.
    #[test]
    fn every_option_in_the_help_is_an_argument() {
        let tools = tools();
        let theirs = ["--watch", "--override"];
        let mut command = "";
        let mut missing = vec![];
        for line in gb_tools::cmd::USAGE.lines() {
            if line.starts_with("  ") && line[2..].starts_with(char::is_alphabetic) { command = line.split_whitespace().next().unwrap(); }
            // Playback samples are for the engine's own tests.
            if line.trim_start().starts_with("motion samples") { command = ""; }
            // Past this column the help describes, and may name another command's option.
            let options = if line.starts_with(&" ".repeat(30)) { "" } else { line };
            let Some(tool) = tools.iter().find(|t| t["name"] == command) else { continue };
            for word in options.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| w.len() > 2 && w.starts_with("--") && !theirs.contains(w)) {
                if tool["inputSchema"]["properties"].get(word[2..].replace('-', "_")).is_none() { missing.push(format!("{command} {word}")); }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }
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
