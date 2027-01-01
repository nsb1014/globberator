//! Review ordinary overlap on the delivered LOD geometry, and dense ground,
//! declared folds and strain on their existing measured skin.
use crate::{diag, gates, strain};
use anyhow::{ensure, Result};
use gb_core::{math::*, Recipe};
use gb_render::{camera_for, contact_sheet, from_asset, render, Camera, Image, Options};
use serde_json::{json, Value};
use std::path::Path;

fn severity(e:&Value)->u8 {
    match e["severity"].as_str() {Some("error")=>0,Some("warning")=>1,_=>2}
}
fn exported(e:&Value)->bool {e["metric"]=="exported touch maximum"}

// Give blocking declarations first claim on the total row budget. Divide
// the remaining rows as before, preserving both kinds of advisory feedback.
fn review_rows(
    mut clipping: Vec<Value>,
    mut patches: Vec<strain::Finding>,
    top: usize,
) -> Vec<strain::Finding> {
    // check sorts flags by severity, stably. Never reorder the ordinary
    // exported overlap findings by a different picture-only metric.
    clipping.sort_by_key(|e| severity(e));
    patches.sort_by(|a, b| {
        let rank = |f: &strain::Finding| {
            (
                f.flag["severity"] == "warning",
                f.flag["restAreaShare"].as_f64().unwrap(),
            )
        };
        rank(b).partial_cmp(&rank(a)).unwrap()
    });
    let (mut blockers, clipping): (Vec<_>, Vec<_>) = clipping
        .into_iter()
        .map(|flag| strain::Finding { flag, faces: vec![] })
        .partition(|r| r.flag["blocking"] == true);
    let (blocking_patches, patches): (Vec<_>, Vec<_>) =
        patches.into_iter().partition(|r| r.flag["blocking"] == true);
    blockers.extend(blocking_patches);

    // The measurements have different units. Rank by the factor over the
    // declared limit instead; a positive measurement against zero ranks first.
    // Stable ties keep the same within-category order as the advisory rows.
    let overrun = |f: &strain::Finding| -> f64 {
        let d = &f.flag["declaration"];
        match (d["measured"].as_f64(), d["limit"].as_f64()) {
            (Some(measured), Some(limit)) if limit > 0. => measured / limit,
            _ => f64::INFINITY,
        }
    };
    blockers.sort_by(|a, b| overrun(b).total_cmp(&overrun(a)));
    blockers.truncate(top);
    let remaining = top - blockers.len();
    // A note never takes the picture of a warning.
    let warnings = |rows: &[strain::Finding]| rows.iter().filter(|r| r.flag["severity"] == "warning").count();
    let quota = (remaining / 2)
        .max(remaining.saturating_sub(clipping.len()))
        .max(remaining.saturating_sub(warnings(&clipping)).min(warnings(&patches)))
        .min(remaining - warnings(&clipping).min(remaining - warnings(&patches).min(remaining / 2)))
        .min(patches.len());
    let mut rows: Vec<_> = clipping.into_iter().take(remaining - quota).collect();
    rows.extend(patches.into_iter().take(quota));
    rows.sort_by_key(|e| match e.flag["severity"].as_str() {
        Some("error") => 0,
        Some("warning") => 1,
        _ => 2,
    });
    blockers.extend(rows);
    blockers
}

/// A ray can leave a local fold through a distant part of the same skin.
/// Include every corner of every triangle incident to each patch. A positive
/// axis gap proves separation at this frame. Overlapping boxes prove nothing.
pub(crate) fn patch_separation(
    positions: &[f32],
    indices: &[u32],
    owners: &[usize],
    bones: [usize; 2],
) -> Option<(&'static str, f64)> {
    let mut lo = [[f64::INFINITY; 3]; 2];
    let mut hi = [[f64::NEG_INFINITY; 3]; 2];
    for face in indices.chunks_exact(3) {
        for (i, &bone) in bones.iter().enumerate() {
            if !face.iter().any(|&v| owners[v as usize] == bone) {
                continue;
            }
            for &v in face {
                for axis in 0..3 {
                    let x = f64::from(positions[3 * v as usize + axis]);
                    if !x.is_finite() {
                        return None;
                    }
                    lo[i][axis] = lo[i][axis].min(x);
                    hi[i][axis] = hi[i][axis].max(x);
                }
            }
        }
    }
    ["x", "y", "z"]
        .into_iter()
        .enumerate()
        .map(|(a, name)| (name, (lo[0][a] - hi[1][a]).max(lo[1][a] - hi[0][a])))
        .filter(|(_, gap)| gap.is_finite() && *gap > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Each row pairs a contextual whole-body view with a local view of the same measured pose.
/// No detected events still yields a labelled rest view.
pub fn inspect(
    recipe: &Recipe,
    out: &Path,
    clips: Option<Vec<String>>,
    top: usize,
) -> Result<Value> {
    ensure!(
        (1..=12).contains(&top),
        "inspect --top must be 1 through 12"
    );
    ensure!(
        clips.as_ref().is_none_or(|c| !c.is_empty()),
        "inspect needs a nonempty clip selection"
    );
    let subset=clips.is_some();
    let res=crate::pipeline::build_review_asset(recipe,&crate::BuildOptions{
        clips, checks:crate::checks::Plan::none(), ..Default::default()
    })?;
    let asset=res.asset;
    let clips=res.clips;
    ensure!(!clips.is_empty(), "no clips to inspect");
    let mpu=res.report["metersPerUnit"].as_f64().unwrap();
    let voxel=asset.report["voxel"].as_f64().unwrap()*mpu;
    let rules=crate::deformations::Rules::read(recipe,&asset,&clips,subset,mpu,1.)?;
    // These reviews share only immutable inputs. Keep their independent
    // computations concurrent, without altering either sampler or ordering.
    let (actual,(dense,patches,visuals))=rayon::join(
        ||crate::touches::overlap_review::inspect(&res.glb,recipe,&clips,voxel),
        || {
            let mut visuals=diag::PeakVisuals::new();
            let dense=diag::clipping_declared_and_ground_with_visual(&asset,&clips,15.,6,voxel,&rules,Some(&mut visuals));
            let patches=strain::find(&asset,&clips,&rules);
            (dense,patches,visuals)
        });
    let mut actual=actual?;
    let rows=crate::touches::overlap_review::combined_rows(&clips,&dense,std::mem::take(&mut actual.rows));
    let clipping=json!({"clips":clips.iter().zip(rows).map(|(c,v)|(c.name.clone(),v)).collect::<serde_json::Map<_,_>>()});
    let collisions=gates::clipping_flags(&clipping);
    let mut ordinary:Vec<_>=collisions.iter().filter(|e|exported(e)).cloned().collect();
    ordinary.sort_by_key(severity);
    let declared=rules.reviewed(collisions.iter().chain(patches.iter().map(|p|&p.flag)),&clips,|clip,check| {
        if check=="overlap" {clipping["clips"][&clip.name]["declaredFrames"].as_u64().map(|n|n as usize)}
        else {Some(clip.times.len())}
    });
    let count = collisions.len() + patches.len();
    let rows = review_rows(collisions, patches, top);
    let mut events = vec![];

    let owner = diag::dominant_bone(&asset);
    let (lo, hi) = asset.bounds();
    let opts = Options {
        width: 540,
        height: 360,
        ground: false,
        ..Default::default()
    };
    gb_render::picture_size::sheet(opts.width,opts.height,rows.len().max(1),2,true)?;
    let aspect = opts.width as f64 / opts.height as f64;
    let mut tiles = vec![];
    let mut buried_marks=false;
    for (i, strain::Finding { flag: mut e, faces }) in rows.into_iter().enumerate() {
        if exported(&e) {
            let pic=actual.picture(&e)?;
            let (min,max)=gb_rig::asset::bounds_of(&pic.mesh.positions);
            let at=pic.points.first().copied();
            let (whole,detail)=painted_views(&pic.mesh,&|v|pic.colors[v],&[],at,pic.probes,pic.out,
                &pic.points,min,max,false,false,false,voxel,&opts);
            let time=e["peakTime"].as_f64().unwrap();
            let lod=e["lod"].as_u64().unwrap();
            let metric=if e["estimate"].is_string() { "ESTIMATE" } else { "" };
            let headline=format!("#{} LOD{} {:.4}s {:.1}mm {} {}",i+1,lod,time,e["depth"].as_f64().unwrap()*1000.,metric,e["clip"].as_str().unwrap_or(""));
            tiles.push((label(&headline),whole));
            tiles.push((label(&if e["between"][0]==e["between"][1] { if e["bone"]==e["into"] { format!("{} INTO ITSELF",e["bone"].as_str().unwrap_or("")) } else { format!("{} / {}",e["bone"].as_str().unwrap_or(""),e["into"].as_str().unwrap_or("")) } }
                else { format!("{} / {}",e["between"][0].as_str().unwrap_or(""),e["between"][1].as_str().unwrap_or("")) }),detail));
            if let Some(at)=at {e["at"]=json!(at);}
            buried_marks|=!pic.points.is_empty();
            e["row"]=json!(i+1);
            events.push(e);
            continue;
        }
        let patch = !faces.is_empty();
        let clip = clips.iter().find(|c| e["clip"] == c.name).unwrap();
        let time = e["peakTime"].as_f64().unwrap();
        // Use exactly the posed dense skin that declared/ground/strain measured.
        // The build has already exported authored root motion; do not apply it twice.
        let (positions,normals)=gb_motion::posed_skin(&asset,Some(clip),time);
        let mesh=gb_render::RenderMesh{positions,normals,indices:asset.indices.clone(),colors:asset.colors.clone(),..Default::default()};
        let (min,max)=gb_rig::asset::bounds_of(&mesh.positions);
        let bone = e["bone"].as_str().unwrap();
        let src = asset.bone_index[bone];
        let into = e["into"].as_str();
        let other = into.map(|n| asset.bone_index[n]);
        let v = e[if patch {
            "anchorVertex"
        } else {
            "medianVertex"
        }]
        .as_u64()
        .unwrap() as usize;
        let at = [0, 1, 2].map(|k| mesh.positions[3 * v + k] as f64);
        let separated = other
            .filter(|_| e["kind"] == "collision")
            .and_then(|dst| patch_separation(&mesh.positions, &mesh.indices, &owner, [src, dst]));
        let metric = if separated.is_some() {
            "distant ray exit".to_owned()
        } else if let Some(area) = e["areaRatio"].as_f64() {
            format!("{:.1}% area", area * 100.)
        } else if let Some(stretch) = e["stretchRatio"].as_f64() {
            format!("{stretch:.2}x stretch")
        } else {
            format!("{:.1}% deep", 100. * e["depthOfHeight"].as_f64().unwrap())
        };
        // Missing or mismatched render evidence must never stop inspect.
        let visual = visuals.get(&(clip.name.clone(), e["kind"].as_str().unwrap().to_owned(), v, time.to_bits()))
            .and_then(Option::as_ref)
            .filter(|p| e["peakVertices"].as_u64()==Some(p.vertices.len() as u64)
                && p.vertices.iter().all(|&j|j<owner.len()));
        let ray = separated.is_some() || e["depthInterpretation"] == "distantRayExit";
        buried_marks |= e["kind"]=="collision" && !ray && visual.is_some_and(|p|!p.vertices.is_empty());
        let (whole, detail) = finding_views(
            &mesh, &asset, &owner, &e, v, &faces, visual, min, max,
            ray, voxel, &opts,
        );
        let headline = if ray { format!("#{} {:.4}s NOT PROOF OF A COLLISION", i+1, time) }
            else { format!("#{} {} {:.4}s  {metric}", i+1, clip.name, time) };
        tiles.push((label(&headline), whole));
        tiles.push((label(&format!("{bone} / {}", into.or_else(|| patch.then(|| e["kind"].as_str().unwrap())).unwrap_or("below ground"))), detail));
        if let Some((axis, gap)) = separated {
            let look = format!("{} at {time:.4}s: inspect {bone} for a local fold. The ray exits on a separate patch.", clip.name);
            e["look"] = json!(look);
            e["depthInterpretation"] = json!("distantRayExit");
            e["patchSeparation"] =
                json!({"axis":axis,"lowerBound":gap/mpu,"units":"recipe","time":time});
        }
        e["at"] = json!(scale(at,1./mpu));
        if let Some(rest)=gb_core::json::v3(&e["restAt"]) {e["restAt"]=json!(scale(rest,1./mpu));}
        for key in ["depth","deepestVertex"] {if let Some(d)=e[key].as_f64(){e[key]=json!(d/mpu);}}
        e["row"] = json!(i + 1);
        events.push(e);
    }
    let legend;
    let title = if tiles.is_empty() {
        let rest = from_asset(&asset, None, 0., None)?;
        let cam = camera_for("three_quarter", lo, hi, None, None, aspect);
        tiles.push(("Rest pose".into(), render(&rest.meshes, &cam, &opts)));
        "No qualifying events in sampled frames"
    } else {
        let collision = events.iter().any(|e| e["kind"] == "collision");
        let patch = events.iter().any(|e| e["kind"] == "compression" || e["kind"] == "stretch");
        let ground = events.iter().any(|e| e["kind"] == "ground");
        let mut labels = Vec::new();
        if collision { labels.push("Orange/blue parts"); } else if ground { labels.push("Orange part"); }
        if buried_marks { labels.push("Magenta witnesses (see-through)"); }
        if patch { labels.push("Pink strain"); }
        if ground { labels.push("Red below floor"); }
        legend = labels.join("   ");
        &legend
    };
    gb_core::file_access::create_dir_all(out)?;
    let file = out.join("inspect.png");
    contact_sheet(&tiles, 2, Some(title))?.save(&file)?;
    let (coverage, detail) = diag::review_coverage(&asset, &clips, &clipping, &Value::Null, true);
    let result=json!({"declaredDeformations":declared,"contactSheet":file,"events":events,"eventCount":count,
        "overlapFindings":ordinary,"clips":clips.iter().map(|c|&c.name).collect::<Vec<_>>(),
        "units":"exported overlap metres; dense ground, strain and declared fold recipe units","coverage":coverage});
    let mut saved = result.clone();
    saved["reviewCoverage"] = detail;
    gb_core::file_access::write(
        out.join("inspect.json"),
        crate::jsfmt::pretty(&saved) + "\n",
    )?;
    // The exact skin points are in inspect.json. Print one line for each finding.
    let mut printed = result;
    printed["overlapFindings"] = printed["overlapFindings"].as_array().unwrap().iter()
        .map(|f| json!({"severity": f["severity"], "look": f["look"]})).collect();
    crate::cmd::without_witnesses(&mut printed["events"]);
    Ok(printed)
}

// Presentation only: select a revealing camera using the touch direction
// and a small set of alternatives. Sample visibility here is not a clipping
// measurement and is never written into a finding.
fn finding_views(mesh: &gb_render::RenderMesh, asset: &gb_rig::Asset, owner: &[usize], event: &Value,
    anchor: usize, faces: &[usize], visual: Option<&diag::PeakVisual>, lo: V3, hi: V3,
    separated: bool, voxel: f64, opts: &Options) -> (Image, Image) {
    let point = |v: usize| [0,1,2].map(|k| mesh.positions[3*v+k] as f64);
    let at=point(anchor);
    let source = owner[anchor];
    let other = event["into"].as_str().and_then(|b| asset.bone_index.get(b).copied());
    let ground = event["kind"] == "ground";
    // Ordinary pair findings group by region, except within one region.
    // Colour the actual two region surfaces rather than isolated bones in that case.
    let distinct_regions = event["between"].as_array().filter(|p| p.len()==2 && p[0]!=p[1]);
    let source_region = asset.region[anchor];
    let target_region = distinct_regions.and_then(|p| p.iter()
        .find(|n| n.as_str() != Some(asset.regions[source_region as usize].as_str()))
        .and_then(|n| asset.regions.iter().position(|s| n.as_str()==Some(s.as_str()))).map(|r| r as u32));
    let which = |v:usize| if let Some(target) = target_region {
        // Skin of the named bones counts too: a head's skull and snout are separate regions.
        if asset.region[v]==source_region {0} else if asset.region[v]==target {1}
        else if owner[v]==source {0} else if Some(owner[v])==other {1} else {2}
    } else if owner[v]==source {0} else if Some(owner[v])==other {1} else {2};

    let measured:Vec<V3>=visual.into_iter().flat_map(|v|v.vertices.iter()).map(|&v|point(v)).collect();
    let target=visual.and_then(|v|v.target).filter(|&v|v<owner.len());
    let exit=target.map(|v|norm(sub(point(v),at))).filter(|d|len(*d)>1e-8);
    painted_views(mesh,&which,faces,Some(at),[Some(anchor),target],exit,&measured,lo,hi,
        ground,event["kind"]=="compression",separated,voxel,opts)
}

/// Common approved presentation for dense and exported witnesses. The
/// positions marked are supplied by the measurement, never by camera probes.
fn painted_views(mesh:&gb_render::RenderMesh,which:&dyn Fn(usize)->usize,faces:&[usize],
    anchor:Option<V3>, anchors:[Option<usize>;2],exit:Option<V3>,measured:&[V3],lo:V3,hi:V3,
    ground:bool,compression:bool,separated:bool,voxel:f64,opts:&Options)->(Image,Image) {
    let aspect=opts.width as f64/opts.height as f64;
    let center=lerp3(lo,hi,0.5);
    let span=len(sub(hi,lo)).max(voxel*8.);
    let point=|v:usize|[0,1,2].map(|k|mesh.positions[3*v+k] as f64);
    let at=anchor.unwrap_or(center);
    let patch=!faces.is_empty();
    let n=mesh.positions.len()/3;
    let mut painted = mesh.clone();
    let mut marked = vec![false; n];
    for &f in faces { for &v in &mesh.indices[3*f..3*f+3] { marked[v as usize]=true; } }
    // Keep every triangle: context and silhouette must not vanish at ownership seams.
    for (v, rgb) in painted.colors.chunks_exact_mut(3).enumerate() {
        let dark = rgb.iter().copied().fold(0.0_f32, f32::max) < 0.18;
        let color = if patch && marked[v] { [1., 0.02, 0.45] }
            else {
                let part = if patch {2} else {which(v)};
                if dark && part==2 { continue; } // Keep dark landmarks (eyes/nose).
                let c: [f32;3] = match part { 0=>[1.,0.26,0.02],1=>[0.02,0.38,1.],_=>[0.62,0.60,0.56] };
                // Dark skin of a named part gets a deeper shade: eyes still show, and no part goes uncolored.
                if dark { c.map(|x| x*0.3) } else { c }
            };
        rgb.copy_from_slice(&color);
    }
    let normal=anchors[0].map(|v|norm([0,1,2].map(|k|mesh.normals[3*v+k] as f64))).filter(|n|len(*n)>1e-8).unwrap_or([0.,1.,0.]);
    let primary = if patch { normal } else if ground { [if at[0]>=center[0] {1.} else {-1.},0.,0.] }
        else { crate::touches::contact_view_direction(exit.unwrap_or(normal),at,center) };
    let primary = if primary[1].abs()>0.995 { norm([0.02,primary[1],0.12]) } else { primary };
    let mut dirs = vec![primary, [-primary[0],primary[1],-primary[2]],
        [1.,0.1,0.0],[-1.,0.1,0.0],[0.,0.12,1.],[0.,0.12,-1.],
        [0.12,0.85,0.25],[0.12,-0.85,0.25]];
    if ground { dirs = vec![[1.,0.,0.],[-1.,0.,0.]]; }
    if compression {
        dirs.extend([[0.35,0.85,0.35],[-0.35,0.85,0.35],[0.35,0.85,-0.35],[-0.35,0.85,-0.35]]);
    }
    let make_cam = |target:V3,dir:V3,d:f64| Camera { eye:add(target,scale(dir,d)),target,
        fov_deg:30.,near:(d*0.01).max(1e-6),far:10.*d };
    // Level eye at y=0: the floor line projects correctly at every depth.
    let overview_target=if ground {[center[0],0.,center[2]]} else {center};
    let full = |dir| make_cam(overview_target,dir,gb_render::fit_box(lo,hi,overview_target,dir,30.,aspect,0.90).max(span*0.25));
    // Probe a bounded number of already owned/marked surface points, not more
    // animation moments or more collision samples. Prefer seeing both parts.
    let mut groups = [vec![],vec![]];
    for v in 0..n {
        if patch { if marked[v] { groups[0].push(v); } }
        else { let k=which(v); if k<2 {groups[k].push(v);} }
    }
    // Close-up visibility uses contact-local points on both parts, not far-away
    // skin that may be visible while the actual contact is hidden.
    let local = groups.each_ref().map(|g| {
        if patch || ground {return Vec::new();}
        let mut near: Vec<_> = g.iter().map(|&v| (len(sub(point(v),at)),v)).collect();
        let order=|a:&(f64,usize),b:&(f64,usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        // Include nearby exposed skin around the buried points, not only the
        // nearest dense vertices (which can all be inside the other part).
        let radius=(0.10*span).max(6.*voxel);
        if near.iter().filter(|v|v.0<=radius).count()>=96 {
            near.retain(|v|v.0<=radius);
        } else if near.len()>96 {near.select_nth_unstable_by(96,order);near.truncate(96);}
        near.sort_unstable_by(order);
        let step=(near.len()/24).max(1);
        near.into_iter().step_by(step).take(25).map(|(_,v)|v).collect::<Vec<_>>()
    });
    let mut probes=groups.map(|g| {
        let step=(g.len()/24).max(1);
        g.into_iter().step_by(step).take(25).collect::<Vec<_>>()
    });
    for k in 0..2 {if let Some(v)=anchors[k] {probes[k].push(v);}}
    let bvh=gb_game::bvh::Bvh::new(&mesh.positions,&mesh.indices);
    let eps=(voxel*0.5).max(span*0.001);
    let visible=|cam:&Camera,v:usize| {
        let p=point(v);let delta=sub(p,cam.eye);let d=len(delta);
        d>eps && bvh.raycast(cam.eye,scale(delta,1./d),eps,d-eps).is_none()
    };
    let score=|cam:&Camera| {
        if compression {
            // Visible projected patch area proxy, weighted by the renderer's light
            // direction. An edge-on or shadow-side patch is not a useful picture.
            let light = norm([2.5,4.,3.]);
            return probes[0].iter().filter(|&&v|visible(cam,v)).map(|&v| {
                let n = norm([0,1,2].map(|k|mesh.normals[3*v+k] as f64));
                let view = norm(sub(cam.eye,point(v)));
                dot(n,view).max(0.) * (0.35 + 0.65*dot(n,light).max(0.))
            }).sum::<f64>() / probes[0].len().max(1) as f64;
        }
        let counts=probes.each_ref().map(|g| if g.is_empty(){1.}else{
            g.iter().filter(|&&v|visible(cam,v)).count() as f64 / g.len() as f64
        });
        counts[0]+counts[1]+2.*counts[0].min(counts[1])
    };
    let mut ranked:Vec<_>=dirs.into_iter().map(norm).enumerate().map(|(i,d)| {
        let cam=full(d);(i,d,score(&cam))
    }).collect();
    ranked.sort_by(|a,b|b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    let best=if compression {
        ranked.iter().find(|r|r.1[1]>=0. && r.2>=0.65*ranked[0].2).unwrap_or(&ranked[0])
    } else { &ranked[0] };
    let dir=best.1;
    let focus=measured.iter().copied().chain(marked.iter().enumerate().filter_map(|(v,m)| (compression && *m).then(||point(v))))
        .map(|p|len(sub(p,at))).fold(0.0_f64,f64::max);
    let radius=((if compression {0.14} else {0.24})*span).max(1.25*focus).max(voxel*8.);
    let detail_target=if ground {[at[0],0.,at[2]]} else {at};
    let detail_radius=if ground {radius.max(at[1].abs()*1.10)} else {radius};
    let close=|d|make_cam(detail_target,d,detail_radius/15f64.to_radians().sin());
    let close_dir=if ground || compression {dir} else if patch {
        ranked.iter().find(|r|dot(r.1,dir)<0.8 && r.2>=ranked[0].2*0.55).map_or(dir,|r|r.1)
    } else {
        let local_score=|cam:&Camera| {
            let counts=local.each_ref().map(|g| if g.is_empty(){0.}else{
                g.iter().filter(|&&v|visible(cam,v)).count() as f64 / g.len() as f64
            });
            counts[0]+counts[1]+2.*counts[0].min(counts[1])
        };
        let mut ranks:Vec<_>=ranked.iter().map(|r|(r.0,r.1,local_score(&close(r.1)))).collect();
        ranks.sort_by(|a,b|b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        let best=&ranks[0];
        // An alternate is useful only if it reveals contact better. Prefer
        // the whole-view direction when its local score is almost as good.
        ranks.iter().find(|r|dot(r.1,dir)>0.999 && r.2>=best.2*0.90).unwrap_or(best).1
    };
    let camera=[full(dir),close(close_dir)];
    let draw_opts=opts.clone();
    let images=camera.map(|cam| {
        let mut img=render(std::slice::from_ref(&painted),&cam,&draw_opts);
        if ground {
            // With the level camera, the y=0 line is exact at every depth.
            if let Some((_,y))=crate::motion_diagnose::dot_at(&mut img,&cam,[at[0],0.,at[2]],0,[45,45,45]) {
                if y>=24 && y<(img.h as i64-15) {
                    for x in 0..img.w { if (x/9)%2==0 { img.set(x,y as usize,[45,45,45]); img.set(x,y as usize+1,[45,45,45]); } }
                    img.fill(5,y as usize-13,94,12,[245,244,240]); img.text(7,y as usize-12,"FLOOR Y=0",1,[30,30,30]);
                }
            }
        }
        if let Some(at)=anchor {mark_radius(&mut img,&cam,at,[255,241,95],16);}
        if !patch && !separated {
            // Actual measured witness positions, explicitly see-through,
            // not an asserted intersection surface.
            let color=if ground {[230,30,30]} else {[255,0,150]};
            for &p in measured { crate::motion_diagnose::dot_at(&mut img,&cam,p,2,color); }
        }

        img
    });
    let [whole,detail]=images;
    (whole,detail)
}

fn label(s: &str) -> String {
    s.chars().take(43).collect()
}

// Match the perspective projection in gb_render::raster. Draw over any
// foreground skin so the measured point is visible even when fully buried.
pub(crate) fn ring(img: &mut Image, cam: &Camera, p: V3, highlight: [u8; 3]) {
    mark_radius(img,cam,p,highlight,10);
}

fn mark_radius(img: &mut Image, cam: &Camera, p: V3, highlight: [u8; 3], radius:i32) {
    let fwd = norm(sub(cam.target, cam.eye));
    let right = norm(cross(fwd, [0., 1., 0.]));
    let up = cross(right, fwd);
    let offset = sub(p, cam.eye);
    let size = img.h as f64 * 0.5 / (0.5 * cam.fov_deg.to_radians()).tan() / dot(offset, fwd);
    let x = (img.w as f64 * 0.5 + size * dot(offset, right)).round() as i32;
    let y = (img.h as f64 * 0.5 - size * dot(offset, up)).round() as i32;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let d2 = dx * dx + dy * dy;
            if ((radius-4).pow(2)..=radius.pow(2)).contains(&d2) {
                let color = if ((radius-3).pow(2)..=(radius-1).pow(2)).contains(&d2) {
                    highlight
                } else {
                    [30, 25, 20]
                };
                img.set((x + dx) as usize, (y + dy) as usize, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_attribution_requires_separated_whole_triangles() {
        let p = [
            0., 0., 0., 0., 1., 0., 1., 0., 1., 3., 0., 0., 3., 1., 0., 4., 0., 1.,
        ];
        let triangles = [0, 1, 2, 3, 4, 5];
        let owner = [0, 0, 2, 1, 1, 1];
        assert_eq!(
            patch_separation(&p, &triangles, &owner, [0, 1]),
            Some(("x", 2.0))
        );
        assert_eq!(
            patch_separation(&p, &triangles, &owner, [1, 0]),
            Some(("x", 2.0))
        );
        assert_eq!(patch_separation(&p, &triangles, &owner, [0, 3]), None);
        // A third bone owns this corner. Its triangle reaches the far patch.
        let mut touching = p;
        touching[6] = 3.;
        assert_eq!(
            patch_separation(&touching, &triangles, &owner, [0, 1]),
            None
        );
        assert_eq!(patch_separation(&p, &triangles, &owner, [0, 2]), None);
    }

    #[test]
    fn deformation_does_not_fill_the_sheet_when_clipping_is_present() {
        for top in [1, 4] {
            let clipping = vec![json!({"depthOfHeight":0.1,"severity":"warning"}); 6];
            let patches = (0..6)
                .map(|_| strain::Finding {
                    flag: json!({"restAreaShare":0.01,"severity":"warning"}),
                    faces: vec![0],
                })
                .collect();
            let rows = review_rows(clipping, patches, top);
            assert_eq!(rows.len(), top);
            assert_eq!(rows.iter().filter(|r| !r.faces.is_empty()).count(), top / 2);
        }
    }

    fn fold(name: &str, depth: f64, blocking: bool) -> Value {
        let mut row = json!({"kind":"fold","id":name,"depthOfHeight":depth,"severity":"warning"});
        if blocking {
            row["severity"] = json!("error");
            row["blocking"] = json!(true);
            row["declaration"] = json!({"limit":0.001,"measured":0.002,"pass":false});
        }
        row
    }

    fn patch(name: &str, area: f64, blocking: bool) -> strain::Finding {
        let mut flag = json!({"kind":"stretch","id":name,"restAreaShare":area,"severity":"warning"});
        if blocking {
            flag["severity"] = json!("error");
            flag["blocking"] = json!(true);
            flag["declaration"] = json!({"limit":2.0,"measured":6.0,"pass":false});
        }
        strain::Finding { flag, faces: vec![1] }
    }

    #[test]
    fn blocking_deformations_win_before_category_quotas() {
        let make = || (
            vec![fold("ordinary collision", 0.5, false), fold("shallow fold", 0.0001, true)],
            vec![patch("ordinary strain", 0.5, false), patch("small strain", 0.001, true)],
        );
        let (folds, patches) = make();
        let rows = review_rows(folds, patches, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].flag["id"], "small strain");
        assert_eq!(rows[0].faces, vec![1]);

        let (folds, patches) = make();
        let rows = review_rows(folds, patches, 3);
        let ids: Vec<_> = rows.iter().map(|r| r.flag["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["small strain", "shallow fold", "ordinary collision"]);
    }

    #[test]
    fn blockers_can_consume_more_than_their_old_category_quota() {
        let rows = review_rows(
            vec![fold("warning", 0.5, false)],
            vec![patch("first", 0.01, true), patch("second", 0.001, true)],
            2,
        );
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.flag["blocking"] == true));
    }

    #[test]
    fn inspect_walk_marks_a_measured_frame() {
        let recipe = Recipe::from_value(crate::bodies::walker("walker"))
        .unwrap();
        let dir = std::env::temp_dir().join(format!("gb-inspect-{}", std::process::id()));
        let report = inspect(&recipe, &dir, Some(vec!["walk".into()]), 1).unwrap();
        let e = &report["events"][0];
        assert_eq!(e["clip"], "walk", "{report}");
        let peak = e["peakTime"].as_f64().unwrap();
        assert!(e["from"].as_f64().unwrap() <= peak && peak <= e["to"].as_f64().unwrap());
        let bytes = gb_core::file_access::read(dir.join("inspect.png")).unwrap();
        let (w, h, pixels) = Image::load_png(&bytes).unwrap();
        assert_eq!((w, h), (1080, 388));
        assert!(pixels.chunks_exact(4).any(|c| c[..3] == [255, 241, 95]));
        gb_core::file_access::remove_dir_all(dir).unwrap();
    }
    fn seeded(mut body: Value, ground: bool, track: &str, keys: Value) -> Recipe {
        body["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{
            "from":"rest","length":1,"loop":false,"ground":ground,"tracks":{(track):keys}
        }}});
        body["expectations"]["clips"]=json!(["act"]);
        Recipe::from_value(body).unwrap()
    }

    fn pixels_for(img: &Image, color: [u8;3]) -> usize {
        img.px.iter().filter(|&&p|p==color).count()
    }

    #[test]
    fn picture_marks_real_exported_witnesses_at_each_named_level() {
        let recipe=seeded(crate::bodies::walker("picture collision"),false,
            "bone:fore_upper_R.rotation",json!([[0,0,0,0],[0.5,60,0,40],[1,60,0,40]]));
        let res=crate::pipeline::build_review_asset(&recipe,&crate::BuildOptions{checks:crate::checks::Plan::none(),..Default::default()}).unwrap();
        let voxel=res.asset.report["voxel"].as_f64().unwrap()*res.report["metersPerUnit"].as_f64().unwrap();
        let actual=crate::touches::overlap_review::inspect(&res.glb,&recipe,&res.clips,voxel).unwrap();
        let row=actual.rows["act"]["events"].as_array().unwrap().iter()
            .find(|e|e["between"]==json!(["body","fore_R"])).expect("actual crossed foreleg body hit");
        let opts=Options{width:540,height:360,ground:false,..Default::default()};
        let mut lower=false;
        for witness in row["witnesses"].as_array().unwrap() {
            let mut event=witness.clone();event["clip"]=json!("act");
            let pic=actual.picture(&event).unwrap();
            let lod=event["lod"].as_u64().unwrap() as usize;
            lower|=lod>0;
            assert_eq!(pic.mesh.indices.len()/3,actual.rows["act"]["coverage"][lod]["triangles"].as_u64().unwrap() as usize);
            assert_eq!(pic.points.len(),2);
            let (lo,hi)=gb_rig::asset::bounds_of(&pic.mesh.positions);
            let make=|points:&[V3],probe|painted_views(&pic.mesh,&|v|pic.colors[v],&[],
                points.first().copied(),probe,pic.out,points,lo,hi,false,false,false,voxel,&opts);
            let (whole,detail)=make(&pic.points,pic.probes);
            for img in [&whole,&detail] {
                assert!(pixels_for(img,[255,0,150])>0,"actual witness dots missing on LOD{lod}");
                assert!(pixels_for(img,[255,241,95])>0,"ring missing on LOD{lod}");
                let orange=img.px.iter().filter(|p|p[0]>100 && p[0]>p[2].saturating_add(75) && p[1]>p[2].saturating_add(25)).count();
                let blue=img.px.iter().filter(|p|p[2]>100 && p[2]>p[0].saturating_add(65) && p[1]>p[0].saturating_add(25)).count();
                assert!(orange>25 && blue>25,"both contact parts should remain visible on LOD{lod}");
            }
            let (a,b)=make(&[],[None,None]);
            assert_eq!(pixels_for(&a,[255,0,150])+pixels_for(&b,[255,0,150]),0);
            assert_eq!(pixels_for(&a,[255,241,95])+pixels_for(&b,[255,241,95]),0);
        }
        assert!(lower,"test must actually draw a named lower tier");
    }

    #[test]
    fn same_bone_fold_colors_skin_beyond_witness_triangles() {
        let mut body=crate::bodies::walker("self fold picture");
        body["limbs"][0]["articulation"]["each"]["cone"]=json!(180);
        let recipe=seeded(body,false,"bone:fore_lower_L.rotation",
            json!([[0,0,0,0],[0.5,-150,0,0],[1,-150,0,0]]));
        let res=crate::pipeline::build_review_asset(&recipe,&crate::BuildOptions{checks:crate::checks::Plan::none(),..Default::default()}).unwrap();
        let voxel=res.asset.report["voxel"].as_f64().unwrap()*res.report["metersPerUnit"].as_f64().unwrap();
        let actual=crate::touches::overlap_review::inspect(&res.glb,&recipe,&res.clips,voxel).unwrap();
        let mut event=actual.rows["act"]["events"].as_array().unwrap().iter()
            .find(|e|e["bone"]==e["into"] && e["between"][0]==e["between"][1])
            .expect("the stock elbow really folds into the same bone's skin").clone();
        event["clip"]=json!("act");
        let pic=actual.picture(&event).unwrap();
        assert_eq!(pic.points.len(),2);
        for side in [0,1] {
            let n=pic.colors.iter().filter(|&&c|c==side).count();
            // Previously only the three corners of each witness triangle
            // were colored for same-bone folds, obscuring the actual skin.
            assert!(n>3,"same-bone side {side} must color real skin beyond the triangle: {n}");
        }
    }

    #[test]
    fn ground_picture_has_level_floor_and_red_samples() {
        let mut body=crate::bodies::walker("picture floor");
        body["rig"]["constraints"]["tail_0"]=json!({"translation":[[0,0],[-1.35,0],[0,0]]});
        let recipe=seeded(body,true,
            "bone:tail_0.translation",json!([[0,0,0,0],[0.5,0,-1.35,0],[1,0,-1.35,0]]));
        let dir=std::env::temp_dir().join(format!("gb-inspect-ground-picture-{}",std::process::id()));
        let report=inspect(&recipe,&dir,None,8).unwrap();
        let row=report["events"].as_array().unwrap().iter().find(|e|e["kind"]=="ground" && e["bone"]=="tail_0").unwrap()["row"].as_u64().unwrap() as usize;
        let (w,h,p)=Image::load_png(&gb_core::file_access::read(dir.join("inspect.png")).unwrap()).unwrap();
        let y=28+(row-1)*360+180;
        assert!(y<h);
        for x0 in [0,540] {
            let floor=(x0..x0+540).filter(|&x|p[(y*w+x)*4..(y*w+x)*4+3]==[45,45,45]).count();
            assert!(floor>150,"level floor reference missing");
            let below=(y+2..28+row*360).flat_map(|y|(x0..x0+540).map(move|x|(y*w+x)*4)).filter(|&i|p[i..i+3]==[230,30,30]).count();
            assert!(below>10,"below-floor witness dots missing");
        }
        gb_core::file_access::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn strain_picture_preserves_dark_landmarks_and_colored_patch() {
        let mut body=crate::bodies::swimmer("picture strain");
        body["rig"]["constraints"]["fin_1_R"]=json!({"translation":[[-0.55,0],[0,0],[0,0]]});
        let recipe=seeded(body,false,
            "bone:fin_1_R.translation",json!([[0,0,0,0],[0.5,-0.55,0,0],[1,-0.55,0,0]]));
        let dir=std::env::temp_dir().join(format!("gb-inspect-strain-picture-{}",std::process::id()));
        let report=inspect(&recipe,&dir,None,1).unwrap();
        assert_eq!(report["events"][0]["kind"],"stretch");
        let (w,_,p)=Image::load_png(&gb_core::file_access::read(dir.join("inspect.png")).unwrap()).unwrap();
        // The stock swimmer has two dark eyes near its head, away from the fin's ring.
        let dark=(60..160).flat_map(|y|(140..350).map(move|x|(y*w+x)*4)).filter(|&i|p[i..i+3].iter().all(|&c|c<95)).count();
        let pink=p.chunks_exact(4).filter(|c|c[0]>170 && c[1]<70 && c[2]>90).count();
        assert!(dark>10,"dark eye landmarks disappeared: {dark}");
        assert!(pink>100,"strain patch missing: {pink}");
        gb_core::file_access::remove_dir_all(dir).unwrap();
    }

}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "inspect" => &[
            ("peakTime", "Seconds into the clip at the measured peak."),
            ("overlapFindings", "Ordinary exported overlap findings in check's priority order; inspect sheet may show only a subset."),
            ("restAt", "Dense event rest location in recipe units for matching a deformation region; exported overlap witnesses retain metres and LOD identity. Build-report dense locations are in metres."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
