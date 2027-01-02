//! #261: ordinary coarse preview may retry one empty independent shell at
//! the authored resolution. It must never drop a shape or override a voxel.
use gb_core::Recipe;
use gb_rig::{assemble, asset::EmptyIndependentSurface, AssembleOptions};
use gb_tools::{build_asset, BuildOptions, try_edit::{Bench, TryArgs, watch}};
use serde_json::{json, Value};

fn thin() -> Value {
    let mut r = gb_tools::ops::new_recipe("thin", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["clay"]["detail"] = json!({"thin":{"on":"thin","voxel":0.005}});
    r["parts"] = json!([{"uid":"thin","part":"prims","surface":"independent",
        "mount":{"bind":["r0","r1",0.5],"theta":90,"depth":1,"frame":"world"},
        "params":{"offset":[0,0.08,0],"blend":0,
            "shapes":[{"type":"sweep","path":[[0,0,0],[0,0.2,0]],"r":0.004}]}}]);
    r
}
fn args() -> TryArgs { TryArgs { views: vec!["side".into()], width:240, height:160, ..Default::default() } }
fn typed<T>(r: anyhow::Result<T>) -> EmptyIndependentSurface {
    let e = r.err().expect("the surface must be empty at this size");
    e.downcast::<EmptyIndependentSurface>().unwrap_or_else(|e| panic!("expected the typed empty surface error, got {e:#}"))
}

#[test]
fn default_try_retries_once_but_build_and_explicit_sizes_do_not() {
    let r = thin();
    let recipe = Recipe::from_value(r.clone()).unwrap();
    let e = typed(assemble(&recipe, &AssembleOptions { voxel:Some(0.04), ..Default::default() }));
    assert_eq!((e.name.as_str(), e.voxel, e.finest_voxel), ("thin",0.04,0.01));
    let built = build_asset(&recipe, &BuildOptions { dense:true, anim:false, ..Default::default() }).unwrap();
    let surfaces = built.asset.report["independentSurfaces"].as_array().unwrap();
    let thin = surfaces.iter().find(|s| s["name"] == "thin").unwrap();
    assert!(thin["triangles"].as_u64().unwrap() > 0);
    let fine = Bench::default().draw(None, &r, &args(), true).unwrap();
    assert!(fine.report["normalRetry"].is_null());
    let retried = Bench::default().draw(None, &r, &args(), false).unwrap();
    assert_eq!(retried.report["voxel"], 0.02);
    assert_eq!(retried.report["normalRetry"]["surface"], "thin");
    assert_eq!(retried.report["normalRetry"]["coarseVoxel"], 0.04);
    assert_eq!(retried.report["normalRetry"]["coarseFinestVoxel"], 0.01);
    assert!(retried.sheet.px == fine.sheet.px, "retry must draw normal clay, not skip the thin piece");
    let e = typed(Bench::default().draw(None, &r, &TryArgs { voxel:Some(0.04), ..args() }, false));
    assert_eq!((e.voxel,e.finest_voxel),(0.04,0.01));
    let e = typed(build_asset(&recipe, &BuildOptions { voxel:Some(0.04), dense:true, anim:false, ..Default::default() }));
    assert_eq!((e.voxel,e.finest_voxel),(0.04,0.01));

    // With no detail, normal clay is still too coarse; do not keep a
    // partial result or loop, and give the actual normal sampling sizes.
    let mut too_thin = r.clone();
    too_thin["clay"].as_object_mut().unwrap().shift_remove("detail");
    let e = typed(Bench::default().draw(None, &too_thin, &args(), false));
    assert_eq!((e.voxel,e.finest_voxel),(0.02,0.02));
    let e = typed(Bench::default().draw(None, &too_thin, &args(), true));
    assert_eq!((e.voxel,e.finest_voxel),(0.02,0.02));
    // An ordinary malformed shape is still an error, not a retry trigger.
    let mut invalid = r.clone();
    invalid["parts"][0]["params"]["shapes"][0]["type"] = json!("not_a_shape");
    let e = Bench::default().draw(None, &invalid, &args(), false).err().unwrap();
    assert!(e.downcast_ref::<EmptyIndependentSurface>().is_none());
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"prims.sweepOnlyField");assert!(d.path.ends_with("/path"));assert_eq!(d.allowed["requiresType"],"sweep");
}

#[test]
fn a_comparison_retries_both_versions_at_normal_size() {
    let mut before = thin();
    before["motion"]["clips"]["idle"] = json!({"length":1,"loop":true,"ground":false,"tracks":{}});
    let mut after = before.clone();
    after["parts"][0]["params"]["shapes"][0]["r"] = json!(0.025);
    let a = TryArgs { clip:Some("idle".into()), frames:2, ..args() };
    let fine = Bench::default().draw(Some(&before), &after, &a, true).unwrap();
    let retried = Bench::default().draw(Some(&before), &after, &a, false).unwrap();
    assert_eq!(retried.report["normalRetry"]["surface"], "thin");
    assert_eq!(retried.report["voxel"], 0.02);
    assert!(retried.report["changedPixels"].is_object());
    assert!(retried.sheet.px == fine.sheet.px);
}

#[test]
fn watch_does_not_redraw_a_sheet_already_retried_at_normal_size() {
    let root = std::env::temp_dir().join(format!("gb-watch-thin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("r.json");
    let r = thin();
    std::fs::write(&path, r.to_string()).unwrap();
    let mut next = r.clone();
    // Only motion changes, so the normal-size creature remains in the bench.
    next["motion"]["clips"]["idle"] = json!({"length":1,"loop":true,"ground":false,"tracks":{}});
    let mut seen = vec![];
    let mut writer = None;
    let end = watch(&path, &root.join("tries"), &args(), false, false, &mut |v| {
        seen.push(v.clone());
        if seen.len() == 1 {
            assert_eq!(v["voxel"],0.02);
            assert_eq!(v["normalRetry"]["surface"],"thin");
            // Wait longer than watch's replacement interval. No replacement
            // should arrive before this new save.
            let p = path.clone();
            let text = next.to_string();
            writer = Some(std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                let tmp = p.with_extension("new");
                std::fs::write(&tmp,text).unwrap();
                std::fs::rename(tmp,p).unwrap();
            }));
            Ok(())
        } else { anyhow::bail!("done"); }
    });
    writer.unwrap().join().unwrap();
    assert_eq!(end.unwrap_err().to_string(),"done");
    assert_eq!(seen.len(),2);
    assert_eq!(seen[1]["try"],2, "no duplicate normal replacement: {seen:?}");
    assert_eq!(seen[1]["voxel"],0.02);
    assert_eq!(seen[1]["reusedCreature"],true);
    assert!(seen[1]["replaces"].is_null());
    assert!(seen[1]["normalRetry"].is_null());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn try_command_saves_the_normal_retry_and_respects_a_voxel_override() {
    let root = std::env::temp_dir().join(format!("gb-try-thin-command-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("r.json");
    std::fs::write(&path, thin().to_string()).unwrap();
    let argv = ["try",path.to_str().unwrap(),"--views","side","--size","240x160"].map(String::from);
    let report = gb_tools::cmd::dispatch(&argv).unwrap();
    assert_eq!(report["voxel"],0.02);
    assert_eq!(report["normalRetry"]["surface"],"thin");
    assert!(std::path::Path::new(report["sheet"].as_str().unwrap()).is_file());
    let mut explicit = argv.to_vec();
    explicit.extend(["--voxel".into(),"0.04".into()]);
    let e = typed(gb_tools::cmd::dispatch(&explicit));
    assert_eq!((e.voxel,e.finest_voxel),(0.04,0.01));
    assert_eq!(std::fs::read_dir(root.join("tries")).unwrap().count(),1, "a failed explicit draw must not save a result");
    std::fs::remove_dir_all(root).unwrap();
}
