//! Explicit texture gutter through the shared authoring/export entry points.
mod common;
use common::*;
use serde_json::json;
use std::path::PathBuf;

#[test]
fn padding_is_opt_in_and_shared_with_mcp() {
    let tmp = scratch("texture-padding");
    let recipe = tmp.join("r.json");
    let r = recipe.to_str().unwrap();
    cli(&["new", "--out", r]).unwrap();
    let mut builds = vec![];
    for (folder, padding) in [("default", None), ("same", Some("2")), ("tight", Some("1"))] {
        let out = tmp.join(folder);
        let mut a = vec!["build", r, "--out", out.to_str().unwrap(), "--voxel", "0.025",
            "--lods", "2000,800", "--texture", "256"];
        if let Some(p) = padding { a.extend(["--texture-padding", p]); }
        let result = cli(&a).unwrap();
        common::assert_published_integrity(&result);
        let report = read_json(&PathBuf::from(result["report"].as_str().unwrap()));
        let atlas = &report["game"]["atlas"];
        assert_eq!(atlas["resolution"], 256);
        assert_eq!(atlas["padding"], if folder == "tight" { 1 } else { 2 });
        if padding.is_some() {
            assert_eq!(atlas["packingGrid"], 256);
            assert_eq!(atlas["packingPadding"].as_f64(), atlas["padding"].as_f64());
        } else { assert!(atlas.get("packingGrid").is_none()); }
        builds.push(PathBuf::from(result["glb"].as_str().unwrap()));
    }
    assert_eq!(digest(&builds[0]), digest(&builds[1]));
    assert_ne!(digest(&builds[0]), digest(&builds[2]));
    let out = tmp.join("mcp");
    let argv = gb_tools::actions::to_argv("build", &json!({"recipe":r,"out":out,"voxel":0.025,"lods":"2000,800","texture":256,"texture_padding":1})).unwrap();
    let result = gb_tools::cmd::dispatch(&argv).unwrap();
    assert_eq!(digest(&builds[2]), digest(&PathBuf::from(result["glb"].as_str().unwrap())));
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn invalid_padding_is_refused_early() {
    let tmp = scratch("texture-padding-bad");
    let recipe = tmp.join("r.json");
    let r = recipe.to_str().unwrap();
    cli(&["new", "--out", r]).unwrap();
    let out = tmp.join("bad");
    for v in ["0","-1","1.2","1.0000000000000001","NaN","inf","129","10000000000000000000"] {
        let err = cli(&["build",r,"--out",out.to_str().unwrap(),"--texture-padding",v]).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.path,"--texture-padding");
        assert_eq!(d.allowed["type"],"integer");
        // CLI validates integer syntax before the narrower texture range.
        if let Ok(n)=v.parse::<usize>() {
            assert_eq!(d.code,"build.texturePaddingRange");
            assert_eq!(d.received,Some(json!(n)));
            assert_eq!(d.allowed["minimum"],1);
            assert_eq!(d.allowed["maximum"],128);
        } else {
            assert_eq!(d.code,"argument.invalidValue");
            assert_eq!(d.received,Some(json!(v)));
            assert_eq!(d.allowed["minimum"],0);
            assert_eq!(d.allowed["maximum"],json!(usize::MAX));
        }
        assert!(!out.exists());
    }
    for extra in [vec!["--dense"],vec!["--texture","8"]] {
        let mut a = vec!["build",r,"--out",out.to_str().unwrap(),"--texture-padding","4"];
        let dense=extra[0]=="--dense";
        a.extend(extra);
        let err=cli(&a).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.path,"--texture-padding");
        if dense {
            assert_eq!(d.code,"build.texturePaddingDense");
            assert_eq!(d.received,Some(json!({"padding":4,"dense":true})));
            assert_eq!(d.allowed["dense"]["const"],false);
        }else{
            assert_eq!(d.code,"build.texturePaddingFit");
            assert_eq!(d.received,Some(json!({"padding":4,"resolution":8})));
            assert_eq!(d.allowed["padding"]["doubleExclusiveMaximum"],8);
        }
        assert!(!out.exists());
    }
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn keep_freezes_padding_and_deliver_copies_the_saved_bytes() {
    let tmp = scratch("texture-padding-keep");
    let recipe = tmp.join("r.json");
    let r = recipe.to_str().unwrap();
    cli(&["new", "--out", r]).unwrap();
    let home = tmp.join("kept");
    let h = home.to_str().unwrap();
    let keep = |padding| cli(&["keep",r,"--out",h,"--no-anim","--voxel","0.025",
        "--lods","2000","--texture","256","--texture-padding",padding]).unwrap();
    let a = keep("1");
    let b = keep("2");
    for row in [&a,&b] {
        assert_eq!(row["artifactReady"], true, "{row}");
        assert!(row.get("check").is_none(), "{row}");
    }
    assert_ne!(a["id"], b["id"]);
    assert_eq!(keep("1")["id"], a["id"]);
    let dest = tmp.join("delivery");
    let d = cli(&["kept",r,"--out",h,"--id",a["id"].as_str().unwrap(),"--deliver",dest.to_str().unwrap(),"--no-video"]).unwrap();
    assert!(d["options"].as_array().unwrap().windows(2).any(|w| w[0] == "--texture-padding" && w[1] == "1"), "{d}");
    let receipt = read_json(&dest.join("delivery.json"));
    let actual = PathBuf::from(d["files"]["glb"].as_str().unwrap());
    assert_eq!(receipt["files"]["glb"]["sha256"], digest(&actual));
    let report = read_json(&PathBuf::from(d["files"]["report"].as_str().unwrap()));
    assert_eq!(report["game"]["atlas"]["padding"], 1);
    let _ = std::fs::remove_dir_all(tmp);
}
