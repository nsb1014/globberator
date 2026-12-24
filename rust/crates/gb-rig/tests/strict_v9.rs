use gb_core::{diagnostic::Diagnostic, Recipe};
use gb_rig::params::refuse;
use serde_json::json;

#[test]
fn nested_keys_are_refused_at_their_escaped_pointer() {
    for (recipe, path) in [
        (json!({"body":{"part":"spine_body","params":{"capz":true}}}), "/body/params/capz"),
        (json!({"motion":{"clips":{"0/a~b":{"style":{"stepp":1}}}}}), "/motion/clips/0~1a~0b/style/stepp"),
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
    }
}

#[test]
fn dynamic_ids_and_legacy_controls_are_valid() {
    let recipe = json!({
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
