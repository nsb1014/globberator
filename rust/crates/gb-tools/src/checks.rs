//! Which checks to run, and what each one found the last time it saw the same
//! thing. A check gives the same answer for the same input, so its result is
//! stored under a digest of everything it reads and is not worked out twice,
//! whichever version, folder or command asks.
use anyhow::{ensure, Result};
use gb_core::Recipe;
use gb_motion::Clip;
use gb_rig::Asset;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The engine's own code: another build of it may answer differently.
const ENGINE: &str = env!("GB_ENGINE_DIGEST");

/// Stored results beyond this many are dropped, oldest first.
const KEPT: usize = 4000;

pub struct Check { pub name: &'static str, pub asks: &'static str, pub again: &'static str, pub always: bool }

/// Every check that can be chosen. The rest are read off the build and are free.
pub const CHECKS: [Check; 7] = [
    Check { name: "clips", asks: "Are expected clips there, do loop endpoints match and do joints stay in their limits? Play across the seam to review motion.", again: "anything in the file changes", always: true },
    Check { name: "ground", asks: "Do planted feet stay put, and does skin stay above the floor?", again: "anything in the file changes", always: true },
    Check { name: "pieces", asks: "Is anything missing, loose or torn off, at every detail level?", again: "anything in the file changes", always: true },
    Check { name: "overlap", asks: "Do body parts pass through each other or the floor in a clip?", again: "the shape or that clip changes", always: true },
    Check { name: "stretch", asks: "Does skin stretch, pinch or fold in a clip?", again: "the shape or that clip changes", always: true },
    Check { name: "bend", asks: "Does each joint bend well alone, through its whole range?", again: "the shape or rig changes", always: false },
    Check { name: "rebuild", asks: "Does the recipe build the same file twice? For work on the engine itself", again: "always", always: false },
];

fn digest(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    // Lengths, so that no two lists of parts run together the same way.
    for p in parts { h.update((p.len() as u64).to_le_bytes()); h.update(p); }
    format!("{:x}", h.finalize())
}

/// Ties a stored result to the check and the input it answers. The input is a
/// digest that starts from the engine's own.
fn seal(name: &str, key: &str, result: &Value) -> String { digest(&[name.as_bytes(), key.as_bytes(), result.to_string().as_bytes()]) }

/// How a check went: time spent on it now, time it once took, and how much of
/// it was already known.
#[derive(Clone, Copy, Default, Debug)]
struct Cost { spent: f64, took: f64, known: usize, parts: usize }

/// The checks to run and where their results are kept.
#[derive(Clone, Default, Debug)]
pub struct Plan {
    only: Option<BTreeSet<String>>,
    store: Option<PathBuf>,
    /// Work everything out, and store it.
    fresh: bool,
    /// Work nothing out: say what is already known.
    look: bool,
    costs: Arc<Mutex<BTreeMap<&'static str, Cost>>>,
}

impl Plan {
    /// Every ordinary check, with nothing stored.
    pub fn all() -> Self { Plan::default() }

    /// The checks an agent asked for by name. Results are kept with the project.
    pub fn of(only: Option<Vec<String>>, fresh: bool) -> Result<Self> {
        for n in only.iter().flatten() {
            ensure!(CHECKS.iter().any(|c| c.name == n), "no check is called {n:?}; choose from {}", CHECKS.map(|c| c.name).join(", "));
        }
        ensure!(only.as_ref().is_none_or(|o| !o.is_empty()), "--only needs the names of checks: {}", CHECKS.map(|c| c.name).join(", "));
        // Somewhere that can't be written to, every check just runs.
        let store = crate::project::folder(None).ok().map(|p| p.join("checks"));
        Ok(Plan { only: only.map(|o| o.into_iter().collect()), store, fresh, ..Plan::default() })
    }

    /// None: a build that only builds.
    pub fn none() -> Self { Plan { only: Some(BTreeSet::new()), ..Plan::default() } }

    pub fn looking(mut self) -> Self {
        self.look = true;
        // Cache-status lookup is not the ordinary execution selection.
        // Include named-only cached bend evidence, never a new sweep.
        if self.only.is_none() {
            self.only = Some(CHECKS.iter().filter(|c| c.name != "rebuild").map(|c| c.name.to_string()).collect());
        }
        self
    }

    /// An explicit request to measure now, rather than a cache-only listing.
    pub(crate) fn measures(&self, name: &str) -> bool { !self.look && self.wants(name) }

    pub fn wants(&self, name: &str) -> bool {
        match &self.only { Some(o) => o.contains(name), None => CHECKS.iter().any(|c| c.name == name && c.always) }
    }

    fn file(&self, name: &str, key: &str) -> Option<PathBuf> {
        // An answer from last time would not show that it builds the same now.
        if name == "rebuild" { return None; }
        Some(self.store.as_ref()?.join(format!("{name}-{key}.json")))
    }

    fn known(&self, name: &str, key: &str) -> Option<(Value, f64)> {
        if self.fresh { return None; }
        let at = self.file(name, key)?;
        gb_core::file_access::path(at.parent()?, false).ok()?;
        // The store only contains regular cache files. Do not follow links
        // or try to parse another kind of entry as a stored result.
        if !std::fs::symlink_metadata(&at).ok()?.is_file() { return None; }
        let v: Value = serde_json::from_slice(&gb_core::file_access::read_data(&at).ok()?).ok()?;
        // Edited, cut short, or the answer to another question under this
        // one's name: work it out again.
        let result = v.get("result")?;
        if !result.is_object() { return None; }
        let seconds = v["seconds"].as_f64().filter(|s| *s >= 0.)?;
        (v["check"] == name && v["input"] == key && v["sha256"] == seal(name, key, result)).then(|| (result.clone(), seconds))
    }

    fn keep(&self, name: &str, key: &str, result: &Value, seconds: f64) {
        let Some(at) = self.file(name, key) else { return };
        // A result that can't be stored is only slower next time.
        let _ = (|| -> std::io::Result<()> {
            let dir = at.parent().unwrap();
            gb_core::file_access::create_dir_all(dir)?;
            // A different process may be calculating the same answer. Only
            // complete files are published; each writer owns its staging dir.
            if std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_file()) { return Ok(()); }
            let scratch = gb_core::file_access::ScratchDir::new(dir)?;
            let tmp = scratch.path().join("result.json");
            {
                use std::io::Write;
                let mut file = gb_core::file_access::create_new(&tmp)?;
                gb_core::asset_io::writer(&mut file,&at,gb_core::asset_io::DATA_BYTES).write_all(json!({"sha256": seal(name, key, result), "check": name, "input": key, "seconds": seconds, "result": result}).to_string().as_bytes())?;
            }
            gb_core::file_access::rename(&tmp, &at)?;
            prune(dir, KEPT)?;
            Ok(())
        })();
    }

    /// The results of one check for each of `keys`, working out together the ones not
    /// known. None where it was not asked for, or only looked for and not found.
    pub fn results(&self, name: &'static str, keys: &[String], work: impl FnOnce(&[usize]) -> Result<Vec<Value>>) -> Result<Vec<Option<Value>>> {
        if !self.look && !self.wants(name) { return Ok(vec![None; keys.len()]); }
        let mut cost = Cost { parts: keys.len(), ..Cost::default() };
        let mut out: Vec<Option<Value>> = keys.iter().map(|k| self.known(name, k).map(|(v, s)| { cost.known += 1; cost.took += s; v })).collect();
        let missing: Vec<usize> = (0..keys.len()).filter(|&i| out[i].is_none()).collect();
        if !missing.is_empty() && !self.look {
            let t = Instant::now();
            let found = work(&missing)?;
            cost.spent = t.elapsed().as_secs_f64();
            cost.took += cost.spent;
            for (&i, v) in missing.iter().zip(found) { self.keep(name, &keys[i], &v, cost.spent / missing.len() as f64); out[i] = Some(v); }
        }
        let mut costs = self.costs.lock().unwrap();
        let c = costs.entry(name).or_default();
        *c = Cost { spent: c.spent + cost.spent, took: c.took + cost.took, known: c.known + cost.known, parts: c.parts + cost.parts };
        Ok(out)
    }

    pub fn result(&self, name: &'static str, key: &str, work: impl FnOnce() -> Result<Value>) -> Result<Option<Value>> {
        Ok(self.results(name, &[key.to_string()], |_| Ok(vec![work()?]))?.remove(0))
    }

    /// Each check: what it asks, whether it has an answer for this version, and
    /// what it cost. `found` says how it came out.
    pub fn summary(&self, found: impl Fn(&str) -> &'static str) -> Value {
        let costs = self.costs.lock().unwrap();
        CHECKS.iter().map(|c| {
            let cost = costs.get(c.name).copied().unwrap_or_default();
            let ran = if self.look { cost.known == cost.parts && cost.parts > 0 } else { self.wants(c.name) };
            let mut v = json!({"asks": c.asks, "result": if ran { found(c.name) } else { "not run" }});
            if ran || cost.known > 0 {
                let secs = |s: f64| json!(gb_core::math::round_dp(s, 2));
                v["seconds"] = secs(cost.spent);
                if cost.known > 0 { v["reused"] = json!(format!("{} of {}", cost.known, cost.parts)); v["took"] = secs(cost.took); }
            }
            (c.name.to_string(), v)
        }).collect::<serde_json::Map<_, _>>().into()
    }

}

/// Retention applies to completed cache-entry names only, never another
/// writer's scratch directory or unrelated files in the cache folder.
fn cache_entry(path: &Path) -> bool {
    let Some(stem) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")) else { return false };
    let Some((name, key)) = stem.split_once('-') else { return false };
    CHECKS.iter().any(|c| c.name == name && name != "rebuild")
        && key.len() == 64 && key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn prune(dir: &Path, kept: usize) -> std::io::Result<()> {
    let mut all: Vec<_> = gb_core::file_access::read_dir(dir)?.filter_map(|e| {
        let e = e.ok()?;
        let path = e.path();
        if !cache_entry(&path) || !e.file_type().ok()?.is_file() { return None; }
        Some((e.metadata().ok()?.modified().ok()?, path))
    }).collect();
    if all.len() > kept {
        all.sort();
        for (_, p) in &all[..all.len() - kept * 3 / 4] { let _ = gb_core::file_access::remove_file(p); }
    }
    Ok(())
}

/// Whether every ordinary check has an outcome in this summary,
/// however it came out. Being asked for is not enough.
pub fn complete(summary: &Value) -> bool { CHECKS.iter().all(|c| !c.always || summary[c.name]["result"].as_str().is_some_and(|r| r != "not run")) }

/// Select explicit command-level names. The ordinary set is the same as
/// Plan::of(None) and Plan::all(). Bend and rebuild remain available by name,
/// but are deliberately omitted from --only all.
pub(crate) fn explicit(names: Vec<String>, glb: bool) -> Result<Vec<String>> {
    let offered: Vec<_> = CHECKS.iter().filter(|c| !glb || file_check(c.name)).map(|c| c.name).collect();
    let available = offered.join(", ");
    ensure!(!names.is_empty(), "--only needs check names: {available}, or all");
    if names.iter().any(|n| n == "all") {
        ensure!(names.len() == 1, "--only all is a selection on its own; choose all or names: {available}");
        return Ok(CHECKS.iter().filter(|c| c.always && (!glb || file_check(c.name))).map(|c| c.name.to_string()).collect());
    }
    for n in &names {
        ensure!(offered.contains(&n.as_str()), "check {n:?} is unavailable{}; choose from {available}, or all", if glb { " on a GLB without a recipe" } else { "" });
    }
    Ok(names)
}
pub(crate) fn file_check(name: &str) -> bool { matches!(name, "clips" | "ground" | "pieces") }

/// Discovery does not open or build the named asset.
pub(crate) fn discovery(glb: bool) -> Value {
    let checks: serde_json::Map<String, Value> = CHECKS.iter().filter(|c| !glb || file_check(c.name))
        .map(|c| (c.name.to_string(), json!(c.asks))).collect();
    json!({"checks": checks, "question": if glb { "Which checks should run? Use --only NAME,... or --only all." }
        else { "Which checks should run? Use --only NAME,... or --only all. Bend and rebuild run only when named." }})
}

/// The checks themselves (legacy programmatic metadata).
pub fn list() -> Value {
    CHECKS.iter().map(|c| (c.name.to_string(), json!({"asks": c.asks, "runsAgainWhen": c.again, "default": c.always}))).collect::<serde_json::Map<_, _>>().into()
}

fn floats(v: &[f32]) -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() }

/// The recipe without the clips, which no check of the shape alone may read.
pub fn still(recipe: &Recipe) -> Recipe {
    let mut r = recipe.clone();
    if let Some(m) = r.0.get_mut("motion").and_then(Value::as_object_mut) { for k in ["clips", "include", "drivers"] { m.shift_remove(k); } }
    r
}

/// Everything but the clips: the engine, the recipe without them and the skin
/// and bones it made.
pub fn shape_key(asset: &Asset, recipe: &Recipe) -> String {
    let bones: String = asset.bones.iter().map(|b| format!("{:?}{:?}{:?}{:?};", b.name, b.parent, b.rest, b.leaf)).collect();
    digest(&[ENGINE.as_bytes(), still(recipe).0.to_string().as_bytes(), bones.as_bytes(),
        &floats(&asset.positions), &floats(&asset.normals), &floats(&asset.skin_weight),
        &asset.skin_index.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(), &asset.indices.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
        &asset.region.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
        format!("{:?}{:?}{:?}{:?}", asset.shapes, asset.ground, asset.report["voxel"], asset.regions).as_bytes()])
}

/// One clip on that shape.
pub fn clip_key(shape: &str, clip: &Clip) -> String {
    digest(&[shape.as_bytes(), format!("{:?}{:?}{:?}{:?}{:?}{:?}", clip.name, clip.duration, clip.times, clip.tracks, clip.shapes, (&clip.report["grounded"], &clip.report["groundTimes"], &clip.report["loop"])).as_bytes()])
}

/// Each overlap answer reads the exported skin and one exported animation,
/// not the byte offsets of unrelated animation buffers. Dense data is still
/// needed for ground and explicitly declared ray-fold limits.
pub(crate) fn overlap_keys(bytes: &[u8], asset: &Asset, clips: &[Clip], recipe: &Recipe) -> Result<Vec<String>> {
    fn value(h: &mut Sha256, v: &Value) {
        let text = v.to_string();
        h.update((text.len() as u64).to_le_bytes());
        h.update(text.as_bytes());
    }
    fn accessor(h: &mut Sha256, g: &gb_gltf::Glb, a: &Value) -> Result<()> {
        if let Some(id) = a.as_u64() {
            let (values, comps) = g.read(id as usize)?;
            h.update((comps as u64).to_le_bytes());
            h.update((values.len() as u64).to_le_bytes());
            for v in values { h.update(v.to_le_bytes()); }
        } else { h.update([0]); }
        Ok(())
    }
    let g = gb_gltf::Glb::parse(bytes)?;
    let j = &g.json;
    let mut h = Sha256::new();
    // Rest node transforms, hierarchy, mesh/skin associations and default morph weights.
    value(&mut h, &j["nodes"]);
    let extra = &j["scenes"][0]["extras"]["globberator"];
    for k in ["regions","builtOnto","rows","glides","lods","metersPerUnit"] { value(&mut h,&extra[k]); }
    for skin in j["skins"].as_array().into_iter().flatten() {
        value(&mut h,&skin["joints"]); value(&mut h,&skin["skeleton"]);
        accessor(&mut h,&g,&skin["inverseBindMatrices"])?;
    }
    for mesh in j["meshes"].as_array().into_iter().flatten() {
        value(&mut h,&mesh["name"]); value(&mut h,&mesh["weights"]);
        for prim in mesh["primitives"].as_array().into_iter().flatten() {
            value(&mut h,&prim["mode"]);
            accessor(&mut h,&g,&prim["indices"])?;
            for k in ["POSITION","NORMAL","JOINTS_0","WEIGHTS_0","_REGION"] { accessor(&mut h,&g,&prim["attributes"][k])?; }
            for target in prim["targets"].as_array().into_iter().flatten() {
                for k in ["POSITION","NORMAL"] { accessor(&mut h,&g,&target[k])?; }
            }
            value(&mut h,&json!(prim["targets"].as_array().map_or(0,Vec::len)));
        }
    }
    let mesh = format!("{:x}", h.finalize());
    // The dense adapter has its old key, but unrelated touch rows no longer
    // invalidate the shape; the applicable contact intent is keyed below.
    let mut dense_recipe = recipe.clone();
    if let Some(m) = dense_recipe.0["motion"].as_object_mut() { m.shift_remove("touches"); }
    let dense = shape_key(asset, &dense_recipe);
    let rows = &recipe.0["motion"]["touches"];
    clips.iter().map(|c| {
        let mut h = Sha256::new();
        let anim = j["animations"].as_array().into_iter().flatten().find(|a| a["name"] == c.name)
            .ok_or_else(|| anyhow::anyhow!("export has no clip {}",c.name))?;
        value(&mut h,&anim["name"]); value(&mut h,&anim["extras"]);
        for ch in anim["channels"].as_array().into_iter().flatten() {
            value(&mut h,&ch["target"]);
            let samp = &anim["samplers"][ch["sampler"].as_u64().ok_or_else(|| anyhow::anyhow!("animation sampler"))? as usize];
            value(&mut h,&samp["interpolation"]);
            accessor(&mut h,&g,&samp["input"])?; accessor(&mut h,&g,&samp["output"])?;
        }
        let actual = format!("{:x}", h.finalize());
        // Preserve source indices: an inserted row can change a saved
        // unmeasured-intent path even when its measurement is unchanged.
        let intents: Vec<(usize, &Value)> = rows.as_array().into_iter().flatten().enumerate().filter(|(_, r)| {
            r.get("clips").is_none() || r["clips"].as_array().is_some_and(|a| a.iter().any(|n| n == &c.name))
        }).collect();
        // A firm skin hold can change intent without changing the baked pose.
        let authored = &recipe.0["motion"]["clips"][&c.name];
        let holds: Vec<(usize, &Value)> = authored["ops"].as_array().into_iter().flatten().enumerate().filter(|(_, o)| o["op"]=="hold").collect();
        let legacy = clip_key(&dense,c);
        Ok(digest(&[ENGINE.as_bytes(), mesh.as_bytes(), actual.as_bytes(), legacy.as_bytes(),
            json!(intents).to_string().as_bytes(), json!(holds).to_string().as_bytes(),
            authored["length"].to_string().as_bytes()]))
    }).collect()
}

/// The exported file, and the recipe that says what it should hold.
pub fn file_key(glb: &[u8], recipe: &Recipe) -> String { digest(&[ENGINE.as_bytes(), glb, recipe.0.to_string().as_bytes()]) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_only_removes_completed_cache_entries() {
        let dir = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let pending = gb_core::file_access::ScratchDir::new(dir.path()).unwrap();
        let unrelated = dir.path().join("notes.txt");
        let other = dir.path().join("other.json");
        std::fs::write(&unrelated, b"notes").unwrap();
        std::fs::write(&other, b"notes").unwrap();
        std::fs::write(pending.path().join("result.json"), b"pending").unwrap();
        for n in 0..5 {
            std::fs::write(dir.path().join(format!("bend-{n:064x}.json")), b"entry").unwrap();
        }
        prune(dir.path(), 4).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().filter_map(|e| e.ok()).filter(|e| cache_entry(&e.path())).count(), 3);
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"notes");
        assert_eq!(std::fs::read(&other).unwrap(), b"notes");
        assert_eq!(std::fs::read(pending.path().join("result.json")).unwrap(), b"pending");
    }

    #[test]
    fn region_assignment_is_part_of_shape_cache_identity() {
        let recipe = Recipe::from_value(crate::bodies::walker("walker")).unwrap();
        let mut asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
        let before = shape_key(&asset, &recipe);
        assert!(asset.regions.len() > 1);
        asset.region[0] = (asset.region[0] + 1) % asset.regions.len() as u32;
        assert_ne!(before, shape_key(&asset, &recipe));
    }

    #[test]
    fn changing_only_loop_status_does_not_reuse_an_overlap_cache_entry() {
        let dir = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let mut recipe = crate::bodies::walker("review cache");
        recipe["motion"]["include"] = json!(["idle"]);
        let recipe = Recipe::from_value(recipe).unwrap();
        let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
        let mut clip = gb_motion::build_clips(&asset, &recipe, Some(&["idle".into()])).unwrap().remove(0);
        let shape = shape_key(&asset, &recipe);
        clip.report["loop"] = json!(true);
        let loop_key = clip_key(&shape, &clip);
        clip.report["loop"] = json!(false);
        let shot_key = clip_key(&shape, &clip);
        assert_ne!(loop_key, shot_key);
        let plan = Plan { store: Some(dir.path().to_path_buf()), ..Plan::default() };
        let first = json!({"frames":15});
        plan.keep("overlap", &loop_key, &first, 1.);
        assert!(plan.file("overlap", &loop_key).unwrap().is_file());
        assert_eq!(plan.known("overlap", &loop_key).unwrap().0, first);
        assert!(plan.known("overlap", &shot_key).is_none());
        let one_shot = json!({"frames":16});
        assert_eq!(plan.result("overlap", &shot_key, || Ok(one_shot.clone())).unwrap(), Some(one_shot.clone()));
        assert_eq!(plan.result("overlap", &shot_key, || panic!("one-shot cache should now be reused")).unwrap(), Some(one_shot));
    }

    #[test]
    fn ordinary_all_excludes_named_only_diagnostics() {
        let names = |list: &[&str], glb| explicit(list.iter().map(|n| n.to_string()).collect(), glb).unwrap();
        assert_eq!(names(&["all"], false), ["clips","ground","pieces","overlap","stretch"]);
        assert_eq!(names(&["all"], true), ["clips","ground","pieces"]);
        assert_eq!(names(&["bend","rebuild"], false), ["bend","rebuild"]);
        let plan = Plan::all();
        assert!(!plan.wants("bend") && !plan.wants("rebuild"));
        assert!(complete(&plan.summary(|_| "passed")));
        let lookup = plan.looking();
        assert!(lookup.wants("bend") && !lookup.measures("bend"));
        assert!(!lookup.wants("rebuild"));
        assert_eq!(discovery(false)["checks"].as_object().unwrap().len(), 7);
    }

    #[test]
    fn a_check_without_an_outcome_is_not_complete() {
        let plan = Plan::all();
        assert!(complete(&plan.summary(|_| "failed")));
        // Asked for, but the file could not be read far enough to run it.
        assert!(!complete(&plan.summary(|n| if n == "ground" { "not run" } else { "passed" })));
        assert!(!complete(&Plan::of(Some(vec!["ground".into()]), false).unwrap().summary(|_| "failed")));
        assert!(!complete(&Value::Null));
    }
}
