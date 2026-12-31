//! Cache behavior through the shipped CLI; all comparisons read actual files.
use serde_json::{json,Value};
use std::{fs,path::{Path,PathBuf},process::{Command,Output}};
const BIN:&str=env!("CARGO_BIN_EXE_globberator");
fn command(dir:&Path,out:&str,off:bool)->Command { command_size(dir,out,off,"128") }
fn command_size(dir:&Path,out:&str,off:bool,size:&str)->Command {
    let mut c=Command::new(BIN);
    c.current_dir(dir).env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_CACHE").env("RAYON_NUM_THREADS","2")
        .args(["build","r.json","--out",out,"--lods","3000,1500","--texture",size,"--ao-rays","2","--textures"]);
    if off {c.env("GLOBBERATOR_CACHE","off");} c
}
fn receive(dir:&Path,o:Output)->(Value,Value) {
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    let v:Value=serde_json::from_slice(&o.stdout).unwrap();
    let report=serde_json::from_slice(&fs::read(dir.join(v["report"].as_str().unwrap())).unwrap()).unwrap();
    (v,report)
}
fn build(dir:&Path,out:&str,off:bool)->(Value,Value) {receive(dir,command(dir,out,off).output().unwrap())}
fn same(dir:&Path,a:&Value,b:&Value) {
    let read=|v:&Value|fs::read(dir.join(v["glb"].as_str().unwrap())).unwrap();
    assert!(read(a)==read(b),"GLB differs");
    for file in a["textures"].as_array().unwrap() {
        let file=file.as_str().unwrap();
        let p=|v:&Value|dir.join(v["glb"].as_str().unwrap()).parent().unwrap().join(file);
        assert!(fs::read(p(a)).unwrap()==fs::read(p(b)).unwrap(),"{file} differs");
    }
}
fn state(report:&Value,stage:&str)->String {report["timings"]["buildCache"][stage]["state"].as_str().unwrap().into()}
fn entries(dir:&Path)->Vec<PathBuf> {
    let cache=dir.join(".globberator/build-cache");
    fs::read_dir(cache).unwrap().filter_map(|e|{let p=e.ok()?.path();(p.extension().and_then(|s|s.to_str())==Some("bin")).then_some(p)}).collect()
}

#[test]
fn actual_input_caches_reuse_and_recover_without_changing_export() {
    let tmp=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let dir=tmp.path();
    let mut recipe:Value=serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap();
    recipe["clay"]["voxel"]=json!(0.025);
    recipe["material"]=json!({"hide":{"pattern":"scales","size":0.05,"color":[0.2,0.4,0.6],"roughness":0.7}});
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let (ref0,r)=build(dir,"reference",true);assert_eq!(state(&r,"lod"),"bypass");assert_eq!(state(&r,"bake"),"bypass");
    let (a,r)=build(dir,"cold",false);assert_eq!(state(&r,"lod"),"miss");assert_eq!(state(&r,"bake"),"miss");same(dir,&ref0,&a);
    let (b,r)=build(dir,"warm",false);assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"hit");same(dir,&a,&b);
    recipe["material"]["hide"]["color"]=json!([0.4,0.3,0.2]);
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let (c,r)=build(dir,"recolored",false);assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"miss");
    let (d,_)=build(dir,"recolored-reference",true);same(dir,&c,&d);
    // Change the authored clip selection without moving any rest skin or
    // changing soft mixes/skin grip locks.
    let mut one_clip=recipe.clone();one_clip["motion"]["include"]=json!(["walk"]);
    fs::write(dir.join("r.json"),one_clip.to_string()).unwrap();
    let (clip,r)=build(dir,"one-clip",false);assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"hit");
    let (clip0,_)=build(dir,"one-clip-reference",true);same(dir,&clip,&clip0);
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    // No-animation is another actual build input that need not invalidate
    // the geometry or maps on this particular model.
    let out=command(dir,"still",false).arg("--no-anim").output().unwrap();
    let (_,r)=receive(dir,out);assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"hit");
    // Invalid edits must still be rejected before either warm cache is used.
    let mut invalid=recipe.clone();invalid["material"]["hide"]["roughness"]=json!(5.);
    fs::write(dir.join("r.json"),invalid.to_string()).unwrap();
    let rejected=command(dir,"invalid",false).output().unwrap();
    assert!(!rejected.status.success());
    assert!(!dir.join("invalid").read_dir().is_ok_and(|mut entries|entries.any(|e|e.is_ok_and(|e|e.path().extension().is_some_and(|s|s=="glb")))));
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    for p in entries(dir) {fs::write(p,b"cut short").unwrap();}
    let cache=dir.join(".globberator/build-cache");
    fs::write(cache.join("pending"),b"interrupted write").unwrap();
    let (e,r)=build(dir,"recovered",false);assert_eq!(state(&r,"lod"),"miss");assert_eq!(state(&r,"bake"),"miss");same(dir,&c,&e);
    assert!(!cache.join("pending").exists());
    let (f,r)=build(dir,"recovered-warm",false);assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"hit");same(dir,&c,&f);

    // Geometry change cannot reuse interpolation, chart or baked maps.
    recipe["clay"]["voxel"]=json!(0.03);fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let (g,r)=build(dir,"geometry",false);assert_eq!(state(&r,"lod"),"miss");assert_eq!(state(&r,"bake"),"miss");
    let (h,_)=build(dir,"geometry-reference",true);same(dir,&g,&h);
    let (_,r)=receive(dir,command(dir,"dense",false).arg("--dense").output().unwrap());
    assert_eq!(state(&r,"lod"),"bypass");assert_eq!(state(&r,"bake"),"bypass");
}

#[test]
fn cache_quota_and_parallel_builds_are_best_effort() {
    let tmp=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let dir=tmp.path();
    let mut recipe=gb_tools::ops::new_recipe("cache","blank").unwrap();recipe["clay"]["voxel"]=json!(0.025);
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let cache=dir.join(".globberator/build-cache");fs::create_dir_all(&cache).unwrap();
    // Sparse files test the real quota without allocating hundreds of MiB.
    let old=cache.join(format!("{}.bin","a".repeat(64)));
    let new=cache.join(format!("{}.bin","b".repeat(64)));
    fs::File::create(&old).unwrap().set_len(256*1024*1024).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    fs::File::create(&new).unwrap().set_len(256*1024*1024).unwrap();
    // Cache writes cannot race the quota while holding the same writer lock.
    let a=command(dir,"parallel-a",false).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let b=command(dir,"parallel-b",false).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let (a,_)=receive(dir,a.wait_with_output().unwrap());let (b,_)=receive(dir,b.wait_with_output().unwrap());same(dir,&a,&b);
    assert!(!old.exists() && new.exists(),"oldest entry should go first");
    assert!(entries(dir).iter().map(|p|fs::metadata(p).unwrap().len()).sum::<u64>()<=512*1024*1024);
    // Interrupted/locked cache is not a failed build. Use a changed texture
    // size to force a miss without modifying shape or clips.
    let lock=fs::OpenOptions::new().read(true).write(true).open(cache.join("writer.lock")).unwrap();
    lock.try_lock().unwrap();
    let (c,r)=receive(dir,command_size(dir,"locked",false,"256").output().unwrap());
    assert_eq!(state(&r,"lod"),"miss");assert_eq!(state(&r,"bake"),"miss");
    drop(lock);
    let (d,_)=receive(dir,command_size(dir,"locked-reference",true,"256").output().unwrap());
    same(dir,&c,&d);
}


#[test]
fn frequently_reused_lod_survives_color_bakes_filling_the_cache() {
    let tmp=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let dir=tmp.path();
    let mut recipe=gb_tools::ops::new_recipe("lru","blank").unwrap();
    recipe["clay"]["voxel"]=json!(0.025);
    recipe["material"]=json!({"tint":{"color":[0.3,0.4,0.5]}});
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let (_,r)=build(dir,"first",false);
    assert_eq!(state(&r,"lod"),"miss");assert_eq!(state(&r,"bake"),"miss");
    let mut old=entries(dir);
    assert_eq!(old.len(),2);
    // The LOD entry contains atlas charts metadata; the maps entry does not.
    // Make the LOD deliberately oldest, regardless of either entry's size.
    let charts=b"\"charts\"";
    old.sort_by_key(|p|!fs::read(p).unwrap().windows(charts.len()).any(|w|w==charts));
    let (lod,maps)=(&old[0],&old[1]);
    let age=|p:&Path,seconds|fs::OpenOptions::new().write(true).open(p).unwrap()
        .set_modified(std::time::UNIX_EPOCH+std::time::Duration::from_secs(seconds)).unwrap();
    age(lod,10);age(maps,20);
    let cache=dir.join(".globberator/build-cache");
    let room=512*1024*1024-old.iter().map(|p|fs::metadata(p).unwrap().len()).sum::<u64>();
    // Fill exactly to quota with two sparse, unused, newer entries.
    for (label,bytes) in [('a',room/2),('b',room-room/2)] {
        let p=cache.join(format!("{}.bin",label.to_string().repeat(64)));
        fs::File::create(&p).unwrap().set_len(bytes).unwrap();
        age(&p,30);
    }
    recipe["material"]["tint"]["color"]=json!([0.6,0.5,0.4]);
    fs::write(dir.join("r.json"),recipe.to_string()).unwrap();
    let (changed,r)=build(dir,"new-color",false);
    assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"miss");
    assert!(lod.exists(),"reused LOD must outlive newer, unused entries");
    assert!(!maps.exists(),"unused prior color maps should be evicted first");
    assert!(entries(dir).iter().map(|p|fs::metadata(p).unwrap().len()).sum::<u64>()<=512*1024*1024);
    let (again,r)=build(dir,"again",false);
    assert_eq!(state(&r,"lod"),"hit");assert_eq!(state(&r,"bake"),"hit");
    same(dir,&changed,&again);
}
