//! Phase 3 exit tests from docs/construction-roadmap.md: strict nested
//! fields, authored joint trees, topology edits, constraints and reach, local
//! frames for tips and children, and the phase 3 row of the swimmer
//! integration slice. Everything runs through the command handler shared by
//! the CLI and MCP.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

/// The code and pointer of a failing command, and proof it wrote nothing.
fn refused(args: &[&str], out: &Path) -> (String, String) {
    let err = cli(args).expect_err(&format!("{args:?} should fail"));
    assert!(!out.exists(), "{args:?} wrote {}", out.display());
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("no diagnostic: {err:#}"));
    (d.code.to_string(), d.path.clone())
}

/// Phase 2 deferral: unknown fields nested in limbs, mounts, tips and parts
/// fail in version 2 at their full pointer; version 1 still loads them.
#[test]
fn version_2_rejects_unknown_nested_fields_at_their_pointer() {
    let tmp = scratch("v3-nested");
    let base = || {
        let mut r = gb_tools::ops::new_recipe("Nested", "quadruped").unwrap();
        r["version"] = json!(2);
        r
    };
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>, &str)> = vec![
        ("limb", Box::new(|r: &mut Value| { r["limbs"][0]["lenght"] = json!(1); }), "/limbs/0/lenght"),
        ("limb mount", Box::new(|r: &mut Value| { r["limbs"][1]["mount"]["thetta"] = json!(10); }), "/limbs/1/mount/thetta"),
        ("tip", Box::new(|r: &mut Value| { r["limbs"][0]["tip"]["sizee"] = json!(1); }), "/limbs/0/tip/sizee"),
        ("part", Box::new(|r: &mut Value| { r["parts"][0]["colour"] = json!("red"); }), "/parts/0/colour"),
        ("part mount", Box::new(|r: &mut Value| { r["parts"][0]["mount"]["depht"] = json!(1); }), "/parts/0/mount/depht"),
        ("blob params", Box::new(|r: &mut Value| { r["parts"][1]["params"]["radius"] = json!(0.1); }), "/parts/1/params/radius"),
        ("native params", Box::new(|r: &mut Value| {
            r["limbs"][0] = json!({"uid": "fore", "generator": "leg_digitigrade", "role": "foreleg",
                "mount": {"bind": ["r0", "r1", 0.8], "theta": -27, "depth": 0.8}, "params": {"lenght": 1}});
        }), "/limbs/0/params/lenght"),
    ];
    for (name, edit, path) in cases {
        let mut r = base();
        edit(&mut r);
        let p = save(&tmp, &format!("{}.json", name.replace(' ', "_")), &r);
        let out = tmp.join(format!("{}_out", name.replace(' ', "_")));
        let before = digest(&p);
        let (code, at) = refused(&["build", p.to_str().unwrap(), "--out", out.to_str().unwrap()], &out.join("creature.glb"));
        assert_eq!((code.as_str(), at.as_str()), ("recipe.unknownField", path), "{name}");
        assert_eq!(digest(&p), before);
        // Version 1 keeps reading it.
        let mut v1 = r.clone();
        v1["version"] = json!(1);
        if name != "native params" {
            let p1 = save(&tmp, &format!("{}_v1.json", name.replace(' ', "_")), &v1);
            cli(&["rig", "resolve", p1.to_str().unwrap()]).unwrap_or_else(|e| panic!("{name} v1: {e:#}"));
        }
    }
}

/// Every template, showcase and `describe --examples` recipe migrates to
/// version 2 and validates under the strict nested rules.
#[test]
fn templates_showcases_and_examples_validate_strictly() {
    let tmp = scratch("v3-strict-corpus");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources: Vec<PathBuf> = ["blank", "quadruped"].iter()
        .map(|t| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("templates/{t}.json"))).collect();
    sources.extend(["beagle", "moth", "ray"].iter().map(|n| root.join(format!("examples/{n}/recipe.json"))));
    let examples = cli(&["describe", "--examples"]).unwrap();
    for ex in examples["examples"].as_array().unwrap() {
        let mut r = gb_tools::ops::new_recipe("Example", "blank").unwrap();
        let ops = save(&tmp, "ops.json", &ex["ops"]);
        let base = save(&tmp, "base.json", &r);
        let next = tmp.join(format!("{}.json", ex["id"].as_str().unwrap()));
        cli(&["apply", base.to_str().unwrap(), ops.to_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
        r = read_json(&next);
        sources.push(save(&tmp, &format!("{}.json", ex["id"].as_str().unwrap()), &r));
    }
    for src in sources {
        let out = tmp.join(format!("{}.v2.json", src.parent().unwrap().file_name().unwrap().to_str().unwrap().to_owned() + src.file_stem().unwrap().to_str().unwrap()));
        cli(&["migrate", src.to_str().unwrap(), "--to", "2", "--out", out.to_str().unwrap()]).unwrap_or_else(|e| panic!("{}: {e:#}", src.display()));
        cli(&["rig", "resolve", out.to_str().unwrap()]).unwrap_or_else(|e| panic!("{}: {e:#}", out.display()));
    }
}
