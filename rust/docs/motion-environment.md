# Review motion in a scene

Paste this field into an authored clip with an explicit length:

```json
"scene": {
  "objects": {
    "ramp": {
      "shape": {"type":"box","size":[1,0.1,2]},
      "keys":[{"time":0,"position":[0,-0.2,0],"rotation":[10,0,0]}]
    }
  }
}
```

1. Look: `try RECIPE --clip walk` or `render RECIPE --clip walk --out DIR`.
   For the exact export, `render --glb FILE --scene-recipe RECIPE --clip walk --out DIR`.
2. Find a point: `motion scene-query RECIPE --clip walk --object ramp --face +y --point 0,0 --time 0`.
   Returns world metres, grounded recipe point, unit normal and tangent.
3. Measure: `motion scene-audit FILE --recipe RECIPE --clip walk --out audit.json`.
   The compact summary shows the most interior triangles per object/LOD and
   sampled first/last positive times; the file keeps all sampled rows.

Positions and dimensions are metres, +Y up, +Z forward, after grounding.
Rotation is [x,y,z] degrees (same YXZ turn order as clip tracks);
omit it for no turn. Keys start at 0 seconds; interpolate position linearly
and orientation by shortest arc, then hold. Looping object poses must close.
Boxes are centered; a cylinder's `{"type":"cylinder","radius":0.05,"height":0.8}`
is capped on local Y. Add keys for moving objects.

Box face coordinates run cyclically (±x: y,z; ±y: z,x; ±z: x,y).
Cylinder caps ±y use x,z; `side` uses angle radians and local height metres.

The scene stays world-fixed with baked travel, or moves by inverse travel
for in-place motion. It is only a review reference: no scene enters the GLB.
Pictures hide the flat grid. For scene-only motion author `ground:false`;
keep `ground:[[0,1]]` for the flat portion of a transition.

Optional scene `"probes":[{"joint":"contact_fore_L","object":"ramp","face":"+y","point":[0,0],"start":0,"end":1}]`
associate exported joint markers with fixed local points, in seconds.
Audit measures the actual posed triangles and probe signed normal gap
(positive outside), tangent displacement between samples, and facing.
Keys, midpoints and interval boundaries are sampled on every LOD: advisory,
not continuous collision detection or a gate. It does not alter the animation.
