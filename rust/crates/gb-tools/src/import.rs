//! `import`: read an outside model (GLB or OBJ) into a shape a recipe can
//! attach. Geometry only: its rig, clips and materials are reported as left
//! behind, because the creature it joins supplies its own.
use anyhow::{bail, ensure, Context, Result};
use gb_core::diagnostic::Diagnostic;
use gb_gltf::Glb;
use gb_parts::mesh_shape::MeshShape;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

type M4 = [f64; 16]; // column-major, as in glTF
const IDENTITY: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}
fn point(m: &M4, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
}
fn det(m: &M4) -> f64 {
    m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2])
}
fn floats<const N: usize>(v: &Value, default: [f64; N]) -> [f64; N] {
    match v.as_array() { Some(a) if a.len() == N => std::array::from_fn(|i| a[i].as_f64().unwrap_or(default[i])), _ => default }
}
fn local(n: &Value) -> M4 {
    if n.get("matrix").is_some() { return floats(&n["matrix"], IDENTITY); }
    let (t, [x, y, z, w], s) = (floats(&n["translation"], [0.; 3]), floats(&n["rotation"], [0., 0., 0., 1.]), floats(&n["scale"], [1.; 3]));
    [(1. - 2. * (y * y + z * z)) * s[0], 2. * (x * y + z * w) * s[0], 2. * (x * z - y * w) * s[0], 0.,
     2. * (x * y - z * w) * s[1], (1. - 2. * (x * x + z * z)) * s[1], 2. * (y * z + x * w) * s[1], 0.,
     2. * (x * z + y * w) * s[2], 2. * (y * z - x * w) * s[2], (1. - 2. * (x * x + y * y)) * s[2], 0., t[0], t[1], t[2], 1.]
}
pub(crate) fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map_or(&[], Vec::as_slice) }

/// World matrices of the default scene and its explicitly declared native LOD alternatives.
pub(crate) fn worlds(doc: &Value) -> Result<Vec<Option<M4>>> {
    let (parents,_)=gb_gltf::hierarchy(doc,None)?;
    let nodes = list(doc, "nodes");
    let mut out = vec![None; nodes.len()];
    let index = |v: &Value| -> Result<usize> { v.as_u64().map(|i| i as usize).filter(|&i| i < nodes.len()).context("bad node index") };
    let scene = &doc["scenes"][doc["scene"].as_u64().unwrap_or(0) as usize];
    let native_lods = doc["asset"]["generator"] == "globberator" &&
        list(doc, "extensionsUsed").iter().any(|e| e == "MSFT_lod");
    let mut roots = match scene["nodes"].as_array() {
        Some(roots) => roots.iter().map(|r| index(r)).collect::<Result<Vec<_>>>()?,
        None if native_lods => bail!("MSFT_lod export has no default scene roots"),
        None => parents.iter().enumerate().filter(|(_, p)| p.is_none()).map(|(i, _)| i).collect(),
    };
    if native_lods {
        // Native alternatives are detached mesh roots of the same object and
        // skin. Admit only declared alternatives of a selected root (not
        // arbitrary nodes outside the scene), keeping their own local/world
        // transforms and the common scene skeleton. This preserves named
        // lower-LOD imports and the ordinary finest-per-piece selection.
        let mut visited: HashSet<usize> = roots.iter().copied().collect();
        ensure!(visited.len() == roots.len(), "a default scene root appears twice");
        let mesh_root = |i: usize| parents[i].is_none() && list(&nodes[i], "children").is_empty() &&
            nodes[i]["mesh"].as_u64().is_some_and(|m| (m as usize) < list(doc, "meshes").len());
        for high in roots.clone() {
            let Some(extension) = nodes[high]["extensions"].get("MSFT_lod") else { continue };
            let extension_path=format!("/nodes/{high}/extensions/MSFT_lod/ids");
            if !mesh_root(high) {return Err(Diagnostic::error("glb.lodRoot","MSFT_lod",&extension_path,"LOD source must be a mesh root",Some(json!(high)),json!({"meshRoot":true})).into());}
            let (piece, mut level) = detail(nodes[high]["name"].as_str().context("MSFT_lod node has no name")?);
            for (k,id) in extension["ids"].as_array().filter(|a| !a.is_empty()).context("MSFT_lod ids must be a nonempty array")?.iter().enumerate() {
                let path=format!("{extension_path}/{k}");
                let i = index(id).map_err(|_|Diagnostic::error("glb.lodIndex","MSFT_lod",&path,"LOD alternative index outside nodes",Some(id.clone()),json!({"minimum":0,"exclusiveMaximum":nodes.len()})))?;
                if !visited.insert(i) {
                    return Err(Diagnostic::error("glb.lodDuplicate","MSFT_lod",&path,"LOD alternative occurs more than once",Some(json!(i)),json!({"uniqueItems":true})).into());
                }
                if !(mesh_root(i) && nodes[i]["skin"] == nodes[high]["skin"] && nodes[i]["extensions"].get("MSFT_lod").is_none()){
                    return Err(Diagnostic::error("glb.lodAlternativeRoot","MSFT_lod",&path,"LOD alternative is not an independent mesh root on the same skin",Some(json!(i)),json!({"meshRoot":true,"skin":nodes[high]["skin"],"nestedLod":false})).into());
                }
                let (other, lower) = detail(nodes[i]["name"].as_str().context("MSFT_lod alternative has no name")?);
                if !(other==piece && lower>level) {
                    return Err(Diagnostic::error("glb.lodAlternativeDetail","MSFT_lod",&path,"Alternative is not a lower LOD of the same object",Some(json!({"node":i,"piece":other,"level":lower})),json!({"piece":piece,"level":{"exclusiveMinimum":level}})).into());
                }
                level = lower;
                roots.push(i);
            }
        }
    }
    let mut stack: Vec<_> = roots.into_iter().map(|i| (i, IDENTITY)).collect();
    while let Some((i, parent)) = stack.pop() {
        ensure!(out[i].is_none(), "node {i} appears twice in the scene");
        let m = mul(&parent, &local(&nodes[i]));
        out[i] = Some(m);
        for c in list(&nodes[i], "children") { stack.push((index(c)?, m)); }
    }
    Ok(out)
}

/// What a name is a detail level of, and which: `horn_LOD1` is level 1 of
/// `horn`. A name without a level is the finest one. A Blender copy number
/// (`horn_LOD1.001`) stays with the piece.
pub(crate) fn detail(name: &str) -> (String, u32) {
    let name = name.to_ascii_lowercase();
    let (body, copy) = match name.rsplit_once('.') { Some((b, c)) if !c.is_empty() && c.bytes().all(|x| x.is_ascii_digit()) => (b, c), _ => (name.as_str(), "") };
    match body.rsplit_once("lod").and_then(|(piece, n)| Some((piece, n.parse::<u32>().ok()?))) {
        Some((piece, n)) => (format!("{}.{copy}", piece.trim_end_matches(['_', '-', ' ', '.'])), n),
        None => (format!("{body}.{copy}"), 0),
    }
}

/// Extensions that change only how a surface looks, which import leaves behind.
pub(crate) fn harmless(extension: &str) -> bool {
    extension.starts_with("KHR_materials_") || extension.starts_with("KHR_texture_") || extension.starts_with("EXT_texture_")
        || matches!(extension, "KHR_lights_punctual" | "KHR_xmp_json_ld" | "KHR_animation_pointer")
}

/// Cut a face into triangles, following concave outlines.
fn triangulate(face: &[u32], verts: &[[f64; 3]],line:usize) -> Result<Vec<[u32; 3]>> {
    let n = face.len();
    let fan = || (1..n - 1).map(|k| [face[0], face[k], face[k + 1]]).collect();
    if n == 3 { return Ok(fan()); }
    // Newell's normal, then the plane the face is most square to.
    let p = |i: usize| verts[face[i] as usize];
    let mut normal = [0.; 3];
    for i in 0..n {
        let (a, b) = (p(i), p((i + 1) % n));
        for k in 0..3 { normal[k] += (a[(k + 1) % 3] - b[(k + 1) % 3]) * (a[(k + 2) % 3] + b[(k + 2) % 3]); }
    }
    let axis = (0..3).max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs())).unwrap();
    let crossed = || Diagnostic::error("obj.crossedFace","face",format!("/lines/{line}"),"Face outline crosses itself",Some(json!({"corners":n})),json!({"simplePolygon":true})).into();
    // Without a direction the face is either a line, which adds nothing, or an
    // outline whose loops cancel.
    let (mut reach, mut widest) = (0f64, 0f64);
    for i in 1..n {
        let a: [f64; 3] = std::array::from_fn(|k| p(i)[k] - p(0)[k]);
        reach = reach.max(gb_core::math::len(a));
        for j in i + 1..n { widest = widest.max(gb_core::math::len(gb_core::math::cross(a, std::array::from_fn(|k| p(j)[k] - p(0)[k])))); }
    }
    let nothing = 1e-9 * reach * reach;
    if normal[axis].abs() <= nothing { return if widest <= nothing { Ok(fan()) } else { Err(crossed()) }; }
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let sign = normal[axis].signum();
    let flat: Vec<[f64; 2]> = (0..n).map(|i| [p(i)[u], p(i)[v] * sign]).collect();
    let cross = |a: usize, b: usize, c: usize| (flat[b][0] - flat[a][0]) * (flat[c][1] - flat[a][1]) - (flat[b][1] - flat[a][1]) * (flat[c][0] - flat[a][0]);
    let tiny = 1e-12 * normal[axis].abs();
    if (0..n).all(|i| cross(0, i, (i + 1) % n) >= -tiny && cross(i, (i + 1) % n, (i + 2) % n) >= -tiny) { return Ok(fan()); }
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            cross(a, b, c) > tiny && !left.iter().any(|&q| {
                ![a, b, c].iter().any(|&k| k == q || flat[k] == flat[q]) && cross(a, b, q) >= 0. && cross(b, c, q) >= 0. && cross(c, a, q) >= 0.
            })
        // Only corners on a straight edge are left: they add no area.
        }).or_else(|| (0..m).find(|&i| cross(left[(i + m - 1) % m], left[i], left[(i + 1) % m]).abs() <= tiny));
        let Some(i) = ear else { return Err(crossed()) };
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    out.push([left[0], left[1], left[2]]);
    // The pieces must cover the face exactly once.
    let covered: f64 = out.iter().map(|t| cross(t[0], t[1], t[2]).abs()).sum();
    if (covered - normal[axis].abs()).abs() > 1e-6 * normal[axis].abs() { return Err(crossed()); }
    Ok(out.into_iter().map(|t| t.map(|i| face[i])).collect())
}

#[derive(Default)]
struct Soup { verts: Vec<[f64; 3]>, tris: Vec<[u32; 3]>, names: Vec<String>, excluded: Vec<Value>, left: Vec<String> }

fn glb(bytes: &[u8], node: Option<&str>) -> Result<Soup> {
    let g = Glb::parse(bytes)?;
    let doc = &g.json;
    if let Some((i,x)) = list(doc, "extensionsRequired").iter().enumerate().filter_map(|(i,v)|v.as_str().map(|x|(i,x))).find(|(_,x)| !harmless(x)) {
        return Err(Diagnostic::error("glb.importRequiredExtension","extension",format!("/extensionsRequired/{i}"),"Required extension is unsupported for import",
            Some(json!(x)),json!({"relation":"required extension supported by the import reader"})).into());
    }
    let world = worlds(doc)?;
    let nodes = list(doc, "nodes");
    let name = |i: usize| nodes[i]["name"].as_str().map_or_else(|| format!("node{i}"), String::from);
    let all: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i].get("mesh").is_some() && world[i].is_some()).collect();
    let mut out = Soup::default();
    let picked: Vec<usize> = match node {
        Some(n) => all.iter().copied().filter(|&i| name(i) == n).collect(),
        // Each piece's own finest level; a piece with no finer copy stays.
        None => {
            let mut finest: HashMap<String, u32> = HashMap::new();
            for &i in &all { let (piece, n) = detail(&name(i)); finest.entry(piece).and_modify(|f| *f = n.min(*f)).or_insert(n); }
            all.iter().copied().filter(|&i| { let (piece, n) = detail(&name(i)); n == finest[&piece] }).collect()
        }
    };
    let why = if node.is_some() { "not the node that was asked for" } else { "a coarser detail level of a piece that was read" };
    out.excluded = all.iter().filter(|i| !picked.contains(i)).map(|&i| json!({"node": name(i), "why": why})).collect();
    if let Some(&i) = picked.iter().find(|&&i| nodes[i]["extensions"].get("EXT_mesh_gpu_instancing").is_some()) {
        return Err(Diagnostic::error("glb.importInstancing",name(i),format!("/nodes/{i}/extensions/EXT_mesh_gpu_instancing"),
            "GPU instancing is unsupported for import",Some(json!("EXT_mesh_gpu_instancing")),json!({"mustExist":false})).into());
    }
    ensure!(!picked.is_empty(), "no mesh to import; this file has: {}", all.iter().map(|&i| name(i)).collect::<Vec<_>>().join(", "));
    let mut morphs = false;
    for i in picked {
        out.names.push(name(i));
        let mesh = &doc["meshes"][nodes[i]["mesh"].as_u64().context("mesh index")? as usize];
        // A skinned mesh stands where its joints put it, not where its node is.
        let skin = match nodes[i]["skin"].as_u64() {
            None => None,
            Some(s) => {
                let s = &doc["skins"][s as usize];
                let inv=s.get("inverseBindMatrices").map(|a| {let (id,_)=g.require_shape(a,16,None,"inverseBindMatrices")?;g.read(id)}).transpose()?.map(|x|x.0);
                Some(list(s, "joints").iter().enumerate().map(|(k, j)| {
                    let w = j.as_u64().and_then(|j| world.get(j as usize).copied().flatten()).context("a skin joint is outside the scene")?;
                    let b: M4 = match &inv { Some(v) => v.get(k * 16..k * 16 + 16).context("inverse bind matrices are short")?.try_into().unwrap(), None => IDENTITY };
                    Ok(mul(&w, &b))
                }).collect::<Result<Vec<M4>>>()?)
            }
        };
        for p in list(mesh, "primitives") {
            morphs |= p.get("targets").is_some();
            if p["mode"].as_u64().unwrap_or(4) != 4 { out.left.push("points, lines or triangle strips".into()); continue; }
            let (id,count)=g.require_shape(&p["attributes"]["POSITION"],3,None,"mesh POSITION")?;
            let pos=g.read(id)?.0;
            let base = out.verts.len() as u32;
            let mut flip = det(&world[i].unwrap()) < 0.;
            if let Some(js) = &skin {
                let attr=|k:&str|->Result<Vec<f64>>{let(id,_)=g.require_shape(&p["attributes"][k],4,Some(count),k)?;if k=="JOINTS_0"{g.require_unsigned(id,k)?;}Ok(g.read(id)?.0)};
                ensure!(p["attributes"].get("JOINTS_1").is_none(), "more than four bone weights per vertex is not supported; limit weights to four and export again");
                let (joint, mut weight) = (attr("JOINTS_0")?, attr("WEIGHTS_0")?);
                ensure!(joint.len() == count * 4 && weight.len() == count * 4, "skin weights do not match the vertices");
                for w in weight.chunks_exact_mut(4) {
                    let t: f64 = w.iter().sum();
                    ensure!(t > 0., "a vertex has no skin weight");
                    w.iter_mut().for_each(|x| *x /= t);
                }
                flip = js.first().is_some_and(|m| det(m) < 0.);
                for v in 0..count {
                    let p0 = [pos[3 * v], pos[3 * v + 1], pos[3 * v + 2]];
                    let mut q = [0.; 3];
                    for k in 4 * v..4 * v + 4 {
                        if weight[k] == 0. { continue; }
                        let r = point(js.get(joint[k] as usize).context("a vertex names a missing joint")?, p0);
                        for c in 0..3 { q[c] += weight[k] * r[c]; }
                    }
                    out.verts.push(q);
                }
            } else {
                out.verts.extend(pos.chunks_exact(3).map(|v| point(&world[i].unwrap(), [v[0], v[1], v[2]])));
            }
            let idx: Vec<u32> = match p.get("indices"){Some(a)=>{let(id,_)=g.require_shape(a,1,None,"mesh indices")?;g.require_unsigned(id,"mesh indices")?;g.read(id)?.0.iter().map(|&x|x as u32).collect()},None=>(0..count as u32).collect()};
            ensure!(idx.iter().all(|&x| (x as usize) < count), "an index is outside its vertices");
            out.tris.extend(idx.chunks_exact(3).map(|t| if flip { [t[0] + base, t[2] + base, t[1] + base] } else { [t[0] + base, t[1] + base, t[2] + base] }));
        }
    }
    let mut note = |has: bool, what: &str| if has { out.left.push(what.into()) };
    note(!list(doc, "skins").is_empty(), "rig and skin weights");
    note(!list(doc, "animations").is_empty(), "animation clips");
    note(!list(doc, "materials").is_empty(), "materials and textures");
    note(morphs, "morph targets");
    Ok(out)
}

fn obj(text: &str, node: Option<&str>) -> Result<Soup> {
    let mut out = Soup::default();
    let mut current = String::new();
    let mut used_material = false;
    for (n, line) in text.lines().enumerate() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let c: Vec<f64> = w.take(3).map(str::parse).collect::<Result<_, _>>().with_context(|| format!("line {}: bad vertex", n + 1))?;
                out.verts.push(c.try_into().ok().with_context(|| format!("line {}: a vertex needs x y z", n + 1))?);
            }
            Some("o" | "g") => current = w.collect::<Vec<_>>().join(" "),
            Some("usemtl") => used_material = true,
            Some("f") if node.is_none_or(|x| x == current) => {
                let len = out.verts.len() as i64;
                let f: Vec<u32> = w.map(|x| {
                    let i: i64 = x.split('/').next().unwrap().parse().with_context(|| format!("line {}: bad face", n + 1))?;
                    let i = if i < 0 { len + i } else { i - 1 };
                    ensure!(i >= 0 && i < len, "line {}: face names a missing vertex", n + 1);
                    Ok(i as u32)
                }).collect::<Result<_>>()?;
                ensure!(f.len() >= 3, "line {}: a face needs three vertices", n + 1);
                if !current.is_empty() && !out.names.contains(&current) { out.names.push(current.clone()); }
                let cut = triangulate(&f, &out.verts,n+1)?;
                out.tris.extend(cut);
            }
            _ => {}
        }
    }
    if used_material { out.left.push("materials and textures".into()); }
    Ok(out)
}

/// Join vertices at the same place (exporters split them at UV and normal
/// seams), then drop collapsed triangles and unused vertices.
fn weld(s: &Soup) -> MeshShape {
    let mut seen: HashMap<[u32; 3], u32> = HashMap::new();
    let (mut verts, mut tris) = (vec![], vec![]);
    for t in &s.tris {
        let t = t.map(|i| {
            let p = s.verts[i as usize].map(|x| x as f32 + 0.0);
            *seen.entry(p.map(f32::to_bits)).or_insert_with(|| { verts.push(p.map(f64::from)); verts.len() as u32 - 1 })
        });
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] { tris.push(t); }
    }
    MeshShape { verts, tris }
}

pub struct Options<'a> { pub uid: &'a str, pub node: Option<&'a str>, pub size: Option<f64>, pub keep: bool }

/// The attachable shape and a report of what was read and left behind.
pub fn import(file: &Path, o: &Options) -> Result<(Value, Value)> {
    let bytes = gb_core::file_access::read(file).with_context(|| format!("{}", file.display()))?;
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let soup = match ext.as_str() {
        "glb" => glb(&bytes, o.node)?,
        "obj" => obj(std::str::from_utf8(&bytes).context("the OBJ file is not text")?, o.node)?,
        _ => bail!("import reads .glb and .obj files; export the model to one of those"),
    };
    let mut m = weld(&soup);
    m.validate()?;
    let (lo, hi) = m.bounds();
    let span = (0..3).map(|k| hi[k] - lo[k]).fold(0., f64::max);
    ensure!(span > 0., "the mesh has no size");
    let k = match o.size { Some(s) => { ensure!(s.is_finite() && s > 0., "--size must be positive"); s / span } None => 1. };
    // Stand it on its own origin, so it sits on whatever it is attached to.
    let base = [(lo[0] + hi[0]) / 2., lo[1], (lo[2] + hi[2]) / 2.];
    for v in &mut m.verts { for c in 0..3 { v[c] = (v[c] - base[c]) * k; } }
    // Scaling can merge neighbours after rounding, so weld what will be stored.
    let m = weld(&Soup { verts: m.verts, tris: m.tris, ..Default::default() });
    m.validate()?;
    let open = m.open_edges();
    let keep = o.keep || open > 0;
    let mut shape = json!({"type": "mesh", "mesh": m.to_json()});
    shape["mesh"]["source"] = json!(file.file_name().and_then(|n| n.to_str()).unwrap_or(""));
    if keep { shape["keep"] = json!(true); }
    let dims: Vec<f64> = (0..3).map(|c| ((hi[c] - lo[c]) * k * 1e4).round() / 1e4).collect();
    // The default voxel is 0.008; clay cannot hold anything thinner than about two.
    let thin = if keep { f64::INFINITY } else { m.thinnest() };
    let warnings = if thin < 0.016 { vec![format!("the thinnest piece averages {thin:.4} thick; the default clay.voxel is 0.008 and features below about two voxels may not be resolved")] } else { vec![] };
    Ok((json!({"uid": o.uid, "part": "prims", "params": {"shapes": [shape]}}), json!({
        "meshes": soup.names, "excluded": soup.excluded, "vertices": m.verts.len(), "triangles": m.tris.len(), "size": dims, "openEdges": open,
        "mode": if keep { "keep" } else { "fuse" },
        "why": if open > 0 { "the mesh is not closed, so its surface is kept as it is" } else if keep { "asked to keep its surface" } else { "closed mesh is fused into clay; --keep preserves the source surface" },
        "leftBehind": soup.left, "warnings": warnings,
    })))
}
