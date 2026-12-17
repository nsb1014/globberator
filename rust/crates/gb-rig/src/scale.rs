//! Resolve recipe dimensions once for both planning and game export.
use crate::Asset;
use anyhow::{anyhow, bail, Result};
use gb_core::{json as j, Recipe};
use serde_json::{json, Value};

pub fn dominant(asset: &Asset, v: usize) -> usize {
    let (mut b, mut w) = (asset.skin_index[4 * v] as usize, asset.skin_weight[4 * v]);
    for k in 1..4 {
        if asset.skin_weight[4 * v + k] > w {
            w = asset.skin_weight[4 * v + k];
            b = asset.skin_index[4 * v + k] as usize;
        }
    }
    b
}

pub fn spine_names(recipe: &Recipe) -> Vec<String> {
    j::arr(recipe.get("rig"), "spine")
        .iter()
        .map(|b| j::s(b, "name").unwrap_or("").to_string())
        .collect()
}

/// Landmark height in creature units: withers | height | length.
pub fn measure(asset: &Asset, what: &str, recipe: &Recipe) -> Result<f64> {
    let (lo, hi) = asset.bounds();
    match what {
        "height" => Ok(hi[1]),
        "length" => Ok(hi[2] - lo[2]),
        "withers" => {
            let spine = spine_names(recipe);
            let fore = recipe
                .limbs()
                .iter()
                .find(|l| j::s(l, "role") == Some("foreleg"));
            let parent = fore
                .and_then(|f| {
                    asset
                        .layout
                        .limbs
                        .iter()
                        .find(|(_, e)| Some(e.uid.as_str()) == j::s(f, "uid"))
                })
                .map(|(_, e)| e.spine_bone.clone());
            let last = parent.and_then(|p| spine.iter().position(|n| *n == p)).ok_or_else(|| anyhow!("scale.measure withers needs a foreleg mounted on the spine; use \"height\" or \"length\" for other body plans"))?;
            let trunk: Vec<usize> = spine[..=last]
                .iter()
                .filter_map(|n| asset.bone_index.get(n).copied())
                .collect();
            let mut top = f64::NEG_INFINITY;
            for v in 0..asset.vertex_count() {
                if trunk.contains(&dominant(asset, v)) {
                    top = top.max(asset.positions[3 * v + 1] as f64);
                }
            }
            Ok(top)
        }
        other => bail!("unknown measure {other}"),
    }
}

pub struct Scale {
    pub meters_per_unit: f64,
    pub source: String,
}

pub fn resolve_scale(asset: &Asset, recipe: &Recipe, over: Option<&Value>) -> Result<Scale> {
    let sc = over.cloned().unwrap_or_else(|| recipe.get("scale").clone());
    if sc.is_null() {
        return Ok(Scale {
            meters_per_unit: 1.0,
            source: "unscaled (1 unit = 1 m)".into(),
        });
    }
    if let Some(m) = j::fo(&sc, "metersPerUnit").filter(|m| *m != 0.0) {
        return Ok(Scale {
            meters_per_unit: m,
            source: "metersPerUnit".into(),
        });
    }
    let what = j::s(&sc, "measure").unwrap_or("withers");
    let units = measure(asset, what, recipe)?;
    let m = j::f(&sc, "meters", 1.0);
    Ok(Scale {
        meters_per_unit: m / units,
        source: format!("{what} = {} m", fmt_num(m)),
    })
}

pub fn fmt_num(x: f64) -> String {
    let v = json!(x);
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        v.to_string()
    }
}
