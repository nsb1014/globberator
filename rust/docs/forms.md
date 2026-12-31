# Choose the shapes a part is made of

`globberator describe --part prims` lists shape fields and axes.

```json
{"type":"ellipsoid","center":[0,0,0],"radii":[0.1,0.15,0.2]}
```

| type | use |
| --- | --- |
| ellipsoid | rounded mass |
| cone | straight taper |
| loft | varying width/thickness |
| sweep | curved round tube |
| plate | thin rigid sharp edge ([rows](rows.md)) |
| mesh | [import](import.md) |

A loft ring tangent cannot be zero or parallel to `across` (default X). Move or remove the ring, or change across. Curved and closely spaced rings are valid. `blend` rounds previous shapes, separately from host blend; reduce it for sharp edges. `subtract` cuts the shell. Features under two voxels may disappear; use a plate or local [detail](clay-detail.md). [Volumes](volumes-and-membranes.md) follow multiple bones. [Sculpt](sculpting.md) edits the surface.

## Blend shapes without a ring

Each incoming positive shape applies its blend to the accumulated form, not an average. The first has no predecessor. A narrow later blend can leave a ring despite a wide earlier blend. Example independent part, voxel 0.008:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0,0,-0.07], "radii": [0.14,0.14,0.14], "blend": 0.12},
  {"type": "ellipsoid", "center": [0,0,0.13], "radii": [0.14,0.14,0.14], "blend": 0.001}
]
```

Reverse the entries without changing their values. The broader incoming blend smooths the waist. Do not sort globally: subtraction and intersection depend on order.

## Sweep a shape along a line

```json
{"type": "sweep", "path": [[0,0,0], [0,0.1,0.02], [0,0.15,0.1]], "r": [0.03, 0.004], "ridges": {"count": 9, "height": 0.15}}
{"type": "sweep", "coil": {"turns": 2.9, "radius": 0.165, "shrink": 0.52, "rise": 0.1}, "r": 0.125}
```

`path` passes through every point. `r` is a scalar, start/end pair or per-point list. A coil starts at its center along Z and curls toward +Y. Shrink reduces turn radius and r; rise advances X each turn (negative reverses handedness). Pitch, yaw and roll rotate it. Hollow the coil with fewer turns, smaller r and subtract:true. For taper, match the longer coil's radius at the shorter endpoint. Ridges use count and height, a fraction of radius. Chains bend sweeps with the bones.

## Keep only where shapes overlap

`intersect:true` retains the overlap with preceding blended shapes. Later shapes are added whole. Example pointed ear:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024]},
  {"type": "ellipsoid", "center": [-0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024], "intersect": true}
]
```

A wide ellipsoid clips a flat face. Intersection works on clay only; a plate or kept mesh before it is an error. Place those shapes afterward. Intersect affects the part, subtract affects the shell. Blend rounds the cut (default 0). Under two voxels may be ragged; round or use a plate.
