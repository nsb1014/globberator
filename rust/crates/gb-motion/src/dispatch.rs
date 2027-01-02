//! Plan the same clip selection used by the recorder, without sampling frames.
use crate::anim::{record, AnimRig, Animator};
use anyhow::{bail, ensure, Context, Result};
use gb_core::{diagnostic::Diagnostic,json as j, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

pub struct Selection {
    pub name: String,
    pub custom: Option<Value>,
    /// Another clip played over again instead of one of its own.
    pub copy: Option<crate::reuse::Copy>,
    pub blend: Option<crate::graded::Blend>,
    pub report: Value,
    pub(crate) footprint: crate::budget::Footprint,
}

fn pointer(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

struct Inputs<'a> {
    prefix: String,
    spec: &'a Value,
    read: serde_json::Map<String, Value>,
}
impl Inputs<'_> {
    fn take(&mut self, fields: &[&str]) {
        for &key in fields {
            if let Some(value) = self.spec.get(key) {
                self.read.insert(key.to_owned(), value.clone());
            }
        }
    }
    fn unused(&self) -> Vec<String> {
        let mut paths = vec![];
        if let Some(fields) = self.spec.as_object() {
            for (key, _) in fields {
                let path = format!("{}/{}", self.prefix, pointer(key));
                if !self.read.contains_key(key) {
                    paths.push(path);
                }
            }
        } else if !self.spec.is_null() {
            paths.push(self.prefix.clone());
        }
        paths.sort();
        paths
    }
}

/// The recipe grammar is checked even in non-strict previews, including
/// declarations not selected this time. No route may turn a name into motion.
pub(crate) fn validate_spec(name: &str, raw: &Value) -> Result<()> {
    let at = format!("motion.clips.{name}");
    let fields = raw.as_object().with_context(|| format!("motion.unavailable: {at} expected an authored clip object"))?;
    if fields.contains_key("supportSchedule") { return Err(gb_core::diagnostic::removed_support_schedule(name,raw.get("supportSchedule").cloned()).into()); }
    for key in ["style","overlay","wholeBody","walkSpeed","trunkFlexibility"] {
        if let Some(value)=fields.get(key) {
            let suffix=if key=="style" { value.as_object().and_then(|o|o.iter().next()).map(|(k,_)|k.as_str()) } else { None };
            let path=format!("/motion/clips/{}/{}{}",pointer(name),key,suffix.map_or_else(String::new,|k|format!("/{}",pointer(k))));
            let dotted=format!("{at}.{key}{}",suffix.map_or_else(String::new,|k|format!(".{k}")));
            return Err(gb_core::diagnostic::removed_gait_control(name,&path,&dotted,Some(suffix.map_or(value,|k|&value[k]).clone())).into());
        }
    }
    for key in ["base","gait","finWave","type","tail","period","stride","duty","lift","drop","legs","offsets","bob","roll","yaw","headNod","pitch","flex",
        "duration","dips","lower","trunkPitch","chestPitch","headPitch","sniffAmp","sniffRate","noseHeight","maxNeck","breath","sway","look"] {
        if let Some(value)=fields.get(key) { return Err(Diagnostic::error("motion.legacyControls",name,format!("/motion/clips/{}/{}",pointer(name),pointer(key)),"retired clip control",Some(value.clone()),json!({"not":{}})).into()); }
    }
    if let Some(from) = fields.get("from") {
        if from!="rest" { return Err(Diagnostic::error("motion.from",name,format!("/motion/clips/{}/from",pointer(name)),"only rest is supported",Some(from.clone()),json!({"const":"rest"})).into()); }
    }
    if raw.get("blend").is_some() { return Ok(()); }
    ensure!(raw.get("weight").is_none() && raw.get("phasePairs").is_none(),"{at}: weight and phasePairs belong to a blend declaration");
    if raw.get("copy").is_some() {
        crate::reuse::Copy::read(name, raw)?;
        return Ok(());
    }
    ensure!(crate::capability::authored(raw), "motion.unavailable: {at} has no authored motion; supported declaration fields: tracks, ops, copy, blend, drift, rootMotion");
    if let Some(length)=raw.get("length") { ensure!(length.as_f64().is_some_and(|x|x.is_finite()&&x>0.), "{at}.length: expected positive seconds"); }
    if let Some(looped)=raw.get("loop") { ensure!(looped.is_boolean(), "{at}.loop: expected true or false"); }
    if let Some(tracks)=raw.get("tracks") { ensure!(tracks.is_object(),Diagnostic::error("motion.tracksType",name,format!("/motion/clips/{}/tracks",pointer(name)),"expected an object",Some(tracks.clone()),json!({"type":"object"}))); }
    Ok(())
}

/// An explicit command selection overrides the recipe. Otherwise export the
/// include list, or just the clip names the recipe actually declares. A rig
/// with no selected or declared clips exports without animations.
pub fn selected_names(recipe: &Recipe, only: Option<&[String]>) -> Result<Vec<String>> {
    let motion = recipe.get("motion");
    ensure!(motion["clips"].is_null() || motion["clips"].is_object(), "motion.clips: expected an object of declared clips");
    for key in ["locomotion", "bell", "gait"] {
        if let Some(value)=motion.get(key) { return Err(Diagnostic::error("motion.legacyControls","motion",format!("/motion/{}",pointer(key)),"retired motion control",Some(value.clone()),json!({"not":{}})).into()); }
    }
    for (name,raw) in motion["clips"].as_object().into_iter().flatten() {
        if raw.get("supportSchedule").is_some() { return Err(gb_core::diagnostic::removed_support_schedule(name,raw.get("supportSchedule").cloned()).into()); }
    }
    for key in ["style","wholeBody","walkSpeed"] {
        if let Some(value)=motion.get(key) {
            let suffix=if key=="style" {value.as_object().and_then(|o|o.iter().next()).map(|(k,_)|k.as_str())}else{None};
            let path=format!("/motion/{key}{}",suffix.map_or_else(String::new,|k|format!("/{}",pointer(k))));
            let dotted=format!("motion.{key}{}",suffix.map_or_else(String::new,|k|format!(".{k}")));
            return Err(gb_core::diagnostic::removed_gait_control("motion",&path,&dotted,Some(suffix.map_or(value,|k|&value[k]).clone())).into());
        }
    }
    crate::environment::Environment::all(recipe)?;
    for (name, raw) in motion["clips"].as_object().into_iter().flatten() {
        validate_spec(name, raw)?;
        if raw.get("blend").is_some() { crate::graded::Blend::read(recipe,name,raw)?; }
        crate::reuse::check_chain(recipe, name)?;
    }
    let names:Vec<String>=if let Some(names)=only {names.to_vec()}
    else if let Some(names)=motion.get("include") {
        serde_json::from_value(names.clone()).context("motion.include: expected an array of clip names")?
    } else { motion["clips"].as_object().into_iter().flatten().map(|(name,_)|name.clone()).collect() };
    for name in &names {
        if motion["clips"].get(name).is_none() {
            return Err(gb_core::diagnostic::Diagnostic::error("motion.unavailable",name.as_str(),format!("/motion/clips/{}",pointer(name)),format!("no declared clip {name:?}"),Some(json!(name)),json!({"enum":motion["clips"].as_object().into_iter().flatten().map(|(name,_)|name).collect::<Vec<_>>() })).into());
        }
        crate::reuse::check_chain(recipe, name)?;
    }
    crate::budget::check_depth(recipe,&names)?;
    Ok(names)
}

pub fn select(
    asset: &Asset,
    recipe: &Recipe,
    only: Option<&[String]>,
    strict: bool,
) -> Result<(AnimRig, Vec<Selection>)> {
    let rig=AnimRig::from_asset(asset,recipe)?;
    select_rig(asset,recipe,only,strict,rig)
}
pub(crate) fn select_with_table(asset:&Asset,recipe:&Recipe,only:Option<&[String]>,strict:bool,table:&gb_rig::joint_limits::JointTable)->Result<(AnimRig,Vec<Selection>)>{
    let rig=AnimRig::from_asset_with_table(asset,recipe,table.clone())?;
    select_rig(asset,recipe,only,strict,rig)
}
fn select_rig(asset:&Asset,recipe:&Recipe,only:Option<&[String]>,strict:bool,rig:AnimRig)->Result<(AnimRig,Vec<Selection>)>{
    let motion = recipe.get("motion");
    let specs = &motion["clips"];
    let names = selected_names(recipe, only)?;
    let mut selections:Vec<Selection> = vec![];
    let cost=crate::budget::Cost::new(asset)?;
    let mut budget=crate::budget::Budget::default();
    let fps = j::f_or(motion, "fps", 30.);
    ensure!(
        fps.is_finite() && fps > 0.,
        "motion.fps: expected a positive sampling rate"
    );
    let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    for name in names {
        let raw = &specs[&name];
        if raw.get("blend").is_some() {
            let blend=crate::graded::Blend::read(recipe,&name,raw)?;
            let a=select_with_table(asset,recipe,Some(std::slice::from_ref(&blend.sources[0])),strict,&rig.joint_intents)?.1.remove(0);
            let b=select_with_table(asset,recipe,Some(std::slice::from_ref(&blend.sources[1])),strict,&rig.joint_intents)?.1.remove(0);
            let report=blend.plan(&name,recipe,[a.report,b.report],fps)?;
            let footprint=crate::budget::blend(cost,&name,report["duration"].as_f64().unwrap(),fps,a.footprint,b.footprint,raw)?;
            budget.add(&name,footprint)?;
            selections.push(Selection { name, custom:None, copy:None, blend:Some(blend), report, footprint });
            continue;
        }
        if raw.get("copy").is_some() {
            crate::reuse::check_chain(recipe, &name)?;
            let source = crate::reuse::source(raw).map(str::to_owned);
            let from = match &source { Some(s) => select_with_table(asset,recipe,Some(std::slice::from_ref(s)),strict,&rig.joint_intents).with_context(|| format!("motion.clips.{name}.copy"))?.1.remove(0), None => bail!("motion.clips.{name}.copy: expected the name of a clip") };
            // Some clips only know their length once they are recorded.
            let lasts = from.report["duration"].as_f64();
            let copy = crate::reuse::Copy::read(&name, raw)?;
            let source_footprint=from.footprint;
            let mut report = from.report;
            for k in ["ops", "controls", "defaults", "selectedFields", "unused"] { report.as_object_mut().unwrap().shift_remove(k); }
            report["name"] = json!(name);
            report["reason"] = json!(format!("copy of {}", copy.of));
            report["duration"] = json!(lasts.map(|t| copy.duration(t)));
            report["source"] = json!(format!("/motion/clips/{}", pointer(&name)));
            let (keys,marks)=copy.budget_keys(source_footprint,fps,&name)?;
            let dependencies=if selections.iter().any(|s| s.name==copy.of){0}else{source_footprint.peak()?};
            let footprint=cost.footprint(&name,report["duration"].as_f64().context("copy duration unresolved")?,keys,marks,dependencies)?;
            budget.add(&name,footprint)?;
            selections.push(Selection { name, custom: None, copy: Some(copy), blend:None, report, footprint });
            continue;
        }
        let route = crate::capability::route(&name, raw)?;
        let spec = route.spec.as_ref().context("authored route has no spec")?;
        let mut inputs = Inputs { prefix: format!("/motion/clips/{}", pointer(&name)), spec, read: Default::default() };
        inputs.take(&["ops","ground","drift","scene","tracks","from","length","loop","rootMotion"]);
        let reason = route.reason;
        let from=record::underlay(spec,&name)?;
        let (last,ops_report)=record::validate_tracks(&rig,&parents,&name,spec)?;
        let unused=inputs.unused();
        ensure!(!strict || unused.is_empty(),"motion.unused: {} ({reason})",unused.join(", "));
        let defaults=if spec.get("length").is_none(){vec!["length".to_owned()]}else{vec![]};
        let seconds=j::f(spec,"length",last.max(0.1));
        ensure!(seconds.is_finite() && seconds>0.,"motion.clips.{name}.length: expected positive duration");
        let samples=seconds*fps*rig.names.len() as f64;
        ensure!(samples <= 8_000_000., "motion.clips.{name}: more than 8 million bone samples: estimated {samples} (duration {seconds}s, fps {fps}, {} bones)", rig.names.len());
        let mut diagnostics=route.diagnostics.clone();
        diagnostics.extend(unused.iter().map(|path|json!({"code":"motion.unused","severity":"warning","path":path,
            "reason":"Field is not consumed by the selected motion route."})));
        let mut report=json!({"engine":route.engine,"reason":reason,"name":name,"fps":fps,
            "fpsDefaulted":j::fo(motion,"fps").is_none_or(|x|x==0.),"base":"rest",
            "duration":seconds,"defaults":defaults,"source":inputs.prefix,"ops":ops_report,
            "selectedFields":inputs.read.keys().collect::<Vec<_>>(),"unused":unused,
            "diagnostics":diagnostics,"underlay":from,"supportIntent":"explicit"});
        if spec.get("rootMotion").is_some() {report["authoredRootMotion"]=json!(true);}
        let continuous = record::continuous_tracks(spec);
        if !continuous.is_empty() { report["continuousTracks"] = json!(continuous); }
        let keys=crate::budget::direct_keys(&name,seconds,fps,raw)?;
        let footprint=cost.footprint(&name,seconds,keys,crate::budget::marks(raw,keys)?,0)?;
        budget.add(&name,footprint)?;
        selections.push(Selection {
            name,
            custom: Some(Value::Object(inputs.read)),
            copy: None,
            blend: None,
            report,
            footprint,
        });
    }
    Ok((rig, selections))
}

/// The capability report and the per-clip decisions, as `motion plan` prints them.
pub fn plan(asset: &Asset, recipe: &Recipe, only: Option<&[String]>, strict: bool) -> Result<Value> {
    let (rig, selections) = select(asset, recipe, only, strict)?;
    let probe = Animator::new(rig);
    Ok(json!({"capability": crate::capability::discover(&probe, recipe),
        "clips": selections.into_iter().map(|s| s.report).collect::<Vec<_>>()}))
}

/// Ambiguous track writes in every authored clip, as findings with the
/// chain, bone, ops and interval (in the clip's time unit).
pub fn conflicts(asset: &Asset, recipe: &Recipe) -> Result<Vec<Value>> {
    selected_names(recipe, None)?;
    let rig = AnimRig::from_asset(asset, recipe)?;
    let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    let mut out = vec![];
    for (name, spec) in recipe.get("motion")["clips"].as_object().into_iter().flatten() {
        if spec.get("ops").is_none() {
            continue;
        }
        let length = j::f(spec,"length",1.);
        if let Some(c) = crate::anim::ops::compile(&rig, &parents, name, spec, false, length, false)? {
            for mut f in c.conflicts {
                f["kind"] = json!("conflict");
                f["clip"] = json!(name);
                out.push(f);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod authored_selection_tests {
    use super::*;
    fn recipe(motion: Value) -> Recipe { Recipe(json!({"motion":motion})) }

    #[test]
    fn names_select_only_declared_motion() {
        let bare = recipe(json!({}));
        assert!(selected_names(&bare,None).unwrap().is_empty());
        assert!(selected_names(&bare,Some(&["walk".into()])).is_err());
        let made = recipe(json!({"clips":{"walk":{"tracks":{}},"custom":{"ops":[]}}}));
        assert_eq!(selected_names(&made,Some(&["walk".into()])).unwrap(),["walk"]);
        assert_eq!(selected_names(&made,Some(&["custom".into()])).unwrap(),["custom"]);
        assert!(selected_names(&made,Some(&["swim".into()])).is_err());
    }

    #[test]
    fn a_retired_or_incomplete_declaration_cannot_hide_behind_selection() {
        for bad in [
            json!({"base":"walk"}), json!({"style":{"frequency":2}}),
            json!({"tracks":{},"from":"idle"}), json!({"gait":{"groups":"alternating"}}),
            json!({"supportSchedule":{"groups":"tripod","duty":0.6,"stride":0.2,"period":1,"touchdownPhases":[0,0.5]}}),
            json!({"supportSchedule":{"groups":[["left"],["right"]],"duty":0.6,"stride":0.2,"period":1}}),
            json!({"copy":"undeclared"}), json!({"copy":"bad"})] {
            let r = recipe(json!({"include":["good"],"clips":{"good":{"tracks":{}},"bad":bad}}));
            assert!(selected_names(&r,None).is_err(), "{bad}");
        }
        let complete = recipe(json!({"clips":{"stride":{"supportSchedule":{"groups":[["support_a"],["support_b"]],
            "duty":0.6,"stride":0.2,"period":1,"touchdownPhases":[0,0.5]}}}}));
        let err=selected_names(&complete,None).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.code,"motion.removedSupportSchedule");
        assert_eq!(d.path,"/motion/clips/stride/supportSchedule");
        assert_eq!(d.received,Some(complete.get("motion")["clips"]["stride"]["supportSchedule"].clone()));
        assert_eq!(d.allowed,json!({"not":{}}));
    }
}
