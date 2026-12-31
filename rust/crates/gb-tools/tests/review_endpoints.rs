//! A serious collision at the terminal pose can be hidden by a view and by
//! a sampler which stops at the last interval instead of the last pose.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use serde_json::{json, Value};

fn walker() -> Value {
    let mut r = bodies::walker("review endpoints");
    // Same stock real body and same legal hind swing at the held and final
    // poses. The final-only clip reaches it after the last 15Hz sample.
    let clip = |keys: Value, looping| json!({
        "from":"rest","length":1,"loop":looping,"ground":false,
        "tracks":{"bone:hind_upper_L.rotation":keys}
    });
    r["motion"] = json!({"fps":30,"include":["held","endpoint","loop","clear","mild"],"clips":{
        "held": clip(json!([[0,0,0,0],[0.5,-80,0,0],[1,-80,0,0]]),false),
        "endpoint": clip(json!([[0,0,0,0],[0.97,0,0,0],[1,-80,0,0]]),false),
        "loop": clip(json!([[0,-80,0,0],[0.5,0,0,0],[1,-80,0,0]]),true),
        "clear": clip(json!([[0,0,0,0],[1,0,0,0]]),false),
        "mild": clip(json!([[0,0,0,0],[0.97,0,0,0],[1,80,0,0]]),false)
    }});
    r["expectations"]["clips"] = json!(["held","endpoint","loop","clear","mild"]);
    r
}

#[test]
fn one_shot_endpoints_are_reviewed_without_crediting_extra_persistence() {
    let dir = scratch("review-endpoints");
    let path = dir.join("walker.json");
    write_json(&path, &walker());
    let out = dir.join("checked");
    let result = cli(&["check",path.to_str().unwrap(),"--only","overlap,stretch",
        "--dense","--texture","128","--ao-rays","4","--fresh","--out",out.to_str().unwrap()]).unwrap();
    assert!(result["pass"].is_null(),"partial check, not a clearance");
    let saved: Value = serde_json::from_slice(&std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    let clips = &saved["diagnostics"]["clipping"]["clips"];
    // This reply is deliberately concise; exact counts, endpoint events
    // and frames are in the complete saved evidence below.
    assert!(result.get("diagnostics").is_none());
    for clip in ["held","endpoint","loop","mild"] {
        assert!(clips[clip]["events"].is_array());
        assert!(clips[clip]["frames"].is_number());
    }
    assert_eq!(clips["held"]["frames"],31);
    assert_eq!(clips["endpoint"]["frames"],31);
    assert_eq!(clips["loop"]["frames"],30);
    assert_eq!(clips["clear"]["frames"],31);
    assert_eq!(clips["held"]["declaredIntervals"],15);
    // The shipped final skin is identical. Do not equate dense buried vertex
    // counts or ray depths with exported contact measurements.
    let glb = gb_render::scene::GlbAsset::load(&std::fs::read(result["glb"].as_str().unwrap()).unwrap()).unwrap();
    let pose = |clip| glb.scene(0,Some(clip),1.0,false).unwrap().meshes.remove(0).positions;
    let (held,end)=(pose("held"),pose("endpoint"));
    assert!(held.iter().zip(&end).all(|(a,b)| (a-b).abs()<1e-5));
    assert!(!clips["held"]["events"].as_array().unwrap().is_empty(),"the real held pose penetrates");
    let events = clips["endpoint"]["events"].as_array().unwrap();
    assert!(!events.is_empty(),"the final-pose collision must not disappear");
    for e in events.iter().filter(|e| e["kind"]=="collision") {
        assert_eq!(e["peakTime"],1.0);
        assert_eq!(e["from"],1.0);
        assert_eq!(e["to"],1.0);
        assert_eq!(e["broadSampleSeconds"],0.0);
        assert_eq!(e["separatedSampleSeconds"],0.0);
        assert_eq!(e["broadSampleShare"],0.0);
        assert_eq!(e["separatedSampleShare"],0.0);
    }
    // Below the ordinary 5%-height depth threshold, a qualifying final
    // collision gets a warning without assuming any extra duration.
    let flags = saved["flags"].as_array().unwrap();
    let clipping = |clip: &'static str| flags.iter().filter(move |f| f["source"]=="clipping" && f["clip"]==clip).collect::<Vec<_>>();
    assert!(clipping("endpoint").iter().any(|f| f["severity"]=="warning" &&
        f["atEnd"]==true && f["depthOfHeight"].as_f64().unwrap()<0.05));
    assert!(clipping("held").iter().any(|f| f["severity"]=="warning"));
    assert!(clipping("loop").iter().all(|f| f.get("atEnd").is_none()));
    let mild = clipping("mild");
    assert!(!mild.is_empty(), "a light actual contact should still be reported");
    assert!(mild.iter().all(|f| f["severity"]=="info" && f.get("atEnd").is_none()));
    assert!(clipping("clear").is_empty());
    assert!(clips["clear"]["events"].as_array().unwrap().is_empty());
    let stretch = &saved["diagnostics"]["deformation"]["clips"];
    assert_eq!(stretch["endpoint"]["frames"],7);
    assert_eq!(stretch["loop"]["frames"],6);
    assert!(stretch["endpoint"]["maxStretch"]["ratio"].as_f64().unwrap()>1.0);
    assert_eq!(stretch["endpoint"]["maxStretch"]["time"],1.0);
    assert_eq!(stretch["endpoint"]["maxStretch"]["ratio"],stretch["held"]["maxStretch"]["ratio"]);
    assert_eq!(stretch["endpoint"]["maxPinch"]["time"],1.0);
    assert!(stretch["endpoint"]["maxPinch"]["ratio"].as_f64().unwrap()<0.95);
    // The held clip travels through more poses; its worst pinch may occur
    // on the way to the final pose, rather than in the held pose itself.
    assert_eq!(stretch["clear"]["maxStretch"]["ratio"],1.0);
    assert!(saved["coverage"].as_str().unwrap().contains("LOD0 154 moments"));
    assert!(saved["coverage"].as_str().unwrap().contains("lower levels only LOD0 peaks"));
    let coverage = saved["reviewCoverage"]["clips"].as_array().unwrap();
    let row = |n: &str| coverage.iter().find(|x| x["clip"]==n).unwrap();
    assert_eq!(row("endpoint")["overlapTimes"].as_array().unwrap().last().unwrap().as_f64(),Some(1.0));
    assert_eq!(row("endpoint")["stretchSummaryTimes"].as_array().unwrap().last().unwrap().as_f64(),Some(1.0));
    assert!(row("loop")["overlapTimes"].as_array().unwrap().iter().all(|t| t.as_f64().unwrap()<1.0));
    // Same actual project cache path must retain the new measurements.
    let again = cli(&["check",path.to_str().unwrap(),"--only","overlap,stretch",
        "--dense","--texture","128","--ao-rays","4","--out",out.to_str().unwrap()]).unwrap();
    let repeated:Value=serde_json::from_slice(&std::fs::read(again["report"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(repeated["checks"]["overlap"]["reused"],"5 of 5");
    assert_eq!(repeated["checks"]["stretch"]["reused"],"5 of 5");
    assert_eq!(repeated["diagnostics"]["clipping"],saved["diagnostics"]["clipping"]);
    assert_eq!(repeated["coverage"],saved["coverage"]);
}

#[test]
fn static_partial_check_does_not_claim_clip_clearance() {
    let dir = scratch("review-no-clips");
    let path = dir.join("walker.json");
    write_json(&path, &walker());
    let out = dir.join("checked");
    let result = cli(&["check",path.to_str().unwrap(),"--only","overlap,stretch",
        "--dense","--texture","128","--ao-rays","4","--no-anim","--out",out.to_str().unwrap()]).unwrap();
    let saved:Value=serde_json::from_slice(&std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(saved["checks"]["overlap"]["result"],"not applicable");
    assert_eq!(saved["checks"]["stretch"]["result"],"not applicable");
    assert!(result["pass"].is_null());
    assert!(saved["coverage"].as_str().unwrap().contains("no clips built"));
}
