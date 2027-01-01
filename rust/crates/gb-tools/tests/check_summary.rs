//! Ordinary publication reports integrity and actual author contracts; selected
//! views show the planted defects instead of a global check verdict.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use gb_render::GlbAsset;
use serde_json::{json, Value};
use std::path::{Path,PathBuf};

fn build(label:&str,recipe:&Value)->(PathBuf,Value,Value) {
    let dir=scratch(label);
    let path=dir.join("walker.json"); write_json(&path,recipe);
    let out=dir.join("built");
    let printed=cli(&["build",path.to_str().unwrap(),"--lods","7000,3000","--texture","128",
        "--ao-rays","2","--out",out.to_str().unwrap()]).unwrap();
    let saved:Value=serde_json::from_slice(&std::fs::read(printed["report"].as_str().unwrap()).unwrap()).unwrap();
    (dir,printed,saved)
}

fn ordinary_report(printed:&Value,saved:&Value) {
    common::assert_published_integrity(printed);
    assert_eq!(saved["validation"]["errors"].as_f64(),Some(0.0));
    for key in ["gates","flags","diagnostics","behavior","checks","notRun","pass","deformedContacts"] {
        assert!(printed.get(key).is_none(),"ordinary summary should not contain {key}: {printed}");
        assert!(saved.get(key).is_none(),"ordinary report should not contain {key}");
    }
    assert!(saved["restProportions"].is_object(),"{saved}");
    assert!(saved["authoredContracts"]["violations"].as_array().is_none_or(|v|v.is_empty()),"{saved}");
    assert!(printed.get("authoredContracts").is_none(),"full observations belong in the report file");
    assert!(printed.get("authoredMisses").is_none(),"no missed declared requirement in this fixture: {printed}");
    assert!(printed.get("missedHolds").is_none(),"{printed}");
    assert!(printed.get("missingClips").is_none(),"{printed}");
    if saved["connections"]["coverage"]["declared"]["count"].as_f64().unwrap_or(0.0) == 0.0 {
        assert!(printed.get("connectionCoverage").is_none(),"{printed}");
    }
}

fn floor_picture(file:&Path,dir:&Path,clip:&str)->Value{
    let image=cli(&["render","--glb",file.to_str().unwrap(),"--clip",clip,"--time","0.5",
        "--show","floor","--views","side","--size","640x400","--out",dir.to_str().unwrap()]).unwrap();
    assert!(Path::new(image["contactSheet"].as_str().unwrap()).is_file(),"{image}");
    assert_eq!(image["show"]["clip"],clip);
    assert_eq!(image["show"]["time"],0.5);
    assert_eq!(image["show"]["sampling"]["sampledCount"].as_f64(),Some(1.0));
    assert!(image.get("pass").is_none()&&image["show"].get("pass").is_none());
    image
}

#[test]
fn grounded_defect_has_a_picture_and_airborne_measurement_is_not_a_grade() {
    let mut recipe=bodies::walker("compact review");
    // Actual legal authored translation pushes a limb below the plane.
    recipe["rig"]["constraints"]["fore_upper_L"]=json!({"translation":[[0,0],[-0.18,0],[0,0]]});
    let moving=|ground|json!({"from":"rest","length":1,"loop":false,"ground":ground,
        "tracks":{"bone:fore_upper_L.translation":[[0,0,0,0],[0.5,0,-0.12,0],[1,0,0,0]]}});
    recipe["motion"]=json!({"fps":30,"include":["sink"],"clips":{"sink":moving(true)}});
    recipe["expectations"]["clips"]=json!(["sink"]);
    let (dir,printed,saved)=build("printed-ground-fault",&recipe);
    ordinary_report(&printed,&saved);
    assert!(saved["game"]["deformedContacts"].is_array());
    let file=Path::new(printed["glb"].as_str().unwrap());
    let min_depth=0.06*saved["metersPerUnit"].as_f64().unwrap();
    let glb=GlbAsset::load(&std::fs::read(file).unwrap()).unwrap();
    let ground=gb_tools::floor_measurements::measure(&glb,Some("sink")).unwrap();
    assert!(ground["clips"].as_array().unwrap().iter().any(|r|r["thirdDepthM"].as_f64().unwrap()>0.003),"{ground}");
    let support=gb_tools::support_measurements::measure(&glb,None,Some("sink")).unwrap();
    assert!(support["clips"]["sink"]["fore_L"]["sink"].as_f64().unwrap()>min_depth,"{support}");
    let picture=floor_picture(file,&dir.join("picture"),"sink");
    assert!(picture["show"]["measurement"]["deepest"].as_f64().unwrap()>min_depth,"{picture}");
    let parts=&picture["show"]["measurement"]["peakParts"];
    assert!(parts.as_array().is_some_and(|p|p.iter().any(|n|n.as_str().is_some_and(|s|s.contains("fore")))),"{picture}");

    recipe["motion"]=json!({"fps":30,"include":["air"],"clips":{"air":moving(false)}});
    recipe["expectations"]["clips"]=json!(["air"]);
    let (dir,printed,saved)=build("printed-air-coverage",&recipe);
    ordinary_report(&printed,&saved);
    let file=Path::new(printed["glb"].as_str().unwrap());
    let glb=GlbAsset::load(&std::fs::read(file).unwrap()).unwrap();
    let ground=gb_tools::floor_measurements::measure(&glb,Some("air")).unwrap();
    assert_eq!(ground["clips"],json!([{"clip":"air","grounded":false}]));
    assert!(saved["game"]["deformedContacts"].as_array().unwrap().iter().any(|r|r["state"]=="notApplicable"));
    // An explicitly selected plane picture still shows what lies below y=0
    // even in an airborne action, without inferring a floor constraint.
    let picture=floor_picture(file,&dir.join("picture"),"air");
    assert!(picture["show"]["measurement"]["deepest"].as_f64().unwrap()>min_depth);
}

#[test]
fn ordinary_summary_stays_compact_and_declared_clip_evidence_is_preserved() {
    let recipe=bodies::walker("compact clips");
    let (_,printed,saved)=build("printed-clips-walker",&recipe);
    ordinary_report(&printed,&saved);
    assert!(saved.get("rom").is_none());
    let file=Path::new(printed["glb"].as_str().unwrap());
    let glb=GlbAsset::load(&std::fs::read(file).unwrap()).unwrap();
    let names=glb.animation_names();
    assert!(!names.is_empty());
    let selected=gb_tools::validate::validate_file(file,&names).unwrap();
    assert_eq!(selected["valid"],true,"{selected}");
    assert_eq!(selected["requiredClipsReadable"],true,"{selected}");
    let r=gb_core::Recipe::from_value(recipe).unwrap();
    let contract=gb_tools::behavior::declared_joint_motion(&glb,Some(&r),Some(&names));
    assert_eq!(contract["sourceMatch"],true,"{contract}");
    assert_eq!(contract["blocking"],false,"{contract}");
    let saved_joints=&saved["authoredContracts"]["jointMotion"];
    assert!(saved_joints.is_object(),"saved report retains joint observations");
    // Native validation reads the frozen contract without a supplied recipe.
    assert!(saved_joints["sourceMatch"].is_null());
    assert_eq!(saved_joints["blocking"],false);
    for name in names {
        assert!(contract["clips"][&name]["status"].is_string(),"{contract}");
        assert!(contract["clips"][&name]["rows"].is_array(),"{contract}");
        assert!(saved_joints["clips"][&name]["rows"].is_array(),"saved report must retain all measured rows");
    }
    // Measure the same JSON formatting the CLI writes, not a compacted proxy.
    let printed_chars=gb_tools::jsfmt::pretty(&printed).chars().count()+1;
    assert!(printed_chars<2000,"{printed_chars} characters; clean walker summary must stay concise");
}
