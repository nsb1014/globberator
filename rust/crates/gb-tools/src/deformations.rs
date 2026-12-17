//! Recipe intent is scoped to one measured event, never an entire bone or clip.
//! All regions use the assembled rest pose in recipe units, even in a scaled build.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_motion::Clip;
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    center: V3,
    radius: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    clip: String,
    bone: String,
    region: Region,
    kind: String,
    limit: f64,
}

pub(crate) struct Rules {
    rules: Vec<Rule>,
    units_per_recipe: f64,
    pub meters_per_unit: f64,
}

impl Rules {
    pub fn empty() -> Self {
        Self {
            rules: vec![],
            units_per_recipe: 1.,
            meters_per_unit: 1.,
        }
    }

    pub fn read(
        recipe: &Recipe,
        asset: &Asset,
        clips: &[Clip],
        subset: bool,
        units_per_recipe: f64,
        meters_per_unit: f64,
    ) -> Result<Self> {
        let Some(raw) = recipe.get("expectations").get("deformations") else {
            return Ok(Self::empty());
        };
        let rules: Vec<Rule> =
            serde_json::from_value(raw.clone()).context("expectations.deformations")?;
        for (i, r) in rules.iter().enumerate() {
            let path = format!("expectations.deformations[{i}]");
            ensure!(
                !r.clip.trim().is_empty()
                    && !r.clip.contains('*')
                    && (subset || clips.iter().any(|c| c.name == r.clip)),
                "{path}: unknown clip {:?}",
                r.clip
            );
            ensure!(
                asset.bone_index.contains_key(&r.bone),
                "{path}: unknown bone {:?}",
                r.bone
            );
            ensure!(
                r.region.radius.is_finite()
                    && r.region.radius > 0.
                    && r.region.center.iter().all(|x| x.is_finite()),
                "{path}: expected a finite rest center and positive radius"
            );
            ensure!(r.limit.is_finite() && match r.kind.as_str(){
                "compression" => (0.0..1.).contains(&r.limit),
                "stretch"=>r.limit>=1.,
                "fold"=>r.limit>=0.,
                _=>false,
            },"{path}: use compression (maximum area loss in [0,1)), stretch (maximum ratio >=1), or fold (maximum separated ray depth in metres >=0)");
        }
        Ok(Self {
            rules,
            units_per_recipe,
            meters_per_unit,
        })
    }

    pub fn stricter(&self, clip: &str, kind: &str, default: f64) -> Vec<f64> {
        let mut limits: Vec<_> = self
            .rules
            .iter()
            .filter(|r| r.kind == kind && r.clip == clip && r.limit < default)
            .map(|r| r.limit)
            .collect();
        limits.sort_by(f64::total_cmp);
        limits.dedup();
        limits
    }
    pub fn limit(&self, i: usize) -> f64 {
        self.rules[i].limit
    }

    pub fn fold(
        &self,
        clip: &str,
        bone: &str,
        rest: V3,
        separated: impl FnOnce() -> bool,
    ) -> Option<usize> {
        self.matching(clip, bone, "fold", rest)
            .filter(|_| separated())
    }
    pub fn matching(&self, clip: &str, bone: &str, kind: &str, rest: V3) -> Option<usize> {
        let at = scale(rest, 1. / self.units_per_recipe);
        self.rules
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.kind == kind
                    && r.clip == clip
                    && r.bone == bone
                    && len(sub(at, r.region.center)) <= r.region.radius
            })
            .min_by(|(_, a), (_, b)| a.limit.total_cmp(&b.limit))
            .map(|(i, _)| i)
    }
    pub fn mark(&self, flag: &mut Value, i: usize, value: f64) {
        let rule = &self.rules[i];
        let pass = value.is_finite() && value <= rule.limit;
        flag["declaration"] =
            json!({"index":i,"kind":rule.kind,"limit":rule.limit,"measured":value,"pass":pass});
        flag["severity"] = json!(if pass { "expected" } else { "error" });
        flag["blocking"] = json!(!pass);
    }
}

pub fn summary<'a>(flags: impl Iterator<Item = &'a Value>) -> Value {
    let events: Vec<_> = flags.filter(|f| f.get("declaration").is_some()).collect();
    let pass = events.iter().all(|f| f["declaration"]["pass"] == true);
    json!({"pass":pass,"events":events})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_proven_ray_exits_match_and_strictest_overlapping_region_wins() {
        let rule = |limit| Rule {
            clip: "tuck".into(),
            kind: "fold".into(),
            bone: "paw_L".into(),
            region: Region {
                center: [1., 0., 0.],
                radius: 0.1,
            },
            limit,
        };
        let rules = Rules {
            rules: vec![rule(0.04), rule(0.01)],
            units_per_recipe: 0.5,
            meters_per_unit: 1.,
        };
        let at = [0.5, 0., 0.];
        assert_eq!(rules.fold("tuck", "paw_L", at, || false), None);
        assert_eq!(rules.fold("tuck", "paw_R", at, || true), None);
        assert_eq!(rules.fold("walk", "paw_L", at, || true), None);
        assert_eq!(rules.fold("tuck", "paw_L", [0.; 3], || true), None);
        let i = rules.fold("tuck", "paw_L", at, || true).unwrap();
        assert_eq!(i, 1);
        for (depth, level) in [(0.01, "expected"), (0.011, "error")] {
            let mut flag =
                json!({"kind":"collision","bone":"paw_L","depthOfHeight":0.1,"depth":depth});
            rules.mark(&mut flag, i, depth);
            let flags = crate::gates::clipping_flags(&json!({"clips":{"tuck":{"events":[flag]}}}));
            assert_eq!(flags[0]["severity"], level);
            assert_eq!(summary(flags.iter())["pass"], level == "expected");
        }
    }
}
