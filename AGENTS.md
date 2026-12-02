# Build and animate with Globberator

Use the user's reference and intent to build a neutral-clay asset. Keep the recipe, fitted parts, review images and exports in the current build directory. Use fixtures in `tests/` only for testing. A previous render serves as a design reference only when the user selects it.

`pf` stands for `python3 pf.py` from the active checkout, or `blender -b --python-exit-code 1 -P pf.py --` when Python lacks `bpy`. Replace uppercase placeholders with paths or IDs for the current build.

## Start with the input you have

| Input | First action |
| --- | --- |
| New creature | Record the pose, reference view, defining proportions and requested actions. Mark hidden anatomy as inferred. If a referenced image is missing, flag it. Start a recipe with `pf new --out RECIPE`. |
| Existing recipe or part | Keep the instance UID so children retain their host. Inspect the mounted part or isolate it with `pf part RECIPE --uid UID --out DIR`. Change only the fit, shape or motion the task calls for. |
| Motion for a completed rig | Run `pf animations list CREATURE.blend`. Use its embedded recipe and matching accepted review to bake selected actions. Return to fitting if the rig lacks the required articulation. |
| One-shot character from a brief | Use `pf character BRIEF.json --out DIR`. Inspect the preview and check unresolved features and clips. Continue from the emitted recipe for revisions. See the [one-shot workflow](docs/ai-loop.md#one-shot-characters). |

For a standard animated creature GLB, list the expected clips before building. Include idle, characteristic locomotion at supported speeds, feeding where applicable, and actions suited to the brief and anatomy. A feeding sequence follows how food reaches the mouth, including transfer from a grasping appendage when needed. Static assets and single-action studies can have a narrower scope.

Choose [output tests](tests/README.md#checking-a-finished-asset) for defining landmarks, contacts, moving surfaces and deliberate shape changes. Use motion references to establish joint direction, timing and range under load and during recovery. Keep adapted tests and tolerances with the build.

## Check the blockout

Pick a few relationships you can compare in the reference: where a feature attaches, how it tapers, where its tip ends, or how wide a supporting foot is relative to its limb. Block out the body and limbs against those landmarks with `pf apply RECIPE OPS.json --out NEXT.json`. Before detailing the rig, render the reference angle and a complementary view. For a side reference, for example, use `pf render RECIPE --views side,front --out BLOCKOUT_DIR`. Check the silhouette in the matched view and the spacing and orientation in the other. Correct the major forms here. When revising an existing asset, focus this check on the changed feature and its host.

## Fit each feature

Search by shape, function or host with `pf search TERM` when you need a part. Inspect the closest candidates with `pf describe --part ID`. Use their proportions, mount, controls and motion to choose a fit.

- **Use a stock part** when its form and articulation match the target. Locate the mount with `pf surface RECIPE X Y Z` and attach the shape with `pf attach RECIPE SHAPE.json --u U --theta THETA --out NEXT.json`. For a limb tip, add `--on LIMB_UID`.
- **Adapt an instance** when placement, scale or shape controls can reach the target. Preserve its UID when revising it so attached features follow. Inspect normalization warnings and the mounted silhouette.
- **Build locally** when the available shapes or motion fall short. Use a local shape or authored limb chain on the creature's rig. For a new sculpt or driver, follow the [build-local part guide](docs/recipes-and-parts.md#build-local-parts-and-motion). Use the same review and export steps for all three paths.

For independent motion, preview one mounted joint at rest and at its extremes before mirroring or baking. Check that the intended surface moves relative to its parent and stays attached.

## Review the fitted asset

Run `pf review RECIPE --out REVIEW_DIR` on the final recipe. It renders front, side, three-quarter and head views. Add the reference-matched angle and close-ups needed to judge defining features. Give a fresh vision reviewer only the intent, references and current renders. Ask for the part, view, evidence and severity of each finding. The reviewer inspects without editing.

Check findings against the reference, fix significant mismatches and rerender affected views. Regenerate the review set after a recipe or private-source change. The review hash covers the recipe only. After inspecting the current set, run `pf review RECIPE --out REVIEW_DIR --accept "what you inspected"`. Record unresolved findings.

## Export what was requested

| Deliverable | Command |
| --- | --- |
| Static model or editable rig | `pf build RECIPE --no-anim --out DIR --formats glb,blend` |
| GLB with selected library actions | `pf animations list RECIPE` to see compatible studies. Use `pf animations bake RECIPE --entry ID --review REVIEW_DIR/review.json --out DIR`, repeating `--entry` for each selection. A completed Globberator `.blend` can replace the recipe in both commands. |
| Standard animated GLB and editable rig | `pf build RECIPE --review REVIEW_DIR/review.json --out DIR --formats glb,blend`. Add directional loops, turns, paths, terrain or reach targets when requested. See [motion options](docs/animation.md). |

Select studies marked `ready`. A `reference_only` study supplies poses for authoring. Check the rig's `native_clips` for playable motions even when no deck matches. If a selected bake flags contact or deformation, inspect the finding before using `--accept-review`.

Compare the native clip list with the expected behaviors. Use the build-local motion workflow for missing actions and preserve the baseline clips when adding custom motion.

## Check the delivered output

1. Open the exact deliverables in a clean session. Verify the requested parts, attachments and clay material. For an animated GLB, compare the imported clip names with the expected list and play each expected clip. For video, decode the final edit and inspect its frames.
2. Compare the rest pose and extreme poses at the same scale from side and oblique views. Inspect the silhouette, defining proportions, joint thickness and both sides of continuous joins. Check for gaps, pinching or detached details on the deformed mesh, accounting for intended openings and articulated plates.
3. Sample contact changes, maximum bends, clip endpoints and poses between keys. Check bend direction, body height, recovery clearance and planted surface drift in world space. For independent motion, track a weighted point relative to its parent. Watch loops and transitions at normal speed, accounting for intended root travel.
4. Give the visual reviewer the paired rest and extreme views plus playback or frame strips. Record the artifact, action, frame, view and evidence for each failure. Fix and repeat affected checks, then report any unresolved behavior or missing evidence with the deliverables.
