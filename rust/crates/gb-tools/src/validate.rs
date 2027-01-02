//! GLB validation: a structural check in Rust, plus the Khronos validator
//! when Node and tools/node_modules are available.
use crate::import::{harmless, list, worlds};
use anyhow::Result;
use gb_core::{json as j,diagnostic::{Diagnostic,pointer}};
use gb_gltf::Glb;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Structural checks every GLB we write must pass.
pub fn structural(bytes: &[u8]) -> Vec<String> {
    let glb = match Glb::parse(bytes) { Ok(g) => g, Err(e) => return vec![e.to_string()] };
    structural_glb(&glb, false).0
}

/// The native writer has no external or extension-only accessor storage.
/// When inspecting another tool's file, distinguish data outside this reader's
/// coverage from malformed embedded data. Khronos validation remains separate.
fn structural_glb(glb: &Glb, outside: bool) -> (Vec<String>, Vec<String>, Vec<Diagnostic>) {
    let mut issues = vec![];
    let mut unmeasured = vec![];
    let mut diagnostics=vec![];
    let mut unavailable = std::collections::HashSet::new();
    let acc = glb.json["accessors"].as_array().map(|a| a.len()).unwrap_or(0);
    let compressed = glb.json["extensionsRequired"].as_array().is_some_and(|a|
        a.iter().any(|e| matches!(e.as_str(), Some("KHR_draco_mesh_compression" | "EXT_meshopt_compression"))));
    for i in 0..acc {
        let a = &glb.json["accessors"][i];
        let unsupported_matrix = matches!(a["type"].as_str(), Some("MAT2" | "MAT3"));
        let storage_absent = a.get("bufferView").is_none() && a.get("sparse").is_none();
        if outside && (unsupported_matrix || compressed && storage_absent) {
            unavailable.insert(i);
            unmeasured.push(format!("accessor {i}: {} is outside this embedded accessor reader's coverage",
                if unsupported_matrix { "matrix layout" } else { "compressed storage" }));
            continue;
        }
        match glb.read(i) {
            Ok((values, components)) => {
                if let Some(k) = values.iter().position(|v| !v.is_finite()) {
                    let d=Diagnostic::error("glb.nonfiniteAccessor","accessor",format!("/accessors/{i}"),"Accessor contains nonfinite value",
                        Some(json!({"element":k/components,"component":k%components,"value":values[k].to_string()})),json!({"type":"number","finite":true}));
                    issues.push(d.to_string());diagnostics.push(d);
                }
            }
            Err(e) => {
                // A GLB may reference an external buffer; no reader or
                // validator callback here follows file or network URIs.
                let why = e.to_string();
                if outside && e.downcast_ref::<Diagnostic>().is_some_and(|d|matches!(d.code,"glb.externalBuffer"|"glb.meshoptFallback")) {
                    unavailable.insert(i);
                    unmeasured.push(format!("accessor {i}: {why}"));
                } else { issues.push(format!("accessor {i}: {why}")); if let Some(d)=e.downcast_ref::<Diagnostic>(){diagnostics.push(d.clone());} }
            }
        }
    }
    for (mi, m) in glb.json["meshes"].as_array().into_iter().flatten().enumerate() {
        for (pi,p) in m["primitives"].as_array().into_iter().flatten().enumerate() {
            let n = p["attributes"]["POSITION"].as_u64().map(|a| glb.json["accessors"][a as usize]["count"].as_u64().unwrap_or(0)).unwrap_or(0);
            if let Some(ia) = p["indices"].as_u64() {
                let id = ia as usize;
                if !unavailable.contains(&id) {
                    if let Ok((idx, components)) = glb.read(id) {
                        if components != 1 || glb.require_unsigned(id, "indices").is_err() {
                            issues.push(format!("mesh {mi}: expected unsigned scalar indices"));
                        }
                        if idx.iter().any(|&i| !i.is_finite() || i < 0. || i as u64 >= n) { issues.push(format!("mesh {mi}: index out of range")); }
                        // Index triples apply only to triangle-list primitives.
                        if p["mode"].as_u64().unwrap_or(4) == 4 && idx.len() % 3 != 0 { issues.push(format!("mesh {mi}: index count not a multiple of 3")); }
                    }
                }
            }
            // More than four influences are valid GLTF even though native
            // review uses four. Sum over all authored WEIGHTS_n attributes.
            let weights: Vec<_> = p["attributes"].as_object().into_iter().flat_map(|a|a.iter())
                .filter(|(k,_)| k.starts_with("WEIGHTS_")).filter_map(|(_,v)|v.as_u64().map(|i|i as usize)).collect();
            if weights.iter().any(|i|unavailable.contains(i)) {
                unmeasured.push(format!("mesh {mi}: weight normalization involves unmeasured accessors"));
                continue;
            }
            let single = weights.len() == 1;
            let mut total: Option<Vec<f64>> = None;
            let mut complete = true;
            for wa in weights {
                match glb.read(wa) {
                    Ok((w, components)) => {
                        if components != 4 || w.len() as u64 / 4 != n {
                            issues.push(format!("mesh {mi}: expected four skin weights per vertex in each weight set"));
                            complete = false;
                            continue;
                        }
                        if let Some(k) = w.iter().position(|v| *v < 0.0) {
                            let d=Diagnostic::error("glb.negativeWeight","weight",format!("/accessors/{wa}"),"Negative skin weight",
                                Some(json!({"vertex":k/4,"influence":k%4,"weight":w[k]})),json!({"weight":{"minimum":0}}));
                            issues.push(d.to_string());diagnostics.push(d);
                        }
                        if single {
                            if let Some((vertex,sum))=w.chunks_exact(4).map(|c|c.iter().sum::<f64>()).enumerate().find(|(_,sum)|(sum-1.).abs()>2e-3) {
                                let d=Diagnostic::error("glb.weightSum","weight",format!("/accessors/{wa}"),"Skin weights are not normalized",Some(json!({"vertex":vertex,"sum":sum})),json!({"target":1,"absoluteTolerance":2e-3}));
                                issues.push(d.to_string());diagnostics.push(d);
                            }
                        } else if let Some(sums) = &mut total {
                            for (sum, c) in sums.iter_mut().zip(w.chunks_exact(4)) { *sum += c.iter().sum::<f64>(); }
                        } else { total = Some(w.chunks_exact(4).map(|c| c.iter().sum::<f64>()).collect()); }
                    }
                    Err(_) => { complete = false; }
                }
            }
            if complete {
                if let Some((vertex,sum))=total.as_ref().and_then(|sums|sums.iter().copied().enumerate().find(|(_,sum)|(sum-1.).abs()>2e-3)) {
                    let d=Diagnostic::error("glb.weightSum","weight",format!("/meshes/{mi}/primitives/{pi}/attributes"),"Skin weights are not normalized",Some(json!({"vertex":vertex,"sum":sum})),json!({"target":1,"absoluteTolerance":2e-3}));
                    issues.push(d.to_string());diagnostics.push(d);
                }
            }
        }
    }
    (issues, unmeasured, diagnostics)
}

/// Stored associations checked independently of whether the renderer can
/// draw the declared geometry. This is not whole-spec glTF validation.
fn reference_errors(doc: &Value) -> Vec<Diagnostic> {
    use crate::import::list;
    let mut issues = vec![];
    if doc["asset"]["version"] != "2.0" {
        issues.push(Diagnostic::error("glb.assetVersion","asset","/asset/version","Asset version is not glTF 2.0",doc["asset"].get("version").cloned(),json!({"const":"2.0"})));
    }
    if let Err(e) = gb_gltf::hierarchy(doc, None) {
        if let Some(d)=e.downcast_ref::<Diagnostic>() {issues.push(d.clone());}
    }
    let reference=|path:String,v:&Value,table:&str|Diagnostic::error("glb.reference",table,path,"Referenced entry outside table",
        Some(v.clone()),json!({"type":"integer","minimum":0,"exclusiveMaximum":list(doc,table).len(),"table":table}));
    let within = |v: &Value, table: &str| v.as_u64().and_then(|n|usize::try_from(n).ok()).is_some_and(|n|n<list(doc,table).len());
    for (i,n) in list(doc,"nodes").iter().enumerate() {
        for (key, table) in [("mesh","meshes"),("skin","skins"),("camera","cameras")] {
            if n.get(key).is_some_and(|v| !within(v,table)) {
                issues.push(reference(format!("/nodes/{i}/{key}"),&n[key],table));
            }
        }
    }
    if doc.get("scene").is_some_and(|v| !within(v,"scenes")) {
        issues.push(reference("/scene".into(),&doc["scene"],"scenes"));
    }
    for (i,scene) in list(doc,"scenes").iter().enumerate() {
        for (k,n) in list(scene,"nodes").iter().enumerate() {
            if !within(n,"nodes") { issues.push(reference(format!("/scenes/{i}/nodes/{k}"),n,"nodes")); }
        }
    }
    for (i,s) in list(doc,"skins").iter().enumerate() {
        for (k,v) in list(s,"joints").iter().enumerate() {
            if !within(v,"nodes") { issues.push(reference(format!("/skins/{i}/joints/{k}"),v,"nodes")); }
        }
        for (key,table) in [("skeleton","nodes"),("inverseBindMatrices","accessors")] {
            if s.get(key).is_some_and(|v| !within(v,table)) { issues.push(reference(format!("/skins/{i}/{key}"),&s[key],table)); }
        }
    }
    for (i,m) in list(doc,"meshes").iter().enumerate() {
        for (k,p) in list(m,"primitives").iter().enumerate() {
            if p.get("indices").is_some_and(|v| !within(v,"accessors")) {
                issues.push(reference(format!("/meshes/{i}/primitives/{k}/indices"),&p["indices"],"accessors"));
            }
            // Additional influences are valid when both attributes of each
            // set exist. A lone JOINTS_n or WEIGHTS_n is a malformed
            // association, independently of the four-influence reader limit.
            if let Some(attrs)=p["attributes"].as_object() {
                for name in attrs.keys() {
                    let other=name.strip_prefix("JOINTS_").map(|n|format!("WEIGHTS_{n}"))
                        .or_else(||name.strip_prefix("WEIGHTS_").map(|n|format!("JOINTS_{n}")));
                    if let Some(other)=other.filter(|a|!attrs.contains_key(a)) {
                        issues.push(Diagnostic::error("glb.pairedAttribute",name,format!("/meshes/{i}/primitives/{k}/attributes/{}",pointer(&other)),"Influence attribute is missing its pair",None,json!({"required":true,"pairedWith":name})));
                    }
                }
            }
            for (n,attrs) in std::iter::once(&p["attributes"]).chain(list(p,"targets").iter()).enumerate() {
                for (key,v) in attrs.as_object().into_iter().flatten() {
                    if !within(v,"accessors") { let field=if n==0{"attributes".into()}else{format!("targets/{}",n-1)};issues.push(reference(format!("/meshes/{i}/primitives/{k}/{field}/{}",pointer(key)),v,"accessors")); }
                }
            }
        }
    }
    // Preserve the actual frozen socket parent/name contract, not an inferred
    // expectation about independent meshes or which bone dominates vertices.
    let nodes = list(doc,"nodes");
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    let metadata = &doc["scenes"][scene]["extras"]["globberator"];
    for (i,socket) in list(metadata,"sockets").iter().enumerate() {
        let (Some(name),Some(host)) = (socket["name"].as_str(),socket["bone"].as_str()) else { continue };
        let found:Vec<_> = nodes.iter().enumerate().filter(|(_,n)| n["name"]==name).map(|(i,_)| i).collect();
        match found.as_slice() {
            [] => issues.push(Diagnostic::error("export.missingSocket",name,format!("/scenes/{scene}/extras/globberator/sockets/{i}"),"Socket missing",Some(json!(0)),json!({"count":1,"parent":host}))),
            [node] if !nodes.iter().any(|p|p["name"]==host &&
                list(p,"children").iter().any(|c|c.as_u64()==Some(*node as u64))) =>
                issues.push(Diagnostic::error("export.socketHost",name,format!("/nodes/{node}"),"Socket host differs from metadata",Some(json!(nodes.iter().filter(|p|list(p,"children").iter().any(|c|c.as_u64()==Some(*node as u64))).map(|p|&p["name"]).collect::<Vec<_>>())),json!({"parent":host}))),
            [_] => {},
            _ => issues.push(Diagnostic::error("export.ambiguousSocket",name,format!("/scenes/{scene}/extras/globberator/sockets/{i}"),"Socket name is ambiguous",Some(json!(found.len())),json!({"count":1,"parent":host}))),
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_gltf::{Document, Joint, Material, MeshData};

    fn triangle() -> Document {
        Document {
            scene_name: "validator fixture".into(),
            joints: vec![Joint { name: "root".into(), parent: None, rest: [0.0; 3] }],
            meshes: vec![MeshData {
                name: "Triangle".into(),
                positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
                normals: [0., 0., 1.].repeat(3),
                joints: vec![0; 12],
                weights: [1., 0., 0., 0.].repeat(3),
                indices: vec![0, 1, 2],
                ..Default::default()
            }],
            material: Material::Clay { name: "Clay".into(), roughness: 0.85 },
            animations: vec![],
            scene_extras: None,
        }
    }

    #[test]
    fn recognize_the_executable_layout_and_workspace_identity() {
        use std::fs;
        let scratch = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let repo = scratch.path();
        let rust = repo.join("rust");
        let tools = rust.join("tools");
        let deps = tools.join("node_modules/gltf-validator");
        fs::create_dir_all(&deps).unwrap();
        for file in [tools.join("validate.mjs"), deps.join("package.json")] { fs::write(file, "").unwrap(); }
        let source = repo.join("unused-checkout");
        let out = repo.join("external-target/release/build/gb-tools-id/out");
        let locate = |exe: &Path| locate_tools(None, Some(exe), &out, &source);
        let target = rust.join("target/release/globberator");
        assert!(locate(&target).is_err());
        for f in ["crates/gb-cli/src/main.rs", "crates/gb-tools/src/validate.rs"] {
            let src = rust.join(f);
            fs::create_dir_all(src.parent().unwrap()).unwrap();
            fs::write(src, "").unwrap();
        }
        fs::write(rust.join("Cargo.toml"), "[workspace]").unwrap();
        assert!(locate(&target).is_err());
        fs::write(rust.join("Cargo.toml"), include_str!("../../../Cargo.toml")).unwrap();
        for exe in [target, rust.join("target/a-target/debug/deps/test"), rust.join("globberator"), repo.join("globberator")] {
            assert_eq!(locate(&exe).unwrap(), tools);
        }
        assert!(locate(&rust.join("unrelated/nested/bin/globberator")).is_err());
        let external = repo.join("external-target/release");
        for unit_out in [out.clone(), external.join("build/gb-tools/0123456789abcdef/out")] {
            for executable in [external.join("globberator"), external.join("deps/test"),
                external.join("build/gb-tools/9876543210abcdef/out/test")] {
                assert_eq!(locate_tools(None, Some(&executable), &unit_out, &rust).unwrap(), tools);
            }
            assert!(locate_tools(None, Some(&external.join("installed/globberator")), &unit_out, &rust).is_err());
        }
        let configured = |dir: &Path| locate_tools(Some(dir.as_os_str()), Some(&rust.join("globberator")), &out, &source);
        assert_eq!(configured(&tools).unwrap(), tools);
        let d=configured(Path::new("")).unwrap_err();
        assert_eq!(d.code,"validator.emptyTools");
        assert_eq!(d.received,Some(json!("")));
        let d=configured(&rust).unwrap_err();
        assert_eq!(d.code,"validator.scriptMissing");
        assert_eq!(d.allowed["requiredFile"],"validate.mjs");
        fs::remove_file(deps.join("package.json")).unwrap();
        let d=configured(&tools).unwrap_err();
        assert_eq!(d.code,"validator.packageMissing");
        assert_eq!(d.allowed["requiredFile"],"node_modules/gltf-validator/package.json");
    }

    #[test]
    fn valid_non_triangle_geometry_is_not_an_invalid_glb() {
        let mut glb = Glb::parse(&triangle().to_glb().unwrap()).unwrap();
        glb.json["asset"]["generator"] = json!("outside");
        // Three points are valid glTF, but not triangle geometry that this
        // native review can faithfully measure.
        glb.json["meshes"][0]["primitives"][0]["mode"] = json!(0);
        assert!(structural_glb(&glb,true).0.is_empty());
        assert!(reference_errors(&glb.json).is_empty());
        let read = reader_preflight(glb,&[]);
        assert_eq!(read["status"],"unsupported","{read}");
        assert_eq!(read["diagnostic"]["code"],"glb.primitiveMode");
        assert_eq!(read["diagnostic"]["received"],0);
        assert_eq!(read["diagnostic"]["allowed"]["const"],4);
    }

    #[test]
    fn validity_preserves_actual_socket_and_hierarchy_contracts() {
        let mut glb = Glb::parse(&triangle().to_glb().unwrap()).unwrap();
        glb.json["scenes"][0]["extras"] = json!({"globberator":{"sockets":[{"name":"socket_X","bone":"root"}]}});
        assert!(reference_errors(&glb.json).iter().any(|e|e.code=="export.missingSocket"));
        glb.json["nodes"][0]["children"] = json!([0]);
        assert!(reference_errors(&glb.json).iter().any(|e|e.code=="glb.hierarchyCycle"));
    }

    #[test]
    fn explicit_required_clip_names_are_not_a_global_motion_gate() {
        use gb_gltf::{Animation, Channel, Track};
        let mut doc=triangle();
        doc.animations.push(Animation{name:"move".into(),weights:None,extras:None,
            tracks:vec![Track{joint:0,times:vec![0.,1.],channel:Channel::Translation(vec![[0.;3],[1.,0.,0.]])}]});
        let mut glb=Glb::parse(&doc.to_glb().unwrap()).unwrap();
        let mut other=glb.json["animations"][0].clone();
        other["name"]=json!("bad");
        other["channels"][0]["target"]["path"]=json!("weights");
        glb.json["animations"].as_array_mut().unwrap().push(other);
        let names=["move".to_owned(),"bad".to_owned(),"missing".to_owned()];
        let (missing,blocked,readable)=required_clips(&glb,&names);
        assert_eq!(missing,vec!["missing".to_owned()]);
        assert_eq!(blocked[0]["clip"],"bad");
        assert_eq!(readable,vec!["move".to_owned()]);
        assert_eq!(reader_preflight(glb,&readable)["status"],"supported");
    }

    #[test]
    fn standalone_validity_reports_missing_and_invalid_without_writing() {
        let scratch=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path=scratch.path().join("input.glb");
        let bytes=triangle().to_glb().unwrap();
        std::fs::write(&path,&bytes).unwrap();
        let expected=vec!["missing".into()];
        let result=validate_file(&path,&expected).unwrap();
        assert_eq!(result["validation"]["errors"],0,"{result}");
        assert_eq!(result["valid"],true,"{result}");
        assert_eq!(result["requiredClipsReadable"],false,"{result}");
        assert_eq!(result["missingRequiredClips"],json!(["missing"]));
        assert_eq!(result["readCompatibility"]["status"],"supported","{result}");
        assert_eq!(std::fs::read(&path).unwrap(),bytes);
        let no_required = validate_file(&path,&[]).unwrap();
        assert_eq!(no_required["valid"],true,"{no_required}");
        assert_eq!(no_required["requiredClipsReadable"],true,"{no_required}");
        let mut nonfinite = triangle();
        nonfinite.meshes[0].normals[0] = f32::NAN;
        let bad_glb = nonfinite.to_glb().unwrap();
        std::fs::write(&path,&bad_glb).unwrap();
        let bad_data = validate_file(&path,&[]).unwrap();
        assert_eq!(bad_data["valid"],false,"{bad_data}");
        assert!(bad_data["validation"]["errors"].as_u64().unwrap()>0,"{bad_data}");
        let d=bad_data["validation"]["diagnostics"].as_array().unwrap().iter().find(|d|d["code"]=="glb.nonfiniteAccessor").unwrap();
        assert_eq!(d["received"],json!({"element":0,"component":0,"value":"NaN"}));
        assert_eq!(bad_data["readCompatibility"]["status"],"not assessed");
        assert_eq!(std::fs::read(&path).unwrap(),bad_glb);
        std::fs::write(&path,b"not a glb").unwrap();
        let bad=validate_file(&path,&expected).unwrap();
        assert!(bad["validation"]["errors"].as_u64().unwrap()>0,"{bad}");
        assert_eq!(bad["valid"],false,"{bad}");
        assert_eq!(bad["requiredClipsReadable"],false,"{bad}");
        assert_eq!(bad["validation"]["diagnostics"][0]["code"],"glb.magic");
        assert_eq!(bad["validation"]["errors"],1);
        assert_eq!(bad["validation"]["diagnostics"][0]["path"],"/header/magic");
        assert_eq!(bad["validation"]["diagnostics"][0]["received"],json!([110,111,116,32]));
        assert_eq!(bad["validation"]["diagnostics"][0]["allowed"]["const"],json!([103,108,84,70]));
        assert_eq!(bad["readCompatibility"]["status"],"not assessed");
        assert_eq!(bad["unmeasuredRequiredClips"],json!(["missing"]));
        assert!(ensure_valid(&bad["validation"]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"not a glb");
    }


    #[test]
    fn rejects_nonfinite_components_and_negative_normalised_weights() {
        let mut doc = triangle();
        assert!(structural(&doc.to_glb().unwrap()).is_empty());
        doc.meshes[0].normals[5] = f32::NAN;
        doc.meshes[0].weights[4..8].copy_from_slice(&[-0.25, 1.25, 0., 0.]);
        let glb=Glb::parse(&doc.to_glb().unwrap()).unwrap();
        let (_,_,diagnostics)=structural_glb(&glb,false);
        let d=diagnostics.iter().find(|d|d.code=="glb.nonfiniteAccessor").unwrap();
        assert_eq!(d.received,Some(json!({"element":1,"component":2,"value":"NaN"})));
        let d=diagnostics.iter().find(|d|d.code=="glb.negativeWeight").unwrap();
        assert_eq!(d.received,Some(json!({"vertex":1,"influence":0,"weight":-0.25})));
        assert_eq!(d.allowed["weight"]["minimum"],0);
        assert!(!diagnostics.iter().any(|e|e.code=="glb.weightSum"));
    }
}

const UNAVAILABLE: &str = "Khronos validator tools not found";
fn validator_unavailable()->Diagnostic {
    Diagnostic::warning("validator.notInstalled","Khronos","GLOBBERATOR_TOOLS",UNAVAILABLE,None,
        json!({"optional":true,"requiredFiles":["validate.mjs","node_modules/gltf-validator/package.json"]}))
}

/// Recognize this Rust workspace, not merely a directory named "tools".
/// The checkout (like an explicitly configured tools directory) must itself be trusted.
fn checkout(root: &Path) -> bool {
    use std::io::Read;
    if !root.join("crates/gb-cli/src/main.rs").is_file() || !root.join("crates/gb-tools/src/validate.rs").is_file() {
        return false;
    }
    let manifest = root.join("Cargo.toml");
    if !manifest.is_file() { return false; }
    let mut text = String::new();
    std::fs::File::open(manifest).and_then(|file| file.take(8192).read_to_string(&mut text)).is_ok()
        && text.lines().any(|l| l.trim() == r#"repository = "https://github.com/nsb1014/globberator""#)
        && text.lines().any(|l| l.trim() == "[workspace]")
}

fn installed(dir: &Path) -> Result<(), Diagnostic> {
    let (code,file)=if !dir.is_dir(){("validator.toolsDirectory",None)}
        else if !dir.join("validate.mjs").is_file(){("validator.scriptMissing",Some("validate.mjs"))}
        else if !dir.join("node_modules/gltf-validator/package.json").is_file(){("validator.packageMissing",Some("node_modules/gltf-validator/package.json"))}
        else{return Ok(())};
    Err(Diagnostic::warning(code,"Khronos","GLOBBERATOR_TOOLS","Khronos validator tools unavailable",
        Some(json!(dir)),json!({"directory":true,"requiredFile":file})))
}

/// Cargo outputs can live in profile/, profile/deps/, or the per-unit
/// profile/build/<crate>/<hash>/out/ layout. No filesystem search is involved.
fn cargo_profile(dir: &Path) -> Option<&Path> {
    if dir.ends_with("deps") { return dir.parent(); }
    if dir.ends_with("out") {
        let unit = dir.parent()?;
        let package = unit.parent()?;
        let build = if package.ends_with("build") { package } else {
            let hash = unit.file_name()?.to_str()?;
            if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
            package.parent()?.ends_with("build").then_some(package.parent()?)?
        };
        return build.parent();
    }
    Some(dir)
}

/// A local build may use a separate CARGO_TARGET_DIR and/or target triple.
/// Never probe the saved source path for a copy installed outside that build location.
fn locate_tools(configured: Option<&std::ffi::OsStr>, exe: Option<&Path>, out_dir: &Path, source: &Path) -> Result<PathBuf, Diagnostic> {
    if let Some(value) = configured {
        if value.is_empty() {
            return Err(Diagnostic::warning("validator.emptyTools","Khronos","GLOBBERATOR_TOOLS","Khronos tools directory is empty",Some(json!("")),json!({"type":"string","minLength":1})));
        }
        let dir = std::path::absolute(Path::new(value)).map_err(|e|Diagnostic::warning("validator.toolsPath","Khronos","GLOBBERATOR_TOOLS",format!("Cannot resolve tools path: {e}"),Some(json!(Path::new(value))),json!({"directory":true})))?;
        installed(&dir)?;
        return Ok(dir);
    }
    let dir = exe.and_then(Path::parent).ok_or_else(validator_unavailable)?;
    let profile = cargo_profile(dir).unwrap_or(dir);
    if Some(profile) == cargo_profile(out_dir) && checkout(source) {
        let tools = source.join("tools");
        if installed(&tools).is_ok() { return Ok(tools); }
    }
    // Only the checkout root, its rust/ directory, or its conventional Cargo
    // output layout. Do not search the launch directory or walk arbitrary parents.
    let target = if profile.ends_with("release") || profile.ends_with("debug") {
        profile.parent().and_then(|p| if p.ends_with("target") { Some(p) } else { p.parent().filter(|p| p.ends_with("target")) })
    } else { None };
    for root in [Some(dir.join("rust")), Some(dir.to_owned()), target.and_then(Path::parent).map(Path::to_owned)].into_iter().flatten() {
        let tools = root.join("tools");
        if checkout(&root) && installed(&tools).is_ok() { return Ok(tools); }
    }
    Err(validator_unavailable())
}

fn tools_dir() -> Result<PathBuf, Diagnostic> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("gb-tools crate under rust/crates");
    let configured = std::env::var_os("GLOBBERATOR_TOOLS");
    // MCP can switch cwd to an asset project. Only the server launcher,
    // not a project-relative path, may select the executable validator.
    if gb_core::file_access::scoped() && configured.as_deref().is_some_and(|v| !v.is_empty() && !Path::new(v).is_absolute()) {
        return Err(Diagnostic::warning("validator.relativeTools","Khronos","GLOBBERATOR_TOOLS","MCP validator tools path must be absolute",
            configured.as_ref().map(|v|json!(Path::new(v))),json!({"absolute":true,"directory":true})));
    }
    locate_tools(configured.as_deref(), std::env::current_exe().ok().as_deref(), Path::new(env!("OUT_DIR")), source)
}

/// Khronos validator on a written file (None when unavailable).
pub fn khronos(path: &Path) -> Option<Value> {
    run_khronos(&tools_dir().ok()?, path)
}

fn run_khronos(dir: &Path, path: &Path) -> Option<Value> {
    gb_core::file_access::path(path, false).ok()?;
    let out = std::process::Command::new("node").arg(dir.join("validate.mjs")).arg(path).output().ok()?;
    if !out.status.success() { return Some(json!({"validator": "Khronos validator failed", "errors": 1, "warnings": 0, "messages": [String::from_utf8_lossy(&out.stderr).to_string()]})); }
    serde_json::from_slice(&out.stdout).ok()
}

/// Validate bytes: structural always, Khronos if available.
pub fn validate_bytes(bytes: &[u8], name: &str) -> Value {
    validation_report(bytes, name, structural(bytes))
}

/// One native export prepublication report. No quality or pose scan.
/// Reuse the parsed container for the native reader's structural preflight.
pub fn validate_export_bytes(bytes: &[u8], name: &str) -> Value {
    let mut joint_motion = Value::Null;
    let issues = match Glb::parse(bytes) {
        Err(e) => vec![e.to_string()],
        Ok(glb) => {
            let mut issues = structural_glb(&glb, false).0;
            issues.extend(reference_errors(&glb.json).into_iter().map(|d|d.to_string()));
            issues.extend(socket_findings_doc(&glb.json).into_iter().map(|f| f.to_string()));
            if issues.is_empty() {
                // Every clip we actually serialized must be readable. This
                // is not a declaration that unselected recipe clips must exist.
                for clip in crate::import::list(&glb.json,"animations") {
                    if let Err(e) = glb.playback_clip(clip) { issues.push(e.to_string()); }
                }
                if issues.is_empty() {
                    // Keep previously checked native object/skin associations,
                    // including separately stored meshes and shape channels.
                    let has_joint_authority = j::arr(&glb.json["scenes"][0]["extras"]["globberator"]["jointMotionContract"],"rows").iter().any(|row|
                        row["intent"]["rotation"]["status"] != "undeclared" ||
                        row["intent"]["translation"]["source"].is_string() ||
                        row["intent"]["scale"]["source"].is_string() ||
                        row.get("linearSlide").is_some() || row.get("surfaceGlide").is_some() ||
                        row.get("nativeLoose").is_some());
                    match gb_render::GlbAsset::from_glb(glb) {
                        Ok(asset) if has_joint_authority && !asset.animation_names().is_empty() => {
                            // Actual author-declared local channel limits,
                            // using the reader already loaded for integrity.
                            joint_motion = crate::behavior::declared_joint_motion(&asset, None, None);
                        }
                        Ok(_) => {}
                        Err(e) => issues.push(format!("exported GLB cannot be read: {e:#}")),
                    }
                }
            }
            issues
        }
    };
    let mut report = validation_report(bytes, name, issues);
    if !joint_motion.is_null() { report["declaredJointMotion"] = joint_motion; }
    report
}

/// Refuse an invalid generated file before any artifact is published.
pub fn ensure_valid(report: &Value) -> anyhow::Result<()> {
    let errors = report["errors"].as_u64();
    anyhow::ensure!(errors == Some(0),
        "invalid exported GLB ({} errors): {}", errors.map_or_else(|| "unknown".into(),|n| n.to_string()), report["messages"]);
    Ok(())
}

/// Refuse what the reader would get wrong, and any reference to something the
/// file does not hold, before anything is measured.
pub(crate) fn readable(g: &Glb) -> Result<()> {
    let doc = &g.json;
    if let Some((i,x)) = list(doc, "extensionsRequired").iter().enumerate().filter_map(|(i,v)|v.as_str().map(|x|(i,x))).find(|(_,x)| !harmless(x)) {
        return Err(Diagnostic::error("glb.reviewExtension","extension",format!("/extensionsRequired/{i}"),"Required extension unsupported for native review",
            Some(json!(x)),json!({"relation":"native reader supports required extension"})).into());
    }
    let index = |v: &Value, of: &str,path:String| -> Result<usize> {
        v.as_u64().map(|i| i as usize).filter(|&i| i < list(doc, of).len()).ok_or_else(||Diagnostic::error("glb.reference",of,path,"Referenced entry outside table",Some(v.clone()),json!({"minimum":0,"exclusiveMaximum":list(doc,of).len()})).into())
    };
    let nodes = list(doc,"nodes");
    // Reader compatibility: do not render geometry native review does not
    // understand. Actual accessor shape, range and joint validity are shared
    // with ordinary native playback.
    for (ni,n) in nodes.iter().enumerate() {
        for (ci,c) in list(n,"children").iter().enumerate(){index(c,"nodes",format!("/nodes/{ni}/children/{ci}"))?;}
        if let Some(mi)=n.get("mesh"){index(mi,"meshes",format!("/nodes/{ni}/mesh"))?;}
        let name=n["name"].as_str().unwrap_or("a mesh");
        if n["extensions"].get("EXT_mesh_gpu_instancing").is_some(){
            return Err(Diagnostic::error("glb.reviewInstancing",name,format!("/nodes/{ni}/extensions/EXT_mesh_gpu_instancing"),"GPU instancing unsupported for native review",Some(json!("EXT_mesh_gpu_instancing")),json!({"mustExist":false})).into());
        }
        let mi=n["mesh"].as_u64().unwrap_or(u64::MAX) as usize;
        for (pi,p) in list(&doc["meshes"][mi],"primitives").iter().enumerate(){
            let path=format!("/meshes/{mi}/primitives/{pi}");
            if p["mode"].as_u64().unwrap_or(4)!=4 {return Err(Diagnostic::error("glb.primitiveMode",name,format!("{path}/mode"),"Native review accepts triangle primitives",p.get("mode").cloned(),json!({"const":4})).into());}
            if p["attributes"].get("JOINTS_1").is_some(){return Err(Diagnostic::error("glb.reviewInfluenceCount",name,format!("{path}/attributes/JOINTS_1"),"Native review supports at most four influences per vertex",p["attributes"].get("JOINTS_1").cloned(),json!({"mustExist":false,"maximumInfluences":4})).into());}
            if let Some(v)=p.get("indices"){index(v,"accessors",format!("{path}/indices"))?;}
            if n.get("skin").is_some() && !(p["attributes"].get("JOINTS_0").is_some()&&p["attributes"].get("WEIGHTS_0").is_some()) {
                return Err(Diagnostic::error("glb.reviewSkinWeights",name,format!("{path}/attributes"),"Skinned mesh is missing joint or weight attributes",
                    Some(json!({"joints":p["attributes"].get("JOINTS_0"),"weights":p["attributes"].get("WEIGHTS_0")})),json!({"required":["JOINTS_0","WEIGHTS_0"]})).into());
            }
        }
    }
    if !nodes.iter().any(|n| n.get("mesh").is_some()) {
        return Err(Diagnostic::error("glb.reviewNoMesh","mesh","/nodes","File has no mesh nodes",Some(json!(0)),json!({"minimum":1})).into());
    }
    worlds(doc)?;
    Ok(())
}

/// Why a clip cannot be played by native review, if it cannot.
fn unplayable(doc: &Value, clip: &Value, index: usize) -> Option<Diagnostic> {
    let id=clip["name"].as_str().unwrap_or("animation");
    let base=format!("/animations/{index}");
    let reason=|code, path:String, message, received, allowed| Diagnostic::error(code,id,path,message,received,allowed);
    let (accessors, samplers) = (list(doc, "accessors"), list(clip, "samplers"));
    if list(clip, "channels").is_empty() { return Some(reason("glb.emptyClip",format!("{base}/channels"),"it moves nothing",Some(json!([])),json!({"minItems":1}))); }
    for (ci,c) in list(clip, "channels").iter().enumerate() {
        let path=format!("{base}/channels/{ci}");
        match c["target"]["path"].as_str() {
            Some("translation" | "rotation" | "scale") => {}
            Some("weights") => {
                let node = c["target"]["node"].as_u64().unwrap_or(u64::MAX) as usize;
                let targets = doc["nodes"][node]["mesh"].as_u64().map_or(0, |m| list(&doc["meshes"][m as usize]["primitives"][0], "targets").len());
                let s = c["sampler"].as_u64().and_then(|i| samplers.get(i as usize));
                let count = |k: &str| s.and_then(|s| s[k].as_u64()).and_then(|i| accessors.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0) as usize;
                let each = if s.is_some_and(|s| s["interpolation"] == "CUBICSPLINE") { 3 } else { 1 };
                if targets == 0 || count("input") == 0 || count("input").checked_mul(targets).and_then(|v|v.checked_mul(each)) != Some(count("output")) { return Some(reason("glb.morphChannel",format!("{path}/target/path"),"it moves morph targets its mesh does not have",Some(json!({"targets":targets,"inputCount":count("input"),"outputCount":count("output"),"interpolationMultiplier":each})),json!({"targets":{"minimum":1},"inputCount":{"minimum":1},"outputCount":{"equalsProduct":["inputCount","targets","interpolationMultiplier"]}}))); }
                continue;
            }
            _ => return Some(reason("glb.animationTarget",format!("{path}/target/path"),"it animates something other than bones",c["target"].get("path").cloned(),json!({"enum":["translation","rotation","scale","weights"]}))),
        }
        let node = c["target"]["node"].as_u64().map(|n| n as usize);
        if node.is_none_or(|n| n >= list(doc, "nodes").len()) { return Some(reason("glb.animationNode",format!("{path}/target/node"),"it moves a node the file does not have",c["target"].get("node").cloned(),json!({"type":"integer","minimum":0,"exclusiveMaximum":list(doc,"nodes").len()}))); }
        if doc["nodes"][node.unwrap()].get("matrix").is_some() { return Some(reason("glb.animationMatrix",format!("/nodes/{}/matrix",node.unwrap()),"it moves a node with a fixed matrix",doc["nodes"][node.unwrap()].get("matrix").cloned(),json!({"mustExist":false}))); }
        let Some(s) = c["sampler"].as_u64().and_then(|i| samplers.get(i as usize)) else { return Some(reason("glb.animationSampler",format!("{path}/sampler"),"a track has no keys",c.get("sampler").cloned(),json!({"type":"integer","minimum":0,"exclusiveMaximum":samplers.len()}))) };
        let count = |k: &str| s[k].as_u64().and_then(|i| accessors.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0);
        let each = if s["interpolation"] == "CUBICSPLINE" { 3 } else { 1 };
        if count("input") == 0 || count("input").checked_mul(each) != Some(count("output")) { return Some(reason("glb.animationKeyCount",format!("{path}/sampler"),"a track's keys and values do not match",Some(json!({"inputCount":count("input"),"outputCount":count("output"),"interpolationMultiplier":each})),json!({"inputCount":{"minimum":1},"outputCount":{"equalsProduct":["inputCount","interpolationMultiplier"]}}))); }
    }
    None
}


/// Promised native socket identities and parent relations, not an art measure.
pub fn socket_findings(glb: &gb_render::GlbAsset) -> Vec<Value> { socket_findings_doc(&glb.glb.json) }

fn socket_findings_doc(json: &Value) -> Vec<Value> {
    let nodes = j::arr(json, "nodes");
    let scene = json["scene"].as_u64().unwrap_or(0) as usize;
    let metadata = &json["scenes"][scene]["extras"]["globberator"];
    let mut findings = Vec::new();
    for socket in j::arr(metadata, "sockets") {
        let (Some(name), Some(host)) = (j::s(socket, "name"), j::s(socket, "bone")) else { continue };
        let mut matching = nodes.iter().enumerate().filter(|(_,n)|n["name"] == name);
        let node = matching.next().map(|(i,_)|i);
        let problem = if node.is_none() {
            Some("export.missingSocket")
        } else if matching.next().is_some() {
            Some("export.ambiguousSocket")
        } else if !nodes.iter().any(|p|p["name"] == host &&
            j::arr(p,"children").iter().any(|c| c.as_u64().map(|i|i as usize) == node)) {
            Some("export.socketHost")
        } else {
            None
        };
        if let Some(code) = problem {
            findings.push(json!({"code":code,"bone":name,"expectedParent":host,"class":"structural","blocking":true}));
        }
    }
    findings
}


fn required_clips(glb: &Glb, expected: &[String]) -> (Vec<String>, Vec<Value>, Vec<String>) {
    let mut missing = vec![];
    let mut unplayable = vec![];
    let mut readable = vec![];
    let animations = crate::import::list(&glb.json,"animations");
    for name in expected {
        let mut candidates = animations.iter().enumerate().filter(|(_,a)| a["name"].as_str()==Some(name.as_str()));
        let Some((index,clip)) = candidates.next() else { missing.push(name.clone()); continue; };
        let count=1+candidates.count();
        let reason = if count>1 {
            Some(Diagnostic::error("glb.ambiguousClip",name,"/animations","more than one animation has this name",Some(json!({"name":name,"count":count})),json!({"count":{"const":1}})))
        } else { self::unplayable(&glb.json,clip,index) };
        if let Some(d) = reason {
            unplayable.push(json!({"clip":name,"why":d.message,"diagnostic":d}));
        } else if let Err(e)=glb.playback_clip(clip) {
            let mut report=json!({"clip":name,"why":e.to_string()});
            if let Some(d)=e.downcast_ref::<Diagnostic>() { report["diagnostic"]=json!(d); }
            unplayable.push(report);
        } else { readable.push(name.clone()); }
    }
    (missing, unplayable, readable)
}

/// Opt-in validation of a file without rebuilding, changing, or posing it.
/// The file-format report is separate from native reader compatibility and
/// explicitly requested playback names; artistic quality is not a verdict.
pub fn validate_file(path: &Path, expected: &[String]) -> anyhow::Result<Value> {
    use anyhow::Context;
    let bytes = gb_core::asset_io::read(path,gb_core::asset_io::GLB_BYTES)
        .with_context(||path.display().to_string())?;
    let file = path.file_name().and_then(|x|x.to_str()).unwrap_or("file.glb").to_owned();
    let name = crate::portable_name::names(&[file],"",210).remove(0);
    let scope = "Embedded GLB data and stored references; Khronos when available. Reader compatibility concerns geometry and chosen clip data, not a rendered frame, external resources, or motion quality.";
    let glb = match Glb::parse(&bytes) {
        Ok(glb) => glb,
        Err(e) => {
            // The Rust container reader already has the precise error.
            // Calling Node/Khronos on non-GLB bytes only adds a crash trace.
            let validation = json!({"validator":"structural only (Khronos not run: invalid GLB container)",
                "errors":1,"warnings":0,"infos":0,"messages":[e.to_string()],"diagnostics":e.downcast_ref::<Diagnostic>().into_iter().collect::<Vec<_>>()});
            return Ok(json!({"glb":path.display().to_string(),"valid":false,"validation":validation,
                "readCompatibility":{"status":"not assessed","reason":"invalid GLB container"},
                "expectedClips":expected,"requiredClipsReadable":expected.is_empty(),
                "missingRequiredClips":[],"unplayableRequiredClips":[],
                "readableRequiredClips":[],"unmeasuredRequiredClips":expected,
                "unmeasuredAccessors":[],"coverage":"GLB container only; native reader and Khronos not run because the container is invalid."}));
        }
    };
    let (mut issues, mut unmeasured, mut diagnostics) = structural_glb(&glb,true);
    let refs=reference_errors(&glb.json);
    issues.extend(refs.iter().map(ToString::to_string));
    diagnostics.extend(refs);
    issues.extend(socket_findings_doc(&glb.json).into_iter().map(|f| f.to_string()));
    // The canonical native geometry preflight checks referenced attribute
    // widths/counts, skin joint indices and other conventional associations.
    // It accepts non-triangle primitive modes and additional influence sets.
    let compressed = crate::import::list(&glb.json,"extensionsRequired").iter().any(|e|
        matches!(e.as_str(),Some("KHR_draco_mesh_compression"|"EXT_meshopt_compression")));
    if issues.is_empty() {
        if !unmeasured.is_empty() || compressed {
            unmeasured.push("native geometry association checks omitted because some data is outside embedded conventional reader coverage".into());
        } else if let Err(e)=glb.playback_geometry() { issues.push(e.to_string()); if let Some(d)=e.downcast_ref::<Diagnostic>(){diagnostics.push(d.clone());} }
    }
    let mut validation = validation_report(&bytes,&name,issues);
    validation["diagnostics"]=json!(diagnostics);
    let (missing, unplayable, readable) = required_clips(&glb,expected);
    let (compatibility, measured, unmeasured_clips) = if validation["errors"] != 0 {
        (json!({"status":"not assessed","reason":"file validation reported errors"}),vec![],readable)
    } else {
        // Only test selected named motion. Native object gathering may inspect
        // shape channels: unrelated/unsupported clips must not block the rest.
        let compatibility = reader_preflight(glb,&readable);
        if compatibility["status"] == "supported" {
            (compatibility,readable,vec![])
        } else { (compatibility,vec![],readable) }
    };
    let valid = validation["errors"].as_u64() == Some(0);
    let required_readable = missing.is_empty() && unplayable.is_empty() && unmeasured_clips.is_empty();
    Ok(json!({"glb":path.display().to_string(),"valid":valid,"validation":validation,
        "readCompatibility":compatibility,"expectedClips":expected,"requiredClipsReadable":required_readable,"missingRequiredClips":missing,
        "unplayableRequiredClips":unplayable,"readableRequiredClips":measured,
        "unmeasuredRequiredClips":unmeasured_clips,
        "unmeasuredAccessors":unmeasured,"coverage":scope}))
}

fn reader_preflight(mut glb: Glb, requested: &[String]) -> Value {
    // Existing review support restrictions are deliberately not file errors.
    let rejected = |e:anyhow::Error| json!({"status":"unsupported","reason":format!("{e:#}"),"diagnostic":e.downcast_ref::<Diagnostic>()});
    if let Err(e) = readable(&glb) { return rejected(e); }
    // Foreign geometry review accepts conventional triangles, with the
    // explicitly supported material extension. Native LODs use native rules.
    let doc=&glb.json;
    let native = doc["asset"]["generator"]=="globberator" ||
        crate::import::list(doc,"scenes").iter().any(|s|s["extras"]["globberator"].is_object()) ||
        crate::import::list(doc,"nodes").iter().any(|n|n["extras"]["globberator"]["lod"].is_u64());
    if !native {
        if let Some((i,extension)) = crate::import::list(doc,"extensionsRequired").iter().enumerate().find(|(_,v)|**v!="KHR_materials_pbrSpecularGlossiness") {
            return rejected(Diagnostic::error("glb.reviewExtension","extension",format!("/extensionsRequired/{i}"),"Required extension unsupported for native review",Some(extension.clone()),json!({"enum":["KHR_materials_pbrSpecularGlossiness"]})).into());
        }
    }
    if let Some(a)=glb.json["animations"].as_array_mut() {
        a.retain(|c|c["name"].as_str().is_some_and(|n|requested.iter().any(|r|r==n)));
    }
    match gb_render::GlbAsset::from_glb(glb) {
        Ok(asset) => json!({"status":"supported","limitations":asset.render_limitations_for(&requested.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_default()}),
        Err(e) => rejected(e)
    }
}

fn validation_report(bytes: &[u8], name: &str, issues: Vec<String>) -> Value {
    // No scratch export is needed when only structural validation runs.
    let tools = tools_dir();
    let kh = tools.as_ref().ok().and_then(|tools| {
        let scratch = gb_core::file_access::ScratchDir::new(&gb_core::file_access::temp_dir()).ok()?;
        let tmp = scratch.path().join(name);
        gb_core::file_access::create_new(&tmp).ok().and_then(|mut f| {
            use std::io::Write;
            f.write_all(bytes).ok()
        })?;
        run_khronos(tools, &tmp)
    });
    match kh {
        Some(mut v) => {
            if !issues.is_empty() {
                v["errors"] = json!(v["errors"].as_u64().unwrap_or(0) + issues.len() as u64);
                let msgs = v["messages"].as_array_mut().unwrap();
                for i in issues { msgs.push(json!(format!("error STRUCTURE: {i}"))); }
            }
            v
        }
        None => {
            let reason=tools.err().unwrap_or_else(|| Diagnostic::warning("validator.runUnavailable","Khronos","GLOBBERATOR_TOOLS","Could not run optional Khronos validation",None,json!({"optional":true})));
            json!({"validator":format!("structural only (Khronos validator unavailable: {})",reason.message), "validatorDiagnostic":reason,"errors":issues.len(),"warnings":0,"infos":0,"messages":issues})
        },
    }
}

#[cfg(test)]
mod contract_validation_tests {
    use super::*;
    use gb_gltf::{Animation, Channel, Document, Joint, Material, MeshData, Track};

    #[test]
    fn required_clip_reader_keeps_an_unrequested_unsupported_animation_isolated() {
        let animation = |name: &str| Animation {
            name:name.into(),weights:None,extras:None,
            tracks:vec![Track { joint:0,times:vec![0.,0.25],
                channel:Channel::Translation(vec![[0.,0.,0.],[0.,0.,0.]]) }],
        };
        let doc=Document {
            scene_name:"isolated clips".into(),
            joints:vec![Joint{name:"root".into(),parent:None,rest:[0.;3]}],
            meshes:vec![MeshData{name:"test".into(),positions:vec![-0.05,0.,0.,0.,0.05,0.05,0.05,0.,0.],
                normals:[0.,1.,0.].repeat(3),joints:vec![0;12],weights:[1.,0.,0.,0.].repeat(3),
                indices:vec![0,1,2],..Default::default()}],
            animations:vec![animation("walk"),animation("other")],
            material:Material::Clay{name:"test".into(),roughness:0.5},scene_extras:None,
        };
        let mut glb=Glb::parse(&doc.to_glb().unwrap()).unwrap();
        let names=vec!["walk".to_string(),"other".to_string()];
        assert_eq!(required_clips(&glb,&names),(vec![],vec![],names.clone()));
        glb.json["animations"][1]["channels"][0]["target"]["path"]=json!("pointer");
        let (missing, unplayable, readable)=required_clips(&glb,&names);
        assert!(missing.is_empty());
        assert_eq!(unplayable.len(),1);
        assert_eq!(unplayable[0]["clip"],"other");
        assert_eq!(readable,vec!["walk".to_string()]);
        let (missing, unplayable, selected)=required_clips(&glb,&["walk".into()]);
        assert!(missing.is_empty()&&unplayable.is_empty());
        assert_eq!(reader_preflight(glb,&selected)["status"],"supported");
    }

    #[test]
    fn promised_socket_names_and_parents_are_structural_facts() {
        let mut doc=json!({"scenes":[{"extras":{"globberator":{"sockets":[{"name":"socket_grip","bone":"body"}]}}}],
            "nodes":[{"name":"body","children":[1]},{"name":"socket_grip"}]});
        assert!(socket_findings_doc(&doc).is_empty());
        doc["nodes"][0]["children"]=json!([]);
        assert_eq!(socket_findings_doc(&doc)[0]["code"],"export.socketHost");
        doc["nodes"][1]["name"]=json!("renamed");
        assert_eq!(socket_findings_doc(&doc)[0]["code"],"export.missingSocket");
        doc["nodes"][1]["name"]=json!("socket_grip");
        doc["nodes"].as_array_mut().unwrap().push(json!({"name":"socket_grip"}));
        assert_eq!(socket_findings_doc(&doc)[0]["code"],"export.ambiguousSocket");
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str,&'static str)] {
    match command {
        "validate" => &[
            ("valid", "No file-format errors found in the stated validation coverage."),
            ("validation", "Validator scope, counts and diagnostic messages, independent of artistic quality."),
            ("readCompatibility", "Native reader support or the reason it could not be assessed."),
            ("requiredClipsReadable", "Whether every explicitly requested clip was found and readable."),
            ("missingRequiredClips", "Explicit names absent from the file."),
            ("unplayableRequiredClips", "Explicit names found but not readable, with a reason."),
            ("readableRequiredClips", "Explicit names whose playback data the reader could inspect."),
            ("unmeasuredRequiredClips", "Explicit names not assessed due to validity or reader limits."),
            ("unmeasuredAccessors", "Accessor or geometry data outside the inspected coverage."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
