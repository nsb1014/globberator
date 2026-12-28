# Finish in Blender

Blender is for surface detail and cleaning up baked clips. It needs a checkout of
the repository, and its own command, `python3 blender_tools.py`. Use
`blender -b --python-exit-code 1 -P blender_tools.py --` instead when Python has no `bpy`.

1. Hand off with `python3 blender_tools.py handoff RECIPE --out DIR`. Put the compiled
   executable on PATH, or add `--engine /path/to/globberator`. It saves
   `DIR/edit/creature.blend`, exports the untouched scene and compares it with the
   source.
2. Run `python3 blender_tools.py glb verify DIR/edit` before editing. Work in a copy of the scene.
3. Sculpt surface detail or clean up the clips. Keep one strip per clip track, with
   the action named after the track, and no drivers on the armature.
4. Export with `python3 blender_tools.py ship SCENE.blend --exact --out EXPORT`.
5. Compare with
   `python3 blender_tools.py glb compare DIR/edit/source/creature.glb EXPORT/SCENE.glb`. Only what you
   edited should differ.

For additive controls, add `--controls` to the handoff. Edit the clip actions in a
copy of `DIR/controls.blend`, run
`python3 blender_tools.py bake-controls EDITED.blend --out BAKED.blend`, and ship `BAKED.blend`.

For a single textured game detail level instead of dense clay, use
`globberator build RECIPE --lods 39000 --texture 2048 --out DIR`. Import a
supported single skinned GLB with
`python3 blender_tools.py glb import DIR/NAME.glb --out EDIT`.
Verify UVs and textures separately; the round-trip checks don't certify them.

Add `--check-rig GAME.glb` to the handoff to compare it with a game export.

Blender edits don't update the recipe, the game detail levels or baked textures.
When a delivery needs both, say which files carry the Blender work. The repository's
`docs/local-handoff.md` lists everything the handoff compares.
