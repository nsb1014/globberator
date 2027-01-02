//! `try`: draw an edit, alone or under what it replaced, with coarse material
//! colors but no baked textures or detail levels. `Bench` keeps built creatures between draws, so a motion
//! edit does not rebuild one.
use crate::paths::Paths;
use crate::render::{clip_camera, render_at, shared_frame, strip_time, RenderArgs, Source, PREVIEW_COLOR_CAPTION};
use anyhow::{Context, Result};
use gb_core::{json as j, Recipe};
use gb_rig::asset::EmptyIndependentSurface;
use gb_render::{contact_sheet, Image};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct TryArgs { pub views: Vec<String>, pub clip: Option<String>, pub frames: usize, pub paths: Vec<String>,
    /// A bone kept still in a picture of paths.
    pub hold_still: Option<String>,
    /// Match compared versions by seconds, and not by the fraction of the clip.
    pub clock: bool,
    /// Optional actual-geometry visual overlay, independent of ordinary tries.
    pub show: Option<crate::show::ShowArgs>, pub show_frames:Option<usize>, pub clay: bool, pub width: usize, pub height: usize, pub voxel: Option<f64> }
impl Default for TryArgs {
    fn default() -> Self { TryArgs { views: vec!["side".into(), "three_quarter".into()], clip: None, frames: 4, paths: vec![], hold_still: None, clock: false, show: None, show_frames:None, clay: false, width: 600, height: 400, voxel: None } }
}

impl TryArgs {
    fn validate_views(&self) -> Result<()> {
        anyhow::ensure!(self.show.is_some() || !self.views.is_empty(), gb_core::diagnostic::Diagnostic::error("review.emptyViews","try","--views","no requested views",Some(json!(self.views)),json!({"minItems":1})));
        for view in &self.views { crate::render::validate_view(view, "try")?; }
        Ok(())
    }
}

/// The clay size to draw at: `--voxel`, the recipe's own, or twice that.
pub fn voxel(recipe: &Value, a: &TryArgs, fine: bool) -> f64 {
    a.voxel.unwrap_or_else(|| j::f(&recipe["clay"], "voxel", 0.008) * if fine { 1.0 } else { 2.0 })
}

/// What the built creature depends on: every field except `motion`, which
/// only the clip bake reads. A field nobody thought about causes a rebuild.
fn build_key(recipe: &Value) -> Value {
    let mut key = recipe.clone();
    if let Some(o) = key.as_object_mut() { o.remove("motion"); }
    key
}

struct Built { key: Value, voxel: f64, asset: Arc<gb_rig::Asset> }

#[derive(Default)]
pub struct Bench { built: Vec<Built> }

pub struct Drawing { pub sheet: Image, pub report: Value, series:Option<crate::show::SeriesFiles> }

/// Bench::source builds only the selected clip. Measurements therefore describe
/// the candidate's actual preview geometry and motion, never an unbuilt clip
/// or the previous version in a comparison.
fn preview_stretch_volumes(src: &Source, report: &mut Value) {
    let Source::Asset { asset, clips, .. } = src else { return; };
    if let Some(cover) = asset.report.get("cover") { report["cover"] = cover.clone(); }
    if clips.is_empty() || !asset.layout.shapes.iter().any(|s|s.stretch.is_some()) { return; }
    let volumes = crate::pipeline::stretch_volumes(asset, clips);
    if volumes.as_array().is_some_and(|rows| !rows.is_empty()) {
        report["stretchVolumes"] = volumes;
    }
}

impl Bench {
    /// The creature for a recipe, and whether it was already built.
    fn asset(&mut self, recipe: &Value, voxel: f64) -> Result<(Arc<gb_rig::Asset>, bool)> {
        let key = build_key(recipe);
        if let Some(i) = self.built.iter().position(|b| b.voxel == voxel && b.key == key) {
            let hit = self.built.remove(i);
            let asset = hit.asset.clone();
            self.built.push(hit);
            return Ok((asset, true));
        }
        let asset = Arc::new(gb_rig::assemble(&Recipe::from_value(recipe.clone())?, &gb_rig::AssembleOptions { voxel: Some(voxel), ..Default::default() })?);
        self.built.push(Built { key, voxel, asset: asset.clone() });
        // Two versions, each at coarse and normal clay.
        if self.built.len() > 4 { self.built.remove(0); }
        Ok((asset, false))
    }

    /// Whether a recipe can be drawn at this clay size without a rebuild.
    pub fn holds(&self, recipe: &Value, voxel: f64) -> bool {
        let key = build_key(recipe);
        self.built.iter().any(|b| b.voxel == voxel && b.key == key)
    }

    fn source(&mut self, recipe: &Value, voxel: f64, clip: Option<&str>) -> Result<(Source, bool)> {
        let (asset, reused) = self.asset(recipe, voxel)?;
        let clips = match clip {
            Some(c) => gb_motion::build_clips(&asset, &Recipe::from_value(recipe.clone())?, Some(&[c.to_string()]))?,
            None => vec![],
        };
        Ok((Source::asset_source((*asset).clone(),clips,&Recipe::from_value(recipe.clone())?)?, reused))
    }

    /// Draw `after`, under `before` when there is one, through one camera per
    /// view and at the same fractions of the clip.
    pub fn draw(&mut self, before: Option<&Value>, after: &Value, a: &TryArgs, fine: bool) -> Result<Drawing> {
        let start = Instant::now();
        match self.draw_at(before, after, a, fine) {
            Err(e) if !fine && a.voxel.is_none() && e.downcast_ref::<EmptyIndependentSurface>().is_some() => {
                let empty = e.downcast_ref::<EmptyIndependentSurface>().unwrap();
                let coarse_elapsed = start.elapsed().as_secs_f64();
                // Both versions use the same resolution. Do not conceal an
                // empty shell, repeat a retry, or override an explicit voxel.
                let mut d = self.draw_at(before, after, a, true)
                    .with_context(|| format!("coarse clay missed independent surface {}; normal-size retry failed", empty.name))?;
                d.report["normalRetry"] = json!({"surface":empty.name, "coarseVoxel":empty.voxel,
                    "coarseFinestVoxel":empty.finest_voxel, "reason":"coarse independent surface had no triangles"});
                let built = d.report["seconds"]["build"].as_f64().unwrap_or(0.0);
                d.report["seconds"]["build"] = json!(built + coarse_elapsed);
                d.report["seconds"]["total"] = json!(start.elapsed().as_secs_f64());
                Ok(d)
            }
            result => result,
        }
    }

    fn draw_at(&mut self, before: Option<&Value>, after: &Value, a: &TryArgs, fine: bool) -> Result<Drawing> {
        a.validate_views()?;
        anyhow::ensure!(!a.clay || a.show.is_none(), gb_core::diagnostic::Diagnostic::error("review.incompatibleOptions","try","--clay","clay and show are incompatible",Some(json!({"clay":a.clay,"show":a.show.is_some()})),json!({"relation":"at most one enabled"})));
        if let Some(show)=&a.show {
            anyhow::ensure!(before.is_none() && a.paths.is_empty() && a.hold_still.is_none() && !a.clock,
                gb_core::diagnostic::Diagnostic::error("review.incompatibleOptions","try","--show","diagnostic asset cannot be combined with comparison or paths",Some(json!({"compare":before.is_some(),"paths":a.paths,"holdStill":a.hold_still,"clock":a.clock})),json!({"forbidden":["--compare","--paths","--hold-still","--clock"]})));
            let t0=Instant::now();
            let size=voxel(after,a,fine);
            let (src,reused)=self.source(after,size,a.clip.as_deref())?;
            let build=t0.elapsed().as_secs_f64();
            let mut ra=RenderArgs { views:a.views.clone(), width:a.width,height:a.height,clip:a.clip.clone(),..Default::default() };
            if let Some(frames)=a.show_frames {
                ra.frames=frames;
                let drawing=crate::show::draw_moving_series(&src,&ra,show,"")?;
                let report=json!({"voxel":size,"reusedCreature":reused,
                    "seconds":{"build":build,"total":t0.elapsed().as_secs_f64()},"show":drawing.report});
                return Ok(Drawing{sheet:drawing.sheet,report,series:Some(drawing.files)});
            }
            let drawing=crate::show::draw(&src,&ra,show)?;
            let sheet=crate::show::sheet(&drawing.tiles,false)?;
            let mut report=json!({"voxel":size,"reusedCreature":reused,
                "seconds":{"build":build,"total":t0.elapsed().as_secs_f64()},"show":drawing.report});
            preview_stretch_volumes(&src, &mut report);
            if report.get("stretchVolumes").is_some() { report["seconds"]["total"]=json!(t0.elapsed().as_secs_f64()); }
            return Ok(Drawing { sheet, report, series:None });
        }
        gb_render::picture_size::raster(a.width,a.height,2)?;
        anyhow::ensure!(a.frames>0,gb_core::diagnostic::Diagnostic::error("review.frameCount","try","--frames","zero frames",Some(json!(a.frames)),json!({"minimum":1})));
        let count=if a.clip.is_some()&&a.paths.is_empty(){a.frames}else{1};
        let versions=if before.is_some()&&a.paths.is_empty(){2}else{1};
        let tiles=a.views.len().checked_mul(count).and_then(|n|n.checked_mul(versions))
            .ok_or_else(||anyhow::anyhow!("--frames {} × --views {} exceeds addressable tile count; use fewer views/frames",a.frames,a.views.len()))?;
        let columns=if count==1 {a.views.len()} else {count};
        gb_render::picture_size::sheet(a.width,a.height,tiles,columns,true)?;
        let t0 = Instant::now();
        let size = voxel(after, a, fine);
        let clip = a.clip.as_deref();
        let (new, reused) = self.source(after, size, clip)?;
        // Recolor the clone, never the original cached asset or the diagnostic source.
        let (new, colored) = new.with_preview_colors(a.clay);
        let mut notes = vec![];
        let old = match before {
            None => None,
            Some(b) => match self.source(b, size, clip) {
                Ok((s, _)) => Some((s, clip)),
                // A clip the edit adds has no earlier version to draw.
                Err(e) if clip.is_some() && e.downcast_ref::<EmptyIndependentSurface>().is_none() => { notes.push(format!("before is drawn at rest: {e:#}")); Some((self.source(b, size, None)?.0, None)) }
                Err(e) => return Err(e.context("the version before the edit")),
            },
        };
        // Paths with a scene are in the world, and others in the creature's own frame.
        let mut before_colored = false;
        let old = old.map(|(s, c)| {
            let (s, colored) = s.with_preview_colors(a.clay);
            before_colored = colored;
            (s, c)
        });
        let old = old.filter(|(s, c)| {
            let same = a.paths.is_empty() || c.is_none() || s.has_scene(*c) == new.has_scene(clip);
            if !same { notes.push("before isn't drawn: only one version has a scene, so their paths are in different frames. Leave out --paths to compare them".into()); }
            same
        });
        let build = t0.elapsed().as_secs_f64();
        let ra = RenderArgs { width: a.width, height: a.height, ..Default::default() };
        let n = if clip.is_some() { a.frames.max(1) } else { 1 };
        // A loop ends where it starts. Anything else must show its last pose.
        let once = |s: &Source| clip.is_some_and(|c| !s.loops(c));
        let ends = once(&new) || old.as_ref().is_some_and(|(s, c)| c.is_some() && once(s));
        let at = |i: usize| strip_time(1.0, i, n, ends);
        let mut lasts = json!({});
        if let Some(c) = clip { lasts["after"] = json!(new.duration(c)?); if let Some((s, Some(_))) = &old { lasts["before"] = json!(s.duration(c)?); } }
        if let (false, Some(c), Some(b), Some(x)) = (a.clock, clip, lasts["before"].as_f64(), lasts["after"].as_f64()) {
            if (b - x).abs() > 1e-6 { notes.push(format!("{c} lasts {b:.2}s before and {x:.2}s after; frames match by fraction of the clip, not by time (--clock matches by time)")); }
        }
        let longest = ["before", "after"].iter().filter_map(|k| lasts[*k].as_f64()).fold(0.0, f64::max);
        // When frame `i` of a source is, on its own clip. On a shared clock a
        // shorter action waits in its last pose and a shorter loop comes round again.
        let time = |s: &Source, c: &str, i: usize| -> Result<f64> {
            let d = s.duration(c)?;
            let t = longest * at(i);
            Ok(if !a.clock { d * at(i) } else if t <= d + 1e-9 { t.min(d) } else if s.loops(c) { t % d } else { d })
        };
        // One picture of the whole clip in place of its frames.
        let whole = match clip {
            Some(c) if !a.paths.is_empty() => {
                let of = |s| {
                    let mut poses=Vec::new();
                    poses.try_reserve_exact(n).map_err(|_|anyhow::anyhow!("--frames requested {n} path samples; unavailable sample capacity; use fewer frames"))?;
                    for i in 0..n { poses.push(time(s,c,i)?); }
                    Paths::new(s,c,&a.paths,a.hold_still.as_deref(),poses)
                };
                let was = match &old {
                    Some((s, Some(_))) => of(s).map_err(|e| notes.push(format!("no earlier paths: {e:#}"))).ok(),
                    _ => None,
                };
                if was.is_some() {
                    let tiles=a.views.len().checked_mul(2).ok_or_else(||anyhow::anyhow!("--views {} exceeds addressable tile count; use fewer views",a.views.len()))?;
                    gb_render::picture_size::sheet(a.width,a.height,tiles,a.views.len(),true)?;
                }
                Some((of(&new)?, was))
            }
            _ => None,
        };
        let whole_view = |v: &str| matches!(v, "side" | "front" | "three_quarter" | "top" | "rear" | "bottom");
        let strip_view = |v: &str| whole_view(v) || v == "low_side";
        // Frame only the poses that will actually be in the strips, in both
        // versions. A traveling one-shot may be nowhere near its rest pose.
        // Compute this once, not once per camera. Keep no posed meshes here.
        let clip_bounds = if clip.is_some() && whole.is_none() && a.views.iter().any(|v| strip_view(v)) {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            let mut take = |src: &Source, c: Option<&str>| -> Result<()> {
                // A missing old clip draws the same rest pose in every tile.
                for i in 0..if c.is_some() { n } else { 1 } {
                    let t = c.map(|c| time(src, c, i)).transpose()?.unwrap_or(0.0);
                    let (l, h) = src.frame_bounds(c,t)?;
                    for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); }
                }
                Ok(())
            };
            if let Some((s, c)) = &old { take(s, *c)?; }
            take(&new, clip)?;
            Some((lo, hi))
        } else { None };
        let mut rows: Vec<Vec<(String, Image)>> = vec![];
        let mut changed = serde_json::Map::new();
        for view in &a.views {
            let mut cam = match clip_bounds.filter(|_| strip_view(view)) {
                Some((lo, hi)) => clip_camera(view, lo, hi, a.width as f64 / a.height as f64, a.height),
                None => shared_frame(&new, old.as_ref().map(|o| &o.0), view, a.width, a.height)?,
            };
            if let (Some((now, was)), true) = (&whole, whole_view(view) || (new.has_scene(clip)&&view=="low_side")) {
                let (mut lo, mut hi) = now.bounds()?;
                if let Some(w) = was {
                    let (l, h) = w.bounds()?;
                    for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); }
                }
                cam = gb_render::camera_for(view, lo, hi, None, None, a.width as f64 / a.height as f64);
            }
            let label = |who: &str, when: &str| [who, view, clip.unwrap_or(""), when].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(" ");
            let strip = |src: &Source, clip: Option<&str>, who: &str| -> Result<Vec<(String, Image)>> {
                (0..n).map(|i| {
                    let t = clip.map(|c| time(src, c, i)).transpose()?.unwrap_or(0.0);
                    let when = match clip {
                        // The clock's time, and where that is in the clip when the two differ.
                        Some(_) if a.clock && (longest * at(i) - t).abs() > 1e-6 => format!("{:.2}s (clip at {t:.2}s)", longest * at(i)),
                        Some(_) => format!("{t:.2}s"),
                        None => String::new(),
                    };
                    Ok((if clip.is_some() { label(who, &when) } else { [who, view].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ") }, render_at(src, &cam, clip, t, &ra)?))
                }).collect()
            };
            // What is drawn, and the creature alone, which is what gets compared.
            let (mut pair, mut plain) = (vec![], vec![]);
            let who = if old.is_some() { "after" } else { "" };
            match &whole {
                Some((now, was)) => {
                    let when = if a.clock { format!("0-{longest:.2}s") } else { String::new() };
                    for (p, earlier, who) in was.iter().map(|w| (w, None, "before")).chain([(now, was.as_ref(), who)]) {
                        let (poses, drawn) = p.picture(earlier, &cam, a.width, a.height)?;
                        pair.push(vec![(label(who, &when), drawn)]);
                        plain.push(vec![poses]);
                    }
                }
                None => {
                    if let Some((s, c)) = &old { pair.push(strip(s, *c, "before")?); }
                    pair.push(strip(&new, clip, who)?);
                }
            }
            let shown: Vec<Vec<&Image>> = if plain.is_empty() { pair.iter().map(|r| r.iter().map(|x| &x.1).collect()).collect() } else { plain.iter().map(|r| r.iter().collect()).collect() };
            if let [b, a] = &shown[..] {
                let (mut diff, mut total) = (0usize, 0usize);
                for (x, y) in b.iter().zip(a) { total += x.px.len(); diff += x.px.iter().zip(&y.px).filter(|(p, q)| p != q).count(); }
                changed.insert(view.clone(), json!((1e4 * diff as f64 / total as f64).round() / 1e4));
            }
            // Stills sit side by side, before over after; a clip gets its own rows.
            if (n == 1 || whole.is_some()) && !rows.is_empty() { for (row, more) in rows.iter_mut().zip(pair) { row.extend(more); } } else { rows.extend(pair); }
        }
        let cols = rows[0].len();
        let color_caption = colored || (old.is_some() && before_colored);
        let title = format!("voxel {size}{}{}", if size > voxel(after, &TryArgs { voxel: None, ..a.clone() }, true) { " (coarse)" } else { "" },
            if color_caption { " / coarse color + roughness".to_string() } else { String::new() });
        let sheet = contact_sheet(&rows.into_iter().flatten().collect::<Vec<_>>(), cols, Some(&title))?;
        let mut report = json!({"voxel": size, "reusedCreature": reused, "seconds": {"build": build, "total": t0.elapsed().as_secs_f64()}});
        if color_caption { report["previewColor"] = json!(PREVIEW_COLOR_CAPTION); }
        if old.is_some() { report["changedPixels"] = Value::Object(changed); }
        if clip.is_some() { report["clipSeconds"] = lasts; }
        if let (Some(name), Source::Asset { clips, .. }) = (clip, &new) {
            let told: Vec<&Value> = clips.iter().filter(|c| c.name == name).flat_map(|c| gb_core::json::arr(&c.report["dispatch"], "diagnostics")).filter(|d| d["severity"] == "warning").collect();
            if !told.is_empty() { report["warnings"] = json!(told); }
            // How a chain lies on a curve, and joints turned past their limits, are hard to see.
            let ops = clips.iter().find(|c| c.name == name).map(|c| c.report["ops"].clone()).unwrap_or_default();
            for (k, from) in [("curves", "paths"), ("clamps", "clamps")] {
                if ops[from].as_array().is_some_and(|v| !v.is_empty()) { report[k] = ops[from].clone(); }
            }
        }
        if let Some((now, was)) = &whole {
            report["paths"] = now.report();
            if new.has_scene(clip) {report["pathFrame"]=json!("world, grounded recipe units");}
            if let Some(w) = was { report["pathsBefore"] = w.report(); }
        }
        if !notes.is_empty() { report["notes"] = json!(notes); }
        preview_stretch_volumes(&new, &mut report);
        if report.get("stretchVolumes").is_some() { report["seconds"]["total"]=json!(t0.elapsed().as_secs_f64()); }
        Ok(Drawing { sheet, report, series:None })
    }
}

/// Where a recipe's tries go: beside it, or with its siblings when the
/// recipe is itself a saved try.
pub fn folder(recipe: &Path) -> PathBuf {
    let dir = recipe.parent().unwrap_or(Path::new(""));
    match dir.parent() { Some(up) if gb_core::file_access::is_file(dir.join("try.json")) => up.to_path_buf(), _ => dir.join("tries") }
}

/// Save a try under the next free number, so it can be reopened or branched from.
pub fn save(out: &Path, recipe: &Value, d: &Drawing, extra: Value) -> Result<Value> {
    gb_core::file_access::create_dir_all(out).with_context(|| out.display().to_string())?;
    let last = gb_core::file_access::read_dir(out)?.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<usize>().ok()).max().unwrap_or(0);
    let mut n = last + 1;
    // Creating the folder claims the number, so two tries never share one.
    let dir = loop {
        let dir = out.join(format!("{n:04}"));
        match gb_core::file_access::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| dir.display().to_string()),
        }
    };
    gb_core::file_access::write(dir.join("recipe.json"), crate::jsfmt::pretty(recipe) + "\n")?;
    update(&dir, n, d, extra)
}

fn update(dir: &Path, n: usize, d: &Drawing, extra: Value) -> Result<Value> {
    let mut r = d.report.clone();
    if let Some(series)=&d.series {
        let paths=series.write(dir)?;
        if let Some(paths)=paths.as_object(){for (k,v) in paths{r[k]=v.clone();}}
    }
    r["try"] = json!(n);
    r["sheet"] = json!(dir.join("sheet.png").display().to_string());
    r["recipe"] = json!(dir.join("recipe.json").display().to_string());
    if let Some(o) = extra.as_object() { for (k, v) in o { r[k] = v.clone(); } }
    d.sheet.save(&dir.join("sheet.png"))?;
    gb_core::file_access::write(dir.join("try.json"), crate::jsfmt::pretty(&r) + "\n")?;
    Ok(r)
}

/// Redraw on every save until the process is stopped or `emit` fails, under
/// the version drawn before it when `compare` is set.
pub fn watch(path: &Path, out: &Path, a: &TryArgs, fine_only: bool, compare: bool, emit: &mut dyn FnMut(&Value) -> Result<()>) -> Result<()> {
    a.validate_views()?;
    let mut bench = Bench::default();
    let (mut text, mut before, mut now): (String, Option<Value>, Option<Value>) = (String::new(), None, None);
    let mut pending: Option<(PathBuf, usize, Instant)> = None;
    loop {
        // A save in progress can be missing or half written; the next look sees it whole.
        let next = gb_core::file_access::read_to_string(path).unwrap_or_default();
        if !next.is_empty() && next != text {
            text = next;
            pending = None;
            let drawn = serde_json::from_str::<Value>(&text).map_err(|e| -> anyhow::Error { gb_core::diagnostic::Diagnostic::error("recipe.invalidJson","watch","", "invalid JSON",Some(json!({"line":e.line(),"column":e.column()})),json!({"format":"json"})).into() }).and_then(|v| {
                let fine = fine_only || a.voxel.is_none() && bench.holds(&v, voxel(&v, a, true));
                Ok((bench.draw(now.as_ref().filter(|_| compare), &v, a, fine)?, v, fine))
            });
            match drawn {
                Ok((d, v, fine)) => {
                    let r = save(out, &v, &d, json!({}))?;
                    emit(&r)?;
                    before = now.replace(v);
                    if !fine && a.voxel.is_none() && d.report["normalRetry"].is_null() {
                        let n = r["try"].as_u64().unwrap_or(0) as usize;
                        pending = Some((out.join(format!("{n:04}")), n, Instant::now()));
                    }
                }
                Err(e) => emit(&json!({"error": format!("{e:#}"), "diagnostic":e.downcast_ref::<gb_core::diagnostic::Diagnostic>(), "waiting": "for the next save"}))?,
            }
        }
        // Once saves pause, replace the coarse sheet with normal clay.
        if pending.as_ref().is_some_and(|p| p.2.elapsed().as_millis() > 1000) {
            let (dir, n, _) = pending.take().unwrap();
            match bench.draw(before.as_ref().filter(|_| compare), now.as_ref().unwrap(), a, true) {
                Ok(d) => emit(&update(&dir, n, &d, json!({"replaces": "coarse sheet"}))?)?,
                Err(e) => emit(&json!({"error": format!("{e:#}"), "diagnostic":e.downcast_ref::<gb_core::diagnostic::Diagnostic>(), "waiting": "for the next save"}))?,
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "try" => &[
            ("changedPixels", "Fraction (0..1, rounded to four decimals) of compared pixels differing per view; compares the creature without path lines."),
            ("clipSeconds", "Compared clip lengths in seconds; default comparison uses equal fractions, --clock equal elapsed seconds."),
            ("normalRetry", "A coarse independent surface had no triangles; both versions were retried once at normal resolution. Reports affected surface and coarse/base finest sampled voxel sizes in recipe units."),
            ("pathsBefore", "Previous version's path report: followed point ranges and path length in recipe units, and timing in seconds. Bone markers, not skin samples."),
            ("stretchVolumes", "Estimated stretched skin volume relative to rest at half and full authored shape weight; only stretch shapes used in the selected candidate clip, measured on preview geometry."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
