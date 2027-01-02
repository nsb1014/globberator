//! An authored hinged panel, not a creature preset. The same brief and clip
//! are used with fluid off, and with opposite uniform currents.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json,Value};
use std::path::{Path,PathBuf};

fn panel() -> Value {
    let mut r=gb_tools::ops::new_recipe("Hinged membrane control","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1});
    r["clay"]=json!({"voxel":0.014,"smoothing":2,"weightFalloff":0.012});
    r["spine"].as_array_mut().unwrap().insert(1,json!({"id":"mid","y":0.5,"z":0,"w":0.15,"h":0.15}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1,json!({"name":"carrier","station":"mid"}));
    r["skeleton"]=json!({"joints":[
        {"id":"hinge","parent":"carrier","station":"mid","at":[0.12,0,0],"radius":0.04,"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"rib","parent":"hinge","at":[0.18,0,0],"radius":0.023},
        {"id":"tip","parent":"rib","at":[0.18,0,0],"radius":0.014}
    ]});
    r["parts"]=json!([
        {"uid":"support","part":"volume","mirror":false,"connect":{"mode":"weld","to":"body"},"params":{"anchors":[{"joint":"hinge","at":[-0.03,0,0]},{"joint":"rib"},{"joint":"tip"}],
            "width":[[0,0.05],[0.5,0.035],[1,0.018]],"depth":[[0,0.045],[0.5,0.03],[1,0.018]],"blend":0.02}},
        {"uid":"panel","part":"membrane","mirror":false,"params":{"thickness":0.02,"edge":0.022,"rows":5,"columns":8,
            "rails":[[{"joint":"hinge","at":[0.025,0,0.055]},{"joint":"rib","at":[0,0,0.095]},{"joint":"tip","at":[-0.005,0,0.035]}],
                     [{"joint":"hinge","at":[0.025,0,-0.055]},{"joint":"rib","at":[0,0,-0.095]},{"joint":"tip","at":[-0.005,0,-0.035]}]]}}
    ]);
    // The panel's prescribed carrier pulse moves exactly ±2 cm along Y.
    r["rig"]["constraints"]["pelvis"]=json!({"translation":[[0,0],[-0.02,0.02],[0,0]]});
    r["motion"]=json!({"fps":24,"include":["pulse","still"],"clips":{
        "pulse":{"length":2,"loop":true,"ground":false,"tracks":{"bone:pelvis.translation":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0,0],[1.5,0,-0.02,0],[2,0,0,0]]}},
        "still":{"length":1,"ground":false,"tracks":{"bone:pelvis.translation":[[0,0,0,0],[1,0,0,0]]}}
    }});
    r
}
fn swing(dir:&Path,r:&Value,clip:&str,extra:&[&str])->anyhow::Result<Value> {
    let path=dir.join("input.json");
    write_json(&path,r);let digest0=digest(&path);
    let out=dir.join("out");
    let mut args=vec!["motion","swing",path.to_str().unwrap(),"--clip",clip,"--part","hinge","--freq","5","--damping","0.7","--most","30","--voxel","0.014","--out",out.to_str().unwrap()];
    args.extend(extra);
    let result=cli(&args);
    assert_eq!(digest(&path),digest0);
    result
}
fn vec(v:&Value)->V3 {let row=v.as_array().unwrap();[0,1,2].map(|i|row[i].as_f64().unwrap())}
fn num(v:&Value)->f64 {v.as_f64().unwrap()}
fn near(a:V3,b:V3,eps:f64) {assert!(len(sub(a,b))<eps,"{a:?} != {b:?}");}
fn build_3_lods(path:&Path,out:&Path)->PathBuf {
    let result=cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--voxel","0.014","--lods","3000,1200,500"]).unwrap();
    common::assert_published_integrity(&result);
    let report=read_json(Path::new(result["report"].as_str().unwrap()));
    assert_eq!(report["connections"]["pass"],true,"{}",report["connections"]);
    for connection in report["connections"]["connections"].as_array().unwrap() {
        assert_eq!(connection["pass"],true,"{connection}");
    }
    assert!(report["membranes"][0]["clips"]["pulse"]["faults"].as_array().unwrap().is_empty());
    PathBuf::from(result["glb"].as_str().unwrap())
}
#[test]
fn opposite_currents_give_opposite_editable_bends_and_preserve_authored_motion() {
    let dir=scratch("fluid-swing");
    let r=panel();
    let (up,down,off,plain)=(dir.join("up"),dir.join("down"),dir.join("off"),dir.join("plain"));
    let calc=|d:&Path,flow:&str,density:&str|swing(d,&r,"pulse",&["--medium","water","--in-place","--flow",flow,"--density",density,"--columns","240"]).unwrap();
    let (a,b,z)=(calc(&up,"0,0.7,0","1000"),calc(&down,"0,-0.7,0","1000"),calc(&off,"0,0.7,0","0"));
    let p=swing(&plain,&r,"pulse",&[]).unwrap();
    assert!(p.get("fluid").is_none());
    let read=|d:&Path| read_json(&d.join("out/recipe.json"));
    assert_eq!(read(&off),read(&plain),"zero medium changed ordinary swing");
    assert!(num(&a["pieces"][0]["mostDeg"])>2.0&&num(&a["pieces"][0]["mostDeg"])<15.0);
    assert!(num(&b["pieces"][0]["mostDeg"])>2.0&&num(&b["pieces"][0]["mostDeg"])<15.0);
    assert!(num(&z["pieces"][0]["mostDeg"])<0.2);
    assert_eq!(a["fluid"]["reference"]["grouped"]["links"][0]["members"],json!(["hinge","rib","tip"]));
    for report in [&a,&b,&z] {
        assert_eq!(report["loop"]["settled"],true);
        assert!(num(&report["saved"]["pastLimitDeg"])<0.01);
        let f=&report["fluid"];
        assert!(num(&f["impulseAccountingErrorNs"])<1e-7);
        assert!(num(&f["reference"]["grouped"]["maxForcePartitionErrorN"])<1e-7);
        assert!(num(&f["reference"]["grouped"]["maxMomentPartitionErrorNm"])<1e-7);
        for key in ["reference","candidate"] {
            let q=&f[key];
            for (k,pair) in [("meanN","meanFluidN"),("meanNm","meanFluidNm")] {
                near(add(vec(&q["grouped"]["selectedAboutBodyCom"][k]),vec(&q["grouped"]["prescribedCarrierAboutBodyCom"][k])),vec(&q[pair]),1e-7);
            }
        }
        near(vec(&f["appliedSelectedImpulseNs"]),scale(vec(&f["reference"]["grouped"]["selectedAboutBodyCom"]["meanN"]),2.0),1e-7);
    }
    assert!(num(&a["fluid"]["appliedSelectedImpulseNs"][1])>20.0);
    assert!(num(&b["fluid"]["appliedSelectedImpulseNs"][1])<0.0);
    assert!(num(&a["fluid"]["savedSkin"]["maxDisplacementM"])>0.03);
    let mut candidate=read(&up);
    let original=candidate.clone();
    let undone=candidate["motion"].as_object_mut().unwrap().remove("corrections").unwrap();
    assert_eq!(candidate,r);
    assert_eq!(undone.as_array().unwrap().len(),1);
    let repeat=dir.join("again");
    swing(&repeat,&original,"pulse",&["--medium","water","--in-place","--flow","0,0.7,0","--columns","240"]).unwrap();
    assert_eq!(read(&repeat),original,"same correction ID accumulated another solve");
    let glb=|d:&Path|build_3_lods(&d.join("out/recipe.json"),&d.join("glb"));
    let (g_up,g_down,g_off)=(glb(&up),glb(&down),glb(&off));
    for g in [&g_up,&g_down,&g_off] {
        assert_eq!(glb_json(g)["nodes"].as_array().unwrap().iter().filter(|n|n.get("skin").is_some()&&n.get("mesh").is_some()).count(),3);
        let start=glb_world_at(g,Some("pulse"),0.0);
        let end=glb_world_at(g,Some("pulse"),2.0);
        near(start["tip"].0,end["tip"].0,1e-5);
    }
    // Independent read of the actual serialized joint matrices: compare the
    // rib's movement vs carrier and root, not the solver's requested angle.
    let tip_y=|g:&Path,t:f64| {let w=glb_world_at(g,Some("pulse"),t);w["tip"].0[1]-w["hinge"].0[1]};
    assert!(tip_y(&g_up,0.5)>tip_y(&g_off,0.5)+0.03);
    assert!(tip_y(&g_down,0.5)<tip_y(&g_off,0.5)-0.012);
    for t in glb_clip_times(&g_off,"pulse") {
        let a=glb_world_at(&g_up,Some("pulse"),t);let z=glb_world_at(&g_off,Some("pulse"),t);
        near(a["carrier"].0,z["carrier"].0,1e-6);
        assert!((len(sub(a["tip"].0,a["hinge"].0))-len(sub(z["tip"].0,z["hinge"].0))).abs()<1e-6);
    }
    for t in glb_clip_times(&g_off,"still") {
        let a=glb_world_at(&g_up,Some("still"),t);let z=glb_world_at(&g_off,Some("still"),t);
        for (bone,(p,_)) in &a {near(*p,z[bone].0,1e-7);}
    }
    // Standalone diagnosis on the actual saved candidate agrees with the
    // second measurement rather than accidentally reporting the old skin.
    let saved=up.join("out/recipe.json");
    let measured=cli(&["motion","fluid",saved.to_str().unwrap(),"--clip","pulse","--medium","water","--in-place","--flow","0,0.7,0","--columns","240","--voxel","0.014"]).unwrap();
    near(vec(&measured["meanFluidN"]),vec(&a["fluid"]["candidate"]["meanFluidN"]),1e-7);
    assert!(len(vec(&a["fluid"]["candidateMinusReference"]["meanFluidN"]))>1.0);
}
#[test]
fn fluid_bake_refuses_unsupported_combinations() {
    let mut r=panel();
    let dir=scratch("fluid-swing-invalid");
    let check=|r:&Value,args:&[&str],code:&str,path:&str| {
        let e=swing(&dir,r,"pulse",args).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),(code,path));
    };
    check(&r,&["--flow","0,0.2,0"],"swing.fluidMedium","--medium");
    check(&r,&["--medium","water","--in-place","--hits","body"],"swing.hitsFluid","--hits");
    check(&r,&["--medium","water","--velocity","0,0,1"],"fluid.velocityNeedsInPlace","--velocity");
    r["motion"]["clips"]["pulse"]["ground"]=json!([[0.503,0.507]]);
    check(&r,&["--medium","water","--in-place"],"fluid.grounded","/motion/clips/pulse/ground");
}

#[test]
fn held_fluid_is_refused_before_selection_or_writing() {
    use gb_tools::touches::{fluid, swing};
    let dir = scratch("held-fluid-refusal");
    let path = dir.join("source.json");
    let out = dir.join("out");
    write_json(&path, &panel());
    let original = std::fs::read(&path).unwrap();
    for extra in [vec![], vec!["--part", "hinge"]] {
        let mut args = vec!["motion", "swing", path.to_str().unwrap(), "--clip", "pulse", "--held", "hinge", "--medium", "water", "--density", "0", "--out", out.to_str().unwrap()];
        args.extend(extra);
        let e=cli(&args).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.clone()),("swing.heldFluid","--held",Some(json!(["hinge"]))));
        assert_eq!(d.allowed["maxItems"],0);
    }
    let f = fluid::Args { clip: "pulse".into(), medium: "water".into(), density: Some(0.0),
        normal: None, tangent: None, flow: [0.0; 3], in_place: true, velocity: None,
        from: None, to: None, columns: 240, voxel: None };
    let a = swing::Args { clip: "pulse".into(), parts: vec![], freq: None, damping: None,
        most: None, limp: false, held: vec!["hinge".into()], within: None, id: None, voxel: None,
        hits: vec![], gap: None, friction: None, fluid: Some(f) };
    let e=swing::command(&path,&a,Some(&out)).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("swing.heldFluid","--held",Some(json!(["hinge"]))));
    assert_eq!(d.allowed["maxItems"],0);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!out.exists());
}

#[test]
fn a_one_shot_uses_its_initial_wrench_and_rebuilds_the_saved_clip() {
    let dir=scratch("fluid-one-shot");
    let r=panel();
    let result=swing(&dir,&r,"still",&["--medium","water","--in-place","--flow","0,0.7,0"]).unwrap();
    assert_eq!(result["changed"],true);
    assert!(result["loop"].is_null());
    assert!(result["stillMovingDegPerS"].as_f64().unwrap_or(0.0)<0.2);
    assert!(num(&result["fluid"]["appliedSelectedImpulseNs"][1])>20.0);
    let path=dir.join("out/recipe.json");
    let g=build_3_lods(&path,&dir.join("export"));
    let original=build_3_lods(&dir.join("input.json"),&dir.join("original"));
    // End settling is secondary motion relative to the authored motion,
    // not a requirement to freeze the underlying clip.
    let angle=|g:&Path,t:f64| {
        let w=glb_world_at(g,Some("still"),t);
        let v=sub(w["tip"].0,w["hinge"].0);v[1].atan2(v[0])
    };
    let correction=|t:f64| angle(&g,t)-angle(&original,t);
    let times=glb_clip_times(&g,"still");let last=*times.last().unwrap();let prev=times[times.len()-2];
    assert!(((correction(last)-correction(prev))/(last-prev)).abs().to_degrees()<0.4);
    assert!(correction(last).to_degrees()>2.0);
}

#[test]
fn descendant_has_one_owner_between_nested_dynamic_links() {
    let dir=scratch("fluid-swing-partition");
    let mut r=panel();
    // Unlike the rigid rib in the single-link controls, this separate
    // nested-link partition test explicitly selects a second dynamic hinge.
    r["skeleton"]["joints"][1]["constraint"]=json!({"type":"hinge","axis":[0,0,1],"min":-30,"max":30});
    let source=dir.join("r.json");write_json(&source,&r);
    let call=|parts:&str|cli(&["motion","swing",source.to_str().unwrap(),"--clip","pulse","--part",parts,"--medium","water","--in-place","--flow","0,0.7,0","--freq","5","--damping","0.7","--most","30","--columns","120","--voxel","0.014"]).unwrap();
    let (one,two)=(call("hinge"),call("hinge,rib"));
    let g=&two["fluid"]["reference"]["grouped"];
    assert_eq!(g["links"][0]["members"],json!(["hinge"]));
    assert_eq!(g["links"][1]["members"],json!(["rib","tip"]));
    near(add(vec(&g["links"][0]["meanN"]),vec(&g["links"][1]["meanN"])),vec(&one["fluid"]["reference"]["grouped"]["links"][0]["meanN"]),1e-7);
    near(vec(&one["fluid"]["appliedSelectedImpulseNs"]),vec(&two["fluid"]["appliedSelectedImpulseNs"]),1e-7);
    near(vec(&one["fluid"]["reference"]["grouped"]["prescribedCarrierAboutBodyCom"]["meanN"]),vec(&g["prescribedCarrierAboutBodyCom"]["meanN"]),1e-7);
}
#[test]
fn fluid_swing_uses_a_closed_world_lap_and_refuses_an_unclosed_authored_loop() {
    let dir=scratch("fluid-swing-journey");
    let mut r=panel();
    r["motion"]["include"]=json!(["arc"]);
    // A non-integer turn cannot close a traveling loop, so the authored
    // path validator refuses it before any fluid work. This is no longer
    // representable through an undeclared named rotation clip.
    r["motion"]["clips"]=json!({"arc":{"from":"rest","length":1,"loop":true,"ground":false,
        "rootMotion":[[0,0,0,0,0],[0.5,0.07,0,0.3,30],[1,0.25,0,0.5,60]]}});
    let ask=["--medium","water","--density","1","--flow","0,0.2,0","--columns","48"];
    let e=swing(&dir,&r,"arc",&ask).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("motion.rootLoop","/motion/clips/arc/rootMotion/2"));
    assert_eq!(diag.received,Some(json!([1.0,0.25,0.0,0.5,60.0])));
    // The same turn is legal as a one-shot. A full, closing revolution
    // is legal as a loop; fluid's invariant is the repeating orientation,
    // not zero rotation over the entire period.
    r["motion"]["clips"]["arc"]["loop"]=json!(false);
    let once=swing(&dir,&r,"arc",&ask).unwrap();
    assert_eq!(once["fluid"]["reference"]["travel"]["mode"],"recorded clip journey");
    r["motion"]["clips"]=json!({"arc":{"from":"rest","length":3,"loop":true,"ground":false,
        "rootMotion":[[0,0,0,0,0],[1,0,0,0,120],[2,0,0,0,240],[3,0,0,0,360]]}});
    let closed=swing(&dir,&r,"arc",&ask).unwrap();
    assert_eq!(closed["fluid"]["reference"]["travel"]["mode"],"recorded clip journey");
    assert!(num(&closed["fluid"]["reference"]["pressure"]["mostN"]["magnitude"])>0.01,
        "the closed lap must reach fluid load analysis: {closed}");
    assert!(closed["roundsToRepeat"].as_u64().unwrap()>=2,"{closed}");
}

#[test]
fn still_water_does_not_bend_a_powered_neutral_panel() {
    let dir=scratch("fluid-swing-neutral");
    let mut r=panel();
    r["motion"]["clips"]["still"]=json!({"length":2,"loop":true,"ground":false,"tracks":{}});
    let path=dir.join("r.json");
    let ask=|freq:&str,medium:&[&str]|->Value {
        let mut args=vec!["motion","swing",path.to_str().unwrap(),"--clip","still","--part","hinge","--freq",freq,"--damping","0.1","--most","35","--voxel","0.014"];
        args.extend(medium);cli(&args).unwrap()
    };
    // Exact same static pose, negligible pressure, at both low and high
    // powered tracking stiffness. Neutral buoyancy is not a turn command.
    for body_density in [1000.0,2000.0] {
        r["physics"]=json!({"density":body_density});
        write_json(&path,&r);
        for freq in ["1.5","5"] {
            let n=ask(freq,&["--medium","water","--in-place"]);
            let zero=ask(freq,&["--medium","water","--in-place","--density","0"]);
            let plain=ask(freq,&[]);
            assert!(num(&n["pieces"][0]["mostDeg"])<0.02,"{body_density} kg/m3, {freq} Hz: {}",n["pieces"]);
            assert_eq!(n["changed"],false,"{}",n["pieces"]);
            assert_eq!(zero["pieces"],plain["pieces"]);
            assert_eq!(zero["changed"],plain["changed"]);
            assert!(num(&n["fluid"]["reference"]["pressure"]["mostN"]["magnitude"])<1e-8);
            let b=&n["fluid"]["trackingBuoyancy"]["links"][0];
            let buoy=num(&b["buoyancyN"]);let gravity=num(&b["gravityN"]);
            assert!((buoy/gravity-1000.0/body_density).abs()<1e-10);
            near(vec(&b["massCentreLocalM"]),vec(&b["buoyancyCentreLocalM"]),1e-10);
            near(vec(&n["fluid"]["appliedSelectedImpulseNs"]),[0.0,2.0*buoy,0.0],1e-7);
            assert!(num(&n["fluid"]["impulseAccountingErrorNs"])<1e-7);
            assert_eq!(n["loop"]["settled"],true);
        }
    }
    // The same heavier panel is not held up by a limp motor. Its real
    // effective weight should bend the hinge down to its limit.
    r["motion"]["clips"]["still"]["loop"]=json!(false);
    write_json(&path,&r);
    let out=dir.join("limp");
    let limp=cli(&["motion","swing",path.to_str().unwrap(),"--clip","still","--part","hinge","--limp","--damping","0.7","--most","35","--medium","water","--in-place","--voxel","0.014","--out",out.to_str().unwrap()]).unwrap();
    assert_eq!(limp["fluid"]["trackingBuoyancy"]["mode"],"limp; zero feed-forward");
    assert!(num(&limp["pieces"][0]["mostDeg"])>10.0);
    let baked=read_json(&out.join("recipe.json"));
    let keys=baked["motion"]["corrections"][0]["bones"]["hinge"].as_array().unwrap();
    assert!(keys.iter().any(|k|num(&k[3])< -10.0));
}
