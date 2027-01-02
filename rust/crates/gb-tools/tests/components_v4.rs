//! Reusable local components: the
//! slice swimmer's fin tree, with its web and claws, derived as a component
//! preset; applied to a different trunk through its declared dependencies
//! and a remap; copied a second time under a new root with renamed joint
//! IDs; its numeric inputs sampled as actual built points, with declared range warnings;
//! and found again by search.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const LODS: &str = "4000,1600,700";

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

fn p(path: &Path) -> &str { path.to_str().unwrap() }

/// A different trunk with no fin: a third station, and its stations and bend
/// bone named differently from the source.
fn destination() -> Value {
    let mut r = gb_tools::ops::new_recipe("Eel", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    let spine = r["spine"].as_array_mut().unwrap();
    spine.insert(1, json!({"id": "waist", "x": -0.2, "y": 0.6, "z": 0.05, "w": 0.15, "h": 0.17}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "flex", "station": "waist"}));
    // The destination deliberately bends its renamed middle station.
    for bone in ["pelvis","flex","chest"] {
        intent(&mut r,bone,swing([0.,0.,1.],[0.,1.,0.],50.,[-35.,35.]));
    }
    intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[-0.12,0.12],[-0.35,0.35]]}));
    r["motion"] = common::axial_slice_motion("flex");
    r
}

/// The diagnostic code and pointer of a failed command.
fn refused(args: &[&str]) -> (String, String) {
    let err = cli(args).expect_err("should fail");
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("no diagnostic: {err:#}"));
    (d.code.to_string(), d.path.clone())
}

fn build(recipe: &Path, out: &Path) -> Value {
    let r=gb_core::Recipe::from_value(read_json(recipe)).unwrap();
    let opts=gb_tools::BuildOptions{triangles:vec![4000,1600,700],..Default::default()};
    let b=gb_tools::build_asset(&r,&opts).unwrap();
    gb_tools::validate::ensure_valid(&b.report["validation"]).unwrap();
    std::fs::create_dir_all(out).unwrap();
    std::fs::write(out.join(format!("{}.glb",gb_tools::cmd::base_name(&r))),&b.glb).unwrap();
    // These tests deliberately inspect actual implied attachment geometry;
    // the normal build no longer scans implied connections.
    let views=gb_tools::pipeline::connection_views(&b.asset,&b.lods,opts.dense);
    let voxel=r.get("clay")["voxel"].as_f64().unwrap_or(0.008)*b.report["metersPerUnit"].as_f64().unwrap();
    let measurements=gb_tools::connections::report(&b.asset,&r,&views,&b.clips,&b.report["membranes"],voxel);
    let mut report=b.report;
    report["connections"]=measurements;
    report
}

/// The fin component with two inputs: the root's offset along the trunk and
/// branch A's spread.
fn component(tmp: &Path) -> (PathBuf, Value) {
    let source = save(tmp, "source.json", &slice_swimmer());
    let path = tmp.join("component-fin.json");
    cli(&["preset", "derive", "component", "fin", "--recipe", p(&source), "--out", p(&path)]).unwrap();
    let mut c = read_json(&path);
    c["summary"] = json!("branched pectoral fin with a web and a claw on branch A");
    c["function"] = json!("steer and grasp");
    c["inputs"] = json!({
        "forward": {"targets": ["/joints/0/at/2"], "units": "recipe", "range": [0.0, 0.2], "value": 0.15},
        "spread": {"targets": ["/joints/2/at/2"], "units": "recipe", "range": [0.03, 0.08], "value": 0.05}
    });
    (path, c)
}

#[test]
fn a_fin_component_moves_to_another_trunk_and_copies_under_a_new_root() {
    let tmp = scratch("v4-components");
    let (_, c) = component(&tmp);
    // The subtree, and the parts that hang from it: not the sail or plate.
    let ids: Vec<&str> = c["value"]["joints"].as_array().unwrap().iter().map(|j| j["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["fin", "fin_mid", "fin_a", "fin_b", "fin_a_tip", "fin_b_tip"]);
    let uids: Vec<&str> = c["value"]["parts"].as_array().unwrap().iter().map(|p| p["uid"].as_str().unwrap()).collect();
    assert_eq!(uids, ["web", "claw"]);
    assert_eq!(c["requires"], json!([
        {"kind": "bone", "id": "bend", "path": "/value/joints/0/parent"},
        {"kind": "station", "id": "mid", "path": "/value/joints/0/station"}]));

    // The destination names its bend bone and station differently.
    let dest = save(&tmp, "eel.json", &destination());
    let preset = save(&tmp, "fin.json", &c);
    let out = tmp.join("eel-fin.json");
    assert_eq!(refused(&["preset", "apply", p(&dest), p(&preset), "--out", p(&out)]), ("preset.missingDependency".into(), "/requires/0".into()));
    assert!(!out.exists());
    let mut mapped = c.clone();
    mapped["remap"] = json!({"bend": "flex", "mid": "waist"});
    let preset = save(&tmp, "fin-mapped.json", &mapped);
    let res = cli(&["preset", "apply", p(&dest), p(&preset), "--out", p(&out)]).unwrap();
    assert_eq!(res["warnings"], json!([]));
    let r = read_json(&out);
    assert_eq!(r["skeleton"]["joints"][0]["parent"], "flex");
    assert_eq!(r["skeleton"]["joints"][0]["station"], "waist");
    assert_eq!(r["skeleton"]["joints"][0]["at"][2], 0.15, "the input's value is applied");
    let report = build(&out, &tmp.join("eel-fin"));
    assert!(report["membranes"].as_array().unwrap().iter().all(|m| m["pass"] == true));
    assert_eq!(report["connections"]["failed"], json!([]));
    for side in ["_L", "_R"] {
        let claw: Vec<&Value> = report["connections"]["connections"].as_array().unwrap().iter().filter(|x| x["name"] == format!("claw{side}")).collect();
        assert_eq!(claw[0]["targets"], json!([format!("fin{side}")]));
    }

    // A second copy under a new root: every component ID that starts with
    // the root is renamed, the others are prefixed, and the copy's joints
    // are the first copy's moved by the forward offset.
    let second = tmp.join("eel-two-fins.json");
    let res = cli(&["preset", "apply", p(&out), p(&preset), "--uid", "pec", "--inputs", r#"{"forward": 0.0}"#, "--out", p(&second)]).unwrap();
    assert_eq!(res["warnings"], json!([]));
    let two = read_json(&second);
    let ids: Vec<&str> = two["skeleton"]["joints"].as_array().unwrap().iter().map(|j| j["id"].as_str().unwrap()).collect();
    assert_eq!(ids[6..], ["pec", "pec_mid", "pec_a", "pec_b", "pec_a_tip", "pec_b_tip"]);
    assert_eq!(two["skeleton"]["joints"][10]["socket"], "pec_claw");
    let parts: Vec<&Value> = two["parts"].as_array().unwrap().iter().filter(|p| p["uid"].as_str().unwrap().starts_with("pec")).collect();
    assert_eq!(parts.iter().map(|p| p["uid"].as_str().unwrap()).collect::<Vec<_>>(), ["pec_web", "pec_claw"]);
    assert_eq!(parts[0]["params"]["rails"][0][0]["joint"], "pec_mid");
    assert_eq!(parts[1]["mount"]["socket"], "pec_claw");
    let report = build(&second, &tmp.join("eel-two-fins"));
    assert!(report["membranes"].as_array().unwrap().iter().all(|m| m["pass"] == true));
    assert_eq!(report["connections"]["failed"], json!([]));
    let binds = glb_bind_positions(&tmp.join("eel-two-fins").join("eel.glb"));
    for side in ["_L", "_R"] {
        let shift = sub(binds[&format!("pec{side}")], binds[&format!("fin{side}")]);
        assert!(len(shift) > 0.1, "the copies are apart: {shift:?}");
        for j in ["mid", "a", "b", "a_tip", "b_tip"] {
            let d = sub(binds[&format!("pec_{j}{side}")], binds[&format!("fin_{j}{side}")]);
            assert!(len(sub(d, shift)) < 1e-4, "pec_{j}{side} moved {d:?}, the root {shift:?}");
        }
    }

    // Applying the same root twice, or a bad input, is refused and writes nothing.
    let again = tmp.join("again.json");
    let err = cli(&["preset", "apply", p(&out), p(&preset), "--out", p(&again)]).expect_err("duplicate root");
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap(); assert_eq!(d.code,"preset.duplicateJoint"); assert_eq!(d.path,"/joints"); assert_eq!(d.allowed["relation"],"joint identifiers do not collide with destination");
    assert_eq!(refused(&["preset", "apply", p(&dest), p(&preset), "--inputs", r#"{"reach": 1}"#, "--out", p(&again)]),
        ("preset.unknownInput".into(), "/inputs/reach".into()));
    let mut bad = mapped.clone();
    bad["inputs"]["spread"]["targets"] = json!(["/joints/9/at/2"]);
    let bad = save(&tmp, "bad.json", &bad);
    assert_eq!(refused(&["preset", "apply", p(&dest), p(&bad), "--out", p(&again)]), ("preset.invalidInput".into(), "/inputs/spread/targets/0".into()));
    assert!(!again.exists());
    // Outside the declared range before sampling: a warning, and the value.
    let wide = tmp.join("wide.json");
    let res = cli(&["preset", "apply", p(&dest), p(&preset), "--inputs", r#"{"spread": 0.1}"#, "--out", p(&wide)]).unwrap();
    assert_eq!(res["warnings"][0]["code"], "preset.outsideRange");
    assert_eq!(res["warnings"][0]["path"], "/inputs/spread");
    assert_eq!(res["warnings"][0]["received"].as_f64(),Some(0.1));assert!(res["warnings"][0]["allowed"]["maximum"].as_f64().unwrap()<0.1);
    assert_eq!(read_json(&wide)["skeleton"]["joints"][2]["at"][2], 0.1);
}

#[test]
fn sampling_records_actual_built_points_and_search_uses_declared_ranges() {
    let tmp = scratch("v4-components-sample");
    let (_, c) = component(&tmp);
    // Sample the second copy on a destination that already has the fin,
    // where forward = 0 lays the copy exactly onto the first.
    let mut dest = slice_swimmer();
    dest["parts"].as_array_mut().unwrap().retain(|p| p["uid"] != "plate");
    let dest = save(&tmp, "dest.json", &dest);
    let preset = save(&tmp, "fin.json", &c);
    let project = tmp.join("project");
    let presets = project.join(".globberator").join("presets");
    std::fs::create_dir_all(&presets).unwrap();
    let sampled = presets.join("component-fin.json");
    let renders = tmp.join("renders");
    let res = cli(&["preset", "sample", p(&dest), p(&preset), "--uid", "pec", "--lods", LODS, "--out", p(&sampled),
        "--renders", p(&renders), "--views", "top"]).unwrap();
    // One comparison sheet per sample, in the same view.
    for row in res["samples"].as_array().unwrap() {
        let sheet = PathBuf::from(row["renders"].as_str().unwrap_or_else(|| panic!("{row}")));
        assert!(sheet.is_file() && sheet.starts_with(&renders), "{row}");
        assert_eq!(sheet.parent().unwrap().file_name().unwrap().to_str().unwrap(),
            format!("{}={}", row["input"].as_str().unwrap(), row["value"].as_f64().unwrap()));
        assert_eq!(sheet.file_name().unwrap().to_str().unwrap(), "contact_sheet.png");
    }
    let forward=&res["inputs"]["forward"]["sampled"];
    let points=|input:&Value|input["points"].as_array().unwrap().iter()
        .map(|s|(s["value"].as_f64().unwrap(),s["built"].as_bool().unwrap())).collect::<Vec<_>>();
    assert_eq!(points(forward),[(0.0,true),(0.1,true),(0.2,true)],"{res}");
    assert_eq!(points(&res["inputs"]["spread"]["sampled"]),[(0.03,true),(0.055,true),(0.08,true)],"{res}");
    assert!(forward.get("range").is_none(),"samples must not imply that unmeasured in-between values were tested");
    for row in res["samples"].as_array().unwrap() {
        assert_eq!(row["built"],true,"{row}");
        assert!(row["lods"].as_array().is_some_and(|lods|lods.len()==3),"{row}");
        let measured=row["authoredContracts"]["violations"].as_array();
        if row["input"]=="forward" && row["value"]==0.0 {
            assert!(measured.is_some_and(|v|v.iter().any(|f|f["code"]=="connection.declared" &&
                f["detail"]["name"].as_str().is_some_and(|n|n.starts_with("pec_")))),"{row}");
            assert!(row.get("error").is_none(),"a measurable attachment observation is not a build error: {row}");
        } else {
            assert!(measured.is_none_or(|v|v.is_empty()),"{row}");
        }
        assert!(row.get("pass").is_none() && row.get("connections").is_none(),"no creative approval: {row}");
    }

    // The low sample puts the two copies at the same station and breaks
    // their explicitly declared weld. Preserve the actual geometric control
    // separately from the build result; it does not define a tested interval.
    let apply = |name:&str,value:f64| {
        let out=tmp.join(format!("{name}.json"));
        let inputs=json!({"forward":value}).to_string();
        let v=cli(&["preset","apply",p(&dest),p(&sampled),"--uid","pec","--inputs",&inputs,"--out",p(&out)]).unwrap();
        let recipe=gb_core::Recipe::from_value(read_json(&out)).unwrap();
        let a=gb_rig::assemble(&recipe,&Default::default()).unwrap();
        let root_distance=len(sub(a.bones[a.bone_index["pec_L"]].rest,a.bones[a.bone_index["fin_L"]].rest));
        (v,root_distance)
    };
    let (low,low_dist)=apply("low",0.);
    let (high,high_dist)=apply("high",0.2);
    assert!(low_dist<1e-5 && high_dist>0.15,"{low_dist} {high_dist}");
    assert_eq!(low["warnings"],json!([]));
    assert_eq!(high["warnings"],json!([]));
    let ok=apply("ok",0.12).0;
    assert_eq!(ok["warnings"],json!([]));
    let near=apply("near",0.05).0;
    assert_eq!(near["warnings"],json!([]),"within the declared range is not an unsampled warning");
    let outside=apply("outside",0.25).0;
    assert_eq!(outside["warnings"][0]["code"],"preset.outsideRange");
    assert_eq!(outside["warnings"][0]["path"],"/inputs/forward");

    // Search by term, provided socket and declared range.
    let search = |args: &[&str]| -> Vec<String> {
        let mut argv = vec!["preset", "search"];
        argv.extend_from_slice(args);
        argv.extend_from_slice(&["--project", p(&project)]);
        cli(&argv).unwrap()["results"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(search(&["pectoral"]), ["fin"]);
    assert_eq!(search(&["grasp", "--socket", "claw"]), ["fin"]);
    assert!(search(&["fin", "--socket", "hook"]).is_empty());
    assert_eq!(search(&["fin", "--fits", "forward=0.15"]), ["fin"]);
    assert_eq!(search(&["fin", "--fits", "forward=0.05"]), ["fin"]);
    assert!(search(&["fin", "--fits", "forward=0.25"]).is_empty());
}
