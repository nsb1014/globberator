//! Exercise the actual MCP stdio server and decode animated render attachments.
use gb_render::{Image, png_input::{DecodedPng,PngLimits}};
use serde_json::{json,Value};
use std::{fs,io::{BufRead,BufReader,Write},path::Path,process::{Child,ChildStdin,Command,Stdio}};

struct Server { child:Child, input:ChildStdin, output:BufReader<std::process::ChildStdout>, id:u64 }
impl Server {
    fn run(root:&Path)->Self {
        let mut child=Command::new(env!("CARGO_BIN_EXE_globberator"))
            .current_dir(root).arg("mcp").arg("--project").arg(root)
            .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let input=child.stdin.take().unwrap();
        let output=BufReader::new(child.stdout.take().unwrap());
        Self{child,input,output,id:0}
    }
    fn call(&mut self,name:&str,args:Value)->(Value,Value) {
        self.id+=1;
        writeln!(self.input,"{}",json!({"jsonrpc":"2.0","id":self.id,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap();
        self.input.flush().unwrap();
        let mut line=String::new();
        assert!(self.output.read_line(&mut line).unwrap()>0,"server closed");
        let response:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"],self.id);
        let reply=&response["result"];
        assert_eq!(reply["isError"],false,"{name}: {reply}");
        (serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap(),reply.clone())
    }
}
impl Drop for Server { fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();} }

fn image(bytes:&[u8])->Image {
    let png=DecodedPng::read(bytes,PngLimits{max_pixels:Some(8_000_000),still_only:true,..Default::default()}).unwrap();
    Image{w:png.size[0],h:png.size[1],px:png.pixels().map(|p|[p[0],p[1],p[2]]).collect()}
}

fn check_attachment(root:&Path, report:&Value, reply:&Value)->Image {
    let images:Vec<_>=reply["content"].as_array().unwrap().iter().filter(|c|c["type"]=="image").collect();
    assert_eq!(images.len(),1,"{report}");
    assert_eq!(images[0]["mimeType"],"image/png");
    let bytes=fs::read(root.join(report["contactSheet"].as_str().unwrap())).unwrap();
    // The attachment contains these exact PNG bytes, which are decoded below.
    assert_eq!(images[0]["data"].as_str().unwrap(),gb_tools::preview::b64(&bytes));
    image(&bytes)
}

#[test]
fn animated_render_returns_one_decodable_sheet_for_recipe_and_export() {
    let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root=root.path();
    let mut r=gb_tools::ops::new_recipe("motion preview","blank").unwrap();
    r["clay"]["voxel"]=json!(0.02);
    r["rig"]["constraints"]["chest"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":65});
    r["motion"]=json!({"include":["bend"],"clips":{"bend":{"length":1.0,"loop":false,"ground":false,
        "tracks":{"bone:chest.rotation":[[0,0,0,0],[1,65,0,0]]}}}});
    fs::write(root.join("model.json"),r.to_string()).unwrap();
    let mut server=Server::run(root);
    let (built,_)=server.call("build",json!({"recipe":"model.json","out":"export","lods":"3000","texture":64,"dense":true}));
    let glb=built["glb"].as_str().unwrap();
    for (kind,path) in [("recipe","model.json"),("glb",glb)] {
        for (views,n) in [("side",1),("side,front",2),("side,front,three_quarter,top,rear",5)] {
            let mut args=json!({"out":format!("{kind}-{n}"),"clip":"bend","frames":3,"views":views,"size":"240x160"});
            args[kind]=json!(path);
            let (report,reply)=server.call("render",args);
            let sheet=check_attachment(root,&report,&reply);
            assert_eq!((sheet.w,sheet.h),(360,80*n+28));
            let files=report["files"].as_array().unwrap();
            let strips=report["strips"].as_array().unwrap();
            assert_eq!(files.len(),4*n);
            assert_eq!(strips.len(),n);
            assert_eq!(report["previewOmittedStrips"],json!([]));
            assert_eq!(report["previewCoverage"]["views"].as_array().unwrap().len(),n);
            if n==1 { assert_eq!(report["contactSheet"],strips[0]); }
            let mut changed=false;
            for (v,rows) in files.chunks(4).enumerate() {
                assert_eq!(rows[3],strips[v]);
                let strip=image(&fs::read(root.join(rows[3].as_str().unwrap())).unwrap());
                assert_eq!((strip.w,strip.h),(360,108));
                for (f,path) in rows[..3].iter().enumerate() {
                    let frame=image(&fs::read(root.join(path.as_str().unwrap())).unwrap()).downsample(2);
                    // Comparison below caption row proves inline pixels come directly
                    // from the full renders, not a second approximate render.
                    for y in 22..80 { for x in 0..120 {
                        let got=sheet.px[(28+v*80+y)*sheet.w+f*120+x];
                        assert_eq!(got,frame.px[y*120+x],"{kind} {v} {f} {x} {y}");
                        if f==2 { changed |= got != sheet.px[(28+v*80+y)*sheet.w+x]; }
                    }}
                }
            }
            assert!(changed,"actual poses must differ in the image, not just their captions: {kind} {views}");
        }
    }
    // Moving overlays on the actual exported clip: one attached sheet,
    // every original full-size frame/strip and an external caption band.
    for mode in ["stretch","floor"]{
        let (report,reply)=server.call("render",json!({"glb":glb,"out":format!("moving-{mode}"),"clip":"bend",
            "frames":3,"views":"side,front","size":"240x160","show":mode}));
        let sheet=check_attachment(root,&report,&reply);
        assert_eq!(report["show"]["metric"],mode);
        assert_eq!(report["show"]["sampling"]["times"].as_array().unwrap().iter().map(|t|t.as_f64().unwrap()).collect::<Vec<_>>(),vec![0.0,0.5,1.0]);
        assert_eq!(report["previewCoverage"]["framesPerView"],3);
        assert_eq!(report["previewOmittedStrips"],json!([]));
        let files=report["files"].as_array().unwrap();
        assert_eq!(files.len(),8);
        let mut changed=false;
        let title=report["previewCoverage"]["titleHeight"].as_u64().unwrap() as usize;
        let header=report["previewCoverage"]["viewHeaderHeight"].as_u64().unwrap() as usize;
        let caption=report["previewCoverage"]["captionHeight"].as_u64().unwrap() as usize;
        assert_eq!((title,header,caption),(28,28,22));
        for (v,rows) in files.chunks(4).enumerate(){
            assert!(root.join(rows[3].as_str().unwrap()).is_file());
            let image_y=title+v*(102+header)+header+caption;
            for f in 0..3{
                let frame=image(&fs::read(root.join(rows[f].as_str().unwrap())).unwrap()).downsample(2);
                // The complete actual frame starts below its own time band
                // and the view group's separate full-width header.
                for y in 0..80 {for x in 0..120{
                    let pixel=sheet.px[(image_y+y)*sheet.w+f*120+x];
                    assert_eq!(pixel,frame.px[y*120+x],"{mode} {v} {f} {x} {y}");
                    if f==2{changed|=pixel!=sheet.px[(image_y+y)*sheet.w+x];}
                }}
            }
        }
        assert!(changed,"actual posed skin must change across the {mode} sheet");
    }
    // Default five-view layout, using default full frame size: eight
    // 300x200 frames per view, all views in one bounded picture.
    let (report,reply)=server.call("render",json!({"recipe":"model.json","out":"default","clip":"bend"}));
    let sheet=check_attachment(root,&report,&reply);
    assert_eq!((sheet.w,sheet.h),(2400,1028));
    assert_eq!(report["previewCoverage"]["views"],json!(["side","front","three_quarter","top","head"]));
    assert_eq!(report["previewCoverage"]["framesPerView"],8);
    assert_eq!(report["previewOmittedStrips"],json!([]));
    let files=report["files"].as_array().unwrap();
    for (v,rows) in files.chunks(9).enumerate() {
        for f in [0,7] {
            let frame=image(&fs::read(root.join(rows[f].as_str().unwrap())).unwrap()).downsample(2).downsample(2);
            assert_eq!((frame.w,frame.h),(300,200));
            for y in 22..200 { for x in 0..300 {
                assert_eq!(sheet.px[(28+v*200+y)*sheet.w+f*300+x],frame.px[y*300+x]);
            }}
        }
    }

    // Long clips wrap inside each view, never reorder or omit actual frames.
    let (report,reply)=server.call("render",json!({"recipe":"model.json","out":"wrapped","clip":"bend",
        "frames":24,"views":"side,front","size":"240x160"}));
    let sheet=check_attachment(root,&report,&reply);
    assert_eq!((sheet.w,sheet.h),(960,508));
    assert_eq!(report["previewCoverage"]["columns"],8);
    assert_eq!(report["previewCoverage"]["rowsPerView"],3);
    assert_eq!(report["previewOmittedStrips"],json!([]));
    let files=report["files"].as_array().unwrap();
    assert_eq!(files.len(),50);
    let mut changed=false;
    for (v,rows) in files.chunks(25).enumerate() {
        for f in 0..24 {
            let frame=image(&fs::read(root.join(rows[f].as_str().unwrap())).unwrap()).downsample(2);
            for y in 22..80 { for x in 0..120 {
                let got=sheet.px[(28+(v*3+f/8)*80+y)*sheet.w+(f%8)*120+x];
                assert_eq!(got,frame.px[y*120+x],"wrapped {v} {f} {x} {y}");
                if f==23 { changed |= got!=sheet.px[(28+v*3*80+y)*sheet.w+x]; }
            }}
        }
    }
    assert!(changed,"wrapped endpoints must be actual different poses");

    // A wide custom aspect is fitted within 2400 pixels without dropping
    // either view. The full strips stay at their original resolution.
    let (report,reply)=server.call("render",json!({"recipe":"model.json","out":"wide","clip":"bend",
        "frames":6,"views":"side,front","size":"2800x80"}));
    let sheet=check_attachment(root,&report,&reply);
    assert_eq!((sheet.w,sheet.h),(1800,116));
    assert_eq!(report["previewOmittedStrips"],json!([]));
    assert_eq!(report["previewCoverage"]["views"],json!(["side","front"]));
    let full=image(&fs::read(root.join(report["strips"][0].as_str().unwrap())).unwrap());
    assert_eq!((full.w,full.h),(5600,108));
    let (report,reply)=server.call("render",json!({"recipe":"model.json","out":"wide-one","clip":"bend",
        "frames":6,"views":"side","size":"2800x80"}));
    let sheet=check_attachment(root,&report,&reply);
    assert!(sheet.w<=2400 && sheet.w*sheet.h<=4_000_000);
    assert_ne!(report["contactSheet"],report["strips"][0]);
    assert_eq!(report["previewOmittedStrips"],json!([]));
    assert_eq!(report["previewCoverage"]["framesPerView"],6);

    // 24 square 300-pixel thumbnails per view cannot all fit for two
    // views inside 4M pixels. Every frame from the included view is present,
    // and the other full strip's location is explicit.
    let (report,reply)=server.call("render",json!({"recipe":"model.json","out":"omitted","clip":"bend",
        "frames":24,"views":"side,front","size":"600x600"}));
    let sheet=check_attachment(root,&report,&reply);
    assert_eq!((sheet.w,sheet.h),(2400,928));
    assert_eq!(report["previewCoverage"]["views"],json!(["side"]));
    assert_eq!(report["previewCoverage"]["framesPerView"],24);
    assert_eq!(report["previewOmittedStrips"],json!([report["strips"][1].clone()]));
    assert!(root.join(report["strips"][1].as_str().unwrap()).is_file());
    let rows=report["files"].as_array().unwrap();
    assert_eq!(rows.len(),50);
    for f in [0,23] {
        let frame=image(&fs::read(root.join(rows[f].as_str().unwrap())).unwrap()).downsample(2);
        for y in 22..300 {for x in 0..300 {
            assert_eq!(sheet.px[(28+(f/8)*300+y)*sheet.w+(f%8)*300+x],frame.px[y*300+x]);
        }}
    }
}
