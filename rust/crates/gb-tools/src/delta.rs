//! Developer regression for actual mesh/clip/skeleton identity, not a runtime
//! quality comparator. Artistic gate/flag comparisons were retired with check.
#![cfg(test)]
use anyhow::{Context,Result};
use gb_core::json as j;
use gb_gltf::Glb;
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::collections::BTreeMap;

/// A fingerprint of each mesh and clip, and of the rest skeleton. Bones are
/// read by name, so renumbered nodes or joint slots are not a change, and a
/// new parent, binding or bind pose is.
struct Content { meshes: BTreeMap<String, String>, clips: BTreeMap<String, String>, skeleton: String }

fn content(bytes: &[u8]) -> Result<Content> {
    let glb = Glb::parse(bytes)?;
    let nodes = j::arr(&glb.json, "nodes");
    let name=|i:&Value|->Result<String>{Ok(Glb::referenced(&glb.json,"nodes",i,"delta node")?["name"].as_str().unwrap_or("").to_owned())};
    let data = |h: &mut Sha256, accessor: &Value| -> Result<()> {
        if let Some(a) = accessor.as_u64() { for v in glb.read(a as usize)?.0 { h.update(v.to_le_bytes()); } }
        Ok(())
    };
    let mut meshes = BTreeMap::new();
    for (mi, m) in j::arr(&glb.json, "meshes").iter().enumerate() {
        let mut h = Sha256::new();
        // The bones behind the joint slots its vertices name.
        let skin=nodes.iter().find(|n|n["mesh"]==mi).and_then(|n|n.get("skin")).map(|s|Glb::referenced(&glb.json,"skins",s,"delta mesh skin")).transpose()?;
        let bones=skin.map(|s|j::arr(s,"joints").iter().map(name).collect::<Result<Vec<String>>>()).transpose()?.unwrap_or_default();
        // How much of each shape is on at rest.
        if let Some(w) = m.get("weights") { h.update(w.to_string()); }
        for p in j::arr(m, "primitives") {
            data(&mut h, &p["indices"])?;
            for (k, a) in p["attributes"].as_object().into_iter().flatten() {
                if bones.is_empty() || !(k.starts_with("JOINTS_") || k.starts_with("WEIGHTS_")) { h.update(k); data(&mut h, a)?; }
            }
            // The shapes the skin can take, by what they move.
            for (i, t) in j::arr(p, "targets").iter().enumerate() {
                h.update(format!("shape {}", m["extras"]["targetNames"][i]));
                for (k, a) in t.as_object().into_iter().flatten() { h.update(k); data(&mut h, a)?; }
            }
            if bones.is_empty() { continue; }
            let mut held: Vec<Vec<(&str, f64)>> = vec![];
            for set in 0.. {
                let (Some(js), Some(ws)) = (p["attributes"][format!("JOINTS_{set}")].as_u64(), p["attributes"][format!("WEIGHTS_{set}")].as_u64()) else { break };
                let (count,width)=glb.shape(js as usize)?;
                anyhow::ensure!(width==4 && glb.shape(ws as usize)?==(count,4),"mesh {mi}: invalid joint/weight accessor shape");
                glb.require_unsigned(js as usize,"mesh joints")?;
                let (js, ws) = (glb.read(js as usize)?.0, glb.read(ws as usize)?.0);
                anyhow::ensure!(set==0 || held.len()==js.len()/4,"mesh {mi}: joint sets have different vertex counts");
                held.resize(js.len()/4,vec![]);
                for (i, (&slot, &w)) in js.iter().zip(&ws).enumerate() { if w != 0.0 { held[i / 4].push((bones.get(slot as usize).with_context(||format!("mesh {mi}: missing skin joint {slot}"))?.as_str(),w)); } }
            }
            for mut v in held {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                for (bone, w) in v { h.update(bone); h.update([0]); h.update(w.to_le_bytes()); }
                h.update(";");
            }
        }
        meshes.insert(m["name"].as_str().unwrap_or("").to_string(), format!("{:x}", h.finalize()));
    }
    let mut clips = BTreeMap::new();
    for a in j::arr(&glb.json, "animations") {
        let mut tracks = BTreeMap::new();
        for c in j::arr(a, "channels") {
            let s=Glb::referenced(a,"samplers",&c["sampler"],"delta animation sampler")?;
            let mut h = Sha256::new();
            h.update(s["interpolation"].as_str().unwrap_or("LINEAR"));
            data(&mut h, &s["input"])?;
            data(&mut h, &s["output"])?;
            tracks.insert(format!("{}.{}", name(&c["target"]["node"])?, c["target"]["path"].as_str().unwrap_or("")), format!("{:x}", h.finalize()));
        }
        clips.insert(a["name"].as_str().unwrap_or("").to_string(), format!("{tracks:?}"));
    }
    let (parents,_)=gb_gltf::hierarchy(&glb.json,None)?;
    let parent:Vec<_>=parents.iter().map(|p|p.and_then(|i|nodes[i]["name"].as_str()).unwrap_or("").to_owned()).collect();
    let mut rows: Vec<String> = nodes.iter().zip(&parent)
        .map(|(n, p)| format!("{p:?} {}", ["name", "translation", "rotation", "scale", "matrix"].map(|k| n[k].to_string()).join(" "))).collect();
    for s in j::arr(&glb.json, "skins") {
        let bind=s.get("inverseBindMatrices").map(|a|{let(id,n)=glb.require_shape(a,16,None,"delta inverse bind matrices")?;
            anyhow::ensure!(n>=j::arr(s,"joints").len(),"delta skin has too few inverse bind matrices");glb.read(id)}).transpose()?.map_or(vec![],|x|x.0);
        for (i, joint) in j::arr(s, "joints").iter().enumerate() { rows.push(format!("bind {:?} {:?}", name(joint)?, bind.get(16 * i..16 * i + 16))); }
    }
    rows.sort();
    let rest = Sha256::new().chain_update(rows.join("\n"));
    Ok(Content { meshes, clips, skeleton: format!("{:x}", rest.finalize()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Two bones in one place, a third that hangs from one of them, and a
    /// triangle held by the second.
    fn rig(order: [&str; 4], third_on: &str, held_by: &str, bind: f32) -> Content {
        use gb_gltf::{Document, Joint, Material, MeshData};
        let at = |n: &str| order.iter().position(|x| *x == n).unwrap();
        let joints = order.iter().map(|n| Joint { name: n.to_string(), rest: if *n == "third" { [0., 1., 0.] } else { [0.; 3] },
            parent: match *n { "root" => None, "third" => Some(at(third_on)), _ => Some(at("root")) } }).collect();
        let mut bytes = Document { scene_name: "rig".into(), joints, animations: vec![], scene_extras: None, material: Material::Clay { name: "c".into(), roughness: 0.5 },
            meshes: vec![MeshData { name: "Skin".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 0., 1.].repeat(3), indices: vec![0, 1, 2],
                joints: [at(held_by) as u16, 0, 0, 0].repeat(3), weights: [1., 0., 0., 0.].repeat(3), ..Default::default() }] }.to_glb().unwrap();
        // The root's bind pose, moved along x.
        let glb = Glb::parse(&bytes).unwrap();
        let a = &glb.json["accessors"][glb.json["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize];
        let v = &glb.json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let start = bytes.len() - glb.bin.len() + (v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize + 48;
        if bind != 0. { bytes[start..start + 4].copy_from_slice(&bind.to_le_bytes()); }
        content(&bytes).unwrap()
    }

    #[test]
    fn a_new_parent_or_binding_is_a_change_and_a_new_order_is_not() {
        let base = || rig(["root", "first", "second", "third"], "first", "second", 0.);
        let differs = |b: Content| { let a = base(); (a.skeleton != b.skeleton, a.meshes != b.meshes) };
        assert_eq!(differs(base()), (false, false));
        assert_eq!(differs(rig(["root", "third", "second", "first"], "first", "second", 0.)), (false, false), "renumbered");
        // No local transform moves in any of these.
        assert_eq!(differs(rig(["root", "first", "second", "third"], "second", "second", 0.)), (true, false), "reparented");
        assert_eq!(differs(rig(["root", "first", "second", "third"], "first", "first", 0.)), (false, true), "held by another bone");
        // The same slot numbers, now naming other bones.
        assert_eq!(differs(rig(["root", "second", "first", "third"], "first", "first", 0.)), (false, true), "slots reassigned");
        assert_eq!(differs(rig(["root", "first", "second", "third"], "first", "second", 0.5)), (true, false), "bind pose moved");
    }

    #[test]
    fn a_shape_that_moves_further_or_is_renamed_is_a_change() {
        use gb_gltf::{Document, Material, MeshData, Target};
        let shaped = |name: &str, by: f32| {
            let mesh = MeshData { name: "Skin".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 0., 1.].repeat(3), indices: vec![0, 1, 2],
                joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), targets: vec![Target { name: name.into(), positions: vec![0., 0., by, 0., 0., 0., 0., 0., 0.], normals: vec![0.; 9] }], ..Default::default() };
            let bytes = Document { scene_name: "s".into(), joints: vec![gb_gltf::Joint { name: "root".into(), rest: [0.; 3], parent: None }], animations: vec![], scene_extras: None, material: Material::Clay { name: "c".into(), roughness: 0.5 }, meshes: vec![mesh] }.to_glb().unwrap();
            content(&bytes).unwrap().meshes
        };
        assert!(shaped("puff", 0.1) == shaped("puff", 0.1));
        assert!(shaped("puff", 0.1) != shaped("puff", 0.2) && shaped("puff", 0.1) != shaped("swell", 0.1));
    }


    #[test]
    fn changing_one_named_motion_track_does_not_change_geometry_or_rest_skeleton() {
        use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Track};
        let model=|amount:f32| {
            let doc=Document{scene_name:"motion".into(),joints:vec![Joint{name:"root".into(),parent:None,rest:[0.;3]}],
                meshes:vec![MeshData{name:"Skin".into(),positions:vec![0.,0.,0.,1.,0.,0.,0.,1.,0.],
                    normals:[0.,0.,1.].repeat(3),indices:vec![0,1,2],joints:vec![0;12],
                    weights:[1.,0.,0.,0.].repeat(3),..Default::default()}],
                material:Material::Clay{name:"c".into(),roughness:0.5},scene_extras:None,
                animations:vec![Animation{name:"move".into(),weights:None,extras:None,
                    tracks:vec![Track{joint:0,times:vec![0.,1.],
                        channel:Channel::Translation(vec![[0.;3],[amount,0.,0.]])}]}]};
            content(&doc.to_glb().unwrap()).unwrap()
        };
        let (a,b)=(model(0.1),model(0.3));
        assert_eq!(a.skeleton,b.skeleton);
        assert_eq!(a.meshes,b.meshes);
        assert_ne!(a.clips,b.clips);
    }
}
