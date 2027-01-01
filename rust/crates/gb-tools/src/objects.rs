//! Separate objects: things the creature wears, holds or lives in, such as a
//! shell or a saddle. Each is exported as a mesh of its own, named after the
//! object, on the same skeleton, so that a game can hide, drop or swap it.
use gb_gltf::{MeshData, Target};
use gb_rig::Asset;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The object each bone carries, if any: the nearest one above it.
fn carried(asset: &Asset) -> Vec<Option<usize>> {
    let own: Vec<Option<usize>> = asset.bones.iter().map(|b| asset.layout.objects.iter().position(|o| o.bone == b.name)).collect();
    (0..asset.bones.len()).map(|b| {
        let mut at = Some(b);
        while let Some(k) = at { if own[k].is_some() { return own[k]; } at = asset.bones[k].parent; }
        None
    }).collect()
}

fn pick<T: Copy>(from: &[T], keep: &[usize], each: usize) -> Vec<T> {
    if from.is_empty() { return vec![]; }
    keep.iter().flat_map(|&v| from[each * v..each * (v + 1)].iter().copied()).collect()
}

/// The part of a mesh made of the triangles marked `mine`, with the vertices they use.
fn part(m: &MeshData, name: String, object: Option<(String, usize)>, mine: &[bool]) -> MeshData {
    let triangles: Vec<u32> = m.indices.chunks_exact(3).zip(mine).filter(|(_, x)| **x).flat_map(|(t, _)| t.iter().copied()).collect();
    let mut at = vec![u32::MAX; m.positions.len() / 3];
    for &v in &triangles { at[v as usize] = 0; }
    let keep: Vec<usize> = (0..at.len()).filter(|&v| at[v] == 0).collect();
    for (i, &v) in keep.iter().enumerate() { at[v] = i as u32; }
    MeshData {
        name, object,
        positions: pick(&m.positions, &keep, 3), normals: pick(&m.normals, &keep, 3),
        colors: m.colors.as_ref().map(|c| pick(c, &keep, 3)), uvs: m.uvs.as_ref().map(|c| pick(c, &keep, 2)),
        tangents: m.tangents.as_ref().map(|c| pick(c, &keep, 4)), regions: m.regions.as_ref().map(|c| pick(c, &keep, 1)),
        joints: pick(&m.joints, &keep, 4), weights: pick(&m.weights, &keep, 4),
        indices: triangles.iter().map(|&v| at[v as usize]).collect(),
        targets: m.targets.iter().map(|t| Target { name: t.name.clone(), positions: pick(&t.positions, &keep, 3), normals: pick(&t.normals, &keep, 3) }).collect(),
    }
}

/// The object each source region belongs to: the one that carries the bone of
/// the part or limb it came from. Weights painted across do not change that.
/// A region from neither, such as a sheet or a volume, belongs to an object
/// when it moves with nothing else.
fn owners(asset: &Asset, carried: &[Option<usize>]) -> Vec<Option<usize>> {
    let lay = &asset.layout;
    let on = |name: &str| asset.bone_index.get(name).and_then(|&b| carried[b]);
    let mut alone: Vec<Option<Option<usize>>> = vec![None; asset.regions.len()];
    for (v, &r) in asset.region.iter().enumerate() {
        for k in 4 * v..4 * v + 4 {
            if asset.skin_weight[k] <= 0.0 { continue; }
            let (o, seen) = (carried[asset.skin_index[k] as usize], &mut alone[r as usize]);
            *seen = Some(match *seen { None => o, Some(w) if w == o => w, _ => None });
        }
    }
    asset.regions.iter().zip(alone).map(|(name, alone)| {
        if let Some(i) = lay.objects.iter().position(|o| o.name == *name) { return Some(i); }
        if let Some(p) = lay.parts.iter().find(|p| p.uid == *name) { return on(&p.bone); }
        if let Some(l) = lay.limbs.iter().find(|l| format!("{}{}", l.1.uid, l.1.suffix) == *name) { return l.1.bones.first().and_then(|b| on(b)); }
        alone.flatten()
    }).collect()
}

/// The same per-face object partition used by the exporter. Review keeps
/// explicitly separate objects distinct when welding positional seams.
fn face_owners<R: Copy + Into<u32>>(indices: &[u32], region: &[R], owner: &[Option<usize>]) -> Vec<Option<usize>> {
    indices.chunks_exact(3).map(|t| {
        let [a, b, c] = [0, 1, 2].map(|k| owner[region[t[k] as usize].into() as usize]);
        if b == c { b } else { a }
    }).collect()
}

pub(crate) fn review_face_owners(asset: &Asset) -> Vec<Option<usize>> {
    if asset.layout.objects.is_empty() { return vec![None; asset.indices.len() / 3]; }
    face_owners(&asset.indices, &asset.region, &owners(asset, &carried(asset)))
}

/// Take each object out of its detail level: the creature's meshes first, in
/// order, then every object's. Every triangle goes to one of them. Also says
/// how much of each object there is, and what else moves its skin.
pub fn split(asset: &Asset, meshes: Vec<MeshData>) -> (Vec<MeshData>, Value) {
    let objects = &asset.layout.objects;
    if objects.is_empty() || meshes.iter().any(|m| m.regions.is_none()) { return (meshes, Value::Null); }
    let carried = carried(asset);
    let owner = owners(asset, &carried);
    let mut rows: Vec<Value> = objects.iter().map(|o| json!({"name": o.name, "bone": o.bone, "triangles": []})).collect();
    let mut others = vec![(0.0f32, BTreeSet::new()); objects.len()];
    let (mut out, mut apart) = (vec![], vec![]);
    for (lod, m) in meshes.into_iter().enumerate() {
        let region = m.regions.as_ref().unwrap();
        let whose = face_owners(&m.indices, region, &owner);
        for (i, o) in objects.iter().enumerate() {
            let mine: Vec<bool> = whose.iter().map(|x| *x == Some(i)).collect();
            let count = mine.iter().filter(|x| **x).count();
            rows[i]["triangles"].as_array_mut().unwrap().push(json!(count));
            if count == 0 { continue; }
            let p = part(&m, format!("{}_LOD{lod}", o.name), Some((o.name.clone(), lod)), &mine);
            for (j, w) in p.joints.chunks_exact(4).zip(p.weights.chunks_exact(4)) {
                let away = |k: &usize| w[*k] > 0.0 && carried[j[*k] as usize] != Some(i);
                let share: f32 = (0..4).filter(away).map(|k| w[k]).sum();
                others[i].0 = others[i].0.max(share);
                others[i].1.extend((0..4).filter(away).map(|k| asset.bones[j[k] as usize].name.clone()));
            }
            apart.push(p);
        }
        let rest: Vec<bool> = whose.iter().map(Option::is_none).collect();
        out.push(part(&m, m.name.clone(), None, &rest));
    }
    for (row, (share, bones)) in rows.iter_mut().zip(others) {
        if share > 0.01 { row["alsoMovedBy"] = json!({"bones": bones, "share": (share * 1000.0).round() / 1000.0}); }
    }
    out.extend(apart);
    (out, json!(rows))
}
