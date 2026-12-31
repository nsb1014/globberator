# Finish in Blender

Checkout: `python3 blender_tools.py` or (no bpy)
`blender -b --python-exit-code 1 -P blender_tools.py --`. Engine PATH or
`--engine /path/to/globberator`.

```sh
python3 blender_tools.py handoff RECIPE --out DIR
python3 blender_tools.py glb verify DIR/edit
```

Handoff `DIR/edit/creature.blend` + untouched export/source comparison. Exact ship/compare: [GLB export](../../docs/glb-import.md#edit-and-re-export)
(one strip/track, action=track name, no drivers; UV/maps uncertified).
`--check-rig GAME.glb` compares rig/motion; [controls](../../docs/local-handoff.md#optional-additive-limb-controls)→[bake](../../docs/local-handoff.md#export-an-fk-edit).
[Single textured tier import](../../docs/local-handoff.md#game-export).
Blender edits do not update recipe/LODs/baked maps.
