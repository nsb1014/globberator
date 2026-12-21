//! Phase 8 deterministic probes: the frozen series, the scorer on exports whose
//! answers are known, seeded faults, the ledger's arithmetic and the context a
//! prepared run is allowed. None of this needs the benchmark's agent.
mod common;
use common::{cli, glb_json, read_json, scratch, write_json};
use gb_tools::benchmark;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// A copy of docs/benchmarks in a throwaway repository root, with the library
/// lock `prepare` hashes.
fn temp_repo(name: &str) -> PathBuf {
    let tmp = scratch(name);
    std::fs::create_dir_all(tmp.join("docs/benchmarks")).unwrap();
    for f in ["rules.json", "briefs.json", "runner.json", "lock.json", "README.md"] {
        std::fs::copy(repo().join("docs/benchmarks").join(f), tmp.join("docs/benchmarks").join(f)).unwrap();
    }
    tmp
}

fn game(recipe: &Path, out: &Path) -> PathBuf {
    let r = cli(&["build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", "6000,3000,1200", "--texture", "128"]).unwrap();
    PathBuf::from(r["glb"].as_str().unwrap())
}

/// The stock quadruped, and the six-leg fixture, built once per test process.
fn exports() -> &'static (PathBuf, PathBuf, PathBuf) {
    static E: std::sync::OnceLock<(PathBuf, PathBuf, PathBuf)> = std::sync::OnceLock::new();
    E.get_or_init(|| {
        let tmp = scratch("v8-exports");
        let quad = tmp.join("quad.json");
        cli(&["new", "--out", quad.to_str().unwrap(), "--template", "quadruped"]).unwrap();
        let hex = common::fixture_dir().join("phase7/hexapod.recipe.json");
        let (q, h) = (game(&quad, &tmp.join("q")), game(&hex, &tmp.join("h")));
        (q, h, hex)
    })
}

/// A run record as the runner leaves it: `start.json`, `finish.json`, the
/// collected delivery and the agent's self-report. `outcome` `unfinished` leaves
/// no `finish.json`. Start times increase so first runs have an order.
fn run_folder(root: &Path, name: &str, brief: &str, glb: Option<&Path>, outcome: &str, kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicI64, Ordering};
    static CLOCK: AtomicI64 = AtomicI64::new(1_800_000_000);
    let t = CLOCK.fetch_add(60, Ordering::SeqCst);
    let run = root.join(name);
    std::fs::create_dir_all(run.join("delivery")).unwrap();
    if let Some(g) = glb { std::fs::copy(g, run.join("delivery/creature.glb")).unwrap(); }
    write_json(&run.join("start.json"), &json!({"format": "globberator.benchmark-start", "brief": brief, "kind": kind, "series": "probe",
        "started_at": benchmark::rfc3339(t), "agent": {"model": "gpt-6.3-astra", "effort": "medium", "matches_series": true},
        "engine": {"revision": "probe", "binary_sha256": null, "digest": "probe"}, "library_lock": "probe", "hardware": null,
        "limits": {"wall_clock_minutes": 120}, "pack": "/nowhere"}));
    write_json(&run.join("self_report.json"), &json!({"assisted_with": [], "blocked_requirements": []}));
    if outcome != "unfinished" {
        let sha = glb.map(|g| common::digest(g));
        write_json(&run.join("finish.json"), &json!({"finished_at": benchmark::rfc3339(t + 600), "elapsed_minutes": 10.0, "claimed_outcome": outcome, "outcome": outcome,
            "engine_binary_changed": false, "delivery": {"glb_sha256": sha, "self_report_sha256": common::digest(&run.join("self_report.json"))}}));
    }
    run
}

/// Edit a record's start, finish or self-report file.
fn edit(run: &Path, file: &str, f: impl FnOnce(&mut Value)) {
    let p = run.join(file);
    let mut v = read_json(&p);
    f(&mut v);
    write_json(&p, &v);
}

fn score(run: &Path, repo: &Path) -> Value { benchmark::score(run, repo, false).unwrap() }

#[test]
fn the_series_is_locked_and_a_change_to_it_is_detected() {
    let v = benchmark::validate(&repo()).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["series"], "astra-medium-2");
    // The CLI refuses to continue on an unvalidated series.
    assert!(cli(&["benchmark", "validate", "--repo", repo().to_str().unwrap()]).is_ok());
    for (file, edit) in [("rules.json", ("\"medium\"", "\"high\"")), ("briefs.json", ("\"cat\"", "\"cat2\"")), ("runner.json", ("AGENTS.md", "AGENTS2.md"))] {
        let tmp = temp_repo("v8-lock");
        let p = tmp.join("docs/benchmarks").join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        let (from, to) = edit;
        assert!(text.contains(from), "{file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
        let v = benchmark::validate(&tmp).unwrap();
        assert_eq!(v["ok"], false, "{file}: {v}");
        let errors = v["errors"].to_string();
        assert!(errors.contains(file) || errors.contains("different agent"), "{file}: {errors}");
        assert!(cli(&["benchmark", "validate", "--repo", tmp.to_str().unwrap()]).is_err(), "{file} edit passed validate");
    }
    // A runner that names another agent is a substitution, even with a fresh lock.
    let tmp = temp_repo("v8-lock-agent");
    let p = tmp.join("docs/benchmarks/runner.json");
    let mut r = read_json(&p);
    r["agent"]["model"] = json!("another-model");
    write_json(&p, &r);
    benchmark::lock(&tmp, "probe").unwrap();
    let v = benchmark::validate(&tmp).unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["errors"].to_string().contains("no substitution"), "{v}");
}

#[test]
fn every_acceptance_measure_has_a_scorer() {
    let b = read_json(&repo().join("docs/benchmarks/briefs.json"));
    for brief in b["briefs"].as_array().unwrap() {
        for a in brief["acceptance"].as_array().unwrap() {
            assert!(benchmark::MEASURES.contains(&a["id"].as_str().unwrap()), "{}: {}", brief["id"], a["id"]);
        }
    }
    // An unscored measure fails the freeze instead of being skipped.
    let tmp = temp_repo("v8-measure");
    let p = tmp.join("docs/benchmarks/briefs.json");
    let mut b = read_json(&p);
    b["briefs"][0]["acceptance"][0]["id"] = json!("limb_symmetry");
    write_json(&p, &b);
    assert!(benchmark::validate(&tmp).unwrap()["errors"].to_string().contains("limb_symmetry has no scorer"));
}

/// The stock quadruped against the cat brief: every answer is known without the
/// scorer. Its height and length are read from the GLB's accessor bounds, the
/// four paws are four ground regions, and it has no `stalk` clip.
#[test]
fn known_answers_on_the_stock_quadruped() {
    let (quad, _, _) = exports();
    let tmp = scratch("v8-known");
    let run = run_folder(&tmp, "cat", "cat", Some(quad), "completed", "first");
    let card = score(&run, &repo());
    // Independent of the scorer: LOD 0's POSITION bounds, as exported.
    let j = glb_json(quad);
    let node = j["nodes"].as_array().unwrap().iter().find(|n| n["name"] == "Creature_LOD0").unwrap();
    let prim = &j["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0];
    let acc = &j["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
    let (min, max) = (&acc["min"], &acc["max"]);
    let ratio = (max[1].as_f64().unwrap() - min[1].as_f64().unwrap()) / (max[2].as_f64().unwrap() - min[2].as_f64().unwrap());
    let m = card["automatic"]["measurements"].as_array().unwrap();
    let got = m.iter().find(|x| x["id"] == "height_to_length").unwrap();
    assert!((got["value"].as_f64().unwrap() - ratio).abs() < 1e-4, "scorer {} against bounds {ratio}", got["value"]);
    assert_eq!(got["pass"], false, "0.777 is above the cat's 0.45..0.7 plus 0.05: {got}");
    let contacts = m.iter().find(|x| x["id"] == "ground_contacts").unwrap();
    assert_eq!(contacts["value"], 4.0, "{contacts}");
    assert_eq!(contacts["pass"], true);
    assert_eq!(contacts["detail"]["clip"], "walk");
    assert_eq!(contacts["detail"]["regions"].as_array().unwrap().len(), 4);
    // Each support sits under a paw: two on each side of the midplane, two fore and two aft.
    let c: Vec<(f64, f64)> = contacts["detail"]["regions"].as_array().unwrap().iter().map(|r| (r["restXZ"][0].as_f64().unwrap(), r["restXZ"][1].as_f64().unwrap())).collect();
    assert_eq!(c.iter().filter(|p| p.0 > 0.).count(), 2, "{c:?}");
    assert_eq!(c.iter().filter(|p| p.1 > 0.).count(), 2, "{c:?}");
    let actions = card["automatic"]["actions"].as_array().unwrap();
    for (name, present) in [("idle", true), ("walk", true), ("trot", true), ("stalk", false)] {
        let a = actions.iter().find(|x| x["action"] == name).unwrap();
        assert_eq!(a["present"], present, "{name}");
        assert_eq!(a["pass"], present, "{name}: {a}");
    }
    assert_eq!(card["automatic"]["pass"], false);
    assert_eq!(card["status"], "fail");
    assert_eq!(card["recorded"]["lods"], 3);
    assert!(card["recorded"]["scale"]["ratio"].as_f64().unwrap() > 1.5, "the stock quadruped is not 0.5 m long: {}", card["recorded"]["scale"]);
}

fn quad(mesh: &mut gb_render::raster::RenderMesh, x: f32, y: f32, z: f32, size: f32) {
    let base = (mesh.positions.len() / 3) as u32;
    for (dx, dz) in [(0., 0.), (size, 0.), (size, size), (0., size)] {
        mesh.positions.extend([x + dx, y, z + dz]);
        mesh.normals.extend([0., 1., 0.]);
        mesh.colors.extend([1., 1., 1.]);
    }
    mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// The region counter on a scene whose answer is known by construction: four
/// feet, each a heel and a toe 2 cm apart, a raised quad, one just above the
/// threshold, and a second mesh whose duplicated vertices must weld.
#[test]
fn ground_regions_on_a_scene_built_to_a_known_answer() {
    let mut a = gb_render::raster::RenderMesh { positions: vec![], normals: vec![], colors: vec![], indices: vec![], uvs: None, tangents: None, textures: None, heat: None };
    // Body length 1 along Z: the threshold is 0.01, the merge distance 0.05.
    for (x, z) in [(0.0f32, 0.0f32), (0.5, 0.0), (0.0, 0.9), (0.5, 0.9)] {
        quad(&mut a, x, 0.002, z, 0.03);          // heel
        quad(&mut a, x, 0.002, z + 0.05, 0.03);   // toe: its nearest edge is 0.02 from the heel's
    }
    quad(&mut a, 0.25, 0.4, 0.45, 0.05);          // a hovering quad
    quad(&mut a, 0.9, 0.011, 0.45, 0.05);         // just above the threshold
    let mut b = a.clone();
    b.positions.clear(); b.normals.clear(); b.colors.clear(); b.indices.clear();
    quad(&mut b, 0.0, 0.002, 0.0, 0.03);          // the first heel again: coincident vertices weld
    let scene = gb_render::scene::Scene { meshes: vec![a, b], joints: vec![] };
    assert_eq!(benchmark::ground_regions(&scene, 0.01, 0.05).len(), 4, "four feet, heel and toe merged, extras not counted");
    assert_eq!(benchmark::ground_regions(&scene, 0.01, 0.0).len(), 8, "without the merge each foot is two regions");
    assert_eq!(benchmark::ground_regions(&scene, 0.001, 0.05).len(), 0, "nothing is within a millimetre");
    // The merge distance is the only thing joining feet: 0.47 apart they stay four at 0.45 and pair up at 0.5.
    assert_eq!(benchmark::ground_regions(&scene, 0.01, 0.45).len(), 4);
    assert_eq!(benchmark::ground_regions(&scene, 0.01, 0.5).len(), 2);
}

/// Real exports, read over the cycle. The six-leg fixture's tripod gait has two
/// or three feet in swing at any instant, and its first frame shows four, so a
/// frame-0 count would pass it as a four-legged creature. The protocol reads
/// six supports at every phase of the loop, and says how many were down together.
#[test]
fn contact_count_is_read_over_the_cycle_not_at_a_frame() {
    let (quad, hex, _) = exports();
    let tmp = scratch("v8-six");
    let count = |c: &Value| c["automatic"]["measurements"].as_array().unwrap().iter().find(|m| m["id"] == "ground_contacts").unwrap().clone();
    let cat = score(&run_folder(&tmp, "cat", "cat", Some(quad), "completed", "first"), &repo());
    assert_eq!(count(&cat)["detail"]["diagnostic"]["atRest"], 4);
    let dragon = score(&run_folder(&tmp, "dragon", "six_legged_dragon", Some(hex), "completed", "first"), &repo());
    let c = count(&dragon);
    assert_eq!(c["value"], 6.0, "{}", c["detail"]["regions"]);
    assert_eq!(c["pass"], true, "six are required and six are on the ground in the cycle");
    let d = &c["detail"];
    assert_eq!(d["samples"], 32);
    assert!(d["regions"].as_array().unwrap().iter().all(|r| r["stanceFraction"].as_f64().unwrap() > 0.5), "{}", d["regions"]);
    // Concurrency is reported on its own: a tripod gait never has all six down for the whole cycle.
    assert!(d["concurrent"]["min"].as_u64().unwrap() < 6 && d["concurrent"]["max"].as_u64().unwrap() >= 3, "{}", d["concurrent"]);
    // The literal first-frame count is only a diagnostic, and here it is not six.
    assert_eq!(d["diagnostic"]["firstFrame"], 4);
    assert_eq!(d["diagnostic"]["atRest"], 2);
    let wings = dragon["automatic"]["actions"].as_array().unwrap().iter().find(|a| a["action"] == "wing_open").unwrap();
    assert_eq!(wings["present"], false);
    assert_eq!(dragon["status"], "fail");
}

/// A synthetic brief the stock quadruped meets, to drive every branch of the
/// status logic: pass needs the measures, the clips and a complete reviewer record.
#[test]
fn status_needs_measures_clips_and_an_independent_review() {
    let (quad, _, _) = exports();
    let tmp = temp_repo("v8-status");
    let p = tmp.join("docs/benchmarks/briefs.json");
    let mut b = read_json(&p);
    b["briefs"].as_array_mut().unwrap().push(json!({"id": "probe", "challenge": "probe", "brief": "a probe quadruped",
        "references": {"text_only": true, "images": []}, "cameras": ["side", "front"], "scale": {"body_length_m": 0.9},
        "required_features": ["two ears", "a tail"], "actions": ["idle", "walk", "trot"],
        "acceptance": [{"id": "height_to_length", "measure": "m", "range": [0.7, 0.85], "tolerance": 0.0},
                       {"id": "ground_contacts", "measure": "m", "range": [4, 4], "tolerance": 0}]}));
    write_json(&p, &b);
    let runs = scratch("v8-status-runs");
    let run = run_folder(&runs, "probe", "probe", Some(quad), "completed", "first");
    let card = score(&run, &tmp);
    assert_eq!(card["automatic"]["pass"], true, "{}", card["automatic"]);
    // Measures alone are not a pass: the reviewer has not spoken.
    assert_eq!(card["status"], "pending_review");
    assert_eq!(card["review"]["state"], "pending");
    let review = |names: bool, ear: bool, before: bool| json!({"reviewer": "probe", "names_subject": names, "recorded_before_reveal": before,
        "features": {"two ears": ear, "a tail": true}, "observations": "ears read, tail reads"});
    for (r, want_state, want_status) in [
        (review(true, true, true), "passed", "pass"),
        (review(true, false, true), "failed", "fail"),
        (review(false, true, true), "failed", "fail"),
        (review(true, true, false), "incomplete", "pending_review"),
    ] {
        write_json(&run.join("review.json"), &r);
        let card = score(&run, &tmp);
        assert_eq!(card["review"]["state"], want_state, "{r}");
        assert_eq!(card["status"], want_status, "{r}");
    }
    // An unreviewed feature is incomplete, not assumed visible.
    write_json(&run.join("review.json"), &json!({"reviewer": "probe", "names_subject": true, "recorded_before_reveal": true, "features": {"two ears": true}}));
    assert_eq!(score(&run, &tmp)["review"]["state"], "incomplete");
}

/// A GLB with one clip's first key set to NaN, as a broken exporter would write
/// it, does not play. The scorer finds it by sampling, not by reading names.
fn with_nan_in_clip(glb: &Path, clip: &str, out: &Path) {
    let mut b = std::fs::read(glb).unwrap();
    let json_len = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: Value = serde_json::from_slice(&b[20..20 + json_len]).unwrap();
    let bin_start = 20 + json_len + 8;
    let anim = j["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
    let ch = anim["channels"].as_array().unwrap().iter().find(|c| c["target"]["path"] == "rotation").unwrap();
    let acc = &j["accessors"][anim["samplers"][ch["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize];
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let at = bin_start + view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    for k in 0..4 { b[at + 4 * k..at + 4 * k + 4].copy_from_slice(&f32::NAN.to_le_bytes()); }
    std::fs::write(out, b).unwrap();
}

#[test]
fn seeded_faults_fail_the_run_instead_of_stopping_the_scorer() {
    let (quad, _, _) = exports();
    let tmp = scratch("v8-faults");
    // A clip that cannot play is a fail on its action, with the reason.
    let bad = tmp.join("nan.glb");
    with_nan_in_clip(quad, "walk", &bad);
    let card = score(&run_folder(&tmp, "nan", "cat", Some(&bad), "completed", "first"), &repo());
    let walk = card["automatic"]["actions"].as_array().unwrap().iter().find(|a| a["action"] == "walk").unwrap();
    assert_eq!(walk["present"], true);
    assert_eq!(walk["pass"], false, "{walk}");
    assert!(walk["playback"]["reason"].as_str().unwrap().contains("non-finite"), "{walk}");
    let trot = card["automatic"]["actions"].as_array().unwrap().iter().find(|a| a["action"] == "trot").unwrap();
    assert_eq!(trot["pass"], true, "other clips are unaffected: {trot}");
    // A file that is not a GLB is a fail with the decode error.
    let junk = tmp.join("junk.glb");
    std::fs::write(&junk, b"not a glb at all").unwrap();
    let card = score(&run_folder(&tmp, "junk", "cat", Some(&junk), "completed", "first"), &repo());
    assert_eq!(card["status"], "fail");
    assert!(card["automatic"]["reason"].as_str().unwrap().contains("does not decode"), "{}", card["automatic"]);
    // No delivery at all.
    let card = score(&run_folder(&tmp, "none", "cat", None, "completed", "first"), &repo());
    assert_eq!(card["status"], "fail");
    assert_eq!(card["automatic"]["reason"], "no delivery/creature.glb");
    // A run that timed out or crashed is that status even when a GLB exists.
    for outcome in ["timeout", "crash", "blocked"] {
        let card = score(&run_folder(&tmp, outcome, "cat", Some(quad), outcome, "first"), &repo());
        assert_eq!(card["status"], outcome);
        assert_eq!(card["automatic"]["pass"], false);
    }
    // Another agent's run is not scored into the series.
    let run = run_folder(&tmp, "other", "cat", Some(quad), "completed", "first");
    edit(&run, "start.json", |r| r["agent"]["model"] = json!("some-other-model"));
    let card = score(&run, &repo());
    assert_eq!(card["status"], "invalid_series");
    assert!(card["problems"].to_string().contains("frozen"), "{card}");
}

#[test]
fn the_ledger_counts_every_started_run_and_keeps_columns_apart() {
    let (quad, hex, _) = exports();
    let tmp = scratch("v8-ledger");
    // cat: a failed first run, then an assisted pass-less run and a corrected one.
    // frog: a timeout. snake: a crash. elephant: blocked. bat: never run.
    // dragon: a first run that meets its measures but has no reviewer yet.
    let mk = |name: &str, brief: &str, glb: Option<&Path>, outcome: &str, kind: &str, assisted: &[&str]| {
        let run = run_folder(&tmp, name, brief, glb, outcome, kind);
        edit(&run, "self_report.json", |r| r["assisted_with"] = json!(assisted));
        let digest = common::digest(&run.join("self_report.json"));
        edit(&run, "finish.json", |r| r["delivery"]["self_report_sha256"] = json!(digest));
        score(&run, &repo());
    };
    mk("cat-first", "cat", Some(quad), "completed", "first", &[]);
    mk("cat-assisted", "cat", Some(quad), "completed", "first", &["copying or adapting a showcase recipe"]);
    mk("cat-fixed", "cat", Some(quad), "completed", "corrected", &[]);
    mk("frog", "frog", None, "timeout", "first", &[]);
    mk("snake", "snake", Some(quad), "crash", "first", &[]);
    mk("elephant", "elephant", None, "blocked", "first", &[]);
    mk("dragon", "six_legged_dragon", Some(hex), "completed", "first", &[]);
    mk("horse-regression", "horse", Some(quad), "completed", "regression", &[]);
    let l = benchmark::ledger(&repo(), &[tmp.clone()], false).unwrap();
    let first = &l["summary"]["first"];
    // started: cat, frog, snake, elephant, dragon. Nothing passed.
    assert_eq!(first["started"], 5, "{first}");
    assert_eq!(first["pass"], 0);
    assert_eq!(first["fail"], 2, "cat and the dragon, whose wings are missing: {first}");
    assert_eq!((first["timeout"].clone(), first["crash"].clone(), first["blocked"].clone()), (json!(1), json!(1), json!(1)), "{first}");
    assert_eq!(first["rate"], 0.0);
    // The assisted run and the corrected run have their own columns and never join the first.
    assert_eq!(l["summary"]["assisted"]["started"], 1);
    assert_eq!(l["summary"]["corrected"]["started"], 1);
    assert_eq!(l["summary"]["regression"]["started"], 1);
    // A row for every brief, run or not, and nothing is supported without a reviewed first-run pass.
    let rows = l["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 12);
    assert_eq!(rows.iter().find(|r| r["brief"] == "bat").unwrap()["first"]["status"], "not_run");
    assert!(rows.iter().all(|r| r["supported"] == false));
    let cat = rows.iter().find(|r| r["brief"] == "cat").unwrap();
    assert_eq!(cat["first"]["runs"], 1);
    assert_eq!(cat["assisted"]["runs"], 1);
    assert_eq!(cat["corrected"]["runs"], 1);
    // Runs of two engine revisions are not totalled together.
    let other = tmp.join("elephant");
    edit(&other, "start.json", |r| r["engine"]["revision"] = json!("another"));
    score(&other, &repo());
    let e = benchmark::ledger(&repo(), &[tmp.clone()], false).unwrap_err().to_string();
    assert!(e.contains("across engine revisions") || e.contains("engine revisions"), "{e}");
    assert!(benchmark::ledger(&repo(), &[tmp.clone()], true).is_ok());
}

/// A first run that passes review is the only way to be supported, and
/// `invalid_series` runs are listed but not counted.
#[test]
fn a_reviewed_first_run_is_the_only_support_and_substitutions_are_rejected() {
    let (quad, _, _) = exports();
    let tmp = temp_repo("v8-support");
    let p = tmp.join("docs/benchmarks/briefs.json");
    let mut b = read_json(&p);
    b["briefs"][0]["required_features"] = json!(["a tail"]);
    b["briefs"][0]["actions"] = json!(["idle", "walk"]);
    b["briefs"][0]["acceptance"] = json!([{"id": "ground_contacts", "measure": "m", "range": [4, 4], "tolerance": 0}]);
    write_json(&p, &b);
    let runs = scratch("v8-support-runs");
    let run = run_folder(&runs, "cat", "cat", Some(quad), "completed", "first");
    write_json(&run.join("review.json"), &json!({"reviewer": "probe", "names_subject": true, "recorded_before_reveal": true, "features": {"a tail": true}}));
    assert_eq!(score(&run, &tmp)["status"], "pass");
    let sub = run_folder(&runs, "cat-sub", "cat", Some(quad), "completed", "first");
    edit(&sub, "start.json", |r| r["agent"]["effort"] = json!("high"));
    assert_eq!(score(&sub, &tmp)["status"], "invalid_series");
    let l = benchmark::ledger(&tmp, &[runs.clone()], false).unwrap();
    assert_eq!(l["summary"]["first"]["started"], 1, "{}", l["summary"]);
    assert_eq!(l["summary"]["first"]["pass"], 1);
    assert_eq!(l["rejected"].as_array().unwrap().len(), 1);
    assert_eq!(l["rows"].as_array().unwrap().iter().find(|r| r["brief"] == "cat").unwrap()["supported"], true);
}

#[test]
fn prepared_runs_hold_only_the_allowed_context() {
    let tmp = scratch("v8-prepare");
    let (out, runner) = (tmp.join("packs"), tmp.join("runner"));
    let engine = tmp.join("engine");
    std::fs::write(&engine, b"engine bytes").unwrap();
    let h = benchmark::prepare(&repo(), &out, &runner, Some(vec!["cat".into(), "frog".into()]), "REV", engine.to_str()).unwrap();
    assert_eq!(h["runs"].as_array().unwrap().len(), 2);
    assert_eq!(h["agent"]["model"], "gpt-6.3-astra");
    let cat = out.join("cat");
    assert!(cat.join("workspace/AGENTS.md").is_file());
    assert!(cat.join("workspace/rust/docs").is_dir());
    assert!(cat.join("INSTRUCTIONS.md").is_file() && cat.join("bin/globberator").is_file());
    // Excluded: showcase recipes, the other briefs, the holdout folder, earlier evidence and the plan.
    for banned in ["workspace/rust/examples", "workspace/docs/benchmarks", "workspace/docs/construction-evidence", "workspace/docs/construction-roadmap.md", "workspace/examples"] {
        assert!(!cat.join(banned).exists(), "{banned} is in the agent's context");
    }
    let brief = read_json(&cat.join("workspace/BRIEF.json"));
    assert_eq!(brief["id"], "cat");
    for other in ["elephant", "frog", "horse", "dragon"] {
        assert!(!brief.to_string().contains(other), "BRIEF.json mentions {other}");
    }
    // The agent's folder holds only its own self-report: no outcome, agent, revision or library to edit.
    let report = read_json(&cat.join("run.json"));
    for k in ["outcome", "agent", "engine_revision", "library_lock", "wall_clock_minutes", "attempts"] {
        assert!(report.get(k).is_none(), "run.json carries {k}, which the runner owns");
    }
    assert!(!cat.join("prepared").exists() && !cat.join("start.json").exists());
    // What the runner expects is outside every pack: the exact revision, library lock and binary.
    let prepared = read_json(&runner.join("prepared/cat.json"));
    assert_eq!(prepared["engine"]["revision"], "REV");
    assert_eq!(prepared["library_lock"].as_str().unwrap().len(), 64);
    assert_eq!(prepared["engine"]["binary_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(prepared["context"]["sha256"].as_str().unwrap().len(), 64);
    // The launch record names the working directory, the files to read and the engine.
    let launch = &h["runs"][0]["launch"];
    assert_eq!(launch["engine"], "./bin/globberator");
    assert!(launch["read"].to_string().contains("workspace/BRIEF.json"));
    // A fresh folder every time: a rerun never overwrites a run.
    assert!(benchmark::prepare(&repo(), &out, &runner, Some(vec!["cat".into()]), "REV", None).is_err());
    // The runner directory may not sit inside the packs, where the agent could write it.
    assert!(benchmark::prepare(&repo(), &tmp.join("p2"), &tmp.join("p2/runner"), Some(vec!["cat".into()]), "REV", None).is_err());
    // And a series that does not validate prepares nothing.
    let bad = temp_repo("v8-prepare-bad");
    std::fs::write(bad.join("docs/benchmarks/rules.json"), "{}").unwrap();
    assert!(benchmark::prepare(&bad, &tmp.join("bad"), &tmp.join("badrunner"), None, "REV", None).is_err());
}

#[test]
fn the_cli_runs_the_launch_path_and_totals_the_records() {
    let (quad, _, _) = exports();
    let tmp = scratch("v8-cli");
    let r = repo();
    let (packs, runner) = (tmp.join("packs"), tmp.join("runner"));
    let engine = tmp.join("engine");
    std::fs::write(&engine, b"engine bytes").unwrap();
    let rs = r.to_str().unwrap();
    cli(&["benchmark", "prepare", "--repo", rs, "--out", packs.to_str().unwrap(), "--runner", runner.to_str().unwrap(), "--revision", "REV", "--brief", "cat", "--engine", engine.to_str().unwrap()]).unwrap();
    let pack = packs.join("cat");
    let s = cli(&["benchmark", "start", "--repo", rs, "--runner", runner.to_str().unwrap(), "--pack", pack.to_str().unwrap(), "--kind", "first", "--model", "gpt-6.3-astra", "--effort", "medium", "--hardware", "probe"]).unwrap();
    let name = s["name"].as_str().unwrap().to_owned();
    assert_eq!(name, "cat-first-1");
    // The agent delivers.
    std::fs::copy(quad, pack.join("delivery/creature.glb")).unwrap();
    std::fs::write(pack.join("delivery/recipe.json"), b"{}").unwrap();
    let f = cli(&["benchmark", "finish", "--runner", runner.to_str().unwrap(), "--record", &name, "--outcome", "completed", "--exit-code", "0"]).unwrap();
    assert_eq!(f["finish"]["outcome"], "completed");
    let rec = runner.join("runs").join(&name);
    let card = cli(&["benchmark", "score", rec.to_str().unwrap(), "--repo", rs, "--no-render"]).unwrap();
    assert_eq!(card["format"], "globberator.benchmark-score");
    assert!(rec.join("score.json").is_file() && rec.join("delivery/creature.glb").is_file());
    let l = cli(&["benchmark", "ledger", runner.to_str().unwrap(), "--repo", rs]).unwrap();
    assert_eq!(l["summary"]["first"]["started"], 1);
}
