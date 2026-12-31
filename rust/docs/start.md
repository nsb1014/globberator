# Build a creature

Use the installed `globberator`. Only build from source if a matching
executable is not already installed:
`cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli`.
Then run `rust/target/release/globberator` directly or put it on PATH.
Recipe edits do not require a rebuild.
[Imports](import.md), [Blender](blender.md).

## The loop

```sh
globberator new --out base.json --template blank
globberator try base.json --views side,front
```

Edit the recipe or pass an operations file to `try`.
`globberator describe --examples` shows worked edits.
[Try/watch](try.md) saves a recipe and reports its path without running checks.

```sh
globberator keep RECIPE
globberator kept RECIPE --id 0001 --deliver DIR
```

Use the actual recipe path and saved ID. Delivery copies the exact saved
export. There is no required order. See [checks](keep.md) and [review](review.md).
`--dense` exports the full clay mesh without UV maps.
`globberator help build` shows how to export a single textured detail tier.
It normally contains one skinned mesh; separate objects may remain.

The private `.globberator/build-cache` stores textured detail-level geometry,
UVs and baked maps. It holds up to 512 MiB and evicts the least recently used
entries. Summary `buildCache` and report `timings.buildCache` show hits, misses
and bypasses. Reuse depends on resolved inputs, not filename or time.
A color change can reuse geometry but bake new maps. Assembly, material
validation, export and PNG encoding still run. Dense exports and rebuild
checks bypass both cached stages. Unavailable or corrupt caches are rebuilt.
Delete the cache only when idle. Set `GLOBBERATOR_CACHE=off` for a fresh benchmark.

## Find the right tool

`globberator find "shoulder goes flat"` lists tools, examples, costs, side
effects and guides. Filter with `--kind measure` or `--reads glb`.
`globberator help motion mend` lists command options.
`globberator guide` lists topics, core text and sections.
Use `globberator guide TOPIC#SECTION` for a section, or
`globberator guide TOPIC#full` for the whole page.
Search for literal words with `globberator guide feathers`.
Markdown links name guide topics.
[Helper facing](holds.md#steer-position-and-facing-with-a-helper-joint).

## Edit without breaking what is attached

`globberator describe RECIPE` lists stable part identifiers (UIDs).
Keep a part's UID so its attachments follow. Preview with `--views part:UID`.
[Assembly/mirrors](creature-assembly.md), [presets](presets.md).
