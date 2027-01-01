# From a local Rust recipe to Blender

The [Rust engine](../rust/README.md) builds the creature. Hand its output to
Blender for detail work and animation cleanup. The two exchange meshes and
baked animations as GLB. To bring a model the other way, into a recipe, use
`globberator help import`.

## Set up the local engine

Use the [compiled CLI](../rust/README.md#run-the-cli) for ordinary modeling,
animation, previews and standalone exports. The Blender handoff calls
that same executable directly: put `globberator` on PATH, or give
`--engine /path/to/globberator` to `python3 blender_tools.py handoff`. It never invokes Cargo or
builds engine source. A failed dense export stops the handoff. Baking additive
controls only needs Blender, not the Rust executable.

For the optional Khronos validator, install Node and run
`npm ci --prefix rust/tools`. The build, validate and handoff JSON summaries
identify the validator under `validation.validator`. Without Node or the
package, the engine reports structural checks only. The handoff also
compares the Blender round trip independently.

## Edit a creature

Use Blender 4.2+ on PATH with the usual Globberator dependencies, or run
the command with a Python installation containing bpy. The import opens a
fresh scene. Run this in a separate process with a new output directory.

```sh
python3 blender_tools.py handoff RECIPE.json --out out/creature
python3 blender_tools.py glb verify out/creature/edit
blender out/creature/edit/creature.blend
```

The handoff copies the recipe, builds a dense skinned GLB in `dense/`, and
imports it into Blender. The dense folder also holds the asset sidecar and
build report. A successful command saves the editable rig, re-exports the
untouched scene and checks it against the source. Review `edit/import.json`
for the measurements. A failure leaves the files for diagnosis. Use a
fresh output folder to retry. Verify the baseline before making edits and
save your work as a separate file.

See [GLB import and comparison](glb-import.md) for the properties checked,
tolerances, and exact export requirements. The editable scene has baked
tracks. Blender edits stay in the scene and do not rewrite the Rust recipe.

## Edit the exact kept delivery

If the asset was kept with particular build settings, use its actual delivery
manifest rather than guessing the settings again:

    globberator kept RECIPE.json --deliver out/kept
    python3 blender_tools.py handoff --delivery out/kept/delivery.json --out out/edit-kept

The delivery's recipe and game GLB must still match their SHA256 hashes.
The dense rebuild uses the kept clip selection, animation/root-motion flags,
voxel, smoothing and sculpt settings. It deliberately leaves out the original
game LOD counts, texture size and ambient-occlusion samples. The dense GLB must
match the delivered rig, clip timing and sampled joint motion before Blender
opens it; a mismatch stops the handoff. Do not pass a separate rig reference
with this route. The report records the delivered engine source digest and the
local executable hash separately (they do not prove the same engine version),
and records which options were forwarded in handoff.json. The dense geometry
is newly built, not the exact kept game mesh. The ordinary recipe-only
handoff is still useful when no delivery exists.

## Game export

```sh
globberator build RECIPE.json --name creature --out out/game
python3 blender_tools.py handoff RECIPE.json --check-rig out/game/creature.glb --out out/rig-check
```

Game exports can contain multiple skinned detail levels and baked maps.
The optional rig check compares skeleton and motion against that file before
importing the single dense mesh. It does not regenerate detail levels from
Blender edits. Use `globberator validate --glb FILE` for file integrity and playback compatibility,
and selected visual overlays for the actual asset. Passing the round trip alone says
nothing about how lifelike the movement looks.

For an optional UV-mapped, single-tier mesh rather than the dense clay handoff,
export one set of game triangles and import that GLB directly:

    globberator build RECIPE.json --lods 39000 --texture 2048 --out out/uv
    blender -b --python-exit-code 1 -P blender_tools.py -- glb import out/uv/NAME.glb --out out/edit-uv

Use the desired clip/root-motion settings as needed. This path imports one
skinned mesh with UVs and maps from the game exporter, not a new remesher.
The round-trip checks do not certify UV or texture fidelity; verify those
separately for detail work. Keep the exported game GLB and edit a separate copy.

## Optional additive limb controls

Use `python3 blender_tools.py handoff RECIPE --out NEW_DIR --controls` for a
separate `controls.blend`. This requires articulated limb chains. Import
and verification save the baseline in `edit/` before controls are created.
The controls use local additive FK rotations on non-deforming bones.
They leave the imported actions on the deform bones and start at zero.
The copy is saved only after comparing all joint transforms and a subset
of mesh landmarks at rest and at nine times per imported NLA track.
A temporary visual bake also checks each integer frame of every track
against its neutral-control pose and deformed landmarks. The handoff
reports the maximum difference per track and discards the temporary
actions before saving the editable copy.
Keep Blender-specific edits in this copy. Re-export and validate the edited
motion separately. The Rust game GLB retains the original baked animation.

Dense exports and game recipes with `rig.exportMetadata`
enabled carry version 1 rig metadata as JSON text in scene
`extras.globberator.rigJson`. Coordinates are in metres with +Y up and +Z
forward. Chain IDs map to ordered bone names, joint positions, pole points,
parents, axes and limits where available. Contact timing lives in the
sibling clips map. Text preserves precision and nested arrays across Blender
custom properties. Unsupported or inconsistent metadata stops control
creation. Plain import remains available.

### Export an FK edit

Key the FK rotations in the imported clip action. Keep the original strip
timing and quaternion channels. Exit NLA tweak mode before saving. Exact
export refuses keyed FK handles because it mutes constraints. Bake a new
copy first.

```sh
python3 blender_tools.py bake-controls edited.blend --out baked.blend
blender -b --python-exit-code 1 -P blender_tools.py -- ship baked.blend --exact --out export
# Use comparison_profile.compare_flags from handoff/edit/import.json.
# For Blender 4.2–4.5 compressed corner normals:
python3 blender_tools.py glb compare handoff/dense/creature.glb export/baked.glb --compressed-normals
globberator validate --glb export/baked.glb
```

The bake compares evaluated deform matrices and sampled mesh landmarks
before and after removing the handles. It checks every clip at integer
frames, original key times and the midpoint between consecutive samples.
Edited rotations use intervals of at most one eighth of a frame. A nonfinite
result or an absolute difference above 0.0001 stops the save. The JSON
report gives the sample count and largest difference per clip.

The baker samples the edited deform rotations on the original keys and
integer frames, then removes the handles and their constraints from the
new file. Keep the control scene for subsequent edits. Only the baked
copy and the GLB shipped from it include the transferred changes. Check
the comparison for the expected clip differences. The two-clip regression
in `tests/fk_handoff.py` changes one forepaw in walk while preserving idle.
