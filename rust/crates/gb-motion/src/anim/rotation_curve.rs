//! Continuous authored orientations, rather than continuously interpolated
//! Euler components. Each segment uses the logarithm of its shortest
//! relative unit quaternion as a local chart. Hermite tangents are shared
//! physical body angular velocities (half-angle radians per track time).
//! The right-Jacobian inverse converts the final physical tangent into the
//! segment's logarithm coordinates; without it noncommuting turns would
//! have different incoming/outgoing angular velocity at a key.
use super::m3::{euler, smooth};
use anyhow::{ensure, Result};
use gb_core::math::*;
use std::f64::consts::FRAC_PI_2;

fn qdot(a:Quat,b:Quat)->f64 { a.iter().zip(b).map(|(a,b)|a*b).sum() }

/// Unit quaternion log, choosing the shortest orientation difference.
fn log(q:Quat)->V3 {
    let q=if q[3]<0. {q.map(|v|-v)} else {q};
    let v=[q[0],q[1],q[2]];
    let n=len(v);
    if n<1e-12 {[0.;3]} else {scale(v,n.atan2(q[3])/n)}
}
fn exp(v:V3)->Quat {
    let a=len(v);
    if a==0. {QID} else {
        let s=a.sin()/a;
        [v[0]*s,v[1]*s,v[2]*s,a.cos()]
    }
}

/// Inverse SO(3) right Jacobian for rotation vector 2r; operates on
/// half-angle velocities. J_r maps chart derivatives to body velocities.
fn chart_end(r:V3, velocity:V3)->V3 {
    let a=len(r);
    let c=if a<1e-4 {1./3.+a*a/45.} else {(1.-a/a.tan())/(a*a)};
    add(add(velocity,cross(r,velocity)),scale(cross(r,cross(r,velocity)),c))
}

/// Nonuniform centred tangent, limited by the slower adjacent turn. A
/// held orientation or genuine reversal has no angular velocity at the key.
fn tangent(incoming:V3,outgoing:V3,h0:f64,h1:f64)->V3 {
    let (a,b)=(len(incoming),len(outgoing));
    if a<1e-12 || b<1e-12 {return [0.;3]}
    let v=scale(add(scale(incoming,h1),scale(outgoing,h0)),1./(h0+h1));
    if dot(v,incoming)<=0. || dot(v,outgoing)<=0. {return [0.;3]}
    let n=len(v);
    if n>0. {scale(v,(a.min(b)/n).min(1.))} else {[0.;3]}
}

pub(super) struct RotationKeys {
    times: Vec<f64>,
    quats: Vec<Quat>,
    chords: Vec<V3>,
}
impl RotationKeys {
    pub(super) fn new(keys:&[[f64;4]],source:&str) -> Result<Self> {
        let mut quats: Vec<Quat>=vec![];
        for key in keys {
            let [x,y,z]=[key[1],key[2],key[3]].map(f64::to_radians);
            let mut q=quat_normalize(euler(x,y,z).to_quat());
            if let Some(prev)=quats.last() {
                let d=qdot(*prev,q);
                ensure!(d.abs()>1e-9,gb_core::diagnostic::Diagnostic::error("motion.continuousHalfTurn","track",format!("{source}/keys/{}",quats.len()),"ambiguous continuous rotation key pair",Some(serde_json::json!({"previous":keys[quats.len()-1],"next":key,"absoluteDot":d.abs()})),serde_json::json!({"properties":{"absoluteDot":{"exclusiveMinimum":1e-9}}})));
                if d<0. {q=q.map(|v|-v);}
            }
            quats.push(q);
        }
        let chords=quats.windows(2).map(|w|log(quat_mul(quat_conj(w[0]),w[1]))).collect();
        Ok(Self {times:keys.iter().map(|k|k[0]).collect(),quats,chords})
    }

    pub(super) fn closed(&self)->bool {
        len(log(quat_mul(quat_conj(self.quats[0]),*self.quats.last().unwrap())))<1e-9
    }

    pub(super) fn curve(&self,seam:bool)->RotationCurve<'_> {
        let last=self.times.len()-1;
        let step=|i:usize|self.times[i+1]-self.times[i];
        let vel=|i:usize|scale(self.chords[i],1./step(i));
        let mut turns=vec![[0.;3];last+1];
        for i in 1..last {
            turns[i]=tangent(vel(i-1),vel(i),step(i-1),step(i));
        }
        if seam && last>0 {
            let v=tangent(vel(last-1),vel(0),step(last-1),step(0));
            turns[0]=v; turns[last]=v;
        }
        // The final chart-control point must stay in the principal log
        // ball (half-angle <= pi/2). Scale the shared physical tangent, once
        // per knot, if necessary; both adjacent derivatives remain equal.
        for i in 1..=last {
            let r=self.chords[i-1];
            let p=scale(chart_end(r,turns[i]),step(i-1)/3.);
            if len(sub(r,p))>FRAC_PI_2 {
                let pp=dot(p,p);
                let rp=dot(r,p);
                let room=(FRAC_PI_2*FRAC_PI_2-dot(r,r)).max(0.);
                let factor=((rp+(rp*rp+pp*room).sqrt())/pp).clamp(0.,1.);
                turns[i]=scale(turns[i],factor);
                if seam && i==last {turns[0]=turns[i];}
            }
        }
        let mut segments=Vec::with_capacity(last);
        let mut top_speed:f64=0.;
        for i in 0..last {
            let h=step(i);
            let r=self.chords[i];
            let a=scale(turns[i],h);
            let b=scale(chart_end(r,turns[i+1]),h);
            // Hermite chart is a cubic Bézier with these controls. The
            // derivative is a convex combination of the three consecutive
            // control differences times 3/h. J_r cannot increase its norm,
            // hence this bounds physical angular speed even off key.
            let controls=[[0.;3],scale(a,1./3.),sub(r,scale(b,1./3.)),r];
            for w in controls.windows(2) {top_speed=top_speed.max(6.*len(sub(w[1],w[0]))/h);}
            segments.push((a,b));
        }
        RotationCurve{keys:self,segments,top_speed}
    }
}

pub(super) struct RotationCurve<'a> {
    keys:&'a RotationKeys,
    segments:Vec<(V3,V3)>,
    top_speed:f64,
}
impl RotationCurve<'_> {
    /// Conservative guard against an additive continuous turn too fast for
    /// the baked linear quaternion sampler, even if endpoints look alike.
    pub(super) fn check_sampling(&self,step:f64,source:&str)->Result<()> {
        ensure!(self.top_speed*step < 179f64.to_radians(),
            gb_core::diagnostic::Diagnostic::error("motion.continuousSampling","track",source,"continuous rotation changes too far between baked samples",Some(serde_json::json!({"step":step,"angleDegrees":(self.top_speed*step).to_degrees()})),serde_json::json!({"properties":{"angleDegrees":{"exclusiveMaximum":179}}})));
        Ok(())
    }
    pub(super) fn sample(&self,t:f64)->Quat {
        let n=self.keys.times.len();
        if n==1 || t<=self.keys.times[0] {return self.keys.quats[0]}
        if t>=self.keys.times[n-1] {return self.keys.quats[n-1]}
        let i=self.keys.times.partition_point(|x|*x<=t)-1;
        let u=(t-self.keys.times[i])/(self.keys.times[i+1]-self.keys.times[i]);
        let (a,b)=self.segments[i];
        let p=add(scale(self.keys.chords[i],smooth(u)),sub(scale(a,u*(1.-u)*(1.-u)),scale(b,u*u*(1.-u))));
        quat_normalize(quat_mul(self.keys.quats[i],exp(p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chart_jacobian_matches_body_velocity_at_noncommuting_keys() {
        let keys=RotationKeys::new(&[[0.,0.,150.,0.],[0.27,20.,170.,12.],[0.83,45.,-165.,34.],[1.,50.,-145.,60.]],"/test").unwrap();
        let c=keys.curve(false);
        let dt=1e-6;
        for &t in &keys.times[1..keys.times.len()-1] {
            let q=c.sample(t);
            let a=scale(log(quat_mul(quat_conj(q),c.sample(t-dt))),-1./dt);
            let b=scale(log(quat_mul(quat_conj(q),c.sample(t+dt))),1./dt);
            assert!(len(a)>0.1 && len(sub(a,b))<1e-4,"{t}: {a:?} {b:?}");
        }
    }
}
