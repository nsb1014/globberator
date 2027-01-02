//! Optional 3D or fixed-calibrated-camera landmark fitting over a draft skeleton. This route
//! deliberately handles direct, free one-shots and periodic local motion; no inferred contacts,
//! procedural underlay, scale fitting, or change to the rig.
mod camera;
mod contact;
mod direction;
use camera::{Camera, CameraSpec};
use crate::reach::{self, Body, Limit};
use anyhow::{ensure, Context, Result};
use gb_core::{diagnostic::{Diagnostic,pointer},math::*, Recipe};
use gb_motion::{Clip, Poser};
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, path::Path, time::Instant};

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
    #[serde(default, deserialize_with = "present")]
    huber_m: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    huber_sigma: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    pose_weight: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    warm_weight: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    cameras: Option<BTreeMap<String,CameraSpec>>,
    #[serde(default,deserialize_with="present")]
    contact_anchors: Option<BTreeMap<String,contact::AnchorSpec>>,
    #[serde(default,deserialize_with="present")]
    directions:Option<BTreeMap<String,direction::DirectionSpec>>,
}
fn iterations() -> usize { 24 }
fn huber() -> f64 { 0.04 }
fn present<'de,D:serde::Deserializer<'de>,T:Deserialize<'de>>(d:D) -> std::result::Result<Option<T>,D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mapping {
    bone: String,
    #[serde(default)]
    offset_m: V3,
    #[serde(default="yes")]
    fit_position:bool,
}
fn yes()->bool{true}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    time: f64,
    #[serde(default, deserialize_with = "present")]
    points: Option<BTreeMap<String, Option<Observation>>>,
    #[serde(default, deserialize_with = "present")]
    views: Option<BTreeMap<String,BTreeMap<String,Option<ImageObservation>>>>,
}

#[derive(Deserialize,serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    position: V3,
    #[serde(default = "one")]
    confidence: f64,
}
fn one() -> f64 { 1.0 }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImageObservation {
    position: [f64;2],
    sigma_px: f64,
    #[serde(default = "one")]
    confidence: f64,
}

// A visible target in world metres or raw pixels. Pixel residuals and
// Jacobians are divided by the declared uncertainty; world targets keep 1.
#[derive(Clone, Copy)]
struct Target {
    mark: usize,
    view: Option<usize>,
    position: V3,
    sigma: f64,
    confidence: f64,
    contact: bool,
    direction:Option<usize>,
}

struct ObservedSample {
    time: f64,
    targets: Vec<Target>,
    missing: usize,
    zero_confidence: usize,
}
struct Prepared {
    cameras: Vec<Camera>,
    directions:Vec<direction::Direction>,
    samples: Vec<ObservedSample>,
    huber: f64,
    pose_weight: f64,
    warm_weight: f64,
}

#[derive(Clone)]
struct Landmark { name: String, bone: usize, local: V3, fit_position:bool }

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
use gb_rig::joint_limits::hinge_angle as hinge;
fn angle(a: Quat, b: Quat) -> f64 {
    2. * a.iter().zip(b).map(|(x, y)| x*y).sum::<f64>().abs().min(1.).acos()
}

struct Fit<'a> {
    body: &'a Body,
    asset: &'a Asset,
    controls: Vec<Control>,
    marks: Vec<Landmark>,
    observed_marks: usize,
    scale: f64,
    huber: f64,
    cameras: &'a [Camera],
    directions:&'a [direction::Direction],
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
                Control::Free(i)=>{
                    let v=rotation_vector(pose.q[i]);
                    let f=self.body.joint_table.rows[i].intent.reference_frame().expect("declared rotation reference");
                    out.extend(f.map(|a|dot(a,v)));
                },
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
                Control::Free(_)=>{
                    let f=self.body.joint_table.rows[i].intent.reference_frame().expect("declared rotation reference");
                    let v=add(add(scale(f[0],x[k]),scale(f[1],x[k+1])),scale(f[2],x[k+2]));
                    p.q[i]=reach::project(&self.body.limits[i],rotate_vector(v),0.).0;
                },
                Control::Root if !lock_root => p.t[0] = add(p.rest_local[0], scale([x[k], x[k+1], x[k+2]], self.reference_length_m/self.scale)),
                Control::Root => {},
            }
            k += c.len();
        }
        p
    }

    // Frame is recipeWorld: the actual assembled floor shift is removed from the
    // world position, before converting to metres. Local offsets are in
    // recipe units, in the actual translation-only export bind axes.
    fn points(&self, p: &Poser) -> Vec<V3> {
        let (q, w) = p.world_all();
        self.marks.iter().map(|m| scale(sub(add(w[m.bone],quat_rotate(q[m.bone],m.local)), [0.,self.asset.ground,0.]),self.scale)).collect()
    }

    fn predictions(&self, p: &[V3], obs: &[Target]) -> Result<Vec<V3>> {
        obs.iter().map(|o| {
            if let Some(i)=o.direction {
                let d=&self.directions[i];
                let (u,_)=direction::unit(d,p)?;
                Ok(scale(u,d.lever_m))
            } else if let Some(v)=o.view {
                let xy=self.cameras[v].project(p[o.mark]).with_context(||format!("landmark {}",self.marks[o.mark].name))?;
                Ok(scale(xy,1./o.sigma))
            } else { Ok(p[o.mark]) }
        }).collect()
    }

    // World residuals are m². Divide the entire world objective/system by
    // L² exactly as in the metre fitter; image residuals already have
    // dimensionless sigma units and need no further data normalization.
    fn data_scale(&self) -> f64 { if self.cameras.is_empty() {self.reference_length_m.powi(2)} else {1.} }
    fn damping(&self) -> f64 { if self.cameras.is_empty() {2e-5} else {0.8} }

    fn objective(&self, p: &[V3], obs: &[Target], x: &[f64], prior: &[f64], warm: &[f64]) -> f64 {
        let data: f64 = p.iter().zip(obs).map(|(p,o)| {
            let r=len(sub(*p,scale(o.position,1./o.sigma)));
            // Explicit physical constraints are quadratic, not image/point
            // outliers that the robust loss may decide to ignore.
            o.confidence * if o.contact || r <= self.huber { r*r } else { self.huber*(2.*r-self.huber) }
        }).sum();
        // All x are dimensionless: radians or root displacement / L.
        // Multiply the priors by the data scale before normalization. For
        // images the cost is already in sigma², not m².
        data + self.data_scale() * x.iter().zip(prior).zip(warm).map(|((x,p),w)| self.pose_weight*(x-p).powi(2) + self.warm_weight*(x-w).powi(2)).sum::<f64>()
    }

    fn solve(&self, before: &Poser, obs: &[Target], opposite: Option<(&Poser,&[Target])>, previous: Option<(&[f64], &[f64])>, center:Option<&[Option<f64>]>, lock_root: bool, max: usize) -> Result<(Poser, usize, usize, Vec<f64>)> {
        let mut prior = self.parameters(before,previous.map(|(_,p)|p));
        let n = prior.len();
        let mut warm: Vec<f64> = if let Some((x,p)) = previous { prior.iter().zip(x).zip(p).map(|((a,b),c)| a+b-c).collect() } else { prior.clone() };
        if let Some(center)=center {
            for (i,v) in center.iter().enumerate() {
                if let Some(v)=v {prior[i] = *v;warm[i] = *v;}
            }
        }
        let mut x = self.parameters(&self.pose(before, &warm, lock_root),Some(&warm));
        let start = self.parameters(&self.pose(before, &prior, lock_root),Some(&prior));
        // A periodic boundary uses the same local parameters in both real
        // endpoint poses. Their root journey (and camera projection) can
        // differ. Keep both measured targets in the same objective.
        let predicted=|x:&[f64]| -> Result<Vec<V3>> {
            let mut p=self.predictions(&self.points(&self.pose(before,x,lock_root)),obs)?;
            if let Some((end,targets))=opposite {
                p.extend(self.predictions(&self.points(&self.pose(end,x,true)),targets)?);
            }
            Ok(p)
        };
        let combined;
        let obs=if let Some((_,targets))=opposite {
            combined=obs.iter().chain(targets).copied().collect::<Vec<_>>();
            combined.as_slice()
        } else {obs};
        // The authored starting pose must project every observed target. A
        // warm start/line-search trial behind the camera is simply rejected.
        if !self.cameras.is_empty() { predicted(&start).context("motion fit: invalid projected starting pose")?; }
        else if obs.iter().any(|o|o.direction.is_some()) {predicted(&start).context("motion fit: invalid starting direction pose")?;}
        let cost = |x: &[f64]| predicted(x).map_or(f64::INFINITY, |p|self.objective(&p,obs,x,&prior,&warm)/self.data_scale());
        let (start_cost,warm_cost)=(cost(&start),cost(&x));
        if start_cost<warm_cost || !warm_cost.is_finite() { x = start; }
        let mut iter = 0;
        let mut rank = 0;
        for _ in 0..max {
            iter += 1;
            let p = predicted(&x)?;
            let mut gram = vec![vec![0.; n]; n];
            let mut rhs = vec![0.; n];
            let eps = 1e-5;
            let cols: Vec<Vec<V3>> = (0..n).map(|d| {
                let mut a = x.clone(); let mut b = x.clone();
                a[d] += eps; b[d] -= eps;
                // Near the plane, use the valid one-sided derivative if
                // possible. Never delete a target or pretend its residual is 0.
                let (a,b,k)=match (predicted(&a),predicted(&b)) {
                    (Ok(a),Ok(b))=>(a,b,0.5/eps),
                    (Ok(a),Err(_))=>(a,p.clone(),1./eps),
                    (Err(_),Ok(b))=>(p.clone(),b,1./eps),
                    (Err(a),Err(b))=>anyhow::bail!("motion fit: invalid projections on both finite-difference sides: {a:#}; {b:#}"),
                };
                Ok(a.into_iter().zip(b).map(|(u,v)|scale(sub(u,v),k)).collect())
            }).collect::<Result<_>>()?;
            for (m, o) in obs.iter().enumerate() {
                let residual = sub(scale(o.position,1./o.sigma),p[m]);
                let w = if o.contact {o.confidence}else{o.confidence * (self.huber / len(residual).max(self.huber)).min(1.)};
                for i in 0..n {
                    rhs[i] += w*dot(cols[i][m],residual);
                    for j in 0..=i { gram[i][j] += w*dot(cols[i][m],cols[j][m]); }
                }
            }
            for i in 0..n { for j in 0..i { gram[j][i] = gram[i][j]; } }
            rank = matrix_rank(gram.clone());
            let data_scale=self.data_scale();
            for i in 0..n {
                // Matching half-gradient and IRLS normal matrix of the
                // normalized Huber data cost and quadratic priors. Damping
                // stabilizes the step only, not the pose objective.
                for j in 0..n {gram[i][j]/=data_scale;}
                rhs[i]/=data_scale;
                gram[i][i] += self.pose_weight + self.warm_weight + self.damping();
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
        Ok((self.pose(before,&x,lock_root),iter,rank,x))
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
    // An authored duration is f64 but the actual GLB clock is f32.
    // For a periodic endpoint read its exact baked last key, not a
    // slightly earlier sub-frame of the outgoing lap.
    let t=if c.report["loop"]==true && t==c.duration {*c.times.last().unwrap() as f64}else{t};
    c.sample(t,&mut p.q,&mut p.t,&mut sc);
    p
}

fn bake(asset: &Asset, recipe: &Recipe, clip: &str) -> Result<Clip> {
    bake_impl(asset,recipe,clip,true)
}
fn bake_impl(asset: &Asset, recipe: &Recipe, clip: &str, assembled:bool) -> Result<Clip> {
    let mut clips = if assembled {gb_motion::build_clips(asset,recipe,Some(&[clip.to_owned()]))?}
        else {gb_motion::posed_clips(asset,recipe,Some(&[clip.to_owned()]))?};
    ensure!(clips.len()==1,"motion fit expected exactly one selected clip");
    let c=clips.remove(0);
    // Match the standard exporter: internal posed clips retain journey
    // metadata but not scene travel in their local channels.
    if c.report["authoredRootMotion"]==true {gb_game::meta::with_authored_root_motion(&c,1.)} else {Ok(c)}
}

fn grounded_bake(asset:&Asset,recipe:&Recipe,clip:&str)->Result<(Clip,Option<String>)>{
    match bake_impl(asset,recipe,clip,true) {
        Ok(c)=>Ok((c,None)),
        Err(e)=>{
            // Only the existing named typed-contact check may be temporarily
            // bypassed on an internal copy for diagnosis. All other build
            // failures remain real errors, not silent changes to the recipe.
            let reason=format!("{e:#}");
            if !e.downcast_ref::<gb_core::diagnostic::Diagnostic>().is_some_and(|d|matches!(d.code,"motion.plantNoSamples"|"motion.plantNotPlanted"|"motion.plantDrift")) {
                return Err(e.context("motion fit: cannot evaluate grounded clip"));
            }
            let unchecked=contact::without_checks(recipe,clip)?;
            Ok((bake_impl(asset,&unchecked,clip,true)?,Some(reason)))
        }
    }
}

pub(crate) fn finite(v: V3) -> bool { v.iter().all(|x|x.is_finite() && x.abs() <= 1e4) }


fn validate(recipe: &Recipe, spec: &Spec, asset: &Asset, body: &Body) -> Result<(Vec<Control>, Vec<Landmark>, f64, Prepared)> {
    ensure!(spec.frame=="recipeWorld", "motion fit: use frame: recipeWorld (+Y up, +Z forward, without the floor shift)");
    let image=matches!(spec.units.as_str(),"pixels"|"normalized");
    let (cameras,huber)=if image {
        ensure!(spec.huber_m.is_none(),Diagnostic::error("fit.imageHuberM",&spec.clip,"/huberM","image observations use huberSigma",spec.huber_m.map(|n|json!(n)),json!({"not":{}})));
        let defs=spec.cameras.as_ref().ok_or_else(|| Diagnostic::error("fit.imageCameras",&spec.clip,"/cameras","image units require named calibrated fixed cameras",None,json!({"type":"object","minProperties":1,"maxProperties":4})))?;
        ensure!((1..=4).contains(&defs.len()),"motion fit: give 1..4 calibrated fixed cameras");
        let views=defs.iter().map(|(name,c)|Camera::read(name,c)).collect::<Result<Vec<_>>>()?;
        let h=spec.huber_sigma.unwrap_or(3.);
        ensure!(h.is_finite()&&(0.1..=100.).contains(&h),"motion fit: huberSigma must be in 0.1..100");
        (views,h)
    } else {
        ensure!(spec.units=="meters" && spec.cameras.is_none() && spec.huber_sigma.is_none(),
            "motion fit: use metre observations without cameras or calibrated image observations with units: pixels or normalized");
        let h=spec.huber_m.unwrap_or_else(huber);
        ensure!(h.is_finite()&&(0.001..=10.).contains(&h),"motion fit: huberM 0.001..10");
        (vec![],h)
    };
    // Equivalent nominal reference uncertainty 0.005 L makes the image
    // default 1e-4 / 0.005² = 4 in sigma-cost units. This never depends on
    // the supplied per-observation sigmaPx, which weights data only.
    let (default_weight,max_weight)=if image {(4.,100.)}else{(1e-4,1.)};
    let pose_weight=spec.pose_weight.unwrap_or(default_weight);
    let warm_weight=spec.warm_weight.unwrap_or(default_weight);
    ensure!((0.0..=max_weight).contains(&pose_weight) && (0.0..=max_weight).contains(&warm_weight),
        "motion fit: poseWeight and warmWeight must be in 0..{max_weight} for these observation units");
    let meters = recipe.get("scale")["metersPerUnit"].as_f64().filter(|x|x.is_finite() && *x>0.)
        .context("motion fit requires explicit scale.metersPerUnit, not a measured or implicit scale")?;
    let motion = recipe.get("motion");
    let clip = motion["clips"][&spec.clip].as_object().context("motion fit: name an existing direct-rest clip")?;
    let length = clip.get("length").and_then(Value::as_f64).filter(|x|*x>0. && *x<=60.).context("motion fit: selected clip needs explicit length in (0,60] seconds")?;
    ensure!(spec.interval==[0.,length],Diagnostic::error("fit.interval",&spec.clip,"/interval","only interval [0,clip.length] is supported",Some(json!(spec.interval)),json!({"const":[0.,length]})));
    let periodic=clip.get("loop")==Some(&json!(true));
    let grounded=spec.contact_anchors.is_some();
    ensure!(clip.get("ground")==Some(&json!(grounded)) && clip.get("loop").is_none_or(Value::is_boolean)
        && clip.get("from").is_none_or(|v|v=="rest"),Diagnostic::error("fit.directClip",&spec.clip,format!("/motion/clips/{}",pointer(&spec.clip)),"fit accepts direct-rest clips with explicit ground matching contact anchors",Some(json!({"ground":clip.get("ground"),"loop":clip.get("loop"),"from":clip.get("from")})),json!({"properties":{"ground":{"const":grounded},"loop":{"type":"boolean"},"from":{"const":"rest"}}})));
    ensure!(!grounded || !image,"motion fit: contactAnchors fit metric 3D grounded clips only, not mixed camera/metric objectives");
    ensure!(!periodic || !spec.root_translation,Diagnostic::error("fit.periodicRoot",&spec.clip,"/rootTranslation","periodic local fits retain authored root motion",Some(json!(spec.root_translation)),json!({"const":false})));
    ensure!(clip.keys().all(|k|matches!(k.as_str(),"from"|"length"|"loop"|"ground"|"tracks"|"rootMotion") || (grounded&&k=="ops")),
        "motion fit: selected clip uses procedural, copied, driven, or contact operations; use a direct-rest clip without them");
    let tracks = clip.get("tracks").and_then(Value::as_object).context("motion fit: selected clip needs tracks (an empty object is allowed)")?;
    if let Some((n,v))=motion["clips"].as_object().unwrap().iter().find(|(n,v)|*n!=&spec.clip && v["copy"]==spec.clip) {
        anyhow::bail!(Diagnostic::error("fit.copiedClip",&spec.clip,format!("/motion/clips/{}/copy",pointer(n)),"another clip copies the selected one",Some(v["copy"].clone()),json!({"not":{"const":spec.clip}})));
    }
    if let Some((n,v))=motion["clips"].as_object().unwrap().iter().find(|(n,v)|*n!=&spec.clip && v["blend"].as_array().is_some_and(|names|names.iter().any(|source|source==&spec.clip))) {
        anyhow::bail!(Diagnostic::error("fit.blendedClip",&spec.clip,format!("/motion/clips/{}/blend",pointer(n)),"another clip blends the selected one",Some(v["blend"].clone()),json!({"items":{"not":{"const":spec.clip}}})));
    }
    ensure!(!gb_motion::correct::read(recipe)?.iter().any(|c|c.clip==spec.clip),"motion fit: selected clip has correction rows; fit an independent direct clip");
    ensure!(!motion["touches"].as_array().into_iter().flatten().any(|v|v.get("clips").and_then(Value::as_array).is_none_or(|names| names.is_empty() || names.iter().any(|n|n==&spec.clip))),"motion fit: selected clip has declared touches; contact-aware fitting is not supported yet");
    ensure!(asset.layout.glides.is_empty() && asset.layout.links.is_empty() && asset.layout.pads.is_empty() && asset.layout.loose.is_empty()
        && asset.layout.soft.is_empty() && asset.layout.cages.is_empty(),
        "motion fit: this initial draft solver does not handle glide, link, pad, loose/soft skin or cage interactions");
    ensure!(!grounded || asset.layout.shapes.iter().all(|s|s.stretch.is_none()),
        "motion fit: grounded contact fitting does not approximate mesh-dependent stretch/shape-driven bone pulls");
    // Neutral direct-rest clips use only chains with explicit contacts
    // in record.rs, including loops. Ordinary implicit tails are inactive.
    // Use the expanded recipe just as the recorder does for repeated parts.
    let expanded=recipe.expanded()?;
    let active: Vec<_> = if asset.layout.spine.is_some() {
        gb_motion::dynamic_chains(asset,&expanded,&Poser::new(asset))?.into_iter()
            .filter(|c|!c.contacts.is_empty()).map(|c|c.name).collect()
    } else { vec![] };
    ensure!(active.is_empty(),Diagnostic::error("fit.activeDynamics",&spec.clip,format!("/motion/clips/{}",pointer(&spec.clip)),"fit does not support active secondary dynamics",Some(json!({"periodic":periodic,"chains":active})),json!({"chains":{"maxItems":0}})));
    ensure!(spec.iterations>0 && spec.iterations<=40,"motion fit: iterations 1..40");
    ensure!((grounded||!spec.samples.is_empty()) && spec.samples.len()<=128 && spec.samples.windows(2).all(|w|w[0].time<w[1].time)
        && spec.samples.iter().all(|s|s.time.is_finite() && (0.0..=length).contains(&s.time)),
        "motion fit: 1..128 ordered, distinct sample times within the interval");
    if grounded {
        ensure!(spec.samples.windows(2).all(|w|(w[0].time as f32)<(w[1].time as f32))
            &&spec.samples.iter().all(|s|s.time==0.||s.time==length||((s.time as f32)>0.&&(s.time as f32)<length as f32)),
            Diagnostic::error("fit.clockCollision",&spec.clip,"/samples","authored times must be distinct in the glTF clock",Some(json!(spec.samples.iter().map(|s|s.time).collect::<Vec<_>>())),json!({"distinctAt":"float32","within":[0.,length]})));
    }
    ensure!((grounded||!spec.landmarks.is_empty())&&spec.landmarks.len()<=32,"motion fit: map 1..32 landmarks (contact-only fitting may map none)");
    let mut controls = vec![];
    let mut names = BTreeSet::new();
    for n in &spec.rotations {
        let &i = asset.bone_index.get(n).with_context(||format!("motion fit: unknown rotation bone {n}"))?;
        ensure!(i!=0 && names.insert(n.as_str()),"motion fit: select distinct non-root rotation bones; use rootTranslation for travel");
        controls.push(match body.limits[i] {
            Limit::Zero=>match &body.joint_table.rows[i].intent.rotation {
                gb_rig::joint_limits::RotationIntent::Unresolved{source,reason}=>anyhow::bail!(Diagnostic::error("fit.unresolvedRotation",n,source,format!("rotation intent unresolved: {reason}"),Some(json!(n)),json!({"resolvedRotationIntent":true}))),
                _=>anyhow::bail!("motion fit: {n} has no declared rotation range; declare its intent"),
            },
            Limit::Fixed => anyhow::bail!(Diagnostic::error("fit.fixedRotation",n,"/rotations","selected bone has fixed rotation",Some(json!(n)),json!({"nonFixedRotationIntent":true}))),
            Limit::Hinge { min,max,.. } => { ensure!(max-min>1e-12,"motion fit: {n} has zero angular range; omit it or declare the intended range"); ensure!(min>=-std::f64::consts::PI && max<=std::f64::consts::PI, "motion fit: hinge {n} outside the first route’s ±180 degree rest-relative range"); Control::Hinge(i) },
            Limit::Swing{cone,twist,..} if cone<=1e-12&&twist[1]-twist[0]<=1e-12=>anyhow::bail!("motion fit: {n} has zero angular range; omit it or declare intent"),
            _ => Control::Free(i),
        });
    }
    if spec.root_translation {
        // Pure directional evidence cannot select the scene translation.
        // A root request with only such evidence is reported unobserved;
        // do not treat its retained yaw as an attempted root edit.
        let could_move_root=if spec.directions.is_some()&&!grounded&&!image {
            spec.samples.iter().any(|s|s.time>0.&&s.points.as_ref().is_some_and(|p|p.iter().any(|(name,o)|
                o.as_ref().is_some_and(|o|o.confidence>0.)&&spec.landmarks.get(name).is_some_and(|m|m.fit_position))))
        }else{true};
        if let Some(r) = clip.get("rootMotion").filter(|_|could_move_root) {
            let rows: Vec<[f64;5]> = serde_json::from_value(r.clone()).context("motion fit: invalid rootMotion")?;
            ensure!(rows.iter().all(|r|r[4]==0.),"motion fit: rootTranslation selection cannot preserve an existing yaw path");
        }
        controls.push(Control::Root);
    }
    let dofs: usize = controls.iter().map(|c|c.len()).sum();
    let slots=spec.landmarks.len()*cameras.len().max(1)+spec.directions.as_ref().map_or(0,|d|d.len());
    ensure!(!image || slots*spec.samples.len()<=8192,"motion fit: at most 8192 camera-landmark-time slots");
    ensure!((1..=48).contains(&dofs) && (spec.samples.len()+2)*spec.iterations*dofs*asset.bones.len()*2 <= 40_000_000
        && (spec.samples.len()+2)*spec.iterations*dofs*dofs*slots <= 120_000_000,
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
        ensure!(bone!=0,"motion fit: {name} maps to the scene root, not a recipe-space joint; only non-root joints are accepted");
        Ok(Landmark { name:name.clone(),bone,local:scale(m.offset_m,1./meters),fit_position:m.fit_position })
    }).collect::<Result<_>>()?;
    let directions=direction::prepare(spec,asset,meters,&marks)?;
    let mut samples=vec![];
    for (sample_index,s) in spec.samples.iter().enumerate() {
        let mut targets=vec![];
        let mut missing=0;
        let mut zero_confidence=0;
        if image {
            ensure!(s.points.is_none(),Diagnostic::error("fit.mixedObservation",&spec.clip,format!("/samples/{sample_index}/points"),"image sample cannot include 3D points",s.points.as_ref().map(|p|json!(p)),json!({"not":{}})));
            let views=s.views.as_ref().context("motion fit: image samples require views (an empty object is allowed)")?;
            for (name,points) in views {
                ensure!(cameras.iter().any(|c|c.name==*name),Diagnostic::error("fit.unknownCamera",&spec.clip,format!("/samples/{sample_index}/views/{}",pointer(name)),"unknown camera name",Some(json!(name)),json!({"enum":cameras.iter().map(|c|c.name.as_str()).collect::<Vec<_>>() })));
                for n in points.keys() {ensure!(spec.landmarks.contains_key(n),"motion fit: unmapped observation {n} in camera {name}");}
            }
            for (view,c) in cameras.iter().enumerate() {
                for (mark,m) in marks.iter().enumerate() {
                    let o=views.get(&c.name).and_then(|v|v.get(&m.name)).and_then(Option::as_ref);
                    if let Some(o)=o {
                        ensure!(o.position.iter().all(|x|x.is_finite()) && (0.0..=1.).contains(&o.confidence)
                            && o.sigma_px.is_finite() && (0.001..=1e5).contains(&o.sigma_px),
                            Diagnostic::error("fit.imageObservation",&spec.clip,format!("/samples/{sample_index}/views/{}/{}",pointer(&c.name),pointer(&m.name)),"invalid image observation",Some(json!({"position":o.position,"confidence":o.confidence,"sigmaPx":o.sigma_px})),json!({"properties":{"position":{"items":{"type":"number"}},"confidence":{"minimum":0,"maximum":1},"sigmaPx":{"minimum":0.001,"maximum":100000}}})));
                        if o.confidence==0. {zero_confidence+=1;continue;}
                        let position=c.pixels(o.position,spec.units=="normalized")
                            .with_context(||format!("landmark {} at time {}",m.name,s.time))?;
                        targets.push(Target {mark,view:Some(view),position,sigma:o.sigma_px,confidence:o.confidence,contact:false,direction:None});
                    } else {missing+=1;}
                }
            }
        } else {
            ensure!(s.views.is_none(),"motion fit: metre samples use points, not camera views");
            let points=s.points.as_ref().context("motion fit: metre samples require points (an empty object is allowed)")?;
            for n in points.keys() {ensure!(spec.landmarks.contains_key(n),"motion fit: unmapped observation {n}");}
            for (mark,m) in marks.iter().enumerate() {
                if let Some(o)=points.get(&m.name).and_then(Option::as_ref) {
                    ensure!(finite(o.position) && (0.0..=1.).contains(&o.confidence),"motion fit: invalid position/confidence for {}",m.name);
                    if o.confidence==0. {zero_confidence+=1;continue;}
                    if m.fit_position {
                        targets.push(Target {mark,view:None,position:o.position,sigma:1.,confidence:o.confidence,contact:false,direction:None});
                    }
                } else {missing+=1;}
            }
            targets.extend(direction::targets(&marks,&directions,points));
        }
        samples.push(ObservedSample {time:s.time,targets,missing,zero_confidence});
    }
    ensure!(grounded||samples.iter().any(|s|!s.targets.is_empty()),
        "motion fit: {}",if directions.is_empty(){"no visible landmarks with positive confidence"}else{"no usable position or nonzero direction targets with positive confidence"});
    Ok((controls,marks,meters,Prepared {cameras,directions,samples,huber,pose_weight,warm_weight}))
}

fn row_time(rows: &[ObservedSample], time: f64) -> &[Target] {
    rows.iter().find(|s|s.time==time).map_or(&[],|s|s.targets.as_slice())
}

fn evaluate(fit: &Fit, before: &Clip, after: &Clip, t: f64, targets: &[Target], kind: &str, raw:Option<&Sample>) -> Result<Value> {
    let b = fit.points(&sample(fit.asset,before,t));
    let a = fit.points(&sample(fit.asset,after,t));
    let mut rows=vec![];
    if fit.cameras.is_empty() {
        for (i,m) in fit.marks[..fit.observed_marks].iter().enumerate() {
            if !m.fit_position {
                let source=raw.and_then(|s|s.points.as_ref()).and_then(|p|p.get(&m.name)).and_then(Option::as_ref);
                rows.push(json!({"landmark":m.name,"positionFit":false,
                    "sourceObserved":raw.map(|_|source.is_some_and(|o|o.confidence>0.)),
                    "sourcePositionM":source.map(|o|o.position),"sourceConfidence":source.map(|o|o.confidence),
                    "beforeM":b[i],"afterM":a[i]}));
                continue;
            }
            rows.push(match targets.iter().find(|o|o.mark==i&&o.direction.is_none()) {
                Some(o) => json!({"landmark":m.name,"confidence":o.confidence,"targetM":o.position,"beforeM":b[i],"afterM":a[i],
                    "beforeResidualM":len(sub(b[i],o.position)),"afterResidualM":len(sub(a[i],o.position))}),
                None => json!({"landmark":m.name,"observed":false,"beforeM":b[i],"afterM":a[i]}),
            });
        }
    } else {
        for (view,c) in fit.cameras.iter().enumerate() {
            for (i,m) in fit.marks[..fit.observed_marks].iter().enumerate() {
                rows.push(match targets.iter().find(|o|o.mark==i && o.view==Some(view)) {
                    Some(o) => {
                        let advisory=kind=="interpolated midpoint";
                        // Midpoint targets are synthetic, not observations. A
                        // prior or candidate can leave the camera frustum here;
                        // report the unavailable side without blocking a fit
                        // whose actual observed projections are all valid.
                        let projected=|p,side:&str| -> Result<(Option<V3>,Option<String>)> {
                            match c.project(p) {
                                Ok(x)=>Ok((Some(x),None)),
                                Err(e) if advisory=>Ok((None,Some(format!("{e:#}")))),
                                Err(e)=>Err(e).with_context(||format!("{side} projection of {} at {t}s",m.name)),
                            }
                        };
                        let (pb,unavailable_b)=projected(b[i],"before")?;
                        let (pa,unavailable_a)=projected(a[i],"serialized candidate")?;
                        let residual=|p:V3|len(sub(p,o.position));
                        let (rb,ra)=(pb.map(residual),pa.map(residual));
                        let xy=|p:V3|[p[0],p[1]];
                        let mut row=json!({"view":c.name,"landmark":m.name,"confidence":o.confidence,"sigmaPx":o.sigma,
                            "targetPx":xy(o.position),"beforePx":pb.map(xy),"afterPx":pa.map(xy),"beforeM":b[i],"afterM":a[i],
                            "beforeResidualPx":rb,"afterResidualPx":ra,"beforeResidualSigma":rb.map(|r|r/o.sigma),"afterResidualSigma":ra.map(|r|r/o.sigma)});
                        if let Some(why)=unavailable_b {row["beforeProjectionUnavailable"]=json!(why);}
                        if let Some(why)=unavailable_a {row["afterProjectionUnavailable"]=json!(why);}
                        row
                    },
                    None => json!({"view":c.name,"landmark":m.name,"observed":false,"beforeM":b[i],"afterM":a[i]}),
                });
            }
        }
    }
    Ok(json!({"time":t,"kind":kind,"landmarks":rows}))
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

fn pixel_stats(rows: &[&Value], advisory: bool) -> Value {
    let mut squares=[0.;4];
    let mut max=[0f64;2];
    let mut measured=[0usize;2];
    let mut measured_weight=[0.;2];
    let mut weight=0.;
    for r in rows {
        let w=r["confidence"].as_f64().unwrap();
        weight+=w;
        for (i,(px,sigma)) in [("beforeResidualPx","beforeResidualSigma"),("afterResidualPx","afterResidualSigma")].iter().enumerate() {
            if let Some(d)=r[px].as_f64() {
                measured[i]+=1;
                measured_weight[i]+=w;
                squares[i]+=w*d*d;
                let normalized=r[sigma].as_f64().unwrap();
                squares[i+2]+=w*normalized*normalized;
                max[i]=max[i].max(d);
            }
        }
    }
    let rms=|i:usize| {let w=measured_weight[i%2];(w>0.).then(||(squares[i]/w).sqrt())};
    let mut out=json!({"observations":rows.len(),"weight":weight,
        "beforeRmsPx":rms(0),"afterRmsPx":rms(1),"beforeRmsSigma":rms(2),"afterRmsSigma":rms(3),
        "beforeMaxPx":(measured_weight[0]>0.).then_some(max[0]),"afterMaxPx":(measured_weight[1]>0.).then_some(max[1])});
    // Midpoint comparisons may have different denominators. Always expose
    // those counts/weights (zero measured -> null), even in grouped stats.
    if advisory {
        out["beforeMeasured"]=json!(measured[0]);out["afterMeasured"]=json!(measured[1]);
        out["beforeMeasuredWeight"]=json!(measured_weight[0]);out["afterMeasuredWeight"]=json!(measured_weight[1]);
        out["beforeUnavailable"]=json!(rows.len()-measured[0]);out["afterUnavailable"]=json!(rows.len()-measured[1]);
    }
    out
}

fn pixel_summary(fit: &Fit, rows: &[Value], advisory: bool) -> Value {
    let visible:Vec<_>=rows.iter().flat_map(|r|r["landmarks"].as_array().unwrap()).filter(|r|r["confidence"].is_number()).collect();
    let mut out=pixel_stats(&visible,advisory);
    // Even a completely occluded named camera/landmark remains in the
    // summary with count 0 and null metrics, not a perfectly fitted zero.
    for (field,names) in [
        ("view",fit.cameras.iter().map(|c|c.name.as_str()).collect::<Vec<_>>()),
        ("landmark",fit.marks.iter().map(|m|m.name.as_str()).collect::<Vec<_>>())
    ] {
        let rows=names.into_iter().map(|name|(name.to_owned(),pixel_stats(&visible.iter().copied().filter(|r|r[field]==name).collect::<Vec<_>>(),advisory))).collect::<serde_json::Map<_,_>>();
        out[if field=="view" {"byView"}else{"byLandmark"}]=json!(rows);
    }
    out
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

// Measure the actual serialized draft's baked adjacent key angular velocity
// in the parent's local axes. A finite-frame secant is not an exact spline
// derivative, and root translation/yaw is deliberately measured separately.
fn loop_seam(asset:&Asset,clip:&Clip,fit:&Fit) -> Value {
    let n=clip.times.len();
    let ts=[clip.times[0],clip.times[1],clip.times[n-2],clip.times[n-1]].map(|t|t as f64);
    let [a,b,c,d]=ts.map(|t|sample(asset,clip,t));
    let secant=|p:Quat,q:Quat,dt:f64|scale(rotation_vector(quat_mul(quat_normalize(q),quat_conj(quat_normalize(p)))),(180./std::f64::consts::PI)/dt);
    let rows:Vec<_>=fit.controls.iter().map(|control|{
        let i=control.bone();
        let outgoing=secant(a.q[i],b.q[i],ts[1]-ts[0]);
        let incoming=secant(c.q[i],d.q[i],ts[3]-ts[2]);
        json!({"bone":fit.body.names[i],"endpointErrorDeg":angle(quat_normalize(a.q[i]),quat_normalize(d.q[i])).to_degrees(),
            "incomingDegPerSec":incoming,"outgoingDegPerSec":outgoing,"velocityDifferenceDegPerSec":len(sub(outgoing,incoming))})
    }).collect();
    let yaw=clip.report["travel"].as_array().and_then(|v|Some(v.last()?.get(3)?.as_f64()?-v.first()?.get(3)?.as_f64()?));
    json!({"space":"parent-local angular velocity, actual adjacent baked key secants","incomingDeltaSeconds":ts[3]-ts[2],
        "outgoingDeltaSeconds":ts[1]-ts[0],"byBone":rows,
        "rootLapTranslationM":scale(sub(d.t[0],a.t[0]),fit.scale),"rootEndpointAngleDeg":angle(quat_normalize(a.q[0]),quat_normalize(d.q[0])).to_degrees(),
        "authoredUnwrappedYawLapDeg":yaw})
}

#[derive(Clone,Copy)]
enum Correction { Hinge(f64), Rotation(Quat), Root(V3) }
impl Correction {
    fn between(c:Control,old:&Poser,fitted:&Poser,body:&Body)->Self {
        match c {
            Control::Hinge(i)=>{
                let Limit::Hinge{axis,min,max,..}=body.limits[i] else{unreachable!()};
                let p=hinge(old.q[i],axis,min,max,None);
                Self::Hinge(hinge(fitted.q[i],axis,min,max,Some(p))-p)
            }
            Control::Free(i)=>Self::Rotation(quat_normalize(quat_mul(fitted.q[i],quat_conj(old.q[i])))),
            Control::Root=>Self::Root(sub(fitted.t[0],old.t[0])),
        }
    }
    fn mix(self,b:Self,t:f64)->Self {
        match (self,b){
            (Self::Hinge(a),Self::Hinge(b))=>Self::Hinge(a+(b-a)*t),
            (Self::Rotation(a),Self::Rotation(b))=>Self::Rotation(quat_slerp(a,b,t)),
            (Self::Root(a),Self::Root(b))=>Self::Root(lerp3(a,b,t)),
            _=>unreachable!(),
        }
    }
    fn apply(self,c:Control,p:&mut Poser,body:&Body) {
        match (self,c){
            (Self::Hinge(d),Control::Hinge(i))=>{let Limit::Hinge{axis,..}=body.limits[i] else{unreachable!()};p.q[i]=quat_mul(quat_axis_angle(axis,d),p.q[i]);}
            (Self::Rotation(q),Control::Free(i))=>p.q[i]=quat_mul(q,p.q[i]),
            (Self::Root(d),Control::Root)=>p.t[0]=add(p.t[0],d),
            _=>unreachable!(),
        }
    }
}
/// A synthetic-time pose/warm center, never an invented landmark target.
fn interpolate_correction(rows:&[(f64,Correction)],t:f64,period:Option<f64>)->Option<Correction>{
    let first=*rows.first()?;let last=*rows.last()?;
    if let Some((_,c))=rows.iter().find(|(u,_)|*u==t){return Some(*c);}
    let before=rows.iter().rev().copied().find(|(u,_)|*u<t)
        .or_else(||period.map(|p|(last.0-p,last.1)));
    let after=rows.iter().copied().find(|(u,_)|*u>t)
        .or_else(||period.map(|p|(first.0+p,first.1)));
    match (before,after){
        (Some(a),Some(b)) if b.0>a.0=>Some(a.1.mix(b.1,((t-a.0)/(b.0-a.0)).clamp(0.,1.))),
        (Some(a),_)=>Some(a.1),
        (_,Some(b))=>Some(b.1),
        _=>None,
    }
}

/// A generated bend declaration can exist even when its nominal geometry
/// has no resolved hinge axis. Use the animator's own resolved declarations
/// to report the authored range alongside the actual resolved hinge.
struct DeclaredBend { above:usize, below:usize, range:[f64;2] }
fn selected_bends(asset:&Asset,body:&Body,spec:&Spec)->BTreeMap<usize,DeclaredBend> {
    if asset.layout.spine.is_none()||asset.layout.limbs.is_empty(){return BTreeMap::new();}
    let selected:BTreeSet<_>=spec.rotations.iter().map(String::as_str).collect();
    body.joint_table.rows.iter().enumerate().filter_map(|(i,row)|{
        if !selected.contains(row.name.as_str()){return None;}
        let [above,below]=row.bend_neighbors?;
        Some((i,DeclaredBend{above,below,range:row.declared_bend?}))
    }).collect()
}

fn run(recipe: &Recipe, spec: &Spec) -> Result<(Value, Value)> {
    let started = Instant::now();
    let expanded = recipe.expanded()?;
    let grounded=spec.contact_anchors.is_some();
    if grounded {
        let c=&recipe.get("motion")["clips"][&spec.clip];
        ensure!(spec.units=="meters"&&c["ground"]==true
            &&c["from"].as_str().is_none_or(|v|v=="rest"),"motion fit: contactAnchors need a metric 3D direct-rest grounded clip");
        ensure!(c["loop"]!=true||!spec.root_translation,Diagnostic::error("fit.periodicRoot",&spec.clip,"/rootTranslation","periodic grounded fits retain authored root motion",Some(json!(spec.root_translation)),json!({"const":false})));
        ensure!(c["ops"].as_array().is_some_and(|ops|!ops.is_empty()&&ops.iter().all(|o|matches!(o["op"].as_str(),Some("plant"|"release")))),
            "motion fit: contactAnchors require explicit plant/release ops only");
    }
    // Both grounded and free fits require the actual mesh-centred pivots.
    // Assemble once; reuse the same asset for solving and candidate replay.
    let asset=gb_rig::asset::assemble(&expanded,&Default::default())?;
    let body = Body::new(&expanded,&asset)?;
    let bends=selected_bends(&asset,&body,spec);
    let (controls,mut marks,meters,prepared) = validate(recipe,spec,&asset,&body)?;
    let observed_marks=marks.len();
    let anchors=contact::prepare(&expanded,spec,&asset,meters,&mut marks)?;
    let (before,prior_contact_error)=if grounded {grounded_bake(&asset,&expanded,&spec.clip)?}
        else {(bake(&asset,&expanded,&spec.clip)?,None)};
    // A joint with no visible descendant (or off-pivot point on itself)
    // cannot affect any observation. Keep that whole authored track verbatim.
    let observed=|c:Control,marks:&[Landmark],seen:&[Target],t:f64| {
        // A landmark is observed if ANY same-time calibrated view has a
        // positive-confidence target. Duplicate view indices do not change
        // the structural eligibility of a control.
        if matches!(c,Control::Root) {
            // Common translation cancels out of a directional difference.
            // Direction evidence alone never edits the authored root path.
            control_observed(&body,c,marks,seen.iter().filter(|o|o.direction.is_none()).map(|o|o.mark),t)
        }else{
            control_observed(&body,c,marks,seen.iter().flat_map(|o|
                [Some(o.mark),o.direction.map(|i|prepared.directions[i].from)].into_iter().flatten()),t)
        }
    };
    let (controls,skipped): (Vec<_>,Vec<_>)=controls.into_iter().partition(|c|
        prepared.samples.iter().any(|s|observed(*c,&marks,&s.targets,s.time))
            ||anchors.iter().any(|a|observed(*c,&marks,&a.targets,a.end)));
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
    let fit = Fit { body:&body, asset:&asset, controls, marks, observed_marks, scale:meters, huber:prepared.huber, cameras:&prepared.cameras,directions:&prepared.directions,
        reference_length_m, pose_weight:prepared.pose_weight, warm_weight:prepared.warm_weight };
    let setup_ms = started.elapsed().as_secs_f64()*1000.;
    ensure!((before.duration-spec.interval[1]).abs()<1e-7, "motion fit: selected clip's baked duration differs from requested interval");
    let periodic=before.report["loop"]==true;
    let period=spec.interval[1];
    let contact_cycle=if grounded {contact::cycle(&asset,&before,meters,&anchors)?}else{None};
    let seam_end=periodic.then(||sample(&asset,&before,period));
    let seam_end_observations=if periodic {row_time(&prepared.samples,period)}else{&[]};
    let seam_start_targets=if periodic {row_time(&prepared.samples,0.)}else{&[]};
    let mut times: Vec<f64> = prepared.samples.iter().map(|s|s.time).collect();
    times.extend(spec.interval);
    let contact_clock=if grounded {contact::add_times(&anchors,&before,&mut times,contact_cycle)?}else{Default::default()};
    times.sort_by(f64::total_cmp); times.dedup();
    let seam_end_contacts=if grounded&&periodic {contact::at(&anchors,period,contact_cycle,&contact_clock)}else{vec![]};
    let seam_start_contacts=if grounded&&periodic {contact::at(&anchors,0.,contact_cycle,&contact_clock)}else{vec![]};
    let combined_seam;
    let seam_targets=if grounded&&periodic {
        combined_seam=seam_end_observations.iter().copied().chain(seam_end_contacts.iter().copied()).collect::<Vec<_>>();
        combined_seam.as_slice()
    }else{seam_end_observations};
    let mut seam_controls=vec![];
    let real_observed=|c:Control,t:f64|observed(c,&fit.marks,row_time(&prepared.samples,t),t)
        ||(periodic&&t==0.&&observed(c,&fit.marks,seam_end_observations,period));
    let contact_observed=|c:Control,t:f64,targets:&[Target]|observed(c,&fit.marks,targets,t)
        ||(periodic&&t==0.&&observed(c,&fit.marks,&seam_end_contacts,period));
    let ever_real:Vec<_>=fit.controls.iter().map(|&c|times.iter().any(|&t|real_observed(c,t))).collect();
    let contact_rows:Vec<_>=times.iter().map(|&t|contact::at(&anchors,t,contact_cycle,&contact_clock)).collect();
    let needs_center=|i:usize,k:usize|grounded&&ever_real[i]&&!real_observed(fit.controls[i],times[k])
        &&contact_observed(fit.controls[i],times[k],&contact_rows[k]);
    let needs_prepass=grounded&&times.iter().enumerate().any(|(k,&t)|
        !(periodic&&t==period)&&(0..fit.controls.len()).any(|i|needs_center(i,k)));
    let evidence_indices:Vec<_>=if needs_prepass {times.iter().enumerate().filter_map(|(k,&t)|
        (!(periodic&&t==period)&&(!row_time(&prepared.samples,t).is_empty()||(periodic&&t==0.&&!seam_end_observations.is_empty()))).then_some(k)).collect()}else{vec![]};
    // Reuse the seed at every fully observed key. Only a mixed evidence/
    // anchor-only key requires another solve after interpolation is known.
    let mixed_seeds=evidence_indices.iter().filter(|&&k|(0..fit.controls.len()).any(|i|needs_center(i,k))).count();
    if grounded {
        let dofs:usize=fit.controls.iter().map(|c|c.len()).sum();
        let work=(times.len()+mixed_seeds)*spec.iterations;
        ensure!(times.len()<=128 && work*dofs*asset.bones.len()*2<=40_000_000
            && work*dofs*dofs*(fit.marks.len()+fit.directions.len())<=120_000_000,
            "motion fit: planted-key plus observation work exceeds the 128 sample/FK/normal-matrix bound; shorten the direct clip or select fewer joints");
    }
    let mut corrections=vec![Vec::<(f64,Correction)>::new();fit.controls.len()];
    let mut history:Vec<Option<(Vec<f64>,Vec<f64>)>>=vec![None;fit.controls.len()];
    // The cached tuple carries the actual pose and solver diagnostics, and
    // its original prior chart for the subsequent genuine warm history.
    let mut seeds=BTreeMap::<usize,(Poser,usize,usize,Vec<f64>,Vec<f64>)>::new();
    for &j in &evidence_indices {
        let t=times[j];
        let old=sample(&asset,&before,t);
        let seen=row_time(&prepared.samples,t).iter().copied()
            .chain(contact_rows[j].iter().copied()).collect::<Vec<_>>();
        let active:Vec<_>=fit.controls.iter().enumerate().filter_map(|(i,c)|
            (observed(*c,&fit.marks,&seen,t)||(periodic&&t==0.&&observed(*c,&fit.marks,seam_targets,period))).then_some(i)).collect();
        if active.is_empty(){continue;}
        let local=Fit{controls:active.iter().map(|&i|fit.controls[i]).collect(),marks:fit.marks.clone(),..fit};
        let raw=local.parameters(&old,None);
        let mut wx=vec![];let mut wp=vec![];let mut k=0;
        for &i in &active {
            let n=fit.controls[i].len();
            let (x,p)=history[i].clone().unwrap_or_else(||(raw[k..k+n].to_vec(),raw[k..k+n].to_vec()));
            wx.extend(x);wp.extend(p);k+=n;
        }
        let prior=local.parameters(&old,Some(&wp));
        let opposite=if t==0. {seam_end.as_ref().map(|p|(p,seam_targets))}else{None};
        let (pose,it,rank,parameters)=local.solve(&old,&seen,opposite,Some((&wx,&wp)),None,t==0.,spec.iterations)
            .with_context(||format!("motion fit: observed correction seed at {t}s"))?;
        let mut k=0;
        for &i in &active {
            let c=fit.controls[i];let n=c.len();
            if real_observed(c,t){
                corrections[i].push((t,Correction::between(c,&old,&pose,&body)));
                history[i]=Some((parameters[k..k+n].to_vec(),prior[k..k+n].to_vec()));
            }
            k+=n;
        }
        seeds.insert(j,(pose,it,rank,parameters,prior));
    }
    let mut tracks = BTreeMap::<String,Vec<[f64;4]>>::new();
    let mut travel = vec![];
    let mut solves = vec![];
    // Keep warm correction history only at observations of each control;
    // hidden controls are not in the normal system and do not emit interior
    // keys. The serialized continuous track bridges the neighboring keys.
    let mut previous: Vec<Option<(Vec<f64>,Vec<f64>)>> = vec![None;fit.controls.len()];
    let mut gaps=vec![Vec::<f64>::new();fit.controls.len()];
    for (j,&t) in times.iter().enumerate() {
        let old = sample(&asset,&before,t);
        let real_seen = row_time(&prepared.samples,t);
        let point_count=real_seen.iter().filter(|o|o.direction.is_none()).count();
        let direction_count=real_seen.len()-point_count;
        let combined;
        let seen=if grounded {
            combined=real_seen.iter().copied().chain(contact_rows[j].iter().copied()).collect::<Vec<_>>();
            combined.as_slice()
        }else{real_seen};
        if !fit.cameras.is_empty() && !seen.is_empty() {
            fit.predictions(&fit.points(&old),seen).with_context(||format!("motion fit: authored projection at {t}s"))?;
        }else if direction_count>0 {
            fit.predictions(&fit.points(&old),real_seen).with_context(||format!("motion fit: authored direction at {t}s"))?;
        }
        // The end is the same local pose as time zero; the start solve
        // considered BOTH endpoints, using distinct actual scene roots.
        // Do not fit a second solution whose key would be discarded.
        if periodic && t==period {
            for (i,c) in fit.controls.iter().enumerate() {
                if !observed(*c,&fit.marks,seen,t) {gaps[i].push(t);}
                let rows=tracks.get_mut(&format!("bone:{}.rotation",body.names[c.bone()])).unwrap();
                let [_,x,y,z]=rows[0];
                rows.push([t,x,y,z]);
            }
            let mut solve=json!({"time":t,"visible":point_count,"sharedSolveTime":0.,"iterations":0});
            if !fit.directions.is_empty(){solve["directionTargets"]=json!(direction_count);}
            if grounded {solve["contactTargets"]=json!(seen.len()-real_seen.len());}
            solves.push(solve);
            continue;
        }
        let active: Vec<_>=fit.controls.iter().enumerate().filter_map(|(i,c)|
            (observed(*c,&fit.marks,seen,t) || (periodic && t==0. && observed(*c,&fit.marks,seam_targets,period))).then_some(i)).collect();
        if periodic && t==0. {
            seam_controls=fit.controls.iter().map(|c|{
                let mut row=json!({"control":body.names[c.bone()],
                    "startObserved":observed(*c,&fit.marks,seam_start_targets,0.),
                    "endObserved":observed(*c,&fit.marks,seam_end_observations,period)});
                if grounded {
                    row["startContactConstrained"]=json!(observed(*c,&fit.marks,&seam_start_contacts,0.));
                    row["endContactConstrained"]=json!(observed(*c,&fit.marks,&seam_end_contacts,period));
                }
                row
            }).collect::<Vec<_>>();
        }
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
        let mut prior=local.parameters(&old,Some(&warm_prior));
        let mut centered=old.clone();
        let mut shifted=Vec::new();
        let mut center_controls=vec![];
        for &i in &active {
            let c=fit.controls[i];
            let correction=if !real_observed(c,t) {
                interpolate_correction(&corrections[i],t,periodic.then_some(period))
            }else{None};
            if let Some(correction)=correction {correction.apply(c,&mut centered,&body);center_controls.push(i);}
            shifted.extend(std::iter::repeat_n(correction.is_some(),c.len()));
        }
        let center=local.parameters(&centered,Some(&prior)).into_iter().zip(shifted).map(|(v,on)|on.then_some(v)).collect::<Vec<_>>();
        let (pose,iterations,rank,parameters) = if active.is_empty() {
            (old.clone(),0,0,vec![])
        } else if let Some((pose,it,rank,parameters,p))=seeds.remove(&j).filter(|_|center_controls.is_empty()) {
            prior=p;(pose,it,rank,parameters)
        } else {
            let opposite=if t==0. {seam_end.as_ref().map(|p|(p,seam_targets))}else{None};
            local.solve(&old,seen,opposite,Some((&warm_x,&warm_prior)),Some(&center),t==0.,spec.iterations)
                .with_context(||format!("motion fit: sample {t}s"))?
        };
        let mut k=0;
        for &i in &active {
            let n=fit.controls[i].len();
            // Synthetic anchor-only keys cannot overwrite genuine
            // per-control warm history. Never-observed anchor controls
            // retain their original contact-only warm rule.
            if real_observed(fit.controls[i],t)||corrections[i].is_empty() {
                previous[i]=Some((parameters[k..k+n].to_vec(),prior[k..k+n].to_vec()));
            }
            k+=n;
        }
        let mut limits = vec![];
        for (i,c) in fit.controls.iter().enumerate() {
            if !observed(*c,&fit.marks,seen,t) {gaps[i].push(t);}
            if !active.contains(&i) {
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
        let mut solve=json!({"time":t,"visible":seen.len(),"iterations":iterations,"rankEstimate":rank,
            "selectedDofs":active_dofs,"underconstrained":rank<active_dofs,
            "activeLimits":limits});
        if periodic && t==0. {solve["sharedEndpointTime"]=json!(period);solve["endpointVisible"]=json!(seam_end_observations.len());if grounded {solve["endpointContactTargets"]=json!(seam_end_contacts.len());}}
        if grounded {solve["visible"]=json!(real_seen.len());solve["contactTargets"]=json!(seen.len()-real_seen.len());
            if !center_controls.is_empty() {solve["interpolatedCorrectionControls"]=json!(center_controls.iter().map(|&i|if matches!(fit.controls[i],Control::Root){"rootTranslation"}else{&body.names[fit.controls[i].bone()]}).collect::<Vec<_>>());}}
        if !fit.directions.is_empty() {
            solve["visible"]=json!(point_count);solve["directionTargets"]=json!(direction_count);
            if periodic&&t==0. {
                let n=seam_end_observations.iter().filter(|o|o.direction.is_none()).count();
                solve["endpointVisible"]=json!(n);solve["endpointDirectionTargets"]=json!(seam_end_observations.len()-n);
            }
        }
        solves.push(solve);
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
    let (after,candidate_contact_error)=if grounded {grounded_bake(&asset,&*saved.expanded()?,&spec.clip)?}
        else {(bake(&asset,&*saved.expanded()?,&spec.clip)?,None)};
    let measured: Vec<_> = prepared.samples.iter().zip(&spec.samples).map(|(s,raw)|evaluate(&fit,&before,&after,s.time,&s.targets,"observed",Some(raw))).collect::<Result<_>>()?;
    let mut mids = vec![];
    // Midpoints only have a target when both bounding observations are present
    // for the same landmark and view. They are interpolation checks, not new
    // measured evidence; pixel uncertainty uses the larger endpoint sigma.
    for w in prepared.samples.windows(2) {
        let interpolated: Vec<_> = w[0].targets.iter().filter(|a|a.direction.is_none()).filter_map(|a| {
            let b=w[1].targets.iter().find(|b|b.direction.is_none()&&a.mark==b.mark&&a.view==b.view)?;
            Some(Target {position:lerp3(a.position,b.position,0.5),confidence:a.confidence.min(b.confidence),
                sigma:a.sigma.max(b.sigma),..*a})
        }).collect();
        mids.push(evaluate(&fit,&before,&after,(w[0].time+w[1].time)*0.5,&interpolated,"interpolated midpoint",None)?);
    }
    // Check every recorded key and midpoint, not just solved poses:
    // quaternion spline interpolation can escape a cone or twist bound.
    let key_times: Vec<f64> = after.times.iter().map(|&t|t as f64).collect();
    let times_checked = key_times.len()*2-1;
    let mut limit_off = BTreeMap::<String,(f64,f64)>::new();
    // The rotation constraint is checked in its actual rest reference.
    // Also observe geometric signed bend for a generated hinge, so an
    // independent translation cannot masquerade as a measured bone angle.
    let mut hinge_ranges=BTreeMap::<usize,[f64;2]>::new();
    let mut bend_ranges=BTreeMap::<usize,([f64;2],usize,usize)>::new();
    // Sample actual prior and candidate tracks, not the per-observation
    // optimizer buffer. Report local angular speeds, without imposing a gate.
    let mut clock:Vec<_>=key_times.iter().copied().chain(key_times.windows(2).map(|w|(w[0]+w[1])*0.5)).collect();
    clock.sort_by(f64::total_cmp);
    let mut motion = BTreeMap::<String,([f64;2],[f64;2],f64,f64)>::new();
    let mut previous_pose:Option<(f64,Poser,Poser)>=None;
    for t in clock {
        let p = sample(&asset,&after,t);
        let old=sample(&asset,&before,t);
        let world=(!bends.is_empty()).then(||p.world_all());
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
            let h=match body.limits[i] {Limit::Hinge {axis,min,max,reference}=>{
                let h=hinge(p.q[i],axis,min,max,None);
                let angle=(h+reference).to_degrees();
                let range=hinge_ranges.entry(i).or_insert([angle,angle]);
                range[0]=range[0].min(angle);range[1]=range[1].max(angle);
                if body.sources[i]=="bendLimits" {
                    if let (Some(b),Some((q,at)))=(bends.get(&i),&world) {
                        let ax=quat_rotate(q[b.above],axis);
                        let a=sub(at[i],at[b.above]);let c=sub(at[b.below],at[i]);
                        let project=|v:V3|sub(v,scale(ax,dot(v,ax)));
                        let row=bend_ranges.entry(i).or_insert(([f64::INFINITY,f64::NEG_INFINITY],0,0));
                        if len(project(a))>1e-9*len(a)&&len(project(c))>1e-9*len(c) {
                            let d=gb_motion::anim::bend_about(ax,a,c).to_degrees();
                            row.0[0]=row.0[0].min(d);row.0[1]=row.0[1].max(d);row.1+=1;
                        }else{row.2+=1;}
                    }
                }
                h
            },_=>0.};
            let (bounded,_,_) = reach::project(&body.limits[i],p.q[i],h);
            let off=angle(quat_normalize(p.q[i]),quat_normalize(bounded)).to_degrees();
            let e=limit_off.entry(body.names[i].clone()).or_insert((0.,t));
            if off>e.0 { *e=(off,t); }
        }
        previous_pose=Some((t,old,p));
    }
    let max_limit_off = limit_off.values().map(|x|x.0).fold(0.,f64::max);
    let safe = max_limit_off<=0.05;
    // A free rotation projects to itself. That identity is not an
    // anatomical limit check. Describe the actual resolved constraints
    // without inventing a limit, even for selected but unobserved controls.
    let selected: BTreeSet<_>=spec.rotations.iter().map(String::as_str).collect();
    let mut unconstrained=vec![];
    let mut checked_count=0;
    let limits:Vec<_>=selected.into_iter().map(|name|{
        let i=asset.bone_index[name];
        let measured=limit_off.get(name);
        let constrained=!matches!(body.limits[i],Limit::Free);
        let checked=constrained&&measured.is_some();
        if !constrained {unconstrained.push(name);}
        if checked {checked_count+=1;}
        let mut row=json!({"bone":name,"source":body.sources[i],"fitControlActive":measured.is_some(),
            "constraintChecked":checked,
            "offDegrees":if checked {measured.map(|m|m.0)}else{None},
            "time":if checked {measured.map(|m|m.1)}else{None}});
        if let Some(b)=bends.get(&i) {
            row["declaredBendRangeDegrees"]=json!(b.range);
            if !constrained {
                row["constraintNote"]=json!("Declared generated bend has no resolved hinge axis; cannot verify it as a signed hinge.");
            }
        }
        row["limit"]=json!(match &body.limits[i] {
            Limit::Free=>"free",
            Limit::Fixed=>"fixed",
            Limit::Zero=>"undeclared",
            Limit::Hinge{axis,min,max,reference}=>{
                row["axisRestWorld"]=json!(axis);
                row["restRelativeRangeDegrees"]=json!([min.to_degrees(),max.to_degrees()]);
                row["referenceDegrees"]=json!(reference.to_degrees());
                row["rangeDegrees"]=json!([(min+reference).to_degrees(),(max+reference).to_degrees()]);
                row["sampledHingeRangeDegrees"]=json!(hinge_ranges.get(&i));
                if let Some((angles,count,undefined))=bend_ranges.get(&i) {
                    let range=(*count>0).then_some(*angles);
                    let bounds=[(min+reference).to_degrees(),(max+reference).to_degrees()];
                    row["geometricBend"]=json!({"sampledRangeDegrees":range,"sampleCount":count,"undefinedCount":undefined,
                        "withinTolerance":(*undefined==0&&*count>0).then(||angles[0]>=bounds[0]-0.05&&angles[1]<=bounds[1]+0.05),
                        "scope":"Actual sampled joint heads around the carried rest axis; advisory geometry, distinct from the local rotation constraint."});
                }
                "hinge"
            }
            Limit::Swing{axis,cone,twist}=>{
                row["axisRestWorld"]=json!(axis);
                row["coneDegrees"]=json!(cone.to_degrees());
                row["twistRangeDegrees"]=json!(twist.map(f64::to_degrees));
                "swing"
            }
        });
        row
    }).collect();
    let mut report = json!({"clip":spec.clip,"interval":spec.interval,"frame":"recipeWorld","units":"meters","metersPerUnit":meters,
        "assembledGroundShiftM":asset.ground*meters,"coordinateMapping":"subtract actual assembled floor lift before metres; future build geometry options can change rig/floor",
        "landmarkMappings":fit.marks[..fit.observed_marks].iter().map(|m|json!({"landmark":m.name,"bone":body.names[m.bone],"offsetM":scale(m.local,meters)})).collect::<Vec<_>>(),
        "changedTracks":changed,"untouchedTracks":untouched,"rootTranslationSelected":fit_root,"unobservedControlsKept":skipped,
        "unobservedControlAdvisory":{"strategy":"No interior keys at times without an affected positive-confidence landmark; interpolate neighboring keys. Missing endpoints retain authored pose/path. Root at zero is locked.",
            "byControl":fit.controls.iter().zip(&gaps).map(|(c,t)|json!({"control":if matches!(c,Control::Root) {"rootTranslation"}else{&body.names[c.bone()]},"unobservedTimes":t})).collect::<Vec<_>>()},
        "rootInitialLocked":fit_root,"robustHuberM":fit.huber,"maxIterationsPerSample":spec.iterations,
        "regularization":{"referenceLengthM":fit.reference_length_m,"poseWeight":fit.pose_weight,"warmWeight":fit.warm_weight,
            "poseCoefficientM2":fit.pose_weight*fit.reference_length_m.powi(2),"warmCoefficientM2":fit.warm_weight*fit.reference_length_m.powi(2),
            "parameters":"rotation radians; root translation divided by reference length","warmStart":"previous observed correction per control; sample-local, not a speed or temporal optimization"},"rootMotionRetained":root_retained,
        "coverage":{"mappedLandmarks":fit.observed_marks,"samples":spec.samples.len(),
            "missing":prepared.samples.iter().map(|s|s.missing).sum::<usize>(),
            "zeroConfidence":prepared.samples.iter().map(|s|s.zero_confidence).sum::<usize>()},
        "summary":if fit.cameras.is_empty() {summary(&measured)}else{pixel_summary(&fit,&measured,false)},
        "midpointSummary":if fit.cameras.is_empty(){summary(&mids)}else{pixel_summary(&fit,&mids,true)},"observations":measured,"midpoints":mids,"solves":solves,
        "selectedLimitCheck":{"sampleCount":times_checked,"worstDegrees":(checked_count>0).then_some(max_limit_off),"byBone":limits,"withinTolerance":(checked_count>0).then_some(safe),"toleranceDegrees":0.05,
            "constrainedCheckedCount":checked_count,"unconstrainedRotationCount":unconstrained.len(),"unconstrainedRotations":unconstrained,
            "scope":"withinTolerance applies only to actual resolved constraints on active selected rotations. Free rotations have no anatomical limit to verify; unobserved selected tracks are retained, not newly checked. This is not an anatomical or motion-quality assessment."},
        "angularMotionAdvisory":{"sampleCount":times_checked,"space":"local rotation, successive baked keys and midpoints",
            "byBone":motion.iter().map(|(bone,(v,t,d,at))|json!({"bone":bone,
                "beforePeakDegPerSec":v[0],"beforePeakTime":t[0],"afterPeakDegPerSec":v[1],"afterPeakTime":t[1],
                "maxChangeFromPriorDeg":d,"maxChangeTime":at})).collect::<Vec<_>>()},
        "candidateSafeForSelectedLimits":safe,"uncertainty":"local Jacobian rank is approximate; missing or ambiguous motion is not recovered. Pose prior and temporal warm start only, no collision/contact or global temporal solve.",
        "timingMs":{"draftAndRead":setup_ms,"solve":solve_ms,"serializedCandidateEvaluation":started.elapsed().as_secs_f64()*1000.-setup_ms-solve_ms},
        "measurementScope":"Residuals compare an assembled skeleton, not skin or rendered playback."});
    report["rigEvaluation"]=json!("assembled");
    if !fit.cameras.is_empty() {
        report.as_object_mut().unwrap().shift_remove("robustHuberM");
        report["robustHuberSigma"]=json!(fit.huber);
        let weights=report["regularization"].as_object_mut().unwrap();
        weights.shift_remove("poseCoefficientM2");weights.shift_remove("warmCoefficientM2");
        weights.insert("poseCoefficientSigma2".into(),json!(fit.pose_weight));
        weights.insert("warmCoefficientSigma2".into(),json!(fit.warm_weight));
        weights.insert("objectiveUnits".into(),json!("confidence-weighted squared normalized image residuals (sigma²)"));
        report["units"]=json!("pixels");
        report["inputUnits"]=json!(spec.units);
        report["objective"]=json!("confidence-weighted image residual divided by sigmaPx; Huber loss in sigma units");
        report["cameras"]=json!(fit.cameras.iter().map(|c|(c.name.clone(),c.report())).collect::<serde_json::Map<_,_>>());
        report["coverage"]["mappedViews"]=json!(fit.cameras.len());
        report["uncertainty"]=json!("local image-space Jacobian rank is approximate; one view can leave depth or twist ambiguous, and even multiple views may be degenerate. Pose prior and warm start select a plausible solution, not evidence of unobserved motion. Fixed supplied cameras only; no camera estimation, collision/contact or global temporal solve.");
    }
    if periodic {
        report["periodicBoundary"]=json!({
            "strategy":"One local parameter vector fitted jointly to actual start/end world observations; emitted identical local endpoint keys. Missing endpoints use the opposite observation where available; neither retains authored boundary.",
            "startTime":0.,"endTime":period,
            "startVisible":seam_start_targets.len(),"endVisible":seam_end_observations.len(),"byControl":seam_controls,
            "before":loop_seam(&asset,&before,&fit),"after":loop_seam(&asset,&after,&fit),
            "rootMotionRetained":root_retained,
            "note":"Local rotation closure and adjacent baked-key angular velocity are advisory, not proof of natural periodic motion. Scene journey/lap remains independent."
        });
        report["unobservedControlAdvisory"]["strategy"]=json!("No interior keys without affected positive-confidence landmarks; interpolate neighboring keys. Periodic endpoints share one pose fitted to both endpoints, or retain the authored boundary when neither is observed.");
    }
    if grounded {
        let after_cycle=contact::cycle(&asset,&after,meters,&anchors)?;
        if let (Some(a),Some(b))=(contact_cycle,after_cycle) {
            ensure!(len(sub(a.lap_m,b.lap_m))<=1e-8,"motion fit: retained root journey changed in the serialized periodic clip");
        }
        let (prior,_) = contact::report(&fit,&before,&anchors,contact_cycle);
        let (candidate,anchors_safe) = contact::report(&fit,&after,&anchors,after_cycle);
        let verified=candidate_contact_error.is_none()&&contact::verified(&after,&anchors);
        report["contactFitClock"]=contact_clock.report();
        report["contactCorrectionPrior"]=json!({"observationSeedTimes":evidence_indices.len(),"mixedObservationResolves":mixed_seeds,
            "strategy":"At anchor-only control keys, center pose and warm priors on interpolated real-observation correction; controls without any observed correction retain authored prior. No synthetic landmark residuals."});
        report["contactConstraints"]=json!({
            "before":prior,"after":candidate,"priorTypedContactError":prior_contact_error,
            "candidateTypedContactError":candidate_contact_error,
            "candidateTypedContacts":after.report["typedContacts"],"existingTypedContactsVerified":verified,
            "strategy":"Explicit world anchor targets use quadratic physical residuals jointly with observed metre targets; no robust outlier discount.",
            "anchorsMet":anchors_safe,"candidateSatisfiesContactIntent":anchors_safe&&verified
        });
        report["uncertainty"]=json!("Local Jacobian rank is approximate; contact anchors enforce only the named point constraints, not natural movement, whole-mesh floor or collision. Warm correction is not a global temporal solve.");
        let gap_strategy=if periodic {
            report["periodicBoundary"]["startContactTargets"]=json!(seam_start_contacts.len());
            report["periodicBoundary"]["endContactTargets"]=json!(seam_end_contacts.len());
            report["periodicBoundary"]["strategy"]=json!("One shared local pose fitted to observed and explicitly anchored world endpoints. Wrapped plant targets use the retained baked lap. If neither endpoint observes or constrains a control, retain its authored boundary.");
            json!("Interior keys are emitted only with affected positive-confidence landmarks or contact targets; interpolate other gaps. Periodic endpoints jointly use both sets of targets; retain authored boundary for controls with neither.")
        }else{
            json!("Interior keys are emitted only with affected positive-confidence landmarks or explicit contact targets; interpolate other gaps. Missing endpoints retain authored pose; root at zero stays locked.")
        };
        report["unobservedControlAdvisory"]["strategy"]=gap_strategy;
    }
    if !fit.directions.is_empty() {
        report["directionConstraints"]=direction::report(&fit,spec,&before,&after)?;
        report["coverage"]["positionFittedLandmarks"]=json!(fit.marks[..fit.observed_marks].iter().filter(|m|m.fit_position).count());
        report["coverage"]["mappedDirections"]=json!(fit.directions.len());
        for (row,mark) in report["landmarkMappings"].as_array_mut().unwrap().iter_mut().zip(&fit.marks[..fit.observed_marks]) {
            row["positionFit"]=json!(mark.fit_position);
        }
        if periodic {
            let a=seam_start_targets.iter().filter(|o|o.direction.is_none()).count();
            let b=seam_end_observations.iter().filter(|o|o.direction.is_none()).count();
            report["periodicBoundary"]["startVisible"]=json!(a);
            report["periodicBoundary"]["endVisible"]=json!(b);
            report["periodicBoundary"]["startDirectionTargets"]=json!(seam_start_targets.len()-a);
            report["periodicBoundary"]["endDirectionTargets"]=json!(seam_end_observations.len()-b);
        }
    }
    Ok((candidate,report))
}

/// Write into a fresh output directory; never overwrite the input recipe.
pub fn command(recipe: &Recipe, file: &Path, out: &Path) -> Result<Value> {
    let spec: Spec = serde_json::from_slice(&gb_core::asset_io::read(file,1_000_000)?).context("reading motion fit observations")?;
    let (candidate,mut report) = run(recipe,&spec)?;
    gb_core::file_access::create_dir_all(out)?;
    let recipe_out=out.join("recipe.json");
    let report_out=out.join("landmark_fit.json");
    ensure!(!gb_core::file_access::exists(&recipe_out) && !gb_core::file_access::exists(&report_out),"motion fit: choose an output folder without recipe.json or landmark_fit.json");
    let safe=report["candidateSafeForSelectedLimits"]==true
        && (report.get("contactConstraints").is_none()
            || report["contactConstraints"]["existingTypedContactsVerified"]==true);
    report["candidateWritten"]=json!(safe);
    if !safe {
        if report["contactConstraints"]["candidateTypedContactError"].is_string() {
            report["candidateWriteReason"]=json!("No candidate written: contactConstraints.candidateTypedContactError records failure of the existing typed contact constraints.");
        } else {
            report["candidateWriteReason"]=json!("No candidate written: selected joint limits or existing typed contact constraints were not verified. Measurements are in selectedLimitCheck.byBone and contactConstraints, when present.");
        }
    } else if report["contactConstraints"]["anchorsMet"]==false {
        report["candidateWriteReason"]=json!("Editable draft written: existing typed contact constraints and selected limits hold, but requested world anchor tolerances were not met. The residuals are in contactConstraints.after.");
    }
    if safe {
        gb_core::file_access::write_new(&recipe_out, serde_json::to_string_pretty(&candidate)?+"\n")?;
        report["candidate"]=json!(recipe_out);
    }
    report["report"]=json!(report_out);
    gb_core::file_access::write_new(&report_out,serde_json::to_string_pretty(&report)?+"\n")?;
    Ok(report)
}

use crate::capture_observations::{FileField, file_fields};

const SPEC_FIELDS: &[FileField] = &[
    ("units", "meters, pixels or normalized (u/W,v/H). No mixed metric/image objective."),
    ("frame", "recipeWorld: +Y up,+Z forward, remove actual floor lift before converting to metres."),
    ("clip", "Existing independent direct-rest clip, explicit length (0,60]s; tracks required ({} allowed), direct bone rotation/translation only. ground:false or true with contactAnchors; no copied/blended/driven dependencies/corrections/touches."),
    ("interval", "Exactly [0,clip.length] seconds."),
    ("rotations", "Distinct non-root bone names with declared usable joint limits; ≤48 total DOFs (hinge=1/free=3/root=3)."),
    ("rootTranslation", "Boolean false by default; one-shot only, no existing yaw path when changing translation. Loop retains authored rootMotion."),
    ("landmarks", "Named mappings, 1–32 (zero for contact-only)."),
    ("samples", "0–128 distinct increasing times in interval; ≥1 unless grounded. Missing targets allowed; image camera-landmark-time slots ≤8192; bounded FK/solver work."),
    ("iterations", "Integer 1–40, default 24."),
    ("huberM", "Metre mode only, 0.001–10, default 0.04."),
    ("huberSigma", "Image mode only, 0.1–100, default 3 (sigma units)."),
    ("poseWeight", "Dimensionless prior weight: metric 0–1 default 0.0001; image 0–100 default 4."),
    ("warmWeight", "Previous-pose continuity weight, same range/default as poseWeight."),
    ("cameras", "Image mode only: 1–4 named fixed calibrated cameras."),
    ("contactAnchors", "Metric grounded only: 1–16 entries keyed by every plant op ID (not release)."),
    ("directions", "Metric only: 1–32 named two-landmark unit direction constraints."),
];
const MAPPING_FIELDS: &[FileField] = &[
    ("bone", "Existing non-root bone."),
    ("offsetM", "Bone-local vec3 metres, ±10000; default [0,0,0]."),
    ("fitPosition", "Boolean true default; false requires participation in directions."),
];
const SAMPLE_FIELDS: &[FileField] = &[
    ("time", "Seconds within interval (grounded times distinct in float32 glTF too)."),
    ("points", "Metric only; required named map, {} allowed; absent/null observations missing."),
    ("views", "Image only; required camera→landmark map, {} allowed; absent/null missing."),
];
const POINT_FIELDS: &[FileField] = &[
    ("position", "Vec3 recipeWorld metres, finite ±10000 per component."),
    ("confidence", "0–1 default 1; zero removes target."),
];
const IMAGE_FIELDS: &[FileField] = &[
    ("position", "[u,v] pixels or normalized; continuous in image bounds."),
    ("sigmaPx", "Required positive uncertainty in pixels even normalized; 0.001–100000."),
    ("confidence", "0–1 default 1; zero removes target."),
];

pub(crate) fn file_help() -> Vec<(&'static str, String)> {
    let mut out = String::from("Strict JSON observations (1 MB max). Explicit scale.metersPerUnit required. Fit writes landmark_fit.json plus editable recipe.json only if selected limits and existing typed contacts hold. No overwrite. No active secondary contact dynamics, glide/link/pad/loose/soft/cage interactions.\n");
    file_fields(&mut out, "Root", SPEC_FIELDS);
    file_fields(&mut out, "landmarks.<name>", MAPPING_FIELDS);
    file_fields(&mut out, "samples[]", SAMPLE_FIELDS);
    file_fields(&mut out, "samples[].points.<name>", POINT_FIELDS);
    file_fields(&mut out, "samples[].views.<camera>.<name>", IMAGE_FIELDS);
    let mut extra = String::new();
    file_fields(&mut extra, "cameras.<name> (calibration always pixels)", camera::CAMERA_FIELDS);
    extra.push_str("Contact anchors require axial typed plant/release supports, measured/anatomical sole patches; no other ops or mesh-dependent stretch pulls.\n");
    file_fields(&mut extra, "contactAnchors.<plantId>", contact::ANCHOR_FIELDS);
    file_fields(&mut extra, "directions.<name>", direction::DIRECTION_FIELDS);
    vec![("", out), ("constraints", extra)]
}

#[cfg(test)]
mod file_help_tests {
    use super::*;
    use crate::capture_observations::assert_file_fields;

    #[test]
    fn observations_help_matches_strict_parser() {
        assert_file_fields::<Spec>(&[SPEC_FIELDS]);
        assert_file_fields::<Mapping>(&[MAPPING_FIELDS]);
        assert_file_fields::<Sample>(&[SAMPLE_FIELDS]);
        assert_file_fields::<Observation>(&[POINT_FIELDS]);
        assert_file_fields::<ImageObservation>(&[IMAGE_FIELDS]);
        let sections = file_help();
        assert_eq!(sections.iter().map(|(name, _)| *name).collect::<Vec<_>>(), vec!["", "constraints"]);
        assert!(sections.iter().all(|(_, text)| text.len() < 4000));
        let spec: Spec = serde_json::from_value(json!({
            "units":"meters","frame":"recipeWorld","clip":"turn","interval":[0,1],
            "rotations":["neck"],"landmarks":{"eye":{"bone":"head"}},
            "samples":[{"time":0.5,"points":{"eye":{"position":[0,0.5,0]}}}]
        })).unwrap();
        assert_eq!(spec.iterations, 24);
        assert!(!spec.root_translation);
        assert!(spec.landmarks["eye"].fit_position);
        assert_eq!(spec.samples[0].points.as_ref().unwrap()["eye"].as_ref().unwrap().confidence, 1.);
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion fit" => &[
            ("activeLimits", "Per-solve bone/constraint rows identifying active resolved limits at that observed time or contact target."),
            ("contactConstraints", "Before/after sampled plant anchor height, lateral position error and lateral drift (m), with worst times (s). Samples baked keys, midpoints and exact plant/release boundaries; anchor bounds use 1% of limb length vertically, 5% laterally. Records existing typed-contact verification separately from anchor agreement. Does not measure whole-mesh clearance."),
            ("directionConstraints", "Observed-time direction angle residuals (degrees), effective confidence weights, target rest lever length and source length comparisons (m), and adjacent observed position/angular speeds (m/s, degrees/s). Gaps are not bridged; no synthetic midpoint direction errors."),
            ("periodicBoundary", "Endpoint observation and constraint coverage, common fitted local boundary pose, measured local quaternion closure and adjacent baked-key angular velocities (degrees/s); separate retained root lap (translation in m, yaw in degrees). Finite secants are not exact derivatives or motion-quality assessments."),
            ("selectedLimitCheck", "Active selected rotations with resolved constraints: sample count, per-bone actual local limits, worst limit excess in degrees and tolerance 0.05°. Free or unobserved rotations are not newly verified; geometric hinge bending is reported separately."),
            ("targetRestLeverM", "Target rest endpoint separation in meters. Multiplies source/target unit-vector chord difference to obtain a meter residual."),
            ("withinTolerance", "SelectedLimitCheck: sampled active resolved limits meet 0.05° tolerance; null when none were measured. Direction constraints do not define a limit pass. ContactConstraints: sampled named anchors meet vertical and lateral tolerances; independent of whole-mesh or typed-contact verdict."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
