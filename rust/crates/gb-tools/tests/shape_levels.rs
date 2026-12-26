//! Detail levels keep what shapes do to the skin, also where several are on at once, and where
//! the first level itself is cut down hard. Read from the posed export, against the same creature
//! with every triangle it was built with.
mod common;
use common::{clip, press, seal, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { on: GlbAsset, off: GlbAsset, scale: f64 }
fn build(r: &Value, triangles: &[usize]) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 2, triangles: triangles.to_vec(), ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let (on, mut off) = (GlbAsset::load(&b.glb).unwrap(), GlbAsset::load(&b.glb).unwrap());
    for a in off.glb.json["animations"].as_array_mut().unwrap() { a["channels"].as_array_mut().unwrap().retain(|c| c["target"]["path"] != "weights"); }
    let scale = on.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { on, off, scale }
}

struct Skin { rest: Vec<V3>, was: Vec<V3>, now: Vec<V3>, tri: Vec<[usize; 3]> }
impl File {
    fn at(&self, lod: usize, t: f64) -> Skin {
        let read = |g: &GlbAsset, clip: Option<&str>| { let m = g.scene(lod, clip, t, false).unwrap().meshes.remove(0);
            (m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)).collect::<Vec<V3>>(), m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| c[k] as usize)).collect::<Vec<_>>()) };
        let (rest, tri) = read(&self.off, None);
        Skin { rest, was: read(&self.off, Some("press")).0, now: read(&self.on, Some("press")).0, tri }
    }
    fn shapes(&self) -> usize { self.on.glb.json["meshes"][0]["extras"]["targetNames"].as_array().map_or(0, Vec::len) }
}
impl Skin {
    fn bvh(&self, p: &[V3]) -> gb_core::bvh::Bvh { gb_core::bvh::Bvh::new(&p.iter().flatten().map(|x| *x as f32).collect::<Vec<_>>(), &self.tri.iter().flatten().map(|v| *v as u32).collect::<Vec<_>>()) }
    /// The share of the moved skin that turns over with its shapes on and doesn't without them.
    fn over(&self) -> f64 {
        let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
        let mut n = std::collections::HashMap::new();
        for t in &self.tri { let c = cross(sub(self.now[t[1]], self.now[t[0]]), sub(self.now[t[2]], self.now[t[0]])); for v in t { let s = n.entry(key(self.rest[*v])).or_insert([0.0; 3]); *s = add(*s, c); } }
        let (mut all, mut over) = (0.0, 0.0);
        for t in self.tri.iter().filter(|t| t.iter().any(|v| len(sub(self.now[*v], self.was[*v])) > 1e-3)) {
            let of = |p: &[V3]| cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
            let whole = len(of(&self.rest));
            all += whole;
            if dot(of(&self.now), of(&self.was)) < 0.0 && dot(of(&self.now), t.iter().fold([0.0; 3], |s, v| add(s, n[&key(self.rest[*v])]))) < 0.0 { over += whole; }
        }
        over / all
    }
    /// How far the skin of the whole mesh is from this one at rest, on average.
    fn rests(&self, whole: &Skin) -> f64 { let own = self.bvh(&self.rest); whole.rest.iter().map(|p| own.closest(*p, 1.0, |_, _| true).unwrap().t).sum::<f64>() / whole.rest.len() as f64 }
    /// How far the moved skin of the whole mesh is from this one: on average, and all but the
    /// furthest hundredth of it.
    fn off(&self, whole: &Skin) -> [f64; 2] {
        let own = self.bvh(&self.now);
        let mut d: Vec<f64> = (0..whole.now.len()).filter(|v| len(sub(whole.now[*v], whole.was[*v])) > 4e-3).map(|v| own.closest(whole.now[v], 1.0, |_, _| true).unwrap().t).collect();
        assert!(d.len() > 100);
        d.sort_by(f64::total_cmp);
        [d.iter().sum::<f64>() / d.len() as f64, d[d.len() * 99 / 100]]
    }
}

/// Bent joints and pressed skin with shapes over each other: some drawn by hand, some that follow
/// a bend, and dents that the build makes.
fn swimmer() -> Value {
    let mut r = seal();
    common::intent(&mut r,"fin_1_L",json!({"type":"hinge","axis":[0,0,1],"min":0,"max":60}));
    clip(&mut r, json!({"bone:fin_0_L.rotation": press(0.0, 46.0, 0.0), "bone:fin_1_L.rotation": press(0.0, 0.0, 60.0), "bone:fin_0_R.rotation": press(0.0, -40.0, 20.0), "shape:gulp": [[0, 1]], "shape:ribs": [[0, 0.4], [1, 1], [2, 0.4]]}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.03}});
    r["shapes"] = json!({
        "gulp": {"ops": [{"op": "inflate", "mask": {"sphere": [0.1, 0.42, 0.15]}, "radius": 0.12, "falloff": 0.1, "strength": 0.03}]},
        "ribs": {"ops": [{"op": "deflate", "mask": {"sphere": [0.24, 0.42, 0.0]}, "radius": 0.06, "falloff": 0.06, "strength": 0.02}]},
        "elbow": {"pair": true, "follow": {"bones": ["fin_1"], "by": [0, 0, 60]}, "moves": {"reach": 0.08, "at": [[0.42, 0.45, 0.06, 0.02, 0.01, 0.0]]}}});
    r
}
fn walker() -> Value {
    let mut r = sitter();
    clip(&mut r, json!({"bone:hind_0_L.rotation": press(-60.0, 15.0, 0.0), "bone:hind_1_L.rotation": press(50.0, 0.0, 0.0), "shape:full": [[0, 1]]}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r["soft"] = json!({"side": {"by": ["hind"], "depth": 0.04}});
    r["shapes"] = json!({
        "full": {"ops": [{"op": "inflate", "mask": {"sphere": [0.1, 0.5, -0.05]}, "radius": 0.14, "falloff": 0.1, "strength": 0.03}]},
        "thigh": {"pair": true, "follow": {"bones": ["hind_0"], "by": [-60, 15, 0]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.2, 0.5, -0.3]}, "radius": 0.08, "falloff": 0.06, "strength": 0.02}]}});
    r
}

/// Two or more kinds of shape are over each other here. At each level the moved skin stays near
/// the skin of the whole mesh, hardly any of it turns over, and the skin at rest is as near as it
/// is in a creature with no shapes at all.
#[test]
fn shapes_that_are_on_together_hold_at_every_level_and_in_a_small_first_one() {
    for (name, r) in [("swimmer", swimmer()), ("walker", walker())] {
        let whole = build(&r, &[400000]);
        let mut plain = r.clone();
        for k in ["soft", "shapes"] { plain.as_object_mut().unwrap().remove(k); }
        plain["motion"]["clips"]["press"]["tracks"].as_object_mut().unwrap().retain(|k, _| !k.starts_with("shape:"));
        for (targets, most) in [([14000, 6000, 2500], [[0.0002, 0.003], [0.0018, 0.012], [0.006, 0.04]]), ([5000, 2000, 900], [[0.0013, 0.009], [0.005, 0.025], [0.009, 0.04]])] {
            let (f, bare) = (build(&r, &targets), build(&plain, &targets));
            assert!(f.shapes() > 3 && bare.shapes() == 0);
            for lod in 0..3 {
                for t in [1.0, 0.7, 1.0167] {
                    let (s, w) = (f.at(lod, t), whole.at(0, t));
                    let (off, over) = (s.off(&w), s.over());
                    println!("{name} {} shapes, {} of {} triangles at {t}: over {over:.5} (whole {:.5}), off {off:.5?}", f.shapes(), s.tri.len(), w.tri.len(), w.over());
                    assert!(s.tri.len() <= targets[lod] && over < 4e-3 && off[0] < most[lod][0] && off[1] < most[lod][1], "{over} {off:?}");
                }
                let w = whole.at(0, 0.0);
                let (a, b) = (f.at(lod, 0.0).rests(&w), bare.at(lod, 0.0).rests(&w));
                println!("{name} {} at rest: {a:.5}, with no shapes {b:.5}", targets[lod]);
                assert!(a < 1.5 * b + 1e-4, "{a} {b}");
            }
        }
    }
}
