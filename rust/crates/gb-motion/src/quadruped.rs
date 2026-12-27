//! Shared motion baking and correction pipeline for any body plan.
use crate::clip::Clip;
use crate::dynamics::{Chain, DynParams};
use crate::pose::Poser;
use anyhow::{anyhow, Result};
use gb_core::json as j;
use gb_core::math::{len,sub};
use gb_rig::Asset;
use rayon::prelude::*;
use serde_json::{json, Value};

/// Spring follow-through is explicitly opted into with a `dynamics` object.
/// Global tail/appendage parameters tune an opted-in chain, but do not enable it.
pub fn dynamic_chains(asset: &Asset, recipe: &gb_core::Recipe, poser: &Poser) -> Result<Vec<Chain>> {
    let bi = |n: &str| asset.bone_index.get(n).copied().ok_or_else(|| anyhow!("missing bone {n}"));
    let motion_dyn = recipe.get("motion").get("dynamics").cloned().unwrap_or(Value::Null);
    let chain_of = |name: &str, names: &[String], params: DynParams| -> Result<Chain> {
        let idx: Vec<usize> = names.iter().map(|n| bi(n)).collect::<Result<_>>()?;
        let ends = idx.windows(2).map(|w| poser.rest_local[w[1]]).collect();
        Ok(Chain { name: name.into(), bones: idx[..idx.len() - 1].to_vec(), ends, params, contacts: vec![] })
    };
    let mut chains = vec![];
    for (key, e) in &asset.layout.limbs {
        let limb = recipe.limbs().iter().find(|l| j::s(l, "uid") == Some(e.uid.as_str())).cloned().unwrap_or(Value::Null);
        let dynv = limb.get("dynamics").cloned().unwrap_or(Value::Null);
        if e.bones.len() < 2 { continue; }
        if dynv.is_object() {
            let tail = e.role == "tail";
            let defaults = if tail { DynParams::tail() } else { DynParams::appendage() };
            let base = DynParams::from(defaults, motion_dyn.get(if tail {"tail"} else {"appendage"}).unwrap_or(&Value::Null));
            chains.push(chain_of(key, &e.bones, DynParams::from(base, &dynv))?.asked_for(asset));
        }

    }
    for part in recipe.parts() {
        if j::s(part, "part") != Some("prims") { continue; }
        let params = j::obj(part, "params");
        let Some(dynv) = params.get("dynamics").filter(|d| d.is_object()) else { continue };
        let n = j::rows(params.get("chain").unwrap_or(&Value::Null)).len();
        if n < 2 { continue; }
        let uid = j::s(part, "uid").unwrap_or("");
        let base = DynParams::from(DynParams::appendage(), motion_dyn.get("appendage").unwrap_or(&Value::Null));
        for suffix in ["", "_L", "_R"] {
            let names = gb_parts::prims::chain_bone_names(uid, suffix, n);
            if names.iter().all(|nm| asset.bone_index.contains_key(nm)) {
                chains.push(chain_of(&format!("{uid}{suffix}"), &names, DynParams::from(base.clone(), dynv))?.asked_for(asset));
            }
        }
    }
    Ok(chains)
}

/// Build the selected clips using actual declared joint motion authority.
pub fn build_clips(asset: &Asset, recipe: &gb_core::Recipe, only: Option<&[String]>) -> Result<Vec<Clip>> {
    let recipe = &*recipe.expanded()?;
    let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
    build_clips_with_table(asset,recipe,only,&table)
}
/// Share the actual pre-scale joint contract with the exporter.
pub fn build_clips_with_table(asset:&Asset,recipe:&gb_core::Recipe,only:Option<&[String]>,table:&gb_rig::joint_limits::JointTable)->Result<Vec<Clip>>{
    let recipe=&*recipe.expanded()?;
    let mut posed = posed_unchecked(asset, recipe, only,table)?;
    let mut clips = posed.clone();
    let off = answer(asset, recipe, &mut clips,table)?;
    let again: Vec<usize> = (0..clips.len()).filter(|&i| off[i].iter().any(|o| o.shows())).collect();
    if again.is_empty() { for (c, o) in clips.iter_mut().zip(&off) { crate::anim::grip::tell(c, o); } crate::intent::require_baked_table(asset,table,&clips)?; return Ok(clips); }
    // Dents, pads and shapes that follow a bend have moved skin that something holds. Pose those
    // clips once more with what their skin did known, and let everything answer to them again.
    // Once is enough unless the grip itself is what moves the skin, and then the report says so.
    let mut known = asset.clone();
    for &i in &again {
        // The holds of a copy are solved in the clip that it was first made from.
        let mut name = clips[i].name.clone();
        while let Some(of) = crate::reuse::source(&recipe.get("motion")["clips"][name.as_str()]) { name = of.to_owned(); }
        if known.felt.contains_key(&name) { continue; }
        let mut own = vec![];
        let (from, before) = match clips.iter().position(|c| c.name == name) { Some(k) => (&clips[k], &posed[k].shapes), None => {
            own = posed_unchecked(asset, recipe, Some(std::slice::from_ref(&name)),table)?;
            let before = own[0].shapes.clone();
            answer(asset, recipe, &mut own,table)?;
            own.push(Clip { shapes: before, ..own[0].clone() });
            (&own[0], &own[1].shapes)
        } };
        let mut felt = crate::follow::felt(asset, from, before);
        let (first, had) = (asset.shapes.len(), known.shapes.len());
        for f in felt.iter_mut().filter(|f| f.shape >= first) { f.shape += had - first; }
        known.shapes.extend(from.dents.iter().map(|d| (**d).clone()));
        known.felt.insert(name, felt);
        drop(own);
    }
    let names: Vec<String> = again.iter().map(|&i| clips[i].name.clone()).collect();
    for c in posed_unchecked(&known, recipe, Some(&names),table)? { if let Some(k) = posed.iter().position(|p| p.name == c.name) { posed[k] = Clip { pressed: clips[k].pressed.clone(), ..c }; } }
    let off = answer(asset, recipe, &mut posed,table)?;
    for (c, o) in posed.iter_mut().zip(&off) { crate::anim::grip::tell(c, o); }
    crate::intent::require_baked_table(asset,table,&posed)?;
    Ok(posed)
}

/// What answers to a posed clip.
pub fn finish_clips(asset: &Asset, recipe: &gb_core::Recipe, clips: &mut [Clip]) -> Result<()> {
    let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
    let off = answer(asset, recipe, clips,&table)?;
    for (c, o) in clips.iter_mut().zip(&off) { crate::anim::grip::tell(c, o); }
    crate::intent::require_baked_table(asset,&table,clips)?;
    Ok(())
}

/// Everything that answers to a posed clip, in this order, and how far that leaves each
/// clip's grips from what they hold.
fn answer(asset: &Asset, recipe: &gb_core::Recipe, clips: &mut [Clip],table:&gb_rig::joint_limits::JointTable) -> Result<Vec<Vec<crate::anim::grip::Miss>>> {
    let before: Vec<_> = clips.iter().map(|c| c.shapes.clone()).collect();
    // Roots that glide go back to their places, for whatever has moved the body since.
    let glides = crate::glides::Glides::new(asset);
    let links = crate::links::Links::with_table(asset,table);
    if !glides.is_empty() {
        let rig = crate::anim::rig::AnimRig::from_asset_with_table(asset, recipe,table.clone()).ok();
        // Skin that comes on with a bend carries a root too, so that has to be known first.
        let follows = asset.layout.shapes.iter().any(|s| s.follow.is_some());
        clips.par_iter_mut().for_each(|c| {
            let shapes = if follows {
                let mut first = c.clone();
                glides.finish(asset, rig.as_ref(), &mut first, None);
                links.finish(asset, &mut first);
                crate::follow::apply(asset, &mut first);
                Some(first.shapes)
            } else { None };
            glides.finish(asset, rig.as_ref(), c, shapes.as_deref());
        });
    }
    // Loops closed again, for whatever has moved a bar since.
    clips.par_iter_mut().for_each(|c| links.finish(asset, c));
    // Then the skin that bunches as joints turn: every turn is final now, and
    // in the recipe's own directions.
    clips.par_iter_mut().for_each(|c| crate::follow::apply(asset, c));
    // Loose skin last, thrown by the motion everything else has settled on.
    if !asset.layout.loose.is_empty() {
        for c in clips.iter() {
            crate::loose::affordable(asset, c)?; crate::intent::require_loose(asset,table,c)?;
            if c.times.len()<4 {
                for tr in &c.tracks {
                    let Some(native)=table.rows[tr.bone].native_loose.as_ref() else{continue;};
                    if let crate::Channel::Translation(v)=&tr.channel{
                        let b=&asset.bones[tr.bone];let rest=sub(b.rest,asset.bones[b.parent.unwrap()].rest).map(|x|x as f32 as f64);
                        anyhow::ensure!(v.iter().all(|p|len(sub(p.map(f64::from),rest))<=1e-6),
                            "motion.loose {}: clip {} needs at least four baked keys to simulate a nonzero loose spring target; extend the duration or increase fps",native.source,c.name);
                    }
                }
            }
        }
        let loose = crate::loose::Loose::new(asset, gb_rig::scale::resolve_scale(asset, recipe, None)?.meters_per_unit);
        clips.par_iter_mut().for_each(|c| loose.apply(c));
    }
    // Then what the body does to its own soft skin, everything being where it will be.
    let softs = crate::soft::Softs::new(asset);
    let told = softs.apply(clips);
    // Then what the ground does to the skin that rests on it.
    if !asset.layout.pads.is_empty() && !asset.shapes.is_empty() {
        let pads = crate::pads::Pads::new(asset);
        clips.par_iter_mut().for_each(|c| pads.apply(c));
    }
    softs.tell(recipe, clips, &told);
    clips.par_iter_mut().for_each(|c| glides.check(asset, c));
    // Last, so that a grip is judged by the skin as it is exported.
    let skin = crate::anim::skin::Skin::of(asset, recipe.get("motion"));
    Ok(clips.par_iter().zip(&before).map(|(c, b)| crate::anim::grip::measure(asset, c, skin.as_ref(), &crate::follow::felt(asset, c, b))).collect())
}

/// Every clip as it is posed, with its corrections, before `finish_clips`.
pub fn posed_clips(asset: &Asset, recipe: &gb_core::Recipe, only: Option<&[String]>) -> Result<Vec<Clip>> {
    let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
    let clips=posed_unchecked(asset,recipe,only,&table)?;
    crate::intent::require_baked_table(asset,&table,&clips)?;
    Ok(clips)
}
fn posed_unchecked(asset:&Asset,recipe:&gb_core::Recipe,only:Option<&[String]>,table:&gb_rig::joint_limits::JointTable)->Result<Vec<Clip>>{
    let mut clips=raw_clips(asset,recipe,only,table)?;
    require_procedural_authority(asset,recipe,table,&clips)?;
    crate::correct::apply(asset,recipe,&mut clips)?;
    Ok(clips)
}

/// Diagnose selected clips together after recording (and heading restoration),
/// before correction/bake can conceal an unavailable projected target.
fn require_procedural_authority(asset:&Asset,recipe:&gb_core::Recipe,table:&gb_rig::joint_limits::JointTable,clips:&[Clip])->Result<()> {
    use gb_rig::joint_limits::RotationIntent;
    let mut missing=Vec::new();
    for clip in clips {
        for request in gb_core::json::arr(&clip.report,"missingIkRotationRequests") {
            let Some(row)=request["boneIndex"].as_u64().and_then(|i|table.rows.get(i as usize)) else{continue};
            let (path,reason)=match &row.intent.rotation {
                RotationIntent::Declared{..}=>continue,
                RotationIntent::Unresolved{source,reason}=>(source.clone(),format!("unresolved: {reason}")),
                RotationIntent::Undeclared=>{
                    let path=asset.layout.limbs.iter().find(|(_,limb)|limb.bones.contains(&row.name))
                        .and_then(|(_,limb)|recipe.limbs().iter().position(|r|r["uid"]==limb.uid))
                        .map_or_else(||crate::intent::rotation_path(row),|i|format!("/limbs/{i}/articulation"));
                    (path,"undeclared (zero allowed rotation)".to_owned())
                }
            };
            let peak=request["peakProposedDegrees"].as_f64().map_or("unknown".to_owned(),|p|format!("{p:.4} degrees"));
            let time=request["sourceSampleSeconds"].as_f64().map_or("unknown".to_owned(),|t|format!("{t:.6}s"));
            let source=request["sourceClip"].as_str().unwrap_or(&clip.name);
            let context=if source!=clip.name {format!("originating source clip {source:?} before copy/retime, sample")}else{"recorded sample".into()};
            missing.push(format!("clip {:?}: {} at {}: {}; peak proposed local rotation {} ({context} {time})",clip.name,row.name,path,reason,peak));
        }
    }
    anyhow::ensure!(missing.is_empty(),"motion.jointIntent: procedural IK proposed rotation without declared authority. Declare appropriate rotation ranges and reference frames, explicitly constrain intended fixed joints, or revise the motion:\n{}",missing.join("\n"));
    Ok(())
}

fn raw_clips(asset:&Asset,recipe:&gb_core::Recipe,only:Option<&[String]>,table:&gb_rig::joint_limits::JointTable)->Result<Vec<Clip>>{
    if asset.layout.spine.is_none(){return crate::core_body::record(asset,recipe,only);}
    let names=crate::dispatch::selected_names(recipe,only)?;
    if names.is_empty(){return Ok(vec![]);}
    // Canonical heading is a procedural planning aid. Authored local
    // tracks and typed inputs must keep their original rest-world frame;
    // converting eased Euler keys would not preserve their physical curve.
    fn authored<'a>(recipe:&'a gb_core::Recipe,name:&'a str)->bool{
        let mut at=name;
        for _ in 0..32{
            let raw=&recipe.get("motion")["clips"][at];
            if let Some(source)=crate::reuse::source(raw){at=source;continue;}
            return raw.get("supportSchedule").is_none();
        }
        true
    }
    let (authored_names,procedural):(Vec<_>,Vec<_>)=names.iter().cloned().partition(|name|authored(recipe,name));
    if !procedural.is_empty(){
        if let Ok(Some(c))=crate::heading::canonical(asset,recipe){
            if let Ok(turned)=table.turned_yaw(-c.yaw){
                let mut clips=build_clips_facing_z(&c.asset,&c.recipe,Some(&procedural),&turned)?;
                let restored=clips.iter_mut().try_for_each(|clip|c.restore(clip));
                if restored.is_ok(){
                    if !authored_names.is_empty(){
                        let mut direct=build_clips_facing_z(asset,recipe,Some(&authored_names),&table)?;
                        for clip in &mut direct{clip.report["headingPreservedForAuthoredMotion"]=json!(true);}
                        clips.extend(direct);
                    }
                    let ordered=names.iter().map(|name|clips.iter().position(|c|&c.name==name)
                        .map(|i|clips.remove(i)).ok_or_else(||anyhow::anyhow!("missing selected clip {name}"))).collect::<Result<Vec<_>>>()?;
                    return Ok(ordered);
                }
            }
        }
    }
    build_clips_facing_z(asset,recipe,Some(&names),&table)
}

fn build_clips_facing_z(asset:&Asset,recipe:&gb_core::Recipe,only:Option<&[String]>,table:&gb_rig::joint_limits::JointTable)->Result<Vec<Clip>>{
    let (rig,selections)=crate::dispatch::select_with_table(asset,recipe,only,false,table)?;
    let fps = j::f_or(recipe.get("motion"), "fps", 30.0);
    let poser = Poser::new(asset);
    let chains = dynamic_chains(asset, recipe, &poser)?;
    let parents: Vec<Option<usize>> = asset.bones.iter().map(|b| b.parent).collect();
    let mut clips: Vec<Clip> = vec![];
    for selection in selections {
        let name = &selection.name;
        let mut told = vec![];
        let mut report = selection.report;
        let mut clip = if let Some(blend) = &selection.blend {
            let a=build_clips_facing_z(asset,recipe,Some(std::slice::from_ref(&blend.sources[0])),table)?.remove(0);
            let b=build_clips_facing_z(asset,recipe,Some(std::slice::from_ref(&blend.sources[1])),table)?.remove(0);
            crate::intent::require_baked_table(asset,table,&[a.clone(),b.clone()])?;
            blend.make(asset,name,[&a,&b],fps)?
        } else if let Some(copy) = &selection.copy {
            let own;
            let from = match clips.iter().find(|c| c.name == copy.of) {
                Some(c) => c,
                None => { own = build_clips_facing_z(asset,recipe,Some(std::slice::from_ref(&copy.of)),table)?.remove(0); &own }
            };
            // Plan uses nominal resolved duration. On actual baking, retime
            // the exact exported source clock and speed instead.
            let mut actual = from.report["dispatch"].clone();
            copy.retime_support_schedule(asset,&mut actual,Some(from.duration),from.report["speed"].as_f64());
            for k in ["supportSchedule","sourceSupportSchedule","supportTiming","stabilityCriterion","stabilityFroude","stabilityDynamicThreshold"] {
                report.as_object_mut().unwrap().shift_remove(k);
                if let Some(value)=actual.get(k).filter(|v|!v.is_null()) { report[k]=value.clone(); }
            }
            let (c, notes) = copy.make(asset, name, from, fps)?;
            told = notes;
            c
        } else {
            crate::anim::record::record(&rig, name, fps, &parents, &poser, &chains, selection.custom.as_ref())?.clip
        };
        clip.name = name.clone();
        clip.report["dispatch"] = report;
        if let (false, Some(d)) = (told.is_empty(), clip.report["dispatch"]["diagnostics"].as_array_mut()) { d.append(&mut told); }
        clips.push(clip);
    }
    Ok(clips)
}
