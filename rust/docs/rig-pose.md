# Test a rig before animating it

Use `globberator rig resolve RECIPE.json` or [the quick map](rig-inspect.md#quick-map-for-declaring-motion) for exact names and intent. Put the
controls you want to exercise in a local JSON file. On a four-legged
rig, try the shoulder and elbow alone, then together.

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

Open `out/manual/pose.png`. Each column keeps one camera fixed across the
rest row and every test pose. Look for volume loss, sharp creases or a
neighbor moving with the joint. The combined row reveals interactions that
the individual tests can miss. The command applies rotations directly from
rest, without running clips, IK, joint limits or spring motion. It leaves the
recipe unchanged. On an assembled recipe it still closes declared links and updates glide
carriers at their rest coordinates; the GLB path applies the named rotations directly to the exported
joints without re-solving these mechanisms.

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

For a wrist rolling across the chest or an ankle twisting on contact, isolate
distal flex, upstream twist and proximal swing before testing the combined
pose. Use the actual resolved axes: a local X rotation is not universally
flexion. Declare an anatomical hinge or swing with independent twist
bounds (or explicitly framed free rotation) as appropriate. If individual
poses look good but the clip does not, inspect its authored tracks, IK and
support orientation at the affected time before changing the anatomy.
Distributing a legal rotation across the chain can reduce local skin twist
when the required end orientation permits it; one controlled test retained about 82%
of the minimum cross-section equivalent radius under a single 70° twist
versus about 95% with distributed rotation. This is not a universal correction: review endpoint position and
orientation, which may drift. [Mend](mend.md) can refine deformation while
preserving authored transforms; it does not automatically redistribute twist.

## Check an exported LOD

Add `"glb": "out/creature.glb", "lod": 1` to the top-level spec
to pose a previously exported Globberator mesh directly. The path is
relative to the working directory or absolute. LOD indices start at 0,
the default. The GLB provides geometry, weights and skeleton; this route expects one primitive per LOD (not separate-object multi-mesh exports). Its
asset name must match the supplied recipe. Choose the intended revision
explicitly since two exports can have the same name. The file stays unchanged.

## Interpret the measurements

`pose.json` records the expanded rotations and one-based sheet row of
each test, along with measurements against the same mesh at rest.

| Field | Interpretation |
| --- | --- |
| `maxStretch`, `maxPinch` | Largest and smallest edge length ratios relative to rest, with 1 neutral. The matching `AtRest` fields locate the affected edge midpoints on the original mesh. Edges shorter than one quarter of the median are excluded. |
| `newlyBuriedVertices` | Vertices whose normal ray now exits through another surface. A crease can also trigger this signal. |
| `maxDisplacement` | Largest vertex movement in recipe units for dense clay or meters for a GLB. Zero can reveal a bone that moves no skin. |
| `volumeChange` | Fractional change in the whole mesh's signed volume. A negative value indicates loss. Null for open or degenerate meshes, including LODs with split UV seams. |

Vertex counts depend on topology. Compare ratios and renders across LODs,
and use the same mesh when comparing counts.
