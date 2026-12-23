//! Phase 9 compatibility matrix, lossy downgrade rejection, literal-dot `apply` paths,
//! and exact-target packaging checks.
mod common;
use common::{cli, read_json, scratch, write_json};
use gb_core::diagnostic::Diagnostic;
use gb_core::math::{dot, len, norm, sub};
use gb_render::scene::{GlbAsset, JointTransform};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn as_diag(err: anyhow::Error) -> Diagnostic {
    err.downcast::<Diagnostic>().unwrap_or_else(|e| panic!("expected Diagnostic, got {e:#}"))
}

/// Extract `(node_name -> parent_node_name)` for every skeleton/socket joint in a GLB.
fn joint_hierarchy(glb: &GlbAsset) -> BTreeMap<String, Option<String>> {
    let nodes = glb.glb.json["nodes"].as_array().unwrap();
    let mut parent: BTreeMap<usize, usize> = BTreeMap::new();
    for (pi, node) in nodes.iter().enumerate() {
        for c in node["children"].as_array().into_iter().flatten() {
            if let Some(ci) = c.as_u64() { parent.insert(ci as usize, pi); }
        }
    }
    let skin_joints: Vec<usize> = glb.glb.json["skins"][0]["joints"].as_array().unwrap()
        .iter().map(|v| v.as_u64().unwrap() as usize).collect();
    skin_joints.into_iter().map(|ji| {
        let name = nodes[ji]["name"].as_str().unwrap().to_owned();
        let p = parent.get(&ji).and_then(|&pi| nodes[pi]["name"].as_str().map(str::to_owned));
        (name, p)
    }).collect()
}

/// Per-bone normalized influence weight share on LOD 0 from all four `JOINTS_0` / `WEIGHTS_0` slots.
fn lod0_skin_weight_shares(glb: &GlbAsset) -> BTreeMap<String, f64> {
    let j = &glb.glb.json;
    let joints: Vec<String> = j["skins"][0]["joints"].as_array().unwrap()
        .iter().map(|x| j["nodes"][x.as_u64().unwrap() as usize]["name"].as_str().unwrap().to_owned()).collect();
    let mesh_idx = j["nodes"][glb.mesh_nodes()[0].0]["mesh"].as_u64().unwrap() as usize;
    let prim = &j["meshes"][mesh_idx]["primitives"][0];
    let (js, _) = glb.glb.read(prim["attributes"]["JOINTS_0"].as_u64().unwrap() as usize).unwrap();
    let (ws, _) = glb.glb.read(prim["attributes"]["WEIGHTS_0"].as_u64().unwrap() as usize).unwrap();
    let n_verts = (js.len() / 4).max(1) as f64;
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for v in 0..js.len() / 4 {
        for slot in 0..4 {
            let w = ws[4 * v + slot];
            if w > 0.0 {
                *totals.entry(joints[js[4 * v + slot] as usize].clone()).or_default() += w / n_verts;
            }
        }
    }
    totals
}

fn check_weight_share_parity(
    a: &BTreeMap<String, f64>,
    b: &BTreeMap<String, f64>,
    max_delta: f64,
) -> Result<(), String> {
    let ka: Vec<&String> = a.keys().collect();
    let kb: Vec<&String> = b.keys().collect();
    if ka != kb {
        return Err(format!("weighted bone sets differ: {ka:?} vs {kb:?}"));
    }
    for (bone, &wa) in a {
        let wb = b[bone];
        let diff = (wa - wb).abs();
        if diff > max_delta {
            return Err(format!("bone {bone} weight share shifted by {diff:.5} ({wa:.5} vs {wb:.5}, limit {max_delta})"));
        }
    }
    Ok(())
}

fn check_joint_transform_parity(
    a: &[JointTransform],
    b: &[JointTransform],
    max_pos_delta: f64,
    max_basis_deg: f64,
) -> Result<(), String> {
    if a.len() != b.len() {
        return Err(format!("joint transform count mismatch: {} vs {}", a.len(), b.len()));
    }
    for (ja, jb) in a.iter().zip(b) {
        if ja.name != jb.name {
            return Err(format!("joint order mismatch: {} vs {}", ja.name, jb.name));
        }
        let d = len(sub(ja.position, jb.position));
        if d > max_pos_delta {
            return Err(format!("joint {} position drifted by {d:.6} m (limit {max_pos_delta})", ja.name));
        }
        for (axis_idx, (ua, ub)) in ja.basis.into_iter().zip(jb.basis).enumerate() {
            if len(ua) > 1e-8 && len(ub) > 1e-8 {
                let deg = dot(norm(ua), norm(ub)).clamp(-1.0, 1.0).acos().to_degrees();
                if deg > max_basis_deg {
                    return Err(format!("joint {} basis axis {axis_idx} rotated by {deg:.3} deg (limit {max_basis_deg})", ja.name));
                }
            }
        }
    }
    Ok(())
}

fn assert_glb_migration_parity(
    dir: &Path,
    tag: &str,
    v1: &Path,
    v2: &Path,
    lods: &str,
    clips: &str,
    sample_clip: &str,
    max_joint_delta: f64,
    max_basis_deg: f64,
    max_weight_delta: f64,
) {
    let b1 = cli(&["build", v1.to_str().unwrap(), "--out", dir.join(format!("{tag}_v1")).to_str().unwrap(), "--lods", lods, "--clips", clips]).unwrap();
    let b2 = cli(&["build", v2.to_str().unwrap(), "--out", dir.join(format!("{tag}_v2")).to_str().unwrap(), "--lods", lods, "--clips", clips]).unwrap();
    let g1 = GlbAsset::load(&std::fs::read(b1["glb"].as_str().unwrap()).unwrap()).unwrap();
    let g2 = GlbAsset::load(&std::fs::read(b2["glb"].as_str().unwrap()).unwrap()).unwrap();

    // Clip names, full joint parent hierarchy, and socket set must match identically.
    assert_eq!(g1.animation_names(), g2.animation_names(), "{tag}: clip names differ");
    let h1 = joint_hierarchy(&g1);
    let h2 = joint_hierarchy(&g2);
    assert_eq!(h1, h2, "{tag}: joint parent hierarchy differs");

    // Per-bone LOD0 influence weight shares must stay within tolerance.
    let w1 = lod0_skin_weight_shares(&g1);
    let w2 = lod0_skin_weight_shares(&g2);
    check_weight_share_parity(&w1, &w2, max_weight_delta).unwrap_or_else(|e| panic!("{tag}: {e}"));

    // Joint and socket world positions AND 3x3 orientation bases stay within documented tolerances.
    for clip in [None, Some(sample_clip)] {
        for t in [0.0, 0.25] {
            let t1 = g1.joint_transforms(clip, t).unwrap();
            let t2 = g2.joint_transforms(clip, t).unwrap();
            check_joint_transform_parity(&t1, &t2, max_joint_delta, max_basis_deg)
                .unwrap_or_else(|e| panic!("{tag} at {clip:?} t={t}: {e}"));
        }
    }

    // Motion audit clean on both, with matching support stance windows.
    let a1 = cli(&["motion", "audit", b1["glb"].as_str().unwrap(), "--clips", sample_clip]).unwrap();
    let a2 = cli(&["motion", "audit", b2["glb"].as_str().unwrap(), "--clips", sample_clip]).unwrap();
    assert_eq!(a1["clean"], true, "{tag} v1 audit: {a1}");
    assert_eq!(a2["clean"], true, "{tag} v2 audit: {a2}");
    let s1 = a1["clips"][0]["supports"].as_object().unwrap();
    let s2 = a2["clips"][0]["supports"].as_object().unwrap();
    assert_eq!(s1.keys().collect::<Vec<_>>(), s2.keys().collect::<Vec<_>>(), "{tag}: support keys differ");
    for (k, v) in s1 {
        assert_eq!(v["stanceWindows"], s2[k]["stanceWindows"], "{tag}: stanceWindows differ for {k}");
    }
}

#[test]
fn apply_targets_literal_dotted_keys_and_blocks_silent_split() {
    let dir = scratch("v9-apply-dotted");
    let base = dir.join("quad.json");
    write_json(&base, &gb_tools::ops::legacy_quadruped_fixture("Creature"));
    let mut r = read_json(&base);
    r["motion"]["include"] = json!(["idle", "walk", "canter"]);
    r["motion"]["clips"] = json!({
        "canter": {
            "base": "run",
            "overlay": {
                "bone:tail_1.rotation": [[0, 0, 0, 0], [0.5, 0, 10, 0], [1, 0, 0, 0]],
                // Pre-existing stray nested key left by older buggy dot-splitting:
                "bone:tail_1": {"rotation": [[0, 0, 0, 0], [1, 0, 0, 0]]}
            }
        },
        "walk.fast": {
            "base": "walk",
            "overlay": {
                "bone:tail_1.rotation": [[0, 0, 0, 0], [1, 0, 0, 0]]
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

    // 1. Unescaped legacy dot-path must be blocked EVEN when stray nested `bone:tail_1` already exists.
    let bad_ops = dir.join("bad_ops.json");
    write_json(&bad_ops, &json!([{"op": "set", "path": "motion.clips.canter.overlay.bone:tail_1.rotation", "value": chain_val}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), bad_ops.to_str().unwrap(), "--out", dir.join("bad_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("bone:tail_1.rotation"), "{err}");
    assert!(err.contains("/motion/clips/canter/overlay/bone:tail_1.rotation"), "{err}");
    assert!(!dir.join("bad_out.json").exists(), "rejected apply must not write output");

    // 1b. Mixed dot-path (earlier clip dot escaped, later track dot unescaped) MUST STILL be blocked.
    let mixed_bad = dir.join("mixed_bad.json");
    write_json(&mixed_bad, &json!([{"op": "set", "path": "motion.clips.walk\\.fast.overlay.bone:tail_1.rotation", "value": chain_val}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), mixed_bad.to_str().unwrap(), "--out", dir.join("mixed_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("/motion/clips/walk.fast/overlay/bone:tail_1.rotation"), "{err}");
    assert!(!dir.join("mixed_out.json").exists());

    // 1c. Mixed dot-path with BOTH dots escaped succeeds cleanly.
    let mixed_ok = dir.join("mixed_ok.json");
    let mixed_ok_out = dir.join("mixed_ok_out.json");
    write_json(&mixed_ok, &json!([{"op": "set", "path": "motion.clips.walk\\.fast.overlay.bone:tail_1\\.rotation", "value": chain_val}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), mixed_ok.to_str().unwrap(), "--out", mixed_ok_out.to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/motion/clips/walk.fast/overlay/bone:tail_1.rotation", "{res}");
    assert_eq!(read_json(&mixed_ok_out)["motion"]["clips"]["walk.fast"]["overlay"]["bone:tail_1.rotation"], chain_val);

    // 1d. Also blocked when targeting a brand-new `overlay` that does not exist yet.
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
        assert_eq!(ov["bone:tail_1.rotation"], chain_val, "{tag}");
    }

    // 3. Regular dot-paths and uid-scoped paths keep working and include canonical `pointer`.
    let regular = dir.join("regular.json");
    write_json(&regular, &json!([{"op": "set", "uid": "snout", "path": "params.radii.2", "value": 0.12}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), regular.to_str().unwrap(), "--out", dir.join("out_regular.json").to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/parts/1/params/radii/2", "{res}");
}

#[test]
fn json_pointer_round_trips_numeric_object_keys_and_validates_array_indices_and_escapes() {
    let dir = scratch("v9-pointer-roundtrip");
    let base = dir.join("quad.json");
    write_json(&base, &gb_tools::ops::legacy_quadruped_fixture("Creature"));
    // Baseline intentionally has NO `motion.clips` key so creation + replay on the same baseline are both tested.
    let mut r = read_json(&base);
    r["motion"].as_object_mut().unwrap().remove("clips");
    let seeded = dir.join("seeded.json");
    write_json(&seeded, &r);

    // 1. Numeric object keys ("01" and "0") created via segment array on a baseline WITHOUT `motion.clips`
    //    emit pointers that replay identically on BOTH the same baseline (creation) and the edited file (update).
    for key in ["01", "0"] {
        let create_ops = dir.join(format!("create_{key}.json"));
        let step1 = dir.join(format!("step1_{key}.json"));
        write_json(&create_ops, &json!([{"op": "set", "path": ["motion", "clips", key, "base"], "value": "walk"}]));
        let res1 = cli(&["apply", seeded.to_str().unwrap(), create_ops.to_str().unwrap(), "--out", step1.to_str().unwrap()]).unwrap();
        let ptr = res1["changes"][0]["pointer"].as_str().unwrap();
        assert_eq!(ptr, format!("/motion/clips/{key}/base"));
        assert!(read_json(&step1)["motion"]["clips"].is_object(), "segment array must create clips object");
        assert_eq!(read_json(&step1)["motion"]["clips"][key]["base"], "walk");

        // Replay the emitted pointer on the SAME baseline (missing `motion.clips`): must create an Object, not an Array.
        let replay_same_ops = dir.join(format!("replay_same_{key}.json"));
        let step1_replay = dir.join(format!("step1_replay_{key}.json"));
        write_json(&replay_same_ops, &json!([{"op": "set", "path": ptr, "value": "walk"}]));
        let res_same = cli(&["apply", seeded.to_str().unwrap(), replay_same_ops.to_str().unwrap(), "--out", step1_replay.to_str().unwrap()]).unwrap();
        assert_eq!(res_same["changes"][0]["pointer"], ptr);
        assert!(read_json(&step1_replay)["motion"]["clips"].is_object(), "replaying {ptr} on missing motion.clips must create an object");
        assert_eq!(read_json(&step1_replay), read_json(&step1));

        // Replay the reported pointer on the already-created recipe to update the existing numeric key.
        let replay_ops = dir.join(format!("replay_{key}.json"));
        let step2 = dir.join(format!("step2_{key}.json"));
        write_json(&replay_ops, &json!([{"op": "set", "path": ptr, "value": "trot"}]));
        let res2 = cli(&["apply", step1.to_str().unwrap(), replay_ops.to_str().unwrap(), "--out", step2.to_str().unwrap()]).unwrap();
        assert_eq!(res2["changes"][0]["pointer"], ptr);
        assert_eq!(res2["changes"][0]["before"], "walk");
        assert_eq!(read_json(&step2)["motion"]["clips"][key]["base"], "trot");
    }

    // 1b. Ambiguous missing parent outside the known recipe schema must be rejected with guidance instead of guessing.
    let ambig_ops = dir.join("ambig.json");
    write_json(&ambig_ops, &json!([{"op": "set", "path": "/custom_meta/unknown_bag/0/x", "value": 1}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), ambig_ops.to_str().unwrap(), "--out", dir.join("ambig_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("ambiguous missing parent"), "{err}");
    assert!(err.contains("/custom_meta/unknown_bag"), "{err}");
    assert!(!dir.join("ambig_out.json").exists());

    // 2. Normal array index via JSON Pointer works, while non-canonical leading-zero index ("01") fails on an array.
    let ok_arr = dir.join("ok_arr.json");
    write_json(&ok_arr, &json!([{"op": "set", "path": "/parts/1/params/radii/2", "value": 0.12}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), ok_arr.to_str().unwrap(), "--out", dir.join("ok_arr_out.json").to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/parts/1/params/radii/2");

    let bad_arr = dir.join("bad_arr.json");
    write_json(&bad_arr, &json!([{"op": "set", "path": "/parts/01/params/radii/2", "value": 0.12}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), bad_arr.to_str().unwrap(), "--out", dir.join("bad_arr_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("invalid array index"), "{err}");

    // 3. RFC 6901 single-pass escape: ~01 decodes to literal "~1" (not "/"), and ~2 is rejected.
    let esc_ops = dir.join("esc.json");
    let esc_out = dir.join("esc_out.json");
    write_json(&esc_ops, &json!([{"op": "set", "path": "/motion/clips/clip~01~1a/base", "value": "walk"}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), esc_ops.to_str().unwrap(), "--out", esc_out.to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/motion/clips/clip~01~1a/base");
    assert_eq!(read_json(&esc_out)["motion"]["clips"]["clip~1/a"]["base"], "walk");

    let bad_esc = dir.join("bad_esc.json");
    write_json(&bad_esc, &json!([{"op": "set", "path": "/motion/clips/bad~2key/base", "value": "walk"}]));
    let err = format!("{:#}", cli(&["apply", seeded.to_str().unwrap(), bad_esc.to_str().unwrap(), "--out", dir.join("bad_esc_out.json").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("invalid JSON Pointer escape"), "{err}");
}

#[test]
fn migration_idempotence_and_glb_parity_across_creatures_and_custom_rigs() {
    let dir = scratch("v9-compat-matrix");

    let blank = dir.join("blank.json");
    let quad = common::fixture_dir().join("legacy/quadruped.recipe.json");
    cli(&["new", "--out", blank.to_str().unwrap(), "--template", "blank"]).unwrap();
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
    let moth = common::fixture_dir().join("creatures/moth.recipe.json");

    let cases: Vec<(&str, PathBuf, bool)> = vec![
        ("blank", blank, true),
        ("partial_draft", draft, true),
        ("quadruped", quad.clone(), false),
        ("beagle", common::fixture_dir().join("creatures/beagle.recipe.json"), false),
        ("moth", moth.clone(), false),
        ("ray", common::fixture_dir().join("creatures/ray.recipe.json"), false),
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

    // GLB migration parity (clip names, joint parent hierarchy, LOD0 per-bone influence weight shares,
    // rest/animated joint & socket positions + 3x3 orientation bases, and audit stance windows) on
    // quadruped legacy fixture and the three creature fixtures.
    assert_glb_migration_parity(&dir, "quad", &quad, &dir.join("quadruped_v2_a.json"), "6000", "idle,walk", "walk", 0.02, 5.0, 0.02);
    // The hindwings rest against thin wings, where contact turns a hundredth of a
    // degree into many. So the springs must migrate as they are, and the poses are
    // held to the same limit as before without them.
    let still = |from: &Path, to: &str| {
        let mut r = read_json(from);
        let mut springs = vec![];
        for limb in r["limbs"].as_array_mut().unwrap() {
            if let Some(d) = limb.as_object_mut().unwrap().remove("dynamics") { springs.push((limb["uid"].clone(), d)); }
        }
        let path = dir.join(to);
        std::fs::write(&path, r.to_string()).unwrap();
        (path, springs)
    };
    let ((moth_a, before), (moth_b, after)) = (still(&moth, "moth_still.json"), still(&dir.join("moth_v2_a.json"), "moth_still_v2.json"));
    assert!(!before.is_empty() && before == after, "{before:?} {after:?}");
    assert_glb_migration_parity(&dir, "moth", &moth_a, &moth_b, "20000", "wingbeat", "wingbeat", 0.02, 5.0, 0.02);
    assert_glb_migration_parity(&dir, "beagle", &common::fixture_dir().join("creatures/beagle.recipe.json"), &dir.join("beagle_v2_a.json"), "20000", "idle,walk", "walk", 0.02, 5.0, 0.02);
    assert_glb_migration_parity(&dir, "ray", &common::fixture_dir().join("creatures/ray.recipe.json"), &dir.join("ray_v2_a.json"), "20000", "pelagic_cruise", "pelagic_cruise", 0.02, 5.0, 0.02);

    // Local preset derive/apply and custom authored skeleton on migrated v2.
    let preset_path = dir.join("local_horn.json");
    let donor = dir.join("donor.json");
    let mut horned = read_json(&dir.join("blank_v2_a.json"));
    horned["parts"] = json!([{"uid": "horn", "part": "prims", "orient": "face", "mount": {"bind": ["r0", "r1", 0.9], "theta": 90},
        "params": {"shapes": [{"type": "cone", "a": [0, -0.02, 0], "b": [0, 0.2, 0], "r": [0.03, 0.006]}]}}]);
    write_json(&donor, &horned);
    cli(&["preset", "derive", "local-part", "horn", "--recipe", donor.to_str().unwrap(), "--project", dir.join("proj").to_str().unwrap(), "--out", preset_path.to_str().unwrap()]).unwrap();
    let blank_v2 = dir.join("blank_v2_a.json");
    let with_preset = dir.join("blank_v2_preset.json");
    cli(&["preset", "apply", blank_v2.to_str().unwrap(), preset_path.to_str().unwrap(), "--uid", "horn", "--out", with_preset.to_str().unwrap()]).unwrap();
    let mut custom = read_json(&with_preset);
    custom["skeleton"] = json!({"joints": [
        {"id": "fin", "parent": "chest", "station": "r1", "at": [0.12, 0, 0], "mirror": true, "radius": 0.025},
        {"id": "fin_tip", "parent": "fin", "at": [0.1, 0, 0], "radius": 0.01}
    ]});
    let custom_path = dir.join("custom_skel_v2.json");
    write_json(&custom_path, &custom);
    let custom_build = cli(&["build", custom_path.to_str().unwrap(), "--no-anim", "--lods", "3000", "--out", dir.join("custom_out").to_str().unwrap()]).unwrap();
    let cg = GlbAsset::load(&std::fs::read(custom_build["glb"].as_str().unwrap()).unwrap()).unwrap();
    let ch = joint_hierarchy(&cg);
    assert_eq!(ch.get("fin_L").and_then(|o| o.as_deref()), Some("chest"));
    assert_eq!(ch.get("fin_tip_R").and_then(|o| o.as_deref()), Some("fin_R"));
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

#[test]
fn package_cli_refuses_untargeted_or_mismatched_target_binary() {
    let dir = scratch("v9-pkg-target");
    let fake_target = dir.join("target");
    std::fs::create_dir_all(fake_target.join("release")).unwrap();
    std::fs::create_dir_all(fake_target.join("x86_64-unknown-linux-gnu/release")).unwrap();
    // Seed both an untargeted host binary and a GNU binary, but NOT the requested musl target binary.
    std::fs::write(fake_target.join("release/globberator"), b"untargeted").unwrap();
    std::fs::write(fake_target.join("x86_64-unknown-linux-gnu/release/globberator"), b"gnu").unwrap();

    let out = std::process::Command::new("python3")
        .arg("tools/package_cli.py")
        .arg("x86_64-unknown-linux-musl")
        .current_dir(repo_root().join("rust"))
        .env("CARGO_TARGET_DIR", &fake_target)
        .output()
        .unwrap();
    assert!(!out.status.success(), "package_cli.py must fail when exact target binary is missing");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Missing exact target binary"), "{stderr}");
    assert!(stderr.contains("x86_64-unknown-linux-musl"), "{stderr}");
}

#[test]
fn package_cli_excludes_untracked_files_and_rejects_external_symlinks() {
    let dir = scratch("v9-pkg-manifest");
    let fake_rust = dir.join("rust");
    let real_rust = repo_root().join("rust");

    // Copy the minimal workspace layout needed by `cargo metadata` and `package_cli.py`.
    fn copy_dir(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for e in std::fs::read_dir(src).unwrap() {
            let p = e.unwrap().path();
            let q = dst.join(p.file_name().unwrap());
            if p.is_dir() { copy_dir(&p, &q); } else { std::fs::copy(&p, &q).unwrap(); }
        }
    }
    std::fs::create_dir_all(fake_rust.join("tools")).unwrap();
    for f in ["Cargo.toml", "Cargo.lock", "LICENSE"] {
        std::fs::copy(real_rust.join(f), fake_rust.join(f)).unwrap();
    }
    std::fs::copy(real_rust.join("tools/package_cli.py"), fake_rust.join("tools/package_cli.py")).unwrap();
    std::fs::copy(real_rust.join("tools/cli-guide.md"), fake_rust.join("tools/cli-guide.md")).unwrap();
    std::fs::write(fake_rust.join("viewer.html"), "<!doctype html><script id=\"asset\" type=\"application/octet-stream\"></script>").unwrap();
    copy_dir(&real_rust.join("crates"), &fake_rust.join("crates"));

    // Seed a tiny valid library with matching LOCK.json so the test stays fast.
    std::fs::create_dir_all(fake_rust.join("library/animations")).unwrap();
    let sample = b"{\"id\":\"sample\"}\n";
    std::fs::write(fake_rust.join("library/animations/sample.json"), sample).unwrap();
    let lock_sha = common::digest(&fake_rust.join("library/animations/sample.json"));
    write_json(&fake_rust.join("library/LOCK.json"), &json!({"animations/sample.json": lock_sha}));

    // Plant an untracked nested output and an extra unlocked file in `library/`.
    std::fs::create_dir_all(fake_rust.join("library/temporary-run")).unwrap();
    std::fs::write(fake_rust.join("library/temporary-run/untracked-test.glb"), b"untracked-secret-glb").unwrap();
    std::fs::write(fake_rust.join("library/animations/untracked.json"), b"{}").unwrap();

    // Seed exact-target binaries for both Linux GNU (.tar.gz) and Windows GNU (.zip).
    let target_dir = dir.join("target");
    std::fs::create_dir_all(target_dir.join("x86_64-unknown-linux-gnu/release")).unwrap();
    std::fs::create_dir_all(target_dir.join("x86_64-pc-windows-gnu/release")).unwrap();
    std::fs::write(target_dir.join("x86_64-unknown-linux-gnu/release/globberator"), b"linux-bin").unwrap();
    std::fs::write(target_dir.join("x86_64-pc-windows-gnu/release/globberator.exe"), b"win-bin").unwrap();

    // Run package_cli.py for both formats and inspect archive members directly.
    for (target, is_zip) in [("x86_64-unknown-linux-gnu", false), ("x86_64-pc-windows-gnu", true)] {
        let out = std::process::Command::new("python3")
            .arg("tools/package_cli.py")
            .arg(target)
            .current_dir(&fake_rust)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{target} failed: {}", String::from_utf8_lossy(&out.stderr));
        let archive = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let list_py = if is_zip {
            "import sys, zipfile; print('\\n'.join(i.filename for i in zipfile.ZipFile(sys.argv[1]).infolist() if not i.is_dir()))"
        } else {
            "import sys, tarfile; print('\\n'.join(m.name for m in tarfile.open(sys.argv[1], 'r:gz').getmembers() if m.isfile()))"
        };
        let listing = std::process::Command::new("python3").args(["-c", list_py, &archive]).output().unwrap();
        assert!(listing.status.success());
        let names = String::from_utf8_lossy(&listing.stdout);
        assert!(!names.contains("untracked-test.glb"), "{target} leaked an untracked file:\n{names}");
        assert!(!names.contains("temporary-run"), "{target} leaked temporary-run:\n{names}");
        assert!(!names.contains("untracked.json"), "{target} leaked unlocked library file:\n{names}");
        for approved in ["library/animations/sample.json", "library/LOCK.json"] {
            assert!(names.contains(approved), "{target} missing {approved}:\n{names}");
        }
    }

    // Negative control: a symlink pointing outside `rust/` must be rejected.
    #[cfg(unix)]
    {
        let outside = dir.join("outside-secret.json");
        std::fs::write(&outside, b"{\"secret\":true}").unwrap();
        let victim = fake_rust.join("library/animations/sample.json");
        std::fs::remove_file(&victim).unwrap();
        std::os::unix::fs::symlink(&outside, &victim).unwrap();
        let out = std::process::Command::new("python3")
            .arg("tools/package_cli.py")
            .arg("x86_64-unknown-linux-gnu")
            .current_dir(&fake_rust)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output()
            .unwrap();
        assert!(!out.status.success(), "package_cli.py must reject symlinks");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("symlink"), "{stderr}");
    }
}

#[test]
fn parity_checks_catch_in_place_socket_rotation_and_weight_redistribution() {
    // 1. Negative control: rotating a socket basis 30 deg in place (zero position delta) must fail basis parity.
    let base = vec![JointTransform {
        name: "socket_fore_L".into(),
        position: [0.1, 0.0, 0.2],
        basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }];
    let a = 30.0_f64.to_radians();
    let rotated = vec![JointTransform {
        name: "socket_fore_L".into(),
        position: [0.1, 0.0, 0.2],
        basis: [[a.cos(), 0.0, a.sin()], [0.0, 1.0, 0.0], [-a.sin(), 0.0, a.cos()]],
    }];
    assert!(check_joint_transform_parity(&base, &base, 1e-6, 1e-3).is_ok());
    let err = check_joint_transform_parity(&base, &rotated, 1e-6, 5.0).unwrap_err();
    assert!(err.contains("socket_fore_L") && err.contains("rotated"), "{err}");

    // 2. Negative control: shifting influence weights while keeping the exact same bone keys must fail weight parity.
    let w_before = BTreeMap::from([("pelvis".into(), 0.50), ("chest".into(), 0.50)]);
    let w_shifted = BTreeMap::from([("pelvis".into(), 0.65), ("chest".into(), 0.35)]);
    assert!(check_weight_share_parity(&w_before, &w_before, 1e-6).is_ok());
    let err = check_weight_share_parity(&w_before, &w_shifted, 0.02).unwrap_err();
    assert!(err.contains("weight share shifted"), "{err}");
}

#[test]
fn perf_profiler_handles_verbose_output_and_timeout_cancellation() {
    let out = std::process::Command::new("python3")
        .args(["rust/tools/phase9_perf_profile.py", "--self-test"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(out.status.success(), "self-test failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"ok\": true") && stdout.contains("123456"), "{stdout}");
}

#[test]
fn build_reports_internal_stage_timings_and_rejects_over_limit_resolution() {
    let dir = scratch("v9-stage-timings");
    let blank = dir.join("blank.json");
    cli(&["new", "--template", "blank", "--out", blank.to_str().unwrap()]).unwrap();
    let out_dir = dir.join("out");
    let build_summary = cli(&["build", blank.to_str().unwrap(), "--no-anim", "--lods", "3000", "--texture", "128", "--out", out_dir.to_str().unwrap()]).unwrap();
    let report = read_json(std::path::Path::new(build_summary["report"].as_str().expect("report path")));
    let t = report["timings"].as_object().expect("timings object");
    for key in ["layout", "field", "sculpt", "sculptRepair", "mesh", "skin", "rom", "motion", "lod", "unwrap", "bake", "export", "build"] {
        assert!(t.get(key).and_then(|v| v.as_u64()).is_some(), "missing internal timing {key}: {t:?}");
    }

    // Over-limit sparse grid (>1B cells) fails cleanly with actionable error.
    let mut sparse = read_json(&blank);
    sparse["clay"]["voxel"] = json!(0.0002);
    let sparse_path = dir.join("over_sparse.json");
    write_json(&sparse_path, &sparse);
    let err = format!("{:#}", cli(&["build", sparse_path.to_str().unwrap(), "--no-anim", "--out", dir.join("err_sparse").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("is too large; raise the voxel size"), "{err}");

    // Over-limit dense sculpted grid (>64M cells) fails cleanly with actionable error.
    let v2 = dir.join("blank_v2.json");
    cli(&["migrate", blank.to_str().unwrap(), "--to", "2", "--out", v2.to_str().unwrap()]).unwrap();
    let mut sc = read_json(&v2);
    sc["clay"]["voxel"] = json!(0.001);
    sc["sculpt"] = json!({"ops": [{"id": "ridge", "op": "inflate", "mask": {"sphere": [0.0, 0.55, 0.0], "radius": 0.12}, "strength": 0.02}]});
    let sc_path = dir.join("over_sculpt.json");
    write_json(&sc_path, &sc);
    let err = format!("{:#}", cli(&["build", sc_path.to_str().unwrap(), "--no-anim", "--out", dir.join("err_sculpt").to_str().unwrap()]).unwrap_err());
    assert!(err.contains("sculpted grid of") && err.contains("is too large; raise the voxel size"), "{err}");
}
