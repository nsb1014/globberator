//! Composable typed motion operations, compiled onto the exported bone
//! hierarchy as additive local rotations at the bone-track layer.
//!
//! Units: angles in degrees; positions in rest-frame recipe units (y up,
//! z forward, x lateral); times in seconds for a clip authored from tracks,
//! and in cycle phase (0..1) for a clip restyling a base cycle. Bones have no
//! rest rotation, so an axis given in the rest frame is also the bone's local
//! axis, the way bone:NAME.rotation tracks are read.
//!
//! Every op writes a set of bones during [start, end]. Two writes to the same
//! bone at the same time are ambiguous unless one of them is blend "add", or
//! one is blend "override" with a strictly higher priority. Ambiguous writes
//! are rejected with the chain, bone, ops and time interval.
//!
//! Exclusive and add ops compose on top of the base clip's rotation. An
//! override op replaces that rotation over its envelope, so its angles are
//! measured from the rest pose.
use super::animator::Animator;
use super::m3::smooth;
use super::rig::AnimRig;
use anyhow::{bail, ensure, Context, Result};
use gb_core::json as j;
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub const KINDS: &[&str] = &[
    "oscillate", "wave", "twist", "reach", "track", "grip", "compress", "extend", "follow", "swing",
    "plant", "release", "balance", "lock", "hold", "along", "settle",
];
use gb_core::field_fact::{FieldFact, FieldGroup};

const COMMON: &[FieldFact] = &[
    FieldFact::new("op", "Required operation kind. Spineless: hold, plant, release only; all 17 kinds on axial rigs."),
    FieldFact::new("id", "Unique op id string; default op plus zero-based row number."),
    FieldFact::new("start", "Start seconds, >=0 and <=end; default 0 (balance: earliest named swing). Plant/release use at."),
    FieldFact::new("end", "End seconds, >=start and <=clip length; default clip length (balance: latest named swing). Plant/release use at."),
    FieldFact::new("ramp", "Nonnegative fade-in/out duration in seconds; default 0. A hold with weight <1-1e-9 or no positive full-strength interval is partial, unmeasured. Firm hold boundaries between keys also use the neighboring key on either side unless a rival hold occupies it."),
    FieldFact::new("weight", "Strength 0..1; default 1."),
    FieldFact::new("blend", "exclusive (default), add, or override. Overlapping bone writes need add or higher-priority override; hold/settle require exclusive."),
    FieldFact::new("priority", "Integer override priority; default 0."),
    FieldFact::with_example("after", "One op id or array of ids; acyclic dependencies. Start must be at or after each named op's end.", r#"["first","second"]"#),
    FieldFact::new("ease", "smooth (default) or linear; envelope and hold-path interpolation."),
];
const CHAIN: FieldFact = FieldFact::with_example("chain", "Required spine, bone:NAME, limb key/uid (uid may expand both sides), or ordered direct-child bone names. Scene root excluded.", r#"["tail","tail_1"]"#);
const AXIS: FieldFact = FieldFact::new("axis", "Default automatic bend axis; x/pitch, y/yaw, z/roll, bend, side, twist, or a nonzero [x,y,z] vector normalized in rest axes.");
const WAVE: &[FieldFact] = &[
    CHAIN, AXIS,
    FieldFact::new("amp", "Amplitude degrees; default 10."),
    FieldFact::new("bias", "Offset degrees; default 0."),
    FieldFact::new("cycles", "Cycles across op interval; default 1; exclusive with period. Noninteger cycles can warn at loop seam."),
    FieldFact::new("period", "Positive seconds per cycle; exclusive with cycles."),
    FieldFact::new("phase", "Phase offset in cycles; default 0."),
    FieldFact::new("wavelength", "Positive chain lengths per wave cycle, default 1. Accepted but unused by oscillate (no lag)."),
    FieldFact::new("growth", "End-to-root amplitude multiplier; default 1."),
];
const TWIST: &[FieldFact] = &[
    CHAIN,
    FieldFact::new("angle", "Total twist degrees; default 30."),
    FieldFact::new("distribution", "even (default), root or tip weighting of total angle across chain."),
];
const REACH: &[FieldFact] = &[
    FieldFact::new("limb", "Required exact limb key."),
    FieldFact::with_example("target", "Required rest-frame position [x,y,z] in recipe units; measured residual if unreachable.", "[0.2,0.1,0]"),
    FieldFact::new("iterations", "CCD iterations; numeric cast to usize, default 24."),
];
const TRACK: &[FieldFact] = &[
    FieldFact::new("bone", "Required exact bone name, not scene root."),
    FieldFact::new("target", "Required [x,y,z] rest-frame recipe-unit position; not bone head."),
    FieldFact::new("aim", "Axis alias or normalized nonzero vector, as axis on wave; default longitudinal bone direction."),
    FieldFact::new("maxDeg", "Maximum turn in degrees; default 75; larger requests are clamped and reported."),
];
const BEND: &[FieldFact] = &[
    FieldFact::new("limb", "Required limb key or uid (both sides). Inner joints bend toward their applicable limits or straight pose."),
    FieldFact::new("amount", "Fraction from rest bend toward target 0..1; default 1."),
    FieldFact::new("unlimitedDeg", "Fallback bend degrees where no joint limit; default 40. Extend targets straight instead. Actual joint authority still applies."),
];
const FOLLOW: &[FieldFact] = &[
    CHAIN,
    FieldFact::new("source", "Required source op id; cannot follow itself or form dependency cycle."),
    FieldFact::new("bone", "Optional exact source bone name; default first bone written by source op."),
    FieldFact::new("delay", "Nonnegative seconds per successive bone; default 0.08 (first bone delayed once)."),
    FieldFact::new("gain", "Nonnegative multiplier per successive bone; default 0.8 (powers of gain)."),
];
const SWING: &[FieldFact] = &[
    FieldFact::new("limb", "Required exact limb key; start < end. Bend pulse toward greater bend, with plan footup/down events."),
    FieldFact::new("lift", "Fraction of deeper bend; default 0.5."),
];
const CONTACT: &[FieldFact] = &[
    FieldFact::new("limb", "Required exact leg support key; spineless needs declared heel/toe contacts. Plant/release alternate. Plant verifies the baked support marker (lowest contacting skin for declared floor support): absolute height <1% of leg length and horizontal drift <=5% of leg length; violation or no sampled keys gives motion.plantNotPlanted, motion.plantDrift or motion.plantNoSamples. This is not a solver."),
    FieldFact::new("at", "Required time seconds 0..clip length; replaces start/end. Plant lasts until release or clip end (may wrap a loop or cover a cycle). Only verified plant/release produce footdown/footup events; unmarked support is unknown."),
];
const BALANCE: &[FieldFact] = &[
    FieldFact::with_example("swings", "Required nonempty list of swing op ids; all must name actual swing ops.", r#"["swing_L"]"#),
    FieldFact::new("amount", "Total lean degrees away from named swing side; default 6."),
    FieldFact::new("chain", "As chain on wave, but default spine."),
];
const LOCK: &[FieldFact] = &[CHAIN];
const ALONG: &[FieldFact] = &[
    FieldFact::new("chain", "As chain on wave; at least two bones, noncoincident consecutive joints."),
    FieldFact::with_example("path", "Static curve, at least two finite [x,y,z] recipe-unit points with distinct neighbors; exclusive with keys.", "[[0,0,0],[0.1,0,0.1]]"),
    FieldFact::with_example("keys", "Nonempty time-keyed curves with strictly increasing times in seconds; each curve follows path rules. Exclusive with path.", "[[0,[[0,0,0],[0.1,0,0]]],[1,[[0,0,0],[0,0.1,0]]]]"),
    FieldFact::new("repeat", "Boolean default false. Repeated curve must have distinct endpoints; repeat cost bounded to 100000 fine path pieces."),
    FieldFact::new("cycles", "Cycles through path during op interval, default 0; nonzero requires repeat:true. Loop closure needs whole cycles and matching paths."),
];
const HOLD: &[FieldFact] = &[
    FieldFact::new("limb", "One exact limb key or unambiguous uid; solver moves its chain within joint limits without stretching. Exclusive with bone. Firm position is measured at saved keys, midpoints and firm boundaries; reached means error <=1% of limb length, otherwise missedHolds."),
    FieldFact::new("bone", "One bone name, optional bone: prefix; rigid carry with declared authority, not scene root or native glide/slide actuator. Exclusive with limb."),
    FieldFact::new("to", "Required scene (fixed place), scene:NAME (finite reference object, needs positive metresPerUnit), skin, skin:PART, bone:NAME, or unambiguous limb key (terminal). Cannot target descendant moved by held chain. Dependent holds run in order; cycles refused. Does not prevent clipping or close fingers."),
    FieldFact::with_example("at", "Default captures starting grip place; bone/limb targets retain the starting offset, not snap to their origin. [x,y,z] or [[seconds,x,y,z],...] in grounded rest-frame recipe units after floor lift; increasing times within clip. Use pre-cage coordinates on skin/bone/limb; they follow cages, while scene stays fixed. Finite scene:NAME instead requires {face,point}. Smooth bounded interpolation, or linear with ease. Compatible full-weight full-loop paths without explicit ease join through matching endpoints (scene includes travel); looping sliding holds bake at least 65 keys.", "[[0,0,0,0],[1,0.1,0,0]]"),
    FieldFact::new("point", "Optional grounded rest-frame [x,y,z] grip point in recipe units after floor lift, before cages; the point follows cages. Not a bone-local offset. Default terminal or carried bone place, or sole for leg on skin/finite scene."),
    FieldFact::new("turn", "Boolean or sole. true preserves captured target-relative facing, not a new absolute direction; carried bone always preserves it. Default sole alignment for leg on finite scene if no explicit point/turn, otherwise false. sole requires leg on finite scene. reached is position-only; facingReached is advisory (<=0.01 rad, about 0.57 degrees), null if unmeasured."),
    FieldFact::new("gap", "Finite recipe-unit offset, default 0; skin/skin:PART only."),
];
const SETTLE: &[FieldFact] = &[
    FieldFact::new("on", "Pad name or array of pad names; default all declared pads; pads required."),
    FieldFact::new("press", "Fraction of pad depth, 0..1; default 0.5; exclusive blend only."),
    FieldFact::new("tilt", "Boolean; default false. Allow body tilt while settling."),
];
const VARIANTS: &[FieldFact] = &[
    FieldFact::new("oscillate", "Axial only; Same-phase authored sinusoidal rotations."),
    FieldFact::new("wave", "Axial only; Authored sinusoidal rotations with chain phase lag."),
    FieldFact::new("twist", "Axial only; Distribute total twist along chain."),
    FieldFact::new("reach", "Axial only; Solve limb toward rest-frame point."),
    FieldFact::new("track", "Axial only; Aim a named bone toward rest-frame point."),
    FieldFact::new("grip", "Axial only; Bend inner joints toward upper limits."),
    FieldFact::new("compress", "Axial only; Bend inner joints toward greater absolute limit."),
    FieldFact::new("extend", "Axial only; Bend inner joints toward straight, within limits."),
    FieldFact::new("follow", "Axial only; Delayed, scaled source-op rotation; spineless use authored bone track chain and delay instead."),
    FieldFact::new("swing", "Axial only; Timed bend pulse, not automatic gait."),
    FieldFact::new("plant", "Mark start of a measured support interval; axial or spineless."),
    FieldFact::new("release", "Mark end of a measured support interval; axial or spineless."),
    FieldFact::new("balance", "Axial only; Author lean tied to explicit swing ops."),
    FieldFact::new("lock", "Axial only; Keep a chain free of secondary spring rotation."),
    FieldFact::new("hold", "Keep grip/carry on target after other motion; axial or spineless."),
    FieldFact::new("along", "Axial only; Fit a chain to authored static or time-keyed curves."),
    FieldFact::new("settle", "Axial only; Rest body against declared pads."),
];
fn specific_fields(kind: &str) -> &'static [FieldFact] {
    match kind {
        "oscillate" | "wave" => WAVE, "twist" => TWIST,
        "reach" => REACH, "track" => TRACK, "grip" | "compress" | "extend" => BEND,
        "follow" => FOLLOW, "swing" => SWING, "plant" | "release" => CONTACT,
        "balance" => BALANCE, "lock" => LOCK, "along" => ALONG, "hold" => HOLD, "settle" => SETTLE,
        _ => &[],
    }
}

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    // The parser checks COMMON and specific_fields below, so accepted
    // keys and lookup facts cannot drift into two independent tables.
    let mut groups = vec![FieldGroup::new("motion.clips.ops", COMMON),
        FieldGroup::new("motion.clips.ops", VARIANTS),
        FieldGroup::new("motion.clips.ops.op", VARIANTS)];
    for (kind, parent) in [
        ("oscillate", "motion.clips.ops.oscillate"), ("wave", "motion.clips.ops.wave"),
        ("twist", "motion.clips.ops.twist"), ("reach", "motion.clips.ops.reach"),
        ("track", "motion.clips.ops.track"), ("grip", "motion.clips.ops.grip"),
        ("compress", "motion.clips.ops.compress"), ("extend", "motion.clips.ops.extend"),
        ("follow", "motion.clips.ops.follow"), ("swing", "motion.clips.ops.swing"),
        ("plant", "motion.clips.ops.plant"), ("release", "motion.clips.ops.release"),
        ("balance", "motion.clips.ops.balance"), ("lock", "motion.clips.ops.lock"),
        ("hold", "motion.clips.ops.hold"), ("along", "motion.clips.ops.along"),
        ("settle", "motion.clips.ops.settle"),
    ] {
        groups.push(FieldGroup::new(parent, specific_fields(kind)));
        groups.push(FieldGroup::new(parent, COMMON));
    }
    groups.extend(crate::environment::field_groups());
    groups
}

#[cfg(test)]
mod field_tests {
    use super::*;
    #[test]
    fn every_accepted_op_key_has_a_fact() {
        assert_eq!(VARIANTS.iter().map(|f| f.key).collect::<Vec<_>>().as_slice(), KINDS);
        let groups = field_groups();
        for &kind in KINDS {
            let parent = format!("motion.clips.ops.{kind}");
            let fields: Vec<_> = groups.iter().filter(|g| g.parent == parent).flat_map(|g| g.fields).collect();
            assert_eq!(fields.len(), specific_fields(kind).len() + COMMON.len());
            let mut names = std::collections::BTreeSet::new();
            for f in fields {
                assert!(names.insert(f.key), "{kind}: duplicate {}", f.key);
                assert!(!f.fact.is_empty());
                if let Some(example) = f.example { serde_json::from_str::<Value>(example).unwrap(); }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Blend {
    Exclusive,
    Add,
    Override,
}

/// What one op writes to one bone.
#[derive(Clone)]
enum Value1 {
    /// Angle (degrees) about a fixed local axis: bias + amp * sin(2π(cycles*u + phase)) * gain.
    Wave { axis: V3, amp: f64, bias: f64, cycles: f64, phase: f64 },
    /// A fixed rotation reached through the envelope.
    Fixed(Quat),
    /// The rotation of another op's bone, delayed.
    Follow { source: usize, bone: usize, delay: f64, gain: f64 },
    /// One bone of a chain that lies along a curve.
    Along { on: Arc<super::along::Along>, k: usize },
    /// A swing pulse: angle * sin(π s) about the axis over the window.
    Pulse { axis: V3, angle: f64 },
}

#[derive(Clone)]
struct Write {
    bone: usize,
    value: Value1,
}

pub struct Op {
    pub id: String,
    pub kind: String,
    pub start: f64,
    pub end: f64,
    pub(super) ramp: f64,
    pub(super) weight: f64,
    pub blend: Blend,
    pub priority: i64,
    pub after: Vec<String>,
    pub(super) linear: bool,
    writes: Vec<Write>,
    /// Bones a lock op keeps free of secondary motion (no rotation of its own).
    pub locks: Vec<usize>,
    pub chain: String,
    /// What a hold op keeps in place, solved after everything else.
    pub(super) hold: Option<super::hold::Hold>,
    /// The pads a settle op brings to rest on the ground.
    pub(super) settle: Option<super::settle::Settle>,
}

impl Op {
    /// Whether the op writes a bone for which `f` holds.
    pub fn writes_any(&self, f: impl Fn(usize) -> bool) -> bool {
        self.writes.iter().any(|w| f(w.bone))
    }
    /// Whether the op is inside its interval at cycle phase `ph`
    /// (`duration` converts for ops timed in seconds).
    pub fn active(&self, ph: f64, duration: f64, phase: bool) -> bool {
        let t = if phase { ph } else { ph * duration };
        (self.start..=self.end).contains(&t)
    }
}

pub struct Compiled {
    pub ops: Vec<Op>,
    /// Indices into ops in dependency order.
    order: Vec<usize>,
    pub phase: bool,
    pub length: f64,
    pub events: Vec<Value>,
    pub report: Value,
    /// Ambiguous writes as findings (also an error from `compile`).
    pub conflicts: Vec<Value>,
}

fn chain_label(rig: &AnimRig, bone: usize) -> String {
    for l in &rig.limbs {
        if l.bones.contains(&bone) {
            return l.key.clone();
        }
    }
    if rig.spine.contains(&bone) {
        return "spine".into();
    }
    rig.names[bone].clone()
}

fn mirror_axis(a: V3) -> V3 {
    [a[0], -a[1], -a[2]]
}

fn named_axis(v: &Value, path: &str) -> Result<Option<V3>> {
    Ok(match v {
        Value::Null => None,
        Value::String(s) => Some(match s.as_str() {
            "x" | "pitch" => [1., 0., 0.],
            "y" | "yaw" => [0., 1., 0.],
            "z" | "roll" => [0., 0., 1.],
            "bend" | "side" | "twist" => return Ok(None),
            _ => bail!("{path}.axis: use x, y, z, pitch, yaw, roll, bend, side, twist or [x, y, z]"),
        }),
        Value::Array(_) => {
            let a: V3 = serde_json::from_value(v.clone()).with_context(|| format!("{path}.axis: expected [x, y, z]"))?;
            ensure!(len(a) > 1e-9, "{path}.axis: expected a nonzero vector");
            Some(norm(a))
        }
        _ => bail!("{path}.axis: expected a name or [x, y, z]"),
    })
}

/// Bones of a chain, each with its limb (for per-limb axes) and whether it is the right side.
fn resolve_chain(rig: &AnimRig, parents: &[Option<usize>], v: &Value, path: &str) -> Result<Vec<(Vec<usize>, Option<usize>)>> {
    let index = |n: &str| -> Result<usize> {
        let i = rig.names.iter().position(|s| s == n).ok_or_else(|| gb_core::diagnostic::Diagnostic::error("motion.unknownBone",n,path,"unknown bone in motion chain",Some(json!(n)),json!({"enum":rig.names})))?;
        ensure!(i != 0, "{path}: the scene root is reserved for root motion");
        Ok(i)
    };
    match v {
        Value::String(s) if s == "spine" => {
            ensure!(!rig.spine.is_empty(), "{path}: the rig has no spine");
            Ok(vec![(rig.spine.clone(), None)])
        }
        Value::String(s) if s.starts_with("bone:") => Ok(vec![(vec![index(&s[5..])?], None)]),
        Value::String(s) => {
            let found: Vec<_> = rig
                .limbs
                .iter()
                .enumerate()
                .filter(|(_, l)| l.key == *s || l.uid == *s)
                .map(|(i, l)| (l.bones.clone(), Some(i)))
                .collect();
            if found.is_empty() {
                let mut ks: Vec<&str> = rig.limbs.iter().map(|l| l.key.as_str()).collect();
                ks.sort();
                ks.dedup();
                bail!(gb_core::diagnostic::Diagnostic::error("motion.unknownChain","motion",path,"unknown chain",Some(json!(s)),json!({"oneOf":[{"enum":ks},{"const":"spine"},{"pattern":"bone:NAME"},{"type":"array","items":{"type":"string"}}]})));
            }
            Ok(found)
        }
        Value::Array(rows) => {
            let mut bones = vec![];
            for r in rows {
                let b = index(r.as_str().with_context(|| format!("{path}: expected bone names"))?)?;
                if let Some(&prev) = bones.last() {
                    ensure!(parents[b] == Some(prev), "{path}: {:?} must be a direct child of {:?}", rig.names[b], rig.names[prev]);
                }
                bones.push(b);
            }
            ensure!(!bones.is_empty(), "{path}: empty chain");
            Ok(vec![(bones, None)])
        }
        _ => bail!("{path}: expected spine, bone:NAME, a limb key or [bone, ...]"),
    }
}

/// Bend reference per bone of a limb: (bone, axis, rest bend, limits) for inner joints.
/// A bend joint: bone, local bend axis (none for a straight chain), rest bend
/// in degrees and the authored limits.
pub type Bend = (usize, Option<V3>, f64, Option<(f64, f64)>);

pub fn bends(rig: &AnimRig, li: usize) -> Vec<Bend> {
    let l = &rig.limbs[li];
    let refs = Animator::bend_references(&l.joints, l);
    let mut out = vec![];
    for k in 1..l.joints.len().saturating_sub(1) {
        let (inc, outv) = (sub(l.joints[k], l.joints[k - 1]), sub(l.joints[k + 1], l.joints[k]));
        let mut axis = refs.get(k - 1).copied().flatten();
        if axis.is_none() {
            let c = cross(inc, outv);
            if len(c) > 1e-9 * len(inc) * len(outv) {
                axis = Some(norm(c));
            } else if let Some(Some(a)) = l.joint_axes.get(k - 1) {
                let r = sub(*a, scale(norm(outv), dot(*a, norm(outv))));
                if len(r) > 1e-9 {
                    axis = Some(norm(r));
                }
            }
        }
        let mut rest = dot(norm(inc), norm(outv)).clamp(-1., 1.).acos().to_degrees();
        if let Some(a) = axis {
            if dot(cross(inc, outv), a) < 0. {
                rest = -rest;
            }
        }
        if let Some(Some(h)) = l.hinges.get(k - 1) { rest = super::bend_about(*h, inc, outv).to_degrees(); }
        out.push((l.bones[k], axis, rest, l.joint_limits.get(k - 1).copied().flatten()));
    }
    out
}

fn along(rig: &AnimRig, parents: &[Option<usize>], b: usize) -> V3 {
    let child = (0..rig.names.len()).find(|&c| parents[c] == Some(b));
    let d = match child {
        Some(c) => sub(rig.rest[c], rig.rest[b]),
        None => parents[b].map_or([0., 0., 1.], |p| sub(rig.rest[b], rig.rest[p])),
    };
    if len(d) < 1e-9 {
        [0., 0., 1.]
    } else {
        norm(d)
    }
}

fn per_bone_axis(rig: &AnimRig, parents: &[Option<usize>], name: &Value, fixed: Option<V3>, b: usize, li: Option<usize>, right: bool) -> V3 {
    if let Some(a) = fixed {
        return if right { mirror_axis(a) } else { a };
    }
    let along = along(rig, parents, b);
    // A bone named on its own still bends about its limb's hinge.
    let li = li.or_else(|| rig.limbs.iter().position(|l| l.bones.contains(&b)));
    let bend = li
        .and_then(|li| bends(rig, li).into_iter().find(|x| x.0 == b).and_then(|x| x.1))
        .unwrap_or_else(|| {
            let r = if along[1].abs() < 0.9 { [0., 1., 0.] } else { [0., 0., 1.] };
            norm(cross(along, r))
        });
    match name.as_str() {
        Some("twist") => along,
        Some("side") => norm(cross(along, bend)),
        _ => bend,
    }
}

impl Op {
    pub(super) fn envelope(&self, t: f64, phase: bool) -> f64 {
        let (a, b) = (self.start, self.end);
        let inside = if phase && b - a >= 1. - 1e-9 {
            true
        } else if phase {
            let x = (t - a).rem_euclid(1.);
            x <= (b - a).rem_euclid(1.) + 1e-12
        } else {
            t >= a - 1e-12 && t <= b + 1e-12
        };
        if !inside {
            return 0.;
        }
        if self.ramp <= 0. || (phase && b - a >= 1. - 1e-9) {
            return self.weight;
        }
        let x = if phase { (t - a).rem_euclid(1.) } else { t - a };
        let span = if phase { (b - a).rem_euclid(1.).max(1e-9) } else { (b - a).max(1e-9) };
        let e = (x / self.ramp).min((span - x) / self.ramp).clamp(0., 1.);
        self.weight * if self.linear { e } else { smooth(e) }
    }
    /// The envelope of a pose the clip can start or end in: it has no ramp where
    /// the op begins with the clip, or runs to its end.
    pub(super) fn resting(&self, t: f64, phase: bool, looped: bool, full: f64) -> f64 {
        let (first, last) = (self.start <= 1e-9, self.end >= full - 1e-9);
        if phase || (looped && first != last) || t < self.start - 1e-9 || t > self.end + 1e-9 { return self.envelope(t, phase); }
        if first && last { return self.weight; }
        let near = if first { self.end - self.ramp } else { self.start + self.ramp };
        if first && t < near || last && t > near { self.weight } else { self.envelope(t, phase) }
    }
    fn local(&self, t: f64, phase: bool) -> f64 {
        let span = if phase && self.end - self.start >= 1. - 1e-9 { 1. } else if phase { (self.end - self.start).rem_euclid(1.) } else { self.end - self.start };
        let x = if phase { (t - self.start).rem_euclid(1.) } else { t - self.start };
        (x / span.max(1e-9)).clamp(0., 1.)
    }
}

impl Compiled {
    /// Whether two ops are ever active at once.
    pub(super) fn together(&self, a: usize, b: usize) -> bool {
        let w = |i: usize| (self.ops[i].start, self.ops[i].end);
        overlaps(w(a), w(b), self.phase).is_some()
    }

    fn value(&self, oi: usize, w: &Write, t: f64, depth: usize) -> Quat {
        let op = &self.ops[oi];
        let e = op.envelope(t, self.phase);
        if e <= 0. || depth > 16 {
            return QID;
        }
        let u = op.local(t, self.phase);
        let q = match &w.value {
            Value1::Wave { axis, amp, bias, cycles, phase } => {
                let a = bias + amp * (2. * std::f64::consts::PI * (cycles * u + phase)).sin();
                quat_axis_angle(*axis, (a * e).to_radians())
            }
            Value1::Pulse { axis, angle } => {
                quat_axis_angle(*axis, (angle * (std::f64::consts::PI * u).sin() * e).to_radians())
            }
            Value1::Fixed(q) => quat_slerp(QID, *q, e),
            Value1::Along { on, k } => quat_slerp(QID, on.fit(t, u).turns[*k], e),
            Value1::Follow { source, bone, delay, gain } => {
                let src = &self.ops[*source];
                let at = if self.phase { (t - delay).rem_euclid(1.) } else { t - delay };
                let mut q = QID;
                for sw in src.writes.iter().filter(|x| x.bone == *bone) {
                    q = quat_mul(q, self.value(*source, sw, at, depth + 1));
                }
                quat_slerp(QID, q, gain * e)
            }
        };
        quat_normalize(q)
    }

    /// The resolved local rotation offset of one bone at time t.
    pub fn sample(&self, bone: usize, t: f64) -> Quat {
        self.resolve(bone, t).0
    }

    /// The offset, and how much of the base clip's rotation the winning
    /// override replaces (its envelope; 0 without an override).
    fn resolve(&self, bone: usize, t: f64) -> (Quat, f64) {
        let mut active: Vec<(usize, &Write)> = vec![];
        for &oi in &self.order {
            for w in self.ops[oi].writes.iter().filter(|w| w.bone == bone) {
                if self.ops[oi].envelope(t, self.phase) > 0. {
                    active.push((oi, w));
                }
            }
        }
        let top = active
            .iter()
            .filter(|(oi, _)| self.ops[*oi].blend == Blend::Override)
            .map(|(oi, _)| self.ops[*oi].priority)
            .max();
        let mut q = QID;
        let mut fade: f64 = 0.;
        for (oi, w) in active {
            let op = &self.ops[oi];
            let keep = match (top, op.blend) {
                (None, _) => true,
                (Some(p), Blend::Override) => op.priority == p,
                (Some(p), Blend::Add) => op.priority >= p,
                (Some(_), Blend::Exclusive) => false,
            };
            if keep {
                if op.blend == Blend::Override {
                    fade = fade.max(op.envelope(t, self.phase));
                }
                q = quat_mul(q, self.value(oi, w, t, 0));
            }
        }
        (q, fade.min(1.))
    }

    /// Bones secondary motion must leave alone: every bone an op writes
    /// ("typed op") and every bone a lock op names ("lock").
    pub fn locked(&self) -> Vec<(usize, &'static str)> {
        let mut out: Vec<(usize, &'static str)> = vec![];
        for o in &self.ops {
            out.extend(o.locks.iter().map(|&b| (b, "lock")));
            out.extend(o.writes.iter().map(|w| (w.bone, "typed op")));
        }
        out
    }

    pub fn bones(&self) -> Vec<usize> {
        let mut b: Vec<usize> = self.ops.iter().flat_map(|o| o.writes.iter().map(|w| w.bone)).collect();
        b.sort();
        b.dedup();
        b
    }

    /// Post-multiply every frame's local rotation, like bone:NAME.rotation tracks.
    pub fn apply_checked(&self,duration:f64,q:&mut[Vec<Quat>],table:&gb_rig::joint_limits::JointTable,clip:&str)->Result<()> {
        let period=if self.phase{1.}else{duration};
        let frames=q.len().saturating_sub(1).max(1);
        let bones=self.bones();
        // Typed amplitudes can alias all the baked endpoints (e.g. an
        // intentional complete pulse). Check true requested nonzero sweeps
        // before priority resolution hides them on a zero-range joint.
        for op in &self.ops{
            if op.weight<=0.{continue;}
            for w in &op.writes{
                let row=&table.rows[w.bone];
                if !crate::intent::zero_rotation(row){continue;}
                let sweep=match &w.value{
                    Value1::Wave{amp,..}=>amp.abs()>1e-6,
                    Value1::Pulse{angle,..}=>angle.abs()>1e-6,
                    _=>false,
                };
                ensure!(!sweep,crate::intent::refusal(row,crate::intent::rotation_path(row),"typed op requests nonzero sweep with zero allowed rotation",json!({"clip":clip,"op":op.id,"sweepDegrees":match &w.value{Value1::Wave{amp,..}=>*amp,Value1::Pulse{angle,..}=>*angle,_=>0.}}),json!({"properties":{"sweepDegrees":{"minimum":-1e-6,"maximum":1e-6}}})));
            }
        }
        for (i,rot) in q.iter_mut().enumerate(){
            let time=period*i as f64/frames as f64;
            let seconds=duration*i as f64/frames as f64;
            for &b in &bones{
                let row=&table.rows[b];
                if crate::intent::zero_rotation(row){
                    for (oi,op) in self.ops.iter().enumerate(){
                        for w in op.writes.iter().filter(|w|w.bone==b){
                            crate::intent::requested_rotation(row,self.value(oi,w,time,0),clip,seconds)?;
                        }
                    }
                }
                let (delta,fade)=self.resolve(b,time);
                let base=if fade>0.{quat_slerp(rot[b],QID,fade)}else{rot[b]};
                let target=quat_mul(base,delta);
                crate::intent::requested_rotation(row,quat_mul(quat_conj(rot[b]),target),clip,seconds)?;
                rot[b]=target;
            }
        }
        Ok(())
    }
}

fn overlaps(a: (f64, f64), b: (f64, f64), phase: bool) -> Option<(f64, f64)> {
    if phase {
        // Compare on the circle: unwrap each window from its start.
        let full = |w: (f64, f64)| w.1 - w.0 >= 1. - 1e-9;
        if full(a) && full(b) {
            return Some((0., 1.));
        }
        if full(a) {
            return Some(b);
        }
        if full(b) {
            return Some(a);
        }
        for shift in [-1., 0., 1.] {
            let (a0, a1) = (a.0, a.0 + (a.1 - a.0).rem_euclid(1.));
            let (b0, b1) = (b.0 + shift, b.0 + shift + (b.1 - b.0).rem_euclid(1.));
            let (lo, hi) = (a0.max(b0), a1.min(b1));
            if hi > lo + 1e-9 {
                return Some((lo.rem_euclid(1.), hi.rem_euclid(1.)));
            }
        }
        None
    } else {
        let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
        (hi > lo + 1e-9).then_some((lo, hi))
    }
}

/// Bone rotation writes by hand-authored bone tracks: (key, bones, interval).
fn raw_writes(rig: &AnimRig, spec: &Value, phase: bool) -> Vec<(String, usize, (f64, f64))> {
    let mut out = vec![];
    let field = if phase { "overlay" } else { "tracks" };
    for (k, v) in spec[field].as_object().into_iter().flatten() {
        let Some(name) = k.strip_prefix("bone:").and_then(|n| n.strip_suffix(".rotation")) else { continue };
        let Some(b) = rig.names.iter().position(|s| s == name) else { continue };
        let (keys, chain, delay) = match v {
            Value::Object(o) => (o.get("keys").cloned().unwrap_or_default(), o.get("chain").cloned(), j::f(v, "delay", 0.)),
            _ => (v.clone(), None, 0.),
        };
        let rows = j::rows(&keys);
        let (Some(first), Some(last)) = (rows.first().map(|r| r[0]), rows.last().map(|r| r[0])) else { continue };
        let mut bones = vec![b];
        for c in chain.as_ref().and_then(Value::as_array).into_iter().flatten() {
            if let Some(i) = c.as_str().and_then(|n| rig.names.iter().position(|s| s == n)) {
                bones.push(i);
            }
        }
        for (i, bone) in bones.into_iter().enumerate() {
            let shift = delay * i as f64;
            // A single key holds for the whole clip.
            let window = if rows.len() == 1 { (0., if phase { 1. } else { f64::INFINITY }) } else { (first + shift, last + shift) };
            out.push((format!("{field}.{k}"), bone, window));
        }
    }
    out
}

fn ccd(rig: &AnimRig, li: usize, target: V3, iterations: usize) -> (Vec<(usize, Quat)>, f64) {
    let l = &rig.limbs[li];
    let n = l.bones.len();
    let limits = bends(rig, li);
    let mut pts: Vec<V3> = l.joints.clone();
    let mut world: Vec<Quat> = vec![QID; n];
    let mut bend: HashMap<usize, f64> = HashMap::new();
    for _ in 0..iterations {
        for k in (0..n.saturating_sub(1)).rev() {
            let effector = pts[n - 1];
            let (to_e, to_t) = (sub(effector, pts[k]), sub(target, pts[k]));
            if len(to_e) < 1e-9 || len(to_t) < 1e-9 {
                continue;
            }
            let limited = limits.iter().find(|x| x.0 == l.bones[k]).filter(|x| x.1.is_some() && x.3.is_some());
            let r = if let Some(&(_, Some(axis0), rest, Some((lo, hi)))) = limited {
                // The hinge axis turns with the bones above it.
                let axis = if k > 0 { quat_rotate(world[k - 1], axis0) } else { axis0 };
                let pe = sub(to_e, scale(axis, dot(to_e, axis)));
                let pt = sub(to_t, scale(axis, dot(to_t, axis)));
                if len(pe) < 1e-9 || len(pt) < 1e-9 {
                    continue;
                }
                let mut a = dot(cross(pe, pt), axis).atan2(dot(pe, pt)).to_degrees();
                let cur = *bend.get(&k).unwrap_or(&0.);
                a = (rest + cur + a).clamp(lo, hi) - rest - cur;
                bend.insert(k, cur + a);
                quat_axis_angle(axis, a.to_radians())
            } else {
                quat_from_unit_vectors(norm(to_e), norm(to_t))
            };
            for i in k + 1..n {
                pts[i] = add(pts[k], quat_rotate(r, sub(pts[i], pts[k])));
            }
            for w in world.iter_mut().skip(k) {
                *w = quat_normalize(quat_mul(r, *w));
            }
        }
    }
    let residual = len(sub(pts[n - 1], target));
    let mut out = vec![];
    for k in 0..n.saturating_sub(1) {
        let parent = if k == 0 { QID } else { world[k - 1] };
        out.push((l.bones[k], quat_normalize(quat_mul(quat_conj(parent), world[k]))));
    }
    (out, residual)
}

/// Compile `spec.ops`. `phase`: times are cycle phase (a base clip). `length`:
/// the clip length in its time unit. `looped` controls periodic evaluation.
pub fn compile(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value, phase: bool, length: f64, looped: bool) -> Result<Option<Compiled>> {
    let Some(rows) = spec.get("ops") else { return Ok(None) };
    let rows = rows.as_array().with_context(|| format!("motion.clips.{clip}.ops: expected an array"))?;
    let scene=crate::environment::Environment::new(clip,spec)?;
    let mut ops: Vec<Op> = vec![];
    let mut clamps = vec![];
    let mut paths = vec![];
    let mut events = vec![];
    let unit = if phase { "phase" } else { "s" };
    // Ids first so follow and balance may name later ops.
    let ids: Vec<String> = rows.iter().enumerate().map(|(i, r)| j::s(r, "id").map(str::to_owned).unwrap_or_else(|| format!("op{i}"))).collect();
    for (i, id) in ids.iter().enumerate() {
        ensure!(!ids[..i].contains(id), "motion.clips.{clip}.ops: duplicate id {id:?}");
    }
    for (i, r) in rows.iter().enumerate() {
        let path = format!("motion.clips.{clip}.ops[{i}]");
        let source=format!("/motion/clips/{}/ops/{i}",gb_core::diagnostic::pointer(clip));
        let bad=|code:&'static str,field:&str,message:&str,received:Value,allowed:Value|gb_core::diagnostic::Diagnostic::error(code,&ids[i],format!("{source}{field}"),message,Some(received),allowed);
        let kind = j::s(r, "op").with_context(|| format!("{path}.op: expected one of {}", KINDS.join(", ")))?;
        ensure!(KINDS.contains(&kind), "{path}.op: unknown op {kind:?}; ops: {}", KINDS.join(", "));
        let allowed = specific_fields(kind);
        for k in r.as_object().with_context(|| format!("{path}: expected an object"))?.keys() {
            ensure!(COMMON.iter().chain(allowed).any(|f| f.key == k.as_str()),bad("motion.opField",&format!("/{}",gb_core::diagnostic::pointer(k)),"unknown operation field",json!(k),json!({"enum":COMMON.iter().chain(allowed).map(|f|f.key).collect::<Vec<_>>() })));
        }
        let full = if phase { 1. } else { length };
        let mut start = j::f(r, "start", 0.);
        let mut end = j::f(r, "end", full);
        if matches!(kind, "plant" | "release") {
            let at = j::fo(r, "at").with_context(|| format!("{path}.at: expected a time in {unit}"))?;
            start = at;
            end = at;
        }
        ensure!(start.is_finite() && end.is_finite() && start >= 0., "{path}: start and end must be finite and nonnegative ({unit})");
        ensure!(phase || end >= start, "{path}: end {end} is before start {start}");
        ensure!(!phase || (start <= 1. && end <= 1.), "{path}: phase times must be in 0..1");
        ensure!(phase || end <= length + 1e-9,bad("motion.opEnd","/end","op ends after clip duration",json!(end),json!({"maximum":length+1e-9})));
        let ramp = j::f(r, "ramp", 0.);
        let weight = j::f(r, "weight", 1.);
        ensure!((0. ..=1.).contains(&weight), "{path}.weight: expected 0..1");
        ensure!(ramp >= 0., "{path}.ramp: expected a nonnegative duration");
        let blend = match j::s(r, "blend").unwrap_or("exclusive") {
            "exclusive" => Blend::Exclusive,
            "add" => Blend::Add,
            "override" => Blend::Override,
            b => bail!("{path}.blend: unknown blend {b:?}; use exclusive, add or override"),
        };
        let priority = r.get("priority").map_or(Ok(0), |p| p.as_i64().with_context(|| format!("{path}.priority: expected an integer")))?;
        let after: Vec<String> = match r.get("after") {
            None => vec![],
            Some(Value::String(s)) => vec![s.clone()],
            Some(v) => serde_json::from_value(v.clone()).with_context(|| format!("{path}.after: expected op ids"))?,
        };
        for a in &after {
            ensure!(ids.contains(a), "{path}.after: no op {a:?}");
        }
        let linear = match j::s(r, "ease").unwrap_or("smooth") {
            "smooth" => false,
            "linear" => true,
            e => bail!("{path}.ease: unknown easing {e:?}; use smooth or linear"),
        };
        let mut writes = vec![];
        let mut locks: Vec<usize> = vec![];
        let mut hold = None;
        let mut settle = None;
        let mut label = String::new();
        let mut deps = after.clone();
        match kind {
            "oscillate" | "wave" => {
                let fixed = named_axis(&r["axis"], &path)?;
                let amp = j::f(r, "amp", 10.);
                let bias = j::f(r, "bias", 0.);
                let span = if phase && end - start >= 1. - 1e-9 { 1. } else if phase { (end - start).rem_euclid(1.) } else { end - start };
                let cycles = match (j::fo(r, "cycles"), j::fo(r, "period")) {
                    (Some(c), Some(p)) => bail!(bad("motion.opCycleChoice","","cycles and period are mutually exclusive",json!({"cycles":c,"period":p}),json!({"not":{"required":["cycles","period"]}}))),
                    (Some(c), None) => c,
                    (None, Some(p)) => {
                        ensure!(!phase, "{path}.period: a base clip times ops in cycle phase; use cycles");
                        ensure!(p > 0., "{path}.period: expected a positive period");
                        span / p
                    }
                    (None, None) => 1.,
                };
                let wavelength = if kind == "wave" { j::f(r, "wavelength", 1.) } else { f64::INFINITY };
                ensure!(wavelength > 0., "{path}.wavelength: expected a positive number of chain lengths");
                let growth = j::f(r, "growth", 1.);
                let phase0 = j::f(r, "phase", 0.);
                for (bones, li) in resolve_chain(rig, parents, r.get("chain").unwrap_or(&Value::Null), &format!("{source}/chain"))? {
                    let right = li.is_some_and(|li| rig.limbs[li].side < 0.);
                    let n = bones.len();
                    label = li.map_or_else(|| j::s(r, "chain").unwrap_or("bones").to_owned(), |li| rig.limbs[li].uid.clone());
                    for (k, &b) in bones.iter().enumerate() {
                        let f = if n > 1 { k as f64 / (n - 1) as f64 } else { 0. };
                        let lag = if wavelength.is_finite() { k as f64 / (n as f64 * wavelength) } else { 0. };
                        writes.push(Write { bone: b, value: Value1::Wave {
                            axis: per_bone_axis(rig, parents, &r["axis"], fixed, b, li, right),
                            amp: amp * (1. + (growth - 1.) * f), bias, cycles, phase: phase0 - lag } });
                    }
                }
            }
            "twist" => {
                let angle = j::f(r, "angle", 30.);
                let dist = j::s(r, "distribution").unwrap_or("even");
                ensure!(matches!(dist, "even" | "root" | "tip"), "{path}.distribution: use even, root or tip");
                for (bones, li) in resolve_chain(rig, parents, r.get("chain").unwrap_or(&Value::Null), &format!("{source}/chain"))? {
                    let n = bones.len() as f64;
                    label = li.map_or("bones".to_owned(), |li| rig.limbs[li].uid.clone());
                    let total: f64 = (1..=bones.len()).map(|k| k as f64).sum();
                    for (k, &b) in bones.iter().enumerate() {
                        let share = match dist {
                            "even" => 1. / n,
                            "root" => (n - k as f64) / total,
                            _ => (k + 1) as f64 / total,
                        };
                        let axis = along(rig, parents, b);
                        writes.push(Write { bone: b, value: Value1::Fixed(quat_axis_angle(axis, (angle * share).to_radians())) });
                    }
                }
            }
            "reach" => {
                let key = j::s(r, "limb").with_context(|| format!("{path}.limb: expected a limb key"))?;
                let li = rig.limbs.iter().position(|l| l.key == key).ok_or_else(|| bad("motion.unknownLimb","/limb","unknown limb",json!(key),json!({"enum":rig.limbs.iter().map(|l|&l.key).collect::<Vec<_>>()})))?;
                let target: V3 = serde_json::from_value(r["target"].clone()).with_context(|| format!("{path}.target: expected [x, y, z] in rest-frame recipe units"))?;
                let (rots, residual) = ccd(rig, li, target, j::f(r, "iterations", 24.) as usize);
                label = key.to_owned();
                for (b, q) in rots {
                    writes.push(Write { bone: b, value: Value1::Fixed(q) });
                }
                if residual > 1e-3 * rig.body_len.max(1e-6) {
                    clamps.push(json!({"id":ids[i],"op":"reach","limb":key,"residual":residual,"units":"recipe units",
                        "reason":"target outside the limb's reach or joint limits"}));
                }
            }
            "track" => {
                let name = j::s(r, "bone").with_context(|| format!("{path}.bone: expected a bone name"))?;
                let b = resolve_chain(rig, parents, &json!(format!("bone:{name}")), &format!("{source}/bone"))?[0].0[0];
                let target: V3 = serde_json::from_value(r["target"].clone()).with_context(|| format!("{path}.target: expected [x, y, z]"))?;
                let aim = match named_axis(&r["aim"], &path)? { Some(a) => a, None => along(rig, parents, b) };
                let to = sub(target, rig.rest[b]);
                ensure!(len(to) > 1e-9, "{path}.target: the target is at the bone's head");
                let mut q = quat_from_unit_vectors(aim, norm(to));
                let max = j::f(r, "maxDeg", 75.);
                let angle = 2. * q[3].clamp(-1., 1.).acos().to_degrees();
                if angle > max {
                    q = quat_slerp(QID, q, max / angle);
                    clamps.push(json!({"id":ids[i],"op":"track","bone":name,"requestedDeg":angle,"appliedDeg":max}));
                }
                label = chain_label(rig, b);
                writes.push(Write { bone: b, value: Value1::Fixed(q) });
            }
            "grip" | "compress" | "extend" => {
                let amount = j::f(r, "amount", 1.);
                ensure!((0. ..=1.).contains(&amount), "{path}.amount: expected 0..1");
                let unlimited = j::f(r, "unlimitedDeg", 40.);
                let limb = j::s(r, "limb").with_context(|| format!("{path}.limb: expected a limb key or uid"))?;
                for (_, li) in resolve_chain(rig, parents, &json!(limb), &format!("{source}/limb"))? {
                    let li = li.unwrap();
                    label = rig.limbs[li].uid.clone();
                    for (b, axis, rest, lim) in bends(rig, li) {
                        let Some(axis) = axis else { continue };
                        let target = match (kind, lim) {
                            ("grip", Some((_, hi))) => hi,
                            ("extend", Some((lo, hi))) => 0f64.clamp(lo, hi),
                            ("compress", Some((lo, hi))) => if hi.abs() >= lo.abs() { hi } else { lo },
                            ("extend", None) => 0.,
                            (_, None) => {
                                clamps.push(json!({"id":ids[i],"op":kind,"bone":rig.names[b],"reason":"no joint limit; used unlimitedDeg","deg":unlimited}));
                                rest + unlimited.copysign(if rest == 0. { 1. } else { rest })
                            }
                            _ => unreachable!(),
                        };
                        let delta = amount * (target - rest);
                        if delta.abs() > 1e-6 {
                            writes.push(Write { bone: b, value: Value1::Fixed(quat_axis_angle(axis, delta.to_radians())) });
                        }
                    }
                }
            }
            "follow" => {
                let source = j::s(r, "source").with_context(|| format!("{path}.source: expected an op id"))?;
                let si = ids.iter().position(|x| x == source).with_context(|| format!("{path}.source: no op {source:?}"))?;
                ensure!(si != i, "{path}.source: an op cannot follow itself");
                deps.push(source.to_owned());
                let delay = j::f(r, "delay", if phase { 0.05 } else { 0.08 });
                let gain = j::f(r, "gain", 0.8);
                ensure!(delay >= 0. && gain >= 0., "{path}: delay and gain must be nonnegative");
                // The source's first written bone, unless named.
                let bone = match j::s(r, "bone") {
                    Some(n) => rig.names.iter().position(|s| s == n).with_context(|| format!("{path}.bone: unknown bone {n:?}"))?,
                    None => usize::MAX,
                };
                for (bones, li) in resolve_chain(rig, parents, r.get("chain").unwrap_or(&Value::Null), &format!("{source}/chain"))? {
                    label = li.map_or("bones".to_owned(), |li| rig.limbs[li].uid.clone());
                    for (k, &b) in bones.iter().enumerate() {
                        writes.push(Write { bone: b, value: Value1::Follow { source: si, bone, delay: delay * (k + 1) as f64, gain: gain.powi(k as i32 + 1) } });
                    }
                }
            }
            "swing" => {
                let key = j::s(r, "limb").with_context(|| format!("{path}.limb: expected a limb key"))?;
                let li = rig.limbs.iter().position(|l| l.key == key).ok_or_else(|| bad("motion.unknownLimb","/limb","unknown limb",json!(key),json!({"enum":rig.limbs.iter().map(|l|&l.key).collect::<Vec<_>>()})))?;
                ensure!(end > start || phase, "{path}: a swing needs end after start");
                let lift = j::f(r, "lift", 0.5);
                label = key.to_owned();
                for (b, axis, rest, lim) in bends(rig, li) {
                    let Some(axis) = axis else { continue };
                    let deep = lim.map_or(rest + 40f64.copysign(if rest == 0. { 1. } else { rest }), |(lo, hi)| if hi.abs() >= lo.abs() { hi } else { lo });
                    writes.push(Write { bone: b, value: Value1::Pulse { axis, angle: lift * (deep - rest) } });
                }
                events.push(json!({"time":start,"type":"footup","foot":key,"source":ids[i]}));
                events.push(json!({"time":end,"type":"footdown","foot":key,"source":ids[i]}));
            }
            "hold" => {
                let bone = |k: &str, v: &str| -> Result<usize> {
                    let n = v.strip_prefix("bone:").unwrap_or(v);
                    let i = rig.names.iter().position(|s| s == n).ok_or_else(||bad("motion.holdUnknownBone",&format!("/{k}"),"unknown hold bone",json!(v),json!({"enum":rig.names.iter().map(|name|if k=="to"{format!("bone:{name}")}else{name.clone()}).collect::<Vec<_>>() })))?;
                    ensure!(i != 0, "{path}.{k}: the scene root is reserved for root motion; use \"scene\"");
                    Ok(i)
                };
                let limb = |k: &str, v: &str| -> Result<usize> {
                    let found: Vec<usize> = (0..rig.limbs.len()).filter(|&i| rig.limbs[i].key == v || rig.limbs[i].uid == v).collect();
                    let sides: Vec<&str> = found.iter().map(|&i| rig.limbs[i].key.as_str()).collect();
                    ensure!(found.len() < 2,bad("motion.holdAmbiguousLimb",&format!("/{k}"),"ambiguous hold limb",json!(v),json!({"enum":sides})));
                    found.first().copied().ok_or_else(||bad("motion.unknownLimb",&format!("/{k}"),"unknown limb",json!(v),json!({"enum":rig.limbs.iter().map(|l|&l.key).collect::<Vec<_>>()})).into())
                };
                let (li, bones) = match (j::s(r, "limb"), j::s(r, "bone")) {
                    (Some(l), None) => { let li = limb("limb", l)?; (Some(li), rig.limbs[li].bones.clone()) }
                    (None, Some(b)) => (None, vec![bone("bone", b)?]),
                    _ => bail!("{path}: name either a limb that grips or a bone that is carried"),
                };
                let to = match j::s(r, "to").with_context(|| format!("{path}.to: expected \"scene\", \"scene:NAME\", \"skin\", \"skin:PART\", \"bone:NAME\" or a limb key"))? {
                    "scene" => None,
                    s if s == "skin" || s.starts_with("skin:") || s.starts_with("scene:") => None,
                    b if b.starts_with("bone:") => Some(bone("to", b)?),
                    l => Some(*rig.limbs[limb("to", l)?].bones.last().unwrap()),
                };
                let mut up = to;
                while let Some(b) = up {
                    ensure!(!bones.contains(&b),bad("motion.holdSelfTarget","/to","target moves with holder",r["to"].clone(),json!({"description":"Target must not be moved by the held chain"})));
                    up = parents[b];
                }
                let gap = r.get("gap").map(|v| v.as_f64().filter(|g| g.is_finite()).with_context(|| format!("{path}.gap: expected a distance in recipe units"))).transpose()?;
                let skin = j::s(r, "to").filter(|s| *s == "skin" || s.starts_with("skin:"));
                ensure!(gap.is_none() || skin.is_some(),bad("motion.holdGap","/gap","only skin hold accepts gap",r["gap"].clone(),json!({"not":{}})));
                // A rig checked before it has a skin holds nothing.
                let patch = match (skin, &rig.skin) {
                    (Some(s), Some(k)) => Some(super::skin::Patch::new(k, s.strip_prefix("skin:").unwrap_or(""), &bones, parents, gap.unwrap_or(0.),&format!("{source}/to")).with_context(|| format!("{path}.to"))?),
                    _ => None,
                };
                let target=j::s(r,"to").and_then(|s|s.strip_prefix("scene:")).map(|id| {
                    ensure!(!phase,"{path}: a scene hold accepts direct timed syntax, not phase syntax");
                    crate::environment::Target::new(scene.as_ref(),id,&r["at"],&path,rig.meters_per_unit,&source)
                }).transpose()?;
                let periodic = looped && start == 0. && end >= full && weight == 1.
                    && ramp == 0. && r.get("ease").is_none();
                let at = r.get("at").filter(|_|target.is_none()).map(|v| super::hold::Way::new(v, linear, full, rig.reshape.clone().filter(|_| to.is_some() || skin.is_some()), periodic,&format!("{source}/at"))).transpose().with_context(|| format!("{path}.at"))?;
                let place = |k: &str| -> Result<Option<V3>> {
                    r.get(k).map(|v| serde_json::from_value(v.clone()).with_context(|| format!("{path}.{k}: expected [x, y, z] in rest-frame recipe units"))).transpose()
                };
                let explicit_sole=r["turn"]=="sole";
                let scene_leg=target.is_some()&&li.is_some_and(|l|rig.limbs[l].role=="leg");
                let align_sole=explicit_sole || (scene_leg && r.get("turn").is_none() && r.get("point").is_none());
                ensure!(r.get("turn").is_none_or(Value::is_boolean)||explicit_sole, "{path}.turn: expected true, false or \"sole\"");
                ensure!(!explicit_sole||scene_leg,"{path}.turn: sole needs a leg and a finite scene target");
                ensure!(blend == Blend::Exclusive, "{path}.blend: a hold has the last word on its bones, so it takes no blend");
                // A passive hold can already coincide with its target even
                // when every local rotation/translation has zero authority.
                // Measure actual limb reach and validate actual rigid writes,
                // rather than demand motion permission at compile time.
                if li.is_none() {
                    let row = &rig.joint_intents.rows[bones[0]];
                    ensure!(row.surface_glide.is_none() && row.linear_slide.is_none(),
                        "{path}: motion.jointIntent {} has a native carrier/slide; its actuator is not generic rigid carry authority",row.name);
                }
                label = li.map_or_else(|| rig.names[bones[0]].clone(), |li| rig.limbs[li].key.clone());
                locks.extend(&bones);
                hold = Some(super::hold::Hold { limb: li, bones, to, target, skin: skin.map(str::to_owned), patch, at, point: place("point")?.map(|p| rig.reshape.as_ref().map_or(p, |r| r.carry(p))), turn: r["turn"] == true || align_sole, align_sole });
            }
            "settle" => {
                let source=format!("/motion/clips/{}/ops/{i}",gb_core::diagnostic::pointer(clip));
                if rig.pads.is_empty(){return Err(gb_core::diagnostic::Diagnostic::error("motion.settleNoPads",clip,&source,"settle requires at least one pad; recipe has none",Some(json!(0)),json!({"type":"integer","minimum":1})).into());}
                let on: Vec<String> = match r.get("on") { None => rig.pads.clone(), Some(Value::String(s)) => vec![s.clone()], Some(v) => serde_json::from_value(v.clone()).with_context(|| format!("{path}.on: expected pad names"))? };
                for n in &on { if !rig.pads.contains(n){return Err(gb_core::diagnostic::Diagnostic::error("motion.settleUnknownPad",n.as_str(),format!("{source}/on"),format!("no pad {n:?}"),Some(json!(n)),json!({"enum":rig.pads})).into());} }
                let press = match r.get("press") { None => 0.5, Some(v) => v.as_f64().filter(|p| (0. ..=1.).contains(p)).with_context(|| format!("{path}.press: expected 0..1, the share of the pad's depth to press in"))? };
                ensure!(r.get("tilt").is_none_or(Value::is_boolean), "{path}.tilt: expected true or false");
                ensure!(blend == Blend::Exclusive, "{path}.blend: a settle moves the whole body, so it takes no blend");
                label = "body".into();
                settle = Some(super::settle::Settle { rests: (0..rig.pads.len()).filter(|&i| on.contains(&rig.pads[i])).collect(), press, tilt: r["tilt"] == true });
            }
            "plant" | "release" => {
                let key = j::s(r, "limb").with_context(|| format!("{path}.limb: expected a limb key"))?;
                ensure!(rig.limbs.iter().any(|l| l.key == key),bad("motion.unknownLimb","/limb","unknown limb",json!(key),json!({"enum":rig.limbs.iter().map(|l|&l.key).collect::<Vec<_>>()})));
                label = key.to_owned();
                events.push(json!({"time":start,"type":if kind=="plant" {"footdown"} else {"footup"},"foot":key,"source":ids[i]}));
            }
            "balance" => {
                let swings: Vec<String> = serde_json::from_value(r["swings"].clone()).with_context(|| format!("{path}.swings: expected swing op ids"))?;
                ensure!(!swings.is_empty(), "{path}.swings: name at least one swing op");
                let amount = j::f(r, "amount", 6.);
                let chain = resolve_chain(rig, parents, r.get("chain").unwrap_or(&json!("spine")), &format!("{source}/chain"))?;
                label = "spine".into();
                for s in &swings {
                    let si = ids.iter().position(|x| x == s).ok_or_else(||bad("motion.opUnknownSwing","/swings","unknown swing op",json!(s),json!({"enum":ids.iter().zip(rows).filter(|(_,r)|r["op"]=="swing").map(|(id,_)|id).collect::<Vec<_>>() })))?;
                    ensure!(j::s(&rows[si], "op") == Some("swing"), "{path}.swings: {s:?} is not a swing op");
                    deps.push(s.clone());
                }
                // Lean away from the lifted side during each swing, spread over the chain.
                let mut side = 0.;
                for s in &swings {
                    let key = j::s(&rows[ids.iter().position(|x| x == s).unwrap()], "limb").unwrap_or("");
                    side += rig.limbs.iter().find(|l| l.key == key).map_or(0., |l| l.side.signum());
                }
                for (bones, _) in chain {
                    let n = bones.len() as f64;
                    for &b in &bones {
                        writes.push(Write { bone: b, value: Value1::Pulse { axis: [0., 0., 1.], angle: -side.signum() * amount / n } });
                    }
                }
                // The window spans the named swings.
                let windows: Vec<(f64, f64)> = swings.iter().map(|s| { let r = &rows[ids.iter().position(|x| x == s).unwrap()]; (j::f(r, "start", 0.), j::f(r, "end", full)) }).collect();
                if r.get("start").is_none() { start = windows.iter().map(|w| w.0).fold(f64::INFINITY, f64::min); }
                if r.get("end").is_none() { end = windows.iter().map(|w| w.1).fold(0., f64::max); }
            }
            "along" => {
                for (bones, li) in resolve_chain(rig, parents, r.get("chain").unwrap_or(&Value::Null), &format!("{source}/chain"))? {
                    ensure!(bones.len() > 1,bad("motion.alongChainLength","/chain","along requires at least two resolved bones",json!({"chain":r["chain"],"bones":bones.len()}),json!({"properties":{"bones":{"minimum":2}}})));
                    label = li.map_or_else(|| j::s(r, "chain").unwrap_or("bones").to_owned(), |li| rig.limbs[li].uid.clone());
                    let mut steps: Vec<V3> = bones.windows(2).map(|b| sub(rig.rest[b[1]], rig.rest[b[0]])).collect();
                    ensure!(steps.iter().all(|s| len(*s) > 1e-9), "{path}.chain: two joints of the chain are in the same place");
                    // The last bone points on along the path.
                    let last = *bones.last().unwrap();
                    steps.push(scale(along(rig, parents, last), len(*steps.last().unwrap())));
                    let right = li.is_some_and(|li| rig.limbs[li].side < 0.) && li.is_some_and(|li| r["chain"] != rig.limbs[li].key.as_str());
                    let on = Arc::new(super::along::Along::new(r, &path, steps, right, (start, end),&source)?);
                    // How well it lies there, over the window.
                    let limits = li.map(|li| bends(rig, li)).unwrap_or_default();
                    let (mut bent, mut gap, mut over) = ((0f64, 0, 0.), 0f64, 0f64);
                    let mut past: Vec<(usize, f64, f64)> = vec![];
                    let span = if phase { if end - start >= 1. - 1e-9 { 1. } else { (end - start).rem_euclid(1.) } } else { end - start };
                    let mut push = |b: usize, by: f64, t: f64| if by > 0.5 {
                        match past.iter_mut().find(|p| p.0 == b) { Some(p) if by > p.1 => (p.1, p.2) = (by, t), None => past.push((b, by, t)), _ => {} }
                    };
                    for (t, u) in on.moments(start, span, phase) {
                        let fit = on.fit(t, u);
                        for (k, &b) in fit.bends.iter().enumerate().skip(1) { if b > bent.0 { bent = (b, k, t); } }
                        (gap, over) = (gap.max(fit.gap.unwrap_or(0.)), over.max(fit.over.unwrap_or(0.)));
                        for (k, &b) in bones.iter().enumerate() {
                            if let Some(l) = rig.joint_limits.get(&b) { push(b, l.past(fit.turns[k]), t); }
                        }
                        for (b, axis, rest, range) in &limits {
                            let (Some(k), Some(a), Some((lo, hi))) = (bones.iter().position(|x| x == b), axis, range) else { continue };
                            let q = fit.turns[k];
                            let now = rest + (2. * (q[0] * a[0] + q[1] * a[1] + q[2] * a[2]).atan2(q[3]).to_degrees() + 180.).rem_euclid(360.) - 180.;
                            push(*b, (lo - now).max(now - hi), t);
                        }
                    }
                    let limited = |b: &usize| rig.joint_limits.contains_key(b) || limits.iter().any(|l| l.0 == *b && l.1.is_some() && l.3.is_some());
                    let checked: Vec<&str> = bones.iter().filter(|b| limited(b)).map(|b| rig.names[*b].as_str()).collect();
                    for (b, by, t) in past {
                        clamps.push(json!({"id":ids[i],"op":"along","bone":rig.names[b],"pastLimitDeg":round_dp(by, 1),"at":round_dp(t, 4),"reason":"the path bends this joint past its limit, and it was not held back"}));
                    }
                    paths.push(json!({"id":ids[i],"chain":li.map_or(label.clone(), |li| rig.limbs[li].key.clone()),"chainLength":round_dp(on.length(), 4),
                        "sharpestBendDeg":round_dp(bent.0, 1),"sharpestAt":{"bone":rig.names[bones[bent.1]],"time":round_dp(bent.2, 4)},
                        "farthestFromPath":round_dp(gap, 4),"pastPathEnd":round_dp(over, 4),
                        "measured":"this op alone at full strength, before blending, holds and springs; distances only where a drawn path applies, not between two keys",
                        "limitsChecked":checked}));
                    for (k, &bone) in bones.iter().enumerate() { writes.push(Write { bone, value: Value1::Along { on: on.clone(), k } }); }
                }
            }
            "lock" => {
                for (bones, li) in resolve_chain(rig, parents, r.get("chain").unwrap_or(&Value::Null), &format!("{source}/chain"))? {
                    label = li.map_or_else(|| j::s(r, "chain").unwrap_or("bones").to_owned(), |li| rig.limbs[li].uid.clone());
                    locks.extend(bones);
                }
            }
            _ => unreachable!(),
        }
        deps.sort();
        deps.dedup();
        ops.push(Op { id: ids[i].clone(), kind: kind.to_owned(), start, end, ramp, weight, blend, priority, after: deps, linear, writes, locks, chain: label, hold, settle });
    }
    // A follow without a named bone follows its source's first written bone.
    for i in 0..ops.len() {
        for w in 0..ops[i].writes.len() {
            if let Value1::Follow { source, bone, .. } = ops[i].writes[w].value {
                if bone == usize::MAX {
                    let b = ops[source].writes.first().map(|x| x.bone).with_context(|| format!("motion.clips.{clip}.ops[{i}].source: {:?} writes no bones", ops[source].id))?;
                    if let Value1::Follow { bone, .. } = &mut ops[i].writes[w].value { *bone = b; }
                }
            }
        }
    }
    // Dependency order: every op after the ops it names; cycles are errors.
    let mut order = vec![];
    let mut state = vec![0u8; ops.len()];
    fn visit(i: usize, ops: &[Op], state: &mut [u8], order: &mut Vec<usize>, clip: &str) -> Result<()> {
        if state[i] == 2 {
            return Ok(());
        }
        ensure!(state[i] == 0,gb_core::diagnostic::Diagnostic::error("motion.opCycle",&ops[i].id,format!("/motion/clips/{}/ops/{i}",gb_core::diagnostic::pointer(clip)),"op dependency cycle",Some(json!({"op":ops[i].id,"active":ops.iter().enumerate().filter(|(i,_)|state[*i]==1).map(|(_,op)|&op.id).collect::<Vec<_>>() })),json!({"description":"Dependency graph is acyclic"})));
        state[i] = 1;
        for d in ops[i].after.clone() {
            let k = ops.iter().position(|o| o.id == d).unwrap();
            visit(k, ops, state, order, clip)?;
        }
        state[i] = 2;
        order.push(i);
        Ok(())
    }
    for i in 0..ops.len() {
        visit(i, &ops, &mut state, &mut order, clip)?;
    }
    // Explicit `after` means sequence: the op starts once its dependency ends.
    for (i, row) in rows.iter().enumerate() {
        for a in ops[i].after.iter().filter(|a| match row.get("after") { Some(Value::String(s)) => s == *a, Some(Value::Array(v)) => v.iter().any(|x| x == *a), _ => false }) {
            let d = ops.iter().find(|o| &o.id == a).unwrap();
            ensure!(ops[i].start + 1e-9 >= d.end,gb_core::diagnostic::Diagnostic::error("motion.opDependencyTime",&ops[i].id,format!("/motion/clips/{}/ops/{i}/start",gb_core::diagnostic::pointer(clip)),"op starts before dependency ends",Some(json!({"start":ops[i].start,"dependency":d.id,"dependencyEnd":d.end})),json!({"properties":{"start":{"minimum":d.end-1e-9}}})));
        }
    }
    // Contact events alternate per limb.
    events.sort_by(|a, b| a["time"].as_f64().unwrap().total_cmp(&b["time"].as_f64().unwrap()));
    let mut last: HashMap<String, (String, String)> = HashMap::new();
    for e in &events {
        let foot = e["foot"].as_str().unwrap().to_owned();
        let ty = e["type"].as_str().unwrap().to_owned();
        if let Some((prev, src)) = last.get(&foot) {
            if *prev==ty {let id=e["source"].as_str().unwrap();let i=ops.iter().position(|o|o.id==id).unwrap();return Err(gb_core::diagnostic::Diagnostic::error("motion.contactAlternation",id,format!("/motion/clips/{}/ops/{i}/op",gb_core::diagnostic::pointer(clip)),"consecutive contact events must alternate",Some(json!({"limb":foot,"event":ty,"previousOp":src,"time":e["time"]})),json!({"properties":{"event":{"not":{"const":prev}}}})).into());}
        }
        last.insert(foot, (ty, e["source"].as_str().unwrap().to_owned()));
    }
    let mut compiled = Compiled { ops, order, phase, length, events: vec![], report: Value::Null, conflicts: vec![] };
    // Ambiguous writes, including against hand-authored bone tracks.
    let mut conflicts = vec![];
    let n = compiled.ops.len();
    for a in 0..n {
        for b in a + 1..n {
            let (oa, ob) = (&compiled.ops[a], &compiled.ops[b]);
            let resolved = oa.blend == Blend::Add || ob.blend == Blend::Add
                || (oa.blend == Blend::Override && ob.blend != Blend::Override && oa.priority > ob.priority)
                || (ob.blend == Blend::Override && oa.blend != Blend::Override && ob.priority > oa.priority)
                || (oa.blend == Blend::Override && ob.blend == Blend::Override && oa.priority != ob.priority);
            if resolved {
                continue;
            }
            let Some(window) = overlaps((oa.start, oa.end), (ob.start, ob.end), phase) else { continue };
            let shared: Vec<usize> = oa.writes.iter().map(|w| w.bone).filter(|x| ob.writes.iter().any(|w| w.bone == *x)).collect();
            if let Some(&bone) = shared.first() {
                conflicts.push(json!({"code":"motion.conflict","chain":chain_label(rig, bone),"bone":rig.names[bone],
                    "bones":shared.iter().map(|&x| &rig.names[x]).collect::<std::collections::BTreeSet<_>>(),
                    "ops":[oa.id, ob.id],"interval":[window.0, window.1],"units":unit}));
            }
        }
    }
    // A bone can keep only one grip at a time.
    for a in 0..n {
        for b in a + 1..n {
            let (Some(x), Some(y)) = (&compiled.ops[a].hold, &compiled.ops[b].hold) else { continue };
            if let (Some(&bone), true) = (x.bones.iter().find(|b| y.bones.contains(b)), compiled.together(a, b)) {
                bail!(gb_core::diagnostic::Diagnostic::error("motion.conflict",clip,format!("/motion/clips/{}/ops",gb_core::diagnostic::pointer(clip)),"simultaneous holds act on same joint",Some(json!({"bone":rig.names[bone],"ops":[compiled.ops[a].id,compiled.ops[b].id]})),json!({"description":"Non-overlapping holds per joint"})));
            }
        }
    }
    for (key, bone, window) in raw_writes(rig, spec, phase) {
        for o in &compiled.ops {
            if o.blend == Blend::Add || (o.blend == Blend::Override && o.priority > 0) || !o.writes.iter().any(|w| w.bone == bone) {
                continue;
            }
            let window = (window.0, window.1.min(if phase { 1. } else { length }));
            if let Some(w) = overlaps((o.start, o.end), window, phase) {
                conflicts.push(json!({"code":"motion.conflict","chain":chain_label(rig, bone),"bone":rig.names[bone],
                    "bones":[rig.names[bone]],"ops":[o.id, key],"interval":[w.0, w.1],"units":unit}));
            }
        }
    }
    compiled.events = events
        .into_iter()
        .map(|mut e| {
            let t = e["time"].as_f64().unwrap();
            if phase {
                e["phase"] = json!(t);
            } else {
                e["phase"] = json!(if length > 0. { t / length } else { 0. });
            }
            e
        })
        .collect();
    compiled.report = json!({
        "units": {"angle":"degrees","position":"rest-frame recipe units","time":unit,"axes":"rest frame: x lateral, y up, z forward"},
        "order": compiled.order.iter().map(|&i| &compiled.ops[i].id).collect::<Vec<_>>(),
        "ops": compiled.ops.iter().map(|o| json!({"id":o.id,"op":o.kind,"chain":o.chain,"start":o.start,"end":o.end,
            "ramp":o.ramp,"weight":o.weight,"blend":format!("{:?}",o.blend).to_lowercase(),"priority":o.priority,"after":o.after,
            "bones":o.writes.iter().map(|w| &rig.names[w.bone]).chain(o.locks.iter().map(|&b| &rig.names[b])).collect::<std::collections::BTreeSet<_>>()})).collect::<Vec<_>>(),
        "events": compiled.events, "clamps": clamps, "diagnostics": [], "conflicts": conflicts,
    });
    if !paths.is_empty() { compiled.report["paths"] = json!(paths); }
    compiled.conflicts = conflicts;
    Ok(Some(compiled))
}

/// Compile and reject ambiguous writes.
pub fn compile_checked(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value, phase: bool, length: f64, looped: bool) -> Result<Option<Compiled>> {
    let c = compile(rig, parents, clip, spec, phase, length, looped)?;
    if let Some(first) = c.as_ref().and_then(|c| c.conflicts.first()) {
        bail!(gb_core::diagnostic::Diagnostic::error("motion.conflict",clip,format!("/motion/clips/{}/ops",gb_core::diagnostic::pointer(clip)),"ambiguous simultaneous joint writes",Some(first.clone()),json!({"description":"Non-overlapping writes, additive blend or strictly higher override priority"})));
    }
    Ok(c)
}
