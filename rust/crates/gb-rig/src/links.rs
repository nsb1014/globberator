//! Linked joints: bars pinned to each other in a closed loop, such as a fish's
//! jaw, a beak that lifts as the cheekbone pushes it, or a piston.
//!
//! ```json
//! "rig": {"links": {
//!   "jaw": {"axis": [1, 0, 0], "follow": ["coupler", "beak"],
//!           "pins": [{"at": [0, 0.5, 0.9], "joins": ["coupler", "beak"]}]}
//! }}
//! ```
//!
//! A skeleton is a tree, so one pin of the loop is left out of it. A clip moves
//! the bars it likes, and the ones that `follow` are turned until every pin meets.
use crate::sculpt::{err, unknown};
use anyhow::Result;
use gb_core::{json, math::*};
use gb_parts::BoneSpec;
use serde_json::Value;

use gb_core::field_fact::{FieldFact,FieldGroup,keys};
const LINKS: &[FieldFact] = &[FieldFact::new("NAME","Named mechanical closing link, requires nonempty follow and pins; actual joint authority still applies.")];
const LINK_FIELDS: [FieldFact;5] = [
    FieldFact::new("axis","Optional nonzero recipe-space rotation direction; omitted uses declared hinge; native slide uses own axis."),
    FieldFact::with_example("follow","Nonempty list of exact follower bones; no repeats or reuse in other links; each must move a pin side.",r#"["coupler","beak"]"#),
    FieldFact::with_example("pins","Nonempty list of rest pin points with two joined bones.",r#"[{"at":[0,0.5,0.9],"joins":["coupler","beak"]}]"#),
    FieldFact::new("pair","Boolean default false; true resolves _L/_R links and mirrored directions."),
    FieldFact::new("note","Optional annotation; not evaluated."),
];
const PIN_FIELDS: [FieldFact;2] = [
    FieldFact::new("at","Required [x,y,z] point in recipe-space units or exact bone name at its rest pivot."),
    FieldFact::new("joins","Exactly two distinct bone names sharing the pin."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("rig.links",LINKS),FieldGroup::new("rig.links.NAME",&LINK_FIELDS),FieldGroup::new("rig.links.NAME.pins",&PIN_FIELDS).rows()]
}
/// A bar that is turned about one axis, or slid along one, to keep the pins together.
#[derive(Clone, Debug)]
pub struct Follow {
    pub bone: String,
    /// Optional physical direction of the one-DOF link, in recipe axes.
    /// Zero means no separate direction: use the resolved joint hinge.
    pub axis: V3,
    pub slides: bool,
}

/// A point two bones share.
#[derive(Clone, Debug)]
pub struct Pin { pub at: V3, pub joins: [String; 2] }

#[derive(Clone, Debug)]
pub struct Link { pub name: String, pub follow: Vec<Follow>, pub pins: Vec<Pin> }

/// `rig.links`, in the recipe's space, in the order they are solved.
/// `slides` gives the line and limits of a bone that slides.
pub fn links(recipe: &Value, bones: &[BoneSpec], slides: impl Fn(&str) -> Option<(V3, [f64; 2])>) -> Result<Vec<Link>> {
    let Some(all) = recipe["rig"].get("links") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, received: Option<Value>, allowed: Value| err("rig.invalidLink", rid, path, message, received, allowed);
    let all = all.as_object().ok_or_else(|| bad("/rig/links".into(), "links is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))?;
    let mut out: Vec<Link> = vec![];
    for (name, v) in all {
        let root = format!("/rig/links/{}", gb_core::diagnostic::pointer(name));
        if !v.is_object() { return Err(bad(root, "a link is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &keys(&LINK_FIELDS), &root, rid, "a link")?;
        let authored = match v.get("axis") {
            None => None,
            Some(a) => Some(json::v3(a).filter(|a| len(*a) > 1e-9).map(norm).ok_or_else(|| bad(format!("{root}/axis"), "an axis is [x, y, z]".into(), Some(a.clone()), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"})))?),
        };
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            let right = suffix == "_R";
            let bone = |v: &Value, path: String| -> Result<String> {
                let n = v.as_str().unwrap_or("");
                [format!("{n}{suffix}"), n.to_string()].into_iter().find(|n| bones.iter().any(|b| b.name == *n))
                    .ok_or_else(|| bad(path, format!("no bone {v}"), Some(v.clone()), serde_json::json!({"enum":bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>()})))
            };
            let mut follow = vec![];
            for (i, f) in json::arr(v, "follow").iter().enumerate() {
                let at = format!("{root}/follow/{i}");
                let bone = bone(f, at.clone())?;
                if follow.iter().any(|f: &Follow| f.bone == bone) { return Err(bad(at, format!("{bone} is listed twice"), Some(serde_json::json!(bone)), serde_json::json!({"description":"unique followed bone per link"}))); }
                // Layout describes physical connections, not motion authority.
                // The actual assembled JointTable supplies all ranges and the
                // signed hinge/native slide frame when a clip is solved.
                follow.push(if let Some((axis, _))=slides(&bone) {
                    Follow { bone, axis, slides:true }
                } else {
                    let a=authored.unwrap_or([0.;3]);
                    Follow { bone, axis:if right{[a[0],-a[1],-a[2]]}else{a}, slides:false }
                });
            }
            let mut pins = vec![];
            for (i, p) in json::arr(v, "pins").iter().enumerate() {
                let path = format!("{root}/pins/{i}");
                unknown(p, &keys(&PIN_FIELDS), &path, rid, "a pin")?;
                let at = match &p["at"] {
                    Value::String(_) => { let b = bone(&p["at"], format!("{path}/at"))?; bones.iter().find(|x| x.name == b).unwrap().position }
                    a => json::v3(a).map(|p| if right { [-p[0], p[1], p[2]] } else { p }).ok_or_else(|| bad(format!("{path}/at"), "a pin is at [x, y, z] or a bone".into(), Some(a.clone()), serde_json::json!({"oneOf":[{"type":"string"},crate::sculpt::vector_schema(3)]})))?,
                };
                let j = json::arr(p, "joins");
                if j.len() != 2 { return Err(bad(format!("{path}/joins"), "a pin joins two bones".into(), Some(serde_json::json!(j)), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"items":serde_json::json!({"type":"string"})}))); }
                let joins = [bone(&j[0], format!("{path}/joins/0"))?, bone(&j[1], format!("{path}/joins/1"))?];
                if joins[0] == joins[1] { return Err(bad(format!("{path}/joins"), format!("{} is pinned to itself", joins[0]), Some(serde_json::json!(joins)), serde_json::json!({"type":"array","uniqueItems":true,"minItems":2,"maxItems":2}))); }
                pins.push(Pin { at, joins });
            }
            if follow.is_empty() || pins.is_empty() { return Err(bad(root, "a link needs bones that follow and pins that hold them".into(), Some(v.clone()), serde_json::json!({"required":["follow","pins"],"properties":{"follow":{"type":"array","minItems":1},"pins":{"type":"array","minItems":1}}}))); }
            for f in &follow {
                if !pins.iter().any(|p| p.joins.iter().any(|b| above(bones, b).any(|a| a == f.bone))) {
                    return Err(bad(format!("{root}/follow"), format!("{} moves neither side of any pin", f.bone), Some(serde_json::json!(f.bone)), serde_json::json!({"description":"followed bone moves at least one side of a pin"})));
                }
                if let Some(o) = out.iter().find(|l| l.follow.iter().any(|g| g.bone == f.bone)) {
                    return Err(bad(format!("{root}/follow"), format!("{} already follows in {}", f.bone, o.name), Some(serde_json::json!(f.bone)), serde_json::json!({"description":"each followed bone belongs to one link"})));
                }
            }
            out.push(Link { name: format!("{name}{suffix}"), follow, pins });
        }
    }
    // A link that moves another's bars goes first.
    let waits = |a: &Link, b: &Link| a.pins.iter().flat_map(|p| &p.joins).any(|j| above(bones, j).any(|x| b.follow.iter().any(|f| f.bone == x)));
    let mut order: Vec<Link> = vec![];
    while !out.is_empty() {
        let Some(i) = (0..out.len()).find(|&i| (0..out.len()).all(|k| k == i || !waits(&out[i], &out[k]))) else {
            return Err(bad(format!("/rig/links/{}", out[0].name.trim_end_matches("_L").trim_end_matches("_R")), "these links move each other's bars".into(), Some(serde_json::json!(out.iter().map(|x|&x.name).collect::<Vec<_>>())), serde_json::json!({"description":"links do not move one another"})));
        };
        order.push(out.remove(i));
    }
    Ok(order)
}

/// A bone and everything it hangs from.
fn above<'a>(bones: &'a [BoneSpec], bone: &'a str) -> impl Iterator<Item = &'a str> {
    std::iter::successors(Some(bone), |b| bones.iter().find(|x| x.name == *b).and_then(|x| x.parent.as_deref()))
}
