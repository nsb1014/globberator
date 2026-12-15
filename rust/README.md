# Local Rust engine

This directory contains a one-time copy of the MIT-licensed engine and data from
[globberator-rs at ce03c55](https://github.com/nsb1014/globberator-rs/tree/ce03c55264f5f397a0708b646b83186c2ce25c06).
See [LICENSE](LICENSE). The two copies evolve independently. No external
checkout, Git dependency, submodule, prebuilt engine or update script is used.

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
the default Blender builder's recipes.

## Check the snapshot

Run `python3 tools/check_rust_snapshot.py` from the repository root.
The check is offline. [snapshot.json](snapshot.json) records the full
upstream commit and SHA-256 hashes. The hash of `library/LOCK.json`
pins the existing per-asset hashes. The check also covers local additions
and overrides under `local_sha256`. Review intentional changes and update
only their local hashes. Preserve upstream hashes until a new import.
Build output, installed npm packages and local project data are excluded.

## Toolchain follow-up

Rust 1.93 reports future incompatibility in `nalgebra 0.26.2` in
`gb-parts` and through `mikktspace`. Before upgrading Rust, check `cargo report future-incompatibilities`
and test upgrades against the part generation, mesh and bake fixtures.
