# Local creature workspaces

Read when `GLOBBERATOR_WORKSPACE` is set or the user asks for a workspace. A workspace is a trusted, single-user local folder outside the checkout. It holds editable projects, regenerable previews and verified saves, and works without Git.

## Set up

```sh
FRAMEWORK=/absolute/path/to/globberator
export GLOBBERATOR_WORKSPACE="/absolute/path/to/Creature Workspace"
pf() { blender -b --python-exit-code 1 -P "$FRAMEWORK/pf.py" -- "$@"; }

pf workspace init
pf project new marsh-hopper
cd "$GLOBBERATOR_WORKSPACE/projects/marsh-hopper"
```

- `--workspace ABSOLUTE_PATH` on any workspace command overrides `GLOBBERATOR_WORKSPACE`, even when the flag value is invalid. The current directory never selects a workspace.
- Use resolved absolute paths. On macOS, for example, `/tmp` resolves to `/private/tmp`.
- Project IDs and save labels are lowercase portable names.

| Path | Contents |
| --- | --- |
| `AGENTS.md`, `project.json` | Handoff instructions, project identity, framework info at creation |
| `work/recipe.json` | The live recipe |
| `work/src/` | Build inputs: source shapes, motion scripts. Stored as data, never executed by workspace commands. |
| `work/references/`, `work/credits.md` | Reference files, per-action motion notes (`work/references/motion/ACTION.md`), attribution |
| `scratch/` | Regenerable renders, reviews, trial recipes, exports |
| `saved/LABEL/` | Snapshots with an inventory in `revision.json` |

## Work loop

```sh
pf attach work/recipe.json work/src/leg.json --uid fore --u .69 --theta -50 --out scratch/fitted.json
pf project promote marsh-hopper scratch/fitted.json       # scratch recipe -> work/recipe.json
pf project status marsh-hopper                             # fix any unsafe-name finding before export
pf review work/recipe.json --checks work/references/review-checks.json --out scratch/review
pf review work/recipe.json --checks work/references/review-checks.json --out scratch/review --accept
pf build work/recipe.json --review scratch/review/review.json --out scratch/export --formats glb,blend
```

- The review fingerprints `work/recipe.json` and everything in `work/src/`. Changing any build input makes it stale. Edits to credits and references don't, except the checks file: `--accept` refuses a review whose checks file has changed.
- Build outputs are named after `recipe.name`. Fix an unsafe name before exporting.
- To revise a fitted instance, apply an op to its UID, for example `[{"op":"set_limb","uid":"fore","radii":[0.11,0.075,0.05]}]` with `pf apply`, then promote.

## Save and hand off

```sh
pf project save marsh-hopper first-fit --deliverable scratch/export/marsh-hopper.glb --evidence scratch/review
pf project status marsh-hopper --verify first-fit
```

- Save copies `work/` plus the selected files into `saved/LABEL/`. A selected folder includes its contents, and a selected output includes its provenance record.
- Each label can be used once. An interrupted save stays `incomplete`; retry with a new label.
- Build and review write a provenance JSON file next to their outputs. It records the arguments, Blender version, recipe hash, and either the framework commit or a ZIP of a modified runtime in `runtimes/`. Treat runtime ZIPs as immutable.
- A handoff consists of the framework path, the workspace path, the project ID, the label and a brief. The recipient runs `pf project status ID --verify LABEL`, then reads `saved/LABEL/revision.json` to find the export and its provenance.
- To check a copied saved folder on its own: `pf project verify /path/to/folder`.
- To replay, use the recorded framework commit or extract the included runtime ZIP outside the workspace, and run with the recorded Blender version and arguments.

## Read status

Like every `pf` command, `pf project status` ends with one `GLOBBERATOR_RESULT` JSON line (`format: globberator.result`, `version: 1`). Its workspace fields:

| Field | Meaning |
| --- | --- |
| `project_health`, `recipe`, `findings` | Layout state, with stable codes and relative paths |
| `recipe_review` | Whether the accepted review matches the current inputs. `stale` also covers a changed checks file and a review accepted before the coded checks. |
| `review_images` | Whether review images exist. Regenerate missing ones before a decision. |
| `revisions` | Each label: `unverified`, `verified`, `incomplete` or `mismatch` |

Exit code 0 means the project can be inspected, including a pending review. Exit code 1 means the workspace or project is invalid, or a label requested with `--verify` is missing, incomplete or mismatched.
