//! Preview a tip change against the exact recipe and locked catalog.
use anyhow::{ensure, Context, Result};
use gb_core::Recipe;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn sorted(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.sort_keys();
            for child in o.values_mut() {
                sorted(child);
            }
        }
        Value::Array(items) => {
            for child in items {
                sorted(child);
            }
        }
        _ => {}
    }
}
pub fn revision(recipe: &Recipe) -> Result<String> {
    let mut normalized = crate::jsfmt::normalize(recipe.0.clone());
    sorted(&mut normalized);
    let mut h = Sha256::new();
    for bytes in [
        serde_json::to_vec(&normalized)?,
        std::fs::read(gb_parts::library::root().join("LOCK.json"))?,
        env!("GB_ENGINE_DIGEST").as_bytes().to_vec(),
    ] {
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Compact handoff in metre-space. JSON text preserves nested arrays, null
/// limit entries and floating point precision across Blender ID properties.
pub(crate) fn metadata(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<Value> {
    use gb_core::math::*;
    let rig = if asset.layout.spine.is_some() {
        Some(gb_motion::anim::AnimRig::from_asset(asset, recipe)?)
    } else {
        None
    };
    let mut chains = vec![];
    for (key, l) in &asset.layout.limbs {
        let model = rig
            .as_ref()
            .and_then(|r| r.limbs.iter().find(|m| m.key == *key));
        let joints: Vec<_> = l
            .bones
            .iter()
            .map(|b| asset.bones[asset.bone_index[b]].rest)
            .collect();
        let pole = if joints.len() > 2 {
            let v = sub(joints[1], joints[0]);
            let axis = norm(sub(*joints.last().unwrap(), joints[0]));
            let bend = sub(v, scale(axis, dot(v, axis)));
            (len(bend) > 1e-7).then(|| add(joints[1], scale(norm(bend), len(v))))
        } else {
            None
        };
        chains.push(
            json!({"id":key,"uid":l.uid,"side":l.side,"bones":l.bones,"joints":joints,
            "role":l.role,"pole":pole,"owner":l.parent_bone,
            "axes":model.map(|m|&m.joint_axes),"limits":model.map(|m|&m.joint_limits),
            "tipFrame":model.map(|m|m.tip_frame.0),"tip":l.tip_bone}),
        );
    }
    Ok(
        json!({"version":1,"units":"m","up":"+Y","forward":"+Z","chains":chains,
        "trunk":asset.layout.trunk.names,"contacts":asset.contacts,"eventsPath":"clips"}),
    )
}

fn graph(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<Value> {
    let mut ids = BTreeSet::new();
    let mut nodes = vec![];
    for (i, b) in asset.bones.iter().enumerate() {
        ensure!(ids.insert(&b.name), "rig.ambiguous: {}", b.name);
        ensure!(
            b.parent.is_none_or(|p| p < i),
            "rig.invalidParent: {}",
            b.name
        );
        nodes.push(
            json!({"bone":b.name,"parent":b.parent.map(|p|&asset.bones[p].name),"rest":b.rest}),
        );
    }
    let mut limbs = vec![];
    for (key, l) in &asset.layout.limbs {
        let id = if l.suffix.is_empty() {
            format!("{}/center", l.uid)
        } else {
            format!("{}/{}", l.uid, l.suffix.trim_start_matches('_'))
        };
        let contacts: std::collections::BTreeMap<_, _> = asset
            .contacts
            .iter()
            .filter_map(|(k, p)| k.strip_prefix(&format!("{key}.")).map(|name| (name, p)))
            .collect();
        let source = match l.tip_contacts {
            gb_rig::TipContacts::Anatomical => "anatomical",
            gb_rig::TipContacts::TipMesh => "tipMesh",
            gb_rig::TipContacts::TerminalMesh => "terminalMesh",
        };
        limbs.push(
            json!({"id":id,"uid":l.uid,"role":l.role,"bones":l.bones,"owner":l.parent_bone,
            "tipBone":l.tip_bone,"restJoints":l.joints,"contactSource":source,"contacts":contacts,"fitted":asset.report["fittedContacts"][key],"generator":l.resolved["generator"],"tip":l.resolved["tip"],"hinges":l.tip_anim}),
        );
    }
    let actions = if asset.layout.spine.is_none() {
        gb_motion::core_body::actions(recipe)
    } else {
        let rig = gb_motion::anim::AnimRig::from_asset(asset, recipe)?;
        gb_motion::anim::Animator::new(rig).clips
    };
    Ok(
        json!({"schema":1,"revision":revision(recipe)?,"bones":nodes,"limbs":limbs,"actions":actions,"sockets":asset.layout.sockets.iter().map(|s|json!({"id":s.name,"owner":s.owner,"point":s.point,"normal":s.normal})).collect::<Vec<_>>(),
        "fits":asset.layout.fits,"contacts":asset.contacts}),
    )
}

pub fn resolve(recipe: &Recipe, edit: Option<(&str, &str, &str)>) -> Result<Value> {
    let mut candidate = recipe.clone();
    if let Some((uid, tip, expected)) = edit {
        ensure!(
            expected == revision(recipe)?,
            "rig.stale: run rig resolve again before changing {uid}"
        );
        let limb = candidate.0["limbs"]
            .as_array_mut()
            .context("rig.noLimbs")?
            .iter_mut()
            .find(|l| l["uid"] == uid)
            .context("rig.unknownLimb")?;
        let effective = gb_parts::native::resolve(limb)?;
        let role = effective["role"].as_str().unwrap_or_default();
        let class = if role.contains("leg") { "foot" } else { "hand" };
        ensure!(
            tip.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "rig.invalidTip"
        );
        crate::evidence::require_tip(&gb_parts::library::spec(tip), class)?;
        limb["tip"] = json!({"part":tip});
        if class == "foot" && tip != "paw_digitigrade" {
            limb["tip"]["contactMode"] = json!(if tip == "tarsal_hook" {
                "anatomical"
            } else {
                "tipMesh"
            });
        }
    }
    let asset = gb_rig::assemble(&candidate, &Default::default())?;
    gb_rig::invariants::validate(&asset)?;
    let mut result = graph(&candidate, &asset)?;
    if let Some((uid, _, expected)) = edit {
        let source = recipe
            .limbs()
            .iter()
            .find(|l| l["uid"] == uid)
            .context("rig.unknownLimb")?;
        let count = if source["mirror"] == false { 1 } else { 2 };
        ensure!(
            asset
                .layout
                .limbs
                .iter()
                .filter(|(_, l)| l.uid == uid)
                .count()
                == count,
            "rig.incompletePair: {uid}"
        );
        let original = gb_rig::layout(recipe)?;
        let removed: Vec<_> = original
            .bones
            .iter()
            .filter(|b| !asset.bone_index.contains_key(&b.name))
            .map(|b| &b.name)
            .collect();
        let clips = gb_motion::build_clips(&asset, &candidate, None)?;
        result["removedBones"] = json!(removed);
        result["validatedClips"] = json!(clips.iter().map(|c| &c.name).collect::<Vec<_>>());
        result["sourceRevision"] = json!(expected);
        result["candidate"] = candidate.0;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_edit_is_revision_bound() {
        let mut r = Recipe(crate::ops::new_recipe("demo", "quadruped").unwrap());
        r.0["clay"]["voxel"] = json!(0.016);
        let rev = revision(&r).unwrap();
        let mut reordered = r.clone();
        reordered.0.as_object_mut().unwrap().sort_keys();
        assert_eq!(revision(&reordered).unwrap(), rev);
        let bad = resolve(&r, Some(("fore", "hand_pincer", &rev))).unwrap_err();
        assert!(bad.to_string().contains("socket.incompatible"));
        let result = resolve(&r, Some(("fore", "foot_hoof", &rev))).unwrap();
        assert_eq!(result["candidate"]["limbs"][0]["tip"]["part"], "foot_hoof");
        assert_eq!(
            result["limbs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|l| l["uid"] == "fore")
                .count(),
            2
        );
        assert_ne!(result["revision"], rev);
        r.0["name"] = json!("different");
        assert!(resolve(&r, Some(("fore", "foot_hoof", &rev)))
            .unwrap_err()
            .to_string()
            .contains("rig.stale"));
    }
}
