//! Volume tests: closed custom
//! station contours (deferred from phase 2), swept profiles on authored
//! branches with a girdle (deferred from phase 3), and broad masses.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const CHAIN: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [0.0, 0.1, 0.0]];

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

/// The integration slice swimmer (bent at `mid`), with the sail.
fn swimmer() -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
    // Keep the authored axial bend in this mounted-slice playback fixture.
    for n in ["pelvis","bend","chest"] {
        common::intent(&mut r,n,common::swing([0.,0.,1.],[0.,1.,0.],50.,[-35.,35.]));
    }
    common::intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[-0.12,0.12],[-0.35,0.35]]}));
    r["motion"] = common::axial_slice_motion("bend");
    r
}

/// A keeled six-point contour: wider than tall below, a flat ridge above.
const KEEL: [[f64; 2]; 6] = [[0.16, 0.0], [0.06, 0.24], [-0.06, 0.24], [-0.16, 0.0], [-0.08, -0.15], [0.08, -0.15]];

fn keeled(contour: &[[f64; 2]]) -> Value {
    let mut r = swimmer();
    let mid = r["spine"][1].as_object_mut().unwrap();
    mid.remove("w");
    mid.remove("h");
    mid.insert("contour".into(), json!(contour));
    r
}

fn body_sdf(recipe: &Path) -> (gb_clay::Prim, gb_core::Spine) {
    let r = gb_core::Recipe::load(recipe).unwrap();
    let lay = gb_rig::layout(&r).unwrap();
    let body = lay.primitives.iter().find(|p| p.tag == "body").expect("body prim").clone();
    (body, lay.spine.clone().unwrap().as_ref().clone())
}

/// Phase 2 deferral (phase 4 item 2): a closed contour on station `mid`
/// lofts through ellipse neighbours with a different point count. The
/// field passes through the authored contour at the station, the seam stays
/// on +lateral and the winding counter-clockwise all along the trunk (no
/// twist), and start point and winding of the authored list do not matter.
#[test]
fn closed_contours_loft_through_dissimilar_neighbours_without_twisting() {
    let tmp = scratch("v4-contour");
    let src = save(&tmp, "keel.json", &keeled(&KEEL));
    let (body, spine) = body_sdf(&src);
    let curve = &spine.curve;
    assert!(curve.has_contours());
    let s_mid = spine.arc_of("mid").unwrap();
    let f = spine.frame_at_arc(s_mid);
    // The authored vertices and edge midpoints lie on the surface at the
    // station (within a quarter voxel: rings are sampled along the trunk).
    let mut off = 0f64;
    for k in 0..KEEL.len() {
        let (a, b) = (KEEL[k], KEEL[(k + 1) % KEEL.len()]);
        for q in [a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]] {
            let w = add(f.center, add(scale(f.lateral, q[0]), scale(f.up, q[1])));
            let d = body.sdf(w);
            assert!(d.abs() < 0.004, "contour point {q:?} is {d:.4} off the body");
            off = off.max(d.abs());
        }
    }
    eprintln!("evidence: contour points and edge midpoints lie within {off:.5} of the body surface at mid");
    // Inside at the centre, outside past the ridge.
    assert!(body.sdf(f.center) < -0.1);
    assert!(body.sdf(add(f.center, scale(f.up, 0.27))) > 0.02);
    // No twist: index 0 sits on +lateral and the contour winds the same
    // way, with angles increasing round it, from end to end.
    let n = 200;
    for i in 0..=n {
        let s = curve.length() * i as f64 / n as f64;
        let c = curve.contour(s).unwrap();
        assert!(c[0][0] > 0.0 && c[0][1].abs() < 1e-9, "seam off +lateral at s={s:.3}: {:?}", c[0]);
        let area: f64 = (0..c.len()).map(|k| c[k][0] * c[(k + 1) % c.len()][1] - c[(k + 1) % c.len()][0] * c[k][1]).sum();
        assert!(area > 0.0, "winding flips at s={s:.3}");
        let mut last = 0.0;
        for q in &c[1..] {
            let mut a = q[1].atan2(q[0]);
            if a < 0.0 { a += std::f64::consts::TAU; }
            assert!(a > last - 1e-9, "contour folds back at s={s:.3}");
            last = a;
        }
    }
    // The same polygon from another start point, wound the other way,
    // builds the same GLB.
    let mut other = KEEL.to_vec();
    other.rotate_left(3);
    other.reverse();
    let alt = save(&tmp, "keel_alt.json", &keeled(&other));
    let (a, b) = (build(&src, &tmp.join("glb")), build(&alt, &tmp.join("glb_alt")));
    common::same_export_except_source(&a,&b);
    eprintln!("evidence: contour from another start point, wound the other way: identical GLB {}", &digest(&a)[..12]);
    assert_eq!(glb_animations(&a), ["swim"]);
}

/// A self-crossing contour fails at its station pointer and writes
/// nothing; so do too few points, a non-numeric point and a contour that
/// misses the curve. Ellipse and superellipse stations are untouched by the
/// contour machinery.
#[test]
fn bad_contours_fail_at_their_pointer_and_plain_sections_are_unchanged() {
    let tmp = scratch("v4-contour-bad");
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        ("bowtie", json!([[0.16, 0.1], [-0.16, -0.1], [0.16, -0.1], [-0.16, 0.1]]), "spine.selfCrossingContour", "/spine/1/contour"),
        ("two points", json!([[0.1, 0.0], [-0.1, 0.0]]), "recipe.invalidContour", "/spine/1/contour"),
        ("bad point", json!([[0.1, 0.0], [0.0, "up"], [-0.1, 0.0]]), "recipe.invalidContour", "/spine/1/contour/1"),
        ("off curve", json!([[0.3, 0.1], [0.5, 0.1], [0.5, 0.3], [0.3, 0.3]]), "recipe.invalidContour", "/spine/1/contour"),
    ];
    for (name, contour, code, path) in cases {
        let mut r = swimmer();
        r["spine"][1]["contour"] = contour;
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let out = tmp.join(format!("{}-out", name.replace(' ', "_")));
        let err = cli(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(name);
        assert!(!out.exists(), "{name} wrote output");
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: {err:#}"));
        assert_eq!((d.code, d.path.as_str()), (code, path), "{name}");
    }
    // Plain sections build no contour loft.
    let mut sq = swimmer();
    sq["spine"][1]["exponent"] = json!(4);
    let (_, spine) = body_sdf(&save(&tmp, "square.json", &sq));
    assert!(!spine.curve.has_contours());
}

/// The swimmer's mirrored fin tree, bound to `mid`, with its own joint clay.
fn finned(mid_x: f64) -> Value {
    let mut r = swimmer();
    r["spine"][1]["x"] = json!(mid_x);
    r["skeleton"] = json!({"joints": [
        {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03},
        {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
        {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012},
        {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012}
    ]});
    r
}

/// A sampled profile swept along the branch and a fusiform girdle from the
/// trunk to the branch root, both mirrored.
fn profiled(mid_x: f64) -> Value {
    let mut r = finned(mid_x);
    r["parts"].as_array_mut().unwrap().extend([
        json!({"uid": "finray", "part": "volume", "mirror": true, "params": {"anchors": [{"joint": "fin"}, {"joint": "fin_mid"}, {"joint": "fin_a"}],
            "width": [[0, 0.035], [0.5, 0.024], [1, 0.016]], "depth": [[0, 0.022], [1, 0.016]],
            "bulge": [{"at": 0.3, "amount": 0.01, "toward": "up"}], "blend": 0.01}}),
        json!({"uid": "girdle", "part": "volume", "mirror": true, "params": {"shape": "fusiform",
            "anchors": [{"station": "mid", "at": [0.06, -0.08, 0]}, {"joint": "fin"}], "width": 0.045, "depth": 0.03, "blend": 0.02}}),
    ]);
    r
}

fn heavy(mid_x: f64) -> Value {
    let mut r = profiled(mid_x);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "belly", "part": "volume", "params": {"shape": "fusiform", "region": "paunch",
        "anchors": [{"station": "r0", "at": [0, -0.04, 0.05]}, {"station": "mid", "at": [0, -0.1, 0]}, {"station": "r1", "at": [0, -0.04, -0.05]}],
        "width": 0.12, "depth": 0.08, "bulge": [{"at": 0.5, "amount": 0.03, "toward": "down", "spread": 0.3}], "blend": 0.04, "tone": 0.4}}));
    r
}

fn layout_of(recipe: &Path) -> gb_rig::Layout {
    gb_rig::layout(&gb_core::Recipe::load(recipe).unwrap()).unwrap()
}

fn prim<'a>(lay: &'a gb_rig::Layout, tag: &str) -> &'a gb_clay::Prim {
    lay.primitives.iter().find(|p| p.tag == tag).unwrap_or_else(|| panic!("no prim {tag}"))
}

fn joint(lay: &gb_rig::Layout, name: &str) -> (V3, [V3; 3]) {
    let j = lay.skeleton.joints.iter().find(|j| j.name == name).unwrap_or_else(|| panic!("no joint {name}"));
    (j.position, j.axes)
}

/// Points round a volume's path, for probing its field.
fn probes(lay: &gb_rig::Layout, name: &str) -> Vec<V3> {
    let v = lay.volumes.iter().find(|v| v.name == name).unwrap();
    let mut out = vec![];
    for w in v.anchors.windows(2) {
        for k in 0..=8 {
            let c = lerp3(w[0].point, w[1].point, k as f64 / 8.0);
            for d in [[0.03, 0.0, 0.0], [-0.03, 0.0, 0.0], [0.0, 0.03, 0.0], [0.0, -0.03, 0.0], [0.0, 0.0, 0.03], [0.02, 0.02, -0.02]] { out.push(add(c, d)); }
        }
    }
    out
}

/// Phase 3 deferral (phase 4 item 2): a mirrored authored branch with a
/// sampled profile and a girdle builds both sides as local mirrors, and its
/// clay follows a station move with the joints.
#[test]
fn branch_profiles_and_girdles_mirror_locally_and_follow_a_station_move() {
    let tmp = scratch("v4-branch-profile");
    let src = save(&tmp, "profiled.json", &profiled(0.35));
    let lay = layout_of(&src);
    let ((l, _), (r, _)) = (joint(&lay, "fin_L"), joint(&lay, "fin_R"));
    let (o, n) = (lerp3(l, r, 0.5), norm(sub(l, r)));
    assert!(n[0] < 0.999, "the fin pair's lateral is turned: {n:?}");
    let reflect = |p: V3| sub(p, scale(n, 2.0 * dot(sub(p, o), n)));
    for uid in ["finray", "girdle"] {
        let (pl, pr) = (prim(&lay, &format!("{uid}_L")), prim(&lay, &format!("{uid}_R")));
        let pts = probes(&lay, &format!("{uid}_L"));
        assert!(pts.iter().any(|p| pl.sdf(*p) < 0.0), "{uid}_L has no inside near its path");
        let mut worst = 0f64;
        for p in &pts {
            let (a, b) = (pl.sdf(*p), pr.sdf(reflect(*p)));
            assert!((a - b).abs() < 1e-6, "{uid}: left {a:.6} vs mirrored right {b:.6} at {p:?}");
            worst = worst.max((a - b).abs());
        }
        eprintln!("evidence: {uid} right side matches the left reflected across lateral {n:.6?} within {worst:.1e} over {} probes", pts.len());
    }
    // The volumes' clay is tagged with its own region on both sides.
    for name in ["finray_L", "finray_R", "girdle_L", "girdle_R"] { assert!(lay.regions.contains(&name.to_string()), "{:?}", lay.regions); }

    // Move the station: each volume moves rigidly with the fin's frame.
    let moved = save(&tmp, "moved.json", &profiled(0.45));
    let lay2 = layout_of(&moved);
    for side in ["_L", "_R"] {
        let ((p0, a0), (p1, a1)) = (joint(&lay, &format!("fin{side}")), joint(&lay2, &format!("fin{side}")));
        assert!(len(sub(p1, p0)) > 0.05, "fin{side} did not move");
        let carry = |p: V3| {
            let d = sub(p, p0);
            let local = [dot(d, a0[0]), dot(d, a0[1]), dot(d, a0[2])];
            add(p1, add(add(scale(a1[0], local[0]), scale(a1[1], local[1])), scale(a1[2], local[2])))
        };
        for uid in ["finray", "girdle"] {
            let name = format!("{uid}{side}");
            let (before, after) = (prim(&lay, &name), prim(&lay2, &name));
            let mut worst = 0f64;
            for p in probes(&lay, &name) {
                let (a, b) = (before.sdf(p), after.sdf(carry(p)));
                assert!((a - b).abs() < 1e-6, "{name}: {a:.6} before vs {b:.6} carried after");
                worst = worst.max((a - b).abs());
            }
            eprintln!("evidence: {name} follows mid 0.35 -> 0.45 with fin{side} (moved {:.4}) within {worst:.1e}", len(sub(p1, p0)));
        }
    }
    let glb = build(&moved, &tmp.join("glb"));
    assert_eq!(glb_animations(&glb), ["swim"]);
}

/// Phase 4 exit: lean and heavy trunks over identical joints. Volumes add
/// clay, never bones: every joint's exported bind is the same up to the
/// common grounding shift, which is reported. The heavy build keeps the
/// belly's region name through export.
#[test]
fn lean_and_heavy_trunks_share_their_joint_transforms() {
    let tmp = scratch("v4-lean-heavy");
    let (lean, heavy) = (save(&tmp, "lean.json", &finned(0.35)), save(&tmp, "heavy.json", &heavy(0.35)));
    let (gl, gh) = (build(&lean, &tmp.join("lean")), build(&heavy, &tmp.join("heavy")));
    let (bl, bh) = (glb_bind_positions(&gl), glb_bind_positions(&gh));
    assert_eq!(bl.keys().collect::<Vec<_>>(), bh.keys().collect::<Vec<_>>(), "volumes must not add or remove bones");
    let shift = sub(bh["pelvis"], bl["pelvis"]);
    assert!(shift[0].abs() < 1e-4 && shift[2].abs() < 1e-4, "the grounding shift is vertical: {shift:?}");
    let mut worst = 0f64;
    for (name, p) in &bl {
        // The sail's root pivots on its clay's voxel centroid.
        if name == "sail" { continue; }
        let d = sub(sub(bh[name], *p), shift);
        assert!(len(d) < 1e-4, "{name} moved {d:?} beyond the common shift");
        worst = worst.max(len(d));
    }
    eprintln!("evidence: lean and heavy: {} bones, grounding shift {:.5}, every other bind within {worst:.1e} of the shifted lean bind (sail pivot {:.5})",
        bl.len(), shift[1], len(sub(sub(bh["sail"], bl["sail"]), shift)));
    assert_eq!(glb_animations(&gh), ["swim"]);
    let regions: Vec<String> = glb_json(&gh)["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect();
    for r in ["paunch", "girdle_L", "girdle_R", "finray_L", "finray_R"] { assert!(regions.contains(&r.to_string()), "{r} missing from {regions:?}"); }
    let skinned = glb_skinned(&gh);
    let mesh = &skinned.meshes[0];
    assert!(mesh.regions.iter().filter(|r| *r == "paunch").count() > 50, "the belly's vertices carry its region");
}

#[test]
fn volume_faults_fail_at_their_pointer_and_thin_profiles_warn() {
    let tmp = scratch("v4-volume-faults");
    let with = |params: Value| { let mut r = finned(0.35); r["parts"].as_array_mut().unwrap().push(json!({"uid": "v", "part": "volume", "params": params})); r };
    let a2 = json!([{"joint": "fin_mid", "side": "L"}, {"joint": "fin_a", "side": "L"}]);
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        ("one anchor", with(json!({"anchors": [{"joint": "fin_mid", "side": "L"}]})), "recipe.invalidField", "/parts/1/params/anchors"),
        ("unknown key", with(json!({"anchors": a2, "widht": 0.02})), "recipe.unknownField", "/parts/1/params/widht"),
        ("shape", with(json!({"anchors": a2, "shape": "cone"})), "recipe.invalidField", "/parts/1/params/shape"),
        ("descending", with(json!({"anchors": a2, "width": [[0.5, 0.02], [0.2, 0.02]]})), "recipe.invalidField", "/parts/1/params/width/1"),
        ("bulge side", with(json!({"anchors": a2, "bulge": [{"at": 0.5, "amount": 0.01, "toward": "sideways"}]})), "recipe.invalidField", "/parts/1/params/bulge/0/toward"),
        ("coincident", with(json!({"anchors": [{"joint": "fin_a", "side": "L"}, {"joint": "fin_a", "side": "L"}]})), "volume.collapsedPath", "/parts/1/params/anchors/1"),
        ("paired name", with(json!({"anchors": [{"joint": "fin_mid"}, {"joint": "fin_a"}]})), "rig.ambiguousAnchor", "/parts/1/params/anchors/0/joint"),
    ];
    for (name, recipe, code, path) in cases {
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &recipe);
        let out = tmp.join(format!("{}-out", name.replace(' ', "_")));
        let err = cli(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(name);
        assert!(!out.exists(), "{name} wrote output");
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: {err:#}"));
        assert_eq!((d.code, d.path.as_str()), (code, path), "{name}");
    }
    // A profile under the voxel builds with a warning at its pointer.
    let thin = save(&tmp, "thin.json", &with(json!({"anchors": a2, "width": 0.02, "depth": [[0, 0.02], [1, 0.006]]})));
    let res = cli(&["build", thin.to_str().unwrap(), "--out", tmp.join("thin").to_str().unwrap()]).unwrap();
    let w: Vec<(&str, &str)> = res["warnings"].as_array().unwrap().iter().map(|w| (w["code"].as_str().unwrap(), w["path"].as_str().unwrap())).collect();
    assert_eq!(w, [("volume.belowResolution", "/parts/1/params/depth")]);
}

fn preview(recipe: &Path, ops: &Value, out: Option<&Path>) -> anyhow::Result<Value> {
    let rev = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    let ops_path = recipe.with_extension(format!("ops{}.json", std::process::id()));
    write_json(&ops_path, ops);
    let mut args = vec!["rig", "resolve", recipe.to_str().unwrap(), "--ops", ops_path.to_str().unwrap(), "--revision", rev.as_str()];
    if let Some(o) = out { args.extend(["--out", o.to_str().unwrap()]); }
    cli(&args)
}

/// Volume anchors are topology references like membrane rails: a remap
/// rewrites both the direct and the projected (`from`) form, a removal
/// without one is refused before anything is written, and a host edit that
/// moves a swept volume's anchors is listed in the preview.
#[test]
fn volume_anchors_follow_remaps_and_report_displacement() {
    let tmp = scratch("v4-volume-anchors");
    let mut r = profiled(0.35);
    // A brace from the body, projected from fin_b, through fin_mid to fin_b.
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "brace", "part": "volume", "mirror": true, "params": {
        "anchors": [{"surface": "body", "from": {"joint": "fin_b"}}, {"joint": "fin_mid"}, {"joint": "fin_b"}],
        "width": 0.014, "depth": 0.01, "blend": 0.01}}));
    let src = save(&tmp, "src.json", &r);
    layout_of(&src);

    // Removing fin_b without a remap fails at the first anchor naming it,
    // and writes nothing.
    let out = tmp.join("unmapped.json");
    let err = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_b"}]), Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("rig.unknownAnchor", "/parts/3/params/anchors/0/from/joint"));
    assert!(!out.exists());

    // Remapped onto fin_a, both forms are rewritten and the result builds.
    let out = tmp.join("remapped.json");
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_b", "remap": {"fin_b_L": "fin_a_L", "fin_b_R": "fin_a_R"}}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let anchors = read_json(&out)["parts"][3]["params"]["anchors"].clone();
    assert_eq!(anchors, json!([{"surface": "body", "from": {"joint": "fin_a"}}, {"joint": "fin_mid"}, {"joint": "fin_a"}]));
    let lay = layout_of(&out);
    for s in ["_L", "_R"] {
        let v = lay.volumes.iter().find(|v| v.name == format!("brace{s}")).unwrap();
        assert_eq!(v.anchors[2].bone, format!("fin_a{s}"));
        assert!(len(sub(v.anchors[2].point, joint(&lay, &format!("fin_a{s}")).0)) < 1e-9);
    }
    let res = cli(&["build", out.to_str().unwrap(), "--out", tmp.join("glb").to_str().unwrap()]).unwrap();
    common::assert_published_integrity(&res);
    eprintln!("evidence: volume remap fin_b -> fin_a rewrote {}", anchors);

    // keep: local moves fin_b out along fin_a. The brace's anchors on fin_b
    // are displaced; the finray (fin, fin_mid, fin_a) is not.
    let p = preview(&src, &json!([{"op": "reparent", "joint": "fin_b", "parent": "fin_a", "keep": "local"}]), None).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let moved: Vec<(String, f64)> = p["displacedAnchors"].as_array().unwrap().iter()
        .map(|x| (format!("{}{}", x["volume"].as_str().unwrap_or_else(|| panic!("{x}")), x["anchor"].as_str().unwrap()), x["distance"].as_f64().unwrap())).collect();
    let names: Vec<&str> = moved.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["brace_L/parts/3/params/anchors/0", "brace_L/parts/3/params/anchors/2",
        "brace_R/parts/3/params/anchors/0", "brace_R/parts/3/params/anchors/2"], "{moved:?}");
    assert!(moved.iter().all(|(_, d)| *d > 0.01), "{moved:?}");
    let anchored = p["changes"][0]["reach"]["attachments"]["anchored"].as_array().unwrap();
    assert!(anchored.iter().any(|a| a["feature"] == "volume" && a["name"] == "brace_L" && a["anchor"] == "/parts/3/params/anchors/2"), "{anchored:?}");
    eprintln!("evidence: volume displacement {moved:?}");
    // A world-keeping reparent displaces nothing.
    let p = preview(&src, &json!([{"op": "reparent", "joint": "fin_b", "parent": "fin_a"}]), None).unwrap();
    assert_eq!(p["displacedAnchors"], json!([]), "{}", p["displacedAnchors"]);
}

/// Mounts and surface queries on a custom contour follow the contour, not
/// its bounding superellipse: the keel's edge midpoint (0.11, 0.12) is
/// depth 1, a depth-1 mount sits on the loft with the edge's normal, and a
/// surface query remounts at the queried point. Ellipse and superellipse
/// stations keep their section mapping.
#[test]
fn contour_mounts_and_surface_queries_follow_the_contour() {
    let tmp = scratch("v4-contour-mount");
    let src = save(&tmp, "keel.json", &keeled(&KEEL));
    let (body, spine) = body_sdf(&src);
    let bind = json!(["r0", "mid", 1.0]);
    let f = spine.frame_at(&bind).unwrap();
    assert!(f.contour.is_some());
    let at = |lat: f64, up: f64| add(f.center, add(scale(f.lateral, lat), scale(f.up, up)));

    // The surface query at the edge midpoint: depth 1 on the contour.
    let q = at(0.11, 0.12);
    let res = cli(&["surface", src.to_str().unwrap(), &q[0].to_string(), &q[1].to_string(), &q[2].to_string()]).unwrap();
    let mount = &res["mount"];
    let depth = mount["depth"].as_f64().unwrap();
    let theta = mount["theta"].as_f64().unwrap();
    assert!((depth - 1.0).abs() < 1e-3, "edge midpoint reports depth {depth}");
    assert!((theta - 0.12f64.atan2(0.11).to_degrees()).abs() < 1e-3, "theta {theta}");
    // Remounting the answer returns the queried point.
    let back = spine.mount_point(mount, 1.0).unwrap().point;
    assert!(len(sub(back, q)) < 1e-5, "remounts {:.2e} from the query", len(sub(back, q)));
    eprintln!("evidence: contour surface query at edge midpoint (0.11, 0.12): depth {depth:.6}, theta {theta:.4}, round trip {:.1e}", len(sub(back, q)));

    // Round trips at other points, inside and outside, on both sides.
    let mut worst = 0f64;
    for (lat, up) in [(0.05, 0.1), (-0.12, -0.05), (0.2, 0.02), (-0.03, 0.26), (0.07, -0.14)] {
        let q = at(lat, up);
        let res = cli(&["surface", src.to_str().unwrap(), &q[0].to_string(), &q[1].to_string(), &q[2].to_string()]).unwrap();
        let side = if lat < 0.0 { -1.0 } else { 1.0 };
        worst = worst.max(len(sub(spine.mount_point(&res["mount"], side).unwrap().point, q)));
    }
    assert!(worst < 1e-5, "surface round trip off by {worst:.2e}");

    // A depth-1 mount anywhere round the station lies on the loft, and its
    // normal is the contour edge's.
    let mut off = 0f64;
    for theta in [-80.0, -45.0, -10.0, 0.0, 30.0, 47.5, 70.0, 89.0] {
        for side in [1.0, -1.0] {
            let m = json!({"bind": bind, "theta": theta, "depth": 1.0});
            let p = spine.mount_point(&m, side).unwrap().point;
            off = off.max(body.sdf(p).abs());
            // The normal is perpendicular to the contour there: stepping
            // along the surface tangent in the section stays on the surface.
            let n = f.normal(f64::to_radians(theta), side);
            assert!(dot(n, f.tangent).abs() < 1e-9);
            let t = cross(f.tangent, n);
            for h in [-0.004, 0.004] { off = off.max(body.sdf(add(p, scale(t, h))).abs()); }
            assert!(body.sdf(add(p, scale(n, 0.01))) > 0.005, "normal at {theta} on {side} does not point out");
        }
    }
    assert!(off < 0.004, "a depth-1 mount is {off:.4} off the loft");
    let edge = { let l = 0.24f64.hypot(0.1); [0.24 / l, 0.1 / l] };
    let n = f.normal(f64::to_radians(47.5), 1.0);
    let want = norm(add(scale(f.lateral, edge[0]), scale(f.up, edge[1])));
    assert!(len(sub(n, want)) < 1e-6, "the normal at the edge is {n:?}, want {want:?}");
    eprintln!("evidence: contour depth-1 mounts lie within {off:.5} of the loft; normal on edge (0.16,0)-(0.06,0.24) matches to 1e-6");

    // A part mounted at depth 1 seats on the edge.
    let mut r = keeled(&KEEL);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "stud", "part": "prims", "mirror": false,
        "mount": {"bind": bind, "theta": 47.5, "depth": 1.0},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.03, 0], "r": [0.01, 0.005]}]}}));
    let stud = save(&tmp, "stud.json", &r);
    let lay = layout_of(&stud);
    let b = lay.bones.iter().find(|b| b.name == "stud").unwrap_or_else(|| panic!("{:?}", lay.bones.iter().map(|b| &b.name).collect::<Vec<_>>()));
    let d = body.sdf(b.position);
    assert!(d.abs() < 0.004, "stud root is {d:.4} off the loft");

    // Ellipse and superellipse stations keep their section mapping.
    let plain = save(&tmp, "plain.json", &swimmer());
    let (_, sp) = body_sdf(&plain);
    let f = sp.frame_at(&bind).unwrap();
    assert!(f.contour.is_none());
    let sec = f.section.clone();
    for (theta, depth) in [(20.0, 1.0), (-60.0, 0.7)] {
        let p = sp.mount_point(&json!({"bind": bind, "theta": theta, "depth": depth}), 1.0).unwrap().point;
        let (lat, up) = gb_core::curve::section_point(&sec, theta, depth, 1.0);
        assert!(len(sub(p, add(f.center, add(scale(f.lateral, lat), scale(f.up, up))))) < 1e-12);
    }
}

/// Something built inside a carved hole keeps its own skin, and the wall
/// around it stays with the body.
#[test]
fn a_neck_in_a_carved_cavity_moves_without_the_shell() {
    let mut r = gb_tools::ops::new_recipe("shell", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["spine"] = json!([{"id": "r0", "y": 0.4, "z": -0.4, "w": 0.2, "h": 0.2}, {"id": "mid", "y": 0.4, "z": 0, "w": 0.3, "h": 0.3}, {"id": "r1", "y": 0.4, "z": 0.3, "w": 0.24, "h": 0.24}]);
    r["skeleton"] = json!({"joints": [{"id": "neck", "parent": "chest", "station": "mid", "at": [0, 0, -0.1], "radius": 0.05}, {"id": "head", "parent": "neck", "at": [0, 0, 0.35], "radius": 0.06}]});
    r["parts"] = json!([
        {"uid": "hole", "part": "prims", "bone": "chest", "mount": {"bind": ["mid", "r1", 0], "theta": 90, "depth": 0}, "params": {"blend": 0.02, "shapes": [
            {"type": "loft", "subtract": true, "rings": [[0, 0, -0.2, 0.18, 0.18], [0, 0, 0.7, 0.18, 0.18]]}]}},
        {"uid": "root", "part": "volume", "params": {"anchors": [{"station": "mid", "at": [0, 0, -0.3]}, {"joint": "neck"}], "width": 0.05}}]);
    let asset = gb_rig::assemble(&gb_core::Recipe::from_value(r).unwrap(), &Default::default()).unwrap();
    let share = |v: usize, names: [&str; 2]| -> f64 {
        (0..4).filter(|k| names.contains(&asset.bones[asset.skin_index[4 * v + k] as usize].name.as_str())).map(|k| asset.skin_weight[4 * v + k] as f64).sum()
    };
    let (mut inner, mut wall) = (0, 0);
    for v in 0..asset.vertex_count() {
        let p: [f64; 3] = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        let out = p[0].hypot(p[1] - 0.4 - asset.ground);
        if !(0.05..0.25).contains(&p[2]) { continue; }
        if out < 0.08 { inner += 1; assert!(share(v, ["neck", "head"]) > 0.95, "{p:?}: {}", share(v, ["neck", "head"])); }
        if out > 0.16 { wall += 1; assert!(share(v, ["pelvis", "chest"]) > 0.95, "{p:?}: {}", share(v, ["pelvis", "chest"])); }
    }
    assert!(inner > 100 && wall > 100, "{inner} {wall}");
}

/// How deep a dent the outline of the exported skin has near either end, at each detail level, as a share of its length: the most that
/// its half-size at one place is under the line between the places either side. `up` is the way that it is measured in.
fn dents(glb: &Path, region: Option<&str>, up: usize) -> Vec<f64> {
    glb_skinned(glb).meshes.iter().filter(|m| !m.positions.is_empty()).map(|m| {
        let ours: Vec<[V3; 3]> = m.triangles.iter().filter(|t| region.is_none_or(|r| t.iter().all(|i| m.regions[*i] == r))).map(|t| t.map(|i| m.positions[i])).collect();
        let (lo, hi) = ours.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
        let long = hi - lo;
        // The outline, where the edges cross a row of planes.
        let half = |z: f64| -> f64 {
            let across = ours.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).filter(|(a, b)| (a[2] <= z && z < b[2]) || (b[2] <= z && z < a[2]))
                .map(|(a, b)| a[up] + (z - a[2]) / (b[2] - a[2]) * (b[up] - a[up]));
            let (a, b) = across.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
            0.5 * (b - a)
        };
        let rows: Vec<f64> = (1..100).map(|k| half(lo + long * k as f64 / 100.0)).collect();
        assert!(long.is_finite() && long > 0.0 && rows.iter().all(|r| r.is_finite() && *r >= 0.0), "missing outline slices");
        (6..rows.len() - 6).map(|k| 0.5 * (rows[k - 6] + rows[k + 6]) - rows[k]).fold(0.0, f64::max) / long
    }).collect()
}

/// A body that narrows to its ends and bulges nowhere has no dent in its outline: the rounded end goes on as the trunk was going.
/// Half a ball leaves a crease with a knob behind it, while omission defaults to taper. One narrows fast to a blunt
/// rear, one at both ends, and others have sections of their own, a flatter belly or a bend. The last is a volume along a path, over a trunk.
#[test]
fn a_trunk_that_narrows_ends_without_a_crease() {
    let dir = scratch("v4-ends");
    let ten = |w: f64, h: f64| -> Value { (0..10).map(|i| { let a = std::f64::consts::TAU * i as f64 / 10.0; json!([w * a.cos(), h * a.sin()]) }).collect() };
    let blunt = blank(&[[0.7, -0.5, 0.11, 0.14], [0.7, -0.4, 0.17, 0.19], [0.7, 0.1, 0.17, 0.19], [0.7, 0.3, 0.14, 0.15]], &["pelvis", "spine", "chest"]);
    let slim = blank(&[[0.5, -0.3, 0.1, 0.07], [0.5, -0.2, 0.2, 0.13], [0.5, 0.4, 0.2, 0.13], [0.5, 0.5, 0.1, 0.07]], &["pelvis", "spine", "chest"]);
    let mut own = blunt.clone();
    for s in own["spine"].as_array_mut().unwrap() { let c = ten(s["w"].as_f64().unwrap(), s["h"].as_f64().unwrap()); s["contour"] = c; }
    let mut uneven = blunt.clone();
    for s in uneven["spine"].as_array_mut().unwrap() { s["ventral"] = json!(0.8 * s["h"].as_f64().unwrap()); }
    let mut bent = blunt.clone();
    for (s, x) in bent["spine"].as_array_mut().unwrap().iter_mut().zip([0.09, 0.05, 0.0, 0.06]) { s["x"] = json!(x); }
    let mut path = slim.clone();
    path["parts"] = json!([{"uid": "roll", "part": "volume", "mirror": false, "params": {"anchors": [{"station": "r1", "at": [0, 0.5, 0]}, {"station": "r2", "at": [0, 0.5, 0]}],
        "width": [[0, 0.1], [0.8, 0.1], [1, 0.04]], "depth": [[0, 0.08], [0.8, 0.08], [1, 0.035]]}}]);
    for (name, region, mut r) in [("blunt", None, blunt), ("slim", None, slim), ("own", None, own), ("uneven", None, uneven), ("bent", None, bent), ("path", Some("roll"), path)] {
        let dented = |caps: Value, r: &mut Value| -> Vec<Vec<f64>> {
            r["body"]["params"]["caps"] = caps.clone();
            if region.is_some() { r["parts"][0]["params"]["caps"] = caps; }
            let (recipe, out) = (save(&dir, &format!("{name}.json"), r), dir.join(name));
            let v = cli(&["build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--voxel", "0.012", "--lods", "6000,2400,1200"]).unwrap();
            [0, 1].map(|up| dents(Path::new(v["glb"].as_str().unwrap()), region, up)).to_vec()
        };
        let (smooth, ball) = (dented(json!("taper"), &mut r), dented(json!("round"), &mut r));
        for (up, (s, b)) in smooth.iter().zip(&ball).enumerate() {
            assert!(s.len() == 3 && s.iter().all(|x| *x < 0.0007) && b[0] > 0.0013, "{name}, along {up}: {s:?}, and with half a ball {b:?}");
        }
    }
    // Any other word is an error with its place.
    let mut r = blank(&[[0.5, -0.3, 0.1, 0.07], [0.5, 0.3, 0.2, 0.13]], &["pelvis", "chest"]);
    r["body"]["params"]["caps"] = json!("ball");
    let e = cli(&["build", save(&dir, "wrong.json", &r).to_str().unwrap(), "--out", dir.join("wrong").to_str().unwrap()]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("recipe.invalidField","/body/params/caps"));assert_eq!(d.received.as_ref(),Some(&json!("ball")));assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("taper")));
}

/// A direct recipe with no cap setting produces the same actual GLB as
/// explicit taper, for both a trunk and a swept volume. Single-end edits
/// preserve the opposite end field, station mounts, and volume anchors.
#[test]
fn cap_defaults_and_independent_ends() {
    let dir = scratch("v4-cap-modes");
    let mut r = blank(&[[0.5, -0.5, 0.1, 0.08], [0.5, -0.3, 0.18, 0.13], [0.5, 0.3, 0.18, 0.13], [0.5, 0.5, 0.1, 0.08]], &["pelvis", "spine", "chest", "end"]);
    r["scale"] = json!({"metersPerUnit": 1.0});
    r["parts"] = json!([{"uid": "roll", "part": "volume", "mirror": false,
        "params": {"anchors": [{"station": "r0", "at": [0, 0.35, 0]}, {"station": "r3", "at": [0, 0.35, 0]}],
            "width": [[0, 0.045], [0.2, 0.1], [0.8, 0.1], [1, 0.045]], "depth": [[0, 0.04], [0.2, 0.08], [0.8, 0.08], [1, 0.04]]}}]);
    // Mounts tied to authored stations must not move along with the old cap.
    r["limbs"] = json!([limb("end_piece", "arm", json!(["r2", "r3", 0.9]), 0.0, 0.8,
        json!([[0.08, -0.12, 0.0], [0.04, -0.08, 0.0]]), json!([0.045, 0.035, 0.025]))]);
    let pass = |recipe: &Value, key: &str| {
        let src = save(&dir, &format!("{key}.json"), recipe);
        let out = dir.join(key);
        let v = cli(&["build", src.to_str().unwrap(), "--out", out.to_str().unwrap(), "--voxel", "0.012", "--lods", "6000,2400,1200"]).unwrap();
        PathBuf::from(v["glb"].as_str().unwrap())
    };
    let layout = |recipe: &Value| gb_rig::layout(&gb_core::Recipe(recipe.clone())).unwrap();
    r["body"]["params"].as_object_mut().unwrap().remove("caps");
    let omitted = pass(&r, "omitted");
    let implicit_layout = layout(&r);
    r["body"]["params"]["caps"] = json!("taper");
    r["parts"][0]["params"]["caps"] = json!("taper");
    let explicit = pass(&r, "explicit");
    common::same_export_except_source(&omitted,&explicit);
    let both = layout(&r);
    // Round the start only, leaving the other end implicit.
    r["body"]["params"]["caps"] = json!({"start": "round"});
    r["parts"][0]["params"]["caps"] = json!({"start": "round"});
    let mixed = layout(&r);
    for tag in ["body", "roll"] {
        let p = |lay: &gb_rig::Layout| lay.primitives.iter().find(|p| p.tag == tag).unwrap().clone();
        let (a, b, c) = (p(&both), p(&mixed), p(&implicit_layout));
        assert_eq!(a.bounds.max, b.bounds.max);
        assert!(b.bounds.min[2] < a.bounds.min[2] - 0.005);
        assert_eq!(a.bounds.min, c.bounds.min);
        assert_eq!(a.bounds.max, c.bounds.max);
        for x in [-0.09, 0.0, 0.09] {
            for y in [0.43, 0.50, 0.57, 0.8, 0.85, 0.9] {
                for z in [0.30, 0.44, 0.5, 0.52, 0.6] {
                    let pos = [x, y, z];
                    assert_eq!(a.sdf(pos), b.sdf(pos), "{tag}: opposite-end field changed at {pos:?}");
                }
            }
        }
    }
    let binds = |l: &gb_rig::Layout| l.bones.iter().map(|b| (b.name.clone(), b.position)).collect::<Vec<_>>();
    assert_eq!(binds(&mixed), binds(&both));
    assert_eq!(mixed.volumes[0].anchors.iter().map(|a| a.point).collect::<Vec<_>>(),
        both.volumes[0].anchors.iter().map(|a| a.point).collect::<Vec<_>>());
    let one_end = pass(&r, "start-only");
    let front = |glb: &Path, region: &str| glb_skinned(glb).meshes.iter()
        .map(|m| m.positions.iter().zip(&m.regions).filter(|(_, id)| id.as_str() == region)
            .map(|(p, _)| p[2]).fold(f64::NEG_INFINITY, f64::max)).collect::<Vec<_>>();
    for region in ["body", "roll"] {
        let (a, b) = (front(&explicit, region), front(&one_end, region));
        // Exact field above, plus the actual three generated detail levels:
        // remeshing/reduction may move sampled vertices by a voxel or so.
        assert_eq!(a.len(), 3);
        assert_eq!(b.len(), 3);
        assert!(a.iter().zip(&b).all(|(a, b)| a.is_finite() && b.is_finite() && (a - b).abs() < 0.018), "{region}: {a:?} vs {b:?}");
    }
    // Both ends are individually addressable, including a flat far end.
    r["body"]["params"]["caps"] = json!({"start": "round", "end": "flat"});
    r["parts"][0]["params"]["caps"] = json!({"start": "round", "end": "flat"});
    let flat_end = layout(&r);
    for tag in ["body", "roll"] {
        let p = |lay: &gb_rig::Layout| lay.primitives.iter().find(|p| p.tag == tag).unwrap().bounds;
        assert_eq!(p(&mixed).min, p(&flat_end).min);
        assert!(p(&flat_end).max[2] < p(&mixed).max[2] - 1e-4);
    }
    pass(&r, "mixed");
    let bind_a = glb_bind_positions(&explicit);
    let bind_b = glb_bind_positions(&one_end);
    // Check the unaffected end, not the final edit that intentionally flattens
    // the end next to the mount. Exact authored positions were checked above.
    // Ground recentering and mesh-derived root pivots can vary slightly after
    // remeshing; the unaffected rig must remain within 1 mm (under 1/12 voxel).
    for (name, a) in &bind_a {
        let delta = len(sub(sub(*a, bind_a["pelvis"]), sub(bind_b[name], bind_b["pelvis"])));
        assert!(delta < 0.001, "{name}: {delta} m");
    }
}

#[test]
fn bad_caps_and_too_few_trunk_rings_report_exact_paths() {
    let dir = scratch("v4-bad-caps");
    let r = blank(&[[0.5, -0.4, 0.1, 0.1], [0.5, 0.4, 0.14, 0.14]], &["pelvis", "chest"]);
    let error = |r: &Value, path: &str| {
        let src = save(&dir, "bad.json", r);
        let e = cli(&["build", src.to_str().unwrap(), "--out", dir.join("bad").to_str().unwrap()]).unwrap_err();
        let d=e.downcast::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.path,path);assert!(d.allowed.is_object());d
    };
    for shape in 0..3 {
        let mut case = r.clone();
        if shape == 1 { case["spine"][0]["ventral"] = json!(0.08); }
        if shape == 2 {
            case["spine"][0]["contour"] = json!([[0.1,0],[0,0.1],[-0.1,0],[0,-0.1]]);
        }
        for caps in [json!("round"), json!("flat"), json!("taper"), json!({"start":"flat","end":"round"})] {
            case["body"]["params"]["caps"] = caps;
            for samples in [json!(0), json!(1), json!(1.9), json!(-1), json!("two"), json!(4097)] {
                case["body"]["params"]["samples"] = samples;
                error(&case, "/body/params/samples");
            }
        }
        // Two is valid, even on the asymmetric and contour paths.
        case["body"]["params"]["samples"] = json!(2);
        gb_rig::layout(&gb_core::Recipe(case.clone())).unwrap();
    }
    let mut case = r.clone();
    for (mode, pointer) in [(json!("ball"), ""), (json!(null), ""), (json!(["round","flat"]), ""),
        (json!({"start":"ball"}), "/start"), (json!({"end":null}), "/end"), (json!({"rear":"round"}), "/rear"),
        (json!(true), ""), (json!(false), ""), (json!({"start":true}), "/start"), (json!({"end":false}), "/end"),
        (json!({"start":{"mode":"flat","extent":0.01}}), "/start/extent"),
        (json!({"end":{"extent":-0.01}}), "/end/extent"),
        (json!({"mode":"round","extent":"long"}), "/extent"),
        (json!({"mode":"round","extent":null}), "/extent"),
        (json!({"mode":"round","start":"flat"}), "/start"),
        (json!({"start":{"mode":"taper","length":0.02}}), "/start/length")] {
        case["body"]["params"]["caps"] = mode.clone();
        let body_error = error(&case, &format!("/body/params/caps{pointer}"));
        let obsolete = mode.is_boolean() || mode.get("start").is_some_and(Value::is_boolean) || mode.get("end").is_some_and(Value::is_boolean);
        if obsolete { assert_eq!(body_error.allowed["enum"],json!(["round","flat","taper"]));assert!(body_error.received.as_ref().unwrap().is_boolean()); }
        case["body"]["params"]["caps"] = json!("taper");
        case["parts"] = json!([{"uid":"roll","part":"volume","mirror":false,"params":{
            "anchors":[{"station":"r0","at":[0,0.3,0]},{"station":"r1","at":[0,0.3,0]}],
            "width":0.05,"caps":mode}}]);
        let volume_error = error(&case, &format!("/parts/0/params/caps{pointer}"));
        if obsolete { assert_eq!(volume_error.allowed["enum"],json!(["round","flat","taper"]));assert!(volume_error.received.as_ref().unwrap().is_boolean()); }
        case["parts"] = json!([]);
    }
    for part in ["spine_body","volume"] {
        let prefix = if part == "spine_body" { "body.params.spine_body.caps" } else { "parts.params.volume.caps" };
        let card = gb_tools::ops::describe_part(part).unwrap();
        assert!(card["fields"].is_string(), "{card}");
        let caps = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), format!("{prefix}.mode")]).unwrap();
        let fact = caps["fact"].as_str().unwrap();
        assert!(fact.contains("round") && fact.contains("flat") && fact.contains("taper") && fact.contains("default"), "{caps}");
        for end in ["start","end"] {
            let field = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), format!("{prefix}.{end}")]).unwrap();
            assert!(field["fact"].as_str().unwrap().contains("taper"), "{field}");
        }
    }
}

/// An end extent is a cap-plane distance, not a station motion or a new
/// anatomical preset. All three trunk loft paths and a swept volume use it.
#[test]
fn explicit_cap_extent_changes_surface_but_not_authored_binds() {
    let dir = scratch("v4-cap-extent");
    let mut r = blank(&[[0.5,-0.5,0.14,0.12],[0.5,-0.25,0.14,0.12],[0.5,0.25,0.14,0.12],[0.5,0.5,0.14,0.12]], &["base","mid_a","mid_b","end"]);
    r["scale"] = json!({"metersPerUnit":1.0});
    r["limbs"] = json!([limb("seat", "arm", json!(["r0","r1",0.1]), 0.0, 0.8,
        json!([[0.08,-0.12,0.0],[0.04,-0.08,0.0]]), json!([0.045,0.035,0.025]))]);
    r["parts"] = json!([{"uid":"sweep","part":"volume","mirror":false,
        "params":{"anchors":[{"station":"r0","at":[0,0.35,0]},{"station":"r3","at":[0,0.35,0]}],
            "width":0.08,"depth":0.06,"caps":"round"}}]);
    let layout = |v: &Value| gb_rig::layout(&gb_core::Recipe(v.clone())).unwrap();
    let binds = |l: &gb_rig::Layout| l.bones.iter().map(|b| (b.name.clone(), b.position)).collect::<Vec<_>>();
    let extent = 0.025;
    let build = |v: &Value, key: &str| {
        let src = save(&dir, &format!("{key}.json"), v);
        let out = dir.join(key);
        let b = cli(&["build",src.to_str().unwrap(),"--out",out.to_str().unwrap(),"--voxel","0.012","--lods","6000,2400,1200","--texture","64"]).unwrap();
        common::assert_published_integrity(&b);
        PathBuf::from(b["glb"].as_str().unwrap())
    };
    let rears = |p: &Path, region: &str| glb_skinned(p).meshes.iter().map(|m| m.positions.iter().zip(&m.regions)
        .filter(|(_,id)|id.as_str()==region).map(|(p,_)|p[2]).fold(f64::INFINITY,f64::min)).collect::<Vec<_>>();
    for shape in ["ellipse","asymmetric","contour"] {
        let mut auto = r.clone();
        for st in auto["spine"].as_array_mut().unwrap() {
            if shape=="asymmetric" { st["ventral"]=json!(0.09); }
            if shape=="contour" {
                st["contour"]=json!([[0.14,0.0],[0.06,0.12],[-0.06,0.12],[-0.14,0.0],[-0.06,-0.12],[0.06,-0.12]]);
            }
        }
        auto["body"]["params"]["caps"]=json!("taper");
        let mut short=auto.clone();
        short["body"]["params"]["caps"]=json!({"start":{"mode":"taper","extent":extent},"end":"taper"});
        short["parts"][0]["params"]["caps"]=json!({"start":{"mode":"round","extent":extent},"end":"round"});
        let (a,b)=(layout(&auto),layout(&short));
        assert_eq!(binds(&a),binds(&b));
        assert_eq!(a.volumes[0].anchors.iter().map(|a|a.point).collect::<Vec<_>>(),
                   b.volumes[0].anchors.iter().map(|a|a.point).collect::<Vec<_>>());
        for tag in ["body","sweep"] {
            let (p,q)=(prim(&a,tag),prim(&b,tag));
            assert!(p.bounds.min[2]<q.bounds.min[2]-0.02,"{shape} {tag}: {:?} {:?}",p.bounds,q.bounds);
            assert!((q.bounds.min[2]-(-0.5-extent)).abs()<1e-7,"{shape} {tag}: {:?}",q.bounds);
            assert_eq!(p.bounds.max,q.bounds.max);
            assert!(q.sdf([0.,if tag=="body" {0.5} else {0.85},-0.5-extent-0.01])>0.0);
            assert_eq!(p.sdf([0.,if tag=="body" {0.5} else {0.85},0.49]),q.sdf([0.,if tag=="body" {0.5} else {0.85},0.49]));
        }
        let (da,db)=(gb_tools::ops::describe_recipe(&gb_core::Recipe(auto.clone())).unwrap(),gb_tools::ops::describe_recipe(&gb_core::Recipe(short.clone())).unwrap());
        let (ca,cb)=(&da["frames"]["caps"],&db["frames"]["caps"]);
        assert_eq!(ca["start"]["taperIsRounded"],true,"{ca}");
        assert_eq!(cb["start"]["requestedExtent"],extent);
        assert_eq!(cb["start"]["emittedExtent"],extent);
        assert_eq!(cb["start"]["autoExtent"],ca["start"]["emittedExtent"]);
        assert_eq!(cb["start"]["endpointRadii"],ca["start"]["endpointRadii"]);
        assert_eq!(cb["start"]["adjacentRadii"],ca["start"]["adjacentRadii"]);
        assert_eq!(cb["end"],ca["end"]);
        assert_eq!(db["frames"]["stations"],da["frames"]["stations"]);
        assert_eq!(db["frames"]["mounts"],da["frames"]["mounts"]);
        assert!((cb["start"]["finalRingCenter"][2].as_f64().unwrap()-(-0.5-extent)).abs()<1e-7);
        let (ga,gb)=(build(&auto,&format!("{shape}-auto")),build(&short,&format!("{shape}-short")));
        for tag in ["body","sweep"] {
            let (za,zb)=(rears(&ga,tag),rears(&gb,tag));
            assert_eq!(za.len(),3);assert_eq!(zb.len(),3);
            assert!(za.iter().zip(&zb).all(|(a,b)|a.is_finite()&&b.is_finite()&&b-a>0.02),"{shape} {tag}: {za:?} {zb:?}");
            eprintln!("{shape} {tag} three LOD rear positions auto {za:?}, short {zb:?}");
        }
        // The unambiguous common-object form controls both ends.
        let mut common=short.clone();common["body"]["params"]["caps"]=json!({"mode":"round","extent":extent});
        common["parts"][0]["params"]["caps"]=json!({"extent":extent});
        let c=layout(&common);
        for tag in ["body","sweep"] {
            let p=prim(&c,tag);
            assert!((p.bounds.min[2]+0.5+extent).abs()<1e-7);
            assert!((p.bounds.max[2]-0.5-extent).abs()<1e-7);
        }
        assert_eq!(binds(&b),binds(&c));
        // zero extent is exactly flat even when the authored mode is taper.
        let mut flat=short.clone();flat["body"]["params"]["caps"]=json!({"start":"flat","end":"taper"});flat["parts"][0]["params"]["caps"]=json!({"start":"flat","end":"round"});
        let mut zero=flat.clone();zero["body"]["params"]["caps"]["start"]=json!({"mode":"taper","extent":0});zero["parts"][0]["params"]["caps"]["start"]=json!({"mode":"round","extent":0});
        let (f,z)=(layout(&flat),layout(&zero));
        for tag in ["body","sweep"] {
            let (p,q)=(prim(&f,tag),prim(&z,tag));
            assert_eq!(p.bounds.min,q.bounds.min);assert_eq!(p.bounds.max,q.bounds.max);
            for k in 0..=12 { let pos=[0.,if tag=="body" {0.5} else {0.85},-0.6+0.1*k as f64];assert_eq!(p.sdf(pos),q.sdf(pos)); }
        }
    }
}
