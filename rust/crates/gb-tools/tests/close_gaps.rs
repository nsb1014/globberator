//! Empty space is part of the form: verify a real gap, not a visual-only
//! change or a disconnected pair of shells. All controls are made here.
mod common;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use gb_tools::{build_asset, BuildOptions};
use serde_json::{json, Value};

fn blank() -> Value {
    let mut r = gb_tools::ops::new_recipe("close", "blank").unwrap();
    r["scale"] = json!({"metersPerUnit": 1});
    r["clay"]["voxel"] = json!(0.016);
    r
}

fn build(r: &Value, dense: bool) -> gb_tools::pipeline::BuildResult {
    let result = build_asset(&Recipe::from_value(r.clone()).unwrap(), &BuildOptions {
        dense, triangles: vec![9000,4000,1800], texture: 64, ao_rays: 1,
        ..Default::default()
    }).unwrap();
    assert_eq!(result.report["validation"]["errors"], 0, "{}", result.report["validation"]);
    result
}

/// Exact triangle crossings on a line along X, at fixed recipe Y and Z.
/// The fixture is axis-aligned; slight Z displacement avoids vertex ties.
/// Two crossings mean a single solid span; four means a real gap between
/// two solid spans. Read the actual exported GLB, with UV-split LODs.
fn crossings(g: &GlbAsset, lod: usize, y: f64, z: f64) -> Vec<f64> {
    let scene = g.scene(lod, None, 0.0, false).unwrap();
    let y = y + scene.joint("pelvis").unwrap()[1] - 0.5;
    let mut out = vec![];
    for m in &scene.meshes {
        let at = |i: u32| std::array::from_fn::<_,3,_>(|k| m.positions[3 * i as usize + k] as f64);
        for t in m.indices.chunks_exact(3) {
            let a = at(t[0]); let b = at(t[1]); let c = at(t[2]);
            let e = gb_core::math::sub(b,a); let f = gb_core::math::sub(c,a);
            let (dy,dz) = (y-a[1],z-a[2]);
            let d = e[1]*f[2] - e[2]*f[1];
            if d.abs() < 1e-12 { continue; }
            let u = (dy*f[2]-dz*f[1])/d; let v = (e[1]*dz-e[2]*dy)/d;
            if u >= -1e-8 && v >= -1e-8 && u+v <= 1.0+1e-8 {
                out.push(a[0]+u*e[0]+v*f[0]);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a,b| (*a-*b).abs() < 1e-6);
    out
}

fn gap(g: &GlbAsset, lod: usize, y: f64) -> f64 {
    let x = crossings(g,lod,y,0.002);
    assert_eq!(x.len(),4,"LOD {lod} y {y}: {x:?}");
    x[2]-x[1]
}

/// One shared pad with two independent hinges. A 10mm gap between 80mm
/// cylinders, while both roots genuinely overlap a common pad.
fn pad(blend: f64, detail: bool, shift: f64) -> Value {
    let mut r = blank();
    r["parts"] = json!([{
        "uid":"pad", "part":"prims","mount":{"bind":["r0","r1",0.5]},
        "params":{"offset":[shift,0.13,0.0],"blend":0.04,"shapes":[
            {"type":"ellipsoid","center":[0.0,0.04,0.0],"radii":[0.12,0.08,0.045]},
            {"type":"cone","hinge":"a","a":[-0.045,0.08,0.0],"b":[-0.045,0.26,0.0],"r":[0.04,0.04],"blend":blend},
            {"type":"cone","hinge":"b","a":[0.045,0.08,0.0],"b":[0.045,0.26,0.0],"r":[0.04,0.04],"blend":blend}
        ],"hinges":{
            "a":{"pivot":[-0.045,0.08,0.0],"axis":[1,0,0],"angle":30,"role":"digit"},
            "b":{"pivot":[0.045,0.08,0.0],"axis":[1,0,0],"angle":30,"role":"digit"}
        }}
    }]);
    if detail { r["clay"]["detail"] = json!({"pad":{"on":"pad","voxel":0.004}}); }
    r["rig"]["constraints"] = json!({"pad_a":{"type":"hinge","axis":[1,0,0],"min":0,"max":30}});
    r["motion"]["clips"] = json!({"flex":{"from":"rest","length":1,"loop":true,"ground":false,"ops":[
        {"id":"flexA","op":"wave","chain":"bone:pad_a","axis":[1,0,0],"amp":15,"bias":15,"phase":-0.25,"cycles":1}
    ]}});
    r
}

#[test]
fn shape_blend_and_sampling_are_different_controls() {
    // Finer clay does not fix an already-solid bridge.
    let b=build(&pad(0.04,true,0.0),true);
    let g=GlbAsset::load(&b.glb).unwrap();
    assert_eq!(crossings(&g,0,0.84,0.002).len(),2);
    let mut overlapping=pad(0.0,true,0.0);
    for i in [1,2] { overlapping["parts"][0]["params"]["shapes"][i]["r"]=json!([0.046,0.046]); }
    let b=build(&overlapping,true);
    assert_eq!(crossings(&GlbAsset::load(&b.glb).unwrap(),0,0.84,0.002).len(),2,"overlapping solids remain solid");
    // Half a base cell of lateral offset checks the gap away from one alignment.
    for shift in [0.0,0.008] {
        let b=build(&pad(0.0,true,shift),false);
        let g=GlbAsset::load(&b.glb).unwrap();
        for lod in 0..3 {
            assert_eq!(crossings(&g,lod,0.71,0.002).len(),2,"the root web remains");
            let width=gap(&g,lod,0.84);
            assert!((0.008..0.015).contains(&width),"LOD {lod}: gap {width}");
            let rest=g.scene(lod,None,0.0,false).unwrap();
            let posed=g.scene(lod,Some("flex"),0.5,false).unwrap();
            let y=rest.joint("pelvis").unwrap()[1]-0.5+0.87;
            let mut sum=[0.0;2]; let mut n=[0;2];
            for (p,q) in rest.meshes[0].positions.chunks_exact(3).zip(posed.meshes[0].positions.chunks_exact(3)) {
                let x=p[0] as f64-shift;
                if (p[1] as f64)>y && x.abs()>0.02 {
                    let i=usize::from(x>0.0);
                    sum[i]+=(0..3).map(|k| ((p[k]-q[k]) as f64).powi(2)).sum::<f64>().sqrt(); n[i]+=1;
                }
            }
            println!("LOD {lod}, shifted {shift}: gap {width}; tip motions {sum:?}/{n:?}");
            assert!(n[0]>0 && n[1]>0 && sum[0]/(n[0] as f64)>0.065 && sum[1]/(n[1] as f64)<0.003);
        }
    }
}

fn branches() -> Value {
    let mut r=blank();
    r["parts"] = Value::Array([("a",-0.045),("b",0.045),("other",0.0)].into_iter().map(|(name,x)| json!({
        "uid":name,"part":"prims","mount":{"bind":["r0","r1",if name=="other" {0.1} else {0.5}]},
        "params":{"offset":[x,0.1,0.0],"chain":[[0,0,0],[0,0.08,0],[0,0.3,0]],
            "shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.3,0],"r":[0.04,0.04],"blend":0.04}]}
    })).collect());
    r["clay"]["detail"]=json!({"gap":{"on":["a","b"],"voxel":0.004}});
    r
}

#[test]
fn local_detail_cannot_remove_the_default_distal_fillet_but_explicit_floors_can() {
    let r=branches();
    let before=build(&r,true);
    let g=GlbAsset::load(&before.glb).unwrap();
    assert_eq!(crossings(&g,0,0.84,0.002).len(),2);
    let mut fixed=r.clone();
    fixed["clay"]["joinFloor"]=json!({"a":0.032,"b":0.032});
    let same=build(&fixed,true);
    assert!(gb_gltf::Glb::parse(&before.glb).unwrap().bin==gb_gltf::Glb::parse(&same.glb).unwrap().bin,"explicit default must preserve all binary payload bytes; only recipe revision metadata differs");
    fixed["clay"]["joinFloor"]=json!({"a":0.004,"b":0.004});
    let after=build(&fixed,true);
    let ga=GlbAsset::load(&after.glb).unwrap();
    assert!((0.008..0.015).contains(&gap(&ga,0,0.84)));
    // Root still joined into the trunk; a distant unrelated join has unchanged floor.
    assert_eq!(crossings(&ga,0,0.62,0.002).len(),2);
    let floor=|bone:&str| after.asset.report["clayJoinFloors"].as_array().unwrap().iter().find(|v|v["bone"]==bone).unwrap();
    assert_eq!(floor("a")["rootBlend"],0.04);
    assert_eq!(floor("b")["floor"],0.004);
    assert_eq!(floor("other")["floor"],0.032);
    assert_eq!(floor("other")["explicit"],false);
    // Unrelated surface far from the change is byte-identical on a dense mesh.
    assert_eq!(crossings(&g,0,0.84,-0.398),crossings(&ga,0,0.84,-0.398));
    let game=build(&fixed,false);
    let gg=GlbAsset::load(&game.glb).unwrap();
    for lod in 0..3 { assert!((0.007..0.017).contains(&gap(&gg,lod,0.84))); }
    for bad in [json!({"a":-0.1}),json!({"a":"0"}),json!({"not_a_join":0}),json!(0)] {
        fixed["clay"]["joinFloor"]=bad;
        let result=gb_rig::assemble(&Recipe::from_value(fixed.clone()).unwrap(),&Default::default());
        let e=result.err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert!(d.path.starts_with("/clay/joinFloor"));assert!(d.allowed.is_object());
    }
}


#[test]
fn mirrored_join_floors_follow_renamed_bones() {
    let mut recipe=branches();
    recipe["parts"].as_array_mut().unwrap().remove(1);
    recipe["parts"][0]["mirror"]=json!(true);
    recipe["clay"]["detail"]["gap"]["on"]=json!("a");
    recipe["clay"]["joinFloor"]=json!({"a_L":0.004,"a_R":0.003,"other":0.012});
    let dir=common::scratch("join-floor-rename");
    let source=dir.join("source.json"); let ops=dir.join("ops.json"); let target=dir.join("target.json");
    common::write_json(&source,&recipe);
    common::write_json(&ops,&json!([{"op":"rename","uid":"a","to":"toe"}]));
    common::cli(&["apply",source.to_str().unwrap(),ops.to_str().unwrap(),"--out",target.to_str().unwrap()]).unwrap();
    let renamed=common::read_json(&target);
    assert_eq!(renamed["clay"]["joinFloor"],json!({"toe_L":0.004,"toe_R":0.003,"other":0.012}));
    assert_eq!(renamed["clay"]["detail"]["gap"]["on"],"toe");
    let before=build(&recipe,true); let after=build(&renamed,true);
    // Names and recipe revision change, but mesh, skin and deformation data do not.
    assert!(gb_gltf::Glb::parse(&before.glb).unwrap().bin==gb_gltf::Glb::parse(&after.glb).unwrap().bin);
    let before=GlbAsset::load(&before.glb).unwrap(); let after=GlbAsset::load(&after.glb).unwrap();
    assert!((0.008..0.015).contains(&gap(&before,0,0.84)));
    assert_eq!(gap(&before,0,0.84),gap(&after,0,0.84));
    assert_eq!(crossings(&before,0,0.62,0.002),crossings(&after,0,0.62,0.002));

    // Removing an explicit join is not permission to silently discard its floor.
    // Use the revision-checked topology preview to get all dangling keys before building.
    let mut remove=recipe.clone(); remove["clay"]["detail"]=json!({});
    common::write_json(&source,&remove);
    let rev=common::cli(&["rig","resolve",source.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    common::write_json(&ops,&json!([{"op":"remove","uid":"a"}]));
    let preview=common::cli(&["rig","resolve",source.to_str().unwrap(),"--ops",ops.to_str().unwrap(),"--revision",&rev]).unwrap();
    let edit=&preview;
    assert_eq!(edit["applicable"],false,"{preview}");
    let paths:Vec<_>=edit["diagnostics"].as_array().unwrap().iter().filter_map(|d|d["path"].as_str()).collect();
    assert!(paths.contains(&"/clay/joinFloor/a_L") && paths.contains(&"/clay/joinFloor/a_R"),"{paths:?}");
}
