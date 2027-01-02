//! Local coordinate search over existing recipe controls. All evaluations use
//! the same diagnostics as the review tools. See globberator help optimize.
use crate::{diag, rom};
use anyhow::{ensure, Context, Result};
use gb_core::Recipe;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, io::Write, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    #[serde(default)]
    draft: bool,
    variables: Vec<Variable>,
    objectives: Vec<Objective>,
    #[serde(default = "default_rounds")]
    rounds: u32,
}

#[cfg(test)]
const SEARCH_EXAMPLE: &str = r#"{"variables":[{"path":"/limbs/0/rootOffset/1","min":-0.05,"max":0.05}],"objectives":[{"metric":"collision","name":"walk","weight":1,"max_error":0.01}],"rounds":2}"#;

pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "optimize" { return vec![]; }
    vec![("",format!("--spec JSON object (strict keys):\ndraft: Boolean default false; true uses study objectives only, without mesh assembly.\nvariables: 1..16 unique {{path:POINTER,min:NUMBER,max:NUMBER}} objects. path JSON Pointer to existing numeric recipe control; finite min<max, initial inside. Anatomy references, clay.voxel/smoothing, motion.fps, version and final bone/samples/iterations fields fixed.\nobjectives: nonempty array {{metric:METRIC,name?:NAME,target?:NUMBER,weight?:NUMBER,max_error?:NUMBER}}. target positive for ratio, zero (default) otherwise. weight default 1, >=0; zero requires max_error. max_error nonnegative optional hard absolute-error threshold, prohibited for advisory study. Hard violations rank before weighted absolute error.\nrounds: integer 1..12, default 3. Required anatomy checks always enforced on assembled candidates.\nMetrics and name: ratio — measured diagnostic ratio name; volume_loss — bone worst absolute volume loss; surface_fold — bone worst fold share; collision/ground — clip name, max depth divided by asset height (ground needs grounded clip); rest_fusion — largest fused reach/height, no name; anatomy — embedded recipe checks cost, no name; study — relative study JSON path; reference — relative LOCK.json#SOURCE, calibrated non-held-out source, 1 minus mask IoU. Only rest_fusion and anatomy omit name."))]
}
#[cfg(test)]
#[test]
fn file_help_optimize_example_matches_parser() {
    let input:Value=serde_json::from_str(SEARCH_EXAMPLE).unwrap();
    let recipe=Recipe(json!({"limbs":[{"rootOffset":[0,0,0]}]}));
    assert!(Spec::parse(&recipe,&input).is_ok());
    assert!(file_help("optimize")[0].1.chars().count()<4000);
}
fn default_rounds() -> u32 {
    3
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variable {
    path: String,
    min: f64,
    max: f64,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Metric {
    Ratio,
    VolumeLoss,
    SurfaceFold,
    Collision,
    Ground,
    RestFusion,
    Anatomy,
    Study,
    /// One minus a reference view's mask IoU, from `LOCK.json#SOURCE`.
    Reference,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Objective {
    metric: Metric,
    #[serde(default)]
    name: String,
    #[serde(default)]
    target: f64,
    #[serde(default = "one")]
    weight: f64,
    max_error: Option<f64>,
    // Read once per search so every candidate sees the same observations.
    #[serde(skip)]
    study: Option<Value>,
}

fn one() -> f64 {
    1.0
}

impl Spec {
    fn load_studies(&mut self, spec_dir: Option<&Path>) -> Result<()> {
        for o in self.objectives.iter_mut().filter(|o| o.metric == Metric::Reference) {
            let base = spec_dir.context("reference objectives need the directory of the search spec")?;
            let (file, source) = o.name.split_once('#').context("a reference objective is named LOCK.json#SOURCE")?;
            ensure!(Path::new(file).is_relative(), "expected a lock path relative to the search spec: {file}");
            let path = base.join(file);
            let lock: Value = serde_json::from_slice(&gb_core::file_access::read_data(&path).with_context(|| format!("reading lock {}", path.display()))?)?;
            ensure!(lock["sources"][source]["status"] == "calibrated", "reference source {source} is not calibrated in {}", path.display());
            ensure!(lock["sources"][source]["holdout"] != true, gb_core::diagnostic::Diagnostic::error("optimize.heldOutReference",source,format!("/sources/{}/holdout",gb_core::diagnostic::pointer(source)),"held-out reference is not a fitted objective",Some(lock["sources"][source]["holdout"].clone()),json!({"const":false})));
            o.study = Some(json!({"lock": lock, "source": source}));
        }
        for o in self.objectives.iter_mut().filter(|o| o.metric == Metric::Study) {
            let base = spec_dir.context("study objectives need the directory of the search spec")?;
            let relative = Path::new(&o.name);
            ensure!(
                relative.is_relative(),
                "expected a study path relative to the search spec: {}",
                o.name
            );
            let path = base.join(relative);
            let data = gb_core::file_access::read_data(&path).with_context(|| format!("reading study {}", path.display()))?;
            o.study = Some(
                serde_json::from_slice(&data).with_context(|| format!("parsing study {}", path.display()))?,
            );
        }
        Ok(())
    }

    fn parse(recipe: &Recipe, input: &Value) -> Result<Self> {
        let spec: Spec = serde_json::from_value(input.clone()).context("optimization spec")?;
        ensure!((1..=12).contains(&spec.rounds), "rounds must be 1..12");
        ensure!(
            (1..=16).contains(&spec.variables.len()),
            "provide 1..16 variables"
        );
        ensure!(!spec.objectives.is_empty(), "provide at least one objective");
        let mut seen = BTreeSet::new();
        for v in &spec.variables {
            let path = v.path.as_str();
            ensure!(
                path != "/anatomy" && !path.starts_with("/anatomy/"),
                "anatomy references are fixed during optimization: {path}"
            );
            ensure!(seen.insert(path), "duplicate variable {path}");
            ensure!(
                !matches!(
                    path,
                    "/clay/voxel" | "/clay/smoothing" | "/motion/fps" | "/version"
                ) && !matches!(path.rsplit('/').next(), Some("bone" | "samples" | "iterations")),
                "use continuous controls and keep sampling settings fixed: {path}"
            );
            let start =
                recipe.0.pointer(path).and_then(Value::as_f64).with_context(|| {
                    format!("{path}: expected JSON pointer to an existing numeric control")
                })?;
            ensure!(
                v.min < v.max && (v.max - v.min).is_finite() && (v.min..=v.max).contains(&start),
                "{path}: require min < max with initial value {start} inside bounds"
            );
        }
        ensure!(!spec.draft || spec.objectives.iter().all(|o| o.metric == Metric::Study),
            "draft searches use only study objectives; mesh metrics require assembly");
        for (i, o) in spec.objectives.iter().enumerate() {
            ensure!(
                o.metric != Metric::Study || o.max_error.is_none(),
                "objective {i}: study is advisory and cannot have max_error"
            );
            ensure!(
                o.metric != Metric::Anatomy || !recipe.get("anatomy").is_null(),
                "objective {i}: anatomy needs embedded recipe.anatomy checks"
            );
            ensure!(
                o.name.is_empty() == matches!(o.metric, Metric::RestFusion | Metric::Anatomy),
                "objective {i}: provide a name except for rest_fusion or anatomy"
            );
            ensure!(
                if o.metric == Metric::Ratio {
                    o.target > 0.0
                } else {
                    o.target == 0.0
                },
                "objective {i}: ratios require a positive target, other metrics target zero"
            );
            ensure!(
                o.weight >= 0.0 && (o.weight > 0.0 || o.max_error.is_some()),
                "objective {i}: use a positive weight or zero with max_error"
            );
            ensure!(
                o.max_error.is_none_or(|m| m >= 0.0),
                "objective {i}: negative max_error"
            );
        }
        Ok(spec)
    }
}

#[derive(Clone, serde::Serialize)]
struct Score {
    // Hard limits take precedence over the weighted objective at every step.
    violation: f64,
    loss: f64,
    measurements: Vec<f64>,
}

impl Score {
    fn rank(&self) -> (f64, f64) {
        (self.violation, self.loss)
    }
}

/// Both optimizers reject changes to required anatomy before scoring any other objective.
pub(crate) fn check_anatomy(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<Value> {
    Ok(check_anatomy_with_cost(recipe, asset)?.0)
}

fn check_anatomy_with_cost(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<(Value, Option<f64>)> {
    let (report, cost) = crate::anatomy::evaluate(recipe, asset)?;
    ensure!(
        report["checks"].as_array().is_none_or(|rows| rows.iter().all(|r| r["required"] != true || r["pass"] == true)),
        "required anatomy check failed: {}",
        report["checks"]
    );
    Ok((report, cost))
}

fn measure(recipe: &Recipe, objectives: &[Objective]) -> Result<Score> {
    use Metric::*;
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    ensure!(
        asset.vertex_count() > 0 && !asset.indices.is_empty(),
        "empty geometry"
    );
    let (_, anatomy_cost) = check_anatomy_with_cost(recipe, &asset)?;
    let needed = |m| objectives.iter().any(|o| o.metric == m);
    let ratios = needed(Ratio)
        .then(|| diag::proportions(&asset))
        .unwrap_or_default();
    let apps = diag::appendages(recipe, &asset);
    let joints = (needed(VolumeLoss) || needed(SurfaceFold))
        .then(|| rom::sweep(&asset, recipe, &apps).2)
        .unwrap_or_default();
    let fusion = needed(RestFusion)
        .then(|| diag::rest_fusion(&asset, &apps))
        .unwrap_or_default();
    let names: BTreeSet<_> = objectives
        .iter()
        .filter(|o| matches!(o.metric, Collision | Ground))
        .map(|o| o.name.clone())
        .collect();
    let clipping = if names.is_empty() {
        Value::Null
    } else {
        let names: Vec<_> = names.into_iter().collect();
        let clips = gb_motion::build_clips(&asset, recipe, Some(&names))?;
        for o in objectives.iter().filter(|o| o.metric == Ground) {
            ensure!(
                clips
                    .iter()
                    .any(|c| c.name == o.name && c.report["grounded"] != false),
                "{}: ground requires a grounded clip",
                o.name
            );
        }
        let voxel = asset.report["voxel"].as_f64().context("missing clay voxel")?;
        diag::clipping(&asset, &clips, 15.0, 6, voxel)
    };

    let mut score = Score {
        violation: 0.0,
        loss: 0.0,
        measurements: vec![],
    };
    for o in objectives {
        let name = o.name.as_str();
        let measured = match o.metric {
            Anatomy => anatomy_cost,
            Study => {
                let spec = o.study.as_ref().context("unresolved study objective")?;
                let cost =
                    crate::study::cost(recipe, &asset, spec).with_context(|| format!("study {name}"))?;
                ensure!(
                    cost.is_finite() && cost >= 0.0,
                    "invalid distance for study {name}"
                );
                Some(cost)
            }
            Ratio => ratios["ratios"][name]["ratio"].as_f64(),
            Reference => {
                let spec = o.study.as_ref().context("unresolved reference objective")?;
                let subject = crate::reference::Subject::from_asset(&asset, "trial");
                let c = crate::reference::compare(&spec["lock"], &subject, &crate::reference::CompareArgs { out: None, against: None, owners: None, measured: None, reproduce: String::new() })?;
                let row = c["sources"].as_array().into_iter().flatten().find(|s| s["id"] == spec["source"]).cloned().unwrap_or_default();
                row["metrics"]["iou"].as_f64().map(|iou| 1.0 - iou)
            }
            VolumeLoss | SurfaceFold => {
                let joint = joints["joints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|j| j["bone"] == name)
                    .with_context(|| format!("joint {name} was not swept"))?;
                if o.metric == VolumeLoss {
                    joint["worst"]["loss"].as_f64().map(f64::abs)
                } else {
                    joint["worstFold"]["share"].as_f64()
                }
            }
            Collision | Ground => {
                let kind = if o.metric == Ground { "ground" } else { "collision" };
                clipping["clips"][name][kind]["maxDepthOfHeight"].as_f64()
            }
            RestFusion => fusion["fused"].as_array().and_then(|rows| match rows.first() {
                None => Some(0.0),
                Some(row) => row["reachOfHeight"].as_f64(),
            }),
        }
        .with_context(|| format!("missing diagnostic for {name}"))?;
        score.measurements.push(measured);
        let error = (measured - o.target).abs();
        score.loss += o.weight * error;
        if let Some(limit) = o.max_error {
            score.violation += (error - limit).max(0.0);
        }
    }
    ensure!(
        score.loss.is_finite() && score.violation.is_finite(),
        "non-finite score"
    );
    Ok(score)
}

/// A bounded search from a spec value, with lock and study paths resolved
/// beside `spec_dir`. Writes nothing.
pub(crate) fn search_value(recipe: &Recipe, spec: &Value, spec_dir: &Path) -> Result<(Recipe, Value)> {
    let mut parsed = Spec::parse(recipe, spec)?;
    parsed.load_studies(Some(spec_dir))?;
    search(recipe, &parsed)
}

fn search(recipe: &Recipe, spec: &Spec) -> Result<(Recipe, Value)> {
    // A draft cannot evaluate anatomy, contacts or mesh quality. Never mark
    // it as an assembled candidate, even when its projected error is zero.
    let evaluate = |r: &Recipe| -> Result<Score> {
        if !spec.draft {
            return measure(r, &spec.objectives);
        }
        let asset = gb_rig::asset::draft(r)?;
        let mut measurements = vec![];
        let mut loss = 0.0;
        for o in &spec.objectives {
            let study = o.study.as_ref().context("unresolved study objective")?;
            let value = crate::study::cost(r, &asset, study)?;
            measurements.push(value);
            loss += o.weight * value;
        }
        ensure!(loss.is_finite(), "non-finite draft score");
        Ok(Score {
            measurements,
            loss,
            violation: 0.0,
        })
    };
    let mut best = recipe.clone();
    let baseline = evaluate(&best).context("initial recipe")?;
    let mut score = baseline.clone();
    let mut trials = vec![];
    for round in 0..spec.rounds {
        for v in &spec.variables {
            if score.rank() == (0.0, 0.0) {
                break;
            }
            let step = (v.max - v.min) / 2f64.powi(round as i32);
            // Both directions start from the same point, even if the first improves.
            let start = best.0.pointer(&v.path).unwrap().as_f64().unwrap();
            let probes = if round == 0 {
                [v.min, v.max]
            } else {
                [(start - step).max(v.min), (start + step).min(v.max)]
            };
            for x in probes {
                if x == start {
                    continue;
                }
                let mut candidate = best.clone();
                *candidate.0.pointer_mut(&v.path).unwrap() = json!(x);
                let mut trial = json!({"round":round+1,"path":v.path,"value":x});
                match evaluate(&candidate) {
                    Ok(s) => {
                        trial["score"] = json!(s);
                        let accepted = s.rank() < score.rank();
                        trial["accepted"] = json!(accepted);
                        if accepted {
                            score = s;
                            best = candidate;
                        }
                    }
                    Err(e) => trial["rejected"] = json!(format!("{e:#}")),
                }
                trials.push(trial);
            }
        }
    }
    ensure!(
        score.violation == 0.0,
        "no feasible candidate found; remaining constraint violation {}",
        score.violation
    );
    let changes: Vec<_> = spec
        .variables
        .iter()
        .filter_map(|v| {
            let from = recipe.0.pointer(&v.path)?;
            let to = best.0.pointer(&v.path)?;
            (from != to).then(|| json!({"path":v.path,"from":from,"to":to}))
        })
        .collect();
    Ok((
        best,
        json!({"baseline":baseline,"best":score,"changes":changes,"evaluations":1+trials.len(),"trials":trials}),
    ))
}

fn save(path: &Path, value: &Value) -> Result<()> {
    let pending = gb_core::file_access::Output::new_file(path).with_context(|| format!("creating {}", path.display()))?;
    let mut file = gb_core::asset_io::writer(pending.create()?,path,gb_core::asset_io::DATA_BYTES);
    serde_json::to_writer_pretty(&mut file, value)?;
    writeln!(file)?;
    drop(file);
    Ok(pending.finish()?)
}

/// Produce a review candidate without editing the source or overwriting previous runs.
pub fn optimize(recipe: &Recipe, spec: &Value, out: &Path) -> Result<Value> {
    run(recipe, spec, out, None)
}

/// Resolve relative study references beside the file containing the search spec.
pub fn optimize_from(recipe: &Recipe, spec: &Value, out: &Path, spec_dir: &Path) -> Result<Value> {
    run(recipe, spec, out, Some(spec_dir))
}

fn run(recipe: &Recipe, spec: &Value, out: &Path, spec_dir: Option<&Path>) -> Result<Value> {
    let mut parsed = Spec::parse(recipe, spec)?;
    parsed.load_studies(spec_dir)?;
    let candidate = out.join("candidate.json");
    let report = out.join("optimization.json");
    ensure!(
        !candidate.try_exists()? && !report.try_exists()?,
        "choose a fresh optimization output directory"
    );
    let (best, mut result) = search(recipe, &parsed)?;
    if parsed.draft {
        result["draft"] = json!(true);
        result["review"] = json!("Skeleton only. Run anatomy validate and review the assembled study, contacts and surface before accepting.");
    } else if !recipe.get("anatomy").is_null() {
        let rebuilt = gb_rig::assemble(&best, &Default::default())?;
        result["anatomy"] = check_anatomy(&best, &rebuilt)?;
    }
    result["spec"] = spec.clone();
    gb_core::file_access::create_dir_all(out)?;
    save(&candidate, &best.0)?;
    save(&report, &result)?;
    result.as_object_mut().unwrap().remove("trials");
    result["recipe"] = json!(candidate);
    result["report"] = json!(report);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Recipe {
        let mut recipe = crate::ops::new_recipe("test", "blank").unwrap();
        recipe["clay"]["voxel"] = json!(0.025);
        Recipe::from_value(recipe).unwrap()
    }

    fn fit() -> Value {
        json!({
            "variables":[{"path":"/spine/0/h","min":0.05,"max":0.25}],
            "rounds":1,
            "objectives":[{"metric":"ratio","name":"body_depth","target":0.6}]
        })
    }

    #[test]
    fn searches_a_real_surface_and_preserves_source_and_prior_outputs() -> Result<()> {
        let original = blank();
        let out = std::env::temp_dir().join(format!("gb-optimize-{}", std::process::id()));
        let spec = fit();
        let result = optimize(&original, &spec, &out)?;
        let path = out.join("candidate.json");
        let candidate = Recipe::load(&path)?;
        assert_eq!(original.0["spine"][0]["h"], 0.15);
        assert_eq!(candidate.0["spine"][0]["h"], 0.25);
        assert!(result["best"]["loss"].as_f64() < result["baseline"]["loss"].as_f64());
        assert_eq!(result["evaluations"], 3);
        let parsed = Spec::parse(&original, &spec)?;
        let (same, _) = search(&original, &parsed)?;
        assert_eq!(candidate.0, same.0);
        assert!(optimize(&original, &spec, &out).is_err());
        assert_eq!(candidate.0, Recipe::load(&path)?.0);
        gb_core::file_access::remove_dir_all(out)?;
        Ok(())
    }

    #[test]
    fn measures_rig_and_motion_on_the_same_asset() -> Result<()> {
        let mut recipe = crate::bodies::walker("test");
        recipe["clay"]["voxel"] = json!(0.025);
        let recipe = Recipe::from_value(recipe)?;
        let goals: Vec<Objective> = serde_json::from_value(json!([
            {"metric":"volume_loss", "name":"fore_upper_L"},
            {"metric":"surface_fold", "name":"fore_upper_L"},
            {"metric":"collision", "name":"walk"},
            {"metric":"ground", "name":"walk"},
            {"metric":"rest_fusion"}
        ]))?;
        let score = measure(&recipe, &goals)?;
        assert_eq!(score.measurements.len(), goals.len());
        assert!(score.measurements[0] > 0.0);
        assert!(score.measurements.iter().all(|x| x.is_finite() && *x >= 0.0));
        Ok(())
    }

    #[test]
    fn rejects_unknown_controls_invalid_bounds_and_unmeasurable_goals() {
        let recipe = blank();
        for key in ["/missing", "/name", "/clay/voxel"] {
            let mut spec = fit();
            spec["variables"][0]["path"] = json!(key);
            assert!(Spec::parse(&recipe, &spec).is_err());
        }
        let mut spec = fit();
        spec["variables"][0]["max"] = json!(0.1);
        assert!(Spec::parse(&recipe, &spec).is_err());
        let mut spec = fit();
        spec["objectives"][0]["name"] = json!("missing");
        assert!(search(&recipe, &Spec::parse(&recipe, &spec).unwrap()).is_err());
    }

    #[test]
    fn keeps_anatomy_fixed_and_rejects_a_wider_mesh_even_without_anatomy_objective() -> Result<()> {
        let mut recipe = blank();
        let (lo, hi) = gb_rig::assemble(&recipe, &Default::default())?.bounds();
        let target = (hi[0] - lo[0]) / (hi[2] - lo[2]);
        let mut spec = fit();
        spec["variables"][0]["path"] = json!("/spine/0/w");
        recipe.0["anatomy"] = json!({"checks":[{"name":"aspect","metric":"aspect","axes":"xz",
            "target":target,"tolerance":0.001,"source":"test","confidence":"estimated"}]});
        let (_, report) = search(&recipe, &Spec::parse(&recipe, &spec)?)?;
        assert!(report["trials"][1]["rejected"]
            .as_str()
            .unwrap_or("")
            .contains("anatomy"));
        spec["objectives"][0] = json!({"metric":"anatomy"});
        let score = measure(&recipe, &Spec::parse(&recipe, &spec)?.objectives)?;
        assert!(score.measurements[0].is_finite());
        spec["variables"][0]["path"] = json!("/anatomy/checks/0/target");
        spec["variables"][0]["max"] = json!(1.0);
        assert!(Spec::parse(&recipe, &spec).is_err());
        Ok(())
    }

    #[test]
    fn study_objectives_use_fixed_spec_relative_references_and_cannot_gate() -> Result<()> {
        let mut template = crate::bodies::walker("test");
        template["clay"]["voxel"] = json!(0.025);
        let recipe = Recipe::from_value(template)?;
        let mut input = fit();
        input["objectives"][0] = json!({"metric":"study","name":"references/study.json","weight":2});
        let mut spec = Spec::parse(&recipe, &input)?;
        assert!(spec.load_studies(None).is_err());
        let dir = std::env::temp_dir().join(format!("gb-study-fit-{}", std::process::id()));
        gb_core::file_access::create_dir_all(dir.join("references"))?;
        let file = dir.join("references/study.json");
        assert!(spec.load_studies(Some(&dir)).is_err());
        let reference = json!({
            "clip":"idle", "view":"side", "origin":"pelvis","scale":["pelvis","head"],
            "segments":[{"name":"body","from":"pelvis","to":"head"}],
            "references":[{"phase":0.25,"source":"synthetic test","points":{"head":[1,0]}}]
        });
        save(&file, &reference)?;
        spec.load_studies(Some(&dir))?;
        let mut draft_input = input.clone();
        draft_input["draft"] = json!(true);
        let mut draft_recipe = recipe.clone();
        draft_recipe.0["clay"]["voxel"] = json!(0.0);
        let result = optimize_from(&draft_recipe, &draft_input, &dir.join("draft"), &dir)?;
        assert_eq!(result["draft"], true);
        assert!(result["best"]["loss"].as_f64().unwrap().is_finite());
        draft_input["objectives"][0] = json!({"metric":"rest_fusion"});
        assert!(Spec::parse(&recipe, &draft_input).is_err());
        gb_core::file_access::write(&file, b"{}")?;
        let score = measure(&recipe, &spec.objectives)?;
        assert!(score.measurements[0] > 0.0);
        assert_eq!(score.loss, 2.0 * score.measurements[0]);
        assert_eq!(score.violation, 0.0);
        input["objectives"][0]["name"] = json!(file);
        assert!(Spec::parse(&recipe, &input)?.load_studies(Some(&dir)).is_err());
        input["objectives"][0]["name"] = json!("references/study.json");
        input["objectives"][0]["max_error"] = json!(0.01);
        assert!(Spec::parse(&recipe, &input).is_err());
        gb_core::file_access::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn honors_hard_constraints_even_when_they_worsen_the_weighted_goal() -> Result<()> {
        let recipe = blank();
        let mut spec = fit();
        let start = measure(&recipe, &Spec::parse(&recipe, &spec)?.objectives)?.measurements[0];
        spec["objectives"]
            .as_array_mut()
            .unwrap()
            .push(json!({"metric":"ratio","name":"body_depth","target":start,"weight":0,"max_error":0}));
        let (candidate, _) = search(&recipe, &Spec::parse(&recipe, &spec)?)?;
        assert_eq!(candidate.0, recipe.0);
        spec["objectives"][1]["target"] = json!(42);
        assert!(search(&recipe, &Spec::parse(&recipe, &spec)?).is_err());
        Ok(())
    }
}
