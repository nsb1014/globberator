mod common;
use common::{cli,scratch,write_json,read_json};
use serde_json::{json,Value};

fn recipe()->Value {
    let mut r=gb_tools::ops::new_recipe("remove-control","blank").unwrap();
    r["parts"]=json!([{"uid":"skull","part":"blob","mount":{"bind":["r0","r1",0.5],"frame":"world"},
        "offset":[0.05,0.02,0.01],"params":{"radii":[0.08,0.07,0.06]}}]);
    r
}

#[test]
fn remove_a_field_or_array_entry_without_deleting_its_part() {
    let r=recipe();
    for op in [json!({"op":"remove","uid":"skull","path":"mount.frame"}),
        json!({"op":"remove","uid":"skull","path":"/mount/frame"}),
        json!({"op":"remove","path":"/parts/0/mount/frame"}),
        json!({"op":"remove","path":"parts.0.mount.frame"}),
        json!({"op":"remove","path":["parts",0,"mount","frame"]})] {
        let (out,change)=gb_tools::ops::apply_ops(&r,&[op]).unwrap();
        assert_eq!(out["parts"].as_array().unwrap().len(),1);
        assert!(out["parts"][0]["mount"].get("frame").is_none());
        assert_eq!(change[0]["pointer"],"/parts/0/mount/frame");
        assert_eq!(change[0]["before"],"world");
        assert_eq!(r["parts"][0]["mount"]["frame"],"world");
    }
    let (out,_)=gb_tools::ops::apply_ops(&r,&[json!({"op":"remove","uid":"skull"})]).unwrap();
    assert_eq!(out["parts"],json!([]));
    let (out,_)=gb_tools::ops::apply_ops(&r,&[json!({"op":"set","uid":"skull","path":"offset","value":[0.1,0.0,0.0]})]).unwrap();
    assert_eq!(out["parts"][0]["offset"],json!([0.1,0.0,0.0]));
}

#[test]
fn invalid_edits_never_write_a_partial_candidate() {
    let dir=scratch("apply-remove");let source=dir.join("r.json");let ops=dir.join("ops.json");let out=dir.join("out.json");
    let r=recipe();write_json(&source,&r);
    for (bad,code) in [
        (json!({"op":"remove","uid":"skull","path":"mount.missing"}),"edit.missingPath"),
        (json!({"op":"remove","uid":"skull","path":"mount..frame"}),"edit.invalidPath"),
        (json!({"op":"remove","uid":"skull","path":".mount.frame"}),"edit.invalidPath"),
        (json!({"op":"remove","uid":"skull","path":"mount.frame."}),"edit.invalidPath"),
        (json!({"op":"set","uid":"skull","path":"mount..frame","value":"local"}),"edit.invalidPath"),
        (json!({"op":"remove","uid":"skull","path":"unknown.inner"}),"edit.missingParent"),
        (json!({"op":"remove","uid":"skull","path":"/parts/0/offset"}),"edit.absoluteUidPath"),
        (json!({"op":"remove","path":"/parts/0"}),"edit.removeWholeItem"),
        (json!({"op":"remove","uid":"skull","path":null}),"edit.invalidPath"),
        (json!({"op":"remove","uid":"skull","value":null}),"edit.unknownField"),
        (json!({"op":"remove","path":"/parts/99/offset"}),"edit.missingParent"),
        (json!({"op":"remove","uid":null,"path":"parts.0.offset"}),"edit.invalidUid"),
        (json!({"op":"remove"}),"edit.missingUid"),
        (json!({"op":"set","path":"parts/0/offset","value":[0.,0.,0.]}),"edit.invalidPath"),
        (json!({"op":"set","uid":"skull","path":"offset"}),"edit.missingValue"),
        (json!({"op":"set","uid":"skull","path":"offset","value":[0.,0.,0.],"factor":2}),"edit.unknownField"),
        (json!({"op":"scale","path":"parts/0/offset","factor":2}),"edit.invalidPath"),
        (json!({"op":"scale","path":"parts..0.offset","factor":2}),"edit.invalidPath"),
        (json!({"op":"scale","uid":"skull","path":"offset","factor":2,"note":"ignored"}),"edit.unknownField"),
        (json!({"op":"scale","uid":null,"path":"parts.0.offset","factor":2}),"edit.invalidUid"),
        (json!({"op":"scale","uid":"skull","path":"offset","factor":"2"}),"edit.invalidFactor"),
        (json!({"op":"scale","uid":"skull","path":"offset","factor":null}),"edit.invalidFactor"),
        (json!({"op":"scale","uid":"skull","path":"missing","factor":2}),"edit.notNumeric")
    ] {
        write_json(&ops,&json!([{"op":"set","path":"name","value":"changed"},bad]));
        let err=cli(&["apply",source.to_str().unwrap(),ops.to_str().unwrap(),"--out",out.to_str().unwrap()]).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}")); assert_eq!(d.code,code);assert!(d.path.starts_with("/"));assert!(d.allowed.is_object());
        assert!(!out.exists());
        assert_eq!(read_json(&source),r);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scale_valid_paths_and_ambiguous_uid() {
    let r=recipe();
    for op in [
        json!({"op":"scale","uid":"skull","path":"offset","factor":2}),
        json!({"op":"scale","path":"/parts/0/offset","factor":2}),
        json!({"op":"scale","path":"parts.0.offset","factor":2}),
        json!({"op":"scale","path":["parts",0,"offset"],"factor":2}),
    ] {
        let (out,change)=gb_tools::ops::apply_ops(&r,&[op]).unwrap();
        assert_eq!(out["parts"][0]["offset"],json!([0.1,0.04,0.02]));
        assert_eq!(change[0]["pointer"],"/parts/0/offset");
        assert_eq!(r["parts"][0]["offset"],json!([0.05,0.02,0.01]));
    }
    let (out,_)=gb_tools::ops::apply_ops(&r,&[json!({"op":"scale","uid":"skull","path":"offset"})]).unwrap();
    assert_eq!(out["parts"][0]["offset"],r["parts"][0]["offset"]);
    let mut ambiguous=r.clone();
    ambiguous["spine"][0]["id"]=json!("skull");
    let err=gb_tools::ops::apply_ops(&ambiguous,&[json!({"op":"scale","uid":"skull","path":"offset","factor":2})]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.ambiguousUid");assert_eq!(d.received.as_ref().unwrap()["matches"],2);assert_eq!(d.allowed["matches"]["maximum"],1);
}
