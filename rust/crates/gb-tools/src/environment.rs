//! Scene review and advisory measurements; no change to the exported creature.
use anyhow::{ensure, Context, Result};
use gb_core::{diagnostic::{Diagnostic,pointer},math::*, Recipe};
use gb_motion::environment::{Environment,Object,Shape};
use gb_render::{scene::GlbAsset, Scene};
use gb_render::raster::RenderMesh;
use serde_json::{json,Value};
use std::collections::BTreeMap;

pub type Scenes=BTreeMap<String,Environment>;

pub fn meta<'a>(glb:&'a GlbAsset,clip:&str)->Result<&'a Value>{
    let m=glb.glb.json["animations"].as_array().into_iter().flatten().find(|a|a["name"]==clip).context("missing scene clip in GLB")?;
    let m=&m["extras"]["globberator"];
    ensure!(m["rootMotion"].is_boolean()&&m["speed"].as_f64().is_some(),"clip {clip}: scene review needs explicit Globberator travel metadata; foreign GLB journey is not inferred");
    Ok(m)
}
pub fn mpu(glb:&GlbAsset)->Result<f64>{
    glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().filter(|s|s.is_finite()&&*s>0.).context("scene review needs exported metresPerUnit")
}
/// World object is put into the in-place export frame, not added to baked travel.
pub fn frame(m:&Value,t:f64,d:f64)->Result<(Quat,V3)>{
    if m["rootMotion"]==true || m["authoredRootMotion"]==true {return Ok((QID,[0.;3]));}
    let rows:Vec<[f64;4]>=m["travel"].as_array().into_iter().flatten().map(|v|serde_json::from_value(v.clone())).collect::<std::result::Result<_,_>>()?;
    if rows.len()>=2 {
        let ts:Vec<f64>=m["travelTimes"].as_array().into_iter().flatten().map(|v|v.as_f64().unwrap_or(f64::NAN)).collect();
        ensure!(ts.is_empty()||ts.len()==rows.len()&&ts.iter().all(|x|x.is_finite())&&ts.windows(2).all(|w|w[0]<w[1]),"invalid declared travel clock");
        let r=gb_motion::reuse::along(&rows,&ts,t,d);
        let q=quat_axis_angle([0.,1.,0.],-r[3].to_radians());
        return Ok((q,quat_rotate(q,[-r[0],-r[1],-r[2]])));
    }
    let angle=m["heading"].as_f64().unwrap_or(0.).to_radians();
    let speed=m["speed"].as_f64().unwrap_or(0.);
    Ok((QID,scale([angle.sin(),0.,angle.cos()],-speed*t)))
}
pub fn mesh(o:&Object,t:f64,frame:(Quat,V3),unit:f64)->RenderMesh{
    let (q,p)=o.pose(t);
    let (f,s)=frame;
    let point=|v|scale(add(quat_rotate(f,add(p,quat_rotate(q,v))),s),unit);
    let mut mesh=RenderMesh::default();
    let mut tri=|a:V3,b:V3,c:V3|{
        let (a,b,c)=(point(a),point(b),point(c));
        let n=norm(cross(sub(b,a),sub(c,a)));
        let i=(mesh.positions.len()/3) as u32;
        for v in [a,b,c]{mesh.positions.extend(v.map(|x|x as f32));mesh.normals.extend(n.map(|x|x as f32));mesh.colors.extend([0.20,0.32,0.39]);}
        mesh.indices.extend([i,i+1,i+2]);
    };
    match o.shape {
        Shape::Box{size}=>{
            for axis in 0..3 {for sign in [-1.,1.] {
                let a=(axis+1)%3;let b=(axis+2)%3;
                let corner=|u:f64,v:f64|{let mut p=[0.;3];p[axis]=sign*size[axis]*0.5;p[a]=u*size[a]*0.5;p[b]=v*size[b]*0.5;p};
                let (a,b,c,d)=(corner(-1.,-1.),corner(1.,-1.),corner(1.,1.),corner(-1.,1.));
                if sign>0. {tri(a,b,c);tri(a,c,d);} else {tri(a,c,b);tri(a,d,c);}
            }}
        }
        Shape::Cylinder{radius,height}=>{
            let n=48; let edge=|i,y|{let a=std::f64::consts::TAU*i as f64/n as f64;[radius*a.cos(),y,radius*a.sin()]};
            let h=height*0.5;
            for i in 0..n {let (a,b,c,d)=(edge(i,-h),edge(i+1,-h),edge(i+1,h),edge(i,h));tri(a,d,c);tri(a,c,b);tri([0.,-h,0.],a,b);tri([0.,h,0.],c,d);}
        }
    }
    mesh
}
pub fn overlay(s:&mut Scene,e:&Environment,t:f64,f:(Quat,V3),unit:f64){s.meshes.extend(e.objects.values().map(|o|mesh(o,t,f,unit)));}

/// Clip a triangle/polygon to a finite slab plane; retains crossing edges.
fn plane(p:Vec<V3>,axis:usize,sign:f64,limit:f64)->Vec<V3>{
    let mut out=vec![];
    if p.is_empty(){return out;}
    for i in 0..p.len(){let a=p[i];let b=p[(i+1)%p.len()];let da=sign*a[axis]-limit;let db=sign*b[axis]-limit;
        if da<=0. {out.push(a);}
        if (da<0.&&db>0.)||(da>0.&&db<0.){out.push(lerp3(a,b,da/(da-db)));}
    }out
}
/// Crop reference drawing only, never the creature or the audit geometry.
pub fn crop(m:&mut RenderMesh,cam:&gb_render::Camera){
    let half=0.5*len(sub(cam.eye,cam.target));
    let mut out=RenderMesh::default();
    for t in m.indices.chunks_exact(3){
        let at=|a:&[f32],i:u32|{let k=i as usize*3;[a[k] as f64,a[k+1] as f64,a[k+2] as f64]};
        let mut p:Vec<V3>=t.iter().map(|&i|sub(at(&m.positions,i),cam.target)).collect();
        for k in 0..3{p=plane(plane(p,k,1.,half),k,-1.,half);}
        let first=(out.positions.len()/3) as u32;
        for v in &p{out.positions.extend(add(*v,cam.target).map(|x|x as f32));out.normals.extend(at(&m.normals,t[0]).map(|x|x as f32));out.colors.extend(at(&m.colors,t[0]).map(|x|x as f32));}
        for i in 2..p.len() as u32{out.indices.extend([first,first+i-1,first+i]);}
    }
    *m=out;
}
/// True if a triangle crosses the open interior of the finite object (1 µm tolerance).
fn intersects(shape:&Shape,p:[V3;3])->bool{
    const EPS:f64=1e-6;
    let half=match *shape{Shape::Box{size}=>scale(size,0.5),Shape::Cylinder{radius,height}=>[radius,height*0.5,radius]};
    if (0..3).any(|k|p.iter().all(|v|v[k]>half[k])||p.iter().all(|v|v[k]< -half[k])){return false;}
    match *shape{
        Shape::Box{size}=>{
            let mut p=p.to_vec();
            for (a,s) in size.into_iter().enumerate(){p=plane(p,a,1.,s*0.5-EPS);p=plane(p,a,-1.,s*0.5-EPS);}
            !p.is_empty()
        }
        Shape::Cylinder{radius,height}=>{
            let p=plane(plane(p.to_vec(),1,1.,height*0.5-EPS),1,-1.,height*0.5-EPS);
            if p.is_empty(){return false;}
            let mut winding=0.;let mut min=f64::INFINITY;
            for i in 0..p.len(){let a=p[i];let b=p[(i+1)%p.len()];let d=[b[0]-a[0],0.,b[2]-a[2]];
                let u=if dot(d,d)>0. {(-dot([a[0],0.,a[2]],d)/dot(d,d)).clamp(0.,1.)} else {0.};
                min=min.min((a[0]+u*d[0]).hypot(a[2]+u*d[2]));
                winding+=(a[0]*b[2]-a[2]*b[0]).atan2(a[0]*b[0]+a[2]*b[2]);
            }
            winding.abs()>std::f64::consts::PI||min<radius-EPS
        }
    }
}
pub fn query(recipe:&Recipe,name:&str,id:&str,face:&str,point:[f64;2],t:f64)->Result<Value>{
    let all=Environment::all(recipe)?;
    let e=all.get(name).ok_or_else(||Diagnostic::error("scene.unknownClip",name,"--clip","clip has no scene",Some(json!(name)),json!({"enum":all.keys().collect::<Vec<_>>() })))?;
    let d=recipe.get("motion")["clips"][name]["length"].as_f64().unwrap_or(0.);
    ensure!(t.is_finite()&&(0. ..=d).contains(&t),"time outside clip");
    let o=e.objects.get(id).ok_or_else(||Diagnostic::error("scene.unknownObject",id,"--object","unknown scene object",Some(json!(id)),json!({"enum":e.objects.keys().collect::<Vec<_>>() })))?;
    let (local,n,tangent)=o.shape.surface(face,point)?;
    let (q,p)=o.pose(t);
    let asset=gb_rig::assemble(recipe,&gb_rig::AssembleOptions::default())?;
    let mpu=gb_game::resolve_scale(&asset,recipe,None)?.meters_per_unit;
    ensure!(mpu.is_finite()&&mpu>0.,"scene query needs positive metresPerUnit");
    let world=add(p,quat_rotate(q,local));
    Ok(json!({"object":id,"face":face,"time":t,"localMetres":local,"worldMetres":world,"groundedRecipePoint":scale(world,1./mpu),"normal":quat_rotate(q,n),"tangent":quat_rotate(q,tangent),"metersPerUnit":mpu}))
}
pub fn audit(glb:&GlbAsset,recipe:&Recipe,name:&str)->Result<Value>{
    let all=Environment::all(recipe)?;
    let e=all.get(name).ok_or_else(||Diagnostic::error("scene.unknownClip",name,"--clip","clip has no scene",Some(json!(name)),json!({"enum":all.keys().collect::<Vec<_>>() })))?;
    let d=glb.animation_duration(name).with_context(||format!("no GLB clip {name:?}; have {:?}",glb.animation_names()))?;
    let declared=recipe.get("motion")["clips"][name]["length"].as_f64().unwrap_or(0.);
    ensure!((d-declared).abs()<1e-4,"scene recipe clip length differs from GLB");
    let m=meta(glb,name)?;
    // Resolve every authored probe once before any expensive triangle sampling.
    let joint_ids=if e.probes.is_empty(){vec![]}else{
        let joints=glb.joint_transforms(None,0.)?;
        e.probes.iter().enumerate().map(|(i,p)|joints.iter().position(|j|j.name==p.joint)
            .ok_or_else(||Diagnostic::error("scene.unknownProbeJoint",name,format!("/motion/clips/{}/scene/probes/{i}/joint",pointer(name)),"unknown exported joint",Some(json!(p.joint)),json!({"enum":joints.iter().map(|j|j.name.as_str()).collect::<Vec<_>>() })).into())).collect::<Result<Vec<_>>>()?
    };
    let mut times=crate::motion_audit::key_times(glb,name)?;
    times.extend([0.,d]);
    times.extend(m["groundTimes"].as_array().into_iter().flatten().flat_map(|v|v.as_array().into_iter().flatten().filter_map(Value::as_f64)).filter(|t|(0. ..=d).contains(t)));
    times.extend(m["events"].as_array().into_iter().flatten().filter_map(|e|e["time"].as_f64()).filter(|t|(0. ..=d).contains(t)));
    for o in e.objects.values(){times.extend(o.keys.iter().map(|k|k.time));}
    for p in &e.probes{times.extend([p.start,p.end]);}
    times.sort_by(f64::total_cmp); times.dedup_by(|a,b|(*a-*b).abs()<1e-7);
    let mids=times.windows(2).map(|w|(w[0]+w[1])*0.5).collect::<Vec<_>>();
    times.extend(mids);times.sort_by(f64::total_cmp);
    ensure!(times.len()<=1024,"scene audit exceeds 1024 key/midpoint samples; shorten the clip");
    let lods=glb.mesh_nodes().len(); ensure!(lods<=8,"scene audit supports up to eight LODs");
    let mut triangles=0usize;
    for lod in 0..lods {let rest=glb.scene(lod,None,0.,false)?;for mesh in &rest.meshes{triangles=triangles.saturating_add(mesh.indices.len()/3);}}
    ensure!(triangles.saturating_mul(times.len()).saturating_mul(e.objects.len())<=100_000_000,"scene audit exceeds 100 million triangle-object tests; shorten clip or simplify scene");
    let mut rows=vec![];let mut probes=vec![];
    let mut prev=BTreeMap::<usize,[f64;2]>::new();
    for t in times {
        let f=frame(m,t,d)?;
        for lod in 0..lods{
            let s=glb.scene(lod,Some(name),t,false)?;
            for (id,o) in &e.objects {
                let (q,p)=o.pose(t);
                let q=quat_mul(f.0,q);let p=add(quat_rotate(f.0,p),f.1);
                let local=|v|quat_rotate(quat_conj(q),sub(v,p));
                let mut count=0;
                for mesh in &s.meshes{
                    for tri in mesh.indices.chunks_exact(3){
                        let p=std::array::from_fn(|i|{let k=tri[i] as usize*3;local([mesh.positions[k] as f64,mesh.positions[k+1] as f64,mesh.positions[k+2] as f64])});
                        if intersects(&o.shape,p){count+=1;}
                    }
                }
                rows.push(json!({"time":t,"lod":lod,"object":id,"interiorTriangles":count}));
            }
        }
        if !e.probes.is_empty(){
            let joints=glb.joint_transforms(Some(name),t)?;
            for (i,p) in e.probes.iter().enumerate().filter(|(_,p)|t>=p.start-1e-7&&t<=p.end+1e-7){
                let o=&e.objects[&p.object];let (q,origin)=o.pose(t);let q=quat_mul(f.0,q);let origin=add(quat_rotate(f.0,origin),f.1);
                let (a,n,axis)=o.shape.surface(&p.face,p.point)?;
                let j=&joints[joint_ids[i]];
                let delta=sub(quat_rotate(quat_conj(q),sub(j.position,origin)),a);
                let coords=[dot(delta,axis),dot(delta,cross(n,axis))];
                let slip=prev.insert(i,coords).map(|old| (coords[0]-old[0]).hypot(coords[1]-old[1]));
                probes.push(json!({"probe":i,"time":t,"joint":p.joint,"object":p.object,"normalGapMetres":dot(delta,n),"tangentOffsetMetres":coords,"stepSlipMetres":slip,"jointUpDotNormal":dot(norm(j.basis[1]),quat_rotate(q,n))}));
            }
        }
    }
    Ok(json!({"clip":name,"advisory":true,"units":"metres","ground":m.get("groundTimes").or_else(||m.get("grounded")).cloned().unwrap_or(json!(true)),"method":"triangle interior intersection, discrete samples; not penetration depth or a gate","rows":rows,"probes":probes}))
}


/// Keep detailed rows in a file; stdout/MCP need only extrema of sampled values.
pub fn summary(report:&Value)->Value{
    let mut objects=BTreeMap::<(String,u64),Value>::new();
    for r in report["rows"].as_array().into_iter().flatten(){
        let object=r["object"].as_str().unwrap();
        let lod=r["lod"].as_u64().unwrap();
        let count=r["interiorTriangles"].as_u64().unwrap();
        let t=&r["time"];
        let row=objects.entry((object.to_owned(),lod)).or_insert_with(||json!({"object":object,"lod":lod,"maxInteriorTriangles":0,"maxAtSeconds":t,"firstPositiveSeconds":null,"lastPositiveSeconds":null}));
        if count>row["maxInteriorTriangles"].as_u64().unwrap(){row["maxInteriorTriangles"]=json!(count);row["maxAtSeconds"]=t.clone();}
        if count>0{if row["firstPositiveSeconds"].is_null(){row["firstPositiveSeconds"]=t.clone();}row["lastPositiveSeconds"]=t.clone();}
    }
    let mut probes=BTreeMap::<u64,Value>::new();
    for r in report["probes"].as_array().into_iter().flatten(){
        let i=r["probe"].as_u64().unwrap();
        let gap=r["normalGapMetres"].as_f64().unwrap();
        let slip=r["stepSlipMetres"].as_f64();
        let t=&r["time"];
        let row=probes.entry(i).or_insert_with(||json!({"probe":i,"joint":r["joint"],"object":r["object"],"worstNormalGapMetres":gap,"gapAtSeconds":t,"maxStepSlipMetres":null,"slipAtSeconds":null}));
        if gap.abs()>row["worstNormalGapMetres"].as_f64().unwrap().abs(){row["worstNormalGapMetres"]=json!(gap);row["gapAtSeconds"]=t.clone();}
        if let Some(slip)=slip{if row["maxStepSlipMetres"].as_f64().is_none_or(|old|slip>old){row["maxStepSlipMetres"]=json!(slip);row["slipAtSeconds"]=t.clone();}}
    }
    json!({"clip":report["clip"],"advisory":true,"units":"metres, seconds","ground":report["ground"],"method":report["method"],
        "gapSign":"positive outside, negative inside; worst absolute gap retains sign","slip": "maximum tangent displacement between two successive samples, at later time",
        "rows":objects.into_values().collect::<Vec<_>>(),"probes":probes.into_values().collect::<Vec<_>>(),"detail":"Use --out FILE for all sampled rows and probe facing/offsets."})
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn explicit_inverse_travel(){
        let meta=json!({"rootMotion":false,"travel":[[0.,0.,0.,0.],[0.2,0.1,0.3,30.]],"travelTimes":[0.,1.]});
        let (q,p)=frame(&meta,1.,1.).unwrap();let world=[0.3,0.4,0.9];
        let transformed=add(quat_rotate(q,world),p);
        let yaw=quat_axis_angle([0.,1.,0.],30f64.to_radians());
        assert!(len(sub(add(quat_rotate(yaw,transformed),[0.2,0.1,0.3]),world))<1e-12);
    }
    #[test] fn scenery_crop_keeps_crossing_floor(){
        let mut floor=mesh(&serde_json::from_value(json!({"shape":{"type":"box","size":[20,0.1,20]},"keys":[{"time":0,"position":[0,-0.05,0]}]})).unwrap(),0.,(QID,[0.;3]),1.);
        let cam=gb_render::Camera{eye:[1.,1.,1.],target:[0.,0.,0.],fov_deg:30.,near:0.01,far:20.};
        let fwd=norm(sub(cam.target,cam.eye));
        crop(&mut floor,&cam);
        assert!(!floor.indices.is_empty());
        assert!(floor.positions.chunks_exact(3).all(|p|dot(sub([p[0] as f64,p[1] as f64,p[2] as f64],cam.eye),fwd)>cam.near));
        assert!(floor.positions.chunks_exact(3).any(|p|p[1]==0.));
    }
    #[test] fn finite_crossings(){
        let p=[[-2.,0.,0.],[2.,0.,0.],[0.,0.,2.]];
        assert!(intersects(&Shape::Box{size:[1.;3]},p));
        assert!(intersects(&Shape::Cylinder{radius:0.5,height:1.},p));
        let p=p.map(|mut v|{v[1]=1.;v});
        assert!(!intersects(&Shape::Cylinder{radius:0.5,height:1.},p));
    }
}
