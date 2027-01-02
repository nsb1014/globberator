//! Range-of-motion sweep: every joint of the rig bent, side-bent and twisted
//! one at a time from the rest pose, the way a rigger tests a skin before
//! animation. For each pose it measures the volume the skin keeps around the
//! joint. Linear blend skinning loses volume at any joint (a pinch inside a
//! bend, a candy-wrapper collapse in a twist); this finds where, and the
//! `rom` command renders each joint's poses so the picture can decide.
use crate::diag::bone_frames;
use gb_core::math::*;
use gb_motion::clip::{Channel, Clip, Track};
use gb_motion::{pose_at, skin_vertices};
use gb_game::bvh::Bvh;
use gb_rig::Asset;
use rayon::prelude::*;
use serde_json::{json, Value};

/// The six poses per joint, in clip order after the rest key.
pub const POSES: [&str; 6] = ["bend+", "bend-", "side+", "side-", "twist+", "twist-"];
/// Sweep angles in degrees (bend, side, twist) where the rig states no limit:
/// a limb joint (legs, arms), each bone of a chain (tails, fins, wings past
/// their root, antennae, chained parts: the chain spreads its bend over its
/// bones), the trunk (spine, neck, head), and the side bend and twist of a
/// limited hinge (a knee or elbow bends within its limits and barely turns).
pub const LIMB_DEG: [f64; 3] = [60.0, 30.0, 45.0];
pub const CHAIN_DEG: [f64; 3] = [30.0, 15.0, 20.0];
pub const TRUNK_DEG: [f64; 3] = [20.0, 20.0, 20.0];
pub const HINGE_DEG: [f64; 2] = [10.0, 15.0];

pub struct Joint {
    pub bone: usize,
    pub parent: usize,
    /// Axis (world, rest) and signed angle (radians) of each of the six poses.
    pub poses: [(V3, f64); 6],
    /// Where the range came from: limits (bendLimits or articulation), limb, chain or trunk.
    pub range: &'static str,
    /// The volume this joint's skinning blends: clay whose weight is split
    /// between the bones the joint moves and the rest, 4·W·(1−W) per sample.
    pub blend: f64,
    /// The joint's offset across the bone from the centre of its blend zone,
    /// as a share of the zone's radius. Linear blend skinning changes volume
    /// in proportion to the bend angle when the pivot is off that centre.
    pub pivot_offset: V3,
    pub zone_radius: f64,
    /// The smaller side of the joint: the clay it moves (W ≥ ½), or the rest
    /// when the joint moves most of the body. Volume change is a share of it.
    pub part: f64,
    /// Per vertex: the weight of the bones this joint moves.
    pub moved: Vec<f32>,
    /// Per bone: whether this joint moves it.
    pub bones: Vec<bool>,
    /// Whether the clay the joint moves is the smaller side.
    pub moves_less: bool,
    /// A limb root on a girdle: the girdle bone and the share of each turn
    /// it takes (the rig never turns the root alone).
    pub girdle: Option<(usize, f64)>,
}

/// Whether `p` is inside the closed surface: the nearest hit along each of
/// three skew rays is a back face (the ray leaves a volume). Majority vote.
fn inside(bvh: &Bvh, pos: &[f32], p: V3, far: f64) -> bool {
    const DIRS: [V3; 3] = [[0.577, 0.577, 0.577], [-0.267, 0.802, -0.534], [0.707, -0.408, 0.577]];
    DIRS.iter().filter(|d| match bvh.raycast(p, **d, 0.0, far) {
        Some(h) => { let f = bvh.face(h.face); let at = |i: u32| { let i = 3 * i as usize; [pos[i] as f64, pos[i + 1] as f64, pos[i + 2] as f64] };
            dot(cross(sub(at(f[1]), at(f[0])), sub(at(f[2]), at(f[0]))), **d) > 0.0 }
        None => false,
    }).count() >= 2
}

/// Interior samples of the clay on a grid (cell `h`), each with the skin
/// weights of its nearest surface vertex, and the cell volume.
struct Interior { verts: Vec<usize>, points: Vec<V3>, cell: f64 }

fn interior(asset: &Asset, cells: usize) -> Interior {
    let p = &asset.positions;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in p.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(v[k] as f64); hi[k] = hi[k].max(v[k] as f64); } }
    let h = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) / cells as f64;
    let n: Vec<usize> = (0..3).map(|k| ((hi[k] - lo[k]) / h).ceil() as usize + 1).collect();
    let bvh = Bvh::new(p, &asset.indices);
    let far = h * cells as f64 * 2.0;
    // Nearest surface vertex through a hash grid of cell 2h.
    let g = 2.0 * h;
    let key = |q: V3| [((q[0] - lo[0]) / g).floor() as i64, ((q[1] - lo[1]) / g).floor() as i64, ((q[2] - lo[2]) / g).floor() as i64];
    let mut grid: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for v in 0..p.len() / 3 { grid.entry(key([p[3 * v] as f64, p[3 * v + 1] as f64, p[3 * v + 2] as f64])).or_default().push(v); }
    let nearest = |q: V3| -> usize {
        let c = key(q);
        let mut best = (f64::MAX, 0usize);
        for ring in 0i64.. {
            for dx in -ring..=ring { for dy in -ring..=ring { for dz in -ring..=ring {
                if dx.abs().max(dy.abs()).max(dz.abs()) != ring { continue; }
                for &v in grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]).map(|v| v.as_slice()).unwrap_or(&[]) {
                    let d = len2v(sub([p[3 * v] as f64, p[3 * v + 1] as f64, p[3 * v + 2] as f64], q));
                    if d < best.0 { best = (d, v); }
                }
            } } }
            // Anything in a further ring is at least `ring * g` away.
            if best.0 < (ring as f64 * g).powi(2) { break; }
        }
        best.1
    };
    let found: Vec<(usize, V3)> = (0..n[0] * n[1] * n[2]).into_par_iter().filter_map(|i| {
        let (a, b, c) = (i % n[0], (i / n[0]) % n[1], i / (n[0] * n[1]));
        let q = [lo[0] + (a as f64 + 0.5) * h, lo[1] + (b as f64 + 0.5) * h, lo[2] + (c as f64 + 0.5) * h];
        inside(&bvh, p, q, far).then(|| (nearest(q), q))
    }).collect();
    Interior { verts: found.iter().map(|f| f.0).collect(), points: found.iter().map(|f| f.1).collect(), cell: h * h * h }
}

fn len2v(a: V3) -> f64 { dot(a, a) }

/// Volume enclosed by a closed mesh (winding-weighted: where the skin passes
/// through itself the overlap counts twice, so a fold is not read as loss).
pub fn mesh_volume(p: &[f32], idx: &[u32]) -> f64 {
    idx.par_chunks_exact(3).map(|t| {
        let at = |i: u32| { let i = 3 * i as usize; [p[i] as f64, p[i + 1] as f64, p[i + 2] as f64] };
        dot(at(t[0]), cross(at(t[1]), at(t[2]))) / 6.0
    }).collect::<Vec<f64>>().iter().sum() // in order: threads share work out differently each time, and rounding with it
}

/// Edges not shared by exactly two faces (0 for a closed surface).
pub fn open_edges(idx: &[u32]) -> usize {
    let mut e: Vec<(u32, u32)> = idx.chunks_exact(3).flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).map(|(a, b)| (a.min(b), a.max(b))).collect();
    e.sort_unstable();
    let mut open = 0;
    let mut i = 0;
    while i < e.len() { let mut j = i; while j < e.len() && e[j] == e[i] { j += 1; } if j - i != 2 { open += 1; } i = j; }
    open
}

/// Every joint that moves skin: a bone with a parent that dominates some vertices.
pub fn joints(asset: &Asset, recipe: &gb_core::Recipe, appendages: &[String]) -> Vec<Joint> {
    let (heads, tails, owner) = bone_frames(asset);
    let nb = asset.bones.len();
    let mut count = vec![0usize; nb];
    for &o in &owner { count[o] += 1; }
    // The animator's limbs: their bones, roles and joint limits.
    let rig = gb_motion::anim::AnimRig::from_asset(asset, recipe).ok();
    let mut limb_of: Vec<Option<(usize, usize)>> = vec![None; nb];
    for (li, l) in rig.iter().flat_map(|r| r.limbs.iter().enumerate()) {
        for (k, &b) in l.bones.iter().enumerate() { if b < nb { limb_of[b] = Some((li, k)); } }
    }
    let is_app = |b: usize| {
        let mut c = Some(b);
        while let Some(i) = c {
            let n = &asset.bones[i].name;
            if appendages.iter().any(|u| n == u || n.starts_with(&format!("{u}_"))) { return true; }
            c = asset.bones[i].parent;
        }
        false
    };
    let inner = interior(asset, 96);
    (0..nb).into_par_iter().filter_map(|b| {
        let p = asset.bones[b].parent?;
        if count[b] < 12 { return None; }
        let mut a = sub(tails[b], heads[b]);
        if dot(a, a) < 1e-12 { a = sub(heads[b], heads[p]); }
        if dot(a, a) < 1e-12 { return None; }
        let a = norm(a);
        let reference = if dot(a, [0.0, 1.0, 0.0]).abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let mut bend = norm(cross(a, reference));
        let side = norm(cross(a, bend));
        let sym = |deg: [f64; 3], bend: V3| -> [(V3, f64); 6] {
            let r = deg.map(f64::to_radians);
            [(bend, r[0]), (bend, -r[0]), (side, r[1]), (side, -r[1]), (a, r[2]), (a, -r[2])]
        };
        let limb = limb_of[b].and_then(|(li, k)| rig.as_ref().map(|r| (&r.limbs[li], k)));
        // A limited inner joint bends from its lower to its upper limit about
        // the animator's own bend axis, the way the animator drives it.
        let limited = limb.and_then(|(l, k)| {
            if k == 0 || k + 1 >= l.joints.len() { return None; }
            let (low, high) = l.joint_limits.get(k - 1).copied().flatten()?;
            if l.joint_any.get(k - 1).copied().unwrap_or(false) { return None; }
            let r = gb_motion::anim::Animator::bend_references(&l.joints, l).get(k - 1).copied().flatten()?;
            let (inc, out) = (sub(l.joints[k], l.joints[k - 1]), sub(l.joints[k + 1], l.joints[k]));
            let mut rest = dot(norm(inc), norm(out)).clamp(-1.0, 1.0).acos();
            if dot(cross(inc, out), r) < 0.0 { rest = -rest; }
            if l.hinges.get(k - 1).is_some_and(Option::is_some) { rest = gb_motion::anim::bend_about(r, inc, out); }
            Some((r, high.to_radians() - rest, low.to_radians() - rest))
        });
        let chain = limb.map_or(true, |(l, k)| k > 0 && matches!(l.role.as_str(), "tail" | "fin" | "wing" | "appendage"));
        let (poses, range) = match limited {
            Some((r, up, down)) => {
                bend = r;
                let side = norm(cross(a, bend));
                let h = HINGE_DEG.map(f64::to_radians);
                ([(bend, up), (bend, down), (side, h[0]), (side, -h[0]), (a, h[1]), (a, -h[1])], "limits")
            }
            None if !is_app(b) => (sym(TRUNK_DEG, bend), "trunk"),
            None if limb.is_some() && !chain => (sym(LIMB_DEG, bend), "limb"),
            None => (sym(CHAIN_DEG, bend), "chain"),
        };
        let mut moved = vec![false; nb];
        for i in 0..nb {
            let mut c = Some(i);
            while let Some(k) = c { if k == b { moved[i] = true; break; } c = asset.bones[k].parent; }
        }
        let wv: Vec<f32> = (0..asset.vertex_count()).map(|v| (0..4).filter(|&k| moved[asset.skin_index[4 * v + k] as usize]).map(|k| asset.skin_weight[4 * v + k]).sum()).collect();
        let blend: f64 = inner.verts.iter().map(|&v| { let w = wv[v] as f64; 4.0 * w * (1.0 - w) }).sum::<f64>() * inner.cell;
        // How far the joint sits from the pivot that keeps its volume.
        let wf: Vec<f64> = wv.iter().map(|&x| x as f64).collect();
        let pivot_offset = gb_rig::volume_pivot(&asset.positions, &asset.indices, &wf, heads[b], a).map_or([0.0; 3], |c| sub(heads[b], c));
        let zone_radius = {
            let (mut sw, mut r2) = (0.0, 0.0);
            for &v in inner.verts.iter() { let w = wv[v] as f64; sw += 4.0 * w * (1.0 - w); }
            for (k, &v) in inner.verts.iter().enumerate() { let w = wv[v] as f64; let d = sub(inner.points[k], heads[b]); let d = sub(d, scale(a, dot(d, a))); r2 += 4.0 * w * (1.0 - w) * dot(d, d); }
            if sw > 0.0 { (r2 / sw).sqrt() } else { 0.0 }
        };
        let moving = inner.verts.iter().filter(|&&v| wv[v] >= 0.5).count() as f64 * inner.cell;
        let part = moving.min(inner.verts.len() as f64 * inner.cell - moving);
        if part <= inner.cell || wv.iter().all(|&w| w <= 0.0 || w >= 1.0) { return None; }
        let moves_less = 2.0 * moving <= inner.verts.len() as f64 * inner.cell;
        let girdle = rig.as_ref().and_then(|r| r.limbs.iter().find(|l| l.bones.first() == Some(&b)).and_then(|l| l.girdle));
        Some(Joint { bone: b, parent: p, poses, range, blend, pivot_offset, zone_radius, part, moved: wv, bones: moved, moves_less, girdle })
    }).collect()
}

/// Key time of pose `i` (0..6) of joint `k`; time 0 is rest.
pub fn pose_time(k: usize, i: usize) -> f64 { (1 + 6 * k + i) as f64 }

/// The sweep as one clip: rest at 0, then each joint's six poses, one per second.
pub fn clip(asset: &Asset, joints: &[Joint]) -> Clip {
    let keys = 1 + 6 * joints.len();
    let times: Vec<f32> = (0..keys).map(|i| i as f32).collect();
    // Per bone, its rotation keys: each joint's poses, and a girdle's share
    // of its limb root's poses (the root takes the rest of the turn).
    let mut keyed: std::collections::BTreeMap<usize, Vec<[f32; 4]>> = Default::default();
    for (k, j) in joints.iter().enumerate() {
        let share = j.girdle.map_or(0.0, |g| g.1);
        for (i, &(axis, angle)) in j.poses.iter().enumerate() {
            let t = pose_time(k, i) as usize;
            keyed.entry(j.bone).or_insert_with(|| vec![[0f32, 0.0, 0.0, 1.0]; keys])[t] = quat_axis_angle(axis, angle * (1.0 - share)).map(|x| x as f32);
            if let Some((g, _)) = j.girdle {
                keyed.entry(g).or_insert_with(|| vec![[0f32, 0.0, 0.0, 1.0]; keys])[t] = quat_axis_angle(axis, angle * share).map(|x| x as f32);
            }
        }
    }
    let tracks = keyed.into_iter().map(|(bone, v)| Track { bone, channel: Channel::Rotation(v) }).collect();
    let mut clip = Clip { name: "rom".into(), duration: (keys - 1) as f64, times, tracks, report: json!({"loop": false, "grounded": false}), shapes: vec![], glides: vec![], before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![] };
    gb_motion::follow::apply(asset, &mut clip);
    clip
}

/// Folds: of the surface this joint blends (triangles with a vertex weighted
/// partly to the moved bones), the share of area whose normal turned against
/// the rotation its weights call for (the joint's turn times the mean weight).
/// A seam that tears into a sawtooth or a skin that folds over itself.
fn folded(asset: &Asset, j: &Joint, pose: usize, posed: &[f32]) -> f64 {
    let (axis, angle) = j.poses[pose];
    let r = &asset.positions;
    let tri = |p: &[f32], t: &[u32]| { let at = |i: u32| { let i = 3 * i as usize; [p[i] as f64, p[i + 1] as f64, p[i + 2] as f64] };
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2])); cross(sub(b, a), sub(c, a)) };
    let (sum, bad) = asset.indices.par_chunks_exact(3).map(|t| {
        let w: Vec<f32> = t.iter().map(|&i| j.moved[i as usize]).collect();
        if !w.iter().any(|&x| x > 0.02 && x < 0.98) { return (0.0, 0.0); }
        let n0 = tri(r, t);
        let area = len(n0);
        if area < 1e-18 { return (0.0, 0.0); }
        let mean = w.iter().sum::<f32>() as f64 / 3.0;
        let expect = quat_rotate(quat_axis_angle(axis, angle * mean), n0);
        (area, if dot(expect, tri(posed, t)) < 0.0 { area } else { 0.0 })
    }).collect::<Vec<_>>().into_iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    if sum > 0.0 { bad / sum } else { 0.0 }
}

/// What the posed skin runs into, beyond the joint itself. Vertices on the
/// smaller side of the joint that move inside the surface are sorted by the
/// bone owning the surface they entered:
/// - `fold`: the other side of this joint near the joint (within 8% of the
///   height, at most three bones apart): the crease of the bend.
/// - `fused`: a bone they share skin with at rest (the rest pose fuses them).
/// - `collision`: a part they did not touch at rest (an ear swung into a horn,
///   a leg into the chest): the range reaches a neighbour. This is not skin
///   collapse; the volume measure counts overlapping parts in full.
/// Groups of 3+ vertices with a median depth of at least `res`, deepest first.
struct Contacts { owner: Vec<usize>, rest_inside: Vec<bool>, joined: std::collections::HashSet<(usize, usize)>, sk: crate::diag::Skeleton, height: f64, res: f64 }

impl Contacts {
    fn new(asset: &Asset) -> Self {
        let owner = crate::diag::dominant_bone(asset);
        let (lo, hi) = gb_rig::asset::bounds_of(&asset.positions);
        let height = (hi[1] - lo[1]).max(1e-9);
        let rest_inside = crate::diag::inside_set(&Bvh::new(&asset.positions, &asset.indices), &asset.positions, &asset.normals, height);
        let mut joined = std::collections::HashSet::new();
        let mut el = vec![];
        for (a, b) in crate::diag::edges(&asset.indices) {
            let (x, y) = (owner[a as usize], owner[b as usize]);
            if x != y { joined.insert((x.min(y), x.max(y))); }
            el.push(len(sub(vtx(&asset.positions, a as usize), vtx(&asset.positions, b as usize))));
        }
        // The mesh resolution: the median edge, about a clay voxel.
        el.sort_by(f64::total_cmp);
        let res = el.get(el.len() / 2).copied().unwrap_or(0.0);
        Contacts { owner, rest_inside, joined, sk: crate::diag::Skeleton::new(asset), height, res }
    }

    fn find(&self, asset: &Asset, j: &Joint, pos: &[f32], nrm: &[f32]) -> Vec<(&'static str, usize, usize, f64)> {
        let bvh = Bvh::new(pos, &asset.indices);
        let head = asset.bones[j.bone].rest;
        let reach = 0.08 * self.height;
        let side = |v: usize| (j.moved[v] >= 0.5) == j.moves_less;
        let hits: Vec<(usize, f64, usize)> = (0..pos.len() / 3).into_par_iter()
            .filter(|&v| side(v) && !self.rest_inside[v])
            .filter_map(|v| crate::diag::confirmed_depth(&bvh, pos, nrm, &self.owner, v, self.height).map(|(d, b)| (v, d, b)))
            .collect();
        let mut groups: std::collections::BTreeMap<(&'static str, usize), Vec<f64>> = Default::default();
        for (v, d, b) in hits {
            let a = self.owner[v];
            let near = len(sub(vtx(&asset.positions, v), head)) <= reach && self.sk.dist(a, b) <= 3;
            // The vertex is on the smaller side: moved if the joint moves less.
            let kind = if j.bones[b] == j.moves_less || near { "fold" }
                else if self.joined.contains(&(a.min(b), a.max(b))) { "fused" } else { "collision" };
            groups.entry((kind, b)).or_default().push(d);
        }
        groups.into_iter().filter_map(|((k, b), mut ds)| {
            ds.sort_by(f64::total_cmp);
            let m = ds[ds.len() / 2];
            (ds.len() >= 3 && m >= self.res).then_some((k, b, ds.len(), m))
        }).collect()
    }
}

fn vtx(p: &[f32], v: usize) -> V3 { [p[3 * v] as f64, p[3 * v + 1] as f64, p[3 * v + 2] as f64] }

/// Volume kept around each joint in each pose. `loss` is the share of the rest
/// volume lost (negative: the skin bulges). Sorted by the worst pose.
pub fn sweep(asset: &Asset, recipe: &gb_core::Recipe, appendages: &[String]) -> (Vec<Joint>, Clip, Value) {
    sweep_joints(asset,joints(asset,recipe,appendages))
}

fn sweep_joints(asset:&Asset,js:Vec<Joint>)->(Vec<Joint>,Clip,Value) {
    let c = clip(asset, &js);
    let rest = mesh_volume(&asset.positions, &asset.indices);
    let open = open_edges(&asset.indices);
    let contacts = Contacts::new(asset);
    let rows: Vec<(f64, Value)> = js.par_iter().enumerate().map(|(k, j)| {
        let mut losses = serde_json::Map::new();
        let mut worst = (0.0f64, "");
        let mut folds = serde_json::Map::new();
        let mut fold_worst = (0.0f64, "rest");
        let mut met: Vec<Value> = vec![];
        for (i, pose) in POSES.iter().enumerate() {
            let (wm, wp) = pose_at(asset, Some(&c), pose_time(k, i));
            let (pos, nrm) = skin_vertices(asset, &wm, &wp);
            for (kind, b, n, d) in contacts.find(asset, j, &pos, &nrm) {
                if kind == "fold" { continue; }
                met.push(json!({"pose": pose, "time": pose_time(k, i), "kind": kind, "into": asset.bones[b].name, "vertices": n,
                    "depth": round_dp(d, 4), "depthOfHeight": round_dp(d / contacts.height, 4)}));
            }
            let loss = (rest - mesh_volume(&pos, &asset.indices)) / j.part;
            losses.insert(pose.to_string(), json!(round_dp(loss, 3)));
            let f = folded(asset, j, i, &pos);
            folds.insert(pose.to_string(), json!(round_dp(f, 3)));
            if f > fold_worst.0 { fold_worst = (f, pose); }
            if loss.abs() > worst.0.abs() || worst.1.is_empty() { worst = (loss, pose); }
        }
        met.sort_by(|x, y| y["depth"].as_f64().unwrap().total_cmp(&x["depth"].as_f64().unwrap()));
        // Preserve every measured contact at its hypothetical pose.
        (worst.0, json!({"contacts": met, "bone": asset.bones[j.bone].name, "parent": asset.bones[j.parent].name,
            "range": j.range, "degrees": POSES.iter().zip(j.poses.iter()).map(|(p, x)| (p.to_string(), json!(round_dp(x.1.to_degrees(), 1)))).collect::<serde_json::Map<_, _>>(), "partVolume": round_dp(j.part / rest, 4), "pivotOffset": round_dp(len(j.pivot_offset) / j.zone_radius.max(1e-12), 3), "blendVolume": round_dp(j.blend / rest, 4), "loss": losses, "folded": folds, "worstFold": {"pose": fold_worst.1, "share": round_dp(fold_worst.0, 3)},
            "worst": {"pose": worst.1, "loss": round_dp(worst.0, 3), "time": pose_time(k, POSES.iter().position(|p| *p == worst.1).unwrap_or(0))}}))
    }).collect();
    let mut rows = rows;
    rows.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let report = json!({"openEdges": open, "joints": rows.into_iter().map(|r| r.1).collect::<Vec<_>>(),
        "note": "Each joint bent (bend+/-), side-bent (side+/-) and twisted (twist+/-) alone from rest; loss is the clay volume the whole mesh loses in that pose, as a share of the part the joint moves (partVolume, the smaller side of the joint, as a share of the whole; blendVolume is the clay its weights blend): rigid parts keep their volume, so the change is the skin's at that joint. Negative: it bulges. pivotOffset is the distance from the joint to the pivot that would keep its volume to first order, in radii of its blend zone (large: no pivot can; the skin it bends is lopsided). folded is the share of the joint's blended surface whose triangles flip against the turn: a torn seam or skin folding over itself. contacts lists what the moved skin runs into away from the joint's own crease: collision, a part it did not touch at rest (its range reaches a neighbour; not skin collapse, and not counted in loss), or fused, a part it shares skin with at rest. These are hypothetical pose measurements, not findings about any authored animation or an artistic quality verdict."});
    (js, c, report)
}

/// A visual endpoint is an explicit local delta in the world-aligned
/// bind frame used by skinning. Independent swing directions have the
/// nearest allowed baseline twist when zero twist is outside the range.
struct VisualPose {
    label: &'static str,
    degrees: f64,
    axis: V3,
    rotation: Quat,
    baseline_twist: Option<f64>,
    reference: Option<f64>,
    girdle: Option<(usize, Quat)>,
    time: f64,
}

struct VisualJoint {
    bone: usize,
    range: &'static str,
    source: Option<String>,
    reason: Option<String>,
    poses: Vec<VisualPose>,
}

fn endpoint(label: &'static str, axis: V3, angle: f64) -> VisualPose {
    VisualPose { label, degrees: angle.to_degrees(), axis,
        rotation: quat_axis_angle(axis, angle), baseline_twist: None,
        reference: None, girdle: None, time: 0.0 }
}

fn visual_joint(bone: usize, row: &gb_rig::joint_limits::JointRow, legacy: Option<&Joint>) -> anyhow::Result<VisualJoint> {
    use gb_rig::joint_limits::{Limit, RotationIntent};
    let mut joint = VisualJoint { bone, range: "no range declared", source: None, reason: None, poses: vec![] };
    match &row.intent.rotation {
        RotationIntent::Declared { source, limit, reference_frame } => {
            joint.source = Some(source.clone());
            joint.range = "declared";
            match limit {
                Limit::Hinge { axis, min, max, reference } => {
                    for (label, angle) in [("bend max", *max), ("bend min", *min)] {
                        let mut p = endpoint(label, *axis, angle);
                        p.reference = Some(reference.to_degrees());
                        joint.poses.push(p);
                    }
                    return Ok(joint);
                }
                Limit::Swing { axis, cone, twist } => {
                    let frame = reference_frame.ok_or_else(|| anyhow::anyhow!("{}: declared swing has no resolved reference frame", row.name))?;
                    let base = 0.0f64.clamp(twist[0], twist[1]);
                    for (label, direction, angle) in [
                        ("cone right+", frame[0], *cone), ("cone right-", frame[0], -*cone),
                        ("cone up+", frame[1], *cone), ("cone up-", frame[1], -*cone),
                    ] {
                        let mut p = endpoint(label, direction, angle);
                        p.rotation = quat_mul(p.rotation, quat_axis_angle(*axis, base));
                        if base != 0.0 { p.baseline_twist = Some(base.to_degrees()); }
                        joint.poses.push(p);
                    }
                    joint.poses.push(endpoint("twist max", *axis, twist[1]));
                    joint.poses.push(endpoint("twist min", *axis, twist[0]));
                    return Ok(joint);
                }
                Limit::Fixed => { joint.range = "fixed"; return Ok(joint); }
                Limit::Free => { joint.range = "free: no finite range declared"; }
                Limit::Zero => { joint.range = "no range declared"; }
            }
        }
        RotationIntent::Unresolved { source, reason } => {
            joint.range = "unresolved range";
            joint.source = Some(source.clone());
            joint.reason = Some(reason.clone());
        }
        RotationIntent::Undeclared => {}
    }
    // The previous hypothetical angles and girdle sharing are kept only
    // where no finite declared range can be shown.
    if let Some(j) = legacy {
        let share = j.girdle.map_or(0.0, |g| g.1);
        for (label, &(axis, angle)) in POSES.iter().zip(&j.poses) {
            let mut p = endpoint(*label, axis, angle);
            p.rotation = quat_axis_angle(axis, angle * (1.0 - share));
            p.girdle = j.girdle.map(|(g, _)| (g, quat_axis_angle(axis, angle * share)));
            joint.poses.push(p);
        }
    } else if matches!(row.intent.rotation, RotationIntent::Undeclared) {
        anyhow::bail!("no swept joint {}", row.name);
    }
    Ok(joint)
}

fn finite_declared(row: &gb_rig::joint_limits::JointRow) -> bool {
    use gb_rig::joint_limits::{Limit, RotationIntent};
    matches!(&row.intent.rotation, RotationIntent::Declared { limit: Limit::Hinge{..} | Limit::Swing{..} | Limit::Fixed, .. })
}

/// The requested visual endpoints only; no intermediate samples or
/// combinations. The old numerical sweep and its fixed time layout remain
/// available to internal consumers independently.
fn visual_clip(asset: &Asset, joints: &mut [VisualJoint]) -> Clip {
    let keys = 1 + joints.iter().map(|j| j.poses.len()).sum::<usize>();
    let times: Vec<f32> = (0..keys).map(|i| i as f32).collect();
    let mut keyed: std::collections::BTreeMap<usize, Vec<[f32;4]>> = Default::default();
    let mut t = 1;
    for j in joints {
        for p in &mut j.poses {
            p.time = t as f64;
            keyed.entry(j.bone).or_insert_with(|| vec![[0.,0.,0.,1.]; keys])[t] = p.rotation.map(|x| x as f32);
            if let Some((g, q)) = p.girdle {
                keyed.entry(g).or_insert_with(|| vec![[0.,0.,0.,1.]; keys])[t] = q.map(|x| x as f32);
            }
            t += 1;
        }
    }
    let tracks = keyed.into_iter().map(|(bone,v)| Track { bone, channel:Channel::Rotation(v) }).collect();
    let mut c = Clip { name:"rom".into(), duration:(keys - 1).max(1) as f64, times, tracks,
        report:json!({"loop":false,"grounded":false}), shapes:vec![], glides:vec![], before:None,
        dents:vec![], pressed:vec![], skin_anchor_triangles:vec![], settle_pressure:vec![] };
    gb_motion::follow::apply(asset,&mut c);
    c
}

pub const ROM_WIDTH:usize=600;
const ROM_HEIGHT:usize=500;
const ROM_CAPTION:usize=22;
const ROM_MAX_COLUMNS:usize=4; // 4 × 600 = 2400 px
const ROM_MAX_LEGEND:usize=64;

fn rom_sheet_plan(views:usize,poses:usize)->anyhow::Result<(usize,usize)> {
    anyhow::ensure!(views>0 && poses>0,"rom sheet needs views and poses");
    let columns=poses.min(ROM_MAX_COLUMNS);
    // Reserve complete rows per view, except that the final row can end
    // after its last real picture. No view starts in another view's row.
    let per_view=poses.div_ceil(columns).checked_mul(columns)
        .ok_or_else(||anyhow::anyhow!("rom rows overflow"))?;
    let count=(views-1).checked_mul(per_view).and_then(|n|n.checked_add(poses))
        .ok_or_else(||anyhow::anyhow!("rom view count overflows tile count"))?;
    let (w,h)=gb_render::picture_size::sheet(ROM_WIDTH,ROM_HEIGHT+ROM_CAPTION,count,columns,true)?;
    gb_render::picture_size::picture(w,h.checked_add(ROM_MAX_LEGEND)
        .ok_or_else(||anyhow::anyhow!("rom legend height overflow"))?,"rom sheet with legend")?;
    Ok((columns,count))
}

// Contact sheets label the top 22 pixels of each tile. Keep those pixels
// outside the renderer's frame, preserving every original rendered pixel.
fn caption_tile(image:gb_render::Image)->gb_render::Image {
    let mut tile=gb_render::Image::new(image.w,image.h+ROM_CAPTION,[245,244,240]);
    tile.blit(&image,0,ROM_CAPTION);
    tile
}

fn wrapped_tiles(by_view:Vec<Vec<(String,gb_render::Image)>>,poses:usize)
    ->anyhow::Result<(Vec<(String,gb_render::Image)>,usize)>
{
    let views=by_view.len();
    let (cols,count)=rom_sheet_plan(views,poses)?;
    let mut tiles=Vec::with_capacity(count);
    for (i,row) in by_view.into_iter().enumerate() {
        anyhow::ensure!(row.len()==poses,"rom pose count changed across views");
        tiles.extend(row);
        if i+1<views {
            while tiles.len()%cols!=0 {
                tiles.push((String::new(),gb_render::Image::new(ROM_WIDTH,ROM_HEIGHT+ROM_CAPTION,[245,244,240])));
            }
        }
    }
    anyhow::ensure!(tiles.len()==count,"rom sheet plan changed");
    Ok((tiles,cols))
}

pub(crate) fn validate_visual_request(named: Option<&[String]>, top: usize, views: Option<&[String]>) -> anyhow::Result<()> {
    let count = named.map_or(top, |n| n.len());
    anyhow::ensure!((1..=8).contains(&count), "rom needs one to eight selected joints");
    if let Some(names) = named {
        let mut unique = std::collections::HashSet::new();
        anyhow::ensure!(names.iter().all(|n| unique.insert(n)), "rom joint names must be unique");
    }
    if let Some(views) = views {
        anyhow::ensure!(!views.is_empty(), "rom --views needs at least one view");
        let mut unique = std::collections::HashSet::new();
        for view in views {
            crate::render::validate_view(view,"rom")?;
            anyhow::ensure!(unique.insert(view), "rom views must be unique");
        }
        rom_sheet_plan(views.len(),7)?;
    }
    Ok(())
}

/// Union the actual positions retained for the endpoint pictures. When the
/// default joint close-up is selected, only its original focus is fitted;
/// explicit views always fit the full asset.
fn include_pose_bounds(bounds: &mut (V3,V3), positions: &[f32], focus: Option<&[usize]>) {
    let mut add = |v: &[f32]| for k in 0..3 {
        bounds.0[k] = bounds.0[k].min(v[k] as f64);
        bounds.1[k] = bounds.1[k].max(v[k] as f64);
    };
    match focus {
        Some(indices) => for &i in indices { add(&positions[3*i..3*i+3]); },
        None => for v in positions.chunks_exact(3) { add(v); },
    }
}

fn empty_pose_bounds() -> (V3,V3) { ([f64::INFINITY;3],[f64::NEG_INFINITY;3]) }

fn fit_endpoint_camera(mut cam: gb_render::Camera, bounds: (V3,V3), aspect: f64, height: usize, full: bool) -> gb_render::Camera {
    let direction=norm(sub(cam.eye,cam.target));
    let distance=len(sub(cam.eye,cam.target));
    if full { cam.target=lerp3(bounds.0,bounds.1,0.5); }
    // Keep the caption clear of the posed geometry. Fit the same union box
    // for every endpoint, never recenter or resize from pose to pose.
    let fill=(1.0-48.0/height as f64).clamp(0.05,0.92);
    let fitted=gb_render::fit_box(bounds.0,bounds.1,cam.target,direction,cam.fov_deg,aspect,fill);
    let fitted=if full { fitted.max(1e-4) } else { fitted.max(distance) };
    cam.eye=add(cam.target,scale(direction,fitted));
    cam.near=fitted/100.0;
    cam.far=fitted*10.0;
    cam
}

/// The original joint_camera targets a bounding sphere over its focus,
/// padded by 1.05. Include all original skin vertices in that sphere so its
/// visible neighborhood remains in frame even when the joint turns.
fn original_focus(asset:&Asset,cam:&gb_render::Camera)->Vec<usize>{
    let radius=len(sub(cam.eye,cam.target))*(cam.fov_deg.to_radians()/2.0).sin()/1.05;
    (0..asset.vertex_count()).filter(|&i|len(sub(vtx(&asset.positions,i),cam.target))<=radius*(1.0+1e-9)+1e-8).collect()
}

/// `globberator rom`: render rest and actual declared rotation endpoints,
/// or the earlier hypothetical angles when no finite range is declared.
/// One sheet per selected joint, one row for each requested view.
pub fn render(src: crate::render::Source, recipe: &gb_core::Recipe, out: &std::path::Path,
    named: Option<Vec<String>>, top: usize, views: Option<Vec<String>>, clay: bool, stretch: bool) -> anyhow::Result<Value> {
    use crate::render::{joint_camera, shared_frame, Source};
    validate_visual_request(named.as_deref(),top,views.as_deref())?;
    anyhow::ensure!(!clay || !stretch, "--clay is for ordinary recipe views, not --show");
    let Source::Asset { mut asset, .. } = src else { anyhow::bail!("rom needs a recipe") };
    let table = gb_rig::joint_limits::JointTable::new(&asset,recipe)?;
    let requested = named.as_ref().map(|names| names.iter().map(|name|
        asset.bone_index.get(name).copied().ok_or_else(|| anyhow::anyhow!("no resolved joint {name}")))
        .collect::<anyhow::Result<Vec<_>>>()).transpose()?;
    let need_legacy = requested.as_ref().is_none_or(|bs| bs.iter().any(|&b| !finite_declared(&table.rows[b])));
    let old = if need_legacy { joints(&asset,recipe,&crate::diag::appendages(recipe,&asset)) } else { vec![] };
    let chosen = match requested {
        Some(bones) => bones,
        None => old.iter().map(|j| j.bone).take(top).collect(),
    };
    anyhow::ensure!(!chosen.is_empty(), "rom needs at least one selected joint");
    let mut selected = chosen.iter().map(|&b| visual_joint(b,&table.rows[b],old.iter().find(|j|j.bone==b)))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let c = visual_clip(&asset,&mut selected);
    if !stretch && !clay && asset.layout.material.iter().any(|c| c.color.is_some() || c.roughness.is_some()) {
        let (colors, roughness) = gb_game::material::preview_material(&asset);
        asset.colors = colors;
        asset.preview_roughness = Some(roughness);
    }
    let src = Source::Asset { asset, clips:vec![c], scenes:Default::default(), mpu:1. };
    let Source::Asset { asset,clips,.. } = &src else { unreachable!() };
    let opts = gb_render::Options { width:ROM_WIDTH,height:ROM_HEIGHT,ground:true,..Default::default() };
    let names: Vec<_> = selected.iter().map(|j|format!("rom_{}",asset.bones[j.bone].name)).collect();
    let leaves = crate::portable_name::names(&names,".png",255);
    let view_names = views.clone().unwrap_or_else(||vec!["joint".into()]);
    gb_core::file_access::create_dir_all(out)?;
    let mut strips=vec![];
    let mut rows=vec![];
    // Keep one copy of immutable topology/colors and at most the six
    // endpoint positions/normals of the current joint. Bound retained pose
    // memory before sampling, including the rest picture and one transient
    // pose. No pose is evaluated twice to find a camera.
    let slots=selected.iter().map(|j|j.poses.len()).max().unwrap_or(0)+2+usize::from(stretch);
    let pose_bytes=asset.positions.len().checked_add(asset.normals.len())
        .and_then(|n|n.checked_mul(std::mem::size_of::<f32>()))
        .and_then(|n|n.checked_mul(slots)).ok_or_else(||anyhow::anyhow!("rom pose buffer size overflow"))?;
    // The optional overlay also retains one rest topology and Gram
    // preparation, plus one pose's measurement and face colors at a time.
    // Rest preparation and the helper's transient arrays are covered with a
    // conservative 128 bytes per triangle, including temporary face colors.
    let geometry_bytes=if stretch {
        asset.indices.len().checked_add(asset.colors.len())
            .and_then(|n|n.checked_mul(std::mem::size_of::<f32>()))
            .and_then(|n|n.checked_add((asset.indices.len()/3).checked_mul(128)?))
            .and_then(|n|n.checked_add(pose_bytes))
            .ok_or_else(||anyhow::anyhow!("rom stretch buffer size overflow"))?
    } else { pose_bytes };
    if stretch {
        anyhow::ensure!(geometry_bytes<=gb_gltf::MAX_DECODED_BYTES,
            "rom selected geometry needs {geometry_bytes} bytes of pose buffers and strain preparation; limit is {} bytes; use a coarser --voxel",gb_gltf::MAX_DECODED_BYTES);
    } else {
        anyhow::ensure!(geometry_bytes<=gb_gltf::MAX_DECODED_BYTES,
            "rom selected geometry needs {pose_bytes} bytes of posed position/normal buffers; limit is {} bytes; use a coarser --voxel",gb_gltf::MAX_DECODED_BYTES);
    }
    let mut scene=gb_render::Scene{meshes:vec![gb_render::raster::RenderMesh{
        colors:asset.colors.clone(),vertex_roughness:asset.preview_roughness.clone(),indices:asset.indices.clone(),..Default::default()}],joints:vec![]};
    let rest=if stretch {
        let rest=gb_render::Scene{meshes:vec![gb_render::raster::RenderMesh{
            positions:asset.positions.clone(), normals:asset.normals.clone(),
            colors:asset.colors.clone(),indices:asset.indices.clone(),..Default::default()}],joints:vec![]};
        let prepared=crate::strain::ShowRest::new(&rest)?;
        Some((rest,prepared))
    } else { None };
    // Colors derive from the same mesh that will be drawn and are reused
    // across every requested camera. The ordinary renderer stays unchanged.
    let colors=|scene:&gb_render::Scene| rest.as_ref().map(|(reference,prepared)|
        crate::show::stretch_face_colors(reference,prepared,scene)).transpose();
    let rest_colors=rest.as_ref().map(|(reference,prepared)|
        crate::show::stretch_face_colors(reference,prepared,reference)).transpose()?;
    let draw=|scene:&gb_render::Scene, by_face:Option<&[Vec<[u8;3]>]>,cam:&gb_render::Camera| -> anyhow::Result<gb_render::Image> {
        match by_face {
            Some(c)=>crate::show::draw_stretch_faces(scene,c,cam,&opts),
            None=>Ok(gb_render::render(&scene.meshes,cam,&opts)),
        }
    };
    for (joint, leaf) in selected.iter().zip(leaves) {
        let bone = &asset.bones[joint.bone].name;
        let cameras = match &views {
            None => vec![joint_camera(asset,bone)?],
            Some(views) => views.iter().map(|v|shared_frame(&src,None,v,opts.width,opts.height)).collect::<anyhow::Result<Vec<_>>>()?,
        };
        let focus=views.is_none().then(||original_focus(asset,&cameras[0]));
        anyhow::ensure!(focus.as_ref().is_none_or(|f|!f.is_empty()),"joint {bone} has no visible focus");
        let mut bounds=empty_pose_bounds();
        include_pose_bounds(&mut bounds,&asset.positions,focus.as_deref());
        let mut posed=Vec::with_capacity(joint.poses.len());
        for p in &joint.poses {
            let skin=gb_motion::posed_skin(asset,Some(&clips[0]),p.time);
            include_pose_bounds(&mut bounds,&skin.0,focus.as_deref());
            posed.push(skin);
        }
        let cameras:Vec<_>=cameras.into_iter().map(|cam| fit_endpoint_camera(cam,bounds,opts.width as f64/opts.height as f64,opts.height,views.is_some())).collect();
        let pose_count = 1 + joint.poses.len();
        rom_sheet_plan(cameras.len(),pose_count)?;
        let mut by_view:Vec<Vec<(String,gb_render::Image)>> = cameras.iter().map(|_|Vec::with_capacity(pose_count)).collect();
        scene.meshes[0].positions.clone_from(&asset.positions);
        scene.meshes[0].normals.clone_from(&asset.normals);
        for ((view,cam),tiles) in view_names.iter().zip(&cameras).zip(&mut by_view) {
            tiles.push((format!("{view}: rest"), caption_tile(draw(&scene,rest_colors.as_deref(),cam)?)));
        }
        let mut poses=vec![];
        for (p,(positions,normals)) in joint.poses.iter().zip(posed) {
            scene.meshes[0].positions=positions;
            scene.meshes[0].normals=normals;
            let face_colors=colors(&scene)?;
            let degrees=p.reference.map_or(p.degrees,|r|r+p.degrees);
            let title=format!("{} {:+.0}°{}",p.label,degrees,
                p.baseline_twist.map_or(String::new(),|t|format!(" (twist {t:+.0}°)")));
            for ((view,cam),tiles) in view_names.iter().zip(&cameras).zip(&mut by_view) {
                tiles.push((format!("{view}: {title}"),caption_tile(draw(&scene,face_colors.as_deref(),cam)?)));
            }
            poses.push(json!({"pose":p.label,"time":p.time,"degrees":degrees,
                "deltaDegrees":p.degrees,"axis":p.axis,"rotation":p.rotation,
                "baselineTwist":p.baseline_twist}));
        }
        let (tiles,cols)=wrapped_tiles(by_view,pose_count)?;
        let title=format!("{bone}: {}",joint.range);
        let sheet=if stretch {crate::show::stretch_legend_sheet(&tiles,cols,&title)?}
            else {gb_render::contact_sheet(&tiles,cols,Some(&title))?};
        let path=out.join(leaf);
        sheet.save(&path)?;
        let path=path.display().to_string();
        strips.push(path.clone());
        rows.push(json!({"bone":bone,"range":joint.range,"source":joint.source,
            "reason":joint.reason,"poses":poses,"views":view_names,"sheet":path}));
    }
    let mut report=json!({"joints":rows,"note":"Rest and separately posed rotation endpoints; no intermediate samples."});
    if stretch { report["show"]=json!({"metric":"stretch","reference":"rest","samples":"each displayed pose"}); }
    gb_core::file_access::write(out.join("rom.json"),crate::jsfmt::pretty(&report)+"\n")?;
    // The full geometry/pose evidence stays in rom.json; the visible reply
    // is an index of original sheets and their endpoint labels only.
    let compact:Vec<_>=report["joints"].as_array().into_iter().flatten().map(|joint| {
        let poses:Vec<_>=joint["poses"].as_array().into_iter().flatten()
            .map(|p|json!({"pose":p["pose"],"degrees":p["degrees"]})).collect();
        json!({"bone":joint["bone"],"range":joint["range"],"poses":poses})
    }).collect();
    let mut result=json!({"strips":strips,"report":out.join("rom.json").display().to_string(),"joints":compact,"views":view_names});
    if stretch { result["show"]=report["show"].clone(); }
    Ok(result)
}

/// One strip per named joint: rest, then its six poses, labelled with the
/// angle, volume change and folded share, written as `rom_BONE.png`.
pub fn strips(asset: Asset, js: &[Joint], c: Clip, report: &Value, names: &[String], out: &std::path::Path) -> anyhow::Result<Vec<String>> {
    use crate::render::{joint_camera, render_at, RenderArgs, Source};
    gb_core::file_access::create_dir_all(out)?;
    let index: Vec<(String, usize)> = js.iter().enumerate().map(|(k, j)| (asset.bones[j.bone].name.clone(), k)).collect();
    let src = Source::Asset { asset, clips: vec![c], scenes:Default::default(),mpu:1. };
    let ra = RenderArgs { width: 600, height: 500, ..Default::default() };
    let rows: Vec<&Value> = report["joints"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let stems: Vec<_> = names.iter().map(|b| format!("rom_{b}")).collect();
    let leaves = crate::portable_name::names(&stems, ".png", 255);
    let strips: Vec<anyhow::Result<String>> = names.par_iter().zip(leaves.par_iter()).map(|(b, leaf)| {
        let k = index.iter().find(|(n, _)| n == b).ok_or_else(|| anyhow::anyhow!("no swept joint {b}"))?.1;
        let row = rows.iter().find(|r| r["bone"] == b.as_str()).ok_or_else(|| anyhow::anyhow!("no report for {b}"))?;
        let Source::Asset { asset, .. } = &src else { unreachable!() };
        let cam = joint_camera(asset, b)?;
        let mut tiles = vec![("rest".to_string(), render_at(&src, &cam, Some("rom"), 0.0, &ra)?)];
        for (i, p) in POSES.iter().enumerate() {
            let img = render_at(&src, &cam, Some("rom"), pose_time(k, i), &ra)?;
            tiles.push((format!("{p} {:+.0}° vol {:+.0}% fold {:.0}%", row["degrees"][p].as_f64().unwrap_or(0.0), -row["loss"][p].as_f64().unwrap_or(0.0) * 100.0, row["folded"][p].as_f64().unwrap_or(0.0) * 100.0), img));
        }
        let tiles=tiles.into_iter().map(|(s,img)|(s,caption_tile(img))).collect();
        let (tiles,cols)=wrapped_tiles(vec![tiles],7)?;
        let sheet = gb_render::contact_sheet(&tiles, cols, Some(&format!("{b}: bend, side, twist")))?;
        let f = out.join(leaf);
        sheet.save(&f)?;
        Ok(f.display().to_string())
    }).collect();
    strips.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_declared_endpoints_reach_actual_bones_and_mirrored_spans() {
        use gb_rig::joint_limits::{JointTable,Limit,RotationIntent,bend_about};
        let mut r: Value = serde_json::from_str(include_str!("../tests/fixtures/bodies/walker.json")).unwrap();
        // A nonzero twist baseline must still keep cone samples inside the
        // declared range, with each direction tested independently.
        r["rig"]["constraints"]["chest"] = json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":140,"twist":[10,30]});
        let fore = r["limbs"].as_array_mut().unwrap().iter_mut().find(|l| l["uid"]=="fore").unwrap();
        let spans:Vec<V3> = serde_json::from_value(fore["segments"].clone()).unwrap();
        fore["articulation"]["joints"] = json!(spans.windows(2).map(|w| json!({"axis":norm(cross(w[0],w[1])),"bend":[0,90]})).collect::<Vec<_>>());
        let recipe=gb_core::Recipe::from_value(r).unwrap();
        let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
        let table=JointTable::new(&asset,&recipe).unwrap();
        let chest=asset.bone_index["chest"];
        let sides:Vec<_>=asset.layout.limbs.iter().filter(|(_,e)|e.uid=="fore").map(|(_,e)|[
            asset.bone_index[&e.bones[0]],asset.bone_index[&e.bones[1]],asset.bone_index[&e.bones[2]]
        ]).collect();
        assert_eq!(sides.len(),2);
        let mut chosen=vec![visual_joint(chest,&table.rows[chest],None).unwrap()];
        for side in &sides { chosen.push(visual_joint(side[1],&table.rows[side[1]],None).unwrap()); }
        assert_eq!(chosen[0].poses.len(),6);
        assert!(chosen[0].source.as_deref().unwrap().starts_with("/rig/constraints/"));
        for j in &chosen[1..] { assert_eq!(j.poses.len(),2,"{:?}",j.range); }
        let c=visual_clip(&asset,&mut chosen);
        let identity=quat_to_mat3([0.,0.,0.,1.]);
        for (k,j) in chosen.iter().enumerate() {
            let RotationIntent::Declared{limit,..}=&table.rows[j.bone].intent.rotation else {panic!("no declared range")};
            for (i,p) in j.poses.iter().enumerate() {
                assert!(limit.past(p.rotation) < 1e-6);
                let (mat,points)=pose_at(&asset,Some(&c),p.time);
                let expected=quat_to_mat3(p.rotation);
                assert!(mat[j.bone].iter().zip(expected).all(|(a,b)|(*a-b).abs()<2e-6));
                if let Some(parent)=asset.bones[j.bone].parent {
                    assert!(mat[parent].iter().zip(identity).all(|(a,b)|(*a-b).abs()<2e-6));
                }
                let components=limit.excess_components(p.rotation);
                match limit {
                    Limit::Swing {..} => {
                        let at=if i<4{2}else if i==4{1}else{0};
                        assert!(components[at].abs()<1e-6,"{components:?}");
                        if i<4 { assert!((p.baseline_twist.unwrap()-10.0).abs()<1e-9); }
                    }
                    Limit::Hinge {axis,..} => {
                        let side=sides[k-1];
                        let measured=bend_about(*axis,sub(points[side[1]],points[side[0]]),sub(points[side[2]],points[side[1]])).to_degrees();
                        let bound=if i==0{90.0}else{0.0};
                        assert!((measured-bound).abs()<1e-4,"{measured} versus {bound}");
                    }
                    _=>panic!("unexpected declared limit")
                }
            }
        }
        assert_eq!(c.times.len(),11); // rest + six cone/twist + two per mirrored hinge
        // A large chest turn moves geometry outside its rest silhouette.
        // Fit one camera to the real union, then verify every endpoint
        // vertex fits that camera (with the same caption-safe margin).
        let rest_bounds=gb_rig::asset::bounds_of(&asset.positions);
        let mut union=rest_bounds;
        let posed:Vec<_>=chosen[0].poses.iter().map(|p|gb_motion::posed_skin(&asset,Some(&c),p.time).0).collect();
        for points in &posed { include_pose_bounds(&mut union,points,None); }
        assert_ne!(union,rest_bounds);
        let cam=gb_render::camera_for("side",rest_bounds.0,rest_bounds.1,None,None,1.2);
        let cam=fit_endpoint_camera(cam,union,1.2,500,true);
        let f=norm(sub(cam.target,cam.eye));
        let right=norm(cross(f,[0.,1.,0.]));
        let up=cross(right,f);
        let ty=(cam.fov_deg.to_radians()/2.).tan()*(1.-48./500.);
        for positions in std::iter::once(&asset.positions).chain(posed.iter()) {
            for p in positions.chunks_exact(3) {
                let d=sub([p[0] as f64,p[1] as f64,p[2] as f64],cam.eye);
                let z=dot(d,f);
                assert!(z>cam.near && z<cam.far);
                assert!(dot(d,right).abs() <= z*ty*1.2+1e-7);
                assert!(dot(d,up).abs() <= z*ty+1e-7);
            }
        }
    }

    #[test]
    fn visual_fallback_preserves_legacy_degrees_and_girdle_shares() {
        let r=gb_core::Recipe::from_value(json!({
            "format":"globberator.recipe","name":"rom_fallback",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"},"clay":{"voxel":0.04},
            "rig":{"spine":[{"name":"first","station":"a"},{"name":"middle","station":"b"},{"name":"last","station":"c"}]}
        })).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let table=gb_rig::joint_limits::JointTable::new(&asset,&r).unwrap();
        let bone=asset.bone_index["middle"];
        let parent=asset.bones[bone].parent.unwrap();
        let j=&Joint{bone,parent,range:"trunk",
            poses:[([1.,0.,0.],0.2),([1.,0.,0.],-0.2),([0.,1.,0.],0.3),([0.,1.,0.],-0.3),([0.,0.,1.],0.4),([0.,0.,1.],-0.4)],
            blend:0.,pivot_offset:[0.;3],zone_radius:0.,part:0.,moved:vec![],bones:vec![],moves_less:true,girdle:Some((parent,0.2))};
        let visual=visual_joint(j.bone,&table.rows[j.bone],Some(j)).unwrap();
        assert_eq!(visual.range,"no range declared");
        assert_eq!(visual.poses.len(),6);
        let old_clip=clip(&asset,std::slice::from_ref(j));
        let mut selected=vec![visual];
        let visual_clip=visual_clip(&asset,&mut selected);
        for (i,p) in selected[0].poses.iter().enumerate() {
            assert_eq!(p.degrees,j.poses[i].1.to_degrees());
            assert_eq!(pose_at(&asset,Some(&visual_clip),p.time),pose_at(&asset,Some(&old_clip),pose_time(0,i)));
        }

        let mut row=table.rows[j.bone].clone();
        row.intent.rotation=gb_rig::joint_limits::RotationIntent::Declared{source:"test".into(),
            limit:gb_rig::joint_limits::Limit::Fixed,reference_frame:None};
        assert!(visual_joint(j.bone,&row,Some(j)).unwrap().poses.is_empty());
        row.intent.rotation=gb_rig::joint_limits::RotationIntent::Declared{source:"test".into(),
            limit:gb_rig::joint_limits::Limit::Free,reference_frame:None};
        let free=visual_joint(j.bone,&row,Some(j)).unwrap();
        assert_eq!(free.range,"free: no finite range declared");
        assert_eq!(free.poses.len(),6);
    }

    #[test]
    fn visual_rows_use_existing_views_and_material_colors_with_clay_override() {
        let r=gb_core::Recipe::from_value(json!({
            "format":"globberator.recipe","name":"rom_views",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"},"clay":{"voxel":0.04},
            "rig":{"spine":[{"name":"first","station":"a"},{"name":"middle","station":"b"},{"name":"last","station":"c"}],
                "constraints":{"middle":{"type":"fixed"}}},
            "material":{"red":{"color":[1.,0.,0.]}}
        })).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let source=||crate::render::Source::Asset{asset:asset.clone(),clips:vec![],scenes:Default::default(),mpu:1.};
        let out=std::env::temp_dir().join(format!("gb_rom_views_{}",std::process::id()));
        let named=Some(vec!["middle".into()]);
        let side=Some(vec!["side".into()]);
        let one=render(source(),&r,&out.join("one"),named.clone(),8,side.clone(),false,false).unwrap();
        let two=render(source(),&r,&out.join("two"),named.clone(),8,Some(vec!["side".into(),"front".into()]),false,false).unwrap();
        let plain=render(source(),&r,&out.join("clay"),named,8,side,true,false).unwrap();
        let bytes=|report:&Value|std::fs::read(report["strips"][0].as_str().unwrap()).unwrap();
        let color=bytes(&one);
        let dimensions=|b:&[u8]|(u32::from_be_bytes(b[16..20].try_into().unwrap()),u32::from_be_bytes(b[20..24].try_into().unwrap()));
        assert_eq!(dimensions(&color),(600,550));
        assert_eq!(dimensions(&bytes(&two)),(600,1072));
        assert_ne!(bytes(&plain),color);
        assert_eq!(two["views"],json!(["side","front"]));
        assert!(two["joints"][0]["poses"].as_array().unwrap().is_empty());
        assert_eq!(two["joints"][0]["range"],"fixed");
        assert!(validate_visual_request(None,9,None).is_err());
        assert!(validate_visual_request(None,1,Some(&["wrong".into()])).is_err());
        std::fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn stretch_sheet_matches_actual_declared_endpoint_faces_and_same_camera() {
        use crate::render::{shared_frame,Source};
        let r=gb_core::Recipe::from_value(json!({
            "format":"globberator.recipe","name":"rom_stretch",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"},"clay":{"voxel":0.04},
            "rig":{"spine":[{"name":"first","station":"a"},{"name":"middle","station":"b"},{"name":"last","station":"c"}],
                "constraints":{"middle":{"type":"hinge","axis":[1,0,0],"min":-60,"max":70}}},
            "material":{"red":{"color":[1.,0.,0.]}}
        })).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let source=||Source::Asset{asset:asset.clone(),clips:vec![],scenes:Default::default(),mpu:1.};
        let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let view=Some(vec!["side".into()]);
        let named=Some(vec!["middle".into()]);
        let overlay=render(source(),&r,&root.path().join("stretch"),named.clone(),8,view.clone(),false,true).unwrap();
        let ordinary=render(source(),&r,&root.path().join("ordinary"),named,8,view,false,false).unwrap();
        assert_eq!(overlay["show"]["metric"],"stretch");
        assert!(ordinary.get("show").is_none());
        assert_eq!(overlay["joints"][0]["poses"],ordinary["joints"][0]["poses"]);
        assert_eq!(overlay["views"],ordinary["views"]);
        assert!(overlay["joints"][0]["poses"][0].get("axis").is_none());
        let saved:Value=serde_json::from_slice(&std::fs::read(overlay["report"].as_str().unwrap()).unwrap()).unwrap();
        assert!(saved["joints"][0]["poses"][0]["axis"].is_array());
        assert!(saved["joints"][0]["poses"][0]["rotation"].is_array());

        // Independently assemble the exact endpoint sheet with the shared
        // face-color helper, using actual skinned positions and one union camera.
        let table=gb_rig::joint_limits::JointTable::new(&asset,&r).unwrap();
        let bone=asset.bone_index["middle"];
        let mut selected=vec![visual_joint(bone,&table.rows[bone],None).unwrap()];
        let clip=visual_clip(&asset,&mut selected);
        assert_eq!(selected[0].poses.len(),2);
        let scene_at=|positions:Vec<f32>,normals:Vec<f32>|gb_render::Scene{
            meshes:vec![gb_render::RenderMesh{positions,normals,
                colors:asset.colors.clone(),indices:asset.indices.clone(),..Default::default()}],joints:vec![]};
        let rest=scene_at(asset.positions.clone(),asset.normals.clone());
        let prepared=crate::strain::ShowRest::new(&rest).unwrap();
        let neutral=crate::show::stretch_face_colors(&rest,&prepared,&rest).unwrap();
        let mut bounds=gb_rig::asset::bounds_of(&asset.positions);
        let endpoint_scenes:Vec<_>=selected[0].poses.iter().map(|p|{
            let (positions,normals)=gb_motion::posed_skin(&asset,Some(&clip),p.time);
            include_pose_bounds(&mut bounds,&positions,None);
            scene_at(positions,normals)
        }).collect();
        let opts=gb_render::Options{width:600,height:500,ground:true,..Default::default()};
        let src=Source::Asset{asset:asset.clone(),clips:vec![clip],scenes:Default::default(),mpu:1.};
        let cam=shared_frame(&src,None,"side",opts.width,opts.height).unwrap();
        let cam=fit_endpoint_camera(cam,bounds,opts.width as f64/opts.height as f64,opts.height,true);
        let mut tiles=vec![("side: rest".into(),caption_tile(crate::show::draw_stretch_faces(&rest,&neutral,&cam,&opts).unwrap()))];
        let mut changed=false;
        for (p,posed) in selected[0].poses.iter().zip(&endpoint_scenes) {
            let colors=crate::show::stretch_face_colors(&rest,&prepared,posed).unwrap();
            changed|=colors!=neutral;
            let degrees=p.reference.map_or(p.degrees,|r|r+p.degrees);
            let label=format!("{} {:+.0}°{}",p.label,degrees,
                p.baseline_twist.map_or(String::new(),|t|format!(" (twist {t:+.0}°)")));
            tiles.push((format!("side: {label}"),caption_tile(crate::show::draw_stretch_faces(posed,&colors,&cam,&opts).unwrap())));
        }
        assert!(changed,"actual bent skin must change at least one face color");
        let (tiles,columns)=wrapped_tiles(vec![tiles],3).unwrap();
        let expected=crate::show::stretch_legend_sheet(&tiles,columns,&format!("middle: {}",selected[0].range)).unwrap();
        let bytes=|result:&Value|std::fs::read(result["strips"][0].as_str().unwrap()).unwrap();
        assert_eq!(bytes(&overlay),expected.png(),"ROM must color the actual endpoint faces and use one legend");
        assert_ne!(bytes(&overlay),bytes(&ordinary));
    }

    #[test]
    fn wrapped_seven_pose_rows_preserve_every_rendered_pixel_and_view_order() {
        // Independently mark every pixel of each original 600x500 frame.
        // A caption or view-row bug is detectable even without rendering.
        let frame=|v:usize,p:usize| {
            let mut img=gb_render::Image::new(ROM_WIDTH,ROM_HEIGHT,[0;3]);
            for y in 0..img.h { for x in 0..img.w {
                img.set(x,y,[(v*7+p+1) as u8,(x%251) as u8,(y%251) as u8]);
            }}
            img
        };
        let views=(0..2).map(|v|(0..7).map(|p|
            (format!("view {v} pose {p}"),caption_tile(frame(v,p)))).collect()).collect();
        let (tiles,cols)=wrapped_tiles(views,7).unwrap();
        assert_eq!((cols,tiles.len()),(4,15)); // a single blank between the view groups
        let sheet=gb_render::contact_sheet(&tiles,cols,Some("wrapped")).unwrap();
        assert_eq!((sheet.w,sheet.h),(2400,28+4*(ROM_HEIGHT+ROM_CAPTION)));
        for v in 0..2 {for p in 0..7 {
            let i=v*8+p;
            let ox=(i%cols)*ROM_WIDTH;
            let oy=28+(i/cols)*(ROM_HEIGHT+ROM_CAPTION)+ROM_CAPTION;
            let original=frame(v,p);
            for y in 0..ROM_HEIGHT {
                let a=(oy+y)*sheet.w+ox;
                let b=y*ROM_WIDTH;
                assert_eq!(&sheet.px[a..a+ROM_WIDTH],&original.px[b..b+ROM_WIDTH]);
            }
        }}
        assert!(rom_sheet_plan(usize::MAX,7).is_err());
    }

    #[test]
    fn actual_seven_pose_stretch_sheet_wraps_at_2400() {
        let r=gb_core::Recipe::from_value(json!({
            "format":"globberator.recipe","name":"rom_wrap",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"},"clay":{"voxel":0.04},
            "rig":{"spine":[{"name":"first","station":"a"},{"name":"middle","station":"b"},{"name":"last","station":"c"}],
                "constraints":{"middle":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":60,"twist":[-30,30]}}}
        })).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let src=crate::render::Source::Asset{asset,clips:vec![],scenes:Default::default(),mpu:1.};
        let dir=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let v=render(src,&r,dir.path(),Some(vec!["middle".into()]),8,Some(vec!["side".into()]),false,true).unwrap();
        assert_eq!(v["joints"][0]["poses"].as_array().unwrap().len(),6);
        let png=std::fs::read(v["strips"][0].as_str().unwrap()).unwrap();
        let w=u32::from_be_bytes(png[16..20].try_into().unwrap()) as usize;
        let h=u32::from_be_bytes(png[20..24].try_into().unwrap()) as usize;
        assert_eq!(w,2400);
        assert!(h>28+2*(ROM_HEIGHT+ROM_CAPTION) && h<=28+2*(ROM_HEIGHT+ROM_CAPTION)+ROM_MAX_LEGEND);
        let saved:Value=serde_json::from_slice(&std::fs::read(v["report"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(saved["joints"][0]["poses"].as_array().unwrap().len(),6);
        assert!(saved["joints"][0]["poses"].as_array().unwrap().iter().all(|p|p["rotation"].is_array()));
    }

    /// A sum split among threads rounds differently from run to run, enough to
    /// tip a left and right that are alike.
    #[test]
    fn a_volume_is_the_same_to_the_last_bit_every_time() {
        let p: Vec<f32> = (0..90_000).map(|i| ((i * 7919) % 10_007) as f32 * 1e-3 + 0.1).collect();
        let idx: Vec<u32> = (0..30_000).collect();
        let first = mesh_volume(&p, &idx);
        assert!((0..200).all(|_| mesh_volume(&p, &idx).to_bits() == first.to_bits()));
    }
}
