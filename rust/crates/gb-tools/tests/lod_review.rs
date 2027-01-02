//! Tiny generated export controls: actual posed/morphed geometry, same-tier
//! zero, differing lower tier, unavailable metadata and invalid selection.
mod common;
use common::*;
use gb_gltf::{Animation, Channel, Document, Joint, Material, MeshData, Target, Track};
use serde_json::{json,Value};
use std::path::{Path,PathBuf};

fn file(tmp: &Path, name: &str, metadata: bool, motion: f32) -> PathBuf {
    let mesh = |lod: usize| {
        let low = lod==2;
        let positions = if low {vec![-1.,-1.,0.,1.,-1.,0.,1.,1.,0.]} else {vec![-1.,-1.,0.,1.,-1.,0.,1.,1.,0.,-1.,1.,0.]};
        let n = positions.len()/3;
        let regions = metadata.then(|| if low {vec![0,0,0]} else {vec![0,0,1,1]});
        MeshData { name: format!("control_LOD{lod}"),positions,normals:[0.,0.,1.].repeat(n),
            joints:vec![0;n*4],weights:[1.,0.,0.,0.].repeat(n),
            indices: if low {vec![0,1,2]} else {vec![0,1,2,0,2,3]},regions,
            targets:vec![Target {name:"offset".into(),positions:if low {[0.6,0.,0.].repeat(n)} else {vec![0.;n*3]},normals:vec![0.;n*3]}],
            ..Default::default()}
    };
    let d = Document {scene_name:"control".into(),joints:vec![Joint{name:"joint".into(),parent:None,rest:[0.;3]}],
        meshes:(0..3).map(mesh).collect(),material:Material::Clay{name:"clay".into(),roughness:0.6},
        animations:vec![Animation{name:"pose".into(),tracks:vec![Track{joint:0,times:vec![0.,1.],channel:Channel::Translation(vec![[0.;3],[0.,motion,0.]])}],
            extras:None,weights:Some((vec![0.,1.],vec![0.,1.]))}],
        scene_extras:metadata.then(||json!({"regions":["body","tip"],"metersPerUnit":1.0}))};
    let p=tmp.join(name);
    std::fs::write(&p,d.to_glb().unwrap()).unwrap();
    p
}
fn run(f:&Path,out:&Path,args:&[&str])->anyhow::Result<Value>{
    let mut a=vec!["lod","review",f.to_str().unwrap(),"--out",out.to_str().unwrap(),"--size","240x240"];
    a.extend_from_slice(args);
    cli(&a)
}
fn level<'a>(sample:&'a Value,l:usize)->&'a Value {
    &sample["comparisons"].as_array().unwrap().iter().find(|c|c["lod"]==l).unwrap()["silhouette"]
}

#[test]
fn shared_ortho_grid_compares_actual_skin_and_morphs() {
    let tmp=scratch("lod-review");
    let f=file(&tmp,"export.glb",true,0.4);
    let hash=std::fs::read(&f).unwrap();
    let out=tmp.join("review");
    let v=run(&f,&out,&["--clip","pose","--times","0,1","--views","front","--targets","2,2,1"]).unwrap();
    assert_eq!(v["baseline"]["kind"],"exportLod0");
    assert_eq!(v["baseline"]["triangles"],2);
    assert_eq!(v["levels"][2]["triangles"],1);
    assert_eq!(v["levels"][2]["vertices"],3);
    assert_eq!(v["levels"][2]["requestedTriangles"],1);
    assert_eq!(v["levels"][2]["missingNamedRegions"],json!(["tip"]));
    assert_eq!(v["levels"][0]["regionVertexCounts"],json!({"body":2,"tip":2}));
    assert_eq!(v["levels"][2]["regionVertexCounts"],json!({"body":3}));
    assert_eq!(v["cameras"].as_array().unwrap().len(),1);
    assert!((v["commonBounds"]["max"][1].as_f64().unwrap()-1.4).abs()<1e-5,"{v}");
    assert!((v["commonBounds"]["max"][0].as_f64().unwrap()-1.6).abs()<1e-5,"{v}");
    let s=v["samples"].as_array().unwrap();
    assert_eq!(s.len(),2);
    for s in s {
        assert!(Path::new(s["sheet"].as_str().unwrap()).is_file());
        assert!(level(s,0)["baselinePixels"].as_u64().unwrap()>1000);
        assert_eq!(level(s,0)["differentPixels"],0);
        assert_eq!(level(s,1)["differentPixels"],0);
        assert!(level(s,2)["missingPixels"].as_u64().unwrap()>1000);
    }
    // Only LOD2's morph extends it beyond the identical high tiers. Parts
    // translated by bone at t=1 still share the same orthographic grid.
    assert_eq!(level(&s[0],2)["excessPixels"],0);
    assert!(level(&s[1],2)["excessPixels"].as_u64().unwrap()>1000);
    assert!(out.join("lod_review.json").is_file());
    assert_eq!(std::fs::read(f).unwrap(),hash,"review must not modify the GLB");
}

#[test]
fn missing_metadata_and_bad_selection_are_not_quality_claims() {
    let tmp=scratch("lod-review-unknown");
    let f=file(&tmp,"unknown.glb",false,0.4);
    let out=tmp.join("review");
    let v=run(&f,&out,&["--levels","2","--views","front"]).unwrap();
    assert_eq!(v["levels"].as_array().unwrap().len(),2);
    assert_eq!(v["levels"][0]["lod"],0); // implicit LOD0 baseline
    for t in v["levels"].as_array().unwrap() {
        assert!(t["requestedTriangles"].is_null());
        assert_eq!(t["regionMetadataComplete"],false);
        assert!(t["regionVertexCounts"].is_null());
        assert!(t["missingNamedRegions"].is_null());
        assert_eq!(t["unknownRegionVertices"],t["vertices"]);
    }
    for args in [vec!["--levels","3"],vec!["--levels","0,0"],vec!["--levels",""],vec!["--clip","absent"],vec!["--times","0.1"],vec!["--clip","pose","--times","1.2"],vec!["--clip","pose","--times","NaN"],vec!["--targets","3"],vec!["--views","bad"]] {
        assert!(run(&f,&out,&args).is_err(),"accepted {args:?}");
    }
    let r=file(&tmp,"reference.glb",true,0.4);
    let res=run(&f,&out,&["--reference",r.to_str().unwrap(),"--levels","0","--clip","pose","--times","1","--views","front"]).unwrap();
    assert_eq!(res["baseline"]["kind"],"explicitReferenceGlbLod0");
    assert_eq!(res["levels"].as_array().unwrap().len(),1);
    assert_eq!(level(&res["samples"][0],0)["differentPixels"],0);
    let bad=file(&tmp,"other-pose.glb",true,0.7);
    let err=run(&f,&out,&["--reference",bad.to_str().unwrap(),"--clip","pose","--times","1","--views","front"]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("lod.referenceJoint","--reference"));
    let got=d.received.as_ref().unwrap();
    assert_eq!(got["time"],1.);
    assert_eq!(got["clip"],"pose");
    assert!(got["positionDelta"].as_f64().unwrap()>=1e-5||got["basisDelta"].as_array().unwrap().iter().any(|v|v.as_f64().unwrap()>=1e-5));
    assert_eq!(d.allowed["positionDelta"]["exclusiveMaximum"],1e-5);
    let a=gb_tools::actions::to_argv("lod",&json!({"action":"review","glb":f,"out":out,"levels":"0,2","views":"front","size":"240x240"})).unwrap();
    assert_eq!(a[0..2],["lod","review"]);
    let reply=gb_tools::cmd::dispatch(&a).unwrap();
    assert_eq!(reply["levels"][1]["lod"],2);
    assert!(gb_tools::actions::tools().iter().any(|t|t["name"]=="lod"));
}

fn rewrite(src:&Path,dst:&Path,edit:impl FnOnce(&mut Value)) {
    let mut g=gb_gltf::Glb::parse(&std::fs::read(src).unwrap()).unwrap();
    edit(&mut g.json);
    let mut js=serde_json::to_vec(&g.json).unwrap();
    while js.len()%4!=0 { js.push(b' '); }
    while g.bin.len()%4!=0 { g.bin.push(0); }
    let mut b=b"glTF".to_vec();
    for n in [2,28+js.len()+g.bin.len(),js.len()] { b.extend((n as u32).to_le_bytes()); }
    b.extend(b"JSON");b.extend(js);b.extend((g.bin.len() as u32).to_le_bytes());b.extend(b"BIN\0");b.extend(g.bin);
    std::fs::write(dst,b).unwrap();
}

#[test]
fn refuses_ambiguous_multi_object_sources_and_references() {
    let tmp=scratch("lod-review-hierarchy");
    let input=file(&tmp,"generated.glb",true,0.4);
    let out=tmp.join("review");
    let ambiguous=tmp.join("objects.glb");
    rewrite(&input,&ambiguous,|j|{
        j["asset"]["generator"]=json!("another editor");
        for (i,n) in j["nodes"].as_array_mut().unwrap().iter_mut().filter(|n|n.get("mesh").is_some()).enumerate() {
            n["name"]=json!(format!("object-{i}"));
        }
    });
    let source_bytes=std::fs::read(&input).unwrap();
    let ambiguous_bytes=std::fs::read(&ambiguous).unwrap();
    for (role,source,args) in [
        ("source",&ambiguous,vec!["--views","front"]),
        ("reference",&input,vec!["--reference",ambiguous.to_str().unwrap(),"--views","front"]),
    ] {
        let err=run(source,&out,&args).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
        assert_eq!((d.code,d.id.as_str(),d.path.as_str()),("lod.ambiguousHierarchy",role,ambiguous.to_str().unwrap()));
        assert_eq!(d.received,Some(json!(3)));
        assert_eq!(d.allowed["anyOf"][0]["const"],1);
        assert!(!out.exists(),"refused review wrote output");
        assert_eq!(std::fs::read(&input).unwrap(),source_bytes);
        assert_eq!(std::fs::read(&ambiguous).unwrap(),ambiguous_bytes);
    }

    let single=tmp.join("single.glb");
    rewrite(&ambiguous,&single,|j|{
        for n in j["nodes"].as_array_mut().unwrap().iter_mut().filter(|n|n.get("mesh").is_some()).skip(1) {
            let n=n.as_object_mut().unwrap(); n.remove("mesh");n.remove("skin");
        }
        for n in j["nodes"].as_array_mut().unwrap() { n.as_object_mut().unwrap().remove("skin"); }
        for m in j["meshes"].as_array_mut().unwrap() {
            for p in m["primitives"].as_array_mut().unwrap() {
                let attrs=p["attributes"].as_object_mut().unwrap();
                attrs.remove("JOINTS_0"); attrs.remove("WEIGHTS_0");
            }
        }
        j.as_object_mut().unwrap().remove("animations");
    });
    let v=run(&single,&out,&["--views","front"]).unwrap();
    assert_eq!(v["sourceLodProvenance"],"singleMesh");
    assert_eq!(v["levels"].as_array().unwrap().len(),1);
    let v=run(&input,&out,&["--reference",single.to_str().unwrap(),"--views","front"]).unwrap();
    assert_eq!(v["baseline"]["lodProvenance"],"singleMesh");

    let tagged=tmp.join("tagged.glb");
    rewrite(&input,&tagged,|j|{
        let m=&mut j["scenes"][0]["extras"]["globberator"];
        m["format"]=json!("globberator.asset");
        m["lods"]=json!((0..3).map(|i|json!({"name":format!("control_LOD{i}")})).collect::<Vec<_>>());
    });
    let v=run(&tagged,&out,&["--views","front"]).unwrap();
    assert_eq!(v["sourceLodProvenance"],"globberatorMetadata");
    let bad=tmp.join("bad-metadata.glb");
    rewrite(&tagged,&bad,|j|{j["scenes"][0]["extras"]["globberator"]["lods"][0]["name"]=json!("not-the-node");});
    let saved=std::fs::read(out.join("lod_review.json")).unwrap();
    let err=run(&bad,&out,&["--views","front"]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.id.as_str(),d.path.as_str()),("lod.inconsistentHierarchy","source",bad.to_str().unwrap()));
    assert_eq!(d.received.as_ref().unwrap()["metadataNames"][0],"not-the-node");
    assert_eq!(d.allowed["metadataNames"][0],"control_LOD0");
    assert_eq!(std::fs::read(out.join("lod_review.json")).unwrap(),saved,"refusal overwrote the previous review");
    let v=run(&input,&out,&["--views","front"]).unwrap();
    assert_eq!(v["sourceLodProvenance"],"globberatorSequentialNames");
}

#[test]
fn wide_thin_wings_keep_coarse_shading_close_to_lod0() {
    // The existing generic flyer has broad thin lofts with rounded rims.
    // Transferring rim normals too far into the face of a coarse triangle
    // produces dark patches. Compare actual exported surfaces in matched
    // frames, not just the normal values at the retained vertices.
    let tmp = scratch("lod-thin-shading");
    let source = fixture_dir().join("bodies/flyer.json");
    let export = cli(&["build",source.to_str().unwrap(),"--out",tmp.to_str().unwrap(),
        "--no-anim","--lods","8000,2000,700","--texture","256"]).unwrap();
    let glb = Path::new(export["glb"].as_str().unwrap());
    let out = tmp.join("review");
    let report = cli(&["lod","review",glb.to_str().unwrap(),"--out",out.to_str().unwrap(),
        "--size","480x320","--views","top"]).unwrap();
    for (l,t) in [8000,2000,700].into_iter().enumerate() {
        assert_eq!(report["levels"][l]["triangles"],t);
    }
    let bytes = std::fs::read(out.join("sample_00_top.png")).unwrap();
    let (w,h,px) = gb_render::Image::load_png(&bytes).unwrap();
    // Review sheets have a 28px header and a 24px label above each paired
    // render and overlay. Only shared (gray) coverage pixels count: exclude
    // red/blue silhouette discrepancies and background from the shading MAE.
    let (tw,th) = (480,320);
    assert_eq!((w,h),(2*tw,28+3*(24+th)));
    let pixel = |x:usize,y:usize| &px[4*(y*w+x)..4*(y*w+x)+3];
    for (level,limit) in [(1,2.35),(2,3.65)] {
        let (mut n,mut sum)=(0usize,0usize);
        for y in 0..th { for x in 0..tw {
            let row = 52+level*(th+24)+y;
            if pixel(tw+x,row)==[110,110,110] {
                let a=pixel(x,52+y);
                let b=pixel(x,row);
                sum += a.iter().zip(b).map(|(&a,&b)| a.abs_diff(b) as usize).sum::<usize>();
                n+=1;
            }
        }}
        assert!(n>10000, "LOD{level}: too little common wing coverage ({n})");
        let mae = sum as f64/(n*3) as f64;
        assert!(mae<limit,"LOD{level} mean top shading error {mae:.3}/255, expected < {limit}");
    }
}
