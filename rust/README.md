# Rust engine

This directory holds Globberator's Rust engine and its tests.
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

To find the tool for a problem, run `globberator find "feet slide"`.
For how to do anything with it, run `globberator guide`. It prints the pages in
[`docs`](docs/start.md), which are built into the program.
To see an edit in seconds while you work, use [`try`](docs/try.md). To check a
version while you go on editing, use [`keep`](docs/keep.md).
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

Cargo downloads crates on first build. Video export uses ffmpeg. For Khronos GLB validation beyond the
structural checks, run `npm ci --prefix tools`. For Blender editing, use the
[local handoff](../docs/local-handoff.md). The recipe format is `globberator.recipe`, version 1.
