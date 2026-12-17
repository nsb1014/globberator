//! Faults are introduced after baking and then exported through the GLB writer.
use gb_core::{math::*, Recipe};
use gb_gltf::{Document, Material, MeshData};
use gb_motion::{Channel, Clip, Track};
use gb_render::scene::GlbAsset;
use gb_tools::{behavior, gates, pipeline, BuildOptions, BuildResult};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::OnceLock;

fn walk() -> (Recipe, &'static BuildResult) {
    static FIXTURE: OnceLock<(Recipe, BuildResult)> = OnceLock::new();
    let (recipe, output) = FIXTURE.get_or_init(|| {
        let mut recipe = Recipe::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/beagle/recipe.json"),
        )
        .unwrap();
        recipe.0["motion"]["trunkFlexibility"] = json!("flexible");
        let opts = BuildOptions {
            dense: true,
            clips: Some(vec!["walk".to_owned()]),
            ..Default::default()
        };
        let output = pipeline::build_asset(&recipe, &opts).unwrap();
        (recipe, output)
    });
    (recipe.clone(), output)
}

fn export_document(build: &BuildResult, clip: Clip) -> Document {
    let asset = &build.asset;
    let baseline = GlbAsset::load(&build.glb).unwrap();
    let mut extras = Map::new();
    extras.insert(
        clip.name.clone(),
        baseline.glb.json["animations"][0]["extras"]["globberator"].clone(),
    );
    Document {
        scene_name: asset.name.clone(),
        joints: pipeline::joints(asset),
        meshes: vec![MeshData {
            name: asset.name.clone(),
            positions: asset.positions.clone(),
            normals: asset.normals.clone(),
            indices: asset.indices.clone(),
            joints: asset.skin_index.clone(),
            weights: asset.skin_weight.clone(),
            ..Default::default()
        }],
        material: Material::Clay {
            name: "Calibration".into(),
            roughness: 0.85,
        },
        animations: pipeline::gl_animations(asset, &[clip], &extras),
        scene_extras: Some(baseline.glb.json["scenes"][0]["extras"]["globberator"].clone()),
    }
}

fn export(build: &BuildResult, clip: Clip) -> Vec<u8> {
    export_document(build, clip).to_glb().unwrap()
}

fn measure(bytes: &[u8], recipe: &Recipe) -> Value {
    behavior::report(&GlbAsset::load(bytes).unwrap(), recipe).unwrap()["clips"]["walk"].clone()
}

fn finding<'a>(clip: &'a Value, code: &str, bone: &str) -> Option<&'a Value> {
    clip["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == code && f["bone"] == bone)
}

fn set_track(clip: &mut Clip, bone: usize, channel: Channel) {
    let kind = std::mem::discriminant(&channel);
    clip.tracks
        .retain(|tr| tr.bone != bone || std::mem::discriminant(&tr.channel) != kind);
    clip.tracks.push(Track { bone, channel });
}

fn matrix_basis(m: [f64; 9]) -> [V3; 3] {
    [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]
}

#[test]
fn exported_beagle_detects_seeded_contact_and_loop_faults() {
    let (recipe, build) = walk();
    let original = &build.clips[0];
    let good = measure(&build.glb, &recipe);
    let foot = |v: &Value| {
        v["ground"]["feet"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["foot"] == "fore_L")
            .unwrap()
            .clone()
    };
    let baseline = foot(&good);
    assert!(baseline["peakSwingClearance"]["valueM"].as_f64().unwrap() > 0.0);
    assert!(good["ground"]["support"]["worstMargin"]["valueM"].is_number());
    let mut missing = export_document(build, original.clone());
    let marker = build.asset.bone_index["contact_fore_L_heel"];
    missing.joints[marker].name = "seeded_missing_heel".into();
    let checked = gates::check(
        &missing.to_glb().unwrap(),
        &recipe,
        &json!({"errors":0}),
        None,
    )
    .unwrap();
    let required = &checked["gates"][0]["detail"]["findings"][0];
    assert_eq!(required["code"], "export.missingSocket");
    assert_eq!(required["bone"], "contact_fore_L_heel");
    assert_eq!(checked["gates"][0]["pass"], false);
    let seeded = inject_foot_fault(build);
    let measured = measure(&export(&build, seeded), &recipe);
    let fault = foot(&measured);
    for (key, code) in [
        ("peakHorizontalSlip", "motion.stanceSlip"),
        ("peakGroundPenetration", "motion.groundPenetration"),
    ] {
        let clean = baseline[key]["ofLegLength"].as_f64().unwrap();
        let broken = fault[key]["ofLegLength"].as_f64().unwrap();
        eprintln!(
            "{code}: {clean:.8} good, {broken:.8} fault, fault sample {}",
            fault[key]
        );
        assert!(clean < 0.08 && broken > 0.08, "{key}: {baseline} {fault}");
        let row = finding(&measured, code, fault[key]["bone"].as_str().unwrap()).unwrap();
        assert_eq!(row["class"], "physical");
        assert_eq!(row["blocking"], false);
        assert_eq!(row["foot"], "fore_L");
    }

    let mut seam = original.clone();
    let tail_tip = build.asset.bone_index["tail_tip"];
    let parent = build.asset.bones[tail_tip].parent.unwrap();
    let local = sub(
        build.asset.bones[tail_tip].rest,
        build.asset.bones[parent].rest,
    );
    let mut track = vec![local.map(|x| x as f32); original.times.len()];
    let at = track.len() - 2;
    track[at][0] += 0.10;
    set_track(&mut seam, tail_tip, Channel::Translation(track));
    let measured = measure(&export(&build, seam), &recipe);
    let joint = |v: &Value| {
        v["joints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["bone"] == "tail_tip")
            .unwrap()
            .clone()
    };
    let clean = joint(&good);
    let broken = joint(&measured);
    eprintln!("tail_tip seam: clean {clean}; seeded {broken}");
    assert!(broken["closureM"].as_f64().unwrap() < 1e-6, "{broken}");
    assert!(
        broken["velocityGapMps"].as_f64().unwrap()
            > clean["velocityGapMps"].as_f64().unwrap() + 1.0
    );
    assert!(finding(&measured, "motion.velocitySeam", "tail_tip").is_some());
    assert!(measured["findings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["blocking"] == false));

    let mut unclosed = original.clone();
    let mut final_twist = vec![QID.map(|x| x as f32); original.times.len()];
    *final_twist.last_mut().unwrap() = quat_axis_angle([0., 1., 0.], 0.3).map(|x| x as f32);
    set_track(&mut unclosed, tail_tip, Channel::Rotation(final_twist));
    let unclosed = export(&build, unclosed);
    let checked = gates::check(&unclosed, &recipe, &json!({"errors":0}), None).unwrap();
    let closure = &checked["gates"][1]["detail"]["clips"]["walk"];
    assert!(closure["loopGap"].as_f64().unwrap() < 1e-6, "{closure}");
    assert!(
        closure["orientationGapDegrees"].as_f64().unwrap() > 10.0,
        "{closure}"
    );
    assert_eq!(closure["pass"], false);

    let mut tail = original.clone();
    let root = build.asset.bone_index["tail_0"];
    if let Some(values) = tail.tracks.iter_mut().find_map(|tr| match &mut tr.channel {
        Channel::Rotation(v) if tr.bone == root => Some(v),
        _ => None,
    }) {
        let max_frame = values.len() / 2;
        for (i, value) in values.iter_mut().enumerate() {
            let amount = (std::f64::consts::PI * i as f64 / (max_frame * 2) as f64)
                .sin()
                .max(0.0);
            *value = quat_mul(
                value.map(|v| v as f64),
                quat_axis_angle([0.0, 0.0, 1.0], 2.7 * amount),
            )
            .map(|x| x as f32);
        }
    } else {
        panic!("expected Beagle tail root animation");
    }
    let measured = measure(&export(&build, tail), &recipe);
    let tail = finding(&measured, "motion.tailExcursion", "tail_tip")
        .unwrap_or_else(|| panic!("{}", measured["chains"]));
    let chain = good["chains"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["chain"] == "tail")
        .unwrap();
    eprintln!("tail: clean {chain}; seeded {tail}");
    assert!(finding(&good, "motion.tailExcursion", "tail_tip").is_none());
    assert_eq!(tail["chain"], "tail");
    assert_eq!(tail["class"], "plausibility");
}

#[test]
fn exported_frozen_beagle_keeps_contacts_and_rigid_control_is_clean() {
    let (mut recipe, build) = walk();
    let original = &build.clips[0];
    let mut clip = original.clone();
    let bones = &build.asset.bones;
    let fixed = |i: usize| {
        matches!(
            bones[i].name.as_str(),
            "pelvis" | "spine1" | "spine2" | "chest"
        )
    };
    let (first_m, first_p) = gb_motion::pose_at(&build.asset, Some(original), 0.);
    let frames: Vec<_> = original
        .times
        .iter()
        .map(|&t| gb_motion::pose_at(&build.asset, Some(original), t as f64))
        .collect();
    // Pin the trunk in clip space. Bake compensating local channels on its
    // immediate children so their original world trajectories survive.
    for (i, bone) in bones.iter().enumerate() {
        let Some(p) = bone.parent else { continue };
        if !fixed(i) && !fixed(p) {
            continue;
        }
        let mut positions = Vec::new();
        let mut rotations = Vec::new();
        for (m, pos) in &frames {
            let (bp, bm) = if fixed(i) {
                (first_p[i], first_m[i])
            } else {
                (pos[i], m[i])
            };
            let (pp, pm) = if fixed(p) {
                (first_p[p], first_m[p])
            } else {
                (pos[p], m[p])
            };
            let parent = matrix_basis(pm);
            let child = matrix_basis(bm);
            positions.push(parent.map(|v| dot(v, sub(bp, pp)) as f32));
            let relative = parent.map(|row| child.map(|col| dot(row, col)));
            rotations.push(gb_motion::pose::quat_from_mat(relative).map(|x| x as f32));
        }
        set_track(&mut clip, i, Channel::Translation(positions));
        set_track(&mut clip, i, Channel::Rotation(rotations));
    }
    let bytes = export(&build, clip);
    let stock = GlbAsset::load(&build.glb).unwrap();
    let frozen = GlbAsset::load(&bytes).unwrap();
    let mut max_drift: f64 = 0.0;
    for k in 0..=90 {
        let t = original.duration * k as f64 / 90.0;
        let a = stock.joint_positions(Some("walk"), t).unwrap();
        let b = frozen.joint_positions(Some("walk"), t).unwrap();
        for ((name, p), (_, q)) in a.iter().zip(b) {
            if name.starts_with("contact_") {
                max_drift = max_drift.max(len(sub(*p, q)));
            }
        }
    }
    eprintln!("frozen trunk maximum contact marker drift: {max_drift:.9} m");
    assert!(max_drift < 0.001);
    let clean = measure(&build.glb, &recipe);
    let bad = measure(&bytes, &recipe);
    eprintln!(
        "trunk clean {}; frozen {}",
        clean["torso"]["pelvisLocalSpine"], bad["torso"]["pelvisLocalSpine"]
    );
    let warning = finding(&bad, "motion.frozenTrunk", "pelvis").unwrap();
    assert_eq!(warning["class"], "plausibility");
    assert_eq!(warning["blocking"], false);
    assert!(finding(&clean, "motion.frozenTrunk", "pelvis").is_none());
    recipe.0["motion"]["trunkFlexibility"] = json!("rigid");
    let rigid = measure(&bytes, &recipe);
    assert!(finding(&rigid, "motion.frozenTrunk", "pelvis").is_none());
    let check = gates::check(&bytes, &recipe, &json!({"errors":0}), None).unwrap();
    assert_eq!(check["gates"][2]["pass"], true, "{}", check["gates"][2]);
}

#[test]
fn explicit_joint_limits_are_checked_on_the_reimported_pose() {
    let (mut recipe, build) = walk();
    // The fixture deliberately bakes only the walk from the six-clip example.
    recipe.0["expectations"]["clips"] = json!(["walk"]);
    let index = recipe
        .limbs()
        .iter()
        .position(|l| l["uid"] == "fore")
        .unwrap();
    recipe.0["limbs"][index]["bendLimits"] = json!([[-180., 180.]]);
    let run = |r: &Recipe| gates::check(&build.glb, r, &json!({"errors":0}), None).unwrap();
    let control = run(&recipe);
    assert_eq!(control["gates"][1]["pass"], true);
    let limits = &control["behavior"]["clips"]["walk"]["jointLimits"];
    assert_eq!(limits.as_array().unwrap().len(), 2);
    recipe.0["limbs"][index]["bendLimits"] = json!([[0., 0.]]);
    let bad = run(&recipe);
    assert_eq!(bad["gates"][1]["pass"], false);
    let fault = &bad["gates"][1]["detail"]["jointLimits"][0];
    assert_eq!(fault["code"], "motion.jointLimit");
    assert_eq!(fault["severity"], "error");
    assert_eq!(fault["path"], format!("/limbs/{index}/bendLimits/0"));
    assert!(fault["maxExcess"].as_f64().unwrap() > 1.);
}

fn inject_foot_fault(build: &BuildResult) -> Clip {
    pulse_forefoot(build, [0.16, -0.10, 0.0])
}

fn pulse_forefoot(build: &BuildResult, offset: V3) -> Clip {
    let original = &build.clips[0];
    let mut seeded = original.clone();
    for name in ["socket_fore_L", "contact_fore_L_heel", "contact_fore_L_toe"] {
        let idx = build.asset.bone_index[name];
        let parent = build.asset.bones[idx].parent.unwrap();
        let local = sub(build.asset.bones[idx].rest, build.asset.bones[parent].rest);
        let points = original
            .times
            .iter()
            .map(|&t| {
                let (worlds, _) = gb_motion::pose_at(&build.asset, Some(original), t as f64);
                let local_offset = matrix_basis(worlds[parent]).map(|v| dot(norm(v), offset));
                let pulse = (2.0 * std::f64::consts::PI * t as f64 / original.duration).sin();
                add(local, scale(local_offset, pulse.abs())).map(|x| x as f32)
            })
            .collect();
        set_track(&mut seeded, idx, Channel::Translation(points));
    }
    seeded
}

#[test]
fn compare_contact_screens_on_exported_controls() {
    let mut rows = vec![];
    let mut calibrate = |case: &str, recipe: &Recipe, build: &BuildResult| {
        let good = measure(&build.glb, recipe);
        let fault = measure(&export(build, inject_foot_fault(build)), recipe);
        let foot = |report: &Value| {
            report["ground"]["feet"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["foot"] == "fore_L")
                .unwrap()
                .clone()
        };
        let base = foot(&good);
        let changed = foot(&fault);
        for (key, code, axis) in [
            ("peakHorizontalSlip", "motion.stanceSlip", [1., 0., 0.]),
            (
                "peakGroundPenetration",
                "motion.groundPenetration",
                [0., -1., 0.],
            ),
        ] {
            let control = base[key]["ofLegLength"].as_f64().unwrap();
            let seeded = changed[key]["ofLegLength"].as_f64().unwrap();
            assert!(
                control < 0.08 && seeded > 0.08,
                "{case}/{key} {control} {seeded}"
            );
            // Probe single-axis faults independently. A pulse can peak
            // outside stance, so record both imposed and observed amplitude.
            let length = base["legLengthM"].as_f64().unwrap();
            let mut trials = vec![];
            let mut last = control;
            for fraction in [0.04, 0.10, 0.20] {
                let clip = pulse_forefoot(build, scale(axis, fraction * length));
                let report = measure(&export(build, clip), recipe);
                let observed = foot(&report)[key].clone();
                let value = observed["ofLegLength"].as_f64().unwrap();
                assert!(value > last, "{case} {key} {fraction} {value} <= {last}");
                last = value;
                let flags: Vec<_> = report["findings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| {
                        matches!(
                            f["code"].as_str(),
                            Some("motion.stanceSlip" | "motion.groundPenetration")
                        )
                    })
                    .collect();
                assert_eq!(
                    flags.len(),
                    usize::from(value > 0.08),
                    "{case} {key} {flags:?}"
                );
                if let Some(flag) = flags.first() {
                    assert_eq!(flag["code"], code);
                    assert_eq!(flag["foot"], "fore_L");
                    assert_eq!(flag["frame"], observed["frame"]);
                    assert_eq!(flag["class"], "physical");
                    assert_eq!(flag["blocking"], false);
                    assert_eq!(flag["reference"], Value::Null);
                }
                trials.push(json!({"amplitudeOfLegLength":fraction,"observed":observed,
                    "flagged":!flags.is_empty()}));
            }
            assert_eq!(trials.first().unwrap()["flagged"], false);
            assert_eq!(trials.last().unwrap()["flagged"], true);
            rows.push(
                json!({"fixture":case,"metric":key,"foot":"fore_L","control":base[key],
                "seeded":changed[key],"screenLegLengths":0.08,"blocking":false,
                "isolatedPulses":trials}),
            );
        }
    };
    let (recipe, build) = walk();
    calibrate("beagle", &recipe, build);
    for (case, pairs, brisk) in [("four", 2, false), ("six", 3, false), ("brisk", 2, true)] {
        let mut v = gb_tools::ops::new_recipe("control", "quadruped").unwrap();
        v["clay"]["voxel"] = json!(0.019);
        v["motion"] = json!({"wholeBody":true,"include":["walk"]});
        if pairs == 3 {
            let mut mid = v["limbs"][0].clone();
            mid["uid"] = json!("middle");
            mid["mount"]["bind"] = json!(["r3", "r4", 0.1]);
            v["limbs"].as_array_mut().unwrap().push(mid);
        }
        if brisk {
            v["motion"]["style"] = json!({"frequency":2.1});
            v["motion"]["walkSpeed"] = json!(1.4);
        }
        let recipe = Recipe::from_value(v).unwrap();
        let build = pipeline::build_asset(
            &recipe,
            &BuildOptions {
                dense: true,
                ..Default::default()
            },
        )
        .unwrap();
        if brisk {
            let observed = measure(&build.glb, &recipe);
            let support = &observed["ground"]["support"];
            assert_eq!(support["criterion"], "predictedCaptureRegion");
            let samples = support["samples"].as_array().unwrap();
            assert!(samples
                .iter()
                .all(|s| s["horizonComplete"] == true && s["marginM"].is_number()));
            assert!(samples.iter().any(|s| s["upcomingFootfalls"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["cycle"] == 1)));
            assert!(support["worstMargin"]["ofLegLength"].as_f64().unwrap() > 0.);
        }
        calibrate(case, &recipe, &build);
    }
    if let Some(path) = std::env::var_os("GB_CONTACT_LEDGER") {
        std::fs::write(path, serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    }
}

#[test]
fn angular_seam_calibration_across_exported_body_plans() {
    let mut rows = Vec::new();
    for (case, name, target) in [
        ("beagle", "walk", "tail_tip"),
        ("moth", "wingbeat", "forewing_tip_L"),
        ("ray", "pelagic_cruise", "tail_tip"),
    ] {
        let owned;
        let (recipe, build) = if case == "beagle" {
            let (recipe, build) = walk();
            (recipe, build)
        } else {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples")
                .join(case)
                .join("recipe.json");
            let recipe = Recipe::load(&path).unwrap();
            owned = pipeline::build_asset(
                &recipe,
                &BuildOptions {
                    clips: Some(vec![name.into()]),
                    voxel: Some(0.018),
                    ..Default::default()
                },
            )
            .unwrap();
            (recipe, &owned)
        };
        let bone = *build.asset.bone_index.get(target).unwrap_or_else(|| {
            panic!(
                "{case}: {}",
                json!(build.asset.bone_index.keys().collect::<Vec<_>>())
            )
        });
        let check = |bytes: &[u8]| {
            behavior::report(&GlbAsset::load(bytes).unwrap(), &recipe).unwrap()["clips"][name]
                .clone()
        };
        let original = &build.clips[0];
        let clean = check(&build.glb);
        if case != "beagle" {
            assert_eq!(clean["ground"]["status"], "inapplicable");
        }
        let mut clip = original.clone();
        let mut angles = clip
            .tracks
            .iter()
            .find_map(|tr| match &tr.channel {
                Channel::Rotation(v) if tr.bone == bone => Some(v.clone()),
                _ => None,
            })
            .unwrap_or_else(|| vec![QID.map(|x| x as f32); original.times.len()]);
        let before_end = angles.len() - 2;
        angles[before_end] = quat_mul(
            angles[before_end].map(f64::from),
            quat_axis_angle([0., 1., 0.], 0.55),
        )
        .map(|x| x as f32);
        set_track(&mut clip, bone, Channel::Rotation(angles));
        let seeded = check(&export(build, clip));
        let joint = |report: &Value| {
            report["joints"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["bone"] == target)
                .unwrap()
                .clone()
        };
        let control = joint(&clean);
        let fault = joint(&seeded);
        for (key, tolerance) in [("closureM", 1e-8), ("orientationClosureDegrees", 1e-4)] {
            let a = control[key].as_f64().unwrap();
            let b = fault[key].as_f64().unwrap();
            assert!(a < tolerance && b < tolerance, "{case}/{key}: {a} vs {b}");
        }
        assert!(
            finding(&clean, "motion.angularVelocitySeam", target).is_none(),
            "{case}: {control}"
        );
        let flag = finding(&seeded, "motion.angularVelocitySeam", target)
            .unwrap_or_else(|| panic!("{case}: {fault}"));
        assert_eq!(flag["blocking"], false);
        assert_eq!(
            flag["frame"].as_u64().unwrap() + 1,
            seeded["samples"].as_u64().unwrap()
        );
        let clean_flags: Vec<_> = clean["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["code"] == "motion.angularVelocitySeam")
            .collect();
        rows.push(json!({"fixture":case,"clip":name,"seedRadians":0.55,
            "control":control,"seeded":fault,"finding":flag,
            "unmodifiedClipAngularFindings":clean_flags,"groundStatus":clean["ground"]["status"]}));
    }
    if let Some(path) = std::env::var_os("GB_ANGULAR_SEAM_LEDGER") {
        std::fs::write(path, serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    }
}
