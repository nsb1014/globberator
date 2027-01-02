//! Authored joint trees (`skeleton.joints`).
//!
//! A joint has a stable `id`, an optional `parent` (another authored joint
//! or any generated bone; the scene `root` by default), a rest translation
//! `at` in its parent's frame and a local orientation `rotate` (degrees about
//! the parent's x, then y, then z). `station` binds the joint to a trunk
//! station: it is then placed in that station's transported frame. `mirror`
//! makes a left and right copy of the joint's subtree, opposite across the
//! parent's local lateral axis (or the plane between a generated pair), never
//! world X. `repeat` makes `count` copies stepped by `at` and `rotate`.
//!
//! Binds stay translation-only, like every generated bone: a joint's frame
//! orients its children's offsets and its constraint, and is reported, but
//! the exported rest rotation is the identity.
use anyhow::Result;
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::identity::Side;
use gb_core::{json, math::*, Recipe, Spine};
use gb_clay::Prim;
use gb_parts::BoneSpec;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use gb_core::field_fact::{FieldFact, FieldGroup, keys};
pub(crate) const SKELETON_FIELDS: [FieldFact;1] = [
    FieldFact::new("joints", "Array of authored joints, tree parented to actual generated bones or authored ids."),
];
const JOINT_FIELDS: [FieldFact;15] = [
    FieldFact::new("id", "Required nonempty unique authored joint id; must not collide with generated bones."),
    FieldFact::new("parent", "Authored parent id or generated bone, default root; no cycles."),
    FieldFact::new("at", "Local parent or station-frame [x,y,z] recipe-unit translation; default [0,0,0]."),
    FieldFact::new("rotate", "Local degrees about x then y then z, default [0,0,0]. Orients descendants and intent frame, exported rest rotation remains identity."),
    FieldFact::new("station", "Optional existing spine station id; place in its transported frame. No station on spineless bodies."),
    FieldFact::new("name", "Export bone name; defaults id; repeated and mirrored names get suffixes."),
    FieldFact::new("mirror", "Boolean default false; only top authored joint of a tree can mirror subtree in parent lateral plane."),
    FieldFact::with_example("repeat", "Optional repeated subtree, step translation/rotation in local frame.", r#"{"count":3,"at":[0,0,0.1]}"#),
    FieldFact::new("constraint", "Flat local joint declaration; uses authored joint frame. No implicit rotation authority."),
    FieldFact::new("radius", "Optional positive finite clay radius in recipe units; omitted makes only a bone."),
    FieldFact::with_example("contacts", "Map named markers to local [x,y,z] recipe-unit points; heel/toe at a tip of at least two contiguous authored joints declares a leg support. For declared floor support, the marker represents the lowest contacting skin in its grounded pose. Measured markers, not automatic movement.", r#"{"heel":[0,0,-0.03],"toe":[0,0,0.05]}"#),
    FieldFact::new("socket", "Optional socket label for attachments at joint."),
    FieldFact::new("facing", "Nonzero local socket direction normalized; default [0,0,1]."),
    FieldFact::new("role", "Optional anatomical role text metadata."),
    FieldFact::new("blend", "Clay blending distance in recipe units, default 0.02."),
];
const REPEAT_FIELDS: [FieldFact;3] = [
    FieldFact::new("count", "Required integer 1..64."),
    FieldFact::new("at", "Per-copy local [x,y,z] recipe-unit step, default zero."),
    FieldFact::new("rotate", "Per-copy local [x,y,z] degree step, default zero."),
];
pub const JOINT_KEYS: [&str;15] = keys(&JOINT_FIELDS);
const REPEAT_KEYS: [&str;3] = keys(&REPEAT_FIELDS);
const CONTACT_FIELDS: &[FieldFact] = &[FieldFact::new("NAME", "Marker name and [x,y,z] in joint-local recipe units; transformed with actual joint frame.")];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("skeleton", &SKELETON_FIELDS),
        FieldGroup::new("skeleton.joints", &JOINT_FIELDS).rows(),
        FieldGroup::new("skeleton.joints.repeat", &REPEAT_FIELDS),
        FieldGroup::new("skeleton.joints.contacts", CONTACT_FIELDS)]
}
pub use gb_core::joint_intent::{Declaration,Rotation as Constraint};

/// A placed joint, in recipe space.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Joint {
    /// The authored ID this copy was made from.
    pub id: String,
    /// Export name: `name` (or `id`), repeat index, then side suffix.
    pub name: String,
    pub parent: String,
    /// The top authored joint of this tree, with the copy's side suffix.
    pub root: String,
    pub side: Side,
    pub position: V3,
    /// Local axes in world space: x (lateral), y (up), z (forward).
    pub axes: [V3; 3],
    /// The authored rest translation, in the parent's frame.
    pub at: V3,
    pub station: Option<String>,
    pub constraint: Option<Declaration>,
    pub radius: Option<f64>,
    pub role: Option<String>,
    pub socket: Option<String>,
    /// The socket's outward direction in the joint's own axes (unit; +z by
    /// default). Fixed in the joint's frame, so it survives a reparent that
    /// keeps world rest.
    pub facing: V3,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<(String, V3)>,
    /// Index into `skeleton.joints`.
    pub source: usize,
    /// Mirrored copy: the frame is a reflection of the left copy's.
    pub mirrored: bool,
}

/// The joint tree as built, in parent-first order.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
}

impl Skeleton {
    pub fn get(&self, name: &str) -> Option<&Joint> { self.joints.iter().find(|j| j.name == name) }
    pub fn contains(&self, name: &str) -> bool { self.get(name).is_some() }

    /// Authored branches that end in a contact patch: each tip joint that
    /// carries both a `heel` and a `toe` contact, with the chain of joints
    /// from the top of its tree down to it (at least two joints). The chain's
    /// first joint hangs from a generated bone. These are the authored
    /// supports of the motion engine: the walk solver plans their footprints
    /// with the generated legs.
    pub fn support_chains(&self) -> Vec<Vec<&Joint>> {
        let has = |j: &Joint, key: &str| j.contacts.iter().any(|(k, _)| *k == format!("{}.{key}", j.name));
        self.joints.iter().filter(|j| has(j, "heel") && has(j, "toe")).filter_map(|tip| {
            let mut chain = vec![tip];
            while let Some(parent) = self.get(&chain.last().unwrap().parent) { chain.push(parent); }
            chain.reverse();
            (chain.len() >= 2).then_some(chain)
        }).collect()
    }
}

/// Where generated bones sit and how they are oriented, for parenting.
pub struct Generated<'a> {
    pub bones: &'a [BoneSpec],
    pub spine: Option<&'a Spine>,
    /// Trunk bone name -> arc length of its station.
    pub trunk: Vec<(String, f64)>,
}

impl Generated<'_> {
    fn position(&self, name: &str) -> Option<V3> { self.bones.iter().find(|b| b.name == name).map(|b| b.position) }
    /// A trunk bone's frame is the transported frame at its station; every
    /// other generated bone is world-aligned.
    fn axes(&self, name: &str) -> [V3; 3] {
        if let (Some(sp), Some((_, arc))) = (self.spine, self.trunk.iter().find(|(n, _)| n == name)) {
            let f = sp.frame_at_arc(*arc);
            return [f.lateral, f.up, f.tangent];
        }
        IDENTITY
    }
}

const IDENTITY: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn apply(axes: &[V3; 3], v: V3) -> V3 { add(add(scale(axes[0], v[0]), scale(axes[1], v[1])), scale(axes[2], v[2])) }

/// Rotation by `deg` degrees about x, then y, then z of `axes`.
pub fn rotated(axes: [V3; 3], deg: V3) -> [V3; 3] {
    let (x, y, z) = (deg[0].to_radians(), deg[1].to_radians(), deg[2].to_radians());
    let rx = |v: V3| [v[0], v[1] * x.cos() - v[2] * x.sin(), v[1] * x.sin() + v[2] * x.cos()];
    let ry = |v: V3| [v[0] * y.cos() + v[2] * y.sin(), v[1], -v[0] * y.sin() + v[2] * y.cos()];
    let rz = |v: V3| [v[0] * z.cos() - v[1] * z.sin(), v[0] * z.sin() + v[1] * z.cos(), v[2]];
    let local = |e: V3| rz(ry(rx(e)));
    IDENTITY.map(|e| apply(&axes, local(e)))
}

/// The right copy's limit, in its own (x-flipped, reflected) frame, so that
/// its motion mirrors the left copy's: a hinge keeps its limits about
/// (x, -y, -z); a swing's cone points along (-x, y, z) and its twist range
/// is negated.
pub fn mirror_constraint(c:&Declaration)->Declaration{gb_core::joint_intent::mirrored(c)}

/// Reflect a point across the plane through `o` with unit normal `n`.
pub fn reflect(p: V3, o: V3, n: V3) -> V3 { sub(p, scale(n, 2.0 * dot(sub(p, o), n))) }
fn reflect_dir(v: V3, n: V3) -> V3 { sub(v, scale(n, 2.0 * dot(v, n))) }

struct Authored<'a> {
    index: usize,
    raw: &'a Value,
    id: String,
    parent: String,
    at: V3,
    rotate: V3,
    station: Option<String>,
    name: String,
    mirror: bool,
    repeat: Option<(usize, V3, V3)>,
    constraint: Option<Declaration>,
    radius: Option<f64>,
    facing: V3,
}

fn err(code: &'static str, id: &str, path: String, message: String, received: Option<Value>, allowed: Value) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, received, allowed).into()
}

fn vec3(v: &Value, id: &str, path: &str) -> Result<V3> {
    let a = v.as_array().filter(|a| a.len() == 3);
    match a.and_then(|_| json::v3(v)).filter(|p| p.iter().all(|x| x.is_finite())) {
        Some(p) => Ok(p),
        None => Err(err("recipe.invalidField", id, path.into(), format!("{path} must be [x, y, z] finite numbers, got {v}"),
            Some(v.clone()), crate::sculpt::vector_schema(3))),
    }
}

fn unknown(v: &Value, allowed: &[&str], id: &str, path: &str) -> Result<()> {
    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !allowed.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", id, format!("{path}/{}", pointer(k)),
                format!("{k:?} is not a field here"), Some(serde_json::json!(k)), serde_json::json!({"enum":allowed})));
        }
    }
    Ok(())
}

/// Read and check a constraint, in the joint's local frame.
pub fn constraint(v:&Value,id:&str,path:&str)->Result<Declaration>{
    let d=gb_core::joint_intent::read(v,id,path,false)?;
    if d.rotation.is_none()&&d.translation.is_none()&&d.scale.is_none(){
        return Err(err("recipe.invalidField",id,format!("{path}/type"),"empty joint constraint".into(),Some(v.clone()), serde_json::json!({"description":"rotation type or translation or scale bounds"})));
    }
    Ok(d)
}

fn read(recipe: &Recipe) -> Result<Vec<Authored<'_>>> {
    let sk = recipe.get("skeleton");
    if sk.is_null() { return Ok(vec![]); }
    unknown(sk, &keys(&SKELETON_FIELDS), "skeleton", "/skeleton")?;
    let mut out = vec![];
    let mut ids = HashSet::new();
    for (i, j) in json::arr(sk, "joints").iter().enumerate() {
        let path = format!("/skeleton/joints/{i}");
        let id = json::s(j, "id").filter(|s| !s.is_empty())
            .ok_or_else(|| err("recipe.invalidField", "skeleton", format!("{path}/id"), format!("joint {i} has no id"), j.get("id").cloned(), serde_json::json!({"type":"string","minLength":1})))?.to_string();
        unknown(j, &JOINT_KEYS, &id, &path)?;
        if !ids.insert(id.clone()) {
            return Err(err("rig.ambiguous", &id, format!("{path}/id"), format!("joint id {id} is used twice"), Some(serde_json::json!(id)), serde_json::json!({"description":"unique id"})));
        }
        let at = match j.get("at") { Some(v) => vec3(v, &id, &format!("{path}/at"))?, None => [0.0; 3] };
        let rotate = match j.get("rotate") { Some(v) => vec3(v, &id, &format!("{path}/rotate"))?, None => [0.0; 3] };
        let repeat = match j.get("repeat") {
            None => None,
            Some(r) => {
                unknown(r, &REPEAT_KEYS, &id, &format!("{path}/repeat"))?;
                let count = r["count"].as_u64().filter(|c| (1..=64).contains(c))
                    .ok_or_else(|| err("recipe.invalidField", &id, format!("{path}/repeat/count"), "repeat.count must be 1 to 64".into(), r.get("count").cloned(), serde_json::json!({"type":"integer","minimum":1,"maximum":64})))?;
                let step = match r.get("at") { Some(v) => vec3(v, &id, &format!("{path}/repeat/at"))?, None => [0.0; 3] };
                let turn = match r.get("rotate") { Some(v) => vec3(v, &id, &format!("{path}/repeat/rotate"))?, None => [0.0; 3] };
                Some((count as usize, step, turn))
            }
        };
        let radius = match j.get("radius") {
            None => None,
            Some(v) => Some(v.as_f64().filter(|r| r.is_finite() && *r > 0.0).ok_or_else(|| err("recipe.invalidField", &id,
                format!("{path}/radius"), format!("radius must be a number greater than 0, got {v}"), Some(v.clone()), serde_json::json!({"type":"number","exclusiveMinimum":0})))?),
        };
        let constraint = match j.get("constraint") { Some(c) => Some(constraint(c, &id, &format!("{path}/constraint"))?), None => None };
        let facing = match j.get("facing") {
            None => [0.0, 0.0, 1.0],
            Some(v) => {
                let f = vec3(v, &id, &format!("{path}/facing"))?;
                if len(f) < 1e-9 { return Err(err("recipe.invalidField", &id, format!("{path}/facing"),
                    "facing must be a nonzero direction in the joint's own axes".into(), j.get("facing").cloned(), serde_json::json!({"description":"nonzero three-component direction"}))); }
                norm(f)
            }
        };
        out.push(Authored {
            index: i, raw: j, parent: json::s(j, "parent").unwrap_or("root").to_string(), at, rotate,
            station: json::s(j, "station").map(str::to_string), name: json::s(j, "name").unwrap_or(&id).to_string(),
            mirror: j["mirror"] == true, repeat, constraint, radius, facing, id,
        });
    }
    Ok(out)
}

// Authored joints feed several pairwise layout routines and each marker
// adds work to sampling/export. Count aggregate instantiated nodes before
// the recursive placer (which constructs and mirrors full subtrees).
pub const MAX_AUTHORED_JOINT_ITEMS: usize = 4_096;
pub const MAX_AUTHORED_TREE_DEPTH: usize = 128;
pub const MAX_SKIN_JOINTS: usize = u16::MAX as usize + 1;

fn expansion_count(authored: &[Authored<'_>], limit: usize, depth_limit: usize) -> Result<(usize,usize)> {
    use std::collections::VecDeque;
    let by_id: HashMap<&str, usize> = authored.iter().enumerate().map(|(k,a)| (a.id.as_str(),k)).collect();
    let mut children = vec![Vec::new(); authored.len()];
    let mut pending = VecDeque::new();
    for (k,a) in authored.iter().enumerate() {
        if let Some(&parent) = by_id.get(a.parent.as_str()) {
            children[parent].push(k);
        } else {
            pending.push_back((k, 1usize, 1usize));
        }
    }
    let mut total = 0usize;
    let mut joints = 0usize;
    let mut visited = vec![false; authored.len()];
    while let Some((k,parent_copies,depth)) = pending.pop_front() {
        let a = &authored[k];
        visited[k] = true;
        let path = format!("/skeleton/joints/{}",a.index);
        anyhow::ensure!(depth <= depth_limit, err("rig.authoredDepthLimit", &a.id, format!("{path}/parent"), format!("estimated authored tree depth {depth} exceeds {depth_limit}"), Some(serde_json::json!(depth)), serde_json::json!({"type":"integer","maximum":depth_limit})));
        // Every parent's repetition includes each child subtree, and a
        // root mirror duplicates every node/marker, not just that root.
        let copies = parent_copies.checked_mul(a.repeat.map_or(1, |r|r.0))
            .and_then(|n| n.checked_mul(if a.mirror { 2 } else { 1 }))
            .ok_or_else(|| err("rig.expandedJointLimit", &a.id, format!("{path}/repeat"), "estimated expanded joint items exceed integer range".into(), Some(serde_json::json!("integer overflow")), serde_json::json!({"type":"integer","maximum":limit})))?;
        let contacts = a.raw["contacts"].as_object().map_or(0, |c|c.len());
        total = contacts.checked_add(1).and_then(|n|n.checked_mul(copies)).and_then(|n|total.checked_add(n))
            .ok_or_else(|| err("rig.expandedJointLimit", &a.id, format!("{path}/repeat"), "estimated expanded joint items exceed integer range".into(), Some(serde_json::json!("integer overflow")), serde_json::json!({"type":"integer","maximum":limit})))?;
        anyhow::ensure!(total <= limit, err("rig.expandedJointLimit", &a.id, format!("{path}/repeat"), format!("estimated {total} expanded joints and contact markers exceeds {limit}"), Some(serde_json::json!(total)), serde_json::json!({"type":"integer","maximum":limit})));
        // The checked total includes every joint; this sum cannot exceed it.
        joints += copies;
        for &c in &children[k] {
            pending.push_back((c,copies,depth+1));
        }
    }
    // Every authored tree must have an external root; disconnected cycles
    // cannot enter the queue. No recursive ancestry walk or quadratic scan.
    if let Some(k) = visited.iter().position(|v| !*v) {
        let a=&authored[k];
        return Err(err("rig.cycle", &a.id, format!("/skeleton/joints/{}/parent", a.index),
            format!("joint {} is its own ancestor", a.id), Some(serde_json::json!(a.parent)), serde_json::json!({"description":"acyclic parent graph"})));
    }
    Ok((joints,total))
}

/// Count-only before the layout generates its body, limbs or sockets. The
/// generated-parent existence is checked by build once that rig is known.
pub(crate) fn preflight(recipe: &Recipe) -> Result<()> {
    expansion_count(&read(recipe)?,MAX_AUTHORED_JOINT_ITEMS,MAX_AUTHORED_TREE_DEPTH)?;
    Ok(())
}

pub fn ensure_skin_joint_count(path: &str, actual: usize) -> Result<()> {
    anyhow::ensure!(actual <= MAX_SKIN_JOINTS,
        err("rig.skinJointLimit", "skeleton", path.into(), format!("estimated {actual} skin joints exceeds u16 joint-index limit {MAX_SKIN_JOINTS}"), Some(serde_json::json!(actual)), serde_json::json!({"type":"integer","maximum":MAX_SKIN_JOINTS})));
    Ok(())
}

/// Resolve the authored joints against the generated bones.
pub fn build(recipe: &Recipe, generated: &Generated) -> Result<Skeleton> {
    let authored = read(recipe)?;
    if authored.is_empty() { return Ok(Skeleton::default()); }
    let (joints, _) = expansion_count(&authored, MAX_AUTHORED_JOINT_ITEMS, MAX_AUTHORED_TREE_DEPTH)?;
    ensure_skin_joint_count("/skeleton/joints", generated.bones.len().checked_add(joints).ok_or_else(|| anyhow::anyhow!("/skeleton/joints: estimated skin joints exceed integer range; limit {MAX_SKIN_JOINTS}"))?)?;
    let by_id: HashMap<&str, usize> = authored.iter().enumerate().map(|(k, a)| (a.id.as_str(), k)).collect();
    let generated_names: HashSet<&str> = generated.bones.iter().map(|b| b.name.as_str()).collect();
    for a in &authored {
        let path = format!("/skeleton/joints/{}", a.index);
        // One owner per rest transform.
        for n in [a.id.as_str(), a.name.as_str()] {
            if generated_names.contains(n) || ["_L", "_R"].iter().any(|s| generated_names.contains(format!("{n}{s}").as_str())) {
                return Err(err("rig.contradiction", &a.id, format!("{path}/id"),
                    format!("{n} is already a generated bone; it would have two rest transforms"),
                    Some(serde_json::json!(n)), serde_json::json!({"description":"joint ids distinct from generated names"})));
            }
        }
        if !by_id.contains_key(a.parent.as_str()) && !generated_names.contains(a.parent.as_str()) {
            return Err(err("rig.unknownParent", &a.id, format!("{path}/parent"), format!("no joint or bone {}", a.parent),
                Some(serde_json::json!(a.parent)), serde_json::json!({"enum":by_id.keys().copied().chain(generated_names.iter().copied()).collect::<Vec<_>>()})));
        }
        if let (Some(st), Some(sp)) = (&a.station, generated.spine) {
            sp.station(st).map_err(|_| err("rig.unknownStation", &a.id, format!("{path}/station"), format!("no station {st}"), Some(serde_json::json!(st)), serde_json::json!({"description":"existing spine station id"})))?;
        } else if a.station.is_some() {
            return Err(err("rig.unknownStation", &a.id, format!("{path}/station"), "the body has no spine".into(), a.raw.get("station").cloned(), serde_json::json!({"not":{}})));
        }
    }
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, a) in authored.iter().enumerate() { children.entry(a.parent.as_str()).or_default().push(k); }
    let mut out = Skeleton::default();
    for (k, a) in authored.iter().enumerate() {
        if by_id.contains_key(a.parent.as_str()) { continue; }
        let origin = generated.position(&a.parent).unwrap();
        let axes = generated.axes(&a.parent);
        let ctx = Place { authored: &authored, children: &children, generated };
        ctx.subtree(k, &a.parent, origin, axes, "", &a.id, &mut out.joints)?;
    }
    // Names are unique across authored and generated bones.
    let mut names = HashSet::new();
    for j in &out.joints {
        if !names.insert(j.name.clone()) {
            return Err(err("rig.ambiguous", &j.id, format!("/skeleton/joints/{}", j.source),
                format!("two joints export as {}", j.name), Some(serde_json::json!(j.name)), serde_json::json!({"description":"unique exported joint names"})));
        }
        if generated_names.contains(j.name.as_str()) {
            return Err(err("rig.contradiction", &j.id, format!("/skeleton/joints/{}", j.source),
                format!("{} is already a generated bone", j.name), Some(serde_json::json!(j.name)), serde_json::json!({"description":"joint names distinct from generated names"})));
        }
    }
    Ok(out)
}

struct Place<'a> {
    authored: &'a [Authored<'a>],
    children: &'a HashMap<&'a str, Vec<usize>>,
    generated: &'a Generated<'a>,
}

impl Place<'_> {
    /// Place joint `k` and its subtree, then, at a mirrored tree root, its
    /// reflected copy.
    #[allow(clippy::too_many_arguments)]
    fn subtree(&self, k: usize, parent: &str, origin: V3, axes: [V3; 3], tag: &str, root: &str, out: &mut Vec<Joint>) -> Result<()> {
        let a = &self.authored[k];
        if a.mirror && root != a.id {
            return Err(err("rig.invalidMirror", &a.id, format!("/skeleton/joints/{}/mirror", a.index),
                "only the top joint of a tree can mirror it".into(), a.raw.get("mirror").cloned(), serde_json::json!({"const":false})));
        }
        let copies: Vec<(V3, V3, String)> = match a.repeat {
            None => vec![(a.at, a.rotate, tag.to_string())],
            Some((n, step, turn)) => (0..n).map(|i| (add(a.at, scale(step, i as f64)), add(a.rotate, scale(turn, i as f64)), format!("{tag}_{i}"))).collect(),
        };
        for (at, rotate, tag) in copies {
            let start = out.len();
            // A station-bound joint is placed in the station's transported frame.
            let (o, base) = match (&a.station, self.generated.spine) {
                (Some(st), Some(sp)) => {
                    let f = sp.frame_at_arc(sp.arc_of(st)?);
                    (f.center, [f.lateral, f.up, f.tangent])
                }
                _ => (origin, axes),
            };
            let position = add(o, apply(&base, at));
            let own = rotated(base, rotate);
            let root_name = if root == a.id { format!("{}{tag}", a.id) } else { root.to_string() };
            let name = format!("{}{tag}", a.name);
            let contacts = a.raw["contacts"].as_object().map(|c| c.iter().map(|(k, v)| {
                vec3(v, &a.id, &format!("/skeleton/joints/{}/contacts/{}", a.index, pointer(k))).map(|p| (format!("{name}.{k}"), add(position, apply(&own, p))))
            }).collect::<Result<Vec<_>>>()).transpose()?.unwrap_or_default();
            out.push(Joint {
                id: a.id.clone(), name: name.clone(), parent: parent.to_string(), root: root_name.clone(), side: Side::Center,
                position, axes: own, at, station: a.station.clone(), constraint: a.constraint.clone(), radius: a.radius,
                role: json::s(a.raw, "role").map(str::to_string), socket: json::s(a.raw, "socket").map(str::to_string), facing: a.facing,
                contacts, source: a.index, mirrored: false,
            });
            for &c in self.children.get(a.id.as_str()).into_iter().flatten() {
                self.subtree(c, &name, position, own, &tag, &root_name, out)?;
            }
            if a.mirror {
                // The plane: between a generated pair, else the parent's (or
                // station's) local midplane through its origin.
                let (plane_o, plane_n, right_parent) = match parent.strip_suffix("_L") {
                    Some(stem) if self.generated.position(&format!("{stem}_R")).is_some() => {
                        let (l, r) = (self.generated.position(parent).unwrap(), self.generated.position(&format!("{stem}_R")).unwrap());
                        if len(sub(l, r)) < 1e-9 { (o, base[0], format!("{stem}_R")) } else { (lerp3(l, r, 0.5), norm(sub(l, r)), format!("{stem}_R")) }
                    }
                    _ => (o, base[0], parent.to_string()),
                };
                let left: Vec<Joint> = out.drain(start..).collect();
                let rename = |n: &str| format!("{n}_R");
                let mut right = vec![];
                for j in &left {
                    let mut r = j.clone();
                    r.name = rename(&j.name);
                    r.parent = if j.parent == parent { right_parent.clone() } else { rename(&j.parent) };
                    r.root = rename(&j.root);
                    r.side = Side::Right;
                    r.position = reflect(j.position, plane_o, plane_n);
                    // Reflect the frame, then flip x so it stays right-handed.
                    let [x, y, z] = j.axes.map(|v| reflect_dir(v, plane_n));
                    r.axes = [scale(x, -1.0), y, z];
                    r.at = [-j.at[0], j.at[1], j.at[2]];
                    r.facing = [-j.facing[0], j.facing[1], j.facing[2]];
                    r.constraint = j.constraint.as_ref().map(mirror_constraint);
                    r.contacts = j.contacts.iter().map(|(k, p)| (k.replacen(&j.name, &r.name, 1), reflect(*p, plane_o, plane_n))).collect();
                    r.mirrored = true;
                    right.push(r);
                }
                for mut j in left {
                    let from = j.name.clone();
                    j.name = format!("{from}_L");
                    if j.parent != parent { j.parent = format!("{}_L", j.parent); }
                    j.root = format!("{}_L", j.root);
                    j.side = Side::Left;
                    j.contacts = j.contacts.iter().map(|(k, p)| (k.replacen(&from, &j.name, 1), *p)).collect();
                    out.push(j);
                }
                out.extend(right);
            }
        }
        Ok(())
    }
}

/// Clay for joints with a `radius`: a round cone to each child (or a ball at
/// a leaf), owned by the joint it starts from.
pub fn clay(skeleton: &Skeleton, recipe: &Recipe) -> Vec<Prim> {
    let mut out = vec![];
    for j in &skeleton.joints {
        let Some(r) = j.radius else { continue };
        let blend = json::f(&recipe.get("skeleton")["joints"][j.source], "blend", 0.02);
        let kids: Vec<&Joint> = skeleton.joints.iter().filter(|c| c.parent == j.name).collect();
        if kids.is_empty() {
            out.push(Prim::ellipsoid(j.position, IDENTITY, [r; 3]).bone(&j.name).blend(blend).tag(&j.root));
        }
        for c in kids {
            let rc = c.radius.unwrap_or(0.6 * r);
            out.push(Prim::round_cone(j.position, c.position, r, rc).bone(&j.name).blend(blend).tag(&j.root));
        }
    }
    out
}

/// Bones for the layout, in parent-first order.
pub fn bones(skeleton: &Skeleton) -> Vec<BoneSpec> {
    skeleton.joints.iter().map(|j| {
        let mut b = BoneSpec::new(&j.name, Some(&j.parent), j.position);
        b.leaf = !skeleton.joints.iter().any(|c| c.parent == j.name);
        b
    }).collect()
}

/// The joint names that make up one authored tree, keyed by its root name.
pub fn trees(skeleton: &Skeleton) -> Vec<(String, Side, String, Vec<String>)> {
    let mut out: Vec<(String, Side, String, Vec<String>)> = vec![];
    for j in &skeleton.joints {
        match out.iter_mut().find(|t| t.0 == j.root) {
            Some(t) => t.3.push(j.name.clone()),
            None => out.push((j.root.clone(), j.side, j.parent.clone(), vec![j.name.clone()])),
        }
    }
    out
}

/// World rest position and local axes (x lateral, y up, z forward) of any
/// bone in a layout: an authored joint's own frame, a trunk bone's
/// transported frame, or world axes for every other generated bone.
pub fn frame_of(layout: &crate::Layout, name: &str) -> Option<(V3, [V3; 3])> {
    if let Some(j) = layout.skeleton.get(name) { return Some((j.position, j.axes)); }
    let b = layout.bones.iter().find(|b| b.name == name)?;
    let trunk: Vec<(String, f64)> = layout.trunk.names.iter().cloned().zip(layout.trunk.arcs.iter().copied()).collect();
    let g = Generated { bones: &layout.bones, spine: layout.spine.as_deref(), trunk };
    Some((b.position, g.axes(name)))
}

/// Degrees about x, then y, then z of `parent` that turn it into `own`: the
/// inverse of [`rotated`].
pub fn euler_between(parent: &[V3; 3], own: &[V3; 3]) -> V3 {
    let m = |i: usize, k: usize| dot(parent[i], own[k]);
    let sb = (-m(2, 0)).clamp(-1.0, 1.0);
    let b = sb.asin();
    let (a, c) = if b.cos().abs() > 1e-9 {
        (m(2, 1).atan2(m(2, 2)), m(1, 0).atan2(m(0, 0)))
    } else {
        (0.0, (-m(0, 1)).atan2(m(1, 1)))
    };
    [a.to_degrees(), b.to_degrees(), c.to_degrees()]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_tree_budget_counts_mirrors_repeats_markers_without_placement() {
        let recipe=Recipe(serde_json::json!({"skeleton":{"joints":[
            {"id":"base","mirror":true,"repeat":{"count":4}},
            {"id":"tip","parent":"base","repeat":{"count":3},"contacts":{"heel":[0,0,0],"toe":[0,0,0]}}
        ]}}));
        let authored=read(&recipe).unwrap();
        assert_eq!(expansion_count(&authored,80,10).unwrap(),(32,80));
        let error=expansion_count(&authored,79,10).unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.expandedJointLimit","/skeleton/joints/1/repeat"));
        assert_eq!(d.received,Some(serde_json::json!(80)));
        assert_eq!(d.allowed,serde_json::json!({"type":"integer","maximum":79}));
        let huge=Recipe(serde_json::json!({"skeleton":{"joints":(0..5).map(|i| serde_json::json!({
            "id":format!("j{i}"), "parent":if i==0 {"root".into()} else {format!("j{}",i-1)}, "repeat":{"count":64}
        })).collect::<Vec<_>>()}}));
        let error=preflight(&huge).unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.expandedJointLimit","/skeleton/joints/1/repeat"));
        assert_eq!(d.received,Some(serde_json::json!(4160)));
        assert_eq!(d.allowed,serde_json::json!({"type":"integer","maximum":4096}));
        let error=expansion_count(&authored,80,1).unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.authoredDepthLimit","/skeleton/joints/1/parent"));
        assert_eq!(d.received,Some(serde_json::json!(2)));
        assert_eq!(d.allowed,serde_json::json!({"type":"integer","maximum":1}));
        assert!(ensure_skin_joint_count("/rig",MAX_SKIN_JOINTS).is_ok());
        assert!(ensure_skin_joint_count("/rig",MAX_SKIN_JOINTS+1).is_err());
    }

    #[test]
    fn euler_between_inverts_rotated() {
        let parent = rotated(IDENTITY, [12.0, -30.0, 47.0]);
        for deg in [[0.0, 0.0, 0.0], [10.0, 20.0, 30.0], [-80.0, 45.0, 170.0], [5.0, -60.0, -120.0]] {
            let own = rotated(parent, deg);
            let back = rotated(parent, euler_between(&parent, &own));
            for k in 0..3 { assert!(len(sub(back[k], own[k])) < 1e-9, "{deg:?}: {back:?} vs {own:?}"); }
        }
    }
}
