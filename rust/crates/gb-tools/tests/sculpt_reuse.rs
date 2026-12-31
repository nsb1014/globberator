//! An untouched surface in the sculpt-fit pass may be reused only before
//! grounding and whole-skin processing. The public supplied-layout entry
//! point deliberately runs both passes, providing an uncached reference.
mod common;
#[path = "common/bodies.rs"]
mod bodies;

use gb_core::Recipe;
use gb_rig::{assemble, assemble_layout, layout, Asset, AssembleOptions, SculptMode};
use serde_json::{json, Value};

fn public_bodies() -> Vec<Value> {
    let radial = json!({
        "format":"globberator.recipe", "name":"radial-reuse", "body":common::star(4,false),
        "clay":{"voxel":0.02}, "parts":[]
    });
    let originals = [
        bodies::walker("walker-reuse"), bodies::flyer("flyer-reuse"),
        bodies::swimmer("swimmer-reuse"), radial
    ];
    originals.into_iter().enumerate().map(|(i, mut r)| {
        // Motion is irrelevant to this geometry comparison, and all of the
        // rigs remain different. No dependency on generated motion presets.
        r["motion"] = json!({"include":[]});
        r["expectations"] = json!({});
        r["scale"] = json!({"metersPerUnit":1});
        r["clay"]["voxel"] = json!(0.02);
        let mount = if i == 3 { json!({"socket":"arm_1"}) } else {
            json!({"bind":["r0","r1",0.7],"theta":25,"depth":1})
        };
        let place = if i == 3 { json!({"joint":"core"}) } else { json!({"station":"r1"}) };
        let parts = r["parts"].as_array_mut().unwrap();
        parts.push(json!({"uid":"keep_shell","part":"blob","mount":mount.clone(),
            "surface":"independent","params":{"bone":true,"radii":[0.085,0.09,0.07],"tone":0.33}}));
        parts.push(json!({"uid":"edit_shell","part":"blob","mirror":true,"mount":mount.clone(),
            "surface":"independent","params":{"bone":true,"radii":[0.08,0.07,0.1],"offset":[0,0.11,0],"tone":0.72}}));
        if i == 2 {
            // A direct mesh occupies an independent slot but not a clay
            // field. Its offsets still follow changes anywhere before it.
            parts.push(json!({"uid":"thin_plate","part":"prims","orient":"surface","surface":"separate",
                "mount":mount,"params":{"shapes":[{"type":"plate","length":0.1,"width":0.08,"thickness":0.005}]}}));
        }
        r["clay"]["detail"] = json!({"keep":{"on":"keep_shell","voxel":0.01}});
        r["sculpt"] = json!({"ops":[
            {"id":"bodyEdit","op":"inflate","frame":place,"mask":{"sphere":[0,0,0]},
             "radius":0.25,"falloff":0.05,"strength":0.025}
        ]});
        if i == 1 || i == 2 {
            // Two further fields are touched by a single paired source op;
            // a later untouched field must still receive the proper offsets.
            r["sculpt"]["ops"].as_array_mut().unwrap().push(json!({
                "id":"pairedEdit","op":"deflate","mirror":"pair","target":"edit_shell",
                "frame":{"joint":"edit_shell"},"mask":{"sphere":[0,0,0]},
                "radius":0.15,"falloff":0.04,"strength":0.012
            }));
        }
        if i == 1 {
            // Use a resolved join name, not an assumed generator bone name.
            let initial=Recipe::from_value(r.clone()).unwrap();
            let l=layout(&initial).unwrap();
            let mut floor=serde_json::Map::new();
            floor.insert(l.join_bones[0].clone(),json!(0.004));
            r["clay"]["joinFloor"]=Value::Object(floor);
        }
        if i == 2 {
            r["skin"] = json!({"transfer":"connected","diffusion":{"iterations":2,"anchor":0.4},
                "paint":[{"op":"smooth","iterations":2}]});
        }
        r
    }).collect()
}

fn without_timing(mut report: Value) -> Value {
    if let Some(o)=report.as_object_mut() { o.shift_remove("timings"); }
    if let Some(o)=report.get_mut("sculpt").and_then(Value::as_object_mut) { o.shift_remove("ms"); }
    report
}

fn floats(a: &[f32], b: &[f32]) -> bool {
    a.len()==b.len() && a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits())
}

fn same_asset(a: &Asset, b: &Asset) {
    assert!(floats(&a.positions,&b.positions),"position bits");
    assert!(floats(&a.normals,&b.normals),"normal bits");
    assert!(floats(&a.colors,&b.colors),"color bits");
    assert!(floats(&a.skin_weight,&b.skin_weight),"weight bits");
    assert!(a.indices==b.indices,"triangle indices");
    assert!(a.skin_index==b.skin_index,"bone indices");
    assert!(a.region==b.region && a.regions==b.regions,"region attribution");
    assert_eq!(a.mesh_start,b.mesh_start);
    assert_eq!(a.ground.to_bits(),b.ground.to_bits());
    assert_eq!(a.bone_index,b.bone_index);
    assert_eq!(a.contacts,b.contacts);
    assert_eq!(a.bones.len(),b.bones.len());
    for (x,y) in a.bones.iter().zip(&b.bones) {
        assert_eq!((&x.name,x.parent,x.rest,x.leaf),(&y.name,y.parent,y.rest,y.leaf));
    }
    assert_eq!(a.shapes.len(),b.shapes.len());
    for (x,y) in a.shapes.iter().zip(&b.shapes) {
        assert_eq!(x.name,y.name);
        assert_eq!(x.moves,y.moves);
        assert_eq!(x.normals,y.normals);
    }
    assert_eq!(without_timing(a.report.clone()),without_timing(b.report.clone()));
    match (&a.unsculpted,&b.unsculpted) {
        (Some(x),Some(y))=>same_asset(x,y),
        (None,None)=>{},
        _=>panic!("different unsculpted reference")
    }
}

fn compare(r: &Recipe, mode: SculptMode) {
    let opts=AssembleOptions{sculpt:mode,..Default::default()};
    let old=assemble_layout(r,&opts,layout(r).unwrap()).unwrap_or_else(|e|panic!("{} reference: {e}",r.name()));
    let reused=assemble(r,&opts).unwrap_or_else(|e|panic!("{} reused: {e}",r.name()));
    same_asset(&old,&reused);
    if mode != SculptMode::Off {
        let applied=reused.report["sculpt"]["applied"].as_array().unwrap();
        assert!(applied.iter().any(|o|o["changed"].as_u64().unwrap_or(0)>0),"{} had no changed clay",r.name());
        assert!(reused.report["finerClay"].as_array().unwrap().len()>0);
        if r.name().starts_with("flyer") || r.name().starts_with("swimmer") {
            let ids:std::collections::BTreeSet<_>=applied.iter().filter(|o|o["changed"].as_u64().unwrap_or(0)>0)
                .map(|o|o["field"].as_u64().unwrap()).collect();
            assert_eq!(ids.len(),3,"pair must change both distinct shells and body");
        }
    }
}

#[test]
fn independent_fields_match_the_two_pass_reference_across_four_unlike_bodies() {
    for r in public_bodies() {
        let r=Recipe::from_value(r).unwrap();
        for mode in [SculptMode::Bounded,SculptMode::Dense] {
            compare(&r,mode);
        }
    }
}

#[test]
fn simultaneous_builds_and_disabled_sculpt_do_not_share_surfaces() {
    let [a,b]=[0usize,3].map(|i|Recipe::from_value(public_bodies().swap_remove(i)).unwrap());
    std::thread::scope(|scope| {
        let left=scope.spawn(||compare(&a,SculptMode::Bounded));
        let right=scope.spawn(||compare(&b,SculptMode::Dense));
        left.join().unwrap(); right.join().unwrap();
    });
    compare(&a,SculptMode::Off);
}

#[test]
fn untouched_sparse_field_matches_reference_with_changed_dense_body() {
    let mut r=public_bodies().swap_remove(0);
    // The two tiny, distant pieces in one field give it over eight million
    // grid cells without millions of surface vertices (the sparse clay path).
    r["parts"].as_array_mut().unwrap().push(json!({
        "uid":"sparse_pair","part":"prims","surface":"independent",
        "mount":{"bind":["r0","r1",0.5],"frame":"world"},
        "params":{"joint":true,"shapes":[
            {"type":"ellipsoid","center":[-2,-2,-2],"radii":[0.08,0.10,0.08]},
            {"type":"ellipsoid","center":[2,2,2],"radii":[0.10,0.08,0.08]}
        ]}
    }));
    let r=Recipe::from_value(r).unwrap();
    let a=assemble(&r,&Default::default()).unwrap();
    let row=a.report["independentSurfaces"].as_array().unwrap().iter().find(|row|row["name"]=="sparse_pair").unwrap();
    let cells=row["grid"].as_array().unwrap().iter().map(|v|v.as_u64().unwrap()).product::<u64>();
    assert!(cells>8_000_000,"fixture must use sparse grid, not merely name it");
    compare(&r,SculptMode::Bounded);
}

#[test]
fn non_sculpted_and_single_field_builds_match_reference() {
    let mut r=public_bodies().swap_remove(0);
    r["sculpt"]=json!({"ops":[]});
    compare(&Recipe::from_value(r.clone()).unwrap(),SculptMode::Off);
    // A continuous single field cannot reuse anything from the first pass.
    r["parts"].as_array_mut().unwrap().retain(|p|p["uid"]!="keep_shell" && p["uid"]!="edit_shell");
    r["clay"]["detail"]=json!({});
    r["sculpt"]=json!({"ops":[{"id":"body","op":"inflate","frame":{"station":"r1"},
        "mask":{"sphere":[0,0,0]},"radius":0.25,"falloff":0.05,"strength":0.025}]});
    let r=Recipe::from_value(r).unwrap();
    let opts=AssembleOptions::default();
    same_asset(&assemble_layout(&r,&opts,layout(&r).unwrap()).unwrap(),&assemble(&r,&opts).unwrap());
}
