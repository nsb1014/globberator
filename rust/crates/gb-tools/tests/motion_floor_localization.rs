//! #280: a global floor finding can contain more than one affected chain.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

fn fixture(two_feet: bool) -> Value {
    let mut r = bodies::walker(if two_feet { "Two hind feet" } else { "Four feet" });
    if two_feet {
        r["limbs"].as_array_mut().unwrap().retain(|l| l["uid"] == "hind");
    }
    r["scale"] = json!({"measure":"height","meters":0.5});
    let limb = if two_feet { "hind" } else { "fore" };
    let (l, rgt) = (format!("{limb}_paw_L"), format!("{limb}_paw_R"));
    for bone in [&l, &rgt] {
        r["rig"]["constraints"][bone] = json!({"translation":[[0,0],[-0.2,0],[0,0]]});
    }
    let clip = |left: f64, right: f64, ground: bool| json!({
        "from":"rest","length":1,"loop":false,"ground":ground,"tracks":{
            (format!("bone:{l}.translation")):[[0,0,0,0],[0.5,0,left,0],[1,0,0,0]],
            (format!("bone:{rgt}.translation")):[[0,0,0,0],[0.5,0,right,0],[1,0,0,0]]
        }
    });
    // Independent QA's two-hind-foot repro on the walker: exact tracks,
    // unequal depths, deeper-only repair and controls. The four-leg body
    // sinks the front pair farther to account for its different rest height.
    let (left,right) = if two_feet { (-0.06,-0.03) } else { (-0.12,-0.08) };
    let clips = json!({"both":clip(left,right,true),"right":clip(0.,right,true),
        "left":clip(left,0.,true),"stand":clip(0.,0.,true),"air":clip(left,right,false)});
    r["motion"] = json!({"fps":10,"clips":clips,"include":["both","right","left","stand","air"]});
    r["expectations"]["clips"] = r["motion"]["include"].clone();
    r
}

fn floor<'a>(report: &'a Value, name: &str) -> Vec<&'a Value> {
    report["findings"].as_array().into_iter().flatten().filter(|r|
        r["clip"] == name && (r["kind"] == "keyPenetration" || r["kind"] == "betweenKeyCrossing")).collect()
}

fn group(bone: &str, limb: &str) -> String {
    if bone.starts_with(&format!("{limb}_")) {
        for side in ["L","R"] {
            if bone.ends_with(&format!("_{side}")) { return format!("{limb}_{side}"); }
        }
    }
    bone.to_owned()
}

// Independent proof: read raw GLB skin, weights, inverse binds and exported
// animation keys using the shared test reader, not the audit's floor scan.
fn check_export(path: &Path, clip: &str, f: &Value, threshold: f64, limb: &str) {
    let mesh = glb_skinned(path);
    let lod = &mesh.meshes[0];
    let keys = glb_clip_times(path, clip);
    let mut worst = BTreeMap::<String,(f64,usize)>::new();
    let mut global = (f64::INFINITY, 0., 0);
    let mut affected_keys = Vec::new();
    for t in keys {
        let pose = glb_world_at(path, Some(clip), t);
        let mut low = BTreeMap::<String,f64>::new();
        let mut best = (f64::INFINITY, 0);
        for (i, (js, ws)) in lod.joints.iter().zip(&lod.weights).enumerate() {
            let y = mesh.posed(lod,i,&pose)[1];
            if y < best.0 { best = (y,i); }
            if y >= -threshold { continue; }
            let k = (0..4).max_by(|&a,&b| ws[a].total_cmp(&ws[b])).unwrap();
            let chain = group(&mesh.joints[js[k]],limb);
            low.entry(chain).and_modify(|v| *v=v.min(y)).or_insert(y);
        }
        if best.0 < -threshold {
            affected_keys.push(t);
            if best.0 < global.0 { global=(best.0,t,best.1); }
        }
        for (chain,y) in low {
            let row=worst.entry(chain).or_insert((y,0));
            row.0=row.0.min(y); row.1+=1;
        }
    }
    assert_eq!(f["kind"],"keyPenetration");
    assert_eq!(f["keys"].as_u64().unwrap() as usize,affected_keys.len());
    let near = |a:f64,b:f64| assert!((a-b).abs()<0.000011,"{a} != {b}");
    near(f["interval"][0].as_f64().unwrap(),affected_keys[0]);
    near(f["interval"][1].as_f64().unwrap(),*affected_keys.last().unwrap());
    near(f["depth"].as_f64().unwrap(),-global.0);
    let rows=f["affectedChains"].as_array().unwrap();
    assert_eq!(rows.len(),worst.len(),"{rows:?} {worst:?}");
    for row in rows {
        let chain=row["chain"].as_str().unwrap();
        let (y,count)=worst[chain];
        near(row["depth"].as_f64().unwrap(),-y);
        assert_eq!(row["keys"].as_u64().unwrap() as usize,count);
        let t=row["worstKey"].as_f64().unwrap();
        let pose=glb_world_at(path,Some(clip),t);
        let v=row["vertex"].as_u64().unwrap() as usize;
        let k=(0..4).max_by(|&a,&b| lod.weights[v][a].total_cmp(&lod.weights[v][b])).unwrap();
        assert_eq!(row["bone"],mesh.joints[lod.joints[v][k]]);
        assert_eq!(group(row["bone"].as_str().unwrap(),limb),chain);
        near(mesh.posed(lod,v,&pose)[1],y);
    }
}

#[test]
fn floor_findings_localize_both_feet_without_changing_global_runs() {
    for two_feet in [true,false] {
        let dir=scratch(if two_feet {"floor-two"} else {"floor-four"});
        let recipe=dir.join("body.json");
        write_json(&recipe,&fixture(two_feet));
        let out=dir.join("game");
        let built=cli(&["build",recipe.to_str().unwrap(),"--out",out.to_str().unwrap(),
            "--lods","12000,6000,2400","--texture","128"]).unwrap();
        let path=std::path::PathBuf::from(built["glb"].as_str().unwrap());
        let saved=dir.join("floor.json");
        let report=cli(&["motion","audit",path.to_str().unwrap(),"--recipe",recipe.to_str().unwrap(),"--out",saved.to_str().unwrap()]).unwrap();
        let detail=read_json(&saved);
        assert_eq!(report["detailFile"],json!(saved.to_str().unwrap()));
        assert!(detail.get("detailFile").is_none());
        // All shared facts remain unchanged. Only the explicit file retains
        // the additional per-clip bone-distance tables.
        let mut reply_shared=report.clone();
        reply_shared.as_object_mut().unwrap().remove("detailFile");
        let mut detail_shared=detail.clone();
        for clip in detail_shared["clips"].as_array_mut().unwrap() {
            clip.as_object_mut().unwrap().remove("boneDistances");
        }
        assert_eq!(reply_shared,detail_shared);

        // Independently derive the largest absolute deviation from the
        // per-clip extrema, matching actual exported node identity, not names.
        let clips=detail["clips"].as_array().unwrap();
        let compact=report["boneDistances"]["rows"].as_array().unwrap();
        assert!(!compact.is_empty(),"authored paw translations must change bone lengths");
        let mut seen=std::collections::BTreeSet::new();
        let absolute_change=|row:&Value| {
            let rest=row["rest"].as_f64().unwrap();
            (row["shortest"].as_f64().unwrap()-rest).abs()
                .max((row["longest"].as_f64().unwrap()-rest).abs())
        };
        for row in compact {
            let node=row["node"].as_u64().unwrap();
            assert!(seen.insert(node),"duplicate compact bone node {node}");
            let mut greatest=0.0_f64;
            let mut selected=None;
            for clip in clips {
                for candidate in clip["boneDistances"]["rows"].as_array().into_iter().flatten() {
                    if candidate["node"]!=node {continue;}
                    greatest=greatest.max(absolute_change(candidate));
                    if row["clip"]==clip["clip"] {
                        assert!(selected.is_none(),"duplicate detailed bone node {node}");
                        selected=Some((clip,candidate));
                    }
                }
            }
            let (clip,chosen)=selected.expect("compact bone and clip absent from detail");
            for field in ["node","parentNode","bone","parent","rest","shortest","shortestAt","longest","longestAt"] {
                assert_eq!(row[field],chosen[field],"{field}: {row}");
            }
            assert_eq!(row["samples"],clip["boneDistances"]["samples"]);
            assert!((absolute_change(chosen)-greatest).abs()<1e-12,"{row}");
            assert!((row["largestChange"].as_f64().unwrap()-greatest).abs()<1e-12,"{row}");
            let rest=chosen["rest"].as_f64().unwrap();
            if rest>0. {
                assert!((row["changePercent"].as_f64().unwrap()-100.*greatest/rest).abs()<1e-9,"{row}");
            } else {assert!(row["changePercent"].is_null());}
            assert!(["shortest","longest"].iter().any(|end| {
                let at=format!("{end}At");
                row["largestAt"]==chosen[at.as_str()]
                    && ((chosen[*end].as_f64().unwrap()-rest).abs()-greatest).abs()<1e-12
            }),"{row}");
        }
        let threshold=report["tolerance"]["crossing"].as_f64().unwrap();
        assert!(report.get("clean").is_none());
        let limb=if two_feet {"hind"} else {"fore"};
        let a=format!("{limb}_L");
        let b=format!("{limb}_R");
        for (name,expected) in [("both",vec![a.as_str(),b.as_str()]),("left",vec![a.as_str()]),("right",vec![b.as_str()])] {
            let hits=floor(&report,name);
            assert_eq!(hits.len(),1,"{name}: {hits:?}");
            let f=hits[0];
            let rows=f["affectedChains"].as_array().unwrap();
            let got:Vec<_>=rows.iter().map(|r|r["chain"].as_str().unwrap()).collect();
            assert_eq!(got,expected,"{name}: {f}");
            assert_eq!(f["chain"],expected[0]);
            assert_eq!(f["depth"],rows[0]["depth"]);
            assert_eq!(f["bone"],rows[0]["bone"]);
            assert_eq!(f["vertex"],rows[0]["vertex"]);
            assert_eq!(f["worstKey"],rows[0]["worstKey"]);
            check_export(&path,name,f,threshold,limb);
        }
        assert!(floor(&report,"stand").is_empty());
        assert!(floor(&report,"air").is_empty());
        assert_eq!(report["findings"].as_array().unwrap().iter().filter(|row| row["kind"]=="keyPenetration").count(),3);
        assert!(report.get("counts").is_none());
        assert!(report["clips"].as_array().unwrap().iter().all(|c| c.get("findings").is_none()));
        // The no-recipe fallback keeps actual known bone names, not guessed
        // chain names. A deliberately higher threshold suppresses everything.
        let bare=cli(&["motion","audit",path.to_str().unwrap(),"--clips","both"]).unwrap();
        let hit=floor(&bare,"both")[0];
        assert!(hit["affectedChains"].as_array().unwrap().iter().all(|r| r["chain"]==r["bone"] && r["bone"].is_string()));
        assert_eq!(hit["depth"],floor(&report,"both")[0]["depth"]);
        let asset=gb_render::scene::GlbAsset::load(&std::fs::read(&path).unwrap()).unwrap();
        let tol=gb_tools::motion_audit::Tolerance { crossing:1., ..Default::default() };
        let high=gb_tools::motion_audit::audit(&asset,None,Some(vec!["both".into()]),&tol).unwrap();
        assert!(floor(&high,"both").is_empty());
        // Raw signed surface witnesses do not disappear with the threshold.
        assert_eq!(bare["clips"][0]["floorSurface"],high["clips"][0]["floorSurface"]);
        let surface=&report["clips"].as_array().unwrap().iter().find(|c|c["clip"]=="both").unwrap()["floorSurface"];
        assert!(surface["samples"].as_u64().unwrap()>0);
        let skin=glb_skinned(&path);
        for row in surface["rows"].as_array().unwrap().iter().filter(|r|r["chain"]==a.as_str()||r["chain"]==b.as_str()) {
            let time=row["time"].as_f64().unwrap();
            let vertex=row["vertex"].as_u64().unwrap() as usize;
            let pose=glb_world_at(&path,Some("both"),time);
            let y=skin.posed(&skin.meshes[0],vertex,&pose)[1];
            assert!((row["minimumYM"].as_f64().unwrap()-y).abs()<0.000011,"{row}");
            assert!((row["depthM"].as_f64().unwrap()-(-y).max(0.)).abs()<0.000011,"{row}");
        }
        assert!(surface["rows"].as_array().unwrap().iter().any(|r|r["chain"]==a.as_str()&&r["minimumYM"].as_f64().unwrap()<0.));
        assert!(surface["rows"].as_array().unwrap().iter().any(|r|r["chain"]==b.as_str()&&r["minimumYM"].as_f64().unwrap()<0.));
        if two_feet {
            // An unskinned primitive is still measured by the whole-surface
            // floor check. The new row must not invent skin ownership.
            let mut glb=asset.glb;
            let (node_id,node)=glb.json["nodes"].as_array().unwrap().iter().enumerate()
                .find(|(_,n)| n.get("mesh").is_some()).unwrap();
            let mesh_id=node["mesh"].as_u64().unwrap() as usize;
            let node=glb.json["nodes"][node_id].as_object_mut().unwrap();
            node.remove("skin");
            node.insert("translation".into(),json!([0,-0.1,0]));
            for p in glb.json["meshes"][mesh_id]["primitives"].as_array_mut().unwrap() {
                let attrs=p["attributes"].as_object_mut().unwrap();
                attrs.remove("JOINTS_0"); attrs.remove("WEIGHTS_0");
            }
            let naked=gb_render::scene::GlbAsset::from_glb(glb).unwrap();
            let unknown=gb_tools::motion_audit::audit(&naked,None,Some(vec!["stand".into()]),&Default::default()).unwrap();
            let hits=floor(&unknown,"stand");
            assert_eq!(hits.len(),1,"{hits:?}");
            let rows=hits[0]["affectedChains"].as_array().unwrap();
            assert_eq!(rows.len(),1);
            assert!(rows[0]["chain"].is_null() && rows[0]["bone"].is_null());
            assert_eq!(rows[0]["depth"],hits[0]["depth"]);
            assert_eq!(rows[0]["keys"],hits[0]["keys"]);
        }
    }
}

#[test]
fn midpoint_rows_do_not_create_crossings_at_already_failed_keys() {
    // Same known authored kick as the existing motion_v7 audit regression.
    let mut r=authored_bodies::six_legs("Floor midpoint control");
    for limb in r["limbs"].as_array_mut().unwrap().iter_mut().filter(|l|l["uid"]!="tail") {
        let spans:Vec<gb_core::math::V3>=serde_json::from_value(limb["segments"].clone()).unwrap();
        limb["articulation"]["joints"]=json!(spans.windows(2).map(|w| {
            let n=gb_core::math::cross(w[0],w[1]);
            json!({"axis":gb_core::math::norm(n),"bend":[0,150]})
        }).collect::<Vec<_>>());
    }
    r["motion"]=json!({"fps":4,"include":["kick"],"clips":{"kick":{
        "from":"rest","ground":true,"length":1., "ops":[
        {"id":"straight","op":"extend","limb":"middle_L","amount":1},
        {"id":"swing","op":"oscillate","chain":"bone:middle_upper_L","axis":"pitch","amp":70,"cycles":2,"phase":0.25}]
    }}});
    r["expectations"]["clips"]=json!(["kick"]);
    let dir=scratch("floor-midpoint");
    for fps in [4,30] {
        r["motion"]["fps"]=json!(fps);
        let recipe=dir.join(format!("kick-{fps}.json"));
        write_json(&recipe,&r);
        let out=dir.join(format!("game-{fps}"));
        let built=cli(&["build",recipe.to_str().unwrap(),"--out",out.to_str().unwrap(),
            "--lods","6000,3000,1200","--texture","128"]).unwrap();
        let path=std::path::PathBuf::from(built["glb"].as_str().unwrap());
        let report=cli(&["motion","audit",path.to_str().unwrap(),"--recipe",recipe.to_str().unwrap()]).unwrap();
        let hits=floor(&report,"kick");
        assert!(!hits.is_empty(),"{report}");
        for hit in hits {
            let rows=hit["affectedChains"].as_array().unwrap();
            let middle=rows.iter().find(|r|r["chain"]=="middle_L").unwrap();
            if fps==4 {
                assert_eq!(hit["kind"],"betweenKeyCrossing");
                assert_eq!(middle["samples"],1);
                assert!(middle.get("keys").is_none());
                let t=(hit["interval"][0].as_f64().unwrap()+hit["interval"][1].as_f64().unwrap())/2.;
                assert_eq!(middle["worstTime"],json!(t));
                let skin=glb_skinned(&path);
                let lod=&skin.meshes[0];
                let v=middle["vertex"].as_u64().unwrap() as usize;
                let pose=glb_world_at(&path,Some("kick"),t);
                assert!((skin.posed(lod,v,&pose)[1]+middle["depth"].as_f64().unwrap()).abs()<0.000011);
            } else {
                assert_eq!(hit["kind"],"keyPenetration");
                assert!(middle["keys"].as_u64().unwrap()>0);
            }
        }
    }
}


#[test]
fn spineless_floor_and_hinge_findings_use_declared_chain_not_guessed_bones() {
    // A custom support is identified by actual heel/toe contacts on the tip
    // of its joint tree. A separate ornament with clay is not a support.
    let mut raw = json!({"format":"globberator.recipe","name":"spineless-audit",
        "body":star(4,false),"clay":{"voxel":0.018},"scale":{"metersPerUnit":1.0},
        "skeleton":{"joints":[
            {"id":"pedicle","parent":"core","at":[0.12,-0.035,0.10],"radius":0.052},
            {"id":"knee","parent":"pedicle","at":[0.035,-0.135,0],"radius":0.047},
            {"id":"shoe","parent":"knee","at":[-0.025,-0.12,0.015],"radius":0.048,
                "contacts":{"heel":[0,-0.048,-0.025],"sole":[0,-0.048,0],"toe":[0,-0.048,0.025]}},
            {"id":"ornament","parent":"core","at":[-0.25,0.10,0],"radius":0.075}
        ]},
        "rig":{"constraints":{
            "pedicle":{"translation":[[0,0],[-0.7,0],[0,0]]},
            "ornament":{"translation":[[0,0],[-0.8,0],[0,0]]},
            "knee":{"type":"hinge","axis":[0,0,1],"min":-60,"max":0}
        }}});
    let sink = |bone: &str, y: f64| json!({"from":"rest","length":1,"ground":true,
        "tracks":{(format!("bone:{bone}.translation")):[[0,0,0,0],[0.5,0,y,0],[1,0,0,0]]}});
    raw["motion"] = json!({"fps":4,"clips":{
        "support_sink":sink("pedicle",-0.7), "ornament_sink":sink("ornament",-0.8),
        "stand":{"from":"rest","length":1,"ground":true,"tracks":{}},
        "bend":{"from":"rest","length":1,"ground":false,
            "tracks":{"bone:knee.rotation":[[0,0,0,0],[0.5,0,0,-5],[1,0,0,0]]}}
    }});
    let recipe = gb_core::Recipe::from_value(raw).unwrap();
    let built = gb_tools::build_asset(&recipe,&gb_tools::BuildOptions{
        triangles:vec![6000],texture:64,ao_rays:4,..Default::default()
    }).unwrap();
    assert!(built.asset.layout.spine.is_none());
    assert!(built.asset.layout.limbs.is_empty());
    let declared = built.asset.layout.skeleton.support_chains();
    assert_eq!(declared.len(),1);
    assert_eq!(declared[0].iter().map(|j|j.name.as_str()).collect::<Vec<_>>(),["pedicle","knee","shoe"]);

    let dir = scratch("floor-spineless-chain");
    let path = dir.join("core.glb");
    std::fs::write(&path,&built.glb).unwrap();
    let glb = gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    let report = gb_tools::motion_audit::audit(&glb,Some(&recipe),None,&Default::default()).unwrap();
    let bare = gb_tools::motion_audit::audit(&glb,None,Some(vec!["support_sink".into(),"ornament_sink".into()]),&Default::default()).unwrap();
    assert!(floor(&report,"stand").is_empty());
    assert!(!report["findings"].as_array().unwrap().iter().any(|f|
        f["clip"]=="bend" && (f["kind"]=="jointLimit" || f["kind"]=="reversedAxis")),"clean authored hinge: {report}");
    let threshold = report["tolerance"]["crossing"].as_f64().unwrap();

    // Independently evaluate the real exported skin at the deliberately low
    // key; require witnesses owned by an interior chain bone and the ornament.
    let skin = glb_skinned(&path);
    let lod = &skin.meshes[0];
    let below = |clip: &str| {
        let pose = glb_world_at(&path,Some(clip),0.5);
        lod.joints.iter().zip(&lod.weights).enumerate().filter_map(|(v,(js,ws))| {
            if skin.posed(lod,v,&pose)[1] >= -threshold { return None; }
            let k=(0..4).max_by(|&a,&b|ws[a].total_cmp(&ws[b])).unwrap();
            Some(skin.joints[js[k]].clone())
        }).collect::<std::collections::BTreeSet<_>>()
    };
    let owned = below("support_sink");
    assert!(owned.contains("pedicle") || owned.contains("knee"),"interior skin witnesses: {owned:?}");
    assert!(below("ornament_sink").contains("ornament"));

    let affected = |report: &Value, clip: &str, chain: &str| floor(report,clip).iter()
        .any(|f|f["affectedChains"].as_array().unwrap().iter().any(|r|r["chain"]==chain));
    assert!(affected(&report,"support_sink","shoe"),"{report}");
    assert!(!affected(&report,"support_sink","pedicle") && !affected(&report,"support_sink","knee"),"{report}");
    assert!(affected(&bare,"support_sink","pedicle") || affected(&bare,"support_sink","knee"),"{bare}");
    let ornament = floor(&report,"ornament_sink");
    assert!(ornament.iter().any(|f|f["affectedChains"].as_array().unwrap().iter()
        .any(|r|r["chain"]=="ornament" && r["bone"]=="ornament")),"{report}");
    assert!(affected(&bare,"ornament_sink","ornament"));
    for clip in report["clips"].as_array().unwrap() {
        assert!(clip["supports"].get("ornament").is_none(),"decorative bone is not a foot: {clip}");
    }

    // Also seed a wrong emitted rotation on the declared interior hinge.
    // This changes playback, not the recipe's joint authority or bind pose.
    let mut faulty = gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    let node = faulty.glb.json["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="knee").unwrap();
    let animation = faulty.glb.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="bend").unwrap();
    let channel = animation["channels"].as_array().unwrap().iter().find(|c|c["target"]["node"]==node && c["target"]["path"]=="rotation").unwrap();
    let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
    let acc = &faulty.glb.json["accessors"][sampler["output"].as_u64().unwrap() as usize];
    let view = &faulty.glb.json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let count = acc["count"].as_u64().unwrap() as usize;
    let q = gb_core::quat_axis_angle([0.,0.,1.],130f64.to_radians()).map(|x|x as f32);
    for frame in faulty.glb.bin[start..start+count*16].chunks_exact_mut(16) {
        for (to,v) in frame.chunks_exact_mut(4).zip(q) { to.copy_from_slice(&v.to_le_bytes()); }
    }
    let hinge = gb_tools::motion_audit::audit(&faulty,Some(&recipe),Some(vec!["bend".into()]),&Default::default()).unwrap();
    assert!(hinge["findings"].as_array().unwrap().iter().any(|f|
        (f["kind"]=="jointLimit" || f["kind"]=="reversedAxis") && f["chain"]=="shoe" && f["joint"]=="knee"),"{hinge}");
    let _ = std::fs::remove_dir_all(dir);
}
