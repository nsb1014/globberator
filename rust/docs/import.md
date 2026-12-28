# Bring in an outside model

`import` turns a GLB or OBJ file into a shape you can attach to a recipe.
Use it for a hard custom shape, prop or armor modeled in another tool, or a
closed form intended to blend into the organic clay. The recipe still owns
assembly, rigging and animation; importing is geometry exchange, not a
round-trip of the other editor's rig or animation.

```sh
globberator import horn.glb --out horn.json --size 0.35
globberator attach RECIPE.json horn.json --u 0.9 --theta 60 --out NEXT.json
globberator render NEXT.json --views side,front --out views
```

`--size` sets the longest side in recipe units. Without it, the model keeps its
own units. `--node NAME` picks one mesh from a file with several. The model
stands on its own origin: the center of its footprint, at its lowest point.

The geometry is stored inside the recipe, so the recipe stays one file that
rebuilds the same way anywhere.

## Fuse or keep

| Mode | What you get | Use it for |
| --- | --- | --- |
| Fuse (default) | The model blends into the clay like any other shape | Horns, heads, limbs, body masses |
| Keep (`--keep`) | Its own surface, triangle for triangle | Feathers, armor, teeth, hard edges |

Fusing needs a closed mesh and loses anything thinner than about two clay
voxels. `import` keeps an open mesh automatically, and warns when closed pieces
are thin. A kept mesh is not welded to the body.

## Make it move

An imported model follows the bone it is attached to. To bend it, add a `chain`
of joints to its params, in the model's own coordinates:

```json
{"chain": [[0, 0, 0], [0, 0.2, 0], [0, 0.35, 0]]}
```

All the usual [`prims` settings](rig-controls.md) apply, including mirroring,
rotation, spring motion and contacts. See `globberator describe --part prims`.

## What is left behind

Only geometry comes in. The report lists what does not: rigs, skin weights,
clips, morph targets, materials and textures. A skinned model comes in standing
as its file poses it.

When a piece has several detail levels, such as `horn_LOD0` and `horn_LOD1`, the
finest one in the file is used. A piece with only a coarse level is kept. The
report lists every mesh read under `meshes` and every one skipped under
`excluded`. Use `--node` to choose one yourself.

## What is refused

Import stops, and says how to export again, when it would otherwise read the
wrong shape:

- compressed or quantized files, and any other required extension that could
  change geometry
- a GLB whose data sits in another file
- a mesh repeated with GPU instancing
- an OBJ face that crosses itself; concave faces are fine

The limit is 200,000 triangles.
