//! Target-free rest observations on generic forms, no animal fixtures or
//! stored geometry. Legacy fixed-target checks remain separate.
mod common;
use common::{blank, cli, limb, read_json, scratch, star, write_json};
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};

fn core() -> Value {
    json!({"format":"globberator.recipe","name":"radial_controls",
        "body":star(5,false),"clay":{"voxel":0.02},"scale":{"metersPerUnit":0.37},
        "limbs":[
            {"uid":"reach","role":"foreleg","mirror":true,"mount":{"socket":"arm_1"},
             "segments":[[0.09,-0.025,0.02],[0.07,0.025,0.01]],"radii":[0.035,0.023,0.014]},
            {"uid":"sweep","role":"foreleg","mirror":true,"mount":{"socket":"arm_2"},
             "segments":[[0.16,-0.045,0.025],[0.12,0.015,0.02]],"radii":[0.04,0.026,0.014]}]})
}

fn vertical() -> Value {
    let mut v=blank(&[[0.25,0.,0.1,0.08],[0.6,0.,0.13,0.1],[1.,0.,0.09,0.08]], &["base","mid","crown"]);
    v["clay"]["voxel"]=json!(0.02);
    v["scale"]=json!({"metersPerUnit":0.37});
    v["limbs"]=json!([limb("brace","arm",json!(["r1","r2",0.3]),60.,0.5,
        json!([[0.1,-0.1,0.01],[0.06,-0.12,0.02]]),json!([0.045,0.03,0.02]))]);
    v
}

fn asset(v: Value) -> gb_rig::Asset {
    gb_rig::assemble(&Recipe::from_value(v).unwrap(),&Default::default()).unwrap()
}

// Canonical recipe/report JSON prints integral floating-point values as
// integers. Compare numerical values, preserving every nonnumeric field.
fn same_measurements(a:&Value,b:&Value) {
    fn numeric(v:&Value)->Value {
        match v {
            Value::Number(n) => json!(n.as_f64().unwrap()),
            Value::Array(a) => Value::Array(a.iter().map(numeric).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k,v)|(k.clone(),numeric(v))).collect()),
            _ => v.clone(),
        }
    }
    assert_eq!(numeric(a),numeric(b));
}

fn verify_observations(a:&gb_rig::Asset,s:&Value) {
    let obs=&s["observations"];
    assert_eq!(obs["units"],"recipe units before export scale");
    let bounds=|p:&[[f64;3]],row:&Value| {
        assert_eq!(row["count"],json!(p.len()));
        if p.is_empty() { assert!(row["bounds"].is_null() && row["span"].is_null()); }
        else {
            let lo:V3=[0,1,2].map(|k|p.iter().map(|v|v[k]).fold(f64::INFINITY,f64::min));
            let hi:V3=[0,1,2].map(|k|p.iter().map(|v|v[k]).fold(f64::NEG_INFINITY,f64::max));
            assert_eq!(row["bounds"],json!({"min":lo,"max":hi}));
            assert_eq!(row["span"],json!(sub(hi,lo)));
        }
    };
    let p:Vec<V3>=a.positions.chunks_exact(3).map(|p|[p[0],p[1],p[2]].map(|x|x as f64)).collect();
    bounds(&p,&obs["whole"]);
    assert_eq!(obs["regions"].as_object().unwrap().len(),a.regions.len());
    for (i,id) in a.regions.iter().enumerate() {
        let points:Vec<_>=p.iter().zip(&a.region).filter_map(|(p,&r)|(r as usize==i).then_some(*p)).collect();
        bounds(&points,&obs["regions"][id]);
    }
    assert_eq!(obs["unassignedVertices"],0);
    assert_eq!(obs["limbs"].as_object().unwrap().len(),a.layout.limbs.len());
    for (id,l) in &a.layout.limbs {
        let row=&obs["limbs"][id];
        let joints:Vec<_>=l.bones.iter().map(|b| a.bone(b).unwrap().rest).collect();
        let segments:Vec<_>=joints.windows(2).map(|w|len(sub(w[1],w[0]))).collect();
        assert_eq!(row["jointNames"],json!(l.bones));
        assert_eq!(row["jointPoints"],json!(joints));
        assert_eq!(row["segmentLengths"],json!(segments));
        assert_eq!(row["chainLength"],json!(segments.iter().sum::<f64>()));
        assert_eq!(row["endToEnd"],json!(len(sub(*joints.last().unwrap(),joints[0]))));
        bounds(&joints,&row["jointBounds"]);
    }
}

#[test]
fn observations_use_actual_regions_and_instance_pivots_without_trunk_normalization() {
    let mut v=core();
    let initial=asset(v.clone());
    assert!(initial.layout.spine.is_none());
    let mut pivot=initial.bone("reach_0_L").unwrap().rest;
    pivot[1]-=initial.ground;
    pivot[2]+=0.021;
    v["rig"]["pivots"]["reach_0_L"]=json!(pivot);
    let a=asset(v.clone());
    let measured=gb_tools::diag::proportions(&a);
    verify_observations(&a,&measured);
    let row=&measured["observations"]["limbs"];
    for id in ["reach_L","reach_R","sweep_L","sweep_R"] { assert!(row.get(id).is_some(),"{row}"); }
    assert!(row["sweep_L"]["chainLength"].as_f64().unwrap() > row["reach_L"]["chainLength"].as_f64().unwrap()+0.08);
    assert_ne!(row["reach_L"]["chainLength"],gb_tools::diag::proportions(&initial)["observations"]["limbs"]["reach_L"]["chainLength"]);
    assert!(measured["ratios"].get("foreleg_length").is_none());
    assert_eq!(measured["unavailableRatios"]["foreleg_length"]["instances"],json!(["reach_L","sweep_L"]));
    let mut r=Recipe::from_value(v.clone()).unwrap();
    r.0["anatomy"]=json!({"checks":[{"name":"old ambiguous alias","metric":"ratio","key":"foreleg_length","target":1.,"tolerance":0.1,"source":"brief","confidence":"design"}]});
    let err=gb_tools::anatomy::validate(&r,&a).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("anatomy.unavailableRatio","/anatomy/checks/0/key"));
    assert_eq!(d.received,Some(json!("foreleg_length")));
    let available:Vec<_>=measured["ratios"].as_object().unwrap().iter().filter(|(_,v)|v["ratio"].as_f64().is_some()).map(|(name,_)|name.as_str()).collect();
    assert_eq!(d.allowed["enum"],json!(available));
    assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("foreleg_length")));

    // Removing one role instance preserves the historical alias on the
    // single mirrored pair; no conversion to actual-pivot observations.
    v["limbs"].as_array_mut().unwrap().pop();
    let a=asset(v);
    let p=gb_tools::diag::proportions(&a);
    let l=&a.layout.limbs.iter().find(|(k,_)|k=="reach_L").unwrap().1;
    let legacy=l.joints.windows(2).map(|w|len(sub(w[1],w[0]))).sum::<f64>();
    let baseline=p["legacyBaseline"]["span"].as_f64().unwrap();
    assert_eq!(p["ratios"]["foreleg_length"]["ratio"],json!(round_dp(legacy/baseline,4)));
    // A missing trunk must not remove generic data; a zero Z denominator
    // must not manufacture a ratio from epsilon.
    let mut no_trunk=a.clone(); no_trunk.layout.trunk.names.clear();
    let no=gb_tools::diag::proportions(&no_trunk);
    assert_eq!(no["observations"],p["observations"]);
    assert!(no["bodyLength"].is_null());
    let mut zero_z=a.clone();
    for p in zero_z.positions.chunks_exact_mut(3) { p[2]=0.; }
    let no=gb_tools::diag::proportions(&zero_z);
    assert!(no["bodyLength"].is_null() && no["ratios"]["body_depth"]["ratio"].is_null());
    assert_eq!(no["legacyBaseline"]["unavailable"],"zero trunk Z extent");
    verify_observations(&zero_z,&no);
}

#[test]
fn standalone_and_export_share_unscaled_observations_and_pin_only_explicit_targets() {
    let tmp=scratch("rest-proportions");
    for (name,v) in [("vertical",vertical()),("core",core())] {
        let a=asset(v.clone());
        let expected=gb_tools::diag::proportions(&a);
        verify_observations(&a,&expected);
        if name=="vertical" {
            let s=&expected["observations"]["whole"]["span"];
            assert!(s[1].as_f64().unwrap()>s[2].as_f64().unwrap()*2.);
        }
        let path=tmp.join(format!("{name}.json")); write_json(&path,&v);
        let standalone=cli(&["anatomy","validate",path.to_str().unwrap()]).unwrap();
        assert_eq!(standalone["configured"],false);
        for key in ["checks","pass","cost"] { assert!(standalone.get(key).is_none(), "{standalone}"); }
        same_measurements(&standalone["proportions"],&expected);
        let out=tmp.join(format!("{name}-build"));
        let res=cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--no-anim","--lods","3000","--texture","64"]).unwrap();
        let report=read_json(&std::path::Path::new(res["glb"].as_str().unwrap()).with_extension("report.json"));
        assert_eq!(report["metersPerUnit"],json!(0.37));
        same_measurements(&report["restProportions"],&expected);
        assert!(res.get("diagnostics").is_none() && res.get("observationsInReport").is_none());
        assert!(res["report"].is_string());
        assert!(report.get("gates").is_none() && report.get("diagnostics").is_none());
        assert!(report["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
        // A deliberate legacy lock on a well-defined baseline still has
        // authority. Also make an exact joint-pair lock on the actual rig.
        let ratio=expected["ratios"]["body_depth"]["ratio"].as_f64().unwrap();
        let (_,l)=&a.layout.limbs[0];
        let first=&l.bones[0]; let last=l.bones.last().unwrap();
        let distance=len(sub(a.bone(last).unwrap().rest,a.bone(first).unwrap().rest));
        let check=|target:f64,label:&str| {
            let mut v=v.clone();
            v["anatomy"]=json!({"checks":[
                {"name":"fixed depth","metric":"ratio","key":"body_depth","target":target,"tolerance":0.00001,"source":"design","confidence":"design"},
                {"name":"fixed joint span","metric":"distance","bones":[first,last],"target":distance,"tolerance":0.00001,"source":"design","confidence":"design"}]});
            write_json(&path,&v);
            let obs=cli(&["anatomy","validate",path.to_str().unwrap()]).unwrap();
            same_measurements(&obs["proportions"],&expected);
            let out=tmp.join(format!("{name}-{label}"));
            let r=Recipe::from_value(v.clone()).unwrap();
            let opts=gb_tools::BuildOptions {anim:false,triangles:vec![3000],texture:64,..Default::default()};
            let raw=gb_tools::build_asset(&r,&opts).unwrap();
            let report=&raw.report;
            same_measurements(&report["restProportions"],&expected);
            same_measurements(&report["anatomy"]["checks"],&obs["checks"]);
            assert!(obs.get("pass").is_none() && obs.get("cost").is_none());
            let required=obs["checks"].as_array().unwrap().iter().all(|r| r["required"]!=true || r["pass"]==true);
            assert_eq!(report["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty),required);
            assert_eq!(obs["checks"][1]["pass"],true);
            let published=cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--no-anim","--lods","3000","--texture","64"]).unwrap();
            assert!(std::path::Path::new(published["glb"].as_str().unwrap()).is_file());
            let saved=read_json(std::path::Path::new(published["report"].as_str().unwrap()));
            same_measurements(&saved["restProportions"],&expected);
            same_measurements(&saved["anatomy"]["checks"],&obs["checks"]);
            assert_eq!(saved["authoredContracts"]["violations"],report["authoredContracts"]["violations"]);
            if !required {
                let violations=saved["authoredContracts"]["violations"].as_array().unwrap();
                assert!(violations.iter().any(|v|v["code"]=="anatomy.required" && v.to_string().contains("fixed depth")),"{violations:?}");
            }
            required
        };
        assert!(check(ratio,"pass"));
        assert!(!check(ratio+0.2,"fail"));
    }
}
