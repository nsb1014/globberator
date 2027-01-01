//! Stiff thin pieces, and rows of them, from the recipe to the exported file.
use gb_core::Recipe;
use gb_tools::cmd::dispatch;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-rows-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn run(args: &[&str]) -> anyhow::Result<Value> { dispatch(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()) }

/// A blank trunk with an arm that carries a fan of quills, a crest along the
/// back that swells in the middle, and scales along each flank.
fn recipe(first_quill: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("rows", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.012);
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.7), "theta": 20},
        "segments": [[0.3, 0.05, 0], [0.3, -0.02, -0.05]], "radii": [0.045, 0.035, 0.025]}]);
    r["parts"] = json!([
        {"uid": "crest", "part": "prims", "orient": "surface", "mount": {"bind": bind(0.1), "theta": 90}, "inset": 0.01,
         "params": {"shapes": [{"type": "plate", "length": 0.06, "width": 0.05, "thickness": 0.012, "yaw": 90}]},
         "row": {"count": 5, "to": [{"t": 0.5, "params": {"shapes": [{"length": 0.16, "width": 0.12}]}},
            {"t": 1, "mount": {"bind": bind(0.9)}, "params": {"shapes": [{"length": 0.05, "width": 0.04}]}}]}},
        {"uid": "quill", "part": "prims", "onLimb": "arm", "at": first_quill, "theta": 180, "orient": "native",
         "params": {"joint": true, "pitch": -90, "yaw": 0, "shapes": [{"type": "plate", "length": 0.28, "width": 0.06, "thickness": 0.003, "cup": 25}]},
         "row": {"count": 8, "to": {"at": 0.95, "params": {"yaw": 60, "shapes": [{"length": 0.4}]}}}},
        {"uid": "scale", "part": "prims", "orient": "surface", "mirror": true, "mount": {"bind": bind(0.1), "theta": 0}, "inset": 0.004,
         "params": {"pitch": -75, "shapes": [{"type": "plate", "length": 0.07, "width": 0.06}]}, "row": {"count": 4, "to": {"mount": {"bind": bind(0.5)}}}}]);
    let mut tracks = serde_json::Map::new();
    for k in 1..=8 {
        // Each intentionally moving left quill is a Y hinge. The matching
        // right quills and other static plates have no motion range.
        r["rig"]["constraints"][format!("quill_{k}_L")]=json!({"type":"hinge","axis":[0,1,0],"min":0,"max":3*k});
        tracks.insert(format!("bone:quill_{k}_L.rotation"), json!([[0, 0, 0, 0], [0.5, 0, 3 * k, 0], [1, 0, 0, 0]]));
    }
    r["motion"] = json!({"include": ["fan"], "clips": {"fan": {"length": 1, "loop": true, "tracks": tracks}}});
    r
}

fn check(d: &std::path::Path, r: &Value) -> (Value, Value) {
    check_selected(d,r,"clips,ground,pieces,overlap,stretch,bend")
}
fn check_selected(d: &std::path::Path, r: &Value, selected:&str) -> (Value, Value) {
    let p = d.join("r.json");
    std::fs::write(&p, r.to_string()).unwrap();
    let v = run(&["check", "--only", selected, p.to_str().unwrap(), "--out", d.join("out").to_str().unwrap(), "--texture", "128", "--lods", "9000,3000"]).unwrap();
    let report = serde_json::from_slice(&std::fs::read(d.join("out/rows.report.json")).unwrap()).unwrap();
    (v, report)
}

#[test]
fn pieces_stay_stiff_on_their_own_joint_through_every_detail_level() {
    let d = dir("export");
    let (v, report) = check(&d, &recipe(0.4));
    assert_eq!(v["pass"], true, "{v}");
    // Each piece is measured against what carries it, and all are seated.
    let c = &report["connections"];
    assert_eq!(c["implied"], json!([]), "{c}");
    let on: BTreeMap<&str, (&str, &str)> = c["connections"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap(), (c["mode"].as_str().unwrap(), c["targets"][0].as_str().unwrap()))).collect();
    assert_eq!((on["quill_8_R"], on["crest_3"], on["scale_4_L"], on["arm_L"]), (("overlap", "arm_R"), ("overlap", "body"), ("overlap", "body"), ("weld", "body")));

    let glb = gb_gltf::Glb::parse(&std::fs::read(d.join("out/rows.glb")).unwrap()).unwrap();
    let j = &glb.json;
    let regions: Vec<&str> = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
    let joints: Vec<&str> = j["skins"][0]["joints"].as_array().unwrap().iter().map(|n| j["nodes"][n.as_u64().unwrap() as usize]["name"].as_str().unwrap()).collect();
    assert_eq!(j["meshes"].as_array().unwrap().len(), 2);
    for m in j["meshes"].as_array().unwrap() {
        let mut seen = BTreeSet::new();
        for p in m["primitives"].as_array().unwrap() {
            let read = |k: &str| glb.read(p["attributes"][k].as_u64().unwrap() as usize).unwrap().0;
            let (region, joint, weight) = (read("_REGION"), read("JOINTS_0"), read("WEIGHTS_0"));
            for (i, r) in region.iter().enumerate() {
                let name = regions[*r as usize];
                if !name.starts_with("quill") { continue; }
                seen.insert(name);
                for k in 0..4 { if weight[4 * i + k] > 0.0 { assert_eq!(joints[joint[4 * i + k] as usize], name, "{}: a quill bends", m["name"]); } }
            }
        }
        assert_eq!(seen.len(), 16, "{}: {seen:?}", m["name"]);
    }
}

#[test]
fn a_piece_nobody_can_see_is_a_warning_unless_a_clip_brings_it_out() {
    // The first quill starts so near the shoulder that the trunk swallows it.
    // It touches the next one, so it is not loose.
    let among=dir("among");
    let (v, report) = check(&among, &recipe(0.12));
    assert_eq!(report["buried"], json!(["quill_1_L", "quill_1_R"]));
    assert_eq!(v["pass"], true, "{v}");
    let flags: Vec<&Value> = report["flags"].as_array().unwrap().iter().filter(|f| f["source"] == "buried").collect();
    assert_eq!(flags.iter().map(|f| (&f["piece"], &f["blocking"])).collect::<Vec<_>>(), [(&json!("quill_1_L"), &json!(false)), (&json!("quill_1_R"), &json!(false))]);
    // Clear of the shoulder, all of them show.
    let clear=dir("clear");
    assert_eq!(check_selected(&clear, &recipe(0.4),"all").1["buried"], json!([]));
    // Ordinary pieces findings really cleared, even though this version
    // did not request the older named-only joint sweep.
    let before=gb_tools::delta::Checked::baseline(&among.join("out")).unwrap();
    let after=gb_tools::delta::Checked::baseline(&clear.join("out")).unwrap();
    let compared=gb_tools::delta::compare(&before,&after).unwrap();
    assert_eq!(compared["uncomparedChecks"],json!(["bend"]));
    for f in flags {
        assert!(compared["flags"]["cleared"].as_array().unwrap().contains(&f["look"]),"{compared}");
    }
    // A pin inside the trunk, still, then slid out of its back in a clip.
    let pin = |y: f64| {
        let mut r = recipe(0.4);
        let bind = r["parts"][0]["mount"]["bind"].clone();
        r["rig"].as_object_mut().unwrap().remove("constraints");
        r["rig"]["constraints"]["pin"]=json!({"translation":[[0,0],[0,0.5],[0,0]]});
        r["parts"] = json!([{"uid": "pin", "part": "prims", "orient": "native", "inset": 0.12, "mount": {"bind": bind, "theta": 90},
            "params": {"joint": true, "shapes": [{"type": "plate", "length": 0.03, "width": 0.02, "thickness": 0.005}]}}]);
        r["motion"] = json!({"include": ["out"], "clips": {"out": {"length": 1, "loop": true, "tracks": {"bone:pin.translation": [[0, 0, 0, 0], [0.5, 0, y, 0], [1, 0, 0, 0]]}}}});
        let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() }).unwrap();
        b.report["buried"].clone()
    };
    assert_eq!((pin(0.0), pin(0.5)), (json!(["pin"]), json!([])));
}

#[test]
fn a_row_is_one_entry_to_edit_and_many_parts_to_build() {
    let d = dir("edit");
    let r = recipe(0.4);
    let lay = gb_rig::layout(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    // Evenly spaced and mirrored, widest in the middle.
    let at = |b: &str| lay.bones.iter().find(|x| x.name == b).unwrap().position;
    let (l, rt) = (at("quill_5_L"), at("quill_5_R"));
    assert!((l[0] + rt[0]).abs() < 1e-9 && (l[2] - rt[2]).abs() < 1e-9);
    let height = |k: usize| { let i = lay.regions.iter().position(|n| *n == format!("crest_{k}")).unwrap() as u32;
        let m = &lay.meshes[lay.mesh_region.iter().position(|&x| x == i).unwrap()]; m.positions.chunks(3).map(|p| p[1]).fold(f32::MIN, f32::max) };
    assert!(height(3) > height(2) && height(2) > height(1) && height(4) > height(5));

    let p = d.join("r.json");
    let path = p.to_str().unwrap();
    std::fs::write(&p, r.to_string()).unwrap();
    let described = run(&["describe", path]).unwrap();
    let rows: Vec<&Value> = described["items"].as_array().unwrap().iter().filter(|i| i["row"].is_object()).collect();
    assert_eq!(rows.iter().map(|i| (i["uid"].as_str().unwrap(), i["row"]["last"].as_str().unwrap())).collect::<Vec<_>>(), [("crest", "crest_5"), ("quill", "quill_8"), ("scale", "scale_4")]);
    // One change to the entry changes them all, and it is still one entry.
    let (ops, next) = (d.join("ops.json"), d.join("next.json"));
    std::fs::write(&ops, json!([{"op": "set", "path": "/parts/1/row/count", "value": 12}]).to_string()).unwrap();
    run(&["apply", path, ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
    let edited: Value = serde_json::from_slice(&std::fs::read(&next).unwrap()).unwrap();
    assert_eq!((edited["parts"].as_array().unwrap().len(), &edited["parts"][1]["row"]["count"]), (3, &json!(12)));
    // The whole row, and one piece of it, can be framed by name.
    run(&["render", next.to_str().unwrap(), "--views", "part:crest,part:crest_2", "--size", "64x64", "--out", d.join("v").to_str().unwrap()]).unwrap();
}

#[test]
fn a_kept_import_belongs_to_its_part_and_not_to_the_body() {
    let mut r = recipe(0.4);
    let m = gb_parts::plate::plate(&json!({"length": 0.1, "width": 0.05})).unwrap().to_json();
    r["rig"].as_object_mut().unwrap().remove("constraints");
    r["parts"] = json!([{"uid": "badge", "part": "prims", "orient": "surface", "mount": {"bind": r["parts"][0]["mount"]["bind"], "theta": 90}, "params": {"shapes": [{"type": "mesh", "keep": true, "mesh": m}]}}]);
    let lay = gb_rig::layout(&Recipe::from_value(r).unwrap()).unwrap();
    assert_eq!(lay.mesh_region.iter().map(|&i| lay.regions[i as usize].as_str()).collect::<Vec<_>>(), ["badge"]);
}

/// Scales down a body that swells and narrows, on a trunk that also bends.
#[test]
fn flush_pieces_lie_along_the_body_wherever_it_narrows() {
    let build = |orient: &str| {
        let mut r = gb_tools::ops::new_recipe("scaled", "blank").unwrap();
        r["spine"] = json!([(0.0, 0.42, -0.9, 0.03), (0.05, 0.36, -0.4, 0.1), (0.08, 0.38, 0.0, 0.2), (0.0, 0.36, 0.4, 0.1), (-0.05, 0.3, 0.7, 0.03)].iter().enumerate()
            .map(|(i, (x, y, z, w))| json!({"id": format!("s{i}"), "x": x, "y": y, "z": z, "w": w, "h": w})).collect::<Vec<_>>());
        r["rig"] = json!({"spine": [{"name": "pelvis", "station": "s0"}, {"name": "chest", "station": "s4"}]});
        r["parts"] = json!([{"uid": "scale", "part": "prims", "orient": orient, "mirror": true, "mount": {"bind": ["s0", "s4", 0.85], "theta": 40},
            "params": {"pitch": -72, "shapes": [{"type": "plate", "length": 0.09, "width": 0.05, "thickness": 0.006}]}, "row": {"count": 12, "to": {"mount": {"bind": ["s0", "s4", 0.15]}}}}]);
        gb_rig::layout(&Recipe::from_value(r).unwrap()).unwrap()
    };
    // How far each piece's far end stands out of the body.
    let heights = |lay: &gb_rig::Layout, side: &str| -> Vec<f64> {
        (1..=12).map(|k| {
            let region = lay.regions.iter().position(|n| *n == format!("scale_{k}{side}")).unwrap() as u32;
            let m = &lay.meshes[lay.mesh_region.iter().position(|&x| x == region).unwrap()];
            let tip: Vec<f64> = m.positions[m.positions.len() - 3..].iter().map(|&x| x as f64).collect();
            lay.primitives.iter().map(|q| q.sdf([tip[0], tip[1], tip[2]])).fold(f64::INFINITY, f64::min)
        }).collect()
    };
    assert!(heights(&build("surface"), "_L").iter().any(|h| *h < 0.0), "the plain seat no longer buries any, so this proves nothing");
    let lay = build("flush");
    let (l, r) = (heights(&lay, "_L"), heights(&lay, "_R"));
    for h in l.iter().chain(&r) { assert!((0.01..0.05).contains(h), "{l:?} {r:?}"); }
}

/// A broad slab beside the trunk, and a blade that passes through its middle.
#[test]
fn a_piece_that_must_keep_clear_cannot_pass_through_between_corners() {
    let run = |up: f64| {
        let mut r = recipe(0.4);
        let mount = json!({"bind": r["parts"][0]["mount"]["bind"], "theta": 90});
        r["motion"] = json!({"include": []});
        r["rig"].as_object_mut().unwrap().remove("constraints");
        r["parts"] = json!([
            {"uid": "slab", "part": "prims", "orient": "native", "mount": mount, "params": {"shapes": [{"type": "plate", "length": 0.8, "width": 0.8, "thickness": 0.01, "segments": [1, 2], "center": [0, 0.5, 0], "pitch": 90}]}},
            {"uid": "blade", "part": "prims", "orient": "native", "mount": mount, "connect": [{"mode": "clear", "to": "slab", "gap": 0.02}],
             "params": {"shapes": [{"type": "plate", "length": 0.8, "width": 0.3, "thickness": 0.01, "segments": [1, 2], "center": [0.05, up, -0.4]}]}}]);
        let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() }).unwrap();
        b.report["connections"]["connections"].as_array().unwrap().iter().find(|c| c["name"] == "blade").unwrap().clone()
    };
    let through = run(0.3);
    assert_eq!((&through["pass"], &through["faults"][0]["code"], &through["lods"][0]["minDistance"]), (&json!(false), &json!("attachment.tooClose"), &json!(0.0)), "{through}");
    assert!(through["lods"][0]["restDistance"].as_f64().unwrap() > 0.02, "a corner is close enough to catch this without the crossing test: {through}");
    let apart = run(0.6);
    assert_eq!(apart["pass"], true, "{apart}");
}

/// Whiskers that vary, clump and swing, on a body that turns, measured in the
/// exported file.
#[test]
fn an_uneven_row_is_uneven_in_the_exported_file() {
    let mut r = recipe(0.4);
    let bind = r["parts"][0]["mount"]["bind"].clone();
    let at = |t: f64| { let mut b = bind.clone(); b[2] = json!(t); b };
    r["limbs"] = json!([]);
    r["rig"].as_object_mut().unwrap().remove("constraints");
    r["rig"]["constraints"]["pelvis"]=json!({"type":"hinge","axis":[0,1,0],"min":0,"max":25});
    // Native appendage dynamics have a deliberate 15-degree default
    // angular excursion. Both moving spans, not their terminal sockets,
    // receive that bounded stable frame.
    for k in 1..=6 { for side in ["L","R"] { for bone in [format!("whisker_{k}_{side}"),format!("whisker_{k}_1_{side}")] {
        r["rig"]["constraints"][bone]=json!({"type":"swing","axis":[0,1,0],"up":[0,0,1],"cone":15,"twist":[-15,15]});
    } } }
    r["parts"] = json!([{"uid": "whisker", "part": "prims", "orient": "native", "mirror": true, "mount": {"bind": at(0.2), "theta": 10}, "inset": 0.01,
        "params": {"pitch": 0, "chain": [[0, 0, 0], [0, 0.1, 0], [0, 0.2, 0]], "dynamics": {"freq": 1.5, "damping": 0.3},
            "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.2, 0], "r": [0.012, 0.008]}]},
        "row": {"count": 6, "to": {"mount": {"bind": at(0.8)}, "params": {"dynamics": {"freq": 6}}}, "clump": {"size": 3, "by": 0.6}, "seed": 3,
            "vary": {"params": {"chain": [0, 0, [0, 0.04, 0]], "shapes": [{"b": [0, 0.04, 0]}]}}}}]);
    r["motion"] = json!({"include": ["turn"], "clips": {"turn": {"length": 2, "loop": false, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [0.3, 0, 25, 0], [2, 0, 25, 0]]}}}});
    let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, dense: true, ..Default::default() }).unwrap();
    let g = gb_render::scene::GlbAsset::load(&b.glb).unwrap();
    let of = |all: &[(String, [f64; 3])], name: String| all.iter().find(|j| j.0 == name).unwrap_or_else(|| panic!("no {name}")).1;
    let rest = g.joint_positions(None, 0.0).unwrap();
    let tall = |k: usize| of(&rest, format!("whisker_{k}_end_L"))[1] - of(&rest, format!("whisker_{k}_L"))[1];
    for k in 1..=6 {
        for joint in [format!("whisker_{k}"), format!("whisker_{k}_end")] {
            let (l, r) = (of(&rest, format!("{joint}_L")), of(&rest, format!("{joint}_R")));
            assert!((l[0] + r[0]).abs() < 1e-5 && (l[1] - r[1]).abs() < 1e-5 && (l[2] - r[2]).abs() < 1e-5, "{joint}: {l:?} {r:?}");
        }
        assert!((0.159..=0.241).contains(&tall(k)));
    }
    let heights: Vec<f64> = (1..=6).map(tall).collect();
    assert!(heights.windows(2).all(|w| (w[0] - w[1]).abs() > 1e-3) && heights.iter().any(|h| (h - 0.2).abs() > 0.01), "{heights:?}");
    let gap = |k: usize| of(&rest, format!("whisker_{}_L", k + 1))[2] - of(&rest, format!("whisker_{k}_L"))[2];
    assert!(gap(3) > 3.0 * gap(2) && (gap(1) - gap(2)).abs() < 1e-3 && (gap(4) - gap(5)).abs() < 1e-3, "{} {} {}", gap(1), gap(2), gap(3));
    // The body turns, and the stiffer end of the row leans furthest first.
    // Nothing sets the order within a group.
    let poses: Vec<_> = (0..=120).map(|i| g.joint_positions(Some("turn"), i as f64 / 60.0).unwrap()).collect();
    let peak = |k: usize| {
        let lean: Vec<f64> = poses.iter().map(|p| { let (a, b) = (of(p, format!("whisker_{k}_L")), of(p, format!("whisker_{k}_end_L"))); (a[0] - b[0]).hypot(a[2] - b[2]) }).collect();
        let most = (0..lean.len()).max_by(|a, b| lean[*a].total_cmp(&lean[*b])).unwrap();
        (most, lean[most])
    };
    let peaks: Vec<(usize, f64)> = (1..=6).map(peak).collect();
    assert!(peaks.iter().all(|p| p.1 > 1e-3) && peaks[..3].iter().all(|soft| peaks[3..].iter().all(|stiff| soft.0 > stiff.0)), "{peaks:?}");
}
