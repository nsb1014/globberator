# Tests

Run everything from the checkout root. The tests are not installed with the
add-on. Use `python3` when shell Python has `bpy`, NumPy, SciPy and Pillow. With a
regular Blender, use `blender -b --python-exit-code 1 -P <script> --` in its place.

## Main suite

```sh
python3 pf.py test --fast     # about 4,000 checks in about a minute: every part's controls, rigs, builds, gaits, export
python3 pf.py test            # adds finishing every part into its sculpted mesh (about 3.5 minutes)
```

`suite.py` holds the checks. `rigs.py` builds the plain structural rigs the
checks use. The rigs are deliberately undesigned; they are not templates for
creatures.

## Blender integration scripts

Each one exits non-zero on failure.

| Command | Checks |
| --- | --- |
| `python3 tests/blender/anatomy_parts.py` | Anatomy part geometry, fit, articulation and GLB reimport |
| `python3 tests/blender/blender_locomotion.py` | Swim, flight and glide gates, transitions, root travel and GLB export |
| `python3 tests/blender/metaball_builder.py` | Metaball body, triangle budget, weights, asymmetric mounts, deterministic rebuild |
| `python3 tests/blender/test_asset_validation.py` | Likeness and section gate scoring (unittest) |
| `python3 tests/blender/export_contact.py -- CREATURE.glb` | Planted-foot height and drift in an exported walk. The main suite also calls it. |

## Model adapter protocol

```sh
python3 -m unittest tests/ai/test_model_protocol.py    # no Blender, no model
```

Checks the `globberator-model/1` request and reply handling against `tests/ai/stub_adapter.py`. It covers having no model configured, round trips, and adapter errors.

## Godot runtime

Needs Godot 4 on the path.

```sh
python3 tests/godot/make_fixtures.py -- out/runtime-fixtures
godot --headless --path tests/godot --script runtime_motion.gd -- "$PWD/out/runtime-fixtures"
godot --headless --script tests/godot/export_contact.gd -- "$PWD/out/asset/export/CREATURE.glb"
```

## Development tools (not tests)

These report or preview rather than pass or fail. They live in `tools/`.

| Command | Purpose |
| --- | --- |
| `python3 tools/qualify_parts.py -- PART_ID --out DIR` | Structure check for a part (research process step 5) |
| `python3 tools/metaball_compare.py -- DIR humanoid swimmer flyer [--renders]` | Compare solid and metaball construction on the test rigs |
| `python3 tools/make_articulated_fixture.py -- RECIPE.json LIMB_UID DIR` | Build a rigid overlapping-joint variant of one limb pair |
| `python3 tools/preview_swept_joint.py -- RECIPE.json LIMB_UID DIR` | Preview swept limb surfaces and torso depth through motion |
| `python3 tools/render_animation_library.py [--check]` | Regenerate or verify the animation library sheets and manifest |
