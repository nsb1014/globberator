//! Shared helpers for tests that drive the command handler the CLI and MCP
//! both use, and read exported GLBs without the engine's own loader.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Run one command through `gb_tools::cmd::dispatch`, as the CLI does.
pub fn cli(args: &[&str]) -> anyhow::Result<Value> {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    gb_tools::cmd::dispatch(&argv)
}

/// A fresh, empty directory for one test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// `GB_BLESS_FIXTURES=1` rewrites pinned fixtures from the current engine.
pub fn blessing() -> bool {
    std::env::var_os("GB_BLESS_FIXTURES").is_some()
}

pub fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn write_json(path: &Path, v: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, gb_tools::jsfmt::pretty(v) + "\n").unwrap();
}

/// Publication still enforces integrity; the full saved report is the evidence.
pub fn assert_published_integrity(summary: &Value) {
    let report = read_json(Path::new(summary["report"].as_str().unwrap()));
    assert_eq!(report["validation"]["errors"].as_f64(), Some(0.0), "{report}");
    let validation = &report["validation"];
    if validation["warnings"].as_f64().is_some_and(|n| n > 0.0) {
        assert_eq!(summary["validation"]["warnings"].as_f64(), validation["warnings"].as_f64());
        assert_eq!(summary["validation"]["messages"], validation["messages"]);
        assert_eq!(summary["validation"]["validator"], validation["validator"]);
        assert!(summary["validation"].get("errors").is_none(), "{summary}");
    } else {
        assert!(summary.get("validation").is_none(), "{summary}");
    }
}

/// The JSON chunk of a binary glTF file, parsed from the container bytes.
pub fn glb_json(path: &Path) -> Value {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&b[0..4], b"glTF", "{} is not a GLB", path.display());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    assert_eq!(&b[16..20], b"JSON");
    serde_json::from_slice(&b[20..20 + n]).unwrap()
}

/// Animation names in an exported GLB, in file order.
pub fn glb_animations(path: &Path) -> Vec<String> {
    glb_json(path)["animations"]
        .as_array()
        .map(|a| a.iter().map(|x| x["name"].as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default()
}

pub fn glb_skins(path: &Path) -> usize {
    glb_json(path)["skins"].as_array().map_or(0, Vec::len)
}

/// Build a recipe file through the command handler with coarse clay and one
/// game LOD, and return the GLB path.
pub fn build(recipe: &Path, out: &Path) -> PathBuf {
    let r = cli(&[
        "build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(),
        "--voxel", "0.016", "--lods", "3000",
    ])
    .unwrap_or_else(|e| panic!("build {}: {e:#}", recipe.display()));
    assert_published_integrity(&r);
    PathBuf::from(r["glb"].as_str().unwrap())
}

/// SHA-256 of a file, for proving an operation left its source untouched.
pub fn digest(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).unwrap();
    Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Distinct written sources may produce semantically identical exports.
/// Check all binary bytes and all JSON except the exact frozen source hash;
/// each source hash must still be present, valid and distinct.
pub fn same_export_except_source(a: &Path, b: &Path) {
    let parse = |path: &Path| {
        let mut g = gb_gltf::Glb::parse(&std::fs::read(path).unwrap()).unwrap();
        let f = g.json["scenes"][0]["extras"]["globberator"]["jointMotionContract"]
            .as_object_mut().unwrap().remove("sourceFingerprint").unwrap();
        let s = f.as_str().unwrap();
        assert!(s.len()==64 && s.bytes().all(|c| c.is_ascii_hexdigit()), "{s}");
        (g,s.to_owned())
    };
    let ((a,af),(b,bf))=(parse(a),parse(b));
    assert_ne!(af,bf,"different source recipes must retain their provenance");
    assert!(a.bin==b.bin,"nonzero binary difference");
    assert!(a.json==b.json,"non-provenance JSON difference");
}

/// World bind position of every skinned joint, by node name, from the GLB's
/// inverse bind matrices (float32, column-major) without the engine's loader.
pub fn glb_bind_positions(path: &Path) -> std::collections::BTreeMap<String, [f64; 3]> {
    let b = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let off = 20 + n;
    let bin = &b[off + 8..off + 8 + u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as usize];
    let skin = &j["skins"][0];
    let acc = &j["accessors"][skin["inverseBindMatrices"].as_u64().unwrap() as usize];
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let mut out = std::collections::BTreeMap::new();
    for (i, node) in skin["joints"].as_array().unwrap().iter().enumerate() {
        let f: Vec<f64> = (0..16).map(|k| {
            let o = start + 64 * i + 4 * k;
            f32::from_le_bytes(bin[o..o + 4].try_into().unwrap()) as f64
        }).collect();
        // Column-major: m[row][col] = f[col * 4 + row]. World = inverse(IBM).
        let m = |r: usize, c: usize| f[c * 4 + r];
        let a = [[m(0, 0), m(0, 1), m(0, 2)], [m(1, 0), m(1, 1), m(1, 2)], [m(2, 0), m(2, 1), m(2, 2)]];
        let t = [m(0, 3), m(1, 3), m(2, 3)];
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        let inv = [
            [(a[1][1] * a[2][2] - a[1][2] * a[2][1]) / det, (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / det, (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / det],
            [(a[1][2] * a[2][0] - a[1][0] * a[2][2]) / det, (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / det, (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / det],
            [(a[1][0] * a[2][1] - a[1][1] * a[2][0]) / det, (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / det, (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / det],
        ];
        let p = [0, 1, 2].map(|r| -(inv[r][0] * t[0] + inv[r][1] * t[1] + inv[r][2] * t[2]));
        let name = j["nodes"][node.as_u64().unwrap() as usize]["name"].as_str().unwrap().to_string();
        out.insert(name, p);
    }
    out
}

/// Resolver world rest positions by bone. `rig resolve` reports `rest`
/// relative to the root, so the root's own world position is added.
pub fn resolver_rest(recipe: &Path) -> std::collections::BTreeMap<String, [f64; 3]> {
    let g = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap();
    let bones = g["bones"].as_array().unwrap();
    let root = bones.iter().find(|b| b["parent"].is_null()).unwrap();
    let r: Vec<f64> = root["rest"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert_eq!(r, [0.0, 0.0, 0.0], "the scene root sits at the world origin");
    bones.iter().map(|b| {
        let p: Vec<f64> = b["rest"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        (b["bone"].as_str().unwrap().to_string(), [p[0], p[1], p[2]])
    }).collect()
}

/// The parent joint name of every skinned joint, from the GLB node tree
/// (None for a joint whose parent is not a node).
pub fn glb_parents(path: &Path) -> std::collections::BTreeMap<String, Option<String>> {
    let j = glb_json(path);
    let nodes = j["nodes"].as_array().unwrap();
    let mut parent = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() { parent[c.as_u64().unwrap() as usize] = Some(i); }
    }
    j["skins"][0]["joints"].as_array().unwrap().iter().map(|k| {
        let k = k.as_u64().unwrap() as usize;
        (nodes[k]["name"].as_str().unwrap().to_string(),
         parent[k].map(|p| nodes[p]["name"].as_str().unwrap_or("").to_string()))
    }).collect()
}

/// Float rows of one glTF accessor (float components only, packed or strided).
fn glb_accessor(j: &Value, bin: &[u8], index: usize) -> Vec<Vec<f64>> {
    let acc = &j["accessors"][index];
    assert_eq!(acc["componentType"], 5126, "only float accessors are sampled");
    let width = match acc["type"].as_str().unwrap() { "SCALAR" => 1, "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, "MAT4" => 16, t => panic!("accessor type {t}") };
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().map_or(4 * width, |s| s as usize);
    (0..acc["count"].as_u64().unwrap() as usize).map(|i| (0..width).map(|c| {
        let o = start + i * stride + 4 * c;
        f32::from_le_bytes(bin[o..o + 4].try_into().unwrap()) as f64
    }).collect()).collect()
}

/// A world transform: position and the images of the local x, y and z axes.
pub type WorldPose = ([f64; 3], [[f64; 3]; 3]);

fn quat_axes(q: [f64; 4]) -> [[f64; 3]; 3] {
    let n = (q.iter().map(|x| x * x).sum::<f64>()).sqrt();
    let [x, y, z, w] = q.map(|c| c / n);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y)],
        [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x)],
        [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Key times of one clip, from its sampler inputs.
pub fn glb_clip_times(path: &Path, clip: &str) -> Vec<f64> {
    let (j, bin) = glb_parts(path);
    let anim = j["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap_or_else(|| panic!("no clip {clip}"));
    let mut t: Vec<f64> = anim["samplers"].as_array().unwrap().iter()
        .flat_map(|s| glb_accessor(&j, &bin, s["input"].as_u64().unwrap() as usize).into_iter().map(|r| r[0])).collect();
    t.sort_by(|a, b| a.partial_cmp(b).unwrap());
    t.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    t
}

fn glb_parts(path: &Path) -> (Value, Vec<u8>) {
    let b = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let off = 20 + n;
    let len = u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as usize;
    (j, b[off + 8..off + 8 + len].to_vec())
}

/// World pose of every named node while `clip` plays at time `t` (linear
/// keys, normalised-lerp rotations), walking the node tree from the scene
/// roots. Without a clip this is the exported rest.
pub fn glb_world_at(path: &Path, clip: Option<&str>, t: f64) -> std::collections::BTreeMap<String, WorldPose> {
    let (j, bin) = glb_parts(path);
    let nodes = j["nodes"].as_array().unwrap();
    let v = |n: &Value, k: &str, d: Vec<f64>| n[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect()).unwrap_or(d);
    let mut trs: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)> = nodes.iter()
        .map(|n| (v(n, "translation", vec![0.0; 3]), v(n, "rotation", vec![0.0, 0.0, 0.0, 1.0]), v(n, "scale", vec![1.0; 3]))).collect();
    if let Some(clip) = clip {
        let anim = j["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap_or_else(|| panic!("no clip {clip}"));
        for ch in anim["channels"].as_array().unwrap() {
            let s = &anim["samplers"][ch["sampler"].as_u64().unwrap() as usize];
            let times: Vec<f64> = glb_accessor(&j, &bin, s["input"].as_u64().unwrap() as usize).into_iter().map(|r| r[0]).collect();
            let vals = glb_accessor(&j, &bin, s["output"].as_u64().unwrap() as usize);
            let k = times.iter().rposition(|x| *x <= t).unwrap_or(0);
            let value = if k + 1 >= times.len() || t <= times[0] { vals[if t <= times[0] { 0 } else { k }].clone() } else {
                let f = (t - times[k]) / (times[k + 1] - times[k]);
                let (a, mut b) = (&vals[k], vals[k + 1].clone());
                if a.len() == 4 && a.iter().zip(&b).map(|(x, y)| x * y).sum::<f64>() < 0.0 { b.iter_mut().for_each(|x| *x = -*x); }
                a.iter().zip(&b).map(|(x, y)| x + (y - x) * f).collect()
            };
            let node = ch["target"]["node"].as_u64().unwrap() as usize;
            match ch["target"]["path"].as_str().unwrap() {
                "translation" => trs[node].0 = value,
                "rotation" => trs[node].1 = value,
                "scale" => trs[node].2 = value,
                _ => {}
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    let identity: WorldPose = ([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let roots: Vec<usize> = j["scenes"][j["scene"].as_u64().unwrap_or(0) as usize]["nodes"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
    let mut stack: Vec<(usize, WorldPose)> = roots.into_iter().map(|r| (r, identity)).collect();
    while let Some((i, (p, a))) = stack.pop() {
        let (t, q, s) = &trs[i];
        let local = quat_axes([q[0], q[1], q[2], q[3]]);
        let apply = |v: [f64; 3]| [0, 1, 2].map(|r| a[0][r] * v[0] + a[1][r] * v[1] + a[2][r] * v[2]);
        let pos = { let d = apply([t[0], t[1], t[2]]); [p[0] + d[0], p[1] + d[1], p[2] + d[2]] };
        let axes = [0, 1, 2].map(|k| { let d = apply(local[k]); d.map(|x| x * s[k]) });
        let pose = (pos, axes);
        if let Some(name) = nodes[i]["name"].as_str() { out.insert(name.to_string(), pose); }
        for c in nodes[i]["children"].as_array().into_iter().flatten() { stack.push((c.as_u64().unwrap() as usize, pose)); }
    }
    out
}

/// Per skin joint, the exported vertices whose largest weight is on that
/// joint: count, centroid and bounds, in the first skinned mesh's primitive.
pub fn glb_skinned_vertices(path: &Path) -> std::collections::BTreeMap<String, (usize, [f64; 3], [f64; 3], [f64; 3])> {
    let (j, bin) = glb_parts(path);
    let nodes = j["nodes"].as_array().unwrap();
    let names: Vec<String> = j["skins"][0]["joints"].as_array().unwrap().iter()
        .map(|k| nodes[k.as_u64().unwrap() as usize]["name"].as_str().unwrap().to_string()).collect();
    let mesh = nodes.iter().find(|n| n.get("skin").is_some() && n.get("mesh").is_some()).unwrap()["mesh"].as_u64().unwrap() as usize;
    let attrs = &j["meshes"][mesh]["primitives"][0]["attributes"];
    let k = |name: &str| attrs[name].as_u64().unwrap() as usize;
    let (pos, weights) = (glb_accessor(&j, &bin, k("POSITION")), glb_accessor(&j, &bin, k("WEIGHTS_0")));
    // JOINTS_0 is unsigned byte or short.
    let acc = &j["accessors"][k("JOINTS_0")];
    let size = match acc["componentType"].as_u64().unwrap() { 5121 => 1, 5123 => 2, t => panic!("joint component type {t}") };
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().map_or(4 * size, |s| s as usize);
    let joint = |i: usize, c: usize| -> usize {
        let o = start + i * stride + size * c;
        if size == 1 { bin[o] as usize } else { u16::from_le_bytes([bin[o], bin[o + 1]]) as usize }
    };
    let mut out: std::collections::BTreeMap<String, (usize, [f64; 3], [f64; 3], [f64; 3])> = Default::default();
    for (i, (p, w)) in pos.iter().zip(&weights).enumerate() {
        // The first of equal largest weights.
        let c = (1..4).fold(0, |b, a| if w[a] > w[b] { a } else { b });
        let e = out.entry(names[joint(i, c)].clone()).or_insert((0, [0.0; 3], [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
        e.0 += 1;
        for a in 0..3 { e.1[a] += p[a]; e.2[a] = e.2[a].min(p[a]); e.3[a] = e.3[a].max(p[a]); }
    }
    for e in out.values_mut() { for a in 0..3 { e.1[a] /= e.0 as f64; } }
    out
}

/// One exported skinned mesh (one per game LOD): positions, joint indices
/// into the skin, weights, and each vertex's `_REGION` resolved through the
/// region names the scene extras carry.
pub struct LodMesh {
    pub name: String,
    pub positions: Vec<[f64; 3]>,
    pub joints: Vec<[usize; 4]>,
    pub weights: Vec<[f64; 4]>,
    pub regions: Vec<String>,
    pub triangles: Vec<[usize; 3]>,
}

/// A decoded skinned GLB: skin joint names, their bind positions (the
/// inverse binds are translation-only; asserted) and every skinned mesh.
pub struct Skinned {
    pub joints: Vec<String>,
    pub binds: Vec<[f64; 3]>,
    pub meshes: Vec<LodMesh>,
}

fn glb_ints(j: &Value, bin: &[u8], index: usize) -> Vec<Vec<usize>> {
    let acc = &j["accessors"][index];
    let size = match acc["componentType"].as_u64().unwrap() { 5121 => 1, 5123 => 2, 5125 => 4, t => panic!("integer component type {t}") };
    let width = match acc["type"].as_str().unwrap() { "SCALAR" => 1, "VEC4" => 4, t => panic!("accessor type {t}") };
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().map_or(size * width, |s| s as usize);
    (0..acc["count"].as_u64().unwrap() as usize).map(|i| (0..width).map(|c| {
        let o = start + i * stride + size * c;
        match size { 1 => bin[o] as usize, 2 => u16::from_le_bytes([bin[o], bin[o + 1]]) as usize,
            _ => u32::from_le_bytes(bin[o..o + 4].try_into().unwrap()) as usize }
    }).collect()).collect()
}

pub fn glb_skinned(path: &Path) -> Skinned {
    let (j, bin) = glb_parts(path);
    let nodes = j["nodes"].as_array().unwrap();
    let skin = &j["skins"][0];
    let joints: Vec<String> = skin["joints"].as_array().unwrap().iter()
        .map(|k| nodes[k.as_u64().unwrap() as usize]["name"].as_str().unwrap().to_string()).collect();
    let binds = glb_accessor(&j, &bin, skin["inverseBindMatrices"].as_u64().unwrap() as usize).into_iter().map(|m| {
        for (k, want) in [(0, 1.0), (1, 0.0), (2, 0.0), (4, 0.0), (5, 1.0), (6, 0.0), (8, 0.0), (9, 0.0), (10, 1.0)] {
            assert!((m[k] - want).abs() < 1e-5, "inverse bind is not translation-only: {m:?}");
        }
        [-m[12], -m[13], -m[14]]
    }).collect();
    let names: Vec<String> = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default();
    let meshes = nodes.iter().filter(|n| n.get("skin").is_some() && n.get("mesh").is_some()).map(|n| {
        let prim = &j["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let attrs = &prim["attributes"];
        let triangles = glb_ints(&j, &bin, prim["indices"].as_u64().unwrap() as usize).chunks(3).map(|t| [t[0][0], t[1][0], t[2][0]]).collect();
        let k = |name: &str| attrs[name].as_u64().unwrap_or_else(|| panic!("no {name}")) as usize;
        let positions = glb_accessor(&j, &bin, k("POSITION")).into_iter().map(|p| [p[0], p[1], p[2]]).collect();
        let joints = glb_ints(&j, &bin, k("JOINTS_0")).into_iter().map(|q| [q[0], q[1], q[2], q[3]]).collect();
        let weights = glb_accessor(&j, &bin, k("WEIGHTS_0")).into_iter().map(|w| [w[0], w[1], w[2], w[3]]).collect();
        let regions = attrs.get("_REGION").map(|_| glb_accessor(&j, &bin, k("_REGION")).into_iter()
            .map(|r| names[r[0].round() as usize].clone()).collect()).unwrap_or_default();
        LodMesh { name: n["name"].as_str().unwrap_or("").to_string(), positions, joints, weights, regions, triangles }
    }).collect();
    Skinned { joints, binds, meshes }
}

impl Skinned {
    /// Vertex `i` of `mesh` skinned (linear blend) by the node poses `world`.
    pub fn posed(&self, mesh: &LodMesh, i: usize, world: &std::collections::BTreeMap<String, WorldPose>) -> [f64; 3] {
        let mut out = [0.0; 3];
        for c in 0..4 {
            let w = mesh.weights[i][c];
            if w <= 0.0 { continue; }
            let j = mesh.joints[i][c];
            let (p, axes) = &world[&self.joints[j]];
            let b = self.binds[j];
            let v = [0, 1, 2].map(|a| mesh.positions[i][a] - b[a]);
            for a in 0..3 { out[a] += w * (p[a] + axes[0][a] * v[0] + axes[1][a] * v[1] + axes[2][a] * v[2]); }
        }
        out
    }
}

/// Distance from `p` to triangle `abc`.
pub fn point_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    use gb_core::math::*;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 { return len(ap); }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return len(bp); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return len(sub(p, add(a, scale(ab, d1 / (d1 - d3))))); }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return len(cp); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return len(sub(p, add(a, scale(ac, d2 / (d2 - d6))))); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return len(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    len(sub(p, add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))))
}

/// A bounded, test-only axial motion. The mounted branches stay passive,
/// so playback tests can measure attachment to the moving trunk instead of
/// testing an animal motion preset. The named middle carrier is deliberate.
pub fn axial_slice_motion(middle: &str) -> Value {
    let mut tracks = serde_json::Map::new();
    for (bone, angle) in [("pelvis", 7.0), (middle, -17.0), ("chest", 12.0)] {
        tracks.insert(format!("bone:{bone}.rotation"), serde_json::json!([
            [0,0,0,0], [0.25,0,angle,0], [0.75,0,-angle,0], [1,0,0,0]
        ]));
    }
    serde_json::json!({"include":["swim"],"clips":{"swim":{
        "from":"rest","length":1,"loop":true,"ground":false,"tracks":tracks
    }}})
}

/// The phase 4 slice swimmer: the bent trunk, sail and mirrored fin tree
/// with its web, a claw on each `fin_a_tip` socket, two free barbels under
/// the belly (each welded to the body; the first kept clear of the second)
/// and an independent plate that overlaps the flank.
pub fn slice_swimmer() -> Value {
    use serde_json::json;
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    // Its sculpting was fitted to a trunk that ends in half a ball.
    r["body"]["params"] = serde_json::json!({"caps": "round"});
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    for n in ["pelvis","bend","chest"] {
        intent(&mut r,n,swing([0.,0.,1.],[0.,1.,0.],50.,[-35.,35.]));
    }
    // The curved slice carries a deliberate axial bend through the
    // attachment, transfer and sculpt controls.
    intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[-0.12,0.12],[-0.35,0.35]]}));
    let hinge = json!({"type": "hinge", "axis": [0, 1, 0], "min": -30, "max": 30});
    r["skeleton"] = json!({"joints": [
        {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03, "constraint": swing([1.,0.,0.],[0.,1.,0.],80.,[-65.,65.])},
        {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022, "constraint": swing([1.,0.,0.],[0.,1.,0.],65.,[-50.,50.])},
        {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012, "constraint": hinge},
        {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012, "constraint": hinge},
        {"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008, "socket": "claw", "facing": [0.08, 0, 0.03]},
        {"id": "fin_b_tip", "parent": "fin_b", "at": [0.08, 0, -0.04], "radius": 0.008}
    ]});
    // Small enough that the body, not the claw, sets the meshing grid.
    let mut claw = pincer(0.075);
    // Seated back over the fin tip, which is too thin to mesh whole at this size.
    let back = 0.03;
    for shape in claw["params"]["shapes"].as_array_mut().unwrap() {
        for k in ["center", "a", "b"] { if let Some(y) = shape.get(k).and_then(|p| p[1].as_f64()) { shape[k][1] = json!(y - back); } }
    }
    let pivot = &mut claw["params"]["hinges"]["grip"]["pivot"][1];
    *pivot = json!(pivot.as_f64().unwrap() - back);
    claw["uid"] = json!("claw");
    claw["mount"] = json!({"socket": "claw"});
    claw["connect"] = json!({"mode": "weld"});
    r["parts"] = json!([
        {"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
            "params": {"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}},
        {"uid": "web", "part": "membrane", "mirror": true, "params": {"thickness": 0.006, "edge": 0.01, "columns": 10, "rows": 5, "rails": [
            [{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a"}, {"joint": "fin_a_tip"}],
            [{"joint": "fin_mid", "at": [0.02, 0, -0.012]}, {"joint": "fin_b"}, {"joint": "fin_b_tip"}]]}},
        claw,
        {"uid": "plate", "part": "blob", "mount": {"bind": ["r0", "mid", 0.45], "theta": 60, "depth": 1.0}, "surface": "independent",
            "connect": {"mode": "overlap"}, "params": {"radii": [0.05, 0.012, 0.04], "bone": true}}
    ]);
    let barbel = |uid: &str, u: f64| json!({"uid": uid, "generator": "chain", "role": "fin", "mirror": false,
        "mount": {"bind": ["r0", "mid", u], "theta": -90, "depth": 0.9},
        "segments": [[0, -0.08, 0.0], [0, -0.06, 0.02]], "radii": [0.022, 0.016, 0.01],
        "articulation":{"each":swing([0.,-1.,0.],[0.,0.,1.],65.,[-45.,45.])}});
    let mut a = barbel("barbel_a", 0.3);
    a["connect"] = json!([{"mode": "weld"}, {"mode": "clear", "to": "barbel_b"}]);
    let mut b = barbel("barbel_b", 0.7);
    b["connect"] = json!({"mode": "weld"});
    r["limbs"] = json!([a, b]);
    r["motion"] = axial_slice_motion("bend");
    r
}

/// A two-fingered grip `size` long: a palm, a fixed finger and a finger on a
/// `grip` hinge. Seated on a socket, its y axis points out of it.
pub fn pincer(size: f64) -> Value {
    let at = |v: [f64; 3]| v.map(|x| x * size);
    // Fingers thinner than this break up at the tests' clay size.
    let r = (0.14 * size).max(0.0135);
    serde_json::json!({"part": "prims", "params": {"blend": 0.2 * size,
        "hinges": {"grip": {"pivot": at([0.0, 0.3, 0.2]), "axis": [1, 0, 0], "angle": 35, "role": "grip"}},
        "shapes": [
            {"type": "ellipsoid", "center": at([0.0, 0.1, 0.0]), "radii": at([0.2, 0.3, 0.3])},
            {"type": "cone", "a": at([0.0, 0.3, -0.15]), "b": at([0.0, 1.0, -0.2]), "r": [r, r]},
            {"type": "cone", "hinge": "grip", "blend": 0.0, "a": at([0.0, 0.35, 0.22]), "b": at([0.0, 1.0, 0.25]), "r": [r, r]}]}})
}

/// A hand with no moving piece.
pub fn mitten(size: f64) -> Value {
    serde_json::json!({"part": "prims", "params": {"blend": 0.2 * size, "shapes": [
        {"type": "cone", "a": [0, 0, 0], "b": [0, 0.8 * size, 0], "r": [0.2 * size, 0.24 * size]}]}})
}

/// A split-toed hoof tip with its own sole contacts, for the quadruped's legs.
pub fn hoof() -> Value {
    serde_json::json!({"part": "prims", "contactMode": "anatomical", "params": {"blend": 0.01,
        "contacts": {"heel": [0, -0.07, -0.03], "sole": [0, -0.07, 0.02], "toe": [0, -0.07, 0.07]},
        "shapes": [
            {"type": "cone", "a": [0.018, 0, 0], "b": [0.018, -0.045, 0.03], "r": [0.03, 0.025]},
            {"type": "cone", "a": [-0.018, 0, 0], "b": [-0.018, -0.045, 0.03], "r": [0.03, 0.025]}]}})
}

/// Params of a small round part, with a bone of its own when `boned`.
pub fn bead(boned: bool) -> Value {
    let mut p = serde_json::json!({"blend": 0.004, "shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.022, 0.022, 0.022]}]});
    if boned { p["cap"] = serde_json::json!("look"); }
    p
}

/// A body with no trunk: a low dome with `arms` rounded arms.
pub fn star(arms: usize, rigid: bool) -> Value {
    let shapes: Vec<Value> = std::iter::once(serde_json::json!({"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.16, 0.09, 0.16]}))
        .chain((0..arms).map(|i| {
            let a = std::f64::consts::TAU * i as f64 / arms as f64;
            let d = if arms == 2 { [a.cos(), 0.0] } else { [a.sin(), a.cos()] };
            serde_json::json!({"type": "cone", "blend": 0.05, "a": [0, 0, 0], "b": [0.36 * d[0], 0, 0.36 * d[1]], "r": [0.08, 0.035]})
        })).collect();
    serde_json::json!({"part": "radial_body", "params": {"arms": arms, "rigid": rigid, "shapes": shapes}})
}

/// Explicit test-only local intent on one resolved bone. Deliberately
/// requires the caller to name its bone and range; never scans tracks or
/// unlocks an entire asset. Keep independent angular and linear fields.
pub fn intent(r: &mut Value, bone: &str, fields: Value) {
    let row = &mut r["rig"]["constraints"][bone];
    if row.is_null() { *row = serde_json::json!({}); }
    for (k,v) in fields.as_object().expect("typed intent object") {
        assert!(row.get(k).is_none() || row[k] == *v, "conflicting test intent for {bone}.{k}");
        row[k] = v.clone();
    }
}
pub fn swing(axis: [f64;3], up: [f64;3], cone: f64, twist: [f64;2]) -> Value {
    serde_json::json!({"type":"swing","axis":axis,"up":up,"cone":cone,"twist":twist})
}
pub fn free() -> Value {
    serde_json::json!({"type":"free","forward":[0,0,1],"up":[0,1,0]})
}

/// Two bodies that press themselves for different reasons, and the pieces they are made of.
pub fn blank(stations: &[[f64; 4]], bones: &[&str]) -> Value {
    let mut r = gb_tools::ops::new_recipe("soft", "blank").unwrap();
    // What is held and pressed here was fitted to a trunk that ends in half a ball.
    r["body"]["params"] = serde_json::json!({"caps": "round"});
    r["clay"] = serde_json::json!({"voxel": 0.018, "smoothing": 3, "weightFalloff": 0.03});
    r["spine"] = stations.iter().enumerate().map(|(i, s)| serde_json::json!({"id": format!("r{i}"), "y": s[0], "z": s[1], "w": s[2], "h": s[3]})).collect();
    r["rig"] = serde_json::json!({"spine": bones.iter().enumerate().map(|(i, n)| serde_json::json!({"name": n, "station": format!("r{i}")})).collect::<Vec<_>>()});
    r
}
pub fn limb(uid: &str, role: &str, bind: Value, theta: f64, depth: f64, segments: Value, radii: Value) -> Value {
    serde_json::json!({"uid": uid, "generator": "chain", "role": role, "mirror": true, "mount": {"bind": bind, "theta": theta, "depth": depth}, "segments": segments, "radii": radii})
}
pub fn clip(r: &mut Value, tracks: Value) { r["motion"] = serde_json::json!({"include": ["press"], "clips": {"press": {"from": "rest", "length": 2, "loop": true, "ground": false, "tracks": tracks}}}); }
/// Away, on from 0.8 s to 1.2 s, and away again.
pub fn press(x: f64, y: f64, z: f64) -> Value { serde_json::json!([[0, 0, 0, 0], [0.4, 0, 0, 0], [0.8, x, y, z], [1.2, x, y, z], [1.6, 0, 0, 0], [2, 0, 0, 0]]) }

/// A round body that swims, with a long flipper that swings back against its side.
pub fn seal() -> Value {
    let mut r = blank(&[[0.45, -0.7, 0.08, 0.08], [0.45, -0.35, 0.2, 0.18], [0.45, 0.05, 0.27, 0.25], [0.45, 0.4, 0.2, 0.19], [0.5, 0.75, 0.1, 0.1]], &["tail", "belly", "chest", "neck", "head"]);
    r["limbs"] = serde_json::json!([limb("fin", "arm", serde_json::json!(["r2", "r3", 0.6]), -15.0, 0.8, serde_json::json!([[0.13, -0.04, -0.05], [0.16, -0.03, -0.12], [0.1, -0.01, -0.1]]), serde_json::json!([0.07, 0.06, 0.05, 0.03]))]);
    // This matched flipper-press family deliberately holds a moving shoulder
    // from the authored rest. Its tip and unrelated parts stay at bind.
    r["limbs"][0]["articulation"]["first"] = swing([1.,0.,0.],[0.,1.,0.],70.,[-60.,60.]);
    for n in ["tail", "belly", "chest", "neck", "head"] {
        intent(&mut r,n,swing([0.,0.,1.],[0.,1.,0.],25.,[-25.,25.]));
    }
    intent(&mut r,"tail",serde_json::json!({"translation":[[-0.03,0.03],[-0.12,0.12],[-0.03,0.03]]}));
    clip(&mut r, serde_json::json!({"bone:fin_0_L.rotation": press(0.0, 46.0, 0.0)}));
    r
}
/// A walker that folds a heavy thigh up against its flank.
pub fn sitter() -> Value {
    let mut r = blank(&[[0.6, -0.45, 0.16, 0.18], [0.6, -0.1, 0.2, 0.22], [0.62, 0.3, 0.17, 0.2], [0.72, 0.6, 0.09, 0.1]], &["pelvis", "belly", "ribs", "head"]);
    let leg = |uid: &str, bind: Value, s: f64| limb(uid, "leg", bind, -5.0, 0.75, serde_json::json!([[0.07, -0.2, 0.1 * s], [0.0, -0.2, -0.12 * s], [0.0, -0.15, 0.05]]), serde_json::json!([0.1, 0.07, 0.045, 0.04]));
    r["limbs"] = serde_json::json!([limb("hind", "leg", serde_json::json!(["r0", "r1", 0.15]), -25.0, 0.75, serde_json::json!([[0.09, -0.2, 0.1], [0.0, -0.24, -0.1], [0.0, -0.13, 0.05]]), serde_json::json!([0.09, 0.075, 0.05, 0.04])), leg("fore", serde_json::json!(["r2", "r3", 0.1]), -0.6)]);
    // A deliberately mobile two-pair support fixture, including a deep
    // authored thigh press from rest.
    for l in r["limbs"].as_array_mut().unwrap() {
        l["articulation"] = serde_json::json!({
            "each":swing([0.,-1.,0.],[0.,0.,1.],110.,[-80.,80.]),
            "first":swing([0.,-1.,0.],[0.,0.,1.],100.,[-80.,80.]),
            "last":swing([0.,0.,1.],[0.,1.,0.],80.,[-65.,65.])
        });
    }
    for n in ["pelvis","belly","ribs","head"] {
        intent(&mut r,n,swing([0.,0.,1.],[0.,1.,0.],35.,[-30.,30.]));
    }
    intent(&mut r,"pelvis",serde_json::json!({"translation":[[-0.06,0.06],[-0.18,0.18],[-0.06,0.06]]}));
    clip(&mut r, serde_json::json!({"bone:hind_0_L.rotation": press(-75.0, 20.0, 0.0), "bone:hind_1_L.rotation": press(60.0, 0.0, 0.0)}));
    r
}
