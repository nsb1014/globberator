//! Command dispatcher shared by the CLI and the MCP server: argv in, JSON out.
use crate::render::{render_video, render_views, RenderArgs, Source};
use crate::{ops, BuildOptions};
use anyhow::{anyhow, bail, Context, Result};
use gb_core::Recipe;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default, Debug)]
pub struct Args { pub pos: Vec<String>, pub kv: BTreeMap<String, Vec<String>>, pub flags: Vec<String> }

impl Args {
    pub fn parse(argv: &[String]) -> Self {
        let mut a = Args::default();
        let mut i = 0;
        while i < argv.len() {
            let s = &argv[i];
            if let Some(k) = s.strip_prefix("--") {
                // A following token is a value unless it is another flag (negative numbers are values).
                match argv.get(i + 1) {
                    Some(n) if !n.starts_with("--") => { a.kv.entry(k.into()).or_default().push(n.clone()); i += 2; }
                    _ => { a.flags.push(k.into()); i += 1; }
                }
            } else { a.pos.push(s.clone()); i += 1; }
        }
        a
    }
    pub fn get(&self, k: &str) -> Option<&str> { self.kv.get(k).and_then(|v| v.last()).map(String::as_str) }
    pub fn all(&self, k: &str) -> Vec<String> { self.kv.get(k).cloned().unwrap_or_default() }
    pub fn flag(&self, k: &str) -> bool { self.flags.iter().any(|f| f == k) }
    pub fn num(&self, k: &str) -> Result<Option<f64>> { self.get(k).map(|v| v.parse::<f64>().map_err(|_| anyhow!("--{k} needs a number, got {v}"))).transpose() }
    fn lod(&self) -> Result<Option<usize>> {
        self.get("lod").map(|s| crate::actions::index_value(s)
            .with_context(|| format!("--lod needs a nonnegative whole number, got {s:?}"))).transpose()
    }
    pub fn list(&self, k: &str) -> Option<Vec<String>> { self.get(k).map(|v| v.split(',').filter(|s| !s.is_empty()).map(String::from).collect()) }
    fn frame_count(&self) -> Result<Option<usize>> {
        self.get("frames").map(|s| {
            let n=s.parse::<f64>().ok().filter(|n|n.is_finite()&&*n>=1.0&&n.fract()==0.0&&*n<usize::MAX as f64)
                .ok_or_else(||anyhow!("--frames requested {s}; expected a positive whole frame count, at most {}; use fewer frames",usize::MAX))?;
            Ok(n as usize)
        }).transpose()
    }
    fn size(&self, d: (usize, usize)) -> Result<(usize, usize)> {
        match self.get("size") {
            Some(s) => { let p: Vec<&str> = s.split('x').collect(); if p.len() != 2 { bail!("--size WxH"); } Ok((p[0].parse()?, p[1].parse()?)) }
            None => Ok(d),
        }
    }
}

fn need(cond: bool, msg: &str) -> Result<()> { if cond { Ok(()) } else { bail!("{msg}") } }
fn read_json(p: &str) -> Result<Value> { Ok(serde_json::from_str(&gb_core::file_access::read_to_string(p).with_context(|| p.to_string())?).with_context(|| format!("{p} is not valid JSON"))?) }
/// An OPS.json: a list, or `{"ops": [...]}`.
fn ops_list(v: &Value) -> Vec<Value> { v.as_array().or(v["ops"].as_array()).cloned().unwrap_or_default() }
fn write_recipe(p: &str, v: &Value) -> Result<()> {
    if let Some(d) = Path::new(p).parent() { if !d.as_os_str().is_empty() { gb_core::file_access::create_dir_all(d)?; } }
    gb_core::file_access::write_data(p, crate::jsfmt::pretty(v) + "\n")?;
    Ok(())
}

pub fn build_options(a: &Args) -> Result<BuildOptions> {
    let mut o = BuildOptions::default();
    o.anim = !a.flag("no-anim");
    o.dense = a.flag("dense");
    o.root_motion = a.flag("root-motion");
    o.voxel = a.num("voxel")?;
    o.smoothing = a.num("smoothing")?.map(|v| v as usize);
    o.clips = a.list("clips");
    if let Some(l) = a.list("lods") { o.triangles = l.iter().map(|s| s.parse()).collect::<Result<_, _>>()?; }
    if let Some(t) = a.num("texture")? { o.texture = t as usize; }
    if let Some(p) = a.get("texture-padding") {
        o.texture_padding = Some(crate::actions::index_value(p).filter(|p| (1..=128).contains(p))
            .ok_or_else(|| anyhow!("--texture-padding needs 1–128 whole pixels, got {p}"))? as u32);
    }
    crate::pipeline::validate_texture_padding(&o)?;
    if let Some(r) = a.num("ao-rays")? {
        need(r.is_finite() && r >= 1.0, &format!("--ao-rays needs a finite number at least 1, got {r}"))?;
        o.ao_rays = r as usize;
    }
    o.sculpt = match a.get("sculpt") {
        None | Some("bounded") => gb_rig::SculptMode::Bounded,
        Some("dense") => gb_rig::SculptMode::Dense,
        Some("off") => gb_rig::SculptMode::Off,
        Some(v) => anyhow::bail!("--sculpt is bounded, dense or off, got {v}"),
    };
    Ok(o)
}

pub fn base_name(recipe: &Recipe) -> String {
    let mut s = String::new();
    let mut us = false;
    for c in recipe.name().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() { s.push(c); us = false; } else if !us { s.push('_'); us = true; }
    }
    s
}

fn anatomy_status(report:&mut Value, measured:bool) {
    if let Some(a)=report.get_mut("anatomy").filter(|v|v.is_object()) {
        fn row(r:&mut Value, measured:bool) {
            if measured {
                if let Some(v)=r.get("observedPass").cloned(){r["pass"]=v;}
            } else if r.get("pass").is_some_and(|v|!v.is_null()){
                r["observedPass"]=r["pass"].clone();r["pass"]=Value::Null;
            }
        }
        row(a,measured);
        for r in a["checks"].as_array_mut().into_iter().flatten(){row(r,measured);}
        a["status"]=json!(if measured{"measured"}else{"not run"});
    }
}

/// Build and write GLB + sidecar + report (+ textures); optionally run the gates.
pub fn write_build(recipe: &Recipe, opts: &BuildOptions, out: &Path, name: Option<&str>, check: bool, textures: bool) -> Result<Value> {
    let requested = name.map(String::from).unwrap_or_else(|| base_name(recipe));
    // Check the longest extension before expensive work; all three outputs share the stem.
    let leaf = crate::portable_name::names(&[requested.clone()], ".report.json", 255).remove(0);
    let base = leaf.strip_suffix(".report.json").unwrap();
    if name.is_some() && base != requested {
        return Err(gb_core::diagnostic::Diagnostic::error("output.invalidName", recipe.name(), "--name",
            "the requested output stem is not a portable file name",
            "Choose a shorter portable --name without path separators, trailing dots/spaces or reserved file names, or omit --name").into());
    }
    let res = crate::build_asset(recipe, opts)?;
    gb_core::file_access::create_dir_all(out)?;
    let glb_path = out.join(format!("{base}.glb"));
    gb_core::file_access::write(&glb_path, &res.glb)?;
    gb_core::file_access::write_data(out.join(format!("{base}.asset.json")), crate::jsfmt::pretty(&res.sidecar) + "\n")?;
    let mut report = res.report.clone();
    report["glb"] = json!(format!("{base}.glb"));
    anatomy_status(&mut report,check && opts.checks.wants("pieces"));
    let mut summary = json!({
        "glb": glb_path.display().to_string(),
        "lods": res.sidecar["lods"].as_array().unwrap().iter().map(|l| l["triangles"].clone()).collect::<Vec<_>>(),
        "bones": res.sidecar["skeleton"]["bones"],
        "clips": res.sidecar["clips"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v["speed"].clone())).collect::<serde_json::Map<_, _>>(),
        "metersPerUnit": res.sidecar["metersPerUnit"],
        "validation": {"validator": res.report["validation"]["validator"], "errors": res.report["validation"]["errors"], "warnings": res.report["validation"]["warnings"]},
        "missingClips": res.report["exportChecks"]["missingClips"],
        "seconds": res.report["timings"]["build"].as_f64().unwrap_or(0.0) / 1000.0,
    });
    if let Some(v) = report["timings"].get("buildCache") { summary["buildCache"] = v.clone(); }
    if let Some(v) = report.get("anatomy") { summary["anatomy"] = v.clone(); }
    if let Some(v) = report.get("skinRings") { summary["skinRings"] = v.clone(); }
    let gaps: serde_json::Map<String, Value> = held(&report).iter().filter(|h| h["surfaceGapM"].is_number())
        .map(|h| (format!("{}/{}", h["clip"].as_str().unwrap_or(""), h["id"].as_str().unwrap_or("")), h["surfaceGapM"].clone())).collect();
    if !gaps.is_empty() { summary["holdGapsM"] = json!(gaps); }
    let unit = report["metersPerUnit"].as_f64().unwrap_or(1.0);
    let captured: serde_json::Map<String, Value> = held(&report).iter().filter_map(|h| {
        let gap = h["capturedTargetGap"].as_f64()?;
        Some((format!("{}/{}", h["clip"].as_str().unwrap_or(""), h["id"].as_str().unwrap_or("")), json!(gb_core::math::round_dp(gap * unit, 6))))
    }).collect();
    if !captured.is_empty() { summary["holdTargetGapsM"] = json!(captured); }
    let missed: Vec<Value> = held(&report).into_iter().filter(|h| h["reached"] == false).collect();
    if !missed.is_empty() { summary["missedHolds"] = json!(missed); }
    let partial: Vec<Value> = held(&report).into_iter().filter(|h| h["partial"] == true || h["unmeasured"].is_string()).collect();
    if !partial.is_empty() { summary["partialHolds"] = json!(partial); }
    if report["buried"].as_array().is_some_and(|b| !b.is_empty()) { summary["buried"] = report["buried"].clone(); }
    summary["connectionCoverage"] = report["connections"]["coverage"].clone();
    summary["buriedCoverage"] = report["buriedCoverage"].clone();
    if check {
        let names: Vec<_> = res.clips.iter().map(|c| c.name.clone()).collect();
        measure_checks(recipe, opts, &glb_path, &res.glb, &names, Some(&res), &mut report, &mut summary)?;
    }
    gb_core::file_access::write_data(out.join(format!("{base}.report.json")), crate::jsfmt::pretty(&report) + "\n")?;
    if textures {
        for (n, png) in &res.textures { gb_core::file_access::write(out.join(n), png)?; }
        summary["textures"] = json!(res.textures.keys().collect::<Vec<_>>());
    }
    summary["report"] = json!(out.join(format!("{base}.report.json")).display().to_string());
    Ok(summary)
}

/// Ordinary check and a later explicit check of a frozen export share one
/// measurement path. The latter never rewrites the GLB or its build report.
pub(crate) fn measure_checks(recipe: &Recipe, opts: &BuildOptions, glb_path: &Path, glb: &[u8], names: &[String],
    res: Option<&crate::BuildResult>, report: &mut Value, summary: &mut Value) -> Result<()> {
    let plan = &opts.checks;
    anatomy_status(report,plan.wants("pieces"));
    let expanded = &*recipe.expanded()?;
    let file = crate::checks::file_key(glb, expanded);
    let some = |only: &[&str]| crate::gates::check_some(glb, recipe, &report["validation"], None, only);
    // Whether the file is valid is always asked, of this very file.
    let mut gates = some(&[])?;
    // A file that is not valid can't be read further, and nothing is stored about it.
    let valid = report["validation"]["errors"] == 0;
    for name in ["clips", "ground", "pieces"].into_iter().filter(|_| valid) {
        let Some(mut found) = plan.result(name, &file, || some(&[name]))? else { continue };
        gates["gates"].as_array_mut().unwrap().extend(found["gates"].as_array_mut().unwrap().drain(1..));
        if let Some(rows) = found["behavior"]["clips"].as_object_mut() {
            if gates["behavior"].is_null() { gates["behavior"] = found["behavior"].take(); }
            else {
                // Each named check supplied only its own behavior evidence.
                for (clip, row) in rows {
                    let into = &mut gates["behavior"]["clips"][clip];
                    into["ground"] = row["ground"].take();
                    if let Some(f) = into["findings"].as_array_mut() {
                        f.extend(row["findings"].as_array().into_iter().flatten().cloned());
                    }
                }
            }
        }
    }
    if let Some(same) = plan.result("rebuild", &file, || { let b = crate::build_asset(recipe, opts)?.glb; Ok(json!({"bytes": [glb.len(), b.len()], "identical": b == glb})) })? {
        gates["gates"].as_array_mut().unwrap().push(json!({"gate": "deterministic build", "pass": same["identical"], "detail": same, "class": "structural", "blocking": true}));
    }
    gates["pass"] = json!(gates["gates"].as_array().unwrap().iter().all(|g| g["pass"] == true));
    let mut diag = crate::gates::diagnostics(report);
    let t = std::time::Instant::now();
    let mut declared = crate::deformations::Rules::unmeasured(recipe, names);
    let mut strain = vec![];
    if let Some(res) = res {
    if plan.wants("bend") { diag["restFusion"] = crate::diag::rest_fusion_scaled(&res.asset, &crate::diag::appendages(recipe, &res.asset), res.report["metersPerUnit"].as_f64().unwrap_or(1.0)); }
    let mpu = res.report["metersPerUnit"].as_f64().unwrap_or(1.0);
    let voxel = res.asset.report["voxel"].as_f64().unwrap_or(0.0) * mpu;
    // Static builds deliberately omit all clips, just like a clip subset
    // omits some. Still validate declaration structure and bone names.
    let subset = !opts.anim || opts.clips.is_some();
    let rules = crate::deformations::Rules::read(recipe, &res.asset, &res.clips, subset, mpu, 1.)?;
    let shape = crate::checks::shape_key(&res.asset, expanded);
    let keys: Vec<String> = res.clips.iter().map(|c| crate::checks::clip_key(&shape, c)).collect();
    let these = |at: &[usize]| at.iter().map(|&i| res.clips[i].clone()).collect::<Vec<_>>();
    // The ordinary overlap answer is on the exported file. The older ray
    // sampler survives only for explicitly declared fold limits and ground.
    let overlap_keys = if plan.wants("overlap") && !res.clips.is_empty() {
        crate::checks::overlap_keys(&res.glb,&res.asset,&res.clips,recipe)?
    } else { vec![] };
    let overlap = plan.results("overlap", &overlap_keys, |at| {
        let clips = these(at);
        let actual = crate::touches::overlap_review::run(glb_path, recipe, &clips, voxel)?;
        let dense = crate::diag::clipping_declared_and_ground(&res.asset, &clips, 15.0, 6, voxel, &rules);
        Ok(crate::touches::overlap_review::combined_rows(&clips,&dense,actual))
    })?;
    let stretch = plan.results("stretch", &keys, |at| {
        let v = crate::diag::deformation(&res.asset, &these(at), 6);
        let found: Vec<Value> = crate::strain::find(&res.asset, &these(at), &rules).into_iter().map(|f| f.flag).collect();
        Ok(at.iter().map(|&i| {
            let name = &res.clips[i].name;
            json!({"clip": v["clips"][name], "embeddedAtRest": v["embeddedAtRest"], "events": found.iter().filter(|f| f["clip"] == name.as_str()).collect::<Vec<_>>()})
        }).collect())
    })?;
    // Coverage comes from actual returned (possibly cached) clip results,
    // not merely from the requested checks. Strain examines baked keys.
    let overlap_samples: BTreeMap<_, _> = res.clips.iter().zip(&overlap).filter_map(|(c, v)| {
        let v = v.as_ref()?;
        v["events"].as_array()?;
        Some((c.name.as_str(), v["declaredFrames"].as_u64()? as usize))
    }).collect();
    let stretch_samples: BTreeMap<_, _> = res.clips.iter().zip(&stretch).filter_map(|(c, v)| {
        let v = v.as_ref()?;
        v["events"].as_array()?;
        (v["clip"]["frames"].as_u64()? > 0).then_some((c.name.as_str(), c.times.len()))
    }).collect();
    if plan.wants("overlap") {
        diag["clipping"] = json!({"clips": {}, "note": "Overlap: newly buried skin on the exported GLB, LOD0 keys and lower levels at LOD0 peaks only. Rest intersections and meant contact within its declared depth are excluded. Depth is the measured contact maximum; area is qualifying rest-area support. Dense ray depth is retained only for authored separated-fold limits; floor findings retain their dense sampler."});
        for (c, v) in res.clips.iter().zip(overlap) { diag["clipping"]["clips"][&c.name] = v.unwrap_or_default(); }
    }

    if plan.wants("stretch") {
        diag["deformation"] = crate::diag::deformation(&res.asset, &[], 6);
        for (c, v) in res.clips.iter().zip(stretch) {
            let mut v = v.unwrap_or_default();
            diag["deformation"]["clips"][&c.name] = v["clip"].take();
            if let Some(e) = v["events"].as_array_mut() { strain.append(e); }
        }
    }
    let mut events = crate::gates::clipping_flags(&diag["clipping"]);
    events.extend(strain.iter().cloned());
    declared = rules.reviewed(events.iter(), &res.clips, |clip, check| {
        let sampled = if check == "overlap" { &overlap_samples } else { &stretch_samples };
        sampled.get(clip.name.as_str()).copied()
    });
    }
    // Flags: quality findings to review, warnings first.
    if let Some(v) = report.get("anatomy") { diag["anatomy"] = v.clone(); }
    diag["rom"] = res.map_or(Value::Null, |r| r.report["rom"].clone());
    let mut flags = crate::gates::rest_flags(&diag["restFusion"]);
    flags.extend(crate::gates::rom_flags(&diag["rom"]));
    flags.extend(crate::gates::clipping_flags(&diag["clipping"]));
    if plan.wants("stretch") { diag["deformation"]["events"] = json!(strain); }
    flags.extend(strain);
    flags.extend(crate::gates::buried_flags(&report["buried"]));
    flags.extend(crate::gates::material_flags(&report["game"]["material"]));
    flags.extend(crate::gates::object_flags(&report["objects"]));
    flags.extend(crate::gates::slide_flags(&report["connections"]));
    flags.extend(crate::gates::layer_flags(&report["layers"]));
    flags.extend(crate::gates::link_flags(&report["clips"]));
    flags.extend(crate::gates::glide_flags(&report["glides"], &report["clips"]));
    flags.extend(crate::gates::soft_flags(&report["clips"]));
    flags.extend(crate::gates::ground_flags(&gates));
    flags.sort_by_key(|f| match f["severity"].as_str() { Some("error") => 0, Some("warning") => 1, _ => 2 });
    let untested = declared["rules"].as_array().unwrap().iter().any(|r| r["pass"].is_null());
    if declared["rules"].as_array().is_some_and(|r| !r.is_empty()) {
        if declared["pass"] == false { gates["pass"] = json!(false); }
        else if declared["pass"].is_null() && gates["pass"] == true { gates["pass"] = Value::Null; }
        let mut gate = json!({"gate": "declared deformations stay in their limits", "pass": declared["pass"], "detail": declared, "class": "physical", "blocking": true});
        if gate["pass"].is_null() { gate["status"] = json!("not tested"); }
        if untested {
            gate["notTested"] = json!(declared["rules"].as_array().unwrap().iter()
                .filter(|r| r["pass"].is_null()).map(|r| &r["look"]).collect::<Vec<_>>());
        }
        gates["gates"].as_array_mut().unwrap().push(gate);
    }
    diag["declaredDeformations"] = declared;
    // The proportions the recipe marks as required.
    let required: Vec<Value> = report["anatomy"]["checks"].as_array().into_iter().flatten().filter(|c| c["required"] == true).cloned().collect();
    if !required.is_empty() && plan.wants("pieces") {
        let pass = report["anatomy"]["pass"] == true;
        let failed: Vec<&Value> = required.iter().filter(|c| c["pass"] != true).collect();
        if !pass { gates["pass"] = json!(false); }
        gates["gates"].as_array_mut().unwrap().push(json!({"gate": "required anatomy", "pass": pass, "detail": {"required": required.len(), "failed": failed}, "class": "design", "blocking": true}));
    }
    for g in seam_gates(report).into_iter().filter(|g| if g["gate"]=="holds" {plan.wants("ground")} else {plan.wants("pieces")}) {
        if g["pass"] != true { gates["pass"] = json!(false); }
        gates["gates"].as_array_mut().unwrap().push(g);
    }
    if let Some(res) = res.filter(|r| !r.lods.is_empty()) { diag["lodSilhouettes"] = crate::diag::lod_silhouettes(&res.lods); }
    // The exported asset has metre-space vertices/bones but a recipe-space layout.
    // Reuse the same grounded, unscaled measurements made by this build.
    diag["proportions"] = report["restProportions"].clone();
    diag["thinFeatures"] = report["thinFeatures"].clone();
    diag["partFits"] = report["partFits"].clone();
    diag["seconds"] = json!(gb_core::math::round_dp(t.elapsed().as_secs_f64(), 2));
    report["gates"] = gates.clone();
    if let Some(res) = res {
        let (coverage, detail) = crate::diag::review_coverage(&res.asset, &res.clips, &diag["clipping"], &diag["deformation"], false);
        report["reviewCoverage"] = detail;
        summary["coverage"] = json!(coverage);
    } else { summary["coverage"] = json!("Dense overlap and stretch not run; see selected checks."); }
    summary["coverage"] = json!(crate::support_markers::foot_coverage(summary["coverage"].as_str().unwrap_or(""), &gates));
    report["diagnostics"] = diag;
    for f in flags.iter_mut().filter(|f| f["severity"] != "info") {
        if let Some(topic) = crate::guide::for_warning(f) { f["guide"] = json!(topic); }
    }
    report["flags"] = json!(flags);
    // Which check a gate or a warning came from.
    let gate = |name: &str| match name { "clips" => "clips exist", "ground" => "planted feet", "pieces" => "no detached", _ => "deterministic" };
    report["checks"] = plan.summary(|name| {
        let from = |f: &&Value| match name { "overlap" => f["source"] == "clipping", "stretch" => f["source"] == "deformation", "bend" => f["source"] == "rom", _ => false };
        if ["overlap", "stretch", "bend"].contains(&name) {
            if ["overlap", "stretch"].contains(&name) && names.is_empty() { return "not applicable"; }
            let of: Vec<&Value> = flags.iter().filter(from).collect();
            return if of.iter().any(|f| f["severity"] == "error") { "failed" } else if of.iter().any(|f| f["severity"] == "warning") { "warnings" } else { "passed" };
        }
        let ran: Vec<&Value> = gates["gates"].as_array().unwrap().iter().filter(|g| g["gate"].as_str().is_some_and(|g| g.starts_with(gate(name)) || name=="ground" && g=="holds" || name=="pieces" && ["required anatomy","sculpt","membranes","connections"].contains(&g))).collect();
        if ran.is_empty() { "not run" } else if ran.iter().all(|g| g["pass"] == true) { "passed" } else { "failed" }
    });
    // Some checks passing is not a pass.
    let complete = crate::checks::complete(&report["checks"]);
    report["gates"]["complete"] = json!(complete);
    if !complete && gates["pass"] == true { gates["pass"] = Value::Null; report["gates"]["pass"] = Value::Null; }
    report["notRun"] = unmeasured_intent(recipe, report, plan, names);
    for row in report["diagnostics"]["declaredDeformations"]["rules"].as_array().cloned().unwrap_or_default().iter().filter(|r|r["pass"].is_null() && plan.wants(r["check"].as_str().unwrap_or(""))) {
        report["notRun"].as_array_mut().unwrap().push(row.clone());
    }
    summary["notRun"] = report["notRun"].clone();
    summary["checks"] = report["checks"].clone();
    summary["gates"] = json!({"pass": gates["pass"], "complete": complete,
        "failed": gates["gates"].as_array().unwrap().iter().filter(|g| g["pass"] == false).map(|g| g["gate"].clone()).collect::<Vec<_>>()});
    if untested {
        summary["gates"]["notTested"] = json!(report["diagnostics"]["declaredDeformations"]["rules"].as_array().unwrap().iter()
            .filter(|r| r["pass"].is_null()).collect::<Vec<_>>());
    }
    summary["flags"] = report["flags"].clone();
    without_witnesses(&mut summary["flags"]);
    Ok(())
}

pub(crate) fn unmeasured_intent(recipe: &Recipe, report: &Value, plan: &crate::checks::Plan, names: &[String]) -> Value {
    let mut rows = vec![];
    let mut add = |check: &str, path: String, detail: Value, missing: bool| {
        if !plan.wants(check) || missing { rows.push(json!({"check":check,"path":path,"status":"not run","pass":null,"detail":detail,
            "action":if missing{format!("build the named clip and check RECIPE --only {check}")}else{format!("check RECIPE --only {check}")}})); }
    };
    for clip in gb_core::json::arr(recipe.get("expectations"), "clips") {
        add("clips","/expectations/clips".into(),clip.clone(),false);
    }
    // A clip that motion.include leaves out is no part of this version.
    let include = &recipe.get("motion")["include"];
    let left_out = |clip: &Value| include.as_array().is_some_and(|all| !all.contains(clip)) && !names.iter().any(|n| clip == n);
    for (name, clip) in recipe.get("motion")["clips"].as_object().into_iter().flatten().filter(|(n, _)| !left_out(&json!(n))) {
        if clip.get("ground").is_some_and(|g|g!=false) || clip.get("supportSchedule").is_some() { add("ground",format!("/motion/clips/{}",gb_core::diagnostic::pointer(name)),json!(name),!names.contains(name)); }
        for (i, op) in gb_core::json::arr(clip,"ops").iter().enumerate().filter(|(_,o)|o["op"]=="hold") {
            add("ground",format!("/motion/clips/{}/ops/{i}",gb_core::diagnostic::pointer(name)),op["id"].clone(),!names.contains(name));
        }
    }
    for (i,row) in gb_core::json::arr(recipe.get("motion"),"touches").iter().enumerate() {
        // An explicitly targeted row solely on clips excluded by include is
        // also outside this version, even when overlap was not requested.
        if row["clips"].as_array().is_some_and(|cs|!cs.is_empty() && cs.iter().all(left_out)) { continue; }
        add("overlap",format!("/motion/touches/{i}"),row["between"].clone(),names.is_empty() || row["clips"].as_array().is_some_and(|cs|cs.iter().any(|c|!left_out(c) && !names.iter().any(|n|c==n))));
    }
    for (i,row) in gb_core::json::arr(recipe.get("anatomy"),"checks").iter().enumerate().filter(|(_,r)|r["required"]==true) {
        add("pieces",format!("/anatomy/checks/{i}"),row["name"].clone(),false);
    }
    for row in gb_core::json::arr(&crate::deformations::Rules::unmeasured(recipe,names),"rules") {
        add(row["check"].as_str().unwrap_or("stretch"),format!("/expectations/deformations/{}",row["index"]),row.clone(),false);
    }
    for gate in seam_gates(report) {
        let check=if gate["gate"]=="holds" {"ground"} else {"pieces"};
        add(check,format!("/{}",gate["gate"].as_str().unwrap_or("")),gate["gate"].clone(),false);
    }
    json!(rows)
}

/// Only the printed recipe check is abridged. The saved report (and the
/// measurements and gates used to make it) keeps all the original data.
// Preserve evidence in the saved report; do not repeat all detail-tier
// witnesses in a command's printed JSON.
pub(crate) fn without_witnesses(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.shift_remove("witnesses");
            // The exact skin points stay in the saved report.
            if o.get("metric").is_some_and(|m| m == "exported touch maximum") {
                for k in ["places", "out", "mesh", "metric", "group", "crosses"] { o.shift_remove(k); }
                o.retain(|_, v| !v.is_null());
            }
            // Actual overlap coverage has one row per tier. Keep the scope,
            // number of poses and omitted pair count here; full lists remain
            // at report, including the specific unmeasured intent.
            if o.contains_key("lod") && o.contains_key("mesh") && o.contains_key("unmeasuredPairs") && o.contains_key("scope") {
                if let Some(times) = o.shift_remove("times") { o.insert("moments".into(),json!(times.as_array().map_or(0,Vec::len))); }
                if let Some(pairs) = o.shift_remove("unmeasuredPairs") { o.insert("unmeasuredPairCount".into(),json!(pairs.as_array().map_or(0,Vec::len))); }
            }
            for v in o.values_mut() { without_witnesses(v); }
        },
        Value::Array(a) => for v in a { without_witnesses(v); },
        _ => (),
    }
}

// The flags are the same clipping events, annotated and sorted worst first.
// Omit only that duplicate copy from the visible result. If the copies ever
// diverge, keep the raw events rather than hide something that was measured.
fn without_duplicate_clipping(out: &mut Value) {
    let same = {
        let expected = crate::gates::clipping_flags(&out["diagnostics"]["clipping"]);
        let flags: Vec<_> = out["flags"].as_array().into_iter().flatten().filter(|f| f["source"] == "clipping").collect();
        !expected.is_empty() && expected.len() == flags.len() && expected.iter().zip(flags).all(|(e, f)| {
            e.as_object().is_some_and(|e| e.iter().all(|(k, v)| f.get(k) == Some(v)))
        })
    };
    if !same { return; }
    if let Some(clips) = out["diagnostics"]["clipping"]["clips"].as_object_mut() {
        for clip in clips.values_mut() {
            if let Some(count) = clip["events"].as_array().map(Vec::len).filter(|n| *n > 0) {
                let row = clip.as_object_mut().unwrap();
                row.shift_remove("events");
                row.insert("eventCount".into(), json!(count));
            }
        }
        out["diagnostics"]["clipping"]["findings"] = json!("See flags with source clipping, in worst-first order. All raw events remain in the saved report.");
    }
}

/// Keep broad contact review readable without changing the report on disk.
fn printed_touch(mut report: Value) -> Value {
    const SHOW: usize = 12;
    // Named and receipt-selected pairs retain their original full result.
    if report.get("reviewOrder").is_none() { return report; }
    let mut counts = serde_json::Map::new();
    for priority in ["newOrWorsened", "authoredViolation", "existing", "asMeant", "estimates"] {
        counts.insert(priority.into(), json!(0));
    }
    if let Some(rows) = report["pairs"].as_array_mut() {
        for row in rows.iter() {
            let priority = row["reviewPriority"].as_str().unwrap_or("unclassified");
            let count = counts.entry(priority.to_owned()).or_insert(json!(0));
            *count = json!(count.as_u64().unwrap_or(0)+1);
        }
    }
    let pair_count = report["pairs"].as_array().map_or(0, Vec::len);
    report["pairCount"] = json!(pair_count);
    if let Some(pairs) = report["pairs"].as_array_mut() { pairs.truncate(SHOW); }
    report["shownPairs"] = json!(pair_count.min(SHOW));
    let estimates = report["estimates"].as_array().map_or(0, Vec::len);
    counts.insert("estimates".into(),json!(estimates));
    report.as_object_mut().unwrap().shift_remove("estimates");
    report["reviewCounts"] = json!(counts);
    // A broad scan can also encounter many unmeasurable folds. Preserve the
    // coverage count and a few examples; the full rows stay in touch.json.
    if let Some(rows) = report["unmeasured"].as_array_mut() {
        let count = rows.len();
        rows.truncate(SHOW);
        report["unmeasuredCount"] = json!(count);
    }
    report["reviewOutput"] = json!(if let Some(path) = report["report"].as_str() {
        format!("Showing up to {SHOW} measured pairs. Every measured row, estimate and unmeasured finding is in {path}.")
    } else {
        format!("Showing up to {SHOW} measured pairs. Rerun with --out DIR to save every row, estimate and unmeasured finding.")
    });
    report
}

#[cfg(test)]
#[test]
fn broad_touch_projection_keeps_only_first_twelve_and_counts_all_rows() {
    let priorities = ["newOrWorsened","authoredViolation","existing","asMeant"];
    let pairs: Vec<_> = (0..60).map(|i|json!({"between":[format!("part_{i}"),"body"],
        "reviewPriority":priorities[i/15],"worst":{"evidence":"x".repeat(1000)}})).collect();
    let estimates: Vec<_> = (0..100).map(|i|json!({"between":[format!("estimate_{i}"),"body"],"worst":{"evidence":"x".repeat(1000)}})).collect();
    let unmeasured: Vec<_> = (0..30).map(|i|json!({"why":format!("unmeasured_{i}")})).collect();
    let full=json!({"pairs":pairs,"estimates":estimates,"unmeasured":unmeasured,
        "reviewOrder":"ranked","lods":[{"coverage":[{"clip":"walk","keysAndMiddles":73}]}],"asMeant":null});
    let printed=printed_touch(full.clone());
    assert_eq!(printed["pairs"],json!(&pairs[..12]));
    assert_eq!(printed["pairCount"],60);
    assert_eq!(printed["shownPairs"],12);
    assert_eq!(printed["reviewCounts"],json!({"newOrWorsened":15,"authoredViolation":15,"existing":15,"asMeant":15,"estimates":100}));
    assert!(printed.get("estimates").is_none());
    assert_eq!(printed["unmeasured"],json!(&unmeasured[..12]));
    assert_eq!(printed["unmeasuredCount"],30);
    assert_eq!(printed["lods"],full["lods"]);
    assert!(printed["reviewOutput"].as_str().unwrap().contains("Rerun with --out DIR"));
    assert!(printed.to_string().len()<full.to_string().len()/5);
    let mut saved=full.clone();saved["report"]=json!("review/touch.json");
    assert!(printed_touch(saved)["reviewOutput"].as_str().unwrap().contains("review/touch.json"));
    let named=json!({"pairs":pairs});
    assert_eq!(printed_touch(named.clone()),named);
}

/// Keep every nonblocking seam warning, sharing its kind and units. The
/// worst row stays exact; the other occurrences show bone and value rounded
/// to four significant digits (and time/frame when those vary). Full source
/// rows remain in the saved report. Unexpected schemas and all other
/// warnings and failures are not grouped.
fn compact_behavior_findings(findings: Vec<&Value>) -> Vec<Value> {
    let mut grouped: std::collections::BTreeMap<usize,Value> = std::collections::BTreeMap::new();
    let mut skip=std::collections::BTreeSet::new();
    for code in ["motion.velocitySeam", "motion.angularVelocitySeam"] {
        let indices:Vec<_>=findings.iter().enumerate().filter_map(|(i,f)|
            (f["code"]==code && f["severity"]=="warning" && f["blocking"]==false).then_some(i)).collect();
        if indices.len()<3 { continue; }
        let Some(first)=findings[indices[0]].as_object() else { continue; };
        let allowed=["code","class","blocking","bone","frame","phase","time","value","units","velocityGapLengthsPerCycle",
            "normalizationLengthM","reference","interiorMean","view","screenDegps","interiorMeanDegps","clip","severity"];
        if !first.keys().all(|k|allowed.contains(&k.as_str())) ||
            !indices.iter().all(|&i| findings[i].as_object().is_some_and(|o| o.len()==first.len() && first.keys().all(|k|o.contains_key(k)))
                && findings[i]["bone"].is_string() && findings[i]["value"].as_f64().is_some_and(f64::is_finite)
                && findings[i]["units"]==findings[indices[0]]["units"] && findings[i]["clip"]==findings[indices[0]]["clip"]) { continue; }
        let mut worst=indices.clone();
        worst.sort_by(|&a,&b| findings[b]["value"].as_f64().unwrap().abs().total_cmp(&findings[a]["value"].as_f64().unwrap().abs()));
        let most=worst[0];
        let mut columns=vec!["bone","value"];
        for key in ["time","frame"] {
            if indices.iter().any(|&i| findings[i][key]!=findings[most][key]) { columns.push(key); }
        }
        let occurrences:Vec<_>=indices.iter().copied().filter(|&i|i!=most).map(|i| {
            columns.iter().map(|&k| if k=="value" { json!(crate::jsfmt::to_precision(findings[i][k].as_f64().unwrap(),4)) }
                else { findings[i][k].clone() }).collect::<Vec<_>>()
        }).collect();
        grouped.insert(indices[0],json!({"code":code,"severity":"warning","blocking":false,"units":findings[most]["units"],
            "grouped":true,"count":indices.len(),"worst":findings[most],"occurrenceColumns":columns,"occurrences":occurrences}));
        skip.extend(indices.iter().skip(1).copied());
    }
    findings.into_iter().enumerate().filter_map(|(i,f)| {
        if skip.contains(&i) { None } else { Some(grouped.remove(&i).unwrap_or_else(||f.clone())) }
    }).collect()
}

/// Drop only positive, nonrequested build observations from the console.
/// Full observations and actual measured diagnostic rows remain in the saved
/// report. Flags, gates, unmeasured rows and summary coverage are not filtered.
fn compact_check_observations(out: &mut Value) {
    let requested=|name:&str| out["checks"][name]["result"].as_str().is_some_and(|r|r!="not run");
    let ground=requested("ground");
    let pieces=requested("pieces");
    let authored_proportions=pieces && out["diagnostics"]["anatomy"]["checks"].as_array().into_iter().flatten().any(|c|c["required"]==true);
    let rom_warnings:std::collections::BTreeSet<String>=out["flags"].as_array().into_iter().flatten()
        .filter(|f|f["source"]=="rom" && (f["severity"]=="warning"||f["severity"]=="error"||f["blocking"]==true))
        .filter_map(|f|f["bone"].as_str().map(str::to_owned)).collect();
    let mut omitted=serde_json::Map::new();
    if out["behavior"]["clips"].as_object().into_iter().flat_map(|clips|clips.values())
        .flat_map(|clip|clip["findings"].as_array().into_iter().flatten()).any(|f|f["grouped"]==true) {
        omitted.insert("gates.behavior.clips.*.findings".into(),json!("Every seam warning is shown; values in grouped occurrences are rounded to 4 significant digits. Full exact rows and thresholds remain in the saved report."));
    }
    if let Some(diag)=out["diagnostics"].as_object_mut() {
        if !authored_proportions && diag.get("proportions").is_some_and(|v|!v.is_null()) {
            diag.shift_remove("proportions");
            omitted.insert("diagnostics.proportions".into(),json!("Full rest measurements in report; also available from anatomy validate RECIPE."));
        }
        // ROM has its own check. Keep every warned joint and a few worst
        // other joints in its already ranked order; the flags stay complete.
        if let Some(rom)=diag.get_mut("rom") {
            if let Some(joints)=rom.get_mut("joints").and_then(Value::as_array_mut) {
                let count=joints.len();
                let mut other=0;
                joints.retain(|j| {
                    if j["bone"].as_str().is_some_and(|b|rom_warnings.contains(b)) { true }
                    else { other+=1; other<=3 }
                });
                let shown=joints.len();
                if shown<count { omitted.insert("diagnostics.rom.joints".into(),json!({"rows":count,"shown":shown})); }
            }
        }
        if !pieces {
            // Mount notes and unavailable measurements are still actionable.
            if let Some(rows)=diag.get_mut("partFits").and_then(Value::as_array_mut) {
                let count=rows.len();
                rows.retain(|r| r["spanOfHost"].is_null() || r["notes"].as_array().is_none_or(|n|!n.is_empty()));
                if rows.len()<count { omitted.insert("diagnostics.partFits".into(),json!({"rows":count,"shown":rows.len()})); }
            }
        }
    }
    if !ground {
        if let Some(rows)=out["deformedContacts"].as_array_mut() {
            let count=rows.len();
            let mut measured:Vec<_>=rows.iter().enumerate().filter(|(_,r)|r["state"]=="measured")
                .map(|(i,r)|(i,r["maximumMarkerGapM"].as_f64().unwrap_or(0.))).collect();
            measured.sort_by(|a,b|b.1.total_cmp(&a.1));
            let worst:std::collections::BTreeSet<_>=measured.into_iter().take(3).map(|(i,_)|i).collect();
            let mut i=0;
            rows.retain(|r| { let keep=r["state"]!="measured" || worst.contains(&i)
                || r["minimumSurfaceYM"].as_f64().is_some_and(|y|y < -0.003); i+=1; keep });
            if rows.len()<count { omitted.insert("game.deformedContacts".into(),json!({"rows":count,"shown":rows.len(),"reason":"ground not selected; measured rows in report"})); }
        }
    }
    if !omitted.is_empty() { out["observationsInReport"]=json!(omitted); }
}

fn printed_check(report: &Value, build: &Value, gates: Value, pass: Value) -> Value {
    let full = &report["gates"]["behavior"];
    let behavior = if full.is_object() {
        let clips: serde_json::Map<String, Value> = full["clips"].as_object().into_iter().flatten().map(|(name, clip)| {
            let ground = &clip["ground"];
            let findings: Vec<_> = clip["findings"].as_array().into_iter().flatten()
                .filter(|f| f["blocking"] == true || matches!(f["severity"].as_str(), Some("warning" | "error"))).collect();
            let mut row = json!({"findings": compact_behavior_findings(findings), "jointLimitStatus": clip["jointLimitStatus"], "sampling": clip["sampling"]});
            // An absent finding is not proof that the check was applicable.
            if ground.is_object() {
                let mut summary = serde_json::Map::new();
                for key in ["status", "reason", "unmeasuredSupports", "supportNote"] {
                    if let Some(v) = ground.get(key) { summary.insert(key.into(), v.clone()); }
                }
                if let Some(support) = ground["support"].as_object() {
                    let coverage: serde_json::Map<String, Value> = support.iter()
                        .filter(|(key, _)| ["status", "reason"].contains(&key.as_str()))
                        .map(|(key, v)| (key.clone(), v.clone())).collect();
                    summary.insert("support".into(), json!(coverage));
                }
                row["ground"] = json!(summary);
            }
            (name.clone(), row)
        }).collect();
        let contract: serde_json::Map<String, Value> = full["jointLimitContract"].as_object().into_iter().flatten()
            .filter(|(key, _)| key.as_str() != "clips").map(|(key, v)| (key.clone(), v.clone())).collect();
        json!({"clips": clips, "jointLimitContract": contract})
    } else { Value::Null };
    let mut out = json!({"validation": build["validation"], "pass": pass, "checks": build["checks"], "gates": gates, "notRun": report["notRun"],
        "behavior": behavior, "deformedContacts": report["game"]["deformedContacts"],
        "flags": report["flags"], "diagnostics": report["diagnostics"], "coverage": build["coverage"],
        "connectionCoverage": report["connections"]["coverage"], "buriedCoverage": report["buriedCoverage"],
        "glb": build["glb"], "report": build["report"]});
    if let Some(rows) = out["deformedContacts"].as_array_mut() {
        let before = rows.len();
        rows.retain(|r| r["state"] != "notApplicable");
        let skipped = before - rows.len();
        if skipped > 0 {
            out["deformedContactsNotApplicable"] = json!({"rows": skipped, "reason": "no grounded samples; full foot/detail-level rows are in the report"});
        }
    }
    compact_check_observations(&mut out);
    without_duplicate_clipping(&mut out);
    without_witnesses(&mut out);
    out
}

#[cfg(test)]
#[test]
fn repeated_seam_warnings_keep_every_occurrence_without_repeating_common_fields() {
    let seam:Vec<_>=(0..60).map(|i|json!({"code":"motion.velocitySeam","severity":"warning","blocking":false,
        "clip":"walk","bone":format!("bone_{}",i/2),"frame":60+i%2,"time":1.0,"units":"m/s","value":i as f64+0.512345,
        "interiorMean":0.1,"reference":null})).collect();
    let error=json!({"code":"motion.velocitySeam","blocking":true,"severity":"error","bone":"bad","value":100});
    let warning=json!({"code":"anotherWarning","blocking":false,"severity":"warning","reason":"unmeasured"});
    let mut refs:Vec<_>=seam.iter().collect();refs.extend([&error,&warning]);
    let compact=compact_behavior_findings(refs);
    assert_eq!(compact.len(),3);
    let group=&compact[0];
    assert_eq!(group["count"],60);
    assert_eq!(group["occurrences"].as_array().unwrap().len(),59);
    assert_eq!(group["occurrenceColumns"],json!(["bone","value","frame"]));
    for (item,expected) in group["occurrences"].as_array().unwrap().iter().zip(&seam) {
        assert_eq!(item[0],expected["bone"]);
        assert_eq!(item[1].as_f64().unwrap(),crate::jsfmt::to_precision(expected["value"].as_f64().unwrap(),4));
        assert_eq!(item[2],expected["frame"]);
    }
    assert_eq!(group["worst"],seam[59]);
    assert_eq!(compact[1],error);
    assert_eq!(compact[2],warning);
    assert!(json!(compact).to_string().len()<json!(seam).to_string().len()/2);
}

#[cfg(test)]
#[test]
fn printed_check_only_omits_clipping_events_duplicated_in_flags() {
    let collision = |depth| json!({"kind":"collision","depth":depth,"depthOfHeight":depth,"peakTime":0.5});
    let clipping = json!({"clips":{"walk":{"events":[collision(0.09),collision(0.08)],"frames":11,
        "exportedReview":{"coverage":[{"scope":"all keys","moments":11}]}},
        "idle":{"events":[],"frames":7}}});
    let flags = crate::gates::clipping_flags(&clipping);
    let report = json!({"diagnostics":{"clipping":clipping,"deformation":{"events":[{"kind":"stretch"}]}},
        "flags":flags});
    let copy = report.clone();
    let shown = printed_check(&report,&json!({"report":"saved.report.json"}),json!([]),Value::Null);
    assert_eq!(shown["flags"],report["flags"]);
    assert_eq!(shown["diagnostics"]["clipping"]["clips"]["walk"]["eventCount"],2);
    assert!(shown["diagnostics"]["clipping"]["clips"]["walk"].get("events").is_none());
    assert_eq!(shown["diagnostics"]["clipping"]["clips"]["walk"]["frames"],11);
    assert_eq!(shown["diagnostics"]["clipping"]["clips"]["walk"]["exportedReview"],report["diagnostics"]["clipping"]["clips"]["walk"]["exportedReview"]);
    assert_eq!(shown["diagnostics"]["clipping"]["clips"]["idle"]["events"],json!([]));
    assert_eq!(shown["diagnostics"]["deformation"],report["diagnostics"]["deformation"]);
    assert_eq!(report,copy);
    // If a future caller has an event with no matching flag, retain all events.
    let mut not_duplicated = report;
    not_duplicated["flags"].as_array_mut().unwrap().pop();
    let shown = printed_check(&not_duplicated,&Value::Null,json!([]),Value::Null);
    assert_eq!(shown["diagnostics"]["clipping"]["clips"]["walk"]["events"],not_duplicated["diagnostics"]["clipping"]["clips"]["walk"]["events"]);
}

#[cfg(test)]
#[test]
fn printed_check_retains_findings_and_unmeasured_status_without_mutating_report() {
    let warning = json!({"severity":"warning","blocking":false,"clip":"walk","foot":"paw_L","time":0.5,"value":0.1});
    let error = json!({"severity":"error","blocking":true,"clip":"walk","bone":"hip","time":1.0,"reason":"limit"});
    let info = json!({"severity":"info","clip":"walk","bone":"hip","time":0.3});
    let unavailable = json!({"state":"unavailable","limb":"paw_L","lod":0,"reason":"insufficientLodSupport"});
    let skipped = json!({"state":"notApplicable","limb":"paw_R","lod":0,"reason":"noGroundedSamples"});
    let report = json!({"gates":{"behavior":{"jointLimitContract":{"status":"partial","sourceMatch":false,
        "sourceMismatchReason":"mismatch","clips":{"walk":{"rows":[error.clone(),info.clone()]}}},
        "clips":{"walk":{"findings":[warning.clone(),error.clone(),info],"jointLimitStatus":"partial",
            "sampling":{"keysBetweenSamples":1},"ground":{"status":"partial","unmeasuredSupports":[{"key":"paw_R"}],
            "supportNote":"unmeasured","support":{"status":"unavailable","reason":"missing markers","samples":[1,2,3]}}}}}},
        "game":{"deformedContacts":[unavailable.clone(),skipped]}});
    let original = report.clone();
    let shown = printed_check(&report,&json!({"report":"full.report.json"}),json!([]),json!(false));
    assert_eq!(shown["behavior"]["clips"]["walk"]["findings"],json!([warning,error]));
    assert_eq!(shown["behavior"]["clips"]["walk"]["ground"]["status"],"partial");
    assert_eq!(shown["behavior"]["clips"]["walk"]["ground"]["support"]["reason"],"missing markers");
    assert_eq!(shown["behavior"]["clips"]["walk"]["ground"]["unmeasuredSupports"],json!([{"key":"paw_R"}]));
    assert_eq!(shown["behavior"]["clips"]["walk"]["sampling"]["keysBetweenSamples"],1);
    assert_eq!(shown["behavior"]["jointLimitContract"]["sourceMatch"],false);
    assert_eq!(shown["behavior"]["jointLimitContract"]["sourceMismatchReason"],"mismatch");
    assert_eq!(shown["deformedContacts"],json!([unavailable]));
    assert_eq!(shown["deformedContactsNotApplicable"]["rows"],1);
    assert_eq!(shown["report"],"full.report.json");
    assert_eq!(report,original);
    assert!(printed_check(&Value::Null,&Value::Null,json!([]),Value::Null)["behavior"].is_null());
}

fn source(a: &Args, with_clips: bool) -> Result<Source> {
    match a.get("glb") {
        Some(g) => {
            let src=Source::from_glb(Path::new(g),a.lod()?.unwrap_or(0))?;
            match a.get("scene-recipe"){Some(p)=>src.with_scene_recipe(&Recipe::load(Path::new(p))?),None=>Ok(src)}
        },
        None => {
            need(a.pos.len() == 1 && a.get("scene-recipe").is_none(), "needs RECIPE.json or --glb FILE.glb; --scene-recipe is for GLB")?;
            let only = a.get("clip").map(|name| vec![name.to_owned()]).or_else(|| a.list("clips"));
            Source::from_recipe_selected(&Recipe::load(Path::new(&a.pos[0]))?, a.num("voxel")?, with_clips, only.as_deref())
        }
    }
}

pub fn dispatch(argv: &[String]) -> Result<Value> {
    if argv.is_empty() { bail!("{}", crate::actions::usage()); }
    crate::actions::accept(argv)?;
    let mut result = run_command(argv)?;
    if let Some(path) = argv.split_first().and_then(|(cmd, rest)| warned_recipe(cmd, &Args::parse(rest))) {
        attach_warnings(&mut result, &path);
    }
    Ok(result)
}

/// The recipe a command reads (or, for apply, writes) whose ignored input
/// is reported alongside the result.
fn warned_recipe(cmd: &str, a: &Args) -> Option<String> {
    let first = a.pos.first().cloned();
    match cmd {
        "build" | "check" => first,
        "render" if a.get("glb").is_none() => first,
        "describe" if a.get("part").is_none() && !a.flag("generators") && !a.flag("skin") && !a.flag("examples") => first.or_else(|| a.get("motion").map(String::from)),
        "rig" if a.pos.first().map(String::as_str) == Some("resolve") => a.pos.get(1).cloned(),
        "apply" => a.get("out").map(String::from),
        _ => None,
    }
}

/// Add `warnings` about the recipe. Warnings
/// never change the result, the files written or the exit status.
fn attach_warnings(result: &mut Value, path: &str) {
    let Ok(raw) = read_json(path) else { return };
    let mut found = gb_core::recipe::recipe_warnings(&raw);
    found.extend(gb_rig::features::resolution_warnings(&raw));
    if found.is_empty() { return; }
    if let Some(o) = result.as_object_mut() {
        o.insert("warnings".into(), json!(found));
    }
}

fn fluid_args(a: &Args) -> Result<crate::touches::fluid::Args> {
    use crate::touches::fluid::Args as Fluid;
    let vector = |name: &str| -> Result<Option<gb_core::V3>> {
        a.get(name).map(|raw| {
            let v: Vec<f64> = raw.split(',').map(|v| v.parse::<f64>()).collect::<std::result::Result<_,_>>()
                .map_err(|_| anyhow!("--{name} needs X,Y,Z in metres per second"))?;
            let v: gb_core::V3 = v.try_into().map_err(|_| anyhow!("--{name} needs X,Y,Z in metres per second"))?;
            Ok(v)
        }).transpose()
    };
    let columns = a.get("columns").map(|v| v.parse::<usize>().map_err(|_| anyhow!("--columns needs a whole number"))).transpose()?
        .unwrap_or(if a.pos.first().map(String::as_str) == Some("swing") { gb_rig::mass::COLUMNS } else { 120 });
    let f = Fluid {clip:a.get("clip").unwrap().into(),medium:a.get("medium").unwrap().into(),
        density:a.num("density")?,normal:a.num("normal")?,tangent:a.num("tangent")?,
        flow:vector("flow")?.unwrap_or([0.0;3]),in_place:a.flag("in-place"),velocity:vector("velocity")?,
        from:a.num("from")?,to:a.num("to")?,columns,voxel:a.num("voxel")?};
    Ok(f)
}

fn run_command(argv: &[String]) -> Result<Value> {
    let (cmd, rest) = argv.split_first().context("no command")?;
    let a = Args::parse(rest);
    match cmd.as_str() {
        "preview" => {
            need(a.pos.len() == 1, "preview MODEL.glb --out VIEWER.html")?;
            let out = a.get("out").context("preview needs --out VIEWER.html")?;
            crate::preview::write(Path::new(&a.pos[0]), Path::new(out))
        }
        "mount" => {
            need(a.pos.len() == 3 && a.pos[0] == "review" && a.get("out").is_some(), "mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.num("voxel")?, ..Default::default() })?;
            let uids: Vec<String> = a.pos[2].split(',').filter(|s| !s.is_empty()).map(String::from).collect();
            let plane = a.get("plane").map(crate::mount_review::parse_plane).transpose()?;
            crate::mount_review::review(&asset, &uids, plane, Path::new(a.get("out").unwrap()))
        }
        "motion" => {
            if a.pos.first().map(String::as_str)==Some("glb-capture-inspect") {
                need(a.pos.len()==2,"motion glb-capture-inspect FILE.glb")?;
                return crate::glb_observations::inspect(Path::new(&a.pos[1]));
            }
            if a.pos.first().map(String::as_str)==Some("glb-observations") {
                need(a.pos.len()==2 && a.get("map").is_some() && a.get("out").is_some(),"motion glb-observations FILE.glb --map MAP.json --out OBSERVATIONS.json")?;
                return crate::glb_observations::observations(Path::new(&a.pos[1]),Path::new(a.get("map").unwrap()),Path::new(a.get("out").unwrap()));
            }
            if a.pos.first().map(String::as_str)==Some("c3d-inspect") {
                need(a.pos.len()==2,"motion c3d-inspect FILE.c3d")?;
                return crate::c3d::inspect(Path::new(&a.pos[1]));
            }
            if a.pos.first().map(String::as_str)==Some("c3d-observations") {
                need(a.pos.len()==2 && a.get("map").is_some() && a.get("out").is_some(),"motion c3d-observations FILE.c3d --map MAP.json --out OBSERVATIONS.json")?;
                return crate::c3d::observations(Path::new(&a.pos[1]),Path::new(a.get("map").unwrap()),Path::new(a.get("out").unwrap()));
            }
            if a.pos.first().map(String::as_str)==Some("bvh-inspect") {
                need(a.pos.len()==2,"motion bvh-inspect FILE.bvh")?;
                return crate::bvh::inspect(Path::new(&a.pos[1]));
            }
            if a.pos.first().map(String::as_str)==Some("bvh-observations") {
                need(a.pos.len()==2 && a.get("map").is_some() && a.get("out").is_some(),"motion bvh-observations FILE.bvh --map MAP.json --out OBSERVATIONS.json")?;
                return crate::bvh::observations(Path::new(&a.pos[1]),Path::new(a.get("map").unwrap()),Path::new(a.get("out").unwrap()));
            }
            if a.pos.first().map(String::as_str) == Some("fit") {
                need(a.pos.len()==2 && a.get("observations").is_some() && a.get("out").is_some(),
                    "motion fit RECIPE --observations FILE.json --out DIR")?;
                return crate::landmark_fit::command(&Recipe::load(Path::new(&a.pos[1]))?,Path::new(a.get("observations").unwrap()),Path::new(a.get("out").unwrap()));
            }
            if a.pos.first().map(String::as_str) == Some("list") {
                need(a.pos.len() == 2, "motion list RECIPE")?;
                return crate::playable::list(&Recipe::load(Path::new(&a.pos[1]))?);
            }
            if a.pos.first().map(String::as_str)==Some("scene-query"){
                need(a.pos.len()==2,"motion scene-query RECIPE --clip NAME --object ID --face FACE --point U,V --time SEC")?;
                let point=a.get("point").context("--point U,V required")?.split(',').map(str::parse::<f64>).collect::<std::result::Result<Vec<_>,_>>()?;
                let point:[f64;2]=point.try_into().map_err(|_|anyhow!("--point needs U,V"))?;
                return crate::environment::query(&Recipe::load(Path::new(&a.pos[1]))?,a.get("clip").context("--clip required")?,a.get("object").context("--object required")?,a.get("face").context("--face required")?,point,a.num("time")?.context("--time required")?);
            }
            if a.pos.first().map(String::as_str)==Some("scene-audit"){
                need(a.pos.len()==2,"motion scene-audit GLB --recipe RECIPE --clip NAME")?;
                let glb=crate::render::read_glb_asset(Path::new(&a.pos[1]))?;
                let recipe=Recipe::load(Path::new(a.get("recipe").context("--recipe required")?))?;
                let report=crate::environment::audit(&glb,&recipe,a.get("clip").context("--clip required")?)?;
                if let Some(out)=a.get("out"){gb_core::file_access::write_data(out,serde_json::to_string_pretty(&report)?)?;}
                return Ok(crate::environment::summary(&report));
            }
            if a.pos.first().map(String::as_str) == Some("audit") {
                need(a.pos.len() == 2, "motion audit GLB [--recipe RECIPE] [--clips a,b] [--out FILE]")?;
                let glb = crate::render::read_glb_asset(Path::new(&a.pos[1]))?;
                let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                let report = crate::motion_audit::audit(&glb, recipe.as_ref(), a.list("clips"), &Default::default())?;
                if let Some(out) = a.get("out") { gb_core::file_access::write_data(out, serde_json::to_string_pretty(&report)?)?; }
                return Ok(report);
            }
            if a.pos.first().map(String::as_str) == Some("samples") {
                need(a.pos.len() == 2 && a.get("out").is_some(), "motion samples GLB --out FILE [--clips a,b] [--every N]")?;
                let glb = crate::render::read_glb_asset(Path::new(&a.pos[1]))?;
                let every = a.get("every").map(|v| v.parse()).transpose()?.unwrap_or(16);
                let report = crate::motion_audit::samples(&glb, a.list("clips"), every)?;
                gb_core::file_access::write_data(a.get("out").unwrap(), serde_json::to_string(&report)?)?;
                return Ok(json!({"out":a.get("out"),"clips":report["clips"].as_array().map(|c| c.len()),"lods":report["lods"]}));
            }
            if a.pos.first().map(String::as_str) == Some("deform") {
                need(a.pos.len() == 2, "motion deform GLB [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE] | --diagnose DIR [--recipe R] [--lod N] [--like DIAGNOSIS.json]")?;
                let glb = crate::render::read_glb_asset(Path::new(&a.pos[1]))?;
                let before = a.get("against").map(|p| crate::render::read_glb_asset(Path::new(p))).transpose()?;
                let bones = a.list("bones");
                if let Some(dir) = a.get("diagnose") {
                    let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                    let like = a.get("like").map(read_json).transpose()?;
                    let lod = a.lod()?;
                    return crate::motion_diagnose::diagnose(&glb, recipe.as_ref(), a.list("clips"), bones.as_deref(), lod, like.as_ref(), Path::new(dir));
                }
                let report = crate::motion_audit::deformation(&glb, a.list("clips"), bones.as_deref(), before.as_ref())?;
                if let Some(out) = a.get("out") { gb_core::file_access::write_data(out, serde_json::to_string_pretty(&report)?)?; }
                return Ok(report);
            }
            if a.pos.first().map(String::as_str) == Some("touch") {
                use crate::touches::{command, Args as Touch, USAGE};
                need(a.pos.len() == 2, USAGE)?;
                let lod = if a.get("lod") == Some("all") { None } else { a.lod()? };
                let t = Touch { between: a.all("between"), clips: a.list("clips"), from: a.num("from")?, to: a.num("to")?, lod, every_lod: a.get("lod") == Some("all"),
                    seat: a.num("seat")?, tolerance: a.num("tolerance")?, voxel: a.num("voxel")?, video: a.flag("video") };
                if a.flag("list") {
                    need(t.between.is_empty() && t.clips.is_none() && t.from.is_none() && t.to.is_none()
                        && t.seat.is_none() && t.tolerance.is_none() && !t.video
                        && a.get("like").is_none() && a.get("out").is_none(),
                        "--list only discovers names; use --lod, --recipe or --voxel with it, not contact measurement or output options")?;
                    let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                    return crate::touches::list(Path::new(&a.pos[1]), recipe, &t);
                }
                need(!t.video || a.get("out").is_some(), "--video needs --out DIR to write to")?;
                let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                let like = a.get("like").map(read_json).transpose()?;
                let report = command(Path::new(&a.pos[1]), recipe, &t, like.as_ref(), a.get("out").map(Path::new))?;
                return Ok(if t.between.is_empty() && like.is_none() { printed_touch(report) } else { report });
            }
            if a.pos.first().map(String::as_str) == Some("swing") {
                use crate::touches::swing::{command, Args as Swing};
                let fluid = a.get("medium").map(|_| fluid_args(&a)).transpose()?;
                need(fluid.is_some() || !a.flag("in-place") && ["density", "normal", "tangent", "flow", "velocity", "columns"].into_iter().all(|k| a.get(k).is_none()),
                    "fluid settings need --medium water|air")?;
                let s = Swing { clip: a.get("clip").unwrap().into(), parts: a.list("part").unwrap_or_default(), freq: a.num("freq")?, damping: a.num("damping")?, most: a.num("most")?, limp: a.flag("limp"), held: a.list("held").unwrap_or_default(), within: a.num("within")?,
                    id: a.get("id").map(String::from), voxel: a.num("voxel")?, hits: a.list("hits").unwrap_or_default(), gap: a.num("gap")?, friction: a.num("friction")?, fluid };
                need(s.fluid.is_none() || s.held.is_empty(), "--held and fluid swing (--medium) cannot be combined")?;
                need(s.parts.is_empty() != s.held.is_empty(), "motion swing takes --part for what swings, or --held for what the whole body hangs from or stands on, and one of the two")?;
                need(s.within.is_none_or(|w| w > 0.0) && (s.within.is_none() || !s.held.is_empty()), "--within is metres above 0, and goes with --held")?;
                need(s.held.is_empty() || s.hits.is_empty(), "--hits goes with --part. Nothing pushes back yet on a body that is held, so leave it out")?;
                need(s.freq.is_none_or(|f| f > 0.0 && f <= 30.0), "--freq is swings in a second, above 0 and up to 30. For something that nothing holds up, use --limp")?;
                need(s.damping.is_none_or(|d| (0.02..=5.0).contains(&d)), "--damping is 0.02 to 5: 0.1 swings on, 1 comes to rest without passing it")?;
                need(s.most.is_none_or(|m| m > 0.0 && m <= 170.0), "--most is degrees, up to 170")?;
                need(!s.hits.is_empty() || s.gap.is_none() && s.friction.is_none(), "--gap and --friction say how it meets what --hits names, so give --hits too")?;
                need(s.friction.is_none_or(|f| (0.0..=2.0).contains(&f)), "--friction is 0 to 2: 0.1 is wet ice, 0.5 dry skin, 1 rubber")?;
                need(!(s.limp && s.freq.is_some()), "--limp means that no spring holds it up, so it takes no --freq")?;
                return command(Path::new(&a.pos[1]), &s, a.get("out").map(Path::new));
            }
            if a.pos.first().map(String::as_str) == Some("balance") {
                use crate::touches::balance::{command, Args as Balance};
                let b = Balance { clip: a.get("clip").unwrap().into(), held: a.list("held").unwrap_or_default(), friction: a.num("friction")?, over: a.num("over")?, voxel: a.num("voxel")? };
                need(b.friction.is_none_or(|f| (0.0..=2.0).contains(&f)), "--friction is 0 to 2: 0.1 is wet ice, 0.5 dry skin, 1 rubber")?;
                need(b.over.is_none_or(|o| o > 0.0 && o <= 2.0), "--over is seconds, above 0 and up to 2")?;
                return command(Path::new(&a.pos[1]), &b, a.get("out").map(Path::new));
            }
            if a.pos.first().map(String::as_str) == Some("fluid") {
                use crate::touches::fluid::command;
                let f = fluid_args(&a)?;
                return command(Path::new(&a.pos[1]),&f,a.get("out").map(Path::new));
            }
            if a.pos.first().map(String::as_str) == Some("clear") {
                use crate::touches::clear::{command, Args as Clear, USAGE};
                need(a.pos.len() == 2 && a.get("clip").is_some(), USAGE)?;
                let ends = a.get("ends").unwrap_or("keep");
                need(["keep", "free"].contains(&ends), "--ends is keep or free")?;
                let c = Clear { clip: a.get("clip").unwrap().into(), between: a.all("between"), from: a.num("from")?, to: a.num("to")?, joints: a.list("joints").unwrap_or_default(), keep: a.list("keep").unwrap_or_default(),
                    most: a.num("most")?, gap: a.num("gap")?, ease: a.num("ease")?, free_ends: ends == "free", id: a.get("id").map(String::from), voxel: a.num("voxel")?, video: a.flag("video") };
                need(!c.video || a.get("out").is_some(), "--video needs --out DIR to write to")?;
                need(c.most.is_none_or(|m| m > 0.0 && m <= 90.0), "--most is degrees, up to 90")?;
                need(c.gap.is_none_or(|g| g >= 0.0) && c.ease.is_none_or(|e| e >= 0.0), "--gap and --ease can't be less than 0")?;
                return command(Path::new(&a.pos[1]), &c, a.get("out").map(Path::new));
            }
            if a.pos.first().map(String::as_str) == Some("mend") {
                use crate::touches::mend::{command, Args as Mend, USAGE};
                need(a.pos.len() == 2 && a.get("clip").is_some(), USAGE)?;
                let shapes = a.get("shapes").map(|n| n.parse::<usize>().ok().filter(|n| (1..=6).contains(n)).ok_or_else(|| anyhow!("--shapes is 1 to 6, got {n}"))).transpose()?.unwrap_or(3);
                let m = Mend { clip: a.get("clip").unwrap().into(), bone: a.get("bone").map(String::from), between: a.get("between").map(String::from), from: a.num("from")?, to: a.num("to")?, shapes, form: a.flag("form"), id: a.get("id").map(String::from), voxel: a.num("voxel")? };
                return command(Path::new(&a.pos[1]), &m, a.get("out").map(Path::new));
            }
            need(a.pos.len() == 2 && a.pos[0] == "plan", "motion plan|audit|samples|deform|touch|balance|fluid|swing|clear|mend ...")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            let asset = gb_rig::assemble(&recipe, &Default::default())?;
            if asset.layout.spine.is_none() { return Ok(json!({"clips":gb_motion::core_body::plan(&asset,&recipe,a.list("clips").as_deref(),a.flag("strict"))?})); }
            let scale = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
            let mut plan = gb_motion::dispatch::plan(&asset, &recipe, a.list("clips").as_deref(), a.flag("strict"))?;
            for clip in plan["clips"].as_array_mut().into_iter().flatten() {
                if let Some(speed) = clip["schedule"]["speed"].as_f64() {
                    clip["schedule"]["speedMetersPerSecond"] = json!(speed * scale);
                }
            }
            plan["metersPerUnit"] = json!(scale);
            Ok(plan)
        }
        "rig" => {
            need(
                a.pos.len() == 2,
                "rig resolve|reach|mass|inspect|fit|edit|pose|optimize RECIPE --out PATH",
            )?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            if a.pos[0]=="resolve" {
                let result = match (a.get("ops"), a.get("limb"), a.get("tip"), a.get("revision")) {
                    (None, None, None, None) => crate::resolve::resolve(&recipe, None)?,
                    (None, Some(uid), Some(tip), Some(rev)) => {
                        let tip = if tip.ends_with(".json") { read_json(tip)? } else { json!(tip) };
                        crate::resolve::resolve(&recipe, Some((uid, &tip, rev)))?
                    },
                    (Some(path), None, None, Some(rev)) => {
                        let ops = read_json(path)?;
                        crate::resolve::resolve_ops(&recipe, ops.as_array().context("rig.ops: expected an array of edits")?, rev)?
                    }
                    _ => bail!("rig.edit: use --ops FILE or --limb UID --tip ID|TIP.json with --revision SHA"),
                };
                if let Some(out)=a.get("out"){
                    if result["applicable"] == false {
                        bail!("rig.invalidEdit: {}", result["diagnostics"]);
                    }
                    let candidate=result.get("candidate").context("--out requires a validated change")?;
                    let source=Recipe::load(Path::new(&a.pos[1]))?;
                    need(crate::resolve::revision(&source)?==result["sourceRevision"],"rig.stale: re-run resolve")?;
                    gb_core::file_access::write_new_data(out, crate::jsfmt::pretty(candidate)+"\n")?;
                }
                return Ok(result);
            }
            if a.pos[0] == "mass" {
                let asset = gb_rig::assemble(&recipe, &Default::default())?;
                let scale = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
                let across = a.get("columns").map(|n| n.parse::<usize>().ok().filter(|n| (20..=1000).contains(n)).ok_or_else(|| anyhow!("--columns is 20 to 1000, got {n}"))).transpose()?;
                return gb_rig::mass::report(&asset, &recipe, scale, across.unwrap_or(gb_rig::mass::COLUMNS));
            }
            if a.pos[0] == "reach" {
                let spec = read_json(a.get("spec").context("rig reach needs --spec REACH.json")?)?;
                return crate::reach::reach(&recipe, &spec);
            }
            let out = Path::new(a.get("out").context("rig needs --out PATH")?);
            match a.pos[0].as_str() {
                "inspect" if a.flag("map-only") => {
                    anyhow::ensure!(a.get("top").is_none(), "--top is for articulation sweeps; use --joints to filter the map");
                    crate::rig_inspect::joint_map(&recipe, out, a.list("joints"))
                },
                "inspect" => crate::rig_inspect::inspect(
                    &recipe,
                    out,
                    a.list("joints"),
                    a.get("top")
                        .unwrap_or("4")
                        .parse()
                        .context("expected integer --top")?,
                ),
                "fit" => crate::rig_fit::fit(
                    &recipe, Path::new(a.get("spec").context("rig fit needs --spec FIT.json")?), out,
                ),
                "pose" => crate::rig_pose::pose(
                    &recipe,
                    &read_json(a.get("spec").context("rig pose needs --spec POSES.json")?)?,
                    out,
                ),
                "edit" => {
                    let delta = a
                        .get("delta")
                        .context("rig edit needs --delta x,y,z")?
                        .split(',')
                        .map(|x| x.trim().parse::<f64>())
                        .collect::<Result<Vec<_>, _>>()?;
                    let delta = delta
                        .try_into()
                        .map_err(|_| anyhow!("expected --delta x,y,z"))?;
                    crate::rig_edit::edit(
                        &recipe,
                        a.get("mode")
                            .context("expected --mode construct or pivot")?,
                        a.get("bone").context("expected --bone NAME")?,
                        delta,
                        a.flag("mirror"),
                        out,
                    )
                }
                "optimize" => {
                    need(
                        a.get("preserve-shape").is_none(),
                        "--preserve-shape takes no value. Shape preservation is always on",
                    )?;
                    crate::rig_optimize::optimize(
                        &recipe,
                        out,
                        a.list("joints"),
                        a.get("rounds")
                            .unwrap_or("1")
                            .parse()
                            .context("expected integer --rounds")?,
                    )
                }
                _ => bail!("unknown rig operation, use inspect, fit, edit, pose or optimize"),
            }
        }

        "inspect" => {
            need(a.pos.len() == 1, "inspect needs RECIPE")?;
            if let Some(glb)=a.get("glb"){ return crate::playback::inspect(&Recipe::load(Path::new(&a.pos[0]))?,Path::new(glb),Path::new(a.get("out").context("inspect needs --out DIR")?),a.list("clips"),a.flag("video")); }
            let recipe = Recipe::load(Path::new(&a.pos[0]))?;
            let top = a
                .get("top")
                .unwrap_or("4")
                .parse::<usize>()
                .context("--top needs an integer")?;
            crate::inspect::inspect(
                &recipe,
                Path::new(a.get("out").context("inspect needs --out DIR")?),
                a.list("clips"),
                top,
            )
        }
        "preset" => {
            if a.pos == ["list"] {
                let dir = crate::project::folder(a.get("project"))?.join("presets");
                let mut files = vec![];
                for entry in gb_core::file_access::read_dir(&dir)? {
                    let path = entry?.path();
                    if gb_core::file_access::is_file(&path) && path.extension().is_some_and(|e| e == "json") {
                        files.push(path);
                    }
                }
                files.sort();
                return Ok(json!({"folder":dir,"presets":files}));
            }
            if a.pos.first().is_some_and(|p| p == "search") {
                let dir = crate::project::folder(a.get("project"))?.join("presets");
                let fits = a.get("fits").map(|f| -> Result<(&str, f64)> {
                    let (k, v) = f.split_once('=').context("--fits NAME=VALUE")?;
                    Ok((k, v.parse().context("--fits NAME=VALUE needs a number")?))
                }).transpose()?;
                return crate::components::search(&dir, &a.pos[1..].join(" "), a.get("socket"), fits);
            }
            if a.pos.first().is_some_and(|p| p == "sample") {
                need(a.pos.len() == 3, "preset sample RECIPE PRESET --out FILE [--uid ROOT] [--lods N,N,N]")?;
                let recipe = Recipe::load(Path::new(&a.pos[1]))?;
                let preset = read_json(&a.pos[2])?;
                need(preset["kind"] == "component", "preset sample takes a component preset")?;
                let tris = a.list("lods").map(|l| l.iter().map(|t| t.parse::<usize>()).collect::<std::result::Result<Vec<_>, _>>()).transpose()?
                    .unwrap_or_else(|| vec![20000, 8000, 3000]);
                let (sampled, mut rows) = crate::components::sample(&recipe, &preset, a.get("uid"), &tris)?;
                // Comparison renders: each sample that applies, in the same views,
                // one folder per input value.
                if let Some(dir) = a.get("renders") {
                    let views = a.list("views").unwrap_or_else(|| vec!["side".into(), "top".into()]);
                    let stems: Vec<_> = rows.iter().filter(|r| r.get("error").is_none())
                        .map(|r| format!("{}={}", r["input"].as_str().unwrap(), r["value"].as_f64().unwrap())).collect();
                    let leaves = crate::portable_name::names(&stems, "", 255);
                    for (row, leaf) in rows.iter_mut().filter(|r| r.get("error").is_none()).zip(leaves) {
                        let (k, v) = (row["input"].as_str().unwrap().to_string(), row["value"].as_f64().unwrap());
                        let (next, _) = crate::components::apply(&recipe, &preset, a.get("uid"), &json!({k.clone(): v}))?;
                        let src = Source::from_recipe(&Recipe::from_value(next)?, None, false)?;
                        let ra = RenderArgs { width: 600, height: 400, views: views.clone(), ..Default::default() };
                        let out = Path::new(dir).join(leaf);
                        row["renders"] = render_views(&src, &out, &ra, "")?["contactSheet"].clone();
                    }
                }
                let out = a.get("out").context("preset sample needs --out FILE (a new preset)")?;
                gb_core::file_access::write_new_data(out, crate::jsfmt::pretty(&sampled)+"\n").context("choose a fresh preset path")?;
                return Ok(json!({"preset": out, "samples": rows, "inputs": sampled["inputs"]}));
            }
            if a.pos.first().is_some_and(|p| p == "status") {
                need(a.pos.len() > 1, "preset status RECIPE|DIR ...")?;
                let dir = crate::project::folder(a.get("project"))?.join("presets");
                let mut files: Vec<PathBuf> = vec![];
                for p in a.pos[1..].iter().map(PathBuf::from) {
                    if !gb_core::file_access::is_dir(&p) { files.push(p); continue; }
                    let mut inside: Vec<PathBuf> = gb_core::file_access::read_dir(&p)?.filter_map(|e| Some(e.ok()?.path())).filter(|p| gb_core::file_access::is_file(p) && p.extension().is_some_and(|e| e == "json")).collect();
                    inside.sort();
                    files.extend(inside);
                }
                let mut rows = vec![];
                for f in &files {
                    let recipe: Value = read_json(&f.to_string_lossy())?;
                    if recipe["presets"].as_array().is_none_or(|r| r.is_empty()) { continue; }
                    let (copies, _) = crate::updates::compare(&recipe, &dir, None, false).with_context(|| f.display().to_string())?;
                    rows.push(json!({"recipe": f, "behind": copies.iter().any(|c| c["state"] == "behind" || c["state"] == "blocked"), "copies": copies}));
                }
                return Ok(json!({"looked": files.len(), "recipes": rows}));
            }
            if a.pos.first().is_some_and(|p| p == "update") {
                need(a.pos.len() == 2, "preset update RECIPE [--uid UID] [--out NEXT]")?;
                let recipe = Recipe::load(Path::new(&a.pos[1]))?;
                let dir = crate::project::folder(a.get("project"))?.join("presets");
                let (copies, next) = crate::updates::compare(&recipe.0, &dir, a.get("uid"), true)?;
                let mut out = json!({"copies": copies, "written": false});
                match (a.get("out"), next) {
                    (Some(path), Some(next)) => {
                        gb_core::file_access::write_new_data(path, crate::jsfmt::pretty(&next)+"\n").context("choose a fresh output recipe path")?;
                        out["written"] = json!(true);
                        out["recipe"] = json!(path);
                    }
                    (Some(_), None) => out["note"] = json!("nothing to update, so no file was written"),
                    (None, Some(_)) => out["note"] = json!("a preview; add --out NEXT to write it"),
                    (None, None) => {}
                }
                return Ok(out);
            }
            need(
                a.pos.len() == 3,
                "preset derive KIND ID, preset apply RECIPE PRESET --out FILE, preset status RECIPE, preset update RECIPE, preset sample or preset search",
            )?;
            match a.pos[0].as_str() {
                "derive" => {
                    let (kind, id) = (&a.pos[1], &a.pos[2]);
                    let recipe = a
                        .get("recipe")
                        .map(|p| Recipe::load(Path::new(p)))
                        .transpose()?;
                    let out = match a.get("out") {
                        Some(path) => PathBuf::from(path),
                        None => {
                            crate::project::check_name(kind)?;
                            crate::project::check_name(id)?;
                            crate::project::folder(a.get("project"))?
                                .join("presets")
                                .join(format!("{kind}-{id}.json"))
                        }
                    };
                    crate::presets::derive(kind, id, recipe.as_ref(), &out, a.get("summary"), a.flag("replace"))
                }
                "apply" => {
                    let recipe = Recipe::load(Path::new(&a.pos[1]))?;
                    let inputs = a.get("inputs").map(serde_json::from_str::<Value>).transpose()?.unwrap_or(json!({}));
                    need(inputs.is_object(), "--inputs needs a JSON object")?;
                    let preset = read_json(&a.pos[2])?;
                    let (mut value, warnings) = crate::presets::apply_with(&recipe, &preset, a.get("uid"), &inputs)?;
                    // A preset of this project is remembered, so that a better version can be offered.
                    let from = gb_core::file_access::canonicalize(Path::new(&a.pos[2]))?;
                    let home = a.get("project").map(PathBuf::from).or_else(gb_core::file_access::project).or_else(|| std::env::var_os("GLOBBERATOR_PROJECT").map(PathBuf::from)).unwrap_or(std::env::current_dir()?);
                    let ours = gb_core::file_access::canonicalize(home.join(".globberator/presets")).is_ok_and(|h| from.parent() == Some(h.as_path()));
                    let row = if ours { crate::updates::row(&from.file_name().unwrap().to_string_lossy(), &preset, a.get("uid"), &inputs)? } else { None };
                    let tracked = row.is_some();
                    crate::updates::forget(&mut value, &preset, a.get("uid"));
                    if let Some(row) = row { crate::updates::record(&mut value, row); }
                    let out = a.get("out").context("preset apply needs --out FILE")?;
                    if let Some(parent) = Path::new(out).parent() {
                        gb_core::file_access::create_dir_all(parent)?;
                    }
                    gb_core::file_access::write_new_data(out, crate::jsfmt::pretty(&value)+"\n").context("choose a fresh output recipe path")?;
                    Ok(json!({"recipe":out, "warnings": warnings, "tracked": tracked}))
                }
                _ => bail!("preset derive, apply, status, update, sample, search or list"),
            }
        }
        "anatomy" => {
            need(a.pos.len() == 2 && a.pos[0] == "validate", "anatomy validate RECIPE")?;
            crate::anatomy::inspect(&Recipe::load(Path::new(&a.pos[1]))?, a.list("views").unwrap_or_default())
        }
        "reference" if a.pos.first().is_some_and(|x| x == "measure") => {
            let path = a.get("spec").context("reference measure needs --spec MEASURE.json")?;
            let mut spec = read_json(path)?;
            let image = spec["image"].as_str().context("expected image path")?;
            spec["image"] = json!(Path::new(path).parent().unwrap_or(Path::new(".")).join(image));
            crate::silhouette::measure(&spec)
        }
        "reference" if a.pos.first().is_some_and(|x| matches!(x.as_str(), "render" | "lock" | "compare" | "propose" | "overlay")) => reference_command(&a),
        "reference" => {
            let root = crate::project::folder(a.get("project"))?;
            match a.pos.first().map(String::as_str) {
                Some("list") => crate::project::list(&root),
                Some("use") if a.pos.len() == 2 => crate::project::select(&root, &a.pos[1]),
                Some("promote") if a.pos.len() == 2 => {
                    let dir = a
                        .get("dir")
                        .context("reference promote NAME needs --dir DELIVERY, the folder kept RECIPE --deliver wrote")?;
                    crate::project::promote(&root, Path::new(dir), &a.pos[1])
                }
                _ => bail!("reference list | use NAME | promote NAME --dir DELIVERY"),
            }
        }
        "study" | "optimize" => {
            need(a.pos.len() == 1, &format!("{cmd} needs RECIPE"))?;
            let recipe = Recipe::load(Path::new(&a.pos[0]))?;
            let file = a.get("spec").with_context(|| format!("{cmd} needs --spec FILE.json"))?;
            let spec = read_json(file)?;
            let out = Path::new(a.get("out").with_context(|| format!("{cmd} needs --out DIR"))?);
            if cmd == "study" {
                crate::study::run(&recipe, &spec, out, a.flag("draft"))
            } else {
                crate::optimize::optimize_from(&recipe, &spec, out, Path::new(file).parent().unwrap_or(Path::new(".")))
            }
        }

        "new" => {
            let out = a.get("out").ok_or_else(|| anyhow!("new needs --out RECIPE.json"))?;
            let t = a.get("template").unwrap_or(ops::DEFAULT_TEMPLATE);
            let r = ops::new_recipe(a.get("name").unwrap_or("Creature"), t)?;
            write_recipe(out, &r)?;
            let uids: Vec<Value> = r["limbs"].as_array().unwrap().iter().chain(r["parts"].as_array().unwrap()).map(|x| x["uid"].clone()).collect();
            let mut res = json!({"recipe": out, "template": t, "uids": uids});
            if a.get("template").is_none() {
                res["defaulted"] = json!(true);
                res["note"] = json!(format!("no --template given: wrote {t}, which has no limbs, parts or clips. \
                    Pass --template blank explicitly, or start from another recipe you own."));
            }
            Ok(res)
        }
        "describe" => {
            if a.flag("generators") { return Ok(ops::generator_list()); }
            if a.flag("skin") { return Ok(ops::describe_skin()); }
            if a.flag("examples") { return Ok(ops::describe_examples()); }
            if let Some(p) = a.get("part") { return ops::describe_part(p); }
            if let Some(r) = a.get("motion") {
                let recipe = Recipe::load(Path::new(r))?;
                let asset = gb_rig::assemble(&recipe, &Default::default())?;
                let graph = crate::resolve::graph(&recipe, &asset)?;
                return Ok(json!({
                    "clips": graph["actions"], "limbs": graph["limbs"], "joints": graph["joints"],
                    "contacts": graph["contacts"], "restFrame": graph["restFrame"], "authoring": motion_authoring(),
                    "jointIntent": "All anatomical joints default to zero allowed motion until a range and axis are declared. Use rig resolve to inspect the resolved ranges."
                }));

            }
            need(a.pos.len() == 1, "describe needs --part ID, --generators or RECIPE.json")?;
            let name = &a.pos[0];
            let raw = read_json(name).map_err(|e| {
                // Only an actual missing file with a known bare generator
                // name merits a hint. Preserve all real file errors and never
                // reinterpret the recipe argument as a part automatically.
                if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                    && ops::describe_part(name).is_ok() {
                    e.context(format!("To describe the generator rather than a recipe file, use globberator describe --part {name}"))
                } else { e }
            })?;
            ops::describe_recipe(&Recipe::from_value(raw)?)
        }
        "surface" => {
            need(a.pos.len() == 4, "surface needs RECIPE.json X Y Z")?;
            let p: Vec<f64> = a.pos[1..].iter().map(|s| s.parse::<f64>()).collect::<Result<_, _>>()?;
            ops::surface_point(&Recipe::from_value(read_json(&a.pos[0])?)?, [p[0], p[1], p[2]])
        }
        "import" => {
            need(a.pos.len() == 1 && a.get("out").is_some(), "import needs FILE.glb|FILE.obj --out SHAPE.json")?;
            let file = Path::new(&a.pos[0]);
            let stem: String = file.file_stem().and_then(|s| s.to_str()).unwrap_or("mesh").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let (shape, mut report) = crate::import::import(file, &crate::import::Options { uid: a.get("uid").unwrap_or(&stem), node: a.get("node"), size: a.num("size")?, keep: a.flag("keep") })?;
            let out = a.get("out").unwrap();
            if let Some(d) = Path::new(out).parent() { if !d.as_os_str().is_empty() { gb_core::file_access::create_dir_all(d)?; } }
            gb_core::file_access::write_data(out, serde_json::to_string(&shape)? + "\n")?;
            report["shape"] = json!(out);
            Ok(report)
        }
        "glb" => {
            if a.pos.first().map(String::as_str) == Some("inspect") {
                need(a.pos.len() == 2, "glb inspect FILE.glb")?;
                return crate::glb_edit::inspect(Path::new(&a.pos[1]));
            }
            if a.pos.first().map(String::as_str) == Some("edit") {
                need(
                    a.pos.len() == 2 && a.get("out").is_some(),
                    "glb edit FILE.glb (--material INDEX [--base-color R,G,B] [--metallic M] [--roughness R] [--emissive R,G,B] | --spec EDITS.json) --out NEXT.glb",
                )?;
                let patches = if let Some(spec) = a.get("spec") {
                    need(
                        a.get("material").is_none()
                            && a.get("base-color").is_none()
                            && a.get("metallic").is_none()
                            && a.get("roughness").is_none()
                            && a.get("emissive").is_none(),
                        "use either --spec EDITS.json or direct --material flags, not both",
                    )?;
                    crate::glb_edit::parse_spec(&read_json(spec)?)?
                } else {
                    need(
                        a.get("material").is_some(),
                        "glb edit requires --material INDEX or --spec EDITS.json",
                    )?;
                    let material: usize = a
                        .get("material")
                        .unwrap()
                        .parse()
                        .map_err(|_| anyhow!("--material needs a nonnegative material index"))?;
                    let base_color_srgb = a
                        .get("base-color")
                        .map(|s| crate::glb_edit::parse_rgb(s, "base-color"))
                        .transpose()?;
                    let metallic = a
                        .get("metallic")
                        .map(|s| crate::glb_edit::parse_unit(s, "metallic"))
                        .transpose()?;
                    let roughness = a
                        .get("roughness")
                        .map(|s| crate::glb_edit::parse_unit(s, "roughness"))
                        .transpose()?;
                    let emissive_srgb = a
                        .get("emissive")
                        .map(|s| crate::glb_edit::parse_rgb(s, "emissive"))
                        .transpose()?;
                    vec![gb_gltf::MaterialPatch {
                        material,
                        base_color_srgb,
                        metallic,
                        roughness,
                        emissive_srgb,
                    }]
                };
                return crate::glb_edit::edit(Path::new(&a.pos[1]), &patches, Path::new(a.get("out").unwrap()));
            }
            bail!("glb inspect|edit FILE.glb ...")
        }
        "attach" => {
            need(a.pos.len() == 2 && a.get("out").is_some(), "attach needs RECIPE.json SHAPE.json --out NEXT.json")?;
            let bind = a.get("bind").map(|b| { let p: Vec<&str> = b.split(',').collect(); json!([p[0], p.get(1).copied().unwrap_or(""), p.get(2).and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0)]) });
            let w = ops::Where { uid: a.get("uid").map(String::from), u: a.num("u")?, theta: a.num("theta")?, depth: a.num("depth")?, bind, on: a.get("on").map(String::from), on_limb: a.get("on-limb").map(String::from), socket: a.get("socket").map(String::from) };
            let (r, change) = ops::attach_item(&read_json(&a.pos[0])?, &read_json(&a.pos[1])?, &w)?;
            let out = a.get("out").unwrap();
            write_recipe(out, &r)?;
            let mut v = json!({"recipe": out});
            for (k, x) in change.as_object().unwrap() { v[k] = x.clone(); }
            Ok(v)
        }
        "apply" => {
            need(a.pos.len() == 2 && a.get("out").is_some(), "apply needs RECIPE.json OPS.json --out NEXT.json")?;
            let (r, changes) = ops::apply_ops(&read_json(&a.pos[0])?, &ops_list(&read_json(&a.pos[1])?))?;
            let out = a.get("out").unwrap();
            write_recipe(out, &r)?;
            Ok(json!({"recipe": out, "changes": changes}))
        }
        "check" if a.get("glb").is_some() => {
            need(a.pos.is_empty(), "check takes RECIPE.json or --glb FILE.glb, not both")?;
            for k in ["against", "references", "texture-padding"] { need(a.get(k).is_none(), &format!("--{k} needs a recipe check, not --glb"))?; }
            let glb = Path::new(a.get("glb").unwrap());
            let mut v = crate::check_file::check(glb, &a.list("clips").unwrap_or_default())?;
            if let Some(out) = a.get("out") {
                gb_core::file_access::create_dir_all(out)?;
                let stem = glb.file_stem().and_then(|s| s.to_str()).unwrap_or("file").to_owned();
                let leaf = crate::portable_name::names(&[stem], ".check.json", 255).remove(0);
                let at = Path::new(out).join(leaf);
                gb_core::file_access::write_data(&at, serde_json::to_string_pretty(&v)?)?;
                v["report"] = json!(at.display().to_string());
            }
            Ok(v)
        }
        "check" if a.pos.is_empty() && a.flag("list") => {
            need(a.get("texture-padding").is_none(), "--texture-padding needs a recipe check, not a check list")?;
            Ok(crate::checks::list())
        },
        "check" if a.get("list").is_some() => bail!("write check RECIPE.json --list, with the recipe first"),
        "check" if a.flag("list") => {
            // What is already known about this version, without checking it.
            need(a.pos.len() == 1, "check --list takes one RECIPE.json, or nothing")?;
            let scratch = gb_core::file_access::ScratchDir::new(&gb_core::file_access::temp_dir())?;
            let mut opts = build_options(&a)?;
            opts.checks = crate::checks::Plan::of(None, false)?.looking();
            let v = write_build(&Recipe::load(Path::new(&a.pos[0]))?, &opts, scratch.path(), None, true, false)?;
            Ok(json!({"checks": v["checks"]}))
        }
        "build" | "check" => {
            need(a.pos.len() == 1, &format!("{cmd} needs RECIPE.json"))?;
            let scratch = if cmd == "check" && a.get("out").is_none() { Some(crate::check_output::CheckOutput::new()?) } else { None };
            let out = match (a.get("out"), &scratch) { (Some(o), _) => PathBuf::from(o), (None, Some(dir)) => dir.path().to_path_buf(), _ => bail!("build needs --out DIR") };
            let result = (|| -> Result<Value> {
                let recipe = Recipe::load(Path::new(&a.pos[0]))?;
                let mut opts = build_options(&a)?;
                let checking = cmd == "check" || a.flag("check");
                need(!a.flag("only"), "--only needs the names of checks; check --list shows them")?;
                need(a.get("only").is_none() || checking && a.get("against").is_none(), "--only works with check, and without --against, which compares whole checks")?;
                opts.checks = if checking { crate::checks::Plan::of(a.list("only"), a.flag("fresh"))? } else { crate::checks::Plan::none() };
                need(a.get("against").is_none() || a.get("references").is_none() && cmd == "check", "--against works with check, and without --references")?;
                // Read first: the earlier check may be in the folder this one writes to.
                let earlier = a.get("against").map(|p| crate::delta::Checked::baseline(Path::new(p))).transpose()?;
                let v = write_build(&recipe, &opts, &out, a.get("name"), checking, a.flag("textures"))?;
                if cmd == "check" {
                    let report: Value = read_json(v["report"].as_str().unwrap())?;
                    if let Some(earlier) = &earlier {
                        let changes = crate::delta::compare(earlier, &crate::delta::Checked::load(Path::new(v["report"].as_str().unwrap()))?)?;
                        let mut printed = json!({"pass": report["gates"]["pass"], "checks": v["checks"], "changes": changes, "failures": crate::delta::failures(&report), "coverage": v["coverage"], "glb": v["glb"], "report": v["report"]});
                        without_witnesses(&mut printed);
                        return Ok(printed);
                    }
                    if let Some(lock) = a.get("references") {
                        // The exported GLB's top LOD against the locked references.
                        let lock = read_json(lock)?;
                        let glb = PathBuf::from(v["glb"].as_str().context("check wrote no GLB")?);
                        let subject = crate::reference::Subject::from_glb(&glb, 0)?;
                        let dir = out.join("reference");
                        // Design proportions as the build measured them, before export scaling.
                        let c = crate::reference::compare(&lock, &subject, &crate::reference::CompareArgs { out: Some(&dir), against: None, owners: None,
                            measured: report.get("restProportions").map(|p| (p, "the delivered build, before export scaling")),
                            reproduce: format!("globberator check {} --references {}", a.pos[0], a.get("references").unwrap()) })?;
                        let mut gates = report["gates"]["gates"].as_array().cloned().unwrap_or_default();
                        gates.push(crate::reference::gate(&c));
                        // Null when nothing failed but not every check ran.
                        let pass = if c["checks"]["pass"] == true { report["gates"]["pass"].clone() } else { json!(false) };
                        let mut printed = printed_check(&report, &v, json!(gates), pass);
                        printed["reference"] = json!({"report": c["report"], "findings": c["findings"]});
                        return Ok(printed);
                    }
                    return Ok(printed_check(&report, &v, report["gates"]["gates"].clone(), report["gates"]["pass"].clone()));
                }
                Ok(v)
            })();
            // The caller may inspect the successful check's returned files.
            if result.is_ok() { if let Some(scratch) = scratch { scratch.persist(); } }
            result
        }
        "keep" => {
            if a.pos.is_empty() { if let Some(dir) = a.get("check") { crate::keep::check(Path::new(dir))?; return Ok(Value::Null); } }
            need(a.pos.len() == 1, "keep needs RECIPE.json")?;
            crate::keep::keep(Path::new(&a.pos[0]), &a)
        }
        "kept" => {
            need(a.pos.len() == 1, "kept needs RECIPE.json")?;
            crate::keep::kept(Path::new(&a.pos[0]), &a)
        }
        "try" => {
            need((1..=2).contains(&a.pos.len()), "try needs RECIPE.json [OPS.json]")?;
            let path = Path::new(&a.pos[0]);
            let (width, height) = a.size((600, 400))?;
            let mut t = crate::try_edit::TryArgs { clip: a.get("clip").map(String::from), width, height, voxel: a.num("voxel")?, ..Default::default() };
            if let Some(v) = a.list("views") { need(!v.is_empty(), "--views needs at least one view")?; t.views = v; }
            if let Some(f) = a.frame_count()? { t.frames = f; }
            if let Some(p) = a.list("paths") { need(!p.is_empty() && t.clip.is_some(), "--paths needs --clip and at least one limb, part or bone")?; t.paths = p; if a.get("frames").is_none() { t.frames = 6; } }
            t.hold_still = a.get("hold-still").map(String::from);
            need(t.hold_still.is_none() || !t.paths.is_empty(), "--hold-still needs --paths")?;
            t.clock = a.flag("clock");
            need(!t.clock || t.clip.is_some() && (a.flag("compare") || a.get("against").is_some()), "--clock needs --clip, and --compare or --against")?;
            let out = a.get("out").map(PathBuf::from).unwrap_or_else(|| crate::try_edit::folder(path));
            if a.flag("watch") {
                need(a.pos.len() == 1 && a.get("against").is_none(), "try --watch takes only RECIPE.json: save the recipe to draw it")?;
                crate::try_edit::watch(path, &out, &t, a.flag("fine"), a.flag("compare"), &mut |v| {
                    use std::io::Write;
                    let mut o = std::io::stdout();
                    writeln!(o, "{v}")?;
                    Ok(o.flush()?)
                })?;
                return Ok(Value::Null);
            }
            let from = read_json(&a.pos[0])?;
            let (after, changes) = match a.pos.get(1) {
                Some(p) => { ops::apply_ops(&from, &ops_list(&read_json(p)?))? }
                None => (from.clone(), vec![]),
            };
            let before = match a.get("against") { Some(p) => Some(read_json(p)?), None if a.flag("compare") => { need(a.pos.len() == 2, "try --compare needs an edit: add OPS.json, or name the other recipe with --against")?; Some(from) } None => None };
            let drawn = crate::try_edit::Bench::default().draw(before.as_ref(), &after, &t, a.flag("fine"))?;
            crate::try_edit::save(&out, &after, &drawn, json!({"from": a.pos[0], "changes": changes}))
        }
        "lod" => {
            need(a.pos.len() == 2 && a.pos[0] == "review", "lod review needs GLB --out DIR")?;
            let parse_ints = |key: &str| -> Result<Option<Vec<usize>>> {
                a.get(key).map(|s| s.split(',').map(|v| v.parse::<usize>().with_context(|| format!("--{key} needs comma-separated integers"))).collect()).transpose()
            };
            let times = a.get("times").map(|s| s.split(',').map(|v| v.parse::<f64>().context("--times needs comma-separated seconds")).collect::<Result<Vec<_>>>()).transpose()?;
            crate::lod_review::review(crate::lod_review::Review {
                glb: Path::new(&a.pos[1]), reference: a.get("reference").map(Path::new),
                levels: parse_ints("levels")?, targets: parse_ints("targets")?,
                clip: a.get("clip"), times,
                views: a.list("views").unwrap_or_else(|| ["side","front","top"].map(String::from).to_vec()),
                size: a.size((600,400))?, out: Path::new(a.get("out").context("lod review needs --out DIR")?),
            })
        }
        "render" => {
            let out = a.get("out").ok_or_else(|| anyhow!("render needs --out DIR"))?;
            let (w, h) = a.size((1200, 800))?;
            let mut ra = RenderArgs { width: w, height: h, clip: a.get("clip").map(String::from), heat_bone: a.get("bone").map(String::from), wire: a.flag("wire"), ..Default::default() };
            if let Some(v) = a.list("views") { ra.views = v; }
            if let Some(f) = a.frame_count()? { ra.frames = f; }
            ra.validate_pictures()?;
            let src = source(&a, a.get("clip").is_some())?;
            need(a.get("scene-recipe").is_none()||src.has_scene(a.get("clip")),"--scene-recipe requires --clip naming a scene in that recipe")?;
            let prefix = a.get("lod").map(|l| format!("lod{l}_")).unwrap_or_default();
            render_views(&src, Path::new(out), &ra, &prefix)
        }
        "sculpt" => {
            need(a.pos.len() == 2 && ["list", "preview"].contains(&a.pos[0].as_str()), "sculpt needs list|preview RECIPE.json")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            if a.pos[0] == "list" {
                let lay = gb_rig::layout(&recipe)?;
                return Ok(json!({"ops": lay.sculpt_entries, "enabled": lay.sculpt.iter().map(|o| o.name.clone()).collect::<Vec<_>>()}));
            }
            let out = PathBuf::from(a.get("out").ok_or_else(|| anyhow!("sculpt preview needs --out DIR"))?);
            crate::sculpt::preview(&recipe, &out, a.get("op"), a.num("voxel")?, a.size((800, 600))?)
        }
        "rom" => {
            need(a.pos.len() == 1, "rom needs RECIPE.json")?;
            let out = PathBuf::from(a.get("out").ok_or_else(|| anyhow!("rom needs --out DIR"))?);
            let recipe = Recipe::load(Path::new(&a.pos[0]))?;
            let src = Source::from_recipe(&recipe, a.num("voxel")?, false)?;
            let top = a.num("top")?.unwrap_or(8.0) as usize;
            crate::rom::render(src, &recipe, &out, a.list("joints"), top)
        }
        "video" => {
            let out = a.get("out").ok_or_else(|| anyhow!("video needs --out FILE.mp4"))?;
            let src = source(&a, true)?;
            let clips = a.list("clips").unwrap_or_else(|| src.clip_names());
            if clips.is_empty() { bail!("no clips to record"); }
            let (w, h) = a.size((960, 540))?;
            render_video(&src, Path::new(out), &clips, a.get("view").unwrap_or("side"), a.num("seconds")?.unwrap_or(3.0), a.num("fps")?.unwrap_or(30.0), w, h, !a.flag("no-label"))
        }
        "guide" => Ok(json!({"guide": crate::guide::guide(Some(&rest.join(" ")))?})),
        "help" => Ok(json!({"help": crate::actions::help(&a.pos.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>())?})),
        "find" => crate::actions::find(&a.pos.join(" "), a.num("most")?.map_or(5, |n| n as usize), a.get("kind"), a.get("reads")),
        other => bail!("unknown command {other:?}"),
    }
}

/// Motion authoring help, shown alongside the actual rig.
fn motion_authoring() -> Value {
    json!({
        "rig": "Use the actual bones, their axes and allowed ranges, contacts and limb chains. Motion is authored per asset; clip names do not select any motion generator.",
        "include": "Declare every clip in motion.clips. motion.include or --clips selects a subset; omitted means all declarations. No declarations means a rigged mesh without animation. Use expectations.clips to require deliverable clips, and motion list to inspect authored declarations.",
        "action": "motion.clips.NAME = {length: 1.6, loop: false, tracks: {TRACK: [[seconds, value], ...]}} starts from rest. An empty tracks map deliberately produces a still clip. Use ops for typed moves. Declare ground: true, false or [[from,to],...] for actual contact intervals, and plant/release or holds for specific contacts.",
        "coordination": "Optionally author an explicit supportSchedule with named groups of actual limbs, touchdownPhases, duty, frequencyHz or period, and stride. This uses shared support IK and feasibility diagnostics; it does not infer the animal's gait. See guide gaits.",
        "bone channels": "bone:NAME.rotation (degrees) or bone:NAME.translation (recipe units), [t,x,y,z] rows or {keys,chain,delay}; bone:NAME.slide, [t,distance] rows for a part with params.slide; bone:NAME.glide, [t,along] or [t,along,across] rows for a limb in rig.glides, whose root goes over the body. See guide motion-controls.",
        "body controls": "On an axial rig, explicitly key body_pitch, body_roll, body_lift, crouch, jump, spine_arch, spine_bend, spine_twist, head_pitch, head_yaw, head_tilt, tail_lift, mouth, arms_up, reach, grasp, finger_curl, hand_to_mouth. These are pose controls, not hidden motion. With ground:true the body helpers keep bind contacts; see guide motion-controls for units and limits.",
        "limb channels": "LIMB.hand [t,x,y,z] is a target from the limb root in whole-chain lengths (X outward, Y up, Z forward); weight [t,0..1] blends that authored target; swivel [t,degrees] turns bend direction. hand_pitch, hand_yaw and hand_roll rotate its terminal. Exact keys move one side; UID moves mirrored partners. Legs take swivel only; use holds or explicit bone tracks for contact targets.",
        "targets": "Use motion ops to reach, track, hold or place limbs, and rootMotion for explicit travel. Joint ranges and bend axes are declarations, not inferred from role names. Explicitly request secondary chains; there is no automatic idle or tail movement.",
        "review": "Use motion plan, try, motion audit, and rig pose to inspect and improve the actual motion. A passing check verifies selected constraints, not naturalness. Look at the playback and compare with the brief before delivery."
    })
}

/// Every `hold` op of a build, with its clip and how close the grip stayed.
pub fn held(report: &Value) -> Vec<Value> {
    report["clips"].as_array().into_iter().flatten().flat_map(|c| c["holds"].as_array().into_iter().flatten().map(|h| {
        let mut h = h.clone();
        h["clip"] = c["name"].clone();
        h
    })).collect()
}

/// The blocking gates on a build's seams and sculpt stack: membranes (no
/// crossing, collapse or turned face at rest or in any sampled clip frame,
/// roots seated), the sculpt repair checks (inside masks and bands, off
/// protected zones, pieces, regions, faces and contacts kept) and authored
/// connections (each weld, overlap or clear holds on every exported LOD;
/// implied connections are reported, not gated) and `hold` ops (each grip
/// within reach for as long as it lasts).
pub fn seam_gates(report: &Value) -> Vec<Value> {
    let mut out = vec![];
    if let Some(ms) = report.get("membranes").and_then(|m| m.as_array()).filter(|m| !m.is_empty()) {
        let pass = ms.iter().all(|m| m["pass"] == true);
        let detail: Vec<Value> = ms.iter().map(|m| json!({"name": m["name"], "path": m["path"], "pass": m["pass"], "faults": m["faults"], "maxRootGap": m["maxRootGap"]})).map(|mut d| {
            // Every fault is in a clip and about the sheet's shape, so it may be meant.
            let found: Vec<&Value> = ms.iter().filter(|m| m["name"] == d["name"]).flat_map(|m| m["clips"].as_object().into_iter().flat_map(|c| c.values())
                .flat_map(|c| c["faults"].as_array().into_iter().flatten())).collect();
            if !found.is_empty() && found.len() as u64 == d["faults"].as_u64().unwrap_or(0) && found.iter().all(|f| f["code"] != "membrane.rootGap") {
                d["fix"] = json!("if this sheet is meant to close in the clip, set params.folds to true");
            }
            d
        }).collect();
        out.push(json!({"gate": "membranes", "pass": pass, "detail": detail, "class": "structural", "blocking": true}));
    }
    if let Some(repair) = report["sculpt"].get("repair").filter(|r| r.is_object()) {
        out.push(json!({"gate": "sculpt", "pass": repair["pass"] == true, "detail": {"faults": repair["faults"], "warnings": repair["warnings"], "maxLeak": repair["maxLeak"],
            "tolerance": repair["tolerance"], "band": repair["band"]}, "class": "structural", "blocking": true}));
    }
    let holds = held(report);
    if !holds.is_empty() {
        out.push(json!({"gate": "holds", "pass": holds.iter().all(|h| h["reached"] != false), "unmeasured": holds.iter().filter(|h| h["partial"] == true || h["unmeasured"].is_string()).count(), "detail": holds, "class": "structural", "blocking": true}));
    }
    let authored = |c: &&Value| c["declared"] == true && c["membrane"] != true;
    if let Some(cs) = report["connections"]["connections"].as_array().filter(|c| c.iter().any(|c| authored(&c))) {
        let pass = report["connections"]["gated"].as_array().is_some_and(|g| g.is_empty());
        let detail: Vec<Value> = cs.iter().filter(authored)
            .map(|c| json!({"name": c["name"], "path": c["path"], "kind": c["kind"], "mode": c["mode"], "targets": c["targets"], "pass": c["pass"], "faults": c["faults"]})).collect();
        out.push(json!({"gate": "connections", "pass": pass, "detail": detail, "failed": report["connections"]["gated"], "class": "structural", "blocking": true}));
    }
    out
}

/// The subject of a reference command: `--glb FILE [--lod N]` or a recipe
/// built at rest (with its asset, for owners and proportions).
fn reference_subject(a: &Args, at: usize) -> Result<(crate::reference::Subject, Option<(Recipe, gb_rig::Asset)>)> {
    match a.get("glb") {
        Some(g) => Ok((crate::reference::Subject::from_glb(Path::new(g), a.lod()?.unwrap_or(0))?, None)),
        None => {
            let path = a.pos.get(at).context("needs RECIPE.json or --glb FILE.glb")?;
            let recipe = Recipe::load(Path::new(path))?;
            let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.num("voxel")?, ..Default::default() })?;
            Ok((crate::reference::Subject::from_asset(&asset, path), Some((recipe, asset))))
        }
    }
}

fn reference_command(a: &Args) -> Result<Value> {
    use crate::reference as rf;
    let act = a.pos[0].as_str();
    match act {
        "overlay" => crate::reference_overlay::overlay(
            Path::new(a.get("fit").context("reference overlay needs --fit FIT_REPORT.json")?),
            Path::new(a.get("image").context("reference overlay needs --image LOCAL.png")?),
            a.get("view").context("reference overlay needs --view VIEW")?,
            a.num("time")?,
            Path::new(a.get("out").context("reference overlay needs --out annotated.png")?)),
        "render" => {
            let (subject, _) = reference_subject(a, 1)?;
            let view = a.get("view").context("reference render needs --view side|front|top")?;
            let out = Path::new(a.get("out").context("reference render needs --out DIR")?);
            let scale = a.num("scale")?.context("reference render needs --scale PIXELS_PER_UNIT")?;
            rf::render_reference(&subject, view, scale, a.num("pad")?.unwrap_or(16.0), out, a.get("id").unwrap_or(view))
        }
        "lock" => {
            let manifest = a.pos.get(1).context("reference lock MANIFEST.json (RECIPE.json --recipe | --glb FILE) --out LOCK.json")?;
            let path = a.get("recipe").map(String::from);
            let subject = match (a.get("glb"), path) {
                (Some(g), _) => rf::Subject::from_glb(Path::new(g), a.lod()?.unwrap_or(0))?,
                (None, Some(p)) => rf::Subject::from_asset(&gb_rig::assemble(&Recipe::load(Path::new(&p))?, &Default::default())?, &p),
                _ => bail!("reference lock needs --recipe RECIPE.json or --glb FILE.glb to resolve anchors on"),
            };
            let lock = rf::lock(Path::new(manifest), &subject)?;
            let out = a.get("out").context("reference lock needs --out LOCK.json")?;
            gb_core::file_access::write_data(out, crate::jsfmt::pretty(&lock) + "\n")?;
            Ok(json!({"lock": out, "sources": lock["sources"], "findings": lock["findings"]}))
        }
        "compare" | "propose" => {
            let lock_path = a.get("lock").with_context(|| format!("reference {act} needs --lock LOCK.json"))?;
            let lock = read_json(lock_path)?;
            let out = Path::new(a.get("out").with_context(|| format!("reference {act} needs --out DIR"))?);
            let (subject, built) = reference_subject(a, 1)?;
            let (m, _, _) = rf::load_manifest(Path::new(lock["manifest"].as_str().context("lock manifest")?))?;
            let against = a.get("against").map(read_json).transpose()?;
            let what = a.get("glb").map(|g| format!("--glb {g}")).unwrap_or_else(|| a.pos.get(1).cloned().unwrap_or_default());
            let reproduce = format!("globberator reference compare {what} --lock {lock_path} --out {}", out.display());
            let owners = built.as_ref().map(|(r, asset)| rf::Owners { recipe: r, asset: Some(asset), limits: m.design.limits.clone() });
            if act == "compare" {
                return rf::compare(&lock, &subject, &rf::CompareArgs { out: Some(out), against: against.as_ref(), owners, measured: None, reproduce });
            }
            let (recipe, _) = built.context("reference propose needs RECIPE.json")?;
            rf::propose(&recipe, &lock, Path::new(lock_path), &subject, out, a.num("rounds")?.map(|r| r as u32), a.get("spec").map(read_json).transpose()?)
        }
        _ => bail!("reference render | lock | compare | propose | overlay"),
    }
}
