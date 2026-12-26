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
use crate::skeleton::{Constraint, Skeleton};
use crate::sculpt::{err, unknown};
use anyhow::Result;
use gb_core::{json, math::*};
use gb_parts::BoneSpec;
use serde_json::Value;

/// A bar that is turned about one axis, or slid along one, to keep the pins together.
#[derive(Clone, Debug)]
pub struct Follow { pub bone: String, pub axis: V3, pub slides: bool,
    /// How far it goes from rest: radians, or a distance.
    pub range: [f64; 2] }

/// A point two bones share.
#[derive(Clone, Debug)]
pub struct Pin { pub at: V3, pub joins: [String; 2] }

#[derive(Clone, Debug)]
pub struct Link { pub name: String, pub follow: Vec<Follow>, pub pins: Vec<Pin> }

/// `rig.links`, in the recipe's space, in the order they are solved.
/// `slides` gives the line and limits of a bone that slides.
pub fn links(recipe: &Value, bones: &[BoneSpec], skeleton: &Skeleton, slides: impl Fn(&str) -> Option<(V3, [f64; 2])>) -> Result<Vec<Link>> {
    let Some(all) = recipe["rig"].get("links") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, fix: &str| err("rig.invalidLink", rid, path, message, fix);
    let all = all.as_object().ok_or_else(|| bad("/rig/links".into(), "links is an object".into(), "Write {\"NAME\": {\"follow\": [...], \"pins\": [...]}}"))?;
    let mut out: Vec<Link> = vec![];
    for (name, v) in all {
        let root = format!("/rig/links/{name}");
        if !v.is_object() { return Err(bad(root, "a link is an object".into(), "Write {\"follow\": [...], \"pins\": [...]}")); }
        unknown(v, &["axis", "follow", "pins", "pair", "note"], &root, rid, "a link")?;
        let authored = match v.get("axis") {
            None => None,
            Some(a) => Some(json::v3(a).filter(|a| len(*a) > 1e-9).map(norm).ok_or_else(|| bad(format!("{root}/axis"), "an axis is [x, y, z]".into(), "Give the direction the bars turn about, such as [1, 0, 0]"))?),
        };
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            let right = suffix == "_R";
            let bone = |v: &Value, path: String| -> Result<String> {
                let n = v.as_str().unwrap_or("");
                [format!("{n}{suffix}"), n.to_string()].into_iter().find(|n| bones.iter().any(|b| b.name == *n))
                    .ok_or_else(|| bad(path, format!("no bone {v}"), "Name a bone: `describe` lists them"))
            };
            let mut follow = vec![];
            for (i, f) in json::arr(v, "follow").iter().enumerate() {
                let at = format!("{root}/follow/{i}");
                let bone = bone(f, at.clone())?;
                if follow.iter().any(|f: &Follow| f.bone == bone) { return Err(bad(at, format!("{bone} is listed twice"), "Leave one of them out")); }
                let hinge = skeleton.get(&bone).and_then(|j| match j.constraint.as_ref().and_then(|d|d.rotation.as_ref()) {
                    Some(Constraint::Hinge { axis, min, max, reference }) => Some((norm(add(add(scale(j.axes[0], axis[0]), scale(j.axes[1], axis[1])), scale(j.axes[2], axis[2]))), [(min - reference).to_radians(), (max - reference).to_radians()])),
                    _ => None,
                });
                follow.push(match (slides(&bone), hinge, authored) {
                    (Some((axis, range)), _, _) => Follow { bone, axis, slides: true, range },
                    (None, Some((axis, range)), _) => Follow { bone, axis, slides: false, range },
                    // A turn mirrored across the middle turns the other way.
                    (None, None, Some(a)) => Follow { bone, axis: if right { [a[0], -a[1], -a[2]] } else { a }, slides: false, range: [f64::NEG_INFINITY, f64::INFINITY] },
                    (None, None, None) => return Err(bad(at, format!("{bone} has no axis to turn about"), "Add axis: [x, y, z] to the link, or a hinge to the joint")),
                });
            }
            let mut pins = vec![];
            for (i, p) in json::arr(v, "pins").iter().enumerate() {
                let path = format!("{root}/pins/{i}");
                unknown(p, &["at", "joins"], &path, rid, "a pin")?;
                let at = match &p["at"] {
                    Value::String(_) => { let b = bone(&p["at"], format!("{path}/at"))?; bones.iter().find(|x| x.name == b).unwrap().position }
                    a => json::v3(a).map(|p| if right { [-p[0], p[1], p[2]] } else { p }).ok_or_else(|| bad(format!("{path}/at"), "a pin is at [x, y, z] or a bone".into(), "Give the point where the two bars meet at rest"))?,
                };
                let j = json::arr(p, "joins");
                if j.len() != 2 { return Err(bad(format!("{path}/joins"), "a pin joins two bones".into(), "Write joins: [BONE, BONE]")); }
                let joins = [bone(&j[0], format!("{path}/joins/0"))?, bone(&j[1], format!("{path}/joins/1"))?];
                if joins[0] == joins[1] { return Err(bad(format!("{path}/joins"), format!("{} is pinned to itself", joins[0]), "Name the two bars that meet there")); }
                pins.push(Pin { at, joins });
            }
            if follow.is_empty() || pins.is_empty() { return Err(bad(root, "a link needs bones that follow and pins that hold them".into(), "Add follow: [BONE, ...] and pins: [{\"at\": [x, y, z], \"joins\": [BONE, BONE]}]")); }
            for f in &follow {
                if !pins.iter().any(|p| p.joins.iter().any(|b| above(bones, b).any(|a| a == f.bone))) {
                    return Err(bad(format!("{root}/follow"), format!("{} moves neither side of any pin", f.bone), "Leave it out, or pin a bone that it carries"));
                }
                if let Some(o) = out.iter().find(|l| l.follow.iter().any(|g| g.bone == f.bone)) {
                    return Err(bad(format!("{root}/follow"), format!("{} already follows in {}", f.bone, o.name), "Put both loops in one link"));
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
            return Err(bad(format!("/rig/links/{}", out[0].name.trim_end_matches("_L").trim_end_matches("_R")), "these links move each other's bars".into(), "Put their bars and pins in one link"));
        };
        order.push(out.remove(i));
    }
    Ok(order)
}

/// A bone and everything it hangs from.
fn above<'a>(bones: &'a [BoneSpec], bone: &'a str) -> impl Iterator<Item = &'a str> {
    std::iter::successors(Some(bone), |b| bones.iter().find(|x| x.name == *b).and_then(|x| x.parent.as_deref()))
}
