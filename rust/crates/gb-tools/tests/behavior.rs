//! Faults are introduced after baking and then exported through the GLB writer.
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
#[path = "common/legacy_motion.rs"]
mod legacy_motion;
use gb_core::{math::*, Recipe};
use gb_gltf::{Document, Material, MeshData};
use gb_motion::{Channel, Clip, Track};
use gb_render::scene::GlbAsset;
use gb_tools::{behavior, gates, pipeline, BuildOptions, BuildResult};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

fn walk() -> (Recipe, &'static BuildResult) {
    static FIXTURE: OnceLock<(Recipe, BuildResult)> = OnceLock::new();
    let (recipe, output) = FIXTURE.get_or_init(|| {
        let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
        recipe.0["motion"]["trunkFlexibility"] = json!("flexible");
        let feet=[("fore_L",0.),("hind_R",0.),("fore_R",0.5),("hind_L",0.5)];
        let mut clip=authored_bodies::authored_cycle(&recipe.0,&feet,1.1,0.75,[0.,0.,0.16],0.062,-0.045,true);
        clip["tracks"]["bone:tail_0.rotation"]=json!([[0,0,0,0],[0.55,0,12,0],[1.1,0,0,0]]);
        clip["tracks"]["bone:spine2.rotation"]=json!([[0,0,0,0],[0.275,0,4,0],[0.825,0,-4,0],[1.1,0,0,0]]);
        recipe.0["motion"]["clips"]["walk"]=clip;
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
fn exported_walk_detects_seeded_contact_and_loop_faults() {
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
    assert_eq!(finding(&measured, "motion.velocitySeam", "tail_tip").unwrap()["blocking"],false);
    // The seam remains advisory, but this intentionally injected translation
    // now also violates the actual zero-range tail-tip joint contract.
    let illegal=finding(&measured,"motion.jointLimit","tail_tip").expect("undeclared injected local translation");
    assert_eq!(illegal["channel"],"translation");
    assert_eq!(illegal["status"],"undeclared");
    assert_eq!(illegal["blocking"],true);
    assert!(illegal["maxExcess"].as_f64().unwrap()>0.09,"{illegal}");
    assert!(measured["findings"].as_array().unwrap().iter().all(|f|
        f["blocking"]==false||(f["code"]=="motion.jointLimit"&&f["bone"]=="tail_tip"&&f["channel"]=="translation")));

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
        panic!("expected a tail root animation");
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
fn exported_frozen_trunk_keeps_contacts_and_rigid_control_is_clean() {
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

/// A frozen export is tested against actual post-bake mutations, never
/// against a newly loosened recipe. Actual channels use irregular clocks.
#[test]
fn explicit_joint_limits_are_checked_on_the_reimported_pose() {
    let mut r=gb_tools::ops::new_recipe("contract_probe","blank").unwrap();
    r["clay"]["voxel"]=json!(0.02);
    r["scale"]=json!({"metersPerUnit":0.7});
    r["skeleton"]=json!({"joints":[
        {"id":"probe","parent":"chest","at":[0.04,0.09,0.05],"radius":0.03,
            "constraint":{"type":"hinge","axis":[1,0,0],"min":10,"max":50,"reference":20}},
        {"id":"fixed","parent":"probe","at":[0.06,0.02,0.03],"radius":0.02,"constraint":{"type":"fixed"}},
        {"id":"zero","parent":"chest","at":[-0.04,0.06,0.04],"radius":0.02}
    ]});
    r["rig"]["constraints"]=json!({"chest":{"translation":[[-0.04,0.04],[0,0],[0,0]],"scale":[[1,1],[0.8,1.2],[1,1]]}});
    r["parts"]=json!([{"uid":"slider","part":"prims","mount":{"bind":["r0","r1",0.3],"theta":25},
        "params":{"slide":{"axis":[0,1,1],"range":[-0.02,0.06]},"shapes":[{"type":"plate","length":0.08,"width":0.03,"thickness":0.012}]}}]);
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","ground":false,"loop":false,"length":1,
        "rootMotion":[[0,0,0,0,0],[0.4,0.02,0,0.04,8],[1,0.06,0,0.12,15]],
        "tracks":{"bone:probe.rotation":[[0,20,0,0],[1,25,0,0]]}}}});
    let recipe=Recipe::from_value(r).unwrap();
    let opts=BuildOptions{dense:true,texture:64,ao_rays:4,..Default::default()};
    let build=pipeline::build_asset(&recipe,&opts).unwrap();
    let read=|bytes:&[u8],recipe:&Recipe|{
        gates::check_some(bytes,recipe,&json!({"errors":0}),None,&["clips"]).unwrap()
    };
    let good=read(&build.glb,&recipe);
    assert_eq!(good["gates"][1]["pass"],true,"{}",good["gates"][1]);
    let contract=&good["jointLimitContract"];
    assert_eq!(contract["status"],"measured");
    assert_eq!(contract["sourceMatch"],true);
    let rows=|report:&Value|report["jointLimitContract"]["clips"]["act"]["rows"].as_array().unwrap().clone();
    assert_eq!(rows(&good).iter().filter(|r|r["status"]=="sceneJourney").count(),2);
    let s=build.sidecar["jointMotionContract"]["metersPerUnit"].as_f64().unwrap();
    let baseline=gb_game::meta::with_authored_root_motion(&build.clips[0],s).unwrap();
    let doc=||export_document(&build,baseline.clone());
    let ids=&build.asset.bone_index;
    let local=|i:usize|build.asset.bones[i].parent.map_or(build.asset.bones[i].rest,|p|sub(build.asset.bones[i].rest,build.asset.bones[p].rest));
    let track=|node:usize,channel:gb_gltf::Channel|gb_gltf::Track{joint:node,times:vec![0.,0.137,1.],channel};
    let rot=|a:V3,d:f64|quat_axis_angle(a,d.to_radians()).map(|x|x as f32);
    let alter=|node:usize,ch:gb_gltf::Channel|{
        let mut d=doc();
        let kind=std::mem::discriminant(&ch);
        d.animations[0].tracks.retain(|t|t.joint!=node||std::mem::discriminant(&t.channel)!=kind);
        d.animations[0].tracks.push(track(node,ch));
        d.to_glb().unwrap()
    };
    let v3=|node:usize,delta:V3| [local(node),add(local(node),scale(delta,s)),local(node)].map(|p|p.map(|v|v as f32)).to_vec();
    let probe=ids["probe"];let fixed=ids["fixed"];let zero=ids["zero"];let chest=ids["chest"];let slider=ids["slider"];
    let q=rot([1.,0.,0.],20.);
    let valid=alter(probe,gb_gltf::Channel::Rotation(vec![q,q.map(|v|-v),q]));
    assert_eq!(read(&valid,&recipe)["jointLimitContract"]["blocking"],false);
    let tests=[
        (probe,"rotation","declared",gb_gltf::Channel::Rotation(vec![q,rot([1.,0.,0.],-30.),q])),
        (probe,"rotation","declared",gb_gltf::Channel::Rotation(vec![q,rot([0.,0.,1.],20.),q])),
        (fixed,"rotation","fixed",gb_gltf::Channel::Rotation(vec![QID.map(|v|v as f32),q,QID.map(|v|v as f32)])),
        (zero,"rotation","undeclared",gb_gltf::Channel::Rotation(vec![QID.map(|v|v as f32),q,QID.map(|v|v as f32)])),
        (chest,"translation","declared",gb_gltf::Channel::Translation(v3(chest,[0.,0.03,0.]))),
        (slider,"translation","nativeSlide",gb_gltf::Channel::Translation(v3(slider,[0.01,0.,0.]))),
        (chest,"scale","declared",gb_gltf::Channel::Scale(vec![[1.;3],[1.,1.3,1.],[1.;3]])),
        (0,"scale","undeclared",gb_gltf::Channel::Scale(vec![[1.;3],[1.1,1.,1.],[1.;3]])),
    ];
    for (node,path,status,ch) in tests{
        let bad=alter(node,ch);
        let measured=read(&bad,&recipe);
        let found=rows(&measured);
        let fault=found.iter().find(|r|r["node"]==node&&r["channel"]==path).unwrap();
        assert_eq!(fault["code"],"motion.jointLimit","{fault}");
        assert_eq!(fault["status"],status);
        assert_eq!(fault["severity"],"error");
        if path=="rotation" {
            assert_eq!(fault["valueUnits"],"unit quaternion xyzw");
            assert_eq!(fault["limitUnits"],"radians");
            assert_eq!(fault["excessUnits"],"deg");
        }
        assert!((fault["time"].as_f64().unwrap()-0.137).abs()<1e-5,"{fault}");
        assert_eq!(measured["gates"][1]["pass"],false);
        let file=gates::check_file(&bad,GlbAsset::load(&bad).unwrap(),&[],&json!({"errors":0})).unwrap();
        assert_eq!(rows(&file),found,"same actual local contract in standalone and recipe checks");
        assert_eq!(file["gates"][1]["pass"],false);
    }
    let allowed=alter(chest,gb_gltf::Channel::Translation(v3(chest,[0.03,0.,0.])));
    assert_eq!(read(&allowed,&recipe)["jointLimitContract"]["blocking"],false);
    let allowed=alter(slider,gb_gltf::Channel::Translation(v3(slider,scale(norm([0.,1.,1.]),0.04))));
    assert_eq!(read(&allowed,&recipe)["jointLimitContract"]["blocking"],false);
    let allowed=alter(chest,gb_gltf::Channel::Scale(vec![[1.;3],[1.,1.1,1.],[1.;3]]));
    assert_eq!(read(&allowed,&recipe)["jointLimitContract"]["blocking"],false);
    let changed=alter(0,gb_gltf::Channel::Translation(v3(0,[0.03,0.,0.])));
    assert_eq!(read(&changed,&recipe)["jointLimitContract"]["blocking"],true,"root travel provenance must not waive altered channel");
    let mut mismatch=recipe.clone();
    mismatch.0["skeleton"]["joints"][0]["constraint"]["max"]=json!(90);
    let report=read(&build.glb,&mismatch);
    assert_eq!(report["jointLimitContract"]["sourceMatch"],false);
    assert_eq!(report["gates"][1]["pass"],false);
    assert_eq!(rows(&report),rows(&good),"measure the frozen actual contract despite mismatch");
    let mut scale_changed=recipe.clone();
    scale_changed.0["scale"]["metersPerUnit"]=json!(0.8);
    assert_eq!(read(&build.glb,&scale_changed)["jointLimitContract"]["sourceMatch"],false);
    let mut expectations_only=recipe.clone();
    expectations_only.0["expectations"]["clips"]=json!(["act"]);
    assert_eq!(read(&build.glb,&expectations_only)["jointLimitContract"]["sourceMatch"],true);
    let mut conflicting=doc();
    conflicting.scene_extras.as_mut().unwrap()["jointMotionContract"]["rows"][slider]["intent"]["translation"]["source"]=json!("/rig/constraints/slider");
    let report=read(&conflicting.to_glb().unwrap(),&recipe);
    assert_eq!(report["jointLimitContract"]["status"],"malformed");
    // A partially declared file participates in both physical views, but
    // its frozen actual joint contract is scored only once.
    let mut partial=doc();
    let extras=partial.animations[0].extras.as_mut().unwrap().as_object_mut().unwrap();
    extras.remove("type");extras.remove("grounded");
    partial.animations[0].tracks.push(track(fixed,gb_gltf::Channel::Rotation(vec![QID.map(|v|v as f32),q,QID.map(|v|v as f32)])));
    let dir=std::env::temp_dir().join(format!("gb-partly-declared-contract-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file=dir.join("partial.glb");
    std::fs::write(&file,partial.to_glb().unwrap()).unwrap();
    let report=gb_tools::check_file::check(&file,&[]).unwrap();
    assert_eq!(report["partlyDeclaredClips"].as_array().unwrap().len(),1);
    assert_eq!(report["jointLimitContract"]["status"],"measured");
    assert_eq!(report["gates"][1]["pass"],false);
    assert_eq!(report["gates"][1]["detail"]["jointLimits"].as_array().unwrap().iter().filter(|r|r["bone"]=="fixed").count(),1);
    let _=std::fs::remove_dir_all(dir);
    let mut missing=doc();
    missing.scene_extras.as_mut().unwrap().as_object_mut().unwrap().remove("jointMotionContract");
    let report=read(&missing.to_glb().unwrap(),&recipe);
    assert_eq!(report["jointLimitContract"]["status"],"unmeasured");
    let mut malformed=doc();
    malformed.scene_extras.as_mut().unwrap()["jointMotionContract"]["rows"][probe]["name"]=json!("wrong");
    let report=read(&malformed.to_glb().unwrap(),&recipe);
    assert_eq!(report["jointLimitContract"]["status"],"malformed");
    assert_eq!(report["gates"][1]["pass"],false);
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
    calibrate("walker", &recipe, build);
    for (case, pairs, brisk) in [("four", 2, false), ("six", 3, false), ("brisk", 2, true)] {
        let mut v = bodies::walker("control");
        v["clay"]["voxel"] = json!(0.019);
        v["motion"]["include"]=json!(["walk"]);
        if pairs == 3 {
            let mut mid = v["limbs"][0].clone();
            mid["uid"] = json!("middle");
            mid["mount"]["bind"] = json!(["r3", "r4", 0.1]);
            v["limbs"].as_array_mut().unwrap().push(mid);
        }
        let (feet,period,duty,stride) = if pairs==3 {
            (vec![("fore_L",0.2389561),("fore_R",0.5620943),("hind_L",0.4053503),("hind_R",0.9062504),("middle_L",0.0690431),("middle_R",0.7336450)],1./1.8013124,0.7610439,1.2144445/1.8013124)
        } else if brisk {
            (vec![("fore_L",0.3354220952594509),("fore_R",0.596785782570079),("hind_L",0.8419548806743777),("hind_R",0.1035981551367934)],1./3.6993613538371766,0.6645779047405491,1.4/3.6993613538371766)
        } else {
            (vec![("fore_L",0.),("hind_R",0.),("fore_R",0.5),("hind_L",0.5)],1.1,0.75,0.16)
        };
        v["motion"]["clips"]["walk"]=authored_bodies::authored_cycle(&v,&feet,period,duty,[0.,0.,stride],0.062,-0.045,true);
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
            // Exercise the old explicit diagnostic on real authored motion.
            // A finite written journey is not extrapolated past its final
            // key, even when the pose loops; its late horizon is unknown.
            let mut legacy=GlbAsset::load(&build.glb).unwrap();
            legacy.glb.json["animations"][0]["extras"]["globberator"]["stabilityCriterion"]=json!("predictedCaptureRegion");
            let explicit=measure(&legacy_motion::glb_bytes(&legacy),&recipe);
            let support=&explicit["ground"]["support"];
            assert_eq!(support["criterion"],"predictedCaptureRegion");
            let samples=support["samples"].as_array().unwrap();
            assert!(samples.iter().any(|s|s["horizonComplete"]==true&&s["marginM"].is_number()),"{support}");
            let last=samples.last().unwrap();
            assert!(last["horizonComplete"]==false&&last["marginM"].is_null(),"{last}");
            // The same linear journey, expressed as historical in-place
            // playback with its measured forward speed, can borrow next-lap
            // footfalls. Keep the traveling build for the seeded screens.
            legacy_motion::legacy_in_place(&mut legacy);
            let observed = measure(&legacy_motion::glb_bytes(&legacy), &recipe);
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
        ("walker", "walk", "tail_tip"),
        ("flyer", "flap", "forewing_tip_L"),
        ("swimmer", "cruise", "tail_tip"),
    ] {
        let owned;
        let (recipe, build) = if case == "walker" {
            let (recipe, build) = walk();
            (recipe, build)
        } else {
            let body = if case == "flyer" { bodies::flyer(case) } else { bodies::swimmer(case) };
            let recipe = Recipe::from_value(body).unwrap();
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
        if case != "walker" {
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

/// Native loose tissue has a radial skin-displacement authority, not a
/// general joint translation/rotation permission. Reimport with a scaled
/// parent and a deliberately edited native channel.
#[test]
fn native_loose_contract_measures_actual_parent_scale_and_radial_bound(){
    let mut r=gb_tools::ops::new_recipe("loose_contract","blank").unwrap();
    r["clay"]["voxel"]=json!(0.02);
    r["scale"]=json!({"metersPerUnit":0.7});
    r["loose"]=json!({"belly":{"frame":{"station":"r0"},"host":"pelvis","mask":{"sphere":[0,-0.12,0.5]},"radius":0.06,
        "falloff":0.16,"max":0.08,"freq":2.0,"damping":0.2,"gravity":0,"inertia":0}});
    r["rig"]["constraints"]["pelvis"]=json!({"scale":[[0.5,2.0],[1,1],[1,1]]});
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","ground":false,"length":1,"tracks":{
        "bone:loose_belly.translation":[[0,0.04,0,0],[1,0.04,0,0]]}}}});
    let recipe=Recipe::from_value(r.clone()).unwrap();
    let opts=BuildOptions{dense:true,texture:64,ao_rays:1,..Default::default()};
    let build=pipeline::build_asset(&recipe,&opts).unwrap();
    let read=|bytes:&[u8],recipe:&Recipe|gates::check_some(bytes,recipe,&json!({"errors":0}),None,&["clips"]).unwrap();
    let row=|report:&Value|report["jointLimitContract"]["clips"]["act"]["rows"].as_array().unwrap().iter()
        .find(|r|r["bone"]=="loose_belly"&&r["channel"]=="translation").unwrap().clone();
    let clean=read(&build.glb,&recipe);
    assert_eq!(clean["jointLimitContract"]["blocking"],false,"{clean}");
    assert_eq!(row(&clean)["status"],"nativeLoose");
    assert_eq!(row(&clean)["path"],"/loose/belly/max");
    let s=build.sidecar["jointMotionContract"]["metersPerUnit"].as_f64().unwrap();
    let i=build.asset.bone_index["loose_belly"];
    let p=build.asset.bones[i].parent.unwrap();
    assert_eq!(p,build.asset.bone_index["pelvis"]);
    let bind=sub(build.asset.bones[i].rest,build.asset.bones[p].rest);
    let mut doc=export_document(&build,build.clips[0].clone());
    // The exporter can carry explicit low-level scale tracks even though
    // ordinary authored bone tracks do not expose a scale command.
    let set_parent_scale=|d:&mut Document,x:f32|{
        d.animations[0].tracks.retain(|t|t.joint!=p||!matches!(t.channel,gb_gltf::Channel::Scale(_)));
        d.animations[0].tracks.push(gb_gltf::Track{joint:p,times:vec![0.,1.],channel:gb_gltf::Channel::Scale(vec![[x,1.,1.];2])});
    };
    set_parent_scale(&mut doc,2.);
    let add_translation=|d:&mut Document,x:f64|{
        d.animations[0].tracks.retain(|t|t.joint!=i||!matches!(t.channel,gb_gltf::Channel::Translation(_)));
        // build.asset is already scaled to metres.
        let v=add(bind,[x*s,0.,0.]).map(|x|x as f32);
        d.animations[0].tracks.push(gb_gltf::Track{joint:i,times:vec![0.,1.],channel:gb_gltf::Channel::Translation(vec![v,v])});
    };
    add_translation(&mut doc,0.075);
    let legal=row(&read(&doc.to_glb().unwrap(),&recipe));
    assert_eq!(legal["blocking"],false,"{legal}");
    assert!((legal["value"].as_f64().unwrap()-0.075).abs()<1e-6,"{legal}");
    add_translation(&mut doc,0.11);
    let fault=row(&read(&doc.to_glb().unwrap(),&recipe));
    assert_eq!(fault["blocking"],true,"{fault}");
    assert!((fault["maxExcess"].as_f64().unwrap()-0.03).abs()<1e-6,"{fault}");
    set_parent_scale(&mut doc,0.5);
    let half=row(&read(&doc.to_glb().unwrap(),&recipe));
    assert_eq!(half["blocking"],false,"{half}");
    assert!((half["value"].as_f64().unwrap()-0.0275).abs()<1e-6,"{half}");
    let mut changed=r.clone();changed["loose"]["belly"]["max"]=json!(0.07);
    assert_eq!(read(&build.glb,&Recipe::from_value(changed).unwrap())["jointLimitContract"]["sourceMatch"],false);
    let mut no_provenance=export_document(&build,build.clips[0].clone());
    add_translation(&mut no_provenance,0.04);
    no_provenance.animations[0].extras.as_mut().unwrap()["jointMotionProvenance"].as_object_mut().unwrap().remove("nativeLoose");
    assert_eq!(read(&no_provenance.to_glb().unwrap(),&recipe)["jointLimitContract"]["blocking"],true);
    let mut wrong=export_document(&build,build.clips[0].clone());
    let q=quat_axis_angle([1.,0.,0.],0.2).map(|v|v as f32);
    wrong.animations[0].tracks.push(gb_gltf::Track{joint:i,times:vec![0.,1.],channel:gb_gltf::Channel::Rotation(vec![q,q])});
    wrong.animations[0].tracks.push(gb_gltf::Track{joint:i,times:vec![0.,1.],channel:gb_gltf::Channel::Scale(vec![[1.2,1.,1.];2])});
    let faults=read(&wrong.to_glb().unwrap(),&recipe);
    let rows=faults["jointLimitContract"]["clips"]["act"]["rows"].as_array().unwrap();
    for path in ["rotation","scale"]{
        assert!(rows.iter().any(|r|r["bone"]=="loose_belly"&&r["channel"]==path&&r["blocking"]==true),"{faults}");
    }
    let mut short=r.clone();short["motion"]["fps"]=json!(1);
    let err=pipeline::build_asset(&Recipe::from_value(short.clone()).unwrap(),&opts).err().unwrap().to_string();
    assert!(err.contains("at least four baked keys"),"{err}");
    short["motion"]["clips"]["act"]["tracks"]["bone:loose_belly.translation"]=json!([[0,0,0,0],[1,0,0,0]]);
    let short_recipe=Recipe::from_value(short).unwrap();
    let short_build=pipeline::build_asset(&short_recipe,&opts).unwrap();
    let short_check=read(&short_build.glb,&short_recipe);
    assert_eq!(row(&short_check)["status"],"nativeLooseUnsimulated","{short_check}");
    assert_eq!(short_check["jointLimitContract"]["blocking"],false);
    r["motion"]["clips"]["act"]["tracks"]["bone:loose_belly.translation"]=json!([[0,0.18,0,0],[1,0.18,0,0]]);
    let err=pipeline::build_asset(&Recipe::from_value(r.clone()).unwrap(),&opts).err().unwrap().to_string();
    assert!(err.contains("native loose")&&err.contains("/loose/belly/max"),"{err}");
    r["motion"]["clips"]["act"]["tracks"]["bone:loose_belly.translation"]=json!([[0,0,0,0],[1,0,0,0]]);
    r["motion"]["clips"]["act"]["tracks"]["bone:loose_belly.rotation"]=json!([[0,10,0,0],[1,10,0,0]]);
    assert!(pipeline::build_asset(&Recipe::from_value(r).unwrap(),&opts).is_err());
}
