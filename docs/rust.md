# Rust route and Blender handoff

New standalone creatures are built with [globberator-rs](https://github.com/nsb1014/globberator-rs), a separate repository with its own build loop, gates and review renders; follow its `AGENTS.md`. Nothing in this repository runs or depends on it. This repository only reads the GLB files it writes: it opens a dense GLB as an editable Blender scene when someone wants to finish the asset in Blender, and compares GLBs.

Write `pf rust` as `python3 pf.py rust` from this checkout. `compare` and `verify` need only Python with NumPy; `handoff` needs Blender.

## Finish in Blender

Only when the person wants an editable Blender scene. In globberator-rs, build the accepted recipe as a dense GLB: `globberator build RECIPE --dense --out DIR`. This gives one full-resolution skinned clay mesh with vertex colours instead of the game GLB's detail levels and baked textures, so mesh edits leave no baked maps out of date. Then:

```sh
blender -b --python-exit-code 1 -P pf.py -- rust handoff DIR/NAME.glb --game GAME.glb --out HANDOFF
```

`python3 pf.py rust handoff ...` works too, where Python has the `bpy` module. Before Blender starts, the handoff refuses a file that isn't a dense globberator-rs GLB (one skinned mesh, with globberator metadata in its scene extras) and an `HANDOFF` folder that already exists. Then it:

1. With `--game` (the delivered game GLB from the same recipe), checks the dense build against it: joint names, parents and inverse binds, clip names and durations, and joint transforms sampled through every clip. It stops before importing if any of these differ.
2. Imports the dense GLB with fixed settings: vertices not merged, the file's normals, 30 fps (or `--fps`). It then restores what the importer would otherwise lose. Colours become exact float colour per vertex. Each clip's metadata (loop, events, travel, gait) goes onto its action. On Blender 5, normals are stored as exact float normals per vertex. Each clip stays on its own NLA track, and the scene opens at the rest pose.
3. Saves `HANDOFF/NAME.blend`, then proves an untouched round trip. It exports the scene with `pf ship --exact` and compares the result with the dense source. The comparison and its numbers are in `HANDOFF/handoff.json`, and the command fails if anything changed.
4. Copies the source into `HANDOFF/source/` and writes `HANDOFF/handoff-manifest.json` with a SHA-256 for every file. `pf rust verify HANDOFF` re-hashes the folder later.

| Compared | Required |
| --- | --- |
| Joint set, parents, clip names and durations, triangles, scene and clip metadata | Exact |
| Positions, inverse binds, weights, colours | Within float precision (weights after the exporter drops influences of 1e-4 or less) |
| Normals | 1e-3 on Blender 5. 5e-3 on Blender 4.2 to 4.5, which store custom normals compressed. |
| World joint transforms at 240 times through every clip | 1e-5 m for position; 1e-4 per rotation/scale matrix element |
| Vertex count | Exact. Blender before 5.0 splits vertices on edges shared by more than two triangles, so for older dense GLBs that have such edges, splits are allowed there and only there. Current globberator-rs meshes have none. |

### Edit and re-export

After the handoff, the `.blend` is the source of truth for Blender edits. The Rust recipe and the delivered GLB stay the reproducible baseline, and edits never flow back into the recipe. Make bounded edits, then export with exact timing and compare against the source:

```sh
pf ship HANDOFF/NAME.blend --exact --out EXPORT
pf rust compare HANDOFF/source/NAME.glb EXPORT/NAME.glb
```

`compare` lists every check that changed under `differences`, with the clips, vertex counts and largest differences involved. The list should contain only what you meant to edit. For example, after changing one clip and some weights, expect `joint_motion` and/or `joint_basis` (that clip only), plus `weights`. On Blender before 5.0, add `--compressed-normals`. Show the person a fresh render of the new GLB (globberator-rs renders GLBs with `video --glb`).

`--exact` writes each clip's keys at their own times. Without it, `pf ship` resamples clips onto whole frames, which shortens Rust clips that aren't on the frame grid (trot went from 0.400 s to 0.375 s in testing) and drops their metadata. Exact export needs:

- Each clip track holds one unretimed, untrimmed strip, whose action has the track's name. The handoff sets this up. If you change playback speed, repeat, reverse or trim on the strip, bake that timing into an action before exact export.
- No drivers on the armature. Bake driven or constrained motion to keys first.

Actions that aren't on a clip track are left out of the GLB.

**Normals after reshaping.** The handoff's exact normals belong to the original shape. After moving vertices, clear them with *Clear Custom Normals* in the mesh's Geometry Data panel (`bpy.ops.mesh.customdata_custom_splitnormals_clear()`) so that Blender shades the new shape. Weight, action and material edits don't need this.

**What the handoff cannot keep:** regenerating the asset from the recipe, Rust's candidate history, and control rigs or constraints (a GLB carries none). The Blender export is one dense mesh, without detail levels or baked textures. globberator-rs can make game output (detail levels, baked maps) from an exported dense GLB with its own `game --glb` command; see that repository.

## Tests

`python3 tests/rust_cli.py` checks the `pf rust` commands without Blender or Rust. Every handoff also verifies its untouched round trip at runtime. After a Blender upgrade, run `pf rust handoff` on any dense GLB to confirm the importer and exporter still behave.

`python3 tests/rust_animation.py` checks that a lost leaf-joint rotation fails comparison. Run the same file with `blender -b --python-exit-code 1 -P tests/rust_animation.py` to also check that exact export refuses strip retiming. Both use temporary GLBs generated by the test.
