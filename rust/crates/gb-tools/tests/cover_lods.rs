//! Cover geometry: inspect the exported mesh, not only authoring metadata.
mod common;
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use gb_tools::{build_asset, BuildOptions};
use serde_json::json;

fn sample(count: usize) -> serde_json::Value {
    let mut r=common::blank(&[[0.5,-0.45,0.15,0.16],[0.5,-0.1,0.2,0.18],[0.5,0.3,0.17,0.15],[0.5,0.55,0.1,0.1]],
        &["tail","belly","chest","head"]);
    common::intent(&mut r,"belly",common::swing([0.,0.,1.],[0.,1.,0.],35.,[-30.,30.]));
    common::clip(&mut r,json!({"bone:belly.rotation":common::press(0.,20.,0.)}));
    r["cover"]=json!({"sample":{"params":{"shapes":[{"type":"plate","length":0.03,"width":0.008,"segments":[2,2]}]},
        "on":"body","spacing":0.025,"count":count,"seed":3}});
    r
}

#[test]
fn covered_try_and_build_preserve_density_and_nested_posed_attachments() {
    let raw=sample(96);
    let recipe=Recipe::from_value(raw.clone()).unwrap();
    let opts=BuildOptions{voxel:Some(0.018),triangles:vec![5000,2500,1300],texture:256,ao_rays:1,uncached:true,..Default::default()};
    let lower_count=build_asset(&Recipe::from_value(sample(24)).unwrap(),&BuildOptions{dense:true,..opts.clone()}).unwrap();
    let b=build_asset(&recipe,&opts).unwrap();
    assert!(b.asset.cover.len()>lower_count.asset.cover.len());
    let glb=GlbAsset::load(&b.glb).unwrap();
    let clip=b.clips.iter().find(|c|c.name=="press").unwrap();
    let host=b.asset.cover[0].vertices.start;
    let p=|v:usize| [0,1,2].map(|k|b.asset.positions[3*v+k] as f64);
    let mut retained=vec![true;b.asset.cover.len()];
    for (level,l) in b.lods.iter().enumerate() {
        assert!(l.indices.len()/3<=opts.triangles[level]);
        let mut now=vec![0usize;b.asset.cover.len()];
        let mut host_ix=vec![];
        for t in l.indices.chunks_exact(3) {
            let v=l.source[t[0] as usize] as usize;
            if v<host {host_ix.extend_from_slice(t);continue;}
            let i=b.asset.cover.partition_point(|c|c.vertices.end<=v);
            assert!(t.iter().all(|&j|b.asset.cover[i].vertices.contains(&(l.source[j as usize] as usize))));
            assert!(retained[i]);now[i]+=1;
        }
        retained=now.iter().map(|&v|v!=0).collect();
        let selected:Vec<_>=b.asset.cover.iter().zip(&now).filter(|(_,n)|**n>0).collect();
        assert!(!selected.is_empty());
        for (c,n) in &selected {assert_eq!(**n,c.indices.len()/3);}
        assert!(selected.iter().any(|(c,_)|c.root[0]<0.) && selected.iter().any(|(c,_)|c.root[0]>0.));
        for step in 0..=8 {
            let t=clip.duration*step as f64/8.;
            let m=glb.scene(level,Some("press"),t,false).unwrap().meshes.remove(0);
            assert_eq!(m.positions.len(),l.positions.len());
            let tree=gb_core::bvh::Bvh::new(&m.positions,&host_ix);
            let (basis,position)=gb_motion::pose_at(&b.asset,Some(clip),t);
            let skin=|v:usize,q:V3| -> V3 {
                let mut out=[0.;3];
                for k in 4*v..4*v+4 {
                    let j=b.asset.skin_index[k] as usize;
                    let d=sub(q,b.asset.bones[j].rest);
                    let mat=&basis[j];
                    let q=[0,1,2].map(|a|position[j][a]+mat[a]*d[0]+mat[a+3]*d[1]+mat[a+6]*d[2]);
                    out=add(out,scale(q,b.asset.skin_weight[k] as f64));
                }
                out
            };
            for (c,_) in &selected {
                let root=[0,1,2].map(|k|(0..3).map(|j|p(c.host[j])[k]*c.barycentric[j]).sum::<f64>());
                let posed=skin(c.vertices.start,root);
                let reach=c.vertices.clone().map(|v|len(sub(p(v),root))).fold(0.,f64::max);
                let hit=tree.closest(posed,reach+0.02,|_,_|true).expect("posed root near real host triangles");
                let gap=len(sub(posed,hit.point));
                println!("lod {level} time {t:.3} gap {gap:.5} reach {reach:.5}");
                // Verify the sampled exported positions use the source vertex mapping.
                let vi=l.source.iter().position(|&v|v as usize==c.vertices.start).unwrap_or_else(||l.source.iter().position(|&v|c.vertices.contains(&(v as usize))).unwrap());
                let expected=skin(l.source[vi] as usize,p(l.source[vi] as usize));
                let actual=[0,1,2].map(|k|m.positions[3*vi+k] as f64);
                assert!(len(sub(expected,actual))<1e-5,"export mapping changed");
                // This deliberately generous bound is a regression fixture, not an authoring rule.
                assert!(gap<reach+0.02);
            }
        }
    }
    let dir=common::scratch("cover-try");
    let recipe_path=dir.join("cover.json");
    common::write_json(&recipe_path,&raw);
    let out=dir.join("try");
    let preview=common::cli(&["try",recipe_path.to_str().unwrap(),"--clip","press","--frames","3","--views","front,side","--size","320x240","--out",out.to_str().unwrap()]).unwrap();
    let preview_count=preview["cover"]["pieces"].as_u64().unwrap() as usize;
    let built_count=b.asset.cover.len();
    println!("capped cover: try {preview_count} build {built_count}");
    assert!(preview_count.abs_diff(built_count) <= (built_count/10).max(2));

}

#[test]
fn uncapped_spacing_density_stays_close_in_coarse_try_and_full_build() {
    let mut raw=sample(512);
    raw["cover"]["sample"]["spacing"]=json!(0.12);
    raw["clay"]["voxel"]=json!(0.018);
    let recipe=Recipe::from_value(raw.clone()).unwrap();
    let b=build_asset(&recipe,&BuildOptions{dense:true,anim:false,..Default::default()}).unwrap();
    let count=b.asset.cover.len();
    assert!(count>0 && count<512,"spacing rather than the count cap must determine density: {count}");
    let dir=common::scratch("cover-spacing-density");
    let path=dir.join("recipe.json");common::write_json(&path,&raw);
    let out=dir.join("try");
    let p=common::cli(&["try",path.to_str().unwrap(),"--views","front,side","--size","320x240","--out",out.to_str().unwrap()]).unwrap();
    let preview=p["cover"]["pieces"].as_u64().unwrap() as usize;
    println!("uncapped cover density: try {preview} build {count}");
    assert!(preview.abs_diff(count) <= (count/10).max(2),"coarse and full surface spacing count: {preview} vs {count}");
}

#[test]
fn default_full_coat_and_explicit_default_numbers_are_distinct() {
    let mut raw=sample(192);
    // Enough authored triangles that the explicit numbers visibly select
    // fewer pieces than the default full coat, on the same dense body.
    raw["cover"]["sample"]["params"]["shapes"][0]["segments"]=json!([12,12]);
    let dir=common::scratch("cover-default-vs-explicit-lods");
    let path=dir.join("recipe.json");
    common::write_json(&path,&raw);
    let default_out=dir.join("default");
    let explicit_out=dir.join("explicit");
    let automatic=common::cli(&["build",path.to_str().unwrap(),"--out",default_out.to_str().unwrap(),
        "--texture","1024","--ao-rays","1","--no-anim"]).unwrap();
    let all=automatic["cover"]["pieces"].as_u64().unwrap();
    let rows=automatic["cover"]["lods"].as_array().unwrap();
    assert_eq!(rows.len(),3);
    assert!(all>0);
    assert_eq!(rows[0]["retainedPieces"],all,"default LOD0 has the full coat: {automatic}");
    assert_eq!(rows[0]["omittedPieces"],0);
    assert!(automatic["lods"][0].as_u64().unwrap()>20_000);
    for (row,share) in rows[1..].iter().zip([40u64,15]) {
        let intended=(all*share+50)/100;
        assert_eq!(row["retainedPieces"],intended,"default density share: {row}");
        assert_eq!(row["omittedPieces"],all-intended);
    }
    // MCP and CLI share argument translation. Pass the same default numbers
    // explicitly through the MCP schema and actual command dispatcher.
    let args=json!({"recipe":path,"out":explicit_out,"lods":"20000,8000,3000",
        "texture":1024,"ao_rays":1,"no_anim":true});
    gb_tools::actions::complete("build",&args).unwrap();
    let argv=gb_tools::actions::to_argv("build",&args).unwrap();
    let explicit=gb_tools::cmd::dispatch(&argv).unwrap();
    assert_eq!(explicit["cover"]["pieces"],all);
    for (actual,limit) in explicit["lods"].as_array().unwrap().iter().zip([20_000u64,8_000,3_000]) {
        assert!(actual.as_u64().unwrap()<=limit,"explicit hard total: {actual} > {limit}");
    }
    assert!(explicit["cover"]["lods"][0]["omittedPieces"].as_u64().unwrap()>0);
}
