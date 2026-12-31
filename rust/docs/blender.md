# Finish in Blender

Surface detail/baked-clip edits require a repository checkout. Run
`python3 blender_tools.py`; without Python `bpy` use
`blender -b --python-exit-code 1 -P blender_tools.py --`.

Compiled engine on PATH or handoff `--engine /path/to/globberator`:

```sh
python3 blender_tools.py handoff RECIPE --out DIR
python3 blender_tools.py glb verify DIR/edit
```

Handoff saves `DIR/edit/creature.blend`, exports untouched scene and compares
with source. Verify before editing a copy. One strip per clip track; action
name = track name; no armature drivers. Handoff `--check-rig GAME.glb`
compares the game rig. Export and compare (only edits should differ):

```sh
python3 blender_tools.py ship SCENE.blend --exact --out EXPORT
python3 blender_tools.py glb compare DIR/edit/source/creature.glb EXPORT/SCENE.glb
```

Additive controls: handoff `--controls`, edit actions in a copy of
`DIR/controls.blend`, bake and ship `BAKED.blend`:

```sh
python3 blender_tools.py bake-controls EDITED.blend --out BAKED.blend
```

Single textured tier instead of dense clay; import supported single skinned GLB:

```sh
globberator build RECIPE --lods 39000 --texture 2048 --out DIR
python3 blender_tools.py glb import DIR/NAME.glb --out EDIT
```

Round-trip checks don't certify UVs/textures. Blender edits don't update recipe,
game LODs or baked maps; identify the files carrying them.
Repository `docs/local-handoff.md` lists comparisons.
