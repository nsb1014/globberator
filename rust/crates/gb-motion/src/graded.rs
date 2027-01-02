//! Explicit interpolation of two authored clips on the same resolved rig.
//! Both pose and journey use the same piecewise-linear phase clock.
use crate::{Channel, Clip, Track, Poser};
use anyhow::{ensure, Context, Result};
use gb_core::{Recipe, math::*, field_fact::{FieldFact, FieldGroup}};
use gb_rig::Asset;
use serde_json::{json, Value};

const BLEND_FIELDS: [FieldFact; 4] = [
    FieldFact::with_example("blend", "Required array of two distinct directly authored rest clip names; neither copy nor blend. Sources cannot have clip corrections or drift; only plant/release ops permitted. Bake rejects solved holds, glides, layers, settle pressure, secondary motion and unresolved IK; sources need matching loop and ground intent, compatible support event order and interval counts. Both use explicit rootMotion or both omit it. Traveling directions must match if both nonzero; interior blend weights require matching loop yaw winding.", r#"["first","second"]"#),
    FieldFact::with_example("weight", "Required numeric fraction in [0,1]; interpolates first at 0, second at 1.", r#"0.5"#),
    FieldFact::with_example("speed", "Positive multiplier 0.01..100, default 1. Blended duration = period / speed; period is weighted duration for stationary sources, or weighted stride / weighted travel speed when moving.", r#"1.2"#),
    FieldFact::with_example("phasePairs", "Optional array of up to 256 [[phase in first,phase in second],...] strictly increasing in each component, both strictly between 0 and 1. Default empty. Endpoints [0,0],[1,1], matched support events and ground intervals are supplied automatically; combined clock must be monotonic. Pose and journey sampled with same aligned phase clock.", r#"[[0.4,0.6]]"#),
];

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("motion.clips.blend", &BLEND_FIELDS)]
}

#[derive(Clone)]
pub struct Blend {
    pub sources: [String; 2],
    weight: f64,
    speed: f64,
    pairs: Vec<[f64; 2]>,
}

impl Blend {
    pub fn read(recipe: &Recipe, name: &str, spec: &Value) -> Result<Self> {
        let at = format!("motion.clips.{name}");
        let ptr=format!("/motion/clips/{}",gb_core::diagnostic::pointer(name));
        let sources: [String; 2] = serde_json::from_value(spec["blend"].clone()).map_err(|_|gb_core::diagnostic::Diagnostic::error("motion.blendSources",name,format!("{ptr}/blend"),"expected two clip names",spec.get("blend").cloned(),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"string"}})))?;
        ensure!(sources[0] != sources[1], "{at}.blend: choose two distinct clips");
        let keys = BLEND_FIELDS.map(|f| f.key);
        for k in spec.as_object().context("expected clip object")?.keys() {
            ensure!(keys.contains(&k.as_str()), "{at}.{k}: a blend takes only blend, weight, speed and phasePairs");
        }
        for source in &sources {
            let raw = &recipe.get("motion")["clips"][source];
            ensure!(raw.is_object() && ["blend","copy"].iter().all(|k| raw.get(k).is_none()),
                "{at}.blend: {source:?} must be a directly authored rest clip, not another blend or copy");
            ensure!(!gb_core::json::arr(recipe.get("motion"),"corrections").iter().any(|r|r["clip"]==source.as_str()),
                "{at}.blend: {source:?} has clip corrections; source clip corrections are not supported by blend");
            // Typed plant/release marks are useful here. Solved anchors and
            // postprocess reports cannot be interpolated as pose channels.
            ensure!(raw.get("ops").is_none_or(|v|v.as_array().is_some_and(|rows|rows.iter().all(|r|matches!(r["op"].as_str(),Some("plant"|"release"))))),
                "{at}.blend: {source:?} has procedural ops other than plant/release; blend sources allow only plant/release ops");
            ensure!(raw.get("drift").is_none(), "{at}.blend: {source:?} has a drift correction; source drift is not supported by blend");
        }
        let weight = spec["weight"].as_f64().filter(|x| (0.0..=1.).contains(x)).ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.blendWeight",name,format!("{ptr}/weight"),"blend weight outside range",spec.get("weight").cloned(),json!({"type":"number","minimum":0,"maximum":1})))?;
        let speed = match spec.get("speed") {
            None => 1.,
            Some(v) => v.as_f64().filter(|x| (0.01..=100.).contains(x)).ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.blendSpeed",name,format!("{ptr}/speed"),"blend speed outside range",Some(v.clone()),json!({"type":"number","minimum":0.01,"maximum":100})))?,
        };
        let pairs: Vec<[f64;2]> = spec.get("phasePairs").map(|v| serde_json::from_value(v.clone())).transpose().with_context(|| format!("{at}.phasePairs: expected [[phase in first, phase in second], ...]"))?.unwrap_or_default();
        ensure!(pairs.len() <= 256 && pairs.iter().flatten().all(|x| *x>0. && *x<1.) &&
            pairs.windows(2).all(|w| w[0][0]<w[1][0] && w[0][1]<w[1][1]),
            "{at}.phasePairs: expected increasing interior phase pairs in (0,1)");
        Ok(Self { sources, weight, speed, pairs })
    }

    fn mix(&self, a:f64, b:f64)->f64 { a*(1.-self.weight)+b*self.weight }
    fn mix3(&self,a:V3,b:V3)->V3 { [0,1,2].map(|k|self.mix(a[k],b[k])) }
    fn period(&self, d:[f64;2], distance:[f64;2])->Result<f64> {
        let period = if distance.iter().any(|&x|x>1e-9) {
            let stride=self.mix(distance[0],distance[1]);
            let speed=self.mix(distance[0]/d[0],distance[1]/d[1]);
            if speed > 1e-9 { stride/speed } else { self.mix(d[0], d[1]) }
        } else { self.mix(d[0], d[1]) };
        let duration=period/self.speed;
        ensure!(duration.is_finite() && duration>0. && (duration as f32).is_finite() && duration as f32>0., "blend duration not representable");
        Ok(duration)
    }

    pub fn plan(&self, name:&str, recipe:&Recipe, sources:[Value;2], fps:f64)->Result<Value>{
        let d=[0,1].map(|i|sources[i]["duration"].as_f64().unwrap_or(0.));
        ensure!(d.iter().all(|x|*x>0. && x.is_finite()), "blend source duration unresolved");
        let specs=[0,1].map(|i|&recipe.get("motion")["clips"][&self.sources[i]]);
        let looped=specs[0]["loop"]==true;
        ensure!(looped==(specs[1]["loop"]==true),"motion.clips.{name}.blend: source loop values differ ({}={}, {}={}); both sources must have matching loop values",self.sources[0],looped,self.sources[1],specs[1]["loop"]==true);
        let travel=specs[0].get("rootMotion").is_some();
        ensure!(travel==specs[1].get("rootMotion").is_some(),"blend: both sources must use explicit rootMotion or both omit it");
        let distances=[0,1].map(|i| {
            let raw=&recipe.get("motion")["clips"][&self.sources[i]];
            raw["rootMotion"].as_array().and_then(|a| a.last()).map_or(0.,|row| len([1,2,3].map(|k|row[k].as_f64().unwrap_or(0.))))
        });
        Ok(json!({"engine":"graded","name":name,"reason":"blend of explicit authored motion","fps":fps,"duration":self.period(d,distances)?,"unused":[],"blend":self.sources,"weight":self.weight,"speedMultiplier":self.speed,"loop":looped,"authoredRootMotion":travel,"supportTiming":"validated and aligned from source events during baking"}))
    }

    pub fn make(&self, asset:&Asset, name:&str, clips:[&Clip;2], fps:f64)->Result<Clip> {
        let at=format!("motion.clips.{name}.blend");
        ensure!(asset.layout.glides.is_empty() && asset.layout.layers.pieces.is_empty(), "{at}: rig has {} glides and {} layers; blend does not interpolate their solved poses",asset.layout.glides.len(),asset.layout.layers.pieces.len());
        let [a,b]=clips;
        let d=[a.duration,b.duration];
        ensure!(a.report["loop"]==b.report["loop"], "{at}: source loop values differ ({}={}, {}={}); both sources must have matching loop values",a.name,a.report["loop"],b.name,b.report["loop"]);
        for c in clips {
            ensure!(c.report["holds"].as_array().is_none_or(|x|x.is_empty()) && c.report["sourceSceneHolds"].is_null() && c.glides.is_empty() && c.settle_pressure.is_empty() &&
                c.report["secondary"].as_array().is_none_or(|x|x.is_empty()) && c.report["missingIkRotationRequests"].is_null(),
                "{at}: source {} has unsupported solved data: holds={}, sceneHolds={}, glides={}, settlePressure={}, secondary={}, unresolvedIK={}",c.name,c.report["holds"].as_array().map_or(0,Vec::len),!c.report["sourceSceneHolds"].is_null(),c.glides.len(),c.settle_pressure.len(),c.report["secondary"].as_array().map_or(0,Vec::len),!c.report["missingIkRotationRequests"].is_null());
        }
        ensure!(a.report["grounded"]==b.report["grounded"] && a.report["groundIntent"]==b.report["groundIntent"], "{at}: incompatible ground intent");
        let event_rows=|c:&Clip|->Result<Vec<(f64,String,String)>> {
            let mut result=Vec::new();
            for e in gb_core::json::arr(&c.report,"events") {
                let phase=e["phase"].as_f64().context("source event has no phase")?;
                ensure!((-1e-6..=1.+1e-6).contains(&phase), "source event outside clip");
                result.push((phase.clamp(0.,1.), e["foot"].as_str().context("source event has no foot")?.to_owned(),e["type"].as_str().context("source event has no type")?.to_owned()));
            }
            result.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
            Ok(result)
        };
        let ea=event_rows(a)?; let eb=event_rows(b)?;
        let mismatch=ea.iter().zip(&eb).position(|(a,b)|a.1!=b.1 || a.2!=b.2);
        if ea.len()!=eb.len() || mismatch.is_some() {
            let detail=mismatch.map_or_else(String::new,|i|format!("; event {i}: {}={} {}, {}={} {}",a.name,ea[i].1,ea[i].2,b.name,eb[i].1,eb[i].2));
            return Err(gb_core::diagnostic::Diagnostic::error(
                "motion.blendSupportEvents",name,format!("/motion/clips/{}/blend",gb_core::diagnostic::pointer(name)),
                format!("{} has {} support events, {} has {}{detail}",a.name,ea.len(),b.name,eb.len()),
                Some(json!({"sources":[a.name,b.name],"counts":[ea.len(),eb.len()],"firstMismatch":mismatch.map(|i|json!({"index":i,"first":ea[i],"second":eb[i]}))})),json!({"type":"object","description":"Source support event counts, identities and order must agree"})).into());
        }
        let mut pairs=vec![[0.,0.],[1.,1.]];
        pairs.extend(self.pairs.iter().copied());
        pairs.extend(ea.iter().zip(&eb).map(|(a,b)|[a.0,b.0]));
        let spans=|c:&Clip|->Result<Vec<[f64;2]>> {
            let Some(v)=c.report.get("groundTimes") else {return Ok(vec![])};
            let rows:Vec<[f64;2]>=serde_json::from_value(v.clone())?;
            Ok(rows.into_iter().map(|r|r.map(|x|x/c.duration)).collect())
        };
        let sa=spans(a)?; let sb=spans(b)?;
        ensure!(sa.len()==sb.len(), "{at}: incompatible ground intervals");
        for (a,b) in sa.iter().zip(&sb) { pairs.extend([[a[0],b[0]],[a[1],b[1]]]); }
        pairs.sort_by(|a,b|a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        pairs.dedup_by(|a,b|(a[0]-b[0]).abs()<1e-6 && (a[1]-b[1]).abs()<1e-6);
        if let Some(w)=pairs.windows(2).find(|w|!(w[1][0]-w[0][0]>1e-6 && w[1][1]-w[0][1]>1e-6)) {
            anyhow::bail!("{at}: source phase pairs {:?} and {:?} do not increase by more than 1e-6 in both clips",w[0],w[1]);
        }
        let midpoint = |p:[f64;2]|self.mix(p[0],p[1]);
        let mapped:Vec<_>=pairs.iter().map(|&p|midpoint(p)).collect();
        let interp=|x:f64, from:&[f64], values:&[f64]| {
            let i=from.partition_point(|&t|t<=x).saturating_sub(1).min(from.len()-2);
            let s=((x-from[i])/(from[i+1]-from[i])).clamp(0.,1.);
            values[i]*(1.-s)+values[i+1]*s
        };
        let phase=[0,1].map(|i|pairs.iter().map(|p|p[i]).collect::<Vec<_>>());
        ensure!(a.report["authoredRootMotion"]==b.report["authoredRootMotion"],"{at}: authoredRootMotion values differ ({}={}, {}={}); both sources must declare rootMotion or both omit it",a.name,a.report["authoredRootMotion"],b.name,b.report["authoredRootMotion"]);
        let roots:Vec<Vec<[f64;4]>>=clips.iter().map(|c| if c.report["authoredRootMotion"]==true {
            serde_json::from_value(c.report["travel"].clone()).context("blend requires explicit source journey samples")
        } else {Ok(vec![[0.;4];c.times.len()])}).collect::<Result<_>>()?;
        for (i,r) in roots.iter().enumerate() {
            ensure!(r.len()==clips[i].times.len(),"{at}: source travel clock differs from source pose clock");
            ensure!(r.iter().flatten().all(|x|x.is_finite()),"{at}: invalid source travel");
        }
        if a.report["loop"]==true && self.weight>0. && self.weight<1. {
            ensure!((roots[0].last().unwrap()[3]-roots[1].last().unwrap()[3]).abs()<1e-6,
                "{at}: source root yaw loop winding differs ({}={}°, {}={}°); required difference below 1e-6°",a.name,roots[0].last().unwrap()[3],b.name,roots[1].last().unwrap()[3]);
        }
        let delta=[0,1].map(|i| [0,1,2].map(|k|roots[i].last().unwrap()[k]-roots[i][0][k]));
        let distance=delta.map(len);
        if distance.iter().all(|&x|x>1e-9) {
            ensure!(dot(norm(delta[0]),norm(delta[1]))>0.99999,"{at}: source travel direction dot product is {}; required greater than 0.99999",dot(norm(delta[0]),norm(delta[1])));
        }
        let duration=self.period(d,distance)?;
        let frames=(duration*fps).ceil().max(2.);
        ensure!((frames+1.+(a.times.len()+b.times.len()+pairs.len()) as f64)*(asset.bones.len()+asset.shapes.len()).max(1) as f64<=8_000_000., "{at}: exceeds 8 million bone samples");
        let mut clock:Vec<f64>=(0..=frames as usize).map(|i|i as f64/frames).collect();
        clock.extend(mapped.iter());
        for i in 0..2 { clock.extend(clips[i].times.iter().map(|&t|interp((t as f64/d[i]).clamp(0.,1.),&phase[i],&mapped))); }
        clock.sort_by(f64::total_cmp);clock.dedup_by(|x,y|((*x-*y)*duration).abs()<duration*1e-7);
        *clock.last_mut().unwrap()=1.;
        let times:Vec<f32>=clock.iter().map(|x|(*x*duration) as f32).collect();
        ensure!(times.windows(2).all(|w|w[1]>w[0]), "{at}: output key clock too fine");
        let poser=Poser::new(asset);
        let n=poser.len();
        let mut rot=vec![vec![];n];let mut trans=vec![vec![];n];let mut scales=vec![vec![];n];
        let mut shapes=vec![vec![];asset.shapes.len()];let mut travel=Vec::new();
        // Refuse ambiguous orientation interpolation rather than silently
        // switching branches at the opposite relative orientation.
        let mut previous_source=vec![[None::<Quat>;2];n];
        let mut previous_relative=vec![None::<f64>;n];
        for &p in &clock {
            let ts=[0,1].map(|i|interp(p,&mapped,&phase[i])*d[i]);
            let mut qs=[vec![QID;n],vec![QID;n]];let mut ps=[poser.rest_local.clone(),poser.rest_local.clone()];let mut sc=[vec![[1.;3];n],vec![[1.;3];n]];
            for i in 0..2 { clips[i].sample(ts[i], &mut qs[i],&mut ps[i],&mut sc[i]); }
            for k in 0..n {
                for i in 0..2 {
                    qs[i][k]=quat_normalize(qs[i][k]);
                    if previous_source[k][i].is_some_and(|a|(0..4).map(|j|a[j]*qs[i][k][j]).sum::<f64>()<0.) {
                        qs[i][k]=qs[i][k].map(|x|-x);
                    }
                    previous_source[k][i]=Some(qs[i][k]);
                }
                let dot=(0..4).map(|j|qs[0][k][j]*qs[1][k][j]).sum::<f64>();
                if self.weight>0. && self.weight<1. {
                    // Individual source interpolation is shortest-path;
                    // adjacent blended output must not flip across a 180°
                    // relative orientation. Compare physical output as well.
                    ensure!(dot.abs()>1e-5 && previous_relative[k].is_none_or(|x|x*dot>0.),"{at}: ambiguous half-turn between source rotations for {}",asset.bones[k].name);
                }
                previous_relative[k]=Some(dot);
                let mut q=quat_slerp(qs[0][k],qs[1][k],self.weight);
                if let Some(prev)=rot[k].last().copied() {
                    let prev:[f32;4]=prev;
                    let dot=(0..4).map(|i|prev[i] as f64*q[i]).sum::<f64>();
                    // A slightly relaxed bound for the previous f32 quaternion, not the exact trigonometric constant.
                    #[expect(clippy::approx_constant, reason = "preserve authored blend tolerance after f32 storage")]
                    const MIN_ADJACENT_DOT:f64=0.7071067;
                    if self.weight>0. && self.weight<1. { ensure!(dot.abs()>MIN_ADJACENT_DOT, "{at}: incompatible rotation winding or too-large adjacent blend step at {}",asset.bones[k].name); }
                    if dot<0. {q=q.map(|x|-x);}
                }
                rot[k].push(q.map(|x|x as f32));
                trans[k].push(self.mix3(ps[0][k],ps[1][k]).map(|x|x as f32));
                scales[k].push(self.mix3(sc[0][k],sc[1][k]).map(|x|x as f32));
            }
            let ws=[a.shape_weights(ts[0],shapes.len()),b.shape_weights(ts[1],shapes.len())];
            for (k,s) in shapes.iter_mut().enumerate(){s.push(self.mix(ws[0][k],ws[1][k]) as f32);}
            let paths=[0,1].map(|i| {
                let (l,r,s)=clips[i].between(ts[i]);
                [0,1,2,3].map(|k|roots[i][l][k]*(1.-s)+roots[i][r][k]*s)
            });
            travel.push([0,1,2,3].map(|k|self.mix(paths[0][k],paths[1][k])));
        }
        ensure!(travel.windows(2).all(|w|(w[1][3]-w[0][3]).abs()<179.),"{at}: root yaw step too large; increase sampling");
        let mut tracks=Vec::new();
        for k in 0..n {
            // Preserve every explicit source channel, but do not introduce
            // bind-only scale or rotation channels into the rig contract.
            for ch in 0..3 {
                if clips.iter().any(|c|c.tracks.iter().any(|t|t.bone==k && matches!((&t.channel,ch),(Channel::Rotation(_),0)|(Channel::Translation(_),1)|(Channel::Scale(_),2)))) {
                    tracks.push(Track{bone:k,channel:match ch {0=>Channel::Rotation(std::mem::take(&mut rot[k])),1=>Channel::Translation(std::mem::take(&mut trans[k])),_=>Channel::Scale(std::mem::take(&mut scales[k]))}});
                }
            }
        }
        let explicit=clips.iter().any(|c|c.report["authoredRootMotion"]==true);
        let events:Vec<_>=ea.iter().zip(&eb).map(|(a,b)|{let p=self.mix(a.0,b.0);json!({"foot":a.1,"type":a.2,"phase":p,"time":p*duration})}).collect();
        let mut report=json!({"name":name,"engine":"graded","duration":duration,"frames":times.len(),"loop":a.report["loop"],"type":a.report["type"],"base":"rest","underlay":"rest","authored":true,"supportIntent":"explicit","grounded":a.report["grounded"],"events":events,"speed":len(self.mix3(delta[0],delta[1]))/duration,"graded":{"sources":self.sources,"weight":self.weight,"speedMultiplier":self.speed,"phasePairs":pairs,"contactNote":"aligned authored events; actual blend contacts must be checked, not assumed planted"}});
        if let Some(v)=a.report.get("groundIntent"){report["groundIntent"]=v.clone();}
        if !sa.is_empty(){report["groundTimes"]=json!(sa.iter().zip(sb).map(|(a,b)|[0,1].map(|k|self.mix(a[k],b[k])*duration)).collect::<Vec<_>>());}
        if explicit {report["authoredRootMotion"]=json!(true);report["travel"]=json!(travel);report["travelTimes"]=json!(times);}
        let shapes=shapes.into_iter().enumerate().filter(|(_,s)|s.iter().any(|&x|x!=0.)).collect();
        Ok(Clip{name:name.into(),duration,times,tracks,report,shapes,glides:vec![],before:None,dents:vec![],pressed:vec![],skin_anchor_triangles:vec![],settle_pressure:vec![]})
    }
}

#[cfg(test)]
mod blend_field_fact_tests {
    use super::*;

    #[test]
    fn documented_blend_values_are_accepted_by_reader() {
        let recipe = Recipe(json!({"motion":{"clips":{"first":{"tracks":{}},"second":{"tracks":{}}}}}));
        let mut spec = json!({"blend":["first","second"],"weight":0.5});
        for f in BLEND_FIELDS {
            spec[f.key] = serde_json::from_str::<Value>(f.example.unwrap()).unwrap();
        }
        assert!(Blend::read(&recipe, "test", &spec).is_ok());
        spec["speed"] = json!(-1);
        assert!(Blend::read(&recipe, "test", &spec).is_err());
        spec["speed"] = json!(1);
        spec["phasePairs"] = json!([[0.4,0.6],[0.6,0.4]]);
        assert!(Blend::read(&recipe, "test", &spec).is_err());
        spec["phasePairs"] = json!([]);
        spec["extra"] = json!(true);
        assert!(Blend::read(&recipe, "test", &spec).is_err());
    }
}
