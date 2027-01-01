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
        assert!(gb_tools::actions::to_argv(tool,&args).unwrap_err().to_string().contains("ao_rays"));
        let mut argv=gb_tools::actions::to_argv(tool,&json!({"recipe":"model.json","out":"built"})).unwrap();
        argv.extend(["--ao-rays".into(),"1024".into()]);
        assert!(gb_tools::actions::accept(&argv).is_ok(),"{argv:?}");
    }
    assert!(gb_game::bake::validate_ao_work(250_000,1024).is_ok());
    assert!(gb_game::bake::validate_ao_work(8_000_000,32).is_ok());
    let e=gb_game::bake::validate_ao_work(250_001,1024).unwrap_err().to_string();
    for actual in ["--ao-rays","1024","250001","256001024","256000000"] { assert!(e.contains(actual),"{e}"); }
    assert!(gb_game::bake::validate_ao_work(usize::MAX,1024).is_err());
    assert!(gb_game::lod::validate_texture_size(8192).is_ok());
    assert_eq!(gb_rig::asset::validate_smoothing(0.0,"clay.smoothing").unwrap(),0);
    assert_eq!(gb_rig::asset::validate_smoothing(100.0,"clay.smoothing").unwrap(),100);
    for (opts, key, actual, maximum) in [
        (BuildOptions { texture: 8193, ..Default::default() }, "--texture","8193","8192"),
        (BuildOptions { smoothing: Some(101), ..Default::default() }, "--smoothing","101","100"),
        (BuildOptions { ao_rays: 1025, ..Default::default() }, "--ao-rays","1025","1024"),
    ] {
        let err = gb_tools::build_asset(&recipe(), &opts).err().expect("must refuse unsafe build").to_string();
        assert!(err.contains(key)&&err.contains(actual)&&err.contains(maximum),"{err}");
    }

    let mut r = recipe();
    r.0["clay"]["smoothing"]=json!(1_000_000_000);
    let err = gb_rig::assemble(&r, &Default::default()).err().expect("recipe bypassed the smoothing guard").to_string();
    assert!(err.contains("clay.smoothing")&&err.contains("1000000000")&&err.contains("100"),"{err}");
    // CLI/library overrides retain their existing precedence over recipe values.
    let mut flags = Args::default();
    flags.kv.insert("smoothing".into(),vec!["0".into()]);
    assert_eq!(build_options(&flags).unwrap().smoothing,Some(0));
}
