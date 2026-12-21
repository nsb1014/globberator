use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_rig::params::refuse;
use serde_json::json;

#[test]
fn nested_diagnostics_are_versioned_and_escape_names() {
    for (mut recipe, path) in [
        (
            json!({"body":{"part":"spine_body","params":{"capz":true}}}),
            "/body/params/capz",
        ),
        (
            json!({"motion":{"clips":{"0/a~b":{"style":{"stepp":1}}}}}),
            "/motion/clips/0~1a~0b/style/stepp",
        ),
        (json!({"skin":{"transfers":"connected"}}), "/skin/transfers"),
        (json!({"anatomy":{"check":[]}}), "/anatomy/check"),
        (json!({"expectations":{"clip":[]}}), "/expectations/clip"),
        (
            json!({"rig":{"spine":[{"sta/tion":0}]}}),
            "/rig/spine/0/sta~1tion",
        ),
        (
            json!({"parts":[{"part":"unicorn_spiral_horn","params":{"length":{"x":1}}}]}),
            "/parts/0/params/length",
        ),
    ] {
        recipe["version"] = json!(1);
        refuse(&Recipe(recipe.clone())).unwrap();
        recipe["version"] = json!(2);
        let err = refuse(&Recipe(recipe)).unwrap_err();
        assert_eq!(err.downcast_ref::<Diagnostic>().unwrap().path, path);
    }
}

#[test]
fn dynamic_ids_and_legacy_controls_are_valid() {
    let recipe = json!({"version":2,"rig":{"pivots":{"a/b":[0,1,2]}},
        "motion":{"clips":{"01":{"base":"walk","overlay":{"bone:tail_1.rotation":[[0,0,0,0]]},
        "style":{"offsets":{"foot.R":{"walk":0.5}}}}}}});
    refuse(&Recipe(recipe)).unwrap();
}
