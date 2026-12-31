# Build a creature

Installed `globberator` or one source build:
`cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli`.
Use `rust/target/release/globberator` directly/PATH; recipe edits need no rebuild.
[Imports](import.md), [Blender](blender.md).

## The loop

```sh
globberator new --out base.json --template blank
globberator try base.json --views side,front
```

Edit recipe/ops; `globberator describe --examples`.
[Try/watch](try.md): no checks, saved recipe path.

```sh
globberator keep RECIPE
globberator kept RECIPE --id 0001 --deliver DIR
```

Actual recipe/ID; exact saved export. No required order; [checks](keep.md),
[review](review.md). --dense full clay/no UV maps; `globberator help build`
single textured tier (normally one skinned mesh; separate objects may remain).

Private .globberator/build-cache: 512MiB LRU textured LOD/UV + baked maps.
Summary buildCache/report timings.buildCache: hits/misses/bypass by resolved inputs, not filename/time.
Color can reuse geometry rebake maps. Assembly/material validation/export/PNG run.
Dense/rebuild-check bypass both; unavailable/corrupt cache rebuilds; delete when idle.
Env GLOBBERATOR_CACHE=off fresh benchmark.

## Find the right tool

`globberator find "shoulder goes flat"` tools/examples/cost/side effects/guide;
--kind measure / --reads glb. `globberator help motion mend` options.
`globberator guide` topics/core/sections; `globberator guide TOPIC#SECTION`,
`globberator guide TOPIC#full`; literal search `globberator guide feathers`. Markdown links name topics.
[Helper facing](holds.md#steer-position-and-facing-with-a-helper-joint).

## Edit without breaking what is attached

`globberator describe RECIPE`: retain part UID for attachments; `--views part:UID`.
[Assembly/mirrors](creature-assembly.md), [presets](presets.md).
