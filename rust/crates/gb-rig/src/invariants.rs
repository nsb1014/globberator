//! Construction invariants that must hold before recording any animation.
use crate::{Asset, TipContacts};
use anyhow::{ensure, Context, Result};
use gb_core::{diagnostic::Diagnostic, json as j, math::*};
use serde_json::Value;

fn reflected(left: &Value, right: &Value, uid: &str) -> Result<()> {
    let a = j::arr(left, "hinges");
    let b = j::arr(right, "hinges");
    ensure!(a.len() == b.len(), "rig.hingeCount {uid}");
    // The animator conjugates a local rotation through the placed frame.
    // Reflection therefore belongs in the frame, never a second negation
    // of the local hinge. A world axial vector transforms as det(R) R v.
    for (i, (l, r)) in a.iter().zip(b).enumerate() {
        let x = j::v3k(l, "axis").context("missing left hinge axis")?;
        let y = j::v3k(r, "axis").context("missing right hinge axis")?;
        ensure!(
            len(x) > 1e-8
                && len(y) > 1e-8
                && dot(norm(x), norm(y)) > 0.99999
                && l["angle"] == r["angle"]
                && l["role"] == r["role"],
            Diagnostic::error("rig.reversedHinge",uid,format!("/rig/hinges/{i}"),"reflected local hinge axes, angles or roles disagree",
                Some(serde_json::json!({"rightBone":r["bone"],"leftAxis":x,"rightAxis":y,"rightAngle":r["angle"],"rightRole":r["role"]})),
                serde_json::json!({"properties":{"rightAxis":{"description":"nonzero, same direction as leftAxis"},"rightAngle":{"const":l["angle"]},"rightRole":{"const":l["role"]}}}))
        );
    }
    if !a.is_empty() {
        let (lf, rf) = (j::arr(left, "frame"), j::arr(right, "frame"));
        ensure!(lf.len() == 3 && rf.len() == 3, "rig.invalidFrame {uid}");
        // The pair mirrors across world X, or on a turned trunk across the
        // mount frame's lateral axis.
        let n = j::v3k(left, "mirror").map(norm).unwrap_or([1.0, 0.0, 0.0]);
        ensure!(j::v3k(right, "mirror").is_none_or(|m| len(sub(norm(m), n)) < 1e-9),
            "rig.reflection {uid}: the sides disagree on the mirror plane");
        for (c, d) in lf.iter().zip(rf) {
            let v = j::v3(c).context("invalid left frame")?;
            let axis = j::v3(d).context("invalid right frame")?;
            ensure!(len(sub(sub(v, scale(n, 2.0 * dot(v, n))), axis)) < 1e-6, "rig.reflection {uid}");
        }
    }
    Ok(())
}

pub fn validate(asset: &Asset) -> Result<()> {
    let mut nodes = std::collections::HashSet::new();
    for (i, b) in asset.bones.iter().enumerate() {
        ensure!(nodes.insert(&b.name) && asset.bone_index.get(&b.name) == Some(&i), "rig.ambiguous {}", b.name);
        ensure!(b.parent.is_none_or(|parent| parent < i), "rig.invalidParent {}", b.name);
        ensure!(b.rest.iter().all(|v| v.is_finite()), "rig.nonfiniteBone {}", b.name);
    }
    let mut contacts = std::collections::HashSet::new();
    for (name, point) in &asset.contacts {
        ensure!(contacts.insert(name), "rig.ambiguousMarker {name}");
        ensure!(point.iter().all(|v| v.is_finite()), "rig.nonfiniteMarker {name}");
    }
    for (key, l) in &asset.layout.limbs {
        if l.tip_contacts != TipContacts::TerminalMesh {
            for marker in ["heel", "sole", "toe"] {
                let id = format!("{key}.{marker}");
                ensure!(
                    asset
                        .contacts
                        .iter()
                        .any(|(k, p)| k == &id && p.iter().all(|v| v.is_finite())),
                    "rig.missingMarker {id}"
                );
            }
        }
        if l.suffix == "_L" {
            let other = asset
                .layout
                .limbs
                .iter()
                .find(|(_, r)| r.uid == l.uid && r.suffix == "_R")
                .context("rig.incompletePair")?;
            match (&l.tip_anim, &other.1.tip_anim) {
                (Some(a), Some(b)) => reflected(a, b, &l.uid)?,
                (None, None) => {}
                _ => anyhow::bail!("rig.incompletePair {}.tip", l.uid),
            }
        }
    }
    ensure!(asset.skin_weight.len() == asset.vertex_count() * 4
        && asset.skin_index.len() == asset.skin_weight.len(), "rig.incompleteSkin");
    ensure!(asset.positions.iter().all(|v| v.is_finite()), "rig.nonfiniteMesh");
    ensure!(asset.indices.iter().all(|&i| (i as usize) < asset.vertex_count()), "rig.invalidMeshIndex");
    for (i, weights) in asset.skin_weight.chunks_exact(4).enumerate() {
        ensure!(
            weights.iter().all(|&w| w.is_finite() && w >= 0.)
                && (weights.iter().sum::<f32>() - 1.).abs() < 0.002,
            "rig.invalidWeights vertex {i}"
        );
        ensure!(asset.skin_index[i * 4..i * 4 + 4].iter().all(|&b| (b as usize) < asset.bones.len()),
            "rig.invalidSkinIndex vertex {i}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reversed_local_hinge_is_identified() {
        let a =
            json!({"frame":[[1,0,0],[0,1,0],[0,0,1]],"hinges":[{"axis":[0,1,0],"bone":"jaw_L"}]});
        let mut b = a.clone();
        b["frame"][0][0] = json!(-1);
        b["hinges"][0]["bone"] = json!("jaw_R");
        reflected(&a, &b, "claw").unwrap();
        b["hinges"][0]["axis"] = json!([0, -1, 0]);
        let error=reflected(&a,&b,"claw").unwrap_err();
        let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.reversedHinge","/rig/hinges/0"));
        assert_eq!(d.received.as_ref().unwrap()["rightBone"],json!("jaw_R"));
        assert_eq!(d.received.as_ref().unwrap()["rightAxis"],json!([0.0,-1.0,0.0]));
    }
}
