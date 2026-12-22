//! `shapes.NAME.stretch`: longer and thinner, or shorter and fatter, without
//! scaling a bone. Read back from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk with a round-ended trunk of its own in front, four joints long, and
/// a knob near its far end that has a joint to itself.
fn recipe(shapes: Value, tracks: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("stretchy", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    r["clay"]["voxel"] = json!(0.015);
    r["parts"] = json!([
        {"uid": "nose", "part": "prims", "surface": "separate", "mount": {"bind": [ids[0], ids[1], 0.0], "theta": 90}, "params": {"chain": [[0, 0.8, 0], [0, 0.8, 0.15], [0, 0.8, 0.3], [0, 0.8, 0.45], [0, 0.8, 0.6]],
            "shapes": [{"type": "cone", "a": [0, 0.8, 0], "b": [0, 0.8, 0.6], "r": [0.06, 0.06]}]}},
        {"uid": "wart", "part": "prims", "surface": "separate", "orient": "surface", "inset": -0.05, "mirror": true, "mount": {"bind": [ids[0], ids[1], 0.5], "theta": 40}, "params": {"chain": [[0, 0, 0], [0, 0.1, 0], [0, 0.2, 0]], "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.2, 0], "r": [0.05, 0.05]}]}}]);
    r["shapes"] = shapes;
    r["motion"] = json!({"include": ["act"], "clips": {"act": {"length": 1, "loop": true, "tracks": tracks}}});
    r
}

struct Built { glb: GlbAsset, scale: f64, regions: Vec<(String, Vec<usize>)> }

fn build(r: Value) -> anyhow::Result<Built> {
    let r = Recipe::from_value(r)?;
    let asset = gb_rig::assemble(&r, &Default::default())?;
    let b = gb_tools::build_asset(&r, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let mut glb = GlbAsset::load(&b.glb)?;
    // Every clip sways a little. Leave that out, to see the stretch alone.
    let mut pulled = vec![];
    for x in &asset.layout.shapes { for (b, _) in gb_rig::stretch::pulls(&asset.bones, x.stretch.as_ref().unwrap())? { pulled.push(asset.bones[b].name.clone()); } }
    let names: Vec<Value> = glb.glb.json["nodes"].as_array().unwrap().iter().map(|n| n["name"].clone()).collect();
    for a in glb.glb.json["animations"].as_array_mut().unwrap() {
        a["channels"].as_array_mut().unwrap().retain(|c| match c["target"]["path"].as_str().unwrap() {
            "translation" => pulled.iter().any(|p| names[c["target"]["node"].as_u64().unwrap() as usize] == **p),
            path => path != "rotation",
        });
    }
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    // Which exported vertices came from which part, by the nearest one built.
    let rest = all(&glb, None, 0.0);
    let mut regions: Vec<(String, Vec<usize>)> = asset.regions.iter().map(|n| (n.clone(), vec![])).collect();
    for (v, p) in rest.chunks_exact(3).enumerate() {
        let p = [p[0], p[1], p[2]].map(|x| x as f64 / scale);
        let i = (0..asset.vertex_count()).min_by(|&a, &b| {
            let d = |i: usize| len(sub(p, [0, 1, 2].map(|k| asset.positions[3 * i + k] as f64)));
            d(a).total_cmp(&d(b))
        }).unwrap();
        regions[asset.region[i] as usize].1.push(v);
    }
    Ok(Built { glb, scale, regions })
}

fn all(glb: &GlbAsset, clip: Option<&str>, t: f64) -> Vec<f32> { glb.scene(0, clip, t, false).unwrap().meshes.iter().flat_map(|m| m.positions.iter().copied()).collect() }

impl Built {
    fn skin(&self, part: &str, t: Option<f64>) -> Vec<V3> {
        let m = all(&self.glb, t.map(|_| "act"), t.unwrap_or(0.0));
        self.regions.iter().find(|r| r.0 == part).unwrap().1.iter().map(|v| [0, 1, 2].map(|k| m[3 * v + k] as f64 / self.scale)).collect()
    }
}

fn size(v: &[V3]) -> V3 { [0, 1, 2].map(|k| v.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - v.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)) }
fn nose() -> Value { json!(["nose", "nose_1", "nose_2", "nose_3"]) }
fn turn_on(name: &str) -> Value { let mut t = json!({}); t[format!("shape:{name}")] = json!([[0, 0], [0.5, 1], [1, 0]]); t }

#[test]
fn it_grows_longer_and_thinner_and_scales_no_bone() {
    for (by, volume, wide) in [(1.5, 1.0, 1.5f64.powf(-0.5)), (0.6, 1.0, 0.6f64.powf(-0.5)), (1.5, 0.0, 1.0)] {
        let b = build(recipe(json!({"long": {"stretch": {"bones": nose(), "by": by, "volume": volume}}}), turn_on("long"))).unwrap();
        let (rest, full) = (b.skin("nose", None), b.skin("nose", Some(0.5)));
        let (a, z) = (size(&rest), size(&full));
        // The round end behind the first joint keeps its length.
        assert!((z[2] - (0.06 + (a[2] - 0.06) * by)).abs() < 0.02, "{by}: {a:?} {z:?}");
        // Full thickness past the ease at its root, all the way to the free tip.
        let far = |v: &[V3]| -> f64 { let on: Vec<V3> = v.iter().zip(&rest).filter(|(_, r)| r[2] - rest.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min) > 0.4).map(|(p, _)| *p).collect(); size(&on)[0] };
        assert!((far(&full) / far(&rest) - wide).abs() < 0.03, "{by} {volume}: {} {wide}", far(&full) / far(&rest));
        let j = &b.glb.glb.json;
        assert!(j["animations"].as_array().unwrap().iter().flat_map(|a| a["channels"].as_array().unwrap()).all(|c| c["target"]["path"] != "scale"));
        // Nothing else moves.
        assert!(len(sub(size(&b.skin("body", None)), size(&b.skin("body", Some(0.5))))) < 0.002);
    }
}

/// A trunk's stretch carries what hangs from it, and leaves that its own size.
#[test]
fn what_hangs_from_it_is_carried_whole() {
    let plain = gb_rig::assemble(&Recipe::from_value(recipe(json!({}), json!({}))).unwrap(), &Default::default()).unwrap();
    let trunk: Vec<String> = plain.bones.iter().filter(|b| b.parent.is_some() && !["nose", "wart"].iter().any(|n| b.name.starts_with(n))).map(|b| b.name.clone()).filter(|n| !n.starts_with("socket")).collect();
    let b = build(recipe(json!({"long": {"stretch": {"bones": trunk, "by": 1.3}}}), turn_on("long"))).unwrap();
    let grown = size(&b.skin("body", Some(0.5)))[2] / size(&b.skin("body", None))[2];
    assert!(grown > 1.1, "{grown}");
    for side in ["wart_L", "wart_R"] {
        let (a, z) = (b.skin(side, None), b.skin(side, Some(0.5)));
        assert!(len(sub(size(&a), size(&z))) < 0.01, "{side}: {:?} {:?}", size(&a), size(&z));
    }
}

#[test]
fn a_pair_is_mirrored_and_a_side_can_move_alone() {
    let r = |name: &str| recipe(json!({"out": {"pair": true, "stretch": {"bones": ["wart", "wart_1"], "by": 1.6}}}), turn_on(name));
    let most = |b: &Built, part: &str| b.skin(part, None).iter().zip(b.skin(part, Some(0.5))).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max);
    let both = build(r("out")).unwrap();
    assert!(most(&both, "wart_L") > 0.08 && (most(&both, "wart_L") - most(&both, "wart_R")).abs() < 0.01, "{} {}", most(&both, "wart_L"), most(&both, "wart_R"));
    let left = build(r("out_L")).unwrap();
    assert!(most(&left, "wart_L") > 0.08 && most(&left, "wart_R") < 0.02);
}

/// The skin is shaded as the surface it becomes, joints and all.
#[test]
fn its_shading_matches_its_surface() {
    let mut r = recipe(json!({}), json!({}));
    for p in r["parts"].as_array_mut().unwrap() { p.as_object_mut().unwrap().remove("surface"); }
    let plain = gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(), &Default::default()).unwrap();
    let trunk: Vec<String> = plain.bones.iter().filter(|b| b.parent.is_some() && !["nose", "wart", "socket"].iter().any(|n| b.name.starts_with(n))).map(|b| b.name.clone()).collect();
    r["shapes"] = json!({"long": {"stretch": {"bones": trunk, "by": 1.4}}});
    let a = gb_rig::assemble(&Recipe::from_value(r).unwrap(), &Default::default()).unwrap();
    let pulls = gb_rig::stretch::pulls(&a.bones, a.layout.shapes[0].stretch.as_ref().unwrap()).unwrap();
    let carried: Vec<V3> = (0..a.bones.len()).map(|mut b| { let mut s = [0.0; 3]; loop { if let Some(p) = pulls.iter().find(|p| p.0 == b) { s = add(s, p.1); } match a.bones[b].parent { Some(p) => b = p, None => return s } } }).collect();
    let there: Vec<f32> = (0..a.vertex_count()).flat_map(|v| {
        let c = (0..4).fold([0.0; 3], |s, k| add(s, scale(carried[a.skin_index[4 * v + k] as usize], a.skin_weight[4 * v + k] as f64)));
        [0, 1, 2].map(|k| a.positions[3 * v + k] + a.shapes[0].moves[v][k] + c[k] as f32)
    }).collect();
    let mut own = vec![[0.0; 3]; a.vertex_count()];
    for t in a.indices.chunks_exact(3) {
        let p = [t[0], t[1], t[2]].map(|v| [0, 1, 2].map(|k| there[3 * v as usize + k] as f64));
        for &v in t { own[v as usize] = add(own[v as usize], cross(sub(p[1], p[0]), sub(p[2], p[0]))); }
    }
    let worst = (0..a.vertex_count()).map(|v| dot(norm(own[v]), norm([0, 1, 2].map(|k| (a.normals[3 * v + k] + a.shapes[0].normals[v][k]) as f64)))).fold(1.0, f64::min);
    assert!(worst > 0.8, "{worst}");
}

#[test]
fn mistakes_are_named() {
    let of = |s: Value| recipe(json!({"long": s}), turn_on("long"));
    for (want, r) in [
        ("no bone \"nose_9\" to stretch; bones: ", of(json!({"stretch": {"bones": ["nose", "nose_9"], "by": 1.5}}))),
        ("by is how many times as long", of(json!({"stretch": {"bones": nose(), "by": 1}}))),
        ("by is how many times as long", of(json!({"stretch": {"bones": nose(), "by": 9}}))),
        ("bones is a list of bone names", of(json!({"stretch": {"bones": "nose", "by": 1.5}}))),
        ("volume is how much of it to keep", of(json!({"stretch": {"bones": nose(), "by": 1.5, "volume": 2}}))),
        ("needs ops or a stretch", of(json!({"ops": []}))),
    ] {
        let e = format!("{:#}", build(r).err().unwrap_or_else(|| panic!("{want}: built")));
        assert!(e.contains(want), "{want}: {e}");
    }
}

#[test]
fn a_renamed_limb_keeps_its_stretch() {
    let mut r = recipe(json!({"out": {"pair": true, "stretch": {"bones": ["arm_0", "arm_1"], "by": 1.4}}}), turn_on("out"));
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": [ids[0], ids[ids.len() - 1], 0.4], "theta": 20}, "segments": [[0.3, 0, 0], [0.3, 0, 0]], "radii": [0.06, 0.05, 0.04]}]);
    build(r.clone()).unwrap();
    let next = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "leg"})]).unwrap().0;
    assert_eq!(next["shapes"]["out"]["stretch"]["bones"], json!(["leg_0", "leg_1"]));
    build(next).unwrap();
}
