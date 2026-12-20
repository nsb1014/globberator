//! Phase 4 volume tests from docs/construction-roadmap.md: closed custom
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

/// The integration slice swimmer (version 2, bent at `mid`), with the sail.
fn swimmer() -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
    r["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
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
    let curve = spine.curve.as_ref().unwrap();
    assert!(curve.has_contours());
    let s_mid = spine.arc_of("mid").unwrap();
    let f = spine.frame_at_arc(s_mid).unwrap();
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
    assert_eq!(digest(&a), digest(&b), "start point or winding changed the loft");
    eprintln!("evidence: contour from another start point, wound the other way: identical GLB {}", &digest(&a)[..12]);
    assert_eq!(glb_animations(&a), ["swim"]);
}

/// A self-crossing contour fails at its station pointer and writes
/// nothing; so do too few points, a non-numeric point and a contour that
/// misses the curve. Ellipse and superellipse stations are untouched by the
/// contour machinery, and version 1 ignores a contour with a warning.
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
    assert!(!spine.curve.as_ref().unwrap().has_contours());
    // Version 1 warns at the field and builds as if it were absent.
    let mut v1 = swimmer();
    v1["version"] = json!(1);
    v1["spine"][1].as_object_mut().unwrap().remove("x");
    let control = save(&tmp, "v1.json", &v1);
    v1["spine"][1]["contour"] = json!(KEEL);
    let ignored = save(&tmp, "v1_contour.json", &v1);
    let res = cli(&["rig", "resolve", ignored.to_str().unwrap()]).unwrap();
    let paths: Vec<&str> = res["warnings"].as_array().unwrap().iter().map(|w| w["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["/spine/1/contour"]);
    assert_eq!(digest(&build(&control, &tmp.join("a"))), digest(&build(&ignored, &tmp.join("b"))));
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
