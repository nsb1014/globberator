//! Recipe → deliverable:
//! assemble → clips → metres → sockets → (LODs + bake | dense clay) → GLB
//! (with extras) → validation → sidecar JSON.
use anyhow::Result;
use gb_core::{json as j, math::*, Recipe};
use gb_game::{bake, lod};
use gb_gltf as gl;
use gb_motion::{Channel, Clip};
use gb_rig::{AssembleOptions, Asset};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct BuildOptions {
    pub voxel: Option<f64>,
    pub smoothing: Option<usize>,
    pub anim: bool,
    pub clips: Option<Vec<String>>,
    pub dense: bool,
    pub triangles: Vec<usize>,
    pub texture: usize,
    pub texture_padding: Option<u32>,
    pub ao_rays: usize,
    pub root_motion: bool,
    pub scale: Option<Value>,
    /// How the recipe's sculpt stack runs: bounded (default), dense reference, or off.
    pub sculpt: gb_rig::SculptMode,
    /// Whether to bend every joint alone, and where that result may be known from.
    pub checks: crate::checks::Plan,
}
impl Default for BuildOptions {
    fn default() -> Self {
        BuildOptions { voxel: None, smoothing: None, anim: true, clips: None, dense: false, triangles: vec![20000, 8000, 3000], texture: 1024, texture_padding: None, ao_rays: 32, root_motion: false, scale: None, sculpt: gb_rig::SculptMode::Bounded, checks: crate::checks::Plan::all() }
    }
}

pub struct BuildResult {
    pub glb: Vec<u8>,
    pub sidecar: Value,
    pub report: Value,
    pub textures: BTreeMap<String, Vec<u8>>,
    pub asset: Asset,
    pub clips: Vec<Clip>,
    pub lods: Vec<lod::Lod>,
}

fn r(v: f64, d: i32) -> f64 { round_dp(v, d) }

/// The bake's dispatch report is the authority for a support schedule,
/// including the clock of a copy. Export only an actual single-cycle
/// schedule, with distance converted once to metres. Original source
/// provenance keeps its own (recipe-space) units; a drawn clock must not
/// masquerade as a periodic schedule or reuse the source's stability bound.
fn support_metadata(report: &Value, meters_per_unit: f64, out: &mut Value) {
    let dispatch = &report["dispatch"];
    for k in ["sourceSupportSchedule", "supportTiming"] {
        if let Some(value) = dispatch.get(k).filter(|v| !v.is_null()) {
            out[k] = value.clone();
        }
    }
    let Some(schedule) = dispatch.get("supportSchedule").filter(|g| g.is_object()) else { return; };
    let Some(stride) = schedule["stride"].as_f64() else { return; };
    let mut schedule = schedule.clone();
    schedule["stride"] = json!(r(stride * meters_per_unit, 4));
    schedule["strideUnits"] = json!("m per cycle");
    out["supportSchedule"] = schedule;
    // Copied periodic schedules carry recalculated advisory criterion inputs;
    // directly authored schedules retain their own planner criterion.
    for k in ["stabilityFroude", "stabilityDynamicThreshold"] {
        if let Some(value) = dispatch.get(k).filter(|v| !v.is_null()) {
            out[k] = value.clone();
        }
    }
    let criterion = dispatch["stabilityCriterion"].as_str().or_else(|| {
        (dispatch["schedule"]["wholeBody"] == true)
            .then(|| dispatch["schedule"]["stability"]["criterion"].as_str())
            .flatten()
    });
    if let Some(criterion) = criterion {
        out["stabilityCriterion"] = json!(criterion);
    }
}

pub fn gl_animations(asset: &Asset, clips: &[Clip], meta: &Map<String, Value>) -> Vec<gl::Animation> {
    clips.iter().map(|c| gl::Animation {
        name: c.name.clone(),
        extras: meta.get(&c.name).cloned(),
        weights: (!c.shapes.is_empty()).then(|| {
            let mut on = vec![0f32; c.times.len() * asset.shapes.len()];
            for (s, w) in &c.shapes { for (i, w) in w.iter().enumerate() { on[i * asset.shapes.len() + s] = *w; } }
            (c.times.clone(), on)
        }),
        tracks: c.tracks.iter().map(|t| gl::Track {
            joint: t.bone,
            times: c.times.clone(),
            channel: match &t.channel { Channel::Rotation(q) => gl::Channel::Rotation(q.clone()), Channel::Translation(p) => gl::Channel::Translation(p.clone()), Channel::Scale(p) => gl::Channel::Scale(p.clone()) },
        }).collect(),
    }).filter(|_| !asset.bones.is_empty()).collect()
}

pub fn joints(asset: &Asset) -> Vec<gl::Joint> {
    asset.bones.iter().map(|b| gl::Joint { name: b.name.clone(), parent: b.parent, rest: b.rest }).collect()
}

pub fn validate_texture_padding(opts: &BuildOptions) -> Result<()> {
    if let Some(padding) = opts.texture_padding {
        anyhow::ensure!(!opts.dense, "--texture-padding requires a textured build, not --dense; omit the padding or --dense");
        gb_game::lod::validate_padding(opts.texture, padding)?;
    }
    Ok(())
}

pub fn build_asset(recipe: &Recipe, opts: &BuildOptions) -> Result<BuildResult> {
    build_asset_impl(recipe, opts, false, None)
}

/// Internal clay-coloured GLB for inspection, using exactly the delivered LOD
/// geometry, rig, and clips. No texture bake or unrelated delivery reports.
pub(crate) fn build_review_asset(recipe: &Recipe, opts: &BuildOptions) -> Result<BuildResult> {
    build_asset_impl(recipe, opts, true, None)
}

/// Reconstruct the dense inputs of diagnostics without tessellating, baking,
/// exporting, or writing another file. File measurements still read the original GLB.
pub(crate) fn saved_check_inputs(recipe: &Recipe, opts: &BuildOptions, glb: Vec<u8>, report: Value) -> Result<BuildResult> {
    build_asset_impl(recipe, opts, false, Some((glb, report)))
}

fn build_asset_impl(recipe: &Recipe, opts: &BuildOptions, review_geometry: bool, saved: Option<(Vec<u8>, Value)>) -> Result<BuildResult> {
    validate_texture_padding(opts)?;
    let t0 = std::time::Instant::now();
    let rows = crate::touches::rows(recipe);
    let recipe = &*recipe.expanded()?;
    // Scene data is review-only: even dense rig metadata's recipe revision
    // must describe the exact same exported creature with or without a scene.
    // Validate before stripping so unsupported copies and holds cannot slip through.
    let scenes=gb_motion::environment::Environment::all(recipe)?;
    let stripped=(!scenes.is_empty()).then(||{
        let mut v=recipe.clone();
        if let Some(clips)=v.0["motion"]["clips"].as_object_mut(){
            for name in scenes.keys(){if let Some(c)=clips.get_mut(name).and_then(Value::as_object_mut){c.shift_remove("scene");}}
        }
        v
    });
    let scene_recipe=recipe;
    let recipe=stripped.as_ref().unwrap_or(recipe);
    let t_assemble = std::time::Instant::now();
    let mut asset = gb_rig::assemble(recipe, &AssembleOptions { voxel: opts.voxel, smoothing: opts.smoothing, falloff: None, sculpt: opts.sculpt, uncaged: false })?;
    let assemble_ms = t_assemble.elapsed().as_millis() as u64;
    if opts.anim {
        if let Some(problem) = crate::resolve::orphaned_bindings(recipe, &asset.layout).into_iter().next() {
            return Err(problem.into());
        }
    }
    let t_repair = std::time::Instant::now();
    if !review_geometry && saved.is_none() {
        if let Some(repair) = crate::sculpt::repair(recipe, &asset, opts.voxel, opts.smoothing)? {
            asset.report["sculpt"]["repair"] = repair;
        }
    }
    let sculpt_repair_ms = t_repair.elapsed().as_millis() as u64;
    if !review_geometry && saved.is_none() && recipe.0.get("anatomy").is_some() {
        let anatomy = crate::anatomy::validate(recipe, &asset)?;
        asset.report["anatomy"] = anatomy;
    }
    // Range of motion first: every joint bent, side-bent and twisted on the
    // skin as built, before any clip is made from it.
    let t_rom = std::time::Instant::now();
    let rom = if review_geometry || !opts.checks.wants("bend") { None } else {
        let still = crate::checks::still(recipe);
        opts.checks.result("bend", &crate::checks::shape_key(&asset, recipe), || {
            let (_, _, mut rom) = crate::rom::sweep(&asset, &still, &crate::diag::appendages(&still, &asset));
            rom["seconds"] = json!(r(t_rom.elapsed().as_secs_f64(), 2));
            Ok(rom)
        })?
    };
    let rom_ms = t_rom.elapsed().as_millis() as u64;
    // Planning and export must agree on metres even with a build-time scale override.
    let mut motion_recipe;
    let plan_recipe = if let Some(scale) = &opts.scale {
        motion_recipe = scene_recipe.clone();
        motion_recipe.0["scale"] = scale.clone();
        &motion_recipe
    } else { scene_recipe };
    let tm = std::time::Instant::now();
    let joint_table=gb_rig::joint_limits::JointTable::new(&asset,plan_recipe)?;
    let mut clips = if opts.anim { gb_motion::quadruped::build_clips_with_table(&asset, plan_recipe, opts.clips.as_deref(), &joint_table)? } else { vec![] };
    gb_motion::soft::adopt(&mut asset, &mut clips);
    let t_motion = tm.elapsed().as_millis() as u64;
    let scale = gb_game::resolve_scale(&asset, recipe, opts.scale.as_ref())?;
    let s = scale.meters_per_unit;
    // Membranes on the unscaled skin, at rest and through every clip,
    // reported in metres.
    let voxel = opts.voxel.unwrap_or_else(|| j::f(recipe.get("clay"), "voxel", 0.008));
    let membranes = if review_geometry || saved.is_some() { Value::Null } else { crate::membranes::report(&asset, &clips, voxel, s) };
    let ground_units = asset.ground;
    // Design proportions on the delivered build itself, before export scaling.
    let rest_proportions = if review_geometry || saved.is_some() { Value::Null } else { crate::diag::proportions(&asset) };
    let joint_contract=if review_geometry { Value::Null } else { crate::behavior::limits::export_contract(&asset,&joint_table,recipe,s)? };
    gb_game::scale_asset(&mut asset, &mut clips, s);
    let skinned_bones = asset.bones.len();
    let socket_meta = gb_game::add_sockets(&mut asset, recipe, s, ground_units)?;
    crate::deformations::Rules::read(recipe, &asset, &clips, !opts.anim || opts.clips.is_some(), s, 1.)?;
    let sockets = socket_meta.sockets;
    let collision = if review_geometry || saved.is_some() { Value::Null } else { gb_game::collision_shapes(&asset, recipe) };

    let mut clip_meta = Map::new();
    let mut out_clips = vec![];
    for c in &clips {
        let rp = &c.report;
        let speed = j::f(rp, "speed", 0.0) * s;
        let explicit = rp["authoredRootMotion"] == true;
        let root_motion = explicit || opts.root_motion && speed != 0.0;
        let mut m = json!({
            "type": j::s(rp, "type").unwrap_or("action"),
            "loop": rp.get("loop") != Some(&Value::Bool(false)),
            "duration": r(c.duration, 6),
            "speed": r(speed, 4),
            "rootMotion": root_motion,
            "events": rp.get("events").cloned().unwrap_or(json!([])),
        });
        if rp.get("grounded") == Some(&Value::Bool(false)) { m["grounded"] = json!(false); }
        for k in ["groundTimes", "groundAssumed", "groundIntent", "underlay", "supportIntent", "authoredRootMotion", "graded"] { if let Some(v) = rp.get(k) { m[k] = v.clone(); } }
        if rp["heading"].as_f64().is_some_and(|h| h != 0.0) { m["heading"] = rp["heading"].clone(); }
        if let Some(t) = rp.get("travel").and_then(Value::as_array) {
            m["travel"] = json!(t.iter().map(|row| { let v = j::nums(row); json!([r(v[0] * s, 6), r(v[1] * s, 6), r(v[2] * s, 6), v[3]]) }).collect::<Vec<_>>());
        }
        if let Some(t) = rp.get("travelTimes") { m["travelTimes"] = t.clone(); }
        support_metadata(rp, s, &mut m);
        let out=if explicit { gb_game::meta::with_authored_root_motion(c, s)? } else if root_motion { gb_game::with_root_motion(c, speed, j::f(rp, "heading", 0.0)) } else { c.clone() };
        let provenance=crate::behavior::limits::clip_provenance(&asset,&out,explicit,root_motion&&!explicit);
        if provenance.as_object().is_some_and(|p|!p.is_empty()){m["jointMotionProvenance"]=provenance;}
        clip_meta.insert(c.name.clone(), m);
        out_clips.push(out);
    }

    if let Some((glb, mut report)) = saved {
        if let Some(rom) = rom { report["rom"] = rom; }
        if opts.checks.measures("pieces") && (report["connections"]["coverage"]["implied"]["status"] == "not run" || report["buriedCoverage"] == "not run") {
            let t = std::time::Instant::now();
            let lods = if opts.dense { vec![] } else { geometry_lods(&asset, recipe, &clips, opts, &mut Value::Null)?.0 };
            let views = connection_views(&asset, &lods, opts.dense);
            anyhow::ensure!(report["pieceInputsSha256"].as_str().is_some_and(|h| h == crate::connections::inputs_key(&asset, recipe, &views, &clips)),
                "pieces check unavailable: cannot reproduce the exact kept geometry and motion inputs; run check RECIPE --only pieces on a fresh export. Saved files are unchanged");
            let reconstruct_ms = t.elapsed().as_millis() as u64;
            let seat = opts.voxel.unwrap_or_else(|| j::f(recipe.get("clay"), "voxel", 0.008)) * s;
            let t = std::time::Instant::now();
            let mut connections = crate::connections::report(&asset, recipe, &views, &clips, &report["membranes"], seat);
            if let Some(repair) = report["sculpt"].get("repair") { crate::sculpt::annotate_connections(&mut connections, repair); }
            let connections_ms = t.elapsed().as_millis() as u64;
            let (buried, coverage, buried_ms) = buried_review(&asset, &views, &clips, true);
            report["connections"] = connections;
            report["buried"] = buried;
            report["buriedCoverage"] = json!(coverage);
            report["pieceCheckTimings"] = json!({"reconstructInputs": reconstruct_ms, "connections": connections_ms, "buried": buried_ms});
        }
        return Ok(BuildResult { glb, report, sidecar: Value::Null, textures: BTreeMap::new(), asset, clips: out_clips, lods: vec![] });
    }
    let name = asset.name.clone();
    let mut textures = BTreeMap::new();
    let mut texture_files = BTreeMap::new();
    let mut game_report = Value::Null;
    let mut lod_cache = json!({"state":"bypass","reason":"dense build"});
    let mut bake_cache = json!({"state":"bypass","reason":"dense or review build"});
    let mut lods_out = vec![];
    let (meshes, material, lods_summary) = if opts.dense {
        let m = gl::MeshData { name: name.clone(), positions: asset.positions.clone(), normals: asset.normals.clone(), colors: Some(asset.colors.clone()),
            joints: asset.skin_index.clone(), weights: asset.skin_weight.clone(), indices: asset.indices.clone(),
            regions: regions_of(&asset, None), targets: targets_of(&asset, None), ..Default::default() };
        (vec![m], gl::Material::Clay { name: "Globberator Clay".into(), roughness: 0.85 },
         json!([{"name": name, "triangles": asset.indices.len() / 3, "vertices": asset.vertex_count()}]))
    } else {
        let tl = std::time::Instant::now();
        let (mut lods, atlas) = geometry_lods(&asset, recipe, &clips, opts, &mut lod_cache)?;
        let mut split = vec![];
        if !review_geometry {
            for l in &mut lods {
                let (t, sc) = gb_game::mikk_tangents(&l.positions, &l.normals, &l.uvs, &l.indices);
                l.tangents = t;
                split.push(sc);
            }
        }
        let t_lod = tl.elapsed().as_millis() as u64;
        let summary: Vec<Value> = lods.iter().enumerate().map(|(i, l)| json!({"name": format!("{name}_LOD{i}"), "triangles": l.indices.len() / 3, "vertices": l.positions.len() / 3})).collect();
        let material = if review_geometry {
            // Keep the atlas/seams and all three LODs above: they affect the actual
            // exported vertices and indices. Only the appearance is replaced.
            gl::Material::Clay { name: "Globberator Clay".into(), roughness: 0.85 }
        } else {
            let tb = std::time::Instant::now();
            let surface = bake::surfaces(&asset);
            let mut coat = gb_game::material::Coat::new(&asset, &surface, skinned_bones, s, ground_units)?;
            let maps = crate::build_cache::maps(&bake::DenseRef { positions: &asset.positions, normals: &asset.normals, colors: &asset.colors, indices: &asset.indices, surface: &surface }, &lods[0], opts.texture, opts.ao_rays, 0.85, coat.as_mut(), opts.checks.wants("rebuild"), &mut bake_cache);
            let t_bake = tb.elapsed().as_millis() as u64;
            let tex = |kind: &str| format!("{name}_{kind}");
            let (bc, nm, orm) = (bake::encode_png(maps.size, &maps.color), bake::encode_png(maps.size, &maps.normal), bake::encode_png(maps.size, &maps.orm));
            let kinds = [("basecolor", &bc), ("normal", &nm), ("orm", &orm)];
            let leaves = crate::portable_name::names(&kinds.map(|(kind, _)| tex(kind)), ".png", 255);
            for ((kind, bytes), leaf) in kinds.into_iter().zip(leaves) {
                texture_files.insert(kind, leaf.clone());
                textures.insert(leaf, bytes.clone());
            }
            let mut tex_report = json!({"size": maps.size});
            for (k, v) in maps.stats.as_object().unwrap() { tex_report[k] = v.clone(); }
            game_report = json!({"lods": summary, "atlas": atlas.info, "texture": tex_report, "splitTangents": split, "timings": {"lod": t_lod, "unwrap": atlas.unwrap_ms, "bake": t_bake}});
            if let Some(c) = &coat { game_report["material"] = c.report.clone(); }
            game_report["deformedContacts"] = json!(gb_game::contacts::measure(&asset, &lods, &out_clips));
            gl::Material::Textured { name: format!("{name} Clay"), base_color: (tex("basecolor"), bc), normal: (tex("normal"), nm), orm: (tex("orm"), orm) }
        };
        let meshes = lods.iter().enumerate().map(|(i, l)| gl::MeshData {
            name: format!("{name}_LOD{i}"), positions: l.positions.clone(), normals: l.normals.clone(), uvs: (!review_geometry).then(||l.uvs.clone()),
            tangents: (!review_geometry).then(||l.tangents.clone()), joints: l.skin_index.clone(), weights: l.skin_weight.clone(), indices: l.indices.clone(),
            // Source indices include UV seam copies and are retained at every tier.
            colors: review_geometry.then(|| l.source.iter().flat_map(|&v| asset.colors[3*v as usize..3*v as usize+3].iter().copied()).collect()),
            regions: regions_of(&asset, Some(&l.source)), targets: targets_of(&asset, Some(&l.source)), object: None,
        }).collect();
        // What each level has left of the rings, which it may not have had room for.
        if !review_geometry && !asset.rings.on.is_empty() {
            let bones: Vec<String> = asset.bones.iter().map(|b| b.name.clone()).collect();
            for row in asset.report["skinRings"].as_array_mut().unwrap().iter_mut().filter(|r| r["rings"] != 0) {
                let bone = bones.iter().position(|b| row["bone"] == b.as_str()).unwrap();
                row["levels"] = lods.iter().map(|l| { let mut v = asset.rings.level(bone, &l.rings, &l.source); v["triangles"] = json!(l.indices.len() / 3); v }).collect();
            }
        }
        lods_out = lods;
        (meshes, material, json!(summary))
    };

    let seat = opts.voxel.unwrap_or_else(|| j::f(recipe.get("clay"), "voxel", 0.008)) * s;
    let (mut layers_ms, mut connections_ms, mut buried_ms, mut connection_inputs_ms) = (0, 0, 0, 0);
    let (layers, connections, buried, buried_coverage, piece_inputs) = if review_geometry {
        (Value::Null, Value::Null, Value::Null, "not run", None)
    } else {
        let views = connection_views(&asset, &lods_out, opts.dense);
        let measure = opts.checks.measures("pieces");
        let t = std::time::Instant::now();
        let layers = crate::connections::layers(&asset, &views, &clips, seat);
        layers_ms = t.elapsed().as_millis() as u64;
        let t = std::time::Instant::now();
        let mut connections = crate::connections::report_scope(&asset, recipe, &views, &clips, &membranes, seat, measure);
        if let Some(repair) = asset.report["sculpt"].get("repair") { crate::sculpt::annotate_connections(&mut connections, repair); }
        connections_ms = t.elapsed().as_millis() as u64;
        if let Some(v) = views.first() {
            for c in &mut clips {
                let gaps: Vec<Option<f64>> = c.report["holds"].as_array().into_iter().flatten().map(|h| crate::connections::grip_gap(&asset, v, c, h)).collect();
                for (i, g) in gaps.into_iter().enumerate() { if let Some(g) = g { c.report["holds"][i]["surfaceGapM"] = json!(r(g, 4)); } }
            }
        }
        let (buried, coverage, ms) = buried_review(&asset, &views, &clips, measure);
        buried_ms = ms;
        let piece_inputs = if connections["coverage"]["implied"]["status"] == "not run" || coverage == "not run" {
            let t = std::time::Instant::now();
            let key = crate::connections::inputs_key(&asset, recipe, &views, &clips);
            connection_inputs_ms = t.elapsed().as_millis() as u64;
            Some(key)
        } else { None };
        (layers, connections, buried, coverage, piece_inputs)
    };
    let bone_names: Vec<String> = asset.bones.iter().map(|b| b.name.clone()).collect();
    let material_info = if opts.dense || review_geometry { json!({"vertexColors": true}) } else {
        json!({"baseColor": texture_files["basecolor"], "normal": texture_files["normal"], "orm": texture_files["orm"],
               "textureSize": opts.texture, "normalConvention": "glTF / OpenGL (+Y green)", "ormChannels": "R occlusion, G roughness, B metalness"})
    };
    // `clayVoxelM` lets `check --glb` judge gaps between pieces as `check` does.
    let mut sidecar = json!({
        "clayVoxelM": seat,
        "format": "globberator.asset", "version": 1, "name": recipe.name(),
        "units": "meters", "up": "+Y", "forward": "+Z",
        "metersPerUnit": r(s, 6), "scaleSource": scale.source, "jointMotionContract":joint_contract,
        "lods": lods_summary, "material": material_info,
        "skeleton": {"root": "root", "bones": bone_names.len(), "sockets": sockets.iter().map(|k| k["name"].clone()).collect::<Vec<_>>()},
        "sockets": sockets, "groundSupports": socket_meta.ground_supports, "collision": collision, "clips": clip_meta,
        "regions": asset.regions,
        // Which regions were built onto each other, so that `motion touch` can tell a mount from two parts that only came to overlap.
        "builtOnto": crate::touches::onto(&asset.layout, recipe),
    });
    if !rows.is_empty() { sidecar["rows"] = json!(rows); }
    // How far each sliding part may go, for an engine that moves it itself.
    let slides: Map<String, Value> = asset.layout.parts.iter().filter_map(|p| {
        let slide = p.anim.as_ref()?.get("slide")?;
        let (axis, range) = (j::v3k(slide, "axis")?, j::nums(&slide["range"]));
        let c: Vec<V3> = p.anim.as_ref()?["frame"].as_array()?.iter().filter_map(j::v3).collect();
        let way: Vec<f64> = (0..3).map(|k| r((0..3).map(|i| c[i][k] * axis[i]).sum::<f64>(), 6)).collect();
        Some((p.bone.clone(), json!({"axis": way, "rangeM": range.iter().map(|d| r(d * s, 6)).collect::<Vec<_>>()})))
    }).collect();
    // Each has its own mesh per detail level, and moves by its bone.
    if !asset.layout.objects.is_empty() && !opts.dense {
        sidecar["objects"] = json!(asset.layout.objects.iter().map(|o| json!({"name": o.name, "bone": o.bone})).collect::<Vec<_>>());
    }
    if !slides.is_empty() { sidecar["slides"] = json!(slides); }
    // The bones that carry limbs whose root glides. Their keys are where the glide puts them.
    let glides: Map<String, Value> = asset.layout.glides.iter().map(|g| (g.bone.clone(), json!({"carriedBy": g.carrier, "over": g.on, "rangeM": g.range.map(|x| x.map(|d| r(d * s, 6)))}))).collect();
    if !glides.is_empty() { sidecar["glides"] = json!(glides); }
    if !review_geometry && (opts.dense || recipe.get("rig")["exportMetadata"]==true) {
        sidecar["rigJson"]=json!(serde_json::to_string(&crate::resolve::metadata(recipe,&asset,s)?)?);
    }
    let t_export = std::time::Instant::now();
    let (meshes, objects) = if opts.dense { (meshes, Value::Null) } else { crate::objects::split(&asset, meshes) };
    let doc = gl::Document {
        scene_name: name.clone(), joints: joints(&asset), meshes, material,
        animations: gl_animations(&asset, &out_clips, &clip_meta), scene_extras: Some(sidecar.clone()),
    };
    let glb = if opts.dense { doc.to_glb()? } else { doc.to_glb_with_lods()? };
    if review_geometry {
        // The shared overlap loader preflights geometry itself. Do not run a
        // second independent validation or write a delivery report for this
        // internal file; the normal public build still does both.
        let report = json!({"metersPerUnit": s, "timings": {"build": t0.elapsed().as_millis() as u64}});
        return Ok(BuildResult { glb, sidecar, report, textures, asset, clips: out_clips, lods: lods_out });
    }
    // Keep the existing portable validator filename.
    let validation_name = crate::portable_name::names(&[name.clone()], ".glb", 210).remove(0);
    let validation = crate::validate::validate_bytes(&glb, &validation_name);
    let export_ms = t_export.elapsed().as_millis() as u64;
    let expected: Vec<String> = j::arr(recipe.get("expectations"), "clips").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let names: Vec<String> = clips.iter().map(|c| c.name.clone()).collect();
    let mut report = asset.report.clone();
    if let Some(rom) = rom { report["rom"] = rom; }
    if membranes.as_array().is_some_and(|a| !a.is_empty()) { report["membranes"] = membranes; }
    if connections.is_object() { report["connections"] = connections; }
    if !objects.is_null() { report["objects"] = objects; }
    report["buried"] = buried;
    report["buriedCoverage"] = json!(buried_coverage);
    if let Some(key) = piece_inputs { report["pieceInputsSha256"] = json!(key); }
    if layers.is_object() { report["layers"] = layers; }
    report["metersPerUnit"] = json!(s);
    // The soft solver works in recipe coordinates. Convert its prescribed-pressure
    // layer dimensions with the actual export scale (including a --scale override).
    for area in report.get_mut("soft").and_then(Value::as_array_mut).into_iter().flatten() {
        let scale_physical = |p: &mut Value| {
            for (units, metres) in [("thicknessUnits", "thicknessM"), ("compressionLimitUnits", "compressionLimitM"), ("resolvedMaxInUnits", "resolvedMaxInM")] {
                if let Some(n) = p[units].as_f64() { p[metres] = json!(n * s); }
            }
        };
        if let Some(p) = area.get_mut("physical") { scale_physical(p); }
        if let Some(layers) = area.get_mut("materials").and_then(Value::as_object_mut) {
            for layer in layers.values_mut() {
                scale_physical(&mut layer["physical"]);
                if let Some(n) = layer["weightedArea"].as_f64() { layer["weightedAreaM2"] = json!(n * s * s); }
            }
        }
    }
    report["restProportions"] = rest_proportions;
    report["skinnedBones"] = json!(skinned_bones);
    report["contacts"] = Value::Object(asset.contacts.iter().map(|(k, p)| (k.clone(), json!(p))).collect());
    report["clips"] = json!(clips.iter().map(|c| { let mut v = c.report.clone(); v["speedMetersPerSecond"] = json!(r(j::f(&c.report, "speed", 0.0) * s, 4)); v }).collect::<Vec<_>>());
    report["game"] = game_report;
    report["timings"]["buildCache"] = json!({"lod":lod_cache,"bake":bake_cache});
    report["validation"] = validation;
    // add_sockets appends the engine's contact_KEY_heel/toe/patch markers
    // after skinned_bones. Their legacy names are part of the exported support
    // contract, not names the author chose. Authored bones (even contact_*)
    // and user sockets (always socket_*) still get the normal checks.
    let checked_names: Vec<String> = bone_names.iter().enumerate()
        .filter(|(i, n)| *i < skinned_bones || !n.starts_with("contact_"))
        .map(|(_, n)| n.clone()).collect();
    report["namingIssues"] = json!(gb_game::check_bone_names(&checked_names));
    report["exportChecks"] = json!({
        "missingClips": if opts.anim { expected.iter().filter(|n| !names.contains(n)).cloned().collect::<Vec<_>>() } else { vec![] },
        "unexpectedClips": if expected.is_empty() { vec![] } else { names.iter().filter(|n| !expected.contains(n)).cloned().collect::<Vec<_>>() },
    });
    report["bytes"] = json!(glb.len());
    report["timings"]["assemble"] = json!(assemble_ms);
    report["timings"]["layers"] = json!(layers_ms);
    report["timings"]["connections"] = json!(connections_ms);
    report["timings"]["buried"] = json!(buried_ms);
    report["timings"]["connectionInputs"] = json!(connection_inputs_ms);
    report["timings"]["sculptRepair"] = json!(sculpt_repair_ms);
    report["timings"]["rom"] = json!(rom_ms);
    report["timings"]["motion"] = json!(t_motion);
    if let Some(gt) = report["game"]["timings"].as_object().cloned() {
        for (k, v) in gt {
            report["timings"][k] = v;
        }
    }
    report["timings"]["export"] = json!(export_ms);
    let build_ms = t0.elapsed().as_millis() as u64;
    report["timings"]["build"] = json!(build_ms);
    // Assembly's field/mesh/skin and LOD's unwrap are nested timings; do
    // not count them twice. The residual accounts for all other build work.
    let explained: u64 = ["assemble", "sculptRepair", "rom", "motion", "lod", "bake", "layers", "connections", "buried", "connectionInputs", "export"]
        .iter().map(|k| report["timings"][*k].as_u64().unwrap_or(0)).sum();
    report["timings"]["other"] = json!(build_ms.saturating_sub(explained));
    Ok(BuildResult { glb, sidecar, report, textures, asset, clips: out_clips, lods: lods_out })
}

/// The most mixes of shapes that detail levels are made for.
const MIXES: usize = 16;

/// What the skin does in each clip when the shapes that are on together move it most, for the
/// clips in which they move it furthest.
fn mixes(asset: &gb_rig::Asset, clips: &[gb_motion::Clip]) -> Vec<Vec<[f32; 3]>> {
    let size: Vec<f64> = asset.shapes.iter().map(|s| s.moves.iter().map(|m| gb_core::len(m.map(|x| x as f64))).fold(0.0, f64::max)).collect();
    let mut found: Vec<(f64, Vec<(usize, f32)>)> = clips.iter().filter(|c| c.shapes.len() > 1).filter_map(|c| {
        (0..c.times.len()).filter_map(|i| {
            let on: Vec<(usize, f32)> = c.shapes.iter().map(|(k, w)| (*k, w[i])).filter(|x| x.1.abs() > 0.05).collect();
            (on.len() > 1).then(|| (on.iter().map(|(k, w)| size[*k] * w.abs() as f64).sum::<f64>(), on))
        }).max_by(|a, b| a.0.total_cmp(&b.0))
    }).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(MIXES);
    found.into_iter().map(|(_, on)| (0..asset.vertex_count()).map(|v| [0, 1, 2].map(|k| on.iter().map(|(s, w)| asset.shapes[*s].moves[v][k] * w).sum())).collect()).collect()
}

/// The asset's shapes as morph targets. A detail level keeps vertices of the
/// full skin, so each moves exactly as it does there.
fn targets_of(asset: &gb_rig::Asset, source: Option<&[u32]>) -> Vec<gl::Target> {
    let pick = |rows: &[[f32; 3]]| -> Vec<f32> { match source {
        None => rows.iter().flatten().copied().collect(),
        Some(s) => s.iter().flat_map(|&v| rows[v as usize]).collect(),
    } };
    asset.shapes.iter().map(|s| gl::Target { name: s.name.clone(), positions: pick(&s.moves), normals: pick(&s.normals) }).collect()
}

/// Each exported vertex's source region: the dense vertex's, or for a LOD
/// the region of the dense vertex it was kept from.
fn regions_of(asset: &gb_rig::Asset, source: Option<&[u32]>) -> Option<Vec<u16>> {
    if asset.region.len() != asset.vertex_count() { return None; }
    Some(match source {
        None => asset.region.iter().map(|&r| r as u16).collect(),
        Some(s) => s.iter().map(|&v| asset.region[v as usize] as u16).collect(),
    })
}

/// The exact geometry inputs used for exported LODs. A later explicit
/// pieces check of a kept file can recreate them without textures or export.
fn geometry_lods(asset: &Asset, recipe: &Recipe, clips: &[Clip], opts: &BuildOptions, cache: &mut Value) -> Result<(Vec<lod::Lod>, lod::Atlas)> {
    let mut locked = locked_vertices(asset);
    // Preserve only the exact triangle used by each measured fixed skin grip.
    // No extra geometry or global budget change; use the existing LOD locks.
    for tri in clips.iter().flat_map(|c| &c.skin_anchor_triangles) {
        let l = locked.get_or_insert_with(|| vec![false; asset.vertex_count()]);
        for &v in tri { if let Some(pin) = l.get_mut(v) { *pin = true; } }
    }
    // Authored weld seams survive every LOD.
    let seams = crate::connections::seam_vertices(asset, recipe);
    if !seams.is_empty() {
        let l = locked.get_or_insert_with(|| vec![false; asset.vertex_count()]);
        for v in seams { l[v] = true; }
    }
    // Shapes that are on together are looked at together as well, as they play.
    let mixed = mixes(asset, clips);
    let dense = lod::Dense { positions: &asset.positions, normals: &asset.normals, indices: &asset.indices, skin_index: &asset.skin_index, skin_weight: &asset.skin_weight,
        locked: locked.as_deref(), shapes: asset.shapes.iter().map(|s| s.moves.as_slice()).chain(mixed.iter().map(Vec::as_slice)).collect(), rings: &asset.rings };
    crate::build_cache::lods(&dense, &opts.triangles, opts.texture as u32, opts.texture_padding, opts.checks.wants("rebuild"), cache)
}

fn connection_views<'a>(asset: &'a Asset, lods: &'a [lod::Lod], dense: bool) -> Vec<crate::connections::View<'a>> {
    if dense {
        regions_of(asset, None).map(|region| crate::connections::View { name: asset.name.clone(), positions: &asset.positions, indices: &asset.indices,
            skin_index: &asset.skin_index, skin_weight: &asset.skin_weight, region, source: None }).into_iter().collect()
    } else {
        lods.iter().enumerate().filter_map(|(i, l)| regions_of(asset, Some(&l.source)).map(|region| crate::connections::View {
            name: format!("{}_LOD{i}", asset.name), positions: &l.positions, indices: &l.indices, skin_index: &l.skin_index,
            skin_weight: &l.skin_weight, region, source: Some(&l.source) })).collect()
    }
}

fn buried_review(asset: &Asset, views: &[crate::connections::View<'_>], clips: &[Clip], measure: bool) -> (Value, &'static str, u64) {
    if asset.layout.mesh_region.is_empty() { return (Value::Null, "not applicable", 0); }
    let Some(v) = views.first() else { return (Value::Null, "unavailable", 0); };
    if !measure { return (Value::Null, "not run", 0); }
    let t = std::time::Instant::now();
    (json!(crate::connections::buried(asset, v, clips)), "measured", t.elapsed().as_millis() as u64)
}

/// Dense vertices every LOD keeps: each membrane's rail anchors, on both
/// faces of the slab, so its roots stay seated however far it simplifies.
fn locked_vertices(asset: &gb_rig::Asset) -> Option<Vec<bool>> {
    let lay = &asset.layout;
    if lay.membranes.is_empty() || asset.mesh_start.len() != lay.meshes.len() { return None; }
    let mut out = vec![false; asset.vertex_count()];
    for m in &lay.membranes {
        let start = asset.mesh_start[m.mesh];
        let n = (m.columns + 1) * (m.rows + 1);
        for &k in &m.roots { for v in [start + k, start + n + k] { if v < out.len() { out[v] = true; } } }
    }
    Some(out)
}

#[cfg(test)]
mod support_metadata_tests {
    use super::*;

    #[test]
    fn export_schedule_uses_actual_copy_clock_and_keeps_source_units() {
        let source = json!({"stride":1.2,"strideUnits":"grounded recipe units per cycle","frequencyHz":2.0});
        let dispatch = json!({"supportSchedule":{"stride":1.1,"frequencyHz":1.0},
            "sourceSupportSchedule":{"clip":"source","schedule":source},
            "supportTiming":"even full-cycle copy, not replanned",
            "stabilityCriterion":"slowSupportRegion","stabilityFroude":0.03,"stabilityDynamicThreshold":0.2});
        let mut m = json!({});
        support_metadata(&json!({"dispatch":dispatch}), 0.5, &mut m);
        assert_eq!(m["supportSchedule"]["stride"], 0.55);
        assert_eq!(m["supportSchedule"]["strideUnits"], "m per cycle");
        assert_eq!(m["supportSchedule"]["frequencyHz"], 1.0);
        assert_eq!(m["sourceSupportSchedule"]["schedule"], source);
        assert_eq!(m["stabilityCriterion"], "slowSupportRegion");
        assert_eq!(m["stabilityFroude"], 0.03);

        let mut drawn = json!({});
        support_metadata(&json!({"supportSchedule":source,"dispatch":{
            "sourceSupportSchedule":{"clip":"source","schedule":source},
            "supportTiming":"drawn timing","schedule":{"wholeBody":true,
                "stability":{"criterion":"predictedCaptureRegion"}}}}), 0.5, &mut drawn);
        assert_eq!(drawn["sourceSupportSchedule"]["schedule"], source);
        assert_eq!(drawn["supportTiming"], "drawn timing");
        assert!(drawn.get("supportSchedule").is_none());
        assert!(drawn.get("stabilityCriterion").is_none());

        let mut ordinary = json!({});
        support_metadata(&json!({"dispatch":{"supportSchedule":source,
            "schedule":{"wholeBody":true,"stability":{"criterion":"predictedCaptureRegion"}}}}), 0.5, &mut ordinary);
        assert_eq!(ordinary["supportSchedule"]["stride"], 0.6);
        assert_eq!(ordinary["stabilityCriterion"], "predictedCaptureRegion");
    }
}
