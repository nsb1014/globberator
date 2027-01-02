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

/// What a creature's skin has of them.
#[derive(Clone, Debug, Default)]
pub struct Rings {
    /// For each vertex, which of `sets` it has. Empty without any rings.
    pub on: Vec<u32>,
    /// Sets of rings, counted from 0. The first is empty. Where two rings cross, a point is on both.
    pub sets: Vec<Vec<u16>>,
    pub rows: Vec<Ring>,
}

/// Names that are lists of more joints than this are a mistake: the smaller levels have room for a few.
const JOINTS: usize = 24;
/// The most points that the cuts may add.
const POINTS: usize = 200_000;
/// More than any level has use for. Each keeps as many as it has triangles for.
const COUNT: usize = 9;

/// The bones to cut round. None if the recipe doesn't ask.
fn read(recipe: &Recipe, a: &Asset) -> Result<Option<Vec<usize>>> {
    let wrong = |at: &str, what: String, received: Option<Value>, allowed: Value| Err(err("recipe.invalidField", recipe.name(), format!("/skin/rings{at}"), what, received, allowed));
    let v = recipe.get("skin").get("rings");
    let names: Vec<&str> = match v {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(l)) if l.iter().all(Value::is_string) => l.iter().filter_map(Value::as_str).collect(),
        Some(v) => return wrong("", format!("rings is {v}"), Some(v.clone()), serde_json::json!({"type":"array","minItems":0,"items":serde_json::json!({"type":"string"})})),
    };
    let limbs = &a.layout.limbs;
    let mut bones: Vec<usize> = vec![];
    for (i, n) in names.iter().enumerate() {
        let before = bones.len();
        for (_, l) in limbs.iter().filter(|(_, l)| l.uid == **n || format!("{}{}", l.uid, l.suffix) == **n) { bones.extend(l.bones.iter().filter_map(|b| a.bone_index.get(b))); }
        if bones.len() == before { bones.extend(["", "_L", "_R"].iter().filter_map(|s| a.bone_index.get(&format!("{n}{s}")))); }
        if bones.len() == before {
            return wrong(&format!("/{i}"), format!("no bone or limb is called {n:?}"), Some(serde_json::json!(n)), serde_json::json!({"description":"existing bone or limb name"}));
        }
        if let Some(b) = bones[before..].iter().find(|b| a.bones[**b].parent.is_none()) { return wrong(&format!("/{i}"), format!("{} is the root, which has no joint above it", a.bones[*b].name), Some(serde_json::json!(n)), serde_json::json!({"description":"non-root bone"})); }
    }
    bones.sort_unstable();
    bones.dedup();
    if bones.len() > JOINTS {
        return wrong("", format!("it names {} joints, counting both sides, and {JOINTS} is the most", bones.len()), Some(serde_json::json!(bones.len())), serde_json::json!({"type":"integer","maximum":JOINTS}));
    }
    Ok(Some(bones))
}

/// A point that a cut puts on an edge: its two ends, and how far along it is.
#[derive(Clone, Copy)]
struct Mid { ends: [u32; 2], t: f32 }

pub fn apply(a: &mut Asset, recipe: &Recipe) -> Result<()> { cut(a, recipe, POINTS) }

fn cut(a: &mut Asset, recipe: &Recipe, most: usize) -> Result<()> {
    let Some(bones) = read(recipe, a)?.filter(|b| !b.is_empty()) else { return Ok(()) };
    let clay = a.mesh_start.first().copied().unwrap_or(a.vertex_count());
    // New points go in after the clay, and not after the meshes that follow it.
    let old = a.vertex_count();
    let mut positions: Vec<V3> = a.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect();
    let mut skin: Vec<([u16; 4], [f32; 4])> = (0..old).map(|v| ([0, 1, 2, 3].map(|k| a.skin_index[4 * v + k]), [0, 1, 2, 3].map(|k| a.skin_weight[4 * v + k]))).collect();
    let (meshes, mut faces): (Vec<[u32; 3]>, Vec<[u32; 3]>) = a.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).partition(|f| f[0] as usize >= clay);
    let mut mids: Vec<Mid> = vec![];
    let mut on: Vec<u32> = vec![0; old];
    let mut sets: Vec<Vec<u16>> = vec![vec![]];
    let mut known: HashMap<Vec<u16>, u32> = HashMap::from([(vec![], 0)]);
    let mut rows: Vec<Ring> = vec![];
    let parent: Vec<Option<usize>> = a.bones.iter().map(|b| b.parent).collect();
    let (lo, hi) = (0.5 / COUNT as f64, 1.0 - 0.5 / COUNT as f64);
    let hangs: BTreeMap<usize, Vec<bool>> = bones.iter().map(|b| (*b, (0..a.bones.len()).map(|x| std::iter::successors(Some(x), |x| parent[*x]).any(|x| x == *b)).collect())).collect();
    for b in &bones {
        let below = &hangs[b];
        let share = |s: &([u16; 4], [f32; 4])| (0..4).filter(|k| below[s.0[*k] as usize]).map(|k| s.1[k] as f64).sum::<f64>();
        let mut w: Vec<f64> = skin.iter().map(share).collect();
        // Only the skin that blends across the joint is gone through again for each cut.
        let (mut blend, whole): (Vec<[u32; 3]>, Vec<[u32; 3]>) = faces.into_iter().partition(|f| { let w = f.map(|v| w[v as usize]); w.iter().any(|w| *w < hi) && w.iter().any(|w| *w > lo) });
        let (first, mut around) = (rows.len(), vec![]);
        for n in 0..COUNT {
            let at = (2 * n + 1) as f64 / (2 * COUNT) as f64;
            // A point right on the line counts as past it, so that no cut has no length.
            let past = |w: f64| if (w - at).abs() < 1e-6 { 1e-6 } else { w - at };
            let id = rows.len() as u16;
            let (mut new, mut out, mut long) = (HashMap::<[u32; 2], u32>::new(), Vec::with_capacity(blend.len()), 0.0);
            for f in &blend {
                let up = f.map(|v| past(w[v as usize]) > 0.0);
                let ups = up.iter().filter(|x| **x).count();
                if ups % 3 == 0 { out.push(*f); continue; }
                let k = (0..3).find(|k| up[*k] == (ups == 1)).unwrap();
                let [o, p, q] = [f[k], f[(k + 1) % 3], f[(k + 2) % 3]];
                if mids.len() + [p, q].iter().filter(|e| !new.contains_key(&[o.min(**e), o.max(**e)])).count() > most {
                    return Err(err("recipe.invalidField", recipe.name(), "/skin/rings".into(), format!("the rings would add more than {most} points to the clay"), Some(serde_json::json!(mids.len() + [p,q].iter().filter(|e| !new.contains_key(&[o.min(**e),o.max(**e)])).count())), serde_json::json!({"type":"integer","maximum":most})));
                }
                let [r, s] = [p, q].map(|e| {
                    let ends = [o.min(e), o.max(e)];
                    *new.entry(ends).or_insert_with(|| {
                        let [x, y] = ends.map(|v| v as usize);
                        let [p, q] = [past(w[x]), past(w[y])];
                        let t = (p / (p - q)) as f32;
                        positions.push(lerp3(positions[x], positions[y], t as f64));
                        // An edge between two points of a ring is a piece of it, and so is a point on that edge.
                        let mut set: Vec<u16> = sets[on[x] as usize].iter().filter(|r| sets[on[y] as usize].contains(r)).copied().collect();
                        let mut sides: Vec<&Vec<bool>> = set.iter().map(|r| &hangs[&rows[*r as usize].bone]).collect();
                        sides.push(below);
                        skin.push(mix(&skin[x], &skin[y], t, &sides, &parent));
                        w.push(share(&skin[skin.len() - 1]));
                        set.push(id);
                        on.push(*known.entry(set).or_insert_with_key(|set| { sets.push(set.clone()); (sets.len() - 1) as u32 }));
                        mids.push(Mid { ends, t });
                        (positions.len() - 1) as u32
                    })
                });
                long += len(sub(positions[r as usize], positions[s as usize]));
                out.extend([[o, r, s], [r, p, q], [r, q, s]]);
            }
            blend = out;
            if new.is_empty() { continue; }
            around.push(long);
            rows.push(Ring { bone: *b, nth: n, of: COUNT, apart: 0.0, around: long });
        }
        // How wide the skin between the first and the last ring is, by its area.
        let area: f64 = blend.iter().filter(|f| { let m = f.iter().map(|v| w[*v as usize]).sum::<f64>() / 3.0; m > lo && m < hi })
            .map(|f| { let [p, q, r] = f.map(|v| positions[v as usize]); 0.5 * len(cross(sub(q, p), sub(r, p))) }).sum();
        let apart = area / (around.iter().sum::<f64>() / around.len().max(1) as f64).max(1e-12) / (COUNT - 1) as f64;
        for r in &mut rows[first..] { r.apart = apart; }
        faces = whole;
        faces.append(&mut blend);
    }
    a.report["skinRings"] = json!(bones.iter().map(|b| {
        let l: Vec<&Ring> = rows.iter().filter(|r| r.bone == *b).collect();
        let name = &a.bones[*b].name;
        if l.is_empty() { return json!({"bone": name, "rings": 0, "why": "no clay blends across this joint"}); }
        json!({"bone": name, "rings": l.len(), "apart": round_dp(l[0].apart, 4), "around": round_dp(l.iter().map(|r| r.around).sum::<f64>() / l.len() as f64, 4)})
    }).collect::<Vec<_>>());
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
    a.rings = Rings { on: order.iter().map(|v| on[*v]).collect(), sets, rows };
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
    a.report["vertices"] = json!(a.vertex_count());
    a.report["triangles"] = json!(a.indices.len() / 3);
    Ok(())
}

/// Rows of three with the new points' put in after the clay's.
fn fill(v: &[f32], mids: &[Mid], clay: usize, mix: impl Fn([f32; 3], [f32; 3], f32) -> [f32; 3]) -> Vec<f32> {
    let old = v.len() / 3;
    let mut all: Vec<[f32; 3]> = v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    for m in mids { all.push(mix(all[m.ends[0] as usize], all[m.ends[1] as usize], m.t)); }
    (0..clay).chain(old..all.len()).chain(clay..old).flat_map(|i| all[i]).collect()
}

/// The skin of a point between two. It can hold four bones, and of more the smallest gives its weight to the
/// nearest that goes the same way at each of the point's `rings`, given as the bones below each joint. So the
/// point stays on them.
fn mix(x: &([u16; 4], [f32; 4]), y: &([u16; 4], [f32; 4]), t: f32, rings: &[&Vec<bool>], parent: &[Option<usize>]) -> ([u16; 4], [f32; 4]) {
    let mut m: Vec<(usize, f64)> = vec![];
    for (s, by) in [(x, 1.0 - t), (y, t)] { for k in 0..4 { let (b, w) = (s.0[k] as usize, (s.1[k] * by) as f64); if w > 0.0 { match m.iter_mut().find(|e| e.0 == b) { Some(e) => e.1 += w, None => m.push((b, w)) } } } }
    m.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    while m.len() > 4 {
        let same = |a: usize, b: usize| rings.iter().all(|r| r[a] == r[b]);
        let last = (0..m.len()).rev().find(|k| m.iter().enumerate().any(|(o, e)| o != *k && same(e.0, m[*k].0)));
        let (b, w) = m.remove(last.unwrap_or(m.len() - 1));
        let to = crate::spread::nearest(b, m.iter().map(|e| e.0).enumerate().filter(|o| last.is_none() || same(o.1, b)), parent).unwrap();
        m[to].1 += w;
    }
    let all: f64 = m.iter().map(|e| e.1).sum();
    let at = |k: usize| m.get(k).map_or((0, 0.0), |e| (e.0 as u16, (e.1 / all) as f32));
    ([0, 1, 2, 3].map(|k| at(k).0), [0, 1, 2, 3].map(|k| at(k).1))
}

impl Rings {
    /// The rings that a level has of a joint, and how many points are on each. `kept` are those that it was to
    /// keep, and `source` its vertices in the full mesh. Fewer than three points go round nothing.
    pub fn level(&self, bone: usize, kept: &[bool], source: &[u32]) -> Value {
        let mut points: BTreeMap<u16, std::collections::BTreeSet<u32>> = BTreeMap::new();
        for v in source { for r in &self.sets[self.on[*v as usize] as usize] { if kept[*r as usize] && self.rows[*r as usize].bone == bone { points.entry(*r).or_default().insert(*v); } } }
        points.retain(|_, p| p.len() > 2);
        let of = self.rows.iter().filter(|r| r.bone == bone).count();
        json!({"at": points.keys().map(|r| { let r = &self.rows[*r as usize]; round_dp((2 * r.nth + 1) as f64 / (2 * r.of) as f64, 3) }).collect::<Vec<_>>(),
            "points": points.values().map(|p| p.len()).collect::<Vec<_>>(), "leftOut": of - points.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_before_it_adds_too_many_points() {
        let mut r: Value = serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
        r["clay"]["voxel"] = json!(0.03);
        let plain = crate::assemble(&Recipe::from_value(r.clone()).unwrap(), &Default::default()).unwrap();
        r["skin"]["rings"] = json!(["hind_lower"]);
        let r = Recipe::from_value(r).unwrap();
        let mut a = plain.clone();
        cut(&mut a, &r, POINTS).unwrap();
        let added = a.vertex_count() - plain.vertex_count();
        assert!(added > 50);
        for most in [0, added / 2, added - 1] {
            let mut b = plain.clone();
            let e=cut(&mut b,&r,most).unwrap_err();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("recipe.invalidField","/skin/rings"));
            assert!(d.received.as_ref().unwrap().as_u64().unwrap()>most as u64);
            assert_eq!(d.allowed,serde_json::json!({"type":"integer","maximum":most}));
            assert!(b.positions == plain.positions && b.indices == plain.indices);
        }
        cut(&mut plain.clone(), &r, added).unwrap();
    }
}
