//! Fixed, supplied calibration only. No pose estimation or video decoding.
use anyhow::{ensure, Result};
use gb_core::math::*;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ProjectionKind { Perspective, Orthographic }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CameraSpec {
    projection: ProjectionKind,
    image_size: [u32;2],
    origin_m: V3,
    right: V3,
    down: V3,
    forward: V3,
    cx: f64,
    cy: f64,
    fx: Option<f64>,
    fy: Option<f64>,
    px_per_m: Option<[f64;2]>,
    #[serde(default = "near")]
    near_m: f64,
}

fn near() -> f64 { 0.0001 }

#[derive(Clone, Copy)]
enum Projection { Perspective([f64;2]), Orthographic([f64;2]) }

pub(super) struct Camera {
    pub name: String,
    image_size: [u32;2],
    origin: V3,
    right: V3,
    down: V3,
    forward: V3,
    center: [f64;2],
    projection: Projection,
    near: f64,
}

impl Camera {
    pub fn read(name: &str, c: &CameraSpec) -> Result<Self> {
        let at = format!("motion fit: cameras.{name}");
        let path=format!("/cameras/{}",gb_core::diagnostic::pointer(name));
        ensure!(!name.is_empty() && c.image_size.iter().all(|&v|(1..=32768).contains(&v)), "{at}.imageSize: give [width,height] in pixels (1..32768)");
        ensure!(super::finite(c.origin_m), "{at}.originM: expected finite recipeWorld metres");
        let axes = [c.right,c.down,c.forward];
        let tol = 1e-5;
        ensure!(axes.iter().all(|&v|super::finite(v) && (len(v)-1.).abs()<=tol)
            && dot(c.right,c.down).abs()<=tol && dot(c.right,c.forward).abs()<=tol && dot(c.down,c.forward).abs()<=tol
            && len(sub(cross(c.right,c.down),c.forward))<=tol,
            gb_core::diagnostic::Diagnostic::error("fit.cameraBasis",name,&path,"camera basis is not right-handed orthonormal",Some(json!({"right":c.right,"down":c.down,"forward":c.forward})),json!({"orthonormal":true,"rightHanded":true,"tolerance":tol})));
        ensure!([c.cx,c.cy].iter().all(|x|x.is_finite() && x.abs()<=1e7), "{at}: cx and cy must be finite pixel coordinates");
        ensure!(c.near_m.is_finite() && (1e-8..=1e4).contains(&c.near_m), "{at}.nearM: expected positive metres in [1e-8,10000]");
        let positive = |x:f64| x.is_finite() && x>0. && x<=1e7;
        let projection = match c.projection {
            ProjectionKind::Perspective => {
                ensure!(c.px_per_m.is_none(), "{at}: perspective uses fx/fy, not pxPerM");
                let (Some(fx),Some(fy))=(c.fx,c.fy) else { anyhow::bail!("{at}: perspective requires pixel fx and fy") };
                ensure!(positive(fx)&&positive(fy), "{at}: fx and fy must be positive finite pixels (at most 1e7)");
                Projection::Perspective([fx,fy])
            }
            ProjectionKind::Orthographic => {
                ensure!(c.fx.is_none() && c.fy.is_none(), gb_core::diagnostic::Diagnostic::error("fit.orthographicIntrinsics",name,&path,"orthographic uses pxPerM instead of fx/fy",Some(json!({"fx":c.fx,"fy":c.fy})),json!({"properties":{"fx":{"not":{}},"fy":{"not":{}}}})));
                let Some(k)=c.px_per_m else { anyhow::bail!("{at}: orthographic requires pxPerM: [x,y]") };
                ensure!(k.into_iter().all(positive), "{at}.pxPerM: expected positive finite pixels per metre (at most 1e7)");
                Projection::Orthographic(k)
            }
        };
        Ok(Self { name:name.to_owned(),image_size:c.image_size,origin:c.origin_m,right:c.right,down:c.down,
            forward:c.forward,center:[c.cx,c.cy],projection,near:c.near_m })
    }

    /// Observations are continuous image coordinates, not NDC. Calibration
    /// stays in pixels even for an observation file using u/W and v/H.
    pub fn pixels(&self, p: [f64;2], normalized: bool) -> Result<V3> {
        let size=self.image_size.map(|n|n as f64);
        let p=if normalized {[p[0]*size[0],p[1]*size[1]]}else{p};
        ensure!(p.into_iter().zip(size).all(|(x,w)|x.is_finite()&&(0.0..=w).contains(&x)),
            gb_core::diagnostic::Diagnostic::error("fit.imageBounds",&self.name,format!("/cameras/{}/imageSize",gb_core::diagnostic::pointer(&self.name)),"observation outside declared image",Some(json!(p)),json!({"prefixItems":[{"minimum":0,"maximum":size[0]},{"minimum":0,"maximum":size[1]}]})));
        Ok([p[0],p[1],0.])
    }

    /// Project recipeWorld metres to continuous image pixels. Invalid depths
    /// are not measurements: a visible target must not disappear from a fit.
    pub fn project(&self, p: V3) -> Result<V3> {
        let d=sub(p,self.origin);
        let (x,y,z)=(dot(d,self.right),dot(d,self.down),dot(d,self.forward));
        ensure!(z.is_finite()&&z>self.near,gb_core::diagnostic::Diagnostic::error("fit.nearPlane",&self.name,format!("/cameras/{}/nearM",gb_core::diagnostic::pointer(&self.name)),"projected point at or behind near plane",Some(json!(z)),json!({"type":"number","exclusiveMinimum":self.near})));
        let (u,v)=match self.projection {
            Projection::Perspective([fx,fy])=>(self.center[0]+fx*x/z,self.center[1]+fy*y/z),
            Projection::Orthographic([px,py])=>(self.center[0]+px*x,self.center[1]+py*y),
        };
        ensure!([u,v].iter().all(|x|x.is_finite()&&x.abs()<=1e12),"motion fit: camera {} projection is nonfinite or numerically unbounded",self.name);
        Ok([u,v,0.])
    }

    pub fn report(&self) -> Value {
        let mut v=json!({"imageSize":self.image_size,"originM":self.origin,
            "right":self.right,"down":self.down,"forward":self.forward,"cx":self.center[0],"cy":self.center[1],"nearM":self.near});
        match self.projection {
            Projection::Perspective([fx,fy])=>{v["projection"]=json!("perspective");v["fx"]=json!(fx);v["fy"]=json!(fy);}
            Projection::Orthographic(k)=>{v["projection"]=json!("orthographic");v["pxPerM"]=json!(k);}
        }
        v
    }
}

pub(super) const CAMERA_FIELDS: &[super::FileField] = &[
    ("projection", "perspective or orthographic."),
    ("imageSize", "[width,height] integer pixels 1–32768."),
    ("originM", "RecipeWorld vec3 metres, finite ±10000."),
    ("right", "Unit right axis; orthonormal with down/forward tolerance 1e-5."),
    ("down", "Unit down axis; right × down = forward."),
    ("forward", "Unit depth axis."),
    ("cx", "Principal centre x pixels, finite ±1e7."),
    ("cy", "Principal centre y pixels, finite ±1e7."),
    ("fx", "Perspective only, positive pixels ≤1e7 (required)."),
    ("fy", "Perspective only, positive pixels ≤1e7 (required)."),
    ("pxPerM", "Orthographic only, [x,y] positive pixels/metre ≤1e7 (required)."),
    ("nearM", "Depth strictly greater than near; 1e-8–10000m, default 0.0001."),
];

#[cfg(test)]
mod file_help_tests {
    use super::*;

    #[test]
    fn help_matches_strict_parser() {
        crate::capture_observations::assert_file_fields::<CameraSpec>(&[CAMERA_FIELDS]);
    }
}
