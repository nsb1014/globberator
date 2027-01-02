//! #260: a loft frame must have a tangent and a width, rather than silently
//! producing larger clay around a degenerate ring.
mod common;
use serde_json::{json, Value};
use gb_core::Recipe;
use gb_tools::{build_asset, BuildOptions};

fn params(rings: Value) -> Value {
    json!({"blend":0,"shapes":[{"type":"loft","rings":rings}]})
}

fn straight() -> Value { json!([[0,0,0,0.05,0.05],[0,0.5,0,0.05,0.05]]) }

fn recipe(p: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("loft", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.01);
    r["scale"] = json!({"metersPerUnit":1});
    r["parts"] = json!([{"uid":"shaft","part":"prims","mount":{"bind":["r0","r1",0.5],"theta":90,"depth":1,"frame":"world"},
        "surface":"independent","params":p}]);
    r
}

fn with_last(p: [f64;3]) -> Value {
    let mut r = straight();
    r.as_array_mut().unwrap().push(json!([p[0],p[1],p[2],0.05,0.05]));
    r
}

#[test]
fn sideways_ends_and_degenerate_frames_name_the_ring() {
    for (rings, ring, cause) in [
        (with_last([0.0001,0.5,0.]),2,"parallel to across"),
        (with_last([0.02,0.5,0.]),2,"parallel to across"),
        (with_last([0.02,0.500000000001,0.]),2,"parallel to across"),
        (with_last([0.,0.5,0.]),2,"no tangent direction"),
        (json!([[0,0,0,0.05,0.05],[0,0.5,0,0.05,0.05],[0,0,0,0.05,0.05]]),1,"no tangent direction"),
    ] {
        let error = gb_rig::layout(&Recipe::from_value(recipe(params(rings))).unwrap()).err().expect("degenerate loft must be refused");
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.path,format!("/params/shapes/0/rings/{ring}"));assert_eq!(d.code,if cause=="no tangent direction"{"prims.loftTangent"}else{"prims.loftAcross"});assert!(d.received.is_some());
    }
    let mut p = params(straight());
    p["shapes"][0]["across"] = json!([0,0,0]);
    let error = gb_rig::layout(&Recipe::from_value(recipe(p)).unwrap()).err().unwrap();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("prims.loftAcross","/params/shapes/0/rings/0"));
    // A placed frame can collapse a direction even if the authored rings
    // differ. Test the same generator boundary used by tips and parts.
    let mut p = params(straight());
    p["_frame"] = json!([[1,0,0],[0,0,0],[0,0,1]]);
    let e = gb_parts::prims::prims("shaft",1.,"",[0.;3],"host",&p,0.01).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("prims.loftTangent","/params/shapes/0/rings/0"));
}

#[test]
fn straight_bent_and_close_aligned_lofts_export_measured_width() {
    let root = common::scratch("loft-frame-width");
    for (name, rings) in [
        ("straight", straight()), ("close-aligned", with_last([0.,0.5001,0.])),
        ("bend", with_last([0.08,0.64,0.])),
    ] {
        let r = recipe(params(rings));
        let built = build_asset(&Recipe::from_value(r).unwrap(), &BuildOptions {
            anim:false, dense:true, ..Default::default()
        }).unwrap();
        let file = root.join(format!("{name}.glb"));
        std::fs::write(&file, built.glb).unwrap();
        let model = common::glb_skinned(&file);
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for mesh in &model.meshes {
            for (p, region) in mesh.positions.iter().zip(&mesh.regions) {
                if region == "shaft" { lo = lo.min(p[2]); hi = hi.max(p[2]); }
            }
        }
        // Full thickness is 0.10. Allow one voxel on either side of the
        // export, but not the 0.16-thick bulge from a zero width frame.
        assert!((0.08..=0.12).contains(&(hi-lo)), "{name}: z extent {lo}..{hi}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
