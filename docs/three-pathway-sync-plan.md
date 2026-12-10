# Plan: synchronize the Rust, Three.js, and Blender pathways

**Status: proposed.** This document describes future work, not commands that already exist.

## Decision

Make this repository the front door for three supported authoring paths. Share the brief, artifact contract, and review experience. Keep one implementation responsible for each build. “Sync” means a compatible handoff and shared evidence, not bidirectional recipe conversion, a unified mesh format for internal editing, or three implementations that must produce the same mesh.

| Path | Use it for | Editable source of truth | Deliverable |
| --- | --- | --- | --- |
| Rust | Default agent-led build for standalone rigged creatures and reusable modeled parts | Rust recipe, inputs and run state | Standard GLB, short MP4 from that export, asset sidecar and review evidence |
| Three.js | First-class native authoring for procedural scenery, effects, props or browser-native assets; optional GLB inspection is separate | Scene/module source and pinned dependencies | Runnable browser asset or scene; GLB only where the deliverable exports cleanly |
| Blender | Existing native Blender builds and optional human/AI finishing after a Rust build | Original Blender recipe for a native build; editable `.blend` once a handoff becomes the working scene | Editable `.blend` plus re-exported GLB when requested |

A default creature brief should go to Rust without extra human steps. Internal agent iterations are fine; the person should not have to fit parts or pick every candidate. Route to native Three.js for runtime behavior that should stay procedural. Route to Blender when the requested work is on an existing Blender asset or the person explicitly wants an editable finishing pass. Pin the choice at project start, allow an explicit override, and report unsupported requirements instead of silently switching builders.

### Starting point

- The current [Blender workflow](../AGENTS.md) already builds and exports native scenes. [Local workspaces](workspace.md) separate inputs, scratch builds and saved snapshots. [The GLB toolkit](glb-toolkit.md) already provides `pf look`, `pf audit` and `pf ship`; the latter has a one-armature/named-NLA-track contract to verify before reusing it for Rust imports.
- [Globberator-rs](https://github.com/nsb1014/globberator-rs) already has CLI/MCP entry points, a numbered candidate loop, GLB output, and review reports. Wrap those interfaces; do not create a second Rust runner or candidate store in main.
- [Globberator-3js](https://github.com/nsb1014/globberator-3js) is frozen as the Rust port's reference. Reuse selected viewer or authoring pieces at a pinned revision where useful. Do not reactivate its full creature generator or dual-maintain Rust/JS geometry and motion parity.

## What to share

1. **Brief.** Define a small versioned JSON envelope for the asset type, references and measurable style targets, required actions, and requested outputs. Record the requested backend override if present. Actions have a stable name, loop/one-shot intent and, where relevant, root-travel/contact intent. Treat required actions as acceptance criteria, not instructions to use particular stock parts. An adapter may translate the brief but owns its own recipe. Existing recipes keep working as-is.
2. **Delivery manifest.** Record the resolved pathway and version, input hashes, the source revision, output paths and hashes, and evidence paths. Use project-relative paths for portability. GLB deliveries record units/orientation, clips, loop intent, sockets or target names where present, and which vertex/rig checks actually ran. Mark required actions as supported, produced, verified or missing as separate facts. For a native JS scene, record the entry point, pinned runtime and scene-specific checks; don't pretend it has GLB clips.
3. **Review.** Agents use contact sheets, clip strips and checks during iteration. The default human handoff for an animated GLB is the GLB and a short MP4 rendered from that exact export, with no viewer launch or extra approval step. Compare the exact candidate artifacts, not a viewer-only rebuild. Lock scale, camera, background and lighting for A/B renders. Keep existing native reports and normalize only common fields. Fail clear contract violations such as missing required clips. Treat stretch, pinch and contacts as evidence to inspect in the relevant motions; passing structural checks does not establish likeness.
4. **Workspace.** Reuse `work/` for briefs and editable source, `scratch/` for candidates, and `saved/` for named immutable handoffs. Record the chosen backend and pin in project metadata. Link the backend-owned candidate IDs and reports rather than copying the entire run tree. Generated builds, imported binaries and benchmarks stay outside the framework checkout by default.

## Implementation order and exit checks

### 0. Shorten the agent guide and clarify the review loop

- **Route by task in `AGENTS.md`.** Start with three entries: build from a brief, edit an existing asset, or verify a delivery. For each, give the first command or guide, the expected output, and when to stop. Use the backend and source already present for edits. For a new build, tell agents when to reuse, adapt, or make a build-local part. Keep command variants, detailed checkpoints, and deformation examples in the linked reference docs rather than loading every rule for every task. Document only routes that are available; add new routes to the guide as they ship.
- **Use one candidate review convention, not one candidate store.** Make a bounded change, inspect it against the last accepted revision, then accept or reject it with a short note. Example: “Candidate 03 vs 02; moved the ear root up; side view and gallop at 0.42 s show a cleaner join; accept 03.” On rejection, continue from the last accepted revision. Reuse Rust’s run IDs and Blender’s existing review/saved revisions. Use equivalent revision references for Three.js without requiring an identical command interface. No human checkpoint between candidates by default.
- **Separate delivery blockers from review findings.** A GLB that fails a clean reimport or lacks a required clip cannot ship as complete. Stretch or compression measurements point the agent to a joint and frame; inspect the pose and playback before deciding whether the result needs a fix. A visible fold or detached part can still fail the brief even when automated checks pass. Record what was verified and what remains unresolved instead of handing over a green report alone.
- **Exit:** Compare the current and shortened instructions on held-out, reference-led work using the same lower-cost model, brief and tool access. Check that it picks the correct route, adapts or makes a part when stock cannot fit, and submits the requested result without human fitting or nudges. Include a small edit and a verify-only case to confirm neither triggers a full rebuild. Record time to first valid result, unnecessary steps, and the quality of the final evidence. The first follow-up is docs-only; no new runner or gate is required.

### 1. Main front door + Rust + MP4 review

- Add a backend-neutral launcher in main which works with neither Blender nor `bpy` installed on the Rust route. Resolve an explicit local binary or pinned release, record its version, and fail clearly if missing or incompatible. No automatic network installs or silent fallback in the initial slice.
- Map to Rust's documented JSON CLI/run commands. Capture the accepted GLB, sidecars and review assets in the workspace manifest. Leave existing `pf` commands, install flow, recipes and examples untouched.
- Reuse Rust’s headless review pipeline. Render a short MP4 that shows the required motion from the accepted GLB itself, and record the source GLB hash with the video. Return the GLB and MP4 without launching a browser or requiring a web build, Node viewer install, or human review checkpoint. Keep contact sheets and detailed reports available alongside them.
- **Exit:** At pinned versions, agent completes one representative asset through the launcher, can reject and roll back a candidate, delivers an accepted GLB and matching MP4 with the web viewer unavailable. Check the GLB reimports offline, the requested clips move, and the video shows representative motion from the same GLB. Cover missing binaries and failed builds without overwriting an accepted asset. Confirm main's existing Blender tests continue to pass.

### 2. Native Three.js as an authoring path

- Add one small explicit JS source entry point for browser-native authoring, separate from the GLB reviewer. Ship source plus a runnable preview. It can instantiate Rust or imported GLB modules next to native scene geometry. A scene is a runnable deliverable; make static GLB export an opt-in for compatible pieces, not a prerequisite for scene delivery.
- **Exit:** From one brief, build a small underwater environment with a native procedural seabed/landmark and an external or Rust-built prop. Verify it loads with the pinned runtime offline, shows the intended scale and orientation, and preserves the declared runtime behavior. Record render calls, triangle count and representative browser load/iteration time. Do not require Blender or a duplicated procedural creature engine.

### 3. Rust → Blender for optional human/AI passes

- Start by importing the accepted Rust GLB into a clean Blender scene with a thin setup script, not by writing a new exporter or rerunning geometry generation in Blender. Start with one skin/armature and the selected review LOD. Preserve names, weights, rest pose, materials, hierarchy and baked actions. Preserve sockets/metadata explicitly if the importer doesn't round-trip them. Organize a neutral opening pose, named editable actions and the selected clips for export. Generated control rigs, constraints and original sculpt history are not promised by GLB; add native controls only when the test identifies a need.
- Save an editable copy separately. After handoff, that scene is authoritative for Blender edits. Human and agent make bounded edits on copies/revisions of the same scene, preview before/after, and keep unrelated actions/meshes intact. Before re-export, verify `pf ship` handles the actual scene; extend only gaps shown by the spike (for example, intentionally rigid attached meshes). Keep the accepted Rust recipe and GLB as a reproducible baseline. No Blender → Rust edit sync.
- **Exit:** Import a Rust beagle, edit targeted shoulder weights or a named ear action in Blender, export and reimport the GLB, and compare unedited clips, joint identities, clip durations, materials and sampled transforms against the baseline. Confirm the edited region changes as intended, the source GLB hash is unchanged, and the new GLB plays after a clean reimport. Render a fresh MP4 from the new export when delivering animated work.

### 4. Bring your own GLB; defer provider adapters

- Let any pathway reference a user-supplied local GLB, whether modeled by hand or generated by Hunyuan3D or a similar tool. Keep the original immutable. Record origin, provenance/credit as supplied, and the hash. Inspect units/orientation, bounds, mesh/texture budgets, materials, and any existing skin or clips. Apply scale/orientation corrections in the instance transform or a separate normalized copy; don't rewrite the original.
- Support **place as a static prop** and **rigid mount to a named socket/bone** first. A mount should follow one transform during playback without becoming part of the host's deforming skin. Keep mounts separate from the clay merge. Preserve already rigged imports as authored unless explicitly editing the rig. Auto-retopology, auto-rigging, skin transfer and retargeting are separate projects, not a result of loading a file.
- **Exit:** Load one generated prop in the browser and mount the same source on a Rust rig. Check transform/scale, material preservation, socket following in motion, and export/reimport. Invalid files and nonexistent sockets fail clearly; the previous accepted asset still opens. Support a clean handoff without a provider account or network dependency.
- Consider an optional provider adapter only after repeated use shows that generation from inside a single brief is the bottleneck. A provider would emit the same import artifact and provenance using explicit cost/permission controls; it would not become a fourth build path.

### Optional follow-up: web detail review

- Add an opt-in Three.js command or link that opens the exact saved GLB when a person or agent needs to orbit a join, stop on a difficult pose, or compare candidates interactively. Support fixed-view A/B comparison, clip selection, normalized-time scrub and explicit loop/one-shot controls. Never rewrite inputs.
- **Exit:** Open Rust and Blender exports offline, compare two revisions at the same clip time, and inspect an attachment from more than one angle. Verify that disabling or omitting the viewer leaves the default Rust build and MP4 handoff unchanged. This is not a blocker for any numbered milestone or for native Three.js authoring.

## Evidence required before broadening scope

| Check | What it tells us |
| --- | --- |
| Existing beagle, moth and manta outputs via their own recipes; compare compatible exported poses and clips | Catches presentation, import and animation regressions without claiming recipe parity |
| One new reference-led creature brief, requesting characteristic locomotion and a distinct secondary action | Tests the actual goal: one human submission to a rigged GLB with no human fitting; log missing actions, visual failures, number of candidate iterations, elapsed time and any intervention |
| Native JS environment and external prop | Tests that a runtime-native path can ship something useful without baking the whole scene to GLB |
| Blender handoff with one specific human/agent edit | Tests editability and preservation rather than just whether an import succeeds |

Use held camera/pose comparisons and neutral asset-specific review criteria. Keep benchmark assets out of the repo apart from tiny reusable fixtures; use existing showcase sources unchanged. A green validation report is insufficient if the result does not match the brief or deform believably. If the new brief still requires manual repairs, record where and why before expanding the architecture.

**Out of scope for this plan:** merging the repositories, replacing the current Blender route, maintaining duplicate full creature builders, mandatory game-engine dependencies, live/bidirectional scene sync, or a Hunyuan integration in the first implementation.
