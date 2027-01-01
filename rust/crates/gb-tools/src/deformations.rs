//! Recipe intent is scoped to one measured event, never an entire bone or clip.
//! All regions use the assembled rest pose in recipe units, even in a scaled build.
use anyhow::{ensure, Context, Result};
use gb_core::{field_fact::{FieldFact, FieldGroup}, math::*, Recipe};
use gb_motion::Clip;
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json, Value};

const EXPECTATION_FIELDS: [FieldFact; 3] = [
    FieldFact::with_example("clips", "Array of exact clip names required in the export by the clips gate; does not create animation.", r#"["idle","walk"]"#),
    FieldFact::new("views", "Legacy accepted metadata key; no runtime expectation measurement consumes it."),
    FieldFact::with_example("deformations", "Array of scoped limits (one exact clip, bone, rest sphere and kind per row). Only measured matching events qualify; omitted clip or sampler is not tested. Overlapping rules use the lowest limit, then first equal rule; an unresolved shadowed peak is not a pass.", r#"[{"clip":"walk","bone":"fore_lower_L","region":{"center":[0,0.4,0],"radius":0.05},"kind":"compression","limit":0.2}]"#),
];
const RULE_FIELDS: [FieldFact; 5] = [
    FieldFact::with_example("clip", "Required exact declared/built clip name; nonempty, no wildcard *. An excluded clip has no measured outcome.", r#""walk""#),
    FieldFact::with_example("bone", "Required exact resolved bone name, matched to the sampled event.", r#""fore_lower_L""#),
    FieldFact::with_example("region", "Required sphere in assembled rest recipe units (not posed or metre-scaled export coordinates). Only sampled event's rest anchor inside sphere can match.", r#"{"center":[0,0.4,0],"radius":0.05}"#),
    FieldFact::with_example("kind", "Required compression (maximum area loss), stretch (maximum principal stretch ratio), or fold (maximum separated ray depth). Compression/stretch use stretch check; fold uses overlap.", r#""compression""#),
    FieldFact::with_example("limit", "Required finite limit. Compression: maximum area loss in [0,1). Stretch: maximum principal stretch ratio >=1. Fold: maximum separated ray depth in metres >=0. Matching measured value <= limit passes; exceeding it is blocking.", "0.2"),
];
const REGION_FIELDS: [FieldFact; 2] = [
    FieldFact::with_example("center", "Required finite [x,y,z] center in assembled rest recipe coordinates.", "[0,0.4,0]"),
    FieldFact::with_example("radius", "Required finite positive radius in recipe units; inclusive sphere boundary.", "0.05"),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("expectations", &EXPECTATION_FIELDS),
        FieldGroup::new("expectations.deformations", &RULE_FIELDS).rows(),
        FieldGroup::new("expectations.deformations.region", &REGION_FIELDS)]
}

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
                    && (subset || clips.iter().any(|c| c.name == r.clip)
                        || recipe.get("motion")["clips"].as_object().is_some_and(|c| c.contains_key(&r.clip))),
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

    /// A frozen export was validated during its build. Without a dense
    /// diagnostic, no declaration has been sampled, even if a clip exists.
    pub(crate) fn unmeasured(recipe: &Recipe, names: &[String]) -> Value {
        let rows: Vec<_> = gb_core::json::arr(recipe.get("expectations"), "deformations").iter().enumerate().map(|(i,r)| {
            let check = if r["kind"] == "fold" { "overlap" } else { "stretch" };
            let clip = r["clip"].as_str().unwrap_or("");
            let built = names.iter().any(|n| n == clip);
            let action = if built { format!("run {check}") } else { format!("build clip {clip} and run {check}") };
            json!({"index":i,"clip":r["clip"],"bone":r["bone"],"kind":r["kind"],"limit":r["limit"],"check":check,
                "samples":null,"status":"not tested","pass":null,"reason":if built {"required check has no result for this clip"} else {"clip not built"},
                "look":format!("{} on {} in {clip}: not tested, {action}",r["kind"].as_str().unwrap_or(""),r["bone"].as_str().unwrap_or(""))})
        }).collect();
        json!({"pass":if rows.is_empty(){json!(true)}else{Value::Null},"events":[],"rules":rows})
    }

    /// A saved peak belongs to the strictest matching declaration, but also
    /// proves a violation of any other region containing that exact anchor.
    /// Peaks for a stricter overlapping rule can hide smaller peaks in the
    /// shared region. If the saved peak alone cannot settle this rule, leave
    /// it unknown rather than calling it passed.
    fn event_verdict(&self, i: usize, events: &[Value]) -> (Option<bool>, Option<usize>) {
        let r = &self.rules[i];
        let mut shadowed = None;
        for (event_index, event) in events.iter().enumerate() {
            let Some(j) = event["declaration"]["index"].as_u64().map(|n| n as usize) else { continue };
            let Some(other) = self.rules.get(j) else { continue };
            if other.clip != r.clip || other.bone != r.bone || other.kind != r.kind { continue; }
            if j == i && event["declaration"]["pass"] != true { return (Some(false), Some(event_index)); }
            let measured = event["declaration"]["measured"].as_f64();
            if measured.is_some_and(|n| n <= r.limit) { continue; }
            let inside = gb_core::json::v3k(event, "restAt")
                .is_some_and(|p| len(sub(scale(p, 1. / self.units_per_recipe), r.region.center)) <= r.region.radius);
            if inside && measured.is_some() { return (Some(false), Some(event_index)); }
            // matching() picks the lowest limit, then the first equal rule.
            let precedes = other.limit.total_cmp(&r.limit).then(j.cmp(&i)).is_lt();
            let overlap = len(sub(other.region.center, r.region.center)) <= other.region.radius + r.region.radius;
            if precedes && overlap { shadowed = Some(event_index); }
        }
        if shadowed.is_some() { (None, shadowed) } else { (Some(true), None) }
    }

    /// Judge the sampled rules, not merely the events that happened to be
    /// found. A completed sampler with no violating event is a pass under
    /// the existing matching rules; an omitted sampler or clip is unknown.
    pub fn reviewed<'a>(&self, flags: impl Iterator<Item = &'a Value>, clips: &[Clip],
                        samples: impl Fn(&Clip, &str) -> Option<usize>) -> Value {
        let mut result = summary(flags);
        let rows: Vec<_> = self.rules.iter().enumerate().map(|(i, r)| {
            let check = if r.kind == "fold" { "overlap" } else { "stretch" };
            let clip = clips.iter().find(|c| c.name == r.clip);
            let count = clip.and_then(|c| samples(c, check)).filter(|n| *n > 0);
            let (verdict, evidence) = self.event_verdict(i, result["events"].as_array().unwrap());
            let pass = if verdict == Some(false) { Some(false) } else { count.and(verdict) };
            let status = match pass { Some(true) => "passed", Some(false) => "failed", None => "not tested" };
            let mut row = json!({"index":i,"clip":r.clip,"bone":r.bone,"kind":r.kind,"limit":r.limit,
                "check":check,"samples":count,"sampleScope":"whole clip poses; matching qualifying events, not region coverage","status":status,"pass":pass});
            if let Some(index) = evidence { row["evidenceEvent"] = json!(index); }
            if pass.is_none() {
                let shadowed = count.is_some() && verdict.is_none();
                row["reason"] = json!(if clip.is_none() { "clip not built" }
                    else if shadowed { "a higher-priority overlapping declaration may hide other peaks in this region" }
                    else { "required check has no result for this clip" });
                let action = if clip.is_none() { format!("build clip {} and run {check}", r.clip) }
                    else if shadowed { format!("review the overlapping regions and their measured peaks with {check}") }
                    else { format!("run {check}") };
                row["look"] = json!(format!("{} on {} in {}: not tested, {action}", r.kind, r.bone, r.clip));
            }
            row
        }).collect();
        if rows.iter().any(|r| r["pass"] == false) {
            result["pass"] = json!(false);
        } else if result["pass"] == true && rows.iter().any(|r| r["pass"].is_null()) {
            result["pass"] = Value::Null;
        }
        result["rules"] = json!(rows);
        result
    }

    pub fn has_fold(&self, clip: &str) -> bool {
        self.rules.iter().any(|r| r.kind == "fold" && r.clip == clip)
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
    fn deformation_field_facts_use_the_typed_rule_and_region_reader() {
        assert_eq!(EXPECTATION_FIELDS.map(|f|f.key).as_slice(), &gb_rig::params::EXPECTATION_KEYS[..]);
        assert_eq!(RULE_FIELDS.map(|f|f.key).as_slice(), &gb_rig::params::DEFORMATION_KEYS[..]);
        assert_eq!(REGION_FIELDS.map(|f|f.key).as_slice(), &gb_rig::params::DEFORMATION_REGION_KEYS[..]);
        let value=|fields:&[FieldFact]| Value::Object(fields.iter().map(|f|
            (f.key.into(),serde_json::from_str(f.example.unwrap()).unwrap())).collect());
        let mut row=value(&RULE_FIELDS);
        row["region"]=value(&REGION_FIELDS);
        assert!(serde_json::from_value::<Rule>(row.clone()).is_ok());
        row["region"]["raduis"]=json!(0.1);
        assert!(serde_json::from_value::<Rule>(row).is_err());
        let mut row=value(&RULE_FIELDS);
        row["limit_extra"]=json!(0.0);
        assert!(serde_json::from_value::<Rule>(row).is_err());
    }

    #[test]
    fn overlapping_limits_use_the_actual_anchor_and_never_assume_hidden_peaks_pass() {
        let rule = |center, radius, limit| Rule {
            clip:"tuck".into(),kind:"compression".into(),bone:"paw_L".into(),
            region:Region { center, radius },limit,
        };
        // Same anchor is in both regions when expressed in recipe units.
        for scale in [0.5, 1.0] {
            let rules = Rules {
                rules:vec![rule([1.,0.,0.],0.4,0.2),rule([1.3,0.,0.],0.3,0.4),
                           rule([3.,0.,0.],0.2,0.4)],
                units_per_recipe:scale,meters_per_unit:1.,
            };
            let event = |x, measured| {
                let mut e = json!({"restAt":[x*scale,0.,0.]});
                rules.mark(&mut e,0,measured);
                e
            };
            let both = [event(1.15,0.6)];
            assert_eq!(rules.event_verdict(0,&both),(Some(false),Some(0)));
            assert_eq!(rules.event_verdict(1,&both),(Some(false),Some(0)));
            assert_eq!(rules.event_verdict(2,&both),(Some(true),None));
            let strict = [event(1.15,0.3)];
            assert_eq!(rules.event_verdict(0,&strict),(Some(false),Some(0)));
            assert_eq!(rules.event_verdict(1,&strict),(Some(true),None));
            // The retained peak is outside the looser region but its rule
            // overlaps that region. A second, unsaved peak could exceed it.
            let hidden = [event(0.8,0.6)];
            assert_eq!(rules.event_verdict(0,&hidden),(Some(false),Some(0)));
            assert_eq!(rules.event_verdict(1,&hidden),(None,Some(0)));
            assert_eq!(rules.event_verdict(2,&hidden),(Some(true),None));
            assert_eq!(rules.event_verdict(1,&[]),(Some(true),None));
        }
    }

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

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "inspect" | "check" => &[
            ("expected", "Finding within the declared deformation limit; retained as evidence, not a fault or unsampled-clear guarantee."),
            ("evidenceEvent", "Zero-based index into saved declared-deformation events array supporting a failure or unresolved overlapping rule."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
