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
    ops: Option<(AnimRig, super::super::ops::Compiled)>,
}

impl Direct {
    pub(crate) fn read(asset: &Asset, recipe: &gb_core::Recipe, name: &str, spec: &Value, fps: f64) -> Result<Self> {
        let at = format!("motion.clips.{name}");
        ensure!(underlay(spec, name)? == "rest", "{at}: spineless authored motion requires from: rest");
        let fields = spec.as_object().context("expected a clip object")?;
        for key in fields.keys() {
            ensure!(matches!(key.as_str(), "from" | "length" | "loop" | "ground" | "rootMotion" | "tracks" | "ops" | "scene"),
                "{at}.{key}: spineless rest clips accept direct bone and shape tracks, explicit rootMotion and supported typed ops; other controls are not supported yet");
        }
        ensure!(asset.layout.glides.is_empty(), "{at}: spineless rest clips do not yet solve rig.glides; use direct rotation/translation on an ordinary hierarchy");
        ensure!(asset.layout.layers.pieces.is_empty(), "{at}: spineless rest clips do not yet solve rig.layers");
        ensure!(spec.get("scene").is_none() || spec.get("ops").is_some(), "{at}.scene: use scene only with typed ops");
        let names: Vec<_> = asset.bones.iter().map(|b| b.name.clone()).collect();
        let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
        let shape_names: Vec<_> = asset.layout.shapes.iter().map(|s| s.name.clone()).collect();
        let glides = crate::glides::Glides::new(asset);
        let ways = Ways { slides: vec![], glides: &glides };
        let mut bones = vec![];
        for field in ["tracks"] {
            let Some(tracks) = spec.get(field) else { continue };
            for (key, v) in tracks.as_object().with_context(|| format!("{at}.{field}: expected an object"))? {
                let path = format!("{at}.{field}.{key}");
                if let Some(bone) = key.strip_prefix("bone:") {
                    ensure!(bone.ends_with(".rotation") || bone.ends_with(".translation"),
                        "{path}: spineless rest clips support bone rotation and translation; slides and glides are not supported yet");
                    bones.push(BoneTrack::parse(bone, v, &names, &parents, field == "overlay", &ways,&format!("/motion/clips/{}/{field}/{}",pointer(name),pointer(key))).context(path)?);
                } else if let Some(shape) = key.strip_prefix("shape:") {
                    bones.push(BoneTrack::shape(shape, v, &shape_names, field == "overlay",&format!("/motion/clips/{}/{field}/{}",pointer(name),pointer(key))).context(path)?);
                } else { bail!(Diagnostic::error("motion.spinelessTrack",name,format!("/motion/clips/{}/{field}/{}",pointer(name),pointer(key)),"unsupported spineless track",Some(json!(key)),json!({"type":"string","pattern":"^(bone:.+\\.(rotation|translation)|shape:.+)$"}))); }
            }
        }
        let path = root_path(name, spec)?;
        ensure!(spec.get("tracks").is_some() || path.is_some() || spec.get("ops").is_some(),
            "{at}: give tracks (an empty object for a still pose), ops or rootMotion");
        let last = bones.iter().filter(|b| !b.phase).map(BoneTrack::end_time).fold(0., f64::max)
            .max(path.as_ref().map_or(0., |p| p.last().unwrap()[0])).max(ops_end(spec));
        let duration = match spec.get("length") {
            None => last.max(0.1),
            Some(v) => v.as_f64().with_context(|| format!("{at}.length: expected positive seconds"))?,
        };
        ensure!(duration.is_finite() && duration > 0. && (duration as f32).is_finite() && duration as f32 > 0.,
            "{at}.length: expected positive duration that fits glTF numbers");
        let frames = (duration * fps).round().max(2.);
        ensure!((frames+1.) * names.len() as f64 <= 8_000_000., Diagnostic::error("motion.boneSampleLimit",name,format!("/motion/clips/{}/length",pointer(name)),"bone sample budget exceeded",Some(json!((frames+1.)*names.len() as f64)),json!({"type":"number","maximum":8000000})));
        ensure!(duration as f32 / frames as f32 > 0., "{at}: key times are too short to distinguish in glTF");
        if let Some(path) = &path { root_end(name,path,duration)?; }
        let looped = match spec.get("loop") {
            None => false,
            Some(v) => v.as_bool().with_context(|| format!("{at}.loop: expected true or false"))?,
        };
        for track in &bones { track.validate_timing(duration, looped).context(at.clone())?; }
        let ground = read_ground(name, spec, duration)?;
        let ops = if let Some(rows) = spec.get("ops") {
            let rows = rows.as_array().with_context(|| format!("{at}.ops: expected an array"))?;
            for (i, op) in rows.iter().enumerate() {
                ensure!(matches!(j::s(op,"op"),Some("hold"|"plant"|"release")),Diagnostic::error("motion.spinelessOp",name,format!("/motion/clips/{}/ops/{i}/op",pointer(name)),"unsupported spineless op",op.get("op").cloned(),json!({"enum":["hold","plant","release"]})));
            }
            let table = gb_rig::joint_limits::JointTable::new(asset, recipe)?;
            let rig = AnimRig::authored_context(asset, recipe, table)?;
            for (i, op) in rows.iter().enumerate().filter(|(_, o)| matches!(j::s(o, "op"), Some("plant" | "release"))) {
                let key = j::s(op, "limb").unwrap_or("");
                ensure!(rig.limbs.iter().any(|l| l.key == key && l.role == "leg" && l.contacts.is_some()),
                    Diagnostic::error("motion.spinelessSupport",name,format!("/motion/clips/{}/ops/{i}/limb",pointer(name)),"not a declared ground support",op.get("limb").cloned(),json!({"enum":rig.limbs.iter().filter(|l|l.role=="leg"&&l.contacts.is_some()).map(|l|&l.key).collect::<Vec<_>>() })));
            }
            super::super::ops::compile_checked(&rig, &parents, name, spec, false, duration, looped)?.map(|ops| (rig, ops))
        } else { None };
        let sliding = looped && ops.as_ref().is_some_and(|(_, c)| c.ops.iter().any(|o| o.hold.as_ref().is_some_and(|h| h.at.as_ref().is_some_and(|w| w.slides()))));
        let frames = if sliding { frames.max(MIN_CYCLE_KEYS as f64) } else { frames };
        ensure!((frames+1.) * names.len() as f64 <= 8_000_000., Diagnostic::error("motion.boneSampleLimit",name,format!("/motion/clips/{}/length",pointer(name)),"bone sample budget exceeded",Some(json!((frames+1.)*names.len() as f64)),json!({"type":"number","maximum":8000000})));
        ensure!(duration as f32 / frames as f32 > 0., "{at}: key times are too short to distinguish in glTF");
        Ok(Self { bones, names, shape_names, duration, frames: frames as usize, looped, ground, path, ops })
    }

    pub(crate) fn key_count(&self)->u64 { self.frames as u64+1 }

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
            Ground::Unsaid => out["groundIntent"] = json!("unspecified"),
        }
        if self.path.is_some() { out["authoredRootMotion"] = json!(true); }
        if let Some((_, ops)) = &self.ops { out["ops"] = ops.report.clone(); }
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
        if let Some((_, ops)) = &self.ops { ops.apply_checked(duration, &mut quats, &table, &name)?; }
        let gains: Vec<_> = asset.layout.shapes.iter().map(|s| s.stretch.as_ref().map(|s| gb_rig::stretch::gains(&asset.bones, s)).unwrap_or_default()).collect();
        let (pulls,thickness)=super::super::rig::stretch_channels(asset)?;
        let shapes = blend_shapes(&name, &self.names, &self.shape_names, &gains, &pulls, &thickness, &self.bones, duration, self.looped, &mut trans)?;
        if self.looped { quats[self.frames] = quats[0].clone(); trans[self.frames] = trans[0].clone(); }
        // The no-ops path keeps the exact existing direct link solve.
        if self.ops.is_none() {
            crate::links::Links::with_table(asset,&table).apply(&mut quats, &mut trans, &scales);
        }
        let mut events = vec![];
        if let Some((rig, mut ops)) = self.ops {
            let parents = &poser.parent;
            let travel = self.path.as_ref().map(|p| sample_root_path(p, duration, self.frames, self.looped, &name)).transpose()?;
            if let Some(travel) = &travel {
                for (f, row) in travel.iter().enumerate() {
                    quats[f][0] = quat_axis_angle([0., 1., 0.], row[3].to_radians());
                    trans[f][0] = [row[0], row[1], row[2]];
                }
            }
            // Same order as axial: links, holds, links, measure. The baked
            // root is used for world targets but is exported only via travel.
            rig.links.apply(&mut quats, &mut trans, &scales);
            for op in &ops.ops {
                if let Some(h) = &op.hold {
                    ensure!(h.skin.is_none() || rig.skin.is_some(),
                        "motion.clips.{name}.ops: hold {:?} needs a finished skin", op.id);
                }
            }
            if self.looped {
                super::super::hold::prepare_loop_paths(&mut ops, &rig, sub(trans[self.frames][0], trans[0][0]));
            }
            let felt = rig.felt.get(&name).map_or(&[][..], |f| f);
            let solved = super::super::hold::apply(&rig, parents, &ops, duration, self.looped, &mut quats, &mut trans, &scales, &shapes, felt,&name)
                .with_context(|| format!("clip {name}"))?;
            rig.links.apply(&mut quats, &mut trans, &scales);
            let holds = super::super::hold::report(&rig, parents, &ops, &solved, duration, self.looped, &quats, &trans, &scales, &shapes, felt);
            if !holds.is_empty() { report["holds"] = json!(holds); }

            let supports: Vec<_> = rig.limbs.iter().filter(|l| l.role == "leg" && l.contacts.is_some()).collect();
            let keys: Vec<_> = supports.iter().map(|l| l.key.clone()).collect();
            let lengths: Vec<_> = supports.iter().map(|l| l.length).collect();
            let mut points = vec![vec![[0.; 3]; supports.len()]; n];
            let mut heights = vec![vec![0.; supports.len()]; n];
            let mut stance = vec![vec![false; supports.len()]; n];
            for f in 0..n {
                let pose = super::super::hold::Pose { q: &quats[f], t: &trans[f], s: &scales[f] };
                for (i, l) in supports.iter().enumerate() {
                    let end = *l.bones.last().unwrap();
                    let w = super::super::hold::point(&pose.world(parents, end), l.sole_local);
                    points[f][i] = w;
                    heights[f][i] = w[1];
                    stance[f][i] = w[1].abs() < 0.01 * lengths[i];
                }
            }
            let typed = check_typed_contacts(&name, &ops, &keys, &lengths, &stance, &heights, &points, self.frames, duration, self.looped, travel.as_ref().map(|t| t[self.frames]))?;
            events.extend(ops.events.iter().filter(|e| {
                typed.iter().any(|c| c["type"] == "plant" && c["limb"] == e["foot"])
                    && typed.iter().any(|c| c["op"] == e["source"])
            }).cloned());
            events.sort_by(|a,b| a["time"].as_f64().partial_cmp(&b["time"].as_f64()).unwrap().then_with(|| a["foot"].as_str().cmp(&b["foot"].as_str())));
            if !typed.is_empty() { report["typedContacts"] = json!(typed); }
            report["stance"] = json!("explicit plant/release only");
        }
        let tracks = baked_tracks(&poser, &self.bones, &quats, &trans, &scales, !shapes.is_empty());
        let times: Vec<_> = (0..n).map(|i| (i as f64 * duration / self.frames as f64) as f32).collect();
        if let Some(path) = &self.path {
            report["travel"] = json!(sample_root_path(path, duration, self.frames, self.looped, &name)?);
        }
        report["type"] = json!(if self.looped { "locomotion" } else { "action" });
        report["frames"] = json!(n);
        report["speed"] = json!(0.);
        report["events"] = json!(events);
        if report.get("stance").is_none() { report["stance"] = json!("unknown (no inferred supports)"); }
        report["drop"] = json!(0.);
        Ok(Clip { name, duration, times, tracks, report, shapes,
            glides: vec![], before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![] })
    }
}
