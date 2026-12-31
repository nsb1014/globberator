# Test a rig before animating it

Names/intent: `globberator rig resolve RECIPE.json` or [quick map](rig-inspect.md#quick-map-for-declaring-motion). Pose spec:

```json
{
  "individual": true,
  "views": ["side", "three_quarter"],
  "poses": [
    {
      "name": "Tuck",
      "mirror": true,
      "rotations": {
        "fore_upper_L": [-32, 0, 7],
        "fore_lower_L": [55, 0, 0]
      }
    }
  ]
}
```

```sh
globberator rig pose RECIPE.json --spec poses.json --out out/manual
```

`pose.png`: fixed camera/column, rest and test rows. Direct rotations from rest, no clips/IK/limits/springs; recipe unchanged. Recipe mode closes links and updates glide carriers at rest coordinates; GLB mode rotates exported joints without re-solving.

- Each pose needs a unique name and a nonempty map of bone names to local
  [X, Y, Z] angles in degrees. Rotations apply Z, then X, then Y, matching
  [direct bone motion controls](motion-controls.md). Each pose starts fresh.
- `mirror` defaults to false. When enabled on a pose it also applies
  [X, −Y, −Z] to the matching opposite `_L` or `_R` bone. Give one side of
  each pair. Names without a side suffix affect only that bone.
- `individual` defaults to false. Enable it to add rows isolating each
  control in a multi-control pose. A mirrored pair stays together.
- The default views are `side` and `three_quarter`. Also available are
  `front`, `rear` and `top`. Keep a sheet to 64 tiles including rest.

Use resolved axes (local X need not be flexion). Declare hinge/swing with independent twist bounds or framed free rotation. [Mend](mend.md) refines deformation without changing authored transforms or automatically redistributing twist.

## Check an exported LOD

Top-level `"glb":"out/creature.glb","lod":1` uses exported geometry/weights/skeleton (path cwd-relative or absolute; default LOD0). One primitive per LOD; no separate-object multi-mesh. Asset name must match recipe, not necessarily revision. File unchanged.

## Interpret the measurements

`pose.json`: expanded rotations, one-based sheet row, measurements vs same rest mesh.

| Field | Interpretation |
| --- | --- |
| `maxStretch`, `maxPinch` | Largest and smallest edge length ratios relative to rest, with 1 neutral. The matching `AtRest` fields locate the affected edge midpoints on the original mesh. Edges shorter than one quarter of the median are excluded. |
| `newlyBuriedVertices` | Vertices whose normal ray now exits through another surface. A crease can also trigger this signal. |
| `maxDisplacement` | Largest vertex movement in recipe units for dense clay or meters for a GLB. Zero can reveal a bone that moves no skin. |
| `volumeChange` | Fractional change in the whole mesh's signed volume. A negative value indicates loss. Null for open or degenerate meshes, including LODs with split UV seams. |

Compare counts only on same mesh; ratios/renders across LODs.
