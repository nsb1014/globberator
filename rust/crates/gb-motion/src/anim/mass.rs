//! Volume-weighted mass estimate from the actual assembled asset.
use super::m3::ZERO;
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct MassEstimate {
    pub point: V3,
    pub volume: Option<f64>,
    source: &'static str,
}

impl MassEstimate {
    pub(crate) fn from_asset(asset: &Asset, authored: Option<V3>, hub: V3) -> Self {
        if let Some(point) = authored {
            return Self {
                point,
                volume: None,
                source: "authored",
            };
        }
        // Integrate signed tetrahedra relative to the nearby hub. Fused mesh
        // components contribute according to their enclosed volume.
        let mut volume = 0.;
        let mut moment = ZERO;
        let point = |i: u32| {
            sub(
                [0, 1, 2].map(|k| asset.positions[i as usize * 3 + k] as f64),
                hub,
            )
        };
        for tri in asset.indices.chunks_exact(3) {
            let (a, b, c) = (point(tri[0]), point(tri[1]), point(tri[2]));
            let signed = dot(a, cross(b, c));
            volume += signed;
            moment = add(moment, scale(add(add(a, b), c), signed));
        }
        if volume.abs() < 1e-12 {
            return Self {
                point: hub,
                volume: None,
                source: "inferred from rig hub",
            };
        }
        Self {
            point: add(hub, scale(moment, 0.25 / volume)),
            volume: Some(volume.abs() / 6.),
            source: "inferred uniform density",
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"point":self.point,"volume":self.volume,"source":self.source})
    }
}
