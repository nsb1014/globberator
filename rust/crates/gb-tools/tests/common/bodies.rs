//! Three small bodies for tests: legs, wings and fins. Tests change the copy
//! they get to isolate one thing. The Blender tests read the same files.
use serde_json::{json, Value};

fn read(text: &str, name: &str) -> Value {
    let mut v: Value = serde_json::from_str(text).unwrap();
    v["name"] = json!(name);
    v
}

/// Two pairs of legs with paws, a neck, a head and a tail.
pub fn walker(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/walker.json"), name)
}

/// Two pairs of thin wings. The hind pair has springs. Its clip is `flap`.
#[allow(dead_code)]
pub fn flyer(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/flyer.json"), name)
}

/// A flat body with a pair of three-joint fins and a tail. Its clip is `cruise`.
#[allow(dead_code)]
pub fn swimmer(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/swimmer.json"), name)
}

/// The walker with a third pair of legs, a copy of the front pair.
#[allow(dead_code)]
pub fn six_legs(name: &str) -> Value {
    static SIX: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let mut v = SIX.get_or_init(|| {
    let mut v = walker("Six-legged authored fixture");
    let mut middle = v["limbs"][0].clone();
    middle["uid"] = json!("middle");
    middle["mount"]["bind"] = json!(["r3", "r4", 0]);
    v["limbs"].as_array_mut().unwrap().push(middle);
    // The extra two feet have deliberately independent authored targets.
    // This test helper's clocks and distances are explicit fixture inputs.
    let feet=[("hind_L",0.),("middle_R",0.),("fore_L",0.),("hind_R",0.5),("middle_L",0.5),("fore_R",0.5)];
    for (name,length,duty,stride) in [("walk",1.1,0.75,0.16),("trot",0.8,0.62,0.18),("run",0.65,0.55,0.23)] {
        let clip=authored_cycle(&v,&feet,length,duty,[0.,0.,stride],0.062,-0.045,false);
        v["motion"]["clips"][name]=clip;
    }
    v
    }).clone();
    v["name"]=json!(name);
    v
}

/// Explicit test-only trajectories, from a named list of already-authored
/// touchdown times and travel vector. Resolve just the placed terminal and
/// contact coordinates on the test geometry; do not choose timing, stride,
/// phase, support groups, body transfer or motion from the anatomy.
/// The constant scene anchor is repeated at lift and touchdown; the raised
/// passing point and the next explicit anchor close the translated loop.
/// Tests that change the geometry use this helper to keep their actual
/// contact and export assertions on the animal they constructed.
#[allow(dead_code)]
pub fn authored_cycle(
    geometry: &Value, feet: &[(&str, f64)], length: f64, duty: f64,
    travel: [f64;3], lift: f64, crouch: f64, marked: bool,
) -> Value {
    let mut rest = geometry.clone();
    rest["motion"] = json!({"clips":{}});
    rest["expectations"] = json!({});
    let recipe=gb_core::Recipe::from_value(rest).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    authored_cycle_on_asset(&asset,feet,length,duty,travel,lift,crouch,marked)
}

#[allow(dead_code)]
pub fn authored_cycle_on_asset(asset: &gb_rig::Asset, feet: &[(&str,f64)], length: f64,duty:f64,travel:[f64;3],lift:f64,crouch:f64,marked:bool)->Value {
    let mut ops=vec![];
    for &(foot,phase) in feet {
        let terminal=asset.layout.limbs.iter().find(|(key,_)|key==foot).map(|(_,l)|l.bones.last().unwrap().as_str()).unwrap_or(foot);
        let origin=asset.bone(terminal).unwrap().rest;
        let low=asset.contacts.iter().filter(|(key,_)|key==&format!("{foot}.heel")||key==&format!("{foot}.toe")||key==&format!("{foot}.sole"))
            .map(|(_,p)|p[1]).fold(f64::INFINITY,f64::min);
        let floor=if low.is_finite(){low}else{0.};
        let at=|u:f64| {
            let lap=(u-phase+1e-10).floor();
            let p=(u-phase-lap).max(0.);
            let swing=((p-duty)/(1.-duty)).clamp(0.,1.);
            let distance=lap+phase+duty*0.5+swing;
            [origin[0]+distance*travel[0],
             origin[1]-floor+distance*travel[1]+lift*(std::f64::consts::PI*swing).sin(),
             origin[2]+distance*travel[2]]
        };
        let mut times=vec![0.,1.];
        for k in [-1.,0.,1.] {
            for f in [phase+k,phase+k+duty,phase+k+duty+(1.-duty)*0.5] {
                if f>1e-9 && f<1.-1e-9 {times.push(f);}
            }
        }
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a,b|(*a-*b).abs()<1e-10);
        let path:Vec<_>=times.into_iter().map(|u|{let [x,y,z]=at(u);[u*length,x,y,z]}).collect();
        ops.push(json!({"id":format!("path_{foot}"),"op":"hold","limb":foot,"to":"scene",
            "turn":true,"end":length,"at":path}));
        if marked {
            let release=(phase+duty).rem_euclid(1.);
            ops.push(json!({"id":format!("down_{foot}"),"op":"plant","limb":foot,"at":phase*length}));
            ops.push(json!({"id":format!("up_{foot}"),"op":"release","limb":foot,"at":release*length}));
        }
    }
    let mut clip=json!({"from":"rest","length":length,"loop":true,"ground":true,"ops":ops,
        "tracks":{"bone:pelvis.translation":{"interpolation":"continuous","keys":[[0.,0.,crouch,0.],[length,0.,crouch,0.]]}}});
    if travel!=[0.;3] { clip["rootMotion"]=json!([[0.,0.,0.,0.,0.],[length,travel[0],travel[1],travel[2],0.]]); }
    clip
}
