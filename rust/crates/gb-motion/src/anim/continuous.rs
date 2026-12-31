//! Numeric, shape-preserving cubic Hermite tracks. Times are the first
//! column, values the remaining columns. Adjacent secants of the same sign
//! give a weighted harmonic mean tangent; holds and reversals give zero.
//! This is used for scene travel (including accumulated displacement), and
//! optionally for bounded local numeric tracks. It is not an Euler or
//! quaternion rotation interpolator.
use super::m3::smooth;

/// A sampled value. `seam` means first and last intervals are adjacent in
/// time with the same endpoint tangent, including an accumulated root lap.
/// A local loop must verify its endpoint values match before opting in.
/// Otherwise the endpoint tangents are zero (including a hold outside keys).
pub(super) fn sample<const N: usize, const M: usize>(path: &[[f64; N]], t: f64, seam: bool) -> [f64; M] {
    debug_assert_eq!(N, M+1);
    let last=path.len()-1;
    if last==0 || t<path[0][0] { return std::array::from_fn(|k|path[0][k+1]); }
    if t>path[last][0] { return std::array::from_fn(|k|path[last][k+1]); }
    let secant=|i:usize,k:usize| (path[i+1][k]-path[i][k])/(path[i+1][0]-path[i][0]);
    let tangent=|i:usize,k:usize| {
        if !seam && (i==0 || i==last) { return 0.; }
        let prev=if i==0 || i==last {last-1} else {i-1};
        let next=if i==last {0} else {i};
        let a=secant(prev,k);
        let b=secant(next,k);
        let h0=path[prev+1][0]-path[prev][0];
        let h1=path[next+1][0]-path[next][0];
        joined_tangent(a,b,h0,h1)
    };
    let i=path.partition_point(|k|k[0]<=t).clamp(1,last)-1;
    let h=path[i+1][0]-path[i][0];
    let u=((t-path[i][0])/h).clamp(0.,1.);
    let e=smooth(u);
    std::array::from_fn(|k| {
        let k=k+1;
        let a=path[i][k];
        let b=path[i+1][k];
        let eased=a+(b-a)*e;
        eased+h*(u*(1.-u)*(1.-u)*tangent(i,k)-u*u*(1.-u)*tangent(i+1,k))
    })
}

/// Same bounded harmonic tangent at an interior join or a periodic seam.
pub(super) fn joined_tangent(a: f64, b: f64, h0: f64, h1: f64) -> f64 {
    if a==0. || b==0. || a.signum()!=b.signum() { return 0.; }
    let w0=(2.*h1+h0)/(3.*(h0+h1));
    let w1=1.-w0;
    1./(w0/a+w1/b)
}
