use super::*;

struct Morph{pos:Vec<f64>,norm:Vec<f64>,has_norm:bool}
fn layer_element(name:&'static str,values:&'static str,data:Vec<f64>)->N{
    N::with(name,vec![P::I(0)],vec![N::new("Version",vec![P::I(101)]),N::new("Name",vec![s(if name=="LayerElementUV"{"UVMap"}else{""})]),
        N::new("MappingInformationType",vec![s("ByVertice")]),N::new("ReferenceInformationType",vec![s("Direct")]),N::new(values,vec![P::DA(data)])])
}
fn layer_ref(name:&str)->N{N::with("LayerElement",vec![],vec![N::new("Type",vec![s(name)]),N::new("TypedIndex",vec![P::I(0)])])}
fn account(value:&mut usize,add:usize,limit:usize,label:&str)->Result<()>{
    *value=value.checked_add(add).with_context(||format!("{label} overflow"))?;ensure!(*value<=limit,"{label} exceeds {limit}");Ok(())
}
pub(super) fn emit(ctx:&mut Scene<'_>,node_i:usize,node:&Value)->Result<()>{
    let glb=ctx.glb;let doc=&glb.json;let mesh_i=index(&node["mesh"],"node mesh")?;let mesh=indexed(doc,"meshes",mesh_i)?;
    let name=mesh["name"].as_str().map(str::to_owned).unwrap_or_else(||format!("Mesh_{mesh_i}"));ensure!(!name.contains('\0'),"mesh name contains a zero byte");
    let prims=list(mesh,"primitives")?;ensure!(!prims.is_empty(),"mesh has no primitives");
    let target_count=list(&prims[0],"targets")?.len();
    account(&mut ctx.targets,target_count,ctx.limits.max_morph_targets,"blend shape target count")?;ctx.account(target_count,1024)?;
    let skin=node.get("skin").map(|k|index(k,"skin").and_then(|i|indexed(doc,"skins",i))).transpose()?;
    let mut joints=Vec::new();let mut ibms=Vec::new();
    if let Some(skin)=skin {
        for j in list(skin,"joints")?{let j=index(j,"skin joint")?;ensure!(j<ctx.model_ids.len()&&ctx.model_ids[j]!=0,"skin joint outside selected scene");joints.push(j);}
        ensure!(!joints.is_empty()&&joints.len()<=ctx.limits.max_bones,"invalid skin joint count");
        ensure!(joints.iter().copied().collect::<BTreeSet<_>>().len()==joints.len(),"duplicate skin joint");
        let mats=if let Some(a)=skin.get("inverseBindMatrices"){Some(read(ctx.glb,a,16,joints.len(),"inverseBindMatrices")?)}else{None};
        for i in 0..joints.len(){
            let mat:Mat=if let Some(m)=&mats{m[i*16..i*16+16].try_into().unwrap()}else{IDENTITY};
            ensure!(mat[3].abs()<1e-8&&mat[7].abs()<1e-8&&mat[11].abs()<1e-8&&(mat[15]-1.).abs()<1e-8,"projective inverse bind matrix unsupported");ibms.push(mat);
        }
    }
    let mut vertex=Vec::new();let mut polys=Vec::new();let mut normals=Vec::new();let mut uv=Vec::new();let mut colors=Vec::new();
    let mut materials=Vec::<i64>::new();let mut mat_rows=Vec::new();
    let mut clusters:Vec<(Vec<i32>,Vec<f64>)>=(0..joints.len()).map(|_|(vec![],vec![])).collect();
    let mut morphs:Vec<Morph>=(0..target_count).map(|_|Morph{pos:vec![],norm:vec![],has_norm:false}).collect();
    let first=&prims[0]["attributes"];let has_normal=first.get("NORMAL").is_some();let has_uv=first.get("TEXCOORD_0").is_some();let has_color=first.get("COLOR_0").is_some();
    for (pi,prim) in prims.iter().enumerate(){
        ensure!(prim["mode"].as_u64().unwrap_or(4)==4,"meshes[{mesh_i}].primitives[{pi}]: only triangle primitives are supported");
        ensure!(prim.get("extensions").is_none(),"mesh primitive extension has no guaranteed plain geometry representation");
        let attr=prim["attributes"].as_object().context("primitive attributes missing")?;
        let pos_a=index(attr.get("POSITION").context("primitive has no POSITION")?,"POSITION")?;
        let (count,comps)=ctx.glb.shape(pos_a)?;ensure!(comps==3&&count>0,"invalid POSITION shape");
        account(&mut ctx.vertices,count,ctx.limits.max_vertices,"FBX control points")?;
        account(&mut ctx.morph_rows,count.checked_mul(target_count).context("morph row overflow")?,ctx.limits.max_morph_vertices,"FBX morph rows")?;
        ctx.account(count,256)?;ctx.account(count.checked_mul(target_count).context("morph array overflow")?,80)?;
        let base=vertex.len()/3;let (pos,_)=ctx.glb.read(pos_a)?;ensure!(pos.iter().all(|x|x.is_finite()),"nonfinite positions");vertex.extend(pos);
        let indices=if let Some(a)=prim.get("indices"){let ai=index(a,"indices")?;let (n,c)=ctx.glb.shape(ai)?;ensure!(c==1&&n%3==0,"invalid triangle indices");account(&mut ctx.corners,n,ctx.limits.max_expanded_vertices,"FBX triangle corners")?;
            let (v,_)=ctx.glb.read(ai)?;v.into_iter().map(|x|{ensure!(x>=0.&&x.fract()==0.&&x<count as f64,"triangle index outside vertex range");Ok(x as usize)}).collect::<Result<Vec<_>>>()?
        }else{ensure!(count%3==0,"unindexed triangle count not divisible by three");account(&mut ctx.corners,count,ctx.limits.max_expanded_vertices,"FBX triangle corners")?;(0..count).collect()};
        ensure!(!indices.is_empty(),"empty primitive");ctx.account(indices.len(),16)?;account(&mut ctx.morph_corner_rows,indices.len().checked_mul(target_count).context("morph corner count overflow")?,ctx.limits.max_morph_vertices,"FBX morph expanded corners")?;
        for tri in indices.chunks_exact(3){for (k,&vi) in tri.iter().enumerate(){let i=i32::try_from(base+vi)?;polys.push(if k==2{!i}else{i});}}
        for (key,have,n) in [("NORMAL",has_normal,3),("TEXCOORD_0",has_uv,2)]{
            ensure!(attr.contains_key(key)==have,"cannot merge primitives with different {key} layouts");
            if have {let vals=read(ctx.glb,&attr[key],n,count,key)?;if key=="NORMAL"{normals.extend(vals)}else{uv.extend(vals.chunks_exact(2).flat_map(|v|[v[0],1.-v[1]]));}}
        }
        ensure!(attr.contains_key("COLOR_0")==has_color,"cannot merge primitives with differing COLOR_0 layouts");
        if has_color{
            let ai=index(&attr["COLOR_0"],"COLOR_0")?;let (_,c)=ctx.glb.shape(ai)?;ensure!(c==3||c==4,"invalid COLOR_0 shape");let vals=read(ctx.glb,&attr["COLOR_0"],c,count,"COLOR_0")?;
            for row in vals.chunks_exact(c){colors.extend([row[0],row[1],row[2],row.get(3).copied().unwrap_or(1.)]);}
        }
        for k in attr.keys(){
            if !["POSITION","NORMAL","TEXCOORD_0","COLOR_0","JOINTS_0","WEIGHTS_0","JOINTS_1","WEIGHTS_1"].contains(&k.as_str()){
                if k.starts_with("JOINTS_")||k.starts_with("WEIGHTS_"){bail!("unsupported additional skin weight set {k}")}ctx.note_feature("meshAttribute","Mesh attribute is not reproduced",format!("meshes[{mesh_i}].primitives[{pi}]"),k,format!("meshes[{mesh_i}] attribute {k} is not reproduced"));
            }
        }
        let mat=material::emit(ctx,prim.get("material").map(|v|index(v,"material")).transpose()?,has_uv)?;
        let local=if let Some(k)=materials.iter().position(|&m|m==mat){k}else{materials.push(mat);materials.len()-1};
        mat_rows.extend(std::iter::repeat(i32::try_from(local)?).take(indices.len()/3));
        if joints.is_empty(){ensure!(!attr.contains_key("JOINTS_0")&&!attr.contains_key("WEIGHTS_0")&&!attr.contains_key("JOINTS_1")&&!attr.contains_key("WEIGHTS_1"),"skin attributes without node skin");}
        else{
            let j0=read(ctx.glb,attr.get("JOINTS_0").context("skinned primitive missing JOINTS_0")?,4,count,"JOINTS_0")?;
            let w0=read(ctx.glb,attr.get("WEIGHTS_0").context("skinned primitive missing WEIGHTS_0")?,4,count,"WEIGHTS_0")?;
            let second=attr.get("JOINTS_1").zip(attr.get("WEIGHTS_1")).map(|(j,w)|->Result<_>{Ok((read(ctx.glb,j,4,count,"JOINTS_1")?,read(ctx.glb,w,4,count,"WEIGHTS_1")?))}).transpose()?;
            ensure!(attr.contains_key("JOINTS_1")==attr.contains_key("WEIGHTS_1"),"unpaired skin influence set");
            for v in 0..count{
                let mut weights=BTreeMap::<usize,f64>::new();
                for (j,w) in std::iter::once((&j0,&w0)).chain(second.iter().map(|(j,w)|(j,w))){for k in 0..4{
                    let ji=j[4*v+k];let weight=w[4*v+k];ensure!(ji>=0.&&ji.fract()==0.&&ji<joints.len() as f64&&weight>=0.&&weight<=1.,"invalid skin influence");
                    if weight>0.{*weights.entry(ji as usize).or_default()+=weight;}
                }}
                let sum=weights.values().sum::<f64>();ensure!((sum-1.).abs()<0.01,"skin weights must sum to one; vertex {}",base+v);
                ensure!(weights.len()<=4,"more than four nonzero influences: existing FBX reader cannot preserve these");
                if (sum-1.).abs()>1e-6{ctx.note("skinWeightsNormalized","Skin weights normalized on export",format!("nodes[{node_i}].mesh"),format!("mesh {mesh_i}: skin weights normalized on export"));}for (j,w) in weights{clusters[j].0.push(i32::try_from(base+v)?);clusters[j].1.push(w/sum);}
            }
        }
        let targets=list(prim,"targets")?;ensure!(targets.len()==target_count,"primitive morph target counts differ");
        for (ti,target) in targets.iter().enumerate(){
            let row=&mut morphs[ti];let data=target.as_object().context("morph target must be object")?;
            for key in data.keys(){ensure!(key=="POSITION"||key=="NORMAL","unsupported morph attribute {key}");}
            if let Some(a)=data.get("POSITION"){row.pos.extend(read(ctx.glb,a,3,count,"morph POSITION")?)}else{row.pos.resize(row.pos.len()+3*count,0.);}
            if let Some(a)=data.get("NORMAL"){row.has_norm=true;row.norm.extend(read(ctx.glb,a,3,count,"morph NORMAL")?)}else{row.norm.resize(row.norm.len()+3*count,0.);}
        }
    }
    // Direct control-point layers preserve source seams because glTF vertices
    // are already split wherever corner attributes differ.
    let mut children=vec![N::new("GeometryVersion",vec![P::I(124)]),N::new("Vertices",vec![P::DA(vertex)]),N::new("PolygonVertexIndex",vec![P::IA(polys)])];
    let mut layer=vec![N::new("Version",vec![P::I(100)])];
    if has_normal{children.push(layer_element("LayerElementNormal","Normals",normals));layer.push(layer_ref("LayerElementNormal"));}
    if has_uv{children.push(layer_element("LayerElementUV","UV",uv));layer.push(layer_ref("LayerElementUV"));}
    if has_color{children.push(layer_element("LayerElementColor","Colors",colors));layer.push(layer_ref("LayerElementColor"));}
    children.push(N::with("LayerElementMaterial",vec![P::I(0)],vec![N::new("Version",vec![P::I(101)]),N::new("Name",vec![s("")]),N::new("MappingInformationType",vec![s("ByPolygon")]),N::new("ReferenceInformationType",vec![s("IndexToDirect")]),N::new("Materials",vec![P::IA(mat_rows)])]));
    layer.push(layer_ref("LayerElementMaterial"));children.push(N::with("Layer",vec![P::I(0)],layer));
    let geom=ctx.next();let model=ctx.model_ids[node_i];ctx.objects.push(N::with("Geometry",vec![P::L(geom),objname(&name,"Geometry"),s("Mesh")],children));ctx.connections.push(oo(geom,model));
    for m in materials{ctx.connections.push(oo(m,model));}
    if !joints.is_empty(){
        let skin_id=ctx.next();ctx.objects.push(N::with("Deformer",vec![P::L(skin_id),objname("Skin","Deformer"),s("Skin")],vec![N::new("Version",vec![P::I(101)]),N::new("Link_DeformAcuracy",vec![P::D(50.)]),N::new("SkinningType",vec![s("Linear")])]));ctx.connections.push(oo(skin_id,geom));
        let g=ctx.global[node_i];
        for (k,(indices,weights)) in clusters.into_iter().enumerate(){
            // The raw binary FBX Transform array is mesh-to-bone, not
            // the global-space matrix exposed by the FBX SDK. Preserve the
            // glTF IBM directly; TransformLink describes the corresponding
            // bone bind world matrix in the mesh's authored global frame.
            // Therefore evaluating the cluster at a posed joint J applies
            // J * IBM to mesh-local control points.
            let link=mul(g,inverse(ibms[k])?);
            ensure!(link.iter().all(|x|x.is_finite()),"nonfinite cluster bind");
            if link.iter().zip(ctx.global[joints[k]]).any(|(a,b)|(a-b).abs()>1e-6){ctx.note("skinBindLinkDerived","Bind link derived from the source IBM and mesh frame",format!("nodes[{node_i}].skin.joints[{k}]"),format!("mesh {mesh_i}: inverse bind matrix differs from current joint rest; bind link is derived from the authored mesh frame and source IBM (joint node {})",joints[k]));}
            let ci=ctx.next();
            ctx.objects.push(N::with("Deformer",vec![P::L(ci),objname(&format!("Cluster_{k}"),"SubDeformer"),s("Cluster")],vec![
                N::new("Version",vec![P::I(100)]),N::new("UserData",vec![s(""),s("")]),N::new("Indexes",vec![P::IA(indices)]),N::new("Weights",vec![P::DA(weights)]),
                N::new("Transform",vec![P::DA(ibms[k].to_vec())]),N::new("TransformLink",vec![P::DA(link.to_vec())]),N::new("Mode",vec![s("Normalize")])]));
            ctx.connections.push(oo(ci,skin_id));ctx.connections.push(oo(ctx.model_ids[joints[k]],ci));
        }
    }
    if target_count>0{
        let weights=node.get("weights").or_else(||mesh.get("weights"));
        let defaults=if let Some(a)=weights{let a=a.as_array().context("morph weights must be array")?;ensure!(a.len()==target_count,"morph weights length mismatch");a.iter().map(|v|v.as_f64().filter(|x|x.is_finite()).context("nonfinite morph default weight")).collect::<Result<Vec<_>>>()?}else{vec![0.;target_count]};
        let target_names=mesh["extras"]["targetNames"].as_array();
        let deformer=ctx.next();ctx.objects.push(N::with("Deformer",vec![P::L(deformer),objname("BlendShape","Deformer"),s("BlendShape")],vec![N::new("Version",vec![P::I(100)])]));ctx.connections.push(oo(deformer,geom));
        for (ti,m) in morphs.into_iter().enumerate(){
            ensure!((0.0..=1.0).contains(&defaults[ti]),"FBX blend shape default outside [0,1] is unsupported");
            let name=target_names.and_then(|a|a.get(ti)).and_then(Value::as_str).map(str::to_owned).unwrap_or_else(||format!("Target_{ti}"));
            ensure!(!name.contains('\0'),"morph target name contains a zero byte");let channel=ctx.next();let shape=ctx.next();ctx.morph_ids[node_i].push(channel);
            ctx.objects.push(N::with("Deformer",vec![P::L(channel),objname(&name,"SubDeformer"),s("BlendShapeChannel")],vec![N::new("Version",vec![P::I(100)]),N::new("DeformPercent",vec![P::D(100.*defaults[ti])]),N::new("FullWeights",vec![P::DA(vec![100.])])]));
            ctx.connections.push(oo(channel,deformer));
            let mut idx=vec![];let mut pos=vec![];let mut norm=vec![];
            for (i,(d,n)) in m.pos.chunks_exact(3).zip(m.norm.chunks_exact(3)).enumerate(){if d.iter().chain(n).any(|&x|x!=0.)||i==0{
                idx.push(i32::try_from(i)?);pos.extend(d);if m.has_norm{norm.extend(n);}
            }}
            let mut shape_children=vec![N::new("Version",vec![P::I(100)]),N::new("Indexes",vec![P::IA(idx)]),N::new("Vertices",vec![P::DA(pos)])];
            if m.has_norm{shape_children.push(N::new("Normals",vec![P::DA(norm)]));}
            ctx.objects.push(N::with("Geometry",vec![P::L(shape),objname(&name,"Geometry"),s("Shape")],shape_children));ctx.connections.push(oo(shape,channel));
        }
    }
    Ok(())
}
