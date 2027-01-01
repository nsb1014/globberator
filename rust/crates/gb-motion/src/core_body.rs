//! Authored motion for bodies without an axial rig. No implicit core actions.
use crate::Clip;
use crate::anim::record::direct::Direct;
use anyhow::{ensure, Context, Result};
use gb_core::{diagnostic::Diagnostic, json as j, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

pub fn actions(r: &Recipe) -> Vec<String> {
    r.get("motion")["clips"].as_object().into_iter().flatten().map(|(name,_)|name.clone()).collect()
}
pub fn plan(asset: &Asset, r: &Recipe, only: Option<&[String]>, strict: bool) -> Result<Vec<Value>> {
    Ok(planned(asset,r,only,strict)?.into_iter().map(|(report,_)|report).collect())
}
fn planned(asset:&Asset,r:&Recipe,only:Option<&[String]>,strict:bool)->Result<Vec<(Value,crate::budget::Footprint)>> {
    let m = r.get("motion");
    let names = crate::dispatch::selected_names(r, only)?;
    // A dynamics object opts a limb/part into spring motion; global settings
    // only tune enabled chains. The direct spineless recorder cannot apply
    // them. Declaring no selected clips (or exporting geometry only) is
    // legitimate. Expanded rows keep their first instance at the source index.
    if !names.is_empty() {
        let refusal = |id: &Value, path: String| Diagnostic::error(
            "motion.unsupportedDynamics", j::s(id, "uid").unwrap_or(""), path,
            "spineless clips do not apply dynamics springs",
            "Remove dynamics or set it to false for direct motion; author trailing movement with bone rotation/translation tracks, or use a spine-backed rig for springs",
        );
        for (i, limb) in r.limbs().iter().enumerate() {
            if limb["dynamics"].is_object() {
                return Err(refusal(limb, format!("/limbs/{i}/dynamics")).into());
            }
        }
        for (i, part) in r.parts().iter().enumerate() {
            if part["params"]["dynamics"].is_object() {
                return Err(refusal(part, format!("/parts/{i}/params/dynamics")).into());
            }
        }
    }
    let fps = j::f(m, "fps", 30.);
    ensure!((1.0..=240.).contains(&fps), "invalid motion.fps");
    let cost=crate::budget::Cost::new(asset)?;
    let mut budget=crate::budget::Budget::default();
    names.iter().map(|name|{
        let raw=&m["clips"][name];
        if raw.get("blend").is_some() {
            let blend=crate::graded::Blend::read(r,name,raw)?;
            let (a,ac)=planned(asset,r,Some(std::slice::from_ref(&blend.sources[0])),strict)?.remove(0);
            let (b,bc)=planned(asset,r,Some(std::slice::from_ref(&blend.sources[1])),strict)?.remove(0);
            let report=blend.plan(name,r,[a,b],fps)?;
            let footprint=crate::budget::blend(cost,name,report["duration"].as_f64().unwrap(),fps,ac,bc,raw)?;
            budget.add(name,footprint)?;
            return Ok((report,footprint));
        }
        if raw.get("copy").is_some() {
            crate::reuse::check_chain(r,name)?;
            let copy=crate::reuse::Copy::read(name,raw)?;
            let (mut row,source)=planned(asset,r,Some(std::slice::from_ref(&copy.of)),strict).with_context(||format!("motion.clips.{name}.copy"))?.remove(0);
            row["name"]=json!(name); row["unused"]=json!([]); row["reason"]=json!(format!("copy of {}",copy.of));
            row["duration"]=json!(row["duration"].as_f64().map(|t|copy.duration(t)));
            let (keys,marks)=copy.budget_keys(source,fps,name)?;
            let footprint=cost.footprint(name,row["duration"].as_f64().context("copy duration unresolved")?,keys,marks,source.peak()?)?;
            budget.add(name,footprint)?;
            return Ok((row,footprint));
        }
        let direct=Direct::read(asset,r,name,raw,fps)?;
        let report=direct.report(name,fps,false);
        let keys=direct.key_count();
        let footprint=cost.footprint(name,report["duration"].as_f64().unwrap(),keys,crate::budget::marks(raw,keys)?,0)?;
        budget.add(name,footprint)?;
        Ok((report,footprint))
    }).collect()
}
pub fn record(asset: &Asset, r: &Recipe, only: Option<&[String]>) -> Result<Vec<Clip>> {
    plan(asset, r, only, false)?
        .into_iter()
        .map(|dispatch| {
            let name = dispatch["name"].as_str().unwrap().to_string();
            let raw = &r.get("motion")["clips"][&name];
            if raw.get("blend").is_some(){
                let blend=crate::graded::Blend::read(r,&name,raw)?;
                let a=record(asset,r,Some(std::slice::from_ref(&blend.sources[0])))?.remove(0);
                let b=record(asset,r,Some(std::slice::from_ref(&blend.sources[1])))?.remove(0);
                let table=gb_rig::joint_limits::JointTable::new(asset,r)?;
                crate::intent::require_baked_table(asset,&table,&[a.clone(),b.clone()])?;
                let mut clip=blend.make(asset,&name,[&a,&b],dispatch["fps"].as_f64().unwrap())?;
                clip.report["dispatch"]=dispatch;
                return Ok(clip);
            }
            if raw.get("copy").is_some() {
                let copy = crate::reuse::Copy::read(&name, raw)?;
                let from = record(asset, r, Some(std::slice::from_ref(&copy.of)))?.remove(0);
                let (mut clip, notes) = copy.make(asset, &name, &from, dispatch["fps"].as_f64().unwrap())?;
                clip.report["dispatch"] = dispatch;
                if !notes.is_empty() { clip.report["dispatch"]["diagnostics"] = json!(notes); }
                return Ok(clip);
            }
            let fps = dispatch["fps"].as_f64().unwrap();
            let mut clip = Direct::read(asset,r, &name, raw, fps)?.bake(asset,r,name,fps,false)?;
            clip.report["dispatch"] = dispatch;
            Ok(clip)
        })
        .collect()
}
