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

- `box`: opposite corners; `frame`: station/joint/socket ([frames](sculpting.md#frames-and-masks)); station Z along trunk; omission=recipe XYZ.
- `grid`: XYZ point counts 2–8, default [2,2,2].
- `points`: rows select `x/y/z` layers (0 low, -1 high, list multiple, omission all); `by` XYZ distance, `scale` scalar/XYZ about selected center, `turn` XYZ degrees in that order.
- `falloff`: fade beyond box, default twice longest move; fold/tear error → widen fade or reduce move. Zero only if no skin crosses box; inter-part collision unmeasured.
- `mask` restricts inside box; `pair:true` mirrors left.
- Point rows sequential; cages add, each reads uncaged model.

## What to know

Last build stage: mounts, sculpt, shapes, loose, materials, pivots and other cages use uncaged positions. Remove cage to locate them. Hold `point`, skin/bone/limb `at` (incl slides) move with cage; scene targets don't. Pivots move, axes don't rotate; clips rebuild, fitted landmarks need assembled pivots. Stretches existing mesh, adds no detail; large changes use trunk/[parts](creature-assembly.md). `report.cages`: movement and affected joints.
