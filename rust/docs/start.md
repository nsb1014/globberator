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

When a version looks right, keep its export. Request only diagnostics that help answer a remaining question:

```sh
globberator keep RECIPE
# Optional: globberator keep RECIPE --check ground,overlap --wait
globberator kept RECIPE --id 0001 --deliver DIR
```

Use the actual kept ID and recipe path; deliver the exact saved export,
not a rebuild. See [keep](keep.md) and [review](review.md).

Dense plain clay (`globberator keep RECIPE --dense`) retains the full mesh
without game UV textures; a downstream Blender detail pass can use this.
For one textured game detail tier instead, export one triangle budget with
`globberator build RECIPE --lods 39000 --texture 2048 --out DIR`.
This is normally one skinned mesh; separately kept objects can remain.
See [Blender handoff](blender.md) to import a supported single skinned GLB. Reduced detail tiers are useful for game
exports, not a prerequisite to detailing.

Multi-tier game GLBs have only the finest available mesh of each object in
the default scene (normally LOD0). Their lower mesh nodes remain in the file,
linked by optional `MSFT_lod` references, not drawn on top of the fine mesh.
The bundled viewer and native review tools can select those levels, including
from older all-levels-in-scene exports. A player without the extension should
show the finest mesh; other engines may not import the alternate tiers
automatically. Check your importer before relying on authored LOD switching.
The exact Blender handoff still requires one skinned mesh; use dense or a
single-tier game export, not the multi-tier file.

Repeated textured builds reuse matching LOD/UV geometry and baked maps inside
the project's private `.globberator/build-cache` folder (up to 512 MiB, least recently used
entries evicted first). `buildCache` in the build summary (and
`timings.buildCache` in the report) explains hits, misses and bypasses. It uses resolved inputs, not recipe names or dates:
changing color may reuse geometry but still bake new maps. Assembly, material
validation, export and PNG encoding still run. Dense exports bypass both stages.
An unavailable or corrupt cache is rebuilt as needed; deleting the cache
while no builds are running is safe. Set `GLOBBERATOR_CACHE=off` in the
process environment to benchmark a completely fresh build. The explicit
rebuild check also bypasses both stages.

## Find the right tool

`globberator find "shoulder goes flat"` returns tools, runnable examples,
costs, side effects and the guide to read. `--kind measure` or `--reads glb`
narrows it. `globberator help motion mend` gives command options.
`globberator guide` lists every page with its purpose; long pages show a core and section links. Use
`globberator guide TOPIC#SECTION` for a section, `globberator guide TOPIC#full` for the whole page, or search literal words such as
`globberator guide feathers`. Markdown links in these pages name guide topics.
To steer a hand or foot along a path and to any reachable facing, animate
a helper joint and [hold](holds.md) the limb to it with `turn: true`.

## Edit without breaking what is attached

Use `globberator describe RECIPE` for stable part UIDs; keep a UID when
revising a part so its attachments follow. Preview with `--views part:UID`.
See [assembly](creature-assembly.md) for mirrored edits and [presets](presets.md)
for reusing traits.
