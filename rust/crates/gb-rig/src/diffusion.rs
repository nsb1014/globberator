//! Primitive ownership anchors a Jacobi diffusion over mesh edges. Each
//! shell has a separate field and isolated pieces share no neighbours.
use crate::skin::{write_influences, Skin};
use anyhow::{ensure, Context, Result};
use gb_clay::{Owner, Prim};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use gb_core::field_fact::{FieldFact,FieldGroup};
pub(crate) const DIFFUSION_FIELDS: [FieldFact;4] = [
    FieldFact::new("iterations","Integer 1..256, default 8."),
    FieldFact::new("strength","Blend neighbor weights 0..1, default 1."),
    FieldFact::new("anchor","Retain automatic ownership weight 0..1, default 0.15."),
    FieldFact::new("regions","Optional list of per-bone overrides, no duplicate names."),
];
pub(crate) const DIFFUSION_REGION_FIELDS: [FieldFact;3] = [
    FieldFact::new("bone","Exact existing bone name; unique in list."),
    FieldFact::new("strength","0..1, defaults global diffusion strength."),
    FieldFact::new("anchor","0..1, defaults global diffusion anchor."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> { vec![
    FieldGroup::new("skin.diffusion",&DIFFUSION_FIELDS),
    FieldGroup::new("skin.diffusion.regions",&DIFFUSION_REGION_FIELDS).rows(),
] }
#[cfg(test)]
mod field_tests {
    use super::*;
    #[test]
    fn diffusion_facts_match_strict_serde_fields() {
        let s: Settings = serde_json::from_value(serde_json::json!({"regions":[{"bone":"tail"}]})).unwrap();
        let v = serde_json::to_value(s).unwrap();
        for (row, facts) in [(&v, DIFFUSION_FIELDS.as_slice()), (&v["regions"][0], DIFFUSION_REGION_FIELDS.as_slice())] {
            let names: std::collections::BTreeSet<_> = row.as_object().unwrap().keys().map(String::as_str).collect();
            assert_eq!(names, facts.iter().map(|f|f.key).collect::<std::collections::BTreeSet<_>>());
        }
        assert!(serde_json::from_value::<Settings>(serde_json::json!({"mystery":true})).is_err());
    }
}

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
struct Settings {
    iterations: Option<usize>,
    strength: Option<f64>,
    anchor: Option<f64>,
    #[serde(default)]
    regions: Vec<Region>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Region {
    bone: String,
    strength: Option<f64>,
    anchor: Option<f64>,
}

#[derive(Clone, Copy)]
struct Control {
    strength: f64,
    anchor: f64,
}

impl Control {
    fn new(strength: f64, anchor: f64) -> Result<Self> {
        ensure!(
            (0.0..=1.0).contains(&anchor) && (0.0..=1.0).contains(&strength),
            "skin.diffusion strength and anchor must be in 0..1"
        );
        Ok(Self { strength, anchor })
    }
}

pub(crate) struct Diffusion {
    iterations: usize,
    by_bone: Vec<Control>,
}

#[derive(Clone, Copy, Default)]
struct Weights {
    bone: [u16; 4],
    weight: [f32; 4],
}

impl Weights {
    fn contribute(&self, acc: &mut Vec<(u16, f64)>, share: f64) {
        if share == 0.0 {
            return;
        }
        for (b, w) in self.bone.into_iter().zip(self.weight) {
            if w <= 0.0 {
                continue;
            }
            let amount = f64::from(w) * share;
            if let Some(e) = acc.iter_mut().find(|e| e.0 == b) {
                e.1 += amount;
            } else {
                acc.push((b, amount));
            }
        }
    }

    fn top(acc: &mut [(u16, f64)]) -> Self {
        // Keep the work buffers at four lanes, just like the exported skin.
        acc.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let sum: f64 = acc.iter().take(4).map(|x| x.1).sum();
        let mut result = Self::default();
        for (k, &(b, w)) in acc.iter().take(4).enumerate() {
            result.bone[k] = b;
            result.weight[k] = (w / sum) as f32;
        }
        result
    }
}

impl Diffusion {
    pub fn parse(spec: &Value, index: &HashMap<String, usize>) -> Result<Self> {
        let s: Settings = serde_json::from_value(spec.clone()).context("skin.diffusion")?;
        let iterations = s.iterations.unwrap_or(8);
        ensure!(
            (1..=256).contains(&iterations),
            "skin.diffusion.iterations must be in 1..256"
        );
        let default = Control::new(s.strength.unwrap_or(1.0), s.anchor.unwrap_or(0.15))?;
        let mut by_bone = vec![default; index.len()];
        let mut seen = HashSet::new();
        for r in s.regions {
            let &i = index
                .get(&r.bone)
                .with_context(|| format!("skin.diffusion.regions: no bone {}", r.bone))?;
            ensure!(
                seen.insert(i),
                "skin.diffusion.regions: duplicate bone {}",
                r.bone
            );
            by_bone[i] = Control::new(
                r.strength.unwrap_or(default.strength),
                r.anchor.unwrap_or(default.anchor),
            )?;
        }
        Ok(Self {
            iterations,
            by_bone,
        })
    }

    pub fn apply(
        &self,
        positions: &[f32],
        triangles: &[u32],
        prims: &[Prim],
        index: &HashMap<String, usize>,
        skin: &mut Skin,
        // How many times the clay under each vertex was halved; empty where none was.
        levels: &[u8],
        transfer: Option<&crate::skin::Transfer>,
    ) -> Result<()> {
        let n = positions.len() / 3;
        // A subtractive shape cuts a surface but cannot own its skin. Test
        // all additive candidates, even across gaps wider than weightFalloff.
        // With pruning, seed only from primitives in regions connected to
        // the vertex's own.
        let prune = transfer.filter(|t| t.prune);
        let nearest = &skin.nearest;
        let seeds: Vec<Weights> = positions
            .par_chunks_exact(3)
            .enumerate()
            .map(|(vi, v)| -> Result<_> {
                let p = [v[0] as f64, v[1] as f64, v[2] as f64];
                let own = prune.and_then(|t| nearest.get(vi).and_then(|&k| t.regions.get(k as usize)).copied());
                let mut best = f64::INFINITY;
                let mut owner = None;
                for (i, q) in prims.iter().enumerate() {
                    if q.subtract || matches!(q.owner, Owner::None) {
                        continue;
                    }
                    if let (Some(t), Some(a), Some(&b)) = (prune, own, prune.and_then(|t| t.regions.get(i))) {
                        if !t.ok(a, b) { continue; }
                    }
                    let d = q.sdf(p);
                    if d < best {
                        best = d;
                        owner = Some(&q.owner);
                    }
                }
                let mut seed = Weights::default();
                match owner {
                    Some(Owner::Bone(name)) => {
                        seed.bone[0] = *index
                            .get(name)
                            .with_context(|| format!("skin.diffusion: no bone {name}"))?
                            as u16;
                        seed.weight[0] = 1.;
                    }
                    Some(Owner::Weights(f)) => {
                        write_influences(&f(p), index, &mut seed.bone, &mut seed.weight)?
                    }
                    _ => anyhow::bail!("skin.diffusion: no additive primitive owns {p:?}"),
                }
                ensure!(seed.weight[0] > 0., "skin.diffusion: empty seed at {p:?}");
                Ok(seed)
            })
            .collect::<Result<_>>()?;

        let mut neighbours = crate::skin::neighbours(n, triangles);
        // With `skin.transfer: "connected"` weights spread only between
        // vertices whose regions the connection graph links.
        if let Some(t) = transfer.filter(|t| t.prune) {
            let region: Vec<Option<u32>> = skin.nearest.iter().map(|&k| t.regions.get(k as usize).copied()).collect();
            for (v, near) in neighbours.iter_mut().enumerate() {
                near.retain(|&u| match (region[v], region[u]) { (Some(a), Some(b)) => t.ok(a, b), _ => true });
            }
        }
        // Each bone may only reach regions connected to one it owns clay in,
        // so weight cannot hop from one appendage across the body to another.
        let bone_ok: Option<Vec<Vec<bool>>> = prune.map(|t| {
            let regions = t.allowed.len();
            let mut owns = vec![std::collections::BTreeSet::new(); index.len()];
            for (q, &r) in prims.iter().zip(t.regions) {
                if let Owner::Bone(b) = &q.owner {
                    if let Some(&i) = index.get(b) { owns[i].insert(r); }
                }
            }
            owns.iter().map(|o| (0..regions as u32).map(|a| o.is_empty() || o.iter().any(|&r| t.ok(a, r))).collect()).collect()
        });
        let vertex_region: Vec<Option<u32>> = match prune {
            Some(t) => nearest.iter().map(|&k| t.regions.get(k as usize).copied()).collect(),
            None => vec![None; n],
        };
        let allowed = |v: usize, b: u16| match (&bone_ok, vertex_region[v]) {
            (Some(ok), Some(a)) => ok.get(b as usize).and_then(|r| r.get(a as usize)).copied().unwrap_or(true),
            _ => true,
        };
        let mut current = seeds.clone();
        let mut next = vec![Weights::default(); n];
        let step = |v: usize, current: &[Weights], steps: u32, acc: &mut Vec<(u16, f64)>| -> Weights {
                    let seed = seeds[v];
                    let anchor = self.by_bone[seed.bone[0] as usize].anchor;
                    let near = &neighbours[v];
                    if near.is_empty() || anchor == 1.0 { return seed; }
                    // The steps of one pass together hold on to the seed as one would.
                    let anchor = if steps == 1 { anchor } else { 1.0 - (1.0 - anchor).powf(1.0 / steps as f64) };
                    acc.clear();
                    seed.contribute(acc, anchor);
                    let share = (1.0 - anchor) / (near.len() + 1) as f64;
                    current[v].contribute(acc, share);
                    for &u in near {
                        current[u].contribute(acc, share);
                    }
                    if bone_ok.is_some() {
                        acc.retain(|e| allowed(v, e.0));
                        if acc.is_empty() { return seed; }
                    }
                    Weights::top(acc)
        };
        for _ in 0..self.iterations {
            if !levels.is_empty() { crate::detail::pass(levels, &mut current, |v, now, steps| step(v, now, steps, &mut Vec::new())); continue; }
            next.par_iter_mut().enumerate().for_each_init(Vec::new, |acc, (v, out)| *out = step(v, &current, 1, acc));
            std::mem::swap(&mut current, &mut next);
        }
        // Blend only at the end. Mixing proximity weights into every pass
        // would propagate unwanted influences across disconnected surfaces.
        let mut acc = Vec::new();
        for (v, seed) in seeds.iter().enumerate() {
            let strength = self.by_bone[seed.bone[0] as usize].strength;
            if strength == 0. {
                continue;
            }
            let ids = &mut skin.index[4 * v..4 * v + 4];
            let weights = &mut skin.weight[4 * v..4 * v + 4];
            let mut out = current[v];
            if strength < 1. {
                let original = Weights {
                    bone: ids[..].try_into().unwrap(),
                    weight: weights[..].try_into().unwrap(),
                };
                acc.clear();
                original.contribute(&mut acc, 1. - strength);
                out.contribute(&mut acc, strength);
                out = Weights::top(&mut acc);
            }
            ids.copy_from_slice(&out.bone);
            weights.copy_from_slice(&out.weight);
        }
        Ok(())
    }
}
