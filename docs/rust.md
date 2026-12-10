# Rust route and Blender handoff

New standalone creatures are built with [globberator-rs](https://github.com/nsb1014/globberator-rs). This repository wraps its binary to package what it delivers, and converts an accepted Rust asset into an editable Blender scene when someone wants to finish it in Blender. The Rust repository knows nothing about this wrapper: main relies only on its documented commands and output files.

`pf rust` needs neither Blender nor `bpy` (only Python with NumPy), except for `pf rust handoff`. Write `pf rust` as `python3 pf.py rust` from this checkout.

## Set up

Build the binary in a globberator-rs checkout (`cargo build --release`), then pass `--bin target/release/globberator`, or set `GLOBBERATOR_RS_BIN` to its path. The review MP4 needs ffmpeg on `PATH`, or `FFMPEG` set. Nothing is downloaded, and the route never falls back to the Blender builder.

```sh
export GLOBBERATOR_RS_BIN=/path/to/globberator-rs/target/release/globberator
pf rust check --checkout /path/to/globberator-rs
```

`check` confirms that the binary runs and offers the commands the wrapper uses, and that ffmpeg runs. It records the binary's SHA-256 and, with `--checkout`, the commit it was built from.

## Build and deliver

Follow the build loop in the Rust repository's `AGENTS.md`: `globberator run init`, then `run candidate`, `run accept` and `run reject` until the asset matches the brief and passes an independent review. There are no human checkpoints between candidates. Then:

```sh
pf rust finish RUN --out DELIVERY
```

This runs `globberator run finish RUN`, which builds the GLB from the accepted candidate, runs Rust's five hard gates and renders `review.mp4` and the contact sheet from the exported GLB. If the gates pass, it copies everything into the new folder `DELIVERY`:

| File | Contents |
| --- | --- |
| `NAME.glb`, `NAME.asset.json`, `NAME.report.json` | The game GLB (detail levels, baked textures, clips, sockets), its sidecar and the build report |
| `review.mp4`, `contact_sheet.png`, `summary.json` | Rust's review video and sheet, rendered from that GLB |
| `recipe.json`, `run.json` | The accepted recipe and the run state, so the build can be repeated |
| `delivery.json` | The binary and its hash, the run and accepted candidate, the gates, and a SHA-256 for every file. The video entry records the GLB hash it was rendered from and the frame count after decoding. |

`DELIVERY` must not exist yet: a delivery is never overwritten. A failed build or failed gates write nothing. Hand the person the MP4, contact sheet and GLB together with the brief and references, and state any unresolved findings. They approve the asset or send it back. `pf rust verify DELIVERY` re-hashes the folder later.

In a [workspace](workspace.md), deliver into `scratch/rust/LABEL`, and save it with `pf project save` when Blender is available.

## Finish in Blender

Only when the person wants an editable Blender scene:

```sh
blender -b --python-exit-code 1 -P pf.py -- rust handoff DELIVERY --out HANDOFF
```

`python3 pf.py rust handoff ...` works too, where Python has the `bpy` module. The handoff:

1. Rebuilds the accepted recipe with the same binary (`globberator build recipe.json --dense`). This gives one full-resolution skinned clay mesh with vertex colours instead of the game GLB's detail levels and baked textures, so mesh edits leave no baked maps out of date. The binary must match the hash in `delivery.json`.
2. Checks the dense build against the delivered game GLB: joint names, parents and inverse binds, clip names and durations, and joint transforms sampled through every clip. It stops before importing if any of these differ.
3. Imports it with fixed settings: vertices not merged, the file's normals, the recipe's frame rate. It then restores what the importer would otherwise lose. Colours become exact float colour per vertex. Each clip's metadata (loop, events, travel, gait) goes onto its action. On Blender 5, normals are stored as exact float normals per vertex. Each clip stays on its own NLA track, and the scene opens at the rest pose.
4. Saves `HANDOFF/NAME.blend`, then proves an untouched round trip. It exports the scene with `pf ship --exact` and compares the result with the dense source. The comparison and its numbers are in `HANDOFF/handoff.json`, and the command fails if anything changed.

| Compared | Required |
| --- | --- |
| Joint set, parents, clip names and durations, triangles, scene and clip metadata | Exact |
| Positions, inverse binds, weights, colours | Within float precision (weights after the exporter drops influences of 1e-4 or less) |
| Normals | 1e-3 on Blender 5. 5e-3 on Blender 4.2 to 4.5, which store custom normals compressed. |
| World joint transforms at 240 times through every clip | 1e-5 m for position; 1e-4 per rotation/scale matrix element |
| Vertex count | Exact on Blender 5. Earlier versions may split vertices on edges the Rust mesh shares between more than two triangles, and only there. |

### Edit and re-export

After the handoff, the `.blend` is the source of truth for Blender edits. The Rust recipe and the delivered GLB stay the reproducible baseline, and edits never flow back into the recipe. Make bounded edits, then export with exact timing and compare against the source:

```sh
pf ship HANDOFF/NAME.blend --exact --out EXPORT
pf rust compare HANDOFF/source/NAME.glb EXPORT/NAME.glb
globberator video --glb EXPORT/NAME.glb --out EXPORT/review.mp4
```

`compare` lists every check that changed under `differences`, with the clips, vertex counts and largest differences involved. The list should contain only what you meant to edit. For example, after changing one clip and some weights, expect `joint_motion` and/or `joint_basis` (that clip only), plus `weights`. On Blender before 5.0, add `--compressed-normals`. Render a fresh MP4 from the new GLB for the person.

`--exact` writes each clip's keys at their own times. Without it, `pf ship` resamples clips onto whole frames, which shortens Rust clips that aren't on the frame grid (trot went from 0.400 s to 0.375 s in testing) and drops their metadata. Exact export needs:

- Each clip track holds one unretimed, untrimmed strip, whose action has the track's name. The handoff sets this up. If you change playback speed, repeat, reverse or trim on the strip, bake that timing into an action before exact export.
- No drivers on the armature. Bake driven or constrained motion to keys first.

Actions that aren't on a clip track are left out of the GLB.

**Normals after reshaping.** The handoff's exact normals belong to the original shape. After moving vertices, clear them with *Clear Custom Normals* in the mesh's Geometry Data panel (`bpy.ops.mesh.customdata_custom_splitnormals_clear()`) so that Blender shades the new shape. Weight, action and material edits don't need this.

**What the handoff cannot keep:** regenerating the asset from the recipe, Rust's candidate history, and control rigs or constraints (a GLB carries none). The Blender export is one dense mesh, without detail levels or baked textures. A Rust command that rebuilds game output from an edited GLB is planned separately.

## Tests

`python3 tests/rust_launcher.py` checks the launcher and delivery packaging without Blender or Rust. Every handoff also verifies its untouched round trip at runtime. After a Blender upgrade, run `pf rust handoff` on any delivery to confirm the importer and exporter still behave.

`python3 tests/rust_animation.py` checks that a lost leaf-joint rotation fails comparison. Run the same file with `blender -b --python-exit-code 1 -P tests/rust_animation.py` to also check that exact export refuses strip retiming. Both use temporary GLBs generated by the test.
