//! Literal-dot `apply` paths, presets beside an authored skeleton, packaging and size limits.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{cli, read_json, scratch, write_json};
use gb_render::scene::GlbAsset;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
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

#[test]
fn apply_targets_literal_dotted_keys_and_blocks_silent_split() {
    let dir = scratch("v9-apply-dotted");
    let base = dir.join("quad.json");
    write_json(&base, &bodies::walker("Creature"));
    let mut r = read_json(&base);
    r["motion"]["include"] = json!(["canter", "walk.fast"]);
    r["motion"]["clips"] = json!({
        "canter": {
            "from": "rest", "length": 1, "loop": true, "ground": false,
            "tracks": {
                "bone:tail_1.rotation": [[0, 0, 0, 0], [0.5, 0, 10, 0], [1, 0, 0, 0]],
                // Pre-existing stray nested key left by older buggy dot-splitting:
                "bone:tail_1": {"rotation": [[0, 0, 0, 0], [1, 0, 0, 0]]}
            }
        },
        "walk.fast": {
            "from": "rest", "length": 1, "loop": true, "ground": false,
            "tracks": {
                "bone:tail_1.rotation": [[0, 0, 0, 0], [1, 0, 0, 0]]
            }
        }
    });
    r["motion"]["clips"]["walk"] = json!({"copy":"walk.fast"});
    let seeded = dir.join("seeded.json");
    write_json(&seeded, &r);

    let chain_val = json!({
        "keys": [[0, 10, 0, 0], [0.5, 4, 10, 0], [1, 10, 0, 0]],
        "chain": ["tail_2"],
        "delay": 0.08
    });

    // 1. Unescaped legacy dot-path must be blocked EVEN when stray nested `bone:tail_1` already exists.
    let bad_ops = dir.join("bad_ops.json");
    write_json(&bad_ops, &json!([{"op": "set", "path": "motion.clips.canter.tracks.bone:tail_1.rotation", "value": chain_val}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), bad_ops.to_str().unwrap(), "--out", dir.join("bad_out.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.splitKey");assert_eq!(d.path,"/motion/clips/canter/tracks/bone:tail_1.rotation");assert!(d.received.is_some());
    assert!(!dir.join("bad_out.json").exists(), "rejected apply must not write output");

    // 1b. Mixed dot-path (earlier clip dot escaped, later track dot unescaped) MUST STILL be blocked.
    let mixed_bad = dir.join("mixed_bad.json");
    write_json(&mixed_bad, &json!([{"op": "set", "path": "motion.clips.walk\\.fast.tracks.bone:tail_1.rotation", "value": chain_val}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), mixed_bad.to_str().unwrap(), "--out", dir.join("mixed_out.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.splitKey");assert_eq!(d.path,"/motion/clips/walk.fast/tracks/bone:tail_1.rotation");assert!(d.received.is_some());
    assert!(!dir.join("mixed_out.json").exists());

    // 1c. Mixed dot-path with BOTH dots escaped succeeds cleanly.
    let mixed_ok = dir.join("mixed_ok.json");
    let mixed_ok_out = dir.join("mixed_ok_out.json");
    write_json(&mixed_ok, &json!([{"op": "set", "path": "motion.clips.walk\\.fast.tracks.bone:tail_1\\.rotation", "value": chain_val}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), mixed_ok.to_str().unwrap(), "--out", mixed_ok_out.to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/motion/clips/walk.fast/tracks/bone:tail_1.rotation", "{res}");
    assert_eq!(read_json(&mixed_ok_out)["motion"]["clips"]["walk.fast"]["tracks"]["bone:tail_1.rotation"], chain_val);

    // 1d. Also blocked when targeting a brand-new `tracks` that does not exist yet.
    let new_ov_bad = dir.join("new_ov_bad.json");
    write_json(&new_ov_bad, &json!([{"op": "set", "path": "motion.clips.walk.tracks.bone:neck1.rotation", "value": [[0, 0, 0, 0], [1, 0, 0, 0]]}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), new_ov_bad.to_str().unwrap(), "--out", dir.join("bad_out2.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.splitKey");assert_eq!(d.path,"/motion/clips/walk/tracks/bone:neck1.rotation");assert!(d.received.is_some());

    // 2. JSON Pointer, escaped dot-path, and explicit segment array all mutate the exact literal key
    //    and report the canonical RFC 6901 pointer.
    for (tag, path) in [
        ("pointer", json!("/motion/clips/canter/tracks/bone:tail_1.rotation")),
        ("escaped", json!("motion.clips.canter.tracks.bone:tail_1\\.rotation")),
        ("array", json!(["motion", "clips", "canter", "tracks", "bone:tail_1.rotation"])),
    ] {
        let ops = dir.join(format!("ops_{tag}.json"));
        let out = dir.join(format!("out_{tag}.json"));
        write_json(&ops, &json!([{"op": "set", "path": path, "value": chain_val}]));
        let res = cli(&["apply", seeded.to_str().unwrap(), ops.to_str().unwrap(), "--out", out.to_str().unwrap()]).unwrap();
        assert_eq!(res["changes"][0]["pointer"], "/motion/clips/canter/tracks/bone:tail_1.rotation", "{tag}: {res}");
        assert!(res["changes"][0]["before"].is_array(), "{tag}: must replace existing track, not insert null: {res}");
        let edited = read_json(&out);
        let ov = edited["motion"]["clips"]["canter"]["tracks"].as_object().unwrap();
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
    write_json(&base, &bodies::walker("Creature"));
    // Baseline intentionally has NO `motion.clips` key so creation + replay on the same baseline are both tested.
    let mut r = read_json(&base);
    r["motion"] = json!({"include":[]});
    let seeded = dir.join("seeded.json");
    write_json(&seeded, &r);

    // 1. Numeric object keys ("01" and "0") created via segment array on a baseline WITHOUT `motion.clips`
    //    emit pointers that replay identically on BOTH the same baseline (creation) and the edited file (update).
    for key in ["01", "0"] {
        let create_ops = dir.join(format!("create_{key}.json"));
        let step1 = dir.join(format!("step1_{key}.json"));
        write_json(&create_ops, &json!([{"op": "set", "path": ["motion", "clips", key, "tracks"], "value": {}}]));
        let res1 = cli(&["apply", seeded.to_str().unwrap(), create_ops.to_str().unwrap(), "--out", step1.to_str().unwrap()]).unwrap();
        let ptr = res1["changes"][0]["pointer"].as_str().unwrap();
        assert_eq!(ptr, format!("/motion/clips/{key}/tracks"));
        assert!(read_json(&step1)["motion"]["clips"].is_object(), "segment array must create clips object");
        assert_eq!(read_json(&step1)["motion"]["clips"][key]["tracks"], json!({}));

        // Replay the emitted pointer on the SAME baseline (missing `motion.clips`): must create an Object, not an Array.
        let replay_same_ops = dir.join(format!("replay_same_{key}.json"));
        let step1_replay = dir.join(format!("step1_replay_{key}.json"));
        write_json(&replay_same_ops, &json!([{"op": "set", "path": ptr, "value": {}}]));
        let res_same = cli(&["apply", seeded.to_str().unwrap(), replay_same_ops.to_str().unwrap(), "--out", step1_replay.to_str().unwrap()]).unwrap();
        assert_eq!(res_same["changes"][0]["pointer"], ptr);
        assert!(read_json(&step1_replay)["motion"]["clips"].is_object(), "replaying {ptr} on missing motion.clips must create an object");
        assert_eq!(read_json(&step1_replay), read_json(&step1));

        // Replay the reported pointer on the already-created recipe to update the existing numeric key.
        let replay_ops = dir.join(format!("replay_{key}.json"));
        let step2 = dir.join(format!("step2_{key}.json"));
        write_json(&replay_ops, &json!([{"op": "set", "path": ptr, "value": {"bone:head.rotation":[[0,0,0,0],[0.5,3,0,0],[1,0,0,0]]}}]));
        let res2 = cli(&["apply", step1.to_str().unwrap(), replay_ops.to_str().unwrap(), "--out", step2.to_str().unwrap()]).unwrap();
        assert_eq!(res2["changes"][0]["pointer"], ptr);
        assert_eq!(res2["changes"][0]["before"], json!({}));
        assert_eq!(read_json(&step2)["motion"]["clips"][key]["tracks"], json!({"bone:head.rotation":[[0,0,0,0],[0.5,3,0,0],[1,0,0,0]]}));
    }

    // 1b. Ambiguous missing parent outside the known recipe schema must be rejected with guidance instead of guessing.
    let ambig_ops = dir.join("ambig.json");
    write_json(&ambig_ops, &json!([{"op": "set", "path": "/custom_meta/unknown_bag/0/x", "value": 1}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), ambig_ops.to_str().unwrap(), "--out", dir.join("ambig_out.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.ambiguousParent");assert_eq!(d.path,"/custom_meta/unknown_bag");assert!(d.received.is_some());
    assert!(!dir.join("ambig_out.json").exists());

    // 2. Normal array index via JSON Pointer works, while non-canonical leading-zero index ("01") fails on an array.
    let ok_arr = dir.join("ok_arr.json");
    write_json(&ok_arr, &json!([{"op": "set", "path": "/parts/1/params/radii/2", "value": 0.12}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), ok_arr.to_str().unwrap(), "--out", dir.join("ok_arr_out.json").to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/parts/1/params/radii/2");

    let bad_arr = dir.join("bad_arr.json");
    write_json(&bad_arr, &json!([{"op": "set", "path": "/parts/01/params/radii/2", "value": 0.12}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), bad_arr.to_str().unwrap(), "--out", dir.join("bad_arr_out.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.invalidIndex");assert!(d.received.is_some());

    // 3. RFC 6901 single-pass escape: ~01 decodes to literal "~1" (not "/"), and ~2 is rejected.
    let esc_ops = dir.join("esc.json");
    let esc_out = dir.join("esc_out.json");
    write_json(&esc_ops, &json!([{"op": "set", "path": "/motion/clips/clip~01~1a/tracks", "value": {}}]));
    let res = cli(&["apply", seeded.to_str().unwrap(), esc_ops.to_str().unwrap(), "--out", esc_out.to_str().unwrap()]).unwrap();
    assert_eq!(res["changes"][0]["pointer"], "/motion/clips/clip~01~1a/tracks");
    assert_eq!(read_json(&esc_out)["motion"]["clips"]["clip~1/a"]["tracks"], json!({}));

    let bad_esc = dir.join("bad_esc.json");
    write_json(&bad_esc, &json!([{"op": "set", "path": "/motion/clips/bad~2key/tracks", "value": {}}]));
    let err=cli(&["apply", seeded.to_str().unwrap(), bad_esc.to_str().unwrap(), "--out", dir.join("bad_esc_out.json").to_str().unwrap()]).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"edit.invalidPath");assert!(d.received.is_some());
}

#[test]
fn a_local_preset_and_an_authored_skeleton_go_on_one_body() {
    let dir = scratch("v9-preset-skeleton");
    let blank = dir.join("blank.json");
    cli(&["new", "--out", blank.to_str().unwrap(), "--template", "blank"]).unwrap();
    let preset_path = dir.join("local_horn.json");
    let donor = dir.join("donor.json");
    let mut horned = read_json(&dir.join("blank.json"));
    horned["parts"] = json!([{"uid": "horn", "part": "prims", "orient": "face", "mount": {"bind": ["r0", "r1", 0.9], "theta": 90},
        "params": {"shapes": [{"type": "cone", "a": [0, -0.02, 0], "b": [0, 0.2, 0], "r": [0.03, 0.006]}]}}]);
    write_json(&donor, &horned);
    cli(&["preset", "derive", "local-part", "horn", "--recipe", donor.to_str().unwrap(), "--project", dir.join("proj").to_str().unwrap(), "--out", preset_path.to_str().unwrap()]).unwrap();
    let with_preset = dir.join("with_preset.json");
    cli(&["preset", "apply", blank.to_str().unwrap(), preset_path.to_str().unwrap(), "--uid", "horn", "--out", with_preset.to_str().unwrap()]).unwrap();
    let mut custom = read_json(&with_preset);
    custom["skeleton"] = json!({"joints": [
        {"id": "fin", "parent": "chest", "station": "r1", "at": [0.12, 0, 0], "mirror": true, "radius": 0.025},
        {"id": "fin_tip", "parent": "fin", "at": [0.1, 0, 0], "radius": 0.01}
    ]});
    let custom_path = dir.join("custom_skel.json");
    write_json(&custom_path, &custom);
    let custom_build = cli(&["build", custom_path.to_str().unwrap(), "--no-anim", "--lods", "3000", "--out", dir.join("custom_out").to_str().unwrap()]).unwrap();
    let cg = GlbAsset::load(&std::fs::read(custom_build["glb"].as_str().unwrap()).unwrap()).unwrap();
    let ch = joint_hierarchy(&cg);
    assert_eq!(ch.get("fin_L").and_then(|o| o.as_deref()), Some("chest"));
    assert_eq!(ch.get("fin_tip_R").and_then(|o| o.as_deref()), Some("fin_R"));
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
    assert!(!fake_target.join("x86_64-unknown-linux-musl/release/globberator").exists());
    assert!(std::fs::read_dir(fake_target.join("dist")).unwrap().next().is_none());
    assert_eq!(std::fs::read(fake_target.join("release/globberator")).unwrap(),b"untargeted");assert_eq!(std::fs::read(fake_target.join("x86_64-unknown-linux-gnu/release/globberator")).unwrap(),b"gnu");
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
    let skill_files = [
        "plugins/globberator/.claude-plugin/plugin.json",
        "plugins/globberator/skills/globberator-shape/SKILL.md",
        "plugins/globberator/skills/globberator-rig/SKILL.md",
        "plugins/globberator/skills/globberator-animate/SKILL.md",
        "plugins/globberator/skills/globberator-match-reference/SKILL.md",
        "plugins/globberator/skills/globberator-review-fix/SKILL.md",
    ];
    for rel in skill_files {
        let dest = dir.join(rel);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(repo_root().join(rel), dest).unwrap();
    }

    // Plant files that nobody listed for the package.
    std::fs::create_dir_all(fake_rust.join("temporary-run")).unwrap();
    std::fs::write(fake_rust.join("temporary-run/untracked-test.glb"), b"untracked-secret-glb").unwrap();
    std::fs::write(fake_rust.join("tools/untracked.json"), b"{}").unwrap();
    std::fs::write(dir.join("plugins/globberator/skills/globberator-rig/unlisted-skill-note.md"), b"private").unwrap();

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
        assert!(!names.contains("untracked.json"), "{target} leaked an unlisted file:\n{names}");
        for approved in ["AGENTS.md", "LICENSE", "viewer.html"] {
            assert!(names.contains(approved), "{target} missing {approved}:\n{names}");
        }
        assert!(!names.contains("unlisted-skill-note.md"), "{target} leaked an unlisted skill file");
        let read_py = if is_zip {
            "import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); sys.stdout.buffer.write(z.read(next(n for n in z.namelist() if n.endswith('/'+sys.argv[2]))))"
        } else {
            "import sys,tarfile; t=tarfile.open(sys.argv[1],'r:gz'); sys.stdout.buffer.write(t.extractfile(next(m for m in t.getmembers() if m.isfile() and m.name.endswith('/'+sys.argv[2]))).read())"
        };
        for rel in skill_files {
            assert_eq!(names.lines().filter(|n| n.ends_with(&format!("/{rel}"))).count(), 1, "{target}: {rel}");
            let read = std::process::Command::new("python3").args(["-c", read_py, &archive, rel]).output().unwrap();
            assert!(read.status.success(), "{target} cannot read {rel}");
            assert_eq!(read.stdout, std::fs::read(repo_root().join(rel)).unwrap(), "{target} changed {rel}");
        }
    }

    // Negative control: external symlinks in the exact allowlist must be rejected.
    #[cfg(unix)]
    {
        let archive_snapshot=|| {let mut entries:Vec<_>=std::fs::read_dir(target_dir.join("dist")).unwrap().map(|e|{let p=e.unwrap().path();(p.file_name().unwrap().to_owned(),std::fs::read(&p).unwrap())}).collect();entries.sort_by(|a,b|a.0.cmp(&b.0));entries};
        let before=archive_snapshot();
        let outside = dir.join("outside-secret.json");
        std::fs::write(&outside, b"{\"secret\":true}").unwrap();
        let victim = fake_rust.join("viewer.html");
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
        assert_eq!(archive_snapshot(),before,"failed package modified existing archives");assert_eq!(std::fs::read_link(&victim).unwrap(),outside);assert_eq!(std::fs::read(&outside).unwrap(),b"{\"secret\":true}");
        std::fs::remove_file(&victim).unwrap();
        std::fs::write(&victim, b"viewer").unwrap();
        let skill = dir.join("plugins/globberator/skills/globberator-rig/SKILL.md");
        std::fs::remove_file(&skill).unwrap();
        std::os::unix::fs::symlink(&outside, &skill).unwrap();
        let out = std::process::Command::new("python3")
            .arg("tools/package_cli.py")
            .arg("x86_64-unknown-linux-gnu")
            .current_dir(&fake_rust)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output().unwrap();
        assert!(!out.status.success(), "package_cli.py must reject a linked skill file");
        assert_eq!(archive_snapshot(),before,"failed package modified existing archives");assert_eq!(std::fs::read_link(&skill).unwrap(),outside);assert_eq!(std::fs::read(&outside).unwrap(),b"{\"secret\":true}");
    }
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
    for key in ["layout", "field", "sculpt", "sculptRepair", "mesh", "skin", "motion", "lod", "unwrap", "bake", "export", "build"] {
        assert!(t.get(key).and_then(|v| v.as_u64()).is_some(), "missing internal timing {key}: {t:?}");
    }

    // Over-limit sparse grid (>1B cells) fails cleanly with actionable error.
    let mut sparse = read_json(&blank);
    sparse["clay"]["voxel"] = json!(0.0002);
    let sparse_path = dir.join("over_sparse.json");
    write_json(&sparse_path, &sparse);
    let err = cli(&["build", sparse_path.to_str().unwrap(), "--no-anim", "--out", dir.join("err_sparse").to_str().unwrap()]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("clay.gridBudget","/clay/voxel"));let got=d.received.as_ref().unwrap();assert_eq!(got["voxel"].as_f64(),Some(0.0002));assert_eq!(d.allowed["samples"]["maximum"],1000000000);assert!(got["samples"].as_u64().unwrap()>1000000000);

    // Over-limit dense sculpted grid (>64M cells) fails cleanly with actionable error.
    let mut sc = read_json(&blank);
    sc["clay"]["voxel"] = json!(0.001);
    sc["sculpt"] = json!({"ops": [{"id": "ridge", "op": "inflate", "mask": {"sphere": [0.0, 0.55, 0.0], "radius": 0.12}, "strength": 0.02}]});
    let sc_path = dir.join("over_sculpt.json");
    write_json(&sc_path, &sc);
    let err = cli(&["build", sc_path.to_str().unwrap(), "--no-anim", "--out", dir.join("err_sculpt").to_str().unwrap()]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("clay.denseGridBudget","/clay/voxel"));let got=d.received.as_ref().unwrap();assert_eq!(got["voxel"].as_f64(),Some(0.001));assert_eq!(d.allowed["samples"]["maximum"],64000000);assert!(got["samples"].as_u64().unwrap()>64000000);
}
