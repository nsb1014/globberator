# Linked joints

Open mechanical loops at a pin. `follow` solves closure for a jaw, crank or piston.

```json
"skeleton":{"joints":[
{"id":"crank","parent":"chest","at":[0,-0.1,0.1],"constraint":{"type":"hinge","axis":[1,0,0],"min":0,"max":45}},{"id":"rod","parent":"crank","at":[0,-0.12,0.02],"constraint":{"type":"hinge","axis":[1,0,0],"min":-35,"max":0}},{"id":"beak","parent":"chest","at":[0,0.05,0.2],"constraint":{"type":"hinge","axis":[1,0,0],"min":0,"max":25}}]},"rig":{"links":{
"jaw":{"axis":[1,0,0],"follow":["rod","beak"],"pins":[{"at":[0,0.33,0.78],"joins":["rod","beak"]}]}
}},"motion":{"clips":{"bite":{"from":"rest","ground":false,"length":1,"loop":true,"tracks":{
"bone:crank.rotation":[[0,0,0,0],[0.5,40,0,0],[1,0,0,0]]}}}}
```

Merge `rig.links` into the rig. The crank drives the rod and beak in a four-bar linkage on the chest.

## Write a link

- `pins`: `at` gives the rest point in recipe space or a bone name. `joins` names two bones. Joint placement fixes bar lengths.
- `follow`: solves the listed bars (two per pin in a flat loop). Drive the omitted bar with tracks or [drivers](drivers.md).
- `axis`: rotation in recipe space. A [hinge](skeleton.md#constraints) uses its own axis and limits; a [slide](rig-controls.md#slide-a-part-along-a-line) uses its own line. `pair:true` mirrors unsuffixed names.
- Follow overrides keys and carrying [holds](holds.md). Driving holds run first, then links, then downstream grips. Scale changes lengths. Dependent links are allowed; cyclic dependencies belong in the same link.

## Read the result

Clip `links` reports `moves` in degrees or recipe units, the largest `gap` including between keys, and unwrapped `solverCoordinateRange`. `rig pose` closes links.
`open` (time and warning): the drive exceeds reach and the pin separates without changing bar lengths. Reduce the drive or lengthen a bar.
`betweenKeys`: pins close at keys but drift between them. Raise `motion.fps` or slow the clip.

## Limits

Use the same host bone; separate bending hosts pull pins sideways. Each bar has one axis or straight slide, without 3D twist. Aligned bars retain the previous bend direction. An opposite loop-end branch gives a `flipped` warning; stop short. No [glide](glides.md) on a link-driven part. `rom` isolates joints and leaves loops open.

## In the exported file

The export has ordinary bones and baked keys. Runtime driving requires a closure solver.
