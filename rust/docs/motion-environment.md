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

- Preview: `try RECIPE --clip walk` or `render RECIPE --clip walk --out DIR`.
   For the exact export, `render --glb FILE --scene-recipe RECIPE --clip walk --out DIR`.
   Film at normal speed: `video RECIPE --clips walk --out review.mp4`,
   or `video --glb FILE --scene-recipe RECIPE --clips walk --out review.mp4`.
   Fixed camera per clip (≤33 motion samples); one-shot holds final pose. `try RECIPE --clip walk --paths leg,head`: ghosts in one world frame; scene solid at first time only, later moving/turning references numbered local axes at matching poses. Each object named once if label fits. No `--hold-still`. Before/after with only one scene draws only new paths (note); omit `--paths` for ordinary strips.
- Query: `motion scene-query RECIPE --clip walk --object ramp --face +y --point 0,0 --time 0`.
   Returns world metres, grounded recipe point, unit normal and tangent.
- Audit: `motion scene-audit FILE --recipe RECIPE --clip walk --out audit.json`.
   Summary: most interior triangles per object/LOD and first/last sampled positive times; file all rows.

Grounded world metres, +Y up/+Z forward. Rotation `[x,y,z]` degrees (YXZ as tracks), optional. Keys from 0s, position linear/orientation shortest arc, then hold; loops close. Centered box or capped local-Y cylinder `{"type":"cylinder","radius":0.05,"height":0.8}`. Additional keys move objects.

Box face coordinates run cyclically (±x: y,z; ±y: z,x; ±z: x,y).
Cylinder caps ±y use x,z; `side` uses angle radians and local height metres.

World-fixed during baked travel; inverse travel in-place. Review reference only, not GLB geometry; hides flat grid. Scene-only `ground:false`; e.g. `ground:[[0,1]]` for flat transition interval.

Optional scene `"probes":[{"joint":"contact_fore_L","object":"ramp","face":"+y","point":[0,0],"start":0,"end":1}]`
associate exported joint markers with fixed local points, in seconds.
Audit measures the actual posed triangles and probe signed normal gap
(positive outside), tangent displacement between samples, and facing.
Keys, midpoints and interval boundaries are sampled on every LOD: advisory,
not continuous collision detection or a gate. It does not alter the animation.

## Hold directly onto an object

For a timed authored clip, use the same face and local coordinates as
`scene-query`:

```json
{"op":"hold","limb":"arm_L","to":"scene:ramp",
 "at":{"face":"+y","point":[0,0]},"start":0.2,"end":0.8,"ramp":0.1,"turn":true}
```

Follows moving/turning material point (m). `turn:true` preserves relative attachment facing. Leg `turn:"sole"` aligns rest sole to face, preserves projected heading then follows it; default without `turn`/`point`. Explicit true/false/custom point alone retains authored orientation. Final facing report catches limited alignment. `point:[x,y,z]`: grip in grounded rest recipe units (default leg sole, else end joint; e.g. palm custom point). Normal hold ramp/strength/reach limits; final position/facing after refinements. Scene probe measures signed gap/slip on export.

External perch/platform: scene; exported prop: helper joint. Scene adds no skin/bone/mesh, collision avoidance or invented motion.

Copy, mirror, blend, and retime of a scene clip are unsupported: author the
destination scene and hold directly.


## Balance on finite terrain

`motion balance RECIPE --clip CLIP --friction 0.5`: finite terrain even with `ground:false`. No hold needed for possible support: skin within 1% height (inspect actual gap), excluding deep intersection or beyond finite edges. Actual surface height/normal, friction-limited push-only solve; reached non-leg holds can grip. Mixed normals/heights lack one support polygon; inspect missing force/twist. Common normal: `gripNeeded` friction required. `sceneSupport` measures selected vertices' signed gap magnitude/local tangent slip where same vertex sampled adjacently; no dynamic sliding/reaction or continuous measurement. Authored clip only, not invented translated repeat. Balance/sole alignment don't move pelvis; author pose, swing/contact timing.
