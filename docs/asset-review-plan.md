# Asset review and validation plan

Make the checks that already exist easy to run on the asset being built. Keep every distinct finding available for diagnosis, and verify the whole affected output after a correction. Use Globberator's neutral clay and standard review lighting. Store generated meshes, checks, and previews in the current user's build directory.

## Evidence from the elephant build

Running the existing bake deformation check on the saved rig flagged four of five clips, including both walks that passed the foot-contact checks. Running the existing export surface probe on the trumpet found an edge compressed to about 3% of its rest length. The custom build had bypassed those checks. A half-frame audit of the exported hide took about eight seconds across five clips on that build. The trumpet alone produced 27,954 edge-by-frame threshold crossings. One finding labeled `spine` by dominant skin weight was physically near the face. These measurements establish that the existing probes can expose issues and that raw hits and bone labels need care before they can guide review. Runtime and thresholds need calibration on other assets.

## 1. Connect the current checks to each stage

- **Neutral mesh.** Extend [the existing review workflow](../AGENTS.md) with a compact checkpoint map keyed to the requested output and the changed region. Record the reference-matched and complementary views, plus a rear three-quarter view for rear joins. Use the same neutral clay and camera scale for comparisons. Use available silhouette, landmark, or cross-section checks when their reference measurements exist. Require a direct review of visible joins and profile changes. A ridge already present at rest can pass an animation strain probe.
- **Skinned rig and baked clips.** Reuse the [deformation inspector](../globberator/deformation.py) and [library bake checks](../globberator/library_motion.py) from the normal build path and expose the same callable check to build-local animation drivers. Apply strain and shell-contact checks to every selected clip and applicable contact probes to gaits. Support a controlled joint pose when diagnosing skin or attachment findings. Record the clip names, checks run, sampling, tolerances, and checks that were skipped or could not run.
- **Export.** Reimport the exact animated GLB and verify requested clip names. Reuse the [export surface probe and pose comparison fixtures](../tests/README.md#checking-a-finished-asset) to compare flagged and representative poses at matching times. Apply the clip-specific checks again where the reimported data supports them. Record findings against the artifact actually measured.

Start the expanded checks with reported findings. Preserve the library bake's current review behavior and assess additional automatic blocking after measuring runtime and false positives.

## 2. Make findings actionable without dropping distinct failures

- Keep enough raw evidence to reproduce each threshold crossing. Group related hits by connected mesh neighborhood and contiguous time within a clip. Keep spatially separate problems visible even if they share a region and frame. Keep separate episodes visible when a problem clears and reappears. Include the peak and surrounding frames as inspection shortcuts.
- Record the check, artifact, mesh, clip, time range and peak, magnitude, and a mesh location. Use builder-provided part or region identity where available. Retain rest-space positions and vertex or edge witnesses for the measured artifact. Treat bone names as diagnostic hints. Remesh and reimport can change topology and vertex IDs, so avoid relying on an ID to identify a finding across builds.
- Use the current coarse pass for quick feedback and offer denser sampling for deep bends, short actions, contact changes, and final verification. Measure the cost and the misses against a dense baseline. Calibrate strain thresholds against expected folds and small remesh edges. Grouping should reduce repeated evidence while preserving short or localized failures.
- Add optional clip expectations for stable regions, planted supports, and intended motion. Measure a rigid attachment against its expected carrier and supports against the ground during stance. Check a custom trunk action through lift, curl, and release using tip path and bend progression. Existing shell checks cover contacts between shells. Evaluate a same-mesh intersection probe separately on known intersections and intended folds, with adjacency and intended contact accounted for. Record unsupported checks explicitly.

## 3. Reopen the step that reproduces the finding

Compare neutral geometry, a controlled rig pose, the authored clip, and the same pose after export as needed. Return to the sculpt when the neutral shape reproduces it, to the rig or weights when an isolated bend reproduces it, to motion authoring when the problem requires the authored trajectory, or to bake/export when the source pose is sound and the reimport differs.

Look for a shared cause across findings before changing the asset. Prefer one bounded correction when it resolves several symptoms. Rerun the affected stage and its dependent checks across the whole affected asset and clip set. Compare the full before/after reports to confirm which findings cleared, which remain, and whether any new ones appeared. Revisit earlier review evidence if the underlying geometry, rig, or private build source changed.

## Verification before broader rollout

- Exercise the normal build, library bake, and a build-local clip through the shared checks. Verify that a static output uses the neutral mesh checks.
- Use existing healthy fixtures and a controlled failing fixture to verify that separate problems survive grouping, recurring hits remain traceable, and permitted folds or contacts are handled. Include a failing attachment or region outside the action's primary focus.
- Reproduce the elephant audit in its build workspace and compare coarse and dense runs. Check that the report surfaces the gait strain and trumpet findings even when foot contact passes. Measure wall time and report volume on additional creatures before promoting checks to automatic blockers.
- Link the final checkpoint map from the existing agent workflow and test documentation. Each checkpoint should identify the applicable probe, required inputs, and evidence to retain.
