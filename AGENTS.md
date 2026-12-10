# Build and animate with Globberator

Use the user's reference and intent to build a neutral-clay asset. When a [local workspace](docs/workspace.md) is set, use its project for the build. Keep editable inputs in `work/`, review and export directories in `scratch/`, and named handoffs in `saved/`. Otherwise use the build directory the user selected. Use fixtures in `tests/` only for testing. A previous render serves as a design reference only when the user selects it.

`pf` stands for `python3 pf.py` from the active checkout, or `blender -b --python-exit-code 1 -P pf.py --` when Python lacks `bpy`. Replace uppercase placeholders with paths or IDs for the current build.

## Start with the input you have

New standalone creatures are built with Rust by default. Use the Blender rows for work on existing Blender assets, or when the person asks for a Blender build. Pin the route at the start and report unsupported requirements instead of switching builders.

| Task | Start here | Done when |
| --- | --- | --- |
| New creature (default) | Build it in [globberator-rs](https://github.com/nsb1014/globberator-rs), following that repository's `AGENTS.md`. It is a separate repository and nothing here runs it. See the [Rust route](docs/rust.md). | The hard gates pass and the run delivers the GLB, `review.mp4` and contact sheet. The person approves them once, with no checkpoints between candidates. |
| Finish a Rust asset in Blender | Only when the person asks: a dense GLB from globberator-rs (`build RECIPE --dense`), then `pf rust handoff DENSE.glb --game GAME.glb --out HANDOFF` under Blender. Edit `HANDOFF/NAME.blend`, then `pf ship ... --exact` and `pf rust compare` against `HANDOFF/source/NAME.glb`. See [Finish in Blender](docs/rust.md#finish-in-blender). | The handoff's round trip is unchanged, `compare` lists only the intended differences, and a fresh MP4 shows the edit. |
| New creature in Blender | Identify the reference view, defining proportions and requested actions. Flag a missing reference or inferred anatomy. In a workspace, start with `pf project new ID`. For a standalone recipe, use `pf new --out RECIPE`. | The blockout reads from two views and the exported asset matches the brief. For animation, inspect deformation and play the expected clips after reimport. |
| Edit a fitted part | Find the instance UID. Use `pf part RECIPE --uid UID --out DIR` to inspect it in isolation if needed. Preserve the UID so its children keep their host. | The revised part fits its host in the requested export. If articulation changed, exercise the affected joints. |
| Add or revise motion | Run `pf animations list CREATURE.blend` on the completed rig and use its matching accepted review to bake the action. | The affected action plays after reimport with the intended movement, contacts and transition or loop. |
| One-shot humanoid from a brief | Run `pf character BRIEF.json --out DIR`. See the [one-shot workflow](docs/ai-loop.md#one-shot-characters). Use it only for upright humanoids; build other creatures from `pf new`. | The preview and export satisfy the brief. Use the emitted recipe to resolve missing features or clips, and flag anything still pending. |

For a standard animated creature GLB, list the expected clips before building. Include idle, characteristic locomotion at supported speeds, feeding where applicable, and actions suited to the brief and anatomy. A feeding sequence follows how food reaches the mouth, including transfer from a grasping appendage when needed. Static assets and single-action studies can have a narrower scope.

## Iterate on candidates

Make one bounded change, compare it with the last accepted revision in the same views and frames, then accept or reject it with a short note. For example: "Candidate 03 vs 02: moved the ear root up; side view and gallop at 0.42 s show a cleaner join; accept 03." After a rejection, continue from the last accepted revision. Rust runs keep these notes in `run.json`, and Blender builds keep them in review acceptance and named saves.

Keep delivery blockers separate from review findings. A GLB that fails a clean reimport, or lacks a required clip, cannot ship. Stretch, pinch and contact numbers point to a joint and frame to inspect, not to a verdict. A visible fold or detached part fails the brief even when every check passes. Report what was verified and what is still unresolved, never a passing report on its own.

Use the [stage checkpoint map](docs/asset-checkpoints.md) for the requested output and changed region. Before authoring each action, save the motion sources, supported expectations and unknowns with the build.

Choose [output tests](tests/README.md#checking-a-finished-asset) for defining landmarks, contacts, moving surfaces and deliberate shape changes. Use motion references to establish joint direction, timing and range under load and during recovery. Keep adapted tests and tolerances with the build.

## Check the blockout

Before building, measure a few visible spans that define the target’s proportions. Use identifiable endpoints and express each span as a ratio to a stable dimension visible in the same view. Treat hidden dimensions as estimates. Block out the body and limbs against those landmarks with `pf apply RECIPE OPS.json --out NEXT.json`. Before detailing the rig, render the reference angle and a complementary view. For a side reference, for example, use `pf render RECIPE --views side,front --out BLOCKOUT_DIR`. Check the silhouette in the matched view and the spacing and orientation in the other. Correct the major forms here. When revising an existing asset, focus this check on the changed feature and its host.

## Fit each feature

Search by shape, function or host with `pf search TERM` when you need a part. Inspect the closest candidates with `pf describe --part ID`. Use their proportions, mount, controls and motion to choose a fit.

- **Use a stock part** when its form and articulation match the target. Locate the mount with `pf surface RECIPE X Y Z` and attach the shape with `pf attach RECIPE SHAPE.json --u U --theta THETA --out NEXT.json`. For a limb tip, add `--on LIMB_UID`.
- **Adapt an instance** when placement, scale or shape controls can reach the target. Preserve its UID when revising it so attached features follow. Inspect normalization warnings and the mounted silhouette.
- **Build locally** when the available shapes or motion fall short. Use a local shape or authored limb chain on the creature's rig. For a new sculpt or driver, follow the [build-local part guide](docs/recipes-and-parts.md#build-local-parts-and-motion). Use the same review and export steps for all three paths.

After fitting, render the assembled asset in the reference pose and view. Remeasure the same ratios using the same endpoints and correct visible proportion errors. Inspect the joins from the complementary view for the intended continuity or separation.

For independent motion, preview one mounted joint at rest and at its extremes before mirroring or baking. Check that the intended surface moves relative to its parent and stays attached.

## Review the fitted asset

Run `pf review RECIPE --out REVIEW_DIR` on the final recipe. It renders front, side, three-quarter and head views. Add the reference-matched angle and close-ups needed to judge defining features. For substantial shape or motion work, use an independent vision reviewer when available. Supply the intent, references and current views or playback, and ask which feature, view or frame supports each finding. Otherwise inspect the renders directly.

Check findings against the reference, fix significant mismatches and rerender affected views. Regenerate the review set after a recipe or private-source change. Workspace review fingerprints the recipe and `work/src/`. For standalone recipes, the review hash covers the normalized recipe only. After inspecting the current set, run `pf review RECIPE --out REVIEW_DIR --accept "what you inspected"`. Record unresolved findings.

## Export what was requested

| Deliverable | Command |
| --- | --- |
| Static model or editable rig | `pf build RECIPE --no-anim --out DIR --formats glb,blend` |
| GLB with selected library actions | `pf animations list RECIPE` to see compatible studies. Use `pf animations bake RECIPE --entry ID --review REVIEW_DIR/review.json --out DIR`, repeating `--entry` for each selection. A completed Globberator `.blend` can replace the recipe in both commands. |
| Standard animated GLB and editable rig | `pf build RECIPE --review REVIEW_DIR/review.json --out DIR --formats glb,blend`. Add directional loops, turns, paths, terrain or reach targets when requested. See [motion options](docs/animation.md). |

Select studies marked `ready`. A `reference_only` study supplies poses for authoring. Check the rig's `native_clips` for playable motions even when no deck matches. If a selected bake flags contact or deformation, inspect the finding before using `--accept-review`.

Compare the native clip list with the expected behaviors. Use the build-local motion workflow for missing actions and preserve the baseline clips when adding custom motion.

## Check the delivered output

Use the completion condition for the current task. For a local edit, inspect the changed feature on its host in the export. For an animated delivery, apply the relevant checks below.

1. Open the exact deliverables in a clean session. Verify the requested parts, attachments and clay material. For an animated GLB, compare the imported clip names with the expected list and play each expected clip. For video, decode the final edit and inspect its frames.
2. Compare the rest pose and extreme poses at the same scale from side and oblique views. Inspect the silhouette, defining proportions, joint thickness and both sides of continuous joins. Check for gaps, pinching or detached details on the deformed mesh, accounting for intended openings and articulated plates.
3. Sample contact changes, maximum bends, clip endpoints and poses between keys. Check bend direction, body height, recovery clearance and planted surface drift in world space. For independent motion, track a weighted point relative to its parent. Watch loops and transitions at normal speed, accounting for intended root travel.
4. Identify each failure by artifact, action, frame and view. Fix and repeat affected checks, then report any unresolved behavior or missing evidence with the deliverables.
