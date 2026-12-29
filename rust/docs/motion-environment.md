# Optional animation environments

A scene is a reference for an authored clip, not a game level, simulated
collision response or additional exported mesh. Use it when judging contact
on slopes, stairs, ledges or perches. It does not alter motion or the GLB.

Add `scene` to a directly authored clip with explicit `length` in seconds.
For example, on a clip lasting at least one second:

```json
{"objects":{"ramp":{"shape":{"type":"box","size":[1,0.1,2]},
"keys":[{"time":0,"position":[0,-0.2,0],"rotation":[0.0871557427,0,0,0.9961946981]}]},
"perch":{"shape":{"type":"cylinder","radius":0.05,"height":0.8},
"keys":[{"time":0,"position":[0,0.4,0],"rotation":[0,0,0,1]},
{"time":1,"position":[0.2,0.4,0],"rotation":[0,0,0.7071067812,0.7071067812]}]}}}
```

Positions and dimensions are metres, already in grounded world coordinates,
+Y up and +Z forward. Quaternions are unit [x,y,z,w]; keys start at zero,
interpolate position linearly and rotation by shortest-arc slerp, then hold.
Looping scene motion must close. Up to 32 objects, 128 keys each. Boxes are
centered on their positions; cylinders are capped along local Y.

`try RECIPE --clip walk` and `render RECIPE --clip walk --out DIR` show
the scene. For the actual export, `render --glb FILE --scene-recipe RECIPE
--clip walk --out DIR` uses the explicitly supplied scene, not data embedded
in the file. The scene moves relative to an in-place creature by inverse
declared travel, and remains world-fixed when root travel is baked. GLB
scene review requires Globberator travel metadata and matching clip duration.
The ordinary ground grid is hidden for scene clip pictures, not a change to
ground checking. Use `ground:false` for scene-only motion; use
`ground:[[0,1]]` to check the flat portion of a transition. Never disable
flat grounding just by declaring a scene.

`motion scene-query RECIPE --clip walk --object ramp --face +y --point 0,0
--time 0` reports world metres, grounded recipe coordinates, normal and
tangent. Box faces are ±x, ±y, ±z; the two coordinates run along the next
axes cyclically (x: y,z; y: z,x; z: x,y). Cylinder caps ±y use x,z;
side uses angle radians and local height metres. Outside-face queries fail.

`motion scene-audit FILE --recipe RECIPE --clip walk` tests actual posed
skin triangles against the finite solids, at keys, midpoints and scene/probe
boundaries on every detail level. Interior triangle counts exclude touching
only within a micrometre tolerance. They are discrete advisory measurements,
not collision depth, warnings or pass/fail. A scene may additionally declare
up to 32 `probes`, e.g. `{"joint":"contact_fore_L","object":"ramp",
"face":"+y","point":[0,0],"start":0,"end":1}`. Each names an existing exported
joint marker and fixed local target; reports signed normal gap, tangent offset,
incremental slip between samples and joint local +Y dot object normal. No
contact is inferred. These measurements are not automatic corrections.

Scene-only video and path-ghost review are not supported; use ordinary strips.
Direct scene holds, copying/mirroring/blending/retiming scene clips and
environment forces are not supported yet. Author the clip directly. No scene
is required for ordinary assets.
