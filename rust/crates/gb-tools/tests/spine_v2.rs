//! Phase 2 exit tests from docs/construction-roadmap.md: version 2 stations
//! with x, roll and section extents, the explicit migration, and the phase 2
//! row of the swimmer integration slice, asserted on the resolver and on the
//! exported GLB. Everything runs through the command handler shared by the
//! CLI and MCP. Legacy version 1 controls stay pinned in `legacy_controls.rs`.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Resolver tolerance in recipe units.
const RESOLVER: f64 = 1e-5;
/// Tolerance for positions decoded from float32 GLB matrices.
const GLB: f64 = 1e-4;
/// The integration slice's station move.
const DX: f64 = 0.35;
/// The sail's chain, as `describe --examples` writes it.
const CHAIN: [V3; 3] = [[0.0, 0.0, 0.0], [0.0, 0.12, 0.0], [0.0, 0.22, 0.0]];

/// The integration slice swimmer: the blank template with station `mid` and
/// bone `bend`, the example sail on `mid`, and an authored swim.
fn swimmer(version: u64, mid_x: Option<f64>) -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["version"] = json!(version);
    // The voxel `build` uses in these tests, so resolver and GLB ground the same clay.
    r["clay"]["voxel"] = json!(0.016);
    let mut mid = json!({"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18});
    if let Some(x) = mid_x { mid["x"] = json!(x); }
    r["spine"].as_array_mut().unwrap().insert(1, mid);
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
    r["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
    r
}

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

fn delta(a: V3, b: V3) -> V3 { sub(b, a) }

fn assert_close(what: &str, got: V3, want: V3, tol: f64) {
    assert!(len(sub(got, want)) <= tol, "{what}: got {got:?}, want {want:?} (tolerance {tol})");
}

/// Independent transported frame for the swimmer's curve. It interpolates the
/// stations with the shared PCHIP but carries the lateral axis by projection
/// over many small steps, not by the engine's double reflection.
fn reference_frame(stations: &[V3], s_end: f64) -> (V3, V3, V3, V3) {
    let mut arc = vec![0.0];
    for w in stations.windows(2) { arc.push(arc.last().unwrap() + len(sub(w[1], w[0]))); }
    let rows: Vec<Vec<f64>> = stations.iter().map(|p| p.to_vec()).collect();
    let f = gb_core::Pchip::new(&arc, &rows);
    let at = |s: f64| { let v = f.eval(s.clamp(0.0, *arc.last().unwrap())); [v[0], v[1], v[2]] };
    let h = 1e-6;
    let tangent = |s: f64| norm(sub(at(s + h), at((s - h).max(0.0))));
    let t0 = tangent(0.0);
    let mut l = norm(cross([0.0, 1.0, 0.0], t0));
    if l[0] < 0.0 { l = scale(l, -1.0); }
    let steps = 200_000;
    for k in 1..=steps {
        let t = tangent(s_end * k as f64 / steps as f64);
        l = norm(sub(l, scale(t, dot(l, t))));
    }
    let t = tangent(s_end);
    (at(s_end), t, l, cross(t, l))
}

/// A decoded top render as a mask of trunk pixels: darker than the floor,
/// its grid and the soft shadow.
fn top_mask(recipe: &Path, out: &Path) -> (usize, usize, Vec<bool>) {
    cli(&["render", recipe.to_str().unwrap(), "--views", "top", "--size", "240x180", "--out", out.to_str().unwrap()]).unwrap();
    let (w, h, px) = gb_render::image::Image::load_png(&std::fs::read(out.join("top.png")).unwrap()).unwrap();
    let luma = |i: usize| 0.299 * px[4 * i] as f64 + 0.587 * px[4 * i + 1] as f64 + 0.114 * px[4 * i + 2] as f64;
    (w, h, (0..w * h).map(|i| luma(i) < 170.0).collect())
}

/// How far the middle of the trunk sits below the line through its ends, in
/// pixels, in a top render. The review camera frames each creature itself,
/// so this compares the trunk with its own ends. Image down is world +X.
fn sag(w: usize, h: usize, m: &[bool]) -> f64 {
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| m[y * w + x])).collect();
    let (a, b) = (cols[0], *cols.last().unwrap());
    let row = |x: usize| { let r: Vec<usize> = (0..h).filter(|&y| m[y * w + x]).collect(); r.iter().sum::<usize>() as f64 / r.len() as f64 };
    let at = |f: f64| row(a + ((b - a) as f64 * f).round() as usize);
    at(0.5) - 0.5 * (at(0.12) + at(0.88))
}

#[test]
fn version_1_ignores_x_roll_and_extents_and_builds_unchanged() {
    let tmp = scratch("v2-legacy");
    let control = save(&tmp, "control.json", &swimmer(1, None));
    let mut r = swimmer(1, None);
    for (k, v) in [("x", json!(DX)), ("roll", json!(30)), ("left", json!(0.3)), ("ventral", json!(0.05)), ("exponent", json!(4))] {
        r["spine"][1][k] = v;
    }
    let ignored = save(&tmp, "ignored.json", &r);
    let res = cli(&["rig", "resolve", ignored.to_str().unwrap()]).unwrap();
    let paths: Vec<&str> = res["warnings"].as_array().unwrap().iter().map(|w| w["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["/spine/1/x", "/spine/1/roll", "/spine/1/left", "/spine/1/ventral", "/spine/1/exponent"]);
    assert!(res["warnings"][0]["fix"].as_str().unwrap().contains("migrate RECIPE --to 2"), "{}", res["warnings"][0]);
    assert_eq!(resolver_rest(&ignored), resolver_rest(&control));
    assert_eq!(top_mask(&ignored, &tmp.join("top_ignored")), top_mask(&control, &tmp.join("top_control")));
    let (a, b) = (build(&control, &tmp.join("glb_control")), build(&ignored, &tmp.join("glb_ignored")));
    assert_eq!(digest(&a), digest(&b), "an ignored version 1 field changed the GLB");
}

#[test]
fn migration_applies_ignored_fields_into_a_new_file_and_is_idempotent() {
    let tmp = scratch("v2-migrate");
    let src = save(&tmp, "offset_v1.json", &swimmer(1, Some(DX)));
    let before = digest(&src);
    let out = tmp.join("offset_v2.json");
    let res = cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(digest(&src), before, "migrate changed its source");
    assert_eq!((res["from"].as_u64(), res["to"].as_u64(), res["unchanged"].as_bool()), (Some(1), Some(2), Some(false)));
    assert_eq!(res["applied"], json!([{"path": "/spine/1/x", "station": "mid", "field": "x", "value": DX}]));
    // The sail's mount frame is turned from world axes once x applies, so the
    // migration keeps its version 1 orientation explicitly and says so.
    assert_eq!(res["pinned"].as_array().unwrap().len(), 1, "{res}");
    assert_eq!(res["pinned"][0]["path"], "/parts/0/mount/frame");
    let moved: Vec<&str> = res["moved"].as_array().unwrap().iter().map(|m| m["bone"].as_str().unwrap()).collect();
    assert_eq!(moved, ["bend", "sail", "sail_1", "sail_end"], "{res}");
    assert_eq!(res["moved"][0]["delta"], json!([DX, 0.0, 0.0]));
    let v2 = read_json(&out);
    assert_eq!(v2["version"], 2);
    assert_eq!(v2["parts"][0]["mount"]["frame"], "world");

    // Migrating again names the same content and writes it unchanged.
    let again = tmp.join("again.json");
    let res = cli(&["migrate", out.to_str().unwrap(), "--to", "2", "--out", again.to_str().unwrap()]).unwrap();
    assert_eq!(res["unchanged"], true);
    assert_eq!(std::fs::read(&again).unwrap(), std::fs::read(&out).unwrap(), "migrating twice changed the file");

    // An existing destination, an unknown field or a version 2 violation
    // fails before anything is written.
    let err = cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", out.to_str().unwrap()]).unwrap_err();
    assert!(format!("{err:#}").contains("new file"), "{err:#}");
    let mut odd = swimmer(1, None);
    odd["colour"] = json!("red");
    let odd = save(&tmp, "odd.json", &odd);
    let dest = tmp.join("odd_v2.json");
    let err = cli(&["migrate", odd.to_str().unwrap(), "--to", "2", "--out", dest.to_str().unwrap()]).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code, d.path.as_str()), ("recipe.unknownField", "/colour"));
    assert!(!dest.exists());
    let zero = fixture_dir().join("legacy/zero_radius.recipe.json");
    let dest = tmp.join("zero_v2.json");
    let err = cli(&["migrate", zero.to_str().unwrap(), "--to", "2", "--out", dest.to_str().unwrap()]).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code, d.path.as_str()), ("recipe.invalidField", "/spine/0/w"));
    assert!(!dest.exists());
}

#[test]
fn migrating_a_planar_trunk_keeps_its_rig() {
    let tmp = scratch("v2-planar");
    let src = save(&tmp, "control_v1.json", &swimmer(1, None));
    let out = tmp.join("control_v2.json");
    let res = cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!((res["applied"].clone(), res["pinned"].clone(), res["moved"].clone()), (json!([]), json!([]), json!([])), "{res}");
    let (a, b) = (resolver_rest(&src), resolver_rest(&out));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (k, p) in &a { assert_close(k, b[k], *p, RESOLVER); }
}

#[test]
fn swimmer_slice_station_move_follows_the_transported_frame() {
    let tmp = scratch("v2-slice");
    let control = save(&tmp, "control.json", &swimmer(2, None));
    let offset = save(&tmp, "offset.json", &swimmer(2, Some(DX)));
    for p in [&control, &offset] {
        let res = cli(&["rig", "resolve", p.to_str().unwrap()]).unwrap();
        assert!(res.get("warnings").is_none(), "a version 2 recipe reported {}", res["warnings"]);
    }

    // Resolver world rest. Assembly grounds the creature, which moves every
    // trunk bone by the same vertical shift g; the station delta is measured
    // relative to that shift and is exactly the authored +0.35 X.
    let (rc, ro) = (resolver_rest(&control), resolver_rest(&offset));
    let g_c = delta([0.0, 0.5, -0.5], rc["pelvis"]);
    let g_o = delta([0.0, 0.5, -0.5], ro["pelvis"]);
    for (bone, at) in [("pelvis", [0.0, 0.5, -0.5]), ("chest", [0.0, 0.5, 0.5])] {
        assert_close(bone, rc[bone], add(at, g_c), RESOLVER);
        assert_close(bone, ro[bone], add(at, g_o), RESOLVER);
    }
    assert!(g_o[0] == 0.0 && g_o[2] == 0.0, "grounding is vertical: {g_o:?}");
    assert_close("bend (control)", rc["bend"], add([0.0, 0.63, 0.0], g_c), RESOLVER);
    assert_close("bend (offset)", ro["bend"], add([DX, 0.63, 0.0], g_o), RESOLVER);
    let moved = sub(delta(rc["bend"], ro["bend"]), delta(g_c, g_o));
    assert_close("bend moves by the station delta", moved, [DX, 0.0, 0.0], RESOLVER);

    // The same on the exported GLB, decoded from its inverse bind matrices.
    let (gc, go) = (build(&control, &tmp.join("glb_control")), build(&offset, &tmp.join("glb_offset")));
    let (bc, bo) = (glb_bind_positions(&gc), glb_bind_positions(&go));
    for (bone, p) in &rc { if let Some(b) = bc.get(bone) { assert_close(&format!("{bone} control GLB vs resolver"), *b, *p, GLB); } }
    for (bone, p) in &ro { if let Some(b) = bo.get(bone) { assert_close(&format!("{bone} offset GLB vs resolver"), *b, *p, GLB); } }
    let ground = sub(delta(bc["pelvis"], bo["pelvis"]), [0.0, 0.0, 0.0]);
    assert!(ground[0].abs() <= GLB && ground[2].abs() <= GLB, "{ground:?}");
    assert_close("chest shares the grounding shift", delta(bc["chest"], bo["chest"]), ground, GLB);
    let d = delta(bc["bend"], bo["bend"]);
    assert!((d[0] - DX).abs() <= GLB, "GLB bend moved {d:?} in X, want {DX}");
    assert_close("GLB bend moves by the station delta", sub(d, ground), [DX, 0.0, 0.0], GLB);

    // The sail's mount point is computed in the transported frame. Check the
    // engine's frame report against an independent transport.
    let mid = |x: f64| [[0.0, 0.5, -0.5], [x, 0.63, 0.0], [0.0, 0.5, 0.5]];
    for (path, x, rest, g) in [(&control, 0.0, &rc, g_c), (&offset, DX, &ro, g_o)] {
        let frames = cli(&["describe", path.to_str().unwrap()]).unwrap()["frames"].clone();
        let st = &frames["stations"][1];
        assert_eq!(st["id"], "mid");
        let v3 = |v: &Value| -> V3 { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) };
        let stations = mid(x);
        let s_mid = len(sub(stations[1], stations[0]));
        let (c, t, l, u) = reference_frame(&stations, s_mid);
        assert_close("mid centre", v3(&st["center"]), c, 1e-6);
        assert_close("mid tangent", v3(&st["tangent"]), t, 1e-5);
        assert_close("mid lateral", v3(&st["lateral"]), l, 1e-5);
        assert_close("mid up", v3(&st["up"]), u, 1e-5);
        // theta 90, depth 0.15 of the dorsal extent 0.18, along the local up.
        let mount = add(c, scale(u, 0.18 * 0.15));
        let m = &frames["mounts"][0];
        assert_eq!((m["uid"].as_str(), m["frame"].as_str()), (Some("sail"), Some("local")));
        assert_close("sail mount point", v3(&m["point"]), mount, RESOLVER);
        // Descendant joints sit at the mount turned into the local frame.
        for (k, bone) in ["sail_1", "sail_end"].iter().enumerate() {
            let local = CHAIN[k + 1];
            let want = add(add(mount, add(add(scale(l, local[0]), scale(u, local[1])), scale(t, local[2]))), g);
            assert_close(&format!("{bone} at x={x}"), rest[*bone], want, RESOLVER);
        }
        // Assembly re-pivots a part's root joint into its clay (a volume
        // pivot), so the root stays within one clay voxel of the mount.
        assert_close(&format!("sail root at x={x}"), rest["sail"], add(mount, g), 0.016);
    }
    let lateral_tilt = {
        let f = cli(&["describe", offset.to_str().unwrap()]).unwrap()["frames"]["stations"][1]["lateral"].clone();
        f[1].as_f64().unwrap()
    };
    assert!(lateral_tilt.abs() > 1e-3, "the offset trunk's frame should turn at mid");

    // The decoded top view changes: the control is straight from above and
    // the offset trunk bows toward +X at mid.
    let (w, h, mc) = top_mask(&control, &tmp.join("top_control"));
    let (_, _, mo) = top_mask(&offset, &tmp.join("top_offset"));
    let changed = mc.iter().zip(&mo).filter(|(a, b)| a != b).count();
    assert!(changed > 500, "top-view mask changed by only {changed} pixels");
    let (sc, so) = (sag(w, h, &mc), sag(w, h, &mo));
    assert!(sc.abs() < 3.0, "the control trunk bows {sc} px from above");
    assert!(so > 15.0, "the offset trunk bows {so} px toward +X, expected a clear bend");

    // The reimported GLB still carries swim, and only swim.
    assert_eq!(glb_animations(&gc), ["swim"]);
    assert_eq!(glb_animations(&go), ["swim"]);
}

/// Each exit shape builds a valid GLB and a frame report with orthonormal axes.
#[test]
fn straight_vertical_s_bend_rolled_and_tight_trunks_build() {
    let tmp = scratch("v2-shapes");
    let st = |id: &str, x: f64, y: f64, z: f64| json!({"id": id, "x": x, "y": y, "z": z, "w": 0.12, "h": 0.12});
    let shapes: Vec<(&str, Value)> = vec![
        ("straight", json!([st("a", 0.0, 0.5, -0.5), st("b", 0.0, 0.5, 0.0), st("c", 0.0, 0.5, 0.5)])),
        ("vertical", json!([st("a", 0.0, 0.2, 0.0), st("b", 0.0, 0.6, 0.0), st("c", 0.0, 1.0, 0.0)])),
        ("s_bend", json!([st("a", 0.0, 0.5, -0.6), st("b", 0.2, 0.5, -0.2), st("c", -0.2, 0.5, 0.2), st("d", 0.0, 0.5, 0.6)])),
        ("rolled", json!([
            {"id": "a", "y": 0.5, "z": -0.5, "w": 0.1, "h": 0.1, "roll": 0},
            {"id": "b", "x": 0.1, "y": 0.55, "z": 0.0, "left": 0.22, "right": 0.08, "dorsal": 0.16, "ventral": 0.06, "exponent": 3, "roll": 35},
            {"id": "c", "y": 0.5, "z": 0.5, "w": 0.1, "h": 0.1, "roll": 70}])),
        ("tight", json!([st("a", 0.0, 0.5, -0.5), st("b", 0.0, 0.5, 0.0), st("c", 0.3, 0.5, 0.25), st("d", 0.55, 0.5, 0.0)])),
    ];
    for (name, spine) in shapes {
        let n = spine.as_array().unwrap().len();
        let ids: Vec<String> = spine.as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect();
        let r = json!({"format": "globberator3js.recipe", "version": 2, "name": name, "clay": {"voxel": 0.008},
            "spine": spine, "rig": {"spine": [{"name": "pelvis", "station": ids[0]}, {"name": "chest", "station": ids[n - 1]}]},
            "body": {"part": "spine_body", "params": {}}, "limbs": [], "parts": [], "motion": {"include": []}});
        let path = save(&tmp, &format!("{name}.json"), &r);
        let frames = cli(&["describe", path.to_str().unwrap()]).unwrap_or_else(|e| panic!("{name}: {e:#}"))["frames"].clone();
        for s in frames["samples"].as_array().unwrap() {
            let v = |k: &str| -> V3 { [0, 1, 2].map(|i| s[k][i].as_f64().unwrap()) };
            let (t, l, u) = (v("tangent"), v("lateral"), v("up"));
            assert!(dot(t, l).abs() < 1e-5 && dot(t, u).abs() < 1e-5 && dot(l, u).abs() < 1e-5, "{name} frame at u={}", s["u"]);
            assert!(len(sub(cross(l, u), t)) < 1e-5, "{name} frame is left-handed at u={}", s["u"]);
        }
        let glb = build(&path, &tmp.join(name));
        assert_eq!(glb_skins(&glb), 1, "{name}");
    }
}

#[test]
fn version_2_rejects_unknown_fields_bad_values_and_folds_with_a_pointer() {
    let tmp = scratch("v2-strict");
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, &str, &str)> = vec![
        ("unknown top-level", Box::new(|r: &mut Value| { r["colour"] = json!("red"); }), "recipe.unknownField", "/colour"),
        ("unknown station field", Box::new(|r: &mut Value| { r["spine"][1]["girth"] = json!(1); }), "recipe.unknownField", "/spine/1/girth"),
        ("non-number", Box::new(|r: &mut Value| { r["spine"][1]["x"] = json!("left"); }), "recipe.invalidField", "/spine/1/x"),
        ("zero radius", Box::new(|r: &mut Value| { r["spine"][1]["left"] = json!(0); }), "recipe.invalidField", "/spine/1/left"),
        // A base radius is checked even when both side extents override it.
        ("zero w under extents", Box::new(|r: &mut Value| {
            r["spine"][1]["w"] = json!(0); r["spine"][1]["left"] = json!(0.16); r["spine"][1]["right"] = json!(0.2);
        }), "recipe.invalidField", "/spine/1/w"),
        ("negative h under extents", Box::new(|r: &mut Value| {
            r["spine"][1]["h"] = json!(-0.1); r["spine"][1]["dorsal"] = json!(0.2); r["spine"][1]["ventral"] = json!(0.15);
        }), "recipe.invalidField", "/spine/1/h"),
        ("coincident", Box::new(|r: &mut Value| { r["spine"][1]["y"] = json!(0.5); r["spine"][1]["z"] = json!(-0.5); }), "spine.coincident", "/spine/1"),
        ("reversal", Box::new(|r: &mut Value| { r["spine"][2]["z"] = json!(-0.4); r["spine"][2]["y"] = json!(0.6); }), "spine.reversal", "/spine/1"),
        ("fold", Box::new(|r: &mut Value| {
            r["spine"] = json!([{"id": "a", "y": 0.5, "z": -0.4, "w": 0.25, "h": 0.25}, {"id": "b", "y": 0.5, "z": 0.0, "w": 0.25, "h": 0.25},
                {"id": "c", "x": 0.18, "y": 0.5, "z": 0.12, "w": 0.25, "h": 0.25}, {"id": "d", "x": 0.3, "y": 0.5, "z": -0.05, "w": 0.25, "h": 0.25}]);
            r["rig"]["spine"] = json!([{"name": "pelvis", "station": "a"}, {"name": "chest", "station": "d"}]);
            r["parts"] = json!([]);
        }), "spine.foldover", "/spine"),
    ];
    for (name, edit, code, path) in cases {
        let mut r = swimmer(2, None);
        edit(&mut r);
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let out = tmp.join(format!("{}_out", name.replace(' ', "_")));
        let before = digest(&p);
        let err = cli(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(name);
        assert_eq!(digest(&p), before);
        assert!(!out.join("creature.glb").exists(), "{name} wrote a GLB");
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: no diagnostic: {err:#}"));
        assert_eq!((d.code, d.path.as_str()), (code, path), "{name}: {d:?}");
        if code == "spine.foldover" { assert!(["b", "c", "d"].contains(&d.id.as_str()), "{d:?}"); }
        if code == "spine.reversal" { assert!(d.fix.contains("Insert a station"), "{d:?}"); }
    }
}

/// A paired seated part on a bent trunk: the right instance sits at the
/// mount mirrored across the transported lateral axis, not across world X,
/// and hangs from the same trunk bone as the left.
#[test]
fn paired_seated_parts_mirror_across_the_local_lateral_axis() {
    let tmp = scratch("v2-pairs");
    let with_ears = |version: u64, x: Option<f64>| {
        let mut r = swimmer(version, x);
        r["parts"].as_array_mut().unwrap().push(json!({"uid": "ear", "part": "prims", "orient": "face", "mirror": true, "params": bead(true),
            "mount": {"bind": ["r0", "mid", 1], "theta": 40, "depth": 1}}));
        r
    };
    let v3 = |v: &Value| -> V3 { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) };
    // Seated attachments (surface point, normal) and transform parents, per side,
    // in recipe space before assembly re-pivots the root joints.
    let attachments = |path: &Path| -> Vec<(V3, V3, String)> {
        let g = cli(&["rig", "resolve", path.to_str().unwrap()]).unwrap();
        ["left", "right"].iter().map(|side| {
            let i = g["anatomy"]["instances"].as_array().unwrap().iter()
                .find(|i| i["id"]["uid"] == "ear" && i["id"]["side"] == *side).unwrap();
            (v3(&i["attachment"]["point"]), v3(&i["attachment"]["normal"]), i["transformParent"].as_str().unwrap().to_string())
        }).collect()
    };
    let reflect = |p: V3, c: V3, l: V3| sub(p, scale(l, 2.0 * dot(sub(p, c), l)));
    let world_mirror = |p: V3| [-p[0], p[1], p[2]];

    // A planar version 2 trunk places the pair exactly as version 1 does.
    let v1 = attachments(&save(&tmp, "v1.json", &with_ears(1, None)));
    let planar = attachments(&save(&tmp, "planar.json", &with_ears(2, None)));
    assert_eq!(planar, v1, "a planar version 2 trunk moved a seated pair");
    assert_eq!(v1[1].0, world_mirror(v1[0].0));

    let offset = save(&tmp, "offset.json", &with_ears(2, Some(DX)));
    let frames = cli(&["describe", offset.to_str().unwrap()]).unwrap()["frames"].clone();
    let st = &frames["stations"][1];
    let (c, l) = (v3(&st["center"]), v3(&st["lateral"]));
    let ears: Vec<&Value> = frames["mounts"].as_array().unwrap().iter().filter(|m| m["uid"] == "ear").collect();
    assert_eq!(ears.iter().map(|m| m["side"].as_str().unwrap()).collect::<Vec<_>>(), ["L", "R"], "{frames}");
    // The mount points and normals are exact local mirrors.
    assert_close("ear_R mount", v3(&ears[1]["point"]), reflect(v3(&ears[0]["point"]), c, l), RESOLVER);
    let n = v3(&ears[0]["normal"]);
    assert_close("ear_R mount normal", v3(&ears[1]["normal"]), sub(n, scale(l, 2.0 * dot(n, l))), RESOLVER);
    // Each side is then seated on its own clay, so the seat holds the local
    // mirror to the difference between the inner and outer side of the bend.
    let [left, right]: [(V3, V3, String); 2] = attachments(&offset).try_into().unwrap();
    assert_close("ear_R seat", right.0, reflect(left.0, c, l), 1e-3);
    assert_close("ear_R seat normal", right.1, sub(left.1, scale(l, 2.0 * dot(left.1, l))), 1e-3);
    assert!(len(sub(right.0, world_mirror(left.0))) > 0.05, "ear_R sits at the world-X mirror {:?}", right.0);
    assert_eq!((left.2.as_str(), right.2.as_str()), ("bend", "bend"), "both sides hang from the station's bone");

    // `surface` inverts the right mount point in the local frame.
    let p = v3(&ears[1]["point"]);
    let q = cli(&["surface", offset.to_str().unwrap(), &p[0].to_string(), &p[1].to_string(), &p[2].to_string()]).unwrap();
    assert!(q["side"].as_str().unwrap().starts_with("right (-lateral"), "{q}");
    assert!((q["mount"]["theta"].as_f64().unwrap() - 40.0).abs() < 0.1, "{q}");
    assert!((q["mount"]["depth"].as_f64().unwrap() - 1.0).abs() < 1e-3, "{q}");
    assert_eq!(q["trunkBone"], "bend");
}

/// `rig edit` takes a world delta. On a bent version 2 trunk a limb pair is
/// authored in its mount frame, so the left joint moves by the delta and the
/// right joint by its reflection across the mount's lateral axis, in both
/// construct and pivot mode.
#[test]
fn rig_edit_moves_a_turned_limb_pair_by_the_world_delta() {
    let tmp = scratch("v2-rig-edit");
    let mut r = swimmer(2, Some(DX));
    r["limbs"] = json!([{"uid": "fin", "generator": "chain", "role": "fin",
        "mount": {"bind": ["r0", "mid", 1], "theta": -10, "depth": 0.9},
        "segments": [[0.12, -0.03, 0], [0.1, -0.02, -0.03]], "radii": [0.035, 0.025, 0.012]}]);
    let base = save(&tmp, "base.json", &r);
    let frames = cli(&["describe", base.to_str().unwrap()]).unwrap()["frames"].clone();
    let l: V3 = [0, 1, 2].map(|i| frames["stations"][1]["lateral"][i].as_f64().unwrap());
    assert!(l[1].abs() > 0.1, "the probe needs a tilted lateral axis, got {l:?}");
    let d: V3 = [0.0, 0.03, 0.02];
    let reflected = sub(d, scale(l, 2.0 * dot(d, l)));
    let before = resolver_rest(&base);
    for mode in ["construct", "pivot"] {
        let next = tmp.join(format!("{mode}.json"));
        cli(&["rig", "edit", base.to_str().unwrap(), "--mode", mode, "--bone", "fin_1_L",
            "--delta", "0,0.03,0.02", "--mirror", "--out", next.to_str().unwrap()]).unwrap();
        let after = resolver_rest(&next);
        // Remove any change in grounding with the station-bound trunk bone.
        let g = delta(before["bend"], after["bend"]);
        let moved = |b: &str| sub(delta(before[b], after[b]), g);
        assert_close(&format!("{mode} fin_1_L"), moved("fin_1_L"), d, RESOLVER);
        assert_close(&format!("{mode} fin_1_R"), moved("fin_1_R"), reflected, RESOLVER);
        assert!(len(sub(moved("fin_1_R"), [-d[0], d[1], d[2]])) > 1e-3, "{mode} mirrored across world X");
        if mode == "construct" {
            assert_close("construct fin_end_L", moved("fin_end_L"), d, RESOLVER);
            assert_close("construct fin_end_R", moved("fin_end_R"), reflected, RESOLVER);
        }
    }
}

/// `surface` inverts the same section model mounts use. Each side of a limb
/// pair mounted on a bent trunk's off-axis, asymmetric superellipse section
/// is queried, and the probe is rebuilt from the answer and resolved: its
/// mount on the queried side lands on the queried point and its resolved root
/// joints match the original's. An ellipse section is the control.
#[test]
fn surface_answers_remount_on_superellipse_and_ellipse_sections() {
    let tmp = scratch("v2-surface");
    let limb = |uid: &str, mount: Value| json!({"uid": uid, "generator": "chain", "role": "fin", "mount": mount,
        "segments": [[0.05, 0, 0], [0.04, 0, 0]], "radii": [0.02, 0.015, 0.01]});
    let v3 = |v: &Value| -> V3 { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) };
    for (name, exponent) in [("superellipse", 4.0), ("ellipse", 2.0)] {
        let mut r = swimmer(2, Some(DX));
        for (k, v) in [("left", 0.16), ("right", 0.22), ("dorsal", 0.2), ("ventral", 0.12), ("roll", 12.0), ("exponent", exponent)] {
            r["spine"][1][k] = json!(v);
        }
        r["limbs"] = json!([limb("probe", json!({"bind": ["r0", "mid", 0.85], "theta": 50, "depth": 1}))]);
        let base = save(&tmp, &format!("{name}.json"), &r);
        let mounts = |path: &Path, uid: &str| -> Vec<V3> {
            cli(&["describe", path.to_str().unwrap()]).unwrap()["frames"]["mounts"].as_array().unwrap().iter()
                .filter(|m| m["uid"] == uid).map(|m| v3(&m["point"])).collect()
        };
        // Resolved root joints, relative to `bend` so grounding cancels.
        let roots = |path: &Path, uid: &str| -> [V3; 2] {
            let rest = resolver_rest(path);
            ["_L", "_R"].map(|s| sub(rest[&format!("{uid}_0{s}")], rest["bend"]))
        };
        let queried = mounts(&base, "probe");
        assert_eq!(queried.len(), 2, "{name}: expected a mirrored pair");
        let seated = roots(&base, "probe");
        for (k, side) in ["left", "right"].iter().enumerate() {
            let p = queried[k];
            let q = cli(&["surface", base.to_str().unwrap(), &p[0].to_string(), &p[1].to_string(), &p[2].to_string()]).unwrap();
            assert!(q["side"].as_str().unwrap().starts_with(side), "{name} {side}: {q}");
            assert!((q["mount"]["depth"].as_f64().unwrap() - 1.0).abs() < 1e-5, "{name} {side}: {q}");
            assert!((q["mount"]["theta"].as_f64().unwrap() - 50.0).abs() < 1e-3, "{name} {side}: {q}");
            // Mount the pair from the answer and resolve it.
            let mut next = r.clone();
            next["limbs"] = json!([limb("probe", q["mount"].clone())]);
            let path = save(&tmp, &format!("{name}_{side}.json"), &next);
            assert_close(&format!("{name} {side} remount"), mounts(&path, "probe")[k], p, RESOLVER);
            let again = roots(&path, "probe");
            for j in 0..2 { assert_close(&format!("{name} {side} answer, resolved root {j}"), again[j], seated[j], RESOLVER); }
        }
    }
}
