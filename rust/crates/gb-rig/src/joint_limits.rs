//! Shared resolved joint angular limits, in rest-world axes, radians from bind.
//! Geometry/authoring provenance is kept distinct from the effective rotation
//! constraint. The initial extraction retains existing consumer policies;
//! missing declarations will become zero-range in the explicit intent stage.
use anyhow::{Context,Result,ensure};
use gb_core::{json as j, math::*,Recipe,joint_intent::{self,Declaration,BoxRange}};
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use gb_core::diagnostic::Diagnostic;
use crate::{Asset, LimbEntry, skeleton::{Constraint,Joint}};
use std::{collections::BTreeMap, f64::consts::PI};
const ID: Quat = [0.,0.,0.,1.];
fn unit(v: V3) -> V3 { let l=len(v); if l<1e-300 {[0.;3]}else{scale(v,1./l)} }
fn reject(v: V3, axis: V3)->V3 {sub(v,scale(axis,dot(v,axis)))}
fn len2(a:V3)->f64{dot(a,a)}
fn angle(a:V3,b:V3)->f64{
    let(la,lb)=(len(a),len(b));
    if la<1e-300||lb<1e-300{return 0.;}
    (dot(a,b)/(la*lb)).clamp(-1.,1.).acos()
}
/// A joint limit in rest-world coordinates, radians from rest.
#[derive(Clone, Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase")]
pub enum Limit {
    /// Effective zero motion for an undeclared or unresolved rotation.
    Zero,
    Free,
    Fixed,
    Hinge { axis: V3, min: f64, max: f64, reference: f64 },
    Swing { axis: V3, cone: f64, twist: [f64; 2] },
}

pub fn angle_wrap(a: f64) -> f64 { let mut a = a % (2.0 * PI); if a > PI { a -= 2.0 * PI; }
    if a <= -PI { a += 2.0 * PI; } a }

/// Choose the signed equivalent nearest the permitted interval, then the
/// prior chart (if supplied). A physical half-turn is not automatically the
/// negative representation, and q and -q represent the same rotation.
pub fn nearest_equivalent(raw:f64,min:f64,max:f64,near:Option<f64>)->f64{
    use std::f64::consts::TAU;
    let t=(raw+PI).rem_euclid(TAU)-PI;
    let near=near.unwrap_or(if raw.abs()<=PI+1e-9{raw}else{t});
    let distance=|x:f64|(x-x.clamp(min,max)).abs();
    [t,t+TAU,t-TAU].into_iter().min_by(|&a,&b|{
        let(da,db)=(distance(a),distance(b));
        if (da-db).abs()>1e-9{da.total_cmp(&db)}
        else{(a-near).abs().total_cmp(&(b-near).abs())}
    }).unwrap()
}
pub fn hinge_angle(q:Quat,axis:V3,min:f64,max:f64,near:Option<f64>)->f64{
    nearest_equivalent(2.*dot([q[0],q[1],q[2]],axis).atan2(q[3]),min,max,near)
}
/// Split a normalized q into swing and twist in the permitted angle chart.
/// A pure half-turn about a perpendicular axis has no observable twist;
/// choose the nearest permitted prior (or bind) rather than invent a side.
fn swing_twist(q:Quat,axis:V3,range:[f64;2],near:Option<f64>)->(Quat,f64){
    let q=quat_normalize(q);
    let proj=dot([q[0],q[1],q[2]],axis);
    let angle=if proj.hypot(q[3])<1e-12{near.unwrap_or(0.).clamp(range[0],range[1])}
        else{hinge_angle(q,axis,range[0],range[1],near)};
    (quat_normalize(quat_mul(q,quat_conj(quat_axis_angle(axis,angle)))),angle)
}

pub fn quat_angle(q: Quat) -> f64 { 2.0 * q[3].abs().min(1.0).acos() }

/// Project a parent-relative rotation onto a limit. Returns the rotation,
/// the hinge angle where one applies, and the bounds it now sits on.
pub fn project(limit: &Limit, q: Quat, hinge: f64) -> (Quat, f64, Vec<&'static str>) {
    let mut active = vec![];
    match limit {
        Limit::Free => (q, hinge, active),
        Limit::Zero => (ID,0.,vec!["undeclaredRange"]),
        Limit::Fixed => (ID, 0.0, vec!["fixed"]),
        Limit::Hinge { axis, min, max, .. } => {
            let t = hinge.clamp(*min, *max);
            if t <= *min + 1e-9 { active.push("min"); }
            if t >= *max - 1e-9 { active.push("max"); }
            (quat_axis_angle(*axis, t), t, active)
        }
        Limit::Swing { axis, cone, twist } => {
            let (swing, tw) = swing_twist(q, *axis,*twist,None);
            let t = tw.clamp(twist[0], twist[1]);
            // A bound counts once the twist reaches it; a range of one value
            // (no twist allowed) is always on it and is not reported.
            if twist[0] < twist[1] && tw <= twist[0] + 1e-9 { active.push("twistMin"); }
            if twist[0] < twist[1] && tw >= twist[1] - 1e-9 { active.push("twistMax"); }
            let swing = if swing[3] < 0.0 { swing.map(|x| -x) } else { swing };
            let v = [swing[0], swing[1], swing[2]];
            let s = quat_angle(swing);
            if s >= *cone - 1e-9 && len(v) > 1e-12 { active.push("cone"); }
            let swing = if s > *cone && len(v) > 1e-12 { quat_axis_angle(norm(v), *cone) } else { swing };
            (quat_normalize(quat_mul(swing, quat_axis_angle(*axis, t))), hinge, active)
        }
    }
}

/// How far a joint is bent about `axis`, in radians: the turn about it that
/// carries the incoming bone's direction onto the outgoing one's.
pub fn bend_about(axis: V3, incoming: V3, outgoing: V3) -> f64 {
    let axis = unit(axis);
    let (a, b) = (reject(incoming, axis), reject(outgoing, axis));
    dot(axis, cross(a, b)).atan2(dot(a, b))
}

pub fn bend_references(jj: &[V3], limits: &[Option<(f64,f64)>], any: &[bool], axes_hint: &[Option<V3>], hinges: &[Option<V3>]) -> Vec<Option<V3>> {
    let mut axes = vec![];
        for k in 1..jj.len().saturating_sub(1) {
            let a = sub(jj[k], jj[k - 1]);
            let b = sub(jj[k + 1], jj[k]);
            let axis = cross(a, b);
            axes.push(if len(axis) > 1e-6 * len(a) * len(b) { Some(unit(axis)) } else { None });
        }
        let mut out = vec![];
        for (k, axis) in axes.iter().enumerate() {
            if let Some(Some(authored)) = hinges.get(k) { out.push(Some(*authored)); continue; }
            let limited = k < limits.len() && limits[k].is_some();
            if !limited || (k < any.len() && any[k]) { out.push(None); continue; }
            let mut axis = *axis;
            if axis.is_none() {
                if let Some(Some(authored)) = axes_hint.get(k) {
                    let span = unit(sub(jj[k + 1], jj[k]));
                    let normal = reject(*authored, span);
                    if len2(normal) > 1e-12 { axis = Some(unit(normal)); }
                }
            }
            if axis.is_none() {
                let bent: Vec<usize> = axes.iter().enumerate().filter(|x| x.1.is_some()).map(|x| x.0).collect();
                axis = bent.iter().min_by_key(|&&i| (i as isize - k as isize).abs()).and_then(|&i| axes[i]);
            }
            out.push(axis);
        }
        out
    }


/// Existing articulation declarations on one placed limb. All ranges are
/// authored degrees; actual inner hinge references are resolved separately.
#[derive(Clone,Debug)]
pub struct LimbLimits {
    pub joint_limits:Vec<Option<(f64,f64)>>,
    pub joint_any:Vec<bool>,
    pub joint_axes:Vec<Option<V3>>,
    pub hinges:Vec<Option<V3>>,
    pub root_range:Option<(f64,f64)>,
    pub normalized:Value,
    pub intents:Vec<Option<gb_parts::articulation::ScopedDeclaration>>,
}
pub fn limit_pair(v:&Value)->Option<(f64,f64)> {
    let a=v.as_array()?;Some((a.first()?.as_f64()?,a.get(1)?.as_f64()?))
}
/// Explicit per-inner-joint bounds, preserving original indices for provenance
/// even when a declaration deliberately leaves a joint unspecified.
pub fn explicit_bends(limb:&Value)->impl Iterator<Item=(usize,(f64,f64))>+'_ {
    j::arr(limb,"bendLimits").iter().enumerate().filter_map(|(i,v)|limit_pair(v).map(|a|(i,a)))
}
/// Shared scalar geometric excess. Joint-centre measurements and
/// local rotation constraints intentionally remain different quantities.
pub fn bend_excess(angle:f64,low:f64,high:f64)->f64{
    (low-angle).max(angle-high).max(0.)
}
fn per_joint<T:Clone>(values:&[T],count:usize)->Vec<T>{
    if values.len()==count||values.is_empty(){return values.to_vec();}
    (0..count).map(|k|values[((k as f64)*(values.len()-1) as f64/(count.max(2)-1) as f64).round() as usize].clone()).collect()
}
pub fn limb_limits(asset:&Asset,e:&LimbEntry,side:f64)->Result<LimbLimits>{
    let limb=e.resolved.as_ref();
    let inner=e.bones.len().saturating_sub(2);
    let fm=gb_parts::articulation::read(limb,e.bones.len().saturating_sub(1))?;
    let intents=fm.as_ref().map(|a|a.intents.clone()).unwrap_or_else(||vec![None;e.bones.len()]);
    let fm=fm.map(|a|a.normalized).unwrap_or(Value::Null);
            let fam_joints = j::arr(&fm, "joints");
            let mut joint_limits: Vec<Option<(f64, f64)>> = per_joint(&fam_joints.iter().map(|jt| limit_pair(&jt["bend_deg"])).collect::<Vec<_>>(), inner);
            let mut joint_any: Vec<bool> = per_joint(&fam_joints.iter().map(|jt| matches!(j::s(jt, "type"), Some("ball" | "hydrostatic"))).collect::<Vec<_>>(), inner);
            for (k,p) in explicit_bends(limb) {
                while joint_limits.len() <= k { joint_limits.push(None); }
                joint_limits[k] = Some(p);
                while joint_any.len() <= k { joint_any.push(false); }
                joint_any[k] = false;
            }
            joint_any.resize(joint_limits.len(), false);
            let joint_axes: Vec<Option<V3>> = per_joint(&fam_joints.iter().map(|jt| j::v3k(jt, "axis")).collect::<Vec<_>>(), inner)
                .into_iter().map(|a| a.map(|v| if side < 0.0 { [v[0], -v[1], -v[2]] } else { v })).collect();
            // Written like the segments: on the left side, in the mount's frame.
            let turn = crate::layout::mount_axes(asset.layout.spine.as_deref(), limb.get("mount").unwrap_or(&Value::Null)).ok().flatten();
            let hinges: Vec<Option<V3>> = j::arr(&limb["articulation"], "joints").iter().map(|jt| j::v3k(jt, "axis").map(|v| {
                let v = if e.side < 0.0 { [v[0], -v[1], -v[2]] } else { v };
                unit(turn.map_or(v, |a| add(add(scale(a[0], v[0]), scale(a[1], v[1])), scale(a[2], v[2]))))
            })).collect();

    let root_range=fm.get("root").and_then(|r|limit_pair(&r["range_deg"]));
    Ok(LimbLimits{joint_limits,joint_any,joint_axes,hinges,root_range,normalized:fm,intents})
}

/// Existing support chain geometric ranges; carry authored axes and signed
/// reference as before, but derive them here rather than inside the animator.
pub fn support_limits(chain:&[&Joint],joints:&[V3])->LimbLimits{
    let inner=joints.len().saturating_sub(2);
    let mut joint_limits: Vec<Option<(f64, f64)>> = vec![None; inner];
    let mut joint_axes: Vec<Option<V3>> = vec![None; inner];
    for k in 1..=inner {
        let Some(Constraint::Hinge { axis, min, max, reference }) = chain[k].constraint.as_ref().and_then(|d|d.rotation.as_ref()) else { continue };
        let a = chain[k].axes;
        let world = unit([0, 1, 2].map(|i| a[0][i] * axis[0] + a[1][i] * axis[1] + a[2][i] * axis[2]));
        let (incoming, outgoing) = (sub(joints[k], joints[k - 1]), sub(joints[k + 1], joints[k]));
        let r = cross(incoming, outgoing);
        // Signed bend about the rest bend axis (the hinge axis when straight).
        let (rest_bend, flip) = if len(r) > 1e-6 * len(incoming) * len(outgoing) {
            (angle(incoming, outgoing), dot(r, world) < 0.0)
        } else { (0.0, false) };
        let s = if flip { -1.0 } else { 1.0 };
        // `rest_bend` is in radians; limits are in degrees.
        let rb = rest_bend.to_degrees();
        let (a0, a1) = (rb + s * (min - reference), rb + s * (max - reference));
        joint_limits[k - 1] = Some((a0.min(a1), a0.max(a1)));
        joint_axes[k - 1] = Some(world);
    }

    LimbLimits{joint_any:vec![false;joint_limits.len()],joint_limits,joint_axes,hinges:vec![],root_range:None,normalized:Value::Null,intents:vec![]}
}

const IDENTITY_FRAME:[V3;3]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
fn apply_frame(frame:[V3;3],v:V3)->V3{
    add(add(scale(frame[0],v[0]),scale(frame[1],v[1])),scale(frame[2],v[2]))
}
fn axial_frame(frame:[V3;3],v:V3)->V3{
    scale(apply_frame(frame,v),dot(cross(frame[0],frame[1]),frame[2]).signum())
}
fn part_frame(a:&Value)->[V3;3]{
    let cols=j::arr(a,"frame").iter().filter_map(j::v3).collect::<Vec<_>>();
    if cols.len()==3{[cols[0],cols[1],cols[2]]}else{IDENTITY_FRAME}
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="status",rename_all="camelCase")]
pub enum RotationIntent {
    /// A normal editable joint, with an effective range of zero until declared.
    Undeclared,
    /// A declaration exists, but cannot establish an intentional range/frame.
    Unresolved{source:String,reason:String},
    Declared{source:String,limit:Limit,reference_frame:Option<[V3;3]>},
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct TranslationIntent {
    pub source:Option<String>,
    pub frame_rest_world:[V3;3],
    /// Deltas expressed in the declared frame, in recipe units.
    pub range:BoxRange,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ScaleIntent {
    pub source:Option<String>,
    // Local emitted TRS scale factors in actual translation-only bind axes
    // (a rotated anisotropic scale would require shear).
    pub range:BoxRange,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct JointIntent {
    pub rotation:RotationIntent,
    pub translation:TranslationIntent,
    pub scale:ScaleIntent,
}
impl Default for JointIntent{
    fn default()->Self{
        Self{rotation:RotationIntent::Undeclared,
            translation:TranslationIntent{source:None,frame_rest_world:IDENTITY_FRAME,range:[[0.;2];3]},
            scale:ScaleIntent{source:None,range:[[1.;2];3]}}
    }
}
impl JointIntent{
    pub fn effective_rotation(&self)->Limit{
        match &self.rotation{RotationIntent::Declared{limit,..}=>limit.clone(),_=>Limit::Zero}
    }
    pub fn reference_frame(&self)->Option<[V3;3]>{
        match &self.rotation{RotationIntent::Declared{reference_frame,..}=>*reference_frame,_=>None}
    }
    fn apply(&mut self,d:&Declaration,basis:[V3;3],source:&str,pair:Option<[V3;2]>)->Result<()>{
        if d.rotation.is_some()||!d.unresolved.is_empty(){
            ensure!(matches!(self.rotation,RotationIntent::Undeclared),
                Diagnostic::error("rig.conflictingRotation","joint",source,"multiple rotation declarations target this joint",Some(json!(d)),json!({"description":"at most one rotation declaration per resolved joint","existing":self.rotation})));
            let unresolved=|reason:String|RotationIntent::Unresolved{source:source.into(),reason};
            self.rotation=if !d.unresolved.is_empty(){unresolved(format!("missing explicit {}",d.unresolved.join(", ")))}
            else{
                let world=|v|norm(apply_frame(basis,v));
                let resolved=match d.rotation.as_ref().unwrap(){
                    Constraint::Fixed=>Some((Limit::Fixed,None)),
                    Constraint::Free{forward,up}=>Some((Limit::Free,Some(joint_intent::frame(world(*forward),world(*up),"joint",source)?))),
                    Constraint::Swing{axis,cone,twist,up}=>{
                        let axis=world(*axis);
                        Some((Limit::Swing{axis,cone:cone.to_radians(),twist:twist.map(f64::to_radians)},
                            Some(joint_intent::frame(axis,world(up.unwrap()),"joint",source)?)))
                    }
                    Constraint::Hinge{axis,min,max,reference}=>Some((Limit::Hinge{axis:world(*axis),min:(min-reference).to_radians(),
                        max:(max-reference).to_radians(),reference:reference.to_radians()},None)),
                    Constraint::Bend{axis,range}=>{
                        let axis=world(axis.unwrap());
                        pair.and_then(|[a,b]|{
                            // A collinear pair still has a stable explicit
                            // plane if the authored hinge axis is nonparallel
                            // to both actual spans. Never infer that plane.
                            if len(a)<=1e-9||len(b)<=1e-9||len(reject(a,axis))<=1e-6*len(a)||len(reject(b,axis))<=1e-6*len(b){return None;}
                            let reference=bend_about(axis,a,b);
                            let min=range[0].to_radians()-reference;let max=range[1].to_radians()-reference;
                            if min< -PI-1e-9||max>PI+1e-9{return None;}
                            Some((Limit::Hinge{axis,min,max,reference},None))
                        })
                    }
                };
                if let Some((limit,reference_frame))=resolved{RotationIntent::Declared{source:source.into(),limit,reference_frame}}
                else{unresolved("declared bend axis/range cannot resolve a signed angle on the actual assembled spans".into())}
            };
        }
        if let Some(range)=d.translation{
            ensure!(self.translation.source.is_none(),"{source}: conflicting translation declaration at {:?}",self.translation.source);
            self.translation=TranslationIntent{source:Some(source.into()),frame_rest_world:basis,range};
        }
        if let Some(range)=d.scale{
            ensure!(self.scale.source.is_none(),"{source}: conflicting scale declaration at {:?}",self.scale.source);
            self.scale=ScaleIntent{source:Some(source.into()),range};
        }
        Ok(())
    }
}
/// Part actuator metadata identifies the actual owner and placed frame.
/// Its amplitude is NOT an authored allowable rotation range.
#[derive(Clone,Debug,Serialize)]
pub struct PartActuator{
    pub owner:String,pub frame:[V3;3],pub axis_rest_world:V3,pub amplitude_degrees:f64,pub role:String,pub source:String,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct LinearSlide{
    pub frame:[V3;3],pub axis_rest_world:V3,pub range:[f64;2],pub source:String,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct SurfaceGlide{pub name:String,pub host:String,pub carrier:String,pub range:[[f64;2];2]}
/// A loose-skin carrier has a radial displacement allowance measured in
/// posed recipe-world skin-equivalent units, not a generic XYZ joint range.
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct NativeLoose { pub name:String,pub host:String,pub carrier:String,pub source:String,pub max_skin:f64,pub share:f64 }
/// One rotation-constraint row per actual bone. Raw root steering, part
/// actuator and surface-slide declarations are retained separately: they
/// describe different DOFs, and cannot safely be treated as hinge bounds.
#[derive(Clone,Debug)]
pub struct JointRow {
    pub name:String,
    pub parent:Option<usize>,
    pub explicit:Option<Limit>,
    pub generated_bend:Option<Limit>,
    pub declared_bend:Option<[f64;2]>,
    pub bend_neighbors:Option<[usize;2]>,
    pub root_range:Option<(f64,f64)>,
    pub part_hinges:Vec<PartActuator>,
    pub linear_slide:Option<LinearSlide>,
    pub surface_glide:Option<SurfaceGlide>,
    pub native_loose:Option<NativeLoose>,
    pub intent:JointIntent,
}
#[derive(Clone,Debug)]
pub struct JointTable {
    pub rows:Vec<JointRow>,
    pub limbs:BTreeMap<String,LimbLimits>,
}
impl JointTable {
    /// Resolve against the supplied actual layout and bone positions, after
    /// mesh-centred pivots and any cage assembly. No mesh build or motion bake.
    pub fn new(asset:&Asset,recipe:&Recipe)->Result<Self>{
        let mut rows:Vec<_>=asset.bones.iter().map(|b|JointRow{
            name:b.name.clone(),parent:b.parent,explicit:None,generated_bend:None,
            declared_bend:None,bend_neighbors:None,root_range:None,part_hinges:vec![],linear_slide:None,surface_glide:None,native_loose:None,intent:JointIntent::default(),
        }).collect();
        for jt in &asset.layout.skeleton.joints {
            let Some(&i)=asset.bone_index.get(&jt.name) else{continue};
            let Some(declaration)=&jt.constraint else{continue};
            let path=format!("/skeleton/joints/{}/constraint",jt.source);
            rows[i].intent.apply(declaration,jt.axes,&path,None)?;
            let Some(c)=declaration.rotation.as_ref() else{continue};
            let world=|a:V3|norm(add(add(scale(jt.axes[0],a[0]),scale(jt.axes[1],a[1])),scale(jt.axes[2],a[2])));
            rows[i].explicit=Some(match c{
                Constraint::Fixed=>Limit::Fixed,
                Constraint::Hinge{axis,min,max,reference}=>Limit::Hinge{
                    axis:world(*axis),min:(min-reference).to_radians(),max:(max-reference).to_radians(),reference:reference.to_radians()},
                Constraint::Swing{axis,cone,twist,..}=>Limit::Swing{
                    axis:world(*axis),cone:cone.to_radians(),twist:twist.map(f64::to_radians)},
                Constraint::Free{..}=>Limit::Free,
                Constraint::Bend{..}=>unreachable!("skeleton has no inner bend declaration"),
            });
        }
        let mut limbs=BTreeMap::new();
        for (key,e) in &asset.layout.limbs {
            let bones=e.bones.iter().map(|n|asset.bone_index[n]).collect::<Vec<_>>();
            let joints=bones.iter().map(|&i|asset.bones[i].rest).collect::<Vec<_>>();
            let side=if e.suffix.is_empty() {
                asset.layout.spine.as_ref().map_or(e.side,|sp|{
                    let p=sub(joints[0],[0.,asset.ground,0.]);
                    let f=sp.frame_at_arc(sp.project(p));
                    let d=dot(sub(p,f.center),f.lateral);
                    if d>1e-5{1.}else if d< -1e-5{-1.}else{0.}
                })
            } else {e.side};
            let l=limb_limits(asset,e,side)?;
            let owner=recipe.limbs().iter().position(|r|r["uid"]==e.uid).map_or_else(||format!("/limbs/{}",e.uid),|i|format!("/limbs/{i}"));
            let frame=if l.intents.iter().any(Option::is_some){crate::layout::mount_axes(asset.layout.spine.as_deref(),&e.resolved["mount"])?.unwrap_or(IDENTITY_FRAME)}else{IDENTITY_FRAME};
            for (k,decl) in l.intents.iter().enumerate(){
                let Some(decl)=decl else{continue};
                let Some(&i)=bones.get(k) else{continue};
                let d=if e.side<0.{joint_intent::mirrored(&decl.declaration)}else{decl.declaration.clone()};
                let pair=if k>0&&k+1<joints.len(){Some([sub(joints[k],joints[k-1]),sub(joints[k+1],joints[k])])}else{None};
                rows[i].intent.apply(&d,frame,&format!("{owner}/{}",decl.path),pair)?;
            }
            if let Some(&root)=bones.first(){
                rows[root].root_range=l.root_range;
                if l.root_range.is_some()&&matches!(rows[root].intent.rotation,RotationIntent::Undeclared){
                    rows[root].intent.rotation=RotationIntent::Unresolved{source:format!("{owner}/articulation/root"),reason:"root steering range is not a signed local rotation; declare first with explicit axis/frame".into()};
                }
            }
            Self::resolve_bends(&mut rows,&bones,&joints,&l);
            limbs.insert(key.clone(),l);
        }
        // Preserve the reach reader's previous axial support projection
        // precedence until every consumer has been migrated.
        if asset.layout.spine.is_some()&&!asset.layout.limbs.is_empty() {
            for chain in asset.layout.skeleton.support_chains(){
                let bones=chain.iter().map(|j|asset.bone_index[&j.name]).collect::<Vec<_>>();
                let joints=bones.iter().map(|&i|asset.bones[i].rest).collect::<Vec<_>>();
                let l=support_limits(&chain,&joints);
                Self::resolve_bends(&mut rows,&bones,&joints,&l);
            }
        }
        for p in &asset.layout.parts {
            if let Some(a)=&p.anim{
                let path=format!("/parts/{}/anim",gb_core::diagnostic::pointer(&p.uid));
                if let Some(&i)=asset.bone_index.get(&p.bone){
                    if let Some(axis)=j::v3k(&a["slide"],"axis"){
                        let frame=part_frame(a);
                        let range=joint_intent::range(&a["slide"]["range"],&p.uid,&format!("{path}/slide/range"))?;
                        ensure!(len(axis)>1e-9,"{path}/slide/axis: nonzero direction required");
                        rows[i].linear_slide=Some(LinearSlide{frame,axis_rest_world:norm(apply_frame(frame,axis)),range,source:format!("{path}/slide")});
                    }
                }
                Self::part_actuators(asset,&mut rows,a,&p.bone,&path);
            }
        }
        for (_,l) in &asset.layout.limbs{
            if let Some(a)=&l.tip_anim{
                let owner=l.tip_bone.as_deref().unwrap_or_else(||l.bones.last().map(String::as_str).unwrap_or(""));
                Self::part_actuators(asset,&mut rows,a,owner,&format!("/limbs/{}/tip",gb_core::diagnostic::pointer(&l.uid)));
            }
        }
        for glide in &asset.layout.glides{
            if let Some(&i)=asset.bone_index.get(&glide.carrier){rows[i].surface_glide=Some(SurfaceGlide{name:glide.name.clone(),host:glide.on.clone(),carrier:glide.carrier.clone(),range:glide.range});}
        }
        for area in &asset.layout.loose {
            let i=asset.bone_index[&area.bone];
            let p=rows[i].parent.context("loose carrier has no host")?;
            let host=rows[p].name.clone();
            rows[i].native_loose=Some(NativeLoose{name:area.name.clone(),host,carrier:area.bone.clone(),
                source:format!("/loose/{}/max",gb_core::diagnostic::pointer(&area.source_name)),max_skin:area.max,share:crate::loose::SHARE});
        }
        if let Some(raw)=recipe.get("rig").get("constraints"){
            let defs=raw.as_object().context("rig.constraints: expected a map of exact resolved bone names")?;
            for (name,value) in defs{
                let path=format!("/rig/constraints/{}",gb_core::diagnostic::pointer(name));
                let &i=asset.bone_index.get(name).ok_or_else(||Diagnostic::error("rig.unknownJoint",name,path.clone(),"unknown resolved bone",Some(json!(name)),json!({"enum":asset.bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))?;
                let d=joint_intent::read(value,name,&path,false)?;
                ensure!(d.rotation.is_some()||d.translation.is_some()||d.scale.is_some(),"{path}: empty declaration");
                ensure!(d.unresolved.is_empty(),"{path}: missing explicit {}",d.unresolved.join(", "));
                rows[i].intent.apply(&d,IDENTITY_FRAME,&path,None)?;
            }
        }
        // A group is only shorthand for exact-name declarations. Never
        // infer a chain or choose its axes from anatomy or a joint name.
        if let Some(raw)=recipe.get("rig").get("constraintGroups"){
            let groups=raw.as_array().context("/rig/constraintGroups: expected an array of groups")?;
            for (g,group) in groups.iter().enumerate(){
                let path=format!("/rig/constraintGroups/{g}");
                let object=group.as_object().with_context(||format!("{path}: expected an object"))?;
                for key in object.keys(){
                    ensure!(GROUP_FIELDS.iter().any(|f| f.key == key.as_str()),"{path}/{}: unknown field; use joints and constraint",gb_core::diagnostic::pointer(key));
                }
                let joints=group["joints"].as_array().with_context(||format!("{path}/joints: expected an array of exact resolved bone names"))?;
                ensure!(!joints.is_empty(),"{path}/joints: name at least one actual joint");
                let mut seen=std::collections::BTreeSet::new();
                for (k,joint) in joints.iter().enumerate(){
                    let member=format!("{path}/joints/{k}");
                    let name=joint.as_str().with_context(||format!("{member}: expected an exact resolved bone name"))?;
                    use gb_core::diagnostic::Diagnostic;
                    ensure!(seen.insert(name),Diagnostic::error("rig.duplicateGroupJoint",name,&member,"joint occurs more than once in group",Some(joint.clone()),serde_json::json!({"uniqueItems":true})));
                    let &i=asset.bone_index.get(name).ok_or_else(||Diagnostic::error("rig.unknownBone",name,&member,"unknown resolved bone",Some(joint.clone()),serde_json::json!({"enum":asset.bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))?;
                    let source=format!("{path}/constraint");
                    let d=joint_intent::read(&group["constraint"],name,&source,false)?;
                    ensure!(d.rotation.is_some()||d.translation.is_some()||d.scale.is_some(),Diagnostic::error("rig.emptyGroupConstraint",name,&source,"constraint has no channel declaration",Some(group["constraint"].clone()),serde_json::json!({"anyOf":[{"required":["type"]},{"required":["translation"]},{"required":["scale"]}]})));
                    ensure!(d.unresolved.is_empty(),Diagnostic::error("rig.incompleteGroupConstraint",name,&source,"constraint is missing explicit fields",Some(group["constraint"].clone()),serde_json::json!({"required":d.unresolved})));
                    let existing=&rows[i].intent;
                    let conflicts=(d.rotation.is_some()&&!matches!(existing.rotation,RotationIntent::Undeclared))||
                        (d.translation.is_some()&&existing.translation.source.is_some())||
                        (d.scale.is_some()&&existing.scale.source.is_some());
                    ensure!(!conflicts,Diagnostic::error("rig.conflictingGroupConstraint",name,&member,"more than one declaration for the same joint channel",Some(group["constraint"].clone()),serde_json::json!({"maxDeclarationsPerChannel":1})));
                    rows[i].intent.apply(&d,IDENTITY_FRAME,&source,None)
                        .with_context(||format!("{member}: joint {name}, constraint at {source}"))?;
                }
            }
        }
        for row in &rows{
            if let Some(loose)=&row.native_loose{
                ensure!(row.intent.translation.source.is_none()&&matches!(row.intent.rotation,RotationIntent::Undeclared)
                    &&row.intent.scale.source.is_none()&&row.linear_slide.is_none()&&row.surface_glide.is_none(),
                    "{}: native loose area {} determines radial skin displacement; no competing joint TRS declarations",row.name,loose.name);
            }
            if let Some(slide)=&row.linear_slide{
                ensure!(row.intent.translation.source.is_none(),
                    Diagnostic::error("rig.conflictingSlide",&row.name,row.intent.translation.source.as_deref().unwrap_or(&slide.source),"direct translation conflicts with native slide",Some(json!(row.intent.translation)),json!({"description":"one displacement declaration per joint","existing":slide})));
            }
            if let Some(glide)=&row.surface_glide{
                ensure!(row.intent.translation.source.is_none()&&matches!(row.intent.rotation,RotationIntent::Undeclared),
                    Diagnostic::error("rig.conflictingGlide",&row.name,format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name)),"surface glide and direct carrier intent conflict",Some(json!(row.intent)),json!({"description":"one displacement and rotation authority per joint","existing":glide})));
            }
        }
        Ok(Self{rows,limbs})
    }
    /// Change coordinate representation for a procedural canonical heading.
    /// The original actual table remains authoritative. In particular a
    /// translation box keeps its declared axes; it does not become a new
    /// larger axis-aligned box. Arbitrary anisotropic scale has no equivalent
    /// rotated local-TRS representation.
    pub fn turned_yaw(&self,yaw:f64)->Result<Self>{
        ensure!(self.rows.iter().all(|r|r.intent.scale.range==[[1.;2];3]),
            "canonical heading cannot turn a declared nonidentity local scale range; author direct motion in the original frame");
        let(s,c)=yaw.sin_cos();
        let turn=|v:V3|[c*v[0]+s*v[2],v[1],-s*v[0]+c*v[2]];
        let limit=|l:&mut Limit|match l{Limit::Hinge{axis,..}|Limit::Swing{axis,..}=>*axis=turn(*axis),_=>{}};
        let mut out=self.clone();
        for row in &mut out.rows{
            if let Some(l)=&mut row.explicit{limit(l);}
            if let Some(l)=&mut row.generated_bend{limit(l);}
            if let RotationIntent::Declared{limit:l,reference_frame,..}=&mut row.intent.rotation{
                limit(l);if let Some(f)=reference_frame{*f=f.map(turn);}
            }
            row.intent.translation.frame_rest_world=row.intent.translation.frame_rest_world.map(turn);
            if let Some(s)=&mut row.linear_slide{s.frame=s.frame.map(turn);s.axis_rest_world=turn(s.axis_rest_world);}
            for h in &mut row.part_hinges{h.frame=h.frame.map(turn);h.axis_rest_world=turn(h.axis_rest_world);}
        }
        for l in out.limbs.values_mut(){for axis in l.hinges.iter_mut().flatten(){*axis=turn(*axis);}}
        Ok(out)
    }
    fn part_actuators(asset:&Asset,rows:&mut[JointRow],a:&Value,owner:&str,path:&str){
        let frame=part_frame(a);
        for (k,h) in j::arr(a,"hinges").iter().enumerate(){
            if let Some(&i)=j::s(h,"bone").and_then(|n|asset.bone_index.get(n)){
                let axis=j::v3k(h,"axis").unwrap_or([1.,0.,0.]);
                rows[i].part_hinges.push(PartActuator{owner:owner.into(),frame,axis_rest_world:norm(axial_frame(frame,axis)),amplitude_degrees:j::f(h,"angle",0.),role:j::s(h,"role").unwrap_or("jaw").into(),source:format!("{path}/hinges/{k}")});
            }
        }
    }
    fn resolve_bends(rows:&mut[JointRow],bones:&[usize],joints:&[V3],limits:&LimbLimits){
        let refs=bend_references(joints,&limits.joint_limits,&limits.joint_any,&limits.joint_axes,&limits.hinges);
        for k in 1..joints.len().saturating_sub(1){
            let Some(Some((low,high)))=limits.joint_limits.get(k-1).copied() else{continue};
            let row=&mut rows[bones[k]];
            row.declared_bend=Some([low,high]);
            row.bend_neighbors=Some([bones[k-1],bones[k+1]]);
            let Some(Some(axis))=refs.get(k-1).copied() else{continue};
            let rest=bend_about(axis,sub(joints[k],joints[k-1]),sub(joints[k+1],joints[k]));
            row.generated_bend=Some(Limit::Hinge{axis,min:low.to_radians()-rest,max:high.to_radians()-rest,reference:rest});
        }
    }
}
impl JointRow {
    /// Reach's historical generated-over-explicit precedence; stage 2
    /// replaces divergent effective policies after the table migration.
    pub fn reach_limit(&self,axial:bool)->(Limit,&'static str){
        if let Some(l)=self.generated_bend.as_ref().filter(|_|axial){(l.clone(),"bendLimits")}
        else if let Some(l)=&self.explicit{(l.clone(),"constraint")}
        else{(Limit::Free,"none")}
    }
}

impl Limit {
    /// Signed degrees beyond each bound, vertex of the same rotational
    /// constraint surface used by project. Nonpositive means within bounds.
    /// For hinges the third value is off-axis angular residual.
    pub fn excess_components(&self,q:Quat)->Vec<f64>{
        let q=quat_normalize(q);
        let size=|q:Quat|(2.*len([q[0],q[1],q[2]]).atan2(q[3].abs())).to_degrees();
        match self{
            Limit::Free=>vec![],
            Limit::Fixed|Limit::Zero=>vec![size(q)],
            Limit::Hinge{axis,min,max,..}=>{
                let t=hinge_angle(q,*axis,*min,*max,None);
                let off=size(quat_mul(q,quat_axis_angle(*axis,-t)));
                vec![(min-t).to_degrees(),(t-max).to_degrees(),off]
            }
            Limit::Swing{axis,cone,twist}=>{
                let(swing,t)=swing_twist(q,*axis,*twist,None);
                vec![(twist[0]-t).to_degrees(),(t-twist[1]).to_degrees(),size(swing)-cone.to_degrees()]
            }
        }
    }
    pub fn past(&self,q:Quat)->f64{
        self.excess_components(q).into_iter().reduce(f64::max).unwrap_or(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolved_projection_and_excess_share_rest_relative_limits() {
        let axis=[1.,0.,0.];
        let h=Limit::Hinge{axis,min:-0.2,max:0.4,reference:0.6};
        let q=quat_axis_angle(axis,0.7);
        let (p,t,active)=project(&h,q,0.7);
        assert_eq!(active,["max"]);
        assert!((t-0.4).abs()<1e-12);
        assert!((h.past(q)-0.3_f64.to_degrees()).abs()<1e-9);
        assert!(h.past(p)<1e-7);
        let swing=Limit::Swing{axis,cone:0.25,twist:[-0.2,0.2]};
        let q=quat_mul(quat_axis_angle([0.,1.,0.],0.5),quat_axis_angle(axis,0.4));
        let (p,_,active)=project(&swing,q,0.);
        assert!(active.contains(&"cone")&&active.contains(&"twistMax"));
        assert!(swing.past(p)<1e-7);
    }
    #[test]
    fn equivalent_half_turn_uses_the_declared_sign_and_ambiguous_swing_keeps_allowed_twist(){
        let axis=[1.,0.,0.];
        let q=quat_axis_angle(axis,PI);
        for (min,max) in [(0.,PI),(-PI,0.)]{
            let l=Limit::Hinge{axis,min,max,reference:0.};
            for q in [q,q.map(|x|-x)]{
                let h=hinge_angle(q,axis,min,max,None);
                assert!(h>=min-1e-12&&h<=max+1e-12);
                assert!(l.past(q)<1e-7);
                let (p,_,_)=project(&l,q,h);
                assert!(quat_angle(quat_mul(p,quat_conj(q)))<1e-7);
            }
        }
        let l=Limit::Swing{axis,cone:PI,twist:[0.3,0.9]};
        let q=quat_axis_angle([0.,1.,0.],PI);
        let (p,_,_)=project(&l,q,0.);
        assert!(l.past(q)<1e-7&&l.past(p)<1e-7);
        assert!(quat_angle(quat_mul(p,quat_conj(q)))<1e-7);
    }
    #[test]
    fn declared_bounds_keep_original_indices_and_explicit_axis_on_straight_chain() {
        let limb=serde_json::json!({"bendLimits":[null,[-12,35],null,[3,9]]});
        assert_eq!(explicit_bends(&limb).collect::<Vec<_>>(),vec![(1,(-12.,35.)),(3,(3.,9.))]);
        let jj=[[0.,0.,0.],[0.,1.,0.],[0.,2.,0.]];
        let ranges=[Some((-20.,35.))];
        let axis=[1.,0.,0.];
        assert_eq!(bend_references(&jj,&ranges,&[false],&[],&[Some(axis)]),vec![Some(axis)]);
        assert_eq!(bend_references(&jj,&ranges,&[false],&[],&[]),vec![None]);
    }
}

use gb_core::field_fact::{FieldFact,FieldGroup};
const CONSTRAINTS: &[FieldFact] = &[FieldFact::new("NAME","Exact resolved bone name; flat explicit declaration in recipe-world rest frame; incomplete, empty or conflicting authority rejected.")];
const GROUP_FIELDS: &[FieldFact] = &[
    FieldFact::new("joints","Nonempty array of unique exact resolved bone names; unknown names rejected."),
    FieldFact::new("constraint","Complete nonempty flat joint declaration, applied separately in recipe-world rest frame; duplicate authority rejected."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> { vec![
    FieldGroup::new("rig.constraints",CONSTRAINTS),FieldGroup::new("rig.constraintGroups",GROUP_FIELDS).rows(),
] }
