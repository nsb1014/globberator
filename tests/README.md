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
| `python3 tests/blender/tip_cuffs.py` | Reimported skin and metaball hoof cuffs, body topology, ankle binding and bend contact |
| `python3 tests/blender/metaball_builder.py` | Metaball body, triangle budget, weights, asymmetric mounts, deterministic rebuild |
| `python3 tests/blender/test_asset_validation.py` | Likeness and section gate scoring (unittest) |
| `python3 tests/blender/export_contact.py -- CREATURE.glb` | Planted-foot height and drift in an exported walk. The main suite also calls it. |

## GLB import

```sh
python3 tests/glb_import_cli.py   # no Blender: NumPy only
python3 tests/glb_animation.py    # add Blender (blender -b --python-exit-code 1 -P ...) for the exact-export check
```

`glb_import_cli.py` checks that `pf glb import` refuses bad inputs before it needs Blender, and that `verify` catches changed files. `glb_animation.py` checks that a lost leaf-joint rotation fails comparison and that exact export refuses retimed strips.

## Model adapter protocol

```sh
python3 -m unittest tests/ai/test_model_protocol.py    # no Blender, no model
```

Checks the `globberator-model/1` request and reply handling against `tests/ai/stub_adapter.py`. It covers having no model configured, round trips, and adapter errors.

## Development tools (not tests)

These report or preview rather than pass or fail. They live in `tools/`.

| Command | Purpose |
| --- | --- |
| `python3 tools/qualify_parts.py -- PART_ID --out DIR` | Structure check for a part (research process step 5) |
| `python3 tools/metaball_compare.py -- DIR humanoid swimmer flyer [--renders]` | Compare solid and metaball construction on the test rigs |
| `python3 tools/make_articulated_fixture.py -- RECIPE.json LIMB_UID DIR` | Build a rigid overlapping-joint variant of one limb pair |
| `python3 tools/preview_swept_joint.py -- RECIPE.json LIMB_UID DIR` | Preview swept limb surfaces and torso depth through motion |
| `python3 tools/render_animation_library.py [--check]` | Regenerate or verify the animation library sheets and manifest |

## Checking a finished asset

Use the [stage checkpoint map](../docs/asset-checkpoints.md) for inputs, build-local expectations and evidence to retain. Run the moving, static, invalid-binding and grouped-failure fixtures with `python3 tests/blender/staged_audit.py` or `blender -b --python-exit-code 1 -P tests/blender/staged_audit.py`.

Choose probes that match the asset and run them against the delivered files. Adapt fixture-based scripts in the build directory, using the actual mesh names, moving regions, clip names, contact schedule and root-motion convention. Write down the expected range and its basis before measuring. Keep the frame with the worst result so a reviewer can reproduce it.

| Output question | Starting point | What to adapt or inspect |
| --- | --- | --- |
| Does the creature keep its proportions and joint thickness? | `blender/test_asset_validation.py`, `globberator/asset_validation.py` | Use target landmarks and cross-sections. Compare rest, loaded and recovery poses in a consistent local frame. |
| Does the skin hold together? | `blender/output_surface.py`, `blender/anatomy_parts.py` | Measure edge length change on continuous skin. At intended joins on separate pieces, measure paired surface landmarks or overlap depth through the bend. Inspect the join from both sides. |
| Does the export preserve the authored motion? | `blender/posture_exports.py` | Compare evaluated surfaces in the source and reimported asset at matching times. Check each requested clip by name. Review the authored poses against the reference as well. |
| Are supports planted and joints bending plausibly? | `blender/export_contact.py`, `phase_f_walk.py`, `phase_f_paw_contact.py` | The export probe expects a walk contact report and rigid sole vertices. For soft pads or different actions, select evaluated contact patches and the appropriate stance windows. Measure signed joint bend and body height separately. |
| Do other actions accomplish their purpose? | `blender/application_motion.py`, `phase_f_transitions.py` | Choose a measurable outcome such as a tip reaching its target, a gripping surface closing, or a wing unfolding. Check attachment and recovery, then inspect the clip boundary in playback. |

For a skinned GLB, the following probe measures world-space edge lengths at half-frame intervals against the mesh in the armature's rest pose. Supply an asset-specific factor. For example, a factor of 2 allows edges to grow to twice or shrink to half their rest length. The probe reports the worst frame and vertex pair. It covers edges inside the selected mesh; gaps between disconnected surfaces require the separate join check above.

```sh
blender -b --python-exit-code 1 -P tests/blender/output_surface.py -- creature.glb \
  --clip "walk" --mesh "Body" --max-factor 2
```

## External workspace

Run `blender -b -t 2 --factory-startup --python-exit-code 1 -P tests/blender/workspace_safety.py` for filesystem and state checks. Run `python3 tests/blender/workspace_cli.py` with Blender on PATH for the external two-stage handoff. It renders review views, moves the workspace and samples playback of both saved GLBs after reimport.

## Rust engine and Blender handoff

Check real Three.js playback on one or more exported Rust game GLBs, using
Node without a GPU or Blender. From the repository root:

```sh
npm ci --prefix rust/tools --include=dev
cargo run --locked --release --manifest-path rust/Cargo.toml -p gb-tools \
  --example three_playback -- creature.glb
```

Pass multiple GLB paths to check them together. This compares joint and
skinned-vertex positions against Rust playback, not the artistic intent of
the motion or engine-specific constraints.

Run `python3 -m unittest tests.test_local_engine` to check launcher
failure handling without compiling the engine.

With Rust and Cargo installed, run `python3 tests/local_handoff.py` with Blender on PATH. This builds a
game GLB, checks its rig against the editable moth, verifies the untouched
round trip, and checks overwrite protection from outside the checkout.
