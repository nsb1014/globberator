//! Additive tracks on the exported hierarchy. This layer sits after procedural
//! posing (including IK) and before spring simulation, for every locomotion mode.
use super::m3::{euler, smooth};
use super::rotation_curve::RotationKeys;
use anyhow::{ensure, Context, Result};
use gb_core::field_fact::FieldFact;
use gb_core::math::{add, lerp3, quat_conj, quat_mul, quat_slerp, Quat, QID, V3};
use serde_json::{json,Value};
use gb_core::diagnostic::Diagnostic;


/// The object fields accepted by the direct bone and shape track readers.
const INTERPOLATION: FieldFact = FieldFact::new("interpolation",
    "String: eased (default; smoothstep per segment) or continuous (shape-preserving numeric curve, quaternion curve for rotations). Continuous keys must be finite and f32-distinguishable; a local loop must close its values or physical orientations.");
pub(super) const BONE_OPTIONS: &[FieldFact] = &[
    FieldFact::with_example("keys", "Required nonempty [[seconds,x,y,z],...] as for the bare channel; finite f32 values, strictly increasing times >=0. Outside keyed span holds nearest endpoint.", "[[0,0,0,0],[1,10,0,0]]"),
    FieldFact::new("chain", "Optional array of successive direct-child bone names after the bone in the track key; each repeats its local track. Default: no children."),
    FieldFact::new("delay", "Seconds per successive child, >=0, finite f32; requires at least one child in chain. Default 0; loops wrap the delayed clock."),
    INTERPOLATION,
];
pub(super) const SHAPE_OPTIONS: &[FieldFact] = &[
    FieldFact::with_example("keys", "Required nonempty [[seconds,weight],...], strictly increasing times >=0, weights 0..1. Outside keyed span holds nearest endpoint.", "[[0,0],[0.2,1]]"),
    INTERPOLATION,
];

/// The same object grammar for driver moves, except interpolation is forbidden
/// and the first coordinate (and delay) is a driver value, not seconds.
pub(super) const DRIVER_BONE_OPTIONS: &[FieldFact] = &[
    FieldFact::with_example("keys", "Required nonempty [[value,x,y,z],...], finite f32 values; key values strictly increasing in 0..1. First displacement must be zero.", "[[0,0,0,0],[1,10,0,0]]"),
    FieldFact::new("chain", "Optional array of successive direct-child bones after the named bone. Default: no children. Paired right moves replace child name suffix _L with _R."),
    FieldFact::new("delay", "Nonnegative finite f32 driver-value delay per successive child; requires at least one child in chain. Default 0; not seconds."),
];
pub(super) const DRIVER_SHAPE_OPTIONS: &[FieldFact] = &[
    FieldFact::with_example("keys", "Required nonempty [[value,weight],...], strictly increasing driver values in 0..1, weights 0..1.", "[[0,0],[1,1]]"),
];

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Rotation,
    Translation,
    /// A typed native linear slide, converted to actual local XYZ deltas.
    Slide,
    /// Turns the bone to `turn`, more and more over the span of the two keys.
    /// `turn` is in the axes the bones in `under` leave, wherever they are.
    Pose,
    /// `bones` are the asset's shapes, and a key is how far each is on.
    Shape,
    /// `bones` are the asset's glides, and a key is how far along and across.
    Glide,
}


/// Literal channels accepted after a bone name (driver moves use these too).
const BONE_CHANNELS: &[(&str, Channel)] = &[
    ("rotation", Channel::Rotation),
    ("translation", Channel::Translation),
    ("slide", Channel::Slide),
    ("glide", Channel::Glide),
];

#[cfg(test)]
pub(super) fn channel_names() -> impl Iterator<Item = &'static str> {
    BONE_CHANNELS.iter().map(|(key, _)| *key)
}

/// The ways a bone can go that its part laid down.
pub(super) struct Ways<'a> { pub slides: Vec<(usize, V3, [f64; 2])>, pub glides: &'a crate::glides::Glides }

pub(super) struct BoneTrack {
    bones: Vec<usize>,
    channel: Channel,
    keys: Vec<[f64; 4]>,
    delay: f64,
    pub(super) phase: bool,
    turn: Quat,
    under: Vec<usize>,
    /// Read the keys at this driver value instead of at the time.
    by: Option<Vec<[f64; 2]>>,
    /// Opt-in continuity; stores the authored channel name for diagnostics.
    continuous: Option<String>,
    rotation: Option<RotationKeys>,
    source: Option<String>,
}

impl BoneTrack {
    pub(super) fn parse(
        name: &str,
        value: &Value,
        names: &[String],
        parents: &[Option<usize>],
        phase: bool,
        ways: &Ways,
        source: &str,
    ) -> Result<Self> {
        let wrong=|code,at:String,message:&str,received:Value,allowed:Value|Diagnostic::error(code,name,at,message,Some(received),allowed);
        let rows_schema=|width:usize|json!({"type":"array","minItems":1,"items":{"type":"array","minItems":width,"maxItems":width,"items":{"type":"number"}},"description":"Finite keys with increasing nonnegative times"});
        let (bone, channel) = name.rsplit_once('.').ok_or_else(||wrong("motion.boneTrackName",source.into(),"expected bone name and channel",json!(name),json!({"type":"string","pattern":"^.+\\.(rotation|translation|slide|glide)$"})))?;
        if let Some(w) = ways.glides.ways.iter().find(|w| names[w.carrier] == bone) {
            return Err(wrong("motion.glideCarrier",source.into(),"bone is placed by a glide",json!(bone),json!({"not":{"enum":ways.glides.ways.iter().map(|w|&names[w.carrier]).collect::<Vec<_>>() },"x-actuator":format!("bone:{}.glide",names[w.bone])})).into());
        }
        let channel = BONE_CHANNELS.iter().find_map(|(key, ch)| (*key == channel).then_some(*ch))
            .ok_or_else(||wrong("motion.boneChannel",source.into(),"unknown bone channel",json!(channel),json!({"enum":BONE_CHANNELS.iter().map(|(k,_)|k).collect::<Vec<_>>() })))?;
        if channel == Channel::Glide {
            let b = names.iter().position(|s| s == bone).ok_or_else(||wrong("motion.unknownBone",source.into(),"unknown bone",json!(bone),json!({"enum":names})))?;
            let (glide, range) = ways.glides.of(b).ok_or_else(||wrong("motion.notGlide",source.into(),"bone does not glide",json!(bone),json!({"enum":ways.glides.ways.iter().map(|w|&names[w.bone]).collect::<Vec<_>>() })))?;
            let rows: Vec<Vec<f64>> = serde_json::from_value(value.clone()).context("expected [[t, along], ...] or [[t, along, across], ...]")?;
            ensure!(!rows.is_empty() && rows.iter().all(|r| matches!(r.len(), 2 | 3)) && rows[0][0] >= 0. && rows.windows(2).all(|w| w[0][0] < w[1][0]) && (!phase || rows.last().unwrap()[0] <= 1.),
                "expected [[t, along], ...] or [[t, along, across], ...], with the times going up from zero or later{}", if phase { ", to 1 at most" } else { "" });
            for (i,r) in rows.iter().enumerate() { for (j,(d, [least, most])) in r[1..].iter().zip(range.iter()).enumerate() {
                if !(least-1e-9..=most+1e-9).contains(d) {
                    return Err(wrong("motion.glideRange",format!("{source}/{i}/{}",j+1),"glide value is outside its range",json!(d),json!({"type":"number","minimum":least-1e-9,"maximum":most+1e-9})).into());
                }
            } }
            return Ok(Self { bones: vec![glide], channel: Channel::Glide, keys: rows.iter().map(|r| [r[0], r[1], r.get(2).copied().unwrap_or(0.), 0.]).collect(), delay: 0., phase, turn: QID, under: vec![], by: None, continuous: None, rotation: None, source:Some(source.into()) });
        }
        if channel == Channel::Slide {
            let b = names.iter().position(|s| s == bone).ok_or_else(||wrong("motion.unknownBone",source.into(),"unknown bone",json!(bone),json!({"enum":names})))?;
            let (_, axis, [least, most]) = ways.slides.iter().find(|s| s.0 == b)
                .with_context(|| format!("{bone} does not slide; give its part params.slide {{axis, range}}"))?;
            let keys: Vec<[f64; 2]> = serde_json::from_value(value.clone()).context("expected [[t, distance], ...]")?;
            for (i,[_t,d]) in keys.iter().enumerate() {
                ensure!((least - 1e-9..=most + 1e-9).contains(d),wrong("motion.slideRange",format!("{source}/{i}/1"),"slide value outside range",json!(d),json!({"minimum":least-1e-9,"maximum":most+1e-9})));
            }
            let keys: Vec<[f64; 4]> = keys.iter().map(|[t, d]| [*t, axis[0] * d, axis[1] * d, axis[2] * d]).collect();
            let mut track=Self::parse(&format!("{bone}.translation"),&serde_json::json!(keys),names,parents,phase,ways,source)?;
            track.channel=Channel::Slide;
            return Ok(track);
        }
        let index = |n: &str| -> Result<usize> {
            let i = names
                .iter()
                .position(|s| s == n)
                .ok_or_else(||wrong("motion.unknownBone",source.into(),"unknown bone",json!(n),json!({"enum":names})))?;
            ensure!(i != 0, wrong("motion.reservedRoot",source.into(),"scene root is reserved for root motion",json!(n),json!({"enum":names.iter().skip(1).collect::<Vec<_>>()})));
            Ok(i)
        };
        let mut bones = vec![index(bone)?];
        let mut delay = 0.;
        let mut continuous = None;
        let rows = if let Some(obj) = value.as_object() {
            for field in obj.keys() {
                ensure!(
                    BONE_OPTIONS.iter().any(|f| f.key == field.as_str()),
                    "unknown bone track option {field:?}"
                );
            }
            if continuous_mode(value,source)? {
                continuous=Some(format!("bone:{name}"));
            }
            if let Some(chain) = obj.get("chain") {
                for child in chain
                    .as_array()
                    .context("chain must be an array of child bone names")?
                {
                    let child = child.as_str().context("expected a child bone name")?;
                    let b = index(child)?;
                    if parents[b]!=bones.last().copied() {
                        return Err(wrong("motion.boneChain",format!("{source}/chain/{}",bones.len()-1),"bone is not a direct child of preceding bone",json!(child),json!({"enum":names.iter().enumerate().filter(|(i,_)|parents[*i]==bones.last().copied()).map(|(_,n)|n).collect::<Vec<_>>() })).into());
                    }
                    bones.push(b);
                }
            }
            if let Some(v) = obj.get("delay") {
                delay = v.as_f64().context("delay must be a number")?;
                ensure!(
                    bones.len() > 1 && delay >= 0.,
                    "delay requires a chain and must be nonnegative"
                );
            }
            obj.get("keys").context("missing keys")?
        } else {
            value
        };
        let row_path=if value.is_object(){format!("{source}/keys")}else{source.to_owned()};
        let keys: Vec<[f64;4]>=serde_json::from_value(rows.clone()).map_err(|_|wrong("motion.boneTrackRows",row_path.clone(),"expected [[t,x,y,z], ...]",rows.clone(),rows_schema(4)))?;
        if keys.is_empty() || keys[0][0]<0. || !keys.windows(2).all(|w|w[0][0]<w[1][0]) { return Err(wrong("motion.boneTrackRows",row_path,"expected nonempty keys in strictly increasing time order starting at or after zero",rows.clone(),rows_schema(4)).into()); }
        ensure!(
            !phase || keys.last().unwrap()[0] <= 1.,
            "overlay phase must be in 0..1"
        );
        ensure!(
            keys.iter().flatten().all(|v| (*v as f32).is_finite()) && (delay as f32).is_finite(),
            "bone track values and delay must fit glTF numbers"
        );
        if continuous.is_some() { numeric_times(&keys)?; }
        let rotation = if continuous.is_some() && channel==Channel::Rotation {Some(RotationKeys::new(&keys,source)?)} else {None};
        Ok(Self {
            bones,
            channel,
            keys,
            delay,
            phase,
            turn: QID,
            under: vec![],
            by: None,
            continuous,
            rotation, source:Some(source.into()),
        })
    }

    /// Turn `bone` from wherever the clip has it to `turn` as a driver goes
    /// from `range[0]` to `range[1]`.
    /// `under` are the bones just above it that the pose leaves alone, from the top.
    pub(super) fn pose(bone: usize, turn: Quat, under: Vec<usize>, range: [f64; 2]) -> Self {
        let keys = vec![[range[0], 0., 0., 0.], [range[1], 1., 0., 0.]];
        Self { bones: vec![bone], channel: Channel::Pose, keys, delay: 0., phase: true, turn, under, by: None, continuous: None, rotation: None, source:None }
    }

    /// `shape:NAME`, or both sides of a paired shape written without its side.
    pub(super) fn shape(name: &str, value: &Value, shapes: &[String], phase: bool,source:&str) -> Result<Self> {
        let named = |n: String| shapes.iter().position(|s| *s == n);
        let bones: Vec<usize> = match named(name.into()) { Some(i) => vec![i], None => ["_L", "_R"].iter().filter_map(|s| named(format!("{name}{s}"))).collect() };
        ensure!(!bones.is_empty(),Diagnostic::error("motion.unknownShape",name,source,"unknown shape",Some(json!(name)),json!({"enum":shapes})));
        let mut continuous=None;
        let values=if let Some(obj)=value.as_object() {
            for k in obj.keys() { ensure!(SHAPE_OPTIONS.iter().any(|f| f.key == k.as_str()), "unknown shape track option {k:?}"); }
            if continuous_mode(value,source)? { continuous=Some(format!("shape:{name}")); }
            obj.get("keys").context("missing shape keys")?
        } else { value };
        let rows: Vec<[f64; 2]> = serde_json::from_value(values.clone()).context("expected [[t, how far on], ...]")?;
        ensure!(!rows.is_empty() && rows[0][0] >= 0. && rows.windows(2).all(|w| w[0][0] < w[1][0]) && (!phase || rows.last().unwrap()[0] <= 1.), "expected keys in strictly increasing order, starting at or after zero{}", if phase { " and ending by 1" } else { "" });
        if let Some((i,r))=rows.iter().enumerate().find(|(_,r)|!(0. ..=1.).contains(&r[1])){return Err(Diagnostic::error("motion.shapeTrackRange",name,format!("{source}{}/{i}/1",if value.is_object(){"/keys"}else{""}),"shape weight outside range",Some(json!(r[1])),json!({"minimum":0,"maximum":1})).into());}
        let keys:Vec<_> = rows.iter().map(|r| [r[0], r[1], 0., 0.]).collect();
        if continuous.is_some() { numeric_times(&keys)?; }
        Ok(Self { bones, channel: Channel::Shape, keys, delay: 0., phase, turn: QID, under: vec![], by: None, continuous, rotation: None, source:Some(source.into()) })
    }

    pub(super) fn shapes(&self) -> bool { self.channel == Channel::Shape }

    /// Add how far on this puts each shape, at every key.
    pub(super) fn blend(&self, duration: f64, looped: bool, on: &mut std::collections::BTreeMap<usize, Vec<f32>>, frames: usize) {
        if self.idle() { return; }
        for &s in &self.bones {
            let row = on.entry(s).or_insert_with(|| vec![0.; frames + 1]);
            for (i, w) in row.iter_mut().enumerate() { *w += self.value(i, frames, duration, looped, 0)[0] as f32; }
        }
    }

    /// Add how far this takes each glide, at every key.
    pub(super) fn glide(&self, duration: f64, looped: bool, on: &mut [Vec<[f64; 2]>]) {
        if self.channel != Channel::Glide || self.idle() { return; }
        for &g in &self.bones {
            let frames = on[g].len() - 1;
            for (i, at) in on[g].iter_mut().enumerate() { let v = self.value(i, frames, duration, looped, 0); *at = [at[0] + v[0], at[1] + v[1]]; }
        }
    }

    pub(super) fn driven(self, curve: Vec<[f64; 2]>, phase: bool) -> Self { Self { by: Some(curve), phase, ..self } }

    /// Whether a driver's move adds nothing at the driver's 0.
    pub(super) fn starts_from_nothing(&self) -> bool { self.channel == Channel::Pose || self.keys[0][1..] == [0.; 3] }

    /// Driven by a value that stays at 0, so it moves and claims nothing. A
    /// shape that is on at 0 still plays.
    pub(super) fn idle(&self) -> bool { self.starts_from_nothing() && self.by.as_ref().is_some_and(|c| c.iter().all(|k| k[1] == 0.)) }

    pub(super) fn first(&self) -> usize { self.bones[0] }

    pub(super) fn end_time(&self) -> f64 {
        if let Some(curve) = &self.by { return curve.last().unwrap()[0]; }
        self.keys.last().unwrap()[0] + self.delay * (self.bones.len() - 1) as f64
    }

    pub(super) fn continuous_name(&self) -> Option<&str> { self.continuous.as_deref() }

    /// Continuous local cycles cannot hide a jump by overwriting their last
    /// pose. A missing time interval is an ordinary constant hold.
    pub(super) fn validate_timing(&self, duration: f64, looped: bool) -> Result<()> {
        if let Some(name)=&self.continuous {
            if looped {
                let period=if self.phase {1.} else {duration};
                let source=self.source.as_deref().unwrap_or("/motion/clips");
                ensure!(self.keys.last().unwrap()[0] <= period,Diagnostic::error("motion.continuousPeriod",name,format!("{source}/keys/{}/0",self.keys.len()-1),"continuous loop key exceeds period",Some(json!(self.keys.last().unwrap()[0])),json!({"maximum":period})));
                ensure!(self.rotation.as_ref().map_or_else(||self.keys[0][1..] == self.keys.last().unwrap()[1..],RotationKeys::closed),Diagnostic::error("motion.continuousClosure",name,source,"continuous local loop endpoints do not match",Some(json!({"first":self.keys[0],"last":self.keys.last().unwrap()})),json!({"description":"Equal endpoint values or physical orientations"})));
            }
        }
        Ok(())
    }

    fn sample(&self, t: f64, seam: bool) -> V3 {
        if self.continuous.is_some() { return super::continuous::sample(&self.keys,t,seam); }
        let xyz = |[_, x, y, z]: [f64; 4]| [x, y, z];
        let i = self.keys.partition_point(|key| key[0] < t);
        if i == 0 {
            return xyz(self.keys[0]);
        }
        let a = self.keys[i - 1];
        let Some(&b) = self.keys.get(i) else {
            return xyz(a);
        };
        let s = (t - a[0]) / (b[0] - a[0]);
        // A driver's own curve is eased already, and its moves keep in proportion.
        lerp3(xyz(a), xyz(b), if self.by.is_some() { s } else { smooth(s) })
    }

    /// The value at key `i` of `frames`, for the k-th bone.
    fn value(&self, i: usize, frames: usize, duration: f64, looped: bool, k: usize) -> V3 {
        let period = if self.phase { 1. } else { duration };
        let time = period * i as f64 / frames as f64;
        match &self.by {
            Some(curve) => self.sample(eased(curve, time) - k as f64 * self.delay,false),
            None => {
                let at = time - k as f64 * self.delay;
                let seam=looped && self.keys[0][0]==0. && self.keys.last().unwrap()[0]==period;
                self.sample(if looped { at.rem_euclid(period) } else { at },seam)
            }
        }
    }

    pub(super) fn apply(
        &self,
        duration: f64,
        looped: bool,
        q: &mut [Vec<Quat>],
        t: &mut [Vec<V3>],
        table:&gb_rig::joint_limits::JointTable,
        clip:&str,
    ) -> Result<()> {
        if self.idle() { return Ok(()); }
        let frames = q.len() - 1;
        let period=if self.phase {1.} else {duration};
        let seam=looped && self.keys[0][0]==0. && self.keys.last().unwrap()[0]==period;
        let curve=self.rotation.as_ref().map(|r|r.curve(seam));
        // An eased Euler path between physically equal rotations may still
        // traverse a full turn. Identity cannot follow a nonconstant XYZ
        // representation in the nonsingular neighborhood of bind. Preserve
        // genuine equal-quaternion continuous holds.
        if self.channel==Channel::Rotation&&self.by.is_none(){
            for &b in &self.bones{
                let row=&table.rows[b];
                if !crate::intent::zero_rotation(row){continue;}
                for k in &self.keys{
                    let [x,y,z]=[k[1],k[2],k[3]].map(f64::to_radians);
                    crate::intent::requested_rotation(row,euler(x,y,z).to_quat(),clip,k[0])?;
                }
                if curve.is_none()&&self.keys.windows(2).any(|v|(1..4).any(|k|(v[0][k]-v[1][k]).abs()>1e-6)){
                    anyhow::bail!(crate::intent::refusal(row,crate::intent::rotation_path(row),"eased Euler sweep exceeds zero rotation authority",json!({"clip":clip,"channel":"rotation","eulerKeys":self.keys}),json!({"rotation":row.intent.effective_rotation(),"rotationUnits":"radians","constantEuler":true})));
                }
            }
        }

        if let Some(c)=&curve { c.check_sampling(period/frames as f64,self.source.as_deref().unwrap_or("/motion/clips")).with_context(||self.continuous.clone().unwrap_or_else(||"rotation".into()))?; }

        for (i, (rot, pos)) in q.iter_mut().zip(t).enumerate() {
            for (k, &b) in self.bones.iter().enumerate() {
                if let Some(c)=&curve {
                    let at=period*i as f64/frames as f64-k as f64*self.delay;
                    let turn=c.sample(if looped{at.rem_euclid(period)}else{at});
                    crate::intent::requested_rotation(&table.rows[b],turn,clip,duration*i as f64/frames as f64)?;
                    rot[b]=quat_mul(rot[b],turn);
                    continue;
                }
                let value = self.value(i, frames, duration, looped, k);
                match self.channel {
                    Channel::Rotation => {
                        let [x, y, z] = value.map(f64::to_radians);
                        let turn=euler(x,y,z).to_quat();
                        crate::intent::requested_rotation(&table.rows[b],turn,clip,duration*i as f64/frames as f64)?;
                        rot[b]=quat_mul(rot[b],turn);
                    }
                    Channel::Translation|Channel::Slide => {
                        crate::intent::requested_translation(&table.rows[b],value,self.channel==Channel::Slide,clip,duration*i as f64/frames as f64)?;
                        pos[b]=add(pos[b],value);
                    }
                    Channel::Pose => {
                        let above=self.under.iter().fold(QID,|q,&u|quat_mul(q,rot[u]));
                        let target=quat_slerp(rot[b],quat_mul(quat_conj(above),self.turn),value[0]);
                        let delta=quat_mul(quat_conj(rot[b]),target);
                        crate::intent::requested_rotation(&table.rows[b],delta,clip,duration*i as f64/frames as f64)?;
                        rot[b]=target;
                    }
                    Channel::Shape | Channel::Glide => {}
                }
            }
        }
        Ok(())
    }

    pub(super) fn translates(&self, bone: usize) -> bool {
        !self.idle() && matches!(self.channel,Channel::Translation|Channel::Slide) && self.bones.contains(&bone)
    }

    pub(super) fn rotates(&self, bone: usize) -> bool {
        !self.idle() && matches!(self.channel, Channel::Rotation | Channel::Pose) && self.bones.contains(&bone)
    }
}

/// No ambiguity at the authoring boundary: implicit/explicit eased tracks
/// retain the old pose-blocking sampler; continuous tracks explicitly opt in.
fn continuous_mode(value: &Value,source:&str) -> Result<bool> {
    match value.get("interpolation") {
        None => Ok(false),
        Some(v) if v=="eased" => Ok(false),
        Some(v) if v=="continuous" => Ok(true),
        Some(v) => anyhow::bail!(Diagnostic::error("motion.interpolation","track",format!("{source}/interpolation"),"interpolation must be eased or continuous",Some(v.clone()),json!({"enum":["eased","continuous"]}))),
    }
}

fn numeric_times(keys:&[[f64;4]]) -> Result<()> {
    ensure!(keys.iter().flatten().all(|v|(*v as f32).is_finite())
        && keys.windows(2).all(|w|w[1][0] as f32>w[0][0] as f32),
        "continuous track keys must be finite and distinguishable in glTF time units");
    Ok(())
}

/// A driver's value at `t`, eased between its keys.
fn eased(curve: &[[f64; 2]], t: f64) -> f64 {
    let i = curve.partition_point(|k| k[0] < t);
    if i == 0 { return curve[0][1]; }
    let a = curve[i - 1];
    curve.get(i).map_or(a[1], |b| a[1] + (b[1] - a[1]) * smooth((t - a[0]) / (b[0] - a[0])))
}
