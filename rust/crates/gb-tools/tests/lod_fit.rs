//! Exercise the fitting step through the actual GLB export, not just the
//! fitter's own intermediate coordinates.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use gb_core::{bvh::Bvh, math::*, Recipe};
use gb_gltf::Glb;
use gb_tools::{BuildOptions, BuildResult};
use serde_json::{json, Value};

fn build(recipe: &Value, dense: bool) -> BuildResult {
    build_levels(recipe, dense, &[20000, 8000, 3000])
}

fn build_levels(recipe: &Value, dense: bool, triangles: &[usize]) -> BuildResult {
    let b = gb_tools::build_asset(&Recipe::from_value(recipe.clone()).unwrap(), &BuildOptions {
        dense, texture: 256, ao_rays: 1, triangles: triangles.to_vec(),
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

#[test]
fn planted_soles_do_not_sink_at_lower_levels() {
    let recipe = bodies::walker("LOD planted soles");
    let b = build(&recipe,false);
    let rows = b.report["game"]["deformedContacts"].as_array().unwrap();
    // Read the same sampled planted support surfaces as the contact report;
    // the stock trot has two alternating pairs of planted limbs.
    let mut checked = 0;
    for limb in ["fore_L", "fore_R", "hind_L", "hind_R"] {
        let at = |level: usize| {
            let row = rows.iter().find(|row| row["clip"]=="trot" && row["limb"]==limb
                && row["lod"].as_u64()==Some(level as u64)).unwrap();
            assert_eq!(row["state"],"measured","{row}");
            assert!(row["samples"].as_u64().unwrap()>0,"{row}");
            row["minimumSurfaceYM"].as_f64().unwrap()
        };
        let first = at(0);
        for lod in 1..3 {
            let y = at(lod);
            // The measured main/first-tier soles agree to hundredths of a
            // millimetre. Allow 0.02 mm roundoff, not millimetre-scale sinking.
            assert!(y >= first - 0.00002, "{limb} LOD{lod} sole {y}m below LOD0 {first}m");
            checked += 1;
        }
    }
    assert_eq!(checked,8);
}

#[test]
fn a_legless_body_does_not_sink_below_the_dense_floor() {
    // Existing rounded seal control: a belly and flippers, no standing legs.
    // Its rest geometry is grounded by assembly; coarse tiers previously
    // could push the belly below the lowest dense point while fitting curves.
    let mut recipe = common::seal();
    recipe["name"] = json!("LOD grounded belly");
    let b = build_levels(&recipe,false,&[8000,2000,700]);
    let dense = build_levels(&recipe,true,&[8000,2000,700]);
    assert!(b.asset.layout.limbs.iter().all(|(_,l)| !l.role.to_ascii_lowercase().contains("leg")));
    let export = Glb::parse(&b.glb).unwrap();
    let reference = Glb::parse(&dense.glb).unwrap();
    let floor = |p: &[f32]| p.chunks_exact(3).map(|p| p[1]).fold(f32::INFINITY,f32::min);
    let (dp,di) = mesh(&reference,0);
    let ground = floor(&dp);
    assert!(ground.abs()<1e-6,"dense rest floor {ground}m");
    assert_eq!(dp,b.asset.positions);
    assert_eq!(di,b.asset.indices);
    assert_eq!(b.lods.len(),3);
    for (lod,target) in [8000,2000,700].into_iter().enumerate() {
        let (p,ix) = mesh(&export,lod);
        assert!(ix.len()/3<=target && !ix.is_empty());
        assert_eq!(p,b.lods[lod].positions);
        assert!(floor(&p)>=ground, "LOD{lod} floor {}m below dense {ground}m",floor(&p));
    }
}
