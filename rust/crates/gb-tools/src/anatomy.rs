//! Evaluate pinned references against unscaled rest geometry and the actual rig.
use anyhow::{ensure, Context, Result};
use gb_core::{
    field_fact::{FieldFact, FieldGroup},
    math::{len, sub},
    Recipe,
};
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const ANATOMY_FIELDS: [FieldFact; 1] = [
    FieldFact::new("checks", "Nonempty array of rest-geometry or rig measurements. No anatomy object means no assertions. An explicit anatomy optimization objective uses the sum of absolute differences divided by tolerance."),
];
const CHECK_FIELDS: [FieldFact; 7] = [
    FieldFact::with_example("name", "Required nonempty unique check name.", r#""shoulder spacing""#),
    FieldFact::with_example("source", "Required nonempty reference provenance text.", r#""approved drawing""#),
    FieldFact::with_example("confidence", "Required: measured, estimated or design.", r#""design""#),
    FieldFact::with_example("target", "Required number in metric units (recipe-space length, ratio, count or profile error as applicable).", "1.0"),
    FieldFact::with_example("tolerance", "Required positive finite absolute tolerance in target units; abs(actual-target)/tolerance <= 1 passes the row.", "0.05"),
    FieldFact::with_example("required", "Boolean, default true. False still measures, reports and contributes to cost but that row alone cannot fail the overall required checks.", "false"),
    FieldFact::with_example("metric", "Required tagged metric: aspect, distance, offset, landmark_ratio, ratio, limb_count, paired_part, silhouette, coverage or width_ratio. Each accepts only its own additional fields.", r#""distance""#),
];
const METRICS: [FieldFact; 10] = [
    FieldFact::new("aspect", "metric=aspect; whole rest mesh extent on first axis divided by extent on second axis."),
    FieldFact::new("distance", "metric=distance; absolute projected or Euclidean separation of two actual rest joints in recipe units."),
    FieldFact::new("offset", "metric=offset; signed difference from first to second actual rest joint on one axis in recipe units."),
    FieldFact::new("landmark_ratio", "metric=landmark_ratio; absolute separation of two rest joints on one axis divided by the selected nonzero baseline."),
    FieldFact::new("ratio", "metric=ratio; historical named proportion divided by the rest trunk skin's Z extent excluding neck/head; unavailable or ambiguous ratio is refused."),
    FieldFact::new("limb_count", "metric=limb_count; number of assembled limb instances with the exact role."),
    FieldFact::new("paired_part", "metric=paired_part; number of sides (0–2) bearing a non-subtractive primitive of specified tag, by X bounds midpoint."),
    FieldFact::new("silhouette", "metric=silhouette; mean absolute discrepancy over 64 normalized profile values; a gap mismatch contributes 1."),
    FieldFact::new("coverage", "metric=coverage; fraction of specified points covered by nondegenerate projected rest triangles, including edge points."),
    FieldFact::new("width_ratio", "metric=width_ratio; maximum positive side extent from X=0 in a Z band divided by extent in a reference Z band; both use the same Y interval."),
];
const AXES: FieldFact = FieldFact::with_example("axes", "Required string of two distinct axis letters x, y or z in order.", r#""xy""#);
const BONES: FieldFact = FieldFact::with_example("bones", "Required exactly two resolved bone names, ordered first to second; actual rest joint coordinates.", r#"["pelvis","chest"]"#);
const ASPECT: [FieldFact; 1] = [AXES];
const DISTANCE: [FieldFact; 2] = [BONES,
    FieldFact::with_example("axis", "Optional x, y or z. Absolute projected distance in recipe units; omission or null uses Euclidean distance.", r#""z""#)];
const OFFSET: [FieldFact; 2] = [BONES,
    FieldFact::with_example("axis", "Required x, y or z; signed second-minus-first coordinate in recipe units.", r#""z""#)];
const LANDMARK_RATIO: [FieldFact; 4] = [BONES,
    FieldFact::with_example("axis", "Required x, y or z; absolute projected numerator (and reference joint span for joints baseline).", r#""z""#),
    FieldFact::with_example("baseline", "Required spine (absolute first-to-last station Z distance), withers (rest ground to trunk top), or joints (absolute span of reference pair on axis). Baseline must exceed 1e-9 recipe units.", r#""joints""#),
    FieldFact::with_example("reference", "Exactly two resolved bones, required for baseline joints; omit or null for spine/withers.", r#"["pelvis","chest"]"#)];
const RATIO: [FieldFact; 1] = [FieldFact::with_example("key", "Required historical key: withers_height, body_depth, head_length, neck_length, foreleg_height, foreleg_length, hindleg_height, hindleg_length, tail_length or ear_length. Divisor is rest trunk skin Z extent excluding head/neck. Missing, ambiguous or zero-baseline keys are refused.", r#""body_depth""#)];
const LIMB_COUNT: [FieldFact; 1] = [FieldFact::with_example("role", "Required exact assembled limb role; count per resolved limb instance (mirrored instances count separately).", r#""foreleg""#)];
const PAIRED_PART: [FieldFact; 1] = [FieldFact::with_example("tag", "Required exact non-subtractive primitive tag; counts sides with nonzero X midpoint, not number of pieces.", r#""eye""#)];
const SILHOUETTE: [FieldFact; 2] = [
    FieldFact::with_example("view", "Required front, side or top; other render cameras are not silhouette projections.", r#""side""#),
    FieldFact::new("profile", "Required 64 numbers (32 equal-width strips, top/bottom distances from silhouette top divided by silhouette width). Pair is ordered nonnegative or [-1,-1] gap; at least one nongap pair.")];
const COVERAGE: [FieldFact; 2] = [AXES,
    FieldFact::with_example("points", "Required array of 1–128 coordinate pairs in selected projection axes and recipe units. Actual value is fraction covered by projected rest triangles.", "[[0.1,0.4]]")];
const WIDTH_RATIO: [FieldFact; 4] = [
    FieldFact::with_example("side", "Required L or R; L +X extent from 0, R -X extent from 0.", r#""L""#),
    FieldFact::with_example("band", "Required two-number half-open Z interval [min,max) in recipe units for numerator; must contain positive side extent within height.", "[0.0,0.2]"),
    FieldFact::with_example("reference", "Required two-number half-open Z interval [min,max) in recipe units for denominator; must contain positive side extent within height.", "[-0.2,0.0]"),
    FieldFact::with_example("height", "Required two-number half-open Y interval [min,max) in recipe units, shared by both widths.", "[0.3,0.7]")];

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    let variants = [
        ("anatomy.checks.aspect", &ASPECT[..]), ("anatomy.checks.distance", &DISTANCE[..]),
        ("anatomy.checks.offset", &OFFSET[..]), ("anatomy.checks.landmark_ratio", &LANDMARK_RATIO[..]),
        ("anatomy.checks.ratio", &RATIO[..]), ("anatomy.checks.limb_count", &LIMB_COUNT[..]),
        ("anatomy.checks.paired_part", &PAIRED_PART[..]), ("anatomy.checks.silhouette", &SILHOUETTE[..]),
        ("anatomy.checks.coverage", &COVERAGE[..]), ("anatomy.checks.width_ratio", &WIDTH_RATIO[..]),
    ];
    let mut groups = vec![FieldGroup::new("anatomy", &ANATOMY_FIELDS), FieldGroup::new("anatomy.checks", &CHECK_FIELDS).rows(),
        FieldGroup::new("anatomy.checks", &METRICS).variants()];
    groups.extend(variants.map(|(path, fields)| FieldGroup::new(path, fields)));
    groups
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Check {
    name: String,
    source: String,
    confidence: String,
    target: f64,
    tolerance: f64,
    #[serde(default = "yes")]
    required: bool,
    #[serde(flatten)]
    metric: Metric,
}
fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(tag = "metric", rename_all = "snake_case", deny_unknown_fields)]
enum Metric {
    Aspect {
        axes: String,
    },
    Distance {
        bones: [String; 2],
        axis: Option<char>,
    },
    Offset {
        bones: [String; 2],
        axis: char,
    },
    LandmarkRatio {
        bones: [String; 2],
        axis: char,
        baseline: String,
        reference: Option<[String; 2]>,
    },
    Ratio {
        key: String,
    },
    LimbCount {
        role: String,
    },
    PairedPart {
        tag: String,
    },
    Silhouette {
        view: String,
        profile: Vec<f64>,
    },
    Coverage {
        axes: String,
        points: Vec<[f64; 2]>,
    },
    WidthRatio {
        side: String,
        band: [f64; 2],
        reference: [f64; 2],
        height: [f64; 2],
    },
}

fn axis(c: char) -> Result<usize> {
    "xyz".find(c).context("axis must be x, y or z")
}

struct Measurements<'a> {
    asset: &'a Asset,
    ratios: Option<Value>,
    profiles: HashMap<String, Vec<f64>>,
}

impl Measurements<'_> {
    fn value(&mut self, m: &Metric, check: &str, index: usize) -> Result<f64> {
        let a = self.asset;
        let joint = |name: &str| {
            a.bone(name)
                .map(|b| b.rest)
                .with_context(|| format!("missing landmark {name}"))
        };
        Ok(match m {
            Metric::Aspect { axes } => {
                ensure!(axes.chars().count() == 2, "expected two axes");
                let (lo, hi) = a.bounds();
                let span = sub(hi, lo);
                let mut chars = axes.chars();
                let i = axis(chars.next().unwrap())?;
                let j = axis(chars.next().unwrap())?;
                ensure!(
                    i != j && span[j] > 0.,
                    "invalid aspect axes or empty extent"
                );
                span[i] / span[j]
            }
            Metric::Distance { bones, axis: along } => {
                let d = sub(joint(&bones[1])?, joint(&bones[0])?);
                match along {
                    Some(c) => d[axis(*c)?].abs(),
                    None => len(d),
                }
            }
            Metric::Offset { bones, axis: c } => {
                sub(joint(&bones[1])?, joint(&bones[0])?)[axis(*c)?]
            }
            Metric::LandmarkRatio {
                bones,
                axis: c,
                baseline,
                reference,
            } => {
                let i = axis(*c)?;
                let span = |pair: &[String; 2]| -> Result<f64> {
                    Ok((joint(&pair[1])?[i] - joint(&pair[0])?[i]).abs())
                };
                let denom = match (baseline.as_str(), reference) {
                    ("joints", Some(pair)) => span(pair)?,
                    ("spine", None) => {
                        let stations = &a.layout.spine.as_ref().context("missing spine")?.stations;
                        (stations.last().context("missing spine")?.z - stations[0].z).abs()
                    }
                    ("withers", None) => self
                        .ratios
                        .get_or_insert_with(|| crate::diag::proportions(a))["ratios"]
                        ["withers_height"]["span"]
                        .as_f64()
                        .context("missing withers")?,
                    _ => anyhow::bail!(
                        "use baseline spine, withers or joints with a reference bone pair"
                    ),
                };
                ensure!(denom > 1e-9, "zero landmark baseline");
                span(bones)? / denom
            }
            Metric::Ratio { key } => {
                let p = self.ratios.get_or_insert_with(|| crate::diag::proportions(a));
                p["ratios"][key]["ratio"].as_f64().ok_or_else(|| {
                    let why = &p["unavailableRatios"][key];
                    let message = if !why.is_null() { format!("unavailable proportion {key}: {why}") }
                    else if let Some(reason) = p["legacyBaseline"]["unavailable"].as_str() {
                        format!("unknown proportion {key}: {reason}")
                    } else { format!("unknown proportion {key}") };
                    let available: Vec<_> = p["ratios"].as_object().into_iter().flatten()
                        .filter(|(_, row)| row["ratio"].as_f64().is_some())
                        .map(|(name, _)| name.as_str()).collect();
                    gb_core::diagnostic::Diagnostic::error(
                        "anatomy.unavailableRatio", check, format!("/anatomy/checks/{index}/key"),
                        message, Some(json!(key)), json!({"enum":available}))
                })?
            },
            Metric::LimbCount { role } => a
                .layout
                .limbs
                .iter()
                .filter(|(_, l)| l.role == *role)
                .count() as f64,
            Metric::PairedPart { tag } => {
                let mut sides = [false; 2];
                for p in &a.layout.primitives {
                    if !p.subtract && p.tag == *tag {
                        let x = p.bounds.min[0] + p.bounds.max[0];
                        if x.abs() > 1e-8 {
                            sides[usize::from(x > 0.)] = true;
                        }
                    }
                }
                sides.into_iter().filter(|b| *b).count() as f64
            }
            Metric::Coverage { axes, points } => {
                ensure!(
                    axes.chars().count() == 2 && (1..=128).contains(&points.len()),
                    "coverage needs two axes and 1–128 points"
                );
                let mut it = axes.chars();
                let i = axis(it.next().unwrap())?;
                let j = axis(it.next().unwrap())?;
                ensure!(i != j, "coverage needs distinct axes");
                let project = |index: u32| {
                    let k = index as usize * 3;
                    [a.positions[k + i] as f64, a.positions[k + j] as f64]
                };
                let cross = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
                    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
                };
                let covered = points
                    .iter()
                    .filter(|&&p| {
                        a.indices.chunks_exact(3).any(|tri| {
                            let (u, v, w) = (project(tri[0]), project(tri[1]), project(tri[2]));
                            if cross(u, v, w) == 0. {
                                return false;
                            }
                            let edges = [cross(u, v, p), cross(v, w, p), cross(w, u, p)];
                            edges.iter().all(|&d| d >= 0.) || edges.iter().all(|&d| d <= 0.)
                        })
                    })
                    .count();
                covered as f64 / points.len() as f64
            }
            Metric::WidthRatio {
                side,
                band,
                reference,
                height,
            } => {
                ensure!(side == "L" || side == "R", "side must be L or R");
                let extent = |z: &[f64; 2]| -> Result<f64> {
                    let mut x = 0.0_f64;
                    for p in a.positions.chunks_exact(3) {
                        if (height[0]..height[1]).contains(&(p[1] as f64))
                            && (z[0]..z[1]).contains(&(p[2] as f64))
                        {
                            x = x.max(p[0] as f64 * if side == "L" { 1. } else { -1. });
                        }
                    }
                    ensure!(x > 0., "empty width measurement band");
                    Ok(x)
                };
                extent(band)? / extent(reference)?
            }
            Metric::Silhouette { view, profile } => {
                ensure!(
                    profile.len() == 64
                        && profile
                            .chunks_exact(2)
                            .all(|v| v == [-1., -1.] || (v[0] >= 0. && v[1] >= v[0]))
                        && profile.iter().any(|v| *v >= 0.),
                    "expected 32 nonnegative top/bottom pairs or [-1,-1] gaps"
                );
                if !self.profiles.contains_key(view) {
                    self.profiles
                        .insert(view.clone(), crate::silhouette::profile(a, view)?);
                }
                profile
                    .iter()
                    .zip(&self.profiles[view])
                    .map(|(&x, &y)| {
                        if (x < 0.) != (y < 0.) {
                            1.
                        } else {
                            (x - y).abs()
                        }
                    })
                    .sum::<f64>()
                    / 64.
            }
        })
    }
}

pub fn validate(recipe: &Recipe, asset: &Asset) -> Result<Value> {
    Ok(evaluate(recipe, asset)?.0)
}

/// The scalar objective is internal to explicitly requested optimization, not a review verdict.
pub(crate) fn evaluate(recipe: &Recipe, asset: &Asset) -> Result<(Value, Option<f64>)> {
    let Some(raw) = recipe.0.get("anatomy") else {
        return Ok((json!({}), None));
    };
    let spec: Spec = serde_json::from_value(raw.clone()).context("invalid anatomy")?;
    ensure!(!spec.checks.is_empty(), "anatomy needs checks");
    let mut data = Measurements {
        asset,
        ratios: None,
        profiles: HashMap::new(),
    };
    let mut names = HashSet::new();
    let mut rows = Vec::new();
    let mut cost = 0.;
    for (i,c) in spec.checks.into_iter().enumerate() {
        ensure!(
            !c.name.trim().is_empty() && names.insert(c.name.clone()),
            gb_core::diagnostic::Diagnostic::error("anatomy.invalidName",&c.name,format!("/anatomy/checks/{i}/name"),"empty or duplicate anatomy name",Some(json!(c.name)),json!({"minLength":1,"unique":true}))
        );
        ensure!(
            !c.source.trim().is_empty()
                && matches!(c.confidence.as_str(), "measured" | "estimated" | "design"),
            "{} needs a source and measured, estimated or design confidence",
            c.name
        );
        ensure!(c.tolerance > 0., "{} needs positive tolerance", c.name);
        let actual = data
            .value(&c.metric, &c.name, i)
            .with_context(|| format!("anatomy check {}", c.name))?;
        let difference = actual - c.target;
        let error = difference.abs() / c.tolerance;
        cost += error;
        ensure!(cost.is_finite(), "invalid measurement in {}", c.name);
        rows.push(json!({"name":c.name,"source":c.source,"confidence":c.confidence,"target":c.target,"tolerance":c.tolerance,"required":c.required,"actual":actual,"difference":difference,"pass":error<=1.}));
    }
    Ok((json!({"checks":rows}), Some(cost)))
}

pub fn inspect(recipe: &Recipe, views: Vec<String>) -> Result<Value> {
    let a = gb_rig::assemble(recipe, &Default::default())?;
    let mut report = validate(recipe, &a)?;
    report["proportions"] = crate::diag::proportions(&a);
    report["configured"] = json!(recipe.0.get("anatomy").is_some());
    for view in views {
        report["profiles"][&view] = json!(crate::silhouette::profile(&a, &view)?);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metric_field_facts_roundtrip_the_typed_reader() {
        assert_eq!(ANATOMY_FIELDS.map(|f|f.key).as_slice(), &gb_rig::params::ANATOMY_KEYS[..]);
        let common = CHECK_FIELDS.iter().map(|f| (f.key.into(), serde_json::from_str(f.example.unwrap()).unwrap())).collect::<serde_json::Map<String,Value>>();
        for kind in METRICS {
            let path=format!("anatomy.checks.{}",kind.key);
            let groups=field_groups();
            let fields=groups.iter().find(|g|g.parent==path).unwrap().fields;
            let mut row=Value::Object(common.clone());
            row["metric"]=json!(kind.key);
            for f in fields {
                row[f.key]=f.example.map(|e|serde_json::from_str(e).unwrap()).unwrap_or_else(|| {
                    assert_eq!(f.key,"profile");
                    json!([0.,1.].repeat(32))
                });
            }
            let c:Check=serde_json::from_value(row.clone()).unwrap();
            let typed:&[FieldFact]=match c.metric {
                Metric::Aspect{..}=>&ASPECT, Metric::Distance{..}=>&DISTANCE, Metric::Offset{..}=>&OFFSET,
                Metric::LandmarkRatio{..}=>&LANDMARK_RATIO, Metric::Ratio{..}=>&RATIO,
                Metric::LimbCount{..}=>&LIMB_COUNT, Metric::PairedPart{..}=>&PAIRED_PART,
                Metric::Silhouette{..}=>&SILHOUETTE, Metric::Coverage{..}=>&COVERAGE,
                Metric::WidthRatio{..}=>&WIDTH_RATIO,
            };
            assert_eq!(fields,typed);
            assert!(serde_json::from_value::<Spec>(json!({"checks":[row.clone()]})).is_ok());
            row["not_a_metric_field"]=json!(true);
            assert!(serde_json::from_value::<Check>(row).is_err());
        }
    }

    #[test]
    fn landmark_limits_are_pinned_and_advisory_errors_are_visible() -> Result<()> {
        let mut recipe = Recipe::from_value(crate::bodies::walker("anatomy"))?;
        recipe.0["clay"]["voxel"] = json!(0.025);
        let a = gb_rig::assemble(&recipe, &Default::default())?;
        assert_eq!(evaluate(&recipe, &a)?, (json!({}), None));
        let mut check = json!({"metric":"distance","name":"shoulder spacing","bones":["fore_upper_L","fore_upper_R"],"target":10.0,"tolerance":0.1,"confidence":"design","source":"fixture"});
        let mut evaluate_check = |check: &Value| {
            recipe.0["anatomy"] = json!({"checks":[check]});
            evaluate(&recipe, &a)
        };
        let (required, required_cost) = evaluate_check(&check)?;
        assert!(required.get("pass").is_none() && required.get("cost").is_none());
        assert_eq!(required["checks"][0]["required"], true);
        assert_eq!(required["checks"][0]["pass"], false);
        let row = &required["checks"][0];
        assert_eq!(row["difference"].as_f64().unwrap(), row["actual"].as_f64().unwrap()-row["target"].as_f64().unwrap());
        assert_eq!(required_cost.unwrap(), (row["actual"].as_f64().unwrap()-row["target"].as_f64().unwrap()).abs()/row["tolerance"].as_f64().unwrap());
        check["required"] = json!(false);
        let (v, advisory_cost) = evaluate_check(&check)?;
        assert_eq!(required_cost, advisory_cost);
        assert!(v.get("pass").is_none() && v.get("cost").is_none());
        assert_eq!(v["checks"][0]["required"], false);
        assert_eq!(v["checks"][0]["pass"], false);
        check["bones"][1] = json!("absent");
        assert!(evaluate_check(&check).is_err());
        check["tolerance"] = json!(0);
        check["bones"][1] = json!("fore_upper_R");
        assert!(evaluate_check(&check).is_err());
        check["tolerance"] = json!(1);
        check["reqired"] = json!(true);
        assert!(evaluate_check(&check).is_err());
        Ok(())
    }
}
