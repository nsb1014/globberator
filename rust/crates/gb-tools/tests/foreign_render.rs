//! External render follows the scene and glTF's linear RGB product. Keep
//! the old mesh-node API for diagnostics and our own detail levels.
mod common;
use gb_gltf::{Document, Glb, Joint, Material, MeshData};
use gb_render::{camera_for, render, GlbAsset, Image, Options};
use serde_json::{json, Value};

fn bytes(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut j = serde_json::to_vec(doc).unwrap();
    while j.len() % 4 != 0 { j.push(b' '); }
    let mut b = bin.to_vec();
    while b.len() % 4 != 0 { b.push(0); }
    let mut out = b"glTF".to_vec();
    for n in [2,28+j.len()+b.len(),j.len()] { out.extend((n as u32).to_le_bytes()); }
    out.extend(b"JSON"); out.extend(&j); out.extend((b.len() as u32).to_le_bytes());
    out.extend(b"BIN\0"); out.extend(b); out
}

const BASE: [u8;3] = [128,192,64];
fn fixture() -> (Value, Vec<u8>) {
    let mesh = |name: &str, x: f32, colors| MeshData {
        name:name.into(), positions:vec![x,0.,0.,x+0.7,0.,0.,x+0.35,0.8,0.],
        normals:[0.,0.,1.].repeat(3), colors,
        uvs:Some([0.,0.,1.,0.,0.5,1.].to_vec()), indices:vec![0,1,2],
        joints:vec![0;12], weights:[1.,0.,0.,0.].repeat(3), ..Default::default()
    };
    let data = Document {
        scene_name:"example".into(), joints:vec![Joint{name:"root".into(),parent:None,rest:[0.;3]}],
        meshes:vec![mesh("color texture",0.,Some([0.25,0.5,0.75].repeat(3))),mesh("solid",-0.8,None)],
        material:Material::Textured {
            name:"texture".into(),base_color:("base".into(),Image::new(1,1,BASE).png()),
            normal:("normal".into(),Image::new(1,1,[128,128,255]).png()),
            orm:("orm".into(),Image::new(1,1,[255,255,0]).png())
        },animations:vec![],scene_extras:None
    }.to_glb().unwrap();
    let g = Glb::parse(&data).unwrap();
    let (mut j, bin) = (g.json,g.bin);
    j["asset"]["generator"] = json!("external exporter");
    j["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.5,0.25,1.,0.6]);
    j["materials"].as_array_mut().unwrap().push(json!({"name":"solid","pbrMetallicRoughness":{"baseColorFactor":[0.1,0.8,0.2,1.]}}));
    j["meshes"][1]["primitives"][0]["material"] = json!(1);
    // First selected node has two distinct materials. Second selected node
    // instances a mesh, under a group transform. Third mesh belongs to a
    // different scene and must not affect either pixels or framing.
    let solid = j["meshes"][1]["primitives"][0].clone();
    j["meshes"][0]["primitives"].as_array_mut().unwrap().push(solid);
    j["nodes"] = json!([
        {"name":"body","mesh":0,"translation":[-1.,0.,0.]},
        {"name":"group","children":[2],"translation":[1.,0.,0.]},
        {"name":"extra","mesh":1,"translation":[1.,0.,0.]},
        {"name":"not selected","mesh":1,"translation":[100.,0.,0.]}
    ]);
    j["scenes"] = json!([{"nodes":[3]},{"nodes":[0,1]}]); j["scene"] = json!(1);
    (j,bin)
}

#[test]
fn external_scene_and_linear_base_color_product_in_real_pixels() {
    let (j,bin) = fixture();
    let g = GlbAsset::load(&bytes(&j,&bin)).unwrap();
    let scene = g.render_scene(0,None,0.,true).unwrap();
    assert_eq!(scene.meshes.len(),3);
    assert!(scene.joint("not selected").is_none());
    assert_eq!(g.scene(0,None,0.,true).unwrap().meshes.len(),2);
    assert_eq!(scene.meshes[0].colors,[0.125,0.125,0.75].repeat(3));
    assert_eq!(scene.meshes[1].colors,[0.1,0.8,0.2].repeat(3));
    assert_eq!(scene.meshes[2].colors,scene.meshes[1].colors);
    assert!((scene.meshes[2].positions[0]-1.2).abs()<1e-6);
    let (lo,hi)=scene.bounds(); assert!(lo[0]< -1.7 && hi[0]<2.);
    assert!(g.render_scene(1,None,0.,true).is_err());
    let mut first=j.clone(); first.as_object_mut().unwrap().remove("scene");
    assert_eq!(GlbAsset::load(&bytes(&first,&bin)).unwrap().render_scene(0,None,0.,true).unwrap().meshes.len(),1);
    first.as_object_mut().unwrap().remove("scenes");
    assert_eq!(GlbAsset::load(&bytes(&first,&bin)).unwrap().render_scene(0,None,0.,true).unwrap().meshes.len(),4);
    let opts=Options{width:320,height:200,ground:false,shadows:false,..Default::default()};
    let cam=camera_for("front",lo,hi,None,None,1.6);
    let actual=render(&scene.meshes,&cam,&opts);
    let mut expected=scene.meshes.clone();
    expected[0].textures=None;
    expected[0].colors=[0.125,0.125,0.75].iter().zip(BASE).map(|(&c,b)| c*gb_render::image::srgb_to_lin(b)).collect::<Vec<f32>>().repeat(3);
    let expected_image=render(&expected,&cam,&opts);
    let changed=actual.px.iter().zip(&expected_image.px).filter(|(a,b)| a!=b).count();
    assert_eq!(changed,0,"texture RGB must multiply material and vertex RGB before lighting");
    let mut white=scene.meshes.clone(); white[0].colors=vec![1.;9];
    assert!(actual.px!=render(&white,&cam,&opts).px, "vertex color must visibly affect textured pixels");
}

#[test]
fn normalized_rgba_and_gltf_defaults() {
    let (mut j,mut bin)=fixture();
    while bin.len()%4!=0 {bin.push(0);}
    let offset=bin.len();
    let rgb=[64u8,128,255,32];
    bin.extend(rgb.repeat(3));
    let views=j["bufferViews"].as_array_mut().unwrap();
    views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":12,"target":34962}));
    let view=views.len()-1;
    let accessors=j["accessors"].as_array_mut().unwrap();
    accessors.push(json!({"bufferView":view,"componentType":5121,"type":"VEC4","count":3,"normalized":true}));
    let color=accessors.len()-1;
    j["buffers"][0]["byteLength"]=json!(bin.len());
    j["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"]=json!(color);
    j["materials"][0]["pbrMetallicRoughness"].as_object_mut().unwrap().remove("baseColorFactor");
    j["meshes"][1]["primitives"][0].as_object_mut().unwrap().remove("material");
    let scene=GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).unwrap();
    assert_eq!(scene.meshes[0].colors,[64./255.,128./255.,1.].repeat(3));
    assert_eq!(scene.meshes[2].colors,[1.;3].repeat(3));
}

#[test]
fn native_lods_unchanged_and_external_unsupported_features_explicit() {
    let (mut j,bin)=fixture();
    let mut native=j.clone(); native["asset"]["generator"]=json!("globberator");
    for m in native["materials"].as_array_mut().unwrap() { m["pbrMetallicRoughness"]["baseColorFactor"]=json!([1.,1.,1.,1.]); }
    let g=GlbAsset::load(&bytes(&native,&bin)).unwrap();
    let opts=Options{width:96,height:64,ground:false,shadows:false,..Default::default()};
    for lod in 0..2 {
        let old=g.scene(lod,None,0.,true).unwrap(); let new=g.render_scene(lod,None,0.,true).unwrap();
        let (lo,hi)=old.bounds(); let cam=camera_for("front",lo,hi,None,None,1.5);
        assert_eq!(old.meshes.len(),new.meshes.len()); assert!(render(&old.meshes,&cam,&opts).px==render(&new.meshes,&cam,&opts).px);
    }
    assert!(g.render_limitations().is_none());
    native["asset"]["generator"]=json!("another editor");
    native["nodes"][0]["extras"]=json!({"globberator":{"lod":0}});
    let tagged=GlbAsset::load(&bytes(&native,&bin)).unwrap();
    assert!(tagged.render_limitations().is_none());
    assert_eq!(tagged.render_scene(1,None,0.,true).unwrap().meshes.len(),1);
    j["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"]=json!(1);
    let g=GlbAsset::load(&bytes(&j,&bin)).unwrap();
    let s=g.render_scene(0,None,0.,true).unwrap(); assert!(s.meshes[0].textures.is_none());
    assert!(g.render_limitations().unwrap().iter().any(|s| s.contains("TEXCOORD_0")));
    let mut required=j.clone(); required["extensionsRequired"]=json!(["KHR_draco_mesh_compression"]);
    assert!(GlbAsset::load(&bytes(&required,&bin)).err().unwrap().to_string().contains("KHR_draco_mesh_compression"));
    j["meshes"][0]["primitives"][0]["mode"]=json!(1);
    assert!(GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).err().unwrap().to_string().contains("triangle"));
}

#[test]
fn native_nonunity_factor_tints_each_lod_without_changing_geometry() {
    let (mut original,bin)=fixture();
    original["asset"]["generator"]=json!("globberator");
    for m in original["materials"].as_array_mut().unwrap() { m["pbrMetallicRoughness"]["baseColorFactor"]=json!([1.,1.,1.,1.]); }
    // LOD0's solid primitive has no vertex color; LOD1's solid
    // primitive shares the authored RGB accessor. Cover both native paths.
    original["meshes"][1]["primitives"][0]["attributes"]["COLOR_0"] =
        original["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"].clone();
    let mut tinted=original.clone();
    for m in tinted["materials"].as_array_mut().unwrap() { m["pbrMetallicRoughness"]["baseColorFactor"]=json!([0.25,0.5,1.,1.]); }
    let a=GlbAsset::load(&bytes(&original,&bin)).unwrap();
    let b=GlbAsset::load(&bytes(&tinted,&bin)).unwrap();
    let opts=Options{width:160,height:120,ground:false,shadows:false,..Default::default()};
    for lod in 0..2 {
        let sa=a.render_scene(lod,None,0.,true).unwrap();
        let sb=b.render_scene(lod,None,0.,true).unwrap();
        assert_eq!(sa.meshes.len(),sb.meshes.len());
        for (x,y) in sa.meshes.iter().zip(&sb.meshes) {
            assert_eq!(x.positions,y.positions); assert_eq!(x.normals,y.normals); assert_eq!(x.indices,y.indices);
        }
        let (lo,hi)=sa.bounds();
        let cam=camera_for("front",lo,hi,None,None,4./3.);
        let mut expect=sa.meshes;
        for m in &mut expect {
            if m.textures.take().is_some() {
                // Native texture overrides (does not multiply) the vertex
                // colors, with or without a deliberately edited factor.
                m.colors=BASE.iter().zip([0.25,0.5,1.]).map(|(&x,f)|gb_render::image::srgb_to_lin(x)*f).collect::<Vec<_>>().repeat(m.positions.len()/3);
            } else if m.colors.is_empty() {
                m.colors=[0.26*0.25,0.26*0.5,0.26].repeat(m.positions.len()/3);
            } else {
                for rgb in m.colors.chunks_exact_mut(3) { for k in 0..3 { rgb[k]*=[0.25,0.5,1.][k]; } }
            }
        }
        assert!(render(&sb.meshes,&cam,&opts).px==render(&expect,&cam,&opts).px);
        let original_scene=a.render_scene(lod,None,0.,true).unwrap();
        assert!(render(&original_scene.meshes,&cam,&opts).px!=render(&sb.meshes,&cam,&opts).px);
        // The plain GLB appearance API (used for direct textured review)
        // agrees with the render entry and cached tints remain deterministic.
        assert!(render(&b.scene(lod,None,0.,true).unwrap().meshes,&cam,&opts).px==render(&sb.meshes,&cam,&opts).px);
        assert_eq!(a.geometry_scene(lod,None,0.).unwrap().meshes[0].positions,b.geometry_scene(lod,None,0.).unwrap().meshes[0].positions);
    }
}

#[test]
fn cli_mcp_handler_draws_foreign_scene_and_reports_preview_limitations() {
    let (j,bin)=fixture();
    let dir=std::env::temp_dir().join(format!("gb-foreign-render-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f=dir.join("outside.glb"); std::fs::write(&f,bytes(&j,&bin)).unwrap();
    let out=dir.join("pictures");
    let result=common::cli(&["render","--glb",f.to_str().unwrap(),"--out",out.to_str().unwrap(),"--views","front","--size","320x200"]).unwrap();
    assert!(result["previewLimitations"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("transparency")));
    let img=std::fs::read(result["files"][0].as_str().unwrap()).unwrap();
    assert_eq!(Image::load_png(&img).unwrap().0,320);
    std::fs::remove_dir_all(dir).unwrap();
}

fn append_image(j: &mut Value, bin: &mut Vec<u8>, id: usize, mime: &str, data: &[u8]) {
    while bin.len()%4!=0 {bin.push(0);}
    let offset=bin.len();
    bin.extend(data);
    let views=j["bufferViews"].as_array_mut().unwrap();
    let view=views.len();
    views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":data.len()}));
    j["images"][id]["bufferView"]=json!(view);
    j["images"][id]["mimeType"]=json!(mime);
    j["buffers"][0]["byteLength"]=json!(bin.len());
}

#[test]
fn jpeg_mixed_png_and_legacy_diffuse_product() {
    let (mut j,mut bin)=fixture();
    let base=include_bytes!("fixtures/foreign-render-color.jpg");
    let gray=include_bytes!("fixtures/foreign-render-grayscale.jpg");
    append_image(&mut j,&mut bin,0,"image/jpeg",base);
    append_image(&mut j,&mut bin,2,"image/jpeg",gray);
    let factor=[0.5,0.25,1.,0.6];
    let t=j["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"].clone();
    j["materials"][0]["extensions"]=json!({"KHR_materials_pbrSpecularGlossiness":{"diffuseTexture":t,"diffuseFactor":factor}});
    // Legacy diffuse takes precedence over a disagreeing core fallback.
    j["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"]=json!([0.,0.,0.,1.]);
    j["extensionsUsed"]=json!(["KHR_materials_pbrSpecularGlossiness"]);
    j["extensionsRequired"]=j["extensionsUsed"].clone();
    let g=GlbAsset::load(&bytes(&j,&bin)).unwrap();
    let s=g.render_scene(0,None,0.,true).unwrap();
    assert_eq!(s.meshes.len(),3);
    assert_eq!(s.meshes[0].colors,[0.125,0.125,0.75].repeat(3));
    assert!(s.meshes[0].textures.is_some());
    assert!(g.render_limitations().unwrap().iter().any(|x|x.contains("diffuse factor and texture only")));
    let opts=Options{width:96,height:64,ground:false,shadows:false,..Default::default()};
    let (lo,hi)=s.bounds();let cam=camera_for("front",lo,hi,None,None,1.5);
    let a=render(&s.meshes,&cam,&opts);
    let mut core=j.clone();
    core["materials"][0].as_object_mut().unwrap().remove("extensions");
    core["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"]=json!(factor);
    core.as_object_mut().unwrap().remove("extensionsRequired");
    let b=GlbAsset::load(&bytes(&core,&bin)).unwrap().render_scene(0,None,0.,true).unwrap();
    assert_eq!(a.px,render(&b.meshes,&cam,&opts).px);
    let mut plain=s.meshes.clone();plain[0].textures=None;
    assert_ne!(a.px,render(&plain,&cam,&opts).px);
    j["materials"][0]["extensions"]["KHR_materials_pbrSpecularGlossiness"]["diffuseFactor"]=json!([1.,2.,1.,1.]);
    assert!(GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).err().unwrap().to_string().contains("diffuseFactor"));
}

#[test]
fn jpeg_errors_name_channel_type_and_dimensions() {
    let (j,bin)=fixture();
    let sample=include_bytes!("fixtures/foreign-render-color.jpg");
    let cmyk=include_bytes!("fixtures/foreign-render-cmyk.jpg");
    let cases=[("image/jpeg",vec![255,216],"JPEG header"),("image/png",sample.to_vec(),"PNG signature"),("image/jpeg",vec![0;16],"JPEG signature"),
        ("image/webp",sample.to_vec(),"unsupported embedded image MIME image/webp"),("image/jpeg",cmyk.to_vec(),"CMYK32")];
    for (mime,data,reason) in cases {
        let (mut j,mut bin)=(j.clone(),bin.clone());
        append_image(&mut j,&mut bin,0,mime,&data);
        let e=GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).err().unwrap().to_string();
        assert!(e.contains("material 0")&&e.contains("base color image")&&e.contains(reason),"{e}");
    }
    let mut invalid=j.clone();
    invalid["images"][0]["mimeType"]=json!(null);
    let e=GlbAsset::load(&bytes(&invalid,&bin)).unwrap().render_scene(0,None,0.,true).err().unwrap().to_string();
    assert!(e.contains("base color image")&&e.contains("mimeType must be a string"),"{e}");
    // Oversized SOF, before any scan decoding: baseline axis and progressive
    // pixel limit independently (5000 < 8192).
    let progressive=include_bytes!("fixtures/foreign-render-grayscale.jpg");
    for (source, marker, width, height, reason) in [
        (&sample[..],192u8,9000u16,8u16,"8192-per-axis"),
        (&progressive[..],194u8,5000u16,5000u16,"progressive 4096 x 4096"),
    ] {
        let mut large=source.to_vec();
        let p=large.windows(2).position(|w|w==[255,marker]).unwrap();
        large[p+5..p+7].copy_from_slice(&height.to_be_bytes());
        large[p+7..p+9].copy_from_slice(&width.to_be_bytes());
        let (mut j,mut bin)=(j.clone(),bin.clone());
        append_image(&mut j,&mut bin,1,"image/jpeg",&large);
        let e=GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).err().unwrap().to_string();
        assert!(e.contains("normal image")&&e.contains("JPEG dimensions")&&e.contains(reason),"{e}");
    }
}

#[test]
fn geometry_compression_precedes_plain_accessor_or_image_errors() {
    let (j,bin)=fixture();
    for name in ["EXT_meshopt_compression","KHR_draco_mesh_compression"] {
        let mut j=j.clone();
        j["extensionsUsed"]=json!([name]);
        j["extensionsRequired"]=json!([name]);
        j["accessors"][0]["bufferView"]=json!(999);
        assert!(GlbAsset::load(&bytes(&j,&bin)).err().unwrap().to_string().contains(name));
    }
}

#[test]
fn optional_compression_uses_conventional_fallback_without_changing_pixels() {
    let (j,bin)=fixture();
    let original=GlbAsset::load(&bytes(&j,&bin)).unwrap().render_scene(0,None,0.,true).unwrap();
    let opts=Options{width:96,height:64,ground:false,shadows:false,..Default::default()};
    let (lo,hi)=original.bounds();let cam=camera_for("front",lo,hi,None,None,1.5);
    let expected=render(&original.meshes,&cam,&opts).px;
    let position=j["meshes"][0]["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let view=j["accessors"][position]["bufferView"].as_u64().unwrap() as usize;
    for name in ["EXT_meshopt_compression","KHR_draco_mesh_compression"] {
        let mut declared=j.clone();
        declared["extensionsUsed"]=json!([name]);
        let s=GlbAsset::load(&bytes(&declared,&bin)).unwrap().render_scene(0,None,0.,true).unwrap();
        assert_eq!(render(&s.meshes,&cam,&opts).px,expected);
        let mut fallback=declared.clone();
        if name=="KHR_draco_mesh_compression" {
            fallback["meshes"][0]["primitives"][0]["extensions"]=json!({(name):{"bufferView":view,"attributes":{"POSITION":0}}});
        } else {
            fallback["bufferViews"][view]["extensions"]=json!({(name):{"buffer":0,"byteOffset":0,"byteLength":4,"count":3,"byteStride":12,"mode":"ATTRIBUTES"}});
        }
        // Undecoded compression payload is intentionally just a marker;
        // the supported conventional data is original and byte-identical.
        let s=GlbAsset::load(&bytes(&fallback,&bin)).unwrap().render_scene(0,None,0.,true).unwrap();
        assert_eq!(render(&s.meshes,&cam,&opts).px,expected);
        if name=="KHR_draco_mesh_compression" {
            fallback["accessors"][position].as_object_mut().unwrap().remove("bufferView");
        } else {
            fallback["buffers"].as_array_mut().unwrap().push(json!({"byteLength":bin.len(),"extensions":{(name):{"fallback":true}}}));
            fallback["bufferViews"][view]["buffer"]=json!(1);
        }
        let e=format!("{:#}",GlbAsset::load(&bytes(&fallback,&bin)).err().unwrap());
        assert!(e.contains(name)&&e.contains("fallback"),"{e}");
    }
    let mut broken=j.clone();
    broken["bufferViews"][view]["buffer"]=json!(1);
    let e=format!("{:#}",GlbAsset::load(&bytes(&broken,&bin)).err().unwrap());
    assert!(e.contains("outside the GLB")&&!e.contains("compression"),"{e}");
}

#[test]
fn jpeg_bindings_independently_match_known_png_pixels() {
    let (mut reference,mut bin)=fixture();
    // Independent decoded references from Pillow/libjpeg, not this decoder.
    // Freeze all three material bindings as PNG; each trial changes exactly
    // one image to JPEG, leaving factor, vertex colors and geometry identical.
    for (id,rgb) in [(0,[127,192,64]),(1,[193,128,220]),(2,[128,128,128])] {
        append_image(&mut reference,&mut bin,id,"image/png",&Image::new(8,8,rgb).png());
    }
    // Add +X tangents to the textured primitive, so its tilted normal map is
    // actually sampled (the original fixture has only vertex normals).
    while bin.len()%4!=0 {bin.push(0);}
    let offset=bin.len();
    for x in [1f32,0.,0.,1.].repeat(3) {bin.extend(x.to_le_bytes());}
    let view=reference["bufferViews"].as_array().unwrap().len();
    reference["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":offset,"byteLength":48}));
    let acc=reference["accessors"].as_array().unwrap().len();
    reference["accessors"].as_array_mut().unwrap().push(json!({"bufferView":view,"componentType":5126,"type":"VEC4","count":3}));
    reference["meshes"][0]["primitives"][0]["attributes"]["TANGENT"]=json!(acc);
    reference["buffers"][0]["byteLength"]=json!(bin.len());
    let g=GlbAsset::load(&bytes(&reference,&bin)).unwrap();
    let r=g.render_scene(0,None,0.,true).unwrap();
    let opts=Options{width:96,height:64,ground:false,shadows:false,..Default::default()};
    let (lo,hi)=r.bounds();let cam=camera_for("front",lo,hi,None,None,1.5);
    let expected=render(&r.meshes,&cam,&opts);
    let close=|a:&Image,b:&Image| {
        a.px.iter().flatten().zip(b.px.iter().flatten()).all(|(&a,&b)|a.abs_diff(b)<=3)
    };
    let samples:[(usize,&str,&[u8]);3]=[
        (0,"base color",include_bytes!("fixtures/foreign-render-color.jpg")),
        (1,"normal",include_bytes!("fixtures/foreign-render-normal.jpg")),
        (2,"occlusion",include_bytes!("fixtures/foreign-render-grayscale.jpg")),
    ];
    for (id,channel,jpeg) in samples {
        let (mut j,mut b)=(reference.clone(),bin.clone());
        append_image(&mut j,&mut b,id,"image/jpeg",jpeg);
        let s=GlbAsset::load(&bytes(&j,&b)).unwrap().render_scene(0,None,0.,true).unwrap();
        assert_eq!(s.meshes[0].colors,[0.125,0.125,0.75].repeat(3),"factor × vertex RGB");
        let actual=render(&s.meshes,&cam,&opts);
        assert!(close(&actual,&expected),"{channel} JPEG vs independently decoded PNG");
        // A JPEG that was accidentally dropped would not constitute a
        // successful preview. Prove each normal/AO binding affects pixels.
        if id!=0 {
            let key=if id==1 {"normalTexture"}else{"occlusionTexture"};
            j["materials"][0].as_object_mut().unwrap().remove(key);
            let omitted=GlbAsset::load(&bytes(&j,&b)).unwrap().render_scene(0,None,0.,true).unwrap();
            assert_ne!(actual.px,render(&omitted.meshes,&cam,&opts).px,"{channel} JPEG must affect lit pixels");
        }else {
            // Independently establish JPEG base color × factor × vertex in
            // real pixels, without normal or AO shading in this control.
            for key in ["normalTexture","occlusionTexture"] {j["materials"][0].as_object_mut().unwrap().remove(key);}
            let base=GlbAsset::load(&bytes(&j,&b)).unwrap().render_scene(0,None,0.,true).unwrap();
            let mut manual=base.meshes.clone();
            manual[0].textures=None;
            manual[0].colors=[0.125,0.125,0.75].iter().zip([127,192,64])
                .map(|(&factor,v)|factor*gb_render::image::srgb_to_lin(v)).collect::<Vec<f32>>().repeat(3);
            assert!(close(&render(&base.meshes,&cam,&opts),&render(&manual,&cam,&opts)),"JPEG base RGB product");
        }
    }
    // Deliberate preview limitation, not general PBR support: no base
    // texture means normal/AO maps are not sampled.
    for key in ["normalTexture","occlusionTexture"] {
        let mut map_only=reference.clone();
        map_only["materials"][0]["pbrMetallicRoughness"].as_object_mut().unwrap().remove("baseColorTexture");
        let other=if key=="normalTexture" {"occlusionTexture"}else{"normalTexture"};
        map_only["materials"][0].as_object_mut().unwrap().remove(other);
        let g=GlbAsset::load(&bytes(&map_only,&bin)).unwrap();
        assert!(g.render_scene(0,None,0.,true).unwrap().meshes[0].textures.is_none(),"{key} only");
        assert!(g.render_limitations().unwrap().iter().any(|s|s.contains("require a supported base texture")));
    }
}
