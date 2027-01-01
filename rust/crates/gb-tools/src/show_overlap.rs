//! Actual posed overlap samples for the optional review coloring. The same
//! contact sampler as motion touch supplies per-location depth, not warnings.
use crate::{render::Source, show::Measurement};
use anyhow::{ensure, Context, Result};
use gb_core::math::{len, sub};
use gb_motion::touch::{face_parts, DepthSample, Mesh, Pair, Patch, Posed};
use gb_render::Scene;
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};

const MAX_PAIRS: usize = 16_384;

struct Flat {
    positions: Vec<f32>,
    normals: Vec<f32>,
    indices: Vec<u32>,
    /// Inclusive face start for each scene primitive, plus final face count.
    offsets: Vec<usize>,
}

fn flat(scene: &Scene) -> Result<Flat> {
    let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    let mut offsets = vec![0];
    for m in &scene.meshes {
        ensure!(m.positions.len()%3==0 && m.normals.len()==m.positions.len() &&
            m.indices.len()%3==0 && m.positions.iter().chain(&m.normals).all(|x| x.is_finite()),
            "overlap review requires finite triangle positions and matching normals");
        let base = u32::try_from(positions.len()/3).context("overlap vertex offset exceeds u32")?;
        let count = u32::try_from(m.positions.len()/3).context("overlap vertices exceed u32")?;
        ensure!(base.checked_add(count).is_some(), "overlap review has too many vertices");
        ensure!(m.indices.iter().all(|&i| i<count), "overlap triangle index outside its primitive");
        positions.extend_from_slice(&m.positions);
        normals.extend_from_slice(&m.normals);
        indices.extend(m.indices.iter().map(|i| i+base));
        offsets.push(indices.len()/3);
    }
    ensure!(!indices.is_empty() && indices.len()/3 <= u32::MAX as usize, "overlap review needs addressable triangles");
    Ok(Flat { positions, normals, indices, offsets })
}

/// Name the *actual rendered faces*. Native region attributes are preferred;
/// other files expose selected mesh-node names, not presumed anatomy.
fn groups(src:&Source,rest:&Scene)->Result<(BTreeMap<String,Vec<usize>>,String)> {
    let mut named: BTreeMap<String,Vec<usize>> = BTreeMap::new();
    let scope;
    match src {
        Source::Asset { asset, .. } => {
            ensure!(rest.meshes.len()==1 && rest.meshes[0].indices==asset.indices &&
                rest.meshes[0].positions.len()/3==asset.region.len() &&
                asset.region.iter().all(|&r|(r as usize)<asset.regions.len()), "preview region identity differs from the rendered skin");
            for (f,r) in face_parts(&asset.indices,&asset.region).into_iter().enumerate() {
                named.entry(asset.regions[r as usize].clone()).or_default().push(f);
            }
            scope = "native preview region ownership".to_string();
        }
        Source::Glb { glb, lod, .. } => {
            let parts=glb.review_mesh_parts(*lod)?;
            ensure!(parts.len()==rest.meshes.len(),"rendered primitive identity changed");
            let j=&glb.glb.json;
            let regions:Vec<_>=j["scenes"][0]["extras"]["globberator"]["regions"].as_array().into_iter().flatten()
                .map(|s|s.as_str().unwrap_or("").to_string()).collect();
            let mut fallback=0usize;
            let mut face0=0usize;
            for (mi,((node,pi,label),m)) in parts.into_iter().zip(&rest.meshes).enumerate() {
                let mesh=j["nodes"][node]["mesh"].as_u64().context("rendered mesh identity")? as usize;
                let prim=&j["meshes"][mesh]["primitives"][pi];
                let mut owned=false;
                if glb.native_render() && !regions.is_empty() {
                    if let Some(a)=prim["attributes"]["_REGION"].as_u64() {
                        let (values,width)=glb.glb.read(a as usize)?;
                        if width==1 && values.len()==m.positions.len()/3 &&
                            values.iter().all(|&r| r.is_finite() && r>=0. && r.fract()==0. && r<(regions.len() as f64) && !regions[r as usize].is_empty()) {
                            let own:Vec<u32>=values.iter().map(|&r|r as u32).collect();
                            for (f,r) in face_parts(&m.indices,&own).into_iter().enumerate() {
                                named.entry(regions[r as usize].clone()).or_default().push(face0+f);
                            }
                            owned=true;
                        }
                    }
                }
                if !owned {
                    let mut label=if glb.native_render() { format!("node:{node}/primitive:{pi}") } else { label };
                    // Avoid conflating a fallback identity with a native region.
                    if glb.native_render() {
                        while regions.contains(&label) || named.contains_key(&label) { label=format!("{label}/mesh:{mi}"); }
                        fallback+=1;
                    }
                    named.entry(label).or_default().extend(face0..face0+m.indices.len()/3);
                }
                face0+=m.indices.len()/3;
            }
            scope = if glb.native_render() {
                format!("native GLB region ownership; {fallback} primitives without usable region ownership use node/primitive identity")
            } else { "selected external GLB mesh-node identity, all its rendered primitives; no inferred anatomy".into() };
        }
    }
    named.retain(|_,faces|!faces.is_empty());
    ensure!(!named.is_empty(),"overlap review found no named triangle surfaces");
    Ok((named,scope))
}

struct NamedPair { names: [String;2], pair: Pair }

/// Rest geometry, region patches and pair adjacency are shared across all
/// requested times. No rebuild or pose measurement per camera.
pub(crate) struct Prepared {
    mesh: Mesh,
    offsets: Vec<usize>,
    pairs: Vec<NamedPair>,
    names: Vec<String>,
    faces: BTreeMap<String,Vec<usize>>,
    /// One-based rest-welded component per flattened rendered face.
    components: Vec<usize>,
    scope: String,
    units: String,
}

impl Prepared {
    pub(crate) fn new(src:&Source,rest:&Scene,between:Option<(&str,&str)>)->Result<Self> {
        let flat=flat(rest)?;
        let (named,scope)=groups(src,rest)?;
        let components:Vec<usize>=crate::show_floor_pieces::rest_component_ids(src,rest)?.into_iter().flatten().collect();
        ensure!(components.len()==flat.indices.len()/3,"overlap component attribution differs from rendered triangle order");
        let names:Vec<String>=named.keys().cloned().collect();
        let selected:Vec<[usize;2]>=if let Some((a,b))=between {
            let find=|s:&str|names.iter().position(|x|x==s)
                .with_context(||format!("unknown overlap surface {s:?}; have {}",names.join(", ")));
            vec![[find(a)?,find(b)?]]
        } else {
            let n=names.len();
            let pairs=n.checked_add(1).and_then(|m|n.checked_mul(m)).map(|p|p/2).context("overlap pair count overflow")?;
            ensure!(pairs<=MAX_PAIRS,"overlap review requests {pairs} pairs (limit {MAX_PAIRS}); choose --between A,B");
            (0..n).flat_map(|a|(a..n).map(move|b|[a,b])).collect()
        };
        // For a named pair, create only those two patches. A self pair is a
        // single surface against itself, as in motion touch.
        let mesh=Mesh::new(flat.positions,flat.indices);
        let mut patches:BTreeMap<usize,Arc<Patch>>=BTreeMap::new();
        for &i in selected.iter().flatten() {
            if patches.contains_key(&i) { continue; }
            let faces=&named[&names[i]];
            // Lists were made by walking triangle order.
            patches.insert(i,Arc::new(Patch::new(&mesh,&|f|faces.binary_search(&f).is_ok())));
        }
        let pairs=selected.into_iter().map(|[a,b]|NamedPair {
            names:[names[a].clone(),names[b].clone()],
            // Do not filter existing overlaps by intent or rest mounting;
            // shared-skin seat geometry is still treated separately.
            pair:Pair::new(&mesh,patches[&a].clone(),(a!=b).then(||patches[&b].clone()),None,&|_,_|false),
        }).collect();
        let units=match src { Source::Asset{..}=>"recipe units", Source::Glb{..}=>"m" }.to_owned();
        Ok(Self{mesh,offsets:flat.offsets,pairs,names,faces:named,components,scope,units})
    }

    fn local(&self,face:usize)->Option<(usize,usize)> {
        if face>=*self.offsets.last()? { return None; }
        let mesh=self.offsets.partition_point(|&start|start<=face)-1;
        Some((mesh,face-self.offsets[mesh]))
    }

    pub(crate) fn measure(&self,posed:&Scene,clip:Option<&str>,t:f64)->Result<Measurement> {
        let flat=flat(posed)?;
        ensure!(flat.indices==self.mesh.indices && flat.offsets==self.offsets && flat.positions.len()==self.mesh.rest.len(),
            "overlap pose topology differs from the prepared rest skin");
        let pose=Posed::new(flat.positions,flat.normals);
        if self.pairs.len()>2 { pose.cross_all(&self.mesh); }
        let enough=1e-3*self.mesh.height();
        // Local samples color only a face that actually supplied a depth.
        // Gray does not assert continuous clearance or an observed zero.
        let mut values:Vec<Option<f64>>=vec![None;self.mesh.indices.len()/3];
        let mut peak:Option<(usize,DepthSample)>=None;
        let mut samples=0usize;
        let mut rejected=0usize;
        let mut approximate=0usize;
        let mut seat=0.0f64;
        let mut doubt_count=0usize;
        let mut pairs_with_depth=0usize;
        let mut uncertain=Vec::new();
        let mut estimated_depth=0.0f64;
        // Guard against welding rest-identical corners whose actual animated
        // positions differ. Do not paint a depth onto another triangle.
        let tolerance=(1e-5*self.mesh.height()).max(1e-8);
        for (i,pair) in self.pairs.iter().enumerate() {
            let mut local_max=0.0f64;
            let reading=pair.pair.measure_depths(&self.mesh,&pose,enough,&mut |s|{
                if self.local(s.source.face).is_none() || self.local(s.target.face).is_none() ||
                    !s.depth.is_finite() || s.depth<=0.0 ||
                    ![s.source,s.target].iter().all(|spot|spot.share.iter().all(|v|v.is_finite() && *v>=-1e-5 && *v<=1.00001) &&
                        (spot.share.iter().sum::<f64>()-1.).abs()<=1e-5) ||
                    !s.source_point.iter().chain(&s.target_point).all(|x|x.is_finite()) { rejected+=1;return; }
                let [a,b]=[s.source,s.target].map(|spot|self.mesh.at(&pose.p,spot));
                if len(sub(a,s.source_point))>tolerance || len(sub(b,s.target_point))>tolerance ||
                    (len(sub(a,b))-s.depth).abs()>tolerance { rejected+=1;return; }
                samples+=1;
                approximate+=usize::from(s.estimated);
                local_max=local_max.max(s.depth);
                let cell=&mut values[s.source.face];
                if cell.is_none_or(|d|s.depth>d) { *cell=Some(s.depth); }
                if peak.as_ref().is_none_or(|(_,p)|s.depth>p.depth) { peak=Some((i,s)); }
            });
            if local_max>0.0 { pairs_with_depth+=1; }
            seat=seat.max(reading.seat);
            if let Some(reason)=reading.doubt {
                doubt_count+=1;
                if reading.depth>local_max+tolerance { estimated_depth=estimated_depth.max(reading.depth); }
                if uncertain.len()<16 { uncertain.push(json!({"between":pair.names,"reason":reason,
                    "pairDepth":reading.depth,"largestLocalDepth":local_max})); }
            }
        }
        let painted=values.iter().filter(|x|x.is_some()).count();
        let mut summary=json!({"clip":clip,"time":t,"surfaceIdentity":self.scope,"surfaces":self.names,
            "pairsAttempted":self.pairs.len(),"pairsWithLocalDepth":pairs_with_depth,"trianglesWithDepth":painted,"totalTriangles":values.len(),
            "localDepthSamples":samples,"approximateLocalSamples":approximate,"unmappedSamples":rejected,
            "uncertainPairs":doubt_count,"uncertainExamples":uncertain,"largestPairEstimate":estimated_depth,
            "largestSeparateSeatFoldDepth":seat,"touchTolerance":enough,"units":self.units,
            "coverage":"raw sampled inside distances, no rest/intent filter; a corner sample colors its incident same-patch faces. Shared seats and sheet-through pair estimates are separate measurements. A gray triangle has no localized positive sample, not proven clear."});
        let mut cover=None;
        let (priority,peak_face)=if let Some((i,s))=peak {
            let names=&self.pairs[i].names;
            let has=|name:&String,face|self.faces.get(name).is_some_and(|row|row.binary_search(&face).is_ok());
            // A cover is the *other* measured patch, independent of pair
            // order. Only omit it when the two witness faces identify
            // opposite, disjoint patches; never remove source skin on an
            // ambiguous or self-contact.
            let opposite=if names[0]==names[1] {None} else {
                match ([has(&names[0],s.source.face),has(&names[1],s.source.face)],
                       [has(&names[0],s.target.face),has(&names[1],s.target.face)]) {
                    ([true,false],[false,true])=>Some((&names[0],&names[1])),
                    ([false,true],[true,false])=>Some((&names[1],&names[0])),
                    _=>None
                }
            };
            let mut witness_parts=None;
            let source_component=self.components[s.source.face];
            let target_component=self.components[s.target.face];
            // A named mesh may contain many loose components (e.g. a
            // third-party robot). Exact rest-welded component identity is
            // enough to omit the target component even for a self pair.
            // For distinct named patches still require unambiguous,
            // disjoint provenance, as before.
            let disjoint=opposite.is_some_and(|(source_part,other)| {
                let source_faces=&self.faces[source_part];
                let hidden_faces=&self.faces[other];
                !source_faces.iter().any(|f|hidden_faces.binary_search(f).is_ok())
            });
            let known_pair=if names[0]==names[1] {
                has(&names[0],s.source.face)&&has(&names[0],s.target.face)
            }else{disjoint};
            if known_pair && source_component!=target_component {
                let mask:Vec<Vec<bool>>=self.offsets.windows(2)
                    .map(|r|(r[0]..r[1]).map(|f|self.components[f]==target_component).collect()).collect();
                let count=mask.iter().flatten().filter(|&&hide|hide).count();
                if count>0 {
                    let (source_part,other)=opposite.unwrap_or((&names[0],&names[1]));
                    summary["hiddenCover"]=json!({"kind":"component","component":target_component,
                        "sourceComponent":source_component,"part":other,"triangles":count,
                        "identity":"rest-welded component; same IDs as pieces view for selected geometry"});
                    witness_parts=Some((source_part,other));
                    cover=Some(mask);
                }
            }
            // A known pair of disjoint named patches on joined skin may
            // still have useful explicit part attribution. Keep that
            // established close-up path, never omit an entire shared
            // component.
            if cover.is_none() && disjoint {
                if let Some((source_part,other))=opposite {
                    let hidden_faces=&self.faces[other];
                    let mask:Vec<Vec<bool>>=self.offsets.windows(2)
                        .map(|r|(r[0]..r[1]).map(|f|has(other,f)).collect()).collect();
                    let count=mask.iter().flatten().filter(|&&hide|hide).count();
                    if count==hidden_faces.len() && count>0 {
                        summary["hiddenCover"]=json!({"kind":"part","part":other,"triangles":count});
                        witness_parts=Some((source_part,other));
                        cover=Some(mask);
                    }
                }
            }
            if cover.is_none() {
                summary["coverNote"]=json!(if names[0]==names[1] && source_component==target_component {
                    "self-contact on the same rest-welded component; no skin omitted"
                } else {"covering-patch identity is ambiguous; no skin omitted"});
            }
            let source=self.local(s.source.face).unwrap();
            let target=self.local(s.target.face).unwrap();
            let mut parts=self.pairs[i].names.clone();
            // A named pair's two identities describe the contact; the
            // source/target triangle indices are exact even if their order
            // is opposite to the requested pair order.
            parts.sort();
            summary["peakParts"]=json!(parts);
            summary["peakName"]=json!(format!("{} / {}",parts[0],parts[1]));
            summary["peakDepth"]=json!(s.depth);
            summary["peakWitness"]=json!({"source":{"mesh":source.0,"triangle":source.1,"component":source_component,"barycentric":s.source.share,"point":s.source_point},
                "target":{"mesh":target.0,"triangle":target.1,"component":target_component,"barycentric":s.target.share,"point":s.target_point},"estimated":s.estimated});
            if let Some((source_part,other))=witness_parts {
                summary["peakWitness"]["source"]["part"]=json!(source_part);
                summary["peakWitness"]["target"]["part"]=json!(other);
            }
            (s.depth,Some(source))
        } else { summary["peakDepth"]=Value::Null;(0.0,None) };
        let values=self.offsets.windows(2).map(|r|values[r[0]..r[1]].to_vec()).collect();
        Ok(Measurement{values,priority,peak:peak_face,summary,units:self.units.clone(),cover})
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use gb_render::RenderMesh;

    // Separate closed blocks, tessellated enough to supply interior samples.
    fn block(at:[f32;3],half:[f32;3],n:u32)->RenderMesh {
        let mut m=RenderMesh::default();
        for axis in 0..3 { for side in [-1.0f32,1.0] {
            let (u,v)=((axis+1)%3,(axis+2)%3);
            let base=(m.positions.len()/3) as u32;
            for i in 0..=n { for j in 0..=n {
                let mut p=[0.;3];p[axis]=side;p[u]=2.*i as f32/n as f32-1.;p[v]=2.*j as f32/n as f32-1.;
                m.positions.extend([0,1,2].map(|k|at[k]+half[k]*p[k]));
                let mut normal=[0.;3];normal[axis]=side;m.normals.extend(normal);
            }}
            let id=|i:u32,j:u32|base+i*(n+1)+j;
            for i in 0..n { for j in 0..n {
                let [a,b,c,d]=[id(i,j),id(i+1,j),id(i+1,j+1),id(i,j+1)];
                m.indices.extend(if side>0. {[a,b,c,a,c,d]}else{[a,c,b,a,d,c]});
            }}
        }}
        m
    }

    #[test]
    fn exact_scene_face_depth_and_barycentric_witness_share_identity() {
        let rest=Scene{meshes:vec![block([0.1,50.7,0.],[0.2,0.3,0.2],3),block([0.;3],[1.,0.5,1.],6)],joints:vec![]};
        let posed=Scene{meshes:vec![block([0.1,0.7,0.],[0.2,0.3,0.2],3),block([0.;3],[1.,0.5,1.],6)],joints:vec![]};
        let f=flat(&rest).unwrap();
        let boundary=f.offsets[1];
        let total=f.offsets[2];
        let mesh=Mesh::new(f.positions,f.indices);
        let pair=Pair::new(&mesh,Arc::new(Patch::new(&mesh,&|f|f<boundary)),Some(Arc::new(Patch::new(&mesh,&|f|f>=boundary))),None,&|_,_|false);
        let faces=BTreeMap::from([
            ("moving".to_string(),(0..boundary).collect()),
            ("body".to_string(),(boundary..f.offsets[2]).collect())
        ]);
        let mut prepared=Prepared{mesh,offsets:f.offsets,pairs:vec![NamedPair{names:["moving".into(),"body".into()],pair}],
            names:vec!["moving".into(),"body".into()],faces,components:vec![1;boundary].into_iter().chain(std::iter::repeat_n(2, total-boundary)).collect(),scope:"test".into(),units:"m".into()};
        let clear=prepared.measure(&rest,None,0.).unwrap();
        assert!(clear.values.iter().flatten().all(|c|c.is_none()) && clear.peak.is_none());
        assert!(clear.cover.is_none());
        let result=prepared.measure(&posed,Some("act"),0.2).unwrap();
        let (mi,face)=result.peak.unwrap();
        assert!((result.values[mi][face].unwrap()-0.1).abs()<1e-5);
        let witness=&result.summary["peakWitness"];
        assert_eq!(witness["source"]["mesh"],mi);
        assert_eq!(witness["source"]["triangle"],face);
        let pos=|name:&str| {
            let w=&witness[name];let m=&posed.meshes[w["mesh"].as_u64().unwrap() as usize];
            let f=w["triangle"].as_u64().unwrap() as usize;
            let share=w["barycentric"].as_array().unwrap();
            [0,1,2].map(|k|(0..3).map(|i|m.positions[3*m.indices[3*f+i] as usize+k] as f64*share[i].as_f64().unwrap()).sum::<f64>())
        };
        assert!((len(sub(pos("source"),pos("target")))-result.priority).abs()<1e-5);
        assert!(result.summary["localDepthSamples"].as_u64().unwrap()>0);
        let target_mesh=witness["target"]["mesh"].as_u64().unwrap() as usize;
        let target_face=witness["target"]["triangle"].as_u64().unwrap() as usize;
        assert_ne!(mi,target_mesh);
        let mask=result.cover.as_ref().expect("disjoint measured other part has a cover mask");
        assert!(!mask[mi][face] && mask[target_mesh][target_face]);
        assert!(mask[mi].iter().all(|&x|!x));
        assert!(mask[target_mesh].iter().all(|&x|x));
        let actual_names=["moving","body"];
        assert_eq!(witness["source"]["part"],actual_names[mi]);
        assert_eq!(witness["target"]["part"],actual_names[target_mesh]);
        assert_eq!(result.summary["hiddenCover"]["part"],actual_names[target_mesh]);
        assert_eq!(result.summary["hiddenCover"]["triangles"],mask[target_mesh].len());
        // Even ambiguity elsewhere in the two groups must not hide any
        // of the source patch. Preserve the actual measured witness.
        let source_global=prepared.offsets[mi]+face;
        let group=prepared.faces.get_mut(actual_names[target_mesh]).unwrap();
        group.push(source_global);
        group.sort_unstable();
        let ambiguous=prepared.measure(&posed,Some("act"),0.2).unwrap();
        assert!(ambiguous.cover.is_none());
        assert_eq!(ambiguous.peak,result.peak);
        assert_eq!(ambiguous.priority,result.priority);
        assert_eq!(ambiguous.values,result.values);
    }
}
