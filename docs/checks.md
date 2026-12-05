# Checks

Read when choosing a probe for an asset, or when a check fails. Expectations and rig-check JSON are documented in [custom motion](custom-motion.md#expectations). Default tolerances are in [custom motion](custom-motion.md#evaluate).

Keep each report with the build: `scratch/` in a workspace, otherwise the build directory. Use the same clay, lighting and camera bounds (`pf review --framing-from PREVIOUS/review.json`) when comparing revisions.

## Probe by question

| Question | Probe | Inspect |
| --- | --- | --- |
| Does the static shape match the reference? | `pf review RECIPE --reference-view YAW,PITCH --out DIR`. Add `--rear-join` for rear attachments. For registered masks or landmarks, use `asset_validation.compare_held_out`. For cross-sections, use `asset_validation.measure_evaluated_sections`. | Span ratios, silhouette, ridges, gaps and spacing, by feature and view |
| Does a tip fit its socket? | `tip_fits` in the build report (socket-frame width, height and length; contact extent covers the lowest 0.2% of limb length). Set targets on the limb: `"tip_fit_ranges": {"length/limb length": [0.12, 0.19]}`. | Installed dimensions, automatic scale, out-of-range warnings. Metrics that need landmarks appear under `unmeasured`. |
| Are the weights sound? | `bind` in the build report. `pf audit RIG.blend --rig-checks RIG.json --out bind.json` for expected bones and controlled bends. | Unweighted vertices, missing chain influences, abrupt weight jumps, disconnected regions sharing a dominant bone. A rigid seam can explain a jump. |
| Does the skin hold together in motion? | `pf audit` strain episodes. For a GLB with a custom factor: `blender -b --python-exit-code 1 -P tests/blender/output_surface.py -- CREATURE.glb --clip walk --mesh Body --max-factor 2` | Worst frame and edge. At joins between separate pieces, check paired landmarks or overlap depth through the bend, from both sides. |
| Are supports planted? | `pf build … --contacts`, then `python3 tests/blender/export_contact.py -- DIR/CREATURE.glb` (needs rigid sole vertices). For soft pads or other actions, pass a `stance` manifest in the expectations. | Height, drift and lift for each foot, in travel-corrected world space |
| Do joints bend plausibly? | `bend_chains` in the expectations; `leg_pose` figures in the build report | Bend direction against the reference; body height separately |
| Does a non-locomotion action do its job? | `witnesses` with `min_travel` and `max_drift`; [`tests/blender/application_motion.py`](../tests/blender/application_motion.py) as a pattern | A measurable outcome: tip reaches the target, grip closes, wing unfolds. Then attachment and recovery. |
| Does the export preserve the motion? | `pf audit CREATURE.glb --expect-clip CLIP … --frame-step .5`. For surfaces: [`tests/blender/posture_exports.py`](../tests/blender/posture_exports.py) | Clip names, the `playback` status of each clip, source vs export surfaces at matched times |

Builds and library bakes already run the shared checks, and reimport the GLB in a fresh process to verify clip names and playback. Run `pf audit` yourself for a custom clip, a dense final pass, or after any manual export.

To adapt a fixture script, copy it into the build directory. Replace its mesh, bone and clip names, contact schedule and root-motion convention. Write down the expected range before measuring. Keep the worst frame so a reviewer can reproduce the result.

## Playback

A probe on a clip that doesn't play measures nothing. Before trusting a result, check the clip's `playback` field in the audit:
- `moving`: the clip plays.
- `static bound`: an intentionally static clip is correctly bound.

If you expected motion and evaluation produced none, check the strip binding before reporting any downstream result.

## Diagnose and repeat

1. Inspect each strain episode and the frames around it. Hits are grouped by shared vertices at adjacent sample times, with stretch and compression kept separate. The peak has a rest position and an optional bone hint. Vertex IDs only apply to the measured artifact.
2. Find the first stage that reproduces the defect:

   | Defect | Stage to fix |
   | --- | --- |
   | Ridge visible at rest | Sculpt |
   | Collapse on an isolated bend | Joint placement or weights |
   | Failure only along the authored path | Motion authoring |
   | Sound source pose that changes on reimport | Bake or export |

3. Save the before report. Make one bounded correction, then rerun that stage and every stage after it, across all affected meshes and clips. Compare episodes by clip, check, time and rest position. Record which findings cleared, which remain and which are new, including any away from the edited region.
4. For final verification, run a default pass and a half-frame pass (`--frame-step .5`). Use `--clip` to restrict to one action. Inspect gait strain even when the stance checks pass.

## Regression fixtures

`python3 tests/blender/staged_audit.py` runs the moving, static, invalid-binding and grouped-failure fixtures. The commands that check how the shipped animator was validated are listed in the [research motion index](../research/README.md#motion-verification-index).
