//! Attachment tests: each limb's
//! and part's authored connection (weld, overlap or clear) is rechecked on
//! every exported LOD through the `_REGION` tags, and the exit test's broken
//! attachments (a crossed membrane rail, a detached tip, a free limb fused to
//! its neighbour, a lifted plate) each fail on the one connection that broke.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// LOD2 at 700 triangles: at 500 the generic piece gate already finds a
/// sliver of this swimmer detached, before any connection breaks.
const LODS: &str = "4000,1600,700";

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

fn swimmer() -> Value { slice_swimmer() }

/// Check a recipe with three LODs: the check result and the build report.
fn checked(dir: &Path, name: &str, r: &Value) -> (Value, Value) {
    let path = save(dir, &format!("{name}.json"), r);
    let out = dir.join(name);
    let check = common::check_saved(&["check", "--only", "clips,ground,pieces,overlap,stretch,bend", path.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", LODS]).unwrap();
    (check, read_json(&out.join("swimmer.report.json")))
}

fn gate<'a>(check: &'a Value, name: &str) -> Option<&'a Value> {
    check["gates"].as_array().unwrap().iter().find(|g| g["gate"] == name)
}

fn rows<'a>(report: &'a Value, name: &str) -> Vec<&'a Value> {
    report["connections"]["connections"].as_array().unwrap().iter().filter(|c| c["name"] == name).collect()
}

fn bind(dir: &Path, name: &str, bone: &str) -> V3 { glb_bind_positions(&dir.join(name).join("swimmer.glb"))[bone] }

#[test]
fn connections_hold_on_every_lod_and_name_each_failing_attachment() {
    let tmp = scratch("v4-attachments");
    let base = swimmer();
    let (check, report) = checked(&tmp, "base", &base);
    assert_eq!(check["pass"], true, "{}", gate(&check, "connections").unwrap());
    let g = gate(&check, "connections").expect("an authored connection adds the connections gate");
    assert_eq!(g["blocking"], true);
    let lods = ["Swimmer_LOD0", "Swimmer_LOD1", "Swimmer_LOD2"];
    for c in report["connections"]["connections"].as_array().unwrap() {
        assert_eq!(c["pass"], true, "{c}");
        if c["kind"] == "seam" && c["uid"] == "web" { continue; } // the membranes report measures the rails
        let measured: Vec<&str> = c["lods"].as_array().unwrap().iter().map(|l| l["lod"].as_str().unwrap()).collect();
        assert_eq!(measured, lods, "{c}");
        for l in c["lods"].as_array().unwrap() {
            assert!(l["vertices"].as_u64().unwrap() > 0, "{c}");
            match c["mode"].as_str().unwrap() {
                "weld" => {
                    assert!(l["sharedTriangles"].as_u64().unwrap() > 0, "{c}");
                    // Every declared weld's seam is measured in the swim poses.
                    if c["declared"] != true { continue; }
                    assert!(l["seamEdges"].as_u64().unwrap() > 0, "{c}");
                    let tear = l["seamTear"].as_array().unwrap();
                    assert!(tear[0].as_f64().unwrap() >= 0.25 && tear[1].as_f64().unwrap() <= 4.0, "{c}");
                }
                "overlap" => assert!(l["maxDistance"].as_f64().unwrap() <= l["tolerance"].as_f64().unwrap(), "{c}"),
                _ => {
                    assert_eq!(l["sharedTriangles"], 0, "{c}");
                    assert!(l["minDistance"].as_f64().unwrap() >= l["tolerance"].as_f64().unwrap(), "{c}");
                }
            }
        }
    }
    // Each claw welds to its own side's fin tree, found through the socket.
    for side in ["_L", "_R"] {
        let claw = rows(&report, &format!("claw{side}"));
        assert_eq!(claw.len(), 1);
        assert_eq!(claw[0]["kind"], "socket");
        assert_eq!(claw[0]["targets"], json!([format!("fin{side}")]));
    }
    // Both of barbel_a's connections are kept, each at its own pointer.
    let a: Vec<(&str, &str)> = rows(&report, "barbel_a").iter().map(|c| (c["path"].as_str().unwrap(), c["mode"].as_str().unwrap())).collect();
    assert_eq!(a, [("/limbs/0/connect/0", "weld"), ("/limbs/0/connect/1", "clear")]);
    assert_eq!(rows(&report, "plate")[0]["targets"], json!(["body"]));
    let membranes: Vec<&Value> = rows(&report, "web_L").into_iter().chain(rows(&report, "web_R")).collect();
    assert_eq!(membranes.len(), 2);
    assert!(membranes.iter().all(|m| m["kind"] == "seam" && m["mode"] == "overlap"));

    // Each broken attachment fails the gate on the connection that broke and
    // on no other, on every LOD.
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, Vec<&str>, &str, Vec<&str>)> = vec![
        ("detached tip", Box::new(|r: &mut Value| { r["parts"][2]["offset"] = json!([0, 0.14, 0]); }),
            vec!["claw_L", "claw_R"], "attachment.detached", vec!["/parts/2/connect"]),
        ("fused limb", Box::new(|r: &mut Value| {
            r["limbs"][1]["mount"]["bind"] = json!(["r0", "mid", 0.36]);
            r["limbs"][1]["segments"] = json!([[0, -0.08, -0.02], [0, -0.06, -0.02]]);
        }), vec!["barbel_a"], "attachment.fused", vec!["/limbs/0/connect/1"]),
        ("lifted plate", Box::new(|r: &mut Value| { r["parts"][3]["offset"] = json!([0, 0.06, 0]); }),
            vec!["plate"], "attachment.detached", vec!["/parts/3/connect"]),
    ];
    for (name, edit, failed, code, paths) in cases {
        let mut r = base.clone();
        edit(&mut r);
        let (check, report) = checked(&tmp, &name.replace(' ', "-"), &r);
        assert_eq!(check["pass"], false, "{name}");
        let g = gate(&check, "connections").unwrap();
        assert_eq!(g["pass"], false, "{name}");
        assert_eq!(g["failed"], json!(failed), "{name}: {g}");
        for c in g["detail"].as_array().unwrap() {
            let broken = failed.contains(&c["name"].as_str().unwrap()) && paths.contains(&c["path"].as_str().unwrap());
            assert_eq!(c["pass"], !broken, "{name}: {c}");
            if !broken { continue; }
            let at: Vec<&str> = c["faults"].as_array().unwrap().iter().map(|f| { assert_eq!(f["code"], code, "{name}: {f}"); f["lod"].as_str().unwrap() }).collect();
            assert_eq!(at, lods, "{name}: {c}");
        }
        assert_eq!(report["connections"]["failed"], json!(failed), "{name}");
        if name == "lifted plate" {
            // On LOD0 the generic piece gate (pieces farther than its touch
            // distance) misses a shell lifted clear of the flank; the
            // connection names it on every LOD.
            let pieces = &gate(&check, "no detached or missing geometry").unwrap()["detail"]["lods"][0];
            assert_eq!(pieces["detachedPieces"], json!([]), "{name}: {pieces}");
            let f = &rows(&report, "plate")[0]["faults"][0];
            assert!(f["clip"].is_string() && f["time"].is_number(), "{name}: a posed overlap names its frame: {f}");
        }
        if name == "detached tip" {
            // The offset is in the socket joint's axes: the two claws move
            // by the same distance, mirrored with the tree.
            let lateral: V3 = {
                let frames = cli(&["describe", tmp.join("base.json").to_str().unwrap()]).unwrap()["frames"].clone();
                [0, 1, 2].map(|i| frames["stations"][1]["lateral"][i].as_f64().unwrap())
            };
            let dir = name.replace(' ', "-");
            let moved = |side: &str| {
                let rel = |run: &str| sub(bind(&tmp, run, &format!("claw{side}")), bind(&tmp, run, &format!("fin_a_tip{side}")));
                sub(rel(&dir), rel("base"))
            };
            let (l, r) = (moved("_L"), moved("_R"));
            assert!((len(l) - 0.14).abs() < 1e-4 && (len(r) - 0.14).abs() < 1e-4, "{l:?} {r:?}");
            let mirrored = sub(l, scale(lateral, 2.0 * dot(l, lateral)));
            assert!(len(sub(r, mirrored)) < 1e-4, "right claw moved {r:?}, the left's local mirror is {mirrored:?}");
        }
    }

    // Rails crossed at rest are refused at the membrane's pointer; rails
    // crossing in a clip are reported per frame by the membranes report
    // (membrane_v4 folds a web past its rails).
    let mut r = base.clone();
    let rails = r["parts"][1]["params"]["rails"].clone();
    r["parts"][1]["params"]["rails"][0][2] = rails[1][2].clone();
    r["parts"][1]["params"]["rails"][1][2] = rails[0][2].clone();
    let path = save(&tmp, "crossed.json", &r);
    let out = tmp.join("crossed");
    let err = cli(&["check", "--only", "clips,ground,pieces,overlap,stretch,bend", path.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err("crossed rails");
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code, d.id.as_str(), d.path.as_str()), ("membrane.crossedRails", "web_L", "/parts/1/params/rails"));
    assert!(!out.join("swimmer.glb").exists());
}

/// An implied connection (no `connect`) is measured and reported, but only
/// an authored one blocks the gate.
#[test]
fn implied_connections_are_reported_but_not_gated() {
    let tmp = scratch("v4-attachments-implied");
    let mut r = swimmer();
    r["parts"][3].as_object_mut().unwrap().remove("connect");
    r["parts"][3]["offset"] = json!([0, 0.06, 0]);
    for l in r["limbs"].as_array_mut().unwrap() { l.as_object_mut().unwrap().remove("connect"); }
    r["parts"][2].as_object_mut().unwrap().remove("connect");
    let (check, report) = checked(&tmp, "implied", &r);
    assert!(gate(&check, "connections").is_none(), "no authored connection, no gate");
    let plate = rows(&report, "plate")[0];
    assert_eq!((plate["declared"].clone(), plate["mode"].clone(), plate["pass"].clone()), (json!(false), json!("overlap"), json!(false)));
    assert_eq!(report["connections"]["implied"], json!(["plate"]));
    assert_eq!(report["connections"]["pass"], true);
    for name in ["barbel_a", "barbel_b", "claw_L", "sail"] {
        let c = rows(&report, name);
        assert_eq!(c.len(), 1, "{name}");
        assert_eq!((c[0]["mode"].clone(), c[0]["declared"].clone(), c[0]["pass"].clone()), (json!("weld"), json!(false), json!(true)), "{name}");
    }
}

#[test]
fn connect_faults_fail_at_their_pointer() {
    let tmp = scratch("v4-attachments-faults");
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, &str, &str)> = vec![
        ("mode", Box::new(|r: &mut Value| { r["parts"][2]["connect"] = json!({"mode": "glue"}); }), "recipe.invalidField", "/parts/2/connect/mode"),
        ("gap on weld", Box::new(|r: &mut Value| { r["parts"][2]["connect"] = json!({"mode": "weld", "gap": 0.01}); }), "recipe.invalidField", "/parts/2/connect/gap"),
        ("negative gap", Box::new(|r: &mut Value| { r["limbs"][0]["connect"][1]["gap"] = json!(-1); }), "recipe.invalidField", "/limbs/0/connect/1/gap"),
        ("unknown target", Box::new(|r: &mut Value| { r["limbs"][0]["connect"][1]["to"] = json!("barbel_c"); }), "connect.unknownTarget", "/limbs/0/connect/1/to"),
        ("unknown in list", Box::new(|r: &mut Value| { r["limbs"][0]["connect"][1]["to"] = json!(["barbel_b", "nope"]); }), "connect.unknownTarget", "/limbs/0/connect/1/to/1"),
        ("self", Box::new(|r: &mut Value| { r["limbs"][1]["connect"]["to"] = json!("barbel_b"); }), "connect.unknownTarget", "/limbs/1/connect/to"),
        ("unknown field", Box::new(|r: &mut Value| { r["limbs"][0]["connect"][0]["glue"] = json!(1); }), "recipe.unknownField", "/limbs/0/connect/0/glue"),
        ("empty list", Box::new(|r: &mut Value| { r["limbs"][0]["connect"] = json!([]); }), "recipe.invalidField", "/limbs/0/connect"),
        ("membrane", Box::new(|r: &mut Value| { r["parts"][1]["connect"] = json!({"mode": "overlap"}); }), "recipe.invalidField", "/parts/1/connect"),
    ];
    for (name, edit, code, path) in cases {
        let mut r = swimmer();
        edit(&mut r);
        let file = save(&tmp, &format!("{}.json", name.replace(' ', "-")), &r);
        let out = tmp.join(name.replace(' ', "-"));
        let err = cli(&["build", file.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(name);
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: {err:#}"));
        assert_eq!((d.code, d.path.as_str()), (code, path), "{name}");
        assert!(!out.exists(), "{name} wrote output");
    }
    // A joint tree and the body are valid targets.
    let mut r = swimmer();
    r["parts"][3]["connect"] = json!([{"mode": "overlap", "to": "body"}, {"mode": "clear", "to": "fin", "gap": 0.02}]);
    let file = save(&tmp, "targets.json", &r);
    let report = cli(&["build", file.to_str().unwrap(), "--out", tmp.join("targets").to_str().unwrap(), "--lods", LODS]).unwrap();
    let report = read_json(&PathBuf::from(report["report"].as_str().unwrap()));
    let plate = rows(&report, "plate");
    assert_eq!(plate.len(), 2);
    // An unpaired part's target on a mirrored tree is both of its copies.
    assert_eq!(plate[1]["targets"], json!(["fin_L", "fin_R"]));
    assert_eq!(plate[1]["gap"], 0.02);
}

/// Renaming an instance rewrites every `connect.to` that names it; removing
/// one that another connection names is refused and writes nothing.
#[test]
fn rename_follows_connections_and_remove_refuses_a_named_target() {
    let tmp = scratch("v4-attachments-ops");
    let base = save(&tmp, "base.json", &swimmer());
    let ops = save(&tmp, "rename.json", &json!([{"op": "rename", "uid": "barbel_b", "to": "barbel_hind"}]));
    let next = tmp.join("renamed.json");
    cli(&["apply", base.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
    let r = read_json(&next);
    assert_eq!(r["limbs"][1]["uid"], "barbel_hind");
    assert_eq!(r["limbs"][0]["connect"][1]["to"], "barbel_hind");
    let report = cli(&["build", next.to_str().unwrap(), "--out", tmp.join("renamed").to_str().unwrap(), "--lods", LODS]).unwrap();
    let report = read_json(&PathBuf::from(report["report"].as_str().unwrap()));
    assert_eq!(rows(&report, "barbel_a")[1]["targets"], json!(["barbel_hind"]));

    let ops = save(&tmp, "remove.json", &json!([{"op": "remove", "uid": "barbel_b"}]));
    let out = tmp.join("removed.json");
    let err = cli(&["apply", base.to_str().unwrap(), ops.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err("named target");
    assert!(format!("{err:#}").contains("barbel_a connect to barbel_b"), "{err:#}");
    assert!(!out.exists());
}

/// A weld whose skin follows the wrong bone tears in motion while it still
/// shares triangles at rest: the seam stretch check names it, with the clip
/// and time, on every LOD.
#[test]
fn a_torn_weld_fails_on_seam_stretch_in_motion() {
    let tmp = scratch("v4-attachments-tear");
    let mut torn = swimmer();
    torn["skin"] = json!({"paint": [
        {"op": "transfer", "bone": "barbel_b_0", "to": "chest"},
        {"op": "transfer", "bone": "barbel_b_1", "to": "chest"}]});
    // Seed a decisive local seam error on the wrong weight owner. The
    // ordinary authored swim moves its trunk differently; a prescribed
    // chest yaw isolates the wrong ownership, well within its existing
    // 50° swing authority. Geometry and the seam threshold stay unchanged.
    torn["motion"]["clips"]=json!({"swim":{"from":"rest","length":1,"loop":true,"ground":false,
        "tracks":{"bone:chest.rotation":[[0,0,0,0],[0.5,0,35,0],[1,0,0,0]]}}});
    let (check, report) = checked(&tmp, "torn", &torn);
    assert_eq!(check["pass"], false);
    assert_eq!(gate(&check, "connections").unwrap()["failed"], json!(["barbel_b"]));
    let row = rows(&report, "barbel_b")[0];
    let lods: Vec<&str> = row["faults"].as_array().unwrap().iter()
        .filter(|f| f["code"] == "attachment.seamStretch").map(|f| f["lod"].as_str().unwrap()).collect();
    for lod in ["Swimmer_LOD0", "Swimmer_LOD1", "Swimmer_LOD2"] { assert!(lods.contains(&lod), "{row}"); }
    for f in row["faults"].as_array().unwrap() {
        assert_eq!(f["code"], "attachment.seamStretch", "still welded at rest: {f}");
        assert_eq!(f["clip"], "swim");
        assert!(f["time"].as_f64().is_some());
    }
    for l in row["lods"].as_array().unwrap() { assert!(l["sharedTriangles"].as_u64().unwrap() > 0); }
}
