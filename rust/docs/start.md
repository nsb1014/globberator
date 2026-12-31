# Build a creature

Recipes author organic form, rig and motion together. Import hard custom
shapes/props/armor with [GLB/OBJ import](import.md); optional downstream
[Blender](blender.md) detail/clip edits. Finish silhouette changes before
final motion, fine surface detail later.

Use installed `globberator`. Source checkout:
`cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli`;
run `rust/target/release/globberator` by absolute path or on PATH.
Recompile only for engine changes, not recipe edits. Keep recipes, tries and exports in project folder outside versioned source.

## The loop

No required order.

```sh
globberator new --out base.json --template blank
globberator try base.json --views side,front
```

Edit recipe or pass ops file to `try`; draws without checks, saves edited
recipe. Continue from reported `recipe` path. Live edits:
`globberator try base.json --watch`. Worked edits: `globberator describe --examples`.
See [try](try.md). Compare references and play motion at normal speed.

```sh
globberator keep RECIPE
# Optional: globberator keep RECIPE --check ground,overlap --wait
globberator kept RECIPE --id 0001 --deliver DIR
```

Use actual kept ID/recipe path to deliver exact saved export, not a rebuild.
Request diagnostics for remaining questions. See [keep](keep.md), [review](review.md).

Full plain clay: `globberator keep RECIPE --dense` (no game UV textures).
Single textured game tier:
`globberator build RECIPE --lods 39000 --texture 2048 --out DIR` (normally
one skinned mesh; separately kept objects can remain). [Blender handoff](blender.md)
imports supported single skinned GLBs. Reduced LODs aren't required for detailing.

Textured builds reuse matching LOD/UV geometry/baked maps in private project
`.globberator/build-cache` (512 MiB LRU). Summary `buildCache`, report
`timings.buildCache` identify hits/misses/bypasses. Resolved inputs, not names
or dates, govern reuse: color changes may reuse geometry but rebake maps.
Assembly, material validation, export, PNG encoding still run. Dense and
explicit rebuild-check bypass both stages. Missing/corrupt cache rebuilds;
delete only with no builds running. `GLOBBERATOR_CACHE=off` benchmarks fresh.

## Find the right tool

`globberator find "shoulder goes flat"`: tools, runnable examples, costs,
side effects, guide; filter `--kind measure` or `--reads glb`.
`globberator help motion mend`: options.
`globberator guide`: every page/purpose, long pages core/section links.
`globberator guide TOPIC#SECTION` for section, `globberator guide TOPIC#full` for whole page;
search literal words (`globberator guide feathers`). Markdown links name topics.
For reachable hand/foot path and facing, animate helper joint and [hold](holds.md)
limb with `turn: true`.

## Edit without breaking what is attached

`globberator describe RECIPE`: stable part UIDs; preserve UID during revision
so attachments follow. Preview `--views part:UID`.
[Assembly](creature-assembly.md): mirrored edits; [presets](presets.md): reuse traits.
