# Review motion in a scene

Authored clip with explicit length:

```json
"scene":{"objects":{"ramp":{"shape":{"type":"box","size":[1,0.1,2]},
 "keys":[{"time":0,"position":[0,-0.2,0],"rotation":[10,0,0]}]}}}
```

World metres +Y up/+Z forward; optional [x,y,z] degrees YXZ as tracks. Keys from 0s, linear position/shortest orientation then hold; loops close. Centered box or local-Y capped cylinder `{"type":"cylinder","radius":0.05,"height":0.8}`. Box face coordinates cyclic ±x:y,z ±y:z,x ±z:x,y; cylinder caps ±y:x,z; side: radians,height m. World fixed during travel, inverse travel in-place. Review only, no GLB geometry, hides grid; scene-only ground:false, flat transitions ground:[[0,1]].

`render --glb FILE --scene-recipe RECIPE --clip walk --out DIR`; recipe render/try or video with same scene (video --clips). Fixed camera ≤33 samples, one-shot holds last pose. try --paths: world ghosts, solid scene first time, numbered axes later; each object label once if fits; no --hold-still; comparison with one scene draws only new paths; omit paths for strips.
`motion scene-query RECIPE --clip walk --object ramp --face +y --point 0,0 --time 0`: world metres, grounded recipe point, unit normal/tangent.
`motion scene-audit FILE --recipe RECIPE --clip walk --out audit.json`: max interior triangles/object/LOD, first/last positive sampled times, file all rows. Optional scene `"probes":[{"joint":"contact_fore_L","object":"ramp","face":"+y","point":[0,0],"start":0,"end":1}]` exported markers, fixed local points, seconds; signed normal gap +outside, tangent displacement, facing. Keys/mids/boundaries all LOD, advisory not continuous/gate/edit.

## Hold directly onto an object

`{"op":"hold","limb":"arm_L","to":"scene:ramp","at":{"face":"+y","point":[0,0]},"start":0.2,"end":0.8,"ramp":0.1,"turn":true}`
Face point m follows animated object. Turn true relative facing; leg sole aligns rest/projected heading, default only no turn/point. Explicit true/false/custom point keeps authored orientation. `point:[x,y,z]` grip absolute grounded rest units, default leg sole/else end joint. See [hold controls and final residuals](holds.md); scene probes measure gap/slip. No skin/bone/mesh/avoidance/generated motion; for exported prop use helper joint. Scene clip copy/mirror/blend/retime unsupported.

## Balance on finite terrain

`motion balance RECIPE --clip CLIP --friction 0.5`: even ground:false. Skin within 1% height, excluding deep/beyond edges, no hold required. Actual height/normal, friction-limited push-only; reached non-leg holds grip. Mixed normals/heights no single polygon; missing force/twist; common normal gripNeeded required friction. sceneSupport signed gap magnitude/local tangent slip same vertex adjacent samples; no dynamic/continuous solve. Authored clip only not translated repeat. Balance/alignment don't move pelvis.
