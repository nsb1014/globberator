//! Engine metadata: metres from a measured landmark, root motion, sockets,
//! collision shapes and bone naming checks.
use anyhow::{anyhow, Result};
use gb_core::{json as j, math::*, Recipe};
use gb_motion::{Channel, Clip, Track};
use gb_rig::{Asset, Bone};
use serde_json::{json, Value};

pub use gb_rig::scale::{fmt_num, measure, resolve_scale, Scale};
use gb_rig::scale::{dominant, spine_names};

/// Scale geometry, rest data and position tracks by s (rotations unchanged).
pub fn scale_asset(asset: &mut Asset, clips: &mut [Clip], s: f64) {
    if s == 1.0 { return; }
    for p in &mut asset.positions { *p = (*p as f64 * s) as f32; }
    for shape in &mut asset.shapes { for m in shape.moves.iter_mut().flatten() { *m = (*m as f64 * s) as f32; } }
    for b in &mut asset.bones { b.rest = scale(b.rest, s); }
    for (_, c) in &mut asset.contacts { *c = scale(*c, s); }
    for clip in clips {
        for t in &mut clip.tracks {
            if let Channel::Translation(v) = &mut t.channel { for p in v { for c in p.iter_mut() { *c = (*c as f64 * s) as f32; } } }
        }
    }
    for r in &mut asset.rings.rows { r.apart *= s; r.around *= s; }
    asset.ground *= s;
}

/// Root-motion variant: the root joint travels at `speed` along the clip's
/// heading, `heading_deg` from +Z toward +X (0 for a trunk facing +Z).
pub fn with_root_motion(clip: &Clip, speed: f64, heading_deg: f64) -> Clip {
    let (s, c) = heading_deg.to_radians().sin_cos();
    let mut out = clip.clone();
    out.tracks.retain(|t| t.bone != 0 || !matches!(t.channel, Channel::Translation(_)));
    let n = clip.times.len();
    let end = clip.times[n - 1] as f64;
    let vals: Vec<[f32; 3]> = clip.times.iter().map(|&t| {
        let d = speed * t as f64 * clip.duration / end.max(1e-12);
        [(d * s) as f32, 0.0, (d * c) as f32]
    }).collect();
    out.tracks.push(Track { bone: 0, channel: Channel::Translation(vals) });
    out
}

/// Bake the explicit recipe-space journey once, after local track scaling.
/// The same travel rows place the root for scene-space holds in the recorder.
pub fn with_authored_root_motion(clip: &Clip, s: f64) -> Result<Clip> {
    let rows: Vec<[f64; 4]> = serde_json::from_value(clip.report["travel"].clone())?;
    anyhow::ensure!(rows.len() >= 2, "clip {}: missing explicit root journey", clip.name);
    let times = j::nums(&clip.report["travelTimes"]);
    let mut out = clip.clone();
    out.tracks.retain(|t| t.bone != 0 || !matches!(t.channel, Channel::Translation(_) | Channel::Rotation(_)));
    let mut positions = vec![];
    let mut rotations: Vec<[f32; 4]> = vec![];
    for (i, &t) in clip.times.iter().enumerate() {
        let r = if rows.len() == clip.times.len() { rows[i] }
            else { gb_motion::reuse::along(&rows, &times, t as f64, clip.duration) };
        positions.push([r[0], r[1], r[2]].map(|x| (x * s) as f32));
        let mut q = quat_axis_angle([0., 1., 0.], r[3].to_radians()).map(|x| x as f32);
        if rotations.last().is_some_and(|a| a.iter().zip(&q).map(|(a,b)| a*b).sum::<f32>() < 0.) {
            q = q.map(|x| -x);
        }
        rotations.push(q);
    }
    anyhow::ensure!(positions.iter().flatten().all(|v| v.is_finite()), "clip {}: scaled root journey does not fit glTF", clip.name);
    out.tracks.push(Track { bone: 0, channel: Channel::Translation(positions) });
    out.tracks.push(Track { bone: 0, channel: Channel::Rotation(rotations) });
    Ok(out)
}

/// Socket and ground support identities exported together. The support
/// descriptors name the exact marker nodes, independently of their coordinates.
pub struct SocketMetadata {
    pub sockets: Vec<Value>,
    pub ground_supports: Vec<Value>,
}

/// Exact marker placements and support identities used by the exporter,
/// without appending bones or copying the mesh.
pub fn socket_layout(asset: &Asset, recipe: &Recipe, s: f64, ground_units: f64) -> (Vec<(String,String,V3)>,Vec<Value>) {
    let spine = spine_names(recipe);
    let head = spine.last().cloned();
    let mut wanted: Vec<(String, String, V3)> = vec![];
    let mut ground_supports = vec![];
    let put = |w: &mut Vec<(String, String, V3)>, name: String, bone: String, at: V3| {
        if let Some(e) = w.iter_mut().find(|e| e.0 == name) { *e = (name, bone, at) } else { w.push((name, bone, at)) }
    };
    let rest_of = |a: &Asset, n: &str| a.bone(n).map(|b| b.rest);
    if let Some(h) = &head { if let Some(r) = rest_of(asset, h) { put(&mut wanted, "socket_head".into(), h.clone(), r); } }
    if let (Some(nose), Some(h)) = (asset.layout.primitives.iter().find(|p| p.tag == "nose"), &head) {
        if let gb_clay::Shape::Ellipsoid { center: c, radii: r, .. } = &nose.shape {
            put(&mut wanted, "socket_mouth".into(), h.clone(), [c[0] * s, (c[1] + ground_units - r[1] * 2.2) * s, (c[2] - r[2] * 0.8) * s]);
        }
    }
    for (key, limb) in &asset.layout.limbs {
        let last = limb.bones.last().unwrap().clone();
        let role = limb.role.as_str();
        let is_leg = role.to_ascii_lowercase().contains("leg");
        if is_leg {
            let heel = asset.contacts.iter().find(|(k, _)| *k == format!("{key}.heel")).map(|c| c.1);
            let toe = asset.contacts.iter().find(|(k, _)| *k == format!("{key}.toe")).map(|c| c.1);
            let at = match (heel, toe) { (Some(h), Some(t)) => lerp3(h, t, 0.5), _ => rest_of(asset, &last).unwrap() };
            // The sole where the foot actually is (feet need not be the lowest point at rest).
            let sole_y = match (heel, toe) { (Some(h), Some(t)) => h[1].min(t[1]), _ => at[1] };
            // The recorder reads the fitted sole from asset.contacts for every
            // contact mode. A rounded terminal mesh need not have its lowest
            // point at the heel/toe midpoint; do not replace measured data.
            let sole = asset.contacts.iter().find(|(k, _)| *k == format!("{key}.sole")).map(|c| c.1);
            put(&mut wanted, format!("socket_{key}"), last.clone(), sole.unwrap_or([at[0], sole_y, at[2]]));
            // Heel and toe markers: a rolling foot stays planted on one of them.
            if let (Some(h), Some(t)) = (heel, toe) {
                put(&mut wanted, format!("contact_{key}_heel"), last.clone(), h);
                put(&mut wanted, format!("contact_{key}_toe"), last.clone(), t);
            }
            // A leg-shaped limb playing a fin/wing/tail role keeps its socket,
            // but is not a walking support under that resolved motion role.
            if gb_motion::anim::rig::limb_motion_role(limb) == "leg" {
                let mut support = json!({"key": key, "sole": format!("socket_{key}"), "extra": []});
                if heel.is_some() && toe.is_some() {
                    support["heel"] = json!(format!("contact_{key}_heel"));
                    support["toe"] = json!(format!("contact_{key}_toe"));
                }
                ground_supports.push(support);
            }
        } else if role == "tail" {
            let r = rest_of(asset, &last).unwrap();
            put(&mut wanted, "socket_tail_tip".into(), last, r);
        }
    }
    // Authored branches that end in a heel-to-toe patch are supports too.
    for chain in asset.layout.skeleton.support_chains() {
        let key = &chain.last().unwrap().name;
        let find = |c: &str| asset.contacts.iter().find(|(k, _)| *k == format!("{key}.{c}")).map(|c| c.1);
        let (Some(h), Some(t)) = (find("heel"), find("toe")) else { continue };
        let at = lerp3(h, t, 0.5);
        put(&mut wanted, format!("socket_{key}"), key.clone(), find("sole").unwrap_or([at[0], h[1].min(t[1]), at[2]]));
        put(&mut wanted, format!("contact_{key}_heel"), key.clone(), h);
        put(&mut wanted, format!("contact_{key}_toe"), key.clone(), t);
        // Every other authored point of the patch (an outer or inner edge, a
        // ball) is a marker too, so a patch with width is audited off its
        // heel-to-toe line. Names stay one word so `contact_KEY_NAME` is unambiguous.
        let own = format!("{key}.");
        let mut extra = vec![];
        for (k, p) in asset.contacts.iter().filter(|(k, _)| k.starts_with(&own)) {
            let name = &k[own.len()..];
            if matches!(name, "heel" | "toe" | "sole") || name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) { continue; }
            let marker = format!("contact_{key}_{name}");
            put(&mut wanted, marker.clone(), key.clone(), *p);
            extra.push(marker);
        }
        ground_supports.push(json!({"key":key, "sole":format!("socket_{key}"),
            "heel":format!("contact_{key}_heel"), "toe":format!("contact_{key}_toe"), "extra":extra}));
    }
    // User sockets may override the location/parent of an existing sole;
    // this does not create or remove an anatomical support identity.
    for sk in j::arr(&recipe.0, "sockets") {
        let name = j::s(sk, "name").unwrap_or("socket");
        let name = if name.starts_with("socket_") { name.to_string() } else { format!("socket_{name}") };
        let at = j::v3k(sk, "at").unwrap_or([0.0; 3]);
        put(&mut wanted, name, j::s(sk, "bone").unwrap_or("").to_string(), [at[0] * s, (at[1] + ground_units) * s, at[2] * s]);
    }
    (wanted,ground_supports)
}

/// Zero-weight socket bones appended to the skeleton (head, mouth, paws, tail tip, recipe.sockets).
pub fn add_sockets(asset: &mut Asset, recipe: &Recipe, s: f64, ground_units: f64) -> Result<SocketMetadata> {
    let (wanted,ground_supports)=socket_layout(asset,recipe,s,ground_units);
    let mut out = vec![];
    for (name, bone, at) in wanted {
        let parent = *asset.bone_index.get(&bone).ok_or_else(|| anyhow!("socket {name}: no bone {bone}"))?;
        asset.bone_index.insert(name.clone(), asset.bones.len());
        asset.bones.push(Bone { name: name.clone(), parent: Some(parent), rest: at, leaf: true });
        out.push(json!({"name": name, "bone": bone, "position": at.map(|v| round_dp(v, 5))}));
    }
    Ok(SocketMetadata { sockets: out, ground_supports })
}

pub fn collision_shapes(asset: &Asset, recipe: &Recipe) -> Value {
    let mut trunk: Vec<usize> = spine_names(recipe).iter().filter_map(|n| asset.bone_index.get(n).copied()).collect();
    if trunk.is_empty() {
        // Non-axial bodies own a central bone and zero or more rim/ray supports.
        trunk.extend(asset.layout.trunk.bones.iter().filter_map(|b| asset.bone_index.get(&b.name).copied()));
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in 0..asset.vertex_count() {
        if !trunk.contains(&dominant(asset, v)) { continue; }
        for k in 0..3 { let p = asset.positions[3 * v + k] as f64; lo[k] = lo[k].min(p); hi[k] = hi[k].max(p); }
    }
    if !lo[0].is_finite() { (lo, hi) = asset.bounds(); }
    let r = |v: f64| round_dp(v, 4);
    let r3 = |a: V3| a.map(r);
    let center = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let radius = (hi[0] - lo[0]).max(hi[1] - lo[1]) / 2.0;
    let length = hi[2] - lo[2];
    let (bmin, bmax) = asset.bounds();
    let size = sub(bmax, bmin);
    let cr = size[0].min(size[2]) / 2.0;
    json!({
        "body": {"type": "capsule", "axis": "z", "center": r3(center), "radius": r(radius), "height": r(length.max(2.0 * radius)), "halfSegment": r((length / 2.0 - radius).max(0.0))},
        "controller": {"type": "capsule", "axis": "y", "center": r3([0.0, size[1].max(2.0 * cr) / 2.0, (bmin[2] + bmax[2]) / 2.0]), "radius": r(cr), "height": r(size[1].max(2.0 * cr))},
        "bounds": {"min": r3(bmin), "max": r3(bmax)},
    })
}

/// Lower snake case, sides as _L/_R suffixes, every side bone mirrored.
pub fn check_bone_names(names: &[String]) -> Vec<String> {
    let mut issues = vec![];
    for n in names {
        let base = n.strip_suffix("_L").or_else(|| n.strip_suffix("_R")).unwrap_or(n);
        let ok = base.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && base.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !ok { issues.push(format!("{n}: not lower snake case")); }
        for (suf, twin) in [("_L", "_R"), ("_R", "_L")] {
            if let Some(b) = n.strip_suffix(suf) {
                let t = format!("{b}{twin}");
                if !names.contains(&t) { issues.push(format!("{n}: no mirrored {t}")); }
            }
        }
        if n.contains("_L_") || n.contains("_R_") { issues.push(format!("{n}: side marker must be the suffix")); }
    }
    issues
}
