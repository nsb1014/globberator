//! One-way Kelvin–Voigt timing of a prescribed-pressure soft patch.
//!
//! The geometric dent is a unilateral stop, NOT the force-driven target. When
//! pressed, the free inward response is toward the local pressure/compliance
//! allowance. When deeper than the contact needs, the skin is unloaded and
//! recovers until it reaches the stop. Pressure is prescribed, not measured;
//! the pressing bone is kinematic and residual penetration is still possible.
use super::Row;
use rayon::prelude::*;
use serde_json::{json, Value};

const RATE: f64 = 480.0;
const MAX_STEPS: usize = 128;

/// Exact weights of the initial state and the endpoints of a linear load.
/// Positive weights avoid cancellation at small dt/tau.
fn weights(dt: f64, tau: f64) -> [f64; 3] {
    if dt <= 0.0 { return [1.0, 0.0, 0.0]; }
    let x = dt / tau;
    let m = -(-x).exp_m1();
    let end = if x < 1e-4 {
        x * (0.5 + x * (-1.0 / 6.0 + x * (1.0 / 24.0 - x / 120.0)))
    } else { 1.0 - m / x };
    [(-x).exp(), (m - end).max(0.0), end.max(0.0)]
}
#[derive(Clone, Copy, Default)]
struct Peak { value: f64, time: f64 }
impl Peak {
    fn see(&mut self, value: f64, time: f64) {
        if value > self.value { *self = Self { value, time }; }
    }
    fn report(&self) -> Value { json!({"byUnits": self.value, "time": self.time}) }
}

#[derive(Clone, Copy)]
struct Knot { stop: f64, cap: f64 }
struct Interval { from: Knot, to: Knot, time: f64, h: f64, steps: usize, loss: f64, loaded: [f64; 2] }

impl Interval {
    fn new(from: Knot, to: Knot, time: f64, dt: f64, tau: f64, rate: f64) -> Self {
        // A constant stop and constant load have an exact projected solution.
        // On moving contact use bounded subdivisions in seconds, not a number
        // of relaxation iterations tied to FPS or mesh resolution.
        let moving = from.stop != to.stop || from.cap != to.cap;
        let steps = if moving { ((dt * rate - 1e-4).ceil() as usize).clamp(1, MAX_STEPS) } else { 1 };
        let h = dt / steps as f64;
        let [_, w0, w1] = weights(h, tau);
        Self { from, to, time, h, steps, loss: -(-h / tau).exp_m1(), loaded: [w0, w1] }
    }
    fn moving(&self) -> bool { self.from.stop != self.to.stop || self.from.cap != self.to.cap }
    fn advance(&self, state: &mut State) {
        let lerp = |a: f64, b: f64, t: f64| a + (b-a)*t;
        let n = self.steps as f64;
        for k in 0..self.steps {
            let a = k as f64 / n;
            let b = (k+1) as f64 / n;
            let (cap0, cap1) = (lerp(self.from.cap,self.to.cap,a),lerp(self.from.cap,self.to.cap,b));
            let stop = lerp(self.from.stop,self.to.stop,b).min(cap1);
            let q = state.q;
            // Two unconstrained solutions with the same initial state: free
            // recovery toward zero, and loading toward the pressure allowance.
            // For a fixed stop/cap this projection is exact, including if the
            // old skin is deeper than the stop. For a moving stop we project
            // each substep and report the step size, rather than claim exact
            // continuous contact mechanics.
            let unload = -self.loss * q;
            let load = unload + self.loaded[0]*cap0 + self.loaded[1]*cap1;
            let wanted = stop - q;
            let mut delta = wanted.clamp(unload,load);
            if wanted >= unload && wanted <= load { state.free = false; }
            let safe = delta.min(cap1-q).max(-q);
            if safe != delta { state.free=false; }
            state.projected.see((delta-safe).abs(), self.time + self.h*(k+1) as f64);
            delta=safe;
            // Accumulate the physical increment separately, since at extremely
            // long retardation times it can round away when added to q.
            let y = delta-state.compensation;
            let sum = state.change+y;
            state.compensation=(sum-state.change)-y;
            state.change=sum;
            state.q=(q+delta).clamp(0.0,cap1);
        }
    }
}

struct State { q: f64, change: f64, compensation: f64, free: bool, projected: Peak }
impl State {
    fn new(q: f64) -> Self { Self { q, change:0.0, compensation:0.0, free:true, projected:Peak::default() } }
}

/// Monotone contractive period map. Each projected substep has slope either
/// exp(-h/tau) or zero. Shoot with its piecewise derivative, but alternate with
/// bracket bisection; even at very long tau, the compensated change and expm1
/// preserve the diagnostic for a period that is tiny relative to its time
/// constant. With 72 passes at least 36 bisections bound the root tightly.
fn periodic(intervals: &[Interval], cap0: f64, whole: f64, tau: f64) -> (f64, usize, f64) {
    if cap0 <= 0.0 { return (0.0,0,0.0); }
    let loss = -(-whole/tau).exp_m1();
    let tol = 1e-12 + 1e-10*cap0;
    let (mut lo,mut hi)=(0.0,cap0);
    let mut q=0.5*cap0;
    for i in 0..72 {
        let mut s=State::new(q);
        for f in intervals { f.advance(&mut s); }
        let r=s.change;
        let bound=if loss>0.0 { (r.abs()/loss).min(hi-lo) } else { hi-lo };
        if r==0.0 || bound<=tol { return (q,i+1,if r==0.0 {0.0} else {bound}); }
        if r>0.0 {lo=q} else {hi=q}
        if hi-lo<=tol { return ((lo+hi)*0.5,i+1,hi-lo); }
        let candidate=q+r/if s.free {loss} else {1.0};
        q=if i%2==0 && candidate>lo && candidate<hi && candidate.is_finite() {candidate} else {(lo+hi)*0.5};
    }
    ((lo+hi)*0.5,72,hi-lo)
}

#[derive(Default)]
struct Stats {
    lag:Peak, retained:Peak, projected:Peak,
    start:f64, end:f64, target_end:f64, seam:f64, residual:f64,
    bound:f64, iterations:usize, max_step:f64,
}

fn target(row:&Row,v:u32)->f64 { row.binary_search_by_key(&v,|x|x.0).ok().map_or(0.0,|i|row[i].1 as f64) }

/// Work only over the existing active local contact patch. Per-key geometric
/// limits are sparse differences from the first key, so a loop does not redo
/// prior-area morph queries for each shoot. Solve one independent scalar per
/// active vertex, keeping sparse output and O(clip keys) working memory per
/// worker, never a dense full-body simulation history.
pub(super) fn respond(
    stops:&[Row],times:&[f32],count:usize,looped:bool,tau:f64,small:f64,cap:impl Fn(usize)->Vec<f64>,
)->(Vec<Row>,Value) { respond_at_rate(stops,times,count,looped,tau,small,cap,RATE) }

fn respond_at_rate(
    stops:&[Row],times:&[f32],count:usize,looped:bool,tau:f64,small:f64,
    cap:impl Fn(usize)->Vec<f64>,rate:f64,
)->(Vec<Row>,Value) {
    let n=stops.len();
    let cap0=cap(0);
    let limits:Vec<Vec<(u32,f64)>>=(0..n).map(|i| if i==0 {vec![]} else {
        cap(i).into_iter().enumerate().filter(|(v,c)|*c!=cap0[*v]).map(|(v,c)|(v as u32,c)).collect()
    }).collect();
    let mut active=vec![false;count];
    for (v,x) in stops.iter().flatten() { if *x>0.0 { active[*v as usize]=true; } }
    let points:Vec<u32>=active.iter().enumerate().filter(|(_,a)|**a).map(|(i,_)|i as u32).collect();
    let whole=times[if looped {n} else {n-1}] as f64-times[0] as f64;
    let results:Vec<_>=points.par_iter().map(|&v| {
        let knots:Vec<Knot>=(0..n).map(|i| {
            let c=limits[i].binary_search_by_key(&v,|x|x.0).ok().map_or(cap0[v as usize],|k|limits[i][k].1);
            Knot {stop:target(&stops[i],v).min(c),cap:c}
        }).collect();
        let intervals:Vec<_>=(0..if looped {n}else{n-1}).map(|i|Interval::new(
            knots[i],knots[(i+1)%n],times[i] as f64,times[i+1] as f64-times[i] as f64,tau,rate
        )).collect();
        let (initial,iterations,bound)=if looped {periodic(&intervals,knots[0].cap,whole,tau)}else{(0.0,0,0.0)};
        let mut state=State::new(initial);
        let mut stats=Stats {start:initial,bound,iterations,..Default::default()};
        let mut rows=vec![];
        for i in 0..n {
            stats.lag.see(knots[i].stop-state.q,times[i] as f64);
            stats.retained.see(state.q-knots[i].stop,times[i] as f64);
            if state.q>small { rows.push((i,state.q as f32)); }
            if let Some(f)=intervals.get(i) {
                if f.moving() {stats.max_step=stats.max_step.max(f.h);}
                f.advance(&mut state);
            }
        }
        stats.end=state.q;
        stats.target_end=knots[if looped {0}else{n-1}].stop;
        stats.projected=state.projected;
        if looped {stats.seam=(state.q-initial).abs();stats.residual=state.change.abs();}
        (v,rows,stats)
    }).collect();
    let mut rows=vec![Row::new();n];
    let mut out=Stats::default();
    for (v,by,s) in results {
        for (i,q) in by {rows[i].push((v,q));}
        out.lag.see(s.lag.value,s.lag.time);out.retained.see(s.retained.value,s.retained.time);
        out.projected.see(s.projected.value,s.projected.time);
        out.start=out.start.max(s.start);out.end=out.end.max(s.end);out.target_end=out.target_end.max(s.target_end);
        out.seam=out.seam.max(s.seam);out.residual=out.residual.max(s.residual);
        out.bound=out.bound.max(s.bound);out.iterations=out.iterations.max(s.iterations);out.max_step=out.max_step.max(s.max_step);
    }
    let mut report=json!({"targetSampling":"pressure-driven free response; linear contact stop and safe cap at clip keys",
        "initial":if looped{"periodic"}else{"unloaded"},"retardationSeconds":tau,
        "maxMovingStepSeconds":out.max_step,"startUnits":out.start,"endUnits":out.end,"targetEndUnits":out.target_end,
        "lag":out.lag.report(),"retained":out.retained.report(),"projected":out.projected.report()});
    if looped {
        report["stateSeamMaxUnits"]=json!(out.seam);
        report["periodicResidualUnits"]=json!(out.residual);
        report["periodicBoundUnits"]=json!(out.bound);
        report["periodicPassesMax"]=json!(out.iterations);
    }
    (rows,report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a:f64,b:f64,tol:f64){assert!((a-b).abs()<tol,"{a} vs {b}, tolerance {tol}");}
    fn row(d:f64)->Row { if d>0.0 {vec![(0,d as f32)]}else{vec![]} }
    fn at(rows:&[Row],i:usize)->f64 {rows[i].first().map_or(0.0,|x|x.1 as f64)}

    #[test]
    fn linear_load_and_unload_match_the_kelvin_voigt_solution() {
        let [a,w0,w1]=weights(0.2,0.2);
        close((w0+w1)*0.04,0.04*(1.0-(-1.0f64).exp()),1e-12);
        close(a*0.04,0.04*(-1.0f64).exp(),1e-12);
        close(w1*0.04,0.04*(-1.0f64).exp(),1e-12);
        // Same prescribed pressure: shallow and deep fixed stops follow the
        // same free response until the shallow one is filled.
        for rate in [10,30,60,120,480] {
            let times:Vec<f32>=(0..=rate).map(|i|i as f32/rate as f32).collect();
            for stop in [0.0178,0.04] {
                let targets=vec![row(stop);times.len()];
                let (out,_)=respond(&targets,&times,1,false,0.2,0.0,|_|vec![0.04]);
                for (i,&t) in times.iter().enumerate() {
                    close(at(&out,i),stop.min(0.04*(1.0-(-(t as f64)/0.2).exp())),1e-8);
                }
            }
        }
    }
    #[test]
    fn moving_stop_converges_and_previously_deeper_skin_recovers() {
        let times=[0.0f32,0.013,0.041,0.09,0.15,0.233,0.31,0.39,0.47,0.55,0.63,0.71,0.79,0.87,0.95,1.03,1.11,1.19,1.27,1.35,1.43,1.51,1.59];
        let targets:Vec<_>=times.iter().map(|&t| {
            let t=t as f64;
            row((0.2*t).min(0.04).min((0.04-0.1*(t-0.9).max(0.0)).max(0.0)))
        }).collect();
        let (a,_)=respond_at_rate(&targets,&times,1,false,0.2,0.0,|_|vec![0.04],480.0);
        let (b,_)=respond_at_rate(&targets,&times,1,false,0.2,0.0,|_|vec![0.04],960.0);
        for i in 0..times.len(){close(at(&a,i),at(&b,i),0.0002);}
        assert!(at(&a,17)>0.011 && at(&a,17)<at(&a,14));
        assert!(at(&a,22)>0.0 && at(&a,22)<at(&a,17));
    }
    #[test]
    fn periodic_state_closes_even_when_material_time_exceeds_the_clip() {
        let t=[0.0,0.2,0.5,0.8,1.0];
        let target=[row(0.0),row(0.04),row(0.04),row(0.0)];
        for tau in [1e-24,0.1,20.0,1e16] {
            let (out,info)=respond(&target,&t,1,true,tau,0.0,|i|vec![if i==3{0.013}else{0.04}]);
            assert!(out.iter().flatten().all(|q|q.1.is_finite()&&q.1>=0.0&&q.1<=0.040001));
            assert!(at(&out,3)<=0.013001);
            assert!(info["stateSeamMaxUnits"].as_f64().unwrap()<1e-8,"{tau}: {info}");
            assert!(info["periodicBoundUnits"].as_f64().unwrap()<1e-8,"{tau}: {info}");
        }
        // At a constant shallow stop, even an extremely long time constant
        // has a repeating state at that stop, not an arbitrarily unloaded loop.
        let constant=vec![row(0.0178);4];
        let (out,info)=respond(&constant,&t,1,true,1e16,0.0,|_|vec![0.04]);
        close(at(&out,0),0.0178,1e-8);
        assert!(info["periodicBoundUnits"].as_f64().unwrap()<1e-8,"{info}");
    }
    #[test]
    fn zero_load_and_one_shot_recovery_are_causal() {
        let times=[0.0,0.1,0.2,0.4,0.6,0.8,1.0];
        let targets=[row(0.0),row(0.0),row(0.04),row(0.04),row(0.0),row(0.0),row(0.0)];
        let (out,info)=respond(&targets,&times,1,false,0.2,0.0,|_|vec![0.04]);
        assert_eq!(at(&out,0),0.0);assert_eq!(at(&out,1),0.0);
        assert!(at(&out,2)>0.0&&at(&out,2)<0.02);
        assert!(at(&out,4)>0.0&&at(&out,4)>at(&out,5));
        close(at(&out,5),at(&out,4)*(-1.0f64).exp(),1e-8);
        assert!(info["endUnits"].as_f64().unwrap()>0.0&&info["targetEndUnits"]==0.0);
        let (zero,_)=respond(&targets,&times,1,false,0.2,0.0,|_|vec![0.0]);
        assert!(zero.iter().all(Vec::is_empty));
    }
}
