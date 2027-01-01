//! Broad rigid overlap reuse retains actual witnesses and full clip spans.
mod common;
use common::{cli,scratch,write_json};
use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Target,Track};
use serde_json::{json,Value};
use std::path::Path;

fn file(dir:&Path, morph:bool) -> std::path::PathBuf {
    let mut mesh=MeshData{name:"test_LOD0".into(),regions:Some(vec![]),..Default::default()};
    let mut names:Vec<String>=vec![];
    let mut add=|name:&str, points:[[f32;3];4], joint:u16| {
        let base=(mesh.positions.len()/3) as u32;
        let region=names.len() as u16; names.push(name.into());
        mesh.positions.extend(points.into_iter().flatten());
        mesh.normals.extend([0.,1.,0.].repeat(4));
        mesh.joints.extend([joint,0,0,0].repeat(4));
        mesh.weights.extend([1.,0.,0.,0.].repeat(4));
        mesh.regions.as_mut().unwrap().extend([region;4]);
        mesh.indices.extend([0,2,1,0,1,3,0,3,2,1,2,3].map(|i| base+i));
    };
    let tetra=|x:f32,y:f32,z:f32,d:f32| [[x,y,z],[x+d,y,z],[x,y+d,z],[x,y,z+d]];
    add("outer",tetra(0.,0.,0.,0.6),1);
    add("inner",tetra(0.1,0.1,0.1,0.075),1);
    // Exact shared point and same bone: no shortcut for shared skin.
    add("shared",[[0.,0.,0.],[-0.16,0.,0.],[0.,-0.12,0.],[0.,0.,-0.14]],1);
    add("other",tetra(2.,0.,0.,0.1),2);
    if morph {
        let mut moves=vec![0.;mesh.positions.len()];
        for v in moves[12..24].chunks_exact_mut(3) {v[0]=0.8;}
        mesh.targets.push(Target{name:"slide".into(),positions:moves,normals:vec![0.;mesh.normals.len()]});
    }
    let joints=vec![
        Joint{name:"root".into(),parent:None,rest:[0.;3]},
        Joint{name:"moving".into(),parent:Some(0),rest:[0.;3]},
        Joint{name:"other".into(),parent:Some(0),rest:[0.;3]},
    ];
    let times=vec![0.,0.5,1.];
    let bytes=Document{scene_name:"test".into(),joints,meshes:vec![mesh],
        material:Material::Clay{name:"clay".into(),roughness:0.8},
        animations:vec![Animation{name:"act".into(),tracks:vec![Track{joint:1,times:times.clone(),
            channel:Channel::Translation(vec![[0.;3],[0.,0.2,0.],[0.,0.4,0.]])},
            Track{joint:1,times:times.clone(),channel:Channel::Rotation(vec![[0.,0.,0.,1.],[0.,0.38268343,0.,0.9238795],[0.,0.70710677,0.,0.70710677]])}],
            extras:None,weights:morph.then(||(times,vec![0.,0.5,1.]))}],
        scene_extras:Some(json!({"regions":names,"builtOnto":[],"metersPerUnit":1,"lods":[{"name":"test_LOD0"}]}))}.to_glb().unwrap();
    let path=dir.join(if morph {"morph.glb"} else {"rigid.glb"});std::fs::write(&path,bytes).unwrap();path
}
fn pair<'a>(report:&'a Value,a:&str,b:&str)->Option<&'a Value> {
    report["pairs"].as_array().unwrap().iter().chain(report["estimates"].as_array().into_iter().flatten())
        .find(|p|p["between"]==json!([a,b])||p["between"]==json!([b,a]))
}

#[test]
fn rigid_overlap_reuse_spans_full_clip_and_keeps_actual_witness() {
    let dir=scratch("touch-rigid");let path=file(&dir,false);let p=path.to_str().unwrap();
    let broad=cli(&["motion","touch",p]).unwrap();
    let row=pair(&broad,"outer","inner").expect("contained rigid overlap is present");
    assert_eq!(row["rigidSamples"],3,"{broad}");
    assert_eq!(broad["lods"][0]["coverage"][0]["rigidPairs"],1);
    assert_eq!(row["spans"][0]["from"],0.);
    assert_eq!(row["spans"][0]["to"],1.);
    assert_eq!(row["times"],3);
    assert_eq!(broad["lods"][0]["coverage"][0]["keysAndMiddles"],5);
    assert!(row["atRestM"].as_f64().unwrap()>0. && row["depthChangeFromRestM"].as_f64().unwrap().abs()<0.000011,"{row}");
    assert!(row["worst"]["places"].is_array());
    assert!(pair(&broad,"outer","shared").is_none_or(|r|r["rigidSamples"].is_null()));
    let named=cli(&["motion","touch",p,"--between","outer,inner"]).unwrap();
    let exact=pair(&named,"outer","inner").unwrap();
    assert!(exact["rigidSamples"].is_null());
    let depth=|r:&Value|r["worst"]["depthM"].as_f64().unwrap();
    assert!((depth(row)-depth(exact)).abs()<=0.000011);
    assert_eq!(row["spans"][0]["from"],exact["spans"][0]["from"]);
    assert_eq!(row["spans"][0]["to"],exact["spans"][0]["to"]);
    let t=row["worst"]["time"].as_f64().unwrap().to_string();
    let at=cli(&["motion","touch",p,"--between","outer,inner","--from",&t,"--to",&t]).unwrap();
    assert_eq!(row["worst"]["places"],pair(&at,"outer","inner").unwrap()["worst"]["places"]);
    let mut recipe=gb_tools::ops::new_recipe("rigid-intent","blank").unwrap();
    recipe["motion"]["clips"]=json!({"act":{"from":"rest","length":1}});
    recipe["motion"]["touches"]=json!([{"between":["outer","inner"],"as":"clear","gap":0.2}]);
    let r=dir.join("intent.json");write_json(&r,&recipe);
    let intended=cli(&["motion","touch",p,"--recipe",r.to_str().unwrap()]).unwrap();
    assert!(pair(&intended,"outer","inner").unwrap()["rigidSamples"].is_null());
}

#[test]
fn shape_motion_disables_rigid_reuse() {
    let dir=scratch("touch-rigid-morph");let path=file(&dir,true);
    let broad=cli(&["motion","touch",path.to_str().unwrap()]).unwrap();
    assert!(broad["lods"][0]["coverage"][0]["rigidPairs"].is_null());
    let row=pair(&broad,"outer","inner").expect("initial overlap remains");
    assert!(row["rigidSamples"].is_null());
    assert!(row["spans"][0]["to"].as_f64().unwrap()<1.);
}
