//! Draft evidence generator: same findings and row selection, old vs prototype.
//! The optional private fixture folder makes the comparison reproducible without
//! adding extra fixture data or changing the public CLI.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, time::Instant};

fn compare(recipe: &Recipe, out: &Path, prototype_first: bool) -> (Value, Value, u128, u128) {
    let run=|prototype| {
        let start=Instant::now();
        let report=if prototype {
            gb_tools::inspect::inspect_prototype(recipe,&out.join("prototype"),None,8)
        } else { gb_tools::inspect::inspect(recipe,&out.join("baseline"),None,8) }.unwrap();
        (report,start.elapsed().as_millis())
    };
    let ((old,old_ms),(new,new_ms))=if prototype_first { let n=run(true);(run(false),n) } else {(run(false),run(true))};
    let compare=|v:&Value|{let mut r=v.clone();r.as_object_mut().unwrap().remove("contactSheet");r};
    assert_eq!(compare(&old),compare(&new),"prototype changed a finding or its coverage");
    (old,new,old_ms,new_ms)
}

#[test]
fn draft_inspect_picture_parity() {
    if let Some(dir)=std::env::var_os("GB_INSPECT_PROTO_DIR") {
        let dir=PathBuf::from(dir);
        let mut paths:Vec<_>=std::fs::read_dir(dir.join("cases")).unwrap().map(|r|r.unwrap().path()).filter(|p|p.extension().is_some_and(|x|x=="json")).collect();
        paths.sort();
        let mut timings=vec![];
        for (i,path) in paths.iter().enumerate() {
            let id=path.file_stem().unwrap().to_str().unwrap();
            let recipe=Recipe::load(path).unwrap();
            let (old,_,old_ms,new_ms)=compare(&recipe,&dir.join("native").join(id),i%2==1);
            println!("{id}: {old_ms}ms baseline / {new_ms}ms prototype, {} findings",old["eventCount"]);
            timings.push(json!({"id":id,"baselineMs":old_ms,"prototypeMs":new_ms,"events":old["events"],"eventCount":old["eventCount"]}));
        }
        std::fs::write(dir.join("native/timings-private.json"),serde_json::to_vec_pretty(&timings).unwrap()).unwrap();
    } else {
        let mut r=bodies::walker("draft visual parity");
        r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{"from":"rest","length":1,"loop":false,"ground":false,
            "tracks":{"bone:hind_upper_L.rotation":[[0,0,0,0],[0.97,0,0,0],[1,-80,0,0]]}}}});
        r["expectations"]["clips"]=json!(["act"]);
        let recipe=Recipe::from_value(r).unwrap();
        let dir=std::env::temp_dir().join(format!("gb-draft-inspect-{}",std::process::id()));
        let (old,_,_,_)=compare(&recipe,&dir,false);
        assert!(old["events"].as_array().unwrap().iter().any(|e|e["kind"]=="collision"));
        let _=std::fs::remove_dir_all(dir);
    }
}
