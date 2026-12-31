# Test a rig before animating it

`globberator rig resolve RECIPE` and the [quick map](rig-inspect.md#quick-map-for-declaring-motion) report names and axes.

```json
{"individual":true,"views":["side","three_quarter"],"poses":[{"name":"Tuck","mirror":true,"rotations":{"fore_upper_L":[-32,0,7],"fore_lower_L":[55,0,0]}}]}
```

`globberator rig pose RECIPE --spec poses.json --out DIR`: `pose.png` uses a fixed camera in each column, with rest and test rows. Every pose starts fresh from rest. It does not use clips, inverse kinematics, limits or springs, and does not edit the recipe. Recipe mode closes links and updates glide carriers at rest coordinates. GLB mode rotates exported joints only.
Each pose needs a unique name and nonempty rotation map: [local XYZ degrees, applied Z then X then Y](motion-controls.md). Per-pose `mirror` defaults to false. When enabled, the opposite suffix receives [X,-Y,-Z]; give one side. Unsuffixed bones affect only themselves. `individual` defaults to false; true adds isolated controls or mirrored pairs. Default views are `side` and `three_quarter`; `front`, `rear` and `top` are also available. Limit: 64 tiles including rest. [Mend](mend.md) changes skin, not transforms or automatic twist.

## Check an exported LOD

Top-level `"glb":"out/creature.glb","lod":1`: The path is relative to the current directory or absolute. LOD0 is the default. Uses actual geometry, weights and hierarchy, with one primitive per LOD and no separate-object multi-mesh. Asset names must match, but revisions need not. The file stays unchanged.

## Interpret the measurements

`pose.json` records expanded rotations, one-based row numbers and measurements against the same rest mesh.

| Field | Metric |
|---|---|
| maxStretch/maxPinch | Maximum and minimum edge length ratios (1 neutral). `AtRest` locates the edge midpoint. Excludes edges shorter than one quarter of the median. |
| newlyBuriedVertices | Normal ray exits another surface (crease can trigger) |
| maxDisplacement | Maximum movement in recipe units for dense clay or metres for GLB. Zero may mean no skin moves. |
| volumeChange | Fractional change in signed whole-mesh volume. Loss is negative. Open or degenerate meshes, including split UV seams, give null. |

Compare counts only on the same mesh. Ratios and renders can be compared across LODs.
