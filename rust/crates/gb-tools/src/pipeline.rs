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

pub(crate) const DEFAULT_LOD_TARGETS: [usize;3] = [20000,8000,3000];

#[derive(Clone, Debug)]
pub struct BuildOptions {
    pub voxel: Option<f64>,
    pub smoothing: Option<usize>,
    pub anim: bool,
    pub clips: Option<Vec<String>>,
    pub dense: bool,
    pub triangles: Vec<usize>,
    /// Explicit CLI/MCP --lods, including if equal to the default numbers.
    /// Nondefault triangle vectors from direct Rust callers are hard limits too.
    pub lods_explicit: bool,
    pub texture: usize,
    pub texture_padding: Option<u32>,
    pub ao_rays: usize,
    pub scale: Option<Value>,
    /// How the recipe's sculpt stack runs: bounded (default), dense reference, or off.
    pub sculpt: gb_rig::SculptMode,
    /// Developer-only deterministic rebuild: bypass persistent LOD/bake reuse.
    /// Not a CLI or MCP action and never a quality measurement.
    pub uncached: bool,
}
impl Default for BuildOptions {
    fn default() -> Self {
        BuildOptions { voxel: None, smoothing: None, anim: true, clips: None, dense: false, triangles: DEFAULT_LOD_TARGETS.to_vec(), lods_explicit: false, texture: 1024, texture_padding: None, ao_rays: 32, scale: None, sculpt: gb_rig::SculptMode::Bounded, uncached: false }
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

/// Estimate the affected assembled surface's volume relative to rest for
/// isolated half/full authored stretch, not the actual posed clip or its LODs.
/// Only selected clips with nonzero baked author weight contribute a row.
pub(crate) fn stretch_volumes(asset: &Asset, clips: &[Clip]) -> Value {
    let mut rows = Vec::new();
    if clips.is_empty() { return json!(rows); }
    for (index, shape) in asset.layout.shapes.iter().enumerate() {
        let Some(stretch) = shape.stretch.as_ref() else { continue };
        let uses: Vec<_> = clips.iter().filter(|c| c.shapes.iter().any(|(i, weights)|
            *i == index && weights.iter().any(|w| *w != 0.0))).map(|c| &c.name).collect();
        if uses.is_empty() { continue; }
        let ratio = |w| gb_rig::stretch::volume_ratio(asset, &shape.name, w)
            .filter(|v| v.is_finite()).map(|v| r(v, 4));
        rows.push(json!({"shape": shape.name, "clips": uses,
            "halfRatio": ratio(0.5), "fullRatio": ratio(1.0),
            "volume": stretch.volume, "by": stretch.by,
            "source": "assembledMeshAffectedVolumeEstimate"}));
    }
    json!(rows)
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
    gb_game::lod::validate_texture_size(opts.texture)?;
    gb_game::bake::validate_ao_rays(opts.ao_rays)?;
    if let Some(padding) = opts.texture_padding {
        if opts.dense {
            return Err(gb_core::diagnostic::Diagnostic::error("build.texturePaddingDense","build","--texture-padding","Texture padding requires a textured build",
                Some(serde_json::json!({"padding":padding,"dense":true})),serde_json::json!({"dense":{"const":false}})).into());
        }
        gb_game::lod::validate_padding(opts.texture, padding)?;
    }
    Ok(())
}

pub fn build_asset(recipe: &Recipe, opts: &BuildOptions) -> Result<BuildResult> {
    build_asset_impl(recipe, opts, false)
}

fn build_asset_impl(recipe: &Recipe, opts: &BuildOptions, review_geometry: bool) -> Result<BuildResult> {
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
    // A protection is a declared operation boundary. A general before/after
    // topology/shape review is not automatic on every sculpt build.
    if !review_geometry && !j::arr(recipe.get("sculpt"),"protect").is_empty() {
        if let Some(repair) = crate::sculpt::repair(recipe, &asset, opts.voxel, opts.smoothing)? {
            asset.report["sculpt"]["repair"] = repair;
        }
    }
    let sculpt_repair_ms = t_repair.elapsed().as_millis() as u64;
    if !review_geometry && recipe.0.get("anatomy").is_some() {
        let anatomy = crate::anatomy::validate(recipe, &asset)?;
        asset.report["anatomy"] = anatomy;
    }
    // Planning and export must agree on metres even with a build-time scale override.
    let mut motion_recipe;
    let plan_recipe = if let Some(scale) = &opts.scale {
        motion_recipe = scene_recipe.clone();
        motion_recipe.0["scale"] = scale.clone();
        &motion_recipe
    } else { scene_recipe };
    let tm = std::time::Instant::now();
    let joint_table=gb_rig::joint_limits::JointTable::new(&asset,plan_recipe)?;
    let mut clips = if opts.anim { gb_motion::bake::build_clips_with_table(&asset, plan_recipe, opts.clips.as_deref(), &joint_table)? } else { vec![] };
    gb_motion::soft::adopt(&mut asset, &mut clips);
    let t_motion = tm.elapsed().as_millis() as u64;
    let stretch_measurements = if review_geometry { Value::Null } else { stretch_volumes(&asset, &clips) };
    let scale = gb_game::resolve_scale(&asset, recipe, opts.scale.as_ref())?;
    let s = scale.meters_per_unit;
    // Membranes on the unscaled skin, at rest and through every clip,
    // reported in metres.
    let voxel = opts.voxel.unwrap_or_else(|| j::f(recipe.get("clay"), "voxel", 0.008));
    let membranes = if review_geometry { Value::Null } else { crate::membranes::report(&asset, &clips, voxel, s) };
    let ground_units = asset.ground;
    // Design proportions on the delivered build itself, before export scaling.
    let rest_proportions = if review_geometry { Value::Null } else { crate::diag::proportions(&asset) };
    let joint_contract=if review_geometry { Value::Null } else { crate::behavior::limits::export_contract(&asset,&joint_table,recipe,s)? };
    gb_game::scale_asset(&mut asset, &mut clips, s);
    let skinned_bones = asset.bones.len();
    let socket_meta = gb_game::add_sockets(&mut asset, recipe, s, ground_units)?;
    let rules = crate::deformations::Rules::read(recipe, &asset, &clips, !opts.anim || opts.clips.is_some(), s, 1.)?;
    let sockets = socket_meta.sockets;
    let collision = if review_geometry { Value::Null } else { gb_game::collision_shapes(&asset, recipe) };

    let mut clip_meta = Map::new();
    let mut out_clips = vec![];
    for c in &clips {
        let rp = &c.report;
        let speed = j::f(rp, "speed", 0.0) * s;
        let explicit = rp["authoredRootMotion"] == true;
        let mut m = json!({
            "type": j::s(rp, "type").unwrap_or("action"),
            "loop": rp.get("loop") != Some(&Value::Bool(false)),
            "duration": r(c.duration, 6),
            "speed": r(speed, 4),
            "rootMotion": explicit,
            "events": rp.get("events").cloned().unwrap_or(json!([])),
        });
        if rp.get("grounded") == Some(&Value::Bool(false)) { m["grounded"] = json!(false); }
        for k in ["groundTimes", "groundAssumed", "groundIntent", "underlay", "supportIntent", "authoredRootMotion", "graded"] { if let Some(v) = rp.get(k) { m[k] = v.clone(); } }
        if rp["heading"].as_f64().is_some_and(|h| h != 0.0) { m["heading"] = rp["heading"].clone(); }
        if let Some(t) = rp.get("travel").and_then(Value::as_array) {
            m["travel"] = json!(t.iter().map(|row| { let v = j::nums(row); json!([r(v[0] * s, 6), r(v[1] * s, 6), r(v[2] * s, 6), v[3]]) }).collect::<Vec<_>>());
        }
        if let Some(t) = rp.get("travelTimes") { m["travelTimes"] = t.clone(); }
        // A graded authored blend can report alignment of its source events.
        if rp["graded"].is_object() {
            if let Some(t) = rp["dispatch"].get("supportTiming").filter(|v| !v.is_null()) { m["supportTiming"] = t.clone(); }
        }
        let out=if explicit { gb_game::meta::with_authored_root_motion(c, s)? } else { c.clone() };
        let provenance=crate::behavior::limits::clip_provenance(&asset,&out,explicit);
        if provenance.as_object().is_some_and(|p|!p.is_empty()){m["jointMotionProvenance"]=provenance;}
        clip_meta.insert(c.name.clone(), m);
        out_clips.push(out);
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
         { let mut row=json!({"name": name, "triangles": asset.indices.len() / 3, "vertices": asset.vertex_count()});
           if !asset.cover.is_empty() {row["cover"]=lod::cover_stats(&asset.cover,&asset.indices,None);}
           json!([row]) })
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
        let summary: Vec<Value> = lods.iter().enumerate().map(|(i, l)| {
            let mut row=json!({"name": format!("{name}_LOD{i}"), "triangles": l.indices.len() / 3, "vertices": l.positions.len() / 3});
            if !asset.cover.is_empty() {row["cover"]=lod::cover_stats(&asset.cover,&l.indices,Some(&l.source));}
            row
        }).collect();
        let material = if review_geometry {
            // Keep the atlas/seams and all three LODs above: they affect the actual
            // exported vertices and indices. Only the appearance is replaced.
            gl::Material::Clay { name: "Globberator Clay".into(), roughness: 0.85 }
        } else {
            let tb = std::time::Instant::now();
            let surface = bake::surfaces(&asset);
            let (host,host_vertices)=asset.cover.first().map_or((asset.indices.len(),asset.vertex_count()),|p|(p.indices.start,p.vertices.start));
            // Lower LODs share this atlas. Bake only retained cover pieces,
            // while the host receives its own shading independently.
            let shown;
            let indices=if asset.cover.is_empty() {
                asset.indices.as_slice()
            } else {
                let mut here=vec![false;asset.vertex_count()];
                for &v in &lods[0].source { here[v as usize]=true; }
                shown={
                    let mut indices=asset.indices[..host].to_vec();
                    for p in &asset.cover {
                        if p.vertices.clone().any(|v|here[v]) {indices.extend_from_slice(&asset.indices[p.indices.clone()]);}
                    }
                    indices
                };
                shown.as_slice()
            };
            let mut coat = gb_game::material::Coat::new(&asset, &surface, skinned_bones, s, ground_units)?;
            let maps = crate::build_cache::maps(&bake::DenseRef { positions: &asset.positions, normals: &asset.normals, colors: &asset.colors, indices, host, host_vertices, surface: &surface }, &lods[0], opts.texture, opts.ao_rays, 0.85, coat.as_mut(), opts.uncached, &mut bake_cache)?;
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
    let (mut layers_ms, mut connections_ms) = (0, 0);
    let (layers, connections) = if review_geometry {
        (Value::Null, Value::Null)
    } else {
        let views = connection_views(&asset, &lods_out, opts.dense);
        let t = std::time::Instant::now();
        // Only the explicitly authored layer arrangements and connections are
        // measured during publication. Implied pieces and buried skin are
        // selected visual observations, not automatic checks.
        let layers = crate::connections::layers(&asset, &views, &clips, seat);
        layers_ms = t.elapsed().as_millis() as u64;
        let t = std::time::Instant::now();
        let mut connections = crate::connections::report_scope(&asset, recipe, &views, &clips, &membranes, seat, false);
        if let Some(repair) = asset.report["sculpt"].get("repair") { crate::sculpt::annotate_connections(&mut connections, repair); }
        connections_ms = t.elapsed().as_millis() as u64;
        if let Some(v) = views.first() {
            for c in &mut clips {
                let gaps: Vec<Option<f64>> = c.report["holds"].as_array().into_iter().flatten().map(|h| crate::connections::grip_gap(&asset, v, c, h)).collect();
                for (i, g) in gaps.into_iter().enumerate() { if let Some(g) = g { c.report["holds"][i]["surfaceGapM"] = json!(r(g, 4)); } }
            }
        }
        (layers, connections)
    };
    let bone_names: Vec<String> = asset.bones.iter().map(|b| b.name.clone()).collect();
    let material_info = if opts.dense || review_geometry { json!({"vertexColors": true}) } else {
        json!({"baseColor": texture_files["basecolor"], "normal": texture_files["normal"], "orm": texture_files["orm"],
               "textureSize": opts.texture, "normalConvention": "glTF / OpenGL (+Y green)", "ormChannels": "R occlusion, G roughness, B metalness"})
    };
    // Store the real source voxel in metres for later measurements.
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
    let validation = crate::validate::validate_export_bytes(&glb, &validation_name);
    let export_ms = t_export.elapsed().as_millis() as u64;
    let expected: Vec<String> = j::arr(recipe.get("expectations"), "clips").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let names: Vec<String> = clips.iter().map(|c| c.name.clone()).collect();
    let mut report = asset.report.clone();
    if opts.dense {
        if let Some(layers) = recipe.get("material").as_object().filter(|layers| !layers.is_empty()) {
            report["materialLayersOmitted"] = json!(layers.keys().collect::<Vec<_>>());
        }
    }
    if stretch_measurements.as_array().is_some_and(|a| !a.is_empty()) { report["stretchVolumes"] = stretch_measurements; }
    if membranes.as_array().is_some_and(|a| !a.is_empty()) { report["membranes"] = membranes; }
    if connections.is_object() { report["connections"] = connections; }
    if !objects.is_null() { report["objects"] = objects; }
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
    let contract_start = std::time::Instant::now();
    let authored = authored_contracts(recipe, opts, &asset, &out_clips, &rules, &report, voxel * s, &expected, &names);
    // Retain export clip facts with the actual requested scope, not an
    // implied expectation that omitted clips were evaluated.
    report["exportChecks"] = json!({
        "missingClips": authored["requiredClips"]["missing"].as_array().cloned().unwrap_or_default(),
        "unexpectedClips": if expected.is_empty() { vec![] } else { names.iter().filter(|n| !expected.contains(n)).cloned().collect::<Vec<_>>() },
    });
    if authored.as_object().is_some_and(|a| a.len() > 1) { report["authoredContracts"] = authored; }
    report["timings"]["contracts"] = json!(contract_start.elapsed().as_millis() as u64);
    report["bytes"] = json!(glb.len());
    report["timings"]["assemble"] = json!(assemble_ms);
    report["timings"]["layers"] = json!(layers_ms);
    report["timings"]["connections"] = json!(connections_ms);
    report["timings"]["sculptRepair"] = json!(sculpt_repair_ms);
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
    let explained: u64 = ["assemble", "sculptRepair", "motion", "lod", "bake", "layers", "connections", "contracts", "export"]
        .iter().map(|k| report["timings"][*k].as_u64().unwrap_or(0)).sum();
    report["timings"]["other"] = json!(build_ms.saturating_sub(explained));
    Ok(BuildResult { glb, sidecar, report, textures, asset, clips: out_clips, lods: lods_out })
}

/// Exact author-defined requirements only. General geometry, grounding,
/// deformation and playback quality belong to the selected review views.
fn authored_contracts(recipe: &Recipe, opts: &BuildOptions, asset: &Asset, clips: &[Clip],
    rules: &crate::deformations::Rules, report: &Value, voxel_m: f64,
    expected: &[String], names: &[String]) -> Value
{
    let mut out = json!({});
    let mut violations = Vec::new();
    let mut violation = |code: &str, path: String, detail: Value| {
        violations.push(json!({"code":code,"path":path,"detail":detail}));
    };
    if !expected.is_empty() {
        let in_scope = |n: &str| opts.anim && opts.clips.as_ref().map_or_else(
            || recipe.get("motion")["include"].as_array().is_none_or(|a| a.iter().any(|v|v.as_str()==Some(n))),
            |selected| selected.iter().any(|s|s==n));
        let omitted: Vec<_> = expected.iter().filter(|n| !in_scope(n)).cloned().collect();
        let required: Vec<_> = expected.iter().filter(|n| in_scope(n)).cloned().collect();
        let missing: Vec<_> = required.iter().filter(|n| !names.contains(n)).cloned().collect();
        for name in &missing { violation("clip.required", "/expectations/clips".into(), json!({"missing":name})); }
        out["requiredClips"]=json!({"required":required,"omitted":omitted,"missing":missing});
    }
    if let Some(joints)=report["validation"].get("declaredJointMotion") {
        if joints["blocking"]==true {
            violation("joint.motionContract","/rig/constraints".into(),joints.clone());
        }
        out["jointMotion"]=joints.clone();
    }

    let holds=crate::cmd::held(report);
    if !holds.is_empty() {
        for h in &holds {
            if h["reached"]==false {
                let clip = gb_core::diagnostic::pointer(h["clip"].as_str().unwrap_or(""));
                violation("hold.unreached",format!("/motion/clips/{clip}/ops"),h.clone());
            }
        }
        out["holds"]=json!(holds);
    }
    let connections: Vec<_> = j::arr(&report["connections"],"connections").iter()
        .filter(|c| c["declared"]==true && c["membrane"]!=true).cloned().collect();
    if !connections.is_empty() {
        for c in &connections {
            if c["pass"]==false {
                violation("connection.declared",c["path"].as_str().unwrap_or("/parts").to_string(),c.clone());
            }
        }
        out["connections"]=json!(connections);
    }
    let membranes=j::arr(report,"membranes");
    if !membranes.is_empty() {
        let mut measured=vec![];
        for m in membranes {
            let path=m["path"].as_str().unwrap_or("/parts");
            // A root/rail is an authored attachment. Folding policy is
            // binding only when the author explicitly supplied it; a default
            // cannot make an aesthetic bend an invalid asset.
            let forbid_folds=recipe.0.pointer(path)
                .is_some_and(|p|p["params"]["folds"]==false);
            let mut faults:Vec<Value>=j::arr(&m["rest"],"faults").iter().filter(|f|
                f["code"]=="membrane.rootGap" || forbid_folds).cloned().collect();
            for (clip,row) in m["clips"].as_object().into_iter().flatten() {
                for f in j::arr(row,"faults").iter().filter(|f|f["code"]=="membrane.rootGap" || forbid_folds) {
                    let mut f=f.clone();
                    f["clip"]=json!(clip);
                    faults.push(f);
                }
            }
            if !faults.is_empty() {
                violation("membrane.declared",path.to_string(),json!({"name":m["name"],"faults":faults}));
            }
            measured.push(json!({"name":m["name"],"path":path,"maxRootGap":m["maxRootGap"],
                "rootGapTolerance":m["rootGapTolerance"],"explicitNoFolds":forbid_folds,"faults":faults}));
        }
        out["membranes"]=json!(measured);
    }
    if let Some(repair)=report["sculpt"].get("repair").filter(|r|r.is_object()) {
        let faults:Vec<_>=j::arr(repair,"faults").iter()
            .filter(|f|f["code"]=="sculpt.protectedMoved").collect();
        for f in &faults {
            violation("sculpt.protection",f["path"].as_str().unwrap_or("/sculpt/protect").to_string(),(*f).clone());
        }
        out["sculpt"]=json!({"faults":faults,"tolerance":repair["tolerance"]});
    }
    let required:Vec<_>=j::arr(&report["anatomy"],"checks").iter().enumerate()
        .filter(|(_,r)|r["required"]==true).collect();
    if !required.is_empty() {
        for &(i,row) in &required {
            if row["pass"]==false {
                violation("anatomy.required",format!("/anatomy/checks/{i}"),row.clone());
            }
        }
        out["anatomy"]=json!(required.into_iter().map(|(_,v)|v).collect::<Vec<_>>());
    }
    if !rules.is_empty() {
        let folds:Vec<_>=clips.iter().filter(|c|rules.has_fold(&c.name)).cloned().collect();
        let folded=if folds.is_empty(){Value::Null}else{
            crate::diag::clipping_declared(asset,&folds,15.0,6,voxel_m,rules)
        };
        let mut events=crate::diag::declared_fold_events(&folded);
        events.extend(crate::strain::find_declared(asset,clips,rules).into_iter().map(|f|f.flag));
        let measured=rules.reviewed(events.iter(),clips,|clip,kind|{
            if kind=="overlap" && rules.has_fold(&clip.name) {
                folded["clips"][&clip.name]["frames"].as_u64().map(|n|n as usize)
            } else if kind=="stretch" && rules.has_strain(&clip.name) {
                Some(clip.times.len())
            } else { None }
        });
        for row in j::arr(&measured,"rules") {
            if row["pass"]==false {
                let event=row["evidenceEvent"].as_u64().and_then(|i|j::arr(&measured,"events").get(i as usize));
                violation("deformation.declared",format!("/expectations/deformations/{}",row["index"]),
                    json!({"rule":row,"event":event}));
            }
        }
        out["deformations"]=measured;
    }
    out["violations"]=json!(violations);
    out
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
    if asset.cover.is_empty() {
        crate::build_cache::lods(&dense, &opts.triangles, opts.texture as u32, opts.texture_padding, opts.uncached, cache)
    } else {
        let hard_limit=opts.lods_explicit || opts.triangles.as_slice()!=&DEFAULT_LOD_TARGETS[..];
        crate::build_cache::cover_lods(&dense, &opts.triangles, opts.texture as u32, opts.texture_padding, opts.uncached, cache, &asset.cover, hard_limit)
    }
}

/// The exact built source views, for explicit measurements and regression tests.
pub fn connection_views<'a>(asset: &'a Asset, lods: &'a [lod::Lod], dense: bool) -> Vec<crate::connections::View<'a>> {
    if dense {
        regions_of(asset, None).map(|region| crate::connections::View { name: asset.name.clone(), positions: &asset.positions, indices: &asset.indices,
            skin_index: &asset.skin_index, skin_weight: &asset.skin_weight, region, source: None }).into_iter().collect()
    } else {
        lods.iter().enumerate().filter_map(|(i, l)| regions_of(asset, Some(&l.source)).map(|region| crate::connections::View {
            name: format!("{}_LOD{i}", asset.name), positions: &l.positions, indices: &l.indices, skin_index: &l.skin_index,
            skin_weight: &l.skin_weight, region, source: Some(&l.source) })).collect()
    }
}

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

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "build" => &[
            ("assemble", "Milliseconds for assembly, including nested field/mesh/skin timings; do not add those to assemble again."),
            ("authoredMisses", "Measured misses against authored declarations, excluding separate missedHolds and missingClips fields; omitted when none. Full measurements are in the saved report under authoredContracts."),
            ("stretchVolumes", "Per selected animated stretch: estimated affected assembled-mesh volume relative to rest at isolated authored weights 0.5 and 1. Null when unavailable; root/end fade and actual posed or LOD geometry can differ."),
            ("connectionCoverage", "Report stores declared connection coverage; implied geometry is not inspected during ordinary builds."),
            ("clayJoinFloors", "When override map is present, effective distal join fillet (floor capped by rootBlend), rootBlend and rootReach in recipe units per resolved join bone, plus explicit override marker."),
            ("finerClay", "Actual detail patch voxel and bounding box in recipe units, cell grid and sample count; requested size is rounded down by halving the base cell."),
            ("denseVertices", "Candidate contact vertices before LOD simplification using the same >50% dominant-weight rule as vertices after simplification."),
            ("notApplicable", "Contact sampling row with no grounded samples; advisory, not failure or clearance."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
