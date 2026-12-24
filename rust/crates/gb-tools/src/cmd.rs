//! Command dispatcher shared by the CLI and the MCP server: argv in, JSON out.
use crate::render::{render_video, render_views, RenderArgs, Source};
use crate::{ops, run, BuildOptions};
use anyhow::{anyhow, bail, Context, Result};
use gb_core::{json, math::round_dp, Recipe};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: globberator <command> [args]

  guide                                start here: how to build and animate a creature, one page per task
  guide TOPIC[#SECTION] | WORDS        read a page or a section, or find the sections that mention something
  preview MODEL.glb --out VIEWER.html
  mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]
                                       pilot: per part, seating (how much of it is inside the host's shell, how deep) and
                                       tip direction (against the host's normal at the seat) apart, and a cross-section
                                       drawing; a part fused into the host's clay reports that it has no inside to cut
  motion plan RECIPE [--clips a,b] [--strict]
                                       the rig's capabilities and, per clip, the route the bake takes: engine, gait,
                                       support schedule, typed ops (units, order, events, conflicts) and diagnostics
  motion audit GLB [--recipe RECIPE] [--clips a,b] [--out FILE]
                                       slip, doubled root, reversed axis, joint limit and between-key crossing findings
                                       with chain and time, measured strides, and the recipe's track conflicts
  motion samples GLB --out FILE [--clips a,b] [--every N]
                                       engine-sampled vertices and markers per LOD at keys, midpoints, plant, release and
                                       loop wrap, for an independent playback check (rust/tools/three_motion_parity.mjs)
  motion deform GLB [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE]
                                       per-LOD triangle stretch and compression per bone over every key, the weight change
                                       against an earlier export, and which correction paths are supported
  motion deform GLB --diagnose DIR [--recipe RECIPE] [--clips a,b] [--bones a,b] [--lod N] [--like DIAGNOSIS.json]
                                       the worst deformation: clip, interval, sample, LOD, chain and region, matched crops of
                                       the rest surface, weight overlay and worst pose with its neighbours, weight, geometry
                                       and motion indicators and the control to edit; --like repeats an earlier diagnosis
                                       on the same samples and camera to measure one edit and its undo
  motion touch GLB|RECIPE [--between A,B ...] [--clips a,b] [--from S] [--to S] [--lod N|all] [--recipe RECIPE]
               [--out DIR [--video]] [--like TOUCH.json] [--seat M] [--tolerance M] [--voxel V]
                                       which parts touch or go into each other in a clip: when, how deep, where on each, and
                                       what a turn of each joint between them does. Without --between, every pair that
                                       overlaps. --out also draws the worst; --like measures an earlier report again
  motion clear RECIPE --clip NAME [--between A,B ...] [--out DIR [--video]] [--from S] [--to S]
               [--joints BONE[.xyz][=DEG][*COST],...] [--keep BONE,...] [--most DEG] [--gap U] [--ease S]
               [--ends keep|free] [--id ID] [--voxel V]
                                       turn joints a little so that parts no longer go into each other, within joint limits
                                       and with planted feet, holds and the ground kept. Writes a copy of the recipe with
                                       the change under motion.corrections, or says what stands in the way. Without
                                       --between, every two parts that overlap. BONE.glide[=UNITS] is the root of a
                                       limb in rig.glides
  motion mend RECIPE --clip NAME (--bone BONE | --between A,B) [--out DIR] [--from S] [--to S]
              [--shapes N] [--id NAME] [--voxel V]
                                       work out an editable shape for skin that the pose spoils. --bone: a joint whose
                                       bend pinches or thins it; the shape follows that bend in every clip. --between:
                                       two parts that press together; it gets a track in this clip. Writes a copy of the
                                       recipe with before and after, or says why no shape will do
  rig resolve RECIPE [--limb UID --tip ID|TIP.json --revision SHA [--out NEW.json]]
  rig resolve RECIPE --ops OPS.json --revision SHA [--out NEW.json]
  rig inspect RECIPE --out DIR [--joints a,b] [--top 4]
  rig fit RECIPE --spec FIT.json --out DIR
  rig edit RECIPE --mode construct|pivot --bone NAME --delta x,y,z [--mirror] --out NEXT.json
  rig pose RECIPE --spec POSES.json --out DIR
  rig reach RECIPE --spec REACH.json
    Poses hinge joints by angle or at their limits and solves bounded IK targets within
    authored constraints and limb bendLimits (version 2 joint trees: rust/docs/skeleton.md).
  rig optimize RECIPE --preserve-shape --out DIR [--joints a,b] [--rounds 1]
  anatomy validate RECIPE [--views side,front,top]
  reference measure --spec MEASURE.json
  reference render RECIPE|--glb FILE --view side|front|top --scale PX_PER_UNIT --out DIR [--id ID] [--pad 16]
                                       a known orthographic silhouette, a region label image and the manifest source for them
  reference lock MANIFEST.json --recipe RECIPE|--glb FILE --out LOCK.json
                                       calibrate every reference view once; comparisons reuse the transforms
  reference compare RECIPE|--glb FILE --lock LOCK.json --out DIR [--against COMPARISON.json]
                                       masks, contours, landmarks, regions, gaps and findings per view; gains and
                                       regressions against an earlier comparison, held-out views flagged
  reference propose RECIPE --lock LOCK.json --out DIR [--spec SEARCH.json] [--rounds N]
                                       bounded search over the suggested controls on the fitted views, then every
                                       view's gains, regressions and unchanged measures
  reference list|use NAME|promote NAME --dir RUN [--project DIR]
  preset list [--project DIR]
  preset derive KIND ID [--recipe FILE] [--out FILE] [--project DIR] [--summary TEXT] [--replace]
  preset apply RECIPE PRESET --out FILE [--uid UID] [--inputs JSON]
  preset status RECIPE|DIR ... [--project DIR]
                                       which copies are behind the project's presets, and what changed on each side
  preset update RECIPE [--uid UID] [--out NEXT] [--project DIR]
                                       take what the preset improved and keep the model's own changes; a preview without --out
  preset sample RECIPE COMPONENT --out FILE [--uid ROOT] [--lods N,N,N] [--renders DIR] [--views V,V]
  preset search TERM [--socket LABEL] [--fits NAME=VALUE] [--project DIR]
  inspect RECIPE --out DIR [--glb FILE [--video]] [--clips a,b] [--top 4]
  study RECIPE --spec STUDY.json --out DIR [--draft]
  optimize RECIPE --spec SPEC.json --out DIR
  new --out RECIPE.json [--name NAME] [--template blank]
    blank (default and only public starter) is a two-station trunk with bones pelvis and chest,
    no limbs, parts or clips.
  migrate RECIPE --to 1|2 --out NEW.json
    --to 2 writes a version 2 copy that honours station x, roll and section extents, listing
    applied fields and moved bones. --to 1 downgrades only when lossless and rejects lossy
    downgrades with recipe.lossyDowngrade and the incompatible feature paths.
  describe --part ID | --generators | --skin | --examples | --motion RECIPE.json | RECIPE.json
  animations list RECIPE.json [--type BODY_PLAN]     motion studies that fit this rig, with status
  animations bake RECIPE.json --entry ID [--entry ID...] --out DIR
  surface RECIPE.json X Y Z
  import FILE.glb|FILE.obj --out SHAPE.json [--uid UID] [--size SPAN] [--node NAME] [--keep]
                                       an outside model as a shape to attach: geometry only, fused into the clay or kept as it is
  attach RECIPE.json SHAPE.json --out NEXT.json [--uid UID]
         [--u U --theta DEG --depth D | --bind A,B,T --theta DEG --depth D | --on PART_UID | --on-limb LIMB_UID]
  apply RECIPE.json OPS.json --out NEXT.json   ops: set, scale, add, remove, rename; paths accept JSON Pointer
                                       (/motion/clips/.../bone:tail_1.rotation), segment arrays, or dot-paths
                                       (\\. escapes literal dots); keep a part's uid when you revise it
  build RECIPE.json --out DIR [--name N] [--no-anim] [--clips a,b] [--root-motion] [--dense]
        [--lods 20000,8000,3000] [--texture 1024] [--voxel V] [--smoothing N] [--textures] [--check]
        [--sculpt bounded|dense|off]   the sculpt stack: per-op boxes, the every-cell reference, or none
  check RECIPE.json [--out DIR] [--references LOCK.json]
  check RECIPE.json --against DIR|REPORT.json
                                       only what changed since that check; the full list stays in the report file
                                       build, then the hard gates, flags + diagnostics; with references, the
                                       exported GLB's declared design checks as the reference gate
  check --list                         the checks, what each asks and when its result no longer stands
  check RECIPE.json --list             which of them already have a result for this version
  check RECIPE.json --only a,b [--clips a,b]
                                       only the checks named. A result still stands while what it looked at is the same, so
                                       a full check later repeats nothing; --fresh runs them again. pass is null until all have run
  check --glb FILE.glb [--clips a,b] [--out DIR]
                                       every check that needs only the file, from any tool; --clips
                                       names clips it must hold. Lists the checks it had to skip
  render RECIPE.json --out DIR [--views side,front,...] [--size 1200x800] [--clip NAME --frames 8]
         [--bone NAME (weight heat map)] [--wire] [--voxel V]
  render --glb FILE.glb --out DIR [--lod N] [...]
  sculpt list RECIPE.json               the sculpt stack as resolved: each op by side, its frame, axes and box
  sculpt preview RECIPE.json --out DIR [--op ID] [--voxel V] [--size 800x600]
                                       per op: before, after, mask weight and displacement close-ups;
                                       the whole creature's displacement from side, front and top
  rom RECIPE.json --out DIR [--joints BONE,...] [--top 8] [--voxel V]
                                       every joint bent, side-bent and twisted alone: volume kept, strips
  try RECIPE.json [OPS.json] [--compare|--against RECIPE.json] [--views side,head] [--clip walk [--paths leg,head [--hold-still chest]] [--clock]] [--frames 4] [--fine] [--voxel V] [--out DIR]
                                       draw an edit with no checks; saves a numbered recipe and sheet; coarse clay unless --fine;
                                       --compare also draws the version before the edit, above it;
                                       --paths draws the clip as one picture: the path of each limb, part or bone, over ghosts;
                                       head:top follows a marker held off the point, which shows a turn; --hold-still draws all of it as seen from a bone;
                                       --clock matches compared frames by seconds, to judge timing
  keep RECIPE.json [--note TEXT] [--wait] [--out DIR] [build options]
                                       fix this version under an ID, then export and check that copy while you edit
  kept RECIPE.json [--id N] [--wait]   each kept version: pending, passed or failed, and what changed since the last good one
  kept RECIPE.json --id N --reject|--restore|--override --note TEXT
                                       reject it, put its exact recipe back, or accept a failed check (the user's call)
  try RECIPE.json --watch              redraw on every save, one JSON line per draw; motion edits reuse the built creature
  video RECIPE.json|--glb FILE.glb --out FILE.mp4 [--clips a,b] [--view side] [--seconds 3] [--fps 30] [--size 960x540] [--no-label]
  run init DIR --recipe RECIPE.json [--brief TEXT] [--reference IMG.png]... [--ratios REF_RATIOS.json] [--project DIR] [--standard NAME|none]
         [--references MANIFEST.json]   lock the reference views on the start recipe; every candidate is compared
  run candidate DIR RECIPE.json --note TEXT [--rig-only] [--views a,b] [--clips walk,run] [--ref-view side]
  run accept DIR [--id N] [--note TEXT] [--allow-regression]  |  run reject DIR [--id N] [--note TEXT]
  run status DIR  |  run finish DIR [--texture 1024] [--seconds 3]
  mcp                                  MCP server over stdio

views: side front three_quarter top rear head paw paw_side low_side part:UID joint:BONE";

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
    pub fn list(&self, k: &str) -> Option<Vec<String>> { self.get(k).map(|v| v.split(',').filter(|s| !s.is_empty()).map(String::from).collect()) }
    fn size(&self, d: (usize, usize)) -> Result<(usize, usize)> {
        match self.get("size") {
            Some(s) => { let p: Vec<&str> = s.split('x').collect(); if p.len() != 2 { bail!("--size WxH"); } Ok((p[0].parse()?, p[1].parse()?)) }
            None => Ok(d),
        }
    }
}

fn need(cond: bool, msg: &str) -> Result<()> { if cond { Ok(()) } else { bail!("{msg}") } }
fn read_json(p: &str) -> Result<Value> { Ok(serde_json::from_str(&std::fs::read_to_string(p).with_context(|| p.to_string())?).with_context(|| format!("{p} is not valid JSON"))?) }
/// An OPS.json: a list, or `{"ops": [...]}`.
fn ops_list(v: &Value) -> Vec<Value> { v.as_array().or(v["ops"].as_array()).cloned().unwrap_or_default() }
fn write_recipe(p: &str, v: &Value) -> Result<()> {
    if let Some(d) = Path::new(p).parent() { if !d.as_os_str().is_empty() { std::fs::create_dir_all(d)?; } }
    std::fs::write(p, crate::jsfmt::pretty(v) + "\n")?;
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
    if let Some(r) = a.num("ao-rays")? { o.ao_rays = r as usize; }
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

/// Build and write GLB + sidecar + report (+ textures); optionally run the gates.
pub fn write_build(recipe: &Recipe, opts: &BuildOptions, out: &Path, name: Option<&str>, check: bool, textures: bool) -> Result<Value> {
    let res = crate::build_asset(recipe, opts)?;
    let base = name.map(String::from).unwrap_or_else(|| base_name(recipe));
    std::fs::create_dir_all(out)?;
    let glb_path = out.join(format!("{base}.glb"));
    std::fs::write(&glb_path, &res.glb)?;
    std::fs::write(out.join(format!("{base}.asset.json")), crate::jsfmt::pretty(&res.sidecar) + "\n")?;
    let mut report = res.report.clone();
    report["glb"] = json!(format!("{base}.glb"));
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
    if let Some(v) = report.get("anatomy") { summary["anatomy"] = v.clone(); }
    let gaps: serde_json::Map<String, Value> = held(&report).iter().filter(|h| h["surfaceGapM"].is_number())
        .map(|h| (format!("{}/{}", h["clip"].as_str().unwrap_or(""), h["id"].as_str().unwrap_or("")), h["surfaceGapM"].clone())).collect();
    if !gaps.is_empty() { summary["holdGapsM"] = json!(gaps); }
    let missed: Vec<Value> = held(&report).into_iter().filter(|h| h["reached"] == false).collect();
    if !missed.is_empty() { summary["missedHolds"] = json!(missed); }
    let partial: Vec<Value> = held(&report).into_iter().filter(|h| h["partial"] == true).collect();
    if !partial.is_empty() { summary["partialHolds"] = json!(partial); }
    if report["buried"].as_array().is_some_and(|b| !b.is_empty()) { summary["buried"] = report["buried"].clone(); }
    if check {
        let plan = &opts.checks;
        let expanded = &*recipe.expanded()?;
        let file = crate::checks::file_key(&res.glb, expanded);
        let some = |only: &[&str]| crate::gates::check_some(&res.glb, recipe, &res.report["validation"], None, only);
        // Whether the file is valid is always asked, of this very file.
        let mut gates = some(&[])?;
        // A file that is not valid can't be read further, and nothing is stored about it.
        let valid = res.report["validation"]["errors"] == 0;
        for name in ["clips", "ground", "pieces"].into_iter().filter(|_| valid) {
            let Some(mut found) = plan.result(name, &file, || some(&[name]))? else { continue };
            gates["gates"].as_array_mut().unwrap().extend(found["gates"].as_array_mut().unwrap().drain(1..));
            if !found["behavior"].is_null() { gates["behavior"] = found["behavior"].take(); }
        }
        if let Some(same) = plan.result("rebuild", &file, || { let b = crate::build_asset(recipe, opts)?.glb; Ok(json!({"bytes": [res.glb.len(), b.len()], "identical": b == res.glb})) })? {
            gates["gates"].as_array_mut().unwrap().push(json!({"gate": "deterministic build", "pass": same["identical"], "detail": same, "class": "structural", "blocking": true}));
        }
        gates["pass"] = json!(gates["gates"].as_array().unwrap().iter().all(|g| g["pass"] == true));
        let mut diag = crate::gates::diagnostics(&res.report);
        let t = std::time::Instant::now();
        diag["restFusion"] = crate::diag::rest_fusion_scaled(&res.asset, &crate::diag::appendages(recipe, &res.asset), res.report["metersPerUnit"].as_f64().unwrap_or(1.0));
        let mpu = res.report["metersPerUnit"].as_f64().unwrap_or(1.0);
        let voxel = res.asset.report["voxel"].as_f64().unwrap_or(0.0) * mpu;
        // Static builds deliberately omit all clips, just like a clip subset
        // omits some. Still validate declaration structure and bone names.
        let subset = !opts.anim || opts.clips.is_some();
        let rules = crate::deformations::Rules::read(recipe, &res.asset, &res.clips, subset, mpu, 1.)?;
        let shape = crate::checks::shape_key(&res.asset, expanded);
        let keys: Vec<String> = res.clips.iter().map(|c| crate::checks::clip_key(&shape, c)).collect();
        let these = |at: &[usize]| at.iter().map(|&i| res.clips[i].clone()).collect::<Vec<_>>();
        // Each clip is judged alone, so a change to one leaves the others' results standing.
        let overlap = plan.results("overlap", &keys, |at| {
            let v = crate::diag::clipping_with_rules(&res.asset, &these(at), 15.0, 6, voxel, &rules);
            Ok(at.iter().map(|&i| v["clips"][&res.clips[i].name].clone()).collect())
        })?;
        let stretch = plan.results("stretch", &keys, |at| {
            let v = crate::diag::deformation(&res.asset, &these(at), 6);
            let found: Vec<Value> = crate::strain::find(&res.asset, &these(at), &rules).into_iter().map(|f| f.flag).collect();
            Ok(at.iter().map(|&i| {
                let name = &res.clips[i].name;
                json!({"clip": v["clips"][name], "embeddedAtRest": v["embeddedAtRest"], "events": found.iter().filter(|f| f["clip"] == name.as_str()).collect::<Vec<_>>()})
            }).collect())
        })?;
        if plan.wants("overlap") {
            diag["clipping"] = crate::diag::clipping_with_rules(&res.asset, &[], 15.0, 6, voxel, &rules);
            for (c, v) in res.clips.iter().zip(overlap) { diag["clipping"]["clips"][&c.name] = v.unwrap_or_default(); }
        }
        let mut strain = vec![];
        if plan.wants("stretch") {
            diag["deformation"] = crate::diag::deformation(&res.asset, &[], 6);
            for (c, v) in res.clips.iter().zip(stretch) {
                let mut v = v.unwrap_or_default();
                diag["deformation"]["clips"][&c.name] = v["clip"].take();
                if let Some(e) = v["events"].as_array_mut() { strain.append(e); }
            }
        }
        // Flags: quality findings to review, warnings first.
        if let Some(v) = report.get("anatomy") { diag["anatomy"] = v.clone(); }
        diag["rom"] = res.report["rom"].clone();
        let mut flags = crate::gates::rest_flags(&diag["restFusion"]);
        flags.extend(crate::gates::rom_flags(&diag["rom"]));
        flags.extend(crate::gates::clipping_flags(&diag["clipping"]));
        if plan.wants("stretch") { diag["deformation"]["events"] = json!(strain); }
        flags.extend(strain);
        flags.extend(crate::gates::buried_flags(&summary["buried"]));
        flags.extend(crate::gates::material_flags(&report["game"]["material"]));
        flags.extend(crate::gates::object_flags(&report["objects"]));
        flags.extend(crate::gates::slide_flags(&report["connections"]));
        flags.extend(crate::gates::layer_flags(&report["layers"]));
        flags.extend(crate::gates::link_flags(&report["clips"]));
        flags.extend(crate::gates::glide_flags(&report["glides"], &report["clips"]));
        flags.extend(crate::gates::soft_flags(&report["clips"]));
        flags.extend(crate::gates::ground_flags(&gates));
        flags.sort_by_key(|f| match f["severity"].as_str() { Some("error") => 0, Some("warning") => 1, _ => 2 });
        let declared = crate::deformations::summary(flags.iter());
        // Folds come from overlap and strain from stretch. What neither looked for is not judged.
        let limits = expanded.get("expectations").get("deformations").and_then(Value::as_array).is_some_and(|r| !r.is_empty());
        if limits && !res.clips.is_empty() && (plan.wants("overlap") || plan.wants("stretch")) {
            if declared["pass"] == false { gates["pass"] = json!(false); }
            gates["gates"].as_array_mut().unwrap().push(json!({"gate": "declared deformations stay in their limits", "pass": declared["pass"], "detail": declared, "class": "physical", "blocking": true}));
        }
        diag["declaredDeformations"] = declared;
        // The proportions the recipe marks as required. `run accept` refuses these too.
        let required: Vec<Value> = report["anatomy"]["checks"].as_array().into_iter().flatten().filter(|c| c["required"] == true).cloned().collect();
        if !required.is_empty() {
            let pass = report["anatomy"]["pass"] == true;
            let failed: Vec<&Value> = required.iter().filter(|c| c["pass"] != true).collect();
            if !pass { gates["pass"] = json!(false); }
            gates["gates"].as_array_mut().unwrap().push(json!({"gate": "required anatomy", "pass": pass, "detail": {"required": required.len(), "failed": failed}, "class": "design", "blocking": true}));
        }
        for g in seam_gates(&report) {
            if g["pass"] != true { gates["pass"] = json!(false); }
            gates["gates"].as_array_mut().unwrap().push(g);
        }
        diag["lodSilhouettes"] = crate::diag::lod_silhouettes(&res.lods);
        diag["proportions"] = crate::diag::proportions(&res.asset);
        diag["thinFeatures"] = res.asset.report["thinFeatures"].clone();
        diag["partFits"] = res.asset.report["partFits"].clone();
        diag["motionFit"] = crate::diag::motion_fit(&res.asset, recipe, &res.clips);
        diag["seconds"] = json!(gb_core::math::round_dp(t.elapsed().as_secs_f64(), 2));
        report["gates"] = gates.clone();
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
                let of: Vec<&Value> = flags.iter().filter(from).collect();
                return if of.iter().any(|f| f["severity"] == "error") { "failed" } else if of.iter().any(|f| f["severity"] == "warning") { "warnings" } else { "passed" };
            }
            let ran: Vec<&Value> = gates["gates"].as_array().unwrap().iter().filter(|g| g["gate"].as_str().is_some_and(|g| g.starts_with(gate(name)))).collect();
            if ran.is_empty() { "not run" } else if ran.iter().all(|g| g["pass"] == true) { "passed" } else { "failed" }
        });
        // Some checks passing is not a pass.
        let complete = crate::checks::complete(&report["checks"]);
        report["gates"]["complete"] = json!(complete);
        if !complete && gates["pass"] == true { gates["pass"] = Value::Null; report["gates"]["pass"] = Value::Null; }
        summary["checks"] = report["checks"].clone();
        summary["gates"] = json!({"pass": gates["pass"], "complete": complete, "failed": gates["gates"].as_array().unwrap().iter().filter(|g| g["pass"] != true).map(|g| g["gate"].clone()).collect::<Vec<_>>()});
        summary["flags"] = report["flags"].clone();
    }
    std::fs::write(out.join(format!("{base}.report.json")), crate::jsfmt::pretty(&report) + "\n")?;
    if textures {
        for (n, png) in &res.textures { std::fs::write(out.join(n), png)?; }
        summary["textures"] = json!(res.textures.keys().collect::<Vec<_>>());
    }
    summary["report"] = json!(out.join(format!("{base}.report.json")).display().to_string());
    Ok(summary)
}

fn source(a: &Args, with_clips: bool) -> Result<Source> {
    match a.get("glb") {
        Some(g) => Source::from_glb(Path::new(g), a.num("lod")?.unwrap_or(0.0) as usize),
        None => {
            need(a.pos.len() == 1, "needs RECIPE.json or --glb FILE.glb")?;
            Source::from_recipe(&Recipe::load(Path::new(&a.pos[0]))?, a.num("voxel")?, with_clips)
        }
    }
}

pub fn dispatch(argv: &[String]) -> Result<Value> {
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

/// Add `warnings` for fields the engine accepts but does not use. Warnings
/// never change the result, the files written or the exit status.
fn attach_warnings(result: &mut Value, path: &str) {
    let Ok(raw) = read_json(path) else { return };
    let mut found = gb_core::recipe::recipe_warnings(&raw);
    found.extend(gb_rig::params::warnings(&raw));
    found.extend(gb_rig::features::resolution_warnings(&raw));
    if found.is_empty() { return; }
    if let Some(o) = result.as_object_mut() {
        o.insert("warnings".into(), json!(found));
    }
}

fn run_command(argv: &[String]) -> Result<Value> {
    let (cmd, rest) = argv.split_first().ok_or_else(|| anyhow!("{USAGE}"))?;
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
            if a.pos.first().map(String::as_str) == Some("audit") {
                need(a.pos.len() == 2, "motion audit GLB [--recipe RECIPE] [--clips a,b] [--out FILE]")?;
                let glb = gb_render::scene::GlbAsset::load(&std::fs::read(&a.pos[1])?)?;
                let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                let report = crate::motion_audit::audit(&glb, recipe.as_ref(), a.list("clips"), &Default::default())?;
                if let Some(out) = a.get("out") { std::fs::write(out, serde_json::to_string_pretty(&report)?)?; }
                return Ok(report);
            }
            if a.pos.first().map(String::as_str) == Some("samples") {
                need(a.pos.len() == 2 && a.get("out").is_some(), "motion samples GLB --out FILE [--clips a,b] [--every N]")?;
                let glb = gb_render::scene::GlbAsset::load(&std::fs::read(&a.pos[1])?)?;
                let every = a.get("every").map(|v| v.parse()).transpose()?.unwrap_or(16);
                let report = crate::motion_audit::samples(&glb, a.list("clips"), every)?;
                std::fs::write(a.get("out").unwrap(), serde_json::to_string(&report)?)?;
                return Ok(json!({"out":a.get("out"),"clips":report["clips"].as_array().map(|c| c.len()),"lods":report["lods"]}));
            }
            if a.pos.first().map(String::as_str) == Some("deform") {
                need(a.pos.len() == 2, "motion deform GLB [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE] | --diagnose DIR [--recipe R] [--lod N] [--like DIAGNOSIS.json]")?;
                let glb = gb_render::scene::GlbAsset::load(&std::fs::read(&a.pos[1])?)?;
                let before = a.get("against").map(|p| std::fs::read(p).map_err(anyhow::Error::from).and_then(|b| gb_render::scene::GlbAsset::load(&b))).transpose()?;
                let bones = a.list("bones");
                if let Some(dir) = a.get("diagnose") {
                    let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                    let like = a.get("like").map(read_json).transpose()?;
                    let lod = a.get("lod").map(|v| v.parse()).transpose()?;
                    return crate::motion_diagnose::diagnose(&glb, recipe.as_ref(), a.list("clips"), bones.as_deref(), lod, like.as_ref(), Path::new(dir));
                }
                let report = crate::motion_audit::deformation(&glb, a.list("clips"), bones.as_deref(), before.as_ref())?;
                if let Some(out) = a.get("out") { std::fs::write(out, serde_json::to_string_pretty(&report)?)?; }
                return Ok(report);
            }
            if a.pos.first().map(String::as_str) == Some("touch") {
                use crate::touches::{command, Args as Touch, USAGE};
                need(a.pos.len() == 2, USAGE)?;
                let lod = a.get("lod").filter(|l| *l != "all").map(|l| l.parse().map_err(|_| anyhow!("--lod is a number or all, got {l}"))).transpose()?;
                let t = Touch { between: a.all("between"), clips: a.list("clips"), from: a.num("from")?, to: a.num("to")?, lod, every_lod: a.get("lod") == Some("all"),
                    seat: a.num("seat")?, tolerance: a.num("tolerance")?, voxel: a.num("voxel")?, video: a.flag("video") };
                need(!t.video || a.get("out").is_some(), "--video needs --out DIR to write to")?;
                let recipe = a.get("recipe").map(|p| Recipe::load(Path::new(p))).transpose()?;
                let like = a.get("like").map(read_json).transpose()?;
                return command(Path::new(&a.pos[1]), recipe, &t, like.as_ref(), a.get("out").map(Path::new));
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
                let m = Mend { clip: a.get("clip").unwrap().into(), bone: a.get("bone").map(String::from), between: a.get("between").map(String::from), from: a.num("from")?, to: a.num("to")?, shapes, id: a.get("id").map(String::from), voxel: a.num("voxel")? };
                return command(Path::new(&a.pos[1]), &m, a.get("out").map(Path::new));
            }
            need(a.pos.len() == 2 && a.pos[0] == "plan", "motion plan|audit|samples|deform|touch|clear|mend ...")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            let asset = gb_rig::assemble(&recipe, &Default::default())?;
            if asset.layout.spine.is_none() { return Ok(json!({"clips":gb_motion::core_body::plan(&recipe,a.list("clips").as_deref(),a.flag("strict"))?})); }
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
                "rig resolve|reach|inspect|fit|edit|pose|optimize RECIPE --out PATH",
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
                    use std::io::Write;
                    let source=Recipe::load(Path::new(&a.pos[1]))?;
                    need(crate::resolve::revision(&source)?==result["sourceRevision"],"rig.stale: re-run resolve")?;
                    let mut file=std::fs::OpenOptions::new().create_new(true).write(true).open(out)?;
                    writeln!(file,"{}",crate::jsfmt::pretty(candidate))?;
                }
                return Ok(result);
            }
            if a.pos[0] == "reach" {
                let spec = read_json(a.get("spec").context("rig reach needs --spec REACH.json")?)?;
                return crate::reach::reach(&recipe, &spec);
            }
            let out = Path::new(a.get("out").context("rig needs --out PATH")?);
            match a.pos[0].as_str() {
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
                for entry in std::fs::read_dir(&dir)? {
                    let path = entry?.path();
                    if path.is_file() && path.extension().is_some_and(|e| e == "json") {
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
                    for row in rows.iter_mut().filter(|r| r.get("error").is_none()) {
                        let (k, v) = (row["input"].as_str().unwrap().to_string(), row["value"].as_f64().unwrap());
                        let (next, _) = crate::components::apply(&recipe, &preset, a.get("uid"), &json!({k.clone(): v}))?;
                        let src = Source::from_recipe(&Recipe::from_value(next)?, None, false)?;
                        let ra = RenderArgs { width: 600, height: 400, views: views.clone(), ..Default::default() };
                        let out = Path::new(dir).join(format!("{k}={v}"));
                        row["renders"] = render_views(&src, &out, &ra, "")?["contactSheet"].clone();
                    }
                }
                let out = a.get("out").context("preset sample needs --out FILE (a new preset)")?;
                let mut file = std::fs::File::create_new(out).context("choose a fresh preset path")?;
                use std::io::Write;
                writeln!(file, "{}", crate::jsfmt::pretty(&sampled))?;
                return Ok(json!({"preset": out, "samples": rows, "inputs": sampled["inputs"]}));
            }
            if a.pos.first().is_some_and(|p| p == "status") {
                need(a.pos.len() > 1, "preset status RECIPE|DIR ...")?;
                let dir = crate::project::folder(a.get("project"))?.join("presets");
                let mut files: Vec<PathBuf> = vec![];
                for p in a.pos[1..].iter().map(PathBuf::from) {
                    if !p.is_dir() { files.push(p); continue; }
                    let mut inside: Vec<PathBuf> = std::fs::read_dir(&p)?.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json")).collect();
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
                        use std::io::Write;
                        let mut file = std::fs::File::create_new(path).context("choose a fresh output recipe path")?;
                        writeln!(file, "{}", crate::jsfmt::pretty(&next))?;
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
                    let from = Path::new(&a.pos[2]).canonicalize()?;
                    let home = a.get("project").map(PathBuf::from).or_else(|| std::env::var_os("GLOBBERATOR_PROJECT").map(PathBuf::from)).unwrap_or(std::env::current_dir()?);
                    let ours = home.join(".globberator/presets").canonicalize().is_ok_and(|h| from.parent() == Some(h.as_path()));
                    let row = if ours { crate::updates::row(&from.file_name().unwrap().to_string_lossy(), &preset, a.get("uid"), &inputs)? } else { None };
                    let tracked = row.is_some();
                    crate::updates::forget(&mut value, &preset, a.get("uid"));
                    if let Some(row) = row { crate::updates::record(&mut value, row); }
                    let out = a.get("out").context("preset apply needs --out FILE")?;
                    if let Some(parent) = Path::new(out).parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let mut file = std::fs::File::create_new(out)
                        .context("choose a fresh output recipe path")?;
                    use std::io::Write;
                    writeln!(file, "{}", crate::jsfmt::pretty(&value))?;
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
        "reference" if a.pos.first().is_some_and(|x| matches!(x.as_str(), "render" | "lock" | "compare" | "propose")) => reference_command(&a),
        "reference" => {
            let project = if a.pos.first().is_some_and(|act| act == "promote")
                && a.get("project").is_none()
            {
                let dir = a
                    .get("dir")
                    .context("reference promote NAME needs --dir RUN")?;
                let state = run::status(Path::new(dir))?;
                state["project"]
                    .as_str()
                    .and_then(|p| Path::new(p).parent())
                    .map(Path::to_path_buf)
            } else {
                None
            };
            let root =
                crate::project::folder(a.get("project").or_else(|| project.as_ref()?.to_str()))?;
            match a.pos.first().map(String::as_str) {
                Some("list") => crate::project::list(&root),
                Some("use") if a.pos.len() == 2 => crate::project::select(&root, &a.pos[1]),
                Some("promote") if a.pos.len() == 2 => {
                    let dir = a
                        .get("dir")
                        .context("reference promote NAME needs --dir RUN")?;
                    crate::project::promote(&root, Path::new(dir), &a.pos[1])
                }
                _ => bail!("reference list | use NAME | promote NAME --dir RUN"),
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
        "migrate" => {
            need(a.pos.len() == 1 && a.get("out").is_some() && a.get("to").is_some(), "migrate RECIPE --to 2 --out NEW.json")?;
            let to: u64 = a.get("to").unwrap().parse().map_err(|_| anyhow!("--to must be a recipe version such as 2"))?;
            let (next, mut report) = crate::migrate::migrate(&read_json(&a.pos[0])?, to)?;
            let out = a.get("out").unwrap();
            if let Some(d) = Path::new(out).parent() { if !d.as_os_str().is_empty() { std::fs::create_dir_all(d)?; } }
            let mut file = std::fs::File::create_new(out)
                .with_context(|| format!("{out}: migrate writes a new file; choose a path that does not exist"))?;
            std::io::Write::write_all(&mut file, (crate::jsfmt::pretty(&next) + "\n").as_bytes())?;
            report["recipe"] = json!(out);
            Ok(report)
        }
        "describe" => {
            if a.flag("generators") { return Ok(ops::generator_list()); }
            if a.flag("skin") { return Ok(ops::describe_skin()); }
            if a.flag("examples") { return Ok(ops::describe_examples()); }
            if let Some(p) = a.get("part") { return ops::describe_part(p); }
            if let Some(r) = a.get("motion") {
                // The animator's view: body plan, gait numbers and the clips this rig can play.
                let recipe = Recipe::load(Path::new(r))?;
                let asset = gb_rig::assemble(&recipe, &Default::default())?;
                if asset.layout.spine.is_none() {return Ok(json!({"engine":"core","clips":gb_motion::core_body::actions(&recipe)}));}
                let rig = gb_motion::anim::AnimRig::from_asset(&asset, &recipe)?;
                if let Some(clip) = a.get("debug-clip") {
                    let fps = json::f_or(recipe.get("motion"), "fps", 30.0);
                    return Ok(json!({"rig": rig.to_python(), "frames": gb_motion::anim::record::debug_frames(&rig, clip, fps)}));
                }
                let an = gb_motion::anim::Animator::new(rig.clone());
                let limbs: Vec<Value> = an.st.iter().map(|st| { let l = &rig.limbs[st.l]; json!({"limb": l.key, "role": l.role, "side": l.side, "u": round_dp(l.u, 3),
                    "length": round_dp(st.length, 4), "stance": l.stance, "walkOffset": st.walk_offset, "runOffset": st.run_offset, "reach": round_dp(st.reach, 4),
                    "sprawls": gb_motion::anim::animator::sprawls(&st.rest_j, st.side, st.length, gb_motion::anim::animator::SPRAWL_LIMIT)}) }).collect();
                return Ok(json!({"engine": "animator",
                    "clips": an.clips, "variants": ["walk_back", "walk_left", "walk_right", "walk_turn_left", "turn_left_90", "..."],
                    "legs": an.legs.len(), "arms": an.arms.len(), "humanoid": an.humanoid, "locomotion": rig.locomotion,
                    "hub": rig.names[rig.spine[rig.hub]], "legLength": round_dp(an.leg_len, 4), "bodyLength": round_dp(rig.body_len, 4),
                    "walk": {"speed": round_dp(an.walk_speed, 4), "frequency": round_dp(an.freq("walk"), 4), "duty": an.duty_of("walk"), "settle": round_dp(an.walk_settle, 4)},
                    "run": {"speed": round_dp(an.run_speed, 4), "frequency": round_dp(an.freq("run"), 4), "duty": an.duty_of("run"), "settle": round_dp(an.run_settle, 4)},
                    "limbs": limbs, "dynamics": gb_motion::dynamic_chains(&asset, &recipe, &gb_motion::Poser::new(&asset))?.iter().map(|c| json!({"chain": c.name, "params": c.params.to_json()})).collect::<Vec<_>>(),
                    "authoring": motion_authoring()}));
            }
            need(a.pos.len() == 1, "describe needs --part ID, --generators or RECIPE.json")?;
            ops::describe_recipe(&Recipe::from_value(read_json(&a.pos[0])?)?)
        }
        "animations" => {
            let sub = a.pos.first().map(String::as_str).unwrap_or("");
            need(a.pos.len() == 2, "animations needs list|bake RECIPE.json")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            match sub {
                "list" => crate::animations::list(&recipe, a.get("type")),
                "bake" => {
                    let out = a.get("out").ok_or_else(|| anyhow!("animations bake needs --out DIR"))?;
                    crate::animations::bake(&recipe, &a.all("entry"), Path::new(out))
                }
                _ => bail!("animations needs list or bake"),
            }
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
            if let Some(d) = Path::new(out).parent() { if !d.as_os_str().is_empty() { std::fs::create_dir_all(d)?; } }
            std::fs::write(out, serde_json::to_string(&shape)? + "\n")?;
            report["shape"] = json!(out);
            Ok(report)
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
            for k in ["against", "references"] { need(a.get(k).is_none(), &format!("--{k} needs a recipe check, not --glb"))?; }
            let glb = Path::new(a.get("glb").unwrap());
            let mut v = crate::check_file::check(glb, &a.list("clips").unwrap_or_default())?;
            if let Some(out) = a.get("out") {
                std::fs::create_dir_all(out)?;
                let at = Path::new(out).join(format!("{}.check.json", glb.file_stem().and_then(|s| s.to_str()).unwrap_or("file")));
                std::fs::write(&at, serde_json::to_string_pretty(&v)?)?;
                v["report"] = json!(at.display().to_string());
            }
            Ok(v)
        }
        "check" if a.pos.is_empty() && a.flag("list") => Ok(crate::checks::list()),
        "check" if a.get("list").is_some() => bail!("write check RECIPE.json --list, with the recipe first"),
        "check" if a.flag("list") => {
            // What is already known about this version, without checking it.
            need(a.pos.len() == 1, "check --list takes one RECIPE.json, or nothing")?;
            let dir = std::env::temp_dir().join(format!("globberator-list-{}", std::process::id()));
            let mut opts = build_options(&a)?;
            opts.checks = crate::checks::Plan::of(None, false)?.looking();
            let v = write_build(&Recipe::load(Path::new(&a.pos[0]))?, &opts, &dir, None, true, false);
            let _ = std::fs::remove_dir_all(&dir);
            Ok(json!({"checks": v?["checks"]}))
        }
        "build" | "check" => {
            need(a.pos.len() == 1, &format!("{cmd} needs RECIPE.json"))?;
            let out = match (cmd.as_str(), a.get("out")) { (_, Some(o)) => PathBuf::from(o), ("check", None) => std::env::temp_dir().join("globberator-check"), _ => bail!("build needs --out DIR") };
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
                    return Ok(json!({"pass": report["gates"]["pass"], "checks": v["checks"], "changes": changes, "failures": crate::delta::failures(&report), "glb": v["glb"], "report": v["report"]}));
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
                    return Ok(json!({"validation": v["validation"], "pass": pass, "checks": v["checks"], "gates": gates, "behavior": report["gates"]["behavior"], "deformedContacts":report["game"]["deformedContacts"], "flags": report["flags"], "diagnostics": report["diagnostics"], "glb": v["glb"], "reference": {"report": c["report"], "findings": c["findings"]}}));
                }
                return Ok(json!({"validation": v["validation"], "pass": report["gates"]["pass"], "checks": v["checks"], "gates": report["gates"]["gates"], "behavior": report["gates"]["behavior"], "deformedContacts":report["game"]["deformedContacts"], "flags": report["flags"], "diagnostics": report["diagnostics"], "glb": v["glb"]}));
            }
            Ok(v)
        }
        "keep" => {
            if let Some(dir) = a.get("check") { crate::keep::check(Path::new(dir))?; return Ok(Value::Null); }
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
            if let Some(f) = a.num("frames")? { need(f >= 1.0, "--frames needs at least 1")?; t.frames = f as usize; }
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
        "render" => {
            let out = a.get("out").ok_or_else(|| anyhow!("render needs --out DIR"))?;
            let src = source(&a, a.get("clip").is_some())?;
            let (w, h) = a.size((1200, 800))?;
            let mut ra = RenderArgs { width: w, height: h, clip: a.get("clip").map(String::from), heat_bone: a.get("bone").map(String::from), wire: a.flag("wire"), ..Default::default() };
            if let Some(v) = a.list("views") { ra.views = v; }
            if let Some(f) = a.num("frames")? { ra.frames = f as usize; }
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
        "run" => {
            need(a.pos.len() >= 2, "run needs init|candidate|accept|reject|status|finish DIR")?;
            let dir = Path::new(&a.pos[1]);
            match a.pos[0].as_str() {
                "init" => {
                    let mut v = run::init_project(dir, Path::new(a.get("recipe").ok_or_else(|| anyhow!("run init needs --recipe RECIPE.json"))?), a.get("brief"), &a.all("reference"), a.get("ratios").map(Path::new), &crate::project::folder(a.get("project"))?, a.get("standard"))?;
                    if let Some(m) = a.get("references") { v["referenceLock"] = run::lock_references(dir, Path::new(m))?; }
                    Ok(v)
                }
                "candidate" => {
                    need(a.pos.len() == 3, "run candidate needs DIR RECIPE.json --note TEXT")?;
                    let note = a.get("note").ok_or_else(|| anyhow!("run candidate needs --note \"what changed and why\""))?;
                    run::candidate_with_motion(dir, Path::new(&a.pos[2]), !a.flag("rig-only"), &run::CandidateArgs {
                        note, views: a.list("views").unwrap_or_else(|| ["side", "front", "three_quarter", "head", "paw"].map(String::from).to_vec()),
                        clips: a.list("clips").unwrap_or_default(), ref_view: a.get("ref-view").map(String::from),
                    })
                }
                "accept" => run::accept_with(dir, a.get("id"), a.get("note"), a.flag("allow-regression")),
                "reject" => run::reject(dir, a.get("id"), a.get("note")),
                "status" => run::status(dir),
                "finish" => run::finish(dir, &build_options(&a)?, a.num("seconds")?.unwrap_or(3.0)),
                other => bail!("unknown run step {other}"),
            }
        }
        "guide" => Ok(json!({"guide": crate::guide::guide(Some(&rest.join(" ")))?})),
        "help" | "--help" => Ok(json!({"usage": USAGE})),
        other => bail!("unknown command \"{other}\"\n\n{USAGE}"),
    }
}

/// How to choose, restyle and author clips: shown with `describe --motion`, where it is used.
fn motion_authoring() -> Value {
    json!({
        "rig": "Clips come from the rig: limbs whose role contains leg plan footprints and swing between them; arms counter-swing; motion.locomotion crawl slithers a legless body; axial_lateral, axial_vertical and paddling swim; flight flaps wing limbs or prims parts with cap flap; pulse pulses a bell. Parts animate by params.cap (look, flop, flap, sway, paddle). Actions (roar, wave, hop, reach, landing, startle, scan, walk_halt, takeoff, coil ...) appear in clips only when the anatomy supports them. trot, gallop and sniff come from the quadruped engine on fore+hind bodies.",
        "include": "motion.include picks clips (default every clip above). Directional and turning variants are requested by name (walk_left, run_back_right, walk_turn_left, turn_left_90). Declare the clips the asset needs in expectations.clips; any the rig can't play are listed in diagnostics.motionFit.missing.",
        "style": "motion.style, or per clip: stride, lift, frequency, bob (multipliers), settle (extra crouch, leg lengths), duty {walk, run}, offsets per limb uid or key ({fore: 0} puts both fore limbs in phase).",
        "restyle": "motion.clips.NAME = {base: walk, style: {...}, overlay: {TRACK: [[phase, value], ...]}}: a restyled loop, overlay tracks over each stride (phase 0..1).",
        "action": "motion.clips.NAME = {tracks: {TRACK: [[seconds, value], ...]}, length: 1.6, loop: false, from: idle}: a new action; from a gait plays it over that gait. ground: false for a clip that swims or flies, or [[from, to], ...] for the seconds it is on the ground.",
        "tracks": "body_pitch, body_roll (degrees), body_lift (leg lengths), spine_arch (a hump), spine_bend (a C curve), spine_twist (about the spine; the head turns back), tail_lift (degrees), and crouch, jump, head_pitch, head_yaw, head_tilt, mouth, arms_up, flap, wave, reach, shake, coil. arms_up and reach move every arm. An unknown track is an error.",
        "bone channels": "bone:NAME.rotation (degrees) or bone:NAME.translation (recipe units), [t,x,y,z] rows or {keys,chain,delay}; bone:NAME.slide, [t,distance] rows for a part with params.slide; bone:NAME.glide, [t,along] or [t,along,across] rows for a limb in rig.glides, whose root goes over the body. See docs/motion-controls.md.",
        "limb channels": "Ground legs accept swivel only. Use direct bone controls on wings, tails, flight, swimming and regrip. KEY.channel drives one side (arm_R), UID.channel both, mirrored. KEY.hand [t, x, y, z]: the hand from the limb root in limb lengths, body frame (x outward, y up, z forward), reached by IK. KEY.weight 0..1 blends it with the stock pose. KEY.swivel turns the elbow or knee about the root-to-hand line (degrees, positive outward). KEY.hand_pitch, hand_yaw, hand_roll turn the end bone. The IK turns the shortest way between keys: add a key where the hand must travel around the body or head.",
        "check": "Authored clips are baked, gated and flagged like native ones. Planted feet that slide in an authored clip usually mean the overlay lifts or tilts the body further than the legs reach. diagnostics.motionFit flags stock gaits that don't suit the body (paddle-tipped legs, a long body on short legs, a biped gait on forelimbs) with the fix: author the clip rather than ship the stock one. Look at the strips of every clip you change.",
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
/// within reach for as long as it lasts). `check` and `run candidate`
/// both use them.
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
        out.push(json!({"gate": "holds", "pass": holds.iter().all(|h| h["reached"] != false), "unmeasured": holds.iter().filter(|h| h["partial"] == true).count(), "detail": holds, "class": "structural", "blocking": true}));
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
        Some(g) => Ok((crate::reference::Subject::from_glb(Path::new(g), a.num("lod")?.unwrap_or(0.0) as usize)?, None)),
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
                (Some(g), _) => rf::Subject::from_glb(Path::new(g), a.num("lod")?.unwrap_or(0.0) as usize)?,
                (None, Some(p)) => rf::Subject::from_asset(&gb_rig::assemble(&Recipe::load(Path::new(&p))?, &Default::default())?, &p),
                _ => bail!("reference lock needs --recipe RECIPE.json or --glb FILE.glb to resolve anchors on"),
            };
            let lock = rf::lock(Path::new(manifest), &subject)?;
            let out = a.get("out").context("reference lock needs --out LOCK.json")?;
            std::fs::write(out, crate::jsfmt::pretty(&lock) + "\n")?;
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
        _ => bail!("reference render | lock | compare | propose"),
    }
}
