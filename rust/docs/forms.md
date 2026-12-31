# Choose the shapes a part is made of

`globberator describe --part prims`: shape fields/axes.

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

Loft ring tangent cannot be zero or parallel to `across` (default X); move/remove ring or change across. Curved/closely spaced rings valid. `blend` rounds previous shapes, distinct from host blend; reduce for sharp edges. `subtract` cuts shell. <2 voxels may disappear; plate/local [detail](clay-detail.md). [Volumes](volumes-and-membranes.md) follow multiple bones; [sculpt](sculpting.md) surface edits.

## Blend shapes without a ring

Each incoming positive shape uses its blend on accumulated form (not average); first has no predecessor. Narrow later blend can ring despite wide earlier blend. Independent part, voxel 0.008:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0,0,-0.07], "radii": [0.14,0.14,0.14], "blend": 0.12},
  {"type": "ellipsoid", "center": [0,0,0.13], "radii": [0.14,0.14,0.14], "blend": 0.001}
]
```

Reverse entries retaining values: broad incoming blend smooths waist. Don't globally sort: subtraction/intersection depend on order.

## Sweep a shape along a line

```json
{"type": "sweep", "path": [[0,0,0], [0,0.1,0.02], [0,0.15,0.1]], "r": [0.03, 0.004], "ridges": {"count": 9, "height": 0.15}}
{"type": "sweep", "coil": {"turns": 2.9, "radius": 0.165, "shrink": 0.52, "rise": 0.1}, "r": 0.125}
```

`path` through every point; `r` scalar, start/end or per point. Coil starts at center along Z curling +Y; shrink reduces turn radius, r shrinks too; rise advances X per turn (negative reverses hand); pitch/yaw/roll rotate. Hollow with same coil fewer turns, smaller r, subtract:true; for taper match longer coil's radius at shorter endpoint. Ridges count/height (fraction radius). Chains bend sweeps with bones.

## Keep only where shapes overlap

`intersect:true` retains overlap with preceding blended shapes; later shapes added whole. Example pointed ear:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024]},
  {"type": "ellipsoid", "center": [-0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024], "intersect": true}
]
```

Wide ellipsoid clips flat face. Clay only: plate/kept mesh before intersect errors; place after. Intersect affects part, subtract affects shell. Blend rounds cut, default 0; <2 voxels ragged, round or plate.
