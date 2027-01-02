//! Preview topology edits against the exact recipe and engine.
use anyhow::{ensure, Context, Result};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::Recipe;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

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
        env!("GB_ENGINE_DIGEST").as_bytes().to_vec(),
    ] {
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Compact handoff in metre-space. JSON text preserves nested arrays, null
/// limit entries and floating point precision across Blender ID properties.
pub(crate) fn metadata(
    recipe: &Recipe,
    asset: &gb_rig::Asset,
    meters_per_unit: f64,
) -> Result<Value> {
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
    let mut anatomy = asset.layout.anatomy.clone();
    for attachment in anatomy
        .instances
        .iter_mut()
        .filter_map(|instance| instance.attachment.as_mut())
    {
        attachment.point = add(
            scale(attachment.point, meters_per_unit),
            [0., asset.ground, 0.],
        );
    }
    Ok(
        json!({"version":1,"units":"m","up":"+Y","forward":"+Z","chains":chains,
        "trunk":asset.layout.trunk.names,"contacts":asset.contacts,"eventsPath":"clips",
        "anatomy":anatomy}),
    )
}

fn actions(recipe: &Recipe, _asset: &gb_rig::Asset) -> Result<Vec<String>> {
    let mut names: Vec<_> = recipe.get("motion")["clips"].as_object().into_iter().flatten().map(|(name, _)| name.clone()).collect();
    names.sort();
    Ok(names)
}

pub(crate) fn graph(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<Value> {
    let mut nodes = vec![];
    for b in &asset.bones {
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
            "tipBone":l.tip_bone,"restJoints":l.bones.iter().map(|b|asset.bones[asset.bone_index[b]].rest).collect::<Vec<_>>(),"contactSource":source,"contacts":contacts,"fitted":asset.report["fittedContacts"][key],"generator":l.resolved["generator"],"tip":l.resolved["tip"],"hinges":l.tip_anim,}),
        );
    }
    let actions = actions(recipe, asset)?;
    let joints = joints(recipe, asset);
    Ok(
        json!({"schema":1,"revision":revision(recipe)?,
        "restFrame":{"coordinates":"assembledGround","units":"recipe units","up":"+Y","forward":"+Z",
            "recipeToGroundOffset":[0.,asset.ground,0.],
            "offsetScope":"Floor translation after assembly, not a complete transform for fitted or cage-edited geometry.",
            "positions":["bones.rest","joints.rest","limbs.restJoints","limbs.contacts","limbs.fitted.{heel,sole,toe}.mesh","limbs.fitted.{heel,sole,toe}.declared","contacts"],
            "recipeSpace":["sockets.point","fits","anatomy"],
            "localOffsets":{"joints.local":"actual translation-only bind axes","joints.authored.at":"authored parent frame"},
            "use":"Scene hold targets and explicit grip points use these assembled rest coordinates; multiply by the export metersPerUnit for metres."},
        "bones":nodes,"joints":joints,"limbs":limbs,"actions":actions,"sockets":asset.layout.sockets.iter().map(|s|json!({"id":s.name,"owner":s.owner,"point":s.point,"normal":s.normal})).collect::<Vec<_>>(),
        "fits":asset.layout.fits,"contacts":asset.contacts,"anatomy":asset.layout.anatomy}),
    )
}

/// Every bone in one representation, whichever generator made it: owner
/// (anatomy instance and kind), parent, world rest, translation from the
/// parent, station binding and frame. Authored joints add their authored
/// translation, orientation and constraint. Binds are translation-only, so
/// `frame` orients authoring (child offsets, limits), not the export.
pub(crate) fn joints(recipe: &Recipe, asset: &gb_rig::Asset) -> Vec<Value> {
    use gb_core::math::*;
    let lay = &asset.layout;
    let stations: BTreeMap<String, String> = lay.trunk.names.iter().cloned()
        .zip(gb_core::json::arr(recipe.get("rig"), "spine").iter().filter_map(|c| gb_core::json::s(c, "station").map(str::to_string)))
        .collect();
    asset.bones.iter().map(|b| {
        let owner = lay.anatomy.instances.iter().find(|i| i.features.iter().any(|f| f.bone == b.name));
        let parent = b.parent.map(|p| &asset.bones[p]);
        let mut v = json!({
            "id": b.name, "name": b.name, "parent": parent.map(|p| &p.name),
            "owner": owner.map(|i| json!({"uid": i.id.uid, "side": i.id.side, "kind": i.kind})),
            "rest": b.rest, "local": parent.map(|p| sub(b.rest, p.rest)).unwrap_or(b.rest),
            "station": stations.get(&b.name),
        });
        if let Some(j) = lay.skeleton.get(&b.name) {
            v["id"] = json!(j.id);
            v["authored"] = json!({"at": j.at, "frame": j.axes, "station": j.station, "constraint": j.constraint,
                "root": j.root, "mirrored": j.mirrored, "path": format!("/skeleton/joints/{}", j.source)});
            v["station"] = json!(j.station);
        }
        v
    }).collect()
}

/// Validate binding targets before skinning and baking, reporting every orphan in
/// one pass so that an agent can repair multiple edits at the same revision.
pub(crate) fn orphaned_bindings(recipe: &Recipe, layout: &gb_rig::Layout) -> Vec<Diagnostic> {
    let parents: BTreeMap<_, _> = layout
        .bones
        .iter()
        .map(|b| (b.name.as_str(), b.parent.as_deref()))
        .collect();
    let mut found = Vec::new();
    let mut missing = |code, id: &str, path, message| {
        found.push(Diagnostic::error(
            code,
            id,
            path,
            message,
            Some(json!(id)), json!({"relation":"binding target resolves in edited rig"}),
        ));
    };
    let motion = recipe.get("motion");
    for (clip, spec) in motion["clips"].as_object().into_iter().flatten() {
        for field in ["tracks", "drift"] {
            for (key, track) in spec[field].as_object().into_iter().flatten() {
                let path = format!("/motion/clips/{}/{field}/{}", pointer(clip), pointer(key));
                if let Some((name, _)) = key
                    .strip_prefix("bone:")
                    .and_then(|name| name.rsplit_once('.'))
                {
                    if !parents.contains_key(name) {
                        missing("rig.orphanTrack", name, path.clone(), "bone does not exist");
                    }
                    let mut prev = name;
                    for (i, child) in track["chain"].as_array().into_iter().flatten().enumerate() {
                        let Some(child) = child.as_str() else {
                            continue;
                        };
                        if parents.get(child) != Some(&Some(prev)) {
                            missing("rig.orphanTrack", child, format!("{path}/chain/{i}"),
                                "bone is missing or is no longer a direct child of the preceding joint");
                        }
                        prev = child;
                    }
                } else if let Some((uid, channel)) = key.rsplit_once('.') {
                    if matches!(
                        channel,
                        "hand" | "weight" | "swivel" | "hand_pitch" | "hand_yaw" | "hand_roll"
                    ) {
                        let bound = layout.limbs.iter().any(|(name, l)| {
                            (uid == name || uid == l.uid)
                                && (channel != "swivel" || l.joints.len() >= 3)
                        });
                        if !bound {
                            missing(
                                "rig.orphanTrack",
                                uid,
                                path,
                                "limb target or required joint does not exist",
                            );
                        }
                    }
                }
            }
        }
    }
    for (name, _) in recipe.get("rig")["pivots"]
        .as_object()
        .into_iter()
        .flatten()
    {
        if !parents.contains_key(name.as_str()) {
            missing(
                "rig.orphanBinding",
                name,
                format!("/rig/pivots/{}", pointer(name)),
                "pivot bone does not exist",
            );
        }
    }
    for (name, _) in recipe.get("clay")["joinFloor"].as_object().into_iter().flatten() {
        if !layout.join_bones.contains(name) {
            missing("rig.orphanBinding", name, format!("/clay/joinFloor/{}", pointer(name)),
                "clay join root does not exist");
        }
    }
    for (i, rule) in recipe.get("expectations")["deformations"].as_array().into_iter().flatten().enumerate() {
        if let Some(name) = rule["bone"].as_str().filter(|n| !parents.contains_key(n)) {
            missing(
                "rig.orphanBinding",
                name,
                format!("/expectations/deformations/{i}/bone"),
                "deformation bone does not exist",
            );
        }
    }
    let skin = recipe.get("skin");
    for (i, stroke) in skin["paint"].as_array().into_iter().flatten().enumerate() {
        for (key, name) in [
            ("bone", &stroke["bone"]),
            ("to", &stroke["to"]),
            ("region/bone", &stroke["region"]["bone"]),
            ("region/dominant", &stroke["region"]["dominant"]),
        ] {
            if let Some(name) = name.as_str() {
                if !parents.contains_key(name)
                    && !["_L", "_R"]
                        .iter()
                        .all(|side| parents.contains_key(format!("{name}{side}").as_str()))
                {
                    missing(
                        "rig.orphanBinding",
                        name,
                        format!("/skin/paint/{i}/{key}"),
                        "paint bone does not exist",
                    );
                }
            }
        }
    }
    for (i, region) in skin["diffusion"]["regions"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(name) = region["bone"].as_str().filter(|n| !parents.contains_key(n)) {
            missing(
                "rig.orphanBinding",
                name,
                format!("/skin/diffusion/regions/{i}/bone"),
                "diffusion bone does not exist",
            );
        }
    }
    found.extend(crate::touches::dangling(recipe, layout));
    found
}

pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "rig resolve" { return vec![]; }
    let mut sections=vec![("",String::from(r#"No sidecar unless editing. Initial rig resolve returns revision for this recipe and engine. --ops FILE is a JSON array of one or more edit objects; revision is passed separately with --revision SHA, not inside JSON. Or --limb UID --tip TIP.json --revision SHA is one swapTip; tip file is same value as tip below. Preview returns candidate, anatomy/binding changes, diagnostics and applicability. --out writes only applicable candidate with matching current source revision.
Each row is {op:OP,...op-specific fields}:
addPair: item limb declaration, mirror omitted or true (set true); optional index, defaults append.
swapTip: uid limb UID, tip authored object with part:prims and params, or null to remove. For a socket-seated part UID, the tip is an authored prims or blob object and the socket is preserved.
swapCore: body object {part,params}; optional spine stations and rigSpine bindings (axial core needs >=2 stations). Radial core removes spine and rig.spine. Optional mounts map directly core-mounted item UID to replacement mount object. No automatic remapping.
Also joint operations insertJoint, branch, splitJoint, reparent, mirrorJoint, detachJoint, removeJoint: see help rig resolve joints.
Ordinary recipe edits set, scale, add, remove, rename and sculpt operations are also accepted in the same array; their exact fields are in help apply (and help apply sculpt). All rows processed in order, preview refuses invalid bindings or motion; nothing written until validated."#))];
    sections.extend(crate::topology::file_help(command));
    sections
}
#[cfg(test)]
#[test]
fn file_help_resolve_uses_exact_sections() {
    let sections=file_help("rig resolve");
    assert_eq!(sections.iter().map(|s|s.0).collect::<Vec<_>>(),vec!["","joints"]);
    assert!(sections.iter().all(|s|s.1.chars().count()<4000));
}
pub fn resolve_ops(recipe: &Recipe, ops: &[Value], expected: &str) -> Result<Value> {
    ensure!(
        expected == revision(recipe)?,
        Diagnostic::error(
            "rig.stale",
            recipe.name(),
            "--revision",
            "recipe or engine revision changed",
            Some(json!(expected)), json!({"const":revision(recipe)?})
        )
    );
    ensure!(!ops.is_empty(), "rig.emptyEdit: supply at least one edit");
    let (candidate, mut changes) = crate::ops::edit_ops(&recipe.0, ops, true)?;
    let candidate = Recipe::from_value(candidate)?;
    let layout = gb_rig::layout(&candidate)?;
    let original = gb_rig::asset::draft(recipe)?;
    // The draft has its cages applied and `layout` does not.
    let before = gb_rig::layout(recipe)?;
    for change in &mut changes {
        if change["op"].as_str().is_some_and(|op| crate::topology::OPS.contains(&op)) {
            change["reach"] = crate::topology::reach(&before, &layout, &candidate.0, change);
        }
    }
    let original_bones: BTreeMap<_, _> =
        original.layout.bones.iter().map(|b| (&b.name, b)).collect();
    let next_bones: BTreeMap<_, _> = layout.bones.iter().map(|b| (&b.name, b)).collect();
    let added: Vec<_> = next_bones
        .keys()
        .filter(|b| !original_bones.contains_key(*b))
        .collect();
    let removed: Vec<_> = original_bones
        .keys()
        .filter(|b| !next_bones.contains_key(*b))
        .collect();
    let changed: Vec<_> = original_bones
        .iter()
        .filter_map(|(name, b)| {
            let new = next_bones.get(name)?;
            (b.parent != new.parent || b.position != new.position).then_some(name)
        })
        .collect();
    let changed_attachments: Vec<_> = layout
        .anatomy
        .instances
        .iter()
        .filter_map(|new| {
            let old = original
                .layout
                .anatomy
                .instances
                .iter()
                .find(|old| old.id == new.id)?;
            (old.host != new.host
                || old.socket != new.socket
                || old.transform_parent != new.transform_parent
                || old.attachment != new.attachment
                || old.direct_skin_supports != new.direct_skin_supports)
                .then_some(&new.id)
        })
        .collect();
    // Anchors of late features (membranes and volumes) that the edit moves,
    // by side.
    let mut displaced_anchors = vec![];
    let mut moved = |feature: &str, name: &str, old: Vec<&gb_rig::anchor::Anchor>, new: Vec<&gb_rig::anchor::Anchor>| {
        for (a, b) in old.into_iter().zip(new) {
            let d = gb_core::math::len(gb_core::math::sub(b.point, a.point));
            if a.path == b.path && (d > 1e-6 || a.bone != b.bone) {
                displaced_anchors.push(json!({feature: name, "anchor": b.path, "target": b.target,
                    "distance": gb_core::math::round_dp(d, 6), "bone": [a.bone, b.bone]}));
            }
        }
    };
    for m in &layout.membranes {
        let Some(old) = original.layout.membranes.iter().find(|o| o.name == m.name) else { continue };
        moved("membrane", &m.name, old.rails.iter().flatten().collect(), m.rails.iter().flatten().collect());
    }
    for v in &layout.volumes {
        let Some(old) = original.layout.volumes.iter().find(|o| o.name == v.name) else { continue };
        moved("volume", &v.name, old.anchors.iter().collect(), v.anchors.iter().collect());
    }
    let mut diagnostics = orphaned_bindings(&candidate, &layout);
    let mut edit = json!({
        "displacedAnchors": displaced_anchors,
        "schema":1,"sourceRevision":expected,"revision":revision(&candidate)?,
        "candidate":candidate.0,"changes":changes,"addedBones":added,"removedBones":removed,"changedBones":changed,"changedAttachments":changed_attachments,
        "invalidated":["mesh","skin","contacts","motion"],
    });
    if !diagnostics.is_empty() {
        edit["anatomy"] = json!(layout.anatomy);
        edit["applicable"] = json!(false);
        edit["diagnostics"] = json!(diagnostics);
        edit["pendingMeasurements"] = json!(["fitted contacts", "skin binding", "clip bake"]);
        return Ok(edit);
    }
    let asset = gb_rig::assemble_layout(&candidate, &Default::default(), layout)?;
    let mut result = graph(&candidate, &asset)?;
    if let Err(error) = gb_game::resolve_scale(&asset, &candidate, None) {
        diagnostics.push(Diagnostic::error(
            "rig.scaleIncompatible",
            candidate.name(),
            "/scale",
            error.to_string(),
            candidate.0.get("scale").cloned(), json!({"relation":"physical scale resolves for edited core"}),
        ));
    }
    let old_actions: BTreeSet<_> = actions(recipe, &original)?.into_iter().collect();
    let new_actions: BTreeSet<_> = result["actions"]
        .as_array()
        .context("missing actions")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    edit["lostActions"] = json!(old_actions.difference(&new_actions).collect::<Vec<_>>());
    edit["addedActions"] = json!(new_actions.difference(&old_actions).collect::<Vec<_>>());
    // Validate only actual selected animation. A geometry-only candidate
    // need not declare idle motion, and a hidden stock bake would both
    // impose unintended joint authority and slow the rest-edit loop.
    let selected = gb_motion::dispatch::selected_names(&candidate, None)?;
    match gb_motion::build_clips(&asset, &candidate, Some(&selected)) {
        Ok(clips) => {
            edit["validatedClips"] = json!(clips.iter().map(|c| &c.name).collect::<Vec<_>>())
        }
        Err(error) => diagnostics.push(Diagnostic::error(
            "rig.motionIncompatible",
            candidate.name(),
            "/motion",
            format!("{error:#}"),
            error.downcast_ref::<Diagnostic>().and_then(|d|serde_json::to_value(d).ok()), json!({"relation":"selected motion resolves for edited rig"}),
        )),
    }
    edit["applicable"] = json!(diagnostics.is_empty());
    edit["diagnostics"] = json!(diagnostics);
    let pending: Vec<_> = diagnostics
        .iter()
        .filter_map(|d| match d.code {
            "rig.scaleIncompatible" => Some("physical scale"),
            "rig.motionIncompatible" => Some("clip bake"),
            _ => None,
        })
        .collect();
    edit["pendingMeasurements"] = json!(pending);
    result
        .as_object_mut()
        .unwrap()
        .append(edit.as_object_mut().unwrap());
    Ok(result)
}

pub fn resolve(recipe: &Recipe, edit: Option<(&str, &Value, &str)>) -> Result<Value> {
    if let Some((uid, tip, expected)) = edit {
        let operation = json!({"op":"swapTip","uid":uid,"tip":tip});
        return resolve_ops(recipe, &[operation], expected);
    }
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let table=gb_rig::joint_limits::JointTable::new(&asset,recipe)?;
    let mut out=graph(recipe,&asset)?;
    out["jointIntents"]=json!({"scope":"Declared motion contract resolved on actual assembled joints; undeclared rotation and translation have zero range, scale defaults to one","frame":"actual translation-only bind axes, local parent-relative rotations; radians for resolved rotation bounds, recipe units for translation, factor for scale",
        "rows":table.rows.iter().map(|row|json!({"bone":row.name,"intent":row.intent,
            "effectiveRotation":row.intent.effective_rotation(),"linearSlide":row.linear_slide,"surfaceGlide":row.surface_glide,"nativeLoose":row.native_loose,"partActuators":row.part_hinges})).collect::<Vec<_>>()});
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body with no trunk: a ball with `arms` spokes.
    fn star(arms: usize, rigid: bool) -> Value {
        let shapes: Vec<Value> = std::iter::once(json!({"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.09,0.16]}))
            .chain((0..arms).map(|i| {
                let a = std::f64::consts::TAU * i as f64 / arms as f64;
                json!({"type":"cone","blend":0.05,"a":[0,0,0],"b":[0.36*a.sin(),0,0.36*a.cos()],"r":[0.08,0.035]})
            })).collect();
        json!({"part":"radial_body","params":{"arms":arms,"rigid":rigid,"shapes":shapes}})
    }

    #[test]
    fn paired_edit_is_revision_bound() {
        let mut r = Recipe(crate::bodies::walker("demo"));
        r.0["clay"]["voxel"] = json!(0.016);
        let rev = revision(&r).unwrap();
        let mut reordered = r.clone();
        reordered.0.as_object_mut().unwrap().sort_keys();
        assert_eq!(revision(&reordered).unwrap(), rev);
        let bad = resolve(&r, Some(("fore", &json!("hand_pincer"), &rev))).unwrap_err();
        let diagnostic = bad.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(diagnostic.code, "rig.unknownTip");
        assert_eq!(diagnostic.id, "fore");
        assert_eq!(diagnostic.path, "/limbs/0/tip/part");
        assert_eq!(diagnostic.received.as_ref(),Some(&json!("hand_pincer")));assert_eq!(diagnostic.allowed["const"],"prims");assert_eq!(bad.chain().filter(|cause|cause.downcast_ref::<Diagnostic>().is_some()).count(),1);
        let u = r.limbs()[0]["radii"].as_array().unwrap().last().unwrap().as_f64().unwrap();
        let tip = json!({"part":"prims","params":{"shapes":[{"type":"cone","a":([0.0,0.2,0.0].map(|x|x*u)),"b":([0.0,-0.9,0.25].map(|x|x*u)),"r":([1.0,1.25].map(|x|x*u))}],
            "contacts":{"heel":([0.0,-2.0,-0.35].map(|x|x*u)),"toe":([0.0,-2.0,0.85].map(|x|x*u))}}});
        let result = resolve(&r, Some(("fore", &tip, &rev))).unwrap();
        assert_eq!(result["candidate"]["limbs"][0]["tip"], tip);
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
        let e=resolve(&r,Some(("fore",&tip,&rev))).unwrap_err();let d=e.downcast_ref::<Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("rig.stale","--revision"));assert_eq!(d.received.as_ref(),Some(&json!(rev)));assert_eq!(d.allowed["const"],json!(revision(&r).unwrap()));
    }

    #[test]
    fn added_pair_has_stable_features_and_rebaked_motion() {
        let mut recipe = crate::bodies::walker("topology");
        recipe["clay"]["voxel"] = json!(0.021);
        recipe["motion"] = json!({"include":["idle","walk"],"clips":{"idle":{"length":1,"tracks":{}},"walk":{"length":1,"tracks":{}}}});
        let recipe = Recipe::from_value(recipe).unwrap();
        let mut middle = recipe.limbs()[0].clone();
        middle["uid"] = json!("middle");
        middle["mount"]["bind"] = json!(["r1", "r2", 0.85]);
        let preview = resolve_ops(
            &recipe,
            &[json!({"op":"addPair","item":middle})],
            &revision(&recipe).unwrap(),
        )
        .unwrap();
        assert_eq!(preview["applicable"], true, "{}", preview["diagnostics"]);
        assert_eq!(recipe.limbs().len(), 3);
        assert_eq!(preview["candidate"]["limbs"].as_array().unwrap().len(), 4);
        assert_eq!(preview["validatedClips"], json!(["idle", "walk"]));
        let graph = preview["anatomy"]["instances"].as_array().unwrap();
        let pair: Vec<_> = graph
            .iter()
            .filter(|node| node["id"]["uid"] == "middle")
            .collect();
        assert_eq!(pair.len(), 2);
        assert_eq!(pair[0]["id"]["side"], "left");
        assert_eq!(pair[1]["id"]["side"], "right");
        assert_eq!(pair[0]["features"][0]["key"], pair[1]["features"][0]["key"]);
        assert_ne!(
            pair[0]["features"][0]["bone"],
            pair[1]["features"][0]["bone"]
        );
        assert!(preview["addedBones"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b == "middle_upper_L"));
    }

    #[test]
    fn topology_preview_reports_orphaned_track_and_chain() {
        let mut recipe = crate::bodies::walker("topology");
        recipe["motion"]["clips"]["pose"] = json!({"length":1,"tracks":{
            "bone:fore_lower_L.rotation":[[0,0,0,0],[1,0,0,0]],
            "bone:fore_upper_L.rotation":{"keys":[[0,0,0,0]],"chain":["fore_lower_L"]}}});
        let recipe = Recipe::from_value(recipe).unwrap();
        let ops = [json!({"op":"set","uid":"fore","path":"joints.1","value":"changed"})];
        let preview = resolve_ops(&recipe, &ops, &revision(&recipe).unwrap()).unwrap();
        assert_eq!(preview["applicable"], false);
        let diagnostics = preview["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 2);
        assert!(diagnostics
            .iter()
            .all(|d| d["code"] == "rig.orphanTrack" && d["id"] == "fore_lower_L"));
        assert!(diagnostics
            .iter()
            .any(|d| d["path"] == "/motion/clips/pose/tracks/bone:fore_upper_L.rotation/chain/0"));
        assert!(diagnostics
            .iter()
            .any(|d| d["path"] == "/motion/clips/pose/tracks/bone:fore_lower_L.rotation"));
    }

    #[test]
    fn core_swap_moves_both_sockets_without_inventing_actions() {
        let recipe = Recipe::from_value(json!({
            "format":"globberator.recipe","name":"swap core","motion":{},"body":star(8, false),
            "clay":{"voxel":0.018},"limbs":[{"uid":"limb","generator":"chain","role":"arm",
                "mount":{"socket":"arm_1"},"segments":[[0.08,-0.03,0.01]],"radii":[0.03,0.023]}]
        }))
        .unwrap();
        let next = json!({"op":"swapCore","body":star(10, true),"mounts":{"limb":{"socket":"arm_1"}}});
        let preview = resolve_ops(&recipe, &[next], &revision(&recipe).unwrap()).unwrap();
        assert_eq!(preview["applicable"], true, "{}", preview["diagnostics"]);
        assert_eq!(
            preview["changedAttachments"],
            json!([
                {"uid":"limb","side":"left"},{"uid":"limb","side":"right"}
            ])
        );
        assert_eq!(preview["lostActions"], json!([]));
        assert_eq!(preview["validatedClips"], json!([]));
        assert!(preview["candidate"]["motion"]["include"].is_null(), "validation is not export selection");
        let pair: Vec<_> = preview["anatomy"]["instances"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["id"]["uid"] == "limb")
            .collect();
        assert_eq!(pair.len(), 2);
        assert_eq!(pair[0]["socket"], "arm_1");
        assert_eq!(pair[1]["socket"], "arm_9");
        assert!(pair.iter().all(|node| node["transformParent"] == "core"));
    }

    #[test]
    fn build_rejects_cyclic_hosts_before_meshing() {
        let mut recipe = crate::ops::new_recipe("cycle", "blank").unwrap();
        recipe["parts"] = json!([
            {"uid":"first","on":"second","part":"blob"},
            {"uid":"second","on":"first","part":"blob"}
        ]);
        let error = gb_rig::assemble(&Recipe(recipe), &Default::default())
            .err()
            .unwrap();
        let diagnostic = error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(diagnostic.code, "rig.cycle");
        assert_eq!(diagnostic.path, "/parts/0/on");
    }

    #[test]
    fn authored_children_bind_to_each_resolved_limb_side() {
        let recipe = Recipe::from_value(json!({
            "format":"globberator.recipe","body":star(10, true),
            "limbs":[{"uid":"limb","mount":{"socket":"arm_1"},
                "segments":[[0.08,-0.03,0.01]],"radii":[0.03,0.023]}],
            "parts":[{"uid":"detail","part":"blob","onLimb":"limb","at":0.25,
                "params":{"bone":true,"radii":[0.02,0.02,0.02]}}]
        }))
        .unwrap();
        let layout = gb_rig::layout(&recipe).unwrap();
        let graph = json!(layout.anatomy);
        let detail: Vec<_> = graph["instances"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["id"]["uid"] == "detail")
            .collect();
        assert_eq!(detail.len(), 2);
        for (node, side) in detail.into_iter().zip(["L", "R"]) {
            assert_eq!(node["host"]["uid"], "limb");
            assert_eq!(node["host"]["side"], node["id"]["side"]);
            assert_eq!(node["transformParent"], format!("limb_0_{side}"));
            assert_eq!(node["features"][0]["bone"], format!("detail_{side}"));
        }
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "rig resolve" => &[
            ("jointIntents", "Actual assembled joint motion contract, with sources and effective rotation, slide, glide, loose and actuator channels. Local parent-relative rotation bounds in radians; translation in recipe units; scale as a factor. Undeclared rotation/translation have zero range; undeclared scale is one."),
            ("validatedClips", "Names of selected candidate clips that baked successfully after the topology edit; empty for a valid geometry-only candidate."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
