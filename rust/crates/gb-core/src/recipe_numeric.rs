//! The authored numeric shape schema. Keep keys and types together where
//! there was already an inventory; geometry, range and domain rules still
//! belong to the existing generator/constraint readers.
use crate::{diagnostic::{pointer, Diagnostic}, json, numeric::{self, Field, Kind::*}};
use serde_json::Value;
const fn k(name: &'static str) -> Field { Field::new(name, Other) }
const fn n(name: &'static str) -> Field { Field::new(name, Number) }
const fn v(name: &'static str) -> Field { Field::new(name, Tuple(3)) }
const fn a(name: &'static str) -> Field { Field::new(name, List) }
const fn r(name: &'static str, members: usize) -> Field { Field::new(name, Rows(members)) }

const LIMBS: [Field; 32] = [k("uid"), k("generator"), k("role"), k("mount"), k("mirror"), r("segments",3), a("radii"), k("sections"), Field::new("sectionsFront", AutomaticTuple(3)), k("skinSpread"), k("joints"),
    k("terminal"), k("tip"), n("scale"), v("rootOffset"), n("rootBlend"), n("rootReach"), a("girdle"), n("girdleFollow"), n("girdleWidth"),
    k("shapes"), n("shapeBlend"), n("tone"), n("blend"), k("dynamics"), k("motion"), k("bendLimits"), k("stance"), k("surface"), k("connect"), k("articulation"), k("pivot")];
const PARTS: [Field; 20] = [k("uid"), k("part"), k("mount"), k("on"), k("onLimb"), n("at"), n("theta"), v("offset"), k("bone"), n("inset"),
    k("mirror"), v("normal"), k("orient"), k("params"), k("surface"), k("connect"), k("row"), k("layer"), k("pivot"), n("rootReach")];
const MOUNTS: [Field; 5] = [Field::new("bind", Bind), n("theta"), n("depth"), k("frame"), k("socket")];
const TIPS: [Field; 5] = [k("part"), k("params"), Field::new("forward", AutomaticTuple(3)), Field::new("up", AutomaticTuple(3)), k("contactMode")];
const BLOB: [Field; 9] = [v("offset"), v("radii"), n("pitch"), n("yaw"), n("roll"), k("bone"), k("tag"), n("blend"), n("tone")];
pub const LIMB_KEYS: [&str; 32] = numeric::names(&LIMBS);
pub const PART_KEYS: [&str; 20] = numeric::names(&PARTS);
pub const MOUNT_KEYS: [&str; 5] = numeric::names(&MOUNTS);
pub const TIP_KEYS: [&str; 5] = numeric::names(&TIPS);
pub const BLOB_PARAM_KEYS: [&str; 9] = numeric::names(&BLOB);
// The existing prims key table, used before expansion; generator re-exports it.
const PRIMS: [Field; 19] = [v("offset"), n("pitch"), n("yaw"), n("roll"), n("blend"), n("tone"), k("tag"), r("chain",3), k("shapes"), k("dynamics"), k("contacts"), n("size"), k("cap"), k("hinges"), k("joint"), k("slide"), k("_bones"), k("_own"), k("_frame")];
const SHAPES: [Field; 30] = [k("type"), v("center"), v("radii"), n("pitch"), n("yaw"), n("roll"), v("a"), v("b"), k("r"), r("rings",5), v("across"), n("blend"), n("tone"), k("subtract"), k("intersect"), n("bone"), k("hinge"), k("mesh"), n("size"), k("keep"),
    n("length"), n("width"), n("thickness"), r("outline",2), n("bend"), n("cup"), a("segments"), r("path",3), k("coil"), k("ridges")];
pub const PRIMS_PARAM_KEYS: &[&str] = &numeric::names(&PRIMS);
pub const PRIMS_SHAPE_KEYS: &[&str] = &numeric::names(&SHAPES);

fn mapped_vectors(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (name, at) in v.as_object().into_iter().flatten() { numeric::check(at, id, &format!("{path}/{}", pointer(name)), Tuple(3))?; }
    Ok(())
}
fn shapes(v: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    for (i, s) in v.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}/{i}");
        numeric::fields(s, id, &at, &SHAPES)?;
        match s["type"].as_str() {
            Some("cone") => numeric::field(s, id, &at, "r", Tuple(2))?,
            Some("sweep") => {
                numeric::field(s, id, &at, "r", NumberOrList)?;
                numeric::numbers(&s["coil"], id, &format!("{at}/coil"), &["turns", "radius", "shrink", "rise"])?;
                numeric::numbers(&s["ridges"], id, &format!("{at}/ridges"), &["count", "height"])?;
            }
            _ => {}
        }
    }
    Ok(())
}
fn prims(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::fields(p, id, path, &PRIMS)?;
    shapes(&p["shapes"], id, &format!("{path}/shapes"))?;
    mapped_vectors(&p["contacts"], id, &format!("{path}/contacts"))?;
    for (name, h) in p["hinges"].as_object().into_iter().flatten() {
        let at = format!("{path}/hinges/{}", pointer(name));
        numeric::fields(h, id, &at, &[v("pivot"), v("axis"), n("angle")])?;
    }
    numeric::fields(&p["slide"], id, &format!("{path}/slide"), &[v("axis"), Field::new("range", Tuple(2))])?;
    Ok(())
}
fn trace(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::fields(&p["trace"], id, &format!("{path}/trace"), &[n("scale"), Field::new("origin", Tuple(2))])
}
fn profile_head(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    trace(p, id, path)?;
    numeric::fields(p, id, path, &[n("size"), n("pitch"), n("blend"), r("sections",4), r("bumps",5)])?;
    if !p["crease"].is_null() { numeric::fields(&p["crease"], id, &format!("{path}/crease"), &[n("xmax"), n("center"), n("width"), r("terms",3), r("line",0)])?; }
    if !p["roundness"].is_null() { numeric::fields(&p["roundness"], id, &format!("{path}/roundness"), &[n("base"), r("boosts",3)])?; }
    for (i, f) in p["features"].as_array().into_iter().flatten().enumerate() { numeric::fields(f, id, &format!("{path}/features/{i}"), &[v("radii"), n("x"), n("y"), n("inset"), n("blend"), n("tone")])?; }
    Ok(())
}
fn drop_ear(p: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    trace(p, id, path)?;
    numeric::fields(p, id, path, &[r("levels",5), a("extraLevels"), v("pivot"), n("foldScale"), n("trailingCurl"), n("billowScale"), Field::new("clearance", Clearance), n("tone")])?;
    numeric::numbers(&p["rest"], id, &format!("{path}/rest"), &["splay", "swing"])
}
/// Anchors already have a typed reader; preserve precise numeric member pointers.
fn anchor(a: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    numeric::field(a, id, path, "at", Tuple(3))?;
    if let Some(from) = a.get("from").filter(|v| v.is_object()) { anchor(from, id, &format!("{path}/from"))?; }
    Ok(())
}
fn late(part: &Value, id: &str, path: &str) -> Result<(), Diagnostic> {
    let p = &part["params"];
    match part["part"].as_str() {
        Some("volume") => {
            numeric::field(p, id, path, "order", Number)?;
            for key in ["width", "depth"] { numeric::field(p, id, path, key, NumberOrRows(2))?; }
            for (i, a) in p["anchors"].as_array().into_iter().flatten().enumerate() { anchor(a, id, &format!("{path}/anchors/{i}"))?; }
        }
        Some("membrane") => for (i, rail) in p["rails"].as_array().into_iter().flatten().enumerate() {
            for (j, a) in rail.as_array().into_iter().flatten().enumerate() { anchor(a, id, &format!("{path}/rails/{i}/{j}"))?; }
        },
        _ => {}
    }
    Ok(())
}
/// Cheap structural pass over authored values before expansion. Motion and domain
/// ranges remain with existing readers. Whole null directions reset to auto.
pub fn validate(recipe: &Value, name: &str) -> Result<(), Diagnostic> {
    numeric::numbers(&recipe["clay"], name, "/clay", &["voxel", "smoothing", "weightFalloff"])?;
    let body = &recipe["body"];
    let p = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => numeric::field(p, "body", "/body/params", "blend", Number)?,
        Some("profile_body") => numeric::fields(p, "body", "/body/params", &[n("samples"), n("blend"), r("profile",5)])?,
        Some("radial_body") => { numeric::field(p, "body", "/body/params", "arms", Number)?; prims(p, "body", "/body/params")?; }
        _ => {}
    }
    for (i, limb) in json::arr(recipe, "limbs").iter().enumerate() {
        let id = json::s(limb, "uid").unwrap_or(name);
        let path = format!("/limbs/{i}");
        numeric::fields(limb, id, &path, &LIMBS)?;
        numeric::fields(&limb["mount"], id, &format!("{path}/mount"), &MOUNTS)?;
        // A whole null keeps the inherited/default articulation.
        if let Some(root) = limb["articulation"].get("root").filter(|v| !v.is_null()) { numeric::check(root, id, &format!("{path}/articulation/root"), Tuple(2))?; }
        shapes(&limb["shapes"], id, &format!("{path}/shapes"))?;
        let tip = &limb["tip"];
        let at = format!("{path}/tip");
        numeric::fields(tip, id, &at, &TIPS)?;
        if let Some(part) = tip["part"].as_str() {
            let params = format!("{at}/params");
            if part == "paw_digitigrade" { numeric::field(&tip["params"], id, &params, "size", Number)?; }
            else { prims(&tip["params"], id, &params)?; }
        }
    }
    for (i, part) in json::arr(recipe, "parts").iter().enumerate() {
        let id = json::s(part, "uid").unwrap_or(name);
        let path = format!("/parts/{i}");
        numeric::fields(part, id, &path, &PARTS)?;
        numeric::fields(&part["mount"], id, &format!("{path}/mount"), &MOUNTS)?;
        let p = &part["params"];
        let at = format!("{path}/params");
        match part["part"].as_str() {
            Some("blob") => numeric::fields(p, id, &at, &BLOB)?,
            Some("prims") => prims(p, id, &at)?,
            Some("profile_head") => profile_head(p, id, &at)?,
            Some("drop_ear") => drop_ear(p, id, &at)?,
            Some("volume" | "membrane") => late(part, id, &at)?,
            _ => {}
        }
    }
    for (name_key, glide) in recipe["rig"]["glides"].as_object().into_iter().flatten() {
        let path = format!("/rig/glides/{}", pointer(name_key));
        for lane in ["along", "across"] { numeric::field(&glide[lane], name, &format!("{path}/{lane}"), "range", Tuple(2))?; }
    }
    for (i, j) in json::arr(&recipe["skeleton"], "joints").iter().enumerate() {
        let id = json::s(j, "id").unwrap_or(name);
        let path = format!("/skeleton/joints/{i}");
        numeric::field(j, id, &path, "blend", Number)?;
    }
    Ok(())
}
