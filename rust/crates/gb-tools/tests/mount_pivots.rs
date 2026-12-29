//! Mount pivots must preserve exactly the selected owner, including mirrors.
mod common;
use common::*;
use gb_core::{diagnostic::Diagnostic, math::*, Recipe};
use serde_json::{json, Value};
use std::path::Path;

fn probe() -> Value {
    let limb = |uid: &str, a: &str, b: &str| json!({
        "uid": uid, "role": "leg", "mirror": true,
        "mount": {"bind":[a,b,0.5], "theta":-25, "depth":0.8},
        "segments":[[0.06,-0.26,-0.08],[0,-0.2,0.05]],
        "radii":[0.09,0.065,0.04], "rootBlend":0.07
    });
    let part = |uid: &str, t: f64| json!({
        "uid": uid, "part":"blob", "mirror":true,
        "mount":{"bind":["b","c",t],"theta":48,"depth":0.8},
        "params":{"bone":true,"radii":[0.10,0.12,0.15],"offset":[0.055,0.04,0.05],"blend":0.055}
    });
    json!({
        "format":"globberator.recipe","version":1,"name":"pivot_probe",
        "spine":[
            {"id":"a","z":-0.75,"y":0.5,"w":0.18,"h":0.20},
            {"id":"b","z":-0.25,"y":0.5,"w":0.18,"h":0.20},
            {"id":"c","z":0.25,"y":0.5,"w":0.18,"h":0.20},
            {"id":"d","z":0.75,"y":0.5,"w":0.18,"h":0.20}
        ],
        "body":{"part":"spine_body"},"clay":{"voxel":0.016,"weightFalloff":0.04},
        "limbs":[limb("arm","a","b"),limb("arm_back","c","d")],
        "parts":[part("plate",0.2),part("plate_back",0.8)]
    })
}

fn export(tmp: &Path, name: &str, recipe: &Value) -> (std::collections::BTreeMap<String,V3>, Value) {
    let recipe_path = tmp.join(format!("{name}.json"));
    write_json(&recipe_path, recipe);
    let out = tmp.join(name);
    cli(&["build", recipe_path.to_str().unwrap(), "--out", out.to_str().unwrap(), "--dense", "--no-anim"]).unwrap();
    (glb_bind_positions(&out.join("pivot_probe.glb")), read_json(&out.join("pivot_probe.report.json")))
}

#[test]
fn mount_keeps_only_its_own_roots_in_the_exported_glb() {
    let tmp = scratch("mount-pivots");
    let mut r = probe();
    let (base, report) = export(&tmp, "auto", &r);
    r["limbs"][0]["pivot"] = json!("mount");
    r["parts"][0]["pivot"] = json!("mount");
    let (locked, changed) = export(&tmp, "mount", &r);
    let rows = report["pivots"].as_array().unwrap();
    let kept = ["arm_0_L", "arm_0_R", "plate_L", "plate_R"];
    for bone in kept {
        let row = rows.iter().find(|v| v["bone"] == bone).unwrap();
        let from: V3 = serde_json::from_value(row["fromRecipe"].clone()).unwrap();
        let to: V3 = serde_json::from_value(row["toRecipe"].clone()).unwrap();
        let correction = sub(from,to);
        assert!(len(correction)>0.01, "control {bone} did not move enough");
        assert!(len(sub(sub(locked[bone],base[bone]),correction))<2e-6, "mount {bone} did not keep the authored pivot");
        assert!(!changed["pivots"].as_array().unwrap().iter().any(|v| v["bone"]==bone));
    }
    for bone in ["arm_back_0_L","arm_back_0_R","plate_back_L","plate_back_R"] {
        let row = rows.iter().find(|v| v["bone"] == bone).unwrap();
        assert!(row["shift"].as_f64().unwrap()>0.01, "control {bone} did not move enough");
        assert_eq!(changed["pivots"].as_array().unwrap().iter().find(|v| v["bone"]==bone).unwrap(), row);
    }
    for (name, p) in &base {
        if !kept.contains(&name.as_str()) {
            assert!(len(sub(*p,locked[name]))<2e-6, "unexpected pivot change for {name}");
        }
    }
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn invalid_pivot_modes_have_actionable_paths() {
    let tmp = scratch("invalid-mount-pivots");
    for kind in ["limbs", "parts"] {
        for bad in [json!("auto"),json!(true),json!(0),json!(null),json!({"mount":true})] {
            let mut r = probe();
            r[kind][0]["pivot"] = bad;
            let err = Recipe::from_value(r.clone()).err().unwrap();
            let d = err.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!(d.code,"recipe.invalidField");
            assert_eq!(d.path,format!("/{kind}/0/pivot"));
            let path = tmp.join("invalid.json");
            write_json(&path,&r);
            let out = tmp.join("out");
            let error = cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--dense"]).unwrap_err();
            let d = error.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!(d.code,"recipe.invalidField");
            assert_eq!(d.path,format!("/{kind}/0/pivot"));
            assert!(!out.exists(), "invalid recipe wrote output");
        }
    }
    std::fs::remove_dir_all(tmp).unwrap();
}
