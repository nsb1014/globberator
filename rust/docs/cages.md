# Reshape a whole region

Cages move skin, features and pivots together, unlike [sculpt](sculpting.md).

```json
"cages": {
  "muzzle": {
    "box": [[-0.2, 0.85, 0.45], [0.2, 1.35, 0.86]],
    "grid": [2, 2, 4],
    "points": [
      {"z": 3, "by": [0, -0.04, 0.15], "scale": [0.8, 0.8, 1]},
      {"z": 2, "by": [0, -0.01, 0.06]}
    ],
    "falloff": 0.35
  }
}
```

## Write a cage

- `box` gives opposite corners. `frame` selects a station, joint or socket ([frames](sculpting.md#frames-and-masks)). Station Z points along the trunk; an omitted frame uses recipe XYZ.
- `grid` specifies XYZ point counts from 2 to 8, default [2,2,2].
- `points` rows select `x/y/z` layers: 0 is low, -1 high, a list selects multiple layers, and omission selects all. `by` gives XYZ distance, `scale` is scalar or XYZ about the selected center, and `turn` gives degrees about X, Y, then Z.
- `falloff` fades beyond the box (default twice the longest move). Fold/tear errors need a wider fade or smaller move. Zero is valid only if no skin crosses the box. Inter-part collisions are unmeasured.
- `mask` restricts the area inside the box. `pair:true` mirrors the left side.
- Point rows apply sequentially. Cages add together, each reading the uncaged model.

## What to know

Cages run last in a build. Mounts, sculpt, shapes, loose, materials, pivots and other cages use uncaged positions. Remove the cage to locate them. A hold's `point` and skin, bone or limb `at` locations (including slides) move with the cage; scene targets do not. Pivots move without rotating axes. Clips rebuild, so fitted landmarks need assembled pivots. Cages stretch the existing mesh without adding detail. Changes to the trunk or [parts](creature-assembly.md) rebuild the mesh instead. `report.cages` gives movement and affected joints.
