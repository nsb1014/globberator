# Bring in an outside model

GLB/OBJ geometry is embedded in the recipe, which owns rig and motion. Input/output limits are 512 MiB for GLB and 64 MiB for OBJ, recipes, JSON and PNG. Node selection still reads the source. Split or reduce oversized inputs. Embedded texture decoding is limited to 67,108,864 pixels (8192², the largest export texture); capture, reference and picture tools may impose lower limits.

```sh
globberator import horn.glb --out horn.json --size 0.35
globberator attach RECIPE.json horn.json --u 0.9 --theta 60 --out NEXT.json
globberator render NEXT.json --views side,front --out views
```

`--size` sets the longest side in recipe units; omission retains original units. `--node NAME` selects the mesh. The origin is at the footprint center at its lowest point.

## Fuse or keep

| mode | result |
| --- | --- |
| default fuse | clay blend, closed mesh required; thickness <2 voxels lost |
| --keep | own surface triangle-for-triangle, no weld; thin feather/armor/teeth/hard edge |

Open meshes are automatically kept. Thin closed meshes produce a warning.

## Make it move

An imported shape follows its attached bone. Add params.chain in model coordinates for bends:
```json
{"chain": [[0, 0, 0], [0, 0.2, 0], [0, 0.35, 0]]}
```

`describe --part prims` lists mirror, rotation, springs and contact settings.

## What is left behind

Import transfers geometry only, not rigs, skin weights, clips, morphs, materials or textures. Skinned sources use their file pose. It imports the finest available named LOD (horn_LOD0 before horn_LOD1; a coarse-only mesh is retained). The report lists meshes and excluded parts. `--node` selects one.

## What is refused

Import refuses compression, quantization and other required geometry extensions, external GLB buffers, GPU instancing and self-crossing OBJ faces (concave faces are valid). The limit is 200,000 triangles.
