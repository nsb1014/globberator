# Tests

Before writing or changing tests, read [testing](../docs/testing.md).

Run from the checkout root with a Python that has `bpy`, NumPy, SciPy and
Pillow, or through a regular Blender with
`blender -b --python-exit-code 1 -P <script> --`.

| Command | Checks |
| --- | --- |
| `cargo test --locked --release --manifest-path rust/Cargo.toml` | The Rust engine |
| `python3 tests/glb_import_cli.py` | `python3 blender_tools.py glb import` refuses bad inputs before it needs Blender, and `verify` catches changed files. NumPy only |
| `python3 tests/glb_animation.py` | GLB comparison, and with Blender the exact round trip |
| `python3 tests/blender/toolkit_glb.py` | `ship`, `look` and `audit` on a small authored rig. Needs `blender` on PATH |
| `python3 tests/clip_switch.py` | A clip preview shows that clip and nothing else, also in a reopened scene |
| `python3 tests/blender/test_asset_validation.py` | Likeness and section gate scoring |
| `python3 -m unittest tests.test_surface_strain tests.test_handoff_cli` | Surface strain and Blender handoff routing/failures |

## Reviewing a finished asset

Choose probes that match the asset and run them against the delivered files.
Use the actual mesh names, moving regions, clip names, contact schedule and
root-motion convention. Write down the expected range and its basis before
measuring. Keep the frame with the worst result so a reviewer can reproduce it.

| Output question | Starting point | What to adapt or inspect |
| --- | --- | --- |
| Does the creature keep its proportions and joint thickness? | `globberator/asset_validation.py` | Use target landmarks and cross-sections. Compare rest, loaded and recovery poses in a consistent local frame. |
| Does the skin hold together? | `python3 blender_tools.py audit GLB --surface-strain`, `globberator render --glb GLB --show stretch --clip CLIP --out DIR` | Look at selected or worst sampled frames. At joins on separate pieces, inspect both sides through the bend. |
| Are supports planted and joints bending plausibly? | `globberator motion audit GLB` | Read slip, ground contact and joint limits per clip. |
| Do other actions accomplish their purpose? | `globberator motion samples GLB` | Choose a measurable outcome, such as a tip reaching its target or a wing unfolding. Then watch the clip boundary in playback. |

## Rust engine and Blender handoff

### Three.js playback

From the repository root, install the pinned development dependency and
check one or more animated game GLBs built with `globberator build`:

```sh
npm ci --prefix rust/tools --include=dev
cargo run --locked --release --manifest-path rust/Cargo.toml -p gb-tools --example three_playback -- /path/to/asset.glb
```

This command needs Node 20+ but no GPU, browser or other checkout. It fails
if the runtime is missing, playback fails, or a sampled world position
differs by more than 0.0001 m (0.1 mm, above ordinary float rounding).
It compares the Rust renderer with Three.js GLTFLoader, AnimationMixer
and CPU skinning on the **same file**. It replaces only texture decoding.
The supported input is the Rust export layout: one shared skin, one
primitive per mesh, uniquely named animations.

Every clip is tested at up to 32 evenly distributed intervals (start key
and true midpoint), plus its final key without wrapping. Every LOD is
checked at every sample, including every joint and up to 128 evenly
spaced vertex indices per LOD. Each JSON result reports the clip names,
LOD count, time sample count and maximum error. This is playback parity,
not a check of artistic quality, GPU rendering or anatomical joint limits.

With the development dependency installed, the test
`small_bodies_export_declared_contracts_and_measurements` also runs this check on the walker, flyer
and swimmer it builds, and verifies on the walker that a
deliberate 1 cm skinned-vertex error is rejected. Otherwise the Rust suite
remains Node-independent for this check. To run that test explicitly:

```sh
npm ci --prefix rust/tools --include=dev
cargo test --locked --release --manifest-path rust/Cargo.toml -p gb-tools --test gates small_bodies_export_declared_contracts_and_measurements -- --exact --nocapture
```

It should say that 1 test passed, with no line about skipping Three.js.

To compare contact events and the loop seam too, for in-place and root-motion clips:

```sh
globberator motion samples GAME.glb --out SAMPLES.json
node rust/tools/three_motion_parity.mjs rust/tools GAME.glb SAMPLES.json OUT.json
```

A missing seam sample, an open seam or a repeat that departs from the engine fails, and the script exits 1.

### Handoff

Run `python3 -m unittest tests.test_handoff_cli` to check direct executable selection, handoff and baking routing, and failure handling without compiling the engine.

With compiled `globberator` and Blender on PATH, run `python3 tests/local_handoff.py`. This builds a
game GLB, checks its rig against the editable copy, verifies the untouched
round trip, and checks overwrite protection from outside the checkout.
