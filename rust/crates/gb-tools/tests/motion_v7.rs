//! Phase 7 exit tests: capability routing, support-group gaits, typed ops,
//! the motion audit of serialized GLBs, weight repair on every LOD, and
//! independent Three.js playback.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Six legs whose joints have limits, with two authored tripod strides.
fn hexapod() -> Value {
    let mut v = bodies::six_legs("Hexapod");
    for limb in v["limbs"].as_array_mut().unwrap().iter_mut().filter(|l| l["uid"] != "tail") {
        // Each of these deliberately bent procedural spans has a known
        // positive bend plane in its authored mount frame. Give the signed
        // axis explicitly rather than treating an unsigned angle as free.
        let spans: Vec<gb_core::math::V3> = serde_json::from_value(limb["segments"].clone()).unwrap();
        limb["articulation"]["joints"] = json!(spans.windows(2).map(|w| {
            let n = gb_core::math::cross(w[0], w[1]);
            assert!(gb_core::math::len(n) > 1e-8, "fixture spans must define a bend plane");
            json!({"axis": gb_core::math::norm(n), "bend": [0, 150]})
        }).collect::<Vec<_>>());
    }
    v["motion"] = json!({"fps": 30, "include": ["idle", "walk", "trot", "stride_short", "stride_long"],
        "clips": {"idle":{"from":"rest","ground":false,"length":1,"loop":true,"tracks":{}},
            "walk":{"supportSchedule":{"groups":[["fore_L"],["fore_R"],["hind_L"],["hind_R"],["middle_L"],["middle_R"]],"touchdownPhases":[0.88,0.38,0.,0.5,0.44,0.94],"duty":0.55,"frequencyHz":1.8045850605077502,"stride":1.4816235824390749/1.8045850605077502},"style":{"wholeBody":false}},
            "trot":{"supportSchedule":{"groups":tripod(),"touchdownPhases":[0,0.5],"duty":0.54,"frequencyHz":2.6166483377362377,"stride":2.1881385314725224/2.6166483377362377}},
            "stride_short": gait(0.3), "stride_long": gait(0.55)}});
    v
}

fn plan(recipe: &Path) -> Value {
    cli(&["motion", "plan", recipe.to_str().unwrap()]).unwrap()
}

fn clip<'a>(plan: &'a Value, name: &str) -> &'a Value {
    plan["clips"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no clip {name}"))
}

/// A game build: three LODs, small texture.
fn game(recipe: &Path, out: &Path, root_motion: bool) -> PathBuf {
    let mut args = vec!["build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", "6000,3000,1200", "--texture", "128"];
    if root_motion {
        args.push("--root-motion");
    }
    let r = cli(&args).unwrap_or_else(|e| panic!("build {}: {e:#}", recipe.display()));
    assert_eq!(r["validation"]["errors"], 0, "{r}");
    PathBuf::from(r["glb"].as_str().unwrap())
}

fn audit(glb: &Path, recipe: &Path) -> Value {
    cli(&["motion", "audit", glb.to_str().unwrap(), "--recipe", recipe.to_str().unwrap()]).unwrap()
}

fn findings<'a>(report: &'a Value, clip: &str) -> Vec<&'a Value> {
    report["findings"].as_array().unwrap().iter().filter(|f| f["clip"] == clip).collect()
}

fn tripod()->Value {json!([["hind_L","middle_R","fore_L"],["hind_R","middle_L","fore_R"]])}
fn wave()->Value {json!([["hind_L"],["middle_L"],["fore_L"],["hind_R"],["middle_R"],["fore_R"]])}
fn gait(stride: f64) -> Value {
    json!({"supportSchedule": {"groups":tripod(), "touchdownPhases":[0,0.5], "duty": 0.6, "frequencyHz": 1.2, "stride": stride}})
}

#[test]
fn plan_discovery_and_bake_share_one_route() {
    let tmp = scratch("v7-route");
    let r = tmp.join("hexapod.json");
    write_json(&r, &hexapod());
    let p = plan(&r);
    // Discovery: pairs tail to head, an alternating tripod, legacy roles noted.
    let cap = &p["capability"];
    assert_eq!(cap["pairs"], json!([["hind_L", "hind_R"], ["middle_L", "middle_R"], ["fore_L", "fore_R"]]));
    assert!(cap.get("supportGroups").is_none());
    assert!(cap.get("legacy").is_none());
    let fore = cap["chains"].as_array().unwrap().iter().find(|c| c["key"] == "fore_L").unwrap();
    assert_eq!(fore["effector"], "fore_paw_L");
    assert_eq!(fore["contacts"], json!(["heel", "sole", "toe"]));
    assert_eq!(fore["bends"][0]["limits"], json!([0.0, 150.0]));
    // Plan: trot on support groups, not the quadruped engine.
    let trot = clip(&p, "trot");
    assert_eq!((trot["engine"].as_str(), trot["reason"].as_str()), (Some("animator"), Some("support groups")));
    assert_eq!(trot["supportSchedule"]["groups"], tripod());
    assert!(!trot["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "motion.generatedGait"));
    assert!(trot["schedule"]["minimumSupportCount"].as_u64().unwrap() >= 3, "{}", trot["schedule"]);
    // The list of clips reads the same route.
    let list = cli(&["motion", "list", r.to_str().unwrap()]).unwrap();
    assert!(list["available"].as_array().unwrap().contains(&json!("trot")), "{list}");
    // Bake: the clip's dispatch report is the plan's decision.
    let glb = game(&r, &tmp.join("b"), false);
    let report = read_json(&glb.with_extension("report.json"));
    let baked = report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "trot").unwrap();
    assert_eq!(baked["engine"], "animator");
    assert_eq!(baked["dispatch"]["reason"], "support groups");
    for k in ["pattern", "groups", "duty", "frequencyHz"] {
        let (a, b) = (&baked["dispatch"]["supportSchedule"][k], &trot["supportSchedule"][k]);
        assert!(a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| (x - y).abs() < 1e-9), "{k}: {a} vs {b}");
    }
    // Four and six legs use generic support groups, never a role fallback.
    for (name,mut v) in [("four",bodies::walker("Four")),("six",bodies::six_legs("Six"))]{
        v["motion"]["include"]=json!(["trot"]);
        let file=tmp.join(format!("{name}.json"));
        write_json(&file,&v);
        let p=plan(&file);
        assert_eq!(clip(&p,"trot")["reason"],"support groups");
        assert!(p["capability"].get("legacy").is_none());
        let list=cli(&["motion","list",file.to_str().unwrap()]).unwrap();
        for old in ["gallop","sniff"]{
            assert!(!list["available"].as_array().unwrap().contains(&json!(old)),"{name} {old}: {list}");
            let err=cli(&["motion","plan",file.to_str().unwrap(),"--clips",old]).unwrap_err().to_string();
            assert!(err.contains("motion.unavailable"),"{err}");
        }
    }
}

/// A six-leg bound/gallop is now an explicit support schedule, not an
/// automatic first-pair role copy. The middle pair deliberately lands
/// together while the two front feet have different touchdown phases.
#[test]
fn explicit_six_leg_gallop_has_distinct_authored_support_timing(){
    use gb_core::math::{len,sub,V3};
    let tmp=scratch("v7-six-gallop");
    let file=tmp.join("six.json");
    let mut v=hexapod();
    v["motion"]["include"]=json!(["gallop"]);
    v["motion"]["clips"]["gallop"]=json!({"supportSchedule":{
        "groups":[["fore_L"],["fore_R"],["middle_L","middle_R"],["hind_L","hind_R"]],
        "touchdownPhases":[0.0,0.1,0.5,0.7],"aerial":true,"duty":0.28,"period":0.8,"stride":0.55
    }});
    write_json(&file,&v);
    let p=plan(&file);
    let c=clip(&p,"gallop");
    assert_eq!(c["reason"],"support groups");
    for (got,want) in c["supportSchedule"]["touchdownPhases"].as_array().unwrap().iter().zip([0.,0.1,0.5,0.7]){
        assert!((got.as_f64().unwrap()-want).abs()<1e-12,"{c}");
    }
    assert!(!c["supportSchedule"]["aerialIntervals"].as_array().unwrap().is_empty());
    let glb=game(&file,&tmp.join("b"),false);
    assert_eq!(glb_animations(&glb),["gallop"]);
    let whole=c["duration"].as_f64().unwrap();
    let poses:Vec<_>=(0..=24).map(|k|glb_world_at(&glb,Some("gallop"),whole*k as f64/24.)).collect();
    let path=|leg:&str,side:&str|->Vec<V3>{
        poses.iter().map(|p|sub(p[&format!("{leg}_paw_{side}")].0,p[&format!("{leg}_upper_{side}")].0)).collect()
    };
    for leg in ["fore","middle","hind"]{
        for side in ["L","R"]{
            let p=path(leg,side);
            assert!(p.iter().flatten().all(|x|x.is_finite()));
            let swept=|k:usize|p.iter().map(|q|q[k]).fold(f64::MIN,f64::max)-p.iter().map(|q|q[k]).fold(f64::MAX,f64::min);
            // The old canned-gallop sweep threshold was unrelated to this
            // authored period/duty and actual metre scale. Verify that the
            // local limb moves and closes; verify the requested travel and
            // schedule separately on the actual exported channels below.
            assert!(swept(2)>1e-4&&swept(1)>1e-4,"{leg}_{side}: no sampled motion");
            println!("{leg}_{side} local sampled span: {:.6}m fore-aft, {:.6}m vertical",swept(2),swept(1));
            assert!(len(sub(p[0],p[24]))<1e-3,"{leg}_{side} loop seam");
        }
    }
    // Use actual named exported events, not inferred role symmetry.
    let info=glb_json(&glb);
    let events=info["animations"][0]["extras"]["globberator"]["events"].as_array().unwrap();
    let down=|foot:&str|events.iter().find(|e|e["foot"]==foot&&e["type"]=="footdown")
        .and_then(|e|e["phase"].as_f64()).unwrap();
    let phase_gap=|a:f64,b:f64|{let d=(a-b).abs();d.min(1.-d)};
    assert!(phase_gap(down("middle_L"),down("middle_R"))<0.03);
    assert!(phase_gap(down("fore_L"),down("fore_R"))>0.05);
    for (foot,expected) in [("fore_L",0.),("fore_R",0.1),("middle_L",0.5),("middle_R",0.5),("hind_L",0.7),("hind_R",0.7)] {
        assert!(phase_gap(down(foot),expected)<0.016,"{foot}: {}",down(foot));
    }
    let report=read_json(&glb.with_extension("report.json"));
    let baked=&report["clips"][0];
    let misses=baked["proceduralIk"]["peakSolverAttemptEndpointMissRecipeUnits"].as_object().unwrap();
    assert_eq!(misses.len(),6);
    assert!(misses.values().all(|v|v.as_f64().unwrap()<1e-5),"{misses:?}");
    assert!(baked["wholeBodyCorrection"]["maxPlantedError"].as_f64().unwrap()<1e-5,"{baked}");
    // The reusable scheduler can request aerial windows, but a locomotion
    // draft with insufficient supports is not a verified flight or landing.
    assert_eq!(baked["dispatch"]["schedule"]["feasible"],false);
    assert!(baked["dispatch"]["diagnostics"].as_array().unwrap().iter().any(|d|d["code"]=="motion.aerialScheduleOnly"));
    println!("aerial schedule: actual endpoint misses {misses:?}, collision residual {}",baked["wholeBodyCorrection"]["maxSweptPenetration"]);
    let traveling=game(&file,&tmp.join("travel"),true);
    let actual=audit(&traveling,&file);
    let a=actual["clips"].as_array().unwrap().iter().find(|c|c["clip"]=="gallop").unwrap();
    assert!((a["stride"]["measuredRecipeUnits"].as_f64().unwrap()-0.55).abs()<0.005,"{a}");
    assert!((a["frequencyHz"].as_f64().unwrap()-1.25).abs()<0.01,"{a}");
}

#[test]
fn six_legs_trot_in_tripods_and_walk_in_a_wave() {
    let tmp = scratch("v7-six");
    let r = tmp.join("hexapod.json");
    write_json(&r, &hexapod());
    let glb = game(&r, &tmp.join("b"), false);
    let meta = glb_json(&glb);
    let anim = meta["animations"].as_array().unwrap().iter().find(|a| a["name"] == "trot").unwrap();
    let events = anim["extras"]["globberator"]["events"].as_array().unwrap();
    // Each tripod lands together; the two tripods land half a cycle apart.
    let down = |foot: &str| events.iter().find(|e| e["foot"] == foot && e["type"] == "footdown").unwrap()["phase"].as_f64().unwrap();
    let a: Vec<f64> = ["hind_L", "middle_R", "fore_L"].iter().map(|f| down(f)).collect();
    let b: Vec<f64> = ["hind_R", "middle_L", "fore_R"].iter().map(|f| down(f)).collect();
    for g in [&a, &b] {
        assert!(g.iter().all(|x| (x - g[0]).abs() < 0.03), "a tripod lands together: {g:?}");
    }
    let gap = (b[0] - a[0]).rem_euclid(1.);
    assert!((gap - 0.5).abs() < 0.04, "tripods half a cycle apart: {a:?} {b:?}");
    // The second authored clock is a staggered wave, not a tripod.
    let walk = meta["animations"].as_array().unwrap().iter().find(|a| a["name"] == "walk").unwrap();
    let wd = |foot: &str| walk["extras"]["globberator"]["events"].as_array().unwrap().iter()
        .find(|e| e["foot"] == foot && e["type"] == "footdown").unwrap()["phase"].as_f64().unwrap();
    assert!((wd("hind_L") - wd("fore_L")).abs() > 0.05);
    // And the trot audits clean (planted contacts, hinges, crossings).
    let report = audit(&glb, &r);
    assert!(findings(&report, "trot").is_empty(), "{}", report["findings"]);
}

#[test]
fn two_measured_strides_on_one_rig() {
    let tmp = scratch("v7-strides");
    let r = tmp.join("hexapod.json");
    write_json(&r, &hexapod());
    let p = plan(&r);
    for (name, stride) in [("stride_short", 0.3), ("stride_long", 0.55)] {
        let c = clip(&p, name);
        assert_eq!(c["controls"]["walkSpeed"]["clamped"], false, "{name}: {}", c["controls"]);
        assert!((c["schedule"]["speed"].as_f64().unwrap() - stride * 1.2).abs() < 1e-9);
        assert_eq!(c["supportSchedule"]["stride"], stride);
    }
    let rm = audit(&game(&r, &tmp.join("rm"), true), &r);
    let ip = audit(&game(&r, &tmp.join("ip"), false), &r);
    assert!(rm["clean"] == true && ip["clean"] == true, "{} {}", rm["findings"], ip["findings"]);
    let stride = |a: &Value, name: &str| {
        let c = a["clips"].as_array().unwrap().iter().find(|c| c["clip"] == name).unwrap();
        (c["stride"]["measuredRecipeUnits"].as_f64().unwrap(), c["frequencyHz"].as_f64().unwrap())
    };
    for (name, want) in [("stride_short", 0.3), ("stride_long", 0.55)] {
        let (root, hz) = stride(&rm, name);
        assert!((root - want).abs() < 0.01 * want, "{name}: root travel {root} per cycle, want {want}");
        assert!((hz - 1.2).abs() < 0.01, "{name}: {hz} Hz");
        // In place, from the speed planted contacts move back at.
        let (contact, _) = stride(&ip, name);
        assert!((contact - want).abs() < 0.05 * want, "{name}: contact stride {contact}, want {want}");
    }
}

#[test]
fn typed_ops_validate_units_order_contacts_and_conflicts() {
    let tmp = scratch("v7-ops");
    let mut base = hexapod();
    base["motion"]["include"] = json!(["sway"]);
    let r = tmp.join("ops.json");
    let with = |ops: Value, extra: Value| {
        let mut v = base.clone();
        let mut c = json!({"length": 1.2, "loop": true, "ops": ops});
        for (k, x) in extra.as_object().into_iter().flatten() { c[k] = x.clone(); }
        v["motion"]["clips"]["sway"] = c;
        write_json(&r, &v);
        cli(&["motion", "plan", r.to_str().unwrap()])
    };
    // A composed clip: wave, contact swing with balance, follow, grip, twist, reach, track.
    let ok = with(json!([
        {"id": "undulate", "op": "wave", "chain": "spine", "axis": "yaw", "amp": 5, "cycles": 1},
        {"id": "lift", "op": "swing", "limb": "middle_L", "start": 0.1, "end": 0.5, "lift": 0.5},
        {"id": "lean", "op": "balance", "swings": ["lift"], "amount": 4, "blend": "add"},
        {"id": "tail", "op": "follow", "chain": "tail", "source": "undulate", "delay": 0.06},
        {"id": "curl", "op": "grip", "limb": "fore_R", "amount": 0.5, "start": 0.6, "end": 1.1, "ramp": 0.1},
        {"id": "twist", "op": "twist", "chain": "tail", "angle": 20, "distribution": "tip", "blend": "add"},
        {"id": "reach", "op": "reach", "limb": "fore_L", "target": [0.2, 0.35, 0.55], "start": 0.6, "end": 1.0, "ramp": 0.1},
        {"id": "look", "op": "track", "bone": "head", "target": [0.5, 1.0, 1.5], "after": "lift", "start": 0.5, "blend": "add"}
    ]), json!({})).unwrap();
    let c = clip(&ok, "sway");
    assert_eq!(c["reason"], "authored tracks");
    assert_eq!(c["ops"]["units"]["time"], "s");
    let order: Vec<&str> = c["ops"]["order"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let at = |id: &str| order.iter().position(|x| *x == id).unwrap();
    assert!(at("lift") < at("lean") && at("undulate") < at("tail") && at("lift") < at("look"));
    assert_eq!(c["ops"]["events"], json!([
        {"time": 0.1, "type": "footup", "foot": "middle_L", "source": "lift", "phase": 0.1 / 1.2},
        {"time": 0.5, "type": "footdown", "foot": "middle_L", "source": "lift", "phase": 0.5 / 1.2}]));
    // Ambiguous writes name the chain, bone, ops and interval.
    let e = with(json!([
        {"id": "a", "op": "compress", "limb": "middle_L", "amount": 0.5, "start": 0.2, "end": 0.6},
        {"id": "b", "op": "oscillate", "chain": "middle_L", "axis": "bend", "amp": 10, "start": 0.4, "end": 0.9}
    ]), json!({})).unwrap_err().to_string();
    assert!(e.contains("motion.conflict") && e.contains("chain middle_L") && e.contains("middle_lower_L") && e.contains("0.4–0.6 s"), "{e}");
    // add or a higher-priority override resolves it; equal overrides do not.
    for resolve in [json!({"blend": "add"}), json!({"blend": "override", "priority": 1})] {
        let mut b = json!({"id": "b", "op": "oscillate", "chain": "middle_L", "axis": "bend", "amp": 10, "start": 0.4, "end": 0.9});
        for (k, x) in resolve.as_object().unwrap() { b[k] = x.clone(); }
        with(json!([{"id": "a", "op": "compress", "limb": "middle_L", "amount": 0.5, "start": 0.2, "end": 0.6}, b]), json!({})).unwrap();
    }
    // A hand-authored bone track counts as a write too.
    let e = with(json!([{"id": "a", "op": "compress", "limb": "middle_L", "start": 0.2, "end": 0.6}]),
        json!({"tracks": {"bone:middle_lower_L.rotation": [[0.0, 0, 0, 0], [1.0, 10, 0, 0]]}})).unwrap_err().to_string();
    assert!(e.contains("tracks.bone:middle_lower_L.rotation") && e.contains("0.2–0.6 s"), "{e}");
    // Dependency order, cycles, contact alternation, units and fields.
    for (ops, msg) in [
        (json!([{"id": "a", "op": "grip", "limb": "fore_R", "start": 0.0, "end": 0.5},
                {"id": "b", "op": "grip", "limb": "fore_L", "start": 0.3, "end": 0.6, "after": "a"}]), "before \"a\" ends"),
        (json!([{"id": "a", "op": "follow", "chain": "tail", "source": "b"},
                {"id": "b", "op": "follow", "chain": "spine", "source": "a"}]), "dependency cycle"),
        (json!([{"id": "p1", "op": "plant", "limb": "fore_L", "at": 0.2}, {"id": "p2", "op": "plant", "limb": "fore_L", "at": 0.4}]), "two footdown events in a row"),
        (json!([{"op": "oscillate", "chain": "tail", "period": 0.5, "cycles": 2}]), "give cycles or period"),
        (json!([{"op": "grip", "limb": "fore_R", "end": 2.0}]), "after the clip length"),
        (json!([{"op": "grip", "limb": "fore_R", "speed": 2}]), "unknown field for grip"),
        (json!([{"op": "balance", "swings": ["x"]}]), "no op \"x\""),
    ] {
        let e = with(ops, json!({})).unwrap_err().to_string();
        assert!(e.contains(msg), "{msg}: {e}");
    }
    // On a base cycle, ops are timed in cycle phase.
    let mut v = base.clone();
    v["motion"]["clips"]["sway"] = json!({"supportSchedule": gait(0.3)["supportSchedule"], "ops": [{"op": "wave", "chain": "tail", "axis": "yaw", "amp": 8, "cycles": 2}]});
    write_json(&r, &v);
    let c = plan(&r);
    assert_eq!(clip(&c, "sway")["ops"]["units"]["time"], "phase");
}

/// The curved swimmer from phase 4 with an axial wave and folding fin tips.
fn swimmer() -> Value {
    let mut r = slice_swimmer();
    r["motion"] = json!({"include": ["cruise"], "clips": {"cruise": {"from":"rest","ground":false,"length":1,"loop":true,"tracks":{"bone:pelvis.translation":[[0,0,0,0],[0.25,0.04,0,0],[0.75,-0.04,0,0],[1,0,0,0]]},"ops": [
        {"id": "wave", "op": "wave", "chain": "spine", "axis": "yaw", "amp": 6, "cycles": 1, "wavelength": 1.2, "growth": 2, "blend": "add"},
        {"id": "fold_a_L", "op": "oscillate", "chain": "bone:fin_a_L", "axis": [0, -1, 0], "amp": 11, "bias": -11, "cycles": 1},
        {"id": "fold_b_L", "op": "oscillate", "chain": "bone:fin_b_L", "axis": [0, 1, 0], "amp": 11, "bias": -11, "cycles": 1},
        {"id": "fold_a_R", "op": "oscillate", "chain": "bone:fin_a_R", "axis": [0, 1, 0], "amp": 11, "bias": -11, "cycles": 1},
        {"id": "fold_b_R", "op": "oscillate", "chain": "bone:fin_b_R", "axis": [0, -1, 0], "amp": 11, "bias": -11, "cycles": 1}
    ]}}});
    // The original skeleton root carries the deliberately lateral axial
    // wave around the interior trunk hub. Permit that base displacement,
    // not translation of any child span.
    r["rig"]["constraints"]["pelvis"]["translation"]=json!([[-0.35,0.35],[-0.12,0.12],[-0.35,0.35]]);
    // Typed fold axes are expressed in actual rest-world coordinates;
    // rotate the signed intended hinge direction with the mounted socket
    // instead of using a nominal world-Y turn off the declared plane.
    let recipe=gb_core::Recipe::from_value(r.clone()).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&asset,&recipe).unwrap();
    for op in r["motion"]["clips"]["cruise"]["ops"].as_array_mut().unwrap().iter_mut().skip(1){
        let name=op["chain"].as_str().unwrap().strip_prefix("bone:").unwrap();
        let old=gb_core::json::v3(&op["axis"]).unwrap();
        let gb_rig::joint_limits::Limit::Hinge{axis,..}=table.rows[asset.bone_index[name]].intent.effective_rotation()else{panic!("expected declared hinge {name}")};
        let sign=if gb_core::math::dot(axis,old)<0.{-1.}else{1.};
        op["axis"]=json!(gb_core::math::scale(axis,sign));
    }
    r
}

#[test]
fn curved_swimmer_axial_wave_and_folding_fin_tips() {
    let tmp = scratch("v7-swim");
    let r = tmp.join("swimmer.json");
    write_json(&r, &swimmer());
    let p = plan(&r);
    let c = clip(&p, "cruise");
    assert_eq!(c["reason"], "authored tracks");
    assert_eq!(c["ops"]["units"]["time"], "s");
    assert!(c["ops"]["conflicts"].as_array().unwrap().is_empty());
    let glb = game(&r, &tmp.join("b"), false);
    let d = glb_clip_times(&glb, "cruise");
    let (t0, t1) = (d[0], *d.last().unwrap());
    let dist = |t: f64, side: &str| {
        let w = glb_world_at(&glb, Some("cruise"), t);
        let (a, b) = (w[&format!("fin_a_tip_{side}")].0, w[&format!("fin_b_tip_{side}")].0);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let rest = glb_world_at(&glb, None, 0.);
    let open = ((rest["fin_a_tip_L"].0[0] - rest["fin_b_tip_L"].0[0]).powi(2) + (rest["fin_a_tip_L"].0[2] - rest["fin_b_tip_L"].0[2]).powi(2)).sqrt();
    // Over one cycle each fin pair closes well inside its rest spread and reopens to it.
    for side in ["L", "R"] {
        let gaps: Vec<f64> = (0..16).map(|i| dist(t0 + i as f64 / 16. * (t1 - t0), side)).collect();
        let folded = gaps.iter().cloned().fold(f64::MAX, f64::min);
        let spread = gaps.iter().cloned().fold(f64::MIN, f64::max);
        assert!(folded < 0.8 * open && spread > 0.95 * open, "{side}: folded {folded}, spread {spread}, rest {open}");
    }
    // The axial wave reaches every spine bone.
    let sway = |bone: &str| -> Vec<f64> { d.iter().map(|&t| glb_world_at(&glb, Some("cruise"), t)[bone].0[0]).collect() };
    let names: Vec<String> = glb_world_at(&glb, None, 0.).keys().cloned().collect();
    let spine: Vec<&String> = names.iter().filter(|n| ["pelvis", "bend", "chest", "head"].contains(&n.as_str())).collect();
    assert!(spine.len() >= 2, "{names:?}");
    let swing = |v: &[f64]| v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
    for b in &spine {
        assert!(swing(&sway(b)) > 1e-3, "{b} sways");
    }
    // The loop closes and the clip audits clean.
    let first = glb_world_at(&glb, Some("cruise"), t0);
    let last = glb_world_at(&glb, Some("cruise"), t1);
    for (k, v) in &first {
        let w = last[k].0;
        assert!((v.0[0] - w[0]).abs() + (v.0[1] - w[1]).abs() + (v.0[2] - w[2]).abs() < 1e-4, "{k} loop seam");
    }
    let report = audit(&glb, &r);
    assert!(report["clean"] == true, "{}", report["findings"]);
}

/// A socket-mounted inactive claw carrier must inherit the current fin
/// pose without consuming any local range. The explicitly articulated
/// finger can still move independently on its real mounted hinge axis.
#[test]
fn socket_carrier_stays_local_zero_while_declared_finger_can_turn(){
    use gb_core::math::*;
    let mut r=swimmer();
    let recipe=gb_core::Recipe::from_value(r.clone()).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&asset,&recipe).unwrap();
    let carrier=asset.bone_index["claw_L"];
    let host=asset.bones[carrier].parent.unwrap();
    let (finger,hinge)=table.rows.iter().find_map(|row|row.part_hinges.iter()
        .find(|h|h.owner=="claw_L"&&h.role=="grip").map(|h|(&row.name,h))).expect("actual grip hinge");
    let finger=finger.clone();
    intent(&mut r,&finger,json!({"type":"hinge","axis":hinge.axis_rest_world,"min":-20,"max":20}));
    r["motion"]["include"]=json!(["cruise","pinch"]);
    r["motion"]["clips"]["pinch"]=json!({"from":"rest","ground":false,"length":1,
        "ops":[{"id":"pinch","op":"wave","chain":format!("bone:{finger}"),"axis":hinge.axis_rest_world,"amp":15,"cycles":1}]});
    let tmp=scratch("v7-current-socket-parent");
    let file=tmp.join("r.json");write_json(&file,&r);
    let path=game(&file,&tmp.join("b"),false);
    let glb=gb_render::scene::GlbAsset::load(&std::fs::read(path).unwrap()).unwrap();
    let rest=glb.joint_transforms(None,0.).unwrap();
    let rest_delta=sub(rest[carrier].position,rest[host].position);
    let local_rest=rest[host].basis.map(|b|dot(norm(b),rest_delta));
    for clip in ["cruise","pinch"]{
        let dur=glb.animation_duration(clip).unwrap();
        for k in 0..=24{
            let js=glb.joint_transforms(Some(clip),dur*k as f64/24.).unwrap();
            let delta=sub(js[carrier].position,js[host].position);
            let local=js[host].basis.map(|b|dot(norm(b),delta));
            assert!(len(sub(local,local_rest))<1e-5,"{clip}: carrier translation {local:?}");
            for a in 0..3{
                assert!(len(sub(norm(js[carrier].basis[a]),norm(js[host].basis[a])))<1e-5,
                    "{clip}: carrier rotated against host");
            }
        }
    }
    let js=glb.joint_transforms(Some("pinch"),0.25).unwrap();
    let f=js.iter().find(|j|j.name==finger).unwrap();
    let palm=&js[carrier];
    let angle=dot(norm(f.basis[0]),norm(palm.basis[0])).clamp(-1.,1.).acos();
    let angle2=dot(norm(f.basis[1]),norm(palm.basis[1])).clamp(-1.,1.).acos();
    assert!(angle.max(angle2)>0.1,"declared finger did not move");
}

#[test]
fn seeded_faults_name_the_chain_and_interval() {
    let tmp = scratch("v7-faults");
    let mut v = hexapod();
    let p = plan(&{
        let r = tmp.join("h.json");
        write_json(&r, &v);
        r
    });
    let knee = p["capability"]["chains"].as_array().unwrap().iter().find(|c| c["key"] == "middle_L").unwrap()["bends"][0].clone();
    assert_eq!(knee["bone"], "middle_lower_L");
    let rest = knee["restDeg"].as_f64().unwrap();
    let mut slip = gait(0.3);
    slip["overlay"] = json!({"bone:fore_paw_L.translation": [[0.0, 0, 0, 0], [0.5, 0, 0, 0.08], [1.0, 0, 0, 0]]});
    let mut doubled = gait(0.3);
    doubled["overlay"] = json!({"bone:pelvis.translation": [[0.0, 0, 0, 0], [1.0, 0, 0, 0.3]]});
    // A valid motion may still plant badly or double up its travel. Author
    // only those deliberate additional translation ranges, retaining the
    // existing pelvis base allowance plus the authored +0.3 local travel.
    intent(&mut v,"fore_paw_L",json!({"translation":[[0,0],[0,0],[0,0.08]]}));
    v["rig"]["constraints"]["pelvis"]["translation"][2][1] = json!(0.45);
    v["motion"]["clips"]["slip"] = slip;
    v["motion"]["clips"]["doubled"] = doubled;

    // A reversed hinge is not valid authored animation any more. Show that
    // the exact former bad override is refused, without changing the hinge.
    let mut reversed = gait(0.3);
    reversed["ops"] = json!([{"op": "oscillate", "chain": "bone:middle_lower_L", "axis": "bend", "amp": 0, "bias": -(rest + 45.), "blend": "override"}]);
    let mut invalid = v.clone();
    invalid["motion"]["clips"]["reversed"] = reversed;
    invalid["motion"]["include"] = json!(["reversed"]);
    let invalid_path = tmp.join("invalid-hinge.json");
    write_json(&invalid_path, &invalid);
    let err = cli(&["build", invalid_path.to_str().unwrap(), "--out", tmp.join("refused").to_str().unwrap(),
        "--lods", "6000,3000,1200", "--texture", "128"]).unwrap_err().to_string();
    assert!(err.contains("motion.jointIntent") && err.contains("middle_lower_L"), "{err}");

    // Treat the old reversed-knee fault as corrupt external animation for
    // the audit. Export the valid gait, then replace only that actual local
    // quaternion channel; the original clip, timing and contacts survive.
    v["motion"]["clips"]["reversed"] = gait(0.3);
    v["motion"]["include"] = json!(["stride_short", "slip", "doubled", "reversed"]);
    let r = tmp.join("faults.json");
    write_json(&r, &v);
    let axis: gb_core::math::V3 = serde_json::from_value(knee["axis"].clone()).unwrap();
    let q = gb_core::math::quat_axis_angle(axis, -(rest + 45.).to_radians()).map(|x| x as f32);
    let corrupt = |root_motion: bool, name: &str| {
        let clean = game(&r, &tmp.join(name), root_motion);
        let broken = tmp.join(format!("{name}-reversed.glb"));
        patch_channel(&clean, &broken, "reversed", "middle_lower_L", "rotation", |values, _, _| {
            for v in values.chunks_exact_mut(4) { v.copy_from_slice(&q); }
        });
        audit(&broken, &r)
    };
    let rm = corrupt(true, "rm");
    let ip = corrupt(false, "ip");
    // Rigid control: the unseeded clip in the same files is clean.
    assert!(findings(&rm, "stride_short").is_empty() && findings(&ip, "stride_short").is_empty(), "{}", rm["findings"]);
    // Slip: the seeded paw, in travel space, during one of its stance windows.
    let s = findings(&ip, "slip");
    assert!(s.iter().all(|f| f["kind"] == "slip" && f["chain"] == "fore_L"), "{s:?}");
    assert_eq!(s.len(), 1);
    assert_eq!(s[0]["space"], "travel");
    assert!(s[0]["interval"][1].as_f64().unwrap() != s[0]["interval"][0].as_f64().unwrap());
    // Doubled root: with root motion, the supports travel with the root.
    // The seeded pelvis travels 0.3 per cycle and snaps back at the seam, so
    // the tripod planted across the seam moves against the root there: those
    // are slips, with the direction reported.
    let all = findings(&rm, "doubled");
    let d: Vec<&Value> = all.iter().copied().filter(|f| f["kind"] == "doubledRoot").collect();
    assert_eq!(d.len(), 1, "{all:?}");
    assert_eq!(d[0]["chain"], "root");
    assert!(d[0]["supports"].as_array().unwrap().len() >= 2, "{}", d[0]);
    for f in all.iter().filter(|f| f["kind"] != "doubledRoot") {
        assert_eq!(f["kind"], "slip", "{f}");
        assert!(f["againstRoot"]["directionCos"].as_f64().unwrap() < 0.9, "{f}");
    }
    // Several supports agree in direction and speed, and the pelvis travels
    // about one extra root displacement per cycle.
    for r in d[0]["ratioToRootTravel"].as_array().unwrap() {
        assert!((0.6..1.4).contains(&r.as_f64().unwrap()), "{}", d[0]);
    }
    assert!(d[0]["directionCos"].as_f64().unwrap() > 0.9, "{}", d[0]);
    let pelvis = &d[0]["pelvis"];
    assert!(pelvis["alongRoot"].as_f64().unwrap() > 0.5 * pelvis["rootTravel"].as_f64().unwrap(), "{pelvis}");
    // Multi-support control: one dragged paw with root motion is a slip, never
    // a doubled root, whatever its ratio to the root's travel.
    let s = findings(&rm, "slip");
    assert!(!s.is_empty() && s.iter().all(|f| f["kind"] == "slip" && f["chain"] == "fore_L"), "{s:?}");
    // Reversed axis: the seeded knee, for the whole clip.
    // The locked-back knee also drags its foot, so a slip on the same chain may
    // accompany it; nothing else may.
    let x = findings(&ip, "reversed");
    assert!(x.iter().all(|f| f["chain"] == "middle_L"), "{x:?}");
    assert!(x.iter().any(|f| f["kind"] == "reversedAxis" && f["chain"] == "middle_L" && f["joint"] == "middle_lower_L"), "{x:?}");
    let f = x.iter().find(|f| f["kind"] == "reversedAxis").unwrap();
    assert!(f["peakBendDeg"].as_f64().unwrap() < -8.);
    assert!(f["interval"][1].as_f64().unwrap() - f["interval"][0].as_f64().unwrap() > 0.5);
    // Conflicting tracks: the build refuses, the audit reports it from the recipe.
    let mut clash = hexapod();
    clash["motion"]["clips"]["clash"] = json!({"length": 1.0, "ops": [
        {"id": "a", "op": "compress", "limb": "middle_L", "amount": 0.5, "start": 0.2, "end": 0.6},
        {"id": "b", "op": "oscillate", "chain": "middle_L", "axis": "bend", "amp": 10, "start": 0.4, "end": 0.9}]});
    clash["motion"]["include"] = json!(["clash"]);
    let rc = tmp.join("clash.json");
    write_json(&rc, &clash);
    let e = cli(&["build", rc.to_str().unwrap(), "--out", tmp.join("c").to_str().unwrap()]).unwrap_err().to_string();
    assert!(e.contains("motion.conflict") && e.contains("middle_L"), "{e}");
    let glb = game(&tmp.join("h.json"), &tmp.join("h"), false);
    let c = audit(&glb, &rc);
    let conflict = findings(&c, "clash");
    assert_eq!(conflict.len(), 1, "{conflict:?}");
    assert_eq!(conflict[0]["kind"], "conflict");
    assert_eq!(conflict[0]["chain"], "middle_L");
    assert_eq!(conflict[0]["interval"], json!([0.4, 0.6]));
    assert_eq!(conflict[0]["ops"], json!(["a", "b"]));
    // Between-key crossing: keys four times a second, the extended leg passing
    // under the ground between them.
    let mut cross = hexapod();
    cross["motion"] = json!({"fps": 4, "include": ["kick"], "clips": {"kick": {"from": "rest", "ground":true, "length": 1.0, "ops": [
        {"id": "straight", "op": "extend", "limb": "middle_L", "amount": 1},
        {"id": "swing", "op": "oscillate", "chain": "bone:middle_upper_L", "axis": "pitch", "amp": 70, "cycles": 2, "phase": 0.25}]}}});
    let rx = tmp.join("cross.json");
    write_json(&rx, &cross);
    let k = audit(&game(&rx, &tmp.join("x"), false), &rx);
    let hits: Vec<&Value> = findings(&k, "kick").into_iter().filter(|f| f["kind"] == "betweenKeyCrossing").collect();
    assert!(!hits.is_empty(), "{}", k["findings"]);
    for h in &hits {
        assert_eq!(h["chain"], "middle_L", "{h}");
        let (a, b) = (h["interval"][0].as_f64().unwrap(), h["interval"][1].as_f64().unwrap());
        assert!((b - a - 0.25).abs() < 1e-3, "one key interval: {h}");
        assert!(h["clearAtKeys"].as_f64().unwrap() > -k["tolerance"]["crossing"].as_f64().unwrap(), "{h}");
    }
    assert!(findings(&k, "kick").iter().all(|f| f["kind"] != "keyPenetration"), "{}", k["findings"]);
    // Control: the same kick keyed densely is already below the ground at
    // keys. That is a key penetration, not a between-key crossing.
    cross["motion"]["fps"] = json!(30);
    write_json(&rx, &cross);
    let k = audit(&game(&rx, &tmp.join("x30"), false), &rx);
    let kick = findings(&k, "kick");
    assert!(kick.iter().any(|f| f["kind"] == "keyPenetration" && f["chain"] == "middle_L"), "{kick:?}");
    assert!(kick.iter().all(|f| f["kind"] != "betweenKeyCrossing"), "{kick:?}");
}

#[test]
fn weight_repair_is_rechecked_on_every_lod() {
    let tmp = scratch("v7-weights");
    let knees = ["fore_lower_L", "fore_lower_R"];
    // One pair of legs that only folds, so the detail levels keep triangles there.
    let folding = |paint: Value| {
        let mut v = bodies::walker("Folding");
        v["limbs"].as_array_mut().unwrap().retain(|l| l["uid"] == "fore");
        v["parts"] = json!([]);
        v["clay"]["voxel"] = json!(0.008);
        v["skin"] = json!({"paint": paint});
        v["expectations"]["clips"] = json!([]);
        let fold = json!([[0, 0, 0, 0], [0.5, -60, 0, 0], [1, 0, 0, 0]]);
        v["motion"] = json!({"include": ["fold"], "clips": {"fold": {"length": 1, "ground": false,
            "tracks": {"bone:fore_lower_L.rotation": fold, "bone:fore_lower_R.rotation": fold}}}});
        v
    };
    let seed = json!({"op": "set", "bone": "fore_lower", "value": 1, "region": {"along": [-0.25, 0.3], "within": 0.6, "edge": 0.0}});
    let fix = json!({"op": "smooth", "bone": "fore_lower", "iterations": 40, "strength": 1.0, "region": {"along": [-0.7, 0.7], "within": 0.9}});
    let (rc, rs, rr) = (tmp.join("clean.json"), tmp.join("seeded.json"), tmp.join("repaired.json"));
    write_json(&rc, &folding(json!([])));
    write_json(&rs, &folding(json!([seed])));
    write_json(&rr, &folding(json!([seed, fix])));
    let (gc, gs, gr) = (game(&rc, &tmp.join("c"), false), game(&rs, &tmp.join("s"), false), game(&rr, &tmp.join("r"), false));
    let bones = knees.join(",");
    let deform = |g: &Path, against: Option<&Path>| {
        let mut a = vec!["motion", "deform", g.to_str().unwrap(), "--clips", "fold", "--bones", &bones];
        if let Some(b) = against {
            a.extend(["--against", b.to_str().unwrap()]);
        }
        cli(&a).unwrap()
    };
    let (clean, before, after) = (deform(&gc, None), deform(&gs, None), deform(&gr, Some(&gs)));
    let worst = |l: &Value| knees.iter().map(|k| l["bones"][k]["p99Stretch"].as_f64().unwrap()).fold(0., f64::max);
    let lods = after["lods"].as_array().unwrap();
    assert_eq!(lods.len(), 3);
    for (i, a) in lods.iter().enumerate() {
        let (c, b) = (worst(&clean["lods"][i]), worst(&before["lods"][i]));
        let name = a["name"].as_str().unwrap();
        // The seeded fault shows where the mesh resolves the knee; decimation
        // hides it on the coarsest LOD.
        if i < 2 {
            assert!(b > 1.5 * c && worst(a) < b, "{name}: seeded {b}, repaired {}, clean {c}", worst(a));
        }
        // Every LOD is rechecked: the repaired export is back near the clean one.
        assert!(worst(a) < 1.2 * c, "{name}: repaired {}, clean {c}", worst(a));
        // The repair reaches this LOD, almost entirely on the legs and the trunk.
        let w = &a["weightChange"];
        assert!(w["changedVertices"].as_u64().unwrap() > 0, "{name}");
        let total: f64 = w["bones"].as_object().unwrap().values().map(|x| x.as_f64().unwrap()).sum();
        let outside: f64 = w["bones"].as_object().unwrap().iter()
            .filter(|(b, _)| !(b.starts_with("fore_") || ["pelvis", "spine1", "spine2", "chest"].contains(&b.as_str())))
            .map(|(_, x)| x.as_f64().unwrap()).sum();
        assert!(w["bones"]["fore_lower_L"].as_f64().unwrap() > 0. && outside < 0.05 * total, "{name}: {w}");
    }
    // Unsupported correction paths are reported before any is accepted.
    assert_eq!(after["corrections"]["correctiveShapes"]["supported"], true);
    assert_eq!(after["corrections"]["auxiliaryBones"]["supported"], false);
    assert_eq!(after["corrections"]["weights"]["supported"], true);
}

/// Secondary motion stays bounded, keeps off bones typed ops write or lock,
/// and reports the correction residual when the pass budget runs out.
#[test]
fn secondary_motion_is_bounded_locked_and_reports_residuals() {
    let tmp = scratch("v7-secondary");
    let mut v = hexapod();
    let g = gait(0.3)["supportSchedule"].clone();
    v["limbs"][2]["dynamics"]=json!({"freq":2.5,"damping":0.3});
    v["motion"]["clips"]["locked"] = json!({"supportSchedule": g, "ops": [{"op": "lock", "chain": "tail"}]});
    v["motion"]["clips"]["waved"] = json!({"supportSchedule": g, "ops": [{"op": "oscillate", "chain": "tail", "axis": "yaw", "amp": 12, "cycles": 1}]});
    v["motion"]["include"] = json!(["stride_short", "locked", "waved"]);
    let r = tmp.join("h.json");
    write_json(&r, &v);
    let out = cli(&["build", r.to_str().unwrap(), "--out", tmp.join("b").to_str().unwrap(), "--lods", "3000", "--texture", "128"]).unwrap();
    let report = read_json(Path::new(out["report"].as_str().unwrap()));
    let clip = |n: &str| report["clips"].as_array().unwrap().iter().find(|c| c["name"] == n).unwrap().clone();
    let tail = |n: &str| clip(n)["secondary"].as_array().unwrap().iter().find(|c| c["chain"] == "tail").unwrap().clone();
    // Free tail: bounded follow-through with the binding limit named.
    let free = tail("stride_short");
    let blend = free["blend"].as_f64().unwrap();
    assert!(blend > 0. && blend <= 1. && free["peakDeg"].as_f64().unwrap() <= 30., "{free}");
    assert!(free["limit"].is_string(), "{free}");
    // Locked and op-driven tails: every bone blocked, with its owner, and no spring.
    for (name, owner) in [("locked", "lock"), ("waved", "typed op")] {
        let t = tail(name);
        let blocked = t["blocked"].as_array().unwrap();
        assert_eq!(blocked.len(), 4, "{t}");
        assert!(blocked.iter().all(|b| b["owner"] == owner), "{t}");
        assert_eq!(t["peakDeg"], 0, "{t}");
    }
    assert_eq!(clip("locked")["ops"]["ops"][0]["bones"], json!(["tail_0", "tail_1", "tail_2", "tail_3", "tail_tip"]));
    // Whole-body correction: the pass budget and what is left when it runs out.
    let w = &clip("stride_short")["wholeBodyCorrection"];
    assert!(w["passBudget"].as_u64().unwrap() > 0, "{w}");
    assert!(w["budgetExhausted"].is_boolean() && w["residual"]["penetration"].is_number() && w["residual"]["plantedError"].is_number(), "{w}");
}

/// One seeded fault, diagnosed: where and when, matched crops, the likely
/// cause and its control, then one reversible edit measured on the same
/// samples and camera, and its undo.
#[test]
fn diagnose_one_seeded_fault_and_measure_a_reversible_edit() {
    let tmp = scratch("v7-diagnose");
    let seed = json!({"op": "set", "bone": "middle_lower", "value": 1, "region": {"along": [-0.25, 0.3], "within": 0.6, "edge": 0.0}});
    let mut seeded = hexapod();
    seeded["skin"] = json!({"paint": [seed.clone()]});
    let rs = tmp.join("seeded.json");
    write_json(&rs, &seeded);
    let base = game(&rs, &tmp.join("base"), false);
    let diag = |glb: &Path, recipe: &Path, dir: &str, like: Option<&Path>| {
        let out = tmp.join(dir);
        let mut a = vec!["motion", "deform", glb.to_str().unwrap(), "--diagnose", out.to_str().unwrap(), "--recipe", recipe.to_str().unwrap(),
            "--clips", "walk,trot", "--bones", "middle_lower_L,middle_lower_R"];
        if let Some(l) = like {
            a.extend(["--like", l.to_str().unwrap()]);
        }
        cli(&a).unwrap()
    };
    let d = diag(&base, &rs, "d-base", None);
    // Where and when.
    assert!(["walk", "trot"].contains(&d["clip"].as_str().unwrap()));
    assert_eq!(d["lodName"], "Hexapod_LOD0");
    assert!(d["bone"].as_str().unwrap().starts_with("middle_lower_"));
    assert_eq!(d["chain"].as_str().unwrap(), format!("middle_{}", &d["bone"].as_str().unwrap()[13..]));
    let (from, to, worst) = (d["interval"]["from"].as_f64().unwrap(), d["interval"]["to"].as_f64().unwrap(), d["worstTime"].as_f64().unwrap());
    assert!(from <= worst && worst <= to, "{}", d["interval"]);
    assert!(d["region"]["triangles"].as_u64().unwrap() >= 4);
    // Matched crops: rest, weight overlay, previous, worst and next sample.
    let crops = d["crops"].as_array().unwrap();
    assert_eq!(crops.len(), 5);
    assert!(crops.iter().all(|c| Path::new(c.as_str().unwrap()).is_file()));
    let expected = ["crop-0-rest.png".to_owned(), format!("crop-1-{}.png", d["bone"].as_str().unwrap()),
        "crop-2-prev.png".to_owned(), "crop-3-worst.png".to_owned(), "crop-4-next.png".to_owned()];
    for (file, expected) in crops.iter().zip(expected) {
        assert_eq!(Path::new(file.as_str().unwrap()).file_name().unwrap().to_str().unwrap(), expected);
    }
    let samples: Vec<f64> = d["samples"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    assert!(samples[0] < samples[1] && samples[1] < samples[2] || samples[1] == worst, "{samples:?}");
    // The cause: a weight seam, not the motion or the rest geometry.
    assert_eq!(d["likely"], "weights", "{}", d["indicators"]);
    let w = &d["indicators"]["weights"];
    assert!(w["regionEdgeJump"].as_f64().unwrap() > 5. * w["boneEdgeJump"].as_f64().unwrap(), "{w}");
    assert_eq!(d["control"]["path"], "skin.paint");
    assert_eq!(d["control"]["bone"], "middle_lower");
    // The same knees without the seam are not blamed on their weights.
    let sound = tmp.join("sound.json");
    write_json(&sound, &hexapod());
    let s = diag(&game(&sound, &tmp.join("sound"), false), &sound, "d-sound", None);
    assert_ne!(s["likely"], "weights", "{}", s["indicators"]);
    // One reversible edit: the suggested smoothing stroke, then its removal.
    let mut edited = seeded.clone();
    edited["skin"]["paint"].as_array_mut().unwrap().push(d["control"]["edit"].clone());
    let re = tmp.join("edited.json");
    write_json(&re, &edited);
    let like = tmp.join("d-base/diagnosis.json");
    let e = diag(&game(&re, &tmp.join("edit"), false), &re, "d-edit", Some(&like));
    let c = &e["comparison"];
    assert_eq!((e["clip"].clone(), e["bone"].clone(), e["camera"].clone()), (d["clip"].clone(), d["bone"].clone(), d["camera"].clone()));
    assert!(c["maxTimeShift"].as_f64().unwrap() < 1e-3, "{c}");
    for (b, a) in c["before"].as_array().unwrap().iter().zip(c["after"].as_array().unwrap()) {
        assert!(a.as_f64().unwrap() < b.as_f64().unwrap() - 0.3, "{c}");
    }
    // Undo: the original recipe rebuilds byte for byte and measures the same.
    let undo = game(&rs, &tmp.join("undo"), false);
    assert_eq!(std::fs::read(&undo).unwrap(), std::fs::read(&base).unwrap());
    let u = diag(&undo, &rs, "d-undo", Some(&like));
    assert_eq!(u["comparison"]["change"], json!([0.0, 0.0, 0.0]), "{}", u["comparison"]);
}

/// Body transfer on the six-leg control: front and side views and one
/// timeline of supports and chest and pelvis paths, from the exported clip.
#[test]
fn six_leg_body_transfer_views_share_one_timeline() {
    let tmp = scratch("v7-body");
    let r = tmp.join("hexapod.json");
    write_json(&r, &hexapod());
    let glb = game(&r, &tmp.join("b"), false);
    let out = tmp.join("inspect");
    let rep = cli(&["inspect", r.to_str().unwrap(), "--glb", glb.to_str().unwrap(), "--clips", "trot", "--out", out.to_str().unwrap()]).unwrap();
    let b = &rep["playback"][0]["bodyTransfer"];
    assert!(Path::new(b["image"].as_str().unwrap()).is_file());
    assert_eq!((b["pelvis"].as_str(), b["chest"].as_str()), (Some("pelvis"), Some("chest")));
    assert!(b["supportCount"]["min"].as_u64().unwrap() >= 3, "{b}");
    for j in ["pelvis", "chest"] {
        // The body rises and falls with the tripods; sway is left to the author.
        assert!(b["rangeMetres"][j]["vertical"].as_f64().unwrap() > 1e-3, "{b}");
        assert!(b["rangeMetres"][j]["lateral"].is_number() && b["rangeMetres"][j]["forward"].is_number());
    }
}

/// Three.js playback of the serialized GLB matches the engine sampler, in
/// place and with root motion. Needs node and the pinned Three.js dev
/// dependency (`npm ci --prefix rust/tools`), or GB_THREE_DIR naming another
/// directory with node_modules/three; skipped (with a message) otherwise.
#[test]
fn three_js_playback_matches_the_engine_sampler() {
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let three = std::env::var_os("GB_THREE_DIR").map(PathBuf::from).unwrap_or_else(|| tools.clone());
    if !three.join("node_modules/three/package.json").exists() {
        eprintln!("skipped: run npm ci --prefix rust/tools, or set GB_THREE_DIR to a directory with node_modules/three");
        return;
    }
    let tmp = scratch("v7-three");
    let r = tmp.join("hexapod.json");
    write_json(&r, &hexapod());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/three_motion_parity.mjs");
    for (name, rm) in [("ip", false), ("rm", true)] {
        let glb = game(&r, &tmp.join(name), rm);
        let samples = tmp.join(format!("{name}.samples.json"));
        cli(&["motion", "samples", glb.to_str().unwrap(), "--out", samples.to_str().unwrap(), "--every", "9"]).unwrap();
        let out = tmp.join(format!("{name}.three.json"));
        let status = std::process::Command::new("node").arg(&script).arg(&three).arg(&glb).arg(&samples).arg(&out).status().unwrap();
        let report = read_json(&out);
        assert!(status.success() && report["pass"] == true, "{name}: {report}");
        for c in report["clips"].as_array().unwrap() {
            for kind in ["key", "midpoint", "wrap"] {
                assert!(c["byKind"][kind]["samples"].as_u64().unwrap() > 0, "{name} {}: no {kind}", c["name"]);
            }
            if c["name"] != "idle" {
                assert!(c["byKind"]["plant"]["samples"].as_u64().unwrap() > 0 && c["byKind"]["release"]["samples"].as_u64().unwrap() > 0);
            }
            assert!(c["maxError"].as_f64().unwrap() < 1e-4);
            // One real repeat, sampled on both sides of the seam.
            let rep = c["repeat"]["samples"].as_array().unwrap();
            assert_eq!(rep.len(), 3, "{c}");
            assert!(rep.iter().any(|x| x["playedTime"].as_f64().unwrap() > c["duration"].as_f64().unwrap()), "{c}");
            assert!(c["repeat"]["maxError"].as_f64().unwrap() < 1e-4, "{c}");
            assert!(c["loopSeam"].as_array().unwrap().iter().all(|x| x.as_f64().unwrap() < 1e-4), "{c}");
            // Travel is the declared cycle delta, added once.
            let delta = c["cycleDelta"]["length"].as_f64().unwrap();
            if rm && c["name"] != "idle" {
                assert_eq!(c["cycleDelta"]["source"], "root translation track");
                assert!(delta > 0.1, "{c}");
            } else {
                assert!(delta < 1e-9, "{c}");
            }
            for t in c["seamTravel"].as_array().unwrap() {
                assert!((t.as_f64().unwrap() - delta).abs() < 1e-4, "{c}");
            }
        }
        // Controls: a declared loop whose seam does not close must fail.
        // In place, one bone's last key is turned; with root motion, the
        // pelvis also carries the root's travel, so it is added twice.
        let broken = tmp.join(format!("{name}-broken.glb"));
        let (bone, path) = if rm { ("pelvis", "translation") } else { ("fore_upper_L", "rotation") };
        patch_channel(&glb, &broken, "stride_short", bone, path, |values, keys, root_delta| {
            if rm {
                for k in 0..keys {
                    let f = k as f32 / (keys - 1) as f32;
                    for c in 0..3 { values[3 * k + c] += f * root_delta[c]; }
                }
            } else {
                let last = &mut values[4 * (keys - 1)..4 * keys];
                let (s, c) = (0.2588_f32, 0.9659_f32); // 30 degrees about x
                let q = [last[0], last[1], last[2], last[3]];
                last.copy_from_slice(&[c * q[0] + s * q[3], c * q[1] + s * q[2], c * q[2] - s * q[1], c * q[3] - s * q[0]]);
            }
        });
        let samples = tmp.join(format!("{name}-broken.samples.json"));
        cli(&["motion", "samples", broken.to_str().unwrap(), "--out", samples.to_str().unwrap(), "--every", "9", "--clips", "stride_short,stride_long"]).unwrap();
        let out = tmp.join(format!("{name}-broken.three.json"));
        let status = std::process::Command::new("node").arg(&script).arg(&three).arg(&broken).arg(&samples).arg(&out).status().unwrap();
        let report = read_json(&out);
        assert!(!status.success() && report["pass"] == false, "{name}: {report}");
        let entry = |n: &str| report["clips"].as_array().unwrap().iter().find(|c| c["name"] == n).unwrap().clone();
        let bad = entry("stride_short");
        assert!(bad["pass"] == false && bad["error"].as_str().unwrap().contains("declared loop: seam"), "{bad}");
        assert!(bad["loopSeam"][0].as_f64().unwrap() > 1e-3, "{bad}");
        if rm {
            // The vertices travel two deltas across the seam.
            let (delta, travel) = (bad["cycleDelta"]["length"].as_f64().unwrap(), bad["seamTravel"][0].as_f64().unwrap());
            assert!((travel - 2. * delta).abs() < 0.05 * delta, "{bad}");
        }
        assert_eq!(entry("stride_long")["pass"], true);
    }
}

/// Copy a GLB, rewriting one animation channel's output values in place.
/// `edit` gets the values, the key count and the clip's root translation delta.
fn patch_channel(src: &Path, dst: &Path, clip: &str, node: &str, path: &str, edit: impl Fn(&mut [f32], usize, [f32; 3])) {
    let mut b = std::fs::read(src).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let bin = 20 + n + 8;
    let anim = j["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
    let output = |node: &str, path: &str| -> Option<(usize, usize, usize)> {
        let ch = anim["channels"].as_array().unwrap().iter().find(|c| {
            j["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"] == node && c["target"]["path"] == path
        })?;
        let acc = &j["accessors"][anim["samplers"][ch["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize];
        let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let width = if acc["type"] == "VEC4" { 4 } else { 3 };
        let at = bin + view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        Some((at, acc["count"].as_u64().unwrap() as usize, width))
    };
    let read = |b: &[u8], (at, count, width): (usize, usize, usize)| -> Vec<f32> {
        (0..count * width).map(|i| f32::from_le_bytes(b[at + 4 * i..at + 4 * i + 4].try_into().unwrap())).collect()
    };
    let root_delta = output("root", "translation").map(|o| {
        let v = read(&b, o);
        let k = v.len() - 3;
        [v[k] - v[0], v[k + 1] - v[1], v[k + 2] - v[2]]
    }).unwrap_or([0.; 3]);
    let o = output(node, path).unwrap_or_else(|| panic!("no {node} {path} channel in {clip}"));
    let mut v = read(&b, o);
    edit(&mut v, o.1, root_delta);
    for (i, x) in v.iter().enumerate() {
        b[o.0 + 4 * i..o.0 + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
    }
    std::fs::write(dst, b).unwrap();
}

#[test]
fn gait_schedule_is_checked_at_contact_boundaries() {
    let tmp = scratch("v7-schedule");
    let with = |name: &str, gait: Value| {
        let mut v = hexapod();
        v["motion"]["clips"]["g"] = json!({"supportSchedule": gait});
        v["motion"]["include"] = json!(["idle", "g"]);
        let r = tmp.join(format!("{name}.json"));
        write_json(&r, &v);
        cli(&["motion", "plan", r.to_str().unwrap()])
    };
    let err = |r: anyhow::Result<Value>| match r {
        Ok(v) => clip(&v, "g")["error"].as_str().map(str::to_owned).unwrap_or_else(|| panic!("accepted: {}", clip(&v, "g"))),
        Err(e) => format!("{e:#}"),
    };
    // Two alternating groups just short of half: two gaps of 0.0001 cycles,
    // just before 0.5 and 1.0. A sampling grid misses them.
    let e = err(with("short", json!({"groups":tripod(),"touchdownPhases":[0,0.5],"stride":0.3, "duty": 0.4999, "frequencyHz": 1.2})));
    assert!(e.contains("leaves 2 interval(s) with no support"), "{e}");
    let p = with("aerial", json!({"groups":tripod(),"touchdownPhases":[0,0.5],"stride":0.3, "duty": 0.4999, "frequencyHz": 1.2, "aerial": true})).unwrap();
    let iv: Vec<[f64; 2]> = serde_json::from_value(clip(&p, "g")["supportSchedule"]["aerialIntervals"].clone()).unwrap();
    assert_eq!(iv.len(), 2, "{iv:?}");
    for (got, want) in iv.iter().zip([[0.4999, 0.5], [0.9999, 1.0]]) {
        assert!((got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9, "{iv:?}");
    }
    // Exactly half: each group lifts as the other lands, no gap.
    let p = with("half", json!({"groups":tripod(),"touchdownPhases":[0,0.5],"stride":0.3, "duty": 0.5, "frequencyHz": 1.2})).unwrap();
    assert_eq!(clip(&p, "g")["supportSchedule"]["aerialIntervals"], json!([]), "{}", clip(&p, "g"));
    // Explicit ordered touchdown phases reproduce the requested staggered clock.
    let p = with("historical", json!({"groups":wave(),"touchdownPhases":[0.,5./6.,4./6.,3./6.,2./6.,1./6.],"stride":0.3, "duty": 0.85, "frequencyHz": 1.2})).unwrap();
    let g = &clip(&p, "g")["supportSchedule"];
    assert_eq!(g["phases"].as_array().unwrap().len(), 6);
    for k in 0..6 {
        let want = k as f64/6.;
        assert!((g["phases"][k].as_f64().unwrap()-want).abs()<1e-12, "{g}");
        assert!((g["touchdownPhases"][k].as_f64().unwrap()-(-want).rem_euclid(1.)).abs()<1e-12, "{g}");
    }
    // Simultaneous touchdown of distinct groups is intentionally allowed.
    let p = with("together", json!({"groups":tripod(),"stride":0.3, "touchdownPhases":[0.2,0.2], "duty": 0.6, "frequencyHz": 1.2, "aerial":true})).unwrap();
    let g = &clip(&p, "g")["supportSchedule"];
    assert!((g["touchdownPhases"][0].as_f64().unwrap()-0.2).abs()<1e-12, "{g}");
    assert_eq!(g["touchdownPhases"][0], g["touchdownPhases"][1]);
    // Duty outside what the walk solver bakes is refused, not clamped.
    for d in [0.03, 0.97] {
        let e = err(with("range", json!({"groups":tripod(),"touchdownPhases":[0,0.5],"stride":0.3, "duty": d, "frequencyHz": 1.2})));
        assert!(e.contains("outside the range the walk solver bakes (0.05–0.95)"), "{e}");
    }
    // In range, the plan's duty is the one the bake uses.
    let p = with("ok", json!({"groups":tripod(),"touchdownPhases":[0,0.5],"stride":0.3, "duty": 0.9, "frequencyHz": 1.2})).unwrap();
    assert_eq!(clip(&p, "g")["supportSchedule"]["duty"], 0.9);
}

#[test]
fn typed_contacts_are_checked_against_the_baked_pose() {
    let tmp = scratch("v7-contacts");
    let build = |name: &str, ops: Value| {
        let mut v = hexapod();
        let mut g = gait(0.3);
        g["ops"] = ops;
        v["motion"]["clips"]["g"] = g;
        v["motion"]["include"] = json!(["idle", "g"]);
        let r = tmp.join(format!("{name}.json"));
        write_json(&r, &v);
        cli(&["build", r.to_str().unwrap(), "--out", tmp.join(name).to_str().unwrap(), "--voxel", "0.016", "--lods", "3000"])
            .map(|out| PathBuf::from(out["glb"].as_str().unwrap()))
    };
    // fore_L's tripod lands at phase 0 with duty 0.6: in stance until 0.6.
    let hold = json!([{"id": "hold", "op": "plant", "limb": "fore_L", "at": 0.1},
                      {"id": "let", "op": "release", "limb": "fore_L", "at": 0.5}]);
    // A body edit that keeps the support: the tail sways, the plant holds.
    let mut ops = hold.as_array().unwrap().clone();
    ops.push(json!({"id": "sway", "op": "oscillate", "chain": "tail", "axis": "yaw", "amp": 12, "cycles": 1}));
    let glb = build("keep", json!(ops)).unwrap();
    let report = read_json(&glb.with_extension("report.json"));
    let c = report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "g").unwrap();
    assert_eq!(c["stance"], "measured on the final pose");
    let plant = c["typedContacts"].as_array().unwrap().iter().find(|t| t["op"] == "hold").unwrap();
    assert_eq!(plant["verified"], true, "{plant}");
    assert!(plant["maxDrift"].as_f64().unwrap() < 1e-3, "{plant}");
    // Footfall events are the measured stance only: no typed event is copied in.
    let meta = glb_json(&glb);
    let events = meta["animations"].as_array().unwrap().iter().find(|a| a["name"] == "g").unwrap()["extras"]["globberator"]["events"].clone();
    assert!(events.as_array().unwrap().iter().all(|e| e.get("source").is_none()), "{events}");
    let audit = audit(&glb, &tmp.join("keep.json"));
    assert!(findings(&audit, "g").is_empty(), "{}", audit["findings"]);
    // A plant while the base clip swings the foot is refused, with the reason.
    let e = format!("{:#}", build("swing", json!([{"id": "late", "op": "plant", "limb": "fore_L", "at": 0.7},
        {"id": "up", "op": "release", "limb": "fore_L", "at": 0.9}])).unwrap_err());
    assert!(e.contains("motion.typedContact") && e.contains("plant \"late\" holds fore_L") && e.contains("base clip swings it"), "{e}");
    // A body edit that lifts the planted foot is refused and named.
    let mut ops = hold.as_array().unwrap().clone();
    ops.push(json!({"id": "rear", "op": "oscillate", "chain": "spine", "axis": "pitch", "amp": 25, "cycles": 1}));
    let e = format!("{:#}", build("lift", json!(ops)).unwrap_err());
    assert!(e.contains("plant \"hold\" holds fore_L") && e.contains("rear lifts it"), "{e}");
}

/// The hexapod whose mounts follow the trunk frame,
/// with the whole trunk turned `yaw` degrees to the left.
fn turned_hexapod(yaw: f64) -> Value {
    let mut v = hexapod();
    let (s, c) = yaw.to_radians().sin_cos();
    for st in v["spine"].as_array_mut().unwrap() {
        let (x, z) = (st["x"].as_f64().unwrap_or(0.), st["z"].as_f64().unwrap_or(0.));
        st["x"] = json!(x * c + z * s);
        st["z"] = json!(-x * s + z * c);
    }
    // Exact rig constraints are declared in rest-world axes, unlike the
    // generated local mount articulations. Rotate the intended spine frame
    // along with this manually turned construction.
    for (_, d) in v["rig"]["constraints"].as_object_mut().unwrap() {
        for key in ["axis", "up"] {
            if let Some(p) = gb_core::json::v3(&d[key]) {
                d[key] = json!([p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c]);
            }
        }
    }
    for list in ["limbs", "parts"] {
        for item in v[list].as_array_mut().unwrap() {
            if let Some(m) = item.get_mut("mount").and_then(Value::as_object_mut) {
                m.remove("frame");
            }
        }
    }
    v
}

/// Footprints in the frame each pair's mount bone carries, relative to the
/// transported midplane: lateral distance outward, height and distance along
/// the heading. For each pair and each of 32 phases: the left support at that
/// phase and the right support half a cycle later (the mirror image if the
/// gait is symmetric).
type Pairs = Vec<(String, Vec<([f64; 3], [f64; 3])>)>;

fn pair_samples(glb: &Path, clip: &str, yaw: f64) -> Pairs {
    let times = glb_clip_times(glb, clip);
    let d = *times.last().unwrap();
    let rest = glb_world_at(glb, None, 0.);
    let (s, c) = yaw.to_radians().sin_cos();
    let n_rest = [c, 0., -s];
    let parents = glb_parents(glb);
    let n = 32;
    let mut out = vec![];
    for pair in ["fore", "middle", "hind"] {
        let host = parents[&format!("{pair}_upper_L")].clone().unwrap();
        let local = |t: f64, side: &str| -> [f64; 3] {
            let w = glb_world_at(glb, Some(clip), t);
            let (o, axes) = w[&host];
            let _ = rest[&host].0;
            // Carry the rest midplane normal and heading with the host bone.
            let apply = |v: [f64; 3]| [0, 1, 2].map(|i| axes[0][i] * v[0] + axes[1][i] * v[1] + axes[2][i] * v[2]);
            let normal = apply(n_rest);
            let tangent = apply([s, 0., c]);
            let p = w[&format!("socket_{pair}_{side}")].0;
            let q = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
            let sign = if side == "L" { 1. } else { -1. };
            [sign * (q[0] * normal[0] + q[1] * normal[1] + q[2] * normal[2]), q[1], q[0] * tangent[0] + q[1] * tangent[1] + q[2] * tangent[2]]
        };
        let samples = (0..n).map(|k| {
            let t = d * k as f64 / n as f64;
            (local(t, "L"), local((t + 0.5 * d) % d, "R"))
        }).collect();
        out.push((pair.to_owned(), samples));
    }
    out
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Footprint symmetry about the transported midplane: the largest distance
/// between each pair's left support and its mirrored right support.
fn pair_asymmetry(glb: &Path, clip: &str, yaw: f64) -> Vec<(String, f64)> {
    pair_samples(glb, clip, yaw).into_iter()
        .map(|(pair, s)| (pair, s.iter().map(|(a, b)| dist(*a, *b)).fold(0., f64::max)))
        .collect()
}

/// Phase 2 carryover, in part: the swing clearance pushes a support outward
/// along its own mount frame's lateral axis (carried by the posed spine
/// bone), not world X. A straight trunk walks symmetrically about
/// its midplane. A turned trunk is planned in its heading (see
/// `paired_legs_clear_symmetrically_on_a_turned_trunk`); this test checks the
/// plan's frame and its note.
#[test]
fn clearance_outward_follows_the_mount_frame() {
    let tmp = scratch("v7-turned");
    let mut sym = vec![];
    for (name, yaw, clip) in [("straight", 0., "walk"), ("turned", 45., "walk")] {
        let mut v = turned_hexapod(yaw);
        v["motion"]["include"] = json!(["idle", clip]);
        let r = tmp.join(format!("{name}.json"));
        write_json(&r, &v);
        let p = plan(&r);
        let (s, c) = yaw.to_radians().sin_cos();
        for ch in p["capability"]["chains"].as_array().unwrap().iter().filter(|c| c["support"] == true) {
            let l: Vec<f64> = serde_json::from_value(ch["mountLateral"].clone()).unwrap();
            assert!((l[0] - c).abs() < 1e-6 && l[1].abs() < 1e-6 && (l[2] + s).abs() < 1e-6, "{}: {l:?}", ch["key"]);
        }
        let heading = clip_diags(&p, clip).into_iter().find(|d| d["code"] == "motion.trunkHeading");
        assert_eq!(heading.is_some(), yaw != 0., "{name}");
        if let Some(h) = heading {
            assert!((h["yawDeg"].as_f64().unwrap() - yaw).abs() < 0.5, "{h}");
            assert_eq!(h["severity"], "info", "planned in its heading: {h}");
        }
        let glb = game(&r, &tmp.join(name), false);
        sym.push(pair_asymmetry(&glb, clip, yaw));
    }
    // Straight: each pair's footprint mirrors the other side half a cycle later.
    for (pair, a) in &sym[0] {
        assert!(*a < 0.01, "straight {pair}: {a}");
    }
    eprintln!("turned trunk, same explicit support timing: pair asymmetry {:?}", sym[1]);
}

/// The Phase 2 acceptance test, retained, with the heading separated from the
/// baseline. On a trunk turned 45 degrees, a gait whose swing
/// clearance engages strokes and clears symmetrically about the transported
/// midplane after reimport.
///
/// Two things differ from the straight trunk and they are bounded apart:
///
/// * The heading. `heading_bake_is_an_exact_rotation_of_the_straight_clip`
///   shows the baked clip equals the straight clip turned, key for key, to
///   float rounding. Here, at the GLB level, each pair's left support and the
///   right support half a cycle later are sampled at 32 phases in the frame
///   its mount bone carries, and compared with the straight trunk's samples at
///   the same phase. The remainder is the mesh: a turned creature voxelises
///   differently and its sampled heel and toe move by up to about a voxel and
///   a half, so the per-phase difference is bounded by 2 cm, not hidden in a
///   maximum.
/// * The baseline. The straight control itself leaves up to 1.5 cm of pair
///   asymmetry from the solver's sequential clearance (issue 58 asks for an
///   absolute 1 cm). That is not a heading effect and it is not claimed fixed:
///   it is bounded at 2 cm.
///
/// Before the heading was planned the turned trunk was 0.20 to 0.35 m off.
#[test]
fn paired_legs_clear_symmetrically_on_a_turned_trunk() {
    const CLIP: &str = "trot";
    /// Heading-induced per-phase difference at the GLB level, metres.
    const PER_PHASE: f64 = 0.02;
    /// Straight baseline pair asymmetry, metres (issue 58 asks 0.01).
    const BASELINE: f64 = 0.02;
    let tmp = scratch("v7-turned-deferred");
    let mut got = vec![];
    let mut samples = vec![];
    for (name, yaw) in [("straight", 0.), ("turned", 45.), ("quarter", 90.)] {
        let mut v = turned_hexapod(yaw);
        v["motion"]["include"] = json!(["idle", CLIP]);
        let r = tmp.join(format!("{name}.json"));
        write_json(&r, &v);
        let glb = game(&r, &tmp.join(name), false);
        let report = read_json(&glb.with_extension("report.json"));
        let c = report["clips"].as_array().unwrap().iter().find(|c| c["name"] == CLIP).unwrap();
        let shift = c["wholeBodyCorrection"]["maxSwingShift"].as_f64().unwrap();
        assert!(shift > 0., "{name}: clearance must engage");
        assert!((c["heading"].as_f64().unwrap_or(0.) - yaw).abs() < 0.5, "{name}: {}", c["heading"]);
        let sp = pair_samples(&glb, CLIP, yaw);
        got.push((shift, sp.iter().map(|(p, s)| (p.clone(), s.iter().map(|(a, b)| dist(*a, *b)).fold(0., f64::max))).collect::<Vec<_>>()));
        samples.push(sp);
    }
    eprintln!("pair asymmetry (straight, 45, 90): {got:?}");
    let worst_of = |a: &Pairs, b: &Pairs| -> Vec<(String, f64, usize, &'static str)> {
        a.iter().zip(b).map(|((pair, x), (_, y))| {
            let mut w = (pair.clone(), 0f64, 0usize, "L");
            for (k, ((xl, xr), (yl, yr))) in x.iter().zip(y).enumerate() {
                for (d, side) in [(dist(*xl, *yl), "L"), (dist(*xr, *yr), "R")] {
                    if d > w.1 { w = (pair.clone(), d, k, side); }
                }
            }
            w
        }).collect()
    };
    for (v, name) in [(1, "45"), (2, "90")] {
        for turned in worst_of(&samples[0], &samples[v]) {
            eprintln!("per-phase difference from straight at {name}: {} {:.4} m at phase {}/32 ({})", turned.0, turned.1, turned.2, turned.3);
            assert!(turned.1 <= PER_PHASE, "{name} {}: {:.4} m at phase {}/32 ({})", turned.0, turned.1, turned.2, turned.3);
        }
    }
    for g in &got[1..] {
        assert!((got[0].0 - g.0).abs() < 1e-3 * got[0].0, "same clearance shift: {} vs {}", got[0].0, g.0);
    }
    // The straight baseline is not the heading's. Bounded, not hidden.
    for g in &got {
        for (pair, a) in &g.1 {
            assert!(*a < BASELINE, "{pair}: {a}");
        }
    }
}

/// The heading bake is an exact rotation. Take one assembled straight
/// hexapod and turn that same asset 45 degrees (same voxels, bones and
/// contacts, rotated; the layout rebuilt from the turned recipe). Baking the
/// turned copy plans on the copy turned back, so each key must equal the
/// straight clip's key turned about the vertical axis: rotation keys by
/// conjugation, translations directly. Only float rounding is left. (Ground travel
/// along the heading is `turned_trunk_travels_along_its_heading`.)
#[test]
fn heading_bake_is_an_exact_rotation_of_the_straight_clip() { exact_rotation(Value::Null) }

/// The turned copy plans on the joints and feet a cage has moved.
#[test]
fn heading_bake_is_an_exact_rotation_with_a_cage() {
    exact_rotation(json!({"legs": {"frame": {"station": "r3"}, "box": [[-1, -0.9, -1.2], [1, -0.2, 1.2]],
        "points": [{"y": 0, "by": [0, -0.08, 0], "scale": [1.1, 1, 1]}], "falloff": 0.25}}))
}

fn exact_rotation(cages: Value) {
    use gb_motion::{heading::{turn, turn_asset}, Channel};
    let mut v = turned_hexapod(0.);
    if !cages.is_null() { v["cages"] = cages; }
    v["motion"]["include"] = json!(["trot"]);
    let recipe = gb_core::Recipe::from_value(v).unwrap();
    let opts = gb_rig::AssembleOptions { voxel: Some(0.016), ..Default::default() };
    let straight = gb_rig::assemble(&recipe, &opts).unwrap();
    let yaw = 45f64.to_radians();
    let (turned, turned_recipe) = turn_asset(&straight, &recipe, yaw).unwrap();
    // Places a clip names on the creature turn with it.
    if let (Some(r), Some(t)) = (&straight.reshape, &turned.reshape) {
        let p = straight.contacts[0].1;
        let there = r.carry(p);
        assert!(gb_core::math::len(gb_core::math::sub(there, p)) > 1e-3);
        assert!(gb_core::math::len(gb_core::math::sub(turn(there, yaw), t.carry(turn(p, yaw)))) < 1e-9);
    }
    let table=gb_rig::joint_limits::JointTable::new(&straight,&recipe).unwrap();
    let turned_table=table.turned_yaw(yaw).unwrap();
    let a = gb_motion::quadruped::build_clips_with_table(&straight, &recipe, None,&table).unwrap();
    let b = gb_motion::quadruped::build_clips_with_table(&turned, &turned_recipe, None,&turned_table).unwrap();
    let (a, b) = (&a[0], &b[0]);
    assert_eq!(a.times, b.times);
    assert_eq!(a.tracks.len(), b.tracks.len());
    assert!((b.report["heading"].as_f64().unwrap() - 45.).abs() < 1e-3, "{}", b.report["heading"]);
    let mut worst = 0f64;
    for ta in &a.tracks {
        let tb = b.tracks.iter().find(|t| t.bone == ta.bone && std::mem::discriminant(&t.channel) == std::mem::discriminant(&ta.channel))
            .unwrap_or_else(|| panic!("bone {} has no matching track on the turned clip", ta.bone));
        match (&ta.channel, &tb.channel) {
            (Channel::Rotation(x), Channel::Rotation(y)) => for (p, q) in x.iter().zip(y) {
                let r = turn([p[0] as f64, p[1] as f64, p[2] as f64], yaw);
                worst = worst.max((r[0] - q[0] as f64).abs()).max((r[1] - q[1] as f64).abs()).max((r[2] - q[2] as f64).abs()).max((p[3] - q[3]).abs() as f64);
            },
            (Channel::Translation(x), Channel::Translation(y)) => for (p, q) in x.iter().zip(y) {
                let r = turn([p[0] as f64, p[1] as f64, p[2] as f64], yaw);
                worst = worst.max((r[0] - q[0] as f64).abs()).max((r[1] - q[1] as f64).abs()).max((r[2] - q[2] as f64).abs());
            },
            _ => {}
        }
    }
    eprintln!("heading bake against the straight clip, largest key difference: {worst:e}");
    assert!(worst < 1e-4, "largest key difference {worst}");
}

/// Ground travel follows the trunk's heading: the exported travel metadata,
/// the root-motion track and the audit all agree with it, and the audit finds
/// no slip, doubled root or stride mismatch that a +Z assumption would raise.
#[test]
fn turned_trunk_travels_along_its_heading() {
    let tmp = scratch("v7-turned-travel");
    let yaw = 45f64;
    let mut v = turned_hexapod(yaw);
    v["motion"]["include"] = json!(["idle", "trot"]);
    let r = tmp.join("turned.json");
    write_json(&r, &v);
    let (s, c) = yaw.to_radians().sin_cos();
    for root_motion in [false, true] {
        let glb = game(&r, &tmp.join(if root_motion { "rm" } else { "ip" }), root_motion);
        let json = glb_json(&glb);
        let meta = &json["animations"].as_array().unwrap().iter().find(|a| a["name"] == "trot").unwrap()["extras"]["globberator"];
        assert!((meta["heading"].as_f64().unwrap() - yaw).abs() < 0.5, "{meta}");
        if root_motion {
            let d = *glb_clip_times(&glb, "trot").last().unwrap();
            let (a, b) = (glb_world_at(&glb, Some("trot"), 0.)["root"].0, glb_world_at(&glb, Some("trot"), d)["root"].0);
            let go = [b[0] - a[0], b[2] - a[2]];
            let dist = go[0].hypot(go[1]);
            assert!(dist > 0.1, "{go:?}");
            assert!((go[0] / dist - s).abs() < 1e-3 && (go[1] / dist - c).abs() < 1e-3, "root travels {go:?}, heading ({s}, {c})");
        }
        let report = audit(&glb, &r);
        let f = findings(&report, "trot");
        assert!(f.is_empty(), "{root_motion}: {f:?}");
        let clip = report["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "trot").unwrap();
        let (measured, declared) = (clip["speed"]["measured"].as_f64().unwrap(), clip["speed"]["declared"].as_f64().unwrap());
        assert!((measured - declared).abs() < 0.1 * declared, "{root_motion}: measured {measured}, declared {declared}");
    }
}

/// A turned trunk whose mounts keep a world frame cannot be turned to face
/// +Z without moving its legs: the plan says so and still builds.
#[test]
fn world_frame_mounts_keep_the_heading_warning() {
    let tmp = scratch("v7-turned-world");
    let mut v = turned_hexapod(45.);
    for item in v["limbs"].as_array_mut().unwrap() {
        if let Some(m) = item.get_mut("mount").and_then(Value::as_object_mut) {
            m.insert("frame".into(), json!("world"));
        }
    }
    v["motion"]["include"] = json!(["idle", "trot"]);
    let r = tmp.join("world.json");
    write_json(&r, &v);
    let p = plan(&r);
    let h = clip_diags(&p, "trot").into_iter().find(|d| d["code"] == "motion.trunkHeading").expect("heading note");
    assert_eq!(h["severity"], "warning", "{h}");
    assert!(h["next"].as_str().unwrap().contains("cannot be turned"), "{h}");
    let glb = game(&r, &tmp.join("w"), false);
    let json = glb_json(&glb);
    let meta = &json["animations"].as_array().unwrap().iter().find(|a| a["name"] == "trot").unwrap()["extras"]["globberator"];
    assert!(meta.get("heading").is_none(), "{meta}");
}

/// The two follow-ups together: an authored support on a trunk turned 45
/// degrees plans in the heading, plants, and leaves the audit clean.
#[test]
fn authored_support_plants_on_a_turned_trunk() {
    let tmp = scratch("v7-patch-turned");
    let mut v = patch_hexapod();
    let (s, c) = 45f64.to_radians().sin_cos();
    for st in v["spine"].as_array_mut().unwrap() {
        let (x, z) = (st["x"].as_f64().unwrap_or(0.), st["z"].as_f64().unwrap_or(0.));
        st["x"] = json!(x * c + z * s);
        st["z"] = json!(-x * s + z * c);
    }
    v["motion"]["clips"]["g"] = json!({"supportSchedule": {"groups": [["hind_L", "middle_R", "fore_L", "prop_foot_R"], ["hind_R", "middle_L", "fore_R", "prop_foot_L"]],"touchdownPhases":[0,0.5],
        "duty": 0.6, "frequencyHz": 1.2, "stride": 0.3}});
    v["motion"]["include"] = json!(["idle", "g"]);
    let r = tmp.join("turned-patch.json");
    write_json(&r, &v);
    let glb = game(&r, &tmp.join("b"), false);
    let report = audit(&glb, &r);
    assert!(findings(&report, "g").is_empty(), "{}", report["findings"]);
    let clip = report["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "g").unwrap();
    for side in ["L", "R"] {
        let support = &clip["supports"][format!("prop_foot_{side}")];
        assert_eq!(support["markers"].as_array().unwrap().len(), 4, "{support}");
        assert!(support["maxDrift"].as_f64().unwrap() < report["tolerance"]["slip"].as_f64().unwrap(), "{support}");
    }
    let json = glb_json(&glb);
    let meta = &json["animations"].as_array().unwrap().iter().find(|a| a["name"] == "g").unwrap()["extras"]["globberator"];
    assert!((meta["heading"].as_f64().unwrap() - 45.).abs() < 0.5, "{meta}");
}

fn clip_diags<'a>(plan: &'a Value, name: &str) -> Vec<&'a Value> {
    clip(plan, name)["diagnostics"].as_array().map(|d| d.iter().collect()).unwrap_or_default()
}

/// Phase 3 carryover: a branch ending in a heel-to-toe patch is a support the
/// plan lists with the generated legs; a contact point without both ends is
/// reported, not planted.
#[test]
fn authored_contact_patches_are_supports_and_lone_points_are_reported() {
    let tmp = scratch("v7-patch");
    let r = tmp.join("patch.json");
    let mut v = patch_hexapod();
    v["skeleton"]["joints"].as_array_mut().unwrap().push(json!(
        {"id": "whisker", "parent": "head", "at": [0.02, 0.0, 0.1], "mirror": true, "radius": 0.01, "contacts": {"tip": [0, 0, 0.02]}}));
    // Discover authored support capabilities independently of locomotion.
    // The companion moving tests explicitly include these new supports.
    v["motion"]=json!({"clips":{}});
    write_json(&r, &v);
    let p = plan(&r);
    let a = p["capability"]["authoredContacts"].as_array().unwrap();
    let prop = a.iter().find(|c| c["joint"] == "prop_foot").unwrap();
    let mut names: Vec<&str> = prop["contacts"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    names.sort();
    assert_eq!(names, ["heel", "inner", "outer", "toe"], "{prop}");
    assert_eq!(prop["support"], true, "{prop}");
    assert_eq!(prop["supports"], json!(["prop_foot_L", "prop_foot_R"]));
    let whisker = a.iter().find(|c| c["joint"] == "whisker").unwrap();
    assert_eq!(whisker["support"], false, "{whisker}");
    let supports: Vec<&str> = p["capability"]["supports"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(supports.contains(&"prop_foot_L") && supports.contains(&"prop_foot_R"), "{supports:?}");
    assert!(!supports.iter().any(|s| s.starts_with("whisker")), "{supports:?}");
    // The chain is the hip, knee and foot, with the tip's contacts.
    let chain = p["capability"]["chains"].as_array().unwrap().iter().find(|c| c["key"] == "prop_foot_L").unwrap();
    assert_eq!(chain["bones"], json!(["prop_L", "prop_knee_L", "prop_foot_L"]));
    let mut names: Vec<&str> = chain["contacts"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    names.sort();
    assert_eq!(names, ["heel", "inner", "outer", "sole", "toe"], "{chain}");
    assert_eq!(chain["mirror"], "prop_foot_R");
}

/// The straight hexapod with a mirrored authored prop under the
/// pelvis, ending in a contact patch on the ground: heel and toe 4 cm apart, outer and
/// inner edges 6 cm apart, so the patch has width as well as length.
fn patch_hexapod() -> Value {
    let mut v = turned_hexapod(0.);
    // A hip, a knee and a foot with a 4 cm heel-to-toe patch whose sole sits at
    // the generated feet's height, so that the prop stands with the other legs.
    // A single hinged segment could only swing about its hip: it cannot hold a
    // point on the ground while the body moves, so the prop is a real leg.
    v["skeleton"] = json!({"joints": [
        {"id": "prop", "parent": "pelvis", "station": "r1", "at": [0.08, -0.1, -0.05], "mirror": true, "radius": 0.03,
         "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -40, "max": 40}},
        {"id": "prop_knee", "parent": "prop", "at": [0, -0.33, 0.06], "radius": 0.028,
         "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": 0, "max": 110}},
        {"id": "prop_foot", "parent": "prop_knee", "at": [0, -0.32, -0.06], "radius": 0.025,
         // The flat support patch requires the ankle to counter the hip
         // and knee's signed X turn, not to rotate about an arbitrary axis.
         "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -150, "max": 40},
         "contacts": {"heel": [0, -0.02, -0.02], "toe": [0, -0.02, 0.02], "outer": [0.03, -0.02, 0], "inner": [-0.03, -0.02, 0]}}
    ]});
    v
}

/// The Phase 3 acceptance test, retained: the authored prop's
/// patch joins a support group and plants in a reimported gait clip with
/// bounded drift across the patch.
#[test]
fn authored_contact_patch_plants_in_a_support_group() {
    let tmp = scratch("v7-patch-deferred");
    let mut v = patch_hexapod();
    v["motion"]["clips"]["g"] = json!({"supportSchedule": {"groups": [["hind_L", "middle_R", "fore_L", "prop_foot_R"], ["hind_R", "middle_L", "fore_R", "prop_foot_L"]],"touchdownPhases":[0,0.5],
        "duty": 0.6, "frequencyHz": 1.2, "stride": 0.3}});
    v["motion"]["clips"]["trot"]["supportSchedule"]["groups"]=v["motion"]["clips"]["g"]["supportSchedule"]["groups"].clone();
    v["motion"]["include"] = json!(["idle", "g", "trot"]);
    let r = tmp.join("patch.json");
    write_json(&r, &v);
    let glb = game(&r, &tmp.join("b"), false);
    let report = audit(&glb, &r);
    assert!(findings(&report, "g").is_empty(), "{}", report["findings"]);
    // Both explicit timing tables include the authored support pair.
    assert!(findings(&report, "trot").is_empty(), "{}", report["findings"]);
    let t = report["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "trot").unwrap();
    assert!(t["supports"]["prop_foot_L"]["stanceWindows"] != t["supports"]["prop_foot_R"]["stanceWindows"], "{}", t["supports"]["prop_foot_L"]);
    let c = report["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "g").unwrap();
    for side in ["L", "R"] {
        let s = &c["supports"][format!("prop_foot_{side}")];
        assert_eq!(s["markers"].as_array().unwrap().len(), 4, "heel, toe and both edges of the patch: {s}");
        assert!(s["maxDrift"].as_f64().unwrap() < report["tolerance"]["slip"].as_f64().unwrap(), "{s}");
    }
    // The authored knee hinge (0 to 110 degrees from rest) holds in the clip,
    // and the gait actually bends it.
    let d = *glb_clip_times(&glb, "g").last().unwrap();
    let bend = |t: f64| {
        let w = glb_world_at(&glb, Some("g"), t);
        let (h, k, f) = (w["prop_L"].0, w["prop_knee_L"].0, w["prop_foot_L"].0);
        let (a, b) = ([k[0] - h[0], k[1] - h[1], k[2] - h[2]], [f[0] - k[0], f[1] - k[1], f[2] - k[2]]);
        let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // Positive about the hinge axis (+X): the sign of the cross product's x.
        let cx = a[1] * b[2] - a[2] * b[1];
        (dot / (a[0].hypot(a[1]).hypot(a[2]) * b[0].hypot(b[1]).hypot(b[2]))).clamp(-1., 1.).acos().to_degrees() * cx.signum()
    };
    let rest = {
        let w = glb_world_at(&glb, None, 0.);
        let (h, k, f) = (w["prop_L"].0, w["prop_knee_L"].0, w["prop_foot_L"].0);
        let (a, b) = ([k[1] - h[1], k[2] - h[2]], [f[1] - k[1], f[2] - k[2]]);
        (a[0] * b[1] - a[1] * b[0]).signum() * ((a[0] * b[0] + a[1] * b[1]) / (a[0].hypot(a[1]) * b[0].hypot(b[1]))).acos().to_degrees()
    };
    let bends: Vec<f64> = (0..48).map(|k| bend(d * k as f64 / 48.)).collect();
    let (lo, hi) = (bends.iter().cloned().fold(f64::INFINITY, f64::min), bends.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    assert!(lo >= rest - 0.5 && hi <= rest + 110.5, "knee bend {lo:.1}..{hi:.1} from rest {rest:.1}, limits 0..110");
    assert!(hi - lo > 5., "the gait bends the knee: {lo:.1}..{hi:.1}");
}

/// The contact patch has width. The prop's patch is heel and toe 4 cm apart
/// and an outer and inner edge 6 cm apart: a polygon with area, not a line.
/// Through the serialized stance (the clip's own footdown and footup events,
/// read back from the GLB) every marker, the two off-axis ones included,
/// holds the ground: it stays within the slip tolerance horizontally, and the
/// patch stays flat on it (no roll about the heel-to-toe axis lifting an edge,
/// no pitch lifting the heel or toe) within the crossing tolerance.
#[test]
fn authored_contact_patch_has_width_and_every_marker_plants() {
    let tmp = scratch("v7-patch-width");
    let mut v = patch_hexapod();
    v["motion"]["clips"]["g"] = json!({"supportSchedule": {"groups": [["hind_L", "middle_R", "fore_L", "prop_foot_R"], ["hind_R", "middle_L", "fore_R", "prop_foot_L"]],"touchdownPhases":[0,0.5],
        "duty": 0.6, "frequencyHz": 1.2, "stride": 0.3}});
    v["motion"]["include"] = json!(["idle", "g"]);
    let r = tmp.join("width.json");
    write_json(&r, &v);
    let glb = game(&r, &tmp.join("b"), false);
    let report = audit(&glb, &r);
    assert!(findings(&report, "g").is_empty(), "{}", report["findings"]);
    let slip = report["tolerance"]["slip"].as_f64().unwrap();
    let crossing = report["tolerance"]["crossing"].as_f64().unwrap();
    let json = glb_json(&glb);
    let meta = &json["animations"].as_array().unwrap().iter().find(|a| a["name"] == "g").unwrap()["extras"]["globberator"];
    let d = *glb_clip_times(&glb, "g").last().unwrap();
    let rest = glb_world_at(&glb, None, 0.);
    for side in ["L", "R"] {
        let foot = format!("prop_foot_{side}");
        let marker = |n: &str| format!("contact_{foot}_{n}");
        let names = ["heel", "outer", "toe", "inner"];
        // Rest: the polygon heel, outer, toe, inner has area.
        let pts: Vec<[f64; 3]> = names.iter().map(|n| rest[&marker(n)].0).collect();
        let area = 0.5 * (0..4).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % 4]); a[0] * b[2] - b[0] * a[2] }).sum::<f64>().abs();
        let (length, width) = (dist(pts[0], pts[2]), dist(pts[1], pts[3]));
        assert!(width > length && area > 0.5 * length * length, "{foot}: patch {length:.4} long by {width:.4} wide, area {area:.5} m2");
        // The audit reports every marker, each within the slip tolerance.
        let s = &report["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "g").unwrap()["supports"][&foot];
        for n in names {
            let drift = s["markerDrift"][marker(n)].as_f64().unwrap_or_else(|| panic!("{foot}: no drift for {n}: {s}"));
            assert!(drift < slip, "{foot} {n}: drift {drift} m, tolerance {slip}");
        }
        // The serialized stance: footdown to footup, interior samples.
        let events = meta["events"].as_array().unwrap();
        let mark = |kind: &str| events.iter().find(|e| e["foot"] == foot.as_str() && e["type"] == kind).and_then(|e| e["phase"].as_f64()).unwrap_or_else(|| panic!("{foot}: no {kind}"));
        let (down, up) = (mark("footdown"), mark("footup"));
        let up = if up <= down { up + 1. } else { up };
        let mut flat = 0f64;
        let mut lowest = 0f64;
        for k in 1..10 {
            let ph = down + (up - down) * k as f64 / 10.;
            let w = glb_world_at(&glb, Some("g"), (ph.rem_euclid(1.)) * d);
            let y: Vec<f64> = names.iter().map(|n| w[&marker(n)].0[1]).collect();
            let low = y.iter().cloned().fold(f64::INFINITY, f64::min);
            // The floor of a grounded export is y = 0, as the audit measures it.
            lowest = lowest.max(low.abs());
            // Roll: the edges differ. Pitch: heel and toe differ.
            flat = flat.max((y[1] - y[3]).abs()).max((y[0] - y[2]).abs());
        }
        eprintln!("{foot}: patch {length:.5} long by {width:.5} wide, area {area:.5} m2; lowest marker off the floor by {lowest:.4} m, patch off flat by {flat:.4} m (crossing {crossing:.4})");
        assert!(lowest <= crossing, "{foot}: stance lowest marker {lowest:.4} m above the ground, tolerance {crossing:.4}");
        assert!(flat <= crossing, "{foot}: the patch is off flat by {flat:.4} m, tolerance {crossing:.4}");
    }
}

#[test]
fn authored_motion_is_independent_of_name_and_has_no_hidden_underlay() {
    let temp = scratch("neutral-underlay");
    let r = temp.join("r.json");
    let mut v = bodies::walker("neutral");
    v["expectations"] = json!({});
    let tracks = json!({"bone:head.rotation": [[0,0,0,0],[1,0,15,0],[2,0,0,0]]});
    v["motion"] = json!({"include":["direct","walking","walk","idle","swim","fly","run"],"clips":{
        "direct":{"from":"rest","length":2,"loop":true,"tracks":tracks},
        "walking":{"from":"rest","length":2,"loop":true,"ground":false,"tracks":tracks,"rootMotion":[[0,0,0,0,0],[2,0,0,0.2,0]]},
        "walk":{"from":"rest","length":2,"loop":true,"tracks":tracks},
        "idle":{"from":"rest","length":2,"loop":true,"tracks":tracks},
        "swim":{"from":"rest","length":2,"loop":true,"tracks":tracks},
        "fly":{"from":"rest","length":2,"loop":true,"tracks":tracks},
        "run":{"from":"rest","length":2,"loop":true,"tracks":tracks}}});
    write_json(&r, &v);
    let glb = game(&r, &temp.join("out"), true);
    let j = glb_json(&glb);
    let meta = |name: &str| &j["animations"].as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["extras"]["globberator"];
    assert_eq!(meta("direct")["underlay"], "rest");
    assert_eq!(meta("direct")["supportIntent"], "explicit");
    assert_eq!(meta("direct")["events"], json!([]));
    assert_eq!(meta("direct")["rootMotion"], false);
    assert_eq!(meta("walking")["underlay"], "rest");
    for name in ["walk","idle","swim","fly","run"] {
        assert_eq!(meta(name)["underlay"], "rest");
        assert_eq!(meta(name)["events"],json!([]));
        assert_eq!(meta(name)["rootMotion"],false);
        assert_eq!(meta(name)["grounded"],false);
        for t in [0.,0.5,1.,1.5,2.] {
            let a=glb_world_at(&glb,Some("direct"),t); let b=glb_world_at(&glb,Some(name),t);
            for (key,(pos,basis)) in a { assert_eq!((pos,basis),b[&key],"{name}: {key} at {t}"); }
        }
    }
    assert_eq!(meta("walking")["rootMotion"], true);
    let bind = glb_world_at(&glb, None, 0.);
    let end = glb_world_at(&glb, Some("direct"), 1.);
    for name in ["root","pelvis","chest","fore_paw_L","fore_paw_R","hind_paw_L","hind_paw_R"] {
        for k in 0..3 {
            assert!((bind[name].0[k] - end[name].0[k]).abs() < 1e-6, "{name}");
        }
    }
    assert!((bind["head"].1[0][0] - end["head"].1[0][0]).abs() > 0.01);
    let travel = glb_world_at(&glb, Some("walking"), 2.);
    assert!(travel["root"].0[2].abs() > 0.05);
}

#[test]
fn explicit_root_trajectory_exports_once_and_plays_in_world() {
    let tmp = scratch("explicit-root");
    let recipe = tmp.join("r.json");
    let mut v = bodies::walker("Root trajectory");
    v["expectations"] = json!({});
    v["scale"] = json!({"metersPerUnit":0.4});
    // The cancel control deliberately travels -0.3 along pelvis local Z.
    // Preserve the existing other ranges; scene root motion is separate.
    v["rig"]["constraints"]["pelvis"]["translation"][2][0] = json!(-0.3);
    v["motion"] = json!({"include":["turn","cycle","still","brake","cancel","leap","curve"],"clips":{
        "turn":{"from":"rest","rootMotion":[[0,0,0,0,0],[1,0.015,0.002,-0.02,4],[2,0.03,0.004,-0.04,8]],
            "ops":[{"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":2,"turn":true}]},
        "cycle":{"from":"rest","loop":true,"rootMotion":[[0,0,0,0,0],[0.5,0,0,0.1,5],[1,0,0,0.2,5],[2,0,0,0.4,0]],
            "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,15,0],[2,0,0,0]]}},
        "still":{"from":"rest","length":2,"tracks":{"bone:head.rotation":[[0,0,0,0],[2,0,0,0]]}},
        "brake":{"from":"rest","rootMotion":[[0,0,0,0,0],[1,0,0,0.3,0],[2,0,0,0.3,90]],"ground":false},
        "cancel":{"from":"rest","rootMotion":[[0,0,0,0,0],[1,0,0,0.3,0],[2,0,0,0.3,0]],
            "tracks":{"bone:pelvis.translation":[[0,0,0,0],[1,0,0,-0.3],[2,0,0,-0.3]]},"ground":false},
        "leap":{"from":"rest","rootMotion":[[0,0,0,0,0],[0.3,0,0.4,0.6,0],[0.6,0,0,1.2,0]],"ground":false},
        "curve":{"from":"rest","rootMotion":[[0,0,0,0,0],[0.5,0.3,0,0.6,15],[1,0.8,0,1.1,40],[1.5,1.4,0,1.4,80]],"ground":false}
    }});
    write_json(&recipe,&v);
    let a=game(&recipe,&tmp.join("a"),false);
    let b=game(&recipe,&tmp.join("b"),true);
    for glb in [&a,&b] {
        let j=glb_json(glb);
        let meta=|name:&str| &j["animations"].as_array().unwrap().iter().find(|a|a["name"]==name).unwrap()["extras"]["globberator"];
        assert_eq!(meta("turn")["rootMotion"],true);
        assert_eq!(meta("turn")["authoredRootMotion"],true);
        assert_eq!(meta("still")["rootMotion"],false);
        let rows = meta("turn")["travel"].as_array().unwrap();
        assert_eq!(rows.last().unwrap(), &json!([0.012,0.0016,-0.016,8.0]));
        assert_eq!(meta("cycle")["travel"].as_array().unwrap().last().unwrap(), &json!([0.,0.,0.16,0.]));
        let start=glb_world_at(glb,Some("turn"),0.);
        for i in 0..=120 {
            let t=i as f64/60.;
            let w=glb_world_at(glb,Some("turn"),t);
            let eased = |t: f64| {
                // Equal secants on both segments: tangent 1 at the middle,
                // zero at both endpoints. End value is exact.
                let u=t.fract();
                t.floor() + u*u*(3.-2.*u) + if t<1. { -u*u*(1.-u) } else { u*(1.-u)*(1.-u) }
            };
            // GLB lerps the baked keys, not the cubic itself.
            let e=(eased((i/2) as f64/30.)+eased(((i+1)/2) as f64/30.))*0.5;
            for (k, expect) in [0.006*e,0.0008*e,-0.008*e].iter().enumerate() {
                assert!((w["root"].0[k]-expect).abs()<2e-6,"{} {t}",w["root"].0[k]);
            }
            assert!((w["root"].1[2][0]-(4.*e).to_radians().sin()).abs()<1e-5,"yaw {t}");
            let held=(0..3).map(|k|(w["fore_paw_L"].0[k]-start["fore_paw_L"].0[k]).powi(2)).sum::<f64>().sqrt();
            assert!(held<0.004,"scene hold {held} at {t}");
        }
        let root_z=|name:&str,t:f64| glb_world_at(glb,Some(name),t)["root"].0[2];
        // Reviewer reproduction: a move and stop at 1s, then 90 degree turn.
        let speed=|i: i32| 30.*(root_z("brake",(i+1) as f64/30.)-root_z("brake",i as f64/30.));
        assert!(speed(0).abs()<0.015 && speed(29).abs()<0.015 && speed(30).abs()<1e-6);
        assert!((speed(29)-speed(30)).abs()<0.015);
        eprintln!("brake start {:.6}, last seven {:?}, after {:.6} m/s", speed(0), (23..30).map(speed).collect::<Vec<_>>(), speed(30));
        assert!((root_z("brake",1.)-0.12).abs()<2e-6);
        let pelvis=glb_world_at(glb,Some("cancel"),0.)["pelvis"].0;
        for i in 0..=120 {
            let t=i as f64/60.;
            let p=glb_world_at(glb,Some("cancel"),t)["pelvis"].0;
            assert!((p[2]-pelvis[2]).abs()<2e-6,"matching roots cancel at {t}: {p:?} {pelvis:?}");
            assert!((root_z("cycle",t)-0.08*t).abs()<2e-6,"constant path through interior keys & seam at {t}");
        }
        let seam = [30.*(root_z("cycle",1./30.)-root_z("cycle",0.)),30.*(root_z("cycle",2.)-root_z("cycle",2.-1./30.))];
        eprintln!("cycle seam speeds: {seam:?} m/s");
        assert!((seam[0]-seam[1]).abs()<1e-5);
        // Reviewer leap: the apex is a vertical reversal, not a horizontal stop.
        let leap_speed=|i:i32| 30.*(root_z("leap",(i+1) as f64/30.)-root_z("leap",i as f64/30.));
        let apex = [leap_speed(8),leap_speed(9)];
        eprintln!("leap apex horizontal speeds: {apex:?} m/s");
        assert!(apex.iter().all(|s| *s>0.7) && (apex[0]-apex[1]).abs()<1e-5);
        let leap=glb_world_at(glb,Some("leap"),0.3)["root"].0;
        assert!((leap[1]-0.16).abs()<2e-6 && (leap[2]-0.24).abs()<2e-6);
        // Both horizontal components change slope across two moving keys.
        let curve_speed=|i:i32| {
            let a=glb_world_at(glb,Some("curve"),i as f64/30.)["root"].0;
            let b=glb_world_at(glb,Some("curve"),(i+1) as f64/30.)["root"].0;
            30.*(b[0]-a[0]).hypot(b[2]-a[2])
        };
        for i in [15,30] {
            let adjacent=[curve_speed(i-1),curve_speed(i)];
            eprintln!("curve {i}/30s horizontal speeds: {adjacent:?} m/s");
            assert!(adjacent.iter().all(|v| *v>0.35) && (adjacent[1]-adjacent[0]).abs()<0.08);
        }
        let c0=glb_world_at(glb,Some("cycle"),0.);
        let c1=glb_world_at(glb,Some("cycle"),2.);
        for name in ["root","pelvis","chest","fore_paw_L","fore_paw_R","head"] {
            let delta=(0..3).map(|k|(c1[name].0[k]-c0[name].0[k]-if k==2 {0.16} else {0.}).abs()).fold(0.,f64::max);
            assert!(delta<2e-6,"cycle {name}: {delta}");
        }
    }
    let tools=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let three=std::env::var_os("GB_THREE_DIR").map(PathBuf::from).unwrap_or_else(||tools.clone());
    if three.join("node_modules/three/package.json").exists() {
        let samples=tmp.join("samples.json");
        cli(&["motion","samples",a.to_str().unwrap(),"--out",samples.to_str().unwrap(),"--every","9"]).unwrap();
        let out=tmp.join("three.json");
        let status=std::process::Command::new("node").arg(tools.join("three_motion_parity.mjs")).arg(&three).arg(&a).arg(&samples).arg(&out).status().unwrap();
        let r=read_json(&out);
        assert!(status.success() && r["pass"]==true,"{r}");
    } else { eprintln!("Three.js parity skipped: install pinned npm dependency in rust/tools or set GB_THREE_DIR"); }
}

#[test]
fn explicit_touchdown_phases_plan_and_export_irregular_supports() {
    let tmp = scratch("v7-irregular-touchdowns");
    let input = tmp.join("irregular.json");
    let groups = json!([["hind_L", "middle_R"], ["fore_L", "hind_R"], ["fore_R", "middle_L"]]);
    let gait = |phases: Value, aerial: bool, duty: f64| {
        json!({"groups":groups,"touchdownPhases":phases,"aerial":aerial,"duty":duty,"footRoll":0,"period":0.8,"stride":0.3})
    };
    let recipe = |gait: Value| {
        let mut v = hexapod();
        v["scale"] = json!({"metersPerUnit":0.5});
        v["motion"]["include"] = json!(["irregular"]);
        v["motion"]["clips"]["irregular"] = json!({"supportSchedule":gait});
        write_json(&input, &v);
    };
    // Deliberately unsorted, non-symmetric phases catch the offset sign
    // reversal and accidental sorting/re-normalization to an even schedule.
    let phases = json!([0.12, 0.85, 0.52]);
    recipe(gait(phases.clone(), false, 0.75));
    let p = plan(&input);
    let c = clip(&p, "irregular");
    let g = &c["supportSchedule"];
    for (k, want) in [0.12, 0.85, 0.52].into_iter().enumerate() {
        assert!((g["touchdownPhases"][k].as_f64().unwrap() - want).abs() < 1e-12, "{g}");
    }
    assert_eq!(g["aerialIntervals"], json!([]), "{g}");
    let support = c["schedule"]["supports"].as_array().unwrap();
    for (k, row) in groups.as_array().unwrap().iter().enumerate() {
        for foot in row.as_array().unwrap() {
            let got = support.iter().find(|s| s["limb"] == *foot).unwrap();
            let want = 1. - phases[k].as_f64().unwrap();
            assert!((got["offset"].as_f64().unwrap() - want).abs() < 1e-12, "{got}");
        }
    }
    let glb = game(&input, &tmp.join("b"), true);
    let meta = glb_json(&glb);
    let anim = meta["animations"].as_array().unwrap().iter().find(|a| a["name"] == "irregular").unwrap();
    let events = anim["extras"]["globberator"]["events"].as_array().unwrap();
    let duration = 0.8;
    let cycle_error = |a: f64, b: f64| ((a - b + 0.5).rem_euclid(1.) - 0.5).abs();
    for (k, row) in groups.as_array().unwrap().iter().enumerate() {
        for foot in row.as_array().unwrap() {
            for (kind, want) in [("footdown", phases[k].as_f64().unwrap()), ("footup", (phases[k].as_f64().unwrap() + 0.75).rem_euclid(1.))] {
                let e = events.iter().find(|e| e["foot"] == *foot && e["type"] == kind).unwrap();
                assert!(cycle_error(e["phase"].as_f64().unwrap(), want) <= 1.0/64.0 + 1e-5, "{foot}: {e} expected {want}");
                assert!(cycle_error(e["time"].as_f64().unwrap() / duration, want) <= 1.0/64.0 + 1e-5, "{foot}: {e}");
            }
        }
    }
    let a = audit(&glb, &input);
    let c = a["clips"].as_array().unwrap().iter().find(|c| c["clip"] == "irregular").unwrap();
    // motion audit reports measured root travel, not the requested distance.
    assert!((c["rootTravel"].as_f64().unwrap() - 0.15).abs() < 1e-5, "{c}");
    for (k, row) in groups.as_array().unwrap().iter().enumerate() {
        for foot in row.as_array().unwrap() {
            let w = &c["supports"][foot.as_str().unwrap()]["stanceWindows"][0];
            assert!(cycle_error(w[0].as_f64().unwrap(), phases[k].as_f64().unwrap()) <= 1.0/64.0 + 0.0001, "{foot}: {w}");
            assert!((w[1].as_f64().unwrap() - w[0].as_f64().unwrap() - 0.75).abs() <= 1.0/64.0+0.0001, "{foot}: {w}");
        }
    }
    // Deliberate flight gaps are exact even between sampling points; do not
    // claim the existing support-transfer planner solved flight/landing.
    recipe(gait(phases.clone(), true, 0.26));
    let p = plan(&input);
    let c = clip(&p, "irregular");
    let intervals: Vec<[f64;2]> = serde_json::from_value(c["supportSchedule"]["aerialIntervals"].clone()).unwrap();
    assert_eq!(intervals.len(), 3, "{intervals:?}");
    for (got, want) in intervals.iter().zip([[0.11,0.12],[0.38,0.52],[0.78,0.85]]) {
        assert!((got[0]-want[0]).abs()<1e-12 && (got[1]-want[1]).abs()<1e-12, "{intervals:?}");
    }
    assert!(c["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "motion.aerialScheduleOnly"));
    assert_eq!(c["schedule"]["feasible"], false, "{c}");
    let rejection = || match cli(&["motion", "plan", input.to_str().unwrap()]) {
        Ok(p) => clip(&p, "irregular")["error"].as_str().unwrap_or("").to_owned(),
        Err(e) => format!("{e:#}"),
    };
    recipe(gait(phases, false, 0.26));
    assert!(rejection().contains("leaves 3 interval(s)"));
    for bad in [json!([0.1,0.2]),json!([0.1,0.2,1]),json!([-0.1,0.2,0.3]),json!([0.1,"0.2",0.3]),json!(null)] {
        recipe(gait(bad,true,0.5));
        let err = rejection();
        assert!(err.contains("touchdownPhases"), "{err}");
    }
}
