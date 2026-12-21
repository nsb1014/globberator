//! Phase 9 compatibility matrix, lossy downgrade rejection, and literal-dot `apply` paths.
mod common;
use common::{cli, read_json, scratch, write_json};
use gb_core::diagnostic::Diagnostic;
use gb_render::scene::GlbAsset;
use serde_json::json;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn as_diag(err: anyhow::Error) -> Diagnostic {
    err.downcast::<Diagnostic>().unwrap_or_else(|e| panic!("expected Diagnostic, got {e:#}"))
}

#[test]
fn apply_targets_literal_dotted_keys_and_blocks_silent_split() {
    let dir = scratch("v9-apply-dotted");
    let base = dir.join("quad.json");
    cli(&["new", "--out", base.to_str().unwrap(), "--template", "quadruped"]).unwrap();
    let mut r = read_json(&base);
    r["motion"]["include"] = json!(["idle", "walk", "canter"]);
    r["motion"]["clips"] = json!({
        "canter": {
            "base": "run",
            "overlay": {
                "bone:tail_1.rotation": [[0, 0, 0, 0], [0.5, 0, 10, 0], [1, 0, 0, 0]]
            }
        }
    });
    let seeded = dir.join("seeded.json");
    write_json(&seeded, &r);

    let chain_val = json!({
        "keys": [[0, 10, 0, 0], [0.5, 4, 10, 0], [1, 10, 0, 0]],
        "chain": ["tail_2"],
        "delay": 0.08
    });

    // 1. Unescaped legacy dot-path must NOT silently create nested `bone:tail_1` -> `rotation`.
    let bad_ops = dir.join("bad_ops.json");
    write_json(&bad_ops, &json!([{"op": "set", "path": "motion.clips.canter.overlay.bone:tail_1.rotation", "value": chain_val}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), bad_ops.to_str().unwrap(), "--out", dir.join("bad_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("bone:tail_1.rotation"), "{err}");
    assert!(err.contains("/motion/clips/canter/overlay/bone:tail_1.rotation"), "{err}");
    assert!(!dir.join("bad_out.json").exists(), "rejected apply must not write output");

    // 1b. Also blocked when targeting a brand-new `overlay` that does not exist yet.
    let new_ov_bad = dir.join("new_ov_bad.json");
    write_json(&new_ov_bad, &json!([{"op": "set", "path": "motion.clips.walk.overlay.bone:neck1.rotation", "value": [[0, 0, 0, 0], [1, 0, 0, 0]]}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), new_ov_bad.to_str().unwrap(), "--out", dir.join("bad_out2.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("/motion/clips/walk/overlay/bone:neck1.rotation"), "{err}");

    // 2. JSON Pointer, escaped dot-path, and explicit segment array all mutate the exact literal key
    //    and report the canonical RFC 6901 pointer.
    for (tag, path) in [
        ("pointer", json!("/motion/clips/canter/overlay/bone:tail_1.rotation")),
        ("escaped", json!("motion.clips.canter.overlay.bone:tail_1\\.rotation")),
        ("array", json!(["motion", "clips", "canter", "overlay", "bone:tail_1.rotation"])),
    ] {
        let ops = dir.join(format!("ops_{tag}.json"));
        let out = dir.join(format!("out_{tag}.json"));
        write_json(&ops, &json!([{"op": "set", "path": path, "value": chain_val}]));
        let res = cli(&["apply", seeded.to_str().unwrap(), ops.to_str().unwrap(), "--out", out.to_str().unwrap()]).unwrap();
        assert_eq!(res["changes"][0]["pointer"], "/motion/clips/canter/overlay/bone:tail_1.rotation", "{tag}: {res}");
        assert!(res["changes"][0]["before"].is_array(), "{tag}: must replace existing track, not insert null: {res}");
        let edited = read_json(&out);
        let ov = edited["motion"]["clips"]["canter"]["overlay"].as_object().unwrap();
        assert!(ov.contains_key("bone:tail_1.rotation"), "{tag}: {ov:?}");
        assert!(!ov.contains_key("bone:tail_1"), "{tag}: must not create nested bone:tail_1: {ov:?}");
        assert_eq!(ov["bone:tail_1.rotation"], chain_val, "{tag}");
    }

    // 3. Regular dot-paths and uid-scoped paths keep working and include canonical `pointer`.
    let regular = dir.join("regular.json");
    write_json(&regular, &json!([{"op": "set", "uid": "snout", "path": "params.radii.2", "value": 0.12}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), regular.to_str().unwrap(), "--out", dir.join("out_regular.json").to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/parts/1/params/radii/2", "{res}");
}

#[test]
fn migration_idempotence_and_playback_parity_across_compatibility_matrix() {
    let dir = scratch("v9-compat-matrix");
    let root = repo_root();

    // Templates + partial draft + legacy showcases.
    let blank = dir.join("blank.json");
    let quad = dir.join("quad.json");
    cli(&["new", "--out", blank.to_str().unwrap(), "--template", "blank"]).unwrap();
    cli(&["new", "--out", quad.to_str().unwrap(), "--template", "quadruped"]).unwrap();
    let draft = dir.join("partial_draft.json");
    write_json(&draft, &json!({
        "format": "globberator3js.recipe",
        "version": 1,
        "name": "partial_draft",
        "spine": [
            {"id": "r0", "y": 0.5, "z": -0.3, "w": 0.12, "h": 0.14},
            {"id": "r1", "y": 0.5, "z": 0.3, "w": 0.12, "h": 0.14}
        ],
        "rig": {"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]},
        "body": {"part": "spine_body", "params": {}}
    }));

    let cases: Vec<(&str, PathBuf, bool)> = vec![
        ("blank", blank, true),
        ("partial_draft", draft, true),
        ("quadruped", quad.clone(), false),
        ("beagle", root.join("rust/examples/beagle/recipe.json"), false),
        ("moth", root.join("rust/examples/moth/recipe.json"), false),
        ("ray", root.join("rust/examples/ray/recipe.json"), false),
    ];

    for (name, src, straight_spine) in cases {
        let v2_a = dir.join(format!("{name}_v2_a.json"));
        let v2_b = dir.join(format!("{name}_v2_b.json"));
        let m1 = cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", v2_a.to_str().unwrap()]).unwrap();
        let m2 = cli(&["migrate", v2_a.to_str().unwrap(), "--to", "2", "--out", v2_b.to_str().unwrap()]).unwrap();
        assert_eq!(m2["unchanged"], true, "{name}: second migrate must report unchanged");
        assert_eq!(std::fs::read(&v2_a).unwrap(), std::fs::read(&v2_b).unwrap(), "{name}: migrating twice must be byte-identical");
        if straight_spine {
            assert_eq!(m1["moved"].as_array().unwrap().len(), 0, "{name}: straight spine must not move bones: {m1}");
        } else {
            assert!(m1["moved"].is_array() && m1["pinned"].is_array(), "{name}: migration reports moved and pinned explicitly");
        }
    }

    // Compare v1 vs migrated v2 exported GLB clip names, joint hierarchy, and bounded playback parity on quadruped.
    let v2_quad = dir.join("quadruped_v2_a.json");
    let b1 = cli(&["build", quad.to_str().unwrap(), "--out", dir.join("b_v1").to_str().unwrap(), "--lods", "3000", "--clips", "idle,walk"]).unwrap();
    let b2 = cli(&["build", v2_quad.to_str().unwrap(), "--out", dir.join("b_v2").to_str().unwrap(), "--lods", "3000", "--clips", "idle,walk"]).unwrap();
    let g1 = GlbAsset::load(&std::fs::read(b1["glb"].as_str().unwrap()).unwrap()).unwrap();
    let g2 = GlbAsset::load(&std::fs::read(b2["glb"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(g1.animation_names(), g2.animation_names(), "clip names must match across v1 and migrated v2");
    for clip in [None, Some("walk")] {
        for t in [0.0, 0.25] {
            let j1 = g1.joint_positions(clip, t).unwrap();
            let j2 = g2.joint_positions(clip, t).unwrap();
            assert_eq!(j1.len(), j2.len());
            for ((n1, p1), (n2, p2)) in j1.iter().zip(&j2) {
                assert_eq!(n1, n2);
                let d = ((p1[0] - p2[0]).powi(2) + (p1[1] - p2[1]).powi(2) + (p1[2] - p2[2]).powi(2)).sqrt();
                assert!(d < 0.02, "joint {n1} at {clip:?} t={t} drifted by {d}");
            }
        }
    }
    // Both v1 and migrated v2 pass motion audit cleanly on walk.
    let a1 = cli(&["motion", "audit", b1["glb"].as_str().unwrap(), "--clips", "walk"]).unwrap();
    let a2 = cli(&["motion", "audit", b2["glb"].as_str().unwrap(), "--clips", "walk"]).unwrap();
    assert_eq!(a1["clean"], true, "{a1}");
    assert_eq!(a2["clean"], true, "{a2}");
}

#[test]
fn lossy_downgrade_to_v1_is_rejected_with_incompatible_feature_paths() {
    let dir = scratch("v9-downgrade");
    let blank = dir.join("blank.json");
    cli(&["new", "--out", blank.to_str().unwrap(), "--template", "blank"]).unwrap();
    let blank_v2 = dir.join("blank_v2.json");
    cli(&["migrate", blank.to_str().unwrap(), "--to", "2", "--out", blank_v2.to_str().unwrap()]).unwrap();

    // Lossless downgrade succeeds when no v2-only features are used and no bones move.
    let blank_back = dir.join("blank_v1_back.json");
    let ok = cli(&["migrate", blank_v2.to_str().unwrap(), "--to", "1", "--out", blank_back.to_str().unwrap()]).unwrap();
    assert_eq!(ok["from"], 2);
    assert_eq!(ok["to"], 1);
    assert_eq!(read_json(&blank_back)["version"], 1);

    // Lossy downgrade: v2 station `x`/`roll`, `sculpt`, `volume` part.
    let mut lossy = read_json(&blank_v2);
    lossy["spine"][1]["x"] = json!(0.25);
    lossy["spine"][1]["roll"] = json!(15.0);
    lossy["sculpt"] = json!({"ops": []});
    lossy["parts"] = json!([{
        "uid": "crest",
        "part": "volume",
        "params": {
            "anchors": [{"bone": "pelvis", "at": [0, 0.1, 0]}, {"bone": "chest", "at": [0, 0.1, 0]}],
            "radius": 0.05
        }
    }]);
    let lossy_path = dir.join("lossy_v2.json");
    write_json(&lossy_path, &lossy);
    let out = dir.join("lossy_v1.json");
    let err = cli(&["migrate", lossy_path.to_str().unwrap(), "--to", "1", "--out", out.to_str().unwrap()]).unwrap_err();
    let d = as_diag(err);
    assert_eq!(d.code, "recipe.lossyDowngrade", "{d:?}");
    for expected in ["/spine/1/x", "/spine/1/roll", "/sculpt", "/parts/0/part"] {
        assert!(d.message.contains(expected), "missing {expected} in {}", d.message);
    }
    assert!(!out.exists(), "refused downgrade must not write output");
}
