//! Exercise the fitting step through the actual GLB export, not just the
//! fitter's own intermediate coordinates.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::{bvh::Bvh, math::*, Recipe};
use gb_gltf::Glb;
use gb_tools::{BuildOptions, BuildResult};
use serde_json::{json, Value};

fn build(recipe: &Value, dense: bool) -> BuildResult {
    let b = gb_tools::build_asset(&Recipe::from_value(recipe.clone()).unwrap(), &BuildOptions {
        dense, texture: 256, ao_rays: 1, triangles: vec![20000, 8000, 3000],
        checks: gb_tools::checks::Plan::none(), ..Default::default()
    }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    b
}

fn attribute(g: &Glb, lod: usize, name: &str) -> Vec<f64> {
    let p = &g.json["meshes"][lod]["primitives"][0];
    let i = if name == "indices" { &p["indices"] } else { &p["attributes"][name] };
    g.read(i.as_u64().unwrap() as usize).unwrap().0
}

fn mesh(g: &Glb, lod: usize) -> (Vec<f32>, Vec<u32>) {
    (attribute(g,lod,"POSITION").into_iter().map(|x| x as f32).collect(),
     attribute(g,lod,"indices").into_iter().map(|x| x as u32).collect())
}

// Area-weighted symmetric triangle samples. Both directed distances matter:
// moving toward the dense skin must not just hide part of the coarse surface.
fn error(a: (&[f32], &[u32]), b: (&[f32], &[u32])) -> f64 {
    let mut total = 0.;
    let mut squared = 0.;
    for ((p,ix),(other,other_ix)) in [(a,b),(b,a)] {
        let tree = Bvh::new(other,other_ix);
        for face in ix.chunks_exact(3) {
            let point = |i: usize| [0,1,2].map(|k| p[3*i+k] as f64);
            let [x,y,z] = [face[0],face[1],face[2]].map(|i| point(i as usize));
            let w = len(cross(sub(y,x),sub(z,x)))/6.;
            if w <= 0. { continue; }
            for [u,v,q] in [[2./3.,1./6.,1./6.],[1./6.,2./3.,1./6.],[1./6.,1./6.,2./3.]] {
                let sample = add(add(scale(x,u),scale(y,v)),scale(z,q));
                let d = tree.closest(sample,f64::INFINITY,|_,_| true).unwrap().t;
                total += w;
                squared += w*d*d;
            }
        }
    }
    (squared/total).sqrt()
}

#[test]
fn exported_lower_levels_fit_the_dense_skin_better() {
    let recipe = bodies::flyer("LOD fitting");
    let b = build(&recipe,false);
    let dense = build(&recipe,true);
    let exported = Glb::parse(&b.glb).unwrap();
    let reference = Glb::parse(&dense.glb).unwrap();
    let (dp,di) = mesh(&reference,0);
    // The original endpoint-only reducer retained these exact source
    // positions. Its topology is the same as today's because fitting
    // happens only after simplification. Recover the unfitted comparison
    // without a production switch or re-running a different reducer.
    assert_eq!(dp,b.asset.positions);
    assert_eq!(di,b.asset.indices);
    let dense = (&dp[..], &di[..]);
    for (i,lod) in b.lods.iter().enumerate() {
        let (p,ix) = mesh(&exported,i);
        assert_eq!(p,lod.positions);
        assert_eq!(ix,lod.indices);
        let unfitted: Vec<f32> = lod.source.iter().flat_map(|&s| {
            let v = 3*s as usize;
            dp[v..v+3].iter().copied()
        }).collect();
        if i == 0 {
            assert_eq!(p,unfitted,"the atlas and bake level stays unfitted");
        } else {
            let before = error(dense,(&unfitted,&ix));
            let after = error(dense,(&p,&ix));
            assert!(after < 0.9*before,"LOD{i}: symmetric RMS {before} -> {after}");
        }
    }
    assert_eq!(b.lods.len(),3);
}

#[test]
fn retiming_a_joint_clip_does_not_change_lower_levels() {
    let original = bodies::flyer("LOD retiming");
    let mut slower = original.clone();
    let flap = &mut slower["motion"]["clips"]["flap"];
    flap["length"] = json!(3.);
    for track in flap["tracks"].as_object_mut().unwrap().values_mut() {
        for row in track.as_array_mut().unwrap() {
            row[0] = json!(row[0].as_f64().unwrap()*1.5);
        }
    }
    let (a,b) = (build(&original,false),build(&slower,false));
    // No shape mixes or skin-grip anchor locks here: the reducer's existing
    // clip dependencies must not be mistaken for a fitting dependency.
    for build in [&a,&b] {
        assert!(build.asset.shapes.is_empty());
        assert!(build.clips.iter().all(|c| c.skin_anchor_triangles.is_empty()));
    }
    assert_eq!(a.asset.positions,b.asset.positions);
    assert_eq!(a.asset.indices,b.asset.indices);
    let (g,h) = (Glb::parse(&a.glb).unwrap(),Glb::parse(&b.glb).unwrap());
    let clock = |g: &Glb| {
        let anim = g.json["animations"].as_array().unwrap().iter().find(|a| a["name"]=="flap").unwrap();
        let (times,_) = g.read(anim["samplers"][0]["input"].as_u64().unwrap() as usize).unwrap();
        *times.last().unwrap()
    };
    assert!((clock(&g)-2.).abs()<1e-6 && (clock(&h)-3.).abs()<1e-6);
    assert_eq!(a.lods.len(),3);
    assert_eq!(b.lods.len(),3);
    for i in 0..3 {
        assert_eq!(a.lods[i].source,b.lods[i].source);
        assert_eq!(a.lods[i].group,b.lods[i].group);
        for name in ["POSITION","indices","NORMAL","TEXCOORD_0","TANGENT","JOINTS_0","WEIGHTS_0"] {
            assert_eq!(attribute(&g,i,name),attribute(&h,i,name),"LOD{i} {name}");
        }
    }
}
