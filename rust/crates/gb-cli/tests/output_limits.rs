//! Exercise the actual CLI and MCP dispatcher with unsafe resource requests.
use serde_json::{json, Value};
use std::{fs, io::{BufRead,BufReader,Write}, process::{Command,Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");

#[test]
fn refuses_output_resource_requests_before_writing() {
    let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let p=root.path();
    // Small real source, including two named clips so total video frames are
    // tested separately from the quick one-clip lower-bound rejection.
    let mut r=gb_tools::ops::new_recipe("output limits","blank").unwrap();
    r["clay"]["voxel"]=json!(0.03);
    r["motion"]=json!({"fps":12,"include":["a","b"],"clips":{
        "a":{"from":"rest","length":1,"loop":true,"ground":true,"tracks":{}},
        "b":{"from":"rest","length":1,"loop":true,"ground":true,"tracks":{}}
    }});
    r["expectations"]["clips"]=json!(["a","b"]);
    fs::write(p.join("model.json"),r.to_string()).unwrap();
    let mut child=Command::new(BIN).current_dir(p).arg("mcp")
        .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut stdin=child.stdin.take().unwrap();
    let mut stdout=BufReader::new(child.stdout.take().unwrap());
    let cases=[
        (vec!["build","model.json","--out","oversized","--texture","16384"],"build",json!({"recipe":"model.json","out":"oversized","texture":16384}),"oversized"),
        (vec!["build","model.json","--out","too-smooth","--smoothing","1000000000"],"build",json!({"recipe":"model.json","out":"too-smooth","smoothing":1000000000}),"too-smooth"),
        (vec!["build","model.json","--out","too-many-rays","--ao-rays","1000000000"],"build",json!({"recipe":"model.json","out":"too-many-rays","ao_rays":1000000000}),"too-many-rays"),
        (vec!["build","model.json","--out","fractional-rays","--ao-rays","1.5"],"build",json!({"recipe":"model.json","out":"fractional-rays","ao_rays":1.5}),"fractional-rays"),
        (vec!["video","model.json","--out","huge.mp4","--seconds","1000000"],"video",json!({"recipe":"model.json","out":"huge.mp4","seconds":1000000}),"huge.mp4"),
        (vec!["video","model.json","--out","many.mp4","--seconds","400","--clips","a,b"],"video",json!({"recipe":"model.json","out":"many.mp4","seconds":400,"clips":"a,b"}),"many.mp4"),
    ];
    for (i,(args,action,mcp,file)) in cases.into_iter().enumerate() {
        let result=Command::new(BIN).current_dir(p).args(args).output().unwrap();
        assert!(!result.status.success(),"{action} accepted unsafe request");
        let error=format!("{}{}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
        let v:Value=serde_json::from_str(&error).unwrap();
        let diagnostic=&v["diagnostic"];
        let (code,path,actual,maximum)=match i {
            0=>("build.textureRange","--texture",16384.,8192.),
            1=>("rig.smoothingLimit","--smoothing",1000000000.,100.),
            2=>("build.aoRaysRange","--ao-rays",1000000000.,1024.),
            3=>("build.aoRaysRange","--ao-rays",1.5,1024.),
            4=>("video.frameBudget","--seconds",30000000.,18000.),
            5=>("video.frameBudget","--seconds",24000.,18000.),
            _=>unreachable!(),
        };
        assert_eq!(diagnostic["code"],code,"{v}");
        assert_eq!(diagnostic["path"],path);
        if i>=4 {
            assert_eq!(diagnostic["received"]["frames"].as_f64(),Some(actual));
            assert_eq!(diagnostic["allowed"]["frames"]["maximum"].as_f64(),Some(maximum));
        } else {
            assert_eq!(diagnostic["received"].as_f64(),Some(actual));
            assert_eq!(diagnostic["allowed"]["maximum"].as_f64(),Some(maximum));
        }
        assert!(!p.join(file).exists(),"CLI created output for unsafe request");
        writeln!(stdin,"{}",json!({"jsonrpc":"2.0","id":i+1,"method":"tools/call","params":{"name":action,"arguments":mcp}})).unwrap();
        stdin.flush().unwrap();
        let mut line=String::new();assert!(stdout.read_line(&mut line).unwrap()>0,"MCP closed");
        let reply: Value=serde_json::from_str(&line).unwrap();
        assert_eq!(reply["result"]["isError"],true,"{reply}");
        let error=reply["result"]["content"][0]["text"].as_str().unwrap();
        let mcp:Value=serde_json::from_str(error).unwrap();
        let d=&mcp["diagnostic"];
        // AO rays is a CLI-only setting, so the server refuses the key itself.
        if path=="--ao-rays" {
            assert_eq!(d["code"],"argument.unknown","{mcp}");
            assert_eq!(d["path"],"/ao_rays");
            assert_eq!(d["received"],"ao_rays");
            assert!(!d["allowed"]["enum"].as_array().unwrap().contains(&json!("ao_rays")));
        } else { assert_eq!(d,diagnostic,"{mcp}"); }
        assert!(!p.join(file).exists(),"MCP created output for unsafe request");
    }
    drop(stdin);
    let _=child.kill();
    child.wait().unwrap();
}
