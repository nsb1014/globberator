//! `cages`: reshape a region of the finished build, with all that is on it.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::{assemble, Asset};
use serde_json::{json, Value};

/// A trunk with a jointed ball and a plate near its front, a horn each side and two legs.
fn recipe(cages: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("caged", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let bind = |t: f64| json!(["r0", "r1", t]);
    r["parts"] = json!([
        {"uid": "eye", "part": "prims", "orient": "surface", "mirror": true, "mount": {"bind": bind(0.85), "theta": 40}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.02, 0], "radii": [0.04, 0.04, 0.04]}]}},
        {"uid": "scale", "part": "prims", "orient": "surface", "surface": "separate", "mount": {"bind": bind(0.75), "theta": 90}, "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08, "thickness": 0.005}]}}]);
    r["limbs"] = json!([{"uid": "leg", "generator": "chain", "role": "leg", "mirror": true, "mount": {"bind": bind(0.3), "theta": -40},
        "segments": [[0.03, -0.15, 0.03], [0, -0.15, -0.03]], "radii": [0.05, 0.04, 0.035]}]);
    if !cages.is_null() { r["cages"] = cages; }
    r["motion"] = json!({"include": []});
    r
}

fn built(r: Value) -> anyhow::Result<Asset> { assemble(&Recipe::from_value(r)?, &Default::default()) }
fn at(a: &Asset, i: usize) -> V3 { [a.positions[3 * i] as f64, a.positions[3 * i + 1] as f64, a.positions[3 * i + 2] as f64] }
/// The front end pushed out by 0.15 and made narrower.
fn snout() -> Value { json!({"snout": {"box": [[-0.3, 0.2, 0.2], [0.3, 0.8, 0.6]], "points": [{"z": 1, "by": [0, 0, 0.15], "scale": [0.6, 0.8, 1]}], "falloff": 0.3}}) }

#[test]
fn all_that_is_in_a_cage_moves_with_it_and_nothing_else_does() {
    let (plain, a) = (built(recipe(Value::Null)).unwrap(), built(recipe(snout())).unwrap());
    assert_eq!((plain.indices == a.indices, plain.skin_weight == a.skin_weight, plain.skin_index == a.skin_index), (true, true, true));
    // At the far face of the box the move is as written.
    let far = |a: &Asset| (0..a.vertex_count()).map(|i| at(a, i)[2]).fold(0.0, f64::max);
    assert!((far(&a) - far(&plain) - 0.15).abs() < 0.02, "{} {}", far(&plain), far(&a));
    let mut still = 0;
    for i in 0..plain.vertex_count() {
        let (p, q) = (at(&plain, i), at(&a, i));
        if p[2] < -0.11 { still += 1; assert!(len(sub(p, q)) < 1e-6, "{p:?} {q:?}"); }
    }
    assert!(still > 100);
    // The eye's joint stays in the middle of its ball, and the plate on the skin.
    for name in ["eye_L", "eye_R"] {
        let middle = |a: &Asset| {
            let r = a.regions.iter().position(|r| r == name).unwrap() as u32;
            let v: Vec<V3> = (0..a.vertex_count()).filter(|&i| a.region[i] == r).map(|i| at(a, i)).collect();
            sub(scale(v.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / v.len() as f64), a.bone(name).unwrap().rest)
        };
        let went = len(sub(a.bone(name).unwrap().rest, plain.bone(name).unwrap().rest));
        assert!(went > 0.05 && len(sub(middle(&a), middle(&plain))) < 0.015, "{went} {:?} {:?}", middle(&a), middle(&plain));
    }
    let row = &a.report["cages"][0];
    assert!(row["joints"].as_array().unwrap().iter().any(|j| j["joint"] == "eye_L") && row["vertices"].as_u64().unwrap() > 100, "{row}");
}

/// The skin runs on smoothly through the faces of the box.
#[test]
fn the_edge_of_a_cage_leaves_no_crease() {
    let cage = json!({"c": {"box": [[-0.3, 0.2, -0.1], [0.3, 0.8, 0.6]], "points": [{"z": 1, "scale": [1.6, 1.6, 1]}], "falloff": 0.2}});
    let (plain, a) = (built(recipe(Value::Null)).unwrap(), built(recipe(cage)).unwrap());
    // How far a normal turned, near the back face and in the middle of the slope.
    let turned = |lo: f64, hi: f64| (0..a.vertex_count()).filter(|&i| { let p = at(&plain, i); p[2] > lo && p[2] < hi && p[1] > plain.bounds().1[1] - 0.12 && p[0].abs() < 0.05 })
        .map(|i| { let n = |a: &Asset| [0, 1, 2].map(|k| a.normals[3 * i + k] as f64); dot(n(&plain), n(&a)).clamp(-1.0, 1.0).acos().to_degrees() }).fold(0.0, f64::max);
    let (edge, slope) = (turned(-0.12, -0.08), turned(0.15, 0.3));
    assert!(edge < 2.0 && slope > 5.0, "{edge} {slope}");
}

#[test]
fn a_pair_is_mirrored_and_two_cages_add_up() {
    let one = json!({"box": [[0.02, 0.3, 0.3], [0.3, 0.8, 0.5]], "grid": [2, 2, 3], "points": [{"x": -1, "z": 1, "by": [0.05, 0.02, 0]}], "falloff": 0.12});
    let mut pair = one.clone();
    pair["pair"] = json!(true);
    let mut other = one.clone();
    other["box"] = json!([[-0.3, 0.3, 0.3], [-0.02, 0.8, 0.5]]);
    other["points"] = json!([{"x": 0, "z": 1, "by": [-0.05, 0.02, 0]}]);
    let (a, b) = (built(recipe(json!({"cheek": pair}))).unwrap(), built(recipe(json!({"l": one, "r": other}))).unwrap());
    let worst = (0..a.vertex_count()).map(|i| len(sub(at(&a, i), at(&b, i)))).fold(0.0, f64::max);
    assert!(worst < 1e-6, "{worst}");
    let (l, r) = (a.bone("eye_L").unwrap().rest, a.bone("eye_R").unwrap().rest);
    let off = len(sub(l, [-r[0], r[1], r[2]]));
    assert!(off < 1e-3, "{off}");
}

#[test]
fn feet_stay_on_the_ground_when_a_cage_changes_the_legs() {
    let mut r = bodies::walker("tall");
    r["motion"]["include"] = json!(["idle", "walk"]);
    let before = built(r.clone()).unwrap();
    // Everything under the belly gets longer, and the feet broader.
    r["cages"] = json!({"tall": {"box": [[-0.5, 0, -1.1], [0.5, 0.45, 0.8]], "points": [{"y": 0, "by": [0, -0.12, 0], "scale": [1.1, 1, 1]}], "falloff": 0.3}});
    let a = built(r.clone()).unwrap();
    assert!((a.bounds().1[1] - before.bounds().1[1] - 0.12).abs() < 0.01);
    let low = (0..a.vertex_count()).map(|i| at(&a, i)[1]).fold(f64::INFINITY, f64::min);
    assert!(low.abs() < 1e-6);
    let sole = a.contacts.iter().find(|c| c.0 == "fore_L.sole").unwrap_or_else(|| panic!("{:?} {}", a.contacts, a.report["fittedContacts"])).1;
    assert!(sole[1].abs() < 0.002, "{sole:?}");
    let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0);
    let names = ["idle", "walk"].map(String::from);
    let glb=gb_render::GlbAsset::load(&b.glb).unwrap();
    let joint=gb_tools::behavior::declared_joint_motion(&glb,None,Some(&names));
    assert_eq!(joint["blocking"],false,"{joint}");
    let (lo,hi)=glb.scene(0,None,0.,false).unwrap().bounds();
    let h=(hi[1]-lo[1]).max(0.5*(hi[0]-lo[0]).max(hi[2]-lo[2])).max(1e-6);
    let doc=&glb.glb.json;
    let nodes=doc["nodes"].as_array().unwrap();
    let mut carried=std::collections::HashSet::new();
    let mut todo:Vec<usize>=nodes.iter().position(|n|n["name"]=="root").into_iter().collect();
    while let Some(i)=todo.pop() {
        if carried.insert(i) {todo.extend(nodes[i]["children"].as_array().into_iter().flatten().filter_map(|c|c.as_u64()).map(|x|x as usize));}
    }
    for n in &names {
        let anim=doc["animations"].as_array().unwrap().iter().find(|a|a["name"].as_str()==Some(n.as_str())).unwrap();
        glb.glb.playback_clip(anim).unwrap();
        let floor=gb_tools::floor_measurements::measure(&glb,Some(n)).unwrap();
        for row in floor["clips"].as_array().unwrap().iter().filter(|r|r["grounded"]==true) {
            assert!(row["thirdDepthM"].as_f64().unwrap()<=0.003,"{row}");
        }
        let supports=gb_tools::support_measurements::measure(&glb,None,Some(n)).unwrap();
        for row in supports["clips"][n.as_str()].as_object().into_iter().flat_map(|r|r.values()) {
            for k in ["slide","sink"] { if let Some(v)=row[k].as_f64() {assert!(v<=0.01*h,"{row}");} }
        }
        // These authored loop endpoints are deliberately compared as native
        // local/world pose facts, removing only the root's carried travel.
        if glb.animation_loops(n)==Some(false){continue;}
        let d=glb.animation_duration(n).unwrap();
        let a=glb.joint_transforms(Some(n),0.).unwrap();
        let z=glb.joint_transforms(Some(n),d).unwrap();
        let root=|v:&[gb_render::scene::JointTransform]|v.iter().find(|p|p.name=="root").unwrap().position;
        let travel=sub(root(&z),root(&a));
        for (i,(before,after)) in a.iter().zip(&z).enumerate() {
            if nodes[i].get("mesh").is_some()&&nodes[i].get("skin").is_some(){continue;}
            let gap=len(sub(sub(after.position,before.position),if carried.contains(&i){travel}else{[0.;3]}));
            assert!(gap<=h*1e-3,"{} gap {gap}",before.name);
            for (u,v) in before.basis.into_iter().zip(after.basis) {
                assert!((len(u)-len(v)).abs()<=1e-3);
                if len(u)>1e-8&&len(v)>1e-8 {assert!(dot(norm(u),norm(v)).clamp(-1.,1.).acos().to_degrees()<=0.1);}
            }
        }
        if let Some((gap,_,_))=glb.shape_gap(n,0.,d).unwrap(){assert!(gap<=h*1e-3);}
    }
}

/// Everything else in the recipe is read as if there were no cage.
#[test]
fn a_cage_leaves_sculpting_shapes_and_loose_skin_where_they_were_written() {
    let with = |cages: Value| {
        let mut r = recipe(cages);
        r["sculpt"] = json!({"ops": [{"id": "bump", "op": "inflate", "mask": {"sphere": [0, 0.64, 0.42]}, "radius": 0.03, "falloff": 0.05, "strength": 0.03}]});
        r["shapes"] = json!({"puff": {"ops": [{"op": "inflate", "mask": {"sphere": [0, 0.36, 0.4]}, "radius": 0.03, "falloff": 0.1, "strength": 0.05}]}});
        r["loose"] = json!({"belly": {"host": "chest", "mask": {"sphere": [0, 0.36, 0.2]}, "radius": 0.04, "falloff": 0.12, "freq": 2.0, "damping": 0.2}});
        r
    };
    let (r, plain) = (with(snout()), built(with(Value::Null)).unwrap());
    let a = built(r.clone()).unwrap();
    assert_eq!((&plain.indices, &plain.skin_index, &plain.skin_weight), (&a.indices, &a.skin_index, &a.skin_weight));
    let moved = |a: &Asset| a.shapes[0].moves.iter().enumerate().filter(|m| *m.1 != [0f32; 3]).map(|m| m.0).collect::<Vec<_>>();
    assert_eq!(moved(&plain), moved(&a));
    // The checks on the sculpt stack see what they would have seen.
    let fix = |a: &Asset, r: Value| gb_tools::sculpt::repair(&Recipe(r), a, None, None).unwrap().unwrap();
    assert_eq!(fix(&a, r), fix(&plain, with(Value::Null)));
}

/// An edge can cross the whole falloff, so no vertex is where it folds.
#[test]
fn a_falloff_too_narrow_for_the_skin_is_reported_and_an_open_gap_is_not() {
    let coarse = |cage: Value| { let mut r = recipe(json!({"c": cage})); r["clay"]["voxel"] = json!(0.03); built(r) };
    for falloff in [0.0, 0.004] {
        for by in [-0.15_f64, 0.15] {
            let e = coarse(json!({"box": [[-0.3, 0.2, 0.105], [0.3, 0.8, 0.6]], "points": [{"by": [0, 0, by]}], "falloff": falloff})).err().unwrap_or_else(|| panic!("{falloff} {by}: built"));
            let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("cage.folds","/cages/c","c"));
            let r = d.received.as_ref().unwrap();
            assert!((r["maxControlDisplacement"].as_f64().unwrap()-by.abs()).abs()<1e-9);
            assert_eq!(r["falloff"],json!(falloff));
            assert_eq!(r["point"].as_array().unwrap().len(),3);
            assert!(r["vertexDisplacement"].as_f64().unwrap()>=0.0);
            assert!(d.allowed.is_object());
        }
    }
    // Round all of a piece that floats clear of the body, nothing crosses.
    let floats = |cages: Value| { let mut r = recipe(cages); r["parts"][1]["params"]["shapes"] = json!([{"type": "ellipsoid", "center": [0, 0.12, 0], "radii": [0.04, 0.03, 0.04]}]); r };
    let plain = built(floats(Value::Null)).unwrap();
    let r = plain.regions.iter().position(|r| r == "scale").unwrap() as u32;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for i in (0..plain.vertex_count()).filter(|&i| plain.region[i] == r) { let p = at(&plain, i); for k in 0..3 { lo[k] = lo[k].min(p[k] - 0.01); hi[k] = hi[k].max(p[k] + 0.01); } }
    for p in [&mut lo, &mut hi] { p[1] -= plain.ground; }
    let a = built(floats(json!({"c": {"box": [lo, hi], "points": [{"by": [0, 0.05, 0]}], "falloff": 0}}))).unwrap();
    for i in 0..plain.vertex_count() { let by = len(sub(at(&a, i), at(&plain, i))); assert!((by - if plain.region[i] == r { 0.05 } else { 0.0 }).abs() < 1e-6, "{by}"); }
}

/// Feet are measured on the skin as it was before a loose area took its share.
#[test]
fn a_loose_area_by_a_foot_leaves_its_contacts_alone() {
    let far = || json!({"c": {"box": [[-0.3, 0.2, 0.3], [0.3, 0.8, 0.6]], "points": [{"by": [0, 0, 0.02]}], "falloff": 0.1}});
    let with = |cages: Value, loose: bool| {
        let mut r = bodies::walker("foot");
        r["motion"]["include"] = json!(["idle"]);
        let a = built(r.clone()).unwrap();
        let sole = a.contacts.iter().find(|c| c.0 == "fore_L.toe").unwrap().1;
        if loose { r["loose"] = json!({"pad": {"host": a.layout.limbs.iter().find(|l| l.0 == "fore_L").unwrap().1.bones.last().unwrap(), "mask": {"sphere": [sole[0], sole[1] - a.ground, sole[2]]}, "radius": 0.03, "falloff": 0.05, "freq": 2.0, "damping": 0.2}}); }
        if !cages.is_null() { r["cages"] = cages; }
        built(r).unwrap().contacts
    };
    let (plain, a) = (with(Value::Null, true), with(far(), true));
    for (p, q) in plain.iter().zip(&a) { assert!(p.0 == q.0 && len(sub(p.1, q.1)) < 1e-6, "{p:?} {q:?}"); }
    assert_eq!(plain, with(Value::Null, false));
}

#[test]
fn mistakes_are_named() {
    let cage = |more: Value| { let mut c = snout()["snout"].clone(); for (k, v) in more.as_object().unwrap() { c[k] = v.clone(); } json!({"c": c}) };
    for (want, more) in [
        ("cage.folds", json!({"falloff": 0.02})),
        ("cage.empty", json!({"box": [[3, 3, 3], [4, 4, 4]]})),
        ("the box is flat", json!({"box": [[0, 0, 0], [1, 0, 1]]})),
        ("from 0 to 1", json!({"points": [{"z": 2, "by": [0, 0, 0.1]}]})),
        ("no field \"move\"", json!({"points": [{"z": 1, "move": [0, 0, 0.1]}]})),
        ("Add by, scale or turn", json!({"points": [{"z": 1}]})),
        ("2 to 8 each", json!({"grid": [1, 2, 2]}))] {
        let e = built(recipe(cage(more))).err().unwrap_or_else(|| panic!("{want}: built"));
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=match want{"cage.folds"=>("cage.folds","/cages/c"),"cage.empty"=>("cage.empty","/cages/c"),"the box is flat"=>("recipe.invalidField","/cages/c/box"),"from 0 to 1"=>("recipe.invalidField","/cages/c/points/0/z"),"no field \"move\""=>("recipe.unknownField","/cages/c/points/0/move"),"Add by, scale or turn"=>("recipe.invalidField","/cages/c/points/0"),_=>("recipe.invalidField","/cages/c/grid")};assert_eq!((d.code,d.path.as_str()),(code,path));assert!(d.received.is_some());assert!(d.allowed.is_object());
    }
}
