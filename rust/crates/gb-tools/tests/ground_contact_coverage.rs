//! Real procedural anatomical feet, not synthetic sockets. Surface coverage
//! is independent of the marker and whole-skin measurements.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};

fn fixture(tall: bool, owned: bool) -> Value {
    let mut r = bodies::walker(if tall { "Ground control tall-ankle" } else { "Ground control compact" });
    let i = if tall { 1 } else { 0 };
    let limb = if tall { "hind" } else { "fore" };
    let mut tip = if tall {
        json!({"part":"prims","contactMode":"anatomical","params":{"blend":0.012,
            "contacts":{"heel":[0,-0.047,-0.045],"sole":[0,-0.047,0.025],"toe":[0,-0.047,0.115]},
            "shapes":[{"type":"ellipsoid","center":[0,-0.015,0.035],"radii":[0.055,0.04,0.095]},
                      {"type":"cone","a":[0,0.02,0],"b":[0,0.20,-0.015],"r":[0.047,0.055]}]}})
    } else {
        json!({"part":"prims","contactMode":"anatomical","params":{
            "contacts":{"heel":[0,-0.045,-0.025],"sole":[0,-0.045,0],"toe":[0,-0.045,0.025]},
            "shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.045,0.05,0.065]}]}})
    };
    if owned { tip["params"]["joint"] = json!(true); }
    r["limbs"][i]["tip"] = tip;
    let bone = format!("{limb}_upper_L");
    r["rig"]["constraints"][&bone] = json!({"translation":[[0,0],[-0.18,0],[0,0]]});
    let mut idle = r["motion"]["clips"]["idle"].clone();
    idle["ground"] = json!(true);
    let mut air = idle.clone();
    air["ground"] = json!(false);
    air["loop"] = json!(false);
    r["motion"]["include"] = json!(["idle","sink","air"]);
    r["motion"]["clips"] = json!({"idle":idle,"air":air,"sink":{"from":"rest","length":1,"loop":false,"ground":true,
        "tracks":{(format!("bone:{bone}.translation")):[[0,0,0,0],[0.5,0,-0.12,0],[1,0,0,0]]}}});
    r["expectations"]["clips"] = r["motion"]["include"].clone();
    r
}

fn opts() -> gb_tools::BuildOptions {
    gb_tools::BuildOptions { texture:128, ao_rays:2, triangles:vec![7000,3000], ..Default::default() }
}

fn rows(b: &gb_tools::BuildResult) -> &[Value] {
    b.report["game"]["deformedContacts"].as_array().unwrap()
}

#[test]
fn anatomical_host_proxy_measures_two_real_foot_shapes_without_replacing_markers() {
    for tall in [false,true] {
        let limb = if tall { "hind" } else { "fore" };
        let key = format!("{limb}_L");
        let mut previous = None;
        let mut previous_counts = None;
        for owned in [false,true] {
            let r = Recipe::from_value(fixture(tall,owned)).unwrap();
            let b = gb_tools::build_asset(&r,&opts()).unwrap();
            let (_,l) = b.asset.layout.limbs.iter().find(|(k,_)| k==&key).unwrap();
            let terminal = b.asset.bone_index[l.bones.last().unwrap()];
            let source = if owned { "tipSubtree" } else { "terminalHostProxy" };
            let selected = if owned {
                gb_rig::asset::tip_bones(l,&b.asset.bones,&b.asset.bone_index)
            } else { vec![terminal] };
            assert_eq!(l.tip_bone.is_some(),owned);
            let fitted = &b.report["fittedContacts"][&key];
            assert_eq!(fitted["state"],"measured");
            assert_eq!(fitted["source"],source);
            assert!(fitted["samples"].as_u64().unwrap()>=3);
            // Anatomical anchors must still be exactly the authored positions
            // (ground lift and metre scale are the only transformations).
            let s = b.report["metersPerUnit"].as_f64().unwrap();
            let actual = l.contacts.iter().map(|(k,p)| {
                let name = format!("{key}.{k}");
                let got = b.asset.contacts.iter().find(|(n,_)| n==&name).unwrap().1;
                assert!(len(sub(got,add(scale(*p,s),[0.,b.asset.ground,0.])))<1e-8,"{name}: {got:?}");
                got
            }).collect::<Vec<_>>();
            assert_eq!(actual.len(),3);
            if let Some(anchors) = &previous { assert_eq!(&actual,anchors); }
            previous = Some(actual);
            if !owned {
                assert!(fitted.get("heel").is_none() && fitted.get("toe").is_none());
                assert!(fitted["minimumSurfaceY"].as_f64().unwrap().is_finite());
            }
            // Independently count weighted vertices, including the terminal's
            // tall ankle when applicable. The proxy is not an exact sole.
            let mut counts = vec![];
            for (level,lod) in b.lods.iter().enumerate() {
                let points: Vec<_> = lod.skin_index.chunks_exact(4).zip(lod.skin_weight.chunks_exact(4)).enumerate()
                    .filter(|(_, (j,w))| j.iter().zip(w.iter()).any(|(j,w)| *w>0.5 && selected.contains(&(*j as usize))))
                    .map(|(v,_)| lod.positions[3*v+1] as f64).collect();
                assert!(points.len()>=3);
                counts.push(points.len());
                if tall && !owned {
                    let low = points.iter().copied().fold(f64::INFINITY,f64::min);
                    let high = points.iter().copied().fold(f64::NEG_INFINITY,f64::max);
                    assert!(high-low>0.10,"tall ankle must exercise shared host skin");
                }
                let idle = rows(&b).iter().find(|v|v["limb"]==key && v["lod"]==level && v["clip"]=="idle").unwrap();
                let sink = rows(&b).iter().find(|v|v["limb"]==key && v["lod"]==level && v["clip"]=="sink").unwrap();
                for row in [idle,sink] {
                    assert_eq!(row["state"],"measured");
                    assert_eq!(row["source"],source);
                    assert_eq!(row["vertices"],points.len());
                    assert!(row["maximumMarkerGapM"].as_f64().unwrap().is_finite());
                    assert!(row["samples"].as_u64().unwrap()>=33);
                    assert_eq!(row["blocking"],false);
                }
                assert!(idle["minimumSurfaceYM"].as_f64().unwrap()>=-0.003);
                assert!(sink["minimumSurfaceYM"].as_f64().unwrap() < -0.04);
            }
            if let Some(prior) = &previous_counts { assert_eq!(&counts,prior); }
            previous_counts = Some(counts);
            let glb=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
            let ground=gb_tools::support_measurements::measure(&glb,Some(&r),None).unwrap();
            let (lo,hi)=glb.scene(0,None,0.,false).unwrap().bounds();
            let limit=0.01*(hi[1]-lo[1]).max(0.5*(hi[0]-lo[0]).max(hi[2]-lo[2])).max(1e-6);
            let idle=&ground["clips"]["idle"][&key];
            let sink=&ground["clips"]["sink"][&key];
            // Missing plant intervals are not zero slide; a grounded idle
            // still has a measured sink and an independently measured skin.
            assert_eq!(idle["groundSampled"],true,"{idle}");
            assert!(idle["sink"].as_f64().unwrap()<=limit,"{idle}");
            assert!(idle["slide"].as_f64().is_some_and(|v|v<=limit) ||
                (idle["slide"].is_null() && idle["slideTime"].is_null() && idle["note"].is_string()),"{idle}");
            assert!(sink["slide"].as_f64().is_some_and(|v|v>limit) || sink["sink"].as_f64().is_some_and(|v|v>limit),"{sink}");
            let floor=gb_tools::floor_measurements::measure(&glb,None).unwrap();
            for row in floor["clips"].as_array().unwrap() {
                match row["clip"].as_str().unwrap() {
                    "idle" => assert!(row["thirdDepthM"].as_f64().unwrap()<=0.003,"{row}"),
                    "sink" => assert!(row["thirdDepthM"].as_f64().unwrap()>0.04,"{row}"),
                    _ => {}
                }
            }
            assert!(rows(&b).iter().all(|v|v["clip"]!="air"));
            if !tall && !owned {
                // Simulate the two distinct losses with real asset weights.
                // These edits only touch test-local arrays, never the GLB.
                let mut lod=b.lods[0].clone();
                for (j,w) in lod.skin_index.iter_mut().zip(&mut lod.skin_weight) {
                    if *j as usize==terminal && *w>0.5 { *j=0; }
                }
                let found = gb_game::contacts::measure(&b.asset,std::slice::from_ref(&lod),&b.clips);
                let lost = found.iter().find(|v|v["limb"]==key).unwrap();
                assert_eq!(lost["state"],"unavailable");
                assert_eq!(lost["reason"],"insufficientLodSupport");
                assert!(lost["denseVertices"].as_u64().unwrap()>=3);
                let mut asset=b.asset.clone();
                for (j,w) in asset.skin_index.iter_mut().zip(&mut asset.skin_weight) {
                    if *j as usize==terminal && *w>0.5 { *j=0; }
                }
                let found=gb_game::contacts::measure(&asset,std::slice::from_ref(&lod),&b.clips);
                let missing=found.iter().find(|v|v["limb"]==key).unwrap();
                assert_eq!(missing["reason"],"insufficientDenseSupport");
                assert_eq!(missing["code"],"game.missingSupport");
                assert_eq!(missing["state"],"unavailable");
                assert!(missing["denseVertices"].as_u64().unwrap()<3 && missing["vertices"].as_u64().unwrap()<3);
                assert!(missing.get("fix").is_none());
                let air=b.clips.iter().find(|c|c.name=="air").unwrap();
                for clips in [&[][..],std::slice::from_ref(air)] {
                    let found=gb_game::contacts::measure(&asset,std::slice::from_ref(&lod),clips);
                    assert!(found.iter().all(|v|v["state"]=="notApplicable" && v.get("severity").is_none()));
                }
            }
        }
    }
}

#[test]
fn tip_mesh_never_falls_back_to_its_host() {
    let mut r=fixture(false,false);
    r["limbs"][0]["tip"]["contactMode"]=json!("tipMesh");
    r["limbs"][0]["tip"]["params"]["shapes"]=json!([{"type":"ellipsoid","center":[0,0.10,0],"radii":[0.0005,0.0005,0.0005]}]);
    let r=Recipe::from_value(r).unwrap();
    let err=gb_rig::assemble(&r,&Default::default()).err().expect("tiny buried tipMesh must fail");
    let diag=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(diag.code,"rig.insufficientTipMeshContactVertices");
    assert_eq!(diag.path,"/limbs/0/tip/contactMode");
    assert!(matches!(diag.id.as_str(),"fore_L"|"fore_R"),"{diag:?}");
    assert!(diag.received.as_ref().unwrap().as_u64().unwrap()<3,"{diag:?}");assert_eq!(diag.allowed["minimum"],3);
}
