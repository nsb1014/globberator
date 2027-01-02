use super::*;
fn color(v:&Value,default:[f64;3])->Result<[f64;3]>{let c=vecn(v,default)?;ensure!(c.iter().all(|x|(0.0..=1.0).contains(x)),"material color out of range");Ok(c)}
fn factor(v:&Value,key:&str,default:f64)->Result<f64>{match v.get(key){None=>Ok(default),Some(v)=>v.as_f64().filter(|x|x.is_finite()&&(0.0..=1.0).contains(x)).with_context(||format!("invalid material {key}"))}}
fn color_prop(name:&str,vec:[f64;3])->N{p(name,"ColorRGB","Color","",vec.into_iter().map(P::D).collect())}
pub(super) fn emit(ctx:&mut Scene<'_>,index_opt:Option<usize>,has_uv:bool)->Result<i64>{
    let key=index_opt.unwrap_or(usize::MAX);let glb=ctx.glb;let empty=json!({});
    let mat=if let Some(i)=index_opt{indexed(&glb.json,"materials",i)?}else{&empty};
    let pbr=&mat["pbrMetallicRoughness"];
    for info in [&pbr["baseColorTexture"],&mat["normalTexture"],&mat["emissiveTexture"]]{
        if !info.is_null(){ensure!(has_uv,"textured primitive has no TEXCOORD_0")}
    }
    if let Some(&i)=ctx.material_ids.get(&key){return Ok(i);}
    let name=mat["name"].as_str().map(str::to_owned).unwrap_or_else(||if index_opt.is_some(){format!("Material_{key}")}else{"DefaultMaterial".into()});
    let mat_context=index_opt.map(|i|format!("materials[{i}]")).unwrap_or_else(||"defaultMaterial".into());
    ensure!(!name.contains('\0'),"material name contains a zero byte");let base=vecn(&pbr["baseColorFactor"],[1.;4])?;ensure!(base.iter().all(|x|(0.0..=1.0).contains(x)),"material baseColorFactor out of range");
    let metallic=factor(pbr,"metallicFactor",1.)?;let rough=factor(pbr,"roughnessFactor",1.)?;
    let emissive=color(&mat["emissiveFactor"],[0.;3])?;
    let alpha_mode=mat["alphaMode"].as_str().unwrap_or("OPAQUE");
    ensure!(["OPAQUE","MASK","BLEND"].contains(&alpha_mode),"invalid alphaMode");
    // Standard Phong fallback plus Blender's PBR extension properties. FBX
    // consumers may ignore the latter; do not call this a lossless material conversion.
    let transparency=if alpha_mode=="OPAQUE"{0.}else{1.-base[3]};
    let mut properties=vec![color_prop("DiffuseColor",[base[0],base[1],base[2]]),prop_num("DiffuseFactor",1.),
        color_prop("EmissiveColor",emissive),prop_num("EmissiveFactor",1.),prop_num("TransparencyFactor",transparency),
        prop_num("Shininess",((1.-rough).powi(2)*100.).clamp(0.,100.)),prop_num("SpecularFactor",metallic),
        prop_num("Maya|metalness",metallic),prop_num("Maya|roughness",rough)];
    properties.push(p("DoubleSided","bool","","",vec![P::I(if mat["doubleSided"].as_bool().unwrap_or(false){1}else{0})]));
    ctx.account(1,2048)?;let id=ctx.next();
    ctx.objects.push(N::with("Material",vec![P::L(id),objname(&name,"Material"),s("")],vec![
        N::new("Version",vec![P::I(102)]),N::new("ShadingModel",vec![s("phong")]),N::new("MultiLayer",vec![P::I(0)]),N::with("Properties70",vec![],properties)]));
    ctx.material_ids.insert(key,id);
    let mut approximation=format!("{name}: metallic/roughness and double-sided material state use FBX Phong/custom-property approximation; consumer appearance may differ");
    if metallic>0.||rough!=1.{approximation.push_str("; exact glTF PBR metallic/roughness response is not guaranteed");}
    ctx.note("materialPbrApproximation","PBR material response is approximated",mat_context.as_str(),approximation);
    if let Some(extensions)=mat.get("extensions"){
        if let Some(extensions)=extensions.as_object(){
            for extension in extensions.keys(){ctx.note_feature("materialExtension","Material extension properties are not reproduced",mat_context.as_str(),extension,format!("{name}: material extension {extension} properties are not reproduced"));}
        }else{ctx.note("materialExtension","Material extension properties are not reproduced",mat_context.as_str(),format!("{name}: material extension properties are not reproduced"));}
    }
    if !pbr["metallicRoughnessTexture"].is_null(){ctx.note("metallicRoughnessTexture","Packed metallic-roughness texture not represented",mat_context.as_str(),format!("{name}: packed metallic-roughness texture not represented (FBX has no standard glTF ORM binding)"));}
    if !mat["occlusionTexture"].is_null(){ctx.note("occlusionTexture","Occlusion texture not represented",mat_context.as_str(),format!("{name}: occlusion texture not represented"));}
    let base_texture=if !pbr["baseColorTexture"].is_null(){Some(texture(ctx,&pbr["baseColorTexture"],id,"DiffuseColor")?)}else{None};
    if let Some(t)=base_texture{
        if base[0..3]!=[1.,1.,1.]{ctx.note("baseColorTextureTint","Base-color texture tint depends on consumer",mat_context.as_str(),format!("{name}: base-color texture tint depends on FBX consumer"));}
        if alpha_mode!="OPAQUE"{ctx.connections.push(op(t,id,"TransparentColor"));ctx.note("baseTextureAlpha","Base texture alpha interpretation may differ",mat_context.as_str(),format!("{name}: base texture alpha connected; FBX consumer alpha interpretation may differ"));}
    }
    if alpha_mode=="MASK"{ctx.note("alphaCutoff","Alpha cutoff is approximated as blend",mat_context.as_str(),format!("{name}: alpha cutoff is not represented; transparency is approximated as blend"));}
    if !mat["normalTexture"].is_null(){texture(ctx,&mat["normalTexture"],id,"NormalMap")?;if mat["normalTexture"]["scale"].as_f64().unwrap_or(1.)!=1.{ctx.note("normalTextureScale","Normal texture scale is not represented",mat_context.as_str(),format!("{name}: normal texture scale is not represented"));}}
    if !mat["emissiveTexture"].is_null(){texture(ctx,&mat["emissiveTexture"],id,"EmissiveColor")?;if emissive!=[1.;3]{ctx.note("emissiveTextureTint","Emissive texture tint depends on consumer",mat_context.as_str(),format!("{name}: emissive texture tint depends on FBX consumer"));}}
    Ok(id)
}
fn texture(ctx:&mut Scene<'_>,info:&Value,mat:i64,slot:&str)->Result<i64>{
    ensure!(info["texCoord"].as_u64().unwrap_or(0)==0,"{slot}: only TEXCOORD_0 supported");
    ensure!(info.get("extensions").is_none(),"{slot}: texture transform/extensions unsupported");
    let glb=ctx.glb;let doc=&glb.json;let tex_i=index(&info["index"],"texture index")?;let tex=indexed(doc,"textures",tex_i)?;
    ensure!(tex.get("extensions").is_none(),"{slot}: texture extensions unsupported");
    let image_i=index(&tex["source"],"texture source")?;let image=indexed(doc,"images",image_i)?;
    let mime=image["mimeType"].as_str().context("embedded image MIME missing")?;let ext=match mime{"image/png"=>"png","image/jpeg"=>"jpg",_=>bail!("unsupported embedded texture MIME {mime}")};
    ensure!(image.get("uri").is_none(),"external/data-URI image unsupported");
    let filename=format!("image_{image_i}.{ext}");
    let video=if let Some(&v)=ctx.video_ids.get(&image_i){v}else{
        let bytes=glb.view_bytes(index(&image["bufferView"],"image bufferView")?)?;
        ensure!(bytes.len()<=ctx.image_budget.input_limit(),"embedded image exceeds byte limit");
        ctx.image_budget.account_input(bytes.len())?;
        let checked=crate::textures::image(bytes,Some(&filename),&mut ctx.image_budget)?.context("invalid embedded texture")?;
        ensure!(checked.mime==mime,"embedded texture MIME does not match bytes");
        ctx.image_budget.account_output(bytes.len())?;ctx.image_bytes=ctx.image_bytes.checked_add(bytes.len()).context("embedded image bytes overflow")?;
        ctx.account(bytes.len(),1)?;ctx.account(1,1024)?;let v=ctx.next();ctx.objects.push(N::with("Video",vec![P::L(v),objname(&filename,"Video"),s("Clip")],vec![
            N::new("Type",vec![s("Clip")]),N::with("Properties70",vec![],vec![p("Path","KString","XRefUrl","",vec![s(&filename)])]),
            N::new("Filename",vec![s(&filename)]),N::new("RelativeFilename",vec![s(&filename)]),N::new("Content",vec![P::R(bytes.to_vec())])]));
        ctx.video_ids.insert(image_i,v);v
    };
    let sam=tex.get("sampler").map(|v|index(v,"sampler").and_then(|i|indexed(doc,"samplers",i))).transpose()?;
    let wrap=|key:&str|->Result<i32>{match sam.and_then(|s|s[key].as_u64()).unwrap_or(10497){10497=>Ok(0),33071=>Ok(1),33648=>bail!("mirrored repeat sampler is not representable"),_=>bail!("invalid sampler wrap")}};
    let wu=wrap("wrapS")?;let wv=wrap("wrapT")?;
    if sam.is_some_and(|a|a.get("magFilter").is_some()||a.get("minFilter").is_some()){ctx.note("textureFiltering","Explicit texture filtering is not guaranteed",format!("textures[{tex_i}]"),"Explicit glTF texture filtering is not guaranteed by FBX consumers");}
    ctx.texture_count=ctx.texture_count.checked_add(1).context("texture count overflow")?;
    ensure!(ctx.texture_count<=ctx.limits.max_textures,"texture objects exceed limit");
    let ti=ctx.next();let props=vec![p("UVSet","KString","","",vec![s("UVMap")]),p("WrapModeU","enum","","",vec![P::I(wu)]),p("WrapModeV","enum","","",vec![P::I(wv)])];
    ctx.objects.push(N::with("Texture",vec![P::L(ti),objname(&format!("Texture_{tex_i}_{slot}"),"Texture"),s("")],vec![
        N::new("Type",vec![s("TextureVideoClip")]),N::new("Version",vec![P::I(202)]),N::new("TextureName",vec![objname(&format!("Texture_{tex_i}"),"Texture")]),
        N::new("Media",vec![objname(&filename,"Video")]),N::new("FileName",vec![s(&filename)]),N::new("RelativeFilename",vec![s(&filename)]),
        N::new("ModelUVTranslation",vec![P::D(0.),P::D(0.)]),N::new("ModelUVScaling",vec![P::D(1.),P::D(1.)]),N::new("Texture_Alpha_Source",vec![s("None")]),N::with("Properties70",vec![],props)]));
    ctx.connections.push(oo(video,ti));ctx.connections.push(op(ti,mat,slot));Ok(ti)
}
