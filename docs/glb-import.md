# GLB import

Optional: open an existing skinned, animated GLB as an editable Blender scene, edit it, and export it again with a check of the mesh, rig and animation. New creatures don't need this; see [Build a creature](../rust/docs/start.md).

Run the commands below from this checkout. `compare` and `verify` need only Python with NumPy; `import` needs Blender.

## Import

```sh
blender -b --python-exit-code 1 -P blender_tools.py -- glb import FILE.glb --out IMPORT [--check-rig OTHER.glb] [--fps N]
```

`python3 blender_tools.py glb import ...` works too, where Python has the `bpy` module. The file must hold exactly one skinned mesh. A GLB with detail levels holds one per level, even when lower nodes are optional `MSFT_lod` alternatives outside the default scene; the exact round trip intentionally refuses that file rather than silently discarding levels. Use the dense editable handoff or a single-tier textured export. A single reduced mesh can still contain coincident UV seam wedges; if export reorders them and the correspondence is ambiguous, verification refuses instead of guessing. UVs, tangents and textures are not certified by this check. Before Blender starts, the import refuses an unreadable file, a file with no skinned mesh or several, and an `IMPORT` folder that already exists. Then it:

1. With `--check-rig` (another GLB of the same rig, such as a game export of the same asset), compares the two: joint names, parents and inverse binds, clip names and durations, and joint transforms sampled through every clip. It stops before importing if any of these differ.
2. Imports the file with fixed settings: vertices not merged, the file's normals, 30 fps (or `--fps`). It then restores what the importer would otherwise lose. Vertex colours become exact float colour per vertex. Clip metadata stored as `extras.globberator` on an animation goes onto its action. On Blender 5, normals are stored as exact float normals per vertex. Each clip stays on its own NLA track, and the scene opens at the rest pose.
3. Saves `IMPORT/NAME.blend`, then proves an untouched round trip. It exports the scene with `python3 blender_tools.py ship --exact` and compares the result with the source. The comparison and its numbers are in `IMPORT/import.json`, and the command fails if a checked difference exceeds the selected comparison profile. Exact timing and metadata do not imply bit-identical geometry or shading. The CLI and `import.json` print the profile, required compare flags and a runnable `compare_command` for this baseline.
4. Copies the source into `IMPORT/source/` and writes `IMPORT/import-manifest.json` with hashes for the saved scene, source and round-trip GLB. `python3 blender_tools.py glb verify IMPORT` re-hashes the folder later.

If import or exact export fails after creating the folder, inspect the JSON
error, `import.json` and the failed manifest. Verification rejects that
manifest. Keep any partial files for diagnosis and retry with a new folder.
The manifest contains local paths and hashes. Keep it local. Exact export
omits the import record even for scenes saved by earlier releases.

Unnamed clips use Blender's `Anim_0`, `Anim_1` naming by animation index.
Clip names must fit in 63 UTF-8 bytes so that the action and its NLA
track have the same name, including on Blender 5. Import reports the
animation index and byte count before Blender can truncate the name.
Exact export preserves the time of the first key. Comparison samples elapsed
time from each clip's own start. When a clip carries Globberator events,
the comparison also checks its start time so shifting keys cannot silently
move the motion relative to the event timestamps.

| Compared | Required |
| --- | --- |
| Joint set, parents, clip names and durations, triangles, scene and clip metadata | Exact |
| Named Globberator region assignment per matched vertex | Exact (source `_REGION` with scene `globberator.regions`) |
| Positions, inverse binds, weights, colours | Within float precision (weights after the exporter drops influences of 1e-4 or less) |
| Normals | 1e-3 on Blender 5. 5e-3 on Blender 4.2 to 4.5, which store custom normals compressed. |
| World joint transforms at 240 times through every clip | 1e-5 m for position; 1e-4 per rotation/scale matrix element |
| Vertex count | Exact, except that Blender before 5.0 splits vertices on edges shared by more than two triangles. Splits are allowed there and only there. |

The optional detail pass can select vertices by the point attribute `_REGION`.
Its scalar values are indices into the named `regions` list in the scene's
`globberator` custom property. Exact export includes custom vertex attributes;
the baseline comparison checks those named region assignments, including at
matched split vertices. Other arbitrary custom attributes, UVs, textures and
morph-normal deltas are not verified by this comparison.

## Edit and re-export

After the import, the `.blend` is the source of truth for Blender edits, and `IMPORT/source/NAME.glb` stays the baseline. Make bounded edits, then export with exact timing and compare against the source:

```sh
blender -b --python-exit-code 1 -P blender_tools.py -- ship IMPORT/NAME.blend --exact --out EXPORT
# Blender 4.2–4.5 compressed corner normals:
python3 blender_tools.py glb compare IMPORT/source/NAME.glb EXPORT/NAME.glb --compressed-normals
# Blender 5 float point normals:
python3 blender_tools.py glb compare IMPORT/source/NAME.glb EXPORT/NAME.glb --exact-mesh
python3 blender_tools.py look EXPORT/NAME.glb --out EXPORT/look --clip CLIP --frames 8
```

`compare` lists every check that changed under `differences`, with the clips, vertex counts and largest differences involved. The list should contain only what you meant to edit. For example, after changing one clip and some weights, expect `joint_motion` and/or `joint_basis` (that clip only), plus `weights`. Use the flags printed by the import (or saved in `import.json` under `comparison_profile.compare_flags`) rather than changing tolerances after seeing a failure. The strict standalone default uses a 1e-3 normal-component tolerance; pre-5 Blender imports use 5e-3 for compressed corner normals. A normal-only difference at that documented precision is not a change in clip timing, skin weights or joint positions. Show the person the `python3 blender_tools.py look` contact sheets of the edited clips.

`--exact` writes each clip's keys at their own times. Without it, `python3 blender_tools.py ship` resamples clips onto whole frames, which shortens clips whose keys aren't on the frame grid (a 0.400 s trot became 0.375 s in testing) and drops their metadata. Exact export needs:

- Each clip track holds one unretimed, untrimmed strip, whose action has the track's name. The import sets this up. If you change playback speed, repeat, reverse or trim on the strip, bake that timing into an action before exact export.
- No drivers on the armature. Bake driven or constrained motion to keys first.

Actions that aren't on a clip track are left out of the GLB.

**Normals after reshaping.** The import's exact normals belong to the original shape. After moving vertices, clear them with *Clear Custom Normals* in the mesh's Geometry Data panel (`bpy.ops.mesh.customdata_custom_splitnormals_clear()`) so that Blender shades the new shape. Weight, action and material edits don't need this.

**Limits.** A GLB carries no recipe, build history, control rigs or constraints, so the import has none of them. The export is one skinned mesh, as imported. This checkout has no step that turns an edited import back into game output with detail levels and baked textures; ship the edited mesh as it is.

## Tests

`python3 tests/glb_import_cli.py` checks the `python3 blender_tools.py glb` commands without Blender. Every import also verifies its untouched round trip at runtime. After a Blender upgrade, import any skinned GLB to confirm the importer and exporter still behave.

`python3 tests/glb_animation.py` checks that a lost leaf-joint rotation fails comparison. Run the same file with `blender -b --python-exit-code 1 -P tests/glb_animation.py` to also check that exact export refuses strip retiming. Both use temporary GLBs generated by the test.
