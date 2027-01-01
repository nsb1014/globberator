//! Recipe tools for the agent loop. Pure and deterministic: JSON in, JSON out.
use crate::jsfmt::to_precision;
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{diagnostic::{pointer as json_pointer_seg, Diagnostic}, json as j, math::*, Recipe, Spine};
use gb_parts::{BODY_IDS, LIMB_IDS, PART_IDS, TIP_IDS};
use gb_rig::layout;
use serde_json::{json, Value};

fn sorted(ids: &[&str]) -> Vec<String> { let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect(); v.sort(); v }

pub fn generator_list() -> Value {
    json!({"body": sorted(BODY_IDS), "limb": sorted(LIMB_IDS), "tip": sorted(TIP_IDS), "part": sorted(PART_IDS)})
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
            {"id": "haunch",
             "summary": "A pair of legs with a real thigh: deep from front to back, flat from side to side, and begun above the hip.",
             "fields": "describe --part chain; describe --field limbs.sections",
             "bones": ["hind_0_L", "hind_1_L", "hind_end_L", "hind_0_R", "hind_1_R", "hind_end_R"],
             "ops": [{"op": "add", "to": "limbs", "item": {
                 "uid": "hind", "generator": "chain", "role": "leg",
                 "mount": {"bind": ["r0", "r1", 0.3], "theta": -25, "depth": 0.7},
                 "segments": [[0.04, -0.13, 0.05], [0.0, -0.15, -0.05]],
                 "radii": [0.05, 0.032, 0.022],
                 "sections": [{"at": -0.4, "front": 0.055, "back": 0.07, "out": 0.035}, {"at": 0.3, "front": 0.06, "back": 0.085, "out": 0.04},
                              {"at": 1, "back": 0.038}, {"at": 1.3, "front": 0.026, "back": 0.038}],
                 "skinSpread": 0.7}}]},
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
                 "params": {"radii": [0.08, 0.06, 0.12]}}}]},
            {"id": "horn",
             "summary": "A mirrored pair of horns standing on the trunk's surface: orient seats the part's y axis on the clay, and a tapering loft bends it back.",
             "fields": "describe --part prims",
             "bones": [],
             "ops": [{"op": "add", "to": "parts", "item": {
                 "uid": "horn", "part": "prims", "mirror": true, "orient": "face", "inset": 0.01,
                 "mount": {"bind": ["r0", "r1", 0.85], "theta": 60},
                 "params": {"blend": 0.015, "shapes": [{"type": "loft", "rings": [
                     [0, 0, 0, 0.032, 0.032], [0, 0.07, -0.01, 0.026, 0.026], [0, 0.14, -0.045, 0.017, 0.017], [0, 0.19, -0.1, 0.005, 0.005]]}]}}}]},
            {"id": "ear",
             "summary": "A mirrored pair of jointed ears that flop with the walk: a thin loft along a three-joint chain, seated like the horn.",
             "fields": "describe --part prims",
             "bones": ["ear_L", "ear_1_L", "ear_end_L", "ear_R", "ear_1_R", "ear_end_R"],
             "ops": [{"op": "add", "to": "parts", "item": {
                 "uid": "ear", "part": "prims", "mirror": true, "orient": "face",
                 "mount": {"bind": ["r0", "r1", 0.9], "theta": 35},
                 "params": {"blend": 0.015, "chain": [[0, 0, 0], [0, 0.08, 0], [0, 0.17, 0]],
                     "shapes": [{"type": "loft", "rings": [[0, -0.01, 0, 0.03, 0.02], [0, 0.08, 0, 0.045, 0.016], [0, 0.17, 0, 0.012, 0.01]]}]}}}]},
            {"id": "jaw",
             "summary": "A snout with a hinged lower jaw on the front of the trunk: a jaw hinge provides an actuator for explicitly authored mouth movement.",
             "fields": "describe --part prims",
             "bones": ["snout", "snout_jaw"],
             "ops": [{"op": "add", "to": "parts", "item": {
                 "uid": "snout", "part": "prims",
                 "mount": {"bind": ["r0", "r1", 1.0], "theta": 90, "depth": 0.1},
                 "params": {"blend": 0.02,
                     "hinges": {"jaw": {"pivot": [0, -0.02, 0.06], "axis": [1, 0, 0], "angle": 28, "role": "jaw"}},
                     "shapes": [{"type": "cone", "a": [0, 0.02, 0], "b": [0, 0.01, 0.26], "r": [0.07, 0.035]},
                                {"type": "cone", "hinge": "jaw", "blend": 0.0, "a": [0, -0.055, 0.08], "b": [0, -0.06, 0.24], "r": [0.035, 0.018]}]}}}]}
        ]
    })
}

/// Cards for the built-in generators.
fn generator_card(id: &str) -> Option<Value> {
    let placement = json!({
        "on": "a host part uid (offset direction is the normal), else the spine",
        "mount": "on the spine: {bind: [station, station, t], theta, depth}",
        "onLimb, at, theta": "on a limb: at 0..1 along the chain, theta around it",
        "mirror": "true makes a pair from a spine-mounted part (parts on a host part mirror by default)",
    });
    let rotation = "pitch, yaw, roll in degrees, applied roll first, then pitch, then yaw. Positive pitch tips the forward (+z) end up; positive yaw turns forward toward outward (+x); positive roll tips the top (+y) inward.";
    Some(match id {
        "spine_body" => json!({
            "id": "spine_body", "generator": "built-in",
            "summary": "Continuous trunk loft through the authored spine stations; each section follows its transported frame.",
            "params": {
                "samples": "integer trunk rings (2–4096, default 64)",
                "caps": "\"taper\" (default) continues the slope on narrowing ends, \"round\" is intentionally rounded, \"flat\" is flat; {start, end} sets each independently in spine order, omitted end defaults to taper; a mode object {mode, extent} fixes axial extension in recipe units (0 is flat)",
                "blend": "fillet radius into the clay before it (default 0)",
            },
            "fields": "describe --field body.params.spine_body",
            "source": "crates/gb-parts/src/body.rs"
        }),
        "profile_body" => json!({
            "id": "profile_body", "generator": "built-in",
            "summary": "A trunk loft through a traced side profile and its half-breadths, skinned to the authored spine.",
            "params": {
                "profile": "rows [dorsalY, dorsalZ, ventralY, ventralZ, halfBreadth], rear to front, in recipe units; give at least two rows. Up is +y, front is +z. Each section connects the dorsal and ventral points, with symmetric breadth about x=0.",
                "samples": "number of interpolated rings (default 82)",
                "blend": "fillet radius into the clay before it (default 0)",
            },
            "placement": "Set body.part to profile_body and keep the spine and its rig; profile rows shape the clay, not the joints.",
            "example": {"part": "profile_body", "params": {"samples": 36, "profile": [[0.58,-0.5,0.42,-0.5,0.06],[0.66,-0.12,0.34,-0.12,0.12],[0.65,0.14,0.35,0.14,0.14],[0.56,0.5,0.44,0.5,0.06]]}},
            "source": "crates/gb-parts/src/body.rs"
        }),
        "prims" => json!({
            "id": "prims", "generator": "built-in",
            "summary": "A part built from shapes listed in the recipe, with an optional bone chain: any feature (horns, crests, ears, antennae, fins, spikes, jaws).",
            "frame": "Part frame at the mount: x outward (for the left instance; mirrored for the right), y local up, z along the trunk. These axes turn with the trunk by default; on a straight upright trunk y points back and z up. Set mount.frame to world for world-axis offsets and shapes (with orient native). All coordinates are creature units in this frame. See describe --field parts.mount.frame.",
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
                "joint": "true gives a part without a chain one bone of its own at its root, so motion can turn it",
                "slide": "{axis, range: [least, most]}: the part moves along a line between two distances from where it is built, by bone:NAME.slide tracks. Gives it a bone of its own",
                "hinges": "{name: {pivot, axis, angle, role}}: moving pieces, each on its own bone uid_name. angle is the open angle in degrees about axis; role identifies its anatomical function: jaw, grip, digit, fin, gill, spine, lure or eye. Author motion on the hinge explicitly. Bind shapes to one with hinge: name",
                "orient (on the part, beside params)": "seats the part on the clay: its y axis grows out of the surface. surface (z along the body), face (z kept up), forward (z out of the surface), native (mount axes) or flush (as surface, but square to the real slope of the clay there, for pieces that lie along a body that swells or narrows). inset sinks it by a depth in recipe units. Also seats a part on an authored joint's socket (mount.socket)",
                "row (on the part, beside params)": "{count, to}: many pieces from this one entry, named uid_1, uid_2, ... The part as written is the first; to holds the last one's numbers, or a list of stops with a t from 0 to 1",
                "rootReach, pivot (on the part, beside params)": "as on a limb (describe --part chain): how far along its first bone the part blends into its host, and \"mount\" to keep its root joint where authored",
            },
            "shapes": {
                "ellipsoid": "center [x,y,z], radii [rx,ry,rz], optional pitch/yaw/roll (same convention)",
                "cone": "a [x,y,z], b [x,y,z], r [r_a, r_b]: a rounded cone from a to b",
                "loft": "rings [[x, y, z, width, thickness], ...] (two or more), width along `across` (default [1,0,0]); the tangent of each ring must have a direction not parallel to across",
                "sweep": "a round tube along a smooth line, for horns, tentacles, spiral shells and ridges: path [[x, y, z], ...] through every point, or coil {turns, radius, shrink, rise}; r is a radius, [start, end], or one for each path point. A coil starts at center heading +z and curls up toward +y; shrink sizes each turn next to the one before (default 1), rise is how far the first turn climbs along +x (default 0), and r shrinks with it. Optional ridges {count, height as a share of the radius}, center, pitch/yaw/roll",
                "mesh": "an imported model: mesh (data written by `globberator import FILE.glb|FILE.obj --out SHAPE.json`), optional center [x,y,z], size (scale), pitch/yaw/roll. By default a closed mesh fuses into the clay; keep: true leaves its surface as it is, and accepts open meshes",
                "plate": "a thin leaf, scale or slab with its own surface that never bends: length (along y), width (across x), optional thickness (along z, default 0.06 of the width), outline [[along 0..1, share of the width], ...], bend and cup (degrees its length and width curl toward +z), segments [along, across] (default [8, 4]), center, pitch/yaw/roll. It follows one bone",
                "every shape": "optional blend (smooth union with preceding shapes; 0 keeps real gaps, but overlapping solids still fuse), tone, subtract (true cuts it away), intersect (true keeps only what the shapes before it in this part have inside it, so two overlapping balls make a lens; blend then rounds the new edge, default 0), bone (index into chain: binds rigidly to that bone) or hinge (name of a moving piece)",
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
                "samples": "rings along the path (default 24)", "caps": "\"taper\" (default) continues the slope on narrowing ends, \"round\" is intentionally rounded, \"flat\" is flat; {start, end} sets each independently in anchor order, omitted end defaults to taper; a mode object {mode, extent} fixes axial extension in recipe units (0 is flat)",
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
                "closed": "true for a sheet that goes all the way round, such as a collar or a frill (default false)",
                "billow": "bows the middle of each span along the patch normal, as a fraction of the span (default 0)",
                "tone": "albedo 0..1",
                "support": "0..1 share of the middle row's skin given to the bone both rails descend from, falling to 0 on each rail (default 0.75, or 0 with folds); it keeps the free edge from bowing when the rails turn opposite ways",
                "folds": "true for a sheet that closes up in a clip, such as a folded wing or fan; it may then cross and turn over there, and check still fails if it leaves its anchors",
            },
            "skin": "each grid point blends its two rail points' weights across the patch, sharing up to `support` with the rails' nearest common bone mid-span; a rail point blends its neighbouring anchors' bones along the rail",
            "errors": "Rails that cross, a face that turns over or a span shorter than twice the thickness at rest fail at /parts/N/params/rails (membrane.crossedRails, membrane.invertedFace, membrane.collapsedSpan). An unknown or ambiguous anchor fails at its pointer (rig.unknownAnchor, rig.ambiguousAnchor).",
            "check": "the build report's membranes lists each membrane's roots, root gap, free-edge bow and faults at rest and at sampled clip poses; check fails its membranes gate on any fault not covered by folds; exported vertices carry their region in _REGION",
            "source": "crates/gb-parts/src/membrane.rs, crates/gb-rig/src/anchor.rs",
        }),
        "blob" => json!({"id": "blob", "generator": "built-in", "summary": "One ellipsoid at a mount or on a host part (blockout volume).",
            "frame": "x outward, y up, z forward at the mount", "placement": placement,
            "params": {"offset": "[x,y,z]", "radii": "[rx, ry, rz]", "pitch, yaw, roll": rotation, "blend": "default 0.04", "tone": "albedo 0..1", "tag": "label", "bone": "bone to bind to (default the host)"},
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
            "frame": "limb frame at the mount: x outward (mirrored for the right side), y local up, z along the trunk; axes turn with the trunk. On a straight upright trunk y points back and z up; mount.frame world keeps world-axis segment and offset directions. See describe --field limbs.mount.frame.",
            "params": {
                "uid, role": "the limb's id and what it does (foreleg, hindleg, arm, wing, fin, tail ...)",
                "mount": "{bind: [station, station, t], theta, depth} on the spine",
                "rootOffset": "Optional [x,y,z] in recipe units from the mount, X outward. Moves the whole limb, tip and attachments.",
                "segments": "[[x, y, z], ...] joint-to-joint offsets in the limb frame", "joints": "segment names", "terminal": "end bone name",
                "radii": "radius at each joint", "scale": "uniform scale",
                "sections": "[{at, front, back, out, in}, ...] in place of the round tube: how far the flesh reaches to each side of the bone, at joint number `at` (0 the first joint, 0.5 half way to the next, -0.4 above it inside the body). A side left out keeps the radius. See describe --field limbs.sections for exact fields.",
                "sectionsFront": "[x, y, z] in the limb frame: which way the front of the sections faces at the first bone. Needed only where that bone points straight up", "blend": "blend between segments (default 0)",
                "skinSpread": "how widely the skin round the root shares its turn, as a share of the distance from the joint, 0 to 1.5 (default 0: the narrow band of clay.weightFalloff). A list gives one for each segment's joint",
                "rootBlend": "blend radius where the limb meets the body (units, default 0.05)",
                "surface": "On a limb or part beside uid. joined (default, root blend) or continuous (full host blend) share the host shell; skin across the root stretches, and nearby clay can fuse at rest. independent has its own shell and weights; no skin stretches across the root, and gaps or overlaps can appear in motion. separate also requires its own bone and exports its own mesh. See describe --skin.",
                "rootReach": "how far along the first bone the limb blends into the body, in its lengths (default 1/3). Beyond it the root join uses the distal fillet radius (see describe --field clay.joinFloor).",
                "girdle": "[x, y, z]: adds a bone inside the body (a shoulder blade) from this offset of the mount down to the limb's root joint. It carries the root joint and the skin over it, and swings fore and aft with the limb. Give it skin with skin.paint (describe --skin)",
                "girdleFollow": "share of the limb's fore-and-aft swing the girdle takes (default 0.3)",
                "pivot": "\"mount\" keeps the authored root joint; otherwise it is moved across the bone to the point that keeps the bent skin's volume (report.pivots)",
                "tip": "the end: prims (your own shapes, contacts and hinges), paw_digitigrade, or a preset sized from the limb's end radius: cap, hoof, foot, pad, claw, bird_foot ({part: hoof, params: {size: 1.2}}). On a leg, tip.contactMode says where its ground contacts come from: the terminal's skin (default), anatomical (params.contacts heel, sole and toe) or tipMesh (the tip's own skin, on its own bone)",
                "shapes": "the prims shape list in the limb frame instead of round cones (describe --part prims). Shapes without bone are weighted along the chain; bone N binds one rigidly to the Nth bone, the last being the terminal that plants flat. A flipper is a short chain buried in the body wall with a broad blade on the terminal bone, not a leg with a paddle on the end",
                "stance": "foot roll: plantigrade, digitigrade, unguligrade or point (the tip sets it by default)",
                "bendLimits": "per inner joint limits; the rom sweep bends a limited joint between them. articulation also names joint axes and poses (describe --field limbs.articulation)",
                "dynamics": "spring chain (freq, damping, inertia, drag, stiffen, maxDeg, gravity). Opt in on a chain explicitly; no implicit tail motion. Clip reports list each chain's peak deflection under secondary",
                "motion": "motion role overrides"},
            "check": "rom RECIPE --joints BONE shows each joint bent, side-bent and twisted; render RECIPE --bone BONE shows the skin a bone owns",
            "source": "crates/gb-parts/src/limb.rs"}),
        "radial_body" => json!({"id": "radial_body", "generator": "built-in", "summary": "A body without a spine: shapes around the origin with evenly spaced arms, for a star, a bell or a disc.",
            "frame": "x left, y up, z forward, centred on the origin",
            "params": {"shapes": "the prims shape list, closed clay only", "arms": "2 to 64 directions (default 5). The first faces forward; two face left and right. Each end is a mount socket",
                "armName": "socket and bone names, arm_0, arm_1, ... (default arm)", "rigid": "true keeps one bone; otherwise each arm bends on its own", "blend, tone, offset, pitch, yaw, roll": "as in prims"},
            "placement": {"mount": "{socket: arm_0} for limbs and parts on this body"},
            "motion": "Author motion.clips from the actual bone names. No implicit core motion.",
            "source": "crates/gb-rig/src/core_body.rs"}),
        _ => return None,
    })
}

/// The weight-painting format (`skin.paint` in a recipe).
pub fn describe_skin() -> Value {
    json!({
        "clay.detail": "Finer clay in named places: {\"NAME\": {\"on\": \"face\", \"voxel\": 0.003}}. on is a limb or part, or a list of them, both sides unless it ends in _L or _R. Or give a mask with frame, radius and pair, as in sculpt. margin is how far the finer clay goes on past it. Detail cannot undo a gap already closed by geometry or smooth union; see describe --field clay.detail.",
        "clay.joinFloor": "Optional map of exact resolved clay join root bone names to distal fillet radius in recipe units (0 for hard union). Default two base voxels capped by the root blend. Smaller explicit radius on nearby separate joins preserves their gap if adequately sampled, without changing the root blend or reach. See describe --field clay.joinFloor.",
        "rig.pivots": "Exact bone names mapped to absolute [x,y,z] in ungrounded recipe units. Use rig edit --mode pivot to move a joint without reshaping the clay.",
        "physics": "What the creature is made of, for rig mass: {\"density\": 1000, \"parts\": [{\"on\": \"tail\", \"density\": 700}, {\"on\": \"head\", \"mass\": 4}]}. density is kg for each cubic metre, mass is kg. See describe --field physics.",
        "skin.rings": "Edges that run round the joints that bend far, so that the smaller detail levels keep the bend: a list of bones or limbs, such as [\"arm_0\", \"hind_1\"]. The bone is the one below the joint. See describe --field skin.rings.",
        "skin.diffusion": "Optional mesh-edge diffusion from primitive ownership. iterations 1..256, strength and anchor 0..1. Regions with exact bone names specify local overrides. See describe --field skin.diffusion.",
        "summary": "skin.paint: brush strokes applied in order to the automatic skin weights, the way a rigger paints weights. Each stroke acts in a region measured in a bone's own frame, so it stays on the same anatomy when the model changes. A stroke naming a bone without its side suffix (fore_upper) paints both sides, mirrored.",
        "surface": "On a limb or part beside uid, joined (default) uses root blend in the host shell and continuous blends a boned appendage into its host throughout. Skin across the root stretches as the limb moves; nearby clay can fuse at rest. independent builds a separate shell per instance with no automatic weight sharing, so it can slide relative to its host without skin stretching across the root; a gap or overlap can appear in motion. separate also requires its own bone and exports its own mesh. Children inherit the host shell unless independent or separate. See describe --field limbs.surface or describe --field parts.surface.",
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
    bail!("no generator \"{id}\"; describe one of: {}. Build any other shape from prims, or bring in a model with import",
        LIMB_IDS.iter().chain(BODY_IDS).chain(TIP_IDS).chain(PART_IDS).copied().collect::<Vec<_>>().join(", "))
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
        // A row is one entry here, as in the recipe, shown at its first piece.
        let row = gb_core::row::count(p).map(|n| (n, gb_core::row::piece(uid, 0), gb_core::row::piece(uid, n - 1)));
        let first = row.as_ref().map_or(uid, |(_, first, _)| first);
        let pe = lay.parts.iter().find(|e| e.uid == first);
        let mut item = json!({
            "uid": uid, "kind": "part", "part": p["part"], "on": p.get("on").cloned().unwrap_or(Value::Null),
            "mount": p.get("mount").cloned().unwrap_or(Value::Null), "u": match p.get("mount").filter(|m| m["bind"].is_array()) { Some(m) => json!(u_for(&m["bind"])?), None => Value::Null },
            "origin": pe.map(|e| json!(e.origin.map(r4))).unwrap_or(Value::Null), "bone": pe.map(|e| json!(e.bone)).unwrap_or(Value::Null),
        });
        if let Some((n, first, last)) = &row { item["row"] = json!({"count": n, "first": first, "last": last}); }
        items.push(item);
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
/// clips. As names are authored, they are selected unless an include list is supplied.
pub const DEFAULT_TEMPLATE: &str = "blank";

pub fn new_recipe(name: &str, template: &str) -> Result<Value> {
    let text = match template {
        "blank" => include_str!("../templates/blank.json"),
        "quadruped" => bail!(
            "template \"quadruped\" was removed; start with `new --template blank` (default) and author the target anatomy (`describe --examples` shows small edits)"
        ),
        other => bail!("unknown template {other}; have blank (use `new --template blank`)"),
    };
    let mut v: Value = serde_json::from_str(text)?;
    v["name"] = json!(name);
    Ok(v)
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
/// - Explicit segment arrays (`["motion", "clips", "canter", "tracks", "bone:tail_1.rotation"]`)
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
/// (such as `bone:tail_1.rotation` inside `tracks`) into a nested sub-object,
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
            let in_track_map = matches!(prev, Some("tracks"));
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
                    | (_, Some("tracks" | "offsets" | "landmarks" | "ratios"))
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
                        "radii" | "sections" | "sectionsFront" | "skinSpread" | "offset" | "rot" | "segments" | "joints" | "shapes"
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

// Field edit operations must not silently ignore a supplied field.
fn edit_fields<'a>(op: &'a Value, allowed: &[&str]) -> Result<Option<&'a str>> {
    let obj = op.as_object().context("op must be an object")?;
    for key in obj.keys() {
        ensure!(allowed.contains(&key.as_str()), "unused field {key:?} on this op");
    }
    op.get("uid").map(|u| u.as_str().filter(|s| !s.is_empty()).context("uid must be a nonempty string")).transpose()
}

fn edit_path(raw: &Value) -> Result<(Vec<Seg>, bool)> {
    if let Some(p) = raw.as_str() {
        ensure!(p.starts_with('/') || !p.contains('/') || p.contains('.'),
            "malformed path {p:?}: use a JSON Pointer such as /parts/0/offset or a dot path such as parts.0.offset (use a path array for literal keys)");
        if !p.starts_with('/') {
            // The legacy parser skips empty dot segments. On an edit that
            // could silently address a different field from what was written.
            let (mut present, mut escaped) = (false, false);
            for c in p.chars() {
                if escaped {
                    present = true;
                    escaped = false;
                } else if c == '\\' {
                    present = true;
                    escaped = true;
                } else if c == '.' {
                    ensure!(present, "malformed dot path {p:?}: empty segment; use a JSON Pointer or path array");
                    present = false;
                } else {
                    present = true;
                }
            }
            ensure!(present, "malformed dot path {p:?}: empty segment; use a JSON Pointer or path array");
        }
    }
    parse_path(raw)
}

fn unique_edit_item(next: &mut Value, uid: &str) -> Result<(&'static str, usize)> {
    let count = ["limbs", "parts", "spine"].iter().map(|key|
        j::arr(next, key).iter().filter(|item| j::s(item, if *key == "spine" { "id" } else { "uid" }) == Some(uid)).count()).sum::<usize>();
    ensure!(count <= 1, "ambiguous uid {uid:?}: use a root path for a field edit, or make the identifier unique before removing the whole item");
    find_item(next, uid)
}

/// Delete an existing value without creating any intermediate containers.
fn remove_at(v: &mut Value, segs: &[Seg], pointer: &str) -> Result<Value> {
    let (last, parents) = segs.split_last().context("remove needs a nonempty path")?;
    let mut target = v;
    for k in parents {
        target = match (target, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get_mut(n),
            (Value::Array(a), Seg::Index(i)) => a.get_mut(*i),
            (Value::Array(a), Seg::Token(s)) => canonical_index(s).and_then(|i| a.get_mut(i)),
            _ => None,
        }.with_context(|| format!("cannot remove {pointer}: parent path does not exist"))?;
    }
    let removed = match (target, last) {
        (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.shift_remove(n),
        (Value::Array(a), Seg::Index(i)) if *i < a.len() => Some(a.remove(*i)),
        (Value::Array(a), Seg::Token(s)) => canonical_index(s).filter(|i| *i < a.len()).map(|i| a.remove(i)),
        _ => None,
    };
    removed.with_context(|| format!("cannot remove {pointer}: path does not exist"))
}

fn scale_value(v: &Value, f: f64) -> Value {
    match v {
        Value::Number(n) => json!(to_precision(n.as_f64().unwrap() * f, 10)),
        Value::Array(a) => Value::Array(a.iter().map(|x| scale_value(x, f)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), scale_value(x, f))).collect()),
        other => other.clone(),
    }
}

const EDIT_EXAMPLE: &str = r#"[{"op":"set","path":"/clay/voxel","value":0.01},{"op":"scale","uid":"fore","path":["radii"],"factor":0.9}]"#;
const SCULPT_EDIT_EXAMPLE: &str = r#"[{"op":"sculptAdd","item":{"id":"soften","op":"inflate","mask":{"sphere":[0,0,0]},"strength":0.01}},{"op":"sculptAdd","item":{"id":"other","op":"inflate","mask":{"sphere":[0,0,0]}}},{"op":"sculptMove","id":"other","index":0},{"op":"sculptToggle","id":"soften","enabled":false},{"op":"sculptSet","id":"soften","field":"strength","value":0.02},{"op":"sculptRemove","id":"other"}]"#;

/// OPS.json syntax shared by apply and try; list the fields once, under apply.
pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "apply" { return vec![]; }
    vec![
        ("", format!(r#"OPS.json: array of edit objects or {{"ops":[...]}}. Edits run in order on a copy, then the result is validated and laid out.
set: {{op:"set", path, value, uid?}}; value required (explicit null sets null). uid optionally scopes path to one exact limb/part UID or spine station id, otherwise recipe root. scale: {{op:"scale",path,factor?,uid?}}; finite factor default 1; requires existing number or array, scales nested numeric values; nonnumeric leaves preserved.
path: nonempty JSON Pointer string (/motion/clips/walk/tracks/bone:tail_1.rotation; ~0=~, ~1=/), segment array (string=object key, integer=array position), or dot path (\. literal dot, \\ literal backslash). JSON strings must escape each backslash. Array indexes zero-based. Literal dotted track keys cannot be split into objects; numeric-looking ambiguous missing parents require explicit segment array or initialize object/array first. Missing parents can be created by set; existing scalars cannot be traversed.
add: {{op:"add",to:"parts"|"limbs"|"spine",item,index?}}; index nonnegative integer, default append, too-large clamped to end.
remove: {{op:"remove",uid?,path?}}; existing field/path only, missing parent/value errors; without path remove whole unique UID/station id. Whole limbs/parts/spine rows must be removed by uid, not root path. uid plus path addresses fields relative to that item. Cannot remove a host with mounted dependants or incoming connect references until changed.
rename: {{op:"rename",uid,to}}; limb/part only. Renames UID, propagates known mounts, connects, layer references, drivers and resolved bones/regions. Result must still validate.
Sculpt stack edits (see help apply sculpt): sculptAdd, sculptRemove, sculptMove, sculptToggle, sculptSet.
Revision-checked topology ops (addPair, swapTip, swapCore and topology-specific operations) are not ordinary apply/try edits; use rig resolve --ops and its commit workflow.
Example (uid must exist): {}"#, EDIT_EXAMPLE)),
        ("sculpt", format!(r#"Sculpt edit operations refer to unique sculpt.ops[].id, not a mesh vertex or array index. Each is an object:
sculptAdd: {{op:"sculptAdd",item,index?}}; item is full sculpt op object with unique id; optional nonnegative index default append, clamped to end.
sculptRemove: {{op:"sculptRemove",id}} deletes that op.
sculptMove: {{op:"sculptMove",id,index}}; required nonnegative integer, final position after removal, clamped to end.
sculptToggle: {{op:"sculptToggle",id,enabled?}}; true/false explicitly sets, omitted flips effective current state (default enabled=true).
sculptSet: {{op:"sculptSet",id,field,value?}}; sets top-level op field; null or omitted value removes it. id cannot be changed in place; remove/add instead.
Unknown target id is refused; duplicate sculptAdd id refused. Full authored op schema is available via describe --field sculpt.ops and its exact fields.
Example exercising all five ops (requires suitable mask/recipe for actual clay):
{}"#, SCULPT_EDIT_EXAMPLE)),
    ]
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
                    let (keys, is_dot_path) = edit_path(raw_path)?;
                    let uid = if name == "set" { edit_fields(op, &["op", "uid", "path", "value"])? } else { edit_fields(op, &["op", "uid", "path", "factor"])? };
                    let (prefix, target): (Option<(&str, usize)>, &mut Value) = match uid {
                        Some(u) => { let (k, i) = unique_edit_item(&mut next, u)?; (Some((k, i)), &mut next[k][i]) }
                        None => (None, &mut next),
                    };
                    if is_dot_path {
                        guard_dotted_key(target, prefix, &keys)?;
                    }
                    let pointer = format_pointer(prefix, &keys);
                    let before = get_at(target, &keys).cloned();
                    let value = if name == "scale" {
                        let f = op.get("factor").map(|v| v.as_f64().filter(|f| f.is_finite()).context("scale factor must be a finite number")).transpose()?.unwrap_or(1.0);
                        match &before {
                            Some(Value::Number(_)) | Some(Value::Array(_)) => scale_value(before.as_ref().unwrap(), f),
                            _ => bail!("{pointer} is not numeric"),
                        }
                    } else { op.get("value").cloned().context("set needs a value (write null explicitly to set null)")? };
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
                    let tip = op.get("tip").context("swapTip needs a tip: a built-in id, a tip object, or null")?;
                    let before = swap_tip(&mut next, uid, tip)?;
                    changes.push(json!({"op": name, "uid": uid, "before": before, "after": tip}));
                }
                "swapCore" => {
                    ensure!(revision_checked, "rig.revisionRequired: preview swapCore with rig resolve");
                    let body = op.get("body").context("swapCore needs a body object")?;
                    let id = j::s(body, "part").context("swapCore body needs part")?;
                    ensure!(BODY_IDS.contains(&id), "unknown core {id}");
                    let before = next["body"].clone();
                    let axial = id != "radial_body";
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
                    let uid = edit_fields(op, &["op", "uid", "path"])?;
                    if let Some(raw_path) = op.get("path") {
                        let (keys, is_dot_path) = edit_path(raw_path)?;
                        let root_list = matches!(keys.first().and_then(Seg::as_str), Some("parts" | "limbs" | "spine"));
                        ensure!(!(uid.is_some() && root_list), "remove with uid needs a relative path, not a root parts/limbs/spine path; omit uid to use the root path");
                        ensure!(!(uid.is_none() && root_list && keys.len() <= 2), "remove whole limbs, parts or spine stations by uid, without path");
                        let (prefix, target): (Option<(&str, usize)>, &mut Value) = match uid {
                            Some(u) => { let (k, i) = unique_edit_item(&mut next, u)?; (Some((k, i)), &mut next[k][i]) }
                            None => (None, &mut next),
                        };
                        if is_dot_path { guard_dotted_key(target, prefix, &keys)?; }
                        let pointer = format_pointer(prefix, &keys);
                        let before = remove_at(target, &keys, &pointer)?;
                        changes.push(json!({"op":"remove","uid":uid,"path":raw_path,"pointer":pointer,"before":before}));
                        return Ok(());
                    }
                    let uid = uid.context("remove needs uid for a whole item or path for a field")?;
                    let (key, i) = unique_edit_item(&mut next, uid)?;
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
                    let before = layout(&Recipe::from_value(next.clone())?);
                    next[key][i]["uid"] = to.clone();
                    if let Some(parts) = next.get_mut("parts").and_then(Value::as_array_mut) {
                        for p in parts {
                            for field in ["on", "onLimb"] {
                                if j::s(p, field) == Some(uid.as_str()) { p[field] = to.clone(); }
                            }
                        }
                    }
                    // So does the order of overlapping pieces.
                    for p in next.get_mut("parts").and_then(Value::as_array_mut).into_iter().flatten() {
                        match p.pointer_mut("/layer/over") {
                            Some(t @ Value::String(_)) if *t == uid.as_str() => *t = to.clone(),
                            Some(Value::Array(a)) => for t in a.iter_mut().filter(|t| **t == uid.as_str()) { *t = to.clone(); },
                            _ => {}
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
                    // So do the drivers that pose a limb or move a row by its uid.
                    if let Some(name) = to.as_str() {
                        for d in next.pointer_mut("/motion/drivers").and_then(Value::as_object_mut).into_iter().flat_map(|d| d.values_mut()) {
                            let Some(moves) = d.get_mut("moves").and_then(Value::as_object_mut) else { continue };
                            *moves = std::mem::take(moves).into_iter().map(|(k, v)| {
                                let row = k.strip_prefix("row:").and_then(|r| r.strip_prefix(uid.as_str())).filter(|r| r.starts_with('.')).map(|ch| format!("row:{name}{ch}"));
                                // A driver for one side names it: pose:UID_L.
                                let pose = ["", "_L", "_R"].iter().find(|s| k == format!("pose:{uid}{s}")).map(|s| format!("pose:{name}{s}"));
                                (row.or(pose).unwrap_or(k), v)
                            }).collect();
                        }
                    }
                    if let Some(name) = to.as_str() {
                        if key == "limbs" { crate::topology::rename_limb(&mut next, &uid, name); }
                        crate::topology::rename_region(&mut next, &uid, name);
                    }
                    let bones = crate::topology::rename_bones(&mut next, &uid, to.as_str().unwrap_or(""), before)?;
                    let mut change = json!({"op": "rename", "uid": uid, "to": to});
                    if !bones.is_empty() { change["bones"] = json!(bones); }
                    changes.push(change);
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

/// Replace a limb's tip: a built-in id (`hoof`, `paw_digitigrade`), or a tip
/// object with its own shapes and hinges. `null` removes it.
fn swap_tip(recipe: &mut Value, uid: &str, tip: &Value) -> Result<Value> {
    if !j::arr(recipe, "limbs").iter().any(|l| l["uid"] == uid) {
        if let Some(i) = j::arr(recipe, "parts").iter().position(|p| p["uid"] == uid && p["mount"]["socket"].is_string()) { return swap_seated(recipe, i, uid, tip); }
    }
    let (index, limb) = recipe["limbs"].as_array_mut().context("rig.noLimbs")?
        .iter_mut().enumerate().find(|(_, l)| l["uid"] == uid)
        .ok_or_else(|| Diagnostic::error("rig.unknownLimb", uid, "/limbs",
            format!("No limb named {uid}"), "Select a UID from rig resolve"))?;
    let next = match tip { Value::String(id) => json!({"part": id}), Value::Object(_) | Value::Null => tip.clone(), _ => bail!("rig.invalidTip: give a tip id or a tip object") };
    if !next.is_null() {
        let id = next["part"].as_str().unwrap_or("");
        if id != "prims" && !TIP_IDS.contains(&id) && !gb_parts::prims::TIP_PRESETS.contains(&id) {
            return Err(Diagnostic::error("rig.unknownTip", uid, format!("/limbs/{index}/tip/part"), format!("there is no tip {id:?}"),
                &format!("Use prims with your own shapes, or {}", [TIP_IDS, gb_parts::prims::TIP_PRESETS].concat().join(", "))).into());
        }
    }
    let before = limb["tip"].clone();
    if next.is_null() { limb.as_object_mut().unwrap().remove("tip"); } else { limb["tip"] = next; }
    Ok(before)
}

/// Replace the shape of a part seated on an authored joint's socket. Its uid,
/// socket and connection stay.
fn swap_seated(recipe: &mut Value, index: usize, uid: &str, tip: &Value) -> Result<Value> {
    let id = j::s(tip, "part").or(tip.as_str()).unwrap_or("");
    if !["prims", "blob"].contains(&id) || !tip.is_object() {
        return Err(Diagnostic::error("rig.unknownTip", uid, format!("/parts/{index}/part"), format!("{uid} is a part on a socket and cannot use tip {tip}"),
            "Give a file with a prims or blob shape").into());
    }
    let part = recipe["parts"][index].as_object_mut().context("part must be an object")?;
    let mut before = json!({});
    for key in ["part", "params", "orient", "inset", "offset"] {
        if let Some(v) = part.remove(key) { before[key] = v; }
        if let Some(v) = tip.get(key) { part.insert(key.into(), v.clone()); }
    }
    Ok(before)
}

pub fn bind_for_u(recipe: &Recipe, u: f64) -> Result<Value> {
    Ok(recipe.spine()?.bind_for_u(u))
}

#[derive(Default, Clone, Debug)]
pub struct Where { pub uid: Option<String>, pub u: Option<f64>, pub theta: Option<f64>, pub depth: Option<f64>, pub bind: Option<Value>, pub on: Option<String>, pub on_limb: Option<String>,
    /// A socket label on an authored joint: the part is seated there.
    pub socket: Option<String> }

pub fn attach_item(recipe: &Value, shape: &Value, w: &Where) -> Result<(Value, Value)> {
    let mut item = shape.clone();
    if let Some(u) = &w.uid { item["uid"] = json!(u); }
    if let Some(limb_uid) = &w.on_limb {
        // A shape with an orient stands on the limb's surface; others end it.
        let surface = item.get("orient").is_some();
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
            for key in ["params", "forward", "up", "contactMode"] {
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
    let (side, theta, depth) = contour.unwrap_or_else(|| gb_core::curve::section_inverse(&f.section, dot(d, f.lateral), dot(d, f.up)));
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
        "side": if side > 0.0 { "left (+lateral)" } else { "right (-lateral, mirror of the left mount across the local midplane)" },
        "trunkBone": lay.trunk.bone_at(spine.bind_arc(&bind)?),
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


#[cfg(test)]
#[test]
fn remove_is_not_set_null_and_array_remove_shifts_only_the_named_element() {
    let r=json!({"motion":{"include":["walk","run","idle"]},"probe":true});
    let (out,changes)=edit_ops(&r,&[
        json!({"op":"set","path":"probe","value":null}),
        json!({"op":"remove","path":["motion","include",1]})
    ],false).unwrap();
    assert_eq!(out["probe"],Value::Null);
    assert!(out.get("probe").is_some());
    assert_eq!(out["motion"]["include"],json!(["walk","idle"]));
    assert_eq!(changes[1]["before"],"run");
    let (removed,_)=edit_ops(&out,&[json!({"op":"remove","path":"probe"})],false).unwrap();
    assert!(removed.get("probe").is_none());
    assert_eq!(r["probe"],true);
    let ambiguous=json!({"parts":[{"uid":"x","offset":[1,2,3]}],"spine":[{"id":"x","offset":[0,0,0]}]});
    assert!(format!("{:#}",edit_ops(&ambiguous,&[json!({"op":"remove","uid":"x","path":"offset"})],false).unwrap_err()).contains("ambiguous uid"));
    assert!(format!("{:#}",edit_ops(&ambiguous,&[json!({"op":"remove","uid":"x"})],false).unwrap_err()).contains("make the identifier unique"));
    let (field,_)=edit_ops(&ambiguous,&[json!({"op":"remove","path":"/parts/0/offset"})],false).unwrap();
    assert!(field["parts"][0].get("offset").is_none());
    assert_eq!(field["spine"][0]["offset"],json!([0,0,0]));

    let dotted=json!({"map":{"name.with.dot":1,"a/b":2,"":3}});
    let (changed,_)=edit_ops(&dotted,&[
        json!({"op":"remove","path":r"map.name\.with\.dot"}),
        json!({"op":"remove","path":"/map/a~1b"}),
        json!({"op":"remove","path":["map",""]})
    ],false).unwrap();
    assert_eq!(changed["map"],json!({}));
}

#[cfg(test)]
mod edit_file_help_tests {
    use super::*;

    #[test]
    fn documented_examples_use_actual_edit_operations() {
        let recipe=json!({"clay":{"voxel":0.02},"limbs":[{"uid":"fore","radii":[0.1,0.2]}]});
        let edits: Vec<Value>=serde_json::from_str(EDIT_EXAMPLE).unwrap();
        let (next,changes)=edit_ops(&recipe,&edits,false).unwrap();
        assert_eq!(changes.len(),2);
        assert_eq!(next["clay"]["voxel"],0.01);
        assert_eq!(next["limbs"][0]["radii"],json!([0.09,0.18]));
        let edits: Vec<Value>=serde_json::from_str(SCULPT_EDIT_EXAMPLE).unwrap();
        let (next,changes)=edit_ops(&recipe,&edits,false).unwrap();
        assert_eq!(changes.len(),6);
        assert_eq!(next["sculpt"]["ops"].as_array().unwrap().len(),1);
        assert_eq!(next["sculpt"]["ops"][0]["id"],"soften");
        assert_eq!(next["sculpt"]["ops"][0]["enabled"],false);
        assert_eq!(next["sculpt"]["ops"][0]["strength"],0.02);
        assert!(edit_ops(&recipe,&[json!({"op":"sculptMove","id":"missing","index":0})],false).is_err());
        let sections=file_help("apply");
        assert_eq!(sections.len(),2);
        assert!(sections.iter().all(|(_,section)|section.len()<4000));
        assert!(file_help("try").is_empty());
        assert!(file_help("rig resolve").is_empty());
    }
}
