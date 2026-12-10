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
- **Rust stays unaware of main.** Main depends only on Rust's documented commands and output files at a recorded commit. This plan needs no changes and no planning documents in the Rust repository. Anything Rust should offer for its own sake (the GLB game pipeline in step 3 and the manifold surface in step 4) is an ordinary Rust feature, proposed there on its merits.
- **[Globberator-3js](https://github.com/nsb1014/globberator-3js)** is frozen as the reference for the Rust port. Don't reactivate its generator. Only the optional viewer may reuse its viewer code, at a pinned revision.

## What to share

1. **Brief.** A small versioned JSON envelope: asset type, references, measurable proportion targets, required actions and requested outputs, plus any requested path override. Each action has a stable name, loop or one-shot intent and, where relevant, root travel and contact intent. Required actions are acceptance criteria, not instructions to use particular stock parts. Each path translates the brief into its own recipe. Existing recipes keep working as they are.
2. **Delivery manifest.** The resolved path, the binary or framework commit, input hashes, output paths and hashes, and evidence paths, all relative to the project. For a GLB: units and orientation, clips with loop intent, sockets, which checks ran, and for each required action whether it is supported, produced, verified or missing. A Blender handoff also records the source GLB hash, the importer settings, the Blender version and the result of the automated round-trip check (step 2).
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

#### What the round-trip spike showed

A spike ran the Rust beagle example (`build --dense`: 77,758 vertices, 49 joints, 5 clips) through Blender 5.3's glTF importer and main's `pf ship`, and compared the result with the source. Both assumptions in the earlier draft were false as things stand, and each has a tested fix:

| Finding | Today | Fix (each verified on the beagle) |
| --- | --- | --- |
| Clip timing | `pf ship` exports in `NLA_TRACKS` mode, which always resamples onto whole scene frames. Rust's locomotion clips are not on a frame grid (walk has 64 keys in 0.7996 s). At Blender's default 24 fps, trot shrank from 0.400 s to 0.375 s, and joints drifted up to 25 mm. Importing at 30 fps fixed the on-grid clips but still left 15 mm of drift on trot. | Blender keeps the exact fractional key times on import. Export in `ACTIONS` mode with `export_force_sampling=False`: all five clips came back with their exact durations and zero joint error, at any scene frame rate. |
| Per-clip extras (loop, events, travel, gait) | The importer drops them; it doesn't put animation extras on actions. `NLA_TRACKS` export would drop them anyway, and `pf ship` sets `export_extras=False`. | The handoff script copies each clip's extras from the source GLB onto its action as a custom property. In `ACTIONS` mode with `export_extras=True`, they came back identical. |
| Scene extras (the asset sidecar) | Imported onto the scene, but dropped by `export_extras=False`. | `export_extras=True`: identical after the round trip. |
| Vertex colours | Imported as 8-bit colours stored per face corner, off by up to 0.002. | Replace them with float colours stored per vertex, read straight from the source GLB's colour data: exact. |
| Stray actions | `ACTIONS` mode exports every compatible action, including scratch copies that aren't on any NLA track. The exporter's action filter isn't available headless. | Export from a temporary copy that keeps only the NLA-track actions, each renamed to its track name. |
| Mesh order and splits | The importer keeps vertex order exactly (with merging off). Before Blender 5, custom normals are stored compressed per face corner (worst error 0.0036, about 0.2 degrees, on the coarse fixture). The exporter splits vertices where corner normals differ: on the 8 edges the Rust mesh shares between four triangles (step 4). | On Blender 5, replace the importer's normals with a float `custom_normal` attribute per vertex, taken from the source. Normals came back within 6e-5 and the vertex count was exact (77,758), even on those edges. On 4.2 to 4.5, allow splits on those edges only, and a 5e-3 normals tolerance. |
| Skin weights | The exporter drops influences of 1e-4 or less and renormalises (hard-coded in 4.2 and 5.3). The largest change was 1.7e-4. | Apply the same rule to both files before comparing weights. Everything else then matched within 1.2e-7. |
| Action names (4.2) | Blender 4.2 imports clip `walk` as action `walk_Beagle` on track `walk`. | Rename each track's action to the track name on import. |
| Joint order and the armature node | Blender writes the joints in depth-first order and adds the armature object (identity transform) as the parent of `root`. | No fix needed. Compare joints by name, and check that the added node is identity. Inverse bind matrices matched to 2.4e-7. |
| Socket bones | Imported as deform bones, so `export_def_bones=True` keeps them. | None needed. |

#### Import

A thin setup script in main imports with recorded settings, never interactive defaults: merging off, normals imported from the file, bone direction `BLENDER`, and the scene frame rate set to the recipe's motion frame rate (30 fps by default), so edits key on the clips' own grid. The importer already puts each clip on its own NLA track. The script then:

- replaces the colour attribute with float colours per vertex, taken from the source;
- copies each clip's extras onto its action;
- stores the source GLB hash, the importer settings and the Blender version on the scene;
- opens the scene at the neutral rest pose.

The full sidecar is already on the scene as an imported custom property. Collision shapes are sidecar data, not meshes, so they travel with it.

#### Export: `pf ship` changes

Add a mode for handoff scenes, or make it the default if main's own tests agree. It exports in `ACTIONS` mode with sampling off and extras on, from a temporary copy that keeps only the clip actions, each named after its track. Bones driven by constraints or IK must be baked to keys first: export without sampling writes keys exactly as they are, so motion driven by a constraint is not evaluated. Ship should refuse to export a clip with live constraints in this mode. Check these options on the oldest Blender main supports (4.2) as well as the newest, because animation data in Blender changed in 4.4.

#### Automated verification

This step needs no person. Add a test script under `tests/blender/` (for example `rust_handoff.py`) that exits non-zero on failure, plus a library function that the handoff command also calls on every handoff.

- **Fixture.** A small dense Rust build committed with a note of the Rust commit and command that made it. The beagle at `--voxel 0.03` is about 1.1 MB with 20,420 triangles. A script regenerates it when a Rust binary is available. A second mode takes `--rust BIN` and runs the full-resolution example, for use before releases.
- **Rig check.** Dense versus game GLB: joint names, parents and inverse bind matrices, clip names and durations, and sampled world joint positions.
- **Untouched round trip.** Import, save, run `pf ship`, then compare the result with the source:
  - *Exact:* joint set and parents (by name); clip names and durations; triangle count; scene and clip extras.
  - *Within tolerance:* positions (1e-6 m); inverse bind matrices (1e-5); normals (1e-3); colours (1e-4); skin weights mapped by joint name (1e-4); world positions of every joint sampled at 240 points across each clip (1e-5 m). Vertices are matched by position, and extra vertices are allowed only on edges of the source mesh shared by more than two triangles.
- **Edit isolation.** Apply a scripted edit (for example, scale one ear-bone key in one clip, or change one vertex group), export, and check that only that clip or those weights changed, and that everything else still passes the round-trip comparison.
- **Negative cases.** A stray action is not exported. A clip driven by a live constraint is refused. A mismatched dense and game rig is refused before import.
- The spike's comparison script (it reads GLB accessors with NumPy and samples clips with the glTF interpolation rules) is a starting point. The repository's own GLB audit code may already cover part of it.

**Edit and re-export.** After the handoff, the `.blend` is authoritative for Blender edits. Make bounded edits on revisions of that scene, preview before and after, and leave unrelated actions and meshes alone. The re-export is a dense skinned GLB plus the `.blend`, with a fresh MP4 rendered from the new GLB (Rust's `video --glb` can render it without Blender). The edit-isolation comparison runs on the real edit too, and its report says what changed.

**What the handoff cannot keep.** Procedural regeneration from the recipe, Rust's per-candidate run history after the handoff, and generated control rigs or constraints (a GLB carries none). Add native Blender controls only when an edit needs them.

**Exit:** the automated test passes on the committed fixture and on the full-resolution beagle, on Blender 4.2 and on the current release. A real edit (shoulder weights and one ear action) on the beagle changes only those, survives a clean reimport, keeps the clip extras, sockets and sidecar, leaves the source GLB hash unchanged, and gets a fresh MP4.

### 3. Game-ready output after Blender edits (a Rust feature)

The Blender export is one dense mesh, with no detail levels, baked textures or regenerated collision. Full game-ready output needs a Rust command that runs Rust's existing game pipeline (detail levels, UV unwrap, bake, sockets, collision, extras, hard gates and the sidecar) on an existing skinned GLB instead of a recipe. For example: `globberator game --glb EDITED.glb --out DIR`, with the same `--triangles` and `--texture` options as `build`.

- **Rust work, justified on its own.** It would let Rust finish any skinned clay GLB, not only its own builds. Propose it in the Rust repository as an ordinary feature, with no reference to this plan. Main calls it once it exists, and the Rust → Blender path delivers the dense GLB until then.
- **Inputs it relies on:** a dense skinned mesh with vertex colours, Rust-style joint names, and clip extras for the loop gate. The step 2 export provides all three.
- **Rebuilding the pipeline in Blender is ruled out:** decimating and baking in Blender would duplicate Rust's pipeline, and the results would drift from it.
- **Exit:** run the command on the step 2 edited beagle. The result passes Rust's five hard gates, keeps the edit, and has the same clips, extras and sockets. Running the command on an unedited dense export reproduces the native Rust game GLB, within the simplifier's determinism.

### 4. Manifold clay surface (a Rust feature)

**Problem.** Rust meshes clay with naive surface nets, which put one vertex in each cell the surface crosses. Where two thin sheets of the surface pass through the same cell (between close toes, at an ear root or a tail tip), they share that vertex, and the edges around it end up with four triangles instead of two. The full-resolution beagle has 8 such edges, and the `--voxel 0.03` build has 25. Blender treats those edges as sharp and splits their vertices on export. Other manifold-only tools (booleans, remeshers, some engines' collision builders) reject or repair such meshes.

**Fix: one vertex per surface piece in each cell.** In each cell, group the cell's sign-change edges into separate surface pieces, as marching cubes does with its case table. Emit one vertex for each piece instead of one per cell, and connect each quad to the vertex of the piece its edge belongs to. Each sheet then gets its own vertex, every edge has exactly two triangles, and the surface stays closed. Most cells still produce one vertex, so the vertex count and the cost barely change. The Taubin smoothing and shorter-diagonal triangulation stay as they are.

- **Rust work, justified on its own.** This improves mesh quality for every Rust output (dense builds, the LOD simplifier's input, the bake), not only for Blender. Propose it in the Rust repository as an ordinary mesh fix. Builds become byte-identical again after the change, but their hashes change once, so refresh the parity fixtures in the same change.
- **What doesn't work: splitting the edges after meshing.** The spike split the 8 edges in Blender. The next round trip then kept the vertex count exactly (77,774 both times), but splitting left 32 boundary edges: the surface was no longer closed. Do not do this in main's handoff script.
- **Main's side.** On Blender 5 the handoff's float normals already avoid the splits, so the fix matters for Blender 4.2 to 4.5 and for mesh quality in general. Once a Rust build includes the fix, tighten the step 2 test for every Blender version: an exact vertex count after the round trip, no split allowance, and a check that the source has no edges with more than two triangles and no boundary edges.
- **Exit:** the dense and game builds of every Rust example have zero edges with more than two triangles and zero boundary edges. Rust's five hard gates still pass. The step 2 round trip on the beagle keeps the exact vertex count.

### Optional: web viewer for inspection

- For people who don't want to open Blender, an opt-in command or link opens an exact saved GLB in a small Three.js viewer, reusing viewer code from the frozen repository at a pinned revision. It supports orbiting, clip selection, scrubbing by normalised time, explicit loop and one-shot playback, and comparing two revisions from a fixed view. It never writes inputs.
- **Exit:** open a Rust GLB and a Blender re-export offline and compare them at the same clip time. Without the viewer, the Rust build and MP4 handoff are unchanged. No numbered step depends on it.

**Out of scope:** merging the repositories, Three.js as a build path, props, imported or generated GLBs and socket mounts (the toolchain has no prop support yet), replacing the native Blender route, maintaining duplicate creature builders, Blender → Rust sync, and required game-engine dependencies.
