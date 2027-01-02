//! Confirm resource limits without allocating a maximum-size texture or render.
use gb_core::Recipe;
use gb_tools::{BuildOptions, cmd::{Args, build_options}};
use serde_json::json;

fn recipe() -> Recipe {
    Recipe::from_value(gb_tools::ops::new_recipe("resource limits", "blank").unwrap()).unwrap()
}

#[test]
fn numeric_boundaries_are_checked_before_library_build() {
    let flags = Args::parse(&["--texture".into(), "8192".into(), "--smoothing".into(), "100".into(), "--ao-rays".into(), "1024".into()]);
    let opts = build_options(&flags).unwrap();
    assert_eq!(opts.texture,8192);
    assert_eq!(opts.smoothing,Some(100));
    assert_eq!(opts.ao_rays,1024);
    for tool in ["build","keep"] {
        // Accepted on the command line, never offered by the server.
        let args=json!({"recipe":"model.json","out":"built","ao_rays":1024});
        let e=gb_tools::actions::to_argv(tool,&args).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("argument.unknown","/ao_rays"));
        assert_eq!(d.received,Some(json!("ao_rays")));
        let allowed=d.allowed["enum"].as_array().unwrap();
        assert!(allowed.contains(&json!("out")));
        assert!(!allowed.contains(&json!("ao_rays")));
        let mut argv=gb_tools::actions::to_argv(tool,&json!({"recipe":"model.json","out":"built"})).unwrap();
        argv.extend(["--ao-rays".into(),"1024".into()]);
        assert!(gb_tools::actions::accept(&argv).is_ok(),"{argv:?}");
    }
    assert!(gb_game::bake::validate_ao_work(250_000,1024).is_ok());
    assert!(gb_game::bake::validate_ao_work(8_000_000,32).is_ok());
    let e=gb_game::bake::validate_ao_work(250_001,1024).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("build.aoWorkBudget","--ao-rays"));
    assert_eq!(d.received,Some(json!({"rays":1024,"vertices":250001,"evaluations":256001024})));
    assert_eq!(d.allowed["evaluations"]["maximum"],256000000);
    assert!(gb_game::bake::validate_ao_work(usize::MAX,1024).is_err());
    assert!(gb_game::lod::validate_texture_size(8192).is_ok());
    assert_eq!(gb_rig::asset::validate_smoothing(0.0,"clay.smoothing").unwrap(),0);
    assert_eq!(gb_rig::asset::validate_smoothing(100.0,"clay.smoothing").unwrap(),100);
    for (opts,code,key,actual,maximum) in [
        (BuildOptions { texture:8193,..Default::default() },"build.textureRange","--texture",json!(8193),8192),
        (BuildOptions { smoothing:Some(101),..Default::default() },"rig.smoothingLimit","--smoothing",json!(101.0),100),
        (BuildOptions { ao_rays:1025,..Default::default() },"build.aoRaysRange","--ao-rays",json!(1025),1024),
    ] {
        let err=gb_tools::build_asset(&recipe(),&opts).err().expect("must refuse unsafe build");
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),(code,key));
        assert_eq!(d.received.as_ref().unwrap().as_f64(),actual.as_f64());
        assert_eq!(d.allowed["maximum"],maximum);
    }

    let mut r = recipe();
    r.0["clay"]["smoothing"]=json!(1_000_000_000);
    let err=gb_rig::assemble(&r,&Default::default()).err().expect("recipe bypassed the smoothing guard");
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("rig.smoothingLimit","/clay/smoothing"));
    assert_eq!(d.received.as_ref().unwrap().as_f64(),Some(1000000000.0));
    assert_eq!(d.allowed["maximum"],100);
    // CLI/library overrides retain their existing precedence over recipe values.
    let mut flags = Args::default();
    flags.kv.insert("smoothing".into(),vec!["0".into()]);
    assert_eq!(build_options(&flags).unwrap().smoothing,Some(0));
}
