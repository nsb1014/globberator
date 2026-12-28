# Build a creature

Globberator builds continuous organic form, rigs and editable motion from a
recipe. Author the silhouette, base geometry, rig and action together for fast
iteration. Hard custom shapes, props and armor made elsewhere can join the
recipe through native [GLB/OBJ import](import.md). Blender is an optional
downstream [detail and clip editor](blender.md); do silhouette-changing work
before finalizing motion, and add fine surface detail later.

Use the installed compiled `globberator` directly. From a source checkout,
build once with
`cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli`
and use the resulting `rust/target/release/globberator` by absolute path or
on PATH. Rebuild for engine changes, not recipe edits. Keep recipes, tries and exports
in your project folder outside versioned source.

## The loop

Edit, look, edit. Choose tools as needed; there is no required order.

```sh
globberator new --out base.json --template blank
globberator try base.json --views side,front
```

Edit the recipe directly or pass an optional ops file to `try`. It draws
without checks and saves the edited recipe; continue from the reported
`recipe` path. Use `globberator try base.json --watch` for live edits or
`globberator describe --examples` for small worked edits. See [try](try.md).
Continue variants from their recipe. Compare references and watch motion
at normal speed; passing checks alone does not mean the brief is met.

When a version looks right, keep it for background checking:

```sh
globberator keep RECIPE
globberator kept RECIPE --id 0002 --wait
globberator kept RECIPE --id 0002 --deliver DIR
```

Use the actual kept ID and recipe path; deliver the exact fully checked export,
not a rebuild. See [keep](keep.md) and [review](review.md).

Dense plain clay (`globberator keep RECIPE --dense`) retains the full mesh
without game UV textures; a downstream Blender detail pass can use this.
For one textured game detail tier instead, export one triangle budget with
`globberator build RECIPE --lods 39000 --texture 2048 --out DIR`.
This is normally one skinned mesh; separately kept objects can remain.
The repository's optional Blender `glb import` workflow opens supported single
skinned GLBs; see [local handoff](../../docs/local-handoff.md) for the command and verify
UVs and textures separately. Reduced detail tiers are useful for game
exports, not a prerequisite to detailing.

## Find the right tool

`globberator find "shoulder goes flat"` returns tools, runnable examples,
costs, side effects and the guide to read. `--kind measure` or `--reads glb`
narrows it. `globberator help motion mend` gives command options.
`globberator guide` lists every page with its purpose; use
`globberator guide TOPIC#SECTION` or search literal words such as
`globberator guide feathers`. Markdown links in these pages name guide topics.
For a limb following an animated helper joint, [holds](holds.md) with
`turn:true` preserve the starting relative facing, not an arbitrary
world orientation.

## Edit without breaking what is attached

Use `globberator describe RECIPE` for stable part UIDs; keep a UID when
revising a part so its attachments follow. Preview with `--views part:UID`.
See [assembly](creature-assembly.md) for mirrored edits and [presets](presets.md)
for reusing traits.
