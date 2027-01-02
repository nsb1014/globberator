//! Strict nested
//! fields, authored joint trees, topology edits, constraints and reach, local
//! frames for tips and children, and the phase 3 row of the swimmer
//! integration slice. Everything runs through the command handler shared by
//! the CLI and MCP.
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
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

/// A prims part on the quadruped's trunk with extra params and shape keys.
fn sail(params: Value, shape: Value) -> Value {
    let mut cone = json!({"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, 0], "r": [0.03, 0.01]});
    for (k, v) in shape.as_object().unwrap() { cone[k] = v.clone(); }
    let mut p = json!({"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": [cone]});
    for (k, v) in params.as_object().unwrap() { p[k] = v.clone(); }
    json!({"uid": "sail", "part": "prims", "mount": {"bind": ["r3", "r4", 1], "theta": 90, "depth": 0.15}, "params": p})
}

#[test]
fn unknown_nested_fields_are_refused_at_their_pointer() {
    let tmp = scratch("v3-nested");
    let base = || bodies::walker("Nested");
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, &str)> = vec![
        ("limb", Box::new(|r: &mut Value| { r["limbs"][0]["lenght"] = json!(1); }), "/limbs/0/lenght"),
        ("limb mount", Box::new(|r: &mut Value| { r["limbs"][1]["mount"]["thetta"] = json!(10); }), "/limbs/1/mount/thetta"),
        ("tip", Box::new(|r: &mut Value| { r["limbs"][0]["tip"]["sizee"] = json!(1); }), "/limbs/0/tip/sizee"),
        ("part", Box::new(|r: &mut Value| { r["parts"][0]["colour"] = json!("red"); }), "/parts/0/colour"),
        ("part mount", Box::new(|r: &mut Value| { r["parts"][0]["mount"]["depht"] = json!(1); }), "/parts/0/mount/depht"),
        ("blob params", Box::new(|r: &mut Value| { r["parts"][1]["params"]["radius"] = json!(0.1); }), "/parts/1/params/radius"),
        ("tip params", Box::new(|r: &mut Value| { r["limbs"][0]["tip"]["params"]["lenght"] = json!(1); }), "/limbs/0/tip/params/lenght"),
        ("own tip params", Box::new(|r: &mut Value| {
            r["limbs"][0]["tip"] = json!({"part": "prims", "params": {"lenght": 1, "shapes": hoof()["params"]["shapes"]}});
        }), "/limbs/0/tip/params/lenght"),
        ("prims tip params", Box::new(|r: &mut Value| {
            r["limbs"][0]["tip"] = json!({"part":"prims","params":{"blend":0.02,"shapes":[{"type":"cone","a":[0,0.0072,0],"b":[0,-0.0324,0.009],"r":[0.036,0.045]}],"contacts":{"heel":[0,-0.072,-0.012599999999999998],"toe":[0,-0.072,0.030599999999999995]},"lenght":1}});
        }), "/limbs/0/tip/params/lenght"),
        ("prims params", Box::new(|r: &mut Value| { r["parts"].as_array_mut().unwrap().push(sail(json!({"lenght": 1}), json!({}))); }), "/parts/4/params/lenght"),
        ("prims shape", Box::new(|r: &mut Value| { r["parts"].as_array_mut().unwrap().push(sail(json!({}), json!({"radus": 1}))); }), "/parts/4/params/shapes/0/radus"),
    ];
    // Recognised controls on every one of those paths still load.
    let mut ok = base();
    ok["limbs"][0]["tip"] = hoof();
    ok["limbs"][1]["tip"] = json!({"part":"prims","params":{"blend":0.02,"shapes":[{"type":"cone","a":[0,0.008,0],"b":[0,-0.036000000000000004,0.01],"r":[0.04,0.05]}],"contacts":{"heel":[0,-0.08,-0.013999999999999999],"toe":[0,-0.08,0.034]}}});
    ok["parts"].as_array_mut().unwrap().push(sail(json!({"tone": 0.5}), json!({"blend": 0.01})));
    let p = save(&tmp, "known_nested.json", &ok);
    cli(&["rig", "resolve", p.to_str().unwrap()]).unwrap_or_else(|e| panic!("known nested params: {e:#}"));
    for (name, edit, path) in cases {
        let mut r = base();
        edit(&mut r);
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let out = tmp.join(format!("{}_out", name.replace(' ', "_")));
        let before = digest(&p);
        let (code, at) = refused(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()], &out.join("creature.glb"));
        assert_eq!((code.as_str(), at.as_str()), ("recipe.unknownField", path), "{name}");
        assert_eq!(digest(&p), before);
    }
}

#[test]
fn retired_named_tips_are_rejected_at_the_recipe_path_without_writing_an_export() {
    let tmp = scratch("v3-retired-tips");
    for name in ["cap", "hoof", "foot", "pad", "claw", "bird_foot", "paw_digitigrade"] {
        let mut r = bodies::walker("Retired tip");
        r["limbs"][0]["tip"] = json!({"part": name});
        let src = save(&tmp, &format!("{name}.json"), &r);
        let out = tmp.join(format!("{name}_out"));
        let before = digest(&src);
        let err = cli(&["build", src.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(name);
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: {err:#}"));
        assert_eq!(d.code, "recipe.retiredTip");
        assert_eq!(d.path, "/limbs/0/tip/part");
        assert_eq!(d.received.as_ref(),Some(&json!(name))); assert_eq!(d.allowed["const"],"prims");
        assert!(!out.join("creature.glb").exists());
        assert_eq!(digest(&src), before);
    }
}

/// The template, the test bodies and every anatomy ops fixture
/// have no field the engine doesn't read.
#[test]
fn templates_bodies_and_examples_validate_strictly() {
    let tmp = scratch("v3-strict-corpus");
    let mut sources: Vec<PathBuf> = vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("templates/blank.json"),
    ];
    for body in [bodies::walker("walker"), authored_bodies::six_legs("six_legs"), bodies::flyer("flyer"), bodies::swimmer("swimmer")] {
        sources.push(save(&tmp, &format!("{}.json", body["name"].as_str().unwrap()), &body));
    }
    let examples: Value = serde_json::from_str(include_str!("fixtures/anatomy_ops.json")).unwrap();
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
        cli(&["rig", "resolve", src.to_str().unwrap()]).unwrap_or_else(|e| panic!("{}: {e:#}", src.display()));
    }
}

/// Resolver tolerance in recipe units.
const RESOLVER: f64 = 1e-5;
/// Tolerance for positions decoded from float32 GLB matrices.
const GLB: f64 = 1e-4;
/// The integration slice's station move.
const DX: f64 = 0.35;
const CHAIN: [V3; 3] = [[0.0, 0.0, 0.0], [0.0, 0.12, 0.0], [0.0, 0.22, 0.0]];

/// The integration slice swimmer: the blank template
/// with station `mid` and bone `bend`, the example sail and an authored swim.
fn swimmer(mid_x: Option<f64>) -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    let mut mid = json!({"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18});
    if let Some(x) = mid_x { mid["x"] = json!(x); }
    r["spine"].as_array_mut().unwrap().insert(1, mid);
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
    // The three authored trunk joints turn; fin branches remain passive
    // unless explicitly edited below.
    for n in ["pelvis","bend","chest"] {
        r["rig"]["constraints"][n]=common::swing([0.,0.,1.],[0.,1.,0.],50.,[-35.,35.]);
    }
    r["rig"]["constraints"]["pelvis"]["translation"]=json!([[-0.35,0.35],[-0.12,0.12],[-0.35,0.35]]);
    r["motion"] = common::axial_slice_motion("bend");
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
        ("reference outside signed chart", Box::new(|j| { j[3]["constraint"] = json!({"type": "hinge", "axis": [0, 0, 1], "min": -15, "max": 40, "reference": 200}); }), "rig.invalidLimit", "/skeleton/joints/3/constraint/reference"),
        ("swing reference", Box::new(|j| { j[3]["constraint"] = json!({"type": "swing", "cone": 30, "reference": 5}); }), "rig.invalidLimit", "/skeleton/joints/3/constraint/reference"),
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
    // The flap and its deliberate remap destination have the small
    // multi-axis range needed for authored 20° Z and 5° Y keys.
    for j in r["skeleton"]["joints"].as_array_mut().unwrap(){
        if j["id"]=="fin_a"||j["id"]=="fin_mid"{
            j["constraint"]=common::swing([1.,0.,0.],[0.,1.,0.],25.,[-25.,25.]);
        }
    }
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "crest", "parent": "chest", "at": [0.02, 0.1, -0.05], "rotate": [25, -10, 15], "radius": 0.02,
            "constraint":{"type":"free","forward":[0,1,0],"up":[0,0,1]}}),
        json!({"id": "crest_tip", "parent": "crest", "at": [0, 0.08, 0.03], "rotate": [0, 30, 0], "radius": 0.012,
            "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -15, "max": 40}}),
        json!({"id": "crest_end", "parent": "crest_tip", "at": [0.01, 0.06, 0], "radius": 0.008}),
    ]);
    r["motion"]["include"] = json!(["swim", "flap"]);
    r["motion"]["clips"]["flap"] = json!({"from":"rest", "length":1,"loop":true,"ground":false,"tracks": {"bone:fin_a_L.rotation": [[0, 0, 0, 0], [0.5, 0, 0, 20], [1, 0, 0, 0]]}});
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
    // would become one fin_a, which a world-preserving edit refuses.
    let out = tmp.join("detach.json");
    let detach = json!([{"op": "detachJoint", "joint": "fin_a", "to": "bend"}]);
    let err = preview(&src, &detach, Some(&out)).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().map(|d| d.code), Some("rig.restMoved"), "{err:#}");
    assert!(!out.exists());
    // Accepting the move still orphans flap's track, so nothing is written.
    let detach = json!([{"op": "detachJoint", "joint": "fin_a", "to": "bend", "allowMove": true}]);
    let p = preview(&src, &detach, None).unwrap();
    assert_eq!(p["applicable"], false);
    let d = &p["diagnostics"][0];
    assert_eq!((d["code"].as_str(), d["path"].as_str()), (Some("rig.orphanTrack"), Some("/motion/clips/flap/tracks/bone:fin_a_L.rotation")));
    let err = preview(&src, &detach, Some(&out)).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("rig.inapplicableEdit","--out"));assert!(d.received.is_some());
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
    assert_eq!(p["changes"][0]["reach"]["tracks"], json!(["/motion/clips/flap/tracks/bone:fin_a_L.rotation"]));
    assert!(preview(&src, &remove, Some(&out)).is_err());
    assert!(!out.exists());
    // With an explicit remap the track moves to fin_mid and the clip bakes.
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_a", "remap": {"fin_a_L": "fin_mid_L"}}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["changes"][0]["remapped"], json!(["/motion/clips/flap/tracks/bone:fin_a_L.rotation"]));
    assert!(p["validatedClips"].as_array().unwrap().iter().any(|c| c == "flap"));
    assert!(read_json(&out)["motion"]["clips"]["flap"]["tracks"].get("bone:fin_mid_L.rotation").is_some());
    // Removing a joint lifts its children, keeping their world rest.
    let lifted = tmp.join("lifted.json");
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "crest_tip"}]), Some(&lifted)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    rests_close("crest_tip removed", &resolver_rest(&src), &resolver_rest(&lifted), &["crest_tip"]);
    assert_eq!(digest(&src), digest0, "a preview changed its source");
}

/// Review finding on 7639074: a remap must not overwrite a live entry that
/// already uses the destination name, in clip tracks or pivots.
#[test]
fn remap_refuses_to_overwrite_an_occupied_destination() {
    let tmp = scratch("v3-remap");
    let mut r = editable();
    r["motion"]["clips"]["flap"]["tracks"]["bone:fin_mid_L.rotation"] = json!([[0, 0, 5, 0], [1, 0, 0, 0]]);
    let src = save(&tmp, "two_tracks.json", &r);
    let out = tmp.join("next.json");
    let remove = json!([{"op": "removeJoint", "joint": "fin_a", "remap": {"fin_a_L": "fin_mid_L"}}]);
    let err = preview(&src, &remove, Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("rig.remapCollision", "/motion/clips/flap/tracks/bone:fin_a_L.rotation"));
    assert!(!out.exists());
    // An explicit replace lets the remapped track win, leaving one entry.
    let mut ops = remove.clone();
    ops[0]["replace"] = json!(true);
    let p = preview(&src, &ops, Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let tracks = read_json(&out)["motion"]["clips"]["flap"]["tracks"].clone();
    assert_eq!(tracks.as_object().unwrap().len(), 1, "{tracks}");
    assert_eq!(tracks["bone:fin_mid_L.rotation"], json!([[0, 0, 0, 0], [0.5, 0, 0, 20], [1, 0, 0, 0]]));

    // Pivots use the same rule.
    let mut r = editable();
    let rest = resolver_rest(&save(&tmp, "plain.json", &r));
    r["rig"]["pivots"] = json!({"fin_a_L": rest["fin_a_L"], "fin_mid_L": rest["fin_mid_L"]});
    let src = save(&tmp, "two_pivots.json", &r);
    let out = tmp.join("pivots.json");
    let err = preview(&src, &remove, Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("rig.remapCollision", "/rig/pivots/fin_a_L"));
    assert!(!out.exists());
    // Two sources landing on one free name collide too.
    let both = json!([{"op": "removeJoint", "joint": "fin_b", "remap": {"fin_b_L": "fin_L", "fin_b_R": "fin_L"}}]);
    let mut r = editable();
    r["motion"]["clips"]["flap"]["tracks"] = json!({"bone:fin_b_L.rotation": [[0, 0, 0, 0], [1, 0, 0, 0]], "bone:fin_b_R.rotation": [[0, 0, 0, 0], [1, 0, 0, 0]]});
    let src = save(&tmp, "two_sources.json", &r);
    let err = preview(&src, &both, None).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().code, "rig.remapCollision");
}

/// Poses of one hinge at the given angles, through `rig reach`: the
/// positions of every bone and the bone keys that bake each pose.
fn hinge_poses(recipe: &Path, joints: &[&str], angles: &[Value]) -> Vec<(std::collections::BTreeMap<String, V3>, Value)> {
    angles.iter().map(|a| {
        let spec = save(recipe.parent().unwrap(), "angles.json", &json!({"angles": joints.iter().map(|j| (j.to_string(), a.clone())).collect::<serde_json::Map<_, _>>()}));
        let r = cli(&["rig", "reach", recipe.to_str().unwrap(), "--spec", spec.to_str().unwrap()]).unwrap();
        let pos = r["positions"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), [0, 1, 2].map(|i| v[i].as_f64().unwrap()))).collect();
        (pos, r["tracks"].clone())
    }).collect()
}

/// A clip that steps through baked poses, one key per pose, `dt` apart.
fn baked_clip(poses: &[(std::collections::BTreeMap<String, V3>, Value)], dt: f64) -> Value {
    let mut tracks = serde_json::Map::new();
    let keys: std::collections::BTreeSet<String> = poses.iter().flat_map(|(_, t)| t.as_object().unwrap().keys().cloned()).collect();
    for key in keys {
        let rows: Vec<Value> = poses.iter().enumerate().map(|(k, (_, t))| {
            let e = t.get(&key).cloned().unwrap_or(json!([0, 0, 0]));
            json!([k as f64 * dt, e[0], e[1], e[2]])
        }).collect();
        // The resolved poses lie on oblique signed hinge charts. Interpolate
        // their rotations as quaternions, not separate Euler components,
        // to preserve that plane between the exact authored keys.
        let rotation=key.ends_with(".rotation");
        tracks.insert(key, if rotation {json!({"interpolation":"continuous","keys":rows})} else {json!(rows)});
    }
    json!({"tracks": tracks, "length": dt * (poses.len() - 1) as f64})
}

/// Review regression: a hinge under a rotated parent, reparented without
/// keepLocal, keeps its world rest, its authoring axes and so its limit
/// poses; the baked poses reimport with the same child and tip trajectory.
#[test]
fn reparented_hinge_keeps_frames_and_bakes_the_same_limit_poses() {
    let tmp = scratch("v3-reparent-hinge");
    let src = save(&tmp, "src.json", &editable());
    let moved = tmp.join("moved.json");
    let p = preview(&src, &json!([{"op": "reparent", "joint": "crest_tip", "parent": "bend"}]), Some(&moved)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    rests_close("rest", &resolver_rest(&src), &resolver_rest(&moved), &[]);
    let frame = |p: &Path| joints_view(p).iter().find(|j| j["name"] == "crest_tip").unwrap()["authored"]["frame"].clone();
    let axes = |f: &Value| -> [V3; 3] { [0, 1, 2].map(|k| [0, 1, 2].map(|i| f[k][i].as_f64().unwrap())) };
    let (fa, fb) = (axes(&frame(&src)), axes(&frame(&moved)));
    for k in 0..3 { assert_close(&format!("authoring axis {k}"), fb[k], fa[k], 1e-9); }

    // The asymmetric limit [-15, 40] about the local x axis gives the same
    // poses before and after; requests past it clamp.
    let angles = [json!("min"), json!(0), json!(12), json!(25), json!("max"), json!(70)];
    let before = hinge_poses(&src, &["crest_tip"], &angles);
    let after = hinge_poses(&moved, &["crest_tip"], &angles);
    for (k, ((a, _), (b, _))) in before.iter().zip(&after).enumerate() {
        for bone in ["crest_tip", "crest_end"] { assert_close(&format!("{bone} pose {k}"), b[bone], a[bone], 1e-9); }
    }
    assert_close("70 clamps to max", after[5].0["crest_end"], after[4].0["crest_end"], 1e-12);
    // The tip swings on a circle about the hinge's world axis.
    let (hinge, pivot) = (fa[0], after[0].0["crest_tip"]);
    let radial = |p: V3| { let d = sub(p, pivot); (dot(d, hinge), len(sub(d, scale(hinge, dot(d, hinge))))) };
    let (h0, r0) = radial(after[0].0["crest_end"]);
    for (pos, _) in &after { let (h, r) = radial(pos["crest_end"]); assert!((h - h0).abs() < 1e-9 && (r - r0).abs() < 1e-9); }
    // min and max sit 55 degrees apart about that axis.
    let (u, v) = (sub(after[0].0["crest_end"], pivot), sub(after[4].0["crest_end"], pivot));
    let (u, v) = (sub(u, scale(hinge, dot(u, hinge))), sub(v, scale(hinge, dot(v, hinge))));
    assert!((dot(hinge, cross(u, v)).atan2(dot(u, v)).to_degrees() - 55.0).abs() < 1e-6);

    // Bake the poses into a clip on the reparented recipe, reimport, and
    // check the trajectory key by key.
    let mut r = read_json(&moved);
    r["motion"]["include"] = json!(["swim", "flap", "limits"]);
    r["motion"]["clips"]["limits"] = baked_clip(&after[..5], 0.25);
    let baked = save(&tmp, "baked.json", &r);
    let glb = build(&baked, &tmp.join("glb"));
    assert!(glb_animations(&glb).contains(&"limits".to_string()));
    // Every clip also poses the trunk, so the trajectory is read in the
    // animated frame of the hinge's new parent, bend.
    for (k, (pos, _)) in after[..5].iter().enumerate() {
        let pose = glb_world_at(&glb, Some("limits"), k as f64 * 0.25);
        let (b, axes) = pose["bend"];
        for bone in ["crest_tip", "crest_end"] {
            assert_close(&format!("reimported {bone} key {k}"), local_of(&axes, sub(pose[bone].0, b)), sub(pos[bone], pos["bend"]), GLB);
        }
    }
}

/// Phase 3 exit: mirror a limb with an asymmetric bend limit and exercise
/// both extremes. The right copy's limit is mirrored with its frame, so the
/// pair poses as mirror images, in the resolver and after reimport.
#[test]
fn mirrored_asymmetric_hinge_poses_mirror_images_at_both_extremes() {
    let tmp = scratch("v3-mirror-hinge");
    let mut r = finned(Some(DX));
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "arm", "parent": "bend", "station": "mid", "at": [0.12, 0.06, 0.12], "rotate": [10, 20, -15], "mirror": true, "radius": 0.02}),
        json!({"id": "arm_tip", "parent": "arm", "at": [0.1, 0, 0], "radius": 0.014,
            "constraint": {"type": "hinge", "axis": [0, 0.3, 1], "min": -15, "max": 40}}),
        json!({"id": "arm_end", "parent": "arm_tip", "at": [0.08, 0.01, 0.02], "radius": 0.008}),
    ]);
    r["motion"]["include"] = json!(["swim"]);
    let src = save(&tmp, "src.json", &r);
    let st = stations(DX);
    let (c, mid) = reference_frame(&st, len(sub(st[1], st[0])));
    let g = sub(resolver_rest(&src)["pelvis"], [0.0, 0.5, -0.5]);
    let poses = hinge_poses(&src, &["arm_tip_L", "arm_tip_R"], &[json!("min"), json!(0), json!("max")]);
    for (k, (pos, _)) in poses.iter().enumerate() {
        // Against the independent frame, so within the resolver tolerance.
        assert_close(&format!("arm_end pair, pose {k}"), pos["arm_end_R"], reflect(pos["arm_end_L"], add(c, g), mid[0]), RESOLVER);
    }
    // The extremes differ: the limit is asymmetric.
    let rest = poses[1].0["arm_end_L"];
    let (lo, hi) = (len(sub(poses[0].0["arm_end_L"], rest)), len(sub(poses[2].0["arm_end_L"], rest)));
    assert!(hi > 2.0 * lo, "max should swing further than min: {lo} vs {hi}");
    // Baked and reimported.
    let mut r = read_json(&src);
    r["motion"]["include"] = json!(["swim", "extremes"]);
    r["motion"]["clips"]["extremes"] = baked_clip(&poses, 0.5);
    let baked = save(&tmp, "baked.json", &r);
    let glb = build(&baked, &tmp.join("glb"));
    for (k, (pos, _)) in poses.iter().enumerate() {
        let pose = glb_world_at(&glb, Some("extremes"), k as f64 * 0.5);
        let (b, axes) = pose["bend"];
        let rel = |bone: &str| local_of(&axes, sub(pose[bone].0, b));
        for bone in ["arm_end_L", "arm_end_R"] { assert_close(&format!("reimported {bone} pose {k}"), rel(bone), sub(pos[bone], pos["bend"]), GLB); }
        // The pair stays mirrored across bend's lateral axis as it moves.
        assert_close(&format!("reimported pair pose {k}"), rel("arm_end_R"), reflect(rel("arm_end_L"), sub(add(c, g), pos["bend"]), mid[0]), GLB);
    }
}

/// The station-plus-parent convention: a station-bound joint takes both its
/// origin and its axes from the station's transported frame; its parent only
/// supplies the hierarchy. So a station move is applied once, whether the
/// parent moves with the station (fin on bend) or not (keel on pelvis).
#[test]
fn station_binding_supplies_origin_and_axes_once() {
    let tmp = scratch("v3-station");
    let with_keel = |x: Option<f64>| {
        let mut r = finned(x);
        r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id": "keel", "parent": "pelvis", "station": "mid", "at": [0.02, -0.1, 0.01]}));
        r
    };
    let mut seen = vec![];
    for x in [0.0, DX] {
        let p = save(&tmp, &format!("x{x}.json"), &with_keel(Some(x)));
        let rest = resolver_rest(&p);
        let g = sub(rest["pelvis"], [0.0, 0.5, -0.5]);
        let st = stations(x);
        let (c, mid) = reference_frame(&st, len(sub(st[1], st[0])));
        assert_close(&format!("keel at x={x}"), rest["keel"], add(add(c, in_frame(&mid, [0.02, -0.1, 0.01])), g), RESOLVER);
        // fin's parent bend already sits on mid: its offset from bend is the
        // authored one in the mid frame, not that plus the station delta.
        assert_close(&format!("fin_L from bend at x={x}"), sub(rest["fin_L"], rest["bend"]), in_frame(&mid, [0.14, -0.04, 0.0]), RESOLVER);
        seen.push((sub(rest["keel"], g), sub(rest["pelvis"], g), c));
    }
    let ((k0, p0, c0), (k1, p1, c1)) = (seen[0], seen[1]);
    // pelvis does not move with mid; keel moves with mid's centre and turn only.
    assert_close("pelvis stays", sub(p1, p0), [0.0; 3], RESOLVER);
    assert!(len(sub(sub(k1, k0), sub(c1, c0))) < 0.05, "keel moved by more than the station");
}

fn reach(recipe: &Path, spec: &Value) -> anyhow::Result<Value> {
    let p = save(recipe.parent().unwrap(), "reach.json", spec);
    cli(&["rig", "reach", recipe.to_str().unwrap(), "--spec", p.to_str().unwrap()])
}

fn finite(v: &Value) -> bool {
    match v { Value::Number(n) => n.as_f64().is_some_and(f64::is_finite), Value::Array(a) => a.iter().all(finite),
        Value::Object(o) => o.values().all(finite), _ => true }
}

/// Phase 3 item 4: two-link and bounded iterative solves report residual,
/// active limits, convergence and iterations; an unreachable target gives a
/// finite, bounded answer; existing limb bend limits hold; dependency loops
/// are refused.
#[test]
fn reach_solves_within_limits_and_bounds_unreachable_targets() {
    let tmp = scratch("v3-reach");
    let src = save(&tmp, "src.json", &editable());
    let rest = resolver_rest(&src);

    // Two-link: crest -> crest_tip (hinge [-15, 40]) -> crest_end, aimed at
    // a pose the hinge can reach.
    let posed = &hinge_poses(&src, &["crest_tip"], &[json!(22)])[0].0;
    let r = reach(&src, &json!({"from": "crest", "to": "crest_end", "target": posed["crest_end"]})).unwrap();
    let s = &r["solves"][0];
    assert_eq!((s["solver"].as_str(), s["converged"].as_bool(), s["iterations"].as_u64()), (Some("twoLink"), Some(true), Some(0)), "{s}");
    assert!(s["residual"].as_f64().unwrap() < 1e-9, "{s}");
    assert_eq!((&s["reachable"], &s["proof"], &s["withinSpan"]), (&json!(true), &json!("solved"), &json!(true)), "{s}");
    assert_eq!(s["activeLimits"], json!([]));
    let deg = s["joints"][1]["degrees"].as_f64().unwrap();
    assert!((-15.0..=40.0).contains(&deg), "{deg}");
    // A target closer than the hinge can fold ends on its max, reported.
    let near = add(rest["crest"], scale(sub(rest["crest_tip"], rest["crest"]), 0.2));
    let s = &reach(&src, &json!({"from": "crest", "to": "crest_end", "target": near})).unwrap()["solves"][0];
    assert_eq!(s["converged"], false);
    // The bound that folds the chain shortest is the one it ends on.
    let ends = hinge_poses(&src, &["crest_tip"], &[json!("min"), json!("max")]);
    let fold = |k: usize| len(sub(ends[k].0["crest_end"], ends[k].0["crest"]));
    let (bound, deg) = if fold(0) < fold(1) { ("min", -15.0) } else { ("max", 40.0) };
    assert_eq!(s["activeLimits"], json!([{"joint": "crest_tip", "limit": bound, "source": "constraint"}]), "{s}");
    assert!((s["joints"][1]["degrees"].as_f64().unwrap() - deg).abs() < 1e-9);
    // It is provably unreachable, though well inside the span: the hinge
    // cannot fold the end closer than its exact reach range allows, and the
    // free root then leaves exactly that gap as the residual.
    let range = &s["reachRange"];
    let (lo, hi) = (range["min"].as_f64().unwrap(), range["max"].as_f64().unwrap());
    let distance = s["distance"].as_f64().unwrap();
    assert_eq!((&s["reachable"], &s["proof"], &range["exact"], &s["withinSpan"]), (&json!(false), &json!("insideFold"), &json!(true), &json!(true)), "{s}");
    assert!((distance - len(sub(near, rest["crest"]))).abs() < 1e-12);
    assert!((lo - fold(0).min(fold(1))).abs() < 1e-9, "range min {lo}, folds {} {}", fold(0), fold(1));
    assert!((s["residual"].as_f64().unwrap() - (lo - distance)).abs() < 1e-9, "{s}");
    // The exact range matches the hinge swept over its limits.
    let sweep: Vec<Value> = (0..=110).map(|k| json!(-15.0 + 0.5 * k as f64)).collect();
    let ds: Vec<f64> = hinge_poses(&src, &["crest_tip"], &sweep).iter().map(|(p, _)| len(sub(p["crest_end"], p["crest"]))).collect();
    let (slo, shi) = (ds.iter().copied().fold(f64::INFINITY, f64::min), ds.iter().copied().fold(0.0, f64::max));
    assert!(lo <= slo + 1e-12 && slo - lo < 1e-4 && hi >= shi - 1e-12 && hi - shi < 1e-4, "range [{lo}, {hi}], swept [{slo}, {shi}]");
    // The iterative solver reaches the same proof.
    let s = &reach(&src, &json!({"from": "crest", "to": "crest_end", "target": near, "solver": "iterative"})).unwrap()["solves"][0];
    assert_eq!((&s["converged"], &s["reachable"], &s["proof"]), (&json!(false), &json!(false), &json!("insideFold")), "{s}");

    // Unreachable: both solvers stop with a finite pose, straight at the
    // target, with the residual the chain's shortfall.
    let far = add(rest["crest"], [3.0, 2.0, -1.0]);
    for solver in ["twoLink", "iterative"] {
        let r = reach(&src, &json!({"from": "crest", "to": "crest_end", "target": far, "solver": solver, "iterations": 40})).unwrap();
        let s = &r["solves"][0];
        assert!(finite(&r), "{solver}: non-finite output");
        assert_eq!((s["reachable"].as_bool(), s["converged"].as_bool()), (Some(false), Some(false)), "{solver}");
        assert_eq!((&s["proof"], &s["withinSpan"]), (&json!("beyondReach"), &json!(false)), "{solver}");
        assert!(s["iterations"].as_u64().unwrap() <= 40);
        let span = len(sub(rest["crest_tip"], rest["crest"])) + len(sub(rest["crest_end"], rest["crest_tip"]));
        let gap = len(sub(far, rest["crest"])) - span;
        let residual = s["residual"].as_f64().unwrap();
        assert!(residual >= gap - 1e-9 && residual <= gap + 0.01, "{solver}: residual {residual}, shortfall {gap}");
    }

    // Bounded iteration on a longer chain: a fixed joint, a swing and a hinge.
    let mut r = editable();
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "tail0", "parent": "pelvis", "at": [0, 0.02, -0.12], "constraint": {"type": "swing", "axis": [0, 0, -1], "up":[0,1,0], "cone": 35, "twist": [-10, 10]}}),
        json!({"id": "tail1", "parent": "tail0", "at": [0, 0, -0.1], "constraint": {"type": "fixed"}}),
        json!({"id": "tail2", "parent": "tail1", "at": [0, 0, -0.1], "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -30, "max": 30}}),
        json!({"id": "tail3", "parent": "tail2", "at": [0, 0, -0.08]}),
    ]);
    let tail = save(&tmp, "tail.json", &r);
    let rt = resolver_rest(&tail);
    // A pose the chain can take: tail2 at 15 degrees, then the whole tail
    // swung 15 degrees about world up from tail0 (inside the 35 degree cone).
    let bent = &hinge_poses(&tail, &["tail2"], &[json!(15)])[0].0;
    let (a, v) = (15f64.to_radians(), sub(bent["tail3"], rt["tail0"]));
    let target = add(rt["tail0"], [v[0] * a.cos() + v[2] * a.sin(), v[1], -v[0] * a.sin() + v[2] * a.cos()]);
    let r = reach(&tail, &json!({"from": "tail0", "to": "tail3", "target": target})).unwrap();
    let s = &r["solves"][0];
    assert_eq!((s["solver"].as_str(), s["converged"].as_bool()), (Some("iterative"), Some(true)), "{s}");
    assert!(s["residual"].as_f64().unwrap() <= 1e-5 && s["iterations"].as_u64().unwrap() <= 64, "{s}");
    // The fixed joint keeps tail1 -> tail2 rigid with tail0's turn.
    let p: std::collections::BTreeMap<String, V3> = r["positions"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), [0, 1, 2].map(|i| v[i].as_f64().unwrap()))).collect();
    let (d0, d1) = (norm(sub(p["tail1"], p["tail0"])), norm(sub(p["tail2"], p["tail1"])));
    assert!(len(sub(d0, d1)) < 1e-9, "the fixed joint bent");
    // The swing stays within its cone about the rest bone direction (its local -z).
    let swing = dot(d0, norm(sub(rt["tail1"], rt["tail0"]))).clamp(-1.0, 1.0).acos().to_degrees();
    assert!(swing <= 35.0 + 1e-6, "swing {swing}");
    assert!((-30.0..=30.0).contains(&s["joints"][2]["degrees"].as_f64().unwrap()));
    assert_eq!((&s["reachable"], &s["proof"]), (&json!(true), &json!("solved")), "{s}");
    // The same reachable target with one iteration stops short. Nothing
    // proves it either way (the swing root cannot point anywhere), so it is
    // inconclusive, not unreachable.
    let s = &reach(&tail, &json!({"from": "tail0", "to": "tail3", "target": target, "iterations": 1})).unwrap()["solves"][0];
    assert_eq!((&s["converged"], &s["reachable"], &s["proof"], &s["iterations"]), (&json!(false), &Value::Null, &Value::Null, &json!(1)), "{s}");
    // Past the cone, the swing limit is reported.
    let behind = add(rt["tail0"], [0.0, 0.3, 0.0]);
    let s = &reach(&tail, &json!({"from": "tail0", "to": "tail3", "target": behind}))
        .unwrap()["solves"][0];
    assert!(s["activeLimits"].as_array().unwrap().iter().any(|a| a["joint"] == "tail0" && a["limit"] == "cone"), "{s}");

    // Declared inner-bend ranges on the quadruped foreleg use its explicit sagittal axis.
    let mut q = bodies::walker("Reach");
    q["limbs"][0]["articulation"].as_object_mut().unwrap().remove("each");
    q["limbs"][0]["articulation"]["joints"]=json!([
        {"bend":[-10,30],"axis":[1,0,0]},{"bend":[-40,10],"axis":[1,0,0]}]);
    let quad = save(&tmp, "quad.json", &q);
    let qr = resolver_rest(&quad);
    let r = reach(&quad, &json!({"from": "fore_upper_L", "to": "fore_paw_L", "target": add(qr["fore_upper_L"], [0.05, 0.1, 0.0])})).unwrap();
    let s = &r["solves"][0];
    for (k, range) in [(1, [-10.0, 30.0]), (2, [-40.0, 10.0])] {
        let jt = &s["joints"][k];
        assert_eq!(jt["source"], "bendLimits");
        let got: Vec<f64> = jt["range"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert!((got[0] - range[0]).abs() < 1e-9 && (got[1] - range[1]).abs() < 1e-9, "{jt}");
        let d = jt["degrees"].as_f64().unwrap();
        assert!(d >= range[0] - 1e-9 && d <= range[1] + 1e-9, "{jt}");
    }
    assert!(!s["activeLimits"].as_array().unwrap().is_empty(), "folding the leg to the shoulder should end on a limit: {s}");
    assert!(finite(&r));

    // Dependency loops: a chain aimed at its own descendant, and two solves
    // that each move the other's target.
    let err = reach(&src, &json!({"from": "fin_L", "to": "fin_a_L", "target": "fin_b_L"})).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().code, "rig.cycle");
    let err = reach(&src, &json!({"solves": [
        {"from": "crest", "to": "crest_end", "target": "fin_a_R"},
        {"from": "fin_R", "to": "fin_a_R", "target": "crest_end"}]})).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code, "rig.cycle", "{err:#}");
    // Without the loop the dependent solve runs second and aims at the moved tip.
    let r = reach(&src, &json!({"solves": [
        {"from": "crest", "to": "crest_end", "target": "fin_a_R"},
        {"from": "fin_R", "to": "fin_a_R", "target": add(rest["fin_a_R"], [0.0, 0.03, 0.02])}]})).unwrap();
    assert_eq!(r["order"], json!([1, 0]));
    let aimed = r["solves"][0]["target"].clone();
    assert_eq!(aimed, r["solves"][1]["end"], "the crest aims at the fin tip where the fin solve left it");
    // One joint driven twice is a contradiction.
    let err = reach(&src, &json!({"solves": [
        {"from": "fin_L", "to": "fin_a_L", "target": [0.5, 0.3, 0.1]},
        {"from": "fin_mid_L", "to": "fin_b_L", "target": [0.5, 0.3, 0.0]}]})).unwrap_err();
    assert_eq!(err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().code, "rig.contradiction");
}

/// The bent swimmer with a paired grasping arm carrying a hinged
/// tip, a paired seated part with a child on it, a child on the arm, and a
/// paired prims flap: everything a phase 2 deferral left on world X.
fn local_pairs() -> Value {
    let mut r = swimmer(Some(DX));
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mount": {"bind": ["r0", "mid", 0.9], "theta": -20, "depth": 0.8},
        "segments": [[0.14, -0.05, 0.03], [0.13, -0.04, 0.05]], "radii": [0.035, 0.028, 0.02], "tip": pincer(0.09)}]);
    r["parts"].as_array_mut().unwrap().extend([
        json!({"uid": "gill", "part": "prims", "orient": "surface", "mount": {"bind": ["mid", "r1", 0.4], "theta": 0}, "mirror": true, "params": {
            "hinges": {"cover": {"pivot": [0, 0, 0.04], "axis": [1, 0, 0], "angle": 30, "role": "gill"}},
            "shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.03, 0.02, 0.05]},
                {"type": "ellipsoid", "hinge": "cover", "center": [0, 0.02, 0], "radii": [0.035, 0.01, 0.045]}]}}),
        json!({"uid": "eye", "part": "prims", "orient": "surface", "on": "gill", "offset": [0.012, 0.02, -0.01], "params": bead(true)}),
        json!({"uid": "spur", "part": "prims", "orient": "surface", "onLimb": "arm", "at": 0.5, "theta": 90, "offset": [0.01, 0.0, 0.015], "params": bead(true)}),
        json!({"uid": "flap", "part": "prims", "mount": {"bind": ["mid", "r1", 0.7], "theta": 30, "depth": 0.5}, "mirror": true,
            "params": {"cap": "flop", "chain": [[0, 0, 0], [0.08, 0, 0]], "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.08, 0, 0], "r": [0.02, 0.008]}]}}),
    ]);
    // This frame/capability geometry control only needs the trunk to
    // turn; leave the tip's named actuators untouched by stock behavior.
    r["motion"]["clips"]=json!({"swim":{"from":"rest","length":1,"loop":true,"ground":false,
        "tracks":{"bone:bend.rotation":[[0,0,0,0],[0.5,0,10,0],[1,0,0,0]]}}});
    r
}

/// Phase 2 deferral (phase 3 item 5): on a bent trunk a hinged
/// tip, a child on a paired part and their capability frames sit at the
/// local mirror, and both sides pass `rig.reflection`.
#[test]
fn hinged_tips_children_and_capability_frames_mirror_locally() {
    let tmp = scratch("v3-local");
    let src = save(&tmp, "src.json", &local_pairs());
    let recipe = gb_core::Recipe::load(&src).unwrap();
    let spine = gb_rig::layout(&recipe).unwrap().spine.clone().unwrap();
    let lateral = |bind: Value| gb_rig::layout::mount_axes(Some(&spine), &json!({"bind": bind})).unwrap().unwrap()[0];
    // Before assembly re-pivots roots into voxel centroids, so pairs are exact.
    let lay = gb_rig::layout(&recipe).unwrap();
    let at: std::collections::BTreeMap<&str, V3> = lay.bones.iter().map(|b| (b.name.as_str(), b.position)).collect();
    // Each family mirrors across the lateral axis of the station frame at
    // its own mount, which on this trunk is not world X.
    for (family, root, bind) in [("arm", "arm_0", json!(["r0", "mid", 0.9])), ("spur", "arm_0", json!(["r0", "mid", 0.9])),
        ("gill", "gill", json!(["mid", "r1", 0.4])), ("eye", "gill", json!(["mid", "r1", 0.4])), ("flap", "flap", json!(["mid", "r1", 0.7]))] {
        let n = lateral(bind);
        assert!(n[0] < 0.999, "{family}: the mount frame should be turned, lateral {n:?}");
        let (l, r) = (at[format!("{root}_L").as_str()], at[format!("{root}_R").as_str()]);
        let o = lerp3(l, r, 0.5);
        assert_close(&format!("{family}: root pair along the lateral"), norm(sub(l, r)), n, 1e-6);
        let names: Vec<&str> = at.keys().filter(|k| k.starts_with(family) && k.ends_with("_L")).copied().collect();
        assert!(!names.is_empty(), "{family}: no bones");
        // A seated child probes its host's voxelized clay on the left; the
        // right reuses that seat, so the pair is exact too.
        let tol = 1e-7;
        for name in names {
            let right = name.replace("_L", "_R");
            assert_close(&format!("{name} mirrors locally"), at[right.as_str()], reflect(at[name], o, n), tol);
        }
    }
    // Assembly validates both sides, including rig.reflection on the tip's
    // hinge frame, and the capability frames are local mirrors.
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    gb_rig::invariants::validate(&asset).unwrap();
    let rig = gb_motion::anim::AnimRig::from_asset(&asset, &recipe).unwrap();
    let limb = |s: f64| rig.limbs.iter().find(|l| l.uid == "arm" && l.side == s).unwrap();
    let (fl, fr) = (limb(1.0).tip_hinge_frame, limb(-1.0).tip_hinge_frame);
    let n = lateral(json!(["r0", "mid", 0.9]));
    for k in 0..3 {
        let (cl, cr) = ([fl.0[0][k], fl.0[1][k], fl.0[2][k]], [fr.0[0][k], fr.0[1][k], fr.0[2][k]]);
        assert_close(&format!("tip hinge frame column {k}"), cr, sub(cl, scale(n, 2.0 * dot(cl, n))), 1e-6);
    }
    assert_eq!(limb(1.0).jaws.iter().map(|j| (j.axis, j.angle)).collect::<Vec<_>>(), limb(-1.0).jaws.iter().map(|j| (j.axis, j.angle)).collect::<Vec<_>>());
    // Capability frames of parts: a seated part's frame mirrors with its
    // geometry; a prims flap turns with its mount on both sides.
    let part = |uid: &str| rig.parts.iter().find(|p| asset.bones[p.bone].name == uid).unwrap_or_else(|| panic!("no part {uid}"));
    for (uid, bind) in [("gill", json!(["mid", "r1", 0.4]))] {
        let (pl, pr) = (part(&format!("{uid}_L")).frame, part(&format!("{uid}_R")).frame);
        let n = lateral(bind);
        for k in 0..3 {
            let (cl, cr) = ([pl.0[0][k], pl.0[1][k], pl.0[2][k]], [pr.0[0][k], pr.0[1][k], pr.0[2][k]]);
            assert_close(&format!("{uid} frame column {k}"), cr, sub(cl, scale(n, 2.0 * dot(cl, n))), 1e-6);
        }
    }
    let axes = gb_rig::layout::mount_axes(Some(&spine), &json!({"bind": ["mid", "r1", 0.7]})).unwrap().unwrap();
    for s in ["flap_L", "flap_R"] {
        let f = part(s).frame;
        for k in 0..3 { assert_close(&format!("{s} capability axis {k}"), [f.0[0][k], f.0[1][k], f.0[2][k]], axes[k], 1e-9); }
    }
    // The recipe builds with its clips.
    let glb = build(&src, &tmp.join("glb"));
    assert_eq!(glb_animations(&glb), ["swim"]);
}

/// Phase 3 item 6: a skeleton-only draft with axes and limit arcs, and a
/// report of what an exported runtime reproduces.
#[test]
fn inspect_draws_limits_and_reports_the_runtime_boundary() {
    let tmp = scratch("v3-inspect");
    let mut r = finned(Some(DX));
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "arm", "parent": "bend", "station": "mid", "at": [0.12, 0.06, 0.12], "rotate": [10, 20, -15], "mirror": true, "radius": 0.02}),
        json!({"id": "arm_tip", "parent": "arm", "at": [0.1, 0, 0], "radius": 0.014,
            "constraint": {"type": "hinge", "axis": [0, 0.3, 1], "min": -15, "max": 40, "reference": 10}}),
        json!({"id": "arm_end", "parent": "arm_tip", "at": [0.08, 0.01, 0.02], "radius": 0.008,
            "constraint": {"type": "swing", "axis": [1, 0, 0], "up":[0,1,0], "cone": 30, "twist": [-5, 25]}}),
    ]);
    let src = save(&tmp, "src.json", &r);
    let recipe = gb_core::Recipe::load(&src).unwrap();
    let report = gb_tools::rig_inspect::inspect(&recipe, &tmp.join("inspect"), None, 2).unwrap();
    assert!(Path::new(report["limitSheet"].as_str().unwrap()).is_file());
    let limits = report["limits"].as_array().unwrap();
    let row = |joint: &str| limits.iter().find(|l| l["joint"] == joint).unwrap_or_else(|| panic!("no limit row {joint}"));
    // Degrees from rest: the authored range shifted by its reference.
    for side in ["L", "R"] {
        let h = row(&format!("arm_tip_{side}"));
        assert_eq!((h["kind"].as_str(), h["min"].as_f64(), h["max"].as_f64(), h["restBend"].as_f64(), h["source"].as_str()),
            (Some("hinge"), Some(-25.0), Some(30.0), Some(10.0), Some("constraint")));
    }
    // The right swing is mirrored: twist negated and swapped.
    assert_eq!(row("arm_end_L")["twist"], json!([-5.0, 25.0]));
    assert_eq!(row("arm_end_R")["twist"], json!([-25.0, 5.0]));
    // Hinge axes are local mirrors across the station's lateral axis.
    let spine = gb_rig::layout(&recipe).unwrap().spine.clone().unwrap();
    let n = gb_rig::layout::mount_axes(Some(&spine), &json!({"bind": ["mid", "mid", 0.0]})).unwrap().unwrap()[0];
    let axis = |s: &str| { let a = &row(s)["axis"]; [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()] };
    let l = axis("arm_tip_L");
    // An axial vector reflects to minus its mirror image.
    assert_close("mirrored hinge axis", axis("arm_tip_R"), scale(sub(l, scale(n, 2.0 * dot(l, n))), -1.0), 1e-9);
    // Standard playback carries positions, parents, weights and clips.
    // The exact resolved joint-motion contract is exported as metadata;
    // the authored editor declarations and frames remain in the recipe.
    let rt = &report["runtime"];
    assert!(rt["reproduces"].as_array().unwrap().iter().any(|v| v == "parent indices"));
    assert!(rt["exportMetadata"].as_array().unwrap().iter().any(|v| v == "resolved joint motion intent"));
    assert!(!rt["recipeOnly"].as_array().unwrap().iter().any(|v| v == "joint limits"));
    let kept = |joint: &str| rt["joints"].as_array().unwrap().iter().find(|j| j["joint"] == joint).map(|j| j["recipeOnly"].clone());
    assert_eq!(kept("fin_L"), Some(json!(["frame", "station"])));
    assert_eq!(kept("arm_tip_R"), Some(json!(["frame", "constraint"])));
    // A generated limb reports its bend limits, in degrees from rest.
    let mut q = bodies::walker("Quad");
    q["limbs"][0]["articulation"].as_object_mut().unwrap().remove("each");
    q["limbs"][0]["articulation"]["joints"]=json!([
        {"bend":[-10,30],"axis":[1,0,0]},{"bend":[-40,10],"axis":[1,0,0]}]);
    let quad = save(&tmp, "quad.json", &q);
    let report = gb_tools::rig_inspect::inspect(&gb_core::Recipe::load(&quad).unwrap(), &tmp.join("quad"), None, 1).unwrap();
    let rows = report["limits"].as_array().unwrap();
    let inner:Vec<_>=rows.iter().filter(|r|r["joint"].as_str().is_some_and(|n| n.starts_with("fore_lower_")||n.starts_with("fore_pastern_"))).collect();
    assert_eq!(inner.len(),4,"{rows:?}");
    assert!(inner.iter().all(|r|r["source"]=="bendLimits"&&r["kind"]=="hinge"),"{inner:?}");
    for side in ["L", "R"] {
        let h = rows.iter().find(|r| r["joint"] == format!("fore_lower_{side}")).unwrap_or_else(|| panic!("{rows:?}"));
        let (lo, hi, rest) = (h["min"].as_f64().unwrap(), h["max"].as_f64().unwrap(), h["restBend"].as_f64().unwrap());
        assert!((lo + rest + 10.0).abs() < 1e-6 && (hi + rest - 30.0).abs() < 1e-6, "{h}");
    }
    assert!(report["runtime"]["joints"].as_array().unwrap().is_empty());
}

/// Review of phase 3: a world-preserving reparent of a mirrored tree with no
/// station keeps both sides, or refuses. A mirrored tree hangs from a
/// generated bone and its right side reflects across that bone's midplane.
/// On the bent trunk `chest` and `pelvis` have different midplanes, so moving
/// the tree between them cannot keep both old rests: the edit fails
/// atomically with rig.restMoved unless `allowMove` accepts it. On the
/// straight trunk they share the plane, and both sides keep position and axes.
#[test]
fn reparent_of_a_mirrored_tree_keeps_both_sides_or_refuses() {
    let tmp = scratch("v3-reparent-mirror");
    let winged = |x: Option<f64>| {
        let mut r = finned(x);
        r["skeleton"]["joints"].as_array_mut().unwrap().extend([
            json!({"id": "hub", "parent": "chest", "at": [0, 0.05, 0], "rotate": [0, 25, 10]}),
            json!({"id": "wing", "parent": "chest", "at": [0.1, 0.06, -0.04], "rotate": [10, 20, -15], "mirror": true, "radius": 0.02}),
            json!({"id": "wing_tip", "parent": "wing", "at": [0.08, 0, 0.02], "rotate": [10, 0, 0], "radius": 0.012}),
        ]);
        r
    };
    // Relative to pelvis: assembly grounds the creature by its lowest point,
    // which an opted-in move can change.
    let view = |p: &Path| -> std::collections::BTreeMap<String, (V3, Value)> {
        let all = joints_view(p);
        let pelvis = j3(&all.iter().find(|j| j["name"] == "pelvis").unwrap()["rest"]);
        all.into_iter().filter(|j| j["name"].as_str().unwrap().starts_with("wing"))
            .map(|j| (j["name"].as_str().unwrap().to_string(), (sub(j3(&j["rest"]), pelvis), j["authored"]["frame"].clone()))).collect()
    };
    let frames_close = |a: &Value, b: &Value| (0..3).all(|k| len(sub(j3(&a[k]), j3(&b[k]))) < 1e-9);

    // Bent trunk, different planes: refused, nothing written, source untouched.
    let src = save(&tmp, "bent.json", &winged(Some(DX)));
    let digest0 = digest(&src);
    let before = view(&src);
    assert_eq!(before.len(), 4);
    let out = tmp.join("moved.json");
    let err = preview(&src, &json!([{"op": "reparent", "joint": "wing", "parent": "pelvis"}]), Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!(d.code, "rig.restMoved", "{err:#}");
    assert!(d.path.starts_with("/skeleton/joints/"), "{}", d.path);
    let moved=d.received.as_ref().unwrap().as_array().unwrap(); let names:Vec<_>=moved.iter().filter_map(|m|m["joint"].as_str()).collect(); assert!(names.contains(&"wing_R") && names.contains(&"wing_tip_R") && !names.contains(&"wing_L"),"{d:?}");
    assert!(!out.exists());
    assert_eq!(digest(&src), digest0);

    // Opting in moves only the right side, and reports it.
    let p = preview(&src, &json!([{"op": "reparent", "joint": "wing", "parent": "pelvis", "allowMove": true}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let moved: Vec<&str> = p["changes"][0]["moved"].as_array().unwrap().iter().map(|m| m["joint"].as_str().unwrap()).collect();
    assert_eq!(moved, ["wing_R", "wing_tip_R"]);
    let after = view(&out);
    for side in ["wing_L", "wing_tip_L"] {
        assert_close(&format!("{side} kept"), after[side].0, before[side].0, RESOLVER);
        assert!(frames_close(&after[side].1, &before[side].1), "{side} axes");
    }
    assert!(len(sub(after["wing_R"].0, before["wing_R"].0)) > 0.01, "the opted-in move is real");

    // Moving a joint out of its mirrored tree would drop its pair: refused.
    let err = preview(&src, &json!([{"op": "reparent", "joint": "wing_tip", "parent": "hub"}]), None).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!(d.code, "rig.restMoved", "{err:#}");

    // Straight trunk, same plane: both sides keep their position and axes.
    let straight = save(&tmp, "straight.json", &winged(None));
    let before = view(&straight);
    let same = tmp.join("same.json");
    let p = preview(&straight, &json!([{"op": "reparent", "joint": "wing", "parent": "pelvis"}]), Some(&same)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert!(p["changes"][0].get("moved").is_none());
    let kept = view(&same);
    for (name, (at, frame)) in &before {
        assert_close(&format!("{name} kept"), kept[name].0, *at, RESOLVER);
        assert!(frames_close(&kept[name].1, frame), "{name} axes");
    }
    let wing = read_json(&same)["skeleton"]["joints"].as_array().unwrap().iter().find(|x| x["id"] == "wing").unwrap().clone();
    assert_eq!(wing["parent"], "pelvis");
}

fn j3(v: &Value) -> V3 { [v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap()] }

/// Review of phase 3: deformation declarations are live references. A joint
/// named only by `/expectations/deformations/*/bone` cannot be removed
/// without an explicit remap; with one, the declaration follows and the
/// recipe can export without the unselected clip.
#[test]
fn removing_a_joint_named_by_a_deformation_needs_a_remap() {
    let tmp = scratch("v3-deformation-remap");
    let mut r = editable();
    let src0 = save(&tmp, "probe.json", &r);
    let rest = resolver_rest(&src0);
    r["expectations"] = json!({"deformations": [{"clip": "flap", "bone": "crest_tip",
        "region": {"center": rest["crest_tip"], "radius": 0.02}, "kind": "fold", "limit": 0.01}]});
    let src = save(&tmp, "src.json", &r);
    let digest0 = digest(&src);
    let out = tmp.join("next.json");

    // Without a remap: not applicable, the orphan named at its pointer.
    let remove = json!([{"op": "removeJoint", "joint": "crest_tip"}]);
    let p = preview(&src, &remove, None).unwrap();
    assert_eq!(p["applicable"], false);
    assert_eq!(p["changes"][0]["reach"]["deformations"], json!(["/expectations/deformations/0/bone"]));
    let d: Vec<(&str, &str)> = p["diagnostics"].as_array().unwrap().iter().map(|d| (d["code"].as_str().unwrap(), d["path"].as_str().unwrap())).collect();
    assert_eq!(d, [("rig.orphanBinding", "/expectations/deformations/0/bone")]);
    let err = preview(&src, &remove, Some(&out)).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("rig.inapplicableEdit","--out"));assert!(d.received.is_some());
    assert!(!out.exists());
    assert_eq!(digest(&src), digest0);

    // With a remap the declaration follows to crest; omitting its clip leaves the measurement untested.
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "crest_tip", "remap": {"crest_tip": "crest"}}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["changes"][0]["remapped"], json!(["/expectations/deformations/0/bone"]));
    assert_eq!(read_json(&out)["expectations"]["deformations"][0]["bone"], "crest");
    let built=cli(&["build",out.to_str().unwrap(),"--out",tmp.join("build").to_str().unwrap(),"--voxel","0.016","--lods","3000","--no-anim"])
        .unwrap_or_else(|e|panic!("remapped recipe: {e:#}"));
    common::assert_published_integrity(&built);
    let report=read_json(Path::new(built["report"].as_str().unwrap()));
    let rule=&report["authoredContracts"]["deformations"]["rules"][0];
    assert_eq!((rule["bone"].as_str(),rule["clip"].as_str(),rule["kind"].as_str()),(Some("crest"),Some("flap"),Some("fold")));
    assert_eq!(rule["limit"],0.01);
    assert_eq!(rule["status"],"not tested","{rule}");
    assert!(rule["pass"].is_null() && rule["samples"].is_null(),"omitted clip is not a measured deformation: {rule}");
    assert!(report["authoredContracts"]["violations"].as_array().unwrap().is_empty(),"{report}");
}

/// Review of phase 3: an explicit remap is applied before the candidate is
/// laid out again. A part that follows a removed intermediate joint lays out
/// once the remap names a surviving one, and the written recipe builds;
/// without the remap nothing is written.
#[test]
fn removing_a_joint_a_part_follows_applies_the_remap_first() {
    let tmp = scratch("v3-part-remap");
    let mut r = editable();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "web", "part": "prims",
        "params": {"joints": ["fin_L", "fin_mid_L", "fin_a_L"], "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.2, -0.07, 0.05], "r": [0.02, 0.01]}]}}));
    let src = save(&tmp, "src.json", &r);
    build(&src, &tmp.join("src"));
    let digest0 = digest(&src);
    let out = tmp.join("next.json");

    // Without a remap the part names a joint that is gone: refused at its
    // pointer, nothing written.
    let remove = json!([{"op": "removeJoint", "joint": "fin_mid"}]);
    let err = preview(&src, &remove, Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("rig.unknownParent", "/parts/1/params/joints/1"), "{err:#}");
    assert!(!out.exists());
    assert_eq!(digest(&src), digest0);

    // With a remap onto a distinct surviving joint the part follows fin_b_L,
    // both sides keep their rest, and the written recipe builds.
    let p = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_b_L"}}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(p["changes"][0]["remapped"], json!(["/parts/1/params/joints/1"]));
    assert!(p["changes"][0].get("moved").is_none(), "{}", p["changes"][0]);
    let written = read_json(&out);
    assert_eq!(written["parts"][1]["params"]["joints"], json!(["fin_L", "fin_b_L", "fin_a_L"]));
    assert!(!written["skeleton"]["joints"].to_string().contains("fin_mid"));
    let glb = build(&out, &tmp.join("next"));
    let binds = glb_bind_positions(&glb);
    for k in ["fin_L", "fin_b_L", "fin_a_L", "fin_b_R"] { assert!(binds.contains_key(k), "{k} not in the build"); }
    assert!(!binds.contains_key("fin_mid_L"));
}
