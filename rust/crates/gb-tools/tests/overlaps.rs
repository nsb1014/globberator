//! `intersect` shapes: a part keeps only what its shapes share.
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::{assemble, Asset};
use serde_json::{json, Value};

fn recipe(part: Value, voxel: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("lens", "blank").unwrap();
    r["clay"]["voxel"] = json!(voxel);
    r["parts"] = json!([part]);
    r["motion"] = json!({"include": []});
    r
}
fn built(r: Value) -> anyhow::Result<Asset> { assemble(&Recipe::from_value(r)?, &Default::default()) }
/// The skin of a part, in the recipe's space.
fn skin(a: &Asset, name: &str) -> Vec<V3> {
    let r = a.regions.iter().position(|r| r == name).unwrap() as u32;
    (0..a.vertex_count()).filter(|&i| a.region[i] == r).map(|i| [a.positions[3 * i] as f64, a.positions[3 * i + 1] as f64 - a.ground, a.positions[3 * i + 2] as f64]).collect()
}
fn size(v: &[V3]) -> V3 { [0, 1, 2].map(|k| v.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - v.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)) }
fn ball(x: f64, r: f64) -> Value { json!({"type": "ellipsoid", "center": [x, 0.3, 0], "radii": [r, r, r]}) }
fn cut(mut s: Value) -> Value { s["intersect"] = json!(true); s }
fn with(mut s: Value, k: &str, v: Value) -> Value { s[k] = v; s }
/// A piece of its own, clear of the body.
fn lone(shapes: Value) -> Value { json!({"uid": "leaf", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"shapes": shapes}}) }

#[test]
fn two_balls_leave_a_lens() {
    // Radius 0.2, centres 0.3 apart: 0.1 thick, and a rim of radius sqrt(0.2² - 0.15²).
    let a = built(recipe(lone(json!([ball(0.15, 0.2), cut(ball(-0.15, 0.2))])), 0.01)).unwrap();
    let v = skin(&a, "leaf");
    let (s, rim) = (size(&v), 2.0 * 0.0175f64.sqrt());
    assert!((s[0] - 0.1).abs() < 0.006 && s[1] < rim + 0.002 && s[1] > rim - 0.03 && (s[1] - s[2]).abs() < 0.01, "{s:?} {rim}");
    // Rounding the edge takes more off the rim, and none off the middle.
    let mut round = ball(-0.15, 0.2);
    round["blend"] = json!(0.05);
    let b = size(&skin(&built(recipe(lone(json!([ball(0.15, 0.2), cut(round)])), 0.01)).unwrap(), "leaf"));
    assert!(b[1] < s[1] - 0.005, "{b:?} {s:?}");
}

#[test]
fn it_cuts_what_came_before_in_its_own_part_and_nothing_else() {
    let part = json!({"uid": "horn", "part": "prims", "mirror": true, "orient": "surface", "mount": {"bind": ["r0", "r1", 0.8], "theta": 30}, "params": {"chain": [[0, 0, 0], [0, 0.2, 0], [0, 0.4, 0]],
        "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.4, 0], "r": [0.08, 0.08]}, {"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.5, 0.2, 0.5], "intersect": true}, {"type": "cone", "a": [0, 0.1, 0], "b": [0, 0.45, 0], "r": [0.02, 0.02]}]}});
    let (with, without) = (built(recipe(part.clone(), 0.012)).unwrap(), built({ let mut p = part; p["params"]["shapes"].as_array_mut().unwrap().remove(1); recipe(p, 0.012) }).unwrap());
    // Its other shapes and both sides keep their length; the thick one ends short.
    for side in ["horn_L", "horn_R"] {
        let root = with.bone(side).unwrap().rest;
        let along = |a: &Asset, wide: bool| {
            let (o, d) = (root, norm(sub(a.bone(&format!("horn_end{}", &side[4..])).unwrap().rest, root)));
            skin(a, side).iter().map(|p| add(*p, [0.0, a.ground, 0.0])).filter_map(|p| { let q = sub(p, o); let t = dot(q, d); (!wide || len(sub(q, scale(d, t))) > 0.05).then_some(t) }).fold(0.0, f64::max)
        };
        assert!((along(&with, false) - along(&without, false)).abs() < 0.03, "{side}");
        assert!(along(&with, true) < 0.24 && along(&without, true) > 0.38, "{side} {} {}", along(&with, true), along(&without, true));
    }
    let far = |a: &Asset| skin(a, "body").len();
    assert!(far(&with).abs_diff(far(&without)) < far(&with) / 20);
    // It bends along its chain as any other shape does.
    let i = with.bone_index["horn_1_L"];
    assert!((0..with.vertex_count()).any(|v| (0..4).any(|k| with.skin_index[4 * v + k] as usize == i && with.skin_weight[4 * v + k] > 0.3)));
}

/// Two shapes with a wide blend are cut as the one form they make.
#[test]
fn blended_shapes_are_cut_after_they_blend() {
    let wide = |x: f64| with(ball(x, 0.1), "blend", json!(0.12));
    // Everything above 0.3, near enough: a very large ball.
    let above = json!({"type": "ellipsoid", "center": [0, 4.3, 0], "radii": [4, 4, 4], "intersect": true});
    let make = |shapes: Value| built(recipe(lone(shapes), 0.008)).unwrap();
    let whole = make(json!([wide(0.08), wide(-0.08)]));
    let half = make(json!([wide(0.08), wide(-0.08), above.clone()]));
    let base = size(&skin(&whole, "leaf"));
    let (w, h) = (skin(&whole, "leaf"), skin(&half, "leaf"));
    let low = |v: &[V3]| v.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let high = |v: &[V3]| v.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    // The same form above the cut, and nothing below it.
    assert!((high(&w) - high(&h)).abs() < 0.002 && (size(&h)[0] - base[0]).abs() < 0.004, "{base:?} {:?}", size(&h));
    let cut = low(&w) + 0.5 * base[1];
    assert!((low(&h) - cut).abs() < 0.004, "{} {cut}", low(&h));
    // A ball so placed that only the bridge between the two is inside it.
    let bridge = make(json!([wide(0.115), wide(-0.115), cut_ball(0.02)]));
    assert!(size(&skin(&bridge, "leaf"))[0] > 0.02);
    // What comes later is whole.
    let more = make(json!([wide(0.08), wide(-0.08), above, {"type": "cone", "a": [0, 0.35, 0], "b": [0, 0.1, 0], "r": [0.03, 0.03], "blend": 0}]));
    assert!((cut - low(&skin(&more, "leaf")) - 0.23).abs() < 0.03, "{cut} {}", low(&skin(&more, "leaf")));
}
fn cut_ball(r: f64) -> Value { cut(ball(0.0, r)) }

/// A long slanted rod, thin beside its box, is trimmed at one end and no more.
#[test]
fn a_thin_shape_is_not_lost() {
    let rod = json!({"type": "cone", "a": [-0.93, 0.2, -0.81], "b": [0.97, 1.43, 0.87], "r": [0.006, 0.006]});
    let round = json!({"type": "ellipsoid", "center": [-2.5, 0.8, 0], "radii": [3, 3, 3], "intersect": true});
    let whole = size(&skin(&built(recipe(lone(json!([rod.clone()])), 0.005)).unwrap(), "leaf"));
    let cut = size(&skin(&built(recipe(lone(json!([rod, round])), 0.005)).unwrap(), "leaf"));
    // The rod runs 1.912 along x, and leaves the ball at about 0.47.
    assert!((whole[0] - 1.912).abs() < 0.01 && (cut[0] - 1.41).abs() < 0.03, "{whole:?} {cut:?}");
}

/// Each shape keeps its own bone and tone through the cut.
#[test]
fn skin_stays_with_the_shape_it_came_from() {
    let part = json!({"uid": "leaf", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"chain": [[0, 0.2, -0.1], [0, 0.3, 0], [0, 0.4, 0.1]],
        "shapes": [with(ball(0.1, 0.12), "bone", json!(0)), with(with(ball(-0.1, 0.12), "bone", json!(1)), "tone", json!(0.1)), {"type": "ellipsoid", "center": [0, 0.3, 0], "radii": [1, 0.06, 1], "intersect": true}]}});
    let a = built(recipe(part, 0.01)).unwrap();
    let r = a.regions.iter().position(|r| r == "leaf").unwrap() as u32;
    let mut seen = [0, 0];
    for i in (0..a.vertex_count()).filter(|&i| a.region[i] == r && a.positions[3 * i].abs() > 0.08) {
        let left = a.positions[3 * i] > 0.0;
        let own = a.bone_index[if left { "leaf" } else { "leaf_1" }];
        let w: f32 = (0..4).filter(|k| a.skin_index[4 * i + k] as usize == own).map(|k| a.skin_weight[4 * i + k]).sum();
        assert!(w > 0.95, "{left} {w}");
        assert_eq!(a.colors[3 * i] > 0.15, left, "{:?}", &a.colors[3 * i..3 * i + 3]);
        seen[left as usize] += 1;
    }
    assert!(seen.iter().all(|n| *n > 50), "{seen:?}");
}

#[test]
fn mistakes_are_named() {
    let two = |s: Value| recipe(lone(json!([ball(0.15, 0.2), s])), 0.02);
    for (code,index,r,received) in [
        ("prims.emptyIntersection",1,two(cut(ball(-0.6,0.2))),None),
        ("prims.emptyIntersection",1,two(cut(json!({"type":"ellipsoid","center":[-0.05,0.52,0.2],"radii":[0.1,0.1,0.1]}))),None),
        ("prims.intersectPredecessor",0,recipe(lone(json!([cut(ball(0.15,0.2))])),0.02),None),
        ("prims.intersectFields",1,two({let mut s=cut(ball(0.1,0.2));s["subtract"]=json!(true);s}),Some(json!(["subtract"]))),
        ("prims.booleanField",1,two(with(ball(0.1,0.2),"intersect",json!("true"))),Some(json!("true"))),
        ("prims.intersectSurface",2,recipe(lone(json!([ball(0.15,0.2),{"type":"plate","length":0.1,"width":0.1},cut(ball(0.1,0.2))])),0.02),None),
        ("prims.intersectPredecessor",1,recipe(lone(json!([with(ball(0.15,0.2),"subtract",json!(true)),cut(ball(0.1,0.2))])),0.02),None),
        ("prims.plateField",1,two(cut(json!({"type":"plate","length":0.1,"width":0.1}))),Some(json!(true))),
    ]{
        let err=built(r).err().unwrap_or_else(||panic!("{code}: built"));
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{code}: {err:#}"));
        assert_eq!((d.code,d.id.as_str(),d.path.as_str()),(code,"leaf",format!("/params/shapes/{index}/intersect").as_str()),"{err:#}");
        if let Some(value)=received{assert_eq!(d.received,Some(value),"{d:?}");}
        // Layout tests primitive intersections at 0.75 times the authored
        // clay voxel (0.02), before the final surface is built.
        if code=="prims.emptyIntersection" {let data=d.received.as_ref().unwrap();assert!((data["cellSize"].as_f64().unwrap()-0.015).abs()<1e-8,"{data}");assert_eq!(data["insideCount"],0);assert_eq!(d.allowed["properties"]["insideCount"]["minimum"],1);}
    }
}

/// Cut after cut, each shape keeps its skin and the cost only adds up.
#[test]
fn many_cuts_in_a_row_stay_quick() {
    let make = |cuts: usize| {
        let mut shapes: Vec<Value> = (0..6).map(|i| with(ball(0.05 * i as f64 - 0.125, 0.12), "bone", json!(i % 2))).collect();
        // Each cuts a little from the top; a shape added part way is cut by the rest.
        for k in 0..cuts {
            if k == 2 { shapes.push(with(ball(0.3, 0.1), "bone", json!(1))); }
            shapes.push(json!({"type": "ellipsoid", "center": [0, -3.62 - 0.005 * k as f64, 0], "radii": [4, 4, 4], "intersect": true}));
        }
        let part = json!({"uid": "leaf", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"chain": [[0, 0.2, -0.1], [0, 0.3, 0], [0, 0.4, 0.1]], "shapes": shapes}});
        let t = std::time::Instant::now();
        let a = built(recipe(part, 0.02)).unwrap();
        (a, t.elapsed().as_secs_f64())
    };
    let (one, quick) = make(1);
    let (six, slow) = make(6);
    println!("one cut {quick:.3} s, three {:.3} s, six {slow:.3} s", make(3).1);
    assert!(slow < 20.0 * quick + 2.0, "one cut {quick} s, six {slow} s");
    let top = |a: &Asset| skin(a, "leaf").iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    assert!((top(&one) - top(&six) - 0.025).abs() < 0.01, "{} {}", top(&one), top(&six));
    // Below the cuts, every shape's skin follows the bone it did.
    let held = |a: &Asset| -> Vec<(V3, f32)> {
        let r = a.regions.iter().position(|r| r == "leaf").unwrap() as u32;
        let low = (0..a.vertex_count()).filter(|&i| a.region[i] == r).map(|i| a.positions[3 * i + 1]).fold(f32::INFINITY, f32::min);
        (0..a.vertex_count()).filter(|&i| a.region[i] == r && a.positions[3 * i + 1] < low + 0.12 && a.positions[3 * i] < 0.1).map(|i| ([0, 1, 2].map(|k| a.positions[3 * i + k] as f64), (0..4).filter(|k| a.skin_index[4 * i + k] as usize == a.bone_index["leaf"]).map(|k| a.skin_weight[4 * i + k]).sum())).collect()
    };
    let (a, b) = (held(&one), held(&six));
    assert!(a.len() > 100, "{}", a.len());
    for (p, w) in &a {
        let near = b.iter().min_by(|x, y| len(sub(x.0, *p)).total_cmp(&len(sub(y.0, *p)))).unwrap();
        assert!(len(sub(near.0, *p)) > 0.005 || (near.1 - w).abs() < 0.1, "{p:?} {w} {}", near.1);
    }
}
