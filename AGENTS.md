# Globberator agent guide

Build rigged, neutral-clay creatures in Blender from a reference and the part library, and export GLB and `.blend` files.

## Run

- `pf` means `python3 pf.py` when `python3 -c "import bpy"` succeeds. Otherwise it means `blender -b --python-exit-code 1 -P pf.py --`. Run it from the checkout.
- `pf CMD --help` documents every flag. `pf describe` lists ops; `pf describe --part ID` describes a part.
- Every `pf` command ends with one line `GLOBBERATOR_RESULT {json}`: `operation`, `status` (`ok`, `failed` or `error`), `exit_code`, and the outputs (paths, warnings, errors). Parse that line and ignore other output. It is on stdout, except for commands that print a JSON document to stdout (`search`, `surface`, `animations list`, and `describe` or `normalize` without `--out`), which put it on stderr.
- UPPERCASE words in commands are placeholders.
- Paths: if a [workspace](docs/workspace.md) is set, the live recipe is `work/recipe.json`, trial files and outputs go in `scratch/`, and handoffs in `saved/`. Otherwise use the directory the user chose. Never build into `tests/`. Use earlier renders as references only when the user selects them.

## Rules

1. Animated `build` (without `--no-anim`), `animate`, `turntable` and `animations bake` need an accepted review of the current recipe. Run `pf review RECIPE --checks CHECKS.json --out REVIEW_DIR`, which renders views and runs the [review checks](docs/checks.md#review-checks). Inspect the images. Fix every failure. Fix each warning or answer it by ID with a specific reason in the checks file. Then run the same command with `--accept`, which is refused while anything is open.
2. Any recipe edit makes the review stale. In a workspace, so does any change under `work/src/`, and so does a changed checks file. Rerun the review and accept again.
3. Revise a fitted instance with `set_part` or `set_limb` on its existing UID, so its children stay attached. `attach` embeds a copy; editing the shape file afterwards changes nothing.
4. Never edit library part files. Fit through recipe controls and `bend_limits`.
5. Flag a missing reference, unmeasured proportions, inferred anatomy and every answered review warning (ID and reason) to the user.

## Tasks

| Task | Steps | Done when |
| --- | --- | --- |
| New creature | `pf project new ID` (workspace) or `pf new --out RECIPE`. Then blockout, fit, review and export, running the evaluation loop at each point. | Every loop point passes and the delivery check passes |
| Edit a fitted part | `pf part RECIPE --uid UID --out DIR` to inspect it. Revise through the UID. | Part fit passes on its host in the export. Joint check passes if articulation changed. |
| Add library motion | `pf animations list CREATURE.blend`, then `pf animations bake … --entry ID` for `ready` studies | Each baked clip plays after reimport and passes its checks |
| Custom action | [Custom motion](docs/custom-motion.md): reference note, expectations, author, evaluate | Clip passes the default tolerances (or recorded exceptions) and matches its reference note |
| Upright humanoid from a brief | `pf character BRIEF.json --out DIR` ([AI loop](docs/ai-loop.md#one-shot-characters)) | Preview and export satisfy the brief. Missing features are flagged. |

For an animated creature, write the expected clip list first: idle, characteristic locomotion at the supported speeds, feeding (following how food reaches the mouth), and actions suited to the brief. Compare it with `native_clips` from `pf animations list`. Every gap is a custom action.

## Evaluation loop

Run each check when you reach its point, and again whenever the build changes after it has passed. Measure 3 to 5 spans that define the target's proportions, using identifiable endpoints, as ratios to a stable dimension in the same view. Measure pixel spans in the reference image and in a render from the same view; render at the same angle so the ratios compare. Mark hidden dimensions as estimates.

| Point | Command | Pass when |
| --- | --- | --- |
| Blockout | `pf apply RECIPE OPS.json --out NEXT.json`, then `pf render NEXT.json --views REF_VIEW,COMPLEMENTARY --out DIR` | Ratios within 5% of the reference; silhouette matches in the reference view; spacing and orientation correct in the other |
| Each part fit | `pf search TERM` → `pf describe --part ID` → `pf surface RECIPE X Y Z` → `pf attach … --out NEXT.json` (`--on LIMB_UID` for tips). Inspect with `pf part`, then `pf render` mounted. | Seated with no gap or unintended overlap, scale matches the reference, no normalization warnings left unexplained |
| Each new joint | Pose rest and both extremes, render side and oblique | Bends the way the reference does, stays within range, the surface stays attached to its parent. Mirror only after this passes. |
| Whole asset | `pf review RECIPE --checks CHECKS.json --out REVIEW_DIR` (add `--rear-join` for rear attachments). The checks file holds the reference view, points and spans. | `checks: passed` in the result line: no failures, every warning fixed or answered. Joins look continuous or separated as intended from both sides. Then `--accept`. |
| Export | See the delivery check | All of the delivery check passes |

Choose probes for each question from [checks](docs/checks.md).

## Export

| Deliverable | Command |
| --- | --- |
| Static model or editable rig | `pf build RECIPE --no-anim --formats glb,blend --out DIR` |
| Standard animated GLB and rig | `pf build RECIPE --review REVIEW_DIR/review.json --formats glb,blend --out DIR`. Extra clips: `--directions`, `--turns`, `--path`, `--terrain`, `--reach-target` ([animation](docs/animation.md#extra-locomotion-clips)). |
| Selected library studies | `pf animations bake RECIPE_OR_BLEND --review REVIEW_DIR/review.json --entry ID --out DIR`, repeating `--entry` |

If a bake holds the export for review, inspect each finding before rerunning with `--accept-review`. Keep the baseline clips when adding custom ones.

## Delivery check

1. Open the exact output files in a clean Blender session. Confirm the requested parts, attachments and clay material are present. Compare the imported clip names with the expected list.
2. Run `pf audit CREATURE.glb --expect-clip CLIP … --frame-step .5 --out audit.json`. Every clip must report `playback: moving` (or `static bound` if it is meant to be static) and meet the [default tolerances](docs/checks.md#default-tolerances).
3. Compare rest and extreme poses at the same scale from side and oblique views: silhouette, proportions, joint thickness, both sides of joins. Look for gaps, pinching and detached details.
4. Watch every clip at normal speed: contact order, bend direction, body height, loop seam or end pose, root travel.
5. Report each failure by file, clip, frame and view. Fix it, then rerun the affected checks. Report anything unresolved with the deliverables.

## References

| Doc | Read when |
| --- | --- |
| [recipes](docs/recipes.md) | Editing recipes, fitting parts, reading `pf describe` output, coordinate conventions |
| [animation](docs/animation.md) | Choosing clips, extra locomotion, library studies |
| [custom motion](docs/custom-motion.md) | Any action not covered by a native clip or a `ready` study |
| [checks](docs/checks.md) | Choosing probes, diagnosing a failed check |
| [workspace](docs/workspace.md) | `GLOBBERATOR_WORKSPACE` is set, or for saves and handoffs |
| [examples](examples/README.md) | Complete worked builds: quadruped, flier, swimmer |
| [research](research/README.md) | Adding or changing library parts; motion verification fixtures |
| [tests](tests/README.md) | Running or changing the framework's tests |
