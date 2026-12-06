# Tests

Read when running or changing the framework's own tests. To check a built asset, use [checks](../docs/checks.md).

Run from the checkout root. Use `python3` when it has `bpy`, NumPy, SciPy and Pillow. Otherwise replace `python3` with `blender -b --python-exit-code 1 -P` and put `--` before the script's arguments. Every script exits non-zero on failure.

## Main suite

```sh
python3 pf.py test --fast     # every part's controls, rigs, builds, gaits, review checks, export (about 7 minutes)
python3 pf.py test            # also finishes every part into its sculpted mesh (longer)
```

`suite.py` holds the checks. `rigs.py` builds the plain structural rigs the checks use. These rigs are test hosts, not creature templates.

## Integration scripts

| Command | Checks |
| --- | --- |
| `python3 tests/blender/anatomy_parts.py` | Anatomy part geometry, fit, articulation and GLB reimport |
| `python3 tests/blender/blender_locomotion.py` | Swim, flight and glide gates, transitions, root travel, GLB export |
| `python3 tests/blender/application_motion.py` | Application clips (braking, grasping, feeding, takeoff, coiling) on reimported GLBs |
| `python3 tests/blender/posture_exports.py` | Evaluated surfaces vs GLB imports at sampled baked frames |
| `python3 tests/blender/tip_cuffs.py` | Skin and metaball hoof cuffs, body topology, ankle binding, bend contact |
| `python3 tests/blender/metaball_builder.py` | Metaball body, triangle budget, weights, asymmetric mounts, deterministic rebuild |
| `python3 tests/blender/staged_audit.py` | Moving, static, invalid-binding and grouped-failure audit fixtures |
| `python3 tests/blender/test_asset_validation.py` | Likeness and section gate scoring |
| `python3 tests/blender/output_surface.py -- CREATURE.glb --clip CLIP --mesh MESH --max-factor F` | Edge strain of one exported clip with a custom factor |
| `python3 tests/blender/export_contact.py -- CREATURE.glb` | Planted-foot height and drift in an exported walk |
| `python3 tests/docs_check.py` | Doc links and anchors, documented `pf` commands, expectations keys and API names (no Blender; also runs in the main suite) |
| `python3 -m unittest tests/ai/test_model_protocol.py` | `globberator-model/1` adapter protocol (no Blender, no model) |
| `blender -b -t 2 --factory-startup --python-exit-code 1 -P tests/blender/workspace_safety.py` | Workspace filesystem and state |
| `python3 tests/blender/workspace_cli.py` | Two-stage workspace handoff with review, move and GLB playback (Blender on PATH) |

The research phase fixtures (`tests/phase_e_*.py`, `tests/phase_f_*.py`) are indexed in [research](../research/README.md#motion-verification-index).

## Development tools

These report or preview rather than pass or fail.

| Command | Purpose |
| --- | --- |
| `python3 tools/qualify_parts.py -- PART_ID --out DIR` | Part structure gate (research step 5) |
| `python3 tools/sweep_controls.py -- PART_ID --out DIR` | Render each control at its range ends |
| `python3 tools/metaball_compare.py -- DIR humanoid swimmer flyer [--renders]` | Compare solid and metaball construction |
| `python3 tools/make_articulated_fixture.py -- RECIPE.json LIMB_UID DIR` | Rigid overlapping-joint variant of one limb pair |
| `python3 tools/preview_swept_joint.py -- RECIPE.json LIMB_UID DIR` | Swept limb surfaces and torso depth through motion |
| `python3 tools/render_animation_library.py [--check]` | Regenerate or verify the animation library sheets and manifest |
| `python3 tests/review_sweep.py OUT_DIR [--parts ID …]` | Run the review checks over stock rigs and library parts for triage ([review sweep](../research/review_sweep/README.md)) |
