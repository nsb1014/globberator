//! Phase 8 preflight controls. The support protocol on a gait whose contacts
//! alternate, a missing support and a duplicated one; blocking gates on a
//! seeded finite defect with a clean control; a blocked requirement that must
//! not pass; and the runner's own start and finish records.
mod common;
use common::{cli, read_json, scratch, write_json};
use gb_render::scene::GlbAsset;
use gb_tools::benchmark;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn temp_repo(name: &str) -> PathBuf {
    let tmp = scratch(name);
    std::fs::create_dir_all(tmp.join("docs/benchmarks")).unwrap();
    for f in ["rules.json", "briefs.json", "runner.json", "lock.json", "README.md"] {
        std::fs::copy(repo().join("docs/benchmarks").join(f), tmp.join("docs/benchmarks").join(f)).unwrap();
    }
    tmp
}

fn hexapod() -> Value { read_json(&common::fixture_dir().join("phase7/hexapod.recipe.json")) }

fn build(recipe: &Value, tag: &str) -> PathBuf {
    let dir = scratch(&format!("v8-pre-build-{tag}"));
    let path = dir.join("recipe.json");
    write_json(&path, recipe);
    let r = cli(&["build", path.to_str().unwrap(), "--out", dir.join("b").to_str().unwrap(), "--lods", "6000,3000,1200", "--texture", "128"]).unwrap();
    PathBuf::from(r["glb"].as_str().unwrap())
}

/// The controls, built once per process: the six-leg alternating gait, the same
/// body with a coincident duplicate leg, with the middle pair removed, with one
/// paw held off the ground for the whole clip, and with seeded finite defects.
struct Controls { hexapod: PathBuf, duplicate: PathBuf, four: PathBuf, dangle: PathBuf, seeded: PathBuf }

fn controls() -> &'static Controls {
    static C: std::sync::OnceLock<Controls> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let base = hexapod();
        let mut dup = base.clone();
        let mut twin = dup["limbs"].as_array().unwrap().iter().find(|l| l["uid"] == "middle").unwrap().clone();
        twin["uid"] = json!("middle2");
        dup["limbs"].as_array_mut().unwrap().push(twin);
        let mut four = base.clone();
        four["limbs"].as_array_mut().unwrap().retain(|l| l["uid"] != "middle");
        let tripod = |overlay: Value| json!({"gait": {"groups": "tripod", "duty": 0.6, "frequencyHz": 1.2, "stride": 0.3}, "overlay": overlay});
        let mut dangle = base.clone();
        dangle["motion"]["include"] = json!(["idle", "dangle"]);
        dangle["motion"]["clips"]["dangle"] = tripod(json!({"bone:middle_paw_L.translation": [[0.0, 0, 0.12, 0], [1.0, 0, 0.12, 0]]}));
        // A paw sliding 8 cm along the ground while planted, and a pelvis sunk
        // 10 cm: both play and are finite. The clean control is stride_short.
        let mut seeded = base.clone();
        seeded["motion"]["include"] = json!(["idle", "stride_short", "slip", "sunk"]);
        seeded["motion"]["clips"]["slip"] = tripod(json!({"bone:fore_paw_L.translation": [[0.0, 0, 0, 0], [0.5, 0, 0, 0.08], [1.0, 0, 0, 0]]}));
        seeded["motion"]["clips"]["sunk"] = tripod(json!({"bone:pelvis.translation": [[0.0, 0, -0.1, 0], [1.0, 0, -0.1, 0]]}));
        Controls { hexapod: build(&base, "hex"), duplicate: build(&dup, "dup"), four: build(&four, "four"), dangle: build(&dangle, "dangle"), seeded: build(&seeded, "seeded") }
    })
}

fn load(glb: &Path) -> (GlbAsset, gb_render::scene::Scene, f64) {
    let g = GlbAsset::load(&std::fs::read(glb).unwrap()).unwrap();
    let rest = g.scene(0, None, 0., false).unwrap();
    let (lo, hi) = rest.bounds();
    (g, rest, hi[2] - lo[2])
}

fn run_folder(root: &Path, name: &str, brief: &str, glb: &Path, kind: &str, blocked: &[&str]) -> PathBuf {
    use std::sync::atomic::{AtomicI64, Ordering};
    static CLOCK: AtomicI64 = AtomicI64::new(1_810_000_000);
    let t = CLOCK.fetch_add(60, Ordering::SeqCst);
    let run = root.join(name);
    std::fs::create_dir_all(run.join("delivery")).unwrap();
    std::fs::copy(glb, run.join("delivery/creature.glb")).unwrap();
    write_json(&run.join("start.json"), &json!({"format": "globberator.benchmark-start", "brief": brief, "kind": kind, "series": "probe",
        "started_at": benchmark::rfc3339(t), "agent": {"model": "gpt-6.3-astra", "effort": "medium", "matches_series": true},
        "engine": {"revision": "probe", "binary_sha256": null, "digest": "probe"}, "library_lock": "probe", "hardware": null,
        "limits": {"wall_clock_minutes": 120}, "pack": "/nowhere"}));
    write_json(&run.join("self_report.json"), &json!({"assisted_with": [], "blocked_requirements": blocked}));
    write_json(&run.join("finish.json"), &json!({"finished_at": benchmark::rfc3339(t + 600), "elapsed_minutes": 10.0, "claimed_outcome": "completed", "outcome": "completed",
        "engine_binary_changed": false, "delivery": {"glb_sha256": common::digest(glb), "self_report_sha256": common::digest(&run.join("self_report.json"))}}));
    run
}

/// A repository whose briefs gain one synthetic brief.
fn probe_repo(tag: &str, actions: &[&str], contacts: [u32; 2]) -> PathBuf {
    let tmp = temp_repo(tag);
    let p = tmp.join("docs/benchmarks/briefs.json");
    let mut b = read_json(&p);
    b["briefs"].as_array_mut().unwrap().push(json!({"id": "probe", "challenge": "probe", "brief": "a probe hexapod",
        "references": {"text_only": true, "images": []}, "cameras": ["side", "front"], "scale": {"body_length_m": 0.9},
        "required_features": ["a tail"], "actions": actions,
        "acceptance": [{"id": "ground_contacts", "measure": "m", "range": contacts, "tolerance": 0}]}));
    write_json(&p, &b);
    tmp
}

fn contacts(card: &Value) -> Value { card["automatic"]["measurements"].as_array().unwrap().iter().find(|m| m["id"] == "ground_contacts").unwrap().clone() }

/// The count of intended supports is the same wherever the loop starts, and
/// the literal frame readings are not.
#[test]
fn the_support_count_does_not_depend_on_the_phase_of_the_loop() {
    let (g, rest, length) = load(&controls().hexapod);
    let mut naive = vec![];
    for phase in [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875] {
        let p = benchmark::support_protocol(&g, "stride_short", &rest, length, 32, phase).unwrap();
        assert_eq!(p["count"], 6, "phase {phase}: {}", p["regions"]);
        // An alternating gait is not six down together throughout; the concurrent count says so and is not the gate.
        assert!(p["concurrent"]["min"].as_u64().unwrap() < 6 && p["concurrent"]["min"].as_u64().unwrap() >= 1, "{}", p["concurrent"]);
        let d = g.animation_duration("stride_short").unwrap();
        let s = g.scene(0, Some("stride_short"), phase * d, false).unwrap();
        naive.push(benchmark::ground_regions(&s, 0.01 * length, 0.05 * length).len());
    }
    assert!(naive.iter().min() != naive.iter().max(), "the literal frame count must move with the phase, or this control proves nothing: {naive:?}");
    assert!(naive.iter().any(|&n| n < 6), "some frames of the gait show fewer than six regions, so a frame count would fail a six-leg brief: {naive:?}");
    // The frame-0 reading survives only as a diagnostic.
    let p = benchmark::support_protocol(&g, "stride_short", &rest, length, 32, 0.0).unwrap();
    assert_eq!(p["diagnostic"]["firstFrame"].as_u64().unwrap() as usize, naive[0]);
    // And a different sampling density agrees.
    assert_eq!(benchmark::support_protocol(&g, "stride_short", &rest, length, 64, 0.3).unwrap()["count"], 6);
}

/// Moving the seam or freezing a frame cannot buy a count, and a missing, a
/// lifted and a duplicated support are each read as what they are.
#[test]
fn missing_lifted_and_duplicate_supports_are_each_read_for_what_they_are() {
    let c = controls();
    let tmp = scratch("v8-pre-support");
    // (control, expected count)
    for (name, glb, want) in [("hexapod", &c.hexapod, 6), ("duplicate", &c.duplicate, 6), ("four", &c.four, 4)] {
        let (g, rest, length) = load(glb);
        for phase in [0.0, 0.25, 0.5, 0.75] {
            let p = benchmark::support_protocol(&g, "stride_short", &rest, length, 32, phase).unwrap();
            assert_eq!(p["count"], want, "{name} at phase {phase}: {}", p["regions"]);
        }
    }
    // The lifted paw: its clip never puts it down, so five supports and a first frame of five.
    let (g, rest, length) = load(&c.dangle);
    let p = benchmark::support_protocol(&g, "dangle", &rest, length, 32, 0.0).unwrap();
    assert_eq!(p["count"], 5, "{}", p["regions"]);
    assert!(p["regions"].as_array().unwrap().iter().filter(|r| r["intended"] == true).count() == 5);
    // The duplicate counts once: two coincident feet are one support region.
    let (g, rest, length) = load(&c.duplicate);
    let p = benchmark::support_protocol(&g, "stride_short", &rest, length, 32, 0.0).unwrap();
    assert!(p["regions"].as_array().unwrap().iter().all(|r| r["stanceFraction"].as_f64().unwrap() > 0.4), "{}", p["regions"]);
    // Scored: a six-leg brief passes the alternating gait and the duplicate, and
    // fails the missing and the lifted support.
    for (name, glb, range, want) in [
        ("hexapod", &c.hexapod, [6, 6], true), ("duplicate", &c.duplicate, [6, 6], true), ("four", &c.four, [6, 6], false), ("dangle", &c.dangle, [6, 6], false),
        // The same alternating gait is too many for a four-leg brief.
        ("hexapod-vs-four", &c.hexapod, [4, 4], false), ("four-vs-four", &c.four, [4, 4], true),
    ] {
        let actions: &[&str] = if name == "dangle" { &["idle", "dangle"] } else { &["idle", "stride_short"] };
        let r = probe_repo(&format!("v8-pre-r-{name}"), actions, range);
        let run = run_folder(&tmp, name, "probe", glb, "first", &[]);
        let card = benchmark::score(&run, &r, false).unwrap();
        let m = contacts(&card);
        assert_eq!(m["pass"], want, "{name}: {m}");
    }
}

/// A finite clip with a known blocking defect fails its action with the gate
/// named, and its clean sibling passes: the export is held to the existing
/// structural and grounded-action gates, not only to "it plays".
#[test]
fn a_seeded_finite_defect_blocks_its_action_and_the_clean_control_passes() {
    let c = controls();
    let r = probe_repo("v8-pre-seeded", &["idle", "stride_short", "slip", "sunk"], [6, 6]);
    let tmp = scratch("v8-pre-seeded-run");
    let card = benchmark::score(&run_folder(&tmp, "seeded", "probe", &c.seeded, "first", &[]), &r, false).unwrap();
    let actions = card["automatic"]["actions"].as_array().unwrap();
    let row = |n: &str| actions.iter().find(|a| a["action"] == n).unwrap();
    for n in ["idle", "stride_short", "slip", "sunk"] {
        assert_eq!(row(n)["present"], true, "{n}");
        assert_eq!(row(n)["playback"]["plays"], true, "{n} plays: finite samples are not the bar");
    }
    assert_eq!(row("idle")["pass"], true, "{}", row("idle"));
    assert_eq!(row("stride_short")["pass"], true, "clean control: {}", row("stride_short"));
    let slip = row("slip");
    assert_eq!(slip["pass"], false, "{slip}");
    assert!(slip["blockingFailures"].to_string().contains("planted feet"), "{slip}");
    let sunk = row("sunk");
    assert_eq!(sunk["pass"], false, "{sunk}");
    assert!(sunk["blockingFailures"].to_string().contains("skin stays above the floor"), "{sunk}");
    assert_eq!(card["automatic"]["pass"], false);
    assert_eq!(card["status"], "fail");
    // The same export judged on its clean clips only is a pass of its action gates.
    let r = probe_repo("v8-pre-clean", &["idle", "stride_short"], [6, 6]);
    let card = benchmark::score(&run_folder(&tmp, "clean", "probe", &c.seeded, "first", &[]), &r, false).unwrap();
    assert!(card["automatic"]["actions"].as_array().unwrap().iter().all(|a| a["pass"] == true), "{}", card["automatic"]["actions"]);
    assert_eq!(card["automatic"]["pass"], true);
    assert_eq!(card["status"], "pending_review");
}

/// A requirement the agent listed as blocked never reaches `pass`, even when
/// every measure, every action and the review pass.
#[test]
fn a_blocked_requirement_cannot_reach_pass() {
    let c = controls();
    let r = probe_repo("v8-pre-blocked", &["idle", "stride_short"], [6, 6]);
    let tmp = scratch("v8-pre-blocked-run");
    let review = json!({"reviewer": "probe", "names_subject": true, "recorded_before_reveal": true, "features": {"a tail": true}, "observations": "reads"});
    let ok = run_folder(&tmp, "ok", "probe", &c.hexapod, "first", &[]);
    write_json(&ok.join("review.json"), &review);
    let card = benchmark::score(&ok, &r, false).unwrap();
    assert_eq!(card["status"], "pass", "{}", card["automatic"]);
    let blocked = run_folder(&tmp, "blocked", "probe", &c.hexapod, "first", &["a sliding attachment the engine cannot author"]);
    write_json(&blocked.join("review.json"), &review);
    let card = benchmark::score(&blocked, &r, false).unwrap();
    assert_eq!(card["automatic"]["pass"], true);
    assert_eq!(card["review"]["state"], "passed");
    assert_eq!(card["status"], "blocked", "{card}");
    assert_eq!(card["runner"]["claimedOutcome"], "completed");
}

/// The launch path as the runner drives it: prepare, start, the agent works in
/// its pack, finish, score, ledger. What the agent can edit does not decide any
/// field the runner owns.
struct Flow { packs: PathBuf, runner: PathBuf, repo: PathBuf }

fn flow(tag: &str) -> Flow {
    let tmp = scratch(tag);
    let (packs, runner) = (tmp.join("packs"), tmp.join("runner"));
    let engine = tmp.join("engine");
    std::fs::write(&engine, b"engine bytes").unwrap();
    let r = repo();
    benchmark::prepare(&r, &packs, &runner, Some(vec!["cat".into(), "frog".into(), "snake".into()]), "REV", engine.to_str()).unwrap();
    Flow { packs, runner, repo: r }
}

impl Flow {
    fn start(&self, brief: &str, kind: &str, model: &str, effort: &str) -> anyhow::Result<String> {
        Ok(benchmark::start(&self.repo, &self.runner, &self.packs.join(brief), kind, model, effort, Some("probe"))?["name"].as_str().unwrap().to_owned())
    }
    fn deliver(&self, brief: &str, glb: &Path) { std::fs::copy(glb, self.packs.join(brief).join("delivery/creature.glb")).unwrap(); }
    fn record(&self, name: &str) -> PathBuf { self.runner.join("runs").join(name) }
}

#[test]
fn the_runner_owns_the_outcome_the_agent_and_the_clock() {
    let c = controls();
    let f = flow("v8-pre-flow");
    // Another model is recorded, and never counted.
    let other = f.start("cat", "first", "some-other-model", "medium").unwrap();
    assert_eq!(read_json(&f.record(&other).join("start.json"))["agent"]["matches_series"], false);
    // The agent edits its own run.json to claim everything: none of it is read.
    let name = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    f.deliver("frog", &c.hexapod);
    write_json(&f.packs.join("frog/run.json"), &json!({"outcome": "completed", "agent": {"model": "gpt-6.3-astra", "effort": "high"}, "engine_revision": "FORGED",
        "wall_clock_minutes": 1, "assisted_with": [], "blocked_requirements": []}));
    let fin = benchmark::finish(&f.runner, &name, "completed", Some(0), None).unwrap();
    assert_eq!(fin["finish"]["outcome"], "completed");
    let card = benchmark::score(&f.record(&name), &f.repo, false).unwrap();
    assert_eq!(card["runner"]["agent"]["effort"], "medium", "{}", card["runner"]);
    assert_ne!(card["runner"]["claimedOutcome"], "invalid");
    assert!(read_json(&f.record(&name).join("start.json"))["engine"]["revision"] == "REV");
    // A second first run for the same brief is refused by the runner.
    assert!(f.start("frog", "first", "gpt-6.3-astra", "medium").is_err());
    // Any rerun needs a fresh pack, even under its own kind.
    assert!(f.start("frog", "assisted", "gpt-6.3-astra", "medium").is_err());
    let redo = f.packs.with_file_name("redo-packs");
    benchmark::prepare(&f.repo, &redo, &f.runner, Some(vec!["frog".into()]), "REV", None).unwrap();
    assert!(benchmark::start(&f.repo, &f.runner, &redo.join("frog"), "assisted", "gpt-6.3-astra", "medium", None).is_ok());
    // A binary the agent replaced is caught at finish, and the run is assisted.
    let snake = f.start("snake", "first", "gpt-6.3-astra", "medium").unwrap();
    f.deliver("snake", &c.hexapod);
    std::fs::write(f.packs.join("snake/bin/globberator"), b"tampered").unwrap();
    let fin = benchmark::finish(&f.runner, &snake, "completed", Some(0), None).unwrap();
    assert_eq!(fin["finish"]["engine_binary_changed"], true);
    let card = benchmark::score(&f.record(&snake), &f.repo, false).unwrap();
    assert!(card["recorded"]["runRecord"]["assisted_with"].to_string().contains("engine"), "{card}");
    // A delivery replaced after finish no longer matches the recorded digest.
    let tampered = f.record(&name).join("delivery/creature.glb");
    std::fs::copy(&c.four, &tampered).unwrap();
    let card = benchmark::score(&f.record(&name), &f.repo, false).unwrap();
    assert_eq!(card["status"], "fail");
    assert!(card["automatic"]["reason"].to_string().contains("digest"), "{}", card["automatic"]);
}

#[test]
fn a_run_past_the_wall_clock_is_a_timeout_even_when_it_claims_to_have_completed() {
    let c = controls();
    let f = flow("v8-pre-clock");
    let name = f.start("cat", "first", "gpt-6.3-astra", "medium").unwrap();
    f.deliver("cat", &c.hexapod);
    // Started three hours ago, against a limit of two.
    let p = f.record(&name).join("start.json");
    let mut s = read_json(&p);
    s["started_at"] = json!(benchmark::rfc3339(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - 3 * 3600));
    write_json(&p, &s);
    let fin = benchmark::finish(&f.runner, &name, "completed", Some(0), None).unwrap();
    assert_eq!(fin["finish"]["claimed_outcome"], "completed");
    assert_eq!(fin["finish"]["outcome"], "timeout");
    let card = benchmark::score(&f.record(&name), &f.repo, false).unwrap();
    assert_eq!(card["status"], "timeout");
}

#[test]
fn a_workspace_changed_before_the_start_does_not_start() {
    let f = flow("v8-pre-tree");
    std::fs::write(f.packs.join("cat/workspace/AGENTS.md"), "changed\n").unwrap();
    let e = f.start("cat", "first", "gpt-6.3-astra", "medium").unwrap_err().to_string();
    assert!(e.contains("differs from the prepared context"), "{e}");
    // Neither can the runner's directory sit where the agent writes.
    let tmp = scratch("v8-pre-inside");
    assert!(benchmark::prepare(&repo(), &tmp.join("packs"), &tmp.join("packs/runner"), Some(vec!["cat".into()]), "REV", None).is_err());
}

/// A run that started and left nothing — no export, no finish, no score — is
/// in the denominator, and a readiness run is not.
#[test]
fn started_runs_without_an_export_or_a_score_are_counted() {
    let c = controls();
    let f = flow("v8-pre-ledger");
    f.start("cat", "first", "gpt-6.3-astra", "medium").unwrap(); // started, never finished
    let crashed = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    benchmark::finish(&f.runner, &crashed, "crash", Some(139), Some("segfault")).unwrap(); // no export, never scored
    let done = f.start("snake", "first", "gpt-6.3-astra", "medium").unwrap();
    f.deliver("snake", &c.hexapod);
    benchmark::finish(&f.runner, &done, "completed", Some(0), None).unwrap(); // finished, never scored
    let smoke = f.packs.with_file_name("smoke-packs");
    benchmark::prepare(&f.repo, &smoke, &f.runner, Some(vec!["snake".into()]), "REV", None).unwrap();
    benchmark::start(&f.repo, &f.runner, &smoke.join("snake"), "readiness", "gpt-6.3-astra", "medium", None).unwrap();
    let l = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
    let first = &l["summary"]["first"];
    assert_eq!(first["started"], 3, "{first}");
    assert_eq!(first["unfinished"], 1, "{first}");
    assert_eq!(first["crash"], 1, "{first}");
    assert_eq!(first["unscored"], 1, "{first}");
    assert_eq!(first["pass"], 0);
    assert!(l["excluded"].to_string().contains("snake-readiness"), "{}", l["excluded"]);
    // Scoring then replaces the derived status; a stale scorecard (finish rewritten) does not.
    benchmark::score(&f.record(&done), &f.repo, false).unwrap();
    let l = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
    assert_eq!(l["summary"]["first"]["unscored"], 0, "{}", l["summary"]["first"]);
    // A model other than the series' is rejected, not counted.
    benchmark::prepare(&f.repo, &smoke, &f.runner, Some(vec!["cat".into()]), "REV", None).unwrap();
    benchmark::start(&f.repo, &f.runner, &smoke.join("cat"), "assisted", "other-model", "medium", None).unwrap();
    let l = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
    assert!(l["rejected"].to_string().contains("cat-assisted-2"), "{}", l["rejected"]);
}


#[test]
fn failed_assisted_runs_keep_their_ledger_column_before_and_after_scoring() {
    let f = flow("v8-assisted-crash");
    let name = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    write_json(&f.packs.join("frog/run.json"), &json!({"assisted_with": ["author requested help"]}));
    benchmark::finish(&f.runner, &name, "crash", Some(1), None).unwrap();
    let check = || {
        let l = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
        assert_eq!(l["summary"]["assisted"]["crash"], 1, "{l}");
        assert_eq!(l["summary"]["first"]["started"], 0, "{l}");
    };
    check();
    let card = benchmark::score(&f.record(&name), &f.repo, false).unwrap();
    assert_eq!(card["recorded"]["runRecord"]["assisted_with"], json!(["author requested help"]));
    check();
    let fresh = f.packs.with_file_name("first-unassisted-packs");
    benchmark::prepare(&f.repo, &fresh, &f.runner, Some(vec!["frog".into()]), "REV", None).unwrap();
    assert!(benchmark::start(&f.repo, &f.runner, &fresh.join("frog"), "first", "gpt-6.3-astra", "medium", None).is_err());
}

#[test]
fn incomplete_author_note_does_not_prevent_export_scoring() {
    let c = controls();
    let f = flow("v8-partial-note");
    let name = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    f.deliver("frog", &c.hexapod);
    std::fs::write(f.packs.join("frog/run.json"), b"{").unwrap();
    benchmark::finish(&f.runner, &name, "completed", Some(0), None).unwrap();
    let card = benchmark::score(&f.record(&name), &f.repo, false).unwrap();
    assert!(card["automatic"]["measurements"].is_array(), "{card}");
    assert!(card["problems"].to_string().contains("unusable author self-report"), "{card}");
}

#[test]
fn unverified_collected_notes_stay_visible_outside_first_results() {
    for missing in [true, false] {
        let f = flow(if missing { "v8-note-missing" } else { "v8-note-mismatch" });
        let name = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
        benchmark::finish(&f.runner, &name, "crash", Some(1), None).unwrap();
        let run = f.record(&name);
        assert_eq!(benchmark::score(&run, &f.repo, false).unwrap()["status"], "crash");
        let note = run.join("self_report.json");
        if missing {
            std::fs::remove_file(&note).unwrap();
        } else {
            // An inconsistent restored report is not the runner-collected snapshot.
            write_json(&note, &json!({"note": "another snapshot"}));
        }
        let check_ledger = || {
            let ledger = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
            assert_eq!(ledger["summary"]["first"]["started"], 0, "{ledger}");
            assert_eq!(ledger["summary"]["invalid_record"]["started"], 1, "{ledger}");
            assert_eq!(ledger["summary"]["invalid_record"]["invalidRecord"], 1, "{ledger}");
            let frog = ledger["rows"].as_array().unwrap().iter().find(|r| r["brief"] == "frog").unwrap();
            assert_eq!(frog["invalid_record"]["records"], json!([name]));
            assert_eq!(frog["supported"], false);
        };
        check_ledger(); // Existing scorecard is not trusted after the record changed.
        let card = benchmark::score(&run, &f.repo, false).unwrap();
        assert_eq!(card["status"], "invalid_record", "{card}");
        assert_eq!(card["automatic"]["pass"], false);
        check_ledger();
    }
}

#[test]
fn a_finish_without_an_author_note_can_still_be_scored() {
    let f = flow("v8-note-not-collected");
    let name = f.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    std::fs::remove_file(f.packs.join("frog/run.json")).unwrap();
    benchmark::finish(&f.runner, &name, "crash", Some(1), None).unwrap();
    assert_eq!(benchmark::score(&f.record(&name), &f.repo, false).unwrap()["status"], "crash");
    let ledger = benchmark::ledger(&f.repo, &[f.runner.clone()], false).unwrap();
    assert_eq!(ledger["summary"]["first"]["crash"], 1);
    assert_eq!(ledger["summary"]["invalid_record"]["started"], 0);
}

#[test]
fn invalid_first_record_reserves_the_attempt_across_runner_directories() {
    let earlier = flow("v8-invalid-first-early");
    let later = flow("v8-invalid-first-late");
    let first = earlier.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    let later_first = later.start("frog", "first", "gpt-6.3-astra", "medium").unwrap();
    // The launcher timestamps whole seconds; make ordering independent of wall time.
    let p = later.record(&later_first).join("start.json");
    let mut start = read_json(&p);
    start["started_at"] = json!("2099-01-01T00:00:00Z");
    write_json(&p, &start);
    benchmark::finish(&earlier.runner, &first, "crash", Some(1), None).unwrap();
    std::fs::remove_file(earlier.record(&first).join("self_report.json")).unwrap();

    let ledger = benchmark::ledger(&earlier.repo, &[later.runner, earlier.runner], false).unwrap();
    assert_eq!(ledger["summary"]["invalid_record"]["started"], 1, "{ledger}");
    assert_eq!(ledger["summary"]["first"]["started"], 0, "{ledger}");
    assert_eq!(ledger["rejected"].as_array().unwrap().len(), 1, "{ledger}");
    assert_eq!(ledger["rejected"][0]["record"], later_first);
    assert!(ledger["rejected"][0]["problems"].to_string().contains("second first"), "{ledger}");
    let frog = ledger["rows"].as_array().unwrap().iter().find(|r| r["brief"] == "frog").unwrap();
    assert_eq!(frog["invalid_record"]["records"], json!([first]));
    assert_eq!(frog["supported"], false);
}
