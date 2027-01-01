//! `check --glb`: explicitly chosen checks that need only a GLB, without a recipe,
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
pub(crate) fn readable(g: &Glb) -> Result<()> {
    let doc = &g.json;
    if let Some(x) = list(doc, "extensionsRequired").iter().filter_map(Value::as_str).find(|x| !harmless(x)) {
        bail!("the file needs {x}, which the checks cannot read; export it without compression or extensions");
    }
    let index = |v: &Value, of: &str| -> Result<usize> {
        v.as_u64().map(|i| i as usize).filter(|&i| i < list(doc, of).len()).with_context(|| format!("the file points to {of} entry {v}, which it does not have"))
    };
    let nodes = list(doc,"nodes");
    // Policy peculiar to check: do not measure geometry the checks do not
    // understand. Actual accessor shape, range and joint validity are shared
    // with ordinary native playback (including the structured error case).
    for n in nodes {
        for c in list(n,"children"){index(c,"nodes")?;}
        if let Some(mi)=n.get("mesh"){index(mi,"meshes")?;}
        let name=n["name"].as_str().unwrap_or("a mesh");
        if n["extensions"].get("EXT_mesh_gpu_instancing").is_some(){bail!("{name} is drawn many times with EXT_mesh_gpu_instancing, which the checks cannot read; export real copies");}
        for p in list(&doc["meshes"][n["mesh"].as_u64().unwrap_or(u64::MAX) as usize],"primitives"){
            ensure!(p["mode"].as_u64().unwrap_or(4)==4,"{name} holds points, lines or triangle strips; export plain triangles");
            ensure!(p["attributes"].get("JOINTS_1").is_none(),"{name} has more than four bone weights per vertex; limit weights to four and export again");
            if let Some(v)=p.get("indices"){index(v,"accessors")?;}
            if n.get("skin").is_some(){ensure!(p["attributes"].get("JOINTS_0").is_some()&&p["attributes"].get("WEIGHTS_0").is_some(),"{name} has a skeleton but no skin weights");}
        }
    }
    ensure!(nodes.iter().any(|n| n.get("mesh").is_some()), "the file has no mesh to check");
    worlds(doc)?;
    Ok(())
}

/// Why a clip cannot be played by the checks, if it cannot.
pub(crate) fn unplayable(doc: &Value, clip: &Value) -> Option<String> {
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
                if targets == 0 || count("input") == 0 || count("input").checked_mul(targets).and_then(|v|v.checked_mul(each)) != Some(count("output")) { return Some("it moves morph targets its mesh does not have".into()); }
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
        if count("input") == 0 || count("input").checked_mul(each) != Some(count("output")) { return Some("a track's keys and values do not match".into()); }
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

/// Check a GLB on its own. `expected` names clips it must hold.
pub fn check(path: &Path, expected: &[String]) -> Result<Value> {
    check_selected(path,expected,&["clips","ground","pieces"])
}

/// The same GLB measurements, selected before opening the file. Validity and
/// read compatibility remain mandatory on any selected run.
pub(crate) fn check_selected(path: &Path, expected: &[String], only: &[&str]) -> Result<Value> {
    ensure!(!only.is_empty() && only.iter().all(|n|crate::checks::file_check(n)), "choose GLB checks clips, ground, pieces or all");
    let clips_requested = only.contains(&"clips");
    let ground_requested = only.contains(&"ground");
    let checks = |gates: &Value| -> Value {
        only.iter().map(|&name| {
            let gate = match name { "clips" => "clips exist and loop endpoints match", "ground" => "planted feet neither slide nor sink", _ => "no detached or missing geometry" };
            let status = list(gates,"gates").iter().find(|g|g["gate"]==gate).map_or("not run",|g|if g["pass"]==true{"passed"}else{"failed"});
            (name.to_owned(),json!({"result":status}))
        }).collect::<serde_json::Map<_,_>>().into()
    };
    let bytes = gb_core::asset_io::read(path, gb_core::asset_io::GLB_BYTES).with_context(|| path.display().to_string())?;
    let file=path.file_name().and_then(|x|x.to_str()).unwrap_or("file.glb").to_string();
    let validation_name=crate::portable_name::names(&[file],"",210).remove(0);
    let report_invalid=|e:anyhow::Error|->Result<Value>{
        if !e.is::<gb_gltf::ReadError>() {return Err(anyhow::anyhow!("{}: {e:#}",path.display()));}
        let mut validation=crate::validate::validate_bytes(&bytes,&validation_name);
        if validation["errors"]==0 {
            validation["errors"]=json!(1);
            validation["messages"].as_array_mut().unwrap().push(json!(format!("error STRUCTURE: {e}")));
        }
        let gate=crate::gates::unreadable_file(&bytes,expected,&validation,e)?;
        let mut skipped=vec![json!({"check":"clips, ground contact and loose pieces","why":"the file is not valid; fix the errors under validation first"})];
        skipped.extend(NEEDS_RECIPE.iter().map(|(check,why)|json!({"check":check,"why":why})));
        Ok(json!({"glb":path.display().to_string(),"pass":false,"requestedChecks":only,"checks":checks(&gate),"gates":gate["gates"],"findings":[],"jointLimitContract":gate["jointLimitContract"],
            "clips":[],"undeclaredClips":[],"partlyDeclaredClips":[],"unplayedClips":[],"validation":validation,"skipped":skipped,
            "coverage":"Exported file invalid; body overlap, stretch and further physical checks were not run."}))
    };
    let mut parsed=match Glb::parse(&bytes){Ok(g)=>g,Err(e)=>return report_invalid(e)};
    if let Err(e)=readable(&parsed){return report_invalid(e);}
    let mut findings = vec![];
    let mut doc=parsed.json.clone();
    name_all(&mut doc, &mut findings);
    if !clips_requested { findings.clear(); }
    let name = |c: &Value| c["name"].as_str().unwrap_or("").to_string();
    let clips = list(&doc, "animations");
    let unplayed: Vec<Value> = clips.iter().filter_map(|c| Some(json!({"clip": c["name"], "why": unplayable(&doc,c).or_else(||parsed.playback_clip(c).err().map(|e|e.to_string()))?}))).collect();
    let played = |c: &Value| !unplayed.iter().any(|u| u["clip"] == c["name"]);
    let declared = |c: &Value| unsaid(c).len() < 2;
    let promises = judge(&doc, true);
    let promised_names:HashSet<_>=clips.iter().filter(|c|played(c)&&declared(c)).filter_map(|c|c["name"].as_str()).collect();
    let is_promised=|c:&Value|c["name"].as_str().is_some_and(|n|promised_names.contains(n));

    // Clips that say whether they loop and stand on the ground are held to it.
    // Joint contracts apply to every playable clip, independent of the
    // optional loop/ground promises. Evaluate once before splitting the
    // physical checks into promised and advisory views.
    parsed.json=doc.clone();
    if let Some(a)=parsed.json["animations"].as_array_mut(){a.retain(|c|played(c));}
    let mut promised=match GlbAsset::from_glb(parsed){Ok(g)=>g,Err(e)=>return report_invalid(e)};
    // A clip that is there but cannot be played is reported below, not missing.
    let present: Vec<String> = clips.iter().map(name).collect();
    let (wanted, absent): (Vec<String>, Vec<String>) = expected.iter().cloned().partition(|n| present.contains(n));
    let validation = crate::validate::validate_bytes(&bytes, &validation_name);
    let limits=(clips_requested && validation["errors"]==0).then(||crate::behavior::limits::measure(&promised,None,None));
    promised.replace_clip_view(promises.clone());
    if let Some(a)=promised.glb.json["animations"].as_array_mut(){a.retain(is_promised);}
    let mut result = crate::gates::check_file_selected_with_limits(&bytes, &promised, &absent, &validation,limits.as_ref(),only)?;
    let blocked: Vec<&String> = wanted.iter().filter(|n| unplayed.iter().any(|u| u["clip"] == json!(n))).collect();
    // An invalid file is judged on that alone, so it has no gate for clips.
    let fail = result["gates"].as_array_mut().into_iter().flatten().find(|g| g["gate"] == "clips exist and loop endpoints match").map(|g| {
        g["detail"]["expected"] = json!(expected);
        if !blocked.is_empty() { g["pass"] = json!(false); g["detail"]["unplayable"] = json!(blocked); }
        !blocked.is_empty()
    });
    if fail == Some(true) { result["pass"] = json!(false); }

    if validation["errors"] == 0 {
        // The rest are measured the same way, but what they show may be intended.
        let loose: Vec<String> = clips.iter().filter(|c| played(c) && !unsaid(c).is_empty()).map(name).collect();
        promised.replace_clip_view(judge(&doc,false));
        if let Some(a)=promised.glb.json["animations"].as_array_mut(){a.retain(|c|c["name"].as_str().is_some_and(|n|loose.iter().any(|l|l==n)));}
        let measured = if clips_requested || ground_requested {
            crate::gates::export_clip_gates_selected(&promised, &loose,limits.as_ref().unwrap_or(&Value::Null),only)?
        } else { Value::Null };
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
                let mut finding=json!({"kind": f["gate"], "clip": n, "look": look, "detail": f["detail"]});
                if let Some(foot)=f.get("foot"){finding["foot"]=foot.clone();}
                findings.push(finding);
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
        promised.replace_clip_view(promises);
        if let Some(a)=promised.glb.json["animations"].as_array_mut(){a.retain(is_promised);}
        if ground_requested {
            let audit = crate::motion_audit::audit(&promised, None, None, &Default::default())?;
            findings.extend(list(&audit, "findings").iter().cloned());
        }
    }
    let undeclared: Vec<String> = clips.iter().filter(|c| !declared(c)).map(name).collect();
    let partly: Vec<Value> = clips.iter().filter(|c| unsaid(c).len() == 1).map(|c| json!({"clip": c["name"], "unsaid": unsaid(c)[0]})).collect();
    let mut skipped: Vec<Value> = NEEDS_RECIPE.iter().map(|(check, why)| json!({"check": check, "why": why})).collect();
    if result["jointLimitContract"]["status"]=="unmeasured"{skipped.push(json!({"check":"declared joint motion","why":"the file has no frozen actual joint contract"}));}
    if validation["errors"] != 0 { skipped.insert(0, json!({"check": "clips, ground contact and loose pieces", "why": "the file is not valid; fix the errors under validation first"})); }
    Ok(json!({
        "glb": path.display().to_string(), "pass": result["pass"], "requestedChecks":only, "checks": checks(&result), "gates": result["gates"], "findings": findings,
        "jointLimitContract":result["jointLimitContract"],
        "clips": present, "undeclaredClips": undeclared, "partlyDeclaredClips": partly, "unplayedClips": unplayed, "validation": validation,
        "skipped": skipped,
        "coverage": crate::support_markers::foot_coverage("Exported file only. Body overlap and stretch were not sampled; rest, clip and detail-level intersections were not measured.", &result),
    }))
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "check" => &[
            ("gates", "Structural validity and selected declared diagnostic contracts; equal loop endpoints are not smoothness evidence. In comparisons these list newly/still failing or fixed gates."),
            ("complete", "Recipe gates.complete covers clips,ground,pieces,overlap,stretch; not visual review. Nonapplicable checks have an outcome."),
            ("pass", "False if a measured gate fails; null if incomplete, untested applicable checks/intent remain; not a visual verdict."),
            ("groundAssumed", "Native clip with no explicit ground declaration; floor findings are advisory, not a ground failure."),
            ("jointLimitContract", "Exported local rotation/translation/scale at keys, midpoints and held endpoints; missing frozen ranges are unmeasured, not proof of compliance."),
            ("partlyDeclaredClips", "Clips declaring only one of loop closure or ground intent, the other half advisory."),
            ("undeclaredClips", "Clips declaring neither loop closure nor ground intent; corresponding measurements are advisory."),
            ("unplayedClips", "Clips that cannot be played, with reasons; if explicitly required, the clips check fails."),
            ("skipped", "GLB-only review omits recipe-dependent checks and physical checks blocked by invalid structure."),
            ("validation", "Structural validator errors and messages; invalid GLB fails before further physical checks."),
            ("crowded", "Glide needs more intervening skin than available for movement without folding; may refer to one glide or two nearby glides."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
