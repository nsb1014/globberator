//! Exercise actual conversion, texture resolution and the installed GLB tools.
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}, process::{Command, Output}};
#[path = "../../gb-fbx/tests/common/texture_fixture.rs"]
mod fixture;

struct Project(PathBuf);
impl Drop for Project { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
impl Project {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("gb-fbx-convert-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_globberator")).args(args).current_dir(&self.0)
            .env_remove("GLOBBERATOR_PROJECT").env_remove("GLOBBERATOR_READ_ROOTS").output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn convert(&self, out: &str, textures: Option<&str>) -> Value {
        let mut args = vec!["glb", "convert", "source.fbx", "--out", out];
        if let Some(dir) = textures { args.extend(["--textures", dir]); }
        self.ok(&args)
    }
    fn write(&self, file: &str, bytes: impl AsRef<[u8]>) {
        let p = self.0.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn input(&self, filename: &Path, relative: &str) -> Vec<u8> {
        let src = fixture::fbx(&filename.to_string_lossy().replace('\\', "/"), relative).into_bytes();
        self.write("source.fbx", &src);
        src
    }
    fn report(&self, result: &Value) -> Value {
        let p = self.0.join(result["report"].as_str().unwrap());
        serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
    }
    fn missing(&self, result: &Value, reason: &str, basename: &str) {
        let full = self.report(result);
        for r in [result, &full] {
            assert_eq!(r["summary"]["missingTextures"], 1, "{r}");
            let m = r["missingTextures"].as_array().unwrap();
            assert_eq!(m.len(), 1, "{r}");
            assert_eq!(m[0]["texture"], "DiffuseTex", "{r}");
            assert_eq!(m[0]["reason"], reason, "{r}");
            assert!(m[0]["basename"].as_str().unwrap().eq_ignore_ascii_case(basename), "{r}");
        }
        let g = Export::read(&self.0.join(result["glb"].as_str().unwrap()));
        assert!(g.doc["images"].is_null(), "unresolved texture embedded");
        assert!(!g.material()["pbrMetallicRoughness"].as_object().unwrap().contains_key("baseColorTexture"));
    }
    fn no_outputs(&self, stem: &str) {
        for leaf in [format!("{stem}.glb"), format!("{stem}.report.json")] {
            assert!(!self.0.join(leaf).exists(), "partial output {stem}");
        }
    }
}

// Independently extract the delivered image and binary accessor data. A
// material's texture index must actually lead to the expected embedded bytes,
// not merely appear in the converter's report.
struct Export { doc: Value, bin: Vec<u8> }
impl Export {
    fn read(path: &Path) -> Self {
        let b = fs::read(path).unwrap();
        let u32_at = |i| u32::from_le_bytes(b[i..i+4].try_into().unwrap()) as usize;
        assert_eq!(&b[..4], b"glTF");
        assert_eq!(u32_at(4), 2);
        assert_eq!(u32_at(8), b.len());
        assert_eq!(&b[16..20], b"JSON");
        let end = 20 + u32_at(12);
        assert_eq!(&b[end+4..end+8], b"BIN\0");
        assert_eq!(end + 8 + u32_at(end), b.len());
        Self { doc: serde_json::from_slice(&b[20..end]).unwrap(), bin: b[end+8..].to_vec() }
    }
    fn material(&self) -> &Value {
        self.doc["materials"].as_array().unwrap().iter().find(|m| m["name"] == "HeroMat").unwrap()
    }
    fn view(&self, index: &Value) -> &[u8] {
        let v = &self.doc["bufferViews"][index.as_u64().unwrap() as usize];
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        &self.bin[start..start + v["byteLength"].as_u64().unwrap() as usize]
    }
    fn image(&self) -> (&str, &[u8]) {
        let t = self.material()["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
        let index = self.doc["textures"][t]["source"].as_u64().unwrap() as usize;
        let img = &self.doc["images"][index];
        assert!(img.get("uri").is_none());
        (img["mimeType"].as_str().unwrap(), self.view(&img["bufferView"]))
    }
    fn same_geometry_and_motion(&self, other: &Self) {
        for k in ["meshes", "nodes", "skins", "animations", "scenes"] {
            assert_eq!(self.doc[k], other.doc[k], "{k}");
        }
        let attrs = &self.doc["meshes"][0]["primitives"][0]["attributes"];
        assert!(attrs["TEXCOORD_0"].is_u64() && attrs["POSITION"].is_u64());
        assert_eq!(self.doc["animations"][0]["name"], "Wave");
        let a = self.doc["accessors"].as_array().unwrap();
        let b = other.doc["accessors"].as_array().unwrap();
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert_eq!(self.view(&x["bufferView"]), other.view(&y["bufferView"]));
            let (mut x, mut y) = (x.clone(), y.clone());
            x.as_object_mut().unwrap().remove("bufferView");
            y.as_object_mut().unwrap().remove("bufferView");
            assert_eq!(x, y);
        }
    }
}
fn slash(v: &Value) -> String { v.as_str().unwrap().replace('\\', "/") }

#[test]
fn unique_basename_only_missing_ambiguity_and_actual_glb_review() {
    let p = Project::new("basename");
    let decoy = fixture::other_png();
    let expected = fixture::png();
    let src = p.input(&p.0.join("artist/paint.PNG"), "nested/paint.PNG");
    p.write("artist/paint.PNG", &decoy);
    p.write("textures/nested/paint.PNG", &expected);
    fs::create_dir(p.0.join("empty")).unwrap();

    // Even an existing absolute path in the FBX is never authorization.
    let without = p.convert("without.glb", None);
    p.missing(&without, "notRequested", "paint.PNG");
    let outside = p.convert("outside.glb", Some("empty"));
    p.missing(&outside, "notFound", "paint.PNG");

    let unique = p.convert("unique.glb", Some("textures"));
    let full = p.report(&unique);
    assert_eq!(unique["summary"]["resolvedExternalTextures"], 1);
    assert!(unique["summary"].get("missingTextures").is_none());
    assert_eq!(full["summary"]["missingTextures"], 0);
    assert_eq!(unique["missingTextures"], json!([]));
    let counts: serde_json::Map<String, Value> = full["summary"].as_object().unwrap().iter()
        .filter(|(_, v)| v.as_u64().is_some_and(|n| n != 0))
        .map(|(k,v)| (k.clone(),v.clone())).collect();
    assert_eq!(unique["summary"], Value::Object(counts));
    assert_eq!(full["resolvedTextures"].as_array().unwrap().len(), 1);
    let t = &full["resolvedTextures"][0];
    assert_eq!(t["texture"], "DiffuseTex");
    assert_eq!(t["material"], "HeroMat");
    assert_eq!(t["slot"], "baseColor");
    assert_eq!(slash(&t["path"]), "nested/paint.PNG");
    assert_eq!(t["sourceFormat"], "png");
    assert_eq!(t["width"], 2);
    assert_eq!(t["height"], 2);
    assert_eq!(unique["clips"].as_array().unwrap().len(), 1);
    assert_eq!(unique["clips"][0]["name"], "Wave");
    assert_eq!(unique["clips"][0]["durationSeconds"], 1.0);
    assert_eq!(full["clips"][0]["sampleRateHz"], 30.0);
    assert_eq!(full["clips"][0]["frames"], 31);
    assert!(full["vertexErrorSampling"].is_string());
    assert!(full["clips"][0].get("vertexErrorSampling").is_none());
    assert!(unique.get("nodeMetadata").is_none() && unique["clips"][0].get("maxVertexErrorM").is_none());
    assert!(full["nodeMetadata"].is_array());
    assert!(unique["unsupported"].as_array().unwrap().iter().any(|r| r["kind"] == "light" && r["count"] == 1));
    assert!(full["unsupported"].as_array().unwrap().iter().any(|r| r["kind"] == "light" && r["name"] == "SunLight"));

    let a = Export::read(&p.0.join("without.glb"));
    let b = Export::read(&p.0.join("unique.glb"));
    assert_eq!(b.image(), ("image/png", expected.as_slice()));
    a.same_geometry_and_motion(&b);

    let info = p.ok(&["glb", "inspect", "unique.glb"]);
    assert_eq!(info["selfContained"], true);
    assert_eq!(info["geometryValid"], true);
    assert_eq!(info["summary"]["images"], 1);
    assert!(info["materials"].as_array().unwrap().iter().any(|m| m["name"] == "HeroMat" && m["hasBaseColorTexture"] == true));
    assert_eq!(info["clips"][0]["name"], "Wave");
    assert!(info["clips"][0]["unsupported"].is_null());

    // In #289 checks are explicitly opt-in. Inspect the actual saved check.
    let list = p.ok(&["check", "--glb", "unique.glb"]);
    assert!(list["checks"]["clips"].is_string() && list.get("report").is_none());
    let checked = p.ok(&["check", "--glb", "unique.glb", "--only", "clips,ground", "--clips", "Wave", "--out", "checks"]);
    let full_check = p.report(&checked);
    assert_eq!(full_check["requestedChecks"], json!(["clips", "ground"]));
    assert_eq!(full_check["validation"]["errors"], 0, "{full_check}");
    assert_eq!(full_check["clips"], json!(["Wave"]));
    assert_eq!(full_check["unplayedClips"], json!([]));
    assert!(full_check["gates"].as_array().unwrap().iter().any(|g| g["gate"] == "valid GLB" && g["pass"] == true));

    // A second same basename in a different folder is ambiguous, even if the
    // relative path exactly matches one file or the case differs.
    p.write("textures/a/paint.png", &decoy);
    let ambiguous = p.convert("ambiguous.glb", Some("textures"));
    p.missing(&ambiguous, "ambiguous", "paint.PNG");
    let full = p.report(&ambiguous);
    for r in [&ambiguous, &full] {
        let paths: Vec<_> = r["missingTextures"][0]["candidates"].as_array().unwrap().iter().map(slash).collect();
        assert_eq!(paths, ["a/paint.png", "nested/paint.PNG"]);
    }
    assert_eq!(fs::read(p.0.join("source.fbx")).unwrap(), src);
    assert_eq!(fs::read(p.0.join("artist/paint.PNG")).unwrap(), decoy);
    assert_eq!(fs::read(p.0.join("textures/nested/paint.PNG")).unwrap(), expected);
}

#[test]
fn jpeg_bytes_and_tga_png_go_through_the_real_command() {
    let p = Project::new("formats");
    for (name, source, mime) in [
        ("picture.jpg", fixture::jpeg(), "image/jpeg"),
        ("picture.tga", fixture::tga(), "image/png"),
    ] {
        p.input(&p.0.join("artist").join(name), name);
        p.write(&format!("textures/{name}"), &source);
        let out = format!("{name}.glb");
        let r = p.convert(&out, Some("textures"));
        assert!(r["summary"].get("missingTextures").is_none());
        assert_eq!(r["summary"]["resolvedExternalTextures"], 1);
        let full = p.report(&r);
        assert_eq!(full["summary"]["missingTextures"], 0);
        assert_eq!(full["resolvedTextures"][0]["sourceFormat"], if name.ends_with("tga") { "tga" } else { "jpeg" });
        let g = Export::read(&p.0.join(out));
        let (got_mime, bytes) = g.image();
        assert_eq!(got_mime, mime);
        if mime == "image/jpeg" { assert_eq!(bytes, source.as_slice()); }
        else {
            // The separate reader regression decodes and checks all RGBA pixels.
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(&bytes[16..24], &[0,0,0,2,0,0,0,2]);
        }
    }
}

#[cfg(unix)]
#[test]
fn texture_symlinks_and_linked_directories_never_escape() {
    use std::os::unix::fs::symlink;
    let p = Project::new("links");
    let outside = fixture::other_png();
    let inside = fixture::png();
    p.input(&p.0.join("artist/paint.png"), "paint.png");
    p.write("artist/paint.png", &outside);
    fs::create_dir(p.0.join("textures")).unwrap();
    symlink(p.0.join("artist/paint.png"), p.0.join("textures/paint.png")).unwrap();
    symlink(p.0.join("artist"), p.0.join("textures/linked")).unwrap();
    let refused = p.convert("links.glb", Some("textures"));
    p.missing(&refused, "notFound", "paint.png");
    p.write("textures/safe/paint.PNG", &inside);
    let unique = p.convert("safe.glb", Some("textures"));
    assert_eq!(unique["summary"]["resolvedExternalTextures"], 1);
    let g = Export::read(&p.0.join("safe.glb"));
    assert_eq!(g.image(), ("image/png", inside.as_slice()));
    assert_eq!(fs::read(p.0.join("artist/paint.png")).unwrap(), outside);
}

#[test]
fn rejects_existing_destinations_invalid_input_and_malformed_selected_texture() {
    let p = Project::new("fresh");
    let src = p.input(Path::new("artist/paint.png"), "paint.png");
    p.write("existing.glb", b"existing GLB");
    assert!(!p.run(&["glb", "convert", "source.fbx", "--out", "existing.glb"]).status.success());
    assert_eq!(fs::read(p.0.join("existing.glb")).unwrap(), b"existing GLB");
    assert!(!p.0.join("existing.report.json").exists());
    p.write("sidecar.report.json", b"existing report");
    assert!(!p.run(&["glb", "convert", "source.fbx", "--out", "sidecar.glb"]).status.success());
    assert_eq!(fs::read(p.0.join("sidecar.report.json")).unwrap(), b"existing report");
    assert!(!p.0.join("sidecar.glb").exists());

    p.write("bad.fbx", b"not an FBX");
    assert!(!p.run(&["glb", "convert", "bad.fbx", "--out", "bad.glb"]).status.success());
    p.no_outputs("bad");
    p.write("textures/paint.png", b"\x89PNG\r\n\x1a\n");
    assert!(!p.run(&["glb", "convert", "source.fbx", "--out", "badimage.glb", "--textures", "textures"]).status.success());
    p.no_outputs("badimage");
    assert_eq!(fs::read(p.0.join("source.fbx")).unwrap(), src);
}


#[test]
fn compact_report_omits_zero_counts_rounds_time_and_names_unused_texture_slot() {
    let p = Project::new("compact");
    // The picture exists but is connected only to a source specular slot
    // that this converter does not export. One native interval is 1/30 s.
    let source = fixture::fbx("paint.png", "paint.png")
        .replace(r#"C: "OP",312,300, "DiffuseColor""#, r#"C: "OP",312,300, "SpecularColor""#)
        .replace("46186158000", "1539538600");
    p.write("source.fbx", source);
    p.write("textures/paint.png", fixture::png());
    let compact = p.convert("compact.glb", Some("textures"));
    let full = p.report(&compact);
    for name in ["missingTextures", "resolvedExternalTextures", "embeddedTextures"] {
        assert!(compact["summary"].get(name).is_none(), "{compact}");
        assert_eq!(full["summary"][name], 0, "{full}");
    }
    assert_eq!(compact["missingTextures"], json!([]));
    assert_eq!(full["missingTextures"], json!([]));
    assert_eq!(compact["clips"][0]["name"], "Wave");
    assert_eq!(compact["clips"][0]["durationSeconds"], 0.033);
    let actual = full["clips"][0]["durationSeconds"].as_f64().unwrap();
    assert!((actual - 1.0/30.0).abs() < 1e-7 && actual != 0.033, "{actual}");
    assert!(full["unsupported"].as_array().unwrap().iter().any(|r| {
        r["kind"] == "materialTextureSlot" && r["material"] == "HeroMat"
            && r["slot"] == "specularColor" && r["texture"] == "DiffuseTex"
    }), "{full}");
    let slots = compact["unsupported"].as_array().unwrap().iter().find(|r| r["kind"] == "materialTextureSlot").unwrap();
    assert!(slots["slots"].as_array().unwrap().iter().any(|r| r["material"] == "HeroMat" && r["slot"] == "specularColor"), "{compact}");
    assert!(Export::read(&p.0.join("compact.glb")).doc["images"].is_null());
}
