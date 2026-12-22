//! Separate objects: things the creature wears, holds or lives in, such as a
//! shell or a saddle. Each is exported as a mesh of its own, named after the
//! object, on the same skeleton, so that a game can hide, drop or swap it.
use gb_gltf::{MeshData, Target};
use gb_rig::Asset;
use std::collections::HashMap;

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

fn part(m: &MeshData, name: String, object: Option<(String, usize)>, mine: &[bool]) -> MeshData {
    let keep: Vec<usize> = (0..mine.len()).filter(|&v| mine[v]).collect();
    let mut at = vec![0u32; mine.len()];
    for (i, &v) in keep.iter().enumerate() { at[v] = i as u32; }
    MeshData {
        name, object,
        positions: pick(&m.positions, &keep, 3), normals: pick(&m.normals, &keep, 3),
        colors: m.colors.as_ref().map(|c| pick(c, &keep, 3)), uvs: m.uvs.as_ref().map(|c| pick(c, &keep, 2)),
        tangents: m.tangents.as_ref().map(|c| pick(c, &keep, 4)), regions: m.regions.as_ref().map(|c| pick(c, &keep, 1)),
        joints: pick(&m.joints, &keep, 4), weights: pick(&m.weights, &keep, 4),
        indices: m.indices.chunks_exact(3).filter(|t| mine[t[0] as usize]).flatten().map(|&i| at[i as usize]).collect(),
        targets: m.targets.iter().map(|t| Target { name: t.name.clone(), positions: pick(&t.positions, &keep, 3), normals: pick(&t.normals, &keep, 3) }).collect(),
    }
}

/// Take each object out of its detail level: the creature's meshes first, in
/// order, then every object's. A surface goes with an object when all of it
/// moves with the object's bone, so skin that joins the two stays on the creature.
pub fn split(asset: &Asset, meshes: Vec<MeshData>) -> Vec<MeshData> {
    let objects = &asset.layout.objects;
    if objects.is_empty() { return meshes; }
    let carried = carried(asset);
    let (mut out, mut apart) = (vec![], vec![]);
    for (lod, m) in meshes.into_iter().enumerate() {
        let n = m.positions.len() / 3;
        // Surfaces: triangles joined where vertices share a place, whatever their UVs.
        let mut ids: HashMap<[u32; 3], usize> = HashMap::new();
        let place: Vec<usize> = m.positions.chunks_exact(3).map(|p| { let k = ids.len(); *ids.entry([p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]).or_insert(k) }).collect();
        let mut up: Vec<usize> = (0..ids.len()).collect();
        fn top(up: &mut [usize], mut x: usize) -> usize { while up[x] != x { up[x] = up[up[x]]; x = up[x]; } x }
        for t in m.indices.chunks_exact(3) {
            for k in 1..3 { let (a, b) = (top(&mut up, place[t[0] as usize]), top(&mut up, place[t[k] as usize])); up[b] = a; }
        }
        // None: nothing seen yet. Some(None): the creature's.
        let mut whose: Vec<Option<Option<usize>>> = vec![None; ids.len()];
        for v in 0..n {
            let s = top(&mut up, place[v]);
            for k in 0..4 {
                if m.weights[4 * v + k] <= 0.0 { continue; }
                let o = carried[m.joints[4 * v + k] as usize];
                whose[s] = Some(match whose[s] { None => o, Some(w) if w == o => w, _ => None });
            }
        }
        let of: Vec<Option<usize>> = (0..n).map(|v| whose[top(&mut up, place[v])].flatten()).collect();
        for (i, o) in objects.iter().enumerate() {
            let mine: Vec<bool> = of.iter().map(|x| *x == Some(i)).collect();
            if mine.iter().any(|x| *x) { apart.push(part(&m, format!("{}_LOD{lod}", o.name), Some((o.name.clone(), lod)), &mine)); }
        }
        let rest: Vec<bool> = of.iter().map(Option::is_none).collect();
        out.push(part(&m, m.name.clone(), None, &rest));
    }
    out.extend(apart);
    out
}
