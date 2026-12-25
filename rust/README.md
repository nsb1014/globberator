# Rust engine

This directory holds Globberator's Rust engine and its tests.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder.

## Run the CLI

Use an installed `globberator` executable if you have one. When working from
this source checkout, build the release CLI once if it is not already built.
From the repository root:

```sh
cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli
./rust/target/release/globberator guide start
```

For asset work, call that binary directly from your writable project folder,
using its absolute path or adding its directory to PATH. If you set
`CARGO_TARGET_DIR`, use the matching release binary there. Recipe edits do
not require another Cargo invocation. The guides use `globberator` for this
executable. Rebuild after changing engine source, or use
`python3 pf.py rust COMMAND` to have Cargo do so automatically. That Python
launcher also provides the Blender handoff and additive-control baking.

For engine development, run `cargo test --locked --release --workspace` from
this directory.

To find the tool for a problem, run `globberator find "feet slide"`.
For how to do anything with it, run `globberator guide`. It prints the pages in
[`docs`](docs/start.md), which are built into the program.
To see an edit in seconds while you work, use [`try`](docs/try.md). To check a
version while you go on editing, use [`keep`](docs/keep.md).
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

Cargo downloads crates on first build. Video export uses ffmpeg. For Khronos GLB validation beyond the
structural checks, run `npm ci --prefix tools`. For Blender editing, use the
[local handoff](../docs/local-handoff.md). The recipe format is `globberator.recipe`, version 1.
