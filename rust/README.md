# Rust engine

This directory holds Globberator's Rust engine, its part library and examples.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder. Run it from the repository root with
`python3 pf.py rust COMMAND`, or directly as shown below.

From this directory, run

```sh
cargo build --locked --release
./target/release/globberator help
./target/release/globberator build examples/beagle/recipe.json --out out/game
cargo test --locked --release --workspace
```

Cargo downloads crates on first build. The [catalog](library/README.md),
examples and engine tests live here. Install the optional Khronos validator
with `npm ci --prefix tools` for GLB validation beyond structural checks.
Video export uses ffmpeg. See [motion controls](docs/motion-controls.md),
[rig workflow](docs/rig-workflow.md) and [recipe optimization](docs/optimize.md).

For Blender editing, use the [local handoff](../docs/local-handoff.md).
The Rust recipe format is `globberator3js.recipe`. Keep it separate from
the optional [Blender builder](../docs/blender-builder.md)'s recipes.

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

With the development dependency installed, the existing Rust showcase
test also runs this check on its temporary exports and verifies that a
deliberate 1 cm skinned-vertex error is rejected. Otherwise the Rust suite
remains Node-independent for this check. To run that test explicitly:

```sh
cargo test --locked --release --manifest-path rust/Cargo.toml -p gb-tools --test gates showcases_pass_hard_gates -- --nocapture
```

## Portable CLI releases

From this directory, build each target with Rust, Python 3 and the MinGW-w64
x64 linker installed on Linux. Use a clean checkout so the examples contain
only tracked files.

```sh
rustup target add x86_64-unknown-linux-musl x86_64-pc-windows-gnu
for target in x86_64-unknown-linux-musl x86_64-pc-windows-gnu; do
    CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --locked --release --target "$target" &&
        python3 tools/package_cli.py "$target" || exit 1
done
(cd target/dist && sha256sum *.tar.gz *.zip > checksums.txt)
```

Extract each archive on its target OS. From outside the checkout, follow the
bundled AGENTS.md with a fresh working directory and both GLOBBERATOR_HOME
and GLOBBERATOR_LIBRARY unset. Verify that search finds foot_hoof, animations
list includes pawed_quadruped, and build writes a playable GLB. Check the
stdio MCP server with a tools/list request before publishing.
