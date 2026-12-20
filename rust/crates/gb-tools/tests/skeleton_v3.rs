//! Phase 3 exit tests from docs/construction-roadmap.md: strict nested
//! fields, authored joint trees, topology edits, constraints and reach, local
//! frames for tips and children, and the phase 3 row of the swimmer
//! integration slice. Everything runs through the command handler shared by
//! the CLI and MCP.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

/// The code and pointer of a failing command, and proof it wrote nothing.
fn refused(args: &[&str], out: &Path) -> (String, String) {
    let err = cli(args).expect_err(&format!("{args:?} should fail"));
    assert!(!out.exists(), "{args:?} wrote {}", out.display());
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("no diagnostic: {err:#}"));
    (d.code.to_string(), d.path.clone())
}

/// Phase 2 deferral: unknown fields nested in limbs, mounts, tips and parts
/// fail in version 2 at their full pointer; version 1 still loads them.
#[test]
fn version_2_rejects_unknown_nested_fields_at_their_pointer() {
    let tmp = scratch("v3-nested");
    let base = || {
        let mut r = gb_tools::ops::new_recipe("Nested", "quadruped").unwrap();
        r["version"] = json!(2);
        r
    };
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, &str)> = vec![
        ("limb", Box::new(|r: &mut Value| { r["limbs"][0]["lenght"] = json!(1); }), "/limbs/0/lenght"),
        ("limb mount", Box::new(|r: &mut Value| { r["limbs"][1]["mount"]["thetta"] = json!(10); }), "/limbs/1/mount/thetta"),
        ("tip", Box::new(|r: &mut Value| { r["limbs"][0]["tip"]["sizee"] = json!(1); }), "/limbs/0/tip/sizee"),
        ("part", Box::new(|r: &mut Value| { r["parts"][0]["colour"] = json!("red"); }), "/parts/0/colour"),
        ("part mount", Box::new(|r: &mut Value| { r["parts"][0]["mount"]["depht"] = json!(1); }), "/parts/0/mount/depht"),
        ("blob params", Box::new(|r: &mut Value| { r["parts"][1]["params"]["radius"] = json!(0.1); }), "/parts/1/params/radius"),
        ("native params", Box::new(|r: &mut Value| {
            r["limbs"][0] = json!({"uid": "fore", "generator": "leg_digitigrade", "role": "foreleg",
                "mount": {"bind": ["r0", "r1", 0.8], "theta": -27, "depth": 0.8}, "params": {"lenght": 1}});
        }), "/limbs/0/params/lenght"),
    ];
    for (name, edit, path) in cases {
        let mut r = base();
        edit(&mut r);
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let out = tmp.join(format!("{}_out", name.replace(' ', "_")));
        let before = digest(&p);
        let (code, at) = refused(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()], &out.join("creature.glb"));
        assert_eq!((code.as_str(), at.as_str()), ("recipe.unknownField", path), "{name}");
        assert_eq!(digest(&p), before);
        // Version 1 keeps reading it.
        let mut v1 = r.clone();
        v1["version"] = json!(1);
        if name != "native params" {
            let p1 = save(&tmp, &format!("{}_v1.json", name.replace(' ', "_")), &v1);
            cli(&["rig", "resolve", p1.to_str().unwrap()]).unwrap_or_else(|e| panic!("{name} v1: {e:#}"));
        }
    }
}

/// Every template, showcase and `describe --examples` recipe migrates to
/// version 2 and validates under the strict nested rules.
#[test]
fn templates_showcases_and_examples_validate_strictly() {
    let tmp = scratch("v3-strict-corpus");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources: Vec<PathBuf> = ["blank", "quadruped"].iter()
        .map(|t| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("templates/{t}.json"))).collect();
    sources.extend(["beagle", "moth", "ray"].iter().map(|n| root.join(format!("examples/{n}/recipe.json"))));
    let examples = cli(&["describe", "--examples"]).unwrap();
    for ex in examples["examples"].as_array().unwrap() {
        let mut r = gb_tools::ops::new_recipe("Example", "blank").unwrap();
        let ops = save(&tmp, "ops.json", &ex["ops"]);
        let base = save(&tmp, "base.json", &r);
        let next = tmp.join(format!("{}.json", ex["id"].as_str().unwrap()));
        cli(&["apply", base.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
        r = read_json(&next);
        sources.push(save(&tmp, &format!("{}.json", ex["id"].as_str().unwrap()), &r));
    }
    for src in sources {
        let out = tmp.join(format!("{}.v2.json", src.parent().unwrap().file_name().unwrap().to_str().unwrap().to_owned() + src.file_stem().unwrap().to_str().unwrap()));
        cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", out.to_str().unwrap()]).unwrap_or_else(|e| panic!("{}: {e:#}", src.display()));
        cli(&["rig", "resolve", out.to_str().unwrap()]).unwrap_or_else(|e| panic!("{}: {e:#}", out.display()));
    }
}

/// Resolver tolerance in recipe units.
const RESOLVER: f64 = 1e-5;
/// Tolerance for positions decoded from float32 GLB matrices.
const GLB: f64 = 1e-4;
/// The integration slice's station move.
const DX: f64 = 0.35;
const CHAIN: [V3; 3] = [[0.0, 0.0, 0.0], [0.0, 0.12, 0.0], [0.0, 0.22, 0.0]];

/// The phase 2 integration slice swimmer, in version 2: the blank template
/// with station `mid` and bone `bend`, the example sail and an authored swim.
fn swimmer(mid_x: Option<f64>) -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["version"] = json!(2);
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

/// The phase 3 row: a mirrored fin branched from `bend`, bound to `mid`,
/// splitting into two tips. Declared child-first to show parent order does
/// not depend on declaration order.
fn fin_joints() -> Value {
    json!([
        {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012},
        {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012},
        {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
        {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03}
    ])
}

fn finned(mid_x: Option<f64>) -> Value {
    let mut r = swimmer(mid_x);
    r["skeleton"] = json!({"joints": fin_joints()});
    r
}

fn assert_close(what: &str, got: V3, want: V3, tol: f64) {
    assert!(len(sub(got, want)) <= tol, "{what}: got {got:?}, want {want:?} (tolerance {tol})");
}

/// Independent transported frame of the swimmer's curve at arc `s_end`: the
/// shared PCHIP, with the lateral axis carried by projection over many small
/// steps rather than by the engine's double reflection. Returns the centre
/// and the lateral, up and tangent axes.
fn reference_frame(stations: &[V3], s_end: f64) -> (V3, [V3; 3]) {
    let mut arc = vec![0.0];
    for w in stations.windows(2) { arc.push(arc.last().unwrap() + len(sub(w[1], w[0]))); }
    let rows: Vec<Vec<f64>> = stations.iter().map(|p| p.to_vec()).collect();
    let f = gb_core::Pchip::new(&arc, &rows);
    let end = *arc.last().unwrap();
    let at = |s: f64| { let v = f.eval(s.clamp(0.0, end)); [v[0], v[1], v[2]] };
    let h = 1e-6;
    let tangent = |s: f64| norm(sub(at((s + h).min(end)), at((s - h).max(0.0))));
    let mut l = norm(cross([0.0, 1.0, 0.0], tangent(0.0)));
    if l[0] < 0.0 { l = scale(l, -1.0); }
    let steps = 200_000;
    for k in 1..=steps {
        let t = tangent(s_end * k as f64 / steps as f64);
        l = norm(sub(l, scale(t, dot(l, t))));
    }
    let t = tangent(s_end);
    (at(s_end), [l, cross(t, l), t])
}

fn stations(x: f64) -> [V3; 3] { [[0.0, 0.5, -0.5], [x, 0.63, 0.0], [0.0, 0.5, 0.5]] }

fn in_frame(axes: &[V3; 3], v: V3) -> V3 { add(add(scale(axes[0], v[0]), scale(axes[1], v[1])), scale(axes[2], v[2])) }
fn local_of(axes: &[V3; 3], v: V3) -> V3 { [dot(v, axes[0]), dot(v, axes[1]), dot(v, axes[2])] }
fn reflect(p: V3, o: V3, n: V3) -> V3 { sub(p, scale(n, 2.0 * dot(sub(p, o), n))) }

/// The left fin tree's expected rest, from the authored offsets in the mid
/// frame, before grounding.
fn expected_left(c: V3, base: &[V3; 3]) -> Vec<(&'static str, V3)> {
    let (s, k) = (20f64.to_radians().sin(), 20f64.to_radians().cos());
    // rotate [0, 0, -20]: about the station tangent, lateral toward ventral.
    let x = sub(scale(base[0], k), scale(base[1], s));
    let fin = add(c, in_frame(base, [0.14, -0.04, 0.0]));
    let mid = add(fin, scale(x, 0.12));
    vec![("fin_L", fin), ("fin_mid_L", mid),
        ("fin_a_L", add(add(mid, scale(x, 0.1)), scale(base[2], 0.05))),
        ("fin_b_L", add(add(mid, scale(x, 0.1)), scale(base[2], -0.06)))]
}

fn joints_view(recipe: &Path) -> Vec<Value> {
    cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap()["joints"].as_array().unwrap().clone()
}

/// Phase 3 exit, integration slice: branch a two-tip fin chain from `bend`,
/// then repeat the phase 2 station move. Both tips follow the station's
/// translated and turned frame in the resolver, the exported binds and swim
/// playback; the paired fins stay opposite across the local lateral axis,
/// not world X; the generated rig and clips are the unfinned swimmer's.
#[test]
fn swimmer_slice_branched_fins_follow_the_station_move() {
    let tmp = scratch("v3-slice");
    let control = save(&tmp, "control.json", &finned(None));
    let offset = save(&tmp, "offset.json", &finned(Some(DX)));
    let plain = save(&tmp, "plain_offset.json", &swimmer(Some(DX)));
    let mut rest = std::collections::BTreeMap::new();
    let mut locals: Vec<Vec<(&str, V3)>> = vec![];
    for (path, x) in [(&control, 0.0), (&offset, DX)] {
        let res = cli(&["rig", "resolve", path.to_str().unwrap()]).unwrap();
        assert!(res.get("warnings").is_none(), "{}", res["warnings"]);
        let r = resolver_rest(path);
        let g = sub(r["pelvis"], [0.0, 0.5, -0.5]);
        assert!(g[0] == 0.0 && g[2] == 0.0, "grounding is vertical: {g:?}");
        let st = stations(x);
        let (c, base) = reference_frame(&st, len(sub(st[1], st[0])));
        assert_close("bend sits on mid", r["bend"], add(c, g), RESOLVER);
        let mut local = vec![];
        for (name, want) in expected_left(c, &base) {
            assert_close(&format!("{name} at x={x}"), r[name], add(want, g), RESOLVER);
            let right = name.replace("_L", "_R");
            // Opposite across the mid frame's lateral axis, through its centre.
            assert_close(&format!("{right} at x={x}"), r[right.as_str()], add(reflect(want, c, base[0]), g), RESOLVER);
            let (lo, ro) = (local_of(&base, sub(r[name], add(c, g))), local_of(&base, sub(r[right.as_str()], add(c, g))));
            assert_close(&format!("{name} and {right} mirror in the local lateral axis"), ro, [-lo[0], lo[1], lo[2]], RESOLVER);
            if x != 0.0 {
                // A world-X mirror through the station centre would put the
                // right fin somewhere else on the bent trunk.
                let world_x = [2.0 * (c[0] + g[0]) - r[name][0], r[name][1], r[name][2]];
                assert!(len(sub(world_x, r[right.as_str()])) > 0.02, "{right} is a world-X mirror of {name}");
            }
            local.push((name, lo));
        }
        locals.push(local);
        rest.insert(x.to_bits(), r);
        // The unified joints view says who owns each authored joint and where it binds.
        let view = joints_view(path);
        let fa = view.iter().find(|j| j["name"] == "fin_a_R").unwrap();
        assert_eq!((fa["id"].as_str(), fa["parent"].as_str(), fa["owner"]["uid"].as_str(), fa["owner"]["side"].as_str(), fa["owner"]["kind"].as_str()),
            (Some("fin_a"), Some("fin_mid_R"), Some("fin"), Some("right"), Some("skeleton")));
        let fin = view.iter().find(|j| j["name"] == "fin_L").unwrap();
        assert_eq!((fin["parent"].as_str(), fin["station"].as_str(), fin["authored"]["path"].as_str()), (Some("bend"), Some("mid"), Some("/skeleton/joints/3")));
    }
    // Both tips keep their place in the station frame: the move is the
    // station's own translation and turn, not a world shift.
    for (a, b) in locals[0].iter().zip(&locals[1]) { assert_close(&format!("{} local", a.0), b.1, a.1, RESOLVER); }
    let (rc, ro) = (&rest[&0f64.to_bits()], &rest[&DX.to_bits()]);
    for tip in ["fin_a_L", "fin_b_L", "fin_a_R", "fin_b_R"] {
        let d = sub(sub(ro[tip], ro["bend"]), sub(rc[tip], rc["bend"]));
        assert!(len(d) > 0.01, "{tip} did not turn with the station frame: {d:?}");
    }

    // The generated rig is the unfinned swimmer's, bone for bone. The sail's
    // volume pivot is the centroid of its voxels, and the fins widen the
    // voxel grid, so it may move by a few micrometres.
    let p = resolver_rest(&plain);
    for (bone, at) in &p { assert_close(&format!("{bone} unchanged by the fins"), ro[bone], *at, if bone == "sail" { RESOLVER } else { 1e-12 }); }
    assert_eq!(ro.len(), p.len() + 8, "eight fin joints added");

    // Exported binds and parents.
    let (gc, go, gp) = (build(&control, &tmp.join("glb_control")), build(&offset, &tmp.join("glb_offset")), build(&plain, &tmp.join("glb_plain")));
    for (glb, r) in [(&gc, rc), (&go, ro)] {
        let binds = glb_bind_positions(glb);
        for (bone, at) in r.iter() { assert_close(&format!("{bone} GLB bind"), binds[bone], *at, GLB); }
        let rest_nodes = glb_world_at(glb, None, 0.0);
        for (bone, at) in r.iter() { assert_close(&format!("{bone} GLB node rest"), rest_nodes[bone].0, *at, GLB); }
        let parents = glb_parents(glb);
        for (j, p) in [("fin_L", "bend"), ("fin_R", "bend"), ("fin_mid_L", "fin_L"), ("fin_mid_R", "fin_R"),
            ("fin_a_L", "fin_mid_L"), ("fin_b_L", "fin_mid_L"), ("fin_a_R", "fin_mid_R"), ("fin_b_R", "fin_mid_R")] {
            assert_eq!(parents[j].as_deref(), Some(p), "{j} parent");
        }
        assert_eq!(glb_animations(glb), ["swim"]);
    }
    let plain_parents = glb_parents(&gp);
    let finned_parents = glb_parents(&go);
    for (j, p) in &plain_parents { assert_eq!(finned_parents[j], *p, "{j} parent changed by the fins"); }

    // Playback: through swim, every fin joint rides bend rigidly, both tips
    // move, and the pair stays opposite across bend's animated lateral axis.
    for (glb, x, r) in [(&gc, 0.0, rc), (&go, DX, ro)] {
        let st = stations(x);
        let (_, base) = reference_frame(&st, len(sub(st[1], st[0])));
        let times = glb_clip_times(glb, "swim");
        assert!(times.len() > 4, "swim has {} keys", times.len());
        let mut samples: Vec<f64> = times.windows(2).flat_map(|w| [w[0], 0.5 * (w[0] + w[1])]).collect();
        samples.push(*times.last().unwrap());
        let start = glb_world_at(glb, Some("swim"), times[0]);
        let mut travel = std::collections::BTreeMap::new();
        let mut turned = 0f64;
        for t in samples {
            let pose = glb_world_at(glb, Some("swim"), t);
            let (b, axes) = pose["bend"];
            turned = turned.max(len(sub(axes[0], [1.0, 0.0, 0.0])));
            for tip in ["fin_L", "fin_mid_L", "fin_a_L", "fin_b_L", "fin_R", "fin_mid_R", "fin_a_R", "fin_b_R"] {
                let rel = local_of(&axes, sub(pose[tip].0, b));
                assert_close(&format!("{tip} rides bend at t={t} x={x}"), rel, sub(r[tip], r["bend"]), GLB);
                let e = travel.entry(tip).or_insert(0f64);
                *e = e.max(len(sub(pose[tip].0, start[tip].0)));
            }
            let lateral = in_frame(&axes, base[0]);
            for tip in ["fin_a", "fin_b"] {
                let (l, rr) = (pose[format!("{tip}_L").as_str()].0, pose[format!("{tip}_R").as_str()].0);
                assert_close(&format!("{tip} pair at t={t} x={x}"), rr, reflect(l, b, lateral), GLB);
            }
        }
        assert!(turned > 0.02, "swim never turns bend (x={x})");
        for tip in ["fin_a_L", "fin_b_L", "fin_a_R", "fin_b_R"] {
            assert!(travel[tip] > 0.01, "{tip} moves only {} during swim (x={x})", travel[tip]);
        }
    }
}

/// Phase 3 item 1: authored joint trees in any declaration order, with
/// several top-level branches, repeats, station binding, and a prims part
/// weighted along authored joints.
#[test]
fn joint_trees_place_repeats_stations_and_joined_parts() {
    let tmp = scratch("v3-tree");
    let mut r = finned(None);
    let extra = json!([
        {"id": "spike_tip", "parent": "spike", "at": [0, 0.05, 0]},
        {"id": "spike", "parent": "chest", "at": [0, 0.12, -0.1], "repeat": {"count": 3, "at": [0, 0, 0.05], "rotate": [10, 0, 0]}},
        {"id": "keel", "parent": "pelvis", "station": "mid", "at": [0, -0.1, 0], "contacts": {"tip": [0, -0.02, 0]}, "socket": "keel_tip"}
    ]);
    r["skeleton"]["joints"].as_array_mut().unwrap().extend(extra.as_array().unwrap().iter().cloned());
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "web", "part": "prims",
        "params": {"joints": ["fin_L", "fin_mid_L", "fin_a_L"], "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.2, -0.07, 0.05], "r": [0.02, 0.01]}]}}));
    let forward = save(&tmp, "forward.json", &r);
    let mut rev = r.clone();
    rev["skeleton"]["joints"].as_array_mut().unwrap().reverse();
    let reversed = save(&tmp, "reversed.json", &rev);
    let (a, b) = (resolver_rest(&forward), resolver_rest(&reversed));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (k, p) in &a { assert_close(&format!("{k} in reverse order"), b[k], *p, 1e-12); }
    let view = |p: &Path| -> std::collections::BTreeMap<String, Option<String>> {
        joints_view(p).iter().map(|j| (j["name"].as_str().unwrap().to_string(), j["parent"].as_str().map(str::to_string))).collect()
    };
    assert_eq!(view(&forward), view(&reversed));

    let g = sub(a["pelvis"], [0.0, 0.5, -0.5]);
    // Repeats step in the chest's transported frame (the curve's end), and
    // each copy's child follows its own turned frame.
    let st = stations(0.0);
    let (_, chest) = reference_frame(&st, len(sub(st[1], st[0])) + len(sub(st[2], st[1])));
    for i in 0..3 {
        let at = add(sub(a["chest"], g), in_frame(&chest, [0.0, 0.12, -0.1 + 0.05 * i as f64]));
        assert_close(&format!("spike_{i}"), a[format!("spike_{i}").as_str()], add(at, g), RESOLVER);
        let turn = (10.0 * i as f64).to_radians();
        let up = add(scale(chest[1], turn.cos()), scale(chest[2], turn.sin()));
        assert_close(&format!("spike_tip_{i}"), a[format!("spike_tip_{i}").as_str()], add(add(at, scale(up, 0.05)), g), RESOLVER);
    }
    // Station binding: keel hangs from pelvis but sits in mid's frame.
    let (c, mid) = reference_frame(&st, len(sub(st[1], st[0])));
    assert_close("keel", a["keel"], add(add(c, scale(mid[1], -0.1)), g), RESOLVER);
    let res = cli(&["rig", "resolve", forward.to_str().unwrap()]).unwrap();
    let keel = res["joints"].as_array().unwrap().iter().find(|j| j["name"] == "keel").unwrap();
    assert_eq!((keel["parent"].as_str(), keel["station"].as_str()), (Some("pelvis"), Some("mid")));
    let contact = res["contacts"].as_array().unwrap().iter().find(|c| c[0] == "keel.tip").unwrap_or_else(|| panic!("no keel.tip: {}", res["contacts"]));
    let tip: V3 = [0, 1, 2].map(|i| contact[1][i].as_f64().unwrap());
    assert_close("keel.tip contact", tip, add(a["keel"], scale(mid[1], -0.02)), RESOLVER);
    assert!(res["sockets"].to_string().contains("keel_tip"), "keel_tip socket missing: {}", res["sockets"]);

    // The joined part builds, skinned to the authored joints it names.
    let glb = build(&forward, &tmp.join("glb"));
    let binds = glb_bind_positions(&glb);
    for k in ["spike_tip_2", "keel", "fin_a_L"] { assert!(binds.contains_key(k), "{k} not skinned"); }

    // A joined part takes its place from its joints, so a host is a contradiction.
    let mut hosted = r.clone();
    hosted["parts"][1]["mount"] = json!({"bind": ["r0", "mid", 0.5], "theta": 0});
    let p = save(&tmp, "hosted.json", &hosted);
    let (code, at) = refused(&["build", p.to_str().unwrap(), "--out", tmp.join("hosted").to_str().unwrap()], &tmp.join("hosted/creature.glb"));
    assert_eq!((code.as_str(), at.as_str()), ("rig.ambiguousHost", "/parts/1/params/joints"));
    let mut missing = r.clone();
    missing["parts"][1]["params"]["joints"][2] = json!("fin_c_L");
    let p = save(&tmp, "missing.json", &missing);
    let (code, at) = refused(&["build", p.to_str().unwrap(), "--out", tmp.join("missing").to_str().unwrap()], &tmp.join("missing/creature.glb"));
    assert_eq!((code.as_str(), at.as_str()), ("rig.unknownParent", "/parts/1/params/joints/2"));
}

/// Phase 3 item 1: an invalid joint tree fails at its pointer and writes nothing.
#[test]
fn invalid_joint_trees_fail_at_their_pointer() {
    let tmp = scratch("v3-tree-errors");
    type Edit = Box<dyn Fn(&mut Vec<Value>)>;
    let cases: Vec<(&str, Edit, &str, &str)> = vec![
        ("cycle", Box::new(|j| { j.push(json!({"id": "p", "parent": "q"})); j.push(json!({"id": "q", "parent": "p"})); }),
            "rig.cycle", "/skeleton/joints/4/parent"),
        ("missing parent", Box::new(|j| { j[0]["parent"] = json!("fin_middle"); }), "rig.unknownParent", "/skeleton/joints/0/parent"),
        ("generated id", Box::new(|j| { j.push(json!({"id": "bend", "parent": "chest"})); }), "rig.contradiction", "/skeleton/joints/4/id"),
        ("generated name", Box::new(|j| { j.push(json!({"id": "s", "name": "sail_1", "parent": "chest"})); }), "rig.contradiction", "/skeleton/joints/4/id"),
        ("zero axis", Box::new(|j| { j[3]["constraint"] = json!({"type": "hinge", "axis": [0, 0, 0]}); }), "rig.invalidFrame", "/skeleton/joints/3/constraint/axis"),
        ("inverted limit", Box::new(|j| { j[3]["constraint"] = json!({"type": "hinge", "axis": [0, 0, 1], "min": 30, "max": -10}); }), "rig.invalidLimit", "/skeleton/joints/3/constraint/min"),
        ("duplicate id", Box::new(|j| { j[1]["id"] = json!("fin_b"); }), "rig.ambiguous", "/skeleton/joints/1/id"),
        ("duplicate after mirror", Box::new(|j| { j.push(json!({"id": "other", "name": "fin_L", "parent": "chest"})); }), "rig.ambiguous", "/skeleton/joints/4"),
        ("duplicate after repeat", Box::new(|j| {
            j.push(json!({"id": "seg", "parent": "chest", "repeat": {"count": 2}}));
            j.push(json!({"id": "seg_1", "parent": "chest"}));
        }), "rig.ambiguous", "/skeleton/joints/5"),
        ("nested mirror", Box::new(|j| { j[2]["mirror"] = json!(true); }), "rig.invalidMirror", "/skeleton/joints/2/mirror"),
        ("missing station", Box::new(|j| { j[3]["station"] = json!("waist"); }), "rig.unknownStation", "/skeleton/joints/3/station"),
        ("unknown field", Box::new(|j| { j[0]["lenght"] = json!(1); }), "recipe.unknownField", "/skeleton/joints/0/lenght"),
        ("bad offset", Box::new(|j| { j[0]["at"] = json!([0.1, 0]); }), "recipe.invalidField", "/skeleton/joints/0/at"),
    ];
    for (name, edit, code, path) in cases {
        let mut r = finned(None);
        edit(r["skeleton"]["joints"].as_array_mut().unwrap());
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let before = digest(&p);
        let out = tmp.join(name.replace(' ', "_"));
        let (c, at) = refused(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()], &out.join("creature.glb"));
        assert_eq!((c.as_str(), at.as_str()), (code, path), "{name}");
        assert_eq!(digest(&p), before, "{name} changed its recipe");
        // The resolver refuses it the same way.
        let err = cli(&["rig", "resolve", p.to_str().unwrap()]).unwrap_err();
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: {err:#}"));
        assert_eq!(d.code, code, "{name}");
    }
}

/// Preview `ops` on `recipe` with its current revision; with `out`, also
/// write the candidate there (refused unless applicable).
fn preview(recipe: &Path, ops: &Value, out: Option<&Path>) -> anyhow::Result<Value> {
    let rev = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    let ops_path = recipe.with_extension(format!("ops{}.json", std::process::id()));
    write_json(&ops_path, ops);
    let mut args = vec!["rig", "resolve", recipe.to_str().unwrap(), "--ops", ops_path.to_str().unwrap(), "--revision", rev.as_str()];
    if let Some(o) = out { args.extend(["--out", o.to_str().unwrap()]); }
    cli(&args)
}

/// The bent swimmer with its fin tree, an unpaired crest tree on the chest
/// that turns its own frame, and a flap clip keyed on one fin tip.
fn editable() -> Value {
    let mut r = finned(Some(DX));
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "crest", "parent": "chest", "at": [0.02, 0.1, -0.05], "rotate": [25, -10, 15], "radius": 0.02}),
        json!({"id": "crest_tip", "parent": "crest", "at": [0, 0.08, 0.03], "rotate": [0, 30, 0], "radius": 0.012,
            "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -15, "max": 40}}),
        json!({"id": "crest_end", "parent": "crest_tip", "at": [0.01, 0.06, 0], "radius": 0.008}),
    ]);
    r["motion"]["include"] = json!(["swim", "flap"]);
    r["motion"]["clips"] = json!({"flap": {"base": "swim", "overlay": {"bone:fin_a_L.rotation": [[0, 0, 0, 0], [0.5, 0, 0, 20], [1, 0, 0, 0]]}}});
    r
}

/// Every bone of `a` sits at the same rest in `b`. The sail's root is a
/// volume pivot (its clay's voxel centroid), which moves by micrometres when
/// other clay changes the voxel grid, so it is compared within one voxel.
fn rests_close(what: &str, a: &std::collections::BTreeMap<String, V3>, b: &std::collections::BTreeMap<String, V3>, skip: &[&str]) {
    for (k, p) in a {
        if skip.contains(&k.as_str()) { continue; }
        if k == "sail" { assert_close(&format!("{what}: sail volume pivot"), b[k], *p, 0.016); continue; }
        let q = b.get(k).unwrap_or_else(|| panic!("{what}: {k} missing"));
        assert_close(&format!("{what}: {k}"), *q, *p, RESOLVER);
    }
}

/// Phase 3 exit: reparent one branch with rest preserved, in a mirrored tree
/// and across trees with turned frames; `keep: local` moves it instead.
#[test]
fn reparent_keeps_world_rest_and_previews_its_reach() {
    let tmp = scratch("v3-reparent");
    let src = save(&tmp, "src.json", &editable());
    let before = resolver_rest(&src);
    // Within the mirrored fin: fin_b moves from fin_mid up to fin.
    let out = tmp.join("fin_b.json");
    let p = preview(&src, &json!([{"op": "reparent", "joint": "fin_b", "parent": "fin"}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let change = &p["changes"][0];
    assert_eq!((change["before"].as_str(), change["after"].as_str(), change["keep"].as_str()), (Some("fin_mid"), Some("fin"), Some("world")));
    let reach: Vec<&str> = change["reach"]["descendants"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(reach, ["fin_b_L", "fin_b_R"]);
    let after = resolver_rest(&out);
    rests_close("fin_b reparented", &before, &after, &[]);
    let parents = |p: &Path| -> std::collections::BTreeMap<String, Option<String>> {
        joints_view(p).iter().map(|j| (j["name"].as_str().unwrap().to_string(), j["parent"].as_str().map(str::to_string))).collect()
    };
    let pa = parents(&out);
    assert_eq!((pa["fin_b_L"].as_deref(), pa["fin_b_R"].as_deref()), (Some("fin_L"), Some("fin_R")));
    assert_eq!(p["changedBones"], json!(["fin_b_L", "fin_b_R"]), "only the reparented copies change parent");

    // Across trees with turned frames: crest_tip moves onto bend, keeping
    // its own frame, so crest_end stays put too.
    let out = tmp.join("crest_tip.json");
    let p = preview(&src, &json!([{"op": "reparent", "joint": "crest_tip", "parent": "bend"}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    rests_close("crest_tip reparented", &before, &resolver_rest(&out), &[]);
    let reach = &p["changes"][0]["reach"];
    assert_eq!(reach["descendants"], json!(["crest_end", "crest_tip"]));
    assert_eq!(reach["constraints"], json!(["crest_tip"]));
    let moved = read_json(&out);
    let tip = moved["skeleton"]["joints"].as_array().unwrap().iter().find(|x| x["id"] == "crest_tip").unwrap();
    assert_eq!(tip["parent"], "bend");
    assert_ne!(tip["at"], json!([0, 0.08, 0.03]), "the local offset is recomputed for the new parent");
    // Its constraint frame turns with it: the joints view reports the same world axes.
    let frame = |p: &Path| joints_view(p).iter().find(|j| j["name"] == "crest_tip").unwrap()["authored"]["frame"].clone();
    let (fa, fb) = (frame(&src), frame(&out));
    for k in 0..3 {
        let v = |f: &Value| -> V3 { [0, 1, 2].map(|i| f[k][i].as_f64().unwrap()) };
        assert_close(&format!("crest_tip axis {k}"), v(&fb), v(&fa), 1e-9);
    }

    // keep: local keeps the authored offset and so moves the branch.
    let out = tmp.join("local.json");
    let p = preview(&src, &json!([{"op": "reparent", "joint": "crest_tip", "parent": "bend", "keep": "local"}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true);
    let after = resolver_rest(&out);
    assert!(len(sub(after["crest_tip"], before["crest_tip"])) > 0.05, "keep local should move the joint");
    let st = stations(DX);
    let (_, mid) = reference_frame(&st, len(sub(st[1], st[0])));
    assert_close("keep local offset", sub(after["crest_tip"], after["bend"]), in_frame(&mid, [0.0, 0.08, 0.03]), RESOLVER);

    // The edited candidate still builds, and the fin tips still carry flap.
    let glb = build(&tmp.join("fin_b.json"), &tmp.join("glb"));
    assert_eq!(glb_animations(&glb), ["swim", "flap"]);
}

/// Phase 3 item 3: insert, branch and split add joints without moving the
/// existing ones; mirror and detach change names, and the preview says which
/// live references that orphans.
#[test]
fn insert_branch_split_mirror_and_detach_preview_their_effects() {
    let tmp = scratch("v3-topology");
    let src = save(&tmp, "src.json", &editable());
    let before = resolver_rest(&src);

    // Split the fin between fin and fin_mid: the knuckle sits halfway and
    // nothing else moves.
    let out = tmp.join("split.json");
    let p = preview(&src, &json!([{"op": "splitJoint", "joint": "fin_mid", "id": "knuckle", "fraction": 0.25}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["addedBones"], json!(["knuckle_L", "knuckle_R"]));
    let after = resolver_rest(&out);
    rests_close("split", &before, &after, &[]);
    for s in ["_L", "_R"] {
        let want = add(before[&format!("fin{s}")], scale(sub(before[&format!("fin_mid{s}")], before[&format!("fin{s}")]), 0.25));
        assert_close(&format!("knuckle{s}"), after[&format!("knuckle{s}")], want, RESOLVER);
    }

    // Branch two joints from fin_a and insert one that adopts crest_end.
    let out = tmp.join("branch.json");
    let p = preview(&src, &json!([
        {"op": "branch", "from": "fin_a", "joints": [{"id": "ray1", "at": [0.04, 0, 0.02], "radius": 0.006}, {"id": "ray2", "at": [0.03, 0, 0.01]}]},
        {"op": "insertJoint", "item": {"id": "crest_mid", "parent": "crest_tip", "at": [0, 0.03, 0]}, "adopt": ["crest_end"]}
    ]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["addedBones"], json!(["crest_mid", "ray1_L", "ray1_R", "ray2_L", "ray2_R"]));
    rests_close("branch and insert", &before, &resolver_rest(&out), &[]);
    let view = joints_view(&out);
    let parent = |n: &str| view.iter().find(|j| j["name"] == n).unwrap()["parent"].as_str().unwrap().to_string();
    assert_eq!((parent("ray1_R"), parent("ray2_R"), parent("crest_end")), ("fin_a_R".into(), "ray1_R".into(), "crest_mid".into()));

    // Mirroring the crest renames it; its clip-free joints orphan nothing,
    // and the new pair is opposite across the chest's lateral axis.
    let out = tmp.join("mirror.json");
    let p = preview(&src, &json!([{"op": "mirrorJoint", "joint": "crest"}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["removedBones"], json!(["crest", "crest_end", "crest_tip"]));
    let after = resolver_rest(&out);
    rests_close("mirror keeps the left copy", &before.iter().filter(|(k, _)| k.starts_with("crest")).map(|(k, v)| (format!("{k}_L"), *v)).collect(), &after, &[]);

    // Detaching fin_a takes it out of the mirrored tree: fin_a_L and fin_a_R
    // become one fin_a, so flap's track is orphaned and nothing is written.
    let out = tmp.join("detach.json");
    let p = preview(&src, &json!([{"op": "detachJoint", "joint": "fin_a", "to": "bend"}]), None).unwrap();
    assert_eq!(p["applicable"], false);
    let d = &p["diagnostics"][0];
    assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some("rig.orphanTrack"), Some("/motion/clips/flap/overlay/bone:fin_a_L.rotation")));
    let err = preview(&src, &json!([{"op": "detachJoint", "joint": "fin_a", "to": "bend"}]), Some(&out)).unwrap_err();
    assert!(format!("{err:#}").contains("rig.invalidEdit"), "{err:#}");
    assert!(!out.exists());
    // Detaching onto another authored joint is reparent's job.
    let err = preview(&src, &json!([{"op": "detachJoint", "joint": "fin_a", "to": "crest"}]), None).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().code, "rig.invalidEdit");
}

/// Phase 3 exit: a cyclic edit and an orphaned clip fail atomically, and a
/// removal goes through only with an explicit remap of its live references.
#[test]
fn cyclic_edits_and_orphaned_clips_fail_atomically() {
    let tmp = scratch("v3-atomic");
    let src = save(&tmp, "src.json", &editable());
    let digest0 = digest(&src);
    let out = tmp.join("next.json");

    // A cycle: fin under its own tip, alone or after an applicable op.
    for ops in [json!([{"op": "reparent", "joint": "fin", "parent": "fin_a"}]),
        json!([{"op": "splitJoint", "joint": "crest_tip", "id": "k"}, {"op": "reparent", "joint": "fin_mid", "parent": "fin_b"}])] {
        let err = preview(&src, &ops, Some(&out)).unwrap_err();
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
        assert_eq!(d.code, "rig.cycle", "{err:#}");
        assert!(!out.exists());
    }
    // A cycle written straight into the recipe is refused on load as well.
    let mut cyclic = editable();
    cyclic["skeleton"]["joints"][3]["parent"] = json!("fin_b");
    let p = save(&tmp, "cyclic.json", &cyclic);
    let (code, _) = refused(&["build", p.to_str().unwrap(), "--out", tmp.join("cyc").to_str().unwrap()], &tmp.join("cyc/creature.glb"));
    assert_eq!(code, "rig.cycle");

    // Removing fin_a orphans flap's track: not applicable, nothing written.
    let remove = json!([{"op": "removeJoint", "joint": "fin_a"}]);
    let p = preview(&src, &remove, None).unwrap();
    assert_eq!(p["applicable"], false);
    assert_eq!(p["removedBones"], json!(["fin_a_L", "fin_a_R"]));
    assert_eq!(p["changes"][0]["reach"]["tracks"], json!(["/motion/clips/flap/overlay/bone:fin_a_L.rotation"]));
    assert!(preview(&src, &remove, Some(&out)).is_err());
    assert!(!out.exists());
    // With an explicit remap the track moves to fin_mid and the clip bakes.
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_a", "remap": {"fin_a_L": "fin_mid_L"}}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["changes"][0]["remapped"], json!(["/motion/clips/flap/overlay/bone:fin_a_L.rotation"]));
    assert!(p["validatedClips"].as_array().unwrap().iter().any(|c| c == "flap"));
    assert!(read_json(&out)["motion"]["clips"]["flap"]["overlay"].get("bone:fin_mid_L.rotation").is_some());
    // Removing a joint lifts its children, keeping their world rest.
    let lifted = tmp.join("lifted.json");
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "crest_tip"}]), Some(&lifted)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    rests_close("crest_tip removed", &resolver_rest(&src), &resolver_rest(&lifted), &["crest_tip"]);
    assert_eq!(digest(&src), digest0, "a preview changed its source");
}
