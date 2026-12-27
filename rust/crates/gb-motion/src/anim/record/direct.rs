//! Authored spineless motion, on the actual exported hierarchy, using the
//! same bone tracks, shape blending, root curve and channel writer as axial
//! motion. There is no procedural base or inferred stance.
use super::*;
use gb_rig::Asset;
use crate::anim::bone_tracks::Ways;

pub(crate) struct Direct {
    bones: Vec<BoneTrack>,
    names: Vec<String>,
    shape_names: Vec<String>,
    duration: f64,
    frames: usize,
    looped: bool,
    ground: Ground,
    path: Option<Vec<[f64; 5]>>,
}

impl Direct {
    pub(crate) fn read(asset: &Asset, name: &str, spec: &Value, fps: f64) -> Result<Self> {
        let at = format!("motion.clips.{name}");
        ensure!(underlay(spec, name)? == "rest", "{at}: spineless authored motion requires from: rest");
        let fields = spec.as_object().context("expected a clip object")?;
        for key in fields.keys() {
            ensure!(matches!(key.as_str(), "from" | "length" | "loop" | "ground" | "rootMotion" | "tracks" | "overlay"),
                "{at}.{key}: spineless rest clips accept direct bone and shape tracks and explicit rootMotion; procedural controls and typed ops are not supported yet");
        }
        ensure!(asset.layout.glides.is_empty(), "{at}: spineless rest clips do not yet solve rig.glides; use direct rotation/translation on an ordinary hierarchy");
        ensure!(asset.layout.layers.pieces.is_empty(), "{at}: spineless rest clips do not yet solve rig.layers");
        let names: Vec<_> = asset.bones.iter().map(|b| b.name.clone()).collect();
        let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
        let shape_names: Vec<_> = asset.layout.shapes.iter().map(|s| s.name.clone()).collect();
        let glides = crate::glides::Glides::new(asset);
        let ways = Ways { slides: vec![], glides: &glides };
        let mut bones = vec![];
        for field in ["tracks", "overlay"] {
            let Some(tracks) = spec.get(field) else { continue };
            for (key, v) in tracks.as_object().with_context(|| format!("{at}.{field}: expected an object"))? {
                let path = format!("{at}.{field}.{key}");
                if let Some(bone) = key.strip_prefix("bone:") {
                    ensure!(bone.ends_with(".rotation") || bone.ends_with(".translation"),
                        "{path}: spineless rest clips support bone rotation and translation; slides and glides are not supported yet");
                    bones.push(BoneTrack::parse(bone, v, &names, &parents, field == "overlay", &ways).context(path)?);
                } else if let Some(shape) = key.strip_prefix("shape:") {
                    bones.push(BoneTrack::shape(shape, v, &shape_names, field == "overlay").context(path)?);
                } else { bail!("{path}: spineless rest clips use bone:NAME.rotation, bone:NAME.translation or shape:NAME"); }
            }
        }
        let path = root_path(name, spec)?;
        ensure!(spec.get("tracks").is_some() || spec.get("overlay").is_some() || path.is_some(),
            "{at}: give tracks (an empty object for a still pose), overlay, or rootMotion");
        let last = bones.iter().filter(|b| !b.phase).map(BoneTrack::end_time).fold(0., f64::max)
            .max(path.as_ref().map_or(0., |p| p.last().unwrap()[0]));
        let duration = match spec.get("length") {
            None => last.max(0.1),
            Some(v) => v.as_f64().with_context(|| format!("{at}.length: expected positive seconds"))?,
        };
        ensure!(duration.is_finite() && duration > 0. && (duration as f32).is_finite() && duration as f32 > 0.,
            "{at}.length: expected positive duration that fits glTF numbers");
        let frames = (duration * fps).round().max(2.);
        ensure!((frames+1.) * names.len() as f64 <= 8_000_000., "{at}: more than 8 million bone samples");
        ensure!(duration as f32 / frames as f32 > 0., "{at}: key times are too short to distinguish in glTF");
        if let Some(path) = &path { ensure!((path.last().unwrap()[0] - duration).abs() < 1e-9, "{at}.rootMotion: last key must equal clip length {duration}"); }
        let looped = match spec.get("loop") {
            None => false,
            Some(v) => v.as_bool().with_context(|| format!("{at}.loop: expected true or false"))?,
        };
        for track in &bones { track.validate_timing(duration, looped).context(at.clone())?; }
        let ground = read_ground(name, spec, duration)?;
        Ok(Self { bones, names, shape_names, duration, frames: frames as usize, looped, ground, path })
    }

    pub(crate) fn report(&self, name: &str, fps: f64, default_grounded: bool) -> Value {
        let mut out = json!({"engine":"core","name":name,"grounded": default_grounded,"fps":fps,
            "unused":[],"duration":self.duration,"reason":"authored rest on core hierarchy",
            "base":"rest","underlay":"rest","supportIntent":"explicit","authored":true,
            "loop":self.looped});
        match &self.ground {
            Ground::Always => out["grounded"] = json!(true),
            Ground::Never => out["grounded"] = json!(false),
            Ground::During(spans) => {
                out["grounded"] = json!(true);
                out["groundTimes"] = json!(spans.iter().map(|s| s.map(|t| round_dp(t, 6))).collect::<Vec<_>>());
            }
            Ground::Unsaid => out["groundAssumed"] = json!(true),
        }
        if self.path.is_some() { out["authoredRootMotion"] = json!(true); }
        let continuous:Vec<_> = self.bones.iter().filter_map(BoneTrack::continuous_name).collect();
        if !continuous.is_empty() { out["continuousTracks"] = json!(continuous); }
        out
    }

    pub(crate) fn bake(self,asset:&Asset,recipe:&gb_core::Recipe,name:String,fps:f64,default_grounded:bool) -> Result<Clip> {
        let mut report = self.report(&name, fps, default_grounded);
        let n = self.frames + 1;
        let duration = self.duration;
        let poser = Poser::new(asset);
        let mut quats = vec![vec![QID; poser.len()]; n];
        let mut trans = vec![poser.rest_local.clone(); n];
        let scales = vec![vec![[1.; 3]; poser.len()]; n];
        let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
        for track in &self.bones{track.apply(duration,self.looped,&mut quats,&mut trans,&table,&name)?;}
        let gains: Vec<_> = asset.layout.shapes.iter().map(|s| s.stretch.as_ref().map(|s| gb_rig::stretch::gains(&asset.bones, s)).unwrap_or_default()).collect();
        let pulls: Vec<_> = asset.layout.shapes.iter().map(|s| s.stretch.as_ref().and_then(|s| gb_rig::stretch::pulls(&asset.bones, s).ok()).unwrap_or_default()).collect();
        let shapes = blend_shapes(&name, &self.names, &self.shape_names, &gains, &pulls, &self.bones, duration, self.looped, &mut trans)?;
        if self.looped { quats[self.frames] = quats[0].clone(); trans[self.frames] = trans[0].clone(); }
        // Links use only the exported hierarchy, unlike limb IK/hold/glide/layer solvers.
        crate::links::Links::with_table(asset,&table).apply(&mut quats, &mut trans, &scales);
        let tracks = baked_tracks(&poser, &self.bones, &quats, &trans, &scales, true, !shapes.is_empty());
        let times: Vec<_> = (0..n).map(|i| (i as f64 * duration / self.frames as f64) as f32).collect();
        if let Some(path) = &self.path {
            report["travel"] = json!(sample_root_path(path, duration, self.frames, self.looped, &name)?);
        }
        report["type"] = json!(if self.looped { "locomotion" } else { "action" });
        report["frames"] = json!(n);
        report["speed"] = json!(0.);
        report["events"] = json!([]);
        report["stance"] = json!("unknown (no inferred supports)");
        report["drop"] = json!(0.);
        Ok(Clip { name, duration, times, tracks, report, shapes,
            glides: vec![], before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![] })
    }
}
