# Bring in an outside model

GLB/OBJ geometry embedded in recipe; recipe owns rig/motion. Limits (input/output): GLB 512 MiB; OBJ/recipe/JSON/PNG 64 MiB; node selection still reads source; split/reduce oversized. Embedded texture decode ≤67,108,864 pixels (8192² largest export texture); capture/reference/pictures may have lower limits.

```sh
globberator import horn.glb --out horn.json --size 0.35
globberator attach RECIPE.json horn.json --u 0.9 --theta 60 --out NEXT.json
globberator render NEXT.json --views side,front --out views
```

--size longest side in recipe units (omit keeps units); --node NAME selects mesh. Origin footprint center at lowest point.

## Fuse or keep

| mode | result |
| --- | --- |
| default fuse | clay blend, closed mesh required; thickness <2 voxels lost |
| --keep | own surface triangle-for-triangle, no weld; thin feather/armor/teeth/hard edge |

Open mesh automatically kept; thin closed warns.

## Make it move

Follows attached bone; add params.chain (model coordinates) for bends:
```json
{"chain": [[0, 0, 0], [0, 0.2, 0], [0, 0.35, 0]]}
```

`describe --part prims`: mirror/rotation/springs/contact.

## What is left behind

Geometry only; no rigs, skin weights, clips, morphs, materials/textures. Skinned source uses file pose. Imports finest named available LOD (horn_LOD0 before horn_LOD1; coarse-only retained); report meshes/excluded; --node chooses.

## What is refused

Compression/quantization/required geometry extensions; external GLB buffers; GPU instancing; self-crossing OBJ faces (concave fine). Max 200,000 triangles.
