//! Quasi-static Kelvin–Voigt timing of a prescribed-pressure soft patch.
//!
//! The existing geometric solver gives a bounded *equilibrium dent* at each key.
//! A causal scalar response (tau * q' + q = target) approaches it. This is not a
//! stress measurement, inertial simulation, or a reaction force on the pressing part.
//! In particular, a slowly yielding patch may leave real residual penetration.
//! Integrate the piecewise-linear equilibrium target analytically, enforcing the
//! current geometric/material room at each key. No step-count-dependent stiffness.
use super::{full, thin, Row};
use serde_json::{json, Value};

/// Exact weights of the initial state and the two endpoints of a linear target
/// on one interval. Positive weights avoid cancellation near zero displacement.
fn weights(dt: f64, tau: f64) -> [f64; 3] {
    if dt <= 0.0 { return [1.0, 0.0, 0.0]; }
    let x = dt / tau;
    let m = -(-x).exp_m1();
    let end = if x < 1e-4 {
        // 1 - (1 - exp(-x)) / x, without subtracting nearly equal numbers.
        x * (0.5 + x * (-1.0 / 6.0 + x * (1.0 / 24.0 - x / 120.0)))
    } else { 1.0 - m / x };
    [(-x).exp(), (m - end).max(0.0), end.max(0.0)]
}

#[derive(Default)]
struct Peak { value: f64, time: f64 }
impl Peak {
    fn see(&mut self, value: f64, time: f64) {
        if value > self.value { self.value = value; self.time = time; }
    }
    fn report(&self) -> Value { json!({"byUnits": self.value, "time": self.time}) }
}

/// Resolve a periodic initial state, including clamping to any moving limit.
/// A single interval is min(a*q+b,L); compositions remain min(A*q+B,C).
/// The fixed point is min(B/(1-A), C), found without repeated warm-up cycles.
/// The last interval is the seam, and its destination is key zero.
fn periodic(
    targets: &[Row], times: &[f32], count: usize, tau: f64,
    cap: &impl Fn(usize) -> Vec<f64>,
) -> Vec<f64> {
    let n = targets.len();
    let (mut b, mut c) = (vec![0.0; count], vec![f64::INFINITY; count]);
    for i in 0..n {
        let j = (i + 1) % n;
        let [a, w0, w1] = weights(times[i + 1] as f64 - times[i] as f64, tau);
        let (from, to, lim) = (full(&targets[i], count), full(&targets[j], count), cap(j));
        for v in 0..count {
            let add = w0 * from[v] + w1 * to[v];
            b[v] = a * b[v] + add;
            // Multiplying an initially infinite ceiling by exactly zero is undefined.
            c[v] = ((if a == 0.0 { 0.0 } else { a * c[v] }) + add).min(lim[v]);
        }
    }
    let dissipated = (-(times[n] as f64 - times[0] as f64) / tau).exp_m1().abs();
    b.iter().zip(c).map(|(b, c)| if dissipated > 0.0 { (b / dissipated).min(c).max(0.0) } else { 0.0 }).collect()
}

/// Work over only the existing local patch. Target rows and exported rows are
/// sparse; the finite-dimensional state and the periodic composition use O(patch)
/// memory. No new contact scans or whole-body mesh time history are needed.
pub(super) fn respond(
    targets: &[Row], times: &[f32], count: usize, looped: bool,
    tau: f64, small: f64, cap: impl Fn(usize) -> Vec<f64>,
) -> (Vec<Row>, Value) {
    let n = targets.len();
    let mut now = if looped { periodic(targets, times, count, tau, &cap) } else { vec![0.0; count] };
    let start = now.clone();
    let mut rows = Vec::with_capacity(n);
    let (mut lag, mut memory, mut projected) = (Peak::default(), Peak::default(), Peak::default());
    let mut from = full(&targets[0], count);
    for i in 0..n {
        for (q, d) in now.iter().zip(&from) {
            lag.see(d - q, times[i] as f64);
            memory.see(q - d, times[i] as f64);
        }
        rows.push(thin(&now, small));
        if !looped && i + 1 == n { break; }
        let j = (i + 1) % n;
        let [a, w0, w1] = weights(times[i + 1] as f64 - times[i] as f64, tau);
        let to = full(&targets[j], count);
        let limit = cap(j);
        for v in 0..count {
            let q = a * now[v] + w0 * from[v] + w1 * to[v];
            now[v] = q.min(limit[v]).max(0.0);
            projected.see(q - now[v], times[i + 1] as f64);
        }
        from = to;
    }
    let peak = |x: &[f64]| x.iter().copied().fold(0.0, f64::max);
    let mut report = json!({"targetSampling": "piecewise linear at clip keys; analytic integration",
        "initial": if looped { "periodic" } else { "unloaded" },
        "retardationSeconds": tau, "startUnits": peak(&start), "endUnits": peak(&now),
        "targetEndUnits": peak(&from), "lag": lag.report(), "retained": memory.report(),
        "projected": projected.report()});
    if looped { report["stateSeamMaxUnits"] = json!(start.iter().zip(&now).map(|(a,b)| (a-b).abs()).fold(0.0, f64::max)); }
    (rows, report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64, tol: f64) { assert!((a-b).abs() < tol, "{a} vs {b}, tolerance {tol}"); }
    fn row(d: f64) -> Row { if d > 0.0 { vec![(0, d as f32)] } else { vec![] } }
    fn at(rows: &[Row], i: usize) -> f64 { rows[i].first().map_or(0.0, |x| x.1 as f64) }

    #[test]
    fn linear_load_and_unload_match_the_kelvin_voigt_solution() {
        // 20kPa / 100kPa on .2m → 40mm equilibrium; eta 20kPa*s → tau .2s.
        let [a, w0, w1] = weights(0.2,0.2);
        close((w0+w1)*0.04, 0.04*(1.0-(-1.0f64).exp()), 1e-12);
        close(a*0.04, 0.04*(-1.0f64).exp(), 1e-12);
        // For a linear ramp 0..D over tau, q(tau)=D/e.
        close(w1*0.04,0.04*(-1.0f64).exp(),1e-12);
        // Rotate neither a step nor a linear ramp into a sample-count-dependent material.
        for rate in [10, 30, 60, 120, 480] {
            let times: Vec<f32> = (0..=rate).map(|i| i as f32/rate as f32).collect();
            let target: Vec<Row> = times.iter().map(|&t| row(0.04*t as f64)).collect();
            let (out, info) = respond(&target,&times,1,false,0.2,0.0, |_| vec![0.04]);
            close(at(&out,rate),0.04*(1.0-0.2*(1.0-(-5.0f64).exp())),1e-8);
            assert_eq!(info["startUnits"],0.0);
        }
        let times=[0.0,0.013,0.041,0.233,0.58,1.0];
        let target: Vec<Row> = times.iter().map(|&t| row(0.04*t as f64)).collect();
        let (out,_) = respond(&target,&times,1,false,0.2,0.0, |_| vec![0.04]);
        close(at(&out,5),0.04*(1.0-0.2*(1.0-(-5.0f64).exp())),1e-8);
    }

    #[test]
    fn periodic_state_closes_even_when_material_time_exceeds_the_clip() {
        let t=[0.0,0.2,0.5,0.8,1.0];
        let target=[row(0.0),row(0.04),row(0.04),row(0.0)];
        for tau in [1e-24,0.1,20.0,1e16] {
            let (out,info)=respond(&target,&t,1,true,tau,0.0,|i| vec![if i==3 {0.013} else {0.04}]);
            assert!(out.iter().flatten().all(|q| q.1.is_finite() && q.1 >=0.0 && q.1<=0.040001));
            assert!(at(&out,3)<=0.013001);
            assert!(info["stateSeamMaxUnits"].as_f64().unwrap()<1e-9,"{tau}: {info}");
            assert!(info["startUnits"].as_f64().unwrap()>0.0 || tau<=1e-20);
        }
        // A long time constant without a moving cap converges to the duration-weighted mean.
        let (out,_)=respond(&target,&t,1,true,1e16,0.0, |_| vec![0.04]);
        close(at(&out,0),0.022,1e-7);
    }

    #[test]
    fn zero_load_and_one_shot_recovery_are_causal() {
        let times=[0.0,0.1,0.2,0.4,0.6,0.8,1.0];
        let targets=[row(0.0),row(0.0),row(0.04),row(0.04),row(0.0),row(0.0),row(0.0)];
        let (out,info)=respond(&targets,&times,1,false,0.2,0.0, |_| vec![0.04]);
        assert_eq!(at(&out,0),0.0); assert_eq!(at(&out,1),0.0);
        assert!(at(&out,2)>0.0 && at(&out,2)<0.02);
        assert!(at(&out,4)>0.0 && at(&out,4)>at(&out,5));
        close(at(&out,5),at(&out,4)*(-1.0f64).exp(),1e-8);
        assert!(info["endUnits"].as_f64().unwrap()>0.0 && info["targetEndUnits"]==0.0);
        let (zero,_)=respond(&targets,&times,1,false,0.2,0.0, |_| vec![0.0]);
        assert!(zero.iter().all(Vec::is_empty));
    }
}
