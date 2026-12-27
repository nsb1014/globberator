//! An explicitly authored moving loop ends as it began.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn an_authored_loop_of_any_length_runs_on_through_its_seam() {
    let mut r = gb_tools::ops::new_recipe("looper", "blank").unwrap();
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": [r["spine"][0]["id"], r["spine"][1]["id"], 0.5], "theta": 20},
        "segments": [[0.3, 0, 0], [0.3, 0, 0]], "radii": [0.045, 0.035, 0.03]}]);
    // Exercise the seam at every duration with authored torso motion.
    // The arms stay at bind locally; there is no inherited idle.
    r["rig"]["constraints"]["pelvis"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":20,"twist":[-15,15],
        "translation":[[-0.15,0.15],[-0.05,0.05],[-0.04,0.04]]});
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-20,20],
        "translation":[[-0.20,0.20],[-0.02,0.02],[-0.04,0.04]]});
    let lengths = [1.0, 2.0, 4.0, 7.0];
    let clips: serde_json::Map<_, _> = lengths.iter().map(|&l| (format!("loop{l}"), json!({
        "from":"rest","length":l,"loop":true,"ground":false,
        "tracks":{"bone:pelvis.translation":[[0,0,0,0],[l/4.,0,0.04,0],[l/2.,0,0,0],[3.*l/4.,0,-0.04,0],[l,0,0,0]]}
    }))).collect();
    r["motion"] = json!({"include": clips.keys().collect::<Vec<_>>(), "clips": clips});
    let opts = gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() };
    let glb = GlbAsset::load(&gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &opts).unwrap().glb).unwrap();
    for l in lengths {
        let clip = format!("loop{l}");
        let n = (l * 30.0) as usize;
        let at: Vec<Vec<V3>> = (0..=n).map(|i| glb.joint_transforms(Some(&clip), i as f64 / 30.0).unwrap().iter().map(|j| j.position).collect()).collect();
        let step = |i: usize| (0..at[0].len()).map(|k| len(sub(at[i + 1][k], at[i][k]))).fold(0.0, f64::max);
        let most = (0..n - 1).map(step).fold(0.0, f64::max);
        assert!(step(n - 1) <= 1.5 * most + 1e-5, "{clip} jumps {} at its seam and at most {most} elsewhere", step(n - 1));
        assert!(most > 1e-4, "{clip} must actually move: {most}");
    }
}
