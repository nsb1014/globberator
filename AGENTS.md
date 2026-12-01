# Agent workflow

## Objective

Quickly model and animate 3D game assets from a library of general parts. Parts are generic building blocks meant to work across many creatures and combinations. Your job is to adapt them to the asset you are making.

## Rules

- **No templates.** The repository has no example creatures. Build from the part library and match motion with the [animation library](animation_library/README.md). The rigs in `tests/rigs.py` are for tests only. Previous renders are not design references unless the user designates them.
- **Adapt parts in your asset, never the part.** Fit each part to your asset through its controls and your recipe: placement (`u`, `theta`, `offset`), `scale`, `rot`, the part's `params`, and custom geometry. If the available controls cannot produce the target, use the build-local workflow below.
- **The part library is read-only.** Building, fitting and animating never edit it. Add or change parts only when the user asks, following [research/README.md](research/README.md).
- **No licensed material.** Never commit third-party images, frames, traced outlines or quoted text.
- **Neutral clay.** Build and review everything as uniform clay. Judge shape, pose and articulation.

## Runtime

Run commands from the checkout root. If shell Python lacks `bpy`, use `blender -b --python-exit-code 1 -P pf.py --` in place of `python3 pf.py`. Details are in [docs/](docs/).

Check that `python3 pf.py --help` runs, then render one small image and open it before building a review set. If `libEGL.so.1` is missing, install a software OpenGL runtime (Mesa), or report that rendering is blocked. Driver warnings are fine if a usable image was written.

## Build

1. **Target.** Use the user's own images and intent. If the target is missing, say so and never substitute a repository image. Before building, record the view and pose, the silhouette and proportion landmarks, and what each proportion measures.
2. **Start.** `mkdir -p out/asset && python3 pf.py new --out out/asset/recipe.json`. To revise an existing asset, start from its recipe.
3. **Find parts.** `python3 pf.py search "TERM"`, then read the part's file, `globberator/data/parts/ID.json` (also shown by `python3 pf.py describe --part ID`). It says what the part is for, what each control changes and looks like at each end, which recipe settings fit it, and its limits. Check `closest` and `differs` when choosing between similar parts. Fit a part by changing its recipe settings and controls, never its file. Preview a shape with `python3 pf.py part SHAPE.json --out DIR`. If nothing fits, try a simpler term or model custom geometry.
4. **Proportions first.** Fit the spine and limbs with `set_spine` operations through `python3 pf.py apply RECIPE OPS.json --out NEXT.json`. Locate landmarks with `python3 pf.py surface RECIPE X Y Z`.
5. **Attach.** `python3 pf.py attach RECIPE SHAPE.json --u U --theta THETA --out NEXT.json`, adding `--on LIMB_UID` for a limb tip. Check front and side renders, and read the normalize and build warnings.

For library work, read the family's `spec_card.default_proportions` and compare the finished mesh at default controls to its landmarks. The card links the front, side and top reference views. For a limb, use `motion.states` for its reference poses and `attach.compatible_tips` for the supported tip IDs. A limb with no terminal socket keeps its integrated end. The [Phase E checks](research/phase_e/README.md) exercise the shipped cards through the builder.

## Build-local parts

Use the steps the current asset needs. For a fit change, start from the existing recipe and retain the instance UID. For a missing shape or motion, compare the nearest family with the target and record its distinguishing landmarks, mount, and any required range of motion. Follow the reference rules in [the research guide](research/README.md).

Start with recipe controls, local shapes, or an authored limb chain. If a new builder or animation driver is needed, copy the framework into the build directory outside the shared checkout. For a Git checkout, `git archive HEAD | tar -x -C "$BUILD_RUNTIME"` populates an existing empty directory with the committed source. Record the source revision. Define the part under a build-specific ID in that copy, following the nearest builder's sculpt, mount, finish and motion conventions. Include the definition in `globberator/catalog.py`'s `PARTS` before `BY_ID` is built. For a socket-mounted tip or limb family, register its mount or host in the private copy's `globberator/data/sockets.json` before importing the part. Confirm that the private runtime can resolve the ID and assemble it on the intended host. Run the private copy's `pf.py` for preview, assembly, review, bake and export. Keep the recipe and changed source together with the build.

Fit the part in neutral clay on the intended host. For independent motion, exercise one mounted joint through its full range before mirroring or baking the creature. After reimport, check a weighted point on the moving piece relative to its parent through the clip. For a supporting surface, also check its world-space contact. Repeat the affected review after changing geometry or motion code, even if the recipe hash is unchanged.

## Review

1. Render views matched to the target, plus front, side and three-quarter, and labeled close-ups of defining features: `python3 pf.py render RECIPE --out DIR --views front,side,threequarter [--focus head]`.
2. Start a fresh vision subagent with no inherited history. Give it only the intent, the target images and the current renders, not failed drafts or your own diagnosis. Ask for part, view, evidence and severity for each finding. The reviewer must not edit files.
3. Verify each finding against the target before editing. Fix significant mismatches, rerender, and have a fresh reviewer check the changes. Report any unresolved issues as pending.
4. `python3 pf.py review RECIPE --out out/asset/review`, then add `--accept "what you checked"` once the draft passes. Build with `python3 pf.py build RECIPE --review out/asset/review/review.json --out out/asset/export --formats glb,blend`, reimport the export, and check silhouette, attachments and material.

## Motion

1. `python3 pf.py animations list CREATURE.blend` lists the library entries that fit the rig. Choose `ready` entries for the requested actions.
2. `python3 pf.py animations bake CREATURE.blend --review REVIEW.json --entry ID --out DIR`, repeating `--entry` for each selection. Review any flagged contact or deformation findings before passing `--accept-review`, and preview the baked motion from the side and at an oblique angle.
3. For game movement sets or specific motions, add these to `pf.py build` and check the report's figures. See [docs/animation.md](docs/animation.md).
   - **Directional loops:** `--directions 4|8`
   - **Turns:** `--turns`
   - **Path walks:** `--path POINTS`
   - **Walks over specific ground:** `--terrain MESH`
   - **A reach toward a point:** `--reach-target X Y Z`

For an upright humanoid from one image, use the [one-shot path](docs/ai-loop.md#one-shot-characters).
