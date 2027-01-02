//! Triangle data of a `mesh` shape: an imported model carried inside the
//! recipe, so the recipe stays one self-contained file. Written by
//! `globberator import`.
//!
//! `{"vertices": base64 of little-endian f32 x, y, z, "triangles": base64 of
//! little-endian u32 indices}`
use anyhow::{bail, ensure, Result};
use gb_core::{field_fact::{keys, FieldFact, FieldGroup}, json, math::*};
use serde_json::{json as j, Value};
use std::collections::HashMap;

pub const MESH_FIELDS: [FieldFact; 3] = [
    FieldFact::with_example("vertices", "Required standard base64 bytes, consecutive little-endian f32 xyz triplets (12 bytes per vertex) in local recipe units, before shape size/rotation/center and mount. All positions finite.", r#""AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/""#),
    FieldFact::with_example("triangles", "Required standard base64 bytes, consecutive little-endian u32 index triplets (12 bytes per triangle), zero-based indices within vertices. 1..200,000 triangles. Closed opposite-wound edges required for clay; keep true accepts open surfaces.", r#""AAAAAAIAAAABAAAAAAAAAAEAAAADAAAAAAAAAAMAAAACAAAAAQAAAAIAAAADAAAA""#),
    FieldFact::with_example("source", "Optional provenance written by import as source file basename; not a path read at build time. Geometry only; imported texture, rig and motion data are not stored here.", r#""model.obj""#),
];

pub const MESH_KEYS: &[&str] = &keys(&MESH_FIELDS);

/// Payload shared by each mesh shape consumer; aliases map here.
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.params.prims.shapes.mesh.mesh", &MESH_FIELDS)]
}
/// Largest mesh a recipe carries.
pub const MAX_TRIANGLES: usize = 200_000;

pub struct MeshShape { pub verts: Vec<V3>, pub tris: Vec<[u32; 3]> }

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { ALPHABET[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Strict: a damaged payload is an error, never different geometry.
fn decode(text: &str) -> Result<Vec<u8>> {
    let raw = text.as_bytes();
    ensure!(raw.len() % 4 == 0, "base64 length is not a multiple of 4");
    let body = raw.strip_suffix(b"==").or_else(|| raw.strip_suffix(b"=")).unwrap_or(raw);
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in body {
        let v = match c {
            b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62, b'/' => 63, _ => bail!("invalid base64 character"),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    ensure!(acc == 0, "base64 has trailing bits");
    Ok(out)
}

impl MeshShape {
    pub fn to_json(&self) -> Value {
        let v: Vec<u8> = self.verts.iter().flatten().flat_map(|x| (*x as f32).to_le_bytes()).collect();
        let t: Vec<u8> = self.tris.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        j!({"vertices": encode(&v), "triangles": encode(&t)})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let o = value.as_object().ok_or_else(|| anyhow::anyhow!("mesh must be an object written by `globberator import`"))?;
        if let Some(k) = o.keys().find(|k| !MESH_KEYS.contains(&k.as_str())) { return Err(gb_core::diagnostic::Diagnostic::error("mesh.unknownField","mesh",format!("/mesh/{}",gb_core::diagnostic::pointer(k)),format!("unknown mesh key {k:?}"),Some(j!(k)),j!({"enum":MESH_KEYS})).into()); }
        let bytes = |k: &str| decode(json::s(value, k).ok_or_else(|| anyhow::anyhow!("mesh needs {k}"))?);
        let (v, t) = (bytes("vertices")?, bytes("triangles")?);
        ensure!(v.len() % 12 == 0 && t.len() % 12 == 0, "mesh data is cut short");
        let word = |c: &[u8]| [c[0], c[1], c[2], c[3]];
        let f: Vec<f64> = v.chunks_exact(4).map(|c| f32::from_le_bytes(word(c)) as f64).collect();
        let i: Vec<u32> = t.chunks_exact(4).map(|c| u32::from_le_bytes(word(c))).collect();
        let out = MeshShape { verts: f.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(), tris: i.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect() };
        out.validate()?;
        Ok(out)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(!self.tris.is_empty(), "mesh has no triangles");
        ensure!(self.tris.len() <= MAX_TRIANGLES, "mesh has {} triangles; the limit is {MAX_TRIANGLES}. Decimate it first", self.tris.len());
        ensure!(self.verts.iter().flatten().all(|x| x.is_finite()), "mesh has a non-finite position");
        if let Some((row,col,i))=self.tris.iter().enumerate().find_map(|(r,t)|t.iter().enumerate().find(|(_,i)|(**i as usize)>=self.verts.len()).map(|(c,i)|(r,c,*i))) {
            return Err(gb_core::diagnostic::Diagnostic::error("mesh.index","mesh",format!("/mesh/triangles/{row}/{col}"),"mesh has an index outside its vertices",Some(j!(i)),j!({"type":"integer","minimum":0,"exclusiveMaximum":self.verts.len()})).into());
        }
        Ok(())
    }

    /// Edges not shared by exactly two oppositely wound triangles. Zero means
    /// the surface is closed and has an inside.
    pub fn open_edges(&self) -> usize {
        let mut edges: HashMap<(u32, u32), (i32, u32)> = HashMap::new();
        for t in &self.tris {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let e = edges.entry((a.min(b), a.max(b))).or_default();
                e.0 += if a < b { 1 } else { -1 };
                e.1 += 1;
            }
        }
        edges.values().filter(|e| e.0 != 0 || e.1 != 2).count()
    }

    /// The closed bodies to fuse one by one. Bodies that overlap must not go in
    /// as one surface: inside-outside parity would cancel where they cross. A
    /// file mixing inward and outward bodies has cavities, so it stays whole.
    pub fn bodies(&self) -> Vec<Vec<[u32; 3]>> {
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i { up[i as usize] = up[up[i as usize] as usize]; i = up[i as usize]; }
            i
        }
        let mut up: Vec<u32> = (0..self.verts.len() as u32).collect();
        for t in &self.tris {
            for (a, b) in [(t[0], t[1]), (t[1], t[2])] {
                let (a, b) = (root(&mut up, a), root(&mut up, b));
                up[a.max(b) as usize] = a.min(b);
            }
        }
        let mut groups: std::collections::BTreeMap<u32, Vec<[u32; 3]>> = Default::default();
        for t in &self.tris { groups.entry(root(&mut up, t[0])).or_default().push(*t); }
        let outward = |g: &Vec<[u32; 3]>| {
            let o = self.verts[g[0][0] as usize];
            g.iter().map(|t| { let [a, b, c] = t.map(|i| sub(self.verts[i as usize], o)); dot(a, cross(b, c)) }).sum::<f64>() >= 0.0
        };
        let first = outward(groups.values().next().unwrap());
        if groups.values().any(|g| outward(g) != first) { return vec![self.tris.clone()]; }
        groups.into_values().collect()
    }

    /// Mean thickness of the thinnest closed body: twice its volume over its area.
    pub fn thinnest(&self) -> f64 {
        self.bodies().iter().map(|g| {
            let o = self.verts[g[0][0] as usize];
            let (v, a) = g.iter().fold((0.0, 0.0), |(v, a), t| {
                let [p, q, r] = t.map(|i| sub(self.verts[i as usize], o));
                (v + dot(p, cross(q, r)) / 6.0, a + 0.5 * len(cross(sub(q, p), sub(r, p))))
            });
            2.0 * v.abs() / a.max(1e-300)
        }).fold(f64::INFINITY, f64::min)
    }

    pub fn bounds(&self) -> (V3, V3) {
        self.verts.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), v| ([0, 1, 2].map(|k| lo[k].min(v[k])), [0, 1, 2].map(|k| hi[k].max(v[k]))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tetra() -> MeshShape {
        MeshShape { verts: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], tris: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]] }
    }

    #[test]
    fn mesh_data_survives_json_and_damage_is_refused() {
        let m = tetra();
        let v = m.to_json();
        let back = MeshShape::from_json(&v).unwrap();
        assert_eq!((&back.verts, &back.tris), (&m.verts, &m.tris));
        for (key, bad) in [("vertices", "AAA*"), ("vertices", "AAAA"), ("triangles", "")] {
            let mut d = v.clone();
            d[key] = j!(bad);
            assert!(MeshShape::from_json(&d).is_err(), "{key} {bad}");
        }
    }

    #[test]
    fn mesh_fact_payload_example_is_a_closed_tetrahedron() {
        let value=Value::Object(MESH_FIELDS.iter().map(|f|(
            f.key.to_owned(), serde_json::from_str::<Value>(f.example.unwrap()).unwrap()
        )).collect());
        let mesh=MeshShape::from_json(&value).unwrap();
        assert_eq!(mesh.verts,tetra().verts);
        assert_eq!(mesh.tris,tetra().tris);
        assert_eq!(mesh.open_edges(),0);
        let mut invalid=value.clone();
        invalid["texture"]=j!("unread.png");
        let e=MeshShape::from_json(&invalid).err().unwrap().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((e.code,e.path.as_str()),("mesh.unknownField","/mesh/texture"));
        assert_eq!(e.received,Some(j!("texture")));
        assert_eq!(e.allowed["enum"],j!(["vertices","triangles","source"]));
        invalid=value.clone();
        invalid["triangles"]=j!(encode(&[0u32,1,4].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>()));
        let e=MeshShape::from_json(&invalid).err().unwrap().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((e.code,e.path.as_str()),("mesh.index","/mesh/triangles/0/2"));
        assert_eq!(e.received,Some(j!(4)));
        assert_eq!(e.allowed["exclusiveMaximum"],j!(4));
    }

    #[test]
    fn overlapping_bodies_split_and_cavities_stay_whole() {
        let two = |flip: bool| {
            let (a, mut b) = (tetra(), tetra());
            if flip { for t in &mut b.tris { t.swap(1, 2); } }
            MeshShape { verts: [a.verts, b.verts.iter().map(|v| scale(*v, 0.5)).collect()].concat(), tris: [a.tris, b.tris.iter().map(|t| t.map(|i| i + 4)).collect()].concat() }
        };
        assert_eq!(two(false).bodies().len(), 2);
        assert_eq!(two(true).bodies().len(), 1);
    }

    #[test]
    fn a_missing_face_is_open() {
        let mut m = tetra();
        assert_eq!(m.open_edges(), 0);
        m.tris.pop();
        assert_eq!(m.open_edges(), 3);
    }
}
