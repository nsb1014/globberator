//! `try`: draw an edit, alone or under what it replaced, with no checks,
//! textures or detail levels. `Bench` keeps built creatures between draws, so a motion
//! edit does not rebuild one.
use crate::render::{render_at, shared_frame, RenderArgs, Source};
use anyhow::{Context, Result};
use gb_core::{json as j, Recipe};
use gb_render::{contact_sheet, Image};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct TryArgs { pub views: Vec<String>, pub clip: Option<String>, pub frames: usize, pub paths: Vec<String>, pub width: usize, pub height: usize, pub voxel: Option<f64> }
impl Default for TryArgs {
    fn default() -> Self { TryArgs { views: vec!["side".into(), "three_quarter".into()], clip: None, frames: 4, paths: vec![], width: 600, height: 400, voxel: None } }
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

pub struct Drawing { pub sheet: Image, pub report: Value }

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
        Ok((Source::Asset { asset: (*asset).clone(), clips }, reused))
    }

    /// Draw `after`, under `before` when there is one, through one camera per
    /// view and at the same fractions of the clip.
    pub fn draw(&mut self, before: Option<&Value>, after: &Value, a: &TryArgs, fine: bool) -> Result<Drawing> {
        let t0 = Instant::now();
        let size = voxel(after, a, fine);
        let clip = a.clip.as_deref();
        let (new, reused) = self.source(after, size, clip)?;
        let mut notes = vec![];
        let old = match before {
            None => None,
            Some(b) => match self.source(b, size, clip) {
                Ok((s, _)) => Some((s, clip)),
                // A clip the edit adds has no earlier version to draw.
                Err(e) if clip.is_some() => { notes.push(format!("before is drawn at rest: {e:#}")); Some((self.source(b, size, None)?.0, None)) }
                Err(e) => return Err(e.context("the version before the edit")),
            },
        };
        let build = t0.elapsed().as_secs_f64();
        let ra = RenderArgs { width: a.width, height: a.height, ..Default::default() };
        let n = if clip.is_some() { a.frames.max(1) } else { 1 };
        // A loop ends where it starts. Anything else must show its last pose.
        let once = |s: &Source| clip.is_some_and(|c| !s.loops(c));
        let ends = once(&new) || old.as_ref().is_some_and(|(s, c)| c.is_some() && once(s));
        let at = |i: usize| match (ends, n) { (true, 1) => 1.0, (true, _) => i as f64 / (n - 1) as f64, _ => i as f64 / n as f64 };
        if let (Some(c), Some((s, Some(_)))) = (clip, &old) {
            let (b, a) = (s.duration(c)?, new.duration(c)?);
            if (b - a).abs() > 1e-6 { notes.push(format!("{c} lasts {b:.2}s before and {a:.2}s after; frames match by fraction of the clip, not by time")); }
        }
        // One picture of the whole clip in place of its frames.
        let whole = match clip {
            Some(c) if !a.paths.is_empty() => {
                let of = |s: &Source| -> Result<(crate::paths::Paths, Vec<f64>)> { let d = s.duration(c)?; Ok((crate::paths::Paths::new(s, c, &a.paths)?, (0..n).map(|i| d * at(i)).collect())) };
                let was = match &old {
                    Some((s, Some(_))) => of(s).map_err(|e| notes.push(format!("no earlier paths: {e:#}"))).ok(),
                    _ => None,
                };
                Some((of(&new)?, was))
            }
            _ => None,
        };
        let mut rows: Vec<Vec<(String, Image)>> = vec![];
        let mut changed = serde_json::Map::new();
        for view in &a.views {
            let mut cam = shared_frame(&new, old.as_ref().map(|o| &o.0), view, a.width, a.height)?;
            if let (Some((now, was)), Some(c), true) = (&whole, clip, matches!(view.as_str(), "side" | "front" | "three_quarter" | "top" | "rear")) {
                let (mut lo, mut hi) = crate::paths::bounds(&new, c, &now.0, &now.1)?;
                if let (Some(w), Some((s, _))) = (was, &old) {
                    let (l, h) = crate::paths::bounds(s, c, &w.0, &w.1)?;
                    for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); }
                }
                cam = gb_render::camera_for(view, lo, hi, None, None, a.width as f64 / a.height as f64);
            }
            let picture = |src: &Source, (paths, times): &(crate::paths::Paths, Vec<f64>), earlier, who: &str| -> Result<Vec<(String, Image)>> {
                let label = [who, view, clip.unwrap_or("")].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(" ");
                Ok(vec![(label, crate::paths::picture(src, clip.unwrap(), paths, earlier, times, &cam, a.width, a.height)?)])
            };
            let strip = |src: &Source, clip: Option<&str>, who: &str| -> Result<Vec<(String, Image)>> {
                let d = clip.map(|c| src.duration(c)).transpose()?.unwrap_or(0.0);
                (0..n).map(|i| {
                    let t = d * at(i);
                    let label = [who, view, &clip.map(|c| format!("{c} {t:.2}s")).unwrap_or_default()].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(" ");
                    Ok((label, render_at(src, &cam, clip, t, &ra)?))
                }).collect()
            };
            let mut pair = vec![];
            let who = if old.is_some() { "after" } else { "" };
            match &whole {
                Some((now, was)) => {
                    if let (Some((s, _)), Some(w)) = (&old, was) { pair.push(picture(s, w, None, "before")?); }
                    pair.push(picture(&new, now, was.as_ref().map(|w| &w.0), who)?);
                }
                None => {
                    if let Some((s, c)) = &old { pair.push(strip(s, *c, "before")?); }
                    pair.push(strip(&new, clip, who)?);
                }
            }
            if let [b, a] = &pair[..] {
                let (mut diff, mut total) = (0usize, 0usize);
                for (x, y) in b.iter().zip(a) { total += x.1.px.len(); diff += x.1.px.iter().zip(&y.1.px).filter(|(p, q)| p != q).count(); }
                changed.insert(view.clone(), json!((1e4 * diff as f64 / total as f64).round() / 1e4));
            }
            // Stills sit side by side, before over after; a clip gets its own rows.
            if (n == 1 || whole.is_some()) && !rows.is_empty() { for (row, more) in rows.iter_mut().zip(pair) { row.extend(more); } } else { rows.extend(pair); }
        }
        let cols = rows[0].len();
        let title = format!("voxel {size}{}, not checked", if size > voxel(after, &TryArgs { voxel: None, ..a.clone() }, true) { " (coarse)" } else { "" });
        let sheet = contact_sheet(&rows.into_iter().flatten().collect::<Vec<_>>(), cols, Some(&title));
        let mut report = json!({"voxel": size, "reusedCreature": reused, "seconds": {"build": build, "total": t0.elapsed().as_secs_f64()}, "checked": false});
        if before.is_some() { report["changedPixels"] = Value::Object(changed); }
        if let Some((now, _)) = &whole { report["paths"] = now.0.report(); }
        if !notes.is_empty() { report["notes"] = json!(notes); }
        Ok(Drawing { sheet, report })
    }
}

/// Where a recipe's tries go: beside it, or with its siblings when the
/// recipe is itself a saved try.
pub fn folder(recipe: &Path) -> PathBuf {
    let dir = recipe.parent().unwrap_or(Path::new(""));
    match dir.parent() { Some(up) if dir.join("try.json").is_file() => up.to_path_buf(), _ => dir.join("tries") }
}

/// Save a try under the next free number, so it can be reopened or branched from.
pub fn save(out: &Path, recipe: &Value, d: &Drawing, extra: Value) -> Result<Value> {
    std::fs::create_dir_all(out).with_context(|| out.display().to_string())?;
    let last = std::fs::read_dir(out)?.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<usize>().ok()).max().unwrap_or(0);
    let mut n = last + 1;
    // Creating the folder claims the number, so two tries never share one.
    let dir = loop {
        let dir = out.join(format!("{n:04}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| dir.display().to_string()),
        }
    };
    std::fs::write(dir.join("recipe.json"), crate::jsfmt::pretty(recipe) + "\n")?;
    update(&dir, n, d, extra)
}

fn update(dir: &Path, n: usize, d: &Drawing, extra: Value) -> Result<Value> {
    let mut r = d.report.clone();
    r["try"] = json!(n);
    r["sheet"] = json!(dir.join("sheet.png").display().to_string());
    r["recipe"] = json!(dir.join("recipe.json").display().to_string());
    if let Some(o) = extra.as_object() { for (k, v) in o { r[k] = v.clone(); } }
    d.sheet.save(&dir.join("sheet.png"))?;
    std::fs::write(dir.join("try.json"), crate::jsfmt::pretty(&r) + "\n")?;
    Ok(r)
}

/// Redraw on every save until the process is stopped or `emit` fails, under
/// the version drawn before it when `compare` is set.
pub fn watch(path: &Path, out: &Path, a: &TryArgs, fine_only: bool, compare: bool, emit: &mut dyn FnMut(&Value) -> Result<()>) -> Result<()> {
    let mut bench = Bench::default();
    let (mut text, mut before, mut now): (String, Option<Value>, Option<Value>) = (String::new(), None, None);
    let mut pending: Option<(PathBuf, usize, Instant)> = None;
    loop {
        // A save in progress can be missing or half written; the next look sees it whole.
        let next = std::fs::read_to_string(path).unwrap_or_default();
        if !next.is_empty() && next != text {
            text = next;
            pending = None;
            let drawn = serde_json::from_str::<Value>(&text).context("not valid JSON").and_then(|v| {
                let fine = fine_only || a.voxel.is_none() && bench.holds(&v, voxel(&v, a, true));
                Ok((bench.draw(now.as_ref().filter(|_| compare), &v, a, fine)?, v, fine))
            });
            match drawn {
                Ok((d, v, fine)) => {
                    let r = save(out, &v, &d, json!({}))?;
                    emit(&r)?;
                    before = now.replace(v);
                    if !fine && a.voxel.is_none() {
                        let n = r["try"].as_u64().unwrap_or(0) as usize;
                        pending = Some((out.join(format!("{n:04}")), n, Instant::now()));
                    }
                }
                Err(e) => emit(&json!({"error": format!("{e:#}"), "waiting": "for the next save"}))?,
            }
        }
        // Once saves pause, replace the coarse sheet with normal clay.
        if pending.as_ref().is_some_and(|p| p.2.elapsed().as_millis() > 1000) {
            let (dir, n, _) = pending.take().unwrap();
            match bench.draw(before.as_ref().filter(|_| compare), now.as_ref().unwrap(), a, true) {
                Ok(d) => emit(&update(&dir, n, &d, json!({"replaces": "coarse sheet"}))?)?,
                Err(e) => emit(&json!({"error": format!("{e:#}"), "waiting": "for the next save"}))?,
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
