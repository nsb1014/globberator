# Local creature workspaces

A workspace holds editable creature projects, generated previews, and named saves outside the framework checkout. Choose an absolute path on a local filesystem with POSIX no-follow support. Each workspace command accepts `--workspace ABSOLUTE_PATH`, which takes precedence over `GLOBBERATOR_WORKSPACE` even when the flag value is invalid. The current directory never selects a workspace. Use a real directory path with no symlink components and no overlap with the checkout. Existing recipes and pinned examples can keep using their current commands and paths.

## Create a project and fit a local chain

Start outside the checkout. Replace the framework and workspace paths with your own paths. Keep the project ID and saved labels lowercase with simple portable names.

```sh
FRAMEWORK=/absolute/path/to/globberator
export GLOBBERATOR_WORKSPACE="/absolute/path/to/Creature Workspace"
pf() { blender -b --python-exit-code 1 -P "$FRAMEWORK/pf.py" -- "$@"; }

pf workspace init
pf project new marsh-hopper
pf project status marsh-hopper
cd "$GLOBBERATOR_WORKSPACE/projects/marsh-hopper"
```

| Path | Contents |
| --- | --- |
| `AGENTS.md`, `project.json` | Handoff instructions, project identity and framework information at creation |
| `work/recipe.json` | Live editable creature, seeded by `project new` |
| `work/src/`, `work/references/`, `work/credits.md` | Geometry, motion inputs, reference files and attribution |
| `scratch/` | Regenerable renders, review, temporary recipes and exports |
| `saved/LABEL/` | Explicit snapshots with an inventory in `revision.json` |

Use stock when the silhouette and articulation match. Adapt the fitted instance when its controls suffice. When the joint layout differs from stock, author a local chain. This example fits front and rear mirrored pairs with the same authored chain and a stock foot, then promotes the result to the live recipe.

```sh
cat > work/src/leg.json <<'JSON'
{
  "segments": [[0.15, -0.3, 0], [0.03, -0.32, 0.04]],
  "radii": [0.10, 0.07, 0.05],
  "tip": "foot_paw",
  "tip_params": {"size": 0.8}
}
JSON
pf attach work/recipe.json work/src/leg.json --uid fore --u .69 --theta -50 --scale 1.2 --out scratch/front.json
pf attach scratch/front.json work/src/leg.json --uid hind --u .24 --theta -50 --out scratch/fitted.json
cp scratch/fitted.json work/recipe.json
pf project status marsh-hopper
pf review work/recipe.json --out scratch/review
```

When importing a recipe, fix unsafe recipe names flagged by status before exporting. Legacy build derives output filenames from `recipe.name`. Inspect the front, side, three-quarter and head images before accepting review. Replace the sample note with your actual observations.

```sh
pf review work/recipe.json --out scratch/review --accept "Inspected the mounted fore and hind pairs in all four views"
pf build work/recipe.json --review scratch/review/review.json \
  --out scratch/export --formats glb --path "0,1.5 1.5,3 3,3"
```

`--path` drives a supported walk or run. `--expectations` passes checks for existing clips. For an unsupported action or sculpt, keep the missing behavior and authoring inputs with the project and use the [explicit private-runtime workflow](recipes-and-parts.md#build-local-parts-and-motion) or an authored Blender scene. Python in `work/src/` is stored as data. For a delivered animation, import the exact GLB into a clean scene and play the requested clips, including `walk_path` for this example.

## Save and hand off

Record the actual commands and build runtime in a project-relative provenance file. Replace the sample runtime string with the Blender version and framework revision used for the build and add any dirty changes or missing dependencies to `limitations`.

```sh
cat > work/src/build.json <<'JSON'
{
  "commands": [
    "pf review work/recipe.json --out scratch/review --accept \"Inspected the mounted fore and hind pairs in all four views\"",
    "pf build work/recipe.json --review scratch/review/review.json --out scratch/export --formats glb --path \"0,1.5 1.5,3 3,3\""
  ],
  "runtime": "REPLACE WITH ACTUAL BLENDER VERSION AND FRAMEWORK REVISION",
  "limitations": []
}
JSON
pf project save marsh-hopper first-fit \
  --deliverable scratch/export/marsh-hopper.glb \
  --evidence scratch/review/review.json \
  --evidence scratch/review/front.png \
  --evidence scratch/review/side.png \
  --evidence scratch/review/threequarter.png \
  --evidence scratch/review/head.png \
  --provenance work/src/build.json
pf project status marsh-hopper --verify first-fit
```

Save copies `work/` and only the individually selected scratch files, with their project-relative paths under the label. The repeated `--evidence` options keep the inspected views alongside their review record for the next author. Save without a deliverable to checkpoint work in progress. A label is reserved once. Interrupted saves remain in place as incomplete. Use a fresh label when retrying. Workspace operations preserve existing user files and leave cleanup to the user.

A handoff needs the framework path, the workspace path, the project ID, the label and a brief. After moving the workspace, set the new absolute path and run `pf project status marsh-hopper --verify first-fit`. Open `saved/first-fit/revision.json` and locate the selected export at `saved/first-fit/scratch/export/marsh-hopper.glb`. Continue in `work/`. Since `attach` embeds normalized geometry, revise the mounted `fore` instance through its UID while retaining the source shape and edit notes.

```sh
cat > work/src/refit.json <<'JSON'
[{"op":"set_limb","uid":"fore","radii":[0.11,0.075,0.05]}]
JSON
pf apply work/recipe.json work/src/refit.json --out scratch/refitted.json
cp scratch/refitted.json work/recipe.json
pf review work/recipe.json --out scratch/review
```

Inspect and accept the new review, rebuild and reimport the export, and update the provenance before saving `second-fit`. Verify both labels with repeatable `--verify` options. Save stores copied sizes and SHA-256 hashes. A verified revision establishes byte integrity against its inventory. The declared commands, runtime and limitations describe how to attempt replay.

## Read status

Read the one line starting with `GLOBBERATOR_RESULT ` as JSON with `format: globberator.result` and `version: 1`. Blender can print diagnostics on other lines. Use `project_health`, `recipe`, and `findings` (stable codes and relative paths) to check the current layout. Check `recipe_review`, `review_images`, and `revisions` independently.

- Recipe acceptance is the legacy acceptance flag and normalized recipe hash. Source code, motion input, reference and expectation changes can leave that hash unchanged, so regenerate review after relevant changes.
- Review images are checked independently of acceptance. Regenerate missing evidence before using it for a review decision.
- A revision reports `unverified` until checked, `verified` when its inventory matches, `incomplete` when publication did not finish, or `mismatch` when saved contents disagree with the inventory. Check each revision’s declared build provenance and replay limitations separately.

Status exits 0 for an inspectable project, including pending review. It exits 1 for an invalid workspace or project, or when an explicitly requested revision is missing, incomplete or mismatched.
