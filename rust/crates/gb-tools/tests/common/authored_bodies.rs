//! Fixtures that resolve authored support paths against an assembled rig.
use super::bodies::walker;
use serde_json::{json, Value};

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
    let asset=fixture_rest_asset(geometry);
    authored_cycle_on_asset(&asset,feet,length,duty,travel,lift,crouch,marked)
}

fn fixture_rest_asset(geometry: &Value) -> gb_rig::Asset {
    let mut rest = geometry.clone();
    rest["motion"] = json!({"clips":{}});
    rest["expectations"] = json!({});
    let recipe=gb_core::Recipe::from_value(rest).unwrap();
    gb_rig::assemble(&recipe,&Default::default()).unwrap()
}

/// For the clearance control, keep the actual limb skin, not the fallback
/// skeletal point that plant/release validate on a leg without a marked foot.
#[allow(dead_code)]
pub fn authored_cycle_on_lowest_limb_skin(
    geometry: &Value, feet: &[(&str, f64)], length: f64, duty: f64,
    travel: [f64;3], lift: f64, crouch: f64, marked: bool,
) -> Value {
    let asset=fixture_rest_asset(geometry);
    authored_cycle_with_points(&asset,feet,length,duty,travel,lift,crouch,marked,lowest_limb_skin)
}

/// The clearance control uses the lowest vertex dominated by any of the
/// limb's bones when no foot marker or terminal contact could be fitted.
/// This is the reviewer-tested skin selection, not the plant-point fallback.
fn lowest_limb_skin(asset: &gb_rig::Asset, foot: &str, terminal: &str) -> Option<[f64; 3]> {
    let marker = |kind: &str| asset.contacts.iter().any(|(k, _)| k == &format!("{foot}.{kind}"));
    if asset.report["fittedContacts"][foot]["state"] != "unavailable"
        || marker("sole") || (marker("heel") && marker("toe")) {
        return contact_point(asset, foot, terminal);
    }
    let (_, limb) = asset.layout.limbs.iter().find(|(name, _)| name == foot)?;
    let bones: Vec<usize> = limb.bones.iter().filter_map(|b| asset.bone_index.get(b).copied()).collect();
    return gb_rig::asset::contact_diagnostic_vertices(&asset.skin_index, &asset.skin_weight, &bones).into_iter()
        .map(|v| [0,1,2].map(|k| asset.positions[3*v+k] as f64)).min_by(|a,b| a[1].total_cmp(&b[1]));
}

/// Match the solved hold point to the same grounded rest-frame sole that
/// contact validation uses. A custom support can declare just heel and toe;
/// its sole is then their XZ midpoint at the lower marker height. Do not
/// confuse a terminal-host mesh proxy with an anatomical heel or toe.
fn contact_point(asset: &gb_rig::Asset, foot: &str, terminal: &str) -> Option<[f64; 3]> {
    let find = |kind: &str| {
        let key = format!("{foot}.{kind}");
        asset.contacts.iter().find(|(k, _)| k == &key).map(|(_, p)| *p)
    };
    if let Some(sole) = find("sole") { return Some(sole); }
    if let (Some(heel), Some(toe)) = (find("heel"), find("toe")) {
        return Some([(heel[0] + toe[0]) * 0.5, heel[1].min(toe[1]), (heel[2] + toe[2]) * 0.5]);
    }
    // Bare terminal-host proxy: select an actual sampled vertex at the
    // reported minimum, never an invented heel/toe coordinate.
    let row = &asset.report["fittedContacts"][foot];
    if row["state"] == "unavailable" {
        // No foot is marked or measured: the point that plant and release check.
        let (_, limb) = asset.layout.limbs.iter().find(|(name, _)| name == foot)?;
        return Some(gb_core::math::add(asset.bone(terminal)?.rest, [0., -limb.resolved["radii"].as_array()?.last()?.as_f64()?, 0.]));
    }
    if row["state"] != "measured" || row["source"] != "terminalHostProxy" { return None; }
    let low = row["minimumSurfaceY"].as_f64()?;
    let (_, limb) = asset.layout.limbs.iter().find(|(name, _)| name == foot)?;
    let origin = asset.bone(terminal)?.rest;
    let (bones, _) = gb_rig::asset::contact_diagnostic_bones(limb, &asset.bones, &asset.bone_index);
    gb_rig::asset::contact_diagnostic_vertices(&asset.skin_index, &asset.skin_weight, &bones)
        .into_iter()
        .map(|v| [asset.positions[3*v] as f64, asset.positions[3*v+1] as f64, asset.positions[3*v+2] as f64])
        .filter(|p| (p[1] - low).abs() <= 1e-9)
        .min_by(|a,b| ((a[0]-origin[0]).hypot(a[2]-origin[2])).total_cmp(&((b[0]-origin[0]).hypot(b[2]-origin[2]))))
}

#[allow(dead_code)]
pub fn authored_cycle_on_asset(asset: &gb_rig::Asset, feet: &[(&str,f64)], length: f64,duty:f64,travel:[f64;3],lift:f64,crouch:f64,marked:bool)->Value {
    authored_cycle_with_points(asset,feet,length,duty,travel,lift,crouch,marked,contact_point)
}

fn authored_cycle_with_points(
    asset: &gb_rig::Asset, feet: &[(&str,f64)], length: f64,duty:f64,travel:[f64;3],lift:f64,crouch:f64,marked:bool,
    resolve_point: fn(&gb_rig::Asset, &str, &str)->Option<[f64;3]>,
)->Value {
    let mut ops=vec![];
    for &(foot,phase) in feet {
        let terminal=asset.layout.limbs.iter().find(|(key,_)|key==foot).map(|(_,l)|l.bones.last().unwrap().as_str()).unwrap_or(foot);
        let origin=asset.bone(terminal).unwrap().rest;
        let contact=resolve_point(asset,foot,terminal);
        if contact.is_none() {
            assert!(!marked, "{foot}: no resolved contact point for the marked authored control");
            eprintln!("{foot}: no resolved contact point; retaining unmarked terminal path");
        }
        let point=contact.unwrap_or(origin);
        let floor=contact.map_or(0.,|p| p[1]);
        let at=|u:f64| {
            let lap=(u-phase+1e-10).floor();
            let p=(u-phase-lap).max(0.);
            let swing=((p-duty)/(1.-duty)).clamp(0.,1.);
            let distance=lap+phase+duty*0.5+swing;
            [point[0]+distance*travel[0],
             point[1]-floor+distance*travel[1]+lift*(std::f64::consts::PI*swing).sin(),
             point[2]+distance*travel[2]]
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
        let mut hold=json!({"id":format!("path_{foot}"),"op":"hold","limb":foot,"to":"scene",
            "turn":true,"end":length,"at":path});
        if let Some(p)=contact { hold["point"]=json!(p); }
        ops.push(hold);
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
