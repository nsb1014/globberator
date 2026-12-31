# Linked joints

Open mechanical loops at a pin; `follow` solves closure (jaw/crank/piston).

```json
"skeleton":{"joints":[
{"id":"crank","parent":"chest","at":[0,-0.1,0.1],"constraint":{"type":"hinge","axis":[1,0,0],"min":0,"max":45}},{"id":"rod","parent":"crank","at":[0,-0.12,0.02],"constraint":{"type":"hinge","axis":[1,0,0],"min":-35,"max":0}},{"id":"beak","parent":"chest","at":[0,0.05,0.2],"constraint":{"type":"hinge","axis":[1,0,0],"min":0,"max":25}}]},"rig":{"links":{
"jaw":{"axis":[1,0,0],"follow":["rod","beak"],"pins":[{"at":[0,0.33,0.78],"joins":["rod","beak"]}]}
}},"motion":{"clips":{"bite":{"from":"rest","ground":false,"length":1,"loop":true,"tracks":{
"bone:crank.rotation":[[0,0,0,0],[0.5,40,0,0],[1,0,0,0]]}}}}
```

Merge rig.links; drive crank, solve rod/beak (four-bar on chest).

## Write a link

- `pins`: rest `at` (recipe-space point/bone name), two bones in `joins`; joint placement fixes lengths.
- `follow`: solve listed bars (two/pin in flat loop); drive omitted bar by tracks/[drivers](drivers.md).
- `axis`: recipe-space rotation; [hinge](skeleton.md#constraints) own axis/limits; [slide](rig-controls.md#slide-a-part-along-a-line) own line. `pair:true` mirrors unsuffixed names.
- Follow overrides keys/carrying [holds](holds.md). Driving holds → links → downstream grips. Scale changes lengths; dependent links allowed, cyclic dependencies belong in same link.

## Read the result

Clip `links`: `moves` (°/recipe units), largest `gap` incl. between keys, unwrapped `solverCoordinateRange`; rig pose closes links.
`open` (time/warning): drive exceeds reach, pin separates, lengths unchanged; reduce drive/lengthen bar.
`betweenKeys`: key closure/interkey drift; raise `motion.fps`/slow clip.

## Limits

Same host bone; separate bending hosts pull sideways. One axis/straight slide per bar, no 3D twist. Aligned bars retain previous bend; opposite loop-end branch = `flipped` warning, stop short. No [glide](glides.md) on link-driven part. `rom` isolates joints, leaves loops open.

## In the exported file

Ordinary bones/baked keys; runtime driving requires closure solver.
