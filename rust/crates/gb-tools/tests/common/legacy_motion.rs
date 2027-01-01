use serde_json::json;
/// Historical in-place GLB control, not a recipe route. Start with an actual
/// authored traveling export, remove only its baked root translation from
/// playback, and retain the old nominal forward-speed/heading metadata. This
/// tests that old *files* remain measurable without a legacy generator.
/// No production helper is introduced to manufacture such clips.
#[allow(dead_code)]
pub fn legacy_in_place(glb:&mut gb_render::scene::GlbAsset) {
    let j=&mut glb.glb.json;
    let root=j["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="root").unwrap();
    let count=j["animations"].as_array().unwrap().len();
    for i in 0..count {
        let a=&j["animations"][i];
        let Some(c)=a["channels"].as_array().unwrap().iter().find(|c|c["target"]["node"]==json!(root)&&c["target"]["path"]=="translation") else{continue};
        let sampler=&a["samplers"][c["sampler"].as_u64().unwrap() as usize];
        let acc=&j["accessors"][sampler["output"].as_u64().unwrap() as usize];
        let view=&j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let at=(view["byteOffset"].as_u64().unwrap_or(0)+acc["byteOffset"].as_u64().unwrap_or(0))as usize;
        let stride=view["byteStride"].as_u64().unwrap_or(12)as usize;
        let n=acc["count"].as_u64().unwrap()as usize;
        let bin=&mut glb.glb.bin;
        let start:[u8;12]=bin[at..at+12].try_into().unwrap();
        let delta:[f64;3]=std::array::from_fn(|k| {
            let x=f32::from_le_bytes(start[4*k..4*k+4].try_into().unwrap())as f64;
            let p=at+(n-1)*stride+4*k;
            f32::from_le_bytes(bin[p..p+4].try_into().unwrap())as f64-x
        });
        let distance=delta[0].hypot(delta[2]);
        if distance<1e-9{continue;}
        for k in 0..n{let o=at+k*stride;bin[o..o+12].copy_from_slice(&start);}
        let m=&mut j["animations"][i]["extras"]["globberator"];
        let duration=m["duration"].as_f64().unwrap();
        m["rootMotion"]=json!(false);m["speed"]=json!(distance/duration);
        m["heading"]=json!(delta[0].atan2(delta[2]).to_degrees());
        m.as_object_mut().unwrap().shift_remove("travel");
        m.as_object_mut().unwrap().shift_remove("travelTimes");
        if let Some(p)=m.get_mut("jointMotionProvenance").and_then(|v|v.as_object_mut()){p.shift_remove("rootJourney");}
    }
}

#[allow(dead_code)]
pub fn glb_bytes(glb:&gb_render::scene::GlbAsset)->Vec<u8>{
    let mut js=serde_json::to_vec(&glb.glb.json).unwrap();
    while js.len()%4!=0 { js.push(b' '); }
    let bin=&glb.glb.bin;
    let mut bytes=b"glTF".to_vec();
    for n in [2u32,(28+js.len()+bin.len())as u32,js.len()as u32]{bytes.extend(n.to_le_bytes());}
    bytes.extend(b"JSON");bytes.extend(js);bytes.extend((bin.len()as u32).to_le_bytes());bytes.extend(b"BIN\0");bytes.extend(bin);
    bytes
}
