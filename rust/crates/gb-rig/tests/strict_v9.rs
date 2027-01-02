use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_rig::params::refuse;
use serde_json::json;

#[test]
fn nested_keys_are_refused_at_their_escaped_pointer() {
    for (recipe, path) in [
        (json!({"body":{"part":"spine_body","params":{"capz":true}}}), "/body/params/capz"),
        (json!({"motion":{"clips":{"0/a~b":{"stepp":1}}}}), "/motion/clips/0~1a~0b/stepp"),
        (json!({"clay":{"voxel":0.01,"smoothing":3,"weightFaloff":0.02}}), "/clay/weightFaloff"),
        (json!({"scale":{"measure":"length","metres":2}}), "/scale/metres"),
        (json!({"limbs":[{"uid":"tail","dynamics":{"freq":2,"dampning":0.3}}]}), "/limbs/0/dynamics/dampning"),
        (json!({"parts":[{"uid":"ear","part":"prims","params":{"dynamics":{"frequency":2}}}]}), "/parts/0/params/dynamics/frequency"),
        (json!({"sockets":[{"name":"grip","bone":"head","at":[0,0,0]},{"name":"grip","bon":"head"}]}), "/sockets/1/bon"),
        (json!({"skin":{"transfers":"connected"}}), "/skin/transfers"),
        (json!({"anatomy":{"check":[]}}), "/anatomy/check"),
        (json!({"expectations":{"clip":[]}}), "/expectations/clip"),
        (json!({"rig":{"spine":[{"sta/tion":0}]}}), "/rig/spine/0/sta~1tion"),
        (json!({"parts":[{"part":"prims","params":{"shapes":[{"type":"cone","lenght":1}]}}]}), "/parts/0/params/shapes/0/lenght"),
    ] {
        let err = refuse(&Recipe(recipe)).unwrap_err();
        let d = err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code, d.path.as_str()), ("recipe.unknownField", path));
        let key=path.rsplit('/').next().unwrap().replace("~1","/").replace("~0","~");
        assert_eq!(d.received,Some(json!(key)));
        assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!(key)));
    }
}

#[test]
fn dynamic_ids_are_valid_and_retired_controls_are_refused() {
    let recipe = json!({
        "rig": {"pivots": {"a/b": [0, 1, 2]}},
        "motion": {
            "clips": {
                "01": {
                    "from": "rest",
                    "length": 1,
                    "rootMotion": [[0, 0, 0, 0, 0], [1, 0, 0, 0.2, 0]],
                    "tracks": {"bone:tail_1.rotation": [[0, 0, 0, 0]]}
                }
            }
        }
    });
    refuse(&Recipe(recipe.clone())).unwrap();
    for (field, value, path) in [
        ("bell", json!(true), "/motion/bell"),
        ("locomotion", json!({}), "/motion/locomotion"),
    ] {
        let mut old = recipe.clone();
        old["motion"][field] = value;
        let err = refuse(&Recipe(old)).unwrap_err();
        let d = err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code, d.path.as_str()), ("recipe.unknownField", path));
        let key=path.rsplit('/').next().unwrap().replace("~1","/").replace("~0","~");
        assert_eq!(d.received,Some(json!(key)));
        assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!(key)));
    }
    let mut old = recipe;
    old["motion"]["clips"]["01"]["base"] = json!("walk");
    let err = refuse(&Recipe(old)).unwrap_err();
    let d = err.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!((d.code, d.path.as_str()), ("recipe.unknownField", "/motion/clips/01/base"));
}


#[test]
fn retired_schedule_names_its_escaped_clip_and_authored_migration() {
    let name = "old/~walk";
    // Recipe::load (the CLI entry path) validates before the rig's unknown-field pass.
    // The CLI/MCP integration test in recipe_motion_numeric_entry.rs covers the
    // same diagnostic through actual commands and verifies no output is built.
    let mut recipe = json!({"format":gb_core::recipe::FORMAT,"version":gb_core::recipe::VERSION,
        "body":{"part":"spine_body"},
        "spine":[{"id":"a","z":0,"y":0.2,"w":0.1,"h":0.1},{"id":"b","z":0.3,"y":0.2,"w":0.1,"h":0.1}],
        "motion":{"include":["idle"],"clips":{"idle":{"from":"rest","length":1,"tracks":{}}}}});
    Recipe::from_value(recipe.clone()).unwrap();
    recipe["motion"]["clips"][name]=json!({"supportSchedule":{"groups":[["foot.L"],["foot.R"]],"touchdownPhases":[0,0.5],"duty":0.7,"period":1,"stride":0.2}});
    let error=Recipe::from_value(recipe).unwrap_err();
    let d=error.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!(d.code,"motion.removedSupportSchedule");
    assert_eq!(d.id,name);
    assert_eq!(d.path,"/motion/clips/old~1~0walk/supportSchedule");
    assert_eq!(d.received,Some(json!({"groups":[["foot.L"],["foot.R"]],"touchdownPhases":[0,0.5],"duty":0.7,"period":1,"stride":0.2})));
    assert_eq!(d.allowed,json!({"not":{}}));
}
