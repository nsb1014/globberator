//! `motion.drivers`: one named 0 to 1 value that moves many bones. A clip
//! animates the value with a `driver:NAME` track. Each move is an ordinary bone
//! track read at the value instead of the time, or a limb pose to blend to.
use super::bone_tracks::{BoneTrack, Ways};
use super::rig::AnimRig;
use anyhow::{bail, ensure, Context, Result};
use gb_core::diagnostic::{Diagnostic,pointer};
use gb_core::field_fact::FieldFact;
use gb_core::math::*;
use serde_json::{json, Map, Value};

pub(super) const DRIVER_FIELDS: &[FieldFact] = &[
    FieldFact::new("pair", "Boolean; default false. True resolves _L/_R copies; an unsuffixed driver track moves both, a suffixed one moves just that side. Rotation mirrors Y/Z signs, translation mirrors X."),
    FieldFact::new("moves", "Required nonempty map of bone:NAME.CHANNEL, row:UID.CHANNEL, pose:LIMB or shape:NAME to moves. Key clocks are driver values 0..1; time-curve easing belongs to the driver track, not a move interpolation field."),
    FieldFact::new("note", "Optional annotation, unused by the driver reader; no value type enforced."),
];
pub(super) const ROW_FIELDS: &[FieldFact] = &[
    FieldFact::new("first", "Required nonempty numeric key rows for UID_1; driver values strictly increase in 0..1, all rows the same width as last and as accepted by the channel. Each emitted move starts from zero displacement."),
    FieldFact::new("last", "Required nonempty numeric key rows for the last consecutive UID_n; same width and value rules as first. Key values may differ from first; the union is used for interpolation."),
];
pub(super) const POSE_FIELDS: &[FieldFact] = &[
    FieldFact::with_example("aim", "Required nonzero direction [out,up,forward], normalized in rest axes; out mirrors by limb side.", "[0,1,0]"),
    FieldFact::new("face", "Optional nonzero direction [out,up,forward] for the segment's rest top (front if upright); cannot point along aim. Null/omitted means no extra twist."),
    FieldFact::new("from", "Driver value where segment blend begins, default 0; 0 <= from < to <= 1."),
    FieldFact::new("to", "Driver value where segment blend completes, default 1; 0 <= from < to <= 1."),
];

/// The bone tracks that `driver:NAME` stands for. `NAME` of a paired driver
/// moves both sides, and `NAME_L` or `NAME_R` moves one.
pub(super) fn compile(rig: &AnimRig, parents: &[Option<usize>], ways: &Ways, name: &str, value: &Value, phase: bool, track_path:&str) -> Result<Vec<BoneTrack>> {
    let all = rig.drivers.as_object();
    let find = |n: &str| all.and_then(|d| d.get(n));
    let (spec, sides): (&Value, Vec<&str>) = match (find(name), name.strip_suffix("_L"), name.strip_suffix("_R")) {
        (Some(d), ..) if d["pair"] == true => (d, vec!["_L", "_R"]),
        (Some(d), ..) => (d, vec![""]),
        (None, Some(n), _) if find(n).is_some_and(|d| d["pair"] == true) => (find(n).unwrap(), vec!["_L"]),
        (None, _, Some(n)) if find(n).is_some_and(|d| d["pair"] == true) => (find(n).unwrap(), vec!["_R"]),
        _ => bail!(Diagnostic::error("motion.unknownDriver",name,track_path,"unknown driver",Some(json!(name)),json!({"enum":all.map_or(vec![],|d|d.keys().collect::<Vec<_>>())}))),
    };
    let curve: Vec<[f64; 2]> = serde_json::from_value(value.clone()).context("expected [[t, value], ...]")?;
    ensure!(!curve.is_empty() && curve.windows(2).all(|w| w[0][0] < w[1][0]) && curve[0][0] >= 0., "expected keys in strictly increasing time order");
    ensure!(curve.iter().all(|k| (0. ..=1.).contains(&k[1])), Diagnostic::error("motion.driverRange",name,format!("{track_path}/{}/1",curve.iter().position(|k|!(0. ..=1.).contains(&k[1])).unwrap_or(0)),"driver value outside range",Some(json!(curve.iter().find(|k|!(0. ..=1.).contains(&k[1])).map(|k|k[1]))),json!({"minimum":0,"maximum":1})));
    ensure!(!phase || curve.last().unwrap()[0] <= 1., "overlay phase must be in 0..1");
    for k in spec.as_object().context("a driver is {pair, moves}")?.keys() { ensure!(DRIVER_FIELDS.iter().any(|f| f.key == k.as_str()), "unknown driver field {k:?} (valid: pair, moves, note)"); }
    let source_name=all.and_then(|map|map.iter().find(|(_,d)|std::ptr::eq(*d,spec)).map(|(n,_)|n.as_str())).unwrap_or(name);
    let moves = spec["moves"].as_object().filter(|m| !m.is_empty()).context("a driver needs moves")?;
    let (mut poses, mut turns) = (vec![], vec![]);
    for side in sides {
        for (key, v) in moves {
            let at = || format!("motion.drivers.{}.moves.{key}", name);
            let source_path=format!("/motion/drivers/{}/moves/{}",pointer(source_name),pointer(key));
            let first=turns.len();
            ensure!(v.get("interpolation").is_none(), "{}: interpolation is a clip time-track option, not a driver value-space move", at());
            if let Some(limb) = key.strip_prefix("pose:") {
                poses.extend(pose(rig, &format!("{limb}{side}"), v,&source_path).with_context(at)?);
            } else if let Some(k) = key.strip_prefix("bone:") {
                let (bone, channel) = k.rsplit_once('.').with_context(at)?;
                turns.push(BoneTrack::parse(&format!("{bone}{side}.{channel}"), &mirrored(v, channel, side), &rig.names, parents, true, ways,&source_path).with_context(at)?);
            } else if let Some(k) = key.strip_prefix("row:") {
                let (row, channel) = k.rsplit_once('.').with_context(at)?;
                for (bone, keys) in pieces(rig, row, side, v,&source_path).with_context(at)? {
                    turns.push(BoneTrack::parse(&format!("{bone}.{channel}"), &mirrored(&keys, channel, side), &rig.names, parents, true, ways,&source_path).with_context(at)?);
                }
            } else if let Some(shape) = key.strip_prefix("shape:") {
                turns.push(BoneTrack::shape(&format!("{shape}{side}"), v, &rig.shapes, true,&source_path).with_context(at)?);
            } else { bail!("{}: expected bone:NAME.CHANNEL, row:UID.CHANNEL, pose:LIMB or shape:NAME", at()); }
            for t in turns[first..].iter().filter(|t|!t.shapes()) { ensure!(t.starts_from_nothing(), Diagnostic::error("motion.driverRestMove",name,&source_path,"driver moves rest at zero",Some(v.clone()),json!({"relation":"nonshape move starts at zero"}))); }
        }
    }
    // A pose sets where a limb goes, and reads the segments it leaves alone
    // where the other moves put them. Those moves add to the ones it sets.
    let set: Vec<usize> = poses.iter().map(|p| p.first()).collect();
    let (mut all, over): (Vec<_>, Vec<_>) = turns.into_iter().partition(|t| !set.iter().any(|&b| t.rotates(b)));
    all.extend(poses);
    all.extend(over);
    Ok(all.into_iter().map(|t| t.driven(curve.clone(), phase)).collect())
}

/// Keys written for the left side, for `side`.
fn mirrored(v: &Value, channel: &str, side: &str) -> Value {
    if side != "_R" || channel == "slide" || channel == "glide" { return v.clone(); }
    let sign = if channel == "rotation" { [1., -1., -1.] } else { [-1., 1., 1.] };
    let flip = |rows: &Value| json!(rows.as_array().into_iter().flatten().map(|r| {
        let r: Vec<f64> = r.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        r.iter().enumerate().map(|(i, x)| if i == 0 || i > 3 { *x } else { x * sign[i - 1] }).collect::<Vec<_>>()
    }).collect::<Vec<_>>());
    if v.is_array() { return flip(v); }
    let mut v = v.clone();
    if v["keys"].is_array() { v["keys"] = flip(&v["keys"]); }
    for c in v["chain"].as_array_mut().into_iter().flatten() { if let Some(n) = c.as_str() { *c = json!(n.strip_suffix("_L").map_or(n.to_string(), |n| format!("{n}_R"))); } }
    v
}

/// The bones of a row with their own keys, evenly between the first's and the last's.
fn pieces(rig: &AnimRig, row: &str, side: &str, v: &Value, path:&str) -> Result<Vec<(String, Value)>> {
    for k in v.as_object().context("expected {first, last}, the keys of the row's first and last pieces")?.keys() { ensure!(ROW_FIELDS.iter().any(|f| f.key == k.as_str()), "unknown field {k:?} (valid: first, last)"); }
    let read = |k: &str| -> Result<Vec<Vec<f64>>> { serde_json::from_value(v[k].clone()).with_context(|| format!("{k}: expected rows of numbers")) };
    let (a, b) = (read("first")?, read("last")?);
    for keys in [&a, &b] {
        ensure!(!keys.is_empty() && keys.iter().all(|k| k.len() > 1 && k.len() == a[0].len()) && keys.windows(2).all(|w| w[0][0] < w[1][0]), "expected [value, ...] keys in increasing order, alike in first and last");
    }
    // The ends may have keys at different values, so that one leads.
    let mut at: Vec<f64> = a.iter().chain(&b).map(|k| k[0]).collect();
    at.sort_by(f64::total_cmp);
    at.dedup();
    let read = |keys: &[Vec<f64>], v: f64| -> Vec<f64> {
        let i = keys.partition_point(|k| k[0] < v);
        if i == 0 { return keys[0].clone(); }
        let p = &keys[i - 1];
        keys.get(i).map_or(p.clone(), |q| p.iter().zip(q).map(|(x, y)| x + (y - x) * (v - p[0]) / (q[0] - p[0])).collect())
    };
    let mut n = 0;
    while rig.names.contains(&format!("{row}_{}{side}", n + 1)) { n += 1; }
    ensure!(n > 0, Diagnostic::error("motion.driverUnknownRow",row,path,"row has no bones",Some(json!(format!("{row}_1{side}"))),json!({"relation":"row has at least one resolved bone"})));
    Ok((0..n).map(|i| {
        let t = if n > 1 { i as f64 / (n - 1) as f64 } else { 0. };
        let keys: Vec<Vec<f64>> = at.iter().map(|&v| {
            let mut key: Vec<f64> = read(&a, v).iter().zip(read(&b, v)).map(|(p, q)| p + (q - p) * t).collect();
            key[0] = v;
            key
        }).collect();
        (format!("{row}_{}{side}", i + 1), json!(keys))
    }).collect())
}

/// Turn each segment of a limb to its aim. Only directions change, so every
/// bone keeps its length.
fn pose(rig: &AnimRig, limb: &str, v: &Value, path:&str) -> Result<Vec<BoneTrack>> {
    let hits: Vec<_> = rig.limbs.iter().filter(|l| l.key == limb || l.uid == limb).collect();
    ensure!(!hits.is_empty(), "no limb {limb:?}; limbs: {}", rig.limbs.iter().map(|l| l.key.as_str()).collect::<Vec<_>>().join(", "));
    let rows = v.as_array().filter(|r| !r.is_empty()).context("expected a list with one {aim, face, from, to} for each segment, or null to leave one alone")?;
    let mut out = vec![];
    for l in hits {
        let segments = l.joints.len() - 1;
        ensure!(rows.len() <= segments, "{} has {segments} segments, not {}", l.key, rows.len());
        let across = if l.side < 0. { -1. } else { 1. };
        // The planned axes of the last segment set, and the bones left alone since.
        let (mut above, mut under) = (QID, vec![]);
        for (k, row) in rows.iter().enumerate() {
            if row.is_null() { under.push(l.bones[k]); continue; }
            for f in row.as_object().with_context(|| format!("segment {k}: expected {{aim, face, from, to}}"))?.keys() {
                ensure!(POSE_FIELDS.iter().any(|field| field.key == f.as_str()), "segment {k}: unknown field {f:?} (valid: aim, face, from, to)");
            }
            let way = |f: &str| -> Result<Option<V3>> {
                if row[f].is_null() { return Ok(None); }
                let [x, y, z]: V3 = serde_json::from_value(row[f].clone()).with_context(|| format!("segment {k}: {f} is a direction [out, up, forward]"))?;
                ensure!(len([x, y, z]) > 1e-9, Diagnostic::error("motion.driverDirection",limb,format!("{path}/{k}/{f}"),"zero direction",Some(json!([x,y,z])),json!({"norm":{"exclusiveMinimum":1e-9}})));
                Ok(Some(norm([x * across, y, z])))
            };
            let aim = way("aim")?.with_context(|| format!("segment {k}: needs an aim"))?;
            let rest = norm(sub(l.joints[k + 1], l.joints[k]));
            let mut turn = quat_from_unit_vectors(rest, aim);
            if let Some(face) = way("face")? {
                // What was on top at rest (or in front, on an upright segment) faces here.
                let top = if rest[1].abs() < 0.9 { [0., 1., 0.] } else { [0., 0., 1.] };
                let flat = |v: V3| sub(v, scale(aim, dot(v, aim)));
                let (now, then) = (flat(quat_rotate(turn, top)), flat(face));
                ensure!(len(then) > 1e-3, "segment {k}: face points along the aim");
                let (now, then) = (norm(now), norm(then));
                turn = quat_mul(quat_axis_angle(aim, dot(cross(now, then), aim).atan2(dot(now, then))), turn);
            }
            let range = [row["from"].as_f64().unwrap_or(0.), row["to"].as_f64().unwrap_or(1.)];
            ensure!(0. <= range[0] && range[0] < range[1] && range[1] <= 1., "segment {k}: from and to are driver values, 0 <= from < to <= 1");
            out.push(BoneTrack::pose(l.bones[k], quat_normalize(quat_mul(quat_conj(above), turn)), std::mem::take(&mut under), range));
            above = turn;
        }
    }
    Ok(out)
}

/// The drivers a clip uses, by name, with the lowest and highest value.
pub(super) fn used(spec: &Value) -> Map<String, Value> {
    ["tracks", "overlay"].iter().flat_map(|f| spec[*f].as_object().into_iter().flatten()).filter_map(|(k, v)| {
        let values: Vec<f64> = v.as_array()?.iter().filter_map(|r| r[1].as_f64()).collect();
        Some((k.strip_prefix("driver:")?.to_string(), json!([values.iter().copied().fold(f64::INFINITY, f64::min), values.iter().copied().fold(f64::NEG_INFINITY, f64::max)])))
    }).collect()
}
