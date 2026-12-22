use gb_clay::{BoneWeights, Join, Owner, Prim};
use gb_core::{json, math::*, Recipe, Spine};
use gb_core::{diagnostic::Diagnostic, identity::Side};
use gb_parts::{self as parts, BoneSpec, DirectMesh};
use anyhow::{anyhow, bail, ensure, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone)]
pub struct Trunk {
    pub bones: Vec<BoneSpec>,
    pub weights: BoneWeights,
    pub arcs: Vec<f64>,
    pub names: Vec<String>,
}
impl Trunk {
    /// The trunk bone that owns a given arc-length position.
    pub fn bone_at(&self, s: f64) -> &str {
        let mut k = 0;
        for (i, a) in self.arcs.iter().enumerate() { if s >= a - 1e-9 { k = i; } }
        &self.names[k]
    }
}

fn spine_rig(spine: &Arc<Spine>, rig: &Value) -> Result<Trunk> {
    let chain: Vec<(String, String)> = match rig.get("spine").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a.iter().map(|c| (json::s(c, "name").unwrap_or("").to_string(), json::s(c, "station").unwrap_or("").to_string())).collect(),
        _ => {
            let st = &spine.stations;
            vec![("pelvis".into(), st[0].id.clone()), ("chest".into(), st[st.len() / 2].id.clone()), ("head".into(), st[st.len() - 1].id.clone())]
        }
    };
    let mut bones = vec![BoneSpec::new("root", None, [0.0; 3])];
    let mut parent = "root".to_string();
    let mut arcs = vec![];
    for (name, station) in &chain {
        let st = &spine.stations[spine.station(station)?];
        bones.push(BoneSpec::new(name, Some(&parent), st.p()));
        arcs.push(spine.arc_of(station)?);
        parent = name.clone();
    }
    let names: Vec<String> = chain.iter().map(|c| c.0.clone()).collect();
    let mids: Vec<f64> = arcs.iter().enumerate().map(|(i, a)| if i < arcs.len() - 1 { (a + arcs[i + 1]) / 2.0 } else { a + 1e-3 }).collect();
    let (sp, nm) = (spine.clone(), names.clone());
    let weights: BoneWeights = Arc::new(move |p: V3| {
        let s = sp.project(p);
        if s <= mids[0] { return vec![(nm[0].clone(), 1.0)]; }
        for i in 0..mids.len() - 1 {
            if s <= mids[i + 1] {
                let t = (s - mids[i]) / (mids[i + 1] - mids[i]);
                return vec![(nm[i].clone(), 1.0 - t), (nm[i + 1].clone(), t)];
            }
        }
        vec![(nm[nm.len() - 1].clone(), 1.0)]
    });
    Ok(Trunk { bones, weights, arcs, names })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipContacts { TerminalMesh, Anatomical, TipMesh }

#[derive(Clone, Debug)]
pub struct LimbEntry {
    /// Constructor output used for both the physical chain and motion.
    pub resolved: Arc<Value>,
    pub uid: String,
    pub role: String,
    pub side: f64,
    pub suffix: String,
    pub joints: Vec<V3>,
    pub bones: Vec<String>,
    pub parent_bone: String,
    /// The spine bone the limb hangs from (its girdle's parent, if it has one).
    pub spine_bone: String,
    pub contacts: Vec<(String, V3)>,
    pub tip_contacts: TipContacts,
    /// The actual socket used for seating, which can differ from the role's
    /// conventional class in legacy chain recipes.
    pub tip_socket: Option<String>,
    pub tip_bone: Option<String>,
    /// The actual placed tip frame and hinge channels, separate from the foot-roll frame.
    pub tip_anim: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct PartEntry { pub uid: String, pub part: String, pub origin: V3, pub bone: String, pub size: f64, pub pitch: f64, pub anim: Option<Value> }

#[derive(Clone)]
pub struct Layout {
    pub spine: Option<Arc<Spine>>,
    pub sockets: Vec<crate::core_body::Socket>,
    pub trunk: Trunk,
    pub bones: Vec<BoneSpec>,
    pub primitives: Vec<Prim>,
    pub meshes: Vec<DirectMesh>,
    pub contacts: Vec<(String, V3)>,
    pub limbs: Vec<(String, LimbEntry)>,
    pub anatomy: crate::graph::ResolvedAnatomy,
    pub parts: Vec<PartEntry>,
    /// Fit report of library parts (seat, size, host-relative and shape ratios).
    pub fits: Vec<Value>,
    /// How each appendage's clay group joins the body: at its root only.
    pub joins: Vec<Join>,
    /// The root bone of each join, in the same order.
    pub join_bones: Vec<String>,
    /// Uids that intentionally share the host's full blend and skin.
    pub continuous: HashSet<String>,
    /// Per-primitive shell indices, empty for a single field. 0 is the body.
    pub(crate) shells: Vec<usize>,
    /// Names for shells 1.. in generator order.
    pub(crate) independent: Vec<String>,
    /// Authored joint trees (`skeleton.joints`), placed.
    pub skeleton: crate::skeleton::Skeleton,
    /// Membranes spanned between anchor rails, with their meshes' indices.
    pub membranes: Vec<crate::features::MembraneEntry>,
    /// Volumes swept along anchor paths, per side.
    pub volumes: Vec<crate::features::VolumeEntry>,
    /// Source regions: the instances (uid and side suffix) the surface is
    /// attributed to, `body` first.
    pub regions: Vec<String>,
    /// Region of each primitive and of each direct mesh, as indices into `regions`.
    pub prim_region: Vec<u32>,
    pub mesh_region: Vec<u32>,
    /// Enabled sculpt operations, by side, in stack order.
    pub sculpt: Vec<crate::sculpt::SculptOp>,
    /// Every sculpt operation (disabled ones included), for the report.
    pub sculpt_entries: Vec<crate::sculpt::Entry>,
}

/// How a spine-mounted limb or procedural part sits in its mount frame.
///
/// Version 1 builds attachments along world axes (x outward, mirrored by
/// side). On a version 2 trunk an attachment follows the transported frame:
/// it is built as before, then turned about its root so world X, Y and Z land
/// on the frame's lateral, up and tangent axes. `mount.frame: "world"` keeps
/// the version 1 orientation; `migrate` writes it wherever the turn would
/// change existing geometry. The side sign still mirrors the local x before
/// the turn, so a pair stays opposite across the local lateral axis.
#[derive(Clone, Copy)]
struct Turn { pivot: V3, axes: [V3; 3] }
impl Turn {
    fn of(spine: Option<&Spine>, mount: &Value, item: &str) -> Result<Option<[V3; 3]>> {
        let Some(sp) = spine.filter(|s| s.is_curved()) else { return Ok(None) };
        match mount.get("frame").map(|v| v.as_str()) {
            None | Some(Some("local")) => {}
            Some(Some("world")) => return Ok(None),
            _ => bail!("{item}: mount.frame must be \"local\" (follow the trunk, the default) or \"world\""),
        }
        let f = sp.frame_at(mount.get("bind").unwrap_or(&Value::Null))?;
        let axes = [f.lateral, f.up, f.tangent];
        Ok(if gb_clay::prim::is_identity(axes) { None } else { Some(axes) })
    }
    /// A left-authored offset for one side, in the frame when it turns.
    fn offset(axes: Option<[V3; 3]>, off: V3, side: f64) -> V3 {
        let m = [side * off[0], off[1], off[2]];
        match axes { None => m, Some(a) => add(add(scale(a[0], m[0]), scale(a[1], m[1])), scale(a[2], m[2])) }
    }
    fn point(&self, p: V3) -> V3 {
        let d = sub(p, self.pivot);
        add(self.pivot, add(add(scale(self.axes[0], d[0]), scale(self.axes[1], d[1])), scale(self.axes[2], d[2])))
    }
    fn prims(&self, prims: &mut [Prim]) {
        for q in prims { *q = q.clone().rotated_about(self.pivot, self.axes); }
    }
    fn bones(&self, bones: &mut [BoneSpec]) { for b in bones { b.position = self.point(b.position); } }
    fn meshes(&self, meshes: &mut [DirectMesh]) {
        for m in meshes {
            for v in m.positions.chunks_exact_mut(3) {
                let p = self.point([v[0] as f64, v[1] as f64, v[2] as f64]);
                v.copy_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
            }
        }
    }
    fn contacts(&self, contacts: &mut [(String, V3)]) { for c in contacts { c.1 = self.point(c.1); } }
    /// A tip's capability frame (columns) turns with its limb; `mirror` is the
    /// pair's mirror-plane normal, which `rig.reflection` checks against.
    fn anim(&self, anim: &mut Option<Value>) {
        let Some(a) = anim.as_mut() else { return };
        if let Some(cols) = a.get("frame").and_then(Value::as_array).cloned() {
            let turned: Vec<Value> = cols.iter().map(|c| match json::v3(c) {
                Some(v) => serde_json::json!(add(add(scale(self.axes[0], v[0]), scale(self.axes[1], v[1])), scale(self.axes[2], v[2]))),
                None => c.clone(),
            }).collect();
            a["frame"] = Value::Array(turned);
        }
        a["mirror"] = serde_json::json!(self.axes[0]);
    }
}

/// The axes `[lateral, up, tangent]` that turn a spine-mounted item's
/// authored frame into world space, or `None` when it is authored in world
/// space (version 1, a straight trunk or `mount.frame: "world"`).
pub fn mount_axes(spine: Option<&Spine>, mount: &Value) -> Result<Option<[V3; 3]>> {
    Turn::of(spine, mount, "mount")
}

/// The axes of the spine mount that ultimately carries item `uid`: a limb's
/// or spine part's own mount, or, for a part `on` a part or `onLimb` a limb,
/// its host's. `None` where that mount is authored in world space.
pub fn host_axes(recipe: &Recipe, spine: Option<&Spine>, uid: &str) -> Result<Option<[V3; 3]>> {
    let mut cur = uid.to_string();
    for _ in 0..32 {
        if let Some(l) = recipe.limbs().iter().find(|l| json::s(l, "uid") == Some(cur.as_str())) {
            return Turn::of(spine, l.get("mount").unwrap_or(&Value::Null), &format!("limb {cur}"));
        }
        let Some(p) = recipe.parts().iter().find(|p| json::s(p, "uid") == Some(cur.as_str())) else { return Ok(None) };
        match (json::s(p, "on"), json::s(p, "onLimb")) {
            (Some(h), _) | (None, Some(h)) => cur = h.to_string(),
            (None, None) => return match p.get("mount") {
                Some(m) if m.get("bind").is_some() => Turn::of(spine, m, &format!("part {cur}")),
                _ => Ok(None),
            },
        }
    }
    Ok(None)
}

/// The trunk bone that carries a spine mount. Version 1 projects the mounted
/// point onto the midline. A version 2 trunk uses the mount's own position
/// along the curve, so both sides of a pair hang from the same bone however
/// the trunk bends between them.
fn mount_bone(trunk: &Trunk, spine: &Spine, mount: &Value, point: V3) -> Result<String> {
    let s = if spine.is_curved() { spine.bind_arc(mount.get("bind").unwrap_or(&Value::Null))? } else { spine.project(point) };
    Ok(trunk.bone_at(s).to_string())
}

/// A `prims` part whose shapes are weighted along existing joints
/// (`params.joints`, exact bone names). Shapes are authored world-aligned,
/// relative to the first joint. Returns the clay and the bone it hangs from.
fn joined_prims(part: &Value, index: usize, bones: &[BoneSpec], cell: f64) -> Result<(Vec<Prim>, Vec<DirectMesh>, String)> {
    let uid = json::s(part, "uid").unwrap_or("");
    let names: Vec<String> = part["params"]["joints"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    if names.len() < 2 {
        return Err(Diagnostic::error("recipe.invalidField", uid, format!("/parts/{index}/params/joints"),
            "joints needs two or more bone names", "List the joints the shapes follow, root first").into());
    }
    if part.get("mirror") == Some(&Value::Bool(true)) || part.get("mount").is_some() || part.get("on").is_some() || part.get("onLimb").is_some() {
        return Err(Diagnostic::error("rig.ambiguousHost", uid, format!("/parts/{index}/params/joints"),
            "a part that follows joints takes its place from them", "Remove mount, on, onLimb and mirror").into());
    }
    let mut chain = vec![];
    for (k, n) in names.iter().enumerate() {
        let b = bones.iter().find(|b| &b.name == n).ok_or_else(|| Diagnostic::error("rig.unknownParent", uid,
            format!("/parts/{index}/params/joints/{k}"), format!("no bone {n}"), "Name an existing joint or bone"))?;
        chain.push(b.position);
    }
    let origin = chain[0];
    let mut params = part["params"].clone();
    params.as_object_mut().unwrap().remove("joints");
    params["chain"] = serde_json::json!(chain.iter().map(|p| sub(*p, origin)).collect::<Vec<_>>());
    params["_bones"] = serde_json::json!(names);
    let out = parts::prims::prims(uid, 1.0, "", origin, &names[0], &params, cell)?;
    Ok((out.primitives, out.meshes, names[0].clone()))
}

fn sides(item: &Value) -> Vec<(f64, &'static str)> {
    if item.get("mirror") == Some(&Value::Bool(false)) { vec![(1.0, "")] } else { vec![(1.0, "_L"), (-1.0, "_R")] }
}

/// Preserve recipe order whenever it already satisfies the parent graph.
fn attachment_order(recipe:&Recipe)->Result<Vec<&Value>> {
    let path = |part: &Value, field: &str| {
        let i = recipe.parts().iter().position(|p| p["uid"] == part["uid"]).unwrap();
        format!("/parts/{i}/{field}")
    };
    let mut todo:Vec<_>=recipe.parts().iter().collect();
    let mut done=HashSet::new();
    let mut order=Vec::new();
    for p in &todo {
        let uid = json::s(p,"uid").unwrap();
        if ["on","onLimb","mount"].iter().filter(|key| !p[**key].is_null()).count() > 1 {
            return Err(Diagnostic::error("rig.ambiguousHost",uid,path(p,"mount"),
                "multiple host selectors", "Choose one of on, onLimb or mount").into());
        }
        if let Some(host)=json::s(p,"onLimb") {
            if !recipe.limbs().iter().any(|l|l["uid"]==host) {
                return Err(Diagnostic::error("rig.unknownHost",uid,path(p,"onLimb"),
                    format!("no limb {host}"),"Choose an existing limb UID").into());
            }
        }
        if let Some(host)=json::s(p,"on") {
            if !todo.iter().any(|h|h["uid"]==host) {
                return Err(Diagnostic::error("rig.unknownHost",uid,path(p,"on"),
                    format!("no part {host}"),"Choose an existing part UID").into());
            }
        }
    }
    while !todo.is_empty() {
        let i=todo.iter().position(|p|json::s(p,"on").is_none_or(|h|done.contains(h)))
            .ok_or_else(|| Diagnostic::error("rig.cycle",json::s(todo[0],"uid").unwrap(),
                path(todo[0],"on"), "cyclic part host dependencies", "Move one part to the body or a different host"))?;
        let next=todo.remove(i);
        done.insert(json::s(next,"uid").unwrap());
        order.push(next);
    }
    Ok(order)
}

/// The terminal class advertised by the constructor. Legacy chain authors
/// can supply a family, otherwise the limb role supplies the conventional class.
pub fn terminal_class(limb: &Value) -> Option<String> {
    let generator = json::s(limb, "generator").unwrap_or("chain");
    if generator != "chain" {
        return json::s(&parts::library::spec(generator)["motion"]["socket"], "kind").map(str::to_owned);
    }
    if let Some(class) = json::s(limb, "family")
        .and_then(|id| parts::library::load(id).ok())
        .and_then(|data| json::s(&data["socket"], "kind").map(str::to_owned))
    {
        return Some(class);
    }
    let role = json::s(limb, "role").unwrap_or_default().to_ascii_lowercase();
    if role.contains("leg") || role == "foot" {
        Some("foot".into())
    } else if role.contains("arm") || role.contains("tail") || role == "hand" {
        Some("hand".into())
    } else {
        None
    }
}

fn validate_chain(limb: &Value, index: usize) -> Result<()> {
    let uid = json::s(limb, "uid").unwrap_or_default();
    let fail = |code, field, message, fix| Diagnostic::error(
        code, uid, format!("/limbs/{index}/{field}"), message, fix);
    let spans = limb["segments"].as_array().ok_or_else(|| fail("rig.invalidChain", "segments",
        "segments must be an array of joint offsets", "Supply one [x,y,z] vector per span"))?;
    ensure!(!spans.is_empty() && spans.iter().all(|v| {
        v.as_array().is_some_and(|a| a.len() == 3) && json::v3(v).is_some_and(|span| len(span) > 1e-10)
    }), fail("rig.invalidChain", "segments", "empty, malformed or zero-length segment",
        "Supply nonzero [x,y,z] joint offsets"));
    ensure!(limb["radii"].as_array().is_some_and(|r| {
        r.len() == spans.len() + 1 && r.iter().all(|v| v.as_f64().is_some_and(|n| n >= 0.))
    }), fail("rig.invalidChain", "radii", "missing or negative joint radii",
        "Supply one nonnegative radius per joint including the terminal"));
    if let Some(names) = limb.get("joints").filter(|v| !v.is_null()) {
        ensure!(names.as_array().is_some_and(|a| {
            a.len() == spans.len() && a.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty()))
        }), fail("rig.invalidChain", "joints", "segment and joint-name counts disagree",
            "Supply one name per segment or omit joints for default names"));
    }
    for field in ["forward", "up"] {
        if let Some(v) = limb["tip"].get(field).filter(|v| !v.is_null()) {
            ensure!(v.as_array().is_some_and(|a| a.len() == 3) && json::v3(v).is_some(),
                fail("rig.invalidFrame", "tip", "invalid forward or up vector", "Supply [x,y,z] directions"));
        }
    }
    parts::articulation::read(limb, spans.len()).map_err(|e| Diagnostic::error("rig.invalidArticulation", uid,
        format!("/limbs/{index}/articulation"), e.to_string(), "See rust/docs/rig-controls.md, Articulation"))?;
    Ok(())
}

fn validate_basis(basis: [V3; 3], id: &str) -> Result<()> {
    let [x, y, z] = basis;
    ensure!((dot(cross(x, y), z).abs() - 1.).abs() < 1e-6
        && basis.iter().all(|axis| (len(*axis) - 1.).abs() < 1e-6), "rig.invalidFrame: {id}");
    Ok(())
}

/// Resolve a site on the already placed chain. `at` is measured in spans
/// using the same convention for catalog parts and authored shapes.
/// A polar site on a limb: `theta` turns about the segment from the side
/// facing the limb's up. Up is world +Y, or on a turned trunk the limb
/// mount's own up, which lies in the pair's mirror plane, so the right site
/// at 180 - theta is the local mirror of the left one.
fn limb_site(limb: &LimbEntry, at: f64, theta: f64, axes: Option<[V3; 3]>) -> (V3, V3, V3, String) {
    let jn = &limb.joints;
    let at = clamp(at, 0.0, 1.0) * (jn.len() - 1) as f64;
    let k = (at.floor() as usize).min(jn.len() - 2);
    let (pa, pb) = (jn[k], jn[k + 1]);
    let d = norm(sub(pb, pa));
    let (up, fwd) = axes.map_or(([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]), |a| (a[1], a[2]));
    let mut e90 = sub(up, scale(d, dot(d, up)));
    if len(e90) < 0.2 { e90 = sub(fwd, scale(d, dot(d, fwd))); }
    let e90 = norm(e90);
    let e0 = norm(cross(e90, d));
    let th = theta.to_radians();
    let n = norm(add(scale(e0, th.cos()), scale(e90, th.sin())));
    (lerp3(pa, pb, at - k as f64), n, d, limb.bones[k].clone())
}

pub fn layout(recipe: &Recipe) -> Result<Layout> {
    recipe.validate()?;
    crate::params::refuse(recipe)?;
    crate::connect::validate(recipe)?;
    let ordered_parts = attachment_order(recipe)?;
    let body = recipe.get("body");
    let cell = json::f(recipe.get("clay"), "voxel", 0.008) * 0.75;
    let spine = if recipe.get("spine").is_null() { None } else { Some(Arc::new(recipe.spine()?)) };
    let (trunk, mut primitives, sockets) = if let Some(sp) = &spine {
        (spine_rig(sp, recipe.get("rig"))?, vec![], vec![])
    } else { crate::core_body::build(body,cell)? };
    let mut bones = trunk.bones.clone();
    let mut anatomy = crate::graph::ResolvedAnatomy::new(&bones);
    let mut surfaces = crate::surface::Surfaces::default();
    let mut meshes = vec![];
    let mut contacts = vec![];
    let mut limbs = vec![];
    let mut part_entries: Vec<PartEntry> = vec![];
    let mut fits: Vec<Value> = vec![];
    // A library tip's socket radius, measured on the left of each pair.
    let mut socket_radius: HashMap<String, f64> = HashMap::new();
    let strict = recipe.version() >= gb_core::recipe::STRICT_VERSION;
    let mut sockets_out: Vec<crate::core_body::Socket> = vec![];
    // Prims parts that weight their shapes along named joints wait for the skeleton.
    let mut deferred: Vec<(&Value, usize)> = vec![];

    if let Some(spine) = spine.as_ref().filter(|_| !body.is_null()) {
        let id = json::s(body, "part").unwrap_or("");
        let params = json::obj(body, "params");
        let p = match id {
            "spine_body" => {
                parts::body::spine_body(&spine, trunk.weights.clone(), &params)
            }
            "profile_body" => parts::body::profile_body(trunk.weights.clone(), &params),
            _ => return Err(parts::missing("body", id, parts::BODY_IDS)),
        };
        primitives.push(p);
    }

    let body_primitives = primitives.len();
    for (limb_index, limb) in recipe.limbs().iter().enumerate() {
        let gen = json::s(limb, "generator").unwrap_or("chain");
        if !parts::LIMB_IDS.contains(&gen) { return Err(parts::missing("limb", gen, parts::LIMB_IDS)); }
        let resolved = Arc::new(parts::native::resolve(limb)?);
        let limb = resolved.as_ref();
        validate_chain(limb, limb_index)?;
        if let Some(tip)=limb.get("tip").filter(|v|!v.is_null()) {
            let forward=json::v3k(tip,"forward").unwrap_or([0.,0.,1.]);
            let up=json::v3k(tip,"up").unwrap_or([0.,1.,0.]);
            if len(cross(forward,up)) < 1e-9 { bail!("rig.invalidFrame: {}.tip",limb["uid"]); }
        }
        let uid = json::s(limb, "uid").unwrap();
        for (side, suffix) in sides(limb) {
            let axes = Turn::of(spine.as_deref(), &limb["mount"], &format!("limb {uid}"))?;
            let (point, owner, socket) = if let Some(sp) = &spine {
                let mount = sp.mount_point(&limb["mount"],side)?;
                validate_basis([mount.frame.lateral, mount.frame.up, mount.frame.tangent], uid)?;
                (mount.point,None,None)
            } else {
                let s=crate::core_body::socket(&sockets,&limb["mount"],side).map_err(|error| {
                    Diagnostic::error("socket.incompatible", uid, format!("/limbs/{limb_index}/mount/socket"),
                        error.to_string(), "Choose a core socket that has the required mirrored counterpart")
                })?;
                (s.point,Some(s.owner.clone()),Some(s.name.clone()))
            };
            // Construction offsets move the chain and everything mounted on it.
            let point = if let Some(v) = limb.get("rootOffset") {
                let [x, y, z]: V3 = serde_json::from_value(v.clone())
                    .map_err(|_| anyhow!("{uid}.rootOffset must be [x,y,z] in recipe units"))?;
                add(point, Turn::offset(axes, [x, y, z], side))
            } else { point };
            let turn = axes.map(|axes| Turn { pivot: point, axes });
            let contacts_start = contacts.len();
            let spine_bone = match owner { Some(o) => o, None => mount_bone(&trunk, spine.as_ref().unwrap(), &limb["mount"], point)? };
            let bone_start = bones.len();
            let mesh_start = meshes.len();
            let mut lo = parts::limb::chain(limb, side, suffix, point, &spine_bone);
            if gen != "chain" { parts::native::sculpt(limb, &mut lo, side, suffix, cell)?; }
            // The limb hangs from its girdle when it has one.
            let parent_bone = lo.girdle.clone().unwrap_or_else(|| spine_bone.clone());
            let limb_bones: Vec<String> = lo.out.bones.iter().map(|b| b.name.clone()).filter(|n| Some(n) != lo.girdle.as_ref()).take(lo.joints.len()).collect();
            bones.extend(lo.out.bones.iter().cloned());
            meshes.append(&mut lo.out.meshes);
            let limb_prims_start = primitives.len();
            surfaces.begin(limb, suffix, limb_prims_start)?;
            // `shapes`: the limb's clay authored along its chain (a flipper blade, a
            // wing, a fin) in the limb frame (x outward, y up, z forward from the
            // mount), weighted along its own bones; replaces the round tubes.
            if let Some(shapes) = limb.get("shapes").filter(|v| v.is_array()) {
                let joints_local: Vec<Value> = lo.joints.iter().map(|jt| { let d = sub(*jt, point); serde_json::json!([d[0] * side, d[1], d[2]]) }).collect();
                let mut params = serde_json::json!({"shapes": shapes, "chain": joints_local, "_bones": limb_bones,
                    "blend": json::f(limb, "shapeBlend", 0.02)});
                if let Some(t) = limb.get("tone") { params["tone"] = t.clone(); }
                let out = parts::prims::prims(&format!("{uid}{suffix}"), side, suffix, point, &parent_bone, &params, cell)?;
                primitives.extend(out.primitives);
                meshes.extend(out.meshes);
                // The girdle's own clay (its first primitive) stays.
                if lo.girdle.is_some() { primitives.push(lo.out.primitives[0].clone()); }
            } else {
                primitives.extend(lo.out.primitives.iter().cloned());
            }
            let mut entry = LimbEntry {
                resolved: resolved.clone(),
                uid: uid.into(), role: json::s(limb, "role").unwrap_or("").into(), side, suffix: suffix.into(),
                joints: lo.joints.clone(), bones: limb_bones, parent_bone, spine_bone,
                contacts: vec![], tip_contacts: TipContacts::TerminalMesh, tip_socket: None,
                tip_bone: lo.out.anim.as_ref().map(|_|lo.terminal.clone()), tip_anim: lo.out.anim.clone(),
            };
            let tip = limb.get("tip").unwrap_or(&Value::Null);
            if !tip.is_null() {
                let id = json::s(tip, "part").unwrap_or("");
                let contacts_mode = match tip.get("contactMode") {
                    None => TipContacts::TerminalMesh,
                    Some(v) if v == "anatomical" => TipContacts::Anatomical,
                    Some(v) if v == "tipMesh" => TipContacts::TipMesh,
                    Some(_) => bail!("limb {uid}: tip.contactMode must be anatomical or tipMesh (or omitted for the default)"),
                };
                if contacts_mode != TipContacts::TerminalMesh && (id == "paw_digitigrade" || !parts::library::exists(id)) {
                    bail!("limb {uid}: tip.contactMode {} requires a library foot tip", tip["contactMode"]);
                }
                if id == "prims" || parts::prims::TIP_PRESETS.contains(&id) {
                    // Stock presets are sized from the limb's end radius; "prims" takes explicit shapes.
                    let mut params = json::obj(tip, "params");
                    let u = json::nums(limb.get("radii").unwrap_or(&Value::Null)).last().copied().unwrap_or(0.03)
                        * json::f(&params, "size", 1.0) * json::fo(limb, "scale").unwrap_or(1.0);
                    if id != "prims" {
                        let mut base = parts::prims::tip_preset(id, u).unwrap();
                        for (k, v) in params.as_object().cloned().unwrap_or_default() { base[k] = v; }
                        params = base;
                    }
                    if params.get("yaw").is_none() {
                        if let Some(f) = json::v3k(tip, "forward") { params["yaw"] = serde_json::json!(f[0].atan2(f[2]).to_degrees()); }
                    }
                    let t = parts::prims::prims(&format!("{uid}_tip"), side, suffix, *lo.joints.last().unwrap(), &lo.terminal, &params, cell)?;
                    primitives.extend(t.primitives);
                    meshes.extend(t.meshes);
                    for (k, p) in &t.contacts { contacts.push((format!("{uid}{suffix}.{k}"), *p)); }
                    entry.contacts = t.contacts;
                    if let Some(t) = turn {
                        t.bones(&mut bones[bone_start..]); t.prims(&mut primitives[limb_prims_start..]);
                        t.meshes(&mut meshes[mesh_start..]); t.contacts(&mut contacts[contacts_start..]);
                        t.contacts(&mut entry.contacts); for j in entry.joints.iter_mut() { *j = t.point(*j); }
                        t.anim(&mut entry.tip_anim);
                    }
                    anatomy.record(uid, Side::from_suffix(suffix), "limb", None, socket,
                        &entry.spine_bone, &bones[bone_start..])?;
                    anatomy.set_direct_skin_supports(&meshes[mesh_start..]);
                    limbs.push((format!("{uid}{suffix}"), entry));
                    continue;
                }
                if id != "paw_digitigrade" && parts::library::exists(id) {
                    // A library tip, seated on the chain end like the Python place_tips.
                    let data = parts::library::load(id)?;
                    if data["attach"] != "tip" { bail!("limb {uid}: library part {id} is not a tip"); }
                    let mount = data["mount"].clone();
                    let kinds = mount["kinds"].as_array();
                    let compatible = |kind: &str| kinds.is_some_and(|ks| ks.iter().any(|k| k.as_str() == Some(kind)));
                    let family = json::s(limb, "family").and_then(|f| parts::library::load(f).ok());
                    let family_kind = family.as_ref().and_then(|f| json::s(&f["socket"], "kind")).filter(|k| compatible(k));
                    let role = json::s(limb, "role").unwrap_or("").to_ascii_lowercase();
                    let role_kind = if role.contains("leg") { Some("foot") }
                        else if role.contains("arm") || role.contains("tail") || role == "hand" { Some("hand") }
                        else { None };
                    let kind = family_kind.or_else(|| role_kind.filter(|k| compatible(k)))
                        .or_else(|| kinds.and_then(|ks| ks.first()).and_then(Value::as_str)).unwrap_or("hand");
                    let radius = json::f(&mount, "radius", 0.05);
                    let authored = json::nums(limb.get("radii").unwrap_or(&Value::Null)).last().copied().unwrap_or(0.03) * json::fo(limb, "scale").unwrap_or(1.0);
                    let n = lo.joints.len();
                    // The socket matches the limb end as built (the clay), not the authored radius.
                    let end_j = lo.joints[n - 1];
                    // In version 2, measured once per pair, on the left: the clay is
                    // voxelized on a world grid, so each side would read a slightly
                    // different radius and scale its tip differently. Version 1 keeps
                    // measuring each side, as it always has.
                    let measured = match socket_radius.get(uid) {
                        Some(r) if strict && side < 0.0 => *r,
                        _ => -primitives[limb_prims_start..].iter().filter(|q| !q.subtract).map(|q| q.sdf(end_j)).fold(f64::INFINITY, f64::min),
                    };
                    if strict && side > 0.0 { socket_radius.insert(uid.to_string(), measured); }
                    let rlast = if measured > 1e-6 { measured } else { authored };
                    let mut seg = sub(lo.joints[n - 1], lo.joints[n - 2]);
                    if side < 0.0 { seg[0] = -seg[0]; }
                    let end = lo.joints[n - 1];
                    let origin = if side < 0.0 { [-end[0], end[1], end[2]] } else { end };
                    let basis = parts::library::tip_frame(kind, seg);
                    validate_basis(basis, uid)?;
                    let params = json::obj(tip, "params");
                    // By default match the socket to the built limb end. Proportion
                    // extremes are reported below, not silently resized.
                    let limb_len: f64 = lo.joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
                    let mut size_from = if params.get("size").is_some() { "params" } else { "socket" };
                    // Measured on the seated geometry at a trial size, scaled into the limb.
                    let sc = rlast / radius;
                    let ratios = |params: &Value| -> Result<(f64, f64)> {
                        let m = parts::library::measure_sized(id, params, Some(radius), true)?;
                        Ok((m.extents[0] * sc / (2.0 * rlast).max(1e-9), m.extents[2] * sc / limb_len.max(1e-9)))
                    };
                    // `fit: {length, width}` (fractions of the limb's length and its end's
                    // width): solve the tip's uniform scale for the anatomy the agent wants,
                    // letting the socket differ from the limb end. Without it, the socket
                    // matches the limb end (the Python rule) and the report flags extremes.
                    let mut tip_scale = sc;
                    if let Some(fit) = tip.get("fit").filter(|f| f.is_object()) {
                        let (w1, l1) = ratios(&params)?;
                        let mut logs = vec![];
                        for (key, measured) in [("length", l1), ("width", w1)] {
                            if let Some(value) = fit.get(key) {
                                let ratio = value.as_f64().filter(|v| v.is_finite() && *v > 0.0)
                                    .ok_or_else(|| anyhow!("limb {uid}: tip.fit.{key} must be a positive number"))?;
                                logs.push(ratio.ln() - measured.max(1e-9).ln());
                            }
                        }
                        if !logs.is_empty() { tip_scale = sc * (logs.iter().sum::<f64>() / logs.len() as f64).exp(); size_from = "fit"; }
                    }
                    let pl = parts::library::Placement { uid: &format!("{uid}_tip"), suffix, side, origin, basis, host_bone: &lo.terminal, cell, seated: Some(radius) };
                    let t = parts::library::place_with_detail(id, &pl, &params, json::v3k(tip, "rot"), tip_scale,gen!="chain")?;
                    if contacts_mode != TipContacts::TerminalMesh && (kind != "foot" || !role.contains("leg")) {
                        bail!("limb {uid}: tip.contactMode {} requires a leg with a foot socket ({id})", tip["contactMode"]);
                    }
                    if contacts_mode == TipContacts::Anatomical {
                        if t.contacts.len() != 3 {
                            bail!("limb {uid}: tip.contactMode anatomical requires heel, sole, and toe landmarks ({id})");
                        }
                        for (k, p) in &t.contacts { contacts.push((format!("{uid}{suffix}.{k}"), *p)); }
                        entry.contacts = t.contacts;
                    }
                    entry.tip_contacts = contacts_mode;
                    entry.tip_socket = Some(kind.to_owned());
                    entry.tip_bone = t.bones.first().map(|b| b.name.clone());
                    entry.tip_anim = t.anim;
                    if side > 0.0 {
                        let m = parts::library::measure(id, &params)?;
                        let (w0, l0) = ratios(&params)?;
                        let (wr, lr) = (w0 * tip_scale / sc, l0 * tip_scale / sc);
                        let mut notes: Vec<String> = vec![];
                        if lr > 0.5 { notes.push(format!("the tip is {lr:.2} of its limb long; set tip.fit {{\"length\": ...}} to the anatomy you want")); }
                        if wr > 3.0 || wr < 0.6 { notes.push(format!("the tip is {wr:.2} limb-end widths wide; set tip.fit {{\"width\": ...}} if that is not intended")); }
                        fits.push(serde_json::json!({"uid": format!("{uid}.tip"), "part": id, "mount": "tip", "size": params["size"], "sizeFrom": size_from,
                            "socketKind": kind, "socketRadius": {"measured": round_dp(measured.max(0.0), 4), "authored": round_dp(authored, 4), "used": round_dp(rlast, 4)},
                            "widthOfLimbEnd": round_dp(wr, 3), "lengthOfLimb": round_dp(lr, 3), "socketOfLimbEnd": round_dp(tip_scale / sc, 3),
                            "shape": parts::library::shape_checks(id, &m), "notes": notes}));
                        if contacts_mode != TipContacts::TerminalMesh { fits.last_mut().unwrap()["contactMode"] = tip["contactMode"].clone(); }
                    }
                    meshes.extend(t.meshes);
                    bones.extend(t.bones);
                    primitives.extend(t.primitives);
                    if let Some(t) = turn {
                        t.bones(&mut bones[bone_start..]); t.prims(&mut primitives[limb_prims_start..]);
                        t.meshes(&mut meshes[mesh_start..]); t.contacts(&mut contacts[contacts_start..]);
                        t.contacts(&mut entry.contacts); for j in entry.joints.iter_mut() { *j = t.point(*j); }
                        t.anim(&mut entry.tip_anim);
                    }
                    anatomy.record(uid, Side::from_suffix(suffix), "limb", None, socket,
                        &entry.spine_bone, &bones[bone_start..])?;
                    anatomy.set_direct_skin_supports(&meshes[mesh_start..]);
                    limbs.push((format!("{uid}{suffix}"), entry));
                    continue;
                }
                if id != "paw_digitigrade" { return Err(parts::missing("tip", id, &[parts::TIP_IDS, parts::prims::TIP_PRESETS, &["prims", "(any library part with a socket)"]].concat())); }
                let ctx = parts::paw::TipCtx {
                    side, suffix, origin: *lo.joints.last().unwrap(), bone: &lo.terminal,
                    forward: json::v3k(tip, "forward"), up: json::v3k(tip, "up"), scale: json::fo(limb, "scale"),
                };
                let t = parts::paw::paw_digitigrade(&ctx, &json::obj(tip, "params"));
                entry.tip_socket = Some("foot".into());
                primitives.extend(t.primitives);
                meshes.extend(t.meshes);
                for (k, p) in &t.contacts { contacts.push((format!("{uid}{suffix}.{k}"), *p)); }
                entry.contacts = t.contacts;
            }
            if let Some(t) = turn {
                t.bones(&mut bones[bone_start..]); t.prims(&mut primitives[limb_prims_start..]);
                t.meshes(&mut meshes[mesh_start..]); t.contacts(&mut contacts[contacts_start..]);
                t.contacts(&mut entry.contacts); for j in entry.joints.iter_mut() { *j = t.point(*j); }
                t.anim(&mut entry.tip_anim);
            }
            anatomy.record(uid, Side::from_suffix(suffix), "limb", None, socket,
                &entry.spine_bone, &bones[bone_start..])?;
            anatomy.set_direct_skin_supports(&meshes[mesh_start..]);
            limbs.push((format!("{uid}{suffix}"), entry));
        }
    }

    // Sockets on authored joints, for parts seated on them. The joint trees
    // are built ahead from the trunk and limb bones only to locate them; a
    // tree that hangs from a part cannot carry such a socket.
    let wants_joint_socket = strict && !recipe.get("skeleton").is_null()
        && recipe.parts().iter().any(|p| json::s(&p["mount"], "socket").is_some());
    let (joint_sockets, joint_socket_note) = if wants_joint_socket {
        let trunk_arcs: Vec<(String, f64)> = trunk.names.iter().cloned().zip(trunk.arcs.iter().copied()).collect();
        let generated = crate::skeleton::Generated { bones: &bones, spine: spine.as_deref(), trunk: trunk_arcs };
        match crate::skeleton::build(recipe, &generated) {
            Ok(early) => (joint_sockets_of(&early, &bones), None),
            Err(e) => (vec![], Some(format!("the joint trees could not be placed before the parts ({e:#}); a socket for a part must hang from the trunk or a limb"))),
        }
    } else { (vec![], None) };
    let mut socketed = false;

    for part in ordered_parts {
        let id = json::s(part, "part").unwrap_or("");
        let uid = json::s(part, "uid").unwrap();
        // Membranes resolve their anchors once every joint is placed.
        if crate::features::LATE.contains(&id) { continue; }
        if strict && id == "prims" && part["params"].get("joints").is_some() {
            deferred.push((part, recipe.parts().iter().position(|p| p["uid"] == part["uid"]).unwrap()));
            continue;
        }
        let on = json::s(part, "on");
        let params = json::obj(part, "params");
        if !matches!(id, "profile_head" | "blob" | "prims" | "drop_ear") && parts::library::exists(id) {
            // A library part: mounted on the spine surface (mirrored off the
            // midline) or on a host part, oriented by its family's orient mode.
            let data = parts::library::load(id)?;
            let orient = json::s(&data, "orient").unwrap_or("surface").to_string();
            let spec = parts::library::spec(id);
            let attach = &spec["attach"];
            let nominal = &attach["default_position"];
            let on_limb = json::s(part, "onLimb");
            let auto_mount = part.get("mount").is_none() && on.is_none() && on_limb.is_none() && attach["kind"] == "surface";
            let mount = if auto_mount {
                if attach["host"] == "limb" { bail!("part {uid}: {id} needs onLimb (or an explicit alternative mount)"); }
                serde_json::json!({"bind": spine.as_ref().ok_or_else(||anyhow!("core needs mount.socket"))?.bind_for_u(json::f(nominal, "u", 0.5)),
                    "theta": json::f(nominal, "theta", 0.0), "depth": 1.0})
            } else { part.get("mount").cloned().unwrap_or(Value::Null) };
            let theta = json::f(&mount, "theta", 0.0).to_radians();
            let part_index = recipe.parts().iter().position(|p| p["uid"] == part["uid"]).unwrap_or(0);
            // A socket on an authored joint (a version 2 skeleton), by its label.
            let joint_socket = match json::s(&mount, "socket") {
                Some(n) if joint_sockets.iter().any(|s| s.base == n) => Some(n),
                Some(n) if strict && spine.is_some() => return Err(Diagnostic::error("socket.unknown", uid, format!("/parts/{part_index}/mount/socket"),
                    format!("no authored joint carries socket {n}{}", joint_socket_note.as_ref().map(|m| format!(": {m}")).unwrap_or_default()),
                    &format!("Name a joint's socket label ({})", { let mut b: Vec<&str> = joint_sockets.iter().map(|s| s.base.as_str()).collect(); b.dedup(); if b.is_empty() { "none authored".to_string() } else { b.join(", ") } })).into()),
                _ => None,
            };
            if let Some(n) = joint_socket {
                socketed = true;
                // The same class rule as swapTip and attach --socket.
                if let Err(class) = parts::library::socket_fit(id, n) {
                    return Err(Diagnostic::error("socket.incompatible", uid, format!("/parts/{part_index}/part"),
                        format!("{uid} sits on socket {n} and needs {class}, not {id}"), "Search by socket class for a compatible tip").into());
                }
            }
            let paired_limb = on_limb.is_some_and(|lu| limbs.iter().any(|(_, e)| e.uid == lu && e.side < 0.0));
            let pair = if let Some(n) = joint_socket {
                joint_sockets.iter().any(|s| s.base == n && s.name.ends_with("_L")) && part.get("mirror") != Some(&Value::Bool(false))
            } else if on_limb.is_some() {
                paired_limb && part.get("mirror") != Some(&Value::Bool(false))
            } else {
                part.get("mirror").and_then(Value::as_bool).unwrap_or_else(|| {
                    if auto_mount && matches!(attach["symmetry"].as_str(), Some("center" | "centre")) { return false; }
                    // A midline spine site is one site; do not duplicate a whole
                    // pair/radial motif in place merely because its card says "pair".
                    on.is_some() || theta.cos().abs() >= 1e-3
                })
            };
            let side_list = if pair { vec![(1.0, "_L"), (-1.0, "_R")] } else { vec![(1.0, "")] };
            let family_inset = attach["sinks_in"]["fraction_of_root_radius"].as_f64().unwrap_or_else(|| json::f(&data, "root_inset", 0.5));
            let inset = match part.get("inset") {
                Some(value) => value.as_f64().ok_or_else(|| anyhow!("part {uid}: inset must be a number in root radii"))?,
                None => family_inset,
            };
            let inst_scale = json::f(part, "scale", 1.0);

            let mut axial_fit = None;
            // On a turned trunk the right instance of a pair reuses the left's
            // seat depth along its normal: each side's clay is voxelized on the
            // world grid, so probing both would seat them slightly differently.
            let mut local_seat: Option<Option<(f64, f64)>> = None;
            for (side, suffix) in side_list {
                surfaces.begin(part, suffix, primitives.len())?;
                let core_socket = if joint_socket.is_none() && spine.is_none() && on.is_none() && on_limb.is_none() {
                    Some(crate::core_body::socket(&sockets,&mount,side)?)
                } else { None };
                let js = joint_socket.and_then(|n| joint_sockets.iter().find(|s| s.base == n
                    && (s.name == format!("{n}{suffix}") || (suffix.is_empty() && s.name == format!("{n}_L")))));
                let host = on.or(on_limb).map(|host| anatomy.host(host, Side::from_suffix(suffix))).transpose()?;
                let host_suffix = host.as_ref().map(|h| h.side.suffix()).unwrap_or("");
                // A paired child of an unpaired host reflects its orientation
                // about that host's actual location, even on an off-axis socket.
                // On a version 2 trunk the right instance of a spine pair sits at the
                // mount mirrored across the local lateral axis, not world X, so it is
                // located and seated on its own side like a physical socket.
                let local_pair = side < 0.0 && host.is_none() && core_socket.is_none()
                    && spine.as_ref().is_some_and(|s| s.is_curved());
                // An authored socket is physical on each side: the right one
                // is the joint tree's local mirror, passed canonical (world X
                // reflected) so placement reflects it back.
                let physical_site = core_socket.is_some() || js.is_some()
                    || (side < 0.0 && host.is_some() && host_suffix != "_L") || local_pair;
                let canonical = |[x, y, z]: V3| [if physical_site { x * side } else { x }, y, z];
                let reflected = |[x, y, z]: V3| [x * side, y, z];
                // Offsets, normals, tangents and the native orientation are
                // left-authored in the mount frame: the host's for a child, the
                // part's own on the trunk. On a turned trunk they turn with it.
                let child_axes = match on.or(on_limb) {
                    Some(h) => host_axes(recipe, spine.as_deref(), h)?,
                    None if core_socket.is_none() && js.is_none() => Turn::of(spine.as_deref(), &mount, &format!("part {uid}"))?,
                    None => None,
                };
                let local = |v: V3| match child_axes { None => v, Some(a) => canonical(add(add(scale(a[0], canonical(v)[0]), scale(a[1], canonical(v)[1])), scale(a[2], canonical(v)[2]))) };
                let (approx, n, t, bone) = if let Some(on) = on {
                    let (origin, parent) = surfaces.mount(on, host_suffix)
                        .ok_or_else(|| anyhow!("part {uid} is mounted on unknown part {on}"))?;
                    let off = json::v3k(part, "offset").or_else(|| json::v3k(&params, "offset")).unwrap_or([0.0; 3]);
                    let n = json::v3k(part, "normal").unwrap_or_else(|| if len(off) > 1e-9 { norm(off) } else { [0.0, 0.0, 1.0] });
                    (add(canonical(*origin), local(off)), local(n), local([0.0, 0.0, 1.0]), parent.clone())
                } else if let Some(lu) = on_limb {
                    let (_, entry) = limbs.iter().find(|(_, e)| e.uid == lu && e.suffix == host_suffix)
                        .ok_or_else(|| anyhow!("part {uid}: no limb {lu}"))?;
                    // Resolve the polar site using the reflected physical chain, so asymmetry
                    // introduced by core sockets stays local to that side.
                    let angle = json::f(part, "theta", json::f(nominal, "theta", 0.0));
                    let (point, normal, tangent, parent) = limb_site(entry,
                        json::f(part, "at", json::f(nominal, "u", 0.5)),
                        if physical_site { 180.0 - angle } else { angle }, child_axes);
                    let offset = json::v3k(part, "offset").unwrap_or([0.0; 3]);
                    (add(canonical(point), local(offset)), canonical(normal), canonical(tangent), parent)
                } else if let Some(s) = js {
                    // An offset is in the joint's own axes, so each side's
                    // copy follows the tree's local mirror.
                    let o = json::v3k(part, "offset").unwrap_or([0.0; 3]);
                    let offset = add(add(scale(s.axes[0], o[0]), scale(s.axes[1], o[1])), scale(s.axes[2], o[2]));
                    (canonical(add(s.point, offset)), canonical(s.normal), canonical(s.up), s.owner.clone())
                } else if let Some(s) = core_socket {
                    (canonical(s.point),canonical(s.normal),[0.,1.,0.],s.owner.clone())
                } else {
                    let spine=spine.as_ref().unwrap();
                    let at = if local_pair { -1.0 } else { 1.0 };
                    let mp = spine.mount_point(&mount, at)?;
                    let f = &mp.frame;
                    let n = f.normal(theta, at);
                    let b = match json::s(part, "bone") { Some(b) => b.to_string(), None => mount_bone(&trunk, spine, &mount, mp.point)? };
                    let mut o = canonical(mp.point);
                    if let Some(off) = json::v3k(part, "offset") { o = add(o, local(off)); }
                    (o, canonical(n), canonical(f.tangent), b)
                };
                // Seat against the selected host's clay. Other shells, earlier siblings,
                // and the trunk must not intercept a child mounted on an appendage.
                let host_primitives = match &host {
                    Some(host) => {
                        let range = surfaces.range(&host.uid, host_suffix)
                            .ok_or_else(|| anyhow!("part {uid}: no clay range for {}{host_suffix}", host.uid))?;
                        primitives.get(range)
                            .ok_or_else(|| anyhow!("part {uid}: invalid clay range for {}{host_suffix}", host.uid))?
                    }
                    None if core_socket.is_some() => &primitives[..body_primitives],
                    None => primitives.as_slice(),
                };
                let host_sdf = |p: V3| host_primitives.iter().filter(|q| !q.subtract)
                    .map(|q| q.sdf(canonical(p))).fold(f64::INFINITY, f64::min);
                let probe = || surface_along(&host_sdf, approx, n).map(|(surface, thickness)| {
                    let own_sdf = |p: V3| host_primitives.iter().filter(|q| !q.subtract && q.bone_name() == Some(bone.as_str()))
                        .map(|q| q.sdf(canonical(p))).fold(f64::INFINITY, f64::min);
                    (surface, if host.is_some() { thickness_along(&own_sdf, surface, n).unwrap_or(thickness) } else {
                        thickness_along(&host_sdf, surface, n).unwrap_or(thickness)
                    })
                });
                let mirrored_seat = child_axes.is_some() && core_socket.is_none();
                // The joint's clay is laid out after the parts: seat on its
                // sphere, one radius out along the socket normal.
                let found = if let Some(s) = js {
                    Some((add(approx, scale(n, s.radius)), 2.0 * s.radius))
                } else if host.is_none() && core_socket.is_none() && !local_pair {
                    *axial_fit.get_or_insert_with(probe)
                } else if let (true, true, Some(seat)) = (mirrored_seat, side < 0.0, local_seat) {
                    seat.map(|(depth, thickness)| (add(approx, scale(n, depth)), thickness))
                } else {
                    let f = probe();
                    if mirrored_seat && side > 0.0 { local_seat = Some(f.map(|(surface, thickness)| (dot(sub(surface, approx), n), thickness))); }
                    f
                };
                let (surface, thickness) = found.unwrap_or((approx, 0.0));
                // Size: given, or `span` (greatest span as a multiple of the host thickness), or 1.
                let mut params = params.clone();
                let m0 = parts::library::measure(id, &params)?;
                let size_from = if params.get("size").is_some() { "params" } else if let (Some(span), true) = (json::fo(part, "span"), thickness > 0.0) {
                    params["size"] = serde_json::json!(span * thickness / (m0.greatest * inst_scale).max(1e-9));
                    "span"
                } else { "default" };
                let size = json::f(&params, "size", 1.0) * inst_scale;
                // Seat: sink the root into the surface by the family's inset (in root radii).
                let origin = sub(surface, scale(n, inset * m0.root_radius * size));
                let frame_axes = [0, 1, 2].map(|k| { let mut e = [0.0; 3]; e[k] = 1.0; local(e) });
                let basis = parts::library::orient_basis_in(json::s(part, "orient").unwrap_or(&orient), n, t, frame_axes);
                validate_basis(basis, uid)?;
                let parent = bone.as_str();
                let pl = parts::library::Placement { uid, suffix, side, origin, basis, host_bone: parent, cell, seated: None };
                let out = parts::library::place(id, &pl, &params, json::v3k(part, "rot"), inst_scale)?;
                if side > 0.0 || host.is_some() || core_socket.is_some() || js.is_some() {
                    let mut notes = vec![];
                    if found.is_none() { notes.push("no host surface along the mount normal: placed at the authored point".to_string()); }
                    let r = json::nums(&data["params"]["size"]);
                    if r.len() == 3 && (json::f(&params, "size", 1.0) < r[0] || json::f(&params, "size", 1.0) > r[1]) { notes.push(format!("size outside the family's control range [{}, {}]", r[0], r[1])); }
                    fits.push(serde_json::json!({"uid": uid, "side": Side::from_suffix(suffix), "part": id, "mount": if on.is_some() { "part" } else if on_limb.is_some() { "limb" } else if js.is_some() { "socket" } else if core_socket.is_some() { "core" } else { "spine" },
                        "socket": js.map(|s| s.name.clone()),
                        "size": round_dp(json::f(&params, "size", 1.0), 4), "sizeFrom": size_from,
                        "spanOfHost": if thickness > 0.0 { serde_json::json!(round_dp(m0.greatest * size / thickness, 3)) } else { Value::Null },
                        "rootOfHost": if thickness > 0.0 { serde_json::json!(round_dp(2.0 * m0.root_radius * size / thickness, 3)) } else { Value::Null },
                        "hostThickness": round_dp(thickness, 4), "seatShift": round_dp(len(sub(surface, approx)), 4), "inset": inset, "insetFrom": if part.get("inset").is_some() { "instance" } else { "family" },
                        "shape": parts::library::shape_checks(id, &m0), "snapped": out.anim.as_ref().map(|a| a["snapped"].clone()), "notes": notes}));
                }
                let socket = core_socket.map(|s| s.name.clone()).or_else(|| js.map(|s| s.name.clone()));
                anatomy.record(uid, Side::from_suffix(suffix), "part", on.or(on_limb), socket, parent, &out.bones)?;
                anatomy.set_attachment(reflected(surface), reflected(n), reflected(t));
                bones.extend(out.bones);
                primitives.extend(out.primitives);
                let o = if side < 0.0 { [-origin[0], origin[1], origin[2]] } else { origin };
                surfaces.remember(uid, suffix, o, &format!("{uid}{suffix}"));
                part_entries.push(PartEntry { uid: format!("{uid}{suffix}"), part: id.into(), origin: o, bone: format!("{uid}{suffix}"), size, pitch: 0.0, anim: out.anim });
                if suffix != "_R" && part_entries.iter().all(|p| p.uid != uid) {
                    part_entries.push(PartEntry { uid: uid.into(), part: id.into(), origin: o, bone: format!("{uid}{suffix}"), size, pitch: 0.0, anim: None });
                }
            }
            continue;
        }
        // Part-mounted shapes mirror by default. A limb child follows the
        // sides that exist on its host. Axial and core shapes may opt into mirroring.
        let on_limb = json::s(part, "onLimb");
        let paired_limb = on_limb.is_some_and(|lu| limbs.iter().any(|(_, e)| e.uid == lu && e.side < 0.0));
        let side_list = if on.is_some() || paired_limb
            || (on_limb.is_none() && part.get("mirror") == Some(&Value::Bool(true)))
        { sides(part) } else { vec![(1.0, "")] };
        for (side, suffix) in side_list {
            surfaces.begin(part, suffix, primitives.len())?;
            let mut socket = None;
            let mut turn_axes: Option<[V3; 3]> = None;
            let (origin, bone, host) = if let Some(on) = on {
                let mut h = part_entries.iter().find(|p| p.uid == on).cloned()
                    .ok_or_else(|| anyhow!("part {uid} is mounted on unknown part {on}"))?;
                let host_id = anatomy.host(on, Side::from_suffix(suffix))?;
                if let Some((origin, parent)) = surfaces.mount(on, host_id.side.suffix()) {
                    h.origin = *origin;
                    h.bone = parent.clone();
                }
                // Its shapes are authored in the host's mount frame.
                turn_axes = host_axes(recipe, spine.as_deref(), on)?;
                (h.origin, h.bone.clone(), Some(h))
            } else if let Some(lu) = on_limb {
                let (_, limb) = limbs.iter().find(|(_, l)| l.uid == lu && l.side == side)
                    .ok_or_else(|| anyhow!("part {uid}: no limb {lu} on side {side}"))?;
                turn_axes = host_axes(recipe, spine.as_deref(), lu)?;
                let (mut origin, _, _, parent) = limb_site(limb, json::f(part, "at", 0.5), json::f(part, "theta", 0.), turn_axes);
                if let Some(off) = json::v3k(part, "offset") { origin = add(origin, Turn::offset(turn_axes, off, side)); }
                (origin, parent, None)
            } else if let Some(spine) = &spine {
                let mount = part.get("mount").unwrap_or(&Value::Null);
                let mut o = spine.mount_point(mount, side)?.point;
                turn_axes = Turn::of(Some(spine), mount, &format!("part {uid}"))?;
                if let Some(off) = json::v3k(part, "offset") { o = add(o, Turn::offset(turn_axes, off, side)); }
                let b = match json::s(part, "bone") { Some(b) => b.to_string(), None => mount_bone(&trunk, spine, mount, o)? };
                (o, b, None)
            } else {
                let site = crate::core_body::socket(&sockets, &part["mount"], side)?;
                socket = Some(site.name.clone());
                let mut origin = site.point;
                if let Some(off) = json::v3k(part, "offset") { origin = add(origin, [off[0] * side, off[1], off[2]]); }
                (origin, site.owner.clone(), None)
            };
            let out = match id {
                "profile_head" => parts::head::profile_head(origin, &bone, &params).out,
                "blob" => parts::blob::blob(uid, side, suffix, origin, &bone, &params),
                "prims" => parts::prims::prims(uid, side, suffix, origin, &bone, &params, cell)?,
                "drop_ear" => {
                    let h = host.as_ref().ok_or_else(|| anyhow!("drop_ear {uid} needs `on` a host part"))?;
                    let others: Vec<&Prim> = primitives.iter().filter(|p| p.bone_name() != Some(bone.as_str())).collect();
                    let clearance = |p: V3| {
                        let mut d = f64::INFINITY;
                        for q in &others { if q.bounds.contains(p, 0.0) { d = d.min(q.sdf(p)); } }
                        d
                    };
                    let hh = parts::ear::Host { origin: h.origin, size: h.size, pitch: h.pitch, bone: &h.bone };
                    parts::ear::drop_ear(uid, side, suffix, &hh, Some(&clearance), &params)
                }
                _ => return Err(parts::missing("part", id, parts::PART_IDS)),
            };
            let mut out = out;
            if let Some(axes) = turn_axes {
                let t = Turn { pivot: origin, axes };
                t.bones(&mut out.bones); t.prims(&mut out.primitives); t.meshes(&mut out.meshes); t.contacts(&mut out.contacts);
            }
            let (mount, parent) = out.bones.first().map_or_else(
                || (if id == "blob" { parts::blob::center(origin, side, &params) } else { origin }, bone.as_str()),
                |b| (b.position, b.name.as_str()),
            );
            // Axial procedural parts historically author child offsets from
            // the mount (e.g. the template snout, eyes and nose). The shape's
            // internal offset is not an additional parent translation there.
            let anchor = if spine.is_some() { origin } else { mount };
            surfaces.remember(uid, suffix, anchor, parent);
            anatomy.record(uid, Side::from_suffix(suffix), "part", on.or(on_limb), socket, &bone, &out.bones)?;
            anatomy.set_direct_skin_supports(&out.meshes);
            bones.extend(out.bones);
            primitives.extend(out.primitives);
            meshes.extend(out.meshes);
            part_entries.retain(|p| p.uid != uid);
            part_entries.push(PartEntry { uid: uid.into(), part: id.into(), origin, bone: bone.clone(), size: json::f(&params, "size", 1.0), pitch: out.pitch.unwrap_or(0.0), anim: out.anim.clone() });
        }
    }

    // Authored joint trees hang from the generated bones.
    let skeleton = if strict && !recipe.get("skeleton").is_null() {
        let trunk_arcs: Vec<(String, f64)> = trunk.names.iter().cloned().zip(trunk.arcs.iter().copied()).collect();
        let generated = crate::skeleton::Generated { bones: &bones, spine: spine.as_deref(), trunk: trunk_arcs };
        crate::skeleton::build(recipe, &generated)?
    } else { crate::skeleton::Skeleton::default() };
    if !skeleton.joints.is_empty() {
        let new_bones = crate::skeleton::bones(&skeleton);
        for (root, side, parent, members) in crate::skeleton::trees(&skeleton) {
            let host = anatomy.instances.iter().find(|i| i.kind != "body" && i.features.iter().any(|f| f.bone == parent)).map(|i| i.id.uid.clone());
            let uid = root.strip_suffix(side.suffix()).unwrap_or(&root).to_string();
            let tree: Vec<BoneSpec> = new_bones.iter().filter(|b| members.contains(&b.name)).cloned().collect();
            anatomy.record(&uid, side, "skeleton", host.as_deref(), None, &parent, &tree)?;
        }
        bones.extend(new_bones);
        // The trees' clay is no part's: close the last part's range and
        // return to the main field, whatever shell that part started.
        surfaces.main_shell(primitives.len());
        primitives.extend(crate::skeleton::clay(&skeleton, recipe));
        for j in &skeleton.joints { contacts.extend(j.contacts.iter().cloned()); }
        sockets_out.extend(joint_sockets_of(&skeleton, &bones).into_iter()
            .map(|s| crate::core_body::Socket { name: s.name, owner: s.owner, point: s.point, normal: s.normal, up: Some(s.up) }));
    }
    for (part, index) in deferred {
        let out = joined_prims(part, index, &bones, cell)?;
        let uid = json::s(part, "uid").unwrap();
        surfaces.begin(part, "", primitives.len())?;
        anatomy.record(uid, Side::Center, "part", None, None, &out.2, &[])?;
        anatomy.set_direct_skin_supports(&out.1);
        primitives.extend(out.0);
        meshes.extend(out.1);
    }

    // Late features: anchored on the finished skeleton, sockets and clay.
    let mut membranes = vec![];
    let mut volumes: Vec<crate::features::VolumeEntry> = vec![];
    let late = crate::features::order(recipe.parts())?;
    if !late.is_empty() {
        surfaces.close(primitives.len());
        let all_sockets: Vec<crate::core_body::Socket> = sockets.iter().chain(sockets_out.iter()).cloned().collect();
        for index in late {
            let part = &recipe.parts()[index];
            let uid = json::s(part, "uid").unwrap();
            for suffix in crate::features::sides(part) {
                let surface = |host: &str, side: &str| -> Option<Vec<Prim>> {
                    if host == "body" { return Some(primitives[..body_primitives].to_vec()); }
                    if let Some(r) = surfaces.range(host, side).filter(|r| !r.is_empty()) { return primitives.get(r).map(|p| p.to_vec()); }
                    let tag = format!("{host}{side}");
                    let tagged: Vec<Prim> = primitives.iter().filter(|q| q.tag == tag).cloned().collect();
                    (!tagged.is_empty()).then_some(tagged)
                };
                let ctx = crate::anchor::Ctx { bones: &bones, skeleton: &skeleton, spine: spine.as_deref(), trunk: &trunk, sockets: &all_sockets, surface: &surface };
                if json::s(part, "part") == Some("volume") {
                    let (prim, entry) = crate::features::volume(&ctx, part, index, suffix)?;
                    let first = &entry.anchors[0];
                    let host = anatomy.instances.iter().find(|i| i.kind != "body" && i.features.iter().any(|f| f.bone == first.bone)).map(|i| i.id.uid.clone());
                    anatomy.record(uid, Side::from_suffix(suffix), "part", host.as_deref(), None, &first.bone, &[])?;
                    surfaces.begin(part, suffix, primitives.len())?;
                    primitives.push(prim);
                    surfaces.close(primitives.len());
                    volumes.push(entry);
                    continue;
                }
                let (mesh, entry) = crate::features::membrane(&ctx, part, index, suffix, meshes.len())?;
                let first = &entry.rails[0][0];
                let host = anatomy.instances.iter().find(|i| i.kind != "body" && i.features.iter().any(|f| f.bone == first.bone)).map(|i| i.id.uid.clone());
                anatomy.record(uid, Side::from_suffix(suffix), "part", host.as_deref(), None, &first.bone, &[])?;
                anatomy.set_direct_skin_supports(std::slice::from_ref(&mesh));
                meshes.push(mesh);
                membranes.push(entry);
            }
        }
    }

    // A part seated on an authored socket was placed before its joint.
    if socketed { bones = parents_first(bones); anatomy.parents_first(); }
    let mut names = HashSet::new();
    for b in &bones {
        if names.contains(&b.name) { bail!("rig.ambiguous: duplicate bone {}", b.name); }
        if let Some(p) = &b.parent { if !names.contains(p) { bail!("rig.unknownParent: bone {} has unknown parent {}", b.name, p); } }
        ensure!(b.position.iter().all(|v| v.is_finite()), "rig.nonfiniteBone: {}", b.name);
        names.insert(b.name.clone());
    }
    anatomy.validate(&bones)?;
    // Source regions: the instance each primitive and mesh came from. The
    // trunk and anything generated outside an instance is the body; an
    // authored tree's clay is its tree.
    let owners = surfaces.owners(primitives.len());
    let mut regions = vec!["body".to_string()];
    let mut region_of = |name: &str| -> u32 {
        match regions.iter().position(|r| r == name) { Some(i) => i as u32, None => { regions.push(name.to_string()); (regions.len() - 1) as u32 } }
    };
    let tree_roots: HashSet<String> = skeleton.joints.iter().map(|j| j.root.clone()).collect();
    // A volume may name its export region.
    let renamed: HashMap<String, String> = volumes.iter().map(|v| (v.name.clone(), v.region.clone())).collect();
    let prim_region: Vec<u32> = primitives.iter().zip(&owners).map(|(q, o)| match o {
        Some(o) => region_of(renamed.get(o).unwrap_or(o)),
        None if tree_roots.contains(&q.tag) => region_of(&q.tag),
        None => 0,
    }).collect();
    let mesh_region: Vec<u32> = meshes.iter().map(|m| if m.tag.is_empty() { 0 } else { region_of(&m.tag) }).collect();
    let (continuous, shells, independent) = surfaces.finish(primitives.len());
    let (joins, join_bones) = clay_groups(recipe, &bones, &mut primitives, &continuous, &skeleton).into_iter().unzip();
    let mut sockets = sockets;
    sockets.extend(sockets_out);
    // Sculpt last, on the finished rest clay. Defaults scale with the
    // recipe's voxel, not a build override, so an edit is the same shape
    // at every resolution.
    let (sculpt, sculpt_entries) = {
        let none = |_: &str, _: &str| -> Option<Vec<Prim>> { None };
        let ctx = crate::anchor::Ctx { bones: &bones, skeleton: &skeleton, spine: spine.as_deref(), trunk: &trunk, sockets: &sockets, surface: &none };
        let scene = crate::sculpt::Scene { ctx: &ctx, primitives: &primitives, prim_region: &prim_region, regions: &regions, membranes: &membranes,
            voxel: json::f(recipe.get("clay"), "voxel", 0.008) };
        crate::sculpt::resolve(&recipe.0, &scene)?
    };
    Ok(Layout { spine, sockets, trunk, bones, primitives, meshes, contacts, limbs, anatomy, parts: part_entries, fits, joins, join_bones, continuous, shells, independent, skeleton, membranes, volumes, regions, prim_region, mesh_region, sculpt, sculpt_entries })
}

/// Group the clay by appendage and say where each joins the body.
///
/// An appendage is a limb (with its tip) or a part that owns bones (an ear,
/// horn, antenna or chained part), with everything mounted on it. A part on
/// the spine that other parts mount on (a head) is a section of the body, not
/// an appendage. Each appendage's primitives form one group, numbered from 1
/// in bone order; the body and everything not on an appendage is group 0.
/// The group joins the clay before it with its largest blend radius up to
/// `rootReach` (default a third) of its first bone and by a hard union past
/// it, so it fillets into the body where it grows from it and does not web to
/// the body or a neighbour anywhere else. `rootReach` on a limb or part
/// widens or narrows that root (in lengths of the first bone; `rootBlend`
/// stays the root primitive's blend radius).
fn clay_groups(recipe: &Recipe, bones: &[BoneSpec], prims: &mut [Prim], continuous: &HashSet<String>, skeleton: &crate::skeleton::Skeleton) -> Vec<(Join, String)> {
    const ROOT_REACH: f64 = 1.0 / 3.0;
    let index: HashMap<&str, usize> = bones.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
    let parent: Vec<Option<usize>> = bones.iter().map(|b| b.parent.as_deref().and_then(|p| index.get(p).copied())).collect();
    // Owners: every limb and part uid, with its rootReach; a part that is a
    // body section owns no appendage.
    let hosts: HashSet<&str> = recipe.parts().iter().filter_map(|p| json::s(p, "on")).collect();
    let mut owners: Vec<(String, f64)> = recipe.limbs().iter().filter_map(|l| json::s(l, "uid").map(|u| (u.to_string(), json::f(l, "rootReach", ROOT_REACH)))).collect();
    for p in recipe.parts() {
        let Some(uid) = json::s(p, "uid") else { continue };
        let on_spine = p.get("on").is_none() && p.get("onLimb").is_none();
        let chained = p.get("params").and_then(|q| q.get("chain")).is_some_and(Value::is_array);
        if on_spine && !chained && hosts.contains(uid) { continue; }
        owners.push((uid.to_string(), json::f(p, "rootReach", ROOT_REACH)));
    }
    // An authored tree owns its joints, whatever they are called.
    for (root, side, _, _) in crate::skeleton::trees(skeleton) {
        let uid = root.strip_suffix(side.suffix()).unwrap_or(&root).to_string();
        if !owners.iter().any(|(u, _)| *u == uid) { owners.push((uid, ROOT_REACH)); }
    }
    let tree_owner = |name: &str| skeleton.get(name).map(|j| j.root.strip_suffix(j.side.suffix()).unwrap_or(&j.root).to_string());
    // A bone belongs to the longest owner uid that names it (`uid`, `uid_...`).
    let owner_of = |name: &str| if let Some(t) = tree_owner(name) { owners.iter().position(|(u, _)| *u == t) } else if parts::limb::is_girdle(name) { None } else { owners.iter().enumerate()
        .filter(|(_, (u, _))| name == u || name.strip_prefix(u.as_str()).is_some_and(|r| r.starts_with('_')))
        .max_by_key(|(_, (u, _))| u.len())
        .filter(|(_, (u, _))| !continuous.contains(u)).map(|(i, _)| i) };
    let owner: Vec<Option<usize>> = bones.iter().map(|b| owner_of(&b.name)).collect();
    let is_root = |b: usize| owner[b].is_some() && parent[b].map_or(true, |p| owner[p] != owner[b]);
    // A bone's group is the appendage root nearest the trunk above it.
    let roots: Vec<usize> = (0..bones.len()).filter(|&b| is_root(b)).collect();
    let group_of_bone: Vec<u32> = (0..bones.len()).map(|b| {
        let mut g = 0;
        let mut c = Some(b);
        while let Some(i) = c {
            if is_root(i) { g = roots.iter().position(|&r| r == i).unwrap() as u32 + 1; }
            c = parent[i];
        }
        g
    }).collect();
    for q in prims.iter_mut() {
        let bone = match &q.owner {
            Owner::Bone(b) => index.get(b.as_str()).copied(),
            Owner::Weights(f) => {
                let c = lerp3(q.bounds.min, q.bounds.max, 0.5);
                f(c).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).and_then(|(n, _)| index.get(n.as_str()).copied())
            }
            Owner::None => None,
        };
        q.group = bone.map_or(0, |b| group_of_bone[b]);
    }
    roots.iter().enumerate().filter_map(|(i, &r)| {
        let g = i as u32 + 1;
        let members: Vec<&Prim> = prims.iter().filter(|q| q.group == g).collect();
        if members.is_empty() { return None; }
        let root = bones[r].position;
        let k = members.iter().map(|q| q.blend).fold(0.0, f64::max);
        // Out along the first bone, to its first child in the appendage; a
        // single-bone appendage reaches to the far side of its clay.
        let child = (0..bones.len()).find(|&c| parent[c] == Some(r) && owner[c] == owner[r]);
        let (axis, length) = match child {
            Some(c) => { let d = sub(bones[c].position, root); (norm(d), len(d)) }
            None => {
                let mut c = lerp3(members[0].bounds.min, members[0].bounds.max, 0.5);
                for q in &members[1..] { c = add(c, lerp3(q.bounds.min, q.bounds.max, 0.5)); }
                let c = scale(c, 1.0 / members.len() as f64);
                let d = sub(c, root);
                let axis = if len(d) > 1e-9 { norm(d) } else { [0.0, 1.0, 0.0] };
                let far = members.iter().flat_map(|q| (0..8).map(move |m| [
                    if m & 1 == 0 { q.bounds.min[0] } else { q.bounds.max[0] },
                    if m & 2 == 0 { q.bounds.min[1] } else { q.bounds.max[1] },
                    if m & 4 == 0 { q.bounds.min[2] } else { q.bounds.max[2] }]))
                    .map(|p| dot(sub(p, root), axis)).fold(0.0, f64::max);
                (axis, far)
            }
        };
        let blend = owner[r].map_or(ROOT_REACH, |o| owners[o].1);
        Some((Join { group: g, root, axis, reach: length * blend, k, floor: 0.0 }, bones[r].name.clone()))
    }).collect()
}

/// The outermost host surface crossing along `n` near `origin` (within a few
/// body widths), and the host's thickness through it along -n.
fn surface_along(sdf: &dyn Fn(V3) -> f64, origin: V3, n: V3) -> Option<(V3, f64)> {
    let reach = 0.6;
    let steps = 240;
    let at = |t: f64| add(origin, scale(n, t));
    let mut best: Option<f64> = None;
    let mut prev = sdf(at(-reach));
    for i in 1..=steps {
        let t = -reach + 2.0 * reach * i as f64 / steps as f64;
        let cur = sdf(at(t));
        if prev < 0.0 && cur >= 0.0 {
            // Inside to outside: bisect, keep the crossing nearest the authored point.
            let (mut a, mut b) = (t - 2.0 * reach / steps as f64, t);
            for _ in 0..30 { let m = 0.5 * (a + b); if sdf(at(m)) < 0.0 { a = m } else { b = m } }
            let tc = 0.5 * (a + b);
            if best.map_or(true, |bb: f64| tc.abs() < bb.abs()) { best = Some(tc); }
        }
        prev = cur;
    }
    let tc = best?;
    let surface = at(tc);
    // Thickness: march inward until leaving the host again.
    let mut depth = 0.0;
    let h = 0.004;
    while depth < 2.0 * reach { depth += h; if sdf(sub(surface, scale(n, depth))) >= 0.0 { break; } }
    Some((surface, depth))
}

/// Depth of the host below a surface point along -n (None if not inside it).
fn thickness_along(sdf: &dyn Fn(V3) -> f64, surface: V3, n: V3) -> Option<f64> {
    let h = 0.002;
    let mut depth = h;
    if sdf(sub(surface, scale(n, depth))) >= 0.0 { return None; }
    while depth < 1.2 { depth += h; if sdf(sub(surface, scale(n, depth))) >= 0.0 { return Some(depth); } }
    Some(depth)
}

/// A socket on an authored joint: at the joint, facing along the joint's
/// `facing` (its own +z by default), with its own y as up.
#[derive(Clone, Debug)]
pub(crate) struct JointSocket { pub base: String, pub name: String, pub owner: String, pub point: V3, pub normal: V3, pub up: V3, pub radius: f64,
    /// The joint's local axes in world space (this side's copy).
    pub axes: [V3; 3] }

pub(crate) fn joint_sockets_of(skeleton: &crate::skeleton::Skeleton, _bones: &[BoneSpec]) -> Vec<JointSocket> {
    // The frame comes from the joint alone, never from where its parent
    // sits: a reparent that keeps world rest keeps the socket and what it
    // seats.
    skeleton.joints.iter().filter_map(|j| {
        let base = j.socket.clone()?;
        let f = j.facing;
        let normal = norm(add(add(scale(j.axes[0], f[0]), scale(j.axes[1], f[1])), scale(j.axes[2], f[2])));
        let y = sub(j.axes[1], scale(normal, dot(j.axes[1], normal)));
        let up = if len(y) > 1e-6 { norm(y) } else { norm(sub(j.axes[2], scale(normal, dot(j.axes[2], normal)))) };
        Some(JointSocket { name: format!("{base}{}", j.side.suffix()), base, owner: j.name.clone(), point: j.position,
            normal, up, radius: j.radius.unwrap_or(0.0), axes: j.axes })
    }).collect()
}

/// Bones reordered so each parent precedes its children, otherwise keeping
/// their order.
fn parents_first(bones: Vec<BoneSpec>) -> Vec<BoneSpec> {
    let mut out: Vec<BoneSpec> = Vec::with_capacity(bones.len());
    let mut placed: HashSet<String> = HashSet::new();
    let mut pending = bones;
    while !pending.is_empty() {
        let before = pending.len();
        let mut rest = vec![];
        for b in pending {
            if b.parent.as_ref().is_none_or(|p| placed.contains(p)) { placed.insert(b.name.clone()); out.push(b); } else { rest.push(b); }
        }
        if rest.len() == before { out.extend(rest); break; } // left for the parent check to report
        pending = rest;
    }
    out
}
