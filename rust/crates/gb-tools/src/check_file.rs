//! `check --glb`: every check that needs only a GLB, for files with no recipe,
//! such as one edited in Blender or made by another tool.
//!
//! A gate fails only on what the file itself promises. Our exports say which
//! clips loop, which stand on the ground and how coarse the clay was. Where a
//! file does not say, the same measurement becomes a finding to look at.
use crate::import::{harmless, list, worlds};
use anyhow::{bail, ensure, Context, Result};
use gb_gltf::Glb;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// What `check` also does with a recipe, and why the file is not enough.
const NEEDS_RECIPE: [(&str, &str); 7] = [
    ("deterministic build", "there is nothing to rebuild"),
    ("required proportions", "the recipe declares them"),
    ("missing limbs and parts", "the recipe lists what should be there"),
    ("range of motion", "it bends the joints of a fresh build"),
    ("clipping between body parts", "it needs to know which part each surface belongs to"),
    ("overlap in the rest pose", "it needs to know which part each surface belongs to"),
    ("stretch and pinch flags", "they allow for deformation the recipe declares; `motion deform FILE` measures stretch from the file"),
];

/// Refuse what the reader would get wrong, and any reference to something the
/// file does not hold, before anything is measured.
fn readable(g: &Glb) -> Result<()> {
    let doc = &g.json;
    if let Some(x) = list(doc, "extensionsRequired").iter().filter_map(Value::as_str).find(|x| !harmless(x)) {
        bail!("the file needs {x}, which the checks cannot read; export it without compression or extensions");
    }
    let index = |v: &Value, of: &str| -> Result<usize> {
        v.as_u64().map(|i| i as usize).filter(|&i| i < list(doc, of).len()).with_context(|| format!("the file points to {of} entry {v}, which it does not have"))
    };
    let count = |v: &Value| -> Result<usize> { Ok(doc["accessors"][index(v, "accessors")?]["count"].as_u64().unwrap_or(0) as usize) };
    let nodes = list(doc, "nodes");
    for n in nodes {
        for c in list(n, "children") { index(c, "nodes")?; }
        if n.get("mesh").is_some() { index(&n["mesh"], "meshes")?; }
        let name = n["name"].as_str().unwrap_or("a mesh");
        if n["extensions"].get("EXT_mesh_gpu_instancing").is_some() { bail!("{name} is drawn many times with EXT_mesh_gpu_instancing, which the checks cannot read; export real copies"); }
        let joints = match n.get("skin") { Some(s) => list(&doc["skins"][index(s, "skins")?], "joints").len(), None => 0 };
        for p in list(&doc["meshes"][n["mesh"].as_u64().unwrap_or(u64::MAX) as usize], "primitives") {
            ensure!(p["mode"].as_u64().unwrap_or(4) == 4, "{name} holds points, lines or triangle strips; export plain triangles");
            let a = &p["attributes"];
            ensure!(a.get("JOINTS_1").is_none(), "{name} has more than four bone weights per vertex; limit weights to four and export again");
            let vertices = count(&a["POSITION"])?;
            if let Some(i) = p.get("indices") {
                index(i, "accessors")?;
                ensure!(g.read(i.as_u64().unwrap() as usize)?.0.iter().all(|&i| (i as usize) < vertices), "{name}: a triangle names a missing vertex");
            }
            for t in list(p, "targets") {
                for (k, v) in t.as_object().into_iter().flatten().filter(|(k, _)| ["POSITION", "NORMAL", "TANGENT"].contains(&k.as_str())) {
                    ensure!(count(v)? == vertices, "{name}: a morph target's {k} does not match its vertices");
                }
            }
            for k in ["NORMAL", "TANGENT", "JOINTS_0", "WEIGHTS_0"] {
                if a.get(k).is_some() { ensure!(count(&a[k])? == vertices, "{name}: {k} does not match its vertices"); }
            }
            if n.get("skin").is_some() {
                ensure!(a.get("JOINTS_0").is_some() && a.get("WEIGHTS_0").is_some(), "{name} has a skeleton but no skin weights");
                ensure!(g.read(a["JOINTS_0"].as_u64().unwrap() as usize)?.0.iter().all(|&j| (j as usize) < joints), "{name}: a vertex names a missing joint");
            }
        }
    }
    for s in list(doc, "skins") {
        for j in list(s, "joints") { index(j, "nodes")?; }
        if let Some(m) = s.get("inverseBindMatrices") { ensure!(count(m)? >= list(s, "joints").len(), "a skeleton has too few bind matrices"); }
    }
    ensure!(nodes.iter().any(|n| n.get("mesh").is_some()), "the file has no mesh to check");
    worlds(doc)?;
    Ok(())
}

/// Why a clip cannot be played by the checks, if it cannot.
fn unplayable(doc: &Value, clip: &Value) -> Option<String> {
    let (accessors, samplers) = (list(doc, "accessors"), list(clip, "samplers"));
    if list(clip, "channels").is_empty() { return Some("it moves nothing".into()); }
    for c in list(clip, "channels") {
        match c["target"]["path"].as_str() {
            Some("translation" | "rotation" | "scale") => {}
            Some("weights") => {
                let node = c["target"]["node"].as_u64().unwrap_or(u64::MAX) as usize;
                let targets = doc["nodes"][node]["mesh"].as_u64().map_or(0, |m| list(&doc["meshes"][m as usize]["primitives"][0], "targets").len());
                let s = c["sampler"].as_u64().and_then(|i| samplers.get(i as usize));
                let count = |k: &str| s.and_then(|s| s[k].as_u64()).and_then(|i| accessors.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0) as usize;
                let each = if s.is_some_and(|s| s["interpolation"] == "CUBICSPLINE") { 3 } else { 1 };
                if targets == 0 || count("input") == 0 || count("output") != count("input") * targets * each { return Some("it moves morph targets its mesh does not have".into()); }
                continue;
            }
            _ => return Some("it animates something other than bones".into()),
        }
        let node = c["target"]["node"].as_u64().map(|n| n as usize);
        if node.is_none_or(|n| n >= list(doc, "nodes").len()) { return Some("it moves a node the file does not have".into()); }
        if doc["nodes"][node.unwrap()].get("matrix").is_some() { return Some("it moves a node with a fixed matrix".into()); }
        let Some(s) = c["sampler"].as_u64().and_then(|i| samplers.get(i as usize)) else { return Some("a track has no keys".into()) };
        let count = |k: &str| s[k].as_u64().and_then(|i| accessors.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0);
        let each = if s["interpolation"] == "CUBICSPLINE" { 3 } else { 1 };
        if count("input") == 0 || count("output") != count("input") * each { return Some("a track's keys and values do not match".into()); }
    }
    None
}

/// Give every mesh and clip its own name: findings and lookups go by name.
fn name_all(doc: &mut Value, notes: &mut Vec<Value>) {
    let mut seen = HashSet::new();
    for (i, a) in doc["animations"].as_array_mut().into_iter().flatten().enumerate() {
        let given = a["name"].as_str().unwrap_or("").to_string();
        let mut name = if given.is_empty() { format!("clip {}", i + 1) } else { given.clone() };
        while !seen.insert(name.clone()) { name = format!("{name} ({})", i + 1); }
        if name != given {
            let why = if given.is_empty() { "has no name".to_string() } else { format!("repeats the name {given}") };
            notes.push(json!({"kind": "clipName", "clip": name, "look": format!("clip {} {why}, so an engine cannot ask for it by name", i + 1)}));
            a["name"] = json!(name);
        }
    }
    for (i, n) in doc["nodes"].as_array_mut().into_iter().flatten().enumerate() {
        if n["name"].as_str().unwrap_or("").is_empty() { n["name"] = json!(format!("node {i}")); }
    }
}

/// What a clip leaves unsaid about whether it loops and stands on the ground.
/// Our own full record writes `grounded` only when it is false.
fn unsaid(clip: &Value) -> Vec<&'static str> {
    let meta = &clip["extras"]["globberator"];
    if meta["type"].is_string() && meta["loop"].is_boolean() { return vec![]; }
    ["loop", "grounded"].into_iter().filter(|k| !meta[*k].is_boolean()).collect()
}

/// The clips with only what they promise left to judge, or with only the rest.
fn judge(doc: &Value, promised: bool) -> Value {
    let mut doc = doc.clone();
    for c in doc["animations"].as_array_mut().into_iter().flatten() {
        let unsaid = unsaid(c);
        if !c["extras"].is_object() { c["extras"] = json!({}); }
        if !c["extras"]["globberator"].is_object() { c["extras"]["globberator"] = json!({}); }
        for k in ["loop", "grounded"] { if unsaid.contains(&k) == promised { c["extras"]["globberator"][k] = json!(false); } }
    }
    doc
}

/// The file with only the clips `keep` accepts.
fn with_clips(bytes: &[u8], doc: &Value, keep: impl Fn(&Value) -> bool) -> Result<GlbAsset> {
    let mut g = GlbAsset::load(bytes)?;
    g.glb.json = doc.clone();
    if let Some(a) = g.glb.json["animations"].as_array_mut() { a.retain(|c| keep(c)); }
    Ok(g)
}

/// Check a GLB on its own. `expected` names clips it must hold.
pub fn check(path: &Path, expected: &[String]) -> Result<Value> {
    let bytes = gb_core::file_access::read(path).with_context(|| path.display().to_string())?;
    let parsed = Glb::parse(&bytes)?;
    readable(&parsed)?;
    let mut findings = vec![];
    let mut doc = parsed.json;
    name_all(&mut doc, &mut findings);
    let name = |c: &Value| c["name"].as_str().unwrap_or("").to_string();
    let clips = list(&doc, "animations");
    let unplayed: Vec<Value> = clips.iter().filter_map(|c| Some(json!({"clip": c["name"], "why": unplayable(&doc, c)?}))).collect();
    let played = |c: &Value| !unplayed.iter().any(|u| u["clip"] == c["name"]);
    let declared = |c: &Value| unsaid(c).len() < 2;
    let promises = judge(&doc, true);
    let promised_names:HashSet<_>=clips.iter().filter(|c|played(c)&&declared(c)).filter_map(|c|c["name"].as_str()).collect();
    let is_promised=|c:&Value|c["name"].as_str().is_some_and(|n|promised_names.contains(n));

    // Clips that say whether they loop and stand on the ground are held to it.
    // Joint contracts apply to every playable clip, independent of the
    // optional loop/ground promises. Evaluate once before splitting the
    // physical checks into promised and advisory views.
    let mut promised = with_clips(&bytes, &doc, |c| played(c))?;
    // A clip that is there but cannot be played is reported below, not missing.
    let present: Vec<String> = clips.iter().map(name).collect();
    let (wanted, absent): (Vec<String>, Vec<String>) = expected.iter().cloned().partition(|n| present.contains(n));
    let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("file.glb").to_owned();
    let validation_name = crate::portable_name::names(&[file], "", 210).remove(0);
    let validation = crate::validate::validate_bytes(&bytes, &validation_name);
    let limits=(validation["errors"]==0).then(||crate::behavior::limits::measure(&promised,None,None));
    promised.glb.json=promises.clone();
    if let Some(a)=promised.glb.json["animations"].as_array_mut(){a.retain(is_promised);}
    let mut result = crate::gates::check_file_with_limits(&bytes, promised, &absent, &validation,limits.as_ref())?;
    let blocked: Vec<&String> = wanted.iter().filter(|n| unplayed.iter().any(|u| u["clip"] == json!(n))).collect();
    // An invalid file is judged on that alone, so it has no gate for clips.
    let fail = result["gates"].as_array_mut().into_iter().flatten().find(|g| g["gate"] == "clips exist and loop").map(|g| {
        g["detail"]["expected"] = json!(expected);
        if !blocked.is_empty() { g["pass"] = json!(false); g["detail"]["unplayable"] = json!(blocked); }
        !blocked.is_empty()
    });
    if fail == Some(true) { result["pass"] = json!(false); }

    if validation["errors"] == 0 {
        // The rest are measured the same way, but what they show may be intended.
        let loose: Vec<String> = clips.iter().filter(|c| played(c) && !unsaid(c).is_empty()).map(name).collect();
        let undeclared = with_clips(&bytes, &judge(&doc, false), |c|c["name"].as_str().is_some_and(|n|loose.iter().any(|l|l==n)))?;
        let measured = crate::gates::export_clip_gates_with_limits(&undeclared, &loose,limits.as_ref().unwrap())?;
        for n in &loose {
            for f in list(&measured["clips"][n], "failures") {
                // Already represented exactly once in the aggregate
                // clip gate, even for partly declared clips.
                if f["gate"]=="declared joint motion"{continue;}
                let look = match f["gate"].as_str() {
                    Some("loop closure") => format!("{n} does not end where it starts; that is a fault only if it should loop"),
                    Some("skin stays above the floor") => format!("{n} goes below the ground; that is a fault only if it should stand on it"),
                    _ => format!("{n}: {}", f["gate"].as_str().unwrap_or("could not be measured")),
                };
                findings.push(json!({"kind": f["gate"], "clip": n, "look": look, "detail": f["detail"]}));
            }
        }
        for g in list(&result, "gates").iter().filter(|g| g["detail"].get("judged").is_some()) {
            for l in list(&g["detail"], "lods").iter().filter(|l| !list(l, "detachedPieces").is_empty()) {
                findings.push(json!({"kind": "detachedPieces", "mesh": l["mesh"], "vertices": l["detachedPieces"], "pieces": l["detached"],
                    "look": format!("{} has {} pieces that do not touch its largest one{}", l["mesh"].as_str().unwrap_or(""), list(l, "detachedPieces").len(),
                        if list(l, "detached").is_empty() { String::new() } else { format!(": {}", list(l, "detached").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")) })}));
            }
        }
        // Slipping feet, travel applied twice and dips into the ground, with
        // the bone and time of each.
        let promised = with_clips(&bytes, &promises, is_promised)?;
        let audit = crate::motion_audit::audit(&promised, None, None, &Default::default())?;
        findings.extend(list(&audit, "findings").iter().cloned());
    }
    let undeclared: Vec<String> = clips.iter().filter(|c| !declared(c)).map(name).collect();
    let partly: Vec<Value> = clips.iter().filter(|c| unsaid(c).len() == 1).map(|c| json!({"clip": c["name"], "unsaid": unsaid(c)[0]})).collect();
    let mut skipped: Vec<Value> = NEEDS_RECIPE.iter().map(|(check, why)| json!({"check": check, "why": why})).collect();
    if result["jointLimitContract"]["status"]=="unmeasured"{skipped.push(json!({"check":"declared joint motion","why":"the file has no frozen actual joint contract"}));}
    if validation["errors"] != 0 { skipped.insert(0, json!({"check": "clips, ground contact and loose pieces", "why": "the file is not valid; fix the errors under validation first"})); }
    Ok(json!({
        "glb": path.display().to_string(), "pass": result["pass"], "gates": result["gates"], "findings": findings,
        "jointLimitContract":result["jointLimitContract"],
        "clips": present, "undeclaredClips": undeclared, "partlyDeclaredClips": partly, "unplayedClips": unplayed, "validation": validation,
        "skipped": skipped,
    }))
}
