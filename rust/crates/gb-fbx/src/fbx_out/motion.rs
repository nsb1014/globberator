//! Sample glTF animation into native FBX 7.4 takes and local XYZ curves.
//! The source's exact clock endpoints are retained, including sub-frame ends.
use super::{N, P, Notes, oo, op, quat_to_euler, rest_trs};
use crate::Limits;
use anyhow::{Context, Result, ensure, bail};
use serde_json::Value;
use std::collections::HashSet;

const TICKS: f64 = 46_186_158_000.;
fn tick(t: f64) -> Result<i64> {
    let x = t * TICKS;
    ensure!(x.is_finite() && x >= 0. && x < i64::MAX as f64, "FBX animation time outside tick range");
    Ok(x.round() as i64)
}
/// Pick the first standard rate which represents every source sampler key.
/// glTF clocks are f32 while FBX times are integral ticks. Compare against
/// the canonical tick time rounded to f32, not an arbitrary epsilon that
/// could silently accept a genuinely off-grid key.
pub(super) fn source_rate(glb:&gb_gltf::Glb, limits:&Limits) -> Result<f64> {
    let Some(animations)=glb.json.get("animations") else{return Ok(30.);};
    let mut rates=[(24.,true),(25.,true),(30.,true),(50.,true),(60.,true)];
    let mut seen=HashSet::new();
    let mut has_keys=false;
    for anim in array(animations,"animations")? {
        for sampler in array(&anim["samplers"],"samplers")? {
            let input=idx(&sampler["input"])?;
            if !seen.insert(input){continue;}
            ensure!(glb.json["accessors"][input]["componentType"]==5126,
                "glTF animation input must use float components");
            let (count,width)=glb.shape(input)?;
            ensure!(count>0 && width==1,"invalid animation time accessor");
            ensure!(glb.decoded_bytes(input)?<=limits.max_memory_bytes,
                "animation clock exceeds memory limit");
            let (times,_)=glb.read(input)?;
            ensure!(times.iter().all(|x|x.is_finite() && *x>=0.) && times.windows(2).all(|w|w[0]<w[1]),
                "animation times must be strictly increasing finite nonnegative values");
            has_keys=true;
            for &t in &times {
                for (hz,possible) in &mut rates {
                    if !*possible{continue;}
                    let frame=(t * *hz).round();
                    let canonical=tick(frame / *hz)? as f64/TICKS;
                    *possible=(canonical as f32)==(t as f32);
                }
            }
        }
    }
    Ok(if has_keys {rates.into_iter().find_map(|(rate,ok)|ok.then_some(rate)).unwrap_or(30.)} else {30.})
}
fn idx(v: &Value) -> Result<usize> {
    v.as_u64().and_then(|x| usize::try_from(x).ok()).context("invalid glTF animation index")
}
fn array<'a>(v: &'a Value, name: &str) -> Result<&'a [Value]> {
    v.as_array().map(Vec::as_slice).with_context(|| format!("invalid animation {name} array"))
}
fn id(next: &mut i64) -> Result<i64> {
    let n = *next;
    *next = n.checked_add(1).context("FBX object ID overflow")?;
    Ok(n)
}
fn object(id: i64, name: &str, class: &str, subtype: &str) -> Vec<P> {
    vec![P::L(id), P::S(format!("{name}\0\x01{class}")), P::S(subtype.into())]
}
fn prop(name: &str, ty: &str, value: P) -> N {
    N::new("P", vec![P::S(name.into()), P::S(ty.into()), P::S(String::new()), P::S(String::new()), value])
}
#[derive(Clone, Copy, PartialEq)]
enum Interp { Linear, Step, Cubic }
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind { T, R, S, W }
impl Kind {
    fn width(self, weights: usize) -> usize {
        match self { Self::R => 4, Self::W => weights, _ => 3 }
    }
    fn binding(self) -> (&'static str, &'static str) {
        match self {
            Self::T => ("T", "Lcl Translation"), Self::R => ("R", "Lcl Rotation"),
            Self::S => ("S", "Lcl Scaling"), Self::W => ("DeformPercent", "DeformPercent"),
        }
    }
}
struct Track {
    node: usize, kind: Kind, width: usize, interp: Interp, times: Vec<f64>, values: Vec<f64>,
}
fn norm(q: [f64; 4]) -> Result<[f64; 4]> {
    let n = q.iter().map(|x| x*x).sum::<f64>().sqrt();
    ensure!(n.is_finite() && n > 1e-12, "zero/non-finite animated quaternion");
    Ok(q.map(|x| x / n))
}
fn slerp(a: [f64; 4], b: [f64; 4], u: f64) -> Result<[f64; 4]> {
    let a = norm(a)?;
    let mut b = norm(b)?;
    let mut dot: f64 = a.iter().zip(b).map(|(a,b)| a*b).sum();
    if dot < 0. { b = b.map(|x| -x); dot = -dot; }
    if dot > 0.9995 { return norm(std::array::from_fn(|i| a[i] + (b[i]-a[i])*u)); }
    let th = dot.clamp(-1., 1.).acos();
    let s = th.sin();
    norm(std::array::from_fn(|i| (a[i]*((1.-u)*th).sin()+b[i]*(u*th).sin())/s))
}
impl Track {
    fn value(&self, k: usize, part: usize) -> &[f64] {
        let at = if self.interp == Interp::Cubic { (3*k + part)*self.width } else { k*self.width };
        &self.values[at..at+self.width]
    }
    fn sample(&self, t: f64, out: &mut [f64]) -> Result<()> {
        let hi = self.times.partition_point(|&x| x <= t);
        let lo = hi.saturating_sub(1);
        let mid = if self.interp == Interp::Cubic { 1 } else { 0 };
        if hi == 0 || hi == self.times.len() || self.interp == Interp::Step || self.times[lo] == t {
            out.copy_from_slice(self.value(lo, mid));
        } else {
            let dt = self.times[hi]-self.times[lo];
            let u = (t-self.times[lo])/dt;
            let a = self.value(lo, mid);
            let b = self.value(hi, mid);
            if self.interp == Interp::Cubic {
                let a1 = self.value(lo, 2);
                let b0 = self.value(hi, 0);
                let u2 = u*u;
                let u3 = u2*u;
                for i in 0..self.width {
                    out[i] = (2.*u3-3.*u2+1.)*a[i] + (u3-2.*u2+u)*dt*a1[i]
                        + (-2.*u3+3.*u2)*b[i] + (u3-u2)*dt*b0[i];
                }
            } else if self.kind == Kind::R {
                out.copy_from_slice(&slerp(a.try_into()?, b.try_into()?, u)?);
            } else {
                for i in 0..self.width { out[i] = a[i] + (b[i]-a[i])*u; }
            }
        }
        if self.kind == Kind::R {
            let q = norm((&*out).try_into()?)?;
            out.copy_from_slice(&q);
        }
        ensure!(out.iter().all(|x| x.is_finite()), "non-finite sampled glTF animation");
        Ok(())
    }
}
fn unwrap_xyz(c: [f64; 3], prev: [f64; 3]) -> [f64; 3] {
    // ZYX product has two equivalent XYZ triples. Choose the nearest
    // equivalent triple, including when crossing the middle-axis singularity.
    let nearest = |a: [f64; 3]| std::array::from_fn(|i| a[i] + 360.*((prev[i]-a[i])/360.).round());
    let a = nearest(c);
    let b = nearest([c[0]+180., 180.-c[1], c[2]+180.]);
    let cost = |q: [f64;3]| q.iter().zip(prev).map(|(x,p)| (x-p)*(x-p)).sum::<f64>();
    if cost(a) <= cost(b) { a } else { b }
}
fn float(x: f64) -> Result<f32> {
    let f = x as f32;
    ensure!(f.is_finite(), "FBX curve value exceeds finite f32 representation");
    Ok(f)
}
fn curve(
    objects: &mut Vec<N>, conns: &mut Vec<N>, next: &mut i64, layer: i64, target: i64,
    kind: Kind, axes: &[&str], clock: &[i64], vals: Vec<Vec<f32>>, step: bool,
) -> Result<()> {
    let (short, binding) = kind.binding();
    let node = id(next)?;
    let defaults = axes.iter().zip(&vals).map(|(axis, v)| {
        N::new("P", vec![P::S((*axis).into()),P::S("Number".into()),P::S(String::new()),P::S("A".into()),P::D(v[0] as f64)])
    }).collect();
    objects.push(N::with("AnimationCurveNode", object(node, short, "AnimCurveNode", ""), vec![
        N::with("Properties70", vec![], defaults)
    ]));
    conns.push(oo(node,layer));
    conns.push(op(node,target,binding));
    let n = i32::try_from(clock.len()).context("too many FBX animation keys")?;
    for (axis, value) in axes.iter().zip(vals) {
        let c = id(next)?;
        objects.push(N::with("AnimationCurve", object(c, "", "AnimCurve", ""), vec![
            N::new("Default",vec![P::D(value[0] as f64)]),
            N::new("KeyVer",vec![P::I(4008)]),
            N::new("KeyTime",vec![P::LA(clock.to_vec())]),
            N::new("KeyValueFloat",vec![P::FA(value)]),
            N::new("KeyAttrFlags",vec![P::IA(vec![if step { 2 } else { 4 }])]),
            N::new("KeyAttrDataFloat",vec![P::FA(vec![0.;4])]),
            N::new("KeyAttrRefCount",vec![P::IA(vec![n])]),
        ]));
        conns.push(op(c,node,axis));
    }
    Ok(())
}

fn load_tracks(glb: &gb_gltf::Glb, anim: &Value, model_ids: &[i64], morph_ids: &[Vec<i64>], limits: &Limits)
    -> Result<(Vec<Track>, f64, f64, usize)> {
    let samplers = array(&anim["samplers"], "samplers")?;
    let channels = array(&anim["channels"], "channels")?;
    let nodes = array(&glb.json["nodes"], "nodes")?;
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    let mut start = f64::INFINITY;
    let mut end = 0.0_f64;
    let mut decoded = 0usize;
    for ch in channels {
        let node = idx(&ch["target"]["node"])?;
        ensure!(node < nodes.len(), "animation node outside scene");
        let kind = match ch["target"]["path"].as_str().context("missing animation target path")? {
            "translation" => Kind::T, "rotation" => Kind::R, "scale" => Kind::S, "weights" => Kind::W,
            p => bail!("unsupported animation path {p}"),
        };
        ensure!(seen.insert((node,kind)), "duplicate animation channel targeting one node/path");
        let samp = samplers.get(idx(&ch["sampler"])?).context("animation sampler outside array")?;
        let interp = match samp["interpolation"].as_str().unwrap_or("LINEAR") {
            "LINEAR" => Interp::Linear, "STEP" => Interp::Step, "CUBICSPLINE" => Interp::Cubic,
            p => bail!("unsupported glTF animation interpolation {p}"),
        };
        let input = idx(&samp["input"])?;
        let output = idx(&samp["output"])?;
        let (n, ic) = glb.shape(input)?;
        ensure!(ic == 1 && n > 0, "invalid animation time accessor");
        ensure!(glb.json["accessors"][input]["componentType"] == 5126 && glb.json["accessors"][output]["componentType"] == 5126,
            "glTF animation input/output must use float components");
        decoded = decoded.checked_add(glb.decoded_bytes(input)?).context("animation decoded bytes overflow")?;
        ensure!(decoded <= limits.max_memory_bytes, "animation input working set exceeds memory limit");
        let (times,_) = glb.read(input)?;
        ensure!(times.iter().all(|x| x.is_finite() && *x >= 0.) && times.windows(2).all(|w| w[0] < w[1]), "animation times are not strictly increasing finite nonnegative values");
        start = start.min(times[0]);
        end = end.max(times[n-1]);
        // LODs and other nodes absent from the selected scene do not produce FBX objects.
        if model_ids[node] == 0 { continue; }
        ensure!(nodes[node].get("matrix").is_none(), "unsupported animation targeting matrix-form node");
        let width = kind.width(morph_ids[node].len());
        ensure!(width > 0, "animated morph weights have no exported blend channels");
        decoded = decoded.checked_add(glb.decoded_bytes(output)?).context("animation decoded bytes overflow")?;
        ensure!(decoded <= limits.max_memory_bytes, "animation input working set exceeds memory limit");
        let (count, comps) = glb.shape(output)?;
        let multiplier = if interp == Interp::Cubic {3} else {1};
        let expected = n.checked_mul(width).and_then(|x| x.checked_mul(multiplier)).context("animation output size overflow")?;
        ensure!(comps == if kind == Kind::W {1} else {width}, "invalid animation output accessor components");
        ensure!(count.checked_mul(comps) == Some(expected), "animation output count mismatch");
        let (values, _) = glb.read(output)?;
        ensure!(values.iter().all(|v| v.is_finite()), "non-finite glTF animation output");
        tracks.push(Track{node,kind,width,interp,times,values});
    }
    // A named source animation with no channels still has a constant take.
    if !start.is_finite() { start = 0.; }
    ensure!(end >= start && end-start <= limits.max_clip_seconds, "animation duration exceeds limit");
    Ok((tracks, start, end, decoded))
}

pub(super) fn emit(glb: &gb_gltf::Glb, model_ids: &[i64], morph_ids: &[Vec<i64>],
    limits: &Limits, hz: f64, objects: &mut Vec<N>, connections: &mut Vec<N>,
    next_id: &mut i64, notes: &mut Notes) -> Result<()> {
    ensure!(hz.is_finite() && hz > 0. && hz <= limits.max_sample_rate_hz, "invalid FBX export sampling rate");
    let Some(animations) = glb.json.get("animations") else { return Ok(()) };
    let nodes = array(&glb.json["nodes"], "nodes")?;
    ensure!(model_ids.len()==nodes.len() && morph_ids.len()==nodes.len(), "incomplete FBX animation target mapping");
    let mut names = HashSet::new();
    let mut rows = 0usize;
    let mut emitted_bytes = 0usize;
    // Virtual node/morph samples are bounded as on import even when some curves are constant.
    let scene_width = model_ids.iter().filter(|&&i| i!=0).count().checked_add(
        morph_ids.iter().map(Vec::len).try_fold(0usize,|a,x| a.checked_add(x)).context("animation morph count overflow")?
    ).context("animation sample width overflow")?.max(1);
    for (ai, anim) in array(animations, "animations")?.iter().enumerate() {
        let name = anim["name"].as_str().filter(|x| !x.is_empty()).map(str::to_owned).unwrap_or_else(||format!("clip_{ai}"));
        ensure!(!name.contains('\0'), "FBX take name contains NUL");
        // A file with duplicate take names cannot be independently selected by common FBX clients.
        ensure!(names.insert(name.clone()), "duplicate animation take name {name}");
        let (tracks, start, end, decoded) = load_tracks(glb, anim, model_ids, morph_ids, limits)?;
        let duration = end-start;
        let count = crate::native_frame_count(start,end,hz)?;
        let row_add = count.checked_mul(scene_width).context("animation sample count overflow")?;
        rows = rows.checked_add(row_add).context("animation sample count overflow")?;
        ensure!(rows <= limits.max_animation_samples, "FBX animation sample limit exceeded");
        let start_tick = tick(start)?;
        let end_tick = tick(end)?;
        ensure!(duration==0. || end_tick>start_tick, "animation duration below FBX tick resolution");
        let clock_bytes=count.checked_add(1).and_then(|n|n.checked_mul(std::mem::size_of::<i64>())).context("animation clock bytes overflow")?;
        ensure!(emitted_bytes.checked_add(decoded).and_then(|n|n.checked_add(clock_bytes)).is_some_and(|n|n<=limits.max_memory_bytes),
            "FBX animation clip clock exceeds working memory limit");
        let clock: Vec<i64> = (0..count).map(|k| tick(if k+1==count {end} else {start + crate::native_frame_time(start,end,hz,k,count)})).collect::<Result<_>>()?;
        ensure!(clock.windows(2).all(|w| w[0]<w[1]), "FBX animation sample clock is not distinct");
        ensure!(clock.last().copied()==Some(end_tick),"incomplete FBX animation endpoint clock");
        if start != 0. { notes.record("animationStartOffset","Nonzero take start may be normalized by readers",format!("animations[{ai}]"),None,format!("{name}: source take begins at {start} seconds; readers may normalize to zero")); }
        ensure!(rows <= limits.max_animation_samples, "FBX animation sample limit exceeded");

        let stack = id(next_id)?;
        let layer = id(next_id)?;
        let times = ["LocalStart","LocalStop","ReferenceStart","ReferenceStop"].into_iter()
            .zip([start_tick,end_tick,start_tick,end_tick])
            .map(|(k,t)|prop(k,"KTime",P::L(t))).collect();
        objects.push(N::with("AnimationStack",object(stack,&name,"AnimStack",""),vec![N::with("Properties70",vec![],times)]));
        objects.push(N::with("AnimationLayer",object(layer,"BaseLayer","AnimLayer",""),vec![N::with("Properties70",vec![],vec![])]));
        connections.push(oo(layer,stack));
        let mut any = false;
        let mut cubic = false;
        let mut rotated = false;
        for track in tracks {
            let node = track.node;
            let kind = track.kind;
            let step = track.interp == Interp::Step;
            ensure!(emitted_bytes.checked_add(decoded).is_some_and(|x|x<=limits.max_memory_bytes), "FBX accumulated animation working set exceeds limit");
            let extra = if step {track.times.len()} else {0};
            let track_clock_bytes=clock.len().checked_add(extra).and_then(|n|n.checked_mul(std::mem::size_of::<i64>())).context("animation track clock bytes overflow")?;
            ensure!(emitted_bytes.checked_add(decoded).and_then(|n|n.checked_add(clock_bytes)).and_then(|n|n.checked_add(track_clock_bytes)).is_some_and(|n|n<=limits.max_memory_bytes),
                "FBX animation track clock exceeds working memory limit");
            let mut track_clock = Vec::with_capacity(clock.len()+extra);
            track_clock.extend_from_slice(&clock);
            if step {
                // Keep every actual STEP knot. Sampling alone would move the instant of a discontinuity.
                for &t in &track.times { track_clock.push(tick(t)?); }
                track_clock.sort_unstable();
                track_clock.dedup();
                for w in track.times.windows(2) { ensure!(tick(w[0])? < tick(w[1])?, "STEP keys collide in FBX tick clock"); }
            }
            let width = if kind == Kind::W { track.width } else { 3 };
            let extra_rows = track_clock.len().saturating_sub(clock.len()).checked_mul(width).context("animation supplemental key count overflow")?;
            rows = rows.checked_add(extra_rows).context("animation sample count overflow")?;
            ensure!(rows <= limits.max_animation_samples, "FBX animation sample limit exceeded");
            // Each scalar owns an i64 timestamp and f32 value. Conservatively account for
            // per-curve AST allocation as well as temporary decoded accessors and sample arrays.
            let additional = track_clock.len().checked_mul(width).and_then(|x|x.checked_mul(16))
                .and_then(|x|x.checked_add(width.checked_mul(2048)?)).context("animation curve bytes overflow")?;
            emitted_bytes = emitted_bytes.checked_add(additional).context("animation curve bytes overflow")?;
            ensure!(emitted_bytes <= limits.max_output_bytes && emitted_bytes.checked_add(decoded).is_some_and(|x|x<=limits.max_memory_bytes),
                "FBX animation arrays exceed output or working memory limit");
            let mut out = vec![0.;track.width];
            let mut v: Vec<Vec<f32>> = (0..width).map(|_|Vec::with_capacity(track_clock.len())).collect();
            let mut prior = quat_to_euler(rest_trs(&nodes[node])?.1);
            for &kt in &track_clock {
                // Clamp the first/last exact tick and STEP knots back to the source f64 time,
                // because rounding to integer ticks can land just before a discontinuity.
                let t = (kt as f64/TICKS).clamp(start,end);
                let hi = track.times.partition_point(|&x| x<t);
                let mut source_time = t;
                for k in [hi.saturating_sub(1),hi] {
                    if let Some(&key)=track.times.get(k) { if tick(key)?==kt { source_time=key; break; } }
                }
                track.sample(source_time,&mut out)?;
                if kind == Kind::R {
                    let e = unwrap_xyz(quat_to_euler(out.as_slice().try_into()?),prior);
                    for i in 0..3 { v[i].push(float(e[i])?); }
                    prior=e;
                } else {
                    for i in 0..width { v[i].push(float(if kind==Kind::W {out[i]*100.} else {out[i]})?); }
                }
            }
            if kind==Kind::W {
                for (&target,values) in morph_ids[node].iter().zip(v) {
                    ensure!(target!=0, "missing exported blend channel");
                    curve(objects,connections,next_id,layer,target,kind,&["d|DeformPercent"],&track_clock,vec![values],step)?;
                }
            } else {
                curve(objects,connections,next_id,layer,model_ids[node],kind,&["d|X","d|Y","d|Z"],&track_clock,v,step)?;
            }
            cubic |= track.interp==Interp::Cubic;
            rotated |= kind==Kind::R && !step;
            any = true;
        }
        if cubic {notes.record("animationCubicSampling","CUBICSPLINE sampled to FBX linear curves",format!("animations[{ai}]"),None,format!("{name}: CUBICSPLINE sampled to FBX linear curves"));}
        if rotated {notes.record("animationRotationSampling","Quaternion rotation sampling may differ between keys",format!("animations[{ai}]"),None,format!("{name}: quaternion rotations sampled to unwrapped XYZ Euler curves; between-key interpolation can differ"));}
        if !any {
            let node = model_ids.iter().position(|&x|x!=0).context("cannot retain constant take without an exported model")?;
            let translation = rest_trs(&nodes[node])?.0;
            let bytes = clock.len().checked_mul(48).and_then(|x|x.checked_add(3*2048)).context("animation curve bytes overflow")?;
            emitted_bytes = emitted_bytes.checked_add(bytes).context("animation curve bytes overflow")?;
            ensure!(emitted_bytes<=limits.max_output_bytes && emitted_bytes.checked_add(decoded).is_some_and(|x|x<=limits.max_memory_bytes),
                "FBX constant take arrays exceed limit");
            let v = translation.into_iter().map(|x|Ok(vec![float(x)?;clock.len()])).collect::<Result<Vec<_>>>()?;
            curve(objects,connections,next_id,layer,model_ids[node],Kind::T,&["d|X","d|Y","d|Z"],&clock,v,false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_interpolation_and_quaternion_continuity() -> Result<()> {
        let mut t=Track{node:0,kind:Kind::T,width:3,interp:Interp::Linear,times:vec![0.,1.],values:vec![0.,0.,0.,2.,4.,6.]};
        let mut out=[0.;3]; t.sample(0.25,&mut out)?;
        assert_eq!(out,[0.5,1.,1.5]);
        t.interp=Interp::Step; t.sample(0.99,&mut out)?; assert_eq!(out,[0.;3]);
        t.sample(1.,&mut out)?; assert_eq!(out,[2.,4.,6.]);
        let q=slerp([0.,0.,0.,1.],[0.,0.,0.,-1.],0.5)?;
        assert_eq!(q,[0.,0.,0.,1.]);
        assert_eq!(unwrap_xyz([-170.,0.,0.],[170.,0.,0.]),[190.,0.,0.]);
        Ok(())
    }
    #[test]
    fn exact_tick_and_cubic_midpoint() -> Result<()> {
        assert_eq!(tick(1.)?,46_186_158_000);
        assert_eq!(tick(1./30.)?,1_539_538_600);
        // A zero-tangent scalar Hermite curve reaches 0.15625 at one quarter.
        let t=Track{node:0,kind:Kind::W,width:1,interp:Interp::Cubic,times:vec![0.,1.],values:vec![0.,0.,0.,0.,1.,0.]};
        let mut v=[0.];t.sample(0.25,&mut v)?;assert_eq!(v,[0.15625]);
        Ok(())
    }
}


// A bounded, observational comparison of the source GLB and the serialized
// FBX as evaluated by the native reader, including skinning and blend shapes.
// Never substitute joint errors for vertex errors or imply a global bound.
pub(super) fn measure(glb:&gb_gltf::Glb, fbx:&[u8], model_ids:&[i64], morph_ids:&[Vec<i64>],
    limits:&Limits, hz:f64) -> Result<Value> {
    use crate::{MeshSamples,VertexSample,accessor,index,mat_mul,mat_point,trs_to_mat,matrix_to_col_major_f64};
    use serde_json::json;
    let Some(animations) = glb.json.get("animations") else { return Ok(json!([])); };
    let animations = array(animations,"animations")?;
    if animations.is_empty() { return Ok(json!([])); }
    let mut opts=ufbx::LoadOpts::default();
    opts.temp_allocator.memory_limit=limits.max_memory_bytes;
    opts.result_allocator.memory_limit=limits.max_memory_bytes;
    opts.node_depth_limit=limits.max_node_depth;
    opts.load_external_files=false;
    opts.file_format=ufbx::FileFormat::Fbx;
    opts.clean_skin_weights=true;
    opts.target_axes=ufbx::CoordinateAxes::right_handed_y_up();
    opts.target_unit_meters=1.;
    opts.space_conversion=ufbx::SpaceConversion::ModifyGeometry;
    opts.geometry_transform_handling=ufbx::GeometryTransformHandling::ModifyGeometry;
    opts.pivot_handling=ufbx::PivotHandling::AdjustToPivot;
    opts.inherit_mode_handling=ufbx::InheritModeHandling::Compensate;
    let scene=ufbx::load_memory(fbx,opts).map_err(|e|anyhow::anyhow!("FBX reimport for vertex probes failed: {}",e.description))?;
    crate::enforce_limits(&scene,limits)?;
    let nodes=array(&glb.json["nodes"],"nodes")?;
    let (parents,order)=gb_gltf::hierarchy(&glb.json,Some(limits.max_node_depth as usize))?;
    let mut meshes=Vec::<MeshSamples>::new();
    let mut total_meshes=0usize;
    let mut total_control_points=0usize;
    let mut sampled_points=0usize;
    let mut reasons=Vec::new();
    const POINT_BUDGET:usize=2048;
    let point_budget=POINT_BUDGET.min(limits.max_memory_bytes/(24*limits.max_morph_targets.min(256).max(1)+512));
    const PER_MESH:usize=32;
    const EVAL_BUDGET:usize=64;
    let bounded_accessor=|v:&Value,width:usize|->Result<Vec<f64>>{
        let i=index(v)?;
        ensure!(glb.decoded_bytes(i)?<=limits.max_memory_bytes/8,"vertex probe accessor exceeds bounded measurement working set");
        accessor(glb,v,width)
    };
    for (ni,node) in nodes.iter().enumerate() {
        if model_ids[ni]==0 {continue;}
        let Some(mi)=node.get("mesh") else {continue};
        total_meshes+=1;
        let mesh=glb.json["meshes"].get(index(mi)?).context("invalid source mesh for probes")?;
        let prims=array(&mesh["primitives"],"mesh primitives")?;
        let count=prims.iter().try_fold(0usize,|a,p|{
            let (n,c)=glb.shape(index(&p["attributes"]["POSITION"])?)?;
            ensure!(c==3,"invalid probe position width");
            a.checked_add(n).context("probe vertex count overflow")
        })?;
        total_control_points=total_control_points.checked_add(count).context("probe point count overflow")?;
        if sampled_points>=point_budget {continue;}
        let name=node["name"].as_str().map(str::to_owned).unwrap_or_else(||format!("Node_{ni}"));
        if name.is_empty(){if reasons.len()<8 {reasons.push(format!("node {ni}: empty mesh name cannot establish unambiguous reimport correspondence"));}continue;}
        let mut matches=scene.nodes.iter().filter(|n| n.mesh.is_some() && crate::report::elem_name(&n.element,"")==name);
        let Some(fnode)=matches.next() else { if reasons.len()<8 {reasons.push(format!("{name}: mesh not found by exact name"));} continue; };
        if matches.next().is_some() { if reasons.len()<8 {reasons.push(format!("{name}: ambiguous mesh name"));} continue; }
        let fm=fnode.mesh.as_deref().context("missing matched FBX mesh")?;
        if fm.num_vertices!=count {if reasons.len()<8 {reasons.push(format!("{name}: reimport control-point count differs"));}continue;}
        let (joints,ibms) = if let Some(s)=node.get("skin") {
            let skin=glb.json["skins"].get(index(s)?).context("invalid probe skin")?;
            let js=array(&skin["joints"],"skin joints")?.iter().map(index).collect::<Result<Vec<_>>>()?;
            ensure!(js.iter().all(|&j|j<nodes.len() && model_ids[j]!=0),"probe skin references unexported node");
            let matrices=if let Some(ibm)=skin.get("inverseBindMatrices") {
                let v=bounded_accessor(ibm,16)?;
                ensure!(v.len()==16*js.len(),"probe inverse bind matrix count mismatch");
                v.chunks_exact(16).map(|x|x.try_into().unwrap()).collect()
            }else{vec![trs_to_mat([0.;3],[0.,0.,0.,1.],[1.;3]);js.len()]};
            (js,matrices)
        }else{(vec![],vec![])};
        let budget=PER_MESH.min(point_budget-sampled_points).min(count);
        let picks:Vec<_>=(0..budget).map(|i| if budget==1 {0} else {i*(count-1)/(budget-1)}).collect();
        let mut vertices=Vec::new();
        let mut offset=0;
        let mut matching=true;
        for p in prims {
            let a=&p["attributes"];
            let (n,_)=glb.shape(index(&a["POSITION"])?)?;
            let selected:Vec<_>=picks.iter().copied().filter(|&k| k>=offset && k<offset+n).collect();
            if selected.is_empty(){offset+=n;continue;}
            let pos=bounded_accessor(&a["POSITION"],3)?;
            let (js,ws)=if joints.is_empty(){(vec![],vec![])}else{
                (bounded_accessor(&a["JOINTS_0"],4)?,bounded_accessor(&a["WEIGHTS_0"],4)?)
            };
            // Skip unreferenced vertices: a reader need not give them evaluated
            // corner data. The selected control points still use native order.
            let referenced=if p.get("indices").is_some(){
                let indices=bounded_accessor(&p["indices"],1)?;
                Some(indices.into_iter().map(|x|x as usize).filter(|i|selected.contains(&(offset+*i))).collect::<HashSet<_>>())
            }else{None};
            let first=vertices.len();
            for cp in selected {
                let vi=cp-offset;
                if referenced.as_ref().is_some_and(|x|!x.contains(&vi)){continue;}
                let position=crate::sample::<3>(&pos,vi)?;
                let fpos=fm.vertices[cp];
                if [fpos.x,fpos.y,fpos.z].iter().zip(position).any(|(a,b)| (a-b).abs()>1e-6*(1.+b.abs())) {
                    if reasons.len()<8 {reasons.push(format!("{name}: control point {cp} differs; source {position:?}, reimport {:?}",[fpos.x,fpos.y,fpos.z]));}
                    matching=false;break;
                }
                let (j4,w4)=if joints.is_empty(){([0;4],[0.;4])}else{
                    let j4=crate::sample::<4>(&js,vi)?.map(|x|x as usize);
                    let mut w4=crate::sample::<4>(&ws,vi)?;
                    ensure!(j4.iter().all(|&i|i<joints.len()),"invalid probe joint index");
                    let sum=w4.iter().sum::<f64>();
                    ensure!(sum>0.,"zero-total source skin weight");
                    w4=w4.map(|x|x/sum);
                    (j4,w4)
                };
                vertices.push(VertexSample{fbx_vertex:cp,position,joints:j4,weights:w4,morphs:Vec::new()});
            }
            if !matching {break;}
            for target in p["targets"].as_array().into_iter().flatten(){
                let delta=if let Some(t)=target.get("POSITION"){Some(bounded_accessor(t,3)?)}else{None};
                for v in &mut vertices[first..]{
                    v.morphs.push(match &delta{Some(d)=>crate::sample::<3>(d,v.fbx_vertex-offset)?,None=>[0.;3]});
                }
            }
            offset+=n;
        }
        if !matching {continue;}
        if vertices.is_empty(){continue;}
        sampled_points+=vertices.len();
        meshes.push(MeshSamples{node:ni,source:fnode.element.element_id,joints,ibms,vertices});
    }
    let mut results=Vec::new();
    let mut evals=0usize;
    for (ai,anim) in animations.iter().enumerate(){
        let name=anim["name"].as_str().filter(|x|!x.is_empty()).map(str::to_owned).unwrap_or_else(||format!("clip_{ai}"));
        let base=json!({"clip":name,"max_sampled_vertex_error_m":null,"time_samples":0,"interior_time_samples":0,
            "vertex_time_samples":0,"sampled_control_points":sampled_points,"source_control_points":total_control_points,
            "sampled_meshes":meshes.len(),"source_meshes":total_meshes});
        if sampled_points==0{
            let mut r=base;r["unmeasured_reason"]=json!("no unambiguously matched source/reimport control points");
            r["mapping_notes"]=json!(reasons);results.push(r);continue;
        }
        if evals>=EVAL_BUDGET{
            let mut r=base;r["unmeasured_reason"]=json!("per-export reimport evaluation budget exhausted");results.push(r);continue;
        }
        let Some(stack)=scene.anim_stacks.iter().find(|s|crate::report::elem_name(&s.element,"")==name) else {
            let mut r=base;r["unmeasured_reason"]=json!("named FBX take absent on reimport");results.push(r);continue;
        };
        let (tracks,start,end,_)=load_tracks(glb,anim,model_ids,morph_ids,limits)?;
        let grid=crate::native_frame_count(start,end,hz)?;
        let intervals=grid-1;
        let target_probes=intervals.min(8).max(1).min(EVAL_BUDGET-evals);
        let mut max:Option<f64>=None;
        let mut sample_count=0;
        let mut time_count=0;
        for k in 0..target_probes {
            let t=if intervals==0{start}else{
                let i=if target_probes==1{intervals/2}else{k*(intervals-1)/(target_probes-1)};
                let a=start+crate::native_frame_time(start,end,hz,i,grid);
                let b=if i+2==grid {end}else{start+crate::native_frame_time(start,end,hz,i+1,grid)};
                (a+b)*0.5
            };
            let mut trs=Vec::with_capacity(nodes.len());
            let mut weights=Vec::with_capacity(nodes.len());
            for (ni,node) in nodes.iter().enumerate(){
                trs.push(if model_ids[ni]==0{([0.;3],[0.,0.,0.,1.],[1.;3])}else{rest_trs(node)?});
                let mut w=vec![0.;morph_ids[ni].len()];
                if model_ids[ni]!=0 {
                    if let Some(v)=node.get("weights").or_else(||node.get("mesh").and_then(|m|m.as_u64()).and_then(|m|glb.json["meshes"].get(m as usize)).and_then(|m|m.get("weights"))){
                        let vals=array(v,"rest morph weights")?;
                        ensure!(vals.len()==w.len(),"probe rest morph count mismatch");
                        for (x,v) in w.iter_mut().zip(vals){*x=v.as_f64().context("invalid rest morph weight")?;}
                    }
                }
                weights.push(w);
            }
            for track in &tracks{
                let (tr,rot,scale)=&mut trs[track.node];
                match track.kind{
                    Kind::T=>track.sample(t,tr)?,Kind::R=>track.sample(t,rot)?,Kind::S=>track.sample(t,scale)?,
                    Kind::W=>track.sample(t,&mut weights[track.node])?,
                }
            }
            let mut worlds=vec![[0.;16];nodes.len()];
            for &ni in &order{
                let (tr,rot,s)=trs[ni];let local=trs_to_mat(tr,rot,s);
                worlds[ni]=parents[ni].map_or(local,|p|mat_mul(&worlds[p],&local));
            }
            let mut eopts=ufbx::EvaluateOpts::default();
            eopts.temp_allocator.memory_limit=limits.max_memory_bytes;
            eopts.result_allocator.memory_limit=limits.max_memory_bytes;
            eopts.evaluate_skinning=true;
            eopts.load_external_files=false;
            evals+=1;
            let eval=ufbx::evaluate_scene(&scene,&stack.anim,t,eopts).map_err(|e|anyhow::anyhow!("evaluate serialized FBX take {name} failed: {}",e.description))?;
            let before=sample_count;
            for mesh in &meshes {
                let n=eval.nodes.iter().find(|n|n.element.element_id==mesh.source).context("missing reimported evaluated probe node")?;
                let fm=n.mesh.as_deref().context("missing reimported evaluated probe mesh")?;
                let world=matrix_to_col_major_f64(&n.geometry_to_world);
                let skin:Vec<_>=mesh.joints.iter().zip(&mesh.ibms).map(|(&j,m)|mat_mul(&worlds[j],m)).collect();
                for v in &mesh.vertices{
                    let actual=if fm.skinned_position.exists{
                        let c=fm.vertex_first_index[v.fbx_vertex] as usize;
                        ensure!(c<fm.num_indices,"referenced reimport vertex has no corner");
                        let p=fm.skinned_position[c];
                        if fm.skinned_is_local{mat_point(&world,[p.x,p.y,p.z])}else{[p.x,p.y,p.z]}
                    }else{
                        let p=fm.vertices[v.fbx_vertex];mat_point(&world,[p.x,p.y,p.z])
                    };
                    let mut local=v.position;
                    ensure!(v.morphs.len()==weights[mesh.node].len(),"source probe morph count mismatch");
                    for (d,w) in v.morphs.iter().zip(&weights[mesh.node]){for i in 0..3{local[i]+=d[i]*w;}}
                    let expected=if skin.is_empty(){mat_point(&worlds[mesh.node],local)}else{
                        let mut p=[0.;3];
                        for (&j,w) in v.joints.iter().zip(v.weights){
                            if w==0.{continue;}
                            let q=mat_point(&skin[j],local);
                            for i in 0..3{p[i]+=w*q[i];}
                        }
                        p
                    };
                    let d=actual.iter().zip(expected).map(|(a,b)|(a-b).powi(2)).sum::<f64>().sqrt();
                    ensure!(d.is_finite(),"nonfinite measured FBX vertex error");
                    max=Some(max.map_or(d,|x|x.max(d)));sample_count+=1;
                }
            }
            time_count+=usize::from(sample_count>before);
        }
        let mut r=base;
        r["max_sampled_vertex_error_m"]=json!(max);
        r["time_samples"]=json!(time_count);
        r["interior_time_samples"]=json!(if intervals>0{time_count}else{0});
        r["vertex_time_samples"]=json!(sample_count);
        r["intervals_in_source_frame_grid"]=json!(intervals);
        if !reasons.is_empty(){r["mapping_notes"]=json!(reasons);}
        if max.is_none(){r["unmeasured_reason"]=json!("no comparable posed vertices");}
        results.push(r);
    }
    Ok(json!(results))
}


#[cfg(test)]
mod serialized_tests {
    use super::*;
    #[test]
    fn serialized_takes_have_measured_skin_and_morph_vertex_probes() -> Result<()> {
        use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Target,Track};
        let q=(0.5_f32).sqrt()*((60_f32).to_radians().sin());
        let doc=Document{
            scene_name:"native-roundtrip-motion".into(),
            joints:vec![Joint{name:"joint".into(),parent:None,rest:[0.;3]}],
            meshes:vec![MeshData{
                name:"sample-mesh".into(),positions:vec![1.,0.,0.,0.,1.,0.,0.,0.,1.],
                normals:vec![0.57735;9],joints:vec![0;12],weights:vec![1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.],
                indices:vec![0,1,2],targets:vec![Target{name:"expand".into(),positions:vec![0.1,0.,0.,0.,0.1,0.,0.,0.,0.1],normals:vec![0.;9]}],
                ..Default::default()
            }],
            material:Material::Clay{name:"neutral".into(),roughness:0.6},
            animations:vec![
                Animation{name:"rotate-and-expand".into(),tracks:vec![Track{joint:0,times:vec![0.,1.],channel:Channel::Rotation(vec![[0.,0.,0.,1.],[q,q,0.,0.5]])}],extras:None,weights:Some((vec![0.,1.],vec![0.,1.]))},
                Animation{name:"constant".into(),tracks:vec![Track{joint:0,times:vec![0.,1.],channel:Channel::Rotation(vec![[0.,0.,0.,1.];2])}],extras:None,weights:Some((vec![0.,1.],vec![0.,0.]))},
            ],
            scene_extras:None,
        };
        let bytes=doc.to_glb()?;
        let limits=Limits::default();
        let exported=super::super::write_fbx_bytes(&bytes,&limits,2.)?;
        let source=gb_gltf::Glb::parse(&bytes)?;
        let report=measure(&source,&exported.fbx,&[1,2],&[vec![],vec![3]],&limits,2.)?;
        let takes=report.as_array().context("missing vertex-probe takes")?;
        assert_eq!(takes.len(),2);
        let moving=takes[0]["max_sampled_vertex_error_m"].as_f64().with_context(||format!("expected measured moving take; complete probe report {report}"))?;
        assert!(moving>1e-5 && moving<1.0,"unexpected rotating/morph comparison {takes:?}");
        let constant=takes[1]["max_sampled_vertex_error_m"].as_f64().with_context(||format!("expected measured constant take; complete probe report {report}"))?;
        assert!(constant<1e-5,"constant take vertex error {takes:?}");
        assert_eq!(takes[0]["sampled_control_points"],3);
        assert!(takes[0]["interior_time_samples"].as_u64().unwrap_or(0)>0);
        let imported=crate::read_fbx_bytes(&exported.fbx,&limits)?;
        let reimported=gb_gltf::Glb::parse(&imported.glb)?;
        let clips=reimported.json["animations"].as_array().context("missing imported takes")?;
        assert_eq!(clips.len(),2);
        let moving_clip=clips.iter().find(|c|c["name"]=="rotate-and-expand").context("moving FBX take lost on reimport")?;
        for (path,width) in [("rotation",4),("weights",1)] {
            let channel=moving_clip["channels"].as_array().unwrap().iter().find(|t|t["target"]["path"]==path)
                .with_context(||format!("missing reimported {path} curve in {moving_clip}"))?;
            let sampler=&moving_clip["samplers"][idx(&channel["sampler"])?];
            let (times,tc)=reimported.read(idx(&sampler["input"])?)?;
            assert_eq!(tc,1);
            assert_eq!(times,vec![0.,0.5,1.],"native custom-rate take clock");
            let (values,vc)=reimported.read(idx(&sampler["output"])?)?;
            assert_eq!(vc,width);
            if path=="weights" {
                assert_eq!(values.len(),3);
                assert!(values.iter().zip([0.,0.5,1.]).all(|(a,b)|(a-b).abs()<1e-5),"reimported morph curve {values:?}");
            } else {
                let target=[q as f64,q as f64,0.,0.5];
                assert_eq!(values.len(),12);
                for (row,t) in values.chunks_exact(4).zip(times) {
                    let expected=slerp([0.,0.,0.,1.],target,t)?;
                    let dot=norm(row.try_into()?)?.iter().zip(expected).map(|(x,y)|x*y).sum::<f64>().abs();
                    assert!(dot>1.-1e-5,"reimported quaternion differs at {t}s: {row:?} vs {expected:?}");
                }
            }
        }
        let constant_clip=clips.iter().find(|c|c["name"]=="constant").context("constant FBX take lost on reimport")?;
        let constant_sampler=&constant_clip["samplers"][0];
        assert_eq!(reimported.read(idx(&constant_sampler["input"])?)?.0,vec![0.,0.5,1.]);
        Ok(())
    }
}


#[cfg(test)]
mod clock_tests {
    use super::*;
    use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Target,Track};
    fn clock_doc(times:Vec<f32>,second_take:bool)->Document {
        let n=times.len();
        let values:Vec<_>=(0..n).map(|i| [i as f32,0.,0.]).collect();
        let weights:Vec<_>=(0..n).map(|i|i as f32/(n-1) as f32).collect();
        let mut animations=vec![Animation{name:"authored".into(),tracks:vec![Track{
            joint:0,times:times.clone(),channel:Channel::Translation(values)
        }],extras:None,weights:Some((times.clone(),weights))}];
        if second_take {
            // A different channel set: no translation or morph weight keys.
            // This take must evaluate from node/mesh defaults, not a previous take.
            animations.push(Animation{name:"rest-action".into(),tracks:vec![Track{
                joint:0,times:vec![times[0],*times.last().unwrap()],
                channel:Channel::Rotation(vec![[0.,0.,0.,1.];2])
            }],extras:None,weights:None});
        }
        Document {
            scene_name:"clock-proof".into(),
            joints:vec![Joint{name:"clock-joint".into(),parent:None,rest:[0.;3]}],
            meshes:vec![MeshData{
                name:"clock-geometry".into(),positions:vec![1.,0.,0.,0.,1.,0.,0.,0.,1.],
                normals:vec![0.57735;9],joints:vec![0;12],
                weights:vec![1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.],indices:vec![0,1,2],
                targets:vec![Target{name:"expand".into(),positions:vec![0.1,0.,0.,0.,0.1,0.,0.,0.,0.1],
                    normals:vec![0.;9]}],..Default::default()
            }],
            material:Material::Clay{name:"neutral".into(),roughness:0.5},
            animations,scene_extras:None,
        }
    }
    #[test]
    fn first_compatible_rate_uses_f32_quantization_and_falls_back() -> Result<()> {
        let limits=Limits::default();
        for (times,expected) in [
            (vec![0.,1./24.,5./24.],24.),(vec![0.,1./25.,2./25.],25.),
            (vec![0.,1./30.,2./30.],30.),(vec![0.,1./50.,2./50.],50.),
            (vec![0.,1./60.,2./60.],60.),(vec![0.,1./24.,2./25.],30.),
            (vec![0.,0.1234567],30.)
        ] {
            let glb=gb_gltf::Glb::parse(&clock_doc(times.clone(),false).to_glb()?)?;
            assert_eq!(source_rate(&glb,&limits)?,expected,"clock {times:?}");
        }
        // A single f32 ULP off the ideal frame is not silently accepted.
        let near=f32::from_bits((1_f32/24.).to_bits()+1);
        let glb=gb_gltf::Glb::parse(&clock_doc(vec![0.,near],false).to_glb()?)?;
        assert_eq!(source_rate(&glb,&limits)?,30.);
        let mut doc=clock_doc(vec![0.,1.],false);doc.animations.clear();
        assert_eq!(source_rate(&gb_gltf::Glb::parse(&doc.to_glb()?)?,&limits)?,30.);
        Ok(())
    }
    #[test]
    fn aligned_24fps_take_complete_and_unkeyed_channels_use_rest() -> Result<()> {
        let src=clock_doc(vec![0.,1./24.,2./24.,5./24.],true).to_glb()?;
        let limits=Limits::default();
        let out=super::super::write_fbx_bytes_auto(&src,&limits)?;
        assert_eq!(out.report["frameRate"],24.);
        let imported=crate::read_fbx_bytes(&out.fbx,&limits)?;
        let glb=gb_gltf::Glb::parse(&imported.glb)?;
        let report=imported.report["clips"].as_array().unwrap();
        assert_eq!(report.len(),2);
        for row in report {
            assert_eq!(row["frames"],6,"{row}");
            assert_eq!(row["sampleRateHz"],24.);
            assert_eq!(row["sourceDurationSeconds"].as_f64().map(|s|s as f32),Some(5_f32/24.));
            assert_eq!(row["unsampledTailSeconds"],0.);
        }
        let clips=glb.json["animations"].as_array().unwrap();
        let a=clips.iter().find(|c|c["name"]=="authored").unwrap();
        for channel in a["channels"].as_array().unwrap() {
            let sampler=&a["samplers"][idx(&channel["sampler"])?];
            let (times,_)=glb.read(idx(&sampler["input"])?)?;
            assert_eq!(times,(0..=5).map(|k|(k as f32/24.) as f64).collect::<Vec<_>>());
            let (values,_)=glb.read(idx(&sampler["output"])?)?;
            match channel["target"]["path"].as_str().unwrap() {
                "translation"=>assert!((values[values.len()-3]-3.).abs()<1e-5,"{values:?}"),
                "weights"=>assert!((values.last().unwrap()-1.).abs()<1e-5,"{values:?}"),
                _=>{},
            }
        }
        let other=clips.iter().find(|c|c["name"]=="rest-action").context("unkeyed-path take lost")?;
        // The reader emits only varying paths plus a constant channel for a still named take.
        for channel in other["channels"].as_array().unwrap() {
            let sampler=&other["samplers"][idx(&channel["sampler"])?];
            let (values,_)=glb.read(idx(&sampler["output"])?)?;
            assert_eq!(channel["target"]["path"],"translation");
            assert!(values.iter().all(|x|x.abs()<1e-6),"unexpected earlier-take state {values:?}");
        }
        let probes=out.report["motionMeasurement"].as_array().context("missing actual vertex probes")?;
        let rest=probes.iter().find(|r|r["clip"]=="rest-action").context("unmeasured rest-action take")?;
        let error=rest["max_sampled_vertex_error_m"].as_f64().with_context(||format!("rest-action probe {rest}"))?;
        assert!(error<1e-5,"unkeyed channels did not reset to static defaults: {rest}");
        Ok(())
    }
    #[test]
    fn exact_off_grid_end_survives_native_export_and_import() -> Result<()> {
        let endpoint=0.1234567_f32;
        let src=clock_doc(vec![0.,endpoint],false).to_glb()?;
        let limits=Limits::default();
        let out=super::super::write_fbx_bytes_auto(&src,&limits)?;
        assert_eq!(out.report["frameRate"],30.);
        let imported=crate::read_fbx_bytes(&out.fbx,&limits)?;
        let row=&imported.report["clips"][0];
        assert_eq!(row["frames"],5);
        assert_eq!(row["durationSeconds"],endpoint as f64);
        assert_eq!(row["unsampledTailSeconds"],0.);
        let glb=gb_gltf::Glb::parse(&imported.glb)?;
        let a=&glb.json["animations"][0];
        let mut saw_translation=false;
        let mut saw_weights=false;
        for channel in a["channels"].as_array().unwrap() {
            let sampler=&a["samplers"][idx(&channel["sampler"])?];
            let (times,_)=glb.read(idx(&sampler["input"])?)?;
            assert_eq!(times,vec![0.,(1_f32/30.) as f64,(2_f32/30.) as f64,(3_f32/30.) as f64,endpoint as f64]);
            let (values,_)=glb.read(idx(&sampler["output"])?)?;
            match channel["target"]["path"].as_str().unwrap() {
                "translation"=>{assert!((values[values.len()-3]-1.).abs()<1e-5);saw_translation=true;}
                "weights"=>{assert!((values.last().unwrap()-1.).abs()<1e-5);saw_weights=true;}
                _=>{},
            }
        }
        assert!(saw_translation && saw_weights,"missing terminal channels");
        Ok(())
    }
    #[test]
    fn native_frame_grid_extra_endpoint_is_bounded_and_distinct() -> Result<()> {
        assert_eq!(crate::native_frame_count(0.,0.,24.)?,1);
        assert_eq!(crate::native_frame_count(0.,0.01,24.)?,2);
        assert_eq!(crate::native_frame_count(0.,0.125,30.)?,5);
        assert_eq!(crate::native_frame_count(0.,(5_f32/24.) as f64,24.)?,6);
        assert_eq!(crate::native_frame_time(0.,0.125,30.,4,5),0.125);
        assert!(crate::native_frame_count(0.,1e-50,30.).is_err());
        Ok(())
    }
}
