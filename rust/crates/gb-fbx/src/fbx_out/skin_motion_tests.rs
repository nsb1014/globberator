//! World-space vertex parity for a skinned animated GLB whose joint and
//! mesh have different nonidentity rest transforms. This fixture exercises
//! the binary writer, ufbx evaluation, and the generic GLB reader.
use super::*;
use std::f64::consts::{FRAC_PI_2,FRAC_1_SQRT_2};

fn packed(doc:&Value,bin:&[u8])->Vec<u8>{
    let mut js=serde_json::to_vec(doc).unwrap();while js.len()%4!=0{js.push(b' ');}
    let mut body=bin.to_vec();while body.len()%4!=0{body.push(0);}
    let mut out=b"glTF".to_vec();out.extend(2u32.to_le_bytes());out.extend(((28+js.len()+body.len()) as u32).to_le_bytes());
    out.extend((js.len() as u32).to_le_bytes());out.extend(b"JSON");out.extend(js);
    out.extend((body.len() as u32).to_le_bytes());out.extend(b"BIN\0");out.extend(body);out
}

fn close(actual:[f64;3],expected:[f64;3],label:&str,t:f64){
    let error=actual.iter().zip(expected).map(|(a,b)|(a-b).powi(2)).sum::<f64>().sqrt();
    assert!(error<1e-5,"{label} at {t}s: expected {expected:?}, got {actual:?}, error {error}m");
}
fn expected(p:[f64;3],t:f64)->[f64;3]{
    // Source IBM T(-1,0,0), source posed joint T(2,t,0)*Rz(pi*t/2).
    // This is the skinned vertex in world space, not the joint transform.
    let (s,c)=(FRAC_PI_2*t).sin_cos();
    [2.+c*(p[0]-1.)-s*p[1],t+s*(p[0]-1.)+c*p[1],p[2]]
}
fn interpolate_quat(a:[f64;4],mut b:[f64;4],u:f64)->[f64;4]{
    let mut dot=a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>();
    if dot<0.{b=b.map(|x|-x);dot= -dot;}
    let q=if dot>0.9995{std::array::from_fn(|i|a[i]+(b[i]-a[i])*u)}else{
        let th=dot.clamp(-1.,1.).acos();
        std::array::from_fn(|i|(((1.-u)*th).sin()*a[i]+(u*th).sin()*b[i])/th.sin())
    };
    let q:[f64;4]=q;let mag=q.iter().map(|v|v*v).sum::<f64>().sqrt();q.map(|v|v/mag)
}
fn row<const N:usize>(values:&[f64],i:usize)->[f64;N]{
    values[N*i..N*(i+1)].try_into().unwrap()
}

#[test]
fn off_center_joint_animated_world_vertices_roundtrip()->Result<()>{
    // Mesh rest translation +1; independent joint rest +2, so the
    // mesh-relative inverse bind translation is -1. Fully weighted points
    // on both sides of the pivot expose mistakes in rotation and bind space.
    let points=[[0.,0.,0.],[2.,0.,0.],[0.,1.,0.]];
    let positions:[f32;9]=[0.,0.,0.,2.,0.,0.,0.,1.,0.];
    let weights:[f32;12]=[1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.];
    let ibm:[f32;16]=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,-1.,0.,0.,1.];
    let mut bin=positions.into_iter().chain(weights).chain(ibm).flat_map(f32::to_le_bytes).collect::<Vec<_>>();
    let joint_offset=bin.len();bin.extend([0u8;12]);
    let time_offset=bin.len();bin.extend([0f32,1.].into_iter().flat_map(f32::to_le_bytes));
    let q_offset=bin.len();bin.extend([0.,0.,0.,1.,0.,0.,FRAC_1_SQRT_2 as f32,FRAC_1_SQRT_2 as f32].into_iter().flat_map(f32::to_le_bytes));
    let translation_offset=bin.len();bin.extend([2f32,0.,0.,2.,1.,0.].into_iter().flat_map(f32::to_le_bytes));
    let doc=json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
        "nodes":[{"name":"OffsetJoint","translation":[2,0,0]},{"name":"OffsetSkin","translation":[1,0,0],"mesh":0,"skin":0}],
        "skins":[{"joints":[0],"inverseBindMatrices":2}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"WEIGHTS_0":1,"JOINTS_0":3}}]}],
        "animations":[{"name":"OffsetPose","samplers":[{"input":4,"output":5,"interpolation":"LINEAR"},{"input":4,"output":6,"interpolation":"LINEAR"}],
            "channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}},{"sampler":1,"target":{"node":0,"path":"translation"}}]}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":48},{"buffer":0,"byteOffset":84,"byteLength":64},
            {"buffer":0,"byteOffset":joint_offset,"byteLength":12},{"buffer":0,"byteOffset":time_offset,"byteLength":8},{"buffer":0,"byteOffset":q_offset,"byteLength":32},{"buffer":0,"byteOffset":translation_offset,"byteLength":24}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC4"},
            {"bufferView":2,"componentType":5126,"count":1,"type":"MAT4"},{"bufferView":3,"componentType":5121,"count":3,"type":"VEC4"},
            {"bufferView":4,"componentType":5126,"count":2,"type":"SCALAR"},{"bufferView":5,"componentType":5126,"count":2,"type":"VEC4"},{"bufferView":6,"componentType":5126,"count":2,"type":"VEC3"}]});
    let limits=Limits::default();
    let exported=write_fbx_bytes(&packed(&doc,&bin),&limits,2.)?;
    let mut opts=ufbx::LoadOpts::default();opts.load_external_files=false;
    let raw=ufbx::load_memory(&exported.fbx,opts).map_err(|e|anyhow::anyhow!("raw FBX: {}",e.description))?;
    let stack=raw.anim_stacks.iter().find(|s|s.element.name.as_ref()=="OffsetPose").context("missing serialized take")?;
    // Evaluate the actual binary FBX at emitted keys and between generated
    // keys, not just at original source animation keys.
    let times=[0.,0.25,0.5,0.75,1.];
    for t in times{
        let mut opts=ufbx::EvaluateOpts::default();opts.evaluate_skinning=true;opts.load_external_files=false;
        let eval=ufbx::evaluate_scene(&raw,&stack.anim,stack.time_begin+t,opts).map_err(|e|anyhow::anyhow!("native animated skin: {}",e.description))?;
        let node=eval.nodes.iter().find(|n|n.element.name.as_ref()=="OffsetSkin").context("missing evaluated skin node")?;
        let mesh=node.mesh.as_deref().context("missing evaluated skin geometry")?;
        ensure!(mesh.skinned_position.exists,"native animated positions missing");
        assert_eq!(mesh.vertices.len(),points.len());
        let geometry=crate::matrix_to_col_major_f64(&node.geometry_to_world);
        for (i,p) in points.iter().copied().enumerate(){
            let corner=mesh.vertex_first_index[i] as usize;let vertex=mesh.skinned_position[corner];let v=[vertex.x,vertex.y,vertex.z];
            let world=if mesh.skinned_is_local{crate::mat_point(&geometry,v)}else{v};
            close(world,expected(p,t),"raw FBX skinned vertex",t);
        }
    }

    // Independently evaluate the actual generic GLB produced by round-trip
    // import, using its emitted animation values, IBM, joints, weights and
    // mesh positions. The source analytic result above is the oracle.
    let imported=crate::read_fbx_bytes(&exported.fbx,&limits)?;
    let glb=Glb::parse(&imported.glb)?;
    let nodes=list(&glb.json,"nodes")?;
    let skin_node=nodes.iter().find(|n|n["name"]=="OffsetSkin").context("missing imported mesh node")?;
    let skin=indexed(&glb.json,"skins",index(&skin_node["skin"],"skin")?)?;
    let joint=index(&skin["joints"][0],"skin joint")?;
    assert_eq!(nodes[joint]["name"],"OffsetJoint");
    let ibm:Mat=read(&glb,&skin["inverseBindMatrices"],16,1,"IBM")?.try_into().unwrap();
    let mesh=indexed(&glb.json,"meshes",index(&skin_node["mesh"],"skin mesh")?)?;
    let attrs=&mesh["primitives"][0]["attributes"];
    let verts=read(&glb,&attrs["POSITION"],3,3,"positions")?;
    let js=read(&glb,&attrs["JOINTS_0"],4,3,"joints")?;
    let ws=read(&glb,&attrs["WEIGHTS_0"],4,3,"weights")?;
    let clip=list(&glb.json,"animations")?.iter().find(|a|a["name"]=="OffsetPose").context("missing imported take")?;
    let channel=|path:&str,width:usize|->Result<Vec<f64>>{
        let ch=list(clip,"channels")?.iter().find(|c|c["target"]["path"]==path&&c["target"]["node"].as_u64()==Some(joint as u64)).with_context(||format!("missing imported {path} track"))?;
        let samp=indexed(clip,"samplers",index(&ch["sampler"],path)?)?;
        assert_eq!(read(&glb,&samp["input"],1,3,"clock")?,vec![0.,0.5,1.]);
        read(&glb,&samp["output"],width,3,path)
    };
    let rotations=channel("rotation",4)?;let translations=channel("translation",3)?;
    for t in times{
        let key=(t*2.).floor() as usize;let next=(key+1).min(2);let u=t*2.-key as f64;
        let a=row::<3>(&translations,key);let b=row::<3>(&translations,next);
        let tr=std::array::from_fn(|i|a[i]+(b[i]-a[i])*u);
        let q=interpolate_quat(row(&rotations,key),row(&rotations,next),u);
        let world=crate::trs_to_mat(tr,q,[1.;3]);
        let transform=crate::mat_mul(&world,&ibm);
        for i in 0..3{
            let p=row::<3>(&verts,i);
            assert!(points.iter().any(|e|e.iter().zip(p).all(|(a,b)|(a-b).abs()<1e-5)),"unexpected imported local vertex {p:?}");
            let mut deformed=[0.;3];
            for k in 0..4{
                let w=ws[4*i+k];if w==0.{continue;}
                assert_eq!(js[4*i+k],0.);
                let v=crate::mat_point(&transform,p);for ix in 0..3{deformed[ix]+=w*v[ix];}
            }
            close(deformed,expected(p,t),"round-trip GLB skinned vertex",t);
        }
    }
    Ok(())
}
