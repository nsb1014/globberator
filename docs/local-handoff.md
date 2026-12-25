# From a local Rust recipe to Blender

The [Rust engine](../rust/README.md) builds the creature. Hand its output to
Blender for detail work and animation cleanup. The two exchange meshes and
baked animations as GLB. To bring a model the other way, into a recipe, use
[model import](../rust/docs/import.md).

## Set up the local engine

The handoff wrapper uses Rust and Cargo, plus the Blender installation below.
Each `pf rust` invocation uses `cargo run --locked --release` with the included
manifest when running the engine. Cargo checks for changes and builds as needed.
Progress goes to stderr so engine JSON on stdout stays readable; a failed build
stops the command. For ordinary modeling, animation, previews, and standalone
exports/checks, use the [compiled CLI directly](../rust/README.md#run-the-cli).
Use the Python wrapper specifically for handoff and baking additive controls.
The Blender-only commands do not need Cargo.

For the optional Khronos validator, install Node and run
`npm ci --prefix rust/tools`. The build, check and handoff JSON summaries
identify the validator under `validation.validator`. Without Node or the
package, the engine reports structural checks only. The handoff also
compares the Blender round trip independently.

## Edit a creature

Use Blender 4.2+ on PATH with the usual Globberator dependencies, or run
the command with a Python installation containing bpy. The import opens a
fresh scene. Run this in a separate process with a new output directory.

```sh
python3 pf.py rust handoff RECIPE.json --out out/creature
python3 pf.py glb verify out/creature/edit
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

## Game export

```sh
globberator build RECIPE.json --name creature --out out/game
python3 pf.py rust handoff RECIPE.json --check-rig out/game/creature.glb --out out/rig-check
```

Game exports can contain multiple skinned detail levels and baked maps.
The optional rig check compares skeleton and motion against that file before
importing the single dense mesh. It does not regenerate detail levels from
Blender edits. Use `globberator check` separately for the engine's delivery
gates and inspect the JSON `pass` field. Passing the round trip alone says
nothing about how lifelike the movement looks.

## Optional additive limb controls

Use `python3 pf.py rust handoff RECIPE --out NEW_DIR --controls` for a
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
Keep Blender-specific edits in this copy. Re-export and check the edited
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
python3 pf.py rust bake-controls edited.blend --out baked.blend
python3 pf.py ship baked.blend --exact --out export
python3 pf.py glb compare handoff/dense/creature.glb export/baked.glb
globberator check --glb export/baked.glb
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
