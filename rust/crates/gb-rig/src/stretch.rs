//! `shapes.NAME.stretch`: make the skin on some bones longer and thinner, or
//! shorter and fatter. Engines pass a bone's uneven scale on to its children as
//! shear, or drop it, so this scales no bone. The skin moves as a shape does,
//! and the joints that hang from those bones move by the same amount.
use crate::asset::{turned, Asset, Bone};
use crate::sculpt::Stretch;
use anyhow::{ensure, Result};
use gb_core::math::*;
use rayon::prelude::*;

/// The share of a stretch's length over which its thickness eases in, from an
/// end that other skin carries on from.
const EASE: f64 = 0.35;

/// One stretched bone.
struct Axis {
    bone: usize,
    at: V3,
    /// The way it runs.
    way: V3,
    /// How far its joint is from the start of the stretch, and from its end if
    /// it is not a free tip.
    start: f64,
    end: Option<f64>,
    /// How far the joint after it is. A bone that only marks a chain's end is none.
    long: Option<f64>,
    /// The length its thickness eases in over.
    ease: f64,
}

fn axes(bones: &[Bone], s: &Stretch) -> Result<Vec<Axis>> {
    let index = |n: &String| bones.iter().position(|b| b.name == *n && b.parent.is_some());
    let set = s.bones.iter().enumerate().map(|(i,n)| index(n).ok_or_else(|| {
        anyhow::Error::from(gb_core::diagnostic::Diagnostic::error("shape.unknownStretchBone",n,
            format!("{}/bones/{i}",s.source_path),format!("no bone {n:?} to stretch"),
            Some(serde_json::json!(s.source_bones[i])),serde_json::json!({"enum":bones.iter().filter(|b|b.parent.is_some()).map(|b|b.name.as_str()).collect::<Vec<_>>()})))
    })).collect::<Result<Vec<_>>>()?;
    let away = |a: usize, b: usize| sub(bones[b].rest, bones[a].rest);
    let above = |b: usize| bones[b].parent.filter(|&p| bones[p].parent.is_some() && len(away(p, b)) > 1e-6);
    // The bones that may carry on from each, the likeliest last: the next one
    // stretched, or else the child most in line with it.
    let children = |b: usize| {
        let up = above(b).map(|p| norm(away(p, b)));
        let mut all: Vec<_> = (0..bones.len()).filter(|&i| bones[i].parent == Some(b) && len(away(b, i)) > 1e-6)
            .map(|i| (i, set.contains(&i), up.map_or(1.0, |u| dot(norm(away(b, i)), u))))
            .filter(|&(_, inside, line)| inside || line > 0.7)
            .collect();
        all.sort_by(|a, b| (a.1, a.2).partial_cmp(&(b.1, b.2)).unwrap());
        all
    };
    let next = |b: usize| children(b).last().map(|n| n.0);
    set.iter().map(|&b| {
        let all = children(b);
        let way = match (all.last(), above(b)) {
            // Children that suit equally well, such as a pair, share the direction.
            (Some(&(_, inside, line)), _) => {
                let way = all.iter().filter(|c| c.1 == inside && c.2 > line - 0.02).fold([0.0; 3], |s, c| add(s, norm(away(b, c.0))));
                if len(way) < 0.5 { anyhow::bail!("{} has no one direction to stretch in: its joints lead opposite ways; resultant direction length {:.4}; minimum 0.5", bones[b].name, len(way)); }
                way
            }
            (None, Some(p)) => away(p, b),
            (None, None) => anyhow::bail!("{} has no direction to stretch in: it has no joint before or after it", bones[b].name),
        };
        let (mut start, mut i) = (0.0, b);
        while let Some(p) = above(i).filter(|p| set.contains(p)) { start += len(away(p, i)); i = p; }
        let (mut run, mut i, mut joined) = (0.0, b, false);
        while let Some(n) = next(i) { run += len(away(i, n)); i = n; if !set.contains(&n) { joined = !bones[n].leaf; break; } }
        Ok(Axis { bone: b, at: bones[b].rest, way: norm(way), start, end: joined.then_some(run), long: next(b).filter(|&n| set.contains(&n) || !bones[n].leaf).map(|n| dot(away(b, n), norm(way)).max(1e-6)), ease: EASE * (start + run).max(1e-6) })
    }).collect()
}

/// How far a point `p` from a bone's joint goes, at full strength.
fn moved_split(s: &Stretch, a: &Axis, p: V3) -> (V3,V3) {
    let x = dot(p, a.way);
    let across = sub(p, scale(a.way, x));
    // Past its own ends, skin goes with the joint there.
    let along = scale(a.way, x.clamp(0.0, a.long.unwrap_or(f64::INFINITY)));
    let ease = |d: f64| { let t = (d / a.ease).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
    let thick = (s.by.powf(-0.5 * s.volume) - 1.0) * ease(a.start + x) * a.end.map_or(1.0, |e| ease(e - x));
    (scale(along, s.by - 1.0), scale(across, thick))
}

/// A physical morph name outside the authorable name grammar. Keep the side
/// suffix at the end for existing clip mirroring.
pub fn thickness_name(name:&str)->String { format!("@stretchThickness:{name}") }

/// Authored targets retain their original indices; generated radial targets
/// follow them and precede the separately solved pad/soft/follow shapes.
pub fn authored_target_count(asset:&Asset)->usize {
    asset.layout.shapes.len()+asset.shapes.iter().filter(|s|s.name.starts_with("@stretchThickness:")).count()
}

/// Map a length weight to the radial morph's weight at the same baked sample.
/// Use exp_m1/ln_1p to keep small declared length or volume changes stable.
pub fn thickness_weight(by:f64,volume:f64,w:f64)->f64 {
    if w==0. || w==1. || volume==0. {return w;}
    let f=|x:f64|(-0.5*volume*((by-1.)*x).ln_1p()).exp_m1();
    let full=f(1.);
    if full==0. {w} else {(f(w)/full).clamp(0.,1.)}
}

/// Volume the stretched skin has at `w` of the authored weight, over its rest
/// volume, read off the finished surface. The body it joins is left out: what
/// is stretched is what the length change alone adds, over how much longer it is.
pub fn volume_ratio(asset:&Asset,name:&str,w:f64)->Option<f64> {
    let i=asset.layout.shapes.iter().position(|s|s.name==name)?;
    let s=asset.layout.shapes[i].stretch.as_ref()?;
    let radial=asset.shapes.iter().find(|t|t.name==thickness_name(name));
    let split=pull_components(&asset.bones,s).ok()?;
    let mut carried=vec![([0.;3],[0.;3]);asset.bones.len()];
    for b in 0..asset.bones.len(){
        let own=split.iter().find(|p|p.0==b).map_or(([0.;3],[0.;3]),|p|(p.1,p.2));
        let up=asset.bones[b].parent.map_or(([0.;3],[0.;3]),|p|carried[p]);
        carried[b]=(add(own.0,up.0),add(own.1,up.1));
    }
    let volume=|long:f64,thick:f64|->f64 {
        let at:Vec<V3>=(0..asset.vertex_count()).map(|v|{
            let mut p=[0,1,2].map(|k|(asset.positions[3*v+k]-asset.positions[k]) as f64+long*asset.shapes[i].moves[v][k] as f64
                +radial.map_or(0.,|r|thick*r.moves[v][k] as f64));
            for k in 0..4 {let (l,r)=carried[asset.skin_index[4*v+k] as usize];
                p=add(p,scale(add(scale(l,long),scale(r,thick)),asset.skin_weight[4*v+k] as f64));}
            p}).collect();
        asset.indices.chunks_exact(3).map(|f|dot(at[f[0] as usize],cross(at[f[1] as usize],at[f[2] as usize]))/6.).sum()
    };
    let rest=volume(0.,0.);
    let held=(volume(1.,0.)-rest)/(s.by-1.);
    (held>0.).then(||1.+(volume(w,thickness_weight(s.by,s.volume,w))-rest)/held)
}

/// How much longer, and how much thicker, each stretched bone's skin gets at
/// full strength, as shares of what it was.
pub fn gains(bones: &[Bone], s: &Stretch) -> Vec<(usize, [f64; 2])> {
    let by = [s.by - 1.0, s.by.powf(-0.5 * s.volume) - 1.0];
    s.bones.iter().filter_map(|n| bones.iter().position(|b| b.name == *n)).map(|b| (b, by)).collect()
}

/// How far each joint moves from its parent, at full strength.
pub fn pulls(bones: &[Bone], s: &Stretch) -> Result<Vec<(usize, V3)>> {
    Ok(pull_components(bones,s)?.into_iter().map(|(i,l,r)|(i,add(l,r))).filter(|p|len(p.1)>1e-9).collect())
}

/// Split child displacement as well as skin displacement: an off-axis
/// attachment must follow the nonlinear radial movement, not the length key.
pub fn pull_components(bones:&[Bone],s:&Stretch)->Result<Vec<(usize,V3,V3)>> {
    let axes=axes(bones,s)?;
    Ok(bones.iter().enumerate().filter_map(|(i,b)|{
        let a=axes.iter().find(|a|Some(a.bone)==b.parent)?;
        let (l,r)=moved_split(s,a,sub(b.rest,a.at));
        Some((i,l,r))
    }).collect())
}

/// The share of a stretch's length over which skin passes from one bone's
/// movement to the next's, however sharply its weights change.
const BLEND: f64 = 0.06;

/// Blend each vertex's shares of the `n` groups with its neighbours', over about `rounds`.
fn soften(share: &mut Vec<f32>, n: usize, around: &[Vec<usize>], rounds: usize) {
    // Only skin within reach of a change can take part.
    let differs = |v: usize| around[v].iter().any(|&a| share[a * n..][..n] != share[v * n..][..n]);
    let mut taking: Vec<bool> = (0..around.len()).into_par_iter().map(differs).collect();
    let mut part: Vec<usize> = (0..around.len()).filter(|&v| taking[v]).collect();
    let (mut from, mut new) = (0, vec![]);
    for _ in 0..rounds {
        new.resize(part.len() * n, 0.0);
        new.par_chunks_exact_mut(n).zip(&part).with_min_len(256).for_each(|(out, &v)| {
            out.fill(0.0);
            for &a in &around[v] { for (x, y) in out.iter_mut().zip(&share[a * n..][..n]) { *x += y; } }
            let each = 0.5 / around[v].len() as f32;
            for (x, y) in out.iter_mut().zip(&share[v * n..][..n]) { *x = 0.5 * y + each * *x; }
        });
        for (v, row) in part.iter().zip(new.chunks_exact(n)) { share[v * n..][..n].copy_from_slice(row); }
        let edge = part.len();
        for i in from..edge { for &a in &around[part[i]] { if !std::mem::replace(&mut taking[a], true) { part.push(a); } } }
        from = edge;
    }
}

/// Add the stretches to the finished skin's shapes, after any cage.
pub(crate) fn apply(asset: &mut Asset) -> Result<()> {
    if asset.shapes.is_empty() || asset.layout.shapes.iter().all(|s| s.stretch.is_none()) { return Ok(()); }
    let around = crate::skin::neighbours(asset.vertex_count(), &asset.indices);
    let edges = asset.indices.chunks_exact(3).step_by(16).map(|t| [t[0], t[1]].map(|v| [0, 1, 2].map(|k| asset.positions[3 * v as usize + k] as f64)));
    let (sum, count) = edges.fold((0.0, 0), |(s, n), [a, b]| (s + len(sub(a, b)), n + 1));
    let step = sum / count.max(1) as f64;
    for (i, s) in asset.layout.shapes.clone().iter().enumerate() {
        let Some(s) = &s.stretch else { continue };
        let (axes,pulls)=(axes(&asset.bones,s)?,pull_components(&asset.bones,s)?);
        // Joint motion and skinning corrections are independent length and
        // radial deltas. Otherwise an off-axis child drifts during interpolation.
        let mut carried=vec![([0.;3],[0.;3]);asset.bones.len()];
        for b in 0..asset.bones.len(){
            let own=pulls.iter().find(|p|p.0==b).map_or(([0.;3],[0.;3]),|p|(p.1,p.2));
            let up=asset.bones[b].parent.map_or(([0.;3],[0.;3]),|p|carried[p]);
            carried[b]=(add(own.0,up.0),add(own.1,up.1));
        }
        let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        let weighted = |v: usize, f: &dyn Fn(usize) -> V3| (0..4).fold([0.0; 3], |sum, k| match asset.skin_weight[4 * v + k] {
            0.0 => sum,
            w => add(sum, scale(f(asset.skin_index[4 * v + k] as usize), w as f64)),
        });
        // Bones that move alike share a group.
        let mut groups: Vec<((V3,V3), Option<&Axis>)> = vec![];
        let group: Vec<usize> = (0..carried.len()).map(|b| {
            let axis = axes.iter().find(|a| a.bone == b);
            if axis.is_none() { if let Some(g) = groups.iter().position(|g| g.1.is_none() && len(sub(g.0.0,carried[b].0))<1e-9 && len(sub(g.0.1,carried[b].1))<1e-9) { return g; } }
            groups.push((carried[b], axis));
            groups.len() - 1
        }).collect();
        let n = groups.len();
        let mut share = vec![0f32; n * asset.vertex_count()];
        for (v, row) in share.chunks_exact_mut(n).enumerate() { for k in 0..4 { row[group[asset.skin_index[4 * v + k] as usize]] += asset.skin_weight[4 * v + k]; } }
        ensure!(share.chunks_exact(n).any(|r| r.iter().zip(&groups).any(|(w, g)| *w > 0.0 && g.1.is_some())),
            gb_core::diagnostic::Diagnostic::error("shape.missesSkin",asset.shapes[i].name.as_str(),s.source_path.clone(),"shape stretches no skin",Some(serde_json::json!(0)),serde_json::json!({"type":"integer","minimum":1})));
        let rounds = (2.0 * (BLEND * axes.iter().map(|a| a.ease).fold(f64::INFINITY, f64::min) / EASE / step).powi(2)).clamp(4.0, 60.0) as usize;
        soften(&mut share, n, &around, rounds);
        let bones:Vec<(V3,V3)>=(0..asset.vertex_count()).into_par_iter().map(|v|
            (weighted(v,&|b|carried[b].0),weighted(v,&|b|carried[b].1))).collect();
        let total:Vec<(V3,V3)>=share.par_chunks_exact(n).enumerate().map(|(v,row)|{
            row.iter().zip(&groups).filter(|(w,_)|**w>0.).fold(([0.;3],[0.;3]),|(sl,sr),(w,(carry,axis))|{
                let (l,r)=axis.map_or(([0.;3],[0.;3]),|a|moved_split(s,a,sub(at(v),a.at)));
                (add(sl,scale(add(carry.0,l),*w as f64)),add(sr,scale(add(carry.1,r),*w as f64)))
            })
        }).collect();
        let delta=|d:V3|if len(d)<1e-6{[0.;3]}else{d.map(|x|x as f32)};
        let axial:Vec<[f32;3]>=asset.shapes[i].moves.iter().zip(total.iter().zip(&bones)).map(|(m,(t,b))|{
            let d=delta(sub(t.0,b.0));
            [0,1,2].map(|k|m[k]+d[k])
        }).collect();
        let radial:Vec<[f32;3]>=total.iter().zip(&bones).map(|(t,b)|delta(sub(t.1,b.1))).collect();
        // The joint translations also carry the skin. Store axial normal
        // deltas and the residual at full length+radial weight so the full
        // authored pose keeps its combined shading. Intermediate normal
        // interpolation remains ordinary glTF morph interpolation.
        let there_ax:Vec<[f32;3]>=axial.iter().zip(&bones).map(|(m,b)|[0,1,2].map(|k|m[k]+b.0[k] as f32)).collect();
        let tidy=|n:[f32;3]|if n.iter().all(|x|x.abs()<1e-3){[0.;3]}else{n};
        let axial_normals:Vec<_>=turned(&asset.positions,&there_ax,&asset.normals,&asset.indices).into_iter().map(tidy).collect();
        if s.volume>0. {
            let there_full:Vec<[f32;3]>=there_ax.iter().zip(radial.iter().zip(&bones)).map(|(l,(r,b))|
                [0,1,2].map(|k|l[k]+r[k]+b.1[k] as f32)).collect();
            let full_normals=turned(&asset.positions,&there_full,&asset.normals,&asset.indices);
            let normals=full_normals.into_iter().zip(&axial_normals).map(|(full,l)|{
                let full=tidy(full);[0,1,2].map(|k|full[k]-l[k])
            }).collect();
            asset.shapes.push(crate::asset::Shape{name:thickness_name(&asset.shapes[i].name),moves:radial,normals});
        }
        asset.shapes[i].normals=axial_normals;
        asset.shapes[i].moves=axial;
    }
    Ok(())
}
