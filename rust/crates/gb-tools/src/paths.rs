//! `try --paths`: one picture per view of a whole clip. The first pose is
//! solid, later ones are ghosts at equal times, and each named foot, limb end
//! or bone leaves the path it takes.
use crate::render::Source;
use anyhow::Result;
use gb_core::{math::*,diagnostic::Diagnostic};
use gb_motion::Clip;
use gb_render::{render, Camera, Image, Options, Scene};
use gb_rig::Asset;
use serde_json::{json, Value};

/// Seconds between the small dots.
const STEP: f64 = 1.0 / 30.0;
/// Samples of the line from one dot to the next.
const FINE: usize = 4;
/// Told apart by lightness as well as hue, on clay and on the background.
const COLORS: [[u8; 3]; 6] = [[213, 60, 20], [20, 80, 190], [0, 125, 85], [150, 40, 140], [120, 80, 0], [20, 20, 20]];
const EARLIER: [u8; 3] = [255, 255, 255];

/// One followed point: the bone that carries it and where it is at rest. A
/// marker stands off from `foot`, so that a turn about the bone shows.
struct Point { name: String, bone: usize, rest: V3, foot: Option<V3> }

/// Named points, both sides of a pair: a limb's contact with the ground or
/// its far end, a part's or a bone's far end. `NAME:top`, `:side` or `:front`
/// is a marker held off that point.
fn points(asset: &Asset, names: &[String]) -> Result<Vec<Point>> {
    let (heads, tails, owner) = crate::diag::bone_frames(asset);
    // A last bone ends where its skin is farthest from the joint, which need
    // not be the way its parent points.
    let end = |b: usize| {
        if asset.bones.iter().any(|c| c.parent == Some(b)) { return tails[b]; }
        let skin: Vec<(V3, f64)> = (0..owner.len()).filter(|&v| owner[v] == b)
            .map(|v| { let p = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64); (p, len(sub(p, heads[b]))) }).collect();
        let far = skin.iter().map(|x| x.1).fold(0.0, f64::max);
        let tip: Vec<V3> = skin.iter().filter(|x| x.1 >= 0.95 * far).map(|x| x.0).collect();
        if far == 0.0 { tails[b] } else { scale(tip.iter().fold([0.0; 3], |a, &p| add(a, p)), 1.0 / tip.len() as f64) }
    };
    let whole = asset.positions.chunks_exact(3).fold(([f64::MAX; 3], [f64::MIN; 3]), |(a, b), p| ([0, 1, 2].map(|k| a[k].min(p[k] as f64)), [0, 1, 2].map(|k| b[k].max(p[k] as f64))));
    let off = 0.08 * len(sub(whole.1, whole.0));
    let mut out: Vec<Point> = vec![];
    for asked in names {
        let (name, way) = match asked.split_once(':') {
            None => (asked.as_str(), None),
            Some((n, "side")) => (n, Some([1.0, 0.0, 0.0])),
            Some((n, "top")) => (n, Some([0.0, 1.0, 0.0])),
            Some((n, "front")) => (n, Some([0.0, 0.0, 1.0])),
            Some((_, w)) => return Err(Diagnostic::error("paths.marker",asked,"--paths","Unsupported path marker",Some(json!(w)),json!({"enum":["side","top","front"]})).into()),
        };
        let mut found = vec![];
        for (_, l) in &asset.layout.limbs {
            let full = format!("{}{}", l.uid, l.suffix);
            if name != l.uid && name != full { continue; }
            let Some(&bone) = l.tip_bone.as_ref().or(l.bones.last()).and_then(|b| asset.bone_index.get(b)) else { continue };
            let contact = asset.contacts.iter().find(|(k, _)| k.strip_prefix(&full).is_some_and(|r| r.starts_with('.'))).map(|c| c.1);
            found.push((full, bone, contact.unwrap_or_else(|| end(bone))));
        }
        if found.is_empty() {
            for n in [name.to_string(), format!("{name}_L"), format!("{name}_R")] {
                if let Some(&bone) = asset.bone_index.get(&n) { found.push((n, bone, end(bone))); }
            }
        }
        if found.is_empty() {
            let mut limbs: Vec<&str> = asset.layout.limbs.iter().map(|l| l.1.uid.as_str()).collect();
            limbs.dedup();
            return Err(Diagnostic::error("paths.name",name,"--paths","Path name does not resolve to a limb, part or bone",Some(json!(name)),
                json!({"limbs":limbs,"bones":asset.bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})).into());
        }
        for (mut name, bone, mut rest) in found {
            let mut foot = None;
            if let Some(w) = way {
                name = format!("{name}:{}", asked.split_once(':').unwrap().1);
                foot = Some(rest);
                // Outward on the right side is the other way.
                let w = if rest[0] < 0.0 { [-w[0], w[1], w[2]] } else { w };
                rest = add(rest, scale(w, off));
            }
            if out.iter().all(|p| p.name != name) { out.push(Point { name, bone, rest, foot }); }
        }
    }
    if out.len()>COLORS.len(){return Err(Diagnostic::error("paths.count","paths","--paths","Resolved path count exceeds limit",Some(json!({"count":out.len(),"names":out.iter().map(|p|p.name.as_str()).collect::<Vec<_>>()})),json!({"count":{"maximum":COLORS.len()}})).into());}
    Ok(out)
}

/// A turn (and any scale) and a shift.
#[derive(Clone, Copy)]
struct Place([f64; 9], V3);

impl Place {
    fn turn(&self, v: V3) -> V3 { [0, 1, 2].map(|r| self.0[r] * v[0] + self.0[3 + r] * v[1] + self.0[6 + r] * v[2]) }
    fn at(&self, v: V3) -> V3 { add(self.turn(v), self.1) }
    /// `self` after undoing `from`: what holds a bone where it was in `self`.
    fn after_undoing(&self, from: &Place) -> Place {
        let c: [V3; 3] = [0, 1, 2].map(|k| [from.0[3 * k], from.0[3 * k + 1], from.0[3 * k + 2]]);
        let det = dot(c[0], cross(c[1], c[2]));
        let rows = [cross(c[1], c[2]), cross(c[2], c[0]), cross(c[0], c[1])].map(|r| scale(r, 1.0 / det));
        let mut m = [0.0; 9];
        for k in 0..3 { let v = self.turn([rows[0][k], rows[1][k], rows[2][k]]); m[3 * k..3 * k + 3].copy_from_slice(&v); }
        let p = Place(m, [0.0; 3]);
        Place(m, sub(self.1, p.turn(from.1)))
    }
}

/// Match the explicit world journey shown by the renderer.
fn pose(asset: &Asset, clip: &Clip, t: f64) -> (Vec<[f64; 9]>, Vec<V3>) {
    let (mut basis, mut points) = gb_motion::pose_at(asset,Some(clip),t);
    if let Some((q,shift)) = gb_motion::loose::authored_root_at(clip,t) {
        for m in &mut basis {
            for c in m.chunks_exact_mut(3) {
                c.copy_from_slice(&quat_rotate(q,[c[0],c[1],c[2]]));
            }
        }
        for p in &mut points { *p = add(quat_rotate(q,*p),shift); }
    }
    (basis,points)
}

/// Every path of a clip.
pub struct Paths<'a> {
    asset: &'a Asset,
    reference: Option<(&'a gb_motion::environment::Environment,f64)>,
    clip: &'a Clip,
    points: Vec<Point>,
    /// A bone held still, and its place in the first pose drawn.
    held: Option<(usize, Place)>,
    /// When each pose is drawn.
    poses: Vec<f64>,
    times: Vec<f64>,
    at: Vec<Vec<V3>>,
}

impl<'a> Paths<'a> {
    pub fn new(src: &'a Source, clip: &str, names: &[String], held: Option<&str>, poses: Vec<f64>) -> Result<Self> {
        let Source::Asset { asset, clips, scenes, mpu } = src else { return Err(Diagnostic::error("paths.source","paths","--paths","Path review requires a recipe source",Some(json!("glb")),json!({"const":"recipe"})).into()); };
        let clip: &Clip = clips.iter().find(|c| c.name == clip).ok_or_else(||Diagnostic::error("paths.clip","paths","--clip","Unknown clip",Some(json!(clip)),json!({"enum":clips.iter().map(|c|&c.name).collect::<Vec<_>>()})))?;
        let reference=scenes.get(&clip.name).map(|s|(s,*mpu));
        if reference.is_some()&&held.is_some(){return Err(Diagnostic::error("paths.sceneHold","paths","--hold-still","Scene path review uses a shared world frame",held.map(|b|json!(b)),json!({"mustExist":false})).into());}
        let held = held.map(|b| {
            let bone = *asset.bone_index.get(b).ok_or_else(|| Diagnostic::error("paths.holdBone",b,"--hold-still","Unknown hold-still bone",Some(json!(b)),json!({"enum":asset.bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))?;
            let (turn, at) = pose(asset, clip, poses[0]);
            anyhow::Ok((bone, Place(turn[bone], at[bone])))
        }).transpose()?;
        // By the clock, and then the clip's own end.
        let fine = STEP / FINE as f64;
        let mut times: Vec<f64> = (0..).map(|i| i as f64 * fine).take_while(|t| *t < clip.duration - 1e-6).collect();
        times.push(clip.duration);
        let mut p = Paths { asset, reference, clip, points: points(asset, names)?, held, poses, times, at: vec![] };
        let steps: Vec<Vec<V3>> = p.times.iter().map(|&t| p.places(t, |q| q.rest)).collect::<Result<_>>()?;
        p.at = (0..p.points.len()).map(|k| steps.iter().map(|s| s[k]).collect()).collect();
        Ok(p)
    }

    /// What moves the creature at `t` so that the held bone stays put.
    fn hold(&self, turn: &[[f64; 9]], at: &[V3]) -> Option<Place> {
        self.held.as_ref().map(|(b, first)| first.after_undoing(&Place(turn[*b], at[*b])))
    }

    // Undo the in-place view transform for scene paths. Baked travel is
    // already in the pose and has an identity view transform.
    fn world(&self,t:f64)->Result<(Quat,V3)>{
        if self.reference.is_none(){return Ok((QID,[0.;3]));}
        let (q,p)=crate::environment::frame(&self.clip.report,t,self.clip.duration)?;
        let inv=quat_conj(q);
        Ok((inv,quat_rotate(inv,scale(p,-1.))))
    }

    fn places(&self, t: f64, of: impl Fn(&Point) -> V3) -> Result<Vec<V3>> {
        let (turn, at) = pose(self.asset, self.clip, t);
        let hold = self.hold(&turn, &at);
        let (r,v)=self.world(t)?;
        Ok(self.points.iter().map(|p| {
            let q = Place(turn[p.bone], at[p.bone]).at(sub(of(p), self.asset.bones[p.bone].rest));
            let q=hold.map_or(q, |h| h.at(q));
            if self.reference.is_some(){add(quat_rotate(r,q),v)} else {q}
        }).collect())
    }

    fn scene(&self, t: f64) -> Result<Scene> {
        let mut s = gb_render::from_asset(self.asset, Some(self.clip), t, None)?;
        let (turn, at) = pose(self.asset, self.clip, t);
        if let Some(h) = self.hold(&turn, &at) {
            let each = |v: &mut Vec<f32>, f: &dyn Fn(V3) -> V3| for p in v.chunks_exact_mut(3) { p.copy_from_slice(&f([p[0], p[1], p[2]].map(f64::from)).map(|x| x as f32)); };
            for m in &mut s.meshes { each(&mut m.positions, &|p| h.at(p)); each(&mut m.normals, &|n| norm(h.turn(n))); }
        }
        if self.reference.is_some(){
            let (q,p)=self.world(t)?;
            for m in &mut s.meshes {
                for a in m.positions.chunks_exact_mut(3){let v=[a[0],a[1],a[2]].map(f64::from);a.copy_from_slice(&add(quat_rotate(q,v),p).map(|x|x as f32));}
                for a in m.normals.chunks_exact_mut(3){let v=[a[0],a[1],a[2]].map(f64::from);a.copy_from_slice(&quat_rotate(q,v).map(|x|x as f32));}
            }
        }
        Ok(s)
    }

    /// Reference geometry is solid only at the first sampled time. The
    /// later reference poses are labelled markers, not extra opaque boxes.
    fn reference_meshes(&self,t:f64)->Vec<gb_render::RenderMesh>{
        self.reference.map_or_else(Vec::new,|(e,u)|e.objects.values().map(|o|crate::environment::mesh(o,t,(QID,[0.;3]),1./u)).collect())
    }
    fn draw_reference(&self,img:&mut Image,cam:&Camera){
        if let Some((e,u))=self.reference {
            let c=[32,79,98];
            img.text(6,img.h.saturating_sub(26),&format!("scene solid at {:.2}s",self.poses[0]),1,c);
            let mut occupied=Vec::<(usize,usize,usize,usize)>::new();
            for (name,o) in &e.objects{
                let first=o.pose(self.poses[0]);
                let mut named=false;
                for (i,&t) in self.poses.iter().enumerate() {
                    let (r,p)=o.pose(t);
                    if i>0 && (r,p)==first{continue;}
                    let p=scale(p,1./u);
                    // Small fixed-size local-axis marks show rotation too.
                    let step=0.025*len(sub(cam.eye,cam.target));
                    for a in [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]] {crate::motion_diagnose::polyline(img,cam,&[p,add(p,scale(quat_rotate(r,a),step))],c);}
                    let Some((x,y))=crate::motion_diagnose::dot_at(img,cam,p,2,c) else {continue};
                    if x<0 || y<0 || x as usize>=img.w || y as usize>=img.h {continue;}
                    // Match the creature's pose numbers, putting the name on
                    // the first visible marker with room for its label.
                    let n=i+1;
                    let label=if named {n.to_string()} else {format!("{n} {name}")};
                    let (x,y)=(x as usize,y as usize);
                    let w=label.chars().count()*6;
                    let Some(left)=x.checked_add(4).filter(|a|a.saturating_add(w)<=img.w).or_else(||x.checked_sub(w+4)) else {continue};
                    let Some(top)=Some(y).filter(|a|a.saturating_add(7)<=img.h.saturating_sub(26)).or_else(||y.checked_sub(10).filter(|a|a.saturating_add(7)<=img.h.saturating_sub(26))) else {continue};
                    let (right,bottom)=(left+w,top+7);
                    if occupied.iter().any(|&(a,b,d,e)|left<d+3&&a<right+3&&top<e+3&&b<bottom+3){continue;}
                    img.text(left,top,&label,1,c);
                    occupied.push((left,top,right,bottom));
                    named=true;
                }
            }
        }
    }

    /// How far each point ranges, and when it is fastest.
    pub fn report(&self) -> Value {
        let round = |x: f64| (1e4 * x).round() / 1e4;
        Value::Object(self.points.iter().zip(&self.at).map(|(point, p)| {
            let size = [0, 1, 2].map(|k| round(p.iter().map(|q| q[k]).fold(f64::MIN, f64::max) - p.iter().map(|q| q[k]).fold(f64::MAX, f64::min)));
            let speed = |i: usize| len(sub(p[i + 1], p[i])) / (self.times[i + 1] - self.times[i]);
            let top = (0..p.len() - 1).max_by(|&a, &b| speed(a).total_cmp(&speed(b)).then(b.cmp(&a))).unwrap();
            // Points ride on a bone; the skin around one can also stretch.
            (point.name.clone(), json!({"on": self.asset.bones[point.bone].name, "size": size, "length": round(p.windows(2).map(|w| len(sub(w[1], w[0]))).sum()),
                "fastest": {"at": round(0.5 * (self.times[top] + self.times[top + 1])), "speed": round(speed(top))}}))
        }).collect())
    }

    fn draw(&self, img: &mut Image, cam: &Camera, color: Option<[u8; 3]>) -> Result<()> {
        for (k, path) in self.at.iter().enumerate() {
            let c = color.unwrap_or(COLORS[k]);
            crate::motion_diagnose::polyline(img, cam, path, c);
            for &p in path[..path.len() - 1].iter().step_by(FINE) { crate::motion_diagnose::dot_at(img, cam, p, 2, c); }
        }
        // Where each point is in each drawn pose, numbered in order. A number
        // that would land on the last one is left out.
        let mut last = vec![None::<(i64, i64)>; self.points.len()];
        for (n, &t) in self.poses.iter().enumerate() {
            let (tips, feet) = (self.places(t, |p| p.rest)?, self.places(t, |p| p.foot.unwrap_or(p.rest))?);
            for (k, last) in last.iter_mut().enumerate() {
                let c = color.unwrap_or(COLORS[k]);
                if self.points[k].foot.is_some() { crate::motion_diagnose::polyline(img, cam, &[feet[k], tips[k]], c); }
                let Some((x, y)) = crate::motion_diagnose::dot_at(img, cam, tips[k], 4, c) else { continue };
                if color.is_none() && x >= 0 && y >= 10 && last.is_none_or(|(a, b)| (x - a).abs() > 10 || (y - b).abs() > 10) {
                    *last = Some((x, y));
                    img.text(x as usize + 6, y as usize - 10, &(n + 1).to_string(), 1, c);
                }
            }
        }
        Ok(())
    }

    /// The box around every drawn pose and path, for a camera that keeps all
    /// of it in the picture.
    pub fn bounds(&self) -> Result<(V3, V3)> {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        let mut take = |a: V3, b: V3| for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); };
        for &t in &self.poses { let (a, b) = self.scene(t)?.bounds(); take(a, b); }
        for &p in self.at.iter().flatten() { take(p, p); }
        drop(take);
        if self.reference.is_some(){
            // Don't frame a giant floor or distant reference as a creature.
            let (body_lo,body_hi)=(lo,hi);
            let room=0.5*(0..3).map(|k|body_hi[k]-body_lo[k]).fold(0.,f64::max);
            for &t in &self.poses {
                for m in self.reference_meshes(t) {
                    let (a,b)=Scene{meshes:vec![m],joints:vec![]}.bounds();
                    if (0..3).all(|k|a[k]<=body_hi[k]+room&&b[k]>=body_lo[k]-room){
                        for k in 0..3{lo[k]=lo[k].min(a[k].max(body_lo[k]-room));hi[k]=hi[k].max(b[k].min(body_hi[k]+room));}
                    }
                }
            }
        }
        Ok((lo, hi))
    }

    /// The poses alone, and the same with the paths over them. `earlier` is
    /// the version before an edit, drawn in white below.
    pub fn picture(&self, earlier: Option<&Paths>, cam: &Camera, w: usize, h: usize) -> Result<(Image, Image)> {
        let opts = Options { width: w, height: h, ground:self.reference.is_none(), ..Default::default() };
        let bare = Options { shadows: false, ..opts.clone() };
        let empty = render(&[], cam, &opts);
        let first = self.scene(self.poses[0])?;
        let mut creature_only=self.reference.map(|_|render(&first.meshes,cam,&opts));
        let mut img = if self.reference.is_some(){
            let mut display=first.meshes.clone();
            for mut m in self.reference_meshes(self.poses[0]) {crate::environment::crop(&mut m,cam);display.push(m);}
            render(&display,cam,&opts)
        } else {render(&first.meshes,cam,&opts)};
        // Later poses show faintly where the first one covers them, so that it stays readable.
        let solid: Vec<bool> = render(&first.meshes, cam, &bare).px.iter().zip(&empty.px).map(|(a, b)| a != b).collect();
        let mut later = self.poses[1..].to_vec();
        later.dedup();
        for &t in later.iter().rev() {
            let ghost = render(&self.scene(t)?.meshes, cam, &bare);
            for (i, p) in ghost.px.iter().enumerate() {
                if *p == empty.px[i] { continue; }
                let show = if solid[i] { 0.12 } else { 0.35 };
                for k in 0..3 {
                    img.px[i][k] = (img.px[i][k] as f64 * (1.0 - show) + p[k] as f64 * show).round() as u8;
                    if let Some(q)=&mut creature_only{q.px[i][k]=(q.px[i][k] as f64*(1.-show)+p[k] as f64*show).round() as u8;}
                }
            }
        }
        let poses = creature_only.unwrap_or_else(||img.clone());
        self.draw_reference(&mut img,cam);
        if let Some(e) = earlier { e.draw(&mut img, cam, Some(EARLIER))?; }
        self.draw(&mut img, cam, None)?;
        let mut x = 6;
        for (k, p) in self.points.iter().enumerate() { img.text(x, h.saturating_sub(14), &p.name, 1, COLORS[k]); x += 6 * p.name.len() + 14; }
        Ok((poses, img))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scene_paths_share_world_frame_and_keep_reference_out_of_ghosts(){
        let mut r=crate::bodies::walker("scene_path");
        r["motion"]["include"]=json!(["step"]);
        r["motion"]["clips"]=json!({"step":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{},
            "rootMotion":[[0,0,0,0,0],[1,0,0,0.4,0]],
            "scene":{"objects":{"floor":{"shape":{"type":"box","size":[20.,0.2,20.]},"keys":[{"time":0,"position":[0,-0.1,0]}]},
            "post":{"shape":{"type":"box","size":[0.1,0.8,0.1]},"keys":[{"time":0,"position":[0.3,0.3,0]},{"time":1,"position":[0.4,0.3,0.2],"rotation":[0,45,0]}]}}}}});
        let recipe=gb_core::Recipe::from_value(r).unwrap();
        let src=Source::from_recipe(&recipe,Some(0.03),true).unwrap();
        let paths=Paths::new(&src,"step",&["fore".into()],None,vec![0.,0.5,1.]).unwrap();
        assert!(Paths::new(&src,"step",&["fore".into()],Some("chest"),vec![0.,1.]).is_err());
        for t in [0.,1.] {
            assert_eq!(paths.scene(t).unwrap().meshes.len()+2,src.scene(Some("step"),t,None).unwrap().meshes.len());
            assert_eq!(paths.reference_meshes(t).len(),2);
        }
        let (lo,hi)=paths.bounds().unwrap();
        assert!(len(sub(hi,lo))<10.);
        let camera=gb_render::camera_for("side",lo,hi,None,None,1.5);
        let (plain,marked)=paths.picture(None,&camera,240,160).unwrap();
        assert_ne!(plain.png(),marked.png());
    }

    #[test]
    fn moving_reference_is_named_once_at_first_visible_pose(){
        let mut r=crate::bodies::walker("scene_labels");
        r["scale"]=json!({"metersPerUnit":1.});
        r["motion"]=json!({"include":["step"],"clips":{"step":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{},
            "scene":{"objects":{"lift":{"shape":{"type":"box","size":[0.1,0.1,0.1]},"keys":[
                {"time":0,"position":[0,0,2.]},{"time":0.25,"position":[0,0,0.4]},
                {"time":0.5,"position":[0,0,0.41]},{"time":1,"position":[0,0,-0.4]}]}}}}}});
        let recipe=gb_core::Recipe::from_value(r).unwrap();
        let src=Source::from_recipe(&recipe,Some(0.03),true).unwrap();
        let paths=Paths::new(&src,"step",&["fore".into()],None,vec![0.,0.25,0.5,1.]).unwrap();
        let cam=Camera{eye:[3.,0.,0.],target:[0.;3],fov_deg:30.,near:0.01,far:30.};
        let c=[32,79,98];let bg=[255;3];
        let mut image=Image::new(360,240,bg);
        paths.draw_reference(&mut image,&cam);
        // Check the actual bitmap, not only the positions of the markers.
        // Pose 1 is offscreen; 3 is crowded against 2 and is left unlabelled.
        let mut scratch=Image::new(image.w,image.h,bg);
        let (x,y)=crate::motion_diagnose::dot_at(&mut scratch,&cam,[0.,0.,0.4],2,c).unwrap();
        let (x4,y4)=crate::motion_diagnose::dot_at(&mut scratch,&cam,[0.,0.,-0.4],2,c).unwrap();
        let mut expected=Image::new(36,7,bg);expected.text(0,0,"2 lift",1,c);
        assert!((0..7).all(|j|(0..36).all(|i|image.get(x as usize+4+i,y as usize+j)==expected.get(i,j))));
        let mut number=Image::new(6,7,bg);number.text(0,0,"4",1,c);
        assert!((0..7).all(|j|(0..6).all(|i|image.get(x4 as usize+4+i,y4 as usize+j)==number.get(i,j))));
        let mut word=Image::new(24,7,bg);word.text(0,0,"lift",1,c);
        let count=(0..=image.h-word.h).flat_map(|y|(0..=image.w-word.w).map(move |x|(x,y)))
            .filter(|&(x,y)|(0..word.h).all(|j|(0..word.w).all(|i|image.get(x+i,y+j)==word.get(i,j)))).count();
        assert_eq!(count,1,"only one visible object name");
    }
}
