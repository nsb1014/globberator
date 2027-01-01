//! Repeatable inspection sheets in recipe coordinates. Numbers refer to bone
//! heads in the assembled skeleton, before export sockets are appended.
use crate::{diag, render::joint_camera, rom};
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_render::{
    contact_sheet, from_asset, raster::render_orthographic, render, Camera, Image, Options,
};
use gb_rig::Asset;
use serde_json::{json, Value};
use std::{collections::HashSet, path::Path};

const SIZE: usize = 600;
type Point = [i32; 2];
type Color = [u8; 3];
const INK: Color = [21, 40, 57];
const TEAL: Color = [15, 112, 111];
const ORANGE: Color = [164, 62, 19];
const WHITE: Color = [255; 3];

struct View {
    name: &'static str,
    right: V3,
    up: V3,
}
const FRONT: View = View {
    name: "Front    right +X   up +Y",
    right: [1., 0., 0.],
    up: [0., 1., 0.],
};
const SIDE: View = View {
    name: "Side     right -Z   up +Y",
    right: [0., 0., -1.],
    up: [0., 1., 0.],
};
const TOP: View = View {
    name: "Top      right +X   up -Z",
    right: [1., 0., 0.],
    up: [0., 0., -1.],
};

impl View {
    fn camera(&self, center: V3, extent: f64) -> Camera {
        Camera {
            target: center,
            eye: add(center, scale(cross(self.right, self.up), extent * 2.)),
            near: extent / 10.,
            far: extent * 5.,
            fov_deg: 30.,
        }
    }
    fn project(&self, p: V3, center: V3, extent: f64) -> Point {
        let d = scale(sub(p, center), SIZE as f64 / extent);
        let half = SIZE as f64 * 0.5;
        [
            (half + dot(d, self.right)).round() as i32,
            (half - dot(d, self.up)).round() as i32,
        ]
    }
}

fn line(img: &mut Image, a: Point, b: Point, color: Color, radius: i32) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let steps = dx.abs().max(dy.abs()).max(1);
    for i in 0..=steps {
        let x = a[0] + i * dx / steps;
        let y = a[1] + i * dy / steps;
        for j in -radius..=radius {
            for k in -radius..=radius {
                img.set((x + j) as usize, (y + k) as usize, color);
            }
        }
    }
}

// Search outward from each joint for an unoccupied label position. Even
// when two bones project to one point, each keeps a separate leader.
fn label_position(p: Point, used: &[Point], joints: &[Point]) -> Option<Point> {
    for r in 1i32..=26 {
        for i in -r..=r {
            for j in -r..=r {
                if i.abs().max(j.abs()) != r {
                    continue;
                }
                let [x, y] = [p[0] + i * 23, p[1] + j * 20];
                if !(34..SIZE as i32 - 34).contains(&x) || !(40..SIZE as i32 - 13).contains(&y) {
                    continue;
                }
                if used
                    .iter()
                    .any(|[u, v]| (x - u).abs() < 44 && (y - v).abs() < 23)
                {
                    continue;
                }
                if joints
                    .iter()
                    .any(|[u, v]| (x - u).abs() < 23 && (y - v).abs() < 14)
                {
                    continue;
                }
                return Some([x, y]);
            }
        }
    }
    None
}

fn overlay(img: &mut Image, asset: &Asset, points: &[Point], selected: &[usize]) {
    for (i, b) in asset.bones.iter().enumerate() {
        if let Some(p) = b.parent {
            line(img, points[p], points[i], WHITE, 2);
            line(img, points[p], points[i], INK, 1);
        }
    }
    let mut places = Vec::new();
    let mut labels = vec![];
    for i in selected
        .iter()
        .copied()
        .chain((0..points.len()).filter(|i| !selected.contains(i)))
    {
        let p = points[i];
        let color = if selected.contains(&i) { ORANGE } else { TEAL };
        line(img, p, p, WHITE, 5);
        line(img, p, p, color, 3);
        if let Some(at) = label_position(p, &places, points) {
            line(img, p, at, color, 0);
            places.push(at);
            labels.push((at, color, (i + 1).to_string()));
        }
    }
    for ([x, y], color, id) in labels {
        let half = id.len() * 6;
        img.fill(
            x as usize - half - 3,
            y as usize - 10,
            half * 2 + 6,
            20,
            color,
        );
        img.text(x as usize - half, y as usize - 7, &id, 2, WHITE);
    }
}

/// Rotation status is deliberately not a general mobility verdict: slide,
/// translation, scale and loose-skin channels have their own declarations.
fn map_status(row: &gb_rig::joint_limits::JointRow) -> (&'static str, Color) {
    use gb_rig::joint_limits::{Limit, RotationIntent};
    match &row.intent.rotation {
        RotationIntent::Undeclared => ("undeclared", ORANGE),
        RotationIntent::Unresolved { .. } => ("unresolved", PLUM),
        RotationIntent::Declared { limit, .. } => match limit {
            Limit::Fixed => ("fixed", INK),
            Limit::Hinge { min, max, .. } if *min == 0. && *max == 0. => ("declaredZero", INK),
            Limit::Swing { cone, twist, .. } if *cone == 0. && *twist == [0.,0.] => ("declaredZero", INK),
            _ => ("declaredRange", TEAL),
        }
    }
}

/// Quick, paged map for selecting actual assembled joint names. No ROM sweep,
/// skin-weight renders, or animation bake. Each page labels a bounded subset
/// on the same full skeleton; explicitly report any omitted labels.
pub fn joint_map(recipe: &Recipe, out: &Path, names: Option<Vec<String>>) -> Result<Value> {
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let body = crate::reach::Body::new(recipe, &asset)?;
    let limits = limit_rows(&body);
    let resolved = crate::resolve::joints(recipe, &asset);
    let revision = crate::resolve::revision(recipe)?;
    let (mut lo, mut hi) = asset.bounds();
    for b in &asset.bones {
        for a in 0..3 {
            lo[a] = lo[a].min(b.rest[a]);
            hi[a] = hi[a].max(b.rest[a]);
        }
    }
    let center = lerp3(lo, hi, 0.5);
    let extent = sub(hi, lo).into_iter().fold(1e-6, f64::max) * 1.22;
    let chosen: Vec<usize> = if let Some(names) = names {
        let mut seen = HashSet::new();
        names.iter().map(|name| {
            ensure!(seen.insert(name), "duplicate joint {name}");
            asset.bone_index.get(name).copied().with_context(|| format!("unknown joint {name}; use rig resolve"))
        }).collect::<Result<_>>()?
    } else {
        (0..asset.bones.len()).collect()
    };
    ensure!(!chosen.is_empty(), "no joints available");
    let rest = from_asset(&asset, None, 0., None)?;
    let views = [FRONT, SIDE, TOP];
    let opts = Options { width: SIZE, height: SIZE, ground: false, ..Default::default() };
    let mut backdrops = vec![];
    for view in &views {
        let mut im = render_orthographic(&rest.meshes, &view.camera(center, extent), &opts, extent);
        let points: Vec<_> = asset.bones.iter().map(|b| view.project(b.rest, center, extent)).collect();
        for (i,b) in asset.bones.iter().enumerate() {
            if let Some(p) = b.parent {
                line(&mut im, points[p], points[i], WHITE, 2);
                line(&mut im, points[p], points[i], [130,130,130], 1);
            }
        }
        backdrops.push((im, points));
    }
    gb_core::file_access::create_dir_all(out)?;
    let mut pages = vec![];
    for (page, chunk) in chosen.chunks(24).enumerate() {
        let mut tiles = vec![];
        let mut omitted = vec![];
        for (view,(base, points)) in views.iter().zip(&backdrops) {
            let mut im = base.clone();
            let p: Vec<_> = chunk.iter().map(|&i| points[i]).collect();
            let mut places = vec![];
            let mut labels = vec![];
            let mut missing = vec![];
            for &i in chunk {
                let (_,color) = map_status(&body.joint_table.rows[i]);
                line(&mut im, points[i], points[i], WHITE, 5);
                line(&mut im, points[i], points[i], color, 3);
                if let Some(at) = label_position(points[i], &places, &p) {
                    line(&mut im, points[i], at, color, 0);
                    places.push(at);
                    labels.push((at,color,(i+1).to_string()));
                } else {
                    missing.push(i+1);
                }
            }
            for ([x,y], color, id) in labels {
                let half = id.len()*6;
                im.fill(x as usize-half-3, y as usize-10, half*2+6, 20, color);
                im.text(x as usize-half, y as usize-7, &id, 2, WHITE);
            }
            omitted.push(json!({"view":view.name,"ids":missing}));
            tiles.push((view.name.to_string(), im));
        }
        let path = out.join(format!("joint-map-{:03}.png", page+1));
        contact_sheet(&tiles, 3, Some("Rotation: orange undeclared   Plum unresolved   Ink fixed/zero   Teal declared range"))?.save(&path)?;
        pages.push(json!({"sheet":path,"ids":chunk.iter().map(|i|i+1).collect::<Vec<_>>(),"omittedLabels":omitted}));
    }
    let rows:Vec<_> = resolved.into_iter().enumerate().map(|(i,r)| {
        let (status,_) = map_status(&body.joint_table.rows[i]);
        let joint = &body.joint_table.rows[i];
        let mut limit = limits[i].clone();
        let obj = limit.as_object_mut().unwrap();
        obj.remove("joint");
        if joint.intent.translation.source.is_none() { obj.remove("translation"); }
        if joint.intent.scale.source.is_none() { obj.remove("scale"); }
        if let gb_rig::joint_limits::RotationIntent::Declared { source, .. } = &joint.intent.rotation {
            obj.insert("sourcePath".into(), json!(source));
        }
        json!({"id":i+1,"name":r["name"],"parent":r["parent"],"owner":r["owner"],"rest":r["rest"],
            "rotationStatus":status,"limit":limit})
    }).collect();
    let report = json!({"revision":revision,"pages":pages,"joints":rows,
        "restFrame":"assembledGround; recipe units, +Y up, +Z forward",
        "use":"Numbers are temporary sheet labels for this recipe revision. Copy joint names into rig.constraintGroups[].joints or rig.constraints; never use numbers. Re-run after recipe edits. Colors represent rotation only; inspect the row for translation, scale and specialized movement. Omitted translation and scale mean undeclared zero translation and unit scale."});
    gb_core::file_access::write(out.join("joint-map.json"), crate::jsfmt::pretty(&report)+"\n")?;
    Ok(report)
}

/// Centreline, station IDs, local axes (orange lateral, teal up, ink
/// tangent), section boundaries and spine mount normals, from the layout's
/// own frame evaluator. `shift` carries recipe coordinates to the asset's.
fn spine_overlay(img: &mut Image, spine: &gb_core::Spine, recipe: &Recipe, view: &View, center: V3, extent: f64, shift: V3) -> Result<()> {
    use crate::spine_report::{boundary, frame_at_u, normal};
    let at = |p: V3| view.project(add(p, shift), center, extent);
    let n = 64;
    let centres: Vec<V3> = (0..=n).map(|k| frame_at_u(spine, k as f64 / n as f64).center).collect();
    for w in centres.windows(2) { line(img, at(w[0]), at(w[1]), WHITE, 2); line(img, at(w[0]), at(w[1]), INK, 1); }
    let mut labels = vec![];
    for (i, st) in spine.stations.iter().enumerate() {
        let f = spine.frame_at_arc(spine.arc[i]);
        let ring: Vec<Point> = (0..=36).map(|k| at(boundary(&f, k as f64 * 10.0, 1.0))).collect();
        for w in ring.windows(2) { line(img, w[0], w[1], [120, 120, 120], 0); }
        let r = 0.8 * f.w.max(f.h);
        let c = at(f.center);
        line(img, c, at(add(f.center, scale(f.tangent, r))), INK, 1);
        line(img, c, at(add(f.center, scale(f.up, r))), TEAL, 1);
        line(img, c, at(add(f.center, scale(f.lateral, r))), ORANGE, 1);
        line(img, c, c, WHITE, 4);
        line(img, c, c, INK, 2);
        labels.push((c, st.id.clone()));
    }
    for item in recipe.limbs().iter().chain(recipe.parts().iter().filter(|p| p.get("on").is_none() && p.get("onLimb").is_none())) {
        let Some(mount) = item.get("mount").filter(|m| m.get("bind").is_some()) else { continue };
        let theta = gb_core::json::f(mount, "theta", 0.0);
        let mp = spine.mount_point(mount, 1.0)?;
        let tip = add(mp.point, scale(normal(&mp.frame, theta, 1.0), 0.12 * extent));
        line(img, at(mp.point), at(tip), ORANGE, 1);
        line(img, at(mp.point), at(mp.point), ORANGE, 3);
    }
    for ([x, y], id) in labels {
        let w = id.len() * 6 + 6;
        let (x, y) = ((x + 8).max(0) as usize, (y - 18).max(0) as usize);
        img.fill(x, y, w, 16, INK);
        img.text(x + 3, y + 3, &id, 1, WHITE);
    }
    Ok(())
}

const PLUM: Color = [128, 38, 110];

/// Rotate `v` about unit `axis` by `angle` radians.
fn turn(v: V3, axis: V3, angle: f64) -> V3 {
    let (c, s) = (angle.cos(), angle.sin());
    add(add(scale(v, c), scale(cross(axis, v), s)), scale(axis, dot(axis, v) * (1.0 - c)))
}

/// The rest direction a joint's limit acts on: towards its first child, or
/// away from its parent at a leaf.
fn limit_arm(body: &crate::reach::Body, b: usize) -> Option<V3> {
    let child = (0..body.names.len()).find(|&c| body.parent[c] == Some(b));
    let d = match (child, body.parent[b]) {
        (Some(c), _) => sub(body.rest[c], body.rest[b]),
        (None, Some(p)) => sub(body.rest[b], body.rest[p]),
        _ => return None,
    };
    (len(d) > 1e-9).then_some(d)
}

/// Skeleton-only draft: bones on a blank tile, authored joint axes (orange
/// x, teal y, ink z) and every limit, hinge arcs and swing cones, in plum.
fn limits_overlay(img: &mut Image, asset: &Asset, body: &crate::reach::Body, view: &View, center: V3, extent: f64) {
    let at = |p: V3| view.project(p, center, extent);
    for (b, p) in body.parent.iter().enumerate() {
        if let Some(p) = *p { line(img, at(body.rest[p]), at(body.rest[b]), [150, 150, 150], 1); }
    }
    let reach = 0.04 * extent;
    for jt in &asset.layout.skeleton.joints {
        let Some(&b) = asset.bone_index.get(&jt.name) else { continue };
        let o = body.rest[b];
        for (axis, color) in jt.axes.iter().zip([ORANGE, TEAL, INK]) {
            line(img, at(o), at(add(o, scale(*axis, reach))), color, 0);
        }
    }
    for (b, limit) in body.limits.iter().enumerate() {
        let o = body.rest[b];
        let Some(d) = limit_arm(body, b) else { continue };
        let r = len(d).min(0.12 * extent);
        let d = scale(norm(d), r);
        match limit {
            crate::reach::Limit::Free|crate::reach::Limit::Zero => continue,
            crate::reach::Limit::Fixed => { line(img, at(o), at(o), PLUM, 3); }
            crate::reach::Limit::Hinge { axis, min, max, .. } => {
                let n = 24;
                let arc: Vec<Point> = (0..=n).map(|k| at(add(o, turn(d, *axis, min + (max - min) * k as f64 / n as f64)))).collect();
                for w in arc.windows(2) { line(img, w[0], w[1], PLUM, 1); }
                line(img, at(o), arc[0], PLUM, 0);
                line(img, at(o), arc[n], PLUM, 0);
                line(img, at(o), at(add(o, scale(*axis, 0.6 * r))), TEAL, 1);
            }
            crate::reach::Limit::Swing { axis, cone, .. } => {
                let a = norm(*axis);
                let side = norm(cross(a, if a[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
                let edge = turn(scale(a, r), side, *cone);
                let ring: Vec<Point> = (0..=32).map(|k| at(add(o, turn(edge, a, k as f64 * std::f64::consts::TAU / 32.0)))).collect();
                for w in ring.windows(2) { line(img, w[0], w[1], PLUM, 1); }
                line(img, at(o), at(add(o, scale(a, r))), PLUM, 0);
            }
        }
        line(img, at(o), at(add(o, d)), INK, 1);
        line(img, at(o), at(o), WHITE, 3);
        line(img, at(o), at(o), INK, 1);
    }
}

/// Each actual joint's editable authority, in rest-world axes and degrees
/// from bind. Undeclared zero and unresolved declarations remain distinct.
fn limit_rows(body: &crate::reach::Body) -> Value {
    use crate::reach::Limit;
    let r = |v: f64| (v.to_degrees() * 1e6).round() / 1e6;
    let rows: Vec<Value> = body.limits.iter().enumerate().map(|(b,l)| {
        let joint=&body.joint_table.rows[b];
        let row=match l{
            Limit::Free=>json!({"kind":"free","referenceFrame":joint.intent.reference_frame()}),
            Limit::Fixed=>json!({"kind":"fixed"}),
            Limit::Zero=>match &joint.intent.rotation{
                gb_rig::joint_limits::RotationIntent::Unresolved{source,reason}=>json!({"kind":"unresolved","sourcePath":source,"reason":reason,"effectiveDegrees":[0,0]}),
                _=>json!({"kind":"undeclared","effectiveDegrees":[0,0]}),
            },
            Limit::Hinge { axis, min, max, reference } => json!({"kind": "hinge", "axis": axis, "min": r(*min), "max": r(*max), "restBend": r(*reference)}),
            Limit::Swing { axis, cone, twist } => json!({"kind": "swing", "axis": axis, "cone": r(*cone), "twist": [r(twist[0]), r(twist[1])]}),
        };
        let mut row = row;
        row["joint"] = json!(body.names[b]);
        row["source"] = json!(body.sources[b]);
        row["translation"]=json!(joint.intent.translation);
        row["scale"]=json!(joint.intent.scale);
        if let Some(native)=&joint.linear_slide{row["linearSlide"]=json!(native);}
        if let Some(native)=&joint.surface_glide{row["surfaceGlide"]=json!(native);}
        if let Some(native)=&joint.native_loose{row["nativeLoose"]=json!(native);}
        row
    }).collect();
    json!(rows)
}

/// Standard glTF playback reproduces the baked channels; the generated
/// scene extras also preserve the actual resolved motion contract for audit.
/// The original authored frames/rules remain recipe editor data.
fn runtime_report(asset: &Asset, body: Option<&crate::reach::Body>) -> Value {
    let editor: Vec<Value> = asset.layout.skeleton.joints.iter().filter_map(|jt| {
        let mut kept = vec![];
        if jt.axes.iter().zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]).any(|(a, e)| len(sub(*a, e)) > 1e-9) { kept.push("frame"); }
        if jt.constraint.is_some() { kept.push("constraint"); }
        if jt.station.is_some() { kept.push("station"); }
        if !jt.contacts.is_empty() { kept.push("contacts"); }
        (!kept.is_empty()).then(|| json!({"joint": jt.name, "recipeOnly": kept}))
    }).collect();
    let limited: Vec<&String> = body.map(|b| b.limits.iter().enumerate()
        .filter(|(_, l)| !matches!(l, crate::reach::Limit::Free)).map(|(i, _)| &b.names[i]).collect()).unwrap_or_default();
    json!({
        "reproduces": ["bone names", "parent indices", "rest positions as translation-only inverse binds",
            "skin weights", "baked clip transforms"],
        "exportMetadata":["resolved joint motion intent"],
        "note":"Standard glTF playback does not enforce these declared ranges; the Globberator actual export check reads the metadata.",
        "recipeOnly":["authored joint frames and declarations","station bindings","contacts","mirror and repeat rules"],
        "limitedJoints": limited, "joints": editor,
    })
}

fn mirror(asset: &Asset, name: &str) -> Option<usize> {
    let other = if let Some(s) = name.strip_suffix("_L") {
        format!("{s}_R")
    } else {
        format!("{}_L", name.strip_suffix("_R")?)
    };
    asset.bone_index.get(&other).copied()
}

fn inventory(asset: &Asset, sweep: &[rom::Joint]) -> (Vec<Value>, Vec<[usize; 2]>) {
    let mut stats = vec![(0usize, 0f32); asset.bones.len()];
    for (&i, &weight) in asset.skin_index.iter().zip(&asset.skin_weight) {
        if weight > 0. {
            let s = &mut stats[i as usize];
            s.0 += 1;
            s.1 = s.1.max(weight);
        }
    }
    let mut pairs = vec![];
    let joints=asset.bones.iter().enumerate().map(|(i,b)| {
        let mirrored=mirror(asset,&b.name);
        if let Some(k)=mirrored.filter(|&k| k>i) {pairs.push([i+1,k+1]);}
        let name=|p:usize|asset.bones[p].name.as_str();
        let j=sweep.iter().find(|j|j.bone==i);
        json!({"id":i+1, "name":b.name, "parent":b.parent.map(name), "parentId":b.parent.map(|p|p+1),
               "mirror":mirrored.map(name), "mirrorId":mirrored.map(|m|m+1),
               "rest":sub(b.rest,[0.,asset.ground,0.]), "groundedRest":b.rest,
               "weightedVertices":stats[i].0,"maxWeight":stats[i].1,
               "axes":j.map(|j|json!({"bend":j.poses[0].0,"side":j.poses[2].0,"twist":j.poses[4].0})),
               "range":j.map(|j|j.range)})
    }).collect();
    (joints, pairs)
}

fn select(
    asset: &Asset,
    names: Option<Vec<String>>,
    top: usize,
    summary: &Value,
) -> Result<Vec<usize>> {
    ensure!(
        (1..=12).contains(&top),
        "rig inspect --top must be 1 through 12"
    );
    if let Some(names) = names {
        ensure!(
            (1..=12).contains(&names.len()),
            "choose 1 through 12 joints"
        );
        let mut seen = HashSet::new();
        return names
            .iter()
            .map(|n| {
                ensure!(seen.insert(n), "duplicate joint {n}");
                asset.bone_index.get(n).copied().with_context(|| {
                    format!("unknown joint {n}. Use describe RECIPE for bone names")
                })
            })
            .collect();
    }
    let mut selected: Vec<_> = summary["joints"]
        .as_array()
        .unwrap()
        .iter()
        .take(top)
        .map(|j| asset.bone_index[j["bone"].as_str().unwrap()])
        .collect();
    if selected.is_empty() {
        selected.extend(
            (0..asset.bones.len())
                .filter(|&b| asset.bones[b].parent.is_some())
                .take(top),
        );
    }
    ensure!(!selected.is_empty(), "no joints available");
    Ok(selected)
}

/// Render four sheets plus a machine-readable index. All output names are fixed
/// so arbitrary bone names remain safe to display.
pub fn inspect(
    recipe: &Recipe,
    out: &Path,
    joints: Option<Vec<String>>,
    top: usize,
) -> Result<Value> {
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let (sweep, clip, summary) = rom::sweep(&asset, recipe, &diag::appendages(recipe, &asset));
    let selected = select(&asset, joints, top, &summary)?;
    let count = |n:usize| selected.len().checked_mul(n).ok_or_else(||anyhow::anyhow!("joint review requested {} joints; exceeds addressable tile count; select fewer joints",selected.len()));
    gb_render::picture_size::sheet(380,380,count(3)?,3,true)?;
    gb_render::picture_size::sheet(244,214,count(7)?,7,true)?;
    let (index, pairs) = inventory(&asset, &sweep);
    let (mut lo, mut hi) = asset.bounds();
    for b in &asset.bones {
        for i in 0..3 {
            lo[i] = lo[i].min(b.rest[i]);
            hi[i] = hi[i].max(b.rest[i]);
        }
    }
    let center = lerp3(lo, hi, 0.5);
    let extent = sub(hi, lo).into_iter().fold(1e-6, f64::max) * 1.22;
    let mut rest = from_asset(&asset, None, 0., None)?;
    let options = |width, height| Options {
        width,
        height,
        ground: false,
        ..Default::default()
    };
    let mut clay = vec![];
    let mut skeleton = vec![];
    let mut spine_tiles = vec![];
    let spine = asset.layout.spine.clone();
    // Joint limits for the skeleton-only draft; a rig the reach solver cannot
    // read still gets its other sheets.
    let body = crate::reach::Body::new(recipe, &asset);
    let mut limit_tiles = vec![];
    // Recipe to asset coordinates.
    let shift = [0.0, asset.ground, 0.0];
    for view in [FRONT, SIDE, TOP] {
        let mut image = render_orthographic(
            &rest.meshes,
            &view.camera(center, extent),
            &options(SIZE, SIZE),
            extent,
        );
        clay.push((view.name.to_string(), image.clone()));
        if let Some(sp) = &spine {
            let mut tile = image.clone();
            spine_overlay(&mut tile, sp, recipe, &view, center, extent, shift)?;
            spine_tiles.push((view.name.to_string(), tile));
        }
        let points: Vec<_> = asset
            .bones
            .iter()
            .map(|b| view.project(b.rest, center, extent))
            .collect();
        overlay(&mut image, &asset, &points, &selected);
        skeleton.push((view.name.to_string(), image));
        if let Ok(body) = &body {
            let mut tile = Image::new(SIZE, SIZE, [245, 244, 240]);
            limits_overlay(&mut tile, &asset, body, &view, center, extent);
            limit_tiles.push((view.name.to_string(), tile));
        }
    }

    let mut weights = vec![];
    let mut articulation = vec![];
    let mut details = vec![];
    for &b in &selected {
        let name = &asset.bones[b].name;
        let label = format!("#{} {name}", b + 1);
        let w: Vec<f32> = (0..asset.vertex_count())
            .map(|v| {
                (4 * v..4 * v + 4)
                    .filter(|&k| asset.skin_index[k] as usize == b)
                    .map(|k| asset.skin_weight[k])
                    .sum()
            })
            .collect();
        rest.meshes[0].heat = Some(w);
        let side = if asset.bones[b].rest[0] < 0. {
            View {
                name: "Side from -X",
                right: [0., 0., 1.],
                up: SIDE.up,
            }
        } else {
            SIDE
        };
        for (v, view) in [FRONT, side, TOP].iter().enumerate() {
            let title = if v == 0 {
                label.chars().take(30).collect()
            } else {
                view.name.into()
            };
            let image = render_orthographic(
                &rest.meshes,
                &view.camera(center, extent),
                &options(380, 380),
                extent,
            );
            weights.push((title, image));
        }
        let tested = sweep.iter().position(|j| j.bone == b);
        let row = summary["joints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["bone"] == *name);
        details.push(json!({"id":b+1,"name":name,"rom":row}));
        let cam = joint_camera(&asset, name).unwrap_or_else(|_| FRONT.camera(center, extent));
        for t in 0..=6 {
            let mut img = Image::new(244, 214, [245, 244, 240]);
            let title = if t == 0 {
                label.chars().take(19).collect()
            } else if let Some(k) = tested {
                format!(
                    "{} {:+.0} deg",
                    rom::POSES[t - 1],
                    sweep[k].poses[t - 1].1.to_degrees()
                )
            } else {
                "Unscored".into()
            };
            if t == 0 || tested.is_some() {
                let time = if t == 0 {
                    0.
                } else {
                    rom::pose_time(tested.unwrap(), t - 1)
                };
                let scene = from_asset(&asset, Some(&clip), time, None)?;
                let tile = render(&scene.meshes, &cam, &options(244, 192));
                img.blit(&tile, 0, 22);
            }
            articulation.push((title, img));
        }
    }
    gb_core::file_access::create_dir_all(out)?;
    let save = |file: &str, tiles: &[(String, Image)], cols, title: &str| -> Result<_> {
        let path = out.join(file);
        contact_sheet(tiles, cols, Some(title))?.save(&path)?;
        Ok(path)
    };
    let spine_sheet = if spine_tiles.is_empty() { Value::Null } else {
        json!(save("spine.png", &spine_tiles, 3, "Spine    Stations and centreline    Orange lateral   Teal up   Ink tangent    Grey sections    Orange mount normals")?)
    };
    let (limit_sheet, limits) = match &body {
        Ok(body) => (json!(save("limits.png", &limit_tiles, 3, "Skeleton only    Joint axes: orange x   teal y   ink z    Plum: hinge arcs min to max, swing cones    Teal stub: hinge axis")?), limit_rows(body)),
        Err(e) => (Value::Null, json!({"error": format!("{e:#}")})),
    };
    let spine_frames = match &spine { Some(sp) => crate::spine_report::frames(recipe, sp)?, None => Value::Null };
    let report = json!({
        "spineSheet": spine_sheet, "spine": spine_frames, "limitSheet": limit_sheet, "limits": limits, "runtime": runtime_report(&asset, body.as_ref().ok()),
        "contactSheet":save("skeleton.png",&skeleton,3,"Joint IDs    Orange = selected    Teal = other    Lines connect parents")?,
        "claySheet":save("clay.png",&clay,3,"Rest clay   /   Orthographic   /   Equal scale")?,
        "weightSheet":save("weights.png",&weights,3,"Bone weights     Blue 0   Green 0.5   Red 1    /    Front   Side   Top")?,
        "articulationSheet":save("articulation.png",&articulation,7,"Rest    /    Bend    /    Side    /    Twist     -     Single joint sweep in degrees")?,
        "anatomy":asset.layout.anatomy, "fittedContacts":asset.report["fittedContacts"],
        "contacts":asset.contacts.iter().cloned().collect::<std::collections::BTreeMap<_,_>>(),
        "groundShift":asset.ground,"units":"recipe","joints":index,"mirrorPairs":pairs,"selected":details,
        "axes":{"x":"left","y":"up","z":"forward"},
        "orthographic":{"center":sub(center,[0.,asset.ground,0.]),"extent":extent},
    });
    gb_core::file_access::write(out.join("rig.json"), crate::jsfmt::pretty(&report) + "\n")?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orthographic_size_and_overlays_ignore_depth() {
        let cam = FRONT.camera([0.; 3], 2.);
        let opts = Options {
            width: 64,
            height: 64,
            ground: false,
            shadows: false,
            ..Default::default()
        };
        let draw = |z| {
            let mesh = gb_render::RenderMesh {
                positions: vec![-0.5, -0.5, z, 0.5, -0.5, z, 0., 0.5, z],
                indices: vec![0, 1, 2],
                normals: [0., 0., 1.].repeat(3),
                ..Default::default()
            };
            render_orthographic(&[mesh], &cam, &opts, 2.)
        };
        let front = draw(1.);
        assert_ne!(front.get(32, 32), front.get(0, 0));
        assert_eq!(front.px, draw(-1.).px);
        let c = [0.; 3];
        assert_eq!(TOP.project([0.5, 3., 0.5], c, 2.), [450, 450]);
        assert_eq!(SIDE.project([4., 0.5, 0.5], c, 2.), [150, 150]);
        let p = [200, 200];
        let first = label_position(p, &[], &[p, p]).unwrap();
        assert_ne!(label_position(p, &[first], &[p, p]).unwrap(), first);
    }

    #[test]
    fn inspect_indexes_pairs_and_renders_selected_bone() {
        let recipe = Recipe::from_value(crate::bodies::walker("walker"))
        .unwrap();
        let out = std::env::temp_dir().join(format!("gb-rig-inspect-{}", std::process::id()));
        let report = inspect(&recipe, &out, Some(vec!["fore_lower_L".into()]), 4).unwrap();
        let n = report["selected"][0]["id"].as_u64().unwrap() as usize;
        let row = &report["joints"][n - 1];
        assert_eq!(row["name"], "fore_lower_L");
        assert_eq!(row["mirror"], "fore_lower_R");
        assert_eq!(row["parent"], "fore_upper_L");
        assert_eq!(row["axes"]["bend"].as_array().unwrap().len(), 3);
        let shift = row["groundedRest"][1].as_f64().unwrap() - row["rest"][1].as_f64().unwrap();
        assert!((shift - report["groundShift"].as_f64().unwrap()).abs() < 1e-9);
        for key in [
            "contactSheet",
            "claySheet",
            "weightSheet",
            "articulationSheet",
        ] {
            let data = gb_core::file_access::read(report[key].as_str().unwrap()).unwrap();
            let (_, _, pixels) = Image::load_png(&data).unwrap();
            assert!(pixels.chunks_exact(4).any(|c| c[..3] != pixels[..3]));
        }
        gb_core::file_access::remove_dir_all(out).unwrap();
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "rig inspect" => &[
            ("groundedRest", "Assembled rest joint head after grounding, in recipe units; +X left, +Y up, +Z forward. The rest field subtracts groundShift; caged positions remain post-cage."),
            ("contactSheet", "Path to skeleton.png: one-based joint IDs and parent links in orthographic front/side/top views; orange labels select joints."),
            ("claySheet", "Path to clay.png: rest clay in the same equal-scale orthographic views without joint labels."),
            ("weightSheet", "Path to weights.png: each selected bone’s own skin influence, not descendants; blue 0, green 0.5, red 1."),
            ("articulationSheet", "Path to articulation.png: selected joints in rest and isolated positive/negative bend, side and twist test poses. Angles are degrees relative to rest; not actual clip frames."),
            ("limitSheet", "Path to limits.png: skeleton-only axes, authored hinge arcs and swing cones; orange X, teal Y, ink Z. Null if the limit model could not be resolved."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
