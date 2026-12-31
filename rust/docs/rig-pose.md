# Test a rig before animating it

`globberator rig resolve RECIPE` / [quick map](rig-inspect.md#quick-map-for-declaring-motion) for names/axes.

```json
{"individual":true,"views":["side","three_quarter"],"poses":[{"name":"Tuck","mirror":true,"rotations":{"fore_upper_L":[-32,0,7],"fore_lower_L":[55,0,0]}}]}
```

`globberator rig pose RECIPE --spec poses.json --out DIR`: pose.png fixed camera/column, rest/test rows; fresh rest per pose, no clip/IK/limits/springs or recipe edits. Recipe closes links/updates glide carriers at rest coordinates; GLB rotates exported joints only.
Unique pose name/nonempty rotation map, [local XYZ degrees, Z→X→Y](motion-controls.md). Per-pose mirror default false: [X,-Y,-Z] opposite suffix, give one side; unsuffixed only itself. individual false; isolated controls/pairs when true. Default views side/three_quarter; front/rear/top also; ≤64 tiles incl rest. [Mend](mend.md) changes skin, not transforms/automatic twist.

## Check an exported LOD

Top-level `"glb":"out/creature.glb","lod":1`: cwd-relative/absolute, default LOD0, actual geometry/weights/hierarchy, one primitive/LOD/no separate-object multi-mesh. Asset name match, revision needn't; unchanged file.

## Interpret the measurements

pose.json expanded rotations, one-based row, same-mesh rest comparison.

| Field | Metric |
|---|---|
| maxStretch/maxPinch | Max/min edge length ratio (1 neutral); AtRest edge midpoint; exclude edges <median/4 |
| newlyBuriedVertices | Normal ray exits another surface (crease can trigger) |
| maxDisplacement | Max movement recipe units dense / m GLB; zero may mean no skin |
| volumeChange | Signed whole-volume fractional change, loss negative; open/degenerate incl split UV seams null |

Counts same mesh only; ratios/renders across LODs.
