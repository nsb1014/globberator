//! `motion clear` on a body of many parts. Alone in its file, so the most memory
//! that this process ever held is its own.
mod common;
use common::{cli, scratch, write_json};
use serde_json::{json, Value};
use std::path::Path;

/// Two arms that press into the trunk, and studs all along it: one row on the back, and
/// one down the side where the left arm comes by.
fn studded(count: usize, long: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("many", "blank").unwrap();
    r["clay"] = json!({"voxel": 0.018, "smoothing": 3, "weightFalloff": 0.012});
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.15, "h": 0.15}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.15, "h": 0.15}]);
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]});
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
        "segments": [[0.26, 0, 0], [0.02, 0, -0.22], [0, 0, -0.16]], "radii": [0.045, 0.035, 0.03, 0.03], "bendLimits": [[0, 150], null],
        "articulation":{
            "first":{"type":"swing","axis":[1,0,0],"up":[0,1,0],"cone":70,"twist":[-45,45]},
            "joints":[{"axis":[0,1,0]},{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":90,"twist":[-75,75]}],
            "last":{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":90,"twist":[-75,75]}
        }}]);
    r["parts"] = (1..=count).map(|k| json!({"uid": format!("stud{k}"), "part": "prims", "surface": "separate", "orient": "surface",
        "mount": {"bind": ["r0", "r1", 0.05 + 0.9 * (k as f64) / count as f64], "theta": if k % 4 == 0 { 45 } else { 90 }}, "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.01, 0.03, 0.01]}]}})).collect();
    let fold = |d: f64| json!([[0, 0, 0, 0], [long / 2.0, 0, d, 0], [long, 0, 0, 0]]);
    r["motion"] = json!({"include": ["press"], "clips": {"press": {"length": long, "loop": false, "ground": false, "tracks": {"bone:arm_0_L.rotation": fold(23.0), "bone:arm_0_R.rotation": fold(-23.0)}}}});
    r
}

/// The most memory held since the last look, in MB, where the system tells.
fn peak() -> Option<f64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: f64 = text.lines().find(|l| l.starts_with("VmHWM"))?.split_whitespace().nth(1)?.parse().ok()?;
    std::fs::write("/proc/self/clear_refs", "5").ok()?;
    Some(kb / 1024.0)
}

fn scan(file: &Path) -> Vec<(Value, f64)> {
    let out=file.with_extension("touch-review");
    let shown=cli(&["motion", "touch", file.to_str().unwrap(), "--out", out.to_str().unwrap()]).unwrap();
    // Compare every measured row, not only the first 12 in the printed review.
    let v=common::read_json(Path::new(shown["report"].as_str().unwrap()));
    v["pairs"].as_array().unwrap().iter().map(|p| (p["between"].clone(), p["worst"]["depthM"].as_f64().unwrap_or(0.0))).collect()
}

#[test]
fn many_parts_and_a_long_clip_are_gone_through_without_keeping_them_all() {
    let dir = scratch("clear-many");
    let mut most = vec![];
    for long in [1.0, 6.0] {
        let file = dir.join(format!("r{long}.json"));
        write_json(&file, &studded(80, long));
        let was = scan(&file);
        peak();
        let began = std::time::Instant::now();
        let out = dir.join(format!("out{long}"));
        // Every moment of the change is compared for all 3400 pairs of parts.
        let v = cli(&["motion", "clear", file.to_str().unwrap(), "--clip", "press", "--between", "arm_L,body", "--out", out.to_str().unwrap()]).unwrap();
        most.push((peak(), began.elapsed().as_secs_f64(), v["checked"]["times"].as_u64().unwrap()));
        assert!(v["pairs"][0]["cleared"] == true && v["changed"] == true, "{v}");
        // The same recipe looked through by the other command: no two parts are deeper than
        // they were, unless it says which.
        for (between, depth) in scan(&out.join("recipe.json")) {
            let before = was.iter().find(|p| p.0 == between).map_or(0.0, |p| p.1);
            let told = v["madeWorse"].as_array().into_iter().flatten().any(|w| w["between"] == between);
            assert!(depth <= before + 0.001 || told, "{between}: {before} to {depth} {v}");
            assert!(between != json!(["arm_L", "body"]) && between != json!(["body", "arm_L"]) || depth < 0.001, "{between} {depth}");
        }
    }
    eprintln!("{most:?}");
    assert!(most[1].2 > 4 * most[0].2, "{most:?}");
    // One number for each pair and moment, three times over, would be 30 MB more by itself, and
    // what is worked out for each pose a lot more: 160 MB in all.
    if let (Some(short), Some(long)) = (most[0].0, most[1].0) { assert!(long < short + 60.0, "{most:?}"); }
}
