//! Shared resolved joint angular limits, in rest-world axes, radians from bind.
//! Geometry/authoring provenance is kept distinct from the effective rotation
//! constraint. The initial extraction retains existing consumer policies;
//! missing declarations will become zero-range in the explicit intent stage.
use anyhow::Result;
use gb_core::{json as j, math::*};
use serde_json::Value;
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
#[derive(Clone, Debug)]
pub enum Limit {
    Free,
    Fixed,
    Hinge { axis: V3, min: f64, max: f64, reference: f64 },
    Swing { axis: V3, cone: f64, twist: [f64; 2] },
}

pub fn angle_wrap(a: f64) -> f64 { let mut a = a % (2.0 * PI); if a > PI { a -= 2.0 * PI; } if a <= -PI { a += 2.0 * PI; } a }

/// Split `q` into a swing and a twist about unit `d` (q = swing * twist).
fn swing_twist(q: Quat, d: V3) -> (Quat, f64) {
    let v = [q[0], q[1], q[2]];
    let p = scale(d, dot(v, d));
    let tw = [p[0], p[1], p[2], q[3]];
    let n = (tw.iter().map(|x| x * x).sum::<f64>()).sqrt();
    let twist = if n < 1e-12 { ID } else { tw.map(|x| x / n) };
    let angle = angle_wrap(2.0 * dot([twist[0], twist[1], twist[2]], d).atan2(twist[3]));
    (quat_normalize(quat_mul(q, quat_conj(twist))), angle)
}

pub fn quat_angle(q: Quat) -> f64 { 2.0 * q[3].abs().min(1.0).acos() }

/// Project a parent-relative rotation onto a limit. Returns the rotation,
/// the hinge angle where one applies, and the bounds it now sits on.
pub fn project(limit: &Limit, q: Quat, hinge: f64) -> (Quat, f64, Vec<&'static str>) {
    let mut active = vec![];
    match limit {
        Limit::Free => (q, hinge, active),
        Limit::Fixed => (ID, 0.0, vec!["fixed"]),
        Limit::Hinge { axis, min, max, .. } => {
            let t = hinge.clamp(*min, *max);
            if t <= *min + 1e-9 { active.push("min"); }
            if t >= *max - 1e-9 { active.push("max"); }
            (quat_axis_angle(*axis, t), t, active)
        }
        Limit::Swing { axis, cone, twist } => {
            let (swing, tw) = swing_twist(q, *axis);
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
    let fm=gb_parts::articulation::read(limb,e.bones.len().saturating_sub(1))?.unwrap_or(Value::Null);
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
    Ok(LimbLimits{joint_limits,joint_any,joint_axes,hinges,root_range,normalized:fm})
}

/// Existing support chain geometric ranges; carry authored axes and signed
/// reference as before, but derive them here rather than inside the animator.
pub fn support_limits(chain:&[&Joint],joints:&[V3])->LimbLimits{
    let inner=joints.len().saturating_sub(2);
    let mut joint_limits: Vec<Option<(f64, f64)>> = vec![None; inner];
    let mut joint_axes: Vec<Option<V3>> = vec![None; inner];
    for k in 1..=inner {
        let Some(Constraint::Hinge { axis, min, max, reference }) = &chain[k].constraint else { continue };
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

    LimbLimits{joint_any:vec![false;joint_limits.len()],joint_limits,joint_axes,hinges:vec![],root_range:None,normalized:Value::Null}
}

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
    pub part_hinges:Vec<Value>,
    pub slide_range:Option<[[f64;2];2]>,
}
#[derive(Clone,Debug)]
pub struct JointTable {
    pub rows:Vec<JointRow>,
    pub limbs:BTreeMap<String,LimbLimits>,
}
impl JointTable {
    /// Resolve against the supplied actual layout and bone positions, after
    /// mesh-centred pivots and any cage assembly. No mesh build or motion bake.
    pub fn new(asset:&Asset)->Result<Self>{
        let mut rows:Vec<_>=asset.bones.iter().map(|b|JointRow{
            name:b.name.clone(),parent:b.parent,explicit:None,generated_bend:None,
            declared_bend:None,bend_neighbors:None,root_range:None,part_hinges:vec![],slide_range:None,
        }).collect();
        for jt in &asset.layout.skeleton.joints {
            let Some(c)=&jt.constraint else{continue};
            let Some(&i)=asset.bone_index.get(&jt.name) else{continue};
            let world=|a:V3|norm(add(add(scale(jt.axes[0],a[0]),scale(jt.axes[1],a[1])),scale(jt.axes[2],a[2])));
            rows[i].explicit=Some(match c{
                Constraint::Fixed=>Limit::Fixed,
                Constraint::Hinge{axis,min,max,reference}=>Limit::Hinge{
                    axis:world(*axis),min:(min-reference).to_radians(),max:(max-reference).to_radians(),reference:reference.to_radians()},
                Constraint::Swing{axis,cone,twist}=>Limit::Swing{
                    axis:world(*axis),cone:cone.to_radians(),twist:twist.map(f64::to_radians)},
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
            if let Some(&root)=bones.first(){rows[root].root_range=l.root_range;}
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
        for a in asset.layout.parts.iter().filter_map(|p|p.anim.as_ref())
            .chain(asset.layout.limbs.iter().filter_map(|(_,l)|l.tip_anim.as_ref())) {
            for h in j::arr(a,"hinges"){
                if let Some(i)=j::s(h,"bone").and_then(|n|asset.bone_index.get(n)){
                    rows[*i].part_hinges.push(h.clone());
                }
            }
        }
        for glide in &asset.layout.glides{
            if let Some(&i)=asset.bone_index.get(&glide.carrier){rows[i].slide_range=Some(glide.range);}
        }
        Ok(Self{rows,limbs})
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
    /// Angular excess in degrees, retaining the existing recorder convention.
    /// The closed interval chart is [-180,180); projection may receive an
    /// explicitly unwrapped hinge coordinate from a trajectory solver.
    pub fn past(&self,q:Quat)->f64{
        let size=|q:Quat|quat_angle(q).to_degrees();
        let split=|a:V3|{
            let about=(2.*dot([q[0],q[1],q[2]],a).atan2(q[3]).to_degrees()+180.).rem_euclid(360.)-180.;
            (about,size(quat_mul(q,quat_axis_angle(a,-about.to_radians()))))
        };
        match self{
            Limit::Free=>0.,
            Limit::Fixed=>size(q),
            Limit::Hinge{axis,min,max,..}=>{let(t,off)=split(*axis);(min.to_degrees()-t).max(t-max.to_degrees()).max(off)}
            Limit::Swing{axis,cone,twist}=>{let(t,off)=split(*axis);(twist[0].to_degrees()-t).max(t-twist[1].to_degrees()).max(off-cone.to_degrees())}
        }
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
