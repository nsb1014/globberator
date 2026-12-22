# Tests

Run from the checkout root with a Python that has `bpy`, NumPy, SciPy and
Pillow, or through a regular Blender with
`blender -b --python-exit-code 1 -P <script> --`.

| Command | Checks |
| --- | --- |
| `cargo test --locked --release --manifest-path rust/Cargo.toml` | The Rust engine |
| `python3 tests/glb_import_cli.py` | `pf glb import` refuses bad inputs before it needs Blender, and `verify` catches changed files. NumPy only |
| `python3 tests/glb_animation.py` | GLB comparison, and with Blender the exact round trip |
| `python3 tests/blender/toolkit_glb.py` | `ship`, `look` and `audit` on a small authored rig. Needs `blender` on PATH |
| `python3 tests/clip_switch.py` | A clip preview shows that clip and nothing else, also in a reopened scene |
| `python3 tests/blender/test_asset_validation.py` | Likeness and section gate scoring |
| `python3 -m unittest tests.test_surface_strain tests.test_local_engine` | Surface strain, and launcher failures |

## Checking a finished asset

Choose probes that match the asset and run them against the delivered files.
Use the actual mesh names, moving regions, clip names, contact schedule and
root-motion convention. Write down the expected range and its basis before
measuring. Keep the frame with the worst result so a reviewer can reproduce it.

| Output question | Starting point | What to adapt or inspect |
| --- | --- | --- |
| Does the creature keep its proportions and joint thickness? | `globberator/asset_validation.py` | Use target landmarks and cross-sections. Compare rest, loaded and recovery poses in a consistent local frame. |
| Does the skin hold together? | `pf audit GLB --surface-strain`, `pf rust motion deform GLB` | Look at the worst frames. At joins on separate pieces, inspect both sides through the bend. |
| Are supports planted and joints bending plausibly? | `pf rust motion audit GLB` | Read slip, ground contact and joint limits per clip. |
| Do other actions accomplish their purpose? | `pf rust motion samples GLB` | Choose a measurable outcome, such as a tip reaching its target or a wing unfolding. Then watch the clip boundary in playback. |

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
