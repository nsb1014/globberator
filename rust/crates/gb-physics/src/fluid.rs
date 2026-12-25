//! Quasi-steady local panel loads in a uniform, unbounded medium, in SI.
//! This is an independent two-sided pressure/friction approximation, not a
//! flow solver. It has no shielding, wake, added mass or airfoil circulation.
use gb_core::math::*;

/// Density (kg/m³), world fluid velocity (m/s), and dimensionless pressure
/// and tangential drag coefficients. The caller supplies illustrative values.
#[derive(Clone, Copy, Debug)]
pub struct Medium { pub density: f64, pub flow: V3, pub normal: f64, pub tangent: f64 }

/// Force and torque about a supplied point, power applied to the body and
/// power relative to the fluid. Drag/transverse are local pressure components
/// summed over panels; buoyancy has neither. Area is actual posed panel area.
#[derive(Clone, Copy, Debug, Default)]
pub struct Load {
    pub force: V3, pub turn: V3, pub drag: V3, pub transverse: V3,
    pub body_power: f64, pub relative_power: f64, pub area: f64,
}
impl Load {
    pub fn plus(self, b: Self) -> Self { Self {
        force: add(self.force, b.force), turn: add(self.turn, b.turn),
        drag: add(self.drag, b.drag), transverse: add(self.transverse, b.transverse),
        body_power: self.body_power + b.body_power, relative_power: self.relative_power + b.relative_power, area: self.area + b.area,
    } }
    pub fn by(self, w: f64) -> Self { Self {
        force: scale(self.force, w), turn: scale(self.turn, w),
        drag: scale(self.drag, w), transverse: scale(self.transverse, w),
        body_power: self.body_power * w, relative_power: self.relative_power * w, area: self.area * w,
    } }
    pub fn finite(self) -> bool {
        self.force.iter().chain(&self.turn).chain(&self.drag).chain(&self.transverse).copied()
            .chain([self.body_power, self.relative_power, self.area]).all(f64::is_finite)
    }
}

/// The load on a posed triangle with centroid velocity v. Signed normal
/// pressure is two-sided (winding invariant), even on an open membrane.
/// Each panel acts independently; nearby panels can double-count flow.
pub fn panel(p: [V3; 3], v: V3, m: Medium, about: V3) -> Load {
    let area_vector = scale(cross(sub(p[1], p[0]), sub(p[2], p[0])), 0.5);
    let area = len(area_vector);
    if area == 0.0 { return Load::default(); }
    let n = scale(area_vector, 1.0 / area);
    let rel = sub(v, m.flow);
    let vn = dot(rel, n);
    let vt = sub(rel, scale(n, vn));
    let k = -0.5 * m.density * area;
    let force = add(scale(n, k * m.normal * vn * vn.abs()), scale(vt, k * m.tangent * len(vt)));
    let drag = scale(norm(rel), dot(force, norm(rel)));
    let at = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
    Load { force, turn: cross(sub(at, about), force), drag, transverse: sub(force, drag),
        body_power: dot(force, v), relative_power: dot(force, rel), area }
}

/// Archimedes' force on a volume known to be fully immersed. The centre and
/// velocity are of that volume, not a free surface or an airfoil.
pub fn buoyancy(density: f64, volume: f64, at: V3, v: V3, about: V3) -> Load {
    let force = [0.0, density * crate::GRAVITY * volume, 0.0];
    Load { force, turn: cross(sub(at, about), force), body_power: dot(force, v), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: V3, b: V3) { assert!(len(sub(a, b)) < 1e-9, "{a:?} != {b:?}"); }
    const M: Medium = Medium {density: 2.0, flow: [0.0; 3], normal: 1.0, tangent: 0.25};
    const P: [V3;3] = [[0.0,0.0,0.0],[2.0,0.0,0.0],[0.0,0.0,1.0]];
    #[test]
    fn a_panel_resists_normal_and_tangential_motion_and_winding_changes_nothing() {
        let u = [2.0, 3.0, 0.0];
        let f = panel(P, u, M, [0.0;3]);
        close(f.force, [-1.0,-9.0,0.0]);
        close(f.turn, cross([2.0/3.0,0.0,1.0/3.0],f.force));
        assert_eq!(f.area, 1.0);
        assert!((f.relative_power + 29.0).abs() < 1e-9);
        assert!((dot(f.transverse,u)).abs() < 1e-9);
        close(add(f.drag,f.transverse),f.force);
        close(panel([P[2],P[1],P[0]],u,M,[0.0;3]).force,f.force);
        close(panel(P,scale(u,-1.0),M,[0.0;3]).force,scale(f.force,-1.0));
        close(panel(P,u,Medium {flow:u,..M},[0.0;3]).force,[0.0;3]);
        // The fluid can do work on a moving body when the current is faster.
        let current = panel(P, u, Medium {flow:scale(u,2.0),..M}, [0.0;3]);
        assert!(current.body_power > 0.0 && current.relative_power < 0.0);
    }
    #[test]
    fn panel_force_scales_with_area_density_and_speed_squared_and_turns_with_the_panel() {
        let u = [0.0,2.0,0.0];
        let f = panel(P,u,M,[0.0;3]);
        close(f.force, [0.0,-4.0,0.0]);
        close(panel(P.map(|p|scale(p,2.0)),u,M,[0.0;3]).force,scale(f.force,4.0));
        close(panel(P,scale(u,2.0),M,[0.0;3]).force,scale(f.force,4.0));
        close(panel(P,u,Medium {density:6.0,..M},[0.0;3]).force,scale(f.force,3.0));
        let q = quat_axis_angle([0.0,0.0,1.0],std::f64::consts::FRAC_PI_2);
        close(panel(P.map(|p|quat_rotate(q,p)),quat_rotate(q,u),M,[0.0;3]).force,quat_rotate(q,f.force));
        // Turning the panel alone edge-on removes normal pressure.
        close(panel(P.map(|p|quat_rotate(q,p)),u,Medium {tangent:0.0,..M},[0.0;3]).force,[0.0;3]);
    }
    #[test]
    fn immersed_volume_has_upward_force_independent_of_velocity() {
        let f = buoyancy(1000.0,0.01,[0.4,0.0,0.0],[0.0,0.2,0.0],[0.0;3]);
        close(f.force,[0.0,98.1,0.0]);
        close(f.turn,[0.0,0.0,39.24]);
        assert!((f.body_power-19.62).abs()<1e-9);
        close(buoyancy(1000.0,0.08,[0.4,0.0,0.0],[0.0;3],[0.0;3]).force,scale(f.force,8.0));
    }
}
