# Finish in Blender

From a repository checkout, run `python3 blender_tools.py`. If Python has no
bpy, use `blender -b --python-exit-code 1 -P blender_tools.py --`.
Put the engine on PATH or pass `--engine /path/to/globberator`.

```sh
python3 blender_tools.py handoff RECIPE --out DIR
python3 blender_tools.py glb verify DIR/edit
```

Handoff saves `DIR/edit/creature.blend`, exports the untouched scene and
compares it with the source. See [GLB export](../../docs/glb-import.md#edit-and-re-export)
for exact shipping and comparison. Each track needs one strip and an action
named after the track. No armature drivers. Round-trip checks do not certify UVs or maps.

`--check-rig GAME.glb` compares the rig and motion. See
[controls](../../docs/local-handoff.md#optional-additive-limb-controls) and
[baking](../../docs/local-handoff.md#export-an-fk-edit), or
[single textured tier import](../../docs/local-handoff.md#game-export).
Blender edits do not update the recipe, detail levels or baked maps.
