//! Command dispatcher shared by the CLI and the MCP server: argv in, JSON out.
use crate::render::{render_video, render_views, RenderArgs, Source};
use crate::{ops, BuildOptions};
use anyhow::{anyhow, bail, Context, Result};
use gb_core::Recipe;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default, Debug, Clone)]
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

/// Parse the opt-in visual measurement options before opening any source.
pub(crate) fn show_args(command: &str, a: &Args) -> Result<Option<crate::show::ShowArgs>> {
    let err=|code:&'static str,path:&str,message:&str,received:Option<Value>,allowed:Value| -> anyhow::Error {
        gb_core::diagnostic::Diagnostic::error(code,command,path,message,received,allowed).into()
    };
    let Some(mode) = a.get("show") else {
        if a.get("time").is_some()||a.get("between").is_some(){
            return Err(err("show.required","--show","--time and --between require --show",None,json!({"enum":["stretch","overlap","floor","pieces"]})));
        }
        return Ok(None);
    };
    for name in ["show", "time", "between", "clip", "frames"] {
        if let Some(values)=a.kv.get(name).filter(|v|v.len()>1) {
            return Err(err("show.optionCount",&format!("--{name}"),"option can be specified only once",Some(json!(values)),json!({"maxItems":1})));
        }
    }
    if a.get("clip")==Some(""){return Err(err("show.emptyClip","--clip","clip name must be nonempty",Some(json!("")),json!({"type":"string","minLength":1})));}
    if !["stretch","overlap","floor","pieces"].contains(&mode){
        return Err(err("show.mode","--show","unknown visual measurement",Some(json!(mode)),json!({"enum":["stretch","overlap","floor","pieces"]})));
    }
    let time=a.num("time")?;
    if let Some(t)=time {
        if !t.is_finite()||t<0.0 {return Err(err("show.timeRange","--time","time must be finite and nonnegative",Some(crate::actions::numeric_token(a.get("time").unwrap())),json!({"type":"number","minimum":0})));}
        if a.get("clip").is_none_or(str::is_empty){return Err(err("show.required","--clip","--time requires --clip",None,json!({"type":"string","minLength":1})));}
    }
    let between=a.get("between").map(|s| -> Result<[String;2]> {
        if mode!="overlap" {return Err(err("show.incompatibleOption","--between","--between requires overlap",Some(json!(s)),json!({"when":{"--show":"overlap"}})));}
        let mut names=s.split(',').map(str::trim);
        let x=names.next().unwrap_or("");let y=names.next().unwrap_or("");
        if x.is_empty()||y.is_empty()||names.next().is_some(){
            return Err(err("show.pair","--between","expected exactly two names separated by a comma",Some(json!(s)),json!({"type":"string","format":"comma-separated-nonempty-pair"})));
        }
        Ok([x.to_owned(),y.to_owned()])
    }).transpose()?;
    if a.frame_count()?.is_some(){
        if !matches!(mode,"stretch"|"overlap"|"floor"){return Err(err("show.incompatibleOption","--frames","moving measurement is unavailable for this mode",a.get("frames").map(crate::actions::numeric_token),json!({"when":{"--show":["stretch","overlap","floor"]}})));}
        if a.get("clip").is_none(){return Err(err("show.required","--clip","--frames requires --clip",None,json!({"type":"string","minLength":1})));}
        if time.is_some(){return Err(err("show.incompatibleOption","--time","--time and --frames are mutually exclusive",time.map(|t|json!(t)),json!({"when":{"--frames":false}})));}
    }
    let incompatible=|k:&str| a.get(k).map(|v|json!(v)).or_else(||a.flag(k).then(||json!(true)));
    let forbidden:&[&str]=if command=="try"{&["paths","hold-still","compare","against","clock"]}else{&["bone","wire"]};
    for k in forbidden {
        if let Some(v)=incompatible(k){return Err(err("show.incompatibleOption",&format!("--{k}"),"option is incompatible with --show",Some(v),json!({"not":{},"when":{"--show":true}})));}
    }
    if command=="render" {
        if a.get("glb").is_some()&&!a.pos.is_empty(){return Err(err("show.source","--glb","--show takes a recipe or GLB, not both",a.get("glb").map(|v|json!(v)),json!({"oneOf":[{"required":["recipe"]},{"required":["--glb"]}]})));}
        if a.get("lod").is_some()&&a.get("glb").is_none(){return Err(err("show.required","--glb","--lod requires --glb",None,json!({"type":"string"})));}
        if a.get("voxel").is_some()&&a.get("glb").is_some(){return Err(err("show.incompatibleOption","--voxel","--voxel is available for recipe preview, not GLB",a.get("voxel").map(crate::actions::numeric_token),json!({"when":{"--glb":false}})));}
    }
    Ok(Some(crate::show::ShowArgs{mode:mode.to_owned(),time,between}))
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
    need(!a.flag("root-motion") && a.get("root-motion").is_none(), crate::actions::REMOVED_ROOT_MOTION)?;
    o.voxel = a.num("voxel")?;
    o.smoothing = a.num("smoothing")?.map(|v| gb_rig::asset::validate_smoothing(v, "--smoothing")).transpose()?;
    o.clips = a.list("clips");
    if let Some(l) = a.list("lods") {
        o.triangles = l.iter().map(|s| s.parse()).collect::<Result<_, _>>()?;
        o.lods_explicit = true;
    }
    if let Some(t) = a.num("texture")? {
        if !(t.is_finite()&&t.fract()==0.0&&t>=1.0&&t<=gb_game::lod::MAX_TEXTURE_SIZE as f64) {
            return Err(gb_core::diagnostic::Diagnostic::error("build.textureRange","build","--texture","texture size outside whole pixel range",Some(json!(t)),json!({"type":"integer","minimum":1,"maximum":gb_game::lod::MAX_TEXTURE_SIZE})).into());
        }
        o.texture = t as usize;
    }
    if let Some(p) = a.get("texture-padding") {
        o.texture_padding = Some(crate::actions::index_value(p).filter(|p| (1..=128).contains(p))
            .ok_or_else(|| gb_core::diagnostic::Diagnostic::error("build.texturePaddingRange","build","--texture-padding",
                "Texture padding outside supported whole pixel range",
                Some(crate::actions::index_value(p).map_or_else(||json!(p),|n|json!(n))),
                json!({"type":"integer","minimum":1,"maximum":128})))? as u32);
    }
    crate::pipeline::validate_texture_padding(&o)?;
    if let Some(r) = a.num("ao-rays")? {
        if !(r.is_finite()&&r.fract()==0.0&&r>=1.0&&r<=gb_game::bake::MAX_AO_RAYS as f64) {
            return Err(gb_core::diagnostic::Diagnostic::error("build.aoRaysRange","build","--ao-rays","AO ray count outside whole count range",Some(json!(r)),json!({"type":"integer","minimum":1,"maximum":gb_game::bake::MAX_AO_RAYS})).into());
        }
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

/// Build and write the GLB, sidecar and report (plus requested textures).
pub fn write_build(recipe: &Recipe, opts: &BuildOptions, out: &Path, name: Option<&str>, textures: bool) -> Result<Value> {
    let requested = name.map(String::from).unwrap_or_else(|| base_name(recipe));
    // Check the longest extension before expensive work; all three outputs share the stem.
    let leaf = crate::portable_name::names(&[requested.clone()], ".report.json", 255).remove(0);
    let base = leaf.strip_suffix(".report.json").unwrap();
    if name.is_some() && base != requested {
        return Err(gb_core::diagnostic::Diagnostic::error("output.invalidName", recipe.name(), "--name",
            "the requested output stem is not a portable file name",
            Some(json!(requested)), json!({"type":"string","maxBytesWithSuffix":255,"suffix":".report.json","format":"portable-file-stem"})).into());
    }
    let res = crate::build_asset(recipe, opts)?;
    publish_build(res, out, base, textures)
}

/// Only measured misses of explicitly authored targets in the short reply.
/// The complete measurements (including every passing row) remain in report.json.
fn authored_misses(report: &Value) -> Vec<Value> {
    gb_core::json::arr(&report["authoredContracts"], "violations").iter().filter_map(|v| {
        let code = v["code"].as_str()?;
        let detail = &v["detail"];
        let compact = match code {
            // Already displayed individually in missingClips and missedHolds.
            "clip.required" | "hold.unreached" => return None,
            "joint.motionContract" => {
                let rows: Vec<_> = detail["clips"].as_object().into_iter().flatten()
                    .flat_map(|(_, c)| gb_core::json::arr(c, "rows").iter())
                    .filter(|r| r["blocking"] == true).collect();
                let mut missed = json!({"rows": rows});
                for key in ["reason", "sourceMismatchReason"] {
                    if detail[key].is_string() { missed[key] = detail[key].clone(); }
                }
                missed
            }
            "connection.declared" => json!({
                "name": detail["name"], "uid": detail["uid"], "faults": detail["faults"],
            }),
            _ => detail.clone(),
        };
        Some(json!({"code": code, "path": v["path"], "detail": compact}))
    }).collect()
}

/// Only actual file warnings or scoped authored diagnostics belong in the short reply.
/// A readable file is enforced before publication, not a modeling verdict.
fn publication_diagnostics(report: &Value, summary: &mut Value) {
    let validation = &report["validation"];
    if validation["warnings"].as_u64().is_some_and(|n| n > 0) {
        summary["validation"] = json!({"validator": validation["validator"],
            "warnings": validation["warnings"], "messages": validation["messages"]});
    }
    if report["exportChecks"]["missingClips"].as_array().is_some_and(|v| !v.is_empty()) {
        summary["missingClips"] = report["exportChecks"]["missingClips"].clone();
    }
    if let Some(coverage) = report["connections"].get("coverage") {
        if coverage["declared"]["count"].as_u64().is_some_and(|n| n > 0) {
            summary["connectionCoverage"] = coverage.clone();
        }
    }
}

#[cfg(test)]
#[test]
fn publication_reply_only_reports_actual_file_warnings_and_selected_coverage() {
    let mut report = json!({"validation":{"validator":"example","errors":0,"warnings":0,"messages":[]},
        "exportChecks":{"missingClips":[]},"connections":{"coverage":{"declared":{"status":"not applicable","count":0},"implied":{"status":"not run","count":2}}}});
    let mut reply = json!({});
    publication_diagnostics(&report, &mut reply);
    assert_eq!(reply, json!({}));
    report["validation"]["warnings"] = json!(1);
    report["validation"]["messages"] = json!(["warning EXAMPLE /meshes/0: actual issue"]);
    report["exportChecks"]["missingClips"] = json!(["walk"]);
    report["connections"]["coverage"]["declared"] = json!({"status":"measured","count":1});
    publication_diagnostics(&report, &mut reply);
    assert_eq!(reply["validation"], json!({"validator":"example","warnings":1,"messages":["warning EXAMPLE /meshes/0: actual issue"]}));
    assert_eq!(reply["missingClips"], json!(["walk"]));
    assert_eq!(reply["connectionCoverage"], report["connections"]["coverage"]);
}

/// Validate structural file integrity before creating any output.
fn publish_build(res: crate::BuildResult, out: &Path, base: &str, textures: bool) -> Result<Value> {
    crate::validate::ensure_valid(&res.report["validation"])?;
    gb_core::file_access::create_dir_all(out)?;
    let glb_path = out.join(format!("{base}.glb"));
    gb_core::file_access::write(&glb_path, &res.glb)?;
    gb_core::file_access::write_data(out.join(format!("{base}.asset.json")), crate::jsfmt::pretty(&res.sidecar) + "\n")?;
    let mut report = res.report.clone();
    report["glb"] = json!(format!("{base}.glb"));
    let mut summary = json!({
        "glb": glb_path.display().to_string(),
        "lods": res.sidecar["lods"].as_array().unwrap().iter().map(|l| l["triangles"].clone()).collect::<Vec<_>>(),
        "bones": res.sidecar["skeleton"]["bones"],
        "clips": res.sidecar["clips"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v["speed"].clone())).collect::<serde_json::Map<_, _>>(),
        "metersPerUnit": res.sidecar["metersPerUnit"],
        "seconds": res.report["timings"]["build"].as_f64().unwrap_or(0.0) / 1000.0,
    });
    publication_diagnostics(&report, &mut summary);
    if let Some(v) = report.get("materialLayersOmitted") { summary["materialLayersOmitted"] = v.clone(); }
    if let Some(v) = report["timings"].get("buildCache") { summary["buildCache"] = v.clone(); }
    let misses = authored_misses(&report);
    if !misses.is_empty() { summary["authoredMisses"] = json!(misses); }
    if let Some(v) = report.get("stretchVolumes") { summary["stretchVolumes"] = v.clone(); }
    if let Some(v) = report.get("cover") {
        let mut cover = v.clone();
        cover["lods"] = json!(res.sidecar["lods"].as_array().into_iter().flatten()
            .filter_map(|l| l.get("cover").cloned()).collect::<Vec<_>>());
        summary["cover"] = cover;
    }
    if let Some(v) = report.get("anatomy") { summary["anatomy"] = v.clone(); }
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
    gb_core::file_access::write_data(out.join(format!("{base}.report.json")), crate::jsfmt::pretty(&report) + "\n")?;
    if textures {
        for (n, png) in &res.textures { gb_core::file_access::write(out.join(n), png)?; }
        summary["textures"] = json!(res.textures.keys().collect::<Vec<_>>());
    }
    summary["report"] = json!(out.join(format!("{base}.report.json")).display().to_string());
    Ok(summary)
}

#[cfg(test)]
#[test]
fn malformed_export_is_refused_before_any_publication() {
    let recipe = Recipe::from_value(crate::ops::new_recipe("malformed export", "blank").unwrap()).unwrap();
    let opts = BuildOptions { texture: 64, triangles: vec![600,300], anim: false, ..Default::default() };
    let mut res = crate::build_asset(&recipe, &opts).unwrap();
    // Inject an actual truncated byte sequence at the publication boundary,
    // measured by the same export validator as an ordinary build.
    res.glb.truncate(7);
    res.report["validation"] = crate::validate::validate_export_bytes(&res.glb, "malformed export");
    assert!(res.report["validation"]["errors"].as_u64().unwrap_or(0)>0);
    let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let out = root.path().join("out");
    gb_core::file_access::create_dir_all(&out).unwrap();
    assert!(publish_build(res, &out, "bad", true).is_err());
    assert_eq!(gb_core::file_access::read_dir(&out).unwrap().count(), 0);
}


#[cfg(test)]
#[test]
fn short_reply_contains_only_measured_authored_misses() {
    let report = json!({"authoredContracts":{"violations":[
        {"code":"hold.unreached","path":"/motion/clips/a/ops","detail":{"reached":false}},
        {"code":"clip.required","path":"/expectations/clips","detail":{"missing":"b"}},
        {"code":"joint.motionContract","path":"/rig/constraints","detail":{"clips":{"a":{"rows":[
            {"bone":"passing", "blocking":false,"maxExcess":0},
            {"clip":"a","bone":"missed","blocking":true,"maxExcess":1.5,"tolerance":0.1}
        ]}}}},
        {"code":"connection.declared","path":"/parts/0/connect","detail":{
            "name":"arm","uid":"arm","faults":[{"code":"attachment.detached","value":0.05}],
            "lods":[{"passing":true}]}}
    ]}});
    let misses = authored_misses(&report);
    assert_eq!(misses.len(), 2);
    assert_eq!(misses[0]["detail"]["rows"], json!([{"clip":"a","bone":"missed","blocking":true,"maxExcess":1.5,"tolerance":0.1}]));
    assert_eq!(misses[1]["detail"]["faults"], json!([{"code":"attachment.detached","value":0.05}]));
    assert!(misses[1]["detail"].get("lods").is_none());
    assert!(authored_misses(&json!({"authoredContracts":{"violations":[]}})).is_empty());
    assert!(authored_misses(&json!({})).is_empty());
}

/// Bound the displayed rows from a broad contact measurement; the saved
/// report retains each sampled witness and all coverage details.
fn printed_touch(mut report: Value) -> Value {
    const SHOW: usize = 12;
    for (key, count_key, shown_key) in [("pairs","pairCount","shownPairs"),
        ("estimates","estimateCount","shownEstimates"), ("unmeasured","unmeasuredCount","shownUnmeasured")] {
        if let Some(rows) = report[key].as_array_mut() {
            let count = rows.len();
            rows.truncate(SHOW);
            report[count_key] = json!(count);
            report[shown_key] = json!(count.min(SHOW));
        }
    }
    report["reviewOutput"] = json!(if let Some(path) = report["report"].as_str() {
        format!("Showing up to {SHOW} rows of each kind. All measured rows, estimates and unmeasured coverage are in {path}.")
    } else {
        format!("Showing up to {SHOW} rows of each kind. Use --out DIR to save every row, estimate and unmeasured coverage.")
    });
    report
}

#[cfg(test)]
#[test]
fn broad_touch_projection_keeps_witness_rows_and_counts_all_rows() {
    let pairs: Vec<_> = (0..60).map(|i|json!({"between":[format!("part_{i}"),"body"],
        "worst":{"depth":60-i,"places":["example witness"]}})).collect();
    let estimates: Vec<_> = (0..100).map(|i|json!({"between":[format!("estimate_{i}"),"body"]})).collect();
    let unmeasured: Vec<_> = (0..30).map(|i|json!({"why":format!("unmeasured_{i}")})).collect();
    let full=json!({"pairs":pairs,"estimates":estimates,"unmeasured":unmeasured,
        "lods":[{"coverage":[{"clip":"walk","keysAndMiddles":73}]}]});
    let printed=printed_touch(full.clone());
    assert_eq!(printed["pairs"],json!(&pairs[..12]));
    assert_eq!(printed["pairCount"],60);
    assert_eq!(printed["shownPairs"],12);
    assert_eq!(printed["estimates"],json!(&estimates[..12]));
    assert_eq!(printed["estimateCount"],100);
    assert_eq!(printed["shownEstimates"],12);
    assert_eq!(printed["unmeasured"],json!(&unmeasured[..12]));
    assert_eq!(printed["unmeasuredCount"],30);
    assert_eq!(printed["shownUnmeasured"],12);
    assert_eq!(printed["lods"],full["lods"]);
    assert!(printed.get("reviewCounts").is_none());
    assert!(printed["reviewOutput"].as_str().unwrap().contains("--out DIR"));
    let mut saved=full.clone();saved["report"]=json!("review/touch.json");
    assert!(printed_touch(saved)["reviewOutput"].as_str().unwrap().contains("review/touch.json"));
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
        "build" => first,
        "render" if a.get("glb").is_none() => first,
        "describe" if a.get("field").is_none() && a.get("part").is_none() && !a.flag("generators") && !a.flag("skin") => first.or_else(|| a.get("motion").map(String::from)),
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
            let err = || gb_core::diagnostic::Diagnostic::error("fluid.vector","motion fluid",format!("--{name}"),"expected a comma-separated vector in metres per second",Some(json!(raw)),json!({"type":"string","format":"finite-number-vector3"}));
            let v: Vec<f64> = raw.split(',').map(|v| v.parse::<f64>()).collect::<std::result::Result<_,_>>().map_err(|_| err())?;
            let v: gb_core::V3 = v.try_into().map_err(|_| err())?;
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
                let input=Path::new(&a.pos[1]);
                let recipe_path=a.get("recipe").map(Path::new);
                let out=a.get("out").map(Path::new);
                if let Some(out)=out { crate::motion_audit::validate_output(input,recipe_path,out)?; }
                let glb=crate::render::read_glb_asset(input)?;
                let recipe=recipe_path.map(Recipe::load).transpose()?;
                let mut report=crate::motion_audit::audit_detail(&glb,recipe.as_ref(),a.list("clips"),&Default::default(),out.is_some())?;
                if let Some(out)=out {
                    gb_core::file_access::write_data(out,serde_json::to_string_pretty(&report)?)?;
                    crate::motion_audit::compact_reply(&mut report);
                    report["detailFile"]=json!(out.display().to_string());
                }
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
                if a.pos.len()!=2 {
                    return Err(gb_core::diagnostic::Diagnostic::error("touch.arguments","motion touch","arguments",USAGE,Some(json!(a.pos.get(1..).unwrap_or(&[]))),json!({"type":"array","minItems":1,"maxItems":1})).into());
                }
                let lod = if a.get("lod") == Some("all") { None } else { a.lod()? };
                let t = Touch { between: a.all("between"), clips: a.list("clips"), from: a.num("from")?, to: a.num("to")?, lod, every_lod: a.get("lod") == Some("all"),
                    seat: a.num("seat")?, tolerance: a.num("tolerance")?, voxel: a.num("voxel")?, video: a.flag("video") };
                if a.flag("list") {
                    if !(t.between.is_empty() && t.clips.is_none() && t.from.is_none() && t.to.is_none()
                        && t.seat.is_none() && t.tolerance.is_none() && !t.video
                        && a.get("like").is_none() && a.get("out").is_none()) {
                        let options=["between","clips","from","to","seat","tolerance","like","out"].into_iter().filter_map(|k| a.kv.get(k).map(|v|(format!("--{k}"),json!(v)))).chain(t.video.then(||("--video".into(),json!(true)))).collect::<serde_json::Map<String,Value>>();
                        return Err(gb_core::diagnostic::Diagnostic::error("touch.listOptions","motion touch","--list","measurement and output options are incompatible with name discovery",Some(json!(options)),json!({"options":["--lod","--recipe","--voxel"]})).into());
                    }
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
                if fluid.is_none() {
                    let options=["density","normal","tangent","flow","velocity","columns"].into_iter().filter_map(|k| a.get(k).map(|v|(format!("--{k}"),json!(v)))).chain(a.flag("in-place").then(||("--in-place".into(),json!(true)))).collect::<serde_json::Map<String,Value>>();
                    if !options.is_empty() {
                        return Err(gb_core::diagnostic::Diagnostic::error("swing.fluidMedium","motion swing","--medium","fluid settings require a medium",Some(json!(options)),json!({"enum":["water","air"]})).into());
                    }
                }
                let s = Swing { clip: a.get("clip").unwrap().into(), parts: a.list("part").unwrap_or_default(), freq: a.num("freq")?, damping: a.num("damping")?, most: a.num("most")?, limp: a.flag("limp"), held: a.list("held").unwrap_or_default(), within: a.num("within")?,
                    id: a.get("id").map(String::from), voxel: a.num("voxel")?, hits: a.list("hits").unwrap_or_default(), gap: a.num("gap")?, friction: a.num("friction")?, fluid };
                let refused = |code:&'static str,path:&str,message:&str,received:Value,allowed:Value| gb_core::diagnostic::Diagnostic::error(code,"motion swing",path,message,Some(received),allowed);
                if s.fluid.is_some() && !s.held.is_empty() {
                    return Err(refused("swing.heldFluid","--held","held selection is incompatible with fluid swing",json!(s.held),json!({"maxItems":0,"when":{"--medium":true}})).into());
                }
                if s.parts.is_empty() == s.held.is_empty() {
                    return Err(refused("swing.selection","--part/--held","exactly one selection is required",json!({"--part":s.parts,"--held":s.held}),json!({"oneOf":[{"required":["--part"]},{"required":["--held"]}]} )).into());
                }
                need(s.within.is_none_or(|w| w > 0.0) && (s.within.is_none() || !s.held.is_empty()), "--within is metres above 0, and goes with --held")?;
                if !s.held.is_empty() && !s.hits.is_empty() {
                    return Err(refused("swing.heldHits","--hits","hits are incompatible with held selection",json!(s.hits),json!({"maxItems":0,"when":{"--held":true}})).into());
                }
                if let Some(f)=s.freq.filter(|f|!(*f>0.0 && *f<=30.0)){
                    return Err(refused("swing.frequencyRange","--freq","frequency is outside the supported range",json!(f),json!({"type":"number","exclusiveMinimum":0,"maximum":30})).into());
                }
                if let Some(d)=s.damping.filter(|d|!(0.02..=5.0).contains(d)){
                    return Err(refused("swing.dampingRange","--damping","damping is outside the supported range",json!(d),json!({"type":"number","minimum":0.02,"maximum":5})).into());
                }
                need(s.most.is_none_or(|m| m > 0.0 && m <= 170.0), "--most is degrees, up to 170")?;
                if s.hits.is_empty() && (s.gap.is_some() || s.friction.is_some()) {
                    return Err(refused("swing.contactOptions","--hits","contact settings require a contact selection",json!({"--gap":s.gap,"--friction":s.friction}),json!({"type":"array","minItems":1})).into());
                }
                need(s.friction.is_none_or(|f| (0.0..=2.0).contains(&f)), "--friction is 0 to 2: 0.1 is wet ice, 0.5 dry skin, 1 rubber")?;
                if let Some(f)=s.freq.filter(|_|s.limp){
                    return Err(refused("swing.limpFrequency","--freq","limp response does not accept frequency",json!(f),json!({"not":{},"when":{"--limp":true}})).into());
                }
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
                let shapes = a.get("shapes").map(|n| n.parse::<usize>().ok().filter(|n| (1..=6).contains(n)).ok_or_else(|| gb_core::diagnostic::Diagnostic::error("mend.shapeCount","motion mend","--shapes","shape count outside supported range",Some(json!(n)),json!({"type":"integer","minimum":1,"maximum":6})))).transpose()?.unwrap_or(3);
                let m = Mend { clip: a.get("clip").unwrap().into(), bone: a.get("bone").map(String::from), between: a.get("between").map(String::from), from: a.num("from")?, to: a.num("to")?, shapes, form: a.flag("form"), id: a.get("id").map(String::from), voxel: a.num("voxel")? };
                return command(Path::new(&a.pos[1]), &m, a.get("out").map(Path::new));
            }
            need(a.pos.len() == 2 && a.pos[0] == "plan", "motion plan|audit|samples|deform|touch|balance|fluid|swing|clear|mend ...")?;
            let recipe = Recipe::load(Path::new(&a.pos[1]))?;
            let asset = gb_rig::assemble(&recipe, &Default::default())?;
            if asset.layout.spine.is_none() {
                let plan = gb_motion::core_body::plan(&asset,&recipe,a.list("clips").as_deref(),a.flag("strict"))?;
                gb_motion::build_clips(&asset,&recipe,a.list("clips").as_deref())?;
                return Ok(json!({"clips":plan}));
            }
            let scale = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
            let mut plan = gb_motion::dispatch::plan(&asset, &recipe, a.list("clips").as_deref(), a.flag("strict"))?;
            gb_motion::build_clips(&asset,&recipe,a.list("clips").as_deref())?;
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
                    _ => bail!("rig.edit: use --ops FILE or --limb UID --tip TIP.json with --revision SHA"),
                };
                if let Some(out)=a.get("out"){
                    if result["applicable"] == false {
                        return Err(gb_core::diagnostic::Diagnostic::error("rig.inapplicableEdit","rig resolve","--out","edit did not produce an applicable candidate",Some(result["diagnostics"].clone()),json!({"applicable":true})).into());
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
                let tris = a.list("lods").map(|l| l.iter().map(|t| t.parse::<usize>()).collect::<std::result::Result<Vec<_>, _>>()).transpose()?;
                let explicit = tris.is_some();
                let tris = tris.unwrap_or_else(|| crate::pipeline::DEFAULT_LOD_TARGETS.to_vec());
                let (sampled, mut rows) = crate::components::sample_with_budget(&recipe, &preset, a.get("uid"), &tris, explicit)?;
                // Comparison renders: each sample that applies, in the same views,
                // one folder per input value.
                if let Some(dir) = a.get("renders") {
                    let views = a.list("views").unwrap_or_else(|| vec!["side".into(), "top".into()]);
                    let stems: Vec<_> = rows.iter().filter(|r| r["built"]==true)
                        .map(|r| format!("{}={}", r["input"].as_str().unwrap(), r["value"].as_f64().unwrap())).collect();
                    let leaves = crate::portable_name::names(&stems, "", 255);
                    for (row, leaf) in rows.iter_mut().filter(|r| r["built"]==true).zip(leaves) {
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
            if let Some(path) = a.get("field") { return crate::fields::describe(path); }
            if a.flag("generators") { return Ok(ops::generator_list()); }
            if a.flag("skin") { return Ok(ops::describe_skin()); }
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
                    e.context(gb_core::diagnostic::Diagnostic::error("describe.generatorAsRecipe","describe","recipe",format!("To describe the generator rather than a recipe file, use globberator describe --part {name}"),Some(json!(name)),json!({"oneOf":[{"format":"existing-recipe-file"},{"properties":{"--part":{"const":name}},"required":["--part"]}]})))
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
            if a.pos.first().map(String::as_str) == Some("convert") {
                need(a.pos.len() == 2 && a.get("out").is_some(),
                    "glb convert IN.fbx --out OUT.glb [--textures DIR] | glb convert IN.glb --out OUT.fbx")?;
                return crate::glb_convert::convert(Path::new(&a.pos[1]), Path::new(a.get("out").unwrap()), a.get("textures").map(Path::new));
            }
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
            bail!("glb convert IN.fbx --out OUT.glb [--textures DIR] | glb convert IN.glb --out OUT.fbx | glb inspect|edit FILE.glb ...")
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
        "build" => {
            need(a.pos.len() == 1, "build needs RECIPE.json")?;
            let out = Path::new(a.get("out").context("build needs --out DIR")?);
            let recipe = Recipe::load(Path::new(&a.pos[0]))?;
            let opts = build_options(&a)?;
            write_build(&recipe, &opts, out, a.get("name"), a.flag("textures"))
        }
        "validate" => {
            need(a.pos.is_empty(), "validate needs --glb FILE [--clips NAMES]")?;
            need(a.all("glb").len() == 1 && a.all("clips").len() <= 1, "validate takes one --glb and at most one --clips list")?;
            let path = Path::new(a.get("glb").context("validate needs --glb FILE")?);
            let clips = a.get("clips").map(|s| -> Result<Vec<String>> {
                let clips: Vec<_> = s.split(',').map(str::trim).map(String::from).collect();
                need(clips.iter().all(|c| !c.is_empty()), "--clips needs nonempty comma-separated names")?;
                Ok(clips)
            }).transpose()?.unwrap_or_default();
            crate::validate::validate_file(path, &clips)
        }
        "keep" => {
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
            let mut t = crate::try_edit::TryArgs { clip: a.get("clip").map(String::from), width, height, voxel: a.num("voxel")?, show: show_args("try", &a)?, clay: a.flag("clay"), ..Default::default() };
            if let Some(v) = a.list("views") { need(!v.is_empty(), "--views needs at least one view")?; t.views = v; }
            else if t.show.is_some() && a.get("frames").is_none() { t.views.clear(); }
            if let Some(f) = a.frame_count()? { t.frames = f; if t.show.is_some(){t.show_frames=Some(f);} }
            if let Some(p) = a.list("paths") {
                anyhow::ensure!(!p.is_empty() && t.clip.is_some(), gb_core::diagnostic::Diagnostic::error(
                    "try.pathSelection","try","--paths","paths require a clip and at least one limb, part or bone",
                    Some(json!({"paths":p,"clip":t.clip})),json!({"required":["--clip"],"paths":{"type":"array","minItems":1}})));
                t.paths = p; if a.get("frames").is_none() { t.frames = 6; }
            }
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
            let before = match a.get("against") { Some(p) => Some(read_json(p)?), None if a.flag("compare") => { if a.pos.len()!=2 {
                    return Err(gb_core::diagnostic::Diagnostic::error("try.compareSource","try","--compare","try --compare needs an edit: add OPS.json, or name the other recipe with --against",Some(json!({"compare":true,"ops":a.pos.get(1),"against":a.get("against")})),json!({"anyOf":[{"required":["ops"]},{"required":["against"]}]})).into());
                } Some(from) } None => None };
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
            let show = show_args("render", &a)?;
            need(!a.flag("clay") || (show.is_none() && a.get("glb").is_none() && ra.heat_bone.is_none()), "--clay is for ordinary recipe views, not --glb, --show or --bone")?;
            if let Some(v) = a.list("views") {
                if show.is_some() { need(!v.is_empty(), "--views needs at least one view")?; }
                ra.views = v;
            } else if show.is_some() && a.get("frames").is_none() { ra.views.clear(); }
            if let Some(f) = a.frame_count()? { ra.frames = f; }
            if show.is_none() { ra.validate_pictures()?; }
            let src = source(&a, a.get("clip").is_some())?;
            let (src, colored) = src.with_preview_colors(a.flag("clay") || show.is_some() || ra.heat_bone.is_some());
            ra.preview_colors = colored;
            need(a.get("scene-recipe").is_none()||src.has_scene(a.get("clip")),"--scene-recipe requires --clip naming a scene in that recipe")?;
            let prefix = a.get("lod").map(|l| format!("lod{l}_")).unwrap_or_default();
            match &show {
                Some(show) if a.get("frames").is_some() => crate::show::render_moving_series(&src, Path::new(out), &ra, &prefix, show),
                Some(show) => crate::show::render_views(&src, Path::new(out), &ra, &prefix, show),
                None => render_views(&src, Path::new(out), &ra, &prefix),
            }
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
            let n = a.num("top")?.unwrap_or(8.0);
            need(n.is_finite() && n.fract()==0. && (1.0..=8.0).contains(&n), "rom --top needs a whole number from 1 to 8")?;
            let top=n as usize;
            let names=a.list("joints"); let views=a.list("views");
            crate::rom::validate_visual_request(names.as_deref(),top,views.as_deref())?;
            let stretch=if let Some(mode)=a.get("show") {if mode!="stretch" {bail!("rom --show supports stretch only, got {mode}");} true} else {false};
            need(!a.flag("clay")||!stretch,"--clay is for ordinary recipe views, not --show")?;
            let recipe = Recipe::load(Path::new(&a.pos[0]))?;
            let src = Source::from_recipe(&recipe, a.num("voxel")?, false)?;
            crate::rom::render(src, &recipe, &out, names, top, views, a.flag("clay"), stretch)
        }
        "video" => {
            let out = a.get("out").ok_or_else(|| anyhow!("video needs --out FILE.mp4"))?;
            let seconds = a.num("seconds")?.unwrap_or(3.0);
            let fps = a.num("fps")?.unwrap_or(30.0);
            crate::render::validate_video_request(seconds, fps)?;
            let mut video_args = a.clone();
            if video_args.get("glb").is_none() && video_args.pos.len() == 1 && Path::new(&video_args.pos[0]).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("glb")) {
                let glb = video_args.pos.remove(0);
                video_args.kv.insert("glb".into(), vec![glb]);
            }
            let src = source(&video_args, true)?;
            let clips = a.list("clips").unwrap_or_else(|| src.clip_names());
            if clips.is_empty() { bail!("no clips to record"); }
            let (w, h) = a.size((960, 540))?;
            render_video(&src, Path::new(out), &clips, a.get("view").unwrap_or("side"), seconds, fps, w, h, !a.flag("no-label"))
        }
        "skills" => match a.pos.as_slice() {
            [] => crate::skills::lookup(None),
            [name] => crate::skills::lookup(Some(name.as_str())),
            _ => bail!("skills takes no name or exactly one listed name"),
        },
        "help" => Ok(json!({"help": crate::actions::help(&a.pos.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>())?})),
        "find" => crate::actions::find(&a.pos.join(" "), a.num("most")?.map_or(5, |n| n as usize), a.get("kind"), a.get("reads")),
        other => bail!("unknown command {other:?}"),
    }
}

/// Motion authoring help, shown alongside the actual rig.
fn motion_authoring() -> Value {
    json!({
        "rig": "Resolved bones specify axes, ranges, contacts and limb chains. Motion is authored per asset; clip names do not select a motion generator.",
        "include": "motion.clips holds declared clips. motion.include or --clips selects a subset; omitted means all declarations. No declarations means a rigged mesh without animation. expectations.clips names required deliverable clips; motion list reports declarations.",
        "action": "Direct clips in motion.clips start from rest; length is in seconds, loop is a Boolean (default false), and tracks is a map of named timed channels. Exact channel row forms are in describe --field motion.clips.tracks. An empty tracks map produces a still clip. ops are typed moves. ground is true, false or [[from,to],...] for actual contact intervals; plant/release and holds specify contacts.",
        "bone channels": "bone:NAME.rotation (degrees) or bone:NAME.translation (recipe units), [t,x,y,z] rows or {keys,chain,delay}; bone:NAME.slide, [t,distance] rows for a part with params.slide; bone:NAME.glide, [t,along] or [t,along,across] rows for a limb in rig.glides, whose root goes over the body. See globberator describe --field motion.clips.tracks.",
        "body controls": "Axial rig pose channels: body_pitch, body_roll, body_lift, crouch, jump, spine_arch, spine_bend, spine_twist, head_pitch, head_yaw, head_tilt, tail_lift, mouth, arms_up, reach, grasp, finger_curl, hand_to_mouth. These are pose controls, not hidden motion. With ground:true the body helpers keep bind contacts; see globberator describe --field motion.clips.tracks for units and limits.",
        "limb channels": "LIMB.hand [t,x,y,z] is a target from the limb root in whole-chain lengths (X outward, Y up, Z forward); weight [t,0..1] blends that authored target; swivel [t,degrees] turns bend direction. hand_pitch, hand_yaw and hand_roll rotate its terminal. Exact keys move one side; UID moves mirrored partners. Legs take swivel only; holds or explicit bone tracks encode contact targets.",
        "targets": "Motion ops encode reach, track, hold or placement; rootMotion specifies explicit travel. Joint ranges and bend axes are declarations, not inferred from role names. Secondary chains require explicit requests; idle or tail motion is authored.",
        "review": "try previews poses and paths; render --show colors a selected measurement on the actual pose; motion audit reports measured contact and motion evidence on an export; rig pose draws selected poses."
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
