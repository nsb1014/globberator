//! Blockout blob: one ellipsoid at a mount or on a host part.
use crate::{BoneSpec, PartOut};
use gb_clay::Prim;
use gb_core::{json, math::*};
use serde_json::Value;

pub fn center(origin: V3, side: f64, params: &Value) -> V3 {
    let [x, y, z] = json::v3k(params, "offset").unwrap_or([0.0; 3]);
    add(origin, [x * side, y, z])
}

pub fn blob(uid: &str, side: f64, suffix: &str, origin: V3, host_bone: &str, params: &Value) -> PartOut {
    let center = center(origin, side, params);
    let radii = json::v3k(params, "radii").unwrap_or([0.1; 3]);
    let p = json::f_or(params, "pitch", 0.0) * D2R;
    let y = json::f_or(params, "yaw", 0.0) * D2R * side;
    let r = json::f_or(params, "roll", 0.0) * D2R * side;
    let (cr, sr) = (r.cos(), r.sin());
    let rot = |v: V3| {
        // Roll first, as in prims; mirror roll and yaw for the right side.
        let v = if r == 0.0 { v } else { [v[0] * cr - v[1] * sr, v[0] * sr + v[1] * cr, v[2]] };
        let a = [v[0], v[1] * p.cos() + v[2] * p.sin(), -v[1] * p.sin() + v[2] * p.cos()];
        [a[0] * y.cos() + a[2] * y.sin(), a[1], -a[0] * y.sin() + a[2] * y.cos()]
    };
    let axes = [rot([1.0, 0.0, 0.0]), rot([0.0, 1.0, 0.0]), rot([0.0, 0.0, 1.0])];
    let own = json::b(params, "bone") == Some(true);
    let bone = if own { format!("{uid}{suffix}") } else { host_bone.to_string() };
    let tag = json::s(params, "tag").map(str::to_string).unwrap_or_else(|| uid.to_string());
    let prim = Prim::ellipsoid(center, axes, radii).bone(&bone).blend(json::f(params, "blend", 0.04))
        .tone(json::fo(params, "tone")).tag(&tag);
    let mut out = PartOut { primitives: vec![prim], ..Default::default() };
    if own { out.bones.push(BoneSpec::new(&bone, Some(host_bone), center)); }
    out
}
