//! Plan the same clip selection used by the recorder, without sampling frames.
use crate::anim::{AnimRig, Animator};
use anyhow::{ensure, Result};
use gb_core::{json as j, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

pub struct Selection {
    pub name: String,
    pub custom: Option<Value>,
    pub fallback: bool,
    pub report: Value,
}

fn pointer(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

struct Inputs<'a> {
    prefix: String,
    spec: &'a Value,
    read: serde_json::Map<String, Value>,
}
impl Inputs<'_> {
    fn take(&mut self, fields: &[&str]) {
        for &key in fields {
            if let Some(value) = self.spec.get(key) {
                self.read.insert(key.to_owned(), value.clone());
            }
        }
    }
    fn unused(&self) -> Vec<String> {
        let mut paths = vec![];
        if let Some(fields) = self.spec.as_object() {
            for (key, value) in fields {
                let path = format!("{}/{}", self.prefix, pointer(key));
                if !self.read.contains_key(key) {
                    paths.push(path);
                } else if key == "style" {
                    for field in value.as_object().into_iter().flat_map(|o| o.keys()) {
                        if !matches!(
                            field.as_str(),
                            "stride" | "lift" | "frequency" | "bob" | "settle" | "duty" | "offsets"
                        ) {
                            paths.push(format!("{path}/{}", pointer(field)));
                        }
                    }
                }
            }
        } else if !self.spec.is_null() {
            paths.push(self.prefix.clone());
        }
        paths.sort();
        paths
    }
}

/// Uniform density volume estimate from signed tetrahedra. Keep the
/// reduction serial and report unavailable for an unmeshed rig.
fn mass_center(asset: &Asset, recipe: &Recipe) -> Value {
    use gb_core::math::*;
    if let Some(c) = j::v3k(recipe.get("motion"), "massCenter") {
        return json!({"point":c,"source":"authored"});
    }
    let mut sum = 0.;
    let mut moment = [0.; 3];
    let point = |i: u32| [0, 1, 2].map(|k| asset.positions[i as usize * 3 + k] as f64);
    for tri in asset.indices.chunks_exact(3) {
        let (a, b, c) = (point(tri[0]), point(tri[1]), point(tri[2]));
        let volume = dot(a, cross(b, c));
        sum += volume;
        moment = add(moment, scale(add(add(a, b), c), volume));
    }
    if sum.abs() < 1e-10 {
        return Value::Null;
    }
    json!({"source":"inferred uniform density","volume":sum.abs()/6.,"point":scale(moment,0.25/sum)})
}

pub fn select(
    asset: &Asset,
    recipe: &Recipe,
    only: Option<&[String]>,
    strict: bool,
) -> Result<(AnimRig, Vec<Selection>)> {
    let rig = AnimRig::from_asset(asset, recipe)?;
    let probe = Animator::new(rig.clone());
    let motion = recipe.get("motion");
    let specs = &motion["clips"];
    let authored = |v: &Value| v.get("base").is_some() || v.get("tracks").is_some();
    let names: Vec<String> = if let Some(names) = only {
        names.to_vec()
    } else if let Some(names) = motion["include"].as_array() {
        names
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    } else {
        probe
            .clips
            .iter()
            .filter(|c| !matches!(c.as_str(), "regrip" | "hand_feed"))
            .cloned()
            .chain(
                specs
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(k, v)| authored(v) && !probe.clips.contains(k))
                    .map(|(k, _)| k.clone()),
            )
            .collect()
    };
    let quadruped = ["foreleg", "hindleg"].iter().all(|role| {
        recipe
            .limbs()
            .iter()
            .any(|l| j::s(l, "role") == Some(*role))
    });
    let mut selections = vec![];
    let mass = mass_center(asset, recipe);
    for name in names {
        let raw = &specs[&name];
        let custom = authored(raw);
        let fallback = !custom && !probe.can_play(&name);
        ensure!(
            !fallback || (quadruped && matches!(name.as_str(), "trot" | "gallop" | "sniff")),
            "no clip {name:?} for this rig; available: {}",
            probe.clips.join(", ")
        );
        let source = if fallback && name == "gallop" && specs.get("gallop").is_none() {
            "run"
        } else {
            &name
        };
        let spec = &specs[source];
        let mut inputs = Inputs {
            prefix: format!("/motion/clips/{}", pointer(source)),
            spec,
            read: Default::default(),
        };
        let reason = if fallback {
            inputs.take(&["type", "tail"]);
            let resolved = super::quadruped::clip_specs(recipe);
            match resolved[&name]["type"].as_str() {
                Some("gait") => inputs.take(&[
                    "period", "stride", "duty", "lift", "drop", "legs", "offsets", "bob", "roll",
                    "yaw", "headNod", "pitch", "flex",
                ]),
                Some("sniff") => inputs.take(&[
                    "duration",
                    "dips",
                    "lower",
                    "trunkPitch",
                    "chestPitch",
                    "headPitch",
                    "sniffAmp",
                    "sniffRate",
                    "noseHeight",
                    "maxNeck",
                ]),
                Some("idle") => inputs.take(&["duration", "breath", "sway", "look"]),
                _ => {}
            }
            "quadruped fallback"
        } else if custom {
            inputs.take(&["style", "overlay", "finWave"]);
            if spec.get("base").is_some() {
                inputs.take(&["base", "tracks"]); // keep conflicting tracks for the recorder's validation
                "authored base"
            } else {
                inputs.take(&["tracks", "from", "length", "loop"]);
                "authored tracks"
            }
        } else {
            "stock animator"
        };
        let unused = inputs.unused();
        ensure!(
            !strict || unused.is_empty(),
            "motion.unused: {} ({reason})",
            unused.join(", ")
        );
        let schedule = if !fallback && matches!(name.as_str(), "walk" | "run") {
            let walk = name == "walk";
            let duty = probe.duty_of(&name);
            let speed = if walk {
                probe.walk_speed
            } else {
                probe.run_speed
            };
            let offset = |si: usize| {
                if walk {
                    probe.st[si].walk_offset
                } else {
                    probe.st[si].run_offset
                }
            };
            let (min_count, at) = (0..120)
                .map(|i| {
                    let phase = i as f64 / 120.;
                    (
                        probe
                            .legs
                            .iter()
                            .filter(|&&si| (phase + offset(si)).rem_euclid(1.) < duty)
                            .count(),
                        i,
                    )
                })
                .min()
                .unwrap();
            let limiting = probe
                .legs
                .iter()
                .min_by(|&&a, &&b| probe.st[a].reach.total_cmp(&probe.st[b].reach))
                .map(|&si| &probe.limb(si).key);
            json!({"massCenter":mass,"units":"grounded recipe units","speed":speed,"stride":speed*duty/probe.freq(&name),
                "minimumSupportCount":min_count,"minimumSupportPhase":at as f64/120.,"shortestReach":limiting,
                "unsupportedWalk":walk && probe.legs.len()>=3 && min_count==0,
                "wholeBody":walk && rig.whole_body && probe.legs.len()>=3,
                "frequencyHz":probe.freq(&name),"duty":probe.duty_of(&name),
                "supports":probe.legs.iter().map(|&si|{
                    let s=&probe.st[si];
                    json!({"limb":probe.limb(si).key,"length":s.length,"offset":if walk{s.walk_offset}else{s.run_offset}})
                }).collect::<Vec<_>>()})
        } else {
            Value::Null
        };
        let report = json!({"schedule":schedule,"engine":if fallback{"quadruped"}else{"animator"},"reason":reason,
            "name":name,"fps":j::f_or(motion,"fps",30.),"fpsDefaulted":motion.get("fps").is_none(),
            "selectedFields":inputs.read.keys().collect::<Vec<_>>(),"unused":unused,
            "diagnostics":unused.iter().map(|path|json!({"code":"motion.unused","severity":"warning","path":path,
            "next":"Remove this field or use a supported base clip with style or overlay controls."})).collect::<Vec<_>>()});
        selections.push(Selection {
            name,
            custom: custom.then(|| Value::Object(inputs.read)),
            fallback,
            report,
        });
    }
    Ok((rig, selections))
}
