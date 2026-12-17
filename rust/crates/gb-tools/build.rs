//! Source identity for review evidence and preview tokens. No Git dependency.
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read engine source") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.is_file() {
            files.push(path);
        }
    }
}

fn main() {
    let base = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut files = vec![base.join("Cargo.lock"), base.join("Cargo.toml")];
    for dir in fs::read_dir(base.join("crates")).unwrap() {
        let root = dir.unwrap().path();
        if !root.join("Cargo.toml").is_file() {
            continue;
        }
        for name in ["Cargo.toml", "build.rs"] {
            let f = root.join(name);
            if f.is_file() {
                files.push(f);
            }
        }
        for name in ["src", "templates"] {
            let dir = root.join(name);
            if dir.is_dir() {
                println!("cargo:rerun-if-changed={}", dir.display());
                collect(&dir, &mut files);
            }
        }
    }
    files.sort();
    let mut hash = Sha256::new();
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = path
            .strip_prefix(&base)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = fs::read(path).unwrap();
        for part in [name.as_bytes(), bytes.as_slice()] {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part);
        }
    }
    println!("cargo:rustc-env=GB_ENGINE_DIGEST={:x}", hash.finalize());
}
