# Plan: Rust builds with an optional Blender handoff

**Status: proposed.** This document describes future work, not commands that already exist.

## Decision

Make this repository the front door. Start new standalone creature builds with Rust. When the person wants to finish an asset in Blender, convert the accepted Rust output into an editable Blender scene with as little loss as possible. Keep native Blender builds for existing Blender assets. Three.js is not a build path; it returns only as an optional web viewer for inspection when Blender isn't wanted.

| Path | Use it for | Editable source of truth | Deliverable |
| --- | --- | --- | --- |
| Rust (default) | New standalone rigged creatures | Rust recipe and run state | GLB, `review.mp4` and contact sheet rendered from that GLB, asset sidecar |
| Rust → Blender (optional) | Human or agent finishing of an accepted Rust asset | The handoff `.blend`, once created | Editable `.blend`, re-exported GLB, fresh MP4 |
| Blender (native) | Work on existing Blender assets and recipes | Blender recipe, or the authored `.blend` | Editable `.blend` plus GLB when requested |

A default creature brief goes to Rust without extra human steps. The agent iterates on its own, with no human checkpoint between candidates, and the person approves or returns the finished GLB and MP4 once at the end. This matches the final gate Rust already reports in `run finish`. Pin the path at project start, allow an explicit override, and report unsupported requirements instead of silently switching builders. There is no conversion in the other direction: Blender edits do not flow back into a Rust recipe.

### Starting point

The Blender, Three.js and Rust workflows have already been tested extensively. Rust was built with issues from both earlier repositories in mind. Treat it as the default for standalone agent-led builds, not as a candidate that has to win another comparison. Do not rerun a backend or model comparison for this plan.

- **Main (Blender).** The [agent guide](../AGENTS.md) already routes by task in a short table. [Local workspaces](workspace.md) separate `work/`, `scratch/` and `saved/`. [The GLB toolkit](glb-toolkit.md) provides `pf look`, `pf audit` and `pf ship`. Ship expects one armature and clips as named NLA tracks, writes only meshes bound to the armature, and records provenance.
- **[Globberator-rs](https://github.com/nsb1014/globberator-rs).** A JSON CLI and an MCP server (`globberator mcp`), a run loop (`run init`, `candidate`, `accept`, `reject`, `finish`), and `run finish`, which builds the GLB, runs five hard checks and renders `final/review.mp4` from the exported GLB. `video --glb FILE` renders any GLB. `build --dense` writes one full-resolution skinned clay mesh with vertex colours instead of three detail levels with baked textures. Sockets are leaf bones. Per-clip loop, travel and event data and the asset sidecar are stored as glTF extras. Clips are baked at the recipe's motion frame rate (30 fps by default). There are no tagged releases, and MP4 output needs ffmpeg.
- **Rust stays unaware of main.** Main depends only on Rust's documented commands and output files at a recorded commit. This plan needs no changes and no planning documents in the Rust repository. Anything Rust should offer for its own sake (see the open decision in step 2) is an ordinary Rust feature, proposed there on its merits.
- **[Globberator-3js](https://github.com/nsb1014/globberator-3js)** is frozen as the reference for the Rust port. Don't reactivate its generator. Only the optional viewer may reuse its viewer code, at a pinned revision.

## What to share

1. **Brief.** A small versioned JSON envelope: asset type, references, measurable proportion targets, required actions and requested outputs, plus any requested path override. Each action has a stable name, loop or one-shot intent and, where relevant, root travel and contact intent. Required actions are acceptance criteria, not instructions to use particular stock parts. Each path translates the brief into its own recipe. Existing recipes keep working as they are.
2. **Delivery manifest.** The resolved path, the binary or framework commit, input hashes, output paths and hashes, and evidence paths, all relative to the project. For a GLB: units and orientation, clips with loop intent, sockets, which checks ran, and for each required action whether it is supported, produced, verified or missing. A Blender handoff also records the source GLB hash, the importer settings and the result of the untouched round trip (step 2).
3. **Review.** Agents use contact sheets, clip strips and checks while iterating. The human handoff for an animated asset is the GLB plus an MP4 rendered from that exact file. Compare exact candidate files, not a viewer-only rebuild. Keep scale, camera, background and lighting fixed for before/after renders. Keep each path's native reports and normalise only the shared fields.
4. **Workspace.** `work/` holds the brief and editable source, `scratch/` holds candidates and Rust run folders, and `saved/` holds named, immutable handoffs. Record the chosen path in project metadata. Link Rust run IDs and reports rather than copying the whole run folder. Generated builds and binaries stay outside the framework checkout.

## Implementation order and exit checks

### 0. Add the Rust route to the agent guide

- Add a **New creature (Rust)** row to the existing task table in `AGENTS.md`, with its first command, expected output and stopping condition. Keep the Blender rows for edits to Blender assets. Add a **Finish in Blender** row only once step 2 ships. Link to Rust's own guide for the build loop instead of copying it.
- **Candidate notes.** Every path uses one convention: make a bounded change, compare it against the last accepted revision, then accept or reject it with a short note. Example: "Candidate 03 vs 02: moved the ear root up; side view and gallop at 0.42 s show a cleaner join; accept 03." Reuse Rust run IDs and Blender's review revisions. Don't build a second candidate store.
- **Blockers versus findings.** A GLB that fails a clean reimport or lacks a required clip cannot ship. Stretch and compression numbers point to a joint and frame to inspect; they are not verdicts. A visible fold or a detached part fails the brief even when every check passes. Report what was verified and what is still unresolved, not a green report alone.
- **Model note in the README only.** One line for humans: substantial agent-led builds work best with a frontier model. Leave model names out of `AGENTS.md` and this plan, where they go out of date.
- **Done when:** the table covers the Rust route, links to the detailed references and includes the candidate-note example; the README has the model note. Docs only.

### 1. Rust wrapper and MP4 handoff

- **A thin wrapper, not a second runner.** Add one launcher command in main that runs without Blender or `bpy`. It takes an explicit path to a local `globberator` binary and records the binary's hash and, when a Rust checkout path is given, its commit. There are no releases to pin yet, so the launcher downloads nothing.
- **Preflight checks.** Check that the binary runs and answers `help` with the expected commands, and that ffmpeg is available on PATH or through `FFMPEG`. Fail with a clear message before any build when either is missing. No silent fallback to Blender.
- **Reuse `run finish`.** Rust already renders the MP4 from the exported GLB. The wrapper calls Rust's run commands, then copies the GLB, sidecar, `final/review.mp4`, the contact sheet and `summary.json` into a named `saved/` handoff with hashes, and links the run ID. Don't re-render or re-implement video in main. Leave the existing `pf` commands, install flow, recipes and examples untouched.
- **Exit:** with a recorded binary, run an existing Rust example through the launcher on a machine without Blender. Reject one candidate and roll back. Deliver an accepted GLB and MP4 whose recorded GLB hash matches the saved file. Check that the GLB reimports offline and the requested clips move. A missing binary, a missing ffmpeg or a failed build each fail clearly without overwriting an earlier saved handoff. Main's existing Blender tests still pass.

### 2. Rust → Blender handoff, as close to lossless as possible

The handoff opens the accepted Rust asset in Blender with the same mesh, weights, skeleton, clips and metadata, and a later re-export changes only what was edited.

**What to transfer.** Rust's game GLB holds three detail levels with decimated meshes and baked textures. Those are derived products, and editing them in Blender would leave them out of step with each other. Transfer the editable source instead:

- From the accepted recipe at the same recorded commit, run `globberator build RECIPE --dense`. This gives one skinned clay mesh at full resolution, with vertex colours, the same skeleton (socket bones included), the same clips and the same extras. Because colour lives on the vertices, mesh edits leave no baked maps out of date.
- Before importing, check that the dense build matches the accepted game GLB: identical joint names, parents and inverse bind matrices, the same clip names and durations, and sampled joint transforms equal within float tolerance. If they differ, stop and report it. Never import a mismatched rig.
- Keep the accepted game GLB, the recipe and the run unchanged as the reproducible baseline.

**Import with fixed settings.** A thin setup script in main imports with recorded settings, never interactive defaults:

- Merge vertices off, so vertex count and order are preserved. Import the file's normals as custom normals. Import custom properties. Use the bone-direction setting that the round-trip test shows preserves joint transforms exactly, and record it.
- Set the scene frame rate to the recipe's motion frame rate so that every key lands on a whole frame.
- Turn each glTF animation into a named action on its own NLA track, which is the shape `pf ship` expects. Open the scene at the neutral rest pose.
- Store the full sidecar (scene extras: units, sockets, collision, clip metadata) in the `.blend` as a text block. Copy each clip's extras (loop, travel, events, grounded) onto its action as custom properties. Collision shapes are sidecar data, not meshes, so they travel with the sidecar.
- Check that the dense material shows the vertex colours, and fix up the material node if the importer doesn't connect them.

**Prove the round trip before any edit.** Right after importing, export the untouched scene with `pf ship` and compare it with the dense source. This is the losslessness check for that particular asset, and its report becomes the baseline for later comparisons. Compare:

- Exact: joint names, parents and order; vertex and triangle counts and order; clip names; key times; extras.
- Within float or quantisation tolerance: inverse bind matrices, positions, normals, weights (at most four influences per vertex, as in the source) and vertex colours.
- Sampled world transforms for every joint in every clip, at key times and between keys.

Fix whatever this round trip loses before handing the scene over. Then save the editable `.blend` as a separate named handoff.

**Extend `pf ship` only where the round trip shows a gap.** Expected gaps: writing action custom properties back out as per-clip extras, writing the sidecar back to the scene extras with updated hashes, and keeping socket bones that have no weights. Rigidly attached meshes for step 3 also belong here.

**Edit and re-export.** After the handoff, the `.blend` is authoritative for Blender edits. Make bounded edits on revisions of that scene, preview before and after, and leave unrelated actions and meshes alone. The re-export is a dense skinned GLB plus the `.blend`, with a fresh MP4 rendered from the new GLB (Rust's `video --glb` can render it without Blender). Compare the new GLB with the round-trip baseline. Only the edited region and actions should change.

**Open decision: game-ready output after Blender edits.** The Blender export has one dense mesh and no detail levels or baked maps. Options:

1. *Deliver the dense GLB from Blender.* No new work, and enough for editing and many engines. **Recommended first.**
2. *A Rust command that runs its detail-level, bake, socket, collision and gate pipeline on an existing skinned GLB.* This gives Blender-edited assets the same game output as native Rust builds, and it is useful to Rust on its own (for example, for imported rigs). It would be proposed in the Rust repository as an ordinary feature. Main would call it once it exists.
3. *Decimate and bake in Blender.* Rejected: it duplicates Rust's pipeline and its results would drift from it.

**What the handoff cannot keep.** Procedural regeneration from the recipe, Rust's per-candidate run history after the handoff, and generated control rigs or constraints (a GLB carries none). Add native Blender controls only when an edit needs them.

**Exit:** hand off the Rust beagle. The dense-versus-game rig check passes, and the untouched round trip passes every comparison above. Then edit the shoulder weights and one ear action, re-export, reimport cleanly, and confirm that only the edited weights and action changed; that clip extras, sockets and the sidecar survive; that the source GLB hash is unchanged; and that the new MP4 shows the edit.

### 3. Bring your own GLB

- Let a project reference a user-supplied local GLB, whether modelled by hand or generated by Hunyuan3D or a similar tool. Keep the original unchanged. Record origin, credit as supplied, and the hash. Inspect units and orientation, bounds, mesh and texture budgets, materials, and any existing skin or clips. Apply scale and orientation corrections in the instance transform or in a separate normalised copy.
- Support **place as a static prop** and **rigid mount to a named socket or bone**. Mounting happens in the Blender scene, either a handoff scene or a native one: parent the prop to the socket bone so it follows that one transform without joining the deforming skin. Export it with the `pf ship` rigid-mesh support from step 2. Main's launcher doesn't edit meshes, and Rust recipes are not changed to import external meshes. Keep rigged imports as they were authored. Auto-retopology, auto-rigging, skin transfer and retargeting are separate projects.
- **Exit:** mount one generated prop on a handed-off Rust beagle. It follows the socket through a walk cycle, keeps its material and survives export and reimport. An invalid file or a missing socket fails clearly, and the earlier saved handoff still opens. Nothing needs a provider account or network access.
- Consider a provider adapter only if repeated use shows that generating parts from within a brief is the bottleneck. It would produce the same import file and provenance, with explicit cost and permission controls. It would not become another build path.

### Optional: web viewer for inspection

- For people who don't want to open Blender, an opt-in command or link opens an exact saved GLB in a small Three.js viewer, reusing viewer code from the frozen repository at a pinned revision. It supports orbiting, clip selection, scrubbing by normalised time, explicit loop and one-shot playback, and comparing two revisions from a fixed view. It never writes inputs.
- **Exit:** open a Rust GLB and a Blender re-export offline and compare them at the same clip time. Without the viewer, the Rust build and MP4 handoff are unchanged. No numbered step depends on it.

**Out of scope:** merging the repositories, Three.js as a build path, replacing the native Blender route, maintaining duplicate creature builders, Blender → Rust sync, required game-engine dependencies, and a Hunyuan integration in the first implementation.
