//! `import`: read an outside model (GLB or OBJ) into a shape a recipe can
//! attach. Geometry only: its rig, clips and materials are reported as left
//! behind, because the creature it joins supplies its own.
use anyhow::{bail, ensure, Context, Result};
use gb_gltf::Glb;
use gb_parts::mesh_shape::MeshShape;
use serde_json::{json, Value};
use std::collections::HashMap;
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
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map_or(&[], Vec::as_slice) }

/// World matrices of the nodes in the default scene.
fn worlds(doc: &Value) -> Result<Vec<Option<M4>>> {
    let nodes = list(doc, "nodes");
    let mut out = vec![None; nodes.len()];
    let index = |v: &Value| -> Result<usize> { v.as_u64().map(|i| i as usize).filter(|&i| i < nodes.len()).context("bad node index") };
    let scene = &doc["scenes"][doc["scene"].as_u64().unwrap_or(0) as usize];
    let mut stack = vec![];
    match scene["nodes"].as_array() {
        Some(roots) => for r in roots { stack.push((index(r)?, IDENTITY)); },
        None => {
            let children: std::collections::HashSet<u64> = nodes.iter().flat_map(|n| list(n, "children")).filter_map(Value::as_u64).collect();
            stack.extend((0..nodes.len()).filter(|&i| !children.contains(&(i as u64))).map(|i| (i, IDENTITY)));
        }
    }
    while let Some((i, parent)) = stack.pop() {
        ensure!(out[i].is_none(), "node {i} appears twice in the scene");
        let m = mul(&parent, &local(&nodes[i]));
        out[i] = Some(m);
        for c in list(&nodes[i], "children") { stack.push((index(c)?, m)); }
    }
    Ok(out)
}

/// `_LOD1`, `_LOD2`, ...: coarser copies of a mesh that is also in the file.
fn coarser(name: &str) -> bool {
    name.to_ascii_lowercase().rsplit_once("lod").is_some_and(|(_, n)| n.parse::<u32>().is_ok_and(|n| n > 0))
}

#[derive(Default)]
struct Soup { verts: Vec<[f64; 3]>, tris: Vec<[u32; 3]>, names: Vec<String>, left: Vec<String> }

fn glb(bytes: &[u8], node: Option<&str>) -> Result<Soup> {
    let g = Glb::parse(bytes)?;
    let doc = &g.json;
    if let Some(x) = list(doc, "extensionsRequired").iter().filter_map(Value::as_str).find(|x| x.contains("compression") || x.contains("quantization")) {
        bail!("the file needs {x}, which import cannot read; export it without compression");
    }
    let world = worlds(doc)?;
    let nodes = list(doc, "nodes");
    let name = |i: usize| nodes[i]["name"].as_str().map_or_else(|| format!("node{i}"), String::from);
    let all: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i].get("mesh").is_some() && world[i].is_some()).collect();
    let mut out = Soup::default();
    let picked: Vec<usize> = match node {
        Some(n) => all.iter().copied().filter(|&i| name(i) == n).collect(),
        None => {
            let fine: Vec<usize> = all.iter().copied().filter(|&i| !coarser(&name(i))).collect();
            if fine.is_empty() { all.clone() } else {
                if fine.len() < all.len() { out.left.push(format!("{} coarser detail levels", all.len() - fine.len())); }
                fine
            }
        }
    };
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
                let inv = s["inverseBindMatrices"].as_u64().map(|a| g.read(a as usize)).transpose()?.map(|x| x.0);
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
            let (pos, _) = g.read(p["attributes"]["POSITION"].as_u64().context("a primitive has no positions")? as usize)?;
            let count = pos.len() / 3;
            let base = out.verts.len() as u32;
            let mut flip = det(&world[i].unwrap()) < 0.;
            if let Some(js) = &skin {
                let attr = |k: &str| -> Result<Vec<f64>> { Ok(g.read(p["attributes"][k].as_u64().with_context(|| format!("a skinned mesh has no {k}"))? as usize)?.0) };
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
            let idx: Vec<u32> = match p["indices"].as_u64() { Some(a) => g.read(a as usize)?.0.iter().map(|&x| x as u32).collect(), None => (0..count as u32).collect() };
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
                out.tris.extend((1..f.len() - 1).map(|k| [f[0], f[k], f[k + 1]]));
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
    let bytes = std::fs::read(file).with_context(|| format!("{}", file.display()))?;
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
    let warnings = if thin < 0.016 { vec![format!("the thinnest piece averages {thin:.4} thick. Clay loses anything thinner than about two voxels (clay.voxel, 0.008 by default); pass --keep if it disappears")] } else { vec![] };
    Ok((json!({"uid": o.uid, "part": "prims", "params": {"shapes": [shape]}}), json!({
        "meshes": soup.names, "vertices": m.verts.len(), "triangles": m.tris.len(), "size": dims, "openEdges": open,
        "mode": if keep { "keep" } else { "fuse" },
        "why": if open > 0 { "the mesh is not closed, so its surface is kept as it is" } else if keep { "asked to keep its surface" } else { "a closed mesh blends into the clay; pass --keep to leave its surface as it is" },
        "leftBehind": soup.left, "warnings": warnings,
        "next": "globberator attach RECIPE SHAPE --u U --theta THETA --out NEXT",
    })))
}
