//! What a rig can do, read from its resolved supports, chains, contacts,
//! symmetry, joint limits and axes, and the one routing decision that
//! `motion plan`, animation discovery and baking all consume.
//!
//! Motion is authored in timed tracks and operations; names never select a gait.
use crate::anim::Animator;
use anyhow::Result;
use gb_core::{json as j, Recipe};
use serde_json::{json, Value};

/// The decision for one clip name.
pub struct Route {
    /// The animator route; errors report unavailable actions.
    pub engine: &'static str,
    pub reason: &'static str,
    /// Authored timed spec, passed to the shared recorder.
    pub spec: Option<Value>,
    pub diagnostics: Vec<Value>,
}

/// Explicit clip-authoring fields. An arbitrary name is not an action.
pub fn authored(spec: &Value) -> bool {
    ["tracks", "ops", "copy", "blend", "drift", "rootMotion"].iter().any(|k| spec.get(*k).is_some())
}

fn side_name(side: f64) -> &'static str {
    if side > 0. {
        "L"
    } else if side < 0. {
        "R"
    } else {
        "C"
    }
}

/// Support pairs from tail to head (rest hip position along travel): limbs
/// sharing a uid, each sorted left first.
pub fn pairs(an: &Animator) -> Vec<Vec<usize>> {
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for &si in &an.legs {
        let uid = an.limb(si).uid.clone();
        match groups.iter_mut().find(|g| g.0 == uid) {
            Some(g) => g.1.push(si),
            None => groups.push((uid, vec![si])),
        }
    }
    groups.sort_by(|a, b| an.st[a.1[0]].rest_j[0][2].total_cmp(&an.st[b.1[0]].rest_j[0][2]));
    groups
        .into_iter()
        .map(|(_, mut m)| {
            m.sort_by(|a, b| an.st[*b].side.total_cmp(&an.st[*a].side));
            m
        })
        .collect()
}

/// The rig's capabilities as reported by `motion plan`.
pub fn discover(an: &Animator, recipe: &Recipe) -> Value {
    let rig = &an.rig;
    let support: Vec<&str> = an.legs.iter().map(|&si| an.limb(si).key.as_str()).collect();
    let chains: Vec<Value> = rig
        .limbs
        .iter()
        .map(|l| {
            let bones: Vec<&str> = l.bones.iter().map(|&b| rig.names[b].as_str()).collect();
            let mirror = rig
                .limbs
                .iter()
                .find(|o| o.uid == l.uid && o.key != l.key && o.side == -l.side)
                .map(|o| o.key.clone());
            json!({"key":l.key,"uid":l.uid,"role":l.role,"side":side_name(l.side),"bones":bones,
                "effector":bones.last(),"support":support.contains(&l.key.as_str()),
                "contacts":l.contacts.as_ref().map(|_| {
                    // An authored support lists the points its tip joint declares.
                    let mut names = vec!["heel".to_owned(), "sole".to_owned(), "toe".to_owned()];
                    if let Some(c) = j::arr(recipe.get("skeleton"), "joints").iter().find(|jt| j::s(jt, "id") == Some(l.uid.as_str())).and_then(|jt| jt.get("contacts")).and_then(Value::as_object) {
                        let extra: Vec<String> = c.keys().filter(|k| !names.contains(k)).cloned().collect();
                        names.extend(extra);
                    }
                    json!(names)
                }).unwrap_or(json!([])),
                "supportRadius":l.support_radius,"mirror":mirror,"mountLateral":l.lateral,
                "limits":l.joint_limits.iter().map(|x|x.map(|(a,b)|json!([a,b])).unwrap_or(Value::Null)).collect::<Vec<_>>(),
                "axes":l.joint_axes.iter().map(|x|x.map(|v|json!(v)).unwrap_or(Value::Null)).collect::<Vec<_>>(),
                "bends":crate::anim::ops::bends(rig, rig.limbs.iter().position(|o| o.key == l.key).unwrap()).into_iter()
                    .map(|(b, axis, rest, lim)| json!({"bone":rig.names[b],"axis":axis,"restDeg":rest,"limits":lim.map(|(a, b)| json!([a, b]))}))
                    .collect::<Vec<_>>()})
        })
        .collect();
    let pair_keys: Vec<Vec<String>> = pairs(an)
        .iter()
        .map(|m| m.iter().map(|&si| an.limb(si).key.clone()).collect())
        .collect();
    let fins: Vec<&str> = rig
        .limbs
        .iter()
        .filter(|l| l.role == "fin")
        .map(|l| l.key.as_str())
        .collect();
    let tails: Vec<&str> = rig
        .limbs
        .iter()
        .filter(|l| l.role == "tail")
        .map(|l| l.key.as_str())
        .collect();
    // Contacts on authored joints. A branch whose tip carries both a heel and
    // a toe is a support (its chain is listed in `chains`, under the tip's
    // name); any other contact is a reported point, not planted.
    let authored_contacts: Vec<Value> = j::arr(recipe.get("skeleton"), "joints")
        .iter()
        .filter_map(|jt| {
            let names: Vec<&String> = jt.get("contacts")?.as_object()?.keys().collect();
            let id = j::s(jt, "id")?;
            let keys: Vec<&str> = rig.limbs.iter().filter(|l| l.uid == id && l.role == "leg").map(|l| l.key.as_str()).collect();
            Some(json!({"joint": id, "contacts": names, "support": !keys.is_empty(), "supports": keys,
                "reason": if keys.is_empty() { "A contact point without both a heel and a toe is reported, not planted: give the tip joint both to make the branch a ground support." }
                    else { "A branch ending in a heel-to-toe patch is a ground support: the hold and plant/release tools can use its contact patch." }}))
        })
        .collect();
    json!({
        "authoredContacts": authored_contacts,
        "chains": chains,
        "axial": {"spine": rig.spine.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>(), "tails": tails, "fins": fins},
        "supports": support,
        "massCenter": rig.mass.to_json(),
        "pairs": pair_keys,
        "symmetry": rig.limbs.iter().filter(|l| l.side > 0.).filter_map(|l| rig.limbs.iter()
            .find(|o| o.uid == l.uid && o.side == -l.side).map(|o| json!([l.key, o.key]))).collect::<Vec<_>>(),
        "clips": recipe.get("motion")["clips"].as_object().into_iter().flatten().map(|(k,_)|k).collect::<Vec<_>>(),

    })
}

/// Route a directly authored clip, with scene data used only by scene holds.
pub fn route(name: &str, raw: &Value) -> Result<Route> {
    crate::dispatch::validate_spec(name, raw)?;
    let mut spec = raw.clone();
    let direct_scene_hold=raw["ops"].as_array().into_iter().flatten().any(|op|op["op"]=="hold"&&op["to"].as_str().is_some_and(|t|t.starts_with("scene:")));
    if !direct_scene_hold {if let Some(fields) = spec.as_object_mut() { fields.shift_remove("scene"); }}
    Ok(Route { engine: "animator", reason: "authored tracks", spec: Some(spec), diagnostics: vec![] })
}
