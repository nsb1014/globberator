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
