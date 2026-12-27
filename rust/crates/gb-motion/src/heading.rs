//! Plan locomotion in the trunk's heading.
//!
//! The walk solver plans ground travel and footprints along world +Z. A
//! trunk may face another way. Instead of teaching every plan about
//! a heading, the clip is baked on a canonical copy of the asset turned about
//! the vertical axis to face +Z, then every track and travel sample is turned
//! back. Bones carry no rest rotation, so a turn about Y conjugates each local
//! rotation and turns each local translation; nothing else changes.
//!
//! The copy is used only when it reproduces the asset: the canonical recipe's
//! layout must equal the asset's layout turned back, bone for bone. Otherwise
//! (a trunk with world-frame mounts, say) the clip is baked as before and the
//! plan keeps its `motion.trunkHeading` warning.
use crate::clip::{Channel, Clip};
use anyhow::Result;
use gb_core::{math::*, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

/// Below this the trunk counts as facing +Z.
pub const MIN_YAW_DEG: f64 = 1.0;

/// Turn `p` about the vertical axis through the origin by `yaw` radians
/// (positive carries +Z toward +X).
pub fn turn(p: V3, yaw: f64) -> V3 {
    let (s, c) = yaw.sin_cos();
    [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]]
}

/// Yaw of the trunk at rest from tail to head, radians from +Z toward +X.
pub fn asset_yaw(asset: &Asset) -> Option<f64> {
    let names = &asset.layout.trunk.names;
    let (a, b) = (asset.bone(names.first()?)?, asset.bone(names.last()?)?);
    let d = sub(b.rest, a.rest);
    (d[0].hypot(d[2]) > 1e-9).then(|| d[0].atan2(d[2]))
}

fn has_legs(asset: &Asset) -> bool {
    asset.layout.limbs.iter().any(|(_, l)| l.role.to_ascii_lowercase().contains("leg"))
}

/// The asset and recipe turned to face +Z, and the turn that undoes it.
pub struct Canonical {
    pub asset: Asset,
    pub recipe: Recipe,
    /// The trunk's heading in radians, from +Z toward +X.
    pub yaw: f64,
}

/// The asset and recipe turned about the vertical axis by `angle` radians
/// (positive carries +Z toward +X): the mesh, bones and contacts rotate, and
/// the layout is rebuilt from the recipe with its trunk stations turned. The
/// rebuilt layout must equal the asset's layout turned, joint for joint, or
/// the turned copy would not be the same creature (a trunk whose mounts keep a
/// world frame, say) and this fails with the bone that differs.
pub fn turn_asset(asset: &Asset, recipe: &Recipe, angle: f64) -> Result<(Asset, Recipe)> {
    let mut v = recipe.0.clone();
    let stations = v.get_mut("spine").and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow::anyhow!("the recipe has no spine stations to turn"))?;
    for s in stations {
        let p = turn([s["x"].as_f64().unwrap_or(0.), 0., s["z"].as_f64().unwrap_or(0.)], angle);
        s["x"] = json!(p[0]);
        s["z"] = json!(p[2]);
    }
    // Exact-name direction references are authored in recipe-world rest
    // axes. Retain their orientation along with the turned geometry. A
    // translation box cannot be re-encoded in those fixed axes at arbitrary
    // yaw: the planner separately turns the actual resolved JointTable.
    let turn_constraint = |constraint: &mut Value| {
        for field in ["axis","forward","up"] {
            if let Some(value)=constraint.get_mut(field) {
                if let Some(direction)=gb_core::json::v3(value) { *value=json!(turn(direction,angle)); }
            }
        }
    };
    for (_, constraint) in v.pointer_mut("/rig/constraints").and_then(Value::as_object_mut).into_iter().flatten() {
        turn_constraint(constraint);
    }
    for group in v.pointer_mut("/rig/constraintGroups").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(constraint)=group.get_mut("constraint"){turn_constraint(constraint);}
    }
    for g in v.pointer_mut("/rig/glides").and_then(Value::as_object_mut).into_iter().flatten() { for lane in ["along", "across"] {
        if let Some(w) = g.1.get_mut(lane).and_then(|l| l.get_mut("way")) { if let Some(p) = gb_core::json::v3(w) { *w = json!(turn(p, angle)); } }
    } }
    for (_, clip) in v.pointer_mut("/motion/clips").and_then(Value::as_object_mut).into_iter().flatten() {
        if clip.get("rootMotion").is_none() { continue; }
        if let Ok(mut rows) = serde_json::from_value::<Vec<[f64; 5]>>(clip["rootMotion"].clone()) {
            for r in &mut rows { let p = turn([r[1],r[2],r[3]],angle); r[1..4].copy_from_slice(&p); }
            clip["rootMotion"] = json!(rows);
        }
        for op in clip.get_mut("ops").and_then(Value::as_array_mut).into_iter().flatten().filter(|o| o["op"] == "hold" && o["to"] == "scene") {
            let Some(at) = op.get_mut("at") else { continue };
            if let Ok(p) = serde_json::from_value::<V3>(at.clone()) { *at=json!(turn(p,angle)); }
            else if let Ok(mut rows) = serde_json::from_value::<Vec<[f64; 4]>>(at.clone()) {
                for r in &mut rows { let p=turn([r[1],r[2],r[3]],angle); r[1..4].copy_from_slice(&p); }
                *at=json!(rows);
            }
        }
    }
    let turned = Recipe::from_value(v)?;
    let mut layout = gb_rig::layout(&turned)?;
    // Links are written in the recipe's space, which the turned copy leaves.
    layout.links = asset.layout.links.clone();
    for l in &mut layout.links {
        for f in &mut l.follow { f.axis = turn(f.axis, angle); }
        for p in &mut l.pins { p.at = turn(p.at, angle); }
    }
    // The very same patches, so that a glide is the same distance along either.
    layout.glides = asset.layout.glides.clone();
    for g in &mut layout.glides {
        g.places.iter_mut().for_each(|p| *p = turn(*p, angle));
        g.shapes.iter_mut().flatten().for_each(|p| *p = turn(*p, angle));
    }
    // Nor do limbs a cage has moved.
    if !asset.layout.cages.is_empty() {
        for (key, l) in &mut layout.limbs {
            let Some((_, from)) = asset.layout.limbs.iter().find(|(k, _)| k == key) else { continue };
            l.joints = from.joints.iter().map(|p| turn(*p, angle)).collect();
            for (c, f) in l.contacts.iter_mut().zip(&from.contacts) { c.1 = turn(f.1, angle); }
        }
        for (p, f) in layout.primitives.iter_mut().zip(&asset.layout.primitives).filter(|p| p.0.tag == "nose") {
            if let (gb_clay::Shape::Ellipsoid { center, .. }, gb_clay::Shape::Ellipsoid { center: from, .. }) = (&mut p.shape, &f.shape) { *center = turn(*from, angle); }
        }
    }
    anyhow::ensure!(layout.bones.len() == asset.layout.bones.len(), "the turned recipe has {} bones, the asset {}", layout.bones.len(), asset.layout.bones.len());
    let tol = 1e-6 * asset.layout.spine.as_ref().map_or(1., |s| s.length().max(1.));
    for (a, b) in asset.layout.bones.iter().zip(&layout.bones) {
        let back = turn(b.position, -angle);
        anyhow::ensure!(a.name == b.name && len(sub(back, a.position)) <= tol,
            "bone {} does not follow the trunk's heading (the mounts keep a world frame); set mount.frame to \"local\"", a.name);
    }
    let rotate_f32 = |v: &[f32]| -> Vec<f32> {
        v.chunks_exact(3).flat_map(|c| turn([c[0] as f64, c[1] as f64, c[2] as f64], angle).map(|x| x as f32)).collect()
    };
    let out = Asset {
        name: asset.name.clone(),
        positions: rotate_f32(&asset.positions),
        normals: rotate_f32(&asset.normals),
        colors: asset.colors.clone(),
        indices: asset.indices.clone(),
        skin_index: asset.skin_index.clone(),
        skin_weight: asset.skin_weight.clone(),
        bones: asset.bones.iter().map(|b| gb_rig::Bone { rest: turn(b.rest, angle), ..b.clone() }).collect(),
        bone_index: asset.bone_index.clone(),
        contacts: asset.contacts.iter().map(|(k, p)| (k.clone(), turn(*p, angle))).collect(),
        layout,
        report: asset.report.clone(),
        ground: asset.ground,
        regions: asset.regions.clone(),
        region: asset.region.clone(),
        felt: asset.felt.clone(),
        shapes: asset.shapes.iter().map(|s| {
            let turned = |rows: &[[f32; 3]]| rows.iter().map(|c| turn(c.map(|x| x as f64), angle).map(|x| x as f32)).collect();
            gb_rig::asset::Shape { name: s.name.clone(), moves: turned(&s.moves), normals: turned(&s.normals) }
        }).collect(),
        lent: asset.lent.clone(),
        mesh_start: asset.mesh_start.clone(),
        unsculpted: None,
        uncaged: None,
        reshape: asset.reshape.as_ref().map(|r| r.turned(angle)),
        rests: vec![],
        rings: asset.rings.clone(),
    };
    Ok((out, turned))
}

/// The trunk's heading when it turns and has legs to plan.
fn heading_of(asset: &Asset) -> Option<f64> {
    let yaw = asset_yaw(asset)?;
    (yaw.to_degrees().abs() > MIN_YAW_DEG && has_legs(asset)).then_some(yaw)
}

/// The heading in degrees a turned trunk is planned in, `Ok(None)` when it
/// faces +Z or has no legs. An error names why it cannot be.
pub fn planned(asset: &Asset, recipe: &Recipe) -> Result<Option<f64>> {
    Ok(canonical(asset, recipe)?.map(|c| c.yaw.to_degrees()))
}

/// Turn the asset to face +Z. `Ok(None)` when it already does, or has no legs.
/// An error names why the copy cannot stand in for the asset.
pub fn canonical(asset: &Asset, recipe: &Recipe) -> Result<Option<Canonical>> {
    let Some(yaw) = heading_of(asset) else { return Ok(None) };
    let (asset, recipe) = turn_asset(asset, recipe, -yaw)?;
    Ok(Some(Canonical { asset, recipe, yaw }))
}

impl Canonical {
    /// Turn a clip baked on the canonical copy back to the trunk's heading.
    /// Fails when a scale track is not uniform: it cannot turn with the bones.
    pub fn restore(&self, clip: &mut Clip) -> Result<()> {
        for t in &mut clip.tracks {
            match &mut t.channel {
                Channel::Rotation(v) => for q in v {
                    let r = turn([q[0] as f64, q[1] as f64, q[2] as f64], self.yaw);
                    *q = [r[0] as f32, r[1] as f32, r[2] as f32, q[3]];
                },
                Channel::Translation(v) => for p in v {
                    *p = turn([p[0] as f64, p[1] as f64, p[2] as f64], self.yaw).map(|x| x as f32);
                },
                Channel::Scale(v) => anyhow::ensure!(v.iter().all(|s| (s[0] - s[1]).abs() < 1e-6 && (s[1] - s[2]).abs() < 1e-6),
                    "clip {} scales a bone unevenly, which does not turn with the trunk", clip.name),
            }
        }
        let explicit = clip.report["authoredRootMotion"] == true;
        if let Some(rows) = clip.report.get_mut("travel").and_then(Value::as_array_mut) {
            for row in rows {
                let n = gb_core::json::nums(row);
                if n.len() == 4 {
                    let p = turn([n[0], n[1], n[2]], self.yaw);
                    // The yaw column is a rotation about Y of the body's own points:
                    // they already face the heading, so it stays as recorded.
                    *row = if explicit { json!([p[0],p[1],p[2],n[3]]) } else { json!([round6(p[0]), round6(p[1]), round6(p[2]), n[3]]) };
                }
            }
        }
        // Bones have no turn of their own at rest, so a place in one turns with the trunk.
        for h in clip.report["holds"].as_array_mut().into_iter().flatten() {
            for p in h.get_mut(crate::follow::SKIN).and_then(|s| s["aim"].as_array_mut()).into_iter().flatten() { if let Some(at) = gb_core::json::v3(&p[1]) { p[1] = json!(turn(at, self.yaw)); } }
            if let Some(g) = h.get_mut(crate::follow::SKIN).and_then(|s| s.get_mut("grip")) { if let Some(p) = gb_core::json::v3(g) { *g = json!(turn(p, self.yaw)); } }
        }
        clip.report["heading"] = json!(round6(self.yaw.to_degrees()));
        Ok(())
    }
}

fn round6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
