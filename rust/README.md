# Rust engine

This directory holds Globberator's Rust engine, its motion studies and tests.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder. Run it from the repository root with
`python3 pf.py rust COMMAND`, or directly as shown below.

From this directory, run

```sh
cargo build --locked --release
./target/release/globberator help
./target/release/globberator describe --examples
cargo test --locked --release --workspace
```

For how to do anything with it, run `globberator guide`. It prints the pages in
[`docs`](docs/start.md), which are built into the program.
To see an edit in seconds while you work, use [`try`](docs/try.md). To check a
version while you go on editing, use [`keep`](docs/keep.md).
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

Cargo downloads crates on first build. The [motion studies](library/README.md)
and engine tests live here. Install the optional Khronos validator
with `npm ci --prefix tools` for GLB validation beyond structural checks.
Video export uses ffmpeg. See [motion controls](docs/motion-controls.md),
[motion ops, gaits and audits](docs/motion-ops.md),
[rig workflow](docs/rig-workflow.md) and [recipe optimization](docs/optimize.md).

For Blender editing, use the [local handoff](../docs/local-handoff.md).
The Rust recipe format is `globberator3js.recipe`. To use a model made
elsewhere, see [model import](docs/import.md). For scales, plates, spines or
feathers, see [thin pieces and rows](docs/rows.md). To fold or open them from one
value, see [drivers](docs/drivers.md). For a pouch, a face or a flexed muscle, see
[shapes](docs/shapes.md). To change the proportions of a whole region, see
[cages](docs/cages.md).

## Toolchain follow-up

Rust 1.93 reports future incompatibility in `nalgebra 0.26.2` in
`gb-parts` and through `mikktspace`. Before upgrading Rust, check `cargo report future-incompatibilities`
and test upgrades against the part generation, mesh and bake fixtures.

### Independent Three.js playback test

From the repository root, install the pinned development dependency and
check one or more animated game GLBs built with `python3 pf.py rust build`:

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

With the development dependency installed, the creature fixture
test also runs this check on its temporary exports and verifies that a
deliberate 1 cm skinned-vertex error is rejected. Otherwise the Rust suite
remains Node-independent for this check. To run that test explicitly:

```sh
cargo test --locked --release --manifest-path rust/Cargo.toml -p gb-tools --test gates creature_fixtures_pass_hard_gates -- --nocapture
```
