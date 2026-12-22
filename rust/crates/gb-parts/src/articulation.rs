//! How a limb bends, authored on the limb: joint limits and axes, the root's
//! range, and named poses such as a folded wing.
//!
//! ```json
//! "articulation": {
//!   "root": [0, 150],
//!   "joints": [{"bend": [10, 115], "axis": [0.2, -0.98, 0.08]}, {"bend": [0, 115]}],
//!   "poses": {"stand": "stowed", "move": "stowed", "stowed": [74, 56], "air": "rest"},
//!   "sweptFlight": true
//! }
//! ```
//! `joints` lists the inner joints from the root outward. A pose is a bend per
//! inner joint in degrees, `"rest"`, the name of another pose, or for a wing
//! `"flank"`: folded against the body by the engine. A joint with an `axis`
//! turns only about it, and its bends are measured around it.
use anyhow::{bail, ensure, Result};
use gb_core::json as j;
use serde_json::{json, Map, Value};

const KEYS: [&str; 4] = ["root", "joints", "poses", "sweptFlight"];
const JOINT_KEYS: [&str; 3] = ["bend", "axis", "type"];
/// When the animator asks for each pose: standing, moving on the ground,
/// put away, flying, and swimming.
pub const POSES: [&str; 5] = ["stand", "move", "stowed", "air", "water"];

fn only(v: &Value, keys: &[&str], what: &str) -> Result<()> {
    let Some(o) = v.as_object() else { bail!("{what} must be an object") };
    for k in o.keys() { ensure!(keys.contains(&k.as_str()), "{what} has no field {k:?}; it reads {}", keys.join(", ")); }
    Ok(())
}

fn range(v: &Value, what: &str) -> Result<()> {
    let n = j::nums(v);
    ensure!(v.as_array().is_some_and(|a| a.len() == 2) && n.len() == 2 && n[0] <= n[1], "{what} must be [min, max] in degrees");
    Ok(())
}

/// The limb's articulation in the form the animator reads, checked against a
/// limb of `segments` bones. `None` when the limb has none.
pub fn read(limb: &Value, segments: usize) -> Result<Option<Value>> {
    let a = &limb["articulation"];
    if a.is_null() { return Ok(None); }
    let uid = j::s(limb, "uid").unwrap_or("limb");
    let inner = segments.saturating_sub(1);
    let wing = [&limb["role"], &limb["motion"]].iter().any(|r| r.as_str().is_some_and(|r| r.to_ascii_lowercase().contains("wing")));
    only(a, &KEYS, &format!("{uid}.articulation"))?;
    let mut out = Map::new();
    if !a["root"].is_null() {
        range(&a["root"], &format!("{uid}.articulation.root"))?;
        out.insert("root".into(), json!({"range_deg": a["root"]}));
    }
    if !a["joints"].is_null() {
        ensure!(a["joints"].as_array().is_some_and(|x| x.len() == inner), "{uid}.articulation.joints needs one entry for each of its {inner} inner joints");
        let mut joints = vec![];
        for (k, jt) in j::arr(a, "joints").iter().enumerate() {
            let what = format!("{uid}.articulation.joints[{k}]");
            only(jt, &JOINT_KEYS, &what)?;
            if !jt["bend"].is_null() { range(&jt["bend"], &format!("{what}.bend"))?; }
            if !jt["axis"].is_null() { ensure!(j::v3k(jt, "axis").is_some_and(|v| gb_core::len(v) > 1e-9), "{what}.axis must be a nonzero [x, y, z]"); }
            ensure!(matches!(jt["type"].as_str(), Some("hinge" | "ball")) || jt["type"].is_null(), "{what}.type must be hinge or ball");
            if let Some(axis) = j::v3k(jt, "axis") {
                ensure!(jt["type"] != "ball", "{what}: a ball joint bends any way; remove its axis or make it a hinge");
                for s in &j::arr(limb, "segments")[k.min(j::arr(limb, "segments").len())..].iter().take(2).collect::<Vec<_>>() {
                    let along = j::v3(s).map_or(0.0, |s| gb_core::dot(gb_core::norm(axis), gb_core::norm(s)).abs());
                    ensure!(along < 0.985, "{what}.axis runs along the bone, so turning about it would twist the limb instead of bending it");
                }
            }
            joints.push(json!({"bend_deg": jt["bend"], "axis": jt["axis"], "type": jt["type"].as_str().unwrap_or("hinge")}));
        }
        out.insert("joints".into(), json!(joints));
    }
    if !a["poses"].is_null() {
        let what = format!("{uid}.articulation.poses");
        only(&a["poses"], &POSES, &what)?;
        let poses = a["poses"].as_object().unwrap();
        let mut states = Map::new();
        for (name, pose) in poses {
            // A pose the animator never asks this limb for would do nothing.
            ensure!(wing || !matches!(name.as_str(), "stand" | "move"), "{what}.{name}: only a wing holds a pose on the ground; other limbs follow their gait or action");
            // Follow names to the end, so a loop or a missing pose is an error here.
            let mut at = pose;
            let mut hops = 0;
            while let Some(next) = at.as_str().filter(|s| !matches!(*s, "rest" | "flank")) {
                at = poses.get(next).ok_or_else(|| anyhow::anyhow!("{what}.{name} names {next:?}, which is not one of its poses"))?;
                hops += 1;
                ensure!(hops <= poses.len(), "{what}.{name} refers back to itself");
            }
            let state = if at == "rest" { json!("rest") } else if at == "flank" {
                ensure!(wing, "{what}.{name}: only a wing can fold to the \"flank\"; give bends in degrees");
                json!({"flank": true})
            } else {
                ensure!(at.as_array().is_some_and(|x| x.len() == inner && x.iter().all(Value::is_number)), "{what}.{name} must be \"rest\", \"flank\", another pose, or {inner} bends in degrees");
                json!({"bend": at})
            };
            ensure!(!wing || name != "air" || state == "rest", "{what}.air: a wing flaps from its resting shape, so it takes only \"rest\"; change the segments to change its spread");
            states.insert(name.clone(), state);
        }
        ensure!(poses.get("stowed").is_none() || poses.iter().any(|(k, v)| k != "stowed" && v == "stowed"),
            "{what}.stowed is not used: name it from {}, as in \"{}\": \"stowed\"", if wing { "stand, move or water" } else { "air or water" }, if wing { "stand" } else { "air" });
        out.insert("states".into(), Value::Object(states));
    }
    ensure!(a["sweptFlight"].is_null() || a["sweptFlight"].is_boolean(), "{uid}.articulation.sweptFlight must be true or false");
    Ok(Some(Value::Object(out)))
}

pub fn swept_flight(limb: &Value) -> bool { limb["articulation"]["sweptFlight"] == true }

#[cfg(test)]
mod tests {
    use super::*;
    fn wing(a: Value) -> Result<Option<Value>> { read(&json!({"uid": "wing", "role": "wing", "segments": [[1, 0, 0], [1, 0, 0.5], [1, 0, 0]], "articulation": a}), 3) }

    #[test]
    fn poses_follow_names_and_mistakes_say_what_to_fix() {
        let ok = wing(json!({"root": [0, 150], "joints": [{"bend": [10, 115]}, {}], "poses": {"stand": "stowed", "stowed": [74, 56], "air": "rest"}})).unwrap().unwrap();
        assert_eq!(ok["states"], json!({"stand": {"bend": [74, 56]}, "stowed": {"bend": [74, 56]}, "air": "rest"}));
        assert!(read(&json!({"uid": "leg"}), 3).unwrap().is_none());
        for (bad, says) in [
            (json!({"pose": {}}), "no field \"pose\""),
            (json!({"root": [90, 10]}), "[min, max]"),
            (json!({"joints": [{}]}), "each of its 2 inner joints"),
            (json!({"joints": [{"axis": [0, 0, 0]}, {}]}), "nonzero"),
            (json!({"joints": [{"type": "saddle"}, {}]}), "hinge or ball"),
            (json!({"poses": {"stand": "stowed"}}), "not one of its poses"),
            (json!({"poses": {"stand": "move", "move": "stand"}}), "refers back to itself"),
            (json!({"poses": {"stowed": [74]}}), "2 bends"),
            (json!({"poses": {"nap": "rest"}}), "no field \"nap\""),
            (json!({"poses": {"air": [10, 20]}}), "takes only"),
            (json!({"poses": {"stowed": [10, 20]}}), "is not used"),
            (json!({"joints": [{"axis": [2, 0, 0.1]}, {}]}), "runs along the bone"),
            (json!({"joints": [{"axis": [0, 1, 0], "type": "ball"}, {}]}), "ball joint"),
            (json!({"sweptFlight": "yes"}), "true or false"),
        ] {
            let e = wing(bad.clone()).unwrap_err().to_string();
            assert!(e.contains(says), "{bad}: {e}");
        }
        for (pose, says) in [(json!({"stowed": "flank"}), "only a wing"), (json!({"stand": [10, 20]}), "only a wing holds")] {
            let e = read(&json!({"uid": "arm", "role": "arm", "articulation": {"poses": pose}}), 3).unwrap_err().to_string();
            assert!(e.contains(says), "{e}");
        }
    }
}
