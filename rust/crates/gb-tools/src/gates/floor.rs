//! Physical gate 3: independently of foot sockets, check the serialized skin.
use super::*;
use anyhow::Context;

// Three millimetres tolerates small sole tessellation and skinning errors.
const LIMIT_M: f64 = 0.003;

pub(super) fn measure(glb: &GlbAsset) -> Result<Value> {
    measure_for(glb, None)
}

pub(super) fn measure_for(glb: &GlbAsset, only: Option<&str>) -> Result<Value> {
    let mut rows = vec![];
    let mut pass = true;
    for anim in j::arr(&glb.glb.json, "animations").iter().filter(|a| only.is_none_or(|name| a["name"].as_str() == Some(name))) {
        let name = anim["name"].as_str().context("unnamed animation")?;
        // A clip that cannot be sampled fails on its own row; it does not stop
        // the measurement of the clips that can.
        match clip_rows(glb, anim, name) {
            Ok((clip, ok)) => {
                // It never said it stands on the ground, so this is for review.
                pass &= ok || anim["extras"]["globberator"]["groundAssumed"] == true;
                rows.extend(clip);
            }
            Err(e) => {
                pass = false;
                rows.push(
                    json!({"clip":name,"grounded":true,"pass":false,"error":format!("{e:#}")}),
                );
            }
        }
    }
    Ok(
        json!({"pass":pass,"limitM":LIMIT_M,"minimumVertices":3,"samples":"keys and midpoints","clips":rows}),
    )
}

fn clip_rows(glb: &GlbAsset, anim: &Value, name: &str) -> Result<(Vec<Value>, bool)> {
    let mut rows = vec![];
    let mut pass = true;
    let meta = &anim["extras"]["globberator"];
    if meta["grounded"] == false {
        rows.push(json!({"clip":name,"grounded":false}));
        return Ok((rows, true));
    }
    let travel = GroundFrame::new(meta);
    let mut keys = vec![];
    let mut inputs = HashSet::new();
    for sampler in j::arr(anim, "samplers") {
        let input = sampler["input"]
            .as_u64()
            .context("missing animation input")? as usize;
        if inputs.insert(input) {
            keys.extend(glb.glb.read(input)?.0);
        }
    }
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    let duration = *keys.last().context("animation without keys")?;
    let mut times = keys.clone();
    times.extend(keys.windows(2).map(|w| (w[0] + w[1]) * 0.5));
    // Only while it stands on the ground, and at each end of that.
    times.extend(j::rows(&meta["groundTimes"]).into_iter().flatten().filter(|t| (0. ..=duration).contains(t)));
    times.retain(|&t| j::on_ground(meta, t));
    let assumed = meta["groundAssumed"] == true;
    for (lod, (_, mesh)) in glb.mesh_nodes().iter().enumerate() {
        let mut peak = (0., 0., 0, 0.);
        for &t in &times {
            let scene = glb.scene(lod, Some(name), t, false)?;
            let dy = travel.point([0.; 3], t, duration)[1];
            // UV seams can duplicate positions. Count only distinct
            // penetrations, not three copies of a single stray point.
            let mut below = HashSet::new();
            let mut lowest = [0_f64; 3];
            for p in scene
                .meshes
                .iter()
                .flat_map(|m| m.positions.chunks_exact(3))
            {
                let y = f64::from(p[1]) + dy;
                anyhow::ensure!(y.is_finite(), "{name} LOD {lod}: non-finite vertex height");
                if y >= 0. || !below.insert([p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]) {
                    continue;
                }
                if y < lowest[2] {
                    lowest[2] = y;
                    lowest.sort_by(f64::total_cmp);
                }
            }
            // At least three vertices must exceed the limit together.
            if (-lowest[2], -lowest[0]) > (peak.0, peak.3) {
                peak = (-lowest[2], t, below.len(), -lowest[0]);
            }
        }
        let ok = peak.0 <= LIMIT_M;
        pass &= ok;
        rows.push(json!({"clip":name,"lod":lod,"mesh":mesh,"grounded":true,
                "keys":keys.len(),"samples":times.len(),"peakTime":peak.1,"belowVertices":peak.2,
                "thirdDepthM":peak.0,"deepestAtPeakM":peak.3,"pass":ok}));
        let row = rows.last_mut().unwrap();
        if assumed { row["assumed"] = json!(true); }
        if meta["groundTimes"].is_array() { row["groundTimes"] = meta["groundTimes"].clone(); }
        if !ok && !assumed { row["fix"] = json!(format!("Raise the body or change the pose there. If {name} should be below the ground at {:.3} s, say when it is on the ground: motion.clips.{name}.ground, false or [[from, to], ...]", peak.1)); }
    }
    Ok((rows, pass))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_gltf::{Animation, Channel, Document, Joint, Material, MeshData, Track};
    #[test]
    fn rotated_tip_sinks_only_on_second_lod_between_keys_without_foot_sockets() {
        let mesh = |name: &str, y: f32| MeshData {
            name: name.into(),
            positions: vec![-0.005, y, 0., 0., y, 0.005, 0.005, y, 0.],
            normals: [0., 1., 0.].repeat(3),
            joints: vec![0; 12],
            weights: [1., 0., 0., 0.].repeat(3),
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let animation = |name: &str, grounded| Animation {
            name: name.into(), weights: None,
            extras: Some(json!({"grounded":grounded,"loop":false})),
            tracks: vec![Track {
                joint: 0,
                times: vec![0., 0.25],
                channel: Channel::Rotation(vec![
                    [0., 0., -0.5, 0.8660254],
                    [0., 0., 0.5, 0.8660254],
                ]),
            }],
        };
        let doc = Document {
            scene_name: "tip".into(),
            joints: vec![Joint {
                name: "root".into(),
                parent: None,
                rest: [0., 0.1, 0.],
            }],
            meshes: vec![mesh("fine", -0.002), mesh("coarse", -0.01)],
            animations: vec![animation("tuck", true), animation("swim", false)],
            material: Material::Clay {
                name: "test".into(),
                roughness: 0.5,
            },
            scene_extras: None,
        };
        let bytes = doc.to_glb().unwrap();
        let recipe =
            gb_core::Recipe::from_value(crate::ops::new_recipe("tip", "blank").unwrap()).unwrap();
        let result = super::super::check(&bytes, &recipe, &json!({"errors":0}), None).unwrap();
        let gate = &result["gates"][2];
        assert_eq!(gate["pass"], false);
        let clips = &gate["detail"]["wholeMeshGround"]["clips"];
        assert_eq!(clips[0]["pass"], true);
        assert_eq!(clips[1]["pass"], false);
        assert_eq!(clips[1]["peakTime"], 0.125);
        assert_eq!(clips[1]["samples"], 3);
        assert_eq!(clips[1]["belowVertices"], 3);
        assert_eq!(clips[2]["grounded"], false);
    }
}
