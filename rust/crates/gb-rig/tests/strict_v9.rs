use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_rig::params::{refuse, warnings};
use serde_json::json;

#[test]
fn nested_diagnostics_are_versioned_warn_in_v1_and_escape_names() {
    for (mut recipe, path, v1_warns) in [
        (
            json!({"body":{"part":"spine_body","params":{"capz":true}}}),
            "/body/params/capz",
            true,
        ),
        (
            json!({"motion":{"clips":{"0/a~b":{"style":{"stepp":1}}}}}),
            "/motion/clips/0~1a~0b/style/stepp",
            true,
        ),
        (json!({"skin":{"transfers":"connected"}}), "/skin/transfers", true),
        (json!({"anatomy":{"check":[]}}), "/anatomy/check", true),
        (json!({"expectations":{"clip":[]}}), "/expectations/clip", true),
        (
            json!({"rig":{"spine":[{"sta/tion":0}]}}),
            "/rig/spine/0/sta~1tion",
            true,
        ),
        (
            json!({"parts":[{"part":"prims","params":{"shapes":[{"type":"cone","lenght":1}]}}]}),
            "/parts/0/params/shapes/0/lenght",
            false,
        ),
    ] {
        recipe["version"] = json!(1);
        if !v1_warns {
            // Shape keys were always refused, in every version.
            let err = refuse(&Recipe(recipe.clone())).unwrap_err();
            assert_eq!(err.downcast_ref::<Diagnostic>().unwrap().path, path);
        } else {
            refuse(&Recipe(recipe.clone())).unwrap();
            let w = warnings(&recipe);
            assert!(
                w.iter().any(|d| d.code == "recipe.ignoredField" && d.path == path),
                "expected v1 warning at {path}, got {w:?}"
            );
        }
        recipe["version"] = json!(2);
        assert!(warnings(&recipe).is_empty(), "v2 must refuse rather than warn");
        let err = refuse(&Recipe(recipe)).unwrap_err();
        assert_eq!(err.downcast_ref::<Diagnostic>().unwrap().path, path);
    }
}

#[test]
fn dynamic_ids_and_legacy_controls_are_valid() {
    let recipe = json!({
        "version": 2,
        "rig": {"pivots": {"a/b": [0, 1, 2]}},
        "motion": {
            "bell": true,
            "clips": {
                "01": {
                    "base": "walk",
                    "overlay": {"bone:tail_1.rotation": [[0, 0, 0, 0]]},
                    "style": {"offsets": {"foot.R": {"walk": 0.5}}}
                }
            }
        }
    });
    refuse(&Recipe(recipe)).unwrap();
}
