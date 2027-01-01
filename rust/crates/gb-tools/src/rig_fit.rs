//! Fit rest joints in recipe space from orthographic measurements. Resolve
//! every observation against the unedited layout before moving any parents.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_rig::{asset::draft, Asset};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit {
    mode: String,
    #[serde(default)]
    mirror: bool,
    #[serde(default)]
    assembled: bool,
    views: Vec<View>,
    study: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    measurement: PathBuf,
    baseline: [String; 2],
    targets: BTreeMap<String, String>,
    note: Option<String>,
}

const FIT_EXAMPLE: &str = r#"{"mode":"pivot","views":[{"measurement":"side.json","baseline":["pelvis","head"],"targets":{"knee_L":"knee"}}]}"#;
const MEASURE_EXAMPLE: &str = r#"{"image":"side.png","view":"side","landmarks":{"a":[20,50],"b":[220,50],"knee":[100,150]},"baseline":["a","b"]}"#;

pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "rig fit" { return vec![]; }
    vec![("", format!("--spec JSON object (strict keys):\nmode: required construct (move construction geometry with joint) or pivot (absolute rig.pivots). Construct requires no existing absolute pivots.\nmirror: Boolean default false; contribute reflected paired bone targets.\nassembled: Boolean default false; additionally measure fitted actual assembly, without changing candidate.\nviews: array of {{measurement,baseline,targets,note?}}. measurement path relative to spec; saved reference measure output (see fields below). baseline two exact nonroot bone names in same order as measurement baseline landmarks, sets translation/scale. targets nonempty map exact nonroot bone -> landmark name. note optional text.\nstudy: optional relative path to study spec, compare before/after.\nMeasurement file: image nonblank source string; size optional [width,height] decoded pixels for overlay; view front|side|top; flipX Boolean default false; landmarks map name -> [horizontal,vertical] pixels; baseline two landmark names with nonzero projected span. Extra reference-measure output fields accepted. Unseen axes retain layout, observations from views averaged.\nFit example: {FIT_EXAMPLE}\nMeasurement example: {MEASURE_EXAMPLE}"))]
}
#[cfg(test)]
#[test]
fn file_help_fit_examples_match_readers() {
    let f:Fit=serde_json::from_str(FIT_EXAMPLE).unwrap();
    assert_eq!(f.mode,"pivot"); assert_eq!(f.views.len(),1);
    let m:Measurement=serde_json::from_str(MEASURE_EXAMPLE).unwrap();
    assert_eq!(m.baseline,["a".to_string(),"b".to_string()]);
    assert!(file_help("rig fit")[0].1.chars().count()<4000);
}
// Accept saved reference measure output, including its mask and profile.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Measurement {
    image: String,
    // reference measure reports its decoded dimensions as "size". Older
    // hand-authored measurements may omit them; fitting still works, but an
    // image overlay needs actual dimensions, never a guessed image frame.
    #[serde(default)]
    size: Option<[usize; 2]>,
    view: String,
    #[serde(default)]
    flip_x: bool,
    landmarks: BTreeMap<String, [f64; 2]>,
    baseline: [String; 2],
}

fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    serde_json::from_slice(&gb_core::file_access::read_data(p).with_context(|| p.display().to_string())?)
        .with_context(|| format!("reading {}", p.display()))
}

fn position(a: &Asset, name: &str) -> Result<V3> {
    let b = a
        .bone(name)
        .with_context(|| format!("unknown fit bone {name}"))?;
    ensure!(b.parent.is_some(), "root is a game control");
    Ok(sub(b.rest, [0., a.ground, 0.]))
}

struct Observation {
    view: usize,
    bone: String,
    landmark: String,
    pixel: [f64; 2],
    target: [Option<f64>; 3],
    units_per_pixel: f64,
}

fn observe(a: &Asset, dir: &Path, views: &[View]) -> Result<(Vec<Observation>, Vec<Value>)> {
    let mut points = vec![];
    let mut sources = vec![];
    for (i, v) in views.iter().enumerate() {
        let m: Measurement = read(&dir.join(&v.measurement))?;
        let project = crate::silhouette::projection(&m.view)?;
        let pixel = |key: &str| {
            m.landmarks
                .get(key)
                .copied()
                .with_context(|| format!("unknown landmark {key} in {}", v.measurement.display()))
        };
        let [u, w] = pixel(&m.baseline[0])?;
        let [x, y] = pixel(&m.baseline[1])?;
        let anchor = position(a, &v.baseline[0])?;
        let [dx, dy] = project(sub(position(a, &v.baseline[1])?, anchor));
        let span = (x - u).hypot(y - w);
        let scale = dx.hypot(dy) / span;
        ensure!(
            span > 0. && scale.is_finite() && scale > 0.,
            "view {i}: collapsed image or projected rig baseline"
        );
        ensure!(
            !m.image.trim().is_empty(),
            "view {i}: include an image source"
        );
        ensure!(!v.targets.is_empty(), "view {i} has no targets");
        sources.push(
            json!({"measurement":v.measurement,"source":m.image,"imageSize":m.size,"view":m.view,"flipX":m.flip_x,
            "baseline":m.baseline,"bones":v.baseline,"originPixels":[u,w],"origin":anchor,"unitsPerPixel":scale,"note":v.note}),
        );
        for (bone, key) in &v.targets {
            position(a, bone)?;
            let [x, y] = pixel(key)?;
            let horizontal = if m.flip_x { u - x } else { x - u };
            // Project the unit axes to invert the signed permutation used by
            // reference measure. A hidden coordinate contributes no vote.
            let mut target = [None; 3];
            for (k, axis) in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
                .into_iter()
                .enumerate()
            {
                let [right, down] = project(axis);
                if right != 0. || down != 0. {
                    let value = anchor[k] + scale * (horizontal * right + (y - w) * down);
                    ensure!(value.is_finite(), "invalid coordinate for {bone}");
                    target[k] = Some(value);
                }
            }
            points.push(Observation {
                view: i,
                bone: bone.clone(),
                landmark: key.clone(),
                pixel: [x, y],
                target,
                units_per_pixel: scale,
            });
        }
    }
    ensure!(!points.is_empty(), "fit needs a measured view");
    Ok((points, sources))
}

fn pair(a: &Asset, name: &str) -> Option<String> {
    let other = name
        .strip_suffix("_L")
        .map(|n| format!("{n}_R"))
        .or_else(|| name.strip_suffix("_R").map(|n| format!("{n}_L")))?;
    a.bone(&other).map(|_| other)
}

fn apply(recipe: &Recipe, a: &Asset, spec: &Fit, points: &[Observation]) -> Result<Recipe> {
    let mut votes: BTreeMap<String, [Vec<f64>; 3]> = BTreeMap::new();
    for obs in points {
        let mut add = |name: String, sign: f64| {
            let entry = votes.entry(name).or_default();
            for (k, x) in obs.target.iter().enumerate() {
                if let Some(x) = x {
                    entry[k].push(if k == 0 { x * sign } else { *x });
                }
            }
        };
        add(obs.bone.clone(), 1.);
        if spec.mirror {
            if let Some(other) = pair(a, &obs.bone) {
                add(other, -1.);
            }
        }
    }
    ensure!(
        recipe.get("rig").is_null() || recipe.get("rig").is_object(),
        "expected rig object"
    );
    let mut next = recipe.clone();
    let construct = spec.mode == "construct";
    ensure!(
        construct || spec.mode == "pivot",
        "fit mode must be construct or pivot"
    );
    ensure!(
        !construct
            || recipe.get("rig")["pivots"]
                .as_object()
                .is_none_or(|p| p.is_empty()),
        "use pivot mode or remove absolute rig.pivots in a working copy before construction"
    );
    // Layout is parent-first. Re-read each joint after edits to its ancestors
    // so an absolute measurement never accumulates the parent's displacement.
    let mut rebuilt = None;
    for bone in &a.bones {
        let name = &bone.name;
        let Some(axes) = votes.get(name) else {
            continue;
        };
        if construct && spec.mirror && name.ends_with("_R") && pair(a, name).is_some() {
            continue;
        }
        let current = rebuilt.as_ref().unwrap_or(a);
        let before = position(current, name)?;
        let mut target = before;
        for (k, values) in axes.iter().enumerate() {
            if !values.is_empty() {
                target[k] = values.iter().sum::<f64>() / values.len() as f64;
            }
        }
        ensure!(
            target.iter().all(|x| x.is_finite()),
            "nonfinite target for {name}"
        );
        if construct {
            let delta = sub(target, before);
            crate::rig_edit::construct(&mut next, current, name, delta, spec.mirror)
                .with_context(|| format!("constructing {name}"))?;
            rebuilt = Some(draft(&next)?);
        } else {
            next.0["rig"]["pivots"][name] = json!(target);
        }
    }
    next.validate()?;
    Ok(next)
}

fn save(path: &Path, data: &Value) -> Result<()> {
    gb_core::file_access::write_new_data(path,serde_json::to_string_pretty(data)?+"\n")?;
    Ok(())
}

pub fn fit(recipe: &Recipe, path: &Path, out: &Path) -> Result<Value> {
    let spec: Fit = read(path)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let original = draft(recipe)?;
    let (points, sources) = observe(&original, dir, &spec.views)?;
    let next = apply(recipe, &original, &spec, &points)?;
    let fitted = draft(&next)?;
    // Optional actual assembly is a measurement of the unchanged candidate,
    // not a second fit or a hidden pivot override.
    let assembled = if spec.assembled {
        Some(gb_rig::assemble(&next, &Default::default()).context("assembling fitted candidate")?)
    } else { None };
    let mut rows = vec![];
    for obs in points {
        let before = position(&original, &obs.bone)?;
        let after = position(&fitted, &obs.bone)?;
        let error = |p: V3| {
            obs.target
                .iter()
                .enumerate()
                .filter_map(|(i, x)| x.map(|x| (x - p[i]).powi(2)))
                .sum::<f64>()
                .sqrt()
                / obs.units_per_pixel
        };
        let mut row=json!({"view":obs.view,"bone":obs.bone,"landmark":obs.landmark,"pixel":obs.pixel,"target":obs.target,
            "before":before,"after":after,"beforePixels":error(before),"afterPixels":error(after)});
        if let Some(a)=&assembled {
            let p=position(a,&obs.bone)?;
            row["afterAssembled"]=json!(p);
            row["afterAssembledPixels"]=json!(error(p));
            row["assemblyDelta"]=json!(sub(p,after));
        }
        rows.push(row);
    }
    let report = out.join("fit.json");
    let candidate = out.join("candidate.json");

    let study = spec
        .study
        .map(|p| read::<Value>(&dir.join(p)))
        .transpose()?;
    if let Some(parent) = out.parent() {
        gb_core::file_access::create_dir_all(parent)?;
    }
    gb_core::file_access::create_dir(out).context("choose a fresh fit output directory")?;
    let mut result = json!({"draft":true,"assembled":spec.assembled,"mode":spec.mode,"mirror":spec.mirror,"recipe":candidate,
        "report":report,"sources":sources,"observations":rows,
        "review":"Compare residuals across views. Unobserved axes inherit the layout. Validate anatomy, contacts and the assembled mesh before acceptance."});
    if let Some(s) = study {
        result["before"] = crate::study::run(recipe, &s, &out.join("before"), true)?;
        result["after"] = crate::study::run(&next, &s, &out.join("after"), true)?;
    }
    save(&candidate, &next.0)?;
    save(&report, &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str) -> Result<(PathBuf, Recipe)> {
        let dir = std::env::temp_dir().join(format!("gb-fit-{name}-{}", std::process::id()));
        gb_core::file_access::create_dir_all(&dir)?;
        let recipe = Recipe::from_value(crate::bodies::walker("test"))?;
        Ok((dir, recipe))
    }

    #[test]
    fn construction_uses_absolute_points_and_preserves_depth() -> Result<()> {
        let (dir, r) = fixture("chain")?;
        let a = draft(&r)?;
        save(
            &dir.join("side.json"),
            &json!({"image":"test.png","view":"side","flipX":true,
            "baseline":["hip","rib"],"landmarks":{"hip":[0,0],"rib":[750,0],"shoulder":[800,80],"elbow":[690,300]}}),
        )?;
        save(
            &dir.join("study.json"),
            &json!({"clip":"trot","view":"side","origin":"pelvis","scale":["pelvis","chest"],
            "segments":[{"name":"arm","from":"fore_upper_L","to":"fore_lower_L"}]}),
        )?;
        let spec = dir.join("fit.json");
        save(
            &spec,
            &json!({"mode":"construct","mirror":true,"study":"study.json","views":[{"measurement":"side.json",
            "baseline":["pelvis","chest"],"targets":{"fore_upper_R":"shoulder","fore_lower_R":"elbow"}}]}),
        )?;
        let out = dir.join("result");
        let report = fit(&r, &spec, &out)?;
        assert_eq!(report["assembled"],false);
        assert!(report["observations"].as_array().unwrap().iter().all(|row|row.get("afterAssembled").is_none()));
        let next = Recipe::load(&out.join("candidate.json"))?;
        let b = draft(&next)?;
        for name in ["fore_lower_L", "fore_lower_R"] {
            let [x, y, z] = position(&b, name)?;
            assert!((x - position(&a, name)?[0]).abs() < 1e-8);
            let scale = report["sources"][0]["unitsPerPixel"].as_f64().unwrap();
            assert!((y - (0.75 - 300. * scale)).abs() < 1e-8);
            assert!((z - (-0.7 + 690. * scale)).abs() < 1e-8);
        }
        assert_ne!(r.0["limbs"], next.0["limbs"]);
        assert!(
            out.join("before/motion-study.svg").exists()
                && out.join("after/motion-study.svg").exists()
        );
        assert!(fit(&r, &spec, &out).is_err());
        let mut verify:Value=read(&spec)?;
        verify["assembled"]=json!(true);
        let verify_spec=dir.join("verify.json");
        save(&verify_spec,&verify)?;
        let verify_out=dir.join("verified");
        let actual_report=fit(&r,&verify_spec,&verify_out)?;
        assert_eq!(actual_report["assembled"],true);
        assert_eq!(actual_report["draft"],true);
        assert_eq!(actual_report["sources"],report["sources"],"frozen source calibration unchanged");
        assert_eq!(Recipe::load(&verify_out.join("candidate.json"))?.0,next.0,"verification does not edit candidate");
        let actual=gb_rig::assemble(&next,&Default::default())?;
        assert!(actual.ground.abs()>1e-6);
        for row in actual_report["observations"].as_array().unwrap() {
            let p=position(&actual,row["bone"].as_str().unwrap())?;
            println!("{} assembled delta {}",row["bone"],row["assemblyDelta"]);
            let actual_p:V3=serde_json::from_value(row["afterAssembled"].clone())?;
            let after:V3=serde_json::from_value(row["after"].clone())?;
            let delta:V3=serde_json::from_value(row["assemblyDelta"].clone())?;
            assert!(len(sub(p,actual_p))<1e-10);
            assert!(len(sub(delta,sub(p,after)))<1e-10);
            let target:[Option<f64>;3]=serde_json::from_value(row["target"].clone())?;
            let scale=actual_report["sources"][row["view"].as_u64().unwrap() as usize]["unitsPerPixel"].as_f64().unwrap();
            let error=target.into_iter().zip(p).filter_map(|(a,b)|a.map(|a|(a-b).powi(2))).sum::<f64>().sqrt()/scale;
            assert!((row["afterAssembledPixels"].as_f64().unwrap()-error).abs()<1e-8);
        }
        gb_core::file_access::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn orthogonal_views_average_only_shared_axes_and_report_disagreement() -> Result<()> {
        let (dir, r) = fixture("views")?;
        let a = draft(&r)?;
        let hip = position(&a, "pelvis")?;
        for (view, point) in [("top", [120, 600]), ("side", [-700, 230])] {
            save(
                &dir.join(view),
                &json!({"image":"synthetic","view":view,"baseline":["hip","chest"],
                "landmarks":{"hip":[0,0],"chest":[750,0],"elbow":point}}),
            )?;
        }
        let views: Vec<_> = ["top", "side"]
            .map(|m| {
                json!({"measurement":m,"baseline":["pelvis","chest"],
            "targets":{"fore_lower_L":"elbow"}})
            })
            .into();
        let spec = dir.join("spec.json");
        save(&spec, &json!({"mode":"pivot","views":views}))?;
        let out = dir.join("result");
        let result = fit(&r, &spec, &out)?;
        let fitted = Recipe::load(&out.join("candidate.json"))?;
        let p = position(&draft(&fitted)?, "fore_lower_L")?;
        let scale = result["sources"][1]["unitsPerPixel"].as_f64().unwrap();
        assert!(
            len(sub(
                p,
                add(hip, [0.120, -230. * scale, (0.6 + 700. * scale) / 2.])
            )) < 1e-8
        );
        assert_eq!(r.0["limbs"], fitted.0["limbs"]);
        assert!(result["observations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["afterPixels"].as_f64().unwrap() > 49.));
        gb_core::file_access::remove_dir_all(dir)?;
        Ok(())
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "rig fit" => &[
            ("afterAssembled", "Assembled candidate joint position in ungrounded recipe units, only when assembled=true; actual skin-based centering may differ from draft."),
            ("afterAssembledPixels", "Distance from that assembled joint to the measured landmark, using only observed axes and supplied calibration; pixels."),
            ("assemblyDelta", "Assembled joint position minus fitted draft position, XYZ in recipe units. The assembly measurement does not refit or pin the candidate."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
