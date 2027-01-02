//! Surface placement of ordinary direct-mesh prototypes on the finished skin.
use crate::{Asset, material, sculpt::Scene};
use anyhow::{ensure, Context, Result};
use gb_core::{field_fact::{keys, FieldAlias, FieldFact, FieldGroup}, json, math::*, row};
use serde_json::{json as j, Value};
use std::{collections::{BTreeMap, HashMap}, ops::Range};

const FIELDS: [FieldFact; 13] = [
    FieldFact::new("params", "Required prims parameters; only plate and mesh with keep true. Prototype local origin is the attachment point; no own bones, chains, offsets or hinges. Pitch tilts the prototype relative to the skin; with tangential flow and a +Y tip, negative pitch lifts it and positive pitch tilts it into the skin."),
    FieldFact::new("spacing", "Required finite approximate root spacing >=1e-6 in recipe units; samples weighted by host triangle area."),
    FieldFact::new("count", "Required maximum number of pieces, whole number 1..8192; aggregate instance and geometry resource limits apply."),
    FieldFact::new("on", "Region name or array, same region selection as material.on; absent or empty selects all host regions."),
    FieldFact::new("mask", "Optional material mask in recipe coordinates."),
    FieldFact::new("protect", "Optional material protected zones."),
    FieldFact::new("frame", "Optional mask coordinate frame."),
    FieldFact::new("radius", "Optional fallback mask radius."),
    FieldFact::new("falloff", "Optional mask edge width."),
    FieldFact::new("pair", "Optional paired mask frames, as material.pair."),
    FieldFact::new("flow", "Optional nonzero direction in recipe axes; its tangent projection aligns prototype local +Y; otherwise +Y follows the surface normal."),
    FieldFact::new("seed", "Unsigned integer, default zero. Determines root sampling and row variation."),
    FieldFact::new("vary", "Optional numeric map/array of amplitudes matching prototype part under params (e.g. params.shapes); same numeric variation as row.vary."),
];
const EXTRA: [FieldFact; 2] = [
    FieldFact::new("to", "Optional numeric edit map or stops as row.to. Values interpolate in deterministic placement order (not distance)."),
    FieldFact::new("clump", "Optional row.clump size/by: draws interpolation fractions together, not spatial roots."),
];
pub fn field_groups() -> Vec<FieldGroup> {
    // Named map uses a single owner group for lookup.
    vec![FieldGroup::new("cover", &ALL_FIELDS).named(),FieldGroup::new("cover.params",&PARAM_FIELDS)]
}
const PARAM_FIELDS:[FieldFact;6]=[
    FieldFact::new("shapes","Nonempty array of plate or mesh with keep true; other shapes and shape bone/hinge/subtract/intersect are refused."),
    FieldFact::new("pitch","Prototype rotation around local X in degrees (default 0). For tangential flow, local +Z follows the outward surface normal: with yaw and roll zero, negative pitch rotates +Y toward +Z (away from skin) and positive pitch toward -Z (into skin). With no tangent, +Y follows the normal instead."),FieldFact::new("yaw","Prototype local rotation in degrees."),
    FieldFact::new("roll","Prototype local rotation in degrees."),FieldFact::new("tone","Prototype tone, inherited unless overridden by a shape."),
    FieldFact::new("tag","Optional generator tag."),
];
pub fn field_aliases()->Vec<FieldAlias> { vec![
    FieldAlias::new("cover.mask","sculpt.ops.mask"),FieldAlias::new("cover.frame","sculpt.ops.frame"),
    FieldAlias::new("cover.protect","sculpt.protect").rows(),FieldAlias::new("cover.clump","parts.row.clump"),
    FieldAlias::new("cover.to","parts.row.to").rows(),
    FieldAlias::new("cover.params.shapes","parts.params.prims.shapes").rows(),
] }
const ALL_FIELDS: [FieldFact; 15] = [
    FIELDS[0],FIELDS[1],FIELDS[2],FIELDS[3],FIELDS[4],FIELDS[5],FIELDS[6],FIELDS[7],FIELDS[8],FIELDS[9],
    FIELDS[10],FIELDS[11],FIELDS[12],EXTRA[0],EXTRA[1],
];
const KEYS: [&str;15] = keys(&ALL_FIELDS);
const PARAM_KEYS:[&str;6]=keys(&PARAM_FIELDS);

#[derive(Clone)]
pub struct Placement {
    name: String, params: Value, selector: material::Cover, spacing: f64, count: usize,
    seed: u64, flow: Option<V3>, variation: Value,
}

/// Ranges are offsets into the finished host-first vertex and flat index arrays.
#[derive(Clone, Debug)]
pub struct CoverPiece {
    pub vertices: Range<usize>,
    pub indices: Range<usize>,
    pub host: [usize;3],
    pub barycentric: [f64;3],
    pub root: V3,
    pub region: u32,
}

fn validate_prototype(name: &str, params: &Value) -> Result<usize> {
    ensure!(params.is_object(), "cover {name}: params must be a prims object");
    for k in ["chain","joints","bone","hinges","slide","offset","_frame","_bones"] {
        ensure!(params.get(k).is_none(), "cover {name}: {k} is not supported by a root-attached prototype");
    }
    for k in params.as_object().unwrap().keys() {
        ensure!(PARAM_KEYS.contains(&k.as_str()), "cover {name}: unsupported prototype parameter {k}");
    }
    let shapes = params["shapes"].as_array().context("cover params.shapes must be an array")?;
    ensure!(!shapes.is_empty(), "cover {name}: prototype has no shapes");
    let mut tris = 0usize;
    for (i,s) in shapes.iter().enumerate() {
        ensure!(s.is_object(), "cover {name}: shape must be an object");
        let n = match s["type"].as_str() {
            Some("plate") => gb_parts::plate::triangle_upper_bound(s).context("invalid plate segments or outline")?,
            Some("mesh") if s["keep"] == true => s["mesh"]["triangles"].as_str().context("cover mesh triangles must be encoded")?.len().div_ceil(16),
            _ => return Err(gb_core::diagnostic::Diagnostic::error("cover.unsupportedPrototype", name,
                format!("/cover/{}/params/shapes/{i}/type",gb_core::diagnostic::pointer(name)),
                "only plate and kept mesh shapes are supported",s.get("type").cloned(), j!({"enum":["plate","mesh"],"description":"mesh requires keep:true"})).into()),
        };
        ensure!(["bone","weights","hinge","subtract","intersect"].iter().all(|k|s.get(k).is_none()), "cover {name}: prototype skin is inherited at its root");
        tris = tris.checked_add(n).context("cover triangle count overflow")?;
    }
    ensure!(tris > 0 && tris <= row::MAX_AUTHORED_MESH_TRIANGLES, "cover {name}: prototype triangle limit exceeded");
    Ok(tris)
}

pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Placement>> {
    let Some(raw) = recipe.get("cover") else { return Ok(vec![]) };
    let all = raw.as_object().context("cover must be a named object")?;
    let mut out = vec![];
    let (mut copies, mut triangles, mut bytes) = (0usize,0usize,0usize);
    for (name,v) in all {
        let o = v.as_object().context("cover placement must be an object")?;
        for k in o.keys() { ensure!(KEYS.contains(&k.as_str()), "cover {name}: unknown field {k}"); }
        let spacing = v["spacing"].as_f64().filter(|s| s.is_finite() && *s >= 1e-6).context("cover spacing must be finite and at least 1e-6")?;
        let count = v["count"].as_u64().filter(|c| (1..=row::MAX_EXPANDED_INSTANCES as u64).contains(c)).ok_or_else(|| gb_core::diagnostic::Diagnostic::error("cover.instanceLimit", name,
            format!("/cover/{}/count",gb_core::diagnostic::pointer(name)), "cover count outside instance limit",v.get("count").cloned(),j!({"type":"integer","minimum":1,"maximum":row::MAX_EXPANDED_INSTANCES})))? as usize;
        copies = copies.checked_add(count).context("cover count overflow")?;
        ensure!(copies <= row::MAX_EXPANDED_INSTANCES,"cover aggregate instance limit exceeded");
        let proto = &v["params"];
        let tris = validate_prototype(name, proto)?;
        triangles = triangles.checked_add(tris.checked_mul(count).context("cover triangle count overflow")?).context("cover triangle count overflow")?;
        ensure!(triangles <= row::MAX_AUTHORED_MESH_TRIANGLES,"cover aggregate prototype triangle limit exceeded");
        bytes = bytes.checked_add(proto.to_string().len().checked_mul(count).context("cover payload overflow")?).context("cover payload overflow")?;
        ensure!(bytes <= 256*1024*1024,"cover expanded prototype payload limit exceeded");
        let seed = v.get("seed").map_or(Some(0), Value::as_u64).context("cover seed must be an unsigned integer")?;
        let flow = v.get("flow").map(|x| json::v3(x).filter(|f| x.as_array().is_some_and(|a| a.len()==3) && f.iter().all(|v|v.is_finite()) && len(*f)>1e-9).context("cover flow must be a finite nonzero vector")).transpose()?;
        // Same selection parser and evaluation as the material layer; never
        // adds a material to the asset or creates a tiled pattern.
        let mut layer = j!({"pattern":"plain"});
        for k in ["on","mask","protect","frame","radius","falloff","pair"] {
            if let Some(x)=v.get(k) { layer[k]=x.clone(); }
        }
        let selector = material::covers(&j!({"material":{(name):layer}}),scene)?.remove(0);
        let mut variation = j!({"seed":seed});
        for k in ["to","vary","clump"] { if let Some(x)=v.get(k) { variation[k]=x.clone(); } }
        out.push(Placement { name:name.clone(), params:proto.clone(), selector, spacing,count,seed,flow,variation });
    }
    Ok(out)
}

fn at(v: &[f32], i: usize) -> V3 { [v[3*i] as f64,v[3*i+1] as f64,v[3*i+2] as f64] }
fn blend(host: [usize;3], b: [f64;3], f: impl Fn(usize)->V3) -> V3 {
    (0..3).fold([0.0;3], |sum,k| add(sum,scale(f(host[k]),b[k])))
}
fn random(state: &mut u64) -> f64 {
    *state=state.wrapping_add(0x9e3779b97f4a7c15);
    let mut n=*state;
    n=(n^(n>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n=(n^(n>>27)).wrapping_mul(0x94d049bb133111eb);
    ((n^(n>>31))>>11) as f64 / ((1u64<<53) as f64)
}

#[derive(Clone)]
struct Root { host:[usize;3], b:[f64;3], p:V3, normal:V3, region:u32 }

fn roots(asset:&Asset, p:&Placement, host_indices:usize)->Result<Vec<Root>> {
    let mut cdf = Vec::new();
    let mut area = 0.0;
    let mut eligible = 0.0;
    for face in asset.indices[..host_indices].chunks_exact(3) {
        let host=[face[0] as usize,face[1] as usize,face[2] as usize];
        let regions=host.map(|i|asset.region[i]);
        if regions.iter().all(|r| !p.selector.on.is_empty() && !p.selector.on.contains(&asset.regions[*r as usize])) { continue }
        let [a,b,c]=host.map(|i|at(&asset.positions,i));
        let surface=0.5*len(cross(sub(b,a),sub(c,a)));
        if surface.is_finite() && surface>0.0 {
            area+=surface;
            // Estimate selected physical area with interior quadrature, using
            // exactly the same mask and region semantics as accepted roots.
            for b in [[1.0/3.0;3],[0.6,0.2,0.2],[0.2,0.6,0.2],[0.2,0.2,0.6]] {
                let point=blend(host,b,|i|at(&asset.positions,i));
                let region=regions[(0..3).max_by(|&i,&j|b[i].total_cmp(&b[j])).unwrap()];
                eligible+=0.25*surface*p.selector.weight([point[0],point[1]-asset.ground,point[2]],&asset.regions[region as usize]);
            }
            cdf.push((area,host,regions));
        }
    }
    if cdf.is_empty() { return Ok(vec![]) }
    ensure!(area.is_finite(),"cover {}: nonfinite host area",p.name);
    // Density uses physical area rather than the vertex count. A spatial
    // hash removes near-duplicate samples, with an explicit candidate cap.
    let target=((eligible / p.spacing.powi(2)).ceil() as usize).min(p.count);
    if target==0 { return Ok(vec![]) }
    let radius=p.spacing*0.5;
    let mut cells:HashMap<[i64;3],Vec<V3>>=HashMap::new();
    let coord=|x:V3| x.map(|q| (q/radius).floor() as i64);
    let mut result=Vec::with_capacity(target);
    let mut rng=p.seed;
    for _ in 0..p.count.saturating_mul(32) {
        if result.len()>=target { break }
        let q=area*random(&mut rng);
        let chosen=cdf.partition_point(|x|x.0<=q).min(cdf.len()-1);
        let (_,host,regions)=cdf[chosen];
        let u=random(&mut rng).sqrt();
        let v=random(&mut rng);
        let mut b=[1.0-u,u*(1.0-v),u*v];
        let corners=host.map(|i|at(&asset.positions,i));
        let longest=(0..3).map(|i|len(sub(corners[i],corners[(i+1)%3]))).fold(0.0,f64::max);
        if longest<p.spacing*0.2 {
            let best=(0..3).max_by(|&i,&j|b[i].total_cmp(&b[j])).unwrap();
            b=[0.0;3]; b[best]=1.0;
        }
        let region=regions[(0..3).max_by(|&i,&j|b[i].total_cmp(&b[j])).unwrap()];
        let point=blend(host,b,|i|at(&asset.positions,i));
        let local=[point[0],point[1]-asset.ground,point[2]];
        if random(&mut rng)>=p.selector.weight(local,&asset.regions[region as usize]) { continue }
        let c=coord(point);
        let mut near=false;
        for dx in -1i64..=1 { for dy in -1i64..=1 { for dz in -1i64..=1 {
            if let Some(a)=cells.get(&[c[0].saturating_add(dx),c[1].saturating_add(dy),c[2].saturating_add(dz)]) {
                near|=a.iter().any(|x|len(sub(*x,point))<radius);
            }
        }}}
        if near { continue }
        let normal=norm(blend(host,b,|i|at(&asset.normals,i)));
        if len(normal)<1e-8 { continue }
        cells.entry(c).or_default().push(point);
        result.push(Root{host,b,p:point,normal,region});
        
    }
    Ok(result)
}

fn influence(asset:&Asset, root:&Root) -> ([u16;4],[f32;4]) {
    if let Some(k)=root.b.iter().position(|&w|w==1.0) {
        let i=root.host[k]*4;
        return (asset.skin_index[i..i+4].try_into().unwrap(),asset.skin_weight[i..i+4].try_into().unwrap());
    }
    let mut combined=BTreeMap::new();
    for k in 0..3 {
        for j in 0..4 {
            let i=4*root.host[k]+j;
            *combined.entry(asset.skin_index[i]).or_insert(0.0)+=root.b[k]*asset.skin_weight[i] as f64;
        }
    }
    let mut w:Vec<_>=combined.into_iter().filter(|x|x.1>0.0).collect();
    w.sort_by(|a,b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    w.truncate(4);
    let sum=w.iter().map(|x|x.1).sum::<f64>();
    let (mut ix,mut weights)=([0u16;4],[0f32;4]);
    for (k,(id,v)) in w.into_iter().enumerate(){ ix[k]=id;weights[k]=(v/sum) as f32; }
    (ix,weights)
}

/// Copy host motion to each entire piece. The adaptive-shape producer also
/// calls this for late-created morphs after assembly.
pub fn carry_moves(pieces:&[CoverPiece], moves:&mut [[f32;3]]) {
    for p in pieces {
        let m=blend(p.host,p.barycentric,|i|moves[i].map(|x|x as f64)).map(|x|x as f32);
        for i in p.vertices.clone() { moves[i]=m; }
    }
}

pub fn append(asset:&mut Asset)->Result<()> {
    if asset.layout.cover.is_empty() { return Ok(()) }
    let host_indices=asset.indices.len();
    ensure!(host_indices/3<=row::MAX_AUTHORED_MESH_TRIANGLES,"cover source triangle limit exceeded");
    let mut total=0usize;
    let placements=asset.layout.cover.clone();
    for (index,p) in placements.iter().enumerate() {
        let roots=roots(asset,p,host_indices)?;
        if roots.is_empty() { continue }
        let mut row=p.variation.clone();
        row["count"]=j!(roots.len());
        // Use the existing interpolation/variation grammar, including numeric
        // field checks. Prototype params are nested exactly as ordinary rows.
        let part=j!({"uid":p.name,"part":"prims","params":p.params,"row":row});
        let variants=gb_core::row::cover_variants(&part,index)?;
        for (root,var) in roots.into_iter().zip(variants) {
            let params=&var["params"];
            let upper=validate_prototype(&p.name,params)?;
            total=total.checked_add(upper).context("cover triangles overflow")?;
            ensure!(total<=gb_core::row::MAX_AUTHORED_MESH_TRIANGLES,"cover generated triangle limit exceeded");
            let shape=gb_parts::prims::prims(&p.name,1.0,"",[0.0;3],"host",params,0.008)?;
            ensure!(shape.bones.is_empty() && !shape.meshes.is_empty(),"cover {}: prototype must be direct meshes without bones",p.name);
            let n=root.normal;
            let tangent=p.flow.map(|f|sub(f,scale(n,dot(f,n))));
            let fallback=if n[0].abs()<0.8 {[1.0,0.0,0.0]} else {[0.0,0.0,1.0]};
            let y=tangent.filter(|t|len(*t)>1e-8).map(norm).unwrap_or(n);
            let z=if dot(y,n).abs()<0.8 { n } else { norm(cross(fallback,y)) };
            let x=norm(cross(y,z));
            let z=cross(x,y);
            let transform=|v:V3|add(add(scale(x,v[0]),scale(y,v[1])),scale(z,v[2]));
            let (weights_i,weights_w)=influence(asset,&root);
            let vstart=asset.vertex_count();
            let istart=asset.indices.len();
            let rest=(!asset.rests.is_empty()).then(||blend(root.host,root.b,|i|asset.rests[i]));
            for mesh in shape.meshes {
                let off=u32::try_from(asset.vertex_count()).context("cover vertex offset exceeds u32")?;
                let placed:Vec<f32>=mesh.positions.chunks_exact(3).flat_map(|v|add(root.p,transform([v[0] as f64,v[1] as f64,v[2] as f64])).map(|x|x as f32)).collect();
                let normals=crate::asset::vertex_normals(&placed,&mesh.indices);
                for i in 0..placed.len()/3 {
                    if let Some(rest)=rest { asset.rests.push(add(rest,sub(at(&placed,i),root.p))); }
                    asset.skin_index.extend(weights_i);
                    asset.skin_weight.extend(weights_w);
                    asset.region.push(root.region);
                    let tone=crate::asset::srgb_to_linear(mesh.tone.unwrap_or(crate::CLAY_TONE)) as f32;
                    asset.colors.extend([tone;3]);
                }
                asset.positions.extend(placed);
                asset.normals.extend(normals);
                asset.indices.extend(mesh.indices.into_iter().map(|i|i+off));
            }
            let vend=asset.vertex_count();
            asset.cover.push(CoverPiece{vertices:vstart..vend,indices:istart..asset.indices.len(),host:root.host,barycentric:root.b,root:root.p,region:root.region});
        }
    }
    let count=asset.vertex_count();
    for shape in &mut asset.shapes {
        shape.moves.resize(count,[0.0;3]);
        shape.normals.resize(count,[0.0;3]);
        carry_moves(&asset.cover,&mut shape.moves);
    }
    if !asset.rings.on.is_empty() { asset.rings.on.resize(count,0); }
    asset.report["vertices"]=j!(count);
    asset.report["triangles"]=j!(asset.indices.len()/3);
    let (lo,hi)=asset.bounds();
    asset.report["bounds"]=j!({"min":lo,"max":hi});
    asset.report["cover"]=j!({"pieces":asset.cover.len(),"hostTriangles":host_indices/3,"pieceTriangles":(asset.indices.len()-host_indices)/3});
    crate::invariants::validate(asset)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recipe()->gb_core::Recipe { gb_core::Recipe(j!({
        "format":"globberator.recipe","name":"cover_test",
        "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},{"id":"b","z":0,"w":0.2,"h":0.2},{"id":"c","z":0.5,"w":0.2,"h":0.2}],
        "body":{"part":"spine_body"},"clay":{"voxel":0.03}
    })) }
    fn placement()->Value { j!({"params":{"shapes":[{"type":"plate","length":0.03,"width":0.012,"segments":[2,2]}]},"on":"body","spacing":0.08,"count":30,"seed":4}) }
    #[test]
    fn roots_and_geometry_are_repeatable_and_keep_the_host() {
        let base=recipe();
        let a=crate::assemble(&base,&Default::default()).unwrap();
        let mut r=base;
        r.0["cover"]=j!({"test":placement()});
        let b=crate::assemble(&r,&Default::default()).unwrap();
        let c=crate::assemble(&r,&Default::default()).unwrap();
        assert!(!b.cover.is_empty() && b.cover.len()<=30);
        assert_eq!(b.positions,c.positions);
        assert_eq!(b.indices,c.indices);
        assert_eq!(&b.positions[..a.positions.len()],a.positions.as_slice());
        assert_eq!(&b.indices[..a.indices.len()],a.indices.as_slice());
        assert_eq!(&b.skin_index[..a.skin_index.len()],a.skin_index.as_slice());
        assert_eq!(&b.skin_weight[..a.skin_weight.len()],a.skin_weight.as_slice());
        for p in &b.cover {
            assert!(p.host.iter().all(|&i|i<a.vertex_count()));
            assert!(len(sub(p.root,blend(p.host,p.barycentric,|i|at(&a.positions,i))))<1e-7);
            assert!(b.indices[p.indices.clone()].iter().all(|&i|p.vertices.contains(&(i as usize))));
            for i in p.vertices.clone() {
                assert_eq!(b.skin_index[4*i..4*i+4],b.skin_index[4*p.vertices.start..4*p.vertices.start+4]);
                assert_eq!(b.skin_weight[4*i..4*i+4],b.skin_weight[4*p.vertices.start..4*p.vertices.start+4]);
            }
        }
        let mut moves=vec![[0.0;3];b.vertex_count()];
        for (i,v) in moves[..a.vertex_count()].iter_mut().enumerate() { *v=[i as f32,2.0,-1.0]; }
        carry_moves(&b.cover,&mut moves);
        for p in &b.cover {
            let delta=blend(p.host,p.barycentric,|i|moves[i].map(|v|v as f64)).map(|v|v as f32);
            assert!(moves[p.vertices.clone()].iter().all(|&m|m==delta));
        }
    }
    #[test]
    fn unsupported_prototype_and_resource_limit_fail() {
        let mut r=recipe();
        let mut p=placement();
        p["params"]["shapes"][0]["type"]=j!("ellipsoid");
        r.0["cover"]=j!({"test":p});
        let error=crate::layout(&r).err().unwrap();
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.as_ref()),("cover.unsupportedPrototype","/cover/test/params/shapes/0/type",Some(&j!("ellipsoid"))));
        assert_eq!(d.allowed["enum"],j!(["plate","mesh"]));
        let mut p=placement();p["count"]=j!(8193);
        r.0["cover"]=j!({"test":p});
        let error=crate::layout(&r).err().unwrap();
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.as_ref()),("cover.instanceLimit","/cover/test/count",Some(&j!(8193))));
        assert_eq!(d.allowed["maximum"],j!(8192));
    }
}
