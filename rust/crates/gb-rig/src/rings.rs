//! `skin.rings`: edges that run round a joint, as a modeler lays them, so that a bend folds
//! between them.
//!
//! Skin moves by how much of it goes with the bone below the joint, so the lines along which
//! that share is even are the ones that turn as one. The skin is cut along a few of them. That
//! moves nothing: each new point lies on an edge that was there, with a mix of its two ends. What
//! it does is for the detail levels, which may take triangles away along a ring but not across it.
use crate::{glide::Lent, sculpt::err, Asset};
use anyhow::Result;
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// One of `of` rings round a joint, the `nth` from its far side. `apart` is about how far it is
/// to the next, and `around` how long it is.
#[derive(Clone, Copy, Debug)]
pub struct Ring { pub bone: usize, pub nth: usize, pub of: usize, pub apart: f64, pub around: f64 }

/// More than any level has use for. Each keeps as many as it has triangles for.
const COUNT: usize = 9;

/// The bones to cut round. None if the recipe doesn't ask.
fn read(recipe: &Recipe, a: &Asset) -> Result<Option<Vec<usize>>> {
    let wrong = |at: &str, what: String, fix: &str| Err(err("recipe.invalidField", recipe.name(), format!("/skin/rings{at}"), what, fix));
    let v = recipe.get("skin").get("rings");
    let names: Vec<&str> = match v {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(l)) if l.iter().all(Value::is_string) => l.iter().filter_map(Value::as_str).collect(),
        Some(v) => return wrong("", format!("rings is {v}"), "Give a list of the joints that bend far, such as [\"arm_0\", \"hind_1\"]"),
    };
    let limbs = &a.layout.limbs;
    let mut bones: Vec<usize> = vec![];
    for (i, n) in names.iter().enumerate() {
        let before = bones.len();
        for (_, l) in limbs.iter().filter(|(_, l)| l.uid == **n || format!("{}{}", l.uid, l.suffix) == **n) { bones.extend(l.bones.iter().filter_map(|b| a.bone_index.get(b))); }
        if bones.len() == before { bones.extend(["", "_L", "_R"].iter().filter_map(|s| a.bone_index.get(&format!("{n}{s}")))); }
        if bones.len() == before {
            return wrong(&format!("/{i}"), format!("no bone or limb is called {n:?}"), &format!("Bones are {}. Leave out _L and _R for both sides", a.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")));
        }
        if let Some(b) = bones[before..].iter().find(|b| a.bones[**b].parent.is_none()) { return wrong(&format!("/{i}"), format!("{} is the root, which has no joint above it", a.bones[*b].name), "Name the bone below the joint that bends"); }
    }
    bones.sort_unstable();
    bones.dedup();
    Ok(Some(bones))
}

/// A point that a cut puts on an edge: its two ends, and how far along it is.
#[derive(Clone, Copy)]
struct Mid { ends: [u32; 2], t: f32 }

pub fn apply(a: &mut Asset, recipe: &Recipe) -> Result<()> {
    let Some(bones) = read(recipe, a)? else { return Ok(()) };
    let clay = a.mesh_start.first().copied().unwrap_or(a.vertex_count());
    // New points go in after the clay, and not after the meshes that follow it.
    let old = a.vertex_count();
    let mut positions: Vec<V3> = a.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect();
    let mut skin: Vec<([u16; 4], [f32; 4])> = (0..old).map(|v| ([0, 1, 2, 3].map(|k| a.skin_index[4 * v + k]), [0, 1, 2, 3].map(|k| a.skin_weight[4 * v + k]))).collect();
    let (meshes, mut faces): (Vec<[u32; 3]>, Vec<[u32; 3]>) = a.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).partition(|f| f[0] as usize >= clay);
    let mut mids: Vec<Mid> = vec![];
    let mut on: Vec<u16> = vec![0; old];
    let mut rows: Vec<Ring> = vec![];
    let parent: Vec<Option<usize>> = a.bones.iter().map(|b| b.parent).collect();
    for b in bones {
        let below: Vec<bool> = (0..a.bones.len()).map(|x| std::iter::successors(Some(x), |x| a.bones[*x].parent).any(|x| x == b)).collect();
        let share = |s: &([u16; 4], [f32; 4])| (0..4).filter(|k| below[s.0[*k] as usize]).map(|k| s.1[k] as f64).sum::<f64>();
        let (first, mut around) = (rows.len(), vec![]);
        for n in 0..COUNT {
            let at = (2 * n + 1) as f64 / (2 * COUNT) as f64;
            // A point right on the line counts as past it, so that no cut has no length.
            let w: Vec<f64> = skin.iter().map(|s| share(s) - at).map(|w| if w.abs() < 1e-6 { 1e-6 } else { w }).collect();
            let id = (rows.len() + 1) as u16;
            let (mut new, mut out, mut long) = (HashMap::<[u32; 2], u32>::new(), Vec::with_capacity(faces.len()), 0.0);
            for f in &faces {
                let up = f.map(|v| w[v as usize] > 0.0);
                let ups = up.iter().filter(|x| **x).count();
                if ups % 3 == 0 { out.push(*f); continue; }
                let k = (0..3).find(|k| up[*k] == (ups == 1)).unwrap();
                let [o, p, q] = [f[k], f[(k + 1) % 3], f[(k + 2) % 3]];
                let [r, s] = [p, q].map(|e| {
                    let ends = [o.min(e), o.max(e)];
                    *new.entry(ends).or_insert_with(|| {
                        let [x, y] = ends.map(|v| v as usize);
                        let t = (w[x] / (w[x] - w[y])) as f32;
                        positions.push(lerp3(positions[x], positions[y], t as f64));
                        skin.push(mix(&skin[x], &skin[y], t, &parent));
                        on.push(id);
                        mids.push(Mid { ends, t });
                        (positions.len() - 1) as u32
                    })
                });
                long += len(sub(positions[r as usize], positions[s as usize]));
                out.extend([[o, r, s], [r, p, q], [r, q, s]]);
            }
            faces = out;
            if new.is_empty() { continue; }
            around.push(long);
            rows.push(Ring { bone: b, nth: n, of: COUNT, apart: 0.0, around: long });
        }
        // How wide the skin between the first and the last ring is, by its area.
        let (lo, hi) = (0.5 / COUNT as f64, 1.0 - 0.5 / COUNT as f64);
        let area: f64 = faces.iter().filter(|f| { let m = f.iter().map(|v| share(&skin[*v as usize])).sum::<f64>() / 3.0; m > lo && m < hi })
            .map(|f| { let [p, q, r] = f.map(|v| positions[v as usize]); 0.5 * len(cross(sub(q, p), sub(r, p))) }).sum();
        let apart = area / (around.iter().sum::<f64>() / around.len().max(1) as f64).max(1e-12) / (COUNT - 1) as f64;
        for r in &mut rows[first..] { r.apart = apart; }
    }
    let added = mids.len();
    if added == 0 { return Ok(()); }

    let place = |v: u32| if (v as usize) < clay { v } else if (v as usize) < old { v + added as u32 } else { (v as usize - old + clay) as u32 };
    let lay = |v: &[f32]| -> Vec<f32> { fill(v, &mids, clay, |x, y, t| [0, 1, 2].map(|k| x[k] * (1.0 - t) + y[k] * t)) };
    a.positions = lay(&a.positions);
    a.colors = lay(&a.colors);
    a.normals = lay(&a.normals);
    for n in a.normals[3 * clay..3 * (clay + added)].chunks_exact_mut(3) { let m = norm([n[0] as f64, n[1] as f64, n[2] as f64]); for k in 0..3 { n[k] = m[k] as f32; } }
    let order: Vec<usize> = (0..clay).chain(old..old + added).chain(clay..old).collect();
    a.skin_index = order.iter().flat_map(|v| skin[*v].0).collect();
    a.skin_weight = order.iter().flat_map(|v| skin[*v].1).collect();
    a.rings = order.iter().map(|v| on[*v]).collect();
    // Which part a point belongs to, or to whom its skin was lent, goes by its nearer end.
    let mut near: Vec<u32> = (0..old as u32).collect();
    for m in &mids { near.push(near[m.ends[usize::from(m.t > 0.5)] as usize]); }
    a.region = order.iter().map(|v| a.region[near[*v] as usize]).collect();
    if !a.rests.is_empty() { let mut r = a.rests.clone(); for m in &mids { r.push(lerp3(r[m.ends[0] as usize], r[m.ends[1] as usize], m.t as f64)); } a.rests = order.iter().map(|v| r[*v]).collect(); }
    for s in &mut a.shapes {
        for v in [&mut s.moves, &mut s.normals].into_iter().filter(|v| !v.is_empty()) {
            for m in &mids { let [x, y] = m.ends.map(|e| v[e as usize]); v.push([0, 1, 2].map(|k| x[k] * (1.0 - m.t) + y[k] * m.t)); }
            *v = order.iter().map(|i| v[*i]).collect();
        }
    }
    if !a.lent.is_empty() {
        let mut all: Vec<BTreeMap<(u16, u16), f32>> = vec![BTreeMap::new(); old + added];
        for l in &a.lent { *all[l.vertex as usize].entry((l.from, l.to)).or_default() += l.part; }
        for (i, m) in mids.iter().enumerate() { for (e, s) in m.ends.iter().zip([1.0 - m.t, m.t]) { for (k, p) in all[*e as usize].clone() { *all[old + i].entry(k).or_default() += p * s; } } }
        a.lent = order.iter().enumerate().flat_map(|(to, v)| all[*v].iter().map(move |(k, p)| Lent { vertex: to as u32, from: k.0, to: k.1, part: *p })).collect();
    }
    for m in &mut a.mesh_start { *m += added; }
    a.indices = faces.iter().chain(&meshes).flatten().map(|v| place(*v)).collect();
    let mut by: BTreeMap<usize, Vec<&Ring>> = BTreeMap::new();
    for r in &rows { by.entry(r.bone).or_default().push(r); }
    a.report["skinRings"] = json!(by.iter().map(|(b, l)| json!({"bone": a.bones[*b].name, "rings": l.len(), "apart": round_dp(l[0].apart, 4), "around": round_dp(l.iter().map(|r| r.around).sum::<f64>() / l.len() as f64, 4)})).collect::<Vec<_>>());
    a.report["vertices"] = json!(a.vertex_count());
    a.report["triangles"] = json!(a.indices.len() / 3);
    a.ring_rows = rows;
    Ok(())
}

/// Rows of three with the new points' put in after the clay's.
fn fill(v: &[f32], mids: &[Mid], clay: usize, mix: impl Fn([f32; 3], [f32; 3], f32) -> [f32; 3]) -> Vec<f32> {
    let old = v.len() / 3;
    let mut all: Vec<[f32; 3]> = v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    for m in mids { all.push(mix(all[m.ends[0] as usize], all[m.ends[1] as usize], m.t)); }
    (0..clay).chain(old..all.len()).chain(clay..old).flat_map(|i| all[i]).collect()
}

/// The skin of a point between two. Four bones at most can hold it, and a limb keeps its share.
fn mix(x: &([u16; 4], [f32; 4]), y: &([u16; 4], [f32; 4]), t: f32, parent: &[Option<usize>]) -> ([u16; 4], [f32; 4]) {
    let mut m: Vec<(usize, f64)> = vec![];
    for (s, by) in [(x, 1.0 - t), (y, t)] { for k in 0..4 { let (b, w) = (s.0[k] as usize, (s.1[k] * by) as f64); if w > 0.0 { match m.iter_mut().find(|e| e.0 == b) { Some(e) => e.1 += w, None => m.push((b, w)) } } } }
    let m = crate::spread::four(m, parent);
    let all: f64 = m.iter().map(|e| e.1).sum();
    let at = |k: usize| m.get(k).map_or((0, 0.0), |e| (e.0 as u16, (e.1 / all) as f32));
    ([0, 1, 2, 3].map(|k| at(k).0), [0, 1, 2, 3].map(|k| at(k).1))
}
