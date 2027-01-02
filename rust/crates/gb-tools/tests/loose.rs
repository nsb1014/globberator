//! `loose`: skin on a spring, read from the exported file.
mod common;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

const VOXEL: f64 = 0.02;

/// A plain trunk with a loose belly, carried by whatever `tracks` say.
fn recipe(area: Value, clip: Value, pelvis_intent: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("loose", "blank").unwrap();
    r["clay"]["voxel"] = json!(VOXEL);
    // Each scientific skin control names its own drive, separately from
    // the skin's native spring mechanism. No other joint is unlocked.
    common::intent(&mut r,"pelvis",pelvis_intent);
    let mut belly = json!({"frame": {"station": "r0"}, "mask": {"sphere": [0, -0.12, 0.5]}, "radius": 0.06, "falloff": 0.16, "freq": 2.0, "damping": 0.2});
    for (k, v) in area.as_object().unwrap() { belly[k] = v.clone(); }
    r["loose"] = json!({"belly": belly});
    r["motion"] = json!({"include": ["act"], "clips": {"act": clip}});
    r
}

/// The body drives forward and stops dead at half a second.
fn stop_intent() -> Value { json!({"translation":[[0,0],[0,0],[0,0.5]]}) }
fn stop() -> Value { json!({"length": 4, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.5, 0, 0, 0.5], [4, 0, 0, 0.5]]}}) }

struct Built { glb: GlbAsset, still: GlbAsset, report: Value, scale: f64 }

fn build(r: Value) -> anyhow::Result<Built> {
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    // The same file with its loose bones left where the body carries them.
    let mut still = GlbAsset::load(&b.glb)?;
    let doc = &mut still.glb.json;
    let loose: Vec<Value> = doc["nodes"].as_array().unwrap().iter().enumerate().filter(|(_, n)| n["name"].as_str().is_some_and(|n| n.starts_with("loose_"))).map(|(i, _)| json!(i)).collect();
    assert!(!loose.is_empty());
    for a in doc["animations"].as_array_mut().unwrap() { a["channels"].as_array_mut().unwrap().retain(|c| !loose.contains(&c["target"]["node"])); }
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { glb, still, report, scale })
}

impl Built {
    fn skin(&self, g: &GlbAsset, lod: usize, clip: Option<&str>, t: f64) -> Vec<V3> {
        g.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64 / self.scale)).collect()
    }
    /// Where each vertex rests, and how far the springs move it at time t.
    fn moved(&self, lod: usize, t: f64) -> Vec<(V3, V3)> {
        let (on, off) = (self.skin(&self.glb, lod, Some("act"), t), self.skin(&self.still, lod, Some("act"), t));
        self.skin(&self.glb, lod, None, 0.0).into_iter().zip(on.iter().zip(off).map(|(a, b)| sub(*a, b))).collect()
    }
    fn furthest(&self, lod: usize, t: f64) -> V3 { self.moved(lod, t).into_iter().map(|m| m.1).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap() }
}

#[test]
fn a_belly_goes_on_after_a_stop_then_settles_at_every_detail_level() {
    let b = build(recipe(json!({}), stop(), stop_intent())).unwrap();
    for lod in 0..3 {
        // Thrown forward by the stop, back past its rest, then still.
        let after: Vec<f64> = (0..100).map(|i| b.furthest(lod, 0.5 + i as f64 / 100.0)[2]).collect();
        let (most, least) = (after.iter().copied().fold(0.0, f64::max), after.iter().copied().fold(0.0, f64::min));
        assert!(most > 0.03 && least < -0.01, "lod {lod}: {most} {least}");
        assert!(len(b.furthest(lod, 3.9)) < 0.001, "lod {lod}: {:?}", b.furthest(lod, 3.9));
        // Only the skin in the area moves, and nothing passes the limit.
        for (p, d) in b.moved(lod, 0.6) {
            assert!(len(d) < 0.0801, "{p:?} {d:?}");
            if p[1] > 0.62 || p[2].abs() > 0.3 { assert!(len(d) < 1e-6, "{p:?} {d:?}"); }
        }
    }
    let row = &b.report["loose"]["belly"];
    assert!(row["moves"].as_f64().unwrap() > 0.03 && row.get("stillMoving").is_none(), "{row}");
    // Cut the clip short and the report says that it was still swinging.
    let mut cut = stop();
    cut["length"] = json!(0.7);
    cut["tracks"]["bone:pelvis.translation"][2][0] = json!(0.7);
    let cut = build(recipe(json!({}), cut, stop_intent())).unwrap();
    assert!(cut.report["loose"]["belly"]["stillMoving"].as_f64().unwrap() > 0.01, "{}", cut.report["loose"]);
}

#[test]
fn a_loop_comes_back_to_where_it_was_and_how_fast() {
    let hop = json!({"length": 0.6, "loop": true, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.3, 0, 0.1, 0], [0.6, 0, 0, 0]]}});
    let b = build(recipe(json!({"damping": 0.1}), hop, json!({"translation":[[0,0],[0,0.1],[0,0]]}))).unwrap();
    let at = |t: f64| b.furthest(0, t)[1];
    assert!((at(0.0) - at(0.6)).abs() < 1e-5);
    let step = 1.0 / 30.0;
    let (leaving, coming) = (at(step) - at(0.0), at(0.6) - at(0.6 - step));
    let fastest = (0..18).map(|i| (at((i + 1) as f64 * step) - at(i as f64 * step)).abs()).fold(0.0, f64::max);
    assert!(fastest > 0.004, "{fastest}");
    assert!((leaving - coming).abs() < 0.6 * fastest, "{leaving} {coming} {fastest}");
}

#[test]
fn it_hangs_the_other_way_when_the_body_is_upside_down() {
    let over = json!({"length": 3, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [1, 0, 0, 180], [3, 0, 0, 180]]}});
    let b = build(recipe(json!({}), over.clone(), json!({"type":"hinge","axis":[0,0,1],"min":0,"max":180}))).unwrap();
    // In the world it goes down, which is up into the turned body.
    let d = b.furthest(0, 2.95);
    assert!(d[1] < -0.02 && d[0].abs() < 0.01 && d[2].abs() < 0.01, "{d:?}");
    assert!(len(b.furthest(0, 0.0)) < 1e-6, "the rest pose already hangs");
    let light = build(recipe(json!({"gravity": 0}), over, json!({"type":"hinge","axis":[0,0,1],"min":0,"max":180}))).unwrap();
    assert!(len(light.furthest(0, 2.95)) < 0.001);
}

/// A flap under the trunk beside a post, and an ear on a chain.
fn beside() -> Value {
    let shake = json!({"from": "rest", "length": 4, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.12, 0.12, 0, 0], [0.24, -0.12, 0, 0], [0.36, 0.12, 0, 0], [0.48, 0, 0, 0], [4, 0, 0, 0]]}});
    let mut r = recipe(json!({}), shake, json!({"translation":[[-0.12,0.12],[0,0],[0,0]]}));
    r["parts"] = json!([
        {"uid": "flap", "part": "prims", "orient": "native", "mount": {"bind": ["r0", "r1", 0.5], "theta": -90}, "params": {"shapes": [
            {"type": "ellipsoid", "center": [0, -0.08, 0], "radii": [0.035, 0.16, 0.12]}]}},
        {"uid": "post", "part": "prims", "orient": "native", "mount": {"bind": ["r0", "r1", 0.5], "theta": -28}, "params": {"shapes": [
            {"type": "cone", "a": [0, 0, 0], "b": [0, -0.3, 0], "r": [0.065, 0.065]}]}},
        {"uid": "ear", "part": "prims", "orient": "native", "mount": {"bind": ["r0", "r1", 0.9], "theta": 30}, "params": {
            "chain": [[0, 0, 0], [0.06, -0.08, 0], [0.08, -0.18, 0], [0.09, -0.28, 0]], "dynamics": {"freq": 2, "damping": 0.2, "maxDeg": 60, "stiffen": 0},
            "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.08, -0.18, 0], "r": [0.02, 0.025]}, {"type": "cone", "a": [0.08, -0.18, 0], "b": [0.09, -0.28, 0], "r": [0.025, 0.02]}]}}]);
    // The ear's explicitly requested secondary dynamics has a 60-degree
    // angular deviation allowance. Its three actual spans can swing;
    // the terminal remains at its rigid bind offset, and no span stretches.
    for name in ["ear","ear_1","ear_2"] {
        common::intent(&mut r,name,common::swing([0.,-1.,0.],[0.,0.,1.],60.,[-60.,60.]));
    }
    r["loose"] = json!({"flap": {"frame": {"station": "r0"}, "mask": {"intersect": [{"region": "flap"}, {"sphere": [0, -0.35, 0.5]}]}, "radius": 0.06, "falloff": 0.18, "freq": 1.5, "damping": 0.1}});
    r
}

/// How far each moving vertex is under the skin of the other parts, at most.
fn deepest(r: &Value, part: &str) -> f64 {

    let recipe = Recipe::from_value(r.clone()).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let clip = gb_motion::build_clips(&asset, &recipe, None).unwrap().remove(0);
    let own = asset.regions.iter().position(|r| r == part).unwrap() as u32;
    let mut most = 0.0f64;
    for f in 0..=60 {
        let t = clip.duration * 0.4 * f as f64 / 60.0;
        let (p, n) = gb_motion::posed_skin(&asset, Some(&clip), t);
        let at = |a: &[f32], v: usize| [a[3 * v] as f64, a[3 * v + 1] as f64, a[3 * v + 2] as f64];
        let (mine, others): (Vec<usize>, Vec<usize>) = (0..p.len() / 3).partition(|&v| asset.region[v] == own);
        // The free end, away from where the part grows out of the body.
        let low = mine.iter().map(|&v| asset.positions[3 * v + 1]).fold(f32::INFINITY, f32::min);
        for &v in mine.iter().filter(|&&v| asset.positions[3 * v + 1] < low + 0.1).step_by(3) {
            let q = at(&p, v);
            let near = others.iter().copied().min_by(|&a, &b| len(sub(at(&p, a), q)).total_cmp(&len(sub(at(&p, b), q)))).unwrap();
            most = most.max(dot(at(&n, near), sub(at(&p, near), q)));
        }
    }
    most
}

#[test]
fn swinging_skin_stops_at_the_body() {
    let r = beside();
    for part in ["flap", "ear"] {
        let d = deepest(&r, part);
        assert!(d < 2.0 * VOXEL, "{part} goes {d} deep");
    }
    let b = build(r.clone()).unwrap();
    assert!(b.report["loose"]["flap"]["pushedOut"].as_f64().unwrap() > 0.0, "{}", b.report["loose"]);
}

#[test]
fn an_area_is_one_patch_of_skin() {
    // The post stands inside the fade, then inside the mask itself.
    for (radius, falloff) in [(0.06, 0.18), (0.13, 0.08)] {
        let mut r = beside();
        r["loose"]["flap"]["mask"] = json!({"sphere": [0, -0.35, 0.5]});
        r["loose"]["flap"]["radius"] = json!(radius);
        r["loose"]["flap"]["falloff"] = json!(falloff);
        let asset = gb_rig::assemble(&Recipe::from_value(r).unwrap(), &Default::default()).unwrap();
        let took = &asset.report["loose"][0]["regions"];
        assert!(took["flap"].as_u64().unwrap() > 100 && took["post"].as_u64().unwrap_or(0) < 10, "{radius}: {took}");
    }
    // Skin that is one with the area can still be kept firm.
    let mut r = beside();
    r["loose"]["flap"]["protect"] = json!([{"region": "body"}]);
    let asset = gb_rig::assemble(&Recipe::from_value(r).unwrap(), &Default::default()).unwrap();
    let took = &asset.report["loose"][0]["regions"];
    assert!(took["flap"].as_u64().unwrap() > 100 && took["body"].as_u64().unwrap_or(0) < 10, "{took}");
}

#[test]
fn stiff_pieces_ride_whole_on_the_skin_under_them() {
    let mut r = recipe(json!({}), stop(), stop_intent());
    r["parts"] = json!([
        {"uid": "scute", "part": "prims", "orient": "surface", "mirror": false, "mount": {"bind": ["r0", "r1", 0.5], "theta": -90}, "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]}},
        {"uid": "spare", "part": "prims", "orient": "surface", "mirror": false, "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]}}]);
    let recipe = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let bone = asset.bone_index["loose_belly"];
    let on = |part: &str| -> Vec<f32> {
        let own = asset.regions.iter().position(|r| r == part).unwrap() as u32;
        (0..asset.vertex_count()).filter(|&v| asset.region[v] == own).map(|v| (0..4).filter(|k| asset.skin_index[4 * v + k] as usize == bone).map(|k| asset.skin_weight[4 * v + k]).sum()).collect()
    };
    let (under, over) = (on("scute"), on("spare"));
    assert!(under.len() > 7 && under.iter().all(|w| (w - under[0]).abs() < 1e-6 && *w > 0.4), "{under:?}");
    assert!(over.iter().all(|w| *w == 0.0), "{over:?}");
}

#[test]
fn an_ear_swings_and_settles_in_a_clip_that_plays_once() {
    let b = build(beside()).unwrap();
    let tip = |t: f64| {
        let find = |n: &str| b.glb.joint_transforms(Some("act"), t).unwrap().into_iter().find(|j| j.name == n).unwrap().position;
        sub(find("ear_end"), find("ear_1"))
    };
    let rest = tip(0.0);
    let off: Vec<f64> = (0..200).map(|i| len(sub(tip(i as f64 / 100.0), rest)) / len(rest)).collect();
    assert!(off[..60].iter().copied().fold(0.0, f64::max) > 0.1 && off[60..90].iter().copied().fold(0.0, f64::max) > 0.02, "{off:?}");
    assert!(len(sub(tip(3.95), rest)) < 0.02 * len(rest), "{:?}", tip(3.95));
    let ear = |b: &Built| b.report["secondary"].as_array().unwrap().iter().find(|c| c["chain"] == "ear").unwrap().clone();
    assert!(ear(&b).get("stillMovingDeg").is_none(), "{}", ear(&b));
    let mut cut = beside();
    cut["motion"]["clips"]["act"]["length"] = json!(0.6);
    cut["motion"]["clips"]["act"]["tracks"]["bone:pelvis.translation"][5][0] = json!(0.6);
    assert!(ear(&build(cut).unwrap())["stillMovingDeg"].as_f64().unwrap() > 5.0);
}

#[test]
fn a_pair_mirrors_and_an_area_that_cannot_work_is_refused() {
    let pair = json!({"pair": true, "mask": {"sphere": [0.12, 0, 0.5]}});
    let up = json!({"length": 1, "loop": true, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.5, 0, 0.15, 0], [1, 0, 0, 0]]}});
    let b = build(recipe(pair, up, json!({"translation":[[0,0],[0,0.15],[0,0]]}))).unwrap();
    let m = b.moved(0, 0.5);
    let side = |s: f64| m.iter().filter(|(p, _)| p[0] * s > 0.0).map(|(_, d)| d[1].abs()).fold(0.0, f64::max);
    assert!(side(1.0) > 0.01 && (side(1.0) - side(-1.0)).abs() < 0.002, "{} {}", side(1.0), side(-1.0));
    for (area, says) in [
        (json!({"max": 0.15}), "would fold the skin"),
        (json!({"mask": {"sphere": [0, -2.0, 0]}}), "misses the skin"),
        (json!({"frame": null, "mask": {"sphere": [0, 0, 0]}}), "frame"),
        (json!({"wobble": 1}), "wobble"),
    ] {
        let e = format!("{:#}", build(recipe(area, stop(), stop_intent())).err().unwrap());
        assert!(e.contains(says), "{says}: {e}");
    }
}

#[test]
fn an_area_follows_its_bone_to_a_new_name() {
    let mut r = json!({"loose": {"belly": {"host": "spine1", "mask": {"intersect": [{"bone": "spine1"}, {"sphere": [0, 0, 0]}]}}}});
    let map = [("spine1".to_string(), "loin".to_string())].into_iter().collect();
    let changed = gb_tools::topology::remap_references(&mut r, &map, false).unwrap();
    assert_eq!((&r["loose"]["belly"]["host"], &r["loose"]["belly"]["mask"]["intersect"][0]["bone"]), (&json!("loin"), &json!("loin")));
    assert!(changed.contains(&"/loose/belly/host".to_string()), "{changed:?}");
}

#[test]
fn a_stiff_piece_off_the_skin_or_on_another_part_stays_out() {
    let plate = |uid: &str| json!({"uid": uid, "part": "prims", "orient": "surface", "mirror": false, "mount": {"bind": ["r0", "r1", 0.5], "theta": -90}, "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]}});
    let mut r = recipe(json!({}), stop(), stop_intent());
    let mut afar = plate("afar");
    afar["inset"] = json!(-0.12);
    // A lid carried by a rod that has its own bone, and lying against the belly.
    let rod = json!({"uid": "rod", "part": "prims", "orient": "native", "mirror": false, "mount": {"bind": ["r0", "r1", 0.8], "theta": -60}, "params": {"joint": true, "shapes": [
        {"type": "cone", "a": [0, 0, 0], "b": [0, -0.1, 0], "r": [0.03, 0.03]}, {"type": "cone", "a": [0, -0.1, 0], "b": [0, -0.08, -0.3], "r": [0.03, 0.03]}]}});
    let lid = json!({"uid": "lid", "part": "prims", "mirror": false, "orient": "native", "on": "rod", "params": {"offset": [-0.075, -0.02, -0.28], "shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]}});
    r["parts"] = json!([plate("scute"), afar, rod, lid]);
    let weights = |r: Value| {
        let asset = gb_rig::assemble(&Recipe::from_value(r).unwrap(), &Default::default()).unwrap();
        move |part: &str| -> Vec<Vec<(String, u32)>> {
            let own = asset.regions.iter().position(|r| r == part).unwrap_or_else(|| panic!("no {part} in {:?}", asset.regions)) as u32;
            (0..asset.vertex_count()).filter(|&v| asset.region[v] == own).map(|v| (0..4).filter(|k| asset.skin_weight[4 * v + k] > 0.0)
                .map(|k| (asset.bones[asset.skin_index[4 * v + k] as usize].name.clone(), asset.skin_weight[4 * v + k].to_bits())).collect()).collect()
        }
    };
    let mut plain = r.clone();
    plain.as_object_mut().unwrap().remove("loose");
    let (with, without) = (weights(r), weights(plain));
    for part in ["afar", "lid"] { assert_eq!(with(part), without(part), "{part}"); }
    assert_ne!(with("scute"), without("scute"));
}

#[test]
fn a_grip_on_loose_skin_stays_firm_and_the_skin_swings_either_side() {
    let shake: Vec<Value> = (0..=16).map(|i| json!([i as f64 / 4.0, if i % 2 == 1 { 0.12 } else { 0.0 }, 0, 0])).collect();
    let mut r = recipe(json!({}), json!({"length": 4, "tracks": {"bone:pelvis.translation": shake},
        "ops": [{"id": "press", "op": "hold", "limb": "arm_L", "to": "bone:loose_belly", "start": 1.5, "end": 2.5, "ramp": 0.1}]}), json!({"translation":[[0,0.12],[0,0],[0,0]]}));
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
        "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02],
        "articulation":{
            "first":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "each":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "last":{"type":"fixed"},
            "joints":[{"axis":norm(cross([0.12,-0.2,0.05],[0.02,-0.05,0.24])),"bend":[5,150]},null]
        }}]);
    let b = build(r).unwrap();
    let hold = &b.report["holds"][0];
    let by = hold["by"].as_str().unwrap();
    let at = |t: f64| {
        let j = b.glb.joint_transforms(Some("act"), t).unwrap();
        let (hand, skin) = (j.iter().find(|j| j.name == by).unwrap(), j.iter().find(|j| j.name == "loose_belly").unwrap());
        let d = sub(hand.position, skin.position);
        skin.basis.map(|a| dot(d, a) / b.scale)
    };
    let off = (0..=100).map(|i| len(sub(at(1.6 + 0.8 * i as f64 / 100.0), at(2.0)))).fold(0.0, f64::max);
    let row = &b.report["loose"]["belly"];
    assert!(hold["reached"] == true && (off - hold["maxError"].as_f64().unwrap()).abs() < 0.002 && off < 0.003, "{off} {hold}");
    assert!(row["moves"].as_f64().unwrap() > 0.02 && row["held"].as_array().unwrap().len() == 1, "{row}");
    assert!(len(b.furthest(0, 2.0)) < 1e-5 && [1.1, 1.2, 3.2, 3.3].iter().any(|t| len(b.furthest(0, *t)) > 0.02));
}

#[test]
fn a_shape_that_swells_a_neighbour_pushes_loose_skin_too() {
    let mut r = beside();
    r["shapes"] = json!({"swell": {"ops": [{"op": "inflate", "mask": {"region": "post"}, "falloff": 0.02, "strength": 0.04}]}});
    let thin = deepest(&r, "flap");
    r["motion"]["clips"]["act"]["tracks"]["shape:swell"] = json!([[0, 1], [4, 1]]);
    let swollen = deepest(&r, "flap");
    // Left out of the contact, the swelling cuts 0.063 deep.
    assert!(thin < 1.5 * VOXEL && swollen < 2.2 * VOXEL, "{thin} {swollen}");
}

#[test]
fn skin_left_inside_the_body_is_reported() {
    let mut r = beside();
    r["parts"][1]["mount"] = json!({"bind": ["r0", "r1", 0.9], "theta": 15});
    let ear = |r: &Value| build(r.clone()).unwrap().report["secondary"].as_array().unwrap().iter().find(|c| c["chain"] == "ear").unwrap().clone();
    let row = ear(&r);
    let (by, seen) = (row["stillInside"]["by"].as_f64().unwrap(), deepest(&r, "ear"));
    // The actual bounded authored shake now leaves a substantial
    // collision, not the magnitude of the old unconstrained pose. Keep
    // the independent agreement check here and prove the >.1 severity
    // with a known-angle constructed obstruction in the next test.
    assert!(by > 2.0*VOXEL && (seen - by) < 2.0 * VOXEL && seen > by, "{row} {seen}");
}

/// An independently known severe residual. Start with a shaft clear of
/// a separate clay sphere; a 45-degree turn puts the free end inside.
/// Run exactly the secondary residual measurement with these poses,
/// and compare it to the exported surfaces rather than an inferred pose.
#[test]
fn a_known_angle_secondary_residual_reports_more_than_a_tenth() {
    let mut r=gb_tools::ops::new_recipe("known-obstruction","blank").unwrap();
    r["clay"]["voxel"]=json!(VOXEL);
    let mount=json!({"bind":["r0","r1",0.5],"theta":0});
    let endpoint=0.5f64.sqrt();
    r["parts"]=json!([
        {"uid":"ear","part":"prims","surface":"separate","orient":"native","mount":mount,
            "params":{"chain":[[0,0,0],[1,0,0]],"shapes":[{"type":"cone","a":[0,0,0],"b":[1,0,0],"r":[0.03,0.03]}]}},
        {"uid":"post","part":"prims","surface":"separate","orient":"native","mount":mount,
            "params":{"shapes":[{"type":"ellipsoid","center":[endpoint,-endpoint,0],"radii":[0.25,0.25,0.25]}]}}
    ]);
    common::intent(&mut r,"ear",json!({"type":"hinge","axis":[0,0,1],"min":-45,"max":0}));
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":1,"ground":false,
        "tracks":{"bone:ear.rotation":[[0,0,0,0],[1,0,0,-45]]}}}});
    let recipe=Recipe::from_value(r).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let clip=gb_motion::build_clips(&asset,&recipe,None).unwrap().remove(0);
    let poser=gb_motion::Poser::new(&asset);
    let mut a=poser.clone();let mut b=poser.clone();let mut sizes=vec![[1.;3];poser.len()];
    clip.sample(0.,&mut a.q,&mut a.t,&mut sizes);
    clip.sample(1.,&mut b.q,&mut b.t,&mut sizes);
    let ear=asset.bone_index["ear"];
    let chain=gb_motion::dynamics::Chain{name:"ear".into(),bones:vec![ear],ends:vec![[1.,0.,0.]],
        params:gb_motion::dynamics::DynParams::appendage(),contacts:vec![]}.asked_for(&asset);
    let residual=gb_motion::dynamics::still_inside(&chain,&poser,&[a.t.clone(),b.t.clone()],&[a.q.clone(),a.q.clone()],&[a.q,b.q]);
    let row=gb_motion::dynamics::Swing{chain:"ear".into(),peak:45.,inside:residual}.row(1.);
    let by=row["stillInside"]["by"].as_f64().unwrap_or(0.);
    let out=gb_tools::build_asset(&recipe,&gb_tools::BuildOptions{texture:64,ao_rays:4,dense:true,..Default::default()}).unwrap();
    let g=GlbAsset::load(&out.glb).unwrap();
    let doc=&g.glb.json;let unit=doc["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let regions=doc["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap();
    let mesh=doc["nodes"][g.mesh_nodes()[0].0]["mesh"].as_u64().unwrap() as usize;
    let vertices=|name:&str,t:f64| {
        let id=regions.iter().position(|v|v==name).unwrap() as f64;
        let scene=g.scene(0,Some("act"),t,false).unwrap();
        scene.meshes.iter().zip(doc["meshes"][mesh]["primitives"].as_array().unwrap()).flat_map(|(m,p)|{
            let ids=g.glb.read(p["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
            m.positions.chunks_exact(3).zip(ids).filter(|(_,r)|*r==id).map(|(p,_)|[0,1,2].map(|k|p[k] as f64/unit)).collect::<Vec<_>>()
        }).collect::<Vec<_>>()
    };
    let sphere=vertices("post",1.);
    assert!(!sphere.is_empty());
    let lo=[0,1,2].map(|k|sphere.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min));
    let hi=[0,1,2].map(|k|sphere.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max));
    let center=scale(add(lo,hi),0.5);
    let radius=(0..3).map(|k|0.5*(hi[k]-lo[k])).sum::<f64>()/3.;
    assert!((radius-0.25).abs()<VOXEL,"{radius}");
    let depth=|t|vertices("ear",t).iter().map(|p|radius-len(sub(*p,center))).fold(f64::NEG_INFINITY,f64::max);
    let (before,seen)=(depth(0.),depth(1.));
    println!("known secondary residual {row}, before {before}, actual {seen}");
    assert!(before<0. && by>0.1 && seen>0.1 && (seen-by).abs()<2.*VOXEL,"{row}, actual {seen}");
}

#[test]
fn a_copy_with_crowded_keys_swings_like_its_source() {
    let mut r = recipe(json!({}), stop(), stop_intent());
    r["motion"]["clips"]["same"] = json!({"copy": "act", "timing": [[0, 0], [0.5011, 0.5011], [0.5043, 0.5043], [0.5102, 0.5102], [4, 4]]});
    r["motion"]["include"] = json!(["act", "same"]);
    let b = build(r).unwrap();
    let at = |c: &str, t: f64| b.glb.joint_positions(Some(c), t).unwrap().into_iter().find(|j| j.0.starts_with("loose_")).unwrap().1;
    let mut most = 0f64;
    for i in 0..=120 {
        let t = i as f64 / 30.0;
        most = most.max(len(sub(at("act", t), at("same", t))));
    }
    // The swing overshoots by about 0.15. Other steps through a sudden stop shift it by a few thousandths.
    assert!(most < 0.012, "{most}");
}

#[test]
fn a_grip_on_the_skin_itself_steadies_a_loose_area_under_it() {
    let shake: Vec<Value> = (0..=16).map(|i| json!([i as f64 / 4.0, if i % 2 == 1 { 0.12 } else { 0.0 }, 0, 0])).collect();
    let mut r = recipe(json!({}), json!({"length": 4, "tracks": {"bone:pelvis.translation": shake},
        "ops": [{"id": "press", "op": "hold", "limb": "arm_L", "to": "skin:body", "at": [0.08, 0.13, 0.05], "start": 1.5, "end": 2.5, "ramp": 0.1}]}), json!({"translation":[[0,0.12],[0,0],[0,0]]}));
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
        "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02],
        "articulation":{
            "first":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "each":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "last":{"type":"fixed"},
            "joints":[{"axis":norm(cross([0.12,-0.2,0.05],[0.02,-0.05,0.24])),"bend":[5,150]},null]
        }}]);
    let b = build(r).unwrap();
    let hold = &b.report["holds"][0];
    assert!(hold["reached"] == true && hold["rides"].as_array().unwrap().iter().any(|n| n == "loose_belly"), "{hold}");
    assert_eq!(b.report["loose"]["belly"]["held"].as_array().unwrap().len(), 1);
    assert!(len(b.furthest(0, 2.0)) < 1e-5 && [1.1, 1.2, 3.2, 3.3].iter().any(|t| len(b.furthest(0, *t)) > 0.02));
}

/// A long trunk with soft skin along its underside. Only the front third is
/// jolted: it drops 5 cm and stops, while the hips stay still.
fn long(area: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("long", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.025);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "z": -0.8 + 0.4 * i as f64, "w": 0.2, "h": 0.2})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    // Only the front third is explicitly jolted by 0.05 in Y. The native
    // linked skin propagates the force without giving other host joints
    // a displacement range.
    common::intent(&mut r,"chest",json!({"translation":[[0,0],[0,0.05],[0,0]]}));
    let mut belly = json!({"along": ["pelvis", "waist", "ribs", "chest"], "links": 5, "mask": {"capsule": [[0, 0.2, -0.8], [0, 0.2, 0.4]]}, "radius": 0.08, "falloff": 0.18, "freq": 1.5, "damping": 0.12, "max": 0.08});
    for (k, v) in area.as_object().unwrap() { if v.is_null() { belly.as_object_mut().unwrap().shift_remove(k); } else { belly[k] = v.clone(); } }
    r["loose"] = json!({"belly": belly});
    r["motion"] = json!({"include": ["act"], "clips": {"act": {"length": 4, "loop": false, "tracks": {"bone:chest.translation": [[0, 0, 0.05, 0], [0.5, 0, 0.05, 0], [0.6, 0, 0, 0], [4, 0, 0, 0]]}}}});
    r
}

#[test]
fn a_jolt_travels_along_linked_skin_and_dies_away_at_every_detail_level() {
    let b = build(long(json!({}))).unwrap();
    let slow = build(long(json!({"speed": 0.01}))).unwrap();
    // The first time the underside there passes a fifth of its furthest.
    let far = |b: &Built, lod: usize, z: f64, t: f64| b.moved(lod, t).iter().filter(|(p, _)| p[1] < 0.3 && (p[2] - z).abs() < 0.12).map(|(_, d)| len(*d)).fold(0.0, f64::max);
    for lod in 0..3 {
        let at = |z: f64| { let row: Vec<f64> = (0..60).map(|i| far(&b, lod, z, 0.5 + i as f64 / 30.0)).collect(); let most = row.iter().copied().fold(0.0, f64::max); (most, row.iter().position(|x| *x > 0.2 * most).unwrap()) };
        let (front, middle, rear) = (at(0.4), at(-0.2), at(-0.8));
        assert!(front.1 < middle.1 && middle.1 < rear.1, "lod {lod}: {front:?} {middle:?} {rear:?}");
        assert!(rear.0 > 0.1 * front.0 && front.0 > rear.0, "lod {lod}: {front:?} {rear:?}");
        assert!(far(&b, lod, 0.4, 3.9) < 0.2 * front.0, "lod {lod}: it dies away");
        // Unlinked, nothing reaches the hips.
        let left = (0..60).map(|i| far(&slow, lod, -0.8, 0.5 + i as f64 / 30.0)).fold(0.0, f64::max);
        assert!(left < 0.1 * rear.0, "lod {lod}: {left} {rear:?}");
    }
    assert!(b.report["loose"].as_object().unwrap().keys().eq(["belly_1", "belly_2", "belly_3", "belly_4", "belly_5"]), "{}", b.report["loose"]);
}

#[test]
fn a_mistake_in_a_linked_area_is_named() {
    use gb_core::diagnostic::Diagnostic;
    let numbers=|s:&str|s.split_whitespace().filter_map(|x|x.trim_end_matches([';',',',':']).parse::<f64>().ok()).collect::<Vec<_>>();
    for (area,code,path) in [
        (json!({"along":["pelvis"]}),"loose.invalidAlong","/loose/belly/along"),
        (json!({"along":["pelvis","tail"]}),"loose.unknownAlongBone","/loose/belly/along/1"),
        (json!({"host":"pelvis"}),"recipe.invalidField","/loose/belly/host"),
        (json!({"links":12,"max":0.1}),"loose.linkMotionLimit","/loose/belly/max"),
        (json!({"along":Value::Null,"frame":{"station":"r0"}}),"recipe.invalidField","/loose/belly/links"),
        (json!({"mask":{"sphere":[0,0.2,-0.8]}}),"loose.missesSkin","/loose/belly/mask"),
    ] {
        let e=build(long(area.clone())).err().expect("it built");
        let d=e.downcast_ref::<Diagnostic>().unwrap_or_else(||panic!("expected typed refusal for {area}: {e:#}"));
        assert_eq!((d.code,d.path.as_str()),(code,path),"{area}: {d}");
        match code {
            "loose.invalidAlong"=>assert_eq!(numbers(&d.message),[1.,2.],"{d}"),
            "loose.unknownAlongBone"=>assert!(d.message.contains("tail"),"{d}"),
            "loose.linkMotionLimit"=>{
                let v=numbers(&d.message);let limit=numbers(&d.fix);
                assert_eq!(v.len(),2,"{d}");
                assert_eq!(v[0],0.1);
                assert!((v[1]-1.2/11.).abs()<0.00006,"{d}");
                assert_eq!(limit.len(),1,"{d}");
                assert!((limit[0]-0.6*v[1]).abs()<0.0006 && v[0]>limit[0],"{d}");
            },
            "loose.missesSkin"=>{
                assert!(d.id.starts_with("belly_"),"{d}");
                assert!(d.fix.contains(d.id.as_str()),"{d}");
                assert_eq!(numbers(&d.fix),[0.],"{d}");
            },
            _ if path.ends_with("/host")=>assert!(d.message.contains("pelvis") && d.message.contains("along"),"{d}"),
            _=>assert!(d.message.contains("links")&&d.message.contains("along"),"{d}"),
        }
    }
}

/// Stiff links over a long clip take too many steps to work out. That is said
/// before any of them are run.
#[test]
fn links_too_fast_to_work_out_are_refused_at_once() {
    let start = std::time::Instant::now();
    let e = { let mut r = long(json!({"speed":1000,"links":12,"max":0.05}));r["motion"]["clips"]["act"]["length"]=json!(30);build(r) }.err().expect("it built");
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed linked work budget refusal");
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.looseBudget","/loose/belly","belly"));
    let value=|field:&str|d.message.split_once(field).unwrap().1.split([';',' ']).next().unwrap().parse::<f64>().unwrap();
    assert_eq!(value("limit "),10_000_000.);
    assert!(value("estimated steps ")>10_000_000.,"{d}");
    assert_eq!((value("speed "),value("links "),value("duration ")),(1000.,12.,30.));
    assert!(d.message.contains("clip act"),"{d}");
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
    // A brisk one is fine.
    build(long(json!({"speed": 20, "links": 12, "max": 0.05}))).unwrap();
}

/// The front patch is gripped through the jolt. Skin held still has nothing to
/// pass on, and once let go it starts from rest.
#[test]
fn a_held_patch_does_not_drive_its_neighbours() {
    let with = |hold: bool| {
        let mut r = long(json!({}));
        r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r3", "r4", 0.5], "theta": 0},
            "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.2], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02],
        "articulation":{
            "first":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "each":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-90.,90.]),
            "last":{"type":"fixed"},
            "joints":[{"axis":norm(cross([0.12,-0.2,0.05],[0.02,-0.05,0.2])),"bend":[5,150]},null]
        }}]);
        if hold { r["motion"]["clips"]["act"]["ops"] = json!([{"id": "press", "op": "hold", "limb": "arm_L", "to": "bone:loose_belly_5", "start": 0.3, "end": 2.5, "ramp": 0.1}]); }
        build(r).unwrap()
    };
    let (free, held) = (with(false), with(true));
    assert_eq!(held.report["loose"]["belly_5"]["held"].as_array().unwrap().len(), 1, "{}", held.report["loose"]);
    let most = |b: &Built, bone: &str, from: f64, to: f64| {
        let i = b.glb.joint_transforms(Some("act"), 0.0).unwrap().iter().position(|j| j.name == bone).unwrap();
        // Beside where it hangs from, so the drop itself doesn't count.
        let host = if bone.ends_with('5') || bone.ends_with('4') { "chest" } else { "ribs" };
        let h = b.glb.joint_transforms(Some("act"), 0.0).unwrap().iter().position(|j| j.name == host).unwrap();
        let at = |t: f64| { let j = b.glb.joint_transforms(Some("act"), t).unwrap(); scale(sub(j[i].position, j[h].position), 1.0 / b.scale) };
        let rest = at(0.0);
        (0..=40).map(|k| len(sub(at(from + (to - from) * k as f64 / 40.0), rest))).fold(0.0, f64::max)
    };
    let (a, b) = (most(&free, "loose_belly_5", 0.6, 2.4), most(&held, "loose_belly_5", 0.6, 2.4));
    assert!(a > 0.02 && b < 0.001, "{a} {b}");
    // Two patches along, only the held one could have sent it.
    let (a, b) = (most(&free, "loose_belly_3", 0.6, 2.4), most(&held, "loose_belly_3", 0.6, 2.4));
    assert!(a > 0.01 && b < 0.1 * a, "{a} {b}");
    let (a, b) = (most(&free, "loose_belly_5", 2.7, 3.9), most(&held, "loose_belly_5", 2.7, 3.9));
    assert!(b < 0.5 * a, "let go, it starts from rest: {a} {b}");
}
