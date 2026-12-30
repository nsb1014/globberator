//! Visualize clipping and deformation on the dense animated recipe. Markers
//! stay attached to measured vertices even when hidden inside a mesh.
use crate::{diag, gates, strain};
use anyhow::{ensure, Result};
use gb_core::{math::*, Recipe};
use gb_render::{camera_for, contact_sheet, from_asset, render, Camera, Image, Options};
use serde_json::{json, Value};
use std::path::Path;

// Give blocking declarations first claim on the total row budget. Divide
// the remaining rows as before, preserving both kinds of advisory feedback.
fn review_rows(
    mut clipping: Vec<Value>,
    mut patches: Vec<strain::Finding>,
    top: usize,
) -> Vec<strain::Finding> {
    clipping.sort_by(|a, b| {
        (b["severity"] == "warning").cmp(&(a["severity"] == "warning"))
            .then_with(|| b["depthOfHeight"].as_f64().unwrap()
                .total_cmp(&a["depthOfHeight"].as_f64().unwrap()))
    });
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
    let quota = (remaining / 2)
        .max(remaining.saturating_sub(clipping.len()))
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

/// Each row pairs the posed creature with an isolated view of the affected region.
/// No detected events still yields a labelled rest view.
pub fn inspect(
    recipe: &Recipe,
    out: &Path,
    clips: Option<Vec<String>>,
    top: usize,
) -> Result<Value> {
    inspect_mode(recipe, out, clips, top, false)
}

/// Draft-only comparison entry point. The ordinary inspect path above remains
/// unchanged until the blinded evidence review decides whether these views earn
/// their place.
#[doc(hidden)]
pub fn inspect_prototype(recipe: &Recipe, out: &Path, clips: Option<Vec<String>>, top: usize) -> Result<Value> {
    inspect_mode(recipe, out, clips, top, true)
}

fn inspect_mode(recipe: &Recipe, out: &Path, clips: Option<Vec<String>>, top: usize, prototype: bool) -> Result<Value> {
    ensure!(
        (1..=12).contains(&top),
        "inspect --top must be 1 through 12"
    );
    ensure!(
        clips.as_ref().is_none_or(|c| !c.is_empty()),
        "inspect needs a nonempty clip selection"
    );
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let subset = clips.is_some();
    let clips = gb_motion::build_clips(&asset, recipe, clips.as_deref())?;
    ensure!(!clips.is_empty(), "no clips to inspect");
    let voxel = asset.report["voxel"].as_f64().unwrap();
    let mpu = gb_game::resolve_scale(&asset, recipe, None)?.meters_per_unit;
    let rules = crate::deformations::Rules::read(recipe, &asset, &clips, subset, 1., mpu)?;
    let mut visuals = diag::PeakVisuals::new();
    let clipping = if prototype {
        diag::clipping_with_visual(&asset, &clips, 15.0, 6, voxel, &rules, Some(&mut visuals))
    } else {
        diag::clipping_with_rules(&asset, &clips, 15.0, 6, voxel, &rules)
    };
    let collisions = gates::clipping_flags(&clipping);
    let patches = strain::find(&asset, &clips, &rules);
    let declared = rules.reviewed(collisions.iter().chain(patches.iter().map(|p| &p.flag)), &clips, |clip, check| {
        if check == "overlap" { clipping["clips"][&clip.name]["frames"].as_u64().map(|n| n as usize) }
        else { Some(clip.times.len()) }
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
    for (i, strain::Finding { flag: mut e, faces }) in rows.into_iter().enumerate() {
        let patch = !faces.is_empty();
        let clip = clips.iter().find(|c| e["clip"] == c.name).unwrap();
        let time = e["peakTime"].as_f64().unwrap();
        let mut scene = from_asset(&asset, Some(clip), time, None)?;
        let (min, max) = scene.bounds();
        let bone = e["bone"].as_str().unwrap();
        let src = asset.bone_index[bone];
        let into = e["into"].as_str();
        let other = into.map(|n| asset.bone_index[n]);
        let mesh = &mut scene.meshes[0];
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
        if prototype {
            let visual = visuals.get(&(clip.name.clone(), e["kind"].as_str().unwrap().to_owned(), v, time.to_bits()));
            if !patch {
                ensure!(visual.is_some_and(|p| p.vertices.len() == e["peakVertices"].as_u64().unwrap() as usize),
                    "prototype did not retain the selected peak group's samples");
            }
            let (whole, detail) = prototype_views(
                &scene.meshes[0], &asset, &owner, &e, v, &faces, visual, min, max,
                separated.is_some() || e["depthInterpretation"] == "distantRayExit", voxel, &opts,
                gb_motion::loose::authored_root_at(clip, time).map(|p| p.0),
            );
            let ray = separated.is_some() || e["depthInterpretation"] == "distantRayExit";
            let headline = if ray { format!("#{} {:.4}s NOT PROOF OF A COLLISION", i+1, time) }
                else { format!("#{} {} {:.4}s  {metric}", i+1, clip.name, time) };
            tiles.push((label(&headline), whole));
            tiles.push((label(&format!("{bone} / {}", into.or_else(|| patch.then(|| e["kind"].as_str().unwrap())).unwrap_or("below ground"))), detail));
        } else {
        let cam = camera_for("three_quarter", min, max, None, None, aspect);
        let mut overview = render(&scene.meshes, &cam, &opts);
        mark(&mut overview, &cam, at);
        tiles.push((
            label(&format!("#{} {} {:.4}s  {metric}", i + 1, clip.name, time)),
            overview,
        ));

        // Remove unrelated skin, including foreground occluders. Keep boundary
        // triangles to avoid losing isolated contact points at ownership seams.
        let mesh = &mut scene.meshes[0];
        let mut marked = vec![false; owner.len()];
        for f in faces {
            for &j in &mesh.indices[3 * f..3 * f + 3] {
                marked[j as usize] = true;
            }
        }
        let selected = |j: usize| marked[j] || owner[j] == src || Some(owner[j]) == other;
        mesh.indices = mesh
            .indices
            .chunks_exact(3)
            .filter(|tri| tri.iter().any(|&j| selected(j as usize)))
            .flatten()
            .copied()
            .collect();
        for (j, rgb) in mesh.colors.chunks_exact_mut(3).enumerate() {
            if marked[j] {
                rgb.copy_from_slice(&[1., 0.02, 0.45]);
            } else if patch {
                continue;
            } else if owner[j] == src {
                let below = other.is_none() && (mesh.positions[3 * j + 1] as f64) < lo[1];
                rgb.copy_from_slice(if below {
                    &[1., 0., 0.]
                } else {
                    &[1., 0.26, 0.02]
                });
            } else if Some(owner[j]) == other {
                rgb.copy_from_slice(&[0.02, 0.38, 1.]);
            }
        }
        // Look across the contact normal to expose the intersection in profile.
        let n = [0, 1, 2].map(|k| mesh.normals[3 * v + k] as f64);
        let tangent = cross(n, [0., 1., 0.]);
        let dir = if patch && len(tangent) > 1e-6 {
            norm(n)
        } else if other.is_none() || len(tangent) < 1e-6 {
            [1., 0., 0.]
        } else {
            norm(tangent)
        };
        let radius = ((if patch { 0.08 } else { 0.15 }) * (hi[1] - lo[1]))
            .max(voxel * 6.)
            .max(2. * e["depth"].as_f64().unwrap_or_default());
        let d = radius / 15f64.to_radians().sin();
        let close = Camera {
            eye: add(at, scale(dir, d)),
            target: at,
            near: d * 0.01,
            far: d * 10.,
            fov_deg: 30.,
        };
        let mut detail = render(&scene.meshes, &close, &opts);
        mark(&mut detail, &close, at);
        tiles.push((
            label(&format!(
                "{bone} / {}",
                into.or_else(|| patch.then(|| e["kind"].as_str().unwrap()))
                    .unwrap_or("below ground")
            )),
            detail,
        ));
        }
        if let Some((axis, gap)) = separated {
            let look = format!("{} at {time:.4}s: inspect {bone} for a local fold. The ray exits on a separate patch.", clip.name);
            e["look"] = json!(look);
            e["depthInterpretation"] = json!("distantRayExit");
            e["patchSeparation"] =
                json!({"axis":axis,"lowerBound":gap,"units":"recipe","time":time});
        }
        e["at"] = json!(at);
        e["row"] = json!(i + 1);
        events.push(e);
    }
    let legend;
    let title = if tiles.is_empty() {
        let rest = from_asset(&asset, None, 0., None)?;
        let cam = camera_for("three_quarter", lo, hi, None, None, aspect);
        tiles.push(("Rest pose".into(), render(&rest.meshes, &cam, &opts)));
        "No qualifying events in sampled frames"
    } else if prototype {
        let collision = events.iter().any(|e| e["kind"] == "collision");
        let buried = events.iter().any(|e| e["kind"] == "collision" && e["depthInterpretation"] != "distantRayExit");
        let patch = events.iter().any(|e| e["kind"] == "compression" || e["kind"] == "stretch");
        let ground = events.iter().any(|e| e["kind"] == "ground");
        let mut labels = Vec::new();
        if collision { labels.push("Orange/blue parts"); }
        if buried { labels.push("Magenta buried (see-through)"); }
        if patch { labels.push("Pink strain"); }
        if ground { labels.push("Red below floor"); }
        legend = labels.join("   ");
        &legend
    } else {
        "Orange / blue = collision   Red = below floor   Pink = deformation   Ring = sample"
    };
    gb_core::file_access::create_dir_all(out)?;
    let file = out.join("inspect.png");
    contact_sheet(&tiles, 2, Some(title))?.save(&file)?;
    let (coverage, detail) = diag::review_coverage(&asset, &clips, &clipping, &Value::Null, true);
    let result = json!({"declaredDeformations":declared,"contactSheet": file, "events":events, "eventCount": count,
        "clips":clips.iter().map(|c| &c.name).collect::<Vec<_>>(), "units":"recipe","coverage":coverage});
    let mut saved = result.clone();
    saved["reviewCoverage"] = detail;
    gb_core::file_access::write(
        out.join("inspect.json"),
        crate::jsfmt::pretty(&saved) + "\n",
    )?;
    Ok(result)
}

// Presentation only: select a revealing camera using the touch direction
// and a small set of alternatives. Sample visibility here is not a clipping
// measurement and is never written into a finding.
fn prototype_views(mesh: &gb_render::RenderMesh, asset: &gb_rig::Asset, owner: &[usize], event: &Value,
    anchor: usize, faces: &[usize], visual: Option<&diag::PeakVisual>, lo: V3, hi: V3,
    separated: bool, voxel: f64, opts: &Options, root_rotation: Option<[f64;4]>) -> (Image, Image) {
    let aspect = opts.width as f64 / opts.height as f64;
    let center = lerp3(lo, hi, 0.5);
    let span = len(sub(hi, lo)).max(voxel * 8.);
    let point = |v: usize| [0,1,2].map(|k| mesh.positions[3*v+k] as f64);
    let at = point(anchor);
    let source = owner[anchor];
    let other = event["into"].as_str().and_then(|b| asset.bone_index.get(b).copied());
    let patch = !faces.is_empty();
    let ground = event["kind"] == "ground";
    // Ordinary pair findings group by region, except within one region.
    // Colour the actual two region surfaces rather than isolated bones in that case.
    let distinct_regions = event["between"].as_array().filter(|p| p.len()==2 && p[0]!=p[1]);
    let source_region = asset.region[anchor];
    let target_region = distinct_regions.and_then(|p| p.iter()
        .find(|n| n.as_str() != Some(asset.regions[source_region as usize].as_str()))
        .and_then(|n| asset.regions.iter().position(|s| n.as_str()==Some(s.as_str()))).map(|r| r as u32));
    let which = |v:usize| if let Some(target) = target_region {
        if asset.region[v]==source_region {0} else if asset.region[v]==target {1} else {2}
    } else if owner[v]==source {0} else if Some(owner[v])==other {1} else {2};

    let mut painted = mesh.clone();
    let mut marked = vec![false; owner.len()];
    for &f in faces { for &v in &mesh.indices[3*f..3*f+3] { marked[v as usize]=true; } }
    // Keep every triangle: context and silhouette must not vanish at ownership seams.
    for (v, rgb) in painted.colors.chunks_exact_mut(3).enumerate() {
        let dark = rgb.iter().copied().fold(0.0_f32, f32::max) < 0.18;
        let color = if patch && marked[v] { [1., 0.02, 0.45] }
            else if dark { continue; } // Keep naturally dark landmarks (eyes/nose).
            else if patch { [0.62,0.60,0.56] }
            else { match which(v) { 0=>[1.,0.26,0.02],1=>[0.02,0.38,1.],_=>[0.62,0.60,0.56] } };
        rgb.copy_from_slice(&color);
    }
    let measured: &[usize] = visual.map(|v|v.vertices.as_slice()).unwrap_or(&[]);
    let exit = visual.and_then(|v|v.exit).map(|d| root_rotation.map_or(d, |q|quat_rotate(q,d)));
    let normal = norm([0,1,2].map(|k|mesh.normals[3*anchor+k] as f64));
    let compression = event["kind"] == "compression";
    let primary = if patch { normal } else if ground { norm([if at[0]>=center[0] {1.} else {-1.},0.18,0.05]) }
        else { crate::touches::contact_view_direction(exit.unwrap_or(normal),at,center) };
    let primary = if primary[1].abs()>0.995 { norm([0.02,primary[1],0.12]) } else { primary };
    let mut dirs = vec![primary, [-primary[0],primary[1],-primary[2]],
        [1.,0.1,0.0],[-1.,0.1,0.0],[0.,0.12,1.],[0.,0.12,-1.],
        [0.12,0.85,0.25],[0.12,-0.85,0.25]];
    if ground { dirs = vec![[1.,0.18,0.05],[-1.,0.18,0.05]]; }
    if compression {
        dirs.extend([[0.35,0.85,0.35],[-0.35,0.85,0.35],[0.35,0.85,-0.35],[-0.35,0.85,-0.35]]);
    }
    let make_cam = |target:V3,dir:V3,d:f64| Camera { eye:add(target,scale(dir,d)),target,
        fov_deg:30.,near:(d*0.01).max(1e-6),far:10.*d };
    let full = |dir| make_cam(center,dir,gb_render::fit_box(lo,hi,center,dir,30.,aspect,0.90).max(span*0.25));
    // Probe a bounded number of already owned/marked surface points, not more
    // animation moments or more collision samples. Prefer seeing both parts.
    let mut groups = [vec![],vec![]];
    for v in 0..owner.len() {
        if patch { if marked[v] { groups[0].push(v); } }
        else { let k=which(v); if k<2 {groups[k].push(v);} }
    }
    let mut probes=groups.map(|g| {
        let step=(g.len()/24).max(1);
        g.into_iter().step_by(step).take(25).collect::<Vec<_>>()
    });
    probes[0].push(anchor);
    if let Some(v)=visual.and_then(|p|p.target) { probes[1].push(v); }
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
    // Use a genuinely different contextual angle when the chosen whole view
    // leaves too much of one surface hidden. Never cut away the rest of the body.
    let alternate=ranked.iter().find(|r|dot(r.1,dir)<0.8 && r.2 >= ranked[0].2*0.55);
    let close_dir=if compression || ground {dir} else {alternate.map_or(dir,|r|r.1)};
    let focus=measured.iter().copied().chain(std::iter::once(anchor))
        .chain(marked.iter().enumerate().filter_map(|(v,m)| (compression && *m).then_some(v)))
        .map(|v|len(sub(point(v),at))).fold(0.0_f64,f64::max);
    let radius=((if compression {0.14} else {0.24})*span).max(1.25*focus).max(voxel*8.);
    let detail_target = if ground { [at[0],at[1]*0.5,at[2]] } else {at};
    let detail_radius = if ground {radius.max(at[1].abs()*0.7)} else {radius};
    let mut detail = make_cam(detail_target,close_dir,detail_radius/15f64.to_radians().sin());
    if ground && detail.eye[1]<0.1*span { detail.eye[1]=0.1*span; }
    let camera=[full(dir),detail];
    let mut draw_opts=opts.clone();
    if ground { draw_opts.ground=true; } // existing rest-floor context, not a new ground check
    let images=camera.map(|cam| {
        let mut img=render(std::slice::from_ref(&painted),&cam,&draw_opts);
        if ground {
            // Reference line at y=0 through the sample depth, drawn over the
            // perspective image. The existing floor grid also gives spatial context.
            if let Some((_,y))=crate::motion_diagnose::dot_at(&mut img,&cam,[at[0],0.,at[2]],0,[45,45,45]) {
                if y>=24 && y<(img.h as i64-15) {
                    for x in 0..img.w { if (x/9)%2==0 { img.set(x,y as usize,[45,45,45]); img.set(x,y as usize+1,[45,45,45]); } }
                    img.fill(5,y as usize-13,94,12,[245,244,240]); img.text(7,y as usize-12,"FLOOR Y=0",1,[30,30,30]);
                }
            }
        }
        mark_radius(&mut img,&cam,at,[255,241,95],16);
        if !patch && !separated {
            // Actual vertices of the qualifying peak group; drawn on top,
            // explicitly see-through, not an asserted intersection surface.
            let color=if ground {[230,30,30]} else {[255,0,150]};
            for &v in measured { crate::motion_diagnose::dot_at(&mut img,&cam,point(v),2,color); }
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
fn mark(img: &mut Image, cam: &Camera, p: V3) {
    ring(img, cam, p, [255, 241, 95]);
}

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
            let clipping = vec![json!({"depthOfHeight":0.1}); 6];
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
}
