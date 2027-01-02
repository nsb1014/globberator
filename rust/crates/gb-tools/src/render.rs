//! Review renders and video, for a recipe or an exported GLB (any LOD).
use rayon::prelude::*;
use anyhow::{anyhow, Result};
use gb_core::{Recipe,diagnostic::Diagnostic};
use gb_motion::Clip;
use gb_render::{camera_for, contact_sheet, render, scene::GlbAsset, video, Image, Options, Scene};
use gb_rig::Asset;
use serde_json::{json, Value};
use std::path::Path;

pub(crate) const PREVIEW_COLOR_CAPTION: &str = "Coarse material color and roughness; fine tiled patterns and relief are not shown.";

/// What to render: a recipe build (asset + clips) or a GLB file.
pub enum Source { Asset { asset: Asset, clips: Vec<Clip>, scenes: crate::environment::Scenes, mpu: f64 }, Glb { glb: GlbAsset, lod: usize, textures: bool, scenes: crate::environment::Scenes } }

impl Source {
    pub fn from_recipe(recipe: &Recipe, voxel: Option<f64>, with_clips: bool) -> Result<Self> {
        Self::from_recipe_selected(recipe, voxel, with_clips, None)
    }
    pub fn from_recipe_selected(recipe: &Recipe, voxel: Option<f64>, with_clips: bool, only: Option<&[String]>) -> Result<Self> {
        let asset = gb_rig::assemble(recipe, &gb_rig::AssembleOptions { voxel, ..Default::default() })?;
        let clips = if with_clips { gb_motion::build_clips(&asset, recipe, only)? } else { vec![] };
        Self::asset_source(asset, clips, recipe)
    }
    pub fn from_glb(path: &Path, lod: usize) -> Result<Self> {
        Ok(Source::Glb{glb:read_glb_asset(path)?,lod,textures:true,scenes:Default::default()})
    }
    pub fn from_bytes(glb: &[u8], lod: usize) -> Result<Self> { Ok(Source::Glb { glb: GlbAsset::load(glb)?, lod, textures: true, scenes:Default::default() }) }
    pub fn asset_source(asset: Asset, clips: Vec<Clip>, recipe:&Recipe)->Result<Self>{
        let scenes=gb_motion::environment::Environment::all(recipe)?;
        let mpu=if scenes.is_empty(){1.}else{gb_game::resolve_scale(&asset,recipe,None)?.meters_per_unit};
        anyhow::ensure!(mpu.is_finite()&&mpu>0.,"scene review needs positive metresPerUnit");
        Ok(Self::Asset{asset,clips,scenes,mpu})
    }
    /// Opt into inexpensive recipe color evaluation; GLB materials and
    /// other callers of Source retain exactly their original rendering.
    pub(crate) fn with_preview_colors(mut self, clay: bool) -> (Self, bool) {
        let colored = if let Self::Asset { asset, .. } = &mut self {
            if !clay && !asset.layout.material.is_empty() {
                let (colors, roughness) = gb_game::material::preview_material(asset);
                asset.colors = colors;
                asset.preview_roughness = Some(roughness);
                true
            } else { false }
        } else { false };
        (self, colored)
    }
    pub fn with_scene_recipe(mut self,recipe:&Recipe)->Result<Self>{
        let Self::Glb{glb,scenes,..}=&mut self else {anyhow::bail!("--scene-recipe needs --glb")};
        *scenes=gb_motion::environment::Environment::all(recipe)?;
        for name in scenes.keys(){
            if let Some(d)=glb.animation_duration(name){
                let declared=recipe.get("motion")["clips"][name]["length"].as_f64().unwrap_or(0.);
                anyhow::ensure!((d-declared).abs()<1e-4,"scene recipe clip {name} length differs from GLB");
                crate::environment::meta(glb,name)?;
            }
        }
        Ok(self)
    }
    pub fn has_scene(&self,clip:Option<&str>)->bool{
        let scenes=match self{Self::Asset{scenes,..}|Self::Glb{scenes,..}=>scenes};
        clip.is_some_and(|c|scenes.contains_key(c))
    }
    fn scenery_count(&self,clip:Option<&str>)->usize {
        let scenes=match self{Self::Asset{scenes,..}|Self::Glb{scenes,..}=>scenes};
        clip.and_then(|c|scenes.get(c)).map_or(0,|e|e.objects.len())
    }
    pub fn frame_bounds(&self,clip:Option<&str>,t:f64)->Result<(gb_core::V3,gb_core::V3)>{
        let mut s=self.scene(clip,t,None)?;
        let count=self.scenery_count(clip);
        if count==0{return Ok(s.bounds());}
        let objects=s.meshes.split_off(s.meshes.len()-count);
        let (lo,hi)=s.bounds();
        let room=0.5*(0..3).map(|k|hi[k]-lo[k]).fold(0.,f64::max);
        let(mut l,mut h)=(lo,hi);
        for o in objects{
            let(a,b)=Scene{meshes:vec![o],joints:vec![]}.bounds();
            if (0..3).all(|k|a[k]<=hi[k]+room&&b[k]>=lo[k]-room){
                for k in 0..3{l[k]=l[k].min(a[k].max(lo[k]-room));h[k]=h[k].max(b[k].min(hi[k]+room));}
            }
        }
        Ok((l,h))
    }
    fn crop_scenery(&self,s:&mut Scene,clip:Option<&str>,cam:&gb_render::Camera){
        let first=s.meshes.len()-self.scenery_count(clip);
        for m in &mut s.meshes[first..]{crate::environment::crop(m,cam);}
    }
    pub(crate) fn render_limitations(&self, result: &mut Value, clips:&[&str]) {
        if let Self::Glb { glb, .. } = self {
            if let Some(notes) = glb.render_limitations_for(clips) { result["previewLimitations"] = json!(notes); }
        }
    }
    pub fn clip_names(&self) -> Vec<String> {
        match self { Source::Asset { clips, .. } => clips.iter().map(|c| c.name.clone()).collect(), Source::Glb { glb, .. } => glb.animation_names() }
    }
    fn clip_error(&self,clip:&str)->Diagnostic {
        Diagnostic::error("render.unknownClip","clip","--clip","Selected clip is unavailable",Some(json!(clip)),json!({"enum":self.clip_names()}))
    }
    pub fn duration(&self, clip: &str) -> Result<f64> {
        match self {
            Source::Asset { clips, .. } => clips.iter().find(|c| c.name == clip).map(|c| c.duration).ok_or_else(|| self.clip_error(clip).into()),
            Source::Glb { glb, .. } => glb.animation_duration(clip).ok_or_else(|| self.clip_error(clip).into()),
        }
    }
    /// Whether a clip ends where it starts. Unmarked GLBs retain loop sampling.
    pub fn loops(&self, clip: &str) -> bool {
        match self {
            Source::Asset { clips, .. } => clips.iter().find(|c| c.name == clip).is_none_or(|c| c.report["loop"] != false),
            Source::Glb { glb, .. } => glb.animation_loops(clip).unwrap_or(true),
        }
    }
    #[cfg(test)]
    fn root_travels(&self, clip: &str, times: &[f64]) -> Result<bool> {
        match self {
            Self::Asset { asset, clips, .. } => {
                let c = clips.iter().find(|c| c.name == clip).ok_or_else(||self.clip_error(clip))?;
                // Recipe rendering applies the authored root path after skinning.
                // Match that exact path, without posing or reading the skin here.
                Ok(times.iter().any(|&t| gb_motion::loose::authored_root_at(c, t)
                    .is_some_and(|(_, shift)| gb_core::len(shift) > 1e-7)
                    || asset.bone_index.get("root").is_some_and(|&i| {
                        let (_, positions) = gb_motion::pose_at(asset, Some(c), t);
                        gb_core::len(gb_core::sub(positions[i], asset.bones[i].rest)) > 1e-7
                    })))
            }
            Self::Glb { glb, .. } => glb.root_travels(clip, times),
        }
    }

    pub fn scene(&self, clip: Option<&str>, t: f64, heat_bone: Option<&str>) -> Result<Scene> {
        match self {
            Source::Asset { asset, clips, scenes, mpu } => {
                let c = match clip { Some(n) => Some(clips.iter().find(|c| c.name == n).ok_or_else(|| self.clip_error(n))?), None => None };
                let mut s=gb_render::from_asset(asset,c,t,heat_bone)?;
                if let Some((c,e))=c.and_then(|c|scenes.get(&c.name).map(|e|(c,e))){
                    let mut f=crate::environment::frame(&c.report,t,c.duration)?;
                    f.1=gb_core::scale(f.1,*mpu);
                    crate::environment::overlay(&mut s,e,t,f,1./mpu);
                }
                Ok(s)
            }
            Source::Glb { glb, lod, textures, scenes } => {
                let mut s=glb.render_scene(*lod,clip,t,*textures)?;
                if let Some((c,e))=clip.and_then(|c|scenes.get(c).map(|e|(c,e))){
                    crate::environment::mpu(glb)?;
                    let m=crate::environment::meta(glb,c)?;
                    let f=crate::environment::frame(m,t,self.duration(c)?)?;
                    crate::environment::overlay(&mut s,e,t,f,1.);
                } Ok(s)
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderArgs { pub views: Vec<String>, pub width: usize, pub height: usize, pub clip: Option<String>, pub frames: usize, pub heat_bone: Option<String>, pub wire: bool, pub preview_colors: bool }
impl Default for RenderArgs {
    fn default() -> Self { RenderArgs { views: ["side", "front", "three_quarter", "top", "head"].map(String::from).to_vec(), width: 1200, height: 800, clip: None, frames: 8, heat_bone: None, wire: false, preview_colors: false } }
}

/// The camera names are shared by try, stills and video; resolve named
/// parts/joints against the actual source only after accepting the spelling.
pub(crate) fn validate_view(view: &str, action: &str) -> Result<()> {
    let named = ["part:", "joint:"].iter().any(|p| view.strip_prefix(*p).is_some_and(|n| !n.is_empty()));
    if !(gb_render::VIEWS.contains(&view) || named) {
        return Err(Diagnostic::error("render.view",action,if action=="video"{"--view"}else{"--views"},"Unknown view",
            Some(json!(view)),json!({"anyOf":[{"enum":gb_render::VIEWS},{"pattern":"^part:.+$"},{"pattern":"^joint:.+$"}]})).into());
    }
    Ok(())
}

impl RenderArgs {
    /// All stills, frames and downsampled sheet dimensions are known before
    /// drawing. In particular downsample(2) needs a nonempty resulting tile.
    pub fn validate_pictures(&self) -> Result<()> {
        use gb_render::picture_size::{raster,sheet};
        raster(self.width,self.height,2)?;
        anyhow::ensure!(!self.views.is_empty(),"--views requested 0 views; supply at least one");
        for view in &self.views { validate_view(view, "render")?; }
        anyhow::ensure!(self.frames>0,"--frames requested 0 frames; supply at least one");
        let count = if self.clip.is_some() {self.frames} else {self.views.len()};
        let columns = count.min(if self.clip.is_some(){4}else{3});
        sheet(self.width/2,self.height/2,count,columns,self.clip.is_some() || self.preview_colors)?;
        self.views.len().checked_mul(if self.clip.is_some(){self.frames.checked_add(1).ok_or_else(||anyhow!("--frames {} exceeds addressable output count; use fewer frames",self.frames))?}else{1})
            .ok_or_else(||anyhow!("--frames {} × --views {} exceeds addressable output count; use fewer views/frames",self.frames,self.views.len()))?;
        Ok(())
    }
}

/// The rest centroid of a part with no bone of its own (a membrane), from
/// the region its vertices carry: `uid`, or its left side `uid_L`. For a row,
/// that of all its pieces on that side.
fn region_centroid(src: &Source, uid: &str) -> Option<gb_core::V3> {
    let Source::Asset { asset, .. } = src else { return None };
    let named = |f: &dyn Fn(&str) -> bool| -> Vec<u32> { (0..asset.regions.len() as u32).filter(|&i| f(&asset.regions[i as usize])).collect() };
    let mut r = named(&|n| n == uid);
    if r.is_empty() { r = named(&|n| n == format!("{uid}_L")); }
    if r.is_empty() { r = pieces(asset, uid); }
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for (v, _) in asset.region.iter().enumerate().filter(|(_, x)| r.contains(x)) {
        for a in 0..3 { sum[a] += asset.positions[3 * v + a] as f64; }
        n += 1.0;
    }
    (n > 0.0).then(|| sum.map(|x| x / n))
}

/// The regions of a row's pieces, `uid_1`, `uid_2` and so on, off the right side.
/// Empty for anything that is not a row.
fn pieces(asset: &gb_rig::Asset, uid: &str) -> Vec<u32> {
    if asset.regions.iter().any(|n| n == uid || n.strip_prefix(uid).is_some_and(|r| r == "_L" || r == "_R")) { return vec![]; }
    let piece = |n: &str| n.strip_prefix(uid).and_then(|r| r.strip_prefix('_')).map(|r| r.strip_suffix("_L").unwrap_or(r)).is_some_and(|r| r.parse::<usize>().is_ok());
    (0..asset.regions.len() as u32).filter(|&i| piece(&asset.regions[i as usize])).collect()
}

/// Fixed framing per view from the rest pose, so frames of a clip line up.
fn frame_for(src: &Source, view: &str, w: usize, h: usize) -> Result<gb_render::Camera> {
    let rest = src.scene(None, 0.0, None)?;
    let (lo, hi) = rest.bounds();
    // Pad for motion (legs swing, head dips).
    let pad = gb_core::scale(gb_core::sub(hi, lo), 0.06);
    // `part:UID`: a close-up of one part (its own bone; a tip is UID_tip),
    // seen from outside the body, a quarter of the body size across.
    if let Some(uid) = view.strip_prefix("part:") {
        let limb_end = rest.joint_names().into_iter().filter(|n| n.starts_with(&format!("{uid}_")) && (n.ends_with("_L") || !n.ends_with("_R"))).last();
        // A row is framed whole, not at one of its joints.
        let row = if let Source::Asset { asset, .. } = src { !pieces(asset, uid).is_empty() } else { false };
        let p = if row { None } else { [uid.to_string(), format!("{uid}_L"), format!("{uid}_tip_L"), format!("{uid}_tip")].iter().cloned().chain(limb_end).find_map(|n| rest.joint(&n)) }
            .or_else(|| region_centroid(src, uid))
            .ok_or_else(|| anyhow!("no part {uid} to frame (use a part or limb uid)"))?;
        let center = gb_core::lerp3(lo, hi, 0.5);
        let mut out = gb_core::norm(gb_core::add(gb_core::norm(gb_core::sub(p, center)), [0.35, 0.3, 0.45]));
        out[1] = out[1].max(0.3); // never from below the ground
        let out = gb_core::norm(out);
        let whole = gb_core::len(gb_core::sub(hi, lo));
        // A row can run the length of the body: stand back until all of it fits.
        if let (true, Source::Asset { asset, .. }) = (row, src) {
            let regions = pieces(asset, uid);
            let (mut a, mut b) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for (v, _) in asset.region.iter().enumerate().filter(|(_, x)| regions.contains(x)) {
                for k in 0..3 { let x = asset.positions[3 * v + k] as f64; a[k] = a[k].min(x); b[k] = b[k].max(x); }
            }
            let target = gb_core::lerp3(a, b, 0.5);
            let d = gb_render::fit_box(a, b, target, out, 30.0, w as f64 / h as f64, 0.92);
            return Ok(gb_render::Camera { eye: gb_core::add(target, gb_core::scale(out, d)), target, fov_deg: 30.0, near: d / 100.0, far: (d * 10.0).max(whole * 3.0) });
        }
        let d = whole * 0.42;
        let eye = gb_core::add(p, gb_core::scale(out, d));
        return Ok(gb_render::Camera { eye, target: p, fov_deg: 30.0, near: d / 100.0, far: d * 10.0 });
    }
    // `joint:BONE`: a close-up of one joint, from the side that sees the most
    // of what it moves (see `joint_camera`); a GLB has no weights to say what
    // that is, so it is seen from outside the body.
    if let Some(bone) = view.strip_prefix("joint:") {
        if let Source::Asset { asset, .. } = src { return joint_camera(asset, bone); }
        let p = rest.joint(bone).ok_or_else(|| anyhow!("no bone {bone} to frame"))?;
        let center = gb_core::lerp3(lo, hi, 0.5);
        let mut out = gb_core::norm(gb_core::add(gb_core::norm(gb_core::sub(p, center)), [0.5, 0.25, 0.3]));
        out[1] = out[1].max(0.2);
        let out = gb_core::norm(out);
        let d = gb_core::len(gb_core::sub(hi, lo)) * 0.55;
        let eye = gb_core::add(p, gb_core::scale(out, d));
        return Ok(gb_render::Camera { eye, target: p, fov_deg: 30.0, near: d / 100.0, far: d * 10.0 });
    }
    Ok(camera_for(view, gb_core::sub(lo, pad), gb_core::add(hi, pad), rest.joint("head"), rest.joint("fore_paw_L"), w as f64 / h as f64))
}

fn frame_at(src:&Source,view:&str,clip:Option<&str>,times:&[f64],w:usize,h:usize)->Result<gb_render::Camera>{
    if !src.has_scene(clip)||view.starts_with("joint:")||view.starts_with("part:"){return frame_for(src,view,w,h);}
    let rest=src.scene(None,0.,None)?;
    let(mut lo,mut hi)=rest.bounds();
    for &t in times{let(l,h)=src.frame_bounds(clip,t)?;for i in 0..3{lo[i]=lo[i].min(l[i]);hi[i]=hi[i].max(h[i]);}}
    Ok(camera_for(view,lo,hi,rest.joint("head"),rest.joint("fore_paw_L"),w as f64/h as f64))
}
/// Low side keeps its low target and direction, but for a clip strip it
/// must stand far enough back to frame the same posed skin as other views.
/// Leave room for the sheet's 22-pixel caption as well: on a small tile a
/// pose can be inside the viewport yet entirely hidden behind its label.
pub(crate) fn clip_camera(view: &str, lo: gb_core::V3, hi: gb_core::V3, aspect: f64, height: usize) -> gb_render::Camera {
    let mut cam = gb_render::camera_for(view, lo, hi, None, None, aspect);
    let fill = (1.0 - 48.0 / height as f64).clamp(0.05, 0.92);
    if matches!(view, "low_side" | "head" | "paw" | "paw_side") || fill < 0.92 {
        let dir = gb_core::norm(gb_core::sub(cam.eye, cam.target));
        let d = gb_render::fit_box(lo, hi, cam.target, dir, cam.fov_deg, aspect, fill);
        cam.eye = gb_core::add(cam.target, gb_core::scale(dir, d));
        cam.near = d / 100.0;
        cam.far = d * 10.0;
    }
    cam
}

/// Keep a named close-up on its joint throughout an ordinary traveling clip.
fn close_clip_camera(src: &Source, view: &str, clip: &str, times: &[f64], a: &RenderArgs) -> Result<Option<gb_render::Camera>> {
    use gb_core::math::*;
    let name = match view { "head" => "head", "paw" | "paw_side" => "fore_paw_L", _ => return Ok(None) };
    let Some(rest) = src.scene(None, 0.0, None)?.joint(name) else { return Ok(None) };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &t in times {
        let Some(p) = src.scene(Some(clip), t, None)?.joint(name) else { return Ok(None) };
        for k in 0..3 { lo[k] = lo[k].min(p[k] - rest[k]); hi[k] = hi[k].max(p[k] - rest[k]); }
    }
    let mut cam = frame_for(src, view, a.width, a.height)?;
    let dir = sub(cam.eye, cam.target);
    let half = (cam.fov_deg.to_radians() / 2.0).tan() * (a.width as f64 / a.height as f64).min(1.0);
    let d = len(dir) + len(sub(hi, lo)) * 0.5 / half;
    cam.target = add(cam.target, lerp3(lo, hi, 0.5));
    cam.eye = add(cam.target, scale(norm(dir), d));
    (cam.near, cam.far) = (d / 100.0, d * 10.0);
    Ok(Some(cam))
}

/// Fit the envelope of the exact sampled poses. In-place motion can
/// extend well beyond rest, and a traveling one-shot need not visit rest.
fn sampled_bounds(src: &Source, clip: &str, times: &[f64]) -> Result<(gb_core::V3, gb_core::V3)> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &t in times {
        let (l,h) = src.frame_bounds(Some(clip), t)?;
        for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); }
    }
    Ok((lo,hi))
}

fn whole_body_view(view: &str) -> bool {
    matches!(view, "side" | "front" | "three_quarter" | "top" | "bottom" | "rear")
}

/// Pose envelopes already fit with a margin in camera_for. Do not pad
/// the whole-body bounds a second time. Keep the named detail cameras.
fn preview_rest_frame(src: &Source, view: &str, w: usize, h: usize) -> Result<gb_render::Camera> {
    if !whole_body_view(view) { return frame_for(src, view, w, h); }
    let rest = src.scene(None,0.0,None)?;
    let (lo,hi) = rest.bounds();
    Ok(camera_for(view,lo,hi,None,None,w as f64/h as f64))
}

/// One camera for two versions of a creature: close-ups follow the new one
/// (or the old one, when an edit removes the part), and whole-body views fit both.
pub fn shared_frame(new: &Source, old: Option<&Source>, view: &str, w: usize, h: usize) -> Result<gb_render::Camera> {
    let Some(old) = old else { return preview_rest_frame(new, view, w, h) };
    if view.starts_with("part:") || view.starts_with("joint:") { return frame_for(new, view, w, h).or_else(|e| frame_for(old, view, w, h).map_err(|_| e)); }
    let (a, b) = (new.scene(None, 0.0, None)?, old.scene(None, 0.0, None)?);
    let ((la, ha), (lb, hb)) = (a.bounds(), b.bounds());
    let (lo, hi): (gb_core::V3, gb_core::V3) = (std::array::from_fn(|i| la[i].min(lb[i])), std::array::from_fn(|i| ha[i].max(hb[i])));
    let pad = if whole_body_view(view) { [0.0;3] } else { gb_core::scale(gb_core::sub(hi, lo), 0.06) };
    Ok(camera_for(view, gb_core::sub(lo, pad), gb_core::add(hi, pad), a.joint("head"), a.joint("fore_paw_L"), w as f64 / h as f64))
}

/// A close-up of one joint. The focus is the skin the joint moves or blends
/// within a reach of the joint (twice the bone it turns, at least its blend
/// zone). Of 26 directions around it, none from below the ground, the camera
/// takes the one that sees the most focus vertices unblocked on the rest
/// mesh (horns, armour or a neighbour in front count against a direction),
/// preferring a view along the bend axis, where the bend reads in the
/// picture plane. It frames the focus, not the body.
pub fn joint_camera(asset: &Asset, bone: &str) -> Result<gb_render::Camera> {
    use gb_core::math::*;
    let b = *asset.bone_index.get(bone).ok_or_else(|| anyhow!("no bone {bone} to frame"))?;
    let (heads, tails, _) = crate::diag::bone_frames(asset);
    let joint = heads[b];
    let mut moved = vec![false; asset.bones.len()];
    for i in 0..asset.bones.len() {
        let mut c = Some(i);
        while let Some(k) = c { if k == b { moved[i] = true; break; } c = asset.bones[k].parent; }
    }
    let n = asset.vertex_count();
    let at = |v: usize| [asset.positions[3 * v] as f64, asset.positions[3 * v + 1] as f64, asset.positions[3 * v + 2] as f64];
    let w: Vec<f64> = (0..n).map(|v| (0..4).filter(|&k| moved[asset.skin_index[4 * v + k] as usize]).map(|k| asset.skin_weight[4 * v + k] as f64).sum()).collect();
    let blended = (0..n).filter(|&v| w[v] > 0.05 && w[v] < 0.95).map(|v| len(sub(at(v), joint))).fold(0.0, f64::max);
    let reach = (2.0 * len(sub(tails[b], heads[b]))).max(blended).max(1e-4);
    let focus: Vec<usize> = (0..n).filter(|&v| w[v] > 0.05 && len(sub(at(v), joint)) <= reach).collect();
    if focus.is_empty() { anyhow::bail!("bone {bone} moves no skin to frame"); }
    // Frame the focus: its centre and the sphere around it.
    let mut target = [0.0; 3];
    for &v in &focus { target = add(target, at(v)); }
    let target = scale(target, 1.0 / focus.len() as f64);
    let radius = focus.iter().map(|&v| len(sub(at(v), target))).fold(0.0, f64::max).max(1e-4);
    let dist = radius / (15f64.to_radians().sin()) * 1.05;
    // The bend axis, as the range-of-motion sweep defines it.
    let mut a = sub(tails[b], heads[b]);
    if dot(a, a) < 1e-12 { if let Some(p) = asset.bones[b].parent { a = sub(heads[b], heads[p]); } }
    let a = if dot(a, a) > 1e-12 { norm(a) } else { [0.0, 1.0, 0.0] };
    let reference = if dot(a, [0.0, 1.0, 0.0]).abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let bend = norm(cross(a, reference));
    let bvh = gb_game::bvh::Bvh::new(&asset.positions, &asset.indices);
    let step = (focus.len() / 600).max(1);
    let sample: Vec<usize> = focus.iter().step_by(step).copied().collect();
    let mut dirs = vec![];
    for x in -1i32..=1 { for y in -1i32..=1 { for z in -1i32..=1 {
        if (x, y, z) == (0, 0, 0) { continue; }
        let d = norm([x as f64, y as f64, z as f64]);
        if d[1] < -0.2 { continue; } // never from below the ground
        dirs.push(d);
    } } }
    let eps = radius * 1e-3;
    let best = dirs.par_iter().map(|&d| {
        let eye = add(target, scale(d, dist));
        let seen = sample.iter().filter(|&&v| {
            let p = at(v);
            let to = sub(eye, p);
            let l = len(to);
            let dir = scale(to, 1.0 / l);
            // The vertex faces the camera and nothing lies between them.
            let nrm = [asset.normals[3 * v] as f64, asset.normals[3 * v + 1] as f64, asset.normals[3 * v + 2] as f64];
            dot(nrm, dir) > 0.0 && bvh.raycast(add(p, scale(dir, eps)), dir, 0.0, l).is_none()
        }).count() as f64 / sample.len() as f64;
        (seen * (0.4 + 0.6 * dot(d, bend).abs()), d)
    }).collect::<Vec<_>>().into_iter().fold((f64::NEG_INFINITY, [0.0, 0.0, 1.0]), |a, b| if b.0 > a.0 + 1e-9 { b } else { a });
    let eye = add(target, scale(best.1, dist));
    Ok(gb_render::Camera { eye, target, fov_deg: 30.0, near: dist / 100.0, far: dist * 10.0 })
}

/// Render with a given camera (for strips that hold one camera across frames).
pub fn render_at(src: &Source, cam: &gb_render::Camera, clip: Option<&str>, t: f64, a: &RenderArgs) -> Result<Image> {
    gb_render::picture_size::raster(a.width,a.height,2)?;
    let mut scene = src.scene(clip, t, a.heat_bone.as_deref())?;
    src.crop_scenery(&mut scene,clip,cam);
    if a.wire { for m in &mut scene.meshes { m.heat = None; } }
    Ok(render(&scene.meshes, cam, &Options { width: a.width, height: a.height, wire: a.wire, ground: !src.has_scene(clip), ..Default::default() }))
}

pub fn render_one(src: &Source, view: &str, clip: Option<&str>, t: f64, a: &RenderArgs) -> Result<Image> {
    gb_render::picture_size::raster(a.width,a.height,2)?;
    let cam = if clip.is_none() { preview_rest_frame(src,view,a.width,a.height)? } else { frame_at(src,view,clip,&[t],a.width,a.height)? };
    render_at(src,&cam,clip,t,a)
}

/// Shared review-strip sampling. Loops omit the duplicate seam; one-shots
/// include both ends (a single one-shot frame is its final pose).
pub(crate) fn strip_time(duration: f64, i: usize, n: usize, ends: bool) -> f64 {
    if ends && i == n - 1 { duration }
    else { duration * i as f64 / (if ends { n - 1 } else { n }) as f64 }
}

/// Inline clip pictures stay below the response byte and edge budgets.
const MAX_CLIP_PREVIEW_PIXELS: usize = 4_000_000;
const MAX_CLIP_PREVIEW_WIDTH: usize = 2400;
const MAX_CLIP_PREVIEW_EDGE: usize = 8192;

#[derive(Debug,Clone,Copy)]
pub(crate) struct ClipPreview {
    pub(crate) width:usize, pub(crate) height:usize, pub(crate) columns:usize, pub(crate) rows_per_view:usize, pub(crate) views:usize,
    header_extra:usize,caption_extra:usize,
    /// A single view's existing strip needs no duplicate composite.
    pub(crate) original_strip:bool,
}

impl ClipPreview {
    pub(crate) fn cell_height(&self)->usize { if self.caption_extra>0{self.height+self.caption_extra}else{self.height.max(44)} }
    fn fits(&self,views:usize)->bool {
        let Some(count)=self.rows_per_view.checked_mul(self.columns).and_then(|n|n.checked_mul(views)) else {return false};
        let Ok((w,h))=gb_render::picture_size::sheet(self.width,self.cell_height(),count,self.columns,true) else {return false};
        let Some(h)=h.checked_add(self.header_extra) else{return false};
        w<=MAX_CLIP_PREVIEW_WIDTH && h<=MAX_CLIP_PREVIEW_EDGE && w.checked_mul(h).is_some_and(|p|p<=MAX_CLIP_PREVIEW_PIXELS)
    }
}

/// Preview frames preserve aspect, use at most 300 pixels on their longest
/// side for several views, and never enlarge the original half-res strip.
/// Wrapped rows stay grouped by view. Only complete views are omitted when
/// the bounded picture cannot contain every requested view at this size.
fn clip_preview(a:&RenderArgs)->ClipPreview {clip_preview_with(a,0,0)}
/// Diagnostic frame sheets reserve a separate caption band above each picture.
pub(crate) fn clip_preview_extra(a:&RenderArgs,header_extra:usize)->ClipPreview {clip_preview_with(a,header_extra,22)}
fn clip_preview_with(a:&RenderArgs,header_extra:usize,caption_extra:usize)->ClipPreview {
    let w=a.width/2; let h=a.height/2;
    let one=a.views.len()==1;
    let columns=a.frames.min(if one{4}else{8});
    let mut plan=ClipPreview{width:w,height:h,columns,rows_per_view:a.frames.div_ceil(columns),views:0,original_strip:false,header_extra,caption_extra};
    if one && h>=44 && plan.fits(1) {plan.views=1;plan.original_strip=true;return plan;}
    let longest=w.max(h);
    let max_side=if one {longest} else {longest.min(300)};
    let base=plan;
    let with_side=|side:usize|ClipPreview{
        width:((w as u128*side as u128/longest as u128) as usize).max(1),
        height:((h as u128*side as u128/longest as u128) as usize).max(1),..base
    };
    plan=with_side(max_side);
    // A custom-size single strip or a very long clip may not fit even one
    // view; reduce the tile dimensions without dropping any sampled frame.
    if !plan.fits(1) {
        let mut lo=1;let mut hi=max_side;
        while lo<hi {let mid=lo+(hi-lo+1)/2;if with_side(mid).fits(1){lo=mid;}else{hi=mid-1;}}
        plan=with_side(lo);
    }
    let mut views=0;
    for n in 1..=a.views.len(){if !plan.fits(n){break;}views=n;}
    plan.views=views;
    plan
}

/// Box-filter the already rendered half-size frame; exact integer factors
/// use the original renderer's downsampler. No new geometry or pose sample.
pub(crate) fn preview_tile(img:Image,plan:ClipPreview)->Image {
    let (w,h)=(plan.width,plan.height);
    let mut tile=if (img.w,img.h)==(w,h) {img}
        else if img.w%w==0 && img.h%h==0 && img.w/w==img.h/h {img.downsample(img.w/w)}
        else {
            let mut out=Image::new(w,h,[0;3]);
            for y in 0..h {for x in 0..w {
                let (x0,x1)=(x*img.w/w,(x+1)*img.w/w);
                let (y0,y1)=(y*img.h/h,(y+1)*img.h/h);
                let mut sum=[0f32;3];
                for yy in y0..y1 {for xx in x0..x1 {
                    let p=img.get(xx,yy);
                    for k in 0..3 {sum[k]+=gb_render::image::srgb_to_lin(p[k]);}
                }}
                out.set(x,y,sum.map(|v|gb_render::image::lin_to_srgb(v/((x1-x0)*(y1-y0)) as f32)));
            }}
            out
        };
    // Very short custom-aspect frames must not disappear below their label.
    if plan.cell_height()>h {
        let mut cell=Image::new(w,plan.cell_height(),[245,244,240]);
        cell.blit(&tile,0,plan.cell_height()-h);
        tile=cell;
    }
    tile
}

/// Render views (rest, or `frames` evenly spaced frames of a clip) to `out`; also a contact sheet.
pub fn render_views(src: &Source, out: &Path, a: &RenderArgs, prefix: &str) -> Result<Value> {
    a.validate_pictures()?;
    gb_core::file_access::create_dir_all(out)?;
    let mut files = vec![];
    let mut tiles = vec![];
    let mut strips = vec![];
    let mut preview_tiles = vec![];
    let preview = a.clip.as_ref().map(|_|clip_preview(a));
    let composite = preview.is_some_and(|p|p.views>0 && !p.original_strip);
    let mut stems = vec![];
    // Reserve the contact sheet first in case a view has the same name.
    if a.clip.is_none() || composite { stems.push(format!("{prefix}contact_sheet")); }
    for view in &a.views {
        if let Some(c) = &a.clip {
            stems.extend((0..a.frames).map(|i| format!("{prefix}{view}_{c}_{i:02}")));
            stems.push(format!("{prefix}{view}_{c}_strip"));
        } else {
            stems.push(format!("{prefix}{view}{}", a.heat_bone.as_ref().map(|b| format!("_{b}")).unwrap_or_default()));
        }
    }
    let mut leaves = crate::portable_name::names(&stems, ".png", 255).into_iter();
    let sheet_leaf = if a.clip.is_none() || composite { leaves.next() } else { None };
    // Once per ordinary clip, independent of view count. Explicit part/joint
    // close-ups retain their existing focus; scene strips keep their own path.
    let moving = if let Some(c) = a.clip.as_deref().filter(|c| !src.has_scene(Some(c))
        && a.views.iter().any(|v| !v.starts_with("part:") && !v.starts_with("joint:"))) {
        let d = src.duration(c)?;
        let times = (0..a.frames).map(|i|strip_time(d,i,a.frames,!src.loops(c))).collect::<Vec<_>>();
        Some((sampled_bounds(src,c,&times)?,times))
    } else { None };
    for view in &a.views {
        match &a.clip {
            None => {
                let img = render_at(src, &preview_rest_frame(src,view,a.width,a.height)?, None, 0.0, a)?;
                let f = out.join(leaves.next().unwrap());
                img.save(&f)?;
                files.push(f.display().to_string());
                tiles.push((view.clone(), img.downsample(2)));
            }
            Some(c) => {
                let d = src.duration(c)?;
                let ends = !src.loops(c);
                let mut strip = vec![];
                let opts = Options {width:a.width,height:a.height,wire:a.wire,ground:!src.has_scene(Some(c)),..Default::default()};
                // Every clip strip retains one camera even when its raster
                // is too large to share a backdrop.
                let scene_cam = if src.has_scene(Some(c)) {
                    let times=(0..a.frames).map(|i|strip_time(d,i,a.frames,ends)).collect::<Vec<_>>();
                    Some(frame_at(src,view,Some(c),&times,a.width,a.height)?)
                } else if let Some(((lo,hi),times)) = moving.as_ref().filter(|_| !view.starts_with("part:") && !view.starts_with("joint:")) {
                    Some(close_clip_camera(src,view,c,times,a)?.unwrap_or_else(|| clip_camera(view,*lo,*hi,a.width as f64/a.height as f64,a.height)))
                } else { None };
                let camera = scene_cam.map_or_else(|| frame_for(src,view,a.width,a.height), Ok)?;
                let fixed = if a.frames > 1 {
                    gb_render::raster::FixedCameraRaster::for_strip(&opts, || Ok(camera))?
                } else { None };
                for i in 0..a.frames {
                    let t = strip_time(d, i, a.frames, ends);
                    let img = if let Some(fixed) = &fixed {
                        let mut scene = src.scene(Some(c),t,a.heat_bone.as_deref())?;
                        src.crop_scenery(&mut scene,Some(c),fixed.camera());
                        if a.wire { for m in &mut scene.meshes { m.heat = None; } }
                        fixed.frame(&scene.meshes,1)
                    } else { render_at(src,&camera,Some(c),t,a)? };
                    let f = out.join(leaves.next().unwrap());
                    img.save(&f)?;
                    files.push(f.display().to_string());
                    strip.push((format!("{c} {:.2}s", t), img.downsample(2)));
                }
                drop(fixed); // release the per-view backdrop before assembling the sheet
                let title = if a.preview_colors { format!("{view} / {c} / coarse color and roughness (no fine tiles or relief)") } else { format!("{view} / {c}") };
                let sheet = contact_sheet(&strip, strip.len().min(4), Some(&title))?;
                let f = out.join(leaves.next().unwrap());
                sheet.save(&f)?;
                drop(sheet);
                let view_index = strips.len();
                strips.push(f.display().to_string());
                files.push(f.display().to_string());
                if let Some(p)=preview.filter(|p|!p.original_strip && view_index<p.views) {
                    preview_tiles.extend(strip.into_iter().enumerate().map(|(i,(_,img))|
                        (format!("{view} {:.2}s", strip_time(d,i,a.frames,ends)),preview_tile(img,p))));
                    // Start each view on a new row, even when its final row is
                    // short. Empty cells carry no time label or artificial pose.
                    let padding=p.rows_per_view*p.columns-a.frames;
                    if view_index+1<p.views {
                        preview_tiles.extend((0..padding).map(|_|(String::new(),Image::new(p.width,p.cell_height(),[245,244,240]))));
                    }
                }
            }
        }
    }
    let mut sheet_file = Value::Null;
    if !tiles.is_empty() {
        let sheet = contact_sheet(&tiles, 3.min(tiles.len()), a.preview_colors.then_some("Coarse color and roughness (no fine tiles or relief)"))?;
        let f = out.join(sheet_leaf.as_ref().unwrap());
        sheet.save(&f)?;
        sheet_file = json!(f.display().to_string());
    }
    if !preview_tiles.is_empty() {
        let title = if a.preview_colors { "Coarse color and roughness (no fine tiles or relief)" } else { a.clip.as_deref().unwrap() };
        let sheet = contact_sheet(&preview_tiles, preview.unwrap().columns, Some(title))?;
        let f = out.join(sheet_leaf.as_ref().unwrap());
        sheet.save(&f)?;
        sheet_file = json!(f.display().to_string());
    } else if preview.is_some_and(|p|p.original_strip) {
        sheet_file = json!(strips[0]);
    }
    let mut result = json!({"files": files, "contactSheet": sheet_file});
    if let Some(p)=preview {
        result["previewOmittedStrips"] = json!(&strips[p.views..]);
        result["previewCoverage"]=json!({"views":&a.views[..p.views],"framesPerView":a.frames,
            "columns":p.columns,"rowsPerView":p.rows_per_view,"frameSize":[p.width,p.height]});
        result["strips"] = json!(strips);
    }
    if a.preview_colors { result["previewColor"] = json!(PREVIEW_COLOR_CAPTION); }
    src.render_limitations(&mut result,&a.clip.as_deref().into_iter().collect::<Vec<_>>());
    Ok(result)
}

// Scene one-shots retain the authored clock, then hold the endpoint. The
// frame plan includes an endpoint sample even when the requested
// duration is not an integer number of frames.
fn scene_video_time(d:f64,fps:f64,i:usize,ends:bool)->f64{
    if ends {(i as f64/fps).min(d)} else {(i as f64/fps)%d}
}

/// Total encoded frames across all clips, including whole-loop rounding.
pub const MAX_VIDEO_FRAMES: usize = 18_000;

/// A cheap lower-bound check before opening a recipe or allocating images.
pub(crate) fn validate_video_request(seconds: f64, fps: f64) -> Result<()> {
    if !(seconds.is_finite() && seconds>=0.0) {
        return Err(Diagnostic::error("video.seconds","video","--seconds","Invalid duration",Some(if seconds.is_finite(){json!(seconds)}else{json!(seconds.to_string())}),json!({"type":"number","minimum":0})).into());
    }
    if !(fps.is_finite() && fps>0.0) {
        return Err(Diagnostic::error("video.fps","video","--fps","Invalid frame rate",Some(if fps.is_finite(){json!(fps)}else{json!(fps.to_string())}),json!({"type":"number","exclusiveMinimum":0})).into());
    }
    let minimum=(seconds*fps).floor();
    if !(minimum.is_finite() && minimum<=MAX_VIDEO_FRAMES as f64) {
        return Err(Diagnostic::error("video.frameBudget","video","--seconds","Requested duration exceeds frame budget",
            Some(json!({"seconds":seconds,"fps":fps,"frames":if minimum.is_finite(){json!(minimum)}else{json!(minimum.to_string())}})),
            json!({"frames":{"maximum":MAX_VIDEO_FRAMES}})).into());
    }
    Ok(())
}

fn add_video_frames(total: usize, n: f64, clip: &str, seconds: f64, fps: f64) -> Result<usize> {
    let requested=total as f64+n;
    if !(n.is_finite() && n>=1.0 && requested<=MAX_VIDEO_FRAMES as f64) {
        return Err(Diagnostic::error("video.frameBudget",clip,"--seconds","Requested clip frames exceed total video budget or are empty",
            Some(json!({"seconds":seconds,"fps":fps,"frames":if requested.is_finite(){json!(requested)}else{json!(requested.to_string())},
                "clipFrames":if n.is_finite(){json!(n)}else{json!(n.to_string())},"priorFrames":total})),
            json!({"frames":{"maximum":MAX_VIDEO_FRAMES},"clipFrames":{"minimum":1}})).into());
    }
    Ok(requested as usize)
}

/// MP4 of clips played back to back, each for at least `seconds` (whole loops), labelled.
pub fn render_video(src: &Source, out: &Path, clips: &[String], view: &str, seconds: f64, fps: f64, w: usize, h: usize, label: bool) -> Result<Value> {
    validate_view(view, "video")?;
    gb_render::picture_size::raster(w,h,2)?;
    anyhow::ensure!(w>=2 && h>=2,"video --size {w}x{h}; minimum 2x2 pixels due to even encoder dimensions");
    validate_video_request(seconds, fps)?;
    anyhow::ensure!(!clips.is_empty(),"--clips requested 0 clips; supply at least one");
    let mut total=0usize;
    let mut plan=Vec::new();
    for c in clips {
        let d=src.duration(c)?;
        anyhow::ensure!(d.is_finite()&&d>0.0,"clip {c} duration {d}; supply a finite positive clip duration");
        let scene_once=src.has_scene(Some(c))&&!src.loops(c);
        let n=if scene_once {(seconds.max(d)*fps).ceil()+1.} else {((seconds/d).ceil().max(1.0)*d*fps).round()};
        total=add_video_frames(total, n, c, seconds, fps)?;
        plan.push((c,d,n as usize));
    }
    let t0=std::time::Instant::now();
    let scene=clips.iter().any(|c|src.has_scene(Some(c)));
    let opts = Options { width:w, height:h, ..Default::default() };
    let cam=frame_for(src,view,w,h)?;
    let mut enc = video::Mp4Writer::new(w, h, fps, out)?;
    // Keep the ordinary path unchanged, including its batching and clock.
    if !scene {
        let film = gb_render::raster::FixedCameraRaster::new(&cam, &opts);
        let batch = film.batch_size();
        let mut jobs = plan.into_iter().flat_map(|(c,d,n)|
            (0..n).map(move |i| (c.as_str(), (i as f64 / fps) % d)));
        loop {
            let chunk: Vec<_> = jobs.by_ref().take(batch).collect();
            if chunk.is_empty() { break; }
            let imgs: Vec<Result<Image>> = chunk.par_iter().map(|&(c, t)| {
                let scene = src.scene(Some(c), t, None)?;
                let mut img = film.frame(&scene.meshes, chunk.len());
                if label { img.fill(0, 0, c.len() * 18 + 16, 34, [255, 255, 255]); img.text(8, 6, c, 3, [30, 30, 30]); }
                Ok(img)
            }).collect();
            for img in imgs { enc.push(&img?)?; }
        }
    } else {
        for (c,d,n) in plan {
            let has=src.has_scene(Some(c));
            let ends=has&&!src.loops(c);
            let time=|i|scene_video_time(d,fps,i,ends);
            // A bounded framing pass, once per scene clip (not per frame).
            let count=n.clamp(1,33);
            let samples=(0..count).map(|i|strip_time(d,i,count,true)).collect::<Vec<_>>();
            let camera=if has {frame_at(src,view,Some(c),&samples,w,h)?} else {cam};
            let film=gb_render::raster::FixedCameraRaster::new(&camera,&Options{ground:!has,..opts.clone()});
            let batch=film.batch_size();
            let mut jobs=(0..n).map(time);
            loop {
                let chunk:Vec<_>=jobs.by_ref().take(batch).collect();
                if chunk.is_empty(){break;}
                let imgs:Vec<Result<Image>>=chunk.par_iter().map(|&t|{
                    let mut scene=src.scene(Some(c),t,None)?;
                    src.crop_scenery(&mut scene,Some(c),&camera);
                    let mut img=film.frame(&scene.meshes,chunk.len());
                    if label { img.fill(0,0,c.len()*18+16,34,[255,255,255]); img.text(8,6,c,3,[30,30,30]); }
                    Ok(img)
                }).collect();
                for img in imgs {enc.push(&img?)?;}
            }
        }
    }
    let nframes = enc.finish()?;
    let secs = nframes as f64 / fps;
    let mut result = json!({"video": out.display().to_string(), "frames": nframes, "seconds": secs, "clips": clips, "renderSeconds": t0.elapsed().as_secs_f64()});
    src.render_limitations(&mut result,&clips.iter().map(String::as_str).collect::<Vec<_>>());
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn video_frame_budget_checked_without_rendering() {
        assert!(super::validate_video_request(600.0, 30.0).is_ok());
        let error = super::validate_video_request(1_000_000.0, 30.0).unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("video.frameBudget","--seconds"));
        assert_eq!(d.received.as_ref().unwrap()["frames"],json!(30_000_000.));
        assert_eq!(d.allowed["frames"]["maximum"],18_000);
        // Whole cycles and the extra frame at a non-looping scene endpoint
        // are already reflected in each planned count; accumulate them exactly.
        assert_eq!(super::add_video_frames(12_000, 6_000.0, "second", 200.0, 30.0).unwrap(), 18_000);
        let error = super::add_video_frames(12_000, 6_001.0, "second", 200.0, 30.0).unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.id.as_str(),d.path.as_str()),("video.frameBudget","second","--seconds"));
        assert_eq!(d.received.as_ref().unwrap()["frames"],json!(18_001.));
        assert_eq!(d.allowed["frames"]["maximum"],18_000);
        assert!(super::add_video_frames(0, f64::INFINITY, "huge", 1.0, 30.0).is_err());
    }

    use super::*;

    #[test]
    fn scene_video_clock_holds_one_shot_end_and_repeats_loops(){
        assert_eq!((0..8).map(|i|scene_video_time(1.,4.,i,true)).collect::<Vec<_>>(),[0.,0.25,0.5,0.75,1.,1.,1.,1.]);
        assert_eq!((0..5).map(|i|scene_video_time(1.,4.,i,true)).collect::<Vec<_>>(),[0.,0.25,0.5,0.75,1.]);
        assert_eq!((0..8).map(|i|scene_video_time(1.,4.,i,false)).collect::<Vec<_>>(),[0.,0.25,0.5,0.75,0.,0.25,0.5,0.75]);
        assert_eq!(scene_video_time(1.,1.,1,true),1.);
    }

    #[test]
    fn strip_samples_include_one_shot_end_and_skip_loop_seam() {
        assert_eq!(strip_time(2.0, 0, 1, true), 2.0);
        assert_eq!(strip_time(2.0, 0, 1, false), 0.0);
        assert_eq!((0..3).map(|i| strip_time(2.0, i, 3, true)).collect::<Vec<_>>(), [0., 1., 2.]);
        assert_eq!((0..4).map(|i| strip_time(2.0, i, 4, false)).collect::<Vec<_>>(), [0., 0.5, 1., 1.5]);
        assert_eq!(strip_time(1.1, 7, 8, true), 1.1);
    }

    #[test]
    fn translated_clip_strips_frame_every_requested_pose_in_all_standard_views() {
        use gb_core::math::*;
        let mut raw = crate::bodies::walker("travel");
        raw.as_object_mut().unwrap().remove("expectations");
        raw["scale"] = json!({"metersPerUnit":1.});
        raw["motion"] = json!({"fps":12,"clips":{
            "lift":{"from":"rest","length":1.,"loop":false,"ground":false,
                "rootMotion":[[0,0,0,0,0],[1,0,1.2,0,0]],"tracks":{}},
            "walk":{"from":"rest","length":1.,"loop":true,"ground":true,
                "rootMotion":[[0,0,0,0,0],[1,0,0,1.2,0]],"tracks":{}},
            "still":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}},
            "bob":{"from":"rest","length":1.,"loop":false,"ground":false,
                "rootMotion":[[0,0,0,0,0],[0.5,0,0.004,0,0],[1,0,0,0,0]],"tracks":{}}
        }});
        let recipe=Recipe::from_value(raw).unwrap();
        let source=Source::from_recipe(&recipe,Some(0.016),true).unwrap();
        let built=crate::pipeline::build_asset(&recipe,&crate::pipeline::BuildOptions {
            voxel:Some(0.016), triangles:vec![3000], texture:64, ao_rays:1,
            ..Default::default()
        }).unwrap();
        let native=Source::from_bytes(&built.glb,0).unwrap();

        // An external rig is not required to call a bone "root". Its animated
        // skin carrier can be below a static scene group. Re-serialize so the
        // actual external scene selection and hierarchy are used by the loader.
        let mut g=gb_gltf::Glb::parse(&built.glb).unwrap();
        g.json["asset"]["generator"]=json!("outside exporter");
        for sc in g.json["scenes"].as_array_mut().unwrap() { sc.as_object_mut().unwrap().remove("extras"); }
        let nodes=g.json["nodes"].as_array_mut().unwrap();
        for n in nodes.iter_mut() {
            n.as_object_mut().unwrap().remove("extras");
            if n["name"]=="root" { n["name"]=json!("travel_carrier"); }
            if matches!(n["name"].as_str(), Some("head" | "fore_paw_L")) {
                n["name"]=json!(format!("foreign_{}", n["name"].as_str().unwrap()));
            }
        }
        let group=nodes.len();
        let si=g.json["scene"].as_u64().unwrap_or(0) as usize;
        let roots=g.json["scenes"][si]["nodes"].clone();
        g.json["nodes"].as_array_mut().unwrap().push(json!({"name":"stationary_group","children":roots}));
        g.json["scenes"][si]["nodes"]=json!([group]);
        let mut js=serde_json::to_vec(&g.json).unwrap(); while js.len()%4!=0 { js.push(b' '); }
        let mut bytes=b"glTF".to_vec();
        for n in [2u32,(28+js.len()+g.bin.len()) as u32,js.len() as u32] { bytes.extend(n.to_le_bytes()); }
        bytes.extend(b"JSON");bytes.extend(js);bytes.extend((g.bin.len() as u32).to_le_bytes());
        bytes.extend(b"BIN\0");bytes.extend(&g.bin);
        let foreign=Source::from_bytes(&bytes,0).unwrap();
        // Also translate the static ancestor rather than the skeleton root.
        // The translated carrier is selected by the actual scene hierarchy.
        let mut parent_animated=g.json.clone();
        let root=parent_animated["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="travel_carrier").unwrap();
        let walk=parent_animated["animations"].as_array_mut().unwrap().iter_mut().find(|a|a["name"]=="walk").unwrap();
        for channel in walk["channels"].as_array_mut().unwrap() {
            if channel["target"]["node"]==root && channel["target"]["path"]=="translation" {
                channel["target"]["node"]=json!(group);
            }
        }
        let mut js=serde_json::to_vec(&parent_animated).unwrap(); while js.len()%4!=0 { js.push(b' '); }
        let mut bytes=b"glTF".to_vec();
        for n in [2u32,(28+js.len()+g.bin.len()) as u32,js.len() as u32] { bytes.extend(n.to_le_bytes()); }
        bytes.extend(b"JSON");bytes.extend(js);bytes.extend((g.bin.len() as u32).to_le_bytes());
        bytes.extend(b"BIN\0");bytes.extend(&g.bin);
        let ancestor=gb_render::scene::GlbAsset::load(&bytes).unwrap();
        assert!(ancestor.root_travels("walk",&[0.,0.5]).unwrap());


        let temp=gb_core::file_access::ScratchDir::new(&gb_core::file_access::temp_dir()).unwrap();
        let views=gb_render::VIEWS.iter().map(|s|s.to_string()).collect::<Vec<_>>();
        for (name,src) in [("recipe",&source),("native",&native),("outside",&foreign)] {
            assert!(!src.root_travels("still",&[0.,0.5,1.]).unwrap(),"{name}");
            let (lo,hi)=sampled_bounds(src,"still",&[0.,0.5,1.]).unwrap();
            let tighter=clip_camera("three_quarter",lo,hi,1.5,800);
            let pad=scale(sub(hi,lo),0.06);
            let padded=clip_camera("three_quarter",sub(lo,pad),add(hi,pad),1.5,800);
            assert!(len(sub(tighter.eye,tighter.target)) < len(sub(padded.eye,padded.target)), "{name}");
            for clip in ["lift","walk","bob"] {
                let views = if clip=="bob" { vec!["head".into(),"paw".into(),"paw_side".into()] } else { views.clone() };
                let a=RenderArgs {width:240,height:160,frames:6,views:views.clone(),clip:Some(clip.into()),..Default::default()};
                let d=src.duration(clip).unwrap();
                let times=(0..a.frames).map(|i|strip_time(d,i,a.frames,!src.loops(clip))).collect::<Vec<_>>();
                assert!(src.root_travels(clip,&times).unwrap(),"{name} {clip}");
                let (lo,hi)=sampled_bounds(src,clip,&times).unwrap();
                let report=render_views(src,temp.path(),&a,&format!("{name}_")).unwrap();
                let files=report["files"].as_array().unwrap();
                assert_eq!(files.len(),views.len()*(a.frames+1));
                for (view,rows) in views.iter().zip(files.chunks(a.frames+1)) {
                    let aspect=a.width as f64/a.height as f64;
                    let joint=match view.as_str() { "head"=>Some("head"),"paw"|"paw_side"=>Some("fore_paw_L"),_=>None };
                    let close=close_clip_camera(src,view,clip,&times,&a).unwrap();
                    assert_eq!(close.is_some(),joint.is_some() && name!="outside","{name} {clip} {view}");
                    let cam=close.unwrap_or_else(||clip_camera(view,lo,hi,aspect,a.height));
                    if close.is_some() && clip=="bob" {
                        let rest=frame_for(src,view,a.width,a.height).unwrap();
                        let d=len(sub(cam.eye,cam.target));
                        assert!(d < len(sub(rest.eye,rest.target))*1.25,"small root bob lost close-up {name} {view}");
                        assert!(dot(norm(sub(cam.eye,cam.target)),norm(sub(rest.eye,rest.target)))>0.99999);
                        let whole=clip_camera(view,lo,hi,aspect,a.height);
                        assert!(d<len(sub(whole.eye,whole.target))*0.7,"{name} {view} became a whole-body view");
                    }
                    let fwd=norm(sub(cam.target,cam.eye));
                    let right=norm(cross(fwd,[0.,1.,0.]));
                    let up=cross(right,fwd);
                    let ty=(cam.fov_deg.to_radians()/2.).tan();
                    for (i,(&t,file)) in times.iter().zip(rows).enumerate() {
                        let inside = |point| {
                            let p=sub(point,cam.eye);let z=dot(p,fwd);
                            assert!(z>cam.near && z<cam.far && dot(p,right).abs()<z*ty*aspect && dot(p,up).abs()<z*ty,
                                "{name} {clip} {view} at {t}: {point:?} outside camera");
                        };
                        if close.is_some() {
                            inside(src.scene(Some(clip),t,None).unwrap().joint(joint.unwrap()).unwrap());
                        } else {
                            let (l,h)=src.frame_bounds(Some(clip),t).unwrap();
                            for k in 0..8 { inside(std::array::from_fn(|j| if k&(1<<j)==0 {l[j]} else {h[j]})); }
                        }
                        let file=file.as_str().unwrap();
                        assert!(Path::new(file).file_name().unwrap().to_str().unwrap().contains(&format!("{view}_{clip}_{i:02}")));
                        assert_eq!(gb_core::file_access::read(file).unwrap(),render_at(src,&cam,Some(clip),t,&a).unwrap().png(),
                            "{name} {clip} {view} at {t}");
                    }
                    assert!(rows[a.frames].as_str().unwrap().ends_with(&format!("{view}_{clip}_strip.png")));
                }
            }
        }
    }

    #[test]
    fn recipe_and_exported_strips_respect_clip_intent() {
        let mut r = crate::ops::new_recipe("sample", "blank").unwrap();
        r["rig"]["constraints"]["chest"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":65});
        r["motion"]["clips"] = json!({
            "end": {"length":1.0,"loop":false,"ground":false,"tracks":{"bone:chest.rotation":[[0,0,0,0],[0.8,0,0,0],[1,65,0,0]]}},
            "cycle": {"length":1.0,"loop":true,"ground":false,"tracks":{"bone:chest.rotation":[[0,0,0,0],[0.5,65,0,0],[1,0,0,0]]}}
        });
        let recipe = Recipe::from_value(r).unwrap();
        let src = Source::from_recipe(&recipe, Some(0.02), true).unwrap();
        let built = crate::pipeline::build_asset(&recipe, &crate::pipeline::BuildOptions {
            voxel:Some(0.02), dense:true, ..Default::default()
        }).unwrap();
        let mut glb = Source::from_bytes(&built.glb, 0).unwrap();
        let out = std::env::temp_dir().join(format!("gb-render-timing-{}", std::process::id()));
        for source in [&src, &glb] {
            assert!(!source.loops("end"));
            assert!(source.loops("cycle"));
            for (clip, n, times) in [("end",1,vec![1.]),("end",3,vec![0.,0.5,1.]),
                ("cycle",1,vec![0.]),("cycle",4,vec![0.,0.25,0.5,0.75])] {
                let a = RenderArgs {width:240,height:160,frames:n,views:vec!["side".into()],clip:Some(clip.into()),..Default::default()};
                let report = render_views(source,&out,&a,"").unwrap();
                let files = report["files"].as_array().unwrap();
                assert_eq!(files.len(), n+1);
                let (lo,hi)=sampled_bounds(source,clip,&times).unwrap();
                let cam=clip_camera("side",lo,hi,1.5,a.height);
                for (f,t) in files.iter().zip(times) {
                    let expected = render_at(source,&cam,Some(clip),t,&a).unwrap();
                    assert_eq!(gb_core::file_access::read(f.as_str().unwrap()).unwrap(),expected.png(),"{clip} at {t}");
                }
                if clip=="end" && n==1 {
                    assert_ne!(gb_core::file_access::read(files[0].as_str().unwrap()).unwrap(),
                        render_at(source,&cam,Some(clip),0.,&a).unwrap().png());
                }
            }
        }
        // Foreign GLBs without explicit boolean intent still use loop timing.
        if let Source::Glb { glb: scene, .. } = &mut glb {
            let mut doc = scene.glb.json.clone();
            for a in doc["animations"].as_array_mut().unwrap() {
                a.as_object_mut().unwrap().remove("extras");
            }
            scene.replace_clip_view(doc);
        }
        assert!(glb.loops("end"));
        assert!(glb.loops("cycle"));
        let a = RenderArgs {width:240,height:160,frames:1,views:vec!["side".into()],clip:Some("end".into()),..Default::default()};
        let report = render_views(&glb,&out,&a,"").unwrap();
        let (lo,hi)=sampled_bounds(&glb,"end",&[0.]).unwrap();
        let cam=clip_camera("side",lo,hi,1.5,a.height);
        assert_eq!(gb_core::file_access::read(report["files"][0].as_str().unwrap()).unwrap(),
            render_at(&glb,&cam,Some("end"),0.,&a).unwrap().png());
        if let Source::Glb { glb: scene, .. } = &mut glb {
            let mut doc = scene.glb.json.clone();
            for a in doc["animations"].as_array_mut().unwrap() {
                a["extras"] = json!({"globberator":{"loop":"false"}});
            }
            scene.replace_clip_view(doc);
        }
        assert!(glb.loops("end"));
        gb_core::file_access::remove_dir_all(out).unwrap();
    }

    #[test]
    fn clip_preview_wraps_full_views_and_bounds_custom_sizes() {
        let mut a=RenderArgs {clip:Some("walk".into()),..Default::default()};
        let p=clip_preview(&a);
        assert_eq!((p.width,p.height,p.columns,p.rows_per_view,p.views),(300,200,8,1,5));
        assert!(p.fits(5)&&!p.original_strip);
        a.frames=24;
        let p=clip_preview(&a);
        assert_eq!((p.width,p.height,p.columns,p.rows_per_view,p.views),(300,200,8,3,2));
        assert!(p.fits(2)&&!p.fits(3));
        a.frames=9;
        let p=clip_preview(&a);
        assert_eq!((p.columns,p.rows_per_view,p.views),(8,2,4));
        a.frames=8;
        a.views.truncate(1);
        let p=clip_preview(&a);
        assert!(p.original_strip);
        assert_eq!((p.width,p.height,p.columns,p.rows_per_view),(600,400,4,2));
        a.frames=24;
        let p=clip_preview(&a);
        assert!(!p.original_strip&&p.views==1&&p.fits(1));
        assert_eq!(p.rows_per_view,6);
        a.frames=1;a.width=8000;a.height=6000;
        let p=clip_preview(&a);
        assert!(!p.original_strip&&p.views==1&&p.fits(1));
        assert!(p.width<=2400);
        a.frames=6;a.width=2800;a.height=80;a.views=vec!["side".into(),"front".into()];
        let p=clip_preview(&a);
        assert_eq!((p.views,p.width,p.height),(2,300,8));
        assert_eq!(p.cell_height(),44);
        assert!(p.fits(2));
    }

    #[test]
    fn checked_picture_plan_allows_high_res_single_still_and_refuses_large_sheet() {
        let mut a=RenderArgs { width:8000,height:6000,views:vec!["side".into()], ..Default::default() };
        assert!(a.validate_pictures().is_ok());
        a.clip=Some("walk".into());
        a.frames=8;
        let e=a.validate_pictures().unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("picture.pixelLimit","--size"));
        assert_eq!(d.received.as_ref().unwrap()["picture"],"contact sheet");
        assert!(d.received.as_ref().unwrap()["pixels"].as_u64().unwrap()>50_331_648);
        assert_eq!(d.allowed["pixels"]["maximum"],50_331_648);
        a.frames=0;assert!(a.validate_pictures().is_err());
        a.frames=1;a.views.clear();assert!(a.validate_pictures().is_err());
    }

    #[test]
    fn clip_strip_above_threshold_matches_individual_stills_at_shared_camera() {
        // The in-place strip uses one posed-envelope camera, even when the
        // raster cannot share a backdrop.
        let mut raw=crate::bodies::walker("strip");
        raw["motion"]["clips"]["swing"]=json!({"from":"rest","length":1.1,"loop":true,"ground":false,
            "tracks":{"bone:fore_upper_L.rotation":[[0,0,0,0],[0.55,18,0,0],[1.1,0,0,0]]}});
        let recipe=Recipe::from_value(raw).unwrap();
        let src=Source::from_recipe_selected(&recipe,None,true,Some(&["swing".into()])).unwrap();
        let a=RenderArgs {width:1025,height:1024,frames:3,views:vec!["side".into()],
            clip:Some("swing".into()),heat_bone:Some("fore_upper_L".into()),..Default::default()};
        let out=std::env::temp_dir().join(format!("gb-clip-strip-{}",std::process::id()));
        let report=render_views(&src,&out,&a,"").unwrap();
        let files=report["files"].as_array().unwrap();
        assert_eq!(files.len(),4);
        let mut tiles=vec![];
        let times=(0..a.frames).map(|i| src.duration("swing").unwrap()*i as f64/3.).collect::<Vec<_>>();
        let (lo,hi)=sampled_bounds(&src,"swing",&times).unwrap();
        let cam=clip_camera("side",lo,hi,a.width as f64/a.height as f64,a.height);
        use gb_core::math::*;
        let fwd=norm(sub(cam.target,cam.eye)); let right=norm(cross(fwd,[0.,1.,0.])); let up=cross(right,fwd);
        let ty=(cam.fov_deg.to_radians()/2.).tan(); let aspect=a.width as f64/a.height as f64;
        for &t in &times {
            let (l,h)=src.frame_bounds(Some("swing"),t).unwrap();
            for k in 0..8 { let p=sub(std::array::from_fn(|j| if k&(1<<j)==0 {l[j]} else {h[j]}),cam.eye);let z=dot(p,fwd);
                assert!(z>cam.near && z<cam.far && dot(p,right).abs()<z*ty*aspect && dot(p,up).abs()<z*ty,"in-place pose at {t} outside camera"); }
        }
        for (i,f) in files[..3].iter().enumerate() {
            let t=times[i];
            let img=render_at(&src,&cam,Some("swing"),t,&a).unwrap();
            assert_eq!(gb_core::file_access::read(f.as_str().unwrap()).unwrap(),img.png());
            tiles.push((format!("swing {t:.2}s"),img.downsample(2)));
        }
        let want=contact_sheet(&tiles,3,Some("side / swing")).unwrap();
        assert_eq!(gb_core::file_access::read(files[3].as_str().unwrap()).unwrap(),want.png());
        assert_eq!(report["strips"][0], files[3]);
        assert_eq!(report["previewOmittedStrips"],json!([]));
        assert_eq!(report["contactSheet"],report["strips"][0]);
        assert_eq!(report["previewCoverage"]["views"],json!(["side"]));
        gb_core::file_access::remove_dir_all(out).unwrap();
    }

    #[test]
    fn a_long_row_fits_its_own_view_and_one_piece_still_gets_a_close_up() {
        let mut r = crate::ops::new_recipe("long", "blank").unwrap();
        let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
        let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
        r["clay"]["voxel"] = json!(0.02);
        r["parts"] = json!([{"uid": "fin", "part": "prims", "orient": "surface", "mount": {"bind": bind(0.0), "theta": 90},
            "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.05}]}, "row": {"count": 9, "to": {"mount": {"bind": bind(1.0)}}}}]);
        let src = Source::from_recipe(&Recipe::from_value(r).unwrap(), None, false).unwrap();
        let Source::Asset { asset, .. } = &src else { unreachable!() };
        // The largest distance from the middle of the frame, where 1 is its edge.
        let reach = |view: &str, piece: &str, w: usize, h: usize| {
            let cam = frame_for(&src, view, w, h).unwrap();
            let fwd = gb_core::norm(gb_core::sub(cam.target, cam.eye));
            let right = gb_core::norm(gb_core::cross(fwd, [0.0, 1.0, 0.0]));
            let up = gb_core::cross(right, fwd);
            let t = (cam.fov_deg.to_radians() / 2.0).tan();
            let i = asset.regions.iter().position(|n| n == piece).unwrap() as u32;
            asset.region.iter().enumerate().filter(|(_, x)| **x == i).map(|(v, _)| {
                let d = gb_core::sub([0, 1, 2].map(|k| asset.positions[3 * v + k] as f64), cam.eye);
                let z = gb_core::dot(d, fwd);
                (gb_core::dot(d, right).abs() / (z * t * w as f64 / h as f64)).max(gb_core::dot(d, up).abs() / (z * t))
            }).fold(0.0, f64::max)
        };
        for (w, h) in [(1200, 800), (400, 900)] {
            let (first, last) = (reach("part:fin", "fin_1", w, h), reach("part:fin", "fin_9", w, h));
            assert!(first < 1.0 && last < 1.0 && first.max(last) > 0.4, "{w}x{h}: {first} {last}");
        }
        assert!(reach("part:fin_4", "fin_4", 1200, 800) < 1.0 && reach("part:fin_4", "fin_9", 1200, 800) > 1.0);
    }
}

/// Central file-aware entry for native scene consumers. Byte-only callers can
/// continue to load a freshly built in-memory export without inventing a path.
pub fn read_glb_asset(path:&Path)->Result<GlbAsset>{
    let bytes=gb_core::asset_io::read(path, gb_core::asset_io::GLB_BYTES).map_err(|e|anyhow!("{}: {e}",path.display()))?;
    GlbAsset::load(&bytes).map(|g|g.with_source(path)).map_err(|e|anyhow!("{}: {e:#}",path.display()))
}
