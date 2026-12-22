//! Recipe tools for the agent loop. Pure and deterministic: JSON in, JSON out.
use crate::jsfmt::to_precision;
use crate::library::load_specs;
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{diagnostic::{pointer as json_pointer_seg, Diagnostic}, json as j, math::*, Recipe, Spine};
use gb_parts::{BODY_IDS, LIMB_IDS, PART_IDS, TIP_IDS};
use gb_rig::layout;
use serde_json::{json, Map, Value};

// Status means "usable in the card's advertised recipe slot", not merely
// "has evaluable geometry".
pub(crate) fn catalog_generator(spec: &Value) -> &'static str {
    let id = j::s(spec, "id").unwrap_or("");
    match j::s(&spec["attach"], "kind") {
        Some("surface" | "tip") if gb_parts::library::exists(id) => "implemented",
        Some("core") if BODY_IDS.contains(&id) => "implemented",
        Some("limb") if LIMB_IDS.contains(&id) => "implemented",
        _ => "pending",
    }
}

fn sorted(ids: &[&str]) -> Vec<String> { let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect(); v.sort(); v }

pub fn generator_list() -> Value {
    json!({"body": sorted(BODY_IDS), "limb": sorted(LIMB_IDS), "tip": sorted(TIP_IDS), "part": sorted(PART_IDS)})
}

fn words(v: &Value) -> Vec<String> {
    let s = match v { Value::String(s) => s.clone(), Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(","), Value::Null => String::new(), other => other.to_string() };
    s.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// JS String.localeCompare for ASCII ids (case-insensitive first, then case).
fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

pub fn search_parts(term: &str, category: Option<&str>, host: Option<&str>, limit: usize) -> Result<Value> {
    search_matching(term,category,host,limit,None,None)
}

pub fn search_matching(term:&str, category:Option<&str>, host:Option<&str>, limit:usize, socket:Option<&str>, role:Option<&str>) -> Result<Value> {
    let specs = load_specs()?;
    let q = words(&json!(term));
    let mut hits: Vec<(f64, String, Value)> = vec![];
    for s in &specs {
        let sockets = crate::evidence::sockets(s);
        if socket.is_some_and(|k| !sockets.contains(&k)) { continue; }
        if role.is_some() && j::s(&s["motion"],"role") != role { continue; }
        if category.is_some() && j::s(s, "category") != category { continue; }
        let attach = s.get("attach").cloned().unwrap_or(Value::Null);
        if host.is_some() && j::s(&attach, "host") != host { continue; }
        let fields = [
            (words(&s["id"]), 5.0), (words(&s["search_terms"]), 4.0), (words(&s["summary"]), 2.0), (words(&s["function"]), 2.0),
            (words(&s["category"]), 1.0), (words(&s["capability"]), 2.0), (words(&attach["host"]), 1.0), (words(&s["purpose"]), 1.0),
        ];
        let mut score = 0.0;
        for w in &q {
            for (ws, weight) in &fields {
                if ws.contains(w) { score += weight; }
                else if ws.iter().any(|x| x.starts_with(w.as_str()) || (w.len() > 3 && x.contains(w.as_str()))) { score += weight / 2.0; }
            }
        }
        if q.is_empty() || score > 0.0 {
            let id = j::s(s, "id").unwrap_or("").to_string();
            let att = match (j::s(&attach, "kind"), attach.get("host")) {
                (Some(k), Some(h)) if !k.is_empty() => json!(format!("{k} on {}", h.as_str().map(String::from).unwrap_or_else(|| h.to_string()))),
                _ => Value::Null,
            };
            hits.push((score, id.clone(), json!({
                "id": id, "score": score, "summary": s.get("summary").cloned().unwrap_or(Value::Null), "category": s.get("category").cloned().unwrap_or(Value::Null),
                "function": s.get("function").cloned().unwrap_or(Value::Null), "attach": att,
                "generator": catalog_generator(s), "declaredSockets":crate::evidence::sockets(s), "role":s["motion"]["role"],
            })));
        }
    }
    hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then_with(|| locale_cmp(&a.1, &b.1)));
    let count = hits.len();
    Ok(json!({"term": term, "count": count, "results": hits.into_iter().take(limit).map(|h| h.2).collect::<Vec<_>>()}))
}

/// The smallest runnable construction examples. Each one is an `apply` ops
/// list for a fresh blank (`new --template blank`) and builds on its own.
pub fn describe_examples() -> Value {
    json!({
        "use": "Save one example's ops as OPS.json, then: new --template blank --out base.json; apply base.json OPS.json --out next.json; render next.json --views side,top --out views",
        "examples": [
            {"id": "limb_chain",
             "summary": "A mirrored two-segment chain limb mounted on the trunk's side: bones fin_0, fin_1 and fin_end on each side.",
             "fields": "describe --part chain",
             "bones": ["fin_0_L", "fin_1_L", "fin_end_L", "fin_0_R", "fin_1_R", "fin_end_R"],
             "ops": [{"op": "add", "to": "limbs", "item": {
                 "uid": "fin", "generator": "chain", "role": "fin",
                 "mount": {"bind": ["r0", "r1", 0.6], "theta": -10, "depth": 0.9},
                 "segments": [[0.12, -0.03, 0.0], [0.1, -0.02, -0.03]],
                 "radii": [0.035, 0.025, 0.012]}}]},
            {"id": "primitive_chain",
             "summary": "A jointed primitive part on top of the trunk: one cone along a three-joint chain, bones sail, sail_1 and sail_end.",
             "fields": "describe --part prims",
             "bones": ["sail", "sail_1", "sail_end"],
             "ops": [{"op": "add", "to": "parts", "item": {
                 "uid": "sail", "part": "prims",
                 "mount": {"bind": ["r0", "r1", 0.5], "theta": 90, "depth": 0.15},
                 "params": {"chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]],
                            "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}}]},
            {"id": "spine_mount",
             "summary": "A single blob placed with a spine mount: bind picks the point between two stations, theta the angle around the trunk (0 side, 90 top, -90 belly) and depth the fraction of the local radius.",
             "fields": "describe --part blob",
             "bones": [],
             "ops": [{"op": "add", "to": "parts", "item": {
                 "uid": "hump", "part": "blob",
                 "mount": {"bind": ["r0", "r1", 0.4], "theta": 90, "depth": 0.8},
                 "params": {"radii": [0.08, 0.06, 0.12]}}}]}
        ]
    })
}

/// Cards for the built-in generators, which are not in the part library.
fn generator_card(id: &str) -> Option<Value> {
    let placement = json!({
        "on": "a host part uid (offset direction is the normal), else the spine",
        "mount": "on the spine: {bind: [station, station, t], theta, depth}",
        "onLimb, at, theta": "on a limb: at 0..1 along the chain, theta around it",
        "mirror": "true makes a pair from a spine-mounted part (parts on a host part mirror by default)",
    });
    let rotation = "pitch, yaw, roll in degrees, applied roll first, then pitch, then yaw. Positive pitch tips the forward (+z) end up; positive yaw turns forward toward outward (+x); positive roll tips the top (+y) inward.";
    Some(match id {
        "prims" => json!({
            "id": "prims", "generator": "built-in",
            "summary": "A part built from shapes listed in the recipe, with an optional bone chain: any feature the library lacks (horns, crests, upright ears, antennae, fins, spikes).",
            "frame": "Part frame at the mount: x outward (for the left instance; mirrored for the right), y up, z forward. All coordinates are creature units in this frame.",
            "placement": placement,
            "params": {
                "offset": "[x, y, z]: moves the part frame from the mount",
                "pitch, yaw, roll": rotation,
                "blend": "smooth-union radius with the host (default 0.03); larger merges more",
                "tone": "albedo 0..1 (0.55 is default clay; low is dark)",
                "tag": "label for the shapes (default the uid)",
                "chain": "[[x, y, z], ...] joints, two or more: bones uid, uid_1, ..., uid_end, parented to the host bone. Shapes without `bone` are weighted smoothly along it",
                "shapes": "the shape list (below); at least one",
                "dynamics": "spring chain on the bones: freq, damping, inertia, drag, stiffen, maxDeg, gravity",
                "contacts": "{name: [x, y, z]}: ground contact points",
                "cap": "motion capability: look, flop, flap, sway, paddle",
                "rootReach, pivot (on the part, beside params)": "as on a limb (describe --part chain): how far along its first bone the part blends into its host, and \"mount\" to keep its root joint where authored",
                "size": "uniform scale (or `span` on the part: greatest span as a multiple of the host's thickness)",
            },
            "shapes": {
                "ellipsoid": "center [x,y,z], radii [rx,ry,rz], optional pitch/yaw/roll (same convention)",
                "cone": "a [x,y,z], b [x,y,z], r [r_a, r_b]: a rounded cone from a to b",
                "loft": "rings [[x, y, z, width, thickness], ...] (two or more), width along `across` (default [1,0,0])",
                "mesh": "an imported model: mesh (data written by `globberator import FILE.glb|FILE.obj --out SHAPE.json`), optional center [x,y,z], size (scale), pitch/yaw/roll. By default a closed mesh fuses into the clay; keep: true leaves its surface as it is, and accepts open meshes",
                "every shape": "optional blend, tone, subtract (true cuts it away), bone (index into chain: binds rigidly to that bone)",
            },
            "errors": "Unknown keys and malformed vectors are errors, never ignored.",
            "check": "render RECIPE --views part:UID frames the part; diagnostics.partFits reports its size and seat; restFusion flags it if it lies on its host beyond its root.",
            "source": "crates/gb-parts/src/prims.rs",
        }),
        "volume" => json!({"id": "volume", "generator": "built-in",
            "summary": "A broad mass swept along a smooth path through two or more anchors: a belly, a muscle belly, a girdle, a swept profile along an authored branch, a ridge, or (subtract) a groove. It adds clay only, never bones.",
            "placement": {"mirror": "true builds a pair; anchors then take each side's suffix and mirror locally", "anchors": "laid out after every joint: joints, stations, sockets or earlier surfaces"},
            "params": {
                "anchors": "[ANCHOR, ANCHOR, ...]: the path, end to end; the first anchor's frame sets out (x) and up (y)",
                "shape": "swept (ends as profiled) or fusiform (a spindle: thin at both ends)",
                "width, depth": "half-width (out/in) and half-depth (up/down) in recipe units: a number or [[t, radius], ...] sampled along the path (t from 0 to 1), linear between samples",
                "taper": "radius scale at the far end, from 1 at the start (default 1)",
                "bulge": "[{at, spread, amount, toward: up | down | out | in}]: a smooth swelling of one side of the section",
                "blend": "fillet radius into the clay before it (default 0)",
                "order": "operation order among late features (lower first, where dependencies allow)",
                "region": "export region name (default the uid with its side); vertices carry it in _REGION",
                "tone": "albedo 0..1", "subtract": "true carves the volume out (a groove)",
                "samples": "rings along the path (default 24)", "caps": "round the ends (default true)",
            },
            "skin": "each point takes the weights of its two nearest anchors along the path, blended by position",
            "errors": "Fewer than two anchors, an unknown key, a bad shape, profile or bulge fails at its pointer (recipe.invalidField, recipe.unknownField); two coincident consecutive anchors fail at the second (volume.collapsedPath); anchors fail like a membrane's.",
            "check": "a width or depth under the clay voxel warns at its pointer (volume.belowResolution)",
            "source": "crates/gb-rig/src/features.rs, crates/gb-rig/src/anchor.rs",
        }),
        "membrane" => json!({"id": "membrane", "generator": "built-in",
            "summary": "A thin skin spanned between two ordered rails of anchors (webbing between digits, a wing or fin membrane, a frill), kept as its own mesh so voxel fusion cannot erase it.",
            "placement": {"mirror": "true builds a pair; anchors then take each side's suffix", "anchors": "laid out after every joint, so they can name authored joints, sockets, stations or earlier surfaces"},
            "params": {
                "rails": "[[ANCHOR, ANCHOR, ...], [ANCHOR, ANCHOR, ...]]: rail A and rail B, each two or more anchors, both running root to tip",
                "anchor": "{joint | station | socket | surface: NAME, at: [x, y, z] local offset, side: L | R | center}; a surface anchor projects `from` (another anchor) onto that part, limb, tree or body",
                "thickness": "slab thickness in recipe units (default 0.004)",
                "edge": "thickness at the two free edges that join the rails' ends (default thickness)",
                "columns, rows": "patch grid steps along the rails (default 12) and across them (default 6)",
                "billow": "bows the middle of each span along the patch normal, as a fraction of the span (default 0)",
                "tone": "albedo 0..1",
                "support": "0..1 share of the middle row's skin given to the bone both rails descend from, falling to 0 on each rail (default 0.75); it keeps the free edge from bowing when the rails turn opposite ways",
            },
            "skin": "each grid point blends its two rail points' weights across the patch, sharing up to `support` with the rails' nearest common bone mid-span; a rail point blends its neighbouring anchors' bones along the rail",
            "errors": "Rails that cross, a face that turns over or a span shorter than twice the thickness at rest fail at /parts/N/params/rails (membrane.crossedRails, membrane.invertedFace, membrane.collapsedSpan). An unknown or ambiguous anchor fails at its pointer (rig.unknownAnchor, rig.ambiguousAnchor).",
            "check": "the build report's membranes lists each membrane's roots, root gap, free-edge bow and faults at rest and at sampled clip poses; check fails its membranes gate on any fault; exported vertices carry their region in _REGION",
            "source": "crates/gb-parts/src/membrane.rs, crates/gb-rig/src/anchor.rs",
        }),
        "blob" => json!({"id": "blob", "generator": "built-in", "summary": "One ellipsoid at a mount or on a host part (blockout volume).",
            "frame": "x outward, y up, z forward at the mount", "placement": placement,
            "params": {"offset": "[x,y,z]", "radii": "[rx, ry, rz]", "pitch, yaw": rotation, "blend": "default 0.04", "tone": "albedo 0..1", "tag": "label", "bone": "bone to bind to (default the host)"},
            "source": "crates/gb-parts/src/blob.rs"}),
        "profile_head" => json!({"id": "profile_head", "generator": "built-in", "summary": "A head traced from side-view contours and a breadth function, with eyes and nose inset.",
            "params": {"trace": "contours in trace units (image x rearward, y downward); trace.scale pixels make one creature unit; trace.origin lands on the mount",
                "sections, roundness, crease, bumps": "breadth along the profile", "features": "eyes and nose", "size": "uniform scale", "pitch": "degrees", "blend": "default 0.03"},
            "placement": placement, "source": "crates/gb-parts/src/head.rs"}),
        "drop_ear" => json!({"id": "drop_ear", "generator": "built-in", "summary": "A pendant ear: a thin folded flap hung from a pivot on a profile_head.",
            "params": {"levels": "[y, frontX, rearX, distanceFromMidline, thickness] in the host head's trace space", "extraLevels": "more y levels", "pivot": "root bone position", "rest": "rest pose",
                "clearance": "gap kept from the head (default 0.006; false to skip)", "foldScale, trailingCurl, billowScale": "fold shape multipliers", "tone": "albedo"},
            "placement": {"on": "the profile_head uid"}, "source": "crates/gb-parts/src/ear.rs"}),
        "chain" => json!({"id": "chain", "generator": "built-in", "summary": "A jointed limb (leg, arm, wing, fin, tail): one bone and one rounded cone per segment, plus a terminal bone and optional tip.",
            "frame": "limb frame at the mount: x outward (mirrored for the right side), y up, z forward",
            "params": {
                "uid, role": "the limb's id and what it does (foreleg, hindleg, arm, wing, fin, tail ...)",
                "mount": "{bind: [station, station, t], theta, depth} on the spine",
                "rootOffset": "Optional [x,y,z] in recipe units from the mount, X outward. Moves the whole limb, tip and attachments.",
                "segments": "[[x, y, z], ...] joint-to-joint offsets in the limb frame", "joints": "segment names", "terminal": "end bone name",
                "radii": "radius at each joint", "scale": "uniform scale", "blend": "blend between segments (default 0)",
                "rootBlend": "blend radius where the limb meets the body (units, default 0.05)",
                "surface": "joined (root blend), continuous (full host blend), or independent (separate shell with its own weights). On a limb or part beside uid. See describe --skin.",
                "rootReach": "how far along the first bone the limb blends into the body, in its lengths (default 1/3). Widen it where the upper limb is enclosed in the body (a quadruped's upper arm and thigh, a bird's thigh, a flipper to the wrist); past it the limb keeps a two-voxel seam from the body",
                "girdle": "[x, y, z]: adds a bone inside the body (a shoulder blade) from this offset of the mount down to the limb's root joint. It carries the root joint and the skin over it, and swings fore and aft with the limb. Give it skin with skin.paint (describe --skin)",
                "girdleFollow": "share of the limb's fore-and-aft swing the girdle takes (default 0.3)",
                "pivot": "\"mount\" keeps the authored root joint; otherwise it is moved across the bone to the point that keeps the bent skin's volume (report.pivots)",
                "tip": "the end: a library foot, hand or hoof id, paw_digitigrade, prims (your own shapes and contacts), or a preset sized from the limb's end radius: cap, hoof, foot, pad, claw, bird_foot ({part: hoof, params: {size: 1.2}}). By default a library tip's socket matches the limb end as built; tip.fit {length, width} (fractions of the limb's length and its end's width) states the anatomy and the scale is solved, and diagnostics.partFits says how far the socket then differs. tip.contactMode tipMesh samples the tip's rest clay for ground contacts, anatomical uses the card's heel, sole and toe (docs/native-tip-rig.md)",
                "shapes": "the prims shape list in the limb frame instead of round cones (describe --part prims). Shapes without bone are weighted along the chain; bone N binds one rigidly to the Nth bone, the last being the terminal that plants flat. A flipper is a short chain buried in the body wall with a broad blade on the terminal bone, not a leg with a paddle on the end",
                "stance": "foot roll: plantigrade, digitigrade, unguligrade or point (the tip sets it by default)",
                "bendLimits, family": "per inner joint limits, or a library joint family; the rom sweep bends a limited joint between its limits",
                "dynamics": "spring chain (freq, damping, inertia, drag, stiffen, maxDeg, gravity). Tails follow through by default; false turns it off. Clip reports list each chain's peak deflection under secondary",
                "motion": "motion role overrides"},
            "check": "rom RECIPE --joints BONE shows each joint bent, side-bent and twisted; render RECIPE --bone BONE shows the skin a bone owns",
            "source": "crates/gb-parts/src/limb.rs"}),
        _ => return None,
    })
}

/// The weight-painting format (`skin.paint` in a recipe).
pub fn describe_skin() -> Value {
    json!({
        "rig.pivots": "Exact bone names mapped to absolute [x,y,z] in ungrounded recipe units. Use rig edit --mode pivot to move a joint without reshaping the clay.",
        "skin.diffusion": "Optional mesh-edge diffusion from primitive ownership. iterations 1..256, strength and anchor 0..1. Use regions with exact bone names for local overrides. See docs/rig-controls.md.",
        "summary": "skin.paint: brush strokes applied in order to the automatic skin weights, the way a rigger paints weights. Each stroke acts in a region measured in a bone's own frame, so it stays on the same anatomy when the model changes. A stroke naming a bone without its side suffix (fore_upper) paints both sides, mirrored.",
        "surface": "On a limb or part beside uid, joined (default) uses the root blend, continuous makes a boned appendage blend into its host throughout, independent builds a separate shell per side with no automatic weight sharing. Children inherit the shell. Seat independent surfaces at the host so they stay attached. See docs/rig-controls.md.",
        "example": {"skin": {"paint": [
            {"op": "set", "bone": "fore_girdle", "value": 0.6, "region": {"along": [-0.1, 1.0], "within": 0.45, "edge": 0.4}},
            {"op": "limit", "bone": "hind_lower", "region": {"along": [0.0, 1.2], "within": 1.0}},
            {"op": "smooth", "region": {"bone": "fore_upper", "along": [-0.4, 1.1], "within": 1.5}, "iterations": 40, "strength": 0.7}]}},
        "ops": {
            "set": "blend bone's weight toward value (0..1)", "add": "add value to bone's weight (negative removes)", "scale": "multiply bone's weight by value",
            "exclude": "remove bone from this region, proportionally increasing other weights. Give a fallback bone in to for vertices with no other influence. Apply after smoothing.",
            "transfer": "move bone's weight to `to` (all of it, or `value` of it)", "limit": "bone keeps weight only inside the region",
            "smooth": "average every weight with its surface neighbours, `iterations` times (default 4) at `strength` (default 0.5): softens a seam that tears"},
        "region": {
            "dominant": "only affect vertices currently led by this bone, resolved per side before the stroke",
            "bone": "the bone whose frame measures the region (default the stroke's bone)",
            "along": "[from, to] along the bone: 0 at its head, 1 at its tail (its first child's head)",
            "within": "distance from the bone's segment, in bone lengths",
            "side": "in (toward the midline), out, front, back, up or down: the half around the bone facing that way",
            "edge": "soft edge width, in bone lengths (default 0.1)",
            "omitted": "no region paints everywhere"},
        "after": "Every vertex is renormalised to sum to 1 and keeps its 4 largest weights. report.paint lists each stroke and the vertices it reached.",
        "check": "render RECIPE --views side,three_quarter --bone BONE shows the skin a bone owns (blue none, red all); rom RECIPE --joints BONE shows what the paint does to the joint's bends. Paint the joints the rom flags name; smooth a torn seam, limit a bone that pulls skin it should not, transfer skin to the bone that should carry it.",
        "errors": "Unknown keys, ops, sides and bones are errors.",
        "source": "crates/gb-rig/src/paint.rs"})
}

pub fn describe_part(id: &str) -> Result<Value> {
    if let Some(card) = generator_card(id) { return Ok(card); }
    let specs = load_specs()?;
    let Some(s) = specs.iter().find(|x| j::s(x, "id") == Some(id)) else {
        let near: Vec<String> = search_parts(id, None, None, 5)?["results"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
        bail!("no part \"{id}\". Closest ids: {}", near.join(", "));
    };
    let g = |k: &str| s.get(k).cloned().unwrap_or(Value::Null);
    let mut controls = Map::new();
    if let Some(c) = s.get("controls").and_then(Value::as_object) {
        for (k, v) in c {
            let mut o = Map::new();
            for f in ["min", "max", "default", "changes"] { if let Some(x) = v.get(f) { o.insert(f.into(), x.clone()); } }
            controls.insert(k.clone(), Value::Object(o));
        }
    }
    let card = g("spec_card");
    let placement = json!({
        "surface parts": "seated on the clay surface along the mount normal, sunk by the family's root depth. Mount on the spine (mount), on a part (on + offset, whose direction is the normal) or on a limb (onLimb + at 0..1 along the chain + theta)",
        "size": "params.size, or span on the part: its greatest span as a multiple of the host's thickness there (span 0.9 = 0.9 of the head's depth)",
        "tips": "tip: {part: ID} seats on the chain end (describe --part chain, tip)",
        "adapt": "the library is locked: adapt a part with its controls, scale, tip.fit or a prims shape, never by editing library files",
        "check": "render RECIPE --views part:UID frames it; diagnostics.partFits gives its size, span, root, seat shift and shape ratios against the design ranges, with the fix for an extreme ratio. The close-up and the reference decide: a part right in every number can still be the wrong part"});
    Ok(json!({
        "id": id,
        "generator": catalog_generator(s), "declaredSockets":crate::evidence::sockets(s), "role":s["motion"]["role"],
        "summary": g("summary"), "purpose": g("purpose"), "category": g("category"), "function": g("function"),
        "construction": g("construction"), "attach": g("attach"), "controls": controls,
        "motion": g("motion"), "hinges": g("hinges"), "chain": g("chain"),
        "fit": g("fit"), "closest": g("closest"), "differs": g("differs"), "limits": g("limits"),
        "rest_pose": card.get("rest_pose").cloned().unwrap_or(Value::Null),
        "proportions": card.get("default_proportions").cloned().unwrap_or(json!([])),
        "placement": placement,
    }))
}

fn r4(v: f64) -> f64 { round_dp(v, 4) }

pub fn describe_recipe(recipe: &Recipe) -> Result<Value> {
    let lay = layout(recipe)?;
    let Some(spine) = &lay.spine else {
        return Ok(json!({"name":recipe.name(),"body":recipe.get("body"),"sockets":lay.sockets.iter().map(|s|json!({"id":s.name,"owner":s.owner,"point":s.point,"normal":s.normal})).collect::<Vec<_>>(),"items":[recipe.limbs(),recipe.parts()]}))
    };
    let u_for = |bind: &Value| -> Result<f64> {
        let a = spine.arc_of(bind[0].as_str().unwrap_or(""))?;
        let b = spine.arc_of(bind[1].as_str().unwrap_or(""))?;
        Ok(r4((a + (b - a) * bind[2].as_f64().unwrap_or(0.0)) / spine.length()))
    };
    let mut items = vec![];
    for l in recipe.limbs() {
        let uid = j::s(l, "uid").unwrap();
        items.push(json!({
            "uid": uid, "kind": "limb", "role": l.get("role").cloned().unwrap_or(Value::Null), "mirror": l.get("mirror") != Some(&Value::Bool(false)),
            "mount": l["mount"], "u": if l["mount"]["bind"].is_array() { json!(u_for(&l["mount"]["bind"])?) } else { Value::Null }, "tip": l.get("tip").and_then(|t| t.get("part")).cloned().unwrap_or(Value::Null),
            "bones": lay.limbs.iter().filter(|(_, e)| e.uid == uid).flat_map(|(_, e)| e.bones.clone()).collect::<Vec<_>>(),
        }));
    }
    for p in recipe.parts() {
        let uid = j::s(p, "uid").unwrap();
        let pe = lay.parts.iter().find(|e| e.uid == uid);
        items.push(json!({
            "uid": uid, "kind": "part", "part": p["part"], "on": p.get("on").cloned().unwrap_or(Value::Null),
            "mount": p.get("mount").cloned().unwrap_or(Value::Null), "u": match p.get("mount").filter(|m| m["bind"].is_array()) { Some(m) => json!(u_for(&m["bind"])?), None => Value::Null },
            "origin": pe.map(|e| json!(e.origin.map(r4))).unwrap_or(Value::Null), "bone": pe.map(|e| json!(e.bone)).unwrap_or(Value::Null),
        }));
    }
    let mut stations = vec![];
    for s in j::arr(&recipe.0, "spine") {
        let mut o = s.as_object().cloned().unwrap_or_default();
        o.insert("u".into(), json!(r4(spine.arc_of(j::s(s, "id").unwrap_or(""))? / spine.length())));
        stations.push(Value::Object(o));
    }
    Ok(json!({
        "name": recipe.get("name"), "scale": recipe.0.get("scale").cloned().unwrap_or(Value::Null),
        "spine": stations, "frames": crate::spine_report::frames(recipe, spine)?, "rig": recipe.get("rig").get("spine").cloned().unwrap_or(json!([])),
        "body": recipe.get("body").get("part").cloned().unwrap_or(Value::Null),
        "items": items, "bones": lay.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
        "primitives": lay.primitives.len(),
        "clips": recipe.get("expectations").get("clips").cloned().unwrap_or(json!([])),
        "generators": generator_list(),
    }))
}

/// Template `new` writes when none is named. The blank template selects no
/// clips (`motion.include: []`), so a new project carries no assumed motion.
pub const DEFAULT_TEMPLATE: &str = "blank";

pub fn new_recipe(name: &str, template: &str) -> Result<Value> {
    let text = match template {
        "blank" => include_str!("../templates/blank.json"),
        "quadruped" => bail!(
            "template \"quadruped\" was removed; start with `new --template blank` (default) and author the target anatomy, or inspect an opt-in showcase under rust/examples/"
        ),
        other => bail!("unknown template {other}; have blank (use `new --template blank`)"),
    };
    let mut v: Value = serde_json::from_str(text)?;
    v["name"] = json!(name);
    Ok(v)
}

/// Internal legacy quadruped fixture used only by regression tests and catalog
/// host checks. Not a public starter template.
#[doc(hidden)]
pub fn legacy_quadruped_fixture(name: &str) -> Value {
    let mut v: Value = serde_json::from_str(include_str!("../tests/fixtures/legacy/quadruped.recipe.json"))
        .expect("valid legacy quadruped fixture");
    v["name"] = json!(name);
    v
}

fn find_item<'a>(r: &'a mut Value, uid: &str) -> Result<(&'static str, usize)> {
    for key in ["limbs", "parts"] {
        if let Some(i) = r.get(key).and_then(Value::as_array).and_then(|a| a.iter().position(|x| j::s(x, "uid") == Some(uid))) { return Ok((key, i)); }
    }
    if let Some(i) = r.get("spine").and_then(Value::as_array).and_then(|a| a.iter().position(|x| j::s(x, "id") == Some(uid))) { return Ok(("spine", i)); }
    bail!("no limb, part or spine station with uid \"{uid}\"")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    /// Literal object key from a segment array; never coerced to an array index.
    Field(String),
    /// Explicit array index from an integer in a segment array.
    Index(usize),
    /// String token from a JSON Pointer or dot-path; resolved against the container
    /// (object key when traversing an Object, canonical RFC 6901 index when traversing an Array).
    Token(String),
}

impl Seg {
    fn as_str(&self) -> Option<&str> {
        match self {
            Seg::Field(s) | Seg::Token(s) => Some(s.as_str()),
            Seg::Index(_) => None,
        }
    }
}

/// RFC 6901 array index: `"0"` or `[1-9][0-9]*` (rejects leading zeroes like `"01"`).
fn canonical_index(s: &str) -> Option<usize> {
    if s == "0" { return Some(0); }
    let b = s.as_bytes();
    if b.is_empty() || !(b'1'..=b'9').contains(&b[0]) || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    s.parse().ok()
}

/// Single-pass RFC 6901 token unescaping (`~1` -> `/`, `~0` -> `~`, rejects invalid `~` escapes).
fn unescape_pointer_token(raw: &str) -> Result<String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            match chars.next() {
                Some('0') => out.push('~'),
                Some('1') => out.push('/'),
                Some(other) => bail!("invalid JSON Pointer escape '~{other}' in token {raw:?}; use ~0 for '~' and ~1 for '/'"),
                None => bail!("trailing '~' in JSON Pointer token {raw:?}; use ~0 for '~' and ~1 for '/'"),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// Parse an `apply` path into segments. Accepts:
/// - RFC 6901 JSON Pointer strings starting with `/` (dots stay literal, `~1` -> `/`, `~0` -> `~`)
/// - Explicit segment arrays (`["motion", "clips", "canter", "overlay", "bone:tail_1.rotation"]`)
/// - Legacy dot-paths, where `\.` escapes a literal dot and `\\` escapes a backslash.
/// Returns `(segs, is_dot_path)` where `is_dot_path` stays `true` for all dot-path strings
/// (even when earlier segments contain escapes) so dotted-key splits are always checked.
fn parse_path(v: &Value) -> Result<(Vec<Seg>, bool)> {
    match v {
        Value::Array(items) => {
            ensure!(!items.is_empty(), "path array must not be empty");
            let mut segs = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(s) => segs.push(Seg::Field(s.clone())),
                    Value::Number(n) => segs.push(Seg::Index(n.as_u64().ok_or_else(|| anyhow!("path array index must be a non-negative integer"))? as usize)),
                    _ => bail!("path array entries must be strings or non-negative integers"),
                }
            }
            Ok((segs, false))
        }
        Value::String(s) if s.starts_with('/') => {
            ensure!(s.len() > 1, "JSON Pointer path must not be empty");
            let mut segs = vec![];
            for raw in s[1..].split('/') {
                segs.push(Seg::Token(unescape_pointer_token(raw)?));
            }
            Ok((segs, false))
        }
        Value::String(p) => {
            let mut segs = vec![];
            let mut cur = String::new();
            let mut chars = p.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some('.') => cur.push('.'),
                        Some('\\') => cur.push('\\'),
                        Some(other) => { cur.push('\\'); cur.push(other); }
                        None => cur.push('\\'),
                    },
                    '.' => {
                        if !cur.is_empty() { segs.push(Seg::Token(std::mem::take(&mut cur))); }
                    }
                    _ => cur.push(c),
                }
            }
            if !cur.is_empty() { segs.push(Seg::Token(cur)); }
            ensure!(!segs.is_empty(), "path must not be empty");
            Ok((segs, true))
        }
        _ => bail!("needs a path (JSON Pointer \"/...\", dot-path string, or segment array)"),
    }
}

fn format_pointer(prefix: Option<(&str, usize)>, segs: &[Seg]) -> String {
    let mut out = String::new();
    if let Some((list, idx)) = prefix {
        out.push('/');
        out.push_str(list);
        out.push('/');
        out.push_str(&idx.to_string());
    }
    for k in segs {
        out.push('/');
        match k {
            Seg::Field(n) | Seg::Token(n) => out.push_str(&json_pointer_seg(n)),
            Seg::Index(i) => out.push_str(&i.to_string()),
        }
    }
    out
}

/// Prevent legacy dot-paths from silently splitting a literal dotted key
/// (such as `bone:tail_1.rotation` inside `overlay` or `tracks`) into a nested sub-object,
/// even if earlier segments used escapes or a stray nested key already exists.
fn guard_dotted_key(target: &Value, prefix: Option<(&str, usize)>, segs: &[Seg]) -> Result<()> {
    let mut cur: Option<&Value> = Some(target);
    for i in 0..segs.len() {
        let k = &segs[i];
        if let (Some(a), Some(b)) = (k.as_str(), segs.get(i + 1).and_then(Seg::as_str)) {
            let joined = format!("{a}.{b}");
            let mut suggested = segs[..i].to_vec();
            suggested.push(Seg::Token(joined.clone()));
            suggested.extend_from_slice(&segs[i + 2..]);
            let ptr = format_pointer(prefix, &suggested);
            let obj = cur.and_then(Value::as_object);
            if obj.is_some_and(|o| o.contains_key(&joined)) {
                bail!("dot-path split existing literal key {joined:?}; use JSON Pointer {ptr:?}, an escaped dot, or a path array instead");
            }
            let prev = i.checked_sub(1).and_then(|j| segs[j].as_str());
            let in_track_map = matches!(prev, Some("overlay" | "tracks"));
            let looks_like_track = a.starts_with("bone:") || matches!(b, "rotation" | "translation" | "hand" | "weight" | "swivel");
            if in_track_map && looks_like_track {
                bail!("dot-path split track key {joined:?} inside {prev:?}; use JSON Pointer {ptr:?}, an escaped dot, or a path array instead", prev = prev.unwrap_or(""));
            }
        }
        cur = cur.and_then(|v| match (v, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get(n),
            (Value::Array(a), Seg::Index(ix)) => a.get(*ix),
            (Value::Array(a), Seg::Token(s)) => canonical_index(s).and_then(|ix| a.get(ix)),
            _ => None,
        });
    }
    Ok(())
}

fn get_at<'a>(v: &'a Value, segs: &[Seg]) -> Option<&'a Value> {
    let mut o = v;
    for k in segs {
        o = match (o, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get(n)?,
            (Value::Array(a), Seg::Index(i)) => a.get(*i)?,
            (Value::Array(a), Seg::Token(s)) => a.get(canonical_index(s)?)?,
            _ => return None,
        };
    }
    Some(o)
}

/// Schema-guided container creation for a missing intermediate parent.
/// When `next_seg` is an explicit `Seg::Index` or `Seg::Field`, the container kind is unambiguous.
/// When `next_seg` is a string `Seg::Token` that looks like a canonical array index (e.g. `"0"`),
/// resolve known recipe map vs. array paths and reject ambiguous unknown missing parents instead
/// of silently creating the wrong container shape.
fn fresh_container(prefix: Option<(&str, usize)>, parent_segs: &[Seg], next_seg: Option<&Seg>) -> Result<Value> {
    match next_seg {
        Some(Seg::Index(_)) => Ok(json!([])),
        Some(Seg::Field(_)) => Ok(json!({})),
        Some(Seg::Token(s)) if canonical_index(s).is_some() => {
            let names: Vec<Option<&str>> = prefix.map(|(l, _)| vec![Some(l), None]).unwrap_or_default()
                .into_iter().chain(parent_segs.iter().map(Seg::as_str)).collect();
            let last = names.last().copied().flatten();
            let prev = names.len().checked_sub(2).and_then(|i| names[i]);
            let is_known_map = matches!(
                (prev, last),
                (Some("motion"), Some("clips"))
                    | (_, Some("overlay" | "tracks" | "offsets" | "landmarks" | "ratios"))
                    | (Some("offsets"), Some(_))
            );
            if is_known_map {
                return Ok(json!({}));
            }
            let is_known_array = matches!(
                (prev, last),
                (None, Some("spine" | "limbs" | "parts" | "sockets"))
                    | (Some("rig"), Some("spine"))
                    | (Some("motion"), Some("include"))
                    | (Some("expectations"), Some("clips"))
                    | (Some("sculpt"), Some("ops"))
                    | (Some("skeleton"), Some("joints"))
                    | (_, Some(
                        "radii" | "offset" | "rot" | "segments" | "joints" | "shapes"
                            | "keys" | "chain" | "ops" | "anchors" | "rails" | "connect"
                            | "bind" | "forward" | "up" | "bendLimits" | "girdleCycle"
                            | "pasternCycle" | "bulges" | "contour" | "paint"
                    ))
            );
            if is_known_array {
                return Ok(json!([]));
            }
            let parent_ptr = format_pointer(prefix, parent_segs);
            bail!(
                "ambiguous missing parent {parent_ptr:?} for numeric segment {s:?}: initialize {parent_ptr:?} as {{}} or [] first, or pass an explicit path array (string for object key, integer for array index)"
            );
        }
        _ => Ok(json!({})),
    }
}

fn set_at(v: &mut Value, prefix: Option<(&str, usize)>, segs: &[Seg], value: Value) -> Result<()> {
    let mut o = v;
    for (i, k) in segs.iter().enumerate() {
        let last = i == segs.len() - 1;
        let next_seg = segs.get(i + 1);
        let parent_segs = &segs[..=i];
        match k {
            Seg::Field(n) => {
                let obj = o.as_object_mut().ok_or_else(|| anyhow!("cannot set string key {n:?} on a non-object"))?;
                if last { obj.insert(n.clone(), value); return Ok(()); }
                if !obj.contains_key(n) || obj[n].is_null() {
                    obj.insert(n.clone(), fresh_container(prefix, parent_segs, next_seg)?);
                }
                o = obj.get_mut(n).unwrap();
            }
            Seg::Index(ix) => {
                let arr = o.as_array_mut().ok_or_else(|| anyhow!("cannot index a non-array with {ix}"))?;
                while arr.len() <= *ix { arr.push(Value::Null); }
                if last { arr[*ix] = value; return Ok(()); }
                if arr[*ix].is_null() { arr[*ix] = fresh_container(prefix, parent_segs, next_seg)?; }
                o = &mut arr[*ix];
            }
            Seg::Token(s) => match o {
                Value::Object(obj) => {
                    if last { obj.insert(s.clone(), value); return Ok(()); }
                    if !obj.contains_key(s) || obj[s].is_null() {
                        obj.insert(s.clone(), fresh_container(prefix, parent_segs, next_seg)?);
                    }
                    o = obj.get_mut(s).unwrap();
                }
                Value::Array(arr) => {
                    let ix = canonical_index(s).ok_or_else(|| anyhow!("invalid array index {s:?}"))?;
                    while arr.len() <= ix { arr.push(Value::Null); }
                    if last { arr[ix] = value; return Ok(()); }
                    if arr[ix].is_null() { arr[ix] = fresh_container(prefix, parent_segs, next_seg)?; }
                    o = &mut arr[ix];
                }
                _ => bail!("cannot traverse {s:?} on a non-container"),
            },
        }
    }
    Ok(())
}

fn scale_value(v: &Value, f: f64) -> Value {
    match v {
        Value::Number(n) => json!(to_precision(n.as_f64().unwrap() * f, 10)),
        Value::Array(a) => Value::Array(a.iter().map(|x| scale_value(x, f)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), scale_value(x, f))).collect()),
        other => other.clone(),
    }
}

/// Apply ops in order to a copy; the result is validated and laid out.
pub fn apply_ops(recipe: &Value, ops: &[Value]) -> Result<(Value, Vec<Value>)> {
    let (next, changes) = edit_ops(recipe, ops, false)?;
    layout(&Recipe::from_value(next.clone())?)?;
    Ok((next, changes))
}

/// Resolve-only topology operations join the legacy edits in a single candidate.
pub(crate) fn edit_ops(recipe: &Value, ops: &[Value], revision_checked: bool) -> Result<(Value, Vec<Value>)> {
    let mut next = recipe.clone();
    let mut changes = vec![];
    for (n, op) in ops.iter().enumerate() {
        let name = j::s(op, "op").unwrap_or("");
        let res: Result<()> = (|| {
            match name {
                "set" | "scale" => {
                    let raw_path = op.get("path").ok_or_else(|| anyhow!("needs a path"))?;
                    let (keys, is_dot_path) = parse_path(raw_path)?;
                    let uid = j::s(op, "uid");
                    let (prefix, target): (Option<(&str, usize)>, &mut Value) = match uid {
                        Some(u) => { let (k, i) = find_item(&mut next, u)?; (Some((k, i)), &mut next[k][i]) }
                        None => (None, &mut next),
                    };
                    if is_dot_path {
                        guard_dotted_key(target, prefix, &keys)?;
                    }
                    let pointer = format_pointer(prefix, &keys);
                    let before = get_at(target, &keys).cloned();
                    let value = if name == "scale" {
                        let f = j::f(op, "factor", 1.0);
                        match &before {
                            Some(Value::Number(_)) | Some(Value::Array(_)) => scale_value(before.as_ref().unwrap(), f),
                            _ => bail!("{pointer} is not numeric"),
                        }
                    } else { op.get("value").cloned().unwrap_or(Value::Null) };
                    set_at(target, prefix, &keys, value.clone())?;
                    changes.push(json!({"op": name, "uid": uid, "path": raw_path, "pointer": pointer, "before": before.unwrap_or(Value::Null), "after": value}));
                }
                "add" | "addPair" => {
                    let key = if name == "addPair" {
                        ensure!(revision_checked, "rig.revisionRequired: preview addPair with rig resolve");
                        "limbs"
                    } else {
                        j::s(op, "to").unwrap_or("")
                    };
                    if !["parts", "limbs", "spine"].contains(&key) { bail!("add needs \"to\": parts, limbs or spine"); }
                    if next.get(key).map_or(true, |v| !v.is_array()) { next[key] = json!([]); }
                    let arr = next[key].as_array_mut().unwrap();
                    let at = op.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or(arr.len()).min(arr.len());
                    let mut item = op.get("item").cloned().unwrap_or(Value::Null);
                    if name == "addPair" {
                        let limb = item.as_object_mut().context("addPair needs a limb item")?;
                        ensure!(limb.get("mirror").is_none_or(|v| v == true),
                            "addPair requires mirror true");
                        limb.insert("mirror".into(), json!(true));
                    }
                    arr.insert(at, item.clone());
                    changes.push(json!({"op": name, "to": key, "uid": item.get("uid").or(item.get("id")).cloned().unwrap_or(Value::Null), "index": at}));
                }
                "swapTip" => {
                    ensure!(revision_checked, "rig.revisionRequired: preview swapTip with rig resolve");
                    let uid = j::s(op, "uid").context("swapTip needs a limb uid")?;
                    let tip = j::s(op, "tip").context("swapTip needs a tip family ID")?;
                    let before = swap_tip(&mut next, uid, tip)?;
                    changes.push(json!({"op": name, "uid": uid, "before": before, "after": tip}));
                }
                "swapCore" => {
                    ensure!(revision_checked, "rig.revisionRequired: preview swapCore with rig resolve");
                    let body = op.get("body").context("swapCore needs a body object")?;
                    let id = j::s(body, "part").context("swapCore body needs part")?;
                    ensure!(BODY_IDS.contains(&id), "unknown core {id}");
                    let before = next["body"].clone();
                    let axial = matches!(id, "spine_body" | "profile_body");
                    next["body"] = body.clone();
                    if axial {
                        if let Some(spine) = op.get("spine") {
                            next["spine"] = spine.clone();
                        }
                        if let Some(chain) = op.get("rigSpine") {
                            next["rig"]["spine"] = chain.clone();
                        }
                        ensure!(next["spine"].as_array().is_some_and(|s| s.len() >= 2),
                            "rig.missingSpine: swapCore to {id} needs at least two spine stations");
                    } else {
                        next.as_object_mut().context("recipe must be an object")?.remove("spine");
                        if let Some(rig) = next.get_mut("rig").and_then(Value::as_object_mut) {
                            rig.remove("spine");
                        }
                    }
                    if let Some(mounts) = op.get("mounts") {
                        for (uid, mount) in mounts.as_object().context("mounts must map UIDs to mounts")? {
                            let (key, i) = find_item(&mut next, uid)?;
                            ensure!(key != "spine" && mount.is_object(), "invalid mount for {uid}");
                            let item = &mut next[key][i];
                            ensure!(item["on"].is_null() && item["onLimb"].is_null(),
                                "{uid} is not mounted directly on the core");
                            item["mount"] = mount.clone();
                        }
                    }
                    changes.push(json!({"op": name, "before": before, "after": body, "mounts": op["mounts"]}));
                }
                "remove" => {
                    let uid = j::s(op, "uid").unwrap_or("");
                    let (key, i) = find_item(&mut next, uid)?;
                    let deps: Vec<String> = j::arr(&next, "parts").iter().filter(|p| j::s(p, "on") == Some(uid) || j::s(p, "onLimb") == Some(uid)).filter_map(|p| j::s(p, "uid").map(String::from)).collect();
                    if !deps.is_empty() { bail!("parts {} are mounted on {uid}; remove or move them first", deps.join(", ")); }
                    let linked: Vec<String> = connect_referrers(&next, uid);
                    if !linked.is_empty() { bail!("{} connect to {uid}; change their connect first", linked.join(", ")); }
                    next[key].as_array_mut().unwrap().remove(i);
                    changes.push(json!({"op": "remove", "uid": uid}));
                }
                "rename" => {
                    let uid = j::s(op, "uid").unwrap_or("").to_string();
                    let to = op.get("to").cloned().unwrap_or(Value::Null);
                    let (key, i) = find_item(&mut next, &uid)?;
                    if next[key][i].get("uid").is_none() { bail!("rename applies to limbs and parts"); }
                    next[key][i]["uid"] = to.clone();
                    if let Some(parts) = next.get_mut("parts").and_then(Value::as_array_mut) {
                        for p in parts {
                            for field in ["on", "onLimb"] {
                                if j::s(p, field) == Some(uid.as_str()) { p[field] = to.clone(); }
                            }
                        }
                    }
                    // Connections that name it follow the rename.
                    for group in ["limbs", "parts"] {
                        for item in next.get_mut(group).and_then(Value::as_array_mut).into_iter().flatten() {
                            let list: Vec<&mut Value> = match item.get_mut("connect") { Some(Value::Array(a)) => a.iter_mut().collect(), Some(c @ Value::Object(_)) => vec![c], _ => vec![] };
                            for c in list {
                                match c.get_mut("to").unwrap_or(&mut Value::Null) {
                                    t @ Value::String(_) if t == uid.as_str() => *t = to.clone(),
                                    Value::Array(a) => for t in a.iter_mut().filter(|t| *t == uid.as_str()) { *t = to.clone(); },
                                    _ => {}
                                }
                            }
                        }
                    }
                    changes.push(json!({"op": "rename", "uid": uid, "to": to}));
                }
                n if n.starts_with("sculpt") => changes.push(sculpt_op(&mut next, op, n)?),
                n if crate::topology::OPS.contains(&n) => {
                    ensure!(revision_checked, "rig.revisionRequired: preview {n} with rig resolve --ops");
                    changes.push(crate::topology::apply(&mut next, op, n)?);
                }
                other => bail!("unknown op \"{other}\""),
            }
            Ok(())
        })();
        res.with_context(|| format!("op {n} ({name})"))?;
    }
    gb_core::recipe::check_station_edit(recipe, &next)?;
    Ok((next, changes))
}

/// Edits to the sculpt stack, by operation id: `sculptAdd` (`item`, optional
/// `index`), `sculptRemove`, `sculptMove` (`index`), `sculptToggle`
/// (optional `enabled`, else flipped) and `sculptSet` (`field`, `value`).
/// Undo is replay: remove or disable the op and rebuild.
fn sculpt_op(recipe: &mut Value, op: &Value, name: &str) -> Result<Value> {
    if recipe.get("sculpt").map_or(true, |v| !v.is_object()) { recipe["sculpt"] = json!({}); }
    if recipe["sculpt"].get("ops").map_or(true, |v| !v.is_array()) { recipe["sculpt"]["ops"] = json!([]); }
    let ops = recipe["sculpt"]["ops"].as_array_mut().unwrap();
    let position = |ops: &[Value], id: &str| -> Result<usize> {
        ops.iter().position(|o| j::s(o, "id") == Some(id)).ok_or_else(|| {
            let ids: Vec<&str> = ops.iter().filter_map(|o| j::s(o, "id")).collect();
            Diagnostic::error("sculpt.unknownId", id, "/sculpt/ops", format!("no sculpt op {id:?}"), &format!("Name one of: {}", ids.join(", "))).into()
        })
    };
    let id = j::s(op, "id").unwrap_or("");
    Ok(match name {
        "sculptAdd" => {
            let item = op.get("item").filter(|v| v.is_object()).cloned().context("sculptAdd needs an item")?;
            let new = j::s(&item, "id").context("the item needs an id")?.to_string();
            ensure!(position(ops, &new).is_err(), "sculpt.duplicateId: an op is already named {new}");
            let at = op.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or(ops.len()).min(ops.len());
            ops.insert(at, item);
            json!({"op": name, "id": new, "index": at})
        }
        "sculptRemove" => { let i = position(ops, id)?; let before = ops.remove(i); json!({"op": name, "id": id, "index": i, "before": before}) }
        "sculptMove" => {
            let i = position(ops, id)?;
            let to = op.get("index").and_then(Value::as_u64).context("sculptMove needs an index")? as usize;
            let item = ops.remove(i);
            let to = to.min(ops.len());
            ops.insert(to, item);
            json!({"op": name, "id": id, "from": i, "index": to})
        }
        "sculptToggle" => {
            let i = position(ops, id)?;
            let was = ops[i].get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let now = op.get("enabled").and_then(Value::as_bool).unwrap_or(!was);
            ops[i]["enabled"] = json!(now);
            json!({"op": name, "id": id, "before": was, "after": now})
        }
        "sculptSet" => {
            let i = position(ops, id)?;
            let field = j::s(op, "field").context("sculptSet needs a field")?;
            ensure!(field != "id", "rename an op by removing and adding it");
            let before = ops[i].get(field).cloned().unwrap_or(Value::Null);
            let value = op.get("value").cloned().unwrap_or(Value::Null);
            if value.is_null() { ops[i].as_object_mut().unwrap().remove(field); } else { ops[i][field] = value.clone(); }
            json!({"op": name, "id": id, "field": field, "before": before, "after": value})
        }
        other => bail!("unknown op \"{other}\"; sculpt ops are sculptAdd, sculptRemove, sculptMove, sculptToggle and sculptSet"),
    })
}

/// Swap the part seated on an authored joint's socket. The socket's label is
/// its class when it names a tip class; any other label takes any tip.
fn swap_seated(recipe: &mut Value, uid: &str, tip: &str) -> Option<Result<Value>> {
    let (index, part) = recipe["parts"].as_array_mut()?.iter_mut().enumerate()
        .find(|(_, p)| p["uid"] == uid && p["mount"]["socket"].is_string())?;
    let label = part["mount"]["socket"].as_str().unwrap().to_string();
    let fit = gb_parts::library::socket_fit(tip, &label)
        .and_then(|_| if gb_parts::library::spec(tip)["attach"]["kind"] == "tip" { Ok(()) } else { Err("a library tip".into()) });
    if let Err(class) = fit {
        return Some(Err(Diagnostic::error("socket.incompatible", uid, format!("/parts/{index}/part"),
            format!("{uid} sits on socket {label} and needs {class}, not {tip}"), "Search by socket class for a compatible tip").into()));
    }
    let before = part["part"].clone();
    part["part"] = json!(tip);
    if let Some(o) = part.as_object_mut() { o.remove("params"); }
    Some(Ok(before))
}

fn swap_tip(recipe: &mut Value, uid: &str, tip: &str) -> Result<Value> {
    ensure!(!tip.is_empty() && tip.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "rig.invalidTip");
    if !recipe["limbs"].as_array().is_some_and(|l| l.iter().any(|x| x["uid"] == uid)) {
        if let Some(r) = swap_seated(recipe, uid, tip) { return r; }
    }
    let (index, limb) = recipe["limbs"].as_array_mut().context("rig.noLimbs")?
        .iter_mut().enumerate().find(|(_, l)| l["uid"] == uid)
        .ok_or_else(|| Diagnostic::error("rig.unknownLimb", uid, "/limbs",
            format!("No limb named {uid}"), "Select a UID from rig resolve"))?;
    let incompatible = |message: String| Diagnostic::error(
        "socket.incompatible", uid, format!("/limbs/{index}/tip"), message,
        "Use rig resolve to check the terminal and search by socket class");
    let class = gb_rig::layout::terminal_class(limb)
        .ok_or_else(|| incompatible(format!("{uid} has no terminal socket class")))?;
    crate::evidence::require_tip(&gb_parts::library::spec(tip), &class)
        .map_err(|_| incompatible(format!("{uid} needs a {class} tip and cannot use {tip}")))?;
    let before = limb["tip"].clone();
    limb["tip"] = json!({"part":tip});
    if class == "foot" && tip != "paw_digitigrade" {
        limb["tip"]["contactMode"] = json!(if tip == "tarsal_hook" { "anatomical" } else { "tipMesh" });
    }
    Ok(before)
}

pub fn bind_for_u(recipe: &Recipe, u: f64) -> Result<Value> {
    Ok(recipe.spine()?.bind_for_u(u))
}

#[derive(Default, Clone, Debug)]
pub struct Where { pub uid: Option<String>, pub u: Option<f64>, pub theta: Option<f64>, pub depth: Option<f64>, pub bind: Option<Value>, pub on: Option<String>, pub on_limb: Option<String>,
    /// A socket label on an authored joint (version 2): the part is seated there.
    pub socket: Option<String> }

pub fn attach_item(recipe: &Value, shape: &Value, w: &Where) -> Result<(Value, Value)> {
    let mut item = shape.clone();
    if let Some(u) = &w.uid { item["uid"] = json!(u); }
    if let Some(limb_uid) = &w.on_limb {
        let surface = item.get("part").and_then(Value::as_str).is_some_and(|id|
            gb_parts::library::spec(id)["attach"]["kind"] == "surface");
        if surface {
            item["onLimb"] = json!(limb_uid);
            item.as_object_mut().unwrap().remove("on");
            item.as_object_mut().unwrap().remove("mount");
            if let Some(u) = w.u { item["at"] = json!(u); }
            if let Some(t) = w.theta { item["theta"] = json!(t); }
        } else {
            let mut next = recipe.clone();
            let part = item.get("part").cloned().ok_or_else(|| anyhow!("a limb tip needs a \"part\""))?;
            let limb = next.get_mut("limbs").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|l| j::s(l, "uid") == Some(limb_uid.as_str()))).ok_or_else(|| anyhow!("no limb {limb_uid}"))?;
            let mut tip = json!({"part": part});
            for key in ["params", "forward", "up", "fit", "rot", "contactMode"] {
                if let Some(value) = item.get(key) { tip[key] = value.clone(); }
            }
            limb["tip"] = tip;
            let r = Recipe::from_value(next.clone())?;
            layout(&r)?;
            return Ok((next, json!({"op": "attach", "tip": part, "on": limb_uid})));
        }
    }
    let uid = j::s(&item, "uid").ok_or_else(|| anyhow!("shape needs a uid (or pass --uid)"))?.to_string();
    let is_limb = item.get("segments").is_some_and(Value::is_array)
        || j::s(&item, "generator").is_some_and(|g| LIMB_IDS.contains(&g));
    let obj = item.as_object_mut().ok_or_else(|| anyhow!("shape must be an object"))?;
    if let Some(socket) = &w.socket {
        if is_limb { bail!("limbs mount on the spine; seat a part on a socket"); }
        obj.insert("mount".into(), json!({"socket": socket}));
        obj.remove("on");
        obj.remove("onLimb");
    } else if let Some(on) = &w.on {
        if is_limb { bail!("limbs mount on the spine, not on parts"); }
        obj.insert("on".into(), json!(on));
        obj.remove("onLimb");
        obj.remove("mount");
    } else if w.on_limb.is_none() && (w.bind.is_some() || w.u.is_some() || w.theta.is_some() || w.depth.is_some()) {
        let prev = obj.get("mount").cloned().unwrap_or(json!({}));
        let r = Recipe(recipe.clone());
        let bind = match (&w.bind, w.u) { (Some(b), _) => b.clone(), (None, Some(u)) => bind_for_u(&r, u)?, _ => prev.get("bind").cloned().unwrap_or(Value::Null) };
        if bind.is_null() { bail!("give --u or --bind"); }
        obj.insert("mount".into(), json!({"bind": bind, "theta": w.theta.or(j::fo(&prev, "theta")).unwrap_or(0.0), "depth": w.depth.or(j::fo(&prev, "depth")).unwrap_or(1.0)}));
        obj.remove("on");
        obj.remove("onLimb");
    }
    let key = if is_limb { "limbs" } else { "parts" };
    let mount = item.get("mount").cloned().unwrap_or(Value::Null);
    let on = item.get("on").cloned().unwrap_or(Value::Null);
    let exists = j::arr(recipe, key).iter().any(|x| j::s(x, "uid") == Some(uid.as_str()));
    if exists {
        let mut next = recipe.clone();
        let arr = next[key].as_array_mut().unwrap();
        let i = arr.iter().position(|x| j::s(x, "uid") == Some(uid.as_str())).unwrap();
        arr[i] = item;
        let r = Recipe::from_value(next.clone())?;
        layout(&r)?;
        return Ok((next, json!({"op": "replace", "uid": uid, "mount": mount, "on": on})));
    }
    let (next, _) = apply_ops(recipe, &[json!({"op": "add", "to": key, "item": item})])?;
    Ok((next, json!({"op": "attach", "uid": uid, "mount": mount, "on": on})))
}

pub fn surface_point(recipe: &Recipe, p: V3) -> Result<Value> {
    let lay = layout(recipe)?;
    let spine: &Spine = lay.spine.as_ref().ok_or_else(||anyhow!("surface query requires axial spine"))?;
    let g = |bind: &Value| -> f64 { let f = spine.frame_at(bind).unwrap(); dot(sub(p, f.center), f.tangent) };
    let st = &spine.stations;
    let mut bind: Option<Value> = None;
    let mut best_d = f64::INFINITY;
    for i in 0..st.len() - 1 {
        let at = |t: f64| json!([st[i].id, st[i + 1].id, t]);
        let n = 24;
        for k in 0..n {
            let (mut lo, mut hi) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            let mut glo = g(&at(lo));
            let ghi = g(&at(hi));
            if glo * ghi > 0.0 { continue; }
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                let gm = g(&at(mid));
                if glo * gm <= 0.0 { hi = mid } else { lo = mid; glo = gm; }
            }
            let t = (lo + hi) / 2.0;
            let c = spine.frame_at(&at(t))?.center;
            let d = len(sub(p, c));
            if d < best_d { best_d = d; bind = Some(at(t)); }
        }
    }
    let bind = match bind { Some(b) => b, None => bind_for_u(recipe, spine.project(p) / spine.length())? };
    let f = spine.frame_at(&bind)?;
    let (a0, a1) = (spine.arc_of(bind[0].as_str().unwrap())?, spine.arc_of(bind[1].as_str().unwrap())?);
    let t = bind[2].as_f64().unwrap();
    let u = (a0 + (a1 - a0) * t) / spine.length();
    let bind = json!([bind[0], bind[1], round_dp(t, 6)]);
    let d = sub(p, f.center);
    // Version 1: the side is world X on the midline. Version 2: the side of
    // the transported lateral axis, with that side's extents.
    // The same section model mounts use, inverted, so the answer remounts
    // at the queried point on a superellipse or asymmetric section too.
    // On a custom contour, the contour itself: the same ray mapping that
    // mounts use, so depth 1 is the lofted surface.
    let contour = f.contour_inverse(dot(d, f.lateral), dot(d, f.up));
    let (side, theta, depth) = match (&f.section, contour) {
        (_, Some(c)) => c,
        (Some(sec), None) => gb_core::curve::section_inverse(sec, dot(d, f.lateral), dot(d, f.up)),
        (None, None) => {
            let side = if p[0] < 0.0 { -1.0 } else { 1.0 };
            let (lat, up) = ((d[0] * f.lateral[0]) * side / f.w, dot(d, f.up) / f.h);
            (side, up.atan2(lat) * 180.0 / std::f64::consts::PI, hypot2(lat, up))
        }
    };
    let (mut bd, mut tag, mut bone) = (f64::INFINITY, Value::Null, Value::Null);
    for q in &lay.primitives {
        let v = q.sdf(p);
        if v < bd {
            bd = v;
            tag = if q.tag.is_empty() { Value::Null } else { json!(q.tag) };
            bone = q.bone_name().map(|b| json!(b)).unwrap_or(Value::Null);
        }
    }
    Ok(json!({
        "point": p, "u": r4(u),
        "mount": {"bind": bind, "theta": round_dp(theta, 4), "depth": round_dp(depth, 6)},
        "side": match (side > 0.0, spine.is_curved()) {
            (true, false) => "left (+X)", (false, false) => "right (-X, mirror of the left mount)",
            (true, true) => "left (+lateral)", (false, true) => "right (-lateral, mirror of the left mount across the local midplane)",
        },
        "trunkBone": lay.trunk.bone_at(if spine.is_curved() { spine.bind_arc(&bind)? } else { spine.project(p) }),
        "clay": {"distance": r4(bd), "inside": bd < 0.0, "nearest": tag, "bone": bone},
        "note": "Coordinates are creature units before the ground shift (recipe space).",
    }))
}

/// Limbs and parts whose `connect` names `uid`.
fn connect_referrers(recipe: &Value, uid: &str) -> Vec<String> {
    j::arr(recipe, "limbs").iter().chain(j::arr(recipe, "parts").iter()).filter(|item| {
        let c = &item["connect"];
        let list: Vec<&Value> = match c { Value::Array(a) => a.iter().collect(), Value::Object(_) => vec![c], _ => vec![] };
        list.iter().any(|c| c["to"] == uid || c["to"].as_array().is_some_and(|a| a.iter().any(|t| t == uid)))
    }).filter_map(|item| j::s(item, "uid").map(String::from)).collect()
}

/// Every library family's capability row: how it mounts and on what, the
/// sockets it provides or takes, its controls with bounds and defaults, its
/// motion role, and (with an audit matrix) its fit evidence per stage. `gaps`
/// lists each family field that is missing or out of its own bounds.
pub fn capabilities(evidence: Option<&Value>) -> Result<Value> {
    let mut rows = vec![];
    let mut gaps = vec![];
    for id in gb_parts::library::ids() {
        let card = describe_part(&id)?;
        let attach = &card["attach"];
        let mut gap = |field: &str, why: &str| gaps.push(json!({"id": id, "field": field, "gap": why}));
        let kind = j::s(attach, "kind").unwrap_or("");
        if kind.is_empty() { gap("attach.kind", "missing"); }
        if attach.get("host").is_none_or(Value::is_null) && kind != "core" { gap("attach.host", "missing"); }
        for field in ["summary", "function", "category"] {
            if card[field].as_str().is_none_or(|s| s.trim().is_empty()) { gap(field, "missing"); }
        }
        let mut controls = serde_json::Map::new();
        for (name, c) in card["controls"].as_object().into_iter().flatten() {
            let (lo, hi, d) = (c["min"].as_f64(), c["max"].as_f64(), c["default"].as_f64());
            match (lo, hi, d) {
                (Some(lo), Some(hi), Some(d)) if lo <= d && d <= hi => {}
                (Some(_), Some(_), Some(_)) => gap(&format!("controls.{name}"), "default outside [min, max]"),
                _ => gap(&format!("controls.{name}"), "min, max and default must be numbers"),
            }
            controls.insert(name.clone(), json!({"min": c["min"], "max": c["max"], "default": c["default"], "changes": c["changes"]}));
        }
        let mut row = json!({
            "id": id, "kind": kind, "host": attach["host"], "category": card["category"], "function": card["function"],
            "summary": card["summary"], "role": card["role"], "generator": card["generator"],
            "declaredSockets": card["declaredSockets"], "socketKinds": attach.get("socket_kinds").cloned().unwrap_or(json!([])),
            "compatibleFamilies": attach.get("compatible_families").cloned().unwrap_or(json!([])),
            "defaultPosition": attach.get("default_position").cloned().unwrap_or(Value::Null),
            "controls": controls, "limits": card.get("limits").cloned().unwrap_or(Value::Null),
        });
        if let Some(m) = evidence {
            let e = crate::evidence::lookup(m, &id)?;
            row["evidence"] = if e.get("state") == Some(&json!("untested")) { json!("untested") } else {
                json!({"geometry": e["geometry"]["state"], "attachment": e["attachment"], "binding": e["binding"],
                    "articulation": e["articulation"], "behavior": e["behavior"], "export": e["export"]})
            };
        }
        rows.push(row);
    }
    Ok(json!({"count": rows.len(), "families": rows, "gaps": gaps}))
}
