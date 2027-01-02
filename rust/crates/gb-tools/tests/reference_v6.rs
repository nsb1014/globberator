//! Phase 6 exit tests: reference comparison from known orthographic
//! projections of a small fixture (a trunk with eyes, hanging arms and an
//! arch with a gap under it).
mod common;

use common::*;
use gb_core::Recipe;
use gb_tools::reference::{self, ModelRef, Subject};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const SCALE: f64 = 400.0;

fn s(p: &Path) -> String { p.to_str().unwrap().to_string() }

// Reconstruct only the explicit required-target outcome from its rows for
// regression assertions; the comparison itself has no aggregate verdict.
fn required_targets_met(v: &Value) -> bool {
    let checks = &v["checks"];
    assert!(checks.get("pass").is_none(), "{checks}");
    !["failed", "unevaluated"].iter().any(|k| checks[*k].as_array().unwrap().iter().any(|r| r["required"] == true))
}

fn fixture() -> Value {
    let mut r = gb_tools::ops::new_recipe("Ref", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    let cone = |a: [f64; 3], b: [f64; 3]| json!({"type": "cone", "a": a, "b": b, "r": [0.03, 0.03]});
    r["parts"] = json!([
        {"uid": "eye", "part": "prims", "mirror": true, "mount": {"bind": ["r0", "r1", 0.85], "theta": 15, "depth": 1.1},
            "params": {"chain": [[0, 0, 0], [0, 0.05, 0]], "shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.04, 0.04, 0.04]}]}},
        {"uid": "arch", "part": "prims", "mount": {"bind": ["r0", "r1", 0.4], "theta": 90, "depth": 0.95},
            "params": {"chain": [[0, 0, 0], [0, 0.2, 0]], "shapes": [cone([0.0, 0.0, -0.12], [0.0, 0.16, -0.12]), cone([0.0, 0.0, 0.12], [0.0, 0.16, 0.12]), cone([0.0, 0.16, -0.12], [0.0, 0.16, 0.12])]}}
    ]);
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.6], "theta": 0, "depth": 0.9},
        "segments": [[0.05, 0, 0], [0, -0.09, 0]], "radii": [0.03, 0.028, 0.024]}]);
    r
}

/// The four edits of the exit criteria, each alone.
fn variant(name: &str) -> Value {
    let mut r = fixture();
    match name {
        "eye" => r["parts"][0]["mount"]["theta"] = json!(35),
        "arm" => r["limbs"][0]["segments"][1] = json!([0, -0.05, 0]),
        // A plate inside the arch: the gap under it closes, the outline stays.
        "gap" => r["parts"][1]["params"]["shapes"].as_array_mut().unwrap().push(json!({"type": "ellipsoid", "center": [0, 0.08, 0], "radii": [0.02, 0.07, 0.1]})),
        "trunk" => for st in r["spine"].as_array_mut().unwrap() { st["w"] = json!(0.19) },
        _ => panic!("{name}"),
    }
    r
}

fn asset(r: &Value) -> gb_rig::Asset { gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(), &Default::default()).unwrap() }

/// References rendered from the fixture, a manifest naming them, and its lock.
struct Refs { dir: PathBuf, manifest: PathBuf, lock: PathBuf }

fn references(dir: &Path, tweak: impl Fn(&mut Vec<Value>, &Path)) -> Refs {
    let base = dir.join("base.json");
    write_json(&base, &fixture());
    let refs = dir.join("refs");
    let a = asset(&fixture());
    let subject = Subject::from_asset(&a, "base");
    let mut sources = vec![];
    for view in ["side", "front", "top"] {
        let mut src = cli(&["reference", "render", &s(&base), "--view", view, "--scale", &SCALE.to_string(), "--out", &s(&refs), "--id", view]).unwrap();
        let origin = [src["calibration"]["origin"][0].as_f64().unwrap(), src["calibration"]["origin"][1].as_f64().unwrap()];
        let px = |m: ModelRef| { let p = subject.model_point(&m).unwrap(); reference::project_pixel(view, false, SCALE, origin, p).unwrap() };
        let region = |n: &str| ModelRef { bone: None, region: Some(n.into()), point: None };
        let bone = |n: &str| ModelRef { bone: Some(n.into()), region: None, point: None };
        src["approved"] = json!(true);
        src["landmarks"] = match view {
            "side" => json!({"pelvis": {"at": px(bone("pelvis")), "model": {"bone": "pelvis"}, "anchor": true},
                "chest": {"at": px(bone("chest")), "model": {"bone": "chest"}, "anchor": true},
                "arch": {"at": px(region("arch")), "model": {"region": "arch"}, "anchor": true},
                "eye": {"at": px(region("eye_L")), "model": {"region": "eye_L"}},
                "hand": {"at": px(region("arm_L")), "model": {"region": "arm_L"}}}),
            "front" => json!({"eye_L": {"at": px(region("eye_L")), "model": {"region": "eye_L"}, "anchor": true},
                "eye_R": {"at": px(region("eye_R")), "model": {"region": "eye_R"}, "anchor": true},
                "arch": {"at": px(region("arch")), "model": {"region": "arch"}, "anchor": true}}),
            _ => json!({"pelvis": {"at": px(bone("pelvis")), "model": {"bone": "pelvis"}, "anchor": true},
                "chest": {"at": px(bone("chest")), "model": {"bone": "chest"}, "anchor": true},
                "arm_L": {"at": px(region("arm_L")), "model": {"region": "arm_L"}, "anchor": true}}),
        };
        src["checks"] = json!([{"name": format!("{view} silhouette"), "metric": "iou", "min": 0.94}]);
        sources.push(src);
    }
    sources[1]["holdout"] = json!(true);
    sources[2]["role"] = json!("generated");
    sources[2]["approved"] = json!(false);
    tweak(&mut sources, &refs);
    let manifest = refs.join("manifest.json");
    write_json(&manifest, &json!({"format": "globberator.references", "version": 1, "brief": "a clay test trunk with eyes, arms and an arch",
        "design": {"proportions": {}, "assumptions": ["the arms hang inside the body outline from the side"]}, "sources": sources}));
    let lock = dir.join("lock.json");
    cli(&["reference", "lock", &s(&manifest), "--recipe", &s(&base), "--out", &s(&lock)]).unwrap();
    Refs { dir: dir.to_path_buf(), manifest, lock }
}

fn compare(r: &Refs, recipe: &Value, name: &str, against: Option<&Path>) -> Value {
    let path = r.dir.join(format!("{name}.json"));
    write_json(&path, recipe);
    let out = r.dir.join(format!("cmp_{name}"));
    let mut args = vec!["reference".to_string(), "compare".into(), s(&path), "--lock".into(), s(&r.lock), "--out".into(), s(&out)];
    if let Some(p) = against { args.extend(["--against".into(), s(p)]); }
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    cli(&argv).unwrap()
}

fn source<'a>(c: &'a Value, id: &str) -> &'a Value { c["sources"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap() }
fn findings<'a>(c: &'a Value, code: &str, src: &str) -> Vec<&'a Value> {
    c["findings"].as_array().unwrap().iter().filter(|f| f["code"] == code && f["source"] == src).collect()
}

/// Legacy 32-strip profile of the model in a view, as the comparison saw it.
fn legacy(c: &Value, id: &str) -> Vec<f64> { source(c, id)["legacyProfile"]["model"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() }
fn profile_change(a: &[f64], b: &[f64]) -> f64 { a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) }

#[test]
fn each_edit_is_found_with_its_region_and_direction_where_the_outer_profile_is_blind() {
    let tmp = scratch("v6-edits");
    let r = references(&tmp, |_, _| {});
    let base = compare(&r, &fixture(), "base", None);
    for id in ["side", "front", "top"] {
        let v = source(&base, id);
        assert_eq!(v["status"], "evaluated", "{id}: {v}");
        assert!(v["metrics"]["iou"].as_f64().unwrap() > 0.995, "{id}: {}", v["metrics"]);
        assert!(v["calibration"]["residualPx"].as_f64().unwrap() < 0.5, "{id}: {}", v["calibration"]);
    }
    let shapes: Vec<&Value> = base["findings"].as_array().unwrap().iter().filter(|f| f["code"].as_str().unwrap().starts_with("reference.") && f["severity"] != "info").collect();
    assert!(shapes.is_empty(), "the fixture against its own projections: {shapes:#?}");
    assert_eq!(required_targets_met(&base), true);
    eprintln!("evidence: the fixture against its own projections: IoU side {} front {} top {}; anchor residual {} / {} / {} px; no findings",
        source(&base, "side")["metrics"]["iou"], source(&base, "front")["metrics"]["iou"], source(&base, "top")["metrics"]["iou"],
        source(&base, "side")["calibration"]["residualPx"], source(&base, "front")["calibration"]["residualPx"], source(&base, "top")["calibration"]["residualPx"]);

    // Each edit: the outer profile in the view that shows it, and what the comparison finds there.
    let cases: [(&str, &str, &str, &str, &str); 4] = [
        ("eye", "side", "reference.region", "eye_L", "shifted +y"),
        ("arm", "side", "reference.region", "arm_L", "shorter along y"),
        ("gap", "side", "reference.gapClosed", "arch", ""),
        ("trunk", "front", "reference.region", "body", "broader along x"),
    ];
    for (name, view, code, region, words) in cases {
        let c = compare(&r, &variant(name), name, None);
        let side_change = profile_change(&legacy(&c, "side"), &legacy(&base, "side"));
        let view_change = profile_change(&legacy(&c, view), &legacy(&base, view));
        let found = findings(&c, code, view);
        let f = found.iter().find(|f| f["region"] == region).unwrap_or_else(|| panic!("{name}: no {code} on {region} in {view}: {:#?}", c["findings"]));
        assert!(f["detail"].as_str().unwrap().contains(words), "{name}: {}", f["detail"]);
        assert!(!f["owner"]["instances"].as_array().unwrap().is_empty(), "{name}: the finding names its instance: {}", f["owner"]);
        assert!(f["evidence"].as_str().is_some_and(|e| Path::new(e).exists()), "{name}: overlay");
        assert!(f["reproduce"].as_str().unwrap().contains("reference compare"), "{name}");
        // The side outline is blind to all but the trunk (which it cannot see either: its height is unchanged).
        assert!(side_change < 0.002, "{name}: the side view's outer profile moved by {side_change}");
        let also = if view == "side" { String::new() } else { format!(", {view} {view_change:.4}") };
        eprintln!("evidence: {name}: legacy outer profile change side {side_change:.4}{also}; {} {} in {view}: {}; owner {}; suggest {}",
            code, region, f["detail"].as_str().unwrap(), f["owner"]["instances"], f["suggest"].as_array().map(|v| v.iter().map(|x| x["path"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(", ")).unwrap_or_default());
    }
}

#[test]
fn a_marked_occlusion_is_ignored_and_an_unmarked_one_is_reported() {
    let tmp = scratch("v6-occlusion");
    // A post in front of the rump: an opaque bar across the side reference.
    let bar = [30.0, 40.0, 70.0, 260.0];
    let r = references(&tmp, |sources, refs| {
        let side = refs.join("side.png");
        let bytes = std::fs::read(&side).unwrap();
        let (w, h, mut rgba) = gb_render::Image::load_png(&bytes).unwrap();
        for y in bar[1] as usize..(bar[3] as usize).min(h) { for x in bar[0] as usize..(bar[2] as usize).min(w) { rgba[4 * (y * w + x)..4 * (y * w + x) + 4].copy_from_slice(&[60, 40, 20, 255]); } }
        write_png(&refs.join("side_post.png"), w, h, &rgba);
        let mut marked = sources[0].clone();
        marked["id"] = json!("side_post");
        marked["image"] = json!("side_post.png");
        marked["regions"] = Value::Null;
        marked["holdout"] = json!(false);
        marked["ignore"] = json!([{"rect": bar, "note": "a post in front of the rump"}]);
        marked.as_object_mut().unwrap().remove("regions");
        let mut unmarked = marked.clone();
        unmarked["id"] = json!("side_post_unmarked");
        unmarked["ignore"] = json!([]);
        unmarked["checks"] = json!([]);
        sources.push(marked);
        sources.push(unmarked);
    });
    let c = compare(&r, &fixture(), "base", None);
    let (m, u) = (source(&c, "side_post"), source(&c, "side_post_unmarked"));
    assert!(m["metrics"]["iou"].as_f64().unwrap() > 0.995, "{}", m["metrics"]);
    assert!(m["metrics"]["coverage"].as_f64().unwrap() < 1.0 && m["metrics"]["ignoredPx"].as_u64().unwrap() > 0);
    assert!(findings(&c, "reference.shape", "side_post").is_empty(), "{:#?}", findings(&c, "reference.shape", "side_post"));
    let un = findings(&c, "reference.shape", "side_post_unmarked");
    assert!(!un.is_empty() && u["metrics"]["iou"].as_f64().unwrap() < m["metrics"]["iou"].as_f64().unwrap());
    assert_eq!(required_targets_met(&c), true);
    eprintln!("evidence: a post across the side reference ({}x{} px): marked as ignored, IoU {} with coverage {} and no shape finding; unmarked, IoU {} and {}",
        bar[2] - bar[0], bar[3] - bar[1], m["metrics"]["iou"], m["metrics"]["coverage"], u["metrics"]["iou"], un[0]["detail"]);
}

#[test]
fn a_wrong_camera_and_a_missing_image_are_unevaluated_not_scored() {
    let tmp = scratch("v6-camera");
    let r = references(&tmp, |sources, _| {
        // The front image, said to be a side view, with its landmarks as marked on the front.
        let mut wrong = sources[1].clone();
        wrong["id"] = json!("side_wrong");
        wrong["camera"]["view"] = json!("side");
        wrong["holdout"] = json!(false);
        wrong.as_object_mut().unwrap().remove("calibration");
        wrong.as_object_mut().unwrap().remove("regions");
        wrong["checks"] = json!([{"name": "wrong silhouette", "metric": "iou", "min": 0.94}]);
        let mut gone = sources[0].clone();
        gone["id"] = json!("side_missing");
        gone["image"] = json!("not_drawn_yet.png");
        gone.as_object_mut().unwrap().remove("regions");
        gone["checks"] = json!([]);
        sources.push(wrong);
        sources.push(gone);
    });
    let lock = read_json(&r.lock);
    assert_eq!(lock["sources"]["side_wrong"]["status"], "unevaluated");
    assert_eq!(lock["sources"]["side_wrong"]["code"], "reference.calibration");
    assert_eq!(lock["sources"]["side_missing"]["code"], "reference.noImage");
    let c = compare(&r, &fixture(), "base", None);
    let w = source(&c, "side_wrong");
    assert_eq!(w["status"], "unevaluated");
    assert!(w.get("metrics").is_none(), "no score for an uncalibrated view: {w}");
    assert_eq!(w["checks"][0]["status"], "unevaluated");
    assert_eq!(source(&c, "side_missing")["status"], "unevaluated");
    let cal = findings(&c, "reference.calibration", "side_wrong");
    assert_eq!(cal.len(), 1, "{:#?}", c["findings"]);
    assert_eq!(cal[0]["severity"], "error");
    // A required check that cannot be evaluated does not pass.
    assert_eq!(required_targets_met(&c), false);
    assert!(c["checks"]["unevaluated"].as_array().unwrap().iter().any(|x| x["name"] == "wrong silhouette" && x["required"] == true));
    // A text-only manifest: every image comparison unevaluated, the design kept.
    let text = tmp.join("text.json");
    write_json(&text, &json!({"format": "globberator.references", "version": 1, "brief": "text only",
        "design": {"proportions": {"body_depth": {"target": 0.3, "tolerance": 0.05}}, "assumptions": ["no drawing yet"]},
        "sources": [{"id": "side", "role": "design", "provenance": "brief", "confidence": "design", "camera": {"view": "side"}}]}));
    let tl = tmp.join("text.lock.json");
    cli(&["reference", "lock", &s(&text), "--recipe", &s(&r.dir.join("base.json")), "--out", &s(&tl)]).unwrap();
    let tc = cli(&["reference", "compare", &s(&r.dir.join("base.json")), "--lock", &s(&tl), "--out", &s(&tmp.join("cmp_text"))]).unwrap();
    assert_eq!(source(&tc, "side")["status"], "unevaluated");
    assert_eq!(tc["assumptions"][0], "no drawing yet");
    eprintln!("evidence: the front image declared as a side view: anchor residual {} px against {} allowed, reference.calibration ({}), view and its required target unevaluated; a missing image: {}; a text-only manifest: {} with proportions {}",
        lock["sources"]["side_wrong"]["residualPx"].as_f64().map(|x| format!("{x:.1}")).unwrap_or_else(|| lock["sources"]["side_wrong"]["reason"].to_string()),
        lock["sources"]["side_wrong"]["allowedPx"], cal[0]["severity"], source(&c, "side_missing")["reason"], source(&tc, "side")["reason"], tc["design"]["proportions"]);
}

#[test]
fn a_held_out_view_catches_a_change_that_only_fits_the_fitted_view() {
    let tmp = scratch("v6-holdout");
    // A looser front check, so both iterations pass it and only the comparison
    // with the first shows what the second gave up.
    let r = references(&tmp, |sources, _| sources[1]["checks"][0]["min"] = json!(0.8));
    // Iteration 1: the arm too short. Iteration 2: the arm's length fixed
    // from the side, but it now stands far out from the body, which only
    // the front shows.
    let first = compare(&r, &variant("arm"), "first", None);
    let mut second = fixture();
    second["limbs"][0]["segments"][0] = json!([0.14, 0, 0]);
    let c = compare(&r, &second, "second", Some(&r.dir.join("cmp_first/comparison.json")));
    let side = c["against"]["sources"].as_array().unwrap().iter().find(|x| x["source"] == "side").unwrap();
    let front = c["against"]["sources"].as_array().unwrap().iter().find(|x| x["source"] == "front").unwrap();
    assert_eq!(side["verdict"], "improved", "{side}");
    assert_eq!(front["verdict"], "regressed", "{front}");
    let held = findings(&c, "reference.heldOutRegression", "front");
    assert_eq!(held.len(), 1, "{:#?}", c["findings"]);
    assert!(held[0]["detail"].as_str().unwrap().contains("fits one angle"));
    let _ = first;
    // Kept: the second passes what is asked of it, and says what became worse.
    let live = r.dir.join("live.json");
    let a = keep(&live, &variant("arm"), &["--references", &s(&r.lock)]);
    assert_eq!((&a["finished"], a["reference"]["views"].as_array().unwrap().len()), (&json!(true), 3), "{a}");
    let b = keep(&live, &second, &["--references",&s(&r.lock)]);
    assert!(b["artifactReady"] == true && b["finished"] == true && b.get("check").is_none(), "{b}");
    let worse = b["reference"]["worse"].as_array().unwrap().iter().find(|w| w["view"] == "front").unwrap_or_else(|| panic!("{b}"));
    assert!(worse["heldOut"] == true && worse["detail"].as_str().unwrap().contains("fits one angle"), "{worse}");
    assert!(std::fs::metadata(worse["overlay"].as_str().unwrap()).unwrap().len() > 1000, "{worse}");
}

#[test]
fn a_clean_glb_with_the_wrong_silhouette_fails_its_declared_design_check() {
    let tmp = scratch("v6-glb");
    let r = references(&tmp, |_, _| {});
    let compare_export = |name: &str, recipe: &Value| {
        let p=r.dir.join(format!("{name}.json"));
        let kept=keep(&p,recipe,&["--references",&s(&r.lock)]);
        assert_eq!(kept["artifactReady"],true,"{kept}");
        let glb=kept["files"]["glb"].as_str().unwrap();
        assert_eq!(cli(&["validate","--glb",glb]).unwrap()["valid"],true);
        read_json(Path::new(kept["files"]["comparison"].as_str().unwrap()))
    };
    let good=compare_export("good",&fixture());
    let bad=compare_export("bad",&variant("trunk"));
    assert_eq!(required_targets_met(&good), true,"{}",good["checks"]);
    assert_eq!(required_targets_met(&bad), false,"{}",bad["checks"]);
    let failed=&bad["checks"]["failed"];
    assert!(failed.as_array().unwrap().iter().any(|f|f["name"]=="front silhouette"),"{failed}");
    eprintln!("Both exports are structurally valid; explicitly declared front silhouette differs: {failed}");
}

#[test]
fn a_proposal_searches_the_suggested_controls_and_reports_every_view() {
    let tmp = scratch("v6-propose");
    let r = references(&tmp, |_, _| {});
    let short = r.dir.join("short.json");
    write_json(&short, &variant("arm"));
    let p = cli(&["reference", "propose", &s(&short), "--lock", &s(&r.lock), "--out", &s(&tmp.join("proposal")), "--rounds", "2"]).unwrap();
    let changes = p["changes"].as_array().unwrap();
    assert!(changes.iter().any(|c| c["path"].as_str().unwrap().starts_with("/limbs/0/")), "{p:#}");
    let side = p["against"]["sources"].as_array().unwrap().iter().find(|x| x["source"] == "side").unwrap();
    assert_eq!(side["verdict"], "improved", "{side}");
    for x in p["against"]["sources"].as_array().unwrap() {
        assert!(x["gains"].is_array() && x["regressions"].is_array() && x["unchanged"].is_array(), "{x}");
    }
    eprintln!("evidence: propose on the short arm: {} evaluations over the suggested controls change {}; side {} (arm_L {}); every view reports gains, regressions and unchanged: {}",
        p["evaluations"], changes.iter().map(|c| format!("{} {} -> {}", c["path"].as_str().unwrap(), c["from"], c["to"])).collect::<Vec<_>>().join(", "),
        side["verdict"], side["regions"]["gains"],
        p["against"]["sources"].as_array().unwrap().iter().map(|x| format!("{} {}", x["source"].as_str().unwrap(), x["verdict"].as_str().unwrap_or("?"))).collect::<Vec<_>>().join(", "));
}

fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(rgba).unwrap();
}

#[test]
fn views_that_disagree_on_a_shared_axis_are_a_contradiction() {
    let tmp = scratch("v6-contradiction");
    let r = references(&tmp, |sources, refs| {
        // A second front view drawn from a broader trunk: it and the top view
        // both see the width, and disagree.
        let broad = refs.join("broad.json");
        write_json(&broad, &variant("trunk"));
        let mut src = cli(&["reference", "render", &s(&broad), "--view", "front", "--scale", &SCALE.to_string(), "--out", &s(refs), "--id", "front_broad"]).unwrap();
        src.as_object_mut().unwrap().remove("regions");
        src["role"] = json!("generated");
        sources.push(src);
    });
    let c = compare(&r, &fixture(), "base", None);
    let found: Vec<&Value> = c["findings"].as_array().unwrap().iter().filter(|f| f["code"] == "reference.contradiction").collect();
    assert!(found.iter().any(|f| (f["source"] == "front_broad" || f["other"] == "front_broad") && f["detail"].as_str().unwrap().contains("x extent")), "{found:#?}");
    assert!(!found.iter().any(|f| f["source"] != "front_broad" && f["other"] != "front_broad"), "only the broad view disagrees: {found:#?}");
    let unverified = findings(&c, "reference.unverifiedCalibration", "front_broad");
    assert_eq!(unverified.len(), 1, "an explicit calibration without anchors is reported");
    eprintln!("evidence: contradictions: {}", found.iter().map(|f| f["detail"].as_str().unwrap()).collect::<Vec<_>>().join("; "));
}

// ---------------------------------------------------------------- review of d50821b

/// The side view without its explicit calibration: fitted on its anchors.
fn fitted_side(sources: &mut [Value]) { sources[0].as_object_mut().unwrap().remove("calibration"); }

#[test]
fn comparisons_from_two_calibrations_of_the_same_references_are_not_compared() {
    let tmp = scratch("v6-lockid");
    let r = references(&tmp, |sources, _| fitted_side(sources));
    // The same manifest and images, locked on a longer trunk: the anchors are
    // spaced differently, so the fitted scale and origin differ.
    let long = tmp.join("long.json");
    let mut l = fixture();
    l["spine"][0]["z"] = json!(-0.6);
    l["spine"][1]["z"] = json!(0.6);
    write_json(&long, &l);
    let lock2 = tmp.join("lock2.json");
    cli(&["reference", "lock", &s(&r.manifest), "--recipe", &s(&long), "--out", &s(&lock2)]).unwrap();
    let (a, b) = (read_json(&r.lock), read_json(&lock2));
    assert_eq!(a["manifestSha256"], b["manifestSha256"], "the same references");
    assert_ne!(a["sources"]["side"]["transform"], b["sources"]["side"]["transform"], "a different fit");
    assert_ne!(a["lockId"], b["lockId"]);
    assert_eq!(a["lockId"].as_str().unwrap(), reference::lock_id(&a), "the identity survives writing the lock");
    let first = compare(&r, &fixture(), "first", None);
    assert_eq!(first["lockId"], a["lockId"]);
    let second = r.dir.join("second.json");
    write_json(&second, &fixture());
    let err = cli(&["reference", "compare", &s(&second), "--lock", &s(&lock2), "--out", &s(&tmp.join("cmp_cross")),
        "--against", &s(&r.dir.join("cmp_first/comparison.json"))]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("reference.otherCalibration","/lockId"));
    assert_eq!(d.received,Some(a["lockId"].clone()));assert_eq!(d.allowed["const"],b["lockId"]);
    assert!(!tmp.join("cmp_cross").exists());
    let msg=format!("{err:#}");
    // The same lock is still comparable with itself.
    compare(&r, &fixture(), "again", Some(&r.dir.join("cmp_first/comparison.json")));
    // An edited lock is refused.
    let mut edited = a.clone();
    edited["sources"]["side"]["transform"]["scale"] = json!(390.0);
    let ep = tmp.join("edited.json");
    write_json(&ep, &edited);
    let err = cli(&["reference", "compare", &s(&second), "--lock", &s(&ep), "--out", &s(&tmp.join("cmp_edited"))]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("reference.changedLock","/lockId"));assert_eq!(d.received,Some(a["lockId"].clone()));
    assert_eq!(d.allowed["const"],reference::lock_id(&edited));
    assert!(!tmp.join("cmp_edited").exists());
    eprintln!("evidence: one manifest ({}) locked on two trunks: side scale {} and {}, lock ids {} and {}; --against across them is refused: {}",
        &a["manifestSha256"].as_str().unwrap()[..12], a["sources"]["side"]["transform"]["scale"], b["sources"]["side"]["transform"]["scale"],
        &a["lockId"].as_str().unwrap()[..12], &b["lockId"].as_str().unwrap()[..12], msg.lines().next().unwrap_or(""));
}

#[test]
fn a_proposal_fits_and_suggests_from_the_fitted_views_only() {
    let tmp = scratch("v6-propose-views");
    let r = references(&tmp, |_, _| {});
    let short = r.dir.join("short.json");
    write_json(&short, &variant("arm"));
    // An explicit spec that fits the held-out view is refused.
    let spec = tmp.join("spec.json");
    write_json(&spec, &json!({"variables": [{"path": "/limbs/0/segments/1/1", "min": -0.09, "max": -0.04}], "rounds": 1,
        "objectives": [{"metric": "reference", "name": "lock.json#front"}]}));
    let err = cli(&["reference", "propose", &s(&short), "--lock", &s(&r.lock), "--out", &s(&tmp.join("p_front")), "--spec", &s(&spec)]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("reference.objectiveView","/objectives/0/name"));assert_eq!(d.received,Some(json!("lock.json#front")));
    assert_eq!(d.allowed["enum"],json!(["lock.json#side","lock.json#top"]));assert!(!tmp.join("p_front").exists());
    // Another lock file is refused too.
    write_json(&spec, &json!({"variables": [{"path": "/limbs/0/segments/1/1", "min": -0.09, "max": -0.04}], "rounds": 1,
        "objectives": [{"metric": "reference", "name": "../lock.json#side"}]}));
    assert!(cli(&["reference", "propose", &s(&short), "--lock", &s(&r.lock), "--out", &s(&tmp.join("p_other")), "--spec", &s(&spec)]).is_err());
    // A spec without reference objectives gets the fitted views, and says so.
    write_json(&spec, &json!({"variables": [{"path": "/limbs/0/segments/1/1", "min": -0.09, "max": -0.04}], "rounds": 1, "objectives": []}));
    let p = cli(&["reference", "propose", &s(&short), "--lock", &s(&r.lock), "--out", &s(&tmp.join("p_spec")), "--spec", &s(&spec)]).unwrap();
    assert_eq!(p["objectiveViews"], json!(["side", "top"]), "{p:#}");
    // The automatic search: its variables come from fitted-view findings.
    let p = cli(&["reference", "propose", &s(&short), "--lock", &s(&r.lock), "--out", &s(&tmp.join("p_auto")), "--rounds", "1"]).unwrap();
    assert_eq!(p["objectiveViews"], json!(["side", "top"]));
    let before = read_json(Path::new(p["before"].as_str().unwrap()));
    let fitted_paths: Vec<&Value> = before["findings"].as_array().unwrap().iter().filter(|f| f["source"] != "front")
        .flat_map(|f| f["suggest"].as_array().into_iter().flatten().map(|x| &x["path"])).collect();
    let search = read_json(&tmp.join("p_auto/search.json"));
    for v in search["variables"].as_array().unwrap() { assert!(fitted_paths.contains(&&v["path"]), "{} comes from a held-out finding", v["path"]); }
    // The optimizer refuses a held-out reference objective on its own too.
    let study = tmp.join("study");
    std::fs::create_dir_all(&study).unwrap();
    std::fs::copy(&r.lock, study.join("lock.json")).unwrap();
    write_json(&study.join("spec.json"), &json!({"variables": [{"path": "/limbs/0/segments/1/1", "min": -0.09, "max": -0.04}], "rounds": 1,
        "objectives": [{"metric": "reference", "name": "lock.json#front"}]}));
    let err = cli(&["optimize", &s(&short), "--spec", &s(&study.join("spec.json")), "--out", &s(&study.join("out"))]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("optimize.heldOutReference","/sources/front/holdout"));
    assert_eq!(d.received,Some(json!(true)));assert_eq!(d.allowed["const"],false);
    eprintln!("evidence: propose with a spec fitting front (held out) is refused; a spec without reference objectives fits {}; the automatic search fits {} with {} variables, all from fitted-view findings; optimize refuses a held-out reference objective",
        p["objectiveViews"], p["objectiveViews"], search["variables"].as_array().unwrap().len());
}

/// Write the recipe and synchronously keep the immutable export.
fn keep(live: &Path, recipe: &Value, more: &[&str]) -> Value {
    write_json(live, recipe);
    let (live, home) = (s(live), s(live.parent().unwrap()));
    cli(&[&["keep", &live, "--no-anim", "--lods", "20000", "--texture", "64", "--project", &home], more].concat()).unwrap()
}

#[test]
fn reference_lock_is_remembered_but_only_compared_when_requested() {
    let tmp=scratch("v6-kept");let r=references(&tmp,|_,_|{});let live=r.dir.join("live.json");
    let first=keep(&live,&variant("arm"),&[]);
    assert!(first["reference"].is_null() && first["finished"]==true);
    let a=keep(&live,&variant("arm"),&["--references",&s(&r.manifest)]);
    assert_ne!(a["id"],first["id"]);
    let cmp=read_json(Path::new(a["files"]["comparison"].as_str().unwrap()));
    assert_eq!(required_targets_met(&cmp), true);
    assert!(a["reference"]["against"].is_null(),"no earlier measured reference");
    let b=keep(&live,&fixture(),&[]);
    assert!(b["references"].is_string() && b["reference"].is_null());
    assert_eq!(b["referenceStatus"],"not compared");
    let glb=Path::new(b["files"]["glb"].as_str().unwrap());
    let bytes=std::fs::read(glb).unwrap();let time=std::fs::metadata(glb).unwrap().modified().unwrap();
    let compared=keep(&live,&fixture(),&["--references",b["references"].as_str().unwrap()]);
    assert_eq!(compared["id"],b["id"]);assert_eq!(compared["reference"]["lockId"],a["reference"]["lockId"]);
    assert_eq!((std::fs::read(glb).unwrap(),std::fs::metadata(glb).unwrap().modified().unwrap()),(bytes,time));
    let d=keep(&live,&variant("trunk"),&["--references",a["references"].as_str().unwrap()]);
    let cmp=read_json(Path::new(d["files"]["comparison"].as_str().unwrap()));
    assert!(cmp["checks"]["failed"].to_string().contains("front silhouette"));
    assert!(!required_targets_met(&cmp) && d["finished"]==true && d["artifactReady"]==true && d.get("check").is_none(),"{d}");
    cli(&["kept",&s(&live),"--deliver",&s(&tmp.join("failed-delivery")),"--no-video"]).unwrap();
    let e=keep(&live,&variant("trunk"),&["--references","none"]);
    assert!(e["reference"].is_null() && e["finished"]==true);
}

#[test]
fn the_next_version_is_held_to_what_was_chosen_last() {
    let tmp=scratch("v6-chosen");let r=references(&tmp,|_,_|{});let live=r.dir.join("live.json");
    let held=|v:&Value|v["references"].is_string();
    keep(&live,&variant("arm"),&[]);
    let with=keep(&live,&variant("arm"),&["--references",&s(&r.lock)]);
    let without=keep(&live,&variant("arm"),&["--references","none"]);
    assert!(held(&with)&&!held(&without));
    assert_eq!(keep(&live,&variant("arm"),&[])["id"],without["id"]);
    assert!(!held(&keep(&live,&fixture(),&[])));
    let again=keep(&live,&variant("arm"),&["--references",&s(&r.lock)]);
    let next=keep(&live,&fixture(),&[]);
    assert!(held(&again)&&held(&next)&&next["reference"].is_null());
    let to=tmp.join("out");
    cli(&["kept",&s(&live),"--deliver",&s(&to),"--no-video"]).unwrap();
    assert_eq!(std::fs::read(to.join("reference.lock.json")).unwrap(),std::fs::read(next["references"].as_str().unwrap()).unwrap());
    let folder=Path::new(next["folder"].as_str().unwrap());
    let shift=|f:&Path|{let mut l=read_json(f);l["sources"]["side"]["transform"]["scale"]=json!(123.0);write_json(f,&l);};
    shift(&folder.join("reference.lock.json"));
    let now=cli(&["kept",&s(&live),"--id",next["id"].as_str().unwrap()]).unwrap();
    assert_eq!((&now["artifactStatus"],&now["finished"]),(&json!("damaged"),&json!(false)));
    write_json(&live,&variant("eye"));
    let args=|more:&[&str]|gb_tools::cmd::Args::parse(&[&["--no-anim"],more].concat().iter().map(|a|a.to_string()).collect::<Vec<_>>());
    let error=gb_tools::keep::fix(&live,&args(&[])).unwrap_err();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("keep.referencesChanged","/referencesSha256"));assert_ne!(d.received,Some(d.allowed["const"].clone()));
    let (dir,new)=gb_tools::keep::fix(&live,&args(&["--references",&s(&r.lock)])).unwrap();
    assert!(new);shift(&dir.join("reference.lock.json"));
    let corrupt=gb_tools::keep::state(&dir).unwrap();
    assert_eq!(corrupt["finished"],false);
    assert!(!dir.join("artifact.json").exists(),"a corrupted frozen lock must not have an artifact");
    let retry=cli(&["keep",&s(&live),"--no-anim","--references",&s(&r.lock)]);
    if let Ok(new)=retry {assert_ne!(Path::new(new["folder"].as_str().unwrap()),dir,"the damaged frozen version must not be reused");}
    assert!(!dir.join("artifact.json").exists());
}

#[test]
fn ignored_areas_count_neither_in_calibration_nor_in_contours() {
    let tmp = scratch("v6-ignore");
    let r = references(&tmp, |sources, refs| {
        let side = &sources[0];
        let at = |n: &str| [side["landmarks"][n]["at"][0].as_f64().unwrap(), side["landmarks"][n]["at"][1].as_f64().unwrap()];
        // A rectangle across one leg of the arch in the side view (its legs
        // stand 0.12 either side of its centre).
        let arch = at("arch");
        let leg = arch[0] - 0.12 * SCALE;
        let rect = [leg - 18.0, arch[1] - 60.0, leg + 18.0, arch[1] + 45.0];
        let decoy = [0.5 * (rect[0] + rect[2]), 0.5 * (rect[1] + rect[3])];
        // Anchor-fitted copies of the side view with a third anchor placed in
        // the rectangle, far from where its model point projects.
        let mut base = sources[0].clone();
        base.as_object_mut().unwrap().remove("calibration");
        base.as_object_mut().unwrap().remove("regions");
        base["holdout"] = json!(false);
        base["checks"] = json!([]);
        base["landmarks"] = json!({"pelvis": {"at": at("pelvis"), "model": {"bone": "pelvis"}, "anchor": true},
            "chest": {"at": at("chest"), "model": {"bone": "chest"}, "anchor": true}});
        let mut clean = base.clone();
        clean["id"] = json!("two_anchors");
        let mut marked = base.clone();
        marked["id"] = json!("decoy_marked");
        marked["landmarks"]["decoy"] = json!({"at": decoy, "model": {"region": "eye_L"}, "anchor": true});
        marked["ignore"] = json!([{"rect": rect}]);
        let mut unmarked = marked.clone();
        unmarked["id"] = json!("decoy_unmarked");
        unmarked["ignore"] = json!([]);
        // A side reference drawn without the arch, twice: the second painted
        // inside a rectangle over the arch. The model keeps its arch, so its
        // outline there looks for the nearest reference outline; nothing
        // painted in the ignored rectangle may become that target.
        let mut no_arch = fixture();
        no_arch["parts"].as_array_mut().unwrap().remove(1);
        let na = refs.join("no_arch.json");
        write_json(&na, &no_arch);
        let mut plain = cli(&["reference", "render", &s(&na), "--view", "side", "--scale", &SCALE.to_string(), "--out", &s(&refs.join("na")), "--id", "occluded_plain", "--pad", "120"]).unwrap();
        plain["image"] = json!(format!("na/{}", plain["image"].as_str().unwrap()));
        plain.as_object_mut().unwrap().remove("regions");
        plain["approved"] = json!(true);
        let origin = [plain["calibration"]["origin"][0].as_f64().unwrap(), plain["calibration"]["origin"][1].as_f64().unwrap()];
        let fx = asset(&fixture());
        let arch_px = reference::project_pixel("side", false, SCALE, origin,
            Subject::from_asset(&fx, "fixture").model_point(&ModelRef { bone: None, region: Some("arch".into()), point: None }).unwrap()).unwrap();
        let box_ = [arch_px[0] - 40.0, arch_px[1] - 70.0, arch_px[0] + 5.0, arch_px[1] + 30.0];
        plain["ignore"] = json!([{"rect": box_}]);
        let (w, h, mut rgba) = gb_render::Image::load_png(&std::fs::read(refs.join(plain["image"].as_str().unwrap())).unwrap()).unwrap();
        for y in 0..h { for x in 0..w {
            let c = [x as f64 + 0.5, y as f64 + 0.5];
            if c[0] >= box_[0] && c[0] <= box_[2] && c[1] >= box_[1] && c[1] <= box_[3] && (x / 7 + y / 5) % 2 == 0 {
                rgba[4 * (y * w + x)..4 * (y * w + x) + 4].copy_from_slice(&[40, 40, 40, 255]);
            }
        } }
        write_png(&refs.join("na/side_painted.png"), w, h, &rgba);
        let mut painted = plain.clone();
        painted["id"] = json!("occluded_painted");
        painted["image"] = json!("na/side_painted.png");
        let mut all = sources[0].clone();
        all["id"] = json!("all_ignored");
        all.as_object_mut().unwrap().remove("regions");
        all["holdout"] = json!(false);
        all["checks"] = json!([{"name": "contour", "metric": "contourP95", "max": 0.05}]);
        all["ignore"] = json!([{"rect": [-1.0, -1.0, 1e5, 1e5]}]);
        sources.extend([clean, marked, unmarked, plain, painted, all]);
    });
    let lock = read_json(&r.lock);
    let ls = &lock["sources"];
    assert_eq!(ls["decoy_marked"]["status"], "calibrated", "{}", ls["decoy_marked"]);
    assert_eq!(ls["decoy_marked"]["transform"], ls["two_anchors"]["transform"], "the ignored anchor does not move the fit");
    assert_eq!(ls["decoy_marked"]["ignoredAnchors"], json!(["decoy"]));
    assert!(lock["findings"].as_array().unwrap().iter().any(|f| f["code"] == "reference.anchorIgnored" && f["source"] == "decoy_marked"));
    assert!(ls["decoy_unmarked"]["status"] == "unevaluated" || ls["decoy_unmarked"]["transform"] != ls["two_anchors"]["transform"],
        "control: the same anchor unmarked does change the calibration: {}", ls["decoy_unmarked"]);
    // The painted image changes only ignored pixels, so every measure is identical.
    let c = compare(&r, &fixture(), "with_arch", None);
    let (p, q) = (source(&c, "occluded_plain"), source(&c, "occluded_painted"));
    assert!(p["metrics"]["contour"]["p95Px"].as_f64().unwrap() > 1.0, "the model does differ: {}", p["metrics"]["contour"]);
    assert!(p["metrics"]["ignoredPx"].as_u64().unwrap() > 1000, "the rectangle is on the image: {}", p["metrics"]);
    for k in ["iou", "contour", "missingPx", "excessPx", "referencePx", "modelPx"] {
        assert_eq!(p["metrics"][k], q["metrics"][k], "{k}: an edit inside the ignored area changed the result");
    }
    // An outline wholly ignored is unavailable, not zero, and so is its check.
    let all = source(&c, "all_ignored");
    assert_eq!(all["metrics"]["contour"]["status"], "unavailable", "{}", all["metrics"]["contour"]);
    assert_eq!(all["checks"][0]["status"], "unevaluated");
    eprintln!("evidence: an anchor displaced into an ignore area leaves the side fit unchanged (scale {} as with two anchors, status {}); unmarked it gives {} (residual {} px); painting inside the ignored area leaves IoU {} and contour p95 {} px unchanged",
        ls["decoy_marked"]["transform"]["scale"], ls["decoy_marked"]["status"], ls["decoy_unmarked"]["status"], ls["decoy_unmarked"]["residualPx"],
        p["metrics"]["iou"], p["metrics"]["contour"]["p95Px"]);
}

#[test]
fn check_availability_follows_source_authority_and_text_proportions_reach_delivery() {
    let tmp = scratch("v6-authority");
    let r = references(&tmp, |sources, _| {
        // A generated view whose image is missing, with a check marked required.
        let mut gone = sources[2].clone();
        gone["id"] = json!("top_missing");
        gone["image"] = json!("never_drawn.png");
        gone.as_object_mut().unwrap().remove("regions");
        gone["checks"] = json!([{"name": "generated top", "metric": "iou", "min": 0.9, "required": true}]);
        sources.push(gone);
    });
    let c = compare(&r, &fixture(), "base", None);
    let row = &source(&c, "top_missing")["checks"][0];
    assert_eq!(row["status"], "unevaluated");
    assert_eq!(row["required"], false, "only an approved design source can require a check: {row}");
    assert_eq!(required_targets_met(&c), true, "a missing generated image does not block: {}", c["checks"]);

    // Text-only required proportions, through candidate and delivery.
    let base = r.dir.join("base.json");
    let a = asset(&fixture());
    let measured = gb_tools::diag::proportions(&a);
    let (name, ratio) = measured["ratios"].as_object().unwrap().iter().find_map(|(k, v)| v["ratio"].as_f64().map(|x| (k.clone(), x))).expect("a measured proportion");
    let gate = |target: f64, tag: &str| {
        let text = tmp.join(format!("text_{tag}.json"));
        write_json(&text, &json!({"format": "globberator.references", "version": 1, "brief": "text only",
            "design": {"proportions": {name.clone(): {"target": target, "tolerance": 0.02, "required": true}}},
            "sources": [{"id": "side", "role": "design", "provenance": "brief", "confidence": "design", "camera": {"view": "side"}}]}));
        let lock = tmp.join(format!("text_{tag}.lock.json"));
        cli(&["reference", "lock", &s(&text), "--recipe", &s(&base), "--out", &s(&lock)]).unwrap();
        let cmp = cli(&["reference", "compare", &s(&base), "--lock", &s(&lock), "--out", &s(&tmp.join(format!("cmp_text_{tag}")))]).unwrap();
        let live=tmp.join(format!("text_live_{tag}.json"));
        let delivered=keep(&live,&fixture(),&["--references",&s(&lock)]);
        assert_eq!(delivered["artifactReady"],true,"{delivered}");
        let measured=read_json(Path::new(delivered["files"]["comparison"].as_str().unwrap()));
        (required_targets_met(&cmp), measured)
    };
    let (cand_ok, gate_ok) = gate(ratio, "pass");
    let (cand_bad, gate_bad) = gate(ratio + 0.5, "fail");
    assert_eq!(cand_ok, true);
    assert_eq!(required_targets_met(&gate_ok), true, "declared text proportion holds on delivered build: {gate_ok}");
    assert_eq!(cand_bad, false);
    assert_eq!(required_targets_met(&gate_bad), false, "{gate_bad}");
    assert!(gate_bad["checks"]["failed"].as_array().unwrap().iter().any(|f| f["name"] == name.as_str() && f["required"] == true), "{gate_bad}");
    let delivered=gate_ok;
    assert_eq!(delivered["design"]["measuredOn"], "the saved build, before export scaling", "{}", delivered["design"]);
    assert_eq!(delivered["design"]["proportions"][0]["actual"].as_f64().unwrap(), (ratio * 1e6).round() / 1e6);
    eprintln!("evidence: a missing generated image with a check marked required is unevaluated and advisory; a required text proportion {name} = {ratio:.4} matches the declared target on delivery, not at target {:.4}",
        ratio + 0.5);
}

// ---------------------------------------------------------------- review of 22bf030: delivery units

/// The GLB with its scene's `globberator.metersPerUnit` removed.
fn strip_units(src: &Path, dst: &Path) {
    let b = std::fs::read(src).unwrap();
    let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
    let jlen = u32_at(12);
    let mut j: Value = serde_json::from_slice(&b[20..20 + jlen]).unwrap();
    j["scenes"][0]["extras"]["globberator"].as_object_mut().unwrap().remove("metersPerUnit");
    let mut js = serde_json::to_vec(&j).unwrap();
    while !js.len().is_multiple_of(4) { js.push(b' '); }
    let rest = &b[20 + jlen..];
    let mut out = vec![];
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&((12 + 8 + js.len() + rest.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(rest);
    std::fs::write(dst, out).unwrap();
}

#[test]
fn an_export_in_metres_is_compared_in_recipe_units_and_unknown_units_are_not_scored() {
    let tmp = scratch("v6-units");
    // The fixture at two metres per recipe unit: references drawn and
    // locked at 400 px per recipe unit, the export twice as large in metres.
    let mut big = fixture();
    big["scale"] = json!({"metersPerUnit": 2.0});
    let r = references(&tmp, |_, _| {});
    let lock = read_json(&r.lock);
    assert_eq!(lock["units"]["space"], "recipe");
    let p = r.dir.join("big.json");
    write_json(&p, &big);
    let built=cli(&["build",&s(&p),"--out",&s(&tmp.join("build_big")),"--no-anim"]).unwrap();
    common::assert_published_integrity(&built);
    let glb=PathBuf::from(built["glb"].as_str().unwrap());
    let cmp = cli(&["reference", "compare", "--glb", &s(&glb), "--lock", &s(&r.lock), "--out", &s(&tmp.join("cmp_big"))]).unwrap();
    assert_eq!(cmp["units"]["metersPerUnit"], 2.0, "{}", cmp["units"]);
    assert_eq!(required_targets_met(&cmp), true,"{}",cmp["checks"]);
    for id in ["side", "front", "top"] {
        let v = source(&cmp, id);
        assert!(v["metrics"]["iou"].as_f64().unwrap() > 0.97, "{id}: the export at 2 m per unit projects like the recipe: {}", v["metrics"]);
    }
    let side_iou = source(&cmp, "side")["metrics"]["iou"].clone();
    // Without its scale provenance the same export is not scored.
    let bare = tmp.join("bare.glb");
    strip_units(&glb, &bare);
    let un = cli(&["reference", "compare", "--glb", &s(&bare), "--lock", &s(&r.lock), "--out", &s(&tmp.join("cmp_bare"))]).unwrap();
    assert_eq!(un["units"]["space"], "unknown");
    for id in ["side", "front", "top"] { assert_eq!(source(&un, id)["status"], "unevaluated", "{id}"); }
    assert_eq!(required_targets_met(&un), false, "required checks cannot be scored: {}", un["checks"]);
    assert!(un["findings"].as_array().unwrap().iter().any(|f| f["code"] == "reference.units" && f["severity"] == "error"));
    assert!(cli(&["reference", "lock", &s(&r.manifest), "--glb", &s(&bare), "--out", &s(&tmp.join("bare.lock.json"))]).is_err(), "nothing locks on unknown units");

    // Kept, the checked file passes the same way.
    let kept = keep(&tmp.join("live.json"), &big, &["--references", &s(&r.manifest)]);
    assert_eq!(kept["finished"],true,"{kept}");
    let report = read_json(Path::new(kept["files"]["comparison"].as_str().unwrap()));
    assert_eq!(required_targets_met(&report), true,"{}",report["checks"]);
    assert_eq!(report["units"]["metersPerUnit"], 2.0);
    assert!(side_iou.as_f64().unwrap() > 0.97);
    // The clay's own size comes back in recipe units too, whatever the scale: half of it is how far
    // building the same shape again can move an edge.
    let voxel = gb_tools::reference::Subject::from_glb(Path::new(kept["files"]["glb"].as_str().unwrap()), 0).unwrap().voxel.unwrap();
    assert!((voxel - big["clay"]["voxel"].as_f64().unwrap()).abs() < 1e-6, "{voxel}");
}

#[test]
fn reference_comparison_uses_actual_distinct_overlay_paths_for_equivalent_ids() {
    use unicode_normalization::UnicodeNormalization;
    let tmp = scratch("v6-portable-reference-ids");
    let ids = ["Café", "CAFE\u{301}", "東京"];
    let refs = references(&tmp, |sources, _| {
        for (source, id) in sources.iter_mut().zip(ids) { source["id"] = json!(id); }
    });
    let result = compare(&refs, &fixture(), "portable", None);
    let mut keys = std::collections::BTreeSet::new();
    for id in ids {
        let row = source(&result, id);
        assert_eq!(row["status"], "evaluated");
        for k in ["overlay", "rigOverlay"] {
            let path = Path::new(row[k].as_str().unwrap());
            assert_eq!(path.parent(), Some(tmp.join("cmp_portable").as_path()));
            let name = path.file_name().unwrap().to_str().unwrap();
            let normalized = name.nfc().flat_map(char::to_uppercase).flat_map(char::to_lowercase).nfc().collect::<String>();
            assert!(keys.insert(normalized));
            assert!(std::fs::read(path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }
    assert_eq!(keys.len(), 6);
}
