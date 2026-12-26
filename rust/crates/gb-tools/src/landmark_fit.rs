//! Optional 3D landmark fitting over a draft skeleton. This first route
//! deliberately handles direct, free one-shots only; no inferred contacts,
//! procedural underlay, scale fitting, or change to the rig.
use crate::reach::{self, Body, Limit};
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_motion::{Clip, Poser};
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, fs, path::Path, time::Instant};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Spec {
    units: String,
    frame: String,
    clip: String,
    interval: [f64; 2],
    rotations: Vec<String>,
    #[serde(default)]
    root_translation: bool,
    landmarks: BTreeMap<String, Mapping>,
    samples: Vec<Sample>,
    #[serde(default = "iterations")]
    iterations: usize,
    #[serde(default = "huber")]
    huber_m: f64,
    #[serde(default = "regularization")]
    pose_weight: f64,
    #[serde(default = "regularization")]
    warm_weight: f64,
}
fn iterations() -> usize { 24 }
fn huber() -> f64 { 0.04 }
fn regularization() -> f64 { 1e-4 }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mapping {
    bone: String,
    #[serde(default)]
    offset_m: V3,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    time: f64,
    points: BTreeMap<String, Option<Observation>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    position: V3,
    #[serde(default = "one")]
    confidence: f64,
}
fn one() -> f64 { 1.0 }

#[derive(Clone)]
struct Landmark { name: String, bone: usize, local: V3 }

#[derive(Clone, Copy)]
enum Control { Hinge(usize), Free(usize), Root }
impl Control {
    fn len(self) -> usize { match self { Self::Hinge(_) => 1, _ => 3 } }
    fn bone(self) -> usize { match self { Self::Hinge(i) | Self::Free(i) => i, Self::Root => 0 } }
}

fn rotation_vector(mut q: Quat) -> V3 {
    q = quat_normalize(q);
    if q[3] < 0. { q = q.map(|v| -v); }
    let v = [q[0], q[1], q[2]];
    let r = len(v);
    if r <= 1e-12 { return [0.; 3]; }
    scale(v, 2. * r.atan2(q[3]) / r)
}
fn rotate_vector(v: V3) -> Quat {
    let a = len(v);
    if a <= 1e-12 { QID } else { quat_axis_angle(scale(v, 1. / a), a) }
}
/// A half-turn has two equivalent signed representations. Projecting
/// a wrapped -π onto [0,π] would erase a valid +π hinge (and vice versa).
/// Prefer the representative nearest the allowed interval, then the
/// neighboring parameter on an ambiguous seam. This also handles q and -q.
fn hinge(q: Quat, axis: V3, min: f64, max: f64, near: Option<f64>) -> f64 {
    use std::f64::consts::{PI,TAU};
    let raw = 2. * dot([q[0], q[1], q[2]], axis).atan2(q[3]);
    let t = (raw + PI).rem_euclid(TAU) - PI;
    let near = near.unwrap_or(if raw.abs() <= PI + 1e-9 { raw } else { t });
    let distance = |x: f64| (x-x.clamp(min,max)).abs();
    [t,t+TAU,t-TAU].into_iter().min_by(|&a,&b| {
        let (da,db)=(distance(a),distance(b));
        if (da-db).abs() > 1e-9 { da.total_cmp(&db) }
        else { (a-near).abs().total_cmp(&(b-near).abs()) }
    }).unwrap()
}
fn angle(a: Quat, b: Quat) -> f64 {
    2. * a.iter().zip(b).map(|(x, y)| x*y).sum::<f64>().abs().min(1.).acos()
}

struct Fit<'a> {
    body: &'a Body,
    asset: &'a Asset,
    controls: Vec<Control>,
    marks: Vec<Landmark>,
    scale: f64,
    huber: f64,
    reference_length_m: f64,
    pose_weight: f64,
    warm_weight: f64,
}

impl Fit<'_> {
    fn parameters(&self, pose: &Poser, near: Option<&[f64]>) -> Vec<f64> {
        let mut out = vec![];
        for c in &self.controls {
            match *c {
                Control::Hinge(i) => if let Limit::Hinge { axis,min,max,.. } = self.body.limits[i] { out.push(hinge(pose.q[i], axis,min,max,near.map(|x|x[out.len()]))); },
                Control::Free(i) => out.extend(rotation_vector(pose.q[i])),
                Control::Root => out.extend(scale(sub(pose.t[0], pose.rest_local[0]), self.scale/self.reference_length_m)),
            }
        }
        out
    }

    // Local rotations in the translation-only bind convention, plus the
    // optional scene-root displacement. Every evaluation projects constraints.
    fn pose(&self, before: &Poser, x: &[f64], lock_root: bool) -> Poser {
        let mut p = before.clone();
        let mut k = 0;
        for &c in &self.controls {
            let i = c.bone();
            match c {
                Control::Hinge(_) => p.q[i] = reach::project(&self.body.limits[i], QID, x[k]).0,
                Control::Free(_) => p.q[i] = reach::project(&self.body.limits[i], rotate_vector([x[k],x[k+1],x[k+2]]), 0.).0,
                Control::Root if !lock_root => p.t[0] = add(p.rest_local[0], scale([x[k], x[k+1], x[k+2]], self.reference_length_m/self.scale)),
                Control::Root => {},
            }
            k += c.len();
        }
        p
    }

    // Frame is recipeWorld: the draft floor shift is removed from the
    // world position, before converting to metres. Local offsets are in
    // recipe units, in the actual translation-only export bind axes.
    fn points(&self, p: &Poser) -> Vec<V3> {
        let (q, w) = p.world_all();
        self.marks.iter().map(|m| scale(sub(add(w[m.bone],quat_rotate(q[m.bone],m.local)), [0.,self.asset.ground,0.]),self.scale)).collect()
    }

    fn objective(&self, p: &[V3], obs: &[Option<&Observation>], x: &[f64], prior: &[f64], warm: &[f64]) -> f64 {
        let data: f64 = p.iter().zip(obs).filter_map(|(p,o)| o.map(|o| (len(sub(*p,o.position)),o.confidence))).map(|(r,w)| {
            w * if r <= self.huber { r*r } else { self.huber*(2.*r-self.huber) }
        }).sum();
        // All x are dimensionless: radians or root displacement / L.
        // Data terms have units m²; multiply regularization by L². This
        // prefers the authored pose and neighboring correction without
        // rewarding large twists when noisy points barely constrain them.
        data + self.reference_length_m.powi(2) * x.iter().zip(prior).zip(warm).map(|((x,p),w)| self.pose_weight*(x-p).powi(2) + self.warm_weight*(x-w).powi(2)).sum::<f64>()
    }

    fn solve(&self, before: &Poser, obs: &[Option<&Observation>], previous: Option<(&[f64], &[f64])>, lock_root: bool, max: usize) -> (Poser, usize, usize, Vec<f64>) {
        let prior = self.parameters(before,previous.map(|(_,p)|p));
        let n = prior.len();
        let warm: Vec<f64> = if let Some((x,p)) = previous { prior.iter().zip(x).zip(p).map(|((a,b),c)| a+b-c).collect() } else { prior.clone() };
        let mut x = self.parameters(&self.pose(before, &warm, lock_root),Some(&warm));
        let start = self.parameters(&self.pose(before, &prior, lock_root),Some(&prior));
        let cost = |x: &[f64]| self.objective(&self.points(&self.pose(before,x,lock_root)),obs,x,&prior,&warm)/self.reference_length_m.powi(2);
        if cost(&start) < cost(&x) { x = start; }
        let mut iter = 0;
        let mut rank = 0;
        for _ in 0..max {
            iter += 1;
            let p = self.points(&self.pose(before,&x,lock_root));
            let mut gram = vec![vec![0.; n]; n];
            let mut rhs = vec![0.; n];
            let eps = 1e-5;
            let cols: Vec<Vec<V3>> = (0..n).map(|d| {
                let mut a = x.clone(); let mut b = x.clone();
                a[d] += eps; b[d] -= eps;
                self.points(&self.pose(before,&a,lock_root)).into_iter().zip(self.points(&self.pose(before,&b,lock_root))).map(|(u,v)| scale(sub(u,v), 0.5/eps)).collect()
            }).collect();
            for (m, o) in obs.iter().enumerate().filter_map(|(m,o)|o.map(|o|(m,o))) {
                let residual = sub(o.position,p[m]);
                let w = o.confidence * (self.huber / len(residual).max(self.huber)).min(1.);
                for i in 0..n {
                    rhs[i] += w*dot(cols[i][m],residual);
                    for j in 0..=i { gram[i][j] += w*dot(cols[i][m],cols[j][m]); }
                }
            }
            for i in 0..n { for j in 0..i { gram[j][i] = gram[i][j]; } }
            rank = matrix_rank(gram.clone());
            let length2 = self.reference_length_m.powi(2);
            for i in 0..n {
                // Divide the entire system and line-search cost by L² for
                // numerical scale invariance. This is the half-gradient of
                // Huber data + quadratic priors and matching IRLS normal
                // matrix. Damping stabilizes the step only, not the pose.
                for j in 0..n {gram[i][j]/=length2;}
                rhs[i]/=length2;
                gram[i][i] += self.pose_weight + self.warm_weight + 2e-5;
                rhs[i] += self.pose_weight*(prior[i]-x[i]) + self.warm_weight*(warm[i]-x[i]);
            }
            let Some(delta) = linear(gram, rhs) else { break; };
            let biggest = delta.iter().map(|v|v.abs()).fold(0.,f64::max);
            if biggest < 1e-7 { break; }
            let base = cost(&x);
            let mut step = (0.25 / biggest).min(1.);
            let mut accepted = false;
            for _ in 0..10 {
                let next: Vec<_> = x.iter().zip(&delta).map(|(a,b)|a+step*b).collect();
                let next = self.parameters(&self.pose(before,&next,lock_root),Some(&next));
                if cost(&next) < base - 1e-13 { x = next; accepted = true; break; }
                step *= 0.5;
            }
            if !accepted { break; }
        }
        (self.pose(before,&x,lock_root),iter,rank,x)
    }
}

// Tiny dense pivoted elimination, only on explicitly selected DOFs (at most 48).
fn linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for k in 0..n {
        let p = (k..n).max_by(|&i,&j|a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        if a[p][k].abs() < 1e-14 { return None; }
        a.swap(k,p); b.swap(k,p);
        for i in k+1..n {
            let f = a[i][k]/a[k][k];
            for j in k..n { a[i][j] -= f*a[k][j]; }
            b[i] -= f*b[k];
        }
    }
    let mut x = vec![0.;n];
    for i in (0..n).rev() { x[i] = (b[i] - (i+1..n).map(|j|a[i][j]*x[j]).sum::<f64>())/a[i][i]; }
    x.iter().all(|v|v.is_finite()).then_some(x)
}

fn matrix_rank(mut a: Vec<Vec<f64>>) -> usize {
    let n = a.len();
    let largest = a.iter().flatten().map(|x|x.abs()).fold(0.,f64::max);
    if largest == 0. { return 0; }
    let mut r = 0;
    for k in 0..n {
        let Some(p) = (r..n).max_by(|&i,&j|a[i][k].abs().total_cmp(&a[j][k].abs())) else { break; };
        if a[p][k].abs() <= largest*1e-7 { continue; }
        a.swap(r,p);
        for i in r+1..n {
            let f = a[i][k]/a[r][k];
            for j in k..n { a[i][j] -= f*a[r][j]; }
        }
        r += 1;
    }
    r
}

fn sample(asset: &Asset, c: &Clip, t: f64) -> Poser {
    let mut p = Poser::new(asset);
    let mut sc = vec![[1.;3];p.len()];
    c.sample(t,&mut p.q,&mut p.t,&mut sc);
    p
}

fn bake(asset: &Asset, recipe: &Recipe, clip: &str) -> Result<Clip> {
    let mut clips = gb_motion::posed_clips(asset,recipe,Some(&[clip.to_owned()]))?;
    ensure!(clips.len()==1,"motion fit expected exactly one selected clip");
    let c=clips.remove(0);
    // Match the standard exporter: internal posed clips retain journey
    // metadata but not scene travel in their local channels.
    if c.report["authoredRootMotion"]==true {gb_game::meta::with_authored_root_motion(&c,1.)} else {Ok(c)}
}

pub(crate) fn finite(v: V3) -> bool { v.iter().all(|x|x.is_finite() && x.abs() <= 1e4) }

fn validate(recipe: &Recipe, spec: &Spec, asset: &Asset, body: &Body) -> Result<(Vec<Control>, Vec<Landmark>, f64)> {
    ensure!(spec.units=="meters" && spec.frame=="recipeWorld", "motion fit: use units: meters and frame: recipeWorld (+Y up, +Z forward, without the floor shift)");
    let meters = recipe.get("scale")["metersPerUnit"].as_f64().filter(|x|x.is_finite() && *x>0.)
        .context("motion fit requires explicit scale.metersPerUnit, not a measured or implicit scale")?;
    let motion = recipe.get("motion");
    let clip = motion["clips"][&spec.clip].as_object().context("motion fit: name an existing direct-rest clip")?;
    let length = clip.get("length").and_then(Value::as_f64).filter(|x|*x>0. && *x<=60.).context("motion fit: selected clip needs explicit length in (0,60] seconds")?;
    ensure!(spec.interval==[0.,length],"motion fit: this route supports only interval [0,clip.length]; missing observations are allowed");
    ensure!(clip.get("ground")==Some(&json!(false)) && clip.get("loop").is_none_or(|v|v==false)
        && clip.get("from").is_none_or(|v|v=="rest"),"motion fit supports only ungrounded direct-rest one-shots: use ground:false and from:rest");
    ensure!(clip.keys().all(|k|matches!(k.as_str(),"from"|"length"|"loop"|"ground"|"tracks"|"rootMotion")),
        "motion fit: selected clip uses procedural, copied, driven, or contact operations; use a direct-rest one-shot without them");
    let tracks = clip.get("tracks").and_then(Value::as_object).context("motion fit: selected clip needs tracks (an empty object is allowed)")?;
    ensure!(!motion["clips"].as_object().unwrap().iter().any(|(n,v)|n!=&spec.clip && v["copy"]==spec.clip), "motion fit: another clip copies this one; fit an independent named clip so other motion is not changed");
    ensure!(!gb_motion::correct::read(recipe)?.iter().any(|c|c.clip==spec.clip),"motion fit: selected clip has correction rows; fit an independent direct clip");
    ensure!(!motion["touches"].as_array().into_iter().flatten().any(|v|v.get("clips").and_then(Value::as_array).is_none_or(|names| names.is_empty() || names.iter().any(|n|n==&spec.clip))),"motion fit: selected clip has declared touches; contact-aware fitting is not supported yet");
    ensure!(asset.layout.glides.is_empty() && asset.layout.links.is_empty() && asset.layout.pads.is_empty() && asset.layout.loose.is_empty()
        && asset.layout.soft.is_empty() && asset.layout.cages.is_empty(),
        "motion fit: this initial draft solver does not handle glide, link, pad, loose/soft skin or cage interactions");
    // Direct-rest one-shots use only chains with explicit one-shot
    // contacts in record.rs. Ordinary implicit tails are inactive here.
    // Use the expanded recipe just as the recorder does for repeated parts.
    let expanded=recipe.expanded()?;
    let active: Vec<_> = if asset.layout.spine.is_some() {
        gb_motion::dynamic_chains(asset,&expanded,&Poser::new(asset))?.into_iter()
            .filter(|c|!c.contacts.is_empty()).map(|c|c.name).collect()
    } else { vec![] };
    ensure!(active.is_empty(),"motion fit: secondary dynamics run in this one-shot for {}; set that limb's dynamics:false or that part's params.dynamics:false (or remove its dynamics) before fitting",active.join(", "));
    ensure!(spec.iterations>0 && spec.iterations<=40 && spec.huber_m.is_finite() && (0.001..=10.).contains(&spec.huber_m),
        "motion fit: iterations 1..40 and huberM 0.001..10");
    ensure!((0.0..=1.0).contains(&spec.pose_weight) && (0.0..=1.0).contains(&spec.warm_weight),
        "motion fit: poseWeight and warmWeight must be in 0..1");
    ensure!(!spec.samples.is_empty() && spec.samples.len()<=128 && spec.samples.windows(2).all(|w|w[0].time<w[1].time)
        && spec.samples.iter().all(|s|s.time.is_finite() && (0.0..=length).contains(&s.time)),
        "motion fit: 1..128 ordered, distinct sample times within the interval");
    ensure!((1..=32).contains(&spec.landmarks.len()),"motion fit: map 1..32 landmarks");
    let mut controls = vec![];
    let mut names = BTreeSet::new();
    for n in &spec.rotations {
        let &i = asset.bone_index.get(n).with_context(||format!("motion fit: unknown rotation bone {n}"))?;
        ensure!(i!=0 && names.insert(n.as_str()),"motion fit: select distinct non-root rotation bones; use rootTranslation for travel");
        controls.push(match body.limits[i] {
            Limit::Fixed => anyhow::bail!("motion fit: {n} is fixed; omit its rotation"),
            Limit::Hinge { min,max,.. } => { ensure!(min>=-std::f64::consts::PI && max<=std::f64::consts::PI, "motion fit: hinge {n} outside the first route’s ±180 degree rest-relative range"); Control::Hinge(i) },
            _ => Control::Free(i),
        });
    }
    if spec.root_translation {
        if let Some(r) = clip.get("rootMotion") {
            let rows: Vec<[f64;5]> = serde_json::from_value(r.clone()).context("motion fit: invalid rootMotion")?;
            ensure!(rows.iter().all(|r|r[4]==0.),"motion fit: rootTranslation selection cannot preserve an existing yaw path; omit it or use an independent clip");
        }
        controls.push(Control::Root);
    }
    let dofs: usize = controls.iter().map(|c|c.len()).sum();
    ensure!((1..=48).contains(&dofs) && (spec.samples.len()+2)*spec.iterations*dofs*asset.bones.len()*2 <= 40_000_000
        && (spec.samples.len()+2)*spec.iterations*dofs*dofs*spec.landmarks.len() <= 120_000_000,
        "motion fit: pick fewer than 49 DOFs or fewer samples/iterations; bounded FK work exceeded");
    for (k, track) in tracks {
        let (name, channel) = k.strip_prefix("bone:").and_then(|s|s.rsplit_once('.')).context("motion fit: only direct bone rotation/translation tracks in selected clip")?;
        ensure!(matches!(channel,"rotation"|"translation"),"motion fit: selected clip track {k} not supported");
        ensure!(!track.get("chain").and_then(Value::as_array).into_iter().flatten().any(|n|n.as_str().is_some_and(|n| names.contains(n)) && channel=="rotation")
            && !(names.contains(name) && channel=="rotation" && track.get("chain").is_some()),"motion fit: selected rotations share a chained track {k}; use separate direct tracks to preserve other channels");
    }
    let marks: Vec<_> = spec.landmarks.iter().map(|(name,m)| {
        ensure!(!name.is_empty() && finite(m.offset_m),"motion fit: invalid mapping for {name}");
        let &bone = asset.bone_index.get(&m.bone).with_context(||format!("motion fit: {name} maps to unknown bone {}",m.bone))?;
        ensure!(bone!=0,"motion fit: {name} maps to the scene root, not a recipe-space joint; map an anatomical bone instead");
        Ok(Landmark { name:name.clone(),bone,local:scale(m.offset_m,1./meters) })
    }).collect::<Result<_>>()?;
    let mut visible = 0;
    for s in &spec.samples {
        for (n,o) in &s.points {
            ensure!(spec.landmarks.contains_key(n),"motion fit: unmapped observation {n}");
            if let Some(o)=o {
                ensure!(finite(o.position) && (0.0..=1.).contains(&o.confidence),"motion fit: invalid position/confidence for {n}");
                visible += usize::from(o.confidence>0.);
            }
        }
    }
    ensure!(visible>0,"motion fit: no visible landmarks with positive confidence");
    Ok((controls,marks,meters))
}

fn row_time(rows: &[Sample], time: f64) -> Option<&Sample> { rows.iter().find(|s|s.time==time) }
fn observations<'a>(marks: &[Landmark], row: Option<&'a Sample>) -> Vec<Option<&'a Observation>> {
    marks.iter().map(|m|row.and_then(|s|s.points.get(&m.name)).and_then(Option::as_ref).filter(|o|o.confidence>0.)).collect()
}

fn evaluate(fit: &Fit, before: &Clip, after: &Clip, t: f64, targets: &[Option<&Observation>], kind: &str) -> Value {
    let b = fit.points(&sample(fit.asset,before,t));
    let a = fit.points(&sample(fit.asset,after,t));
    let rows: Vec<Value> = fit.marks.iter().zip(b).zip(a).zip(targets).map(|(((m,b),a),o)| {
        match o {
            Some(o) => json!({"landmark":m.name,"confidence":o.confidence,"targetM":o.position,"beforeM":b,"afterM":a,
                "beforeResidualM":len(sub(b,o.position)),"afterResidualM":len(sub(a,o.position))}),
            None => json!({"landmark":m.name,"observed":false,"beforeM":b,"afterM":a}),
        }
    }).collect();
    json!({"time":t,"kind":kind,"landmarks":rows})
}

fn summary(rows: &[Value]) -> Value {
    let mut weighted = [0.;2];
    let mut max = [0f64;2];
    let mut weight = 0.;
    let mut count = 0;
    for row in rows.iter().flat_map(|r|r["landmarks"].as_array().unwrap()) {
        if let Some(w)=row["confidence"].as_f64() {
            weight += w; count += 1;
            for (i,k) in ["beforeResidualM","afterResidualM"].iter().enumerate() {
                let x = row[k].as_f64().unwrap();
                weighted[i] += w*x*x;
                max[i] = max[i].max(x);
            }
        }
    }
    json!({"observations":count,"weight":weight,"beforeRmsM":(weight>0.).then(||(weighted[0]/weight).sqrt()),
        "afterRmsM":(weight>0.).then(||(weighted[1]/weight).sqrt()),
        "beforeMaxM":(weight>0.).then_some(max[0]),"afterMaxM":(weight>0.).then_some(max[1])})
}

fn control_observed(body: &Body, c: Control, marks: &[Landmark], visible: impl Iterator<Item=usize>, t: f64) -> bool {
    if matches!(c,Control::Root) && t==0. {return false;}
    visible.into_iter().any(|i| {
        if matches!(c,Control::Root) {return true;}
        let m=&marks[i];
        let b=c.bone();
        if m.bone==b {return len(m.local)>1e-12;}
        let mut p=body.parent[m.bone];
        while let Some(i)=p {if i==b {return true;} p=body.parent[i];}
        false
    })
}

fn run(recipe: &Recipe, spec: &Spec) -> Result<(Value, Value)> {
    let started = Instant::now();
    let expanded = recipe.expanded()?;
    let asset = gb_rig::asset::draft(&expanded)?;
    let body = Body::new(&expanded,&asset)?;
    let (controls,marks,meters) = validate(recipe,spec,&asset,&body)?;
    // A joint with no visible descendant (or off-pivot point on itself)
    // cannot affect any observation. Keep that whole authored track verbatim.
    let observed = |c: Control, marks: &[Landmark], seen: &[Option<&Observation>], t: f64| {
        control_observed(&body,c,marks,seen.iter().enumerate().filter_map(|(i,o)|o.is_some().then_some(i)),t)
    };
    let (controls,skipped): (Vec<_>,Vec<_>)=controls.into_iter().partition(|c|
        spec.samples.iter().any(|s|observed(*c,&marks,&observations(&marks,Some(s)),s.time)));
    let skipped: Vec<_> = skipped.iter().map(|c|if matches!(c,Control::Root) {"rootTranslation".to_owned()}else{body.names[c.bone()].clone()}).collect();
    let fit_root=controls.iter().any(|c|matches!(c,Control::Root));
    // A physical characteristic length from the rest skeleton and mapped
    // offsets, not the noisy observation cloud. Exclude the scene root
    // because its grounded origin is not a physical joint.
    let mut low=[f64::INFINITY;3];
    let mut high=[f64::NEG_INFINITY;3];
    for b in asset.bones.iter().filter(|b|b.parent.is_some()) {
        for k in 0..3 {low[k]=low[k].min(b.rest[k]);high[k]=high[k].max(b.rest[k]);}
    }
    let span=len(sub(high,low))*meters;
    let offset=marks.iter().map(|m|2.*len(m.local)*meters).fold(0.,f64::max);
    let reference_length_m=if span.is_finite() && span.max(offset)>0. {span.max(offset)} else if offset>0. {offset} else {meters};
    ensure!(reference_length_m.is_finite() && reference_length_m.powi(2)>0. && reference_length_m.powi(2).is_finite(),
        "motion fit: rig scale cannot supply a finite positive squared reference length");
    let fit = Fit { body:&body, asset:&asset, controls, marks, scale:meters, huber:spec.huber_m,
        reference_length_m, pose_weight:spec.pose_weight, warm_weight:spec.warm_weight };
    let before = bake(&asset,&expanded,&spec.clip)?;
    let setup_ms = started.elapsed().as_secs_f64()*1000.;
    ensure!((before.duration-spec.interval[1]).abs()<1e-7, "motion fit: selected clip's baked duration differs from requested interval");
    let mut times: Vec<f64> = spec.samples.iter().map(|s|s.time).collect();
    times.extend(spec.interval);
    times.sort_by(f64::total_cmp); times.dedup();
    let mut tracks = BTreeMap::<String,Vec<[f64;4]>>::new();
    let mut travel = vec![];
    let mut solves = vec![];
    // Keep warm correction history only at observations of each control;
    // hidden controls are not in the normal system and do not emit interior
    // keys. The serialized continuous track bridges the neighboring keys.
    let mut previous: Vec<Option<(Vec<f64>,Vec<f64>)>> = vec![None;fit.controls.len()];
    let mut gaps=vec![Vec::<f64>::new();fit.controls.len()];
    for &t in &times {
        let old = sample(&asset,&before,t);
        let seen = observations(&fit.marks,row_time(&spec.samples,t));
        let active: Vec<_>=fit.controls.iter().enumerate().filter_map(|(i,c)|
            observed(*c,&fit.marks,&seen,t).then_some(i)).collect();
        let local=Fit{controls:active.iter().map(|&i|fit.controls[i]).collect(),marks:fit.marks.clone(),..fit};
        let mut warm_x=vec![];
        let mut warm_prior=vec![];
        let raw=local.parameters(&old,None);
        let mut k=0;
        for &i in &active {
            let n=fit.controls[i].len();
            let (x,p)=previous[i].clone().unwrap_or_else(||(raw[k..k+n].to_vec(),raw[k..k+n].to_vec()));
            warm_x.extend(x);warm_prior.extend(p);k+=n;
        }
        let prior=local.parameters(&old,Some(&warm_prior));
        let (pose,iterations,rank,parameters) = if active.is_empty() {
            (old.clone(),0,0,vec![])
        } else {
            local.solve(&old,&seen,Some((&warm_x,&warm_prior)),t==0.,spec.iterations)
        };
        let mut k=0;
        for &i in &active {
            let n=fit.controls[i].len();
            previous[i]=Some((parameters[k..k+n].to_vec(),prior[k..k+n].to_vec()));
            k+=n;
        }
        let mut limits = vec![];
        for (i,c) in fit.controls.iter().enumerate() {
            if !active.contains(&i) {
                gaps[i].push(t);
                // Missing endpoints retain the authored boundary pose/path.
                // At time zero scene travel remains locked by convention.
                if !spec.interval.contains(&t) {continue;}
            }
            match *c {
                Control::Root => {
                    let [x,y,z] = sub(pose.t[0],pose.rest_local[0]);
                    travel.push(if t==0. { [0.;5] } else { [t,x,y,z,0.] });
                },
                _ => {
                    let i = c.bone();
                    let [x,y,z] = reach::track_euler(pose.q[i]);
                    tracks.entry(format!("bone:{}.rotation",body.names[i])).or_default().push([t,x,y,z]);
                    let h = match body.limits[i] { Limit::Hinge {axis,min,max,..}=>hinge(pose.q[i],axis,min,max,None),_=>0. };
                    let (_,_,active) = reach::project(&body.limits[i],pose.q[i],h);
                    if !active.is_empty() { limits.push(json!({"bone":body.names[i],"active":active})); }
                }
            }
        }
        let active_dofs:usize=local.controls.iter().map(|c|c.len()).sum();
        solves.push(json!({"time":t,"visible":seen.iter().flatten().count(),"iterations":iterations,"rankEstimate":rank,
            "selectedDofs":active_dofs,"underconstrained":rank<active_dofs,
            "activeLimits":limits}));
    }
    let solve_ms = started.elapsed().as_secs_f64()*1000.-setup_ms;
    let mut candidate = recipe.0.clone();
    let clip = &mut candidate["motion"]["clips"][&spec.clip];
    let original = clip["tracks"].as_object().unwrap();
    let untouched: Vec<String> = original.keys().filter(|k|!tracks.contains_key(*k)).cloned().collect();
    let changed: Vec<String> = tracks.keys().cloned().collect();
    for (k,rows) in tracks {
        clip["tracks"][k] = json!({"keys":rows,"interpolation":"continuous"});
    }
    if fit_root { clip["rootMotion"]=json!(travel); }
    let root_retained=!fit_root && clip.get("rootMotion").is_some();
    // Reparse serialized ordinary recipe data, not the optimizer's pose buffer.
    let saved = Recipe::from_value(serde_json::from_slice(&serde_json::to_vec(&candidate)?)?)?;
    let after = bake(&asset,&*saved.expanded()?,&spec.clip)?;
    let measured: Vec<_> = spec.samples.iter().map(|s|evaluate(&fit,&before,&after,s.time,&observations(&fit.marks,Some(s)),"observed")).collect();
    let mut mids = vec![];
    // Midpoints only have a target when both bounding observations are present.
    // They are interpolation checks, not new measured evidence.
    for w in spec.samples.windows(2) {
        let a=observations(&fit.marks,Some(&w[0])); let b=observations(&fit.marks,Some(&w[1]));
        let interpolated: Vec<_> = a.into_iter().zip(b).map(|(a,b)|match (a,b) {
            (Some(a),Some(b)) => Some(Observation { position:lerp3(a.position,b.position,0.5),confidence:a.confidence.min(b.confidence) }),
            _ => None,
        }).collect();
        mids.push(evaluate(&fit,&before,&after,(w[0].time+w[1].time)*0.5,&interpolated.iter().map(Option::as_ref).collect::<Vec<_>>(),"interpolated midpoint"));
    }
    // Check every exported draft key and midpoint, not just solved poses:
    // quaternion spline interpolation can escape a cone or twist bound.
    let key_times: Vec<f64> = after.times.iter().map(|&t|t as f64).collect();
    let times_checked = key_times.len()*2-1;
    let mut limit_off = BTreeMap::<String,(f64,f64)>::new();
    // Sample actual prior and candidate tracks, not the per-observation
    // optimizer buffer. Report local angular speeds, without imposing a gate.
    let mut clock:Vec<_>=key_times.iter().copied().chain(key_times.windows(2).map(|w|(w[0]+w[1])*0.5)).collect();
    clock.sort_by(f64::total_cmp);
    let mut motion = BTreeMap::<String,([f64;2],[f64;2],f64,f64)>::new();
    let mut previous_pose:Option<(f64,Poser,Poser)>=None;
    for t in clock {
        let p = sample(&asset,&after,t);
        let old=sample(&asset,&before,t);
        for c in &fit.controls {
            if matches!(c,Control::Root) {continue;}
            let i=c.bone();
            let row=motion.entry(body.names[i].clone()).or_insert(([0.;2],[0.;2],0.,0.));
            let off_prior=angle(quat_normalize(p.q[i]),quat_normalize(old.q[i])).to_degrees();
            if off_prior>row.2 {row.2=off_prior;row.3=t;}
            if let Some((last,a,b))=&previous_pose {
                let dt=t-last;
                if dt>0. {
                    let speeds=[angle(quat_normalize(a.q[i]),quat_normalize(old.q[i])).to_degrees()/dt,
                        angle(quat_normalize(b.q[i]),quat_normalize(p.q[i])).to_degrees()/dt];
                    for k in 0..2 { if speeds[k]>row.0[k] {row.0[k]=speeds[k];row.1[k]=t;} }
                }
            }
            let h=match body.limits[i] {Limit::Hinge {axis,min,max,..}=>hinge(p.q[i],axis,min,max,None),_=>0.};
            let (bounded,_,_) = reach::project(&body.limits[i],p.q[i],h);
            let off=angle(quat_normalize(p.q[i]),quat_normalize(bounded)).to_degrees();
            let e=limit_off.entry(body.names[i].clone()).or_insert((0.,t));
            if off>e.0 { *e=(off,t); }
        }
        previous_pose=Some((t,old,p));
    }
    let max_limit_off = limit_off.values().map(|x|x.0).fold(0.,f64::max);
    let safe = max_limit_off<=0.05;
    let report = json!({"clip":spec.clip,"interval":spec.interval,"frame":"recipeWorld","units":"meters","metersPerUnit":meters,
        "draftGroundShiftM":asset.ground*meters,"coordinateMapping":"subtract draft floor shift before metres; actual export ground/auto pivots may differ",
        "landmarkMappings":fit.marks.iter().map(|m|json!({"landmark":m.name,"bone":body.names[m.bone],"offsetM":scale(m.local,meters)})).collect::<Vec<_>>(),
        "changedTracks":changed,"untouchedTracks":untouched,"rootTranslationSelected":fit_root,"unobservedControlsKept":skipped,
        "unobservedControlAdvisory":{"strategy":"No interior keys at times without an affected positive-confidence landmark; interpolate neighboring keys. Missing endpoints retain authored pose/path. Root at zero is locked.",
            "byControl":fit.controls.iter().zip(&gaps).map(|(c,t)|json!({"control":if matches!(c,Control::Root) {"rootTranslation"}else{&body.names[c.bone()]},"unobservedTimes":t})).collect::<Vec<_>>()},
        "rootInitialLocked":fit_root,"robustHuberM":spec.huber_m,"maxIterationsPerSample":spec.iterations,
        "regularization":{"referenceLengthM":fit.reference_length_m,"poseWeight":spec.pose_weight,"warmWeight":spec.warm_weight,
            "poseCoefficientM2":spec.pose_weight*fit.reference_length_m.powi(2),"warmCoefficientM2":spec.warm_weight*fit.reference_length_m.powi(2),
            "parameters":"rotation radians; root translation divided by reference length","warmStart":"previous observed correction per control; sample-local, not a speed or temporal optimization"},"rootMotionRetained":root_retained,
        "coverage":{"mappedLandmarks":fit.marks.len(),"samples":spec.samples.len(),
            "missing":spec.samples.iter().map(|s|fit.marks.iter().filter(|m|s.points.get(&m.name).is_none_or(Option::is_none)).count()).sum::<usize>(),
            "zeroConfidence":spec.samples.iter().flat_map(|s|s.points.values().flatten()).filter(|o|o.confidence==0.).count()},
        "summary":summary(&measured),"midpointSummary":summary(&mids),"observations":measured,"midpoints":mids,"solves":solves,
        "selectedLimitCheck":{"sampleCount":times_checked,"worstDegrees":max_limit_off,"byBone":limit_off.iter().map(|(n,(d,t))|json!({"bone":n,"offDegrees":d,"time":t})).collect::<Vec<_>>(),"withinTolerance":safe,"toleranceDegrees":0.05},
        "angularMotionAdvisory":{"sampleCount":times_checked,"space":"local rotation, successive baked keys and midpoints",
            "byBone":motion.iter().map(|(bone,(v,t,d,at))|json!({"bone":bone,
                "beforePeakDegPerSec":v[0],"beforePeakTime":t[0],"afterPeakDegPerSec":v[1],"afterPeakTime":t[1],
                "maxChangeFromPriorDeg":d,"maxChangeTime":at})).collect::<Vec<_>>()},
        "candidateSafeForSelectedLimits":safe,"uncertainty":"local Jacobian rank is approximate; missing or ambiguous motion is not recovered. Pose prior and temporal warm start only, no collision/contact or global temporal solve.",
        "timingMs":{"draftAndRead":setup_ms,"solve":solve_ms,"serializedCandidateEvaluation":started.elapsed().as_secs_f64()*1000.-setup_ms-solve_ms},
        "next":"Review actual fitted export using try/build, motion audit and normal-speed playback; residuals compare a draft skeleton, not skin. If a selected limit is escaped between keys, inspect byBone time, revise nearby targets/keys or fit a separate shorter direct clip. Do not change anatomy to reduce a residual."});
    Ok((candidate,report))
}

/// Write into a fresh output directory; never overwrite the input recipe.
pub fn command(recipe: &Recipe, file: &Path, out: &Path) -> Result<Value> {
    ensure!(fs::metadata(file)?.len()<=1_000_000,"motion fit observation file exceeds 1 MB");
    let spec: Spec = serde_json::from_slice(&fs::read(file)?).context("reading motion fit observations")?;
    let (candidate,mut report) = run(recipe,&spec)?;
    fs::create_dir_all(out)?;
    let recipe_out=out.join("recipe.json");
    let report_out=out.join("landmark_fit.json");
    ensure!(!recipe_out.exists() && !report_out.exists(),"motion fit: choose an output folder without recipe.json or landmark_fit.json");
    let safe=report["candidateSafeForSelectedLimits"]==true;
    report["candidateWritten"]=json!(safe);
    if safe {
        fs::write(&recipe_out, serde_json::to_string_pretty(&candidate)?+"\n")?;
        report["candidate"]=json!(recipe_out);
    }
    report["report"]=json!(report_out);
    fs::write(&report_out,serde_json::to_string_pretty(&report)?+"\n")?;
    Ok(report)
}
